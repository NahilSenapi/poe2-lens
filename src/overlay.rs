//! Win32 side: the global hotkeys, copying the hovered item, taking the picture to read, and placing the windows over the game.
use crate::{
    playstation,
    screen::Picture,
    settings::{Controller, Hotkey, Pad, Side},
    stash,
};
use std::{
    path::{Path, PathBuf},
    ptr::{null, null_mut},
    sync::{Arc, Mutex, MutexGuard, PoisonError, mpsc},
    thread,
    time::Duration,
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, FILETIME, GetLastError, HWND, LPARAM,
        POINT, RECT, SYSTEMTIME, WPARAM,
    },
    Graphics::{
        Dwm::{DWMWA_CLOAK, DWMWA_TRANSITIONS_FORCEDISABLED, DwmFlush, DwmSetWindowAttribute},
        Gdi::{
            ClientToScreen, CombineRgn, CreateRectRgn, DeleteObject, EnumDisplayMonitors,
            GetMonitorInfoW, HDC, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL,
            MONITORINFO, MonitorFromPoint, MonitorFromWindow, RGN_OR, ScreenToClient, SetWindowRgn,
        },
    },
    Storage::FileSystem::FileTimeToLocalFileTime,
    System::{
        DataExchange::GetClipboardSequenceNumber,
        LibraryLoader::{
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            GetModuleFileNameW, GetModuleHandleExW,
        },
        Registry::*,
        SystemInformation::{GetLocalTime, GetTickCount},
        Threading::{
            CreateMutexW, GetCurrentProcessId, GetCurrentThreadId, OpenProcess,
            PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
        },
    },
    UI::{
        Accessibility::{HWINEVENTHOOK, SetWinEventHook},
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        Input::{
            KeyboardAndMouse::*,
            XboxController::{
                XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_UP, XINPUT_STATE,
                XInputGetState,
            },
        },
        Shell::ShellExecuteW,
        WindowsAndMessaging::*,
    },
};
use windows_sys::w;

pub const TITLE: &str = "PoE2 Lens";
const GAME_TITLE: &str = "Path of Exile 2";

const HOTKEY_CHECK: i32 = 1;
const HOTKEY_CLOSE: i32 = 2;
const HOTKEY_READ: i32 = 3;
const WM_FOREGROUND: u32 = WM_APP;
const WM_HIDE: u32 = WM_APP + 1;
const WM_CONFIG: u32 = WM_APP + 2;
const WM_SHOW: u32 = WM_APP + 3;
const WM_DASHBOARD: u32 = WM_APP + 4;
const WM_FIT: u32 = WM_APP + 5;
const WM_REVEAL: u32 = WM_APP + 6;
/// The price window appears by then even if it is not ready.
const REVEAL_LATEST: u32 = 600;

/// How often to look whether the game is still there and the player is busy.
const TICK: u32 = 2000;
/// How often to look at the controller, which does not report by itself.
const PAD_TICK: u32 = 33;
/// The inventory slides in after its key was pressed.
const INVENTORY_DELAY: u32 = 500;
/// Without input for this long, the player is idle.
const IDLE: u32 = 5 * 60 * 1000;

/// Walking or rolling closes the game's own windows.
/// shortcut: the default keys only, read the game's settings once someone plays with others.
const MOVES: [u16; 5] = [b'W' as u16, b'A' as u16, b'S' as u16, b'D' as u16, VK_SPACE];

const AUTOSTART_KEY: *const u16 = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const AUTOSTART_NAME: *const u16 = w!("PoE2 Lens");
/// Tells the app to start without showing the dashboard.
pub const HIDDEN: &str = "--hidden";

pub enum Event {
    /// The game came to the front; this is where it keeps its log.
    Game(PathBuf),
    Closed,
    /// The player stopped playing for a while, so the dashboard opens.
    Idle,
    /// The hotkey was pressed with the mouse on an item; empty if its text cannot be read.
    Copied(String),
    /// The hotkey was pressed and the game copied nothing; this is what it showed instead, and where
    /// the mouse was in it.
    Nothing(anyhow::Result<Picture>, (f32, f32)),
    /// The other hotkey was pressed; this is what the game showed.
    Pictured(anyhow::Result<Picture>),
    /// The player pressed the inventory key; the same, for gold and XP only.
    Inventory(anyhow::Result<Picture>),
    /// A controller was connected or removed.
    Controller(Option<Controller>),
    /// The controller scrolls the dashboard or the windows over the game, this many points down.
    Scroll {
        dashboard: bool,
        by: f32,
    },
    /// The controller goes to the dashboard's next page, or the previous one.
    Page {
        next: bool,
    },
    /// The game is in front, so this is the time to see whether the player went to another zone.
    Zone {
        /// The dashboard is on a second screen, and nothing opens over the game.
        dashboard: bool,
    },
    /// Another app has this hotkey.
    Taken(Hotkey),
}

/// The windows that open over the game. The dashboard is not one of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Window {
    Price,
    Stash,
    Session,
    League,
    Tracker,
    Guide,
    /// The prices on the items in the ritual window. Clicks go through it.
    Labels,
}

impl Window {
    /// New ones go last, or saved places end up at the wrong window.
    pub const ALL: [Self; 7] = [
        Self::Price,
        Self::Stash,
        Self::Session,
        Self::League,
        Self::Tracker,
        Self::Guide,
        Self::Labels,
    ];

    /// These are small and stay while the player plays; Esc does not close them.
    pub fn stays(self) -> bool {
        matches!(self, Self::Tracker | Self::Guide)
    }

    /// The windows that are there at all.
    pub fn used() -> impl Iterator<Item = Self> {
        Self::ALL.into_iter().filter(|window| stash::ON || *window != Self::Stash)
    }

    /// Also how the window is found, so each differs.
    pub fn title(self) -> String {
        format!("{TITLE}: {self:?}")
    }

    /// Width and height at normal size.
    pub fn size(self) -> (f32, f32) {
        match self {
            Self::Tracker => (244.0, 124.0),
            Self::Guide => (340.0, 340.0),
            // Kept small: it opens during play.
            Self::Price => (380.0, 680.0),
            _ => (420.0, 680.0),
        }
    }
}

/// Where the user moved each window to, in screen pixels.
pub type Places = [Option<(i32, i32)>; Window::ALL.len()];

#[derive(Clone, Copy)]
pub struct Config {
    pub check: Hotkey,
    pub read: Hotkey,
    pub pad: Pad,
    /// The key that opens the inventory, if gold and XP are read when it is pressed.
    pub inventory: Option<u16>,
    pub side: Side,
    pub size: f32,
    /// In percent.
    pub opacity: u8,
    pub tracker: bool,
    pub guide: bool,
    pub dashboard: bool,
    pub second_screen: bool,
    pub places: Places,
}

struct Shared {
    config: Config,
    /// Null until `attach` found them.
    handles: [isize; Window::ALL.len()],
    open: [bool; Window::ALL.len()],
    /// Of the price window, which is only as large as what it shows.
    price_size: (f32, f32),
    labels: Labels,
    /// The ritual window may have closed since its picture was taken.
    labels_stale: bool,
    /// The height of the game, for windows at normal size.
    room: f32,
}

/// Where prices go, in pixels.
#[derive(Clone, Default)]
pub struct Labels {
    /// The squares of the ritual window, from the corner of the game.
    pub area: RECT,
    /// The only parts of it that are drawn, from its corner.
    pub marks: Vec<RECT>,
}

/// Lets the UI talk to the hotkey thread, which is the only one that shows and hides windows.
pub struct Hotkeys {
    thread: u32,
    dashboard: isize,
    shared: Arc<Mutex<Shared>>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Hotkeys {
    fn post(&self, message: u32, value: usize, extra: isize) {
        // SAFETY: posting to a thread id has no memory requirements.
        unsafe { PostThreadMessageW(self.thread, message, value, extra) };
    }

    /// Looks up the windows once they exist. False if some do not yet.
    pub fn attach(&self) -> bool {
        let handles = Window::ALL.map(|window| {
            let title: Vec<u16> = window.title().encode_utf16().chain([0]).collect();
            // SAFETY: the title is null-terminated and outlives the call.
            unsafe { FindWindowW(null(), title.as_ptr()) }
        });
        if Window::used().any(|window| handles[window as usize].is_null()) {
            return false;
        }
        for handle in handles {
            // SAFETY: the windows live as long as the process; a null one is refused.
            unsafe { disable_fading(handle) };
        }
        lock(&self.shared).handles = handles.map(|handle| handle as isize);
        self.post(WM_FOREGROUND, 0, 0);
        true
    }

    pub fn is_open(&self, window: Window) -> bool {
        lock(&self.shared).open[window as usize]
    }

    /// Opens a window over the game, next to `beside` unless the user gave it a place.
    pub fn show(&self, window: Window, beside: Option<Window>) {
        self.post(WM_SHOW, window as usize, beside.map_or(-1, |b| b as isize));
    }

    /// Shows prices on the items in the ritual window, unless that may have closed.
    pub fn label(&self, labels: Labels) {
        lock(&self.shared).labels = labels;
        self.show(Window::Labels, None);
    }

    /// How far across and down the ritual window's squares the mouse is, 0 to 1, while they have
    /// prices on them.
    pub fn on_labels(&self) -> Option<(f32, f32)> {
        let handle = lock(&self.shared).handles[Window::Labels as usize];
        let mut area = RECT::default();
        // SAFETY: the out-pointer is to a live local; a null window leaves it empty.
        unsafe { GetWindowRect(handle as HWND, &mut area) };
        let part = |at: i32, from: i32, to: i32| {
            (from..to).contains(&at).then(|| (at - from) as f32 / (to - from) as f32)
        };
        let (x, y) = cursor();
        let place = (part(x, area.left, area.right)?, part(y, area.top, area.bottom)?);
        self.is_open(Window::Labels).then_some(place)
    }

    /// Makes the price window this large if the game is. Tells how much too high it would be.
    pub fn fit_price(&self, width: f32, height: f32) -> f32 {
        let mut shared = lock(&self.shared);
        let room = shared.room;
        let height = height.ceil();
        if shared.price_size.0 != width || (shared.price_size.1 - height).abs() > 1.0 {
            shared.price_size = (width, height);
            drop(shared);
            self.post(WM_FIT, 0, 0);
        }
        height - room
    }

    /// The price window shows the new item at its final size, so the player may see it.
    pub fn reveal_price(&self) {
        self.post(WM_REVEAL, 0, 0);
    }

    pub fn hide(&self, window: Window) {
        self.post(WM_HIDE, window as usize, 0);
    }

    /// Whether a window, or the dashboard for `None`, is neither hidden nor minimised. Hidden ones
    /// are drawn now and then too.
    pub fn is_shown(&self, window: Option<Window>) -> bool {
        let window =
            window.map_or(self.dashboard, |w| lock(&self.shared).handles[w as usize]) as HWND;
        // SAFETY: no pointers; the window lives as long as the process.
        unsafe { IsWindowVisible(window) != 0 && IsIconic(window) == 0 }
    }

    pub fn show_dashboard(&self, show: bool) {
        self.post(WM_DASHBOARD, usize::from(show), 0);
    }

    pub fn configure(&self, config: Config) {
        lock(&self.shared).config = config;
        self.post(WM_CONFIG, 0, 0);
    }

    /// The window's top left corner, in screen pixels.
    pub fn position(&self, window: Window) -> (i32, i32) {
        let handle = lock(&self.shared).handles[window as usize];
        let mut area = RECT::default();
        // SAFETY: the out-pointer is to a live local; a null window leaves it empty.
        unsafe { GetWindowRect(handle as HWND, &mut area) };
        (area.left, area.top)
    }

    pub fn move_to(&self, window: Window, (x, y): (i32, i32)) {
        let handle = lock(&self.shared).handles[window as usize];
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
        // SAFETY: no pointers; a null window is refused.
        unsafe { SetWindowPos(handle as HWND, null_mut(), x, y, 0, 0, flags) };
    }
}

/// Where the mouse is, in screen pixels.
pub fn cursor() -> (i32, i32) {
    let mut at = POINT::default();
    // SAFETY: the out-pointer is to a live local.
    unsafe { GetCursorPos(&mut at) };
    (at.x, at.y)
}

/// True if another copy is running; that copy's dashboard is brought up instead.
pub fn already_running() -> bool {
    // SAFETY: all strings are static and null-terminated. The mutex is held until the process ends.
    unsafe {
        CreateMutexW(null(), 0, w!("poe2-lens-single-instance"));
        if GetLastError() != ERROR_ALREADY_EXISTS {
            return false;
        }
        let window = FindWindowW(null(), w!("PoE2 Lens"));
        if !window.is_null() {
            ShowWindowAsync(window, SW_SHOWNORMAL);
            SetForegroundWindow(window);
        }
        true
    }
}

/// Opens a web address in the default browser.
pub fn open_url(url: &str) {
    let url: Vec<u16> = url.encode_utf16().chain([0]).collect();
    // SAFETY: both strings are null-terminated and outlive the call.
    let result = unsafe {
        ShellExecuteW(null_mut(), w!("open"), url.as_ptr(), null(), null(), SW_SHOWNORMAL)
    };
    if result as usize <= 32 {
        log!("could not open the browser: error {}", result as usize);
    }
}

/// Opens a folder in File Explorer. Named outright, because `ShellExecuteW` finds no program for folders on some PCs.
pub fn open_folder(dir: &Path) {
    let windows = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    if let Err(error) =
        std::process::Command::new(Path::new(&windows).join("explorer.exe")).arg(dir).spawn()
    {
        log!("could not open the log folder: {error}");
    }
}

/// Milliseconds since Windows started, the clock the game's log uses.
pub fn ticks() -> u32 {
    // SAFETY: no arguments.
    unsafe { GetTickCount() }
}

/// How many seconds local time is ahead of `time`, a Unix time, by today's rules.
pub fn local_offset(time: u64) -> i64 {
    // Windows counts tenths of microseconds.
    let units = time * 10_000_000;
    let utc = FILETIME { dwLowDateTime: units as u32, dwHighDateTime: (units >> 32) as u32 };
    let mut local = utc;
    // SAFETY: both pointers are to live locals.
    unsafe { FileTimeToLocalFileTime(&utc, &mut local) };
    let local = u64::from(local.dwHighDateTime) << 32 | u64::from(local.dwLowDateTime);
    (local.cast_signed() - units.cast_signed()) / 10_000_000
}

/// Local date and time for the log.
pub fn clock() -> String {
    let mut t = SYSTEMTIME::default();
    // SAFETY: the out-pointer is to a live local.
    unsafe { GetLocalTime(&mut t) };
    format!(
        "{}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

/// The file of the program or library that this address is in, and how far into it.
pub fn module(address: *const core::ffi::c_void) -> String {
    let mut module = null_mut();
    let mut path = [0u16; 512];
    let flags =
        GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT;
    // SAFETY: with this flag the name is only an address; the buffer's size is passed along.
    let length = unsafe {
        GetModuleHandleExW(flags, address.cast(), &mut module);
        GetModuleFileNameW(module, path.as_mut_ptr(), path.len() as u32)
    };
    let offset = (address as usize).wrapping_sub(module as usize);
    format!("{}+{offset:#x}", String::from_utf16_lossy(&path[..length as usize]))
}

/// What the log says about the computer.
pub fn computer() -> String {
    let text = |key: *const u16, name: *const u16| {
        let mut value = [0u16; 128];
        let mut size = size_of_val(&value) as u32;
        let buffer = value.as_mut_ptr().cast();
        // SAFETY: the names are static; the buffer's size in bytes is passed along.
        unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                key,
                name,
                RRF_RT_REG_SZ,
                null_mut(),
                buffer,
                &mut size,
            )
        };
        String::from_utf16_lossy(&value).trim_end_matches('\0').trim().to_owned()
    };
    let windows = w!(r"SOFTWARE\Microsoft\Windows NT\CurrentVersion");
    let processor = w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
    let mut screens = String::new();
    for monitor in monitors() {
        let mut info =
            MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let (mut dpi, mut same) = (0, 0);
        // SAFETY: the out-pointers are to live locals; the size is set.
        unsafe {
            GetMonitorInfoW(monitor, &mut info);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut same);
        }
        screens += &format!("; screen {} at {}%", area_text(info.rcMonitor), dpi * 100 / 96);
    }
    format!(
        "Windows build {} ({}), {}{screens}",
        text(windows, w!("CurrentBuildNumber")),
        text(windows, w!("DisplayVersion")),
        text(processor, w!("ProcessorNameString")),
    )
}

fn area_text(area: RECT) -> String {
    let (width, height) = (area.right - area.left, area.bottom - area.top);
    format!("{width}x{height} at {}, {}", area.left, area.top)
}

/// Starts the hotkey thread.
pub fn start(
    dashboard: isize,
    config: Config,
    on_event: impl Fn(Event) + Send + 'static,
) -> Hotkeys {
    let shared = Shared {
        config,
        handles: Default::default(),
        open: Default::default(),
        price_size: Window::Price.size(),
        labels: Labels::default(),
        labels_stale: false,
        room: f32::INFINITY,
    };
    let shared = Arc::new(Mutex::new(shared));
    let ours = Arc::clone(&shared);
    let (tx, rx) = mpsc::channel();
    thread::spawn(move || {
        // SAFETY: plain Win32 calls; `msg` outlives every use and the hook callback is a static fn.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            // Creates the message queue, so posts from the UI cannot be lost.
            PeekMessageW(&mut msg, null_mut(), 0, 0, PM_NOREMOVE);
            let _ = tx.send(GetCurrentThreadId());
            SetWinEventHook(
                EVENT_SYSTEM_FOREGROUND,
                EVENT_SYSTEM_FOREGROUND,
                null_mut(),
                Some(foreground_changed),
                0,
                0,
                WINEVENT_OUTOFCONTEXT,
            );
            PostThreadMessageW(GetCurrentThreadId(), WM_FOREGROUND, 0, 0);
            run(dashboard as HWND, &mut msg, &ours, on_event);
        }
    });
    Hotkeys { thread: rx.recv().expect("hotkey thread sends its id first"), dashboard, shared }
}

unsafe extern "system" fn foreground_changed(
    _: HWINEVENTHOOK,
    _: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // SAFETY: out-of-context hooks are called on the thread that installed them.
    unsafe { PostThreadMessageW(GetCurrentThreadId(), WM_FOREGROUND, 0, 0) };
}

/// Notices input. Windows' own idle time leaves out controllers.
#[derive(Default)]
struct Input {
    /// Changes with every input of that controller.
    packets: [u32; 4],
    controller_at: u32,
    /// Asking for a missing controller is slow, so `buttons` asks only for these.
    connected: [bool; 4],
    /// The buttons held at the last look.
    held: u16,
}

/// Which hotkey a change of the held controller buttons stands for.
fn pad_hotkey(pad: Pad, before: u16, now: u16) -> Option<i32> {
    let pressed = now & !before;
    let shortcuts = [(pad.check, HOTKEY_CHECK), (pad.read, HOTKEY_READ), (pad.close, HOTKEY_CLOSE)];
    let found = shortcuts.into_iter().find(|(button, _)| pressed & button != 0);
    found.filter(|_| now & pad.hold != 0).map(|(_, hotkey)| hotkey)
}

/// How far a stick is pushed up, -1 to 1. A stick at rest is not exactly at 0.
fn stick(value: i16) -> f32 {
    const REST: f32 = 8000.0;
    let value = f32::from(value);
    value.signum() * ((value.abs() - REST) / (32767.0 - REST)).clamp(0.0, 1.0)
}

impl Input {
    /// Milliseconds since the last input.
    fn idle(&mut self) -> u32 {
        let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        // SAFETY: the out-pointers are to live locals; the size is set.
        let packets = unsafe {
            GetLastInputInfo(&mut last);
            [0, 1, 2, 3].map(|i| {
                let mut state = XINPUT_STATE::default();
                self.connected[i as usize] = XInputGetState(i, &mut state) == ERROR_SUCCESS;
                state.dwPacketNumber
            })
        };
        let now = ticks();
        if packets != self.packets {
            (self.packets, self.controller_at) = (packets, now);
        }
        let since = |at: u32| now.wrapping_sub(at);
        since(last.dwTime).min(since(self.controller_at)).min(since(playstation::used_at()))
    }

    /// The buttons held on any controller, and how far its right stick is pushed up.
    fn buttons(&self) -> (u16, f32) {
        let connected = (0..4).filter(|i| self.connected[*i as usize]);
        let (buttons, up) = playstation::buttons();
        connected.fold((buttons, stick(up)), |(buttons, up), i| {
            let mut state = XINPUT_STATE::default();
            // SAFETY: the out-pointer is to a live local.
            unsafe { XInputGetState(i, &mut state) };
            (buttons | state.Gamepad.wButtons, up + stick(state.Gamepad.sThumbRY))
        })
    }
}

/// The dashboard was opened over the game because the player was idle.
struct Away {
    /// It was on screen already, so it goes behind the game again rather than away.
    was_open: bool,
    cursor: (i32, i32),
    /// Ticks since the player came back.
    back: u32,
}

/// Puts the dashboard in front without taking focus.
unsafe fn raise(dashboard: HWND, over_game: bool) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    // SAFETY: no pointers; the window lives as long as the process.
    unsafe {
        ShowWindowAsync(dashboard, SW_SHOWNOACTIVATE);
        SetWindowPos(dashboard, HWND_TOPMOST, 0, 0, 0, 0, flags);
        if !over_game {
            SetWindowPos(dashboard, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
        }
    }
}

pub fn has_second_screen() -> bool {
    // SAFETY: no arguments but a constant.
    unsafe { GetSystemMetrics(SM_CMONITORS) > 1 }
}

fn monitors() -> Vec<HMONITOR> {
    unsafe extern "system" fn collect(
        monitor: HMONITOR,
        _: HDC,
        _: *mut RECT,
        list: LPARAM,
    ) -> windows_sys::core::BOOL {
        // SAFETY: `list` is the vector below, which outlives the enumeration.
        unsafe { (*(list as *mut Vec<HMONITOR>)).push(monitor) };
        1
    }
    let mut monitors: Vec<HMONITOR> = Vec::new();
    // SAFETY: `collect` gets the vector it expects.
    unsafe { EnumDisplayMonitors(null_mut(), null(), Some(collect), &raw mut monitors as LPARAM) };
    monitors
}

/// The usable area of a monitor that the game is not on, if the user wants the dashboard there.
fn second_screen(config: Config, game: HWND) -> Option<RECT> {
    // SAFETY: only `IsWindow` sees a window that may be gone; the pointers are to live locals.
    unsafe {
        if !config.second_screen || IsWindow(game) == 0 {
            return None;
        }
        let taken = MonitorFromWindow(game, MONITOR_DEFAULTTONEAREST);
        let other = monitors().into_iter().find(|monitor| *monitor != taken)?;
        let mut info =
            MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        (GetMonitorInfoW(other, &mut info) != 0).then_some(info.rcWork)
    }
}

/// Moves the dashboard to `screen` if it is on the game's monitor.
unsafe fn move_away(dashboard: HWND, game: HWND, screen: RECT) {
    let mut area = RECT::default();
    // SAFETY: the out-pointer is to a live local.
    unsafe {
        let monitor = |window| MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if monitor(dashboard) != monitor(game) {
            return;
        }
        GetWindowRect(dashboard, &mut area);
        let (most_wide, most_high) = (screen.right - screen.left, screen.bottom - screen.top);
        let (width, height) = if IsZoomed(dashboard) != 0 {
            (most_wide, most_high)
        } else {
            ((area.right - area.left).min(most_wide), (area.bottom - area.top).min(most_high))
        };
        SetWindowPos(
            dashboard,
            null_mut(),
            screen.left + (most_wide - width) / 2,
            screen.top + (most_high - height) / 2,
            width,
            height,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS,
        );
    }
}

/// Undoes `raise` over the game.
unsafe fn lower(dashboard: HWND, game: HWND, away: &Away) {
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
    // SAFETY: no pointers; the window lives as long as the process.
    unsafe {
        if !away.was_open {
            ShowWindowAsync(dashboard, SW_HIDE);
        }
        SetWindowPos(dashboard, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
        if away.was_open {
            SetWindowPos(dashboard, game, 0, 0, 0, 0, flags);
        }
    }
}

unsafe fn cursor_over(window: HWND) -> bool {
    let mut area = RECT::default();
    // SAFETY: the out-pointer is to a live local.
    unsafe { GetWindowRect(window, &mut area) };
    let (x, y) = cursor();
    (area.left..area.right).contains(&x) && (area.top..area.bottom).contains(&y)
}

unsafe fn run(dashboard: HWND, msg: &mut MSG, shared: &Mutex<Shared>, on_event: impl Fn(Event)) {
    let config = || lock(shared).config;
    let is_open = |window: &Window| lock(shared).open[*window as usize];
    let mut in_game = false;
    let mut game: HWND = null_mut();
    // Whether one of this app's windows has the focus.
    let mut ours = false;
    let mut esc = false;
    let mut pad_timer = 0;
    let mut inventory_timer = 0;
    let mut click_timer = 0;
    let mut reveal_timer = 0;
    let (mut left_down, mut right_down) = (true, true);
    // A key that is down already was pressed before.
    let mut inventory_down = true;
    let mut inventory_due: Option<u32> = None;
    let mut controller = None;
    let mut missing = 0;
    let mut input = Input::default();
    let mut away: Option<Away> = None;
    // Where the dashboard goes, while it takes the place of the windows over the game.
    let mut second: Option<RECT> = None;
    let present = |window, game, second: Option<RECT>, beside| {
        // SAFETY: `move_away`, `raise` and `show` only need windows, which they check or own.
        unsafe {
            if let Some(screen) = second {
                move_away(dashboard, game, screen);
                raise(dashboard, false);
            } else {
                show(shared, window, game, beside);
            }
        }
    };
    // Without the windows over the parts that `matters` names, or those would be in the picture.
    let take_picture = |game, matters: fn(RECT, RECT) -> bool| {
        let covers = |window: &Window| {
            let handle = lock(shared).handles[*window as usize] as HWND;
            let (mut area, mut whole) = (RECT::default(), RECT::default());
            // SAFETY: the out-pointers are to live locals.
            unsafe {
                GetWindowRect(handle, &mut area);
                GetWindowRect(game, &mut whole);
            }
            matters(area, whole)
        };
        let open: Vec<_> = Window::ALL.into_iter().filter(is_open).filter(covers).collect();
        // SAFETY: only windows are passed, which each function checks or owns.
        unsafe {
            open.iter().for_each(|window| hide(shared, *window));
            if !open.is_empty() {
                wait_until_hidden(shared, &open);
            }
            let picture = Picture::capture(game);
            // The key that asked for the picture may have moved the ritual window.
            let back = open.iter().filter(|window| **window != Window::Labels);
            back.for_each(|window| show(shared, *window, game, None));
            picture
        }
    };
    let reveal = |timer: &mut usize| {
        // SAFETY: the window lives as long as the process, and the timer is this thread's.
        unsafe {
            cloak(lock(shared).handles[Window::Price as usize] as HWND, false);
            if *timer != 0 {
                KillTimer(null_mut(), *timer);
                *timer = 0;
            }
        }
    };
    // SAFETY: see `start`.
    unsafe {
        SetTimer(null_mut(), 0, TICK, None);
        while GetMessageW(msg, null_mut(), 0, 0) > 0 {
            match msg.message {
                // The hotkeys exist only while the game is in front, so other apps keep theirs.
                WM_FOREGROUND => {
                    let window = GetForegroundWindow();
                    let now = is_game(window);
                    let left_dashboard = if now { !in_game } else { !is_own(window) };
                    if let Some(away) = away.take_if(|_| left_dashboard) {
                        lower(dashboard, game, &away);
                    }
                    if now {
                        let started = game != window;
                        game = window;
                        second = second_screen(config(), game);
                        if started && second.is_some() {
                            present(Window::Session, game, second, None);
                        }
                        if !in_game {
                            if let Some(log) = log_file(window) {
                                on_event(Event::Game(log));
                            }
                            register(config(), &on_event);
                        }
                        if config().tracker && second.is_none() {
                            show(shared, Window::Tracker, game, None);
                        }
                        if config().guide {
                            on_event(Event::Zone { dashboard: second.is_some() });
                        }
                    } else {
                        if in_game {
                            unregister();
                        }
                        // The dashboard may be on a second screen, next to the game.
                        if !is_own(window) {
                            Window::ALL.iter().for_each(|window| hide(shared, *window));
                        }
                    }
                    if now != in_game {
                        let mut area = RECT::default();
                        GetWindowRect(game, &mut area);
                        let place = if now { area_text(area) } else { String::new() };
                        crate::log!(
                            "game in front: {now} {place}, second screen: {}",
                            second.is_some()
                        );
                    }
                    in_game = now;
                    ours = is_own(window);
                }
                // GGG allows one reading of the screen per key press, so never read without one.
                WM_TIMER if inventory_timer != 0 && msg.wParam == inventory_timer => {
                    let Some(key) = config().inventory else { continue };
                    let held = |key: u16| GetAsyncKeyState(i32::from(key));
                    if pressed(&mut inventory_down, held(key))
                        && held(VK_CONTROL) >= 0
                        && held(VK_MENU) >= 0
                    {
                        inventory_due.get_or_insert(ticks().wrapping_add(INVENTORY_DELAY));
                    }
                    let due = |at: &mut u32| ticks().wrapping_sub(*at) < u32::MAX / 2;
                    if inventory_due.take_if(due).is_some()
                        && away.is_none()
                        && is_game(GetForegroundWindow())
                    {
                        on_event(Event::Inventory(take_picture(game, covers_inventory)));
                    }
                }
                WM_REVEAL => reveal(&mut reveal_timer),
                WM_TIMER if reveal_timer != 0 && msg.wParam == reveal_timer => {
                    reveal(&mut reveal_timer);
                }
                // A click on the game is done with the price. The game gets the click as always.
                WM_TIMER if click_timer != 0 && msg.wParam == click_timer => {
                    let state = |key: u16| GetAsyncKeyState(i32::from(key));
                    let left = pressed(&mut left_down, state(VK_LBUTTON));
                    let right = pressed(&mut right_down, state(VK_RBUTTON));
                    let (x, y) = cursor();
                    if (left || right) && !is_own(WindowFromPoint(POINT { x, y })) {
                        hide(shared, Window::Price);
                        hide(shared, Window::Labels);
                    }
                    if MOVES.iter().any(|key| state(*key) < 0) {
                        hide(shared, Window::Labels);
                    }
                }
                WM_TIMER if pad_timer != 0 && msg.wParam == pad_timer => {
                    let before = input.held;
                    let (held, up) = input.buttons();
                    input.held = held;
                    let pressed = held & !before;
                    let pad = config().pad;
                    let scroll = |dashboard: bool| {
                        if up != 0.0 {
                            on_event(Event::Scroll { dashboard, by: -24.0 * up });
                        }
                    };
                    if in_game {
                        if let Some(hotkey) = pad_hotkey(pad, before, held) {
                            PostThreadMessageW(
                                GetCurrentThreadId(),
                                WM_HOTKEY,
                                hotkey as WPARAM,
                                0,
                            );
                        }
                        if held & pad.hold != 0 {
                            scroll(second.is_some());
                        }
                    } else if ours {
                        if pressed & XINPUT_GAMEPAD_B != 0 {
                            PostThreadMessageW(GetCurrentThreadId(), WM_DASHBOARD, 0, 0);
                        }
                        scroll(true);
                    }
                    if ours || in_game && second.is_some() && held & pad.hold != 0 {
                        for (button, next) in
                            [(XINPUT_GAMEPAD_DPAD_UP, false), (XINPUT_GAMEPAD_DPAD_DOWN, true)]
                        {
                            if pressed & button != 0 {
                                on_event(Event::Page { next });
                            }
                        }
                    }
                }
                WM_TIMER if !game.is_null() && IsWindow(game) == 0 => {
                    // The game may only have replaced its window.
                    let other = FindWindowW(null(), w!("Path of Exile 2"));
                    if !other.is_null() {
                        (game, missing) = (other, 0);
                    } else if missing == 0 {
                        missing = 1;
                    } else {
                        (game, missing, second) = (null_mut(), 0, None);
                        Window::ALL.iter().for_each(|window| hide(shared, *window));
                        on_event(Event::Closed);
                        if config().dashboard {
                            raise(dashboard, false);
                        }
                    }
                }
                WM_TIMER if in_game || ours => {
                    // A monitor may have been connected or removed.
                    second = second_screen(config(), game);
                    if in_game && config().guide {
                        on_event(Event::Zone { dashboard: second.is_some() });
                    }
                    let idle = input.idle() >= IDLE;
                    match &mut away {
                        None if idle && in_game && config().dashboard && second.is_none() => {
                            let was_open =
                                IsWindowVisible(dashboard) != 0 && IsIconic(dashboard) == 0;
                            crate::log!("idle: opening the dashboard");
                            away = Some(Away { was_open, cursor: cursor(), back: 0 });
                            on_event(Event::Idle);
                            raise(dashboard, true);
                        }
                        // Once clicked it is a window like any other, until the game is.
                        Some(open) if !idle && in_game => {
                            open.back += 1;
                            // Time to move the mouse there, to keep it open for reading.
                            let reading = cursor() != open.cursor && cursor_over(dashboard);
                            if open.back >= 2 && !reading {
                                lower(dashboard, game, open);
                                away = None;
                            }
                        }
                        _ => {}
                    }
                }
                WM_HOTKEY if msg.wParam == HOTKEY_CLOSE as WPARAM && away.is_some() => {
                    if let Some(away) = away.take() {
                        lower(dashboard, game, &away);
                    }
                }
                WM_HOTKEY if msg.wParam == HOTKEY_CLOSE as WPARAM => {
                    let closing = Window::ALL.iter().filter(|window| !window.stays());
                    closing.for_each(|window| hide(shared, *window));
                }
                WM_HOTKEY => {
                    let front = GetForegroundWindow();
                    crate::log!("hotkey {}, game in front: {}", msg.wParam, is_game(front));
                    if is_game(front) {
                        game = front;
                        if let Some(away) = away.take() {
                            lower(dashboard, game, &away);
                            // It fades out, and would be in the picture.
                            thread::sleep(Duration::from_millis(300));
                        }
                        if msg.wParam == HOTKEY_READ as WPARAM {
                            on_event(Event::Pictured(take_picture(game, |_, _| true)));
                        } else {
                            // GGG allows one reading of the clipboard or the screen per key press,
                            // so never both.
                            let mut mouse = POINT::default();
                            GetCursorPos(&mut mouse);
                            ScreenToClient(game, &mut mouse);
                            on_event(match copy_hovered_item() {
                                Some(text) => Event::Copied(text),
                                None => {
                                    let picture = take_picture(game, |_, _| true);
                                    lock(shared).labels_stale = false;
                                    Event::Nothing(picture, (mouse.x as f32, mouse.y as f32))
                                }
                            });
                            // Not earlier, or they could still be fading in the picture.
                            let others = Window::ALL.iter().filter(|w| !w.stays());
                            others
                                .filter(|w| !matches!(w, Window::Price | Window::Labels))
                                .for_each(|window| hide(shared, *window));
                            if second.is_none() && !is_open(&Window::Price) {
                                cloak(lock(shared).handles[Window::Price as usize] as HWND, true);
                                reveal_timer =
                                    SetTimer(null_mut(), reveal_timer, REVEAL_LATEST, None);
                            }
                            present(Window::Price, game, second, None);
                        }
                    }
                }
                WM_CONFIG => {
                    if in_game {
                        unregister();
                        register(config(), &on_event);
                    }
                    second = second_screen(config(), game);
                    if let Some(screen) = second {
                        Window::ALL.iter().for_each(|window| hide(shared, *window));
                        move_away(dashboard, game, screen);
                    } else if !config().tracker {
                        hide(shared, Window::Tracker);
                    } else if in_game {
                        show(shared, Window::Tracker, game, None);
                    }
                    if !config().guide {
                        hide(shared, Window::Guide);
                    }
                    // Gives the open ones their new size and place.
                    for window in Window::ALL.into_iter().filter(is_open) {
                        show(shared, window, game, None);
                    }
                }
                // The answer to a key press can come after the player went to another app.
                WM_SHOW if !in_game && second.is_none() => {}
                WM_SHOW if msg.wParam == Window::Guide as WPARAM && !config().guide => {}
                WM_SHOW if msg.wParam == Window::Labels as WPARAM && lock(shared).labels_stale => {}
                WM_SHOW if IsWindow(game) != 0 => {
                    let beside = usize::try_from(msg.lParam).ok().map(|i| Window::ALL[i]);
                    present(Window::ALL[msg.wParam], game, second, beside);
                }
                WM_HIDE => hide(shared, Window::ALL[msg.wParam]),
                WM_FIT if is_open(&Window::Price) => show(shared, Window::Price, game, None),
                WM_DASHBOARD => {
                    if let Some(away) = away.take() {
                        lower(dashboard, game, &away);
                    }
                    if msg.wParam == 0 {
                        ShowWindowAsync(dashboard, SW_HIDE);
                    } else {
                        ShowWindowAsync(dashboard, SW_SHOWNORMAL);
                        SetForegroundWindow(dashboard);
                    }
                }
                _ => {
                    DispatchMessageW(msg);
                }
            }
            playstation::listen(in_game || ours);
            if in_game || ours {
                let now = if playstation::connected() {
                    Some(Controller::PlayStation)
                } else {
                    input.connected.contains(&true).then_some(Controller::Xbox)
                };
                if now != controller {
                    controller = now;
                    on_event(Event::Controller(now));
                }
            }
            let pads = (in_game || ours) && config().pad.hold != 0 && controller.is_some();
            if pads && pad_timer == 0 {
                // What is held already was not meant for this app.
                input.held = u16::MAX;
                pad_timer = SetTimer(null_mut(), 0, PAD_TICK, None);
            } else if !pads && pad_timer != 0 {
                KillTimer(null_mut(), pad_timer);
                pad_timer = 0;
            }
            let watch = in_game && config().inventory.is_some();
            if watch && inventory_timer == 0 {
                (inventory_down, inventory_due) = (true, None);
                inventory_timer = SetTimer(null_mut(), 0, PAD_TICK, None);
            } else if !watch && inventory_timer != 0 {
                KillTimer(null_mut(), inventory_timer);
                inventory_timer = 0;
            }
            let watch = in_game && (is_open(&Window::Price) || is_open(&Window::Labels));
            if watch && click_timer == 0 {
                (left_down, right_down) = (true, true);
                click_timer = SetTimer(null_mut(), 0, PAD_TICK, None);
            } else if !watch && click_timer != 0 {
                KillTimer(null_mut(), click_timer);
                click_timer = 0;
            }
            // Esc belongs to the game unless there is a window to close.
            let closable = |window: &Window| !window.stays() && is_open(window);
            let wanted = away.is_some() || in_game && Window::ALL.iter().any(closable);
            if wanted && !esc {
                esc = RegisterHotKey(null_mut(), HOTKEY_CLOSE, MOD_NOREPEAT, VK_ESCAPE.into()) != 0;
            } else if !wanted && esc {
                UnregisterHotKey(null_mut(), HOTKEY_CLOSE);
                esc = false;
            }
        }
    }
}

/// The start of a window that must not hang over the end of the game, nor over its start.
fn inside(at: i32, size: i32, start: i32, end: i32) -> i32 {
    at.min(end - size).max(start)
}

/// Whether a key went down since the last look, from what `GetAsyncKeyState` says. `down` is whether
/// it was then.
fn pressed(down: &mut bool, state: i16) -> bool {
    // The lowest bit tells of a press that is over already.
    let pressed = !*down && state != 0;
    *down = state < 0;
    pressed
}

/// Whether a window is over the inventory on the right or the XP bar at the bottom.
fn covers_inventory(window: RECT, game: RECT) -> bool {
    let height = game.bottom - game.top;
    window.right > game.right - height * 77 / 100 || window.bottom > game.bottom - height * 3 / 100
}

/// A cloaked window is drawn like any other, but not seen. A hidden one would not be drawn, so its
/// size could not be known before it shows.
unsafe fn cloak(window: HWND, on: bool) {
    let on = i32::from(on);
    // SAFETY: the value outlives the call and its size is passed along.
    unsafe {
        let value = (&raw const on).cast();
        DwmSetWindowAttribute(window, DWMWA_CLOAK as u32, value, size_of::<i32>() as u32);
    }
}

/// Without this a window fades out, and would still be in a picture taken right after.
unsafe fn disable_fading(window: HWND) {
    let on = 1i32;
    // SAFETY: the value outlives the call and its size is passed along.
    unsafe {
        DwmSetWindowAttribute(
            window,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&raw const on).cast(),
            size_of::<i32>() as u32,
        );
    }
}

unsafe fn register(config: Config, on_event: &impl Fn(Event)) {
    for (id, hotkey) in [(HOTKEY_CHECK, config.check), (HOTKEY_READ, config.read)] {
        // SAFETY: registers for the calling thread; no pointers.
        let ok = unsafe {
            RegisterHotKey(null_mut(), id, hotkey.modifiers | MOD_NOREPEAT, u32::from(hotkey.key))
        };
        if ok == 0 {
            // SAFETY: no arguments.
            crate::log!("hotkey {} refused: error {}", hotkey.label(), unsafe { GetLastError() });
            on_event(Event::Taken(hotkey));
        }
    }
}

unsafe fn unregister() {
    // SAFETY: no pointers; an unknown id is ignored.
    unsafe {
        UnregisterHotKey(null_mut(), HOTKEY_CHECK);
        UnregisterHotKey(null_mut(), HOTKEY_READ);
    }
}

/// Whether Windows starts the app, and from this very file.
pub fn autostart() -> (bool, bool) {
    let mut value = [0u16; 1024];
    let mut size = size_of_val(&value) as u32;
    // SAFETY: the buffer's size in bytes is passed along; the result is null-terminated.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            AUTOSTART_KEY,
            AUTOSTART_NAME,
            RRF_RT_REG_SZ,
            null_mut(),
            value.as_mut_ptr().cast(),
            &mut size,
        )
    };
    let on = status == ERROR_SUCCESS;
    let current = autostart_command().is_some_and(|command| value.starts_with(&command));
    (on, on && current)
}

pub fn set_autostart(on: bool) -> std::io::Result<()> {
    // SAFETY: every string is null-terminated and outlives its call; the size is in bytes.
    let status = unsafe {
        if on {
            let command = autostart_command().ok_or(std::io::ErrorKind::NotFound)?;
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                AUTOSTART_KEY,
                AUTOSTART_NAME,
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(&command[..]) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, AUTOSTART_KEY, AUTOSTART_NAME)
        }
    };
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(status as i32))
    }
}

fn autostart_command() -> Option<Vec<u16>> {
    let exe = std::env::current_exe().ok()?;
    let quoted = format!("\"{}\" {HIDDEN}", exe.display());
    Some(quoted.encode_utf16().chain([0]).collect())
}

unsafe fn is_game(window: HWND) -> bool {
    let mut title = [0u16; 32];
    // SAFETY: the buffer length is passed along; a null window yields length 0.
    let len = unsafe { GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32) };
    String::from_utf16_lossy(&title[..len.max(0) as usize]) == GAME_TITLE
}

/// Whether the window belongs to this app.
unsafe fn is_own(window: HWND) -> bool {
    let mut process = 0;
    // SAFETY: the out-pointer is to a live local; a null window leaves it 0.
    unsafe {
        GetWindowThreadProcessId(window, &mut process);
        process == GetCurrentProcessId()
    }
}

unsafe fn log_file(game: HWND) -> Option<PathBuf> {
    let mut path = [0u16; 1024];
    let mut len = path.len() as u32;
    // SAFETY: the buffer length is passed along and the handle is closed after its only use.
    let ok = unsafe {
        let mut process_id = 0;
        GetWindowThreadProcessId(game, &mut process_id);
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process_id);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, path.as_mut_ptr(), &mut len);
        CloseHandle(process);
        ok
    };
    let exe = PathBuf::from(String::from_utf16_lossy(&path[..len as usize]));
    (ok != 0).then(|| exe.with_file_name("logs").join("Client.txt"))
}

fn hide(shared: &Mutex<Shared>, window: Window) {
    let handle = {
        let mut shared = lock(shared);
        shared.open[window as usize] = false;
        shared.labels_stale |= window == Window::Labels;
        shared.handles[window as usize] as HWND
    };
    // SAFETY: no pointers; a null window is refused.
    unsafe { ShowWindowAsync(handle, SW_HIDE) };
}

/// The windows' own thread hides them, and the screen shows that only with the next frames.
unsafe fn wait_until_hidden(shared: &Mutex<Shared>, windows: &[Window]) {
    let handles = lock(shared).handles;
    // SAFETY: the windows live as long as the process.
    unsafe {
        for _ in 0..50 {
            if windows.iter().all(|window| IsWindowVisible(handles[*window as usize] as HWND) == 0)
            {
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        DwmFlush();
        DwmFlush();
    }
}

/// Puts the prices on the items in the ritual window. Only they are there; the rest is cut away.
unsafe fn show_labels(shared: &Mutex<Shared>, game: HWND) {
    let (handle, Labels { area, marks }) = {
        let shared = lock(shared);
        (shared.handles[Window::Labels as usize] as HWND, shared.labels.clone())
    };
    if handle.is_null() {
        return;
    }
    // SAFETY: the out-pointer is to a live local. Windows owns the region once the window has it.
    unsafe {
        let region = CreateRectRgn(0, 0, 0, 0);
        for mark in &marks {
            let part = CreateRectRgn(mark.left, mark.top, mark.right, mark.bottom);
            CombineRgn(region, region, part, RGN_OR);
            DeleteObject(part);
        }
        if SetWindowRgn(handle, region, 1) == 0 {
            DeleteObject(region);
            crate::log!("cannot cut out the prices: error {}", GetLastError());
            return;
        }
        let style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        // Transparent means here that the mouse is on the game below it.
        let more = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_TRANSPARENT;
        SetWindowLongPtrW(handle, GWL_EXSTYLE, style | more as isize);
        SetLayeredWindowAttributes(handle, 0, 255, LWA_ALPHA);
        let mut corner = POINT { x: area.left, y: area.top };
        ClientToScreen(game, &mut corner);
        SetWindowPos(
            handle,
            HWND_TOPMOST,
            corner.x,
            corner.y,
            area.right - area.left,
            area.bottom - area.top,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
        );
        crate::log!("{} prices on a ritual window at {}, {}", marks.len(), corner.x, corner.y);
    }
    lock(shared).open[Window::Labels as usize] = true;
}

/// Shows a window over the game, without taking focus from the game. One that is open stays where
/// it is.
unsafe fn show(shared: &Mutex<Shared>, window: Window, game: HWND, beside: Option<Window>) {
    if window == Window::Labels {
        // SAFETY: the same is asked of the caller.
        return unsafe { show_labels(shared, game) };
    }
    // Not locked during the calls below: some wait for the UI thread, which may want the lock.
    let (config, handles, open, price_size) = {
        let shared = lock(shared);
        (shared.config, shared.handles, shared.open, shared.price_size)
    };
    let handle = handles[window as usize] as HWND;
    if handle.is_null() {
        return;
    }
    // SAFETY: all out-pointers are to live locals.
    unsafe {
        let style = GetWindowLongPtrW(handle, GWL_EXSTYLE);
        let style = style | (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW) as isize;
        let layered = WS_EX_LAYERED as isize;
        if config.opacity < 100 {
            SetWindowLongPtrW(handle, GWL_EXSTYLE, style | layered);
            let alpha = (u32::from(config.opacity) * 255 / 100) as u8;
            SetLayeredWindowAttributes(handle, 0, alpha, LWA_ALPHA);
        } else {
            SetWindowLongPtrW(handle, GWL_EXSTYLE, style & !layered);
        }

        let mut area = RECT::default();
        GetWindowRect(game, &mut area);
        let scale = GetDpiForWindow(game).max(96) as f32 / 96.0 * config.size;
        lock(shared).room = (area.bottom - area.top) as f32 / scale;
        let (width, height) = if window == Window::Price { price_size } else { window.size() };
        let width = (width * scale).round() as i32;
        let height = ((height * scale).round() as i32).min(area.bottom - area.top);
        let on_screen = |(x, y): &(i32, i32)| {
            let grip = POINT { x: x + width / 2, y: y + 20 };
            !MonitorFromPoint(grip, MONITOR_DEFAULTTONULL).is_null()
        };
        let place = config.places[window as usize].filter(on_screen);
        let (x, y) = place.unwrap_or_else(|| {
            let area_of = |other: Window| {
                let mut taken = RECT::default();
                GetWindowRect(handles[other as usize] as HWND, &mut taken);
                taken
            };
            // The small ones may be covered.
            let others = Window::ALL
                .into_iter()
                .filter(|other| open[*other as usize] && *other != window && !other.stays());
            let taken: Vec<_> = others.map(area_of).collect();
            let size = (width, height);
            default_place(window, area, size, config.side, cursor().0, beside.map(area_of), &taken)
        });
        let mut now = RECT::default();
        GetWindowRect(handle, &mut now);
        let stays = open[window as usize] && place.is_none();
        let (x, y) = if stays { (now.left, now.top) } else { (x, y) };
        // It may have grown, or shrunk away from the edge it was at.
        let (x, y) = if window == Window::Price {
            let x = if stays && now.right >= area.right { area.right } else { x };
            (inside(x, width, area.left, area.right), inside(y, height, area.top, area.bottom))
        } else {
            (x, y)
        };
        let done = SetWindowPos(
            handle,
            HWND_TOPMOST,
            x,
            y,
            width,
            height,
            SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_ASYNCWINDOWPOS,
        );
        // The small ones never cover what the player opened to read.
        if window.stays() {
            for large in Window::ALL.into_iter().filter(|w| open[*w as usize] && !w.stays()) {
                let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS;
                SetWindowPos(handles[large as usize] as HWND, HWND_TOPMOST, 0, 0, 0, 0, flags);
            }
        }
        if !open[window as usize] || done == 0 {
            crate::log!(
                "show {window:?}: {width}x{height} at {x}, {y}, moved by hand: {}, scale {scale:.2}, opacity {}%, done: {}",
                place.is_some(),
                config.opacity,
                done != 0
            );
        }
    }
    lock(shared).open[window as usize] = true;
}

/// Where a window goes that the user has not moved.
fn default_place(
    window: Window,
    game: RECT,
    (width, height): (i32, i32),
    side: Side,
    cursor: i32,
    neighbour: Option<RECT>,
    taken: &[RECT],
) -> (i32, i32) {
    if window == Window::Tracker {
        // Below the game's own buff icons.
        return (game.left, game.top + (game.bottom - game.top) / 5);
    }
    if window == Window::Guide {
        let tracker = Window::Tracker.size().1 / window.size().1 * height as f32;
        return (game.left, game.top + (game.bottom - game.top) / 5 + tracker.ceil() as i32);
    }
    if let Some(from) = neighbour {
        // The neighbour may hang over the bottom edge.
        let y = from.top.min(game.bottom - height).max(game.top);
        let free = |x: &i32| {
            let apart = |other: &RECT| {
                x + width <= other.left
                    || *x >= other.right
                    || y + height <= other.top
                    || y >= other.bottom
            };
            *x >= game.left && x + width <= game.right && taken.iter().all(apart)
        };
        let spots = [from.right, from.left - width, game.left, game.right - width];
        // Without a free spot, the top strip of both windows stays within reach.
        return spots.into_iter().find(free).map_or((from.left + 30, from.top + 60), |x| (x, y));
    }
    let left = match side {
        Side::AwayFromCursor => cursor > (game.left + game.right) / 2,
        Side::Left => true,
        Side::Right => false,
    };
    let x = if left { game.left } else { game.right - width };
    (x, (game.top + game.bottom - height) / 2)
}

/// Presses Ctrl+C once, the game's own "copy item under cursor". `None` if nothing was copied, and
/// then the clipboard was not read.
fn copy_hovered_item() -> Option<String> {
    // SAFETY: the inputs array outlives the call and its size is passed along.
    let before = unsafe {
        let before = GetClipboardSequenceNumber();
        // The user is normally still holding Ctrl; only press it if they already let go.
        let ctrl_held = GetAsyncKeyState(i32::from(VK_CONTROL)) < 0;
        let mut keys = vec![key(u16::from(b'C'), 0), key(u16::from(b'C'), KEYEVENTF_KEYUP)];
        if !ctrl_held {
            keys.insert(0, key(VK_CONTROL, 0));
            keys.push(key(VK_CONTROL, KEYEVENTF_KEYUP));
        }
        SendInput(keys.len() as u32, keys.as_ptr(), size_of::<INPUT>() as i32);
        before
    };
    for _ in 0..50 {
        thread::sleep(Duration::from_millis(10));
        // SAFETY: no arguments.
        if unsafe { GetClipboardSequenceNumber() } != before {
            let text = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text());
            if let Err(error) = &text {
                crate::log!("copied something, but cannot read it: {error}");
            }
            return Some(text.unwrap_or_default());
        }
    }
    crate::log!("the game copied nothing within half a second");
    None
}

fn key(vk: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                // SAFETY: a pure lookup.
                wScan: unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as u16,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn controller_shortcuts_need_the_held_button() {
        let pad = Pad::default();
        let (hold, check) = (pad.hold, pad.check);
        assert_eq!(pad_hotkey(pad, hold, hold | check), Some(HOTKEY_CHECK));
        assert_eq!(pad_hotkey(pad, hold, hold | pad.read), Some(HOTKEY_READ));
        assert_eq!(pad_hotkey(pad, hold, hold | pad.close), Some(HOTKEY_CLOSE));
        // Once per press, and never by a press during play.
        assert_eq!(pad_hotkey(pad, hold | check, hold | check), None);
        assert_eq!(pad_hotkey(pad, 0, check), None);
        assert_eq!(pad_hotkey(pad, check, hold | check), None);
        assert_eq!(pad_hotkey(pad, u16::MAX, hold | check), None);
        assert_eq!(pad_hotkey(Pad { hold: 0, ..pad }, 0, check), None);
        assert_eq!((stick(0), stick(-7000), stick(32767), stick(i16::MIN)), (0.0, 0.0, 1.0, -1.0));
    }

    #[test]
    fn keeps_a_grown_window_inside_the_game() {
        let game = RECT { left: 0, top: 100, right: 1920, bottom: 1180 };
        assert_eq!(
            [300, 700, 0].map(|top| inside(top, 600, game.top, game.bottom)),
            [300, 580, 100]
        );
        assert_eq!(inside(300, 1080, game.top, game.bottom), 100);
    }

    #[test]
    fn notices_each_press_once() {
        let (up, down, tapped) = (0, i16::MIN, 1);
        let mut held = true;
        // What was down or tapped before is no new press.
        let states = [down, down, up, down, down, up, tapped, up].map(|s| pressed(&mut held, s));
        assert_eq!(states, [false, false, false, true, false, false, true, false]);
        let mut held = true;
        assert!(!pressed(&mut held, tapped));
    }

    #[test]
    fn leaves_the_tracker_in_place_for_the_inventory() {
        let game = RECT { left: 0, top: 0, right: 1920, bottom: 1080 };
        let at = |left, top| RECT { left, top, right: left + 244, bottom: top + 124 };
        assert!(!covers_inventory(at(0, 216), game));
        assert!(covers_inventory(at(1200, 216), game));
        assert!(covers_inventory(at(0, 950), game));
    }

    #[test]
    fn places_windows_inside_the_game() {
        let game = RECT { left: 100, top: 0, right: 2020, bottom: 1080 };
        let place = |cursor, neighbour| {
            let side = Side::AwayFromCursor;
            let taken = [RECT { left: 100, top: 200, right: 520, bottom: 880 }];
            default_place(Window::Stash, game, (420, 680), side, cursor, neighbour, &taken)
        };
        assert_eq!(place(1500, None), (100, 200));
        assert_eq!(place(200, None), (1600, 200));
        let at = |left| Some(RECT { left, top: 200, right: left + 420, bottom: 880 });
        assert_eq!(place(0, at(100)), (520, 200));
        assert_eq!(place(0, at(1600)), (1180, 200));
        let low = Some(RECT { left: 1000, top: 700, right: 1420, bottom: 1380 });
        assert_eq!(place(0, low), (1420, 400));
        // Left of it is taken, so it goes to the far side.
        assert_eq!(place(0, at(1580)), (1160, 200));
        assert_eq!(place(0, at(700)), (1120, 200));
        let small = |window, size| default_place(window, game, size, Side::Left, 0, None, &[]);
        assert_eq!(small(Window::Tracker, (244, 124)), (100, 216));
        assert_eq!(small(Window::Guide, (340, 340)), (100, 340));
        let narrow = RECT { right: 900, ..game };
        let taken = [at(100).unwrap(), at(480).unwrap()];
        let full = default_place(Window::Stash, narrow, (420, 680), Side::Left, 0, at(480), &taken);
        assert_eq!(full, (510, 260));
    }
}
