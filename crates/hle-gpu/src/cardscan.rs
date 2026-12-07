//! The PC's graphics card as DXGI describes it, before any device is made:
//! for the generic preset (`apps/hle/src/preset.rs`). Read only, a few
//! milliseconds: one factory, no D3D12 device.

use windows::Win32::Graphics::Dxgi::*;

/// A hardware adapter, as its description gives it.
#[derive(Clone, Debug)]
pub struct Card {
    pub name: String,
    pub vendor: u32,
    pub device: u32,
    /// Its own memory, in MiB (`DedicatedVideoMemory`).
    pub memory_mb: u64,
}

impl Card {
    pub fn vendor_name(&self) -> &'static str {
        match self.vendor {
            0x1002 => "AMD",
            0x10de => "NVIDIA",
            0x8086 => "Intel",
            _ => "other",
        }
    }
}

/// The first hardware adapter by high-performance preference: the one the
/// host device is normally made on (`create_host_device` takes the first of
/// them with enhanced barriers). `None` where DXGI gives none.
pub fn first_card() -> Option<Card> {
    // SAFETY: plain DXGI calls on objects this function owns.
    unsafe {
        let factory = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)).ok()?;
        let mut index = 0u32;
        while let Ok(adapter) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(
            index,
            DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE,
        ) {
            index += 1;
            let Ok(d) = adapter.GetDesc1() else { continue };
            if d.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let end = d
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(d.Description.len());
            return Some(Card {
                name: String::from_utf16_lossy(&d.Description[..end]),
                vendor: d.VendorId,
                device: d.DeviceId,
                memory_mb: (d.DedicatedVideoMemory as u64) >> 20,
            });
        }
        None
    }
}
