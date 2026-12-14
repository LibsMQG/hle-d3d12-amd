//! The title's program on larger pages (`HLE_BIG_CODE`).
//!
//! The Windows loader maps the title's image from its file in 4 KiB pages.
//! The title's code is 95 MB and its threads run all over it: thousands of
//! pages are in use at once and the processor holds translations for a few
//! hundred, so many calls wait for a page walk. The console runs it from
//! 2 MiB pages, 48 in all.
//!
//! [`settle`] puts the mapped image on larger pages at the address it has:
//! the same bytes, the loader's books (its module entry, unwind tables and
//! static TLS) untouched.
//!
//! - 2 MiB pages for the code: Windows gives them only to an account with
//!   the right to lock pages, which a program started the normal way does
//!   not have, even an administrator's. But a process may *map* a section
//!   of such pages that another one made, with no right at all. So a helper
//!   makes the section [`SECTION`] and this process maps it.
//! - Where there is no such section, 64 KiB pages, which need no right.
//!   They pay for code in use up to some 16 MB.
//! - The rest of the image (its constants and variables) goes to 64 KiB
//!   pages in either case, with the protection each part had.
//!
//! Windows changes no protection inside 2 MiB pages, so that code stays
//! writable and [`protect`] answers for it: the hooks placed on the title
//! go through it.

use std::ffi::c_void;
use std::sync::OnceLock;

use anyhow::{Result, bail};
use hle_pe::ImageInfo;
use windows_sys::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE};
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    FILE_MAP_EXECUTE, FILE_MAP_READ, FILE_MAP_WRITE, MEM_COMMIT, MEM_RESERVE, MEMORY_BASIC_INFORMATION,
    MapViewOfFileEx, OpenFileMappingW, PAGE_EXECUTE_READWRITE, PAGE_EXECUTE_WRITECOPY, PAGE_NOACCESS,
    PAGE_READONLY, PAGE_READWRITE, PAGE_WRITECOPY,
    UnmapViewOfFile, VirtualAlloc, VirtualProtect, VirtualQuery,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, GetCurrentProcess};

/// The section of 2 MiB pages a helper offers.
const SECTION: &str = "Global\\hle-big-pages";
const BIG: usize = 2 << 20;
/// What an address range is reserved in.
const GRANULE: usize = 64 << 10;
/// `VirtualAlloc`'s 64 KiB pages (`MEM_64K_PAGES`: large pages and physical).
const PAGES_64K: u32 = 0x2040_0000;
/// `MapViewOfFileEx`'s large pages (`FILE_MAP_LARGE_PAGES`).
const VIEW_LARGE: u32 = 0x2000_0000;
const SCN_MEM_EXECUTE: u32 = 0x2000_0000;

/// The title's code on 2 MiB pages, first and past the last address.
static CODE: OnceLock<(usize, usize)> = OnceLock::new();

/// What `HLE_BIG_CODE` asks: nothing, 64 KiB pages, or 2 MiB where offered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Asked {
    Off,
    Pages64K,
    Pages2M,
}

fn asked(value: Option<&str>) -> Asked {
    match value.map(str::trim) {
        Some("1" | "on" | "2m") => Asked::Pages2M,
        Some("64k") => Asked::Pages64K,
        _ => Asked::Off,
    }
}

/// [`VirtualProtect`], which refuses any part of a 2 MiB page: the title's
/// code there is writable and executable already, so there is nothing to do.
///
/// # Safety
/// As `VirtualProtect`.
pub unsafe fn protect(at: usize, len: usize, protection: u32, old: &mut u32) -> i32 {
    let (from, to) = CODE.get().copied().unwrap_or((0, 0));
    let end = at + len;
    if at >= to || end <= from {
        // SAFETY: the caller's range.
        return unsafe { VirtualProtect(at as *const _, len, protection, old) };
    }
    // What lies before and after the big pages is protected as asked; the
    // old protection reported is that of its first part.
    let mut done = 1;
    *old = PAGE_EXECUTE_READWRITE;
    for (a, b) in [(to, end), (at, from)] {
        if a < b {
            // SAFETY: a part of the caller's range.
            done &= unsafe { VirtualProtect(a as *const _, b - a, protection, old) };
        }
    }
    done
}

/// A run of pages of the image with one protection.
#[derive(Debug, PartialEq, Eq)]
struct Run {
    at: usize,
    len: usize,
    protection: u32,
}

/// The image's pages at `base`, in order; none if a part is not committed.
fn runs(base: usize, size: usize) -> Option<Vec<Run>> {
    let (mut at, end, mut out) = (base, base + size, Vec::new());
    while at < end {
        // SAFETY: plain data; a question about our own address space.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: as above.
        let got = unsafe { VirtualQuery(at as *const c_void, &mut info, size_of::<MEMORY_BASIC_INFORMATION>()) };
        if got == 0 || info.State != MEM_COMMIT || info.AllocationBase as usize != base {
            return None;
        }
        let len = (info.BaseAddress as usize + info.RegionSize).min(end) - at;
        // Private memory is no copy of a file: what was copied when written
        // is written in place.
        let protection = match info.Protect {
            PAGE_WRITECOPY => PAGE_READWRITE,
            PAGE_EXECUTE_WRITECOPY => PAGE_EXECUTE_READWRITE,
            p => p,
        };
        out.push(Run { at, len, protection });
        at += len;
    }
    Some(out)
}

/// The whole 2 MiB pages inside the code `[start, end)`.
fn whole_pages(start: usize, end: usize) -> Option<(usize, usize)> {
    let (from, to) = (start.next_multiple_of(BIG), end / BIG * BIG);
    (from < to).then_some((from, to))
}

fn wide(name: &str) -> Vec<u16> {
    name.encode_utf16().chain(Some(0)).collect()
}

/// The helper's section for `len` bytes of code, filled with those at
/// `from`. None if there is none, it is too small, or another process of
/// ours runs its title from it.
fn offered(name: &str, from: usize, len: usize) -> Option<HANDLE> {
    // Held, on purpose, until the process ends: the section's bytes are ours.
    // SAFETY: a NUL-terminated name.
    let turn = unsafe { CreateMutexW(std::ptr::null(), 0, wide(&format!("{name}-in-use")).as_ptr()) };
    // SAFETY: reads the calling thread's last error.
    if turn.is_null() || unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return None;
    }
    let close = || {
        // SAFETY: our handle.
        unsafe { CloseHandle(turn) };
        None
    };
    // SAFETY: a NUL-terminated name.
    let section = unsafe { OpenFileMappingW(FILE_MAP_READ | FILE_MAP_WRITE | FILE_MAP_EXECUTE, 0, wide(name).as_ptr()) };
    if section.is_null() {
        return close();
    }
    // The bytes go in through a view of their own, so that a section that
    // cannot be used is found before the image is taken apart.
    let view = map(section, 0, len);
    if view == 0 {
        // SAFETY: our handle.
        unsafe { CloseHandle(section) };
        return close();
    }
    // SAFETY: `len` bytes of the mapped image into a view of as many.
    unsafe {
        std::ptr::copy_nonoverlapping(from as *const u8, view as *mut u8, len);
        unmap(view);
    }
    Some(section)
}

/// A view of the first `len` bytes of `section` on its 2 MiB pages, at `at`
/// (0: where the system likes); 0 if refused.
fn map(section: HANDLE, at: usize, len: usize) -> usize {
    let access = FILE_MAP_READ | FILE_MAP_WRITE | FILE_MAP_EXECUTE | VIEW_LARGE;
    // SAFETY: a new view; `at` is free or the call fails.
    unsafe { MapViewOfFileEx(section, access, 0, 0, len, at as *const c_void) }.Value as usize
}

/// # Safety
/// `at` is a view of ours nothing uses.
unsafe fn unmap(at: usize) -> bool {
    use windows_sys::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS;
    // SAFETY: by contract.
    unsafe { UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: at as *mut c_void }) != 0 }
}

/// Puts the image `info` describes on larger pages where `HLE_BIG_CODE`
/// asks for them. An error only where the image was taken apart and could
/// not be put together again.
///
/// # Safety
/// `base` is that image, just mapped by the Windows loader; nothing runs in
/// it or looks at it.
pub(crate) unsafe fn settle(base: usize, info: &ImageInfo) -> Result<()> {
    let asked = asked(std::env::var("HLE_BIG_CODE").ok().as_deref());
    if asked == Asked::Off {
        return Ok(());
    }
    // SAFETY: by contract.
    let Some(done) = (unsafe { settle_on(base, info, asked, SECTION) })? else {
        tracing::warn!("title code on larger pages: not done, the image stays as Windows mapped it");
        return Ok(());
    };
    tracing::info!(
        code_2m_mb = (done.1 - done.0) >> 20,
        image_mb = info.size_of_image >> 20,
        "title code on larger pages (HLE_BIG_CODE): {}",
        if done.0 < done.1 { "2 MiB pages from the helper, the rest 64 KiB" } else { "64 KiB pages, no 2 MiB ones offered" }
    );
    if done.0 < done.1 {
        let _ = CODE.set(done);
    }
    Ok(())
}

/// [`settle`]'s work: the range on 2 MiB pages (empty for none); None with
/// the image left alone.
unsafe fn settle_on(base: usize, info: &ImageInfo, asked: Asked, name: &str) -> Result<Option<(usize, usize)>> {
    let size = info.size_of_image as usize;
    let Some(runs) = runs(base, size) else { return Ok(None) };
    let code = info.sections.iter().find(|s| s.characteristics & SCN_MEM_EXECUTE != 0);
    let big = code
        .filter(|_| asked == Asked::Pages2M)
        .and_then(|s| whole_pages(base + s.rva as usize, base + (s.rva + s.virtual_size) as usize))
        .and_then(|(from, to)| Some((offered(name, from, to - from)?, from, to)));
    // Sections the linker left for its own use are mapped with no access.
    for run in runs.iter().filter(|r| r.protection == PAGE_NOACCESS) {
        let mut old = 0;
        // SAFETY: a part of the image nothing uses.
        if unsafe { VirtualProtect(run.at as *const c_void, run.len, PAGE_READONLY, &mut old) } == 0 {
            return Ok(None);
        }
    }
    // SAFETY: the whole image is committed (`runs`) and readable now.
    let bytes = unsafe { std::slice::from_raw_parts(base as *const u8, size) }.to_vec();
    // SAFETY: nothing uses the image, by contract.
    if !unsafe { unmap(base) } {
        return Ok(None);
    }
    let end = base + size.next_multiple_of(GRANULE);
    let mut done = (end, end);
    if let Some((section, from, to)) = big {
        if map(section, from, to - from) == from {
            done = (from, to);
        }
        // SAFETY: our handle; the view keeps the section.
        unsafe { CloseHandle(section) };
    }
    for (from, to) in [(base, done.0), (done.1, end)] {
        if from == to {
            continue;
        }
        let take = |kind| {
            // SAFETY: new memory at an address that was the image's.
            unsafe { VirtualAlloc(from as *const c_void, to - from, MEM_RESERVE | MEM_COMMIT | kind, PAGE_READWRITE) }
        };
        if take(PAGES_64K).is_null() && take(0).is_null() {
            bail!("the title's image lost its address {from:#x} while moved to larger pages (HLE_BIG_CODE=0 leaves it): {}",
                std::io::Error::last_os_error());
        }
        let len = to.min(base + size) - from;
        // SAFETY: `len` bytes of ours, just made.
        unsafe { std::ptr::copy_nonoverlapping(bytes[from - base..].as_ptr(), from as *mut u8, len) };
    }
    for run in &runs {
        for (a, b) in [(run.at, (run.at + run.len).min(done.0)), (run.at.max(done.1), run.at + run.len)] {
            let mut old = 0;
            // SAFETY: a part of the image outside the 2 MiB pages.
            if a < b && unsafe { VirtualProtect(a as *const c_void, b - a, run.protection, &mut old) } == 0 {
                bail!("the title's image could not be protected again at {a:#x}: {}", std::io::Error::last_os_error());
            }
        }
    }
    // SAFETY: our process, our image.
    unsafe { FlushInstructionCache(GetCurrentProcess(), base as *const c_void, size) };
    Ok(Some(done))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Diagnostics::Debug::RtlLookupFunctionEntry;
    use windows_sys::Win32::System::LibraryLoader::{DONT_RESOLVE_DLL_REFERENCES, GetProcAddress, LoadLibraryExW};

    /// A module mapped from a file of its own name, none of its code run.
    fn mapped(path: &std::path::Path) -> (usize, ImageInfo) {
        let info = ImageInfo::parse(&std::fs::read(path).unwrap()).unwrap();
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        // SAFETY: a NUL-terminated path; nothing of the module is run.
        let module = unsafe { LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), DONT_RESOLVE_DLL_REFERENCES) };
        assert!(!module.is_null(), "{}", std::io::Error::last_os_error());
        (module as usize, info)
    }

    /// The image's bytes, protections and unwind tables are what they were.
    fn same(base: usize, info: &ImageInfo, asked: Asked) -> (usize, usize) {
        let size = info.size_of_image as usize;
        let shape = runs(base, size).unwrap();
        // SAFETY: the parts of the mapped image that can be read.
        let bytes = || shape.iter().filter(|r| r.protection != PAGE_NOACCESS).flat_map(|r| unsafe { std::slice::from_raw_parts(r.at as *const u8, r.len) }.iter().copied()).collect::<Vec<u8>>();
        let before = bytes();
        let code = info.sections.iter().find(|s| s.characteristics & SCN_MEM_EXECUTE != 0).unwrap();
        let unwound = |at: usize| {
            let mut found = 0;
            // SAFETY: a question about an address.
            let entry = unsafe { RtlLookupFunctionEntry(at as u64, &mut found, std::ptr::null_mut()) };
            (entry as usize, found as usize)
        };
        let probes: Vec<usize> = (0..200).map(|k| base + code.rva as usize + code.virtual_size as usize / 200 * k).collect();
        let entries: Vec<_> = probes.iter().map(|&at| unwound(at)).collect();
        assert!(entries.iter().any(|e| e.0 != 0));
        let started = std::time::Instant::now();
        // SAFETY: nothing uses the module.
        let done = unsafe { settle_on(base, info, asked, SECTION) }.unwrap().expect("settled");
        println!("{} MB moved in {:?}, {} MB on 2 MiB pages", size >> 20, started.elapsed(), (done.1 - done.0) >> 20);
        assert!(bytes() == before, "other bytes");
        assert_eq!(probes.iter().map(|&at| unwound(at)).collect::<Vec<_>>(), entries);
        for run in &shape {
            for at in [run.at, run.at + run.len - 1] {
                // SAFETY: plain data; a question about our address space.
                let mut now: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
                // SAFETY: as above.
                unsafe { VirtualQuery(at as *const c_void, &mut now, size_of::<MEMORY_BASIC_INFORMATION>()) };
                let big = (done.0..done.1).contains(&at);
                assert_eq!(now.Protect, if big { PAGE_EXECUTE_READWRITE } else { run.protection }, "{at:#x}");
            }
        }
        done
    }

    /// Where each protection begins in a range, and which it is.
    fn runs_of(start: usize, len: usize) -> Vec<(usize, u32)> {
        let (mut at, mut out) = (start, Vec::<(usize, u32)>::new());
        while at < start + len {
            // SAFETY: plain data; a question about our address space.
            let mut now: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
            // SAFETY: as above.
            unsafe { VirtualQuery(at as *const c_void, &mut now, size_of::<MEMORY_BASIC_INFORMATION>()) };
            if out.last().is_none_or(|r| r.1 != now.Protect) {
                out.push((at, now.Protect));
            }
            at = now.BaseAddress as usize + now.RegionSize;
        }
        out
    }

    #[test]
    fn the_switch_names_the_pages() {
        assert_eq!([None, Some("0"), Some("64k"), Some("1"), Some("2m")].map(asked),
            [Asked::Off, Asked::Off, Asked::Pages64K, Asked::Pages2M, Asked::Pages2M]);
    }

    #[test]
    fn only_whole_big_pages_of_the_code_count() {
        assert_eq!(whole_pages(0x1000, 0x5f41000), Some((0x20_0000, 0x5e0_0000)));
        assert_eq!(whole_pages(0x1000, 0x1f_ffff), None);
        assert_eq!(whole_pages(0x40_0000, 0x60_0000), Some((0x40_0000, 0x60_0000)));
    }

    #[test]
    fn a_module_moved_to_64k_pages_is_the_same_module() {
        let dir = std::env::temp_dir().join(format!("hle-bigcode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("moved.dll");
        std::fs::copy("C:/Windows/System32/vcruntime140.dll", &path).unwrap();
        let (base, info) = mapped(&path);
        same(base, &info, Asked::Pages64K);
        // Its code runs, and is patched, where it was.
        // SAFETY: the module is mapped still, by the loader's books.
        let f = unsafe { GetProcAddress(base as _, c"memchr".as_ptr().cast()) }.unwrap();
        // SAFETY: `memchr`, which needs nothing of its module.
        let find: extern "C" fn(*const u8, i32, usize) -> *const u8 = unsafe { std::mem::transmute(f) };
        let text = b"larger pages";
        assert_eq!(find(text.as_ptr(), i32::from(b'p'), text.len()), text[7..].as_ptr());
        let at = f as usize;
        // SAFETY: its first bytes, which nothing is running.
        let old = unsafe { std::slice::from_raw_parts(at as *const u8, 6) }.to_vec();
        // mov eax, 7; ret
        // SAFETY: as above.
        unsafe { crate::patch(at, &old, &[0xB8, 7, 0, 0, 0, 0xC3]) }.unwrap();
        assert_eq!(find(text.as_ptr(), 0, 0) as usize, 7);
    }

    /// The title's own prepared image (`HLE_TEST_IMAGE`), moved; on 2 MiB
    /// pages while a helper offers them.
    #[test]
    #[ignore = "needs a prepared title image"]
    fn the_title_moved_to_larger_pages_is_the_same() {
        let (base, info) = mapped(std::path::Path::new(&std::env::var("HLE_TEST_IMAGE").unwrap()));
        let done = same(base, &info, asked(std::env::var("HLE_BIG_CODE").ok().as_deref()));
        let _ = CODE.set(done);
        // The whole code made writable and given back, as a move of title
        // data does (`crate::relocate::move_data`).
        let code = info.sections.iter().find(|s| s.characteristics & SCN_MEM_EXECUTE != 0).unwrap();
        let (start, len) = (base + code.rva as usize, code.virtual_size as usize);
        let before = runs_of(start, len);
        let mut old = 0;
        // SAFETY: the title's code, which never runs here.
        unsafe {
            assert_ne!(protect(start, len, PAGE_EXECUTE_READWRITE, &mut old), 0);
            assert!(runs_of(start, len).iter().all(|r| r.1 == PAGE_EXECUTE_READWRITE));
            assert_ne!(protect(start, len, old, &mut old), 0);
        }
        assert_eq!(runs_of(start, len), before);
        // A hook is placed in, before and across the big pages.
        let places = if done.0 < done.1 { vec![done.0 + 64, done.0 - 2, done.1 - 2, base + 0x1010] } else { vec![base + 0x1010] };
        for at in places {
            // SAFETY: the title's code, which never runs here.
            let old = unsafe { std::slice::from_raw_parts(at as *const u8, 5) }.to_vec();
            // SAFETY: as above.
            unsafe { crate::patch(at, &old, &[1, 2, 3, 4, 5]) }.unwrap();
            // SAFETY: as above.
            assert_eq!(unsafe { std::slice::from_raw_parts(at as *const u8, 5) }, [1, 2, 3, 4, 5]);
        }
    }
}
