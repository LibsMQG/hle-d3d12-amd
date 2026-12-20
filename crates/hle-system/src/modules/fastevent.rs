//! `HLE_FAST_EVENT_US=<µs>` (off by default): the title's unnamed
//! auto-reset events hand a signal over in memory when the thread waiting
//! on one is still watching it, instead of through the kernel.
//!
//! The title's job workers sleep on such an event each (one waiter) and
//! are woken by `SetEvent`; on this machine a wake through the kernel
//! costs the woken worker 8-9 µs and the waker a system call
//! (`STUDIO-ATTESA-BREVE-FATTA-BENE-2026-12-16.md`). Here a wait on a
//! known event first takes a signal already in the kernel (one poll with
//! no timeout), then watches the event's word with `pause` for at most the
//! window; a `SetEvent` that finds it watching marks it woken and returns
//! without the kernel. When the window ends unwoken, the wait goes to the
//! kernel as before. No title address is used.
//!
//! Why it keeps Windows' meaning (an auto-reset event wakes at most one
//! wait per signal; two signals with no wait between leave it signalled
//! once):
//! - a signal before the watch began is in the kernel: the first poll takes it;
//! - a signal while watching: the word says woken, the watcher takes it;
//! - a signal after the watch ended goes to the kernel, which wakes the wait;
//! - a watcher that took a kernel signal and finds a second one in the word
//!   gives that one back to the kernel (`SetEvent`), so none is lost;
//! - a signal that does not come through here (one of ours set straight on
//!   the host) is seen by the kernel wait after the window, never lost.
//!
//! Events are known by handle value from their creation to `CloseHandle`;
//! named, manual-reset and other objects are never touched. Waits with a
//! zero timeout, alertable waits and waits on anything else go to the host
//! as before (through [`super::waits`], so `HLE_WAIT_SPIN_US` still applies
//! there).
#![allow(non_snake_case)]

use std::hint::spin_loop;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::time::Instant;

use windows_sys::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::core::BOOL;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::Threading::{
    CREATE_EVENT_MANUAL_RESET, CreateEventA as host_create_event_a, CreateEventExA as host_create_event_ex_a,
    CreateEventExW as host_create_event_ex_w, CreateEventW as host_create_event_w, INFINITE,
    SetEvent as host_set_event,
};

use crate::{HleModule, hle_export};

/// The window from `HLE_FAST_EVENT_US`; `0` (unset, `0` or unreadable): off.
pub(crate) fn window_us() -> u32 {
    static US: OnceLock<u32> = OnceLock::new();
    *US.get_or_init(|| {
        let raw = std::env::var("HLE_FAST_EVENT_US").ok();
        let us = hle_gpu::fast_event_us(raw.as_deref());
        if us != 0 {
            tracing::info!(
                window_us = us,
                "fast event: the title's unnamed auto-reset events are handed over in memory while their waiter watches (HLE_FAST_EVENT_US)"
            );
        } else if raw.as_deref().is_some_and(|r| !r.trim().is_empty() && r.trim() != "0") {
            tracing::warn!("invalid HLE_FAST_EVENT_US; fast events stay off");
        }
        us
    })
}

// --- The table of known events, by handle value ----------------------------

/// No one watches; a signal goes to the kernel.
const IDLE: u32 = 0;
/// A wait watches the word.
const WATCHING: u32 = 1;
/// A `SetEvent` found the wait watching: the signal is in the word.
const WOKEN: u32 = 2;

/// One handle value's place: the handle it was given to (0: no known
/// event) and the word. A cache line each: workers watch their own.
#[repr(align(64))]
struct Slot {
    handle: AtomicUsize,
    word: AtomicU32,
}

const SLOTS_PER_CHUNK: usize = 1024;
const CHUNKS: usize = 1024;

/// Handle values are multiples of 4: those below 4 Mi index the table
/// (chunks made on first use, never freed); larger ones are not known.
static TABLE: [OnceLock<Box<[Slot]>>; CHUNKS] = [const { OnceLock::new() }; CHUNKS];

fn index(handle: HANDLE) -> Option<(usize, usize)> {
    let i = (handle as usize) >> 2;
    let chunk = i / SLOTS_PER_CHUNK;
    (handle as usize != 0 && chunk < CHUNKS).then_some((chunk, i % SLOTS_PER_CHUNK))
}

/// The place of a handle value, made if `make`.
fn place(handle: HANDLE, make: bool) -> Option<&'static Slot> {
    let (chunk, at) = index(handle)?;
    let slots = if make {
        TABLE[chunk].get_or_init(|| {
            (0..SLOTS_PER_CHUNK).map(|_| Slot { handle: AtomicUsize::new(0), word: AtomicU32::new(IDLE) }).collect()
        })
    } else {
        TABLE[chunk].get()?
    };
    Some(&slots[at])
}

/// The known event behind a handle, if it is one.
fn known(handle: HANDLE) -> Option<&'static Slot> {
    place(handle, false).filter(|s| s.handle.load(Ordering::Acquire) == handle as usize)
}

/// A new handle from a creation: known if it is an unnamed auto-reset
/// event, forgotten otherwise (its value may have been a known event's).
fn born(handle: HANDLE, auto_unnamed: bool) {
    if handle.is_null() {
        return;
    }
    if let Some(slot) = place(handle, auto_unnamed) {
        slot.word.store(IDLE, Ordering::Relaxed);
        slot.handle.store(if auto_unnamed { handle as usize } else { 0 }, Ordering::Release);
        if auto_unnamed {
            count(&KNOWN, 1);
        }
    }
}

// --- Counters (behind HLE_LOG_FAST_EVENT) ----------------------------------

fn counting() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    hle_core::logging::report_on(&ON, "HLE_LOG_FAST_EVENT")
}

static KNOWN: AtomicU64 = AtomicU64::new(0);
static WAITS: AtomicU64 = AtomicU64::new(0);
static FROM_KERNEL_FIRST: AtomicU64 = AtomicU64::new(0);
static CAUGHT: AtomicU64 = AtomicU64::new(0);
static SLEPT: AtomicU64 = AtomicU64::new(0);
static OTHER_WATCHING: AtomicU64 = AtomicU64::new(0);
static GIVEN_BACK: AtomicU64 = AtomicU64::new(0);
static WATCH_US: AtomicU64 = AtomicU64::new(0);
static SETS_IN_MEMORY: AtomicU64 = AtomicU64::new(0);
static SETS_TO_KERNEL: AtomicU64 = AtomicU64::new(0);

fn count(counter: &AtomicU64, n: u64) {
    if counting() {
        counter.fetch_add(n, Ordering::Relaxed);
    }
}

/// With each report line: what the fast events did since the last.
fn report() {
    static LAST: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);
    let now = Instant::now();
    let since = LAST.lock().unwrap_or_else(|e| e.into_inner()).replace(now);
    let secs = since.map_or(0.0, |t| now.duration_since(t).as_secs_f64());
    let take = |c: &AtomicU64| c.swap(0, Ordering::Relaxed);
    let (waits, first, caught, slept, other) =
        (take(&WAITS), take(&FROM_KERNEL_FIRST), take(&CAUGHT), take(&SLEPT), take(&OTHER_WATCHING));
    let (back, watch_us, in_memory, to_kernel, known) =
        (take(&GIVEN_BACK), take(&WATCH_US), take(&SETS_IN_MEMORY), take(&SETS_TO_KERNEL), take(&KNOWN));
    tracing::info!(
        "fast events since the last line ({secs:.1} s, HLE_FAST_EVENT_US={}, HLE_LOG_FAST_EVENT): {waits} waits on known \
         events: {first} signalled already, {caught} caught while watching, {slept} slept in the kernel after the window, \
         {other} slept at once (another wait watched); {back} second signals given back; watching {:.1} ms in all \
         ({:.2} processors); SetEvent on known events: {in_memory} handed over in memory, {to_kernel} through the kernel; \
         {known} events made known",
        window_us(),
        watch_us as f64 / 1e3,
        if secs > 0.0 { watch_us as f64 / 1e6 / secs } else { 0.0 },
    );
}

// --- The wait and the signal -------------------------------------------------

/// A wait on `slot`'s event for `timeout_ms`, through `wait` (the host's,
/// given a timeout) when it must go to the kernel.
///
/// With no window (phase C of `HLE_LEVER_CYCLE`) the wait is the host's
/// alone. The word is then left as it is: idle, so signals go to the
/// kernel, or another wait's that began to watch before the phase.
fn watched_wait(slot: &Slot, timeout_ms: u32, window_us: u32, mut wait: impl FnMut(u32) -> u32) -> u32 {
    if window_us == 0 {
        return wait(timeout_ms);
    }
    count(&WAITS, 1);
    if slot.word.compare_exchange(IDLE, WATCHING, Ordering::AcqRel, Ordering::Acquire).is_err() {
        // Another wait watches this event (or its signal is still there
        // for it): this one sleeps in the kernel as before.
        count(&OTHER_WATCHING, 1);
        return wait(timeout_ms);
    }
    let began = Instant::now();
    // A signal set before the watch began is in the kernel.
    let first = wait(0);
    if first != WAIT_TIMEOUT {
        let end = end_watch(slot);
        if first == WAIT_OBJECT_0 && end == WOKEN {
            // A second signal came while watching: it stays the event's.
            count(&GIVEN_BACK, 1);
            // SAFETY: the event's own handle, still open (its waiter is here).
            unsafe { host_set_event(handle_of(slot)) };
        }
        count(&FROM_KERNEL_FIRST, 1);
        return first;
    }
    let window = std::time::Duration::from_micros(u64::from(window_us));
    let mut spins = 0u32;
    loop {
        if slot.word.load(Ordering::Acquire) == WOKEN {
            break;
        }
        spin_loop();
        spins = spins.wrapping_add(1);
        if spins % 16 == 0 && began.elapsed() >= window {
            break;
        }
    }
    let watched = began.elapsed();
    count(&WATCH_US, watched.as_micros() as u64);
    if end_watch(slot) == WOKEN {
        count(&CAUGHT, 1);
        return WAIT_OBJECT_0;
    }
    count(&SLEPT, 1);
    let left = if timeout_ms == INFINITE {
        INFINITE
    } else {
        timeout_ms.saturating_sub(u32::try_from(watched.as_millis()).unwrap_or(u32::MAX))
    };
    wait(left)
}

/// Ends a watch: the word back to idle; says whether a signal was in it.
fn end_watch(slot: &Slot) -> u32 {
    slot.word.swap(IDLE, Ordering::AcqRel)
}

fn handle_of(slot: &Slot) -> HANDLE {
    slot.handle.load(Ordering::Acquire) as HANDLE
}

/// `SetEvent` on a known event: in memory when its wait watches.
fn signal(slot: &Slot, handle: HANDLE) -> BOOL {
    if slot.word.compare_exchange(WATCHING, WOKEN, Ordering::AcqRel, Ordering::Acquire).is_ok() {
        count(&SETS_IN_MEMORY, 1);
        return 1;
    }
    count(&SETS_TO_KERNEL, 1);
    // SAFETY: the title's own handle.
    unsafe { host_set_event(handle) }
}

// --- The title's imports -----------------------------------------------------

extern "system" fn CreateEventA(attributes: *const SECURITY_ATTRIBUTES, manual: BOOL, initial: BOOL, name: *const u8) -> HANDLE {
    // SAFETY: the title's arguments, passed on.
    let handle = unsafe { host_create_event_a(attributes, manual, initial, name) };
    born(handle, manual == 0 && name.is_null());
    handle
}

extern "system" fn CreateEventW(attributes: *const SECURITY_ATTRIBUTES, manual: BOOL, initial: BOOL, name: *const u16) -> HANDLE {
    // SAFETY: the title's arguments, passed on.
    let handle = unsafe { host_create_event_w(attributes, manual, initial, name) };
    born(handle, manual == 0 && name.is_null());
    handle
}

extern "system" fn CreateEventExA(attributes: *const SECURITY_ATTRIBUTES, name: *const u8, flags: u32, access: u32) -> HANDLE {
    // SAFETY: the title's arguments, passed on.
    let handle = unsafe { host_create_event_ex_a(attributes, name, flags, access) };
    born(handle, flags & CREATE_EVENT_MANUAL_RESET == 0 && name.is_null());
    handle
}

extern "system" fn CreateEventExW(attributes: *const SECURITY_ATTRIBUTES, name: *const u16, flags: u32, access: u32) -> HANDLE {
    // SAFETY: the title's arguments, passed on.
    let handle = unsafe { host_create_event_ex_w(attributes, name, flags, access) };
    born(handle, flags & CREATE_EVENT_MANUAL_RESET == 0 && name.is_null());
    handle
}

extern "system" fn SetEvent(handle: HANDLE) -> BOOL {
    match known(handle) {
        Some(slot) => signal(slot, handle),
        // SAFETY: the title's handle, passed on.
        None => unsafe { host_set_event(handle) },
    }
}

extern "system" fn CloseHandle(handle: HANDLE) -> BOOL {
    if let Some(slot) = known(handle) {
        slot.handle.store(0, Ordering::Release);
        slot.word.store(IDLE, Ordering::Release);
    }
    // SAFETY: the title's handle, passed on.
    unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) }
}

extern "system" fn WaitForSingleObject(handle: HANDLE, timeout_ms: u32) -> u32 {
    match known(handle) {
        Some(slot) if timeout_ms != 0 => watched_wait(slot, timeout_ms, hle_gpu::fast_event_window_us(window_us()), |t| super::waits::WaitForSingleObject(handle, t)),
        _ => super::waits::WaitForSingleObject(handle, timeout_ms),
    }
}

extern "system" fn WaitForSingleObjectEx(handle: HANDLE, timeout_ms: u32, alertable: BOOL) -> u32 {
    match known(handle) {
        Some(slot) if timeout_ms != 0 && alertable == 0 => {
            watched_wait(slot, timeout_ms, hle_gpu::fast_event_window_us(window_us()), |t| super::waits::WaitForSingleObjectEx(handle, t, 0))
        }
        _ => super::waits::WaitForSingleObjectEx(handle, timeout_ms, alertable),
    }
}

/// Nothing is exported (and nothing changes) unless `HLE_FAST_EVENT_US`
/// is set.
pub(crate) fn module() -> HleModule {
    let mut exports = Vec::new();
    if window_us() != 0 {
        exports.extend([
            hle_export!(CreateEventA),
            hle_export!(CreateEventW),
            hle_export!(CreateEventExA),
            hle_export!(CreateEventExW),
            hle_export!(SetEvent),
            hle_export!(CloseHandle),
            hle_export!(WaitForSingleObject),
            hle_export!(WaitForSingleObjectEx),
        ]);
        if counting() {
            hle_gpu::on_every_report(report);
        }
    }
    HleModule {
        name: "fastevent",
        dlls: &["kernel32.dll", "kernelbase.dll", "api-ms-win-core-synch-*", "api-ms-win-core-handle-*"],
        exports,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use std::sync::atomic::AtomicBool;

    fn host_wait(handle: HANDLE) -> impl FnMut(u32) -> u32 {
        move |t| unsafe { windows_sys::Win32::System::Threading::WaitForSingleObject(handle, t) }
    }

    fn auto_event() -> (HANDLE, &'static Slot) {
        let handle = CreateEventW(std::ptr::null(), 0, 0, std::ptr::null());
        assert!(!handle.is_null());
        (handle, known(handle).expect("an unnamed auto-reset event is known"))
    }

    const MAX_US: u32 = 200;

    #[test]
    fn the_window_is_off_by_default_and_bounded() {
        for off in [None, Some("0"), Some("x"), Some("")] {
            assert_eq!(hle_gpu::fast_event_us(off), 0, "{off:?}");
        }
        assert_eq!(hle_gpu::fast_event_us(Some(" 50 ")), 50);
        assert_eq!(hle_gpu::fast_event_us(Some("100000")), MAX_US);
    }

    #[test]
    fn only_unnamed_auto_reset_events_are_known_and_closing_forgets() {
        let manual = CreateEventW(std::ptr::null(), 1, 0, std::ptr::null());
        assert!(known(manual).is_none());
        let named: Vec<u16> = "Local\\hle-fastevent-test\0".encode_utf16().collect();
        let with_name = CreateEventW(std::ptr::null(), 0, 0, named.as_ptr());
        assert!(known(with_name).is_none());
        let (event, _) = auto_event();
        assert_ne!(CloseHandle(event), 0);
        assert!(known(event).is_none());
        CloseHandle(manual);
        CloseHandle(with_name);
    }

    #[test]
    fn a_signal_before_the_wait_is_taken_once() {
        let (event, slot) = auto_event();
        assert_ne!(SetEvent(event), 0);
        assert_eq!(watched_wait(slot, 1000, 50, host_wait(event)), WAIT_OBJECT_0);
        assert_eq!(watched_wait(slot, 1, 50, host_wait(event)), WAIT_TIMEOUT, "one signal wakes one wait");
        CloseHandle(event);
    }

    #[test]
    fn a_signal_while_watching_is_handed_over_in_memory() {
        let (event, slot) = auto_event();
        let raw = event as usize;
        let waiter = std::thread::spawn(move || watched_wait(known(raw as HANDLE).unwrap(), INFINITE, MAX_US, host_wait(raw as HANDLE)));
        while slot.word.load(Ordering::Acquire) != WATCHING {
            spin_loop();
        }
        assert_ne!(SetEvent(event), 0);
        assert_eq!(waiter.join().unwrap(), WAIT_OBJECT_0);
        assert_eq!(slot.word.load(Ordering::Acquire), IDLE);
        assert_eq!(watched_wait(slot, 1, 50, host_wait(event)), WAIT_TIMEOUT, "nothing left in the kernel");
        CloseHandle(event);
    }

    #[test]
    fn a_signal_after_the_window_wakes_the_kernel_wait() {
        let (event, slot) = auto_event();
        let raw = event as usize;
        let waiter = std::thread::spawn(move || watched_wait(known(raw as HANDLE).unwrap(), 5000, 1, host_wait(raw as HANDLE)));
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert_eq!(slot.word.load(Ordering::Acquire), IDLE, "the window ended");
        assert_ne!(SetEvent(event), 0);
        assert_eq!(waiter.join().unwrap(), WAIT_OBJECT_0);
        CloseHandle(event);
    }

    #[test]
    fn a_second_signal_while_taking_the_first_is_given_back() {
        let (event, slot) = auto_event();
        // Signal in the kernel, and a second one lands in the word between
        // the watch beginning and the first poll.
        assert_ne!(SetEvent(event), 0);
        let mut first = true;
        let got = watched_wait(slot, 1000, 50, |t| {
            if first {
                first = false;
                assert_ne!(SetEvent(event), 0);
            }
            host_wait(event)(t)
        });
        assert_eq!(got, WAIT_OBJECT_0);
        assert_eq!(watched_wait(slot, 1000, 50, host_wait(event)), WAIT_OBJECT_0, "the second signal is still there");
        assert_eq!(watched_wait(slot, 1, 50, host_wait(event)), WAIT_TIMEOUT);
        CloseHandle(event);
    }

    #[test]
    fn many_signals_and_waits_lose_none() {
        let (event, _) = auto_event();
        let raw = event as usize;
        let rounds = 20_000u32;
        let ack = Arc::new(AtomicU32::new(0));
        let done = Arc::new(AtomicBool::new(false));
        let waiter = {
            let ack = ack.clone();
            std::thread::spawn(move || {
                for _ in 0..rounds {
                    assert_eq!(WaitForSingleObject(raw as HANDLE, 5000), WAIT_OBJECT_0);
                    ack.fetch_add(1, Ordering::Release);
                }
            })
        };
        for i in 0..rounds {
            // One signal per wait: the next only once the last was taken.
            assert_ne!(SetEvent(raw as HANDLE), 0);
            while ack.load(Ordering::Acquire) <= i {
                spin_loop();
            }
        }
        done.store(true, Ordering::Release);
        waiter.join().unwrap();
        assert_eq!(watched_wait(known(event).unwrap(), 1, 50, host_wait(event)), WAIT_TIMEOUT);
        CloseHandle(event);
    }

    /// The window changes all the while, as by `HLE_LEVER_CYCLE`: each
    /// signal still wakes exactly one wait, with one waiter and with three.
    #[test]
    fn no_signal_is_lost_while_the_window_changes() {
        for waiters in [1u32, 3] {
            let (event, slot) = auto_event();
            let raw = event as usize;
            let rounds = 30_000u32;
            let window = Arc::new(AtomicU32::new(50));
            let (taken, left) = (Arc::new(AtomicU32::new(0)), Arc::new(AtomicU32::new(waiters)));
            let over = Arc::new(AtomicBool::new(false));
            let threads: Vec<_> = (0..waiters)
                .map(|_| {
                    let (window, taken, over, left) = (window.clone(), taken.clone(), over.clone(), left.clone());
                    std::thread::spawn(move || {
                        let slot = known(raw as HANDLE).unwrap();
                        while !over.load(Ordering::Acquire) {
                            match watched_wait(slot, 20, window.load(Ordering::Relaxed), host_wait(raw as HANDLE)) {
                                WAIT_OBJECT_0 => {
                                    taken.fetch_add(1, Ordering::AcqRel);
                                }
                                other => assert_eq!(other, WAIT_TIMEOUT),
                            }
                        }
                        left.fetch_sub(1, Ordering::AcqRel);
                    })
                })
                .collect();
            for i in 0..rounds {
                window.store([50, 20, 0][(i / 7 % 3) as usize], Ordering::Relaxed);
                assert_ne!(SetEvent(event), 0);
                let since = Instant::now();
                while taken.load(Ordering::Acquire) <= i {
                    assert!(since.elapsed().as_secs() < 5, "signal {i} of {rounds} lost with {waiters} waiters");
                    std::hint::spin_loop();
                }
            }
            over.store(true, Ordering::Release);
            for t in threads {
                t.join().unwrap();
            }
            assert_eq!(left.load(Ordering::Acquire), 0);
            assert_eq!(taken.load(Ordering::Acquire), rounds, "one wait a signal");
            assert_eq!(slot.word.load(Ordering::Acquire), IDLE);
            CloseHandle(event);
        }
    }
}
