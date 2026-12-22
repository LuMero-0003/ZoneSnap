#![windows_subsystem = "windows"]
//! ZoneSnap: divide each monitor into zones and snap windows into them.
mod app;
use zonesnap::model;

use app::state::{self, with_app, App, DRAG_TIMER};
use app::win::wide;
use app::{arrows, autostart, gfx, hotkeys, log, overlay, restore, shortcut, tray, ui, update};
use model::{store, Direction};
use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows_sys::Win32::System::Threading::CreateMutexW;
use windows_sys::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const MAIN_CLASS: &str = "ZoneSnapMain";

thread_local! {
    static TASKBAR_CREATED: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Lets the tray menu follow the system's dark mode. Uses an undocumented uxtheme export (ordinal 135,
/// SetPreferredAppMode) that Windows' own programs use; when it is missing the menu simply stays light.
fn allow_dark_menus() {
    unsafe {
        let uxtheme = LoadLibraryW(wide("uxtheme.dll").as_ptr());
        if uxtheme.is_null() {
            return;
        }
        if let Some(f) = GetProcAddress(uxtheme, 135 as *const u8) {
            let set_preferred_app_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
            set_preferred_app_mode(1); // AllowDark
        }
    }
}

unsafe extern "system" fn on_win_event(_: HWINEVENTHOOK, event: u32, hwnd: HWND, id_object: i32, _: i32, _: u32, _: u32) {
    if id_object != 0 {
        return; // not the window itself
    }
    with_app(|app| match event {
        EVENT_SYSTEM_MOVESIZESTART => app.move_size_start(hwnd),
        EVENT_SYSTEM_MOVESIZEEND => app.move_size_end(hwnd),
        EVENT_OBJECT_SHOW | EVENT_OBJECT_UNCLOAKED | EVENT_SYSTEM_MINIMIZEEND => app.window_opened(hwnd),
        _ => {}
    });
}

fn restart_into_update(hwnd: HWND) {
    match update::relaunch() {
        Ok(()) => unsafe { PostQuitMessage(0) },
        Err(e) => {
            log::write(&format!("update: the new version could not be started: {e}"));
            tray::balloon(hwnd, "새 버전을 시작하지 못했습니다. ZoneSnap을 직접 다시 실행해 주세요.");
        }
    }
}

fn update_finished(hwnd: HWND) {
    let Some((manual, outcome)) = update::take_result() else { return };
    match outcome {
        update::Outcome::UpToDate if manual => tray::balloon(hwnd, &format!("최신 버전입니다 (v{}).", update::VERSION)),
        update::Outcome::UpToDate => {}
        // An unattended check that fails is only logged: it will be tried again.
        update::Outcome::Failed(message) if manual => tray::balloon(hwnd, &message),
        update::Outcome::Failed(_) => {}
        update::Outcome::Installed(_) if manual => restart_into_update(hwnd),
        update::Outcome::Installed(tag) => {
            tray::balloon(hwnd, &format!("ZoneSnap {tag} 업데이트를 설치했습니다. 다음 실행부터 적용되며, 트레이 메뉴에서 바로 다시 시작할 수 있습니다."))
        }
    }
}

/// Only one ZoneSnap runs at a time. After an update the previous one may still be closing: give it a moment.
fn single_instance(wait: bool) -> bool {
    for _ in 0..if wait { 50 } else { 1 } {
        unsafe {
            let mutex = CreateMutexW(std::ptr::null(), 1, wide("ZoneSnap.SingleInstance").as_ptr());
            if GetLastError() != ERROR_ALREADY_EXISTS {
                return true; // kept for the life of the process
            }
            if !mutex.is_null() {
                CloseHandle(mutex);
            }
        }
        if wait {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    false
}

fn tray_command(hwnd: HWND) {
    let Some(data) = with_app(|app| tray::MenuData::collect(app)) else { return };
    // The menu runs its own message loop; the program state is free while it is open.
    let command = tray::show_menu(hwnd, &data);
    match command {
        0 => {}
        tray::CMD_EXIT => unsafe { PostQuitMessage(0) },
        tray::CMD_PAUSE => {
            with_app(|app| {
                app.settings.paused = !app.settings.paused;
                app.publish_stand_down();
                app.save();
                tray::refresh(hwnd, app.settings.paused, false);
            });
        }
        tray::CMD_AUTOSTART => {
            if let Err(code) = autostart::set(!autostart::is_enabled()) {
                log::write(&format!("changing the startup entry failed (error {code})"));
                tray::balloon(hwnd, "Windows 시작 시 실행 설정을 바꾸지 못했습니다.");
            }
        }
        tray::CMD_SETTINGS => ui::settings::open(),
        tray::CMD_UPDATE if data.update_pending => restart_into_update(hwnd),
        tray::CMD_UPDATE => {
            if update::start(hwnd as isize, true) {
                tray::balloon(hwnd, "업데이트를 확인하는 중입니다…");
            }
        }
        tray::CMD_RESTORE_APPS => {
            with_app(|app| {
                app.settings.restore_apps = !app.settings.restore_apps;
                app.save();
            });
        }
        tray::CMD_AUTO_UPDATE => {
            with_app(|app| {
                app.settings.auto_update = !app.settings.auto_update;
                app.save();
            });
        }
        c if (tray::CMD_EDIT_BASE..tray::CMD_LAYOUT_BASE).contains(&c) => {
            // The menu named the monitor by its place in the list; the editor wants the monitor itself.
            let monitor = with_app(|app| app.monitors.list.get(c - tray::CMD_EDIT_BASE).map(|m| m.id.clone())).flatten();
            ui::editor::open(monitor);
        }
        c if c >= tray::CMD_LAYOUT_BASE => {
            let (monitor, layout) = ((c - tray::CMD_LAYOUT_BASE) / tray::LAYOUTS_PER_MONITOR, (c - tray::CMD_LAYOUT_BASE) % tray::LAYOUTS_PER_MONITOR);
            with_app(|app| {
                let ids = app.monitors.list.get(monitor).map(|m| m.id.clone()).zip(app.settings.layouts.get(layout).map(|l| l.id.clone()));
                if let Some((monitor_id, layout_id)) = ids {
                    app.set_layout(&monitor_id, &layout_id);
                }
            });
        }
        _ => {}
    }
}

unsafe extern "system" fn main_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER if wparam == DRAG_TIMER => {
            with_app(|app| app.drag_tick());
            0
        }
        WM_TIMER if wparam == restore::RESTORE_TIMER => {
            with_app(|app| app.restore_tick());
            0
        }
        WM_TIMER if wparam == update::UPDATE_TIMER => {
            SetTimer(hwnd, update::UPDATE_TIMER, update::CHECK_INTERVAL_MS, None);
            let wanted = with_app(|app| app.settings.auto_update).unwrap_or(false);
            if wanted && !update::restart_pending() {
                update::start(hwnd as isize, false);
            }
            0
        }
        update::WM_APP_UPDATE => {
            update_finished(hwnd);
            0
        }
        WM_HOTKEY => {
            let id = wparam as i32;
            if (hotkeys::ID_ZONE_BASE + 1..=hotkeys::ID_ZONE_BASE + 9).contains(&id) {
                with_app(|app| app.send_active_to_zone((id - hotkeys::ID_ZONE_BASE - 1) as usize));
            } else if id == hotkeys::ID_EDITOR {
                ui::editor::open(None);
            } else if id == hotkeys::ID_PICKER {
                ui::picker::toggle();
            }
            0
        }
        ui::editor::WM_APP_EDITOR_CLOSED => {
            // The editor closed at a moment when it could not switch snapping back on itself.
            if !ui::editor::is_open() {
                with_app(|app| {
                    app.suspended = false;
                    app.publish_stand_down();
                });
            }
            0
        }
        arrows::WM_APP_ARROW => {
            let dir = [Direction::Left, Direction::Right, Direction::Up, Direction::Down][wparam.min(3)];
            with_app(|app| app.move_active(dir, lparam as HWND));
            0
        }
        tray::WM_APP_TRAY => {
            match lparam as u32 {
                WM_RBUTTONUP | WM_CONTEXTMENU => tray_command(hwnd),
                WM_LBUTTONDBLCLK => ui::editor::open(None),
                _ => {}
            }
            0
        }
        WM_DISPLAYCHANGE | WM_SETTINGCHANGE => {
            with_app(|app| {
                app.monitors_changed();
                tray::refresh(hwnd, app.settings.paused, false);
            });
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ if msg != 0 && msg == TASKBAR_CREATED.with(|c| c.get()) => {
            // Explorer restarted: the icon is gone and must be added again.
            with_app(|app| tray::refresh(hwnd, app.settings.paused, true));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn main() {
    unsafe {
        let started_with = |arg: &str| std::env::args().any(|a| a == arg);
        // The logon task runs even when starting with Windows has been switched off elsewhere.
        if started_with(autostart::LOGON_ARG) && !autostart::is_enabled() {
            return;
        }
        let at_logon = started_with(autostart::LOGON_ARG) || started_with(autostart::STARTUP_ARG);
        if !single_instance(started_with(update::AFTER_UPDATE_ARG)) {
            return;
        }
        update::clean_up();
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        if !gfx::startup() {
            log::write("GDI+ could not be started; ZoneSnap cannot draw and will exit");
            return;
        }
        allow_dark_menus();

        let instance = GetModuleHandleW(std::ptr::null());
        let class_name = wide(MAIN_CLASS);
        let class = WNDCLASSW { lpfnWndProc: Some(main_proc), hInstance: instance, lpszClassName: class_name.as_ptr(), ..std::mem::zeroed() };
        RegisterClassW(&class);
        overlay::register_class();
        // A hidden top-level window (not a message-only one): it must receive display and settings broadcasts.
        let main = CreateWindowExW(0, class_name.as_ptr(), wide("ZoneSnap").as_ptr(), WS_OVERLAPPED, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), instance, std::ptr::null());
        if main.is_null() {
            log::write("the main window could not be created");
            return;
        }
        TASKBAR_CREATED.with(|c| c.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())));

        let settings_path = log::data_dir().join("settings.json");
        let loaded = store::load(&settings_path, &log::now().0);
        let mut app = App::new(main, loaded.settings, settings_path, loaded.safe_to_save);
        if !app.settings.start_menu_shortcut_created {
            match shortcut::create() {
                Ok(()) => {
                    app.settings.start_menu_shortcut_created = true;
                    app.save();
                }
                Err(e) => log::write(&format!("Start menu shortcut not created: {e}")),
            }
        }
        let failed = app.hotkeys.apply(main, &app.settings.hotkeys);
        app.publish_stand_down();
        arrows::set_enabled(app.settings.hotkeys.override_win_arrows);
        tray::refresh(main, app.settings.paused, true);
        state::install(app);

        if let Some(warning) = loaded.warning {
            log::write(&warning);
            tray::balloon(main, &warning);
        } else if !failed.is_empty() {
            tray::balloon(main, &format!("다른 프로그램이 사용 중이라 등록하지 못한 단축키: {}", failed.join(", ")));
        }

        arrows::start(main as isize);
        SetTimer(main, update::UPDATE_TIMER, update::FIRST_CHECK_MS, None);
        let hook = SetWinEventHook(EVENT_SYSTEM_MOVESIZESTART, EVENT_SYSTEM_MOVESIZEEND, std::ptr::null_mut(), Some(on_win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
        if hook.is_null() {
            log::write("SetWinEventHook failed; drag snapping is unavailable");
        }

        // Windows opening, coming back from another desktop or from the taskbar: one hook per event, because a
        // range would also deliver the very frequent events in between.
        let window_hooks = [EVENT_OBJECT_SHOW, EVENT_OBJECT_UNCLOAKED, EVENT_SYSTEM_MINIMIZEEND]
            .map(|event| SetWinEventHook(event, event, std::ptr::null_mut(), Some(on_win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS));
        if window_hooks.iter().any(|h| h.is_null()) {
            log::write("SetWinEventHook failed; some windows will not be put back into their zones");
        }
        with_app(|app| app.adopt_open_windows(at_logon));
        autostart::bring_up_to_date();

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        if !hook.is_null() {
            UnhookWinEvent(hook);
        }
        for h in window_hooks.into_iter().filter(|h| !h.is_null()) {
            UnhookWinEvent(h);
        }
        arrows::stop();
        if let Some(mut app) = state::take() {
            app.mover.restore_all_corners();
            app.hotkeys.unregister_all(main);
        }
        tray::remove(main);
    }
}
