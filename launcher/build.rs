//! What the build adds to the exe:
//! - the commit it is built from, for the Updates tab (`HLE_LAUNCHER_COMMIT`): `git rev-parse HEAD` in
//!   this folder, "unknown" without git. Built again when HEAD moves (its file and its reflog).
//! - its version (`HLE_LAUNCHER_VERSION`): the release's number when `HLE_RELEASE_VERSION` says it
//!   (scripts/make-release.ps1 sets it: `2026.12.09.1131`, four numbers of at most 65535), else the
//!   crate's version (an everyday build).
//! - its resources: the version information Windows shows in the file's Properties (name, maker,
//!   licence, version) and the manifest `res/hle-launcher.manifest` (runs as the user, no
//!   administrator rights; Windows 10 and 11), its version written in as the exe's. Compiled by the Windows SDK's `rc.exe` (the SDK is
//!   needed for the engine anyway); without it a warning, and the exe has no resources.
//! - its icon, when this PC has one: `HLE_LAUNCHER_ICON` (a path), else `%LOCALAPPDATA%\hle\icon.ico` (the
//!   one Diagnostics › This launcher › Launcher icon picks). The picture is never in the repository: a build without one
//!   has Windows' plain icon, and the window still shows the one picked on its PC.

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

/// The SDK's `rc.exe` for this PC: the highest version in `Windows Kits\10\bin` that has one.
fn rc_exe() -> Option<PathBuf> {
    let root = std::env::var_os("ProgramFiles(x86)").map(PathBuf::from)?.join("Windows Kits").join("10").join("bin");
    let mut found: Vec<(Vec<u32>, PathBuf)> = std::fs::read_dir(&root)
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            let version: Vec<u32> = name.split('.').map(|p| p.parse().ok()).collect::<Option<_>>()?;
            let rc = e.path().join("x64").join("rc.exe");
            rc.is_file().then_some((version, rc))
        })
        .collect();
    found.sort();
    found.pop().map(|(_, rc)| rc)
}

/// A string for the `.rc` file: in quotes, with its quotes doubled and backslashes doubled.
fn rc_str(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\"\""))
}

/// The icon for the exe, outside the repository (see the top), when it is there and is an .ico.
fn icon_file() -> Option<PathBuf> {
    println!("cargo:rerun-if-env-changed=HLE_LAUNCHER_ICON");
    let path = match std::env::var_os("HLE_LAUNCHER_ICON").filter(|p| !p.is_empty()) {
        Some(p) => PathBuf::from(p),
        None => PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("hle").join("icon.ico"),
    };
    // Watched only when it is there: a path that is not would make every build build this again.
    // (One put there later is taken by the next build that runs this, as after a change of build.rs.)
    if !path.is_file() {
        if std::env::var_os("HLE_LAUNCHER_ICON").is_some_and(|p| !p.is_empty()) {
            println!("cargo:warning=HLE_LAUNCHER_ICON names {}, which is not a file: hle-launcher.exe is built without an icon", path.display());
        }
        return None;
    }
    println!("cargo:rerun-if-changed={}", path.display());
    let head = std::fs::read(&path).ok()?;
    // An .ico: reserved 0, type 1, at least one picture.
    let ok = head.len() > 22 && head[..4] == [0, 0, 1, 0] && u16::from_le_bytes([head[4], head[5]]) > 0;
    if !ok {
        println!("cargo:warning={} is not an .ico file: hle-launcher.exe is built without an icon", path.display());
    }
    ok.then_some(path)
}

/// The `.rc` file: version information, the manifest (resource type 24, id 1) and the icon (id 1) when
/// there is one.
fn rc_text(version: &str, commit: &str, manifest: &Path, icon: Option<&Path>) -> String {
    let n = numbers(version);
    let numbers = format!("{},{},{},{}", n[0], n[1], n[2], n[3]);
    let product = match commit.get(..8) {
        Some(short) if commit != "unknown" => format!("{version} ({short})"),
        _ => version.to_string(),
    };
    let value = |k: &str, v: &str| format!("            VALUE {}, {}\n", rc_str(k), rc_str(v));
    let mut strings = String::new();
    strings += &value("CompanyName", "libs");
    strings += &value("FileDescription", "hle-d3d12-amd start window and setup");
    strings += &value("FileVersion", version);
    strings += &value("InternalName", "hle-launcher");
    strings += &value("LegalCopyright", "GPL-3.0-or-later");
    strings += &value("OriginalFilename", "hle-launcher.exe");
    strings += &value("ProductName", "hle-d3d12-amd");
    strings += &value("ProductVersion", &product);
    // VOS_NT_WINDOWS32 0x40004, VFT_APP 1; language 0x409 (English, US) in Unicode (1200).
    format!(
        "1 VERSIONINFO\n\
         FILEVERSION {numbers}\n\
         PRODUCTVERSION {numbers}\n\
         FILEFLAGSMASK 0x3F\n\
         FILEFLAGS 0x0\n\
         FILEOS 0x40004\n\
         FILETYPE 0x1\n\
         FILESUBTYPE 0x0\n\
         BEGIN\n    BLOCK \"StringFileInfo\"\n    BEGIN\n        BLOCK \"040904B0\"\n        BEGIN\n{strings}        END\n    END\n    \
         BLOCK \"VarFileInfo\"\n    BEGIN\n        VALUE \"Translation\", 0x409, 1200\n    END\nEND\n\n\
         1 24 {}\n{}",
        rc_str(&manifest.to_string_lossy()),
        icon.map(|i| format!("1 ICON {}\n", rc_str(&i.to_string_lossy()))).unwrap_or_default()
    )
}

/// The four numbers of a version for Windows (VERSIONINFO, the manifest): `2026.12.09.1131` ->
/// 2026, 12, 9, 1131; `0.1.0` -> 0, 1, 0, 0.
fn numbers(version: &str) -> [u16; 4] {
    let mut n = [0u16; 4];
    for (slot, part) in n.iter_mut().zip(version.split(['.', '-', '+'])) {
        *slot = part.parse().unwrap_or(0);
    }
    n
}

/// The exe's version: the release's (`HLE_RELEASE_VERSION`, checked: one to four numbers of at most
/// 65535, as Windows keeps them), else the crate's.
fn version() -> String {
    println!("cargo:rerun-if-env-changed=HLE_RELEASE_VERSION");
    match std::env::var("HLE_RELEASE_VERSION").ok().filter(|v| !v.trim().is_empty()) {
        Some(v) => {
            let v = v.trim().to_string();
            let parts: Vec<&str> = v.split('.').collect();
            let ok = parts.len() <= 4 && parts.iter().all(|p| !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()) && p.parse::<u32>().is_ok_and(|n| n <= 65535));
            assert!(ok, "HLE_RELEASE_VERSION is {v:?}: a release's version is up to four numbers of at most 65535 (2026.12.09.1131)");
            v
        }
        None => std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string()),
    }
}

/// The manifest with the exe's version in its assemblyIdentity (`version="0.1.0.0"` in the file).
fn manifest_text(text: &str, version: &str) -> String {
    let n = numbers(version);
    text.replacen("version=\"0.1.0.0\"", &format!("version=\"{}.{}.{}.{}\"", n[0], n[1], n[2], n[3]), 1)
}

fn resources(commit: &str, version: &str) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("res").join("hle-launcher.manifest");
    println!("cargo:rerun-if-changed={}", source.display());
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let Some(rc) = rc_exe() else {
        println!("cargo:warning=no rc.exe of the Windows SDK found: hle-launcher.exe is built without its version information and manifest");
        return;
    };
    let out = PathBuf::from(std::env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    let rc_file = out.join("hle-launcher.rc");
    let res_file = out.join("hle-launcher.res");
    let text = std::fs::read_to_string(&source).unwrap_or_else(|e| panic!("{} not read: {e}", source.display()));
    assert!(text.contains("version=\"0.1.0.0\""), "{} has no version=\"0.1.0.0\" to write the exe's version in", source.display());
    let written = manifest_text(&text, version);
    let manifest = out.join("hle-launcher.manifest");
    std::fs::write(&manifest, written).unwrap_or_else(|e| panic!("{} not written: {e}", manifest.display()));
    // The .rc is UTF-8 (a profile folder with accents in its name): rc.exe told so with /c65001. An icon rc.exe
    // refuses (a damaged .ico) is left out with a warning rather than failing the build (and an update).
    let compile = |icon: Option<&Path>| -> Result<(), String> {
        std::fs::write(&rc_file, rc_text(version, commit, &manifest, icon)).map_err(|e| format!("the .rc file not written: {e}"))?;
        match Command::new(&rc).arg("/nologo").arg("/c65001").arg("/fo").arg(&res_file).arg(&rc_file).status() {
            Ok(s) if s.success() => Ok(()),
            Ok(s) => Err(format!("{} {} ended with {s}", rc.display(), rc_file.display())),
            Err(e) => Err(format!("{} did not start: {e}", rc.display())),
        }
    };
    let icon = icon_file();
    let built = match compile(icon.as_deref()) {
        Err(e) if icon.is_some() => {
            println!("cargo:warning={e} with the icon {}: built without it", icon.as_deref().map(Path::display).map(|d| d.to_string()).unwrap_or_default());
            compile(None)
        }
        r => r,
    };
    match built {
        Ok(()) => println!("cargo:rustc-link-arg-bins={}", res_file.display()),
        Err(e) => panic!("{e}"),
    }
}

fn main() {
    let commit = git(&["rev-parse", "HEAD"]).filter(|c| c.len() == 40 && c.bytes().all(|b| b.is_ascii_hexdigit()));
    let commit = commit.as_deref().unwrap_or("unknown");
    println!("cargo:rustc-env=HLE_LAUNCHER_COMMIT={commit}");
    println!("cargo:rerun-if-changed=build.rs");
    for p in ["HEAD", "logs/HEAD"] {
        if let Some(path) = git(&["rev-parse", "--git-path", p]).filter(|p| Path::new(p).exists()) {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    let version = version();
    println!("cargo:rustc-env=HLE_LAUNCHER_VERSION={version}");
    resources(commit, &version);
}
