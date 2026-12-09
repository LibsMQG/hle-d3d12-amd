//! Which device the player used last: the keyboard and mouse, a PlayStation pad, or any other pad
//! (an Xbox pad, or a pad the host does not name: taken as an Xbox one). The button icons follow it
//! (`hle_game::prompts`, `HLE_PROMPTS=auto`), and so does the compact F10 menu's foot.
//!
//! A pad counts when something on it is pressed or held off its rest; the keyboard when a key is
//! down; the mouse when it has moved [`MOUSE_COUNTS`] since another device was used (a nudge of the
//! desk does not take the icons away from a pad).

use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU8, AtomicU32, Ordering};

use super::PADS;

/// The kind of device, as [`last`] gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Device {
    Keys,
    Xbox,
    PlayStation,
}

impl Device {
    const fn code(self) -> u8 {
        match self {
            Self::Keys => 1,
            Self::Xbox => 2,
            Self::PlayStation => 3,
        }
    }

    const fn of(code: u8) -> Option<Self> {
        match code {
            1 => Some(Self::Keys),
            2 => Some(Self::Xbox),
            3 => Some(Self::PlayStation),
            _ => None,
        }
    }
}

/// Mouse movement (raw counts, both axes) that makes the mouse the last device.
pub const MOUSE_COUNTS: i64 = 60;

/// What is known: the device used last, its changes, which slots hold PlayStation pads, the mouse
/// movement since another device was used.
struct Tracker {
    /// 0 until a device is used.
    last: AtomicU8,
    /// Raised at every change of `last`.
    changes: AtomicU32,
    playstation: [AtomicBool; PADS],
    motion: AtomicI64,
}

impl Tracker {
    const fn new() -> Self {
        Self {
            last: AtomicU8::new(0),
            changes: AtomicU32::new(0),
            playstation: [const { AtomicBool::new(false) }; PADS],
            motion: AtomicI64::new(0),
        }
    }

    fn used(&self, device: Device) {
        if device != Device::Keys {
            self.motion.store(0, Ordering::Relaxed);
        }
        if self.last.swap(device.code(), Ordering::Relaxed) != device.code() {
            self.changes.fetch_add(1, Ordering::Relaxed);
            tracing::debug!(?device, "input: last device used");
        }
    }

    fn pad_kind(&self, slot: usize, playstation: bool) {
        if let Some(p) = self.playstation.get(slot) {
            p.store(playstation, Ordering::Relaxed);
        }
    }

    fn pad_pressed(&self, slot: usize) {
        let playstation = self.playstation.get(slot).is_some_and(|p| p.load(Ordering::Relaxed));
        self.used(if playstation { Device::PlayStation } else { Device::Xbox });
    }

    fn mouse_moved(&self, dx: i32, dy: i32) {
        if self.last.load(Ordering::Relaxed) == Device::Keys.code() {
            return;
        }
        let moved = i64::from(dx.unsigned_abs()) + i64::from(dy.unsigned_abs());
        if self.motion.fetch_add(moved, Ordering::Relaxed) + moved >= MOUSE_COUNTS {
            self.used(Device::Keys);
        }
    }

    fn last(&self) -> Option<Device> {
        Device::of(self.last.load(Ordering::Relaxed))
    }
}

static TRACKER: Tracker = Tracker::new();

/// The pad in host slot `slot` is a PlayStation one, or not (an Xbox or any other pad).
pub(super) fn pad_kind(slot: usize, playstation: bool) {
    TRACKER.pad_kind(slot, playstation);
}

/// Whether a host pad's name is a PlayStation pad's (as SDL names them).
pub(super) fn named_playstation(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    ["dualsense", "dualshock", "playstation", "ps5", "ps4", "ps3"].iter().any(|w| name.contains(w))
}

/// Something on the pad in host slot `slot` was pressed.
pub(super) fn pad_pressed(slot: usize) {
    TRACKER.pad_pressed(slot);
}

/// A key is down.
pub(super) fn keys_pressed() {
    TRACKER.used(Device::Keys);
}

/// The mouse moved by (`dx`, `dy`) raw counts.
pub(super) fn mouse_moved(dx: i32, dy: i32) {
    TRACKER.mouse_moved(dx, dy);
}

/// The device used last; `None` before any.
pub fn last() -> Option<Device> {
    TRACKER.last()
}

/// A number that changes whenever [`last`] does.
pub fn changes() -> u32 {
    TRACKER.changes.load(Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_device_follows_what_is_used() {
        let t = Tracker::new();
        assert_eq!(t.last(), None);
        t.pad_kind(1, true);
        t.pad_pressed(1);
        assert_eq!(t.last(), Some(Device::PlayStation));
        // A small mouse nudge keeps the pad's icons; a real move takes them.
        t.mouse_moved(10, -10);
        assert_eq!(t.last(), Some(Device::PlayStation));
        t.mouse_moved(30, 20);
        assert_eq!(t.last(), Some(Device::Keys));
        // Any pad not told PlayStation is an Xbox one.
        t.pad_pressed(0);
        assert_eq!(t.last(), Some(Device::Xbox));
        t.used(Device::Keys);
        t.used(Device::Keys);
        assert_eq!(t.last(), Some(Device::Keys));
        assert_eq!(t.changes.load(Ordering::Relaxed), 4);
    }

    #[test]
    fn playstation_pads_are_told_by_their_name() {
        assert!(named_playstation("PS5 Controller") && named_playstation("DualSense Wireless Controller"));
        assert!(!named_playstation("Xbox Series X Controller") && !named_playstation("Generic USB Joystick"));
    }
}
