//! The title's output size on the default console profile: `HLE_OUTPUT=<w>x<h>`, and its
//! own upscaler's render scale, `HLE_RENDER_SCALE`; each off without it. The title then
//! renders to that size itself (its own upscaler at 2/3 of it, or `HLE_RENDER_SCALE`) and
//! presents it; the window scales it. Each place is compared byte for byte first and left
//! alone, said so, if it differs (another build of the title).
//!
//! Only the title's own modes, all 16:9 ([`MODES`]). An output of another shape was tried
//! (3440x1440, 2026-12-03): the title then still presents a 16:9 picture (2560x1440) while
//! its scene is made at the size asked, and the scene comes out broken; only the menus and
//! the interface look right. Another shape needs the title's mode itself changed, not only
//! its settings' size.
//!
//! What the title does (version 1.0.2.1, image offsets): its settings' output size
//! (3840x2160 as written on the console; live at +0x204/+0x208) is applied by +0x22434a0:
//! from +0x224352b it hands it to +0x2478130, the one writer of the screen size
//! (+0xa9438cc/+0xa9438d0), and when the height changes calls +0xd8c3a0. The back buffers
//! (+0x247ad10) follow. The modes it matches against are its own (+0x615c0c0), not the DXGI
//! output's. Here that block becomes: write the size asked for into the settings, then the
//! title's own else-path. The back buffers' pool (64 MB on this profile) is checked to be used
//! up but for 2 MB (+0x247af25, an `int3`); for another size that check is jumped over.
//!
//! The upscaler: `HLE_FSR=native|quality|balanced|performance` (off
//! without it). The title's picker (+0x7e93f0) returns 6, its own upscaler,
//! on this profile; 7, AMD FidelityFX, only on the smaller console profile
//! with a flag. FidelityFX's render size method (+0x28ef680) stores the
//! quality mode at +0x90 of the upscaler (0, native, here; 1, quality, on
//! the smaller profile) and renders at 1.0 or 2/3 of the output. With the
//! switch the picker returns 7 (its capability check still runs) and the
//! method stores the mode asked for and renders at its scale: native 1.0,
//! quality 2/3, balanced 1/1.7, performance 1/2 (AMD's ratios). The title
//! then takes the jitter phases and the texture level bias from that mode.
//! Applied only while AMD's FidelityFX for PC serves the title's (the HLE
//! `fidelityfx` module, on the host GPU; the caller decides): the title's
//! console build of it is not run here. A scale of 1/2 given without its
//! mode made the title divide by a jitter phase count of 0 in an earlier
//! community build, which the mode avoids.

/// What a site's patch came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Patched {
    Done,
    Differs,
    Failed(&'static str),
}

/// Sizes the title has a display mode for (its own list, +0x615c0c0).
pub const MODES: [(u32, u32); 5] = [(1280, 720), (1664, 936), (1920, 1080), (2560, 1440), (3840, 2160)];

/// `HLE_OUTPUT=<w>x<h>`: one of [`MODES`]. `None` if unset or not one (said why).
pub fn asked_output() -> Option<(u32, u32)> {
    let spec = std::env::var("HLE_OUTPUT").ok()?;
    let size = parse_output(&spec);
    if size.is_none() {
        eprintln!("HLE_OUTPUT={spec}: expected one of the title's modes: 1920x1080, 2560x1440, 1280x720, 1664x936, 3840x2160");
    }
    size
}

/// `HLE_RENDER_SCALE=<s>`, 0.5 to 1.0: the title's own upscaler's scale (2/3 without
/// it, so 1280x720 for a 1920x1080 output, 1920x1080 at 1.0). Tested at 1.0; below
/// 2/3 the title's largest render size (+0x94) stays at 2/3.
pub fn asked_render_scale() -> Option<f32> {
    let spec = std::env::var("HLE_RENDER_SCALE").ok()?;
    let scale = parse_render_scale(&spec);
    if scale.is_none() {
        eprintln!("HLE_RENDER_SCALE={spec}: expected 0.5 to 1.0");
    }
    scale
}

pub fn parse_render_scale(spec: &str) -> Option<f32> {
    spec.trim().parse::<f32>().ok().filter(|s| (0.5..=1.0).contains(s))
}

/// A FidelityFX quality mode the title is made to use (`HLE_FSR`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FsrMode {
    Native,
    Quality,
    Balanced,
    Performance,
}

impl FsrMode {
    pub fn parse(spec: &str) -> Option<Self> {
        Some(match spec.trim().to_ascii_lowercase().as_str() {
            "native" => Self::Native,
            "quality" => Self::Quality,
            "balanced" => Self::Balanced,
            "performance" => Self::Performance,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Quality => "quality",
            Self::Balanced => "balanced",
            Self::Performance => "performance",
        }
    }

    /// The FidelityFX API's quality mode (`FFX_UPSCALE_QUALITY_MODE_*`).
    pub fn mode(self) -> u8 {
        match self {
            Self::Native => 0,
            Self::Quality => 1,
            Self::Balanced => 2,
            Self::Performance => 3,
        }
    }

    /// The render size over the output size.
    pub fn render_scale(self) -> f32 {
        match self {
            Self::Native => 1.0,
            Self::Quality => 2.0 / 3.0,
            Self::Balanced => 1.0 / 1.7,
            Self::Performance => 0.5,
        }
    }

    /// The render size for an output of `output`.
    pub fn render_size(self, output: (u32, u32)) -> (u32, u32) {
        let scale = self.render_scale();
        ((output.0 as f32 * scale) as u32, (output.1 as f32 * scale) as u32)
    }
}

/// `HLE_FSR=native|quality|balanced|performance` (unset, empty or `0`:
/// off). `None` if off or not one (said why).
pub fn asked_fsr() -> Option<FsrMode> {
    let spec = std::env::var("HLE_FSR").ok()?;
    if spec.trim().is_empty() || spec.trim() == "0" {
        return None;
    }
    let mode = FsrMode::parse(&spec);
    if mode.is_none() {
        eprintln!("HLE_FSR={spec}: expected native, quality, balanced, performance or 0");
    }
    mode
}

pub fn parse_output(spec: &str) -> Option<(u32, u32)> {
    let (w, h) = spec.trim().split_once(['x', 'X'])?;
    let size = (w.trim().parse().ok()?, h.trim().parse().ok()?);
    MODES.contains(&size).then_some(size)
}

/// A place to change: its offset in the image and the bytes there
/// (compared first; the replacement is at most as long).
pub struct Site {
    pub at: usize,
    pub what: &'static str,
    pub bytes: &'static [u8],
}

/// The screen size setter, its screen height, and what +0x22434a0 calls when
/// the height changed.
pub const SET_SCREEN_SIZE: usize = 0x2478130;
pub const SCREEN_HEIGHT: usize = 0xa9438d0;
pub const HEIGHT_CHANGED: usize = 0xd8c3a0;

/// +0x22434a0 from +0x224352b to +0x2243568: the settings' size handed to
/// the screen size.
pub const OUTPUT: Site = Site {
    at: 0x224352b,
    what: "settings' output size applied",
    bytes: &[
        0x8b, 0x0d, 0x9b, 0x03, 0x70, 0x08, // mov ecx, [+0xa9438cc]
        0x8b, 0x86, 0x04, 0x02, 0x00, 0x00, // mov eax, [rsi+204h]
        0x39, 0xc1, 0x75, 0x0d, // cmp ecx, eax ; jne
        0x8b, 0x96, 0x08, 0x02, 0x00, 0x00, // mov edx, [rsi+208h]
        0xe8, 0xea, 0x4b, 0x23, 0x00, 0xeb, 0x20, // call +0x2478130 ; jmp +0x2243568
        0x8b, 0xbe, 0x08, 0x02, 0x00, 0x00, // mov edi, [rsi+208h]
        0x8b, 0x2d, 0x7c, 0x03, 0x70, 0x08, // mov ebp, [+0xa9438d0]
        0x89, 0xc1, 0x89, 0xfa, // mov ecx, eax ; mov edx, edi
        0xe8, 0xd3, 0x4b, 0x23, 0x00, // call +0x2478130
        0x39, 0xfd, 0x74, 0x07, 0xb1, 0x01, // cmp ebp, edi ; je ; mov cl, 1
        0xe8, 0x38, 0x8e, 0xb4, 0xfe, // call +0xd8c3a0
    ],
};

/// +0x247ad10, after the back buffers are made in their pool (64 MB on
/// this profile, 82 MB on the smaller one, from +0x247ad45): `int3` unless less than
/// 2 MB of the pool is left over. Sized for 3840x2160; at 1920x1080 49 MB
/// are left (the check stops the title there). With another output size the check
/// becomes a jump over the `int3`; the pool stays as large.
pub const POOL_CHECK: Site = Site {
    at: 0x247af25,
    what: "back buffer pool's left-over check",
    bytes: &[0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0x76, 0x01, 0xcc], // cmp rax, 1FFFFFh ; jbe +1 ; int3
};

/// What goes at [`POOL_CHECK`]: `jmp +1` in place of `jbe +1`.
pub fn pool_check_code() -> Vec<u8> {
    let mut c = POOL_CHECK.bytes[..8].to_vec();
    c[6] = 0xeb;
    c
}

/// The title's own upscaler, its method +0x28f1e70: `mov dword [rcx+90h],
/// 2/3` (the scale +0x7e9440 renders at).
pub const OWN_SCALE: Site = Site {
    at: 0x28f1e78,
    what: "the title's own upscaler's render scale",
    bytes: &[0xc7, 0x81, 0x90, 0x00, 0x00, 0x00, 0xab, 0xaa, 0x2a, 0x3f],
};

/// What goes at [`OWN_SCALE`] for `scale`.
pub fn own_scale_code(scale: f32) -> Vec<u8> {
    let mut c = OWN_SCALE.bytes[..6].to_vec();
    c.extend(scale.to_le_bytes());
    c
}

/// FidelityFX's render size method, +0x28ef680, and its padding: the
/// quality mode stored at +0x90 of the upscaler (+0x1a), then the scale
/// loaded, 1.0 (+0x28) or, on the smaller profile, 2/3 (+0x32).
pub const FFX_SCALE: Site = Site {
    at: 0x28ef680,
    what: "FidelityFX's quality mode and render scale",
    bytes: &[
        0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28, 0x44, 0x89, 0xcb, 0x4c, 0x89, 0xc6, 0x48, 0x89, 0xd7, 0x49, 0x89,
        0xce, 0xe8, 0xa6, 0x5a, 0x78, 0xfd, 0x0f, 0xb6, 0xc0, 0x41, 0x89, 0x86, 0x90, 0x00, 0x00, 0x00, 0x84, 0xc0, 0x75, 0x0a,
        0xc5, 0xfa, 0x10, 0x05, 0x28, 0x78, 0x6d, 0x03, 0xeb, 0x08, 0xc5, 0xfa, 0x10, 0x05, 0xa2, 0xe2, 0x86, 0x03, 0xc5, 0xf2,
        0x2a, 0x54, 0x24, 0x70, 0xc5, 0xf2, 0x2a, 0xcb, 0xc5, 0xfa, 0x59, 0xc9, 0xc5, 0xfa, 0x2c, 0xc1, 0x89, 0x07, 0xc5, 0xfa,
        0x59, 0xc2, 0xc5, 0xfa, 0x2c, 0xc0, 0x89, 0x06, 0x48, 0x83, 0xc4, 0x28, 0x5b, 0x5f, 0x5e, 0x41, 0x5e, 0xc3, 0xcc, 0xcc,
        0xcc, 0xcc, 0xcc, 0xcc,
    ],
};

/// The upscaler picker, +0x7e93f0, to its first `ret`: after its
/// capability check (the call at +0x16), 7 if the check passed and a flag
/// is set, else 6 (`mov eax, 6 ; cmovne eax, ecx` at +0x31).
pub const PICKER: Site = Site {
    at: 0x7e93f0,
    what: "upscaler picker",
    bytes: &[
        0x48, 0x83, 0xec, 0x28, 0x80, 0x3d, 0x6d, 0xf0, 0x3a, 0x07, 0x00, 0x75, 0x09, 0x83, 0x3d, 0x68, 0xf0, 0x3a, 0x07, 0x00,
        0x74, 0x28, 0xe8, 0x35, 0xbd, 0x88, 0xff, 0x8a, 0x0d, 0x5b, 0xf0, 0x3a, 0x07, 0x80, 0xe1, 0x40, 0x80, 0xf9, 0x01, 0xb9,
        0x07, 0x00, 0x00, 0x00, 0x83, 0xd9, 0x00, 0x84, 0xc0, 0xb8, 0x06, 0x00, 0x00, 0x00, 0x0f, 0x45, 0xc1, 0x48, 0x83, 0xc4,
        0x28, 0xc3,
    ],
};

/// What goes at [`PICKER`]: its capability check still runs, then 7
/// (`mov eax, 7` and three `nop`s at +0x31).
pub fn picker_fsr_code() -> Vec<u8> {
    const SELECT: usize = 0x31;
    let mut c = PICKER.bytes.to_vec();
    c[SELECT..SELECT + 8].copy_from_slice(&[0xb8, 7, 0, 0, 0, 0x90, 0x90, 0x90]);
    c
}

/// What goes at [`FFX_SCALE`] for `mode`: `mov eax, mode ; mov [r14+90h],
/// eax` and a jump to the second scale load (+0x32); for a scale other
/// than 2/3 that load reads it from the four bytes of the first load's
/// displacement (+0x2c), which nothing runs any more (the title's shared
/// constants stay as they are).
pub fn fsr_code(mode: FsrMode) -> Vec<u8> {
    const MODE_AT: usize = 0x1a;
    const FIRST_LOAD: usize = 0x28;
    const SECOND_LOAD: usize = 0x32;
    let mut c = FFX_SCALE.bytes.to_vec();
    c[MODE_AT..MODE_AT + 14].copy_from_slice(&[0xb8, mode.mode(), 0, 0, 0, 0x41, 0x89, 0x86, 0x90, 0, 0, 0, 0xeb, 0x0a]);
    if mode != FsrMode::Quality {
        let slot = FIRST_LOAD + 4;
        c[slot..slot + 4].copy_from_slice(&mode.render_scale().to_le_bytes());
        let displacement = slot as i32 - (SECOND_LOAD as i32 + 8);
        c[SECOND_LOAD + 4..SECOND_LOAD + 8].copy_from_slice(&displacement.to_le_bytes());
    }
    c
}

/// `rel32` from the end of an instruction at image offset `next` to `to`.
fn rel(to: usize, next: usize) -> [u8; 4] {
    ((to as i64 - next as i64) as i32).to_le_bytes()
}

/// What goes at [`OUTPUT`] for `width` x `height` (the same length).
pub fn output_code(width: u32, height: u32) -> Vec<u8> {
    let at = OUTPUT.at;
    let mut c = Vec::with_capacity(OUTPUT.bytes.len());
    c.push(0xb8); // mov eax, width
    c.extend(width.to_le_bytes());
    c.extend([0x89, 0x86, 0x04, 0x02, 0x00, 0x00]); // mov [rsi+204h], eax
    c.push(0xbf); // mov edi, height
    c.extend(height.to_le_bytes());
    c.extend([0x89, 0xbe, 0x08, 0x02, 0x00, 0x00]); // mov [rsi+208h], edi
    c.extend([0x8b, 0x2d]); // mov ebp, [screen height]
    c.extend(rel(SCREEN_HEIGHT, at + c.len() + 4));
    c.extend([0x89, 0xc1, 0x89, 0xfa]); // mov ecx, eax ; mov edx, edi
    c.push(0xe8); // call the setter
    c.extend(rel(SET_SCREEN_SIZE, at + c.len() + 4));
    let end = OUTPUT.bytes.len();
    c.extend([0x39, 0xfd, 0x74, (end - (c.len() + 4)) as u8]); // cmp ebp, edi ; je end
    c.extend([0xb1, 0x01, 0xe8]); // mov cl, 1 ; call
    c.extend(rel(HEIGHT_CHANGED, at + c.len() + 4));
    c.extend([0xeb, (end - (c.len() + 2)) as u8]); // jmp end
    c.resize(end, 0xcc);
    c
}

/// Compares `site`'s bytes in the image of `size` bytes at `base`.
///
/// # Safety
/// The image is mapped.
pub unsafe fn matches(base: usize, size: usize, site: &Site) -> Patched {
    if site.at.checked_add(site.bytes.len()).is_none_or(|end| end > size) {
        return Patched::Failed("outside the image");
    }
    // SAFETY: inside the mapped image (checked above).
    let there = unsafe { std::slice::from_raw_parts((base + site.at) as *const u8, site.bytes.len()) };
    if there == site.bytes { Patched::Done } else { Patched::Differs }
}

/// Writes `code` over `site` if its bytes are the expected ones.
///
/// # Safety
/// The image stays mapped and no thread runs its code yet.
#[cfg(windows)]
pub unsafe fn write(base: usize, size: usize, site: &Site, code: &[u8]) -> Patched {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    if code.len() > site.bytes.len() {
        return Patched::Failed("replacement longer than the bytes compared");
    }
    // SAFETY: the caller's promise.
    let found = unsafe { matches(base, size, site) };
    if found != Patched::Done {
        return found;
    }
    let at = base + site.at;
    let mut old = 0;
    // SAFETY: inside the image (checked); made writable for this and put
    // back; nothing runs it yet.
    unsafe {
        if VirtualProtect(at as *const _, code.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Patched::Failed("Windows would not make it writable");
        }
        std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len());
        VirtualProtect(at as *const _, code.len(), old, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const _, code.len());
    }
    Patched::Done
}

/// Applies what the switches ask for, and FidelityFX at `fsr` if given (the
/// caller gives [`asked_fsr`] only while the host's FidelityFX serves the
/// title's); a line each in the log and on standard output.
///
/// # Safety
/// The image of `size` bytes at `base` stays mapped and no thread runs its
/// code yet.
#[cfg(windows)]
pub unsafe fn apply_asked(base: usize, size: usize, fsr: Option<FsrMode>) {
    let mut asked: Vec<(&Site, Vec<u8>, String)> = Vec::new();
    let output = asked_output();
    if let Some((w, h)) = output {
        asked.push((&OUTPUT, output_code(w, h), format!("{w}x{h}")));
        if (w, h) != (3840, 2160) {
            asked.push((&POOL_CHECK, pool_check_code(), format!("{w}x{h}")));
        }
    }
    if let Some(s) = asked_render_scale() {
        asked.push((&OWN_SCALE, own_scale_code(s), format!("{s}")));
    }
    if let Some(mode) = fsr {
        let (rw, rh) = mode.render_size(output.unwrap_or((3840, 2160)));
        asked.push((&FFX_SCALE, fsr_code(mode), format!("{} (mode {}, renders {rw}x{rh})", mode.name(), mode.mode())));
        asked.push((&PICKER, picker_fsr_code(), "7, FidelityFX".into()));
    }
    for (site, code, value) in asked {
        // SAFETY: the caller's promise.
        let done = unsafe { write(base, size, site, &code) };
        let offset = format!("{:#x}", site.at);
        match done {
            Patched::Done => tracing::info!(site = %offset, what = site.what, value, "resolution: patched"),
            Patched::Differs => tracing::warn!(site = %offset, what = site.what, "resolution: not patched, the title's bytes there are not the ones expected (another build?)"),
            Patched::Failed(why) => tracing::warn!(site = %offset, what = site.what, why, "resolution: not patched"),
        }
        println!("resolution: {} ({value}) at title+{offset}: {done:?}", site.what);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_parse() {
        assert_eq!(parse_output("1920x1080"), Some((1920, 1080)));
        assert_eq!(parse_output(" 2560X1440 "), Some((2560, 1440)));
        assert_eq!(parse_output("1600x900"), None);
        assert_eq!(parse_output("1080p"), None);
        assert_eq!(parse_render_scale("0.67"), Some(0.67));
        assert_eq!(parse_render_scale("1"), Some(1.0));
        assert_eq!(parse_render_scale("0.4"), None);
        assert_eq!(parse_render_scale("1.5"), None);
    }

    /// The calls and loads in the bytes compared are the ones the
    /// replacement keeps.
    #[test]
    fn the_output_block_is_the_titles() {
        let b = OUTPUT.bytes;
        assert_eq!(b.len(), 61);
        let target = |op_end: usize| (OUTPUT.at + op_end) as i64 + i64::from(i32::from_le_bytes(b[op_end - 4..op_end].try_into().unwrap()));
        assert_eq!(target(27), SET_SCREEN_SIZE as i64);
        assert_eq!(target(50), SET_SCREEN_SIZE as i64);
        assert_eq!(target(61), HEIGHT_CHANGED as i64);
        assert_eq!(target(41), SCREEN_HEIGHT as i64);
        assert_eq!(target(6), (SCREEN_HEIGHT - 4) as i64, "the width before it");
        // jne to the else path at 29; jmp +0x20 and je +7 both land at the end.
        assert_eq!((b[14], 16 + b[15] as usize), (0x75, 29));
        assert_eq!((b[27], 29 + b[28] as usize), (0xeb, 61));
        assert_eq!((b[52], 54 + b[53] as usize), (0x74, 61));
    }

    #[test]
    fn the_output_code_keeps_the_titles_else_path() {
        let c = output_code(1920, 1080);
        assert_eq!(c.len(), OUTPUT.bytes.len());
        assert_eq!(c[0], 0xb8);
        assert_eq!(c[1..5], 1920u32.to_le_bytes());
        assert_eq!(c[5..11], [0x89, 0x86, 0x04, 0x02, 0x00, 0x00]);
        assert_eq!(c[12..16], 1080u32.to_le_bytes());
        assert_eq!(c[16..22], [0x89, 0xbe, 0x08, 0x02, 0x00, 0x00]);
        let target = |op_end: usize| (OUTPUT.at + op_end) as i64 + i64::from(i32::from_le_bytes(c[op_end - 4..op_end].try_into().unwrap()));
        assert_eq!(c[22..24], [0x8b, 0x2d]);
        assert_eq!(target(28), SCREEN_HEIGHT as i64);
        assert_eq!(c[32], 0xe8);
        assert_eq!(target(37), SET_SCREEN_SIZE as i64);
        assert_eq!(c[37..40], [0x39, 0xfd, 0x74]);
        assert_eq!(41 + c[40] as usize, 61, "je lands at the end");
        assert_eq!(c[43], 0xe8);
        assert_eq!(target(48), HEIGHT_CHANGED as i64);
        assert_eq!(c[48], 0xeb);
        assert_eq!(50 + c[49] as usize, 61, "jmp lands at the end");
        assert!(c[50..].iter().all(|&x| x == 0xcc));
    }

    #[test]
    fn the_pool_check_and_scale_codes() {
        let own = own_scale_code(0.5);
        assert_eq!(own[..6], OWN_SCALE.bytes[..6]);
        assert_eq!(own[6..], 0.5f32.to_le_bytes());
        assert_eq!(OWN_SCALE.bytes[6..], (2.0f32 / 3.0).to_le_bytes());
        assert_eq!(pool_check_code(), [0x48, 0x3d, 0xff, 0xff, 0x1f, 0x00, 0xeb, 0x01]);
    }

    #[test]
    fn the_fsr_switch_parses() {
        assert_eq!(FsrMode::parse(" Performance "), Some(FsrMode::Performance));
        assert_eq!(FsrMode::parse("native"), Some(FsrMode::Native));
        assert_eq!(FsrMode::parse("ultra"), None);
        assert_eq!(FsrMode::Quality.render_size((3840, 2160)), (2560, 1440));
        assert_eq!(FsrMode::Balanced.render_size((3840, 2160)), (2258, 1270));
        assert_eq!(FsrMode::Performance.render_size((3840, 2160)), (1920, 1080));
        assert_eq!(FsrMode::Native.render_size((2560, 1440)), (2560, 1440));
    }

    /// The picker keeps its check and returns 7; the render size method
    /// stores the mode and loads its scale, and nothing else moves.
    #[test]
    fn the_fsr_codes() {
        let p = picker_fsr_code();
        assert_eq!(p.len(), PICKER.bytes.len());
        assert_eq!(p[0x31..0x39], [0xb8, 7, 0, 0, 0, 0x90, 0x90, 0x90]);
        assert_eq!(p[..0x31], PICKER.bytes[..0x31], "the capability check still runs");
        assert_eq!(p[0x39..], PICKER.bytes[0x39..]);
        // The original method: mode from the profile check, then the loads.
        let b = FFX_SCALE.bytes;
        assert_eq!(b[0x1a..0x24], [0x0f, 0xb6, 0xc0, 0x41, 0x89, 0x86, 0x90, 0x00, 0x00, 0x00]);
        assert_eq!((b[0x26], 0x28 + b[0x27] as usize), (0x75, 0x32), "jne to the second load");
        for at in [0x28, 0x32] {
            assert_eq!(b[at..at + 4], [0xc5, 0xfa, 0x10, 0x05], "vmovss xmm0, [rip+d]");
        }
        for mode in [FsrMode::Native, FsrMode::Quality, FsrMode::Balanced, FsrMode::Performance] {
            let c = fsr_code(mode);
            assert_eq!(c.len(), b.len());
            assert_eq!(c[0x1a..0x1f], [0xb8, mode.mode(), 0, 0, 0]);
            assert_eq!(c[0x1f..0x26], [0x41, 0x89, 0x86, 0x90, 0, 0, 0]);
            assert_eq!((c[0x26], 0x28 + c[0x27] as usize), (0xeb, 0x32), "jmp to the second load");
            let changed: Vec<usize> = (0..c.len()).filter(|&i| c[i] != b[i]).collect();
            if mode == FsrMode::Quality {
                // The second load reads the title's own 2/3.
                assert!(changed.iter().all(|&i| (0x1a..0x28).contains(&i)), "{changed:?}");
            } else {
                assert!(changed.iter().all(|&i| (0x1a..0x30).contains(&i) || (0x36..0x3a).contains(&i)), "{changed:?}");
                let disp = i32::from_le_bytes(c[0x36..0x3a].try_into().unwrap());
                let from = (0x3a + disp) as usize;
                assert_eq!(from, 0x2c);
                assert_eq!(f32::from_le_bytes(c[from..from + 4].try_into().unwrap()), mode.render_scale());
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn a_site_is_written_only_over_its_bytes() {
        use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READ, VirtualAlloc, VirtualFree};
        // SAFETY: fresh memory of our own, read-only to code as the image's is.
        unsafe {
            let place = VirtualAlloc(std::ptr::null(), 0x1000, MEM_COMMIT | MEM_RESERVE, 0x40) as *mut u8;
            assert!(!place.is_null());
            let site = Site { at: 0x100, what: "test", bytes: POOL_CHECK.bytes };
            std::ptr::copy_nonoverlapping(site.bytes.as_ptr(), place.add(0x100), site.bytes.len());
            let mut old = 0;
            windows_sys::Win32::System::Memory::VirtualProtect(place.cast(), 0x1000, PAGE_EXECUTE_READ, &mut old);
            assert_eq!(write(place as usize, 0x1000, &site, &pool_check_code()), Patched::Done);
            assert_eq!(*place.add(0x106), 0xeb);
            // Already changed: its bytes differ now, nothing is written again.
            assert_eq!(write(place as usize, 0x1000, &site, &pool_check_code()), Patched::Differs);
            let far = Site { at: 0xffa, what: "test", bytes: POOL_CHECK.bytes };
            assert!(matches!(write(place as usize, 0x1000, &far, &pool_check_code()), Patched::Failed(_)));
            VirtualFree(place.cast(), 0, MEM_RELEASE);
        }
    }
}
