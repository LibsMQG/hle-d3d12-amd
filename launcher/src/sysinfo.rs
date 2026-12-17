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

/// A card's family by its maker and DXGI name, and whether it has ray tracing in hardware: what the
/// presets and the vendor-only rows go by. `RDNA 3`, `RTX 30`, `GTX 16`, `Radeon iGPU`, ...; '' when the
/// name says nothing known.
pub(crate) fn card_family(vendor: u32, name: &str) -> (&'static str, bool) {
    let words: Vec<String> = name.split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_ascii_uppercase).collect();
    // The number after a word (`RX`, `RTX`, `GTX`): `9070`, `580`, `3060`.
    let after = |w: &str| {
        words.iter().position(|x| x == w).and_then(|i| words.get(i + 1)).and_then(|n| {
            let d: String = n.chars().take_while(char::is_ascii_digit).collect();
            (!d.is_empty()).then(|| (d.parse::<u32>().unwrap_or(0), d.len()))
        })
    };
    match vendor {
        0x1002 => match after("RX") {
            Some((n, 4)) if n >= 9000 => ("RDNA 4", true),
            Some((n, 4)) if n >= 7000 => ("RDNA 3", true),
            Some((n, 4)) if n >= 6000 => ("RDNA 2", true),
            Some((n, 4)) if n >= 5000 => ("RDNA 1", false),
            Some((_, 3)) => ("GCN", false),
            _ if words.iter().any(|w| w == "VEGA") => ("GCN", false),
            _ if words.iter().any(|w| w == "RADEON") => ("Radeon iGPU", false),
            _ => ("", false),
        },
        crate::nvheap::NVIDIA => {
            // Quadro RTX 4000 and the like are Turing whatever their number.
            if words.iter().any(|w| w == "QUADRO") && dlss_card(vendor, name) {
                return ("RTX", true);
            }
            if let Some((n, 4)) = after("RTX") {
                return match n / 1000 {
                    5 => ("RTX 50", true),
                    4 => ("RTX 40", true),
                    3 => ("RTX 30", true),
                    _ => ("RTX 20", true),
                };
            }
            if dlss_card(vendor, name) {
                return ("RTX", true);
            }
            match after("GTX") {
                Some((n, 4)) if n / 100 == 16 => ("GTX 16", false),
                Some(_) => ("GTX", false),
                None => ("", false),
            }
        }
        0x8086 if words.iter().any(|w| w == "ARC") => ("Intel Arc", true),
        0x8086 => ("Intel iGPU", false),
        _ => ("", false),
    }
}

/// The processor: its name (CPUID's brand string), its cores and threads, its largest level-3 cache in
/// MiB (96 and more is AMD's 3D V-Cache), and how many level-3 caches it has (AMD's CCDs).
#[derive(Debug, Default, Clone, PartialEq)]
pub(crate) struct Cpu {
    pub name: String,
    pub cores: u32,
    pub threads: u32,
    pub l3_mb: u32,
    pub l3_count: u32,
}

impl Cpu {
    /// AMD's 3D V-Cache: by the name, or by a level-3 cache of 96 MiB and more.
    pub fn x3d(&self) -> bool {
        self.name.to_ascii_uppercase().contains("X3D") || self.l3_mb >= 96
    }
}

#[cfg(windows)]
pub(crate) fn cpu() -> Cpu {
    use windows::Win32::System::SystemInformation::{GetLogicalProcessorInformationEx, RelationAll};
    let mut c = Cpu { name: cpu_brand(), threads: std::thread::available_parallelism().map_or(0, |n| n.get() as u32), ..Cpu::default() };
    let mut len = 0u32;
    // SAFETY: a size question first, then a buffer of that many bytes, read entry by entry within it.
    unsafe {
        let _ = GetLogicalProcessorInformationEx(RelationAll, None, &mut len);
        if len == 0 {
            return c;
        }
        let mut buf = vec![0u8; len as usize];
        if GetLogicalProcessorInformationEx(RelationAll, Some(buf.as_mut_ptr().cast()), &mut len).is_err() {
            return c;
        }
        let at = |o: usize| u32::from_le_bytes(buf[o..o + 4].try_into().unwrap_or_default());
        let mut o = 0usize;
        while o + 8 <= len as usize {
            let (kind, size) = (at(o), at(o + 4) as usize);
            if size == 0 || o + size > len as usize {
                break;
            }
            match kind {
                0 => c.cores += 1,
                // CACHE_RELATIONSHIP: Level at 8, CacheSize at 12.
                2 if size >= 16 && buf[o + 8] == 3 => {
                    c.l3_count += 1;
                    c.l3_mb = c.l3_mb.max(at(o + 12) >> 20);
                }
                _ => {}
            }
            o += size;
        }
    }
    c
}

/// CPUID's brand string (`AMD Ryzen 9 5900X 12-Core Processor`), trimmed; '' off x86.
fn cpu_brand() -> String {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        // CPUID is on every x86-64 processor; the leaves are asked only when the processor has them.
        let max = __cpuid(0x8000_0000).eax;
        if max < 0x8000_0004 {
            return String::new();
        }
        let mut b = Vec::with_capacity(48);
        for leaf in 0x8000_0002u32..=0x8000_0004 {
            let r = __cpuid(leaf);
            for v in [r.eax, r.ebx, r.ecx, r.edx] {
                b.extend_from_slice(&v.to_le_bytes());
            }
        }
        let s = String::from_utf8_lossy(&b).trim_matches(char::from(0)).to_string();
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    #[cfg(not(target_arch = "x86_64"))]
    String::new()
}

/// The RAM Windows sees, in MiB.
#[cfg(windows)]
pub(crate) fn ram_mb() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: the struct is the size it says.
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return 0;
    }
    m.ullTotalPhys >> 20
}

/// Windows' main screen now: its width, height and refresh rate in Hz; zeros when not read.
#[cfg(windows)]
pub(crate) fn main_display() -> (u32, u32, u32) {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    let mut d = DEVMODEW { dmSize: size_of::<DEVMODEW>() as u16, ..Default::default() };
    // SAFETY: the struct is the size it says; no device name means the main screen.
    if !unsafe { EnumDisplaySettingsW(windows_core::PCWSTR::null(), ENUM_CURRENT_SETTINGS, &mut d) }.as_bool() {
        return (0, 0, 0);
    }
    (d.dmPelsWidth, d.dmPelsHeight, if d.dmDisplayFrequency > 1 { d.dmDisplayFrequency } else { 0 })
}

/// A fixed disk: its root (`C:\`), what it is (`nvme`, `ssd`, `hdd`, '' when not told), and its free and
/// whole size in GiB.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Disk {
    pub root: String,
    pub kind: &'static str,
    pub free_gb: u64,
    pub total_gb: u64,
}

/// What a disk is, from its bus (`STORAGE_BUS_TYPE`) and whether it seeks: NVMe, another SSD, or a disk
/// that turns.
pub(crate) fn disk_kind(bus: Option<u32>, seeks: Option<bool>) -> &'static str {
    match (bus, seeks) {
        (Some(17), _) => "nvme",
        (_, Some(true)) => "hdd",
        (_, Some(false)) => "ssd",
        _ => "",
    }
}

/// The fixed disks with a letter, read without administrator rights.
#[cfg(windows)]
pub(crate) fn disks() -> Vec<Disk> {
    use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDriveStringsW};
    let mut buf = [0u16; 512];
    // SAFETY: the buffer is the length passed.
    let n = unsafe { GetLogicalDriveStringsW(Some(&mut buf)) } as usize;
    let mut out = Vec::new();
    for root in buf[..n.min(buf.len())].split(|&c| c == 0).filter(|r| !r.is_empty()) {
        let mut z = root.to_vec();
        z.push(0);
        let p = windows_core::PCWSTR(z.as_ptr());
        // SAFETY: a NUL-ended root path. 3 = DRIVE_FIXED.
        if unsafe { GetDriveTypeW(p) } != 3 {
            continue;
        }
        let (mut free, mut total) = (0u64, 0u64);
        // SAFETY: as above; the two counts are this function's.
        if unsafe { GetDiskFreeSpaceExW(p, Some(&mut free), Some(&mut total), None) }.is_err() {
            continue;
        }
        let root = String::from_utf16_lossy(root);
        let letter = root.trim_end_matches('\\').to_string();
        let (bus, seeks) = disk_bus(&letter);
        out.push(Disk { root, kind: disk_kind(bus, seeks), free_gb: free >> 30, total_gb: total >> 30 });
    }
    out
}

/// The disk's bus type and whether it seeks, as `IOCTL_STORAGE_QUERY_PROPERTY` tells them on `\\.\C:`
/// opened with no rights (enough for these two).
#[cfg(windows)]
fn disk_bus(letter: &str) -> (Option<u32>, Option<bool>) {
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows::Win32::System::IO::DeviceIoControl;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    let path: Vec<u16> = format!(r"\\.\{letter}").encode_utf16().chain(Some(0)).collect();
    // SAFETY: a NUL-ended path; the handle is closed below.
    let Ok(h) = (unsafe {
        CreateFileW(windows_core::PCWSTR(path.as_ptr()), 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None)
    }) else {
        return (None, None);
    };
    // STORAGE_PROPERTY_QUERY { PropertyId, QueryType = PropertyStandardQuery, AdditionalParameters }.
    let ask = |property: u32, out: &mut [u8]| -> bool {
        let q: [u32; 3] = [property, 0, 0];
        let mut got = 0u32;
        // SAFETY: both buffers live through the call and are the sizes passed.
        unsafe {
            DeviceIoControl(h, IOCTL_STORAGE_QUERY_PROPERTY, Some(q.as_ptr().cast()), 12, Some(out.as_mut_ptr().cast()), out.len() as u32, Some(&mut got), None)
        }
        .is_ok()
    };
    // StorageDeviceProperty: STORAGE_DEVICE_DESCRIPTOR's BusType at 28.
    let mut dev = [0u8; 1024];
    let bus = ask(0, &mut dev).then(|| u32::from_le_bytes(dev[28..32].try_into().unwrap_or_default()));
    // StorageDeviceSeekPenaltyProperty: DEVICE_SEEK_PENALTY_DESCRIPTOR's IncursSeekPenalty at 8.
    let mut seek = [0u8; 12];
    let seeks = ask(7, &mut seek).then(|| seek[8] != 0);
    // SAFETY: the handle CreateFileW gave.
    let _ = unsafe { CloseHandle(h) };
    (bus, seeks)
}

/// Where each part of a PC falls, as the presets read it: `low`, `mid` or `high` ('' when not known).
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Tiers {
    pub gpu: &'static str,
    pub cpu: &'static str,
    pub ram: &'static str,
    pub screen: &'static str,
    pub disk: &'static str,
}

/// The tiers (PIANO-RIORDINO-LAUNCHER section 4d): the card by ray tracing and its own memory (high from
/// 14 GiB, where the engine's World detail goes High), the processor by cores (3D V-Cache counts as
/// high), the RAM by size, the screen by refresh rate, the game's disk by kind.
pub(crate) fn tiers(card_mb: u64, rt: bool, cpu: &Cpu, ram_mb: u64, hz: u32, game_disk: &str) -> Tiers {
    let gpu = match card_mb {
        0 => "",
        m if !rt || m < 7 * 1024 => "low",
        m if m < 14 * 1024 => "mid",
        _ => "high",
    };
    let cpu_t = match cpu.cores {
        0 => "",
        _ if cpu.x3d() || cpu.cores >= 12 => "high",
        c if c >= 8 => "mid",
        _ => "low",
    };
    let ram = match ram_mb {
        0 => "",
        m if m >= 60 * 1024 => "high",
        m if m >= 30 * 1024 => "mid",
        _ => "low",
    };
    let screen = match hz {
        0 => "",
        h if h >= 160 => "high",
        h if h >= 100 => "mid",
        _ => "low",
    };
    let disk = match game_disk {
        "nvme" => "high",
        "ssd" => "mid",
        "hdd" => "low",
        _ => "",
    };
    Tiers { gpu, cpu: cpu_t, ram, screen, disk }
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

#[cfg(test)]
mod family_tests {
    use super::*;

    #[test]
    fn families_by_maker_and_name() {
        let amd = |n| card_family(0x1002, n);
        assert_eq!(amd("AMD Radeon RX 7900 XTX"), ("RDNA 3", true));
        assert_eq!(amd("AMD Radeon RX 9070 XT"), ("RDNA 4", true));
        assert_eq!(amd("AMD Radeon RX 6700 XT"), ("RDNA 2", true));
        assert_eq!(amd("AMD Radeon RX 5700 XT"), ("RDNA 1", false));
        assert_eq!(amd("Radeon RX 580 Series"), ("GCN", false));
        assert_eq!(amd("Radeon RX Vega 56"), ("GCN", false));
        assert_eq!(amd("AMD Radeon(TM) Graphics"), ("Radeon iGPU", false));
        let nv = |n| card_family(0x10de, n);
        assert_eq!(nv("NVIDIA GeForce RTX 3060"), ("RTX 30", true));
        assert_eq!(nv("NVIDIA GeForce RTX 4090 Laptop GPU"), ("RTX 40", true));
        assert_eq!(nv("NVIDIA GeForce RTX 5070 Ti"), ("RTX 50", true));
        assert_eq!(nv("NVIDIA GeForce RTX 2060 SUPER"), ("RTX 20", true));
        assert_eq!(nv("NVIDIA TITAN RTX"), ("RTX", true));
        assert_eq!(nv("Quadro RTX 4000"), ("RTX", true));
        assert_eq!(nv("NVIDIA RTX A2000"), ("RTX", true));
        assert_eq!(nv("NVIDIA GeForce GTX 1660 SUPER"), ("GTX 16", false));
        assert_eq!(nv("NVIDIA GeForce GTX 1080 Ti"), ("GTX", false));
        assert_eq!(card_family(0x8086, "Intel(R) Arc(TM) A770 Graphics"), ("Intel Arc", true));
        assert_eq!(card_family(0x8086, "Intel(R) UHD Graphics 770"), ("Intel iGPU", false));
        assert_eq!(card_family(0, ""), ("", false));
    }

    #[test]
    fn tiers_of_the_two_pcs_we_know() {
        // The 7900 XTX + 5900X + 32 GB at 165 Hz on NVMe; the tester's RTX 3060 + 5600X + 16 GB at 60 Hz.
        let r9 = Cpu { name: "AMD Ryzen 9 5900X 12-Core Processor".into(), cores: 12, threads: 24, l3_mb: 32, l3_count: 2 };
        assert_eq!(tiers(24 * 1024, true, &r9, 32 * 1024, 165, "nvme"), Tiers { gpu: "high", cpu: "high", ram: "mid", screen: "high", disk: "high" });
        let r5 = Cpu { name: "AMD Ryzen 5 5600X 6-Core Processor".into(), cores: 6, threads: 12, l3_mb: 32, l3_count: 1 };
        assert_eq!(tiers(12 * 1024, true, &r5, 16 * 1024, 60, "ssd"), Tiers { gpu: "mid", cpu: "low", ram: "low", screen: "low", disk: "mid" });
    }

    #[test]
    fn tiers_edges() {
        let x3d = Cpu { name: "AMD Ryzen 7 7800X3D 8-Core Processor".into(), cores: 8, threads: 16, l3_mb: 96, l3_count: 1 };
        assert!(x3d.x3d());
        assert_eq!(tiers(8 * 1024, true, &x3d, 64 * 1024, 144, "hdd").cpu, "high");
        let eight = Cpu { cores: 8, ..Cpu::default() };
        let t = tiers(8 * 1024, false, &eight, 64 * 1024, 144, "hdd");
        assert_eq!((t.gpu, t.cpu, t.ram, t.screen, t.disk), ("low", "mid", "high", "mid", "low"));
        assert_eq!(tiers(16 * 1024, true, &eight, 0, 0, "").gpu, "high");
        assert_eq!(tiers(0, true, &Cpu::default(), 0, 0, ""), Tiers { gpu: "", cpu: "", ram: "", screen: "", disk: "" });
    }

    #[test]
    fn disk_kinds() {
        assert_eq!(disk_kind(Some(17), Some(false)), "nvme");
        assert_eq!(disk_kind(Some(11), Some(false)), "ssd");
        assert_eq!(disk_kind(Some(11), Some(true)), "hdd");
        assert_eq!(disk_kind(None, None), "");
    }
}

#[cfg(all(test, windows))]
mod this_pc {
    /// What this PC reads as, to look at by hand: `cargo test --release -- --ignored --nocapture this_pc`.
    #[test]
    #[ignore]
    fn print_this_pc() {
        let (vendor, mb) = super::card();
        let name = super::card_name();
        let cpu = super::cpu();
        let (w, h, hz) = super::main_display();
        let disks = super::disks();
        println!("card {vendor:#x} {name} {mb} MiB {:?}", super::card_family(vendor, &name));
        println!("cpu {cpu:?} x3d {}", cpu.x3d());
        println!("ram {} MiB, screen {w}x{h} {hz} Hz", super::ram_mb());
        println!("disks {disks:?}");
        let game = disks.first().map_or("", |d| d.kind);
        println!("{:?}", super::tiers(mb, super::card_family(vendor, &name).1, &cpu, super::ram_mb(), hz, game));
    }
}
