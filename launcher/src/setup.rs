//! The setup's own work (this exe opened by itself, outside a copy, as the release's
//! hle-d3d12-amd-setup.exe is), with no script and no other program but Windows' own `tar.exe`:
//! it reads the newest release of https://github.com/LibsMQG/hle-d3d12-amd (`hle-release.json`), and
//! on Install downloads its zip over HTTPS (WinHTTP, Windows' own), checks its size and SHA-256
//! against `hle-release.json`, and unpacks it into the folder given.
//!
//! `HLE_RELEASE_SOURCE` names another place (an https address or a folder with the two files), for a
//! test.

use std::fs;
use std::io::{Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::{json_str, json_string_field};

/// Where the releases are.
const RELEASES: &str = "https://github.com/LibsMQG/hle-d3d12-amd/releases/latest/download";
const AGENT: &str = "hle-d3d12-amd setup";
/// `tar.exe` with no console window.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// How often the download's progress is said.
const SAY_EVERY: Duration = Duration::from_millis(300);
/// What the zip must hold to be a copy.
const MUST_HAVE: [&str; 4] = ["release.json", "scripts\\launcher.ps1", "target\\release\\hle.exe", "target\\release\\hle-launcher.exe"];
const MB: u64 = 1 << 20;

// ---------------------------------------------------------------------------------------------
// SHA-256 (FIPS 180-4), for the zip and for this program itself.

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01,
    0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc,
    0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147,
    0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08,
    0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208,
    0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// A SHA-256 being made, fed in pieces.
pub(crate) struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    used: usize,
    bytes: u64,
}

impl Sha256 {
    pub(crate) fn new() -> Self {
        Sha256 {
            state: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19],
            block: [0; 64],
            used: 0,
            bytes: 0,
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, c) in block.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes(*c);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(t1), c, b, a, t1.wrapping_add(t2));
        }
        for (s, v) in state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }

    pub(crate) fn update(&mut self, mut data: &[u8]) {
        self.bytes += data.len() as u64;
        while !data.is_empty() {
            let take = (64 - self.used).min(data.len());
            self.block[self.used..self.used + take].copy_from_slice(&data[..take]);
            self.used += take;
            data = &data[take..];
            if self.used == 64 {
                Self::compress(&mut self.state, &self.block);
                self.used = 0;
            }
        }
    }

    /// The hash in capitals, as Windows' `Get-FileHash` writes it.
    pub(crate) fn hex(mut self) -> String {
        let bits = self.bytes.wrapping_mul(8);
        self.update(&[0x80]);
        while self.used != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        self.state.iter().map(|v| format!("{v:08X}")).collect()
    }
}

/// A file's SHA-256.
pub(crate) fn file_sha256(path: &Path) -> std::io::Result<String> {
    let mut f = fs::File::open(path)?;
    let mut sha = Sha256::new();
    let mut buf = vec![0u8; MB as usize];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            return Ok(sha.hex());
        }
        sha.update(&buf[..n]);
    }
}

// ---------------------------------------------------------------------------------------------
// The release: hle-release.json.

/// What `hle-release.json` says of the newest release.
#[derive(Debug, Default, PartialEq)]
pub(crate) struct Release {
    pub version: String,
    pub built: String,
    pub zip: String,
    pub bytes: u64,
    pub sha256: String,
}

/// The first number field so named of a JSON object (the flat fields of `hle-release.json`).
fn json_number_field(json: &str, key: &str) -> Option<u64> {
    let name = json_str(key);
    let mut from = 0;
    while let Some(i) = json[from..].find(&name) {
        from += i + name.len();
        let Some(rest) = json[from..].trim_start().strip_prefix(':') else { continue };
        let rest = rest.trim_start();
        let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
        return rest[..digits].parse().ok();
    }
    None
}

impl Release {
    fn read(json: &str) -> Release {
        let s = |k: &str| json_string_field(json, k).unwrap_or_default();
        Release { version: s("version"), built: s("built"), zip: s("zip"), bytes: json_number_field(json, "bytes").unwrap_or(0), sha256: s("sha256") }
    }

    /// A zip named plainly (no folder in its name), with a size and a SHA-256.
    fn usable(&self) -> bool {
        !self.zip.is_empty()
            && !self.zip.contains(['/', '\\', ':'])
            && self.zip != ".."
            && self.bytes > 0
            && self.sha256.len() == 64
            && self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    }
}

/// Where the releases are read from: `HLE_RELEASE_SOURCE`, else the repository's newest release.
pub(crate) fn source() -> String {
    match std::env::var("HLE_RELEASE_SOURCE") {
        Ok(s) if !s.trim().is_empty() => s.trim().trim_end_matches(['/', '\\']).to_string(),
        _ => RELEASES.to_string(),
    }
}

/// The source is a folder (a test), not an address.
fn local(source: &str) -> Option<PathBuf> {
    let p = PathBuf::from(source);
    p.is_dir().then_some(p)
}

/// `hle-release.json` of the source.
fn read_release(source: &str) -> Result<Release, String> {
    let raw = match local(source) {
        Some(dir) => fs::read(dir.join("hle-release.json")).map_err(|e| format!("hle-release.json: {e}"))?,
        None => {
            let mut raw = Vec::new();
            web::get(&format!("{source}/hle-release.json"), &mut raw, 1 << 20, &mut |_, _| {})?;
            raw
        }
    };
    let text = String::from_utf8_lossy(&raw);
    Ok(Release::read(text.trim_start_matches('\u{feff}')))
}

/// The newest release and this program's own SHA-256, as the setup page takes them (`setupFacts`):
/// `{source, ok, text, version, built, bytes, sha256, self, selfSha256}`.
pub(crate) fn facts(me: &Path) -> String {
    let source = source();
    let (self_path, self_sha) = match file_sha256(me) {
        Ok(sha) => (me.to_string_lossy().to_string(), sha),
        Err(_) => (String::new(), String::new()),
    };
    let (r, ok, text) = match read_release(&source) {
        Ok(r) if r.usable() => (r, true, String::new()),
        Ok(r) => (r, false, "The newest release names no zip.".to_string()),
        Err(e) => (Release::default(), false, format!("Could not read the newest release from {source} ({e}). Check the internet connection.")),
    };
    format!(
        r#"{{"source":{},"ok":{ok},"text":{},"version":{},"built":{},"bytes":{},"sha256":{},"self":{},"selfSha256":{}}}"#,
        json_str(&source),
        json_str(&text),
        json_str(&r.version),
        json_str(&r.built),
        r.bytes,
        json_str(&r.sha256),
        json_str(&self_path),
        json_str(&self_sha)
    )
}

// ---------------------------------------------------------------------------------------------
// Install.

/// Where an install is, for the page (`updateProgress`'s state).
#[derive(Debug, Default, Clone)]
pub(crate) struct Progress {
    pub step: u32,
    pub title: String,
    pub done: u64,
    pub total: u64,
    pub unit: String,
    pub line: String,
}

impl Progress {
    pub(crate) const STEPS: u32 = 4;

    pub(crate) fn json(&self) -> String {
        format!(
            r#"{{"step":{},"steps":{},"title":{},"done":{},"total":{},"line":{},"unit":{}}}"#,
            self.step,
            Self::STEPS,
            json_str(&self.title),
            self.done,
            self.total,
            json_str(&self.line),
            json_str(&self.unit)
        )
    }
}

/// What an install tells as it goes: its progress, and lines for the page.
pub(crate) trait Tell {
    fn progress(&mut self, p: &Progress);
    fn line(&mut self, text: &str);
}

/// The install into `to`: the newest release's zip downloaded, checked and unpacked. Nothing is kept
/// when a step fails (the half-unpacked folder and the zip go).
pub(crate) fn install(to: &Path, tell: &mut dyn Tell) -> Result<(), String> {
    let work = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("hle").join("downloads");
    let zip = work.join("hle-setup.zip");
    let part = PathBuf::from(format!("{}.part", to.display()));
    let result = install_steps(to, &zip, &part, &work, tell);
    if let Err(e) = &result {
        tell.line(&format!("Not installed: {e} Nothing was kept."));
        let _ = fs::remove_dir_all(&part);
    }
    let _ = fs::remove_file(&zip);
    result
}

fn install_steps(to: &Path, zip: &Path, part: &Path, work: &Path, tell: &mut dyn Tell) -> Result<(), String> {
    let mut p = Progress { step: 1, title: "Reading the newest release".to_string(), ..Progress::default() };
    tell.progress(&p);
    if !to.is_absolute() {
        return Err("no folder to install into.".to_string());
    }
    if to.exists() && fs::read_dir(to).map(|mut d| d.next().is_some()).unwrap_or(true) {
        return Err(format!("{} is not empty: pick an empty or new folder.", to.display()));
    }
    let source = source();
    let r = read_release(&source)?;
    if !r.usable() {
        return Err("the newest release names no zip.".to_string());
    }
    tell.line(&format!("Version {} from {source}", r.version));

    p = Progress { step: 2, title: "Downloading".to_string(), unit: "MB".to_string(), total: r.bytes.div_ceil(MB), ..Progress::default() };
    tell.progress(&p);
    fs::create_dir_all(work).map_err(|e| format!("{}: {e}", work.display()))?;
    let _ = fs::remove_file(zip);
    let _ = fs::remove_dir_all(part);
    match local(&source) {
        Some(dir) => {
            fs::copy(dir.join(&r.zip), zip).map_err(|e| format!("{}: {e}", r.zip))?;
        }
        None => {
            let mut out = fs::File::create(zip).map_err(|e| format!("{}: {e}", zip.display()))?;
            let mut said = Instant::now();
            let total = p.total;
            web::get(&format!("{source}/{}", r.zip), &mut out, r.bytes, &mut |got, _| {
                if said.elapsed() >= SAY_EVERY {
                    said = Instant::now();
                    p.done = got / MB;
                    p.line = format!("Downloaded {} of {total} MB", p.done);
                    tell.progress(&p);
                }
            })?;
            out.flush().map_err(|e| format!("{}: {e}", zip.display()))?;
        }
    }
    p.done = p.total;
    p.line.clear();
    tell.progress(&p);

    p = Progress { step: 3, title: "Checking the download".to_string(), ..Progress::default() };
    tell.progress(&p);
    let len = fs::metadata(zip).map_err(|e| format!("{}: {e}", zip.display()))?.len();
    if len != r.bytes {
        return Err(format!("the zip came with {len} bytes, not the {} the release lists.", r.bytes));
    }
    let sha = file_sha256(zip).map_err(|e| format!("{}: {e}", zip.display()))?;
    if !sha.eq_ignore_ascii_case(&r.sha256) {
        return Err("the zip is not the one the release lists (its SHA-256 differs).".to_string());
    }
    tell.line(&format!("Checked: {len} bytes, SHA-256 {sha}, as the release lists."));

    p = Progress { step: 4, title: "Installing".to_string(), ..Progress::default() };
    tell.progress(&p);
    unpack(zip, part)?;
    if let Some(missing) = MUST_HAVE.iter().find(|f| !part.join(f).is_file()) {
        return Err(format!("the zip has no {missing}."));
    }
    if to.exists() {
        fs::remove_dir(to).map_err(|e| format!("{}: {e}", to.display()))?;
    }
    if let Some(parent) = to.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    fs::rename(part, to).map_err(|e| format!("{} could not be put in place: {e}", to.display()))?;
    tell.line(&format!("Installed in {}.", to.display()));
    Ok(())
}

/// The zip unpacked into `dir` by Windows' own `tar.exe` (it refuses names that would leave the folder).
fn unpack(zip: &Path, dir: &Path) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\Windows"));
    let tar = windows.join("System32").join("tar.exe");
    let out = Command::new(&tar)
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| format!("{} did not start: {e}", tar.display()))?;
    if !out.status.success() {
        let why = String::from_utf8_lossy(&out.stderr);
        let why = why.lines().map(str::trim).find(|l| !l.is_empty()).unwrap_or("no reason given");
        return Err(format!("the zip could not be unpacked ({why})."));
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------
// HTTPS through WinHTTP.

mod web {
    use std::ffi::c_void;
    use std::io::Write;

    use windows::Win32::Networking::WinHttp::{
        INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
        WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3, WINHTTP_OPEN_REQUEST_FLAGS, WINHTTP_OPTION_SECURE_PROTOCOLS, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
        WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    };
    use windows::core::{HSTRING, PCWSTR};

    /// A WinHTTP handle, closed when dropped.
    struct Handle(*mut c_void);

    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: a handle WinHTTP gave, closed once.
                let _ = unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    fn handle(h: *mut c_void, what: &str) -> Result<Handle, String> {
        if h.is_null() { Err(format!("{what}: {}", windows::core::Error::from_thread())) } else { Ok(Handle(h)) }
    }

    /// `https://host[:port]/path` in its parts (only https: the setup reaches nothing else).
    pub(super) fn split(url: &str) -> Option<(&str, u16, &str)> {
        let rest = url.strip_prefix("https://")?;
        let (authority, path) = rest.find('/').map_or((rest, "/"), |i| (&rest[..i], &rest[i..]));
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (h, p.parse().ok()?),
            None => (authority, INTERNET_DEFAULT_HTTPS_PORT),
        };
        (!host.is_empty() && !host.contains(['@', ' '])).then_some((host, port, path))
    }

    /// GET `url` into `out`, at most `most` bytes; `seen(got, length)` as it comes. Redirects (as
    /// GitHub's to its download host) are followed by WinHTTP, never from https to http.
    pub(super) fn get(url: &str, out: &mut dyn Write, most: u64, seen: &mut dyn FnMut(u64, u64)) -> Result<u64, String> {
        let (host, port, path) = split(url).ok_or_else(|| format!("{url} is not an https address"))?;
        // SAFETY: WinHTTP calls with strings that live through each call; every handle is closed by
        // its `Handle`, the request's before the connection's before the session's.
        unsafe {
            let session = handle(
                WinHttpOpen(&HSTRING::from(super::AGENT), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0),
                "WinHttpOpen",
            )?;
            // TLS 1.2 and 1.3 (1.2 alone where 1.3 is not known).
            let both = (WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3).to_le_bytes();
            if WinHttpSetOption(Some(session.0), WINHTTP_OPTION_SECURE_PROTOCOLS, Some(&both)).is_err() {
                let _ = WinHttpSetOption(Some(session.0), WINHTTP_OPTION_SECURE_PROTOCOLS, Some(&WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2.to_le_bytes()));
            }
            let connect = handle(WinHttpConnect(session.0, &HSTRING::from(host), port, 0), host)?;
            let request = handle(
                WinHttpOpenRequest(
                    connect.0,
                    &HSTRING::from("GET"),
                    &HSTRING::from(path),
                    PCWSTR::null(),
                    PCWSTR::null(),
                    std::ptr::null(),
                    WINHTTP_OPEN_REQUEST_FLAGS(WINHTTP_FLAG_SECURE.0),
                ),
                url,
            )?;
            WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(|e| format!("{host}: {e}"))?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(|e| format!("{host}: {e}"))?;
            let mut status = 0u32;
            let mut size = 4u32;
            WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some(std::ptr::from_mut(&mut status).cast()),
                &mut size,
                std::ptr::null_mut(),
            )
            .map_err(|e| format!("{host}: {e}"))?;
            if status != 200 {
                return Err(format!("{url} answered {status}"));
            }
            let mut buf = vec![0u8; 256 * 1024];
            let mut got = 0u64;
            loop {
                let mut n = 0u32;
                WinHttpReadData(request.0, buf.as_mut_ptr().cast(), buf.len() as u32, &mut n).map_err(|e| format!("{host}: {e}"))?;
                if n == 0 {
                    return Ok(got);
                }
                got += u64::from(n);
                if got > most {
                    return Err(format!("{url} sent more than the {most} bytes expected"));
                }
                out.write_all(&buf[..n as usize]).map_err(|e| e.to_string())?;
                seen(got, most);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sha(data: &[u8]) -> String {
        let mut s = Sha256::new();
        s.update(data);
        s.hex()
    }

    #[test]
    fn sha256_known_answers() {
        assert_eq!(sha(b""), "E3B0C44298FC1C149AFBF4C8996FB92427AE41E4649B934CA495991B7852B855");
        assert_eq!(sha(b"abc"), "BA7816BF8F01CFEA414140DE5DAE2223B00361A396177A9CB410FF61F20015AD");
        assert_eq!(
            sha(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248D6A61D20638B8E5C026930C3E6039A33CE45964FF2167F6ECEDD419DB06C1"
        );
        // Fed in uneven pieces: the same.
        let million = vec![b'a'; 1_000_000];
        let mut s = Sha256::new();
        for piece in million.chunks(997) {
            s.update(piece);
        }
        assert_eq!(s.hex(), "CDC76E5C9914FB9281A1C7E284D73E67F1809A48A497200E046D39CCC7112CD0");
    }

    #[test]
    fn the_release_is_read() {
        let j = "{\r\n    \"version\":  \"2026.12.08.1717\",\r\n    \"built\":  \"2026-12-08T17:17:33Z\",\r\n    \"zip\":  \"hle-d3d12-amd-windows-x64.zip\",\r\n    \"bytes\":  18711811,\r\n    \"sha256\":  \"CA2D9E7A24A21E71628BB7EB1F7A26AB6DB1B26227421C785C91BC13E64319C5\",\r\n    \"changes\":  [ { \"head\": \"x\", \"items\": [\"bytes\"] } ]\r\n}";
        let r = Release::read(j);
        assert_eq!(r.version, "2026.12.08.1717");
        assert_eq!(r.zip, "hle-d3d12-amd-windows-x64.zip");
        assert_eq!(r.bytes, 18_711_811);
        assert!(r.usable());
        assert!(!Release { zip: "..\\x.zip".into(), ..Release::read(j) }.usable());
        assert!(!Release { sha256: "abc".into(), ..Release::read(j) }.usable());
        assert!(!Release::read("{}").usable());
    }

    #[test]
    fn addresses_are_split() {
        assert_eq!(web::split("https://example.com/a/b?x=1"), Some(("example.com", 443, "/a/b?x=1")));
        assert_eq!(web::split("https://h:8443"), Some(("h", 8443, "/")));
        assert_eq!(web::split("http://example.com/a"), None);
        assert_eq!(web::split("https://u@h/a"), None);
    }

    /// The install from the repository's newest release over HTTPS (WinHTTP, GitHub's redirects):
    /// run by hand, it needs the internet (`cargo test --release -- --ignored from_github`).
    #[test]
    #[ignore]
    fn install_from_github() {
        struct Said(Vec<String>, u32);
        impl Tell for Said {
            fn progress(&mut self, p: &Progress) {
                self.1 = self.1.max(p.step);
            }
            fn line(&mut self, t: &str) {
                eprintln!("{t}");
                self.0.push(t.to_string());
            }
        }
        let to = std::env::temp_dir().join(format!("hle-setup-github-{}", std::process::id()));
        let _ = fs::remove_dir_all(&to);
        let me = std::env::current_exe().unwrap();
        let f = facts(&me);
        eprintln!("{f}");
        assert!(f.contains(r#""ok":true"#), "{f}");
        let mut s = Said(Vec::new(), 0);
        assert_eq!(install(&to, &mut s), Ok(()), "{:?}", s.0);
        assert_eq!(s.1, 4);
        for f in MUST_HAVE {
            assert!(to.join(f).is_file(), "{f}");
        }
        let _ = fs::remove_dir_all(&to);
    }

    /// The install from a folder: refused into a folder that is not empty, refused with a wrong
    /// SHA-256 (nothing kept), done with the right one.
    #[test]
    fn install_from_a_folder() {
        struct Quiet(Vec<String>);
        impl Tell for Quiet {
            fn progress(&mut self, _: &Progress) {}
            fn line(&mut self, t: &str) {
                self.0.push(t.to_string());
            }
        }
        let root = std::env::temp_dir().join(format!("hle-setup-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let src = root.join("src");
        let tree = root.join("tree");
        for f in MUST_HAVE {
            let p = tree.join(f);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(&p, f).unwrap();
        }
        fs::create_dir_all(&src).unwrap();
        let zip = src.join("c.zip");
        let windows = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap();
        let ok = Command::new(windows.join("System32").join("tar.exe"))
            .arg("-a")
            .arg("-cf")
            .arg(&zip)
            .arg("-C")
            .arg(&tree)
            .args(["release.json", "scripts", "target"])
            .status()
            .unwrap();
        assert!(ok.success());
        let bytes = fs::metadata(&zip).unwrap().len();
        let good = file_sha256(&zip).unwrap();
        let manifest = |sha: &str| format!(r#"{{"version":"t","built":"b","zip":"c.zip","bytes":{bytes},"sha256":"{sha}"}}"#);
        // The test's own source: only this process reads it.
        unsafe { std::env::set_var("HLE_RELEASE_SOURCE", &src) };

        let to = root.join("to");
        fs::create_dir_all(&to).unwrap();
        fs::write(to.join("x"), "x").unwrap();
        fs::write(src.join("hle-release.json"), manifest(&good)).unwrap();
        assert!(install(&to, &mut Quiet(Vec::new())).is_err());
        fs::remove_dir_all(&to).unwrap();

        fs::write(src.join("hle-release.json"), manifest(&"0".repeat(64))).unwrap();
        let mut q = Quiet(Vec::new());
        assert!(install(&to, &mut q).is_err());
        assert!(!to.exists() && !root.join("to.part").exists(), "{:?}", q.0);

        fs::write(src.join("hle-release.json"), manifest(&good.to_ascii_lowercase())).unwrap();
        let mut q = Quiet(Vec::new());
        assert_eq!(install(&to, &mut q), Ok(()), "{:?}", q.0);
        for f in MUST_HAVE {
            assert_eq!(fs::read_to_string(to.join(f)).unwrap(), f);
        }
        assert!(facts(&zip).contains(r#""ok":true"#));
        unsafe { std::env::remove_var("HLE_RELEASE_SOURCE") };
        let _ = fs::remove_dir_all(&root);
    }
}
