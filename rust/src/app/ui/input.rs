//! A single-line text field: a standard edit control (so typing, the IME and the clipboard just work) inside
//! a small borderless popup of its own. The editor is a per-pixel-alpha window, which cannot show child
//! controls, so the field floats above it; the frame around the text is drawn by the owner.
//!
//! Everything here sends window messages, so none of it may be called while the owner's state is borrowed.
use crate::app::win::{from_wide, wide};
use std::sync::Once;
use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateFontW, CreateSolidBrush, DeleteObject, FillRect, GetDC, GetTextMetricsW, ReleaseDC, SelectObject, SetBkColor, SetTextColor,
    HBRUSH, HDC, HFONT, HGDIOBJ, TEXTMETRICW,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETSEL};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetFocus, SetFocus, VK_ESCAPE, VK_RETURN, VK_TAB};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ZoneSnapInput";

/// Posted to the owner when Enter, Esc or Tab is pressed in a field: wParam = field id, lParam = virtual key.
pub const WM_APP_INPUT_KEY: u32 = WM_APP + 20;
/// Posted to the owner when a field gains or loses the keyboard focus: wParam = field id.
pub const WM_APP_INPUT_FOCUS: u32 = WM_APP + 21;

struct HostData {
    owner: HWND,
    id: usize,
    brush: HBRUSH,
    back: COLORREF,
    fore: COLORREF,
    edit_proc: WNDPROC,
}

fn colorref(argb: u32) -> COLORREF {
    ((argb & 0xFF) << 16) | (argb & 0xFF00) | ((argb >> 16) & 0xFF)
}

unsafe fn data_of<'a>(hwnd: HWND) -> Option<&'a HostData> {
    (GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const HostData).as_ref()
}

unsafe extern "system" fn host_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(d) = data_of(hwnd) else { return DefWindowProcW(hwnd, msg, wparam, lparam) };
    match msg {
        WM_CTLCOLOREDIT => {
            SetTextColor(wparam as HDC, d.fore);
            SetBkColor(wparam as HDC, d.back);
            d.brush as LRESULT
        }
        WM_ERASEBKGND => {
            let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            GetClientRect(hwnd, &mut r);
            FillRect(wparam as HDC, &r, d.brush);
            1
        }
        WM_SETFOCUS => {
            SetFocus(GetWindow(hwnd, GW_CHILD));
            0
        }
        WM_CLOSE => {
            // Alt+F4 in a field closes the window it belongs to, not just the field.
            PostMessageW(d.owner, WM_CLOSE, 0, 0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn edit_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let Some(d) = data_of(hwnd) else { return DefWindowProcW(hwnd, msg, wparam, lparam) };
    match msg {
        WM_KEYDOWN if [VK_RETURN, VK_ESCAPE, VK_TAB].contains(&(wparam as u16)) => {
            PostMessageW(d.owner, WM_APP_INPUT_KEY, d.id, wparam as LPARAM);
            return 0;
        }
        // The characters those keys produce would only make the control beep.
        WM_CHAR if matches!(wparam, 0x09 | 0x0D | 0x1B) => return 0,
        WM_SETFOCUS | WM_KILLFOCUS => {
            PostMessageW(d.owner, WM_APP_INPUT_FOCUS, d.id, 0);
        }
        _ => {}
    }
    CallWindowProcW(d.edit_proc, hwnd, msg, wparam, lparam)
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let name = wide(CLASS);
        let class = WNDCLASSW {
            lpfnWndProc: Some(host_proc),
            hInstance: unsafe { GetModuleHandleW(std::ptr::null()) },
            hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_IBEAM) },
            lpszClassName: name.as_ptr(),
            ..unsafe { std::mem::zeroed() }
        };
        unsafe { RegisterClassW(&class) };
    });
}

/// Where the text goes inside a frame: `pad` in from the sides, one line high, centred vertically.
pub fn text_rect(frame: (i32, i32, i32, i32), pad: i32, line: i32) -> (i32, i32, i32, i32) {
    let (x, y, w, h) = frame;
    let line = line.min(h).max(1);
    (x + pad, y + (h - line) / 2, (w - pad * 2).max(1), line)
}

/// A copy of a field's window handles, for use after the owner's state has been released.
#[derive(Clone, Copy)]
pub struct InputRef {
    host: HWND,
    edit: HWND,
    line: i32,
    pad: i32,
}

impl InputRef {
    pub fn text(&self) -> String {
        let len = unsafe { GetWindowTextLengthW(self.edit) }.max(0) as usize;
        let mut buf = vec![0u16; len + 1];
        unsafe { GetWindowTextW(self.edit, buf.as_mut_ptr(), buf.len() as i32) };
        from_wide(&buf)
    }

    pub fn set_text(&self, text: &str) {
        unsafe { SetWindowTextW(self.edit, wide(text).as_ptr()) };
    }

    pub fn show(&self) {
        unsafe { ShowWindow(self.host, SW_SHOWNOACTIVATE) };
    }

    pub fn focus(&self, select_all: bool) {
        unsafe {
            SetFocus(self.edit);
            if select_all {
                SendMessageW(self.edit, EM_SETSEL, 0, -1);
            }
        }
    }

    pub fn has_focus(&self) -> bool {
        unsafe { GetFocus() == self.edit }
    }

    /// Moves the field into a frame given in screen pixels.
    pub fn place(&self, frame: (i32, i32, i32, i32)) {
        let (x, y, w, h) = text_rect(frame, self.pad, self.line);
        unsafe {
            SetWindowPos(self.host, std::ptr::null_mut(), x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            SetWindowPos(self.edit, std::ptr::null_mut(), 0, 0, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
        }
    }
}

pub struct TextInput {
    handle: InputRef,
    font: HFONT,
    data: *mut HostData,
}

pub struct Style {
    /// Space between the frame's side and the text, in pixels.
    pub pad: i32,
    /// Font size in pixels.
    pub font_px: i32,
    pub right_aligned: bool,
    pub back: u32,
    pub fore: u32,
}

impl TextInput {
    /// Creates the field (hidden) inside `frame`, given in screen pixels. `owner` receives WM_APP_INPUT_KEY and
    /// WM_APP_INPUT_FOCUS carrying `id`.
    pub fn create(owner: HWND, id: usize, frame: (i32, i32, i32, i32), style: &Style, text: &str) -> Option<TextInput> {
        register_class();
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let font = CreateFontW(-style.font_px.max(1), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 5, 0, wide("Segoe UI").as_ptr());
            if font.is_null() {
                return None;
            }
            let mut metrics: TEXTMETRICW = std::mem::zeroed();
            let screen = GetDC(std::ptr::null_mut());
            let previous = SelectObject(screen, font as HGDIOBJ);
            let measured = GetTextMetricsW(screen, &mut metrics) != 0;
            SelectObject(screen, previous);
            ReleaseDC(std::ptr::null_mut(), screen);
            let line = if measured { metrics.tmHeight } else { style.font_px * 4 / 3 };

            let back = colorref(style.back);
            let brush = CreateSolidBrush(back);
            let (x, y, w, h) = text_rect(frame, style.pad, line);
            let host = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
                wide(CLASS).as_ptr(),
                wide("").as_ptr(),
                WS_POPUP | WS_CLIPCHILDREN,
                x,
                y,
                w,
                h,
                owner,
                std::ptr::null_mut(),
                instance,
                std::ptr::null(),
            );
            let edit = if host.is_null() {
                std::ptr::null_mut()
            } else {
                let align = if style.right_aligned { ES_RIGHT } else { ES_LEFT };
                CreateWindowExW(
                    0,
                    wide("EDIT").as_ptr(),
                    wide(text).as_ptr(),
                    WS_CHILD | WS_VISIBLE | (ES_AUTOHSCROLL | align) as u32,
                    0,
                    0,
                    w,
                    h,
                    host,
                    std::ptr::null_mut(),
                    instance,
                    std::ptr::null(),
                )
            };
            if edit.is_null() {
                if !host.is_null() {
                    DestroyWindow(host);
                }
                DeleteObject(font as HGDIOBJ);
                DeleteObject(brush as HGDIOBJ);
                return None;
            }

            SendMessageW(edit, WM_SETFONT, font as WPARAM, 1);
            SendMessageW(edit, EM_SETMARGINS, (EC_LEFTMARGIN | EC_RIGHTMARGIN) as WPARAM, 0);
            SendMessageW(edit, EM_SETLIMITTEXT, 100, 0);
            let data = Box::into_raw(Box::new(HostData { owner, id, brush, back, fore: colorref(style.fore), edit_proc: None }));
            (*data).edit_proc = std::mem::transmute::<isize, WNDPROC>(GetWindowLongPtrW(edit, GWLP_WNDPROC));
            SetWindowLongPtrW(host, GWLP_USERDATA, data as isize);
            SetWindowLongPtrW(edit, GWLP_USERDATA, data as isize);
            SetWindowLongPtrW(edit, GWLP_WNDPROC, edit_proc as *const () as isize);
            Some(TextInput { handle: InputRef { host, edit, line, pad: style.pad }, font, data })
        }
    }

    pub fn handle(&self) -> InputRef {
        self.handle
    }
}

impl Drop for TextInput {
    fn drop(&mut self) {
        unsafe {
            // The owner may already have taken the popup down with itself.
            if IsWindow(self.handle.host) != 0 {
                // Hand the control back to its own procedure, so nothing of ours runs (or reads the data freed
                // below) while it is torn down.
                if let Some(original) = (*self.data).edit_proc {
                    SetWindowLongPtrW(self.handle.edit, GWLP_WNDPROC, original as usize as isize);
                }
                SetWindowLongPtrW(self.handle.host, GWLP_USERDATA, 0);
                DestroyWindow(self.handle.host);
            }
            let data = Box::from_raw(self.data);
            DeleteObject(self.font as HGDIOBJ);
            DeleteObject(data.brush as HGDIOBJ);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_sits_centred_in_its_frame() {
        assert_eq!(text_rect((100, 50, 180, 32), 8, 19), (108, 56, 164, 19));
        // A line taller than the frame is cut to it rather than spilling out.
        assert_eq!(text_rect((0, 0, 40, 10), 8, 19), (8, 0, 24, 10));
    }

    #[test]
    fn colours_are_reordered_for_gdi() {
        assert_eq!(colorref(0xFF112233), 0x00332211);
    }
}
