//! The quick layout picker: a small popup in the middle of the monitor under the cursor showing every layout
//! as a miniature. A click, a number key or the arrows and Enter choose one; Esc or clicking elsewhere closes it.
use super::theme::{self, Palette, Rect};
use crate::app::gfx::{Align, Canvas, Font, UI_FONTS};
use crate::app::log;
use crate::app::monitors::scale_of;
use crate::app::state::with_app;
use crate::app::win::{cursor_pos, wide};
use crate::model::{Layout, PixelRect};
use std::cell::RefCell;
use std::sync::Once;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_LEFT, VK_NUMPAD1, VK_RETURN, VK_RIGHT, VK_UP};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ZoneSnapPicker";
const HINT: &str = "숫자 키로 선택 · Enter 적용 · Esc 취소";

// ---- layout in 96-DPI units, relative to the window (unit tested) ----------------------------------------

const COLUMNS: usize = 4;
/// Room around the panel for its shadow.
const MARGIN: f32 = 32.0;
/// Where the content starts: shadow margin, border, padding.
const ORIGIN: f32 = MARGIN + 1.0 + 20.0;
const TITLE_HEIGHT: f32 = 24.0;
const GRID_TOP: f32 = ORIGIN + TITLE_HEIGHT + 16.0;
const CARD: (f32, f32) = (111.0, 124.0);
const CARD_GAP: f32 = 12.0;
const HINT_HEIGHT: f32 = 16.0;

fn rows(count: usize) -> usize {
    count.div_ceil(COLUMNS)
}

fn grid_bottom(count: usize) -> f32 {
    GRID_TOP + rows(count) as f32 * (CARD.1 + CARD_GAP)
}

fn window_size(count: usize) -> (f32, f32) {
    let width = ORIGIN + COLUMNS as f32 * (CARD.0 + CARD_GAP) + 8.0 + 1.0 + MARGIN;
    (width, grid_bottom(count) + HINT_HEIGHT + 20.0 + 1.0 + MARGIN)
}

fn card_rect(index: usize) -> Rect {
    let (column, row) = ((index % COLUMNS) as f32, (index / COLUMNS) as f32);
    Rect::new(ORIGIN + column * (CARD.0 + CARD_GAP), GRID_TOP + row * (CARD.1 + CARD_GAP), CARD.0, CARD.1)
}

fn card_at(x: f32, y: f32, count: usize) -> Option<usize> {
    (0..count).find(|&i| card_rect(i).contains(x, y))
}

/// The miniature keeps the monitor's proportions inside an 85×58 box.
fn thumb_size(aspect: f32) -> (f32, f32) {
    let aspect = if aspect.is_finite() && aspect > 0.0 { aspect } else { 16.0 / 9.0 };
    if 85.0 / aspect > 58.0 {
        (58.0 * aspect, 58.0)
    } else {
        (85.0, 85.0 / aspect)
    }
}

/// The selection after an arrow key.
fn navigate(selected: usize, count: usize, key: u16) -> usize {
    if count == 0 {
        return 0;
    }
    match key {
        VK_RIGHT => (selected + 1) % count,
        VK_LEFT => (selected + count - 1) % count,
        VK_DOWN => (selected + COLUMNS).min(count - 1),
        VK_UP => selected.saturating_sub(COLUMNS),
        _ => selected,
    }
}

/// The layout a number key stands for: 1–9 on the top row or the number pad.
fn digit_index(key: u16) -> Option<usize> {
    match key {
        0x31..=0x39 => Some((key - 0x31) as usize),
        k if (VK_NUMPAD1..VK_NUMPAD1 + 9).contains(&k) => Some((k - VK_NUMPAD1) as usize),
        _ => None,
    }
}

// ---- window ----------------------------------------------------------------------------------------------

struct Picker {
    hwnd: HWND,
    monitor_id: String,
    area: PixelRect,
    scale: f32,
    layouts: Vec<Layout>,
    selected: usize,
    /// The card the pointer was last seen on, so resting the mouse does not fight the arrow keys.
    mouse_card: Option<usize>,
}

thread_local! {
    static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

fn with_picker<R>(f: impl FnOnce(&mut Picker) -> R) -> Option<R> {
    PICKER.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.as_mut().map(f)))
}

impl Picker {
    /// Window rectangle in screen pixels: its content size, centred on the monitor's work area.
    fn placement(&self) -> (i32, i32, i32, i32) {
        let (w, h) = window_size(self.layouts.len());
        let (w, h) = ((w * self.scale).round() as i32, (h * self.scale).round() as i32);
        (self.area.x + (self.area.w - w) / 2, self.area.y + (self.area.h - h) / 2, w, h)
    }

    fn render(&self) {
        let (x, y, w, h) = self.placement();
        let s = self.scale;
        let p = Palette::current();
        let fonts = (Font::new(UI_FONTS, 18.0 * s, true), Font::new(UI_FONTS, 13.0 * s, true), Font::new(UI_FONTS, 12.0 * s, false), Font::new(UI_FONTS, 11.0 * s, true));
        let (Some(mut c), (Some(title), Some(name), Some(hint), Some(badge))) = (Canvas::new(w, h), fonts) else {
            log::write("the layout picker could not be drawn (no drawing surface or fonts)");
            return;
        };
        c.clear(0);
        let (dw, dh) = window_size(self.layouts.len());
        let panel = Rect::new(MARGIN, MARGIN, dw - MARGIN * 2.0, dh - MARGIN * 2.0).scaled(s);
        theme::shadow(&mut c, panel, 8.0 * s, 32.0 * s, 8.0 * s, p.shadow_opacity());
        theme::panel(&mut c, panel, 8.0 * s, p.window_surface(), p.border(), s.max(1.0));

        let t = Rect::new(ORIGIN, ORIGIN, 480.0, TITLE_HEIGHT).scaled(s);
        c.text("레이아웃 선택", &title, t.x, t.y, t.w, t.h, p.text_primary(), Align::Start, Align::Center);

        let aspect = self.area.w as f32 / self.area.h.max(1) as f32;
        let (tw, th) = thumb_size(aspect);
        for (i, layout) in self.layouts.iter().enumerate() {
            let on = i == self.selected;
            let card = card_rect(i);
            theme::panel(&mut c, card.scaled(s), 6.0 * s, if on { p.accent_subtle() } else { p.surface() }, if on { p.accent() } else { p.border() }, 2.0 * s);

            // Inside the card's border and padding.
            let inner = Rect::new(card.x + 8.0, card.y + 8.0, 95.0, 108.0);
            let frame = Rect::new(inner.x, inner.y, 95.0, 68.0).scaled(s);
            c.fill_round(frame.x, frame.y, frame.w, frame.h, 4.0 * s, p.thumb_frame());
            let thumb = Rect::new(inner.x + (95.0 - tw) / 2.0, inner.y + (68.0 - th) / 2.0, tw, th).scaled(s);
            let fill = if on { p.thumb_zone_selected_fill() } else { p.thumb_zone_fill() };
            let stroke = if on { p.accent() } else { p.thumb_zone_stroke() };
            for z in &layout.zones {
                let (zx, zy) = (thumb.x + z.x as f32 * thumb.w + s, thumb.y + z.y as f32 * thumb.h + s);
                let (zw, zh) = ((z.w as f32 * thumb.w - 2.0 * s).max(1.0), (z.h as f32 * thumb.h - 2.0 * s).max(1.0));
                c.fill_round(zx, zy, zw, zh, 2.0 * s, fill);
                c.stroke_round(zx, zy, zw, zh, 2.0 * s, stroke, s.max(1.0));
            }

            let label = Rect::new(inner.x, inner.y + 68.0 + 8.0, 95.0, 18.0).scaled(s);
            c.text(&layout.name, &name, label.x, label.y, label.w, label.h, p.text_primary(), Align::Center, Align::Center);

            if i < 9 {
                let b = Rect::new(inner.right() - 16.0, inner.y - 2.0, 18.0, 18.0).scaled(s);
                c.fill_round(b.x, b.y, b.w, b.h, 4.0 * s, theme::PLATE_FILL);
                c.text(&(i + 1).to_string(), &badge, b.x, b.y, b.w, b.h, 0xFFFFFFFF, Align::Center, Align::Center);
            }
        }

        let hr = Rect::new(ORIGIN, grid_bottom(self.layouts.len()), 480.0, HINT_HEIGHT).scaled(s);
        c.text(HINT, &hint, hr.x, hr.y, hr.w, hr.h, p.text_secondary(), Align::Center, Align::Center);

        if !c.present_layered(self.hwnd, x, y) {
            log::write("the layout picker could not be shown (UpdateLayeredWindow failed)");
        }
    }

    fn card_under(&self, lparam: LPARAM) -> Option<usize> {
        let (x, y) = ((lparam & 0xFFFF) as u16 as i16 as f32, ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32);
        card_at(x / self.scale, y / self.scale, self.layouts.len())
    }
}

pub fn close() {
    let picker = PICKER.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.take()));
    if let Some(picker) = picker {
        // Destroying the window deactivates it, which asks to close again; by then there is no state left.
        unsafe { DestroyWindow(picker.hwnd) };
    }
}

/// Assigns the layout to the picker's monitor and closes.
fn apply(index: usize) {
    let Some(Some((monitor_id, layout_id))) = with_picker(|p| p.layouts.get(index).map(|l| (p.monitor_id.clone(), l.id.clone()))) else { return };
    let applied = with_app(|app| {
        if app.settings.layouts.iter().any(|l| l.id == layout_id) {
            app.set_layout(&monitor_id, &layout_id);
        }
    });
    if applied.is_none() {
        log::write("the picker could not apply the layout: the program state was busy");
    }
    close();
}

unsafe extern "system" fn picker_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            with_picker(|p| {
                let card = p.card_under(lparam);
                if card != p.mouse_card {
                    p.mouse_card = card;
                    if let Some(i) = card.filter(|&i| i != p.selected) {
                        p.selected = i;
                        p.render();
                    }
                }
            });
            0
        }
        WM_LBUTTONUP => {
            if let Some(Some(index)) = with_picker(|p| p.card_under(lparam)) {
                apply(index);
            }
            0
        }
        WM_KEYDOWN => {
            let key = wparam as u16;
            let count = with_picker(|p| p.layouts.len()).unwrap_or(0);
            if let Some(index) = digit_index(key) {
                if index < count {
                    apply(index);
                }
            } else if key == VK_ESCAPE {
                close();
            } else if key == VK_RETURN {
                if let Some(index) = with_picker(|p| p.selected) {
                    apply(index);
                }
            } else {
                with_picker(|p| {
                    let next = navigate(p.selected, p.layouts.len(), key);
                    if next != p.selected {
                        p.selected = next;
                        p.render();
                    }
                });
            }
            0
        }
        WM_ACTIVATE if (wparam & 0xFFFF) as u32 == WA_INACTIVE => {
            close();
            0
        }
        WM_SETCURSOR if (lparam & 0xFFFF) as u32 == HTCLIENT => {
            let over_card = with_picker(|p| p.mouse_card.is_some()).unwrap_or(false);
            SetCursor(LoadCursorW(std::ptr::null_mut(), if over_card { IDC_HAND } else { IDC_ARROW }));
            1
        }
        WM_DPICHANGED => {
            // The monitor's scale changed under the popup: draw it again at the new size (which also resizes it).
            with_picker(|p| {
                p.scale = ((wparam & 0xFFFF) as f32 / 96.0).max(0.25);
                p.render();
            });
            0
        }
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            close();
            0
        }
        WM_DESTROY => {
            // Normally already empty; this covers the window being destroyed by anything other than `close`.
            let leftover = PICKER.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.take()));
            drop(leftover);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let name = wide(CLASS);
        let class = WNDCLASSW {
            lpfnWndProc: Some(picker_proc),
            hInstance: unsafe { GetModuleHandleW(std::ptr::null()) },
            lpszClassName: name.as_ptr(),
            ..unsafe { std::mem::zeroed() }
        };
        unsafe { RegisterClassW(&class) };
    });
}

/// Opens the picker for the monitor under the cursor, or closes it when it is open. Does nothing while the editor is open.
pub fn toggle() {
    if super::editor::is_open() {
        return;
    }
    if PICKER.with(|slot| slot.try_borrow().map(|guard| guard.is_some()).unwrap_or(true)) {
        close();
        return;
    }
    let start = with_app(|app| {
        let list = &app.monitors.list;
        let monitor = cursor_pos().and_then(|(x, y)| list.iter().find(|m| m.bounds.contains(x, y))).or_else(|| list.first())?.clone();
        let current = app.layout_for(&monitor.id).id.clone();
        Some((monitor, app.settings.layouts.clone(), current))
    });
    let Some((monitor, layouts, current)) = start.flatten().filter(|(_, layouts, _)| !layouts.is_empty()) else {
        log::write("the layout picker was not opened: no monitor or layout, or the program state was busy");
        return;
    };

    register_class();
    let mut picker = Picker {
        hwnd: std::ptr::null_mut(),
        monitor_id: monitor.id.clone(),
        area: monitor.work_area,
        scale: scale_of(&monitor) as f32,
        selected: layouts.iter().position(|l| l.id == current).unwrap_or(0),
        layouts,
        mouse_card: None,
    };
    let (x, y, w, h) = picker.placement();
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            wide(CLASS).as_ptr(),
            wide("ZoneSnap 레이아웃 선택").as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            GetModuleHandleW(std::ptr::null()),
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        log::write("the layout picker window could not be created");
        return;
    }
    picker.hwnd = hwnd;
    picker.render(); // before it is shown, so it appears complete
    let installed = PICKER.with(|slot| slot.try_borrow_mut().map(|mut guard| *guard = Some(picker)).is_ok());
    if !installed {
        log::write("the layout picker was not opened: its state was busy");
        unsafe { DestroyWindow(hwnd) };
        return;
    }
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_fits_four_columns_and_grows_by_rows() {
        assert_eq!(window_size(4), (586.0, 298.0));
        assert_eq!(window_size(1), (586.0, 298.0));
        assert_eq!(window_size(5).1, 298.0 + 136.0);
        assert_eq!(window_size(9).1, 298.0 + 2.0 * 136.0);
    }

    #[test]
    fn cards_sit_on_a_grid() {
        assert_eq!(card_rect(0), Rect::new(53.0, 93.0, 111.0, 124.0));
        assert_eq!(card_rect(3).x, 53.0 + 3.0 * 123.0);
        assert_eq!(card_rect(4), Rect::new(53.0, 93.0 + 136.0, 111.0, 124.0));
        // The last column ends 8 units and a border before the panel's edge.
        assert_eq!(card_rect(3).right() + 12.0 + 8.0 + 1.0 + 32.0, window_size(4).0);
    }

    #[test]
    fn pointer_finds_cards_but_not_the_gaps_or_missing_ones() {
        assert_eq!(card_at(60.0, 100.0, 6), Some(0));
        assert_eq!(card_at(53.0 + 123.0 + 5.0, 93.0 + 136.0 + 5.0, 6), Some(5));
        assert_eq!(card_at(53.0 + 115.0, 100.0, 6), None); // between two cards
        assert_eq!(card_at(53.0 + 2.0 * 123.0 + 5.0, 93.0 + 136.0 + 5.0, 6), None); // a seventh card that is not there
        assert_eq!(card_at(10.0, 10.0, 6), None);
    }

    #[test]
    fn arrows_move_the_selection_like_the_grid() {
        assert_eq!(navigate(0, 6, VK_RIGHT), 1);
        assert_eq!(navigate(5, 6, VK_RIGHT), 0);
        assert_eq!(navigate(0, 6, VK_LEFT), 5);
        assert_eq!(navigate(1, 6, VK_DOWN), 5);
        assert_eq!(navigate(3, 6, VK_DOWN), 5); // no card below: the last one
        assert_eq!(navigate(5, 6, VK_UP), 1);
        assert_eq!(navigate(2, 6, VK_UP), 0);
        assert_eq!(navigate(2, 6, VK_RETURN), 2);
        assert_eq!(navigate(0, 0, VK_RIGHT), 0);
    }

    #[test]
    fn number_keys_choose_layouts() {
        assert_eq!(digit_index(0x31), Some(0));
        assert_eq!(digit_index(0x39), Some(8));
        assert_eq!(digit_index(0x30), None);
        assert_eq!(digit_index(VK_NUMPAD1), Some(0));
        assert_eq!(digit_index(VK_NUMPAD1 + 8), Some(8));
        assert_eq!(digit_index(VK_NUMPAD1 - 1), None);
    }

    #[test]
    fn thumbnails_keep_the_monitor_shape() {
        let (w, h) = thumb_size(16.0 / 9.0);
        assert!((w - 85.0).abs() < 1e-4 && (h - 47.8125).abs() < 1e-4);
        assert_eq!(thumb_size(1.0), (58.0, 58.0)); // a tall or square monitor is limited by height
        assert_eq!(thumb_size(0.0), thumb_size(16.0 / 9.0));
    }
}
