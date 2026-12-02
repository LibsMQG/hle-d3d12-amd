//! What a step made ahead of a run has done so far (`hle shaders --progress`,
//! `hle warm --progress`), told on stdout for `scripts\play.ps1`, which shows
//! it as bars and keeps it out of a run's log: a line as soon as something
//! changed (at most ten a second), and one every half second when nothing did
//! (its `ms=` goes on, and play.ps1 reckons from it how long is left):
//!
//! `progress step=<step> phase=<phase> done=<n> total=<n> note=<text> ms=<since the start>`
//!
//! `total=0`: not known. `note=-`: none. A last line is written when the
//! step ends.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// How often what is done is looked at: a change is told within this.
const EVERY: Duration = Duration::from_millis(100);
/// A line at least this often, also when nothing changed.
const STILL: Duration = Duration::from_millis(500);

/// A step's progress, told by a thread of its own while it lives; nothing
/// at all when off.
pub(crate) struct Progress {
    told: Option<(Arc<Told>, std::thread::JoinHandle<()>)>,
}

struct Told {
    step: &'static str,
    /// The phase, and a note on it (as `files=3/5`).
    phase: Mutex<(&'static str, String)>,
    done: AtomicU64,
    total: AtomicU64,
    began: Instant,
    over: AtomicBool,
}

impl Told {
    fn new(step: &'static str) -> Told {
        Told {
            step,
            phase: Mutex::new(("start", String::new())),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            began: Instant::now(),
            over: AtomicBool::new(false),
        }
    }

    /// What a line tells, but for the time.
    fn told(&self) -> (&'static str, String, u64, u64) {
        let phase = self.phase.lock().unwrap_or_else(|e| e.into_inner());
        (phase.0, phase.1.clone(), self.done.load(Ordering::Relaxed), self.total.load(Ordering::Relaxed))
    }

    fn line(&self) -> String {
        let phase = self.phase.lock().unwrap_or_else(|e| e.into_inner());
        line(
            self.step,
            phase.0,
            self.done.load(Ordering::Relaxed),
            self.total.load(Ordering::Relaxed),
            &phase.1,
            self.began.elapsed(),
        )
    }
}

/// What the last line told, and when.
#[derive(Default)]
struct Said {
    told: Option<(&'static str, String, u64, u64)>,
    at: Option<Instant>,
}

impl Said {
    /// The line due at `now`, if any: at the first look, when what is told
    /// changed since the last line, or when that line is [`STILL`] old.
    fn due(&mut self, told: &Told, now: Instant) -> Option<String> {
        let what = told.told();
        let changed = self.told.as_ref() != Some(&what);
        let still = self.at.is_none_or(|at| now.saturating_duration_since(at) >= STILL);
        if !changed && !still {
            return None;
        }
        self.told = Some(what);
        self.at = Some(now);
        Some(told.line())
    }
}

/// One line; a note's spaces become `_` (a space ends a field).
fn line(step: &str, phase: &str, done: u64, total: u64, note: &str, since: Duration) -> String {
    let note = if note.is_empty() { "-".to_owned() } else { note.replace(' ', "_") };
    format!(
        "progress step={step} phase={phase} done={done} total={total} note={note} ms={}",
        since.as_millis()
    )
}

impl Progress {
    /// Told from now on if `on`.
    pub(crate) fn new(on: bool, step: &'static str) -> Progress {
        if !on {
            return Progress { told: None };
        }
        let told = Arc::new(Told::new(step));
        let teller = told.clone();
        let spawned = std::thread::Builder::new().name("hle-progress".into()).spawn(move || {
            let mut said = Said::default();
            while !teller.over.load(Ordering::Relaxed) {
                if let Some(line) = said.due(&teller, Instant::now()) {
                    println!("{line}");
                }
                std::thread::park_timeout(EVERY);
            }
        });
        Progress { told: spawned.ok().map(|thread| (told, thread)) }
    }

    /// A new phase of `total` things (0: not known), none of them done yet.
    pub(crate) fn phase(&self, phase: &'static str, total: u64) {
        if let Some((told, _)) = &self.told {
            *told.phase.lock().unwrap_or_else(|e| e.into_inner()) = (phase, String::new());
            told.total.store(total, Ordering::Relaxed);
            told.done.store(0, Ordering::Relaxed);
        }
    }

    /// `n` more done.
    pub(crate) fn add(&self, n: u64) {
        if let Some((told, _)) = &self.told {
            told.done.fetch_add(n, Ordering::Relaxed);
        }
    }

    /// A note on the phase (as `files=3/5`).
    pub(crate) fn note(&self, text: impl FnOnce() -> String) {
        if let Some((told, _)) = &self.told {
            told.phase.lock().unwrap_or_else(|e| e.into_inner()).1 = text();
        }
    }
}

impl Drop for Progress {
    fn drop(&mut self) {
        if let Some((told, thread)) = self.told.take() {
            told.over.store(true, Ordering::Relaxed);
            thread.thread().unpark();
            let _ = thread.join();
            println!("{}", told.line());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_is_one_field_per_word() {
        assert_eq!(
            line("warm", "used", 3, 40, "", Duration::from_millis(1500)),
            "progress step=warm phase=used done=3 total=40 note=- ms=1500"
        );
        assert_eq!(
            line("shaders", "translating", 0, 0, "files 2/5", Duration::ZERO),
            "progress step=shaders phase=translating done=0 total=0 note=files_2/5 ms=0"
        );
    }

    #[test]
    fn off_tells_nothing_and_on_counts() {
        let off = Progress::new(false, "test");
        off.phase("p", 5);
        off.add(1);
        assert!(off.told.is_none());
        let on = Progress::new(true, "test");
        on.phase("p", 5);
        on.add(2);
        on.note(|| "x".into());
        let told = &on.told.as_ref().expect("on").0;
        assert_eq!(told.done.load(Ordering::Relaxed), 2);
        assert!(told.line().starts_with("progress step=test phase=p done=2 total=5 note=x ms="));
    }

    #[test]
    fn a_change_is_told_at_the_next_look_and_a_still_step_every_half_second() {
        let told = Told::new("test");
        let mut said = Said::default();
        let t0 = Instant::now();
        let first = said.due(&told, t0).expect("the first look tells");
        assert!(first.starts_with("progress step=test phase=start done=0 total=0 note=- ms="));
        assert!(said.due(&told, t0 + EVERY).is_none(), "nothing changed, and not half a second yet");
        told.done.fetch_add(1, Ordering::Relaxed);
        let moved = said.due(&told, t0 + 2 * EVERY).expect("one more done is told at the next look");
        assert!(moved.contains(" done=1 "));
        assert!(said.due(&told, t0 + 3 * EVERY).is_none());
        assert!(said.due(&told, t0 + 2 * EVERY + STILL).is_some(), "half a second still: a line all the same");
        assert!(said.due(&told, t0 + 3 * EVERY + STILL).is_none());
        *told.phase.lock().unwrap_or_else(|e| e.into_inner()) = ("next", String::new());
        assert!(said.due(&told, t0 + 4 * EVERY + STILL).is_some(), "a new phase is a change");
        told.phase.lock().unwrap_or_else(|e| e.into_inner()).1 = "files=2/5".into();
        assert!(said.due(&told, t0 + 5 * EVERY + STILL).is_some(), "a new note is a change");
        told.total.store(9, Ordering::Relaxed);
        assert!(said.due(&told, t0 + 6 * EVERY + STILL).is_some(), "a new total is a change");
        assert!(said.due(&told, t0 + 7 * EVERY + STILL).is_none());
    }
}
