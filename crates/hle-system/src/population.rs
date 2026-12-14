//! How full the title's streets are: the `crowd_density` and `traffic_density` options.
//!
//! The title asks five functions of its own for the multipliers it spawns people and vehicles by
//! (`hle_game::hooks::Population`). Each is detoured (`apps/hle` `hooks.rs` `population`) and its
//! answer multiplied by the option's part of it, so a change counts for whoever is spawned from
//! then on. Left at the title's own the answer is multiplied by 1, which gives the same number
//! back. Never more than the title's own: its pools are sized for that.
//!
//! The functions and the idea come from community work; the code here is ours.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

/// An f32 the detours multiply by, read by them at each call.
#[repr(transparent)]
pub struct Part(AtomicU32);

impl Part {
    const fn whole() -> Self {
        Self(AtomicU32::new(1.0_f32.to_bits()))
    }

    /// The part now.
    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }

    fn set(&self, asked: Option<f64>) {
        let part = asked.filter(|v| v.is_finite()).map_or(1.0, |v| v.clamp(0.0, 1.0) as f32);
        self.0.store(part.to_bits(), Ordering::Relaxed);
    }
}

/// People on foot.
pub static CROWD: Part = Part::whole();
/// Vehicles, driven and parked.
pub static TRAFFIC: Part = Part::whole();

static CROWD_HOOKED: AtomicBool = AtomicBool::new(false);
static TRAFFIC_HOOKED: AtomicBool = AtomicBool::new(false);

/// Whether the detours of each are in place.
pub fn hooked(crowd: bool, traffic: bool) {
    CROWD_HOOKED.store(crowd, Ordering::Relaxed);
    TRAFFIC_HOOKED.store(traffic, Ordering::Relaxed);
}

/// The `crowd_density` option: a part of the title's own, `None` for all of it.
pub fn ask_crowd(part: Option<f64>) {
    CROWD.set(part);
}

/// The `traffic_density` option, as [`ask_crowd`].
pub fn ask_traffic(part: Option<f64>) {
    TRAFFIC.set(part);
}

fn status(hooked: &AtomicBool) -> String {
    if hooked.load(Ordering::Relaxed) {
        String::new()
    } else {
        "Not available with this build of the game.".to_owned()
    }
}

/// The menu's line for the crowd: empty while the option works.
pub fn crowd_status() -> String {
    status(&CROWD_HOOKED)
}

/// The menu's line for the traffic: empty while the option works.
pub fn traffic_status() -> String {
    status(&TRAFFIC_HOOKED)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_never_more_than_the_titles_own() {
        let part = Part::whole();
        assert_eq!(part.get(), 1.0);
        for (asked, is) in [
            (Some(0.5), 0.5),
            (Some(0.0), 0.0),
            (Some(-1.0), 0.0),
            (Some(1.5), 1.0),
            (Some(f64::NAN), 1.0),
            (None, 1.0),
        ] {
            part.set(asked);
            assert_eq!(part.get(), is, "{asked:?}");
        }
    }
}
