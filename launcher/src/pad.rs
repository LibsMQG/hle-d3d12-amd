//! PlayStation pads read straight from HID, for the page's controller: the DualShock 4 (both
//! revisions and Sony's wireless adapter), the DualSense and the DualSense Edge, over USB and
//! Bluetooth. The page's Gamepad API does not always list them (WebView2 sees XInput pads
//! everywhere, Sony's only on some PCs and setups), so this reads them as the engine does
//! (`crates/hle-system/src/modules/gameinput/playstation.rs`, whose report layouts these are) and
//! hands the page their state in the browser's standard layout; the page reads it beside the
//! Gamepad API's pads.
//!
//! Only while the launcher's window is the one in front: a scan for Sony pads then, a reader
//! thread per pad, and every pad let go as soon as another window is in front (the game's own,
//! above all), so nothing here reads a pad while the game runs. No log lines.

/// The pads read: vendor Sony, and the products below.
const SONY: u16 = 0x054C;

/// Which of Sony's pads a product id is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Sony {
    DualShock4,
    DualSense,
}

impl Sony {
    pub(crate) fn of(vendor: u16, product: u16) -> Option<Sony> {
        match (vendor, product) {
            // Both revisions, and the wireless adapter.
            (SONY, 0x05C4 | 0x09CC | 0x0BA0) => Some(Sony::DualShock4),
            // DualSense and DualSense Edge.
            (SONY, 0x0CE6 | 0x0DF2) => Some(Sony::DualSense),
            _ => None,
        }
    }

    /// The calibration feature report: asking for it switches a pad on Bluetooth from its short
    /// reports to the full ones.
    #[cfg(windows)]
    fn full_reports_feature(self) -> u8 {
        match self {
            Sony::DualShock4 => 0x02,
            Sony::DualSense => 0x05,
        }
    }
}

/// A pad's state in the browser's standard layout: bit `i` of `buttons` is the Gamepad API's
/// button `i` (0 cross, 1 circle, 2 square, 3 triangle, 4 L1, 5 R1, 6 L2, 7 R2, 8 share or
/// create, 9 options, 10 L3, 11 R3, 12 up, 13 down, 14 left, 15 right, 16 PS, 17 touchpad), and
/// the axes are left x, left y, right x, right y from -1 to 1, down positive, in hundredths.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct State {
    pub buttons: u32,
    pub axes: [i8; 4],
}

/// Offsets of `(sticks, triggers, buttons)` inside a Sony input report (as the engine's).
fn offsets(pad: Sony, report_id: u8, bluetooth: bool) -> Option<(usize, usize, usize)> {
    match (pad, report_id, bluetooth) {
        (Sony::DualSense, 0x01, false) => Some((1, 5, 8)),
        (Sony::DualSense, 0x31, true) => Some((2, 6, 9)),
        (Sony::DualSense, 0x01, true) => Some((1, 8, 5)),
        (Sony::DualShock4, 0x01, _) => Some((1, 8, 5)),
        (Sony::DualShock4, 0x11, _) => Some((3, 10, 7)),
        _ => None,
    }
}

/// The bits of the three button bytes, by standard button: (byte, mask, button).
const BITS: [(usize, u8, u32); 14] = [
    (0, 0x20, 0),  // cross
    (0, 0x40, 1),  // circle
    (0, 0x10, 2),  // square
    (0, 0x80, 3),  // triangle
    (1, 0x01, 4),  // L1
    (1, 0x02, 5),  // R1
    (1, 0x04, 6),  // L2
    (1, 0x08, 7),  // R2
    (1, 0x10, 8),  // share / create
    (1, 0x20, 9),  // options
    (1, 0x40, 10), // L3
    (1, 0x80, 11), // R3
    (2, 0x01, 16), // PS
    (2, 0x02, 17), // touchpad click
];

/// The pad in one input report; `None` for a report of another kind. A stick within 0.08 of the
/// middle reads 0 (an idle Sony stick wanders a little), so a pad at rest does not change.
pub(crate) fn parse(pad: Sony, report: &[u8], bluetooth: bool) -> Option<State> {
    let (sticks, _triggers, buttons) = offsets(pad, *report.first()?, bluetooth)?;
    if report.len() < sticks + 4 || report.len() < buttons + 3 {
        return None;
    }
    let b = &report[buttons..buttons + 3];
    // The d-pad: a hat in the low nibble, 0 up then clockwise in eighths, 8 and above let go.
    let hat: u32 = match b[0] & 0xF {
        0 => 1 << 12,
        1 => 1 << 12 | 1 << 15,
        2 => 1 << 15,
        3 => 1 << 15 | 1 << 13,
        4 => 1 << 13,
        5 => 1 << 13 | 1 << 14,
        6 => 1 << 14,
        7 => 1 << 14 | 1 << 12,
        _ => 0,
    };
    let buttons = BITS.iter().filter(|&&(i, m, _)| b[i] & m != 0).fold(hat, |all, &(_, _, n)| all | 1 << n);
    let axis = |v: u8| {
        let f = ((f32::from(v) - 127.5) / 127.5).clamp(-1.0, 1.0);
        if f.abs() < 0.08 { 0 } else { (f * 100.0).round() as i8 }
    };
    let s = &report[sticks..sticks + 4];
    Some(State { buttons, axes: [axis(s[0]), axis(s[1]), axis(s[2]), axis(s[3])] })
}

/// The message for the page: every pad read now (none when the list is empty).
pub(crate) fn message(pads: &[(u64, Sony, State)]) -> String {
    let items: Vec<String> = pads
        .iter()
        .map(|(id, pad, s)| {
            let name = match pad {
                Sony::DualShock4 => "DualShock 4",
                Sony::DualSense => "DualSense",
            };
            format!(
                r#"{{"id":{id},"name":"{name}","buttons":{},"axes":[{},{},{},{}]}}"#,
                s.buttons, s.axes[0], s.axes[1], s.axes[2], s.axes[3]
            )
        })
        .collect();
    format!(r#"{{"kind":"pads","pads":[{}]}}"#, items.join(","))
}

#[cfg(windows)]
pub(crate) use host::start;

#[cfg(windows)]
mod host {
    use super::{Sony, State, message, parse};
    use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
    use std::sync::{Mutex, PoisonError};
    use std::thread;
    use std::time::Duration;
    use windows::Win32::Devices::DeviceAndDriverInstallation::{
        DIGCF_DEVICEINTERFACE, DIGCF_PRESENT, SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW, SetupDiGetDeviceInterfaceDetailW,
    };
    use windows::Win32::Devices::HumanInterfaceDevice::{
        HIDD_ATTRIBUTES, HIDP_CAPS, HIDP_STATUS_SUCCESS, HidD_FreePreparsedData, HidD_GetAttributes, HidD_GetFeature,
        HidD_GetHidGuid, HidD_GetPreparsedData, HidP_GetCaps, PHIDP_PREPARSED_DATA,
    };
    use windows::Win32::Foundation::{CloseHandle, GENERIC_READ, GENERIC_WRITE, HANDLE, HWND};
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING, ReadFile,
    };
    use windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    use windows::core::PCWSTR;

    /// How often the window in front is looked at, and Sony's pads looked for while it is ours.
    const SCAN: Duration = Duration::from_millis(700);

    struct Pad {
        id: u64,
        path: Vec<u16>,
        kind: Sony,
        state: State,
    }

    static PADS: Mutex<Vec<Pad>> = Mutex::new(Vec::new());
    static WINDOW: AtomicIsize = AtomicIsize::new(0);

    fn pads() -> std::sync::MutexGuard<'static, Vec<Pad>> {
        PADS.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn in_front() -> bool {
        // SAFETY: no arguments.
        let front = unsafe { GetForegroundWindow() };
        let ours = WINDOW.load(Ordering::Acquire);
        ours != 0 && front.0 as isize == ours
    }

    /// Starts the scan for the window `hwnd`; `send` takes a message for the page, from any thread.
    pub(crate) fn start(hwnd: HWND, send: fn(String)) {
        WINDOW.store(hwnd.0 as isize, Ordering::Release);
        thread::spawn(move || {
            loop {
                if in_front() {
                    for path in sony_paths() {
                        if pads().iter().any(|p| p.path == path) {
                            continue;
                        }
                        if let Some((handle, kind, bluetooth, length)) = open(&path) {
                            read(handle, kind, bluetooth, length, path, send);
                        }
                    }
                }
                thread::sleep(SCAN);
            }
        });
    }

    /// The pad at `path` opened (shared: the game may open it too), which pad it is, whether it is
    /// on Bluetooth and its input report's length; switched to full reports on Bluetooth.
    fn open(path: &[u16]) -> Option<(HANDLE, Sony, bool, usize)> {
        let mut name = path.to_vec();
        name.push(0);
        // SAFETY: a terminated path; no security attributes or template.
        let handle = unsafe {
            CreateFileW(
                PCWSTR(name.as_ptr()),
                (GENERIC_READ | GENERIC_WRITE).0,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                None,
                OPEN_EXISTING,
                FILE_FLAGS_AND_ATTRIBUTES(0),
                None,
            )
        }
        .ok()?;
        let close = |h: HANDLE| {
            // SAFETY: opened above, nothing else has it.
            let _ = unsafe { CloseHandle(h) };
        };
        let mut attributes = HIDD_ATTRIBUTES { Size: size_of::<HIDD_ATTRIBUTES>() as u32, ..Default::default() };
        // SAFETY: an open device and room for its attributes.
        let kind = unsafe { HidD_GetAttributes(handle, &mut attributes) }
            .then(|| Sony::of(attributes.VendorID, attributes.ProductID))
            .flatten();
        let Some(kind) = kind else {
            close(handle);
            return None;
        };
        let mut data = PHIDP_PREPARSED_DATA::default();
        let mut caps = HIDP_CAPS::default();
        // SAFETY: the device is open; `data` is freed after its one use.
        let ok = unsafe {
            HidD_GetPreparsedData(handle, &mut data) && {
                let status = HidP_GetCaps(data, &mut caps);
                let _ = HidD_FreePreparsedData(data);
                status == HIDP_STATUS_SUCCESS
            }
        };
        if !ok || caps.InputReportByteLength == 0 || caps.FeatureReportByteLength == 0 {
            close(handle);
            return None;
        }
        let lower = String::from_utf16_lossy(path).to_ascii_lowercase();
        let length = usize::from(caps.InputReportByteLength);
        let bluetooth = lower.contains("{00001124-") || length > 64;
        // The calibration report: on Bluetooth it switches the pad to full reports; a pad listed but
        // switched off (or the adapter without a pad) does not answer.
        let mut feature = vec![0u8; usize::from(caps.FeatureReportByteLength)];
        feature[0] = kind.full_reports_feature();
        // SAFETY: the buffer is as long as we say.
        if !unsafe { HidD_GetFeature(handle, feature.as_mut_ptr().cast(), feature.len() as u32) } {
            close(handle);
            return None;
        }
        Some((handle, kind, bluetooth, length))
    }

    /// A reader for one pad: its reports until it goes away or another window is in front, the
    /// page told of every change.
    fn read(handle: HANDLE, kind: Sony, bluetooth: bool, length: usize, path: Vec<u16>, send: fn(String)) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        pads().push(Pad { id, path, kind, state: State::default() });
        let raw = handle.0 as isize;
        thread::spawn(move || {
            let handle = HANDLE(raw as *mut _);
            let mut buffer = vec![0u8; length];
            loop {
                if !in_front() {
                    break;
                }
                let mut got = 0u32;
                // SAFETY: a device opened for synchronous reads, into a buffer we own; Sony's pads
                // send reports all the time, so the read comes back within milliseconds.
                if unsafe { ReadFile(handle, Some(&mut buffer), Some(&mut got), None) }.is_err() {
                    break;
                }
                let Some(state) = parse(kind, &buffer[..got as usize], bluetooth) else { continue };
                let changed = {
                    let mut all = pads();
                    match all.iter_mut().find(|p| p.id == id) {
                        Some(p) if p.state != state => {
                            p.state = state;
                            Some(snapshot(&all))
                        }
                        _ => None,
                    }
                };
                if let Some(m) = changed {
                    send(m);
                }
            }
            // SAFETY: this thread's handle, not used again.
            let _ = unsafe { CloseHandle(handle) };
            let m = {
                let mut all = pads();
                all.retain(|p| p.id != id);
                snapshot(&all)
            };
            send(m);
        });
    }

    fn snapshot(all: &[Pad]) -> String {
        message(&all.iter().map(|p| (p.id, p.kind, p.state)).collect::<Vec<_>>())
    }

    /// The device paths of the HID devices present whose path names Sony's vendor id
    /// (`vid_054c` on USB, `vid&0002054c` on Bluetooth), without terminators.
    fn sony_paths() -> Vec<Vec<u16>> {
        let mut paths = Vec::new();
        // SAFETY: plain queries into buffers we own; the list is destroyed before returning.
        unsafe {
            let guid = HidD_GetHidGuid();
            let Ok(set) = SetupDiGetClassDevsW(Some(&guid), PCWSTR::null(), None, DIGCF_PRESENT | DIGCF_DEVICEINTERFACE)
            else {
                return paths;
            };
            for index in 0.. {
                let mut interface =
                    SP_DEVICE_INTERFACE_DATA { cbSize: size_of::<SP_DEVICE_INTERFACE_DATA>() as u32, ..Default::default() };
                if SetupDiEnumDeviceInterfaces(set, None, &guid, index, &mut interface).is_err() {
                    break;
                }
                let mut size = 0u32;
                let _ = SetupDiGetDeviceInterfaceDetailW(set, &interface, None, 0, Some(&mut size), None);
                if size == 0 {
                    continue;
                }
                // u64s keep the detail's alignment.
                let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
                let detail = buffer.as_mut_ptr().cast::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>();
                (*detail).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
                if SetupDiGetDeviceInterfaceDetailW(set, &interface, Some(detail), size, None, None).is_err() {
                    continue;
                }
                let start = std::ptr::addr_of!((*detail).DevicePath).cast::<u16>();
                let count = (size as usize - std::mem::offset_of!(SP_DEVICE_INTERFACE_DETAIL_DATA_W, DevicePath)) / 2;
                let path: Vec<u16> =
                    std::slice::from_raw_parts(start, count).iter().copied().take_while(|&c| c != 0).collect();
                if String::from_utf16_lossy(&path).to_ascii_lowercase().contains("054c") {
                    paths.push(path);
                }
            }
            let _ = SetupDiDestroyDeviceInfoList(set);
        }
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A DualSense on USB (report 0x01): sticks at 1, triggers at 5, buttons at 8.
    fn dualsense_usb(buttons: [u8; 3], sticks: [u8; 4]) -> Vec<u8> {
        let mut r = vec![0u8; 64];
        r[0] = 0x01;
        r[1..5].copy_from_slice(&sticks);
        r[8..11].copy_from_slice(&buttons);
        r
    }

    #[test]
    fn dualsense_usb_cross_and_dpad_up() {
        let s = parse(Sony::DualSense, &dualsense_usb([0x20, 0, 0], [128, 128, 128, 128]), false).unwrap();
        assert_eq!(s.buttons, 1 << 0 | 1 << 12);
        assert_eq!(s.axes, [0, 0, 0, 0]);
    }

    #[test]
    fn dpad_let_go_and_shoulders_options() {
        let s = parse(Sony::DualSense, &dualsense_usb([0x08, 0x23, 0], [0, 255, 128, 128]), false).unwrap();
        assert_eq!(s.buttons, 1 << 4 | 1 << 5 | 1 << 9);
        assert_eq!(s.axes, [-100, 100, 0, 0]);
    }

    #[test]
    fn dualsense_bluetooth_full_report() {
        let mut r = vec![0u8; 78];
        r[0] = 0x31;
        r[2..6].copy_from_slice(&[128, 128, 128, 255]);
        r[9..12].copy_from_slice(&[0x44, 0, 0]); // circle, d-pad down
        let s = parse(Sony::DualSense, &r, true).unwrap();
        assert_eq!(s.buttons, 1 << 1 | 1 << 13);
        assert_eq!(s.axes[3], 100);
    }

    #[test]
    fn dualshock4_both_reports() {
        let mut usb = vec![0u8; 64];
        usb[0] = 0x01;
        usb[1..5].copy_from_slice(&[128; 4]);
        usb[5..8].copy_from_slice(&[0x26, 0, 0]); // cross, d-pad left
        let s = parse(Sony::DualShock4, &usb, false).unwrap();
        assert_eq!(s.buttons, 1 << 0 | 1 << 14);
        let mut bt = vec![0u8; 78];
        bt[0] = 0x11;
        bt[3..7].copy_from_slice(&[128; 4]);
        bt[7..10].copy_from_slice(&[0x02, 0x20, 0]); // d-pad right, options
        let s = parse(Sony::DualShock4, &bt, true).unwrap();
        assert_eq!(s.buttons, 1 << 15 | 1 << 9);
    }

    #[test]
    fn other_reports_and_products() {
        assert_eq!(parse(Sony::DualSense, &[0x02, 0, 0], false), None);
        assert_eq!(Sony::of(0x054C, 0x0CE6), Some(Sony::DualSense));
        assert_eq!(Sony::of(0x054C, 0x09CC), Some(Sony::DualShock4));
        assert_eq!(Sony::of(0x045E, 0x0B13), None);
    }

    #[test]
    fn message_shape() {
        let m = message(&[(3, Sony::DualSense, State { buttons: 1, axes: [0, -5, 0, 0] })]);
        assert_eq!(m, r#"{"kind":"pads","pads":[{"id":3,"name":"DualSense","buttons":1,"axes":[0,-5,0,0]}]}"#);
        assert_eq!(message(&[]), r#"{"kind":"pads","pads":[]}"#);
    }
}
