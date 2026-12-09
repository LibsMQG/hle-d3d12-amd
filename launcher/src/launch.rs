//! A start, from Start to the game's own window: its phases, seen in the start's output as it is
//! written, and how far it is. The share of each phase is what it took in this PC's last starts
//! (`%LOCALAPPDATA%\hle\start-phases.txt`, a line per start that reached the window); with none
//! measured yet there is no percentage, only the phase and the time so far.

use std::path::Path;
use std::time::Duration;

/// The phases, in order, and the line of the output that ends each one (the next one's first line).
/// The last one ends when the engine presents to its window: the game is on screen.
pub(crate) const PHASES: [(&str, &str); 4] = [
    // launcher.ps1 checks the choices and the copy of the game, then play.ps1 says its line.
    ("check", "play.ps1 ["),
    // hle.exe starts and reads the game's program.
    ("engine", "mapped at "),
    // The game's parts are loaded and bound, the engine's hooks placed.
    ("title", "hle build "),
    // The graphics card and its driver are made ready, then the window opens.
    ("device", "presenting to a window"),
];

/// How many starts are kept (the share of each phase is their median).
const KEPT: usize = 5;

/// What a start has seen so far: when (from Start) each phase ended.
#[derive(Default, Debug, Clone)]
pub(crate) struct Phases {
    ended: [Option<Duration>; PHASES.len()],
}

/// Where a start is, for the page.
#[derive(Debug, PartialEq)]
pub(crate) struct Progress {
    /// The phase running (0..), or `PHASES.len()` when the window is open.
    pub phase: usize,
    /// Percent, when every phase has a measure from earlier starts.
    pub percent: Option<u32>,
    /// The phase running took longer than it did before.
    pub over: bool,
    /// Seconds left by the measured shares (none without a measure, or with the phase over its time).
    pub left: Option<u64>,
}

impl Phases {
    /// One line of the output, `at` after Start. A later phase's line ends the earlier ones too
    /// (a line not seen is not waited for).
    pub(crate) fn feed(&mut self, line: &str, at: Duration) {
        for (i, (_, marker)) in PHASES.iter().enumerate() {
            if self.ended[i].is_none() && line.contains(marker) {
                for e in &mut self.ended[..=i] {
                    e.get_or_insert(at);
                }
            }
        }
    }

    /// The phase running: the first not ended.
    pub(crate) fn current(&self) -> usize {
        self.ended.iter().position(Option::is_none).unwrap_or(PHASES.len())
    }

    pub(crate) fn window_open(&self) -> bool {
        self.current() == PHASES.len()
    }

    /// How long each phase took, once the window is open.
    pub(crate) fn durations(&self) -> Option<[Duration; PHASES.len()]> {
        let mut out = [Duration::ZERO; PHASES.len()];
        let mut from = Duration::ZERO;
        for (i, e) in self.ended.iter().enumerate() {
            let e = (*e)?;
            out[i] = e.saturating_sub(from);
            from = e;
        }
        Some(out)
    }

    /// Where it is `now` after Start, against what each phase took before (`expected`: none when
    /// no start was measured yet). The bar never passes the end of the phase running before its
    /// line is seen: a phase that takes longer waits at its end, said as `over`.
    pub(crate) fn progress(&self, now: Duration, expected: Option<&[Duration; PHASES.len()]>) -> Progress {
        let phase = self.current();
        let began = if phase == 0 { Duration::ZERO } else { self.ended[phase - 1].unwrap_or_default() };
        let so_far = now.saturating_sub(began);
        let Some(exp) = expected else {
            return Progress { phase, percent: (phase == PHASES.len()).then_some(100), over: false, left: None };
        };
        if phase == PHASES.len() {
            return Progress { phase, percent: Some(100), over: false, left: None };
        }
        let total: f64 = exp.iter().map(Duration::as_secs_f64).sum();
        if total <= 0.0 {
            return Progress { phase, percent: None, over: false, left: None };
        }
        let done: f64 = exp[..phase].iter().map(Duration::as_secs_f64).sum();
        let this = exp[phase].as_secs_f64();
        let over = so_far.as_secs_f64() > this;
        let part = so_far.as_secs_f64().min(this);
        // 99 at most until the window is there.
        let percent = (((done + part) / total) * 100.0).floor().min(99.0) as u32;
        let left = (!over).then(|| (total - done - part).ceil().max(1.0) as u64);
        Progress { phase, percent: Some(percent), over, left }
    }
}

/// The share of each phase: the median of the starts kept (none kept: none).
pub(crate) fn expected(kept: &str) -> Option<[Duration; PHASES.len()]> {
    let starts: Vec<[u64; PHASES.len()]> = kept.lines().filter_map(parse_line).collect();
    if starts.is_empty() {
        return None;
    }
    let mut out = [Duration::ZERO; PHASES.len()];
    for (i, o) in out.iter_mut().enumerate() {
        let mut v: Vec<u64> = starts.iter().map(|s| s[i]).collect();
        v.sort_unstable();
        *o = Duration::from_millis(v[v.len() / 2]);
    }
    Some(out)
}

fn parse_line(line: &str) -> Option<[u64; PHASES.len()]> {
    let mut out = [0u64; PHASES.len()];
    let mut it = line.split_whitespace();
    for o in &mut out {
        *o = it.next()?.parse().ok()?;
    }
    it.next().is_none().then_some(out)
}

/// The kept starts with this one added, the oldest ones dropped past `KEPT`.
pub(crate) fn with_start(kept: &str, took: &[Duration; PHASES.len()]) -> String {
    let mut lines: Vec<String> = kept.lines().filter(|l| parse_line(l).is_some()).map(str::to_owned).collect();
    lines.push(took.iter().map(|d| d.as_millis().to_string()).collect::<Vec<_>>().join(" "));
    let skip = lines.len().saturating_sub(KEPT);
    let mut out = lines[skip..].join("\n");
    out.push('\n');
    out
}

/// Reads the kept starts (none when the file is not there).
pub(crate) fn read_kept(file: &Path) -> String {
    std::fs::read_to_string(file).unwrap_or_default()
}

/// The page's message for a start where it is.
pub(crate) fn json(p: &Progress, elapsed: Duration) -> String {
    let key = PHASES.get(p.phase).map_or("window", |(k, _)| k);
    format!(
        r#"{{"kind":"launch","phase":{},"of":{},"key":"{key}","percent":{},"over":{},"elapsed":{},"left":{}}}"#,
        p.phase,
        PHASES.len(),
        p.percent.map_or("null".to_owned(), |v| v.to_string()),
        p.over,
        elapsed.as_secs(),
        p.left.map_or("null".to_owned(), |v| v.to_string())
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    /// The lines of a real start (2026-12-09, RX 7900 XTX), in order.
    const LINES: [&str; 4] = [
        r#"play.ps1 [release, console series-x] 17 settings: ANTILAG2=1"#,
        "mapped at      0x7fff1ffd0000 (preferred 0x140000000)",
        r#"2026-12-09T13:58:21.737917Z  INFO hle_gpu::host: hle build dev build="dev""#,
        "2026-12-09T13:58:50.757818Z  INFO hle_gpu::host: swap chain: presenting to a window width=2560 height=1440 format=28 tearing=true",
    ];

    #[test]
    fn phases_follow_the_lines() {
        let mut p = Phases::default();
        assert_eq!(p.current(), 0);
        p.feed("hle            build dev", s(1));
        assert_eq!(p.current(), 0, "the header is not the engine's hle build line");
        for (i, l) in LINES.iter().enumerate() {
            p.feed(l, s(10 * (i as u64 + 1)));
            assert_eq!(p.current(), i + 1);
        }
        assert!(p.window_open());
        assert_eq!(p.durations(), Some([s(10); 4]));
    }

    #[test]
    fn a_later_line_ends_the_earlier_phases() {
        let mut p = Phases::default();
        p.feed(LINES[2], s(30));
        assert_eq!(p.current(), 3);
        assert_eq!(p.durations(), None);
        p.feed(LINES[3], s(40));
        assert_eq!(p.durations(), Some([s(30), s(0), s(0), s(10)]));
    }

    #[test]
    fn no_measure_no_percent() {
        let mut p = Phases::default();
        assert_eq!(p.progress(s(5), None), Progress { phase: 0, percent: None, over: false, left: None });
        p.feed(LINES[0], s(1));
        assert_eq!(p.progress(s(5), None).percent, None);
        for l in &LINES {
            p.feed(l, s(9));
        }
        assert_eq!(p.progress(s(9), None).percent, Some(100));
    }

    #[test]
    fn percent_is_the_measured_share() {
        // Before: 1 s, 5 s, 10 s, 24 s = 40 s.
        let exp = [s(1), s(5), s(10), s(24)];
        let mut p = Phases::default();
        assert_eq!(p.progress(s(0), Some(&exp)).percent, Some(0));
        p.feed(LINES[0], s(1));
        // 1 + 2 of 40 s.
        assert_eq!(p.progress(s(3), Some(&exp)).percent, Some(7));
        p.feed(LINES[1], s(6));
        p.feed(LINES[2], s(16));
        // 16 + 12 of 40.
        assert_eq!(p.progress(s(28), Some(&exp)), Progress { phase: 3, percent: Some(70), over: false, left: Some(12) });
    }

    #[test]
    fn a_slow_phase_waits_at_its_end() {
        let exp = [s(1), s(5), s(10), s(24)];
        let mut p = Phases::default();
        p.feed(LINES[0], s(1));
        // The engine's phase should end at 6 s (15 %): at 30 s it is still there, said as over.
        assert_eq!(p.progress(s(30), Some(&exp)), Progress { phase: 1, percent: Some(15), over: true, left: None });
        // The last phase never shows 100 before the window.
        for l in &LINES[1..3] {
            p.feed(l, s(31));
        }
        assert_eq!(p.progress(s(500), Some(&exp)).percent, Some(99));
        p.feed(LINES[3], s(501));
        assert_eq!(p.progress(s(501), Some(&exp)).percent, Some(100));
    }

    #[test]
    fn kept_starts_and_their_median() {
        assert_eq!(expected(""), None);
        assert_eq!(expected("garbage\n1 2 3\n"), None);
        let mut kept = String::new();
        for n in [10u64, 30, 20] {
            kept = with_start(&kept, &[s(n), s(n), s(n), s(n)]);
        }
        assert_eq!(expected(&kept), Some([s(20); 4]));
        for n in 0..10u64 {
            kept = with_start(&kept, &[s(n); 4]);
        }
        assert_eq!(kept.lines().count(), KEPT);
        assert_eq!(expected(&kept), Some([s(7); 4]));
    }

    #[test]
    fn the_page_message() {
        let p = Progress { phase: 1, percent: Some(15), over: false, left: Some(34) };
        assert_eq!(
            json(&p, s(30)),
            r#"{"kind":"launch","phase":1,"of":4,"key":"engine","percent":15,"over":false,"elapsed":30,"left":34}"#
        );
        let p = Progress { phase: 4, percent: None, over: false, left: None };
        assert!(json(&p, s(3)).contains(r#""key":"window","percent":null"#));
    }
}
