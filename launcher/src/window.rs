//! The window: a Win32 window with the page in WebView2, and what the page asks of `launcher.ps1`.
//!
//! The page talks in lines of text (`chrome.webview.postMessage`): the first line says what, the rest
//! is what goes with it. It is answered with JSON objects (`{"kind": ...}`), from this thread or from
//! the threads that wait on `launcher.ps1`, through one queue drained on this thread. What shows a
//! window of Windows' own (a file dialog) waits for one of the window's messages, outside the page's.

use std::cell::RefCell;
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use webview2_com_sys::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, COREWEBVIEW2_COLOR, COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC,
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2CapturePreviewCompletedHandler,
    ICoreWebView2CapturePreviewCompletedHandler_Impl, ICoreWebView2Controller, ICoreWebView2Controller2,
    ICoreWebView2CreateCoreWebView2ControllerCompletedHandler, ICoreWebView2CreateCoreWebView2ControllerCompletedHandler_Impl,
    ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler, ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler_Impl,
    ICoreWebView2Environment, ICoreWebView2EnvironmentOptions, ICoreWebView2NavigationStartingEventArgs,
    ICoreWebView2NavigationStartingEventHandler, ICoreWebView2NavigationStartingEventHandler_Impl,
    ICoreWebView2NewWindowRequestedEventArgs, ICoreWebView2NewWindowRequestedEventHandler,
    ICoreWebView2NewWindowRequestedEventHandler_Impl, ICoreWebView2Settings3, ICoreWebView2WebMessageReceivedEventArgs,
    ICoreWebView2WebMessageReceivedEventHandler, ICoreWebView2WebMessageReceivedEventHandler_Impl,
};
use windows::Win32::Foundation::{
    CloseHandle, COLORREF, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, POINT, RECT, WAIT_TIMEOUT,
    WPARAM,
};
use windows::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::CreateSolidBrush;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, IStream,
    STGM_CREATE, STGM_READ, STGM_WRITE,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey, RegCreateKeyExW, RegDeleteTreeW,
    RegSetValueExW,
};
use windows::Win32::System::ProcessStatus::{
    GetPerformanceInfo, GetProcessMemoryInfo, PERFORMANCE_INFORMATION, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{
    CreateMutexW, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, WaitForSingleObject,
};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForSystem, GetDpiForWindow,
    SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows::Win32::UI::Shell::{
    FOLDERID_Desktop, FOS_FILEMUSTEXIST, FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
    FileOpenDialog, IFileOpenDialog, IShellItem, IShellLinkW, KF_FLAG_DEFAULT, SHCreateItemFromParsingName,
    SHCreateStreamOnFileEx, SHGetKnownFolderPath, SIGDN_FILESYSPATH, ShellExecuteW, ShellLink,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, HICON, ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR,
    LR_LOADFROMFILE, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON, SM_CYSMICON, SendMessageW, WM_SETICON, DispatchMessageW, FindWindowW, GetClientRect, GetMessageW,
    GetSystemMetrics, IDC_ARROW, IDYES, IsIconic, MB_DEFBUTTON2, MB_ICONINFORMATION, MB_ICONQUESTION, MB_YESNO, LoadCursorW, MB_ICONWARNING, MB_OK, MINMAXINFO, MSG, MessageBoxW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SIZE_MINIMIZED, SM_CXSCREEN, SM_CYSCREEN, SW_MINIMIZE, SW_RESTORE, SW_SHOWNOACTIVATE,
    SW_SHOWNORMAL, SWP_NOACTIVATE, SWP_NOZORDER, SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage,
    WINDOW_EX_STYLE, SC_CLOSE, WM_APP, WM_CLOSE, WM_DESTROY, WM_SYSCOMMAND, WM_DPICHANGED, WM_GETMINMAXINFO, WM_SETFOCUS, WM_SIZE, WNDCLASSEXW,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{HRESULT, HSTRING, Interface, PCWSTR, PWSTR, Ref, Result, implement, w};

use crate::{Args, COMMIT, Paths, json_object, json_path, json_str, json_string_field, log_file_on, tail_lines, whole_utf8};

/// Something for the page in the queue.
const WM_SEND: u32 = WM_APP + 1;
/// The title is starting: out of its way.
const WM_MINIMIZE_ME: u32 = WM_APP + 2;
/// The start ended: back in front.
const WM_RESTORE_ME: u32 = WM_APP + 3;
/// Something that shows a window of Windows' own (`LATER`).
const WM_LATER: u32 = WM_APP + 4;
/// The notification icon's messages (Settings › Tell me when a long wait is over).
const WM_TRAY: u32 = WM_APP + 5;
/// `powershell.exe` with no console window (the start's output goes to its log).
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// The page's background (#0E1116), also the window's until the page is there.
const BACKGROUND: (u8, u8, u8) = (0x15, 0x10, 0x1C);
/// The window's client size at 100 %, and the least it can be made.
const SIZE: (i32, i32) = (1040, 680);
const LEAST: (i32, i32) = (900, 600);
/// No bars after this long and no state file: nothing is made ahead (`-Warm off`), so it is not read
/// any longer.
const NO_BARS_AFTER: Duration = Duration::from_secs(120);
/// How often the bars' state file is looked at, only while the caches are made ahead.
const BARS_EVERY: Duration = Duration::from_millis(250);
/// How often a running `launcher.ps1` job's progress is looked at (the count of the cache).
const JOB_EVERY: Duration = Duration::from_millis(250);
/// How often the PC's commit is read while a start runs the title (the Memory tab's measurement).
const SAMPLE_EVERY: Duration = Duration::from_secs(1);
/// A start says something of the memory only with a minute of the title: hle.exe with this much of
/// its own (the caches made ahead are hle.exe too, much smaller).
const LEAST_SAMPLES: u32 = 60;
const TITLE_BYTES: u64 = 4 << 30;
/// How often the steps of Get AMD's DLLs are looked at while it runs.
const STEPS_EVERY: Duration = Duration::from_millis(250);
/// The most of a start's output the Output tab gets at a time.
const OUTPUT_CHUNK: u64 = 512 * 1024;
/// How often an update's progress is looked at while it runs.
const UPDATE_EVERY: Duration = Duration::from_millis(300);
/// The lines of an update's output the page gets with each step.
const UPDATE_LINES: usize = 14;
/// How long a window started by an update waits for the one it replaces to close.
const AFTER_AT_MOST: Duration = Duration::from_secs(20);
/// A photograph (`-Shot`) that has not happened by then closes the window anyway.
const SHOT_AT_MOST: Duration = Duration::from_secs(60);

static ARGS: OnceLock<Args> = OnceLock::new();
static PATHS: OnceLock<Paths> = OnceLock::new();
/// The window, for the other threads' messages (0 when there is none).
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// What goes to the page next.
static OUTBOX: Mutex<Vec<String>> = Mutex::new(Vec::new());
static RUN: Mutex<Run> = Mutex::new(Run { pid: 0, log: None, temp_log: None });
/// What the page asks `launcher.ps1` and is answered with JSON: one of each at a time.
static FACTS: Mutex<Job> = Mutex::new(Job::IDLE);
static MEMORY: Mutex<Job> = Mutex::new(Job::IDLE);
static CACHES: Mutex<Job> = Mutex::new(Job::IDLE);
static NV_HEAP: Mutex<Job> = Mutex::new(Job::IDLE);
static PLAN: Mutex<Job> = Mutex::new(Job::IDLE);
static UPDATE_CHECK: Mutex<Job> = Mutex::new(Job::IDLE);
static SETUP_FACTS: Mutex<Job> = Mutex::new(Job::IDLE);
/// What runs once at a time, and keeps Start back while it runs.
static BUSY: Mutex<Busy> = Mutex::new(Busy { ffx: false, dlss: false, getting: false, pagefile: false, emptying: false, updating: false });
/// The cache folder as `-Caches` last said it (Open the folder).
static CACHE_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);
/// What waits for `WM_LATER`.
static LATER: Mutex<Vec<Later>> = Mutex::new(Vec::new());

/// The start that runs (pid 0: none) and its log.
struct Run {
    pid: u32,
    log: Option<PathBuf>,
    /// The log was one of its own in the temporary folder (Log file off): gone at the next start.
    temp_log: Option<PathBuf>,
}

/// A question to `launcher.ps1` running, and asked again meanwhile (then it runs once more after).
struct Job {
    busy: bool,
    again: bool,
}

impl Job {
    const IDLE: Job = Job { busy: false, again: false };
}

/// Get AMD's DLLs, Set it (the page file), Empty the caches, Update now: running.
struct Busy {
    ffx: bool,
    /// Get NVIDIA's DLSS (an NVIDIA card only).
    dlss: bool,
    getting: bool,
    pagefile: bool,
    emptying: bool,
    updating: bool,
}

/// What shows a window of Windows' own.
enum Later {
    /// Browse: the file or folder for one of the paths, from where the current one is.
    Pick { key: String, current: String },
    /// The desktop shortcut.
    Shortcut { start: bool, remove: bool },
    /// Installed (the setup): the desktop shortcut to the copy's launcher, that launcher started, this
    /// window closed.
    Installed { dir: PathBuf },
    /// The setup's Change folder: the folder to install into, picked in Windows' dialog.
    PickSetup,
    /// Launcher icon's Default: the icon picked on this PC taken away.
    IconReset,
}

thread_local! {
    /// WebView2's controller and view, on the window's thread.
    static VIEW: RefCell<Option<(ICoreWebView2Controller, ICoreWebView2)>> = const { RefCell::new(None) };
}

fn args() -> &'static Args {
    ARGS.get().expect("set at the start")
}

fn paths() -> &'static Paths {
    PATHS.get().expect("set at the start")
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

fn view() -> Option<(ICoreWebView2Controller, ICoreWebView2)> {
    VIEW.with_borrow(Option::clone)
}

/// A message box, before or without the page.
pub(crate) fn say(text: &str) {
    let text = HSTRING::from(text);
    // SAFETY: a modal box with strings that live through the call.
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("hle launcher"), MB_OK | MB_ICONWARNING) };
}

fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    COLORREF(u32::from(r) | (u32::from(g) << 8) | (u32::from(b) << 16))
}

fn scale(v: i32, dpi: u32) -> i32 {
    v * dpi.max(96) as i32 / 96
}

/// The page's text size, percent (Settings › Text size: 100, 115 or 130; `text=` in the view file,
/// kept per PC). The window's first and least sizes grow with it. Always 100 for a photograph.
static ZOOM: AtomicU32 = AtomicU32::new(100);

fn zoom_of(view: &str) -> u32 {
    let v = view.lines().filter_map(|l| l.trim().strip_prefix("text=")).next_back().unwrap_or("");
    let z = v.trim().parse::<u32>().unwrap_or(100);
    if matches!(z, 100 | 115 | 130) { z } else { 100 }
}

/// A size of the page's at the text size, in real pixels for `dpi`.
fn zoomed(v: i32, dpi: u32) -> i32 {
    scale(v * ZOOM.load(Ordering::Relaxed) as i32 / 100, dpi)
}

/// Settings › Remember the size and place: `%LOCALAPPDATA%\hle\launcher-window.txt`, `remember=1|0`
/// and `placement=<maximized 0|1>,<left>,<top>,<right>,<bottom>` (the normal place, as Windows keeps it).
fn window_file() -> PathBuf {
    paths().view.with_file_name("launcher-window.txt")
}

#[derive(Debug, Default, PartialEq)]
struct Placement {
    remember: bool,
    place: Option<(bool, i32, i32, i32, i32)>,
}

fn placement_of(text: &str) -> Placement {
    let mut p = Placement { remember: true, place: None };
    for line in text.lines() {
        if let Some(v) = line.trim().strip_prefix("remember=") {
            p.remember = v.trim() != "0";
        } else if let Some(v) = line.trim().strip_prefix("placement=") {
            let n: Vec<i32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
            if let [m, l, t, r, b] = n[..]
                && r - l >= 200
                && b - t >= 150
            {
                p.place = Some((m == 1, l, t, r, b));
            }
        }
    }
    p
}

fn placement_text(p: &Placement) -> String {
    let mut o = format!("remember={}\r\n", u8::from(p.remember));
    if let Some((m, l, t, r, b)) = p.place {
        o.push_str(&format!("placement={},{l},{t},{r},{b}\r\n", u8::from(m)));
    }
    o
}

/// Kept at the close (not for a photograph, nor when not remembered): the normal place and whether
/// the window was maximized.
fn keep_placement(hwnd: HWND) {
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowPlacement, SW_SHOWMAXIMIZED, WINDOWPLACEMENT};
    if args().shot.is_some() {
        return;
    }
    let mut p = placement_of(&fs::read_to_string(window_file()).unwrap_or_default());
    if !p.remember {
        return;
    }
    let mut wp = WINDOWPLACEMENT { length: size_of::<WINDOWPLACEMENT>() as u32, ..Default::default() };
    // SAFETY: this window; the structure is ours.
    if unsafe { GetWindowPlacement(hwnd, &mut wp) }.is_err() {
        return;
    }
    let r = wp.rcNormalPosition;
    // A window closed while maximized, or minimized after it was, opens maximized again.
    let max = wp.showCmd == SW_SHOWMAXIMIZED.0 as u32 || (wp.flags.0 & 2) != 0;
    p.place = Some((max, r.left, r.top, r.right, r.bottom));
    let _ = fs::write(window_file(), placement_text(&p));
}

/// The kept place, when it is still on a screen of this PC.
fn kept_placement() -> Option<(bool, RECT)> {
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONULL, MonitorFromRect};
    let p = placement_of(&fs::read_to_string(window_file()).unwrap_or_default());
    let (max, l, t, r, b) = p.place.filter(|_| p.remember)?;
    let rect = RECT { left: l, top: t, right: r, bottom: b };
    // SAFETY: a plain query.
    let on = unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) };
    (!on.is_invalid()).then_some((max, rect))
}

/// Settings › Remember the size and place, on or off (kept; the place is kept at the close).
fn window_remember(on: bool) {
    let mut p = placement_of(&fs::read_to_string(window_file()).unwrap_or_default());
    p.remember = on;
    if !on {
        p.place = None;
    }
    let _ = fs::write(window_file(), placement_text(&p));
    window_state();
}

fn window_state() {
    let p = placement_of(&fs::read_to_string(window_file()).unwrap_or_default());
    send(format!(r#"{{"kind":"window","remember":{},"zoom":{}}}"#, p.remember, ZOOM.load(Ordering::Relaxed)));
}

/// Back to the middle: the first size at the text size, in the middle of the main screen.
fn window_center(hwnd: HWND) {
    // SAFETY: this window, on its thread.
    unsafe {
        let _ = ShowWindow(hwnd, SW_RESTORE);
        let dpi = GetDpiForWindow(hwnd);
        let mut rect = RECT { left: 0, top: 0, right: zoomed(SIZE.0, dpi), bottom: zoomed(SIZE.1, dpi) };
        let _ = AdjustWindowRectExForDpi(&mut rect, WS_OVERLAPPEDWINDOW, false, WINDOW_EX_STYLE(0), dpi);
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (w, h) = ((rect.right - rect.left).min(sw), (rect.bottom - rect.top).min(sh));
        let _ = SetWindowPos(hwnd, None, (sw - w) / 2, (sh - h) / 2, w, h, SWP_NOZORDER);
    }
}

/// Settings › Text size: the page grows at once, and the window with it when it is now too small.
fn set_zoom(hwnd: HWND, pct: &str) {
    if args().shot.is_some() {
        return;
    }
    let z = zoom_of(&format!("text={}", pct.trim()));
    ZOOM.store(z, Ordering::Relaxed);
    if let Some((c, _)) = view() {
        // SAFETY: the controller of this window, on its thread.
        let _ = unsafe { c.SetZoomFactor(f64::from(z) / 100.0) };
    }
    // SAFETY: this window, on its thread.
    unsafe {
        if IsIconic(hwnd).as_bool() {
            return;
        }
        let dpi = GetDpiForWindow(hwnd);
        let mut r = RECT::default();
        if GetClientRect(hwnd, &mut r).is_ok() && (r.right < zoomed(LEAST.0, dpi) || r.bottom < zoomed(LEAST.1, dpi)) {
            window_center(hwnd);
        }
    }
    window_state();
}

/// The window is one: a second start brings the one open forwards and leaves, since WebView2 keeps
/// its data in one folder and two of them on it cannot both start. True when another one is open.
fn another_is_open() -> bool {
    // SAFETY: a named mutex of this program's, kept for as long as the process runs (Windows drops
    // it then); the handle is not to be closed by this one.
    unsafe {
        let Ok(m) = CreateMutexW(None, false, w!("Local\\hle-launcher-one-window")) else { return false };
        if GetLastError() != ERROR_ALREADY_EXISTS {
            // This is the first: the handle is not closed, and Windows drops it with the process.
            let _ = m;
            return false;
        }
        let _ = CloseHandle(m);
        if let Ok(hwnd) = FindWindowW(w!("hle-launcher"), PCWSTR::null()) && !hwnd.is_invalid() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
            let _ = SetForegroundWindow(hwnd);
        }
        true
    }
}

/// Opens the window and runs it; the exit code.
pub(crate) fn run(args: Args, paths: Paths) -> i32 {
    let shot = args.shot.clone();
    let after = args.after;
    if let Some(dir) = args.uninstall_now.clone() {
        if let Some(pid) = after {
            wait_for_process(pid, AFTER_AT_MOST);
        }
        return uninstall_now(&dir);
    }
    let asked_uninstall = args.uninstall;
    let _ = ARGS.set(args);
    let _ = PATHS.set(paths);
    if asked_uninstall {
        return uninstall_ask();
    }
    if let Some(pid) = after {
        wait_for_process(pid, AFTER_AT_MOST);
    }
    remove_old_exe();
    remove_old_temp_logs();
    // A ready-made copy keeps its entry in Windows' installed apps (made by the setup; written again
    // here, so a copy updated, or installed by an older setup, has it with its version).
    if shot.is_none()
        && let Some(repo) = self::paths().repo.clone()
        && ready_made(&repo)
    {
        let _ = register_installed(&repo);
    }
    if shot.is_none() && another_is_open() {
        return 0;
    }
    // SAFETY: plain calls at the start of the only thread there is yet.
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_err() {
            say("COM did not start: the window cannot be shown.");
            return 1;
        }
        if shot.is_some() {
            // Photographed off the screen: Chromium stops painting a window it takes for covered.
            std::env::set_var("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "--disable-features=CalculateNativeWinOcclusion");
        }
    }
    if shot.is_none() {
        ZOOM.store(zoom_of(&fs::read_to_string(&PATHS.get().expect("set above").view).unwrap_or_default()), Ordering::Relaxed);
    }
    let hwnd = match make_window(shot.is_some()) {
        Ok(h) => h,
        Err(e) => {
            say(&format!("The window could not be made: {}", e.message()));
            return 1;
        }
    };
    WINDOW.store(hwnd.0 as isize, Ordering::Release);
    if let Err(e) = start_webview(hwnd) {
        no_webview(hwnd, &e.message());
    }
    if shot.is_none() {
        // PlayStation pads for the page's controller, read only while this window is in front.
        crate::pad::start(hwnd, send);
        // The driver's shader cache for hle.exe read ahead while Home waits (drivercache.rs).
        if self::paths().repo.is_some() {
            let p = self::paths();
            let settings = crate::read_choices(&p.settings, p.settings_given).unwrap_or_default();
            crate::drivercache::start(
                choice(&settings, "DriverCache"),
                choice(&settings, "More"),
                hle_private_bytes().is_some(),
                local_dir(),
                p.logs.clone(),
                local_time(false),
            );
        }
    }
    if shot.is_some() {
        thread::spawn(|| {
            thread::sleep(SHOT_AT_MOST);
            post(WM_CLOSE);
        });
    }
    let mut m = MSG::default();
    // SAFETY: the thread's message loop.
    unsafe {
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
    }
    match shot {
        Some(png) if png.is_file() => 0,
        Some(_) => 1,
        None => 0,
    }
}

/// Waits (at most `limit`) for a process to end: the window an update replaces.
fn wait_for_process(pid: u32, limit: Duration) {
    // SAFETY: a process opened only to wait on it, and closed.
    unsafe {
        if let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(h, limit.as_millis() as u32);
            let _ = CloseHandle(h);
        }
    }
}

/// The exe an update set aside (`hle-launcher.exe.old`: a running program can be renamed, not
/// overwritten), removed once it no longer runs.
fn remove_old_exe() {
    if let Ok(exe) = std::env::current_exe() {
        let _ = fs::remove_file(PathBuf::from(format!("{}.old", exe.display())));
    }
}

fn make_window(shot: bool) -> Result<HWND> {
    // SAFETY: a window class and a window of this program, with strings that are static.
    unsafe {
        let instance = GetModuleHandleW(None)?;
        let (r, g, b) = BACKGROUND;
        let class = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(rgb(r, g, b)),
            lpszClassName: w!("hle-launcher"),
            ..Default::default()
        };
        if RegisterClassExW(&class) == 0 {
            return Err(windows::core::Error::from_thread());
        }
        let style = WS_OVERLAPPEDWINDOW;
        // A photograph: off the screen, not in the taskbar, never in front.
        let ex = if shot { WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE } else { WINDOW_EX_STYLE(0) };
        let dpi = GetDpiForSystem();
        let mut rect = RECT { left: 0, top: 0, right: zoomed(SIZE.0, dpi), bottom: zoomed(SIZE.1, dpi) };
        AdjustWindowRectExForDpi(&mut rect, style, false, ex, dpi)?;
        let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
        let (w, h) = ((rect.right - rect.left).min(sw), (rect.bottom - rect.top).min(sh));
        let (x, y) = if shot { (-w - 600, 0) } else { ((sw - w) / 2, (sh - h) / 2) };
        let kept = if shot { None } else { kept_placement() };
        let hwnd = CreateWindowExW(
            ex,
            w!("hle-launcher"),
            w!("hle launcher"),
            style,
            x,
            y,
            w,
            h,
            None,
            None,
            Some(instance.into()),
            None,
        )?;
        // A dark title bar in the page's colours (Windows 11; older ones keep theirs).
        let on: i32 = 1;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const on).cast(), 4);
        let caption = rgb(0x0B, 0x0D, 0x11);
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, (&raw const caption).cast(), 4);
        set_icons(hwnd);
        if let Some((max, normal)) = kept {
            use windows::Win32::UI::WindowsAndMessaging::{SW_SHOWMAXIMIZED, SetWindowPlacement, WINDOWPLACEMENT};
            let wp = WINDOWPLACEMENT {
                length: size_of::<WINDOWPLACEMENT>() as u32,
                showCmd: if max { SW_SHOWMAXIMIZED.0 as u32 } else { SW_SHOWNORMAL.0 as u32 },
                rcNormalPosition: normal,
                ..Default::default()
            };
            if SetWindowPlacement(hwnd, &wp).is_ok() {
                return Ok(hwnd);
            }
        }
        let _ = ShowWindow(hwnd, if shot { SW_SHOWNOACTIVATE } else { SW_SHOWNORMAL });
        Ok(hwnd)
    }
}

unsafe extern "system" fn window_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_SIZE => {
            fit(hwnd, wparam.0 == SIZE_MINIMIZED as usize);
            LRESULT(0)
        }
        // Closed by the player (the X, Alt+F4, the taskbar) while the game runs: minimized instead,
        // so the game's report, measurements and proposals are kept. A second close within 3 s
        // closes it anyway. The window's own closes (WM_CLOSE posted) never come here.
        WM_SYSCOMMAND if wparam.0 & 0xFFF0 == SC_CLOSE as usize && lock(&RUN).pid != 0 && args().shot.is_none() => {
            static LAST: Mutex<Option<Instant>> = Mutex::new(None);
            let mut last = lock(&LAST);
            if last.is_some_and(|t| t.elapsed() < Duration::from_secs(3)) {
                *last = None;
                drop(last);
                // SAFETY: this window, on its thread.
                return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
            }
            *last = Some(Instant::now());
            // SAFETY: this window.
            let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            LRESULT(0)
        }
        WM_SETFOCUS => {
            if let Some((c, _)) = view() {
                // SAFETY: the controller of this window, on its thread.
                let _ = unsafe { c.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC) };
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            // SAFETY: the rectangle Windows suggests for the new DPI, valid for this message.
            let r = unsafe { *(lparam.0 as *const RECT) };
            let _ = unsafe { SetWindowPos(hwnd, None, r.left, r.top, r.right - r.left, r.bottom - r.top, SWP_NOZORDER | SWP_NOACTIVATE) };
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            // SAFETY: Windows' MINMAXINFO, valid and ours to fill for this message.
            let dpi = unsafe { GetDpiForWindow(hwnd) };
            let info = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
            // At a bigger text size the least grows too, never past the screen.
            // SAFETY: plain queries.
            let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
            info.ptMinTrackSize = POINT { x: zoomed(LEAST.0, dpi).min(sw * 9 / 10), y: zoomed(LEAST.1, dpi).min(sh * 9 / 10) };
            LRESULT(0)
        }
        WM_SEND => {
            drain();
            LRESULT(0)
        }
        WM_LATER => {
            do_later(hwnd);
            LRESULT(0)
        }
        WM_MINIMIZE_ME => {
            // SAFETY: this window.
            let _ = unsafe { ShowWindow(hwnd, SW_MINIMIZE) };
            LRESULT(0)
        }
        WM_RESTORE_ME => {
            // SAFETY: this window.
            unsafe {
                if IsIconic(hwnd).as_bool() {
                    let _ = ShowWindow(hwnd, SW_RESTORE);
                }
                let _ = SetForegroundWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_TRAY => {
            // NIN_BALLOONTIMEOUT, NIN_BALLOONUSERCLICK; a click on it or on the icon brings this window.
            let what = (lparam.0 & 0xFFFF) as u32;
            if matches!(what, 0x404 | 0x405 | 0x0202) {
                notify_gone(hwnd);
            }
            if matches!(what, 0x405 | 0x0202) {
                // SAFETY: this window.
                unsafe {
                    if IsIconic(hwnd).as_bool() {
                        let _ = ShowWindow(hwnd, SW_RESTORE);
                    }
                    let _ = SetForegroundWindow(hwnd);
                }
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            notify_gone(hwnd);
            keep_placement(hwnd);
            WINDOW.store(0, Ordering::Release);
            if let Some((c, _)) = VIEW.with_borrow_mut(Option::take) {
                // SAFETY: the controller of this window, on its thread, closed once.
                let _ = unsafe { c.Close() };
            }
            // SAFETY: ends this thread's message loop.
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        // SAFETY: Windows' own handling of the rest.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// The page fills the window; not shown at all while the window is minimized (it then draws
/// nothing and its timers slow down).
fn fit(hwnd: HWND, minimized: bool) {
    let Some((c, _)) = view() else { return };
    // SAFETY: the controller of this window, on its thread.
    unsafe {
        if minimized {
            let _ = c.SetIsVisible(false);
            return;
        }
        let mut r = RECT::default();
        if GetClientRect(hwnd, &mut r).is_ok() {
            let _ = c.SetBounds(r);
        }
        let _ = c.SetIsVisible(true);
    }
}

/// Puts a message for the page in the queue; any thread.
fn send(json: String) {
    lock(&OUTBOX).push(json);
    post(WM_SEND);
}

/// This window, when it is there.
fn this_window() -> Option<HWND> {
    let h = WINDOW.load(Ordering::Acquire);
    (h != 0).then_some(HWND(h as *mut _))
}

fn post(msg: u32) {
    let h = WINDOW.load(Ordering::Acquire);
    if h != 0 {
        // SAFETY: a message to this program's window, which any thread may post.
        let _ = unsafe { PostMessageW(Some(HWND(h as *mut _)), msg, WPARAM(0), LPARAM(0)) };
    }
}

/// The queue to the page, on the window's thread.
fn drain() {
    let Some((_, webview)) = view() else { return };
    let items = std::mem::take(&mut *lock(&OUTBOX));
    for json in items {
        let h = HSTRING::from(json);
        // SAFETY: the view of this window, on its thread; the string lives through the call.
        let _ = unsafe { webview.PostWebMessageAsJson(PCWSTR(h.as_ptr())) };
    }
}

fn error(text: &str) -> String {
    format!(r#"{{"kind":"error","text":{}}}"#, json_str(text))
}

fn later(what: Later) {
    lock(&LATER).push(what);
    post(WM_LATER);
}

/// What waited for `WM_LATER`, on the window's thread, outside the page's own message.
fn do_later(hwnd: HWND) {
    let items = std::mem::take(&mut *lock(&LATER));
    for item in items {
        match item {
            Later::Pick { key, current } if key == "Icon" => {
                if let Some(path) = pick(hwnd, &key, &current) {
                    send(icon_changed(hwnd, Some(Path::new(&path))));
                }
            }
            Later::IconReset => send(icon_changed(hwnd, None)),
            Later::Pick { key, current } => {
                if let Some(path) = pick(hwnd, &key, &current) {
                    send(format!(r#"{{"kind":"picked","key":{},"path":{}}}"#, json_str(&key), json_str(&path)));
                }
            }
            Later::Shortcut { start, remove } => send(shortcut(start, remove)),
            Later::Installed { dir } => installed(&dir),
            Later::PickSetup => {
                let near = setup_dir().parent().map(|p| p.display().to_string()).unwrap_or_default();
                if let Some(path) = pick(hwnd, "Setup", &near) {
                    match setup_target(Path::new(&path)) {
                        Ok(dir) => {
                            *lock(&SETUP_TO) = Some(dir);
                            send(setup_dir_json());
                        }
                        Err(text) => send(error(&text)),
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------
// WebView2

fn start_webview(hwnd: HWND) -> Result<()> {
    let data = HSTRING::from(paths().webview.as_path());
    let made: ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler = EnvironmentMade { hwnd }.into();
    // SAFETY: WebView2's loader, with strings and a handler that live through the call.
    unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), PCWSTR(data.as_ptr()), None::<&ICoreWebView2EnvironmentOptions>, &made) }
}

/// No WebView2: said, with what starts the title without the window; the photograph only writes why.
fn no_webview(hwnd: HWND, why: &str) {
    if let Some(png) = &args().shot {
        let _ = fs::write(format!("{}.txt", png.display()), format!("WebView2 did not start: {why}\n"));
    } else if it() {
        say(&format!(
            "La pagina di questa finestra ha bisogno di Edge WebView2 Runtime (Windows 11 ce l'ha; su Windows 10 va installato), \
             e non è partito: {why}\n\nSenza la finestra, scripts\\launcher.ps1 -Run avvia il gioco con le scelte tenute \
             (README.md, How to run it)."
        ));
    } else {
        say(&format!(
            "This window's page needs the Edge WebView2 Runtime (Windows 11 has it; Windows 10 needs it installed), \
             and it did not start: {why}\n\nWithout the window, scripts\\launcher.ps1 -Run starts the title with the choices kept \
             (README.md, How to run it)."
        ));
    }
    // SAFETY: this window, on its thread.
    let _ = unsafe { DestroyWindow(hwnd) };
}

#[implement(ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler)]
struct EnvironmentMade {
    hwnd: HWND,
}

impl ICoreWebView2CreateCoreWebView2EnvironmentCompletedHandler_Impl for EnvironmentMade_Impl {
    fn Invoke(&self, errorcode: HRESULT, result: Ref<ICoreWebView2Environment>) -> Result<()> {
        let r = errorcode.ok().and_then(|()| result.ok().cloned()).and_then(|env| {
            let made: ICoreWebView2CreateCoreWebView2ControllerCompletedHandler = ControllerMade { hwnd: self.hwnd }.into();
            // SAFETY: the environment just made, for this window, with a handler it keeps.
            unsafe { env.CreateCoreWebView2Controller(self.hwnd, &made) }
        });
        if let Err(e) = r {
            no_webview(self.hwnd, &e.message());
        }
        Ok(())
    }
}

#[implement(ICoreWebView2CreateCoreWebView2ControllerCompletedHandler)]
struct ControllerMade {
    hwnd: HWND,
}

impl ICoreWebView2CreateCoreWebView2ControllerCompletedHandler_Impl for ControllerMade_Impl {
    fn Invoke(&self, errorcode: HRESULT, result: Ref<ICoreWebView2Controller>) -> Result<()> {
        let r = errorcode.ok().and_then(|()| result.ok().cloned()).and_then(|c| show_page(self.hwnd, c));
        if let Err(e) = r {
            no_webview(self.hwnd, &e.message());
        }
        Ok(())
    }
}

fn show_page(hwnd: HWND, controller: ICoreWebView2Controller) -> Result<()> {
    let debug = cfg!(debug_assertions);
    // SAFETY: the controller and view just made for this window, on its thread; handlers they keep.
    unsafe {
        let webview = controller.CoreWebView2()?;
        if let Ok(c2) = controller.cast::<ICoreWebView2Controller2>() {
            let (r, g, b) = BACKGROUND;
            c2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: r, G: g, B: b })?;
        }
        // A program's window, not a browser: no menus, keys, zoom or tools of a browser (but in a
        // debug build, to look inside).
        let s = webview.Settings()?;
        s.SetIsStatusBarEnabled(false)?;
        s.SetAreDefaultContextMenusEnabled(debug)?;
        s.SetAreDevToolsEnabled(debug)?;
        s.SetIsZoomControlEnabled(false)?;
        // Settings › Text size: Ctrl+wheel stays off, the factor is set here only.
        let _ = controller.SetZoomFactor(f64::from(ZOOM.load(Ordering::Relaxed)) / 100.0);
        s.SetIsBuiltInErrorPageEnabled(false)?;
        if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
            s3.SetAreBrowserAcceleratorKeysEnabled(debug)?;
        }
        let mut token = 0i64;
        let said: ICoreWebView2WebMessageReceivedEventHandler = PageSaid.into();
        webview.add_WebMessageReceived(&said, &mut token)?;
        let going: ICoreWebView2NavigationStartingEventHandler = Navigating.into();
        webview.add_NavigationStarting(&going, &mut token)?;
        let new_window: ICoreWebView2NewWindowRequestedEventHandler = NoNewWindow.into();
        webview.add_NewWindowRequested(&new_window, &mut token)?;
        VIEW.with_borrow_mut(|v| *v = Some((controller.clone(), webview.clone())));
        fit(hwnd, false);
        let page = HSTRING::from(crate::page());
        webview.NavigateToString(PCWSTR(page.as_ptr()))?;
    }
    Ok(())
}

/// A string Windows or WebView2 made for us, taken and freed.
fn take_string(p: PWSTR) -> String {
    if p.is_null() {
        return String::new();
    }
    // SAFETY: a string allocated with CoTaskMemAlloc and handed over; freed once here.
    unsafe {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

#[implement(ICoreWebView2WebMessageReceivedEventHandler)]
struct PageSaid;

impl ICoreWebView2WebMessageReceivedEventHandler_Impl for PageSaid_Impl {
    fn Invoke(&self, _sender: Ref<ICoreWebView2>, args: Ref<ICoreWebView2WebMessageReceivedEventArgs>) -> Result<()> {
        let mut p = PWSTR::null();
        // SAFETY: the event's arguments, for the time of the event.
        unsafe { args.ok()?.TryGetWebMessageAsString(&mut p)? };
        on_message(&take_string(p));
        Ok(())
    }
}

/// The page goes nowhere: only the page itself (data:, about:) is let through.
#[implement(ICoreWebView2NavigationStartingEventHandler)]
struct Navigating;

impl ICoreWebView2NavigationStartingEventHandler_Impl for Navigating_Impl {
    fn Invoke(&self, _sender: Ref<ICoreWebView2>, args: Ref<ICoreWebView2NavigationStartingEventArgs>) -> Result<()> {
        let args = args.ok()?;
        let mut p = PWSTR::null();
        // SAFETY: the event's arguments, for the time of the event.
        unsafe {
            args.Uri(&mut p)?;
            let uri = take_string(p);
            if !(uri.starts_with("data:") || uri.starts_with("about:")) {
                args.SetCancel(true)?;
            }
        }
        Ok(())
    }
}

/// No other windows either.
#[implement(ICoreWebView2NewWindowRequestedEventHandler)]
struct NoNewWindow;

impl ICoreWebView2NewWindowRequestedEventHandler_Impl for NoNewWindow_Impl {
    fn Invoke(&self, _sender: Ref<ICoreWebView2>, args: Ref<ICoreWebView2NewWindowRequestedEventArgs>) -> Result<()> {
        // SAFETY: the event's arguments, for the time of the event.
        unsafe { args.ok()?.SetHandled(true) }
    }
}

// ---------------------------------------------------------------------------------------------
// What the page asks

fn on_message(text: &str) {
    let (what, rest) = text.split_once('\n').unwrap_or((text, ""));
    match what {
        "hello" => hello(),
        "save" => {
            let p = &paths().settings;
            send(match write_whole(p, rest) {
                Ok(()) => r#"{"kind":"saved"}"#.to_string(),
                Err(e) => error(&format!("The choices could not be kept in {}: {e}", p.display())),
            });
        }
        "view" => {
            let _ = write_whole(&paths().view, rest);
        }
        "facts" => run_job(&FACTS, facts_now),
        // Search again: the copy found before is forgotten (launcher.ps1 keeps it in
        // %LOCALAPPDATA%\hle\game-found.txt), then looked for anew.
        "forgetFound" => {
            if let Some(kept) = paths().logs.parent() {
                let _ = fs::remove_file(kept.join("game-found.txt"));
            }
            run_job(&FACTS, facts_now);
        }
        "memory" => run_job(&MEMORY, memory_now),
        "caches" => run_job(&CACHES, caches_now),
        "nvHeap" => run_job(&NV_HEAP, nv_heap_now),
        "nvHeapSet" => nv_heap_change(true),
        "nvHeapRemove" => nv_heap_change(false),
        // Not while a start runs (the count runs hle.exe too), nor for a photograph: answered with
        // no count.
        "plan" => {
            if lock(&RUN).pid == 0 && args().shot.is_none() {
                run_job(&PLAN, plan_now);
            } else {
                send(r#"{"kind":"plan","plan":null}"#.to_string());
            }
        }
        "emptyCaches" => empty_caches(),
        // Not for a photograph: no network there.
        "updateCheck" => {
            if args().shot.is_none() {
                run_job(&UPDATE_CHECK, update_check_now);
            }
        }
        "updateNow" => update_now(false),
            "buildEngine" => update_now(true),
        // The setup (this exe opened by itself, outside a copy).
        "setupFacts" => {
            if paths().repo.is_none() && args().shot.is_none() {
                run_job(&SETUP_FACTS, setup_facts_now);
            }
        }
        "setupInstall" => setup_install(),
        // Change folder / back to the usual one (not while installing).
        "setupPick" => {
            if paths().repo.is_none() && !lock(&BUSY).updating {
                later(Later::PickSetup);
            }
        }
        "setupDefault" => {
            if !lock(&BUSY).updating {
                *lock(&SETUP_TO) = None;
                send(setup_dir_json());
            }
        }
        // The Saves tab: `saves\n<Extra settings>\n<settings file>`, `savesBackup\n<data>\n<title>`,
        // `savesCopy\n<from>\n<data>\n<title>`, `savesRestore\n<backup>\n<data>\n<title>`, `savesOpen\n<folder>`.
        "saves" => {
            let (more, config) = rest.split_once('\n').unwrap_or((rest, ""));
            saves_job(more.to_string(), config.trim().to_string(), None);
        }
        "savesBackup" | "savesCopy" | "savesRestore" | "savesSlotMove" | "savesSlotPut" | "savesUndo" => saves_change(what, rest),
        "savesOpen" => saves_open(rest.trim()),
        "setupOpen" => later(Later::Installed { dir: setup_dir() }),
        // Uninstall (the page asked first): not while the game runs, only for a ready-made copy.
        "uninstall" => {
            if lock(&RUN).pid != 0 {
                send(error("Not while the game runs: quit it first."));
            } else if let Some(repo) = paths().repo.clone().filter(|r| ready_made(r)) {
                match start_uninstall(&repo) {
                    Ok(()) => post(WM_CLOSE),
                    Err(text) => send(error(&text)),
                }
            }
        }
        "ffx" => get_ffx(),
        "dlss" => get_dlss(),
        "get" => get_thing(rest.trim()),
        "pagefile" => set_pagefile(rest),
        "list" => list_settings(),
        "output" => output(rest),
        "pick" => {
            let (key, current) = rest.split_once('\n').unwrap_or((rest, ""));
            if matches!(key, "Exe" | "Config" | "FidelityFX" | "Icon") {
                later(Later::Pick { key: key.to_string(), current: current.to_string() });
            }
        }
        // shortcut [\n desktop|start [\n make|remove]]: the desktop's made when nothing is said.
        "shortcut" => {
            let mut w = rest.lines().map(str::trim);
            let start = w.next() == Some("start");
            let remove = w.next() == Some("remove");
            later(Later::Shortcut { start, remove });
        }
        "shortcutGet" => send(shortcuts_state()),
        "iconReset" => later(Later::IconReset),
        "start" => start(false),
        "preload" => start(true),
        "stop" => stop(),
        "open" => open(rest.trim()),
        "keepLogsPlan" => keep_logs_job(rest, false),
        "zoom" => {
            if let Some(h) = this_window() {
                set_zoom(h, rest);
            }
        }
        "windowGet" => window_state(),
        "windowRemember" => window_remember(rest.trim() != "0"),
        "windowCenter" => {
            if let Some(h) = this_window() {
                window_center(h);
            }
        }
        "keepLogsNow" => keep_logs_job(rest, true),
        // Is a game open that this window did not start (an earlier window's)?
        "gameOpen" => send(format!(r#"{{"kind":"gameOpen","open":{}}}"#, lock(&RUN).pid == 0 && hle_private_bytes().is_some())),
        "labGet" => send(lab_state(None)),
        "picGet" => send(picture_state(None)),
        "picSet" => {
            let (key, value) = rest.split_once('\n').unwrap_or((rest, ""));
            send(picture_state(Some(picture_set(key.trim(), value.trim()))));
        }
        "labSet" => {
            let (key, value) = rest.split_once('\n').unwrap_or((rest, ""));
            send(lab_state(Some(lab_set(key.trim(), value.trim()))));
        }
        "shown" => photograph(rest),
        // Make the log pack (Lab › Send a test, Settings › Logs and help; logpack.rs): the last start's files, cleaned, in a zip on
        // the Desktop for the tester to send by hand. Not while the game runs, nor for a photograph.
        "logPack" if args().shot.is_none() => log_pack(),
        _ => {}
    }
}

/// Makes the log pack on its own thread, tells the page, and shows the zip in Explorer.
fn log_pack() {
    if lock(&RUN).pid != 0 {
        return send(error("Not while the game runs: quit it first."));
    }
    let Some(log) = lock(&RUN).log.clone().or_else(|| newest_log(&paths().logs)) else {
        return send(r#"{"kind":"logPack","ok":false,"text":"No start of the game to pack yet."}"#.to_string());
    };
    let to = desktop().filter(|d| d.is_dir()).unwrap_or_else(|| paths().logs.clone());
    let (scrub, about) = (log_scrub(), log_about());
    thread::spawn(move || {
        match crate::logpack::make(&to, &paths().logs, &log, &scrub, &about) {
            Ok((zip, bytes)) => {
                send(format!(r#"{{"kind":"logPack","ok":true,"path":{},"kb":{}}}"#, json_path(&zip), bytes.div_ceil(1024)));
                let _ = Command::new("explorer.exe")
                    .raw_arg(format!("/select,\"{}\"", zip.display()))
                    .stdin(Stdio::null())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .spawn();
            }
            Err(text) => send(format!(r#"{{"kind":"logPack","ok":false,"text":{}}}"#, json_str(&text))),
        }
    });
}

/// What is taken out of a log before it is packed: this PC's folders and names (logpack.rs).
fn log_scrub() -> crate::logpack::Scrub {
    let settings = fs::read_to_string(&paths().settings).unwrap_or_default();
    let game = crate::setting(&settings, "Exe").map(PathBuf::from).and_then(|e| e.parent().map(Path::to_path_buf));
    crate::logpack::Scrub::here(paths().repo.as_deref(), game.as_deref())
}

/// The note packed with the logs, with the Lab settings the game has now (lab.rs): a tester's
/// choice goes with what it did.
fn log_about() -> String {
    let p = paths();
    let engine = crate::read_choices(&p.settings, p.settings_given)
        .map(|s| crate::lab::engine_changed(&format!("{};{}", choice(&s, "LabEngine"), choice(&s, "More"))))
        .unwrap_or_default();
    let lab = match game_settings_file() {
        Ok(f) => {
            let mut changed = crate::lab::changed(&fs::read_to_string(f).unwrap_or_default());
            changed.extend(engine);
            if changed.is_empty() { "none".to_owned() } else { changed.join("; ") }
        }
        Err(_) if !engine.is_empty() => format!("no settings file yet; {}", engine.join("; ")),
        Err(_) => "no settings file yet".to_owned(),
    };
    format!(
        "hle-launcher {} ({COMMIT})\r\nMade by Make the log pack (Lab or Settings), cleaned on the tester's PC.\r\nLab: {lab}\r\n",
        env!("HLE_LAUNCHER_VERSION")
    )
}

/// The game's own settings file (`<data>\<title>\settings.ini`, beside its saves) for the
/// choices as they stand, or why there is none yet.
fn game_settings_file() -> std::result::Result<PathBuf, String> {
    let p = paths();
    let settings = crate::read_choices(&p.settings, p.settings_given)?;
    let mut more = choice(&settings, "More");
    let dir = choice(&settings, "DataDir");
    if !dir.is_empty() {
        more = format!("{more};HLE_DATA_DIR={dir}");
    }
    let (data, _) = crate::saves::data_dir(&more, config_file(&choice(&settings, "Config")).as_deref(), &local_dir());
    match title_in(&data) {
        Some(title) => Ok(data.join(title).join("settings.ini")),
        None => Err(format!(
            "No game folder in {} yet: the game makes its settings file at its first start. Start it once, then come back.",
            data.display()
        )),
    }
}

/// The Lab as it stands, for the page: the file, its values, whether the game runs (then nothing
/// is changed), and how the last change went.
fn lab_state(said: Option<std::result::Result<String, String>>) -> String {
    let running = lock(&RUN).pid != 0;
    let (file, values, why) = match game_settings_file() {
        Ok(f) => {
            let text = fs::read_to_string(&f).unwrap_or_default();
            let v = crate::lab::values(&text)
                .into_iter()
                .map(|(k, v)| format!("{}:{}", json_str(&k), json_str(&v)))
                .collect::<Vec<_>>()
                .join(",");
            (json_path(&f), v, "null".to_owned())
        }
        Err(e) => ("null".to_owned(), String::new(), json_str(&e)),
    };
    let said = match said {
        Some(Ok(t)) => format!(r#"{{"text":{},"level":"ok"}}"#, json_str(&t)),
        Some(Err(t)) => format!(r#"{{"text":{},"level":"bad"}}"#, json_str(&t)),
        None => "null".to_owned(),
    };
    let own = game_settings_file().map(|f| title_values(&f)).unwrap_or_else(|_| "{}".to_owned());
    format!(r#"{{"kind":"lab","file":{file},"values":{{{values}}},"own":{own},"why":{why},"running":{running},"said":{said}}}"#)
}

/// The game's own values the engine wrote beside its settings file at a start
/// (`title-values-<console>.ini`), for the page: `{"series-x":{key:value…},"series-s":{…}}`,
/// a console with no file left out.
fn title_values(settings_file: &Path) -> String {
    let Some(dir) = settings_file.parent() else { return "{}".to_owned() };
    let mut out = Vec::new();
    for console in ["series-x", "series-s"] {
        let Ok(text) = fs::read_to_string(dir.join(format!("title-values-{console}.ini"))) else { continue };
        let pairs = crate::sysinfo::key_values(&text)
            .into_iter()
            .map(|(k, v)| format!("{}:{}", json_str(&k), json_str(&v)))
            .collect::<Vec<_>>()
            .join(",");
        out.push(format!("{}:{{{pairs}}}", json_str(console)));
    }
    format!("{{{}}}", out.join(","))
}

/// Sets one Lab setting in the game's settings file, with the game closed.
fn lab_set(key: &str, value: &str) -> std::result::Result<String, String> {
    if lock(&RUN).pid != 0 {
        return Err("The game is running: close it first (it keeps its own copy of the settings).".to_owned());
    }
    if !crate::lab::allowed(key, value) {
        return Err(format!("{key} does not take {value}."));
    }
    let file = game_settings_file()?;
    let text = fs::read_to_string(&file).unwrap_or_default();
    write_whole(&file, &crate::lab::set(&text, key, value)).map_err(|e| format!("{} not written: {e}", file.display()))?;
    Ok(if value == "default" { format!("{key}: back to the game's own") } else { format!("{key} = {value}: from the next start") })
}

/// The game's settings that rebuild its shaders in game (lab.rs `PICTURE`), as they stand in its
/// settings file, for the Graphics tab: rows, values, whether the game runs, the last change.
fn picture_state(said: Option<std::result::Result<String, String>>) -> String {
    let running = lock(&RUN).pid != 0;
    let (file, values, why) = match game_settings_file() {
        Ok(f) => {
            let text = fs::read_to_string(&f).unwrap_or_default();
            let v = crate::lab::values_in(&text, crate::lab::PICTURE_SECTION)
                .into_iter()
                .filter(|(k, _)| crate::lab::PICTURE.iter().any(|(p, ..)| p == k))
                .map(|(k, v)| format!("{}:{}", json_str(&k), json_str(&v)))
                .collect::<Vec<_>>()
                .join(",");
            (json_path(&f), v, "null".to_owned())
        }
        Err(e) => ("null".to_owned(), String::new(), json_str(&e)),
    };
    let said = match said {
        Some(Ok(t)) => format!(r#"{{"text":{},"level":"ok"}}"#, json_str(&t)),
        Some(Err(t)) => format!(r#"{{"text":{},"level":"bad"}}"#, json_str(&t)),
        None => "null".to_owned(),
    };
    let rows = crate::lab::PICTURE
        .iter()
        .map(|(key, label, about, vs)| {
            let vs = vs.iter().map(|v| json_str(v)).collect::<Vec<_>>().join(",");
            format!(r#"{{"key":{},"label":{},"about":{},"values":[{vs}]}}"#, json_str(key), json_str(label), json_str(about))
        })
        .collect::<Vec<_>>()
        .join(",");
    let own = game_settings_file().map(|f| title_values(&f)).unwrap_or_else(|_| "{}".to_owned());
    format!(
        r#"{{"kind":"pic","rows":[{rows}],"file":{file},"values":{{{values}}},"own":{own},"why":{why},"running":{running},"said":{said}}}"#
    )
}

/// Sets one of those in the game's settings file, with the game closed: the F10 menu writes the
/// same line in game, the last change counts.
fn picture_set(key: &str, value: &str) -> std::result::Result<String, String> {
    if lock(&RUN).pid != 0 {
        return Err("The game is running: change it in the F10 menu, or close the game first.".to_owned());
    }
    if !crate::lab::picture_allowed(key, value) {
        return Err(format!("{key} does not take {value}."));
    }
    let file = game_settings_file()?;
    let text = fs::read_to_string(&file).unwrap_or_default();
    write_whole(&file, &crate::lab::set_in(&text, crate::lab::PICTURE_SECTION, key, value))
        .map_err(|e| format!("{} not written: {e}", file.display()))?;
    Ok(if value == "default" { format!("{key}: back to the game's own") } else { format!("{key} = {value}: from the next start") })
}

/// Written whole: a new file renamed over the old one, as `launcher.ps1` does.
fn write_whole(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let new = PathBuf::from(format!("{}.new", path.display()));
    fs::write(&new, text)?;
    fs::rename(&new, path)
}

/// What the page starts from: the kept choices, where things are, the last start.
fn hello() {
    let p = paths();
    let a = args();
    let settings = fs::read_to_string(&p.settings).ok();
    let view = fs::read_to_string(&p.view).unwrap_or_default();
    let shot = match &a.shot {
        Some(_) => format!(r#"{{"page":{},"expert":{}}}"#, json_str(&a.page), a.expert),
        None => "null".to_string(),
    };
    let (running, last) = {
        let mut run = lock(&RUN);
        if run.log.is_none() {
            run.log = newest_log(&p.logs);
        }
        (run.pid != 0, run.log.clone())
    };
    let last = match &last {
        // How that game went, read again from its log (not while it runs: it is still writing).
        Some(log) => {
            let report = if running { None } else { crate::report::read(log) }
                .map_or("null".to_owned(), |r| crate::report::json(&r, &crate::report::path_beside(log)));
            format!(r#"{{"log":{},"tail":{},"report":{report}}}"#, json_path(log), json_lines(&read_tail(log, 10)))
        }
        None => "null".to_string(),
    };
    send(format!(
        r#"{{"kind":"init","settings":{},"settingsPath":{},"repo":{},"logs":{},"view":{},"version":{},"commit":{},"shot":{shot},"running":{running},"last":{last},"shortcut":{},"icon":{},"readyMade":{},"setup":{},"pc":{},"changelog":{}}}"#,
        settings.as_deref().map_or("null".to_string(), json_str),
        json_path(&p.settings),
        p.repo.as_deref().map_or("null".to_string(), json_path),
        json_path(&p.logs),
        json_str(&view),
        json_str(env!("HLE_LAUNCHER_VERSION")),
        json_str(COMMIT),
        shortcut_there().as_deref().map_or("null".to_string(), json_path),
        icon_there().as_deref().map_or("null".to_string(), json_path),
        p.repo.as_deref().is_some_and(ready_made),
        if p.repo.is_none() {
            setup_dir_fields()
        } else {
            "null".to_string()
        },
        pc_values(),
        p.repo.as_deref().map_or("[]".to_string(), |r| changelog_json(&fs::read_to_string(r.join("CHANGELOG.md")).unwrap_or_default())),
    ));
}

/// CHANGELOG.md as its versions, newest first, for the Version tab and Home's What's new: each `## `
/// heading (date and name) with the `- ` lines under it; an indented line goes on with the line above
/// (as launcher.ps1's Get-Changelog reads it).
fn changelog_versions(text: &str) -> Vec<(String, Vec<String>)> {
    let mut out: Vec<(String, Vec<String>)> = Vec::new();
    for line in text.lines() {
        let line = line.trim_end();
        if let Some(head) = line.strip_prefix("## ") {
            out.push((head.trim().to_string(), Vec::new()));
        } else if let Some((_, items)) = out.last_mut() {
            let t = line.trim_start();
            if let Some(item) = t.strip_prefix("- ").or_else(|| t.strip_prefix("* ")) {
                items.push(item.trim().to_string());
            } else if !t.is_empty()
                && line.starts_with(char::is_whitespace)
                && let Some(prev) = items.last_mut()
            {
                prev.push(' ');
                prev.push_str(t);
            }
        }
    }
    out
}

fn changelog_json(text: &str) -> String {
    let v = changelog_versions(text);
    format!(
        "[{}]",
        v.iter()
            .map(|(head, items)| format!(r#"{{"head":{},"items":{}}}"#, json_str(head), json_lines(items)))
            .collect::<Vec<_>>()
            .join(",")
    )
}

/// What an Automatic choice comes to on this PC (`sysinfo`): the card's own memory, the HDR screen,
/// Windows' languages, and what controls.ini says, where the engine looks for it.
fn pc_values() -> String {
    let p = paths();
    let mut controls = Vec::new();
    if let Ok(v) = std::env::var("HLE_CONTROLS_INI")
        && !v.trim().is_empty()
    {
        controls.push(PathBuf::from(v.trim()));
    }
    if let Some(repo) = p.repo.as_deref() {
        let target = repo.join("target");
        controls.push(target.join("controls.ini"));
        controls.push(target.join("data").join("7952987A").join("controls.ini"));
        for b in ["release", "diag"] {
            controls.push(target.join(b).join("controls.ini"));
        }
    }
    if let Ok(f) = game_settings_file()
        && let Some(dir) = f.parent()
    {
        controls.push(dir.join("controls.ini"));
    }
    let (camera, keys) = crate::sysinfo::controls_values(&controls);
    let opt = |v: Option<String>| v.as_deref().map_or("null".to_string(), json_str);
    let (hdr, nits) = crate::sysinfo::hdr_screen().map_or(("null".to_string(), 0), |(h, n)| (h.to_string(), n));
    let (vendor, card_mb) = crate::sysinfo::card();
    let name = crate::sysinfo::card_name();
    let rtx = crate::sysinfo::dlss_card(vendor, &name);
    format!(
        r#"{{"cardMB":{card_mb},"vendor":{vendor},"rtx":{rtx},"hdr":{hdr},"nits":{nits},"ui":{},"locale":{},"camera":{},"keyDriving":{},{}}}"#,
        json_str(&crate::sysinfo::ui_language()),
        json_str(&crate::sysinfo::locale()),
        opt(camera),
        opt(keys),
        pc_parts(vendor, card_mb, &name, p.repo.as_deref())
    )
}

/// The rest of what the presets read of this PC (`sysinfo`), as fields of the page's `pc`: the card's
/// name and family, the processor, the RAM, the main screen, the fixed disks (the one the game is on
/// first), and where each part falls.
fn pc_parts(vendor: u32, card_mb: u64, name: &str, repo: Option<&Path>) -> String {
    let (family, rt) = crate::sysinfo::card_family(vendor, name);
    let cpu = crate::sysinfo::cpu();
    let ram_mb = crate::sysinfo::ram_mb();
    let (w, hgt, hz) = crate::sysinfo::main_display();
    let mut disks = crate::sysinfo::disks();
    let game_root = repo.and_then(|r| r.components().next()).map(|c| c.as_os_str().to_string_lossy().to_ascii_uppercase()).unwrap_or_default();
    disks.sort_by_key(|d| !d.root.to_ascii_uppercase().starts_with(&game_root) || game_root.is_empty());
    let game_disk = disks.first().filter(|d| !game_root.is_empty() && d.root.to_ascii_uppercase().starts_with(&game_root)).map_or("", |d| d.kind);
    let t = crate::sysinfo::tiers(card_mb, rt, &cpu, ram_mb, hz, game_disk);
    let disks_json = disks
        .iter()
        .map(|d| {
            format!(
                r#"{{"root":{},"kind":{},"freeGB":{},"totalGB":{},"game":{}}}"#,
                json_str(&d.root),
                json_str(d.kind),
                d.free_gb,
                d.total_gb,
                !game_root.is_empty() && d.root.to_ascii_uppercase().starts_with(&game_root)
            )
        })
        .collect::<Vec<_>>()
        .join(",");
    format!(
        r#""cardName":{},"family":{},"rt":{rt},"cpu":{{"name":{},"cores":{},"threads":{},"l3MB":{},"l3Count":{},"x3d":{}}},"ramMB":{ram_mb},"display":{{"w":{w},"h":{hgt},"hz":{hz}}},"disks":[{disks_json}],"tiers":{{"gpu":{},"cpu":{},"ram":{},"screen":{},"disk":{}}}"#,
        json_str(name),
        json_str(family),
        json_str(&cpu.name),
        cpu.cores,
        cpu.threads,
        cpu.l3_mb,
        cpu.l3_count,
        cpu.x3d(),
        json_str(t.gpu),
        json_str(t.cpu),
        json_str(t.ram),
        json_str(t.screen),
        json_str(t.disk)
    )
}

// ---------------------------------------------------------------------------------------------
// The setup: this exe opened by itself (no scripts\launcher.ps1 above it, as the release's
// hle-d3d12-amd-setup.exe is): it installs the newest ready-made copy into its folder, makes the desktop
// shortcut, and opens that copy's launcher, which gets the rest by itself.

/// The folder picked with Change folder, when one was (else the usual one).
static SETUP_TO: Mutex<Option<PathBuf>> = Mutex::new(None);

/// The folder name a copy gets inside the folder picked.
const SETUP_NAME: &str = "hle-d3d12-amd";

/// The usual folder: `%LOCALAPPDATA%\Programs\hle-d3d12-amd` (no administrator rights needed).
fn setup_default_dir() -> PathBuf {
    let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    local.join("Programs").join(SETUP_NAME)
}

/// Where the setup installs: the folder picked with Change folder, else the usual one.
/// `HLE_SETUP_DIR` names another folder, for a test (and then no desktop shortcut is made).
fn setup_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("HLE_SETUP_DIR").filter(|d| !d.is_empty()) {
        return PathBuf::from(d);
    }
    lock(&SETUP_TO).clone().unwrap_or_else(setup_default_dir)
}

/// The folder a pick installs into: the folder picked when it is named hle-d3d12-amd already, else
/// hle-d3d12-amd inside it (the copy never mixes with what the folder holds). Refused when this
/// program cannot write there without administrator rights (Program Files, a drive's root on some
/// PCs, a read-only drive).
fn setup_target(picked: &Path) -> std::result::Result<PathBuf, String> {
    let named = picked.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(SETUP_NAME));
    let dir = if named { picked.to_path_buf() } else { picked.join(SETUP_NAME) };
    let existed = dir.is_dir();
    let probe = dir.join(".hle-setup-write-test");
    let ok = fs::create_dir_all(&dir).and_then(|_| fs::write(&probe, b"x")).is_ok();
    let _ = fs::remove_file(&probe);
    if !existed {
        let _ = fs::remove_dir(&dir);
    }
    if ok {
        Ok(dir)
    } else {
        Err(format!(
            "Windows does not let this program write in {} without administrator rights: pick another folder (on another drive too).",
            picked.display()
        ))
    }
}

/// The setup's folder as the page shows it: where, whether a copy is there, whether it was picked.
fn setup_dir_fields() -> String {
    let dir = setup_dir();
    format!(
        r#"{{"dir":{},"installed":{},"picked":{}}}"#,
        json_path(&dir),
        dir.join("release.json").is_file(),
        lock(&SETUP_TO).is_some()
    )
}

fn setup_dir_json() -> String {
    format!(r#"{{"kind":"setupDir","setup":{}}}"#, setup_dir_fields())
}

/// The newest release and this program's own SHA-256 (`setup::facts`).
fn setup_facts_now() -> String {
    let me = std::env::current_exe().unwrap_or_default();
    format!(r#"{{"kind":"setupFacts","facts":{}}}"#, crate::setup::facts(&me))
}

/// An install's progress and lines, sent to the page as Update now's are.
struct SetupTell {
    lines: Vec<String>,
    state: String,
}

impl SetupTell {
    fn send_state(&self) {
        let from = self.lines.len().saturating_sub(UPDATE_LINES);
        send(format!(r#"{{"kind":"updateProgress","state":{},"lines":{}}}"#, self.state, json_lines(&self.lines[from..])));
    }
}

impl crate::setup::Tell for SetupTell {
    fn progress(&mut self, p: &crate::setup::Progress) {
        self.state = p.json();
        self.send_state();
    }

    fn line(&mut self, text: &str) {
        self.lines.push(text.to_string());
        self.send_state();
    }
}

/// Install: `setup::install` into `setup_dir`, on a thread of its own, its progress sent as it
/// changes (as Update now).
fn setup_install() {
    if paths().repo.is_some() {
        return;
    }
    {
        let mut b = lock(&BUSY);
        if b.updating {
            return;
        }
        b.updating = true;
    }
    let dir = setup_dir();
    send(r#"{"kind":"updateStarted"}"#.to_string());
    thread::spawn(move || {
        let mut tell = SetupTell { lines: Vec::new(), state: "null".to_string() };
        let code = match crate::setup::install(&dir, &mut tell) {
            Ok(()) => 0,
            Err(_) => 1,
        };
        let tail = tell.lines[tell.lines.len().saturating_sub(60)..].to_vec();
        lock(&BUSY).updating = false;
        send(format!(r#"{{"kind":"updateDone","code":{code},"lines":{}}}"#, json_lines(&tail)));
        if code == 0 {
            later(Later::Installed { dir });
        }
    });
}

/// Installed: the desktop shortcut to the copy's launcher (made again: it is the new copy's), that
/// launcher started, this window closed.
fn installed(dir: &Path) {
    let exe = dir.join("target").join("release").join("hle-launcher.exe");
    if !exe.is_file() {
        return send(error(&format!("{} is not there: install again.", exe.display())));
    }
    let test = std::env::var_os("HLE_SETUP_DIR").is_some_and(|d| !d.is_empty());
    if !test {
        // The desktop's and the Start menu's (found by Windows' search).
        for folder in [desktop(), programs()].into_iter().flatten() {
            let _ = fs::create_dir_all(&folder);
            let _ = write_shortcut(&folder.join(SHORTCUT), &exe, dir, "");
        }
    }
    if !test {
        let _ = register_installed(dir);
    }
    // The window is one (another_is_open): the installed launcher waits for this one to close.
    match Command::new(&exe).arg("-After").arg(std::process::id().to_string()).current_dir(dir).spawn() {
        Ok(_) => post(WM_CLOSE),
        Err(e) => send(error(&format!("Installed, but {} did not start ({e}): open it from the desktop shortcut.", exe.display()))),
    }
}

// ---------------------------------------------------------------------------------------------
// Uninstall: a ready-made copy's entry in Windows' installed apps (per user, no administrator
// rights), and its removal: the folder, the desktop shortcut that opens it, the entry. What the
// player made is kept: saves, settings, caches, logs and save backups (%LOCALAPPDATA%\hle).

/// The entry's key, under HKEY_CURRENT_USER.
const UNINSTALL_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\hle-d3d12-amd");

/// A ready-made copy (what the setup installs): its release.json and launcher, and no Git. A source
/// folder (a clone, a worktree) is never one, so it is never removed.
fn ready_made(dir: &Path) -> bool {
    dir.join("release.json").is_file()
        && dir.join("target").join("release").join("hle-launcher.exe").is_file()
        && !dir.join(".git").exists()
}

/// The copy's version, from its release.json.
fn copy_version(dir: &Path) -> String {
    fs::read_to_string(dir.join("release.json"))
        .ok()
        .and_then(|j| json_string_field(&j, "version"))
        .unwrap_or_default()
}

/// The entry in Windows' installed apps for the copy in `dir` (written whole each time).
fn register_installed(dir: &Path) -> std::result::Result<(), String> {
    let exe = dir.join("target").join("release").join("hle-launcher.exe");
    let kb = (dir_bytes(dir, 4) / 1024).min(u64::from(u32::MAX)) as u32;
    let texts = [
        ("DisplayName", "hle-d3d12-amd".to_string()),
        ("DisplayVersion", copy_version(dir)),
        ("Publisher", "hle-d3d12-amd".to_string()),
        ("InstallLocation", dir.display().to_string()),
        ("DisplayIcon", icon_there().unwrap_or_else(|| exe.clone()).display().to_string()),
        ("UninstallString", format!("\"{}\" -Uninstall", exe.display())),
        ("URLInfoAbout", "https://github.com/LibsMQG/hle-d3d12-amd".to_string()),
    ];
    let numbers = [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", kb)];
    // SAFETY: a key of this user's opened for writing, written with buffers that live through the
    // calls, and closed.
    unsafe {
        let mut key = HKEY::default();
        let r = RegCreateKeyExW(HKEY_CURRENT_USER, UNINSTALL_KEY, None, PCWSTR::null(), REG_OPTION_NON_VOLATILE, KEY_SET_VALUE, None, &mut key, None);
        if r.is_err() {
            return Err(format!("the installed-apps entry could not be written ({})", r.0));
        }
        for (name, value) in &texts {
            let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
            let bytes = std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2);
            let _ = RegSetValueExW(key, &HSTRING::from(*name), None, REG_SZ, Some(bytes));
        }
        for (name, value) in &numbers {
            let _ = RegSetValueExW(key, &HSTRING::from(*name), None, REG_DWORD, Some(&value.to_le_bytes()));
        }
        let _ = RegCloseKey(key);
    }
    Ok(())
}

fn unregister_installed() {
    // SAFETY: this user's key, by its fixed name.
    unsafe {
        let _ = RegDeleteTreeW(HKEY_CURRENT_USER, UNINSTALL_KEY);
    }
}

/// The bytes of a folder's files, `depth` folders down at most (the entry's size; a guess is fine).
fn dir_bytes(dir: &Path, depth: u32) -> u64 {
    let Ok(list) = fs::read_dir(dir) else { return 0 };
    list.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() && depth > 0 => dir_bytes(&e.path(), depth - 1),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// A Yes/No box; true for Yes (No is the default button).
fn ask_yes(text: &str) -> bool {
    let text = HSTRING::from(text);
    // SAFETY: a modal box with strings that live through the call.
    unsafe { MessageBoxW(None, PCWSTR(text.as_ptr()), w!("Uninstall hle-d3d12-amd"), MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2) == IDYES }
}

fn uninstall_question(dir: &Path) -> String {
    if it() {
        return format!(
            "Disinstallare hle-d3d12-amd?\n\nSi tolgono: la sua cartella ({}), i suoi collegamenti (desktop e menu Start) e la sua voce tra le app di Windows.\n\n\
             Restano: salvataggi, impostazioni, cache e backup dei salvataggi (in %LOCALAPPDATA%\\hle), e il gioco.",
            dir.display()
        );
    }
    format!(
        "Uninstall hle-d3d12-amd?\n\nRemoved: its folder ({}), its shortcuts (desktop and Start menu) and its entry in Windows' installed apps.\n\n\
         Kept: your saves, settings, caches and save backups (in %LOCALAPPDATA%\\hle), and the game itself.",
        dir.display()
    )
}

/// `-Uninstall` (Windows' installed apps start it so): asks, then hands the removal to a copy of
/// this exe outside the folder (a running exe cannot be removed).
fn uninstall_ask() -> i32 {
    let Some(dir) = paths().repo.clone().filter(|r| ready_made(r)) else {
        say(if it() {
            "Questa non è una copia installata dal setup (niente release.json, o una cartella Git): non è stato tolto niente."
        } else {
            "This is not a copy installed by the setup (no release.json, or a Git folder): nothing was removed."
        });
        return 1;
    };
    if another_is_open() {
        say(if it() {
            "Chiudi prima la finestra del launcher, poi disinstalla di nuovo."
        } else {
            "Close the hle launcher window first, then uninstall again."
        });
        return 1;
    }
    if !ask_yes(&uninstall_question(&dir)) {
        return 0;
    }
    match start_uninstall(&dir) {
        Ok(()) => 0,
        Err(text) => {
            say(&text);
            1
        }
    }
}

/// The removal handed to a copy of this exe in the temporary folder, which waits for this one to end.
fn start_uninstall(dir: &Path) -> std::result::Result<(), String> {
    let me = std::env::current_exe().map_err(|e| format!("Not uninstalled: {e}"))?;
    let helper = std::env::temp_dir().join(format!("hle-d3d12-amd-uninstall-{}.exe", std::process::id()));
    fs::copy(&me, &helper).map_err(|e| format!("Not uninstalled: the remover could not be put in {} ({e}).", helper.display()))?;
    Command::new(&helper)
        .arg("-UninstallNow")
        .arg(dir)
        .arg("-After")
        .arg(std::process::id().to_string())
        .current_dir(std::env::temp_dir())
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Not uninstalled: the remover did not start ({e})."))
}

/// `-UninstallNow <folder>`: the removal, once the launcher has closed: the desktop shortcut that
/// opens this copy, the folder, the installed-apps entry. A folder that is no ready-made copy is left.
fn uninstall_now(dir: &Path) -> i32 {
    // HLE_UNINSTALL_QUIET: no boxes (a test's).
    let quiet = std::env::var_os("HLE_UNINSTALL_QUIET").is_some_and(|v| !v.is_empty());
    let say = |t: &str| {
        if !quiet {
            say(t);
        }
    };
    if !ready_made(dir) {
        say(&format!("{} is not a copy installed by the setup: nothing was removed.", dir.display()));
        return 1;
    }
    // SAFETY: COM for the shortcut's reading, on this thread only.
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
    }
    for lnk in [desktop(), programs()].into_iter().flatten().map(|d| d.join(SHORTCUT)) {
        if shortcut_target(&lnk).is_some_and(|t| {
            // Windows' paths: the same whatever the case.
            let (t, d) = (t.to_string_lossy().to_lowercase(), dir.to_string_lossy().to_lowercase());
            t.starts_with(d.trim_end_matches('\\'))
        }) {
            let _ = fs::remove_file(&lnk);
        }
    }
    // Files a closing program still holds are let go within a moment: tried a few times.
    let mut last = None;
    for _ in 0..10 {
        match fs::remove_dir_all(dir) {
            Ok(()) => {
                last = None;
                break;
            }
            Err(e) if !dir.exists() => {
                let _ = e;
                last = None;
                break;
            }
            Err(e) => {
                last = Some(e);
                thread::sleep(Duration::from_millis(500));
            }
        }
    }
    if let Some(e) = last {
        say(&format!(
            "Not all of {} could be removed ({e}): the game may still be running. Close it and uninstall again; the rest stays where it is.",
            dir.display()
        ));
        return 1;
    }
    unregister_installed();
    if quiet {
        return 0;
    }
    // SAFETY: a modal box with fixed strings.
    unsafe {
        MessageBoxW(
            None,
            w!("hle-d3d12-amd was uninstalled.\n\nYour saves, settings and save backups stay in %LOCALAPPDATA%\\hle."),
            w!("Uninstall hle-d3d12-amd"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
    0
}

/// Where a shortcut points, or None.
fn shortcut_target(lnk: &Path) -> Option<PathBuf> {
    if !lnk.is_file() {
        return None;
    }
    let name = HSTRING::from(lnk);
    let mut buf = [0u16; 1024];
    // SAFETY: the shell's shortcut object, loaded from the file and read into a buffer of ours.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        link.cast::<IPersistFile>().ok()?.Load(PCWSTR(name.as_ptr()), STGM_READ).ok()?;
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    (len > 0).then(|| PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

// ---------------------------------------------------------------------------------------------
// The Saves tab (`saves.rs`): the saves of the next start, the others found on this PC, a backup.

/// The Extra settings and settings file the page last asked with (a backup or a copy answers with
/// the list again, from the same).
static SAVES_ASKED: Mutex<(String, String)> = Mutex::new((String::new(), String::new()));

fn local_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

/// The settings file of the next start, as `launcher.ps1` takes it: the one picked, else `HLE_CONFIG`,
/// else `hle.toml` in the repository folder.
fn config_file(picked: &str) -> Option<PathBuf> {
    let picked = picked.trim().trim_matches('"');
    if !picked.is_empty() {
        return Some(PathBuf::from(picked));
    }
    if let Some(c) = std::env::var_os("HLE_CONFIG").filter(|c| !c.is_empty()) {
        return Some(PathBuf::from(c));
    }
    paths().repo.as_ref().map(|r| r.join("hle.toml")).filter(|f| f.is_file())
}

/// The title's folder in a data folder: eight hex digits, with saves in it.
fn title_in(data: &Path) -> Option<String> {
    fs::read_dir(data)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str().map(String::from))
        .find(|n| n.len() == 8 && n.bytes().all(|b| b.is_ascii_hexdigit()) && data.join(n).join("saves").is_dir())
}

/// A choice of the choices file (`Key=value`, the name without regard to case), trimmed; "" if none.
fn choice(settings: &str, key: &str) -> String {
    settings
        .lines()
        .filter_map(|l| l.split_once('='))
        .filter(|(k, _)| k.trim().eq_ignore_ascii_case(key))
        .map(|(_, v)| v.trim().to_string())
        .next_back()
        .unwrap_or_default()
}

/// How many automatic backups are kept (the newest; those made with Back up now are never removed):
/// AutoBackup's number (3, 5, 10 or 20), 5 for anything else ("on" of an older choices file); None
/// for "off".
fn auto_backups(value: &str) -> Option<usize> {
    if value.eq_ignore_ascii_case("off") {
        return None;
    }
    let n = value.parse::<usize>().unwrap_or(5);
    Some(if matches!(n, 3 | 5 | 10 | 20) { n } else { 5 })
}

/// The backup before a start (AutoBackup, on unless "off"): the saves of the folder the start will
/// use copied to `save-backups\<when>-auto`, then the automatic ones past the newest N removed. No
/// copy when the saves are the same as the newest automatic one (starts without playing in between
/// would only push older backups out). Nothing when there are no saves yet; why not, when it failed
/// (the start goes on either way).
fn auto_backup(settings: &str) -> Option<String> {
    let keep = auto_backups(&choice(settings, "AutoBackup"))?;
    let mut more = choice(settings, "More");
    let dir = choice(settings, "DataDir");
    if !dir.is_empty() {
        more = format!("{more};HLE_DATA_DIR={dir}");
    }
    let local = local_dir();
    let (data, _) = crate::saves::data_dir(&more, config_file(&choice(settings, "Config")).as_deref(), &local);
    let title = title_in(&data)?;
    let backups = crate::saves::backups(&local);
    let autos = || {
        let mut autos: Vec<String> = fs::read_dir(&backups)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_str().map(String::from))
            .filter(|n| n.len() == 20 && n.ends_with("-auto"))
            .collect();
        // The name is the time: the oldest sort first.
        autos.sort();
        autos
    };
    let same = autos().last().is_some_and(|n| crate::saves::same_as_backup(&data, &title, &backups.join(n)));
    if !same && let Err(e) = crate::saves::back_up(&data, &title, &backups, &format!("{}-auto", local_time(true))) {
        return Some(format!("The backup before the start did not work ({e}); the game starts anyway."));
    }
    let autos = autos();
    let extra = autos.len().saturating_sub(keep);
    for n in &autos[..extra] {
        let _ = fs::remove_dir_all(backups.join(n));
    }
    None
}

/// How a change of the saves went: its words, their level, and the backup Undo puts back (a slot moved
/// or a save put in one).
type SavesSaid = (String, &'static str, Option<PathBuf>);

/// The list, made on a thread (the search of the other folders takes a moment); `said` goes with it
/// (how a backup or a copy went).
fn saves_job(more: String, config: String, said: Option<SavesSaid>) {
    *lock(&SAVES_ASKED) = (more.clone(), config.clone());
    thread::spawn(move || {
        let local = local_dir();
        let (data, from) = crate::saves::data_dir(&more, config_file(&config).as_deref(), &local);
        let backups = crate::saves::backups(&local);
        // Where saves are, on any PC: the data folders the starts' logs name (each start writes
        // where its saves are), then a search of %LOCALAPPDATA% (the default data, the backups; other
        // programs' caches skipped) and of the folders beside this copy; at most a few seconds.
        let known = crate::saves::from_logs(&paths().logs, 200);
        let mut roots = vec![(local.clone(), 7)];
        if let Some(beside) = paths().repo.as_ref().and_then(|r| r.parent()) {
            roots.push((beside.to_path_buf(), 3));
        }
        let until = Instant::now() + Duration::from_secs(8);
        let others = crate::saves::find_all(&known, &roots, until, &data);
        let title = title_in(&data)
            .or_else(|| others.first().map(|p| p.title.clone()))
            .unwrap_or_default();
        let mine = crate::saves::read_place(&data, &title);
        let last = crate::saves::last_backup(&backups, &title);
        let mut j = crate::saves::json(&mine, from, &others, &backups, last.as_ref());
        // The history of the folder in use: its saves and its backups'.
        let past = crate::saves::history(&mine, &backups, 200);
        j.pop();
        j.push_str(&format!(r#","history":{}}}"#, crate::saves::history_json(&past)));
        if let Some((text, level, undo)) = said {
            j.pop();
            let undo = undo.as_deref().map_or_else(|| "null".to_string(), json_path);
            j.push_str(&format!(r#","said":{{"text":{},"level":{},"undo":{undo}}}}}"#, json_str(&text), json_str(level)));
        }
        send(j);
    });
}

/// Back up now, Copy into mine, Restore the last backup, a slot moved or a save put in one, or the
/// last of those undone: never while a game runs, this window's or another (the game writes its saves).
fn saves_change(what: &str, rest: &str) {
    let it = it();
    if lock(&RUN).pid != 0 || (what.starts_with("savesSlot") && hle_private_bytes().is_some()) {
        return send(error(if it {
            "Non mentre il gioco è aperto: scrive i suoi salvataggi. Chiudilo prima."
        } else {
            "Not while the game runs: it writes its saves. Close it first."
        }));
    }
    let parts: Vec<&str> = rest.split('\n').map(str::trim).collect();
    let local = local_dir();
    let backups = crate::saves::backups(&local);
    let stamp = local_time(true);
    let said: SavesSaid = match (what, parts.as_slice()) {
        ("savesSlotMove", [data, title, from, to]) => {
            match crate::saves::slot_move(Path::new(data), title, from, to, &backups, &stamp) {
                Ok(kept) => (if it { "Fatto. Prima è stato fatto un backup di tutto.".to_string() } else { "Done. Everything was backed up first.".to_string() }, "ok", Some(kept)),
                Err(e) => (format!("{}: {e}", if it { "Non spostato" } else { "Not moved" }), "bad", None),
            }
        }
        ("savesSlotPut", [src_data, src_title, src_slot, data, title, to]) => {
            match crate::saves::slot_put((Path::new(src_data), src_title, src_slot), Path::new(data), title, to, &backups, &stamp) {
                Ok(kept) => (if it { "Caricato. Prima è stato fatto un backup di tutto.".to_string() } else { "Loaded. Everything was backed up first.".to_string() }, "ok", kept),
                Err(e) => (format!("{}: {e}", if it { "Non caricato" } else { "Not loaded" }), "bad", None),
            }
        }
        ("savesUndo", [backup, data, title]) => {
            use crate::saves::Restored;
            match crate::saves::restore(Path::new(backup), Path::new(data), title, &backups, &stamp) {
                Ok(Restored::Done(_)) | Ok(Restored::Same) => {
                    (if it { "Annullato: gli slot sono tornati com'erano.".to_string() } else { "Undone: the slots are as they were.".to_string() }, "ok", None)
                }
                Err(e) => (format!("{}: {e}", if it { "Non annullato" } else { "Not undone" }), "bad", None),
            }
        }
        ("savesBackup", [data, title]) => match crate::saves::back_up(Path::new(data), title, &backups, &stamp) {
            Ok(d) => (format!("Backed up in {}.", d.display()), "ok", None),
            Err(e) => (format!("Not backed up: {e}"), "bad", None),
        },
        ("savesCopy", [from, data, title]) => {
            match crate::saves::copy_in(Path::new(from), Path::new(data), title, &backups, &format!("{stamp}-before-copy")) {
                Ok(Some(d)) => (format!("Copied in. What was there is backed up in {}.", d.display()), "ok", None),
                Ok(None) => ("Copied in.".to_string(), "ok", None),
                Err(e) => (format!("Not copied: {e}"), "bad", None),
            }
        }
        ("savesRestore", [backup, data, title]) => {
            use crate::saves::Restored;
            match crate::saves::restore(Path::new(backup), Path::new(data), title, &backups, &stamp) {
                Ok(Restored::Done(Some(d))) => {
                    (format!("Your last backup is back in place. The saves that were there are backed up in {}.", d.display()), "ok", None)
                }
                Ok(Restored::Done(None)) => ("Your last backup is back in place.".to_string(), "ok", None),
                Ok(Restored::Same) => ("Your saves are already those of your last backup: nothing changed.".to_string(), "ok", None),
                Err(e) => (format!("Not put back: {e}"), "bad", None),
            }
        }
        _ => return,
    };
    let (more, config) = lock(&SAVES_ASKED).clone();
    saves_job(more, config, Some(said));
}

/// Open the folder: only a folder of saves (one with a title's `saves` in it) or the backups.
fn saves_open(dir: &str) {
    let dir = Path::new(dir);
    let backups = crate::saves::backups(&local_dir());
    let ok = dir.is_dir()
        && (dir.starts_with(&backups)
            || fs::read_dir(dir).into_iter().flatten().flatten().any(|e| e.path().join("saves").is_dir()));
    if !ok {
        return send(error("Not there yet."));
    }
    let h = HSTRING::from(dir);
    // SAFETY: Windows opens the folder; the string lives through the call.
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(h.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}

/// The newest `run-*.log` in the logs folder.
fn newest_log(dir: &Path) -> Option<PathBuf> {
    fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| {
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            n.starts_with("run-") && n.ends_with(".log")
        })
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .max()
        .map(|(_, p)| p)
}

/// The last lines of a log (of its last 64 KB).
fn read_tail(path: &Path, n: usize) -> Vec<String> {
    let Ok(mut f) = fs::File::open(path) else { return Vec::new() };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let _ = f.seek(SeekFrom::Start(len.saturating_sub(64 * 1024)));
    let mut bytes = Vec::new();
    let _ = f.read_to_end(&mut bytes);
    tail_lines(&bytes, n)
}

/// The lines with something on them of a small file (UTF-8).
fn read_lines(path: &Path) -> Vec<String> {
    let Ok(bytes) = fs::read(path) else { return Vec::new() };
    String::from_utf8_lossy(&bytes)
        .trim_start_matches('\u{feff}')
        .lines()
        .map(str::trim_end)
        .filter(|l| !l.trim().is_empty())
        .map(String::from)
        .collect()
}

fn json_lines(lines: &[String]) -> String {
    format!("[{}]", lines.iter().map(|l| json_str(l)).collect::<Vec<_>>().join(","))
}

/// A file of this program's own in the temporary folder.
fn temp_file(what: &str, ext: &str) -> PathBuf {
    std::env::temp_dir().join(format!("hle-launcher-{what}-{}.{ext}", std::process::id()))
}

/// `powershell.exe -File launcher.ps1 ...` (`crate::powershell`), with no console window, from the
/// repository folder.
fn engine(script: &Path) -> Command {
    let mut c = crate::powershell();
    c.arg("-File").arg(script);
    if let Some(repo) = &paths().repo {
        c.current_dir(repo);
    }
    // The card's maker as DXGI gives it here, so that the script and this window mean the same card (one
    // stood in by a test stays; play.ps1 clears it before hle.exe).
    if std::env::var_os("HLE_LAUNCHER_VENDOR").is_none() {
        let (vendor, _) = crate::sysinfo::card();
        if vendor != 0 {
            c.env("HLE_LAUNCHER_VENDOR", format!("0x{vendor:x}"));
            // Whether it is a card NVIDIA's DLSS runs on (an RTX), from DXGI's name of it.
            let rtx = crate::sysinfo::dlss_card(vendor, &crate::sysinfo::card_name());
            c.env("HLE_LAUNCHER_RTX", if rtx { "1" } else { "0" });
        }
    }
    c.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(CREATE_NO_WINDOW);
    c
}

const NO_SCRIPT: &str =
    "scripts\\launcher.ps1 was not found next to this program: it runs from the repository folder (target\\<build>\\hle-launcher.exe).";

fn no_script() -> String {
    error(NO_SCRIPT)
}

/// `launcher.ps1 -<switch> -Settings <file> -Log <file>`: the JSON it wrote, or why there is none.
fn engine_json(switch: &str) -> std::result::Result<String, String> {
    engine_json_while(switch, &[], || {})
}

/// `engine_json` with more arguments, `tick` called every `JOB_EVERY` while it runs.
fn engine_json_while(switch: &str, more: &[&std::ffi::OsStr], mut tick: impl FnMut()) -> std::result::Result<String, String> {
    let p = paths();
    let Some(script) = p.script() else { return Err(NO_SCRIPT.to_string()) };
    let out = temp_file(&switch.to_ascii_lowercase(), "json");
    let _ = fs::remove_file(&out);
    let status = engine(&script).arg(format!("-{switch}")).args(more).arg("-Settings").arg(&p.settings).arg("-Log").arg(&out).spawn().and_then(|mut c| loop {
        if let Some(s) = c.try_wait()? {
            break Ok(s);
        }
        tick();
        thread::sleep(JOB_EVERY);
    });
    let raw = fs::read_to_string(&out);
    let _ = fs::remove_file(&out);
    match (status, raw) {
        (Ok(s), Ok(raw)) if s.success() => {
            json_object(&raw).map(str::to_string).ok_or_else(|| format!("launcher.ps1 -{switch} wrote something that is not its JSON."))
        }
        (Ok(s), _) => Err(format!("launcher.ps1 -{switch} ended with {s} and wrote nothing.")),
        (Err(e), _) => Err(format!("powershell.exe did not start: {e}")),
    }
}

/// Runs `make` in the background and sends the page what it makes; asked again while it runs, it
/// runs once more after.
fn run_job(job: &'static Mutex<Job>, make: fn() -> String) {
    {
        let mut j = lock(job);
        if j.busy {
            j.again = true;
            return;
        }
        j.busy = true;
        j.again = false;
    }
    thread::spawn(move || {
        loop {
            send(make());
            let mut j = lock(job);
            if j.again {
                j.again = false;
                continue;
            }
            j.busy = false;
            break;
        }
    });
}

/// What is found and checked for the kept choices (`launcher.ps1 -Facts`, 2-3 s).
fn facts_now() -> String {
    match engine_json("Facts") {
        Ok(j) => format!(r#"{{"kind":"facts","facts":{j}}}"#),
        Err(e) => format!(r#"{{"kind":"factsFailed","text":{}}}"#, json_str(&e)),
    }
}

/// NVIDIA's shader heap and shader disk cache for hle.exe as the driver has it now (`nvheap`): whether
/// the first card is NVIDIA's, the size to set, and what is set (`nvheap::Read`) or why it is not known.
fn nv_heap_read() -> (bool, u32, std::result::Result<crate::nvheap::Read, String>) {
    let (vendor, card_mb) = crate::sysinfo::card();
    let want = crate::nvheap::wanted_mb(card_mb);
    if vendor != crate::nvheap::NVIDIA {
        return (false, want, Ok(crate::nvheap::Read::default()));
    }
    let now = match paths().repo.as_deref().and_then(crate::nvheap::engine_exe) {
        Some(exe) => crate::nvheap::status(&exe),
        None => Err("hle.exe is not in this copy yet".to_owned()),
    };
    (true, want, now)
}

/// The folder Set it gives hle.exe as its own shader disk cache, none where `HLE_NV_DXCACHE=0` (the
/// choices' Extra settings, or Windows) leaves the driver's shared one.
fn nv_cache_wanted() -> Option<PathBuf> {
    let p = paths();
    let settings = crate::read_choices(&p.settings, p.settings_given).unwrap_or_default();
    let env = std::env::var("HLE_NV_DXCACHE").ok();
    crate::nvheap::cache_on(&choice(&settings, "More"), env.as_deref()).then(|| crate::nvheap::cache_dir(&local_dir()))
}

/// Whether the driver has `wanted` as hle.exe's shader disk cache (`have`: what it has).
fn nv_cache_set(have: Option<&str>, wanted: &Path) -> bool {
    have.is_some_and(|h| Path::new(h.trim_end_matches('\\')).as_os_str().eq_ignore_ascii_case(wanted.as_os_str()))
}

/// The page's `nvHeap`: what was read, and how a change went (`say`: its level and words).
fn nv_heap_json(read: &(bool, u32, std::result::Result<crate::nvheap::Read, String>), say: Option<(&str, &str)>) -> String {
    let (nvidia, want, now) = read;
    let num = |v: Option<u32>| v.map_or("null".to_string(), |m| m.to_string());
    let text = |v: Option<&str>| v.map_or("null".to_string(), json_str);
    let (mb, cache_dir, cache_mb, error) = match now {
        Ok(r) => (num(r.mb), text(r.cache_dir.as_deref()), num(r.cache_mb), "null".to_string()),
        Err(e) => ("null".to_string(), "null".to_string(), "null".to_string(), json_str(e)),
    };
    let cache_want = nv_cache_wanted().map_or("null".to_string(), |d| json_str(&d.display().to_string()));
    let say = say.map_or("null".to_string(), |(level, text)| format!(r#"{{"level":{},"text":{}}}"#, json_str(level), json_str(text)));
    format!(
        r#"{{"kind":"nvHeap","nvidia":{nvidia},"mb":{mb},"want":{want},"enough":{},"cacheDir":{cache_dir},"cacheMb":{cache_mb},"cacheWant":{cache_want},"cacheCap":{},"error":{error},"say":{say}}}"#,
        crate::nvheap::ENOUGH_MB,
        crate::nvheap::CACHE_MB
    )
}

fn nv_heap_now() -> String {
    nv_heap_json(&nv_heap_read(), None)
}

/// Sets the shader heap (`set`) or takes our profile away, as an administrator: Windows asks the user
/// first. Then the driver is read again, and the page told what it has now.
fn nv_heap_change(set: bool) {
    thread::spawn(move || {
        let (_, card_mb) = crate::sysinfo::card();
        let want = crate::nvheap::wanted_mb(card_mb);
        let Some(exe) = paths().repo.as_deref().and_then(crate::nvheap::engine_exe) else {
            send(nv_heap_json(&nv_heap_read(), Some(("bad", "Not changed: hle.exe is not in this copy yet."))));
            return;
        };
        // hle.exe's own shader disk cache (unless HLE_NV_DXCACHE=0): its folder made here first, so that
        // it is this user's, as the game that writes it.
        let cache = if set { nv_cache_wanted() } else { None };
        if let Some(dir) = &cache {
            let _ = fs::create_dir_all(dir);
        }
        let args = if set { crate::nvheap::set_args(want, cache.as_deref()) } else { "--remove".to_owned() };
        let done = crate::nvheap::change(&exe, &args);
        let read = nv_heap_read();
        let cache_ok = |r: &crate::nvheap::Read| cache.as_deref().is_none_or(|d| nv_cache_set(r.cache_dir.as_deref(), d));
        let say = match (&done, &read.2) {
            (Err(crate::nvheap::Refused::Cancelled), _) => ("warn", "Not changed: Windows' administrator question was answered No.".to_owned()),
            (Err(crate::nvheap::Refused::Failed(why)), _) => ("bad", format!("Not changed: {why}.")),
            (Ok(()), Ok(r)) if set && r.mb.is_some_and(|mb| mb >= want) && cache_ok(r) => {
                ("ok", "Set: it applies from the next start of the game.".to_owned())
            }
            (Ok(()), Ok(r)) if set && r.mb.is_some_and(|mb| mb >= want) => (
                "warn",
                "The shader memory is set; the shader cache stays the driver's shared one: the driver did not take its folder, or hle.exe is in another program's profile.".to_owned(),
            ),
            (Ok(()), Ok(r)) if !set && r.mb.is_none() => ("ok", "Taken away: the driver's own 512 MB and shared shader cache again.".to_owned()),
            (Ok(()), Ok(_)) if !set => {
                ("warn", "hle.exe is in another profile of the driver's: the setting stays there.".to_owned())
            }
            (Ok(()), _) => ("bad", "hle.exe nv-profile ran, but the driver does not show the setting.".to_owned()),
        };
        send(nv_heap_json(&read, Some((say.0, &say.1))));
    });
}

/// The Memory tab (`launcher.ps1 -Memory`: the page file, what the starts measured).
fn memory_now() -> String {
    match engine_json("Memory") {
        Ok(j) => format!(r#"{{"kind":"memory","memory":{j}}}"#),
        Err(e) => format!(r#"{{"kind":"memoryFailed","text":{}}}"#, json_str(&e)),
    }
}

/// The caches (`launcher.ps1 -Caches`), their folder kept for Open the folder.
fn caches_now() -> String {
    match engine_json("Caches") {
        Ok(j) => {
            remember_cache_dir(&j);
            format!(r#"{{"kind":"caches","caches":{j}}}"#)
        }
        Err(e) => format!(r#"{{"kind":"cachesFailed","text":{}}}"#, json_str(&e)),
    }
}

fn remember_cache_dir(json: &str) {
    if let Some(dir) = json_string_field(json, "dir") {
        *lock(&CACHE_DIR) = Some(PathBuf::from(dir));
    }
}

/// The pipelines in the cache, counted (`launcher.ps1 -Plan -State <file>`): while it counts, how
/// far it is (files, bytes, time, the last count's total) sent as `planProgress` when it changes.
fn plan_now() -> String {
    let state = temp_file("plan-state", "json");
    let _ = fs::remove_file(&state);
    let watched = state.clone();
    let mut said = None;
    let r = engine_json_while("Plan", &["-State".as_ref(), state.as_os_str()], move || {
        let seen = fs::metadata(&watched).and_then(|m| m.modified()).ok();
        if seen.is_some() && seen != said {
            said = seen;
            if let Some(j) = fs::read_to_string(&watched).ok().as_deref().and_then(json_object) {
                send(format!(r#"{{"kind":"planProgress","state":{j}}}"#));
            }
        }
    });
    let _ = fs::remove_file(&state);
    match r {
        Ok(j) => format!(r#"{{"kind":"plan","plan":{j}}}"#),
        Err(e) => format!(
            r#"{{"kind":"plan","plan":{{"short":"What is missing could not be counted.","long":{},"level":"warn"}}}}"#,
            json_str(&e)
        ),
    }
}

/// Empty the caches (`launcher.ps1 -EmptyCaches`, after the page asked): not while a start runs.
/// Always answered with how it went (the page waits for it).
fn empty_caches() {
    if lock(&RUN).pid != 0 {
        return send(not_emptied("Not emptied: a start is running."));
    }
    {
        let mut b = lock(&BUSY);
        if b.emptying {
            return;
        }
        if b.updating {
            return send(not_emptied("Not emptied: an update is running."));
        }
        b.emptying = true;
    }
    thread::spawn(|| {
        let msg = match engine_json("EmptyCaches") {
            Ok(j) => {
                remember_cache_dir(&j);
                format!(r#"{{"kind":"cachesEmptied","result":{j}}}"#)
            }
            Err(e) => not_emptied(&e),
        };
        lock(&BUSY).emptying = false;
        send(msg);
    });
}

fn not_emptied(text: &str) -> String {
    format!(r#"{{"kind":"cachesEmptied","result":{{"done":{{"text":{},"level":"warn"}}}}}}"#, json_str(text))
}

/// Get AMD's DLLs (`launcher.ps1 -GetFidelityFX`, after the page asked): each step it says sent to
/// the page as it comes, then how it ended.
fn get_ffx() {
    get_kit("-GetFidelityFX", "ffx", "fidelityfx", |b| &mut b.ffx, "Not while a start runs: hle.exe may hold the DLLs open.");
}

/// Get NVIDIA's DLSS (`launcher.ps1 -GetDlss`, after the page asked, on an NVIDIA card): as Get AMD's
/// DLLs, its steps as `dlssStarted`, `dlssStep`, `dlssDone`.
fn get_dlss() {
    if crate::sysinfo::card().0 != crate::nvheap::NVIDIA {
        return send(error("NVIDIA's DLSS runs on NVIDIA cards only: this PC's card is not one."));
    }
    if !crate::sysinfo::dlss_card(crate::nvheap::NVIDIA, &crate::sysinfo::card_name()) {
        return send(error("NVIDIA's DLSS runs on NVIDIA RTX cards only: this PC's card is not one."));
    }
    get_kit("-GetDlss", "dlss", "dlss", |b| &mut b.dlss, "Not while a start runs: hle.exe may hold the DLL open.");
}

/// One of the downloads of `launcher.ps1` (`switch`): run once at a time (`flag` of [`BUSY`]), each
/// step it says sent to the page as `<kind>Step` as it comes, then `<kind>Done` with how it ended.
fn get_kit(switch: &str, kind: &'static str, temp: &str, flag: fn(&mut Busy) -> &mut bool, running: &str) {
    if lock(&RUN).pid != 0 {
        return send(error(running));
    }
    let p = paths();
    let Some(script) = p.script() else { return send(no_script()) };
    {
        let mut b = lock(&BUSY);
        if *flag(&mut b) || b.updating {
            return;
        }
        *flag(&mut b) = true;
    }
    let steps = temp_file(temp, "txt");
    let _ = fs::remove_file(&steps);
    let child = match engine(&script).arg(switch).arg("-Settings").arg(&p.settings).arg("-Log").arg(&steps).spawn() {
        Ok(c) => c,
        Err(e) => {
            *flag(&mut lock(&BUSY)) = false;
            return send(error(&format!("powershell.exe did not start: {e}")));
        }
    };
    send(format!(r#"{{"kind":"{kind}Started"}}"#));
    thread::spawn(move || {
        let mut child = child;
        let mut said = String::new();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Ok(s),
                Err(e) => break Err(e),
                Ok(None) => {}
            }
            if let Some(line) = read_lines(&steps).pop()
                && line != said
            {
                send(format!(r#"{{"kind":"{kind}Step","text":{}}}"#, json_str(&line)));
                said = line;
            }
            thread::sleep(STEPS_EVERY);
        };
        let lines = read_lines(&steps);
        let _ = fs::remove_file(&steps);
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
        *flag(&mut lock(&BUSY)) = false;
        send(format!(r#"{{"kind":"{kind}Done","code":{code},"lines":{}}}"#, json_lines(&lines)));
    });
}

/// Who signs what is got from the platform maker (the Agility SDK's DLLs, the Visual C++ runtime's
/// installer): `launcher.ps1` refuses a file without this signer's valid signature.
const MAKER_SIGNER: &str = "Microsoft Corporation";

/// The D3D12 Agility SDK the engine asks Windows for (`apps/hle/src/agility.rs`: 620): Microsoft's
/// NuGet package Microsoft.Direct3D.D3D12 1.620.2, its size and SHA-512 as NuGet's catalog publishes
/// them. `launcher.ps1 -Get agility` takes them from here.
const AGILITY_URL: &str = "https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.620.2/microsoft.direct3d.d3d12.1.620.2.nupkg";
const AGILITY_BYTES: u64 = 35_006_223;
const AGILITY_SHA512: &str = "1oP/f1cmkGw/Q9KZ9s3UscrSL4MpzNJ7NJLQoUE9mQQQK41UNBm+w7NUXIa/SfalAOv0LZXJmaoJaeXWkwMnNQ==";

/// The Visual C++ runtime hle.exe needs (vcruntime140.dll, msvcp140.dll): Microsoft's current x64
/// installer. Its bytes change with each release, so only its signature is checked.
const VCRUNTIME_URL: &str = "https://aka.ms/vs/17/release/vc_redist.x64.exe";

/// What Get can get (the page's `get\n<what>`): `launcher.ps1 -Get <what>` with what to get it from.
fn get_args(what: &str) -> Option<Vec<String>> {
    let v = |a: &[&str]| Some(a.iter().map(|s| (*s).to_string()).collect());
    match what {
        "agility" => v(&["-From", AGILITY_URL, "-Bytes", &AGILITY_BYTES.to_string(), "-Sha512", AGILITY_SHA512, "-Signer", MAKER_SIGNER]),
        "vcruntime" => v(&["-From", VCRUNTIME_URL, "-Signer", MAKER_SIGNER]),
        _ => None,
    }
}

/// Get one of the files a start needs from where its maker publishes it (`launcher.ps1 -Get <what>`),
/// one at a time, its steps sent as it says them (as Get AMD's DLLs): `getStarted`, `getStep`,
/// `getDone` with `what`.
fn get_thing(what: &str) {
    let Some(extra) = get_args(what) else { return };
    if lock(&RUN).pid != 0 {
        return send(error("Not while a start runs: hle.exe holds these files open."));
    }
    let p = paths();
    let Some(script) = p.script() else { return send(no_script()) };
    {
        let mut b = lock(&BUSY);
        if b.getting || b.updating {
            return;
        }
        b.getting = true;
    }
    let what = what.to_string();
    let steps = temp_file(&format!("get-{what}"), "txt");
    let _ = fs::remove_file(&steps);
    let child = match engine(&script).args(["-Get", &what]).args(&extra).arg("-Settings").arg(&p.settings).arg("-Log").arg(&steps).spawn() {
        Ok(c) => c,
        Err(e) => {
            lock(&BUSY).getting = false;
            return send(error(&format!("powershell.exe did not start: {e}")));
        }
    };
    send(format!(r#"{{"kind":"getStarted","what":{}}}"#, json_str(&what)));
    thread::spawn(move || {
        let mut child = child;
        let mut said = String::new();
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Ok(s),
                Err(e) => break Err(e),
                Ok(None) => {}
            }
            if let Some(line) = read_lines(&steps).pop()
                && line != said
            {
                send(format!(r#"{{"kind":"getStep","what":{},"text":{}}}"#, json_str(&what), json_str(&line)));
                said = line;
            }
            thread::sleep(STEPS_EVERY);
        };
        let lines = read_lines(&steps);
        let _ = fs::remove_file(&steps);
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
        lock(&BUSY).getting = false;
        send(format!(r#"{{"kind":"getDone","what":{},"code":{code},"lines":{}}}"#, json_str(&what), json_lines(&lines)));
    });
}

/// Set it: `scripts\\pagefile.ps1 -Set -Yes -InitialMB <a> -MaximumMB <b>` (the sizes the Memory tab
/// recommends; Windows asks for administrator rights itself), its words sent to the page when it ends.
/// A third line `X:` is a disk the user picked with a size of their own: `-Drive X:`, set as given.
fn set_pagefile(rest: &str) {
    let mut lines = rest.lines().map(str::trim);
    let mut sizes = lines.by_ref().take(2).map(|l| l.parse::<u32>().ok());
    let (Some(Some(initial)), Some(Some(maximum))) = (sizes.next(), sizes.next()) else { return };
    let drive = lines.next().filter(|d| d.len() == 2 && d.as_bytes()[0].is_ascii_alphabetic() && d.as_bytes()[1] == b':').map(str::to_ascii_uppercase);
    let Some(repo) = paths().repo.clone() else { return send(no_script()) };
    {
        let mut b = lock(&BUSY);
        if b.pagefile {
            return;
        }
        b.pagefile = true;
    }
    let out = temp_file("pagefile", "txt");
    let _ = fs::remove_file(&out);
    // Through -Command, so that what it writes to the host is in the file whether or not there is a
    // console (its words, then the exit code it ended with).
    let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    let script = repo.join("scripts").join("pagefile.ps1");
    let command = format!(
        "& {} -Set -Yes -InitialMB {initial} -MaximumMB {maximum}{} *>&1 | Out-File -Encoding utf8 -FilePath {}; exit $LASTEXITCODE",
        quote(&script),
        drive.map_or(String::new(), |d| format!(" -Drive {d}")),
        quote(&out)
    );
    let child = crate::powershell()
        .args(["-Command", &command])
        .current_dir(&repo)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            lock(&BUSY).pagefile = false;
            return send(error(&format!("powershell.exe did not start: {e}")));
        }
    };
    send(r#"{"kind":"pagefileStarted"}"#.to_string());
    thread::spawn(move || {
        let code = child.wait().ok().and_then(|s| s.code()).unwrap_or(-1);
        let lines = read_lines(&out);
        let _ = fs::remove_file(&out);
        lock(&BUSY).pagefile = false;
        send(format!(r#"{{"kind":"pagefileDone","code":{code},"lines":{}}}"#, json_lines(&lines)));
    });
}

/// The Updates tab: the public repository's newest commit against the one this exe was built from
/// (`launcher.ps1 -UpdateCheck -Built <commit>`).
fn update_check_now() -> String {
    let p = paths();
    let Some(script) = p.script() else { return format!(r#"{{"kind":"updateFailed","text":{}}}"#, json_str(NO_SCRIPT)) };
    let out = temp_file("update-check", "json");
    let _ = fs::remove_file(&out);
    let status = engine(&script).arg("-UpdateCheck").arg("-Built").arg(COMMIT).arg("-Log").arg(&out).status();
    let raw = fs::read_to_string(&out);
    let _ = fs::remove_file(&out);
    match (status, raw) {
        (Ok(s), Ok(raw)) if s.success() => match json_object(&raw) {
            Some(j) => format!(r#"{{"kind":"update","update":{j}}}"#),
            None => format!(r#"{{"kind":"updateFailed","text":{}}}"#, json_str("launcher.ps1 -UpdateCheck wrote something that is not its JSON.")),
        },
        (Ok(s), _) => format!(r#"{{"kind":"updateFailed","text":{}}}"#, json_str(&format!("launcher.ps1 -UpdateCheck ended with {s}."))),
        (Err(e), _) => format!(r#"{{"kind":"updateFailed","text":{}}}"#, json_str(&format!("powershell.exe did not start: {e}"))),
    }
}

/// Update now (after the page asked and the user said yes): `launcher.ps1 -Update -State <file> -Log
/// <file>`, its progress and its last lines sent to the page as they change; built, this window starts
/// the new exe and closes. Never while a start runs or something else of the window's runs.
/// `engine_only` (`-EngineOnly`, Home's Build now / Repair, and by itself when hle.exe is missing):
/// only hle.exe built from the files here, and this window stays (a ready-made copy is put back
/// whole, its launcher too, so it restarts).
fn update_now(engine_only: bool) {
    if lock(&RUN).pid != 0 {
        return send(error(if engine_only { "Not while the game runs: close it first." } else { "Not while the game runs: close it first, then Update." }));
    }
    let p = paths();
    let Some(script) = p.script() else { return send(no_script()) };
    let Some(repo) = p.repo.clone() else { return send(no_script()) };
    {
        let mut b = lock(&BUSY);
        if b.updating || b.ffx || b.dlss || b.pagefile || b.emptying {
            return send(error("Something else is running in this window: Update when it ends."));
        }
        b.updating = true;
    }
    let state = temp_file("update-state", "json");
    let lines = temp_file("update-lines", "txt");
    let _ = fs::remove_file(&state);
    let _ = fs::remove_file(&lines);
    let mut cmd = engine(&script);
    cmd.arg("-Update").arg("-State").arg(&state).arg("-Log").arg(&lines);
    if engine_only {
        cmd.arg("-EngineOnly");
    }
    let restarts = !engine_only || repo.join("release.json").is_file();
    let child = cmd.spawn();
    let mut child = match child {
        Ok(c) => c,
        Err(e) => {
            lock(&BUSY).updating = false;
            return send(error(&format!("powershell.exe did not start: {e}")));
        }
    };
    send(r#"{"kind":"updateStarted"}"#.to_string());
    thread::spawn(move || {
        let mut said = (None, 0u64);
        let status = loop {
            match child.try_wait() {
                Ok(Some(s)) => break Ok(s),
                Err(e) => break Err(e),
                Ok(None) => {}
            }
            let seen = (fs::metadata(&state).and_then(|m| m.modified()).ok(), fs::metadata(&lines).map(|m| m.len()).unwrap_or(0));
            if seen != said {
                said = seen;
                let j = fs::read_to_string(&state).ok();
                let j = j.as_deref().and_then(json_object).unwrap_or("null");
                send(format!(r#"{{"kind":"updateProgress","state":{j},"lines":{}}}"#, json_lines(&read_tail(&lines, UPDATE_LINES))));
            }
            thread::sleep(UPDATE_EVERY);
        };
        let code = status.ok().and_then(|s| s.code()).unwrap_or(-1);
        let tail = read_tail(&lines, 60);
        let _ = fs::remove_file(&state);
        let _ = fs::remove_file(&lines);
        lock(&BUSY).updating = false;
        send(format!(r#"{{"kind":"updateDone","code":{code},"engine":{engine_only},"lines":{}}}"#, json_lines(&tail)));
        if !this_window_in_front() {
            let (title, text) = match (it(), code == 0, engine_only) {
                (true, true, true) => ("Motore pronto", "La build del motore è finita: si può giocare."),
                (true, true, false) => ("Aggiornamento finito", "Il launcher è aggiornato."),
                (true, false, _) => ("Non è andata", "L'aggiornamento non è riuscito: il launcher dice perché."),
                (false, true, true) => ("Engine ready", "The engine build is done: the game can start."),
                (false, true, false) => ("Update done", "The launcher is up to date."),
                (false, false, _) => ("It did not work", "The update did not work: the launcher says why."),
            };
            notify(title, text);
        }
        if code == 0 && restarts {
            restart(&repo);
        }
    });
}

/// After an update: the new `target\release\hle-launcher.exe`, on the same choices file, waiting for
/// this one to close (`-After`); then this one closes.
fn restart(repo: &Path) {
    let exe = repo.join("target").join("release").join("hle-launcher.exe");
    let mut c = Command::new(&exe);
    c.arg("-After").arg(std::process::id().to_string()).current_dir(repo);
    if let Some(s) = &args().settings {
        c.arg("-Settings").arg(s);
    }
    match c.spawn() {
        Ok(_) => post(WM_CLOSE),
        Err(e) => send(error(&format!("Updated, but the new launcher did not start ({e}): open it again from {}.", exe.display()))),
    }
}

/// All settings: every setting play.ps1 would start with (`launcher.ps1 -ListSettings`).
fn list_settings() {
    thread::spawn(|| {
        let p = paths();
        let Some(script) = p.script() else { return send(no_script()) };
        let out = temp_file("list", "txt");
        let _ = fs::remove_file(&out);
        let status = engine(&script).arg("-ListSettings").arg("-Settings").arg(&p.settings).arg("-Log").arg(&out).status();
        let lines = read_lines(&out);
        let _ = fs::remove_file(&out);
        send(match status {
            Ok(s) if s.success() => format!(r#"{{"kind":"list","text":{}}}"#, json_str(&lines.join("\n"))),
            Ok(s) => error(&format!("launcher.ps1 -ListSettings ended with {s}.")),
            Err(e) => error(&format!("powershell.exe did not start: {e}")),
        });
    });
}

/// The start's output from byte `from` on, for the Output tab (the start under way, else the last
/// one): at most 512 KB at a time, in whole characters. A log asked from its beginning is read from
/// its last 512 KB, from a line's beginning (the rest is in the file).
fn output(rest: &str) {
    let (from, had) = rest.split_once('\n').unwrap_or((rest, ""));
    let from: u64 = from.trim().parse().unwrap_or(0);
    let (log, running) = {
        let r = lock(&RUN);
        (r.log.clone(), r.pid != 0)
    };
    let Some(log) = log else {
        return send(format!(r#"{{"kind":"output","log":null,"running":{running}}}"#));
    };
    let mut start = if had.trim() == log.to_string_lossy() { from } else { 0 };
    let mut skipped = 0;
    let mut bytes = Vec::new();
    if let Ok(mut f) = fs::File::open(&log) {
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        if start > len {
            start = 0;
        }
        if start == 0 && len > OUTPUT_CHUNK {
            start = len - OUTPUT_CHUNK;
            skipped = start;
        }
        if f.seek(SeekFrom::Start(start)).is_ok() {
            let _ = f.take(OUTPUT_CHUNK).read_to_end(&mut bytes);
        }
        if skipped > 0 {
            let cut = bytes.iter().position(|&b| b == b'\n').map_or(0, |i| i + 1);
            bytes.drain(..cut);
            start += cut as u64;
            skipped = start;
        }
    }
    let (text, used) = whole_utf8(&bytes);
    send(format!(
        r#"{{"kind":"output","log":{},"from":{start},"to":{},"skipped":{skipped},"running":{running},"text":{}}}"#,
        json_path(&log),
        start + used as u64,
        json_str(&text)
    ));
}

/// Start (or Preload now: only the caches made ahead): `launcher.ps1 -Run [-WarmOnly] -Settings <file>
/// -State <file> -Log <file>`, with no console window.
fn start(preload: bool) {
    // The driver's cache is read no longer: the game reads the rest.
    crate::drivercache::stop();
    let p = paths();
    let Some(script) = p.script() else { return send(no_script()) };
    if lock(&PLAN).busy {
        return send(error("What is missing is being counted (it runs hle.exe): Start in a moment, when that ends."));
    }
    {
        let b = lock(&BUSY);
        if b.ffx {
            return send(error("AMD's DLLs are being got: Start when that ends."));
        }
        if b.dlss {
            return send(error("NVIDIA's DLSS is being got: Start when that ends."));
        }
        if b.emptying {
            return send(error("The caches are being emptied: Start in a moment."));
        }
        if b.updating {
            return send(error("An update is running: Start when it ends."));
        }
    }
    let mut run = lock(&RUN);
    if run.pid != 0 {
        return send(error("A start is running already."));
    }
    // A game started by an earlier window (closed while it ran) is refused here, before the backup:
    // a backup now would copy saves the game is writing and push an older backup out.
    if hle_private_bytes().is_some() {
        drop(run);
        send(r#"{"kind":"gameOpen","open":true}"#.to_string());
        return send(error(if it() {
            "Il gioco è già aperto: un gioco alla volta. Chiudilo, poi Gioca."
        } else {
            "The game is open already: one at a time. Quit it, then Start."
        }));
    }
    if let Some(old) = run.temp_log.take() {
        let _ = fs::remove_file(crate::report::path_beside(&old));
        let _ = fs::remove_file(old);
    }
    // A choices file that cannot be read starts nothing (never the defaults in its place).
    let settings = match crate::read_choices(&p.settings, p.settings_given) {
        Ok(text) => text,
        Err(why) => return send(error(&why)),
    };
    // The logs folder keeps the files of the newest starts only, when KeepLogs says so.
    if let Some(keep) = keep_logs(&choice(&settings, "KeepLogs")) {
        let _ = to_recycle_bin(&logs_past(&p.logs, keep));
    }
    if !preload && let Some(why) = auto_backup(&settings) {
        send(error(&why));
    }
    let stamp = local_time(true);
    let me = std::process::id();
    let temp = std::env::temp_dir();
    // Log file on: in the logs folder, run-<date>-<time>.log; off: one of its own, gone at the next start.
    let log = if log_file_on(&settings) {
        p.logs.join(format!("run-{stamp}{}.log", if preload { "-caches" } else { "" }))
    } else {
        temp.join(format!("hle-launcher-{me}-{stamp}.log"))
    };
    let state = temp.join(format!("hle-launcher-{me}-{stamp}-state.json"));
    let _ = fs::remove_file(&state);
    let mut c = engine(&script);
    c.arg("-Run").arg("-Settings").arg(&p.settings).arg("-State").arg(&state).arg("-Log").arg(&log);
    if preload {
        c.arg("-WarmOnly");
    }
    let child = match c.spawn() {
        Ok(child) => child,
        Err(e) => return send(error(&format!("powershell.exe did not start: {e}"))),
    };
    run.pid = child.id();
    run.log = Some(log.clone());
    if !log_file_on(&settings) {
        run.temp_log = Some(log.clone());
    }
    drop(run);
    send(format!(r#"{{"kind":"started","preload":{preload},"log":{}}}"#, json_path(&log)));
    thread::spawn(move || watch(child, &state, &log, preload));
}

/// The window's own words (its questions, errors and notifications) in Italian: LauncherLanguage
/// "it", or "auto" (or none) on a Windows whose display language is Italian.
fn it() -> bool {
    static UI: OnceLock<String> = OnceLock::new();
    let settings = fs::read_to_string(&paths().settings).unwrap_or_default();
    crate::italian(&choice(&settings, "LauncherLanguage"), UI.get_or_init(crate::sysinfo::ui_language))
}

/// Settings › Tell me when a long wait is over (Notify, on unless "off").
fn notify_on() -> bool {
    !choice(&fs::read_to_string(&paths().settings).unwrap_or_default(), "Notify").eq_ignore_ascii_case("off")
}

/// This window is the one in front.
fn this_window_in_front() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    // SAFETY: a plain query.
    this_window().is_some_and(|h| unsafe { GetForegroundWindow() } == h)
}

/// The game's window is the one in front (its process is an hle.exe).
fn game_in_front() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};
    // SAFETY: plain queries; the process opened only to read its name, and closed.
    unsafe {
        let mut pid = 0u32;
        GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid));
        if pid == 0 {
            return false;
        }
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut buf = [0u16; 520];
        let mut len = buf.len() as u32;
        let ok = windows::Win32::System::Threading::QueryFullProcessImageNameW(
            h,
            windows::Win32::System::Threading::PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok();
        let _ = CloseHandle(h);
        ok && String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase().ends_with("\\hle.exe")
    }
}

/// A Windows notification from this window's icon in the notification area, when Notify is on and
/// not for a photograph. The icon stays until the notification is gone (taken away at once, it would
/// take the notification with it): WM_TRAY then removes it.
fn notify(title: &str, text: &str) {
    use windows::Win32::UI::Shell::{NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_MODIFY, NOTIFYICONDATAW, Shell_NotifyIconW};
    use windows::Win32::UI::WindowsAndMessaging::WM_GETICON;
    if args().shot.is_some() || !notify_on() {
        return;
    }
    let Some(hwnd) = this_window() else { return };
    let mut d = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_INFO | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    // SAFETY: this window's own small icon, not owned here.
    d.hIcon = HICON(unsafe { SendMessageW(hwnd, WM_GETICON, Some(WPARAM(ICON_SMALL as usize)), None) }.0 as *mut _);
    let put = |to: &mut [u16], s: &str| {
        for (i, c) in s.encode_utf16().take(to.len() - 1).enumerate() {
            to[i] = c;
        }
    };
    put(&mut d.szTip, "hle launcher");
    put(&mut d.szInfoTitle, title);
    put(&mut d.szInfo, text);
    // SAFETY: the structure lives through the calls.
    unsafe {
        if !Shell_NotifyIconW(NIM_MODIFY, &d).as_bool() {
            let _ = Shell_NotifyIconW(NIM_ADD, &d);
        }
    }
}

/// The notification icon taken away (the notification is gone, or the window closes).
fn notify_gone(hwnd: HWND) {
    use windows::Win32::UI::Shell::{NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW};
    let d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
    // SAFETY: the structure lives through the call; no icon there is fine.
    let _ = unsafe { Shell_NotifyIconW(NIM_DELETE, &d) };
}

/// A start's log in the temporary folder (LogFile off) and its report, left by a window that closed
/// while its game ran: taken away when no game runs.
fn remove_old_temp_logs() {
    if args().shot.is_some() || hle_private_bytes().is_some() {
        return;
    }
    let temp = std::env::temp_dir();
    for e in fs::read_dir(&temp).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let ours = (name.starts_with("hle-launcher-") && name.ends_with(".log"))
            || (name.starts_with("report-hle-launcher-") && name.ends_with(".md"));
        if ours && e.file_type().is_ok_and(|t| t.is_file()) {
            let _ = fs::remove_file(e.path());
        }
    }
}

/// How many starts' files the logs folder keeps (KeepLogs): None for all.
fn keep_logs(value: &str) -> Option<usize> {
    match value.parse::<usize>() {
        Ok(n @ (10 | 20 | 50)) => Some(n),
        _ => None,
    }
}

/// The time of a start a file of the logs folder belongs to: `run-<stamp>.log`, `run-<stamp>-caches.log`,
/// `report-<stamp>.md`, `report-<stamp>-caches.md`, `frametimes-<stamp>.txt` (`yyyyMMdd-HHmmss`).
/// None for any other file (the game search's log, the driver cache's, the pipeline times…).
fn start_stamp(name: &str) -> Option<&str> {
    let rest = ["run-", "report-", "frametimes-"].iter().find_map(|p| name.strip_prefix(p))?;
    let (stem, ext) = rest.rsplit_once('.')?;
    if !matches!(ext, "log" | "md" | "txt") {
        return None;
    }
    let stem = stem.strip_suffix("-caches").unwrap_or(stem);
    let b = stem.as_bytes();
    (b.len() == 15 && b[8] == b'-' && b.iter().enumerate().all(|(i, c)| i == 8 || c.is_ascii_digit())).then_some(stem)
}

/// The files of the starts past the newest `keep` in the logs folder (oldest first). The newest
/// start's are never among them.
fn logs_past(dir: &Path, keep: usize) -> Vec<PathBuf> {
    let names: Vec<String> =
        fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str().map(String::from)).collect();
    logs_past_of(&names, keep.max(1)).into_iter().map(|n| dir.join(n)).collect()
}

fn logs_past_of(names: &[String], keep: usize) -> Vec<String> {
    let mut stamps: Vec<&str> = names.iter().filter_map(|n| start_stamp(n)).collect();
    stamps.sort_unstable();
    stamps.dedup();
    let Some(&oldest_kept) = stamps.iter().rev().nth(keep.saturating_sub(1)) else { return Vec::new() };
    let mut out: Vec<String> = names.iter().filter(|n| start_stamp(n).is_some_and(|s| s < oldest_kept)).cloned().collect();
    out.sort();
    out
}

/// Files moved to the Recycle Bin, with no question nor progress window of Windows' own; whether it
/// went.
fn to_recycle_bin(files: &[PathBuf]) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, SHFILEOPSTRUCTW, SHFileOperationW};
    if files.is_empty() {
        return true;
    }
    // Each path ends with a 0, and the list with another one.
    let mut from: Vec<u16> = Vec::new();
    for f in files {
        from.extend(f.as_os_str().encode_wide());
        from.push(0);
    }
    from.push(0);
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: PCWSTR(from.as_ptr()),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT).0 as u16,
        ..Default::default()
    };
    // SAFETY: the list lives through the call; no window of ours is named.
    unsafe { SHFileOperationW(&mut op) == 0 && !op.fAnyOperationsAborted.as_bool() }
}

/// Keep logs: what the choice `n` would move to the Recycle Bin now (`plan`), or moves it (`now`).
fn keep_logs_job(n: &str, now: bool) {
    let n = n.trim().to_string();
    thread::spawn(move || {
        let dir = paths().logs.clone();
        let files = keep_logs(&n).map(|k| logs_past(&dir, k)).unwrap_or_default();
        let bytes: u64 = files.iter().filter_map(|f| fs::metadata(f).ok()).map(|m| m.len()).sum();
        if !now {
            return send(format!(r#"{{"kind":"keepLogsPlan","n":{},"files":{},"bytes":{bytes}}}"#, json_str(&n), files.len()));
        }
        if lock(&RUN).pid != 0 {
            return send(error("Not while the game runs: quit it first."));
        }
        let ok = to_recycle_bin(&files);
        send(format!(r#"{{"kind":"keepLogsDone","n":{},"ok":{ok},"files":{},"bytes":{bytes}}}"#, json_str(&n), files.len()));
    });
}

/// The local time: `yyyyMMdd-HHmmss` (a log's name), or `yyyy-MM-dd HH:mm` (when a start was).
fn local_time(for_name: bool) -> String {
    // SAFETY: a plain call.
    let t = unsafe { GetLocalTime() };
    if for_name {
        format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond)
    } else {
        format!("{:04}-{:02}-{:02} {:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
    }
}

/// Follows a start: its bars from their state file until the caches are made ahead (before the
/// title starts), then waits for it to end. A start of the title (not Preload now) is measured
/// meanwhile: the PC's commit once a second while hle.exe runs, kept when it ends (`Measured`).
fn watch(mut child: Child, state: &Path, log: &Path, preload: bool) {
    let began = Instant::now();
    let mut measured = Measured::default();
    // A start of the title: its phases followed in its output until the game's window is open.
    let mut launch = (!preload).then(|| Launch::new(log, began));
    let mut sampled: Option<Instant> = None;
    let mut seen = false;
    let mut stamp = None;
    let mut missing: Option<Instant> = None;
    let status: std::io::Result<ExitStatus> = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Ok(s),
            Err(e) => break Err(e),
            Ok(None) => {}
        }
        if !preload && sampled.is_none_or(|t| t.elapsed() >= SAMPLE_EVERY) {
            measured.sample();
            sampled = Some(Instant::now());
        }
        if let Some(l) = &mut launch {
            l.poll();
        }
        let mut done = false;
        if let Ok(m) = fs::metadata(state) {
            missing = None;
            let t = m.modified().ok();
            if t != stamp {
                stamp = t;
                if let Some(j) = fs::read_to_string(state).ok().as_deref().and_then(json_object) {
                    if j.replace(' ', "").contains("\"Done\":true") {
                        done = true;
                    } else {
                        seen = true;
                        send(format!(r#"{{"kind":"progress","state":{j}}}"#));
                    }
                }
            }
        } else if seen {
            // Gone for 1.5 s without its last word: over.
            let now = Instant::now();
            done = now.duration_since(*missing.get_or_insert(now)) > Duration::from_millis(1500);
        } else {
            done = began.elapsed() > NO_BARS_AFTER;
        }
        if done {
            let _ = fs::remove_file(state);
            send(format!(r#"{{"kind":"cachesDone","seen":{seen}}}"#));
            if preload {
                break child.wait();
            }
            // Minimized once the game's window is open (`Launch::poll`), not before: until then
            // this window shows how far the start is.
            break wait_measuring(&mut child, &mut measured, launch.as_mut());
        }
        thread::sleep(BARS_EVERY);
    };
    let code = status.as_ref().ok().and_then(ExitStatus::code).unwrap_or(-1);
    if !preload {
        measured.keep(log);
    }
    let tail = read_tail(log, 10);
    lock(&RUN).pid = 0;
    let seconds = began.elapsed().as_secs();
    // How the game went, beside the log and on Home (not after a preload: no game was played).
    let report = if preload {
        "null".to_owned()
    } else {
        match crate::report::read(log) {
            Some(mut r) => {
                // The Lab settings it ended with, before the Lab's engine tests it ran with (the log
                // says those): they go with the report, and with the logs sent.
                if let Ok(file) = game_settings_file() {
                    let mut lab = crate::lab::changed(&fs::read_to_string(file).unwrap_or_default());
                    lab.append(&mut r.lab);
                    r.lab = lab;
                }
                let file = crate::report::path_beside(log);
                let _ = fs::write(&file, crate::report::markdown(&r, log, seconds, code));
                crate::report::json(&r, &file)
            }
            None => "null".to_owned(),
        }
    };
    // The phase it ended in when the game's window never opened (null: it opened, or a preload).
    let stopped_in = match &mut launch {
        Some(l) => {
            l.poll();
            if l.phases.window_open() { "null".to_owned() } else { json_str(crate::launch::PHASES[l.phases.current()].0) }
        }
        None => "null".to_owned(),
    };
    send(format!(
        r#"{{"kind":"ended","preload":{preload},"code":{code},"seconds":{seconds},"log":{},"tail":{},"report":{report},"stoppedIn":{stopped_in}}}"#,
        json_path(log),
        json_lines(&tail)
    ));
    if !preload {
        post(WM_RESTORE_ME);
    }
}

/// Waits for the start to end, reading the PC's commit once a second meanwhile, and its phases
/// every [`BARS_EVERY`] until the game's window is open.
fn wait_measuring(child: &mut Child, measured: &mut Measured, mut launch: Option<&mut Launch>) -> std::io::Result<ExitStatus> {
    let h = HANDLE(child.as_raw_handle());
    let mut sampled = Instant::now();
    loop {
        let following = launch.as_ref().is_some_and(|l| !l.phases.window_open());
        let every = if following { BARS_EVERY } else { SAMPLE_EVERY };
        // SAFETY: the start's own process handle, which `child` holds through the call.
        let r = unsafe { WaitForSingleObject(h, every.as_millis() as u32) };
        if r != WAIT_TIMEOUT {
            return child.wait();
        }
        if let Some(l) = launch.as_deref_mut() {
            l.poll();
        }
        if sampled.elapsed() >= SAMPLE_EVERY {
            measured.sample();
            sampled = Instant::now();
        }
    }
}

/// A start of the title followed in its output (`launch.rs`): the lines written since the last
/// look, the phase they reach, sent to the page; when the game's window is open, what each phase
/// took is kept for the next starts' percentage and this window is minimized.
struct Launch {
    log: PathBuf,
    read: u64,
    carry: String,
    began: Instant,
    phases: crate::launch::Phases,
    expected: Option<[Duration; crate::launch::PHASES.len()]>,
    said: String,
    /// When the game's window opened; then the output is read on, once a second, until the title is
    /// ready at its menu (`every queued one is made`): after a wait of over a minute, a notification
    /// when another window is in front (Notify).
    opened: Option<Instant>,
    at_menu: bool,
}

impl Launch {
    fn new(log: &Path, began: Instant) -> Self {
        Launch {
            log: log.to_owned(),
            read: 0,
            carry: String::new(),
            began,
            phases: crate::launch::Phases::default(),
            expected: crate::launch::expected(&crate::launch::read_kept(&paths().phases)),
            said: String::new(),
            opened: None,
            // Not followed at all when the notification is off.
            at_menu: !notify_on(),
        }
    }

    /// The lines written since the last look (at most 4 MB at a time).
    fn new_lines(&mut self) -> String {
        if let Ok(mut f) = fs::File::open(&self.log)
            && f.seek(SeekFrom::Start(self.read)).is_ok()
        {
            let mut bytes = Vec::new();
            if f.take(4 << 20).read_to_end(&mut bytes).is_ok() && !bytes.is_empty() {
                let (text, used) = whole_utf8(&bytes);
                self.read += used as u64;
                self.carry.push_str(&text);
                if let Some(end) = self.carry.rfind('\n') {
                    return self.carry.drain(..=end).collect();
                }
            }
        }
        String::new()
    }

    fn poll(&mut self) {
        if self.phases.window_open() {
            if !self.at_menu && self.new_lines().contains("every queued one is made") {
                self.at_menu = true;
                let waited = self.opened.is_some_and(|t| t.elapsed() > Duration::from_secs(60));
                if waited && !game_in_front() && !this_window_in_front() {
                    if it() {
                        notify("Il gioco è pronto", "Shader preparati: il gioco è al menu.");
                    } else {
                        notify("The game is ready", "Shaders prepared: the game is at its menu.");
                    }
                }
            }
            return;
        }
        let now = self.began.elapsed();
        if let Ok(mut f) = fs::File::open(&self.log)
            && f.seek(SeekFrom::Start(self.read)).is_ok()
        {
            let mut bytes = Vec::new();
            if f.take(4 << 20).read_to_end(&mut bytes).is_ok() && !bytes.is_empty() {
                let (text, used) = whole_utf8(&bytes);
                self.read += used as u64;
                self.carry.push_str(&text);
                if let Some(end) = self.carry.rfind('\n') {
                    let whole: String = self.carry.drain(..=end).collect();
                    for line in whole.lines() {
                        self.phases.feed(line, now);
                    }
                }
            }
        }
        let p = self.phases.progress(now, self.expected.as_ref());
        let message = crate::launch::json(&p, now);
        if message != self.said {
            send(message.clone());
            self.said = message;
        }
        if self.phases.window_open() {
            self.opened = Some(Instant::now());
            if let Some(took) = self.phases.durations() {
                let file = &paths().phases;
                let _ = fs::write(file, crate::launch::with_start(&crate::launch::read_kept(file), &took));
            }
            post(WM_MINIMIZE_ME);
        }
    }
}

/// What a start of the title took of the PC's memory: the commit (what all the programs took of the
/// RAM and the page files together) at its peak and the least left under the limit, and hle.exe's own
/// memory at its peak.
struct Measured {
    when: String,
    began: Option<Instant>,
    last: Option<Instant>,
    peak_used: u64,
    limit_at_peak: u64,
    least_left: u64,
    peak_game: u64,
    samples: u32,
}

impl Default for Measured {
    fn default() -> Self {
        Measured {
            when: String::new(),
            began: None,
            last: None,
            peak_used: 0,
            limit_at_peak: 0,
            least_left: u64::MAX,
            peak_game: 0,
            samples: 0,
        }
    }
}

impl Measured {
    /// One reading, while hle.exe runs.
    fn sample(&mut self) {
        let Some(game) = hle_private_bytes() else { return };
        let Some((used, limit)) = commit() else { return };
        let now = Instant::now();
        if self.began.is_none() {
            self.began = Some(now);
            self.when = local_time(false);
        }
        if used > self.peak_used {
            self.peak_used = used;
            self.limit_at_peak = limit;
        }
        self.least_left = self.least_left.min(limit.saturating_sub(used));
        self.peak_game = self.peak_game.max(game);
        if game >= TITLE_BYTES {
            self.samples += 1;
        }
        self.last = Some(now);
    }

    /// Kept by `launcher.ps1 -MemoryRun` (with the layer's words in the start's output), when the
    /// title ran a minute or more.
    fn keep(&self, log: &Path) {
        if self.samples < LEAST_SAMPLES {
            return;
        }
        let Some(script) = paths().script() else { return };
        let minutes = match (self.began, self.last) {
            (Some(a), Some(b)) => b.duration_since(a).as_secs() / 60,
            _ => 0,
        };
        let file = temp_file("memory", "txt");
        let text = format!(
            "When={}\r\nMinutes={minutes}\r\nPeakUsed={}\r\nLimitAtPeak={}\r\nLeastLeft={}\r\nPeakGame={}\r\nSamples={}\r\nOut={}\r\n",
            self.when,
            self.peak_used,
            self.limit_at_peak,
            self.least_left,
            self.peak_game,
            self.samples,
            log.display()
        );
        if fs::write(&file, text).is_ok() {
            let _ = engine(&script).arg("-MemoryRun").arg(&file).arg("-Settings").arg(&paths().settings).status();
        }
        let _ = fs::remove_file(&file);
    }
}

/// The PC's commit in bytes: in use, and the limit (the RAM and the page files).
fn commit() -> Option<(u64, u64)> {
    let mut i = PERFORMANCE_INFORMATION { cb: size_of::<PERFORMANCE_INFORMATION>() as u32, ..Default::default() };
    // SAFETY: a structure of ours, of the size given.
    unsafe { GetPerformanceInfo(&mut i, i.cb).ok()? };
    let page = i.PageSize as u64;
    Some((i.CommitTotal as u64 * page, i.CommitLimit as u64 * page))
}

/// The memory of its own every hle.exe has (private bytes), summed; None when none runs.
fn hle_private_bytes() -> Option<u64> {
    // SAFETY: a snapshot of the processes, walked and closed here; each process opened only to read
    // its memory counters, and closed.
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut found = false;
        let mut sum = 0u64;
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            let len = e.szExeFile.iter().position(|&c| c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case("hle.exe") {
                found = true;
                if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                    let mut c = PROCESS_MEMORY_COUNTERS_EX { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32, ..Default::default() };
                    if GetProcessMemoryInfo(h, (&raw mut c).cast::<PROCESS_MEMORY_COUNTERS>(), c.cb).is_ok() {
                        sum += c.PrivateUsage as u64;
                    }
                    let _ = CloseHandle(h);
                }
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
        found.then_some(sum)
    }
}

/// Stops the start and all it started (the title too) at once.
fn stop() {
    let pid = lock(&RUN).pid;
    if pid == 0 {
        return;
    }
    let r = Command::new("taskkill")
        .args(["/PID", &pid.to_string(), "/T", "/F"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    if let Err(e) = r {
        send(error(&format!("taskkill did not start: {e}")));
    }
}

/// Opens one of the places the window knows (only those): the last log, the logs folder, the
/// settings file, the repository folder, the cache folder, the last game's report.
fn open(what: &str) {
    let p = paths();
    let target = match what {
        "log" => lock(&RUN).log.clone(),
        "report" => lock(&RUN).log.as_deref().map(crate::report::path_beside),
        "logs" => {
            let _ = fs::create_dir_all(&p.logs);
            Some(p.logs.clone())
        }
        "settings" => Some(p.settings.clone()),
        "backups" => {
            let b = crate::saves::backups(&local_dir());
            let _ = fs::create_dir_all(&b);
            Some(b)
        }
        "data" => local_dir().join("hle").is_dir().then(|| local_dir().join("hle")),
        "repo" => p.repo.clone(),
        "caches" => lock(&CACHE_DIR).clone(),
        _ => None,
    };
    let Some(target) = target.filter(|t| t.exists()) else {
        return send(error("Not there yet."));
    };
    let h = HSTRING::from(target.as_path());
    // SAFETY: Windows opens it with what opens it; the string lives through the call.
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(h.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
}

/// Browse: Windows' own dialog for a file (your copy's executable, hle.toml) or a folder (AMD's
/// DLLs), opened where the current one is; the path picked, or None.
fn pick(hwnd: HWND, key: &str, current: &str) -> Option<String> {
    let folder = matches!(key, "FidelityFX" | "Setup");
    let (title, filter) = match key {
        "Exe" => (w!("Your copy's executable"), Some((w!("Programs (*.exe)"), w!("*.exe")))),
        "Config" => (w!("The settings file (hle.toml)"), Some((w!("Settings (*.toml)"), w!("*.toml")))),
        "Icon" => (w!("The launcher's icon"), Some((w!("Icons (*.ico)"), w!("*.ico")))),
        "Setup" => (w!("Where to install hle-d3d12-amd (a folder hle-d3d12-amd is made inside it)"), None),
        _ => (w!("The folder with AMD's FidelityFX DLLs for PC"), None),
    };
    let current = Path::new(current.trim().trim_matches('"'));
    let near = if folder { Some(current) } else { current.parent() };
    let near = near.filter(|d| !d.as_os_str().is_empty() && d.is_dir()).map(HSTRING::from);
    // SAFETY: Windows' file dialog, made here, shown modally over this window and read on its thread,
    // with strings that live through the calls.
    unsafe {
        let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let kind = if folder { FOS_PICKFOLDERS } else { FOS_FILEMUSTEXIST };
        let options = d.GetOptions().unwrap_or_default() | FOS_FORCEFILESYSTEM | FOS_PATHMUSTEXIST | FOS_NOCHANGEDIR | kind;
        let _ = d.SetOptions(options);
        let _ = d.SetTitle(title);
        if let Some((name, spec)) = filter {
            let _ = d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: name, pszSpec: spec }]);
        }
        if let Some(near) = &near
            && let Ok(item) = SHCreateItemFromParsingName::<_, _, IShellItem>(PCWSTR(near.as_ptr()), None)
        {
            let _ = d.SetFolder(&item);
        }
        d.Show(Some(hwnd)).ok()?;
        let p = d.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        Some(take_string(p))
    }
}

/// The desktop shortcut's name (as scripts\setup.ps1 names it).
const SHORTCUT: &str = "hle-d3d12-amd.lnk";

/// The desktop shortcut when it is there (Home shows it made, and does not make it again).
fn shortcut_there() -> Option<PathBuf> {
    shortcut_in(false)
}

/// The shortcut on the desktop, or in the Start menu's programs (`start`), when it is there.
fn shortcut_in(start: bool) -> Option<PathBuf> {
    shortcut_folder(start).map(|d| d.join(SHORTCUT)).filter(|lnk| lnk.is_file())
}

fn shortcut_folder(start: bool) -> Option<PathBuf> {
    if start { programs() } else { desktop() }
}

/// The Start menu's programs folder of this user: a shortcut there is found by Windows' search.
fn programs() -> Option<PathBuf> {
    use windows::Win32::UI::Shell::FOLDERID_Programs;
    // SAFETY: a path Windows allocates for us, taken and freed by take_string.
    unsafe { SHGetKnownFolderPath(&FOLDERID_Programs, KF_FLAG_DEFAULT, None).ok().map(|p| PathBuf::from(take_string(p))) }
}

/// Both shortcuts, for Settings › Shortcuts.
fn shortcuts_state() -> String {
    format!(
        r#"{{"kind":"shortcuts","desktop":{},"start":{}}}"#,
        shortcut_in(false).as_deref().map_or("null".to_string(), json_path),
        shortcut_in(true).as_deref().map_or("null".to_string(), json_path)
    )
}

/// The shortcut hle-d3d12-amd.lnk on the desktop or in the Start menu (`start`), made or taken away:
/// it opens this program, on the choices file this window was opened on (`-Settings`) when it was
/// given one. Not written again when it is there.
fn shortcut(start: bool, remove: bool) -> String {
    let said = |level: &str, there: Option<&Path>, text: &str| {
        format!(
            r#"{{"kind":"shortcut","start":{start},"level":{},"there":{},"text":{}}}"#,
            json_str(level),
            there.map_or("null".to_string(), json_path),
            json_str(text)
        )
    };
    let it = it();
    if remove {
        return match shortcut_in(start) {
            None => said("ok", None, if it { "Non c'è." } else { "Not there." }),
            Some(lnk) => match fs::remove_file(&lnk) {
                Ok(()) => said("ok", None, if it { "Tolto." } else { "Taken away." }),
                Err(e) => said("bad", Some(&lnk), &format!("{}: {e}.", if it { "Non tolto" } else { "Not taken away" })),
            },
        };
    }
    if let Some(lnk) = shortcut_in(start) {
        return said("ok", Some(&lnk), &format!("{} {}.", if it { "C'è già:" } else { "Already there:" }, lnk.display()));
    }
    let made = || -> std::result::Result<PathBuf, String> {
        // The release launcher of this folder when there is one: the one Update builds again in the same
        // place, so the shortcut keeps opening the newest.
        let release = paths().repo.as_ref().map(|r| r.join("target").join("release").join("hle-launcher.exe")).filter(|e| e.is_file());
        let exe = match release {
            Some(e) => e,
            None => std::env::current_exe().map_err(|e| e.to_string())?,
        };
        let folder = shortcut_folder(start).ok_or_else(|| "the folder was not found".to_string())?;
        let _ = fs::create_dir_all(&folder);
        let lnk = folder.join(SHORTCUT);
        let dir = paths().repo.clone().or_else(|| exe.parent().map(Path::to_path_buf)).unwrap_or_default();
        let arguments = shortcut_arguments(args().settings.as_deref());
        write_shortcut(&lnk, &exe, &dir, &arguments).map_err(|e| e.message())?;
        Ok(lnk)
    };
    match made() {
        Ok(lnk) => said("ok", Some(&lnk), &format!("{} {}.", if it { "Fatto:" } else { "Made:" }, lnk.display())),
        Err(e) => said("bad", None, &format!("{} {e}.", if it { "Non fatto:" } else { "Not made:" })),
    }
}

/// The shortcut's arguments: `-Settings "<file>"` for a window opened on its own choices file, else none.
fn shortcut_arguments(settings: Option<&Path>) -> String {
    match settings {
        Some(file) => format!("-Settings \"{}\"", std::path::absolute(file).unwrap_or_else(|_| file.to_path_buf()).display()),
        None => String::new(),
    }
}

fn desktop() -> Option<PathBuf> {
    // SAFETY: a path Windows allocates for us, taken and freed by take_string.
    unsafe { SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok().map(|p| PathBuf::from(take_string(p))) }
}

/// A shortcut `lnk` to `target` with `arguments`, started in `dir`; COM must be on in this thread.
fn write_shortcut(lnk: &Path, target: &Path, dir: &Path, arguments: &str) -> Result<()> {
    let (lnk, target, dir, arguments) = (HSTRING::from(lnk), HSTRING::from(target), HSTRING::from(dir), HSTRING::from(arguments));
    // SAFETY: the shell's own shortcut object, with strings that live through the calls.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(PCWSTR(target.as_ptr()))?;
        link.SetArguments(PCWSTR(arguments.as_ptr()))?;
        link.SetWorkingDirectory(PCWSTR(dir.as_ptr()))?;
        link.SetDescription(w!("hle-d3d12-amd: the start window (hle-launcher.exe)"))?;
        set_link_icon(&link)?;
        link.cast::<IPersistFile>()?.Save(PCWSTR(lnk.as_ptr()), true)
    }
}

// ---------------------------------------------------------------------------------------------
// The launcher's icon. The picture is never in the repository: the one picked on this PC
// (%LOCALAPPDATA%\hle\icon.ico, from the Files tab), else the exe's own (built in when the PC that
// built it had one: build.rs), else Windows' plain one.

/// Where the icon picked on this PC is kept.
/// (None before the paths are known, as in the tests.)
fn icon_path() -> Option<PathBuf> {
    PATHS.get()?.logs.parent().map(|d| d.join("icon.ico"))
}

fn icon_there() -> Option<PathBuf> {
    icon_path().filter(|p| p.is_file())
}

/// An .ico file's first bytes: reserved 0, type 1, at least one picture.
fn is_ico(bytes: &[u8]) -> bool {
    bytes.len() > 22 && bytes[..4] == [0, 0, 1, 0] && u16::from_le_bytes([bytes[4], bytes[5]]) > 0
}

/// The window's two icons (title bar and taskbar), from the icon picked on this PC or the exe's own.
/// Whether Windows itself can load the .ico (its header alone can pass with a damaged file).
fn ico_loads(path: &Path) -> bool {
    let name = HSTRING::from(path);
    // SAFETY: a string that lives through the call; the icon loaded is destroyed at once.
    unsafe {
        match LoadImageW(None, PCWSTR(name.as_ptr()), IMAGE_ICON, 32, 32, LR_LOADFROMFILE) {
            Ok(h) => {
                let _ = DestroyIcon(HICON(h.0));
                true
            }
            Err(_) => false,
        }
    }
}

fn set_icons(hwnd: HWND) {
    let picked = icon_there().map(|p| HSTRING::from(p.as_path()));
    // SAFETY: icons loaded for this window (not shared, so the ones they replace are ours to destroy),
    // with a string that lives through the calls.
    unsafe {
        let load = |cx: i32, cy: i32| -> Option<HICON> {
            if let Some(p) = &picked
                && let Ok(h) = LoadImageW(None, PCWSTR(p.as_ptr()), IMAGE_ICON, cx, cy, LR_LOADFROMFILE)
            {
                return Some(HICON(h.0));
            }
            let instance = GetModuleHandleW(None).ok()?;
            // MAKEINTRESOURCE(1): the icon build.rs puts in.
            LoadImageW(Some(instance.into()), PCWSTR(std::ptr::without_provenance::<u16>(1)), IMAGE_ICON, cx, cy, LR_DEFAULTCOLOR).ok().map(|h| HICON(h.0))
        };
        for (which, cx, cy) in [(ICON_BIG, SM_CXICON, SM_CYICON), (ICON_SMALL, SM_CXSMICON, SM_CYSMICON)] {
            let icon = load(GetSystemMetrics(cx), GetSystemMetrics(cy));
            let old = SendMessageW(hwnd, WM_SETICON, Some(WPARAM(which as usize)), Some(LPARAM(icon.map_or(0, |i| i.0 as isize))));
            if old.0 != 0 {
                let _ = DestroyIcon(HICON(old.0 as *mut _));
            }
        }
    }
}

/// A shortcut's icon: the one picked on this PC, else its program's own.
fn set_link_icon(link: &IShellLinkW) -> Result<()> {
    let icon = icon_there().map(|p| HSTRING::from(p.as_path())).unwrap_or_default();
    // SAFETY: the shell's shortcut object; the string lives through the call.
    unsafe { link.SetIconLocation(PCWSTR(icon.as_ptr()), 0) }
}

/// The desktop shortcut's icon set again, without touching where it points.
fn shortcut_icon_again(lnk: &Path) -> Result<()> {
    let name = HSTRING::from(lnk);
    // SAFETY: the shell's shortcut object, loaded from the file and saved back to it.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        let file = link.cast::<IPersistFile>()?;
        file.Load(PCWSTR(name.as_ptr()), STGM_READ)?;
        set_link_icon(&link)?;
        file.Save(PCWSTR(name.as_ptr()), true)
    }
}

/// Launcher icon: the .ico picked kept as this PC's (`Some`), or taken away (`None`); then the window,
/// the desktop shortcut and the installed-apps entry show it.
fn icon_changed(hwnd: HWND, picked: Option<&Path>) -> String {
    let say = |level: &str, text: &str| {
        format!(
            r#"{{"kind":"icon","icon":{},"level":{},"text":{}}}"#,
            icon_there().as_deref().map_or("null".to_string(), json_path),
            json_str(level),
            json_str(text)
        )
    };
    let Some(dest) = icon_path() else { return say("bad", "No place to keep it.") };
    let done = match picked {
        Some(src) => match fs::read(src) {
            Ok(bytes) if is_ico(&bytes) && !ico_loads(src) => return say("bad", "Windows could not read that .ico (a damaged file?): not kept."),
            Ok(bytes) if is_ico(&bytes) => {
                let new = dest.with_extension("ico.new");
                let r = dest
                    .parent()
                    .map_or(Ok(()), fs::create_dir_all)
                    .and_then(|()| fs::write(&new, &bytes))
                    .and_then(|()| fs::rename(&new, &dest));
                match r {
                    Ok(()) => "Kept: this window, the desktop shortcut and the installed-apps entry show it.",
                    Err(e) => return say("bad", &format!("Not kept: {e}.")),
                }
            }
            Ok(_) => return say("bad", "That is not an .ico file."),
            Err(e) => return say("bad", &format!("Not read: {e}.")),
        },
        None => match fs::remove_file(&dest) {
            Ok(()) => "Back to the launcher's own icon.",
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => "Back to the launcher's own icon.",
            Err(e) => return say("bad", &format!("Not taken away: {e}.")),
        },
    };
    set_icons(hwnd);
    for lnk in [shortcut_in(false), shortcut_in(true)].into_iter().flatten() {
        let _ = shortcut_icon_again(&lnk);
    }
    // Explorer keeps icons it showed: told that they changed.
    // SAFETY: a plain notification, no items.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    if let Some(repo) = paths().repo.clone().filter(|r| ready_made(r)) {
        let _ = register_installed(&repo);
    }
    say("ok", done)
}

/// `-Shot`: the page as drawn, to the PNG, and what the page found wrong next to it; then closes.
fn photograph(report: &str) {
    let Some(png) = args().shot.clone() else { return };
    let txt = PathBuf::from(format!("{}.txt", png.display()));
    let _ = fs::write(&txt, report);
    let Some((_, webview)) = view() else { return post(WM_CLOSE) };
    let name = HSTRING::from(png.as_path());
    // SAFETY: the view of this window, on its thread; the stream is kept until the photograph is done.
    let r = unsafe {
        SHCreateStreamOnFileEx(PCWSTR(name.as_ptr()), (STGM_CREATE | STGM_WRITE).0, 0x80, true, None::<&IStream>).and_then(|stream| {
            let done: ICoreWebView2CapturePreviewCompletedHandler =
                Photographed { stream: RefCell::new(Some(stream.clone())), txt: txt.clone() }.into();
            webview.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &done)
        })
    };
    if let Err(e) = r {
        let _ = fs::write(&txt, format!("{report}\nNot photographed: {}\n", e.message()));
        post(WM_CLOSE);
    }
}

#[implement(ICoreWebView2CapturePreviewCompletedHandler)]
struct Photographed {
    stream: RefCell<Option<IStream>>,
    txt: PathBuf,
}

impl ICoreWebView2CapturePreviewCompletedHandler_Impl for Photographed_Impl {
    fn Invoke(&self, errorcode: HRESULT) -> Result<()> {
        // The file is closed with the stream.
        self.stream.borrow_mut().take();
        if let Err(e) = errorcode.ok() {
            let before = fs::read_to_string(&self.txt).unwrap_or_default();
            let _ = fs::write(&self.txt, format!("{before}\nNot photographed: {}\n", e.message()));
        }
        post(WM_CLOSE);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// KeepLogs: the files of a start are known by its time; the newest N starts stay, the others go,
    /// other files are never touched.
    #[test]
    fn keep_logs_takes_only_older_starts() {
        assert_eq!(start_stamp("run-20261217-101500.log"), Some("20261217-101500"));
        assert_eq!(start_stamp("run-20261217-101500-caches.log"), Some("20261217-101500"));
        assert_eq!(start_stamp("report-20261217-101500.md"), Some("20261217-101500"));
        assert_eq!(start_stamp("frametimes-20261217-101500.txt"), Some("20261217-101500"));
        assert_eq!(start_stamp("run-latest.log"), None);
        assert_eq!(start_stamp("update.log"), None);
        assert_eq!(start_stamp("run-2026121-1015000.log"), None);
        let names: Vec<String> = [
            "run-20261215-090000.log",
            "report-20261215-090000.md",
            "run-20261216-090000.log",
            "frametimes-20261216-090000.txt",
            "run-20261217-090000.log",
            "update.log",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        assert_eq!(logs_past_of(&names, 2), vec!["report-20261215-090000.md".to_string(), "run-20261215-090000.log".to_string()]);
        assert_eq!(logs_past_of(&names, 3), Vec::<String>::new());
        assert_eq!(logs_past_of(&names, 1).len(), 4);
        assert_eq!(keep_logs("all"), None);
        assert_eq!(keep_logs("20"), Some(20));
        assert_eq!(keep_logs("7"), None);
    }

    /// The remembered place: read back as written; a tiny or broken one is not used.
    #[test]
    fn window_place_reads_back() {
        let p = Placement { remember: true, place: Some((false, 10, 20, 1050, 700)) };
        assert_eq!(placement_of(&placement_text(&p)), p);
        assert_eq!(placement_of("placement=0,10,20,50,40"), Placement { remember: true, place: None });
        assert_eq!(placement_of("remember=0"), Placement { remember: false, place: None });
        assert_eq!(placement_of(""), Placement { remember: true, place: None });
        assert_eq!(zoom_of("text=115\nother=1"), 115);
        assert_eq!(zoom_of("text=140"), 100);
    }

    /// CHANGELOG.md's versions: the headings with their items, a wrapped item joined, the intro left out.
    #[test]
    fn changelog_reads_versions_and_wrapped_items() {
        let text = "# Changelog\n\nWhat is new.\n\n## 2026-12-11 Two\n\n- First item\n- Second item,\n  wrapped\n\n## 2026-12-10 One\n- Only item\n";
        let v = changelog_versions(text);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].0, "2026-12-11 Two");
        assert_eq!(v[0].1, vec!["First item".to_string(), "Second item, wrapped".to_string()]);
        assert_eq!(v[1].1, vec!["Only item".to_string()]);
        assert_eq!(changelog_json(""), "[]");
        assert!(changelog_json(text).starts_with(r#"[{"head":"2026-12-11 Two","items":["First item""#));
    }

    /// Change folder: hle-d3d12-amd inside the folder picked, or the folder itself when it has that
    /// name; nothing left behind by the check.
    #[test]
    fn setup_target_names_its_folder() {
        let root = std::env::temp_dir().join(format!("hle-setup-target-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let dir = setup_target(&root).unwrap();
        assert_eq!(dir, root.join(SETUP_NAME));
        assert!(!dir.exists(), "the write check leaves no folder behind");
        let named = root.join("HLE-D3D12-AMD");
        fs::create_dir_all(&named).unwrap();
        assert_eq!(setup_target(&named).unwrap(), named);
        assert_eq!(fs::read_dir(&named).unwrap().count(), 0, "the write check leaves no file behind");
        fs::remove_dir_all(&root).unwrap();
    }

    /// The desktop shortcut's own writing, into a folder of the test's.
    #[test]
    fn a_shortcut_is_written() {
        // SAFETY: COM for this test's thread.
        let _ = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
        let dir = std::env::temp_dir().join(format!("hle-launcher-shortcut-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let lnk = dir.join("test.lnk");
        let exe = std::env::current_exe().unwrap();
        write_shortcut(&lnk, &exe, &dir, &shortcut_arguments(Some(Path::new(r"C:\x\choices.ini")))).unwrap();
        let bytes = fs::read(&lnk).unwrap();
        let _ = fs::remove_dir_all(&dir);
        assert_eq!(shortcut_arguments(Some(Path::new(r"C:\x\choices.ini"))), r#"-Settings "C:\x\choices.ini""#);
        assert_eq!(shortcut_arguments(None), "");
        // A shell link starts with its header's size, 0x4C.
        assert!(bytes.len() > 0x4C && bytes[..4] == [0x4C, 0, 0, 0], "not a shortcut: {} bytes", bytes.len());
    }

    /// The readings the Memory tab is made of: the commit, and the memory of a process by its name
    /// (none named hle.exe while the tests run, or some: either way no failure).
    #[test]
    fn the_commit_is_read() {
        let (used, limit) = commit().expect("GetPerformanceInfo");
        assert!(used > 0 && limit >= used, "used {used}, limit {limit}");
        let _ = hle_private_bytes();
    }
}
