//! The layer's worker threads, started once for the run.
//!
//! A worker takes work off the title's and the submission's threads: the mip
//! textures made ahead of their copies (`crate::mips`), the store's trim and
//! the heaps' compaction, the recorder of the mip handles' ops and the drain
//! of the descriptor mirrors (`crate::host`). The system may refuse a thread
//! (a quota, or a machine short of memory), and work queued for a worker that
//! never runs would be held for the rest of the run. So whether the thread
//! runs is kept, and each caller does its work itself where it does not: the
//! work is then done on the caller's thread, as it was before the worker.

use std::sync::OnceLock;

/// Whether the worker `once` stands for runs: it is started on the first
/// call, running `body`, and later calls answer as the first one did. A
/// refusal is said once, and the worker is not tried again: the caller does
/// the work itself from then on, which is bounded, where a retry each call
/// would cost a refused creation each time.
///
/// Without `HLE_STREAM_ASIDE=1` ([`stream_aside`], off by default) no
/// worker is started and every caller does its work itself, as before the
/// workers.
pub(crate) fn running(once: &'static OnceLock<bool>, name: &'static str, body: impl FnOnce() + Send + 'static) -> bool {
    stream_aside() && running_with(once, name, || std::thread::Builder::new().name(name.into()).spawn(body).map(drop))
}

/// Whether the streaming's work is taken off the submission's thread: the
/// workers above, the host textures of streamed levels made on the storage
/// worker that detiled them (`crate::mips`), and the mip and drain copies
/// recorded into several lists at once (`crate::host`). Off unless
/// `HLE_STREAM_ASIDE=1` (read once): then all of it is done on the
/// submission's thread, as before. Off by default since a GPU hang at a
/// world load with release v2026.12.09.2100 (device hung, RX 7900 XTX):
/// a review found no fault in it, but it is the one change of that release
/// that moves work between threads, and the hang came once in three loads.
pub(crate) fn stream_aside() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = stream_aside_from(std::env::var("HLE_STREAM_ASIDE").ok().as_deref());
        if on {
            tracing::info!("streaming: HLE_STREAM_ASIDE=1, the streamed textures' work is taken off the submission's thread");
        }
        on
    })
}

/// [`stream_aside`] from the variable's value: on only for `1`.
fn stream_aside_from(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

/// [`running`], with the thread's creation given (tests refuse it).
fn running_with(once: &OnceLock<bool>, name: &'static str, start: impl FnOnce() -> std::io::Result<()>) -> bool {
    *once.get_or_init(|| match start() {
        Ok(()) => true,
        Err(error) => {
            tracing::warn!(%error, thread = name, "a worker thread could not be started: its work is done on the caller's thread");
            false
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refused_worker_is_never_running_and_never_tried_again() {
        let once = OnceLock::new();
        assert!(!running_with(&once, "test", || Err(std::io::Error::other("refused"))));
        let mut tried = false;
        assert!(!running_with(&once, "test", || {
            tried = true;
            Ok(())
        }));
        assert!(!tried);
    }

    #[test]
    fn only_one_takes_the_streaming_off_the_submissions_thread() {
        assert!(!stream_aside_from(None));
        assert!(!stream_aside_from(Some("")));
        assert!(!stream_aside_from(Some("0")));
        assert!(!stream_aside_from(Some(" 0 ")));
        assert!(!stream_aside_from(Some("yes")));
        assert!(stream_aside_from(Some("1")));
        assert!(stream_aside_from(Some(" 1 ")));
    }

    #[test]
    fn a_started_worker_is_started_once() {
        let once = OnceLock::new();
        let mut starts = 0;
        for _ in 0..3 {
            assert!(running_with(&once, "test", || {
                starts += 1;
                Ok(())
            }));
        }
        assert_eq!(starts, 1);
    }
}
