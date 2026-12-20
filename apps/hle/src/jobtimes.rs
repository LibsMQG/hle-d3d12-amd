//! The title's job system timed for the log only (`HLE_JOB_TIMES=1`, off
//! by default; nothing the title does changes): when each task begins and
//! ends, when each worker finds its queue empty, and how many deferred
//! script slots run a frame. Written in bursts of frames to a file beside
//! the logs (`compiti-pid<pid>.bin`), read by `mappa-strato/strozzature.py`,
//! which measures the waits behind the job graph's order arcs and barriers.
//! The places come from the reading L28 (`hle_game::hooks::JobTimes`).
//!
//! File: "HLEJOBS2", u64 counter frequency, u64 image base, then records `u32 kind, u32
//! length, payload`, little endian:
//! - 1 frame begun: u64 counter, u64 0, u32 burst, u32 script slots run in
//!   the frame it closes (`u32::MAX` on a burst's first frame);
//! - 2 task begun: u64 task, u64 counter, u32 thread, u32 how (0 the first
//!   of `jobs_task_execute`'s chain, 1 handed back in the chain);
//! - 4 task ended (`jobs_task_release_successors`): u64 task, u64 counter,
//!   u32 thread, u32 0;
//! - 5 chain run: u64 counter in, u64 counter out, u32 thread, u32 0;
//! - 6 worker without work: u64 counter from, u64 counter to, u32 thread, u32 0;
//! - 3 task seen: u64 task, u64 vtable, u64 group (+80h), u32 slot (+88h),
//!   u16 number (+CEh), u16 dependents (+98h), u8 +72h, 7 bytes 0, u64 +78h,
//!   u64 body (+50h),
//!   then the dependents' task pointers (+90h). Written again each burst.

use std::cell::Cell;
use std::collections::HashSet;
use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn QueryPerformanceCounter(count: *mut i64) -> i32;
    fn QueryPerformanceFrequency(frequency: *mut i64) -> i32;
    fn GetCurrentThreadId() -> u32;
    fn VirtualQuery(address: *const core::ffi::c_void, buffer: *mut Region, length: usize) -> usize;
}

#[repr(C)]
struct Region {
    base_address: usize,
    allocation_base: usize,
    allocation_protect: u32,
    partition_id: u16,
    region_size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

/// Frames in a burst, seconds between the starts of two, and bursts at most.
const BURST_FRAMES: u32 = 30;
const BURST_EVERY_S: u64 = 30;
const BURSTS: u32 = 70;

static ON: AtomicBool = AtomicBool::new(false);
/// Whether a burst is being recorded (read by the hooks, and by the chain stub).
static ACTIVE: AtomicBool = AtomicBool::new(false);
static SLOTS_RUN: AtomicU32 = AtomicU32::new(0);
static BEGUN: AtomicU64 = AtomicU64::new(0);
static ENDED: AtomicU64 = AtomicU64::new(0);

static EXECUTE: AtomicUsize = AtomicUsize::new(0);
static RELEASED: AtomicUsize = AtomicUsize::new(0);
static DISPATCH: AtomicUsize = AtomicUsize::new(0);
static SCRIPT_SLOT: AtomicUsize = AtomicUsize::new(0);
static QUEUE_POP: AtomicUsize = AtomicUsize::new(0);
/// The address `jobs_task_execute`'s chain call returns to.
static CHAIN_RETURN: AtomicUsize = AtomicUsize::new(0);

/// One thread's records, taken by the writer.
struct Records(Mutex<Vec<u8>>);
static ALL: Mutex<Vec<&'static Records>> = Mutex::new(Vec::new());
thread_local! {
    static MINE: Cell<Option<&'static Records>> = const { Cell::new(None) };
    static IDLE_SINCE: Cell<u64> = const { Cell::new(0) };
}

struct Bursts {
    burst: u32,
    left: u32,
    next_at: u64,
    slots: Vec<u32>,
    begun: u64,
    ended: u64,
}
static BURSTS_NOW: Mutex<Bursts> =
    Mutex::new(Bursts { burst: 0, left: 0, next_at: 0, slots: Vec::new(), begun: 0, ended: 0 });
static FREQUENCY: AtomicU64 = AtomicU64::new(0);

fn now() -> u64 {
    let mut c = 0i64;
    // SAFETY: writes the counter into `c`.
    unsafe { QueryPerformanceCounter(&mut c) };
    c as u64
}

fn thread() -> u32 {
    // SAFETY: no arguments.
    unsafe { GetCurrentThreadId() }
}

fn push(bytes: &[u8]) {
    let mine = MINE.with(|m| m.get()).unwrap_or_else(|| {
        let r: &'static Records = Box::leak(Box::new(Records(Mutex::new(Vec::with_capacity(1 << 20)))));
        ALL.lock().unwrap_or_else(|e| e.into_inner()).push(r);
        MINE.with(|m| m.set(Some(r)));
        r
    });
    mine.0.lock().unwrap_or_else(|e| e.into_inner()).extend_from_slice(bytes);
}

fn record(kind: u32, a: u64, b: u64, c: u32, d: u32) {
    let mut r = [0u8; 32];
    r[0..4].copy_from_slice(&kind.to_le_bytes());
    r[4..8].copy_from_slice(&24u32.to_le_bytes());
    r[8..16].copy_from_slice(&a.to_le_bytes());
    r[16..24].copy_from_slice(&b.to_le_bytes());
    r[24..28].copy_from_slice(&c.to_le_bytes());
    r[28..32].copy_from_slice(&d.to_le_bytes());
    push(&r);
}

type Four = extern "system" fn(usize, usize, usize, usize) -> usize;

fn original(at: &AtomicUsize) -> Four {
    // SAFETY: the address the detour stored, of the function's moved start.
    unsafe { std::mem::transmute::<usize, Four>(at.load(Ordering::Acquire)) }
}

/// `jobs_task_execute`: the first task of the chain begins; the chain's run.
extern "system" fn execute(a: usize, b: usize, c: usize, d: usize) -> usize {
    let run = original(&EXECUTE);
    if !ACTIVE.load(Ordering::Relaxed) {
        return run(a, b, c, d);
    }
    let (t, at) = (thread(), now());
    record(2, a as u64, at, t, 0);
    BEGUN.fetch_add(1, Ordering::Relaxed);
    let r = run(a, b, c, d);
    record(5, at, now(), t, 0);
    r
}

/// `jobs_task_release_successors`: a task ended. It may run under the graph's
/// lock: only the time and a write to this thread's records.
extern "system" fn released(a: usize, b: usize, c: usize, d: usize) -> usize {
    if ACTIVE.load(Ordering::Relaxed) {
        record(4, a as u64, now(), thread(), 0);
        ENDED.fetch_add(1, Ordering::Relaxed);
    }
    original(&RELEASED)(a, b, c, d)
}

/// The body of a deferred script slot.
extern "system" fn script_slot(a: usize, b: usize, c: usize, d: usize) -> usize {
    SLOTS_RUN.fetch_add(1, Ordering::Relaxed);
    original(&SCRIPT_SLOT)(a, b, c, d)
}

/// `jobs_group_queue_pop`: the stretches a worker finds nothing.
extern "system" fn queue_pop(a: usize, b: usize, c: usize, d: usize) -> usize {
    let r = original(&QUEUE_POP)(a, b, c, d);
    if !ACTIVE.load(Ordering::Relaxed) {
        IDLE_SINCE.with(|s| s.set(0));
        return r;
    }
    IDLE_SINCE.with(|s| {
        if r == 0 {
            if s.get() == 0 {
                s.set(now());
            }
        } else if s.get() != 0 {
            record(6, s.get(), now(), thread(), 0);
            s.set(0);
        }
    });
    r
}

/// After `jobs_dispatch_ready` returned to the chain: `*next` begins on this thread.
extern "C" fn chained(next: *const usize) {
    if next.is_null() || !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    // SAFETY: the caller's own slot (`jobs_task_execute`'s [rsp+38h]), just written.
    let task = unsafe { *next };
    if task != 0 {
        record(2, task as u64, now(), thread(), 1);
        BEGUN.fetch_add(1, Ordering::Relaxed);
    }
}

/// In place of `jobs_dispatch_ready`: when a burst is on and the call is the
/// chain's (its return address), the function as it was with every argument
/// register and up to four stack arguments, then [`chained`] with the `next`
/// slot it was given, its answer in rax and xmm0 kept. Else straight on.
#[unsafe(naked)]
extern "C" fn dispatch() {
    core::arch::naked_asm!(
        "cmp byte ptr [rip + {active}], 0",
        "je 2f",
        "mov rax, qword ptr [rsp]",
        "cmp rax, qword ptr [rip + {expect}]",
        "jne 2f",
        "push rdx",
        "sub rsp, 0x60",
        "mov rax, qword ptr [rsp + 0x90]",
        "mov qword ptr [rsp + 0x20], rax",
        "mov rax, qword ptr [rsp + 0x98]",
        "mov qword ptr [rsp + 0x28], rax",
        "mov rax, qword ptr [rsp + 0xa0]",
        "mov qword ptr [rsp + 0x30], rax",
        "mov rax, qword ptr [rsp + 0xa8]",
        "mov qword ptr [rsp + 0x38], rax",
        "call qword ptr [rip + {original}]",
        "mov qword ptr [rsp + 0x40], rax",
        "movups xmmword ptr [rsp + 0x48], xmm0",
        "mov rcx, qword ptr [rsp + 0x60]",
        "call {chained}",
        "movups xmm0, xmmword ptr [rsp + 0x48]",
        "mov rax, qword ptr [rsp + 0x40]",
        "add rsp, 0x68",
        "ret",
        "2:",
        "jmp qword ptr [rip + {original}]",
        active = sym ACTIVE,
        expect = sym CHAIN_RETURN,
        original = sym DISPATCH,
        chained = sym chained,
    )
}

/// A frame begins (the frame-begin hook): bursts start and end here.
pub fn frame() {
    if !ON.load(Ordering::Relaxed) {
        return;
    }
    let at = now();
    let slots = SLOTS_RUN.swap(0, Ordering::Relaxed);
    let mut b = BURSTS_NOW.lock().unwrap_or_else(|e| e.into_inner());
    if b.left > 0 {
        record(1, at, 0, b.burst, slots);
        b.slots.push(slots);
        b.left -= 1;
        if b.left == 0 {
            ACTIVE.store(false, Ordering::Relaxed);
            let begun = BEGUN.load(Ordering::Relaxed) - b.begun;
            let ended = ENDED.load(Ordering::Relaxed) - b.ended;
            let mut s = b.slots.clone();
            s.sort_unstable();
            tracing::info!(
                "job times: burst {}, {} frames, {} tasks begun, {} ended, script slots per frame min {} median {} max {}",
                b.burst,
                s.len(),
                begun,
                ended,
                s.first().copied().unwrap_or(0),
                s.get(s.len() / 2).copied().unwrap_or(0),
                s.last().copied().unwrap_or(0)
            );
        }
    } else if b.burst < BURSTS && at >= b.next_at {
        b.burst += 1;
        b.left = BURST_FRAMES;
        b.next_at = at + BURST_EVERY_S * FREQUENCY.load(Ordering::Relaxed);
        b.slots.clear();
        b.begun = BEGUN.load(Ordering::Relaxed);
        b.ended = ENDED.load(Ordering::Relaxed);
        record(1, at, 0, b.burst, u32::MAX);
        ACTIVE.store(true, Ordering::Relaxed);
    }
}

/// Whether `[at, at + len)` lies in one committed, readable region.
fn readable(at: usize, len: usize) -> bool {
    let Some(end) = at.checked_add(len) else { return false };
    let mut m = core::mem::MaybeUninit::<Region>::zeroed();
    // SAFETY: the query reads no memory at `at`.
    if unsafe { VirtualQuery(at as *const _, m.as_mut_ptr(), size_of::<Region>()) } < size_of::<Region>() {
        return false;
    }
    // SAFETY: filled by the query.
    let m = unsafe { m.assume_init() };
    m.state == 0x1000
        && m.protect & (0x01 | 0x100) == 0
        && m.protect & (0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80) != 0
        && at >= m.base_address
        && m.base_address.checked_add(m.region_size).is_some_and(|e| end <= e)
}

/// The task's fields that make the graph's arcs, as a record (kind 3).
fn seen(task: usize) -> Option<Vec<u8>> {
    if task == 0 || !readable(task, 0x100) {
        return None;
    }
    // SAFETY: readable, checked just above; the fields of a live task.
    let (vt, group, slot, number, deps, count, b72, q78, body) = unsafe {
        let p = task as *const u8;
        (
            (p as *const u64).read_unaligned(),
            (p.add(0x80) as *const u64).read_unaligned(),
            (p.add(0x88) as *const u32).read_unaligned(),
            (p.add(0xCE) as *const u16).read_unaligned(),
            (p.add(0x90) as *const u64).read_unaligned(),
            (p.add(0x98) as *const u16).read_unaligned(),
            p.add(0x72).read(),
            (p.add(0x78) as *const u64).read_unaligned(),
            (p.add(0x50) as *const u64).read_unaligned(),
        )
    };
    let count = if count > 0 && readable(deps as usize, count as usize * 8) { count } else { 0 };
    let mut r = Vec::with_capacity(64 + 8 * count as usize);
    r.extend_from_slice(&3u32.to_le_bytes());
    r.extend_from_slice(&(56u32 + 8 * count as u32).to_le_bytes());
    r.extend_from_slice(&(task as u64).to_le_bytes());
    r.extend_from_slice(&vt.to_le_bytes());
    r.extend_from_slice(&group.to_le_bytes());
    r.extend_from_slice(&slot.to_le_bytes());
    r.extend_from_slice(&number.to_le_bytes());
    r.extend_from_slice(&count.to_le_bytes());
    r.push(b72);
    r.extend_from_slice(&[0; 7]);
    r.extend_from_slice(&q78.to_le_bytes());
    r.extend_from_slice(&body.to_le_bytes());
    for i in 0..count as usize {
        // SAFETY: readable, checked above.
        let d = unsafe { ((deps as usize + 8 * i) as *const u64).read_unaligned() };
        r.extend_from_slice(&d.to_le_bytes());
    }
    Some(r)
}

/// Takes every thread's records into the file, with each task met for the
/// first time in this burst described.
fn writer(mut file: std::io::BufWriter<std::fs::File>) {
    let mut met: HashSet<u64> = HashSet::new();
    let mut burst = 0u32;
    loop {
        std::thread::sleep(std::time::Duration::from_millis(200));
        let now_burst = BURSTS_NOW.lock().unwrap_or_else(|e| e.into_inner()).burst;
        if now_burst != burst {
            burst = now_burst;
            met.clear();
        }
        let all: Vec<&'static Records> = ALL.lock().unwrap_or_else(|e| e.into_inner()).clone();
        for r in all {
            let taken = std::mem::replace(&mut *r.0.lock().unwrap_or_else(|e| e.into_inner()), Vec::with_capacity(1 << 20));
            if taken.is_empty() {
                continue;
            }
            let _ = file.write_all(&taken);
            let mut at = 0;
            while at + 8 <= taken.len() {
                let kind = u32::from_le_bytes(taken[at..at + 4].try_into().unwrap_or_default());
                let len = u32::from_le_bytes(taken[at + 4..at + 8].try_into().unwrap_or_default()) as usize;
                if (kind == 2 || kind == 4) && at + 16 <= taken.len() {
                    let task = u64::from_le_bytes(taken[at + 8..at + 16].try_into().unwrap_or_default());
                    if met.insert(task)
                        && let Some(s) = seen(task as usize)
                    {
                        let _ = file.write_all(&s);
                    }
                }
                at += 8 + len;
            }
        }
        let _ = file.flush();
    }
}

/// Detours the title's job functions in the image at `base`, if `HLE_JOB_TIMES`
/// is on and it is a build we have them for. Call before the title runs.
pub fn install(blake3_hex: &str, base: usize) {
    if !hle_core::switch::on("HLE_JOB_TIMES") {
        return;
    }
    let Some(j) = hle_game::hooks::hooks(blake3_hex).and_then(|h| h.job_times.as_ref()) else {
        tracing::warn!("job times: none for this build (HLE_JOB_TIMES): nothing is recorded");
        return;
    };
    let mut f = 0i64;
    // SAFETY: writes the frequency into `f`.
    unsafe { QueryPerformanceFrequency(&mut f) };
    FREQUENCY.store(f as u64, Ordering::Relaxed);
    let dir = std::path::PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default()).join("hle").join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join(format!("compiti-pid{}.bin", std::process::id()));
    let mut file = match std::fs::File::create(&path) {
        Ok(file) => std::io::BufWriter::with_capacity(8 << 20, file),
        Err(e) => {
            tracing::warn!("job times: {} not made: {e}; nothing is recorded", path.display());
            return;
        }
    };
    let _ = file.write_all(b"HLEJOBS2");
    let _ = file.write_all(&(f as u64).to_le_bytes());
    let _ = file.write_all(&(base as u64).to_le_bytes());
    CHAIN_RETURN.store(base + j.chain_return, Ordering::Release);
    let places: [(&str, &hle_game::hooks::Function, usize, &AtomicUsize); 5] = [
        ("jobs_task_execute", &j.execute, execute as *const () as usize, &EXECUTE),
        ("jobs_task_release_successors", &j.released, released as *const () as usize, &RELEASED),
        ("jobs_dispatch_ready", &j.dispatch, dispatch as *const () as usize, &DISPATCH),
        ("script slot body", &j.script_slot, script_slot as *const () as usize, &SCRIPT_SLOT),
        ("jobs_group_queue_pop", &j.queue_pop, queue_pop as *const () as usize, &QUEUE_POP),
    ];
    let mut placed = 0;
    for (name, f, hook, original) in places {
        // SAFETY: the table is for this exact image (its hash), mapped at `base`, and no title
        // code runs yet; each hook passes its function's arguments and answer through.
        match unsafe { hle_loader::detour(base + f.rva, f.entry, f.rip_relative, hook, original) } {
            Ok(()) => placed += 1,
            Err(e) => tracing::warn!("job times: {name} at title+{:#x} not placed: {e}", f.rva),
        }
    }
    if std::thread::Builder::new().name("hle-job-times".into()).spawn(move || writer(file)).is_err() {
        tracing::warn!("job times: the writer thread not started; nothing is recorded");
        return;
    }
    ON.store(true, Ordering::Release);
    tracing::info!(
        "job times: on (HLE_JOB_TIMES), {placed} of 5 hooks placed, bursts of {BURST_FRAMES} frames every {BURST_EVERY_S} s, at most {BURSTS}, file {}",
        path.display()
    );
}
