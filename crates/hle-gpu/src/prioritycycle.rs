//! `HLE_LIST_PRIORITY_CYCLE=<seconds>` (off): within one run, the level of
//! the threads of ours a submission waits for ([`crate::turns`]) changes
//! every so many seconds, at a present, among three phases:
//! - `A`: HIGHEST, no boost (the default);
//! - `B`: ABOVE_NORMAL, no boost (`HLE_LIST_PRIORITY=above`);
//! - `C`: ABOVE_NORMAL with the boost (`HLE_LIST_BOOST=1` too).
//!
//! The phases go in blocks of three, each block shuffled (a fixed seed,
//! logged), so that none always comes after the same one. Separate runs
//! differ by some ±5 ms with nothing changed; phases side by side in one
//! place do not. At the end of each phase one line, `priority cycle: ...`,
//! says the rows of the run's frame time file (`HLE_FRAMETIMES`, from 0)
//! that are its own, and what it drew. While it is on, `HLE_LIST_PRIORITY`
//! and `HLE_LIST_BOOST` are not looked at.
//!
//! `HLE_LEVER_CYCLE=<seconds>` (off) goes through the same phases with
//! another lever, the window in which a wait on a fast event watches for
//! its signal (`HLE_FAST_EVENT_US`, which must be on): `A` the window set,
//! `B` [`SHORT_US`], `C` none, the wait straight to the kernel. The threads
//! above stay at HIGHEST with no boost in all three. With both switches set
//! this one is the cycle.

use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Phase {
    A,
    B,
    C,
}

impl Phase {
    const ALL: [Phase; 3] = [Phase::A, Phase::B, Phase::C];

    pub(crate) fn boosts(self) -> bool {
        self == Phase::C
    }

    /// Whether its level is HIGHEST (else ABOVE_NORMAL).
    pub(crate) fn highest(self) -> bool {
        self == Phase::A
    }
}

/// The seed of the order of every run: the orders can be compared.
const SEED: u64 = 0x9E37_79B9_7F4A_7C15;

/// The next block: the three phases once each, shuffled.
fn block(seed: &mut u64) -> [Phase; 3] {
    let mut next = |n: u64| {
        // xorshift64
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        (*seed >> 32) % n
    };
    let mut order = Phase::ALL;
    for i in (1..order.len()).rev() {
        order.swap(i, next(i as u64 + 1) as usize);
    }
    order
}

/// The seconds of a phase, if the cycle is on.
fn parse(value: Option<&str>) -> Option<u64> {
    value.and_then(|v| v.trim().parse::<u64>().ok()).filter(|&s| s > 0)
}

/// What a run's phases change.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Cycle {
    /// The level of the threads a submission waits for.
    Priority { seconds: u64 },
    /// The fast events' window; `us` is the one set.
    Window { seconds: u64, us: u32 },
}

impl Cycle {
    fn from_settings(lever: Option<&str>, priority: Option<&str>, fast_event: Option<&str>) -> Option<Cycle> {
        if let Some(seconds) = parse(lever) {
            // (Asked for without the fast events: no cycle at all.)
            let us = fast_event_us(fast_event);
            return (us != 0).then_some(Cycle::Window { seconds, us });
        }
        parse(priority).map(|seconds| Cycle::Priority { seconds })
    }

    fn seconds(self) -> u64 {
        match self {
            Cycle::Priority { seconds } | Cycle::Window { seconds, .. } => seconds,
        }
    }
}

/// The longest window of a fast event.
const MOST_US: u32 = 200;

/// The window of the fast events in a value of `HLE_FAST_EVENT_US`; 0: off.
pub fn fast_event_us(value: Option<&str>) -> u32 {
    value.and_then(|v| v.trim().parse::<u32>().ok()).map_or(0, |us| us.min(MOST_US))
}

/// Phase B's window of `HLE_LEVER_CYCLE`.
const SHORT_US: u32 = 20;

fn window_of(phase: Phase, set: u32) -> u32 {
    match phase {
        Phase::A => set,
        Phase::B => SHORT_US.min(set),
        Phase::C => 0,
    }
}

/// The run's cycle, if one is on.
fn cycle() -> Option<Cycle> {
    static CYCLE: OnceLock<Option<Cycle>> = OnceLock::new();
    *CYCLE.get_or_init(|| {
        let var = |name: &str| std::env::var(name).ok();
        let (lever, priority) = (var("HLE_LEVER_CYCLE"), var("HLE_LIST_PRIORITY_CYCLE"));
        let cycle = Cycle::from_settings(lever.as_deref(), priority.as_deref(), var("HLE_FAST_EVENT_US").as_deref());
        if cycle.is_some() {
            PHASE.store(block(&mut { SEED })[0] as u8, Relaxed);
        }
        let seed = format_args!("{SEED:#x}").to_string();
        match cycle {
            Some(Cycle::Priority { seconds }) => tracing::info!(
                seconds,
                seed,
                "priority cycle: the level of the threads that translate changes by phase (HLE_LIST_PRIORITY_CYCLE; \
                 HLE_LIST_PRIORITY and HLE_LIST_BOOST are not looked at)"
            ),
            Some(Cycle::Window { seconds, us }) => tracing::info!(
                seconds,
                seed,
                a_us = window_of(Phase::A, us),
                b_us = window_of(Phase::B, us),
                c_us = window_of(Phase::C, us),
                "priority cycle: the window of the fast events changes by phase (HLE_LEVER_CYCLE; the threads that \
                 translate stay at HIGHEST, and HLE_LIST_PRIORITY, HLE_LIST_BOOST and HLE_LIST_PRIORITY_CYCLE are not \
                 looked at)"
            ),
            None if parse(lever.as_deref()).is_some() => {
                tracing::warn!("priority cycle: not started, HLE_LEVER_CYCLE needs HLE_FAST_EVENT_US above 0");
            }
            None => {}
        }
        cycle
    })
}

static PHASE: AtomicU8 = AtomicU8::new(0);

fn phase_now() -> Phase {
    Phase::ALL[usize::from(PHASE.load(Relaxed)).min(2)]
}

/// The phase now of the levels' cycle (`HLE_LIST_PRIORITY_CYCLE`); `None`
/// with that cycle off.
pub(crate) fn phase() -> Option<Phase> {
    matches!(cycle(), Some(Cycle::Priority { .. })).then(phase_now)
}

/// Whether the levels' cycle is on.
pub(crate) fn levels_change() -> bool {
    matches!(cycle(), Some(Cycle::Priority { .. }))
}

/// Whether the windows' cycle is on (`HLE_LEVER_CYCLE`): the levels stay.
pub(crate) fn levels_held() -> bool {
    matches!(cycle(), Some(Cycle::Window { .. }))
}

/// [`WINDOW_US`] before the first look at the cycle.
const UNREAD: u32 = u32::MAX;
/// [`WINDOW_US`] without `HLE_LEVER_CYCLE`.
const NOT_CHANGED: u32 = u32::MAX - 1;
/// The fast events' window in this phase.
static WINDOW_US: AtomicU32 = AtomicU32::new(UNREAD);

/// The window a wait on a fast event is to watch for now: `set`
/// (`HLE_FAST_EVENT_US`), or the phase's with `HLE_LEVER_CYCLE`. 0: not at
/// all. One load a wait.
pub fn fast_event_window_us(set: u32) -> u32 {
    match WINDOW_US.load(Relaxed) {
        UNREAD => {
            let now = match cycle() {
                Some(Cycle::Window { us, .. }) => window_of(phase_now(), us),
                _ => NOT_CHANGED,
            };
            // (Not over a phase's that came meanwhile.)
            let _ = WINDOW_US.compare_exchange(UNREAD, now, Relaxed, Relaxed);
            if now == NOT_CHANGED { set } else { now }
        }
        NOT_CHANGED => set,
        us => us,
    }
}

/// Boosts done, and level changes Windows refused, since the start.
pub(crate) static RAISED: AtomicU64 = AtomicU64::new(0);
pub(crate) static SET_FAILED: AtomicU64 = AtomicU64::new(0);

/// What the running counts stood at.
#[derive(Clone, Copy)]
struct Counts {
    rows: Option<u64>,
    draws: u64,
    /// The card's idle microseconds; `None` while its clock does not watch.
    idle_us: Option<u64>,
    raised: u64,
    failed: u64,
}

struct State {
    seed: u64,
    block: u64,
    order: [Phase; 3],
    at: usize,
    since: Instant,
    frames: u64,
    start: Counts,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

/// At each present, after its row of the frame time file is written.
pub(crate) fn presented(now: Instant) {
    let Some(cycle) = cycle() else {
        return;
    };
    let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(s) = state.as_mut() else {
        let mut seed = SEED;
        let order = block(&mut seed);
        *state = Some(State { seed, block: 0, order, at: 0, since: now, frames: 0, start: counts() });
        return;
    };
    s.frames += 1;
    let lasted = now.saturating_duration_since(s.since);
    if lasted < Duration::from_secs(cycle.seconds()) {
        return;
    }
    let end = counts();
    tracing::info!("{}", line(s.block, s.order[s.at], s.frames, lasted, s.start, end));
    s.at += 1;
    if s.at == s.order.len() {
        s.at = 0;
        s.block += 1;
        s.order = block(&mut s.seed);
    }
    let next = s.order[s.at];
    PHASE.store(next as u8, Relaxed);
    (s.since, s.frames, s.start) = (now, 0, end);
    drop(state);
    match cycle {
        Cycle::Priority { .. } => crate::turns::relevel(),
        Cycle::Window { us, .. } => WINDOW_US.store(window_of(next, us), Relaxed),
    }
}

fn counts() -> Counts {
    Counts {
        rows: crate::frametimes::rows(),
        draws: crate::draw::drawn(),
        idle_us: crate::host::card_idle_total_us(),
        raised: RAISED.load(Relaxed),
        failed: SET_FAILED.load(Relaxed),
    }
}

/// The phase's line, in the fixed form its reader parses. `na` where a
/// value is not to be had.
fn line(block: u64, phase: Phase, frames: u64, lasted: Duration, start: Counts, end: Counts) -> String {
    let na = || "na".to_owned();
    let ms = lasted.as_secs_f64() * 1000.0;
    let per_frame = |v: u64| if frames == 0 { na() } else { format!("{:.2}", v as f64 / frames as f64) };
    let (first, last) = match (start.rows, end.rows) {
        (Some(a), Some(b)) if b > a => (a.to_string(), (b - 1).to_string()),
        _ => (na(), na()),
    };
    let busy = match (start.idle_us, end.idle_us) {
        (Some(a), Some(b)) if ms > 0.0 => {
            format!("{:.1}", (100.0 * (1.0 - b.saturating_sub(a) as f64 / 1000.0 / ms)).clamp(0.0, 100.0))
        }
        _ => na(),
    };
    format!(
        "priority cycle: block={block} phase={phase:?} first_frame={first} last_frame={last} ms={ms:.1} draws={} \
         card_busy={busy} raised={} set_failed={}",
        per_frame(end.draws.saturating_sub(start.draws)),
        per_frame(end.raised - start.raised),
        end.failed - start.failed,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_block_has_every_phase_once_and_the_orders_vary() {
        let mut seed = SEED;
        let blocks: Vec<_> = (0..60).map(|_| block(&mut seed)).collect();
        for b in &blocks {
            for p in Phase::ALL {
                assert_eq!(b.iter().filter(|&&q| q == p).count(), 1, "{b:?}");
            }
        }
        for p in Phase::ALL {
            assert!(blocks.iter().any(|b| b[0] == p), "{p:?} opens a block somewhere");
        }
    }

    #[test]
    fn the_cycle_is_off_unless_given_seconds() {
        for off in [None, Some(""), Some("0"), Some("x"), Some("-3")] {
            assert_eq!(parse(off), None, "{off:?}");
        }
        assert_eq!(parse(Some(" 10 ")), Some(10));
    }

    #[test]
    fn the_settings_pick_one_cycle() {
        let pick = Cycle::from_settings;
        assert_eq!(pick(None, None, Some("50")), None);
        assert_eq!(pick(Some("0"), None, Some("50")), None);
        assert_eq!(pick(None, Some("10"), None), Some(Cycle::Priority { seconds: 10 }));
        assert_eq!(pick(Some("10"), None, Some("50")), Some(Cycle::Window { seconds: 10, us: 50 }));
        assert_eq!(pick(Some("10"), Some("7"), Some("50")), Some(Cycle::Window { seconds: 10, us: 50 }), "the lever's wins");
        for off in [None, Some("0"), Some("x")] {
            assert_eq!(pick(Some("10"), Some("7"), off), None, "no fast events, no cycle");
        }
    }

    #[test]
    fn each_phase_has_its_window() {
        assert_eq!(Phase::ALL.map(|p| window_of(p, 50)), [50, 20, 0]);
        assert_eq!(Phase::ALL.map(|p| window_of(p, 10)), [10, 10, 0]);
        // No switch set here: the window set is the one used.
        assert_eq!(fast_event_window_us(50), 50);
        assert_eq!(fast_event_window_us(100), 100);
    }

    #[test]
    fn the_line_has_its_fixed_form_and_na_for_what_is_missing() {
        let at = |rows, draws, idle_us, raised| Counts { rows, draws, idle_us, raised, failed: 0 };
        let (a, b) = (at(Some(100), 0, Some(0), 2), at(Some(400), 3_000_000, Some(1_000_000), 32));
        assert_eq!(
            line(3, Phase::C, 300, Duration::from_secs(10), a, b),
            "priority cycle: block=3 phase=C first_frame=100 last_frame=399 ms=10000.0 draws=10000.00 card_busy=90.0 raised=0.10 set_failed=0"
        );
        let none = at(None, 0, None, 0);
        let said = line(0, Phase::A, 0, Duration::from_secs(10), none, none);
        assert!(said.contains("first_frame=na last_frame=na") && said.contains("draws=na card_busy=na raised=na"), "{said}");
    }
}
