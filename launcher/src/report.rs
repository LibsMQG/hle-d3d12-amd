//! A start's report, read from its log when it ends: the extra settings it ran with (the
//! switches), how long the title took to its menu, the frame rate over the game and its lowest
//! stretch, the longest stutters, and the errors. Shown on Home as "How the last game went" and
//! kept beside the log (`report-<date>-<time>.md`), so that a test with some switches on comes
//! with its own numbers. Never a figure left blank: one the log does not say outright is taken
//! from another of its lines (the frame rate from the times between presents), else the report
//! says why it is not there and what it looked for.

use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// What a log says of its start.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Report {
    /// The extra settings (`-More "A=1;B=2"`), each `NAME=value`.
    pub(crate) switches: Vec<String>,
    /// Seconds from the log's first line to the title's menu taking input.
    pub(crate) menu_s: Option<f64>,
    /// The frame rate of each five-second stretch after the menu.
    pub(crate) fps: Vec<f64>,
    /// The worst 99th percentile and the longest time between presents, in ms.
    pub(crate) stutter: Option<(f64, f64)>,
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
}

impl Report {
    pub(crate) fn mean_fps(&self) -> Option<f64> {
        (!self.fps.is_empty()).then(|| self.fps.iter().sum::<f64>() / self.fps.len() as f64)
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

    /// The frame rate (average, lowest 5 s), from its own lines, else from the times between
    /// presents, else from the frames while loading, else why none.
    pub(crate) fn fps_text(&self) -> (String, String) {
        if let (Some(a), Some(l)) = (self.mean_fps(), self.lowest_fps()) {
            return (format!("{a:.1} fps"), format!("{l:.1} fps"));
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

    /// The worst stutter, or why it is not known.
    pub(crate) fn stutter_text(&self) -> String {
        if let Some((p99, longest)) = self.stutter {
            return format!("{p99:.1} ms / {longest:.1} ms");
        }
        self.no_game().unwrap_or_else(|| {
            "no 'times between presents' line: the game ended before its first count of presents".to_owned()
        })
    }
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
    for line in lines {
        let t = time_of(&line);
        r.lines += 1;
        if t.is_some() {
            r.timed += 1;
        }
        if first.is_none() {
            first = t;
        }
        if r.switches.is_empty()
            && line.starts_with("play.ps1 [")
            && let Some(at) = line.find("-More \"")
        {
            let rest = &line[at + 7..];
            let more = &rest[..rest.find('"').unwrap_or(rest.len())];
            r.switches = more.split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect();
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
            if at_menu { r.fps.push(fps) } else { r.fps_before_menu.push(fps) }
        }
        if line.contains("times between presents over")
            && let (Some(p99), Some(longest)) = (number_after(&line, "99th"), number_after(&line, "longest"))
        {
            let (a, b) = r.stutter.unwrap_or((0.0, 0.0));
            r.stutter = Some((a.max(p99), b.max(longest)));
            if let Some(m) = number_after(&line, "median") {
                r.medians.push(m);
            }
        }
        if t.is_some() && line.get(24..).is_some_and(|rest| rest.trim_start().starts_with("ERROR")) {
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
        o.push_str("- none (only the preset's and the page's choices)\n");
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
    o.push_str(&format!("- Frame rate, average: {mean}\n"));
    o.push_str(&format!("- Frame rate, lowest 5 s: {low}\n"));
    o.push_str(&format!("- Stutters (worst 99th percentile / longest frame): {}\n", r.stutter_text()));
    o.push_str(&format!("- Errors in the log: {}; lines saying the game broke: {}\n", r.errors, r.broke));
    o
}

/// The report as a JSON object for the page: each figure as the text to show.
pub(crate) fn json(r: &Report, file: &Path) -> String {
    let (mean, low) = r.fps_text();
    format!(
        r#"{{"switches":[{}],"lab":[{}],"menu":{},"fps":{},"low":{},"stutter":{},"errors":{},"broke":{},"file":{},"series":[{}],"longest":{},"noRt":{}}}"#,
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
    )
}

/// The frame rate over the game for Home's line: each five-second stretch after the menu, else
/// each 'times between presents' median as a rate; at most 240 points (neighbours averaged).
pub(crate) fn series(r: &Report) -> Vec<f64> {
    let all: Vec<f64> = if r.fps.is_empty() {
        r.medians.iter().copied().filter(|m| *m > 0.0).map(|m| 1000.0 / m).collect()
    } else {
        r.fps.clone()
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
