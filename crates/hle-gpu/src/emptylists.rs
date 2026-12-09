//! Host lists with nothing for the card left out of their submission
//! (`crate::host::HostList::skippable_after_steps`): the switch,
//! read from `HLE_SKIP_EMPTY_LISTS` at the start and set from the settings
//! menu while the title runs, and how many it left out.

use std::sync::atomic::AtomicU8;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering::Relaxed;

/// 0 not read yet, 1 off, 2 on.
static STATE: AtomicU8 = AtomicU8::new(0);

/// Lists left out a frame at the last report (`crate::allocators::log`), as f64 bits.
static LEFT_OUT: AtomicU64 = AtomicU64::new(0);

/// Whether lists with nothing for the card are left out: the menu's choice,
/// else `HLE_SKIP_EMPTY_LISTS` (anything but `0` is on), else on.
pub(crate) fn on() -> bool {
    match STATE.load(Relaxed) {
        1 => false,
        2 => true,
        _ => {
            let on = from_env(std::env::var("HLE_SKIP_EMPTY_LISTS").ok().as_deref());
            STATE.store(if on { 2 } else { 1 }, Relaxed);
            on
        }
    }
}

fn from_env(value: Option<&str>) -> bool {
    value.is_none_or(|v| v.trim() != "0")
}

/// The settings menu's choice, at once; `None` goes back to the
/// environment's, else on.
pub fn set(on: Option<bool>) {
    STATE.store(
        match on {
            Some(false) => 1,
            Some(true) => 2,
            None => 0,
        },
        Relaxed,
    );
}

/// Notes the lists left out a frame since the last report.
pub(crate) fn note(per_frame: f64) {
    LEFT_OUT.store(per_frame.to_bits(), Relaxed);
}

/// The menu's line: how many it leaves out a frame, once a report counted
/// some; empty while off or before.
pub fn status() -> String {
    let n = f64::from_bits(LEFT_OUT.load(Relaxed));
    if !on() || n <= 0.0 {
        return String::new();
    }
    hle_core::i18n::format("status.skip_empty_lists", &[&format!("{n:.0}")])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_variable_turns_it_off_only_with_0() {
        assert!(from_env(None));
        assert!(from_env(Some("1")));
        assert!(!from_env(Some("0")));
        assert!(!from_env(Some(" 0 ")));
    }
}
