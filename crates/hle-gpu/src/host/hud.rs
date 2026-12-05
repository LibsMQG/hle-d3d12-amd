//! The resource counter on the picture, in every build: the frames a
//! second, a frame's time and the 1 % low, how busy the card was and its
//! memory, the processor and the program's memory, in a corner of what is
//! shown. F3 shows and hides it while one of our windows has the focus, and
//! the next run starts as this one left it (`%LOCALAPPDATA%\hle\hud.txt`).
//!
//! - `HLE_HUD`: not set, as the last run left it (shown the first time);
//!   `1` shown at the start; `hidden` hidden at the start; `0` never, and F3
//!   then does nothing (but for the diagnostics panel, `HLE_PANEL`, which it
//!   shows and hides with the counter).
//! - `HLE_HUD_CORNER`: `top-left` (the default), `top-right`, `bottom-left`
//!   or `bottom-right`.
//! - `HLE_HUD_SIZE`: a factor on its size, 0.5 to 3 (1 by default; the size
//!   also follows the picture's height, 1 at 1080 lines).
//! - `HLE_HUD_GRAPH=0`: without the graph of the latest frames' times.
//! - `HLE_HUD_CARD=0`: the text alone over the picture, without the dark
//!   card behind it.
//!
//! The numbers change twice a second. Then GDI draws the text into a small
//! picture of ours on the presenting thread ([`picture`]), the picture goes
//! to the card through one of four upload buffers, and a draw of its own
//! blends it onto the swap chain's buffer. Hidden, a frame costs a look at a
//! flag and at a key.
//!
//! Where the numbers come from: the card's share is the time it had work of
//! ours queued, from the card's clock (`CARD_CLOCK_US`), and its time a frame
//! that share of the frame; the card's memory is what the system's budget
//! query says (`QueryVideoMemoryInfo`, the card's own memory); the processor
//! is the whole PC's and this program's share of all its logical processors
//! (`GetSystemTimes`, `GetProcessTimes`); the program's memory is what of it
//! is in physical memory (the working set), and the PC's the share of its
//! RAM in use. With frame generation the large number is the frames shown a
//! second, the title's and the generated ones, and the counter is part of
//! the picture generated frames are made from.

mod picture;

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Direct3D::D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST;
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::ID3DBlob;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{PCSTR, s};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F3};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use super::{Host, HostList, transition};
use picture::{Numbers, Painter, Picture};

/// How often the numbers change.
const EVERY: Duration = Duration::from_millis(500);
/// The latest frame times kept, for the 1 % low and the graph.
const KEPT: usize = 1200;
/// The picture goes to the card through these in turn: the card reads the
/// others, written a second and more ago.
const UPLOADS: usize = 4;

/// How a run starts, by `HLE_HUD`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Start {
    /// As the last run left it; shown the first time.
    Remembered,
    Shown,
    Hidden,
    /// Never drawn; F3 does nothing for it.
    Never,
}

fn start_of(value: Option<&str>) -> Start {
    let Some(value) = value.map(|v| v.trim().to_ascii_lowercase()).filter(|v| !v.is_empty()) else {
        return Start::Remembered;
    };
    match value.as_str() {
        "0" | "off" | "no" | "false" | "never" => Start::Never,
        "hidden" | "hide" => Start::Hidden,
        _ => Start::Shown,
    }
}

fn start() -> Start {
    static START: OnceLock<Start> = OnceLock::new();
    *START.get_or_init(|| start_of(std::env::var("HLE_HUD").ok().as_deref()))
}

/// Whether the counter is drawn while shown (`HLE_HUD` is not `0`).
fn counter_on() -> bool {
    start() != Start::Never
}

/// The diagnostics panel was asked for (`HLE_PANEL`): F3 shows and hides it
/// together with the counter.
#[cfg(feature = "diagnostics")]
fn panel_asked() -> bool {
    super::panel::asked()
}

#[cfg(not(feature = "diagnostics"))]
fn panel_asked() -> bool {
    false
}

/// Where F3's choice is kept for the next run.
fn remembered_file() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("hle").join("hud.txt"))
}

/// What a run left in that file (`shown=1` or `shown=0`), if anything.
fn remembered_in(text: &str) -> Option<bool> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        (key.trim() == "shown").then(|| value.trim() != "0")
    })
}

fn remember(shown: bool) {
    let Some(path) = remembered_file() else { return };
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    if let Err(e) = std::fs::write(&path, if shown { "shown=1\n" } else { "shown=0\n" }) {
        tracing::warn!(error = %e, path = %path.display(), "resource counter: F3's choice could not be kept for the next run");
    }
}

/// Whether a run starts with it shown. The diagnostics panel, asked for,
/// starts shown whatever the counter's choice.
fn shown_at_start(start: Start, remembered: Option<bool>, panel: bool) -> bool {
    panel
        || match start {
            Start::Shown => true,
            Start::Hidden | Start::Never => false,
            Start::Remembered => remembered.unwrap_or(true),
        }
}

fn state() -> &'static AtomicBool {
    static SHOWN: OnceLock<AtomicBool> = OnceLock::new();
    SHOWN.get_or_init(|| {
        let remembered = if start() == Start::Remembered {
            remembered_file().and_then(|path| std::fs::read_to_string(path).ok()).and_then(|text| remembered_in(&text))
        } else {
            None
        };
        AtomicBool::new(shown_at_start(start(), remembered, panel_asked()))
    })
}

/// Whether F3 has it shown now (the counter, and the diagnostics panel
/// where it was asked for).
pub(super) fn shown() -> bool {
    state().load(Ordering::Relaxed)
}

/// F3 went down since the last look, with one of our windows in front.
fn pressed() -> bool {
    static DOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: a plain query.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_F3)) } < 0;
    if DOWN.swap(down, Ordering::Relaxed) || !down {
        return false;
    }
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// The corner it is drawn in.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

fn corner_of(value: Option<&str>) -> Corner {
    let value = value.unwrap_or("").trim().to_ascii_lowercase().replace(['_', ' '], "-");
    match value.as_str() {
        "top-right" | "right-top" => Corner::TopRight,
        "bottom-left" | "left-bottom" => Corner::BottomLeft,
        "bottom-right" | "right-bottom" => Corner::BottomRight,
        _ => Corner::TopLeft,
    }
}

fn size_of_value(value: Option<&str>) -> f32 {
    value
        .and_then(|v| v.trim().parse::<f32>().ok())
        .filter(|v| v.is_finite() && *v > 0.0)
        .map_or(1.0, |v| v.clamp(0.5, 3.0))
}

/// How it looks: `HLE_HUD_CORNER`, `HLE_HUD_SIZE`, `HLE_HUD_GRAPH`,
/// `HLE_HUD_CARD`.
#[derive(Clone, Copy, Debug)]
struct Look {
    corner: Corner,
    size: f32,
    graph: bool,
    card: bool,
}

fn look() -> Look {
    static LOOK: OnceLock<Look> = OnceLock::new();
    *LOOK.get_or_init(|| {
        let var = |name: &str| std::env::var(name).ok();
        let on = |name: &str| var(name).is_none_or(|v| v.trim() != "0");
        Look {
            corner: corner_of(var("HLE_HUD_CORNER").as_deref()),
            size: size_of_value(var("HLE_HUD_SIZE").as_deref()),
            graph: on("HLE_HUD_GRAPH"),
            card: on("HLE_HUD_CARD"),
        }
    })
}

/// Pixels to one of the counter's for a picture that high, in steps of an
/// eighth (a picture's size changes once or twice in a run).
fn scale(height: u32, size: f32) -> f32 {
    ((height as f32 / 1080.0 * size).clamp(0.6, 4.0) * 8.0).round() / 8.0
}

/// The 1 % low: the frames a second of the frame time that 99 % of `times`
/// (milliseconds) are at or under.
fn one_percent_low(times: impl Iterator<Item = f32>) -> Option<f64> {
    let mut times: Vec<f32> = times.filter(|t| t.is_finite() && *t > 0.0).collect();
    if times.len() < 10 {
        return None;
    }
    times.sort_by(f32::total_cmp);
    let at = ((times.len() as f64 * 0.99).ceil() as usize).clamp(1, times.len()) - 1;
    Some(1e3 / f64::from(times[at]))
}

/// The processors' clocks: the whole PC's idle, kernel (idle included) and
/// user time, and this program's kernel and user time, in 100 ns.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct CpuTimes {
    idle: u64,
    kernel: u64,
    user: u64,
    ours: u64,
}

fn cpu_times() -> Option<CpuTimes> {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};
    let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut idle, mut kernel, mut user) = (zero, zero, zero);
    let (mut made, mut ended, mut our_kernel, mut our_user) = (zero, zero, zero, zero);
    // SAFETY: plain queries that fill our structures.
    let ok = unsafe {
        GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0
            && GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut our_kernel, &mut our_user) != 0
    };
    let n = |t: FILETIME| (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime);
    ok.then(|| CpuTimes { idle: n(idle), kernel: n(kernel), user: n(user), ours: n(our_kernel) + n(our_user) })
}

/// Between two looks `wall` apart: the share of the PC's processors in use,
/// and this program's share of all of them, in percent.
fn cpu_shares(before: CpuTimes, now: CpuTimes, wall: Duration, processors: u32) -> (f64, f64) {
    let all = (now.kernel + now.user).saturating_sub(before.kernel + before.user) as f64;
    let idle = now.idle.saturating_sub(before.idle) as f64;
    let pc = if all > 0.0 { (100.0 * (1.0 - idle / all)).clamp(0.0, 100.0) } else { 0.0 };
    let ticks = wall.as_secs_f64() * 1e7 * f64::from(processors.max(1));
    let ours = if ticks > 0.0 {
        (100.0 * now.ours.saturating_sub(before.ours) as f64 / ticks).clamp(0.0, 100.0)
    } else {
        0.0
    };
    (pc, ours)
}

/// The PC's logical processors, in all groups.
fn processors() -> u32 {
    use windows_sys::Win32::System::Threading::{ALL_PROCESSOR_GROUPS, GetActiveProcessorCount};
    static N: OnceLock<u32> = OnceLock::new();
    // SAFETY: a plain query.
    *N.get_or_init(|| unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) }.max(1))
}

/// This program's memory in physical memory (its working set), in bytes.
fn working_set() -> u64 {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS { cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32, ..Default::default() };
    // SAFETY: our own process and a sized structure.
    if unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) } == 0 {
        return 0;
    }
    c.WorkingSetSize as u64
}

/// The share of the PC's physical memory in use, in percent.
fn memory_load() -> u32 {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return 0;
    }
    m.dwMemoryLoad
}

/// What the counters said when the numbers last changed.
struct Mark {
    at: Instant,
    generated: u64,
    card_idle_us: u64,
    cpu: Option<CpuTimes>,
}

impl Mark {
    fn now() -> Mark {
        Mark {
            at: Instant::now(),
            generated: crate::framegen::generated_total(),
            card_idle_us: super::card_idle_total_us(),
            cpu: cpu_times(),
        }
    }
}

/// The resource counter of a presenter.
pub(super) struct Hud {
    mark: Option<Mark>,
    /// Frames presented since the mark.
    frames: u32,
    /// The latest presents' intervals (ms), oldest first, and the last
    /// present.
    times: VecDeque<f32>,
    last: Option<Instant>,
    numbers: Option<Numbers>,
    /// The numbers changed since the picture was drawn.
    changed: bool,
    painter: Option<Painter>,
    card: Option<Card>,
    /// Something could not be made: not tried again this run.
    failed: bool,
    /// Pictures drawn and what they took, for the log.
    drawn: u32,
    cost: Duration,
}

impl Hud {
    pub(super) fn new() -> Hud {
        Hud {
            mark: None,
            frames: 0,
            times: VecDeque::with_capacity(KEPT),
            last: None,
            numbers: None,
            changed: false,
            painter: None,
            card: None,
            failed: false,
            drawn: 0,
            cost: Duration::ZERO,
        }
    }

    fn fail(&mut self, what: &str) {
        self.failed = true;
        tracing::warn!("resource counter: {what}; not drawn this run");
    }

    /// A frame was presented: F3, and twice a second the numbers.
    pub(super) fn frame(&mut self, host: &Host) {
        if (counter_on() || panel_asked()) && pressed() {
            let shown = !state().fetch_xor(true, Ordering::Relaxed);
            if counter_on() {
                remember(shown);
            }
            tracing::info!(shown, "resource counter (F3)");
        }
        if !counter_on() || !shown() || self.failed {
            (self.mark, self.last, self.frames) = (None, None, 0);
            self.times.clear();
            return;
        }
        let now = Instant::now();
        if let Some(last) = self.last.replace(now) {
            if self.times.len() == KEPT {
                self.times.pop_front();
            }
            self.times.push_back((now - last).as_secs_f32() * 1e3);
        }
        let Some(mark) = &self.mark else {
            self.mark = Some(Mark::now());
            self.frames = 0;
            return;
        };
        self.frames += 1;
        let elapsed = now - mark.at;
        if elapsed < EVERY {
            return;
        }
        let next = Mark::now();
        let secs = elapsed.as_secs_f64();
        let frames = f64::from(self.frames);
        let generated = next.generated.saturating_sub(mark.generated) as f64 / secs;
        let idle_ms = (next.card_idle_us.saturating_sub(mark.card_idle_us) as f64 / 1e3).min(secs * 1e3);
        let cpu = match (mark.cpu, next.cpu) {
            (Some(before), Some(after)) => Some(cpu_shares(before, after, elapsed, processors())),
            _ => None,
        };
        let graph = self.times.len().min(picture::GRAPH_MOST);
        self.numbers = Some(Numbers {
            fps: frames / secs,
            shown_fps: frames / secs + generated,
            generated: generated > 0.0,
            frame_ms: secs * 1e3 / frames,
            low_fps: one_percent_low(self.times.iter().copied()),
            card_busy: (100.0 * (1.0 - idle_ms / (secs * 1e3))).clamp(0.0, 100.0),
            card_ms: (secs * 1e3 - idle_ms).max(0.0) / frames,
            vram: host.video_memory().map(|m| (m[1], m[0])),
            cpu,
            ram: working_set(),
            ram_load: memory_load(),
            making: crate::pipeline::making(),
            times: self.times.iter().skip(self.times.len() - graph).copied().collect(),
        });
        self.changed = true;
        self.mark = Some(next);
        self.frames = 0;
    }

    /// Records the counter onto `back`, a buffer of the swap chain of that
    /// size and format in the state to be copied into, which it leaves in
    /// that state; `below`: pixels at the top the diagnostics panel takes.
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        below: u32,
    ) {
        if !counter_on() || !shown() || self.failed || self.numbers.is_none() {
            return;
        }
        let look = look();
        let scale = scale(height, look.size);
        if self.painter.as_ref().is_none_or(|p| p.scale() != scale) {
            self.painter = None;
            match Painter::new(scale, look.graph) {
                Some(painter) => self.painter = Some(painter),
                None => return self.fail("GDI could not make its fonts or its picture"),
            }
            self.changed = true;
        }
        let Some(painter) = self.painter.as_mut() else { return };
        let size = painter.size();
        if self.card.as_ref().is_none_or(|c| (c.size, c.format) != (size, format)) {
            // (What the card may still read stays alive: the lists keep it.)
            self.card = None;
            match Card::new(host, size, format) {
                Ok(card) => self.card = Some(card),
                Err(e) => return self.fail(&format!("its draw could not be made ({e})")),
            }
            self.changed = true;
        }
        let Some(card) = self.card.as_mut() else { return };
        if std::mem::take(&mut self.changed)
            && let Some(numbers) = &self.numbers
        {
            let began = Instant::now();
            let picture = painter.paint(numbers, look.card);
            card.write(&picture);
            self.cost += began.elapsed();
            self.drawn += 1;
            if self.drawn == 1 || (self.drawn.is_power_of_two() && self.drawn >= 64) {
                tracing::info!(
                    width = picture.width,
                    height = picture.height,
                    pictures = self.drawn,
                    us_each = self.cost.as_secs_f64() * 1e6 / f64::from(self.drawn),
                    "resource counter: drawn (F3 shows and hides it)"
                );
            }
        }
        card.record(host, list, back, (width, height), look.corner, below);
    }
}

/// The source of the draw that blends the picture onto the swap chain's
/// buffer: a triangle over the viewport (the picture's place), each pixel
/// the picture's texel there, premultiplied. `ps_linear` is for a 16-bit
/// float buffer, whose values are linear: the picture's colours are sRGB.
const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=2, b0), DescriptorTable(SRV(t0), visibility=SHADER_VISIBILITY_PIXEL)"
cbuffer Place : register(b0) { float2 corner; };
Texture2D<float4> counter : register(t0);
[RootSignature(RS)]
float4 vs(uint id : SV_VertexID) : SV_Position {
    float2 uv = float2((id << 1) & 2, id & 2);
    return float4(uv * float2(2, -2) + float2(-1, 1), 0, 1);
}
[RootSignature(RS)]
float4 ps(float4 at : SV_Position) : SV_Target {
    return counter.Load(int3(int2(at.xy - corner), 0));
}
[RootSignature(RS)]
float4 ps_linear(float4 at : SV_Position) : SV_Target {
    float4 c = counter.Load(int3(int2(at.xy - corner), 0));
    float3 straight = c.a > 0 ? c.rgb / c.a : float3(0, 0, 0);
    return float4(pow(straight, 2.2) * c.a, c.a);
}
"#;

/// The draw's compiled code: the vertex shader, and the pixel shaders for
/// the plain and the 16-bit float buffers.
fn code() -> Option<&'static [Vec<u8>; 3]> {
    static CODE: OnceLock<Option<[Vec<u8>; 3]>> = OnceLock::new();
    CODE.get_or_init(|| {
        let compile = |entry: PCSTR, target: PCSTR| -> Option<Vec<u8>> {
            let mut code: Option<ID3DBlob> = None;
            let mut errors: Option<ID3DBlob> = None;
            // SAFETY: the source and names live through the call; the out
            // pointers are ours.
            let made = unsafe {
                D3DCompile(
                    SOURCE.as_ptr().cast(),
                    SOURCE.len(),
                    s!("hud"),
                    None,
                    None,
                    entry,
                    target,
                    0,
                    0,
                    &mut code,
                    Some(&mut errors),
                )
            };
            if let Err(e) = made {
                // SAFETY: the compiler's message, bytes it owns.
                let said = errors.map(|b| unsafe {
                    String::from_utf8_lossy(std::slice::from_raw_parts(b.GetBufferPointer().cast::<u8>(), b.GetBufferSize()))
                        .into_owned()
                });
                tracing::warn!(error = %e, said = ?said, "resource counter: its shader did not compile");
                return None;
            }
            let code = code?;
            // SAFETY: the blob's own bytes, copied while it lives.
            Some(unsafe { std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize()) }.to_vec())
        };
        Some([
            compile(s!("vs"), s!("vs_5_1"))?,
            compile(s!("ps"), s!("ps_5_1"))?,
            compile(s!("ps_linear"), s!("ps_5_1"))?,
        ])
    })
    .as_ref()
}

/// The card's side: the picture's texture, the upload buffers it comes
/// through, its view and the draw for one format of swap chain.
struct Card {
    size: (u32, u32),
    format: DXGI_FORMAT,
    pitch: u32,
    texture: ID3D12Resource,
    uploads: Vec<(ID3D12Resource, *mut u8)>,
    /// The upload written last, if it has not gone to the texture yet.
    fresh: Option<usize>,
    turn: usize,
    /// Rows of the texture the last picture fills; 0: none yet.
    used: u32,
    /// The texture holds a picture (and is readable by the draw).
    ready: bool,
    views: ID3D12DescriptorHeap,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
}

// SAFETY: free-threaded resources, and the upload memory only written under
// the presenter's lock.
unsafe impl Send for Card {}

impl Card {
    fn new(host: &Host, (width, height): (u32, u32), format: DXGI_FORMAT) -> windows::core::Result<Card> {
        let [vs, ps, ps_linear] = code().ok_or_else(windows::core::Error::empty)?;
        let ps = if format == DXGI_FORMAT_R16G16B16A16_FLOAT { ps_linear } else { ps };
        let device = &host.device;
        let pitch = (width * 4).next_multiple_of(D3D12_TEXTURE_DATA_PITCH_ALIGNMENT);
        let bytes = u64::from(pitch) * u64::from(height);
        let uploads = (0..UPLOADS)
            .map(|_| host.upload_buffer(bytes))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(windows::core::Error::empty)?;
        // SAFETY: plain creations on our device with descriptions of ours;
        // the shaders' bytes live through the calls.
        unsafe {
            let root: ID3D12RootSignature = device.CreateRootSignature(0, vs)?;
            let code = |b: &Vec<u8>| D3D12_SHADER_BYTECODE { pShaderBytecode: b.as_ptr().cast(), BytecodeLength: b.len() };
            let mut desc = D3D12_GRAPHICS_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                VS: code(vs),
                PS: code(ps),
                SampleMask: u32::MAX,
                RasterizerState: D3D12_RASTERIZER_DESC {
                    FillMode: D3D12_FILL_MODE_SOLID,
                    CullMode: D3D12_CULL_MODE_NONE,
                    ..Default::default()
                },
                PrimitiveTopologyType: D3D12_PRIMITIVE_TOPOLOGY_TYPE_TRIANGLE,
                NumRenderTargets: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                ..Default::default()
            };
            desc.RTVFormats[0] = format;
            // Premultiplied over what is there; the buffer's own alpha kept.
            desc.BlendState.RenderTarget[0] = D3D12_RENDER_TARGET_BLEND_DESC {
                BlendEnable: true.into(),
                LogicOpEnable: false.into(),
                SrcBlend: D3D12_BLEND_ONE,
                DestBlend: D3D12_BLEND_INV_SRC_ALPHA,
                BlendOp: D3D12_BLEND_OP_ADD,
                SrcBlendAlpha: D3D12_BLEND_ZERO,
                DestBlendAlpha: D3D12_BLEND_ONE,
                BlendOpAlpha: D3D12_BLEND_OP_ADD,
                LogicOp: D3D12_LOGIC_OP_NOOP,
                RenderTargetWriteMask: D3D12_COLOR_WRITE_ENABLE_ALL.0 as u8,
            };
            let pipeline: ID3D12PipelineState = device.CreateGraphicsPipelineState(&desc)?;
            let mut texture: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(
                &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                D3D12_HEAP_FLAG_NONE,
                &D3D12_RESOURCE_DESC {
                    Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                    Width: u64::from(width),
                    Height: height,
                    DepthOrArraySize: 1,
                    MipLevels: 1,
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    ..Default::default()
                },
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut texture,
            )?;
            let texture = texture.ok_or_else(windows::core::Error::empty)?;
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 1,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            device.CreateShaderResourceView(
                Some(&texture),
                Some(&D3D12_SHADER_RESOURCE_VIEW_DESC {
                    Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                    ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                    Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                    Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                        Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() },
                    },
                }),
                views.GetCPUDescriptorHandleForHeapStart(),
            );
            Ok(Card {
                size: (width, height),
                format,
                pitch,
                texture,
                uploads,
                fresh: None,
                turn: 0,
                used: 0,
                ready: false,
                views,
                root,
                pipeline,
            })
        }
    }

    /// Puts `picture` into the next upload buffer.
    fn write(&mut self, picture: &Picture) {
        let (width, height) = (picture.width.min(self.size.0), picture.height.min(self.size.1));
        self.turn = (self.turn + 1) % UPLOADS;
        let to = self.uploads[self.turn].1;
        let row = (width * 4) as usize;
        for y in 0..height as usize {
            let from = &picture.pixels[y * (picture.width * 4) as usize..][..row];
            // SAFETY: a mapped upload buffer of `pitch` bytes a row and the
            // texture's rows, which the card read a second or more ago.
            unsafe { std::ptr::copy_nonoverlapping(from.as_ptr(), to.add(y * self.pitch as usize), row) };
        }
        self.fresh = Some(self.turn);
        self.used = height;
    }

    /// Records the picture's way to the texture, if new, and the draw onto
    /// `back` (in the state to be copied into, as it is left).
    fn record(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        corner: Corner,
        below: u32,
    ) {
        let (w, h) = (self.size.0, self.used);
        let margin = (height / 90).max(4);
        if h == 0 || (!self.ready && self.fresh.is_none()) || w + 2 * margin > width || h + 2 * margin > height {
            return;
        }
        let x = match corner {
            Corner::TopLeft | Corner::BottomLeft => margin,
            Corner::TopRight | Corner::BottomRight => width - w - margin,
        };
        let y = match corner {
            Corner::TopLeft => (margin + below).min(height - h - margin),
            Corner::TopRight => margin,
            Corner::BottomLeft | Corner::BottomRight => height - h - margin,
        };
        // Not the title's: the frame recorder leaves it out.
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        let cmds = &list.list;
        // SAFETY: an open list; live resources of ours, kept by the list
        // until it has run; the picture lies within the buffer.
        unsafe {
            if let Some(turn) = self.fresh.take() {
                if self.ready {
                    cmds.ResourceBarrier(&[transition(
                        &self.texture,
                        D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE,
                        D3D12_RESOURCE_STATE_COPY_DEST,
                    )]);
                }
                let (upload, _) = &self.uploads[turn];
                let to = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(&self.texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                };
                let from = D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(upload),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 {
                        PlacedFootprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                            Offset: 0,
                            Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                                Format: DXGI_FORMAT_R8G8B8A8_UNORM,
                                Width: self.size.0,
                                Height: self.size.1,
                                Depth: 1,
                                RowPitch: self.pitch,
                            },
                        },
                    },
                };
                cmds.CopyTextureRegion(&to, 0, 0, 0, &from, None);
                list.keep(upload);
                self.ready = true;
                cmds.ResourceBarrier(&[
                    transition(&self.texture, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_PIXEL_SHADER_RESOURCE),
                    transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET),
                ]);
            } else {
                cmds.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
            }
            list.keep(&self.texture);
            list.keep(&self.views);
            list.keep(&self.root);
            list.keep(&self.pipeline);
            let rtv = host.rtv(Some(back), None);
            cmds.OMSetRenderTargets(1, Some(&rtv), false, None);
            cmds.SetDescriptorHeaps(&[Some(self.views.clone())]);
            cmds.SetGraphicsRootSignature(&self.root);
            cmds.SetPipelineState(&self.pipeline);
            let place = [x as f32, y as f32];
            cmds.SetGraphicsRoot32BitConstants(0, 2, place.as_ptr().cast(), 0);
            cmds.SetGraphicsRootDescriptorTable(1, self.views.GetGPUDescriptorHandleForHeapStart());
            cmds.IASetPrimitiveTopology(D3D_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            cmds.RSSetViewports(&[D3D12_VIEWPORT {
                TopLeftX: x as f32,
                TopLeftY: y as f32,
                Width: w as f32,
                Height: h as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }]);
            cmds.RSSetScissorRects(&[RECT {
                left: x as i32,
                top: y as i32,
                right: (x + w) as i32,
                bottom: (y + h) as i32,
            }]);
            cmds.DrawInstanced(3, 1, 0, 0);
            cmds.ResourceBarrier(&[transition(back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_switch_says_how_a_run_starts() {
        assert_eq!(start_of(None), Start::Remembered);
        assert_eq!(start_of(Some(" ")), Start::Remembered);
        assert_eq!(start_of(Some("1")), Start::Shown);
        assert_eq!(start_of(Some("on")), Start::Shown);
        assert_eq!(start_of(Some("Hidden")), Start::Hidden);
        assert_eq!(start_of(Some("0")), Start::Never);
        assert_eq!(start_of(Some("off")), Start::Never);
    }

    #[test]
    fn a_run_starts_as_the_last_one_left_it_unless_told() {
        assert!(shown_at_start(Start::Remembered, None, false), "shown the first time");
        assert!(!shown_at_start(Start::Remembered, Some(false), false));
        assert!(shown_at_start(Start::Remembered, Some(true), false));
        assert!(shown_at_start(Start::Shown, Some(false), false));
        assert!(!shown_at_start(Start::Hidden, Some(true), false));
        assert!(!shown_at_start(Start::Never, Some(true), false));
        // The diagnostics panel asked for starts shown.
        assert!(shown_at_start(Start::Hidden, Some(false), true));
        assert_eq!(remembered_in("shown=0\n"), Some(false));
        assert_eq!(remembered_in("other=1\nshown=1\n"), Some(true));
        assert_eq!(remembered_in("nothing"), None);
    }

    #[test]
    fn corners_and_sizes_are_read_loosely() {
        assert_eq!(corner_of(None), Corner::TopLeft);
        assert_eq!(corner_of(Some("TOP_RIGHT")), Corner::TopRight);
        assert_eq!(corner_of(Some("bottom left")), Corner::BottomLeft);
        assert_eq!(corner_of(Some("bottom-right")), Corner::BottomRight);
        assert_eq!(corner_of(Some("middle")), Corner::TopLeft);
        assert_eq!(size_of_value(None), 1.0);
        assert_eq!(size_of_value(Some("1.5")), 1.5);
        assert_eq!(size_of_value(Some("9")), 3.0);
        assert_eq!(size_of_value(Some("0.1")), 0.5);
        assert_eq!(size_of_value(Some("-2")), 1.0);
        assert_eq!(size_of_value(Some("big")), 1.0);
        assert_eq!(scale(1080, 1.0), 1.0);
        assert_eq!(scale(2160, 1.0), 2.0);
        assert_eq!(scale(1440, 1.0), 1.375);
        assert_eq!(scale(720, 0.5), 0.625);
    }

    #[test]
    fn the_one_percent_low_is_the_slowest_hundredth() {
        assert_eq!(one_percent_low([20.0f32; 5].into_iter()), None, "too few frames");
        // 99 frames of 20 ms and one of 100 ms: the 99th percentile is 20 ms.
        let times = std::iter::repeat_n(20.0f32, 99).chain([100.0]);
        assert_eq!(one_percent_low(times), Some(50.0));
        // 2 of 100 at 100 ms: it is 100 ms, 10 frames a second.
        let times = std::iter::repeat_n(20.0f32, 98).chain([100.0, 100.0]);
        assert_eq!(one_percent_low(times), Some(10.0));
        // Not finite or not positive times are left out.
        let times = std::iter::repeat_n(25.0f32, 20).chain([f32::NAN, 0.0, -1.0]);
        assert_eq!(one_percent_low(times), Some(40.0));
    }

    #[test]
    fn the_processors_shares_come_from_their_clocks() {
        let before = CpuTimes { idle: 1_000, kernel: 3_000, user: 1_000, ours: 500 };
        // 4,000 of time on all processors, 1,000 of it idle: 75 % busy. Ours:
        // 1,000 of 100 ns over 1 ms on 1 processor (10,000 ticks): 10 %.
        let now = CpuTimes { idle: 2_000, kernel: 6_000, user: 2_000, ours: 1_500 };
        let (pc, ours) = cpu_shares(before, now, Duration::from_millis(1), 1);
        assert!((pc - 75.0).abs() < 1e-9, "{pc}");
        assert!((ours - 10.0).abs() < 1e-9, "{ours}");
        // A clock that went back reads as nothing.
        let (pc, ours) = cpu_shares(now, before, Duration::from_millis(1), 4);
        assert_eq!((pc, ours), (0.0, 0.0));
        assert!(processors() >= 1);
        assert!(memory_load() <= 100);
        assert!(working_set() > 0);
        assert!(cpu_times().is_some());
    }

    /// The draw on the card blends the picture over what is there, in its
    /// place, and leaves the rest alone.
    #[cfg(feature = "diagnostics")]
    #[test]
    fn the_counter_is_blended_onto_the_buffer() {
        let Some(host) = crate::host::host() else {
            eprintln!("skipping the counter's draw: no D3D12 device");
            return;
        };
        let format = DXGI_FORMAT_R8G8B8A8_UNORM;
        let (width, height) = (64u32, 48u32);
        let mut card = Card::new(host, (8, 4), format).expect("the counter's draw");
        // A picture of 8 x 2: opaque red, half-covering white (premultiplied
        // 128s over alpha 128), and nothing.
        let mut pixels = vec![0u8; 8 * 2 * 4];
        pixels[..4].copy_from_slice(&[255, 0, 0, 255]);
        pixels[4..8].copy_from_slice(&[128, 128, 128, 128]);
        card.write(&Picture { width: 8, height: 2, pixels });
        let list = host.new_list().unwrap();
        let mut back = None;
        // SAFETY: plain creation of a texture and an open list of ours.
        unsafe {
            host.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &D3D12_RESOURCE_DESC {
                        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
                        Width: u64::from(width),
                        Height: height,
                        DepthOrArraySize: 1,
                        MipLevels: 1,
                        Format: format,
                        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                        Flags: D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET,
                        ..Default::default()
                    },
                    D3D12_RESOURCE_STATE_RENDER_TARGET,
                    None,
                    &mut back,
                )
                .unwrap();
        }
        let back: ID3D12Resource = back.unwrap();
        let cmds = &list.list;
        // SAFETY: an open list and live resources.
        unsafe {
            cmds.ClearRenderTargetView(host.rtv(Some(&back), None), &[0.0, 0.0, 1.0, 1.0], None);
            cmds.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_COPY_DEST)]);
        }
        // The margin is 4 at 48 lines: the picture at (4, 4) top left, at
        // (52, 4) top right.
        card.record(host, &list, &back, (width, height), Corner::TopRight, 0);
        // SAFETY: as above; the read-back buffer is mapped once the list ran.
        unsafe {
            cmds.ResourceBarrier(&[transition(&back, D3D12_RESOURCE_STATE_COPY_DEST, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            let (buffer, footprint) = crate::capture::read_back(&host.device, cmds, &back).unwrap();
            list.close();
            host.execute(&[&list]);
            host.device.GetDeviceRemovedReason().unwrap();
            let mut mapped = std::ptr::null_mut();
            buffer.Map(0, None, Some(&mut mapped)).unwrap();
            let start = mapped.cast::<u8>().add(footprint.Offset as usize);
            let pitch = footprint.Footprint.RowPitch as usize;
            let at = |x: usize, y: usize| -> [u8; 4] { std::slice::from_raw_parts(start.add(y * pitch + x * 4), 4).try_into().unwrap() };
            let (red, half, clear, outside, below_it) = (at(52, 4), at(53, 4), at(54, 4), at(51, 4), at(52, 6));
            buffer.Unmap(0, None);
            assert_eq!(red, [255, 0, 0, 255], "opaque red replaces the blue");
            for (got, want) in half.iter().zip([128u8, 128, 255, 255]) {
                assert!(got.abs_diff(want) <= 1, "half white over blue: {half:?}");
            }
            assert_eq!(clear, [0, 0, 255, 255], "nothing in the picture leaves the blue");
            assert_eq!(outside, [0, 0, 255, 255], "left of the picture untouched");
            assert_eq!(below_it, [0, 0, 255, 255], "below the rows used untouched");
        }
    }
}
