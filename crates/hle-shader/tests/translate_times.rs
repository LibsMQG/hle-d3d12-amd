//! Our translator's time on the containers a run listed (`created-shaders.bin` in the
//! pipeline cache), and whether a translator switch leaves every translation the same:
//! each container translated with the switch off and on, on every processor, the DXIL
//! compared byte for byte.
//!
//! ```text
//! set HLE_SHADERS_FILE=<cache>\pipelines\created-shaders.bin
//! cargo test --release -p hle-shader --test translate_times -- --ignored --nocapture
//! ```
//!
//! `HLE_COMPARE_SWITCH` (default `HLE_LOWER_BATCH`): the switch, `0` for off and unset
//! for on. `HLE_TRANSLATE_FROM_BYTES=<n>`: only containers of at least n bytes.
//! `HLE_TRANSLATE_LIMIT=<n>`: the first n of those. Here, not in `src/`: a file in `src/`
//! is part of the translator's key.

use std::io::Read as _;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

fn containers() -> Option<Vec<Vec<u8>>> {
    let path = std::env::var_os("HLE_SHADERS_FILE")?;
    let from: usize = std::env::var("HLE_TRANSLATE_FROM_BYTES").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let limit: usize = std::env::var("HLE_TRANSLATE_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    let mut bytes = Vec::new();
    std::fs::File::open(&path).unwrap().read_to_end(&mut bytes).unwrap();
    assert_eq!(&bytes[..8], b"VICPSHD1");
    let (mut at, mut out) = (8, Vec::new());
    while at + 4 <= bytes.len() && out.len() < limit {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        at += 4;
        if at + len > bytes.len() {
            break;
        }
        if len >= from {
            out.push(bytes[at..at + len].to_vec());
        }
        at += len;
    }
    Some(out)
}

/// Each container's translation (its DXIL, or the error) and time, on every processor.
fn translate_all(all: &[Vec<u8>]) -> (Vec<(Result<Vec<u8>, String>, f64)>, f64) {
    let next = AtomicUsize::new(0);
    let out = Mutex::new(vec![(Err(String::new()), 0.0); all.len()]);
    let began = Instant::now();
    let threads = std::thread::available_parallelism().map_or(8, |n| n.get());
    std::thread::scope(|s| {
        for _ in 0..threads {
            s.spawn(|| {
                loop {
                    let i = next.fetch_add(1, Ordering::Relaxed);
                    if i >= all.len() {
                        break;
                    }
                    let t = Instant::now();
                    let r = hle_shader::emit::translate(&all[i]).map(|s| s.dxil).map_err(|e| e.to_string());
                    let ms = t.elapsed().as_secs_f64() * 1e3;
                    out.lock().unwrap()[i] = (r, ms);
                    if i > 0 && i.is_multiple_of(2000) {
                        println!("  {i} of {}", all.len());
                    }
                }
            });
        }
    });
    (out.into_inner().unwrap(), began.elapsed().as_secs_f64())
}

#[test]
#[ignore = "needs HLE_SHADERS_FILE"]
fn translate_times() {
    let Some(all) = containers() else {
        eprintln!("HLE_SHADERS_FILE unset");
        return;
    };
    let switch = std::env::var("HLE_COMPARE_SWITCH").unwrap_or_else(|_| "HLE_LOWER_BATCH".to_owned());
    println!("{} containers; {switch} off, then on", all.len());
    // SAFETY: set before the translating threads start, and only here.
    unsafe { std::env::set_var(&switch, "0") };
    let (off, off_s) = translate_all(&all);
    println!("off: {off_s:.1} s wall, {:.1} s of translation", off.iter().map(|r| r.1).sum::<f64>() / 1e3);
    // SAFETY: as above.
    unsafe { std::env::remove_var(&switch) };
    let (on, on_s) = translate_all(&all);
    println!("on: {on_s:.1} s wall, {:.1} s of translation", on.iter().map(|r| r.1).sum::<f64>() / 1e3);

    let mut differ = 0;
    for (i, (a, b)) in off.iter().zip(&on).enumerate() {
        if a.0 != b.0 {
            differ += 1;
            if differ <= 20 {
                let what = |r: &Result<Vec<u8>, String>| match r {
                    Ok(d) => format!("{} bytes of DXIL", d.len()),
                    Err(e) => format!("refused: {e}"),
                };
                println!("DIFFERS #{i} ({} bytes): off {}; on {}", all[i].len(), what(&a.0), what(&b.0));
            }
        }
    }
    let mut slow: Vec<(f64, f64, usize)> = off.iter().zip(&on).enumerate().map(|(i, (a, b))| (a.1, b.1, i)).collect();
    slow.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("slowest off -> on (ms):");
    for (a, b, i) in slow.iter().take(15) {
        println!("  #{i} {} bytes: {a:.0} -> {b:.0}", all[*i].len());
    }
    let refused = |v: &[(Result<Vec<u8>, String>, f64)]| v.iter().filter(|r| r.0.is_err()).count();
    println!(
        "SAME {} of {}, DIFFER {differ}; refused off {} on {}",
        all.len() - differ,
        all.len(),
        refused(&off),
        refused(&on)
    );
    assert_eq!(differ, 0, "{switch} changes {differ} translations");
}

/// One container after another on this thread, each timed.
#[test]
#[ignore = "needs HLE_SHADERS_FILE"]
fn translate_one_by_one() {
    let Some(all) = containers() else { return };
    let mut total = 0.0;
    for (i, c) in all.iter().enumerate() {
        let t = Instant::now();
        let r = hle_shader::emit::translate(c);
        let ms = t.elapsed().as_secs_f64() * 1e3;
        total += ms;
        eprintln!("BIG\t#{i}\t{ms:.1}\t{}\t{}", c.len(), r.map(|s| s.dxil.len().to_string()).unwrap_or_else(|e| e.to_string()));
    }
    eprintln!("TOTAL {} in {:.1} s", all.len(), total / 1e3);
}

/// Where our translator's time goes, by function: this thread translates the containers
/// (`HLE_PROFILE_ROUNDS` times, default 1) while another stops it every millisecond and
/// notes the instruction it was at, then names those by the debug symbols: the functions
/// the most samples landed in (their own time), with the share of each.
#[test]
#[ignore = "needs HLE_SHADERS_FILE"]
fn translate_profile() {
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Diagnostics::Debug::{
        CONTEXT, CONTEXT_CONTROL_AMD64, GetThreadContext, SYMBOL_INFO, SymFromAddr, SymInitialize,
    };
    use windows::Win32::System::Threading::{
        GetCurrentProcess, GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread, THREAD_ALL_ACCESS,
    };
    use std::collections::HashMap;
    use std::sync::atomic::AtomicBool;

    let Some(all) = containers() else { return };
    let rounds: usize = std::env::var("HLE_PROFILE_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1);
    // SAFETY: plain calls; the handle is closed below.
    let me: HANDLE = unsafe { OpenThread(THREAD_ALL_ACCESS, false, GetCurrentThreadId()) }.unwrap();
    let me_raw = me.0 as usize;
    let done = AtomicBool::new(false);
    let samples = std::thread::scope(|s| {
        let sampler = s.spawn(|| {
            let thread = HANDLE(me_raw as *mut _);
            let mut rips: Vec<u64> = Vec::with_capacity(1 << 20);
            while !done.load(Ordering::Relaxed) {
                std::thread::sleep(std::time::Duration::from_millis(1));
                let mut ctx = CONTEXT { ContextFlags: CONTEXT_CONTROL_AMD64, ..Default::default() };
                // SAFETY: the thread is stopped while its registers are read; nothing here
                // allocates while it is stopped (the vector has room).
                unsafe {
                    if SuspendThread(thread) == u32::MAX {
                        continue;
                    }
                    let ok = GetThreadContext(thread, &mut ctx).is_ok();
                    ResumeThread(thread);
                    if ok && rips.len() < rips.capacity() {
                        rips.push(ctx.Rip);
                    }
                }
            }
            rips
        });
        let t = Instant::now();
        for _ in 0..rounds {
            for c in &all {
                let _ = hle_shader::emit::translate(c);
            }
        }
        eprintln!("translated {} x{rounds} in {:.1} s", all.len(), t.elapsed().as_secs_f64());
        done.store(true, Ordering::Relaxed);
        sampler.join().unwrap()
    });
    // SAFETY: closing the handle opened above.
    unsafe {
        let _ = CloseHandle(me);
    }
    // SAFETY: dbghelp on this process, after the sampling, from this one thread.
    let process = unsafe { GetCurrentProcess() };
    let exe = std::env::current_exe().unwrap();
    let dir = std::ffi::CString::new(exe.parent().unwrap().to_string_lossy().as_bytes()).unwrap();
    // SAFETY: as above; the path outlives the call.
    unsafe { SymInitialize(process, windows::core::PCSTR(dir.as_ptr().cast()), true) }.unwrap();
    let mut by_fn: HashMap<String, usize> = HashMap::new();
    let mut names: HashMap<u64, String> = HashMap::new();
    for &rip in &samples {
        let name = names.entry(rip).or_insert_with(|| {
            #[repr(C)]
            struct Buf {
                info: SYMBOL_INFO,
                name: [u8; 1024],
            }
            let mut buf = Buf { info: SYMBOL_INFO::default(), name: [0; 1024] };
            buf.info.SizeOfStruct = size_of::<SYMBOL_INFO>() as u32;
            buf.info.MaxNameLen = 1024;
            let mut disp = 0u64;
            // SAFETY: the buffer holds MaxNameLen bytes past the struct.
            if unsafe { SymFromAddr(process, rip, Some(&mut disp), &mut buf.info) }.is_ok() {
                let len = buf.info.NameLen as usize;
                // SAFETY: NameLen bytes were written from Name on.
                let bytes = unsafe { std::slice::from_raw_parts(buf.info.Name.as_ptr().cast::<u8>(), len) };
                String::from_utf8_lossy(bytes).into_owned()
            } else {
                format!("?{rip:#x}")
            }
        });
        *by_fn.entry(name.clone()).or_default() += 1;
    }
    let total = samples.len().max(1);
    let mut v: Vec<_> = by_fn.into_iter().collect();
    v.sort_by_key(|a| std::cmp::Reverse(a.1));
    eprintln!("PROFILE {} samples", samples.len());
    for (name, n) in v.iter().take(45) {
        eprintln!("PROFILE {:5.1}% {n:6} {name}", 100.0 * *n as f64 / total as f64);
    }
}
