//! The Saves tab: where the next start keeps the game's saves, what is in them (read from each save's
//! own header, as the game's load menu shows it: its name and when it was saved), the other folders of
//! saves found on this PC, and a backup.
//!
//! The engine keeps a title's saves in `<data>\<title id>\saves` (`crates/hle-system`, `xgamesave.rs`):
//! `<user>\<configuration>\<container>~<hash>\v<n>\` with `manifest` (the container's name and its
//! blobs' names) and the blobs `0`, `1`, ... The newest `v<n>` is the save. A container of the game's
//! (`SARC0000`... `SARC0015`) holds "Save Game Data" (blob 0, the game's own, not read here) and
//! "Save Game Header" (blob 1): version 6, the data's size, the time of the save (Unix seconds, at
//! byte 16) and the name the load menu shows (UTF-16 from byte 36). The completion and the time played
//! are in the game's data only, which the game keeps closed: not shown.
//!
//! `<data>` is what the start uses: `HLE_DATA_DIR` in the Extra settings, else in the environment,
//! else `data_dir` of the settings file (hle.toml), else `%LOCALAPPDATA%\hle\data`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use crate::{json_path, json_str};

/// One save, as the page shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Save {
    /// The container's name (`SARC0015`).
    pub container: String,
    /// The name the game shows ("(Autosave) Prologue"), or the container's when it has no header.
    pub name: String,
    /// When it was saved, Unix seconds (the header's, else the file's).
    pub when: u64,
    pub bytes: u64,
}

/// A folder of a title's data: `<data>\<title id>`.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Place {
    pub data: PathBuf,
    pub title: String,
    pub saves: Vec<Save>,
    /// The title's own settings saved there (its settings profile).
    pub profile: bool,
}

impl Place {
    pub(crate) fn newest(&self) -> u64 {
        self.saves.iter().map(|s| s.when).max().unwrap_or(0)
    }
}

fn unix(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// A title id: 8 hex digits (the folder the engine names after it).
fn is_title(name: &str) -> bool {
    name.len() == 8 && name.bytes().all(|b| b.is_ascii_hexdigit())
}

/// The name and the time of a "Save Game Header" blob.
pub(crate) fn read_header(b: &[u8]) -> Option<(String, u64)> {
    if b.len() < 40 || u32::from_le_bytes(b[0..4].try_into().ok()?) != 6 {
        return None;
    }
    let when = u64::from(u32::from_le_bytes(b[16..20].try_into().ok()?));
    let units: Vec<u16> = b[36..].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes(*c)).take_while(|&u| u != 0).collect();
    let name = String::from_utf16_lossy(&units).trim().to_string();
    (!name.is_empty()).then_some((name, when))
}

/// The newest version of a container: its folder `v<n>` with the highest n that has a manifest.
fn newest_version(container: &Path) -> Option<PathBuf> {
    fs::read_dir(container)
        .ok()?
        .filter_map(|e| e.ok())
        .filter_map(|e| {
            let n: u64 = e.file_name().to_str()?.strip_prefix('v')?.parse().ok()?;
            e.path().join("manifest").is_file().then_some((n, e.path()))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p)
}

/// The saves of `<data>\<title>\saves`, newest first.
pub(crate) fn read_place(data: &Path, title: &str) -> Place {
    let mut place = Place { data: data.to_path_buf(), title: title.to_string(), saves: Vec::new(), profile: false };
    let root = data.join(title).join("saves");
    let mut containers = Vec::new();
    for user in fs::read_dir(&root).into_iter().flatten().flatten() {
        for config in fs::read_dir(user.path()).into_iter().flatten().flatten() {
            for c in fs::read_dir(config.path()).into_iter().flatten().flatten() {
                containers.push(c.path());
            }
        }
    }
    for c in containers {
        let file = c.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let name = file.split('~').next().unwrap_or(&file).to_string();
        let Some(v) = newest_version(&c) else { continue };
        if name.to_ascii_lowercase().contains("settings") {
            place.profile = true;
            continue;
        }
        let manifest = fs::read(v.join("manifest")).unwrap_or_default();
        let manifest = String::from_utf8_lossy(&manifest);
        // The game's saves: the containers with a header blob.
        if !manifest.contains("Header") {
            continue;
        }
        // A save has a header the game wrote with the game's state in bytes 20-31; the player's
        // profile has the same header with those bytes empty.
        let head = fs::read(v.join("1")).unwrap_or_default();
        let profile = head.len() >= 32 && head[20..32].iter().all(|&b| b == 0);
        let Some((shown, when)) = read_header(&head).filter(|_| !profile) else {
            place.profile = true;
            continue;
        };
        let bytes: u64 = fs::read_dir(&v).into_iter().flatten().flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum();
        let file_time = fs::metadata(v.join("0")).and_then(|m| m.modified()).map(unix).unwrap_or(0);
        place.saves.push(Save { container: name, name: shown, when: if when > 0 { when } else { file_time }, bytes });
    }
    place.saves.sort_by(|a, b| b.when.cmp(&a.when).then(a.container.cmp(&b.container)));
    place
}

/// The title folders in a data folder.
fn titles(data: &Path) -> Vec<String> {
    let mut t: Vec<String> = fs::read_dir(data)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|n| is_title(n) && data.join(n).join("saves").is_dir())
        .collect();
    t.sort();
    t
}

/// The data folder of the next start, and what said so.
pub(crate) fn data_dir(more: &str, config: Option<&Path>, local: &Path) -> (PathBuf, &'static str) {
    let from_more = more
        .split(';')
        .filter_map(|p| p.split_once('='))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case("HLE_DATA_DIR"))
        .map(|(_, v)| v.trim().trim_matches('"').to_string())
        .next_back()
        .filter(|v| !v.is_empty());
    if let Some(d) = from_more {
        return (PathBuf::from(d), "Extra settings (HLE_DATA_DIR)");
    }
    if let Some(d) = std::env::var_os("HLE_DATA_DIR").filter(|d| !d.is_empty()) {
        return (PathBuf::from(d), "the environment (HLE_DATA_DIR)");
    }
    if let Some(cfg) = config
        && let Some(d) = toml_value(&fs::read_to_string(cfg).unwrap_or_default(), "data_dir")
    {
        let d = PathBuf::from(d);
        let d = if d.is_absolute() { d } else { cfg.parent().map(|p| p.join(&d)).unwrap_or(d) };
        return (d, "the settings file (data_dir)");
    }
    (local.join("hle").join("data"), "the default")
}

/// A `key = "value"` line of a TOML file (the flat `[paths]` of hle.toml).
fn toml_value(text: &str, key: &str) -> Option<String> {
    text.lines()
        .map(|l| l.split('#').next().unwrap_or("").trim())
        .filter_map(|l| l.split_once('='))
        .find(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim().trim_matches(['"', '\'']).to_string())
        .filter(|v| !v.is_empty())
}

/// Folders no save can be in (other programs' caches, Windows' packages, build outputs): not looked
/// into, so that a search of `%LOCALAPPDATA%` takes a second, not half a minute.
const NOT_IN: &[&str] = &[
    "temp", "packages", "google", "mozilla", "nvidia", "amd", "cache", "caches", "crashdumps", "d3dscache",
    "target", ".git", "node_modules", "repos", "pip", "npm-cache", "cargo", "rustup", "python", "android", "pub", "unity",
    "electron", "squirreltemp", "connecteddevicesplatform", "webview2", "ebwebview", "gpucache", "code cache", "jetbrains",
    "yarn", "go-build", "nuget", "docker", "pnpm", "overwolf", "spotify", "discord", "logs", "launcher-webview",
    "launcher-webview-shot", "downloads",
];

/// The data folders the starts on this PC used, from their logs: the engine writes
/// `title <id>, storage <data>\<id>/storage (... MB)` at the beginning of each start's output
/// (`%LOCALAPPDATA%\hle\logs\run-*.log`). The newest logs first; each read only at its start.
pub(crate) fn from_logs(logs: &Path, most: usize) -> Vec<PathBuf> {
    let mut files: Vec<(SystemTime, PathBuf)> = fs::read_dir(logs)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.starts_with("run-") && n.ends_with(".log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    let mut found: Vec<PathBuf> = Vec::new();
    for (_, f) in files.into_iter().take(most) {
        let Ok(mut file) = fs::File::open(&f) else { continue };
        let mut head = vec![0u8; 256 * 1024];
        let n = std::io::Read::read(&mut file, &mut head).unwrap_or(0);
        let text = String::from_utf8_lossy(&head[..n]);
        for line in text.lines().filter(|l| l.contains(", storage ")) {
            let Some(rest) = line.split(", storage ").nth(1) else { continue };
            let path = rest.rsplit_once(" (").map_or(rest, |(p, _)| p).trim();
            // `<data>\<id>/storage`: the data folder is two up.
            let Some(data) = Path::new(path).parent().and_then(Path::parent) else { continue };
            if !data.as_os_str().is_empty() && !found.iter().any(|d| same(d, data)) {
                found.push(data.to_path_buf());
            }
        }
    }
    found
}

/// The data folders under `root`, at most `depth` folders down: a folder named as a title id (8 hex
/// digits) with `saves` in it is a title's data, and its parent the data folder.
fn search(root: &Path, depth: usize, until: std::time::Instant, out: &mut Vec<PathBuf>) {
    let mut stack = vec![(root.to_path_buf(), 0usize)];
    while let Some((dir, d)) = stack.pop() {
        if std::time::Instant::now() > until {
            return;
        }
        for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
            let Ok(kind) = e.file_type() else { continue };
            // Not into links (a junction can loop).
            if !kind.is_dir() || kind.is_symlink() {
                continue;
            }
            let name = e.file_name().to_string_lossy().to_string();
            if is_title(&name) && e.path().join("saves").is_dir() {
                if !out.iter().any(|o| same(o, &dir)) {
                    out.push(dir.clone());
                }
                continue;
            }
            if d + 1 < depth && !NOT_IN.contains(&name.to_ascii_lowercase().as_str()) {
                stack.push((e.path(), d + 1));
            }
        }
    }
}

/// Every folder of saves found on this PC: the data folders named by the starts' logs, then those
/// found under each `(root, depth)` (searched until `until`). Each holds a save the game wrote (its
/// header read); the one in use (`skip`) is left out. Newest first.
pub(crate) fn find_all(known: &[PathBuf], roots: &[(PathBuf, usize)], until: std::time::Instant, skip: &Path) -> Vec<Place> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    for k in known {
        if !dirs.iter().any(|d| same(d, k)) {
            dirs.push(k.clone());
        }
    }
    for (root, depth) in roots {
        search(root, *depth, until, &mut dirs);
    }
    let mut found: Vec<Place> = Vec::new();
    for dir in dirs.iter().filter(|d| !same(d, skip)) {
        for t in titles(dir) {
            let p = read_place(dir, &t);
            if !p.saves.is_empty() && !found.iter().any(|f| same(&f.data, &p.data) && f.title == p.title) {
                found.push(p);
            }
        }
    }
    found.sort_by_key(|p| std::cmp::Reverse(p.newest()));
    found
}

fn same(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| p.to_string_lossy().trim_end_matches(['\\', '/']).to_ascii_lowercase();
    norm(a) == norm(b)
}

/// A folder copied whole (its files and folders).
fn copy_tree(from: &Path, to: &Path) -> std::io::Result<u64> {
    fs::create_dir_all(to)?;
    let mut n = 0;
    for e in fs::read_dir(from)? {
        let e = e?;
        let target = to.join(e.file_name());
        if e.file_type()?.is_dir() {
            n += copy_tree(&e.path(), &target)?;
        } else {
            fs::copy(e.path(), &target)?;
            n += 1;
        }
    }
    Ok(n)
}

/// Where backups go: `%LOCALAPPDATA%\hle\save-backups\<when>` (a data folder of its own: the found
/// folders list it, and Copy into mine puts it back).
pub(crate) fn backups(local: &Path) -> PathBuf {
    local.join("hle").join("save-backups")
}

/// A backup of the saves of `title` in `data`: `saves` (and the title's `storage`, where it keeps its
/// own files) copied to `<backups>\<stamp>\<title>`. The folder made.
pub(crate) fn back_up(data: &Path, title: &str, backups: &Path, stamp: &str) -> Result<PathBuf, String> {
    let from = data.join(title);
    if !from.join("saves").is_dir() {
        return Err(format!("{} has no saves.", from.display()));
    }
    let dest = backups.join(stamp);
    let to = dest.join(title);
    if to.exists() {
        return Err(format!("{} is there already.", to.display()));
    }
    for part in ["saves", "storage"] {
        if from.join(part).is_dir() {
            copy_tree(&from.join(part), &to.join(part)).map_err(|e| format!("{}: {e}", from.join(part).display()))?;
        }
    }
    Ok(dest)
}

/// The name of a backup Back up now made: the time it was made, `YYYYMMDD-HHMMSS` (the backups made
/// before a copy or a restore have a word after it, and folders put there by hand other names).
fn made_by_back_up(name: &str) -> bool {
    let b = name.as_bytes();
    b.len() == 15 && b[8] == b'-' && b.iter().enumerate().all(|(i, c)| i == 8 || c.is_ascii_digit())
}

/// The last backup Back up now made (of `title`, when it is known): the newest such folder in the
/// backups with a title's saves in it.
pub(crate) fn last_backup(backups: &Path, title: &str) -> Option<Place> {
    let mut names: Vec<String> = fs::read_dir(backups)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .filter(|n| made_by_back_up(n))
        .collect();
    // The name is the time: the last one sorts last.
    names.sort();
    names.into_iter().rev().find_map(|n| {
        let dir = backups.join(n);
        let title = if title.is_empty() { titles(&dir).into_iter().next()? } else { title.to_string() };
        dir.join(&title).join("saves").is_dir().then(|| read_place(&dir, &title))
    })
}

/// The files of a folder and all its folders, by their path in it (none when it is not there).
fn files_in(root: &Path) -> std::io::Result<Vec<(PathBuf, u64)>> {
    let mut out = Vec::new();
    if !root.is_dir() {
        return Ok(out);
    }
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for e in fs::read_dir(&dir)? {
            let e = e?;
            if e.file_type()?.is_dir() {
                stack.push(e.path());
            } else {
                let rel = e.path().strip_prefix(root).map(Path::to_path_buf).unwrap_or_default();
                out.push((rel, e.metadata()?.len()));
            }
        }
    }
    out.sort();
    Ok(out)
}

/// The saves of `title` in `data` are the same as those in a backup (`<backup>\<title>`): the same
/// `saves` and `storage`, file by file. A backup then would only push an older one out.
pub(crate) fn same_as_backup(data: &Path, title: &str, backup: &Path) -> bool {
    let (from, to) = (data.join(title), backup.join(title));
    to.join("saves").is_dir()
        && ["saves", "storage"].iter().all(|part| match (from.join(part).is_dir(), to.join(part).is_dir()) {
            (true, true) => same_files(&from.join(part), &to.join(part)),
            (false, false) => true,
            _ => false,
        })
}

/// The same files with the same bytes in both folders.
fn same_files(a: &Path, b: &Path) -> bool {
    match (files_in(a), files_in(b)) {
        (Ok(x), Ok(y)) => x == y && x.iter().all(|(rel, _)| fs::read(a.join(rel)).ok() == fs::read(b.join(rel)).ok()),
        _ => false,
    }
}

/// How a restore went.
#[derive(Debug, PartialEq)]
pub(crate) enum Restored {
    /// Put back; what was there is in this backup (none when there was nothing).
    Done(Option<PathBuf>),
    /// The saves in use are already the backup's: nothing changed.
    Same,
}

/// A backup (a folder in the backups) put back into the data folder in use: what is there now is
/// backed up first (`<stamp>-before-restore`), then the backup's `saves` and `storage` take its place.
pub(crate) fn restore(backup: &Path, data: &Path, title: &str, backups: &Path, stamp: &str) -> Result<Restored, String> {
    let up = backup.components().any(|c| matches!(c, std::path::Component::ParentDir));
    if up || !backup.starts_with(backups) || same(backup, backups) {
        return Err(format!("{} is not a backup.", backup.display()));
    }
    let (from, mine) = (backup.join(title), data.join(title));
    if !from.join("saves").is_dir() {
        return Err(format!("{} has no saves.", from.display()));
    }
    if ["saves", "storage"].iter().all(|part| same_files(&from.join(part), &mine.join(part))) {
        return Ok(Restored::Same);
    }
    copy_in(backup, data, title, backups, &format!("{stamp}-before-restore")).map(Restored::Done)
}

/// The saves of `from` (a found folder) copied into the data folder in use, after a backup of what is
/// there; what was there is set aside whole, not mixed. The backup made, if any.
pub(crate) fn copy_in(from: &Path, data: &Path, title: &str, backups: &Path, stamp: &str) -> Result<Option<PathBuf>, String> {
    if same(from, data) {
        return Err("That is the folder in use.".to_string());
    }
    if !from.join(title).join("saves").is_dir() {
        return Err(format!("{} has no saves.", from.join(title).display()));
    }
    let mine = data.join(title);
    let kept = if mine.join("saves").is_dir() { Some(back_up(data, title, backups, stamp)?) } else { None };
    for part in ["saves", "storage"] {
        let src = from.join(title).join(part);
        if !src.is_dir() {
            continue;
        }
        let dst = mine.join(part);
        let old = mine.join(format!("{part}.old-{stamp}"));
        if dst.exists() {
            fs::rename(&dst, &old).map_err(|e| format!("{} could not be set aside ({e}): is the game running?", dst.display()))?;
        }
        if let Err(e) = copy_tree(&src, &dst) {
            let _ = fs::remove_dir_all(&dst);
            if old.exists() {
                let _ = fs::rename(&old, &dst);
            }
            return Err(format!("{}: {e}; nothing changed.", src.display()));
        }
        // Kept in the backup: the set-aside copy goes.
        if old.exists() && kept.is_some() {
            let _ = fs::remove_dir_all(&old);
        }
    }
    Ok(kept)
}

/// A slot of the game's load menu: `SARC0000`... `SARC0014` the manual ones, `SARC0015` the autosave.
pub(crate) fn is_slot(name: &str) -> bool {
    name.len() == 8
        && name[..6].eq_ignore_ascii_case("SARC00")
        && name[6..].bytes().all(|b| b.is_ascii_digit())
        && name[6..].parse::<u8>().is_ok_and(|n| n <= 15)
}

/// A container's folder: `<name>~<the name's 64-bit FNV-1a, 16 hex digits>`, as the engine names it
/// (`xgamesave.rs`): `SARC0000~f3a9b4e1a0576c96`.
pub(crate) fn container_dir(name: &str) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in name.bytes() {
        h = (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{name}~{h:016x}")
}

/// The folder of container `name` in a title's `saves` (`<user>\<configuration>\<name>~<hash>`).
fn find_container(saves: &Path, name: &str) -> Option<PathBuf> {
    for user in fs::read_dir(saves).into_iter().flatten().flatten() {
        for config in fs::read_dir(user.path()).into_iter().flatten().flatten() {
            for c in fs::read_dir(config.path()).into_iter().flatten().flatten() {
                let file = c.file_name().to_string_lossy().to_string();
                if let Some((n, _)) = file.split_once('~')
                    && n.eq_ignore_ascii_case(name)
                    && c.path().is_dir()
                {
                    return Some(c.path());
                }
            }
        }
    }
    None
}

/// Where a title's slots are kept (`<user>\<configuration>`): beside the slots already there.
fn slots_home(saves: &Path) -> Option<PathBuf> {
    (0..=15).find_map(|n| find_container(saves, &format!("SARC00{n:02}"))).and_then(|c| c.parent().map(Path::to_path_buf))
}

/// The container's name in each of its manifests (`v<n>\manifest`, the name twice) changed to `to`:
/// the same length, byte for byte; the blobs stay as they are.
fn rename_in_manifests(dir: &Path, from: &str, to: &str) -> std::io::Result<()> {
    let (from, to) = (from.as_bytes(), to.as_bytes());
    debug_assert_eq!(from.len(), to.len());
    for v in fs::read_dir(dir)? {
        let m = v?.path().join("manifest");
        if !m.is_file() {
            continue;
        }
        let mut b = fs::read(&m)?;
        let mut i = 0;
        while i + from.len() <= b.len() {
            if b[i..i + from.len()].eq_ignore_ascii_case(from) {
                b[i..i + from.len()].copy_from_slice(to);
                i += from.len();
            } else {
                i += 1;
            }
        }
        fs::write(&m, b)?;
    }
    Ok(())
}

/// A container moved to another name in the same folder: its folder renamed, then its manifests.
fn move_container(dir: &Path, from: &str, to: &str, target: &Path) -> Result<(), String> {
    fs::rename(dir, target).map_err(|e| format!("{} could not be moved ({e}): is the game running?", dir.display()))?;
    rename_in_manifests(target, from, to).map_err(|e| format!("{}: {e}", target.display()))
}

/// The save in slot `from` moved to slot `to` (in the folder in use): to a free slot it moves, with
/// one there the two change places. Everything is backed up first (`<stamp>-before-slots`): that
/// backup, which Undo puts back.
pub(crate) fn slot_move(data: &Path, title: &str, from: &str, to: &str, backups: &Path, stamp: &str) -> Result<PathBuf, String> {
    let (from, to) = (from.to_ascii_uppercase(), to.to_ascii_uppercase());
    if !is_slot(&from) || !is_slot(&to) || from == to {
        return Err("Not two slots of the game.".to_string());
    }
    let saves = data.join(title).join("saves");
    let a = find_container(&saves, &from).ok_or_else(|| format!("{from} is empty."))?;
    let b = find_container(&saves, &to);
    let kept = back_up(data, title, backups, &format!("{stamp}-before-slots"))?;
    let home = a.parent().map(Path::to_path_buf).unwrap_or_else(|| saves.clone());
    match b {
        None => move_container(&a, &from, &to, &home.join(container_dir(&to)))?,
        Some(b) => {
            // One aside under a name the engine does not read, the other in its place, then the first.
            let aside = home.join(format!("{from}.moving-{stamp}"));
            fs::rename(&a, &aside).map_err(|e| format!("{} could not be moved ({e}): is the game running?", a.display()))?;
            let b_home = b.parent().map(Path::to_path_buf).unwrap_or_else(|| home.clone());
            if let Err(e) = move_container(&b, &to, &from, &b_home.join(container_dir(&from))) {
                let _ = fs::rename(&aside, &a);
                return Err(e);
            }
            move_container(&aside, &from, &to, &home.join(container_dir(&to)))?;
        }
    }
    Ok(kept)
}

/// A save (slot `container` of `<src_data>\<src_title>`, a backup or another folder, or the folder in
/// use itself) put into slot `to` of the folder in use: its newest version copied as `v1` of a new
/// container, its name in the manifest changed; what was in `to` goes. Everything is backed up first
/// (`<stamp>-before-slots`, none when the folder had no saves): that backup, which Undo puts back.
pub(crate) fn slot_put(
    src: (&Path, &str, &str),
    data: &Path,
    title: &str,
    to: &str,
    backups: &Path,
    stamp: &str,
) -> Result<Option<PathBuf>, String> {
    let (src_data, src_title, src_name) = (src.0, src.1, src.2.to_ascii_uppercase());
    let to = to.to_ascii_uppercase();
    if !is_slot(&src_name) || !is_slot(&to) {
        return Err("Not a save of the game.".to_string());
    }
    if same(src_data, data) && src_title == title && src_name == to {
        return Err("It is in that slot already.".to_string());
    }
    let src_saves = src_data.join(src_title).join("saves");
    let src_dir = find_container(&src_saves, &src_name).ok_or_else(|| format!("{src_name} of {} is not there.", src_data.display()))?;
    let v = newest_version(&src_dir).ok_or_else(|| format!("{} has no save in it.", src_dir.display()))?;
    let saves = data.join(title).join("saves");
    // Beside the slots there; a folder with none takes the source's `<user>\<configuration>`.
    let home = slots_home(&saves)
        .or_else(|| src_dir.parent().and_then(|p| p.strip_prefix(&src_saves).ok()).map(|rel| saves.join(rel)))
        .ok_or_else(|| "No place for the slot.".to_string())?;
    let kept = if saves.is_dir() { Some(back_up(data, title, backups, &format!("{stamp}-before-slots"))?) } else { None };
    // Made whole under a name the engine does not read, then in the slot's place.
    let new = home.join(format!("{to}.new-{stamp}"));
    let made = copy_tree(&v, &new.join("v1")).map_err(|e| e.to_string()).and_then(|_| rename_in_manifests(&new, &src_name, &to).map_err(|e| e.to_string()));
    if let Err(e) = made {
        let _ = fs::remove_dir_all(&new);
        return Err(format!("{}: {e}; nothing changed.", v.display()));
    }
    if let Some(old) = find_container(&saves, &to) {
        let aside = home.join(format!("{to}.old-{stamp}"));
        if let Err(e) = fs::rename(&old, &aside) {
            let _ = fs::remove_dir_all(&new);
            return Err(format!("{} could not be replaced ({e}): is the game running? Nothing changed.", old.display()));
        }
        // In the backup already.
        let _ = fs::remove_dir_all(&aside);
    }
    fs::rename(&new, home.join(container_dir(&to))).map_err(|e| format!("{}: {e}", new.display()))?;
    Ok(kept)
}

/// One save of a folder's history: where it is (the folder in use or one of its backups), its slot,
/// and whether it is the one in that slot now.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Past {
    pub data: PathBuf,
    pub save: Save,
    pub now: bool,
}

/// The history of the folder in use: the saves in its slots now, then those of its backups (each
/// save once: the same name and time in several backups is one), newest first; at most `most`.
pub(crate) fn history(mine: &Place, backups: &Path, most: usize) -> Vec<Past> {
    let mut out: Vec<Past> = mine.saves.iter().map(|s| Past { data: mine.data.clone(), save: s.clone(), now: true }).collect();
    let mut dirs: Vec<PathBuf> = fs::read_dir(backups).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.join(&mine.title).join("saves").is_dir()).collect();
    // The newest backups first: a save is shown from the last one that has it.
    dirs.sort();
    dirs.reverse();
    for d in dirs {
        for s in read_place(&d, &mine.title).saves {
            if !out.iter().any(|p| p.save.name == s.name && p.save.when == s.when) {
                out.push(Past { data: d.clone(), save: s, now: false });
            }
        }
    }
    out.sort_by(|a, b| b.save.when.cmp(&a.save.when).then(b.now.cmp(&a.now)));
    out.truncate(most);
    out
}

/// The history as the page takes it.
pub(crate) fn history_json(h: &[Past]) -> String {
    let one = |p: &Past| {
        format!(
            r#"{{"data":{},"container":{},"name":{},"when":{},"now":{}}}"#,
            json_path(&p.data),
            json_str(&p.save.container),
            json_str(&p.save.name),
            p.save.when,
            p.now
        )
    };
    format!("[{}]", h.iter().map(one).collect::<Vec<_>>().join(","))
}

/// The JSON the page takes (`last`: the last backup Back up now made, which Restore puts back).
pub(crate) fn json(place: &Place, from: &str, others: &[Place], backups: &Path, last: Option<&Place>) -> String {
    let save = |s: &Save| {
        format!(
            r#"{{"container":{},"name":{},"when":{},"bytes":{},"auto":{}}}"#,
            json_str(&s.container),
            json_str(&s.name),
            s.when,
            s.bytes,
            s.container.eq_ignore_ascii_case("SARC0015")
        )
    };
    let place_json = |p: &Place| {
        format!(
            r#"{{"data":{},"title":{},"profile":{},"newest":{},"backup":{},"saves":[{}]}}"#,
            json_path(&p.data),
            json_str(&p.title),
            p.profile,
            p.newest(),
            p.data.starts_with(backups),
            p.saves.iter().map(save).collect::<Vec<_>>().join(",")
        )
    };
    format!(
        r#"{{"kind":"saves","mine":{},"from":{},"there":{},"others":[{}],"backups":{},"last":{}}}"#,
        place_json(place),
        json_str(from),
        place.data.join(&place.title).join("saves").is_dir(),
        others.iter().map(place_json).collect::<Vec<_>>().join(","),
        json_path(backups),
        last.map_or_else(|| "null".to_string(), place_json)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header(name: &str, when: u32) -> Vec<u8> {
        let mut b = vec![0u8; 36];
        b[0] = 6;
        b[16..20].copy_from_slice(&when.to_le_bytes());
        // The game's state (a profile has none).
        if !name.starts_with("Player") {
            b[24..28].copy_from_slice(&[0x00, 0x81, 0x5C, 0x1C]);
        }
        for u in name.encode_utf16() {
            b.extend_from_slice(&u.to_le_bytes());
        }
        b.resize(296, 0);
        b
    }

    fn save(root: &Path, container: &str, v: u32, name: Option<&str>, when: u32) {
        let d = root.join("7952987A").join("saves").join("0009000000000001").join("00000000-0000-0000-0000-00007952987a");
        let d = d.join(format!("{container}~0123456789abcdef")).join(format!("v{v}"));
        fs::create_dir_all(&d).unwrap();
        fs::write(d.join("0"), vec![1u8; 100]).unwrap();
        match name {
            Some(n) => {
                fs::write(d.join("manifest"), format!("{container} {container} Save Game Data Save Game Header")).unwrap();
                fs::write(d.join("1"), header(n, when)).unwrap();
            }
            None => fs::write(d.join("manifest"), format!("{container} {container} Settings")).unwrap(),
        }
    }

    #[test]
    fn headers_are_read() {
        assert_eq!(read_header(&header("(Autosave) Prologue", 1_796_749_631)), Some(("(Autosave) Prologue".to_string(), 1_796_749_631)));
        assert_eq!(read_header(&[0u8; 10]), None);
        let mut other = header("x", 1);
        other[0] = 7;
        assert_eq!(read_header(&other), None);
    }

    #[test]
    fn the_data_folder_is_chosen_as_the_start_does() {
        let local = Path::new("C:\\L");
        let (d, from) = data_dir("A=1;HLE_DATA_DIR=D:\\saves here ;B=2", None, local);
        assert_eq!((d, from), (PathBuf::from("D:\\saves here"), "Extra settings (HLE_DATA_DIR)"));
        if std::env::var_os("HLE_DATA_DIR").is_none() {
            assert_eq!(data_dir("", None, local).0, local.join("hle").join("data"));
        }
        assert_eq!(toml_value("[paths]\ndata_dir = \"D:\\\\x\" # mine\n", "data_dir").as_deref(), Some("D:\\\\x"));
    }

    #[test]
    fn saves_are_listed_found_backed_up_and_copied_in() {
        let root = std::env::temp_dir().join(format!("hle-saves-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let mine = root.join("mine");
        let other = root.join("pc").join("old-copy-data").join("data");
        save(&mine, "SARC0015", 3, Some("(Autosave) Mine"), 100);
        save(&other, "SARC0000", 1, Some("Old"), 50);
        save(&other, "SARC0000", 6, Some("Gone Fishing"), 300);
        save(&other, "SARC0015", 2, Some("(Autosave) Gone Fishing"), 200);
        save(&other, "SettingsProfileSettings", 1, None, 0);
        save(&other, "Player", 4, Some("Player"), 400);

        let p = read_place(&other, "7952987A");
        assert_eq!(p.saves.iter().map(|s| (s.container.as_str(), s.name.as_str(), s.when)).collect::<Vec<_>>(),
            [("SARC0000", "Gone Fishing", 300), ("SARC0015", "(Autosave) Gone Fishing", 200)]);
        assert!(p.profile);

        let until = std::time::Instant::now() + std::time::Duration::from_secs(10);
        let found = find_all(&[], &[(root.join("pc"), 4), (mine.clone(), 2)], until, &mine);
        assert_eq!(found.len(), 1);
        assert!(same(&found[0].data, &other));
        // Named by a start's log only (the search does not reach it): found too.
        let logs = root.join("logs");
        fs::create_dir_all(&logs).unwrap();
        let line = format!("title          7952987A, storage {}\\7952987A/storage (2048 MB)\n", other.display());
        fs::write(logs.join("run-20261208-180506.log"), format!("play.ps1 ...\n{line}")).unwrap();
        let known = from_logs(&logs, 50);
        assert_eq!(known.len(), 1);
        assert!(same(&known[0], &other));
        assert_eq!(find_all(&known, &[], until, &mine).len(), 1);

        let backups = root.join("backups");
        let kept = copy_in(&other, &mine, "7952987A", &backups, "20261208-190000").unwrap().unwrap();
        assert_eq!(read_place(&kept, "7952987A").saves[0].name, "(Autosave) Mine");
        assert_eq!(read_place(&mine, "7952987A").saves[0].name, "Gone Fishing");
        assert!(copy_in(&mine, &mine, "7952987A", &backups, "x").is_err());
        assert!(json(&read_place(&mine, "7952987A"), "the default", &found, &backups, None).starts_with(r#"{"kind":"saves""#));
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn the_last_backup_is_put_back() {
        let root = std::env::temp_dir().join(format!("hle-saves-restore-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (mine, backups) = (root.join("data"), root.join("save-backups"));
        assert_eq!(last_backup(&backups, "7952987A"), None);

        // Two backups made with Back up now, then the saves go on; a folder put there by hand and a
        // backup made before a copy are newer, but not the last one Back up now made.
        save(&mine, "SARC0000", 1, Some("First"), 100);
        back_up(&mine, "7952987A", &backups, "20261208-100000").unwrap();
        save(&mine, "SARC0000", 2, Some("Second"), 200);
        back_up(&mine, "7952987A", &backups, "20261208-110000").unwrap();
        save(&mine, "SARC0000", 3, Some("Third"), 300);
        back_up(&mine, "7952987A", &backups, "20261208-120000-before-copy").unwrap();
        back_up(&mine, "7952987A", &backups, "20261208-1300-by-hand").unwrap();
        let last = last_backup(&backups, "7952987A").unwrap();
        assert!(same(&last.data, &backups.join("20261208-110000")));
        assert_eq!(last.saves[0].name, "Second");
        assert!(json(&read_place(&mine, "7952987A"), "the default", &[], &backups, Some(&last)).contains(r#""last":{"data""#));
        // With no title known yet, the one in the backup.
        assert_eq!(last_backup(&backups, "").map(|p| p.title), Some("7952987A".to_string()));

        // Put back: the saves of now are backed up first, then the backup's are the ones in use.
        let Restored::Done(Some(kept)) = restore(&last.data, &mine, "7952987A", &backups, "20261208-140000").unwrap() else {
            panic!("not put back");
        };
        assert!(kept.ends_with("20261208-140000-before-restore"));
        assert_eq!(read_place(&kept, "7952987A").saves[0].name, "Third");
        assert_eq!(read_place(&mine, "7952987A").saves[0].name, "Second");
        // That backup is not the last one Back up now made: Restore again puts back the same.
        assert!(same(&last_backup(&backups, "7952987A").unwrap().data, &last.data));
        assert_eq!(restore(&last.data, &mine, "7952987A", &backups, "20261208-150000"), Ok(Restored::Same));
        assert!(!backups.join("20261208-150000-before-restore").exists());
        // Only a folder in the backups.
        assert!(restore(&mine, &mine, "7952987A", &backups, "x").is_err());
        assert!(restore(&backups.join("..").join("data"), &mine, "7952987A", &backups, "x").is_err());
        let _ = fs::remove_dir_all(&root);
    }

    /// The slots of a place: (container, name) by container.
    fn slots(data: &Path) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = read_place(data, "7952987A").saves.into_iter().map(|s| (s.container, s.name)).collect();
        v.sort();
        v
    }

    #[test]
    fn saves_move_change_places_and_come_in_from_elsewhere() {
        // The engine's own names (xgamesave.rs), as on a real PC.
        assert_eq!(container_dir("SARC0000"), "SARC0000~f3a9b4e1a0576c96");
        assert_eq!(container_dir("SARC0015"), "SARC0015~f3ad35e1a05a7da0");
        assert!(is_slot("SARC0015") && is_slot("sarc0003") && !is_slot("SARC0016") && !is_slot("Player") && !is_slot("SARC00+1"));

        let root = std::env::temp_dir().join(format!("hle-saves-slots-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (mine, other, backups) = (root.join("data"), root.join("other"), root.join("save-backups"));
        save(&mine, "SARC0015", 7, Some("(Autosave) Coffee"), 300);
        save(&mine, "SARC0000", 2, Some("Manual"), 200);
        save(&mine, "Player", 1, Some("Player"), 100);
        save(&other, "SARC0004", 9, Some("Night"), 50);
        let name = |n: &str| n.to_string();

        // To a free slot: it moves, its folder and manifest named for it; the backup has it as before.
        let kept = slot_move(&mine, "7952987A", "SARC0000", "SARC0003", &backups, "20261217-150000").unwrap();
        assert_eq!(slots(&mine), [(name("SARC0003"), name("Manual")), (name("SARC0015"), name("(Autosave) Coffee"))]);
        let moved = find_container(&mine.join("7952987A").join("saves"), "SARC0003").unwrap();
        assert!(moved.ends_with(container_dir("SARC0003")));
        assert!(fs::read_to_string(moved.join("v2").join("manifest")).unwrap().starts_with("SARC0003 SARC0003 "));
        assert_eq!(slots(&kept), [(name("SARC0000"), name("Manual")), (name("SARC0015"), name("(Autosave) Coffee"))]);

        // To one taken: the two change places.
        slot_move(&mine, "7952987A", "SARC0015", "SARC0003", &backups, "20261217-150100").unwrap();
        assert_eq!(slots(&mine), [(name("SARC0003"), name("(Autosave) Coffee")), (name("SARC0015"), name("Manual"))]);
        assert!(slot_move(&mine, "7952987A", "SARC0007", "SARC0001", &backups, "x").is_err());
        assert!(slot_move(&mine, "7952987A", "SARC0003", "Player", &backups, "y").is_err());

        // From another folder into a slot taken: what was there goes (it is in the backup).
        let kept = slot_put((&other, "7952987A", "SARC0004"), &mine, "7952987A", "SARC0015", &backups, "20261217-150200").unwrap().unwrap();
        assert_eq!(slots(&mine), [(name("SARC0003"), name("(Autosave) Coffee")), (name("SARC0015"), name("Night"))]);
        let put = find_container(&mine.join("7952987A").join("saves"), "SARC0015").unwrap();
        assert!(put.ends_with(container_dir("SARC0015")) && put.join("v1").join("manifest").is_file());
        assert_eq!(slots(&kept)[1], (name("SARC0015"), name("Manual")));
        // The source is left as it was; from the folder in use itself, a copy.
        assert_eq!(slots(&other), [(name("SARC0004"), name("Night"))]);
        slot_put((&mine, "7952987A", "SARC0003"), &mine, "7952987A", "SARC0010", &backups, "20261217-150300").unwrap();
        assert_eq!(slots(&mine).len(), 3);
        assert!(slot_put((&mine, "7952987A", "SARC0010"), &mine, "7952987A", "SARC0010", &backups, "z").is_err());
        // Nothing left half done: no folder the engine would not read.
        let home = slots_home(&mine.join("7952987A").join("saves")).unwrap();
        assert!(fs::read_dir(&home).unwrap().flatten().all(|e| e.file_name().to_string_lossy().contains('~')));

        // The history: the saves of now, then those only in the backups ("Manual", gone from the
        // slots), each once although every backup has the coffee one; newest first.
        let h = history(&read_place(&mine, "7952987A"), &backups, 50);
        let seen: Vec<(&str, bool)> = h.iter().map(|p| (p.save.name.as_str(), p.now)).collect();
        assert_eq!(seen, [("(Autosave) Coffee", true), ("(Autosave) Coffee", true), ("Manual", false), ("Night", true)]);
        assert!(h[2].data.starts_with(&backups));
        assert!(history_json(&h).starts_with(r#"[{"data":"#));
        let _ = fs::remove_dir_all(&root);
    }
}
