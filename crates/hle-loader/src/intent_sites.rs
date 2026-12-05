//! The memory by the title's intent (`HLE_INTENT_COUNT=1`, `HLE_INTENT=1`,
//! read in `hle-gpu`'s `intent`): the title's allocator of resource memory
//! in its heaps 0 (cached) and 2 (write-combined) tells the layer, for every
//! buffer and texture it places there, who uses that memory: the card only
//! (0), the CPU writing it (1), the CPU reading it (2), or both (3). It is the
//! same thing a PC driver chooses a resource's place by.
//!
//! The title's main image (1.0.2.1) has two small functions for it:
//! - the allocator, image +0x2474690 (61 bytes): `rcx` the access, `dl` the
//!   heap, `r8` the size, `r9` the alignment. A size of 0 gives 0; with bit 0
//!   of the access set the size goes up to a multiple of 128 and an
//!   alignment under 129 becomes 128. Then it jumps on to the allocator of
//!   heap 2 (+0x221ad20; for a heap of 1 or less) or of heap 0 (+0x24746d0),
//!   with the size in `rcx` and the alignment in `rdx`;
//! - the freeing, image +0x1086b0: `ecx` the heap, `rdx` the memory. It first
//!   asks whether the memory is of a reserve of the title's own, which it
//!   keeps; then it jumps on to the freeing of heap 2 or of heap 0.
//!
//! The allocator is replaced by [`alloc`], which does the same and then tells
//! `hle-gpu` the memory, its length, the access and the heap. The freeing
//! keeps its code: an entry hook ([`crate::callhook`]) tells `hle-gpu` first.
//! Memory of the reserve, which the title keeps, is told as freed too:
//! `hle-gpu` then treats it as memory it was not told of, which is how all
//! memory was treated before.
//!
//! Before anything is written: the first 24 bytes of both functions, and of
//! the allocator also where its two jumps go and the `xor eax, eax; ret`
//! between them. Another build of the title is left alone and said so, and
//! nothing is written unless both check. Found by a community project and
//! checked here against the title's main image.

use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Where `hle-gpu` is told: a new allocation (memory, length, access, heap),
/// and a freeing (memory).
pub type OnAlloc = extern "system" fn(u64, u64, u8, u8);
pub type OnFree = extern "system" fn(u64);

/// The two functions, and the allocators the first jumps on to (image
/// offsets of the title's main image 1.0.2.1).
const ALLOC: usize = 0x247_4690;
const FREE: usize = 0x10_86b0;
const HEAP2_ALLOC: usize = 0x221_ad20;
const HEAP0_ALLOC: usize = 0x247_46d0;
/// The allocator's length: what must lie inside the image.
const ALLOC_LEN: usize = 0x3d;

/// The first 24 bytes of the allocator: `test r8, r8; je`, `test cl, 1; je`,
/// `add r8, 7Fh; mov eax, 80h; and r8, -80h`, the start of `cmp r9, 81h`.
const ALLOC_HEAD: [u8; 24] = [
    0x4d, 0x85, 0xc0, 0x74, 0x2d, 0xf6, 0xc1, 0x01, 0x74, 0x18, 0x49, 0x83, 0xc0, 0x7f, 0xb8, 0x80, 0x00, 0x00, 0x00,
    0x49, 0x83, 0xe0, 0x80, 0x49,
];
/// The first 24 bytes of the freeing: `push rsi; push rbx; sub rsp, 28h`
/// (the 6 the entry hook moves), `mov ebx, ecx; mov rcx, rdx; mov rsi, rdx`,
/// the call that asks about the reserve, `test al, al; je`, the start of the
/// return.
const FREE_HEAD: [u8; 24] = [
    0x56, 0x53, 0x48, 0x83, 0xec, 0x28, 0x89, 0xcb, 0x48, 0x89, 0xd1, 0x48, 0x89, 0xd6, 0xe8, 0xbd, 0xa7, 0x36, 0x02,
    0x84, 0xc0, 0x74, 0x07, 0x48,
];
/// The freeing's prologue: whole instructions, no jump.
const FREE_PROLOGUE: usize = 6;
/// In the allocator: the jump on to heap 2's allocator (`jmp rel32` at
/// +0x2d), the `xor eax, eax; ret` of a size of 0 (+0x32), the jump on to
/// heap 0's (+0x38).
const JUMP_HEAP2: usize = 0x2d;
const ZERO_RET: usize = 0x32;
const JUMP_HEAP0: usize = 0x38;

/// The title's allocators of heap 2 and heap 0, and where `hle-gpu` is told.
static HEAP2: AtomicUsize = AtomicUsize::new(0);
static HEAP0: AtomicUsize = AtomicUsize::new(0);
static ON_ALLOC: AtomicUsize = AtomicUsize::new(0);
static ON_FREE: AtomicUsize = AtomicUsize::new(0);

/// The size and alignment the title's allocator allocates with: as asked,
/// or with bit 0 of the access set the size up to a multiple of 128 and an
/// alignment under 129 made 128.
pub fn sized(access: u64, size: u64, align: u64) -> (u64, u64) {
    if access & 1 != 0 {
        (size.wrapping_add(0x7f) & !0x7f, if align < 0x81 { 0x80 } else { align })
    } else {
        (size, align)
    }
}

/// The title's allocator of heap 0 or heap 2 (see the module).
type HeapAlloc = unsafe extern "C" fn(u64, u64) -> *mut u8;

/// In place of the title's allocator: the same sums, the same allocator of
/// heap 2 or heap 0, then `hle-gpu` is told.
unsafe extern "C" fn alloc(access: u64, heap: u64, size: u64, align: u64) -> *mut u8 {
    if size == 0 {
        return std::ptr::null_mut();
    }
    let (size, align) = sized(access, size, align);
    let heap = heap as u8;
    let inner = if heap <= 1 { &HEAP2 } else { &HEAP0 }.load(Relaxed);
    // SAFETY: the title's allocator, set before the jump to here was written.
    let at = unsafe { std::mem::transmute::<usize, HeapAlloc>(inner)(size, align) };
    if !at.is_null() {
        let tell = ON_ALLOC.load(Relaxed);
        if tell != 0 {
            // SAFETY: an `OnAlloc` set with the allocators.
            let tell = unsafe { std::mem::transmute::<usize, OnAlloc>(tell) };
            tell(at as u64, size, (access & 3) as u8, heap);
        }
    }
    at
}

/// Before the title's freeing runs: `hle-gpu` is told.
unsafe extern "C" fn freeing(regs: *mut crate::callhook::Regs) {
    let tell = ON_FREE.load(Relaxed);
    if tell != 0 {
        // SAFETY: the entry hook's saved registers; an `OnFree` set before
        // the hook was written.
        unsafe { std::mem::transmute::<usize, OnFree>(tell)((*regs).rdx) };
    }
}

/// Where a `jmp rel32` at `at` goes, if `at` holds one.
///
/// # Safety
/// `at..at + 5` is mapped.
unsafe fn jump_target(at: usize) -> Option<usize> {
    // SAFETY: the caller's.
    let b = unsafe { std::slice::from_raw_parts(at as *const u8, 5) };
    (b[0] == 0xe9).then(|| (at as i64 + 5 + i64::from(i32::from_le_bytes([b[1], b[2], b[3], b[4]]))) as usize)
}

/// Whether the title's two functions in the image at `base` (`size` bytes)
/// are as the module says; why not, if not.
///
/// # Safety
/// The image is mapped.
unsafe fn check(base: usize, size: usize) -> Result<(), String> {
    if ALLOC + ALLOC_LEN > size || FREE + FREE_HEAD.len() > size {
        return Err("outside the image".into());
    }
    // SAFETY: inside the mapped image (checked above), for every read here.
    let (alloc, free) = unsafe {
        (
            std::slice::from_raw_parts((base + ALLOC) as *const u8, ALLOC_LEN),
            std::slice::from_raw_parts((base + FREE) as *const u8, FREE_HEAD.len()),
        )
    };
    if alloc[..ALLOC_HEAD.len()] != ALLOC_HEAD {
        return Err(format!("the allocator's bytes are {:02x?}", &alloc[..ALLOC_HEAD.len()]));
    }
    if free != FREE_HEAD {
        return Err(format!("the freeing's bytes are {free:02x?}"));
    }
    if alloc[ZERO_RET..ZERO_RET + 3] != [0x31, 0xc0, 0xc3] {
        return Err("the allocator has no `xor eax, eax; ret` where it should".into());
    }
    // SAFETY: as above.
    let (heap2, heap0) = unsafe { (jump_target(base + ALLOC + JUMP_HEAP2), jump_target(base + ALLOC + JUMP_HEAP0)) };
    if heap2 != Some(base + HEAP2_ALLOC) || heap0 != Some(base + HEAP0_ALLOC) {
        return Err(format!("the allocator jumps on to {heap2:x?} and {heap0:x?}"));
    }
    Ok(())
}

/// Replaces the title's allocator and hooks its freeing (see the module):
/// both or neither. `Err` says why not; nothing is written then.
///
/// # Safety
/// The title's image of `size` bytes at `base` stays mapped and none of its
/// code has run yet.
pub unsafe fn apply(base: usize, size: usize, on_alloc: OnAlloc, on_free: OnFree) -> Result<(), String> {
    // SAFETY: the caller's mapped image.
    unsafe { check(base, size) }?;
    HEAP2.store(base + HEAP2_ALLOC, Relaxed);
    HEAP0.store(base + HEAP0_ALLOC, Relaxed);
    ON_ALLOC.store(on_alloc as usize, Relaxed);
    ON_FREE.store(on_free as usize, Relaxed);
    // SAFETY: checked above; no title code runs yet.
    unsafe { crate::callhook::hook_entry(base + FREE, &FREE_HEAD[..FREE_PROLOGUE], freeing) }.map_err(|e| e.to_string())?;
    // SAFETY: as above. (Should this fail, the freeing alone tells: of
    // memory never told as allocated, which changes nothing.)
    unsafe { crate::callhook::replace_entry(base + ALLOC, &ALLOC_HEAD[..5], alloc as *const () as usize) }
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicU64;

    #[test]
    fn the_sums_are_the_allocators() {
        // Bit 0 of the access clear (0 the card only, 2 the CPU reads): as
        // asked.
        assert_eq!(sized(0, 100, 16), (100, 16));
        assert_eq!(sized(2, 100, 16), (100, 16));
        assert_eq!(sized(0, 4096, 4096), (4096, 4096));
        // Set (1, 3): the size up to 128, an alignment under 129 made 128.
        assert_eq!(sized(1, 1, 16), (128, 128));
        assert_eq!(sized(1, 128, 128), (128, 128));
        assert_eq!(sized(1, 129, 256), (256, 256));
        assert_eq!(sized(3, 500, 64), (512, 128));
        assert_eq!(sized(1, 100, 0x81), (128, 0x81));
    }

    static TOLD: Mutex<Vec<(u64, u64, u8, u8)>> = Mutex::new(Vec::new());
    static CALLS: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

    extern "system" fn told(at: u64, len: u64, access: u8, heap: u8) {
        TOLD.lock().unwrap().push((at, len, access, heap));
    }
    extern "C" fn heap2(size: u64, _align: u64) -> *mut u8 {
        CALLS[0].fetch_add(1, Relaxed);
        (0x5_0000_0000 + size) as *mut u8
    }
    extern "C" fn heap0(size: u64, align: u64) -> *mut u8 {
        CALLS[1].fetch_add(1, Relaxed);
        (0x6_0000_0000 + size + align) as *mut u8
    }

    #[test]
    fn the_allocator_goes_to_the_heap_asked_and_tells() {
        HEAP2.store(heap2 as *const () as usize, Relaxed);
        HEAP0.store(heap0 as *const () as usize, Relaxed);
        ON_ALLOC.store(told as *const () as usize, Relaxed);
        // SAFETY: the allocators and the telling set above.
        unsafe {
            assert!(alloc(0, 1, 0, 16).is_null());
            assert_eq!(CALLS[0].load(Relaxed) + CALLS[1].load(Relaxed), 0);
            // Heap 2 (1 or less), the card only; the upper bits of the heap's
            // register are not the heap's.
            assert_eq!(alloc(0, 0xFF00 | 1, 0x8000, 4096) as u64, 0x5_0000_8000);
            // Heap 0, the CPU reads and writes: 100 bytes made 128.
            assert_eq!(alloc(3, 2, 100, 16) as u64, 0x6_0000_0000 + 128 + 128);
        }
        assert_eq!(CALLS.each_ref().map(|c| c.load(Relaxed)), [1, 1]);
        assert_eq!(*TOLD.lock().unwrap(), [(0x5_0000_8000, 0x8000, 0, 1), (0x6_0000_0100, 128, 3, 2)]);
    }

    #[test]
    fn an_image_with_other_bytes_is_left_alone() {
        let image = vec![0u8; ALLOC + 0x100];
        // SAFETY: our buffer, `image.len()` bytes.
        let why = unsafe { check(image.as_ptr() as usize, image.len()) }.unwrap_err();
        assert!(why.contains("allocator"), "{why}");
        // SAFETY: as above; too small for the functions.
        assert_eq!(unsafe { check(image.as_ptr() as usize, FREE) }.unwrap_err(), "outside the image");
    }

    #[test]
    fn an_image_as_the_module_says_checks() {
        let mut image = vec![0xccu8; ALLOC + 0x100];
        let base = image.as_ptr() as usize;
        image[ALLOC..ALLOC + 24].copy_from_slice(&ALLOC_HEAD);
        image[FREE..FREE + 24].copy_from_slice(&FREE_HEAD);
        image[ALLOC + ZERO_RET..ALLOC + ZERO_RET + 3].copy_from_slice(&[0x31, 0xc0, 0xc3]);
        let mut jump = |at: usize, to: usize| {
            image[at] = 0xe9;
            image[at + 1..at + 5].copy_from_slice(&((to as i64 - (at as i64 + 5)) as i32).to_le_bytes());
        };
        jump(ALLOC + JUMP_HEAP2, HEAP2_ALLOC);
        jump(ALLOC + JUMP_HEAP0, HEAP0_ALLOC);
        // SAFETY: our buffer.
        assert_eq!(unsafe { check(base, image.len()) }, Ok(()));
        // A jump elsewhere: refused.
        image[ALLOC + JUMP_HEAP0 + 1] ^= 1;
        // SAFETY: our buffer.
        assert!(unsafe { check(base, image.len()) }.unwrap_err().contains("jumps on to"));
    }
}
