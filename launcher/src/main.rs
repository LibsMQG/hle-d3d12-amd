//! `hle-launcher`: the start window as a program of its own.
//!
//! A WebView2 page (`src/ui/index.html`, built into the exe with the choices `scripts\launcher.ps1
//! -Spec` names, `src/ui/spec.json`) over `scripts\launcher.ps1`, which stays the engine: Start runs
//! `launcher.ps1 -Run`, the page asks `launcher.ps1 -Facts`, `-Memory`, `-Caches` and `-Plan` what is
//! found and checked, and the choices go to `%LOCALAPPDATA%\hle\launcher.ini` (`-Settings <file>` for
//! another one). `launcher.ps1` with no switch opens this window.
//!
//! While the title runs, the bars of the caches made ahead are read from their state file only until
//! they are done; then one thread waits on the start's process and reads the PC's commit once a
//! second (the Memory tab's measurement, two cheap calls). The page is not shown while the window is
//! minimized. The page cannot navigate anywhere. The internet is reached only for AMD's DLLs (when
//! asked) and for updates: at the opening the public repository's newest commit is compared with
//! `COMMIT` (`launcher.ps1 -UpdateCheck`, git over https, no account), and only after the user says
//! yes is it pulled and built (`launcher.ps1 -Update`), then this program restarts itself.
//!
//!   hle-launcher.exe [-Settings <file>] [-After <pid>]   (-After: an update's restart)
//!   hle-launcher.exe -Uninstall                          asks, then removes this ready-made copy (its
//!                                                        folder, shortcut and installed-apps entry;
//!                                                        saves and settings in %LOCALAPPDATA%\hle stay)
//!   hle-launcher.exe -Shot <png> [-Page <name>] [-Expert]   photographs the window and closes (a check;
//!                                                            what the page found wrong in <png>.txt)
#![cfg_attr(not(test), windows_subsystem = "windows")]

mod lab;
#[cfg_attr(not(windows), allow(dead_code))]
mod launch;
mod report;
mod saves;
#[cfg(windows)]
mod setup;
mod logpack;
mod pad;
mod drivercache;
mod nvheap;
mod sysinfo;
#[cfg(windows)]
mod window;

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// The page, and the choices it is built from (`launcher.ps1 -Spec`; a test checks they are the same).
const PAGE: &str = include_str!("ui/index.html");
const SPEC: &str = include_str!("ui/spec.json");
/// Where the page takes the choices.
const SPEC_MARK: &str = "/*SPEC*/null";
/// The window's words in Italian (LauncherLanguage=it), and where the page takes them.
const LANG_IT: &str = include_str!("ui/lang-it.json");
const LANG_IT_MARK: &str = "/*LANG_IT*/null";
/// Where the page takes the Lab's settings (`lab.rs`).
const LAB_MARK: &str = "/*LAB*/null";
/// Where the page takes the Lab's engine tests (`lab.rs`, `ui/engine-tests.json`).
const ENGINE_MARK: &str = "/*ENGINE*/null";
/// Where the page takes what the Lab's settings did when tried here (`lab.rs`, `ui/lab-tried.json`).
const TRIED_MARK: &str = "/*TRIED*/null";

/// The page with the choices, the Italian words and the Lab's settings in it.
fn page() -> String {
    PAGE.replacen(SPEC_MARK, SPEC.trim(), 1).replacen(LANG_IT_MARK, LANG_IT.trim(), 1).replacen(LAB_MARK, lab::LAB.trim(), 1)
        .replacen(ENGINE_MARK, lab::ENGINE.trim(), 1)
        .replacen(TRIED_MARK, lab::TRIED.trim(), 1)
}

/// What the program was started with.
#[derive(Debug, Default, PartialEq)]
struct Args {
    /// `-Settings <file>`: the choices in that file, not `%LOCALAPPDATA%\hle\launcher.ini`.
    settings: Option<PathBuf>,
    /// `-Shot <png>`: photograph the window and close.
    shot: Option<PathBuf>,
    /// `-Page <name>`: the page shown first (with `-Shot`).
    page: String,
    /// `-Expert`: every setting shown (with `-Shot`).
    expert: bool,
    /// `-After <pid>`: started by an update; waits for the window it replaces to close first.
    after: Option<u32>,
    /// `-Uninstall`: asks, then removes this ready-made copy (Windows' installed apps start it so).
    uninstall: bool,
    /// `-UninstallNow <folder>`: the removal itself, by a copy of this exe outside the folder.
    uninstall_now: Option<PathBuf>,
}

/// The commit this exe was built from (`build.rs`), or "unknown".
const COMMIT: &str = env!("HLE_LAUNCHER_COMMIT");

/// `powershell.exe -NoProfile`, allowed to run this repository's scripts on any PC: Windows' client
/// default (Restricted) runs none, and RemoteSigned refuses an unsigned .ps1 that came from the internet
/// (the release zip passes the download's mark on to its files). The allowance is PowerShell's Process
/// scope, its `PSExecutionPolicyPreference` variable in the child's environment (what
/// `Set-ExecutionPolicy -Scope Process` sets), not a switch on its command line; the PowerShell it starts
/// in turn inherits it. A policy set by Group Policy still wins, as it would over the switch.
pub(crate) fn powershell() -> std::process::Command {
    let mut c = std::process::Command::new("powershell.exe");
    c.env("PSExecutionPolicyPreference", "Bypass").arg("-NoProfile");
    c
}

fn parse_args(mut args: impl Iterator<Item = String>) -> Result<Args, String> {
    let mut a = Args::default();
    while let Some(arg) = args.next() {
        let name = arg.trim_start_matches(['-', '/']).to_ascii_lowercase();
        let mut value = || args.next().ok_or_else(|| format!("{arg} needs a value"));
        match name.as_str() {
            "settings" => a.settings = Some(PathBuf::from(value()?)),
            "shot" => a.shot = Some(PathBuf::from(value()?)),
            "page" => a.page = value()?,
            "expert" => a.expert = true,
            "after" => a.after = Some(value()?.trim().parse().map_err(|_| format!("{arg} needs a process id"))?),
            "uninstall" => a.uninstall = true,
            "uninstallnow" => a.uninstall_now = Some(PathBuf::from(value()?)),
            _ => return Err(format!("Not known: {arg}. Known: -Settings <file>, -Shot <png> [-Page <name>] [-Expert], -After <pid>, -Uninstall.")),
        }
    }
    Ok(a)
}

/// Where things are kept.
#[derive(Debug)]
struct Paths {
    /// `%LOCALAPPDATA%\hle\launcher.ini`, or `-Settings`.
    settings: PathBuf,
    /// Whether `settings` was given with `-Settings` (then it must be there: `read_choices`).
    settings_given: bool,
    /// `%LOCALAPPDATA%\hle\logs`: the starts' output with Log file on.
    logs: PathBuf,
    /// WebView2's own data (its caches; no cookies or sign-ins: the page goes nowhere).
    webview: PathBuf,
    /// The page's own choices (Expert or not), apart from the start's.
    view: PathBuf,
    /// What the phases of the last starts took, Start to the game's window (`launch.rs`).
    phases: PathBuf,
    /// The repository folder: the one with `scripts\launcher.ps1`, up from the exe or here.
    repo: Option<PathBuf>,
}

impl Paths {
    fn new(args: &Args, local: &Path, exe: Option<&Path>, here: Option<&Path>) -> Self {
        let kept = local.join("hle");
        Paths {
            settings: args.settings.clone().unwrap_or_else(|| kept.join("launcher.ini")),
            settings_given: args.settings.is_some(),
            logs: kept.join("logs"),
            webview: kept.join(if args.shot.is_some() { "launcher-webview-shot" } else { "launcher-webview" }),
            view: kept.join("launcher-view.txt"),
            phases: kept.join("start-phases.txt"),
            repo: find_repo(exe, here),
        }
    }

    fn script(&self) -> Option<PathBuf> {
        self.repo.as_ref().map(|r| r.join("scripts").join("launcher.ps1"))
    }
}

/// The repository folder: the nearest one up from the exe (target\<build>\hle-launcher.exe) that has
/// `scripts\launcher.ps1`, else the working folder if it has it.
fn find_repo(exe: Option<&Path>, here: Option<&Path>) -> Option<PathBuf> {
    let has = |d: &Path| d.join("scripts").join("launcher.ps1").is_file();
    exe.and_then(|e| e.ancestors().skip(1).find(|d| has(d)).map(Path::to_path_buf))
        .or_else(|| here.filter(|h| has(h)).map(Path::to_path_buf))
}

/// A JSON string.
fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            // Below space, and the two line breaks JavaScript once did not take in a string.
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                let _ = write!(o, "\\u{:04x}", c as u32);
            }
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// A path as a JSON string.
fn json_path(p: &Path) -> String {
    json_str(&p.to_string_lossy())
}

/// The choices file's text. A file given with `-Settings` must be there and readable: its choices
/// are never replaced by the defaults without a word (a path cut at a space, unquoted, once started
/// a run with every choice at its default and its log in TEMP). The kept `launcher.ini` may be
/// missing: before the first change, the defaults are the choices.
fn read_choices(path: &Path, given: bool) -> Result<String, String> {
    // The file says nothing of its language here: Windows' display language decides.
    #[cfg(windows)]
    let it = italian("", &sysinfo::ui_language());
    #[cfg(not(windows))]
    let it = false;
    match std::fs::read_to_string(path) {
        Ok(text) => Ok(text),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && !given => Ok(String::new()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound && it => Err(format!(
            "Il file delle scelte dato con -Settings non c'è: {}\n\nNon è partito niente con le scelte di partenza al \
             suo posto. Controlla il percorso; uno con spazi va tra virgolette (-Settings \"D:\\La mia cartella\\run.ini\").",
            path.display()
        )),
        Err(e) if it => Err(format!(
            "Il file delle scelte {} non si legge ({e}).\n\nNon è partito niente con le scelte di partenza al suo posto.",
            path.display()
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(format!(
            "The choices file given with -Settings is not there: {}\n\nNothing was started with the default \
             choices in its place. Check the path; one with spaces must be in quotes \
             (-Settings \"D:\\My folder\\run.ini\").",
            path.display()
        )),
        Err(e) => Err(format!(
            "The choices file {} could not be read ({e}).\n\nNothing was started with the default choices in its place.",
            path.display()
        )),
    }
}

/// Italian for the window's own words: LauncherLanguage "it", or "auto" (or none) when Windows'
/// display language (`ui`, as "it-IT") is Italian.
pub(crate) fn italian(launcher_language: &str, ui: &str) -> bool {
    match launcher_language.trim() {
        "it" => true,
        "en" => false,
        _ => ui.trim().to_ascii_lowercase().starts_with("it"),
    }
}

/// What a settings file says of one choice: the last line that names it, as `launcher.ps1` reads it.
fn setting<'a>(settings: &'a str, key: &str) -> Option<&'a str> {
    settings
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim() == key)
        .map(|(_, v)| v.trim())
        .next_back()
}

/// Log file on (off is the first of its options, so the default): the start's output goes to the logs folder.
fn log_file_on(settings: &str) -> bool {
    setting(settings, "LogFile") == Some("on")
}

/// The last `n` lines with something on them, of the end of a log.
fn tail_lines(bytes: &[u8], n: usize) -> Vec<String> {
    let text = String::from_utf8_lossy(bytes);
    let mut lines: Vec<String> = text.lines().map(str::trim_end).filter(|l| !l.trim().is_empty()).map(String::from).collect();
    // The first one may be cut in two by where the end was read from.
    if lines.len() > n {
        lines.drain(..lines.len() - n);
    }
    lines
}

/// A JSON object written whole by `launcher.ps1` or `play.ps1`: passed on as it is when it looks like
/// one (no byte-order mark).
fn json_object(raw: &str) -> Option<&str> {
    let raw = raw.trim_start_matches('\u{feff}').trim();
    (raw.starts_with('{') && raw.ends_with('}')).then_some(raw)
}

/// The first string field so named of a JSON object, unescaped (enough for the flat answers of
/// `launcher.ps1`, such as the cache folder of `-Caches`).
fn json_string_field(json: &str, key: &str) -> Option<String> {
    let name = json_str(key);
    let mut from = 0;
    while let Some(i) = json[from..].find(&name) {
        from += i + name.len();
        let Some(rest) = json[from..].trim_start().strip_prefix(':') else { continue };
        return json_unquote(rest.trim_start().strip_prefix('"')?);
    }
    None
}

/// A JSON string's text, from after its opening quote to its closing one.
fn json_unquote(s: &str) -> Option<String> {
    let hex4 = |h: &str| h.get(..4).filter(|h| h.bytes().all(|b| b.is_ascii_hexdigit())).and_then(|h| u32::from_str_radix(h, 16).ok());
    let mut o = String::new();
    let mut rest = s;
    loop {
        let mut chars = rest.chars();
        let c = chars.next()?;
        rest = chars.as_str();
        if c == '"' {
            return Some(o);
        }
        if c != '\\' {
            o.push(c);
            continue;
        }
        let mut chars = rest.chars();
        let e = chars.next()?;
        rest = chars.as_str();
        match e {
            'n' => o.push('\n'),
            'r' => o.push('\r'),
            't' => o.push('\t'),
            'b' => o.push('\u{8}'),
            'f' => o.push('\u{c}'),
            'u' => {
                let mut u = hex4(rest)?;
                rest = &rest[4..];
                // A character past the first 65536 is two of them (a surrogate pair).
                if (0xD800..0xDC00).contains(&u)
                    && let Some(low) = rest.strip_prefix("\\u").and_then(hex4).filter(|l| (0xDC00..0xE000).contains(l))
                {
                    u = 0x10000 + ((u - 0xD800) << 10) + (low - 0xDC00);
                    rest = &rest[6..];
                }
                o.push(char::from_u32(u).unwrap_or('\u{fffd}'));
            }
            e => o.push(e),
        }
    }
}

/// Bytes of a log as text, in whole characters: a character cut at the end (half written, or half
/// read) is left for the next read, and the count is of the bytes taken; bytes that are no UTF-8 are
/// a replacement character each.
fn whole_utf8(bytes: &[u8]) -> (String, usize) {
    let mut text = String::with_capacity(bytes.len());
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(s) => {
                text.push_str(s);
                return (text, bytes.len());
            }
            Err(e) => {
                let (good, bad) = rest.split_at(e.valid_up_to());
                text.push_str(std::str::from_utf8(good).unwrap_or_default());
                let Some(n) = e.error_len() else { return (text, bytes.len() - bad.len()) };
                text.push('\u{fffd}');
                rest = &bad[n..];
            }
        }
    }
}

#[cfg(windows)]
fn main() {
    let args = match parse_args(std::env::args().skip(1)) {
        Ok(a) => a,
        Err(e) => {
            window::say(&e);
            std::process::exit(2);
        }
    };
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let exe = std::env::current_exe().ok();
    let here = std::env::current_dir().ok();
    let paths = Paths::new(&args, &local, exe.as_deref(), here.as_deref());
    if let Err(e) = read_choices(&paths.settings, paths.settings_given) {
        window::say(&e);
        std::process::exit(2);
    }
    std::process::exit(window::run(args, paths));
}

#[cfg(not(windows))]
fn main() {
    eprintln!("hle-launcher is a Windows program.");
    std::process::exit(1);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn italian_follows_the_choice_then_windows() {
        assert!(italian("it", "en-US"));
        assert!(!italian("en", "it-IT"));
        assert!(italian("auto", "it-IT"));
        assert!(italian("", "it-CH"));
        assert!(!italian("auto", "de-DE"));
    }

    #[test]
    fn a_choices_file_given_must_be_there_and_the_kept_one_may_be_missing() {
        let dir = std::env::temp_dir().join(format!("hle-launcher-choices-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let there = dir.join("run choices.ini");
        std::fs::write(&there, "LogFile=on\r\n").unwrap();
        // The path cut at its space, as an unquoted path arrives.
        let cut = dir.join("run");
        let read = (read_choices(&there, true), read_choices(&cut, true), read_choices(&cut, false), read_choices(&dir, true));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(read.0.as_deref(), Ok("LogFile=on\r\n"));
        assert!(read.1.as_ref().is_err_and(|e| (e.contains("not there") && e.contains("quotes")) || (e.contains("non c'è") && e.contains("virgolette"))), "{:?}", read.1);
        assert_eq!(read.2.as_deref(), Ok(""));
        // A folder is not a choices file: refused, not read as empty.
        assert!(read.3.is_err());
    }

    #[test]
    fn json_strings_are_escaped() {
        assert_eq!(json_str(r#"a"b\c"#), r#""a\"b\\c""#);
        assert_eq!(json_str("1\r\n2\t\u{1}\u{2028}"), r#""1\r\n2\t\u0001\u2028""#);
        assert_eq!(json_str("D:\\hle\\logs"), r#""D:\\hle\\logs""#);
        assert_eq!(json_str("è ✓"), "\"è ✓\"");
    }

    #[test]
    fn settings_are_read_as_launcher_ps1_reads_them() {
        let ini = "# comment\r\nLogFile=on\r\nExe= D:\\a b\\x.exe \r\nLogFile = off\r\n";
        assert_eq!(setting(ini, "LogFile"), Some("off"));
        assert_eq!(setting(ini, "Exe"), Some("D:\\a b\\x.exe"));
        assert_eq!(setting(ini, "Fps"), None);
        assert!(!log_file_on(ini));
        assert!(!log_file_on(""));
        assert!(log_file_on("LogFile=on\n"));
    }

    #[test]
    fn args() {
        let a = |s: &[&str]| parse_args(s.iter().map(|s| s.to_string()));
        assert_eq!(a(&[]).unwrap(), Args::default());
        let b = a(&["-settings", "x.ini", "-Shot", "s.png", "-Page", "display", "-Expert"]).unwrap();
        assert_eq!(b.settings, Some(PathBuf::from("x.ini")));
        assert_eq!(b.shot, Some(PathBuf::from("s.png")));
        assert_eq!((b.page.as_str(), b.expert), ("display", true));
        assert!(a(&["-Settings"]).is_err());
        assert!(a(&["-Run"]).is_err());
        assert_eq!(a(&["-After", "1234"]).unwrap().after, Some(1234));
        assert!(a(&["-After", "x"]).is_err());
    }

    #[test]
    fn the_commit_is_built_in() {
        assert!(COMMIT == "unknown" || (COMMIT.len() == 40 && COMMIT.bytes().all(|b| b.is_ascii_hexdigit())), "{COMMIT}");
    }

    #[test]
    fn tails_and_objects() {
        assert_eq!(tail_lines(b"cut line\n\na\r\n  \nb\nc\n", 3), ["a", "b", "c"]);
        assert_eq!(tail_lines(b"x", 3), ["x"]);
        assert_eq!(json_object("\u{feff}{\"Done\":true}\r\n"), Some("{\"Done\":true}"));
        assert_eq!(json_object("{\"Overall\":"), None);
        assert_eq!(json_object(""), None);
    }

    #[test]
    fn json_fields_are_read() {
        let j = r#"{"dir":"D:\\games\\a \"b\"\\hle","there":true,"name":  "caf\u00e8 \ud83d\ude00","n":1}"#;
        assert_eq!(json_string_field(j, "dir").as_deref(), Some(r#"D:\games\a "b"\hle"#));
        assert_eq!(json_string_field(j, "name").as_deref(), Some("caf\u{e8} \u{1f600}"));
        assert_eq!(json_string_field(j, "there"), None);
        assert_eq!(json_string_field(j, "nowhere"), None);
        assert_eq!(json_string_field(r#"{"a":"dir","dir":"x"}"#, "dir").as_deref(), Some("x"));
        assert_eq!(json_string_field(r#"{"dir":"cut"#, "dir"), None);
        let back = format!(r#"{{"dir":{}}}"#, json_str("D:\\a\tb \u{2028}"));
        assert_eq!(json_string_field(&back, "dir").as_deref(), Some("D:\\a\tb \u{2028}"));
    }

    #[test]
    fn logs_are_read_in_whole_characters() {
        assert_eq!(whole_utf8(b"x\xC3"), ("x".to_string(), 1));
        assert_eq!(whole_utf8("x\u{e8}".as_bytes()), ("x\u{e8}".to_string(), 3));
        assert_eq!(whole_utf8(&[0xff, b'a']), ("\u{fffd}a".to_string(), 2));
        assert_eq!(whole_utf8(b"a\xE2\x9C"), ("a".to_string(), 1));
        assert_eq!(whole_utf8(b""), (String::new(), 0));
    }

    #[test]
    fn the_page_takes_the_choices() {
        assert_eq!(PAGE.matches(SPEC_MARK).count(), 1);
        assert_eq!(PAGE.matches(LANG_IT_MARK).count(), 1);
        assert_eq!(PAGE.matches(LAB_MARK).count(), 1);
        assert!(!lab::LAB.to_ascii_lowercase().contains("</script"));
        let p = page();
        assert!(!p.contains(LAB_MARK));
        assert_eq!(PAGE.matches(ENGINE_MARK).count(), 1);
        assert!(!p.contains(ENGINE_MARK));
        assert_eq!(PAGE.matches(TRIED_MARK).count(), 1);
        assert!(!p.contains(TRIED_MARK));
        assert!(!lab::TRIED.to_ascii_lowercase().contains("</script"));
        assert!(!p.contains(SPEC_MARK));
        assert!(!p.contains(LANG_IT_MARK));
        assert!(!LANG_IT.to_ascii_lowercase().contains("</script"));
        assert!(LANG_IT.trim().starts_with('{'));
        // The choices go inside a <script>: nothing in them may close it.
        assert!(!SPEC.to_ascii_lowercase().contains("</script"));
        assert!(SPEC.trim().starts_with("{\"options\":"));
        // The controller's pure part, which tests/pad-nav.test.mjs cuts out and runs with node.
        assert_eq!(PAGE.matches("// PAD-PURE-BEGIN").count(), 1);
        assert_eq!(PAGE.matches("// PAD-PURE-END").count(), 1);
        // NavigateToString takes at most 2 MB.
        assert!(p.len() < 1_500_000, "the page is {} bytes", p.len());
    }

    #[test]
    fn a_photograph_keeps_its_webview_apart() {
        let local = Path::new("C:\\Users\\x\\AppData\\Local");
        let shot = Args { shot: Some(PathBuf::from("s.png")), ..Args::default() };
        assert_eq!(Paths::new(&shot, local, None, None).webview, local.join("hle").join("launcher-webview-shot"));
        assert_eq!(Paths::new(&Args::default(), local, None, None).webview, local.join("hle").join("launcher-webview"));
    }

    #[test]
    fn the_repository_is_found_up_from_the_exe() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let exe = repo.join("target").join("debug").join("hle-launcher.exe");
        let found = find_repo(Some(&exe), None).expect("found");
        assert!(found.join("scripts").join("launcher.ps1").is_file());
        assert_eq!(find_repo(Some(Path::new("C:\\nowhere\\x.exe")), None), None);
    }

    /// The choices built into the exe are what `launcher.ps1 -Spec` says now: after a change to the
    /// choices of launcher.ps1, `src/ui/spec.json` is written again from it (the command is in the
    /// message).
    #[cfg(windows)]
    #[test]
    fn spec_matches_launcher_ps1() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = repo.join("scripts").join("launcher.ps1");
        let out = std::env::temp_dir().join(format!("hle-launcher-spec-test-{}.json", std::process::id()));
        let status = powershell()
            .arg("-File")
            .arg(&script)
            .arg("-Spec")
            .arg("-Log")
            .arg(&out)
            .status();
        let Ok(status) = status else {
            eprintln!("no powershell.exe here: not compared");
            return;
        };
        assert!(status.success(), "launcher.ps1 -Spec failed: {status}");
        let now = std::fs::read_to_string(&out).expect("launcher.ps1 -Spec wrote its file");
        let _ = std::fs::remove_file(&out);
        assert!(
            now.trim() == SPEC.trim(),
            "launcher/src/ui/spec.json is not what launcher.ps1 -Spec says now; write it again with\n  \
             powershell -NoProfile -File scripts\\launcher.ps1 -Spec -Log launcher\\src\\ui\\spec.json"
        );
    }

    /// AMD's DLLs got once stay known after the window updates itself: they live in
    /// `%LOCALAPPDATA%\hle\fidelityfx`, which an update does not touch, and Get AMD's DLLs checks the ones
    /// there first and keeps them, downloading nothing. Here: AMD's real files (from this PC's own folder;
    /// without them the test says so and stops) in a made-up `%LOCALAPPDATA%`, a copy of the window's
    /// scripts as installed, that copy replaced by a newer one as Update now does, then `-CheckFidelityFX`
    /// and `-GetFidelityFX` of the new copy: kept, the same files, no `.part` download folder. One byte
    /// changed, and the check says no.
    #[cfg(windows)]
    #[test]
    fn amd_dlls_stay_known_after_an_update() {
        const FILES: [&str; 4] = [
            "amd_fidelityfx_upscaler_dx12.dll",
            "amd_fidelityfx_framegeneration_dx12.dll",
            "amd_fidelityfx_loader_dx12.dll",
            "AMD-FidelityFX-SDK-license.md",
        ];
        let Some(real) = std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("hle").join("fidelityfx")) else {
            eprintln!("no LOCALAPPDATA: not checked");
            return;
        };
        if !FILES.iter().all(|f| real.join(f).is_file()) {
            eprintln!("AMD's DLLs are not in {}: not checked (Get AMD's DLLs puts them there)", real.display());
            return;
        }
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let root = std::env::temp_dir().join(format!("hle-launcher-ffx-keep-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let local = root.join("local");
        let kept = local.join("hle").join("fidelityfx");
        let install = root.join("install");
        std::fs::create_dir_all(&kept).unwrap();
        for f in FILES {
            std::fs::copy(real.join(f), kept.join(f)).unwrap();
        }
        let copy_scripts = |to: &Path| {
            let _ = std::fs::remove_dir_all(to.join("scripts"));
            std::fs::create_dir_all(to.join("scripts")).unwrap();
            for e in std::fs::read_dir(repo.join("scripts")).unwrap().flatten() {
                if e.path().is_file() {
                    std::fs::copy(e.path(), to.join("scripts").join(e.file_name())).unwrap();
                }
            }
        };
        let run = |switch: &str| {
            let out = powershell()
                .arg("-File")
                .arg(install.join("scripts").join("launcher.ps1"))
                .arg(switch)
                .env("LOCALAPPDATA", &local)
                .output()
                .expect("powershell.exe");
            (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let stamps = || FILES.map(|f| std::fs::metadata(kept.join(f)).unwrap().modified().unwrap());

        // Installed, the DLLs got: known.
        copy_scripts(&install);
        let (code, said) = run("-CheckFidelityFX");
        assert_eq!(code, Some(0), "before the update: {said}");
        let before = stamps();

        // Update now: the copy's files replaced by the new version's (the old ones gone).
        copy_scripts(&install);
        let (code, said) = run("-CheckFidelityFX");
        assert_eq!(code, Some(0), "after the update, the check: {said}");
        let (code, said) = run("-GetFidelityFX");
        assert_eq!(code, Some(0), "after the update, Get AMD's DLLs: {said}");
        assert!(said.contains("Already here") && said.contains("Nothing downloaded"), "Get AMD's DLLs said: {said}");
        assert!(!local.join("hle").join("fidelityfx.part").exists(), "a download was started");
        assert_eq!(stamps(), before, "the kept files were written again");

        // A file that is not AMD's any more: the check says so.
        let lic = kept.join(FILES[3]);
        let mut bytes = std::fs::read(&lic).unwrap();
        bytes[0] ^= 1;
        std::fs::write(&lic, bytes).unwrap();
        let (code, said) = run("-CheckFidelityFX");
        assert_eq!(code, Some(1), "a changed file passed: {said}");
        assert!(said.contains("not the file AMD published"), "the check said: {said}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// NVIDIA's DLSS got once stays known after the window updates itself, as AMD's DLLs do: it lives in
    /// `%LOCALAPPDATA%\hle\dlss`, which an update does not touch, and Get NVIDIA's DLSS checks the file
    /// there first and keeps it, downloading nothing. NVIDIA's real files come from this PC's own folder
    /// or from `HLE_TEST_DLSS_DIR` (without them the test says so and stops). One byte changed, and the
    /// check says no.
    #[cfg(windows)]
    #[test]
    fn nvidia_dlss_stays_known_after_an_update() {
        const FILES: [&str; 2] = ["nvngx_dlss.dll", "NVIDIA-DLSS-SDK-license.txt"];
        let from = std::env::var_os("HLE_TEST_DLSS_DIR")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("LOCALAPPDATA").map(|l| PathBuf::from(l).join("hle").join("dlss")));
        let Some(real) = from.filter(|d| FILES.iter().all(|f| d.join(f).is_file())) else {
            eprintln!("NVIDIA's DLSS is not on this PC: not checked (Get NVIDIA's DLSS, or HLE_TEST_DLSS_DIR)");
            return;
        };
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let root = std::env::temp_dir().join(format!("hle-launcher-dlss-keep-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let local = root.join("local");
        let kept = local.join("hle").join("dlss");
        let install = root.join("install");
        std::fs::create_dir_all(&kept).unwrap();
        for f in FILES {
            std::fs::copy(real.join(f), kept.join(f)).unwrap();
        }
        let copy_scripts = |to: &Path| {
            let _ = std::fs::remove_dir_all(to.join("scripts"));
            std::fs::create_dir_all(to.join("scripts")).unwrap();
            for e in std::fs::read_dir(repo.join("scripts")).unwrap().flatten() {
                if e.path().is_file() {
                    std::fs::copy(e.path(), to.join("scripts").join(e.file_name())).unwrap();
                }
            }
        };
        let run = |switch: &str| {
            let out = powershell()
                .arg("-File")
                .arg(install.join("scripts").join("launcher.ps1"))
                .arg(switch)
                .env("LOCALAPPDATA", &local)
                .output()
                .expect("powershell.exe");
            (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let stamps = || FILES.map(|f| std::fs::metadata(kept.join(f)).unwrap().modified().unwrap());

        copy_scripts(&install);
        let (code, said) = run("-CheckDlss");
        assert_eq!(code, Some(0), "before the update: {said}");
        let before = stamps();

        // Update now: the copy's files replaced by the new version's.
        copy_scripts(&install);
        let (code, said) = run("-CheckDlss");
        assert_eq!(code, Some(0), "after the update, the check: {said}");
        let (code, said) = run("-GetDlss");
        assert_eq!(code, Some(0), "after the update, Get NVIDIA's DLSS: {said}");
        assert!(said.contains("Already here") && said.contains("Nothing downloaded"), "Get NVIDIA's DLSS said: {said}");
        assert!(!local.join("hle").join("dlss.part").exists(), "a download was started");
        assert_eq!(stamps(), before, "the kept files were written again");

        // A file that is not NVIDIA's any more: the check says so.
        let lic = kept.join(FILES[1]);
        let mut bytes = std::fs::read(&lic).unwrap();
        bytes[0] ^= 1;
        std::fs::write(&lic, bytes).unwrap();
        let (code, said) = run("-CheckDlss");
        assert_eq!(code, Some(1), "a changed file passed: {said}");
        assert!(said.contains("not the file NVIDIA published"), "the check said: {said}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// On an NVIDIA card with NVIDIA's DLSS in the launcher's folder, the upscaling goes to DLSS at the
    /// size picked, and its folder reaches the engine (`HLE_DLSS_PATH`); DLSS turned off, frame
    /// generation on, or any other card's maker: AMD FSR, as before, and no DLSS folder. Without the
    /// file a warning says so on an NVIDIA card only. The card's maker is stood in
    /// (`HLE_LAUNCHER_VENDOR`), the file is a stand-in (only its presence is looked at here).
    #[cfg(windows)]
    #[test]
    fn dlss_takes_the_upscaling_on_an_nvidia_card_only() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = repo.join("scripts").join("launcher.ps1");
        let root = std::env::temp_dir().join(format!("hle-launcher-dlss-args-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let local = root.join("local");
        let folder = local.join("hle").join("dlss");
        std::fs::create_dir_all(&folder).unwrap();
        let run = |choices: &str, tag: &str, vendor: &str, switch: &str| -> Option<String> {
            let file = root.join(format!("{tag}.ini"));
            std::fs::write(&file, choices).expect("choices file written");
            let out = powershell()
                .arg("-File")
                .arg(&script)
                .arg("-Settings")
                .arg(&file)
                .arg(switch)
                .env("LOCALAPPDATA", &local)
                // "0x10de:gtx": an NVIDIA card without RTX, as the window tells it.
                .env("HLE_LAUNCHER_VENDOR", vendor.trim_end_matches(":gtx"))
                .env("HLE_LAUNCHER_RTX", if vendor.ends_with(":gtx") { "0" } else { "1" })
                .env_remove("HLE_DLSS_PATH")
                .env_remove("HLE_FSR_VERSION")
                .output()
                .ok()?;
            assert!(out.status.success(), "launcher.ps1 {switch} failed: {}", String::from_utf8_lossy(&out.stderr));
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        // No file yet: an NVIDIA card is told, another card is not; the start is FSR's either way.
        let Some(facts) = run("Fsr=performance\r\n", "nofile", "0x10de", "-Facts") else {
            eprintln!("no powershell.exe here: not checked");
            let _ = std::fs::remove_dir_all(&root);
            return;
        };
        assert!(facts.contains("NVIDIA DLSS: not installed"), "{facts}");
        assert!(facts.contains(r#""nvidia":true"#), "{facts}");
        let amd = run("Fsr=performance\r\n", "nofile-amd", "0x1002", "-Facts").expect("ran");
        assert!(!amd.contains("NVIDIA DLSS") && amd.contains(r#""nvidia":false"#), "{amd}");
        let line = run("Fsr=performance\r\n", "nofile-args", "0x10de", "-PrintArgs").expect("ran");
        assert!(line.contains("-Upscaler fsr") && !line.contains("HLE_DLSS_PATH"), "{line}");

        std::fs::write(folder.join("nvngx_dlss.dll"), b"stand-in").unwrap();
        let line = run("Fsr=performance\r\n", "nv", "0x10de", "-PrintArgs").expect("ran");
        assert!(line.contains("-Upscaler dlss -Scale performance"), "{line}");
        assert!(line.contains(&format!("HLE_DLSS_PATH={}", folder.display())), "{line}");
        let auto = run("", "nv-auto", "0x10de", "-PrintArgs").expect("ran");
        assert!(auto.contains("-Upscaler dlss") && auto.contains("HLE_DLSS_PATH="), "{auto}");
        let facts = run("Fsr=performance\r\n", "nv-facts", "0x10de", "-Facts").expect("ran");
        assert!(!facts.contains("NVIDIA DLSS: not installed") && !facts.contains("AMD FSR files: Not found"), "{facts}");
        assert!(facts.contains(r#""used":true"#), "{facts}");
        // DLSS turned off with its file here: FSR where AMD's files are, else no upscaler at all (the
        // engine would drop FSR and take DLSS by itself).
        let ffx_here = !run("Dlss=off\r\n", "nv-off-facts", "0x10de", "-Facts").expect("ran").contains(r#""ffx":{"path":"""#);
        for (choices, tag) in [("Fsr=performance\r\nDlss=off\r\n", "nv-off"), ("Dlss=off\r\n", "nv-auto-off")] {
            let line = run(choices, tag, "0x10de", "-PrintArgs").expect("ran");
            let want = if ffx_here { "-Upscaler fsr" } else { "-Upscaler off" };
            assert!(line.contains(want) && !line.contains("dlss") && !line.contains("HLE_DLSS_PATH"), "{tag}: {line}");
        }
        for (choices, tag, vendor) in [
            ("Fsr=performance\r\nFrameGen=2x\r\n", "nv-fg", "0x10de"),
            ("Fsr=performance\r\n", "amd", "0x1002"),
            ("Fsr=performance\r\n", "intel", "0x8086"),
        ] {
            let line = run(choices, tag, vendor, "-PrintArgs").expect("ran");
            assert!(line.contains("-Upscaler fsr") && !line.contains("dlss") && !line.contains("HLE_DLSS_PATH"), "{tag}: {line}");
        }
        let off = run("Fsr=off\r\n", "nv-upscaling-off", "0x10de", "-PrintArgs").expect("ran");
        assert!(off.contains("-Upscaler off") && !off.contains("HLE_DLSS_PATH"), "{off}");
        // An NVIDIA card without RTX: no DLSS, nothing offered, FSR as on any other card.
        let gtx = run("Fsr=performance\r\n", "gtx", "0x10de:gtx", "-PrintArgs").expect("ran");
        assert!(gtx.contains("-Upscaler fsr") && !gtx.contains("dlss") && !gtx.contains("HLE_DLSS_PATH"), "{gtx}");
        let gtx = run("Fsr=performance\r\n", "gtx-facts", "0x10de:gtx", "-Facts").expect("ran");
        assert!(gtx.contains(r#""nvidia":false"#) && gtx.contains(r#""used":false"#), "{gtx}");
        // Another upscaler named in More wins: DLSS is not used, nor said to be.
        let named = run("Fsr=performance\r\nMore=HLE_UPSCALER=fsr\r\n", "nv-more-fsr", "0x10de", "-Facts").expect("ran");
        assert!(named.contains(r#""used":false"#), "{named}");
        // A DLSS folder named in More is the one found and passed (More's own value).
        let own = root.join("own-dlss");
        std::fs::create_dir_all(&own).unwrap();
        std::fs::write(own.join("nvngx_dlss.dll"), b"stand-in").unwrap();
        let more = format!("Fsr=performance\r\nMore=HLE_DLSS_PATH={}\r\n", own.display());
        let facts = run(&more, "nv-more-path", "0x10de", "-Facts").expect("ran");
        assert!(facts.contains("HLE_DLSS_PATH in More") && facts.contains(r#""used":true"#), "{facts}");
        let _ = std::fs::remove_dir_all(&root);
        // No file, frame generation on: DLSS would not be used, so it is not offered.
        let root2 = std::env::temp_dir().join(format!("hle-launcher-dlss-fg-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root2);
        std::fs::create_dir_all(root2.join("local")).unwrap();
        let file = root2.join("fg.ini");
        std::fs::write(&file, "Fsr=performance\r\nFrameGen=2x\r\n").unwrap();
        let out = powershell()
            .arg("-File")
            .arg(&script)
            .arg("-Settings")
            .arg(&file)
            .arg("-Facts")
            .env("LOCALAPPDATA", root2.join("local"))
            .env("HLE_LAUNCHER_VENDOR", "0x10de")
            .env_remove("HLE_LAUNCHER_RTX")
            .env_remove("HLE_DLSS_PATH")
            .output()
            .expect("ran");
        let fg = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(out.status.success() && !fg.contains("NVIDIA DLSS: not installed") && fg.contains(r#""nvidia":true"#), "{fg}");
        let _ = std::fs::remove_dir_all(&root2);
    }

    /// The FSR version chosen in the window reaches the engine as `HLE_FSR_VERSION` (`launcher.ps1
    /// -Settings <file> -PrintArgs`, which keeps nothing); Automatic passes none, and the engine picks.
    #[cfg(windows)]
    #[test]
    fn the_fsr_version_is_passed_to_the_engine() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = repo.join("scripts").join("launcher.ps1");
        let line = |choice: &str| -> Option<String> {
            let file = std::env::temp_dir().join(format!("hle-launcher-fsr-{}-{choice}.ini", std::process::id()));
            std::fs::write(&file, format!("FsrVersion={choice}\r\n")).expect("choices file written");
            let out = powershell()
                .arg("-File")
                .arg(&script)
                .arg("-Settings")
                .arg(&file)
                .arg("-PrintArgs")
                .env_remove("HLE_FSR_VERSION")
                .output();
            let _ = std::fs::remove_file(&file);
            let out = out.ok()?;
            assert!(out.status.success(), "launcher.ps1 -PrintArgs failed: {}", String::from_utf8_lossy(&out.stderr));
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let Some(asked) = line("3.1") else {
            eprintln!("no powershell.exe here: not checked");
            return;
        };
        assert!(asked.contains("HLE_FSR_VERSION=3.1"), "{asked}");
        assert!(line("4").expect("ran").contains("HLE_FSR_VERSION=4"));
        assert!(!line("auto").expect("ran").contains("HLE_FSR_VERSION"));
    }

    /// The window's choices the F10 menu also keeps in the game's settings.ini reach the engine at their
    /// default too, so that file's value does not stand in for them (Sharpening off with
    /// `upscaler_sharpening = 0.9` saved from F10 ran at 0.9); the Lab's engine tests are passed, and
    /// the extra settings (More) win over them for the same name.
    #[cfg(windows)]
    #[test]
    fn the_windows_choices_and_the_lab_tests_reach_the_engine() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = repo.join("scripts").join("launcher.ps1");
        let line = |choices: &str, tag: &str| -> Option<String> {
            let file = std::env::temp_dir().join(format!("hle-launcher-lab-{}-{tag}.ini", std::process::id()));
            std::fs::write(&file, choices).expect("choices file written");
            let out = powershell()
                .arg("-File")
                .arg(&script)
                .arg("-Settings")
                .arg(&file)
                .arg("-PrintArgs")
                .env_remove("HLE_FSR_VERSION")
                .output();
            let _ = std::fs::remove_file(&file);
            let out = out.ok()?;
            assert!(out.status.success(), "launcher.ps1 -PrintArgs failed: {}", String::from_utf8_lossy(&out.stderr));
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let Some(defaults) = line("", "defaults") else {
            eprintln!("no powershell.exe here: not checked");
            return;
        };
        for want in [
            "HLE_SHARPENING=off",
            "HLE_ANTILAG2=0",
            "HLE_EXPOSURE=0",
            "HLE_TEXTURE_DETAIL=full",
            "HLE_FRAME_RATE=30",
            "HLE_FRAME_GENERATION=off",
            "HLE_HUD_SCALE=100%",
            "HLE_HUD_PLACEMENT=centered",
        ] {
            assert!(defaults.contains(want), "{want} not in {defaults}");
        }
        assert!(!defaults.contains("HLE_LEGACY_MUL"), "{defaults}");
        let set = line(
            "Sharpening=0.25\r\nAntiLag=on\r\nFrameRate=120\r\nLabEngine=HLE_LEGACY_MUL=exact;HLE_D3D12_DRED=1;not a name=1\r\nMore=HLE_D3D12_DRED=0\r\n",
            "set",
        )
        .expect("ran");
        for want in ["HLE_SHARPENING=0.25", "HLE_ANTILAG2=1", "HLE_LEGACY_MUL=exact", "HLE_D3D12_DRED=0"] {
            assert!(set.contains(want), "{want} not in {set}");
        }
        assert!(!set.contains("HLE_D3D12_DRED=1") && !set.contains("not a name") && !set.contains("HLE_FRAME_RATE=30"), "{set}");
    }

    /// Match this screen takes the screen the game opens on, Windows' main one, whichever side it is on
    /// and whatever the others are (`launcher.ps1 -ScreenCheck -Screens`, made-up screens). Sizes are a
    /// display mode's real pixels, so a 150 % text size changes nothing here.
    #[cfg(windows)]
    #[test]
    #[allow(clippy::type_complexity)] // one table of cases
    fn match_this_screen_takes_the_main_screen() {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let script = repo.join("scripts").join("launcher.ps1");
        // (screens, the screen picked, Match this screen's size, an output that must be offered or not)
        let cases: [(&str, &str, &str, Option<(&str, bool)>); 8] = [
            // This PC: a 1440p main screen, a 1080p one beside it (the card names the 1080p one first).
            (r#"[{"W":1920,"H":1080,"X":2560,"Y":0},{"W":2560,"H":1440,"X":0,"Y":0,"Primary":true}]"#, "2560x1440", "2560x1440", None),
            // The main screen on the right: the other one is at negative x.
            (r#"[{"W":1920,"H":1080,"X":-1920,"Y":0},{"W":2560,"H":1440,"X":0,"Y":0,"Primary":true}]"#, "2560x1440", "2560x1440", None),
            // A smaller main screen beside a 4K one: still the main one.
            (r#"[{"W":3840,"H":2160,"X":1920,"Y":0},{"W":1920,"H":1080,"X":0,"Y":0,"Primary":true}]"#, "1920x1080", "1920x1080", None),
            // One screen, 4K.
            (r#"[{"W":3840,"H":2160,"X":0,"Y":0,"Primary":true}]"#, "3840x2160", "3840x2160", None),
            // A 21:9 main screen: its own ultrawide size, offered.
            (r#"[{"W":1920,"H":1080,"X":-1920,"Y":0},{"W":3440,"H":1440,"X":0,"Y":0,"Primary":true}]"#, "3440x1440", "3440x1440", Some(("3440x1440", true))),
            // A 21:9 second screen does not make the ultrawide sizes offered for a 16:9 main one.
            (r#"[{"W":3440,"H":1440,"X":2560,"Y":0},{"W":2560,"H":1440,"X":0,"Y":0,"Primary":true}]"#, "2560x1440", "2560x1440", Some(("3440x1440", false))),
            // No screen said to be the main one: the one at 0,0 (where Windows puts it).
            (r#"[{"W":1920,"H":1080,"X":-1920,"Y":0},{"W":2560,"H":1600,"X":0,"Y":0}]"#, "2560x1600", "2560x1440", None),
            // None known: the game's own size.
            ("[]", "", "title", None),
        ];
        for (screens, screen, mode, output) in cases {
            let out = powershell()
                .arg("-File")
                .arg(&script)
                .args(["-ScreenCheck", "-Screens", screens])
                .output();
            let Ok(out) = out else {
                eprintln!("no powershell.exe here: not checked");
                return;
            };
            assert!(out.status.success(), "launcher.ps1 -ScreenCheck failed for {screens}: {}", String::from_utf8_lossy(&out.stderr));
            let text = String::from_utf8_lossy(&out.stdout);
            let said = json_object(&text).expect("-ScreenCheck says a JSON object");
            assert_eq!(json_string_field(said, "screen").as_deref(), Some(screen), "screen for {screens}: {said}");
            assert_eq!(json_string_field(said, "mode").as_deref(), Some(mode), "Match this screen for {screens}: {said}");
            if let Some((size, offered)) = output {
                let outputs = said.split("\"outputs\":[").nth(1).and_then(|o| o.split(']').next()).expect("outputs");
                assert_eq!(outputs.contains(&json_str(size)), offered, "{size} offered for {screens}: {said}");
            }
        }
    }
}
