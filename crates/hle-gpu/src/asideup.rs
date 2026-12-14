//! Whole-object uploads written by threads of ours.
//!
//! A buffer object's or a taken buffer's copy that lies in card memory the
//! CPU maps (`crate::shadow`, `HLE_FED_DIRECT=1`) takes title memory's bytes
//! with one write per upload. The title announces an upload from its own
//! threads (a write lock's close, a first use while it records), some of
//! which its frame waits for. Here the announcement only puts the copy in a
//! line, and a thread of ours writes the bytes.
//!
//! **What a submission sees.** On the console the CPU writes the memory the
//! card reads, so the bytes an announcement stands for may be read by the
//! card from then until the lists that use them have run, and the title
//! leaves them alone meanwhile. Read by us a little later, they are the same
//! bytes or later ones. What has to hold is that every upload announced
//! before a host submission's cut is written before its lists are sent:
//! [`Line::cut`], which also writes what nobody has begun, so that a
//! submission never waits for a thread to wake up.
//!
//! **One copy, one writer.** Two announcements of one copy never write it
//! at once: a copy waiting in the line is not put there again (its bytes
//! are yet to be read), and one being written is written once more by the
//! same thread, so the last write has read its bytes after the last
//! announcement.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex, MutexGuard};

/// What the line carries.
pub(crate) trait Job: Send {
    /// Which copy it writes.
    fn key(&self) -> usize;
    /// Its bytes.
    fn len(&self) -> u64;
    /// Writes the copy from title memory as it is now.
    fn write(&self);
}

/// An upload being written.
struct Running {
    key: usize,
    /// The announcement its present write answers.
    number: u64,
    /// The first of those that came while it was being written.
    again: Option<u64>,
}

struct State<J> {
    line: VecDeque<(u64, J)>,
    running: Vec<Running>,
    /// The next announcement's number.
    next: u64,
    /// Threads of ours asleep in [`Line::serve`].
    asleep: usize,
}

pub(crate) struct Line<J> {
    state: Mutex<State<J>>,
    work: Condvar,
    done: Condvar,
}

/// An upload shorter than this is written by the thread that announces it:
/// waking one of ours takes as long.
const INLINE: u64 = 48 << 10;

impl<J: Job> Line<J> {
    pub(crate) const fn new() -> Line<J> {
        Line {
            state: Mutex::new(State { line: VecDeque::new(), running: Vec::new(), next: 0, asleep: 0 }),
            work: Condvar::new(),
            done: Condvar::new(),
        }
    }

    fn lock(&self) -> MutexGuard<'_, State<J>> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The copy of `job` is to be written from title memory, before the
    /// next cut. With `queue`, always left to the line (the caller holds a
    /// lock others wait for); else a short one is written here.
    pub(crate) fn announce(&self, job: J, queue: bool) {
        let key = job.key();
        let mut s = self.lock();
        if s.line.iter().any(|(_, j)| j.key() == key) {
            return;
        }
        let number = s.next;
        s.next += 1;
        if let Some(r) = s.running.iter_mut().find(|r| r.key == key) {
            // The earliest stays: a cut between the two waits for the write
            // that answers it, which answers the later one too.
            r.again.get_or_insert(number);
            return;
        }
        if queue || job.len() >= INLINE {
            s.line.push_back((number, job));
            let wake = s.asleep > 0;
            drop(s);
            if wake {
                self.work.notify_one();
            }
            return;
        }
        self.run(s, number, job);
    }

    /// Writes `job`, and again as long as it is announced meanwhile.
    fn run<'a>(&'a self, mut s: MutexGuard<'a, State<J>>, number: u64, job: J) {
        let key = job.key();
        s.running.push(Running { key, number, again: None });
        loop {
            drop(s);
            job.write();
            s = self.lock();
            let Some(i) = s.running.iter().position(|r| r.key == key) else { break };
            match s.running[i].again.take() {
                Some(later) => s.running[i].number = later,
                None => {
                    s.running.swap_remove(i);
                    break;
                }
            }
            // The write of the earlier number is done.
            self.done.notify_all();
        }
        drop(s);
        self.done.notify_all();
        // (The job last, with no lock held: it may be the copy's last holder.)
        drop(job);
    }

    /// Every upload announced before this call is written when it returns;
    /// those nobody has begun are written here. Returns how many this
    /// thread wrote, and whether it waited for another.
    pub(crate) fn cut(&self) -> (u32, bool) {
        let mut s = self.lock();
        let before = s.next;
        let (mut own, mut waited) = (0, false);
        loop {
            if s.line.front().is_some_and(|(n, _)| *n < before)
                && let Some((number, job)) = s.line.pop_front()
            {
                own += 1;
                self.run(s, number, job);
                s = self.lock();
                continue;
            }
            if !s.running.iter().any(|r| r.number < before || r.again.is_some_and(|n| n < before)) {
                return (own, waited);
            }
            waited = true;
            s = self.done.wait(s).unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The life of a thread of ours: writes what is announced.
    pub(crate) fn serve(&self) -> ! {
        let mut s = self.lock();
        loop {
            if let Some((number, job)) = s.line.pop_front() {
                self.run(s, number, job);
                s = self.lock();
                continue;
            }
            s.asleep += 1;
            s = self.work.wait(s).unwrap_or_else(|e| e.into_inner());
            s.asleep -= 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

    struct Copy {
        key: usize,
        len: u64,
        title: AtomicU64,
        card: AtomicU64,
        writers: AtomicU64,
    }

    struct Test(Arc<Copy>);

    impl Job for Test {
        fn key(&self) -> usize {
            self.0.key
        }
        fn len(&self) -> u64 {
            self.0.len
        }
        fn write(&self) {
            assert_eq!(self.0.writers.fetch_add(1, SeqCst), 0, "two writers of one copy");
            let read = self.0.title.load(SeqCst);
            for _ in 0..200 {
                std::hint::spin_loop();
            }
            self.0.card.store(read, SeqCst);
            self.0.writers.fetch_sub(1, SeqCst);
        }
    }

    fn copy(key: usize, len: u64) -> Arc<Copy> {
        Arc::new(Copy { key, len, title: AtomicU64::new(0), card: AtomicU64::new(0), writers: AtomicU64::new(0) })
    }

    #[test]
    fn without_threads_the_cut_writes_what_waits() {
        let line = Line::new();
        let (a, b) = (copy(1, 1 << 20), copy(2, 1 << 20));
        a.title.store(7, SeqCst);
        line.announce(Test(a.clone()), false);
        line.announce(Test(a.clone()), false);
        b.title.store(9, SeqCst);
        line.announce(Test(b.clone()), false);
        assert_eq!(a.card.load(SeqCst), 0, "left to the line");
        // Later bytes, announced while the copy waits: one write takes them.
        a.title.store(8, SeqCst);
        line.announce(Test(a.clone()), false);
        assert_eq!(line.cut(), (2, false));
        assert_eq!((a.card.load(SeqCst), b.card.load(SeqCst)), (8, 9));
        assert_eq!(line.cut(), (0, false));
    }

    #[test]
    fn a_short_upload_is_written_by_its_announcer_unless_it_holds_a_lock() {
        let line = Line::new();
        let a = copy(1, 64);
        a.title.store(3, SeqCst);
        line.announce(Test(a.clone()), false);
        assert_eq!(a.card.load(SeqCst), 3);
        a.title.store(4, SeqCst);
        line.announce(Test(a.clone()), true);
        assert_eq!(a.card.load(SeqCst), 3);
        line.cut();
        assert_eq!(a.card.load(SeqCst), 4);
    }

    /// Many title threads write their own copies and announce them, some
    /// the same one; submissions cut meanwhile, as the layer's do. What was
    /// announced before a cut is on the card after it, and no copy ever has
    /// two writers.
    #[test]
    fn a_cut_holds_every_upload_announced_before_it() {
        let line: &'static Line<Test> = Box::leak(Box::new(Line::new()));
        for _ in 0..3 {
            std::thread::spawn(|| line.serve());
        }
        let copies: Arc<Vec<_>> =
            Arc::new((0..24).map(|k| copy(k, if k % 3 == 0 { 100 } else { 1 << 20 })).collect());
        std::thread::scope(|scope| {
            for t in 0..6usize {
                let copies = copies.clone();
                scope.spawn(move || {
                    for round in 0..4000usize {
                        let c = &copies[(t * 5 + round * 7) % copies.len()];
                        let value = c.title.fetch_add(1, SeqCst) + 1;
                        line.announce(Test(c.clone()), round % 5 == 0);
                        if round % 11 == t {
                            line.cut();
                            assert!(c.card.load(SeqCst) >= value, "announced before the cut, not written after it");
                        }
                    }
                });
            }
        });
        line.cut();
        for c in copies.iter() {
            assert_eq!(c.card.load(SeqCst), c.title.load(SeqCst));
        }
    }
}
