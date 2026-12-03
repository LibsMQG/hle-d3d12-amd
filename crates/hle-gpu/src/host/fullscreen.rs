//! Borderless fullscreen for the window we present to (ours or the
//! title's): Alt+Enter or F11 while it has the focus turns it into a
//! frameless window covering its whole monitor, and back to the window it
//! was. It starts in it unless `HLE_FULLSCREEN=0`. No exclusive (mode-switching)
//! fullscreen: the flip-model swap chain is shown directly on a window that
//! covers the monitor, and DXGI's own Alt+Enter is turned off.
//!
//! The swap chain's buffers keep the title's size; the window's size only
//! scales them on the screen. A picture of another shape than the monitor
//! (a 16:9 output on a 21:9 or 16:10 screen) keeps its shape: the window is
//! the largest of its shape in the middle of the monitor, and a black window
//! of ours fills the rest behind it (black bars), so nothing of the picture,
//! of frame generation or of the interface changes. The taskbar is told the
//! window is fullscreen (it steps back by itself only for one that covers
//! the monitor). Shapes within 0.5 % count as the same (1366x768 is sold as
//! 16:9). In a window, the window takes the picture's shape (its height
//! kept, inside the screen's work area).
//! `HLE_FIT_BARS=0`: stretched to the monitor or the window, as before.
//! F11 is left to the capture key when a capture folder is set
//! (`HLE_CAPTURE`) and no other key is named for it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_F11, VK_MENU, VK_RETURN,
};

/// The window as it was before it was made fullscreen.
struct Saved {
    style: isize,
    ex_style: isize,
    placement: WINDOWPLACEMENT,
}

// SAFETY: plain data (WINDOWPLACEMENT holds only numbers and rectangles).
unsafe impl Send for Saved {}

/// Saved while fullscreen, by window handle.
static SAVED: Mutex<Option<(usize, Saved)>> = Mutex::new(None);
/// A change of the window is under way on its own thread.
static BUSY: AtomicBool = AtomicBool::new(false);
/// The picture's size, width in the high half (0: not known yet).
static PICTURE: AtomicU64 = AtomicU64::new(0);
/// The taskbar was told the window is fullscreen.
static MARKED: AtomicBool = AtomicBool::new(false);

/// Wanted at the start: always, unless `HLE_FULLSCREEN=0`.
fn asked() -> bool {
    std::env::var_os("HLE_FULLSCREEN").is_none_or(|v| v != "0")
}

/// The picture keeps its shape: always, unless `HLE_FIT_BARS=0`.
fn keep_shape() -> bool {
    static KEEP: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *KEEP.get_or_init(|| std::env::var_os("HLE_FIT_BARS").is_none_or(|v| v != "0"))
}

/// F11 is ours unless the capture key would be F11 too.
fn f11_ours() -> bool {
    static OURS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OURS.get_or_init(|| {
        std::env::var_os("HLE_CAPTURE").is_none() || std::env::var_os("HLE_CAPTURE_KEY").is_some()
    })
}

fn picture() -> (u32, u32) {
    let packed = PICTURE.load(Ordering::Acquire);
    ((packed >> 32) as u32, packed as u32)
}

fn set_picture(size: (u32, u32)) -> bool {
    let packed = (u64::from(size.0) << 32) | u64::from(size.1);
    PICTURE.swap(packed, Ordering::AcqRel) != packed
}

/// Whether pictures of sizes `a` and `b` have one shape (within 0.5 %).
fn same_shape(a: (u32, u32), b: (u32, u32)) -> bool {
    if a.0 == 0 || a.1 == 0 || b.0 == 0 || b.1 == 0 {
        return true;
    }
    let ratio = (f64::from(a.0) / f64::from(a.1)) / (f64::from(b.0) / f64::from(b.1));
    (ratio - 1.0).abs() <= 0.005
}

/// The largest rectangle of `picture`'s shape in the middle of `area`, or
/// `None` when the picture has the area's shape.
fn fitted(area: RECT, picture: (u32, u32)) -> Option<RECT> {
    let (aw, ah) = (area.right - area.left, area.bottom - area.top);
    if aw <= 0 || ah <= 0 || same_shape((aw as u32, ah as u32), picture) {
        return None;
    }
    let scale = f64::min(
        f64::from(aw) / f64::from(picture.0),
        f64::from(ah) / f64::from(picture.1),
    );
    let w = ((f64::from(picture.0) * scale).round() as i32).min(aw);
    let h = ((f64::from(picture.1) * scale).round() as i32).min(ah);
    let (left, top) = (area.left + (aw - w) / 2, area.top + (ah - h) / 2);
    Some(RECT {
        left,
        top,
        right: left + w,
        bottom: top + h,
    })
}

/// The size of a window's inside for `picture` in a window whose inside is
/// `client` now, on a screen whose work area takes an inside of at most
/// `room`: the height kept, the width from the picture's shape, both made
/// smaller if the work area wants it. `None` when it has the shape already.
fn client_for(client: (i32, i32), picture: (u32, u32), room: (i32, i32)) -> Option<(i32, i32)> {
    if client.0 <= 0 || client.1 <= 0 || same_shape((client.0 as u32, client.1 as u32), picture) {
        return None;
    }
    let shape = f64::from(picture.0) / f64::from(picture.1);
    let (mut w, mut h) = ((f64::from(client.1) * shape).round(), f64::from(client.1));
    if room.0 > 0 && room.1 > 0 {
        let scale = f64::min(1.0, f64::min(f64::from(room.0) / w, f64::from(room.1) / h));
        (w, h) = ((w * scale).round(), (h * scale).round());
    }
    Some((w as i32, h as i32))
}

/// Once, right after the swap chain for `hwnd` was made, with the size of
/// the pictures it shows.
pub(super) fn attach(hwnd: HWND, size: (u32, u32)) {
    set_picture(size);
    change(hwnd, asked());
}

/// The swap chain's buffers were made again for pictures of `size`: the
/// window follows a change of shape.
pub(super) fn resized(hwnd: HWND, size: (u32, u32)) {
    let before = picture();
    if set_picture(size) && !same_shape(before, size) {
        let on = SAVED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .is_some_and(|(h, _)| *h == hwnd.0 as usize);
        change(hwnd, on);
    }
}

/// Once a present: a new press of Alt+Enter or F11 with `hwnd` in front
/// switches fullscreen on or off.
pub(super) fn poll(hwnd: HWND) {
    static ENTER: AtomicBool = AtomicBool::new(false);
    static F11: AtomicBool = AtomicBool::new(false);
    // SAFETY: plain queries of the keys' state.
    let (alt, enter, f11) = unsafe {
        (
            GetAsyncKeyState(i32::from(VK_MENU)) < 0,
            GetAsyncKeyState(i32::from(VK_RETURN)) < 0,
            f11_ours() && GetAsyncKeyState(i32::from(VK_F11)) < 0,
        )
    };
    let enter_new = enter && !ENTER.swap(enter, Ordering::Relaxed);
    if !enter {
        ENTER.store(false, Ordering::Relaxed);
    }
    let f11_new = f11 && !F11.swap(f11, Ordering::Relaxed);
    if !f11 {
        F11.store(false, Ordering::Relaxed);
    }
    if !((alt && enter_new) || f11_new) {
        return;
    }
    // While a change runs its thread may hold `SAVED` (and wait for the
    // window's thread): the submitting thread does not wait for it.
    // SAFETY: a plain query.
    if BUSY.load(Ordering::Acquire) || unsafe { GetForegroundWindow() } != hwnd {
        return;
    }
    let on = !SAVED
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .is_some_and(|(h, _)| *h == hwnd.0 as usize);
    change(hwnd, on);
}

/// Changes the window on a thread of its own: changing another thread's
/// window waits for that thread to take the messages, and the submitting
/// thread must not wait for the title's window thread. A change of the
/// picture's shape while it runs is followed (a few times at most).
fn change(hwnd: HWND, on: bool) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let raw = hwnd.0 as usize;
    let spawned = std::thread::Builder::new()
        .name("hle-fullscreen".into())
        .spawn(move || {
            let hwnd = HWND(raw as *mut _);
            for _ in 0..3 {
                let used = picture();
                let done = if on {
                    enter(hwnd, used)
                } else {
                    leave(hwnd, used)
                };
                match done {
                    Ok(()) => tracing::info!(on, picture = ?used, "borderless fullscreen"),
                    Err(e) => tracing::warn!(on, error = %e, "borderless fullscreen not changed"),
                }
                if picture() == used {
                    break;
                }
            }
            BUSY.store(false, Ordering::Release);
        });
    if spawned.is_err() {
        BUSY.store(false, Ordering::Release);
    }
}

/// The monitor of `hwnd`: its whole area and its work area.
fn monitor_of(hwnd: HWND) -> windows::core::Result<(RECT, RECT)> {
    // SAFETY: plain queries for a window of this process.
    unsafe {
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(windows::core::Error::from_thread());
        }
        Ok((info.rcMonitor, info.rcWork))
    }
}

fn enter(hwnd: HWND, picture: (u32, u32)) -> windows::core::Result<()> {
    let mut saved = SAVED.lock().unwrap_or_else(|e| e.into_inner());
    let (monitor, _) = monitor_of(hwnd)?;
    // SAFETY: plain window calls on a window of this process.
    unsafe {
        if saved.is_none() {
            let mut placement = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                ..Default::default()
            };
            GetWindowPlacement(hwnd, &mut placement)?;
            let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
            let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let frame = (WS_OVERLAPPEDWINDOW.0 | WS_POPUP.0 | WS_BORDER.0 | WS_DLGFRAME.0) as isize;
            let edges = (WS_EX_WINDOWEDGE.0
                | WS_EX_CLIENTEDGE.0
                | WS_EX_DLGMODALFRAME.0
                | WS_EX_STATICEDGE.0) as isize;
            SetWindowLongPtrW(hwnd, GWL_STYLE, (style & !frame) | WS_POPUP.0 as isize);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style & !edges);
            *saved = Some((
                hwnd.0 as usize,
                Saved {
                    style,
                    ex_style,
                    placement,
                },
            ));
        }
        let area = keep_shape().then(|| fitted(monitor, picture)).flatten();
        let RECT {
            left,
            top,
            right,
            bottom,
        } = area.unwrap_or(monitor);
        match area {
            Some(_) => {
                static TOLD: std::sync::Once = std::sync::Once::new();
                TOLD.call_once(|| {
                    tracing::info!(
                        picture = ?picture,
                        monitor = ?(monitor.right - monitor.left, monitor.bottom - monitor.top),
                        window = ?(right - left, bottom - top),
                        "borderless fullscreen: the picture keeps its shape, black bars beside it (HLE_FIT_BARS=0 stretches it)"
                    );
                });
                backdrop::show(hwnd, monitor);
            }
            None => backdrop::hide(),
        }
        let placed = SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            left,
            top,
            right - left,
            bottom - top,
            SWP_NOOWNERZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        );
        taskbar(hwnd, area.is_some());
        placed
    }
}

/// Tells the taskbar whether `hwnd` is fullscreen. With black bars the
/// window is smaller than its monitor, and the taskbar, which steps back by
/// itself only for a window that covers the monitor, would stay over the
/// picture; told, it goes under the window while that is in front.
fn taskbar(hwnd: HWND, on: bool) {
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
        CoUninitialize,
    };
    use windows::Win32::UI::Shell::{ITaskbarList2, TaskbarList};

    if MARKED.swap(on, Ordering::AcqRel) == on {
        return;
    }
    // SAFETY: COM on this thread (a change's own, which does nothing else
    // with it), undone below if this initialised it; the taskbar object is
    // made, used and released before that.
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let told = CoCreateInstance::<_, ITaskbarList2>(&TaskbarList, None, CLSCTX_INPROC_SERVER)
            .and_then(|list| {
                list.HrInit()?;
                list.MarkFullscreenWindow(hwnd, on)
            });
        if let Err(e) = told {
            tracing::warn!(on, error = %e, "the taskbar was not told the window is fullscreen: it can stay over the picture");
        }
        if com {
            CoUninitialize();
        }
    }
}

fn leave(hwnd: HWND, picture: (u32, u32)) -> windows::core::Result<()> {
    backdrop::hide();
    taskbar(hwnd, false);
    let taken = SAVED.lock().unwrap_or_else(|e| e.into_inner()).take();
    if let Some((_, saved)) = taken {
        // SAFETY: plain window calls on a window of this process; the saved
        // values are its own.
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_STYLE, saved.style);
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, saved.ex_style);
            SetWindowPlacement(hwnd, &saved.placement)?;
            SetWindowPos(
                hwnd,
                None,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_FRAMECHANGED,
            )?;
        }
    }
    if keep_shape() {
        window_shape(hwnd, picture)
    } else {
        Ok(())
    }
}

/// In a window: the window's inside takes the picture's shape, in the middle
/// of its screen's work area (not when it is maximized or minimized).
fn window_shape(hwnd: HWND, picture: (u32, u32)) -> windows::core::Result<()> {
    let (_, work) = monitor_of(hwnd)?;
    // SAFETY: plain window calls on a window of this process.
    unsafe {
        if IsIconic(hwnd).as_bool() || IsZoomed(hwnd).as_bool() {
            return Ok(());
        }
        let mut client = RECT::default();
        GetClientRect(hwnd, &mut client)?;
        let style = WINDOW_STYLE(GetWindowLongPtrW(hwnd, GWL_STYLE) as u32);
        let ex_style = WINDOW_EX_STYLE(GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32);
        // The frame around the inside, to take off the work area.
        let mut frame = RECT::default();
        AdjustWindowRectEx(&mut frame, style, false, ex_style)?;
        let room = (
            (work.right - work.left) - (frame.right - frame.left),
            (work.bottom - work.top) - (frame.bottom - frame.top),
        );
        let Some((w, h)) = client_for((client.right, client.bottom), picture, room) else {
            return Ok(());
        };
        let mut outer = RECT {
            left: 0,
            top: 0,
            right: w,
            bottom: h,
        };
        AdjustWindowRectEx(&mut outer, style, false, ex_style)?;
        let (ow, oh) = (outer.right - outer.left, outer.bottom - outer.top);
        let left = work.left + ((work.right - work.left) - ow).max(0) / 2;
        let top = work.top + ((work.bottom - work.top) - oh).max(0) / 2;
        tracing::info!(
            picture = ?picture,
            from = ?(client.right, client.bottom),
            to = ?(w, h),
            "the window takes the picture's shape (HLE_FIT_BARS=0 stretches it)"
        );
        SetWindowPos(
            hwnd,
            None,
            left,
            top,
            ow,
            oh,
            SWP_NOZORDER | SWP_NOOWNERZORDER | SWP_NOACTIVATE,
        )
    }
}

/// The black window behind a fullscreen picture of another shape than its
/// monitor's: on a thread of its own with its messages, it covers the
/// monitor right under the title's window, and follows it (out of the way
/// while that is minimized, back under it when it comes to the front again,
/// checked ten times a second). It never takes the focus: a click on it
/// gives the title's window the focus.
mod backdrop {
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows::Win32::Graphics::Gdi::{BLACK_BRUSH, GetStockObject, HBRUSH};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    static WINDOW: AtomicUsize = AtomicUsize::new(0);
    static GAME: AtomicUsize = AtomicUsize::new(0);
    static AREA: Mutex<RECT> = Mutex::new(RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    });
    static ON: AtomicBool = AtomicBool::new(false);
    static STARTED: AtomicBool = AtomicBool::new(false);
    /// Placed under the title's window since it came to the front.
    static UNDER: AtomicBool = AtomicBool::new(false);
    const UPDATE: u32 = WM_APP + 1;
    const TICK: usize = 1;

    pub(super) fn show(game: HWND, monitor: RECT) {
        GAME.store(game.0 as usize, Ordering::Release);
        *AREA.lock().unwrap_or_else(|e| e.into_inner()) = monitor;
        ON.store(true, Ordering::Release);
        if !STARTED.swap(true, Ordering::AcqRel) {
            // (Its first look at `ON` and `AREA` is right after it is made.)
            let spawned = std::thread::Builder::new()
                .name("hle-backdrop".into())
                .spawn(run);
            if spawned.is_err() {
                STARTED.store(false, Ordering::Release);
            }
            return;
        }
        post();
    }

    pub(super) fn hide() {
        if ON.swap(false, Ordering::AcqRel) {
            post();
        }
    }

    fn post() {
        let window = WINDOW.load(Ordering::Acquire);
        if window != 0 {
            // SAFETY: our window; a failure leaves it as it is until the next tick.
            let _ =
                unsafe { PostMessageW(Some(HWND(window as *mut _)), UPDATE, WPARAM(0), LPARAM(0)) };
        }
    }

    fn run() {
        const CLASS: windows::core::PCWSTR = w!("hle-backdrop");
        // SAFETY: registers our class and creates a window of it, then this
        // thread's message loop.
        unsafe {
            let Ok(instance) = GetModuleHandleW(None) else {
                return;
            };
            let class = WNDCLASSEXW {
                cbSize: size_of::<WNDCLASSEXW>() as u32,
                lpfnWndProc: Some(proc),
                hInstance: instance.into(),
                lpszClassName: CLASS,
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
                ..Default::default()
            };
            RegisterClassExW(&class);
            let made = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                CLASS,
                w!(""),
                WS_POPUP,
                0,
                0,
                0,
                0,
                None,
                None,
                Some(instance.into()),
                None,
            );
            let window = match made {
                Ok(window) => window,
                Err(e) => {
                    tracing::warn!(error = %e, "no black bars: their window was not made; the picture is stretched");
                    return;
                }
            };
            WINDOW.store(window.0 as usize, Ordering::Release);
            SetTimer(Some(window), TICK, 100, None);
            update(window, true);
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// Out of the way when off or the title's window is minimized or hidden;
    /// else under it, placed again when asked (`force`), when it was hidden,
    /// and when the title's window came to the front.
    fn update(window: HWND, force: bool) {
        let game = HWND(GAME.load(Ordering::Acquire) as *mut _);
        // SAFETY: plain window calls on windows of this process.
        unsafe {
            if !ON.load(Ordering::Acquire)
                || game.is_invalid()
                || IsIconic(game).as_bool()
                || !IsWindowVisible(game).as_bool()
            {
                if IsWindowVisible(window).as_bool() {
                    let _ = ShowWindow(window, SW_HIDE);
                }
                UNDER.store(false, Ordering::Relaxed);
                return;
            }
            let front = GetForegroundWindow() == game;
            let came = front && !UNDER.swap(true, Ordering::Relaxed);
            if !front {
                UNDER.store(false, Ordering::Relaxed);
            }
            if force || came || !IsWindowVisible(window).as_bool() {
                let r = *AREA.lock().unwrap_or_else(|e| e.into_inner());
                let _ = SetWindowPos(
                    window,
                    Some(game),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOACTIVATE | SWP_SHOWWINDOW,
                );
            }
        }
    }

    extern "system" fn proc(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                let game = HWND(GAME.load(Ordering::Acquire) as *mut _);
                // SAFETY: a window of this process.
                let _ = unsafe { SetForegroundWindow(game) };
                LRESULT(0)
            }
            WM_TIMER => {
                update(window, false);
                LRESULT(0)
            }
            UPDATE => {
                update(window, true);
                LRESULT(0)
            }
            // SAFETY: the default handling for our window.
            _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(left: i32, top: i32, w: i32, h: i32) -> RECT {
        RECT {
            left,
            top,
            right: left + w,
            bottom: top + h,
        }
    }

    #[test]
    fn a_picture_of_another_shape_keeps_it() {
        // 16:9 on 21:9: bars left and right.
        assert_eq!(
            fitted(rect(0, 0, 3440, 1440), (3840, 2160)),
            Some(rect(440, 0, 2560, 1440))
        );
        // 21:9 on 16:9: bars above and below.
        assert_eq!(
            fitted(rect(0, 0, 2560, 1440), (3440, 1440)),
            Some(rect(0, 184, 2560, 1072))
        );
        // 16:9 on 16:10, on a second monitor to the left.
        assert_eq!(
            fitted(rect(-1920, 0, 1920, 1200), (1920, 1080)),
            Some(rect(-1920, 60, 1920, 1080))
        );
        // The same shape, or within 0.5 %: the whole monitor.
        assert_eq!(fitted(rect(0, 0, 1920, 1080), (3840, 2160)), None);
        assert_eq!(fitted(rect(0, 0, 1366, 768), (1920, 1080)), None);
        assert_eq!(fitted(rect(0, 0, 3440, 1440), (3440, 1440)), None);
        // Not known yet: as before.
        assert_eq!(fitted(rect(0, 0, 3440, 1440), (0, 0)), None);
    }

    #[test]
    fn a_window_takes_the_pictures_shape() {
        // The height kept.
        assert_eq!(
            client_for((1920, 1080), (3440, 1440), (2540, 1360)),
            Some((2540, 1063))
        );
        assert_eq!(
            client_for((1600, 900), (1920, 1200), (2540, 1360)),
            Some((1440, 900))
        );
        // Made smaller to stay inside the work area.
        assert_eq!(
            client_for((2474, 1392), (5120, 1440), (2540, 1360)),
            Some((2540, 714))
        );
        assert_eq!(client_for((1920, 1080), (2560, 1440), (2540, 1360)), None);
    }

    #[test]
    fn shapes_within_half_a_percent_are_one() {
        assert!(same_shape((1366, 768), (1920, 1080)));
        assert!(same_shape((2194, 1234), (3840, 2160)));
        assert!(!same_shape((1920, 1200), (1920, 1080)));
        assert!(!same_shape((3440, 1440), (2560, 1080)));
    }
}
