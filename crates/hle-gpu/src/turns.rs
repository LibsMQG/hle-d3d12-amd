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
/// raises it to the level `HLE_LIST_PRIORITY` says ([`list_level`]):
/// `THREAD_PRIORITY_HIGHEST` by default, `above` for
/// `THREAD_PRIORITY_ABOVE_NORMAL`, `0` leaves it at normal.
///
/// When the title's own threads translate (`HLE_DEFER_LISTS=auto` tries
/// both), the same work runs at the level of its recording or submitting
/// threads. At normal, the threads that took it over stood ready behind the
/// job threads (690 ms of each second over the eight of them in the trace),
/// and the submission, which waits for them, translated in their place two
/// recordings of three it waited for (a run's log, 2026-12-14).
///
/// At HIGHEST they stand level with the title's job threads and take their
/// turns: in a trace of 2026-12-18 (234639) the job threads stood ready
/// 17.7 ms of each frame with them at HIGHEST and 3.3 ms with them at
/// normal. `above` is between: below the job threads (+2), above the
/// recording (0) and drawing (-1) threads. Whether a level makes frames
/// shorter is not proven: separate runs differ by some 5 ms either way with
/// nothing changed (2026-12-19); `HLE_LIST_PRIORITY_CYCLE`
/// ([`crate::prioritycycle`]) compares them within one run.
pub(crate) fn translator(first: bool) {
    let raised = awaited();
    if first {
        let level = if raised { wanted().word() } else { "normal" };
        tracing::info!(raised, level, "deferred lists: the level of the threads that translate (HLE_LIST_PRIORITY)");
    }
}

/// The level `HLE_LIST_PRIORITY` gives the threads a submission waits for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum ListLevel {
    /// `0` or `off`: left at normal.
    Normal,
    /// `above`: `THREAD_PRIORITY_ABOVE_NORMAL`.
    Above,
    /// Unset or anything else: `THREAD_PRIORITY_HIGHEST`, as the title's job threads.
    Highest,
}

impl ListLevel {
    fn from_setting(value: Option<&str>) -> ListLevel {
        match value.map(|v| v.trim().to_ascii_lowercase()) {
            Some(v) if v == "above" => ListLevel::Above,
            Some(v) if !on_unless_off(Some(&v)) => ListLevel::Normal,
            _ => ListLevel::Highest,
        }
    }

    fn word(self) -> &'static str {
        match self {
            ListLevel::Normal => "normal",
            ListLevel::Above => "above",
            ListLevel::Highest => "highest",
        }
    }
}

/// `HLE_LIST_PRIORITY`, read once.
pub(crate) fn list_level() -> ListLevel {
    static LEVEL: std::sync::OnceLock<ListLevel> = std::sync::OnceLock::new();
    *LEVEL.get_or_init(|| ListLevel::from_setting(std::env::var("HLE_LIST_PRIORITY").ok().as_deref()))
}

/// Raises the calling thread of ours, which a submission waits for, to the
/// level wanted now ([`wanted`]): whether it did. Called first by each such
/// thread: with `HLE_LIST_PRIORITY_CYCLE` it is known from then on, and
/// follows the phases.
pub(crate) fn awaited() -> bool {
    if crate::prioritycycle::levels_change()
        && let Some(runner) = Runner::of_this_thread()
    {
        return runner.put_at_level();
    }
    let level = wanted();
    level != ListLevel::Normal && set_this_thread(level)
}

/// The level now: the phase's with `HLE_LIST_PRIORITY_CYCLE`, else
/// `HLE_LIST_PRIORITY`'s.
fn wanted() -> ListLevel {
    match crate::prioritycycle::phase() {
        Some(phase) if phase.highest() => ListLevel::Highest,
        Some(_) => ListLevel::Above,
        // (`HLE_LEVER_CYCLE` measures something else: the default, held.)
        None if crate::prioritycycle::levels_held() => ListLevel::Highest,
        None => list_level(),
    }
}

#[cfg(windows)]
fn set_this_thread(level: ListLevel) -> bool {
    // SAFETY: the pseudo-handle of this thread.
    set_thread(unsafe { windows_sys::Win32::System::Threading::GetCurrentThread() } as usize, level)
}

#[cfg(windows)]
fn set_thread(handle: usize, level: ListLevel) -> bool {
    use windows_sys::Win32::System::Threading::{
        SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_NORMAL,
    };
    let priority = match level {
        ListLevel::Normal => THREAD_PRIORITY_NORMAL,
        ListLevel::Above => THREAD_PRIORITY_ABOVE_NORMAL,
        ListLevel::Highest => THREAD_PRIORITY_HIGHEST,
    };
    // SAFETY: the pseudo-handle of this thread, or a runner's own, never closed.
    let done = unsafe { SetThreadPriority(handle as windows_sys::Win32::Foundation::HANDLE, priority) != 0 };
    if !done {
        crate::prioritycycle::SET_FAILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
    done
}

#[cfg(not(windows))]
fn set_this_thread(_level: ListLevel) -> bool {
    false
}

#[cfg(not(windows))]
fn set_thread(_handle: usize, _level: ListLevel) -> bool {
    false
}

/// The phase changed (`HLE_LIST_PRIORITY_CYCLE`): every known thread to its
/// level, none left raised by the boost.
pub(crate) fn relevel() {
    for runner in RUNNERS.lock().unwrap_or_else(|e| e.into_inner()).iter() {
        runner.put_at_level();
    }
}

/// `HLE_LIST_BOOST=1` (off; only with `HLE_LIST_PRIORITY=above`), or phase C
/// of `HLE_LIST_PRIORITY_CYCLE`: a thread of ours that translates a list a
/// submission waits for is raised to `THREAD_PRIORITY_HIGHEST` until it ends
/// that run of the list ([`Runner`]). Meant for scenes where the machine is
/// full and a translator would stand without a processor while the
/// submission waits for it; not proven to shorten frames (see
/// [`translator`]).
pub(crate) fn list_boost() -> bool {
    match crate::prioritycycle::phase() {
        Some(phase) => phase.boosts(),
        None => !crate::prioritycycle::levels_held() && boost_set(),
    }
}

/// Whether [`list_boost`] can be on at some time of this run.
pub(crate) fn boost_possible() -> bool {
    crate::prioritycycle::levels_change() || (!crate::prioritycycle::levels_held() && boost_set())
}

fn boost_set() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| {
        let asked = off_unless_on(std::env::var("HLE_LIST_BOOST").ok().as_deref());
        let on = asked && list_level() == ListLevel::Above;
        if on {
            tracing::info!("deferred lists: a translator a submission waits for goes up to HIGHEST until its list's run ends (HLE_LIST_BOOST)");
        } else if asked {
            tracing::warn!("HLE_LIST_BOOST is only for HLE_LIST_PRIORITY=above; it stays off");
        }
        on
    })
}

/// The threads of ours with a [`Runner`], for [`relevel`].
static RUNNERS: std::sync::Mutex<Vec<&'static Runner>> = std::sync::Mutex::new(Vec::new());

/// A thread of ours a submission waits for, as another thread can set its
/// level: its own handle and whether the boost raised it. The level is
/// chosen and set under the lock, so the last one set is the one wanted.
pub(crate) struct Runner {
    handle: usize,
    raised: std::sync::Mutex<bool>,
}

impl Runner {
    /// The calling thread's, made at its first call and known to
    /// [`relevel`] (never freed: these threads live as long as the process).
    /// `None` if its handle could not be had.
    pub(crate) fn of_this_thread() -> Option<&'static Runner> {
        thread_local! {
            static MINE: std::cell::OnceCell<Option<&'static Runner>> = const { std::cell::OnceCell::new() };
        }
        MINE.with(|mine| {
            *mine.get_or_init(|| {
                let runner = Runner::for_this_thread();
                RUNNERS.lock().unwrap_or_else(|e| e.into_inner()).extend(runner);
                runner
            })
        })
    }

    #[cfg(windows)]
    fn for_this_thread() -> Option<&'static Runner> {
        use windows_sys::Win32::Foundation::DuplicateHandle;
        use windows_sys::Win32::System::Threading::{
            GetCurrentProcess, GetCurrentThread, THREAD_QUERY_LIMITED_INFORMATION, THREAD_SET_LIMITED_INFORMATION,
        };
        let mut handle = std::ptr::null_mut();
        // SAFETY: this thread's pseudo-handle duplicated into a real one of this process.
        let ok = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                GetCurrentThread(),
                GetCurrentProcess(),
                &mut handle,
                THREAD_SET_LIMITED_INFORMATION | THREAD_QUERY_LIMITED_INFORMATION,
                0,
                0,
            )
        } != 0;
        ok.then(|| &*Box::leak(Box::new(Runner { handle: handle as usize, raised: std::sync::Mutex::new(false) })))
    }

    #[cfg(not(windows))]
    fn for_this_thread() -> Option<&'static Runner> {
        None
    }

    /// From another thread: raises it to HIGHEST unless it is raised
    /// already or the boost went off meanwhile; whether this call raised it.
    pub(crate) fn raise(&self) -> bool {
        let mut raised = self.raised.lock().unwrap_or_else(|e| e.into_inner());
        if *raised || !list_boost() || !set_thread(self.handle, ListLevel::Highest) {
            return false;
        }
        *raised = true;
        crate::prioritycycle::RAISED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        true
    }

    /// On the thread itself, at the end of a run: back to the level wanted
    /// now if it was raised.
    pub(crate) fn lower_if_raised(&self) {
        let mut raised = self.raised.lock().unwrap_or_else(|e| e.into_inner());
        if std::mem::take(&mut *raised) {
            set_thread(self.handle, wanted());
        }
    }

    /// To the level wanted now, raised or not: whether that is above normal.
    fn put_at_level(&self) -> bool {
        let mut raised = self.raised.lock().unwrap_or_else(|e| e.into_inner());
        *raised = false;
        let level = wanted();
        set_thread(self.handle, level) && level != ListLevel::Normal
    }
}

#[cfg(test)]
#[test]
fn the_list_level_reads_above_and_keeps_its_default() {
    assert_eq!(ListLevel::from_setting(None), ListLevel::Highest);
    assert_eq!(ListLevel::from_setting(Some("1")), ListLevel::Highest);
    assert_eq!(ListLevel::from_setting(Some("on")), ListLevel::Highest);
    assert_eq!(ListLevel::from_setting(Some("0")), ListLevel::Normal);
    assert_eq!(ListLevel::from_setting(Some(" OFF ")), ListLevel::Normal);
    assert_eq!(ListLevel::from_setting(Some("above")), ListLevel::Above);
    assert_eq!(ListLevel::from_setting(Some(" Above ")), ListLevel::Above);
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

#[cfg(all(test, windows))]
#[test]
fn a_runner_goes_to_each_level_and_back() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentThread, GetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_PRIORITY_HIGHEST, THREAD_PRIORITY_NORMAL,
    };
    std::thread::spawn(|| {
        // SAFETY: this thread's pseudo-handle.
        let now = || unsafe { GetThreadPriority(GetCurrentThread()) };
        let runner = Runner::of_this_thread().expect("a handle");
        assert!(std::ptr::eq(runner, Runner::of_this_thread().unwrap()), "one a thread");
        assert!(RUNNERS.lock().unwrap().iter().any(|r| std::ptr::eq(*r, runner)), "known to relevel");
        for (level, is) in [
            (ListLevel::Above, THREAD_PRIORITY_ABOVE_NORMAL),
            (ListLevel::Highest, THREAD_PRIORITY_HIGHEST),
            (ListLevel::Normal, THREAD_PRIORITY_NORMAL),
        ] {
            assert!(set_thread(runner.handle, level));
            assert_eq!(now(), is);
        }
        // Raised by a boost, then put back at the level wanted (none of the
        // switches set here: HIGHEST).
        *runner.raised.lock().unwrap() = true;
        runner.lower_if_raised();
        assert!(!*runner.raised.lock().unwrap());
        assert_eq!(now(), THREAD_PRIORITY_HIGHEST);
        // A phase's end leaves none raised.
        *runner.raised.lock().unwrap() = true;
        relevel();
        assert!(!*runner.raised.lock().unwrap());
        assert!(!runner.raise(), "no boost, no raise");
    })
    .join()
    .unwrap();
}
