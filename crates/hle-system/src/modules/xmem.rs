//! `xmem.dll`: console memory, served from host memory. The GPU side works
//! from CPU addresses (unified memory), so memory types and bandwidth
//! classes change nothing here; what constrains addresses (alignment,
//! 2 MiB pages, address-bit limits) is honoured.
#![allow(non_snake_case)]
// Title code calls these through its import table, passing pointers the real
// API would trust.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::alloc::{Layout, alloc, dealloc};
use std::collections::{BTreeMap, HashMap};
use std::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard};

use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_COMMITMENT_LIMIT, HANDLE, INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, MEM_ADDRESS_REQUIREMENTS, MEM_COMMIT, MEM_EXTENDED_PARAMETER,
    MEM_PRESERVE_PLACEHOLDER, MEM_RELEASE, MEM_REPLACE_PLACEHOLDER, MEM_RESERVE,
    MEM_RESERVE_PLACEHOLDER, MEMORY_BASIC_INFORMATION, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile3,
    MemExtendedParameterAddressRequirements, PAGE_NOACCESS, PAGE_READWRITE, SEC_COMMIT,
    SEC_RESERVE, UnmapViewOfFile2, VirtualAlloc, VirtualAlloc2, VirtualFree, VirtualQueryEx,
};
use windows_sys::Win32::System::ProcessStatus::{
    K32GetPerformanceInfo, K32GetProcessMemoryInfo, PERFORMANCE_INFORMATION,
    PROCESS_MEMORY_COUNTERS,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;
use windows_sys::core::BOOL;

use crate::{HleModule, hle_export};

const MIB: usize = 1 << 20;

/// Whether we run under Wine (its ntdll exports `wine_get_version`).
pub(crate) fn on_wine() -> bool {
    static WINE: LazyLock<bool> = LazyLock::new(|| {
        use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
        // SAFETY: plain lookups in ntdll, always loaded.
        unsafe {
            let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
            !ntdll.is_null() && GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()).is_some()
        }
    });
    *WINE
}

/// Standard memory the title has handed to the system.
static TRANSFERRED: AtomicUsize = AtomicUsize::new(0);

// Console additions to the host's flags.
/// 2 MiB pages; the host reads this bit as large pages, which need a
/// privilege.
const PAGES_2M: u32 = 0x2000_0000;
/// With `PAGES_2M`: 64 KiB pages; the host reads it as AWE memory.
const PAGES_64K_BIT: u32 = 0x40_0000;
const PAGES_64K: u32 = PAGES_2M | PAGES_64K_BIT;
/// The host's protection constants and `PAGE_GUARD`. Above them the console
/// adds GPU access bits (0x800-0x40000). Write-combining and uncached are
/// dropped too: our GPU side reads this memory through the CPU.
const HOST_PROTECTION: u32 = 0x1ff;
/// XMem flags of memory both processors reach: all of ours.
const GRAPHICS: u64 = 3;
/// XMem flag bit of 32-bit graphics memory.
const ADDRESS_32BIT: u64 = 4;
/// The host's write watching (not in windows-sys' memory module).
const MEM_WRITE_WATCH: u32 = 0x20_0000;

/// The addresses XMem `flags` allow, first and last: the low 4 GiB for
/// 32-bit memory; else from 4 GiB (kept for 32-bit requests, which the
/// title's big pools would otherwise crowd out) up to 46 down to 40 bits
/// from the field at bit 12, or 40 bits without one: the console keeps
/// title memory there, and its ray-tracing structures must be (
/// the title's BVH builder refuses one above; the title asks for its GPU heap
/// with no field). Decision 0001.
fn address_range(flags: u64) -> (usize, usize) {
    let bits = match (flags & ADDRESS_32BIT, flags >> 12 & 7) {
        (0, 0) => 40,
        (0, field) => 47 - field,
        _ => return (0, u32::MAX as usize),
    };
    (1 << 32, (1 << bits) - 1)
}

/// The end of the space 32-bit memory has to fit in.
const FOUR_GIB: usize = 1 << 32;

/// Address space below 4 GiB held for the title's 32-bit memory
/// (`HLE_LOW_HOLD=1`; off by default). Shortly after it starts, the
/// title reserves its 32-bit graphics memory in one piece of 185 MB (kind
/// 0x42000, flags 7). By then the host's own allocations (its DLLs, the
/// driver's, overlays', heaps) may have spread over the low 4 GiB, and on
/// such a PC the reservation is refused ("XMemVirtualAlloc refused", flags
/// 0x7, os error 8) and the title stops before its first frame, at every
/// start. With the switch on, [`hold_low_address_space`] reserves a stretch
/// before the host maps anything (address space only: nothing committed,
/// no memory used), and the title's first 32-bit request gives it back just
/// before it asks, so it finds room. On the PC the numbers in
/// `docs/tuning.md` come from, the piece found room in each of 38 runs read
/// (somewhere from 0x280000 to 0x3f400000: the system picks the place).
const LOW_HOLD: usize = 192 * MIB;

/// Where the held stretch starts (0: none held).
static LOW_HELD: AtomicUsize = AtomicUsize::new(0);

/// Whether `HLE_LOW_HOLD` asks for the hold: `1` does; anything else,
/// or nothing, does not.
fn low_hold_asked(value: Option<&std::ffi::OsStr>) -> bool {
    value.is_some_and(|v| v == "1")
}

/// Holds [`LOW_HOLD`] below 4 GiB for the title's 32-bit memory when
/// `HLE_LOW_HOLD=1`. Call once, before the host maps anything.
pub fn hold_low_address_space() {
    if !low_hold_asked(std::env::var_os("HLE_LOW_HOLD").as_deref())
        || LOW_HELD.load(Ordering::Acquire) != 0
    {
        return;
    }
    match reserve_low(LOW_HOLD) {
        Some(at) => {
            LOW_HELD.store(at, Ordering::Release);
            tracing::info!(
                at = format_args!("{at:#x}"),
                mb = LOW_HOLD / MIB,
                "HLE_LOW_HOLD: address space below 4 GiB held for the title's 32-bit memory"
            );
        }
        None => tracing::warn!(
            mb = LOW_HOLD / MIB,
            "HLE_LOW_HOLD: no free stretch below 4 GiB could be held"
        ),
    }
}

/// Reserves (no access, nothing committed) the first free stretch of
/// `bytes` that ends at or below 4 GiB, looking up from 256 MiB, then from
/// 64 KiB, in steps of 16 MiB.
fn reserve_low(bytes: usize) -> Option<usize> {
    for start in [0x1000_0000, 0x1_0000] {
        let mut at: usize = start;
        while at + bytes <= FOUR_GIB {
            // SAFETY: a reservation at a fixed address, or none.
            let p = unsafe { VirtualAlloc(at as *const c_void, bytes, MEM_RESERVE, PAGE_NOACCESS) };
            if !p.is_null() {
                return Some(p as usize);
            }
            at += 16 * MIB;
        }
    }
    None
}

/// Releases a reservation [`reserve_low`] made, whole.
fn release_reservation(at: usize) -> bool {
    // SAFETY: a reservation of ours, which nothing has been placed in.
    unsafe { VirtualFree(at as *mut c_void, 0, MEM_RELEASE) != 0 }
}

/// Takes the stretch `held` names, if any, and releases it: where it was,
/// and whether it was released.
fn give_back(held: &AtomicUsize) -> Option<(usize, bool)> {
    match held.swap(0, Ordering::AcqRel) {
        0 => None,
        at => Some((at, release_reservation(at))),
    }
}

/// Gives the held stretch back, if one is held, so that the 32-bit request
/// about to be made can take its room.
fn release_low_hold() {
    if let Some((at, released)) = give_back(&LOW_HELD) {
        tracing::info!(
            at = format_args!("{at:#x}"),
            released,
            "HLE_LOW_HOLD: held space given back for the title's first 32-bit request"
        );
    }
}

pub extern "system" fn XMemVirtualAlloc(
    base: *mut c_void,
    size: usize,
    kind: u32,
    flags: u64,
    protect: u32,
) -> *mut c_void {
    // (`HLE_LOW_HOLD`) The title's first 32-bit request takes the room
    // held for it.
    if base.is_null() && flags & ADDRESS_32BIT != 0 {
        release_low_hold();
    }
    // (`HLE_SOFT_VIEWS`) The host acts on what it has mapped there.
    if !base.is_null() {
        soft::title_asks(base as usize, size);
    }
    let (lowest, highest) = address_range(flags);
    let mut requirements = MEM_ADDRESS_REQUIREMENTS {
        LowestStartingAddress: lowest as *mut c_void,
        HighestEndingAddress: highest as *mut c_void,
        Alignment: if kind & (PAGES_2M | PAGES_64K_BIT) == PAGES_2M {
            2 * MIB
        } else {
            0
        },
    };
    let asked = protect;
    let mut protect = match protect & HOST_PROTECTION {
        0 => PAGE_NOACCESS,
        p => p,
    };
    // A reservation of 64 KiB pages takes physical pages later
    // (`XMemMapPhysicalPages`); on the host only a placeholder can.
    // shortcut: committing part of such a reservation later would fail
    // (the title's 23 calls never do); replace that part of the
    // placeholder then.
    let placeholder = kind & PAGES_64K == PAGES_64K && kind & MEM_COMMIT == 0;
    if placeholder {
        if kind & MEM_REPLACE_PLACEHOLDER != 0 {
            // Part of a placeholder the title split: it stays one.
            return base;
        }
        protect = PAGE_NOACCESS;
    }
    let mut kind = kind & !(PAGES_2M | PAGES_64K_BIT);
    if placeholder {
        kind |= MEM_RESERVE | MEM_RESERVE_PLACEHOLDER;
    }
    let mut parameter = MEM_EXTENDED_PARAMETER::default();
    parameter.Anonymous1._bitfield = MemExtendedParameterAddressRequirements as u64;
    parameter.Anonymous2.Pointer = (&raw mut requirements).cast();
    // Address requirements apply to reservations at an address of our choice.
    let constrained = base.is_null();
    if constrained {
        kind |= MEM_RESERVE;
        // The GPU side copies only the pages the title wrote since its last
        // copy (`hle_gpu`, decision 0007); placeholders cannot be
        // watched (their physical-page views are copied whole).
        if kind & MEM_RESERVE_PLACEHOLDER == 0 {
            kind |= MEM_WRITE_WATCH;
        }
    }
    // SAFETY: the title's own arguments, cleaned of console bits; the
    // parameter points at `requirements`, which outlives the call.
    let at = unsafe {
        VirtualAlloc2(
            GetCurrentProcess(),
            base,
            size,
            kind,
            protect,
            if constrained {
                &mut parameter
            } else {
                std::ptr::null_mut()
            },
            constrained.into(),
        )
    };
    if at.is_null() {
        let error = std::io::Error::last_os_error();
        if kind & MEM_COMMIT != 0 {
            commit_refused(size, "virtual memory", error);
        } else {
            tracing::warn!(
                size,
                kind = format_args!("{kind:#x}"),
                flags = format_args!("{flags:#x}"),
                %error,
                "XMemVirtualAlloc refused"
            );
        }
    }
    if base.is_null() {
        tracing::debug!(
            size,
            kind = format_args!("{kind:#x}"),
            flags = format_args!("{flags:#x}"),
            at = format_args!("{at:p}"),
            "XMemVirtualAlloc"
        );
    }
    if !at.is_null() && !placeholder {
        hle_gpu::title_memory_allocated(at as usize, size);
    }
    // A new reservation, for the GPU side's per-area counts (diagnostics,
    // `HLE_CHANGED_BYTES`), with what the title asked for.
    if base.is_null() && !at.is_null() {
        hle_gpu::title_memory_reserved(at as usize, size, asked);
    }
    // (The title asks for its 32-bit heap with kind 0x42000, without the
    // 64 KiB page bits: not `placeholder` above, though the host makes a
    // placeholder of it all the same.)
    if !at.is_null() && constrained && kind & MEM_COMMIT == 0 && flags & ADDRESS_32BIT != 0 {
        LOW_RESERVATIONS.lock().unwrap_or_else(|e| e.into_inner()).push((at as usize, size));
    }
    note_protection(asked, kind, flags, at as usize, size);
    at
}

/// What the title asks its memory to be (the console's protection, with the
/// bits that say how each processor reaches it: 0x200 uncached, 0x400
/// write-combined, 0x800 and on the GPU's): said for the 1st, 2nd, 4th.. time of
/// each, with how much so far. (For placing it: memory the CPU reaches
/// uncached or write-combined is memory it does not read.)
fn note_protection(protect: u32, kind: u32, flags: u64, at: usize, size: usize) {
    type Seen = std::collections::HashMap<(u32, u32, u64), (u64, usize)>;
    static SEEN: std::sync::Mutex<Option<Seen>> = std::sync::Mutex::new(None);
    let (n, bytes) = {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let e = seen.get_or_insert_with(Default::default).entry((protect, kind, flags)).or_default();
        *e = (e.0 + 1, e.1 + size);
        *e
    };
    if n.is_power_of_two() {
        tracing::info!(
            "title memory asked for as protection {protect:#x}, kind {kind:#x}, flags {flags:#x}: {n} times, {} MB, last {at:#x}+{size:#x}",
            bytes >> 20
        );
    }
}

/// `MEMORY_BASIC_INFORMATION` (the console's first 0x30 bytes are the
/// same), then the XMem flags and tag.
#[repr(C)]
pub struct BasicInformation {
    host: MEMORY_BASIC_INFORMATION,
    flags: u64,
    tag_code: u32,
    tag: [u8; 4],
}

// shortcut: every committed page reports graphics memory and no tag, since
// all of it is GPU-reachable here (the title's BVH builder, the
// only caller, wants graphics memory); remember the flags of
// `XMemVirtualAlloc` regions if a title tells CPU-only memory apart.
pub extern "system" fn XMemVirtualQuery(
    process: HANDLE,
    address: *const c_void,
    out: *mut BasicInformation,
) -> BOOL {
    let size = size_of::<MEMORY_BASIC_INFORMATION>();
    // (F10, `HLE_MAP_DEFER`) What the title asked for so far, as it asked.
    DEFER.before(address as usize, 1);
    // (`HLE_SOFT_VIEWS`) The host answers of what it has mapped.
    soft::title_asks(address as usize, 1);
    // SAFETY: the title passes room for the whole structure; the host
    // fails on a null one.
    unsafe {
        if VirtualQueryEx(process, address, out.cast(), size) == 0 {
            return 0;
        }
        let info = &mut *out;
        info.flags = if info.host.State == MEM_COMMIT {
            GRAPHICS
        } else {
            0
        };
        info.tag_code = 0;
        info.tag = [0; 4];
    }
    1
}

// `XMemAlloc` attributes: alignment as log2 (5 bits at 24, 4 bytes and up
// from 2), then the memory type, then bit 33: a 32-bit address.
const ALIGNMENT_SHIFT: u64 = 24;
const ALLOC_32BIT: u64 = 1 << 33;
/// Our block header: the block's size and alignment, just below the
/// pointer handed out.
const HEADER: usize = 2 * size_of::<usize>();

fn layout(size: usize, attributes: u64) -> Option<Layout> {
    // An alignment of at least 16 leaves room for the header.
    let align = 1usize << (attributes >> ALIGNMENT_SHIFT & 0x1f).max(4);
    Layout::from_size_align(size.checked_add(align)?, align).ok()
}

type AllocRoutine = extern "system" fn(usize, u64) -> *mut c_void;
type FreeRoutine = extern "system" fn(*mut c_void, u64);

/// The allocation and free routines the title's exe exports as
/// `__XMemAllocationHooks__` (the title does): `XMemAlloc` and
/// `XMemFree` call them, for the title's own calls and its middleware's;
/// the `…Default` exports do not.
fn hooks() -> [usize; 2] {
    static AT: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    let at = match AT.get() {
        Some(&at) => at,
        // Looked up once the title is mapped, which is before it runs.
        None => match crate::runtime::main_image() {
            Some(base) => *AT.get_or_init(|| {
                use windows_sys::Win32::System::LibraryLoader::GetProcAddress;
                // SAFETY: a mapped image and a NUL-terminated name.
                let at = unsafe {
                    GetProcAddress(base as _, c"__XMemAllocationHooks__".as_ptr().cast())
                }
                .map_or(0, |f| f as usize);
                tracing::info!(found = at != 0, "xmem allocation hooks");
                at
            }),
            None => 0,
        },
    };
    if at == 0 {
        return [0; 2];
    }
    // SAFETY: the export is two routine pointers.
    unsafe { (at as *const [usize; 2]).read() }
}

/// The title's general allocator, for middleware too: its hook if it has
/// one, else [`XMemAllocDefault`].
pub extern "system" fn XMemAlloc(size: usize, attributes: u64) -> *mut c_void {
    match hooks()[0] {
        0 => XMemAllocDefault(size, attributes),
        hook => {
            // SAFETY: the title's own routine of this type.
            let alloc: AllocRoutine = unsafe { std::mem::transmute(hook) };
            alloc(size, attributes)
        }
    }
}

/// See [`XMemAlloc`].
pub extern "system" fn XMemFree(address: *mut c_void, attributes: u64) {
    match hooks()[1] {
        0 => XMemFreeDefault(address, attributes),
        hook => {
            // SAFETY: the title's own routine of this type.
            let free: FreeRoutine = unsafe { std::mem::transmute(hook) };
            free(address, attributes)
        }
    }
}

/// The system allocator behind [`XMemAlloc`].
pub extern "system" fn XMemAllocDefault(size: usize, attributes: u64) -> *mut c_void {
    if attributes & ALLOC_32BIT != 0 {
        return XMemVirtualAlloc(
            std::ptr::null_mut(),
            size,
            MEM_RESERVE | MEM_COMMIT,
            GRAPHICS | ADDRESS_32BIT,
            PAGE_READWRITE,
        );
    }
    let Some(layout) = layout(size, attributes) else {
        return std::ptr::null_mut();
    };
    // shortcut: the host heap's addresses lie above 2^40, unlike the
    // console's; nothing seen builds ray-tracing structures in this memory
    // (the title uses its GPU heap). Sub-allocate from a
    // reservation below 2^40 if one does.
    // SAFETY: the layout has a non-zero size.
    let block = unsafe { alloc(layout) };
    if block.is_null() {
        tracing::warn!(size, "XMemAllocDefault: the host heap is out of memory");
        return block.cast();
    }
    // SAFETY: the block holds the alignment (at least the header) and then
    // `size` bytes.
    unsafe {
        let user = block.add(layout.align());
        user.sub(HEADER)
            .cast::<[usize; 2]>()
            .write([layout.size(), layout.align()]);
        user.cast()
    }
}

/// Frees what [`XMemAllocDefault`] returned, given the same attributes.
pub extern "system" fn XMemFreeDefault(address: *mut c_void, attributes: u64) {
    if address.is_null() {
        return;
    }
    // SAFETY: the address came from `XMemAlloc` with these attributes: a
    // whole reservation, or a header-prefixed block.
    unsafe {
        if attributes & ALLOC_32BIT != 0 {
            VirtualFree(address, 0, MEM_RELEASE);
            return;
        }
        let user = address.cast::<u8>();
        let [size, align] = user.sub(HEADER).cast::<[usize; 2]>().read();
        dealloc(
            user.sub(align),
            Layout::from_size_align_unchecked(size, align),
        );
    }
}

/// A retail console has no tools memory.
pub extern "system" fn XMemIsToolsMemAvailable() -> BOOL {
    0
}

// Physical pages: on the console, 64 KiB frames a title maps into its own
// reservations, at more than one address if it likes. Here each allocation
// is a pagefile-backed section (with `HLE_SECTION_MB`, one of more than 256
// MB is several, its page numbers following on from one to the next), its
// pages are 64 KiB slices of it, and a mapping is a view of consecutive
// slices of one section in place of a host placeholder.

const PAGE: usize = 64 << 10;

/// Allocations of at most this many pages stay one section with
/// `HLE_SECTION_MB` too: the title's 32-bit graphics heap (185 MB, its pages
/// taken in one call) has to be one stretch of one section for renderer port
/// 1 ([`arrange`], `hle_gpu`'s `port`).
const ONE_SECTION: usize = 256 * MIB / PAGE;

/// `HLE_SECTION_MB` (unset or 0, the default: an allocation of physical pages
/// is one section whatever its size, as before): an allocation of more than
/// [`ONE_SECTION`] pages is made of sections of this many MB (at least 64;
/// less counts as 64), the last one of what is left, its page numbers
/// following on as from one section. Not under Wine: the lock below is the
/// Windows kernel's, and sections are committed whole there. In pages here.
///
/// The title's page pool is one allocation of 6.1 GB that it shows in some
/// hundred thousand views of one page. The host keeps the views of a section
/// in one list under one lock; when it puts large pages together again
/// (`MiRebuildLargePages`) it walks that list for each shared page it moves,
/// and every map and unmap of a view of the section waits meanwhile: 1 to 4
/// ms a page in a community trace. In a community measurement (one run
/// each), runs that went at 52-54 ms a frame turned for good to 80-111 ms
/// some 2 minutes into the world, the title's threads a quarter of their
/// time in `MapViewOfFile3` and `UnmapViewOfFile2`; ours, driving, take 38-94
/// us a remapping call (1.7 alone in a bench), up to 46 ms of a long frame.
/// With sections of 256 MB (25 for the pool) that measurement went at 55.2
/// ms and never turned; with 64 MB it was slower all along (63-64 ms): what
/// has to be one stretch of one section (renderer port 1, `hle_gpu`'s
/// `inplace::beside`, [`page_window`]) never crosses a cut, and more of it
/// met one.
fn section_pages_most() -> usize {
    #[cfg(test)]
    if let Some(pages) = TEST_SECTION_PAGES.with(std::cell::Cell::get) {
        return pages;
    }
    static PAGES: LazyLock<usize> =
        LazyLock::new(|| section_setting(std::env::var("HLE_SECTION_MB").ok().as_deref()));
    *PAGES
}

#[cfg(test)]
thread_local! {
    /// (Tests) [`section_pages_most`] on this thread, beside the process's
    /// (`Some(0)`: off).
    static TEST_SECTION_PAGES: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// [`section_pages_most`] from `HLE_SECTION_MB`'s text: 0, off, for none, 0
/// or anything but a number.
fn section_setting(value: Option<&str>) -> usize {
    match value.and_then(|v| v.trim().parse::<usize>().ok()) {
        None | Some(0) => 0,
        Some(mb) => mb.max(64).saturating_mul(MIB / PAGE),
    }
}

/// The pages of each section of an allocation of `n` pages, in order:
/// sections of `most` pages, and what is left last; one of all of them when
/// `whole`, when `most` is 0 or when `n` is no more than it.
fn section_lengths(n: usize, whole: bool, most: usize) -> Vec<usize> {
    if whole || most == 0 || n <= most {
        return vec![n];
    }
    let mut lengths = vec![most; n / most];
    if !n.is_multiple_of(most) {
        lengths.push(n % most);
    }
    lengths
}

/// The sections a new allocation of `n` pages is made of
/// ([`section_pages_most`]).
fn cut_lengths(n: usize) -> Vec<usize> {
    section_lengths(n, on_wine() || n <= ONE_SECTION, section_pages_most())
}

/// (`HLE_SECTION_MB`) The allocations made of several sections so far: the
/// next one's number.
static CUT_ALLOCATIONS: AtomicUsize = AtomicUsize::new(0);

/// (`HLE_SECTION_MB`) A section's place in an allocation made of several.
struct Cut {
    /// The allocation's number ([`CUT_ALLOCATIONS`]), the same for all of
    /// its sections.
    allocation: usize,
    /// The allocation's page that is the section's first one.
    first: usize,
    /// The allocation's pages, all of its sections'.
    pages: usize,
}

struct Section {
    handle: HANDLE,
    pages: usize,
    /// (`HLE_SECTION_MB`) Where it lies in its allocation, when that is made
    /// of several sections; `None`: the allocation's only one, as every
    /// allocation is with the switch off.
    cut: Option<Cut>,
    /// A view of the whole section, kept ([`Section::window`]); 0 if the
    /// host gave none.
    window: std::sync::OnceLock<usize>,
    /// A bit per page: committed, as far as [`Section::window`] asked.
    committed: Box<[std::sync::atomic::AtomicU64]>,
    /// (`HLE_POOL_DISCARD`) A bit per page: written through
    /// [`Section::window`] (or, `HLE_POOL_DISCARD_SOFT`, read through it
    /// by the books) and not discarded since (resident in our view).
    resident: Box<[std::sync::atomic::AtomicU64]>,
    /// (`HLE_POOL_DISCARD`) A bit per page: discarded and not written since.
    discarded: Box<[std::sync::atomic::AtomicU64]>,
    /// (`HLE_POOL_DISCARD`) A bit per page: written through
    /// [`Section::window`] since it was last noted for a discard
    /// ([`pool_discard::unshown`]); what `HLE_POOL_DISCARD_FRESH` keeps.
    fresh: Box<[std::sync::atomic::AtomicU64]>,
}

impl Section {
    /// Where bytes of `n` pages from page `index` on can be written,
    /// whether or not the pages are mapped anywhere, committed.
    ///
    /// Every DirectStorage write mapped a view of its pages, committed it,
    /// faulted each of its 4 KiB pages in and unmapped it again, all of it
    /// under the process's one address-space lock, with 24 workers, the
    /// title's own mapping calls (about 100,000 views of one page) and our
    /// guards asking for the same lock. One view of the section, kept,
    /// costs that once per page.
    /// `HLE_SECTION_WINDOW=0`: a view for each write, as before.
    fn window(&self, index: usize, n: usize) -> Option<usize> {
        use std::sync::atomic::Ordering;
        use windows_sys::Win32::System::Memory::{FILE_MAP_WRITE, MapViewOfFile};
        static ON: LazyLock<bool> =
            LazyLock::new(|| std::env::var_os("HLE_SECTION_WINDOW").is_none_or(|v| v != "0"));
        if !*ON || index + n > self.pages {
            return None;
        }
        let base = *self.window.get_or_init(|| {
            // SAFETY: the whole of a section we own.
            unsafe { MapViewOfFile(self.handle, FILE_MAP_WRITE, 0, 0, self.pages * PAGE) }.Value as usize
        });
        if base == 0 {
            return None;
        }
        let missing = |page: usize| self.committed[page / 64].load(Ordering::Acquire) >> (page % 64) & 1 == 0;
        let mut page = index;
        while page < index + n {
            if !missing(page) {
                page += 1;
                continue;
            }
            let run = (page..index + n).take_while(|&p| missing(p)).count();
            if run == 0 {
                continue; // another worker committed it meanwhile
            }
            if !commit(base + page * PAGE, run * PAGE) {
                return None;
            }
            for p in page..page + run {
                self.committed[p / 64].fetch_or(1 << (p % 64), Ordering::AcqRel);
            }
            page += run;
        }
        pool_discard::written(self, index, n);
        Some(base + index * PAGE)
    }
}

impl Section {
    /// (`HLE_SOFT_VIEWS`) The section's lasting view ([`Section::window`]),
    /// made if it is not yet, without committing anything; `None` without one.
    fn lasting(&self) -> Option<usize> {
        use windows_sys::Win32::System::Memory::{FILE_MAP_WRITE, MapViewOfFile};
        static ON: LazyLock<bool> =
            LazyLock::new(|| std::env::var_os("HLE_SECTION_WINDOW").is_none_or(|v| v != "0"));
        if !*ON {
            return None;
        }
        let base = *self.window.get_or_init(|| {
            // SAFETY: the whole of a section we own.
            unsafe { MapViewOfFile(self.handle, FILE_MAP_WRITE, 0, 0, self.pages * PAGE) }.Value as usize
        });
        (base != 0).then_some(base)
    }

    /// (`HLE_SOFT_VIEWS`) Whether page `index` is committed (as far as a
    /// view asked).
    fn page_committed(&self, index: usize) -> bool {
        on_wine()
            || self
                .committed
                .get(index / 64)
                .is_some_and(|w| w.load(std::sync::atomic::Ordering::Acquire) >> (index % 64) & 1 != 0)
    }

    /// Commits the pages from `index` on that a view at `base` shows, unless
    /// all of them are ([`lean`]): committed for one view is for all.
    fn commit_shown(&self, index: usize, base: usize, len: usize) -> bool {
        use std::sync::atomic::Ordering;
        let pages = index..(index + len / PAGE).min(self.pages);
        let bit = |p: usize| (&self.committed[p / 64], 1 << (p % 64));
        let done = || {
            pages.clone().all(|p| {
                let (word, bit) = bit(p);
                word.load(Ordering::Acquire) & bit != 0
            })
        };
        if lean() && done() {
            return true;
        }
        if !counted(Call::Commit, || commit(base, len)) {
            return false;
        }
        for p in pages {
            let (word, bit) = bit(p);
            word.fetch_or(bit, Ordering::AcqRel);
        }
        true
    }
}

// SAFETY: a section handle may be used from any thread.
unsafe impl Send for Section {}
// SAFETY: as above.
unsafe impl Sync for Section {}

impl Drop for Section {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Memory::UnmapViewOfFile;
        if let Some(&base) = self.window.get()
            && base != 0
        {
            // SAFETY: our view; whoever writes through it holds the section.
            unsafe {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: base as *mut c_void,
                })
            };
        }
        hle_gpu::title_memory_section_gone(self.handle as usize);
        // SAFETY: our handle; views keep the section alive on their own.
        unsafe { CloseHandle(self.handle) };
    }
}

/// Where a page lives, or what a view starts with: a section and a page
/// index in it.
#[derive(Clone)]
struct Slice {
    section: Arc<Section>,
    index: usize,
}

#[derive(Default)]
struct Physical {
    /// Mapped views by address: their length and what they show.
    views: BTreeMap<usize, (usize, Slice)>,
    /// Placeholders that are some view's own, left by its unmapping: address
    /// and length. The title may have joined one with others since.
    holes: HashMap<usize, usize>,
}

impl Physical {
    /// What the page at `at` shows.
    fn slice_at(&self, at: usize) -> Option<Slice> {
        self.views
            .range(..=at)
            .next_back()
            .filter(|(base, (size, _))| at < *base + size)
            .map(|(base, (_, s))| Slice {
                index: s.index + (at - base) / PAGE,
                section: s.section.clone(),
            })
    }
}

/// The title's pages by number.
struct Pages {
    next_page: usize,
    pages: HashMap<usize, Slice>,
}

/// Where the title sees its pages: [`Physical::views`] the other way.
/// Locked apart from them, and only for a moment ([`PAGES`]).
#[derive(Default)]
struct Shown {
    /// The addresses that show a page, by the page's section and index.
    /// Views of more than [`SHORT`] pages are in `long`.
    pages: HashMap<(usize, usize), Vec<usize>>,
    /// Address, bytes, section, first page.
    long: Vec<(usize, usize, usize, usize)>,
}

/// Pages of a view noted page by page in [`Shown::pages`].
const SHORT: usize = 64;

/// Taken after [`PHYSICAL`] where both are.
static SHOWN: LazyLock<RwLock<Shown>> = LazyLock::new(Default::default);

fn shown_mut() -> RwLockWriteGuard<'static, Shown> {
    SHOWN.write().unwrap_or_else(|e| e.into_inner())
}

impl Shown {
    fn note(&mut self, base: usize, len: usize, slice: &Slice) {
        let section = Arc::as_ptr(&slice.section) as usize;
        if len / PAGE > SHORT {
            self.long.push((base, len, section, slice.index));
            return;
        }
        for k in 0..len / PAGE {
            self.pages.entry((section, slice.index + k)).or_default().push(base + k * PAGE);
        }
    }

    fn forget(&mut self, base: usize, len: usize, slice: &Slice) {
        if len / PAGE > SHORT {
            self.long.retain(|view| view.0 != base);
            return;
        }
        let section = Arc::as_ptr(&slice.section) as usize;
        for k in 0..len / PAGE {
            let key = (section, slice.index + k);
            if let Some(at) = self.pages.get_mut(&key) {
                at.retain(|&at| at != base + k * PAGE);
                if at.is_empty() {
                    self.pages.remove(&key);
                }
            }
        }
    }

    /// Where the title sees the page at `slice`: addresses and bytes.
    fn at(&self, slice: &Slice) -> Vec<(usize, usize)> {
        let section = Arc::as_ptr(&slice.section) as usize;
        let mut out: Vec<(usize, usize)> =
            self.pages.get(&(section, slice.index)).into_iter().flatten().map(|&at| (at, PAGE)).collect();
        for &(base, len, of, index) in &self.long {
            if of == section && (index..index + len / PAGE).contains(&slice.index) {
                out.push((base + (slice.index - index) * PAGE, PAGE));
            }
        }
        out
    }
}

/// See [`pages_written`].
pub(crate) fn stream_notice() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("HLE_STREAM_NOTICE").is_none_or(|v| v != "0"));
    *ON
}

/// The views, changed by the title's mapping calls; held for as long as
/// those take (the host maps, commits and unmaps under it).
static PHYSICAL: LazyLock<Mutex<Physical>> = LazyLock::new(Default::default);

fn physical() -> MutexGuard<'static, Physical> {
    PHYSICAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// The title's pages. Apart from the views: DirectStorage looks pages up at
/// every request, from 24 workers, and used to wait there for the title's
/// mapping calls (12,000 waits of 1 to 170 ms in a load of 90 s). Written
/// only where the title allocates or frees pages. Taken after [`PHYSICAL`]
/// where both are.
static PAGES: LazyLock<RwLock<Pages>> = LazyLock::new(|| {
    RwLock::new(Pages {
        // Page numbers are opaque to titles; 0 stays unused.
        next_page: 0x10_0000,
        pages: HashMap::new(),
    })
});

fn page_table() -> RwLockReadGuard<'static, Pages> {
    PAGES.read().unwrap_or_else(|e| e.into_inner())
}

fn page_table_mut() -> RwLockWriteGuard<'static, Pages> {
    PAGES.write().unwrap_or_else(|e| e.into_inner())
}

/// Pagefile-backed sections of `lengths` pages each, their pages committed
/// when first mapped or written ([`commit`]): the title asks for 6.1 GiB at
/// once, which a busy host often cannot commit (error 1450). All of them, or
/// none and the host's error.
fn new_sections(lengths: &[usize]) -> Result<Vec<HANDLE>, std::io::Error> {
    let mut made: Vec<HANDLE> = Vec::with_capacity(lengths.len());
    for &pages in lengths {
        let size = pages * PAGE;
        // SAFETY: plain section creation.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                std::ptr::null(),
                // Under Wine a committed section is a sparse file, free until
                // touched, and committing a reserved one page by page costs a
                // wineserver request each that scans every range committed so
                // far: commit it whole there.
                PAGE_READWRITE | if on_wine() { SEC_COMMIT } else { SEC_RESERVE },
                (size as u64 >> 32) as u32,
                size as u32,
                std::ptr::null(),
            )
        };
        if handle.is_null() {
            let error = std::io::Error::last_os_error();
            for handle in made {
                // SAFETY: made above; nothing else has it.
                unsafe { CloseHandle(handle) };
            }
            return Err(error);
        }
        made.push(handle);
    }
    Ok(made)
}

/// `count` is in and out (pages wanted, pages given); all or nothing here.
pub extern "system" fn XMemAllocatePhysicalPages(
    flags: u64,
    count: *mut usize,
    pages: *mut usize,
) -> BOOL {
    if count.is_null() || pages.is_null() {
        return 0;
    }
    // SAFETY: checked non-null.
    let n = unsafe { *count };
    let Some(size) = n.checked_mul(PAGE).filter(|&s| s > 0) else {
        return 0;
    };
    // One section, or (`HLE_SECTION_MB`) several, all or none.
    let lengths = cut_lengths(n);
    let handles = match new_sections(&lengths) {
        Ok(handles) => handles,
        Err(error) => {
            tracing::warn!(n, %error, "XMemAllocatePhysicalPages failed");
            // SAFETY: checked non-null.
            unsafe { count.write(0) };
            return 0;
        }
    };
    tracing::debug!(
        n,
        flags = format_args!("{flags:#x}"),
        "XMemAllocatePhysicalPages"
    );
    let cut = lengths.len() > 1;
    let allocation = if cut { CUT_ALLOCATIONS.fetch_add(1, Ordering::Relaxed) } else { 0 };
    if cut {
        tracing::info!(
            "title page pool in {} sections of {} MB (HLE_SECTION_MB): an allocation of {} MB of physical pages, its last section {} MB",
            lengths.len(),
            (lengths[0] * PAGE) >> 20,
            size >> 20,
            (lengths[lengths.len() - 1] * PAGE) >> 20,
        );
    }
    let mut first_page = 0;
    let sections: Vec<Arc<Section>> = handles
        .into_iter()
        .zip(&lengths)
        .map(|(handle, &length)| {
            // For the GPU side's in-place census: only a committed section
            // can be opened as a host heap.
            hle_gpu::title_memory_section(handle as usize, (length * PAGE) as u64, on_wine());
            let bits = || -> Box<[AtomicU64]> { (0..length.div_ceil(64)).map(|_| AtomicU64::new(0)).collect() };
            let section = Arc::new(Section {
                handle,
                pages: length,
                cut: cut.then_some(Cut { allocation, first: first_page, pages: n }),
                window: std::sync::OnceLock::new(),
                committed: bits(),
                resident: bits(),
                discarded: bits(),
                fresh: bits(),
            });
            first_page += length;
            section
        })
        .collect();
    let mut table = page_table_mut();
    let first = table.next_page;
    table.next_page += n * FRAMES;
    #[cfg(feature = "diagnostics")]
    numbers_line(table.next_page, table.pages.len() + n);
    // The numbers follow on from one section to the next, as in one.
    let slices = sections
        .iter()
        .flat_map(|section| (0..section.pages).map(|index| Slice { section: section.clone(), index }));
    for (k, slice) in slices.enumerate() {
        table.pages.insert(first + k * FRAMES, slice);
    }
    // Title memory is touched without our locks: a fault there may wait for
    // a mapping call, which takes them.
    drop(table);
    for index in 0..n {
        // SAFETY: the title passes room for `n` page numbers.
        unsafe { pages.add(index).write(first + index * FRAMES) };
    }
    1
}

/// Page numbers count 4 KiB frames, so a 64 KiB page's is a multiple of
/// 16: the title keeps them as 21-bit `number >> 4` and rebuilds
/// them with `<< 4` (128 GiB of pages at most).
const FRAMES: usize = PAGE >> 12;

/// (Diagnostics, `HLE_SIZING=1`) At most once a minute, at an allocation:
/// the page numbers given out since the start (they are never given again)
/// against the most the title's 21 bits hold, and the pages alive.
#[cfg(feature = "diagnostics")]
fn numbers_line(next: usize, alive: usize) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("HLE_SIZING").is_some_and(|v| v == "1")) {
        return;
    }
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    static LAST: AtomicU64 = AtomicU64::new(u64::MAX);
    let now = START.get_or_init(std::time::Instant::now).elapsed().as_secs();
    let last = LAST.load(Ordering::Relaxed);
    if last != u64::MAX && now < last + 60 || LAST.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_err() {
        return;
    }
    const FIRST: usize = 0x10_0000;
    // The highest number the title keeps: 21 bits of `number >> 4`.
    const MOST: usize = ((1 << 21) - 1) << 4;
    let given = (next - FIRST) / FRAMES;
    let limit = (MOST + FRAMES - FIRST) / FRAMES;
    let gib = |pages: usize| (pages * PAGE) as f64 / (1u64 << 30) as f64;
    tracing::info!(
        "sizing: physical page numbers given out since the start {given} ({:.1} GiB) of {limit} ({:.2} %), {alive} pages alive ({:.1} GiB)",
        gib(given),
        given as f64 / limit as f64 * 100.0,
        gib(alive),
    );
}

/// Pages still mapped stay readable through their views until unmapped.
pub extern "system" fn XMemFreePhysicalPages(n: usize, pages: *const usize) -> BOOL {
    if pages.is_null() {
        return 0;
    }
    // SAFETY: the title passes `n` page numbers.
    let numbers = unsafe { std::slice::from_raw_parts(pages, n) }.to_vec();
    let mut table = page_table_mut();
    // Dropped without the lock: the last page of a section unmaps its window.
    let gone: Vec<Slice> = numbers.iter().filter_map(|number| table.pages.remove(number)).collect();
    drop(table);
    drop(gone);
    1
}

/// A view of our own on consecutive slices of one section, committed and
/// writable, unmapped when dropped.
struct View {
    at: MEMORY_MAPPED_VIEW_ADDRESS,
    len: usize,
}

impl View {
    /// Maps `n` slices from `slice` on.
    fn map(slice: &Slice, n: usize) -> Option<View> {
        use windows_sys::Win32::System::Memory::{FILE_MAP_WRITE, MapViewOfFile};
        let (offset, len) = ((slice.index * PAGE) as u64, n * PAGE);
        // SAFETY: slices of a section we own; the view is ours until dropped.
        let at = unsafe {
            MapViewOfFile(
                slice.section.handle,
                FILE_MAP_WRITE,
                (offset >> 32) as u32,
                offset as u32,
                len,
            )
        };
        if at.Value.is_null() {
            tracing::warn!(error = %std::io::Error::last_os_error(), n, "physical pages not mapped for a write");
            return None;
        }
        let view = View { at, len };
        if !commit(at.Value as usize, len) {
            tracing::warn!(error = %std::io::Error::last_os_error(), n, "physical pages not committed for a write");
            return None;
        }
        Some(view)
    }

    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the view holds `len` committed read-write bytes, ours
        // alone while `self` lives (other views of the slices only alias
        // them, as the console's do).
        unsafe { std::slice::from_raw_parts_mut(self.at.Value.cast(), self.len) }
    }
}

impl Drop for View {
    fn drop(&mut self) {
        use windows_sys::Win32::System::Memory::UnmapViewOfFile;
        // SAFETY: our view.
        unsafe { UnmapViewOfFile(self.at) };
    }
}

/// The pages behind bytes `[offset, offset + len)` of `pages` (64 KiB
/// each), as runs of consecutive slices of one section: each run's first
/// slice and its length in pages. One look at the page table. `None`
/// if a page is unknown or `pages` ends early.
fn runs(pages: &[usize], offset: usize, len: usize) -> Option<Vec<(Slice, usize)>> {
    let end = offset.checked_add(len)?;
    let pages = pages.get(offset / PAGE..end.div_ceil(PAGE))?;
    let table = page_table();
    let mut runs: Vec<(Slice, usize)> = Vec::new();
    for page in pages {
        let Some(slice) = table.pages.get(page) else {
            tracing::warn!(page, offset, len, "a physical page the title does not own (any more)");
            return None;
        };
        match runs.last_mut() {
            Some((first, n))
                if Arc::ptr_eq(&first.section, &slice.section)
                    && slice.index == first.index + *n =>
            {
                *n += 1;
            }
            _ => runs.push((slice.clone(), 1)),
        }
    }
    Some(runs)
}

/// Whether the title owns every page under bytes `[offset, offset + len)`.
pub(crate) fn pages_known(pages: &[usize], offset: usize, len: usize) -> bool {
    let table = page_table();
    pages
        .get(offset / PAGE..(offset + len).div_ceil(PAGE))
        .is_some_and(|pages| pages.iter().all(|page| table.pages.contains_key(page)))
}

/// Where the title sees the pages under bytes `[offset, offset + len)` now,
/// in order (for the streaming trace: whether that changed while a request
/// wrote them).
pub(crate) fn pages_shown(pages: &[usize], offset: usize, len: usize) -> Vec<(usize, usize)> {
    let numbers = pages.get(offset / PAGE..(offset + len).div_ceil(PAGE)).unwrap_or_default();
    let slices: Vec<Slice> = {
        let table = page_table();
        numbers.iter().filter_map(|n| table.pages.get(n)).cloned().collect()
    };
    let shown = SHOWN.read().unwrap_or_else(|e| e.into_inner());
    let mut at: Vec<(usize, usize)> = slices.iter().flat_map(|slice| shown.at(slice)).collect();
    at.sort_unstable();
    at
}

/// Copies `data` into physical pages, from `offset` bytes into the first,
/// whether or not they are mapped anywhere (DirectStorage destinations).
/// One view per run of consecutive pages, not one per page: each view
/// costs a map, a commit and an unmap (which flushes every core's TLB).
/// False if a page is unknown or the host fails.
pub(crate) fn write_physical(pages: &[usize], offset: usize, data: &[u8]) -> bool {
    let Some(runs) = runs(pages, offset, data.len()) else {
        return false;
    };
    let (mut within, mut done) = (offset % PAGE, 0);
    for (slice, n) in &runs {
        let k = (n * PAGE - within).min(data.len() - done);
        if let Some(at) = slice.section.window(slice.index, *n) {
            // SAFETY: committed bytes of the section's view, which `runs`
            // holds; the title's other uses of them race as on the console.
            unsafe { std::ptr::copy_nonoverlapping(data[done..].as_ptr(), (at + within) as *mut u8, k) };
        } else {
            let Some(mut view) = View::map(slice, *n) else {
                return false;
            };
            view.bytes()[within..within + k].copy_from_slice(&data[done..done + k]);
        }
        (within, done) = (0, done + k);
    }
    true
}

/// Bytes `[offset, offset + len)` of physical pages, writable in place
/// until dropped: DirectStorage decodes into it instead of a buffer it
/// would then copy.
pub(crate) struct PageWindow {
    view: Window,
    within: usize,
    len: usize,
}

enum Window {
    /// In the section's own view, which the section holds.
    Kept(usize, #[expect(dead_code, reason = "held for the view")] Arc<Section>),
    Own(View),
}

impl PageWindow {
    pub(crate) fn bytes(&mut self) -> &mut [u8] {
        let (within, len) = (self.within, self.len);
        match &mut self.view {
            // SAFETY: committed bytes of the section's view, ours alone as
            // far as the runtime goes (other views alias them, as the
            // console's do).
            Window::Kept(at, _) => unsafe { std::slice::from_raw_parts_mut((*at + within) as *mut u8, len) },
            Window::Own(view) => &mut view.bytes()[within..within + len],
        }
    }
}

/// A window on bytes `[offset, offset + len)` of `pages` when they are
/// consecutive pages of one allocation (how titles usually hand them out);
/// `None` otherwise (pages of several allocations, out of order, or
/// unknown, or a host failure), which `write_physical` then handles or
/// reports.
pub(crate) fn page_window(pages: &[usize], offset: usize, len: usize) -> Option<PageWindow> {
    let runs = runs(pages, offset, len)?;
    let [(slice, n)] = runs.as_slice() else {
        return None;
    };
    let view = match slice.section.window(slice.index, *n) {
        Some(at) => Window::Kept(at, slice.section.clone()),
        None => Window::Own(View::map(slice, *n)?),
    };
    Some(PageWindow {
        view,
        within: offset % PAGE,
        len,
    })
}

/// The title addresses that show bytes `[offset, offset + len)` of `pages`
/// now, byte for byte, as runs (address, bytes) in address order: a write
/// to the pages through a view of our own ([`page_window`],
/// [`write_physical`]) lands there too, and nothing that watches those
/// addresses sees it. Empty if no view shows them. Byte for byte, not by
/// whole pages: the title packs several small textures into one page and
/// fills each with a request of its own.
pub(crate) fn shown_at(pages: &[usize], offset: usize, len: usize) -> Vec<(usize, usize)> {
    let Some(end) = offset.checked_add(len) else {
        return Vec::new();
    };
    let first = offset / PAGE;
    let Some(touched) = pages.get(first..end.div_ceil(PAGE)) else {
        return Vec::new();
    };
    let slices: Vec<Option<Slice>> = {
        let table = page_table();
        touched.iter().map(|page| table.pages.get(page).cloned()).collect()
    };
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    {
        let shown = SHOWN.read().unwrap_or_else(|e| e.into_inner());
        for (i, slice) in slices.iter().enumerate() {
            let Some(slice) = slice else { continue };
            // The bytes of this page that the write covers.
            let lo = if i == 0 { offset % PAGE } else { 0 };
            let hi = (end - (first + i) * PAGE).min(PAGE);
            // (F10, `HLE_MAP_DEFER`) Not where an unmapping is pending:
            // once applied, nothing shows the bytes there.
            pieces.extend(shown.at(slice).into_iter().filter(|(at, _)| !DEFER.pending_at(*at)).map(|(at, _)| (at + lo, hi - lo)));
        }
    }
    pieces.sort_unstable();
    let mut runs: Vec<(usize, usize)> = Vec::new();
    for (at, bytes) in pieces {
        match runs.last_mut() {
            Some((start, n)) if *start + *n == at => *n += bytes,
            _ => runs.push((at, bytes)),
        }
    }
    runs
}

/// DirectStorage has put bytes `[offset, offset + len)` of `pages` into
/// memory, through a view of our own: the GPU side is told where the title
/// sees them, so that what it copied there before they arrived (a texture
/// uploaded when its view was written holds whatever the pages held then)
/// is copied again. Call when the bytes are there.
/// `HLE_STREAM_NOTICE=0`: not told; what is then done is
/// `HLE_PAGE_WRITES`' to say (`hle_gpu::title_memory_written`).
pub(crate) fn pages_written(pages: &[usize], offset: usize, len: usize) {
    if len == 0 {
        return;
    }
    for (at, bytes) in shown_at(pages, offset, len) {
        if stream_notice() {
            hle_gpu::kernel_will_write(at, bytes);
        } else {
            hle_gpu::title_memory_written(at, bytes, true);
        }
    }
}

/// What the title's mapping calls cost since the last asking, for the
/// streaming log, counted only while that log is on: calls, pages,
/// milliseconds in all, the longest one's and waiting for the lock; the same
/// of the GPU's page-mapping copies ([`map_alias`]; calls and milliseconds);
/// and by system call (unmap, split, map, commit) how many and their
/// milliseconds.
static MAPPING: [std::sync::atomic::AtomicU64; 15] = [const { std::sync::atomic::AtomicU64::new(0) }; 15];

pub(crate) fn map_costs() -> Option<String> {
    let n: [u64; 15] = std::array::from_fn(|i| MAPPING[i].swap(0, Ordering::Relaxed));
    let time = |i: usize| matches!(i, 2 | 3 | 4 | 6 | 8 | 10 | 12 | 14);
    (n[0] + n[5] > 0).then(|| {
        let all: Vec<String> = n
            .iter()
            .enumerate()
            .map(|(i, &n)| if time(i) { n / 1_000_000 } else { n })
            .map(|n| n.to_string())
            .collect();
        all.join("\t")
    })
}

/// The system calls that change a mapping, as [`MAPPING`] counts them.
#[derive(Clone, Copy)]
enum Call {
    Unmap = 7,
    Split = 9,
    Map = 11,
    Commit = 13,
}

/// Runs `f`, a system call, and counts it while the streaming log is on.
fn counted<T>(call: Call, f: impl FnOnce() -> T) -> T {
    if !super::dstorage::stream_log::on() {
        return f();
    }
    let started = std::time::Instant::now();
    let done = f();
    MAPPING[call as usize].fetch_add(1, Ordering::Relaxed);
    MAPPING[call as usize + 1].fetch_add(started.elapsed().as_nanos() as u64, Ordering::Relaxed);
    done
}

/// Counts a mapping call when dropped.
struct Costed {
    started: std::time::Instant,
    /// `None`: a copy of mappings.
    pages: Option<usize>,
    waited: u64,
}

impl Costed {
    fn begin(pages: Option<usize>) -> Option<Costed> {
        super::dstorage::stream_log::on().then(|| Costed { started: std::time::Instant::now(), pages, waited: 0 })
    }
}

impl Drop for Costed {
    fn drop(&mut self) {
        let ns = self.started.elapsed().as_nanos() as u64;
        let Some(pages) = self.pages else {
            MAPPING[5].fetch_add(1, Ordering::Relaxed);
            MAPPING[6].fetch_add(ns, Ordering::Relaxed);
            return;
        };
        for (i, n) in [1, pages as u64, ns].into_iter().enumerate() {
            MAPPING[i].fetch_add(n, Ordering::Relaxed);
        }
        MAPPING[3].fetch_max(ns, Ordering::Relaxed);
        MAPPING[4].fetch_add(self.waited, Ordering::Relaxed);
    }
}

/// Whether a mapping change asks the host only for what it needs: no split
/// of a placeholder that is already the view's own, no commit of section
/// pages that are committed (`HLE_MAP_LEAN=0`: both every time, as
/// before).
///
/// All of the title's streaming goes through one thread, which maps the
/// pages of a batch and then submits it. Each call waits for the process's
/// one address-space lock, behind the guards' and the driver's: 200 to 400
/// us a page in the world against 10 in a menu, 2 to 4 s of every 5 s of
/// that thread (runs stream-1 and -2; all six stacks taken of it in the
/// opening were in these calls), so that models came as fast as their pages
/// could be mapped. A page took up to four calls (unmap, split, map,
/// commit), twice: the title maps a page into its pool and then has the GPU
/// map it into its tiled heap.
fn lean() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| std::env::var_os("HLE_MAP_LEAN").is_none_or(|v| v != "0"));
    *ON
}

/// The title's streaming thread runs below normal priority, as do sixteen
/// workers of ours when pipelines are made; on the console nothing else
/// wants its core. Called where that thread maps and submits: lifts a
/// thread that is below normal to above it (`HLE_STREAM_PRIORITY=0`:
/// left as the title set it).
pub(crate) fn lift_thread() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
    };
    static ON: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("HLE_STREAM_PRIORITY").is_none_or(|v| v != "0"));
    if !*ON {
        return;
    }
    // SAFETY: plain calls on this thread.
    unsafe {
        let thread = GetCurrentThread();
        if matches!(GetThreadPriority(thread), -2..0) {
            SetThreadPriority(thread, THREAD_PRIORITY_ABOVE_NORMAL);
        }
    }
}

/// Renderer port 1 (`HLE_PORT_CONSTANTS=1`; the GPU side's half is
/// `hle_gpu`'s `port`): read here for xmem's part, [`arrange`].
fn port_on() -> bool {
    static ON: LazyLock<bool> = LazyLock::new(|| std::env::var("HLE_PORT_CONSTANTS").is_ok_and(|v| v.trim() == "1"));
    *ON
}

/// The title's reservations of 64 KiB pages for 32-bit graphics memory:
/// base and bytes (one, of 185 MB, in the title).
static LOW_RESERVATIONS: Mutex<Vec<(usize, usize)>> = Mutex::new(Vec::new());

/// Pages given another place in their section so far by [`arrange`], and
/// the times it found a page that was not fresh.
static ARRANGED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// Before `pages` are mapped at `base`: if `base` lies in a 32-bit graphics
/// reservation ([`LOW_RESERVATIONS`]) whose pages are all one section of
/// the same size, the page numbers are given the slices of that section in
/// the reservation's address order (each page at its offset in the
/// reservation), so that the reservation becomes one stretch of the section
/// and the GPU side can open it as one heap.
///
/// The title takes all the pages of its 185 MB heap in one call
/// and maps its five pieces in another order than their addresses (run
/// port1-1: "Scattered"). Only fresh slices are exchanged: never mapped,
/// never written (no commit bit), so every page still reads as zeros and
/// which slice a number names is not observable by the title.
fn arrange(base: usize, pages: &[usize]) {
    let Some((first, bytes)) = LOW_RESERVATIONS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .iter()
        .copied()
        .find(|&(at, len)| at <= base && base + pages.len() * PAGE <= at + len)
    else {
        return;
    };
    let mut table = page_table_mut();
    let Some(section) = pages.first().and_then(|p| table.pages.get(p)).map(|s| s.section.clone()) else {
        return;
    };
    if section.pages * PAGE < bytes
        || !pages.iter().all(|p| table.pages.get(p).is_some_and(|s| Arc::ptr_eq(&s.section, &section)))
    {
        static SAID: AtomicU64 = AtomicU64::new(0);
        if SAID.fetch_add(1, Ordering::Relaxed) < 4 {
            tracing::warn!(
                at = format_args!("{base:#x}"),
                pages = pages.len(),
                section_pages = section.pages,
                reservation = bytes / PAGE,
                "renderer port 1: pages mapped into the 32-bit heap are not of one section as big as it: left where they are"
            );
        }
        return;
    }
    let fresh = |index: usize| section.committed[index / 64].load(Ordering::Acquire) >> (index % 64) & 1 == 0;
    // Which number has which slice of the section.
    let mut owner: HashMap<usize, usize> = table
        .pages
        .iter()
        .filter(|(_, s)| Arc::ptr_eq(&s.section, &section))
        .map(|(&number, s)| (s.index, number))
        .collect();
    let mut moved = 0u64;
    for (i, number) in pages.iter().enumerate() {
        let want = (base - first) / PAGE + i;
        let Some(have) = table.pages.get(number).map(|s| s.index) else {
            continue;
        };
        if have == want {
            continue;
        }
        if !fresh(have) || !fresh(want) {
            ARRANGED[1].fetch_add(1, Ordering::Relaxed);
            continue;
        }
        if let Some(other) = owner.get(&want).copied()
            && let Some(slice) = table.pages.get_mut(&other)
        {
            slice.index = have;
            owner.insert(have, other);
        }
        if let Some(slice) = table.pages.get_mut(number) {
            slice.index = want;
        }
        owner.insert(want, *number);
        moved += 1;
    }
    if moved > 0 {
        let all = ARRANGED[0].fetch_add(moved, Ordering::Relaxed) + moved;
        tracing::info!(
            at = format_args!("{base:#x}"),
            pages = pages.len(),
            moved,
            all,
            not_fresh = ARRANGED[1].load(Ordering::Relaxed),
            "renderer port 1: the title's 32-bit graphics pages given their section's slices in address order"
        );
    }
}

/// Maps `n` pages at `address`, in place of what is mapped there; null
/// `pages` unmaps. Returns `address`, or null if a page or the host fails.
pub extern "system" fn XMemMapPhysicalPages(
    address: *mut c_void,
    n: usize,
    pages: *const usize,
) -> *mut c_void {
    let base = address as usize;
    let _timed = soft::Timed::title();
    // Read before any lock is taken: a fault in title memory may wait for
    // the mapping call that holds them.
    // SAFETY: the title passes `n` page numbers, or null.
    let pages = (!pages.is_null()).then(|| unsafe { std::slice::from_raw_parts(pages, n) }.to_vec());
    // (F10, `HLE_MAP_DEFER`) Pending unmappings of these pages first, in
    // call order (none on the thread applying them).
    DEFER.before(base, n.saturating_mul(PAGE));
    if port_on()
        && let Some(pages) = &pages
    {
        arrange(base, pages);
    }
    let mut costed = Costed::begin(Some(n));
    let _called = hle_gpu::timeline::span("the title's XMemMapPhysicalPages");
    let _busy = Busy::begin();
    let mut physical = physical();
    if let Some(costed) = &mut costed {
        costed.waited = costed.started.elapsed().as_nanos() as u64;
    }
    // Until the pages are mapped again: `unmap` takes whole views away and
    // maps what stays of them again, and a mapped view is a reservation
    // until it is committed. A read of title memory in place must not fall
    // into that gap (`hle_gpu::title_memory_remapping`).
    // (`HLE_REMAP_SAME`) The pages are there already, each where
    // it is asked for, or nothing is there and nothing is asked for: no view
    // is taken away or made, and the notes of a remapping are not made, as
    // nothing they describe changed. The GPU side is told the bytes may have
    // changed (`kernel_will_write`), as a remapping told it (`=2`: told
    // nothing; `=0`: mapped again, as before).
    let mode = remap_same();
    if mode != 0 {
        let same = match &pages {
            Some(asked) => shows(&physical, base, asked),
            None => shows_nothing(&physical, base, n * PAGE),
        };
        same_count(n, pages.is_some(), same);
        if same {
            drop(physical);
            if mode == 1 && pages.is_some() {
                hle_gpu::kernel_will_write(base, n * PAGE);
            }
            return address;
        }
    }
    let _changing = hle_gpu::title_memory_remapping();
    unmap(&mut physical, base, n * PAGE);
    let Some(pages) = pages else {
        return address;
    };
    let slices: Vec<Option<Slice>> = {
        let table = page_table();
        pages.iter().map(|page| table.pages.get(page).cloned()).collect()
    };
    let mut i = 0;
    while i < n {
        let Some(first) = slices[i].clone() else {
            tracing::warn!(page = pages[i], "XMemMapPhysicalPages: unknown page");
            return std::ptr::null_mut();
        };
        // One view per run of consecutive slices of one section.
        let run = 1 + slices[i + 1..]
            .iter()
            .zip(1..)
            .take_while(|&(slice, k)| {
                slice.as_ref().is_some_and(|s| {
                    Arc::ptr_eq(&s.section, &first.section) && s.index == first.index + k
                })
            })
            .count();
        if !map(&mut physical, base + i * PAGE, run * PAGE, first) {
            return std::ptr::null_mut();
        }
        i += run;
    }
    address
}

/// One page at each address; null `pages`, or a page number 0, unmaps
/// (the title passes 0 for addresses to clear).
pub extern "system" fn XMemMapPhysicalPagesScatter(
    addresses: *const *mut c_void,
    n: usize,
    pages: *const usize,
) -> BOOL {
    if addresses.is_null() {
        return 0;
    }
    let _timed = soft::Timed::title();
    lift_thread();
    if super::mapdefer::on() {
        // (F10, `HLE_MAP_DEFER`) Unmappings deferred, maps as below.
        return scatter_deferred(addresses, n, pages).into();
    }
    scatter_now(addresses, n, pages)
}

/// (F10, `HLE_MAP_DEFER`) The deferred unmappings of both views.
pub(crate) static DEFER: LazyLock<super::mapdefer::Deferrer> =
    LazyLock::new(|| super::mapdefer::Deferrer::new(apply_deferred, super::mapdefer::LIMIT_PAGES));

/// (F10) Applies a deferred unmapping as the call would have: the CPU view
/// page by page (`XMemMapPhysicalPages(at, 1, null)`), the GPU view as
/// `map_alias(at, 0, len)` in pieces of at most 16 views cut at view starts
/// (no view is cut that the whole range would not cut; the views' lock is
/// let go between pieces, so the frame thread's maps are not held up long).
fn apply_deferred(op: &super::mapdefer::Op) {
    use super::mapdefer::Op;
    match *op {
        Op::Cpu { at, pages } => {
            for k in 0..pages {
                XMemMapPhysicalPages((at + k * PAGE) as *mut c_void, 1, std::ptr::null());
            }
        }
        Op::Gpu { at, len } => {
            let end = at.saturating_add(len);
            let starts: Vec<usize> =
                if len == 0 { Vec::new() } else { physical().views.range(at + 1..end).map(|(a, _)| *a).collect() };
            let mut from = at;
            for (i, b) in starts.into_iter().enumerate() {
                if (i + 1) % 16 == 0 {
                    map_alias(from as u64, 0, (b - from) as u64);
                    from = b;
                }
            }
            map_alias(from as u64, 0, (end - from) as u64);
        }
    }
}

/// (F10, `HLE_MAP_DEFER`) `XMemMapPhysicalPagesScatter` with its
/// unmappings deferred (entries that follow on page by page as one
/// operation, applied page by page) and its maps done now by the base path
/// ([`scatter_now`], side by side as `HLE_MAP_THREADS` says), after the
/// pending unmappings of their pages. An unmapping is deferred only after
/// the maps before it in the call are done (one may be of its page).
fn scatter_deferred(addresses: *const *mut c_void, n: usize, pages: *const usize) -> bool {
    use super::mapdefer::Op;
    // SAFETY: the title passes `n` addresses and, unless null, `n` pages.
    let entry = |i: usize| unsafe {
        let page = if pages.is_null() { 0 } else { *pages.add(i) };
        (*addresses.add(i), page)
    };
    let mut run: Option<(usize, usize)> = None;
    let mut maps: Vec<(*mut c_void, usize)> = Vec::new();
    let mut ok = true;
    let flush_maps = |maps: &mut Vec<(*mut c_void, usize)>| {
        if maps.is_empty() {
            return true;
        }
        for &(at, _) in maps.iter() {
            DEFER.before(at as usize, PAGE);
        }
        let (a, p): (Vec<*mut c_void>, Vec<usize>) = maps.drain(..).unzip();
        scatter_now(a.as_ptr(), a.len(), p.as_ptr()) != 0
    };
    for i in 0..n {
        let (address, page) = entry(i);
        let at = address as usize;
        if page == 0 {
            ok &= flush_maps(&mut maps);
            match &mut run {
                Some((first, k)) if first.checked_add(*k * PAGE) == Some(at) => *k += 1,
                _ => {
                    if let Some((at, pages)) = run.take() {
                        DEFER.defer(Op::Cpu { at, pages });
                    }
                    run = Some((at, 1));
                }
            }
        } else {
            if let Some((at, pages)) = run.take() {
                DEFER.defer(Op::Cpu { at, pages });
            }
            maps.push((address, page));
        }
    }
    ok &= flush_maps(&mut maps);
    if let Some((at, pages)) = run.take() {
        DEFER.defer(Op::Cpu { at, pages });
    }
    super::mapdefer::line_now();
    ok
}

/// The base tree's `XMemMapPhysicalPagesScatter` after its checks, as it was.
fn scatter_now(addresses: *const *mut c_void, n: usize, pages: *const usize) -> BOOL {
    if side_by_side() > 1 && n > 1 {
        // Read before any lock is taken, as in `XMemMapPhysicalPages`.
        let wanted: Vec<(usize, usize)> = (0..n)
            // SAFETY: the title passes `n` addresses and, unless null, `n` pages.
            .map(|i| unsafe { (*addresses.add(i) as usize, if pages.is_null() { 0 } else { *pages.add(i) }) })
            .collect();
        if wanted.iter().all(|w| w.0 % PAGE == 0) {
            return scatter(&wanted).into();
        }
    }
    for i in 0..n {
        // SAFETY: the title passes `n` addresses and, unless null, `n` pages.
        let (address, page) = unsafe {
            (
                *addresses.add(i),
                if pages.is_null() || *pages.add(i) == 0 {
                    std::ptr::null()
                } else {
                    pages.add(i)
                },
            )
        };
        if XMemMapPhysicalPages(address, 1, page).is_null() {
            return 0;
        }
    }
    1
}

/// Maps the physical pages shown at `[from, from + len)` at `to` as well,
/// in place of what `to` shows; `from` 0 unmaps. The GPU's page-mapping
/// copies (`hle_gpu`, queue `CopyPageMappingsBatchX`):
/// the title maps pages into a pool view, then has the GPU map them into its tiled
/// heap. Page by page; false if a source page is not mapped physical memory.
pub fn map_alias(to: u64, from: u64, len: u64) -> bool {
    let _timed = soft::Timed::copies();
    // (F10, `HLE_MAP_DEFER`) An unmapping (always a success here)
    // deferred; a map applies the pending unmappings of both its ranges first.
    if from == 0 && super::mapdefer::on() {
        DEFER.defer(super::mapdefer::Op::Gpu { at: to as usize, len: len as usize });
        return true;
    }
    DEFER.before(to as usize, len as usize);
    if from != 0 {
        DEFER.before(from as usize, len as usize);
    }
    let (to, from, len) = (to as usize, from as usize, len as usize);
    let _costed = Costed::begin(None);
    let _busy = Busy::begin();
    let mut physical = physical();
    // As in `XMemMapPhysicalPages`: no read in place meets the gap.
    let _changing = hle_gpu::title_memory_remapping();
    unmap(&mut physical, to, len);
    for k in (0..len).step_by(PAGE) {
        if from == 0 {
            break;
        }
        let at = from + k;
        let Some(slice) = physical.slice_at(at) else {
            return false;
        };
        // (`HLE_SOFT_VIEWS=copies`) Kept in the books alone.
        if soft::keep(&mut physical, to + k, &slice) {
            continue;
        }
        let would = (soft::mode() == soft::VERIFY).then(|| slice.clone());
        if !map(&mut physical, to + k, PAGE, slice) {
            return false;
        }
        if let Some(slice) = would {
            soft::would(to + k, &slice);
        }
    }
    true
}

/// [`map_alias`] of many ranges, in order.
pub fn map_aliases(ranges: &[(u64, u64, u64)]) -> bool {
    let _timed = soft::Timed::copies();
    if super::mapdefer::on() {
        lift_thread();
        // (F10, `HLE_MAP_DEFER`) Unmappings deferred in order; the maps
        // between them go by the base path after the pending unmappings of
        // their ranges (an unmapping after a map of the same page is
        // deferred only once the maps before it are done).
        let mut ok = true;
        let mut maps: Vec<(u64, u64, u64)> = Vec::new();
        let flush = |maps: &mut Vec<(u64, u64, u64)>| {
            if maps.is_empty() {
                return true;
            }
            for &(to, from, len) in maps.iter() {
                DEFER.before(to as usize, len as usize);
                DEFER.before(from as usize, len as usize);
            }
            let done = map_aliases_now(maps);
            maps.clear();
            done
        };
        for &(to, from, len) in ranges {
            if from == 0 {
                ok &= flush(&mut maps);
                DEFER.defer(super::mapdefer::Op::Gpu { at: to as usize, len: len as usize });
            } else {
                maps.push((to, from, len));
            }
        }
        ok &= flush(&mut maps);
        super::mapdefer::line_now();
        return ok;
    }
    map_aliases_now(ranges)
}

/// The base tree's [`map_aliases`], as it was.
fn map_aliases_now(ranges: &[(u64, u64, u64)]) -> bool {
    let _costed = Costed::begin(None);
    lift_thread();
    // (`HLE_SOFT_VIEWS=copies`) One page after the other: no system call
    // is left to share out.
    if side_by_side() <= 1 || soft::mode() == soft::COPIES {
        return ranges.iter().all(|&(to, from, len)| map_alias(to, from, len));
    }
    // By the page: the address, and the one whose page it is to show.
    let pages: Vec<(usize, Option<usize>)> = ranges
        .iter()
        .flat_map(|&(to, from, len)| {
            (0..len as usize).step_by(PAGE).map(move |k| (to as usize + k, (from != 0).then_some(from as usize + k)))
        })
        .collect();
    if pages.iter().any(|p| p.0 % PAGE != 0 || p.1.is_some_and(|from| from % PAGE != 0)) {
        return ranges.iter().all(|&(to, from, len)| map_alias(to, from, len));
    }
    let mut ok = true;
    let mut at = 0;
    while at < pages.len() {
        let _busy = Busy::begin();
        let mut physical = physical();
        let mut ops: Vec<Op> = Vec::new();
        let mut touched = std::collections::HashSet::new();
        for &(to, from) in &pages[at..] {
            // A page the group changes already, or one it would be mapped
            // from: after it.
            if ops.len() == GROUP || touched.contains(&to) || from.is_some_and(|from| touched.contains(&from)) {
                break;
            }
            let slice = from.map(|from| physical.slice_at(from));
            ok &= !matches!(slice, Some(None));
            touched.insert(to);
            ops.push(Op::new(to, slice.flatten()));
            at += 1;
        }
        let _changing = hle_gpu::title_memory_remapping();
        ok &= change(&mut physical, ops);
    }
    ok
}

/// Maps (page number not 0) or unmaps each address; false if a page is not
/// the title's or the host refuses one.
fn scatter(wanted: &[(usize, usize)]) -> bool {
    let mut ok = true;
    let mut at = 0;
    while at < wanted.len() {
        let _busy = Busy::begin();
        let mut costed = Costed::begin(None);
        let mut ops: Vec<Op> = Vec::new();
        let mut physical = physical();
        if let Some(costed) = &mut costed {
            costed.waited = costed.started.elapsed().as_nanos() as u64;
        }
        // (`HLE_REMAP_SAME`) Pages there already, told after the change.
        let mut same_at: Vec<usize> = Vec::new();
        let mode = remap_same();
        {
            let table = page_table();
            let mut touched = std::collections::HashSet::new();
            for &(to, page) in &wanted[at..] {
                if ops.len() == GROUP || !touched.insert(to) {
                    break;
                }
                let slice = table.pages.get(&page).cloned();
                if page != 0 && slice.is_none() {
                    tracing::warn!(page, "XMemMapPhysicalPagesScatter: unknown page");
                    ok = false;
                }
                at += 1;
                if mode != 0 {
                    let there = physical.slice_at(to);
                    let same = match (&slice, &there) {
                        (Some(a), Some(b)) => Arc::ptr_eq(&a.section, &b.section) && a.index == b.index,
                        (None, None) => page == 0 && shows_nothing(&physical, to, PAGE),
                        _ => false,
                    };
                    same_count(1, page != 0, same);
                    if same {
                        if page != 0 {
                            same_at.push(to);
                        }
                        continue;
                    }
                }
                ops.push(Op::new(to, slice));
            }
        }
        if let Some(costed) = &mut costed {
            costed.pages = Some(ops.len());
        }
        if !ops.is_empty() {
            let _changing = hle_gpu::title_memory_remapping();
            ok &= change(&mut physical, ops);
        }
        drop(physical);
        if mode == 1 {
            for to in same_at {
                hle_gpu::kernel_will_write(to, PAGE);
            }
        }
    }
    ok
}

/// What a mapping of pages that are shown there already does
/// (`HLE_REMAP_SAME`; default 0 = mapped again as the base tree
/// does, until an A/B run; our tree's default was 1): 1: no view is taken away or made,
/// and the GPU side is told the bytes may have changed; 2: nothing; 0: the
/// pages are mapped again. The title's CPU view only (`XMemMapPhysicalPages`
/// and its scatter form); the GPU view's copies of mappings go as before.
fn remap_same() -> u8 {
    static MODE: LazyLock<u8> =
        LazyLock::new(|| std::env::var("HLE_REMAP_SAME").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(0));
    *MODE
}

/// Whether `[base, base + pages)` shows `pages` already, page for page (none
/// unknown).
fn shows(physical: &Physical, base: usize, pages: &[usize]) -> bool {
    let table = page_table();
    pages.iter().enumerate().all(|(i, page)| {
        let (Some(want), Some(there)) = (table.pages.get(page), physical.slice_at(base + i * PAGE)) else {
            return false;
        };
        Arc::ptr_eq(&want.section, &there.section) && want.index == there.index
    })
}

/// Whether no view shows any of `[base, base + len)`.
fn shows_nothing(physical: &Physical, base: usize, len: usize) -> bool {
    let before = physical.views.range(..=base).next_back().is_some_and(|(at, (size, _))| at + size > base);
    !before && physical.views.range(base..base.saturating_add(len)).next().is_none()
}

/// Since the last line: pages asked to be mapped or unmapped, of
/// them there already, of nothing unmapped (nothing done).
static SAME: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Counts `n` pages asked (`mapped`: pages, not an unmapping; `same`: there
/// already), with a line every five seconds.
fn same_count(n: usize, mapped: bool, same: bool) {
    SAME[0].fetch_add(n as u64, Ordering::Relaxed);
    if same {
        SAME[if mapped { 1 } else { 2 }].fetch_add(n as u64, Ordering::Relaxed);
    }
    static LAST: Mutex<Option<std::time::Instant>> = Mutex::new(None);
    let Ok(mut last) = LAST.try_lock() else {
        return;
    };
    let now = std::time::Instant::now();
    let secs = now.duration_since(*last.get_or_insert(now)).as_secs_f64();
    if secs < 5.0 {
        return;
    }
    *last = Some(now);
    let w = [0, 1, 2].map(|i| SAME[i].swap(0, Ordering::Relaxed) as f64 / secs);
    tracing::info!(
        "title memory mappings asked for, a second over {secs:.0} s: {:.0} pages mapped or unmapped ({:.0} of them there already, {:.0} of nothing unmapped: nothing done) (HLE_REMAP_SAME={})",
        w[0],
        w[1],
        w[2],
        remap_same()
    );
}

/// Pages changed under the locks at once.
const GROUP: usize = 64;

/// How many threads map a group of pages side by side (`HLE_MAP_THREADS`;
/// 8 unless set; 1: the caller alone, a page after the other; `auto`: 1 while
/// mapping takes little of the time, [`WIDE`] while the title streams as fast
/// as its pages are mapped, [`Busy`]).
///
/// shortcut: `auto` is not the default. The intro's diner was there in time
/// with it (one run, textures-d3), but in the dorm, where each call takes 0.3
/// ms of something that only one at a time gets (until a step of the mission,
/// after which it takes 0.01), 16 threads map no more pages than one, and the
/// groups hold the mapping lock: 260 ms a frame against 125 (textures-d4, -d2).
///
/// Mapping and unmapping a view wait for a lock that every protection change
/// of a view takes too, and our guards make 100,000 of those a second, from
/// many threads, in the world: 0.2 to 4 ms a page. One thread stands in that
/// queue once at a time. In a bench (60,000 views, five threads changing
/// protections) one thread mapped 1,500 pages a second, eight 30,000.
fn side_by_side() -> usize {
    // Diagnostics: 1 and 8 by turns.
    #[cfg(all(windows, feature = "diagnostics"))]
    if let Some(on) = hle_gpu::switched("HLE_MAP_THREADS") {
        return if on { 8 } else { 1 };
    }
    match asked_threads() {
        Some(n) => n,
        None if BUSY.2.load(Ordering::Relaxed) => WIDE,
        None => 1,
    }
}

/// Threads while the title streams fast: they stand in the host's queue side
/// by side, each for a millisecond or two a page in the world's first seconds.
const WIDE: usize = 16;

/// `HLE_MAP_THREADS` as a number; `None`: by how much there is to map.
fn asked_threads() -> Option<usize> {
    static ASKED: LazyLock<Option<usize>> = LazyLock::new(|| {
        match std::env::var("HLE_MAP_THREADS") {
            Ok(v) if v.trim() == "auto" => None,
            v => Some(v.ok().and_then(|v| v.trim().parse().ok()).unwrap_or(8).clamp(1, 32)),
        }
    });
    *ASKED
}

/// Of the window under way: when it began, the nanoseconds spent mapping in
/// it; and whether the last one was busy.
static BUSY: (Mutex<Option<std::time::Instant>>, AtomicU64, std::sync::atomic::AtomicBool) =
    (Mutex::new(None), AtomicU64::new(0), std::sync::atomic::AtomicBool::new(false));

/// Counts the time a mapping call of the title's takes, as long as it lives.
/// More than a quarter of a window, and the calls are what loading waits for
/// (one thread of the title's makes them); less than a twentieth, they are
/// not any more.
struct Busy(std::time::Instant);

impl Busy {
    fn begin() -> Busy {
        Busy(std::time::Instant::now())
    }
}

/// Whether mapping is busy after a window of `window` with `spent` in it.
fn busy_after(was: bool, spent: std::time::Duration, window: std::time::Duration) -> bool {
    spent * if was { 20 } else { 4 } > window
}

impl Drop for Busy {
    fn drop(&mut self) {
        const WINDOW: std::time::Duration = std::time::Duration::from_millis(250);
        let now = std::time::Instant::now();
        let all = BUSY.1.fetch_add((now - self.0).as_nanos() as u64, Ordering::Relaxed) + (now - self.0).as_nanos() as u64;
        let mut began = BUSY.0.lock().unwrap_or_else(|e| e.into_inner());
        let window = now - *began.get_or_insert(self.0);
        if window < WINDOW {
            return;
        }
        *began = Some(now);
        BUSY.1.store(0, Ordering::Relaxed);
        let was = BUSY.2.load(Ordering::Relaxed);
        let is = busy_after(was, std::time::Duration::from_nanos(all), window);
        if was != is {
            BUSY.2.store(is, Ordering::Relaxed);
            static SAID: AtomicU64 = AtomicU64::new(0);
            if asked_threads().is_none() && SAID.fetch_add(1, Ordering::Relaxed) < 200 {
                tracing::info!(
                    "title pages are mapped by {} (HLE_MAP_THREADS): {:.0} ms of the last {:.0} ms went into mapping calls",
                    if is { "several threads" } else { "the caller alone" },
                    all as f64 / 1e6,
                    window.as_secs_f64() * 1e3
                );
            }
        }
    }
}

/// A page of address space to unmap and, with a slice, map anew.
struct Op {
    at: usize,
    slice: Option<Slice>,
    /// A view of this page alone is there, to be unmapped.
    had: bool,
    /// The placeholder is the page's own (or will be, after the unmapping).
    own: bool,
    /// (`HLE_POOL_DISCARD`) What the view taken away showed.
    old: Option<Slice>,
    /// (`HLE_SOFT_VIEWS`) The view taken away was in the books alone:
    /// there is nothing to unmap.
    soft: bool,
}

impl Op {
    fn new(at: usize, slice: Option<Slice>) -> Op {
        Op { at, slice, had: false, own: false, old: None, soft: false }
    }

    /// The system calls; whether the host did as asked.
    fn run(&self) -> bool {
        if self.had && !self.soft {
            // SAFETY: a view we mapped; it becomes a placeholder again.
            let gone = counted(Call::Unmap, || unsafe {
                UnmapViewOfFile2(
                    GetCurrentProcess(),
                    MEMORY_MAPPED_VIEW_ADDRESS { Value: self.at as *mut c_void },
                    MEM_PRESERVE_PLACEHOLDER,
                )
            });
            if gone == 0 {
                return false;
            }
        }
        let Some(slice) = &self.slice else {
            return true;
        };
        show(self.at, PAGE, slice, self.own)
    }
}

/// Does `ops`, each of another page, side by side: first what is noted of
/// the pages goes, then the system calls, then what is there now is noted.
/// With [`PHYSICAL`] and the change of mapping (`title_memory_remapping`)
/// held.
fn change(physical: &mut Physical, mut ops: Vec<Op>) -> bool {
    for op in &mut ops {
        let there = physical
            .views
            .range(..=op.at)
            .next_back()
            .filter(|(base, view)| op.at < **base + view.0)
            .map(|(base, view)| (*base, view.0));
        match there {
            Some((base, PAGE)) if base == op.at => {
                if let Some((size, slice)) = physical.views.remove(&op.at) {
                    shown_mut().forget(op.at, size, &slice);
                    op.old = Some(slice);
                }
                op.soft = soft::take(op.at) == Some(false);
                hle_gpu::title_memory_unmapping(op.at, PAGE);
                physical.holes.remove(&op.at);
                (op.had, op.own) = (true, lean());
            }
            // Part of a larger view.
            Some(_) => {
                unmap(physical, op.at, PAGE);
            }
            None => {}
        }
        if op.had {
            continue;
        }
        op.own = physical.holes.remove(&op.at) == Some(PAGE) && lean();
        if op.slice.is_some() && !op.own {
            // Cut out of a larger placeholder here, not side by side: a
            // thread that maps a piece while others cut the same one can
            // fail.
            split(op.at, PAGE);
            op.own = true;
        }
    }
    let done = pool::all(ops);
    let mut ok = true;
    for (op, done) in done {
        match op.slice {
            _ if op.had && done => {
                // (`HLE_UNMAP_EXACT`, `HLE_WINDOW_UNMAP`) The page's old
                // view is really gone (a new one may show other bytes there).
                hle_gpu::hlehooks::title_memory_unmapped(op.at, PAGE);
                if let Some(old) = &op.old {
                    pool_discard::unshown(physical, old);
                }
                if let Some(slice) = op.slice {
                    shown_mut().note(op.at, PAGE, &slice);
                    hle_gpu::title_memory_remapped(op.at, PAGE);
                    hle_gpu::title_memory_view(op.at, PAGE, slice.section.handle as usize, (slice.index * PAGE) as u64);
                    physical.views.insert(op.at, (PAGE, slice));
                } else {
                    physical.holes.insert(op.at, PAGE);
                }
            }
            Some(slice) if done => {
                // As in `map`.
                shown_mut().note(op.at, PAGE, &slice);
                hle_gpu::title_memory_remapped(op.at, PAGE);
                hle_gpu::title_memory_view(op.at, PAGE, slice.section.handle as usize, (slice.index * PAGE) as u64);
                physical.views.insert(op.at, (PAGE, slice));
            }
            None if op.had && done => {
                physical.holes.insert(op.at, PAGE);
            }
            _ => ok &= done,
        }
    }
    ok
}

/// The threads that do the system calls of [`change`].
mod pool {
    use std::collections::VecDeque;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex, OnceLock};

    use super::{Op, side_by_side};

    struct Batch {
        ops: Vec<(Op, AtomicBool)>,
        next: AtomicUsize,
        /// Ops not done yet.
        left: AtomicUsize,
        over: (Mutex<bool>, Condvar),
    }

    impl Batch {
        /// Does ops until none is left to begin.
        fn work(&self) {
            loop {
                let i = self.next.fetch_add(1, Ordering::Relaxed);
                let Some((op, done)) = self.ops.get(i) else {
                    return;
                };
                done.store(op.run(), Ordering::Release);
                if self.left.fetch_sub(1, Ordering::AcqRel) == 1 {
                    *self.over.0.lock().unwrap_or_else(|e| e.into_inner()) = true;
                    self.over.1.notify_all();
                }
            }
        }
    }

    struct Pool {
        batches: Mutex<VecDeque<Arc<Batch>>>,
        more: Condvar,
    }

    fn pool() -> &'static Pool {
        static POOL: OnceLock<Pool> = OnceLock::new();
        static STARTED: std::sync::Once = std::sync::Once::new();
        let pool = POOL.get_or_init(|| Pool { batches: Mutex::default(), more: Condvar::new() });
        STARTED.call_once(|| {
            let started = (1..super::asked_threads().unwrap_or(super::WIDE).max(side_by_side()))
                .filter(|i| std::thread::Builder::new().name(format!("mapping {i}")).spawn(|| serve(pool)).is_ok())
                .count();
            tracing::info!(started, "threads that map pages side by side (HLE_MAP_THREADS=1: none)");
        });
        pool
    }

    fn serve(pool: &Pool) {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL,
        };
        // SAFETY: a plain call on our own thread.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
        let mut batches = pool.batches.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let Some(batch) = batches.front().cloned() else {
                batches = pool.more.wait(batches).unwrap_or_else(|e| e.into_inner());
                continue;
            };
            if batch.next.load(Ordering::Relaxed) >= batch.ops.len() {
                // All begun: nobody needs to see it any more.
                if batches.front().is_some_and(|b| Arc::ptr_eq(b, &batch)) {
                    batches.pop_front();
                }
                continue;
            }
            drop(batches);
            batch.work();
            batches = pool.batches.lock().unwrap_or_else(|e| e.into_inner());
        }
    }

    /// Runs `ops`; each with whether the host did it.
    pub(super) fn all(ops: Vec<Op>) -> Vec<(Op, bool)> {
        // Waking the others takes longer than a few quick calls.
        if ops.len() < 3 {
            return ops
                .into_iter()
                .map(|op| {
                    let done = op.run();
                    (op, done)
                })
                .collect();
        }
        let n = ops.len();
        let batch = Arc::new(Batch {
            ops: ops.into_iter().map(|op| (op, AtomicBool::new(false))).collect(),
            next: AtomicUsize::new(0),
            left: AtomicUsize::new(n),
            over: Default::default(),
        });
        let pool = pool();
        pool.batches.lock().unwrap_or_else(|e| e.into_inner()).push_back(batch.clone());
        if n > side_by_side() {
            pool.more.notify_all();
        } else {
            (1..n).for_each(|_| pool.more.notify_one());
        }
        batch.work();
        let mut over = batch.over.0.lock().unwrap_or_else(|e| e.into_inner());
        while !*over {
            over = batch.over.1.wait(over).unwrap_or_else(|e| e.into_inner());
        }
        drop(over);
        // No worker changes it any more (one may still hold it for a moment).
        batch
            .ops
            .iter()
            .map(|(op, done)| {
                let op = Op { at: op.at, slice: op.slice.clone(), had: op.had, own: op.own, old: op.old.clone(), soft: op.soft };
                (op, done.load(Ordering::Acquire))
            })
            .collect()
    }
}

/// Maps `slice` and the slices after it over `[base, base + len)`, which
/// must lie in one placeholder.
fn map(physical: &mut Physical, base: usize, len: usize, slice: Slice) -> bool {
    let own = physical.holes.remove(&base) == Some(len) && lean();
    if !show(base, len, &slice, own) {
        return false;
    }
    // Noted before the GPU side is told: bytes DirectStorage put in earlier,
    // without notice at these addresses ([`pages_written`]), are there by
    // the time the copies of them go.
    shown_mut().note(base, len, &slice);
    // New contents, read-write: the GPU side's copies no longer guard it.
    hle_gpu::title_memory_remapped(base, len);
    // What the range shows now, for the GPU side's in-place census.
    hle_gpu::title_memory_view(base, len, slice.section.handle as usize, (slice.index * PAGE) as u64);
    physical.views.insert(base, (len, slice));
    true
}

/// Cuts `[base, base + len)` out of the placeholder it is in (which fails
/// harmlessly when the range is the whole placeholder).
fn split(base: usize, len: usize) {
    // SAFETY: acts only on a placeholder.
    counted(Call::Split, || unsafe {
        VirtualFree(
            base as *mut c_void,
            len,
            MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER,
        )
    });
}

/// The system calls of [`map`]; `own`: the placeholder at `base` is `len`
/// long already.
fn show(base: usize, len: usize, slice: &Slice, own: bool) -> bool {
    let map_view = || {
        // SAFETY: maps the section over a placeholder; acts only on one.
        counted(Call::Map, || unsafe {
            MapViewOfFile3(
                slice.section.handle,
                GetCurrentProcess(),
                base as *const c_void,
                (slice.index * PAGE) as u64,
                len,
                MEM_REPLACE_PLACEHOLDER,
                PAGE_READWRITE,
                std::ptr::null_mut(),
                0,
            )
        })
    };
    let mut view = if own { map_view() } else { MEMORY_MAPPED_VIEW_ADDRESS { Value: std::ptr::null_mut() } };
    if view.Value as usize != base {
        split(base, len);
        view = map_view();
    }
    if view.Value as usize != base {
        tracing::warn!(
            address = format_args!("{base:#x}"),
            len,
            error = %std::io::Error::last_os_error(),
            "mapping physical pages failed (not a placeholder?)"
        );
        return false;
    }
    if !slice.section.commit_shown(slice.index, base, len) {
        // SAFETY: the view just mapped, back to a placeholder.
        unsafe { UnmapViewOfFile2(GetCurrentProcess(), view, MEM_PRESERVE_PLACEHOLDER) };
        return false;
    }
    true
}

/// Commits the section pages a view shows (once per page, whichever view).
fn commit(base: usize, len: usize) -> bool {
    if on_wine() {
        return true; // sections are committed whole there
    }
    // SAFETY: `[base, base + len)` is a view of a reserved section.
    if !unsafe { VirtualAlloc(base as *const c_void, len, MEM_COMMIT, PAGE_READWRITE) }.is_null() {
        return true;
    }
    commit_refused(len, "physical pages", std::io::Error::last_os_error());
    false
}

/// Reports memory the host would not give: at the Windows commit limit to
/// `crashes.log`, since the title usually faults soon after on the null it
/// gets; otherwise as a warning.
fn commit_refused(len: usize, what: &str, error: std::io::Error) {
    if error.raw_os_error() == Some(ERROR_COMMITMENT_LIMIT as i32) {
        let mut info = PERFORMANCE_INFORMATION {
            cb: size_of::<PERFORMANCE_INFORMATION>() as u32,
            ..Default::default()
        };
        // SAFETY: the buffer and size describe a writable PERFORMANCE_INFORMATION.
        let queried = unsafe { K32GetPerformanceInfo(&mut info, info.cb) } != 0;
        hle_loader::log_crash(&commit_limit_message(
            len,
            what,
            &error,
            queried.then_some(&info),
        ));
    } else {
        tracing::warn!(len, %error, "committing {what} failed");
    }
}

fn commit_limit_message(
    len: usize,
    what: &str,
    error: &std::io::Error,
    info: Option<&PERFORMANCE_INFORMATION>,
) -> String {
    let mut message = format!(
        "hle-d3d12: Windows commit limit reached while committing {len} bytes of {what}: {error}.\n"
    );
    if let Some(info) = info {
        use std::fmt::Write;

        let committed = info.CommitTotal * info.PageSize / MIB;
        let limit = info.CommitLimit * info.PageSize / MIB;
        let _ = writeln!(
            message,
            "System commit: {committed} MiB of {limit} MiB in use."
        );
    }
    message.push_str(
        "Close other applications or increase the Windows paging file size, then retry.\n",
    );
    message
}

/// Returns `[base, base + len)` to placeholders; views reaching past it
/// are mapped again outside it.
fn unmap(physical: &mut Physical, base: usize, len: usize) {
    // No bytes: no view to return. The search below would still find the
    // view holding `base` and cut it in two there, and its range of views
    // starting inside would run backwards (which `BTreeMap` panics on).
    if len == 0 {
        return;
    }
    let end = base + len;
    // Views do not overlap: the one holding `base`, then those starting
    // inside (the GPU's page mappings make one view per page).
    let first = physical
        .views
        .range(..=base)
        .next_back()
        .filter(|(at, (size, _))| *at + size > base)
        .map(|(at, _)| *at);
    let hit: Vec<usize> = first
        .into_iter()
        .chain(physical.views.range(base + 1..end).map(|(at, _)| *at))
        .collect();
    // (`HLE_POOL_DISCARD`) The pages that lost a view, looked at once
    // the views are as they stay.
    let mut lost: Vec<Slice> = Vec::new();
    for at in hit {
        let Some((size, slice)) = physical.views.remove(&at) else {
            continue;
        };
        shown_mut().forget(at, size, &slice);
        // (`HLE_SOFT_VIEWS`) A view in the books alone: nothing to unmap.
        let soft = soft::take(at);
        if at < base || at + size > end {
            // Parts of it stay, and are mapped again below.
            hle_gpu::title_memory_splitting(at, size);
        }
        hle_gpu::title_memory_unmapping(at, size);
        let gone = if soft == Some(false) {
            1
        } else {
            // SAFETY: a view we mapped; it becomes a placeholder again.
            counted(Call::Unmap, || unsafe {
                UnmapViewOfFile2(
                    GetCurrentProcess(),
                    MEMORY_MAPPED_VIEW_ADDRESS {
                        Value: at as *mut c_void,
                    },
                    MEM_PRESERVE_PLACEHOLDER,
                )
            })
        };
        if gone != 0 && at >= base && at + size <= end {
            physical.holes.insert(at, size);
        }
        if at < base {
            map(physical, at, base - at, slice.clone());
        }
        if at + size > end {
            let index = slice.index + (end - at) / PAGE;
            map(physical, end, at + size - end, Slice { index, section: slice.section.clone() });
        }
        // (`HLE_UNMAP_EXACT`, `HLE_WINDOW_UNMAP`) What of the view
        // lay inside the range is really gone (the rest was mapped again).
        if gone != 0 {
            let (lo, hi) = (at.max(base), (at + size).min(end));
            if lo < hi {
                hle_gpu::hlehooks::title_memory_unmapped(lo, hi - lo);
                if pool_discard::on() {
                    lost.extend((lo..hi).step_by(PAGE).map(|a| Slice { index: slice.index + (a - at) / PAGE, section: slice.section.clone() }));
                }
            }
        }
    }
    for page in &lost {
        pool_discard::unshown(physical, page);
    }
}

/// `HLE_SOFT_VIEWS` (default off):
/// views of the GPU's page-mapping copies (`map_alias`, `map_aliases`: the
/// title's `CopyPageMappingsBatchX`) kept in our books alone. The title's GPU
/// view of its streaming pool is not touched by its CPU, and each such view
/// cost a `MapViewOfFile3` and later an `UnmapViewOfFile2`, behind the
/// kernel's address-space lock, and slow when RAM runs short: the frame log's
/// "remapping" time while driving (126-217 ms a second, peaks of 1.7-1.95 s,
/// nearly all of it inside those calls).
///
/// - `copies` (or `1`; the title's own CPU-view mapping calls are not kept
///   so): such a view of one page is noted in [`Physical`], [`SHOWN`] and
///   told to the GPU side as mapped, exactly as [`map`] does, over a
///   placeholder of its own (cut once, the first time the address is used),
///   and the host maps nothing; taking it away calls nothing either. Only
///   pages committed and in a section with a lasting view
///   ([`Section::lasting`]) are kept so; others are mapped as before
///   (counted). The GPU side reads such a view from its pages ([`soft::read`]),
///   guards it in its books, and has it made real (`make_real`) before
///   anything that does not fault (our writes, the kernel's, the title's
///   questions to the host about it); anything that faults (the title's CPU,
///   a direct read of ours) has it made real in its handler, and the access
///   is made again.
/// - `verify`: every such view is mapped as before (no change at all) and
///   recorded as one that would be kept; our reads of it are compared with
///   what the books would have given (`hle_gpu` `soft_verify`), and our
///   writes and the kernel's that would have made one real are counted.
///
/// Why this cannot deadlock: nothing here waits for a mapping call. `BOOKS`
/// is held only for its own map's changes, a copy out of the lasting view and
/// the one `MapViewOfFile3` of a view made real, and nothing that holds it
/// calls the GPU side or takes another lock; the GPU side asks for the guards'
/// lock with `try_write` only around `make_real`, so a fault on a thread that
/// holds it (or [`PHYSICAL`]) never waits. Lock order where both are held:
/// [`PHYSICAL`], then `BOOKS`; the guards, then `BOOKS`.
///
/// Line every 5 s: "soft views (HLE_SOFT_VIEWS=...) ...".
mod soft {
    use std::collections::{BTreeMap, HashSet};
    use std::ffi::c_void;
    use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
    use std::sync::{LazyLock, RwLock};

    use windows_sys::Win32::System::Memory::{
        MEM_PRESERVE_PLACEHOLDER, MEM_RELEASE, MEM_REPLACE_PLACEHOLDER, MapViewOfFile3, PAGE_READONLY, PAGE_READWRITE,
        VirtualFree, VirtualProtect,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    use super::{PAGE, Physical, Slice};

    pub(super) const OFF: u8 = 0;
    pub(super) const COPIES: u8 = 1;
    pub(super) const VERIFY: u8 = 2;

    #[cfg(test)]
    thread_local! {
        /// (Tests) The mode on this thread, beside the process's.
        pub(super) static TEST_MODE: std::cell::Cell<Option<u8>> = const { std::cell::Cell::new(None) };
    }

    /// (Tests) This thread keeps views as `mode` says, the hooks set.
    #[cfg(test)]
    pub(super) fn test_mode(mode: u8) {
        static HOOKS: std::sync::Once = std::sync::Once::new();
        HOOKS.call_once(|| hle_gpu::use_soft_views(hle_gpu::SoftViews { read, make_real, verify, title: (0, 0) }));
        TEST_MODE.with(|m| m.set(Some(mode)));
    }

    /// The title's main image, base and bytes (0, 0 before it is mapped):
    /// the GPU side counts the faults in it as the title's.
    fn title_image() -> (usize, usize) {
        let Some(base) = crate::runtime::main_image() else {
            return (0, 0);
        };
        // SAFETY: the title's image as the loader mapped it, headers first:
        // the DOS header's pointer to the PE header, whose optional header
        // has `SizeOfImage` at 0x38 (both formats).
        unsafe {
            let pe = base + ((base + 0x3c) as *const u32).read_unaligned() as usize;
            if (pe as *const u32).read_unaligned() != 0x4550 {
                return (base, 0);
            }
            (base, ((pe + 0x18 + 0x38) as *const u32).read_unaligned() as usize)
        }
    }

    pub(super) fn mode() -> u8 {
        #[cfg(test)]
        if let Some(mode) = TEST_MODE.with(std::cell::Cell::get) {
            return mode;
        }
        static MODE: LazyLock<u8> = LazyLock::new(|| {
            let mode = match std::env::var("HLE_SOFT_VIEWS").as_deref().map(str::trim) {
                Ok("copies" | "1") => COPIES,
                Ok("verify") => VERIFY,
                _ => OFF,
            };
            if mode != OFF {
                let title = title_image();
                hle_gpu::use_soft_views(hle_gpu::SoftViews { read, make_real, verify, title });
                tracing::info!(
                    mode = if mode == COPIES { "copies" } else { "verify" },
                    title = format_args!("{:#x}+{:#x}", title.0, title.1),
                    "HLE_SOFT_VIEWS: views of the GPU's page-mapping copies kept in the books alone until touched (verify: mapped as before, compared)"
                );
            }
            mode
        });
        *MODE
    }

    #[derive(Default)]
    struct Books {
        /// Views in the books alone, of one page each: what they show.
        soft: BTreeMap<usize, Slice>,
        /// Views that were and were made real (mapped, ours to let go as any).
        made: HashSet<usize>,
        /// (verify) Views mapped as before that would be in the books.
        would: BTreeMap<usize, Slice>,
    }

    static BOOKS: LazyLock<RwLock<Books>> = LazyLock::new(Default::default);

    fn books() -> std::sync::RwLockReadGuard<'static, Books> {
        BOOKS.read().unwrap_or_else(|e| e.into_inner())
    }

    fn books_mut() -> std::sync::RwLockWriteGuard<'static, Books> {
        BOOKS.write().unwrap_or_else(|e| e.into_inner())
    }

    /// Since the last line (see [`line`]).
    static N: [AtomicU64; 20] = [const { AtomicU64::new(0) }; 20];
    const KEPT: usize = 0;
    const GONE_SOFT: usize = 1;
    const REAL_BY: usize = 2; // ..6: by hle_gpu::SOFT_BY_*
    const MAPS_SPARED: usize = 6;
    const UNMAPS_SPARED: usize = 7;
    const NOT_KEPT: usize = 8;
    const MAKE_FAILED: usize = 9;
    const COPY_CALLS: usize = 10;
    const COPY_NS: usize = 11;
    const COPY_LONGEST: usize = 12;
    const TITLE_CALLS: usize = 13;
    const TITLE_NS: usize = 14;
    const TITLE_LONGEST: usize = 15;
    const WOULD: usize = 16;
    const SPLITS: usize = 17;
    const GONE_REAL: usize = 18;
    /// Views in the books now (not since the last line).
    static NOW: AtomicU64 = AtomicU64::new(0);

    fn count(what: usize, n: u64) {
        N[what].fetch_add(n, Relaxed);
    }

    /// `[base, base + PAGE)` to show `slice`, kept in the books alone if it
    /// can be (`copies`): noted as [`super::map`] notes a view. Whether it was;
    /// if not, the caller maps it as before.
    pub(super) fn keep(physical: &mut Physical, base: usize, slice: &Slice) -> bool {
        if mode() != COPIES {
            return false;
        }
        if slice.section.lasting().is_none() || !slice.section.page_committed(slice.index) {
            count(NOT_KEPT, 1);
            return false;
        }
        // A placeholder of its own, as a view made real takes it at once.
        if !(physical.holes.remove(&base) == Some(PAGE) && super::lean()) {
            super::split(base, PAGE);
            count(SPLITS, 1);
        }
        // Known as such on the GPU side before it hears of the view.
        hle_gpu::soft_view_noted(base, PAGE);
        books_mut().soft.insert(base, slice.clone());
        NOW.fetch_add(1, Relaxed);
        super::shown_mut().note(base, PAGE, slice);
        hle_gpu::title_memory_remapped(base, PAGE);
        hle_gpu::title_memory_view(base, PAGE, slice.section.handle as usize, (slice.index * PAGE) as u64);
        physical.views.insert(base, (PAGE, slice.clone()));
        count(KEPT, 1);
        count(MAPS_SPARED, 1);
        true
    }

    /// (verify) `[base, base + PAGE)` was mapped as before and would have been kept.
    pub(super) fn would(base: usize, slice: &Slice) {
        if mode() != VERIFY || slice.section.lasting().is_none() || !slice.section.page_committed(slice.index) {
            return;
        }
        books_mut().would.insert(base, slice.clone());
        hle_gpu::soft_view_would(base, PAGE, true);
        count(WOULD, 1);
    }

    /// The view at `at` is being taken away: `Some(false)` if it was in the
    /// books alone (nothing to unmap: its placeholder is its own), `Some(true)`
    /// if it was and was made real (or, verify, would have been), `None` if it
    /// is none of ours here.
    pub(super) fn take(at: usize) -> Option<bool> {
        if mode() == OFF {
            return None;
        }
        let mut b = books_mut();
        if b.soft.remove(&at).is_some() {
            drop(b);
            NOW.fetch_sub(1, Relaxed);
            hle_gpu::soft_view_gone(at, PAGE);
            count(GONE_SOFT, 1);
            count(UNMAPS_SPARED, 1);
            return Some(false);
        }
        if b.made.remove(&at) {
            drop(b);
            hle_gpu::soft_view_gone(at, PAGE);
            count(GONE_REAL, 1);
            return Some(true);
        }
        if b.would.remove(&at).is_some() {
            drop(b);
            hle_gpu::soft_view_would(at, PAGE, false);
            return Some(true);
        }
        None
    }

    /// `hle_gpu::SoftViews::read`.
    pub(super) fn read(at: usize, to: *mut u8, len: usize) -> (bool, usize) {
        let b = books();
        if let Some((&base, slice)) = b.soft.range(..=at).next_back()
            && at < base + PAGE
        {
            let n = (base + PAGE - at).min(len);
            if let Some(window) = slice.section.lasting() {
                // SAFETY: committed bytes of the section's lasting view, which the
                // slice held in the books keeps; `to` has room for `len` bytes.
                unsafe {
                    std::ptr::copy_nonoverlapping((window + slice.index * PAGE + (at - base)) as *const u8, to, n);
                }
                // (`HLE_POOL_DISCARD`) The page is in our working set now.
                // With the lock still held: a `take` of the view, and so the
                // page's noting for a discard, comes after the mark.
                super::pool_discard::read(&slice.section, slice.index);
                return (true, n);
            }
        }
        let next = b.soft.range(at.saturating_add(1)..).next().map(|(&base, _)| base);
        (false, next.map_or(len, |next| (next - at).min(len)))
    }

    /// `hle_gpu::SoftViews::make_real`. Never logs (it may run in the
    /// fault handler): failures are counted for [`line`].
    fn make_real(at: usize, len: usize, read_only: &dyn Fn(usize) -> bool, by: u8) -> bool {
        let end = at.saturating_add(len.max(1));
        let mut b = books_mut();
        let hits: Vec<usize> =
            b.soft.range(..end).rev().take_while(|(base, _)| **base + PAGE > at).map(|(&base, _)| base).collect();
        let mut any = false;
        for base in hits {
            let Some(slice) = b.soft.get(&base).cloned() else { continue };
            // Mapped read-write and then made read-only where asked: a view
            // mapped read-only could never be opened again.
            let read_only = read_only(base / PAGE);
            let map = || {
                // SAFETY: the section over the view's own placeholder (made
                // when it was kept); acts only on a placeholder.
                unsafe {
                    MapViewOfFile3(
                        slice.section.handle,
                        GetCurrentProcess(),
                        base as *const c_void,
                        (slice.index * PAGE) as u64,
                        PAGE,
                        MEM_REPLACE_PLACEHOLDER,
                        PAGE_READWRITE,
                        std::ptr::null_mut(),
                        0,
                    )
                }
                .Value as usize
                    == base
            };
            // (Not its own placeholder after all: cut out, once more.)
            // SAFETY: acts only on a placeholder; fails harmlessly on one that
            // is the page's own already.
            if !map()
                && (unsafe { VirtualFree(base as *mut c_void, PAGE, MEM_RELEASE | MEM_PRESERVE_PLACEHOLDER) } == 0 || !map())
            {
                count(MAKE_FAILED, 1);
                continue;
            }
            if read_only {
                let mut old = 0;
                // SAFETY: the view just mapped; only its protection changes.
                if unsafe { VirtualProtect(base as *const c_void, PAGE, PAGE_READONLY, &mut old) } == 0 {
                    count(MAKE_FAILED, 1);
                }
            }
            b.soft.remove(&base);
            b.made.insert(base);
            NOW.fetch_sub(1, Relaxed);
            hle_gpu::soft_view_real(base, PAGE);
            count(REAL_BY + usize::from(by.min(3)), 1);
            any = true;
        }
        any
    }

    /// `hle_gpu::SoftViews::verify`: each view of `[at, at + len)` that
    /// would be in the books, its page as mapped against the lasting view's.
    pub(super) fn verify(at: usize, len: usize) -> (u64, u64) {
        let end = at.saturating_add(len);
        let b = books();
        let (mut same, mut differ) = (0, 0);
        for (&base, slice) in b.would.range(at.saturating_sub(PAGE - 1)..end) {
            if base + PAGE <= at {
                continue;
            }
            let Some(window) = slice.section.lasting() else { continue };
            // SAFETY: a view mapped for real (its unmapping waits for the
            // books: `take`), and the same page in the section's lasting view.
            let (here, there) = unsafe {
                (
                    std::slice::from_raw_parts(base as *const u8, PAGE),
                    std::slice::from_raw_parts((window + slice.index * PAGE) as *const u8, PAGE),
                )
            };
            if here == there {
                same += 1;
            } else {
                differ += 1;
                static SAID: AtomicU64 = AtomicU64::new(0);
                if SAID.fetch_add(1, Relaxed) < 20 {
                    let k = here.iter().zip(there).position(|(a, b)| a != b).unwrap_or(0);
                    tracing::warn!(
                        view = format_args!("{base:#x}"),
                        section = format_args!("{:#x}", slice.section.handle as usize),
                        page = slice.index,
                        first_byte = k,
                        "soft views (HLE_SOFT_VIEWS=verify): a view's bytes differ from what the books read (or changed between the two reads)"
                    );
                }
            }
        }
        (same, differ)
    }

    /// The title asks the host about `[at, at + len)` (a question, an
    /// allocation at an address): views in the books there are made real first.
    pub(super) fn title_asks(at: usize, len: usize) {
        if mode() == COPIES {
            hle_gpu::soft_make_real(at, len, hle_gpu::SOFT_BY_TITLE_CALL);
        }
    }

    thread_local! {
        static DEPTH: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }

    /// Times a mapping call, the outermost on its thread, while it lives
    /// (counted with the switch set, `verify` too: the two runs compare).
    pub(super) struct Timed(Option<(std::time::Instant, usize)>);

    impl Timed {
        pub(super) fn copies() -> Timed {
            Timed::begin(COPY_CALLS)
        }

        pub(super) fn title() -> Timed {
            Timed::begin(TITLE_CALLS)
        }

        fn begin(kind: usize) -> Timed {
            if mode() == OFF {
                return Timed(None);
            }
            let outer = DEPTH.with(|d| {
                d.set(d.get() + 1);
                d.get() == 1
            });
            Timed(outer.then(|| (std::time::Instant::now(), kind)))
        }
    }

    impl Drop for Timed {
        fn drop(&mut self) {
            if mode() == OFF {
                return;
            }
            DEPTH.with(|d| d.set(d.get().saturating_sub(1)));
            let Some((began, kind)) = self.0 else { return };
            let ns = began.elapsed().as_nanos() as u64;
            count(kind, 1);
            count(kind + 1, ns);
            N[kind + 2].fetch_max(ns, Relaxed);
            line();
        }
    }

    /// The line, every five seconds.
    fn line() {
        static LAST: AtomicU64 = AtomicU64::new(0);
        static START: LazyLock<std::time::Instant> = LazyLock::new(std::time::Instant::now);
        let now = START.elapsed().as_millis() as u64;
        let last = LAST.load(Relaxed);
        if now < last + 5000 || LAST.compare_exchange(last, now, Relaxed, Relaxed).is_err() {
            return;
        }
        let n: Vec<u64> = N.iter().map(|n| n.swap(0, Relaxed)).collect();
        let g = hle_gpu::soft_view_counts();
        let ms = |ns: u64| ns as f64 / 1e6;
        tracing::info!(
            "soft views (HLE_SOFT_VIEWS={}), last {:.1} s: kept soft {} (in the books now {}), let go untouched {}, let go after made real {}; \
             made real by a title fault {}, by a fault of other code {}, by our writes {}, by title calls {}; \
             map calls spared {}, unmap calls spared {}, placeholders cut {}, not kept (uncommitted or no lasting view) {}, made real FAILED {}; \
             time in the mapping calls: copies {} calls {:.1} ms (longest {:.1} ms), title's own {} calls {:.1} ms (longest {:.1} ms); \
             reads from the books {} ({} KiB); guarded in the books {} here, {} as another view; made real read-only for want of the guards' lock {}, \
             writes let through to such {}; verify: views that would be kept {}, our reads of them {} ({} KiB), pages compared the same {}, DIFFERING {}, \
             our writes and the kernel's that would make one real {}",
            match mode() {
                COPIES => "copies",
                _ => "verify",
            },
            (now - last) as f64 / 1e3,
            n[KEPT],
            NOW.load(Relaxed),
            n[GONE_SOFT],
            n[GONE_REAL],
            n[REAL_BY],
            n[REAL_BY + 1],
            n[REAL_BY + 2],
            n[REAL_BY + 3],
            n[MAPS_SPARED],
            n[UNMAPS_SPARED],
            n[SPLITS],
            n[NOT_KEPT],
            n[MAKE_FAILED],
            n[COPY_CALLS],
            ms(n[COPY_NS]),
            ms(n[COPY_LONGEST]),
            n[TITLE_CALLS],
            ms(n[TITLE_NS]),
            ms(n[TITLE_LONGEST]),
            g[0],
            g[1] >> 10,
            g[2],
            g[3],
            g[4],
            g[5],
            n[WOULD],
            g[6],
            g[7] >> 10,
            g[8],
            g[9],
            g[10]
        );
    }

    #[cfg(test)]
    pub(super) fn soft_now(at: usize) -> bool {
        books().soft.contains_key(&at)
    }

    #[cfg(test)]
    pub(super) fn made_now(at: usize) -> bool {
        books().made.contains(&at)
    }
}

/// (Storage wait job, ported) `HLE_POOL_DISCARD` (default 0,
/// the base tree's behaviour, until an A/B run; 1 on, our tree's default;
/// needs the section's lasting view, `HLE_SECTION_WINDOW`, the base
/// tree's form of our `HLE_DSTORAGE_LINEAR_VIEW`). The lasting view
/// keeps every page DirectStorage ever wrote through it in this process's
/// working set, also after the title has given the page back (run-49: 24.7
/// GB working set against 19.1). The title's streaming pool is one
/// allocation it shows whole at one address for good (its pool view) and
/// maps page by page into its CPU and GPU streaming views from a free list;
/// a page shown by no view but a whole-section one is on that free list and
/// its bytes are dead (with `HLE_SECTION_MB` the pool view is one view of
/// each of the pool's sections, side by side in order, and a view of a whole
/// section counts only as such a piece of a view of all of its allocation:
/// [`pool_discard::only_whole_views`]). Such a page, still so [`pool_discard::delay`] after it was
/// last unmapped and while free RAM is under `HLE_POOL_DISCARD_BELOW_MB`
/// (4096; 0: always), is reset in the lasting view (`MEM_RESET`) and taken
/// out of the working set (`VirtualUnlock`), under the views' lock, so no
/// map of it can come between the check and the reset. Pages of sections
/// without a whole view are never touched. `HLE_POOL_DISCARD_DELAY_S`:
/// 0 (default) adaptive 2-10 s, N fixed. Line every 30 s: "pool discard: ...".
///
/// `HLE_POOL_DISCARD_FRESH=1` (default off): a page DirectStorage wrote
/// again after the unmapping that noted it (a refill the title is yet to map)
/// is kept when its discard comes due, not reset with the new bytes in it; it
/// is looked at again once it is unmapped again. Such pages are counted with
/// the switch or without ("written again after their unmapping").
///
/// `HLE_POOL_DISCARD_SOFT=1` (default off): a page the books read through
/// the lasting view ([`soft::read`], `HLE_SOFT_VIEWS=copies`) counts as
/// resident, as one written through it does, and is discarded the same way;
/// before, only DirectStorage's writes made a page resident, and the pages the
/// books read stayed in the working set. A read is no refill: it leaves the
/// discarded bit as it is. The books' reads of a page discarded and not
/// written since are counted with the switch or without ("read while
/// discarded"): they get what the reset left (zeros or the old bytes) unless
/// the title refilled the page through a view of its own, which no bit here
/// sees.
mod pool_discard {
    use std::collections::{HashMap, VecDeque};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
    use std::sync::{Arc, LazyLock, Mutex, OnceLock};
    use std::time::{Duration, Instant};

    use super::{PAGE, Physical, Section, Slice};

    pub(super) fn on() -> bool {
        static ON: OnceLock<bool> = OnceLock::new();
        *ON.get_or_init(|| {
            let window = std::env::var_os("HLE_SECTION_WINDOW").is_none_or(|v| v != "0");
            let on = window && std::env::var_os("HLE_POOL_DISCARD").is_some_and(|v| v == "1");
            tracing::info!(on, "HLE_POOL_DISCARD: pool pages the title has given back (shown by no view but its whole pool view) are reset and taken out of the working set in the section's lasting view while free RAM is short");
            if on {
                let switch = |name: &str| std::env::var_os(name).is_some_and(|v| v == "1");
                let (fresh, soft) = (switch("HLE_POOL_DISCARD_FRESH"), switch("HLE_POOL_DISCARD_SOFT"));
                KEEP_FRESH.store(fresh, Relaxed);
                SOFT_READS.store(soft, Relaxed);
                tracing::info!(
                    fresh,
                    soft,
                    "HLE_POOL_DISCARD_FRESH: pool pages DirectStorage wrote again after their unmapping are kept when their discard comes due (counted either way); HLE_POOL_DISCARD_SOFT: pool pages the books read through the lasting view count as resident and are discarded too"
                );
            }
            on
        })
    }

    /// `HLE_POOL_DISCARD_FRESH` and `HLE_POOL_DISCARD_SOFT`, read
    /// with [`on`]: off until it has been asked, and without the discard.
    static KEEP_FRESH: AtomicBool = AtomicBool::new(false);
    static SOFT_READS: AtomicBool = AtomicBool::new(false);

    /// Pages resident through the lasting views, discarded since the
    /// start, resets refused, rewritten within 5 s of their discard;
    /// pages whose discard came due after DirectStorage wrote them again
    /// since their unmapping (kept or not, [`claim`]); the books' reads of
    /// pages discarded and not written since ([`read`]).
    static COUNTS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];
    const RESIDENT: usize = 0;
    const DISCARDED: usize = 1;
    const FAILED: usize = 2;
    const REWRITTEN: usize = 3;
    const WRITTEN_AGAIN: usize = 4;
    const READ_DISCARDED: usize = 5;

    /// Pages that lost a view, to look at again later: when, and the page.
    static UNSHOWN: Mutex<VecDeque<(Instant, Slice)>> = Mutex::new(VecDeque::new());
    /// The most pages kept noted.
    const UNSHOWN_MOST: usize = 1 << 18;
    /// When each page was discarded, until written again (or 5 s on).
    static DISCARDED_AT: LazyLock<Mutex<HashMap<(usize, usize), Instant>>> = LazyLock::new(Default::default);
    /// Discards in the adaptive window, and of them rewritten within 5 s.
    static WINDOW: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
    static HELD_BY_RAM: AtomicBool = AtomicBool::new(false);
    static DELAY_MS: AtomicU64 = AtomicU64::new(2000);

    fn key(section: &Section, index: usize) -> (usize, usize) {
        (std::ptr::from_ref(section) as usize, index)
    }

    /// Pages `[index, index + n)` of `section` were written through its
    /// lasting view: resident there from now on.
    pub(super) fn written(section: &Section, index: usize, n: usize) {
        if on() {
            mark_written(section, index, n);
        }
    }

    /// [`written`], the switch aside: resident, discarded no more (a refill),
    /// and written since the page was last noted for a discard (what
    /// `HLE_POOL_DISCARD_FRESH` keeps; marked with or without it, for the
    /// count).
    fn mark_written(section: &Section, index: usize, n: usize) {
        for k in index..(index + n).min(section.pages) {
            let bit = 1u64 << (k % 64);
            if section.resident[k / 64].fetch_or(bit, Relaxed) & bit == 0 {
                COUNTS[RESIDENT].fetch_add(1, Relaxed);
            }
            section.fresh[k / 64].fetch_or(bit, Relaxed);
            if section.discarded[k / 64].fetch_and(!bit, Relaxed) & bit != 0 {
                let at = DISCARDED_AT.lock().unwrap_or_else(|e| e.into_inner()).remove(&key(section, k));
                if at.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) {
                    COUNTS[REWRITTEN].fetch_add(1, Relaxed);
                    WINDOW[1].fetch_add(1, Relaxed);
                }
            }
        }
    }

    /// Whether only whole-section views show `page` now, and at least one;
    /// of a section of an allocation made of several (`HLE_SECTION_MB`),
    /// only as a piece of a view of all of the allocation
    /// ([`of_whole_allocation`]).
    fn only_whole_views(physical: &Physical, page: &Slice) -> bool {
        let addresses = super::SHOWN.read().unwrap_or_else(|e| e.into_inner()).at(page);
        let size = page.section.pages * PAGE;
        !addresses.is_empty()
            && addresses.iter().all(|&(a, _)| {
                physical.views.range(..=a).next_back().is_some_and(|(&at, (len, slice))| {
                    at + len > a && *len == size && slice.index == 0 && of_whole_allocation(physical, at, &slice.section)
                })
            })
    }

    /// (`HLE_SECTION_MB`) Whether the view at `at`, of all of `section`, is
    /// a piece of a view of all of its allocation: one view of each of the
    /// allocation's sections, whole, side by side in their order (as the
    /// title's mapping of the whole allocation in one call makes it). Always
    /// so for an allocation's only section.
    fn of_whole_allocation(physical: &Physical, at: usize, section: &Section) -> bool {
        let Some(cut) = &section.cut else {
            return true;
        };
        let Some(start) = at.checked_sub(cut.first * PAGE) else {
            return false;
        };
        let Some(end) = start.checked_add(cut.pages * PAGE) else {
            return false;
        };
        let mut next = start;
        for (&base, (len, slice)) in physical.views.range(start..end) {
            let piece = &slice.section;
            let follows = base == next
                && slice.index == 0
                && *len == piece.pages * PAGE
                && piece.cut.as_ref().is_some_and(|c| c.allocation == cut.allocation && c.first * PAGE == base - start);
            if !follows {
                return false;
            }
            next = base + len;
        }
        next == end
    }

    /// A page lost a view (with the views' lock held): noted if it is
    /// resident in our lasting view and only the pool view shows it now.
    pub(super) fn unshown(physical: &Physical, page: &Slice) {
        if !on() || !to_note(physical, page) {
            return;
        }
        UNSHOWN.lock().unwrap_or_else(|e| e.into_inner()).push_back((Instant::now(), page.clone()));
        static STARTED: std::sync::Once = std::sync::Once::new();
        STARTED.call_once(|| {
            let _ = std::thread::Builder::new().name("hle-pool-discard".into()).spawn(discard_loop);
        });
    }

    /// Whether [`unshown`] notes `page`: resident in our lasting view, and
    /// shown by whole views alone now. If so it is not written since its
    /// noting from now on (`HLE_POOL_DISCARD_FRESH`): cleared before the
    /// page is queued, so the loop never meets the noting with an older bit.
    fn to_note(physical: &Physical, page: &Slice) -> bool {
        let bit = 1u64 << (page.index % 64);
        if page.index >= page.section.pages
            || page.section.resident[page.index / 64].load(Relaxed) & bit == 0
            || !only_whole_views(physical, page)
        {
            return false;
        }
        page.section.fresh[page.index / 64].fetch_and(!bit, Relaxed);
        true
    }

    /// (`HLE_SOFT_VIEWS`) Page `index` of `section` was read through its
    /// lasting view by the books ([`super::soft::read`]), their lock held:
    /// nothing here logs or takes a lock, and the switch is the one [`on`]
    /// read (off until then: such reads are not marked).
    pub(super) fn read(section: &Section, index: usize) {
        mark_read(section, index, SOFT_READS.load(Relaxed));
    }

    /// [`read`]: whether the page was discarded and not written since, which
    /// is counted, `soft` or not: the read got what the reset left, unless the
    /// title refilled the page through a view of its own. With `soft`
    /// (`HLE_POOL_DISCARD_SOFT`) the page is resident from now on, as a
    /// write makes it, so that losing its last view but the pool's notes it
    /// for a discard; but a read is no refill: the discarded bit stays,
    /// nothing counts as rewritten, and the page is not written since its
    /// noting.
    fn mark_read(section: &Section, index: usize, soft: bool) -> bool {
        if index >= section.pages {
            return false;
        }
        let (word, bit) = (index / 64, 1u64 << (index % 64));
        let discarded = section.discarded[word].load(Relaxed) & bit != 0;
        if discarded {
            COUNTS[READ_DISCARDED].fetch_add(1, Relaxed);
        }
        // Looked at first: most reads are of pages resident already, and the
        // word is shared with DirectStorage's workers.
        if soft
            && section.resident[word].load(Relaxed) & bit == 0
            && section.resident[word].fetch_or(bit, Relaxed) & bit == 0
        {
            COUNTS[RESIDENT].fetch_add(1, Relaxed);
        }
        discarded
    }

    /// Page `index` of `section` is due for its discard, resident and shown by
    /// whole views alone: whether it is reset, and if so it is claimed for that
    /// (resident no more, discarded). DirectStorage may have written it again
    /// since the unmapping that noted it: new bytes the title is yet to map,
    /// which a reset would lose. Such a page is counted; with `keep_fresh`
    /// (`HLE_POOL_DISCARD_FRESH`) it is kept, resident, until an unmapping
    /// notes it again; without, it is reset as before.
    fn claim(section: &Section, index: usize, keep_fresh: bool) -> bool {
        let (word, bit) = (index / 64, 1u64 << (index % 64));
        if section.fresh[word].load(Relaxed) & bit != 0 {
            COUNTS[WRITTEN_AGAIN].fetch_add(1, Relaxed);
            if keep_fresh {
                return false;
            }
        }
        section.fresh[word].fetch_and(!bit, Relaxed);
        section.resident[word].fetch_and(!bit, Relaxed);
        section.discarded[word].fetch_or(bit, Relaxed);
        true
    }

    fn below() -> u64 {
        static MB: OnceLock<u64> = OnceLock::new();
        let mb = *MB.get_or_init(|| {
            let mb = std::env::var("HLE_POOL_DISCARD_BELOW_MB").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(4096);
            tracing::info!(mb, "HLE_POOL_DISCARD_BELOW_MB: pool pages are discarded only while free RAM is under this (0: always)");
            mb
        });
        if mb == 0 { u64::MAX } else { mb << 20 }
    }

    fn free_ram() -> Option<u64> {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        // SAFETY: plain data the call fills in.
        let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: a sized structure.
        (unsafe { GlobalMemoryStatusEx(&mut m) } != 0).then_some(m.ullAvailPhys)
    }

    fn delay_setting() -> u64 {
        static S: OnceLock<u64> = OnceLock::new();
        *S.get_or_init(|| {
            let s = std::env::var("HLE_POOL_DISCARD_DELAY_S").ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0);
            tracing::info!(s, "HLE_POOL_DISCARD_DELAY_S: wait after a pool page's last unmapping before it is discarded (0: adaptive 2-10 s by pages rewritten within 5 s)");
            s
        })
    }

    /// The next adaptive delay from the last window's discards `d` and of
    /// them rewritten within 5 s `r`, and free RAM: more than a quarter
    /// rewritten doubles it (up to 10 s), under 5 % halves it (down to 2 s);
    /// under 1 GiB free RAM it is 2 s.
    pub(super) fn next_delay(ms: u64, d: u64, r: u64, free: Option<u64>) -> u64 {
        if free.is_some_and(|f| f < 1 << 30) {
            return 2000;
        }
        if d >= 64 && r * 4 > d {
            (ms * 2).min(10_000)
        } else if d >= 64 && r * 20 < d {
            (ms / 2).max(2000)
        } else {
            ms
        }
    }

    fn delay() -> Duration {
        match delay_setting() {
            0 => Duration::from_millis(DELAY_MS.load(Relaxed)),
            s => Duration::from_secs(s),
        }
    }

    fn discard_loop() {
        use windows_sys::Win32::System::Memory::{MEM_RESET, PAGE_READWRITE, VirtualAlloc, VirtualUnlock};
        let mut window = Instant::now();
        let mut said = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(500));
            if window.elapsed() >= Duration::from_secs(5) {
                window = Instant::now();
                let (d, r) = (WINDOW[0].swap(0, Relaxed), WINDOW[1].swap(0, Relaxed));
                DELAY_MS.store(next_delay(DELAY_MS.load(Relaxed), d, r, free_ram()), Relaxed);
                DISCARDED_AT.lock().unwrap_or_else(|e| e.into_inner()).retain(|_, at| at.elapsed() < Duration::from_secs(5));
            }
            if said.elapsed() >= Duration::from_secs(30) {
                said = Instant::now();
                tracing::info!("{}", line());
            }
            let quiet = delay();
            if free_ram().is_some_and(|free| free >= below()) {
                HELD_BY_RAM.store(true, Relaxed);
                let mut queue = UNSHOWN.lock().unwrap_or_else(|e| e.into_inner());
                let over = queue.len().saturating_sub(UNSHOWN_MOST);
                queue.drain(..over);
                continue;
            }
            HELD_BY_RAM.store(false, Relaxed);
            let due: Vec<Slice> = {
                let mut queue = UNSHOWN.lock().unwrap_or_else(|e| e.into_inner());
                let n = queue.iter().take_while(|(at, _)| at.elapsed() >= quiet).count();
                queue.drain(..n).map(|(_, s)| s).collect()
            };
            // Pieces of 1,024 pages, the lock let go between them.
            for piece in due.chunks(1024) {
                let physical = super::physical();
                // (lasting view base, first index, pages)
                let mut runs: Vec<(usize, usize, usize, Arc<Section>)> = Vec::new();
                for page in piece {
                    let section = &*page.section;
                    let Some(&base) = section.window.get() else { continue };
                    let bit = 1u64 << (page.index % 64);
                    if base == 0 || section.resident[page.index / 64].load(Relaxed) & bit == 0 || !only_whole_views(&physical, page) {
                        continue;
                    }
                    // (`HLE_POOL_DISCARD_FRESH`) Not one DirectStorage wrote
                    // again since its unmapping, with the switch. (A write that
                    // starts between here and the reset is not seen: DirectStorage
                    // writes without the views' lock.)
                    if !claim(section, page.index, KEEP_FRESH.load(Relaxed)) {
                        continue;
                    }
                    DISCARDED_AT.lock().unwrap_or_else(|e| e.into_inner()).insert(key(section, page.index), Instant::now());
                    WINDOW[0].fetch_add(1, Relaxed);
                    match runs.last_mut() {
                        Some((b, first, n, _)) if *b == base && *first + *n == page.index => *n += 1,
                        _ => runs.push((base, page.index, 1, page.section.clone())),
                    }
                }
                for (base, first, n, _section) in runs {
                    let (at, len) = ((base + first * PAGE) as *mut core::ffi::c_void, n * PAGE);
                    // SAFETY: committed pages of our lasting view whose bytes
                    // are dead (above); the lock keeps maps of them out, and
                    // `_section` keeps the view.
                    let reset = unsafe { VirtualAlloc(at, len, MEM_RESET, PAGE_READWRITE) };
                    if reset.is_null() && COUNTS[FAILED].fetch_add(1, Relaxed) == 0 {
                        tracing::warn!(error = %std::io::Error::last_os_error(), "HLE_POOL_DISCARD: MEM_RESET refused (taken out of the working set only)");
                    }
                    // SAFETY: as above; on pages not locked this only takes
                    // them out of the working set.
                    unsafe { VirtualUnlock(at, len) };
                    COUNTS[RESIDENT].fetch_sub(n as u64, Relaxed);
                    COUNTS[DISCARDED].fetch_add(n as u64, Relaxed);
                }
                drop(physical);
            }
        }
    }

    /// "pool discard: ..." with the process's working set. Of the counts since
    /// the start, "written again after their unmapping" is the pages whose
    /// discard came due with new bytes in them (kept with
    /// `HLE_POOL_DISCARD_FRESH=1`, else reset as before); "read while
    /// discarded" is the books' reads of pages reset and not written since:
    /// above 0, a read got what the reset left unless the title refilled the
    /// page through a view of its own, the sign to keep
    /// `HLE_POOL_DISCARD_SOFT` off (without it, to look at the discard
    /// itself).
    fn line() -> String {
        use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
        use windows_sys::Win32::System::Threading::GetCurrentProcess;
        let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
        // SAFETY: our own process and a sized structure.
        unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
        let mb = |pages: u64| (pages * PAGE as u64) >> 20;
        let failed = COUNTS[FAILED].load(Relaxed);
        format!(
            "pool discard: pool pages resident {} MB, discarded this run {} MB, rewritten within 5 s of a discard {} MB (delay {} ms), written again after their unmapping {} pages ({}), read while discarded {}, working set {} MB (peak {} MB) (HLE_POOL_DISCARD=1{}{}; only under {} MB free RAM, HLE_POOL_DISCARD_BELOW_MB{})",
            mb(COUNTS[RESIDENT].load(Relaxed)),
            mb(COUNTS[DISCARDED].load(Relaxed)),
            mb(COUNTS[REWRITTEN].load(Relaxed)),
            delay().as_millis(),
            COUNTS[WRITTEN_AGAIN].load(Relaxed),
            if KEEP_FRESH.load(Relaxed) { "kept: HLE_POOL_DISCARD_FRESH=1" } else { "reset as before" },
            COUNTS[READ_DISCARDED].load(Relaxed),
            c.WorkingSetSize >> 20,
            c.PeakWorkingSetSize >> 20,
            if SOFT_READS.load(Relaxed) { ", HLE_POOL_DISCARD_SOFT=1" } else { "" },
            if failed == 0 { String::new() } else { format!(", resets refused {failed}") },
            if below() == u64::MAX { "any".to_owned() } else { (below() >> 20).to_string() },
            if HELD_BY_RAM.load(Relaxed) { "; held now: RAM plentiful" } else { "" },
        )
    }

    #[cfg(test)]
    mod tests {
        use std::sync::Arc;
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

        use windows_sys::Win32::System::Memory::{MEM_RELEASE, MEM_RESERVE, PAGE_NOACCESS, VirtualAlloc, VirtualFree};

        use super::super::{
            ONE_SECTION, TEST_SECTION_PAGES, XMemAllocatePhysicalPages, XMemFreePhysicalPages, page_table, shown_mut,
        };
        use super::{
            COUNTS, PAGE, Physical, READ_DISCARDED, Section, Slice, WRITTEN_AGAIN, claim, mark_read, mark_written,
            next_delay, to_note,
        };

        #[test]
        fn the_discard_delay_adapts_to_pages_rewritten_soon() {
            let plenty = Some(8u64 << 30);
            assert_eq!(next_delay(2000, 100, 30, plenty), 4000);
            assert_eq!(next_delay(8000, 100, 30, plenty), 10_000);
            assert_eq!(next_delay(4000, 100, 2, plenty), 2000);
            assert_eq!(next_delay(4000, 100, 10, plenty), 4000);
            assert_eq!(next_delay(4000, 10, 10, plenty), 4000, "too few discards to judge");
            assert_eq!(next_delay(8000, 100, 30, Some(512 << 20)), 2000, "short of RAM");
        }

        /// A new allocation's section, and its page numbers (to give it back).
        fn section(n: usize) -> (Arc<Section>, Vec<usize>) {
            let (mut pages, mut given) = (vec![0; n], n);
            assert_eq!(XMemAllocatePhysicalPages(0, &mut given, pages.as_mut_ptr()), 1);
            let section = page_table().pages[&pages[0]].section.clone();
            (section, pages)
        }

        /// Page `index` of `section`: resident, discarded, written since its
        /// noting.
        fn bits(section: &Section, index: usize) -> (bool, bool, bool) {
            let bit = |words: &[AtomicU64]| words[index / 64].load(Relaxed) >> (index % 64) & 1 != 0;
            (bit(&section.resident), bit(&section.discarded), bit(&section.fresh))
        }

        /// (`HLE_POOL_DISCARD_FRESH`) A page DirectStorage writes again
        /// after the unmapping that noted it is counted when its discard comes
        /// due, and kept with the switch alone; one not written since is reset
        /// either way.
        #[test]
        fn pages_written_again_after_their_unmapping_are_kept_with_the_switch_alone() {
            const N: usize = 66; // two words of bits
            let (section, pages) = section(N);
            let page = |index: usize| Slice { section: section.clone(), index };
            // The pool view, whole, and room for a view of one page past it: in
            // the books alone, at addresses of the test's own.
            // SAFETY: a plain reservation; nothing is mapped in it.
            let at = unsafe { VirtualAlloc(std::ptr::null(), (N + 1) * PAGE, MEM_RESERVE, PAGE_NOACCESS) } as usize;
            assert_ne!(at, 0);
            let mut physical = Physical::default();
            physical.views.insert(at, (N * PAGE, page(0)));
            shown_mut().note(at, N * PAGE, &page(0));

            // DirectStorage fills pages 63 and 64 (across the two words), and
            // from 65 on more than the section holds.
            mark_written(&section, 63, 2);
            mark_written(&section, 65, 4);
            for k in [63, 64, 65] {
                assert_eq!(bits(&section, k), (true, false, true), "page {k} written");
            }
            assert_eq!(bits(&section, 62), (false, false, false));
            // The title unmaps them: noted, not written since.
            for k in [63, 64] {
                assert!(to_note(&physical, &page(k)), "page {k} noted");
                assert_eq!(bits(&section, k), (true, false, false));
            }
            // Page 64 is filled again before its discard comes due; 63 is not.
            mark_written(&section, 64, 1);
            let counted = COUNTS[WRITTEN_AGAIN].load(Relaxed);
            assert!(claim(&section, 63, true), "not written since: reset");
            assert_eq!(bits(&section, 63), (false, true, false));
            assert!(!claim(&section, 64, true), "written again: kept with the switch");
            assert_eq!(bits(&section, 64), (true, false, true), "as it was");
            assert!(claim(&section, 64, false), "reset as before without it");
            assert_eq!(bits(&section, 64), (false, true, false));
            assert_eq!(COUNTS[WRITTEN_AGAIN].load(Relaxed) - counted, 2, "counted either way");
            // A refill of a page discarded: resident, discarded no more.
            mark_written(&section, 63, 1);
            assert_eq!(bits(&section, 63), (true, false, true));

            // Not noted: a page never written, or one another view shows too.
            assert!(!to_note(&physical, &page(0)), "not resident");
            mark_written(&section, 0, 1);
            let other = at + N * PAGE;
            physical.views.insert(other, (PAGE, page(0)));
            shown_mut().note(other, PAGE, &page(0));
            assert!(!to_note(&physical, &page(0)), "shown by another view too");
            assert_eq!(bits(&section, 0), (true, false, true), "not noted: still written since");

            shown_mut().forget(other, PAGE, &page(0));
            shown_mut().forget(at, N * PAGE, &page(0));
            // SAFETY: the test's own reservation, nothing mapped in it.
            assert_ne!(unsafe { VirtualFree(at as *mut std::ffi::c_void, 0, MEM_RELEASE) }, 0);
            assert_eq!(XMemFreePhysicalPages(N, pages.as_ptr()), 1);
        }

        /// (`HLE_POOL_DISCARD_SOFT`) A page the books read is resident from
        /// then on with the switch alone; a read is no refill, and one of a
        /// page discarded and not written since is counted, switch or not.
        #[test]
        fn reads_by_the_books_count_as_resident_with_the_switch_alone() {
            let (section, pages) = section(2);
            let counted = COUNTS[READ_DISCARDED].load(Relaxed);
            assert!(!mark_read(&section, 0, false));
            assert_eq!(bits(&section, 0), (false, false, false), "without the switch, nothing");
            assert!(!mark_read(&section, 0, true));
            assert_eq!(bits(&section, 0), (true, false, false), "resident, not written");
            // Its discard comes due: reset (nothing wrote it since).
            assert!(claim(&section, 0, true));
            assert_eq!(bits(&section, 0), (false, true, false));
            // Shown and read again with no refill: counted, switch or not, and
            // still discarded.
            assert!(mark_read(&section, 0, false));
            assert_eq!(bits(&section, 0), (false, true, false));
            assert!(mark_read(&section, 0, true));
            assert_eq!(bits(&section, 0), (true, true, false), "resident again, still discarded");
            assert_eq!(COUNTS[READ_DISCARDED].load(Relaxed) - counted, 2);
            // A refill ends that.
            mark_written(&section, 0, 1);
            assert!(!mark_read(&section, 0, true));
            assert_eq!(bits(&section, 0), (true, false, true));
            // Past the section's end: nothing.
            assert!(!mark_read(&section, 2, true));
            assert_eq!(XMemFreePhysicalPages(2, pages.as_ptr()), 1);
        }

        /// (`HLE_SECTION_MB`) The pool view of an allocation in sections is
        /// one view of each, whole, side by side: a page that view alone shows
        /// is noted as in one section; with a piece of it gone, or shown too by
        /// a view of all of its section that is no piece of the pool view, it
        /// is not.
        #[test]
        fn a_pool_in_sections_is_its_pool_view_only_with_all_of_its_pieces() {
            let most = 1024; // 64 MB
            let n = ONE_SECTION + most + 3;
            TEST_SECTION_PAGES.with(|p| p.set(Some(most)));
            let (mut pages, mut given) = (vec![0; n], n);
            assert_eq!(XMemAllocatePhysicalPages(0, &mut given, pages.as_mut_ptr()), 1);
            TEST_SECTION_PAGES.with(|p| p.set(None));
            let firsts: Vec<Slice> = {
                let table = page_table();
                pages.iter().map(|page| table.pages[page].clone()).filter(|slice| slice.index == 0).collect()
            };
            assert_eq!(firsts.iter().map(|s| s.section.pages).collect::<Vec<_>>(), [most, most, most, most, most, 3]);
            // The pool view, in the books alone at addresses of the test's
            // own, and room for one section more past it.
            // SAFETY: a plain reservation; nothing is mapped in it.
            let at = unsafe { VirtualAlloc(std::ptr::null(), (n + most) * PAGE, MEM_RESERVE, PAGE_NOACCESS) } as usize;
            assert_ne!(at, 0);
            let mut physical = Physical::default();
            let mut pieces: Vec<(usize, usize, Slice)> = Vec::new();
            let mut place = at;
            for first in &firsts {
                let len = first.section.pages * PAGE;
                physical.views.insert(place, (len, first.clone()));
                shown_mut().note(place, len, first);
                pieces.push((place, len, first.clone()));
                place += len;
            }
            // A page of the third section, written: the pool view alone shows it.
            let page = Slice { section: firsts[2].section.clone(), index: 5 };
            mark_written(&page.section, 5, 1);
            assert!(to_note(&physical, &page), "shown by the pool view alone");
            // The pool view without its last piece is not whole: the page is
            // not dead.
            let last = pieces[5].0;
            let piece = physical.views.remove(&last).expect("the last piece");
            assert!(!to_note(&physical, &page), "a piece of the pool view gone");
            physical.views.insert(last, piece);
            assert!(to_note(&physical, &page), "whole again");
            // All of the page's section shown past the pool view too: a view
            // of its own, so the page is not dead.
            let other = at + n * PAGE;
            physical.views.insert(other, (most * PAGE, firsts[2].clone()));
            shown_mut().note(other, most * PAGE, &firsts[2]);
            assert!(!to_note(&physical, &page), "shown by a view of one section too");
            shown_mut().forget(other, most * PAGE, &firsts[2]);
            for (place, len, first) in &pieces {
                shown_mut().forget(*place, *len, first);
            }
            // SAFETY: the test's own reservation, nothing mapped in it.
            assert_ne!(unsafe { VirtualFree(at as *mut std::ffi::c_void, 0, MEM_RELEASE) }, 0);
            assert_eq!(XMemFreePhysicalPages(n, pages.as_ptr()), 1);
        }
    }
}

/// The oldest layout we know; newer titles pass other flag values (Minecraft
/// 0x20000001) and read the same leading fields.
#[repr(C)]
#[derive(Debug, Default)]
pub struct WorkingSet {
    pub title_limit: usize,
    pub title_used: usize,
    pub tools_limit: usize,
    pub tools_used: usize,
    pub stack_used: u32,
    pub physical_pages: u32,
    pub gpu_optimal_limit: usize,
    pub gpu_optimal_used: usize,
    pub tools_gpu_optimal_limit: usize,
    pub tools_gpu_optimal_used: usize,
    pub kernel_pool_used: u32,
    pub kernel_pool_limit: u32,
}

/// The title's budget and our process's commit as what it uses. No tools
/// memory: a retail console.
// shortcut: all fields are filled whatever the flags ask for, and use is
// not split by bandwidth class (GPU-optimal use reads 0); track
// allocations per class if a title budgets from that field.
pub extern "system" fn XMemGetWorkingSetStatistics(_which: u32, out: *mut WorkingSet) -> BOOL {
    if out.is_null() {
        return 0;
    }
    let mut counters = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, counters.cb) };
    let (gpu_optimal, standard) = hle_gpu::console::current().title_memory();
    let stats = WorkingSet {
        title_limit: gpu_optimal + standard - TRANSFERRED.load(Ordering::Relaxed),
        title_used: counters.PagefileUsage,
        gpu_optimal_limit: gpu_optimal,
        ..Default::default()
    };
    // What the title is told, logged at the first asking and at every
    // 1,024th: "used" is all the process has committed, the layer's own
    // memory and the card's included (27 GB in run 60's gameplay against a
    // limit of 13.5 GB). A title that budgets its streaming from these two
    // figures believes it is far over its limit.
    // shortcut: the figure is not yet the title's own memory alone (its
    // heaps and the pages it mapped); count those if this line shows the
    // title asking.
    static ASKED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let asked = ASKED.fetch_add(1, Ordering::Relaxed);
    if asked.is_multiple_of(1024) {
        tracing::info!(
            asked = asked + 1,
            which = _which,
            limit_mb = stats.title_limit >> 20,
            used_mb = stats.title_used >> 20,
            "the title asks how much memory it uses"
        );
    }
    // SAFETY: checked non-null; the title passes room for the structure.
    unsafe { out.write(stats) };
    1
}

/// Hands title memory (standard, in 2 MiB pages) to the system. The other
/// transfers involve tools memory, which a retail console has none of.
pub extern "system" fn XMemTransferMemory(kind: u32, size: usize) -> BOOL {
    const TITLE_TO_SYSTEM: u32 = 0;
    tracing::info!(kind, size, "XMemTransferMemory");
    if size == 0 {
        return 1;
    }
    let Some(size) = size.checked_next_multiple_of(2 * MIB) else {
        return 0;
    };
    let standard = hle_gpu::console::current().title_memory().1;
    let moved = kind == TITLE_TO_SYSTEM
        && TRANSFERRED
            .fetch_update(Ordering::Relaxed, Ordering::Relaxed, |t| {
                t.checked_add(size).filter(|&t| t <= standard)
            })
            .is_ok();
    moved.into()
}

/// The title's own `VirtualFree`. What the GPU side noted of the memory goes
/// first: the address may be other memory's the moment it is free.
extern "system" fn title_virtual_free(address: *mut c_void, size: usize, kind: u32) -> BOOL {
    const MEM_COALESCE_PLACEHOLDERS: u32 = 1;
    // Splitting and joining placeholders changes nothing they show.
    if kind & (MEM_PRESERVE_PLACEHOLDER | MEM_COALESCE_PLACEHOLDERS) == 0 {
        hle_gpu::title_memory_freed(address as usize, size);
    }
    // SAFETY: the title's own arguments.
    unsafe { VirtualFree(address, size, kind) }
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "xmem",
        dlls: &["xmem.dll", "kernel32.dll", "kernelbase.dll", "api-ms-win-core-memory-*"],
        exports: vec![
            crate::HleExport { name: "VirtualFree", address: title_virtual_free as *const () as usize },
            hle_export!(XMemAlloc),
            hle_export!(XMemFree),
            hle_export!(XMemAllocDefault),
            hle_export!(XMemFreeDefault),
            hle_export!(XMemIsToolsMemAvailable),
            hle_export!(XMemAllocatePhysicalPages),
            hle_export!(XMemFreePhysicalPages),
            hle_export!(XMemMapPhysicalPages),
            hle_export!(XMemMapPhysicalPagesScatter),
            hle_export!(XMemVirtualAlloc),
            hle_export!(XMemVirtualQuery),
            hle_export!(XMemGetWorkingSetStatistics),
            hle_export!(XMemTransferMemory),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn query(address: *const c_void) -> BasicInformation {
        // SAFETY: plain data; zero is a valid value.
        let mut info: BasicInformation = unsafe { std::mem::zeroed() };
        // SAFETY: a pseudo handle needs no closing.
        let process = unsafe { GetCurrentProcess() };
        assert_eq!(XMemVirtualQuery(process, address, &mut info), 1);
        info
    }

    #[test]
    fn the_low_hold_is_off_unless_asked() {
        use std::ffi::OsStr;
        assert!(!low_hold_asked(None));
        assert!(!low_hold_asked(Some(OsStr::new(""))));
        assert!(!low_hold_asked(Some(OsStr::new("0"))));
        assert!(low_hold_asked(Some(OsStr::new("1"))));
    }

    /// The stretch held for the title's 32-bit memory ends at or below
    /// 4 GiB, is only reserved, and is free again, whole, once released.
    #[test]
    fn the_low_hold_is_below_4_gib_and_released_whole() {
        use windows_sys::Win32::System::Memory::MEM_FREE;
        let at = reserve_low(LOW_HOLD).expect("192 MiB free below 4 GiB in a test process");
        assert!(at >= 0x1_0000 && at + LOW_HOLD <= FOUR_GIB, "held at {at:#x}");
        let held = query(at as *const c_void).host;
        assert_eq!(held.State, MEM_RESERVE);
        assert_eq!(held.AllocationBase as usize, at);
        assert_eq!(held.RegionSize, LOW_HOLD);
        assert!(release_reservation(at));
        let freed = query(at as *const c_void).host;
        assert_eq!(freed.State, MEM_FREE);
        assert!(freed.RegionSize >= LOW_HOLD);
    }

    /// What the title's first 32-bit request does to the hold: taken and
    /// released once; nothing to do after that.
    #[test]
    fn a_held_stretch_is_given_back_once() {
        let held = AtomicUsize::new(0);
        assert_eq!(give_back(&held), None);
        let at = reserve_low(LOW_HOLD).expect("192 MiB free below 4 GiB in a test process");
        held.store(at, Ordering::Release);
        assert_eq!(give_back(&held), Some((at, true)));
        assert_eq!(held.load(Ordering::Acquire), 0);
        assert_eq!(give_back(&held), None, "given back once");
    }

    #[test]
    fn alloc_honours_alignment_and_frees() {
        for (field, align) in [(0, 16), (4, 16), (0xc, 4096), (0x10, 64 * 1024)] {
            let attributes = field << ALIGNMENT_SHIFT | 1 << 29; // a graphics type
            let p = XMemAlloc(100, attributes);
            assert!(!p.is_null());
            assert_eq!(p as usize % align, 0, "field {field:#x}");
            // SAFETY: 100 bytes were allocated.
            unsafe { p.cast::<u8>().write_bytes(0xab, 100) };
            XMemFree(p, attributes);
        }
        let p = XMemAlloc(4096, ALLOC_32BIT);
        assert!(!p.is_null() && (p as usize) < 1 << 32);
        XMemFree(p, ALLOC_32BIT);
    }

    #[test]
    fn virtual_alloc_meets_console_constraints() {
        const GPU_READ_WRITE: u32 = 0x2000;
        let p = XMemVirtualAlloc(
            std::ptr::null_mut(),
            4 * MIB,
            PAGES_2M | MEM_RESERVE | MEM_COMMIT,
            GRAPHICS | 7 << 12, // 40-bit addresses
            PAGE_READWRITE | GPU_READ_WRITE,
        );
        assert!(!p.is_null());
        assert_eq!(p as usize % (2 * MIB), 0);
        assert!((p as usize) < 1 << 40);
        let info = query(p);
        assert_eq!(info.host.State, MEM_COMMIT);
        assert_eq!(info.host.Protect, PAGE_READWRITE);
        assert_eq!(info.flags & GRAPHICS, GRAPHICS);
        // Write-watched, for the GPU side's copies.
        let (mut found, mut count, mut granularity) = ([0usize; 4], 4, 0);
        // SAFETY: room for `count` addresses.
        let watched = unsafe {
            windows_sys::Win32::System::Memory::GetWriteWatch(
                0,
                p,
                4 * MIB,
                found.as_mut_ptr().cast(),
                &mut count,
                &mut granularity,
            )
        };
        assert_eq!(watched, 0);
        // SAFETY: our own reservation.
        assert_ne!(unsafe { VirtualFree(p, 0, MEM_RELEASE) }, 0);
        assert_eq!(query(p).flags, 0);
        // No address field: above the 32-bit range and below 2^40, where
        // the console keeps it.
        let p = XMemVirtualAlloc(
            std::ptr::null_mut(),
            16 << 30,
            MEM_RESERVE,
            GRAPHICS,
            PAGE_NOACCESS,
        );
        assert!(!p.is_null() && (p as usize) >= 1 << 32, "{p:p}");
        assert!((p as usize) + (16 << 30) <= 1 << 40, "{p:p}");
        // SAFETY: our own reservation.
        assert_ne!(unsafe { VirtualFree(p, 0, MEM_RELEASE) }, 0);
    }

    #[test]
    fn transfers_shrink_the_title_budget() {
        let mut before = WorkingSet::default();
        assert_eq!(XMemGetWorkingSetStatistics(0x2000_0001, &mut before), 1);
        assert!(before.title_used > 0);
        assert_eq!(XMemTransferMemory(0, 128 * MIB - 1), 1);
        assert_eq!(XMemTransferMemory(2, MIB), 0, "no tools memory");
        let standard = hle_gpu::console::current().title_memory().1;
        assert_eq!(XMemTransferMemory(0, standard), 0, "over budget");
        let mut after = WorkingSet::default();
        XMemGetWorkingSetStatistics(0x2000_0001, &mut after);
        assert_eq!(before.title_limit - after.title_limit, 128 * MIB);
    }

    #[test]
    fn statistics_have_the_console_layout() {
        assert_eq!(size_of::<WorkingSet>(), 0x50);
        assert_eq!(size_of::<BasicInformation>(), 0x40);
        assert_eq!(std::mem::offset_of!(WorkingSet, gpu_optimal_limit), 0x28);
    }

    #[test]
    fn commit_limit_report_includes_request_and_system_commit() {
        let error = std::io::Error::from_raw_os_error(ERROR_COMMITMENT_LIMIT as i32);
        let info = PERFORMANCE_INFORMATION {
            CommitTotal: 512,
            CommitLimit: 768,
            PageSize: 4096,
            ..Default::default()
        };
        let report = commit_limit_message(4 * MIB, "physical pages", &error, Some(&info));
        assert!(report.contains("4194304 bytes of physical pages"));
        assert!(report.contains("2 MiB of 3 MiB in use"));
        let fallback = commit_limit_message(4 * MIB, "virtual memory", &error, None);
        assert!(fallback.contains("4194304 bytes of virtual memory"));
        for report in [&report, &fallback] {
            assert!(report.contains("os error 1455"));
            assert!(report.contains("Windows paging file size"));
        }
        assert!(!fallback.contains("System commit:"));
    }

    #[test]
    fn the_32_bit_heap_gets_its_slices_in_address_order() {
        // As the title's heap: a 32-bit reservation of 64 KiB pages, all of
        // its pages from one call, mapped piece by piece in another order.
        // The title's own kind: reserve and 0x40000, no 64 KiB page bits.
        let base = XMemVirtualAlloc(std::ptr::null_mut(), 4 * PAGE, MEM_RESERVE | MEM_RESERVE_PLACEHOLDER, GRAPHICS | ADDRESS_32BIT, PAGE_NOACCESS);
        assert!(!base.is_null() && (base as usize) < 1 << 32);
        assert!(LOW_RESERVATIONS.lock().unwrap().iter().any(|r| r.0 == base as usize), "the reservation is known");
        let pages = allocate(4);
        let index = |number: usize| page_table().pages.get(&number).map(|s| s.index);
        let at = |page: usize| base.wrapping_byte_add(page * PAGE);
        // The last two pages' place first, from the array's start.
        arrange(at(2) as usize, &pages[..2]);
        assert_eq!(XMemMapPhysicalPages(at(2), 2, pages.as_ptr()), at(2));
        arrange(base as usize, &pages[2..]);
        assert_eq!(XMemMapPhysicalPages(base, 2, pages[2..].as_ptr()), base);
        assert_eq!([index(pages[0]), index(pages[1]), index(pages[2]), index(pages[3])], [Some(2), Some(3), Some(0), Some(1)]);
        // Mapped already: nothing moves any more.
        arrange(base as usize, &pages[..2]);
        assert_eq!(index(pages[0]), Some(2));
        // SAFETY: mapped read-write.
        unsafe { at(3).cast::<u32>().write(7) };
        assert_eq!(XMemMapPhysicalPages(base, 4, std::ptr::null()), base);
        assert_eq!(XMemFreePhysicalPages(4, pages.as_ptr()), 1);
    }

    #[test]
    fn physical_pages_map_alias_and_unmap() {
        let mut pages = [0usize; 3];
        let mut n = 3;
        assert_eq!(XMemAllocatePhysicalPages(0, &mut n, pages.as_mut_ptr()), 1);
        assert_eq!(n, 3);
        // Packed into 21 bits as `number >> 4`, as the title keeps them.
        for p in pages {
            assert_eq!((p >> 4 & 0x1f_ffff) << 4, p);
        }
        // Reservations of 64 KiB pages, as titles make them for mapping.
        let reserve = || {
            XMemVirtualAlloc(
                std::ptr::null_mut(),
                3 * PAGE,
                MEM_RESERVE | PAGES_64K,
                0,
                PAGE_READWRITE,
            )
        };
        let (a, b) = (reserve(), reserve());
        assert!(!a.is_null() && !b.is_null());
        let at = |p: *mut c_void, page: usize| p.wrapping_byte_add(page * PAGE);
        assert_eq!(XMemMapPhysicalPages(a, 3, pages.as_ptr()), a);

        // The same page at a second address shows the same bytes.
        assert_eq!(
            XMemMapPhysicalPages(at(b, 1), 1, pages[2..].as_ptr()),
            at(b, 1)
        );
        // SAFETY: both pages are mapped read-write.
        unsafe {
            at(a, 2).cast::<u8>().write(7);
            assert_eq!(at(b, 1).cast::<u8>().read(), 7);
            a.cast::<u8>().write(1);
        }
        // Writes into pages (DirectStorage's) show through their views.
        assert!(write_physical(&pages[2..], 1, &[9]));
        // SAFETY: mapped read-write.
        assert_eq!(unsafe { at(b, 1).cast::<u8>().add(1).read() }, 9);

        // Unmapping the middle page keeps its neighbours.
        assert_eq!(
            XMemMapPhysicalPages(at(a, 1), 1, std::ptr::null()),
            at(a, 1)
        );
        assert_eq!(query(at(a, 1)).host.State, MEM_RESERVE);
        assert_eq!(query(a).host.State, MEM_COMMIT);
        assert_eq!(query(at(a, 2)).host.State, MEM_COMMIT);
        // SAFETY: still mapped.
        assert_eq!(unsafe { at(a, 2).cast::<u8>().read() }, 7);

        // A scattered page lands in the hole.
        let addresses = [at(a, 1)];
        assert_eq!(
            XMemMapPhysicalPagesScatter(addresses.as_ptr(), 1, pages.as_ptr()),
            1
        );
        // SAFETY: page 0 is now mapped at both `a` and `a + PAGE`.
        assert_eq!(unsafe { at(a, 1).cast::<u8>().read() }, 1);
        // Page number 0 unmaps.
        assert_eq!(
            XMemMapPhysicalPagesScatter(addresses.as_ptr(), 1, [0usize].as_ptr()),
            1
        );
        assert_eq!(query(at(a, 1)).host.State, MEM_RESERVE);
        // The GPU's page-mapping copy: what `a + 2 pages` shows, at `b`.
        assert!(map_alias(b as u64, at(a, 2) as u64, PAGE as u64));
        // SAFETY: mapped read-write.
        assert_eq!(unsafe { b.cast::<u8>().read() }, 7);
        assert!(map_alias(b as u64, 0, PAGE as u64));
        assert_eq!(query(b).host.State, MEM_RESERVE);
        assert!(!map_alias(b as u64, at(a, 1) as u64, PAGE as u64));
        assert_eq!(XMemFreePhysicalPages(3, pages.as_ptr()), 1);
        assert_eq!(XMemIsToolsMemAvailable(), 0);
    }

    /// The host's state of the page at `address`.
    fn host_state(address: *const c_void) -> u32 {
        // SAFETY: plain data; zero is a valid value.
        let mut info: MEMORY_BASIC_INFORMATION = unsafe { std::mem::zeroed() };
        // SAFETY: a valid out pointer of the right size.
        assert_ne!(unsafe { windows_sys::Win32::System::Memory::VirtualQuery(address, &mut info, size_of_val(&info)) }, 0);
        info.State
    }

    /// (`HLE_SOFT_VIEWS=copies`) A page-mapping copy's view kept in the
    /// books alone: the host has a placeholder there and maps nothing; the
    /// books read its page's bytes; a touch makes it real (the access made
    /// again), and so does a question of the title's; let go untouched it
    /// leaves a placeholder of its own that a view of the title's takes.
    #[test]
    fn views_of_the_copies_are_kept_in_the_books_alone() {
        soft::test_mode(soft::COPIES);
        let mut pages = [0usize; 2];
        let mut n = 2;
        assert_eq!(XMemAllocatePhysicalPages(0, &mut n, pages.as_mut_ptr()), 1);
        let reserve = |pages: usize| XMemVirtualAlloc(std::ptr::null_mut(), pages * PAGE, MEM_RESERVE | PAGES_64K, 0, PAGE_READWRITE);
        let (pool, gpu) = (reserve(2), reserve(3));
        assert!(!pool.is_null() && !gpu.is_null());
        let at = |p: *mut c_void, page: usize| p.wrapping_byte_add(page * PAGE);
        assert_eq!(XMemMapPhysicalPages(pool, 2, pages.as_ptr()), pool);
        // SAFETY: mapped read-write.
        unsafe {
            pool.cast::<u8>().add(5).write(0x55);
            at(pool, 1).cast::<u8>().add(7).write(0x77);
        }
        // Two pages at the GPU view, the middle one of three.
        assert!(map_aliases(&[(at(gpu, 1) as u64, pool as u64, PAGE as u64), (at(gpu, 2) as u64, at(pool, 1) as u64, PAGE as u64)]));
        for k in [1, 2] {
            assert!(soft::soft_now(at(gpu, k) as usize), "page {k} in the books");
            assert_eq!(host_state(at(gpu, k)), MEM_RESERVE, "page {k}: nothing mapped");
        }
        // The books read what the pages hold, from inside one view to the next.
        let mut out = vec![0u8; PAGE];
        let from = at(gpu, 1) as usize + PAGE / 2;
        assert_eq!(soft::read(from, out.as_mut_ptr(), PAGE), (true, PAGE / 2));
        assert_eq!(soft::read(from + PAGE / 2, out[PAGE / 2..].as_mut_ptr(), PAGE / 2), (true, PAGE / 2));
        assert_eq!(out[PAGE / 2 + 7], 0x77);
        // Before the views: no view there, up to the first.
        assert_eq!(soft::read(gpu as usize, out.as_mut_ptr(), 2 * PAGE), (false, PAGE));
        // The page shown as the title would see it, in our records.
        assert!(pages_shown(&pages[..1], 0, PAGE).contains(&(at(gpu, 1) as usize, PAGE)));
        // A touch: made real (the GPU side's handler) and read again.
        // SAFETY: the view in the books is made real by the read's fault.
        assert_eq!(unsafe { at(gpu, 1).cast::<u8>().add(5).read_volatile() }, 0x55);
        assert!(soft::made_now(at(gpu, 1) as usize) && !soft::soft_now(at(gpu, 1) as usize));
        assert_eq!(host_state(at(gpu, 1)), MEM_COMMIT);
        // Read-write: nothing guards it.
        // SAFETY: mapped read-write now.
        unsafe { at(gpu, 1).cast::<u8>().add(6).write_volatile(0x66) };
        // SAFETY: the same page in the pool view.
        assert_eq!(unsafe { pool.cast::<u8>().add(6).read() }, 0x66);
        // A question of the title's makes the other real first.
        let mut info = query(gpu);
        // SAFETY: a pseudo handle of our own process.
        assert_ne!(XMemVirtualQuery(unsafe { GetCurrentProcess() }, at(gpu, 2), &mut info), 0);
        assert!(soft::made_now(at(gpu, 2) as usize));
        assert_eq!(host_state(at(gpu, 2)), MEM_COMMIT);
        // Let go (made real: unmapped as any view).
        assert!(map_aliases(&[(at(gpu, 1) as u64, 0, 2 * PAGE as u64)]));
        for k in [1, 2] {
            assert!(!soft::made_now(at(gpu, k) as usize) && !soft::soft_now(at(gpu, k) as usize));
            assert_eq!(host_state(at(gpu, k)), MEM_RESERVE);
        }
        // Kept again, and let go untouched: no call, and the placeholder
        // left is the page's own, which a view of the title's takes.
        assert!(map_alias(gpu as u64, at(pool, 1) as u64, PAGE as u64));
        assert!(soft::soft_now(gpu as usize));
        assert!(map_alias(gpu as u64, 0, PAGE as u64));
        assert!(!soft::soft_now(gpu as usize));
        assert_eq!(XMemMapPhysicalPages(gpu, 1, pages[1..].as_ptr()), gpu);
        // SAFETY: mapped read-write.
        assert_eq!(unsafe { gpu.cast::<u8>().add(7).read() }, 0x77);
        // A view of the title's over one in the books takes its place.
        assert!(map_alias(at(gpu, 1) as u64, pool as u64, PAGE as u64));
        assert!(soft::soft_now(at(gpu, 1) as usize));
        assert_eq!(XMemMapPhysicalPages(at(gpu, 1), 1, pages[..1].as_ptr()), at(gpu, 1));
        assert!(!soft::soft_now(at(gpu, 1) as usize));
        // SAFETY: mapped read-write.
        assert_eq!(unsafe { at(gpu, 1).cast::<u8>().add(5).read() }, 0x55);
        assert_eq!(XMemMapPhysicalPages(gpu, 2, std::ptr::null()), gpu);
        assert_eq!(XMemMapPhysicalPages(pool, 2, std::ptr::null()), pool);
        assert_eq!(XMemFreePhysicalPages(2, pages.as_ptr()), 1);
        soft::test_mode(soft::OFF);
    }

    /// (`HLE_SOFT_VIEWS=verify`) The copies' views mapped as before,
    /// recorded as views that would be kept: the books read the same bytes.
    #[test]
    fn verify_maps_as_before_and_the_books_read_the_same() {
        soft::test_mode(soft::VERIFY);
        let mut pages = [0usize; 1];
        let mut n = 1;
        assert_eq!(XMemAllocatePhysicalPages(0, &mut n, pages.as_mut_ptr()), 1);
        let reserve = || XMemVirtualAlloc(std::ptr::null_mut(), PAGE, MEM_RESERVE | PAGES_64K, 0, PAGE_READWRITE);
        let (pool, gpu) = (reserve(), reserve());
        assert_eq!(XMemMapPhysicalPages(pool, 1, pages.as_ptr()), pool);
        // SAFETY: mapped read-write.
        unsafe { pool.cast::<u8>().add(9).write(0x99) };
        assert!(map_alias(gpu as u64, pool as u64, PAGE as u64));
        assert_eq!(query(gpu).host.State, MEM_COMMIT, "mapped as before");
        assert!(!soft::soft_now(gpu as usize));
        assert_eq!(soft::verify(gpu as usize, PAGE), (1, 0), "the view and the books read the same page");
        assert!(map_alias(gpu as u64, 0, PAGE as u64));
        assert_eq!(soft::verify(gpu as usize, PAGE), (0, 0), "forgotten with the view");
        assert_eq!(XMemMapPhysicalPages(pool, 1, std::ptr::null()), pool);
        assert_eq!(XMemFreePhysicalPages(1, pages.as_ptr()), 1);
        soft::test_mode(soft::OFF);
    }

    /// A thread that reads a mapped page in place, as the GPU side reads a
    /// texture, never meets the moment in which the runtime has taken the
    /// page's view away to map it again: mapping the same pages at the same
    /// address unmaps the view and maps a new one, and without the lock the
    /// reader faults on a page "reserved, never committed" (the crashes of
    /// runs 71 and 74).
    #[test]
    fn a_read_in_place_never_meets_the_gap_of_a_remapping() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let mut pages = [0usize; 3];
        let mut n = 3;
        assert_eq!(XMemAllocatePhysicalPages(0, &mut n, pages.as_mut_ptr()), 1);
        let a = XMemVirtualAlloc(
            std::ptr::null_mut(),
            3 * PAGE,
            MEM_RESERVE | PAGES_64K,
            0,
            PAGE_READWRITE,
        );
        assert!(!a.is_null());
        assert_eq!(XMemMapPhysicalPages(a, 3, pages.as_ptr()), a);
        // SAFETY: mapped read-write.
        unsafe { a.cast::<u8>().write(1) };
        let first = a as usize;
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let reader = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let mut reads = 0u64;
                // (Once at least: the mapping thread may be done before this
                // one's first turn.)
                while reads == 0 || !stop.load(Ordering::Relaxed) {
                    let _reading = hle_gpu::title_memory_reading();
                    // SAFETY: the page is mapped whenever no change of
                    // mapping is under way, and none is while `_reading`
                    // is held.
                    assert_eq!(unsafe { (first as *const u8).read_volatile() }, 1);
                    reads += 1;
                }
                reads
            })
        };
        for _ in 0..2000 {
            // The same pages at the same address: the view goes and comes
            // back, with the same bytes.
            assert_eq!(XMemMapPhysicalPages(a, 3, pages.as_ptr()), a);
        }
        stop.store(true, Ordering::Relaxed);
        assert!(reader.join().expect("the reader never faulted") > 0);
        assert_eq!(XMemMapPhysicalPages(a, 3, std::ptr::null()), a);
        assert_eq!(XMemFreePhysicalPages(3, pages.as_ptr()), 1);
    }

    /// A title thread that reads and writes a page of a view while other
    /// pages of the view are unmapped and mapped again, as the console lets
    /// it: the page was never given up.
    #[test]
    fn a_title_thread_goes_on_using_the_rest_of_a_view() {
        use std::sync::atomic::{AtomicBool, Ordering};
        let pages = allocate(4);
        for _ in 0..200 {
            // A new reservation each time: the pieces of a view cut up stay
            // cut up.
            let a = XMemVirtualAlloc(
                std::ptr::null_mut(),
                4 * PAGE,
                MEM_RESERVE | PAGES_64K,
                0,
                PAGE_READWRITE,
            );
            assert!(!a.is_null());
            assert_eq!(XMemMapPhysicalPages(a, 4, pages.as_ptr()), a);
            let (first, stop) = (a as usize, AtomicBool::new(false));
            // SAFETY: mapped read-write.
            unsafe { (first as *mut u64).write_volatile(0) };
            std::thread::scope(|s| {
                let title = s.spawn(|| {
                    let mut n = 0u64;
                    // SAFETY (the block): the first page is the title's all
                    // the time; a fault would end the process.
                    unsafe {
                        while !stop.load(Ordering::Relaxed) {
                            assert_eq!((first as *const u64).read_volatile(), n);
                            n += 1;
                            (first as *mut u64).write_volatile(n);
                        }
                    }
                    n
                });
                // SAFETY: as above.
                while !title.is_finished() && unsafe { (first as *const u64).read_volatile() } < 100 {}
                for page in [3, 2, 1] {
                    let at = a.wrapping_byte_add(page * PAGE);
                    assert_eq!(XMemMapPhysicalPages(at, 1, std::ptr::null()), at);
                    assert_eq!(XMemMapPhysicalPages(at, 1, pages[page..].as_ptr()), at);
                }
                stop.store(true, Ordering::Relaxed);
                assert!(title.join().expect("the title's thread never faulted") > 0);
            });
            assert_eq!(XMemMapPhysicalPages(a, 4, std::ptr::null()), a);
        }
        assert_eq!(XMemFreePhysicalPages(4, pages.as_ptr()), 1);
    }

    /// Many pages in one call: mapped, moved over each other's addresses,
    /// given twice in one list, copied by the GPU's mappings and unmapped.
    #[test]
    fn a_scatter_of_many_pages_is_what_one_after_the_other_is() {
        const N: usize = 200;
        let pages = allocate(N);
        let a = XMemVirtualAlloc(std::ptr::null_mut(), 2 * N * PAGE, MEM_RESERVE | PAGES_64K, 0, PAGE_READWRITE) as usize;
        let at = |k: usize| (a + k * PAGE) as *mut c_void;
        let first = |k: usize| at(k).cast::<u64>();
        for round in 0..4_usize {
            // Every address shows another page each round.
            let to: Vec<*mut c_void> = (0..N).map(|i| at((i + 7 * round) % N)).collect();
            assert_eq!(XMemMapPhysicalPagesScatter(to.as_ptr(), N, pages.as_ptr()), 1);
            for i in 0..N {
                // SAFETY: mapped read-write.
                unsafe {
                    if round > 0 {
                        assert_eq!(first((i + 7 * round) % N).read(), (1000 * (round - 1) + i) as u64);
                    }
                    first((i + 7 * round) % N).write((1000 * round + i) as u64);
                }
            }
        }
        // The GPU's copies of the mappings, in ranges and one by one; a page
        // mapped from one the same call has mapped shows the same.
        let half = (N / 2 * PAGE) as u64;
        let (from, to) = (a as u64, at(N) as u64);
        assert!(map_aliases(&[(to, from, half), (to + half, to, half)]));
        for k in 0..N / 2 {
            // SAFETY: mapped read-write.
            unsafe {
                assert_eq!(first(N + k).read(), first(k).read());
                assert_eq!(first(N + N / 2 + k).read(), first(k).read());
                first(N + k).write(5);
                assert_eq!(first(k).read(), 5);
            }
        }
        // An address twice: the last one counts; page 0 unmaps.
        let to = [at(0), at(1), at(0), at(2), at(3), at(0)];
        let what = [pages[5], pages[6], 0, 0, pages[7], pages[8]];
        assert_eq!(XMemMapPhysicalPagesScatter(to.as_ptr(), 6, what.as_ptr()), 1);
        assert_eq!(query(at(2)).host.State, MEM_RESERVE);
        // SAFETY: mapped read-write; the same page at both.
        unsafe {
            first(0).write(77);
            assert_eq!(XMemMapPhysicalPagesScatter([at(2), at(4), at(6)].as_ptr(), 3, [pages[8]; 3].as_ptr()), 1);
            assert_eq!((first(2).read(), first(4).read(), first(6).read()), (77, 77, 77));
        }
        // A page the title does not own.
        assert_eq!(XMemMapPhysicalPagesScatter([at(0), at(1)].as_ptr(), 2, [pages[0], 1].as_ptr()), 0);
        // All gone, also parts of a larger view.
        assert_eq!(XMemMapPhysicalPages(at(0), 4, std::ptr::null()), at(0));
        // SAFETY: placeholders of ours, nothing mapped in them.
        unsafe { VirtualFree(at(0), 4 * PAGE, MEM_RELEASE | 1 /* MEM_COALESCE_PLACEHOLDERS */) };
        assert_eq!(XMemMapPhysicalPages(at(0), 4, pages.as_ptr()), at(0));
        assert!(map_aliases(&[(a as u64, 0, (2 * N * PAGE) as u64)]));
        assert!((0..2 * N).all(|k| query(at(k)).host.State == MEM_RESERVE));
        assert!(physical().views.range(a..a + 2 * N * PAGE).next().is_none());
        assert_eq!(XMemFreePhysicalPages(N, pages.as_ptr()), 1);
    }

    /// Pages keep what they hold however often they are mapped, moved and
    /// unmapped without a commit or a split of their own.
    #[test]
    fn pages_mapped_again_hold_what_they_held() {
        let pages = allocate(3);
        let a = XMemVirtualAlloc(std::ptr::null_mut(), 8 * PAGE, MEM_RESERVE | PAGES_64K, 0, PAGE_READWRITE);
        assert!(!a.is_null());
        let at = |k: usize| a.wrapping_byte_add(k * PAGE);
        for round in 0..6_usize {
            for (k, page) in pages.iter().enumerate() {
                let to = at((round + 2 * k) % 8);
                assert_eq!(XMemMapPhysicalPages(to, 1, page), to);
                let first = to.cast::<u64>();
                // SAFETY: mapped read-write; the far end of the page too.
                unsafe {
                    if round > 0 {
                        assert_eq!(first.read(), (round * 16 + k - 16) as u64);
                        assert_eq!(first.add(PAGE / 8 - 1).read(), k as u64);
                    }
                    first.write((round * 16 + k) as u64);
                    first.add(PAGE / 8 - 1).write(k as u64);
                }
            }
            for k in 0..pages.len() {
                let to = at((round + 2 * k) % 8);
                assert_eq!(XMemMapPhysicalPages(to, 1, std::ptr::null()), to);
                assert_eq!(query(to).host.State, MEM_RESERVE);
            }
            // The title joins what it unmapped: the next view splits it anew.
            if round == 3 {
                // SAFETY: placeholders of ours, nothing mapped in them.
                unsafe {
                    VirtualFree(a, 8 * PAGE, MEM_RELEASE | 1 /* MEM_COALESCE_PLACEHOLDERS */)
                };
            }
        }
        assert_eq!(XMemFreePhysicalPages(3, pages.as_ptr()), 1);
    }

    #[test]
    fn mapping_no_pages_changes_nothing() {
        let pages = allocate(2);
        let a = XMemVirtualAlloc(
            std::ptr::null_mut(),
            2 * PAGE,
            MEM_RESERVE | PAGES_64K,
            0,
            PAGE_READWRITE,
        );
        assert!(!a.is_null());
        assert_eq!(XMemMapPhysicalPages(a, 2, pages.as_ptr()), a);
        // SAFETY: both pages are mapped read-write.
        unsafe { a.cast::<u8>().write(5) };
        let second = a.wrapping_byte_add(PAGE);

        // A count of 0 at the start of a view, inside it and past it: with
        // pages, without (an unmap), and as the GPU's page-mapping copy.
        for at in [a, second, a.wrapping_byte_add(2 * PAGE)] {
            assert_eq!(XMemMapPhysicalPages(at, 0, pages.as_ptr()), at);
            assert_eq!(XMemMapPhysicalPages(at, 0, std::ptr::null()), at);
            assert!(map_alias(at as u64, a as u64, 0));
            assert!(map_alias(at as u64, 0, 0));
        }

        // The view is still the one view it was.
        let view = physical().views.get(&(a as usize)).map(|v| v.0);
        assert_eq!(view, Some(2 * PAGE));
        assert_eq!(query(a).host.State, MEM_COMMIT);
        assert_eq!(query(second).host.State, MEM_COMMIT);
        // SAFETY: still mapped.
        assert_eq!(unsafe { a.cast::<u8>().read() }, 5);

        // A count of 1 still unmaps that page alone.
        assert_eq!(XMemMapPhysicalPages(second, 1, std::ptr::null()), second);
        assert_eq!(query(second).host.State, MEM_RESERVE);
        assert_eq!(query(a).host.State, MEM_COMMIT);
        assert_eq!(XMemMapPhysicalPages(a, 1, std::ptr::null()), a);
        assert_eq!(XMemFreePhysicalPages(2, pages.as_ptr()), 1);
    }

    /// What a title that maps and unmaps pages all the time costs the
    /// workers that write others: 24 threads look pages up, fill one and
    /// tell of it, as a request does, while one maps.
    /// `cargo test --release -p hle-system --lib map_bench -- --ignored --nocapture`
    #[test]
    #[ignore = "a benchmark"]
    fn map_bench() {
        use std::sync::atomic::AtomicU64;
        use std::time::{Duration, Instant};
        let pages = allocate(1024);
        let a = XMemVirtualAlloc(std::ptr::null_mut(), 1024 * PAGE, MEM_RESERVE | PAGES_64K, 0, PAGE_READWRITE) as usize;
        for mapping in [false, true] {
            let (done, waited, worst, maps) =
                (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
            let until = Instant::now() + Duration::from_secs(3);
            std::thread::scope(|s| {
                if mapping {
                    s.spawn(|| {
                        let at: Vec<*mut c_void> = (0..256).map(|i| (a + i * PAGE) as *mut c_void).collect();
                        while Instant::now() < until {
                            assert_eq!(XMemMapPhysicalPagesScatter(at.as_ptr(), 256, pages.as_ptr()), 1);
                            assert_eq!(XMemMapPhysicalPagesScatter(at.as_ptr(), 256, std::ptr::null()), 1);
                            maps.fetch_add(512, Ordering::Relaxed);
                        }
                    });
                }
                for t in 0..24 {
                    let (pages, done, waited, worst) = (&pages, &done, &waited, &worst);
                    s.spawn(move || {
                        let mut i = 256 + t * 16;
                        while Instant::now() < until {
                            let page = &pages[i..=i];
                            i = if i == 256 + t * 16 + 15 { 256 + t * 16 } else { i + 1 };
                            let began = Instant::now();
                            assert!(pages_known(page, 0, PAGE));
                            let mut window = page_window(page, 0, PAGE).unwrap();
                            let looked = began.elapsed();
                            window.bytes().fill(t as u8);
                            let began = Instant::now();
                            pages_written(page, 0, PAGE);
                            let took = (looked + began.elapsed()).as_nanos() as u64;
                            waited.fetch_add(took, Ordering::Relaxed);
                            worst.fetch_max(took, Ordering::Relaxed);
                            done.fetch_add(1, Ordering::Relaxed);
                        }
                    });
                }
            });
            let n = done.load(Ordering::Relaxed).max(1);
            println!(
                "mapping {mapping}: {:.0} requests/s, {:.1} us of each on lookups and notices (worst {:.1} ms); {:.0} maps/s",
                n as f64 / 3.0,
                waited.load(Ordering::Relaxed) as f64 / n as f64 / 1e3,
                worst.load(Ordering::Relaxed) as f64 / 1e6,
                maps.load(Ordering::Relaxed) as f64 / 3.0
            );
        }
        assert_eq!(XMemFreePhysicalPages(1024, pages.as_ptr()), 1);
    }

    /// `n` pages of one new allocation.
    fn allocate(n: usize) -> Vec<usize> {
        let (mut pages, mut given) = (vec![0; n], n);
        assert_eq!(
            XMemAllocatePhysicalPages(0, &mut given, pages.as_mut_ptr()),
            1
        );
        assert_eq!(given, n);
        pages
    }

    /// The bytes of one page, through a view of our own.
    fn page_bytes(page: usize) -> Vec<u8> {
        let slice = page_table().pages.get(&page).cloned().expect("known page");
        View::map(&slice, 1).expect("mapped").bytes().to_vec()
    }

    #[test]
    fn runs_group_consecutive_pages_of_one_allocation() {
        let (a, b) = (allocate(3), allocate(1));
        let lengths = |pages: &[usize], offset, len| {
            runs(pages, offset, len).map(|r| r.iter().map(|&(_, n)| n).collect::<Vec<_>>())
        };
        assert_eq!(lengths(&a, 0, 3 * PAGE), Some(vec![3]));
        // Only the pages the bytes reach.
        assert_eq!(lengths(&a, PAGE + 5, 10), Some(vec![1]));
        assert_eq!(lengths(&a, PAGE - 1, 2), Some(vec![2]));
        assert_eq!(lengths(&a, 0, 0), Some(vec![]));
        // Out of order, or across allocations: one run each.
        assert_eq!(
            lengths(&[a[0], a[2], a[1]], 0, 3 * PAGE),
            Some(vec![1, 1, 1])
        );
        assert_eq!(lengths(&[a[1], a[2], b[0]], 0, 3 * PAGE), Some(vec![2, 1]));
        // A slice that follows on in another section starts a run.
        assert_eq!(lengths(&[b[0], a[1]], 0, 2 * PAGE), Some(vec![1, 1]));
        // Too few pages for the bytes, or an unknown one.
        assert_eq!(lengths(&a, 0, 3 * PAGE + 1), None);
        assert_eq!(lengths(&[a[0], 0x10], 0, 2 * PAGE), None);
        assert_eq!(lengths(&a, usize::MAX, 2), None);
        assert_eq!(XMemFreePhysicalPages(3, a.as_ptr()), 1);
        assert_eq!(XMemFreePhysicalPages(1, b.as_ptr()), 1);
    }

    #[test]
    fn writes_cross_runs_and_allocations() {
        let (a, b) = (allocate(2), allocate(1));
        let pages = [a[0], a[1], b[0]];
        let data: Vec<u8> = (0..2 * PAGE + 64).map(|i| (i * 7 % 251) as u8).collect();
        let offset = PAGE - 32;
        // Past the third page: the second run is too short.
        assert!(!write_physical(&pages, offset, &data));
        assert!(write_physical(&pages, offset, &data[..2 * PAGE]));
        let seen: Vec<u8> = pages.iter().flat_map(|&p| page_bytes(p)).collect();
        assert!(seen[..offset].iter().all(|&b| b == 0), "before the offset");
        assert_eq!(seen[offset..offset + 2 * PAGE], data[..2 * PAGE]);
        assert!(seen[offset + 2 * PAGE..].iter().all(|&b| b == 0), "after");
        assert!(
            !write_physical(&[a[0], 0x10], 0, &data[..PAGE + 1]),
            "unknown page"
        );
        assert_eq!(XMemFreePhysicalPages(2, a.as_ptr()), 1);
        assert_eq!(XMemFreePhysicalPages(1, b.as_ptr()), 1);
    }

    /// Pages say where the title has them mapped, byte for byte (its runs are
    /// whole pages).
    #[test]
    fn pages_say_where_they_are_mapped() {
        let pages = allocate(3);
        let reserve = |n: usize| {
            let at = XMemVirtualAlloc(std::ptr::null_mut(), n * PAGE, MEM_RESERVE | PAGES_64K, 0, PAGE_READWRITE);
            assert!(!at.is_null());
            at
        };
        // `b` keeps a page unmapped at either end, so that no run at `b`
        // ever touches one at `a`, wherever the host puts the two.
        let (a, b) = (reserve(3), reserve(4));
        assert!(shown_at(&pages, 0, 3 * PAGE).is_empty(), "mapped nowhere");
        // All three at `a`; the last two at `b`, from its second page on.
        assert_eq!(XMemMapPhysicalPages(a, 3, pages.as_ptr()), a);
        let second = b.wrapping_byte_add(PAGE);
        assert_eq!(XMemMapPhysicalPages(second, 2, pages[1..].as_ptr()), second);
        let (a, second) = (a as usize, second as usize);
        let sorted = |mut runs: Vec<(usize, usize)>| {
            runs.sort_unstable();
            runs
        };
        assert_eq!(shown_at(&pages, 0, PAGE), vec![(a, PAGE)]);
        // A request for part of a page names those bytes alone.
        assert_eq!(shown_at(&pages, 0x4000, 0x3000), vec![(a + 0x4000, 0x3000)]);
        // Across two pages, shown at two addresses each: one run at each.
        assert_eq!(
            shown_at(&pages, PAGE + 1, PAGE),
            sorted(vec![(a + PAGE + 1, PAGE), (second + 1, PAGE)])
        );
        // A page unmapped in the middle of a view: the rest still shows.
        let middle = (a + PAGE) as *mut c_void;
        assert_eq!(XMemMapPhysicalPages(middle, 1, std::ptr::null()), middle);
        assert_eq!(
            shown_at(&pages, 0, 3 * PAGE),
            sorted(vec![(a, PAGE), (a + 2 * PAGE, PAGE), (second, 2 * PAGE)])
        );
        // Too few pages for the bytes: nothing (the write fails too).
        assert!(shown_at(&pages, 0, 3 * PAGE + 1).is_empty());
        for (at, n) in [(a, 3), (second, 2)] {
            let at = at as *mut c_void;
            assert_eq!(XMemMapPhysicalPages(at, n, std::ptr::null()), at);
        }
        assert!(shown_at(&pages, 0, 3 * PAGE).is_empty());
        assert_eq!(XMemFreePhysicalPages(3, pages.as_ptr()), 1);
    }

    #[test]
    fn mapping_is_busy_from_a_quarter_of_the_time_to_a_twentieth() {
        let ms = std::time::Duration::from_millis;
        assert!(!busy_after(false, ms(60), ms(250)) && busy_after(false, ms(70), ms(250)));
        assert!(busy_after(true, ms(15), ms(250)) && !busy_after(true, ms(12), ms(250)));
        // A window without a call, then one short one.
        assert!(!busy_after(true, ms(5), ms(4000)));
    }

    #[test]
    fn page_windows_cover_one_run_in_place() {
        let (a, b) = (allocate(3), allocate(1));
        let mut window = page_window(&a, PAGE + 3, PAGE).expect("one run");
        assert_eq!(window.bytes().len(), PAGE);
        window.bytes().fill(0x5a);
        drop(window);
        let (second, third) = (page_bytes(a[1]), page_bytes(a[2]));
        assert!(second[..3].iter().all(|&b| b == 0));
        assert!(second[3..].iter().all(|&b| b == 0x5a));
        assert!(third[..3].iter().all(|&b| b == 0x5a));
        assert!(third[3..].iter().all(|&b| b == 0));
        // Several runs, or an unknown page: no window.
        assert!(page_window(&[a[0], b[0]], 0, PAGE + 1).is_none());
        assert!(page_window(&[a[1], a[0]], 0, PAGE + 1).is_none());
        assert!(page_window(&[0x10], 0, 1).is_none());
        // One page of several is still one run.
        assert!(page_window(&[a[0], b[0]], 0, PAGE).is_some());
        assert_eq!(XMemFreePhysicalPages(3, a.as_ptr()), 1);
        assert_eq!(XMemFreePhysicalPages(1, b.as_ptr()), 1);
    }

    /// `n` pages of one new allocation, made with `HLE_SECTION_MB` as
    /// `pages` of a section on this thread (`Some(0)`: off).
    fn allocate_with(n: usize, pages: Option<usize>) -> Vec<usize> {
        TEST_SECTION_PAGES.with(|p| p.set(pages));
        let allocated = allocate(n);
        TEST_SECTION_PAGES.with(|p| p.set(None));
        allocated
    }

    /// The sections that `pages` lie in, in order, each once.
    fn sections_of(pages: &[usize]) -> Vec<Arc<Section>> {
        let table = page_table();
        let mut sections: Vec<Arc<Section>> = Vec::new();
        for page in pages {
            let section = &table.pages.get(page).expect("known page").section;
            if !sections.last().is_some_and(|last| Arc::ptr_eq(last, section)) {
                sections.push(section.clone());
            }
        }
        sections
    }

    /// (`HLE_SECTION_MB`) Megabytes, at least 64; anything else is off.
    #[test]
    fn the_section_setting_is_megabytes_of_at_least_64_or_off() {
        for off in [None, Some(""), Some("0"), Some("off"), Some("-64"), Some("1.5")] {
            assert_eq!(section_setting(off), 0, "{off:?}");
        }
        assert_eq!(section_setting(Some("256")), 4096);
        assert_eq!(section_setting(Some(" 64 ")), 1024);
        assert_eq!(section_setting(Some("1")), 1024, "less counts as 64");
        assert_eq!(section_setting(Some("100000")), 1_600_000);
        assert_eq!(section_setting(Some(usize::MAX.to_string().as_str())), usize::MAX);
    }

    /// (`HLE_SECTION_MB`) Sections of an allocation around the cuts; one of
    /// all of it at most 256 MB (the 32-bit graphics heap), when asked to
    /// stay whole, and with the switch off.
    #[test]
    fn only_an_allocation_over_256_mb_is_cut_into_sections() {
        assert_eq!(section_lengths(5, false, 2), vec![2, 2, 1]);
        assert_eq!(section_lengths(4, false, 2), vec![2, 2]);
        assert_eq!(section_lengths(3, false, 2), vec![2, 1]);
        assert_eq!(section_lengths(2, false, 2), vec![2]);
        assert_eq!(section_lengths(1, false, 2), vec![1]);
        assert_eq!(section_lengths(5, true, 2), vec![5], "asked to stay whole");
        assert_eq!(section_lengths(5, false, 0), vec![5], "off");
        let lengths = |n: usize, pages: Option<usize>| {
            TEST_SECTION_PAGES.with(|p| p.set(pages));
            let lengths = cut_lengths(n);
            TEST_SECTION_PAGES.with(|p| p.set(None));
            lengths
        };
        let (mb64, mb256) = (64 * MIB / PAGE, 256 * MIB / PAGE);
        // The title's pool, 6.1 GB: 24 sections of 256 MB and the rest.
        let pool = 99_942;
        let cut = lengths(pool, Some(mb256));
        assert_eq!((cut.len(), cut[..24].iter().all(|&n| n == mb256), cut[24]), (25, true, pool - 24 * mb256));
        assert_eq!(cut.iter().sum::<usize>(), pool);
        assert_eq!(lengths(pool, Some(0)), vec![pool], "off");
        assert_eq!(lengths(pool, Some(pool)), vec![pool], "sections as big as it");
        for pages in [mb64, mb256] {
            assert_eq!(lengths(185 * MIB / PAGE, Some(pages)), vec![2960], "the 32-bit heap stays whole");
            assert_eq!(lengths(ONE_SECTION, Some(pages)), vec![ONE_SECTION], "256 MB stays whole");
        }
        assert_eq!(lengths(ONE_SECTION + 1, Some(mb64)), vec![mb64, mb64, mb64, mb64, 1]);
        assert_eq!(lengths(ONE_SECTION + 1, Some(mb256)), vec![mb256, 1]);
    }

    /// (`HLE_SECTION_MB`) The title's 32-bit graphics heap (185 MB, its
    /// pages from one call) stays one section with the switch on, as renderer
    /// port 1 needs it ([`arrange`]); with the switch off, so does an
    /// allocation of any size; just over 256 MB it does not.
    #[test]
    fn the_32_bit_heap_and_any_allocation_with_the_switch_off_are_one_section() {
        let one = |n: usize, pages: Option<usize>| {
            let numbers = allocate_with(n, pages);
            let sections = sections_of(&numbers);
            let whole = sections.len() == 1 && sections[0].pages == n && sections[0].cut.is_none();
            assert_eq!(XMemFreePhysicalPages(n, numbers.as_ptr()), 1);
            whole
        };
        let mb64 = 64 * MIB / PAGE;
        assert!(one(185 * MIB / PAGE, Some(mb64)), "the 32-bit heap");
        assert!(one(ONE_SECTION, Some(mb64)), "256 MB");
        assert!(one(ONE_SECTION + mb64 + 3, Some(0)), "the switch off");
        assert!(!one(ONE_SECTION + 1, Some(mb64)), "just over 256 MB");
    }

    /// (`HLE_SECTION_MB`) A pool of more than 256 MB in sections of 64 MB:
    /// its page numbers follow on as from one section, none holds more than
    /// 64 MB of them, and what the title maps, aliases, reads and writes
    /// across a cut, and what DirectStorage writes there, is what it is in one
    /// section; an unmapping across the cut keeps what lies outside it.
    #[test]
    fn a_pool_in_sections_maps_aliases_reads_and_writes_across_a_cut() {
        let most = 64 * MIB / PAGE;
        let n = ONE_SECTION + most + 3;
        let pages = allocate_with(n, Some(most));
        assert!(pages.windows(2).all(|w| w[1] == w[0] + FRAMES), "numbers follow on as before");
        let sections = sections_of(&pages);
        let lengths: Vec<usize> = sections.iter().map(|s| s.pages).collect();
        assert_eq!(lengths, [most, most, most, most, most, 3]);
        {
            let table = page_table();
            for (k, page) in pages.iter().enumerate() {
                let slice = &table.pages[page];
                let cut = slice.section.cut.as_ref().expect("a section of a cut allocation");
                assert_eq!((cut.first + slice.index, cut.pages), (k, n), "page {k}");
                assert!(slice.index < slice.section.pages);
            }
        }
        let allocation = sections[0].cut.as_ref().map(|c| c.allocation);
        assert!(sections.iter().all(|s| s.cut.as_ref().map(|c| c.allocation) == allocation));
        // Four pages, two on each side of the first cut, at two places: two
        // runs, one in each section.
        let across = &pages[most - 2..most + 2];
        assert_eq!(runs(across, 0, 4 * PAGE).map(|r| r.iter().map(|&(_, n)| n).collect::<Vec<_>>()), Some(vec![2, 2]));
        let reserve = || XMemVirtualAlloc(std::ptr::null_mut(), 4 * PAGE, MEM_RESERVE | PAGES_64K, 0, PAGE_READWRITE);
        let (a, b) = (reserve(), reserve());
        assert!(!a.is_null() && !b.is_null());
        let at = |p: *mut c_void, k: usize| p.wrapping_byte_add(k * PAGE);
        assert_eq!(XMemMapPhysicalPages(a, 4, across.as_ptr()), a);
        let views = |p: *mut c_void| -> Vec<(usize, usize, usize)> {
            let base = p as usize;
            physical().views.range(base..base + 4 * PAGE).map(|(&v, (len, s))| ((v - base) / PAGE, len / PAGE, s.index)).collect()
        };
        assert_eq!(views(a), [(0, 2, most - 2), (2, 2, 0)], "a view on each side of the cut");
        assert!(map_aliases(&[(b as u64, a as u64, 4 * PAGE as u64)]));
        for (k, &page) in across.iter().enumerate() {
            let value = 0x100 + k as u64;
            // SAFETY: mapped read-write at both.
            unsafe {
                at(a, k).cast::<u64>().write(value);
                assert_eq!(at(b, k).cast::<u64>().read(), value);
            }
            assert_eq!(page_bytes(page)[..8], value.to_le_bytes());
        }
        // DirectStorage's write across the cut: by its two runs (no window of
        // one), seen at both places and told at both.
        assert!(page_window(across, 2 * PAGE - 8, 16).is_none(), "two sections");
        assert!(page_window(across, 0, 2 * PAGE).is_some(), "one section");
        let data: Vec<u8> = (0..PAGE).map(|i| (i % 251) as u8).collect();
        let offset = PAGE + PAGE / 2;
        assert!(write_physical(across, offset, &data));
        // SAFETY: mapped read-write at both.
        unsafe {
            assert_eq!(std::slice::from_raw_parts(at(a, 0).wrapping_byte_add(offset).cast::<u8>(), PAGE), data);
            assert_eq!(std::slice::from_raw_parts(at(b, 0).wrapping_byte_add(offset).cast::<u8>(), PAGE), data);
        }
        let mut told = vec![(at(a, 0) as usize + offset, PAGE), (at(b, 0) as usize + offset, PAGE)];
        told.sort_unstable();
        assert_eq!(shown_at(across, offset, PAGE), told);
        // The two pages beside the cut unmapped at `a`: the outer ones stay,
        // each in its own section, with their bytes.
        assert_eq!(XMemMapPhysicalPages(at(a, 1), 2, std::ptr::null()), at(a, 1));
        assert_eq!(views(a), [(0, 1, most - 2), (3, 1, 1)]);
        assert_eq!((query(at(a, 1)).host.State, query(at(a, 2)).host.State), (MEM_RESERVE, MEM_RESERVE));
        // SAFETY: still mapped.
        unsafe {
            assert_eq!(at(a, 0).cast::<u64>().read(), 0x100);
            assert_eq!(at(a, 3).cast::<u64>().read(), 0x103);
        }
        for p in [a, b] {
            assert_eq!(XMemMapPhysicalPages(p, 4, std::ptr::null()), p);
        }
        // All of it given back: every section goes, and no page is known.
        let gone: Vec<std::sync::Weak<Section>> = sections.iter().map(Arc::downgrade).collect();
        drop(sections);
        assert_eq!(XMemFreePhysicalPages(n, pages.as_ptr()), 1);
        assert!(pages.iter().all(|page| !page_table().pages.contains_key(page)));
        assert!(gone.iter().all(|s| s.upgrade().is_none()), "no section is held");
    }
}
