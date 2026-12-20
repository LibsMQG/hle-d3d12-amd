//! The title's heaps on 2 MiB pages (`HLE_BIG_HEAPS`).
//!
//! The title asks for its heaps in 2 MiB pages. Windows gives those only to
//! an account with the right to lock pages, so they were 4 KiB ones. The
//! title's objects are spread over 1.8 GB, and a frame comes back to a page
//! long after the caches have let its translation go: the processor then
//! reads the page table from memory before it reads the object. On a Ryzen 9
//! 5900X one read in every page of 1,172 MiB, in scattered order, took 89 to
//! 95 ns on 4 KiB pages and 74 to 78 on 2 MiB ones.
//!
//! A process may *map* a section of 2 MiB pages another one made, with no
//! right at all (`hle_loader`'s `bigcode` does it for the title's code). So
//! a helper makes as many as Windows has, in one section or several, and
//! [`take`] puts a heap on them: first the 2 MiB pages, then ordinary
//! memory for what they do not cover.
//!
//! A heap here is one the title reserves and commits in one call and keeps
//! to its end (`hle_gpu::regions`, the committed heaps). Nothing changes a
//! protection in it, and its written pages are not asked of the kernel: a
//! 2 MiB page allows neither.

use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Memory::{
    FILE_MAP_READ, FILE_MAP_WRITE, MEM_COMMIT, MEM_EXTENDED_PARAMETER, MEM_LARGE_PAGES, MEM_PRESERVE_PLACEHOLDER,
    MEM_RELEASE, MEM_REPLACE_PLACEHOLDER, MEM_RESERVE, MEM_RESERVE_PLACEHOLDER, MEMORY_MAPPED_VIEW_ADDRESS,
    MapViewOfFile, MapViewOfFileEx, OpenFileMappingW, PAGE_NOACCESS, PAGE_READWRITE, UnmapViewOfFile, VirtualAlloc2,
    VirtualFree,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};

const BIG: usize = 2 << 20;
/// The helper's list: how many sections it made, then the MiB of each.
const LIST: &str = "Global\\hle-big-heaps";
/// Its sections, with their number after it.
const SECTION: &str = "Global\\hle-big-heap-";

/// Which heaps `HLE_BIG_HEAPS` asks for.
#[derive(Debug, PartialEq, Eq)]
enum Asked {
    Off,
    /// Every heap the title wants in 2 MiB pages, in the order it makes them.
    All,
    /// Those of these sizes in MiB.
    Sizes(Vec<usize>),
}

fn asked(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        None | Some("" | "0" | "off") => Asked::Off,
        Some("1" | "on") => Asked::All,
        Some(list) => Asked::Sizes(list.split(',').filter_map(|s| s.trim().parse().ok()).collect()),
    }
}

impl Asked {
    fn wants(&self, size: usize) -> bool {
        match self {
            Self::Off => false,
            Self::All => true,
            Self::Sizes(list) => list.contains(&(size >> 20)),
        }
    }
}

/// A section of 2 MiB pages, and how much of it is given out.
struct Section {
    handle: HANDLE,
    size: usize,
    used: usize,
}

// SAFETY: a handle is the process's, whichever thread uses it.
unsafe impl Send for Section {}

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(Some(0)).collect()
}

/// The helper's sections, held for the process's life; none without a
/// helper, or while another process of ours runs its title in them.
fn offered() -> Vec<Section> {
    // Held, on purpose, until the process ends: the pages are ours.
    // SAFETY: a NUL-terminated name.
    let turn = unsafe { CreateMutexW(std::ptr::null(), 0, wide("Global\\hle-big-heaps-in-use").as_ptr()) };
    // SAFETY: reads the calling thread's last error.
    let ours = !turn.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS;
    let mut sections = Vec::new();
    if ours {
        for (n, mb) in listed().into_iter().enumerate() {
            let name = wide(&format!("{SECTION}{n}"));
            // SAFETY: a NUL-terminated name.
            let handle = unsafe { OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE, 0, name.as_ptr()) };
            if !handle.is_null() {
                sections.push(Section { handle, size: mb << 20, used: 0 });
            }
        }
    }
    if sections.is_empty() && !turn.is_null() {
        // SAFETY: our handle.
        unsafe { CloseHandle(turn) };
    }
    sections
}

/// The MiB of each section the helper made.
fn listed() -> Vec<usize> {
    // SAFETY: a NUL-terminated name.
    let list = unsafe { OpenFileMappingW(FILE_MAP_READ, 0, wide(LIST).as_ptr()) };
    if list.is_null() {
        return Vec::new();
    }
    // SAFETY: a view of the helper's one page, read and let go.
    unsafe {
        let view = MapViewOfFile(list, FILE_MAP_READ, 0, 0, 4096);
        let mut out = Vec::new();
        if !view.Value.is_null() {
            let words = std::slice::from_raw_parts(view.Value as *const u32, 1024);
            out.extend(words[1..].iter().take(words[0] as usize).map(|&mb| mb as usize));
            UnmapViewOfFile(view);
        }
        CloseHandle(list);
        out
    }
}

/// A heap of `size` bytes, committed, zeroed and read-write, at a 2 MiB
/// border that `limits` (an address requirement) allows; on 2 MiB pages as
/// far as the helper's reach. None where it is not asked for, nothing is
/// offered, or the system refuses: the caller then makes it as before.
pub(super) fn take(size: usize, limits: &mut MEM_EXTENDED_PARAMETER) -> Option<usize> {
    static ASKED: OnceLock<Asked> = OnceLock::new();
    static OFFERED: OnceLock<Mutex<Vec<Section>>> = OnceLock::new();
    if size == 0 || !size.is_multiple_of(BIG) {
        return None;
    }
    if !ASKED.get_or_init(|| asked(std::env::var("HLE_BIG_HEAPS").ok().as_deref())).wants(size) {
        return None;
    }
    let sections = OFFERED.get_or_init(|| Mutex::new(offered()));
    let mut sections = sections.lock().unwrap_or_else(|e| e.into_inner());
    let done = place(size, limits, &mut sections, MEM_LARGE_PAGES);
    match done {
        Some((at, big)) => tracing::info!(
            at = format_args!("{at:#x}"),
            size_mb = size >> 20,
            big_mb = big >> 20,
            "title heap on 2 MiB pages (HLE_BIG_HEAPS)"
        ),
        None => tracing::warn!(
            size_mb = size >> 20,
            offered_mb = sections.iter().map(|s| s.size - s.used).sum::<usize>() >> 20,
            "title heap on 2 MiB pages: not done, it stays on 4 KiB ones (is the helper running?)"
        ),
    }
    done.map(|(at, _)| at)
}

/// [`take`]'s work: the heap's address and how much of it is on the
/// sections. Nothing is left behind where it fails.
fn place(size: usize, limits: &mut MEM_EXTENDED_PARAMETER, sections: &mut [Section], pages: u32) -> Option<(usize, usize)> {
    if sections.iter().all(|s| s.used == s.size) {
        return None;
    }
    // SAFETY: address space only, where the system likes within `limits`.
    let base = unsafe {
        VirtualAlloc2(GetCurrentProcess(), std::ptr::null(), size, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, PAGE_NOACCESS, limits, 1)
    } as usize;
    if base == 0 {
        return None;
    }
    // Splits the placeholder's first `len` bytes off at `at`; all of what is
    // left is one already.
    let split = |at: usize, len: usize| {
        // SAFETY: a part of the placeholder made above.
        at + len == base + size || unsafe { VirtualFree(at as *mut c_void, len, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER) } != 0
    };
    let mut at = base;
    for s in sections.iter_mut() {
        let len = (s.size - s.used).min(base + size - at);
        if len == 0 {
            continue;
        }
        if !split(at, len) {
            break;
        }
        // Windows refuses a view on 2 MiB pages in place of a placeholder
        // (error 87), so the piece is freed and mapped at its address.
        // SAFETY: our placeholder; a view of a section of ours, at a free
        // address or none.
        let view = unsafe {
            VirtualFree(at as *mut c_void, 0, MEM_RELEASE);
            MapViewOfFileEx(s.handle, FILE_MAP_READ | FILE_MAP_WRITE | pages, (s.used as u64 >> 32) as u32, s.used as u32, len, at as *const c_void)
        };
        if view.Value.is_null() {
            let error = std::io::Error::last_os_error();
            tracing::warn!(len, %error, "title heap on 2 MiB pages: a section could not be mapped");
            // The rest of the address space is a piece of its own: ordinary
            // memory fills each.
            if !fill(at, len, 0) {
                return give_up(base, at, size);
            }
            at += len;
            continue;
        }
        // Another run of the title may have used these pages before.
        // SAFETY: the view just mapped, all of it ours.
        unsafe { std::ptr::write_bytes(at as *mut u8, 0, len) };
        s.used += len;
        at += len;
    }
    let end = base + size;
    if at < end && !fill(at, end - at, MEM_REPLACE_PLACEHOLDER) {
        return give_up(base, at, size);
    }
    // SAFETY: a question about our own sections.
    Some((base, sections_in(base, size)))
}

/// Ordinary committed memory at `[at, at + len)`: in place of our placeholder
/// (`MEM_REPLACE_PLACEHOLDER`), or where nothing is.
fn fill(at: usize, len: usize, replace: u32) -> bool {
    // SAFETY: our placeholder, or a free address.
    let got = unsafe {
        VirtualAlloc2(GetCurrentProcess(), at as *const c_void, len, MEM_RESERVE | MEM_COMMIT | replace, PAGE_READWRITE, std::ptr::null_mut(), 0)
    };
    !got.is_null()
}

/// How much of `[base, base + size)` is mapped from sections.
fn sections_in(base: usize, size: usize) -> usize {
    use windows_sys::Win32::System::Memory::{MEM_MAPPED, MEMORY_BASIC_INFORMATION, VirtualQuery};
    let (mut at, mut big) = (base, 0);
    while at < base + size {
        let mut info = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: a question about our own address space.
        if unsafe { VirtualQuery(at as *const c_void, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) } == 0 {
            break;
        }
        if info.Type == MEM_MAPPED {
            big += info.RegionSize;
        }
        at = info.BaseAddress as usize + info.RegionSize;
    }
    big
}

/// Gives back what [`place`] made up to `at` and the rest of the address
/// space. The sections' pages stay counted as used: they are not offered
/// again to a later heap.
fn give_up(base: usize, at: usize, size: usize) -> Option<(usize, usize)> {
    use windows_sys::Win32::System::Memory::{MEM_FREE, MEM_MAPPED, MEMORY_BASIC_INFORMATION, VirtualQuery};
    let mut p = base;
    while p < base + size {
        let mut info = MEMORY_BASIC_INFORMATION::default();
        // SAFETY: a question about, and the release of, what this module
        // made and nothing uses.
        unsafe {
            if VirtualQuery(p as *const c_void, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) == 0 {
                break;
            }
            if info.Type == MEM_MAPPED {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: info.AllocationBase });
            } else if info.State != MEM_FREE {
                VirtualFree(info.AllocationBase, 0, MEM_RELEASE);
            }
        }
        p = info.BaseAddress as usize + info.RegionSize;
    }
    tracing::warn!(at = format_args!("{at:#x}"), error = %std::io::Error::last_os_error(), "title heap on 2 MiB pages: given up");
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Memory::{
        CreateFileMappingW, MEM_ADDRESS_REQUIREMENTS, MemExtendedParameterAddressRequirements, SEC_COMMIT,
    };

    fn with_limits<R>(f: impl FnOnce(&mut MEM_EXTENDED_PARAMETER) -> R) -> R {
        let mut r = MEM_ADDRESS_REQUIREMENTS {
            LowestStartingAddress: (1usize << 32) as *mut c_void,
            HighestEndingAddress: ((1usize << 40) - 1) as *mut c_void,
            Alignment: BIG,
        };
        let mut p = MEM_EXTENDED_PARAMETER::default();
        p.Anonymous1._bitfield = MemExtendedParameterAddressRequirements as u64;
        p.Anonymous2.Pointer = (&raw mut r).cast();
        f(&mut p)
    }

    /// Ordinary sections in the helper's place, dirty ones.
    fn sections(sizes: &[usize]) -> Vec<Section> {
        sizes
            .iter()
            .map(|&mb| {
                // SAFETY: a new section, written once through a view of its own.
                let handle = unsafe { CreateFileMappingW(INVALID_HANDLE_VALUE, std::ptr::null(), PAGE_READWRITE | SEC_COMMIT, 0, (mb << 20) as u32, std::ptr::null()) };
                assert!(!handle.is_null());
                // SAFETY: as above.
                unsafe {
                    let v = MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, 0);
                    std::ptr::write_bytes(v.Value as *mut u8, 0xAB, mb << 20);
                    UnmapViewOfFile(v);
                }
                Section { handle, size: mb << 20, used: 0 }
            })
            .collect()
    }

    fn whole_and_clean(at: usize, size: usize) {
        assert_eq!(at % BIG, 0);
        // SAFETY: the heap just made.
        let words = unsafe { std::slice::from_raw_parts_mut(at as *mut u64, size / 8) };
        assert!(words.iter().all(|&w| w == 0));
        words.iter_mut().enumerate().for_each(|(i, w)| *w = i as u64);
        assert!(words.iter().enumerate().all(|(i, &w)| w == i as u64));
    }

    #[test]
    fn the_switch_names_heaps_by_size() {
        assert_eq!(asked(None), Asked::Off);
        assert!(!asked(Some("0")).wants(1172 << 20));
        assert!(asked(Some("1")).wants(1172 << 20));
        let two = asked(Some("1172, 596"));
        assert!(two.wants(0x4940_0000) && two.wants(0x2540_0000) && !two.wants(0x2330_0000));
    }

    #[test]
    fn heaps_lie_on_the_sections_then_on_ordinary_memory() {
        let mut s = sections(&[6, 2, 8]);
        let (a, big) = with_limits(|l| place(6 << 20, l, &mut s, 0)).unwrap();
        assert_eq!((big, s[0].used, s[1].used), (6 << 20, 6 << 20, 0));
        whole_and_clean(a, 6 << 20);
        let (b, big) = with_limits(|l| place(4 << 20, l, &mut s, 0)).unwrap();
        assert_eq!((big, s[1].used, s[2].used), (4 << 20, 2 << 20, 2 << 20));
        whole_and_clean(b, 4 << 20);
        let (c, big) = with_limits(|l| place(20 << 20, l, &mut s, 0)).unwrap();
        assert_eq!(big, 6 << 20);
        whole_and_clean(c, 20 << 20);
        assert!(with_limits(|l| place(4 << 20, l, &mut s, 0)).is_none());
        for (at, size) in [(a, 6 << 20), (b, 4 << 20), (c, 20 << 20)] {
            give_up(at, at, size);
        }
    }

    /// With the helper running: the same reads, in an order of the game's
    /// kind, on 4 KiB and on 2 MiB pages.
    #[test]
    #[ignore = "needs the helper's sections"]
    fn the_helpers_pages_are_quicker() {
        let mut s = offered();
        let offered: usize = s.iter().map(|s| s.size).sum();
        println!("{} MB offered in {} sections", offered >> 20, s.len());
        let size = offered.min(1172 << 20);
        let (big, on) = with_limits(|l| place(size, l, &mut s, MEM_LARGE_PAGES)).unwrap();
        assert_eq!(on, size);
        whole_and_clean(big, size);
        let small = with_limits(|l| {
            // SAFETY: new memory.
            unsafe { VirtualAlloc2(GetCurrentProcess(), std::ptr::null(), size, MEM_RESERVE | MEM_COMMIT, PAGE_READWRITE, l, 1) }
        }) as usize;
        whole_and_clean(small, size);
        let stop = std::sync::atomic::AtomicBool::new(false);
        for busy in [0, 6] {
            stop.store(false, std::sync::atomic::Ordering::Relaxed);
            std::thread::scope(|scope| {
                for k in 0..busy {
                    let stop = &stop;
                    scope.spawn(move || {
                        let (mut x, mut a) = (0x9E37_79B9_7F4A_7C15u64 ^ ((k + 1) * 77), 0u64);
                        while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                            for _ in 0..4096 {
                                x ^= x << 13;
                                x ^= x >> 7;
                                x ^= x << 17;
                                // SAFETY: inside the heap on 4 KiB pages.
                                a = a.wrapping_add(unsafe { *((small + (x as usize % (size / 64)) * 64 + 8) as *const u64) });
                            }
                        }
                        std::hint::black_box(a);
                    });
                }
                for (name, base) in [("4 KiB", small), ("2 MiB", big), ("4 KiB", small), ("2 MiB", big)] {
                    // One line in every page, each line naming the next.
                    let n = size / 4096;
                    let mut order: Vec<usize> = (0..n).collect();
                    let mut x = 88_172_645_463_325_252u64;
                    for i in (1..n).rev() {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        order.swap(i, (x % (i as u64 + 1)) as usize);
                    }
                    let line = |p: usize| base + p * 4096 + p * 7 % 64 * 64;
                    for i in 0..n {
                        // SAFETY: inside the heap.
                        unsafe { *(line(order[i]) as *mut usize) = line(order[(i + 1) % n]) };
                    }
                    let (mut p, t) = (line(order[0]), std::time::Instant::now());
                    for _ in 0..n * 2 {
                        // SAFETY: a line written above.
                        p = unsafe { *(p as *const usize) };
                    }
                    std::hint::black_box(p);
                    println!("{busy} busy threads, {name} pages: {:.1} ns a read", t.elapsed().as_secs_f64() * 1e9 / (n * 2) as f64);
                }
                stop.store(true, std::sync::atomic::Ordering::Relaxed);
            });
        }
    }
}
