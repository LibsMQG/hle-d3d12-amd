// Author: libs (hle-d3d12-amd)
//! Diagnostics (`HLE_SIZING=1`, diagnostics builds): counts that size
//! changes before they are made. Nothing here changes what the host does.
//!
//! - The refreshes in front of a submission's steps ([`Batch::refresh_front`])
//!   take one span per copy, from the lowest start to the highest end of what
//!   the lists refresh. Counted beside it: the same refreshes as sparse spans
//!   (ranges of a copy closer than 64 KiB or 2 MiB joined), the bytes and the
//!   spans each way.
//! - The submission's one write-watch asking (`HLE_ASK_ONCE`) asks per copy
//!   the span of its refreshed ranges, and joins copies within
//!   `watch::AHEAD_GAP`. Counted beside it: what it asks today and what it
//!   would ask with sparse ranges, joined within 8 MiB, 2 MiB or only where
//!   they touch: bytes and kernel askings. (Ranges the asking leaves out,
//!   read-only or view memory, are not left out here.)
//! - The once-a-second sweep: the time of each call and of its parts.
//! - The spare memory submissions' sends come from: kept, made, dropped.
//! - `GlobalMemoryStatusEx` calls by where they come from: calls, time, the
//!   longest (the sweep's residency refresh took 20 ms a call in the cell).
//! - The list scratch chunks made, freed by the sweep's trim and over the
//!   cap, kept; the sweeps per frame (`HLE_CHUNK_TRIM_IDLE`).
//! - The sweep's look over the title's textures: textures looked at, those
//!   without a host copy, candidates, copies let go, the time under the
//!   table's lock and in all (`HLE_SWEEP_CHUNKED`).
//!
//! [`Batch::refresh_front`]: super::Batch

use std::sync::atomic::{AtomicU64, Ordering};

use super::{ByCopy, HostList, Step};

/// Whether the counts are taken (`HLE_SIZING=1`, or `=light` for all
/// but the costly ones of the ranges: [`spans_on`]).
pub(super) fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HLE_SIZING").is_some_and(|v| v == "1" || v == "light"))
}

/// Whether the ranges of the front refreshes and of the asking are counted
/// too (`HLE_SIZING=1`; 2-5 ms a frame of the submitting thread).
fn spans_on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("HLE_SIZING").is_some_and(|v| v == "1"))
}

/// Since the last frame-rate line, the refreshes in front: submissions,
/// copies (one span each) and their bytes; sparse spans at 64 KiB, their
/// bytes; the same with at most 8 spans a copy (else one), spans and bytes;
/// sparse spans at 2 MiB, their bytes; nanoseconds counting.
static FRONT: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];

/// Since the last frame-rate line, the submission's asking: submissions;
/// askings and bytes as today; sparse joined within 8 MiB, 2 MiB, touching
/// (askings and bytes each); nanoseconds counting.
static ASK: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];

/// Ranges of a copy closer than `gap` bytes joined: (bytes, spans).
/// `ranges` sorted by their starts.
fn sparse(ranges: &[(usize, usize)], gap: usize) -> (u64, u64) {
    let (mut bytes, mut spans) = (0u64, 0u64);
    let mut at = 0;
    while at < ranges.len() {
        let (from, mut to) = ranges[at];
        at += 1;
        while at < ranges.len() && ranges[at].0 <= to.saturating_add(gap) {
            to = to.max(ranges[at].1);
            at += 1;
        }
        bytes += (to - from) as u64;
        spans += 1;
    }
    (bytes, spans)
}

/// Kernel askings and bytes for page ranges `pieces`, joined as
/// `watch::ask_ahead` joins them: in order of their starts, within `gap`
/// pages, an asking covering at most `watch::AHEAD_MAX` pages; each run one
/// asking (a range alone too: the asking's second part asks it).
fn askings(pieces: &mut [(usize, usize)], gap: usize) -> (u64, u64) {
    pieces.sort_unstable();
    let (mut calls, mut pages) = (0u64, 0usize);
    let mut i = 0;
    while i < pieces.len() {
        let first = pieces[i].0;
        let mut last = pieces[i].1;
        let mut k = i + 1;
        while k < pieces.len() && pieces[k].0 <= last + gap && last.max(pieces[k].1) - first <= crate::watch::AHEAD_MAX {
            last = last.max(pieces[k].1);
            k += 1;
        }
        calls += 1;
        pages += last - first;
        i = k;
    }
    (calls, (pages * crate::watch::PAGE) as u64)
}

/// Before a submission's steps: what its front refreshes (if `front`) and
/// its one asking (if `ask`) cover, each way. `parts`: where another part of
/// the submission begins, as [`Batch::refresh_front`] takes them.
///
/// [`Batch::refresh_front`]: super::Batch
pub(super) fn submission(runs: &[&HostList], parts: &[usize], front: bool, ask: bool) {
    if !spans_on() || !(front || ask) {
        return;
    }
    let started = std::time::Instant::now();
    if front {
        front_counts(runs, parts);
    }
    let fronted = started.elapsed().as_nanos() as u64;
    if ask {
        ask_counts(runs);
    }
    FRONT[9].fetch_add(fronted, Ordering::Relaxed);
    ASK[9].fetch_add(started.elapsed().as_nanos() as u64 - fronted, Ordering::Relaxed);
}

/// [`submission`]'s front refreshes, by the rule of `front_spans`: a copy's
/// refreshes count unless a list of the same part gave the copy to shaders
/// before them.
fn front_counts(runs: &[&HostList], parts: &[usize]) {
    struct Copy {
        ranges: Vec<(usize, usize)>,
        given: u32,
    }
    let mut at: ByCopy<usize> = ByCopy::default();
    let mut copies: Vec<Copy> = Vec::new();
    let mut index = |key: usize, copies: &mut Vec<Copy>| {
        *at.entry(key).or_insert_with(|| {
            copies.push(Copy { ranges: Vec::new(), given: 0 });
            copies.len() - 1
        })
    };
    let mut part = 1;
    for (n, list) in runs.iter().enumerate() {
        if parts.contains(&n) {
            part += 1;
        }
        for step in &list.deferred().copies {
            match step {
                Step::Refresh(shadow, from, len) if *len > 0 => {
                    let i = index(std::sync::Arc::as_ptr(shadow) as usize, &mut copies);
                    if copies[i].given != part {
                        copies[i].ranges.push((*from, *from + *len));
                    }
                }
                Step::GpuWrite(shadow, ..) => {
                    let i = index(std::sync::Arc::as_ptr(shadow) as usize, &mut copies);
                    copies[i].given = part;
                }
                _ => {}
            }
        }
    }
    let mut sums = [0u64; 8];
    for copy in &mut copies {
        if copy.ranges.is_empty() {
            continue;
        }
        copy.ranges.sort_unstable();
        let envelope = (copy.ranges.iter().map(|r| r.1).max().unwrap_or(0) - copy.ranges[0].0) as u64;
        let (near, near_spans) = sparse(&copy.ranges, 64 << 10);
        let (wide, wide_spans) = sparse(&copy.ranges, 2 << 20);
        let (bounded, bounded_spans) = if near_spans > 8 { (envelope, 1) } else { (near, near_spans) };
        for (sum, n) in sums.iter_mut().zip([1, envelope, near_spans, near, bounded_spans, bounded, wide_spans, wide]) {
            *sum += n;
        }
    }
    FRONT[0].fetch_add(1, Ordering::Relaxed);
    for (i, n) in sums.into_iter().enumerate() {
        FRONT[i + 1].fetch_add(n, Ordering::Relaxed);
    }
}

/// [`submission`]'s one asking: per copy the span of its refreshed ranges
/// (today), or the ranges themselves (sparse), in pages, joined.
fn ask_counts(runs: &[&HostList]) {
    let page = crate::watch::PAGE;
    let mut spans: ByCopy<(usize, usize)> = ByCopy::default();
    let mut pieces: Vec<(usize, usize)> = Vec::new();
    for list in runs {
        for step in &list.deferred().copies {
            if let Step::Refresh(shadow, address, len) = step
                && *len > 0
                && shadow.asked_ahead()
            {
                let span = spans.entry(std::sync::Arc::as_ptr(shadow) as usize).or_insert((*address, *address + *len));
                *span = (span.0.min(*address), span.1.max(*address + *len));
                pieces.push((*address / page, (*address + *len).div_ceil(page)));
            }
        }
    }
    let mut today: Vec<(usize, usize)> = spans.into_values().map(|(from, to)| (from / page, to.div_ceil(page))).collect();
    let counts = [
        askings(&mut today, crate::watch::AHEAD_GAP),
        askings(&mut pieces, crate::watch::AHEAD_GAP),
        askings(&mut pieces, (2 << 20) / page),
        askings(&mut pieces, 0),
    ];
    ASK[0].fetch_add(1, Ordering::Relaxed);
    for (i, (calls, bytes)) in counts.into_iter().enumerate() {
        ASK[1 + 2 * i].fetch_add(calls, Ordering::Relaxed);
        ASK[2 + 2 * i].fetch_add(bytes, Ordering::Relaxed);
    }
}

/// For the frame-rate line: the counts since the last one, per frame.
pub(super) fn line(frames: f64) {
    if !on() {
        return;
    }
    let f: Vec<f64> = FRONT.iter().map(|n| n.swap(0, Ordering::Relaxed) as f64 / frames).collect();
    let a: Vec<f64> = ASK.iter().map(|n| n.swap(0, Ordering::Relaxed) as f64 / frames).collect();
    let mb = |bytes: f64| bytes / 1048576.0;
    let share = |part: f64, whole: f64| if whole > 0.0 { part / whole * 100.0 } else { 0.0 };
    if f[0] > 0.0 {
        tracing::info!(
            "sizing: refreshes in front per frame: {:.1} submissions; one span a copy {:.0} spans, {:.1} MB; sparse within 64 KiB {:.0} \
             spans, {:.1} MB ({:.0} %); the same with at most 8 spans a copy {:.0} spans, {:.1} MB ({:.0} %); sparse within 2 MiB {:.0} \
             spans, {:.1} MB ({:.0} %); counted in {:.2} ms",
            f[0],
            f[1],
            mb(f[2]),
            f[3],
            mb(f[4]),
            share(f[4], f[2]),
            f[5],
            mb(f[6]),
            share(f[6], f[2]),
            f[7],
            mb(f[8]),
            share(f[8], f[2]),
            f[9] / 1e6,
        );
    }
    {
        let calls = &crate::residency::STATUS_CALLS;
        let c: Vec<[f64; 3]> = calls
            .iter()
            .map(|at| {
                let [n, ns, most] = [0, 1, 2].map(|i| at[i].swap(0, Ordering::Relaxed) as f64);
                [n, ns / 1e6, most / 1e6]
            })
            .collect();
        if c.iter().any(|at| at[0] > 0.0) {
            tracing::info!(
                "sizing: GlobalMemoryStatusEx per frame: the sweep's {:.2} calls, {:.2} ms; the commit sample's {:.2} calls, {:.2} ms; \
                 others {:.2} calls, {:.2} ms; the longest call since the last line: sweep {:.1} ms, commit sample {:.1} ms, others {:.1} ms",
                c[0][0] / frames,
                c[0][1] / frames,
                c[1][0] / frames,
                c[1][1] / frames,
                c[2][0] / frames,
                c[2][1] / frames,
                c[0][2],
                c[1][2],
                c[2][2],
            );
        }
    }
    {
        let c: Vec<f64> = CHUNKS.iter().map(|n| n.swap(0, Ordering::Relaxed) as f64 / frames).collect();
        let [sweeps, ns, longest] = [0, 1, 2].map(|i| SWEEP_FRAME[i].swap(0, Ordering::Relaxed) as f64);
        let (kept, kept_bytes, idle) = super::scratch_kept();
        tracing::info!(
            "sizing: list scratch per frame: {:.2} chunks made ({:.1} MB), {:.2} freed by the sweep's trim ({:.1} MB), {:.2} freed \
             over the cap ({:.1} MB); kept now {kept} ({:.0} MB); sweeps {:.3} a frame, {:.2} ms a frame, the longest {:.1} ms \
             (HLE_CHUNK_TRIM_IDLE is {})",
            c[0],
            mb(c[1]),
            c[2],
            mb(c[3]),
            c[4],
            mb(c[5]),
            mb(kept_bytes as f64),
            sweeps / frames,
            ns / 1e6 / frames,
            longest / 1e6,
            if idle { "on" } else { "off" },
        );
    }
    {
        let t: Vec<f64> = TEXSWEEP.iter().map(|n| n.swap(0, Ordering::Relaxed) as f64).collect();
        if t[0] > 0.0 {
            let each = |v: f64| v / t[0].max(1.0);
            tracing::info!(
                "sizing: the sweep's look over the title's textures: {:.0} looks ({:.0} the room rule asked for, {:.0} a wait \
                 skipped, {:.0} stopped at the cap); a look: {:.0} textures looked at ({:.0} with no host copy), {:.0} held, \
                 {:.1} let go ({:.1} MB), {:.2} ms under the table's lock, {:.2} ms in all; {:.2} ms a frame, the longest look \
                 {:.1} ms (HLE_SWEEP_CHUNKED is {})",
                t[0],
                t[1],
                t[10],
                t[11],
                each(t[2]),
                each(t[3]),
                each(t[4]),
                each(t[5]),
                mb(each(t[6])),
                each(t[7]) / 1e6,
                each(t[8]) / 1e6,
                t[8] / 1e6 / frames,
                t[9] / 1e6,
                if crate::resource::sweep_chunked() { "on" } else { "off" },
            );
        }
    }
    if a[0] > 0.0 {
        tracing::info!(
            "sizing: the submission's asking per frame: {:.1} submissions; as today (a span a copy, joined within 8 MiB) {:.0} askings, \
             {:.1} MB; sparse joined within 8 MiB {:.0} askings, {:.1} MB ({:.0} %); within 2 MiB {:.0} askings, {:.1} MB ({:.0} %); \
             touching only {:.0} askings, {:.1} MB ({:.0} %); counted in {:.2} ms",
            a[0],
            a[1],
            mb(a[2]),
            a[3],
            mb(a[4]),
            share(a[4], a[2]),
            a[5],
            mb(a[6]),
            share(a[6], a[2]),
            a[7],
            mb(a[8]),
            share(a[8], a[2]),
            a[9] / 1e6,
        );
    }
}

/// The sweep's parts, in order: the probe and the once-a-second gate, the
/// book check, residency (and the trim under pressure), the pool's room, the
/// pipeline library's trim, idle copies, textures, resources and lists let
/// go, the housekeeping line.
const SWEEP_PARTS: [&str; 10] = [
    "probe",
    "book",
    "residency",
    "pool room",
    "library",
    "copies let go",
    "textures let go",
    "resources let go",
    "lists let go",
    "housekeeping",
];

/// Sweeps per sweep line.
const SWEEPS_A_LINE: u64 = 30;

/// Since the last frame-rate line, the list scratch chunks: made and their
/// bytes, freed by the sweep's trim and their bytes, freed when given back
/// past the cap and their bytes.
pub(super) static CHUNKS: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// Since the last frame-rate line, the sweeps: calls, nanoseconds in all,
/// the longest.
static SWEEP_FRAME: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

/// Since the last frame-rate line, the sweep's look over the title's
/// textures (`crate::resource::let_go_idle`): looks, those the room rule
/// asked for, textures looked at, those without a host copy, candidates
/// held, copies let go, their bytes, nanoseconds under the table's lock,
/// nanoseconds in all, the longest look, looks a wait skipped, looks that
/// stopped at the cap.
pub(crate) static TEXSWEEP: [AtomicU64; 12] = [const { AtomicU64::new(0) }; 12];

/// Since the last sweep line: calls, nanoseconds in all, the longest call;
/// then per part nanoseconds in all and the longest.
static SWEEPS: std::sync::Mutex<([u64; 3], [[u64; 2]; SWEEP_PARTS.len()])> =
    std::sync::Mutex::new(([0; 3], [[0; 2]; SWEEP_PARTS.len()]));

/// Times one sweep's parts.
pub(super) struct Sweep {
    began: std::time::Instant,
    last: std::time::Instant,
    parts: [u64; SWEEP_PARTS.len()],
}

impl Sweep {
    pub(super) fn begin() -> Sweep {
        let now = std::time::Instant::now();
        Sweep { began: now, last: now, parts: [0; SWEEP_PARTS.len()] }
    }

    /// What came since the last part was part `i`.
    pub(super) fn part(&mut self, i: usize) {
        let now = std::time::Instant::now();
        self.parts[i] += (now - self.last).as_nanos() as u64;
        self.last = now;
    }

    /// The sweep is done: counted, and said if it was long or a line is due.
    pub(super) fn done(self) {
        if !on() {
            return;
        }
        let took = self.began.elapsed().as_nanos() as u64;
        SWEEP_FRAME[0].fetch_add(1, Ordering::Relaxed);
        SWEEP_FRAME[1].fetch_add(took, Ordering::Relaxed);
        SWEEP_FRAME[2].fetch_max(took, Ordering::Relaxed);
        let ms = |ns: u64| ns as f64 / 1e6;
        let parts = |values: &mut dyn Iterator<Item = (usize, f64)>| {
            values.filter(|(_, v)| *v >= 0.05).map(|(i, v)| format!("{} {v:.2}", SWEEP_PARTS[i])).collect::<Vec<_>>().join(", ")
        };
        if took >= 4_000_000 {
            tracing::info!(
                "sizing: a sweep took {:.1} ms: {}",
                ms(took),
                parts(&mut self.parts.iter().enumerate().map(|(i, &n)| (i, ms(n))))
            );
        }
        let mut sweeps = SWEEPS.lock().unwrap_or_else(|e| e.into_inner());
        let (calls, each) = &mut *sweeps;
        calls[0] += 1;
        calls[1] += took;
        calls[2] = calls[2].max(took);
        for (sum, &n) in each.iter_mut().zip(&self.parts) {
            sum[0] += n;
            sum[1] = sum[1].max(n);
        }
        if calls[0] < SWEEPS_A_LINE {
            return;
        }
        let n = calls[0];
        tracing::info!(
            "sizing: sweeps, the last {n}: mean {:.2} ms, the longest {:.2} ms; mean by part (ms): {}; the longest by part (ms): {}",
            ms(calls[1]) / n as f64,
            ms(calls[2]),
            parts(&mut each.iter().enumerate().map(|(i, s)| (i, ms(s[0]) / n as f64))),
            parts(&mut each.iter().enumerate().map(|(i, s)| (i, ms(s[1])))),
        );
        *sweeps = ([0; 3], [[0; 2]; SWEEP_PARTS.len()]);
        drop(sweeps);
        spares_line();
    }
}

/// Since the last sweep line, the submissions' spare send memory: spares
/// taken, buffers made and their bytes, spares dropped over the cap and
/// their bytes, the most kept at once (bytes).
pub(super) static SPARES: [AtomicU64; 6] = [const { AtomicU64::new(0) }; 6];

/// After a sweep line: the spare send memory.
fn spares_line() {
    let s: Vec<u64> = SPARES.iter().map(|n| n.swap(0, Ordering::Relaxed)).collect();
    let (kept, bytes, cap) = super::send::spares();
    let mb = |b: u64| b as f64 / 1048576.0;
    tracing::info!(
        "sizing: spare send memory: {kept} buffers kept, {:.0} MB (at most {:.0} MB); since the last line: the most kept {:.0} MB, \
         {} spares taken, {} buffers made ({:.0} MB), {} dropped over the cap ({:.0} MB)",
        mb(bytes),
        mb(cap),
        mb(s[5]),
        s[0],
        s[1],
        mb(s[2]),
        s[3],
        mb(s[4]),
    );
}

#[cfg(test)]
mod tests {
    use super::{askings, sparse};

    #[test]
    fn sparse_spans_join_ranges_closer_than_the_gap() {
        let ranges = [(0, 10), (12, 20), (40, 50), (45, 60), (100, 101)];
        assert_eq!(sparse(&ranges, 0), (10 + 8 + 20 + 1, 4));
        assert_eq!(sparse(&ranges, 2), (20 + 20 + 1, 3));
        assert_eq!(sparse(&ranges, 40), (101, 1));
        assert_eq!(sparse(&[], 5), (0, 0));
    }

    #[test]
    fn askings_join_as_the_asking_ahead_does() {
        let page = crate::watch::PAGE as u64;
        // Two close, one far: within 3 pages two askings (within 4, one).
        let mut pieces = vec![(10, 12), (0, 2), (4, 6)];
        assert_eq!(askings(&mut pieces, 3), (2, (6 + 2) * page));
        assert_eq!(askings(&mut pieces, 4), (1, 12 * page));
        // Touching only: three.
        assert_eq!(askings(&mut pieces, 0), (3, 6 * page));
        // Overlapping ranges are counted once.
        let mut pieces = vec![(0, 8), (2, 4), (6, 10)];
        assert_eq!(askings(&mut pieces, 0), (1, 10 * page));
        // Never more than the asking's most in one.
        let most = crate::watch::AHEAD_MAX;
        let mut pieces = vec![(0, most - 1), (most, most + 2)];
        assert_eq!(askings(&mut pieces, 8), (2, (most - 1 + 2) as u64 * page));
    }
}
