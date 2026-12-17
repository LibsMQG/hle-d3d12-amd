//! `hle nv-profile`: NVIDIA's shader heap and shader disk cache for the game, through the driver's
//! own profiles.
//!
//! Community work in part (GPL-3.0-or-later).
//! The driver keeps the compiled code of every pipeline in a heap of 512 MiB by default.
//! Setting `0x001ABC0F` to 1024 or 2048 MiB prevents `0x887A0005` (`-2005270523`) Device Lost
//! crashes without needing NVIDIA Profile Inspector manually.
//!
//! The driver also keeps what it compiled on disk (its DXCache), by default one folder shared by
//! every program, with one size cap for all: other games' shaders push the game's own out, and the
//! game's tens of thousands of pipelines are compiled again. `0x00199FFF` gives our profile a folder
//! of its own and `0x00AC8497` its own cap (community work). The cache stays on: turning it off makes
//! the driver compile every shader again before it reads the game's cached pipelines.

use std::ffi::c_void;

use anyhow::{Context, Result, bail};

/// The driver setting: the size of the shader heap, in bytes (a DWORD).
pub const SHADER_HEAP_SETTING: u32 = 0x001A_BC0F;
/// The driver setting: the folder of the shader disk cache, for a profile (a string).
pub const SHADER_DISK_CACHE_PATH_SETTING: u32 = 0x0019_9FFF;
/// The driver setting: the most the shader disk cache may hold, in MiB (a DWORD).
pub const SHADER_DISK_CACHE_MAX_SIZE_SETTING: u32 = 0x00AC_8497;
/// The cap's value for no cap at all.
pub const SHADER_DISK_CACHE_UNLIMITED: u32 = u32::MAX;
/// The smallest cap accepted, MiB: less, and the driver drops the game's shaders again.
pub const MIN_DXCACHE_MB: u32 = 4096;
/// The largest finite cap accepted, MiB.
pub const MAX_DXCACHE_MB: u32 = 1_048_576;
/// The longest folder the driver takes, in UTF-16 units: its buffer has room for
/// `\<16 hex digits>.nvph` and the end within `MAX_PATH`.
const MAX_DXCACHE_DIR_UTF16: usize = 230;
const NVDRS_DWORD_TYPE: u32 = 0;
const NVDRS_WSTRING_TYPE: u32 = 3;
const DRIVE_FIXED: u32 = 3;
const DRIVE_RAMDISK: u32 = 6;
/// Our profile's name.
pub const PROFILE: &str = "Hle (shader heap)";
/// The sizes offered, MiB.
pub const SIZES_MB: [u32; 2] = [1024, 2048];

const UNICODE_LEN: usize = 2048;
type Unicode = [u16; UNICODE_LEN];

const OK: i32 = 0;
const SETTING_NOT_FOUND: i32 = -160;
const PROFILE_NOT_FOUND: i32 = -163;
const EXECUTABLE_NOT_FOUND: i32 = -166;
const INVALID_USER_PRIVILEGE: i32 = -137;
const ACCESS_DENIED: i32 = -175;

/// What a refused write of the driver's settings says to the user: NvAPI
/// answers [`INVALID_USER_PRIVILEGE`] outside an administrator prompt, and
/// depending on the driver it does so already at the first write (setting,
/// profile, application), not only when the session is saved.
fn write_failed(call: &str, status: i32) -> anyhow::Error {
    if matches!(status, INVALID_USER_PRIVILEGE | ACCESS_DENIED) {
        anyhow::anyhow!(
            "{call}: the driver refused the change ({status}): run this from an administrator prompt (right-click Terminal or PowerShell, Run as administrator)"
        )
    } else {
        anyhow::anyhow!("{call} failed ({status})")
    }
}

const fn version<T>(v: u32) -> u32 {
    size_of::<T>() as u32 | (v << 16)
}

#[repr(C)]
struct Profile {
    version: u32,
    name: Unicode,
    gpu_support: u32,
    is_predefined: u32,
    num_apps: u32,
    num_settings: u32,
}

#[repr(C)]
struct Application {
    version: u32,
    is_predefined: u32,
    app_name: Unicode,
    friendly_name: Unicode,
    launcher: Unicode,
}

#[repr(C)]
struct Setting {
    version: u32,
    name: Unicode,
    id: u32,
    kind: u32,
    location: u32,
    is_current_predefined: u32,
    is_predefined_valid: u32,
    predefined: [u8; 4100],
    current: [u8; 4100],
}

const _: () = assert!(size_of::<Profile>() == 4116);
const _: () = assert!(size_of::<Application>() == 12296);
const _: () = assert!(size_of::<Setting>() == 12320);

fn unicode(s: &str) -> Box<Unicode> {
    let mut out = Box::new([0u16; UNICODE_LEN]);
    for (slot, unit) in out.iter_mut().take(UNICODE_LEN - 1).zip(s.encode_utf16()) {
        *slot = unit;
    }
    out
}

fn from_unicode(s: &Unicode) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

fn zeroed<T>() -> Box<T> {
    // SAFETY: every structure here is plain integers and arrays of them; all zero is valid.
    unsafe { Box::new(std::mem::zeroed()) }
}

pub fn bytes_of(mb: u32) -> u32 {
    mb << 20
}

/// `value` into a string setting's bytes (UTF-16, ended by a zero).
fn encode_wstring(value: &str, out: &mut [u8; 4100]) -> Result<()> {
    if value.contains('\0') {
        bail!("a string setting cannot hold a NUL");
    }
    let units: Vec<u16> = value.encode_utf16().collect();
    if units.len() >= UNICODE_LEN {
        bail!("a string setting holds at most {} UTF-16 units", UNICODE_LEN - 1);
    }
    out.fill(0);
    for (i, unit) in units.into_iter().enumerate() {
        out[i * 2..i * 2 + 2].copy_from_slice(&unit.to_le_bytes());
    }
    Ok(())
}

/// A string setting's bytes as text; none when empty.
fn decode_wstring(bytes: &[u8; 4100]) -> Option<String> {
    let units: Vec<u16> = bytes[..UNICODE_LEN * 2]
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]))
        .take_while(|&u| u != 0)
        .collect();
    (!units.is_empty()).then(|| String::from_utf16_lossy(&units))
}

/// `--dxcache-mb`: MiB from [`MIN_DXCACHE_MB`] to [`MAX_DXCACHE_MB`], or `unlimited`.
pub fn parse_dxcache_mb(raw: &str) -> std::result::Result<u32, String> {
    let raw = raw.trim();
    if raw.eq_ignore_ascii_case("unlimited") {
        return Ok(SHADER_DISK_CACHE_UNLIMITED);
    }
    match raw.parse::<u32>() {
        Ok(mb) if (MIN_DXCACHE_MB..=MAX_DXCACHE_MB).contains(&mb) => Ok(mb),
        _ => Err(format!(
            "the shader disk cache's cap is {MIN_DXCACHE_MB} to {MAX_DXCACHE_MB} MiB or `unlimited` (less, or 0, drops the game's shaders)"
        )),
    }
}

/// The folder for `0x00199FFF` as the driver takes it, and its drive: `X:\dir\...`, absolute, on a
/// drive letter, no `\\?\`, no `.` or `..`, no trailing `\`, not the drive's root, not an unexpanded
/// `%VARIABLE%` (the driver passes the text to the file system as it is).
fn normalize_dxcache_dir(raw: &str) -> Result<(String, char)> {
    use std::path::{Component, Path, Prefix};
    if raw.is_empty() || raw.contains('\0') {
        bail!("the shader disk cache's folder is empty or holds a NUL");
    }
    if raw.contains('%') {
        bail!("the shader disk cache's folder must be a path as it is, not a %VARIABLE%");
    }
    let s = raw.replace('/', "\\");
    if s.starts_with(r"\\?\") && s.split('\\').any(|part| part.ends_with(['.', ' '])) {
        bail!("taking the \\\\?\\ prefix away would change the folder");
    }
    let path = Path::new(&s);
    let mut parts = path.components();
    let drive = match (parts.next(), parts.next()) {
        (Some(Component::Prefix(p)), Some(Component::RootDir)) => match p.kind() {
            Prefix::Disk(b) | Prefix::VerbatimDisk(b) => char::from(b).to_ascii_uppercase(),
            Prefix::UNC(..) | Prefix::VerbatimUNC(..) => bail!("the shader disk cache must be on a local drive, not a share"),
            _ => bail!("the shader disk cache's folder must be on a drive letter (C:\\...)"),
        },
        _ => bail!("the shader disk cache's folder must be a full path (C:\\...)"),
    };
    let mut names = Vec::new();
    for part in parts {
        match part {
            Component::Normal(name) => names.push(name.to_str().context("the folder is not valid Unicode")?),
            _ => bail!("the shader disk cache's folder cannot hold '.' or '..'"),
        }
    }
    if names.is_empty() {
        bail!("the shader disk cache needs a folder of its own, not the root of {drive}:\\");
    }
    let normalized = format!("{drive}:\\{}", names.join("\\"));
    let units = normalized.encode_utf16().count();
    if units > MAX_DXCACHE_DIR_UTF16 {
        bail!("the shader disk cache's folder is {units} UTF-16 units long; the driver takes {MAX_DXCACHE_DIR_UTF16}");
    }
    Ok((normalized, drive))
}

/// The drive must be a fixed or RAM disk: the driver does not keep its cache elsewhere.
fn check_fixed_drive(drive: char) -> Result<()> {
    unsafe extern "system" {
        // kernel32's, of this signature.
        fn GetDriveTypeW(root: *const u16) -> u32;
    }
    let root = [drive as u16, u16::from(b':'), u16::from(b'\\'), 0];
    // SAFETY: a terminated drive root.
    let kind = unsafe { GetDriveTypeW(root.as_ptr()) };
    if kind != DRIVE_FIXED && kind != DRIVE_RAMDISK {
        bail!("{drive}:\\ is not a fixed or RAM disk (type {kind}): the driver keeps no shader cache there");
    }
    Ok(())
}

/// The folder named for the shader disk cache, checked ([`normalize_dxcache_dir`], outside every
/// copy of the repository, a fixed drive) and made: as the driver is to be given it.
pub fn prepare_dxcache_dir(raw: &str) -> Result<String> {
    let (normalized, drive) = normalize_dxcache_dir(raw)?;
    hle_core::ensure_outside_repo(std::path::Path::new(&normalized))?;
    check_fixed_drive(drive)?;
    std::fs::create_dir_all(&normalized).with_context(|| format!("making the shader disk cache's folder {normalized}"))?;
    Ok(normalized)
}

/// What `install` sets.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct InstallOptions {
    /// The shader heap, MiB ([`SIZES_MB`]).
    pub heap_mb: Option<u32>,
    /// The shader disk cache's folder for our profile, checked ([`prepare_dxcache_dir`]).
    pub dxcache_dir: Option<String>,
    /// The shader disk cache's cap for our profile, MiB ([`parse_dxcache_mb`]).
    pub dxcache_mb: Option<u32>,
}

/// What a set of options would set, refused when nothing or a value out of range.
fn validate(opts: &InstallOptions) -> Result<()> {
    if opts.heap_mb.is_none() && opts.dxcache_dir.is_none() && opts.dxcache_mb.is_none() {
        bail!("nothing to set: --mb, --dxcache-dir or --dxcache-mb");
    }
    if let Some(mb) = opts.heap_mb
        && !SIZES_MB.contains(&mb)
    {
        bail!("--mb {mb}: use 1024 or 2048");
    }
    if let Some(dir) = &opts.dxcache_dir {
        normalize_dxcache_dir(dir)?;
    }
    if let Some(mb) = opts.dxcache_mb
        && mb != SHADER_DISK_CACHE_UNLIMITED
        && !(MIN_DXCACHE_MB..=MAX_DXCACHE_MB).contains(&mb)
    {
        bail!("--dxcache-mb {mb}: use {MIN_DXCACHE_MB} to {MAX_DXCACHE_MB}, or unlimited");
    }
    Ok(())
}

/// Capture the real executable before `HLE_HOST_NAME` masks it for mods.
pub fn own_name() -> String {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_else(|| "hle.exe".to_owned())
}

pub fn exe_names(own: Option<&str>, extra: &[String]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let candidates = std::iter::once("hle.exe")
        .chain(own)
        .chain(extra.iter().map(String::as_str));
    for name in candidates {
        let name = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
        if name.is_empty() {
            continue;
        }
        let name = if name.to_ascii_lowercase().ends_with(".exe") {
            name.to_owned()
        } else {
            format!("{name}.exe")
        };
        if !names.iter().any(|n| n.eq_ignore_ascii_case(&name)) {
            names.push(name);
        }
    }
    names
}

type Session = *mut c_void;
type Handle = *mut c_void;

struct Api {
    create_session: unsafe extern "C" fn(*mut Session) -> i32,
    destroy_session: unsafe extern "C" fn(Session) -> i32,
    load_settings: unsafe extern "C" fn(Session) -> i32,
    save_settings: unsafe extern "C" fn(Session) -> i32,
    find_profile: unsafe extern "C" fn(Session, *const u16, *mut Handle) -> i32,
    create_profile: unsafe extern "C" fn(Session, *mut Profile, *mut Handle) -> i32,
    delete_profile: unsafe extern "C" fn(Session, Handle) -> i32,
    create_application: unsafe extern "C" fn(Session, Handle, *mut Application) -> i32,
    find_application: unsafe extern "C" fn(Session, *const u16, *mut Handle, *mut Application) -> i32,
    get_current_global_profile: unsafe extern "C" fn(Session, *mut Handle) -> i32,
    set_setting: unsafe extern "C" fn(Session, Handle, *mut Setting) -> i32,
    get_setting: unsafe extern "C" fn(Session, Handle, u32, *mut Setting) -> i32,
    get_profile_info: unsafe extern "C" fn(Session, Handle, *mut Profile) -> i32,
}

impl Api {
    fn load() -> Result<Self> {
        use windows_sys::Win32::System::LibraryLoader::{
            GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
        };
        let name: Vec<u16> = "nvapi64.dll\0".encode_utf16().collect();
        let module = unsafe {
            LoadLibraryExW(
                name.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            bail!("nvapi64.dll is not on this PC: no NVIDIA driver, nothing to do");
        }
        let query = unsafe { GetProcAddress(module, c"nvapi_QueryInterface".as_ptr().cast()) }
            .context("nvapi64.dll has no nvapi_QueryInterface")?;
        let query: unsafe extern "C" fn(u32) -> *mut c_void = unsafe { std::mem::transmute(query) };
        let get = |id: u32, what: &str| -> Result<*mut c_void> {
            let f = unsafe { query(id) };
            if f.is_null() {
                bail!("this NVIDIA driver does not give {what}")
            } else {
                Ok(f)
            }
        };
        let initialize = get(0x0150_E828, "NvAPI_Initialize")?;
        let status =
            unsafe { std::mem::transmute::<*mut c_void, unsafe extern "C" fn() -> i32>(initialize)() };
        if status != OK {
            bail!("NvAPI_Initialize failed ({status}): no NVIDIA card in use?");
        }
        unsafe {
            Ok(Self {
                create_session: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(*mut Session) -> i32>(get(0x0694_D52E, "NvAPI_DRS_CreateSession")?),
                destroy_session: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session) -> i32>(get(0xDAD9_CFF8, "NvAPI_DRS_DestroySession")?),
                load_settings: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session) -> i32>(get(0x375D_BD6B, "NvAPI_DRS_LoadSettings")?),
                save_settings: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session) -> i32>(get(0xFCBC_7E14, "NvAPI_DRS_SaveSettings")?),
                find_profile: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, *const u16, *mut Handle) -> i32>(get(0x7E4A_9A0B, "NvAPI_DRS_FindProfileByName")?),
                create_profile: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, *mut Profile, *mut Handle) -> i32>(get(0xCC17_6068, "NvAPI_DRS_CreateProfile")?),
                delete_profile: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, Handle) -> i32>(get(0x1709_3206, "NvAPI_DRS_DeleteProfile")?),
                create_application: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, Handle, *mut Application) -> i32>(get(0x4347_A9DE, "NvAPI_DRS_CreateApplication")?),
                find_application: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, *const u16, *mut Handle, *mut Application) -> i32>(get(0xEEE5_66B2, "NvAPI_DRS_FindApplicationByName")?),
                get_current_global_profile: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, *mut Handle) -> i32>(get(0x617B_FF9F, "NvAPI_DRS_GetCurrentGlobalProfile")?),
                set_setting: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, Handle, *mut Setting) -> i32>(get(0x577D_D202, "NvAPI_DRS_SetSetting")?),
                get_setting: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, Handle, u32, *mut Setting) -> i32>(get(0x73BF_8338, "NvAPI_DRS_GetSetting")?),
                get_profile_info: std::mem::transmute::<*mut c_void, unsafe extern "C" fn(Session, Handle, *mut Profile) -> i32>(get(0x61CD_6FD6, "NvAPI_DRS_GetProfileInfo")?),
            })
        }
    }
}

struct Drs {
    api: Api,
    session: Session,
}

impl Drs {
    fn open() -> Result<Self> {
        let api = Api::load()?;
        let mut session: Session = std::ptr::null_mut();
        let status = unsafe { (api.create_session)(&mut session) };
        if status != OK {
            bail!("NvAPI_DRS_CreateSession failed ({status})");
        }
        let drs = Self { api, session };
        let status = unsafe { (drs.api.load_settings)(drs.session) };
        if status != OK {
            bail!("NvAPI_DRS_LoadSettings failed ({status})");
        }
        Ok(drs)
    }

    fn find_profile(&self, name: &str) -> Result<Option<Handle>> {
        let name = unicode(name);
        let mut handle: Handle = std::ptr::null_mut();
        match unsafe { (self.api.find_profile)(self.session, name.as_ptr(), &mut handle) } {
            OK => Ok(Some(handle)),
            PROFILE_NOT_FOUND => Ok(None),
            status => bail!("NvAPI_DRS_FindProfileByName failed ({status})"),
        }
    }

    fn profile_of(&self, exe: &str) -> Result<Option<(Handle, String)>> {
        let name = unicode(exe);
        let mut handle: Handle = std::ptr::null_mut();
        let mut app = zeroed::<Application>();
        app.version = version::<Application>(1);
        match unsafe { (self.api.find_application)(self.session, name.as_ptr(), &mut handle, &mut *app) } {
            OK => Ok(Some((handle, self.profile_name(handle)?))),
            EXECUTABLE_NOT_FOUND => Ok(None),
            status => bail!("NvAPI_DRS_FindApplicationByName({exe}) failed ({status})"),
        }
    }

    fn profile_name(&self, handle: Handle) -> Result<String> {
        let mut info = zeroed::<Profile>();
        info.version = version::<Profile>(1);
        let status = unsafe { (self.api.get_profile_info)(self.session, handle, &mut *info) };
        if status != OK {
            bail!("NvAPI_DRS_GetProfileInfo failed ({status})");
        }
        Ok(from_unicode(&info.name))
    }

    /// The profile the driver applies to every program (the global one in use).
    fn global_profile(&self) -> Result<Handle> {
        let mut handle: Handle = std::ptr::null_mut();
        // SAFETY: a loaded session and a place for the handle.
        match unsafe { (self.api.get_current_global_profile)(self.session, &mut handle) } {
            OK => Ok(handle),
            status => bail!("NvAPI_DRS_GetCurrentGlobalProfile failed ({status})"),
        }
    }

    /// A setting of `profile`, of the type `kind`; none where the profile does not set it.
    fn get_setting(&self, profile: Handle, id: u32, kind: u32, what: &str) -> Result<Option<Box<Setting>>> {
        let mut setting = zeroed::<Setting>();
        setting.version = version::<Setting>(1);
        // SAFETY: a loaded session, a handle of it and a zeroed setting of version 1.
        match unsafe { (self.api.get_setting)(self.session, profile, id, &mut *setting) } {
            OK if setting.kind == kind => Ok(Some(setting)),
            OK => bail!("the driver's {what} (0x{id:08X}) is of type {}, not {kind}", setting.kind),
            SETTING_NOT_FOUND => Ok(None),
            status => bail!("NvAPI_DRS_GetSetting({what}) failed ({status})"),
        }
    }

    fn set(&self, profile: Handle, setting: &mut Setting) -> Result<()> {
        setting.version = version::<Setting>(1);
        // SAFETY: a loaded session, a handle of it and a whole setting of version 1.
        let status = unsafe { (self.api.set_setting)(self.session, profile, setting) };
        if status != OK {
            return Err(write_failed("NvAPI_DRS_SetSetting", status));
        }
        Ok(())
    }

    fn get_dword(&self, profile: Handle, id: u32, what: &str) -> Result<Option<u32>> {
        Ok(self
            .get_setting(profile, id, NVDRS_DWORD_TYPE, what)?
            .map(|s| u32::from_le_bytes(s.current[..4].try_into().expect("4 bytes"))))
    }

    fn set_dword(&self, profile: Handle, id: u32, value: u32) -> Result<()> {
        let mut setting = zeroed::<Setting>();
        setting.id = id;
        setting.kind = NVDRS_DWORD_TYPE;
        setting.current[..4].copy_from_slice(&value.to_le_bytes());
        self.set(profile, &mut setting)
    }

    fn heap(&self, profile: Handle) -> Result<Option<u32>> {
        self.get_dword(profile, SHADER_HEAP_SETTING, "shader heap")
    }

    fn set_heap(&self, profile: Handle, bytes: u32) -> Result<()> {
        self.set_dword(profile, SHADER_HEAP_SETTING, bytes)
    }

    fn dxcache_dir(&self, profile: Handle) -> Result<Option<String>> {
        Ok(self
            .get_setting(profile, SHADER_DISK_CACHE_PATH_SETTING, NVDRS_WSTRING_TYPE, "shader disk cache folder")?
            .and_then(|s| decode_wstring(&s.current)))
    }

    fn set_dxcache_dir(&self, profile: Handle, dir: &str) -> Result<()> {
        let mut setting = zeroed::<Setting>();
        setting.id = SHADER_DISK_CACHE_PATH_SETTING;
        setting.kind = NVDRS_WSTRING_TYPE;
        encode_wstring(dir, &mut setting.current)?;
        self.set(profile, &mut setting)
    }

    fn dxcache_cap(&self, profile: Handle) -> Result<Option<u32>> {
        self.get_dword(profile, SHADER_DISK_CACHE_MAX_SIZE_SETTING, "shader disk cache cap")
    }

    fn set_dxcache_cap(&self, profile: Handle, mb: u32) -> Result<()> {
        self.set_dword(profile, SHADER_DISK_CACHE_MAX_SIZE_SETTING, mb)
    }

    fn create_profile(&self, name: &str) -> Result<Handle> {
        let mut profile = zeroed::<Profile>();
        profile.version = version::<Profile>(1);
        profile.name = *unicode(name);
        let mut handle: Handle = std::ptr::null_mut();
        let status = unsafe { (self.api.create_profile)(self.session, &mut *profile, &mut handle) };
        if status != OK {
            return Err(write_failed("NvAPI_DRS_CreateProfile", status));
        }
        Ok(handle)
    }

    fn add_app(&self, profile: Handle, exe: &str) -> Result<()> {
        let mut app = zeroed::<Application>();
        app.version = version::<Application>(1);
        app.app_name = *unicode(exe);
        app.friendly_name = *unicode(exe);
        let status = unsafe { (self.api.create_application)(self.session, profile, &mut *app) };
        if status != OK {
            let call = format!("NvAPI_DRS_CreateApplication({exe})");
            return Err(write_failed(&call, status));
        }
        Ok(())
    }

    fn delete_profile(&self, profile: Handle) -> Result<()> {
        let status = unsafe { (self.api.delete_profile)(self.session, profile) };
        if status != OK {
            return Err(write_failed("NvAPI_DRS_DeleteProfile", status));
        }
        Ok(())
    }

    fn save(&self) -> Result<()> {
        match unsafe { (self.api.save_settings)(self.session) } {
            OK => Ok(()),
            status => Err(write_failed("NvAPI_DRS_SaveSettings", status)),
        }
    }
}

impl Drop for Drs {
    fn drop(&mut self) {
        unsafe { (self.api.destroy_session)(self.session) };
    }
}

fn describe(value: Option<u32>) -> String {
    match value {
        Some(bytes) => format!("{} MiB (0x{bytes:08X})", bytes >> 20),
        None => "not set (the driver's 512 MiB)".to_owned(),
    }
}

/// The shader disk cache's folder as a status line says it (the launcher reads it).
fn describe_dxcache_dir(value: Option<&str>) -> String {
    match value {
        Some(dir) => format!("\"{dir}\""),
        None => "not set (the driver's shared folder)".to_owned(),
    }
}

/// The shader disk cache's cap as a status line says it (the launcher reads it).
fn describe_dxcache_cap(value: Option<u32>) -> String {
    match value {
        None => "not set (the global one)".to_owned(),
        Some(SHADER_DISK_CACHE_UNLIMITED) => "unlimited".to_owned(),
        Some(0) => "0 MiB (off)".to_owned(),
        Some(mb) => format!("{mb} MiB"),
    }
}

/// One status line: `exe`'s profile, its shader heap and its shader disk cache. `lookup` is the name
/// asked of the driver (the full path for this program: the profile the driver applies at its
/// start, a path-specific entry first).
fn status_line(drs: &Drs, exe: &str, lookup: &str) -> Result<String> {
    Ok(match drs.profile_of(lookup)? {
        Some((handle, name)) => {
            let cache = match (drs.dxcache_dir(handle), drs.dxcache_cap(handle)) {
                (Ok(dir), Ok(cap)) => {
                    format!(", dxcache dir {}, dxcache cap {}", describe_dxcache_dir(dir.as_deref()), describe_dxcache_cap(cap))
                }
                (Err(e), _) | (_, Err(e)) => format!(", dxcache not read ({e:#})"),
            };
            format!("{exe}: profile \"{name}\", shader heap {}{cache}", describe(drs.heap(handle)?))
        }
        None => format!(
            "{exe}: in no profile, shader heap not set (the driver's 512 MiB), dxcache dir {}, dxcache cap {}",
            describe_dxcache_dir(None),
            describe_dxcache_cap(None)
        ),
    })
}

/// This program's full path as the driver's profiles name programs, or none.
fn own_path() -> Option<String> {
    let path = std::env::current_exe().ok()?;
    let text = path.to_str()?.to_owned();
    let text = text.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(text);
    (text.encode_utf16().count() < UNICODE_LEN).then_some(text)
}

/// The name to ask the driver for `exe`: this program's full path where `exe` is this program's
/// file name, else `exe`.
fn lookup_for(exe: &str, own: Option<&str>) -> String {
    match own {
        Some(path) if path.rsplit(['\\', '/']).next().is_some_and(|n| n.eq_ignore_ascii_case(exe)) => path.to_owned(),
        _ => exe.to_owned(),
    }
}

pub fn status(exes: &[String]) -> Result<()> {
    let drs = Drs::open()?;
    let own = own_path();
    for exe in exes {
        println!("{}", status_line(&drs, exe, &lookup_for(exe, own.as_deref()))?);
    }
    match drs.global_profile().and_then(|g| drs.dxcache_cap(g)) {
        Ok(cap) => println!(
            "global: dxcache cap {}",
            match cap {
                None => "not set (the driver's default)".to_owned(),
                cap => describe_dxcache_cap(cap),
            }
        ),
        Err(e) => println!("global: dxcache cap not read ({e:#})"),
    }
    Ok(())
}

/// Read-only query for the startup advisor: returns `Some(Some(mb))` if NVIDIA
/// driver is present and shader heap is set, `Some(None)` if NVIDIA driver is
/// present and shader heap is still at default 512 MiB, or `None` if no NVIDIA driver.
pub fn query_heap_mb(exe: &str) -> Option<Option<u32>> {
    let drs = Drs::open().ok()?;
    let lookup = lookup_for(exe, own_path().as_deref());
    let bytes = match drs.profile_of(&lookup).ok()? {
        Some((handle, _)) => drs.heap(handle).ok()?,
        None => None,
    };
    Some(bytes.map(|b| b >> 20))
}

/// Sets what `opts` names in our profile, `exes` in it. An exe the driver has in another program's
/// profile gets the shader heap there too, as before; that profile's shader disk cache is left as it
/// is (it is that program's). Nothing is saved unless every change was taken, but for the shader disk
/// cache asked along with the heap: the heap keeps the driver from removing the device, so a folder
/// that cannot be one, or a driver that does not take the cache's settings (they are not in NVIDIA's
/// public list), is said and the heap is set all the same.
pub fn install(opts: &InstallOptions, exes: &[String]) -> Result<()> {
    let heap_too = opts.heap_mb.is_some();
    validate(&InstallOptions { dxcache_dir: opts.dxcache_dir.clone().filter(|_| !heap_too), ..opts.clone() })?;
    let mut dir = match opts.dxcache_dir.as_deref().map(prepare_dxcache_dir).transpose() {
        Err(e) if heap_too => {
            println!("the shader disk cache stays as it is: {e:#}");
            None
        }
        dir => dir?,
    };
    // A cap asked with a folder goes with it.
    let mut cap = opts.dxcache_mb.filter(|_| dir.is_some() || opts.dxcache_dir.is_none());
    let drs = Drs::open()?;
    let ours = match drs.find_profile(PROFILE)? {
        Some(handle) => handle,
        None => drs.create_profile(PROFILE)?,
    };
    if let Some(mb) = opts.heap_mb {
        drs.set_heap(ours, bytes_of(mb))?;
    }
    if let Some(folder) = &dir
        && let Err(e) = drs.set_dxcache_dir(ours, folder)
    {
        if !heap_too {
            return Err(e);
        }
        println!("the shader disk cache stays as it is: {e:#}");
        (dir, cap) = (None, None);
    }
    if let Some(mb) = cap
        && let Err(e) = drs.set_dxcache_cap(ours, mb)
    {
        if !heap_too {
            return Err(e);
        }
        println!("the shader disk cache's cap is not set: {e:#}");
        cap = None;
    }
    for exe in exes {
        match drs.profile_of(exe)? {
            Some((_, name)) if name == PROFILE => println!("{exe}: already in \"{PROFILE}\""),
            Some((handle, name)) => {
                if let Some(mb) = opts.heap_mb {
                    drs.set_heap(handle, bytes_of(mb))?;
                    println!(
                        "{exe}: is in the profile \"{name}\"; the shader heap is set there (remove will not undo that one)"
                    );
                }
                if dir.is_some() || cap.is_some() {
                    println!(
                        "{exe}: is in the profile \"{name}\"; its shader disk cache is that profile's and is not changed (take {exe} out of it in NVIDIA Profile Inspector to give it ours)"
                    );
                }
            }
            None => {
                drs.add_app(ours, exe)?;
                println!("{exe}: added to \"{PROFILE}\"");
            }
        }
    }
    drs.save()?;
    let mut set = Vec::new();
    if let Some(mb) = opts.heap_mb {
        set.push(format!("shader heap {mb} MiB"));
    }
    if let Some(dir) = &dir {
        set.push(format!("shader disk cache in \"{dir}\""));
    }
    if let Some(mb) = cap {
        set.push(format!("shader disk cache cap {}", describe_dxcache_cap(Some(mb))));
    }
    println!(
        "{} set. Start the game again for it to apply; `hle nv-profile --remove` takes it away.",
        set.join(", ")
    );
    Ok(())
}

pub fn remove() -> Result<()> {
    let drs = Drs::open()?;
    match drs.find_profile(PROFILE)? {
        Some(handle) => {
            drs.delete_profile(handle)?;
            drs.save()?;
            println!(
                "removed the profile \"{PROFILE}\"; the driver's own settings apply again"
            );
        }
        None => println!("there is no profile \"{PROFILE}\": nothing to remove"),
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_string_setting_goes_and_comes_back_whole() {
        let mut bytes = [0xAAu8; 4100];
        encode_wstring(r"D:\Users\Zoë\AppData\Local\hle\nv-dxcache", &mut bytes).unwrap();
        assert_eq!(decode_wstring(&bytes).as_deref(), Some(r"D:\Users\Zoë\AppData\Local\hle\nv-dxcache"));
        assert_eq!(bytes[4098..], [0, 0], "the rest is cleared");
        encode_wstring("", &mut bytes).unwrap();
        assert_eq!(decode_wstring(&bytes), None);
        assert!(encode_wstring("a\0b", &mut bytes).is_err());
        assert!(encode_wstring(&"x".repeat(UNICODE_LEN), &mut bytes).is_err());
    }

    #[test]
    fn the_cap_is_generous_or_unlimited() {
        assert_eq!(parse_dxcache_mb("16384"), Ok(16384));
        assert_eq!(parse_dxcache_mb(" Unlimited "), Ok(SHADER_DISK_CACHE_UNLIMITED));
        assert_eq!(parse_dxcache_mb("4096"), Ok(4096));
        for refused in ["0", "4095", "1048577", "lots", "-1", ""] {
            assert!(parse_dxcache_mb(refused).is_err(), "{refused:?}");
        }
    }

    #[test]
    fn the_cache_folder_is_a_plain_local_path() {
        let ok = |raw: &str| normalize_dxcache_dir(raw).map(|(d, c)| (d, c)).ok();
        assert_eq!(ok(r"d:\Users\me\AppData\Local\hle\nv-dxcache"), Some((r"D:\Users\me\AppData\Local\hle\nv-dxcache".to_owned(), 'D')));
        assert_eq!(ok("D:/Games/cache/"), Some((r"D:\Games\cache".to_owned(), 'D')));
        assert_eq!(ok(r"\\?\E:\cache"), Some((r"E:\cache".to_owned(), 'E')));
        for refused in [
            "",
            r"C:\",
            r"%LOCALAPPDATA%\hle\nv-dxcache",
            r"relative\folder",
            r"\\server\share\cache",
            r"C:\a\..\b",
        ] {
            assert!(normalize_dxcache_dir(refused).is_err(), "{refused:?}");
        }
        let long = format!(r"C:\{}", "d".repeat(MAX_DXCACHE_DIR_UTF16));
        assert!(normalize_dxcache_dir(&long).is_err());
    }

    #[test]
    fn options_name_something_in_range() {
        assert!(validate(&InstallOptions::default()).is_err());
        assert!(validate(&InstallOptions { heap_mb: Some(2048), ..Default::default() }).is_ok());
        assert!(validate(&InstallOptions { heap_mb: Some(4096), ..Default::default() }).is_err());
        assert!(validate(&InstallOptions { dxcache_mb: Some(100), ..Default::default() }).is_err());
        assert!(validate(&InstallOptions { dxcache_mb: Some(SHADER_DISK_CACHE_UNLIMITED), ..Default::default() }).is_ok());
        let all = InstallOptions { heap_mb: Some(1024), dxcache_dir: Some(r"C:\hle-cache\nv".into()), dxcache_mb: Some(16384) };
        assert!(validate(&all).is_ok());
        assert!(validate(&InstallOptions { dxcache_dir: Some("%TEMP%".into()), ..Default::default() }).is_err());
    }

    #[test]
    fn this_program_is_looked_up_by_its_full_path() {
        let own = Some(r"C:\Program Files\hle\target\release\hle.exe");
        assert_eq!(lookup_for("hle.exe", own), r"C:\Program Files\hle\target\release\hle.exe");
        assert_eq!(lookup_for("HLE.EXE", own), r"C:\Program Files\hle\target\release\hle.exe");
        assert_eq!(lookup_for("other.exe", own), "other.exe");
        assert_eq!(lookup_for("hle.exe", None), "hle.exe");
    }

    #[test]
    fn the_cache_is_said_as_the_launcher_reads_it() {
        assert_eq!(describe_dxcache_dir(Some(r"C:\x")), r#""C:\x""#);
        assert_eq!(describe_dxcache_dir(None), "not set (the driver's shared folder)");
        assert_eq!(describe_dxcache_cap(Some(16384)), "16384 MiB");
        assert_eq!(describe_dxcache_cap(Some(SHADER_DISK_CACHE_UNLIMITED)), "unlimited");
        assert_eq!(describe_dxcache_cap(None), "not set (the global one)");
    }

    #[test]
    fn a_refused_write_asks_for_an_administrator_prompt() {
        let denied = write_failed("NvAPI_DRS_SaveSettings", ACCESS_DENIED).to_string();
        assert!(denied.contains("administrator prompt"), "{denied}");
        let refused = write_failed("NvAPI_DRS_SetSetting", INVALID_USER_PRIVILEGE).to_string();
        assert!(refused.contains("administrator prompt"), "{refused}");
        assert!(refused.starts_with("NvAPI_DRS_SetSetting"), "{refused}");
        let other = write_failed("NvAPI_DRS_SetSetting", SETTING_NOT_FOUND).to_string();
        assert_eq!(other, "NvAPI_DRS_SetSetting failed (-160)");
    }
}
