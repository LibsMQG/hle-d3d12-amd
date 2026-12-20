//! The submit path's zones in the profiler (builds that are its client,
//! `hle_tracy::ON`; nothing otherwise): the title's queue calls and
//! present, the frame event wait, the layer's places around a submission
//! ([`enter`]), the stages of a submission one after another inside it
//! ([`submission`], [`to`]), and the waits and host calls inside those
//! ([`within`], [`host`]).
//!
//! A place entered is a zone until its guard goes; a stage is a zone from
//! its [`to`] until the next one or the end of the place it is in. A place
//! entered inside a stage is a zone inside the stage's, its own stages end
//! with it, and the stage goes on after it: zones end in the order they
//! began.
//! A reader of the trace finds the frames by "the title's present".
//!
//! Apart from the profiler, the stages of `Host::submit` are timed on the
//! CPU in every build with `HLE_SUBMIT_STAGES=1` ([`stages_on`], off by default):
//! each [`to`] inside a [`submission`] adds the time since the last one to
//! the stage it leaves, and the frame line is followed by their sums per
//! frame ([`report`]). An `Instant::now` a stage, no card timestamps: unlike
//! `HLE_CARD_TIMES` it leaves `HLE_SKIP_EMPTY_LISTS` on and the frame as it
//! is. A place entered inside a submission counts in the stage it is in.

use std::cell::{Cell, RefCell};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;
use hle_tracy::Zone;

/// A place or stage that has a zone. The first [`STAGES`] are the stages
/// of `Host::submit`, in order ([`STAGE_NAMES`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    // `Host::submit`, stage by stage.
    /// Waiting for the submission lock.
    Lock,
    /// `plan_card_order`.
    Plan,
    /// `late_blocked` and the settle or wait it asks for.
    Blocked,
    /// The sweep, with the settle made for it.
    Sweep,
    /// `make_waiting`, `shadow::preparing`.
    Begin,
    /// The one write-watch asking, its rechecks and the settles they ask for.
    AskOnce,
    /// `run_deferred` of each list (with its planned fills' wait).
    Steps,
    /// `prelude` of each list.
    Preludes,
    /// `Batch::flush`.
    Flush,
    /// `ask_once_end`, `take_snapshots`, the settle for card results.
    Snapshots,
    PiecesSend,
    TextureSend,
    /// The open uses of buffer objects the lists made ([`open_uses`]).
    OpenUses,
    SmallSend,
    /// The fed heap's copies taken: its lock and the shards' locks, the
    /// writers waited for (`heapfeed::take_all`).
    FeedTake,
    /// The fed heap's copies put in their numbered order
    /// (`heapfeed::merge_in_seq`).
    FeedOrder,
    /// The copies recorded for the copy queue (`Host::copy_send_refs`) and
    /// their buffers retired.
    CopiesRecorded,
    CardBefore,
    /// The host's `ExecuteCommandLists` of the lists, its `Signal`, the
    /// card clock's signal.
    Execute,
    /// After the send: the ranges the flight declares, until the return.
    After,
    /// A submission that is waited for: from its execute to the return.
    Sync,
    // Outside `Host::submit`.
    /// The title's `ExecuteCommandLists`, outside what is below.
    Queue,
    /// `execute_late` around its submission: joining the line of flights.
    Join,
    /// `execute_late` after the join: the settle or wait it asks for
    /// (fewer than 256 lists in the air; bottom-of-pipe writes).
    Most,
    /// `land`: landed flights' lists reset and kept.
    Land,
    /// `queue::release_held`, outside the submissions it makes.
    Release,
    /// The title's present, outside the above.
    Present,
    /// The title's queue `Signal`.
    Signal,
    /// The title's queue `Wait`.
    Wait,
    /// The frame event wait (`frame::wait`, sleeping to the tick).
    FrameWait,
}

/// A wait or host call inside a place ([`within`]).
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    /// Waiting for flights to land, or for the card.
    Landings,
    /// Waiting for the submission lock outside a submission.
    Lock,
    /// A host call of the layer's own: list resets and closes,
    /// `ExecuteCommandLists`, `UpdateTileMappings`, signals.
    Host,
}

thread_local! {
    /// The zone of the stage this thread is in.
    static STAGE: RefCell<Option<Zone>> = const { RefCell::new(None) };
    /// The submission stage this thread is in and since when ([`stages_on`]).
    static TIMED: Cell<Option<(usize, Instant)>> = const { Cell::new(None) };
}

/// How many of [`Place`]'s first variants are stages of `Host::submit`.
pub(crate) const STAGES: usize = 21;

/// The stages' names in the report line, in [`Place`]'s order.
const STAGE_NAMES: [&str; STAGES] = [
    "lock",
    "plan",
    "late_blocked",
    "sweep",
    "make_waiting",
    "write-watch asking",
    "steps",
    "preludes",
    "flushes",
    "snapshots",
    "pieces_send",
    "texture_send",
    "open uses",
    "small_send",
    "heap feed take",
    "heap feed order",
    "copies recorded",
    "card_before",
    "execute",
    "after the send",
    "waited-for submission",
];

/// Nanoseconds spent in each stage since the last [`report`], then the
/// submissions begun.
static SUMS: [AtomicU64; STAGES + 1] = [const { AtomicU64::new(0) }; STAGES + 1];

/// Whether the stages of `Host::submit` are timed and reported
/// (`HLE_SUBMIT_STAGES=1`, or `HLE_LOG_REPORTS=1`; off by default; read
/// once).
pub(crate) fn stages_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    hle_core::logging::report_on(&ON, "HLE_SUBMIT_STAGES")
}

/// The stage index of a place, if it is one of `Host::submit`'s.
fn stage_of(place: Place) -> Option<usize> {
    let index = place as usize;
    (index < STAGES).then_some(index)
}

/// Adds the time of the stage this thread is in and moves it to `next`
/// (`None`: out of the submission).
fn timed_to(next: Option<usize>) {
    let now = Instant::now();
    if let Some((stage, since)) = TIMED.get() {
        SUMS[stage].fetch_add(now.saturating_duration_since(since).as_nanos() as u64, Ordering::Relaxed);
    }
    TIMED.set(next.map(|stage| (stage, now)));
}

/// The sums since the last call, per frame over `frames` frames, and the
/// submissions a frame; each sum taken and set to zero.
fn take_per_frame(frames: u64) -> ([f64; STAGES], f64) {
    let frames = frames.max(1) as f64;
    let mut out = [0.0; STAGES];
    for (o, sum) in out.iter_mut().zip(&SUMS) {
        *o = sum.swap(0, Ordering::Relaxed) as f64 / 1e6 / frames;
    }
    (out, SUMS[STAGES].swap(0, Ordering::Relaxed) as f64 / frames)
}

/// The text of the report line from the per-frame figures.
fn report_text(frames: u64, per_frame: &[f64; STAGES], submissions: f64) -> String {
    let total: f64 = per_frame.iter().sum();
    let mut parts: Vec<(usize, f64)> = per_frame.iter().copied().enumerate().filter(|&(_, ms)| ms >= 0.005).collect();
    parts.sort_by(|a, b| b.1.total_cmp(&a.1));
    let parts: Vec<String> = parts.iter().map(|&(i, ms)| format!("{} {ms:.2}", STAGE_NAMES[i])).collect();
    format!(
        "submission stages (HLE_SUBMIT_STAGES), CPU ms per frame over {frames} frames: {total:.2} in {submissions:.1} \
         submissions; {}",
        if parts.is_empty() { "nothing".to_string() } else { parts.join(", ") }
    )
}

/// Behind the frame line: the stages' CPU time per frame since the last
/// line, heaviest first.
pub(crate) fn report() {
    static LAST_FRAME: AtomicU64 = AtomicU64::new(0);
    if !stages_on() {
        return;
    }
    let frame = crate::frame::current();
    let frames = frame.saturating_sub(LAST_FRAME.swap(frame, Ordering::Relaxed));
    if frames == 0 {
        return;
    }
    let (per_frame, submissions) = take_per_frame(frames);
    let open = OPEN_USES.swap(0, Ordering::Relaxed);
    let most = OPEN_USES_MOST.swap(0, Ordering::Relaxed);
    tracing::info!(
        "{}; open uses {:.1} a frame (at most {most} in one submission); lists translated by {}",
        report_text(frames, &per_frame, submissions),
        open as f64 / frames as f64,
        crate::list::translated_by(),
    );
    crate::host::sendprep::report(frames as f64);
    present_line(frames as f64);
    texture_line(frames as f64);
    crate::pipeline::blobs_writer_line();
    crate::record_stats::window_line(frames);
}

/// Parts of frame generation's present timed with the stages ([`stages_on`];
/// [`present_part`]): the title's thread waiting for its lock, and the swap
/// chain's Present calls on the title's thread and on the frame pacer's
/// (`crate::dlssfg`).
pub(crate) const PRESENT_LOCK: usize = 0;
pub(crate) const PRESENT_TITLE: usize = 1;
pub(crate) const PRESENT_PACER: usize = 2;
const PRESENT_PARTS: usize = 3;

/// Nanoseconds in each part of frame generation's present since the last line.
static PRESENT_NS: [AtomicU64; PRESENT_PARTS] = [const { AtomicU64::new(0) }; PRESENT_PARTS];

/// With the stages timed: part `part` of frame generation's present took
/// the time since `since`.
pub(crate) fn present_part(part: usize, since: Instant) {
    if part < PRESENT_PARTS && stages_on() {
        PRESENT_NS[part].fetch_add(since.elapsed().as_nanos() as u64, Ordering::Relaxed);
    }
}

/// The line of frame generation's present, where it ran since the last.
fn present_line(frames: f64) {
    let ms: [f64; PRESENT_PARTS] =
        std::array::from_fn(|i| PRESENT_NS[i].swap(0, Ordering::Relaxed) as f64 / 1e6 / frames.max(1.0));
    if ms.iter().all(|&m| m == 0.0) {
        return;
    }
    tracing::info!(
        "frame generation's present (HLE_SUBMIT_STAGES), CPU ms per frame: waiting for its lock {:.2}; the swap \
         chain's Present on the title's thread {:.2}, on the frame pacer's {:.2}",
        ms[PRESENT_LOCK],
        ms[PRESENT_TITLE],
        ms[PRESENT_PACER]
    );
}

/// Parts of the `texture_send` stage timed with the stages ([`stages_on`];
/// [`texture_part`]): the mip handles' copies, the texture events' drain,
/// the slots made again that were due, the slots of released textures
/// made null.
pub(crate) const TEXTURE_MIPS: usize = 0;
pub(crate) const TEXTURE_DRAIN: usize = 1;
pub(crate) const TEXTURE_DUE: usize = 2;
pub(crate) const TEXTURE_LINGERED: usize = 3;
/// Of the mip handles' part: the store's look at the card's memory
/// (`crate::mips::submission`).
pub(crate) const TEXTURE_LOOK: usize = 4;
/// Of the mip handles' part: the graphics queue's sends ahead of their list;
/// recording their list (with the host textures made for it); the lists'
/// textures and ops let go; the slots showing their handles made again.
pub(crate) const TEXTURE_MIPS_AHEAD: usize = 5;
pub(crate) const TEXTURE_MIPS_RECORD: usize = 6;
pub(crate) const TEXTURE_MIPS_DROP: usize = 7;
pub(crate) const TEXTURE_MIPS_REMAKE: usize = 8;
/// Of recording the mip handles' list: its close and `ExecuteCommandLists`.
pub(crate) const TEXTURE_MIPS_EXECUTE: usize = 9;
/// Of recording the mip handles' list: working out its commands (the
/// textures' states, and the host textures not made yet).
pub(crate) const TEXTURE_MIPS_PLAN: usize = 10;
const TEXTURE_PARTS: usize = 11;

/// The mip handles' copies recorded since the last line (`Host::mips_send`).
pub(crate) static MIPS_COPIES: AtomicU64 = AtomicU64::new(0);
/// Of them, the card copies of levels a change keeps.
pub(crate) static MIPS_CARD_COPIES: AtomicU64 = AtomicU64::new(0);
/// Of them, the copies the recorder had recorded ahead of the submission.
pub(crate) static MIPS_AHEAD_COPIES: AtomicU64 = AtomicU64::new(0);
/// The host textures the mip handles' list made, not made before it.
pub(crate) static MIPS_MADE: AtomicU64 = AtomicU64::new(0);
/// The texture events' drain: the host textures it made, not made before it,
/// and its copies.
pub(crate) static DRAIN_MADE: AtomicU64 = AtomicU64::new(0);
pub(crate) static DRAIN_COPIES: AtomicU64 = AtomicU64::new(0);
/// The drain's slots kept on released textures (lingering), and its slots
/// mirrored: each counted, and microseconds.
pub(crate) static DRAIN_LINGER: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
pub(crate) static DRAIN_MIRRORS: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];
/// Microseconds the submission waited for the slots made aside
/// (`crate::host` `mirrors_made`).
pub(crate) static DRAIN_MIRRORS_WAITED: AtomicU64 = AtomicU64::new(0);

/// Microseconds in each part of `texture_send` since the last line.
static TEXTURE_US: [AtomicU64; TEXTURE_PARTS] = [const { AtomicU64::new(0) }; TEXTURE_PARTS];

/// With the stages timed ([`stages_on`]): part `part` of `texture_send`
/// took the time since `since`.
pub(crate) fn texture_part(part: usize, since: Instant) {
    if part < TEXTURE_PARTS && stages_on() {
        TEXTURE_US[part].fetch_add(since.elapsed().as_micros() as u64, Ordering::Relaxed);
    }
}

/// The `texture_send` line by part, per frame over `frames` frames.
fn texture_line(frames: f64) {
    let t: [f64; TEXTURE_PARTS] =
        std::array::from_fn(|i| TEXTURE_US[i].swap(0, Ordering::Relaxed) as f64 / 1e3 / frames);
    tracing::info!(
        "texture_send by part (HLE_SUBMIT_STAGES), ms per frame: the mip handles' copies {:.2} (of it the store's \
         look {:.2}; the sends ahead {:.2}, recording {:.2} (working out its commands {:.2} with {:.1} host textures \
         made, its close and execute {:.2}, {:.0} copies a frame, {:.0} of them card copies, {:.0} recorded \
         ahead), letting go {:.2}, slots made again {:.2}), the \
         texture events' drain {:.2} ({:.1} host textures made, {:.0} copies a frame; {:.0} slots kept on released \
         textures, {:.2} ms; {:.0} slots mirrored, {:.2} ms, aside, waited for {:.2} ms), slots made again that \
         were due {:.2}, slots of \
         released textures made null {:.2}",
        t[TEXTURE_MIPS],
        t[TEXTURE_LOOK],
        t[TEXTURE_MIPS_AHEAD],
        t[TEXTURE_MIPS_RECORD],
        t[TEXTURE_MIPS_PLAN],
        MIPS_MADE.swap(0, Ordering::Relaxed) as f64 / frames,
        t[TEXTURE_MIPS_EXECUTE],
        MIPS_COPIES.swap(0, Ordering::Relaxed) as f64 / frames,
        MIPS_CARD_COPIES.swap(0, Ordering::Relaxed) as f64 / frames,
        MIPS_AHEAD_COPIES.swap(0, Ordering::Relaxed) as f64 / frames,
        t[TEXTURE_MIPS_DROP],
        t[TEXTURE_MIPS_REMAKE],
        t[TEXTURE_DRAIN],
        DRAIN_MADE.swap(0, Ordering::Relaxed) as f64 / frames,
        DRAIN_COPIES.swap(0, Ordering::Relaxed) as f64 / frames,
        DRAIN_LINGER[0].swap(0, Ordering::Relaxed) as f64 / frames,
        DRAIN_LINGER[1].swap(0, Ordering::Relaxed) as f64 / 1e3 / frames,
        DRAIN_MIRRORS[0].swap(0, Ordering::Relaxed) as f64 / frames,
        DRAIN_MIRRORS[1].swap(0, Ordering::Relaxed) as f64 / 1e3 / frames,
        DRAIN_MIRRORS_WAITED.swap(0, Ordering::Relaxed) as f64 / 1e3 / frames,
        t[TEXTURE_DUE],
        t[TEXTURE_LINGERED]
    );
}

/// Open uses of buffer objects counted since the last [`report`], and the
/// most in one submission.
static OPEN_USES: AtomicU64 = AtomicU64::new(0);
static OPEN_USES_MOST: AtomicU64 = AtomicU64::new(0);

/// A submission's open uses of buffer objects, each object once
/// (`Host::submit`'s `sent_objects`): counted when the stages are timed.
pub(crate) fn open_uses(n: usize) {
    if TIMED.get().is_none() {
        return;
    }
    OPEN_USES.fetch_add(n as u64, Ordering::Relaxed);
    OPEN_USES_MOST.fetch_max(n as u64, Ordering::Relaxed);
}

/// Whether the stages of `Host::submit` are timed, for the lines of other
/// crates that go with them (`HLE_SUBMIT_STAGES`).
pub fn stages_timed() -> bool {
    stages_on()
}

fn of(place: Place) -> Zone {
    use hle_tracy::location as at;
    if !hle_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match place {
        Place::Lock => at!("submit: the submission lock"),
        Place::Plan => at!("submit: plan_card_order"),
        Place::Blocked => at!("submit: late_blocked"),
        Place::Sweep => at!("submit: sweep"),
        Place::Begin => at!("submit: make_waiting"),
        Place::AskOnce => at!("submit: the write-watch asking"),
        Place::Steps => at!("submit: steps (copies, refreshes, fills)"),
        Place::Preludes => at!("submit: preludes"),
        Place::Flush => at!("submit: flushes"),
        Place::Snapshots => at!("submit: snapshots"),
        Place::PiecesSend => at!("submit: pieces_send"),
        Place::TextureSend => at!("submit: texture_send"),
        Place::OpenUses => at!("submit: open uses"),
        Place::SmallSend => at!("submit: small_send"),
        Place::FeedTake => at!("submit: heap feed take"),
        Place::FeedOrder => at!("submit: heap feed order"),
        Place::CopiesRecorded => at!("submit: copies recorded"),
        Place::CardBefore => at!("submit: card_before"),
        Place::Execute => at!("submit: execute and signal"),
        Place::After => at!("submit: after the send"),
        Place::Sync => at!("submit: waited-for submission"),
        Place::Queue => at!("the title's ExecuteCommandLists"),
        Place::Join => at!("execute_late: join the line"),
        Place::Most => at!("execute_late: the wait under 256 lists"),
        Place::Land => at!("land: lists reset"),
        Place::Release => at!("release_held"),
        Place::Present => at!("the title's present"),
        Place::Signal => at!("the title's queue Signal"),
        Place::Wait => at!("the title's queue Wait"),
        Place::FrameWait => at!("frame event wait"),
    })
}

/// A place's zone and the stage it interrupts, until the guard goes.
#[must_use]
pub(crate) struct Opened {
    zone: Option<Zone>,
    outer: Option<Zone>,
    /// For a submission timed ([`stages_on`]): the timed stage of an outer
    /// submission it interrupted, if any, given back at the end.
    timed: Option<Option<(usize, Instant)>>,
    /// For a submission with the CPU detail (`crate::cpulever::detail`):
    /// when it began, for its thread's sum.
    began: Option<Instant>,
}

/// In `place` until the guard goes.
pub(crate) fn enter(place: Place) -> Opened {
    if !hle_tracy::ON {
        return Opened { zone: None, outer: None, timed: None, began: None };
    }
    let zone = of(place);
    let outer = STAGE.with(|s| s.take());
    Opened { zone: Some(zone), outer, timed: None, began: None }
}

/// `Host::submit` until the guard goes: its first stage is the lock.
pub(crate) fn submission() -> Opened {
    let timed = stages_on().then(|| {
        let outer = TIMED.get();
        timed_to(Some(Place::Lock as usize));
        SUMS[STAGES].fetch_add(1, Ordering::Relaxed);
        outer
    });
    let began = crate::cpulever::detail().then(Instant::now);
    if !hle_tracy::ON {
        return Opened { zone: None, outer: None, timed, began };
    }
    let zone = hle_tracy::zone!("submission");
    let outer = STAGE.with(|s| s.replace(Some(of(Place::Lock))));
    Opened { zone: Some(zone), outer, timed, began }
}

impl Drop for Opened {
    #[allow(clippy::drop_non_drop, reason = "with the profiler built in, these end its zones")]
    fn drop(&mut self) {
        if let Some(began) = self.began.take() {
            crate::cpulever::thread_us(crate::cpulever::TH_SUBMIT, began.elapsed().as_micros() as u64);
        }
        if let Some(outer) = self.timed.take() {
            // The submission's last stage, then the outer one goes on from
            // now (its time inside this one is this one's).
            timed_to(None);
            TIMED.set(outer.map(|(stage, _)| (stage, Instant::now())));
        }
        if !hle_tracy::ON {
            return;
        }
        // Its last stage, then itself, then the stage it interrupted
        // goes on: zones end in the order they began.
        drop(STAGE.with(|s| s.take()));
        drop(self.zone.take());
        let outer = self.outer.take();
        STAGE.with(|s| *s.borrow_mut() = outer);
    }
}

/// The next stage of a submission, timed only: no profiler zone, for the
/// parts of a stage inside functions that are not only called from a
/// submission (outside one it does nothing).
pub(crate) fn part(place: Place) {
    if let Some(stage) = stage_of(place)
        && TIMED.get().is_some()
    {
        timed_to(Some(stage));
    }
}

/// The next stage of a submission (or the next part of a place).
#[allow(clippy::drop_non_drop, reason = "with the profiler built in, this ends its zone")]
pub(crate) fn to(place: Place) {
    if let Some(stage) = stage_of(place)
        && TIMED.get().is_some()
    {
        timed_to(Some(stage));
    }
    if !hle_tracy::ON {
        return;
    }
    drop(STAGE.with(|s| s.take()));
    let next = of(place);
    STAGE.with(|s| *s.borrow_mut() = Some(next));
}

/// A wait or host call, a zone until it goes.
pub(crate) fn within(kind: Kind) -> Zone {
    use hle_tracy::location as at;
    if !hle_tracy::connected() {
        return Zone::off();
    }
    Zone::at(match kind {
        Kind::Landings => at!("wait: landings or the card"),
        Kind::Lock => at!("wait: the submission lock"),
        Kind::Host => at!("host call"),
    })
}

/// `f`, a host call of the layer's own ([`Kind::Host`]).
pub(crate) fn host<R>(f: impl FnOnce() -> R) -> R {
    let _host = within(Kind::Host);
    f()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stage_names_follow_the_places() {
        assert_eq!(stage_of(Place::Lock), Some(0));
        assert_eq!(STAGE_NAMES[stage_of(Place::TextureSend).unwrap()], "texture_send");
        assert_eq!(STAGE_NAMES[stage_of(Place::SmallSend).unwrap()], "small_send");
        assert_eq!(STAGE_NAMES[stage_of(Place::Sync).unwrap()], "waited-for submission");
        assert_eq!(stage_of(Place::Sync), Some(STAGES - 1));
        assert_eq!(STAGE_NAMES[stage_of(Place::OpenUses).unwrap()], "open uses");
        assert_eq!(STAGE_NAMES[stage_of(Place::FeedTake).unwrap()], "heap feed take");
        assert_eq!(STAGE_NAMES[stage_of(Place::FeedOrder).unwrap()], "heap feed order");
        assert_eq!(STAGE_NAMES[stage_of(Place::CopiesRecorded).unwrap()], "copies recorded");
        assert_eq!(stage_of(Place::Queue), None);
        assert_eq!(stage_of(Place::Most), None);
    }

    #[test]
    fn a_stage_counts_from_its_to_until_the_next_and_places_outside_count_nothing() {
        // Its own thread: TIMED is thread-local; SUMS are shared, so only
        // what this test adds is compared (other tests do not time).
        std::thread::spawn(|| {
            let before: Vec<u64> = SUMS.iter().map(|s| s.load(Ordering::Relaxed)).collect();
            TIMED.set(None);
            to(Place::TextureSend);
            assert!(TIMED.get().is_none(), "outside a submission nothing is timed");
            timed_to(Some(Place::Lock as usize));
            std::thread::sleep(std::time::Duration::from_millis(3));
            to(Place::TextureSend);
            to(Place::Most); // not a stage: the stage goes on
            std::thread::sleep(std::time::Duration::from_millis(3));
            timed_to(None);
            let lock = SUMS[0].load(Ordering::Relaxed) - before[0];
            let texture = SUMS[Place::TextureSend as usize].load(Ordering::Relaxed) - before[Place::TextureSend as usize];
            assert!(lock >= 3_000_000, "lock {lock} ns");
            assert!(texture >= 3_000_000, "texture_send {texture} ns");
            assert!(TIMED.get().is_none());
        })
        .join()
        .unwrap();
    }

    /// The cost on a submission: a whole submission's stages timed, as
    /// `Host::submit` goes through them, many times over on a thread of its
    /// own. Bench: `cargo test --locked -p hle-gpu --lib
    /// the_stage_timing_costs_well_under_a_microsecond_a_stage -- --ignored --nocapture`.
    #[test]
    #[ignore = "bench: run on its own, prints the cost"]
    fn the_stage_timing_costs_well_under_a_microsecond_a_stage() {
        const ROUNDS: u32 = 200_000;
        let stages = [
            Place::Plan,
            Place::Blocked,
            Place::Sweep,
            Place::Begin,
            Place::AskOnce,
            Place::Steps,
            Place::Preludes,
            Place::Flush,
            Place::Snapshots,
            Place::PiecesSend,
            Place::TextureSend,
            Place::OpenUses,
            Place::SmallSend,
            Place::FeedTake,
            Place::FeedOrder,
            Place::FeedTake,
            Place::CopiesRecorded,
            Place::CardBefore,
            Place::Execute,
            Place::After,
            Place::Sync,
        ];
        let ns = std::thread::spawn(move || {
            let begun = Instant::now();
            for _ in 0..ROUNDS {
                TIMED.set(None);
                timed_to(Some(Place::Lock as usize));
                for &stage in &stages {
                    to(stage);
                }
                timed_to(None);
            }
            begun.elapsed().as_nanos() as f64
        })
        .join()
        .unwrap();
        let per_submission = ns / f64::from(ROUNDS);
        let per_stage = per_submission / (stages.len() + 2) as f64;
        println!(
            "submission stage timing: {per_submission:.0} ns a submission of {} stages, {per_stage:.1} ns a stage;              at 100 submissions a frame {:.3} ms a frame",
            stages.len() + 1,
            per_submission * 100.0 / 1e6
        );
        assert!(per_stage < 1000.0, "{per_stage} ns a stage");
    }

    #[test]
    fn a_part_times_like_a_stage_and_outside_a_submission_does_nothing() {
        std::thread::spawn(|| {
            let at = Place::FeedOrder as usize;
            let before = SUMS[at].load(Ordering::Relaxed);
            TIMED.set(None);
            part(Place::FeedOrder);
            assert!(TIMED.get().is_none(), "outside a submission nothing is timed");
            open_uses(500);
            timed_to(Some(Place::SmallSend as usize));
            part(Place::FeedOrder);
            assert_eq!(TIMED.get().map(|(s, _)| s), Some(at));
            std::thread::sleep(std::time::Duration::from_millis(2));
            timed_to(None);
            assert!(SUMS[at].load(Ordering::Relaxed) - before >= 2_000_000);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn open_uses_count_only_inside_a_timed_submission_and_keep_the_most() {
        std::thread::spawn(|| {
            TIMED.set(None);
            let before = OPEN_USES.load(Ordering::Relaxed);
            open_uses(1_000_000);
            assert_eq!(OPEN_USES.load(Ordering::Relaxed), before, "outside a submission: not counted");
            timed_to(Some(Place::OpenUses as usize));
            open_uses(7);
            open_uses(3);
            timed_to(None);
            assert!(OPEN_USES.load(Ordering::Relaxed) >= before + 10);
            assert!(OPEN_USES_MOST.load(Ordering::Relaxed) >= 7);
        })
        .join()
        .unwrap();
    }

    #[test]
    fn the_report_lists_the_heaviest_first_and_sums_them() {
        let mut per_frame = [0.0; STAGES];
        per_frame[Place::TextureSend as usize] = 1.5;
        per_frame[Place::SmallSend as usize] = 2.25;
        per_frame[Place::Lock as usize] = 0.001;
        let text = report_text(150, &per_frame, 3.0);
        assert!(text.contains("over 150 frames: 3.75 in 3.0 submissions"), "{text}");
        let small = text.find("small_send 2.25").expect(&text);
        let texture = text.find("texture_send 1.50").expect(&text);
        assert!(small < texture, "{text}");
        assert!(!text.contains("lock"), "{text}");
        assert!(report_text(1, &[0.0; STAGES], 0.0).ends_with("nothing"));
    }
}
