//! The see-through window that shows a monitor's zones while a window is being dragged.
use super::gfx::{Align, Canvas, Font, DISPLAY_FONTS};
use super::win::wide;
use crate::model::zone_query;
use crate::model::{MonitorInfo, PixelRect, RectD};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, RegisterClassW, SetWindowPos, ShowWindow, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SW_SHOWNOACTIVATE, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};

const CLASS: &str = "ZoneSnapOverlay";

const ZONE_FILL: u32 = 0x241683D8;
const ZONE_OUTLINE: u32 = 0xFFE1F3FF;
const ZONE_BACKING: u32 = 0xCC102338;
const HIGHLIGHT_FILL: u32 = 0x661683D8;
const HIGHLIGHT_OUTLINE: u32 = 0xFF83D3FF;
const HIGHLIGHT_BACKING: u32 = 0xE6102338;
const PLATE_FILL: u32 = 0xF21B2633;
const PLATE_BORDER: u32 = 0x806F91AB;
const PLATE_TEXT: u32 = 0xFFFFFFFF;
const PLATE_HIGHLIGHT_FILL: u32 = 0xFF0067C0;
const PLATE_HIGHLIGHT_BORDER: u32 = 0xFFB9E6FF;

pub fn register_class() {
    let name = wide(CLASS);
    let class = WNDCLASSW {
        lpfnWndProc: Some(DefWindowProcW),
        hInstance: unsafe { GetModuleHandleW(std::ptr::null()) },
        lpszClassName: name.as_ptr(),
        ..unsafe { std::mem::zeroed() }
    };
    unsafe { RegisterClassW(&class) };
}

pub struct Overlay {
    hwnd: HWND,
    pub monitor_id: String,
    area: PixelRect,
    scale: f32,
    zones: Vec<RectD>,
    pub hit: Vec<usize>,
}

impl Overlay {
    /// Creates the overlay over the monitor's work area, just beneath the window being dragged.
    pub fn show(monitor: &MonitorInfo, scale: f64, zones: &[RectD], dragged: HWND) -> Option<Overlay> {
        let area = monitor.work_area;
        let (class, title) = (wide(CLASS), wide(""));
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                area.x,
                area.y,
                area.w,
                area.h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        if hwnd.is_null() {
            return None;
        }
        let overlay = Overlay { hwnd, monitor_id: monitor.id.clone(), area, scale: scale as f32, zones: zones.to_vec(), hit: Vec::new() };
        if !overlay.render() {
            return None; // dropping it destroys the window
        }
        unsafe {
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            SetWindowPos(hwnd, dragged, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
        Some(overlay)
    }

    pub fn zones(&self) -> &[RectD] {
        &self.zones
    }

    /// Changes which zones are lit. Redraws only when they differ.
    pub fn highlight(&mut self, hit: Vec<usize>) {
        if hit != self.hit {
            self.hit = hit;
            self.render();
        }
    }

    fn render(&self) -> bool {
        let Some(mut canvas) = Canvas::new(self.area.w, self.area.h) else { return false };
        canvas.clear(0);
        draw_zones(&mut canvas, &self.zones, &self.hit, self.scale);
        canvas.present_layered(self.hwnd, self.area.x, self.area.y)
    }
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}

fn inset(z: &RectD, w: f32, h: f32, by: f32) -> (f32, f32, f32, f32) {
    (z.x as f32 * w + by, z.y as f32 * h + by, (z.w as f32 * w - by * 2.0).max(1.0), (z.h as f32 * h - by * 2.0).max(1.0))
}

/// Draws every zone with its number; the highlighted ones are drawn as the single merged area the window will take.
pub fn draw_zones(canvas: &mut Canvas, zones: &[RectD], hit: &[usize], s: f32) {
    let (w, h) = (canvas.w as f32, canvas.h as f32);
    for (i, z) in zones.iter().enumerate() {
        if hit.contains(&i) {
            continue;
        }
        let r = inset(z, w, h, 4.0 * s);
        draw_zone(canvas, r, ZONE_FILL, ZONE_BACKING, 3.0 * s, ZONE_OUTLINE, 1.0 * s, s);
        draw_plate(canvas, &(i + 1).to_string(), r, false, s);
    }
    if !hit.is_empty() && hit.iter().all(|&i| i < zones.len()) {
        let r = inset(&zone_query::union(zones, hit), w, h, 4.0 * s);
        draw_zone(canvas, r, HIGHLIGHT_FILL, HIGHLIGHT_BACKING, 4.0 * s, HIGHLIGHT_OUTLINE, 2.0 * s, s);
        let label = hit.iter().map(|i| (i + 1).to_string()).collect::<Vec<_>>().join(" + ");
        draw_plate(canvas, &label, r, true, s);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_zone(canvas: &mut Canvas, r: (f32, f32, f32, f32), fill: u32, backing: u32, backing_width: f32, outline: u32, outline_width: f32, s: f32) {
    // The whole stroke stack sits inside the inset rectangle.
    let half = backing_width / 2.0;
    let (x, y, w, h) = (r.0 + half, r.1 + half, (r.2 - backing_width).max(1.0), (r.3 - backing_width).max(1.0));
    let radius = (8.0 * s).min(w.min(h) / 2.0);
    canvas.fill_round(x, y, w, h, radius, fill);
    canvas.stroke_round(x, y, w, h, radius, backing, backing_width);
    canvas.stroke_round(x, y, w, h, radius, outline, outline_width);
}

fn draw_plate(canvas: &mut Canvas, label: &str, zone: (f32, f32, f32, f32), highlight: bool, s: f32) {
    let (zx, zy, zw, zh) = zone;
    if zw < 36.0 * s || zh < 36.0 * s {
        return;
    }
    let small = zw < 64.0 * s || zh < 64.0 * s;
    let multi = label.chars().count() > 2;
    let font_size = if small { 16.0 } else if multi { 18.0 } else { 22.0 } * s;
    let plate = if small { 28.0 } else { 40.0 } * s;
    let radius = if small { 6.0 } else { 8.0 } * s;
    let Some(font) = Font::new(DISPLAY_FONTS, font_size, true) else { return };
    let (tw, _) = canvas.measure(label, &font);
    let pw = (if multi { 56.0 * s } else { plate }).max(tw + if multi { 24.0 } else { 16.0 } * s);
    let ph = if multi { 36.0 * s } else { plate };
    if pw > zw - 8.0 * s {
        return;
    }
    let (px, py) = ((zx + (zw - pw) / 2.0).round(), (zy + (zh - ph) / 2.0).round());
    canvas.fill_round(px, py, pw, ph, radius, if highlight { PLATE_HIGHLIGHT_FILL } else { PLATE_FILL });
    canvas.stroke_round(px, py, pw, ph, radius, if highlight { PLATE_HIGHLIGHT_BORDER } else { PLATE_BORDER }, s.max(1.0));
    canvas.text(label, &font, px, py, pw, ph, PLATE_TEXT, Align::Center, Align::Center);
}
