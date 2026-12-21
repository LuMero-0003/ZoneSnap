//! Win+Arrow: moves the active window between zones instead of Windows' own snapping.
//!
//! A low-level keyboard hook is the only way to take these keys from Windows. It runs on a thread of its own,
//! which does nothing else, so that slow work elsewhere in the program can never delay the user's typing.
use super::mover::is_snappable;
use super::state::STAND_DOWN;
use super::win::key_down;
use super::log;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_KEYBOARD, KEYEVENTF_KEYUP, VK_CONTROL, VK_DOWN, VK_LEFT, VK_LWIN, VK_MENU, VK_RIGHT, VK_RWIN,
    VK_SHIFT, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, PostMessageW, PostThreadMessageW, SetWindowsHookExW, UnhookWindowsHookEx,
    KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_APP, WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

/// Posted to the main window: wParam = direction (0 left, 1 right, 2 up, 3 down), lParam = the window the key was for.
pub const WM_APP_ARROW: u32 = WM_APP + 2;

/// A key no keyboard has. Sent while Win is held so that releasing Win does not open the Start menu.
const DUMMY_KEY: u16 = 0xFF;

static ENABLED: AtomicBool = AtomicBool::new(false);
static MAIN_WINDOW: AtomicIsize = AtomicIsize::new(0);
static THREAD_ID: AtomicU32 = AtomicU32::new(0);

pub fn set_enabled(on: bool) {
    ENABLED.store(on, Ordering::Relaxed);
}

/// Starts the hook thread. `main` receives WM_APP_ARROW.
pub fn start(main: isize) {
    MAIN_WINDOW.store(main, Ordering::Relaxed);
    std::thread::spawn(|| unsafe {
        THREAD_ID.store(GetCurrentThreadId(), Ordering::Relaxed);
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook_proc), std::ptr::null_mut(), 0);
        if hook.is_null() {
            log::write("the keyboard hook could not be installed; Win+Arrow is left to Windows");
            return;
        }
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        UnhookWindowsHookEx(hook);
    });
}

pub fn stop() {
    let id = THREAD_ID.load(Ordering::Relaxed);
    if id != 0 {
        unsafe { PostThreadMessageW(id, WM_QUIT, 0, 0) };
    }
}

fn dummy_key_tap() -> bool {
    let mut inputs: [INPUT; 2] = unsafe { std::mem::zeroed() };
    for (i, input) in inputs.iter_mut().enumerate() {
        input.r#type = INPUT_KEYBOARD;
        input.Anonymous.ki.wVk = DUMMY_KEY;
        input.Anonymous.ki.dwFlags = if i == 1 { KEYEVENTF_KEYUP } else { 0 };
    }
    unsafe { SendInput(2, inputs.as_ptr(), std::mem::size_of::<INPUT>() as i32) == 2 }
}

unsafe extern "system" fn hook_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && (wparam as u32 == WM_KEYDOWN || wparam as u32 == WM_SYSKEYDOWN) && ENABLED.load(Ordering::Relaxed) {
        let key = (*(lparam as *const KBDLLHOOKSTRUCT)).vkCode as u16;
        let direction = match key {
            VK_LEFT => Some(0),
            VK_RIGHT => Some(1),
            VK_UP => Some(2),
            VK_DOWN => Some(3),
            _ => None,
        };
        if let Some(direction) = direction {
            let win = key_down(VK_LWIN) || key_down(VK_RWIN);
            let other = key_down(VK_CONTROL) || key_down(VK_MENU) || key_down(VK_SHIFT);
            if win && !other && !STAND_DOWN.load(Ordering::Relaxed) {
                let target = GetForegroundWindow();
                // Only take the key when the dummy tap went through: otherwise Windows would see a bare Win
                // press and open the Start menu, so the key is better left to Windows.
                if is_snappable(target) && dummy_key_tap() {
                    PostMessageW(MAIN_WINDOW.load(Ordering::Relaxed) as _, WM_APP_ARROW, direction, target as LPARAM);
                    return 1;
                }
            }
        }
    }
    CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
}
