//! Work for a list that a thread of ours does while the title records on:
//! the pass over the heap's buffer views (`crate::draw`), which took 12 to 17
//! ms of one recording thread at the frame's first list that needs it, with
//! the submission of that list, and of those behind it, waiting.
//! `HLE_HEAP_PASS_ASIDE=0`: done where it is needed, as before.
//!
//! What it finds are refreshes of host copies, which are steps of the list
//! for its submission, and what it makes are descriptors, which the card
//! reads when the list runs: both are there when the list is closed
//! (`HostList::close` waits), and the refreshes stand at the place in the
//! list's steps where the pass was begun.

use super::*;

/// A host copy, and the title memory of it (from, to).
pub(crate) type Refresh = (std::sync::Arc<crate::shadow::Shadow>, u64, u64);

thread_local! {
    /// What the work under way leaves for after its list has been told.
    static AFTER: std::cell::Cell<Option<fn()>> = const { std::cell::Cell::new(None) };
}

/// Called by a work of [`begin`]: `what` is done when the list that waits
/// for the work has been told (at once where the work runs on no thread of
/// [`begin`]'s).
pub(crate) fn after(what: fn()) {
    AFTER.with(|after| after.set(Some(what)));
}

/// What is being found, until it is.
pub(crate) struct Coming(Mutex<Option<Vec<Refresh>>>, std::sync::Condvar);

/// Since the last frame line: microseconds lists waited at their close.
pub(crate) static WAITED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

impl Coming {
    /// What was found.
    pub(crate) fn wait(&self) -> Vec<Refresh> {
        let began = std::time::Instant::now();
        let _waiting = crate::timeline::span("a list's close waits for the heap's views");
        let mut found = self.0.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(found) = found.take() {
                WAITED.fetch_add(began.elapsed().as_micros() as u64, Ordering::Relaxed);
                return found;
            }
            found = self.1.wait(found).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn found(&self, what: Vec<Refresh>) {
        *self.0.lock().unwrap_or_else(|e| e.into_inner()) = Some(what);
        self.1.notify_all();
    }
}

pub(crate) fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HLE_HEAP_PASS_ASIDE").is_none_or(|v| v != "0"))
}

type Job = Box<dyn FnOnce() + Send>;

/// The thread's jobs, done one after another (`None`: there is no thread).
fn thread() -> Option<&'static Mutex<std::sync::mpsc::Sender<Job>>> {
    static THREAD: OnceLock<Option<Mutex<std::sync::mpsc::Sender<Job>>>> = OnceLock::new();
    THREAD
        .get_or_init(|| {
            let (send, jobs) = std::sync::mpsc::channel::<Job>();
            std::thread::Builder::new()
                .name("hle-aside".into())
                .spawn(move || {
                    crate::cores::keep_on_fast_cores("hle-aside");
                    jobs.into_iter().for_each(|job| job())
                })
                .ok()
                .map(|_| Mutex::new(send))
        })
        .as_ref()
}

/// `work` on the thread, for nobody who waits: behind what it was given
/// before, ahead of what it is given next. Not at all if there is no thread.
pub(crate) fn ahead(work: impl FnOnce() + Send + 'static) {
    let job: Job = Box::new(move || {
        let _aside = crate::timeline::span("beside: the heap's views, ahead");
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work));
    });
    if let Some(send) = thread() {
        let _ = send.lock().unwrap_or_else(|e| e.into_inner()).send(job);
    }
}

/// `work` begins on the thread for it, one after another; here and now if
/// there is no such thread.
pub(crate) fn begin(work: impl FnOnce() -> Vec<Refresh> + Send + 'static) -> std::sync::Arc<Coming> {
    let coming = std::sync::Arc::new(Coming(Mutex::new(None), std::sync::Condvar::new()));
    let told = coming.clone();
    let job: Job = Box::new(move || {
        // (However it ends, the list that waits goes on.)
        let mut aside = crate::timeline::span("beside: the heap's views");
        let found = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).unwrap_or_default();
        told.found(found);
        // What nobody waits for.
        aside.next("beside: after the heap's views");
        let after = AFTER.with(|after| after.take());
        if let Some(after) = after {
            let _ = std::panic::catch_unwind(after);
        }
    });
    match thread() {
        Some(send) => {
            if let Err(job) = send.lock().unwrap_or_else(|e| e.into_inner()).send(job) {
                (job.0)();
            }
        }
        None => job(),
    }
    coming
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_found_is_waited_for_and_a_panic_lets_the_list_go_on() {
        let (go, wait) = std::sync::mpsc::channel::<()>();
        let coming = begin(move || {
            let _ = wait.recv();
            Vec::new()
        });
        assert!(coming.0.lock().unwrap().is_none());
        go.send(()).unwrap();
        assert!(coming.wait().is_empty());
        assert!(begin(|| panic!("a panic of the work")).wait().is_empty());
        assert!(begin(Vec::new).wait().is_empty());
    }

    #[test]
    fn what_nobody_waits_for_is_done_after_the_list_was_told_and_ahead_in_its_turn() {
        use std::sync::atomic::AtomicU32;
        static DONE: AtomicU32 = AtomicU32::new(0);
        static TURN: AtomicU32 = AtomicU32::new(0);
        fn count() {
            DONE.fetch_add(1, Ordering::SeqCst);
        }
        ahead(|| {
            TURN.store(1, Ordering::SeqCst);
        });
        // (On the same thread: in turn.)
        let turn = std::sync::Arc::new(AtomicU32::new(0));
        let seen = turn.clone();
        begin(move || {
            seen.store(TURN.load(Ordering::SeqCst), Ordering::SeqCst);
            after(count);
            Vec::new()
        })
        .wait();
        assert_eq!(turn.load(Ordering::SeqCst), 1);
        // The next job is done behind what the one before left.
        begin(Vec::new).wait();
        assert_eq!(DONE.load(Ordering::SeqCst), 1);
        ahead(|| panic!("a panic of the work"));
        assert!(begin(Vec::new).wait().is_empty());
    }
}
