//! The connected monitors and the questions asked about them.
use super::win::{from_wide, to_pixel_rect, EMPTY_RECT};
use crate::model::settings::monitor_config_key;
use crate::model::{Direction, MonitorInfo};
use windows_sys::core::BOOL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, MonitorFromPoint, MonitorFromWindow, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW,
    MONITOR_DEFAULTTONULL,
};
use windows_sys::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};

#[derive(Default)]
pub struct Monitors {
    pub list: Vec<MonitorInfo>,
    /// Identifies this arrangement of monitors in the settings.
    pub key: String,
}

fn info_of(monitor: HMONITOR) -> Option<MonitorInfo> {
    let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO) } == 0 {
        return None;
    }
    Some(MonitorInfo {
        id: from_wide(&info.szDevice),
        bounds: to_pixel_rect(&info.monitorInfo.rcMonitor),
        work_area: to_pixel_rect(&info.monitorInfo.rcWork),
    })
}

unsafe extern "system" fn collect(monitor: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
    let list = &mut *(data as *mut Vec<MonitorInfo>);
    if let Some(info) = info_of(monitor) {
        if info.work_area.w > 0 && info.work_area.h > 0 {
            list.push(info);
        }
    }
    1
}

impl Monitors {
    pub fn refresh(&mut self) {
        let mut list: Vec<MonitorInfo> = Vec::new();
        unsafe { EnumDisplayMonitors(std::ptr::null_mut(), std::ptr::null(), Some(collect), &mut list as *mut _ as LPARAM) };
        list.sort_by(|a, b| a.id.cmp(&b.id));
        self.key = monitor_config_key(&list);
        self.list = list;
    }

    pub fn from_point(&self, x: i32, y: i32) -> Option<&MonitorInfo> {
        self.list.iter().find(|m| m.bounds.contains(x, y))
    }

    pub fn from_window(&self, hwnd: HWND) -> Option<&MonitorInfo> {
        let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) };
        if monitor.is_null() {
            return None;
        }
        let id = info_of(monitor)?.id;
        self.list.iter().find(|m| m.id == id)
    }

    /// The monitor as it is now, or None when it has been disconnected.
    pub fn current(&self, id: &str) -> Option<&MonitorInfo> {
        self.list.iter().find(|m| m.id == id)
    }

    /// The closest monitor lying in `dir` that lines up with `from`.
    pub fn adjacent(&self, from: &MonitorInfo, dir: Direction) -> Option<&MonitorInfo> {
        let f = from.bounds;
        let mut best: Option<(&MonitorInfo, i32)> = None;
        for m in &self.list {
            if m.id == from.id {
                continue;
            }
            let b = m.bounds;
            let dist = match dir {
                Direction::Right => b.x - f.right(),
                Direction::Left => f.x - b.right(),
                Direction::Down => b.y - f.bottom(),
                Direction::Up => f.y - b.bottom(),
            };
            let overlap = match dir {
                Direction::Left | Direction::Right => f.bottom().min(b.bottom()) - f.y.max(b.y),
                _ => f.right().min(b.right()) - f.x.max(b.x),
            };
            if dist >= 0 && overlap > 0 && best.map_or(true, |(_, d)| dist < d) {
                best = Some((m, dist));
            }
        }
        best.map(|(m, _)| m)
    }
}

/// Display scale of a monitor: 1.0 at 96 DPI.
pub fn scale_of(m: &MonitorInfo) -> f64 {
    let centre = POINT { x: m.bounds.x + m.bounds.w / 2, y: m.bounds.y + m.bounds.h / 2 };
    let monitor = unsafe { MonitorFromPoint(centre, MONITOR_DEFAULTTONULL) };
    let (mut dx, mut dy) = (96u32, 96u32);
    if monitor.is_null() || unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy) } != 0 {
        return 1.0;
    }
    dx as f64 / 96.0
}

/// Whether a window with no caption covers its whole monitor (a game or a video player in full screen).
pub fn covers_monitor(hwnd: HWND, rect: &RECT) -> bool {
    let monitor = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONULL) };
    if monitor.is_null() {
        return false;
    }
    let Some(info) = info_of(monitor) else { return false };
    let b = info.bounds;
    // A few pixels of slack: some borderless windows overhang the monitor slightly.
    const SLACK: i32 = 2;
    rect.left <= b.x + SLACK && rect.top <= b.y + SLACK && rect.right >= b.right() - SLACK && rect.bottom >= b.bottom() - SLACK
}

#[allow(dead_code)]
const _: RECT = EMPTY_RECT;
