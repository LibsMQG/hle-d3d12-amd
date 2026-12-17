//! The graphics driver's shader cache for the engine, read ahead while the window waits on Home.
//!
//! AMD's driver keeps what it compiled for a program in `%LOCALAPPDATA%\AMD\DxcCache`, in files named
//! `<program>.<...>.parc`, where `<program>` is the FNV-1a hash (32 bits, hexadecimal, no leading
//! zeros) of the program's file name in UTF-16, as written on disk (`hle.exe` -> `8b9f9c52`,
//! `msedgewebview2.exe` -> `4cf77fb1`). It opens them inside `D3D12CreateDevice`; after a long pause
//! Windows has dropped them from its file cache and the first start waits for the disk (about 50 s
//! for 13 GB on this project's PC). Read here first, at low I/O priority and kept at normal memory
//! priority, they are in Windows' file cache when Start is pressed.
//!
//! System › Shaders and caches, "Driver cache preload" (`DriverCache`): `part` (the default) reads a part, the
//! smallest files whole and then the start of the largest, up to `PART_BYTES`, and the driver reads
//! the rest in game; `warm` reads all of them, as far as the free RAM goes; `cold` reads nothing,
//! all in game as before. `HLE_DRIVER_CACHE_WARM=0` in Extra settings (or in Windows) is `cold`.
//! Only reads: nothing is written, changed or removed there. Stops at Start (or preload) without a
//! word; nothing when hle.exe runs, when there is no such folder (no AMD driver) or no file of it.
//! One line in `logs\driver-cache-warm.txt`, only with `HLE_LOG_REPORTS=1` in Extra settings.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Instant;

/// The engine's program, as the driver sees it.
pub(crate) const ENGINE_EXE: &str = "hle.exe";
/// What `part` reads at most.
pub(crate) const PART_BYTES: u64 = 4 << 30;
/// Read at a time.
const CHUNK: usize = 8 << 20;
/// RAM left to everything else: at least this, and at least an eighth of the PC's.
const KEEP_FREE: u64 = 4 << 30;

/// Set by Start: the reading ends at its next chunk.
static STOP: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Mode {
    /// A part in the launcher, the rest in game.
    Part,
    /// All of it (or as much as the RAM takes) in the launcher.
    Warm,
    /// Nothing in the launcher: all in game.
    Cold,
}

impl Mode {
    fn name(self) -> &'static str {
        match self {
            Mode::Part => "part",
            Mode::Warm => "warm",
            Mode::Cold => "cold",
        }
    }
}

/// One `NAME=value` of Extra settings (`A=1;B=2`): the last that names it.
fn more_value<'a>(more: &'a str, name: &str) -> Option<&'a str> {
    more.split(';').filter_map(|p| p.split_once('=')).filter(|(k, _)| k.trim().eq_ignore_ascii_case(name)).map(|(_, v)| v.trim()).next_back()
}

/// What the choices say: `choice` is `DriverCache`, `more` the Extra settings, `env` the variable
/// set in Windows.
pub(crate) fn mode(choice: &str, more: &str, env: Option<&str>) -> Mode {
    if more_value(more, "HLE_DRIVER_CACHE_WARM").or(env).map(str::trim) == Some("0") {
        return Mode::Cold;
    }
    match choice.trim().to_ascii_lowercase().as_str() {
        "warm" => Mode::Warm,
        "cold" => Mode::Cold,
        _ => Mode::Part,
    }
}

/// Whether Extra settings ask for the line (`HLE_LOG_REPORTS=1`).
pub(crate) fn reports_on(more: &str) -> bool {
    more_value(more, "HLE_LOG_REPORTS").is_some_and(|v| v != "0" && !v.is_empty())
}

/// The driver's name for a program's files: FNV-1a of its file name in UTF-16 (little-endian).
pub(crate) fn program_hash(exe_name: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for unit in exe_name.encode_utf16() {
        for byte in unit.to_le_bytes() {
            h = (h ^ u32::from(byte)).wrapping_mul(0x0100_0193);
        }
    }
    format!("{h:x}")
}

/// The prefixes the engine's files may have: its name as written, and in small letters (a copy
/// renamed by hand).
pub(crate) fn prefixes(exe_name: &str) -> Vec<String> {
    let mut v = vec![program_hash(exe_name)];
    let low = program_hash(&exe_name.to_lowercase());
    if !v.contains(&low) {
        v.push(low);
    }
    v
}

/// The engine's files in `dir`, each with how much of it to read (from its start), smallest first,
/// up to `budget` in all; and the size of them all.
pub(crate) fn plan(dir: &Path, prefixes: &[String], budget: u64) -> (Vec<(PathBuf, u64)>, u64) {
    let mut files: Vec<(PathBuf, u64)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let (first, _) = name.split_once('.')?;
            let meta = e.metadata().ok()?;
            (meta.is_file() && prefixes.iter().any(|p| p == first)).then(|| (e.path(), meta.len()))
        })
        .collect();
    files.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    let all = files.iter().map(|f| f.1).sum();
    let mut left = budget;
    let mut out = Vec::new();
    for (path, len) in files {
        if left == 0 {
            break;
        }
        let take = len.min(left);
        if take > 0 {
            out.push((path, take));
            left -= take;
        }
    }
    (out, all)
}

/// The RAM there is to read into: free and standby, less what is left to everything else.
fn room() -> u64 {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: a structure of ours, of the size given.
    if unsafe { GlobalMemoryStatusEx(&mut m) }.is_err() {
        return 0;
    }
    m.ullAvailPhys.saturating_sub(KEEP_FREE.max(m.ullTotalPhys / 8))
}

/// This thread at background I/O priority, with its pages kept at normal memory priority (background
/// mode lowers it too, and pages read at a low one are the first Windows gives away).
fn quiet_thread() {
    use windows::Win32::System::Threading::{
        GetCurrentThread, MEMORY_PRIORITY_INFORMATION, MEMORY_PRIORITY_NORMAL, SetThreadInformation, SetThreadPriority,
        THREAD_MODE_BACKGROUND_BEGIN, ThreadMemoryPriority,
    };
    // SAFETY: this thread's own priorities, with a structure of ours of the size given.
    unsafe {
        let me = GetCurrentThread();
        let _ = SetThreadPriority(me, THREAD_MODE_BACKGROUND_BEGIN);
        let normal = MEMORY_PRIORITY_INFORMATION { MemoryPriority: MEMORY_PRIORITY_NORMAL };
        let _ = SetThreadInformation(
            me,
            ThreadMemoryPriority,
            (&raw const normal).cast(),
            size_of::<MEMORY_PRIORITY_INFORMATION>() as u32,
        );
    }
}

/// Start (or preload) pressed: the reading ends.
pub(crate) fn stop() {
    STOP.store(true, Ordering::Release);
}

/// Reads the engine's files of the driver's cache on a thread of its own. `choice` and `more` are the
/// start's `DriverCache` and Extra settings; `hle_runs` whether hle.exe runs now; `local` is
/// `%LOCALAPPDATA%`, `logs` the logs folder; `stamp` the local time for the line.
pub(crate) fn start(choice: String, more: String, hle_runs: bool, local: PathBuf, logs: PathBuf, stamp: String) {
    let env = std::env::var("HLE_DRIVER_CACHE_WARM").ok();
    let mode = mode(&choice, &more, env.as_deref());
    let report = reports_on(&more);
    thread::spawn(move || {
        let said = warm(mode, hle_runs, &local.join("AMD").join("DxcCache"));
        if report {
            let _ = std::fs::create_dir_all(&logs);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(logs.join("driver-cache-warm.txt")) {
                let _ = writeln!(f, "{stamp} driver cache warm ({}): {said}", mode.name());
            }
        }
    });
}

/// The reading itself; what happened, for the line.
fn warm(mode: Mode, hle_runs: bool, dir: &Path) -> String {
    if mode == Mode::Cold {
        return "off (all in game)".into();
    }
    if hle_runs {
        return "skipped: hle.exe runs".into();
    }
    if !dir.is_dir() {
        return format!("skipped: no {}", dir.display());
    }
    let room = room();
    let budget = match mode {
        Mode::Part => PART_BYTES,
        _ => u64::MAX,
    }
    .min(room);
    let names = prefixes(ENGINE_EXE);
    let (pieces, all) = plan(dir, &names, budget);
    if all == 0 {
        return format!("skipped: no file of {ENGINE_EXE} (prefix {})", names.join("/"));
    }
    quiet_thread();
    let began = Instant::now();
    let mut buf = vec![0u8; CHUNK];
    let mut read = 0u64;
    let mut stopped = false;
    'files: for (path, take) in &pieces {
        let Ok(mut f) = File::open(path) else { continue };
        let mut left = *take;
        while left > 0 {
            if STOP.load(Ordering::Acquire) {
                stopped = true;
                break 'files;
            }
            let want = left.min(CHUNK as u64) as usize;
            match f.read(&mut buf[..want]) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    read += n as u64;
                    left -= n as u64;
                }
            }
        }
    }
    let mb = |b: u64| b / (1 << 20);
    format!(
        "read {} of {} MB in {:.1} s, {} files of {ENGINE_EXE} (prefix {}), RAM room {} MB{}",
        mb(read),
        mb(all),
        began.elapsed().as_secs_f64(),
        pieces.len(),
        names.join("/"),
        mb(room),
        if stopped { ", stopped by Start" } else { "" }
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engine_name_hashes_as_the_driver_names_it() {
        // Names seen in %LOCALAPPDATA%\AMD\DxcCache on the project's PC.
        assert_eq!(program_hash("hle.exe"), "8b9f9c52");
        assert_eq!(program_hash("msedgewebview2.exe"), "4cf77fb1");
        assert_eq!(program_hash("Claude.exe"), "fd287559");
        // No leading zero, as the driver writes it.
        assert_eq!(program_hash("claude.exe"), "87be4b9");
        assert_eq!(prefixes("hle.exe"), vec!["8b9f9c52".to_string()]);
        assert_eq!(prefixes("HLE.exe").len(), 2);
    }

    #[test]
    fn the_choice_and_the_switch() {
        assert_eq!(mode("", "", None), Mode::Part);
        assert_eq!(mode("warm", "", None), Mode::Warm);
        assert_eq!(mode("Cold", "", None), Mode::Cold);
        assert_eq!(mode("warm", "A=1;HLE_DRIVER_CACHE_WARM=0", None), Mode::Cold);
        assert_eq!(mode("warm", "", Some("0")), Mode::Cold);
        assert_eq!(mode("warm", "HLE_DRIVER_CACHE_WARM=1", Some("0")), Mode::Warm);
        assert!(reports_on("X=2; HLE_LOG_REPORTS=1"));
        assert!(!reports_on("HLE_LOG_REPORTS=0"));
        assert!(!reports_on(""));
    }

    #[test]
    fn the_plan_takes_small_files_whole_then_the_start_of_large_ones() {
        let dir = std::env::temp_dir().join(format!("hle-drivercache-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let put = |name: &str, len: usize| std::fs::write(dir.join(name), vec![7u8; len]).unwrap();
        put("8b9f9c52.809a3a72.71efbc0e.14e5ca64.0.parc", 900);
        put("8b9f9c52.809a3a72.71efbc0e.14e5ca64.1.parc", 100);
        put("8b9f9c52.809a3a72.a4a986a3.14e5ca64.0.parc", 300);
        put("4cf77fb1.809a3a72.0.parc", 5000);
        let p = prefixes("hle.exe");
        let (pieces, all) = plan(&dir, &p, 600);
        assert_eq!(all, 1300);
        let takes: Vec<u64> = pieces.iter().map(|x| x.1).collect();
        assert_eq!(takes, vec![100, 300, 200]);
        let (pieces, _) = plan(&dir, &p, u64::MAX);
        assert_eq!(pieces.iter().map(|x| x.1).sum::<u64>(), 1300);
        // Nothing of the engine: nothing to read.
        let (pieces, all) = plan(&dir, &prefixes("other.exe"), u64::MAX);
        assert!(pieces.is_empty() && all == 0);
        // Reading: all of a plan, then nothing once stopped.
        assert!(warm(Mode::Warm, false, &dir).contains("files of hle.exe"));
        assert_eq!(warm(Mode::Cold, false, &dir), "off (all in game)");
        assert_eq!(warm(Mode::Part, true, &dir), "skipped: hle.exe runs");
        assert!(warm(Mode::Part, false, &dir.join("none")).starts_with("skipped: no "));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
