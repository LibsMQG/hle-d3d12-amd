//! What this PC is, read the way the engine reads it, so the page can say what an Automatic choice
//! comes to before Start: the graphics card's own memory (World detail: High from 14 GiB, as
//! `apps/hle/src/preset.rs` decides), the HDR screen's peak brightness (`crates/hle-gpu/src/hdr.rs`),
//! and Windows' languages (`crates/hle-core/src/i18n.rs`, `crates/hle-system/src/modules/language.rs`).
//! Read only: one DXGI factory, no device; a few milliseconds.

/// The first hardware adapter by high-performance preference (the one the engine makes its device
/// on, `hle_gpu::cardscan::first_card`): its maker (`0x10de` NVIDIA, `0x1002` AMD, `0x8086` Intel) and its own memory in MiB;
/// zeros when none is described.
#[cfg(windows)]
pub(crate) fn card() -> (u32, u64) {
    use windows::Win32::Graphics::Dxgi::*;
    // SAFETY: plain DXGI calls on objects this function owns.
    unsafe {
        let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)) else { return (0, 0) };
        let mut index = 0u32;
        while let Ok(adapter) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(index, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE) {
            index += 1;
            let Ok(d) = adapter.GetDesc1() else { continue };
            if d.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            return (d.VendorId, (d.DedicatedVideoMemory as u64) >> 20);
        }
        (0, 0)
    }
}

/// The name DXGI gives the card [`card`] reads (`NVIDIA GeForce RTX 3060`), '' when none.
#[cfg(windows)]
pub(crate) fn card_name() -> String {
    use windows::Win32::Graphics::Dxgi::*;
    // SAFETY: plain DXGI calls on objects this function owns.
    unsafe {
        let Ok(factory) = CreateDXGIFactory2::<IDXGIFactory6>(DXGI_CREATE_FACTORY_FLAGS(0)) else { return String::new() };
        let mut index = 0u32;
        while let Ok(adapter) = factory.EnumAdapterByGpuPreference::<IDXGIAdapter1>(index, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE) {
            index += 1;
            let Ok(d) = adapter.GetDesc1() else { continue };
            if d.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let end = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
            return String::from_utf16_lossy(&d.Description[..end]).trim().to_string();
        }
        String::new()
    }
}

/// Whether NVIDIA's DLSS runs on a card of this maker and name: an NVIDIA RTX (GTX, MX and older
/// have no DLSS).
pub(crate) fn dlss_card(vendor: u32, name: &str) -> bool {
    vendor == crate::nvheap::NVIDIA && name.split(|c: char| !c.is_ascii_alphanumeric()).any(|w| w == "RTX")
}

/// The screen HDR follows, as the engine picks it (every adapter's outputs: an HDR one first, then the
/// brightest): whether Windows has it in HDR, and its peak in nits as the engine takes it (1000 when
/// the screen tells 100 or less). `None` when no output is described.
#[cfg(windows)]
pub(crate) fn hdr_screen() -> Option<(bool, u32)> {
    use windows::Win32::Graphics::Dxgi::Common::DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020;
    use windows::Win32::Graphics::Dxgi::*;
    use windows_core::Interface;
    // SAFETY: plain DXGI calls on objects this function owns.
    unsafe {
        let factory = CreateDXGIFactory1::<IDXGIFactory1>().ok()?;
        let mut best: Option<(bool, f32)> = None;
        let mut a = 0u32;
        while let Ok(adapter) = factory.EnumAdapters1(a) {
            let mut o = 0u32;
            while let Ok(output) = adapter.EnumOutputs(o) {
                if let Ok(d) = output.cast::<IDXGIOutput6>().and_then(|x| x.GetDesc1()) {
                    let this = (d.ColorSpace == DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020, d.MaxLuminance);
                    let better = match best {
                        None => true,
                        Some((hdr, nits)) => (this.0 && !hdr) || (this.0 == hdr && this.1 > nits),
                    };
                    if better {
                        best = Some(this);
                    }
                }
                o += 1;
            }
            a += 1;
        }
        best.map(|(hdr, nits)| (hdr, if nits > 100.0 && nits.is_finite() { nits.round() as u32 } else { 1000 }))
    }
}

/// Windows' first preferred display language (`it-IT`), the one the F10 menu follows; '' when unknown.
#[cfg(windows)]
pub(crate) fn ui_language() -> String {
    use windows::Win32::Globalization::GetUserPreferredUILanguages;
    const MUI_LANGUAGE_NAME: u32 = 8;
    let (mut count, mut size) = (0u32, 0u32);
    // SAFETY: a null buffer asks the size; the second call fills a buffer of that many units.
    unsafe {
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut size).is_err() || size == 0 {
            return String::new();
        }
        let mut names = vec![0u16; size as usize];
        if GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, Some(windows_core::PWSTR(names.as_mut_ptr())), &mut size).is_err() {
            return String::new();
        }
        let end = names.iter().position(|&c| c == 0).unwrap_or(names.len());
        String::from_utf16_lossy(&names[..end])
    }
}

/// Windows' own locale (`it-IT`), the one the game's text follows; '' when unknown.
#[cfg(windows)]
pub(crate) fn locale() -> String {
    let mut buf = [0u16; 85];
    // SAFETY: the buffer is LOCALE_NAME_MAX_LENGTH units.
    let n = unsafe { windows::Win32::Globalization::GetUserDefaultLocaleName(&mut buf) };
    if n <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..(n as usize - 1)])
}

/// What controls.ini says of the car's camera and of keyboard driving, as the engine reads it
/// (`crates/hle-system/src/modules/gameinput/mouse.rs`): the first readable one of `candidates`;
/// each value as written, `None` when the file or the key is not there.
pub(crate) fn controls_values(candidates: &[std::path::PathBuf]) -> (Option<String>, Option<String>) {
    for p in candidates {
        let Ok(bytes) = std::fs::read(p) else { continue };
        let text = String::from_utf8_lossy(&bytes);
        let get = |key: &str| {
            text.lines()
                .map(|l| l.split([';', '#']).next().unwrap_or("").trim())
                .filter(|l| !l.starts_with('['))
                .filter_map(|l| l.split_once('='))
                .filter(|(k, _)| k.trim().eq_ignore_ascii_case(key))
                .map(|(_, v)| v.trim().to_owned())
                .next_back()
        };
        return (get("vehicle_auto_center"), get("keyboard_driving"));
    }
    (None, None)
}

/// `key = value` lines of a small ini (no sections), `#` and `;` lines left out.
pub(crate) fn key_values(text: &str) -> Vec<(String, String)> {
    text.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with(['#', ';', '[']))
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.trim().to_owned(), v.trim().trim_matches('"').to_owned()))
        .filter(|(k, _)| !k.is_empty())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_values_are_read_as_key_value_lines() {
        let v = key_values("# head
taa = 2

water_quality=high
[x]
");
        assert_eq!(v, vec![("taa".to_owned(), "2".to_owned()), ("water_quality".to_owned(), "high".to_owned())]);
    }

    #[test]
    fn controls_ini_values_are_read_from_the_first_file_there() {
        let dir = std::env::temp_dir().join(format!("hle-launcher-controls-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("controls.ini");
        std::fs::write(&file, "; keys\nvehicle_auto_center = auto ; pause\nKEYBOARD_DRIVING=1\n").unwrap();
        let missing = dir.join("none.ini");
        assert_eq!(controls_values(&[missing.clone(), file.clone()]), (Some("auto".into()), Some("1".into())));
        assert_eq!(controls_values(&[missing]), (None, None));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod dlss_card_tests {
    use super::dlss_card;

    /// NVIDIA's DLSS is offered to RTX cards only, whatever else the name says.
    #[test]
    fn only_nvidia_rtx_cards_take_dlss() {
        for name in ["NVIDIA GeForce RTX 3060", "NVIDIA GeForce RTX 4090 Laptop GPU", "NVIDIA RTX A2000", "Quadro RTX 4000", "NVIDIA TITAN RTX"] {
            assert!(dlss_card(0x10de, name), "{name}");
        }
        for name in ["NVIDIA GeForce GTX 1660 SUPER", "NVIDIA GeForce MX450", "NVIDIA GeForce GTX 1080 Ti", "NVIDIA GeForce RTXT", ""] {
            assert!(!dlss_card(0x10de, name), "{name}");
        }
        assert!(!dlss_card(0x1002, "AMD Radeon RX 7900 XTX"));
        assert!(!dlss_card(0x1002, "RTX"));
    }
}
