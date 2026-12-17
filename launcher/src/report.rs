//! A start's report, read from its log when it ends: the extra settings it ran with (the
//! switches), how long the title took to its menu, the frame rate in play and its lowest
//! stretch, the longest stutters in play, and the errors. Shown on Home as "How the last game
//! went" and kept beside the log (`report-<date>-<time>.md`), so that a test with some switches on
//! comes with its own numbers. Never a figure left blank: one the log does not say outright is
//! taken from another of its lines (the frame rate from the times between presents), else the
//! report says why it is not there and what it looked for.
//!
//! In play: the frame line's five-second stretches with the world drawn ([`in_play`]). The loads,
//! the menus (the title's, the pause menu, the world map, a change in the F10 menu) and the
//! stretches that are part one and part the other are left out of the frame rate, its line and the
//! stutters; the log keeps them.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// Draws a frame from which a stretch is the world: the engine's own test for "in the world"
/// (`hle-gpu` `sessionwatch.rs`, `WORLD_DRAWS`). The title's menu draws about 14 a frame, a load
/// under 20, the world map 450 to 600, the world itself thousands.
const WORLD_DRAWS: f64 = 1000.0;

/// The engine settings the page passes from its own choices (`Get-PlayArgs` in `scripts/launcher.ps1`),
/// at their defaults too: they are in every start's `-More`, so they are not switches of this one.
const PAGE_CHOICES: &[&str] = &[
    "HLE_ALLOW_NO_RT", "HLE_ANTILAG2", "HLE_CONTROLS", "HLE_DATA_DIR", "HLE_DLSS_PATH", "HLE_DS_HAPTICS", "HLE_DS_TRIGGERS",
    "HLE_EXPOSURE", "HLE_FRAMETIMES", "HLE_FRAME_GENERATION", "HLE_FRAME_RATE", "HLE_FSR_VERSION",
    "HLE_GAME_LANGUAGE", "HLE_HDR", "HLE_HDR_MAX_NITS", "HLE_HDR_PAPER_WHITE", "HLE_HUD_PLACEMENT", "HLE_HUD_SCALE",
    "HLE_KEYBOARD_DRIVING", "HLE_LANGUAGE", "HLE_MOUSE_INVERT_Y", "HLE_MOUSE_SENS", "HLE_NO_MODS", "HLE_NO_TEARING",
    "HLE_PROMPTS", "HLE_SHARPENING", "HLE_STRETCH", "HLE_TEXTURE_DETAIL", "HLE_VEHICLE_AUTO_CENTER",
];

/// The extra settings of the line a start begins its log with (`scripts\play.ps1 ... -More "A=1;B=2"`,
/// what is inside the quotes). The line after it (`play.ps1 [release, ...] 22 settings: A=1 ...`) has
/// every setting together, the script's own included; older launchers had `-More` there.
fn more_of(line: &str) -> Option<&str> {
    if !(line.starts_with("scripts\\play.ps1 ") || line.starts_with("play.ps1 [")) {
        return None;
    }
    let rest = &line[line.find(" -More \"")? + 8..];
    Some(&rest[..rest.find('"').unwrap_or(rest.len())])
}

/// The extra settings `more` sorted: those typed in Extra settings, and the Lab's engine tests at one
/// of their test values. The page's own choices are in neither.
fn sorted(more: &str) -> (Vec<String>, Vec<String>) {
    let lab = crate::lab::engine_changed(more);
    let typed = more
        .split(';')
        .map(str::trim)
        .filter(|s| {
            let name = s.split('=').next().unwrap_or(s).trim();
            let same = |other: &str| other.eq_ignore_ascii_case(name);
            !name.is_empty()
                && !PAGE_CHOICES.iter().any(|p| same(p))
                && !lab.iter().any(|l| l.split('=').next().is_some_and(same))
        })
        .map(String::from)
        .collect();
    (typed, lab)
}

/// One stretch of the frame line ("58.0 fps, 17.2 ms/frame ..., 7200 draws/frame ...") after the
/// menu took input.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Stretch {
    pub(crate) fps: f64,
    /// Draws a frame, if the line says them (logs of older engines do not).
    pub(crate) draws: Option<f64>,
    /// Seconds it covers: from the frame line before it (5 for the first).
    pub(crate) secs: f64,
    /// Its 'times between presents' line: the 99th percentile and the longest, in ms.
    pub(crate) presents: Option<(f64, f64)>,
    /// A setting was changed in it from the F10 menu ("settings       menu: upscaler fsr -> off,
    /// ..."): the player was in the menu, and the picture is often made again (a freeze of 1 to
    /// 10 s in the runs of 2026-12-11). A menu stretch, though the world is drawn behind it.
    pub(crate) menu: bool,
    /// How busy the card was in it, in percent ("the card about 49% busy"), when the line says it.
    pub(crate) busy: Option<f64>,
}

/// What a log says of its start.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Report {
    /// The extra settings (`-More "A=1;B=2"`) but the page's own and the Lab's, each `NAME=value`.
    pub(crate) switches: Vec<String>,
    /// Seconds from the log's first line to the title's menu taking input.
    pub(crate) menu_s: Option<f64>,
    /// The frame rate of each five-second stretch in play ([`in_play`]); of every stretch after
    /// the menu when the log cannot tell play apart ([`Report::told_apart`]).
    pub(crate) fps: Vec<f64>,
    /// Every stretch of the frame line after the menu, in play or not.
    pub(crate) stretches: Vec<Stretch>,
    /// The frame lines say their draws a frame: play is told apart from loads and menus.
    pub(crate) told_apart: bool,
    /// After the menu: seconds in play, and seconds of loads and menus left out.
    pub(crate) play_s: f64,
    pub(crate) left_out_s: f64,
    /// The worst 99th percentile and the longest time between presents, in ms: in play when the
    /// log tells play apart, else over the whole log.
    pub(crate) stutter: Option<(f64, f64)>,
    /// The same over the whole log, loads and menus too.
    pub(crate) stutter_all: Option<(f64, f64)>,
    pub(crate) errors: usize,
    /// Lines that say the game broke (a panic, a lost device, a crash report).
    pub(crate) broke: usize,
    /// Lines with a time (the game's own output), all the lines.
    pub(crate) timed: usize,
    pub(crate) lines: usize,
    /// Frame rates before the menu took input (loading), and the median time between presents of
    /// each 'times between presents' line: what the frame rate is told from when it is not said.
    pub(crate) fps_before_menu: Vec<f64>,
    pub(crate) medians: Vec<f64>,
    /// The Lab settings not at their default when the game ended, as `key=value` (filled by the
    /// caller from the game's settings.ini, `lab.rs`).
    pub(crate) lab: Vec<String>,
    /// The card has no DirectX ray tracing and the engine went on without it (`HLE_ALLOW_NO_RT`).
    pub(crate) no_rt: bool,
    /// How busy the card was in each stretch in play that says it, in percent.
    pub(crate) busy: Vec<f64>,
}

impl Report {
    pub(crate) fn mean_fps(&self) -> Option<f64> {
        (!self.fps.is_empty()).then(|| self.fps.iter().sum::<f64>() / self.fps.len() as f64)
    }

    /// The middle of how busy the card was in play: under about 80 % with the frame rate short of
    /// its cap, the processor is what holds it (the presets' proposals read it so).
    pub(crate) fn busy_median(&self) -> Option<f64> {
        let mut b = self.busy.clone();
        b.sort_by(f64::total_cmp);
        (!b.is_empty()).then(|| b[b.len() / 2])
    }

    pub(crate) fn lowest_fps(&self) -> Option<f64> {
        self.fps.iter().copied().reduce(f64::min)
    }

    /// Why nothing of the game itself is in the log, if so.
    fn no_game(&self) -> Option<String> {
        if self.lines == 0 {
            return Some("the log is empty: the game did not start or wrote nothing".to_owned());
        }
        (self.timed == 0).then(|| {
            format!("the log has {} lines but none from the game (no timed line): it ended before the engine wrote", self.lines)
        })
    }

    /// The time to the menu, or why it is not known.
    pub(crate) fn menu_text(&self) -> String {
        if let Some(s) = self.menu_s {
            return format!("{s:.0} s");
        }
        self.no_game().unwrap_or_else(|| {
            "not reached: no 'every queued one is made' line (the game closed while still preparing, or before its menu)".to_owned()
        })
    }

    /// Play after the menu with nothing of it in the world: why the frame rate and the stutters
    /// are not said.
    fn no_play(&self) -> Option<String> {
        (self.told_apart && self.fps.is_empty() && !self.stretches.is_empty()).then(|| {
            format!(
                "no time in play: after the menu only loads and menus ({}), no stretch with the world drawn ({WORLD_DRAWS:.0} draws a frame or more)",
                duration(self.left_out_s)
            )
        })
    }

    /// The time in play and the time left out, or why play is not told apart.
    pub(crate) fn play_text(&self) -> String {
        if self.stretches.is_empty() {
            return self.no_game().unwrap_or_else(|| "no frame line after the menu: nothing in play".to_owned());
        }
        if !self.told_apart {
            return "loads and menus not told apart (an older engine: its frame lines have no draws a frame)".to_owned();
        }
        format!("{} in play; {} of loads and menus left out", duration(self.play_s), duration(self.left_out_s))
    }

    /// The frame rate in play (average, lowest 5 s), from its own lines, else from the times
    /// between presents, else from the frames while loading, else why none.
    pub(crate) fn fps_text(&self) -> (String, String) {
        if let (Some(a), Some(l)) = (self.mean_fps(), self.lowest_fps()) {
            if !self.told_apart {
                let from = "(loads and menus not told apart: an older engine's frame lines have no draws a frame)";
                return (format!("{a:.1} fps {from}"), format!("{l:.1} fps {from}"));
            }
            return (format!("{a:.1} fps"), format!("{l:.1} fps"));
        }
        if let Some(why) = self.no_play() {
            return (why.clone(), why);
        }
        let medians: Vec<f64> = self.medians.iter().copied().filter(|m| *m > 0.0).collect();
        if !medians.is_empty() {
            let mean = medians.iter().map(|m| 1000.0 / m).sum::<f64>() / medians.len() as f64;
            let low = medians.iter().map(|m| 1000.0 / m).fold(f64::INFINITY, f64::min);
            let from = "(from the times between presents: no 'fps' line)";
            return (format!("{mean:.1} fps {from}"), format!("{low:.1} fps {from}"));
        }
        if !self.fps_before_menu.is_empty() {
            let n = self.fps_before_menu.len() as f64;
            let mean = self.fps_before_menu.iter().sum::<f64>() / n;
            let low = self.fps_before_menu.iter().copied().fold(f64::INFINITY, f64::min);
            let from = "(only while loading: the menu never took input)";
            return (format!("{mean:.1} fps {from}"), format!("{low:.1} fps {from}"));
        }
        let why = self.no_game().unwrap_or_else(|| {
            "no frames counted: no 'fps, ms/frame' line and no 'times between presents' line (the game ended before its first 5 s of frames)".to_owned()
        });
        (why.clone(), why)
    }

    /// The worst stutter in play, or why it is not known.
    pub(crate) fn stutter_text(&self) -> String {
        if let Some((p99, longest)) = self.stutter {
            return format!("{p99:.1} ms / {longest:.1} ms");
        }
        if let Some(why) = self.no_game().or_else(|| self.no_play()) {
            return why;
        }
        if let Some((p99, longest)) = self.stutter_all {
            return format!(
                "{p99:.1} ms / {longest:.1} ms (the whole run, loads and menus too: no 'times between presents' line in play)"
            );
        }
        "no 'times between presents' line: the game ended before its first count of presents".to_owned()
    }
}

/// "4 min 50 s", "35 s".
fn duration(secs: f64) -> String {
    let s = secs.max(0.0).round() as u64;
    if s >= 60 { format!("{} min {} s", s / 60, s % 60) } else { format!("{s} s") }
}

/// Which stretches are in play: those with the world drawn ([`WORLD_DRAWS`]) and no change in the
/// F10 menu ([`Stretch::menu`]), less those that are part load or menu and part world. Such a stretch shows as far fewer draws than the world around
/// it (a menu's frames are many and light), so out go:
/// - at an end of the world's run that meets a load or a menu, the end stretch (it holds the
///   load's last hitch, the fade in, or the press that opened the menu: the runs of 2026-12-11/12
///   had their longest frame in play there, 0.7 to 1.3 s, and 120 to 370 ms without it), then
///   those under half the run's middle draws or under half of the stretch next to them inward (a
///   fade in of two stretches); the log's own end (the game quit) is not such a meeting;
/// - inside the run, a stretch under half of both its neighbours (a menu of a few seconds);
/// - a run of one stretch between loads and menus.
///
/// The world's own quieter places (thousands of draws, 2000 to 3000 beside 7000) stay in.
pub(crate) fn in_play(s: &[Stretch]) -> Vec<bool> {
    let draws = |k: usize| s[k].draws.unwrap_or(0.0);
    let world: Vec<bool> = (0..s.len()).map(|k| draws(k) >= WORLD_DRAWS && !s[k].menu).collect();
    let mut keep = world.clone();
    let mut i = 0;
    while i < s.len() {
        if !world[i] {
            i += 1;
            continue;
        }
        let mut j = i;
        while j < s.len() && world[j] {
            j += 1;
        }
        // s[i..j]: one run of the world.
        if j - i < 2 {
            keep[i] = false;
            i = j;
            continue;
        }
        let mut middle: Vec<f64> = (i..j).map(draws).collect();
        middle.sort_by(f64::total_cmp);
        let half = middle[middle.len() / 2] / 2.0;
        // An end stretch under half the run's middle, or under half of the one next to it inward.
        let mixed = |k: usize, inward: Option<usize>| draws(k) < half || inward.is_some_and(|n| draws(k) * 2.0 < draws(n));
        let (mut a, mut b) = (i, j);
        if i > 0 {
            keep[a] = false;
            a += 1;
            while a < b && mixed(a, (a + 1 < b).then_some(a + 1)) {
                keep[a] = false;
                a += 1;
            }
        }
        if j < s.len() && b > a {
            keep[b - 1] = false;
            b -= 1;
            while b > a && mixed(b - 1, (b - 1 > a).then(|| b - 2)) {
                keep[b - 1] = false;
                b -= 1;
            }
        }
        for (k, kept) in keep.iter_mut().enumerate().take(b.saturating_sub(1)).skip(a + 1) {
            if draws(k) * 2.0 < draws(k - 1) && draws(k) * 2.0 < draws(k + 1) {
                *kept = false;
            }
        }
        i = j;
    }
    keep
}

/// Seconds into the day of a log line's time ("2026-12-09T10:02:03.123Z ..."), if it has one.
fn time_of(line: &str) -> Option<f64> {
    let t = line.get(11..23)?;
    if line.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    let (h, m, s) = (t.get(0..2)?.parse::<f64>().ok()?, t.get(3..5)?.parse::<f64>().ok()?, t.get(6..)?.trim_end_matches('Z'));
    Some(h * 3600.0 + m * 60.0 + s.parse::<f64>().ok()?)
}

/// A log line without its colour codes (`ESC [ 2 m`): a game started from a console writes them,
/// and with them no line would be read as the game's (its time not at the start).
fn plain(line: String) -> String {
    if !line.contains('\x1b') {
        return line;
    }
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\x1b' {
            out.push(c);
        } else if chars.next_if_eq(&'[').is_some() {
            for d in chars.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        }
    }
    out
}

/// The number right before `word` in `line` ("61.2 fps" → 61.2).
fn number_before(line: &str, word: &str) -> Option<f64> {
    let at = line.find(word)?;
    line[..at].trim_end().rsplit(|c: char| c.is_whitespace() || c == '(' || c == ',').next()?.parse().ok()
}

/// The number right after `word` in `line` ("longest 41.0" → 41.0).
fn number_after(line: &str, word: &str) -> Option<f64> {
    let at = line.find(word)? + word.len();
    let rest = line[at..].trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

pub(crate) fn read(log: &Path) -> Option<Report> {
    let f = fs::File::open(log).ok()?;
    Some(from_lines(BufReader::new(f).lines().map_while(Result::ok)))
}

pub(crate) fn from_lines(lines: impl Iterator<Item = String>) -> Report {
    let mut r = Report::default();
    let mut first: Option<f64> = None;
    let mut at_menu = false;
    // The time of the last frame line, and the 'times between presents' line waiting for its
    // frame line (the engine writes the two together, presents first).
    let mut last_frame_line: Option<f64> = None;
    let mut presents: Option<(f64, f64)> = None;
    // A setting changed from the F10 menu since the last frame line.
    let mut menu_change = false;
    for line in lines {
        let line = plain(line);
        let t = time_of(&line);
        r.lines += 1;
        if t.is_some() {
            r.timed += 1;
        }
        if first.is_none() {
            first = t;
        }
        if r.switches.is_empty()
            && r.lab.is_empty()
            && let Some(more) = more_of(&line)
        {
            (r.switches, r.lab) = sorted(more);
        }
        // The F10 menu's change of a setting (`hle-system` `settings/menu.rs`, `extra.rs`).
        if line.starts_with("settings ") && line.contains(" menu: ") && line.contains(" -> ") {
            menu_change = true;
        }
        if !at_menu && line.contains("every queued one is made") {
            at_menu = true;
            if let (Some(a), Some(b)) = (first, t) {
                r.menu_s = Some(if b >= a { b - a } else { b + 86_400.0 - a });
            }
        }
        if line.contains(" fps, ")
            && line.contains("ms/frame")
            && let Some(fps) = number_before(&line, " fps, ").filter(|f| f.is_finite() && *f > 0.0)
        {
            let secs = match (last_frame_line, t) {
                (Some(a), Some(b)) if b != a => if b > a { b - a } else { b + 86_400.0 - a },
                _ => 5.0,
            };
            if t.is_some() {
                last_frame_line = t;
            }
            let presents = presents.take();
            let menu = std::mem::take(&mut menu_change);
            if at_menu {
                let draws = number_before(&line, " draws/frame").filter(|d| d.is_finite() && *d >= 0.0);
                let busy = line.contains("% busy").then(|| number_before(&line, "% busy")).flatten().filter(|b| b.is_finite() && *b >= 0.0);
                r.stretches.push(Stretch { fps, draws, secs, presents, menu, busy });
            } else {
                r.fps_before_menu.push(fps);
            }
        }
        if line.contains("times between presents over")
            && let (Some(p99), Some(longest)) = (number_after(&line, "99th"), number_after(&line, "longest"))
        {
            let (a, b) = r.stutter_all.unwrap_or((0.0, 0.0));
            r.stutter_all = Some((a.max(p99), b.max(longest)));
            presents = Some((p99, longest));
            if let Some(m) = number_after(&line, "median") {
                r.medians.push(m);
            }
        }
        // The level comes after the time, whatever its digits ("...:06.000Z ERROR", "...:54.466944Z ERROR").
        if t.is_some() && line.split_once(' ').is_some_and(|(_, rest)| rest.trim_start().starts_with("ERROR")) {
            r.errors += 1;
        }
        if line.contains("host device: no DXR, run anyway") {
            r.no_rt = true;
        }
        let lower = line.to_ascii_lowercase();
        if ["panicked", "device_removed", "device removed", "device was lost", "access violation", "crash report"]
            .iter()
            .any(|w| lower.contains(w))
        {
            r.broke += 1;
        }
    }
    r.told_apart = r.stretches.iter().any(|s| s.draws.is_some());
    let play = if r.told_apart { in_play(&r.stretches) } else { vec![true; r.stretches.len()] };
    let mut stutter: Option<(f64, f64)> = None;
    for (s, &p) in r.stretches.iter().zip(&play) {
        if !p {
            r.left_out_s += s.secs;
            continue;
        }
        r.fps.push(s.fps);
        r.play_s += s.secs;
        if let Some(b) = s.busy {
            r.busy.push(b);
        }
        if let Some((p99, longest)) = s.presents {
            let (a, b) = stutter.unwrap_or((0.0, 0.0));
            stutter = Some((a.max(p99), b.max(longest)));
        }
    }
    r.stutter = if r.told_apart { stutter } else { r.stutter_all };
    r
}

/// The report beside `log`: `run-<stamp>.log` → `report-<stamp>.md`.
pub(crate) fn path_beside(log: &Path) -> PathBuf {
    let name = log.file_stem().and_then(|s| s.to_str()).unwrap_or("run");
    let stamp = name.strip_prefix("run-").unwrap_or(name);
    log.with_file_name(format!("report-{stamp}.md"))
}

/// The report as Markdown, for the file beside the log.
pub(crate) fn markdown(r: &Report, log: &Path, seconds: u64, code: i32) -> String {
    let mut o = String::new();
    o.push_str("# How the game went\n\n");
    o.push_str(&format!("- Log: `{}`\n", log.file_name().and_then(|n| n.to_str()).unwrap_or("")));
    o.push_str(&format!("- Played: {} min {} s, exit code {code}\n", seconds / 60, seconds % 60));
    o.push_str("\n## Switches on\n\n");
    if r.switches.is_empty() {
        o.push_str(if r.lab.is_empty() {
            "- none (only the preset's and the page's choices)\n"
        } else {
            "- none in Extra settings (the Lab's are below)\n"
        });
    }
    for s in &r.switches {
        o.push_str(&format!("- `{s}`\n"));
    }
    o.push_str("\n## Lab settings changed\n\n");
    if r.lab.is_empty() {
        o.push_str("- none (every Lab setting at the game's own value)\n");
    }
    for s in &r.lab {
        o.push_str(&format!("- `{s}`\n"));
    }
    o.push_str("\n## Numbers\n\n");
    let (mean, low) = r.fps_text();
    o.push_str(&format!("- To the menu: {}\n", r.menu_text()));
    o.push_str(&format!("- In play (the world drawn; loads, menus and the map left out): {}\n", r.play_text()));
    o.push_str(&format!("- Frame rate in play, average: {mean}\n"));
    o.push_str(&format!("- Frame rate in play, lowest 5 s: {low}\n"));
    o.push_str(&format!("- Stutters in play (worst 99th percentile / longest frame): {}\n", r.stutter_text()));
    o.push_str(&format!("- Errors in the log: {}; lines saying the game broke: {}\n", r.errors, r.broke));
    o
}

/// The report as a JSON object for the page: each figure as the text to show.
pub(crate) fn json(r: &Report, file: &Path) -> String {
    let (mean, low) = r.fps_text();
    format!(
        r#"{{"switches":[{}],"lab":[{}],"menu":{},"fps":{},"low":{},"stutter":{},"errors":{},"broke":{},"file":{},"series":[{}],"longest":{},"noRt":{},"play":{},"fpsMean":{},"busy":{},"playS":{:.0}}}"#,
        r.switches.iter().map(|s| crate::json_str(s)).collect::<Vec<_>>().join(","),
        r.lab.iter().map(|s| crate::json_str(s)).collect::<Vec<_>>().join(","),
        crate::json_str(&r.menu_text()),
        crate::json_str(&mean),
        crate::json_str(&low),
        crate::json_str(&r.stutter_text()),
        r.errors,
        r.broke,
        crate::json_str(&file.to_string_lossy()),
        series(r).iter().map(|v| format!("{v:.1}")).collect::<Vec<_>>().join(","),
        r.stutter.map_or("null".to_owned(), |(_, l)| format!("{l:.0}")),
        r.no_rt,
        crate::json_str(&r.play_text()),
        if r.told_apart { r.mean_fps().map_or("null".to_owned(), |f| format!("{f:.1}")) } else { "null".to_owned() },
        r.busy_median().map_or("null".to_owned(), |b| format!("{b:.0}")),
        r.play_s,
    )
}

/// The frame rate in play for Home's line, one continuous line: each five-second stretch in play
/// one after the other, the loads and menus between them left out; with no frame line after the
/// menu, each 'times between presents' median as a rate; at most 240 points (neighbours averaged).
pub(crate) fn series(r: &Report) -> Vec<f64> {
    let all: Vec<f64> = if !r.fps.is_empty() {
        r.fps.clone()
    } else if r.stretches.is_empty() {
        r.medians.iter().copied().filter(|m| *m > 0.0).map(|m| 1000.0 / m).collect()
    } else {
        Vec::new()
    };
    const MOST: usize = 240;
    if all.len() <= MOST {
        return all;
    }
    let per = all.len().div_ceil(MOST);
    all.chunks(per).map(|c| c.iter().sum::<f64>() / c.len() as f64).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> impl Iterator<Item = String> + '_ {
        text.lines().map(String::from)
    }

    #[test]
    fn reads_what_a_log_says() {
        let log = r#"play.ps1 [release] 41 settings: -Build release -More "HLE_DEFER_LISTS=1;HLE_PLAY_WORKERS=2"
2026-12-09T10:00:00.000Z  INFO hle: started
2026-12-09T10:00:42.500Z  INFO hle_gpu::pipeline: pipelines: every queued one is made
2026-12-09T10:01:00.000Z  INFO hle_gpu::host: 58.0 fps, 17.2 ms/frame (1200 draws)
2026-12-09T10:01:05.000Z  INFO hle_gpu::host: 62.0 fps, 16.1 ms/frame (1300 draws)
2026-12-09T10:01:05.000Z  INFO hle_gpu::host: times between presents over 300 frames: shortest 8.1 ms, median 16.6, 95th percentile 20.1, 99th 24.5, longest 41.0
2026-12-09T10:01:06.000Z ERROR hle_gpu::host: something
"#;
        let r = from_lines(lines(log));
        assert_eq!(r.switches, ["HLE_DEFER_LISTS=1", "HLE_PLAY_WORKERS=2"]);
        assert_eq!(r.menu_s, Some(42.5));
        assert_eq!(r.fps, [58.0, 62.0]);
        assert_eq!(r.mean_fps(), Some(60.0));
        assert_eq!(r.lowest_fps(), Some(58.0));
        assert_eq!(r.stutter, Some((24.5, 41.0)));
        assert_eq!(r.errors, 1);
        assert_eq!(r.broke, 0);
    }

    /// The two lines a start writes today: the switches are in the first one's `-More`, with the page's
    /// own choices; the Lab's go with the Lab's settings.
    #[test]
    fn reads_the_switches_of_todays_start_line() {
        let more = "HLE_ALLOW_NO_RT=1;HLE_ANTILAG2=0;HLE_CONTROLS=pad;HLE_FRAME_GENERATION=off;\
                    HLE_FRAMETIMES=C:\\a b\\frametimes-20261213-025253.txt;HLE_HUD_PLACEMENT=screen edges;\
                    HLE_NV_COMPILER_CORES=0;HLE_OF_MINE=7;HLE_RT_COUNTS_ON_CARD=0;HLE_TEXTURE_DETAIL=full";
        let log = format!(
            "scripts\\play.ps1 -Exe \"C:\\a game\\game.exe\" -Build release -Window borderless -FrameRate 120 -More \"{more}\"\n\
             play.ps1 [release, console by the preset] 22 settings: ALLOW_NO_RT=1 ANTILAG2=0 NV_COMPILER_CORES=0 OF_MINE=7\n"
        );
        let r = from_lines(lines(&log));
        assert_eq!(r.switches, ["HLE_OF_MINE=7"]);
        let mut lab = r.lab.clone();
        lab.sort();
        assert_eq!(lab, ["HLE_NV_COMPILER_CORES=0", "HLE_RT_COUNTS_ON_CARD=0"]);
        let md = markdown(&r, Path::new("run-20261213-025253.log"), 60, 0);
        assert!(md.contains("- `HLE_OF_MINE=7`") && md.contains("- `HLE_NV_COMPILER_CORES=0`"), "{md}");
        assert!(!md.contains("HLE_ANTILAG2"), "{md}");
    }

    /// A start with the page's choices alone has no switch, and the report says so.
    #[test]
    fn the_pages_choices_are_no_switches() {
        let r = from_lines(lines("scripts\\play.ps1 -Build release -More \"HLE_ANTILAG2=1;HLE_EXPOSURE=0\"\n"));
        assert!(r.switches.is_empty() && r.lab.is_empty());
        assert!(markdown(&r, Path::new("run-1.log"), 60, 0).contains("- none (only the preset's and the page's choices)"));
    }

    /// The page's choices here are those `launcher.ps1` passes: one added there is added here too.
    #[test]
    fn the_pages_choices_are_the_scripts() {
        let script = include_str!("../../scripts/launcher.ps1");
        let from = script.find("function Get-PlayArgs").expect("Get-PlayArgs");
        let body = &script[from..from + script[from..].find("\nfunction ").expect("the next function")];
        let mut theirs: Vec<&str> = body
            .split("$more.")
            .skip(1)
            .map(|s| &s[..s.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_')).unwrap_or(s.len())])
            .filter(|s| s.starts_with("HLE_"))
            .collect();
        theirs.sort_unstable();
        theirs.dedup();
        let mut ours = PAGE_CHOICES.to_vec();
        ours.sort_unstable();
        assert_eq!(ours, theirs);
        assert!(!ours.iter().any(|n| crate::lab::is_engine_test(n)), "a page choice is a Lab test too");
    }

    #[test]
    fn the_line_has_at_most_240_points() {
        let r = Report { fps: (0..1000).map(f64::from).collect(), ..Report::default() };
        let s = series(&r);
        assert!(s.len() <= 240 && s.len() >= 200, "{}", s.len());
        assert!((s[0] - 2.0).abs() < 1e-9);
        let few = Report { medians: vec![16.0, 20.0], ..Report::default() };
        assert_eq!(series(&few), vec![62.5, 50.0]);
    }

    #[test]
    fn takes_the_frame_rate_from_the_presents_when_no_fps_line() {
        let log = "2026-12-09T10:00:00.000Z  INFO hle: started
2026-12-09T10:00:10.000Z  INFO hle_gpu::pipeline: pipelines: every queued one is made
2026-12-09T10:00:15.000Z  INFO hle_gpu::host: times between presents over 300 frames: shortest 8.1 ms, median 20.0, 95th percentile 22.0, 99th 25.0, longest 40.0
";
        let r = from_lines(lines(log));
        let (mean, _) = r.fps_text();
        assert!(mean.starts_with("50.0 fps (from the times between presents"), "{mean}");
    }

    /// A stretch as the engine writes it: its 'times between presents' line, then its frame line,
    /// `n` seconds after 00:10:00.
    fn stretch(n: u32, fps: f64, draws: u32, longest: f64) -> String {
        let t = format!("2026-12-12T00:{:02}:{:02}.000000Z", 10 + n / 60, n % 60);
        format!(
            "{t}  INFO hle_gpu::host: times between presents over 300 frames: shortest 0.8 ms, median 16.0, 95th percentile 20.0, 99th 25.0, longest {longest:.1}; change from one to the next: median 1.7 ms\n\
             {t}  INFO hle_gpu::host: {fps:.1} fps, {:.1} ms/frame (6.0 ms preparing: copies 0.1 ms 0.2 MB; 0.1 ms on the GPU; 0.0 ms copying back 0.0 MB), {draws} draws/frame; dropped per frame: 0 without a host pipeline (0 being made), 0 indirect executions; the card about 70% busy\n",
            1000.0 / fps
        )
    }

    #[test]
    fn counts_the_game_itself_not_its_loads_and_menus() {
        let mut log = String::from(
            "2026-12-12T00:01:00.000000Z  INFO hle: started\n\
             2026-12-12T00:09:58.000000Z  INFO hle_gpu::pipeline::make: pipelines: every queued one is made, the title gets its input\n",
        );
        let stretches: [(f64, u32, f64); 19] = [
            (120.0, 14, 9.0),     // the title's menu
            (120.0, 5, 2316.0),   // a load, with its long hitch
            (48.7, 1255, 60.0),   // the fade in after it, part load: out
            (61.3, 1516, 70.0),   // its second stretch, under half the world's middle: out
            (30.0, 7100, 80.0),   // the world
            (33.0, 4000, 90.0),   // a quieter place of the world, reached and left: kept
            (31.0, 2900, 70.0),
            (30.0, 7000, 85.0),
            (75.5, 1816, 40.0),   // a menu of a few seconds inside the world: out
            (30.0, 7400, 95.0),
            (35.0, 6900, 300.0),  // the press that opens the world map: out
            (60.0, 550, 20.0),    // the world map
            (60.0, 552, 20.0),
            (29.0, 7200, 1266.0), // back in the world, with the map's last hitch: out
            (30.0, 7000, 100.0),
            (30.0, 7100, 110.0),  // the last before a load: out
            (60.0, 14, 10.0),     // a load
            (40.0, 1500, 30.0),   // one stretch between two loads: out
            (60.0, 14, 10.0),
        ];
        for (i, (fps, draws, longest)) in stretches.iter().enumerate() {
            log.push_str(&stretch(5 * i as u32, *fps, *draws, *longest));
        }
        log.push_str(&stretch(95, 29.0, 7100, 900.0)); // back in the world after the load: out
        log.push_str(&stretch(100, 31.0, 7100, 65.0));
        // The game quits from a quieter place: the log's end is no load or menu, it stays.
        log.push_str(&stretch(105, 46.0, 2900, 50.0));
        let r = from_lines(lines(&log));
        assert!(r.told_apart);
        assert_eq!(r.fps, [30.0, 33.0, 31.0, 30.0, 30.0, 30.0, 31.0, 46.0]);
        assert_eq!(r.stutter, Some((25.0, 100.0)), "the hitches of the loads and the map are not in play");
        assert_eq!(r.stutter_all, Some((25.0, 2316.0)));
        assert_eq!((r.play_s, r.left_out_s), (40.0, 70.0));
        assert_eq!(r.play_text(), "40 s in play; 1 min 10 s of loads and menus left out");
        assert_eq!(series(&r), r.fps, "one continuous line of the stretches in play");
        let (mean, low) = r.fps_text();
        assert_eq!((mean.as_str(), low.as_str()), ("32.6 fps", "30.0 fps"));
        let md = markdown(&r, Path::new("run-1.log"), 600, 0);
        assert!(md.contains("Frame rate in play, average: 32.6 fps"), "{md}");
        assert!(md.contains("longest frame): 25.0 ms / 100.0 ms"), "{md}");
        assert!(json(&r, Path::new("x.md")).contains(r#""longest":100,"#));
        // How busy the card was: read in play only (every stretch here says 70 %).
        assert_eq!(r.busy.len(), r.fps.len());
        assert_eq!(r.busy_median(), Some(70.0));
        assert!(json(&r, Path::new("x.md")).contains(r#""fpsMean":32.6,"busy":70,"playS":40}"#), "{}", json(&r, Path::new("x.md")));
    }

    #[test]
    fn a_change_in_the_f10_menu_is_a_menu() {
        let mut log = String::from("2026-12-12T00:09:58.000000Z  INFO hle_gpu::pipeline::make: pipelines: every queued one is made\n");
        for (i, (fps, longest)) in [(30.0, 50.0), (31.0, 50.0), (32.0, 60.0), (10.0, 10106.0), (33.0, 1588.0), (34.0, 50.0), (35.0, 50.0)].iter().enumerate() {
            if i == 3 {
                log.push_str("settings       menu: upscaler fsr -> off, at the title's frame reset, which the layer asks for; written to settings.ini\n");
            }
            log.push_str(&stretch(5 * i as u32, *fps, 7000, *longest));
        }
        let r = from_lines(lines(&log));
        assert_eq!(r.stretches.iter().map(|s| s.menu).collect::<Vec<_>>(), [false, false, false, true, false, false, false]);
        // The change's stretch, and the 5 s on each side of it (the menu open, the picture made again).
        assert_eq!(r.fps, [30.0, 31.0, 34.0, 35.0]);
        assert_eq!(r.stutter, Some((25.0, 50.0)));
    }

    #[test]
    fn says_so_when_nothing_was_in_play() {
        let mut log = String::from("2026-12-12T00:09:58.000000Z  INFO hle_gpu::pipeline::make: pipelines: every queued one is made\n");
        for i in 0..4 {
            log.push_str(&stretch(5 * i, 120.0, 14, 9.0));
        }
        let r = from_lines(lines(&log));
        assert!(r.fps.is_empty() && series(&r).is_empty());
        let (mean, _) = r.fps_text();
        assert!(mean.starts_with("no time in play: after the menu only loads and menus (20 s)"), "{mean}");
        assert!(r.stutter_text().starts_with("no time in play"), "{}", r.stutter_text());
        assert!(json(&r, Path::new("x.md")).contains(r#""longest":null"#));
    }

    #[test]
    fn reads_a_log_with_colours_and_microseconds() {
        let log = "\x1b[2m2026-12-11T22:45:00.100000Z\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2mhle_gpu::pipeline::make\x1b[0m\x1b[2m:\x1b[0m pipelines: every queued one is made\n\
                   \x1b[2m2026-12-11T22:45:05.000000Z\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2mhle_gpu::host\x1b[0m\x1b[2m:\x1b[0m 30.0 fps, 33.3 ms/frame (6.0 ms preparing), 7000 draws/frame; the card about 70% busy\n\
                   \x1b[2m2026-12-11T22:45:06.783422Z\x1b[0m \x1b[31mERROR\x1b[0m \x1b[2mhle_gpu::regions\x1b[0m\x1b[2m:\x1b[0m something\n\
                   2026-12-11T22:45:07.466944Z ERROR hle_gpu::regions: something else\n";
        let r = from_lines(lines(log));
        assert_eq!(r.timed, 4);
        assert_eq!(r.errors, 2);
        assert_eq!(r.stretches.len(), 1);
        assert_eq!(r.stretches[0].draws, Some(7000.0));
    }

    #[test]
    fn says_why_a_figure_is_not_there() {
        let r = from_lines(lines("nothing here\n"));
        let md = markdown(&r, Path::new("run-1.log"), 65, 0);
        assert!(md.contains("none from the game"), "{md}");
        assert!(!md.contains("missing"));
        assert!(md.contains("1 min 5 s"));
        assert_eq!(path_beside(Path::new(r"C:\x\run-2026-12-09-1100.log")), Path::new(r"C:\x\report-2026-12-09-1100.md"));
    }
}
