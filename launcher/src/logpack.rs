//! The tester's log pack: the game's own files of one start, cleaned, in one zip on the Desktop, for
//! the tester to send by hand (Lab › Send a test, or Settings › Logs and help: Make the log pack). Nothing is sent from here.
//!
//! - **Only the game's own files**: the run log, the frame times written during that start, the game's
//!   report beside the log (`report-<stamp>.md`) and a short `about.txt`. Never saves or anything else.
//! - **Cleaned**: every line loses this PC's folders (user profile, local app data, temp, the copy's
//!   folder, the game's folder), any `X:\Users\<name>`, the Windows user, PC and domain names, IP and
//!   MAC addresses and e-mail addresses (`Scrub`).
//! - **Small**: a log over `LOG_CAP` keeps its head and its end; the zip (Windows' own `tar.exe`) is cut
//!   further until it is under `ZIP_CAP`, small enough for a mail or a chat.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// A log above this keeps its first quarter and its last three quarters of it.
pub const LOG_CAP: usize = 48 << 20;
/// The zip is cut until it is under this.
pub const ZIP_CAP: u64 = 20 << 20;

// ---------------------------------------------------------------------------------------------
// Cleaning

/// What is taken out of every line, found on this PC.
#[derive(Debug, Default, Clone)]
pub struct Scrub {
    /// Folders, each with its stand-in, longest first.
    pub folders: Vec<(String, String)>,
    /// Whole words (user, PC, domain names), each with its stand-in.
    pub words: Vec<(String, String)>,
}

impl Scrub {
    /// From this PC's environment, the copy's folder and the game's folder.
    pub fn here(repo: Option<&Path>, game: Option<&Path>) -> Self {
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.trim().is_empty());
        let mut folders = Vec::new();
        for (k, stand) in [("LOCALAPPDATA", "<localappdata>"), ("APPDATA", "<appdata>"), ("TEMP", "<temp>"), ("TMP", "<temp>"), ("USERPROFILE", "<home>"), ("OneDrive", "<onedrive>")] {
            if let Some(v) = env(k) {
                folders.push((v, stand.to_string()));
            }
        }
        if let Some(r) = repo {
            folders.push((r.to_string_lossy().into_owned(), "<hle>".to_string()));
        }
        if let Some(g) = game {
            folders.push((g.to_string_lossy().into_owned(), "<game>".to_string()));
        }
        let mut words = Vec::new();
        for (k, stand) in [("USERNAME", "<user>"), ("COMPUTERNAME", "<pc>"), ("USERDOMAIN", "<pc>")] {
            if let Some(v) = env(k) {
                words.push((v, stand.to_string()));
            }
        }
        // The profile folder's own name, when it is not the user name.
        if let Some(p) = env("USERPROFILE")
            && let Some(n) = Path::new(&p).file_name()
        {
            words.push((n.to_string_lossy().into_owned(), "<user>".to_string()));
        }
        Self::new(folders, words)
    }

    pub fn new(folders: Vec<(String, String)>, words: Vec<(String, String)>) -> Self {
        let mut f: Vec<(String, String)> = folders
            .into_iter()
            .map(|(p, s)| (p.trim_end_matches(['\\', '/']).to_string(), s))
            .filter(|(p, _)| p.len() >= 4)
            .collect();
        f.sort_by_key(|x| std::cmp::Reverse(x.0.len()));
        f.dedup_by(|a, b| a.0.eq_ignore_ascii_case(&b.0));
        let mut w: Vec<(String, String)> = words.into_iter().filter(|(n, _)| n.chars().count() >= 3).collect();
        w.sort_by_key(|x| std::cmp::Reverse(x.0.len()));
        Scrub { folders: f, words: w }
    }

    /// One line, cleaned.
    pub fn line(&self, line: &str) -> String {
        let mut s = line.to_string();
        for (p, stand) in &self.folders {
            s = replace_ci(&s, p, stand);
            s = replace_ci(&s, &p.replace('\\', "/"), stand);
            s = replace_ci(&s, &p.replace('\\', "\\\\"), stand);
        }
        s = users_folders(&s);
        for (n, stand) in &self.words {
            s = replace_word_ci(&s, n, stand);
        }
        s = emails(&s);
        s = ipv4(&s);
        mac(&s)
    }

    /// A whole file's text, cleaned line by line.
    pub fn text(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        for l in text.split_inclusive('\n') {
            let (body, end) = match l.strip_suffix("\r\n") {
                Some(b) => (b, "\r\n"),
                None => l.strip_suffix('\n').map_or((l, ""), |b| (b, "\n")),
            };
            out.push_str(&self.line(body));
            out.push_str(end);
        }
        out
    }
}

/// `needle` replaced by `with` wherever it is, ASCII case ignored.
fn replace_ci(hay: &str, needle: &str, with: &str) -> String {
    if needle.is_empty() || hay.len() < needle.len() {
        return hay.to_string();
    }
    let lower = hay.to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(hay.len());
    let mut from = 0;
    while let Some(i) = lower[from..].find(&n) {
        out.push_str(&hay[from..from + i]);
        out.push_str(with);
        from += i + n.len();
    }
    out.push_str(&hay[from..]);
    out
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_'
}

/// As `replace_ci`, only where `needle` is a word of its own.
fn replace_word_ci(hay: &str, needle: &str, with: &str) -> String {
    let lower = hay.to_ascii_lowercase();
    let n = needle.to_ascii_lowercase();
    let mut out = String::with_capacity(hay.len());
    let mut from = 0;
    let mut at = 0;
    while let Some(i) = lower[at..].find(&n) {
        let s = at + i;
        let e = s + n.len();
        let before = hay[..s].chars().next_back().is_none_or(|c| !is_word(c));
        let after = hay[e..].chars().next().is_none_or(|c| !is_word(c));
        if before && after {
            out.push_str(&hay[from..s]);
            out.push_str(with);
            from = e;
        }
        at = e;
    }
    out.push_str(&hay[from..]);
    out
}

/// `X:\Users\<name>` (either slash) becomes `X:\Users\<user>`, for any account.
fn users_folders(s: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut at = 0;
    while let Some(i) = lower[at..].find("users") {
        let u = at + i;
        let sep_before = u > 0 && matches!(s.as_bytes()[u - 1], b'\\' | b'/');
        let rest = &s[u + 5..];
        let sep_after = rest.starts_with(['\\', '/']);
        at = u + 5;
        if !(sep_before && sep_after) {
            continue;
        }
        // Past every separator (doubled in JSON).
        let name_from = u + 5 + rest.len() - rest.trim_start_matches(['\\', '/']).len();
        let name_len = s[name_from..].find(['\\', '/', '"', '\'', ';', ' ', '\t', ',', ')', ']', '>']).unwrap_or(s.len() - name_from);
        let name = &s[name_from..name_from + name_len];
        if name.is_empty() || name.starts_with('<') || ["public", "default", "all users"].contains(&name.to_ascii_lowercase().as_str()) {
            continue;
        }
        out.push_str(&s[from..name_from]);
        out.push_str("<user>");
        from = name_from + name_len;
        at = from;
    }
    out.push_str(&s[from..]);
    out
}

/// `a.b.c.d` with each part 0-255 (not part of a longer dotted number) becomes `<ip>`; 127.0.0.1
/// and 0.0.0.0 stay.
fn ipv4(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut i = 0;
    while i < b.len() {
        if b[i].is_ascii_digit() && (i == 0 || !(b[i - 1].is_ascii_digit() || b[i - 1] == b'.')) {
            let mut j = i;
            let mut parts = 0;
            let mut ok = true;
            loop {
                let st = j;
                while j < b.len() && b[j].is_ascii_digit() {
                    j += 1;
                }
                if j == st || j - st > 3 || !s[st..j].parse::<u16>().is_ok_and(|v| v <= 255) {
                    ok = false;
                    break;
                }
                parts += 1;
                if parts == 4 || j >= b.len() || b[j] != b'.' || !b.get(j + 1).is_some_and(u8::is_ascii_digit) {
                    break;
                }
                j += 1;
            }
            let longer = j < b.len() && (b[j].is_ascii_digit() || (b[j] == b'.' && b.get(j + 1).is_some_and(u8::is_ascii_digit)));
            if ok && parts == 4 && !longer && !matches!(&s[i..j], "127.0.0.1" | "0.0.0.0") {
                out.push_str(&s[from..i]);
                out.push_str("<ip>");
                from = j;
            }
            i = j.max(i + 1);
        } else {
            i += 1;
        }
    }
    out.push_str(&s[from..]);
    out
}

/// Six hex pairs joined by `:` or `-` become `<mac>`.
fn mac(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut i = 0;
    while i + 17 <= b.len() {
        let sep = b[i + 2];
        let looks = (sep == b':' || sep == b'-')
            && (0..6).all(|k| b[i + k * 3].is_ascii_hexdigit() && b[i + k * 3 + 1].is_ascii_hexdigit())
            && (0..5).all(|k| b[i + k * 3 + 2] == sep)
            && (i == 0 || !b[i - 1].is_ascii_hexdigit())
            && b.get(i + 17).is_none_or(|c| !c.is_ascii_hexdigit() && *c != sep);
        if looks {
            out.push_str(&s[from..i]);
            out.push_str("<mac>");
            i += 17;
            from = i;
        } else {
            i += 1;
        }
    }
    out.push_str(&s[from..]);
    out
}

/// `name@host.tld` becomes `<email>`.
fn emails(s: &str) -> String {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-' | '+');
    let mut out = String::with_capacity(s.len());
    let mut from = 0;
    let mut at = 0;
    while let Some(i) = s[at..].find('@') {
        let a = at + i;
        let start = s[..a].rfind(|c: char| !ok(c)).map_or(0, |p| p + s[p..].chars().next().map_or(1, char::len_utf8));
        let end = s[a + 1..].find(|c: char| !ok(c)).map_or(s.len(), |p| a + 1 + p);
        let host = s[a + 1..end].trim_end_matches('.');
        at = a + 1;
        // A real domain ends in letters (not `crate@1.2.3`).
        let tld = host.rsplit_once('.').map_or("", |(_, t)| t);
        if start < a && !host.starts_with('.') && tld.len() >= 2 && tld.bytes().all(|c| c.is_ascii_alphabetic()) {
            out.push_str(&s[from..start]);
            out.push_str("<email>");
            from = a + 1 + host.len();
            at = from;
        }
    }
    out.push_str(&s[from..]);
    out
}

/// A log's text as it may be sent: over `cap` bytes, its first quarter and its last three quarters,
/// cut at line ends, with a line that says so.
pub fn capped(bytes: &[u8], cap: usize) -> String {
    if bytes.len() <= cap {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let head_end = bytes[..cap / 4].iter().rposition(|&c| c == b'\n').map_or(cap / 4, |p| p + 1);
    let tail_from = bytes.len() - cap * 3 / 4;
    let tail_from = bytes[tail_from..].iter().position(|&c| c == b'\n').map_or(tail_from, |p| tail_from + p + 1);
    format!(
        "{}\r\n[hle-launcher: {} bytes of the middle left out to keep the log small]\r\n{}",
        String::from_utf8_lossy(&bytes[..head_end]),
        tail_from - head_end,
        String::from_utf8_lossy(&bytes[tail_from..])
    )
}

// ---------------------------------------------------------------------------------------------
// What is packed

/// The stamp at the end of a start's log name (`run-<stamp>.log`, or the temporary
/// `hle-launcher-<pid>-<stamp>.log` without Log file); None for the caches' own (`-caches.log`).
pub fn run_stamp(log: &Path) -> Option<String> {
    let n = log.file_name()?.to_str()?.strip_suffix(".log")?;
    let s = n.get(n.len().checked_sub(15)?..)?;
    let ok = s.len() == 15 && s.as_bytes()[8] == b'-' && s.bytes().enumerate().all(|(i, c)| i == 8 || c.is_ascii_digit());
    ok.then(|| s.to_string())
}

/// The frame-time files written since `began` in the logs folder.
pub fn frame_files(logs: &Path, began: SystemTime) -> Vec<PathBuf> {
    fs::read_dir(logs)
        .map(|d| {
            d.filter_map(|e| e.ok())
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().to_ascii_lowercase();
                    n.starts_with("frametimes-") && n.ends_with(".txt")
                })
                .filter(|e| e.metadata().and_then(|m| m.modified()).is_ok_and(|t| t >= began))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

/// `report-<x>.md` beside `run-<x>.log` (or beside any other log name, `report-<name>.md`), if there.
pub fn report_beside(log: &Path) -> Option<PathBuf> {
    let report = crate::report::path_beside(log);
    report.is_file().then_some(report)
}

/// The files of one start, cleaned, in a folder of their own (`dir`), ready to be packed. The log is
/// named after `stamp` whatever its own name (a start without Log file has a temporary one).
pub fn stage(dir: &Path, log: &Path, frames: &[PathBuf], stamp: &str, scrub: &Scrub, cap: usize, about: &str) -> std::io::Result<()> {
    let _ = fs::remove_dir_all(dir);
    fs::create_dir_all(dir)?;
    let bytes = fs::read(log)?;
    fs::write(dir.join(format!("run-{stamp}.log")), scrub.text(&capped(&bytes, cap)))?;
    for f in frames {
        if let (Some(name), Ok(b)) = (f.file_name(), fs::read(f)) {
            fs::write(dir.join(name), scrub.text(&capped(&b, cap / 4)))?;
        }
    }
    // The game's report beside the log, if there is one (`watch` writes it when the start ends).
    if let Some(report) = report_beside(log)
        && let Ok(b) = fs::read(&report)
    {
        fs::write(dir.join(format!("report-{stamp}.md")), scrub.text(&capped(&b, cap / 4)))?;
    }
    fs::write(dir.join("about.txt"), scrub.text(about))?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// Packing (Windows)

#[cfg(windows)]
mod pack {
    use super::*;
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// `dir`'s files into `zip`, by Windows' own `tar.exe` (`-a`: the format from the name). Each file is
    /// named: given the folder (`.`), tar writes `./name`, and Explorer shows such a zip as empty.
    fn tar_zip(dir: &Path, zip: &Path) -> Result<u64, String> {
        let mut names: Vec<_> = fs::read_dir(dir)
            .map_err(|e| format!("the files to pack could not be listed: {e}"))?
            .flatten()
            .filter(|f| f.path().is_file())
            .map(|f| f.file_name())
            .collect();
        names.sort();
        if names.is_empty() {
            return Err("there is no file to pack".to_owned());
        }
        let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
        let tar = windows.join("System32").join("tar.exe");
        let _ = fs::remove_file(zip);
        let out = Command::new(&tar)
            .arg("-a")
            .arg("-cf")
            .arg(zip)
            .arg("-C")
            .arg(dir)
            .args(&names)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .creation_flags(CREATE_NO_WINDOW)
            .output()
            .map_err(|e| format!("tar.exe did not start: {e}"))?;
        if !out.status.success() {
            return Err(format!("tar.exe: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        fs::metadata(zip).map(|m| m.len()).map_err(|e| e.to_string())
    }

    /// The pack of the start that wrote `log`, as `hle-logs-<stamp>.zip` in `to` (the Desktop): its
    /// path and size. The frame times are those written since the log was made.
    pub fn make(to: &Path, logs: &Path, log: &Path, scrub: &Scrub, about: &str) -> Result<(PathBuf, u64), String> {
        let stamp = run_stamp(log).ok_or_else(|| "No start of the game to pack yet.".to_string())?;
        let began = fs::metadata(log).and_then(|m| m.created()).unwrap_or(SystemTime::UNIX_EPOCH);
        let frames = frame_files(logs, began);
        let stage_dir = std::env::temp_dir().join(format!("hle-launcher-pack-{}-{stamp}", std::process::id()));
        let zip = to.join(format!("hle-logs-{stamp}.zip"));
        let mut cap = LOG_CAP;
        let result = loop {
            if let Err(e) = stage(&stage_dir, log, &frames, &stamp, scrub, cap, about) {
                break Err(format!("The log could not be read: {e}"));
            }
            match tar_zip(&stage_dir, &zip) {
                Ok(n) if n <= ZIP_CAP => break Ok((zip.clone(), n)),
                Ok(_) if cap > 2 << 20 => cap /= 3,
                Ok(n) => break Err(format!("Still {n} bytes packed, over the limit.")),
                Err(e) => break Err(e),
            }
        };
        let _ = fs::remove_dir_all(&stage_dir);
        if result.is_err() {
            let _ = fs::remove_file(&zip);
        }
        result
    }
}

#[cfg(windows)]
pub use pack::make;

#[cfg(test)]
mod tests {
    use super::*;

    fn scrub() -> Scrub {
        Scrub::new(
            vec![
                ("C:\\Users\\Mario\\AppData\\Local".into(), "<localappdata>".into()),
                ("C:\\Users\\Mario".into(), "<home>".into()),
                ("D:\\Giochi\\Mario stuff\\hle".into(), "<hle>".into()),
            ],
            vec![("Mario".into(), "<user>".into()), ("MARIO-PC".into(), "<pc>".into()), ("ab".into(), "<x>".into())],
        )
    }

    #[test]
    fn folders_and_names_go() {
        let s = scrub();
        assert_eq!(s.line("storage C:\\Users\\mario\\AppData\\Local\\hle\\data"), "storage <localappdata>\\hle\\data");
        assert_eq!(s.line("FSR_PATH=C:/Users/Mario/x"), "FSR_PATH=<home>/x");
        assert_eq!(s.line("searched=D:\\Giochi\\Mario stuff\\hle\\target\\controls.ini"), "searched=<hle>\\target\\controls.ini");
        assert_eq!(s.line("{\"p\":\"C:\\\\Users\\\\Mario\\\\x\"}"), "{\"p\":\"<home>\\\\x\"}");
        assert_eq!(s.line("host MARIO-PC user Mario, Marios stays"), "host <pc> user <user>, Marios stays");
        // Short names are never taken: "ab" would eat words.
        assert_eq!(s.line("ab cab"), "ab cab");
        // Any other account's folder.
        assert_eq!(s.line("E:\\Users\\Luigi\\Desktop and C:/Users/Public/x"), "E:\\Users\\<user>\\Desktop and C:/Users/Public/x");
        assert_eq!(s.line(r#""E:\\Users\\Luigi\\x""#), r#""E:\\Users\\<user>\\x""#);
    }

    #[test]
    fn addresses_go() {
        let s = Scrub::default();
        assert_eq!(s.line("peer 192.168.1.20:3074 and 127.0.0.1"), "peer <ip>:3074 and 127.0.0.1");
        assert_eq!(s.line("os Windows 10.0 build 26300, v1.2.3.4.5, 300.1.1.1"), "os Windows 10.0 build 26300, v1.2.3.4.5, 300.1.1.1");
        assert_eq!(s.line("mac 0A:1b:2C:3d:4E:5f, mac2 00-11-22-33-44-55"), "mac <mac>, mac2 <mac>");
        assert_eq!(s.line("mail mario.rossi+x@example.com. Then a@b stays"), "mail <email>. Then a@b stays");
        assert_eq!(s.line("windows@0.62.2"), "windows@0.62.2");
    }

    /// The names in a zip, from its central directory (`PK\1\2`: 46 bytes, the name's length at 28).
    #[cfg(windows)]
    fn names_in(zip: &[u8]) -> Vec<String> {
        let mut names = Vec::new();
        let mut at = 0;
        while let Some(i) = zip[at..].windows(4).position(|w| w == b"PK\x01\x02") {
            let h = at + i;
            let len = usize::from(u16::from_le_bytes([zip[h + 28], zip[h + 29]]));
            names.push(String::from_utf8_lossy(&zip[h + 46..h + 46 + len]).into_owned());
            at = h + 46 + len;
        }
        names
    }

    /// Explorer shows a zip whose names start with `./` as empty: the pack has each file's bare name.
    #[cfg(windows)]
    #[test]
    fn the_pack_has_bare_names() {
        let dir = std::env::temp_dir().join(format!("hle-launcher-pack-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let log = dir.join("run-20261213-025253.log");
        fs::write(&log, "a line\n").unwrap();
        fs::write(dir.join("report-20261213-025253.md"), "# How the game went\n").unwrap();
        let (zip, size) = make(&dir, &dir, &log, &Scrub::default(), "about").unwrap();
        let bytes = fs::read(&zip).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(size, bytes.len() as u64);
        assert_eq!(names_in(&bytes), ["about.txt", "report-20261213-025253.md", "run-20261213-025253.log"]);
    }

    #[test]
    fn line_ends_are_kept() {
        let s = scrub();
        assert_eq!(s.text("a Mario\r\nb\nc"), "a <user>\r\nb\nc");
    }

    #[test]
    fn long_logs_keep_head_and_end() {
        let mut b = Vec::new();
        for i in 0..1000 {
            b.extend_from_slice(format!("line {i}\n").as_bytes());
        }
        let t = capped(&b, 400);
        assert!(t.starts_with("line 0\n"));
        assert!(t.trim_end().ends_with("line 999"));
        assert!(t.contains("left out"));
        assert!(t.len() < 600);
        assert_eq!(capped(b"short", 400), "short");
    }

    #[test]
    fn run_stamps() {
        assert_eq!(run_stamp(Path::new("C:\\l\\run-20261209-111256.log")).as_deref(), Some("20261209-111256"));
        assert_eq!(run_stamp(Path::new("run-20261209-111256-caches.log")), None);
        assert_eq!(run_stamp(Path::new("hle-launcher-12-20261209-111256.log")).as_deref(), Some("20261209-111256"));
    }
}
