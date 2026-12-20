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
/// The fed heap written straight into card memory the CPU maps
/// (`HLE_FED_DIRECT=1`, `crate::heapfeed::written_direct`): announcements,
/// bytes, stripes found held, and the microseconds waited for them.
pub static FEED_DIRECT: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// Submissions that waited for the shards' writers past the spins, and the
/// microseconds of those waits.
pub static FEED_WAITS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// Deferred lists: waits of the title's threads for our translation (that
/// had not finished), their microseconds, recordings the title's thread
/// translated itself (no thread of ours had taken them).
pub static LIST_WAITS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// `HLE_LIST_BOOST`: waits that raised the thread of ours running the list,
/// that found none running it (finished, or not taken yet), that found it raised already.
pub static LIST_BOOSTS: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];
/// Audio: jobs on our threads now, the most at once since the last line,
/// jobs handed over, handovers that found the queue full.
pub static AUDIO: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// With [`detail`]: by thread (its system id), the microseconds since the
/// last line of our work that runs on the thread that asked for it: waiting
/// for a list's translation ([`TH_WAIT`]), translating a list itself inside
/// such a wait ([`TH_SELF`]), submissions ([`TH_SUBMIT`]).
static BY_THREAD: std::sync::Mutex<Option<std::collections::HashMap<u32, [u64; 3]>>> = std::sync::Mutex::new(None);
pub const TH_WAIT: usize = 0;
pub const TH_SELF: usize = 1;
pub const TH_SUBMIT: usize = 2;

/// Adds `us` to this thread's sum `kind` ([`BY_THREAD`]). Call under [`detail`] only.
pub fn thread_us(kind: usize, us: u64) {
    if us == 0 {
        return;
    }
    // SAFETY: no arguments, no failure.
    let id = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
    let mut by = BY_THREAD.lock().unwrap_or_else(|e| e.into_inner());
    by.get_or_insert_with(Default::default).entry(id).or_default()[kind] += us;
}

/// The heaviest threads of `by` first (by their three sums together), as the line says them.
fn threads_text(by: std::collections::HashMap<u32, [u64; 3]>, frames: f64, top: usize) -> String {
    let mut list: Vec<(u32, [u64; 3])> = by.into_iter().collect();
    list.sort_by_key(|(id, us)| (std::cmp::Reverse(us.iter().sum::<u64>()), *id));
    let threads = list.len();
    let ms = |us: u64| us as f64 / 1e3 / frames;
    let said: Vec<String> = list
        .iter()
        .take(top)
        .map(|(id, us)| {
            format!(
                "thread {id}: submissions {:.2} ms, list waits {:.2} ms blocked and {:.2} ms translating itself",
                ms(us[TH_SUBMIT]),
                ms(us[TH_WAIT]),
                ms(us[TH_SELF])
            )
        })
        .collect();
    format!("{threads} threads; {}", said.join("; "))
}

/// `HLE_CPU_REPORT=1` only (read once): the heap pass's time by part and the
/// translation's time on our threads, for the `cpu detail` line. Off: no clock
/// is read for these.
pub fn detail() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var("HLE_CPU_REPORT").ok().as_deref().map(str::trim) == Some("1"))
}
/// The community CPU fixes' counts (with [`detail`]): lists whose fills at the
/// close were checked once / one by one, fills retried one by one after a
/// batch, mip levels copied from upload memory outside / under the mip
/// lock, microseconds waited for the change log's lock (summed, longest),
/// and the pieces' free space searches (nanoseconds, searches).
pub static CPU_FIX: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
pub const LP_FILL_BATCHED: usize = 0;
pub const LP_FILL_EACH: usize = 1;
pub const LP_FILL_RETRIED: usize = 2;
pub const LP_MIP_UNLOCKED: usize = 3;
pub const LP_MIP_LOCKED: usize = 4;
pub const LP_CHANGES_WAIT_US: usize = 5;
pub const LP_CHANGES_WAIT_MAX_US: usize = 6;
pub const LP_PIECES_SEARCH_NS: usize = 7;
pub const LP_PIECES_SEARCHES: usize = 8;

/// Adds `n` to the community CPU fix count `i`, with [`detail`] only.
#[inline]
pub fn fix_note(i: usize, n: u64) {
    if detail() {
        CPU_FIX[i].fetch_add(n, Relaxed);
    }
}

/// A wait for the change log's lock (with [`detail`]: the caller reads the
/// clock only then).
pub fn fix_changes_wait(waited: std::time::Duration) {
    let us = waited.as_micros() as u64;
    CPU_FIX[LP_CHANGES_WAIT_US].fetch_add(us, Relaxed);
    CPU_FIX[LP_CHANGES_WAIT_MAX_US].fetch_max(us, Relaxed);
}

/// The heap pass's microseconds (with [`detail`]): views made, the copy each
/// slot shows looked up, the kept maps updated, the copies refreshed, the
/// whole pass, the whole pass when it ran inside a translation of a deferred
/// list, and the passes.
pub static HEAP_US: [AtomicU64; 17] = [const { AtomicU64::new(0) }; 17];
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
/// The spans' snapshot taken after the walk (built anew when a span changed).
pub const HEAP_SPANS: usize = 16;
/// The kept maps' updates (always counted): slots taken and put back.
pub static PICKS: AtomicU64 = AtomicU64::new(0);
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
/// Inside a view making on the heap pass's walk (with [`detail`]): how each
/// making ended, by count (the slot already made from the record, kept by a
/// free, a record of no view, kept by a hold of the registry, made), and its
/// microseconds by part (the free asked, the hold asked, the slot named for
/// the next pass, the view itself made, its null written, the resource kept,
/// the whole making).
/// From 12 on, the views made by path, count then microseconds: a ray
/// tracing structure's, a registry texture's, and of `host::make` a
/// constant view, a shader view, any other; then the view cache's
/// (`HLE_VIEW_CACHE`) copies and makings.
pub static MAKE: [AtomicU64; 82] = [const { AtomicU64::new(0) }; 82];
pub const MK_SAME: usize = 0;
pub const MK_FREED: usize = 1;
pub const MK_NULL: usize = 2;
pub const MK_HOLD: usize = 3;
pub const MK_MADE: usize = 4;
pub const MK_US_FREED: usize = 5;
pub const MK_US_HOLD: usize = 6;
pub const MK_US_NOTE: usize = 7;
pub const MK_US_CREATE: usize = 8;
pub const MK_US_NULL: usize = 9;
pub const MK_US_KEEP: usize = 10;
pub const MK_US_TOTAL: usize = 11;
pub const MK_RT: usize = 12;
pub const MK_REGISTRY: usize = 14;
pub const MK_CONSTANT: usize = 16;
pub const MK_SHADER: usize = 18;
pub const MK_OTHER: usize = 20;
pub const MK_CACHE_HIT: usize = 22;
pub const MK_CACHE_MISS: usize = 23;
/// "Other" split: a placed view of a registry texture, of a placed
/// texture, of a placed buffer, an unordered view (count, then µs).
pub const MK_P_REGISTRY: usize = 24;
pub const MK_P_TEXTURE: usize = 26;
pub const MK_P_BUFFER: usize = 28;
pub const MK_UNORDERED: usize = 30;
/// µs of the registry's lookup inside [`MK_P_REGISTRY`].
pub const MK_P_REG_LOOKUP: usize = 32;
/// Registry views copied from the view cache.
pub const MK_P_REG_HIT: usize = 33;
/// µs of the host copy's lookup inside [`MK_P_BUFFER`].
pub const MK_P_BUF_LOOKUP: usize = 34;
/// Placed buffer views copied from the view cache.
pub const MK_P_BUF_HIT: usize = 35;
/// Inside [`MK_P_BUF_LOOKUP`] (`crate::shadow::found`), count then µs: a
/// streaming piece's answer, the thread's kept answer (no lock), the
/// table's lookup; then µs waiting for the table's read lock, lookups that
/// made or stored a copy, lookups that found no buffer.
pub const MK_FB_PIECE: usize = 36;
pub const MK_FB_KEPT: usize = 38;
pub const MK_FB_LOOKUP: usize = 40;
pub const MK_FB_READ_WAIT: usize = 42;
pub const MK_FB_MADE: usize = 43;
pub const MK_FB_MISSED: usize = 44;
/// Inside a lookup that made a copy ([`MK_FB_MADE`], `crate::shadow`'s
/// `lookup`). The copy made, by plan, count then µs: a buffer object's
/// uploaded copy, a copy of memory the GPU owns, the fed heap's, a mirrored
/// one.
pub const MK_FC_UPLOADED: usize = 46;
pub const MK_FC_OWNED: usize = 48;
pub const MK_FC_FED: usize = 50;
pub const MK_FC_MIRRORED: usize = 52;
/// KiB of the copies made.
pub const MK_FC_KIB: usize = 54;
/// µs noting a copy with a card buffer.
pub const MK_FC_CARDED: usize = 55;
/// µs waiting for the table's write lock to store the copy.
pub const MK_FC_WRITE_WAIT: usize = 56;
/// µs in `first_sends` (the sends' lock and the cut of upload memory).
pub const MK_FC_SENDS: usize = 57;
/// Upload memory made for a first upload (count, then µs).
pub const MK_FC_UPMEM: usize = 58;
/// First uploads: title memory read into upload memory (count, then µs).
pub const MK_FC_FIRST: usize = 60;
/// Copies made and not stored.
pub const MK_FC_LOST: usize = 62;
/// µs the table's write lock was held to store the copy.
pub const MK_FC_STORE: usize = 63;
/// A mirrored copy's host buffer (count, then µs): placed in a shared slab,
/// made on its own; then its card buffer.
pub const MK_FM_PLACED: usize = 64;
pub const MK_FM_OWN: usize = 66;
pub const MK_FM_CARD: usize = 68;
/// A copy of memory the GPU owns (count, then µs): placed in the alias pool
/// or a slab, in a copy heap, made on its own.
pub const MK_FO_PLACED: usize = 70;
pub const MK_FO_HEAP: usize = 72;
pub const MK_FO_OWN: usize = 74;
/// A buffer object's uploaded copy (count, then µs): in a copy heap, made
/// on its own.
pub const MK_FU_PLACED: usize = 76;
pub const MK_FU_OWN: usize = 78;
/// The same, a piece of a card heap (`crate::heaps`; `HLE_UPLOADED_PLACED=0` for none).
pub const MK_FU_PIECE: usize = 80;
/// A clock for a view making when it is measured: [`detail`] on and on the heap pass's walk.
#[inline]
pub fn mk(walk: bool) -> Option<std::time::Instant> {
    (walk && detail()).then(std::time::Instant::now)
}
/// One more making that ended as `i` (only when measured, `on`).
#[inline]
pub fn mk_n(on: bool, i: usize) {
    if on {
        MAKE[i].fetch_add(1, Relaxed);
    }
}
/// Microseconds since `t`, added to `MAKE[i]`.
#[inline]
pub fn mk_us(i: usize, t: Option<std::time::Instant>) {
    if let Some(t) = t {
        MAKE[i].fetch_add(t.elapsed().as_micros() as u64, Relaxed);
    }
}
/// Adds the whole making's time when dropped.
pub struct MkTotal(pub Option<std::time::Instant>);
impl Drop for MkTotal {
    fn drop(&mut self) {
        mk_us(MK_US_TOTAL, self.0);
    }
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
    let [direct, direct_bytes, stripe_waits, stripe_us] = take(&FEED_DIRECT);
    let [straight, straight_bytes, straight_asked, straight_own, straight_waited] = take(&crate::shadow::STRAIGHT_COUNT);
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
    if detail() && crate::turns::boost_possible() {
        let [raised, none, already] = take(&LIST_BOOSTS);
        tracing::info!(
            "cpu detail (HLE_CPU_REPORT=1) per frame, HLE_LIST_BOOST: {:.2} translators raised to HIGHEST by a waiting \
             submission, {:.2} waits with no thread of ours on the list (done or not taken yet), {:.2} with it raised already",
            n(raised),
            n(none),
            n(already)
        );
    }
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
        let lp = take(&CPU_FIX);
        tracing::info!(
            "cpu detail (HLE_CPU_REPORT=1) cpu fixes per frame: list closes' fills {:.1} lists checked once, {:.1} one by one, \
             {:.2} fills retried; mip levels copied outside the mip lock {:.2}, under it {:.2}; change log lock waited {:.3} ms \
             (longest {:.2} ms since the last line); free space searches {:.0} in {:.3} ms",
            n(lp[LP_FILL_BATCHED]),
            n(lp[LP_FILL_EACH]),
            n(lp[LP_FILL_RETRIED]),
            n(lp[LP_MIP_UNLOCKED]),
            n(lp[LP_MIP_LOCKED]),
            n(lp[LP_CHANGES_WAIT_US]) / 1e3,
            lp[LP_CHANGES_WAIT_MAX_US] as f64 / 1e3,
            n(lp[LP_PIECES_SEARCHES]),
            n(lp[LP_PIECES_SEARCH_NS]) / 1e6,
        );
        let m = take(&MAKE);
        tracing::info!(
            "cpu detail (HLE_CPU_REPORT=1) view makings on the heap pass's walk per frame: {:.0} already made, {:.0} kept by a \
             free, {:.0} of no view, {:.0} kept by a hold, {:.0} made; {:.2} ms in all: free asked {:.2}, hold asked {:.2}, \
             named for the next pass {:.2}, views made {:.2}, nulls written {:.2}, resources kept {:.2}",
            n(m[MK_SAME]),
            n(m[MK_FREED]),
            n(m[MK_NULL]),
            n(m[MK_HOLD]),
            n(m[MK_MADE]),
            n(m[MK_US_TOTAL]) / 1e3,
            n(m[MK_US_FREED]) / 1e3,
            n(m[MK_US_HOLD]) / 1e3,
            n(m[MK_US_NOTE]) / 1e3,
            n(m[MK_US_CREATE]) / 1e3,
            n(m[MK_US_NULL]) / 1e3,
            n(m[MK_US_KEEP]) / 1e3,
        );
        tracing::info!(
            "cpu detail (HLE_CPU_REPORT=1) views made on the heap pass's walk per frame, by path: ray tracing structure {:.0} \
             in {:.2} ms, registry texture {:.0} in {:.2} ms, constant {:.0} in {:.2} ms, shader view {:.0} in {:.2} ms, other \
             {:.0} in {:.2} ms; view cache (HLE_VIEW_CACHE=1) {:.0} copied, {:.0} made; other split: placed registry \
             texture {:.0} in {:.2} ms (lookup {:.2} ms, {:.0} copied from the cache), placed texture {:.0} in {:.2} ms, \
             placed buffer {:.0} in {:.2} ms (lookup {:.2} ms, {:.0} copied from the cache), unordered {:.0} in {:.2} ms; \
             buffer lookup split: piece {:.0} in {:.2} ms, kept {:.0} in {:.2} ms, table {:.0} in {:.2} ms (read lock wait \
             {:.2} ms, {:.0} made a copy, {:.0} found none)",
            n(m[MK_RT]),
            n(m[MK_RT + 1]) / 1e3,
            n(m[MK_REGISTRY]),
            n(m[MK_REGISTRY + 1]) / 1e3,
            n(m[MK_CONSTANT]),
            n(m[MK_CONSTANT + 1]) / 1e3,
            n(m[MK_SHADER]),
            n(m[MK_SHADER + 1]) / 1e3,
            n(m[MK_OTHER]),
            n(m[MK_OTHER + 1]) / 1e3,
            n(m[MK_CACHE_HIT]),
            n(m[MK_CACHE_MISS]),
            n(m[MK_P_REGISTRY]),
            n(m[MK_P_REGISTRY + 1]) / 1e3,
            n(m[MK_P_REG_LOOKUP]) / 1e3,
            n(m[MK_P_REG_HIT]),
            n(m[MK_P_TEXTURE]),
            n(m[MK_P_TEXTURE + 1]) / 1e3,
            n(m[MK_P_BUFFER]),
            n(m[MK_P_BUFFER + 1]) / 1e3,
            n(m[MK_P_BUF_LOOKUP]) / 1e3,
            n(m[MK_P_BUF_HIT]),
            n(m[MK_UNORDERED]),
            n(m[MK_UNORDERED + 1]) / 1e3,
            n(m[MK_FB_PIECE]),
            n(m[MK_FB_PIECE + 1]) / 1e3,
            n(m[MK_FB_KEPT]),
            n(m[MK_FB_KEPT + 1]) / 1e3,
            n(m[MK_FB_LOOKUP]),
            n(m[MK_FB_LOOKUP + 1]) / 1e3,
            n(m[MK_FB_READ_WAIT]) / 1e3,
            n(m[MK_FB_MADE]),
            n(m[MK_FB_MISSED]),
        );
        // Per second of frames, not per frame: copies are made a few a
        // second, and their cost is one frame's.
        let c = |i: usize| m[i];
        let ms = |i: usize| m[i] as f64 / 1e3;
        tracing::info!(
            "cpu detail (HLE_CPU_REPORT=1) buffer copies made inside the heap pass's lookups since the last line (totals, \
             not per frame): by plan: uploaded {} in {:.2} ms, owned {} in {:.2} ms, fed {} in {:.2} ms, mirrored {} in {:.2} \
             ms; {} KiB made, {} not stored; card note {:.2} ms, write lock wait {:.2} ms, held to store {:.2} ms (sends lock \
             and cut {:.2} ms), upload memory made {} in {:.2} ms, first uploads {} in {:.2} ms; mirrored: slab {} in {:.2} \
             ms, own {} in {:.2} ms, card buffer {} in {:.2} ms; owned: pool or slab {} in {:.2} ms, copy heap {} in {:.2} \
             ms, own {} in {:.2} ms; uploaded: copy heap {} in {:.2} ms, card heap piece {} in {:.2} ms, own {} \
             in {:.2} ms",
            c(MK_FC_UPLOADED),
            ms(MK_FC_UPLOADED + 1),
            c(MK_FC_OWNED),
            ms(MK_FC_OWNED + 1),
            c(MK_FC_FED),
            ms(MK_FC_FED + 1),
            c(MK_FC_MIRRORED),
            ms(MK_FC_MIRRORED + 1),
            c(MK_FC_KIB),
            c(MK_FC_LOST),
            ms(MK_FC_CARDED),
            ms(MK_FC_WRITE_WAIT),
            ms(MK_FC_STORE),
            ms(MK_FC_SENDS),
            c(MK_FC_UPMEM),
            ms(MK_FC_UPMEM + 1),
            c(MK_FC_FIRST),
            ms(MK_FC_FIRST + 1),
            c(MK_FM_PLACED),
            ms(MK_FM_PLACED + 1),
            c(MK_FM_OWN),
            ms(MK_FM_OWN + 1),
            c(MK_FM_CARD),
            ms(MK_FM_CARD + 1),
            c(MK_FO_PLACED),
            ms(MK_FO_PLACED + 1),
            c(MK_FO_HEAP),
            ms(MK_FO_HEAP + 1),
            c(MK_FO_OWN),
            ms(MK_FO_OWN + 1),
            c(MK_FU_PLACED),
            ms(MK_FU_PLACED + 1),
            c(MK_FU_PIECE),
            ms(MK_FU_PIECE + 1),
            c(MK_FU_OWN),
            ms(MK_FU_OWN + 1),
        );
        tracing::info!(
            "cpu detail (HLE_CPU_REPORT=1) heap pass kept maps per frame: {:.0} slots taken and put back; spans' snapshot \
             {:.2} ms",
            n(PICKS.swap(0, Relaxed)),
            n(h[HEAP_SPANS]) / 1e3,
        );
        if let Some(by) = BY_THREAD.lock().unwrap_or_else(|e| e.into_inner()).take() {
            tracing::info!(
                "cpu detail (HLE_CPU_REPORT=1) our work on the threads that asked for it, per frame, the heaviest first \
                 (the thread ids are those of the busiest threads line): {}",
                threads_text(by, frames, 4)
            );
        }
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
         flight now {audio_now}, at most {audio_peak}, queue full {audio_full}; written straight into card memory: heap \
         announcements {:.1} ({:.3} MB, stripe waits {:.2}, {:.3} ms), objects {:.1} ({:.3} MB) of {:.1} announced, {:.1} \
         written by the submission, which waited for one {:.2} times",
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
        n(direct),
        n(direct_bytes) / 1e6,
        n(stripe_waits),
        n(stripe_us) / 1e3,
        n(straight),
        n(straight_bytes) / 1e6,
        n(straight_asked),
        n(straight_own),
        n(straight_waited),
    );
}

#[cfg(test)]
mod thread_tests {
    use super::{TH_SELF, TH_SUBMIT, TH_WAIT, threads_text};

    #[test]
    fn the_threads_line_says_the_heaviest_first_per_frame_and_how_many_there_were() {
        let mut by = std::collections::HashMap::new();
        let mut light = [0u64; 3];
        light[TH_WAIT] = 1_000;
        let mut heavy = [0u64; 3];
        heavy[TH_SUBMIT] = 30_000;
        heavy[TH_WAIT] = 4_000;
        heavy[TH_SELF] = 2_000;
        by.insert(7, light);
        by.insert(9, heavy);
        by.insert(11, [0, 500, 0]);
        let text = threads_text(by, 2.0, 2);
        assert_eq!(
            text,
            "3 threads; thread 9: submissions 15.00 ms, list waits 2.00 ms blocked and 1.00 ms translating itself; \
             thread 7: submissions 0.00 ms, list waits 0.50 ms blocked and 0.00 ms translating itself"
        );
    }
}
