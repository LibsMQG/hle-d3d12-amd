//! NVIDIA's shader heap for the engine, from the launcher.
//!
//! NVIDIA's driver keeps what it compiled for a program in a heap of 512 MiB by default. The game
//! loads over two thousand pipelines as it enters the world; with the heap full the driver removes
//! the device and the game closes (`0x887A0005`). `hle.exe nv-profile` reads the driver's setting
//! for hle.exe and, as an administrator, writes it (`apps/hle/src/nvprofile.rs`). Here the launcher
//! asks it: the reading with no window and no question, the writing through Windows' own
//! administrator question (the `runas` verb), answered by the user. Nothing is asked of a PC whose
//! first card is not NVIDIA's.

use std::path::{Path, PathBuf};

/// NVIDIA's vendor id, as DXGI gives it.
pub(crate) const NVIDIA: u32 = 0x10de;
/// From here up the engine's own advisor says nothing (`apps/hle/src/advisor.rs`).
pub(crate) const ENOUGH_MB: u32 = 1024;
/// Exit code of [`change`] when the administrator question was answered No.
const ERROR_CANCELLED: u32 = 1223;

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

/// The shader heap the driver has for hle.exe now, MiB (`None`: its own 512), or why it is not known.
#[cfg(windows)]
pub(crate) fn status(exe: &Path) -> Result<Option<u32>, String> {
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
        return Ok(mb);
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
