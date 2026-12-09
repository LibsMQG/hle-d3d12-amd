//! Counters of the CPU lever: what each part of it did
//! since the last line, one INFO line every 5 s from the host's meter, so a
//! release run's log says it without a diagnostics build.
//!
//! - the heap pass's slots left in place;
//! - the heap feed's shards: copies merged, bytes taken with the
//!   feed's lock let go, and the submissions' waits for those writers;
//! - the deferred lists (`HLE_DEFER_LISTS`): who translated, and the
//!   title's waits for our threads;
//! - the title's audio work on our threads (`HLE_AUDIO_ASYNC`): jobs
//!   in flight now and at most, and submissions that found a worker's queue
//!   full (they wait for room: the queues hold a fixed number of jobs).
//!
//! Relaxed counters only: nothing here orders anything.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Slots the heap pass looked at, and of them those left in place.
pub static SLOTS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// Heap pass slots not mirrored: untouched since a renderer reset and over a buffer the card
/// took (#3064, `HLE_STALE_TAKEN_SKIP`). A count, not per frame (it comes in bursts).
pub static STALE_SKIPPED: AtomicU64 = AtomicU64::new(0);
/// Heap feed through the shards: copies queued, merged into the copy before,
/// bytes taken with the lock let go.
pub static FEED: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Submissions that waited for the shards' writers past the spins, and the
/// microseconds of those waits.
pub static FEED_WAITS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// Deferred lists: waits of the title's threads for our translation (that
/// had not finished), their microseconds, recordings the title's thread
/// translated itself (no thread of ours had taken them).
pub static LIST_WAITS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Audio: jobs on our threads now, the most at once since the last line,
/// jobs handed over, handovers that found the queue full.
pub static AUDIO: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// Set once the deferred lists are on (`crate::list::thin`): read by the line
/// without asking `thin::on`, which needs (and would wait for) the host.
pub static LISTS_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub const AUDIO_NOW: usize = 0;
pub const AUDIO_PEAK: usize = 1;
pub const AUDIO_SENT: usize = 2;
pub const AUDIO_FULL: usize = 3;

/// An audio job handed to our threads.
pub fn audio_sent() {
    let now = AUDIO[AUDIO_NOW].fetch_add(1, Relaxed) + 1;
    AUDIO[AUDIO_PEAK].fetch_max(now, Relaxed);
    AUDIO[AUDIO_SENT].fetch_add(1, Relaxed);
}

/// An audio job of our threads done.
pub fn audio_done() {
    // (Never below zero: a job is counted before it is sent.)
    let _ = AUDIO[AUDIO_NOW].fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1));
}

/// A handover that found the worker's queue full (it waits for room).
pub fn audio_full() {
    AUDIO[AUDIO_FULL].fetch_add(1, Relaxed);
}

fn take<const N: usize>(c: &[AtomicU64; N]) -> [u64; N] {
    std::array::from_fn(|i| c[i].swap(0, Relaxed))
}

/// The line, over `frames` frames since the one before.
pub(crate) fn line(frames: f64) {
    if frames <= 0.0 {
        return;
    }
    let [looked, kept] = take(&SLOTS);
    let stale = STALE_SKIPPED.swap(0, Relaxed);
    let [queued, merged, unlocked] = take(&FEED);
    let [feed_waits, feed_us] = take(&FEED_WAITS);
    let [list_waits, list_us, list_self] = take(&LIST_WAITS);
    let audio_now = AUDIO[AUDIO_NOW].load(Relaxed);
    let audio_peak = AUDIO[AUDIO_PEAK].swap(audio_now, Relaxed);
    let audio_sent = AUDIO[AUDIO_SENT].swap(0, Relaxed);
    let audio_full = AUDIO[AUDIO_FULL].swap(0, Relaxed);
    let n = |v: u64| v as f64 / frames;
    let lists = if LISTS_ON.load(Relaxed) {
        if crate::list::thin_deferring() { "threads of ours" } else { "the title's threads" }
    } else {
        "off"
    };
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !hle_core::logging::report_on(&ON, "HLE_LOG_CPU_LEVER") {
        return;
    }
    tracing::info!(
        "cpu lever per frame: heap pass slots looked at {:.0}, left in place {:.0} ({:.0}%), stale slots skipped {stale}; heap feed shards: copies {:.1}, \
         merged {:.1}, {:.3} MB taken outside the lock, submissions waiting for writers {:.2} ({:.3} ms); lists translated by \
         {lists}: title waits {:.1} ({:.3} ms), recordings it translated itself {:.2}; audio on our threads: jobs {:.1}, in \
         flight now {audio_now}, at most {audio_peak}, queue full {audio_full}",
        n(looked),
        n(kept),
        if looked > 0 { kept as f64 * 100.0 / looked as f64 } else { 0.0 },
        n(queued),
        n(merged),
        n(unlocked) / 1e6,
        n(feed_waits),
        n(feed_us) / 1e3,
        n(list_waits),
        n(list_us) / 1e3,
        n(list_self),
        n(audio_sent),
    );
}
