//! PC controls (`HLE_PC_CONTROLS=1`, off by default): the mouse turns the stand-in pad's right stick and
//! its buttons press the triggers or the shoulders, and the keyboard follows a
//! PC-style layout ([`super::pc_keyboard`]).
//!
//! Only our own window is listened to. Raw mouse input is registered to
//! follow the keyboard focus (no hook, nothing read while another program is
//! in front), and the cursor is held inside the title window's client area
//! only while that window is in front. Focus lost, minimized, moved or sized,
//! `Esc` or `F6`: the cursor is given back; a click into the window (or `F6`
//! again) takes it. `F5` switches the W/S keys between on foot and driving;
//! `F` (enter or leave a vehicle) switches them too unless
//! `HLE_AUTO_DRIVE=0`. The window's caption says which layout is on.

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_F5, VK_F6, VK_LBUTTON, VK_MBUTTON, VK_RBUTTON,
};
use windows_sys::Win32::UI::Input::{
    GetRawInputData, MOUSE_MOVE_ABSOLUTE, MOUSE_VIRTUAL_DESKTOP, RAWINPUT, RAWINPUTDEVICE,
    RAWINPUTHEADER, RAWMOUSE, RID_INPUT, RIM_TYPEMOUSE, RegisterRawInputDevices,
};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::{
    KeyState, LEFT_SHOULDER, PadState, RIGHT_SHOULDER, RIGHT_STICK, lock, merged, pc_keyboard,
};

/// Whether the PC controls are on: `HLE_PC_CONTROLS` set and not `0`.
pub(in crate::modules) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("HLE_PC_CONTROLS").is_some_and(|v| v != "0");
        if on {
            tracing::info!(
                sensitivity = sensitivity(),
                invert_y = invert_y(),
                auto_drive = auto_drive(),
                "PC controls on: mouse look, PC keys (F5 on foot / driving, F6 mouse)"
            );
        }
        on
    })
}

/// Mouse look speed (`HLE_MOUSE_SENS`, default `1.0`).
fn sensitivity() -> f32 {
    static SCALE: LazyLock<f32> = LazyLock::new(|| {
        std::env::var("HLE_MOUSE_SENS")
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(1.0)
    });
    *SCALE
}

/// Vertical mouse look the other way round (`HLE_MOUSE_INVERT_Y=1`).
fn invert_y() -> bool {
    static INVERT: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("HLE_MOUSE_INVERT_Y").is_some_and(|v| v != "0"));
    *INVERT
}

/// Whether `F` (enter or leave a vehicle) also switches the W/S layout
/// between on foot and driving: on unless `HLE_AUTO_DRIVE=0`.
fn auto_drive() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| !std::env::var("HLE_AUTO_DRIVE").is_ok_and(|v| v.trim() == "0"))
}

/// Mouse counts a second that push the stick all the way.
const FULL_SPEED: f32 = 1300.0;
/// How quickly the stick follows a change of the mouse's speed (seconds).
const SMOOTHING: f32 = 0.022;
/// The least time a stopped mouse keeps the stick where it was.
const HOLD_MIN: f32 = 0.040;
/// A longer pause between counts is a mouse at rest, not counts read late.
const IDLE: f32 = 0.250;
/// The input poll's own period, the first guess of how often counts come.
const POLL_S: f32 = 0.008;

/// Raw mouse counts as a stick position. The title reads the stick once a
/// frame. The counts come when the title's window thread reads its messages,
/// which may also be once a frame, all at once (the thread is busy in
/// between): so counts are spread over the time since the counts before
/// (how often they come is learnt while the mouse moves), and the stick
/// keeps that speed for as long as the next counts may take. A mouse
/// stopped for one and a half of those intervals (at least `HOLD_MIN`)
/// leaves the stick at rest.
#[derive(Default)]
struct Motion {
    pending: [f32; 2],
    /// When the newest counts in `pending` came.
    came: Option<Instant>,
    /// Stick units (1 = all the way), before the curve.
    velocity: [f32; 2],
    sampled: Option<Instant>,
    /// When the newest counts taken came.
    taken: Option<Instant>,
    /// Seconds between counts taken, learnt; 0 until then.
    interval: f32,
}

impl Motion {
    fn add(&mut self, dx: f32, dy: f32, now: Instant) {
        if dx != 0.0 || dy != 0.0 {
            self.pending[0] += dx;
            self.pending[1] -= dy;
            self.came = Some(now);
        }
    }

    fn stick(&mut self, now: Instant, sens: f32, invert: bool) -> [f32; 2] {
        let secs = |later: Instant, earlier: Instant| later.duration_since(earlier).as_secs_f32();
        let dt = self
            .sampled
            .replace(now)
            .map_or(POLL_S, |t| secs(now, t))
            .clamp(0.001, 0.060);
        let mut deltas = std::mem::take(&mut self.pending);
        if invert {
            deltas[1] = -deltas[1];
        }
        let interval = if self.interval > 0.0 { self.interval } else { POLL_S };
        if let Some(came) = self.came.take() {
            let span = match self.taken.map(|t| secs(came, t)) {
                Some(gap) if gap < IDLE => {
                    // A gap far shorter than usual is the rest of counts
                    // read in one go, which a poll came in the middle of.
                    if gap >= 0.5 * interval {
                        self.interval = if self.interval > 0.0 {
                            self.interval + 0.25 * (gap - self.interval)
                        } else {
                            gap
                        };
                    }
                    gap.max(0.5 * interval).max(0.001)
                }
                // The first counts after a rest: over the usual interval.
                _ => interval,
            };
            self.taken = Some(came);
            let blend = 1.0 - (-span / SMOOTHING).exp();
            for (v, delta) in self.velocity.iter_mut().zip(deltas) {
                *v += blend * (delta * sens / (span * FULL_SPEED) - *v);
            }
        } else {
            let quiet = self.taken.map_or(f32::INFINITY, |t| secs(now, t));
            if quiet >= (1.5 * interval).max(HOLD_MIN) {
                self.velocity = [0.0; 2];
                return self.velocity;
            }
            if quiet > 1.25 * interval {
                // No counts when they were due: the mouse is slowing down.
                let blend = 1.0 - (-dt / SMOOTHING).exp();
                for v in &mut self.velocity {
                    *v -= blend * *v;
                }
            }
        }
        let [x, y] = self.velocity;
        let len = x.hypot(y);
        if len < 0.012 {
            return [0.0; 2];
        }
        // Small movements get enough of the stick to pass the title's dead zone.
        let gain = (0.19 + 0.81 * len.min(1.0)) / len;
        [x * gain, y * gain]
    }
}

/// How the counts reached us, for the log (every 10 s while the mouse moves).
struct Arrivals {
    since: Instant,
    packets: u32,
    polls: u32,
}

#[derive(Default)]
struct Capture {
    /// The window that holds the cursor (0: none).
    window: usize,
    clip: Option<RECT>,
    motion: Motion,
    absolute: Option<(usize, i32, i32)>,
    /// Buttons held when the cursor was taken: left out until let go.
    blocked: u8,
}

static CAPTURE: LazyLock<Mutex<Capture>> = LazyLock::new(|| Mutex::new(Capture::default()));
static ARRIVALS: LazyLock<Mutex<Arrivals>> = LazyLock::new(|| {
    Mutex::new(Arrivals {
        since: Instant::now(),
        packets: 0,
        polls: 0,
    })
});
static DRIVING: AtomicBool = AtomicBool::new(false);
static WANTED: AtomicBool = AtomicBool::new(true);
static RAW: OnceLock<bool> = OnceLock::new();

/// The caption's last field for a layout.
fn layout_note(driving: bool) -> &'static str {
    if driving {
        "PC keys: driving, W/S gas and brake (F5: on foot, F6: mouse)"
    } else {
        "PC keys: on foot (F5: driving, F6: mouse)"
    }
}

/// Switches the W/S layout; `why` goes to the log.
fn set_layout(driving: bool, why: &'static str) {
    DRIVING.store(driving, Relaxed);
    hle_gpu::shell::set_caption_note(layout_note(driving));
    tracing::info!(driving, "PC controls: layout switched by {why}");
}

/// Called for each window the title makes: a top-level one is listened to.
pub(in crate::modules) fn install(hwnd: HWND) {
    if !enabled() || hwnd.is_null() {
        return;
    }
    // SAFETY: a window the title just made.
    if unsafe { wm::GetAncestor(hwnd, wm::GA_ROOT) } != hwnd {
        return;
    }
    RAW.get_or_init(|| {
        // Delivered to whichever window has the keyboard focus, only while
        // it is in front; the title and the system keep their own messages.
        let mouse = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 2,
            dwFlags: 0,
            hwndTarget: null_mut(),
        };
        // SAFETY: one device of the size given.
        let ok =
            unsafe { RegisterRawInputDevices(&mouse, 1, size_of::<RAWINPUTDEVICE>() as u32) } != 0;
        if !ok {
            tracing::warn!("PC controls: raw mouse input could not be registered; keyboard only");
        }
        ok
    });
    hle_gpu::shell::set_caption_note(layout_note(DRIVING.load(Relaxed)));
    acquire(hwnd);
}

/// Mouse buttons held: bit 0 the primary one, bit 1 the other, bit 2 the middle.
fn mouse_buttons() -> u8 {
    // SAFETY: plain queries of the buttons' state.
    unsafe {
        let (mut primary, mut secondary) = (
            GetAsyncKeyState(VK_LBUTTON.into()) < 0,
            GetAsyncKeyState(VK_RBUTTON.into()) < 0,
        );
        // The key state is of the buttons themselves, not of their roles.
        if wm::GetSystemMetrics(wm::SM_SWAPBUTTON) != 0 {
            std::mem::swap(&mut primary, &mut secondary);
        }
        u8::from(primary)
            | (u8::from(secondary) << 1)
            | (u8::from(GetAsyncKeyState(VK_MBUTTON.into()) < 0) << 2)
    }
}

fn clip_to_client(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    let mut start = POINT::default();
    // SAFETY: a live title window; the rectangle and the points are ours.
    unsafe {
        if wm::GetClientRect(hwnd, &mut rect) == 0 || rect.right <= 1 || rect.bottom <= 1 {
            return None;
        }
        let mut end = POINT {
            x: rect.right,
            y: rect.bottom,
        };
        if ClientToScreen(hwnd, &mut start) == 0 || ClientToScreen(hwnd, &mut end) == 0 {
            return None;
        }
        let bounds = RECT {
            left: start.x,
            top: start.y,
            right: end.x,
            bottom: end.y,
        };
        (wm::ClipCursor(&bounds) != 0).then_some(bounds)
    }
}

/// Lets the cursor go if the clip is still ours: a program brought to the
/// front may have set its own.
fn unclip(clip: Option<RECT>) {
    let Some(ours) = clip else { return };
    let mut current = RECT::default();
    // SAFETY: the rectangle is ours; the clip is the whole desktop's.
    unsafe {
        if wm::GetClipCursor(&mut current) != 0
            && (current.left, current.top, current.right, current.bottom)
                == (ours.left, ours.top, ours.right, ours.bottom)
        {
            wm::ClipCursor(null());
        }
    }
}

fn acquire(hwnd: HWND) {
    if !WANTED.load(Relaxed) || RAW.get() != Some(&true) {
        return;
    }
    // SAFETY: plain queries of the window in front and of ours.
    if unsafe {
        wm::GetForegroundWindow() != hwnd
            || wm::GetAncestor(hwnd, wm::GA_ROOT) != hwnd
            || wm::IsIconic(hwnd) != 0
    } {
        return;
    }
    let mut state = lock(&CAPTURE);
    if state.window == hwnd as usize {
        return;
    }
    let Some(clip) = clip_to_client(hwnd) else {
        return;
    };
    *state = Capture {
        window: hwnd as usize,
        clip: Some(clip),
        blocked: mouse_buttons(),
        ..Capture::default()
    };
    // SAFETY: hides the cursor while it is over the window (WM_SETCURSOR).
    unsafe {
        wm::SetCursor(null_mut());
    }
    tracing::debug!("PC controls: cursor taken");
}

fn release(hwnd: HWND) {
    let mut state = lock(&CAPTURE);
    if hwnd.is_null() || state.window != hwnd as usize {
        return;
    }
    unclip(state.clip);
    *state = Capture::default();
    // SAFETY: the arrow back on a window of this thread.
    unsafe {
        if wm::GetForegroundWindow() == hwnd {
            wm::SetCursor(wm::LoadCursorW(null_mut(), wm::IDC_ARROW));
        }
    }
    tracing::debug!("PC controls: cursor given back");
}

/// The title is ending: the cursor goes free whatever thread asks.
pub(in crate::modules) fn let_go() {
    if !enabled() {
        return;
    }
    let mut state = lock(&CAPTURE);
    unclip(state.clip);
    *state = Capture::default();
}

fn raw_motion(hwnd: HWND, handle: LPARAM) -> bool {
    let mut state = lock(&CAPTURE);
    if state.window != hwnd as usize {
        return false;
    }
    let mut packet = RAWINPUT::default();
    let mut size = size_of::<RAWINPUT>() as u32;
    // SAFETY: WM_INPUT gave the handle; the packet is a buffer of that size.
    let read = unsafe {
        GetRawInputData(
            handle as _,
            RID_INPUT,
            (&raw mut packet).cast(),
            &mut size,
            size_of::<RAWINPUTHEADER>() as u32,
        )
    };
    if read == u32::MAX
        || read < (size_of::<RAWINPUTHEADER>() + size_of::<RAWMOUSE>()) as u32
        || packet.header.dwType != RIM_TYPEMOUSE
    {
        return false;
    }
    // SAFETY: the header says it is a mouse's.
    let mouse = unsafe { packet.data.mouse };
    let (x, y) = (mouse.lLastX, mouse.lLastY);
    let (dx, dy) = if mouse.usFlags & MOUSE_MOVE_ABSOLUTE == 0 {
        state.absolute = None;
        (x as f32, y as f32)
    } else {
        // Tablets and remote desktops report places (0 to 65535), not moves.
        let device = packet.header.hDevice as usize;
        let last = state.absolute.replace((device, x, y));
        let Some((previous, px, py)) = last else {
            return true;
        };
        if previous != device {
            return true;
        }
        let (w, h) = if mouse.usFlags & MOUSE_VIRTUAL_DESKTOP != 0 {
            (wm::SM_CXVIRTUALSCREEN, wm::SM_CYVIRTUALSCREEN)
        } else {
            (wm::SM_CXSCREEN, wm::SM_CYSCREEN)
        };
        // SAFETY: plain queries of the desktop's size.
        unsafe {
            (
                (x - px) as f32 * wm::GetSystemMetrics(w) as f32 / 65535.0,
                (y - py) as f32 * wm::GetSystemMetrics(h) as f32 / 65535.0,
            )
        }
    };
    state.motion.add(dx, dy, Instant::now());
    drop(state);
    lock(&ARRIVALS).packets += 1;
    true
}

/// Our part of the title window's procedure: `Some` when a message was
/// handled here and the title's procedure is not to see it.
pub(in crate::modules) fn window_message(
    hwnd: HWND,
    msg: u32,
    wp: WPARAM,
    lp: LPARAM,
) -> Option<LRESULT> {
    if !enabled() {
        return None;
    }
    let first_press = lp & (1 << 30) == 0;
    match msg {
        wm::WM_INPUT if raw_motion(hwnd, lp) => {
            // SAFETY: the system's clean-up of foreground raw input.
            return Some(unsafe { wm::DefWindowProcW(hwnd, msg, wp, lp) });
        }
        wm::WM_SETFOCUS | wm::WM_EXITSIZEMOVE => acquire(hwnd),
        wm::WM_ACTIVATE if (wp & 0xFFFF) as u32 != wm::WA_INACTIVE => acquire(hwnd),
        wm::WM_ACTIVATE | wm::WM_KILLFOCUS | wm::WM_ENTERSIZEMOVE => release(hwnd),
        wm::WM_ACTIVATEAPP if wp == 0 => release(hwnd),
        wm::WM_LBUTTONDOWN | wm::WM_RBUTTONDOWN => {
            // A click takes the cursor back (the click itself presses nothing).
            WANTED.store(true, Relaxed);
            acquire(hwnd);
        }
        wm::WM_NCDESTROY => {
            release(hwnd);
            hle_gpu::shell::set_caption_note("");
        }
        wm::WM_SIZE if wp == wm::SIZE_MINIMIZED as usize => release(hwnd),
        wm::WM_MOVE | wm::WM_SIZE => {
            let mut state = lock(&CAPTURE);
            if state.window == hwnd as usize {
                state.clip = clip_to_client(hwnd).or(state.clip);
            }
        }
        wm::WM_KEYDOWN if wp == 0x1B && first_press => {
            // Esc: the title pauses (it sees the key), and the cursor is
            // given back until a click or F6.
            if WANTED.swap(false, Relaxed) {
                release(hwnd);
                tracing::info!("PC controls: cursor given back on Esc");
            }
        }
        wm::WM_KEYDOWN if wp == usize::from(b'F') && first_press && auto_drive() => {
            // F enters or leaves a vehicle: W/S follow (gas and brake in a
            // vehicle, the stick on foot). The title still gets F; F5 puts
            // the layout right if F was pressed with no vehicle near.
            set_layout(!DRIVING.load(Relaxed), "F (enter or leave a vehicle)");
        }
        wm::WM_KEYDOWN if wp == usize::from(VK_F5) => {
            if first_press {
                set_layout(!DRIVING.load(Relaxed), "F5");
            }
            return Some(0);
        }
        wm::WM_KEYDOWN if wp == usize::from(VK_F6) => {
            if first_press {
                let wanted = !WANTED.fetch_xor(true, Relaxed);
                if wanted {
                    acquire(hwnd);
                } else {
                    release(hwnd);
                }
                tracing::info!(wanted, "PC controls: mouse look switched by F6");
            }
            return Some(0);
        }
        wm::WM_SETCURSOR
            if (lp & 0xFFFF) as u32 == wm::HTCLIENT && lock(&CAPTURE).window == hwnd as usize =>
        {
            // SAFETY: no cursor over the client area while it is held.
            unsafe {
                wm::SetCursor(null_mut());
            }
            return Some(1);
        }
        _ => (),
    }
    None
}

/// The mouse buttons as pad inputs: the primary button fires (right
/// trigger) and the other aims (left trigger) on foot; in a vehicle they
/// are the shoulders (the triggers are W and S). The middle one is the
/// right stick's click.
fn mouse_pad(pressed: u8, right_x: f32, right_y: f32, driving: bool) -> PadState {
    let mut pad = PadState {
        right_x,
        right_y,
        ..PadState::default()
    };
    if pressed & 4 != 0 {
        pad.buttons |= RIGHT_STICK;
    }
    if driving {
        if pressed & 1 != 0 {
            pad.buttons |= LEFT_SHOULDER;
        }
        if pressed & 2 != 0 {
            pad.buttons |= RIGHT_SHOULDER;
        }
    } else {
        pad.left_trigger = f32::from((pressed >> 1) & 1);
        pad.right_trigger = f32::from(pressed & 1);
    }
    pad
}

/// The stand-in pad as the keyboard and the mouse make it; the mouse only
/// while the window that holds the cursor is in front.
pub(super) fn read(keys: &[KeyState]) -> PadState {
    let driving = DRIVING.load(Relaxed);
    let keyboard = pc_keyboard(keys, driving);
    let mut state = lock(&CAPTURE);
    let window = state.window as HWND;
    if window.is_null() {
        return keyboard;
    }
    // SAFETY: a plain query.
    if unsafe { wm::GetForegroundWindow() } != window {
        // Another window came in front before the title's window thread
        // (which may be busy for a while) heard of it: the cursor is given
        // back from here. Its activation takes it again.
        unclip(state.clip);
        *state = Capture::default();
        return keyboard;
    }
    let held = mouse_buttons();
    state.blocked &= held;
    let pressed = held & !state.blocked;
    let moving = state.motion.came.is_some();
    let [right_x, right_y] = state.motion.stick(Instant::now(), sensitivity(), invert_y());
    let interval = state.motion.interval;
    drop(state);
    log_arrivals(moving, interval);
    merged(keyboard, mouse_pad(pressed, right_x, right_y, driving))
}

/// Every 10 s while the mouse moves: how many packets came, in how many
/// polls, and how often counts came (the title's window thread hands them
/// on when it reads its messages; a long interval means they come in bursts).
fn log_arrivals(moving: bool, interval: f32) {
    let mut arrivals = lock(&ARRIVALS);
    arrivals.polls += u32::from(moving);
    if arrivals.since.elapsed() < Duration::from_secs(10) {
        return;
    }
    if arrivals.packets > 0 {
        tracing::info!(
            packets = arrivals.packets,
            polls = arrivals.polls,
            "PC controls: mouse counts in the last 10 s, coming every {:.1} ms",
            interval * 1000.0
        );
    }
    *arrivals = Arrivals {
        since: Instant::now(),
        packets: 0,
        polls: 0,
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_mouse_buttons_work_together_in_both_layouts() {
        let foot = mouse_pad(3, 0.4, -0.2, false);
        assert_eq!(
            (
                foot.left_trigger,
                foot.right_trigger,
                foot.right_x,
                foot.right_y
            ),
            (1.0, 1.0, 0.4, -0.2)
        );
        let car = mouse_pad(7, 0.0, 0.0, true);
        assert_eq!(
            (car.buttons, car.left_trigger, car.right_trigger),
            (LEFT_SHOULDER | RIGHT_SHOULDER | RIGHT_STICK, 0.0, 0.0)
        );
    }

    #[test]
    fn raw_motion_turns_right_and_up_then_stops_and_supports_invert_y() {
        let t = Instant::now();
        let mut m = Motion::default();
        m.add(2.0, -3.0, t);
        let [x, y] = m.stick(t, 1.0, false);
        assert!(x > 0.0 && y > x && x.hypot(y) <= 1.00001);
        assert_eq!(m.stick(t + Duration::from_millis(65), 1.0, false), [0.0; 2]);

        let mut inv = Motion::default();
        inv.add(0.0, -4.0, t);
        let [_, y_inv] = inv.stick(t, 2.0, true);
        assert!(y_inv < 0.0, "invert_y should flip dy polarity, got {y_inv}");

        m.add(-900.0, 900.0, t + Duration::from_millis(73));
        let [x, y] = m.stick(t + Duration::from_millis(73), 1.0, false);
        assert!(x < 0.0 && y < 0.0 && (x.hypot(y) - 1.0).abs() < 0.00001);
    }

    /// Polls every 8 ms over `until` ms, with `counts(ms)` coming at `ms`
    /// (checked every millisecond); the stick's x at each poll.
    fn polled(until: u64, counts: impl Fn(u64) -> f32) -> Vec<(u64, f32)> {
        let t = Instant::now();
        let mut m = Motion::default();
        let mut out = Vec::new();
        for ms in 0..=until {
            let at = t + Duration::from_millis(ms);
            m.add(counts(ms), 0.0, at);
            if ms % 8 == 0 {
                out.push((ms, m.stick(at, 1.0, false)[0]));
            }
        }
        out
    }

    #[test]
    fn counts_read_once_a_frame_keep_the_stick_steady_between_frames() {
        // Half speed (650 counts a second) read in bursts every 60 ms, as a
        // title window thread busy with its frames hands them on.
        let sticks = polled(800, |ms| if ms % 60 == 0 && ms <= 540 { 39.0 } else { 0.0 });
        let between: Vec<f32> = sticks
            .iter()
            .filter(|(ms, _)| (184..=540).contains(ms))
            .map(|&(_, x)| x)
            .collect();
        let (low, high) = between
            .iter()
            .fold((f32::MAX, f32::MIN), |(l, h), &x| (l.min(x), h.max(x)));
        assert!(low > 0.5 && high - low < 0.05, "{low}..{high}");
        // Stopped after the last burst: at rest within one and a half intervals.
        assert!(sticks.iter().filter(|(ms, _)| *ms >= 640).all(|&(_, x)| x == 0.0));
    }

    #[test]
    fn counts_read_at_once_follow_the_mouse_and_stop_with_it() {
        // 1250 counts a second, a packet every 4 ms, until 400 ms.
        let sticks = polled(600, |ms| if ms % 4 == 0 && ms <= 400 { 5.0 } else { 0.0 });
        assert!(
            sticks
                .iter()
                .filter(|(ms, _)| (100..=400).contains(ms))
                .all(|&(_, x)| x > 0.9)
        );
        assert!(sticks.iter().filter(|(ms, _)| *ms >= 448).all(|&(_, x)| x == 0.0));
    }

    #[test]
    fn the_caption_names_the_layout() {
        assert!(layout_note(false).contains("on foot"));
        assert!(layout_note(true).contains("driving"));
    }
}
