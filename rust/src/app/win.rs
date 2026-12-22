//! Small helpers shared by everything that talks to Windows.
use crate::model::PixelRect;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
use windows_sys::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetWindowLongPtrW, GetWindowRect, GWL_EXSTYLE, GWL_STYLE};

/// A NUL-terminated UTF-16 copy of `s`, for the W functions.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn from_wide(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..len])
}

pub fn to_pixel_rect(r: &RECT) -> PixelRect {
    PixelRect::new(r.left, r.top, r.right - r.left, r.bottom - r.top)
}

pub const EMPTY_RECT: RECT = RECT { left: 0, top: 0, right: 0, bottom: 0 };

pub fn window_rect(hwnd: HWND) -> Option<RECT> {
    let mut r = EMPTY_RECT;
    (unsafe { GetWindowRect(hwnd, &mut r) } != 0).then_some(r)
}

pub fn cursor_pos() -> Option<(i32, i32)> {
    let mut p = POINT { x: 0, y: 0 };
    (unsafe { GetCursorPos(&mut p) } != 0).then_some((p.x, p.y))
}

pub fn key_down(vk: u16) -> bool {
    (unsafe { GetAsyncKeyState(vk as i32) } as u16 & 0x8000) != 0
}

pub fn style(hwnd: HWND) -> isize {
    unsafe { GetWindowLongPtrW(hwnd, GWL_STYLE) }
}

pub fn ex_style(hwnd: HWND) -> isize {
    unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) }
}

/// Reads a DWM attribute that is a plain value (an int or a RECT). None when DWM refuses.
pub fn dwm_get<T: Copy>(hwnd: HWND, attribute: u32, zero: T) -> Option<T> {
    let mut value = zero;
    let hr = unsafe { DwmGetWindowAttribute(hwnd, attribute, &mut value as *mut T as *mut c_void, std::mem::size_of::<T>() as u32) };
    (hr == 0).then_some(value)
}

/// Packs a screen point into an LPARAM the way mouse messages carry it.
pub fn point_lparam(x: i32, y: i32) -> isize {
    (((y as u32 & 0xFFFF) << 16) | (x as u32 & 0xFFFF)) as isize
}

pub fn hwnd_text(hwnd: HWND) -> String {
    format!("0x{:X}", hwnd as usize)
}

/// Whether the window's program answers messages promptly. Moving one that does not would block ZoneSnap too.
pub fn responds(hwnd: HWND) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageTimeoutW, SMTO_ABORTIFHUNG, WM_NULL};
    let mut answer = 0usize;
    unsafe { SendMessageTimeoutW(hwnd, WM_NULL, 0, 0, SMTO_ABORTIFHUNG, 50, &mut answer) != 0 }
}

/// Whether the button that drags windows is held (the right one when the user has swapped the buttons).
pub fn drag_button_down() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_LBUTTON, VK_RBUTTON};
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
    key_down(if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON })
}
