//! App memory: remembers the zone each app was snapped into and puts its window back there when it opens.
//!
//! An opening window is not placed at once: programs often set their own position just after showing, and at
//! logon they can be slow to respond. It is placed as soon as it is ready, then checked twice more.
use super::mover::{is_app_window, is_snappable, owner_of};
use super::state::App;
use super::win::{from_wide, responds};
use crate::model::app_memory::{app_key, resolve, AppPlacement};
use crate::model::{MonitorInfo, RectD};
use std::collections::HashMap;
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows_sys::core::{BOOL, GUID, HRESULT};
use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, PROPERTYKEY};
use windows_sys::Win32::System::Com::StructuredStorage::{PropVariantClear, PROPVARIANT};
use windows_sys::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION};
use windows_sys::Win32::System::Variant::VT_LPWSTR;
use windows_sys::Win32::UI::Shell::PropertiesSystem::SHGetPropertyStoreForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, IsWindow, IsZoomed, KillTimer, SetTimer};

pub const RESTORE_TIMER: usize = 3;
const TICK_MS: u32 = 100;
const FIRST_TRY: Duration = Duration::from_millis(200);
/// After placing, when to look whether the program has moved itself away again.
const CHECKS: [Duration; 2] = [Duration::from_millis(1000), Duration::from_millis(3000)];
/// A window that has not become ready by then is left alone.
const GIVE_UP: Duration = Duration::from_secs(30);

struct Pending {
    hwnd: HWND,
    owner: (u32, u32),
    since: Instant,
    next: Instant,
    /// Where it was put, and how many checks have been made since.
    placed: Option<(RectD, String, usize)>,
}

#[derive(Default)]
pub struct Restorer {
    /// Handles of `pending` as they were when the current tick began, while the list itself is being worked through.
    opening: Vec<HWND>,
    pending: Vec<Pending>,
    /// App key → the window that holds the app's remembered zone. Further windows of the app open where they like.
    holders: HashMap<String, (usize, (u32, u32))>,
    /// Windows that were already open, elsewhere, when ZoneSnap started.
    left_alone: HashMap<usize, (u32, u32)>,
}

impl Restorer {
    fn holder(&self, key: &str) -> Option<HWND> {
        let &(h, owner) = self.holders.get(key)?;
        (unsafe { IsWindow(h as HWND) } != 0 && owner_of(h as HWND) == owner).then_some(h as HWND)
    }

    /// The user has taken hold of the window: stop arranging it.
    pub fn cancel(&mut self, hwnd: HWND) {
        self.pending.retain(|p| p.hwnd != hwnd);
    }
}

const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };
const IID_PROPERTY_STORE: GUID = GUID::from_u128(0x886D8EEB_8CF2_4446_8D02_CDBA1DBDCF99);

/// The app id a window carries. Store apps all share one host program and can only be told apart by this.
fn app_user_model_id(hwnd: HWND) -> Option<String> {
    unsafe {
        let mut store: *mut c_void = std::ptr::null_mut();
        if SHGetPropertyStoreForWindow(hwnd, &IID_PROPERTY_STORE, &mut store) < 0 || store.is_null() {
            return None;
        }
        // IPropertyStore's method table: IUnknown 0..=2 (Release is 2), GetCount, GetAt, GetValue.
        let table = *(store as *const *const *const c_void);
        let get_value: unsafe extern "system" fn(*mut c_void, *const PROPERTYKEY, *mut PROPVARIANT) -> HRESULT = std::mem::transmute(*table.add(5));
        let release: unsafe extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*table.add(2));
        let mut value: PROPVARIANT = std::mem::zeroed();
        let mut id = None;
        if get_value(store, &PKEY_APP_USER_MODEL_ID, &mut value) >= 0 {
            let text = value.Anonymous.Anonymous.Anonymous.pwszVal;
            if value.Anonymous.Anonymous.vt == VT_LPWSTR && !text.is_null() {
                let len = (0..).take_while(|&i| *text.add(i) != 0).count();
                id = Some(String::from_utf16_lossy(std::slice::from_raw_parts(text, len))).filter(|s| !s.is_empty());
            }
            PropVariantClear(&mut value);
        }
        release(store);
        id
    }
}

fn key_of(hwnd: HWND) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, owner_of(hwnd).0);
        if process.is_null() {
            return None;
        }
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len) != 0;
        CloseHandle(process);
        ok
    };
    if !ok {
        return None;
    }
    let path = from_wide(&buf);
    if path.to_ascii_lowercase().ends_with(r"\applicationframehost.exe") {
        return app_user_model_id(hwnd).map(|id| format!("app:{}", id.to_lowercase()));
    }
    Some(app_key(&path))
}

unsafe extern "system" fn collect(hwnd: HWND, data: LPARAM) -> BOOL {
    (*(data as *mut Vec<HWND>)).push(hwnd);
    1
}

fn app_windows() -> Vec<HWND> {
    let mut all: Vec<HWND> = Vec::new();
    unsafe { EnumWindows(Some(collect), &mut all as *mut _ as LPARAM) };
    all.retain(|&h| is_app_window(h));
    all
}

impl App {
    /// Every snap goes through here, so that it is remembered.
    pub fn snap_to(&mut self, hwnd: HWND, monitor: &MonitorInfo, zone: RectD) {
        self.restorer.cancel(hwnd);
        if !self.mover.snap(hwnd, zone.to_pixels(monitor.work_area)) || !self.settings.restore_apps {
            return;
        }
        let Some(key) = key_of(hwnd) else { return };
        self.restorer.holders.insert(key.clone(), (hwnd as usize, owner_of(hwnd)));
        let placement = AppPlacement { monitor: monitor.id.clone(), zone, original_size: self.mover.original_size(hwnd) };
        let config = self.monitors.key.clone();
        if self.settings.remember_app(&config, &key, placement) {
            self.save();
        }
    }

    /// The window was dragged out of its zone.
    pub fn left_zone(&mut self, hwnd: HWND) {
        let Some(key) = key_of(hwnd) else { return };
        if self.restorer.holder(&key) != Some(hwnd) {
            return;
        }
        self.restorer.holders.remove(&key);
        let config = self.monitors.key.clone();
        if self.settings.forget_app(&config, &key) {
            self.save();
        }
    }

    /// Looks at the windows already open. At logon they are treated like windows that open now; otherwise only
    /// those still sitting in their remembered zone are taken over again, and the rest are left where they are.
    pub fn adopt_open_windows(&mut self, at_logon: bool) {
        for hwnd in app_windows() {
            if at_logon {
                self.window_opened(hwnd);
                continue;
            }
            if !is_snappable(hwnd) {
                continue;
            }
            match self.remembered(hwnd) {
                Some((key, monitor, zone, size)) if self.mover.sits_in(hwnd, zone.to_pixels(monitor.work_area)) => {
                    if self.settings.restore_apps && !self.off() && self.restorer.holder(&key).is_none() && responds(hwnd) {
                        self.place(hwnd, key, &monitor, zone, size);
                    }
                }
                _ => {
                    self.restorer.left_alone.insert(hwnd as usize, owner_of(hwnd));
                }
            }
        }
    }

    /// A window was shown, uncloaked or restored from the taskbar.
    pub fn window_opened(&mut self, hwnd: HWND) {
        if self.off() || !self.settings.restore_apps || !is_app_window(hwnd) || self.restorer.pending.iter().any(|p| p.hwnd == hwnd) {
            return;
        }
        let owner = owner_of(hwnd);
        if self.restorer.left_alone.get(&(hwnd as usize)) == Some(&owner) {
            return;
        }
        let now = Instant::now();
        self.restorer.pending.push(Pending { hwnd, owner, since: now, next: now + FIRST_TRY, placed: None });
        unsafe { SetTimer(self.main, RESTORE_TIMER, TICK_MS, None) };
    }

    /// The app's key and where its window belongs right now, if it is remembered for the connected monitors.
    fn remembered(&self, hwnd: HWND) -> Option<(String, MonitorInfo, RectD, Option<(i32, i32)>)> {
        let key = key_of(hwnd)?;
        let placement = self.settings.app_placement(&self.monitors.key, &key)?;
        let monitor = self.monitors.current(&placement.monitor)?.clone();
        let zone = resolve(&self.layout_for(&monitor.id).zones, placement.zone)?;
        Some((key, monitor, zone, placement.original_size))
    }

    fn place(&mut self, hwnd: HWND, key: String, monitor: &MonitorInfo, zone: RectD, original_size: Option<(i32, i32)>) -> bool {
        if !self.mover.snap(hwnd, zone.to_pixels(monitor.work_area)) {
            return false;
        }
        if let Some(size) = original_size {
            self.mover.set_original_size(hwnd, size);
        }
        self.restorer.holders.insert(key, (hwnd as usize, owner_of(hwnd)));
        true
    }

    pub fn restore_tick(&mut self) {
        let now = Instant::now();
        if self.off() {
            self.restorer.pending.clear();
        }
        self.restorer.opening = self.restorer.pending.iter().filter(|p| p.placed.is_none()).map(|p| p.hwnd).collect();
        for mut p in std::mem::take(&mut self.restorer.pending) {
            if p.next > now || self.advance(&mut p, now) {
                self.restorer.pending.push(p);
            }
        }
        if self.restorer.pending.is_empty() {
            unsafe { KillTimer(self.main, RESTORE_TIMER) };
        }
    }

    /// One step for a waiting window. Returns whether it needs another.
    fn advance(&mut self, p: &mut Pending, now: Instant) -> bool {
        if unsafe { IsWindow(p.hwnd) } == 0 || owner_of(p.hwnd) != p.owner || now - p.since > GIVE_UP {
            return false;
        }
        p.next = now + Duration::from_millis(500);

        if let Some((zone, monitor_id, checks)) = p.placed.as_mut() {
            let Some(monitor) = self.monitors.current(monitor_id).cloned() else { return false };
            // Maximized or minimized since: that is what the user, or the program, wants now.
            if !is_snappable(p.hwnd) || unsafe { IsZoomed(p.hwnd) } != 0 {
                return false;
            }
            let target = zone.to_pixels(monitor.work_area);
            if !self.mover.sits_in(p.hwnd, target) && responds(p.hwnd) {
                self.mover.snap(p.hwnd, target);
            }
            *checks += 1;
            if let Some(&delay) = CHECKS.get(*checks) {
                p.next = now + delay;
                return true;
            }
            return false;
        }

        if !is_app_window(p.hwnd) {
            return false;
        }
        // Not ready: minimized or still being built. If it is restored later, that is a new event.
        if !is_snappable(p.hwnd) || !responds(p.hwnd) {
            return true;
        }
        self.monitors.refresh();
        let Some((key, monitor, zone, size)) = self.remembered(p.hwnd) else { return false };
        if self.restorer.holder(&key).is_some() {
            return false;
        }
        // Only the app's first window: not a second one opened next to a window that is already there.
        let another = app_windows()
            .into_iter()
            .any(|h| !self.restorer.opening.contains(&h) && key_of(h).as_ref() == Some(&key));
        if another {
            return false;
        }
        if !self.place(p.hwnd, key, &monitor, zone, size) {
            return false;
        }
        p.placed = Some((zone, monitor.id, 0));
        p.next = now + CHECKS[0];
        true
    }
}
