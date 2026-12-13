//! One call at a time on the graphics queue and its swap chain (community
//! work; NVIDIA cards only, `crate::nvidia` `Part::QueueTurns`).
//!
//! With frame generation two threads use the graphics queue at once: the
//! title's, which sends its lists there, and the frame pacer's
//! (`crate::dlssfg`), which sends the picture's copy and calls the swap
//! chain's Present, itself a send on that queue. D3D12 allows it. Driver 621.47
//! was reported to crash in it after 10 to 35 minutes of play (an access
//! violation in `nvwgf2umx.dll` under the pacer's Present; RTX 5090 and
//! RTX 4070 Ti SUPER). With the part on, each call on the queue waits for the one
//! before it to return.
//!
//! A Present blocks while the swap chain holds its most frames, for most of a
//! frame where the card is the slower part: made under the lock, it would hold
//! the title's sends up as long. It is asked not to wait instead
//! (`DXGI_PRESENT_DO_NOT_WAIT`), and asked again with the lock let go between.

use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_WAS_STILL_DRAWING, DXGI_PRESENT, DXGI_PRESENT_DO_NOT_WAIT, IDXGISwapChain3,
};
use windows::core::HRESULT;

static TURN: Mutex<()> = Mutex::new(());

/// How long a Present is asked not to wait before it is left to.
const PATIENCE: Duration = Duration::from_millis(250);
/// Between two askings.
const AGAIN: Duration = Duration::from_micros(300);

fn on() -> bool {
    crate::nvidia::on(crate::nvidia::Part::QueueTurns)
}

/// The turn on host queue `queue`, to be held over one call or a few that
/// belong together, with no other lock taken meanwhile; `None` for the compute
/// queue, which one thread at a time uses as it is, and where the part is off.
pub(super) fn turn(queue: usize) -> Option<MutexGuard<'static, ()>> {
    (queue == crate::queues::GRAPHICS && on()).then(|| TURN.lock().unwrap_or_else(|e| e.into_inner()))
}

/// Frame generation's Present of `swap_chain`, in its turn.
pub(crate) fn present(swap_chain: &IDXGISwapChain3) -> HRESULT {
    let flags = super::present_flags();
    if !on() {
        // SAFETY: the layer's swap chain.
        return unsafe { swap_chain.Present(0, flags) };
    }
    when_free(PATIENCE, |may_wait| {
        let _turn = turn(crate::queues::GRAPHICS);
        let flags = if may_wait { flags } else { DXGI_PRESENT(flags.0 | DXGI_PRESENT_DO_NOT_WAIT.0) };
        // SAFETY: the layer's swap chain.
        unsafe { swap_chain.Present(0, flags) }
    })
}

/// Calls `present` (given whether it may wait) until it does not say that it
/// would have had to wait; from `patience` on it may.
fn when_free(patience: Duration, mut present: impl FnMut(bool) -> HRESULT) -> HRESULT {
    let asked = Instant::now();
    loop {
        let may_wait = asked.elapsed() >= patience;
        let result = present(may_wait);
        if may_wait || result != DXGI_ERROR_WAS_STILL_DRAWING {
            return result;
        }
        std::thread::sleep(AGAIN);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Foundation::{E_FAIL, S_OK};

    #[test]
    fn a_present_is_asked_again_until_it_need_not_wait() {
        let mut calls = 0;
        let result = when_free(Duration::from_secs(60), |may_wait| {
            assert!(!may_wait);
            calls += 1;
            if calls < 4 { DXGI_ERROR_WAS_STILL_DRAWING } else { S_OK }
        });
        assert_eq!((result, calls), (S_OK, 4));
    }

    #[test]
    fn any_other_result_ends_it_at_once() {
        let mut calls = 0;
        let result = when_free(Duration::from_secs(60), |_| {
            calls += 1;
            E_FAIL
        });
        assert_eq!((result, calls), (E_FAIL, 1));
    }

    #[test]
    fn out_of_patience_it_may_wait_and_is_asked_no_more() {
        let mut last = None;
        let result = when_free(Duration::from_millis(5), |may_wait| {
            assert_ne!(last, Some(true), "asked again after it might wait");
            last = Some(may_wait);
            DXGI_ERROR_WAS_STILL_DRAWING
        });
        assert_eq!((result, last), (DXGI_ERROR_WAS_STILL_DRAWING, Some(true)));
    }

    #[test]
    fn no_turn_is_taken_on_a_card_of_another_maker_nor_on_the_compute_queue() {
        assert!(turn(crate::queues::COMPUTE).is_none());
        let nvidia = crate::host::host().is_some_and(|h| h.is_discrete_nvidia());
        if !nvidia && std::env::var_os("HLE_NVIDIA_PARTS").is_none() {
            assert!(turn(crate::queues::GRAPHICS).is_none());
        }
    }

    /// What the system's swap chain does when asked not to wait, with the card
    /// a frame and more behind: the calls that return at once, and how long one
    /// that may wait takes.
    #[test]
    #[ignore = "shows a small window for about two seconds"]
    fn a_busy_swap_chain_says_it_would_wait() {
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::*;
        use windows::Win32::Graphics::Dxgi::*;
        use windows::Win32::UI::WindowsAndMessaging::*;
        use windows::core::{Interface, w};
        let Some(host) = crate::host::host() else { return };
        // SAFETY: plain object creation and calls on objects of this test's.
        unsafe {
            let hwnd = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                w!("STATIC"),
                w!("present check"),
                WS_POPUP | WS_VISIBLE,
                40,
                40,
                256,
                144,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            let factory: IDXGIFactory2 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: 256,
                Height: 144,
                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: super::super::BUFFERS,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32,
                ..Default::default()
            };
            let queue = &host.queues[crate::queues::GRAPHICS];
            let swap_chain: IDXGISwapChain3 =
                factory.CreateSwapChainForHwnd(queue, hwnd, &desc, None, None).unwrap().cast().unwrap();
            // Some 20 ms of copies a frame, whatever the card.
            let bytes = 256u64 << 20;
            let buffer = || {
                let mut made: Option<ID3D12Resource> = None;
                let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
                let desc = D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                    Width: bytes,
                    Height: 1,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                    ..Default::default()
                };
                host.device
                    .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
                    .unwrap();
                made.unwrap()
            };
            let (a, b) = (buffer(), buffer());
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            let mut sent = 0;
            let mut held: Vec<(u64, ID3D12CommandAllocator, ID3D12GraphicsCommandList)> = Vec::new();
            let mut work = |copies: u32| {
                let allocator: ID3D12CommandAllocator =
                    host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
                let list: ID3D12GraphicsCommandList =
                    host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
                for _ in 0..copies {
                    list.CopyBufferRegion(&a, 0, &b, 0, bytes);
                    list.ResourceBarrier(&[D3D12_RESOURCE_BARRIER {
                        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
                        ..Default::default()
                    }]);
                }
                list.Close().unwrap();
                sent += 1;
                queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
                queue.Signal(&fence, sent).unwrap();
                held.push((sent, allocator, list));
                sent
            };
            let wait = |value: u64| {
                while fence.GetCompletedValue() < value {
                    std::thread::sleep(Duration::from_micros(200));
                }
            };
            wait(work(8));
            let begun = Instant::now();
            wait(work(8));
            let copies = (8.0 * 0.020 / begun.elapsed().as_secs_f64()).clamp(1.0, 2000.0) as u32;
            let tearing = DXGI_PRESENT_ALLOW_TEARING;
            let mut waited = Vec::new();
            for _ in 0..25 {
                work(copies);
                let called = Instant::now();
                swap_chain.Present(0, tearing).ok().unwrap();
                waited.push(called.elapsed().as_secs_f64() * 1e3);
            }
            let (mut longest_call, mut refused, mut total) = (0.0f64, 0, Vec::new());
            for _ in 0..25 {
                work(copies);
                let called = Instant::now();
                let result = when_free(PATIENCE, |may_wait| {
                    assert!(!may_wait, "refused for {PATIENCE:?}");
                    let one = Instant::now();
                    let r = swap_chain.Present(0, DXGI_PRESENT(tearing.0 | DXGI_PRESENT_DO_NOT_WAIT.0));
                    longest_call = longest_call.max(one.elapsed().as_secs_f64() * 1e3);
                    refused += u32::from(r == DXGI_ERROR_WAS_STILL_DRAWING);
                    r
                });
                result.ok().unwrap();
                total.push(called.elapsed().as_secs_f64() * 1e3);
            }
            let last = work(1);
            wait(last);
            let _ = DestroyWindow(hwnd);
            let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
            println!(
                "{copies} copies a frame; a Present that may wait {:.2} ms on average; asked not to: {refused} refusals \
                 over 25 frames, the longest single call {longest_call:.2} ms, {:.2} ms a frame until taken",
                mean(&waited[5..]),
                mean(&total[5..])
            );
        }
    }
}
