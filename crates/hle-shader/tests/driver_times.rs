//! What the graphics card's driver takes to make a compute pipeline of each translated
//! program: the containers of `HLE_SHADERS_FILE` (as in `translate_times`, `HLE_TRANSLATE_LIMIT`
//! and `HLE_TRANSLATE_FROM_BYTES` too) translated, then each made into a pipeline on the
//! default adapter, timed. `HLE_DRIVER_THREADS` (default 1): pipelines made at once.
//! `HLE_DRIVER_CACHE=off`: asks the device to turn its driver's own shader cache off
//! (`ShaderCacheControl`, which only a machine in developer mode grants); otherwise each
//! program is made twice and both times are shown (the second from the driver's cache).
//! `HLE_DRIVER_ORDER=bytes`: made largest container first. A `DRIVER` line: round, program,
//! milliseconds, bytes of DXIL, bytes of the container.
//! `HLE_DRIVER_FRESH=<n>`: each program carries a private part (`PRIV`, which the runtime
//! leaves alone) holding `n`, so a new `n` is a program the driver has not made before.
//! Local measuring tool, ignored by default:
//! `cargo test --release -p hle-shader --test driver_times -- --ignored --nocapture`.

#![cfg(all(windows, feature = "host"))]

use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use hle_shader::emit::host::Host;
use windows::Win32::Graphics::Direct3D12::{
    D3D12_SHADER_CACHE_CONTROL_FLAG_DISABLE, D3D12_SHADER_CACHE_KIND_FLAG_IMPLICIT_DRIVER_MANAGED,
    ID3D12Device9,
};
use windows::core::Interface;

fn containers() -> Option<Vec<Vec<u8>>> {
    let path = std::env::var_os("HLE_SHADERS_FILE")?;
    let bytes = std::fs::read(path).ok()?;
    assert_eq!(&bytes[..8], b"VICPSHD1");
    let min: usize = std::env::var("HLE_TRANSLATE_FROM_BYTES").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let limit: usize = std::env::var("HLE_TRANSLATE_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    let mut at = 8;
    let mut out = Vec::new();
    while at + 4 <= bytes.len() && out.len() < limit {
        let n = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        at += 4;
        if n >= min {
            out.push(bytes[at..at + n].to_vec());
        }
        at += n;
    }
    Some(out)
}

thread_local! {
    static BASES: std::cell::RefCell<std::collections::HashMap<u64, u64>> = std::cell::RefCell::new(std::collections::HashMap::new());
}

/// Where the samples landed: by module, and by module and symbol.
fn report(rips: &[u64]) {
    use std::collections::HashMap;
    use windows::Win32::Foundation::HMODULE;
    use windows::Win32::System::Diagnostics::Debug::{SYMBOL_INFO, SymFromAddr, SymInitialize};
    use windows::Win32::System::LibraryLoader::{
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT, GetModuleFileNameW, GetModuleHandleExW,
    };
    use windows::Win32::System::Threading::GetCurrentProcess;
    // SAFETY: dbghelp on this process from one thread.
    let process = unsafe { GetCurrentProcess() };
    let _ = unsafe { SymInitialize(process, None, true) };
    let mut by_mod: HashMap<String, usize> = HashMap::new();
    let mut by_sym: HashMap<String, usize> = HashMap::new();
    let mut names: HashMap<u64, (String, String)> = HashMap::new();
    let mut by_rva: HashMap<(String, u64), usize> = HashMap::new();
    for &rip in rips {
        let (m, f) = names.entry(rip).or_insert_with(|| {
            let mut module = HMODULE::default();
            let mut path = [0u16; 260];
            // SAFETY: valid out pointers; the address is looked up, not read.
            let m = unsafe {
                if GetModuleHandleExW(
                    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                    windows::core::PCWSTR(rip as *const u16),
                    &mut module,
                )
                .is_ok()
                {
                    let n = GetModuleFileNameW(Some(module), &mut path) as usize;
                    BASES.with(|b| b.borrow_mut().insert(rip, module.0 as u64));
                    String::from_utf16_lossy(&path[..n]).rsplit(['\\', '/']).next().unwrap_or("").to_owned()
                } else {
                    "?".to_owned()
                }
            };
            #[repr(C)]
            struct Buf {
                info: SYMBOL_INFO,
                name: [u8; 512],
            }
            let mut buf = Buf { info: SYMBOL_INFO::default(), name: [0; 512] };
            buf.info.SizeOfStruct = size_of::<SYMBOL_INFO>() as u32;
            buf.info.MaxNameLen = 512;
            let mut disp = 0u64;
            // SAFETY: the buffer holds MaxNameLen bytes past the struct.
            let f = if unsafe { SymFromAddr(process, rip, Some(&mut disp), &mut buf.info) }.is_ok() {
                // SAFETY: NameLen bytes were written from Name on.
                let b = unsafe { std::slice::from_raw_parts(buf.info.Name.as_ptr().cast::<u8>(), buf.info.NameLen as usize) };
                String::from_utf8_lossy(b).into_owned()
            } else {
                String::new()
            };
            (m, f)
        });
        *by_mod.entry(m.clone()).or_default() += 1;
        let base = BASES.with(|b| b.borrow().get(&rip).copied()).unwrap_or(0);
        *by_rva.entry((m.clone(), (rip - base) & !0xff)).or_default() += 1;
        *by_sym.entry(format!("{m}!{f}")).or_default() += 1;
    }
    let n = rips.len().max(1) as f64;
    let mut v: Vec<_> = by_mod.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    eprintln!("SAMPLES {}", rips.len());
    for (k, c) in v.iter().take(12) {
        eprintln!("MODULE {:5.1}% {k}", 100.0 * *c as f64 / n);
    }
    let mut r: Vec<_> = by_rva.into_iter().collect();
    r.sort_by_key(|x| std::cmp::Reverse(x.1));
    for ((m, rva), c) in r.iter().take(25) {
        eprintln!("RVA {:5.1}% {m}+{rva:#x}", 100.0 * *c as f64 / n);
    }
    let mut v: Vec<_> = by_sym.into_iter().collect();
    v.sort_by_key(|x| std::cmp::Reverse(x.1));
    for (k, c) in v.iter().take(30) {
        eprintln!("SYMBOL {:5.1}% {}", 100.0 * *c as f64 / n, k.chars().take(110).collect::<String>());
    }
}

/// This process's processor time so far (user and kernel), in seconds.
fn cpu_seconds() -> f64 {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let (mut a, mut b, mut k, mut u) = (FILETIME::default(), FILETIME::default(), FILETIME::default(), FILETIME::default());
    // SAFETY: valid out pointers.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) }.unwrap();
    let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32 | u64::from(f.dwLowDateTime)) as f64 / 1e7;
    t(k) + t(u)
}

/// `dxil` with a `PRIV` part holding `nonce` after its parts, hashed again.
fn fresh(dxil: &[u8], nonce: u64) -> Vec<u8> {
    let count = u32::from_le_bytes(dxil[28..32].try_into().unwrap()) as usize;
    let mut parts: Vec<([u8; 4], Vec<u8>)> = (0..count)
        .map(|k| {
            let at = u32::from_le_bytes(dxil[32 + 4 * k..36 + 4 * k].try_into().unwrap()) as usize;
            let len = u32::from_le_bytes(dxil[at + 4..at + 8].try_into().unwrap()) as usize;
            (dxil[at..at + 4].try_into().unwrap(), dxil[at + 8..at + 8 + len].to_vec())
        })
        .collect();
    parts.push((*b"PRIV", nonce.to_le_bytes().to_vec()));
    let table = 0x20 + 4 * parts.len();
    let total = table + parts.iter().map(|(_, d)| 8 + d.len()).sum::<usize>();
    let mut out = Vec::with_capacity(total);
    out.extend(b"DXBC");
    out.extend([0; 16]);
    out.extend(&dxil[20..24]);
    out.extend((total as u32).to_le_bytes());
    out.extend((parts.len() as u32).to_le_bytes());
    let mut offset = table;
    for (_, d) in &parts {
        out.extend((offset as u32).to_le_bytes());
        offset += 8 + d.len();
    }
    for (fourcc, d) in &parts {
        out.extend(*fourcc);
        out.extend((d.len() as u32).to_le_bytes());
        out.extend(d);
    }
    let digest = hash(&out[20..]);
    out[4..20].copy_from_slice(&digest);
    out
}

/// Standard RFC 1321 MD5 sine constants: `floor(|sin(i + 1)| * 2^32)`.
const MD5_K: [u32; 64] = [
    0xd76a_a478, 0xe8c7_b756, 0x2420_70db, 0xc1bd_ceee,
    0xf57c_0faf, 0x4787_c62a, 0xa830_4613, 0xfd46_9501,
    0x6980_98d8, 0x8b44_f7af, 0xffff_5bb1, 0x895c_d7be,
    0x6b90_1122, 0xfd98_7193, 0xa679_438e, 0x49b4_0821,
    0xf61e_2562, 0xc040_b340, 0x265e_5a51, 0xe9b6_c7aa,
    0xd62f_105d, 0x0244_1453, 0xd8a1_e681, 0xe7d3_fbc8,
    0x21e1_cde6, 0xc337_07d6, 0xf4d5_0d87, 0x455a_14ed,
    0xa9e3_e905, 0xfcef_a3f8, 0x676f_02d9, 0x8d2a_4c8a,
    0xfffa_3942, 0x8771_f681, 0x6d9d_6122, 0xfde5_380c,
    0xa4be_ea44, 0x4bde_cfa9, 0xf6bb_4b60, 0xbebf_bc70,
    0x289b_7ec6, 0xeaa1_27fa, 0xd4ef_3085, 0x0488_1d05,
    0xd9d4_d039, 0xe6db_99e5, 0x1fa2_7cf8, 0xc4ac_5665,
    0xf429_2244, 0x432a_ff97, 0xab94_23a7, 0xfc93_a039,
    0x655b_59c3, 0x8f0c_cc92, 0xffef_f47d, 0x8584_5dd1,
    0x6fa8_7e4f, 0xfe2c_e6e0, 0xa301_4314, 0x4e08_11a1,
    0xf753_7e82, 0xbd3a_f235, 0x2ad7_d2bb, 0xeb86_d391,
];

/// The container hash D3D12 checks: MD5 whose last block carries the bit
/// count first and `2 × bytes + 1` last instead of standard padding.
fn hash(data: &[u8]) -> [u8; 16] {
    let len = data.len();
    let left = len % 64;
    let mut tail = [0u8; 128];
    let tail_len = if left < 56 {
        tail[..4].copy_from_slice(&((len as u32) << 3).to_le_bytes());
        tail[4..4 + left].copy_from_slice(&data[len - left..]);
        tail[4 + left] = 0x80;
        tail[60..64].copy_from_slice(&(((len as u32) << 1) | 1).to_le_bytes());
        64
    } else {
        tail[..left].copy_from_slice(&data[len - left..]);
        tail[left] = 0x80;
        tail[64..68].copy_from_slice(&((len as u32) << 3).to_le_bytes());
        tail[124..128].copy_from_slice(&(((len as u32) << 1) | 1).to_le_bytes());
        128
    };
    let mut state = [0x6745_2301u32, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in data[..len - left]
        .as_chunks::<64>()
        .0
        .iter()
        .chain(tail[..tail_len].as_chunks::<64>().0)
    {
        md5_block(&mut state, block);
    }
    let mut out = [0; 16];
    for (o, s) in out.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        o.copy_from_slice(&s.to_le_bytes());
    }
    out
}

#[inline]
fn md5_block(state: &mut [u32; 4], block: &[u8; 64]) {
    const S0: [u32; 4] = [7, 12, 17, 22];
    const S1: [u32; 4] = [5, 9, 14, 20];
    const S2: [u32; 4] = [4, 11, 16, 23];
    const S3: [u32; 4] = [6, 10, 15, 21];

    let mut x = [0u32; 16];
    for (dst, chunk) in x.iter_mut().zip(block.as_chunks::<4>().0) {
        *dst = u32::from_le_bytes(*chunk);
    }
    let [mut a, mut b, mut c, mut d] = *state;

    for i in 0..16 {
        let f = (b & c) | (!b & d);
        let r = a
            .wrapping_add(f)
            .wrapping_add(MD5_K[i])
            .wrapping_add(x[i])
            .rotate_left(S0[i & 3]);
        (a, b, c, d) = (d, b.wrapping_add(r), b, c);
    }
    for i in 16..32 {
        let f = (d & b) | (!d & c);
        let g = (5 * i + 1) & 15;
        let r = a
            .wrapping_add(f)
            .wrapping_add(MD5_K[i])
            .wrapping_add(x[g])
            .rotate_left(S1[i & 3]);
        (a, b, c, d) = (d, b.wrapping_add(r), b, c);
    }
    for i in 32..48 {
        let f = b ^ c ^ d;
        let g = (3 * i + 5) & 15;
        let r = a
            .wrapping_add(f)
            .wrapping_add(MD5_K[i])
            .wrapping_add(x[g])
            .rotate_left(S2[i & 3]);
        (a, b, c, d) = (d, b.wrapping_add(r), b, c);
    }
    for i in 48..64 {
        let f = c ^ (b | !d);
        let g = (7 * i) & 15;
        let r = a
            .wrapping_add(f)
            .wrapping_add(MD5_K[i])
            .wrapping_add(x[g])
            .rotate_left(S3[i & 3]);
        (a, b, c, d) = (d, b.wrapping_add(r), b, c);
    }

    state[0] = state[0].wrapping_add(a);
    state[1] = state[1].wrapping_add(b);
    state[2] = state[2].wrapping_add(c);
    state[3] = state[3].wrapping_add(d);
}


#[test]
#[ignore = "needs HLE_SHADERS_FILE and a graphics card"]
fn driver_times() {
    let Some(all) = containers() else { return };
    let threads: usize = std::env::var("HLE_DRIVER_THREADS").ok().and_then(|v| v.parse().ok()).unwrap_or(1).max(1);
    // `HLE_DRIVER_AS_GAME=1`: translated as the game translates on an AMD card of 64 lanes a
    // wave with the portable view heap (1,000,000 views: null slot 999,999, the title's slots
    // end at 606,782), the settings `hle-gpu` gives the translator at its device's start.
    // Without them the translation is another one, with its own driver time.
    if std::env::var("HLE_DRIVER_AS_GAME").is_ok_and(|v| v == "1") {
        hle_shader::emit::set_host_amd(true);
        hle_shader::emit::set_host_max_wave(64);
        hle_shader::emit::set_view_heap_limit(999_999);
        hle_shader::emit::set_view_title_limit(606_782);
        eprintln!("translated as the game: AMD, 64 lanes, portable view heap");
    }
    // Translated on every processor first.
    let next = AtomicUsize::new(0);
    let shaders: Mutex<Vec<Option<hle_shader::emit::HostShader>>> = Mutex::new(vec![None; all.len()]);
    let t = Instant::now();
    std::thread::scope(|s| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            s.spawn(|| loop {
                let i = next.fetch_add(1, Ordering::Relaxed);
                let Some(c) = all.get(i) else { break };
                // Only compute programs are made into compute pipelines.
                let r = hle_shader::emit::translate(c).ok().filter(|s| matches!(s.stage, hle_shader::native::HwStage::Cs));
                shaders.lock().unwrap()[i] = r;
            });
        }
    });
    let shaders = shaders.into_inner().unwrap();
    eprintln!("translated {} in {:.1} s", all.len(), t.elapsed().as_secs_f64());
    let host = Host::new().expect("a device");
    let cache_off = std::env::var("HLE_DRIVER_CACHE").is_ok_and(|v| v == "off");
    if cache_off {
        let d9: ID3D12Device9 = host.device.cast().expect("ID3D12Device9");
        // SAFETY: a plain call on a live device.
        let r = unsafe {
            d9.ShaderCacheControl(D3D12_SHADER_CACHE_KIND_FLAG_IMPLICIT_DRIVER_MANAGED, D3D12_SHADER_CACHE_CONTROL_FLAG_DISABLE)
        };
        eprintln!("driver cache off: {r:?}");
    }
    let nonce: Option<u64> = std::env::var("HLE_DRIVER_FRESH").ok().and_then(|v| v.parse().ok());
    let shaders: Vec<Option<hle_shader::emit::HostShader>> = shaders
        .into_iter()
        .map(|s| {
            s.map(|mut s| {
                if let Some(n) = nonce {
                    s.dxil = fresh(&s.dxil, n);
                }
                s
            })
        })
        .collect();
    if let Some(dir) = std::env::var_os("HLE_DRIVER_DUMP") {
        for (i, s) in shaders.iter().enumerate() {
            if let Some(s) = s {
                std::fs::write(std::path::Path::new(&dir).join(format!("g{i:02}.dxil")), &s.dxil).unwrap();
            }
        }
        if std::env::var_os("HLE_DRIVER_DUMP_ONLY").is_some() {
            return;
        }
    }
    // `HLE_DRIVER_ORDER=bytes`: the programs made largest container first (as the menu's
    // compute lane with `HLE_SLOWEST_FIRST`), those of one size in file order; otherwise in
    // file order.
    let mut order: Vec<usize> = (0..shaders.len()).collect();
    if std::env::var("HLE_DRIVER_ORDER").is_ok_and(|v| v == "bytes") {
        order.sort_by_key(|&i| std::cmp::Reverse(all[i].len()));
        eprintln!("order: largest container first");
    }
    let rounds = if cache_off { 1 } else { 2 };
    for round in 0..rounds {
        let next = AtomicUsize::new(0);
        let times: Mutex<Vec<(usize, f64, usize)>> = Mutex::new(Vec::new());
        let cpu0 = cpu_seconds();
        let t = Instant::now();
        let profile = round == 0 && std::env::var_os("HLE_DRIVER_PROFILE").is_some();
        let handles: Mutex<Vec<usize>> = Mutex::new(Vec::new());
        let running = AtomicUsize::new(threads);
        let mut rips: Vec<u64> = Vec::new();
        std::thread::scope(|s| {
            let sampler = profile.then(|| {
                s.spawn(|| {
                    use windows::Win32::Foundation::HANDLE;
                    use windows::Win32::System::Diagnostics::Debug::{CONTEXT, CONTEXT_CONTROL_AMD64, GetThreadContext};
                    use windows::Win32::System::Threading::{ResumeThread, SuspendThread};
                    let mut rips: Vec<u64> = Vec::with_capacity(1 << 22);
                    while running.load(Ordering::Relaxed) > 0 {
                        std::thread::sleep(std::time::Duration::from_millis(1));
                        let hs = handles.lock().unwrap().clone();
                        for h in hs {
                            let h = HANDLE(h as *mut _);
                            let mut ctx = CONTEXT { ContextFlags: CONTEXT_CONTROL_AMD64, ..Default::default() };
                            // SAFETY: the thread is stopped while its registers are read.
                            unsafe {
                                if SuspendThread(h) == u32::MAX {
                                    continue;
                                }
                                let ok = GetThreadContext(h, &mut ctx).is_ok();
                                ResumeThread(h);
                                if ok && rips.len() < rips.capacity() {
                                    rips.push(ctx.Rip);
                                }
                            }
                        }
                    }
                    rips
                })
            });
            for _ in 0..threads {
                s.spawn(|| {
                if profile {
                    use windows::Win32::System::Threading::{GetCurrentThreadId, OpenThread, THREAD_ALL_ACCESS};
                    // SAFETY: a handle to this thread, left open for the test's life.
                    let h = unsafe { OpenThread(THREAD_ALL_ACCESS, false, GetCurrentThreadId()) }.unwrap();
                    handles.lock().unwrap().push(h.0 as usize);
                }
                loop {
                    let k = next.fetch_add(1, Ordering::Relaxed);
                    let Some(&i) = order.get(k) else { break };
                    let Some(cs) = &shaders[i] else { continue };
                    let root = host.root_signature_for(&[(cs, windows::Win32::Graphics::Direct3D12::D3D12_SHADER_VISIBILITY_ALL)]).unwrap();
                    let t = Instant::now();
                    let made = host.compute_pipeline_with(&root, &cs.dxil);
                    let ms = t.elapsed().as_secs_f64() * 1e3;
                    if let Err(e) = made {
                        eprintln!("#{i} refused: {e}");
                    }
                    times.lock().unwrap().push((i, ms, cs.dxil.len()));
                }
                running.fetch_sub(1, Ordering::Relaxed);
                });
            }
            if let Some(sm) = sampler {
                rips = sm.join().unwrap();
            }
        });
        if profile {
            report(&rips);
        }
        let wall = t.elapsed().as_secs_f64();
        let mut times = times.into_inner().unwrap();
        times.sort_by_key(|x| x.0);
        let sum: f64 = times.iter().map(|x| x.1).sum();
        for (i, ms, bytes) in &times {
            eprintln!("DRIVER\tround{round}\t#{i}\t{ms:.0}\t{bytes}\t{}", all[*i].len());
        }
        let cpu = cpu_seconds() - cpu0;
        eprintln!("ROUND {round}: {} pipelines, {threads} at once: {wall:.1} s wall, {:.1} s summed, {cpu:.1} s of processor time", times.len(), sum / 1e3);
    }
}
