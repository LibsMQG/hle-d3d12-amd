//! Our implementation of the console system API surface.
//!
//! A title imports from three kinds of DLLs, and each gets its own policy:
//!
//! | kind | examples | handled by |
//! |------|----------|------------|
//! | Windows API sets the console shares with PC | `api-ms-win-core-synch-*`, `ws2_32.dll` | host pass-through, overridden here where console behaviour differs (paths, memory) |
//! | console-only system APIs | `xgameruntime.dll`, `xmem.dll`, `d3d12_xs.dll` | implemented here, in [`modules`] |
//! | anything else | | an unimplemented-import stub from the loader |
//!
//! Resolution order for every import: an implementation in [`modules`],
//! then the host if [`HostPolicy`] allows that DLL, then `Missing`.

/// Asserts a struct's size and field offsets against the console ABI.
#[cfg(test)]
macro_rules! assert_layout {
    ($t:ty, $size:expr, { $($field:ident: $offset:expr),* $(,)? }) => {{
        assert_eq!(::core::mem::size_of::<$t>(), $size, "size of {}", stringify!($t));
        $(
            assert_eq!(
                ::core::mem::offset_of!($t, $field),
                $offset,
                "{}.{}",
                stringify!($t),
                stringify!($field)
            );
        )*
    }};
}

pub mod cpureport;
pub mod firstperson;
mod host;
pub mod mousehook;
pub mod modules;
pub mod inputnames;
mod registry;
pub mod rainrange;
pub mod runtime;
pub mod mapmouse;
pub mod population;
pub mod settings;
pub mod spatial_fallback;
pub mod vehicle;

pub use host::HostPolicy;
pub use registry::{HleExport, HleModule, registry};
pub use hle_gpu::bvh;
pub use hle_gpu::cardmem;
pub use hle_gpu::cardzones;
pub use hle_gpu::dlss;
pub use hle_gpu::dlssfg;
pub use hle_gpu::mfg;
pub use hle_gpu::ffx;
pub use hle_gpu::list::thin_drain;
pub use hle_gpu::fsr;
pub use hle_gpu::sharpen;
pub use hle_gpu::slfg;
pub use hle_gpu::console;
pub use hle_gpu::copyback;
pub use hle_gpu::descriptor::translate_as_host;
pub use hle_gpu::reflex;
pub use hle_gpu::antilag;
pub use hle_gpu::{fence::is_ours as fence_is_ours, fence::wait_on_address, opt_fence_wait};
pub use modules::xmem::alias_pool_pages;
pub use hle_gpu::title_wc_heap;
pub use hle_gpu::wcdemand;
pub use hle_gpu::descriptor::view_slot_freed;
pub use hle_gpu::descriptor::view_slot_freeing;
pub use hle_gpu::heapfeed;
pub use hle_gpu::mips;
pub use hle_gpu::slotfree;
#[cfg(feature = "diagnostics")]
pub use hle_gpu::tableslots;
pub use hle_gpu::rootsize;
pub use hle_gpu::pager;
pub use hle_gpu::pieces;
pub use hle_gpu::streamed;
pub use hle_gpu::tablefill;
pub use hle_gpu::texevents;
pub use hle_gpu::wcheap;

use hle_loader::{ImportResolver, Provenance, Resolution};
use hle_pe::ImportSymbol;

/// Resolves a title's imports against our runtime and the host.
#[derive(Debug, Default)]
pub struct HleResolver {
    pub host: HostPolicy,
}

impl HleResolver {
    pub fn new(host: HostPolicy) -> Self {
        HleResolver { host }
    }

    /// Where an import would come from, without binding anything.
    pub fn classify(&self, dll: &str, symbol: &ImportSymbol) -> Option<Provenance> {
        match self.resolve(dll, symbol) {
            Resolution::Found { provenance, .. } => Some(provenance),
            Resolution::Missing => None,
        }
    }
}

impl ImportResolver for HleResolver {
    fn resolve(&self, dll: &str, symbol: &ImportSymbol) -> Resolution {
        // Ordinal imports look up `#n`.
        if let Some(address) = registry::lookup(dll, &symbol.to_string()) {
            return Resolution::Found {
                address,
                provenance: Provenance::Hle,
            };
        }
        match self.host.resolve(dll, symbol) {
            Some(address) => Resolution::Found {
                address,
                provenance: Provenance::Host,
            },
            None => Resolution::Missing,
        }
    }
}

/// A hook's after stub (`mapmouse`, `vehicle`, `mousehook`) ran on a thread
/// with no call of the hooked function pending: the return address it would
/// put back is lost, so the title cannot go on. Said in the log and the
/// crash log before the process ends (`abort` runs no handler that would
/// write either, and a report of a silent exit has nothing to go on).
pub(crate) fn hook_return_lost(hook: &str) -> ! {
    let text = hook_return_lost_text(hook, std::thread::current().name());
    tracing::error!("{text}");
    hle_loader::log_crash(&text);
    std::process::abort();
}

fn hook_return_lost_text(hook: &str, thread: Option<&str>) -> String {
    format!(
        "hle: {hook} returned on thread {} with no call of it pending (its return address is lost); ending",
        thread.unwrap_or("?")
    )
}

#[cfg(test)]
mod hook_return_lost_tests {
    #[test]
    fn the_crash_log_names_the_hook_and_the_thread() {
        let text = super::hook_return_lost_text("the map camera hook", Some("title 7"));
        assert!(
            text.starts_with("hle: the map camera hook returned on thread title 7 "),
            "{text}"
        );
        assert!(super::hook_return_lost_text("x", None).contains("thread ?"));
    }
}
