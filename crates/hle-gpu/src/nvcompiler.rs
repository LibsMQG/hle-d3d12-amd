//! Keeps the host runtime's background shader compiles off most of the
//! processors while the title's world is drawn, on an NVIDIA card only.
//!
//! After pipelines are made or loaded, D3D12 has the card's driver compile
//! their shaders again on its own "D3D Background Thread"s. A start of this
//! title makes or loads some 75,000 pipelines, so that goes on for many
//! minutes of play. On a PC with an RTX 3060 and six cores (twelve
//! processors), six such threads took 4.0 to 4.2 processors' worth of time in
//! play, next to a title and a layer that need eight threads of their own
//! (`cpu: groups`, `HLE_CPU_REPORT=1`).
//!
//! They cannot be turned off (`SetBackgroundProcessingMode` needs Windows'
//! developer mode), and a lower priority is not safe: a thread that waits in
//! `CreateGraphicsPipelineState` for a lock one of them holds then waits for
//! as long as the title keeps the processors busy (seconds, seen by others in
//! the community). So their priority stays, and they are held to the process's
//! last few processors ([`processors_for`]): on a CPU whose cores differ those
//! are the slower ones, which the title's threads are not bound to
//! (`hle-system` `placement.rs`). They still run there at their full speed.
//!
//! They get every processor back whenever that work helps or is waited for
//! ([`Judge::confine`]): before the world is first drawn, while the title is
//! held at its menu, while many pipelines are queued, and while a pipeline
//! being made does not come out.
//!
//! `HLE_NV_COMPILER_CORES`: unset, the default above; `0` (or `off`, `false`,
//! `no`), the threads are left as they are; a number, that many processors. On
//! a card of another maker nothing here runs, whatever it says.

use std::collections::HashMap;
use std::ffi::c_void;
use std::time::Duration;

use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE, LocalFree};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, TH32CS_SNAPTHREAD, THREADENTRY32, Thread32First, Thread32Next,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetCurrentThread, GetProcessAffinityMask, GetThreadDescription, OpenThread,
    SetThreadAffinityMask, SetThreadPriority, THREAD_PRIORITY_ABOVE_NORMAL, THREAD_QUERY_INFORMATION,
    THREAD_SET_INFORMATION,
};

/// What the runtime names its background threads (a number follows).
const NAMED: &str = "D3D Background Thread";

/// How often the watcher looks at what is being made.
const LOOK: Duration = Duration::from_millis(100);
/// How often it looks for threads started since, in looks.
const LOOKS_A_SWEEP: u64 = 50;
/// The same while it has found none.
const LOOKS_NONE_FOUND: u64 = 10;
/// Pipelines queued from which the driver's threads get every processor: a
/// load, not the few a drive brings.
const MANY: u64 = 64;
/// How long a pipeline may be in the making with none coming out before the
/// threads are freed: what it waits for may be one of them.
const STUCK_MS: u64 = 300;
/// How long they stay free after that.
const FREE_MS: u64 = 3_000;

/// How many processors the threads are held to, of a process's `logical`:
/// one in six, at least one, so one core of six (two processors). `None`: not
/// held at all.
///
/// Played on six cores of a Ryzen 9 5900X (the test `a_frame_on_six_cores...`), a
/// frame of work spread in memory took 42 ms without those threads, 61.5 to
/// 62.8 ms with six of them free, 56 to 59 ms with them on four processors, 51 to
/// 56 ms on two and 48 to 50 ms on one; a frame of plain arithmetic took as long
/// in every case. It is the shared cache they take, then, more than the
/// processors. Two and not one: on one their work lasts twice as long again, and
/// whether the card waits for what comes out of it is not known.
fn processors_for(switch: Option<&str>, logical: u32) -> Option<u32> {
    let default = (logical / 6).max(1);
    let asked = match switch.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        None | Some("") => default,
        Some("0" | "off" | "false" | "no") => return None,
        // Not a number: as unset.
        Some(n) => n.parse().unwrap_or(default),
    };
    // All of them is no hold.
    (asked > 0 && asked < logical).then_some(asked)
}

/// The last `count` processors of `process`, a process's mask.
fn last_of(process: usize, count: u32) -> usize {
    let mut left = process;
    for _ in 0..process.count_ones().saturating_sub(count) {
        left &= left - 1;
    }
    left
}

/// What the title and the layer are doing at one look.
#[derive(Clone, Copy, Default)]
struct Now {
    ms: u64,
    /// The title's world has been drawn.
    world: bool,
    /// The title is held at its menu for its pipelines.
    held: bool,
    /// Pipelines queued and not made yet.
    queued: u64,
    /// Pipelines being made.
    making: u64,
    /// Pipelines made or loaded since the start.
    made: u64,
}

impl Now {
    fn read() -> Self {
        let [made, loaded, making, queued] = crate::pipeline::host_counts();
        Self {
            ms: crate::host::now_ms(),
            world: crate::HEAVY_SCENE_SEEN.load(std::sync::atomic::Ordering::Relaxed),
            held: crate::pipeline::holding_input(),
            queued,
            making,
            made: made + loaded,
        }
    }
}

/// Decides at each look whether the threads are held.
#[derive(Default)]
struct Judge {
    made: u64,
    /// When a pipeline last came out, or none was being made.
    moved_ms: u64,
    free_until_ms: u64,
}

impl Judge {
    fn confine(&mut self, now: Now) -> bool {
        if now.making == 0 || now.made != self.made {
            self.moved_ms = now.ms;
        }
        self.made = now.made;
        let stuck = now.ms.saturating_sub(self.moved_ms) >= STUCK_MS;
        if now.held || now.queued >= MANY || stuck {
            self.free_until_ms = now.ms + FREE_MS;
        }
        now.world && now.ms >= self.free_until_ms
    }
}

/// A thread of the runtime's, open while this process holds it (so that its
/// number names no other thread).
struct Thread {
    handle: *mut c_void,
    /// Its processors before it was first held.
    before: Option<usize>,
}

impl Drop for Thread {
    fn drop(&mut self) {
        // SAFETY: opened by `open`, closed once.
        unsafe { CloseHandle(self.handle) };
    }
}

impl Thread {
    /// Opens `id` if it is one of the runtime's background threads.
    fn open(id: u32) -> Option<Self> {
        // SAFETY: plain calls; a null handle is checked.
        let handle = unsafe { OpenThread(THREAD_QUERY_INFORMATION | THREAD_SET_INFORMATION, 0, id) };
        if handle.is_null() {
            return None;
        }
        let thread = Self { handle, before: None };
        name_of(handle).starts_with(NAMED).then_some(thread)
    }

    /// Holds the thread to `mask`, or gives it back what it had.
    fn place(&mut self, mask: Option<usize>) {
        let Some(to) = mask.or(self.before) else { return };
        // SAFETY: a live handle opened with the right to set it.
        let before = unsafe { SetThreadAffinityMask(self.handle, to) };
        if mask.is_none() {
            self.before = None;
        } else if before != 0 && self.before.is_none() {
            self.before = Some(before);
        }
    }
}

/// The name a thread was given, if any.
fn name_of(handle: *mut c_void) -> String {
    let mut text: *mut u16 = std::ptr::null_mut();
    // SAFETY: the system's string, zero ended, freed with `LocalFree`.
    unsafe {
        if GetThreadDescription(handle, &mut text) < 0 || text.is_null() {
            return String::new();
        }
        let length = (0..256).take_while(|&n| *text.add(n) != 0).count();
        let name = String::from_utf16_lossy(std::slice::from_raw_parts(text, length));
        LocalFree(text.cast());
        name
    }
}

/// The numbers of this process's threads.
fn threads() -> Vec<u32> {
    let mut ids = Vec::new();
    // SAFETY: a snapshot of the system's threads, walked with a sized entry and closed.
    unsafe {
        let process = GetCurrentProcessId();
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPTHREAD, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return ids;
        }
        let mut entry = THREADENTRY32 {
            dwSize: size_of::<THREADENTRY32>() as u32,
            ..std::mem::zeroed()
        };
        let mut more = Thread32First(snapshot, &mut entry) != 0;
        while more {
            if entry.th32OwnerProcessID == process {
                ids.push(entry.th32ThreadID);
            }
            more = Thread32Next(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    ids
}

/// The runtime's background threads and whether they are held.
struct Hold {
    mask: usize,
    on: bool,
    threads: HashMap<u32, Thread>,
}

impl Hold {
    fn new(mask: usize) -> Self {
        Self {
            mask,
            on: false,
            threads: HashMap::new(),
        }
    }

    fn wanted(&self) -> Option<usize> {
        self.on.then_some(self.mask)
    }

    /// Takes in the threads started since and lets go of those that ended.
    fn sweep(&mut self) {
        let ids = threads();
        self.threads.retain(|id, _| ids.contains(id));
        let mask = self.wanted();
        for id in ids {
            if let std::collections::hash_map::Entry::Vacant(entry) = self.threads.entry(id)
                && let Some(mut thread) = Thread::open(id)
            {
                thread.place(mask);
                entry.insert(thread);
            }
        }
    }

    fn set(&mut self, on: bool) {
        if self.on != on {
            self.on = on;
            let mask = self.wanted();
            for thread in self.threads.values_mut() {
                thread.place(mask);
            }
        }
    }
}

/// The processors this process may run on; `None` if they lie in more than
/// one group (a thread's mask names processors of one).
fn process_mask() -> Option<usize> {
    let (mut process, mut system) = (0usize, 0usize);
    // SAFETY: two out pointers.
    let ok = unsafe { GetProcessAffinityMask(GetCurrentProcess(), &mut process, &mut system) } != 0;
    (ok && process != 0).then_some(process)
}

/// Starts the watcher, once, for the host device's card.
pub(crate) fn start(nvidia: bool) {
    if !nvidia || crate::host::on_wine() {
        return;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let switch = std::env::var("HLE_NV_COMPILER_CORES").ok();
        let held = process_mask().and_then(|process| {
            processors_for(switch.as_deref(), process.count_ones()).map(|count| (count, last_of(process, count)))
        });
        static SAY: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        if hle_core::logging::report_on(&SAY, "HLE_LOG_PARTS") {
            tracing::info!(
                processors = held.map_or(0, |(count, _)| count),
                mask = format_args!("{:#x}", held.map_or(0, |(_, mask)| mask)),
                "NVIDIA: the driver's background shader compiles held to these processors while the world is drawn, 0 = not held (HLE_NV_COMPILER_CORES)"
            );
        }
        if let Some((_, mask)) = held {
            let started = std::thread::Builder::new().name("hle-nv-compiler".into()).spawn(move || watch(mask));
            if let Err(error) = started {
                tracing::warn!(%error, "NVIDIA: the driver's background shader compiles are not held, no thread for it");
            }
        }
    });
}

fn watch(mask: usize) {
    // SAFETY: the calling thread. It must get to run to free the others; it takes next to no time.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_ABOVE_NORMAL) };
    let (mut judge, mut hold) = (Judge::default(), Hold::new(mask));
    let mut look = 0u64;
    loop {
        std::thread::sleep(LOOK);
        look += 1;
        let confine = judge.confine(Now::read());
        hold.set(confine);
        if confine && look.is_multiple_of(if hold.threads.is_empty() { LOOKS_NONE_FOUND } else { LOOKS_A_SWEEP }) {
            hold.sweep();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_processor_in_six_unless_asked_otherwise() {
        for (logical, held) in [(4, 1), (8, 1), (12, 2), (16, 2), (24, 4), (32, 5)] {
            assert_eq!(processors_for(None, logical), Some(held), "{logical}");
        }
        assert_eq!(processors_for(Some("3"), 12), Some(3));
        assert_eq!(processors_for(Some(" 1 "), 12), Some(1));
        assert_eq!(processors_for(Some("what"), 12), Some(2));
        assert_eq!(processors_for(Some(""), 12), Some(2));
        for off in ["0", "off", "False", "no", "12", "99"] {
            assert_eq!(processors_for(Some(off), 12), None, "{off}");
        }
        assert_eq!(processors_for(None, 1), None);
    }

    #[test]
    fn the_last_processors_of_the_process_are_taken() {
        assert_eq!(last_of(0xfff, 2), 0xc00);
        assert_eq!(last_of(0xff_ffff, 4), 0xf0_0000);
        assert_eq!(last_of(0b1011_0100, 2), 0b1010_0000);
        assert_eq!(last_of(0b11, 5), 0b11);
        assert_eq!(last_of(usize::MAX, 1), 1 << 63);
    }

    fn playing(ms: u64) -> Now {
        Now {
            ms,
            world: true,
            made: 75_000,
            ..Now::default()
        }
    }

    #[test]
    fn the_threads_are_free_until_the_world_is_drawn_and_while_the_menu_is_held() {
        let mut judge = Judge::default();
        assert!(!judge.confine(Now { world: false, ..playing(10_000) }));
        assert!(!judge.confine(Now { held: true, ..playing(10_100) }));
        assert!(!judge.confine(playing(10_200)));
        assert!(judge.confine(playing(10_100 + FREE_MS)));
    }

    #[test]
    fn a_load_of_many_pipelines_frees_them_and_a_few_do_not() {
        let mut judge = Judge::default();
        assert!(judge.confine(Now { queued: MANY - 1, ..playing(10_000) }));
        assert!(!judge.confine(Now { queued: MANY, ..playing(10_100) }));
        assert!(!judge.confine(playing(10_100 + FREE_MS - 1)));
        assert!(judge.confine(playing(10_100 + FREE_MS)));
    }

    #[test]
    fn a_pipeline_that_does_not_come_out_frees_them() {
        let mut judge = Judge::default();
        let making = |ms, made| Now { making: 1, made, ..playing(ms) };
        assert!(judge.confine(playing(10_000)));
        // Each look another one was made: no hold-up.
        assert!((1..20).all(|n| judge.confine(making(10_000 + n * 200, 75_000 + n))));
        let last = 10_000 + 19 * 200;
        assert!(judge.confine(making(last + STUCK_MS - 1, 75_019)));
        assert!(!judge.confine(making(last + STUCK_MS, 75_019)));
        // Still not out: the time they stay free starts over.
        assert!(!judge.confine(making(last + STUCK_MS + FREE_MS, 75_019)));
        assert!(judge.confine(playing(last + STUCK_MS + 2 * FREE_MS)));
    }

    /// Threads that spin until told to stop, named as the runtime names its own or not.
    struct Spinners {
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        threads: Vec<std::thread::JoinHandle<()>>,
    }

    impl Spinners {
        fn new(count: usize, name: &str) -> Self {
            Self::resting(count, name, 0, Duration::ZERO)
        }

        /// As [`Self::new`], at `priority` and with a rest after each 4 ms or so of work.
        fn resting(count: usize, name: &str, priority: i32, rest: Duration) -> Self {
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let threads = (0..count)
                .map(|n| {
                    let stop = stop.clone();
                    std::thread::Builder::new()
                        .name(format!("{name} {n}"))
                        .spawn(move || {
                            // SAFETY: the calling thread.
                            unsafe { SetThreadPriority(GetCurrentThread(), priority) };
                            let own = if rest.is_zero() { Vec::new() } else { table(16) };
                            while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                                if rest.is_zero() {
                                    std::hint::black_box(work(2_000));
                                } else {
                                    std::hint::black_box(walk(&own, 400_000, true));
                                    std::thread::sleep(rest);
                                }
                            }
                        })
                        .unwrap()
                })
                .collect();
            Self { stop, threads }
        }

        fn ids(&self) -> Vec<u32> {
            use std::os::windows::io::AsRawHandle;
            // SAFETY: live handles.
            self.threads.iter().map(|t| unsafe { windows_sys::Win32::System::Threading::GetThreadId(t.as_raw_handle()) }).collect()
        }

        fn masks(&self) -> Vec<usize> {
            use std::os::windows::io::AsRawHandle;
            // The only call that tells a thread's mask sets it: what it was is put back.
            self.threads
                .iter()
                .map(|t| unsafe {
                    let was = SetThreadAffinityMask(t.as_raw_handle(), process_mask().unwrap());
                    SetThreadAffinityMask(t.as_raw_handle(), was);
                    was
                })
                .collect()
        }
    }

    impl Drop for Spinners {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::Relaxed);
            for thread in self.threads.drain(..) {
                let _ = thread.join();
            }
        }
    }

    fn work(steps: u64) -> u64 {
        // Not known to the compiler, or it takes the work out of the loops around it.
        (0..std::hint::black_box(steps)).fold(0x9e37_79b9_7f4a_7c15u64, |x, n| (x ^ n).rotate_left(13).wrapping_mul(0xff51_afd7_ed55_8ccd))
    }

    /// Reads (and writes) all over `table`, each place from what the last held, as work on
    /// objects spread in memory does.
    fn walk(table: &[std::sync::atomic::AtomicU64], steps: u64, write: bool) -> u64 {
        use std::sync::atomic::Ordering::Relaxed;
        let mut x = 0x9e37_79b9_7f4a_7c15u64;
        for n in 0..std::hint::black_box(steps) {
            x = (x ^ n).rotate_left(13).wrapping_mul(0xff51_afd7_ed55_8ccd);
            let at = &table[(x >> 20) as usize % table.len()];
            x ^= at.load(Relaxed);
            if write {
                at.store(x | 1, Relaxed);
            }
        }
        x
    }

    fn table(mib: usize) -> Vec<std::sync::atomic::AtomicU64> {
        (0..(mib as u64) << 17).map(std::sync::atomic::AtomicU64::new).collect()
    }

    #[test]
    fn only_the_runtimes_threads_are_held_and_they_get_their_processors_back() {
        let process = process_mask().unwrap();
        if process.count_ones() < 2 {
            return;
        }
        let mask = last_of(process, 1);
        let (runtime, others) = (Spinners::new(2, NAMED), Spinners::new(2, "another thread"));
        let mut hold = Hold::new(mask);
        hold.sweep();
        // Other tests make host devices: the runtime's own threads may be there too.
        let has = |hold: &Hold, spinners: &Spinners| spinners.ids().iter().filter(|&id| hold.threads.contains_key(id)).count();
        assert_eq!((has(&hold, &runtime), has(&hold, &others)), (2, 0), "by their name alone");
        assert_eq!(runtime.masks(), [process; 2], "found and not held yet");
        hold.set(true);
        assert_eq!(runtime.masks(), [mask; 2]);
        // One started since.
        let later = Spinners::new(1, NAMED);
        hold.sweep();
        assert_eq!(later.masks(), [mask]);
        assert_eq!(others.masks(), [process; 2]);
        hold.set(false);
        assert_eq!(runtime.masks(), [process; 2]);
        assert_eq!(later.masks(), [process]);
        // Held again, then one that ended is let go.
        hold.set(true);
        let ended = later.ids();
        drop(later);
        hold.sweep();
        assert!(!hold.threads.contains_key(&ended[0]));
        assert_eq!(has(&hold, &runtime), 2);
        assert_eq!(runtime.masks(), [mask; 2]);
        hold.set(false);
    }

    /// The runtime names its threads as [`NAMED`] says: there is none of that name, and one or
    /// more once a device is made.
    /// `cargo test -p hle-gpu nvcompiler -- --ignored --nocapture --exact nvcompiler::tests::the_runtimes_own_threads_are_found`
    #[test]
    #[ignore = "needs a Direct3D 12 card"]
    fn the_runtimes_own_threads_are_found() {
        use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_0;
        use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device};
        let mut hold = Hold::new(1);
        hold.sweep();
        assert!(hold.threads.is_empty(), "none before a device is made");
        let mut device: Option<ID3D12Device> = None;
        // SAFETY: an out pointer.
        unsafe { D3D12CreateDevice(None, D3D_FEATURE_LEVEL_12_0, &mut device) }.unwrap();
        std::thread::sleep(Duration::from_millis(500));
        hold.sweep();
        for (id, thread) in &hold.threads {
            println!("{id}: {:?}", name_of(thread.handle));
        }
        assert!(!hold.threads.is_empty());
    }

    /// What holding them brings a PC of six cores, played on this one: the process on twelve
    /// processors, a frame of serial work and of work for eight threads, and six of the
    /// runtime's threads as busy as they were on the RTX 3060's PC.
    /// `cargo test -p hle-gpu --release nvcompiler -- --ignored --nocapture --test-threads=1`
    #[test]
    #[ignore = "takes a minute of every processor it uses"]
    fn a_frame_on_six_cores_with_and_without_the_hold() {
        use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
        use std::sync::{Arc, Barrier};
        use windows_sys::Win32::System::Threading::{SetProcessAffinityMask, THREAD_PRIORITY_LOWEST};
        let whole = process_mask().unwrap();
        let six = 0xfffusize;
        assert_eq!(whole & six, six, "twelve processors");
        // SAFETY: this test's own process.
        assert!(unsafe { SetProcessAffinityMask(GetCurrentProcess(), six) } != 0);
        const FRAMES: u32 = 200;
        const HELPERS: usize = 7;
        let spent_ms = || {
            let mut t = [windows_sys::Win32::Foundation::FILETIME::default(); 4];
            let [a, b, c, d] = &mut t;
            // SAFETY: four out pointers.
            unsafe { windows_sys::Win32::System::Threading::GetProcessTimes(GetCurrentProcess(), a, b, c, d) };
            [t[2], t[3]].iter().map(|t| (u64::from(t.dwHighDateTime) << 32 | u64::from(t.dwLowDateTime)) as f64 / 1e4).sum::<f64>()
        };
        // A frame's time, and the processors the process took meanwhile.
        let shared = Arc::new(table(48));
        let frame_ms = |steps: u64| {
            let spent = spent_ms();
            let (begin, end) = (Arc::new(Barrier::new(HELPERS + 1)), Arc::new(Barrier::new(HELPERS + 1)));
            let left = Arc::new(AtomicU64::new(0));
            let helpers: Vec<_> = (0..HELPERS)
                .map(|_| {
                    let (begin, end, left, shared) = (begin.clone(), end.clone(), left.clone(), shared.clone());
                    std::thread::spawn(move || {
                        for _ in 0..FRAMES {
                            begin.wait();
                            while left.fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_ok() {
                                std::hint::black_box(walk(&shared, steps, false));
                            }
                            end.wait();
                        }
                    })
                })
                .collect();
            let started = std::time::Instant::now();
            for _ in 0..FRAMES {
                // The frame's serial part, then what its threads share.
                std::hint::black_box(walk(&shared, steps * 24, false));
                left.store(160, Relaxed);
                begin.wait();
                while left.fetch_update(Relaxed, Relaxed, |n| n.checked_sub(1)).is_ok() {
                    std::hint::black_box(walk(&shared, steps, false));
                }
                end.wait();
            }
            let whole = started.elapsed().as_secs_f64() * 1000.0;
            helpers.into_iter().for_each(|h| h.join().unwrap());
            (whole / f64::from(FRAMES), (spent_ms() - spent) / whole)
        };
        let steps = 20_000;
        let alone = frame_ms(steps);
        // The priority the runtime gives them is not known: the two ends.
        for (priority, named) in [(0, "normal"), (THREAD_PRIORITY_LOWEST, "lowest")] {
            let runtime = Spinners::resting(6, NAMED, priority, Duration::from_millis(1));
            for round in 0..2 {
                let mut line = format!("{named} priority, round {round}: none {:.1} ms ({:.1} processors)", alone.0, alone.1);
                let mut free = 0.0;
                for switch in ["0", "1", "2", "3", "4"] {
                    let count = processors_for(Some(switch), 12);
                    let mut hold = Hold::new(last_of(six, count.unwrap_or(12)));
                    hold.sweep();
                    assert_eq!(hold.threads.len(), 6);
                    hold.set(count.is_some());
                    let (ms, processors) = frame_ms(steps);
                    hold.set(false);
                    if count.is_none() {
                        free = ms;
                    }
                    line += &format!(", held to {switch}: {ms:.1} ms ({processors:.1}, {:+.1} % fps)", (free / ms - 1.0) * 100.0);
                }
                println!("{line}");
            }
            drop(runtime);
        }
        // SAFETY: as above.
        unsafe { SetProcessAffinityMask(GetCurrentProcess(), whole) };
    }
}
