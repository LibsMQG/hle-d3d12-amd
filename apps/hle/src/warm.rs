//! `hle warm`: host pipelines made ahead of a run (`known_pipelines`), in
//! processes of their own: a compiler that crashes or hangs costs one pipeline.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use hle_system::known_pipelines as known;

/// Pipelines a process makes before another takes its place: the compiler's
/// and the translations' memory goes with it.
const AT_ONCE: usize = 40;
/// A pipeline that takes longer is taken for one the compiler hangs on.
const LONGEST: Duration = Duration::from_secs(180);

/// As the runs count one that takes long.
const SLOW_MS: f64 = 1000.0;

fn folder() -> Result<PathBuf> {
    let cfg = hle_core::Config::load()?;
    Ok(cfg.cache_subdir("shaders")?.with_file_name("pipelines"))
}

/// The pipelines within `places` of one earlier runs drew with (`drawn`, by
/// number in the book), in the book's order, which is the order the title
/// created them in: nearest first, then by number. The title creates the
/// pipelines of one family together, and those a drive met for the first
/// time lay near the ones earlier runs drew with: of the lists of two of our
/// caches, read offline, within 20 places held 91-92 % of them (13,463
/// pipelines more than the 2,857 drawn with), within 5 places 67-69 %
/// (7,410 more).
fn near(drawn: &[bool], places: usize) -> Vec<usize> {
    let len = drawn.len();
    let mut far = vec![usize::MAX; len];
    let mut last = None;
    for n in 0..len {
        if drawn[n] {
            last = Some(n);
        } else if let Some(at) = last {
            far[n] = n - at;
        }
    }
    let mut next = None;
    for n in (0..len).rev() {
        if drawn[n] {
            next = Some(n);
        } else if let Some(at) = next {
            far[n] = far[n].min(at - n);
        }
    }
    let mut out: Vec<usize> = (0..len).filter(|&n| far[n] <= places).collect();
    out.sort_by_key(|&n| (far[n], n));
    out
}

/// The ms each pipeline in `slow-pipelines.txt` took at most, by key: the
/// runs write those that took [`SLOW_MS`] or more in game, `hle warm` those
/// it made (a key may be there more than once, and blank lines between).
fn slow_list(text: &str) -> HashMap<&str, f64> {
    let mut out: HashMap<&str, f64> = HashMap::new();
    for (key, ms) in text.lines().filter_map(|l| l.trim().split_once(' ')) {
        if let Ok(ms) = ms.trim().parse::<f64>() {
            let at = out.entry(key).or_insert(ms);
            *at = at.max(ms);
        }
    }
    out
}

/// The pipelines (by number in the book) an earlier run or warm took long to
/// make, heaviest first, but for those `skip` leaves out. One that takes
/// seconds to make in game costs as many seconds of frames of half a second
/// (each frame waits for it up to `HLE_PIPELINE_WAIT_MS`, its draws dropped
/// meanwhile); their weight comes back with another translation: of those
/// that took 1 s or more in three of our caches under an earlier translator,
/// 86-93 % did again under the next, and of the 54 that a drive made in game
/// that took 1 s or more, 52 had taken that long before.
fn heavy(keys: &[String], weights: &HashMap<&str, f64>, skip: impl Fn(usize) -> bool) -> Vec<usize> {
    let mut out: Vec<usize> = (0..keys.len())
        .filter(|&n| weights.get(keys[n].as_str()).is_some_and(|&ms| ms >= SLOW_MS) && !skip(n))
        .collect();
    out.sort_by(|&a, &b| weights[keys[b].as_str()].total_cmp(&weights[keys[a].as_str()]).then(a.cmp(&b)));
    out
}

/// `at` as ms since 1970, for a process of our own (`--stop-at`).
fn wall_ms(at: Instant) -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    (now + at.saturating_duration_since(Instant::now())).as_millis() as u64
}

/// What the processes that make pipelines share.
struct Makers<'a> {
    keys: &'a [String],
    fingerprint: &'a str,
    progress: &'a crate::progress::Progress,
    done_out: Mutex<std::fs::File>,
    slow_out: Mutex<std::fs::File>,
    bad_out: Mutex<std::fs::File>,
    /// Each one's ms, how many have no host pipeline, how many ended their
    /// process.
    state: Mutex<(Vec<f64>, usize, usize)>,
    /// Those a process gave no host pipeline: not written down as made.
    without: Mutex<Vec<usize>>,
}

impl Makers<'_> {
    /// Has `jobs` processes make `list`, `AT_ONCE` pipelines each, and
    /// starts no process, and no pipeline in one, after `until`: the one a
    /// process is making then is the last (a group of 40 already started
    /// went on 27-31 s past the limit, and of heavy ones it would minutes).
    fn make(&self, list: &[usize], jobs: usize, until: Option<Instant>) {
        let began = Instant::now();
        let chunks: Vec<&[usize]> = list.chunks(AT_ONCE).collect();
        let next = AtomicUsize::new(0);
        let count = AtomicUsize::new(0);
        let keys = self.keys;
        let stop_at = until.map(wall_ms);
        std::thread::scope(|s| {
            for _ in 0..jobs.min(chunks.len()) {
                s.spawn(|| {
                    while until.is_none_or(|t| Instant::now() < t)
                        && let Some(&chunk) = chunks.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        let mut rest = chunk;
                        while !rest.is_empty() {
                            let (made, ended) = child(rest, stop_at, |n, ms, there| {
                                self.progress.add(1);
                                if ms >= SLOW_MS {
                                    let _ = writeln!(lock(&self.slow_out), "\n{} {ms:.0}", keys[n]);
                                }
                                let mut state = lock(&self.state);
                                state.0.push(ms);
                                state.1 += usize::from(!there);
                                drop(state);
                                let made = count.fetch_add(1, Ordering::Relaxed) + 1;
                                if made.is_multiple_of(1000) {
                                    println!("{made} of {}, {:.0} s", list.len(), began.elapsed().as_secs_f64());
                                }
                                if there {
                                    let _ = writeln!(lock(&self.done_out), "{} {}", self.fingerprint, keys[n]);
                                } else {
                                    lock(&self.without).push(n);
                                }
                            });
                            rest = &rest[made.min(rest.len())..];
                            match (ended, rest.split_first()) {
                                (Some(why), Some((&n, after))) => {
                                    // The one it was at.
                                    println!("pipeline {n} {}: {why}", keys[n]);
                                    let _ = writeln!(lock(&self.bad_out), "{} {why}", keys[n]);
                                    lock(&self.state).2 += 1;
                                    rest = after;
                                }
                                _ => break,
                            }
                        }
                    }
                });
            }
        });
    }

    /// The summary line of what was made since the state was last taken.
    fn told(&self, what: &str, began: Instant) -> String {
        let (mut times, refused, crashed) = std::mem::take(&mut *lock(&self.state));
        times.sort_by(f64::total_cmp);
        let at = |q: f64| times.get((times.len() as f64 * q) as usize).copied().unwrap_or(0.0);
        format!(
            "{}{what} made in {:.0} s ({refused} have no host pipeline, {crashed} ended their process); ms each: median {:.1}, p90 {:.1}, p99 {:.1}, most {:.0}, sum {:.0} s",
            times.len(),
            began.elapsed().as_secs_f64(),
            at(0.5),
            at(0.9),
            at(0.99),
            times.last().copied().unwrap_or(0.0),
            times.iter().sum::<f64>() / 1e3
        )
    }
}

#[allow(clippy::too_many_arguments)]
pub fn run(
    jobs: Option<usize>,
    limit: Option<usize>,
    again: bool,
    used: bool,
    near_places: usize,
    minutes: Option<f64>,
    progress: bool,
    these: Option<String>,
    stop_at: Option<u64>,
) -> Result<()> {
    let dir = folder()?;
    if let Some(these) = these {
        return make(&dir, &these, stop_at);
    }
    let progress = crate::progress::Progress::new(progress, "pipelines");
    if !dir.is_dir() {
        progress.phase("none", 0);
        println!(
            "no pipelines written down yet: runs with HLE_PIPELINE_BOOK=1 (on in -Tuned) \
             write them down"
        );
        return Ok(());
    }
    let began = Instant::now();
    hle_system::known_pipelines::use_translations(dir.with_file_name("shaders"));
    // (The fingerprint opens the host: see `hle shaders` on the driver's
    // first device.)
    progress.phase("driver", 0);
    let fingerprint = known::fingerprint();
    let done_file = dir.join("warm-done.txt");
    let bad_file = dir.join("warm-bad.txt");
    let keys = known::keys(&dir);
    let listed = std::fs::read_to_string(&done_file).unwrap_or_default();
    let mut done: HashSet<&str> = HashSet::new();
    for line in listed.lines() {
        if let Some((of, key)) = line.split_once(' ')
            && of == fingerprint
        {
            done.insert(key);
        }
    }
    let bad = std::fs::read_to_string(&bad_file).unwrap_or_default();
    let bad: HashSet<&str> = bad.lines().filter_map(|l| l.split(' ').next()).collect();
    let early = std::fs::read_to_string(dir.join("early-pipelines.txt")).unwrap_or_default();
    let early: HashSet<&str> = early.lines().collect();
    let slow = std::fs::read_to_string(dir.join("slow-pipelines.txt")).unwrap_or_default();
    let weights = slow_list(&slow);
    let weight = |n: usize| weights.get(keys[n].as_str()).copied().unwrap_or(0.0);
    // Those earlier runs drew with first, of them those known to take long
    // first, heaviest first (the processes end together, not one alone on
    // the last heavy ones); the others in no order (by key).
    let mut all: Vec<usize> = (0..keys.len())
        .filter(|&n| {
            let key = keys[n].as_str();
            (again || !done.contains(key)) && !bad.contains(key) && (!used || early.contains(key))
        })
        .collect();
    all.sort_by_key(|&n| (!early.contains(keys[n].as_str()), Reverse(weight(n) as u64), &keys[n]));
    all.truncate(limit.unwrap_or(usize::MAX));
    // At most four processes unless asked: on a cold driver cache sixteen
    // (two thirds of 24 logical processors) left 1,912 of 2,432 pipelines
    // without a host pipeline, four made all of them.
    let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
    let jobs = jobs.unwrap_or((cores * 2 / 3).min(4)).max(1);
    println!(
        "{} pipelines known, {} made before ({fingerprint}), {} bad; {} to make, {jobs} processes",
        keys.len(),
        done.len(),
        bad.len(),
        all.len()
    );
    progress.phase(if used { "used" } else { "all" }, all.len() as u64);
    let makers = Makers {
        keys: &keys,
        fingerprint: &fingerprint,
        progress: &progress,
        done_out: Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(&done_file)?),
        // (Read back by the runs: these are made beside the others, not before.)
        slow_out: Mutex::new(
            std::fs::OpenOptions::new().create(true).append(true).open(dir.join("slow-pipelines.txt"))?,
        ),
        bad_out: Mutex::new(std::fs::OpenOptions::new().create(true).append(true).open(&bad_file)?),
        state: Mutex::new((Vec::new(), 0, 0)),
        without: Mutex::new(Vec::new()),
    };
    let (done_out, bad_out) = (&makers.done_out, &makers.bad_out);
    makers.make(&all, jobs, None);
    // Those left without a host pipeline, once more with one process at a
    // time (the driver's compiler beside no other).
    let mut without = std::mem::take(&mut *lock(&makers.without));
    without.sort_unstable();
    let (mut now, mut still) = (0usize, 0usize);
    if !without.is_empty() {
        let n = without.len();
        println!("{n} without a host pipeline: made again, one process at a time");
        progress.phase("again", n as u64);
        for chunk in without.chunks(AT_ONCE) {
            let mut rest = chunk;
            while !rest.is_empty() {
                // Written down either way now: one that has none with one
                // process alone has none with this translator and driver,
                // and is tried again only when one of them changes.
                let (made, ended) = child(rest, None, |n, _, there| {
                    progress.add(1);
                    if there {
                        now += 1;
                    } else {
                        still += 1;
                    }
                    let _ = writeln!(lock(done_out), "{fingerprint} {}", keys[n]);
                });
                rest = &rest[made.min(rest.len())..];
                match (ended, rest.split_first()) {
                    (Some(why), Some((&n, after))) => {
                        println!("pipeline {n} {}: {why}", keys[n]);
                        let _ = writeln!(lock(bad_out), "{} {why}", keys[n]);
                        rest = after;
                    }
                    _ => break,
                }
            }
        }
        println!(
            "of those, {now} made now, {still} still without one (tried again after a change \
             of translator or driver)"
        );
    }
    println!("{}", makers.told("", began));
    if !used {
        return Ok(());
    }
    if minutes.is_some_and(|m| m <= 0.0) {
        println!("--minutes 0: none of the heavy or near ones");
        return Ok(());
    }
    // Then, into the driver's cache only (a run makes them when a draw first
    // asks, then in milliseconds), for at most `--minutes` in all, the next
    // start going on from there; those without a host pipeline here are
    // tried again next time. First those an earlier run or warm took long
    // to make (`heavy`), also when no run drew with them: the stutters
    // they would be. Then those near the ones drawn with (`--near`).
    let open = |n: usize| {
        let key = keys[n].as_str();
        (again || !done.contains(key)) && !bad.contains(key)
    };
    let known_heavy = heavy(&keys, &weights, |n| early.contains(keys[n].as_str()));
    let heavy_ones: Vec<usize> = known_heavy.iter().copied().filter(|&n| open(n)).collect();
    let until = minutes.map(|m| Instant::now() + Duration::from_secs_f64(m.max(0.0) * 60.0));
    let for_most = minutes.map_or(String::new(), |m| format!(", for at most {m} minutes"));
    if !known_heavy.is_empty() {
        println!(
            "{} pipelines took {SLOW_MS:.0} ms or more to make before, none drawn with: {} made before; {} to make, heaviest first{for_most}",
            known_heavy.len(),
            known_heavy.len() - heavy_ones.len(),
            heavy_ones.len()
        );
    }
    if !heavy_ones.is_empty() {
        progress.phase("heavy", heavy_ones.len() as u64);
        let heavy_began = Instant::now();
        makers.make(&heavy_ones, jobs, until);
        let made = lock(&makers.state).0.len();
        println!(
            "{}; {} left for the next start",
            makers.told(" heavy ones", heavy_began),
            heavy_ones.len().saturating_sub(made)
        );
    }
    if near_places > 0 {
        let taken: HashSet<usize> = heavy_ones.iter().copied().collect();
        let drawn: Vec<bool> = keys.iter().map(|k| early.contains(k.as_str())).collect();
        let around = near(&drawn, near_places);
        let to_make: Vec<usize> = around.iter().copied().filter(|&n| open(n) && !taken.contains(&n)).collect();
        let made_before = around.iter().filter(|&&n| !open(n)).count();
        println!(
            "{} pipelines within {near_places} places of those in the book, {made_before} made before, {} among the heavy ones; {} to make{for_most}",
            around.len(),
            around.len() - made_before - to_make.len(),
            to_make.len()
        );
        progress.phase("near", to_make.len() as u64);
        let near_began = Instant::now();
        makers.make(&to_make, jobs, until);
        let made = lock(&makers.state).0.len();
        println!(
            "{}; {} left for the next start",
            makers.told(" near ones", near_began),
            to_make.len().saturating_sub(made)
        );
    }
    Ok(())
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Has a process make `these`, starting none after `stop_at` (ms since 1970);
/// how many it made, and how it ended if not well.
fn child(these: &[usize], stop_at: Option<u64>, mut each: impl FnMut(usize, f64, bool)) -> (usize, Option<String>) {
    let list: Vec<String> = these.iter().map(usize::to_string).collect();
    let mut args = vec!["warm".to_owned(), "--these".to_owned(), list.join(",")];
    if let Some(at) = stop_at {
        args.extend(["--stop-at".to_owned(), at.to_string()]);
    }
    let spawned = std::env::current_exe().and_then(|exe| {
        use std::os::windows::process::CommandExt;
        const IDLE_PRIORITY_CLASS: u32 = 0x40;
        Command::new(exe)
            .args(&args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .creation_flags(IDLE_PRIORITY_CLASS)
            .spawn()
    });
    let Ok(mut process) = spawned else { return (these.len(), None) };
    let Some(out) = process.stdout.take() else { return (these.len(), None) };
    let process = Mutex::new(process);
    let (heard, over) = (Mutex::new(Instant::now()), AtomicBool::new(false));
    let hung = AtomicBool::new(false);
    let mut made = 0;
    let mut stopped = false;
    std::thread::scope(|s| {
        s.spawn(|| {
            while !over.load(Ordering::Relaxed) {
                std::thread::sleep(Duration::from_millis(500));
                if lock(&heard).elapsed() > LONGEST {
                    hung.store(true, Ordering::Relaxed);
                    let _ = lock(&process).kill();
                    return;
                }
            }
        });
        for line in BufReader::new(out).lines().map_while(Result::ok) {
            *lock(&heard) = Instant::now();
            let mut words = line.split(' ');
            match words.next() {
                Some("made") => {
                    if let (Some(n), Some(ms), Some(there)) = (words.next(), words.next(), words.next())
                        && let (Ok(n), Ok(ms)) = (n.parse(), ms.parse())
                    {
                        made += 1;
                        each(n, ms, there == "1");
                    }
                }
                Some("stopped") => stopped = true,
                _ => {}
            }
        }
        over.store(true, Ordering::Relaxed);
    });
    let status = lock(&process).wait();
    let well = status.as_ref().is_ok_and(|s| s.success());
    if well {
        // Stopped at the limit: the rest were not made (the next start
        // goes on with them).
        return (if stopped { made } else { these.len() }, None);
    }
    let why = if hung.load(Ordering::Relaxed) {
        format!("hung for {} s", LONGEST.as_secs())
    } else {
        status.map_or_else(|e| e.to_string(), |s| format!("{s}"))
    };
    (made, Some(why))
}

/// What such a process does: starts none after `stop_at` (ms since 1970).
fn make(dir: &Path, these: &str, stop_at: Option<u64>) -> Result<()> {
    let these: Vec<usize> = these.split(',').map(|n| n.parse().context("--these")).collect::<Result<_>>()?;
    let cfg = hle_core::Config::load()?;
    hle_system::known_pipelines::use_translations(cfg.cache_subdir("shaders")?);
    let mut out = std::io::stdout();
    known::make(dir, &these, |n, came| {
        if came.is_none() && stop_at.is_some_and(|at| wall_ms(Instant::now()) >= at) {
            // The limit: this one and the rest are left for the next start.
            let _ = writeln!(out, "stopped").and_then(|()| out.flush());
            std::process::exit(0);
        }
        let told = match came {
            None => writeln!(out, "at {n}"),
            Some((ms, there)) => writeln!(out, "made {n} {ms:.2} {}", u8::from(there)),
        };
        if told.and_then(|()| out.flush()).is_err() {
            // Whoever asked is gone.
            std::process::exit(1);
        }
    });
    // Without what a run's end does (nothing to save, the host's threads).
    let _ = out.flush();
    std::process::exit(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_nearest_come_first_and_none_drawn_with() {
        let drawn = [false, true, false, false, false, true, false, false, false, false];
        assert_eq!(super::near(&drawn, 1), [0, 2, 4, 6]);
        assert_eq!(super::near(&drawn, 2), [0, 2, 4, 6, 3, 7]);
        assert_eq!(super::near(&drawn, 4), [0, 2, 4, 6, 3, 7, 8, 9]);
        assert!(super::near(&[false; 4], 10).is_empty(), "nothing drawn with, nothing near");
        assert!(super::near(&drawn, 0).is_empty());
    }

    #[test]
    fn the_heaviest_come_first_and_the_light_not_at_all() {
        // As the runs write the file (key ms) and warm appends to it (a blank
        // line, then key ms): the largest time of a key counts, not its first
        // or its last.
        let text = "aa 1500\nbb 300\n\ncc 4000\naa 2000\n\ndd 2500\nee x\naa 900\n";
        let weights = super::slow_list(text);
        assert_eq!(weights["aa"], 2000.0);
        assert_eq!(weights["bb"], 300.0);
        assert!(!weights.contains_key("ee"), "a time that is no number is left out");
        let keys: Vec<String> = ["bb", "aa", "zz", "cc", "dd"].iter().map(|k| (*k).to_owned()).collect();
        assert_eq!(super::heavy(&keys, &weights, |_| false), [3, 4, 1], "cc 4 s, dd 2.5 s, aa 2 s; bb under 1 s");
        assert_eq!(super::heavy(&keys, &weights, |n| n == 4), [3, 1], "one drawn with is left out");
        assert!(super::heavy(&keys, &super::slow_list(""), |_| false).is_empty());
    }
}