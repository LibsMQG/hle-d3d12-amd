//! PC controls (`HLE_PC_CONTROLS=1` or `HLE_KBM_PC=1`, off by default): the
//! mouse turns the stand-in pad's right stick and its buttons press the
//! triggers (or, in a vehicle, aim and fire), the wheel opens the weapon
//! wheel, and the keyboard follows a PC-style layout ([`super::pc_keyboard`]).
//!
//! The mouse is read from the
//! input poll thread (every 8 ms, whatever the title's window thread is
//! doing), by putting the cursor back in the middle of the window and taking
//! how far it went. Mouse look starts with a click into the window (the
//! click presses nothing), or `F2`, `` ` `` / `~` or `F6`; the same keys,
//! `Esc` and `P` stop it. While it is on the cursor is hidden and held
//! inside the window's client area; another window in front, focus lost,
//! minimized, moved or sized, or a real pad connected: it stops and the
//! cursor goes free. Only our own window is read: no hook, no raw input.
//!
//! `F5` switches the W/S keys between on foot and driving; `F` (enter or
//! leave a vehicle) switches them too unless `HLE_AUTO_DRIVE=0`. The
//! window's caption says which layout is on.

use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{LazyLock, Mutex, OnceLock};
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_ESCAPE, VK_F2, VK_F5, VK_F6, VK_LBUTTON, VK_MBUTTON, VK_OEM_3,
    VK_RBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use super::{
    A, B, KeyState, LEFT_SHOULDER, PadState, RIGHT_SHOULDER, RIGHT_STICK, X, Y, lock, merged,
    pc_keyboard,
};

/// Whether the PC controls are on: `HLE_PC_CONTROLS` set and not `0`, or
/// `HLE_KBM_PC` (another name for it) the same.
pub(in crate::modules) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let set = |name: &str| std::env::var_os(name).is_some_and(|v| v != "0" && !v.is_empty());
        let on = set("HLE_PC_CONTROLS") || set("HLE_KBM_PC");
        if on {
            tracing::info!(
                sensitivity = sensitivity(),
                invert_y = invert_y(),
                auto_drive = auto_drive(),
                "PC controls on: click (or F2) for mouse look, Esc frees the cursor, F5 on foot / driving"
            );
        }
        on
    })
}

/// Mouse look speed (`HLE_MOUSE_SENS`, default `2.0`: players found 1
/// slow).
fn sensitivity() -> f32 {
    static SCALE: LazyLock<f32> = LazyLock::new(|| {
        std::env::var("HLE_MOUSE_SENS")
            .ok()
            .and_then(|s| s.trim().parse::<f32>().ok())
            .filter(|v| v.is_finite() && *v > 0.0)
            .unwrap_or(2.0)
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

/// A pad input: a button bit, or a trigger.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Input {
    Button(u32),
    LeftTrigger,
    RightTrigger,
}

impl Input {
    fn press(self, pad: &mut PadState) {
        match self {
            Input::Button(bit) => pad.buttons |= bit,
            Input::LeftTrigger => pad.left_trigger = 1.0,
            Input::RightTrigger => pad.right_trigger = 1.0,
        }
    }

    fn named(name: &str) -> Option<Self> {
        Some(match name.trim().to_ascii_uppercase().as_str() {
            "LB" => Input::Button(LEFT_SHOULDER),
            "RB" => Input::Button(RIGHT_SHOULDER),
            "LT" => Input::LeftTrigger,
            "RT" => Input::RightTrigger,
            "A" => Input::Button(A),
            "B" => Input::Button(B),
            "X" => Input::Button(X),
            "Y" => Input::Button(Y),
            _ => return None,
        })
    }
}

/// What the mouse buttons press in a vehicle: the other button held aims
/// (`HLE_CAR_AIM`, default RB: LB is the weapon wheel), and the primary one
/// fires while aiming (`HLE_CAR_FIRE`, default RT).
fn car_inputs() -> (Input, Input) {
    static INPUTS: LazyLock<(Input, Input)> = LazyLock::new(|| {
        let pick = |name: &str, default: Input| {
            std::env::var(name)
                .ok()
                .and_then(|v| Input::named(&v))
                .unwrap_or(default)
        };
        (
            pick("HLE_CAR_AIM", Input::Button(RIGHT_SHOULDER)),
            pick("HLE_CAR_FIRE", Input::RightTrigger),
        )
    });
    *INPUTS
}

/// Mouse moves (pixels a poll) as a right stick speed, smoothed: the poll
/// runs every 8 ms while the title may draw only a few frames a second, so a
/// flick decays over a 45 ms half-life and the next frame still sees it.
#[derive(Default)]
struct MouseLook {
    vx: f32,
    vy: f32,
}

impl MouseLook {
    const BASE_SENS: f32 = 0.022;
    const HALF_LIFE_SECS: f32 = 0.045;
    const DEADZONE: f32 = 0.015;

    fn reset(&mut self) {
        *self = Self::default();
    }

    fn step(&mut self, dx: i32, dy: i32, dt: Duration, sens: f32, invert_y: bool) -> (f32, f32) {
        let dt = dt.as_secs_f32().clamp(0.001, 0.25);
        let decay = 0.5_f32.powf(dt / Self::HALF_LIFE_SECS);
        let scale = Self::BASE_SENS * sens;
        let y_sign = if invert_y { 1.0 } else { -1.0 };
        self.vx = (self.vx * decay + dx as f32 * scale).clamp(-1.0, 1.0);
        self.vy = (self.vy * decay + dy as f32 * scale * y_sign).clamp(-1.0, 1.0);
        // Only what is left of a past move goes to zero at rest: a one-pixel
        // move at a low sensitivity still counts.
        if dx == 0 && self.vx.abs() < Self::DEADZONE {
            self.vx = 0.0;
        }
        if dy == 0 && self.vy.abs() < Self::DEADZONE {
            self.vy = 0.0;
        }
        (self.vx, self.vy)
    }
}

/// The mouse buttons (bit 0 primary, 1 the other, 2 middle) as pressed for
/// the pad: only a press that began while it counted (mouse look on, or
/// over the client area) does; a button held elsewhere and dragged in, or
/// the click that started mouse look, presses nothing until let go.
#[derive(Default)]
struct MouseButtons {
    seeded: bool,
    prev: u8,
    captured: u8,
}

impl MouseButtons {
    fn reset(&mut self) {
        *self = Self::default();
    }

    fn update(&mut self, down: u8, eligible: bool) -> u8 {
        if !self.seeded {
            *self = Self {
                seeded: true,
                prev: down,
                captured: 0,
            };
            return 0;
        }
        let fresh = down & !self.prev;
        self.captured &= down;
        if eligible {
            self.captured |= fresh;
        }
        self.prev = down;
        self.captured
    }
}

/// When the mouse wheel last turned (ms since `START`, plus one).
static WHEEL_AT: AtomicU64 = AtomicU64::new(0);
/// How long the weapon wheel stays open after the last notch.
const WHEEL_OPEN_MS: u64 = 700;
static START: LazyLock<Instant> = LazyLock::new(Instant::now);

fn since_start_ms() -> u64 {
    START.elapsed().as_millis() as u64 + 1
}

fn wheel_open() -> bool {
    let at = WHEEL_AT.load(Relaxed);
    at != 0 && since_start_ms().saturating_sub(at) < WHEEL_OPEN_MS
}

/// The mouse as pad inputs. On foot the primary button fires (right
/// trigger) and the other aims (left trigger); in a vehicle the triggers
/// are W and S, so the other button aims and the primary one fires while
/// aiming ([`car_inputs`]). The middle button is the right stick's click;
/// the wheel holds the weapon wheel (LB) open.
fn mouse_pad(pressed: u8, right_x: f32, right_y: f32, driving: bool, wheel: bool) -> PadState {
    let mut pad = PadState {
        right_x,
        right_y,
        ..PadState::default()
    };
    let (primary, other) = (pressed & 1 != 0, pressed & 2 != 0);
    if pressed & 4 != 0 {
        pad.buttons |= RIGHT_STICK;
    }
    if wheel {
        pad.buttons |= LEFT_SHOULDER;
    }
    if driving {
        let (aim, fire) = car_inputs();
        if other {
            aim.press(&mut pad);
            if primary {
                fire.press(&mut pad);
            }
        }
    } else {
        pad.left_trigger = f32::from(u8::from(other));
        pad.right_trigger = f32::from(u8::from(primary));
    }
    pad
}

#[derive(Default)]
struct Look {
    /// The title's top-level window (0: none yet).
    window: usize,
    locked: bool,
    just_locked: bool,
    anchor: (i32, i32),
    clip: Option<RECT>,
    last_poll: Option<Instant>,
    look: MouseLook,
    buttons: MouseButtons,
    toggle_was_down: bool,
    click_was_down: bool,
}

static LOOK: LazyLock<Mutex<Look>> = LazyLock::new(|| Mutex::new(Look::default()));
/// `Look::locked`, for the window thread's `WM_SETCURSOR`.
static LOCKED: AtomicBool = AtomicBool::new(false);
/// The cursor was hidden: give the arrow back once mouse look stops.
static HIDDEN: AtomicBool = AtomicBool::new(false);
static DRIVING: AtomicBool = AtomicBool::new(false);

/// Asks the window's thread to set the cursor again now, not at the next
/// mouse move.
fn refresh_cursor(hwnd: HWND) {
    let lparam = wm::HTCLIENT as isize | ((wm::WM_MOUSEMOVE as isize) << 16);
    // SAFETY: an asynchronous post to our own window.
    unsafe {
        wm::PostMessageW(hwnd, wm::WM_SETCURSOR, hwnd as usize, lparam);
    }
}

impl Look {
    fn lock_on(&mut self, hwnd: HWND, why: &'static str) {
        if self.locked {
            return;
        }
        self.locked = true;
        self.just_locked = true;
        self.look.reset();
        self.buttons.reset();
        self.clip = clip_to_client(hwnd);
        LOCKED.store(true, Relaxed);
        refresh_cursor(hwnd);
        tracing::info!("PC controls: mouse look on ({why})");
    }

    fn unlock(&mut self, why: &'static str) {
        self.just_locked = false;
        self.look.reset();
        self.last_poll = None;
        if !self.locked {
            return;
        }
        self.locked = false;
        LOCKED.store(false, Relaxed);
        unclip(self.clip.take());
        if self.window != 0 {
            refresh_cursor(self.window as HWND);
        }
        tracing::info!("PC controls: mouse look off ({why})");
    }

    /// Mouse look off and the buttons forgotten.
    fn disarm(&mut self, why: &'static str) {
        self.unlock(why);
        self.buttons.reset();
        self.toggle_was_down = false;
        self.click_was_down = false;
    }
}

/// The caption's last field for a layout.
fn layout_note(driving: bool) -> &'static str {
    if driving {
        "PC keys: driving, W/S gas and brake (F5: on foot; click: mouse look, Esc: cursor)"
    } else {
        "PC keys: on foot (F5: driving; click: mouse look, Esc: cursor)"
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
    lock(&LOOK).window = hwnd as usize;
    hle_gpu::shell::set_caption_note(layout_note(DRIVING.load(Relaxed)));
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

/// The window's client area on the screen; `None` when it is (nearly) empty.
fn client_on_screen(hwnd: HWND) -> Option<RECT> {
    let mut rect = RECT::default();
    let mut start = POINT::default();
    // SAFETY: a live title window; the rectangle and the points are ours.
    unsafe {
        if wm::GetClientRect(hwnd, &mut rect) == 0 || rect.right < 64 || rect.bottom < 64 {
            return None;
        }
        let mut end = POINT {
            x: rect.right,
            y: rect.bottom,
        };
        if ClientToScreen(hwnd, &mut start) == 0 || ClientToScreen(hwnd, &mut end) == 0 {
            return None;
        }
        Some(RECT {
            left: start.x,
            top: start.y,
            right: end.x,
            bottom: end.y,
        })
    }
}

/// Holds the cursor inside the client area (a fast flick between two polls
/// could otherwise leave the window and click another program).
fn clip_to_client(hwnd: HWND) -> Option<RECT> {
    let bounds = client_on_screen(hwnd)?;
    // SAFETY: a plain rectangle.
    (unsafe { wm::ClipCursor(&bounds) } != 0).then_some(bounds)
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

/// Puts the cursor at `(x, y)` and reads back where it went (fractional DPI
/// scaling may put it a pixel off, which would otherwise read as a move).
fn recenter(x: i32, y: i32) -> Option<(i32, i32)> {
    let mut settled = POINT::default();
    // SAFETY: plain cursor calls; the point is ours.
    unsafe {
        if wm::SetCursorPos(x, y) == 0 || wm::GetCursorPos(&mut settled) == 0 {
            return None;
        }
    }
    Some((settled.x, settled.y))
}

/// The title is ending: the cursor goes free whatever thread asks.
pub(in crate::modules) fn let_go() {
    if !enabled() {
        return;
    }
    lock(&LOOK).disarm("the title ends");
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
    let ours = || lock(&LOOK).window == hwnd as usize;
    let first_press = lp & (1 << 30) == 0;
    match msg {
        wm::WM_MOUSEWHEEL => WHEEL_AT.store(since_start_ms(), Relaxed),
        wm::WM_ACTIVATE if (wp & 0xFFFF) as u32 == wm::WA_INACTIVE && ours() => {
            lock(&LOOK).disarm("window inactive");
        }
        wm::WM_KILLFOCUS | wm::WM_ENTERSIZEMOVE if ours() => lock(&LOOK).disarm("focus lost"),
        wm::WM_ACTIVATEAPP if wp == 0 && ours() => lock(&LOOK).disarm("another program"),
        wm::WM_SIZE if wp == wm::SIZE_MINIMIZED as usize && ours() => {
            lock(&LOOK).disarm("minimized");
        }
        wm::WM_MOVE | wm::WM_SIZE => {
            let mut look = lock(&LOOK);
            if look.locked && look.window == hwnd as usize {
                look.clip = clip_to_client(hwnd).or(look.clip);
            }
        }
        wm::WM_NCDESTROY if ours() => {
            let mut look = lock(&LOOK);
            look.disarm("window gone");
            look.window = 0;
            hle_gpu::shell::set_caption_note("");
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
        // Mouse look's own keys, read by the poll: the title does not see them.
        wm::WM_KEYDOWN | wm::WM_KEYUP if wp == usize::from(VK_F2) || wp == usize::from(VK_F6) => {
            return Some(0);
        }
        wm::WM_SETCURSOR if (lp & 0xFFFF) as u32 == wm::HTCLIENT => {
            if LOCKED.load(Relaxed) && ours() {
                HIDDEN.store(true, Relaxed);
                // SAFETY: no cursor over the client area during mouse look.
                unsafe { wm::SetCursor(null_mut()) };
                return Some(1);
            }
            if HIDDEN.swap(false, Relaxed) {
                // SAFETY: the arrow back on a window of this thread.
                unsafe { wm::SetCursor(wm::LoadCursorW(null_mut(), wm::IDC_ARROW)) };
                return Some(1);
            }
        }
        _ => (),
    }
    None
}

/// The stand-in pad as the keyboard and the mouse make it. `active`: the
/// stand-in pad is the one the title reads (no real pad hides it); when it
/// is not, mouse look stops and the cursor goes free.
pub(super) fn read(keys: &[KeyState], active: bool) -> PadState {
    let driving = DRIVING.load(Relaxed);
    let keyboard = pc_keyboard(keys, driving);
    let mut look = lock(&LOOK);
    if !active {
        look.disarm("a pad is connected");
        return keyboard;
    }
    let window = look.window as HWND;
    // SAFETY: a plain query.
    if window.is_null() || unsafe { wm::GetForegroundWindow() } != window {
        // Another window came in front, maybe before the title's window
        // thread (which may be busy for a while) heard of it.
        look.disarm("another window in front");
        return keyboard;
    }
    // SAFETY: plain key state queries.
    let key_down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) } < 0;

    // F2, ` / ~ (layout-independent: F2, F6) switch mouse look.
    let toggle = key_down(VK_F2) || key_down(VK_F6) || key_down(VK_OEM_3);
    if toggle && !look.toggle_was_down {
        if look.locked {
            look.unlock("F2");
        } else {
            look.lock_on(window, "F2");
        }
    }
    look.toggle_was_down = toggle;
    // Esc or P (the pause menu) frees the cursor: nobody is caught in it.
    if look.locked && (key_down(VK_ESCAPE) || key_down(u16::from(b'P'))) {
        look.unlock("Esc or P");
    }

    let Some(client) = client_on_screen(window) else {
        look.disarm("no client area");
        return keyboard;
    };
    let mut pos = POINT::default();
    // SAFETY: the point is ours.
    if unsafe { wm::GetCursorPos(&mut pos) } == 0 {
        look.disarm("cursor not readable");
        return keyboard;
    }
    let now = Instant::now();
    let dt = look
        .last_poll
        .replace(now)
        .map_or(super::POLL, |t| now.saturating_duration_since(t));

    let (mut right_x, mut right_y) = (0.0, 0.0);
    if look.locked {
        let centre = (
            client.left + (client.right - client.left) / 2,
            client.top + (client.bottom - client.top) / 2,
        );
        // The first poll of mouse look starts from the middle; after that,
        // how far the cursor went from there is the move, and it goes back.
        let first = std::mem::take(&mut look.just_locked);
        let (dx, dy) = if first {
            (0, 0)
        } else {
            (pos.x - look.anchor.0, pos.y - look.anchor.1)
        };
        if first || dx != 0 || dy != 0 {
            match recenter(centre.0, centre.1) {
                Some(anchor) => look.anchor = anchor,
                None => look.unlock("cursor could not be moved"),
            }
        }
        if look.locked {
            (right_x, right_y) = look.look.step(dx, dy, dt, sensitivity(), invert_y());
        }
    }

    let in_client =
        (client.left..client.right).contains(&pos.x) && (client.top..client.bottom).contains(&pos.y);
    let held = mouse_buttons();
    // A click into the window starts mouse look, as in a PC game; that click
    // presses nothing (`lock_on` forgets the buttons).
    let click = held & 1 != 0;
    if click && !look.click_was_down && !look.locked && in_client {
        look.lock_on(window, "click in the window");
    }
    look.click_was_down = click;
    let eligible = look.locked || in_client;
    let pressed = look.buttons.update(held, eligible);
    drop(look);
    merged(
        keyboard,
        mouse_pad(pressed, right_x, right_y, driving, wheel_open()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const POLL: Duration = Duration::from_millis(8);

    #[test]
    fn mouse_buttons_on_foot_and_in_a_vehicle() {
        let foot = mouse_pad(3, 0.4, -0.2, false, false);
        assert_eq!(
            (foot.left_trigger, foot.right_trigger, foot.right_x, foot.right_y),
            (1.0, 1.0, 0.4, -0.2)
        );
        // In a vehicle: the primary button alone does nothing (W is the gas).
        let car = mouse_pad(1, 0.0, 0.0, true, false);
        assert_eq!((car.buttons, car.left_trigger, car.right_trigger), (0, 0.0, 0.0));
        // The other button aims (RB); with the primary one too it fires (RT).
        let aim = mouse_pad(2, 0.0, 0.0, true, false);
        assert_eq!((aim.buttons, aim.right_trigger), (RIGHT_SHOULDER, 0.0));
        let fire = mouse_pad(3 | 4, 0.0, 0.0, true, true);
        assert_eq!(
            (fire.buttons, fire.right_trigger),
            (RIGHT_SHOULDER | RIGHT_STICK | LEFT_SHOULDER, 1.0)
        );
    }

    #[test]
    fn car_inputs_by_name() {
        assert_eq!(Input::named(" lb "), Some(Input::Button(LEFT_SHOULDER)));
        assert_eq!(Input::named("LT"), Some(Input::LeftTrigger));
        assert_eq!(Input::named("bogus"), None);
    }

    #[test]
    fn mouse_look_follows_the_mouse_and_settles() {
        let mut look = MouseLook::default();
        let (rx, ry) = look.step(20, -10, POLL, 1.0, false);
        assert!((0.3..=1.0).contains(&rx), "right pushes +x, got {rx}");
        assert!((0.15..=1.0).contains(&ry), "up (-dy) pushes +y, got {ry}");
        look.reset();
        let (_, ry) = look.step(0, -10, POLL, 1.0, true);
        assert!(ry < -0.15, "invert_y flips y, got {ry}");
        for _ in 0..40 {
            look.step(0, 0, POLL, 1.0, false);
        }
        assert_eq!(look.step(0, 0, POLL, 1.0, false), (0.0, 0.0));
        // One pixel at a low sensitivity still moves.
        assert!(look.step(1, 0, POLL, 0.3, false).0 > 0.0);
    }

    #[test]
    fn a_button_held_elsewhere_presses_nothing_until_pressed_again() {
        let mut b = MouseButtons::default();
        // First reading only seeds.
        assert_eq!(b.update(1, true), 0);
        assert_eq!(b.update(1, true), 0);
        assert_eq!(b.update(0, true), 0);
        // Pressed outside, dragged in.
        assert_eq!(b.update(1, false), 0);
        assert_eq!(b.update(1, true), 0);
        assert_eq!(b.update(0, true), 0);
        // A fresh press inside counts, and keeps counting while held.
        assert_eq!(b.update(5, true), 5);
        assert_eq!(b.update(5, false), 5);
        assert_eq!(b.update(0, false), 0);
    }

    #[test]
    fn the_caption_names_the_layout() {
        assert!(layout_note(false).contains("on foot"));
        assert!(layout_note(true).contains("driving"));
    }
}
