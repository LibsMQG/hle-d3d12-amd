//! Auto mode hides the stationary Windows pointer on a physical pad gesture.
//! The window thread owns the cursor. Mouse movement or opening Settings
//! resumes normal Windows handling.
//!
//! A pointer left still for `HLE_CURSOR_IDLE_SECS` seconds (default 3,
//! `0` = off) is hidden the same way in any controls mode, except in the F10
//! Settings, on the full-mouse map and over the window's borders. The input
//! poll notices the still pointer; the window thread checks and hides it.
use std::cell::Cell;
use std::sync::Mutex;
use std::sync::OnceLock;

use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{PtInRect, ScreenToClient};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

const REFRESH: u32 = wm::WM_APP + 0x50;
pub(super) const SETTINGS_OPENED: u32 = wm::WM_APP + 0x51;
const IDLE: u32 = wm::WM_APP + 0x52;
type Anchor = (usize, i32, i32);

thread_local! {
    static HIDDEN_AT: Cell<Option<Anchor>> = const { Cell::new(None) };
}

fn position() -> Option<POINT> {
    let mut p = POINT::default();
    // SAFETY: valid output buffer.
    (unsafe { wm::GetCursorPos(&mut p) } != 0).then_some(p)
}

fn is_foreground(hwnd: HWND) -> bool {
    !hwnd.is_null() && unsafe { wm::GetForegroundWindow() == hwnd }
}

fn over_client(hwnd: HWND, p: POINT) -> bool {
    let under = unsafe { wm::WindowFromPoint(p) };
    if under.is_null() || (under != hwnd && unsafe { wm::IsChild(hwnd, under) } == 0) {
        return false;
    }
    // Test the actual client under the pointer to preserve caption and resize cursors.
    let mut client = p;
    let mut bounds = RECT::default();
    // SAFETY: the queries take live window handles and writable stack values.
    unsafe {
        wm::GetClientRect(under, &mut bounds) != 0
            && ScreenToClient(under, &mut client) != 0
            && PtInRect(&bounds, client) != 0
    }
}

fn auto_target() -> Option<HWND> {
    if super::controls_mode() != super::ControlsMode::Auto || !super::mnk_enabled() {
        return None;
    }
    let hwnd = super::raw_input_hwnd() as HWND;
    is_foreground(hwnd).then_some(hwnd)
}

pub(crate) fn on_controller_gesture() {
    if !crate::settings::is_open()
        && let Some(hwnd) = auto_target()
        && let Some(p) = position()
    {
        // The window thread checks this position again before hiding.
        // SAFETY: asynchronous value-only notification to the foreground input window.
        unsafe { wm::PostMessageW(hwnd, REFRESH, p.x as usize, p.y as isize) };
    }
}

pub(crate) fn on_settings_opened() {
    if let Some(hwnd) = auto_target() {
        unsafe { wm::PostMessageW(hwnd, SETTINGS_OPENED, 0, 0) };
    }
}

fn owns_cursor(hwnd: HWND) -> bool {
    HIDDEN_AT.get().is_some_and(|(owner, ..)| owner == hwnd as usize)
}

/// The open transition may arrive with no mouse movement or cursor message.
pub(super) fn restore_for_settings(hwnd: HWND) {
    if owns_cursor(hwnd) {
        HIDDEN_AT.set(None);
    }
    #[cfg(test)]
    if super::with_mock_os(|mock| {
        mock.ops.push(super::MockOsOp::RestoreSettingsCursor(hwnd as usize));
    })
    .is_some()
    {
        return;
    }
    if is_foreground(hwnd) && position().is_some_and(|p| over_client(hwnd, p)) {
        // Use the standard client cursor at its current position. The window
        // thread has already released any mouse-look capture and hide count.
        let arrow = unsafe { wm::LoadCursorW(std::ptr::null_mut(), wm::IDC_ARROW) };
        if !arrow.is_null() {
            unsafe { wm::SetCursor(arrow) };
        }
    }
}

fn still_at(anchor: &Cell<Option<Anchor>>, current: Option<Anchor>) -> bool {
    if anchor.get() != current {
        anchor.set(None);
    }
    anchor.get().is_some()
}

fn apply_gesture(hwnd: HWND, x: i32, y: i32) {
    // Discard a stale request if focus, input mode or the pointer changed in transit.
    if is_foreground(hwnd)
        && !crate::settings::is_open()
        && super::mnk_enabled()
        && let Some(p) = position()
        && (p.x, p.y) == (x, y)
        && over_client(hwnd, p)
    {
        HIDDEN_AT.set(Some((hwnd as usize, x, y)));
        unsafe { wm::SetCursor(std::ptr::null_mut()) };
    }
}

pub(super) fn hide_client_cursor(hwnd: HWND, message: u32, lparam: isize) -> bool {
    if !super::should_hide_pad_cursor(message, lparam, is_foreground(hwnd)) {
        return false;
    }
    unsafe { wm::SetCursor(std::ptr::null_mut()) };
    true
}

pub(super) fn handle(hwnd: HWND, message: u32, wparam: usize, lparam: isize) -> bool {
    let target = hwnd as usize;
    if message == REFRESH {
        apply_gesture(hwnd, wparam as i32, lparam as i32);
        return true;
    }
    if message == IDLE {
        let Some(p) = position() else { return true };
        // The poll saw the pointer still: hide it unless it moved since, the
        // window lost focus, it is already hidden, or Settings or the
        // full-mouse map want it.
        if (p.x, p.y) != (wparam as i32, lparam as i32)
            || !is_foreground(hwnd)
            || owns_cursor(hwnd)
            || crate::settings::is_open()
            || (crate::mapmouse::is_map_active() && !crate::mapmouse::wheel_only())
            || !pointer_showing()
        {
            return true;
        }
        if over_client(hwnd, p) {
            HIDDEN_AT.set(Some((target, p.x, p.y)));
            unsafe { wm::SetCursor(std::ptr::null_mut()) };
        }
        return true;
    }

    if !owns_cursor(hwnd) {
        return false;
    }
    match message {
        wm::WM_SETCURSOR | wm::WM_MOUSEMOVE => {
            let current = position().map(|p| (target, p.x, p.y));
            let stationary = HIDDEN_AT.with(|anchor| still_at(anchor, current));
            if stationary && message == wm::WM_SETCURSOR && !crate::settings::is_open() {
                return hide_client_cursor(hwnd, message, lparam);
            }
        }
        wm::WM_ACTIVATE if wparam & 0xffff == wm::WA_INACTIVE as usize => HIDDEN_AT.set(None),
        wm::WM_KILLFOCUS
        | wm::WM_DESTROY
        | wm::WM_NCDESTROY
        | wm::WM_LBUTTONDOWN
        | wm::WM_RBUTTONDOWN
        | wm::WM_MBUTTONDOWN
        | wm::WM_XBUTTONDOWN
        | wm::WM_MOUSEWHEEL
        | wm::WM_KEYDOWN
        | wm::WM_SYSKEYDOWN => HIDDEN_AT.set(None),
        _ => {}
    }
    false
}

/// Whether Windows draws a pointer now (not hidden by a capture or by us).
fn pointer_showing() -> bool {
    let mut info = wm::CURSORINFO { cbSize: size_of::<wm::CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: valid output buffer with its size set.
    let got = unsafe { wm::GetCursorInfo(&mut info) } != 0;
    got && info.flags & wm::CURSOR_SHOWING != 0 && !info.hCursor.is_null()
}

/// `HLE_CURSOR_IDLE_SECS`: seconds of a still mouse before the pointer
/// hides; `0`/`off` turns it off. Default 3.
fn idle_secs_from(value: Option<&str>) -> u64 {
    match value.map(str::trim) {
        None | Some("") => 3,
        Some(v) if v.eq_ignore_ascii_case("off") => 0,
        Some(v) => v.parse().unwrap_or(3),
    }
}

fn idle_secs() -> u64 {
    static SECS: OnceLock<u64> = OnceLock::new();
    *SECS.get_or_init(|| idle_secs_from(std::env::var("HLE_CURSOR_IDLE_SECS").ok().as_deref()))
}

/// The poll thread's view of the pointer: where it was and since when.
struct Still {
    at: Option<(i32, i32)>,
    next_post: u64,
}

impl Still {
    /// One poll at `now` (µs): true when the pointer has been still for
    /// `secs` and the window thread should check it (again every `secs`).
    fn step(&mut self, at: Option<(i32, i32)>, now: u64, secs: u64) -> bool {
        let wait = secs.saturating_mul(1_000_000);
        if at.is_none() || at != self.at {
            self.at = at;
            self.next_post = now.saturating_add(wait);
            return false;
        }
        if secs == 0 || now < self.next_post {
            return false;
        }
        self.next_post = now.saturating_add(wait);
        true
    }
}

struct Poll {
    still: Still,
    next_check: u64,
}

static POLL: Mutex<Poll> = Mutex::new(Poll {
    still: Still { at: None, next_post: 0 },
    next_check: 0,
});

/// From the input poll (every few ms): watches the pointer ten times a second.
pub(super) fn idle_poll(target: usize, now: u64) {
    let mut poll = POLL.lock().unwrap_or_else(|e| e.into_inner());
    if now < poll.next_check {
        return;
    }
    poll.next_check = now.saturating_add(100_000);
    let secs = idle_secs();
    let hwnd = target as HWND;
    if secs == 0 || !is_foreground(hwnd) {
        poll.still.at = None;
        return;
    }
    let at = position().map(|p| (p.x, p.y));
    if poll.still.step(at, now, secs) {
        if let Some((x, y)) = at {
            // SAFETY: asynchronous value-only notification to the foreground input window.
            unsafe { wm::PostMessageW(hwnd, IDLE, x as usize, y as isize) };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_still_pointer_is_checked_after_the_idle_seconds_and_again_every_period() {
        let mut still = Still { at: None, next_post: 0 };
        let p = Some((10, 20));
        assert!(!still.step(p, 0, 3));
        assert!(!still.step(p, 2_999_999, 3));
        assert!(still.step(p, 3_000_000, 3));
        assert!(!still.step(p, 4_000_000, 3));
        assert!(still.step(p, 6_000_000, 3));
        // The mouse moves: the count starts again.
        assert!(!still.step(Some((11, 20)), 6_100_000, 3));
        assert!(!still.step(Some((11, 20)), 9_000_000, 3));
        assert!(still.step(Some((11, 20)), 9_100_000, 3));
        // No position, or 0 seconds: never.
        assert!(!still.step(None, 20_000_000, 3));
        let mut off = Still { at: None, next_post: 0 };
        assert!(!off.step(p, 0, 0));
        assert!(!off.step(p, 60_000_000, 0));
    }

    #[test]
    fn idle_seconds_default_to_three_and_zero_or_off_turns_them_off() {
        assert_eq!(idle_secs_from(None), 3);
        assert_eq!(idle_secs_from(Some("")), 3);
        assert_eq!(idle_secs_from(Some(" 5 ")), 5);
        assert_eq!(idle_secs_from(Some("0")), 0);
        assert_eq!(idle_secs_from(Some("OFF")), 0);
        assert_eq!(idle_secs_from(Some("junk")), 3);
    }

    #[test]
    fn a_stationary_refresh_keeps_the_cursor_hidden_until_the_mouse_moves() {
        let start = Some((1, -125, 56));
        let anchor = Cell::new(start);
        assert!(still_at(&anchor, start));
        assert!(still_at(&anchor, start));
        assert!(!still_at(&anchor, Some((1, -124, 56))));
        assert!(!still_at(&anchor, start));
        anchor.set(start);
        assert!(!still_at(&anchor, None));
    }
}
