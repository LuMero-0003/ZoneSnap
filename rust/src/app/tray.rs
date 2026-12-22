//! The notification-area icon and its menu.
use super::autostart::{self, personalize_dword};
use super::icon::tray_icon;
use super::state::App;
use super::win::wide;
use std::cell::Cell;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyIcon, DestroyMenu, GetCursorPos, GetSystemMetrics, PostMessageW, SetForegroundWindow,
    TrackPopupMenu, HICON, HMENU, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, SM_CXSMICON, TPM_BOTTOMALIGN,
    TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_APP, WM_NULL,
};

/// The icon's callback message: lParam carries the mouse message.
pub const WM_APP_TRAY: u32 = WM_APP + 1;

pub const CMD_PAUSE: usize = 100;
pub const CMD_AUTOSTART: usize = 101;
pub const CMD_EXIT: usize = 102;
pub const CMD_SETTINGS: usize = 103;
pub const CMD_UPDATE: usize = 104;
pub const CMD_AUTO_UPDATE: usize = 105;
pub const CMD_RESTORE_APPS: usize = 106;
/// + monitor index.
pub const CMD_EDIT_BASE: usize = 200;
/// + monitor index * LAYOUTS_PER_MONITOR + layout index.
pub const CMD_LAYOUT_BASE: usize = 1000;
pub const LAYOUTS_PER_MONITOR: usize = 500;

thread_local! {
    static CURRENT_ICON: Cell<HICON> = const { Cell::new(std::ptr::null_mut()) };
}

fn copy_text(target: &mut [u16], text: &str) {
    let source = wide(text);
    let n = source.len().min(target.len());
    target[..n].copy_from_slice(&source[..n]);
    target[target.len() - 1] = 0;
}

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    d.hWnd = hwnd;
    d.uID = 1;
    d
}

/// Adds the icon, or refreshes it when it is already there (after pausing, a theme change, or Explorer restarting).
pub fn refresh(hwnd: HWND, paused: bool, add: bool) {
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) };
    let dark_taskbar = personalize_dword("SystemUsesLightTheme", 0) == 0;
    let icon = tray_icon(size, dark_taskbar, paused);

    let mut d = data(hwnd);
    d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    d.uCallbackMessage = WM_APP_TRAY;
    d.hIcon = icon;
    copy_text(&mut d.szTip, if paused { "ZoneSnap (일시 정지)" } else { "ZoneSnap" });
    unsafe {
        if add || Shell_NotifyIconW(NIM_MODIFY, &d) == 0 {
            Shell_NotifyIconW(NIM_ADD, &d);
        }
    }
    let old = CURRENT_ICON.with(|c| c.replace(icon));
    if !old.is_null() {
        unsafe { DestroyIcon(old) };
    }
}

pub fn remove(hwnd: HWND) {
    unsafe { Shell_NotifyIconW(NIM_DELETE, &data(hwnd)) };
    let old = CURRENT_ICON.with(|c| c.replace(std::ptr::null_mut()));
    if !old.is_null() {
        unsafe { DestroyIcon(old) };
    }
}

/// A notification from the tray icon.
pub fn balloon(hwnd: HWND, text: &str) {
    let mut d = data(hwnd);
    d.uFlags = NIF_INFO;
    d.dwInfoFlags = NIIF_INFO;
    copy_text(&mut d.szInfoTitle, "ZoneSnap");
    copy_text(&mut d.szInfo, text);
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
}

/// What the menu needs to know, copied out so the program state is not held while the menu is open.
pub struct MenuData {
    paused: bool,
    autostart: bool,
    /// Label and the id of the layout in use, per monitor.
    monitors: Vec<(String, String)>,
    /// Name and id of every layout.
    layouts: Vec<(String, String)>,
    pub with_editor: bool,
    auto_update: bool,
    restore_apps: bool,
    /// An update is installed and waits for a restart.
    pub update_pending: bool,
}

impl MenuData {
    pub fn collect(app: &App) -> MenuData {
        MenuData {
            paused: app.settings.paused,
            autostart: autostart::is_enabled(),
            monitors: app
                .monitors
                .list
                .iter()
                .enumerate()
                .map(|(i, m)| (format!("모니터 {} ({}×{})", i + 1, m.bounds.w, m.bounds.h), app.layout_for(&m.id).id.clone()))
                .collect(),
            layouts: app.settings.layouts.iter().map(|l| (l.name.clone(), l.id.clone())).collect(),
            with_editor: true,
            auto_update: app.settings.auto_update,
            restore_apps: app.settings.restore_apps,
            update_pending: super::update::restart_pending(),
        }
    }
}

unsafe fn add(menu: HMENU, flags: u32, id: usize, text: &str) {
    AppendMenuW(menu, MF_STRING | flags, id, wide(text).as_ptr());
}

unsafe fn layouts_menu(data: &MenuData, monitor: usize) -> HMENU {
    let menu = CreatePopupMenu();
    for (i, (name, id)) in data.layouts.iter().enumerate().take(LAYOUTS_PER_MONITOR) {
        let checked = if *id == data.monitors[monitor].1 { MF_CHECKED } else { 0 };
        add(menu, checked, CMD_LAYOUT_BASE + monitor * LAYOUTS_PER_MONITOR + i, name);
    }
    menu
}

/// Shows the menu at the cursor and returns the chosen command, or 0.
pub fn show_menu(hwnd: HWND, data: &MenuData) -> usize {
    unsafe {
        let menu = CreatePopupMenu();
        add(menu, MF_GRAYED, 0, if data.paused { "ZoneSnap  ·  일시 정지됨" } else { "ZoneSnap  ·  활성화됨" });
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());

        let single = data.monitors.len() == 1;
        if data.with_editor {
            if single {
                add(menu, 0, CMD_EDIT_BASE, "구역 편집");
            } else {
                // The tray sits on the main monitor, so "the monitor under the cursor" would always be that one: ask instead.
                let edit = CreatePopupMenu();
                for (i, (label, _)) in data.monitors.iter().enumerate() {
                    add(edit, 0, CMD_EDIT_BASE + i, label);
                }
                add(menu, MF_POPUP, edit as usize, "구역 편집");
            }
        }
        if single {
            add(menu, MF_POPUP, layouts_menu(data, 0) as usize, "레이아웃");
        } else if !data.monitors.is_empty() {
            let layouts = CreatePopupMenu();
            for (i, (label, _)) in data.monitors.iter().enumerate() {
                add(layouts, MF_POPUP, layouts_menu(data, i) as usize, label);
            }
            add(menu, MF_POPUP, layouts as usize, "레이아웃");
        }
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        add(menu, if data.paused { MF_CHECKED } else { 0 }, CMD_PAUSE, "일시 정지");
        add(menu, if data.restore_apps { MF_CHECKED } else { 0 }, CMD_RESTORE_APPS, "앱 위치 기억");
        if data.with_editor {
            add(menu, 0, CMD_SETTINGS, "설정…");
        }
        add(menu, if data.autostart { MF_CHECKED } else { 0 }, CMD_AUTOSTART, "Windows 시작 시 실행");
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        add(menu, 0, CMD_UPDATE, if data.update_pending { "다시 시작하여 업데이트 적용" } else { "업데이트 확인" });
        add(menu, if data.auto_update { MF_CHECKED } else { 0 }, CMD_AUTO_UPDATE, "자동 업데이트");
        AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
        add(menu, 0, CMD_EXIT, "종료");

        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        // Needed for the menu to close when the user clicks elsewhere.
        SetForegroundWindow(hwnd);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, p.x, p.y, 0, hwnd, std::ptr::null());
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu); // submenus are destroyed with it
        chosen as usize
    }
}
