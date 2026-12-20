//! The order the recording threads take the title's parallel render phases
//! in, the lighting phase cut in up to four parts and phase 11 in two, and
//! an optional priority boost for the longest phases. All off by default;
//! each comes on with its own switch, and only on a build that has a
//! `hle_game::render_order` table (by its hash), after every byte it
//! writes over has been checked.
//!
//! Adapted from community work (GPL-3.0-or-later).
//!
//! - `HLE_SUBRENDER_LPT=1`: longest-ready-first. When a wave of phases is
//!   queued, the ready phases measured at 1.2 ms or more move to its head,
//!   the longest first (six at most, and two recording threads always take
//!   the rest in the title's order); a thread about to take a head that is
//!   not ready, or much shorter than a ready one behind it, takes that one.
//!   The order of the lists sent to the card does not change: each phase
//!   keeps its own list slot. Each phase's time is measured as it runs (a
//!   moving average, 7/8 old).
//! - `HLE_LIGHTING_SPLIT=1` (or `4`; `2`, `3` fewer parts): the lighting
//!   phase runs as up to four phases of ours on as many threads, each
//!   jumping to its own part of the title's function and waiting for the
//!   part before where the title's own order needs it.
//! - `HLE_P11_SPLIT=1`: phase 11 (scene, water, reflections) in two.
//! - `HLE_SUBRENDER_BOOST=1` (above normal) or `2` (highest): the lighting
//!   parts and the ray-tracing phase run at that priority, never lower
//!   than the thread already has. Off by default.
//! - `HLE_LOG_SUBRENDER=1`: every 5 s, how long the recording threads'
//!   rounds take, the tail (the last thread's end against the others'),
//!   what was moved and what the parts take. With the rest off it only
//!   measures (the run hook is placed, nothing is moved).

use std::cell::{Cell, UnsafeCell};
use std::sync::atomic::{
    AtomicBool, AtomicI32, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering,
};
use std::sync::{Condvar, Mutex, OnceLock};

use hle_game::render_order::{Bytes, CallSite, RenderOrder};

/// The build's own recording threads.
const BUILT: usize = 5;

static TABLE: OnceLock<&'static RenderOrder> = OnceLock::new();
static BASE: AtomicUsize = AtomicUsize::new(0);

/// The table; only called from hooks that exist once it is set.
#[inline]
fn t() -> &'static RenderOrder {
    TABLE.get().expect("render order table set before any hook")
}

#[inline]
fn base() -> usize {
    BASE.load(Ordering::Relaxed)
}

// ---------------------------------------------------------------------------
// Switches
// ---------------------------------------------------------------------------

fn off_word(v: &str) -> bool {
    matches!(
        v.trim().to_ascii_lowercase().as_str(),
        "" | "0" | "off" | "false" | "no"
    )
}

/// The scheduling mode (`HLE_SUBRENDER_LPT`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mode {
    /// The title's order.
    Off,
    /// The `n` longest ready phases first, by their starting weights only.
    TopN(usize),
    /// Ready phases of 1.2 ms or more first, longest first, by measured times.
    Dynamic,
}

fn parse_mode(val: Option<&str>) -> Mode {
    let Some(val) = val else { return Mode::Off };
    let s = val.trim().to_ascii_lowercase();
    match s.as_str() {
        "1" | "on" | "true" | "yes" | "dyn" | "dynamic" | "auto" | "all" => Mode::Dynamic,
        "top4" => Mode::TopN(4),
        "top6" => Mode::TopN(6),
        _ if off_word(&s) => Mode::Off,
        _ => Mode::Off,
    }
}

fn mode() -> Mode {
    static MODE: OnceLock<Mode> = OnceLock::new();
    *MODE.get_or_init(|| parse_mode(std::env::var("HLE_SUBRENDER_LPT").ok().as_deref()))
}

/// `HLE_LPT_HOIST_DEP`: whether a ready phase that had a dependency may be
/// moved, and how many at most (default `cap6`).
fn parse_hoist_dep(val: Option<&str>) -> (bool, usize) {
    match val.unwrap_or("cap6").trim().to_ascii_lowercase().as_str() {
        "0" | "off" | "false" | "no" => (false, 128),
        "cap5" => (true, 5),
        "cap7" => (true, 7),
        "ready" => (true, 128),
        _ => (true, 6),
    }
}

fn hoist_dep() -> (bool, usize) {
    static CFG: OnceLock<(bool, usize)> = OnceLock::new();
    *CFG.get_or_init(|| parse_hoist_dep(std::env::var("HLE_LPT_HOIST_DEP").ok().as_deref()))
}

/// `HLE_LPT_DYNAMIC_POP` (on with the schedule): a thread may take a later
/// ready phase in place of a head that is not ready or much shorter.
fn dynamic_pop() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("HLE_LPT_DYNAMIC_POP").map_or(true, |v| !off_word(&v)))
}

/// `HLE_LIGHTING_SPLIT`: the lighting phase's parts, 0 (off, default), 2, 3
/// or 4 (`1` and `on` are 4).
fn parse_light_parts(val: Option<&str>) -> u8 {
    match val.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("2") => 2,
        Some("3") => 3,
        Some("1" | "4" | "on" | "true" | "yes") => 4,
        _ => 0,
    }
}

fn light_parts() -> u8 {
    static N: OnceLock<u8> = OnceLock::new();
    *N.get_or_init(|| parse_light_parts(std::env::var("HLE_LIGHTING_SPLIT").ok().as_deref()))
}

fn p11_split_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("HLE_P11_SPLIT").is_ok_and(|v| !off_word(&v)))
}

const THREAD_PRIORITY_ABOVE_NORMAL: i32 = 1;
const THREAD_PRIORITY_HIGHEST: i32 = 2;
const THREAD_PRIORITY_ERROR_RETURN: i32 = i32::MAX;

/// `HLE_SUBRENDER_BOOST`: the priority the lighting parts and the
/// ray-tracing phase run at; none by default.
fn parse_boost(val: Option<&str>) -> Option<i32> {
    match val.map(|v| v.trim().to_ascii_lowercase()).as_deref() {
        Some("1" | "on" | "above") => Some(THREAD_PRIORITY_ABOVE_NORMAL),
        Some("2" | "highest") => Some(THREAD_PRIORITY_HIGHEST),
        _ => None,
    }
}

fn boost() -> Option<i32> {
    static P: OnceLock<Option<i32>> = OnceLock::new();
    *P.get_or_init(|| parse_boost(std::env::var("HLE_SUBRENDER_BOOST").ok().as_deref()))
}

/// `HLE_LIGHTING_3WAY_SYNC`: what Part C waits for before it starts (none
/// by default, as tried by the authors).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum ThreeWaySync {
    None,
    Past46,
    Past47,
    Full,
}

fn three_way_sync() -> ThreeWaySync {
    static MODE: OnceLock<ThreeWaySync> = OnceLock::new();
    *MODE.get_or_init(|| {
        match std::env::var("HLE_LIGHTING_3WAY_SYNC")
            .map(|v| v.trim().to_ascii_lowercase())
            .as_deref()
        {
            Ok("past46" | "46") => ThreeWaySync::Past46,
            Ok("past47" | "47") => ThreeWaySync::Past47,
            Ok("full" | "all") => ThreeWaySync::Full,
            _ => ThreeWaySync::None,
        }
    })
}

/// `HLE_LOG_SUBRENDER`: the 5-second line (off by default).
fn log_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("HLE_LOG_SUBRENDER").is_ok_and(|v| !off_word(&v)))
}

// ---------------------------------------------------------------------------
// Checks and placing
// ---------------------------------------------------------------------------

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// # Safety
/// Each range is mapped in the image at `base`.
unsafe fn check_bytes(base: usize, checks: &[Bytes]) -> Result<(), String> {
    for c in checks {
        // SAFETY: mapped image, by contract.
        let now = unsafe { std::slice::from_raw_parts((base + c.rva) as *const u8, c.old.len()) };
        if now != c.old {
            return Err(format!(
                "{} at title+{:#x} is {} (expected {})",
                c.name,
                c.rva,
                hex(now),
                hex(c.old)
            ));
        }
    }
    Ok(())
}

/// # Safety
/// Each site is mapped in the image at `base`.
unsafe fn check_sites(base: usize, sites: &[CallSite]) -> Result<(), String> {
    for s in sites {
        // SAFETY: mapped image, by contract.
        let now = unsafe { std::slice::from_raw_parts((base + s.rva) as *const u8, 5) };
        if s.old[0] != 0xE8 || now != s.old {
            return Err(format!(
                "{} at title+{:#x} is {} (expected {})",
                s.name,
                s.rva,
                hex(now),
                hex(&s.old)
            ));
        }
    }
    Ok(())
}

/// The TLS-array load `mov rcx, gs:[0x58]`.
const TLS_RCX_LOAD: [u8; 9] = [0x65, 0x48, 0x8B, 0x0C, 0x25, 0x58, 0x00, 0x00, 0x00];
/// What `hle_loader::tls` leaves after its call of a thunk.
const TLS_RELOCATED_TAIL: [u8; 4] = [0x0F, 0x1F, 0x40, 0x00];
/// The `rcx` thunk: `mov rcx, gs:[0x58]; lea rcx, [rcx + disp32]; ret`.
const TLS_RCX_THUNK_LEN: usize = 17;

#[repr(C)]
struct MemoryBasicInformation {
    base_address: usize,
    allocation_base: usize,
    allocation_protect: u32,
    partition_id: u16,
    region_size: usize,
    state: u32,
    protect: u32,
    kind: u32,
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetCurrentThread() -> isize;
    fn GetThreadPriority(thread: isize) -> i32;
    fn SetThreadPriority(thread: isize, priority: i32) -> i32;
    fn VirtualQuery(
        address: *const core::ffi::c_void,
        buffer: *mut MemoryBasicInformation,
        length: usize,
    ) -> usize;
}

/// Whether `[addr, addr + len)` lies in one committed, readable region.
fn readable(addr: usize, len: usize) -> bool {
    const MEM_COMMIT: u32 = 0x1000;
    const NO_ACCESS_OR_GUARD: u32 = 0x01 | 0x100;
    const READ: u32 = 0x02 | 0x04 | 0x08 | 0x20 | 0x40 | 0x80;
    let Some(end) = addr.checked_add(len) else {
        return false;
    };
    let mut m = core::mem::MaybeUninit::<MemoryBasicInformation>::zeroed();
    // SAFETY: the query reads no memory at `addr`.
    let got = unsafe {
        VirtualQuery(
            addr as *const _,
            m.as_mut_ptr(),
            core::mem::size_of::<MemoryBasicInformation>(),
        )
    };
    if got < core::mem::size_of::<MemoryBasicInformation>() {
        return false;
    }
    // SAFETY: filled by the query.
    let m = unsafe { m.assume_init() };
    m.state == MEM_COMMIT
        && m.protect & NO_ACCESS_OR_GUARD == 0
        && m.protect & READ != 0
        && addr >= m.base_address
        && m.base_address
            .checked_add(m.region_size)
            .is_some_and(|e| end <= e)
}

fn is_rcx_thunk(bytes: &[u8]) -> bool {
    bytes.len() == TLS_RCX_THUNK_LEN
        && bytes[..9] == TLS_RCX_LOAD
        && bytes[9..12] == [0x48, 0x8D, 0x89]
        && {
            let disp = u32::from_le_bytes([bytes[12], bytes[13], bytes[14], bytes[15]]);
            disp != 0 && disp.is_multiple_of(8)
        }
        && bytes[16] == 0xC3
}

/// Whether the nine bytes at `at` load the TLS array into rcx: the title's
/// own instruction, or our call of the `rcx` thunk in its place.
fn is_rcx_tls_load(at: usize, bytes: &[u8; 9]) -> bool {
    if *bytes == TLS_RCX_LOAD {
        return true;
    }
    if bytes[0] != 0xE8 || bytes[5..] != TLS_RELOCATED_TAIL {
        return false;
    }
    let rel = i32::from_le_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    let target = (at + 5).wrapping_add(rel as isize as usize);
    // SAFETY: checked readable first.
    rel != 0
        && readable(target, TLS_RCX_THUNK_LEN)
        && is_rcx_thunk(unsafe {
            std::slice::from_raw_parts(target as *const u8, TLS_RCX_THUNK_LEN)
        })
}

/// # Safety
/// The prefix and the nine bytes after it are mapped.
unsafe fn check_tls_load(base: usize, c: &Bytes) -> Result<(), String> {
    let at = base + c.rva;
    // SAFETY: mapped, by contract.
    let now = unsafe { std::slice::from_raw_parts(at as *const u8, c.old.len() + 9) };
    let load: &[u8; 9] = now[c.old.len()..].try_into().expect("nine bytes");
    if now[..c.old.len()] != *c.old || !is_rcx_tls_load(at + c.old.len(), load) {
        return Err(format!(
            "{} at title+{:#x} is {} (expected {} and the TLS load)",
            c.name,
            c.rva,
            hex(now),
            hex(c.old)
        ));
    }
    Ok(())
}

/// How a checked call site is hooked.
#[derive(Clone, Copy)]
enum Hook {
    /// Still a call, to a function of ours with the callee's signature.
    Call(usize),
    /// A `jmp` to a stub of ours that makes the call itself and jumps back,
    /// or jumps elsewhere in the title for a part.
    Jump(usize),
}

/// # Safety
/// As [`place_all`].
unsafe fn place_one(base: usize, s: &CallSite, h: Hook) -> Result<(), hle_loader::DetourError> {
    let at = base + s.rva;
    match h {
        // SAFETY: as this function's contract.
        Hook::Call(f) => unsafe { hle_loader::call_site(at, &s.old, f) },
        // SAFETY: five bytes of one whole call that no branch enters but at
        // its first byte; the stub replays the call.
        Hook::Jump(f) => unsafe { hle_loader::replace(at, &s.old, f) },
    }
}

/// Places every hook of one group or none: all sites are checked first, and
/// the ones placed before a failure are put back.
///
/// # Safety
/// `base` is the mapped image the table is for; no title thread runs yet.
unsafe fn place_all(base: usize, sites: &[(CallSite, Hook)]) -> Result<(), String> {
    let only: Vec<CallSite> = sites.iter().map(|&(s, _)| s).collect();
    // SAFETY: as this function's contract.
    unsafe { check_sites(base, &only)? };
    for (n, (s, h)) in sites.iter().enumerate() {
        // SAFETY: checked above.
        if let Err(e) = unsafe { place_one(base, s, *h) } {
            for (placed, _) in sites[..n].iter().rev() {
                let at = base + placed.rva;
                // SAFETY: the five bytes `place_one` wrote.
                let now: [u8; 5] = unsafe { std::ptr::read_unaligned(at as *const [u8; 5]) };
                // SAFETY: as this function's contract.
                if let Err(undo) = unsafe { hle_loader::patch(at, &now, &placed.old) } {
                    tracing::error!(
                        "render order: {} at title+{:#x} not put back ({undo}); it passes straight through",
                        placed.name,
                        placed.rva
                    );
                }
            }
            return Err(format!("{} at title+{:#x}: {e}", s.name, s.rva));
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// The schedule
// ---------------------------------------------------------------------------

static PENDING_LEN: AtomicUsize = AtomicUsize::new(0);
static PENDING_EVENTS: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];

/// Measured phase times (µs): `0..499` by (phase id, function), `500..505`
/// the parts.
const EMA_LIGHT_A: usize = 500;
const EMA_LIGHT_A2: usize = 501;
const EMA_LIGHT_B: usize = 502;
const EMA_LIGHT_C: usize = 503;
const EMA_P11_A: usize = 504;
const EMA_P11_B: usize = 505;
const HEAVY_US: u32 = 1_200;
const EMA_CLAMP_US: u32 = 50_000;
static EMA_US: [AtomicU32; 512] = [const { AtomicU32::new(0) }; 512];

static WAVE_POPS: AtomicU32 = AtomicU32::new(0);
static ACTIVE_HOISTED: AtomicU32 = AtomicU32::new(0);
static INITIAL_HOISTS: AtomicU32 = AtomicU32::new(0);
static WAVE_WORKERS: AtomicU32 = AtomicU32::new(8);
static THREADS: AtomicU32 = AtomicU32::new(BUILT as u32);
/// The pick hook is in: hoisted phases hold a credit until they end.
static CREDIT_HOOKS: AtomicBool = AtomicBool::new(false);

// Counters for the log.
static WAVES_REORDERED: AtomicU64 = AtomicU64::new(0);
static WAVE_HOISTS: AtomicU64 = AtomicU64::new(0);
static PICK_HOISTS: AtomicU64 = AtomicU64::new(0);
static PICK_UNREADY: AtomicU64 = AtomicU64::new(0);

/// Two threads always drain in the title's order.
fn hoist_room(workers: u32, active: u32) -> usize {
    workers.saturating_sub(2).saturating_sub(active) as usize
}

fn wave_workers(pending: usize, threads: u32) -> u32 {
    pending.min(threads as usize).min(8) as u32
}

fn begin_wave(previous_pops: u32, workers: u32, credits: bool) -> (usize, usize) {
    WAVE_WORKERS.store(workers, Ordering::Relaxed);
    if !credits {
        INITIAL_HOISTS.store(0, Ordering::Relaxed);
        ACTIVE_HOISTED.store(0, Ordering::Release);
        return (0, 0);
    }
    let carried = INITIAL_HOISTS
        .load(Ordering::Relaxed)
        .saturating_sub(previous_pops);
    INITIAL_HOISTS.store(carried, Ordering::Relaxed);
    (
        hoist_room(workers, ACTIVE_HOISTED.load(Ordering::Acquire)),
        carried as usize,
    )
}

fn initial_limit(mode: Mode, cap: usize, room: usize) -> usize {
    match mode {
        Mode::Off => 0,
        Mode::TopN(n) => n.min(room),
        Mode::Dynamic => cap.min(room),
    }
}

fn release_credit() {
    let mut now = ACTIVE_HOISTED.load(Ordering::Acquire);
    while now > 0 {
        match ACTIVE_HOISTED.compare_exchange_weak(
            now,
            now - 1,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => break,
            Err(next) => now = next,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PopCredit {
    InheritInitial,
    Fifo,
    MayHoist,
}

fn pop_credit(pop_idx: u32, initial: u32, workers: u32, active: u32, count: usize) -> PopCredit {
    if pop_idx < initial {
        PopCredit::InheritInitial
    } else if count <= 1 || count > 120 || pop_idx < workers || hoist_room(workers, active) == 0 {
        PopCredit::Fifo
    } else {
        PopCredit::MayHoist
    }
}

/// Orders a wave of `(task, weight µs, index)` into `out`: the hoisted ones
/// first, the rest in their order. Returns how many were hoisted. A phase
/// that is not ready comes with weight 0 and is never hoisted; equal weights
/// keep their order.
fn schedule_wave(tasks: &[(usize, u32, u8)], mode: Mode, limit: usize, out: &mut [usize]) -> usize {
    let count = tasks.len();
    debug_assert!(count <= 128 && out.len() >= count);
    let mut chosen = [false; 128];
    let mut n = 0usize;
    match mode {
        Mode::Off => {}
        Mode::Dynamic => {
            // No allocation: this runs under the title's queue lock.
            let mut heavy = [(0usize, 0u32, 0u8); 128];
            let mut m = 0;
            for &task in tasks.iter().filter(|t| t.1 >= HEAVY_US) {
                heavy[m] = task;
                m += 1;
            }
            heavy[..m].sort_unstable_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
            for h in heavy[..m].iter().take(limit) {
                chosen[h.2 as usize] = true;
                out[n] = h.0;
                n += 1;
            }
        }
        Mode::TopN(_) => {
            for _ in 0..limit.min(count) {
                let best = (0..count)
                    .filter(|&j| !chosen[j] && tasks[j].1 > 0)
                    .max_by(|&a, &b| tasks[a].1.cmp(&tasks[b].1).then_with(|| b.cmp(&a)));
                let Some(j) = best else { break };
                chosen[j] = true;
                out[n] = tasks[j].0;
                n += 1;
            }
        }
    }
    let hoisted = n;
    for j in 0..count {
        if !chosen[j] {
            out[n] = tasks[j].0;
            n += 1;
        }
    }
    hoisted
}

thread_local! {
    static TLS_HOISTED: Cell<bool> = const { Cell::new(false) };
}

fn ema_blend(old: u32, dt_us: u32) -> u32 {
    let c = dt_us.min(EMA_CLAMP_US);
    if old == 0 {
        c
    } else {
        ((old as u64 * 7 + c as u64) >> 3) as u32
    }
}

fn ema_slot(phase: usize, base: usize, fn_ptr: usize, pid: u32) -> usize {
    if phase == PART_A2.addr() {
        EMA_LIGHT_A2
    } else if phase == PART_B.addr() {
        EMA_LIGHT_B
    } else if phase == PART_C.addr() {
        EMA_LIGHT_C
    } else if phase == P11_B.addr() {
        EMA_P11_B
    } else if is_source(&LIGHT_SRC, phase) {
        EMA_LIGHT_A
    } else if is_source(&P11_SRC, phase) {
        EMA_P11_A
    } else {
        let fn_rva = fn_ptr.wrapping_sub(base);
        if dynamic_pop() {
            (((pid as usize).wrapping_mul(0x9E37_79B9) ^ (fn_rva >> 4).wrapping_mul(0x85EB_CA6B))
                >> 4)
                % 499
        } else {
            (pid as usize) & 0x7F
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Seed {
    LightA,
    LightA2,
    LightB,
    LightC,
    P11A,
    P11B,
    Normal,
}

/// A phase's weight (µs): its measured time, else a starting weight.
fn weight(
    ema: u32,
    kind: Seed,
    three: bool,
    four: bool,
    p11: bool,
    pid: u32,
    fn_rva: usize,
) -> u32 {
    if ema > 0 {
        return ema;
    }
    match kind {
        Seed::LightA if four => 5_000,
        Seed::LightA if three => 11_000,
        Seed::LightA2 => 6_000,
        Seed::LightB => {
            if three {
                7_500
            } else {
                22_500
            }
        }
        Seed::LightC => 5_500,
        Seed::P11A if p11 => 4_800,
        Seed::P11B => 5_200,
        Seed::LightA | Seed::P11A | Seed::Normal => {
            u32::from(hle_game::render_order::seed(t(), fn_rva, pid)) * 100
        }
    }
}

fn seed_kind(phase: usize) -> Seed {
    if phase == PART_A2.addr() {
        Seed::LightA2
    } else if phase == PART_B.addr() {
        Seed::LightB
    } else if phase == PART_C.addr() {
        Seed::LightC
    } else if phase == P11_B.addr() {
        Seed::P11B
    } else if is_source(&LIGHT_SRC, phase) {
        Seed::LightA
    } else if is_source(&P11_SRC, phase) {
        Seed::P11A
    } else {
        Seed::Normal
    }
}

/// The title's `SetEvent` wrapper.
fn set_event(ev: usize) -> usize {
    // SAFETY: the table's offset of the wrapper, in this image.
    let f: extern "system" fn(usize) -> usize =
        unsafe { std::mem::transmute(base() + t().set_event) };
    f(ev)
}

fn flush_wakes() {
    let n = PENDING_LEN.swap(0, Ordering::AcqRel);
    for slot in &PENDING_EVENTS[..n.min(16)] {
        let ev = slot.swap(0, Ordering::Relaxed);
        if ev != 0 {
            set_event(ev);
        }
    }
}

/// In place of the wake of a recording thread in `frame_run_render_phases`:
/// kept until the whole wave is queued.
extern "system" fn defer_wake(event: usize) -> usize {
    let idx = PENDING_LEN.load(Ordering::Relaxed);
    if idx < 16 {
        PENDING_EVENTS[idx].store(event, Ordering::Relaxed);
        PENDING_LEN.store(idx + 1, Ordering::Release);
        1
    } else {
        set_event(event)
    }
}

fn queue_lock(mutex: usize) -> usize {
    // SAFETY: the table's offset of the queue's lock, in this image.
    let f: extern "system" fn(usize) -> usize =
        unsafe { std::mem::transmute(base() + t().queue_lock) };
    f(mutex)
}

/// The ring: its slots and its write, read and count words.
fn ring() -> (*mut usize, usize, usize, usize) {
    let (b, t) = (base(), t());
    // SAFETY: the table's offsets of the ring's words, in this image.
    unsafe {
        (
            (b + t.ring) as *mut usize,
            ((b + t.ring_write) as *const u32).read_volatile() as usize,
            ((b + t.ring_read) as *const u32).read_volatile() as usize,
            ((b + t.ring_count) as *const u32).read_volatile() as usize,
        )
    }
}

/// Whether the phase's dependency, if any, is free (its semaphore below 0).
///
/// # Safety
/// `dep_sem` is 0 or a live semaphore.
unsafe fn sem_free(dep_sem: usize) -> bool {
    // SAFETY: by contract.
    dep_sem == 0 || unsafe { (*(dep_sem as *const AtomicI32)).load(Ordering::Acquire) } < 0
}

/// In place of the queue's lock at the start of the wave's flush: with the
/// lock taken and no thread woken yet, the queued wave is reordered, then the
/// threads are woken.
extern "system" fn lock_and_wake(mutex: usize) -> usize {
    let res = queue_lock(mutex);
    let pending = PENDING_LEN.load(Ordering::Acquire);
    if pending == 0 {
        return res;
    }
    let previous_pops = WAVE_POPS.swap(0, Ordering::AcqRel);
    let credits = CREDIT_HOOKS.load(Ordering::Relaxed);
    let workers = wave_workers(pending, THREADS.load(Ordering::Relaxed));
    let (room, carried) = begin_wave(previous_pops, workers, credits);
    let mode = mode();
    if mode != Mode::Off && room > 0 {
        let base = base();
        let (ring, write_idx, read_idx, count) = ring();
        // SAFETY: we hold the queue's lock and no recording thread is awake;
        // every non-null slot is a live task whose first word is its phase.
        unsafe {
            if count > 1 && count <= 120 && (read_idx + count) % 128 == write_idx % 128 {
                let bounded = (0..count)
                    .take_while(|&j| ring.add((read_idx + 1 + j) & 127).read() != 0)
                    .count();
                let pinned = carried.min(bounded);
                let read_idx = read_idx + pinned;
                let count = bounded - pinned;
                let (allow_dep, cap) = hoist_dep();
                let limit = initial_limit(mode, cap, room);
                let (three, four, p11) = (
                    SPLIT_3_FRAME.load(Ordering::Acquire),
                    SPLIT_4_FRAME.load(Ordering::Acquire),
                    P11_SPLIT_FRAME.load(Ordering::Acquire),
                );
                let use_ema = mode == Mode::Dynamic;
                let mut tasks = [(0usize, 0u32, 0u8); 128];
                for (j, slot) in tasks.iter_mut().enumerate().take(count) {
                    let ptr = ring.add((read_idx + 1 + j) % 128).read();
                    let phase = if ptr != 0 {
                        (ptr as *const usize).read()
                    } else {
                        0
                    };
                    let mut w = 0;
                    if phase != 0 {
                        let dep_sem = (phase as *const usize).read();
                        let ready = if dep_sem == 0 {
                            true
                        } else {
                            allow_dep && sem_free(dep_sem)
                        };
                        if ready
                            && !(phase == P11_B.addr() && !P11_READY_FAST.load(Ordering::Acquire))
                        {
                            let fn_ptr = ((phase + 0x08) as *const usize).read();
                            let pid = ((phase + 0x1C) as *const u32).read();
                            let ema = if use_ema {
                                EMA_US[ema_slot(phase, base, fn_ptr, pid)].load(Ordering::Relaxed)
                            } else {
                                0
                            };
                            w = weight(
                                ema,
                                seed_kind(phase),
                                three,
                                four,
                                p11,
                                pid,
                                fn_ptr.wrapping_sub(base),
                            );
                        }
                    }
                    *slot = (ptr, w, j as u8);
                }
                let mut out = [0usize; 128];
                let hoisted = schedule_wave(&tasks[..count], mode, limit, &mut out[..count]);
                if credits && hoisted > 0 {
                    INITIAL_HOISTS.fetch_add(hoisted as u32, Ordering::Relaxed);
                    ACTIVE_HOISTED.fetch_add(hoisted as u32, Ordering::AcqRel);
                }
                if hoisted > 0 {
                    WAVES_REORDERED.fetch_add(1, Ordering::Relaxed);
                    WAVE_HOISTS.fetch_add(hoisted as u64, Ordering::Relaxed);
                }
                for (j, &task) in out.iter().enumerate().take(count) {
                    ring.add((read_idx + 1 + j) % 128).write(task);
                }
            }
        }
    }
    flush_wakes();
    res
}

/// Whether a queued phase is ready, may be hoisted, and its weight.
///
/// # Safety
/// `phase` is 0 or a live phase record.
unsafe fn eval_phase(
    phase: usize,
    base: usize,
    use_ema: bool,
    allow_dep: bool,
) -> (bool, bool, u32) {
    if phase == 0 {
        return (true, true, 0);
    }
    // SAFETY: by contract.
    unsafe {
        let dep_sem = (phase as *const usize).read();
        let ready =
            sem_free(dep_sem) && (phase != P11_B.addr() || P11_READY_FAST.load(Ordering::Acquire));
        let hoistable = ready && (dep_sem == 0 || allow_dep);
        if !ready {
            return (false, false, 0);
        }
        let fn_ptr = ((phase + 0x08) as *const usize).read();
        let pid = ((phase + 0x1C) as *const u32).read();
        let ema = if use_ema {
            EMA_US[ema_slot(phase, base, fn_ptr, pid)].load(Ordering::Relaxed)
        } else {
            0
        };
        let w = weight(
            ema,
            seed_kind(phase),
            SPLIT_3_FRAME.load(Ordering::Acquire),
            SPLIT_4_FRAME.load(Ordering::Acquire),
            P11_SPLIT_FRAME.load(Ordering::Acquire),
            pid,
            fn_ptr.wrapping_sub(base),
        );
        (ready, hoistable, w)
    }
}

/// In place of the queue's lock in a recording thread's loop: if the head is
/// not ready, or a ready phase behind it is at least 3 ms and longer, that one
/// is rotated to the head (the rest keep their order). Two threads always
/// take the title's order, and no wave's end (a null slot) is crossed.
extern "system" fn lock_and_pick(mutex: usize) -> usize {
    let res = queue_lock(mutex);
    if mode() == Mode::Off || !CREDIT_HOOKS.load(Ordering::Relaxed) {
        return res;
    }
    let base = base();
    let (ring, _, read_idx, count) = ring();
    if count == 0 {
        return res;
    }
    // SAFETY: we hold the queue's lock right before the thread takes the
    // head; every non-null slot is a live task.
    unsafe {
        let slot0 = (read_idx + 1) & 127;
        let head_ptr = ring.add(slot0).read();
        if head_ptr == 0 {
            return res;
        }
        let pop_idx = WAVE_POPS.fetch_add(1, Ordering::Relaxed);
        match pop_credit(
            pop_idx,
            INITIAL_HOISTS.load(Ordering::Relaxed),
            WAVE_WORKERS.load(Ordering::Relaxed),
            ACTIVE_HOISTED.load(Ordering::Acquire),
            count,
        ) {
            PopCredit::InheritInitial => {
                TLS_HOISTED.with(|c| c.set(true));
                return res;
            }
            PopCredit::Fifo => return res,
            PopCredit::MayHoist if !dynamic_pop() => return res,
            PopCredit::MayHoist => {}
        }
        const HEAVY_PICK_US: u32 = 3_000;
        let use_ema = mode() == Mode::Dynamic;
        let (allow_dep, _) = hoist_dep();
        let head_phase = (head_ptr as *const usize).read();
        let (head_ready, _, head_w) = eval_phase(head_phase, base, use_ema, allow_dep);
        let (mut best_j, mut best_w) = (0usize, 0u32);
        for j in 1..count {
            let ptr = ring.add((read_idx + 1 + j) & 127).read();
            if ptr == 0 {
                break;
            }
            let (_, hoistable, w) =
                eval_phase((ptr as *const usize).read(), base, use_ema, allow_dep);
            if hoistable && w > best_w {
                best_w = w;
                best_j = j;
            }
        }
        if best_j > 0 && (!head_ready || (best_w >= HEAVY_PICK_US && best_w > head_w)) {
            let best_ptr = ring.add((read_idx + 1 + best_j) & 127).read();
            for k in (1..=best_j).rev() {
                let src = (read_idx + k) & 127;
                let dst = (read_idx + 1 + k) & 127;
                ring.add(dst).write(ring.add(src).read());
            }
            ring.add(slot0).write(best_ptr);
            ACTIVE_HOISTED.fetch_add(1, Ordering::AcqRel);
            TLS_HOISTED.with(|c| c.set(true));
            if head_ready {
                PICK_HOISTS.fetch_add(1, Ordering::Relaxed)
            } else {
                PICK_UNREADY.fetch_add(1, Ordering::Relaxed)
            };
        }
    }
    res
}

// ---------------------------------------------------------------------------
// The parts: lighting (phase 1) in 2-4, phase 11 in 2
// ---------------------------------------------------------------------------
// Lighting's body is cut where no render target is bound and no branch
// crosses:
//   A1  start .. depth copy and its UnlockRT, then the epilog (4 ways);
//   A2  0x5120 .. marker 0x48, signals past 0x46 / 0x47, then the epilog;
//   B   marker 0x49 .. 0x4b; waits for past 0x46 before 0x49b; signals done;
//   C   LockRT(1) + markers 0x4e .. 0x53 + the epilog.
// Ours are queued right after the title's lighting phase so the lists the
// title gives them lie next to each other in the order they are sent.

/// The title's phase record.
#[repr(C, align(64))]
struct Phase {
    dep_sem: usize,  // +0x00
    fn_ptr: usize,   // +0x08
    this_ptr: usize, // +0x10
    arg_u32: u32,    // +0x18
    phase_id: u32,   // +0x1C
    _pad: [u64; 4],
}

#[repr(transparent)]
struct StaticPhase(UnsafeCell<Phase>);

// SAFETY: written only on the render thread in `before_run`, before the
// wave's threads are woken and after the previous set of parts has finished
// (`claim`); read only by the threads that run them.
unsafe impl Sync for StaticPhase {}

impl StaticPhase {
    const fn new(phase_id: u32) -> Self {
        Self(UnsafeCell::new(Phase {
            dep_sem: 0,
            fn_ptr: 0,
            this_ptr: 0,
            arg_u32: 0,
            phase_id,
            _pad: [0; 4],
        }))
    }

    fn addr(&self) -> usize {
        self.0.get() as usize
    }

    /// # Safety
    /// As the `Sync` above: render thread, set claimed.
    unsafe fn write(&self, fn_ptr: usize, this_ptr: usize, arg_u32: u32, phase_id: u32) {
        // SAFETY: by contract.
        let p = unsafe { &mut *self.0.get() };
        *p = Phase {
            dep_sem: 0,
            fn_ptr,
            this_ptr,
            arg_u32,
            phase_id,
            _pad: [0; 4],
        };
    }
}

static PART_A2: StaticPhase = StaticPhase::new(1);
static PART_B: StaticPhase = StaticPhase::new(1);
static PART_C: StaticPhase = StaticPhase::new(1);
static P11_B: StaticPhase = StaticPhase::new(0x0B);

/// The title's phase record split this round (lighting Part A, phase 11
/// Part A); taken by the thread that starts it, so another instance of the
/// same function runs whole.
static LIGHT_SRC: AtomicUsize = AtomicUsize::new(0);
static P11_SRC: AtomicUsize = AtomicUsize::new(0);
/// The lighting set in flight: 2, 3 or 4 parts.
static LIGHT_TIER: AtomicU8 = AtomicU8::new(0);

/// The parts of the set not yet finished; a new round splits only once the
/// last set is over.
static LIGHT_IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
static P11_IN_FLIGHT: AtomicU32 = AtomicU32::new(0);
const LIGHT_PART_A: u32 = 1;
const LIGHT_PART_A2: u32 = 2;
const LIGHT_PART_B: u32 = 4;
const LIGHT_PART_C: u32 = 8;
const P11_PART_A: u32 = 1;
const P11_PART_B: u32 = 2;
static LIGHT_UNDRAINED: AtomicU64 = AtomicU64::new(0);
static P11_UNDRAINED: AtomicU64 = AtomicU64::new(0);
static LIGHT_SPLITS: AtomicU64 = AtomicU64::new(0);
static P11_SPLITS: AtomicU64 = AtomicU64::new(0);

fn claim(in_flight: &AtomicU32, mask: u32) -> bool {
    in_flight
        .compare_exchange(0, mask, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
}

fn release_part(in_flight: &AtomicU32, part: u32) {
    in_flight.fetch_and(!part, Ordering::Release);
}

fn is_source(src: &AtomicUsize, phase: usize) -> bool {
    phase != 0 && src.load(Ordering::Acquire) == phase
}

fn take_source(src: &AtomicUsize, phase: usize) -> bool {
    phase != 0
        && src
            .compare_exchange(phase, 0, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
}

fn note_undrained(group: &str, skips: &AtomicU64, in_flight: &AtomicU32) {
    let n = skips.fetch_add(1, Ordering::Relaxed) + 1;
    if n == 1 || (n >= 64 && n.is_power_of_two()) {
        tracing::warn!(
            "render order: {group} left whole this round, the last set's parts still run ({:#x}, {n} times)",
            in_flight.load(Ordering::Acquire)
        );
    }
}

static SPLIT_ON: AtomicBool = AtomicBool::new(false);
static SPLIT_3_ON: AtomicBool = AtomicBool::new(false);
static SPLIT_4_ON: AtomicBool = AtomicBool::new(false);
static SPLIT_3_FRAME: AtomicBool = AtomicBool::new(false);
static SPLIT_4_FRAME: AtomicBool = AtomicBool::new(false);
static P11_SPLIT_ON: AtomicBool = AtomicBool::new(false);
static P11_SPLIT_FRAME: AtomicBool = AtomicBool::new(false);
static P11_EPOCH: AtomicU64 = AtomicU64::new(0);
static P11_READY_FAST: AtomicBool = AtomicBool::new(true);
static P11_SYNC: (Mutex<(u64, bool)>, Condvar) = (Mutex::new((0, true)), Condvar::new());
static SPLIT_EPOCH: AtomicU64 = AtomicU64::new(0);
static PAST_46_FAST: AtomicBool = AtomicBool::new(true);
static PAST_47_FAST: AtomicBool = AtomicBool::new(true);
static PART_A_DONE_FAST: AtomicBool = AtomicBool::new(true);
static PART_B_DONE_FAST: AtomicBool = AtomicBool::new(true);
/// (epoch, past 0x46, past 0x47, Part A done, Part B done)
static LIGHT_SYNC: (Mutex<(u64, bool, bool, bool, bool)>, Condvar) =
    (Mutex::new((0, true, true, true, true)), Condvar::new());

static ORIG_FREE_PHASE: AtomicUsize = AtomicUsize::new(0);
static TITLE_TLS_INDEX: AtomicUsize = AtomicUsize::new(0);
// Read by the stubs below.
#[unsafe(no_mangle)]
static HLE_ORDER_MARKER: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
static HLE_ORDER_5120_CALLEE: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
static HLE_ORDER_63B4_CALLEE: AtomicUsize = AtomicUsize::new(0);
// Where each stub goes back to after making the call it stands in for.
#[unsafe(no_mangle)]
static HLE_ORDER_3F_RESUME: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
static HLE_ORDER_5120_RESUME: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
static HLE_ORDER_49_RESUME: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
static HLE_ORDER_63B4_RESUME: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
static HLE_ORDER_P11_58_RESUME: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
static HLE_ORDER_P11_6D_RESUME: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// 0 none, 1 Part A / A1, 2 Part B, 3 Part C, 4 Part A2.
    static TLS_LIGHT_ROLE: Cell<u8> = const { Cell::new(0) };
    static TLS_LIGHT_EPOCH: Cell<u64> = const { Cell::new(0) };
    /// The tier of the set this thread's part belongs to.
    static TLS_LIGHT_TIER: Cell<u8> = const { Cell::new(0) };
    /// 0 none, 1 phase 11 Part A, 2 Part B.
    static TLS_P11_ROLE: Cell<u8> = const { Cell::new(0) };
}

fn now_us() -> u64 {
    static T0: OnceLock<std::time::Instant> = OnceLock::new();
    T0.get_or_init(std::time::Instant::now)
        .elapsed()
        .as_micros() as u64
}

/// The title's TLS block of this thread.
///
/// # Safety
/// The title's TLS index is set and this thread has its block.
unsafe fn tls_base() -> usize {
    let idx = TITLE_TLS_INDEX.load(Ordering::Relaxed);
    let table: *const usize;
    // SAFETY: by contract.
    unsafe {
        std::arch::asm!("mov {}, gs:[0x58]", out(reg) table, options(nostack, readonly, preserves_flags));
        *table.add(idx)
    }
}

fn light_sync_reset() {
    let mut g = LIGHT_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    g.0 = g.0.wrapping_add(1);
    (g.1, g.2, g.3, g.4) = (false, false, false, false);
    SPLIT_EPOCH.store(g.0, Ordering::Release);
    for f in [
        &PAST_46_FAST,
        &PAST_47_FAST,
        &PART_A_DONE_FAST,
        &PART_B_DONE_FAST,
    ] {
        f.store(false, Ordering::Release);
    }
    LIGHT_SYNC.1.notify_all();
}

fn signal_past_46() {
    if PAST_46_FAST.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = LIGHT_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    g.1 = true;
    LIGHT_SYNC.1.notify_all();
}

fn signal_past_47() {
    PAST_46_FAST.store(true, Ordering::Release);
    if PAST_47_FAST.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = LIGHT_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    (g.1, g.2) = (true, true);
    LIGHT_SYNC.1.notify_all();
}

fn signal_part_a_done() {
    PAST_46_FAST.store(true, Ordering::Release);
    PAST_47_FAST.store(true, Ordering::Release);
    if PART_A_DONE_FAST.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = LIGHT_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    (g.1, g.2, g.3) = (true, true, true);
    LIGHT_SYNC.1.notify_all();
}

fn signal_part_b_done() {
    if PART_B_DONE_FAST.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = LIGHT_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    g.4 = true;
    LIGHT_SYNC.1.notify_all();
}

/// Waits on the lighting state while `pending` holds for this thread's
/// epoch; returns the µs waited.
fn light_wait(pending: impl Fn(&(u64, bool, bool, bool, bool)) -> bool) -> u64 {
    let t0 = now_us();
    let my = TLS_LIGHT_EPOCH.with(Cell::get);
    let mut g = LIGHT_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    while g.0 == my && pending(&g) {
        g = LIGHT_SYNC.1.wait(g).unwrap_or_else(|e| e.into_inner());
    }
    now_us().saturating_sub(t0)
}

fn wait_past_46() {
    if !PAST_46_FAST.load(Ordering::Acquire) {
        let w = light_wait(|g| !g.1);
        STATS.b_wait.fetch_add(w, Ordering::Relaxed);
    }
}

fn wait_part_c() {
    let mode = three_way_sync();
    let ready = || match mode {
        ThreeWaySync::None => true,
        ThreeWaySync::Past46 => PAST_46_FAST.load(Ordering::Acquire),
        ThreeWaySync::Past47 => PAST_47_FAST.load(Ordering::Acquire),
        ThreeWaySync::Full => {
            PART_A_DONE_FAST.load(Ordering::Acquire) && PART_B_DONE_FAST.load(Ordering::Acquire)
        }
    };
    if !ready() {
        let w = light_wait(|g| match mode {
            ThreeWaySync::None => false,
            ThreeWaySync::Past46 => !g.1,
            ThreeWaySync::Past47 => !g.2,
            ThreeWaySync::Full => !(g.3 && g.4),
        });
        STATS.c_wait.fetch_add(w, Ordering::Relaxed);
    }
}

fn wait_at_4e(role: u8) {
    if role == 2 && !PART_A_DONE_FAST.load(Ordering::Acquire) {
        let w = light_wait(|g| !g.3);
        STATS.b_wait.fetch_add(w, Ordering::Relaxed);
    }
}

fn body(rva: usize) -> extern "system" fn(usize, u32) -> u64 {
    // SAFETY: a checked body entry of the table, in this image.
    unsafe { std::mem::transmute(base() + rva) }
}

static PART_CALLS: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

// One entry for each part of ours; the counters keep the linker from
// folding them into one.
#[inline(never)]
extern "system" fn lighting_a2_entry(this_ptr: usize, arg: u32) -> u64 {
    PART_CALLS[0].fetch_add(1, Ordering::Relaxed);
    body(t().lighting_body)(this_ptr, arg)
}

#[inline(never)]
extern "system" fn lighting_b_entry(this_ptr: usize, arg: u32) -> u64 {
    PART_CALLS[1].fetch_add(1, Ordering::Relaxed);
    body(t().lighting_body)(this_ptr, arg)
}

#[inline(never)]
extern "system" fn lighting_c_entry(this_ptr: usize, arg: u32) -> u64 {
    PART_CALLS[2].fetch_add(1, Ordering::Relaxed);
    body(t().lighting_body)(this_ptr, arg)
}

#[inline(never)]
extern "system" fn p11_b_entry(this_ptr: usize, arg: u32) -> u64 {
    PART_CALLS[3].fetch_add(1, Ordering::Relaxed);
    body(t().p11_body)(this_ptr, arg)
}

/// In place of the function that gives a finished phase back to the title's
/// free list: ours never go there, but the TLS word it clears is cleared.
extern "system" fn safe_free_phase(mgr: usize, phase: usize) -> u64 {
    if phase == PART_A2.addr()
        || phase == PART_B.addr()
        || phase == PART_C.addr()
        || phase == P11_B.addr()
    {
        // SAFETY: the store checked at install (`free_phase_checks`), on a
        // recording thread that has the title's TLS block.
        unsafe { *((tls_base() + 0x10E8) as *mut usize) = 0 };
        return 0;
    }
    // SAFETY: the detour's stored original.
    let orig: extern "system" fn(usize, usize) -> u64 =
        unsafe { std::mem::transmute(ORIG_FREE_PHASE.load(Ordering::Acquire)) };
    orig(mgr, phase)
}

/// The phase list's ring words: slots, write, read, count, and the flags
/// word of the parallel phases.
///
/// # Safety
/// `list` is the list `frame_run_render_phases` was given.
unsafe fn list_ring(list: usize) -> (*mut usize, *mut u32, usize, *mut u32, usize, usize) {
    // SAFETY: by contract.
    unsafe {
        let write = (list + 0x450) as *mut u32;
        let count = (list + 0x458) as *mut u32;
        (
            (list + 0x50) as *mut usize,
            write,
            *((list + 0x454) as *const u32) as usize,
            count,
            write.read() as usize,
            *((list + 0x530) as *const usize),
        )
    }
}

/// Queues lighting's parts of ours right after the title's lighting phase.
/// Returns (split, 3 ways, 4 ways).
///
/// # Safety
/// Render thread, at the start of `frame_run_render_phases(list)`.
unsafe fn inject_lighting(list: usize) -> (bool, bool, bool) {
    let tier = light_parts();
    if list == 0 || tier == 0 || !SPLIT_ON.load(Ordering::Acquire) {
        return (false, false, false);
    }
    let three = tier >= 3 && SPLIT_3_ON.load(Ordering::Acquire);
    let four = three && tier >= 4 && SPLIT_4_ON.load(Ordering::Acquire);
    let add = if four {
        3
    } else if three {
        2
    } else {
        1
    };
    // SAFETY: by contract.
    unsafe {
        let (entries, write_ptr, read_idx, count_ptr, write_idx, flags) = list_ring(list);
        let count = count_ptr.read() as usize;
        if count < 4 || count + add > 121 || (read_idx + count) % 128 != write_idx % 128 {
            return (false, false, false);
        }
        if flags == 0 || *((flags + 4) as *const u32) == 0x8000_0000 {
            return (false, false, false);
        }
        let target = base() + t().lighting_phase;
        let ours = [PART_A2.addr(), PART_B.addr(), PART_C.addr()];
        let found = (0..count).find(|&j| {
            let phase = entries.add((read_idx + 1 + j) % 128).read();
            phase != 0
                && !ours.contains(&phase)
                && (phase as *const usize).read() == 0
                && ((phase + 0x08) as *const usize).read() == target
                && ((phase + 0x1C) as *const u32).read() == 1
        });
        let Some(lj) = found else {
            return (false, false, false);
        };
        let mask = LIGHT_PART_A
            | LIGHT_PART_B
            | if three { LIGHT_PART_C } else { 0 }
            | if four { LIGHT_PART_A2 } else { 0 };
        if !claim(&LIGHT_IN_FLIGHT, mask) {
            note_undrained("lighting", &LIGHT_UNDRAINED, &LIGHT_IN_FLIGHT);
            return (false, false, false);
        }
        let src = entries.add((read_idx + 1 + lj) % 128).read();
        let this = ((src + 0x10) as *const usize).read();
        let arg = ((src + 0x18) as *const u32).read();
        LIGHT_TIER.store(
            if four {
                4
            } else if three {
                3
            } else {
                2
            },
            Ordering::Relaxed,
        );
        light_sync_reset();
        LIGHT_SRC.store(src, Ordering::Release);
        if four {
            PART_A2.write(lighting_a2_entry as *const () as usize, this, arg, 1);
        }
        PART_B.write(lighting_b_entry as *const () as usize, this, arg, 1);
        if three {
            PART_C.write(lighting_c_entry as *const () as usize, this, arg, 1);
        }
        for j in (lj + 1..count).rev() {
            entries
                .add((read_idx + 1 + j + add) % 128)
                .write(entries.add((read_idx + 1 + j) % 128).read());
        }
        let parts: &[usize] = if four {
            &ours
        } else if three {
            &ours[1..]
        } else {
            &ours[1..2]
        };
        for (k, &p) in parts.iter().enumerate() {
            entries.add((read_idx + 2 + lj + k) % 128).write(p);
        }
        write_ptr.write(((write_idx + add) % 128) as u32);
        count_ptr.write((count + add) as u32);
        LIGHT_SPLITS.fetch_add(1, Ordering::Relaxed);
        (true, three, four)
    }
}

fn p11_sync_reset(ready: bool) {
    let mut g = P11_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    g.0 = g.0.wrapping_add(1);
    g.1 = ready;
    P11_EPOCH.store(g.0, Ordering::Release);
    P11_READY_FAST.store(ready, Ordering::Release);
    P11_SYNC.1.notify_all();
}

fn p11_signal_ready() {
    if P11_READY_FAST.swap(true, Ordering::AcqRel) {
        return;
    }
    let mut g = P11_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    g.1 = true;
    P11_SYNC.1.notify_all();
}

fn p11_wait_ready() {
    if P11_READY_FAST.load(Ordering::Acquire) {
        return;
    }
    let my = P11_EPOCH.load(Ordering::Acquire);
    let mut g = P11_SYNC.0.lock().unwrap_or_else(|e| e.into_inner());
    while g.0 == my && !g.1 {
        g = P11_SYNC.1.wait(g).unwrap_or_else(|e| e.into_inner());
    }
}

/// Queues phase 11's Part B right after the title's phase 11. Part A keeps
/// the phase's dependency and signals as soon as it starts; Part B waits
/// for that unless the dependency was already free.
///
/// # Safety
/// Render thread, at the start of `frame_run_render_phases(list)`.
unsafe fn inject_p11(list: usize) -> bool {
    if list == 0 || !p11_split_on() || !P11_SPLIT_ON.load(Ordering::Acquire) {
        return false;
    }
    // SAFETY: by contract.
    unsafe {
        let (entries, write_ptr, read_idx, count_ptr, write_idx, flags) = list_ring(list);
        let count = count_ptr.read() as usize;
        if count < 4 || count + 1 > 121 || (read_idx + count) % 128 != write_idx % 128 {
            return false;
        }
        if flags == 0 || *((flags + 0x0B * 4) as *const u32) == 0x8000_0000 {
            return false;
        }
        let target = base() + t().p11_phase;
        let ours = P11_B.addr();
        let found = (0..count).find(|&j| {
            let phase = entries.add((read_idx + 1 + j) % 128).read();
            phase != 0
                && phase != ours
                && ((phase + 0x08) as *const usize).read() == target
                && ((phase + 0x1C) as *const u32).read() == 0x0B
        });
        let Some(pj) = found else { return false };
        if !claim(&P11_IN_FLIGHT, P11_PART_A | P11_PART_B) {
            note_undrained("phase 11", &P11_UNDRAINED, &P11_IN_FLIGHT);
            return false;
        }
        let src = entries.add((read_idx + 1 + pj) % 128).read();
        let ready = sem_free((src as *const usize).read());
        let this = ((src + 0x10) as *const usize).read();
        let arg = ((src + 0x18) as *const u32).read();
        p11_sync_reset(ready);
        P11_SRC.store(src, Ordering::Release);
        P11_B.write(p11_b_entry as *const () as usize, this, arg, 0x0B);
        for j in (pj + 1..count).rev() {
            entries
                .add((read_idx + 2 + j) % 128)
                .write(entries.add((read_idx + 1 + j) % 128).read());
        }
        entries.add((read_idx + 2 + pj) % 128).write(ours);
        write_ptr.write(((write_idx + 1) % 128) as u32);
        count_ptr.write((count + 1) as u32);
        P11_SPLITS.fetch_add(1, Ordering::Relaxed);
        true
    }
}

/// Binds a static constant buffer into the context under the title's
/// variable id, as the title does.
///
/// # Safety
/// `gctx` is this thread's live graphics context.
unsafe fn bind_static_cbv(base: usize, gctx: usize, id_rva: usize, cbv_rva: usize) {
    const SLOTS: usize = (0x70C0 - 0x5540) / 8;
    // SAFETY: by contract; offsets of the table's build.
    unsafe {
        let id = *((base + id_rva) as *const u16) as u32;
        let slot = (id >> 2) as usize;
        if id == 0 || slot >= SLOTS {
            return;
        }
        let cbv = (base + cbv_rva) as u64;
        let cell = (gctx + 0x5540 + slot * 8) as *mut u64;
        if cell.read() != cbv {
            cell.write(cbv);
            let dirty = (gctx + 0x20) as *mut u64;
            dirty.write(dirty.read() | (0x1000u64 << (id & 3)));
            let notify: extern "system" fn(usize, u32, u32) =
                std::mem::transmute(base + t().notify_cbv);
            notify(gctx, id, 0);
            *((gctx + 0x70C0 + slot * 2) as *mut u16) = 0;
        }
    }
}

/// The per-thread bindings a part needs where it starts in the middle of a
/// body (no draws): g-buffers and the two static constant buffers, and
/// with `rest` the depth view and the three constant buffers.
///
/// # Safety
/// A recording thread inside the body, its TLS block and context set.
unsafe fn bind_part(gctx: usize, rest: bool) {
    let (b, t) = (base(), t());
    // SAFETY: by contract; checked bodies of the table's build.
    unsafe {
        let call0 = |rva: usize| {
            let f: extern "system" fn() = std::mem::transmute(b + rva);
            f()
        };
        if gctx != 0 {
            let gbuffers: extern "system" fn(usize) = std::mem::transmute(b + t.bind_gbuffers);
            gbuffers(gctx);
            for (id, cbv) in t.static_cbvs {
                bind_static_cbv(b, gctx, id, cbv);
            }
        }
        if rest {
            call0(t.bind_depth_srv);
            call0(t.bind_cbv_1);
            call0(t.bind_cbv_2);
            call0(t.bind_gi_cbv);
        }
    }
}

/// At lighting 0x3f, for Parts A2, B and C: the bindings, then where the
/// part starts; 0 for the title's own path.
extern "C" fn on_light_3f() -> usize {
    let role = TLS_LIGHT_ROLE.with(Cell::get);
    if !matches!(role, 2..=4) {
        return 0;
    }
    // SAFETY: a part's recording thread after the body's prolog set its TLS
    // block and context; the writes are per-thread state of the build.
    unsafe {
        let tls = tls_base();
        let gctx = *((tls + 0x12A8) as *const usize);
        // The depth copy is Part A1's, sent before these parts.
        *((tls + 0x973) as *mut u8) = 1;
        *((tls + 0x974) as *mut u32) = 0;
        if role != 4 {
            // The reflections' per-thread state Part A2 sets and B and C read.
            *((tls + 0x9A0) as *mut u32) = 0;
            *((tls + 0x9A4) as *mut u8) = 1;
            *((tls + 0x9A5) as *mut u8) = 0;
        }
        bind_part(gctx, role != 4);
    }
    let t = t();
    base()
        + match role {
            4 => t.lighting_a2_start,
            3 => t.lighting_c_start,
            _ => t.lighting_b_start,
        }
}

/// At lighting 0x5120 (4 ways): Part A1 ends here, at the epilog.
extern "C" fn on_light_5120() -> usize {
    if TLS_LIGHT_TIER.with(Cell::get) == 4 && TLS_LIGHT_ROLE.with(Cell::get) == 1 {
        return base() + t().lighting_epilog;
    }
    0
}

/// At marker 0x49: Part A (2-3 ways) or A2 (4 ways) signals done and ends.
extern "C" fn on_light_49() -> usize {
    if !matches!(TLS_LIGHT_ROLE.with(Cell::get), 1 | 4) {
        return 0;
    }
    signal_part_a_done();
    base() + t().lighting_epilog
}

/// At phase 11's marker 0x58: Part B binds what the title has bound at 0x6d
/// and starts there.
extern "C" fn on_p11_58(this_ptr: usize) -> usize {
    if TLS_P11_ROLE.with(Cell::get) != 2 {
        return 0;
    }
    let (b, t) = (base(), t());
    // SAFETY: Part B's recording thread after the body's prolog; the
    // viewport is this thread's own slot of the phase object.
    unsafe {
        let tls = tls_base();
        let gctx = *((tls + 0x12A8) as *const usize);
        let worker = *((tls + 0x1294) as *const u8) as usize;
        let set_vp: extern "system" fn(usize) = std::mem::transmute(b + t.set_viewport);
        let bind_g0: extern "system" fn(u32) = std::mem::transmute(b + t.bind_g0);
        if gctx != 0 {
            let gbuffers: extern "system" fn(usize) = std::mem::transmute(b + t.bind_gbuffers);
            gbuffers(gctx);
            for (id, cbv) in t.static_cbvs {
                bind_static_cbv(b, gctx, id, cbv);
            }
        }
        set_vp(this_ptr + 0x7C0 + worker * 0x730);
        bind_g0(0);
        bind_part(0, true);
    }
    b + t.p11_b_start
}

/// At phase 11's marker 0x6d: Part A ends, at the epilog.
extern "C" fn on_p11_6d() -> usize {
    if TLS_P11_ROLE.with(Cell::get) == 1 {
        return base() + t().p11_epilog;
    }
    0
}

/// Before lighting's `LockRT(1)`: Part B (3-4 ways) signals done and ends;
/// Part C waits as `HLE_LIGHTING_3WAY_SYNC` says.
extern "C" fn on_light_63b4() -> usize {
    if TLS_LIGHT_TIER.with(Cell::get) < 3 {
        return 0;
    }
    match TLS_LIGHT_ROLE.with(Cell::get) {
        2 => {
            signal_part_b_done();
            base() + t().lighting_epilog
        }
        3 => {
            wait_part_c();
            0
        }
        _ => 0,
    }
}

fn marker(ctx: usize, id: u32) -> u64 {
    // SAFETY: the title's marker function, set at install.
    let f: extern "system" fn(usize, u32) -> u64 =
        unsafe { std::mem::transmute(HLE_ORDER_MARKER.load(Ordering::Relaxed)) };
    f(ctx, id)
}

/// Marker 0x47: Part A / A2 is past 0x46.
extern "system" fn light_at_47(ctx: usize, id: u32) -> u64 {
    if matches!(TLS_LIGHT_ROLE.with(Cell::get), 1 | 4) {
        signal_past_46();
    }
    marker(ctx, id)
}

/// Marker 0x48: Part A / A2 is past 0x47.
extern "system" fn light_at_48(ctx: usize, id: u32) -> u64 {
    if matches!(TLS_LIGHT_ROLE.with(Cell::get), 1 | 4) {
        signal_past_47();
    }
    marker(ctx, id)
}

/// 0x49b: Part B waits until Part A is past 0x46 (the history buffer both use).
extern "system" fn light_at_49b(a: usize, b: usize, c: usize, d: usize) -> u64 {
    if TLS_LIGHT_ROLE.with(Cell::get) == 2 {
        wait_past_46();
    }
    // SAFETY: the checked callee of the site, in this image.
    let f: extern "system" fn(usize, usize, usize, usize) -> u64 =
        unsafe { std::mem::transmute(base() + t().lighting_49b_callee) };
    f(a, b, c, d)
}

/// Marker 0x4e: with 2 parts, Part B waits for Part A's end.
extern "system" fn light_at_4e(ctx: usize, id: u32) -> u64 {
    let role = TLS_LIGHT_ROLE.with(Cell::get);
    if role == 2 || role == 3 {
        wait_at_4e(role);
    }
    marker(ctx, id)
}

unsafe extern "C" {
    fn hle_order_light_3f();
    fn hle_order_light_5120();
    fn hle_order_light_49();
    fn hle_order_light_63b4();
    fn hle_order_p11_58();
    fn hle_order_p11_6d();
}

// The six stubs are reached by a `jmp` written over a title call, so no
// return address is pushed (nor a shadow-stack entry). Each keeps the
// call's argument registers, asks its function where to go (a normal call),
// then jumps into the title for a part (the stack as it was at the site), or
// makes the original call at the site's stack pointer and jumps back after
// the site. Every call is matched by its ret. Four pushes keep rsp 16-byte
// aligned; `sub rsp, 0x60` is the 32-byte shadow space and xmm0..xmm3.
std::arch::global_asm!(
    "
    .globl hle_order_light_3f
hle_order_light_3f:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_3f}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {marker}]
    jmp qword ptr [rip + {resume_3f}]
1:
    mov rdi, rbx
    jmp rax

    .globl hle_order_light_5120
hle_order_light_5120:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_5120}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {callee_5120}]
    jmp qword ptr [rip + {resume_5120}]
1:
    jmp rax

    .globl hle_order_light_49
hle_order_light_49:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_49}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {marker}]
    jmp qword ptr [rip + {resume_49}]
1:
    jmp rax

    .globl hle_order_light_63b4
hle_order_light_63b4:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_63b4}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {callee_63b4}]
    jmp qword ptr [rip + {resume_63b4}]
1:
    jmp rax

    .globl hle_order_p11_58
hle_order_p11_58:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    mov rcx, rdi
    call {on_p11_58}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {marker}]
    jmp qword ptr [rip + {resume_p11_58}]
1:
    jmp rax

    .globl hle_order_p11_6d
hle_order_p11_6d:
    push rcx
    push rdx
    push r8
    push r9
    sub rsp, 0x60
    movups [rsp + 0x20], xmm0
    movups [rsp + 0x30], xmm1
    movups [rsp + 0x40], xmm2
    movups [rsp + 0x50], xmm3
    call {on_p11_6d}
    movups xmm0, [rsp + 0x20]
    movups xmm1, [rsp + 0x30]
    movups xmm2, [rsp + 0x40]
    movups xmm3, [rsp + 0x50]
    add rsp, 0x60
    pop r9
    pop r8
    pop rdx
    pop rcx
    test rax, rax
    jnz 1f
    call qword ptr [rip + {marker}]
    jmp qword ptr [rip + {resume_p11_6d}]
1:
    jmp rax
    ",
    on_3f = sym on_light_3f,
    on_5120 = sym on_light_5120,
    on_49 = sym on_light_49,
    on_63b4 = sym on_light_63b4,
    on_p11_58 = sym on_p11_58,
    on_p11_6d = sym on_p11_6d,
    marker = sym HLE_ORDER_MARKER,
    callee_5120 = sym HLE_ORDER_5120_CALLEE,
    callee_63b4 = sym HLE_ORDER_63B4_CALLEE,
    resume_3f = sym HLE_ORDER_3F_RESUME,
    resume_5120 = sym HLE_ORDER_5120_RESUME,
    resume_49 = sym HLE_ORDER_49_RESUME,
    resume_63b4 = sym HLE_ORDER_63B4_RESUME,
    resume_p11_58 = sym HLE_ORDER_P11_58_RESUME,
    resume_p11_6d = sym HLE_ORDER_P11_6D_RESUME,
);

// ---------------------------------------------------------------------------
// Priority
// ---------------------------------------------------------------------------

/// The priority to put back after raising to `target`, or none when there is
/// nothing to raise (unknown, or already at least `target`).
fn boost_from(old: i32, target: i32) -> Option<i32> {
    (old != THREAD_PRIORITY_ERROR_RETURN && old < target).then_some(old)
}

fn raise_priority() -> Option<i32> {
    let target = boost()?;
    // SAFETY: the calling thread's pseudo-handle.
    unsafe {
        let h = GetCurrentThread();
        let old = boost_from(GetThreadPriority(h), target)?;
        (SetThreadPriority(h, target) != 0).then_some(old)
    }
}

fn restore_priority(old: Option<i32>) {
    if let Some(old) = old {
        // SAFETY: the calling thread's pseudo-handle.
        unsafe { SetThreadPriority(GetCurrentThread(), old) };
    }
}

// ---------------------------------------------------------------------------
// Running a phase
// ---------------------------------------------------------------------------

/// What a thread is about to run. `light`: 1 Part A / A1, 2 B, 3 C, 4 lighting
/// whole, 5 Part A2. `p11`: 1 Part A, 2 Part B, 3 whole.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Kind {
    light: u8,
    p11: u8,
    rt: bool,
}

fn classify(phase: usize, fn_rva: usize, pid: u32) -> Kind {
    let t = t();
    let mut k = Kind::default();
    if phase == PART_A2.addr() {
        k.light = 5;
    } else if phase == PART_B.addr() {
        k.light = 2;
    } else if phase == PART_C.addr() {
        k.light = 3;
    } else if phase == P11_B.addr() {
        k.p11 = 2;
    } else if take_source(&LIGHT_SRC, phase) {
        k.light = 1;
    } else if take_source(&P11_SRC, phase) {
        k.p11 = 1;
    } else if fn_rva == t.lighting_phase {
        k.light = 4;
    } else if fn_rva == t.p11_phase {
        k.p11 = 3;
    } else if pid == 0x4E && fn_rva == t.rt_phase {
        k.rt = true;
    }
    k
}

fn part_bits(k: Kind) -> (u32, u32) {
    let light = match k.light {
        1 => LIGHT_PART_A,
        2 => LIGHT_PART_B,
        3 => LIGHT_PART_C,
        5 => LIGHT_PART_A2,
        _ => 0,
    };
    let p11 = match k.p11 {
        1 => P11_PART_A,
        2 => P11_PART_B,
        _ => 0,
    };
    (light, p11)
}

/// In place of the recording threads' call of `subrender_exec_task`: the
/// part's role for the stubs, the measured time, the boost, the part's end.
extern "system" fn exec_task(task: usize, gctx: usize, async_ctx: usize) -> u64 {
    let base = base();
    let mut k = Kind::default();
    let mut slot = None;
    if task != 0 {
        // SAFETY: a live task record; its first word is its phase.
        unsafe {
            let phase = (task as *const usize).read();
            if phase != 0 {
                let fn_ptr = ((phase + 0x08) as *const usize).read();
                let pid = ((phase + 0x1C) as *const u32).read();
                k = classify(phase, fn_ptr.wrapping_sub(base), pid);
                slot = Some(match (k.light, k.p11) {
                    (1, _) => EMA_LIGHT_A,
                    (_, 1) => EMA_P11_A,
                    _ => ema_slot(phase, base, fn_ptr, pid),
                });
            }
        }
    }
    let (light_part, p11_part) = part_bits(k);
    let tier = if light_part != 0 {
        LIGHT_TIER.load(Ordering::Acquire)
    } else {
        0
    };
    let old_priority = if k.rt || (k.light != 0 && k.light != 3) {
        raise_priority()
    } else {
        None
    };
    if k.light != 0 {
        let role = match k.light {
            1 => 1,
            2 => 2,
            3 => 3,
            5 => 4,
            _ => 0,
        };
        TLS_LIGHT_ROLE.with(|c| c.set(role));
        TLS_LIGHT_TIER.with(|c| c.set(tier));
        TLS_LIGHT_EPOCH.with(|c| c.set(SPLIT_EPOCH.load(Ordering::Acquire)));
    } else if k.p11 != 0 {
        match k.p11 {
            // The dependency was cleared right before this call.
            1 => p11_signal_ready(),
            2 => p11_wait_ready(),
            _ => {}
        }
        TLS_P11_ROLE.with(|c| c.set(if k.p11 <= 2 { k.p11 } else { 0 }));
    }
    let log = log_on();
    let epoch = ROUND.load(Ordering::Acquire);
    let t0 = now_us();

    // SAFETY: the table's `subrender_exec_task`, in this image.
    let exec: extern "system" fn(usize, usize, usize) -> u64 =
        unsafe { std::mem::transmute(base + t().exec_task) };
    let res = exec(task, gctx, async_ctx);

    let end = now_us();
    let dt = end.saturating_sub(t0);
    if mode() == Mode::Dynamic
        && let Some(slot) = slot
    {
        let cell = &EMA_US[slot & 0x1FF];
        cell.store(
            ema_blend(
                cell.load(Ordering::Relaxed),
                dt.min(u64::from(u32::MAX)) as u32,
            ),
            Ordering::Relaxed,
        );
    }
    if k.light != 0 {
        // Whatever path the part left by, its waiters are let go.
        if (k.light == 1 && tier != 4) || k.light == 5 {
            signal_part_a_done();
        } else if k.light == 2 {
            signal_part_b_done();
        }
        TLS_LIGHT_ROLE.with(|c| c.set(0));
        TLS_LIGHT_TIER.with(|c| c.set(0));
        if light_part != 0 {
            release_part(&LIGHT_IN_FLIGHT, light_part);
        }
    } else if k.p11 != 0 {
        if k.p11 == 1 {
            p11_signal_ready();
        }
        TLS_P11_ROLE.with(|c| c.set(0));
        if p11_part != 0 {
            release_part(&P11_IN_FLIGHT, p11_part);
        }
    }
    restore_priority(old_priority);
    if TLS_HOISTED.with(|c| c.replace(false)) {
        release_credit();
    }
    if log {
        record(epoch, end, dt, k);
    }
    res
}

// ---------------------------------------------------------------------------
// The log (`HLE_LOG_SUBRENDER`)
// ---------------------------------------------------------------------------

/// A round is one call of `frame_run_render_phases`; its tasks write their
/// thread's last end and busy time into the bank of its parity, which the
/// round two later reads, so late tasks still count.
struct Bank {
    round: AtomicU64,
    start: AtomicU64,
    last_end: [AtomicU64; 16],
    busy: [AtomicU64; 16],
}

impl Bank {
    const fn new() -> Self {
        Self {
            round: AtomicU64::new(u64::MAX),
            start: AtomicU64::new(0),
            last_end: [const { AtomicU64::new(0) }; 16],
            busy: [const { AtomicU64::new(0) }; 16],
        }
    }
}

static ROUND: AtomicU64 = AtomicU64::new(0);
static BANKS: [Bank; 2] = [Bank::new(), Bank::new()];
static NEXT_WORKER: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static WORKER: usize = NEXT_WORKER.fetch_add(1, Ordering::Relaxed).min(15);
}

/// Sums by part (µs and count): A/A1, A2, B, C, lighting whole, P11 A, P11 B,
/// P11 whole.
struct Stats {
    part_us: [AtomicU64; 8],
    part_n: [AtomicU64; 8],
    b_wait: AtomicU64,
    c_wait: AtomicU64,
}

static STATS: Stats = Stats {
    part_us: [const { AtomicU64::new(0) }; 8],
    part_n: [const { AtomicU64::new(0) }; 8],
    b_wait: AtomicU64::new(0),
    c_wait: AtomicU64::new(0),
};

fn record(round: u64, end: u64, dt: u64, k: Kind) {
    let bank = &BANKS[(round & 1) as usize];
    if bank.round.load(Ordering::Acquire) == round {
        let w = WORKER.with(|w| *w);
        bank.last_end[w].fetch_max(end, Ordering::Relaxed);
        bank.busy[w].fetch_add(dt, Ordering::Relaxed);
    }
    let part = match (k.light, k.p11) {
        (1, _) => Some(0),
        (5, _) => Some(1),
        (2, _) => Some(2),
        (3, _) => Some(3),
        (4, _) => Some(4),
        (_, 1) => Some(5),
        (_, 2) => Some(6),
        (_, 3) => Some(7),
        _ => None,
    };
    if let Some(p) = part {
        STATS.part_us[p].fetch_add(dt, Ordering::Relaxed);
        STATS.part_n[p].fetch_add(1, Ordering::Relaxed);
    }
}

/// The 5-second window, render thread only.
#[derive(Default)]
struct Window {
    since: u64,
    rounds: u64,
    span_sum: u64,
    span_max: u64,
    tail_sum: u64,
    tail_max: u64,
    tail_over_8ms: u64,
    busy_sum: u64,
    threads_sum: u64,
    call_sum: u64,
    call_max: u64,
}

static WINDOW: Mutex<Option<Window>> = Mutex::new(None);
static CALL_START: AtomicU64 = AtomicU64::new(0);

/// The round two before `round`, summed into the window.
fn close_round(w: &mut Window, bank: &Bank) {
    let start = bank.start.load(Ordering::Relaxed);
    let mut ends: Vec<u64> = bank
        .last_end
        .iter()
        .map(|e| e.load(Ordering::Relaxed))
        .filter(|&e| e > start)
        .collect();
    if ends.is_empty() {
        return;
    }
    ends.sort_unstable();
    let last = *ends.last().expect("not empty");
    let median = ends[(ends.len() - 1) / 2];
    let span = last - start;
    let tail = last - median;
    w.rounds += 1;
    w.span_sum += span;
    w.span_max = w.span_max.max(span);
    w.tail_sum += tail;
    w.tail_max = w.tail_max.max(tail);
    w.tail_over_8ms += u64::from(tail > 8_000);
    w.busy_sum += bank
        .busy
        .iter()
        .map(|b| b.load(Ordering::Relaxed))
        .sum::<u64>();
    w.threads_sum += ends.len() as u64;
}

fn emit(w: &Window, secs: f64) {
    let r = w.rounds.max(1) as f64;
    let ms = |us: u64| us as f64 / 1000.0;
    let part = |p: usize| {
        let n = STATS.part_n[p].swap(0, Ordering::Relaxed);
        let us = STATS.part_us[p].swap(0, Ordering::Relaxed);
        if n == 0 {
            0.0
        } else {
            us as f64 / n as f64 / 1000.0
        }
    };
    let (a, a2, b, c, whole) = (part(0), part(1), part(2), part(3), part(4));
    let (pa, pb, pw) = (part(5), part(6), part(7));
    let b_wait = ms(STATS.b_wait.swap(0, Ordering::Relaxed)) / r;
    let c_wait = ms(STATS.c_wait.swap(0, Ordering::Relaxed)) / r;
    tracing::info!(
        "render order: {} rounds in {secs:.1} s; round {:.2} ms (max {:.2}), tail {:.2} ms (max {:.2}, over 8 ms {}), threads {:.1} busy {:.2} ms each; call {:.2} ms (max {:.2}); \
         moved: waves {} phases {} picked {} unready {}; lighting split {} (whole {:.2}, A {:.2} A2 {:.2} B {:.2} C {:.2} ms, B waits {:.2} C waits {:.2} ms a round, left whole {}); \
         phase 11 split {} (whole {:.2}, A {:.2} B {:.2} ms, left whole {})",
        w.rounds,
        ms(w.span_sum) / r,
        ms(w.span_max),
        ms(w.tail_sum) / r,
        ms(w.tail_max),
        w.tail_over_8ms,
        w.threads_sum as f64 / r,
        ms(w.busy_sum) / (w.threads_sum.max(1) as f64),
        ms(w.call_sum) / r,
        ms(w.call_max),
        WAVES_REORDERED.swap(0, Ordering::Relaxed),
        WAVE_HOISTS.swap(0, Ordering::Relaxed),
        PICK_HOISTS.swap(0, Ordering::Relaxed),
        PICK_UNREADY.swap(0, Ordering::Relaxed),
        LIGHT_SPLITS.swap(0, Ordering::Relaxed),
        whole,
        a,
        a2,
        b,
        c,
        b_wait,
        c_wait,
        LIGHT_UNDRAINED.load(Ordering::Relaxed),
        P11_SPLITS.swap(0, Ordering::Relaxed),
        pw,
        pa,
        pb,
        P11_UNDRAINED.load(Ordering::Relaxed),
    );
}

fn log_round_start() {
    let now = now_us();
    let round = ROUND.load(Ordering::Relaxed) + 1;
    let bank = &BANKS[(round & 1) as usize];
    let mut guard = WINDOW.lock().unwrap_or_else(|e| e.into_inner());
    let w = guard.get_or_insert_with(|| Window {
        since: now,
        ..Window::default()
    });
    if round >= 2 && bank.round.load(Ordering::Acquire) == round - 2 {
        close_round(w, bank);
    }
    if now.saturating_sub(w.since) >= 5_000_000 {
        emit(w, (now - w.since) as f64 / 1e6);
        *w = Window {
            since: now,
            ..Window::default()
        };
    }
    drop(guard);
    bank.round.store(u64::MAX, Ordering::Release);
    bank.start.store(now, Ordering::Relaxed);
    for (e, b) in bank.last_end.iter().zip(&bank.busy) {
        e.store(0, Ordering::Relaxed);
        b.store(0, Ordering::Relaxed);
    }
    bank.round.store(round, Ordering::Release);
    ROUND.store(round, Ordering::Release);
    CALL_START.store(now, Ordering::Relaxed);
}

fn log_round_end() {
    let dt = now_us().saturating_sub(CALL_START.load(Ordering::Relaxed));
    if let Some(w) = WINDOW.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        w.call_sum += dt;
        w.call_max = w.call_max.max(dt);
    }
}

// ---------------------------------------------------------------------------
// The round: called by `subrender::run_phases`
// ---------------------------------------------------------------------------

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// At the start of `frame_run_render_phases(list)`, on the render thread:
/// the parts of ours are queued.
pub fn before_run(list: usize) {
    if !INSTALLED.load(Ordering::Acquire) {
        return;
    }
    if log_on() {
        log_round_start();
    }
    // SAFETY: the render thread at the start of the round, as both need.
    let (_, three, four) = unsafe { inject_lighting(list) };
    let p11 = unsafe { inject_p11(list) };
    SPLIT_3_FRAME.store(three, Ordering::Release);
    SPLIT_4_FRAME.store(four, Ordering::Release);
    P11_SPLIT_FRAME.store(p11, Ordering::Release);
}

/// After it returns: any wake still kept is made; the round's flags go.
pub fn after_run() {
    if !INSTALLED.load(Ordering::Acquire) {
        return;
    }
    flush_wakes();
    SPLIT_3_FRAME.store(false, Ordering::Release);
    SPLIT_4_FRAME.store(false, Ordering::Release);
    P11_SPLIT_FRAME.store(false, Ordering::Release);
    if log_on() {
        log_round_end();
    }
}

// ---------------------------------------------------------------------------
// Install
// ---------------------------------------------------------------------------

/// Places what the switches ask for, on a build with a table. `threads` is
/// the recording threads the title will have; `round_hook` whether
/// `frame_run_render_phases` is detoured (`subrender`), which the parts and
/// the log need.
pub fn install(blake3_hex: &str, base: usize, threads: usize, round_hook: bool) {
    let mode = mode();
    let parts = light_parts();
    let p11 = p11_split_on();
    let boost = boost();
    let log = log_on();
    if mode == Mode::Off && parts == 0 && !p11 && boost.is_none() && !log {
        return;
    }
    let Some(table) = hle_game::hooks::hooks(blake3_hex).and_then(|h| h.render_order) else {
        tracing::warn!("render order: no table for this build; the title's order is kept");
        return;
    };
    let same = hle_game::hooks::hooks(blake3_hex)
        .and_then(|h| h.subrender)
        .is_some_and(|s| s.run_phases == table.run_phases);
    if !same {
        tracing::warn!(
            "render order: the table is not for this build's recording threads; the title's order is kept"
        );
        return;
    }
    let _ = TABLE.set(table);
    BASE.store(base, Ordering::Release);
    THREADS.store(threads as u32, Ordering::Relaxed);
    let tls_ok = hle_loader::title_tls_index()
        .map(|i| TITLE_TLS_INDEX.store(i as usize, Ordering::Release))
        .is_some();
    let t = table;
    HLE_ORDER_MARKER.store(base + t.marker, Ordering::Release);
    HLE_ORDER_5120_CALLEE.store(base + t.lighting_5120_callee, Ordering::Release);
    HLE_ORDER_63B4_CALLEE.store(base + t.lighting_63b4_callee, Ordering::Release);
    HLE_ORDER_3F_RESUME.store(base + t.sites_light_2way[0].rva + 5, Ordering::Release);
    HLE_ORDER_49_RESUME.store(base + t.sites_light_2way[2].rva + 5, Ordering::Release);
    HLE_ORDER_63B4_RESUME.store(base + t.sites_light_3way[1].rva + 5, Ordering::Release);
    HLE_ORDER_5120_RESUME.store(base + t.site_light_4way.rva + 5, Ordering::Release);
    HLE_ORDER_P11_58_RESUME.store(base + t.sites_p11[0].rva + 5, Ordering::Release);
    HLE_ORDER_P11_6D_RESUME.store(base + t.sites_p11[1].rva + 5, Ordering::Release);

    let call = |f: usize| Hook::Call(f);
    let jump = |f: usize| Hook::Jump(f);
    let mut placed: Vec<&str> = Vec::new();

    // SAFETY (every group): the table is for this image (its hash and its
    // recording-thread table), mapped at `base`; each group checks all its
    // bytes before the first write and goes in whole or not at all; no
    // title thread runs yet.
    unsafe {
        // 1. The run of a phase: measures, roles of the parts, the boost.
        if let Err(e) = place_all(
            base,
            &[(t.site_exec, call(exec_task as *const () as usize))],
        ) {
            tracing::warn!("render order: the phase run not hooked ({e}); nothing of it is placed");
            return;
        }
        INSTALLED.store(round_hook, Ordering::Release);

        // 2. The wave's order and the threads' pick.
        if mode != Mode::Off {
            match place_all(
                base,
                &[
                    (t.site_lock, call(lock_and_wake as *const () as usize)),
                    (t.site_wake, call(defer_wake as *const () as usize)),
                ],
            ) {
                Ok(()) => {
                    placed.push("order");
                    match place_all(
                        base,
                        &[(t.site_pick, call(lock_and_pick as *const () as usize))],
                    ) {
                        Ok(()) => {
                            CREDIT_HOOKS.store(true, Ordering::Release);
                            placed.push("pick");
                        }
                        Err(e) => tracing::warn!("render order: the threads' pick not hooked: {e}"),
                    }
                }
                Err(e) => tracing::warn!(
                    "render order: the wave's order not hooked, the title's order is kept: {e}"
                ),
            }
        }

        // 3. The parts need the round hook, the TLS index and our free.
        let free_ok = (parts > 0 || p11)
            && round_hook
            && tls_ok
            && match check_bytes(base, t.free_phase_checks).and_then(|()| {
                hle_loader::detour(
                    base + t.free_phase,
                    t.free_phase_entry,
                    &[],
                    safe_free_phase as *const () as usize,
                    &ORIG_FREE_PHASE,
                )
                .map_err(|e| e.to_string())
            }) {
                Ok(()) => true,
                Err(e) => {
                    tracing::warn!("render order: the phases' free not hooked, no parts: {e}");
                    false
                }
            };
        if (parts > 0 || p11) && !(round_hook && tls_ok) {
            tracing::warn!("render order: no parts (round hook {round_hook}, TLS index {tls_ok})");
        }

        // 4. Lighting: 2, then 3, then 4 parts, each tier whole or not.
        if free_ok && parts > 0 {
            let s = &t.sites_light_2way;
            let two = check_bytes(base, t.light_2way_checks)
                .and_then(|()| check_tls_load(base, &t.light_b_prefix))
                .and_then(|()| {
                    place_all(
                        base,
                        &[
                            (s[0], jump(hle_order_light_3f as *const () as usize)),
                            (s[1], call(light_at_47 as *const () as usize)),
                            (s[2], jump(hle_order_light_49 as *const () as usize)),
                            (s[3], call(light_at_49b as *const () as usize)),
                            (s[4], call(light_at_4e as *const () as usize)),
                        ],
                    )
                });
            match two {
                Ok(()) => {
                    SPLIT_ON.store(true, Ordering::Release);
                    placed.push("lighting 2");
                    if parts >= 3 {
                        let s3 = &t.sites_light_3way;
                        match check_bytes(base, t.light_3way_checks).and_then(|()| {
                            place_all(
                                base,
                                &[
                                    (s3[0], call(light_at_48 as *const () as usize)),
                                    (s3[1], jump(hle_order_light_63b4 as *const () as usize)),
                                ],
                            )
                        }) {
                            Ok(()) => {
                                SPLIT_3_ON.store(true, Ordering::Release);
                                placed.push("lighting 3");
                                if parts >= 4 {
                                    match place_all(
                                        base,
                                        &[(
                                            t.site_light_4way,
                                            jump(hle_order_light_5120 as *const () as usize),
                                        )],
                                    ) {
                                        Ok(()) => {
                                            SPLIT_4_ON.store(true, Ordering::Release);
                                            placed.push("lighting 4");
                                        }
                                        Err(e) => tracing::warn!(
                                            "render order: lighting in 4 not placed, in 3: {e}"
                                        ),
                                    }
                                }
                            }
                            Err(e) => {
                                tracing::warn!("render order: lighting in 3 not placed, in 2: {e}")
                            }
                        }
                    }
                }
                Err(e) => tracing::warn!("render order: lighting split not placed, whole: {e}"),
            }
        }

        // 5. Phase 11 in 2.
        if free_ok && p11 {
            match check_bytes(base, t.p11_checks).and_then(|()| {
                place_all(
                    base,
                    &[
                        (t.sites_p11[0], jump(hle_order_p11_58 as *const () as usize)),
                        (t.sites_p11[1], jump(hle_order_p11_6d as *const () as usize)),
                    ],
                )
            }) {
                Ok(()) => {
                    P11_SPLIT_ON.store(true, Ordering::Release);
                    placed.push("phase 11");
                }
                Err(e) => tracing::warn!("render order: phase 11 split not placed, whole: {e}"),
            }
        }
    }
    tracing::info!(
        "render order: on: {} (HLE_SUBRENDER_LPT={mode:?}, HLE_LIGHTING_SPLIT={parts}, HLE_P11_SPLIT={p11}, HLE_SUBRENDER_BOOST={boost:?}, threads {threads}, log {log})",
        if placed.is_empty() {
            "measure only".to_owned()
        } else {
            placed.join(", ")
        },
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_default_off() {
        assert_eq!(parse_mode(None), Mode::Off);
        assert_eq!(parse_mode(Some("0")), Mode::Off);
        assert_eq!(parse_mode(Some("1")), Mode::Dynamic);
        assert_eq!(parse_mode(Some("top4")), Mode::TopN(4));
        assert_eq!(parse_light_parts(None), 0);
        assert_eq!(parse_light_parts(Some("0")), 0);
        assert_eq!(parse_light_parts(Some("1")), 4);
        assert_eq!(parse_light_parts(Some("2")), 2);
        assert_eq!(parse_light_parts(Some("3")), 3);
        assert_eq!(parse_boost(None), None);
        assert_eq!(parse_boost(Some("0")), None);
        assert_eq!(parse_boost(Some("1")), Some(THREAD_PRIORITY_ABOVE_NORMAL));
        assert_eq!(parse_hoist_dep(None), (true, 6));
        assert_eq!(parse_hoist_dep(Some("off")), (false, 128));
    }

    #[test]
    fn dynamic_wave_puts_heavy_ready_first_and_keeps_the_rest() {
        let tasks = [
            (10, 500, 0),
            (11, 5_000, 1),
            (12, 0, 2),
            (13, 9_000, 3),
            (14, 1_500, 4),
        ];
        let mut out = [0; 5];
        let n = schedule_wave(&tasks, Mode::Dynamic, 2, &mut out);
        assert_eq!(n, 2);
        assert_eq!(out, [13, 11, 10, 12, 14]);
        let n = schedule_wave(&tasks, Mode::Off, 6, &mut out);
        assert_eq!(n, 0);
        assert_eq!(out, [10, 11, 12, 13, 14]);
    }

    #[test]
    fn equal_weights_keep_their_order() {
        let tasks = [(1, 2_000, 0), (2, 2_000, 1), (3, 2_000, 2)];
        let mut out = [0; 3];
        assert_eq!(schedule_wave(&tasks, Mode::Dynamic, 6, &mut out), 3);
        assert_eq!(out, [1, 2, 3]);
        assert_eq!(schedule_wave(&tasks, Mode::TopN(2), 2, &mut out), 2);
        assert_eq!(out, [1, 2, 3]);
    }

    #[test]
    fn two_threads_always_take_the_titles_order() {
        assert_eq!(hoist_room(8, 0), 6);
        assert_eq!(hoist_room(8, 6), 0);
        assert_eq!(hoist_room(2, 0), 0);
        assert_eq!(pop_credit(0, 2, 8, 0, 10), PopCredit::InheritInitial);
        assert_eq!(pop_credit(3, 2, 8, 0, 10), PopCredit::Fifo);
        assert_eq!(pop_credit(9, 2, 8, 0, 10), PopCredit::MayHoist);
        assert_eq!(pop_credit(9, 2, 8, 6, 10), PopCredit::Fifo);
    }

    #[test]
    fn ema_is_seven_eighths_old_and_clamped() {
        assert_eq!(ema_blend(0, 4_000), 4_000);
        assert_eq!(ema_blend(8_000, 0), 7_000);
        assert_eq!(ema_blend(0, 90_000), EMA_CLAMP_US);
    }

    #[test]
    fn boost_never_lowers() {
        assert_eq!(boost_from(0, 1), Some(0));
        assert_eq!(boost_from(2, 1), None);
        assert_eq!(boost_from(THREAD_PRIORITY_ERROR_RETURN, 1), None);
    }

    #[test]
    fn rcx_thunk_shape() {
        let mut thunk = [0u8; 17];
        thunk[..9].copy_from_slice(&TLS_RCX_LOAD);
        thunk[9..12].copy_from_slice(&[0x48, 0x8D, 0x89]);
        thunk[12..16].copy_from_slice(&8u32.to_le_bytes());
        thunk[16] = 0xC3;
        assert!(is_rcx_thunk(&thunk));
        thunk[12..16].copy_from_slice(&0u32.to_le_bytes());
        assert!(!is_rcx_thunk(&thunk));
    }
}
