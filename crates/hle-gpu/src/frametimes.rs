//! Every time between presents, for benchmarks:
//! `HLE_FRAMETIMES=<file>` appends one line per present, the microseconds
//! since the one before, flushed every second, so a run that is killed
//! loses at most its last second. Unset, one load a present.

use std::io::Write;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering::Relaxed};
use std::time::Instant;

/// 0 not read yet, 1 off, 2 on.
static STATE: AtomicU8 = AtomicU8::new(0);
static OUT: Mutex<Option<(std::io::BufWriter<std::fs::File>, Instant)>> = Mutex::new(None);

/// Rows in the file now.
static ROWS: AtomicU64 = AtomicU64::new(0);

/// The rows of the file so far (the next one's index, from 0); `None` while
/// nothing is written.
pub(crate) fn rows() -> Option<u64> {
    (STATE.load(Relaxed) == 2).then(|| ROWS.load(Relaxed))
}

/// Notes one time between presents, in microseconds.
pub(crate) fn note(us: u64) {
    let state = match STATE.load(Relaxed) {
        0 => {
            let file = std::env::var_os("HLE_FRAMETIMES")
                .filter(|v| !v.is_empty())
                .and_then(|path| {
                    // (Appended to: rows already there count.)
                    let there = std::fs::read(&path).map_or(0, |b| b.iter().filter(|&&c| c == b'\n').count() as u64);
                    ROWS.store(there, Relaxed);
                    std::fs::OpenOptions::new().create(true).append(true).open(path).ok()
                });
            let on = file.is_some();
            if let Some(file) = file {
                *OUT.lock().unwrap_or_else(|e| e.into_inner()) = Some((std::io::BufWriter::new(file), Instant::now()));
            }
            STATE.store(if on { 2 } else { 1 }, Relaxed);
            if on { 2 } else { 1 }
        }
        s => s,
    };
    if state != 2 {
        return;
    }
    let mut out = OUT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((w, flushed)) = out.as_mut() {
        if writeln!(w, "{us}").is_ok() {
            ROWS.fetch_add(1, Relaxed);
        }
        if flushed.elapsed().as_secs() >= 1 {
            let _ = w.flush();
            *flushed = Instant::now();
        }
    }
}
