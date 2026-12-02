//! Host work that a host library records into a title's command list in
//! place of a console one (AMD's FidelityFX upscaler for PC, served by the
//! HLE `fidelityfx` module): the host device, a title texture's host copy
//! in the state the library is told, and the host list itself; frame
//! generation fed by the library's upscalings (`crate::framegen`); and the
//! signature check the library's DLLs pass before they load.

use std::ptr::null;
use std::sync::atomic::{AtomicBool, Ordering};

use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12GraphicsCommandList, ID3D12Resource};

use crate::object::Object;

static HOST_FIDELITYFX: AtomicBool = AtomicBool::new(false);

/// The host's FidelityFX serves the title's (its DLL loaded): the console
/// device then answers the capability queries the title's FidelityFX path
/// makes (`crate::device`).
pub fn enable_host_fidelityfx() {
    HOST_FIDELITYFX.store(true, Ordering::Release);
}

pub(crate) fn host_fidelityfx_enabled() -> bool {
    HOST_FIDELITYFX.load(Ordering::Acquire)
}

/// The host D3D12 device, created on first use; `None` without a host GPU.
pub fn host_device() -> Option<ID3D12Device> {
    crate::host::host().map(|h| h.device.clone())
}

/// What [`run_on_list`] did.
pub enum ListRun<R> {
    /// Ran at once on the title list's host list.
    Ran(R),
    /// Put into the title list's recording (`HLE_THIN=1`), to run in
    /// command-list order on the list of ours it is translated onto.
    Deferred,
    /// `list` is null, closed, or has neither a host list nor a recording.
    NoList,
}

/// Runs `f` with the title list `list`: at once when `list` records
/// straight onto a host list, else in command-list order on the list of
/// ours its recording is translated onto (`HLE_THIN=1`).
pub fn run_on_list<R>(list: *const Object, f: impl FnOnce(*const Object) -> R + Send + 'static) -> ListRun<R> {
    if list.is_null() {
        return ListRun::NoList;
    }
    if crate::list::host_list(list).is_some() {
        return ListRun::Ran(f(list));
    }
    if crate::list::thin::is_thin(list)
        && crate::list::thin::enqueue_external(
            list,
            Box::new(move |back| {
                let _ = f(back);
            }),
        )
    {
        return ListRun::Deferred;
    }
    ListRun::NoList
}

/// Lists still to translate (`HLE_THIN=1`) go to the card, and the
/// submissions in the air are waited for: a host library's context they
/// may name can then be destroyed.
pub fn drain() {
    crate::queue::before_sync();
    crate::host::settle_for_present();
}

/// A title texture's host copy, moved to the host resource `state` in the
/// title list `list`, and the state it is in: `state` without the bits the
/// host copy cannot take (see `host::legal_state`). What the list records
/// next finds it there and must leave it there. The list holds the texture
/// until it is reset. `None` for a buffer, or without a host list.
pub fn host_texture(list: *const Object, resource: *const Object, state: u32) -> Option<(ID3D12Resource, u32)> {
    let host = crate::list::host_list(list)?;
    let texture = crate::resource::host_resource(resource)?.clone();
    // A depth texture written by way of its colour twin is brought up to
    // date before it is read; an unordered access output is the host's
    // now, not title memory's.
    const UNORDERED_ACCESS: u32 = 0x8;
    if state & UNORDERED_ACCESS != 0 {
        crate::texture::host_written(resource);
    } else {
        host.twin_use(resource, false, false);
    }
    crate::list::ensure_state(host, resource, state);
    let state = crate::host::legal_state(&texture, state);
    Some((texture, state))
}

/// Why [`host_texture`] gave nothing or another state than `wanted`, for
/// the log.
pub fn diagnose_host_texture(list: *const Object, resource: *const Object, wanted: u32) -> String {
    let has_host_list = crate::list::host_list(list).is_some();
    let thin = crate::list::thin::is_thin(list);
    match crate::resource::host_resource(resource) {
        None => format!("has_host_list={has_host_list} thin={thin} has_host_resource=false wanted={wanted:#x}"),
        Some(tex) => {
            // SAFETY: a plain query of a live texture.
            let d = unsafe { tex.GetDesc() };
            let legal = crate::host::legal_state(tex, wanted);
            format!(
                "has_host_list={has_host_list} thin={thin} {}x{} fmt={} flags={:#x} wanted={wanted:#x} legal={legal:#x}",
                d.Width, d.Height, d.Format.0, d.Flags.0
            )
        }
    }
}

/// Runs `f` with the host list behind the title list `list` (open for
/// recording); `None` without one. What `f` binds (descriptor heaps, root
/// signatures, pipeline) is set again before the list's next draw or
/// dispatch.
pub fn record<R>(list: *const Object, f: impl FnOnce(&ID3D12GraphicsCommandList) -> R) -> Option<R> {
    let mut out = None;
    crate::list::with_state(list, |host, state| {
        out = Some(f(&host.list));
        state.host_state_lost();
    });
    out
}

/// What frame generation needs of an upscaled frame besides its depth and
/// motion vectors: the upscale's constants (as its description has them)
/// and the motion and depth bits of its creation flags.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FrameInputs {
    pub render: [u32; 2],
    pub jitter: [f32; 2],
    pub motion_scale: [f32; 2],
    pub frame_time_ms: f32,
    pub reset: bool,
    /// Near, far, vertical field of view, metres per view-space unit.
    pub camera: [f32; 4],
    pub flags: u32,
    /// The FidelityFX descriptions of the depth and motion textures.
    pub depth_desc: [u32; 8],
    pub motion_desc: [u32; 8],
}

/// Turns on AMD frame generation for upscaled frames with
/// `amd_fidelityfx_framegeneration_dx12.dll` from `dir`: the presenter's
/// swap chain becomes its proxy. The DLL's path, or why not.
pub fn use_frame_generation(dir: &std::path::Path) -> Result<String, String> {
    crate::framegen::load(dir)
}

/// At a host upscaling recorded into the title list `list`: its depth and
/// motion textures (title resources) and constants feed frame generation
/// for the next present, once the list has run. Nothing when it is off.
pub fn frame_generation_inputs(list: *const Object, depth: *const Object, motion: *const Object, frame: FrameInputs) {
    if !crate::framegen::enabled() {
        return;
    }
    let (Some(host), Some(depth), Some(motion)) =
        (crate::list::host_list(list), crate::resource::host_copy(depth), crate::resource::host_copy(motion))
    else {
        return;
    };
    crate::framegen::record(host, crate::framegen::Inputs { depth, motion, frame });
}

/// The FidelityFX folder `dir`, checked before a DLL is loaded from it:
/// every DLL in it must be signed by `signer` ([`signed_by`]), since Windows
/// looks for a DLL's dependencies in its own folder before System32, so any
/// other put there would be loaded with AMD's. Gives the DLLs open, shared
/// with readers only (nobody can write, rename or delete them) until they
/// are dropped: held until the load is done, what is loaded is what was
/// checked.
pub fn checked_folder(dir: &std::path::Path, signer: &str) -> Result<Vec<std::fs::File>, String> {
    let entries = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let mut dlls = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|e| format!("{}: {e}", dir.display()))?;
        if entry.file_name().to_string_lossy().to_ascii_lowercase().ends_with(".dll") {
            dlls.push(entry.path());
        }
    }
    dlls.sort();
    dlls.iter()
        .map(|path| {
            held_signed(path, signer).map(|(file, _)| file).map_err(|why| {
                format!(
                    "{why}. Every DLL in {} must be {signer}'s: Windows looks there for the dependencies of AMD's DLLs before System32; keep only AMD's DLLs in that folder",
                    dir.display()
                )
            })
        })
        .collect()
}

/// `path` opened to read, shared with readers only: while it is open nobody
/// can write, rename or delete it (a loader's own opening to read and map it
/// still can).
fn open_held(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    const FILE_SHARE_READ: u32 = 1;
    std::fs::OpenOptions::new().read(true).share_mode(FILE_SHARE_READ).open(path)
}

/// `path` held open ([`open_held`]) and its signer's name, if it is signed
/// by `signer`.
fn held_signed(path: &std::path::Path, signer: &str) -> Result<(std::fs::File, String), String> {
    let file = open_held(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let name = verify(path, &file, signer)?;
    Ok((file, name))
}

/// Whether the file at `path` carries a valid Authenticode signature (its
/// chain up to a root Windows trusts, checked with what Windows has at hand:
/// no revocation lookups, nothing fetched) whose signer's name contains
/// `signer`: that name, or why not.
pub fn signed_by(path: &std::path::Path, signer: &str) -> Result<String, String> {
    held_signed(path, signer).map(|(_, name)| name)
}

/// [`signed_by`] of the file open as `held`, read through that handle.
fn verify(path: &std::path::Path, held: &std::fs::File, signer: &str) -> Result<String, String> {
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::Security::Cryptography::{CERT_NAME_SIMPLE_DISPLAY_TYPE, CertGetNameStringW};
    use windows_sys::Win32::Security::WinTrust::{
        WINTRUST_ACTION_GENERIC_VERIFY_V2, WINTRUST_DATA, WINTRUST_FILE_INFO, WTD_CACHE_ONLY_URL_RETRIEVAL,
        WTD_CHOICE_FILE, WTD_REVOKE_NONE, WTD_STATEACTION_CLOSE, WTD_STATEACTION_VERIFY, WTD_UI_NONE,
        WTHelperGetProvSignerFromChain, WTHelperProvDataFromStateData, WinVerifyTrust,
    };
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut file = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: held.as_raw_handle(),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    data.Anonymous.pFile = &mut file;
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    // SAFETY: a file description and a path that live through the call;
    // no window (no user to ask).
    let code = unsafe { WinVerifyTrust(INVALID_HANDLE_VALUE, &mut action, (&raw mut data).cast()) };
    let name = if code == 0 {
        // SAFETY: the state the verification just left, read before it is
        // closed below; the certificate is the signer's own, first in its
        // chain.
        unsafe {
            let provider = WTHelperProvDataFromStateData(data.hWVTStateData);
            let sgnr = if provider.is_null() { std::ptr::null_mut() } else { WTHelperGetProvSignerFromChain(provider, 0, 0, 0) };
            if sgnr.is_null() || (*sgnr).csCertChain == 0 || (*sgnr).pasCertChain.is_null() {
                None
            } else {
                let cert = (*(*sgnr).pasCertChain).pCert;
                let mut text = [0u16; 256];
                let n = CertGetNameStringW(cert, CERT_NAME_SIMPLE_DISPLAY_TYPE, 0, null(), text.as_mut_ptr(), text.len() as u32);
                (n > 1).then(|| String::from_utf16_lossy(&text[..n as usize - 1]))
            }
        }
    } else {
        None
    };
    data.dwStateAction = WTD_STATEACTION_CLOSE;
    // SAFETY: closes the state the verification opened (nothing if none).
    unsafe { WinVerifyTrust(INVALID_HANDLE_VALUE, &mut action, (&raw mut data).cast()) };
    if code != 0 {
        return Err(format!("{} has no valid Authenticode signature (code {:#x})", path.display(), code as u32));
    }
    match name {
        Some(name) if name.contains(signer) => Ok(name),
        Some(name) => Err(format!("{} is signed by {name}, not by {signer}", path.display())),
        None => Err(format!("the signer of {} could not be read", path.display())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of its own for one test.
    fn folder(test: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("hle-ffx-{test}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_file_without_a_signature_is_refused() {
        let dir = folder("unsigned");
        let file = dir.join("unsigned.dll");
        std::fs::write(&file, b"MZ not a real library").unwrap();
        let why = signed_by(&file, "Advanced Micro Devices").unwrap_err();
        assert!(why.contains("signature"), "{why}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A DLL beside AMD's that AMD did not sign would be loaded as one of
    /// their dependencies: the folder is refused, naming it. Other files do
    /// not count.
    #[test]
    fn a_folder_with_an_unsigned_dll_is_refused() {
        let dir = folder("others");
        std::fs::write(dir.join("VCRuntime140.dll"), b"MZ").unwrap();
        std::fs::write(dir.join("license.md"), b"text").unwrap();
        let why = checked_folder(&dir, "Advanced Micro Devices").unwrap_err();
        assert!(why.contains("VCRuntime140.dll") && why.contains("signature"), "{why}");
        assert!(!why.contains("license"), "{why}");
        std::fs::remove_file(dir.join("VCRuntime140.dll")).unwrap();
        assert!(checked_folder(&dir, "Advanced Micro Devices").unwrap().is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// While held, a checked file can be read but not written, renamed or
    /// deleted.
    #[test]
    fn a_held_file_cannot_be_swapped() {
        let dir = folder("held");
        let path = dir.join("held.dll");
        std::fs::write(&path, b"MZ checked").unwrap();
        let held = open_held(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"MZ checked");
        assert!(std::fs::write(&path, b"MZ swapped").is_err());
        assert!(std::fs::rename(&path, dir.join("other.dll")).is_err());
        assert!(std::fs::remove_file(&path).is_err());
        drop(held);
        std::fs::write(&path, b"MZ free again").unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
