//! `amd_fidelityfx_loader_xbox.dll`: AMD FidelityFX's API, served by the
//! host's PC build of it on the host GPU when the user names a folder that
//! holds one (`fidelityfx_dir` in `hle.toml`, or
//! `HLE_FIDELITYFX_DIR`). Without it, or if it offers no upscaler for
//! the host GPU, this module stays out of the registry and the title's own
//! console DLLs run as before. The DLLs are AMD's and not part of this
//! repository (README.md, "AMD FidelityFX").
//!
//! Both builds have the same API (the FidelityFX API's headers, MIT): five
//! functions over chains of descriptions, each starting with a type id and
//! the next one's address; contexts are opaque pointers. The console-specific
//! parts are translated: the backend description names the console device
//! (type 0x0100_0002; on PC type 2 with the host device), and a dispatch
//! names the title's command list and resources (their host list and host
//! copies, in the states the title gives, see `hle_gpu::external`). The
//! rest passes through unchanged: sizes, flags, jitter, motion-vector scale,
//! camera values, the resource descriptions, the context. Only the upscaler:
//! other effects the title asks for are refused. Frame generation, which the
//! title never asks for, is made by us from the upscale's depth and motion
//! vectors with `HLE_FIDELITYFX_FRAMEGEN=1`
//! (`hle_gpu::external::frame_generation_inputs`).
//!
//! `HLE_FIDELITYFX_UPSCALER=<version>` (say `3.1` or `4.1`) picks the
//! upscaler of that version among the ones the DLL offers for the host GPU;
//! without it the DLL picks (its newest). The title picks FidelityFX over
//! its own upscaler only when asked (`HLE_FSR`,
//! `hle_loader::resolution`), and only while this module serves: else
//! it keeps its own upscaler, said so, in place of a picture that may stay
//! black. An upscaling that does
//! not run on the host is an error in the log (`failed`).
//!
//! The loading: the DLL by its full path in that folder, its own dependencies
//! from that folder and System32 only (never the current folder, the title's
//! or PATH); only if every DLL in that folder carries a valid Authenticode
//! signature whose signer is AMD (their dependencies are looked for there
//! first), the files held so that nobody can replace them until the load is
//! done (`hle_gpu::external::checked_folder`).
#![allow(non_snake_case)]
// Title code calls these through its import table.
#![allow(clippy::not_unsafe_ptr_arg_deref)]

use std::ffi::{CStr, c_char, c_void};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::OnceLock;

use hle_gpu::object::Object;
use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::core::Interface;

use crate::{HleModule, hle_export};

/// The PC build's upscaler, which has the five functions itself.
const DLL: &str = "amd_fidelityfx_upscaler_dx12.dll";

/// Who signs AMD's DLLs.
const SIGNER: &str = "Advanced Micro Devices";

// Return codes.
const OK: u32 = 0;
const UNKNOWN_TYPE: u32 = 2;
const NO_PROVIDER: u32 = 4;
const PARAMETER: u32 = 6;

// Description types.
const CREATE_UPSCALE: u64 = 0x1_0000;
const DISPATCH_UPSCALE: u64 = 0x1_0001;
const CONSOLE_BACKEND: u64 = 0x100_0002;
const HOST_BACKEND: u64 = 2;
const GET_VERSIONS: u64 = 4;
const OVERRIDE_VERSION: u64 = 5;
const GET_PROVIDER_VERSION: u64 = 6;
const MEMORY_USAGE_WITH_DEVICE: u64 = 0x1_0009;
/// An upscaler context's flag: motion vectors at the output's size.
const DISPLAY_RESOLUTION_MOTION_VECTORS: u32 = 1 << 1;

#[repr(C)]
#[derive(Clone, Copy)]
struct Header {
    kind: u64,
    next: *mut Header,
}

/// An upscaler context: flags, largest render and output sizes, a message
/// callback.
#[repr(C)]
#[derive(Clone, Copy)]
struct CreateUpscale {
    header: Header,
    flags: u32,
    max_render: [u32; 2],
    max_output: [u32; 2],
    message: usize,
}

/// The backend description: a device.
#[repr(C)]
struct Backend {
    header: Header,
    device: *mut c_void,
}

/// A provider to use in place of the one the DLL would pick, by id.
#[repr(C)]
struct OverrideVersion {
    header: Header,
    id: u64,
}

/// A resource, its description (type, format, sizes, mips, flags, usage)
/// and the state it is in.
#[repr(C)]
#[derive(Clone, Copy)]
struct Resource {
    resource: *mut c_void,
    description: [u32; 8],
    state: u32,
}

/// One upscaling: the command list, then colour, depth, motion vectors,
/// exposure, reactive mask, transparency mask and output; then jitter,
/// motion-vector scale, sizes, sharpening, frame time, pre-exposure, reset,
/// camera and flags, which pass through.
#[repr(C)]
#[derive(Clone, Copy)]
struct DispatchUpscale {
    header: Header,
    list: *mut c_void,
    resources: [Resource; 7],
    rest: [u32; 18],
}

// The FidelityFX API's upscale headers (SDK 2.4.0).
const _: () = {
    use std::mem::offset_of;

    assert!(size_of::<CreateUpscale>() == 0x30);
    assert!(size_of::<OverrideVersion>() == 0x18);
    assert!(size_of::<Resource>() == 0x30);
    assert!(size_of::<DispatchUpscale>() == 0x1b0);
    assert!(offset_of!(DispatchUpscale, list) == 0x10);
    assert!(offset_of!(DispatchUpscale, resources) == 0x18); // color
    assert!(offset_of!(DispatchUpscale, rest) == 0x168); // jitterOffset
};

/// The versions a backend offers: count in and out, ids, names.
#[repr(C)]
struct GetVersions {
    header: Header,
    create_kind: u64,
    device: *mut c_void,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const c_char,
}

#[repr(C)]
struct ProviderVersion {
    header: Header,
    id: u64,
    name: *const c_char,
}

type Create = unsafe extern "C" fn(*mut *mut c_void, *mut Header, *const c_void) -> u32;
type Destroy = unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> u32;
/// Configure, query and dispatch.
type Call = unsafe extern "C" fn(*mut *mut c_void, *mut Header) -> u32;

struct Host {
    create: Create,
    destroy: Destroy,
    configure: Call,
    query: Call,
    dispatch: Call,
    device: ID3D12Device,
    /// The provider asked for (`HLE_FIDELITYFX_UPSCALER`): its id.
    chosen: Option<u64>,
}

// SAFETY: D3D12 devices are free-threaded; the rest is code.
unsafe impl Send for Host {}
// SAFETY: as above.
unsafe impl Sync for Host {}

static HOST: OnceLock<Host> = OnceLock::new();

macro_rules! once {
    ($level:ident, $($arg:tt)*) => {{
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| tracing::$level!($($arg)*));
    }};
}

/// Serves the title's FidelityFX calls with the PC upscaler in `dir` if it
/// offers one for the host GPU; else the title's own DLLs run. Frame
/// generation (`HLE_FIDELITYFX_FRAMEGEN=1`) only with `upscaling`, the
/// title made to upscale with FidelityFX (`HLE_FSR`): its upscalings
/// feed it. Call once, before the import registry is first used: it holds
/// this module only when serving. Makes the host GPU (only with a folder
/// named).
pub fn use_host_dir(dir: Option<&Path>, upscaling: bool) {
    let Some(dir) = dir else {
        tracing::info!("no FidelityFX folder (fidelityfx_dir, HLE_FIDELITYFX_DIR): a title's own FidelityFX DLLs run");
        return;
    };
    if crate::registry::built() {
        tracing::warn!(folder = %dir.display(), "FidelityFX: asked for after the import table was made; the title's own DLLs run");
        return;
    }
    match load(dir) {
        Ok((host, versions)) => {
            tracing::info!(folder = %dir.display(), versions, "FidelityFX: the host's upscaler serves the title's");
            let _ = HOST.set(host);
            hle_gpu::external::enable_host_fidelityfx();
            if std::env::var_os("HLE_FIDELITYFX_FRAMEGEN").is_some_and(|v| v == "1") {
                if !upscaling {
                    tracing::warn!("FidelityFX frame generation needs the title to upscale with FidelityFX (HLE_FSR, -Fsr): off");
                    return;
                }
                match hle_gpu::external::use_frame_generation(dir) {
                    Ok(dll) => tracing::info!(dll, "FidelityFX: frame generation on the title's upscaled frames"),
                    Err(why) => tracing::warn!("FidelityFX frame generation: {why}; off"),
                }
            }
        }
        Err(why) => tracing::warn!(folder = %dir.display(), "FidelityFX: {why}; the title's own DLLs run"),
    }
}

/// Whether the host's FidelityFX serves the title's.
pub fn serving() -> bool {
    HOST.get().is_some()
}

fn load(dir: &Path) -> Result<(Host, String), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    // The search flags below want a full path.
    let path = std::path::absolute(dir.join(DLL)).map_err(|e| e.to_string())?;
    if !path.is_file() {
        return Err(format!("no {DLL} there"));
    }
    // Every DLL in that folder signed by AMD (its dependencies are looked
    // for there first), held unchanged until the load is done.
    let _held = hle_gpu::external::checked_folder(path.parent().unwrap_or(dir), SIGNER)?;
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // Its own folder and System32 only, never the current folder.
    let search = LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32;
    // SAFETY: a NUL-terminated path to the user's FidelityFX build.
    let module = unsafe { LoadLibraryExW(wide.as_ptr(), null_mut(), search) };
    if module.is_null() {
        return Err(format!("{DLL} did not load ({})", std::io::Error::last_os_error()));
    }
    let find = |name: &CStr| {
        // SAFETY: a loaded module and a NUL-terminated name.
        unsafe { GetProcAddress(module, name.as_ptr().cast()) }
            .map(|f| f as *const c_void)
            .ok_or_else(|| format!("{DLL} has no {}", name.to_string_lossy()))
    };
    let device = hle_gpu::external::host_device().ok_or("there is no host GPU")?;
    // SAFETY: the API's exports, with its signatures.
    let mut host = unsafe {
        Host {
            create: std::mem::transmute::<*const c_void, Create>(find(c"ffxCreateContext")?),
            destroy: std::mem::transmute::<*const c_void, Destroy>(find(c"ffxDestroyContext")?),
            configure: std::mem::transmute::<*const c_void, Call>(find(c"ffxConfigure")?),
            query: std::mem::transmute::<*const c_void, Call>(find(c"ffxQuery")?),
            dispatch: std::mem::transmute::<*const c_void, Call>(find(c"ffxDispatch")?),
            device,
            chosen: None,
        }
    };
    let offered = versions(&host)?;
    let names = offered.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>().join(", ");
    if let Ok(asked) = std::env::var("HLE_FIDELITYFX_UPSCALER") {
        match pick(&offered, &asked) {
            Some((id, name)) => {
                tracing::info!(asked, provider = name, "FidelityFX: the upscaler asked for (HLE_FIDELITYFX_UPSCALER)");
                host.chosen = Some(id);
            }
            None => tracing::warn!(asked, offered = names, "FidelityFX: no upscaler of the version asked for (HLE_FIDELITYFX_UPSCALER); the DLL picks"),
        }
    }
    Ok((host, names))
}

/// The upscaler versions the host DLL offers for the host GPU: ids and
/// names; an error if none.
fn versions(host: &Host) -> Result<Vec<(u64, String)>, String> {
    let mut count = 0u64;
    let mut query = GetVersions {
        header: Header { kind: GET_VERSIONS, next: null_mut() },
        create_kind: CREATE_UPSCALE,
        device: host.device.as_raw(),
        count: &mut count,
        ids: null_mut(),
        names: null_mut(),
    };
    // SAFETY: a version query naming the host device.
    let code = unsafe { (host.query)(null_mut(), &mut query.header) };
    if code != OK || !(1..=64).contains(&count) {
        return Err(format!("it offers no upscaler for the host GPU (code {code}, {count} versions)"));
    }
    let mut ids = vec![0u64; count as usize];
    let mut names = vec![null::<c_char>(); count as usize];
    query.ids = ids.as_mut_ptr();
    query.names = names.as_mut_ptr();
    // SAFETY: as above, with room for `count` ids and names.
    let code = unsafe { (host.query)(null_mut(), &mut query.header) };
    if code != OK {
        return Err(format!("its versions could not be read (code {code})"));
    }
    Ok(ids
        .into_iter()
        .zip(names)
        .take(count as usize)
        .filter(|(_, n)| !n.is_null())
        // SAFETY: NUL-terminated names the DLL keeps.
        .map(|(id, n)| (id, unsafe { CStr::from_ptr(n) }.to_string_lossy().into_owned()))
        .collect())
}

/// Of `offered` (id, name), the first whose name is `asked` or starts with
/// it and a dot (`3.1` picks `3.1.6`, not `3.10`).
fn pick<'a>(offered: &'a [(u64, String)], asked: &str) -> Option<(u64, &'a str)> {
    let asked = asked.trim();
    if asked.is_empty() {
        return None;
    }
    offered
        .iter()
        .find(|(_, name)| name == asked || name.strip_prefix(asked).is_some_and(|rest| rest.starts_with('.')))
        .map(|(id, name)| (*id, name.as_str()))
}

/// Puts the host backend after the title's upscaler description, in place
/// of the console's backend that follows it (where the title puts it);
/// anywhere else the console's is left for the host DLL to ignore, ours
/// coming first.
fn link(upscale: &mut CreateUpscale, backend: &mut Backend) {
    let after = upscale.header.next;
    // SAFETY: the title's chain.
    backend.header.next = match unsafe { after.as_ref() } {
        Some(h) if h.kind == CONSOLE_BACKEND => h.next,
        _ => after,
    };
    backend.header.kind = HOST_BACKEND;
    upscale.header.next = &raw mut backend.header;
}

/// A FidelityFX resource state as the host resource state it means (as the
/// PC backend reads it); `None` for generic read and indirect arguments,
/// which a host texture cannot be in.
fn host_state(state: u32) -> Option<u32> {
    Some(match state {
        0x1 | 0x80 => 0,  // common, present
        0x2 => 0x8,       // unordered access
        0x4 => 0x40,      // compute read
        0x8 => 0x80,      // pixel read
        0xc => 0xc0,      // both
        0x10 => 0x800,    // copy source
        0x20 => 0x400,    // copy destination
        0x100 => 0x4,     // render target
        0x200 => 0x10,    // depth write
        _ => return None, // generic read, indirect arguments
    })
}

extern "C" fn ffxCreateContext(context: *mut *mut c_void, desc: *mut Header, memory: *const c_void) -> u32 {
    let Some(host) = HOST.get() else {
        return NO_PROVIDER;
    };
    if context.is_null() || desc.is_null() {
        return PARAMETER;
    }
    // SAFETY: the title passes a chain of descriptions.
    let kind = unsafe { (*desc).kind };
    if kind != CREATE_UPSCALE {
        once!(warn, kind = format_args!("{kind:#x}"), "FidelityFX: only the upscaler runs on the host; another effect was refused");
        return NO_PROVIDER;
    }
    // SAFETY: an upscaler description, by its type.
    let mut chain = Chain::new(unsafe { desc.cast::<CreateUpscale>().read() }, host.device.as_raw(), host.chosen);
    // SAFETY: a PC chain in a box kept until the context is destroyed; the title's later
    // descriptions are the title's to keep.
    let code = unsafe { (host.create)(context, &raw mut chain.upscale.header, memory) };
    let upscale = chain.upscale;
    if code != OK {
        tracing::error!(code, render = ?upscale.max_render, output = ?upscale.max_output, flags = format_args!("{:#x}", upscale.flags), "FidelityFX: the host refused the title's upscaler");
        return code;
    }
    let mut version = ProviderVersion {
        header: Header { kind: GET_PROVIDER_VERSION, next: null_mut() },
        id: 0,
        name: null(),
    };
    // SAFETY: a provider query on the context just made.
    unsafe { (host.query)(context, &mut version.header) };
    // SAFETY: a NUL-terminated name the DLL keeps, if any.
    let name = (!version.name.is_null()).then(|| unsafe { CStr::from_ptr(version.name) }.to_string_lossy());
    tracing::info!(
        provider = name.as_deref().unwrap_or("?"),
        id = format_args!("{:#x}", version.id),
        render = ?upscale.max_render,
        output = ?upscale.max_output,
        flags = format_args!("{:#x}", upscale.flags),
        "FidelityFX: upscaler context on the host"
    );
    // SAFETY: a successful create wrote the context.
    let handle = unsafe { *context } as usize;
    contexts(|m| {
        m.insert(handle, Made { flags: upscale.flags, max_render: upscale.max_render, max_output: upscale.max_output, _chain: chain })
    });
    OK
}

/// The descriptions a context is created from: the title's upscaler
/// description, then our backend in place of the console's, then the
/// provider asked for, then the rest of the title's chain. Boxed and kept
/// until the context is destroyed (`Made`): the provider may keep pointers
/// into them past the create.
struct Chain {
    upscale: CreateUpscale,
    backend: Backend,
    chosen: OverrideVersion,
}

impl Chain {
    fn new(upscale: CreateUpscale, device: *mut c_void, chosen: Option<u64>) -> Box<Self> {
        let mut chain = Box::new(Self {
            upscale,
            backend: Backend { header: Header { kind: HOST_BACKEND, next: null_mut() }, device },
            chosen: OverrideVersion { header: Header { kind: OVERRIDE_VERSION, next: null_mut() }, id: 0 },
        });
        let c = &mut *chain;
        link(&mut c.upscale, &mut c.backend);
        if let Some(id) = chosen {
            c.chosen.id = id;
            // Through the pointer `link` put first in the chain: a write to the backend
            // itself after its address was taken would leave that pointer stale.
            let ours = c.upscale.header.next;
            // SAFETY: `link` made it point at `c.backend.header`, in the same box.
            unsafe {
                c.chosen.header.next = (*ours).next;
                (*ours).next = &raw mut c.chosen.header;
            }
        }
        chain
    }
}

/// What a live context was made with: its flags and largest sizes, to check
/// its upscalings against and for frame generation's, and its creation
/// chain, kept for the provider.
struct Made {
    flags: u32,
    max_render: [u32; 2],
    max_output: [u32; 2],
    _chain: Box<Chain>,
}

// SAFETY: the chain is not touched after the create; the pointers in it are
// the provider's to read (the host device, held by `Host`, and the title's
// later descriptions).
unsafe impl Send for Made {}

/// The live upscaler contexts, by the handle the provider gave.
fn contexts<R>(f: impl FnOnce(&mut std::collections::HashMap<usize, Made>) -> R) -> R {
    static MADE: std::sync::Mutex<Option<std::collections::HashMap<usize, Made>>> = std::sync::Mutex::new(None);
    f(MADE.lock().unwrap_or_else(|e| e.into_inner()).get_or_insert_default())
}

/// A context's flags and largest render and output sizes, if it is live.
fn made(handle: usize) -> Option<(u32, [u32; 2], [u32; 2])> {
    contexts(|m| m.get(&handle).map(|c| (c.flags, c.max_render, c.max_output)))
}

/// Whether `extent` is not empty and within `largest`.
fn fits(extent: [u32; 2], largest: [u32; 2]) -> bool {
    extent[0] != 0 && extent[1] != 0 && extent[0] <= largest[0] && extent[1] <= largest[1]
}

/// The output size an upscaling writes (its context's largest when it names
/// none), if its sizes are within what its context was made for and the
/// render size within the output: else the provider would read and write
/// past the textures it sized at creation.
fn dispatch_output(render: [u32; 2], output: [u32; 2], max_render: [u32; 2], max_output: [u32; 2]) -> Option<[u32; 2]> {
    let output = if output == [0, 0] { max_output } else { output };
    (fits(render, max_render) && fits(output, max_output) && fits(render, output)).then_some(output)
}

/// The smallest a resource of an upscaling must be, by its slot: the output,
/// and the motion vectors where its context has them at the output's size,
/// at the output size; the exposure any size; the others at the render size.
fn minimum_extent(slot: usize, flags: u32, render: [u32; 2], output: [u32; 2]) -> [u32; 2] {
    match slot {
        6 => output,
        2 if flags & DISPLAY_RESOLUTION_MOTION_VECTORS != 0 => output,
        3 => [1, 1],
        _ => render,
    }
}

/// The slots an upscaling cannot run without: colour, depth, motion vectors
/// and output.
const REQUIRED: [usize; 4] = [0, 1, 2, 6];

extern "C" fn ffxDestroyContext(context: *mut *mut c_void, memory: *const c_void) -> u32 {
    let Some(host) = HOST.get() else {
        return NO_PROVIDER;
    };
    // Lists still to translate and work in flight may name the context.
    hle_gpu::external::drain();
    // SAFETY: the title passes its context slot.
    let handle = if context.is_null() { 0 } else { (unsafe { *context }) as usize };
    // SAFETY: the title passes its context.
    let code = unsafe { (host.destroy)(context, memory) };
    if code == OK {
        // Its chain goes only now: the provider read it until here.
        contexts(|m| m.remove(&handle));
    }
    code
}

/// Settings (key-value pairs, debug messages) name nothing console-specific.
extern "C" fn ffxConfigure(context: *mut *mut c_void, desc: *mut Header) -> u32 {
    // SAFETY: the title passes its context and descriptions.
    HOST.get().map_or(NO_PROVIDER, |h| unsafe { (h.configure)(context, desc) })
}

extern "C" fn ffxQuery(context: *mut *mut c_void, desc: *mut Header) -> u32 {
    let Some(host) = HOST.get() else {
        return NO_PROVIDER;
    };
    if desc.is_null() {
        return PARAMETER;
    }
    // SAFETY: the title passes a description.
    let kind = unsafe { (*desc).kind };
    // These carry the console device.
    if kind == GET_VERSIONS || kind == MEMORY_USAGE_WITH_DEVICE {
        once!(warn, kind = format_args!("{kind:#x}"), "FidelityFX: a query naming a device was refused");
        return PARAMETER;
    }
    // SAFETY: as above.
    unsafe { (host.query)(context, desc) }
}

/// The order upscalings run in: the title's.
///
/// With `HLE_THIN=1` threads of ours translate several command lists at
/// once. A FidelityFX context is not to be used by two threads at a time,
/// and its history buffers want the frames in order. Each `ffxDispatch` of
/// the title takes a ticket; the thread that runs it waits until its ticket
/// is next. A ticket let go unrun (a recording abandoned) is passed over,
/// so nothing waits for it.
struct DispatchGate {
    next: std::sync::atomic::AtomicU64,
    state: std::sync::Mutex<GateState>,
    turn: std::sync::Condvar,
}

struct GateState {
    serving: u64,
    skipped: std::collections::BTreeSet<u64>,
}

impl GateState {
    fn advance(&mut self) {
        while self.skipped.remove(&self.serving) {
            self.serving += 1;
        }
    }
}

impl DispatchGate {
    const fn new() -> Self {
        Self {
            next: std::sync::atomic::AtomicU64::new(0),
            state: std::sync::Mutex::new(GateState { serving: 0, skipped: std::collections::BTreeSet::new() }),
            turn: std::sync::Condvar::new(),
        }
    }

    fn reserve(&'static self) -> Ticket {
        let id = self.next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        Ticket { gate: self, id, acquired: false }
    }
}

struct Ticket {
    gate: &'static DispatchGate,
    id: u64,
    acquired: bool,
}

impl Ticket {
    fn wait_turn(&mut self) {
        let mut s = self.gate.state.lock().unwrap_or_else(|e| e.into_inner());
        s.advance();
        while s.serving != self.id {
            s = self.gate.turn.wait(s).unwrap_or_else(|e| e.into_inner());
            s.advance();
        }
        self.acquired = true;
    }
}

impl Drop for Ticket {
    fn drop(&mut self) {
        let mut s = self.gate.state.lock().unwrap_or_else(|e| e.into_inner());
        if self.acquired {
            s.serving += 1;
        } else {
            s.skipped.insert(self.id);
        }
        s.advance();
        drop(s);
        self.gate.turn.notify_all();
    }
}

static DISPATCH_GATE: DispatchGate = DispatchGate::new();

/// A copied upscaling, run at once or, with `HLE_THIN=1`, in order on
/// the list of ours its title list is translated onto.
struct PendingDispatch {
    context: usize,
    dispatch: DispatchUpscale,
    flags: u32,
    /// The output size it writes, checked against its context (`dispatch_output`).
    output: [u32; 2],
}

// SAFETY: `context` is the opaque FidelityFX handle (kept alive past any
// submitted command list by `ffxDestroyContext`'s drain), and the resource
// pointers inside `dispatch` are title D3D12 objects that live until the
// list has run (as every object a thin recording names).
unsafe impl Send for PendingDispatch {}

/// Upscalings that did not run on the host. Each leaves the title's output
/// as it was (black, until one runs), so they are errors in the log: the
/// first, then every 300th, with what to do.
static FAILED: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn failed(why: &str) -> u32 {
    let n = FAILED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
    if n == 1 || n.is_multiple_of(300) {
        tracing::error!(
            failed = n,
            why,
            "FidelityFX: the host's upscaling did not run; the title's picture is left as it was (black at first). If it stays so, start without -Fsr (HLE_FSR)"
        );
    }
    PARAMETER
}

fn execute_dispatch(host: &Host, pending: PendingDispatch, list: *const Object, mut ticket: Ticket) -> u32 {
    ticket.wait_turn();
    let _hold = ticket;
    // Run later on a thin list: its context may be gone since.
    if made(pending.context).is_none() {
        once!(warn, "FidelityFX: an upscaling whose context was destroyed before it ran");
        return failed("its context was destroyed before it ran");
    }
    let mut dispatch = pending.dispatch;
    let render = [dispatch.rest[4], dispatch.rest[5]];
    // Depth and motion as the title names them, for frame generation.
    let title = dispatch;
    // Alive for the call (the list holds them too).
    let mut textures = Vec::new();
    for (slot, r) in dispatch.resources.iter_mut().enumerate().filter(|(_, r)| !r.resource.is_null()) {
        let wanted = host_state(r.state);
        let texture = wanted.and_then(|w| {
            hle_gpu::external::host_texture(list, r.resource.cast::<Object>(), w).filter(|&(_, state)| state == w)
        });
        let Some((texture, _)) = texture else {
            let detail = hle_gpu::external::diagnose_host_texture(list, r.resource.cast::<Object>(), wanted.unwrap_or(0));
            once!(warn, slot, state = r.state, detail, "FidelityFX: a resource has no host texture in its state; the upscaling did not run");
            return failed("a resource has no host texture in the state asked for");
        };
        // SAFETY: a live texture.
        let desc = unsafe { texture.GetDesc() };
        let needed = minimum_extent(slot, pending.flags, render, pending.output);
        if desc.Width < u64::from(needed[0]) || desc.Height < needed[1] {
            once!(warn, slot, ?needed, width = desc.Width, height = desc.Height, "FidelityFX: a texture smaller than the upscaling's sizes; it did not run");
            return failed("a texture smaller than the upscaling's sizes");
        }
        r.resource = texture.as_raw();
        textures.push(texture);
    }
    once!(info, formats = ?textures.iter().map(|t| {
        // SAFETY: a live texture.
        unsafe { t.GetDesc() }.Format.0
    }).collect::<Vec<_>>(), "FidelityFX: first upscaling, host formats of its textures");
    let mut ctx = pending.context as *mut c_void;
    let recorded = hle_gpu::external::record(list, |host_list| {
        dispatch.list = host_list.as_raw();
        // SAFETY: the PC dispatch on host objects; the context is the host's.
        unsafe { (host.dispatch)(&mut ctx, &raw mut dispatch.header) }
    });
    let Some(code) = recorded else {
        return failed("no host list to record into");
    };
    if code != OK {
        once!(warn, code, "FidelityFX: the host upscaler's dispatch returned an error");
        failed("the host upscaler's dispatch returned an error");
    } else if pending.context != 0 {
        let (depth, motion) = (title.resources[1], title.resources[2]);
        if !depth.resource.is_null() && !motion.resource.is_null() {
            let frame = frame_inputs(&title, pending.flags);
            once!(info, render = ?frame.render, "FidelityFX: first upscaling on the host");
            hle_gpu::external::frame_generation_inputs(
                list,
                depth.resource.cast::<Object>().cast_const(),
                motion.resource.cast::<Object>().cast_const(),
                frame,
            );
        }
    }
    code
}

extern "C" fn ffxDispatch(context: *mut *mut c_void, desc: *mut Header) -> u32 {
    let Some(host) = HOST.get() else {
        return NO_PROVIDER;
    };
    if desc.is_null() {
        return PARAMETER;
    }
    // SAFETY: the title passes a description.
    let kind = unsafe { (*desc).kind };
    if kind != DISPATCH_UPSCALE {
        once!(warn, kind = format_args!("{kind:#x}"), "FidelityFX: only upscaling runs on the host; a dispatch was refused");
        return UNKNOWN_TYPE;
    }
    // SAFETY: an upscaling, by its type.
    let mut dispatch = unsafe { desc.cast::<DispatchUpscale>().read() };
    let list = dispatch.list.cast::<Object>().cast_const();
    if let Some((slot, bad)) =
        dispatch.resources.iter().enumerate().find(|(_, r)| !r.resource.is_null() && host_state(r.state).is_none())
    {
        once!(warn, slot, state = bad.state, "FidelityFX: a resource state the host cannot take in an upscaling");
        return failed("a resource state the host cannot take");
    }
    // SAFETY: the title passes its context slot (or null).
    let ctx_val = if context.is_null() { 0 } else { (unsafe { *context }) as usize };
    let Some((flags, max_render, max_output)) = made(ctx_val) else {
        once!(warn, "FidelityFX: an upscaling names no context the host made");
        return failed("it names no context the host made");
    };
    if let Some(slot) = REQUIRED.into_iter().find(|&s| dispatch.resources[s].resource.is_null()) {
        once!(warn, slot, "FidelityFX: an upscaling without a texture it needs");
        return failed("a texture it needs is missing");
    }
    let render = [dispatch.rest[4], dispatch.rest[5]];
    let Some(output) = dispatch_output(render, [dispatch.rest[6], dispatch.rest[7]], max_render, max_output) else {
        once!(warn, ?render, output = ?[dispatch.rest[6], dispatch.rest[7]], ?max_render, ?max_output,
            "FidelityFX: an upscaling's sizes outside what its context was made for; it did not run");
        return failed("its sizes are outside what its context was made for");
    };
    let orig_list = list as usize;
    // The title's chain after the dispatch lives only for this call: it is
    // given on when the upscaling runs now, left out when it runs later.
    let next_addr = dispatch.header.next as usize;
    if next_addr != 0 {
        once!(warn, "FidelityFX: an upscaling with more descriptions after it; they are left out when it runs later");
    }
    dispatch.header.next = null_mut();
    let pending = PendingDispatch { context: ctx_val, dispatch, flags, output };
    let ticket = DISPATCH_GATE.reserve();
    match hle_gpu::external::run_on_list(list, move |exec_list| {
        let mut p = pending;
        if exec_list as usize == orig_list {
            p.dispatch.header.next = next_addr as *mut Header;
        }
        execute_dispatch(host, p, exec_list, ticket)
    }) {
        hle_gpu::external::ListRun::Ran(code) => code,
        hle_gpu::external::ListRun::Deferred => OK,
        hle_gpu::external::ListRun::NoList => {
            once!(warn, "FidelityFX: an upscaling with no open host or thin command list");
            failed("no open host or thin command list")
        }
    }
}

/// What frame generation needs of an upscaling (`rest` in the order of the
/// API's upscale dispatch: jitter, motion-vector scale, render size, output
/// size, sharpening, sharpness, frame time, pre-exposure, reset, camera,
/// flags) and its context's creation `flags`.
fn frame_inputs(d: &DispatchUpscale, flags: u32) -> hle_gpu::external::FrameInputs {
    let f = |i: usize| f32::from_bits(d.rest[i]);
    hle_gpu::external::FrameInputs {
        render: [d.rest[4], d.rest[5]],
        jitter: [f(0), f(1)],
        motion_scale: [f(2), f(3)],
        frame_time_ms: f(10),
        reset: d.rest[12] & 0xff != 0,
        camera: [f(13), f(14), f(15), f(16)],
        flags,
        depth_desc: d.resources[1].description,
        motion_desc: d.resources[2].description,
    }
}

pub(crate) fn module() -> HleModule {
    HleModule {
        name: "fidelityfx",
        dlls: &["amd_fidelityfx_loader_xbox.dll"],
        exports: vec![
            hle_export!(ffxConfigure),
            hle_export!(ffxCreateContext),
            hle_export!(ffxDestroyContext),
            hle_export!(ffxDispatch),
            hle_export!(ffxQuery),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_checked_against_the_context() {
        let (max_render, max_output) = ([2560, 1440], [3840, 2160]);
        // Within: the output named, or none named (the context's largest).
        assert_eq!(dispatch_output([2560, 1440], [3840, 2160], max_render, max_output), Some([3840, 2160]));
        assert_eq!(dispatch_output([1920, 1080], [0, 0], max_render, max_output), Some([3840, 2160]));
        // A render size above the context's, an output above its largest, a render size
        // above the output, an empty size: refused.
        assert_eq!(dispatch_output([2561, 1440], [3840, 2160], max_render, max_output), None);
        assert_eq!(dispatch_output([2560, 1440], [3840, 2161], max_render, max_output), None);
        assert_eq!(dispatch_output([2560, 1440], [1920, 1080], max_render, max_output), None);
        assert_eq!(dispatch_output([0, 1440], [3840, 2160], max_render, max_output), None);
    }

    #[test]
    fn each_texture_has_the_size_its_slot_needs() {
        let (render, output) = ([2560, 1440], [3840, 2160]);
        assert_eq!(minimum_extent(0, 0, render, output), render);
        assert_eq!(minimum_extent(1, 0, render, output), render);
        assert_eq!(minimum_extent(2, 0, render, output), render);
        assert_eq!(minimum_extent(2, DISPLAY_RESOLUTION_MOTION_VECTORS, render, output), output);
        assert_eq!(minimum_extent(3, 0, render, output), [1, 1]);
        assert_eq!(minimum_extent(6, 0, render, output), output);
    }

    #[test]
    fn the_creation_chain_points_into_its_own_box() {
        let mut rest = Header { kind: 0x1234, next: null_mut() };
        let mut console = Header { kind: CONSOLE_BACKEND, next: &raw mut rest };
        let upscale = CreateUpscale {
            header: Header { kind: CREATE_UPSCALE, next: &raw mut console },
            flags: 0,
            max_render: [2560, 1440],
            max_output: [3840, 2160],
            message: 0,
        };
        let device = std::ptr::without_provenance_mut::<c_void>(0x5000);
        let mut chain = Chain::new(upscale, device, Some(42));
        let backend = &raw mut chain.backend.header;
        let chosen = &raw mut chain.chosen.header;
        assert_eq!(chain.upscale.header.next, backend);
        assert_eq!(chain.backend.header.next, chosen);
        assert_eq!(chain.chosen.header.next, &raw mut rest);
        assert_eq!(chain.chosen.id, 42);
        assert_eq!(chain.backend.device, device);
        // Moved, as into the table of live contexts: the box's contents stay where they are.
        let moved = chain;
        assert_eq!(moved.upscale.header.next, backend);
        // No provider asked for: the backend leads straight to the rest.
        let plain = Chain::new(upscale, device, None);
        assert_eq!(plain.backend.header.next, &raw mut rest);
    }

    fn header(kind: u64, next: *mut Header) -> Header {
        Header { kind, next }
    }

    /// The title's chain: upscaler, console backend, version.
    #[test]
    fn the_console_backend_becomes_the_hosts() {
        let mut version = header(0x1_000b, null_mut());
        let mut console = Backend { header: header(CONSOLE_BACKEND, &raw mut version), device: 0x1234 as *mut c_void };
        let mut upscale = CreateUpscale {
            header: header(CREATE_UPSCALE, &raw mut console.header),
            flags: 0x29,
            max_render: [1280, 720],
            max_output: [1920, 1080],
            message: 0,
        };
        let mut backend = Backend { header: header(0, null_mut()), device: 0x5678 as *mut c_void };
        link(&mut upscale, &mut backend);
        assert_eq!(upscale.header.next, &raw mut backend.header);
        assert_eq!(backend.header.kind, HOST_BACKEND);
        assert_eq!(backend.header.next, &raw mut version);
        assert_eq!(backend.device, 0x5678 as *mut c_void);
        // Without a console backend right after it, ours goes in front.
        let mut upscale = CreateUpscale { header: header(CREATE_UPSCALE, &raw mut version), ..upscale };
        link(&mut upscale, &mut backend);
        assert_eq!(backend.header.next, &raw mut version);
    }

    /// Without the PC build the title's own DLL serves its imports.
    #[test]
    fn without_the_dll_the_titles_own_runs() {
        let dir = tempfile::tempdir().unwrap();
        assert!(load(dir.path()).err().unwrap().contains(DLL));
        assert!(!serving());
        let symbol = hle_pe::ImportSymbol::Name { hint: 0, name: "ffxCreateContext".into() };
        let resolver = crate::HleResolver::new(crate::HostPolicy::none());
        assert_eq!(resolver.classify("amd_fidelityfx_loader_xbox.dll", &symbol), None);
    }

    /// A file of that name that is not signed is not loaded.
    #[test]
    fn an_unsigned_dll_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(DLL), b"MZ not a real library").unwrap();
        let why = load(dir.path()).err().unwrap();
        assert!(why.contains("signature"), "{why}");
        assert!(!serving());
    }

    #[test]
    fn a_version_is_picked_by_its_leading_numbers() {
        let offered = [(31, "3.1.6".to_owned()), (41, "4.1.2".to_owned()), (310, "3.10.0".to_owned())];
        assert_eq!(pick(&offered, "3.1"), Some((31, "3.1.6")));
        assert_eq!(pick(&offered, " 4.1 "), Some((41, "4.1.2")));
        assert_eq!(pick(&offered, "4"), Some((41, "4.1.2")));
        assert_eq!(pick(&offered, "3.10"), Some((310, "3.10.0")));
        assert_eq!(pick(&offered, "3.1.6"), Some((31, "3.1.6")));
        assert_eq!(pick(&offered, "2"), None);
        assert_eq!(pick(&offered, ""), None);
    }

    /// Frame generation reads the upscale's constants from their places in
    /// the description.
    #[test]
    fn frame_generation_reads_the_upscales_constants() {
        let mut rest = [0u32; 18];
        let floats =
            [(0, 0.25f32), (1, -0.5), (2, 1920.0), (3, 1080.0), (10, 33.3), (13, 0.1), (14, 1000.0), (15, 1.2), (16, 1.0)];
        for (i, v) in floats {
            rest[i] = v.to_bits();
        }
        (rest[4], rest[5], rest[12]) = (1920, 1080, 1);
        let mut resources = [Resource { resource: null_mut(), description: [0; 8], state: 0 }; 7];
        resources[1].description[1] = 7;
        resources[2].description[1] = 9;
        let d = DispatchUpscale { header: header(DISPATCH_UPSCALE, null_mut()), list: null_mut(), resources, rest };
        let f = frame_inputs(&d, 0x29);
        assert_eq!(f.render, [1920, 1080]);
        assert_eq!((f.jitter, f.motion_scale), ([0.25, -0.5], [1920.0, 1080.0]));
        assert_eq!((f.frame_time_ms, f.reset, f.flags), (33.3, true, 0x29));
        assert_eq!(f.camera, [0.1, 1000.0, 1.2, 1.0]);
        assert_eq!((f.depth_desc[1], f.motion_desc[1]), (7, 9));
    }

    #[test]
    fn resource_states_read_as_the_pc_backend_reads_them() {
        assert_eq!(host_state(0xc), Some(0xc0));
        assert_eq!(host_state(0x2), Some(0x8));
        assert_eq!(host_state(0x200), Some(0x10));
        assert_eq!(host_state(0x14), None);
    }

    /// Out-of-order arrivals run in ticket order, and tickets let go before
    /// their turn never hold later ones.
    #[test]
    fn dispatch_gate_serializes_in_order_and_skips_abandoned() {
        static GATE: DispatchGate = DispatchGate::new();
        let mut t0 = GATE.reserve();
        let t1 = GATE.reserve(); // abandoned while t0 is running
        let mut t2 = GATE.reserve();
        let mut t3 = GATE.reserve();
        let order = std::sync::Arc::new(std::sync::Mutex::new(Vec::<u32>::new()));

        let o3 = order.clone();
        let h3 = std::thread::spawn(move || {
            t3.wait_turn();
            o3.lock().unwrap().push(3);
            drop(t3);
        });
        let o2 = order.clone();
        let h2 = std::thread::spawn(move || {
            t2.wait_turn();
            o2.lock().unwrap().push(2);
            drop(t2);
        });

        t0.wait_turn();
        order.lock().unwrap().push(0);
        // Let t1 go while t0 still holds the gate (must not block).
        drop(t1);
        std::thread::sleep(std::time::Duration::from_millis(15));
        assert_eq!(*order.lock().unwrap(), vec![0]);
        drop(t0);

        h2.join().unwrap();
        h3.join().unwrap();
        assert_eq!(*order.lock().unwrap(), vec![0, 2, 3]);
    }
}
