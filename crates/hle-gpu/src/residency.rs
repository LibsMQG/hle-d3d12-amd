//! Host-memory admission for speculative texture work and reusable upload storage.
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const MIB: u64 = 1 << 20;
const GIB: u64 = 1 << 30;
static PRESSURED: AtomicBool = AtomicBool::new(false);
static HEADROOM: AtomicU64 = AtomicU64::new(u64::MAX);

fn memory_status(site: usize) -> Option<MEMORYSTATUSEX> {
    status_timed(site, || {
        // SAFETY: the API initializes the fields of a correctly sized structure.
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status)
    })
}

/// Where `GlobalMemoryStatusEx` is called from, for [`STATUS_CALLS`]: the
/// sweep's [`refresh`], the commit sample ([`sample_commit`]), the others.
pub(crate) const STATUS_SWEEP: usize = 0;
pub(crate) const STATUS_COMMIT: usize = 1;
pub(crate) const STATUS_OTHER: usize = 2;

/// (Diagnostics, `HLE_SIZING=1`) Since the last frame-rate line, the
/// calls of `GlobalMemoryStatusEx` by where they come from: calls,
/// nanoseconds, the longest.
#[cfg(feature = "diagnostics")]
pub(crate) static STATUS_CALLS: [[AtomicU64; 3]; 3] = [const { [const { AtomicU64::new(0) }; 3] }; 3];

/// `call` (a `GlobalMemoryStatusEx`), timed into [`STATUS_CALLS`] in
/// diagnostics builds.
pub(crate) fn status_timed<T>(site: usize, call: impl FnOnce() -> T) -> T {
    #[cfg(feature = "diagnostics")]
    let began = std::time::Instant::now();
    let answer = call();
    #[cfg(feature = "diagnostics")]
    {
        let ns = began.elapsed().as_nanos() as u64;
        let at = &STATUS_CALLS[site.min(2)];
        at[0].fetch_add(1, Ordering::Relaxed);
        at[1].fetch_add(ns, Ordering::Relaxed);
        at[2].fetch_max(ns, Ordering::Relaxed);
    }
    #[cfg(not(feature = "diagnostics"))]
    let _ = site;
    answer
}

// The texture sweep may run for seconds inside a single submitted frame.
static NEXT_COMMIT_SAMPLE: AtomicU64 = AtomicU64::new(0);
static AVAILABLE_COMMIT: AtomicU64 = AtomicU64::new(u64::MAX);
static RETRY_UPLOAD_AT: AtomicU64 = AtomicU64::new(0);

pub(crate) fn allocation_error(error: &windows::core::Error) {
    if error.code() == windows::Win32::Foundation::E_OUTOFMEMORY {
        RETRY_UPLOAD_AT.fetch_max(crate::host::coarse_ms().saturating_add(500), Ordering::Relaxed);
    }
}

thread_local! {
    static STAGING_DEFERRED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn note_staging_deferred() {
    STAGING_DEFERRED.set(true);
}

pub(crate) fn take_staging_deferred() -> bool {
    STAGING_DEFERRED.replace(false)
}

pub(crate) fn upload_refused() -> bool {
    crate::host::coarse_ms() < RETRY_UPLOAD_AT.load(Ordering::Relaxed)
}

fn sample_commit(now: u64) -> u64 {
    let next = NEXT_COMMIT_SAMPLE.load(Ordering::Relaxed);
    if now >= next
        && NEXT_COMMIT_SAMPLE
            .compare_exchange(next, now.saturating_add(32), Ordering::Relaxed, Ordering::Relaxed)
            .is_ok()
        && let Some(status) = memory_status(STATUS_COMMIT)
    {
        AVAILABLE_COMMIT.store(status.ullAvailPageFile, Ordering::Relaxed);
    }
    AVAILABLE_COMMIT.load(Ordering::Relaxed)
}

fn has_upload_reserve(commit: u64, bake: bool) -> bool {
    // Keep a protective floor against Rust/game OOM aborts without starving
    // bindless world textures or one-shot character decoration bakes when steady-state
    // commit headroom sits in the 1-4 GiB range on 32 GiB hosts.
    commit >= if bake { 256 * MIB } else { 512 * MIB }
}

fn has_growth_reserve(commit: u64, bake: bool) -> bool {
    // Growing a fresh 64 MiB upload block for speculative bindless prefetch
    // requires more headroom than reusing slices already committed inside the
    // staging pool.
    commit >= if bake { 256 * MIB } else { 1024 * MIB }
}

/// Leave commit for game allocations and submissions already in flight while
/// still letting bindless textures and one-shot material bakes upload.
pub(crate) fn admit_texture_pass(bake: bool) -> bool {
    let now = crate::host::coarse_ms();
    if now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) {
        return false;
    }
    has_upload_reserve(sample_commit(now), bake)
}

/// Whether the staging allocator may commit a brand-new OS upload buffer
/// (reusing existing free ranges in already-committed pool blocks stays open
/// whenever `admit_texture_pass` is true). Not while the PC's memory shared
/// with the card is near its budget ([`shared_tight`]): upload buffers are
/// that memory.
pub(crate) fn allow_staging_growth(bake: bool) -> bool {
    let now = crate::host::coarse_ms();
    if now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) || shared_tight() {
        return false;
    }
    has_growth_reserve(sample_commit(now), bake)
}

pub(crate) fn limited_host_ram() -> bool {
    static LIMITED: OnceLock<bool> = OnceLock::new();
    *LIMITED.get_or_init(|| memory_status(STATUS_OTHER).is_some_and(|s| s.ullTotalPhys <= 32 * GIB))
}

fn next_pressure(was: bool, physical: u64, commit: u64) -> bool {
    if was {
        physical < 5 * GIB || commit < 6 * GIB
    } else {
        physical <= 3 * GIB || commit <= 4 * GIB
    }
}

/// Whether the PC's memory shared with the card (the system's non-local
/// group) is near its budget ([`shared_tight`]).
static SHARED_TIGHT: AtomicBool = AtomicBool::new(false);

/// [`SHARED_TIGHT`] after a look that found `used` bytes of a `budget` in
/// use, `was` the last answer: from 90 % of the budget, until under 85 %.
fn next_shared_tight(was: bool, used: u64, budget: u64) -> bool {
    budget != 0 && used >= budget / 100 * if was { 85 } else { 90 }
}

/// Whether the PC's memory shared with the card is near its budget. Past the
/// budget the system refuses to make memory resident for the card
/// (`E_OUTOFMEMORY` from `MakeResident`, then from a list's `Close`) and the
/// run ends; Windows makes that budget half of the RAM, about 7.8 GB on a
/// 16 GB PC, and the layer keeps 3.5-3.9 GB there besides the windows held in
/// the PC's memory (eleven runs here). While it is, textures are taken as at
/// a critical commit ([`critical_commit`]) and no staging is added
/// ([`allow_staging_growth`]).
pub(crate) fn shared_tight() -> bool {
    SHARED_TIGHT.load(Ordering::Relaxed)
}

/// Looks at the PC's memory shared with the card ([`shared_tight`]) and says
/// so when it comes near its budget and when it leaves.
fn refresh_shared(status: &MEMORYSTATUSEX) {
    let Some([card, _, budget, used]) = crate::host::made_host().and_then(|h| h.video_memory()) else { return };
    // At the first look: on a PC short of that memory, whether the windows
    // leave it by themselves (`crate::shadow::say_short_of_shared`).
    static LOOKED: AtomicBool = AtomicBool::new(false);
    if !LOOKED.swap(true, Ordering::Relaxed) {
        crate::shadow::say_short_of_shared(card, budget);
    }
    let was = shared_tight();
    let tight = next_shared_tight(was, used, budget);
    if tight == was {
        return;
    }
    SHARED_TIGHT.store(tight, Ordering::Relaxed);
    if tight {
        let [windows, window_bytes] = crate::shadow::windows_alive();
        tracing::warn!(
            "the PC's memory shared with the card is at {} MB of its budget of {} MB (90 % or more, frame {}): past the \
             budget the system refuses memory for the card (0x8007000E, E_OUTOFMEMORY) and the run ends. {} windows of \
             title memory alive, {} MB, {} MB of them in card memory (HLE_WINDOWS_BAR_MB); the PC has {} MB of RAM, {} MB \
             free and {} MB left to commit. Until it is under 85 %: textures at most 16 MiB a frame, no staging added",
            used >> 20,
            budget >> 20,
            crate::frame::current(),
            windows,
            window_bytes >> 20,
            crate::shadow::windows_on_card() >> 20,
            status.ullTotalPhys >> 20,
            status.ullAvailPhys >> 20,
            status.ullAvailPageFile >> 20
        );
    } else {
        tracing::info!(
            "the PC's memory shared with the card is under 85 % of its budget again: {} MB of {} MB (frame {})",
            used >> 20,
            budget >> 20,
            crate::frame::current()
        );
    }
}

/// The PC's memory and the card's, in words, for a failure that ran out of
/// memory: the shared group's use and budget, the card's own, then the RAM,
/// what of it is free and what is left to commit.
pub(crate) fn memory_words() -> String {
    let ram = memory_status(STATUS_OTHER).map_or_else(
        || "the PC's memory could not be read".to_owned(),
        |s| {
            format!(
                "the PC has {} MB of RAM, {} MB free and {} MB left to commit (RAM and page file)",
                s.ullTotalPhys >> 20,
                s.ullAvailPhys >> 20,
                s.ullAvailPageFile >> 20
            )
        },
    );
    match crate::host::made_host().and_then(|h| h.video_memory()) {
        Some([budget, used, shared_budget, shared_used]) => format!(
            "the PC's memory shared with the card {} MB in use of a budget of {} MB, the card's own {} MB of {} MB; {ram}",
            shared_used >> 20,
            shared_budget >> 20,
            used >> 20,
            budget >> 20
        ),
        None => ram,
    }
}

/// Called by the once-per-second submission sweep. A failed sample keeps the last good state.
pub(crate) fn refresh() {
    let Some(status) = memory_status(STATUS_SWEEP) else { return };
    refresh_shared(&status);
    let (physical, commit) = (status.ullAvailPhys, status.ullAvailPageFile);
    HEADROOM.store(physical.min(commit), Ordering::Relaxed);
    let was = pressured();
    let pressure = next_pressure(was, physical, commit);
    if pressure != was {
        PRESSURED.store(pressure, Ordering::Relaxed);
        if pressure {
            tracing::warn!(
                pid = std::process::id(),
                frame = crate::frame::current(),
                physical_free_mib = physical >> 20,
                available_commit_mib = commit >> 20,
                buffer_mirror_span_mib = crate::shadow::live_span_bytes() >> 20,
                texture_staging_mib = crate::texture::live_staging_bytes() >> 20,
                spare_scratch_mib = crate::host::ALIVE[4].load(Ordering::Relaxed) >> 20,
                game_filled_gpu_texture_mib = crate::resource::KINDS[1].load(Ordering::Relaxed) >> 20,
                "host memory pressure: limiting texture prefetch and idle upload storage"
            );
        } else {
            tracing::info!(physical_free_mib = physical >> 20, available_commit_mib = commit >> 20, "host memory pressure cleared");
        }
    }
}

pub(crate) fn headroom() -> Option<u64> {
    let bytes = HEADROOM.load(Ordering::Relaxed);
    (bytes != u64::MAX).then_some(bytes)
}

pub(crate) fn pressured() -> bool {
    PRESSURED.load(Ordering::Relaxed)
}

/// True when OS commit headroom is critically low (< 1.5 GiB), an allocation
/// just failed with `E_OUTOFMEMORY`, or the PC's memory shared with the card
/// is near its budget ([`shared_tight`]), requiring emergency throttling.
pub(crate) fn critical_commit() -> bool {
    let now = crate::host::coarse_ms();
    now < RETRY_UPLOAD_AT.load(Ordering::Relaxed) || shared_tight() || sample_commit(now) < 1536 * MIB
}

/// Which host-RAM caps the texture pass picked by index takes
/// (`HLE_TEXTURE_RAM_CAPS`, default 1 = the base tree's behaviour, all
/// caps; A/B candidate): 0 only the critical clause
/// (commit under 1.5 GiB or an out-of-memory return in the last 500 ms:
/// 16 MiB a frame); 1 also the soft ones of the base tree (64 MiB a frame under
/// pressure or on a <= 32 GiB PC with >= 1 GiB of staging alive, and the
/// 128 MiB base on a <= 32 GiB PC, as in the base tree). On our PC (32 GB, run-100) pressure
/// was on for most of the run from 2.9 GB free physical memory alone, and
/// the soft caps cut the pass to a third of ours (192 MiB): textures came
/// later ("due" 58,726 against 29,900). The critical clause alone still
/// guards against aborts.
pub(crate) fn soft_caps() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        let on = std::env::var_os("HLE_TEXTURE_RAM_CAPS").is_none_or(|v| v != "0");
        tracing::info!(
            "texture pass picked by index under host-RAM pressure: {} (HLE_TEXTURE_RAM_CAPS={})",
            if on { "soft caps of 64 / 128 MiB a frame and the critical 16 MiB" } else { "only the critical 16 MiB cap (commit < 1.5 GiB or out of memory)" },
            u8::from(on)
        );
        on
    })
}

/// Frames whose texture pass a host-RAM cap made smaller, since the start:
/// by the critical clause, by the soft ones.
pub(crate) static CAPPED: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// [`prefetch_limit`] as the pass takes it ([`soft_caps`]), counted.
pub(crate) fn texture_pass_limit(bytes: u64) -> u64 {
    let critical = critical_commit();
    let soft = soft_caps();
    let limit = prefetch_limit(bytes, soft && pressured(), critical, soft && limited_host_ram(), crate::texture::live_staging_bytes());
    if limit < bytes {
        CAPPED[usize::from(!critical)].fetch_add(1, Ordering::Relaxed);
    }
    limit
}

/// A soft per-frame admission limit. A single texture can cross it. The
/// queue retains unserved slots so they can be retried on later frames.
pub(crate) fn prefetch_limit(bytes: u64, pressure: bool, critical: bool, limited: bool, staging: u64) -> u64 {
    if critical {
        bytes.min(16 << 20)
    } else if pressure || (limited && staging >= GIB) {
        bytes.min(64 << 20)
    } else {
        bytes
    }
}

/// `HLE_VRAM_PRIORITY=1` (off by default; never run in game here): what the
/// card loses most by being read over the bus is the last Windows moves out
/// of the card's memory when the card is over its budget
/// (`ID3D12Device1::SetResidencyPriority`, high): render targets, depth,
/// textures shaders write, and the card memory title memory by address keeps
/// (its directory and arenas, which the ray-tracing builder reads). Textures
/// the title fills stay at the normal priority: they can be read over the
/// bus a while, and the room rule lets them go first. Without it every
/// object has the same priority, as before. Ported from a community change;
/// it matters on cards whose memory runs out (16 GB and less), not on one
/// that never reaches its budget.
fn priority_asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| v.trim() == "1")
}

fn priority_on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| priority_asked(std::env::var("HLE_VRAM_PRIORITY").ok().as_deref()))
}

/// Objects given the high priority ([`keep_first`]), and those the device
/// refused.
static KEPT_FIRST: [AtomicU64; 2] = [const { AtomicU64::new(0) }; 2];

/// With `HLE_VRAM_PRIORITY=1`: `object` (a committed resource or a heap, never
/// a placed or reserved resource) is made one of the last the system moves
/// out of the card's memory. A line at the first, and at every power of two.
pub(crate) fn keep_first(device: &windows::Win32::Graphics::Direct3D12::ID3D12Device, object: &impl windows::core::Interface) {
    use windows::Win32::Graphics::Direct3D12::{D3D12_RESIDENCY_PRIORITY_HIGH, ID3D12Device1, ID3D12Pageable};
    use windows::core::Interface;
    if !priority_on() {
        return;
    }
    let (Ok(device), Ok(pageable)) = (device.cast::<ID3D12Device1>(), object.cast::<ID3D12Pageable>()) else {
        return;
    };
    let objects = [Some(pageable)];
    let priorities = [D3D12_RESIDENCY_PRIORITY_HIGH];
    // SAFETY: one live object and one priority.
    let refused = unsafe { device.SetResidencyPriority(1, objects.as_ptr(), priorities.as_ptr()) }.is_err();
    let n = KEPT_FIRST[usize::from(refused)].fetch_add(1, Ordering::Relaxed) + 1;
    if n.is_power_of_two() {
        tracing::info!(
            kept_first = KEPT_FIRST[0].load(Ordering::Relaxed),
            refused = KEPT_FIRST[1].load(Ordering::Relaxed),
            "vram priority (HLE_VRAM_PRIORITY): render targets, depth, textures shaders write and title memory by address are the last moved out of the card"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `HLE_VRAM_PRIORITY` is on only with `1`.
    #[test]
    fn the_priority_is_asked_for_with_one() {
        assert!(priority_asked(Some("1")));
        assert!(priority_asked(Some(" 1 ")));
        assert!(!priority_asked(None));
        assert!(!priority_asked(Some("0")));
        assert!(!priority_asked(Some("on")));
    }

    #[test]
    fn bake_and_lookahead_leave_room_for_live_game_allocations() {
        for (commit, bake, lookahead, growth) in [
            (128 * MIB, false, false, false),
            (256 * MIB, true, false, false),
            (512 * MIB, true, true, false),
            (768 * MIB, true, true, false),
            (1024 * MIB, true, true, true),
        ] {
            assert_eq!(has_upload_reserve(commit, true), bake);
            assert_eq!(has_upload_reserve(commit, false), lookahead);
            assert_eq!(has_growth_reserve(commit, false), growth);
        }
    }

    #[test]
    fn either_constraint_enters_pressure_and_both_must_recover() {
        assert!(next_pressure(false, 12 * GIB, 4 * GIB));
        assert!(next_pressure(false, 3 * GIB, 16 * GIB));
        assert!(next_pressure(true, 4 * GIB, 7 * GIB));
        assert!(next_pressure(true, 6 * GIB, 5 * GIB));
        assert!(!next_pressure(true, 5 * GIB, 6 * GIB));
        assert!(!next_pressure(false, 4 * GIB, 5 * GIB));
    }

    #[test]
    fn shared_memory_is_tight_from_90_percent_until_under_85() {
        let budget = 7_780 * MIB;
        assert!(!next_shared_tight(false, budget / 100 * 89, budget));
        assert!(next_shared_tight(false, budget / 100 * 90, budget));
        // Once tight, it stays so down to 85 %.
        assert!(next_shared_tight(true, budget / 100 * 87, budget));
        assert!(next_shared_tight(true, budget / 100 * 85, budget));
        assert!(!next_shared_tight(true, budget / 100 * 84, budget));
        // Over the budget, as on the 16 GB PC (about 8.4 GB in use).
        assert!(next_shared_tight(false, 8_400 * MIB, budget));
        // A budget not known never is.
        assert!(!next_shared_tight(false, 8_400 * MIB, 0));
        assert!(!next_shared_tight(true, 8_400 * MIB, 0));
    }

    #[test]
    fn prefetch_respects_existing_budgets_and_resumes_after_recovery() {
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, true, GIB - 1), 512 << 20);
        assert_eq!(prefetch_limit(512 << 20, false, false, false, 2 * GIB), 512 << 20);
        assert_eq!(prefetch_limit(0, true, true, false, 0), 0);
        assert_eq!(prefetch_limit(8 << 20, true, true, false, 0), 8 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, false, false, 0), 64 << 20);
        assert_eq!(prefetch_limit(512 << 20, true, true, false, 0), 16 << 20);
        assert_eq!(prefetch_limit(192 << 20, false, false, false, 0), 192 << 20);
    }
}
