//! One maker at a time, for upload memory that several threads lack at once.
//!
//! A block of memory is a driver call (`CreateHeap` of 128 MiB: about 10 ms
//! on an RX 7900 XTX, up to 90 ms when the free RAM holds file pages:
//! `crate::heaps`, "Small heaps of the PC's memory"). Textures arrive in bursts, so a dozen threads found
//! the same block full in the same moment and each made one, of which one
//! was kept: the driver takes such calls one after another (about 200 ms
//! for twelve of them), and a thread of the title's waited behind them all,
//! which the player saw as a hitch of about a second.
//!
//! [`find_or_make`] gives the making to one thread. Whether there is room
//! and who makes more are decided in the same section of the same lock, so
//! two threads are never given the same making. The others wait, look again
//! when they are woken, and one of them makes more only if what was made is
//! full already.
//!
//! **Nobody waits for good.** The maker holds no lock while it makes, and
//! needs none a waiting thread holds. Its turn ends when the memory is
//! installed, when it could not be made, and when it panics ([`Over`]), and
//! each time every waiting thread is woken. A maker that does not come back
//! loses its turn to the next thread after [`LONGEST`], and no thread waits
//! longer than that in all: it then makes its own, as all did before.
//!
//! `HLE_ONE_MAKER=0` has every thread make its own again.

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// The longest a thread waits for others' making, and a maker keeps its
/// turn. Far above what one making takes (25 ms the longest measured of a
/// small heap, 155 ms of a large one while the world loaded).
pub(crate) const LONGEST: Duration = Duration::from_millis(250);

/// Whether one thread makes what several lack (module comment):
/// `HLE_ONE_MAKER` unset or anything but `0`/`off`. Read once.
pub(crate) fn one_maker() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        !matches!(hle_core::switch::word("HLE_ONE_MAKER", &["0", "off", "1", "on"]), Some("0" | "off"))
    })
}

/// Whose turn it is to make: kept beside what is made, under its lock.
pub(crate) struct Turn {
    /// The making under way: its number and when it began.
    making: Option<(u64, Instant)>,
    /// The number of the last one.
    last: u64,
}

/// What a thread that found no room does next.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    /// It makes, under this number.
    Make(u64),
    /// Another makes: it waits, at most this long, and looks again.
    Wait(Duration),
    /// It has waited long enough: it makes its own, with no turn.
    Alone,
}

impl Turn {
    pub(crate) const fn new() -> Turn {
        Turn { making: None, last: 0 }
    }

    /// The caller found no room in this same lock section and has waited
    /// `waited` so far.
    fn step(&mut self, now: Instant, waited: Duration) -> Step {
        if waited >= LONGEST {
            return Step::Alone;
        }
        if let Some((_, since)) = self.making {
            let at_it = now.saturating_duration_since(since);
            if at_it < LONGEST {
                return Step::Wait(LONGEST - at_it.max(waited));
            }
        }
        self.last += 1;
        self.making = Some((self.last, now));
        Step::Make(self.last)
    }

    /// Making `number` is over. One whose turn went to another meanwhile
    /// ends nothing.
    fn over(&mut self, number: u64) {
        if self.making.is_some_and(|(n, _)| n == number) {
            self.making = None;
        }
    }
}

impl Default for Turn {
    fn default() -> Turn {
        Turn::new()
    }
}

/// What happened at one place since the last report ([`report`]).
pub(crate) struct Tally {
    made: AtomicU64,
    made_us: AtomicU64,
    made_longest: AtomicU64,
    waits: AtomicU64,
    waited_us: AtomicU64,
    waited_longest: AtomicU64,
    alone: AtomicU64,
    /// Taken made ahead (the arenas).
    ahead: AtomicU64,
}

impl Tally {
    const fn new() -> Tally {
        #[allow(clippy::declare_interior_mutable_const, reason = "each use is a new counter")]
        const ZERO: AtomicU64 = AtomicU64::new(0);
        Tally {
            made: ZERO,
            made_us: ZERO,
            made_longest: ZERO,
            waits: ZERO,
            waited_us: ZERO,
            waited_longest: ZERO,
            alone: ZERO,
            ahead: ZERO,
        }
    }

    fn made(&self, took: Duration) {
        let us = took.as_micros() as u64;
        self.made.fetch_add(1, Relaxed);
        self.made_us.fetch_add(us, Relaxed);
        self.made_longest.fetch_max(us, Relaxed);
    }

    fn waited(&self, since: Option<Instant>) {
        let Some(since) = since else { return };
        let us = since.elapsed().as_micros() as u64;
        self.waits.fetch_add(1, Relaxed);
        self.waited_us.fetch_add(us, Relaxed);
        self.waited_longest.fetch_max(us, Relaxed);
    }

    /// Made since the last report.
    #[cfg(test)]
    pub(crate) fn made_now(&self) -> u64 {
        self.made.load(Relaxed)
    }

    /// One was there, made ahead, when it was needed.
    pub(crate) fn taken_ahead(&self) {
        self.ahead.fetch_add(1, Relaxed);
    }
}

/// The blocks of `crate::heaps`.
pub(crate) static BLOCKS: Tally = Tally::new();
/// The arenas `crate::texevents` cuts upload memory from.
pub(crate) static ARENAS: Tally = Tally::new();

/// `HLE_LOG_MAKERS=1`: [`report`] and [`slow`].
fn reports() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    hle_core::logging::report_on(&ON, "HLE_LOG_MAKERS")
}

/// A making of memory the log names when it lasts [`SLOW`] or longer, from
/// [`slow`] until it is dropped: in game one could hold its thread for about
/// 100 ms, which is a frame the player sees.
pub(crate) struct Slow(&'static str, Instant);

const SLOW: Duration = Duration::from_millis(15);

/// `None` without `HLE_LOG_MAKERS=1`.
pub(crate) fn slow(what: &'static str) -> Option<Slow> {
    reports().then(|| Slow(what, Instant::now()))
}

impl Drop for Slow {
    fn drop(&mut self) {
        let took = self.1.elapsed();
        if took >= SLOW {
            let thread = std::thread::current();
            tracing::info!(
                "slow making of memory: {} took {:.1} ms on thread \"{}\"",
                self.0,
                took.as_secs_f64() * 1e3,
                thread.name().unwrap_or("the title's")
            );
        }
    }
}

/// With `HLE_LOG_MAKERS=1`, at the frame-rate line: what was made and
/// waited for since the last one, when anything was.
pub(crate) fn report() {
    if !reports() {
        return;
    }
    for (what, t) in [("memory blocks", &BLOCKS), ("texture upload arenas", &ARENAS)] {
        let take = |n: &AtomicU64| n.swap(0, Relaxed);
        let (made, waits, alone, ahead) = (take(&t.made), take(&t.waits), take(&t.alone), take(&t.ahead));
        let ms = |n: &AtomicU64| take(n) as f64 / 1e3;
        let (made_ms, made_most, waited_ms, waited_most) =
            (ms(&t.made_us), ms(&t.made_longest), ms(&t.waited_us), ms(&t.waited_longest));
        if made + waits + alone + ahead > 0 {
            tracing::info!(
                "{what} (HLE_ONE_MAKER): {made} made in {made_ms:.1} ms (the longest {made_most:.1}), {waits} threads \
                 waited for one, {waited_ms:.1} ms in all (the longest {waited_most:.1}), {alone} gave up waiting, \
                 {ahead} taken made ahead"
            );
        }
    }
}

/// Ends a maker's turn however the making ends, and wakes the waiting
/// threads.
struct Over<'a, S, F: Fn(&mut S) -> &mut Turn> {
    lock: &'a Mutex<S>,
    woken: &'a Condvar,
    turn: &'a F,
    /// Its turn's number until that has ended.
    number: Option<u64>,
}

impl<S, F: Fn(&mut S) -> &mut Turn> Drop for Over<'_, S, F> {
    fn drop(&mut self) {
        if let Some(number) = self.number.take() {
            (self.turn)(&mut self.lock.lock().unwrap_or_else(|e| e.into_inner())).over(number);
            self.woken.notify_all();
        }
    }
}

/// What `look` finds under `lock`; where it finds nothing, what `install`
/// gives of what `make` made. `make` runs with no lock held, in one thread
/// at a time (with `one`; module comment), and `None` from it is the
/// answer: no memory. `look` may run several times, until it finds
/// something; `install` runs once, and takes the caller's share before any
/// waiting thread looks. What is to be let go outside the lock goes back in
/// the result.
///
/// `woken` belongs to `lock` and `turn`: one for each thing made.
pub(crate) fn find_or_make<S, T, M>(
    one: bool,
    lock: &Mutex<S>,
    woken: &Condvar,
    tally: &Tally,
    turn: impl Fn(&mut S) -> &mut Turn,
    mut look: impl FnMut(&mut S) -> Option<T>,
    make: impl FnOnce() -> Option<M>,
    install: impl FnOnce(&mut S, M) -> T,
) -> Option<T> {
    let mut since: Option<Instant> = None;
    let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
    let number = loop {
        if let Some(found) = look(&mut state) {
            drop(state);
            tally.waited(since);
            return Some(found);
        }
        if !one {
            break None;
        }
        let now = Instant::now();
        let waited = since.map_or(Duration::ZERO, |s| now.saturating_duration_since(s));
        match turn(&mut state).step(now, waited) {
            Step::Make(number) => break Some(number),
            Step::Alone => {
                tally.alone.fetch_add(1, Relaxed);
                break None;
            }
            Step::Wait(most) => {
                since.get_or_insert(now);
                state = woken.wait_timeout(state, most).unwrap_or_else(|e| e.into_inner()).0;
            }
        }
    };
    let mut over = Over { lock, woken, turn: &turn, number };
    drop(state);
    tally.waited(since);
    let began = Instant::now();
    let made = make()?;
    tally.made(began.elapsed());
    let mut state = lock.lock().unwrap_or_else(|e| e.into_inner());
    let share = install(&mut state, made);
    if let Some(number) = over.number.take() {
        turn(&mut state).over(number);
        drop(state);
        woken.notify_all();
    }
    Some(share)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::{Arc, Barrier, mpsc};

    /// Blocks of `SHARES` shares each: what the threads of a test take from.
    #[derive(Default)]
    struct Blocks {
        left: usize,
        turn: Turn,
    }

    const SHARES: usize = 4;
    const THREADS: usize = 12;

    struct Place {
        lock: Mutex<Blocks>,
        woken: Condvar,
        tally: Tally,
    }

    impl Place {
        fn new() -> Arc<Place> {
            Arc::new(Place { lock: Mutex::new(Blocks::default()), woken: Condvar::new(), tally: Tally::new() })
        }

        fn take(&self, one: bool, make: impl FnOnce() -> Option<()>) -> Option<()> {
            find_or_make(
                one,
                &self.lock,
                &self.woken,
                &self.tally,
                |b| &mut b.turn,
                |b| (b.left > 0).then(|| b.left -= 1),
                make,
                |b, ()| b.left += SHARES - 1,
            )
        }
    }

    /// `THREADS` threads at once, each running `f` with its number; their answers.
    fn together<R: Send + 'static>(f: impl Fn(usize) -> R + Send + Sync + 'static) -> Vec<R> {
        let (f, start) = (Arc::new(f), Arc::new(Barrier::new(THREADS)));
        let threads: Vec<_> = (0..THREADS)
            .map(|i| {
                let (f, start) = (f.clone(), start.clone());
                std::thread::spawn(move || {
                    start.wait();
                    f(i)
                })
            })
            .collect();
        threads.into_iter().map(|t| t.join().expect("a thread of the test")).collect()
    }

    #[test]
    fn a_burst_makes_only_what_it_fills_and_one_at_a_time() {
        for _ in 0..50 {
            let place = Place::new();
            let (makes, now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
            let (p, m, n, x) = (place.clone(), makes.clone(), now.clone(), most.clone());
            let got = together(move |_| {
                p.take(true, || {
                    x.fetch_max(n.fetch_add(1, Relaxed) + 1, Relaxed);
                    m.fetch_add(1, Relaxed);
                    std::thread::sleep(Duration::from_millis(1));
                    n.fetch_sub(1, Relaxed);
                    Some(())
                })
            });
            assert!(got.iter().all(Option::is_some), "every thread has its share");
            assert_eq!(makes.load(Relaxed), THREADS / SHARES, "no block made twice");
            assert_eq!(most.load(Relaxed), 1, "one making at a time");
            let left = place.lock.lock().unwrap();
            assert_eq!(left.left, 0);
            assert!(left.turn.making.is_none(), "the turn is free again");
        }
    }

    #[test]
    fn switched_off_every_thread_makes_its_own() {
        let place = Place::new();
        let makes = Arc::new(AtomicUsize::new(0));
        let (p, m) = (place.clone(), makes.clone());
        // Each making lasts until all have begun one: only possible with no turns.
        let all = Arc::new(Barrier::new(THREADS));
        let got = together(move |_| {
            p.take(false, || {
                m.fetch_add(1, Relaxed);
                all.wait();
                Some(())
            })
        });
        assert!(got.iter().all(Option::is_some));
        assert_eq!(makes.load(Relaxed), THREADS);
    }

    #[test]
    fn a_making_that_fails_leaves_nobody_waiting() {
        let place = Place::new();
        let began = Instant::now();
        let p = place.clone();
        let got = together(move |_| p.take(true, || None));
        assert!(got.iter().all(Option::is_none), "each was told there is no memory");
        assert!(began.elapsed() < LONGEST, "none waited the longest wait: {:?}", began.elapsed());
        assert!(place.lock.lock().unwrap().turn.making.is_none());
        // And the next one may make again.
        assert!(place.take(true, || Some(())).is_some());
    }

    #[test]
    fn a_maker_that_panics_gives_its_turn_to_the_next() {
        let place = Place::new();
        let first = Arc::new(AtomicUsize::new(0));
        let began = Instant::now();
        let p = place.clone();
        let got = together(move |_| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                p.take(true, || {
                    if first.fetch_add(1, Relaxed) == 0 {
                        std::thread::sleep(Duration::from_millis(5));
                        panic!("the maker of this test panics");
                    }
                    Some(())
                })
            }))
        });
        assert_eq!(got.iter().filter(|r| r.is_err()).count(), 1);
        assert_eq!(got.iter().filter(|r| matches!(r, Ok(Some(())))).count(), THREADS - 1);
        assert!(began.elapsed() < LONGEST, "woken by the panic, not by the longest wait: {:?}", began.elapsed());
    }

    #[test]
    fn a_maker_that_never_comes_back_holds_the_others_the_longest_wait_at_most() {
        let place = Place::new();
        let (let_go, stuck) = mpsc::channel::<()>();
        let (in_it, inside) = mpsc::channel();
        let p = place.clone();
        let lost = std::thread::spawn(move || {
            p.take(true, || {
                in_it.send(()).unwrap();
                let _ = stuck.recv();
                Some(())
            })
        });
        inside.recv().unwrap();
        let p = place.clone();
        let waits = together(move |_| {
            let began = Instant::now();
            assert!(p.take(true, || Some(())).is_some());
            began.elapsed()
        });
        let most = waits.iter().max().unwrap();
        assert!(*most < LONGEST * 3, "they went on without it: {most:?}");
        // Its turn went to another: those that come after do not wait for it.
        let began = Instant::now();
        for _ in 0..SHARES * 2 {
            assert!(place.take(true, || Some(())).is_some());
        }
        assert!(began.elapsed() < LONGEST, "{:?}", began.elapsed());
        // It comes back after all: its memory is used, and it ends nobody's turn.
        let_go.send(()).unwrap();
        assert!(lost.join().unwrap().is_some());
        assert!(place.lock.lock().unwrap().turn.making.is_none());
    }

    #[test]
    fn a_turn_is_given_once_and_ended_only_by_its_own_number() {
        let start = Instant::now();
        let mut turn = Turn::new();
        assert_eq!(turn.step(start, Duration::ZERO), Step::Make(1));
        assert_eq!(turn.step(start, Duration::ZERO), Step::Wait(LONGEST));
        let later = start + Duration::from_millis(100);
        assert_eq!(turn.step(later, Duration::from_millis(40)), Step::Wait(LONGEST - Duration::from_millis(100)));
        assert_eq!(turn.step(later, Duration::from_millis(240)), Step::Wait(Duration::from_millis(10)));
        assert_eq!(turn.step(later, LONGEST), Step::Alone);
        // Past the longest the turn goes on to the next, once.
        assert_eq!(turn.step(start + LONGEST, Duration::ZERO), Step::Make(2));
        assert_eq!(turn.step(start + LONGEST, Duration::ZERO), Step::Wait(LONGEST));
        turn.over(1);
        assert_eq!(turn.step(start + LONGEST, Duration::ZERO), Step::Wait(LONGEST), "the late one ends nothing");
        turn.over(2);
        assert_eq!(turn.step(start + LONGEST, Duration::ZERO), Step::Make(3));
    }
}
