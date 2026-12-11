//! Threads kept ready for the heap pass's look at its slots
//! (`crate::draw` `State::heap_buffers`, `HLE_HEAP_PASS_KEPT=0` for the old way).
//!
//! The pass split its slots among threads made anew at every pass
//! (`std::thread::scope`). A thread made on Windows is told to every module
//! of the process before it runs, and in one run's drive the pass's own
//! thread had made most of the views by the time the others began: 5.7 ms
//! of work on four threads took the pass 3.7 ms. Here the threads are made
//! once and wait for a pass.
//!
//! [`Pool::run`] gives one job to up to `helpers` waiting threads and runs
//! it on the caller's thread too. It returns once the caller's run is over
//! and every helper that began has ended, so the job may borrow from the
//! caller's stack as a scoped thread's does; a helper that has not begun by
//! then never takes the job. A job that panics on a helper panics the
//! caller with the same payload once the others have ended.
//!
//! Lock order: [`Pool::turn`], then the state's lock; a job runs with
//! neither of the state's locks held.

use std::sync::{Condvar, Mutex};

/// The job of a run: borrowed from the caller's stack for the run's length.
#[derive(Clone, Copy)]
struct Job(*const (dyn Fn() + Sync));

// SAFETY: the job is `Sync`, so calling it from several threads at once is
// what it allows; the pointer is followed only while the run that gave it
// waits for its helpers ([`Pool::run`]).
unsafe impl Send for Job {}

#[derive(Default)]
struct State {
    /// The job of the run under way.
    job: Option<Job>,
    /// Helpers that may still take it.
    wanted: usize,
    /// Helpers inside it now.
    running: usize,
    /// Threads made.
    threads: usize,
    /// The first panic of a helper in this run.
    panic: Option<Box<dyn std::any::Any + Send>>,
}

pub(crate) struct Pool {
    /// One run at a time.
    turn: Mutex<()>,
    state: Mutex<State>,
    /// A job is there to take.
    wake: Condvar,
    /// The last helper inside the job ended.
    done: Condvar,
    name: &'static str,
}

impl Pool {
    pub(crate) const fn new(name: &'static str) -> Self {
        Self {
            turn: Mutex::new(()),
            state: Mutex::new(State { job: None, wanted: 0, running: 0, threads: 0, panic: None }),
            wake: Condvar::new(),
            done: Condvar::new(),
            name,
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Runs `job` on this thread and on up to `helpers` threads of the
    /// pool, made if there are fewer (a thread that cannot be made is done
    /// without). Returns when every run of it has ended.
    pub(crate) fn run(&'static self, helpers: usize, job: &(dyn Fn() + Sync)) {
        let _turn = self.turn.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: only the lifetime is changed. The pointer is followed by
        // helpers counted in `running`, and `Ended` below does not let this
        // call return, nor unwind, while one is.
        let job_now = Job(unsafe {
            std::mem::transmute::<*const (dyn Fn() + Sync + '_), *const (dyn Fn() + Sync + 'static)>(
                job as *const (dyn Fn() + Sync + '_),
            )
        });
        {
            let mut state = self.state();
            while state.threads < helpers {
                let made = std::thread::Builder::new().name(self.name.into()).spawn(move || self.helper());
                if made.is_err() {
                    break;
                }
                state.threads += 1;
            }
            state.job = Some(job_now);
            state.wanted = helpers.min(state.threads);
            state.panic = None;
        }
        self.wake.notify_all();
        /// The run's end, also when the caller's own run panics: no helper
        /// begins after it, and those inside are waited for.
        struct Ended(&'static Pool);
        impl Drop for Ended {
            fn drop(&mut self) {
                let mut state = self.0.state();
                state.job = None;
                state.wanted = 0;
                while state.running > 0 {
                    state = self.0.done.wait(state).unwrap_or_else(|e| e.into_inner());
                }
            }
        }
        let ended = Ended(self);
        job();
        drop(ended);
        if let Some(panic) = self.state().panic.take() {
            std::panic::resume_unwind(panic);
        }
    }

    fn helper(&'static self) {
        let mut state = self.state();
        loop {
            let job = match state.job {
                Some(job) if state.wanted > 0 => job,
                _ => {
                    state = self.wake.wait(state).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
            };
            state.wanted -= 1;
            state.running += 1;
            drop(state);
            // SAFETY: counted in `running` under the lock while the job was
            // there: its run waits for this count before it ends.
            let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| unsafe { (*job.0)() }));
            state = self.state();
            if let Err(panic) = ran {
                state.panic.get_or_insert(panic);
            }
            state.running -= 1;
            if state.running == 0 {
                self.done.notify_all();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Pool;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

    #[test]
    fn a_job_takes_every_lot_once_and_borrows_from_the_caller() {
        static POOL: Pool = Pool::new("test-pass-pool");
        for round in 0..200usize {
            let items: Vec<usize> = (0..997 + round).collect();
            let next = AtomicUsize::new(0);
            let seen = Mutex::new(Vec::new());
            let job = || {
                let mut mine = Vec::new();
                loop {
                    let from = next.fetch_add(16, Relaxed);
                    if from >= items.len() {
                        break;
                    }
                    mine.extend(items[from..(from + 16).min(items.len())].iter().map(|i| i * 2));
                }
                seen.lock().unwrap().extend(mine);
            };
            POOL.run(3, &job);
            let mut seen = seen.into_inner().unwrap();
            seen.sort_unstable();
            assert_eq!(seen, items.iter().map(|i| i * 2).collect::<Vec<_>>());
        }
    }

    #[test]
    fn with_no_helpers_the_caller_does_it_all() {
        static POOL: Pool = Pool::new("test-pass-pool-alone");
        let runs = AtomicUsize::new(0);
        POOL.run(0, &|| {
            runs.fetch_add(1, Relaxed);
        });
        assert_eq!(runs.load(Relaxed), 1);
    }

    #[test]
    fn a_helpers_panic_reaches_the_caller_and_the_pool_works_after() {
        static POOL: Pool = Pool::new("test-pass-pool-panic");
        let main = std::thread::current().id();
        // Until a helper has taken the job and panicked: the caller's own
        // run waits for that, so the panic is a helper's.
        let panicked = std::sync::atomic::AtomicBool::new(false);
        let caught = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            POOL.run(2, &|| {
                if std::thread::current().id() != main {
                    if !panicked.swap(true, Relaxed) {
                        panic!("a helper's");
                    }
                } else {
                    while !panicked.load(Relaxed) {
                        std::thread::yield_now();
                    }
                }
            });
        }));
        assert!(caught.is_err());
        let runs = AtomicUsize::new(0);
        POOL.run(2, &|| {
            runs.fetch_add(1, Relaxed);
        });
        assert!((1..=3).contains(&runs.load(Relaxed)));
    }
}
