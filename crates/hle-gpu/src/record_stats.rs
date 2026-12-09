//! Relate write-watch calls and copy input to the existing copy queue report.
//! Active with HLE_CARD_TIMES (a line every second, as the copy report),
//! and with the submission stages (`HLE_SUBMIT_STAGES=1`, off by default):
//! then the same totals over the stages' report window, one line with it
//! ([`window_line`]). Counters sample concurrent work, so a batch can start
//! in one window and reach the queue in the next.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

#[derive(Default)]
struct Counts {
    watches: AtomicU64,
    requested: AtomicU64,
}

static COUNTS: Counts = Counts {
    watches: AtomicU64::new(0),
    requested: AtomicU64::new(0),
};

/// Whether the counters count: either line wants them.
fn counting() -> bool {
    crate::cardzones::times() || crate::submitzones::stages_on()
}

/// The copy queue's totals since the last [`window_line`] (commands,
/// bytes), when the stages' line is the one that prints them.
static WINDOW: [AtomicU64; 2] = [AtomicU64::new(0), AtomicU64::new(0)];

pub(crate) fn watch() {
    if counting() {
        COUNTS.watches.fetch_add(1, Relaxed);
    }
}

pub(crate) fn requested(count: usize) {
    if counting() {
        COUNTS.requested.fetch_add(count as u64, Relaxed);
    }
}

/// With the submission stages' line, every report (without
/// HLE_CARD_TIMES, which prints its own every second): write-watch calls,
/// copies asked for and the copy queue's commands and MB since the last
/// line, per frame, and the last video memory figures read.
pub(crate) fn window_line(frames: u64) {
    if crate::cardzones::times() {
        return;
    }
    let frames = frames.max(1) as f64;
    let watches = COUNTS.watches.swap(0, Relaxed) as f64;
    let requested = COUNTS.requested.swap(0, Relaxed) as f64;
    let commands = WINDOW[0].swap(0, Relaxed) as f64;
    let bytes = WINDOW[1].swap(0, Relaxed) as f64;
    let memory = crate::cardmem::last_figures();
    tracing::info!(
        "copies and write-watch per frame: {:.1} write-watch calls, {:.0} copies asked for, {:.0} copy commands,          {:.2} MB copied; video memory {}",
        watches / frames,
        requested / frames,
        commands / frames,
        bytes / frames / 1e6,
        memory.map_or_else(
            || "not read yet".to_string(),
            |m| format!("{:.0} MB used of a {:.0} MB budget", m.used as f64 / 1e6, m.system as f64 / 1e6)
        ),
    );
}

impl Counts {
    /// The commands and bytes of the copy report's classes.
    fn sum(classes: &[u64]) -> [u64; 4] {
        let mut commands = 0;
        let mut bytes = 0;
        for pair in classes.chunks_exact(2) {
            commands += pair[0];
            bytes += pair[1];
        }
        [0, 0, commands, bytes]
    }

    // Reuse the command and byte totals the copy queue already collects by
    // class. The caller excludes the trailing list and fence counters.
    fn take(&self, classes: &[u64]) -> [u64; 4] {
        let mut commands = 0;
        let mut bytes = 0;
        for pair in classes.chunks_exact(2) {
            commands += pair[0];
            bytes += pair[1];
        }
        [
            self.watches.swap(0, Relaxed),
            self.requested.swap(0, Relaxed),
            commands,
            bytes,
        ]
    }
}

pub(crate) fn report(frames: f64, classes: &[u64]) {
    if !crate::cardzones::times() {
        if crate::submitzones::stages_on() {
            let [_, _, commands, bytes] = Counts::sum(classes);
            WINDOW[0].fetch_add(commands, Relaxed);
            WINDOW[1].fetch_add(bytes, Relaxed);
        }
        return;
    }
    let [watch_calls, requested_copies, copy_commands, copied_bytes] = COUNTS.take(classes);
    let memory = crate::cardmem::last_figures();
    tracing::info!(
        frames,
        watch_calls,
        requested_copies,
        copy_commands,
        copied_bytes,
        used_bytes = ?memory.as_ref().map(|m| m.used),
        budget_bytes = ?memory.as_ref().map(|m| m.system),
        "copy queue window totals and latest video memory figures"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn totals_count_all_classes_and_reset_only_the_window() {
        let counts = Counts::default();
        counts.watches.fetch_add(2, Relaxed);
        counts.requested.fetch_add(12, Relaxed);
        assert_eq!(counts.take(&[2, 80, 0, 0, 3, 120, 1, 44]), [2, 12, 6, 244]);
        assert_eq!(counts.take(&[0, 0]), [0; 4]);
        // A submission may land after the window that counted its input.
        assert_eq!(counts.take(&[1, 64]), [0, 0, 1, 64]);
    }

    #[test]
    fn the_window_sums_commands_and_bytes_of_every_class() {
        assert_eq!(Counts::sum(&[2, 80, 0, 0, 3, 120]), [0, 0, 5, 200]);
        assert_eq!(Counts::sum(&[]), [0; 4]);
    }
}
