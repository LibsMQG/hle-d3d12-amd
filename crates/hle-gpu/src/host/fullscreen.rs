//! Borderless fullscreen for the window we present to (ours or the
//! title's): Alt+Enter or F11 while it has the focus turns it into a
//! frameless window covering its whole monitor, and back to the window it
//! was. It starts in it unless `HLE_FULLSCREEN=0`. No exclusive (mode-switching)
//! fullscreen: the flip-model swap chain is shown directly on a window that
//! covers the monitor, and DXGI's own Alt+Enter is turned off.
//!
//! The swap chain's buffers keep the title's size; the window's size only
//! stretches them on the screen (as resizing the window already does).
//! F11 is left to the capture key when a capture folder is set
//! (`HLE_CAPTURE`) and no other key is named for it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Foundation::{HWND, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F11, VK_MENU, VK_RETURN};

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

/// Wanted at the start: always, unless `HLE_FULLSCREEN=0`.
fn asked() -> bool {
    std::env::var_os("HLE_FULLSCREEN").is_none_or(|v| v != "0")
}

/// F11 is ours unless the capture key would be F11 too.
fn f11_ours() -> bool {
    static OURS: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *OURS.get_or_init(|| std::env::var_os("HLE_CAPTURE").is_none() || std::env::var_os("HLE_CAPTURE_KEY").is_some())
}

/// Once, right after the swap chain for `hwnd` was made.
pub(super) fn attach(hwnd: HWND) {
    if asked() {
        change(hwnd, true);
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
    let on = !SAVED.lock().unwrap_or_else(|e| e.into_inner()).as_ref().is_some_and(|(h, _)| *h == hwnd.0 as usize);
    change(hwnd, on);
}

/// Changes the window on a thread of its own: changing another thread's
/// window waits for that thread to take the messages, and the submitting
/// thread must not wait for the title's window thread.
fn change(hwnd: HWND, on: bool) {
    if BUSY.swap(true, Ordering::AcqRel) {
        return;
    }
    let raw = hwnd.0 as usize;
    let spawned = std::thread::Builder::new().name("hle-fullscreen".into()).spawn(move || {
        let hwnd = HWND(raw as *mut _);
        let done = if on { enter(hwnd) } else { leave(hwnd) };
        match done {
            Ok(()) => tracing::info!(on, "borderless fullscreen"),
            Err(e) => tracing::warn!(on, error = %e, "borderless fullscreen not changed"),
        }
        BUSY.store(false, Ordering::Release);
    });
    if spawned.is_err() {
        BUSY.store(false, Ordering::Release);
    }
}

fn enter(hwnd: HWND) -> windows::core::Result<()> {
    let mut saved = SAVED.lock().unwrap_or_else(|e| e.into_inner());
    if saved.is_some() {
        return Ok(());
    }
    // SAFETY: plain window calls on a window of this process.
    unsafe {
        let mut placement = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
        GetWindowPlacement(hwnd, &mut placement)?;
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE);
        let ex_style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return Err(windows::core::Error::from_thread());
        }
        let RECT { left, top, right, bottom } = info.rcMonitor;
        let frame = (WS_OVERLAPPEDWINDOW.0 | WS_POPUP.0 | WS_BORDER.0 | WS_DLGFRAME.0) as isize;
        let edges = (WS_EX_WINDOWEDGE.0 | WS_EX_CLIENTEDGE.0 | WS_EX_DLGMODALFRAME.0 | WS_EX_STATICEDGE.0) as isize;
        SetWindowLongPtrW(hwnd, GWL_STYLE, (style & !frame) | WS_POPUP.0 as isize);
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex_style & !edges);
        *saved = Some((hwnd.0 as usize, Saved { style, ex_style, placement }));
        SetWindowPos(
            hwnd,
            Some(HWND_TOP),
            left,
            top,
            right - left,
            bottom - top,
            SWP_NOOWNERZORDER | SWP_FRAMECHANGED | SWP_SHOWWINDOW,
        )
    }
}

fn leave(hwnd: HWND) -> windows::core::Result<()> {
    let Some((_, saved)) = SAVED.lock().unwrap_or_else(|e| e.into_inner()).take() else {
        return Ok(());
    };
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
        )
    }
}
