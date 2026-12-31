//! The app's icon in the system tray, next to the clock. It is there as long as the app runs, and has
//! a thread of its own, because an open menu keeps its thread busy.
use std::{
    ptr::{null, null_mut},
    sync::atomic::{AtomicIsize, Ordering},
    thread,
};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
    System::{LibraryLoader::GetModuleHandleW, Threading::GetCurrentThreadId},
    UI::{Shell::*, WindowsAndMessaging::*},
};
use windows_sys::w;

const WM_ICON: u32 = WM_APP;
/// Windows gives registered messages, such as `TaskbarCreated`, numbers from here on.
const REGISTERED: u32 = 0xC000;
/// The icon was chosen with the keyboard. Missing in windows-sys.
const NIN_KEYSELECT: u32 = NIN_SELECT | 1;

static WINDOW: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Open,
    Quit,
}

pub fn start(on_choice: impl Fn(Choice) + Send + 'static) {
    // SAFETY: plain Win32 calls; all pointers are to static strings or live locals.
    thread::spawn(move || unsafe {
        let class = WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: GetModuleHandleW(null()),
            lpszClassName: w!("poe2-lens-tray"),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
        // Never shown. Windows needs one to send the clicks to.
        let window = CreateWindowExW(
            0,
            class.lpszClassName,
            w!("PoE2 Lens tray"),
            0,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            class.hInstance,
            null(),
        );
        WINDOW.store(window as isize, Ordering::Relaxed);
        let taskbar_created = RegisterWindowMessageW(w!("TaskbarCreated"));
        add(window);
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            let choice = match msg.message {
                WM_ICON => match msg.lParam as u32 & 0xFFFF {
                    NIN_SELECT | NIN_KEYSELECT => Some(Choice::Open),
                    WM_CONTEXTMENU => menu(window),
                    _ => None,
                },
                // Windows Explorer restarted, or started only now.
                message if message == taskbar_created => {
                    add(window);
                    None
                }
                _ => {
                    DispatchMessageW(&msg);
                    None
                }
            };
            if let Some(choice) = choice {
                on_choice(choice);
            }
        }
    });
}

/// Without this, the icon would stay until the mouse is moved over it.
pub fn remove() {
    // SAFETY: the data is a live local; Windows refuses an icon it does not know.
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data(WINDOW.load(Ordering::Relaxed) as HWND)) };
}

fn data(window: HWND) -> NOTIFYICONDATAW {
    // SAFETY: all fields are numbers or pointers, for which zero is valid.
    let mut data: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    data.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
    data.hWnd = window;
    data.uID = 1;
    data
}

unsafe fn add(window: HWND) {
    let mut data = data(window);
    data.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    data.uCallbackMessage = WM_ICON;
    let tip = format!("{} {}", crate::overlay::TITLE, crate::VERSION);
    for (to, from) in data.szTip.iter_mut().zip(tip.encode_utf16()) {
        *to = from;
    }
    data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    // SAFETY: `data` is a live local; 1 is the icon's number in `assets/icon.rc`.
    unsafe {
        data.hIcon = LoadImageW(
            GetModuleHandleW(null()),
            std::ptr::without_provenance(1),
            IMAGE_ICON,
            GetSystemMetrics(SM_CXSMICON),
            GetSystemMetrics(SM_CYSMICON),
            LR_SHARED,
        );
        let added = Shell_NotifyIconW(NIM_ADD, &data) != 0;
        Shell_NotifyIconW(NIM_SETVERSION, &data);
        crate::log!("tray: icon added: {added}");
    }
}

unsafe fn menu(window: HWND) -> Option<Choice> {
    // SAFETY: the menu is this function's own; the strings are static.
    unsafe {
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, 1, w!("Open PoE2 Lens"));
        AppendMenuW(menu, MF_STRING, 2, w!("Quit"));
        SetMenuDefaultItem(menu, 1, 0);
        let mut at = POINT::default();
        GetCursorPos(&mut at);
        // Otherwise a click elsewhere would not close the menu.
        SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, 0, window, null());
        DestroyMenu(menu);
        match chosen {
            1 => Some(Choice::Open),
            2 => Some(Choice::Quit),
            _ => None,
        }
    }
}

/// Windows calls this directly, so what the loop in `start` waits for goes to its queue.
unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: called by Windows on the thread of the window, with its own arguments.
    unsafe {
        if message == WM_ICON || message >= REGISTERED {
            PostThreadMessageW(GetCurrentThreadId(), message, wparam, lparam);
            return 0;
        }
        DefWindowProcW(window, message, wparam, lparam)
    }
}
