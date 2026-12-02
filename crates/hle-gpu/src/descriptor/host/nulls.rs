//! Null views: how many are made, and the two plain ones copied instead of
//! made (`HLE_NULL_COPIED=1`, off by default; a community change).
//!
//! A slot whose view the host cannot make, a slot made null again, a raw
//! twin cleared and every slot of a new heap get a null view. The two plain
//! ones, a 2D texture view and a raw buffer view, are made with a
//! description and no resource, each time in each slot. With the switch on
//! they are made once, in a heap of two slots the card does not see, and
//! copied to where one is wanted (`CopyDescriptorsSimple`), as the heap's
//! fill already does with one of them. Where the change comes from, making
//! them took 9.2 ms of the 20.9 ms a frame the heaps' records cost, and the
//! frame was 0.8 ms shorter with it. Here the heaps' records found 8,300 to
//! 10,300 slots a frame without a view in the world (a run of 2026-11-27;
//! with them those of slots that show none, which are left as they are),
//! and making what they mirrored took 10.4 to 13.2 ms a frame; how many
//! null views that is, the count below says. A copy gives the very
//! descriptor a making gives. Null views of a texture's own dimension,
//! unordered access and constant buffers are made as before.
//!
//! The frame-rate line counts them: null views made per frame, the plain
//! ones and of those the copied, and the others. Diagnostics:
//! `HLE_AB=<s>,HLE_NULL_COPIED` turns the copy on and off while the title
//! runs.

use std::cell::Cell;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use windows::Win32::Graphics::Direct3D12::*;

/// What a null view is, for the count.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Kind {
    /// The plain 2D texture view.
    Texture = 0,
    /// The plain raw buffer view.
    Buffer = 1,
    /// One of a texture's own dimension, unordered access or a constant
    /// buffer.
    Other = 2,
}

/// Of [`MADE`]: plain views that were copied.
const COPIED: usize = 3;

/// Null views made, by [`Kind`], and the copied ones, since the frame-rate
/// line took them.
static MADE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// A thread's counts go to [`MADE`] this many at a time (thousands are made
/// a frame on several threads at once: one shared count for each would be
/// fought over).
const STEP: u32 = 16;

thread_local! {
    static UNSENT: Cell<[u32; 4]> = const { Cell::new([0; 4]) };
}

/// Counts one null view of `what` (`COPIED` too when it was copied) in
/// `unsent`, sending a count to `totals` once it reaches [`STEP`].
fn add(unsent: &mut [u32; 4], totals: &[AtomicU64; 4], what: usize) {
    unsent[what] += 1;
    if unsent[what] >= STEP {
        totals[what].fetch_add(u64::from(unsent[what]), Relaxed);
        unsent[what] = 0;
    }
}

fn count(what: usize) {
    let _ = UNSENT.try_with(|u| {
        let mut unsent = u.get();
        add(&mut unsent, &MADE, what);
        u.set(unsent);
    });
}

/// A null view other than the two plain ones was made.
pub(super) fn made_other() {
    count(Kind::Other as usize);
}

/// For the frame-rate line, per frame over `frames`: plain texture views,
/// plain buffer views, of those two the copied, and the others; and whether
/// the copy is asked for.
pub(crate) fn take(frames: f64) -> ([f64; 4], bool) {
    let [texture, buffer, other, copied] = std::array::from_fn(|i| MADE[i].swap(0, Relaxed) as f64 / frames);
    ([texture, buffer, copied, other], asked_now())
}

/// Whether the plain null views are copied now: `HLE_NULL_COPIED=1`, or
/// its phase of the in-run A/B.
fn asked_now() -> bool {
    #[cfg(feature = "diagnostics")]
    {
        static BIT: OnceLock<Option<u32>> = OnceLock::new();
        if let Some(bit) = *BIT.get_or_init(|| crate::ab::bit("HLE_NULL_COPIED")) {
            return crate::ab::on(bit);
        }
    }
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HLE_NULL_COPIED").is_some_and(|v| v == "1"))
}

/// The two plain null views, made once in a heap of two slots the card
/// does not see.
struct Made {
    texture: D3D12_CPU_DESCRIPTOR_HANDLE,
    buffer: D3D12_CPU_DESCRIPTOR_HANDLE,
    _heap: ID3D12DescriptorHeap,
}

// SAFETY: descriptor heaps are free-threaded, and the two slots are only
// read (copied from) once made.
unsafe impl Send for Made {}
// SAFETY: as above.
unsafe impl Sync for Made {}

impl Made {
    fn on(device: &ID3D12Device) -> windows::core::Result<Self> {
        // SAFETY: plain heap creation, and views made in its two slots.
        unsafe {
            let heap: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 2,
                ..Default::default()
            })?;
            let start = heap.GetCPUDescriptorHandleForHeapStart();
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            let texture = start;
            let buffer = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + step };
            super::make_null_view(device, texture);
            super::make_null_buffer_view(device, buffer);
            Ok(Made { texture, buffer, _heap: heap })
        }
    }

    fn of(&self, kind: Kind) -> Option<D3D12_CPU_DESCRIPTOR_HANDLE> {
        match kind {
            Kind::Texture => Some(self.texture),
            Kind::Buffer => Some(self.buffer),
            Kind::Other => None,
        }
    }

    /// Copies the plain null view of `kind` to `at`: whether there is one.
    fn copy_to(&self, device: &ID3D12Device, at: D3D12_CPU_DESCRIPTOR_HANDLE, kind: Kind) -> bool {
        let Some(from) = self.of(kind) else { return false };
        // SAFETY: a slot the caller makes a view in, and one of our two.
        unsafe { device.CopyDescriptorsSimple(1, at, from, D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) };
        true
    }
}

/// The two plain null views of the host's device, made at the first copy.
fn made(device: &ID3D12Device) -> Option<&'static Made> {
    static MADE_ONCE: OnceLock<Option<Made>> = OnceLock::new();
    MADE_ONCE
        .get_or_init(|| match Made::on(device) {
            Ok(made) => {
                tracing::info!(
                    "null views (HLE_NULL_COPIED=1): the plain 2D texture and raw buffer null views are copied from two \
                     made once, not made in each slot"
                );
                Some(made)
            }
            Err(e) => {
                tracing::warn!(error = %e, "null views (HLE_NULL_COPIED=1): no heap for the two made once: made in each slot");
                None
            }
        })
        .as_ref()
}

/// A null view of `kind` is wanted at `at` on the host's `device`: copied
/// there when the switch asks for it (true), else left for the caller to
/// make (false). Counted either way.
pub(super) fn copied(device: &ID3D12Device, at: D3D12_CPU_DESCRIPTOR_HANDLE, kind: Kind) -> bool {
    count(kind as usize);
    if kind == Kind::Other || !asked_now() {
        return false;
    }
    let done = made(device).is_some_and(|made| made.copy_to(device, at, kind));
    if done {
        count(COPIED);
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_go_out_a_step_at_a_time() {
        let totals: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
        let mut unsent = [0; 4];
        for _ in 0..STEP - 1 {
            add(&mut unsent, &totals, Kind::Buffer as usize);
        }
        assert_eq!(totals[Kind::Buffer as usize].load(Relaxed), 0);
        add(&mut unsent, &totals, Kind::Buffer as usize);
        assert_eq!(totals[Kind::Buffer as usize].load(Relaxed), u64::from(STEP));
        assert_eq!(unsent, [0; 4]);
        add(&mut unsent, &totals, COPIED);
        assert_eq!(unsent, [0, 0, 0, 1]);
        assert!(totals.iter().enumerate().all(|(i, t)| (i == Kind::Buffer as usize) == (t.load(Relaxed) > 0)));
    }

    /// On the software adapter: a null view copied from the two made once
    /// is, byte for byte, the one made in the slot itself, for each of the
    /// two; the others are not copied.
    #[test]
    fn warp_a_copied_null_view_is_the_one_made_in_place() {
        let _turn = crate::indirect::tests::warp_turn();
        let Some(device) = crate::inplace::tests::warp() else { return };
        let made = Made::on(&device).expect("two null views");
        // SAFETY: plain heap creation, views made and copied in its slots,
        // and their bytes read through the CPU handles of a heap the card
        // does not see (the software adapter's are addresses of ours).
        unsafe {
            let heap: ID3D12DescriptorHeap = device
                .CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                    Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                    NumDescriptors: 4,
                    ..Default::default()
                })
                .unwrap();
            let start = heap.GetCPUDescriptorHandleForHeapStart();
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + i * step };
            let bytes = |i: usize| std::slice::from_raw_parts(at(i).ptr as *const u8, step).to_vec();
            super::super::make_null_view(&device, at(0));
            super::super::make_null_buffer_view(&device, at(1));
            // Each copied over the other kind, so a copy that did not land
            // leaves the wrong view.
            super::super::make_null_buffer_view(&device, at(2));
            super::super::make_null_view(&device, at(3));
            // (The software adapter holds the two plain views in the same bytes, so the
            // bytes cannot tell which source a copy came from: the slot of each kind is
            // checked as well.)
            assert_eq!(made.of(Kind::Texture).map(|h| h.ptr), Some(made.texture.ptr), "texture slot");
            assert_eq!(made.of(Kind::Buffer).map(|h| h.ptr), Some(made.buffer.ptr), "buffer slot");
            assert_ne!(made.texture.ptr, made.buffer.ptr, "two slots");
            assert!(made.copy_to(&device, at(2), Kind::Texture));
            assert!(made.copy_to(&device, at(3), Kind::Buffer));
            assert_eq!(bytes(2), bytes(0), "texture");
            assert_eq!(bytes(3), bytes(1), "buffer");
            let before = bytes(3);
            assert!(!made.copy_to(&device, at(3), Kind::Other));
            assert_eq!(bytes(3), before);
        }
    }
}
