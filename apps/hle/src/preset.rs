//! The generic preset: the defaults this PC's hardware
//! calls for, by the rules hle's own guide gives, taken only where the
//! command line, the environment and the settings menu leave the choice
//! open. A preset for one PC's own parts is environment (a run script's
//! file), and wins over this.
//!
//! - The console the title sees (`--console`, the menu's `console`): Series X
//!   with 14 GiB of card memory or more (a 16 GB card reports a little under
//!   16,384 MiB), Series S below: the guide's "series-s for 8-12 GB of VRAM,
//!   series-x for 16 GB+" (README, quick start step 5, and its rows for
//!   `0x887A0005` and `WaterTarget: no host copy`).
//! - Warmed graphics pipelines kept resident (`HLE_KEEP_GRAPHICS_PIPELINES`,
//!   `keep_graphics_pipelines` under `[layer]`): on with 60 GiB of RAM or more
//!   (a 64 GB PC reports about 63.9), as the variable's row asks ("only with
//!   64 GB or more of installed system RAM").
//!
//! What hle already sets from the hardware itself is left to it: the
//! pipeline workers (processors, memory, the AMD cap), the cores the title's
//! threads run on (`HLE_CORES`: V-Cache and hybrid parts), the upscaler
//! (DLSS where ready, else FSR), the AMD translation fixes.
//! `HLE_PRESET=off`: no preset (Series X, nothing kept resident), as hle
//! alone does.

use std::sync::OnceLock;

use crate::Console;

/// Card memory from which the title sees a Series X, in MiB.
const SERIES_X_CARD_MB: u64 = 14 * 1024;

/// RAM from which warmed graphics pipelines are kept resident, in GiB.
const KEEP_PIPELINES_RAM_GIB: u64 = 60;

/// What the scan found.
struct Scan {
    card: Option<hle_gpu::cardscan::Card>,
    ram_gib: Option<u64>,
    processors: usize,
}

/// Whether the preset is on (`HLE_PRESET`, anything but `off`/`0`).
fn on() -> bool {
    preset_on(std::env::var("HLE_PRESET").ok().as_deref())
}

fn preset_on(value: Option<&str>) -> bool {
    !matches!(
        value.map(|v| v.trim().to_ascii_lowercase()).as_deref(),
        Some("off" | "0" | "false" | "no")
    )
}

/// The scan, made once, with its line.
fn scan() -> &'static Scan {
    static SCAN: OnceLock<Scan> = OnceLock::new();
    SCAN.get_or_init(|| {
        let scan = Scan {
            card: hle_gpu::cardscan::first_card(),
            ram_gib: ram_gib(),
            processors: std::thread::available_parallelism().map_or(0, |n| n.get()),
        };
        let card = scan.card.as_ref().map_or_else(
            || "no card described".to_owned(),
            |c| {
                format!(
                    "{} ({} {:#06x}:{:#06x}), {} MiB of its own",
                    c.name,
                    c.vendor_name(),
                    c.vendor,
                    c.device,
                    c.memory_mb
                )
            },
        );
        let ram = scan
            .ram_gib
            .map_or_else(|| "RAM not told".to_owned(), |g| format!("{g} GiB of RAM"));
        println!(
            "preset         hardware: {card}; {ram}; {} processors",
            scan.processors
        );
        scan
    })
}

/// The console for the title where neither the command line nor the menu
/// chose one.
pub fn console() -> Console {
    if !on() {
        return Console::SeriesX;
    }
    let card_mb = scan().card.as_ref().map(|c| c.memory_mb);
    let console = console_for(card_mb);
    println!(
        "preset         console {} by the card's memory (Series X from {} MiB; HLE_PRESET=off: Series X)",
        match console {
            Console::SeriesX => "series-x",
            Console::SeriesS => "series-s",
        },
        SERIES_X_CARD_MB
    );
    console
}

fn console_for(card_mb: Option<u64>) -> Console {
    match card_mb {
        Some(mb) if mb > 0 && mb < SERIES_X_CARD_MB => Console::SeriesS,
        _ => Console::SeriesX,
    }
}

/// Whether warmed graphics pipelines stay resident where neither the
/// environment nor `settings.ini` said.
pub fn keep_pipelines() -> bool {
    if !on() {
        return false;
    }
    let keep = keep_for(scan().ram_gib);
    println!(
        "preset         warmed graphics pipelines {} by the RAM (from {} GiB)",
        if keep { "kept resident" } else { "not kept" },
        KEEP_PIPELINES_RAM_GIB
    );
    keep
}

fn keep_for(ram_gib: Option<u64>) -> bool {
    ram_gib.is_some_and(|g| g >= KEEP_PIPELINES_RAM_GIB)
}

/// Installed physical RAM in GiB, rounded down.
fn ram_gib() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: a plain struct of numbers, all zeros valid.
    let mut mem: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: `dwLength` is the struct's size.
    (unsafe { GlobalMemoryStatusEx(&mut mem) } != 0 && mem.ullTotalPhys > 0)
        .then_some(mem.ullTotalPhys >> 30)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn console_by_card_memory() {
        // 8, 10 and 12 GB cards: Series S; 16, 20 and 24 GB: Series X.
        for mb in [8176, 10_224, 12_272] {
            assert!(matches!(console_for(Some(mb)), Console::SeriesS), "{mb}");
        }
        for mb in [16_368, 20_464, 24_560] {
            assert!(matches!(console_for(Some(mb)), Console::SeriesX), "{mb}");
        }
        // No card described, or one with no memory of its own told: as hle alone.
        assert!(matches!(console_for(None), Console::SeriesX));
        assert!(matches!(console_for(Some(0)), Console::SeriesX));
    }

    #[test]
    fn pipelines_kept_from_64_gb() {
        assert!(!keep_for(None));
        assert!(!keep_for(Some(31)));
        assert!(!keep_for(Some(47)));
        assert!(keep_for(Some(63)));
        assert!(keep_for(Some(127)));
    }

    #[test]
    fn preset_switch() {
        assert!(preset_on(None));
        assert!(preset_on(Some("auto")));
        assert!(!preset_on(Some("off")));
        assert!(!preset_on(Some(" 0 ")));
        assert!(!preset_on(Some("OFF")));
    }
}
