//! Reads PlayStation controllers, which XInput leaves out. Only listens; sends them nothing.
use std::{
    fs::File,
    io::Read,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    ptr::null_mut,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    thread::{self, Thread},
    time::Duration,
};
use windows_sys::Win32::{
    Devices::HumanInterfaceDevice::HidD_FlushQueue,
    Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE},
    UI::Input::{
        GetRawInputDeviceInfoW, GetRawInputDeviceList, RAWINPUTDEVICELIST, RID_DEVICE_INFO,
        RIDI_DEVICEINFO, RIDI_DEVICENAME, RIM_TYPEHID,
    },
};

const SONY: u32 = 0x054c;
const DUALSHOCK_4: [u32; 3] = [0x05c4, 0x09cc, 0x0ba0];
const DUALSENSE: [u32; 2] = [0x0ce6, 0x0df2];

static WANTED: AtomicBool = AtomicBool::new(false);
static CONNECTED: AtomicBool = AtomicBool::new(false);
/// The held buttons in the lower half, how far the right stick is pushed up in the upper one.
static STATE: AtomicU32 = AtomicU32::new(0);
/// When any button or stick was last in use, in `overlay::ticks`.
static USED_AT: AtomicU32 = AtomicU32::new(0);
static READER: OnceLock<Thread> = OnceLock::new();

/// Starts or stops listening.
pub fn listen(on: bool) {
    if WANTED.swap(on, Relaxed) != on && on {
        READER.get_or_init(|| thread::spawn(run).thread().clone()).unpark();
    }
}

pub fn connected() -> bool {
    CONNECTED.load(Relaxed)
}

/// The held buttons and the right stick, both as XInput gives them.
pub fn buttons() -> (u16, i16) {
    let state = STATE.load(Relaxed);
    (state as u16, (state >> 16) as u16 as i16)
}

pub fn used_at() -> u32 {
    USED_AT.load(Relaxed)
}

/// Its own thread, as reading waits for the controller.
/// shortcut: reads the first controller found, until someone plays with two.
fn run() {
    loop {
        if !WANTED.load(Relaxed) {
            thread::park();
            continue;
        }
        if let Some((path, dualsense)) = find()
            && let Ok(mut device) = open(&path)
        {
            // Windows asks for room for the longest report: 547 bytes, from a DualShock 4.
            let mut report = [0; 1024];
            while WANTED.load(Relaxed) {
                let Ok(length @ 1..) = read(&mut device, &mut report) else { break };
                if let Some(pad) = parse(dualsense, &report[..length]) {
                    STATE.store(u32::from(pad.up as u16) << 16 | u32::from(pad.buttons), Relaxed);
                    if pad.used {
                        USED_AT.store(crate::overlay::ticks(), Relaxed);
                    }
                    CONNECTED.store(true, Relaxed);
                }
                thread::sleep(Duration::from_millis(30));
            }
            STATE.store(0, Relaxed);
        }
        // After a pause the same controller is most likely still there.
        if WANTED.load(Relaxed) {
            CONNECTED.store(false, Relaxed);
            thread::sleep(Duration::from_secs(2));
        }
    }
}

/// Leaves the controller to the game as well.
fn open(path: &str) -> std::io::Result<File> {
    File::options().read(true).share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE).open(path)
}

fn read(device: &mut File, report: &mut [u8]) -> std::io::Result<usize> {
    // The controller reports hundreds of times per second. Only what comes next is of interest.
    // SAFETY: the handle is open.
    unsafe { HidD_FlushQueue(device.as_raw_handle()) };
    device.read(report)
}

/// The path of a connected controller, and whether it is a DualSense.
fn find() -> Option<(String, bool)> {
    let size = size_of::<RAWINPUTDEVICELIST>() as u32;
    let mut count = 0;
    // SAFETY: without a list this only counts. Then the list has room for `count` devices.
    let devices = unsafe {
        GetRawInputDeviceList(null_mut(), &mut count, size);
        let mut devices = vec![RAWINPUTDEVICELIST::default(); count as usize];
        let found = GetRawInputDeviceList(devices.as_mut_ptr(), &mut count, size);
        // On failure, such as a device that was just added, this is the largest number.
        devices.truncate(if found == u32::MAX { 0 } else { found as usize });
        devices
    };
    devices.iter().filter(|device| device.dwType == RIM_TYPEHID).find_map(|device| {
        let mut info = RID_DEVICE_INFO::default();
        let mut size = size_of::<RID_DEVICE_INFO>() as u32;
        info.cbSize = size;
        let mut path = [0u16; 512];
        let mut length = path.len() as u32;
        // SAFETY: both buffers' sizes are passed along; the type says that `hid` is what is set.
        let (hid, written) = unsafe {
            let data = (&raw mut info).cast();
            if GetRawInputDeviceInfoW(device.hDevice, RIDI_DEVICEINFO, data, &mut size) == u32::MAX
            {
                return None;
            }
            let name = path.as_mut_ptr().cast();
            let written =
                GetRawInputDeviceInfoW(device.hDevice, RIDI_DEVICENAME, name, &mut length);
            (info.Anonymous.hid, written)
        };
        let dualsense = DUALSENSE.contains(&hid.dwProductId);
        // One controller is several devices. Page 1, usage 5 is the one with the buttons.
        let fits = hid.dwVendorId == SONY
            && (dualsense || DUALSHOCK_4.contains(&hid.dwProductId))
            && (hid.usUsagePage, hid.usUsage) == (1, 5);
        let path = path.get(..written as usize)?;
        fits.then(|| (String::from_utf16_lossy(path).trim_end_matches('\0').to_owned(), dualsense))
    })
}

#[derive(Debug, PartialEq)]
struct Pad {
    /// As XInput numbers them.
    buttons: u16,
    up: i16,
    used: bool,
}

/// `None` for reports about something else.
fn parse(dualsense: bool, report: &[u8]) -> Option<Pad> {
    // Where the four stick bytes and the three button bytes start.
    let (sticks, keys) = match (dualsense, report.first()?) {
        // By cable. Over Bluetooth it uses the short form until a game asks for more.
        (true, 0x01) if report.len() == 64 => (1, 8),
        (true, 0x01) => (1, 5),
        (true, 0x31) => (2, 9),
        (false, 0x01) => (1, 5),
        (false, 0x11) => (3, 7),
        _ => return None,
    };
    let sticks = report.get(sticks..sticks + 4)?;
    let &[face, rest] = report.get(keys..keys + 2)? else { return None };
    // The D-pad counts clockwise from up, and 8 is none.
    let mut buttons = match face & 0x0f {
        0 => 0x1,
        1 => 0x1 | 0x8,
        2 => 0x8,
        3 => 0x8 | 0x2,
        4 => 0x2,
        5 => 0x2 | 0x4,
        6 => 0x4,
        7 => 0x4 | 0x1,
        _ => 0,
    };
    for (byte, bit, button) in [
        (face, 0x10, 0x4000), // Square, X
        (face, 0x20, 0x1000), // Cross, A
        (face, 0x40, 0x2000), // Circle, B
        (face, 0x80, 0x8000), // Triangle, Y
        (rest, 0x01, 0x0100), // L1, LB
        (rest, 0x02, 0x0200), // R1, RB
        (rest, 0x10, 0x0020), // Create or Share, View
        (rest, 0x20, 0x0010), // Options, Menu
        (rest, 0x40, 0x0040), // Left stick
        (rest, 0x80, 0x0080), // Right stick
    ] {
        if byte & bit != 0 {
            buttons |= button;
        }
    }
    const TRIGGERS: u8 = 0x04 | 0x08;
    let moved = sticks.iter().any(|at| at.abs_diff(128) > 32);
    let up = ((128 - i32::from(sticks[3])) * 256).min(32767) as i16;
    Some(Pad { buttons, up, used: moved || buttons != 0 || rest & TRIGGERS != 0 })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A report with the sticks at rest but for the right one, and these button bytes.
    fn report(id: u8, length: usize, sticks: usize, keys: usize, held: [u8; 2]) -> Vec<u8> {
        let mut report = vec![0; length];
        report[0] = id;
        report[sticks..sticks + 4].copy_from_slice(&[128, 128, 128, 0]);
        report[keys..keys + 2].copy_from_slice(&held);
        report
    }

    #[test]
    fn reads_every_form_of_report() {
        let held = [0x08 | 0x20, 0x10 | 0x40];
        let expected = Some(Pad { buttons: 0x1000 | 0x0020 | 0x0040, up: 32767, used: true });
        for (dualsense, id, length, sticks, keys) in [
            (true, 0x01, 64, 1, 8),
            (true, 0x01, 78, 1, 5),
            (true, 0x31, 78, 2, 9),
            (false, 0x01, 64, 1, 5),
            (false, 0x11, 547, 3, 7),
        ] {
            assert_eq!(parse(dualsense, &report(id, length, sticks, keys, held)), expected);
        }
        assert_eq!(parse(true, &[0x02; 64]), None);
        assert_eq!((parse(true, &[]), parse(true, &[0x31, 0, 0])), (None, None));
    }

    #[test]
    fn a_controller_at_rest_is_not_in_use() {
        let mut rest = report(0x01, 64, 1, 5, [0x08, 0]);
        rest[1..5].copy_from_slice(&[127, 130, 128, 128]);
        assert_eq!(parse(false, &rest), Some(Pad { buttons: 0, up: 0, used: false }));
        // Pushed all the way down, and the D-pad to the lower left.
        rest[4] = 255;
        rest[5] = 5;
        let down = parse(false, &rest).unwrap();
        assert_eq!((down.buttons, down.up), (0x2 | 0x4, -32512));
    }

    #[test]
    fn looks_for_controllers() {
        // Whatever is connected, this must not fail.
        if let Some((path, _)) = find() {
            assert!(path.starts_with(r"\\?\"), "{path}");
        }
    }
}
