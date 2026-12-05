//! D3D12.X on host D3D12.
//!
//! D3D12.X records commands from code inlined into the title, which writes
//! packets into the command list while its put pointer is below a limit and
//! calls the list's method otherwise. Our lists keep the limits at zero, so
//! every command arrives here as a call, to be run on host D3D12. The
//! title's GPU addresses are CPU addresses (console memory is unified).
//!
//! [`device`] is the device object titles create, [`dxgi`] its adapter side,
//! [`resource`] heaps and resources, [`fence`] fences, [`queue`] command
//! queues, [`list`] command allocators and lists, [`descriptor`]
//! descriptor heaps, [`root`] root signatures, [`query`] query heaps,
//! [`signature`] command signatures, [`pipeline`] pipeline states,
//! [`frame`] frame pacing, [`object`] what all console graphics objects
//! share, [`console`] which console model the title sees. Planned:
//! `present` (swap chain).

#[cfg(windows)]
mod ambient;
#[cfg(all(windows, feature = "diagnostics"))]
mod capture;
#[cfg(windows)]
mod compose;
pub mod console;
#[cfg(all(windows, feature = "diagnostics"))]
mod copystat;
#[cfg(all(windows, feature = "diagnostics"))]
mod faultbook;
#[cfg(windows)]
mod cores;
#[cfg(windows)]
mod cpu_stats;
#[cfg(windows)]
mod mem_owners;
pub mod descriptor;
pub mod device;
#[cfg(windows)]
mod draw;
pub mod dxgi;
// A host library's work in a title list (AMD FidelityFX for PC).
#[cfg(windows)]
pub mod external;
pub mod fence;
#[cfg(windows)]
mod framegen;
pub mod frame;
pub mod chunks; // F21 arena chunk meter (HLE_CHUNK_METER)
#[cfg(windows)] pub mod framelog; // frame log, HLE_FRAME_LOG
pub mod hangwatch; // HLE_HANG_WATCH_S
pub mod hlehooks; // runtime notes with no GPU function yet (title_memory_unmapped)
#[cfg(windows)] pub mod shell; // caption text and the game's logo icons
#[cfg(all(windows, feature = "diagnostics"))]
mod book;
#[cfg(windows)]
mod host;
#[cfg(windows)]
mod indirect;
#[cfg(windows)]
mod inplace;
#[cfg(windows)]
pub mod intent; // HLE_INTENT_COUNT / HLE_INTENT (off): memory by the title's declared CPU access
#[cfg(windows)]
mod kept; // HLE_SHRINK_KEPT=1 (off): room only a burst needed, given back
#[cfg(windows)]
mod port;
#[cfg(windows)]
mod port_cbv;
#[cfg(windows)]
mod port_journal;
#[cfg(windows)]
pub mod port_descriptors;
#[cfg(all(windows, feature = "diagnostics"))]
mod port_trace;
#[cfg(windows)]
mod land;
pub mod list;
pub mod object;
pub mod pipeline;
#[cfg(windows)]
mod picked;
#[cfg(windows)]
mod pool;
#[cfg(all(windows, feature = "diagnostics"))]
mod popwatch;
#[cfg(windows)]
mod primitive;
pub mod query;
pub mod queue;
#[cfg(all(windows, feature = "diagnostics"))]
pub mod replay;
#[cfg(windows)]
mod residency;
pub mod resource;
pub mod root;
#[cfg(windows)]
mod safecopy;
#[cfg(windows)]
mod sampler;
#[cfg(windows)]
pub mod shader_cache;
#[cfg(windows)]
mod memory;
#[cfg(windows)]
mod shadow;
#[cfg(windows)]
mod tiles;
pub mod signature;
mod switch;
#[cfg(all(windows, feature = "diagnostics"))]
mod ab;
#[cfg(windows)]
mod tdr;
#[cfg(windows)]
mod texture;
pub mod timeline;
#[cfg(windows)]
pub mod titlewrite;
#[cfg(windows)]
mod upload;
#[cfg(windows)]
mod watch;
#[cfg(windows)]
mod texback;
#[cfg(windows)]
mod wcskip; // HLE_SKIP_WC_BACK=1 (off), HLE_SKIP_WC_MIN_KB=1024
#[cfg(windows)]
mod windowpool; // HLE_WINDOW_POOL_MB (off): buffers of windows that went, for the next of their size
// F11 texture detail meter (HLE_TEXTURE_DETAIL, off by default).
#[cfg(all(windows, feature = "diagnostics"))]
mod texdetail;

#[cfg(windows)]
pub use host::{early as host_early, on_failure, prepare as prepare_host};

/// Whether `switch` is on now, if it is one of those `HLE_AB` turns on and
/// off while the title runs (`ab`).
#[cfg(all(windows, feature = "diagnostics"))]
pub fn switched(switch: &str) -> Option<bool> {
    ab::pick(switch)
}

/// What the frame is at (`copystat::phase`), for the sampling profiler.
#[cfg(all(windows, feature = "diagnostics"))]
pub fn frame_phase() -> u32 {
    copystat::phase()
}
#[cfg(all(windows, feature = "diagnostics"))]
mod changed;
/// The title reserved `[at, at + size)` asking for protection `protect`,
/// the console's bits included: for `HLE_SKIP_WC_BACK` (`wcskip`), and in
/// diagnostics builds for `HLE_CHANGED_BYTES`.
#[cfg(windows)]
pub fn title_memory_reserved(at: usize, size: usize, protect: u32) {
    wcskip::reserved(at, size, protect);
    #[cfg(feature = "diagnostics")]
    changed::reserved(at, size, protect);
}
#[cfg(windows)]
pub use inplace::{title_memory_freeing, title_memory_section, title_memory_section_gone, title_memory_view};
#[cfg(windows)]
pub use watch::{
    kernel_writing, title_memory_allocated, title_memory_freed, title_memory_reading, title_memory_remapped,
    title_memory_remapping, title_memory_splitting, title_memory_unmapping, title_memory_written,
    writing as kernel_will_write,
};
// (`HLE_SOFT_VIEWS`) Views of the page-mapping copies kept in the runtime's books alone.
#[cfg(windows)]
pub use watch::{
    SOFT_BY_OUR_FAULT, SOFT_BY_OUR_WRITE, SOFT_BY_TITLE_CALL, SOFT_BY_TITLE_FAULT, SoftViews, soft_make_real,
    soft_view_counts, soft_view_gone, soft_view_noted, soft_view_real, soft_view_would, use_soft_views,
};
