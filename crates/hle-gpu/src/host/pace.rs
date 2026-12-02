//! Even presents (`HLE_PRESENT_PACE=1`, off by default; a community change):
//! the host's Present waits until 92 % of the recent mean time between
//! presents has passed. Nothing is held while that mean is under 20 ms
//! (videos, loading screens, menus, our light frames), nor for longer than
//! 15 ms at a time.
//!
//! The world's frames come in uneven pairs: in nine of our runs of
//! 2026-12-01/02 (frame log, frames of 40-200 ms medians) 84-94 % of them
//! were a short one between two long ones or the other way round (31 then
//! 45-65 ms, over and over), the mean change from one frame to the next 22
//! to 58 ms for medians of 42 to 65 ms. Nothing evens them today: the
//! title's frame waits end at once for a frame longer than its tick
//! (`crate::frame`), and its own limiter holds frames only to its 33.3 ms
//! (`hle_system`'s `fpslimit`). Where the change comes from, the pairs were
//! 25 and 50 ms; a tester of it (RX 7900 XTX, Ryzen 9 5950X, with two other
//! switches of it on) saw the median frame go from 72.5 to 73.7 ms, the 95th
//! percentile from 89 to 82 ms and the worst 1 % low over 5 s from 381 to
//! 253 ms: smoother, not faster.
//!
//! The wait is on the thread that presents: our submit thread when it
//! prepares the submissions (`HLE_THIN=1` or `HLE_ASYNC_SUBMIT=1`; the
//! title's threads then wait for it only through its line, "at presents" in
//! its frame-rate line), else the title's render thread in its present call
//! (the frame log's "copy and show", not its "paced", which are the title's
//! frame waits). Light frames (`HLE_FPS`) are held to their 1/N s by those
//! waits, under 20 ms at 60: not held here. A present that
//! `HLE_PRESENT_SKIP` leaves out is not paced. Diagnostics:
//! `HLE_AB=<s>,HLE_PRESENT_PACE` turns it on and off while the title runs;
//! the mean is kept in the phases without it too.

use std::sync::Mutex;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

/// A present waits until this share of the recent mean interval has passed.
const SHARE: f64 = 0.92;
/// The newest interval's weight in the mean.
const WEIGHT: f64 = 0.1;
/// Nothing is held while the mean is under this many milliseconds.
const FROM_MS: f64 = 20.0;
/// The longest hold, in milliseconds.
const MOST_MS: f64 = 15.0;
/// The mean before any interval was seen, in milliseconds.
const FIRST_MS: f64 = 33.3;
/// Intervals outside these milliseconds leave the mean as it was (a stall,
/// the window hidden).
const KEPT_MS: std::ops::RangeInclusive<f64> = 5.0..=100.0;

/// How the switch is set, read once.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    /// Unset: presents as before, nothing kept.
    Off,
    On,
    /// In the in-run A/B, as that bit is.
    #[cfg_attr(not(feature = "diagnostics"), allow(dead_code))]
    Ab(u32),
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| {
        #[cfg(feature = "diagnostics")]
        if let Some(bit) = crate::ab::bit("HLE_PRESENT_PACE") {
            tracing::info!(
                "even presents (HLE_PRESENT_PACE) on and off while the title runs (HLE_AB): the host's Present waits for \
                 {:.0} % of the recent mean time between presents in the phases with it",
                SHARE * 100.0
            );
            return Mode::Ab(bit);
        }
        if std::env::var_os("HLE_PRESENT_PACE").is_some_and(|v| v == "1") {
            tracing::info!(
                "even presents (HLE_PRESENT_PACE=1): the host's Present waits for {:.0} % of the recent mean time between \
                 presents, at most {MOST_MS:.0} ms, none while that mean is under {FROM_MS:.0} ms",
                SHARE * 100.0
            );
            Mode::On
        } else {
            Mode::Off
        }
    })
}

fn on_now(mode: Mode) -> bool {
    match mode {
        Mode::Off => false,
        Mode::On => true,
        #[cfg(feature = "diagnostics")]
        Mode::Ab(bit) => crate::ab::on(bit),
        #[cfg(not(feature = "diagnostics"))]
        Mode::Ab(_) => false,
    }
}

/// How long a present `since_ms` after the one before waits, the recent
/// mean interval being `mean_ms` (milliseconds).
fn hold_ms(since_ms: f64, mean_ms: f64) -> f64 {
    let target = mean_ms * SHARE;
    if mean_ms >= FROM_MS && since_ms < target {
        (target - since_ms).min(MOST_MS)
    } else {
        0.0
    }
}

/// The mean after an interval of `interval_ms`.
fn next_mean(mean_ms: f64, interval_ms: f64) -> f64 {
    if KEPT_MS.contains(&interval_ms) {
        mean_ms * (1.0 - WEIGHT) + interval_ms * WEIGHT
    } else {
        mean_ms
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1e3
}

/// The last present and the recent mean interval.
#[derive(Clone, Copy, Debug)]
struct Pace {
    last: Instant,
    mean_ms: f64,
    /// The interval before, for the change from one to the next.
    interval_ms: f64,
}

impl Pace {
    fn first(now: Instant) -> Self {
        Pace { last: now, mean_ms: FIRST_MS, interval_ms: 0.0 }
    }

    /// How long a present at `now` waits.
    fn hold(&self, now: Instant) -> Duration {
        Duration::from_secs_f64(hold_ms(ms(now.saturating_duration_since(self.last)), self.mean_ms) / 1e3)
    }

    /// A present was made at `end`; the interval it closed.
    fn shown(&mut self, end: Instant) -> f64 {
        let interval = ms(end.saturating_duration_since(self.last));
        self.mean_ms = next_mean(self.mean_ms, interval);
        self.last = end;
        interval
    }
}

static PACE: Mutex<Option<Pace>> = Mutex::new(None);

/// Since the last line: presents with the switch on, of them held, the
/// microseconds held, holds at the longest; presents closing an interval
/// and the sum of the changes from the interval before (microseconds), and
/// intervals over 50 ms.
static COUNTS: [AtomicU64; 7] = [const { AtomicU64::new(0) }; 7];
const PRESENTS: usize = 0;
const HELD: usize = 1;
const HELD_US: usize = 2;
const LONGEST: usize = 3;
const INTERVALS: usize = 4;
const CHANGE_US: usize = 5;
const OVER_50: usize = 6;

/// Right before the host's Present: waits as the switch asks.
pub(super) fn before_present() {
    let mode = mode();
    if mode == Mode::Off {
        return;
    }
    let on = on_now(mode);
    let mut pace = PACE.lock().unwrap_or_else(|e| e.into_inner());
    let now = Instant::now();
    let Some(p) = pace.as_mut() else {
        *pace = Some(Pace::first(now));
        return;
    };
    let hold = if on { p.hold(now) } else { Duration::ZERO };
    let end = if hold.is_zero() {
        now
    } else {
        let _held = crate::timeline::span("an even present waits (HLE_PRESENT_PACE)");
        std::thread::sleep(hold);
        Instant::now()
    };
    let before = p.interval_ms;
    let interval = p.shown(end);
    p.interval_ms = interval;
    if on {
        COUNTS[PRESENTS].fetch_add(1, Relaxed);
        if !hold.is_zero() {
            COUNTS[HELD].fetch_add(1, Relaxed);
            COUNTS[HELD_US].fetch_add(end.saturating_duration_since(now).as_micros() as u64, Relaxed);
            if hold >= Duration::from_secs_f64(MOST_MS / 1e3) {
                COUNTS[LONGEST].fetch_add(1, Relaxed);
            }
        }
    }
    if before > 0.0 {
        COUNTS[INTERVALS].fetch_add(1, Relaxed);
        COUNTS[CHANGE_US].fetch_add(((interval - before).abs() * 1e3) as u64, Relaxed);
    }
    if interval > 50.0 {
        COUNTS[OVER_50].fetch_add(1, Relaxed);
    }
}

/// For the frame-rate line (every five seconds), with the switch set.
pub(super) fn line() {
    let mode = mode();
    if mode == Mode::Off {
        return;
    }
    let [presents, held, held_us, longest, intervals, change_us, over_50] =
        std::array::from_fn(|i| COUNTS[i].swap(0, Relaxed) as f64);
    let mean = PACE.lock().unwrap_or_else(|e| e.into_inner()).map_or(FIRST_MS, |p| p.mean_ms);
    tracing::info!(
        "even presents (HLE_PRESENT_PACE{}) since the last line: {presents:.0} presents paced, {held:.0} of them held \
         {:.1} ms each ({:.0} ms in all), {longest:.0} for the longest {MOST_MS:.0} ms; host presents: the mean change from \
         one interval to the next {:.1} ms, {over_50:.0} intervals over 50 ms; the recent mean interval {mean:.1} ms",
        if matches!(mode, Mode::Ab(_)) { ", in-run A/B" } else { "=1" },
        held_us / 1e3 / held.max(1.0),
        held_us / 1e3,
        change_us / 1e3 / intervals.max(1.0)
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_presents_wait_for_most_of_the_mean_and_no_longer_than_the_most() {
        // 92 % of 40 ms is 36.8: a present 30 ms after the last waits 6.8 ms.
        assert!((hold_ms(30.0, 40.0) - 6.8).abs() < 1e-9);
        // Sooner still: 26.8 ms would be needed, 15 at most.
        assert_eq!(hold_ms(10.0, 40.0), MOST_MS);
        // Late enough already.
        assert_eq!(hold_ms(37.0, 40.0), 0.0);
        assert_eq!(hold_ms(60.0, 40.0), 0.0);
        // Under a mean of 20 ms nothing is held (light frames at 60 a
        // second); from 20 on it is.
        assert_eq!(hold_ms(0.0, 19.9), 0.0);
        assert!((hold_ms(10.0, 20.0) - 8.4).abs() < 1e-9);
    }

    #[test]
    fn the_mean_follows_intervals_and_leaves_out_stalls() {
        assert!((next_mean(33.3, 43.3) - 34.3).abs() < 1e-9);
        assert_eq!(next_mean(33.3, 150.0), 33.3);
        assert_eq!(next_mean(33.3, 2.0), 33.3);
        // The ends of the range count.
        assert!((next_mean(30.0, 100.0) - 37.0).abs() < 1e-9);
        assert!((next_mean(30.0, 5.0) - 27.5).abs() < 1e-9);
    }

    /// Frames alternating 31 and 57 ms (as in our runs) shown at once, and
    /// held: the held pairs come out closer together and no frame waits
    /// more than the most; a mean under 20 ms holds none.
    #[test]
    fn uneven_pairs_come_out_even() {
        let run = |work: &[f64], paced: bool| -> Vec<f64> {
            let start = Instant::now();
            let mut pace = Pace::first(start);
            let mut out = Vec::new();
            let mut at = start;
            for &w in work.iter().cycle().take(400) {
                let ready = at + Duration::from_secs_f64(w / 1e3);
                let hold = if paced { pace.hold(ready) } else { Duration::ZERO };
                assert!(hold <= Duration::from_secs_f64(MOST_MS / 1e3 + 1e-9), "{hold:?}");
                let end = ready + hold;
                out.push(pace.shown(end));
                at = end;
            }
            out.split_off(200)
        };
        let change = |v: &[f64]| v.windows(2).map(|w| (w[1] - w[0]).abs()).sum::<f64>() / (v.len() - 1) as f64;
        let plain = run(&[31.0, 57.0], false);
        let held = run(&[31.0, 57.0], true);
        assert!((change(&plain) - 26.0).abs() < 1e-6, "{}", change(&plain));
        assert!(change(&held) < 16.0, "{}", change(&held));
        // The long frames are not held, the short ones up to the most.
        assert!(held.iter().all(|&i| (31.0 - 1e-6..=57.0 + 1e-6).contains(&i)), "{held:?}");
        assert!(held.iter().any(|&i| i > 31.0 + 5.0));
        let light = run(&[15.0, 18.0], true);
        assert!(light.iter().zip(run(&[15.0, 18.0], false)).all(|(a, b)| (a - b).abs() < 1e-6));
    }
}
