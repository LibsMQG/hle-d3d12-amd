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

pub mod firstperson;
mod host;
pub mod mousehook;
pub mod modules;
mod registry;
pub mod rainrange;
pub mod runtime;
pub mod mapmouse;
pub mod settings;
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
pub use hle_gpu::fsr;
pub use hle_gpu::sharpen;
pub use hle_gpu::slfg;
pub use hle_gpu::console;
pub use hle_gpu::copyback;
pub use hle_gpu::descriptor::translate_as_host;
pub use hle_gpu::reflex;
pub use hle_gpu::antilag;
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
