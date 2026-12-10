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

/// `HLE_CPU_REPORT=1` only (read once): the heap pass's time by part and the
/// translation's time on our threads, for the `cpu detail` line. Off: no clock
/// is read for these.
pub fn detail() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("HLE_CPU_REPORT").ok().as_deref().map(str::trim) == Some("1"))
}
/// The heap pass's microseconds (with [`detail`]): views made, the copy each
/// slot shows looked up, the kept maps updated, the copies refreshed, the
/// whole pass, the whole pass when it ran inside a translation of a deferred
/// list, and the passes.
pub static HEAP_US: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];
pub const HEAP_MIRROR: usize = 0;
pub const HEAP_LOOK: usize = 1;
pub const HEAP_UPDATE: usize = 2;
pub const HEAP_REFRESH: usize = 3;
pub const HEAP_TOTAL: usize = 4;
pub const HEAP_IN_LIST: usize = 5;
pub const HEAP_PASSES: usize = 6;
/// From the pass's start to its walk over the slots: the kept maps' lock, the
/// slots named since the last pass gathered and sorted.
pub const HEAP_GATHER: usize = 7;
/// The walk over the slots, whole.
pub const HEAP_WALK: usize = 8;
/// The gathering's parts: the kept maps' lock taken, the changes and the slots written read,
/// the watched ranges met by the changes found, the slots sorted.
pub const HEAP_G_LOCK: usize = 9;
pub const HEAP_G_READ: usize = 10;
pub const HEAP_G_MATCH: usize = 11;
pub const HEAP_G_SORT: usize = 12;
/// The walk's looks at slots on several threads: their time summed over the threads.
pub const HEAP_LOOK_SUM: usize = 13;
/// Of the looks summed: the host views made (`HostHeap::mirror`, its striped locks and the
/// texture events' registry) and the copies found (`buffer_copy_watched`, the copies' map).
pub const HEAP_MIRROR_SUM: usize = 14;
pub const HEAP_COPY_SUM: usize = 15;
/// Per pass (with [`detail`]): the watched ranges kept, the copy changes read, those joined,
/// the watched ranges the index looked at.
pub static HEAP_N: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// Deferred lists' chunks translated (with [`detail`]): chunks, their
/// microseconds, the longest one's.
pub static TRANSLATE: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Locks on the heap pass's way (with [`detail`]): the texture events' registry
/// (`crate::texevents`), its freed slots, the host heap's striped locks. Per lock: microseconds
/// waited on all threads, of them on the heap pass's threads, microseconds held, takes.
pub static LOCKS: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];
pub const LOCK_REGISTRY: usize = 0;
pub const LOCK_FREED: usize = 1;
pub const LOCK_STRIPE: usize = 2;
/// A lock `k` taken: `waited` before it was had, `held` while it was (if known).
#[inline]
pub fn lock_time(k: usize, waited: std::time::Duration, held: Option<std::time::Duration>) {
    let w = waited.as_micros() as u64;
    LOCKS[4 * k].fetch_add(w, Relaxed);
    if IN_HEAP_PASS.with(|c| c.get()) {
        LOCKS[4 * k + 1].fetch_add(w, Relaxed);
    }
    if let Some(h) = held {
        LOCKS[4 * k + 2].fetch_add(h.as_micros() as u64, Relaxed);
    }
    LOCKS[4 * k + 3].fetch_add(1, Relaxed);
}
thread_local! {
    /// Looking at the heap pass's slots on this thread.
    pub static IN_HEAP_PASS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Inside a deferred list's translation on this thread.
    pub static IN_LIST: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}
/// Microseconds since `t`, added to `HEAP_US[i]` (nothing without a `t`).
#[inline]
pub fn add_us(i: usize, t: Option<std::time::Instant>) {
    if let Some(t) = t {
        HEAP_US[i].fetch_add(t.elapsed().as_micros() as u64, Relaxed);
    }
}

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
    if detail() {
        let h = take(&HEAP_US);
        let lk = take(&LOCKS);
        tracing::info!(
            "cpu detail (HLE_CPU_REPORT=1) locks per frame, waited (of it on the heap pass's threads) / held / takes: texture \
             registry {:.2} ({:.2}) / {:.2} ms / {:.0}; freed slots {:.2} ({:.2}) ms / {:.0}; heap stripes {:.2} ({:.2}) ms / {:.0}",
            n(lk[0]) / 1e3,
            n(lk[1]) / 1e3,
            n(lk[2]) / 1e3,
            n(lk[3]),
            n(lk[4]) / 1e3,
            n(lk[5]) / 1e3,
            n(lk[7]),
            n(lk[8]) / 1e3,
            n(lk[9]) / 1e3,
            n(lk[11]),
        );
        let hn = take(&HEAP_N);
        let passes = h[HEAP_PASSES].max(1) as f64;
        let [chunks, t_us, t_long] = take(&TRANSLATE);
        let slots = looked.max(1) as f64;
        tracing::info!(
            "cpu detail (HLE_CPU_REPORT=1) per frame: heap pass {:.2} ms in {:.2} passes ({:.2} ms of it inside a list's \
             translation), {:.2} us a slot; slots gathered {:.2} ms (lock {:.2}, changes read {:.2}, watched ranges met {:.2}, \
             sorted {:.2}; per pass {:.0} watched ranges, {:.0} changes, {:.0} joined, {:.0} looked at by the index), the walk \
             over them {:.2} ms ({} threads at most, their looks summed {:.2} ms: views {:.2}, copies {:.2}): views made \
             {:.2} ms, copies looked up {:.2} ms, kept maps {:.2} ms, copies refreshed {:.2} ms; deferred lists on threads of \
             ours: {:.1} chunks, {:.2} ms, longest chunk since the last line {:.2} ms",
            n(h[HEAP_TOTAL]) / 1e3,
            n(h[HEAP_PASSES]),
            n(h[HEAP_IN_LIST]) / 1e3,
            h[HEAP_TOTAL] as f64 / slots,
            n(h[HEAP_GATHER]) / 1e3,
            n(h[HEAP_G_LOCK]) / 1e3,
            n(h[HEAP_G_READ]) / 1e3,
            n(h[HEAP_G_MATCH]) / 1e3,
            n(h[HEAP_G_SORT]) / 1e3,
            hn[0] as f64 / passes,
            hn[1] as f64 / passes,
            hn[2] as f64 / passes,
            hn[3] as f64 / passes,
            n(h[HEAP_WALK]) / 1e3,
            crate::draw::heap_pass_threads(),
            n(h[HEAP_LOOK_SUM]) / 1e3,
            n(h[HEAP_MIRROR_SUM]) / 1e3,
            n(h[HEAP_COPY_SUM]) / 1e3,
            n(h[HEAP_MIRROR]) / 1e3,
            n(h[HEAP_LOOK]) / 1e3,
            n(h[HEAP_UPDATE]) / 1e3,
            n(h[HEAP_REFRESH]) / 1e3,
            n(chunks),
            n(t_us) / 1e3,
            t_long as f64 / 1e3,
        );
    }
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
