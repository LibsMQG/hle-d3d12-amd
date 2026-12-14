//! Whose turn it is on a processor, when more threads are ready than there
//! are processors.
//!
//! In the city every processor of a 12-core CPU is in use most of the time.
//! In a trace there (2026-12-11, Ryzen 9 5900X, 48 s of driving) the threads
//! the frame was waiting for stood ready without a processor for ~87 ms of
//! each second: behind the title's 14 job threads, which run at `HIGHEST`,
//! and behind other programs, which used three processors on average (one of them a tool of the recording). Three groups of
//! threads stood there below the job threads although the frame waits for
//! them: the one that installs streamed resources (`crate::pieces::installing`),
//! those that record lists (`HLE_OPT_RECORD_PRIORITY`), and ours that
//! translate what those recorded ([`translator`]).

/// Whether a switch that is on by default was not turned off.
fn on_unless_off(value: Option<&str>) -> bool {
    !value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "0" | "off" | "false" | "no"))
}

/// Whether a switch that is off by default was turned on.
fn off_unless_on(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

/// Called first by each thread of ours that translates the title's lists:
/// raises it to `THREAD_PRIORITY_HIGHEST` (`HLE_LIST_PRIORITY`, on; `0`
/// leaves it at normal).
///
/// When the title's own threads translate (`HLE_DEFER_LISTS=auto` tries
/// both), the same work runs at the level of its recording or submitting
/// threads. At normal, the threads that took it over stood ready behind the
/// job threads (690 ms of each second over the eight of them in the trace),
/// and the submission, which waits for them, translated in their place two
/// recordings of three it waited for (a run's log, 2026-12-14).
pub(crate) fn translator(first: bool) {
    let raised = awaited();
    if first {
        tracing::info!(raised, "deferred lists: the threads that translate run at HIGHEST, as the title's job threads (HLE_LIST_PRIORITY)");
    }
}

/// Raises the calling thread of ours, which a submission waits for, to the
/// level of the title's job threads (`HLE_LIST_PRIORITY`): whether it did.
pub(crate) fn awaited() -> bool {
    if !on_unless_off(std::env::var("HLE_LIST_PRIORITY").ok().as_deref()) {
        return false;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_HIGHEST};
        // SAFETY: the pseudo-handle of this thread.
        unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST) != 0 }
    }
    #[cfg(not(windows))]
    false
}

/// Whether the process is to stand ahead of other programs in play
/// (`HLE_PLAY_AHEAD_OF_OTHERS=1`; off).
fn ahead_of_others() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| off_unless_on(std::env::var("HLE_PLAY_AHEAD_OF_OTHERS").ok().as_deref()))
}

/// The world is drawn (`playing`), or no longer: with
/// `HLE_PLAY_AHEAD_OF_OTHERS=1` the process is in the "above normal" class
/// while it is, so that other programs at normal take the processors the
/// title leaves, not those it waits for. The order among the process's own
/// threads stays (each moves up by two, those at `TIME_CRITICAL` and `IDLE`
/// stay). Not in menus and loads: there the pipeline workers fill every
/// processor and the rest of the PC must keep its turn. A process started in
/// another class than normal is left as it is.
pub(crate) fn playing(playing: bool) {
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    static AHEAD: AtomicBool = AtomicBool::new(false);
    if !ahead_of_others() || AHEAD.load(Relaxed) == playing {
        return;
    }
    if AHEAD.swap(playing, Relaxed) == playing {
        return;
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            ABOVE_NORMAL_PRIORITY_CLASS, GetCurrentProcess, GetPriorityClass, NORMAL_PRIORITY_CLASS, SetPriorityClass,
        };
        let (from, to) = if playing {
            (NORMAL_PRIORITY_CLASS, ABOVE_NORMAL_PRIORITY_CLASS)
        } else {
            (ABOVE_NORMAL_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS)
        };
        // SAFETY: plain calls on this process's pseudo-handle.
        let done = unsafe { GetPriorityClass(GetCurrentProcess()) == from && SetPriorityClass(GetCurrentProcess(), to) != 0 };
        static SAID: std::sync::Once = std::sync::Once::new();
        SAID.call_once(|| {
            tracing::info!(
                raised = done,
                "processors: the game goes ahead of other programs while the world is drawn (HLE_PLAY_AHEAD_OF_OTHERS)"
            );
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_read_as_documented() {
        assert!(on_unless_off(None) && on_unless_off(Some("")) && on_unless_off(Some("1")));
        assert!(!on_unless_off(Some("0")) && !on_unless_off(Some(" Off ")));
        assert!(!off_unless_on(None) && !off_unless_on(Some("")) && !off_unless_on(Some("0")));
        assert!(off_unless_on(Some("1")) && off_unless_on(Some(" on ")));
    }

    /// A raised translator is at the job threads' level, and in the raised
    /// class the order of a process's threads stays.
    #[cfg(windows)]
    #[test]
    fn a_translator_is_raised() {
        use windows_sys::Win32::System::Threading::{GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_HIGHEST};
        let level = std::thread::spawn(|| {
            translator(false);
            // SAFETY: the pseudo-handle of this thread.
            unsafe { GetThreadPriority(GetCurrentThread()) }
        });
        let level = level.join().unwrap();
        if on_unless_off(std::env::var("HLE_LIST_PRIORITY").ok().as_deref()) {
            assert_eq!(level, THREAD_PRIORITY_HIGHEST);
        }
    }
}
