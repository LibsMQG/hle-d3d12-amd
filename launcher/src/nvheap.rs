//! NVIDIA's shader heap for the engine, from the launcher.
//!
//! NVIDIA's driver keeps what it compiled for a program in a heap of 512 MiB by default. The game
//! loads over two thousand pipelines as it enters the world; with the heap full the driver removes
//! the device and the game closes (`0x887A0005`). `hle.exe nv-profile` reads the driver's setting
//! for hle.exe and, as an administrator, writes it (`apps/hle/src/nvprofile.rs`). Here the launcher
//! asks it: the reading with no window and no question, the writing through Windows' own
//! administrator question (the `runas` verb), answered by the user. Nothing is asked of a PC whose
//! first card is not NVIDIA's.
//!
//! The same click gives hle.exe's profile a shader disk cache of its own (`%LOCALAPPDATA%\hle\nv-dxcache`,
//! [`CACHE_MB`] at most), so other programs' shaders do not push the game's out of the driver's shared
//! one. `HLE_NV_DXCACHE=0` (More, or Windows) leaves the cache as the driver has it.

use std::path::{Path, PathBuf};

/// NVIDIA's vendor id, as DXGI gives it.
pub(crate) const NVIDIA: u32 = 0x10de;
/// From here up the engine's own advisor says nothing (`apps/hle/src/advisor.rs`).
pub(crate) const ENOUGH_MB: u32 = 1024;
/// Exit code of [`change`] when the administrator question was answered No.
const ERROR_CANCELLED: u32 = 1223;
/// The cap of hle.exe's own shader disk cache, MiB: the game's tens of thousands of pipelines fit,
/// and the driver drops nothing of them. A cap, not space taken.
pub(crate) const CACHE_MB: u32 = 16384;

/// The folder of hle.exe's own shader disk cache, under `local` (`%LOCALAPPDATA%`): kept across the
/// launcher's updates, outside every copy of the repository.
pub(crate) fn cache_dir(local: &Path) -> PathBuf {
    local.join("hle").join("nv-dxcache")
}

/// Whether Set it gives hle.exe its own shader disk cache: yes, unless `HLE_NV_DXCACHE` is `0`
/// (`more`, the Extra settings, before `env`, the variable set in Windows).
pub(crate) fn cache_on(more: &str, env: Option<&str>) -> bool {
    let named = more
        .split(';')
        .filter_map(|p| p.split_once('='))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("HLE_NV_DXCACHE"))
        .map(|(_, v)| v.trim())
        .next_back()
        .or(env.map(str::trim));
    !matches!(named.map(str::to_ascii_lowercase).as_deref(), Some("0" | "off" | "false" | "no"))
}

/// What `hle.exe nv-profile` is given to set the heap of `mb` and, with `cache`, that folder and
/// [`CACHE_MB`] as its own shader disk cache.
pub(crate) fn set_args(mb: u32, cache: Option<&Path>) -> String {
    match cache {
        Some(dir) => format!("--mb {mb} --dxcache-dir \"{}\" --dxcache-mb {CACHE_MB}", dir.display()),
        None => format!("--mb {mb}"),
    }
}

/// What the driver has for hle.exe: the shader heap (`None`: its own 512 MiB), the shader disk
/// cache's folder (`None`: the shared one) and cap (`None`: the global one), MiB.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Read {
    pub(crate) mb: Option<u32>,
    pub(crate) cache_dir: Option<String>,
    pub(crate) cache_mb: Option<u32>,
}

/// The shader disk cache on `hle.exe nv-profile`'s line for hle.exe: its folder and its cap.
pub(crate) fn read_cache(out: &str) -> (Option<String>, Option<u32>) {
    let Some(line) = out.lines().find(|l| l.trim_start().to_ascii_lowercase().starts_with("hle.exe:")) else {
        return (None, None);
    };
    let dir = line
        .split_once("dxcache dir \"")
        .and_then(|(_, rest)| rest.split_once('"'))
        .map(|(dir, _)| dir.to_owned());
    let cap = line.split_once("dxcache cap ").and_then(|(_, rest)| {
        if rest.starts_with("unlimited") {
            Some(u32::MAX)
        } else {
            rest.split_whitespace().next()?.parse().ok()
        }
    });
    (dir, cap)
}

/// The size to set on a card with `card_mb` MiB of its own: 1024 up to 8 GB cards, 2048 above
/// (`docs/troubleshooting-and-crashes.md`, 2A); 2048 when the card's memory is not known.
pub(crate) fn wanted_mb(card_mb: u64) -> u32 {
    if card_mb > 0 && card_mb < 10 * 1024 { 1024 } else { 2048 }
}

/// The engine of this copy: the release build, else the others. The driver's profile goes by the
/// file's name, so any of them sets it for all.
pub(crate) fn engine_exe(repo: &Path) -> Option<PathBuf> {
    ["release", "diag", "debug"].iter().map(|b| repo.join("target").join(b).join("hle.exe")).find(|p| p.is_file())
}

/// What `hle.exe nv-profile` printed for hle.exe: `Some(Some(mb))` set, `Some(None)` the driver's
/// 512 MiB, `None` when no line says.
pub(crate) fn read_status(out: &str) -> Option<Option<u32>> {
    let line = out.lines().find(|l| l.trim_start().to_ascii_lowercase().starts_with("hle.exe:"))?;
    let rest = line.split_once("shader heap ")?.1.trim_start();
    if rest.starts_with("not set") {
        return Some(None);
    }
    rest.split_whitespace().next()?.parse().ok().map(Some)
}

/// The shader heap and shader disk cache the driver has for hle.exe now ([`Read`]), or why they are
/// not known.
#[cfg(windows)]
pub(crate) fn status(exe: &Path) -> Result<Read, String> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let out = Command::new(exe)
        .arg("nv-profile")
        .stdin(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("hle.exe did not start: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout);
    if let Some(mb) = read_status(&text) {
        let (cache_dir, cache_mb) = read_cache(&text);
        return Ok(Read { mb, cache_dir, cache_mb });
    }
    let said = String::from_utf8_lossy(&out.stderr);
    let said = said.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("it said nothing");
    Err(format!("hle.exe nv-profile: {}", said.trim_start_matches("Error: ")))
}

/// Why a change was not made.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Refused {
    /// The administrator question was answered No.
    Cancelled,
    /// Windows did not start it, or hle.exe ended with an error.
    Failed(String),
}

/// Runs `hle.exe nv-profile <args>` as an administrator and waits for it: Windows asks the user
/// first. No window of its own; what it prints is not read (an elevated program's output cannot be),
/// so the caller reads [`status`] after.
#[cfg(windows)]
pub(crate) fn change(exe: &Path, args: &str) -> Result<(), Refused> {
    use windows::Win32::Foundation::{CloseHandle, GetLastError, WAIT_OBJECT_0};
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::Threading::{GetExitCodeProcess, WaitForSingleObject};
    use windows::Win32::UI::Shell::{SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
    use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
    use windows::core::{HSTRING, PCWSTR, w};

    let file = HSTRING::from(exe.as_os_str());
    let params = HSTRING::from(format!("nv-profile {args}"));
    let dir = exe.parent().map(|d| HSTRING::from(d.as_os_str()));
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        lpVerb: w!("runas"),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: the structure and its strings live through the call; the process handle it gives is
    // waited for and closed here.
    unsafe {
        // The shell wants COM on the calling thread; a thread that has it already is left as it is.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if ShellExecuteExW(&mut info).is_err() {
            let code = GetLastError().0;
            return Err(if code == ERROR_CANCELLED {
                Refused::Cancelled
            } else {
                Refused::Failed(format!("Windows did not start hle.exe as an administrator (error {code})"))
            });
        }
        if info.hProcess.is_invalid() {
            return Err(Refused::Failed("Windows gave no process to wait for".to_owned()));
        }
        let waited = WaitForSingleObject(info.hProcess, 120_000);
        let mut code = 0u32;
        let got = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        if waited != WAIT_OBJECT_0 {
            return Err(Refused::Failed("hle.exe nv-profile did not end in two minutes".to_owned()));
        }
        if got.is_err() || code != 0 {
            return Err(Refused::Failed(format!("hle.exe nv-profile ended with code {}", code as i32)));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_size_follows_the_card() {
        assert_eq!(wanted_mb(3935), 1024);
        assert_eq!(wanted_mb(8188), 1024);
        assert_eq!(wanted_mb(12_288), 2048);
        assert_eq!(wanted_mb(24_000), 2048);
        assert_eq!(wanted_mb(0), 2048);
    }

    #[test]
    fn the_engine_s_lines_are_read() {
        let set = "hle.exe: profile \"Hle (shader heap)\", shader heap 2048 MiB (0x80000000)\n";
        assert_eq!(read_status(set), Some(Some(2048)));
        let other = "hle.exe: profile \"Some game\", shader heap not set (the driver's 512 MiB)\r\n";
        assert_eq!(read_status(other), Some(None));
        let none = "hle.exe: in no profile, shader heap not set (the driver's 512 MiB)\n";
        assert_eq!(read_status(none), Some(None));
        assert_eq!(read_status("HLE.EXE: profile \"x\", shader heap 1024 MiB (0x40000000)"), Some(Some(1024)));
        assert_eq!(read_status(""), None);
        assert_eq!(read_status("Error: nvapi64.dll is not on this PC: no NVIDIA driver, nothing to do"), None);
        assert_eq!(read_status("hle.exe: profile \"x\", shader heap many MiB"), None);
    }

    #[test]
    fn the_engine_s_cache_words_are_read() {
        let ours = "hle.exe: profile \"Hle (shader heap)\", shader heap 2048 MiB (0x80000000), dxcache dir \"D:\\Users\\me\\AppData\\Local\\hle\\nv-dxcache\", dxcache cap 16384 MiB\r\nglobal: dxcache cap not set (the driver's default)\r\n";
        assert_eq!(read_status(ours), Some(Some(2048)));
        assert_eq!(read_cache(ours), (Some(r"D:\Users\me\AppData\Local\hle\nv-dxcache".to_owned()), Some(16384)));
        let shared = "hle.exe: in no profile, shader heap not set (the driver's 512 MiB), dxcache dir not set (the driver's shared folder), dxcache cap not set (the global one)\n";
        assert_eq!(read_status(shared), Some(None));
        assert_eq!(read_cache(shared), (None, None));
        let unlimited = "hle.exe: profile \"x\", shader heap 1024 MiB (0x40000000), dxcache dir \"D:\\c\", dxcache cap unlimited\n";
        assert_eq!(read_cache(unlimited), (Some(r"D:\c".to_owned()), Some(u32::MAX)));
        // An engine from before: the heap as ever, no cache words.
        let old = "hle.exe: profile \"Hle (shader heap)\", shader heap 2048 MiB (0x80000000)\n";
        assert_eq!(read_status(old), Some(Some(2048)));
        assert_eq!(read_cache(old), (None, None));
    }

    #[test]
    fn set_it_names_the_cache_unless_turned_off() {
        let local = Path::new(r"D:\Users\Some One\AppData\Local");
        let dir = cache_dir(local);
        assert_eq!(dir, Path::new(r"D:\Users\Some One\AppData\Local\hle\nv-dxcache"));
        assert_eq!(
            set_args(2048, Some(&dir)),
            r#"--mb 2048 --dxcache-dir "D:\Users\Some One\AppData\Local\hle\nv-dxcache" --dxcache-mb 16384"#
        );
        assert_eq!(set_args(1024, None), "--mb 1024");
        assert!(cache_on("", None));
        assert!(cache_on("HLE_X=1", Some("1")));
        assert!(!cache_on("", Some("0")));
        assert!(!cache_on("HLE_NV_DXCACHE=off;HLE_X=1", None));
        assert!(cache_on("HLE_NV_DXCACHE=1", Some("0")), "More wins over Windows");
        assert!(!cache_on("hle_nv_dxcache = 0", Some("1")));
    }

    #[test]
    fn the_engine_is_found_release_first() {
        let dir = std::env::temp_dir().join(format!("hle-launcher-nvheap-{}", std::process::id()));
        assert_eq!(engine_exe(&dir), None);
        for b in ["diag", "release"] {
            let d = dir.join("target").join(b);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join("hle.exe"), b"x").unwrap();
            assert_eq!(engine_exe(&dir), Some(d.join("hle.exe")));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
