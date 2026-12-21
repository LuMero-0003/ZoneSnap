//! The zone editor: a translucent window over one monitor's work area. It edits a working copy of every
//! layout; nothing is stored until Save.
//!
//! The window is drawn as a whole with per-pixel alpha, so it has no child controls: the toolbar is drawn and
//! hit-tested here, and the text fields are popups of their own (see `input`).
use super::input::{InputRef, Style, TextInput, WM_APP_INPUT_FOCUS, WM_APP_INPUT_KEY};
use super::theme::{self, ButtonKind, ButtonState, Palette, Rect};
use crate::app::gfx::{Align, Canvas, Font, ICON_FONTS, UI_FONTS};
use crate::app::log;
use crate::app::monitors::scale_of;
use crate::app::state::with_app;
use crate::app::win::{cursor_pos, wide};
use crate::model::layout::builtin_layouts;
use crate::model::layout_ops::{self, Edge, MIN_SIZE};
use crate::model::{Layout, MonitorInfo, Orientation, PixelRect, RectD};
use std::cell::{Cell, RefCell};
use std::sync::Once;
use windows_sys::core::{GUID, PCWSTR};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::System::Com::CoCreateGuid;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL,
    VK_ESCAPE, VK_MENU, VK_RETURN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ZoneSnapEditor";
const DEFAULT_HINT: &str = "클릭: 세로 분할　·　Shift+클릭: 가로 분할　·　경계 드래그: 크기 조절　·　경계 우클릭: 합치기　·　숫자 클릭: 직접 입력　·　Ctrl+Z: 되돌리기　·　Enter: 저장　·　Esc: 취소";
const MERGE_REJECTED: &str = "직사각형으로 합칠 수 없습니다.";
const BAD_NUMBER: &str = "5에서 100 사이의 숫자를 입력하세요.";
const NO_EDGE: &str = "화면 전체를 차지하는 방향은 크기를 바꿀 수 없습니다.";
const SAVE_FAILED: &str = "지금은 저장할 수 없습니다. 잠시 후 다시 시도하세요.";

/// Distances in 96-DPI units: how close to a line counts as on it, and how close a line snaps to another.
const EDGE_GRAB: f64 = 6.0;
const SNAP_DISTANCE: f64 = 8.0;
const EPS: f64 = 1e-6;

const TIMER_REJECT: usize = 1;
const TIMER_NOTICE: usize = 2;
const INPUT_NAME: usize = 1;
const INPUT_WIDTH: usize = 2;
const INPUT_HEIGHT: usize = 3;

/// Posted to the main window when the editor could not hand control back itself.
pub const WM_APP_EDITOR_CLOSED: u32 = WM_APP + 3;

// ---- pure logic (unit tested) ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Item {
    Monitor,
    Prev,
    Counter,
    Next,
    Name,
    New,
    Duplicate,
    Delete,
    Separator,
    Save,
    Cancel,
}

impl Item {
    fn is_button(self) -> bool {
        !matches!(self, Item::Counter | Item::Name | Item::Separator)
    }

    /// Shown in the hint bar while the pointer rests on the button.
    fn tip(self) -> Option<&'static str> {
        match self {
            Item::Monitor => Some("다른 모니터 편집"),
            Item::Prev => Some("이전 레이아웃"),
            Item::Next => Some("다음 레이아웃"),
            Item::New => Some("새 레이아웃"),
            Item::Duplicate => Some("레이아웃 복제"),
            Item::Delete => Some("레이아웃 삭제"),
            _ => None,
        }
    }
}

/// The toolbar's items in 96-DPI units, relative to its top-left corner, and its total width.
/// `monitor_label` is the width of the monitor button's text (None with a single monitor).
fn toolbar_layout(monitor_label: Option<f32>, counter: f32) -> (Vec<(Item, Rect)>, f32) {
    const HEIGHT: f32 = 56.0;
    const BUTTON: f32 = 32.0;
    let top = (HEIGHT - BUTTON) / 2.0;
    let mut items = Vec::new();
    let mut x = 13.0; // border + padding
    let mut add = |item: Item, width: f32, before: f32, after: f32| {
        x += before;
        items.push((item, Rect::new(x, top, width, BUTTON)));
        x += width + after;
    };
    if let Some(label) = monitor_label {
        add(Item::Monitor, label.ceil() + 22.0, 0.0, 12.0);
    }
    add(Item::Prev, BUTTON, 0.0, 0.0);
    add(Item::Counter, counter.ceil().max(34.0), 4.0, 8.0);
    add(Item::Next, BUTTON, 0.0, 8.0);
    add(Item::Name, 180.0, 0.0, 8.0);
    add(Item::New, BUTTON, 0.0, 0.0);
    add(Item::Duplicate, BUTTON, 0.0, 0.0);
    add(Item::Delete, BUTTON, 0.0, 0.0);
    add(Item::Separator, 1.0, 8.0, 11.0);
    add(Item::Save, 76.0, 0.0, 8.0);
    add(Item::Cancel, 76.0, 0.0, 0.0);
    let width = x + 13.0;
    for (item, r) in items.iter_mut() {
        if *item == Item::Separator {
            *r = Rect::new(r.x, (HEIGHT - 20.0) / 2.0, 1.0, 20.0);
        }
    }
    (items, width)
}

/// The next stop for the Tab key. None is the editing surface itself, which sits between the last and the first.
fn next_focus(order: &[Item], current: Option<Item>, back: bool) -> Option<Item> {
    let at = current.and_then(|c| order.iter().position(|&i| i == c));
    match (at, back) {
        (None, false) => order.first().copied(),
        (None, true) => order.last().copied(),
        (Some(i), false) => order.get(i + 1).copied(),
        (Some(i), true) => i.checked_sub(1).and_then(|i| order.get(i)).copied(),
    }
}

/// The numeric size popup in 96-DPI units, relative to its top-left corner.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PopupLayout {
    size: (f32, f32),
    title: Rect,
    labels: [Rect; 2],
    boxes: [Rect; 2],
    error: Rect,
    apply: Rect,
    cancel: Rect,
}

const POPUP_INNER: f32 = 220.0;

fn popup_layout(error_height: f32) -> PopupLayout {
    let left = 17.0; // border + padding
    let row = |y: f32| (Rect::new(left, y, POPUP_INNER - 100.0, 32.0), Rect::new(left + POPUP_INNER - 100.0, y, 100.0, 32.0));
    let title = Rect::new(left, 17.0, POPUP_INNER, 21.0);
    let (first, second) = (row(title.bottom() + 12.0), row(title.bottom() + 12.0 + 40.0));
    let mut y = second.0.bottom() + 8.0;
    let error = Rect::new(left, y + 6.0, POPUP_INNER, error_height);
    if error_height > 0.0 {
        y = error.bottom();
    }
    let buttons = y + 12.0;
    let cancel = Rect::new(left + POPUP_INNER - 68.0, buttons, 68.0, 32.0);
    let apply = Rect::new(cancel.x - 8.0 - 68.0, buttons, 68.0, 32.0);
    PopupLayout {
        size: (POPUP_INNER + 34.0, buttons + 32.0 + 17.0),
        title,
        labels: [first.0, second.0],
        boxes: [first.1, second.1],
        error,
        apply,
        cancel,
    }
}

impl PopupLayout {
    /// To window pixels: scaled, then moved to the popup's corner.
    fn placed(&self, s: f32, origin: (f32, f32)) -> PopupLayout {
        let p = |r: Rect| r.scaled(s).offset(origin.0, origin.1);
        PopupLayout {
            size: ((self.size.0 * s).round(), (self.size.1 * s).round()),
            title: p(self.title),
            labels: self.labels.map(p),
            boxes: self.boxes.map(p),
            error: p(self.error),
            apply: p(self.apply),
            cancel: p(self.cancel),
        }
    }
}

/// Where the popup goes: centred under the plate, above it when there is no room below, always inside the window.
fn popup_origin(plate: Rect, size: (f32, f32), window: (f32, f32), margin: f32, gap: f32) -> (f32, f32) {
    let x = (plate.x + (plate.w - size.0) / 2.0).clamp(margin, margin.max(window.0 - size.0 - margin));
    let mut y = plate.bottom() + gap;
    if y + size.1 > window.1 - margin {
        y = margin.max(plate.y - gap - size.1);
    }
    (x.round(), y.round())
}

/// The dividing line under a point, if any. `grab` is the reach in pixels.
fn edge_at(zones: &[RectD], x: f64, y: f64, w: f64, h: f64, grab: f64) -> Option<Edge> {
    layout_ops::find_edges(zones).into_iter().find(|e| {
        let v = e.orientation == Orientation::Vertical;
        let across = if v { x - e.pos * w } else { y - e.pos * h };
        let along = if v { y / h } else { x / w };
        across.abs() <= grab && along >= e.start && along <= e.end
    })
}

fn zone_at(zones: &[RectD], x: f64, y: f64) -> Option<usize> {
    zones.iter().position(|z| x >= z.x && x < z.right() && y >= z.y && y < z.bottom())
}

/// Where a split of `zone` would go for a pointer at `raw`: snapped to nearby lines unless `free`.
fn split_position(zones: &[RectD], zone: usize, o: Orientation, raw: f64, tolerance: f64, free: bool) -> f64 {
    let Some(z) = zones.get(zone).filter(|_| !free) else { return raw };
    let v = o == Orientation::Vertical;
    let mut candidates = vec![0.5, if v { z.center_x() } else { z.center_y() }];
    for other in zones {
        candidates.push(if v { other.x } else { other.y });
        candidates.push(if v { other.right() } else { other.bottom() });
    }
    layout_ops::snap_value(raw, candidates, tolerance)
}

fn split_allowed(z: &RectD, o: Orientation, pos: f64) -> bool {
    if o == Orientation::Vertical {
        pos - z.x >= MIN_SIZE && z.right() - pos >= MIN_SIZE
    } else {
        pos - z.y >= MIN_SIZE && z.bottom() - pos >= MIN_SIZE
    }
}

/// Where a dragged line is asked to go: snapped to simple fractions and to the other lines unless `free`.
fn drag_target(start: &[RectD], edge: Edge, raw: f64, tolerance: f64, free: bool) -> f64 {
    if free {
        return raw;
    }
    let v = edge.orientation == Orientation::Vertical;
    let mut candidates = vec![0.5, 1.0 / 3.0, 2.0 / 3.0, 0.25, 0.75];
    for z in start {
        candidates.push(if v { z.x } else { z.y });
        candidates.push(if v { z.right() } else { z.bottom() });
    }
    candidates.retain(|c| (c - edge.pos).abs() > EPS);
    layout_ops::snap_value(raw, candidates, tolerance)
}

/// Where the dragged line is now: read back from a zone that ends at it, since `move_edge` may have clamped the request.
fn current_position(start: &[RectD], now: &[RectD], edge: Edge) -> f64 {
    let v = edge.orientation == Orientation::Vertical;
    for (before, after) in start.iter().zip(now) {
        let (from, to) = if v { (before.y, before.bottom()) } else { (before.x, before.right()) };
        if from < edge.start - EPS || to > edge.end + EPS {
            continue;
        }
        if ((if v { before.right() } else { before.bottom() }) - edge.pos).abs() <= EPS {
            return if v { after.right() } else { after.bottom() };
        }
    }
    edge.pos
}

fn is_dragged(e: &Edge, dragged: &Edge, pos: f64) -> bool {
    e.orientation == dragged.orientation && (e.pos - pos).abs() <= EPS && e.start <= dragged.start + EPS && e.end >= dragged.end - EPS
}

/// Gives a zone a new extent along one axis by moving its far line, or its near one when it touches the far side.
fn resize(zones: &[RectD], index: usize, o: Orientation, size: f64) -> Option<Vec<RectD>> {
    let z = zones.get(index)?;
    let v = o == Orientation::Vertical;
    let (near, far) = if v { (z.x, z.right()) } else { (z.y, z.bottom()) };
    let (start, end) = if v { (z.y, z.bottom()) } else { (z.x, z.right()) };
    let edges = layout_ops::find_edges(zones);
    let spanning = |pos: f64| edges.iter().find(|e| e.orientation == o && e.start <= start + EPS && e.end >= end - EPS && (e.pos - pos).abs() <= EPS);
    if let Some(e) = spanning(far) {
        return Some(layout_ops::move_edge(zones, *e, near + size));
    }
    spanning(near).map(|e| layout_ops::move_edge(zones, *e, far - size))
}

/// Sets a zone's width and/or height (fractions of the work area). None when there is no line to move.
fn resize_zone(zones: &[RectD], index: usize, width: Option<f64>, height: Option<f64>) -> Option<Vec<RectD>> {
    let mut result = zones.to_vec();
    let mut changed = false;
    for (o, size) in [(Orientation::Vertical, width), (Orientation::Horizontal, height)] {
        if let Some(next) = size.and_then(|size| resize(&result, index, o, size)) {
            result = next;
            changed = true;
        }
    }
    changed.then_some(result)
}

/// A fraction as a percentage with at most one decimal: 0.5 → "50", 0.333 → "33.3".
fn percent_text(fraction: f64) -> String {
    let tenths = (fraction * 1000.0).round() as i64;
    if tenths % 10 == 0 {
        (tenths / 10).to_string()
    } else {
        format!("{}.{}", tenths / 10, (tenths % 10).abs())
    }
}

/// "50", "33.3 %" → a fraction. None unless it is a number from 5 to 100.
fn parse_percent(text: &str) -> Option<f64> {
    let value: f64 = text.trim().trim_end_matches('%').trim().parse().ok()?;
    (value.is_finite() && value >= MIN_SIZE * 100.0 && value <= 100.0).then_some(value / 100.0)
}

fn plate_text(index: usize, z: &RectD, area: PixelRect) -> String {
    let px = z.to_pixels(area);
    format!("{}  ·  {}% × {}%  ·  {} × {} px", index + 1, percent_text(z.w), percent_text(z.h), px.w, px.h)
}

/// What Save stores: nameless layouts get a name, and a built-in layout whose zones were edited is saved as the
/// user's own copy next to the untouched original. Returns the layouts and the id of the one that was selected.
fn finalize_layouts(layouts: Vec<Layout>, selected: usize, builtins: &[Layout], mut new_id: impl FnMut() -> String) -> (Vec<Layout>, String) {
    let mut selected_id = layouts.get(selected).map(|l| l.id.clone()).unwrap_or_default();
    let mut result: Vec<Layout> = Vec::with_capacity(layouts.len());
    for (i, mut l) in layouts.into_iter().enumerate() {
        if l.name.trim().is_empty() {
            l.name = format!("레이아웃 {}", result.len() + 1);
        }
        if let Some(original) = builtins.iter().find(|b| b.id == l.id).filter(|b| b.zones != l.zones) {
            result.push(original.clone());
            l.id = new_id();
            if l.name == original.name {
                l.name.push_str(" (수정)");
            }
            if i == selected {
                selected_id = l.id.clone();
            }
        }
        result.push(l);
    }
    (result, selected_id)
}

// ---- state ----------------------------------------------------------------------------------------------

struct Fonts {
    text: Font,
    bold: Font,
    small: Font,
    hint: Font,
    title: Font,
    icon: Font,
    number: Font,
}

impl Fonts {
    fn new(s: f32) -> Option<Fonts> {
        Some(Fonts {
            text: Font::new(UI_FONTS, 14.0 * s, false)?,
            bold: Font::new(UI_FONTS, 14.0 * s, true)?,
            small: Font::new(UI_FONTS, 12.0 * s, false)?,
            hint: Font::new(UI_FONTS, 13.0 * s, false)?,
            title: Font::new(UI_FONTS, 16.0 * s, true)?,
            icon: Font::new(ICON_FONTS, 16.0 * s, false)?,
            number: Font::new(UI_FONTS, 18.0 * s, true)?,
        })
    }
}

struct Drag {
    edge: Edge,
    start: Vec<RectD>,
    pos: f64,
}

struct Popup {
    zone: usize,
    /// The zone as it was when the popup opened; the popup applies to nothing else.
    original: RectD,
    origin: (f32, f32),
    error: Option<&'static str>,
    /// Height of the error text in 96-DPI units.
    error_height: f32,
    boxes: [TextInput; 2],
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Target {
    Bar(Item),
    Apply,
    Dismiss,
}

/// What the pointer is over. Decides the highlights, the split preview and the cursor.
#[derive(Clone, PartialEq, Default)]
struct Hover {
    target: Option<Target>,
    /// Over the toolbar or the popup, or the popup is open: the editing surface does not react.
    chrome: bool,
    plate: Option<usize>,
    edge: Option<Edge>,
    zone: Option<usize>,
    /// The split line a click would make: orientation, position, start, end.
    preview: Option<(Orientation, f64, f64, f64)>,
}

/// Something a handler wants done that sends window messages, so it has to wait until the state is released.
enum Cmd {
    None,
    Capture,
    Release,
    Close,
    Save,
    ShowLayout,
    NextMonitor,
    OpenPopup(usize, Rect),
    ClosePopup,
    ApplyPopup,
    FocusCanvas,
    FocusInput(InputRef, bool),
}

struct Editor {
    hwnd: HWND,
    monitor: MonitorInfo,
    /// "모니터 1 / 2"; None when there is only one monitor.
    monitor_label: Option<String>,
    scale: f32,
    palette: Palette,
    layouts: Vec<Layout>,
    index: usize,
    zones: Vec<RectD>,
    undo: Vec<Vec<RectD>>,
    mouse: Option<(f32, f32)>,
    tracking_leave: bool,
    drag: Option<Drag>,
    rejected: Option<Edge>,
    notice: Option<&'static str>,
    hover: Hover,
    pressed: Option<Target>,
    /// The toolbar item the Tab key has reached.
    focus: Option<Item>,
    bar: Vec<(Item, Rect)>,
    bar_rect: Rect,
    popup: Option<Popup>,
    name: Option<TextInput>,
    canvas: Option<Canvas>,
    fonts: Option<Fonts>,
    present_failed: bool,
}

thread_local! {
    static EDITOR: RefCell<Option<Editor>> = const { RefCell::new(None) };
    static WINDOW: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
}

/// Runs `f` with the editor's state. None when there is no editor or its state is in use further up the stack.
fn with_ed<R>(f: impl FnOnce(&mut Editor) -> R) -> Option<R> {
    EDITOR.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.as_mut().map(f)))
}

pub fn is_open() -> bool {
    !WINDOW.with(|w| w.get()).is_null()
}

fn key_held(vk: u16) -> bool {
    unsafe { GetKeyState(vk as i32) < 0 }
}

fn new_id() -> String {
    thread_local! {
        static FALLBACK: Cell<u32> = const { Cell::new(0) };
    }
    let mut g = GUID { data1: 0, data2: 0, data3: 0, data4: [0; 8] };
    if unsafe { CoCreateGuid(&mut g) } != 0 {
        log::write("CoCreateGuid failed; using a time-based layout id");
        let n = FALLBACK.with(|c| c.replace(c.get().wrapping_add(1)));
        return format!("{}{:018x}", log::now().0, n);
    }
    let tail: String = g.data4.iter().map(|b| format!("{b:02x}")).collect();
    format!("{:08x}{:04x}{:04x}{tail}", g.data1, g.data2, g.data3)
}

impl Editor {
    fn size(&self) -> (f64, f64) {
        (self.monitor.work_area.w.max(1) as f64, self.monitor.work_area.h.max(1) as f64)
    }

    fn counter_text(&self) -> String {
        format!("{} / {}", self.index + 1, self.layouts.len())
    }

    /// Positions the toolbar. Needed whenever the scale or one of its two variable texts changes.
    fn relayout(&mut self) {
        let (Some(c), Some(f)) = (self.canvas.as_ref(), self.fonts.as_ref()) else { return };
        let s = self.scale;
        let monitor = self.monitor_label.as_ref().map(|t| c.measure(t, &f.text).0 / s);
        let counter = c.measure(&self.counter_text(), &f.small).0 / s;
        let (items, width) = toolbar_layout(monitor, counter);
        let left = ((self.size().0 as f32 / s - width) / 2.0).max(0.0).round();
        self.bar_rect = Rect::new(left, 20.0, width, 56.0).scaled(s);
        self.bar = items.into_iter().map(|(item, r)| (item, r.offset(left, 20.0).scaled(s))).collect();
    }

    fn item_rect(&self, item: Item) -> Option<Rect> {
        self.bar.iter().find(|(i, _)| *i == item).map(|(_, r)| *r)
    }

    fn to_screen(&self, r: Rect) -> (i32, i32, i32, i32) {
        let a = self.monitor.work_area;
        (a.x + r.x.round() as i32, a.y + r.y.round() as i32, r.w.round() as i32, r.h.round() as i32)
    }

    fn input_style(&self, right_aligned: bool) -> Style {
        Style {
            pad: (8.0 * self.scale).round() as i32,
            font_px: (14.0 * self.scale).round() as i32,
            right_aligned,
            back: self.palette.input_surface(),
            fore: self.palette.text_primary(),
        }
    }

    fn is_enabled(&self, item: Item) -> bool {
        item != Item::Delete || self.layouts.len() > 1
    }

    fn focus_order(&self) -> Vec<Item> {
        self.bar.iter().map(|(i, _)| *i).filter(|&i| (i.is_button() || i == Item::Name) && self.is_enabled(i)).collect()
    }

    /// Each zone's info plate: its rectangle, its text, and whether that is the bare number (larger type).
    /// None for a zone too small to carry one.
    fn plates(&self, c: &Canvas, f: &Fonts) -> Vec<Option<(Rect, String, bool)>> {
        let (w, h) = self.size();
        let s = self.scale;
        self.zones
            .iter()
            .enumerate()
            .map(|(i, z)| {
                let (zw, zh) = ((z.w * w) as f32, (z.h * h) as f32);
                let mut text = plate_text(i, z, self.monitor.work_area);
                let mut width = c.measure(&text, &f.bold).0;
                let bare = width + 24.0 * s > zw - 16.0 * s;
                if bare {
                    text = (i + 1).to_string();
                    width = c.measure(&text, &f.number).0;
                }
                let (pw, ph) = ((width + 24.0 * s).max(40.0 * s).ceil(), 40.0 * s);
                if pw > zw - 8.0 * s || ph > zh - 8.0 * s {
                    return None;
                }
                let r = Rect::new(((z.x * w) as f32 + (zw - pw) / 2.0).round(), ((z.y * h) as f32 + (zh - ph) / 2.0).round(), pw, ph);
                Some((r, text, bare))
            })
            .collect()
    }

    /// The popup's rectangle and its parts, in window pixels.
    fn popup_geometry(&self) -> Option<(Rect, PopupLayout)> {
        let p = self.popup.as_ref()?;
        let l = popup_layout(p.error_height).placed(self.scale, p.origin);
        Some((Rect::new(p.origin.0, p.origin.1, l.size.0, l.size.1), l))
    }

    fn target_at(&self, x: f32, y: f32) -> Option<Target> {
        if let Some((rect, l)) = self.popup_geometry() {
            if rect.contains(x, y) {
                return if l.apply.contains(x, y) {
                    Some(Target::Apply)
                } else if l.cancel.contains(x, y) {
                    Some(Target::Dismiss)
                } else {
                    None
                };
            }
        }
        self.bar.iter().find(|(item, r)| item.is_button() && self.is_enabled(*item) && r.contains(x, y)).map(|(item, _)| Target::Bar(*item))
    }

    fn compute_hover(&self) -> Hover {
        let mut hover = Hover::default();
        let Some((x, y)) = self.mouse.filter(|_| self.drag.is_none()) else { return hover };
        hover.target = self.target_at(x, y);
        let over_popup = self.popup_geometry().is_some_and(|(r, _)| r.contains(x, y));
        hover.chrome = self.popup.is_some() || over_popup || self.bar_rect.contains(x, y);
        if hover.target.is_some() || hover.chrome {
            return hover;
        }
        let (Some(c), Some(f)) = (self.canvas.as_ref(), self.fonts.as_ref()) else { return hover };
        let (w, h) = self.size();
        let (fx, fy) = (x as f64, y as f64);
        hover.plate = self.plates(c, f).iter().position(|p| p.as_ref().is_some_and(|(r, _, _)| r.contains(x, y)));
        if hover.plate.is_some() {
            return hover;
        }
        hover.edge = edge_at(&self.zones, fx, fy, w, h, EDGE_GRAB * self.scale as f64);
        if hover.edge.is_some() {
            return hover;
        }
        hover.zone = zone_at(&self.zones, fx / w, fy / h);
        if let Some(zone) = hover.zone {
            let (o, pos) = self.split_at(zone, fx, fy);
            let z = self.zones[zone];
            if split_allowed(&z, o, pos) {
                let v = o == Orientation::Vertical;
                hover.preview = Some((o, pos, if v { z.y } else { z.x }, if v { z.bottom() } else { z.right() }));
            }
        }
        hover
    }

    /// The split a click at this point would make: Shift turns it horizontal, Ctrl switches snapping off.
    fn split_at(&self, zone: usize, x: f64, y: f64) -> (Orientation, f64) {
        let (w, h) = self.size();
        let o = if key_held(VK_SHIFT) { Orientation::Horizontal } else { Orientation::Vertical };
        let (raw, extent) = if o == Orientation::Vertical { (x / w, w) } else { (y / h, h) };
        (o, split_position(&self.zones, zone, o, raw, SNAP_DISTANCE * self.scale as f64 / extent, key_held(VK_CONTROL)))
    }

    fn cursor(&self) -> PCWSTR {
        let sizing = |e: &Edge| if e.orientation == Orientation::Vertical { IDC_SIZEWE } else { IDC_SIZENS };
        if let Some(drag) = &self.drag {
            sizing(&drag.edge)
        } else if self.hover.plate.is_some() {
            IDC_HAND
        } else if let Some(e) = &self.hover.edge {
            sizing(e)
        } else if self.hover.zone.is_some() {
            IDC_CROSS
        } else {
            IDC_ARROW
        }
    }

    // ---- drawing ----------------------------------------------------------------------------------------

    /// The pixels a preview line covers, with room for its backing and smoothing.
    fn preview_rect(&self, preview: &Option<(Orientation, f64, f64, f64)>) -> Option<Rect> {
        let (o, pos, start, end) = (*preview)?;
        let (w, h) = self.size();
        let m = 4.0 * self.scale + 2.0;
        Some(if o == Orientation::Vertical {
            Rect::new((pos * w).round() as f32 - m, (start * h) as f32, m * 2.0, ((end - start) * h) as f32)
        } else {
            Rect::new((start * w) as f32, (pos * h).round() as f32 - m, ((end - start) * w) as f32, m * 2.0)
        })
    }

    /// Looks at what the pointer is over now and redraws as little as that needs.
    fn refresh(&mut self) {
        let new = self.compute_hover();
        if new == self.hover {
            return;
        }
        let old = std::mem::replace(&mut self.hover, new);
        let line_only = {
            let n = &self.hover;
            old.target == n.target && old.chrome == n.chrome && old.plate == n.plate && old.edge == n.edge && old.zone == n.zone
        };
        // The split preview follows every mouse move; repainting just the two strips it left and entered keeps
        // that cheap on large monitors.
        let clip = if line_only {
            match (self.preview_rect(&old.preview), self.preview_rect(&self.hover.preview)) {
                (Some(a), Some(b)) => {
                    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
                    Some(Rect::new(x, y, a.right().max(b.right()) - x, a.bottom().max(b.bottom()) - y))
                }
                (a, b) => a.or(b),
            }
        } else {
            None
        };
        self.render(clip);
    }

    /// Redraws everything.
    fn redraw(&mut self) {
        self.hover = self.compute_hover();
        self.render(None);
    }

    fn render(&mut self, clip: Option<Rect>) {
        let Some(mut c) = self.canvas.take() else { return };
        if let Some(f) = self.fonts.as_ref() {
            self.draw(&mut c, f, clip);
            let a = self.monitor.work_area;
            if !c.present_layered(self.hwnd, a.x, a.y) && !self.present_failed {
                self.present_failed = true;
                log::write("the editor could not be drawn (UpdateLayeredWindow failed)");
            }
        }
        self.canvas = Some(c);
    }

    fn draw(&self, c: &mut Canvas, f: &Fonts, clip: Option<Rect>) {
        let (cw, ch) = (c.w, c.h);
        match clip {
            Some(r) => {
                let (x, y) = (r.x.floor() as i32, r.y.floor() as i32);
                let (w, h) = (r.right().ceil() as i32 - x, r.bottom().ceil() as i32 - y);
                c.set_clip(x, y, w, h);
                c.replace_rect(x, y, w, h, theme::EDITOR_BACKDROP);
            }
            None => c.replace_rect(0, 0, cw, ch, theme::EDITOR_BACKDROP),
        }
        self.draw_zones(c, f);
        self.draw_hint(c, f);
        self.draw_toolbar(c, f);
        self.draw_popup(c, f);
        if clip.is_some() {
            c.reset_clip();
        }
    }

    fn draw_zones(&self, c: &mut Canvas, f: &Fonts) {
        let (w, h) = (c.w as f32, c.h as f32);
        let s = self.scale;
        let thin = s.max(1.0);
        for (i, z) in self.zones.iter().enumerate() {
            let hover = self.hover.zone == Some(i);
            let (x, y) = (z.x as f32 * w + 2.0 * s, z.y as f32 * h + 2.0 * s);
            let (zw, zh) = ((z.w as f32 * w - 4.0 * s).max(1.0), (z.h as f32 * h - 4.0 * s).max(1.0));
            c.fill_round(x, y, zw, zh, 6.0 * s, if hover { theme::EDITOR_ZONE_HOVER_FILL } else { theme::EDITOR_ZONE_FILL });
            c.stroke_round(x, y, zw, zh, 6.0 * s, if hover { theme::EDITOR_ZONE_HOVER_BORDER } else { theme::EDITOR_ZONE_BORDER }, thin);
        }

        // A dividing line, 3 units short of its ends: (x1, y1, x2, y2).
        let line = |o: Orientation, pos: f64, start: f64, end: f64| {
            if o == Orientation::Vertical {
                let x = (pos as f32 * w).round();
                (x, start as f32 * h + 3.0 * s, x, end as f32 * h - 3.0 * s)
            } else {
                let y = (pos as f32 * h).round();
                (start as f32 * w + 3.0 * s, y, end as f32 * w - 3.0 * s, y)
            }
        };
        for e in layout_ops::find_edges(&self.zones) {
            let dragging = self.drag.as_ref().is_some_and(|d| is_dragged(&e, &d.edge, d.pos));
            let hover = self.hover.edge == Some(e);
            let rejected = self.rejected == Some(e);
            let colour = if rejected {
                theme::EDITOR_REJECT
            } else if dragging {
                theme::EDITOR_EDGE_DRAG
            } else if hover {
                theme::EDITOR_EDGE_HOVER
            } else {
                theme::EDITOR_EDGE
            };
            let backing = if dragging { theme::EDITOR_EDGE_DRAG_BACKING } else { theme::EDITOR_EDGE_BACKING };
            let thickness = if rejected { 4.0 } else if dragging || hover { 3.0 } else { 2.0 };
            let (x1, y1, x2, y2) = line(e.orientation, e.pos, e.start, e.end);
            c.line(x1, y1, x2, y2, backing, (thickness + if dragging { 3.0 } else { 2.0 }) * s);
            c.line(x1, y1, x2, y2, colour, thickness * s);
        }

        if let Some((o, pos, start, end)) = self.hover.preview {
            let (x1, y1, x2, y2) = line(o, pos, start, end);
            c.line(x1, y1, x2, y2, theme::EDITOR_PREVIEW_BACKING, 4.0 * s);
            c.dashed_line(x1, y1, x2, y2, theme::EDITOR_PREVIEW, 2.0 * s, &[3.0, 2.0]);
        }

        for (i, plate) in self.plates(c, f).into_iter().enumerate() {
            let Some((r, text, bare)) = plate else { continue };
            let hover = self.hover.plate == Some(i);
            c.fill_round(r.x, r.y, r.w, r.h, 8.0 * s, if hover { theme::PLATE_HOVER_FILL } else { theme::PLATE_FILL });
            theme::outline(c, r, 8.0 * s, if hover { theme::ZONE_HIGHLIGHT_OUTLINE } else { theme::PLATE_BORDER }, thin);
            c.text(&text, if bare { &f.number } else { &f.bold }, r.x, r.y, r.w, r.h, theme::PLATE_TEXT, Align::Center, Align::Center);
        }
    }

    fn draw_hint(&self, c: &mut Canvas, f: &Fonts) {
        let s = self.scale;
        let tip = match self.hover.target {
            Some(Target::Bar(item)) => item.tip(),
            _ => None,
        };
        let text = self.notice.or(tip).unwrap_or(DEFAULT_HINT);
        let (w, h) = (c.w as f32, c.h as f32);
        let width = (c.measure(text, &f.hint).0.ceil() + 34.0 * s).min(w - 24.0 * s).max(1.0);
        let r = Rect::new(((w - width) / 2.0).round(), (h - 56.0 * s).round(), width, (36.0 * s).round());
        theme::panel(c, r, 8.0 * s, theme::PLATE_FILL, theme::PLATE_BORDER, s.max(1.0));
        c.text(text, &f.hint, r.x + 17.0 * s, r.y, r.w - 34.0 * s, r.h, 0xFFFFFFFF, Align::Center, Align::Center);
    }

    fn button_state(&self, target: Target, focused: bool, disabled: bool) -> ButtonState {
        ButtonState { hover: self.hover.target == Some(target), pressed: self.pressed == Some(target), focused, disabled }
    }

    fn draw_toolbar(&self, c: &mut Canvas, f: &Fonts) {
        let (s, p) = (self.scale, &self.palette);
        let keyboard_here = unsafe { GetFocus() } == self.hwnd;
        theme::shadow(c, self.bar_rect, 8.0 * s, 24.0 * s, 6.0 * s, p.shadow_opacity());
        theme::panel(c, self.bar_rect, 8.0 * s, p.surface(), p.border(), s.max(1.0));
        for &(item, r) in &self.bar {
            let st = self.button_state(Target::Bar(item), keyboard_here && self.focus == Some(item), !self.is_enabled(item));
            let icon = |c: &mut Canvas, glyph: &str, kind: ButtonKind| theme::button(c, p, kind, r, glyph, &f.icon, st, s, None);
            match item {
                Item::Monitor => theme::button(c, p, ButtonKind::Secondary, r, self.monitor_label.as_deref().unwrap_or(""), &f.text, st, s, None),
                Item::Prev => icon(c, "\u{E76B}", ButtonKind::Icon),
                Item::Next => icon(c, "\u{E76C}", ButtonKind::Icon),
                Item::New => icon(c, "\u{E710}", ButtonKind::Icon),
                Item::Duplicate => icon(c, "\u{E8C8}", ButtonKind::Icon),
                Item::Delete => icon(c, "\u{E74D}", ButtonKind::DangerIcon),
                Item::Counter => c.text(&self.counter_text(), &f.small, r.x, r.y, r.w, r.h, p.text_secondary(), Align::Center, Align::Center),
                Item::Name => theme::input_frame(c, p, r, self.name.as_ref().is_some_and(|n| n.handle().has_focus()), s),
                Item::Separator => c.fill_rect(r.x, r.y, r.w, r.h, p.border()),
                Item::Save => theme::button(c, p, ButtonKind::Primary, r, "저장", &f.bold, st, s, None),
                Item::Cancel => theme::button(c, p, ButtonKind::Secondary, r, "취소", &f.text, st, s, None),
            }
        }
    }

    fn draw_popup(&self, c: &mut Canvas, f: &Fonts) {
        let (Some(popup), Some((rect, l))) = (self.popup.as_ref(), self.popup_geometry()) else { return };
        let (s, p) = (self.scale, &self.palette);
        theme::shadow(c, rect, 8.0 * s, 24.0 * s, 6.0 * s, p.shadow_opacity());
        theme::panel(c, rect, 8.0 * s, p.surface(), p.border(), s.max(1.0));
        let title = format!("구역 {} 크기", popup.zone + 1);
        c.text(&title, &f.title, l.title.x, l.title.y, l.title.w, l.title.h, p.text_primary(), Align::Start, Align::Center);
        for (i, label) in ["너비 (%)", "높이 (%)"].into_iter().enumerate() {
            let r = l.labels[i];
            c.text(label, &f.text, r.x, r.y, r.w, r.h, p.text_primary(), Align::Start, Align::Center);
            theme::input_frame(c, p, l.boxes[i], popup.boxes[i].handle().has_focus(), s);
        }
        if let Some(error) = popup.error {
            c.text_wrapped(error, &f.small, l.error.x, l.error.y, l.error.w, l.error.h + 2.0 * s, p.danger());
        }
        theme::button(c, p, ButtonKind::Primary, l.apply, "적용", &f.bold, self.button_state(Target::Apply, false, false), s, None);
        theme::button(c, p, ButtonKind::Secondary, l.cancel, "취소", &f.text, self.button_state(Target::Dismiss, false, false), s, None);
    }

    // ---- editing ----------------------------------------------------------------------------------------

    fn commit(&mut self, next: Vec<RectD>) {
        if next != self.zones {
            self.undo.push(std::mem::replace(&mut self.zones, next));
        }
    }

    fn undo(&mut self) {
        if self.drag.is_some() {
            return;
        }
        if let Some(previous) = self.undo.pop() {
            self.zones = previous;
            self.redraw();
        }
    }

    fn store_zones(&mut self) {
        if let Some(l) = self.layouts.get_mut(self.index) {
            l.zones = self.zones.clone();
        }
    }

    fn show_notice(&mut self, text: &'static str) {
        self.notice = Some(text);
        unsafe { SetTimer(self.hwnd, TIMER_NOTICE, 1400, None) };
    }

    fn set_cursor(&self) {
        unsafe { SetCursor(LoadCursorW(std::ptr::null_mut(), self.cursor())) };
    }

    fn mouse_move(&mut self, x: f32, y: f32) {
        self.mouse = Some((x, y));
        let (w, h) = self.size();
        let tolerance = SNAP_DISTANCE * self.scale as f64;
        let moved = self.drag.as_mut().map(|drag| {
            let (raw, extent) = if drag.edge.orientation == Orientation::Vertical { (x as f64 / w, w) } else { (y as f64 / h, h) };
            let target = drag_target(&drag.start, drag.edge, raw, tolerance / extent, key_held(VK_CONTROL));
            let zones = layout_ops::move_edge(&drag.start, drag.edge, target);
            drag.pos = current_position(&drag.start, &zones, drag.edge);
            zones
        });
        match moved {
            Some(zones) if zones != self.zones => {
                self.zones = zones;
                self.redraw();
            }
            Some(_) => {}
            None => self.refresh(),
        }
        self.set_cursor();
    }

    fn mouse_leave(&mut self) {
        self.tracking_leave = false;
        self.mouse = None;
        self.pressed = None;
        self.redraw();
    }

    fn left_down(&mut self, x: f32, y: f32) -> Cmd {
        self.mouse = Some((x, y));
        if let Some(target) = self.target_at(x, y) {
            self.pressed = Some(target);
            if let Target::Bar(item) = target {
                self.focus = Some(item);
            }
            self.redraw();
            return Cmd::None;
        }
        if let Some((rect, l)) = self.popup_geometry() {
            if rect.contains(x, y) {
                if let (Some(i), Some(p)) = (l.boxes.iter().position(|b| b.contains(x, y)), self.popup.as_ref()) {
                    return Cmd::FocusInput(p.boxes[i].handle(), false);
                }
            }
        }
        let name = self.name.as_ref().map(|n| n.handle());
        if let (Some(r), Some(name)) = (self.item_rect(Item::Name), name) {
            if r.contains(x, y) {
                self.focus = Some(Item::Name);
                return Cmd::FocusInput(name, false);
            }
        }
        // While the size popup is open the layout underneath is not to change: it describes one zone as it is now.
        if self.popup.is_some() || self.bar_rect.contains(x, y) {
            return Cmd::None;
        }

        self.focus = None;
        let hover = self.compute_hover();
        if let Some(zone) = hover.plate {
            let plate = match (self.canvas.as_ref(), self.fonts.as_ref()) {
                (Some(c), Some(f)) => self.plates(c, f).get(zone).cloned().flatten(),
                _ => None,
            };
            return match plate {
                Some((r, _, _)) => Cmd::OpenPopup(zone, r),
                None => Cmd::None,
            };
        }
        if let Some(edge) = hover.edge {
            self.drag = Some(Drag { edge, start: self.zones.clone(), pos: edge.pos });
            self.redraw();
            return Cmd::Capture;
        }
        if let Some(zone) = hover.zone {
            let (o, pos) = self.split_at(zone, x as f64, y as f64);
            self.commit(layout_ops::split(&self.zones, zone, o, pos));
        }
        self.redraw();
        Cmd::None
    }

    fn left_up(&mut self, x: f32, y: f32) -> Cmd {
        if let Some(drag) = self.drag.take() {
            let result = std::mem::replace(&mut self.zones, drag.start);
            self.commit(result);
            self.redraw();
            return Cmd::Release;
        }
        let cmd = match self.pressed.take() {
            Some(target) if self.target_at(x, y) == Some(target) => self.activate(target),
            _ => Cmd::None,
        };
        self.redraw();
        cmd
    }

    fn right_down(&mut self, x: f32, y: f32) {
        if self.drag.is_some() || self.popup.is_some() || self.bar_rect.contains(x, y) {
            return;
        }
        let (w, h) = self.size();
        let (fx, fy) = (x as f64, y as f64);
        let Some(edge) = edge_at(&self.zones, fx, fy, w, h, EDGE_GRAB * self.scale as f64) else { return };
        let along = if edge.orientation == Orientation::Vertical { fy / h } else { fx / w };
        match layout_ops::merge_at(&self.zones, edge.orientation, edge.pos, along) {
            Some(merged) => self.commit(merged),
            None => {
                self.rejected = Some(edge);
                unsafe { SetTimer(self.hwnd, TIMER_REJECT, 270, None) };
                self.show_notice(MERGE_REJECTED);
            }
        }
        self.redraw();
    }

    /// The mouse was taken away in the middle of a drag: the line goes back to where it was.
    fn capture_lost(&mut self) {
        if let Some(drag) = self.drag.take() {
            self.zones = drag.start;
            self.redraw();
        }
    }

    fn timer(&mut self, id: usize) {
        unsafe { KillTimer(self.hwnd, id) };
        match id {
            TIMER_REJECT => self.rejected = None,
            TIMER_NOTICE => self.notice = None,
            _ => return,
        }
        self.redraw();
    }

    fn activate(&mut self, target: Target) -> Cmd {
        let item = match target {
            Target::Apply => return Cmd::ApplyPopup,
            Target::Dismiss => return Cmd::ClosePopup,
            Target::Bar(item) => item,
        };
        if !self.is_enabled(item) || self.layouts.is_empty() {
            return Cmd::None;
        }
        let count = self.layouts.len();
        match item {
            Item::Monitor => return Cmd::NextMonitor,
            Item::Save => return Cmd::Save,
            Item::Cancel => return Cmd::Close,
            Item::Prev | Item::Next => {
                self.store_zones();
                self.index = (self.index + if item == Item::Next { 1 } else { count - 1 }) % count;
            }
            Item::New => {
                self.store_zones();
                self.layouts.push(Layout { id: new_id(), name: format!("레이아웃 {}", count + 1), zones: vec![RectD::new(0.0, 0.0, 1.0, 1.0)] });
                self.index = count;
            }
            Item::Duplicate => {
                self.store_zones();
                let mut copy = self.layouts[self.index.min(count - 1)].clone();
                copy.id = new_id();
                copy.name.push_str(" 복사");
                self.index = self.index.min(count - 1) + 1;
                self.layouts.insert(self.index, copy);
            }
            Item::Delete => {
                self.layouts.remove(self.index.min(count - 1));
                self.index = self.index.min(self.layouts.len() - 1);
            }
            Item::Counter | Item::Name | Item::Separator => return Cmd::None,
        }
        if self.focus.is_some_and(|f| !self.is_enabled(f)) {
            self.focus = None;
        }
        Cmd::ShowLayout
    }

    fn key_down(&mut self, vk: u16) -> Cmd {
        if vk == VK_SHIFT {
            self.refresh(); // the split preview turns
            return Cmd::None;
        }
        if self.popup.is_some() {
            return match vk {
                VK_RETURN => Cmd::ApplyPopup,
                VK_ESCAPE => Cmd::ClosePopup,
                _ => Cmd::None,
            };
        }
        match vk {
            VK_RETURN => Cmd::Save,
            VK_ESCAPE => Cmd::Close,
            // Ctrl+Z
            0x5A if key_held(VK_CONTROL) && !key_held(VK_SHIFT) && !key_held(VK_MENU) => {
                self.undo();
                Cmd::None
            }
            VK_TAB => self.move_focus(self.focus, key_held(VK_SHIFT), false),
            VK_SPACE => match self.focus {
                Some(item) => self.activate(Target::Bar(item)),
                None => Cmd::None,
            },
            _ => Cmd::None,
        }
    }

    /// Tab from `from`. `in_field` says the keyboard is in the name box now, so leaving it means taking the focus back.
    fn move_focus(&mut self, from: Option<Item>, back: bool, in_field: bool) -> Cmd {
        self.focus = next_focus(&self.focus_order(), from, back);
        match (self.focus, self.name.as_ref()) {
            (Some(Item::Name), Some(name)) => Cmd::FocusInput(name.handle(), true),
            _ if in_field => Cmd::FocusCanvas,
            _ => {
                self.redraw();
                Cmd::None
            }
        }
    }

    /// Enter, Esc or Tab pressed in one of the text fields.
    fn input_key(&mut self, id: usize, vk: u16) -> Cmd {
        match (id, vk) {
            // Enter and Esc only leave the name box, so finishing a name does not save or discard the whole edit.
            (INPUT_NAME, VK_RETURN | VK_ESCAPE) => {
                self.focus = None;
                Cmd::FocusCanvas
            }
            (INPUT_NAME, VK_TAB) => self.move_focus(Some(Item::Name), key_held(VK_SHIFT), true),
            (INPUT_WIDTH | INPUT_HEIGHT, _) => match (self.popup.as_ref(), vk) {
                (Some(_), VK_RETURN) => Cmd::ApplyPopup,
                (Some(_), VK_ESCAPE) => Cmd::ClosePopup,
                (Some(p), VK_TAB) => Cmd::FocusInput(p.boxes[if id == INPUT_WIDTH { 1 } else { 0 }].handle(), true),
                _ => Cmd::None,
            },
            _ => Cmd::None,
        }
    }

    /// Applies the popup's numbers. True when the popup is done with; false leaves it open showing why not.
    fn apply_size(&mut self, width: &str, height: &str) -> bool {
        let Some((zone, original)) = self.popup.as_ref().map(|p| (p.zone, p.original)) else { return true };
        // The popup describes one zone as it was; if that zone is no longer there, there is nothing to apply to.
        if self.zones.get(zone) != Some(&original) {
            log::write("the size popup's zone changed underneath it; nothing applied");
            return true;
        }
        let problem = match (parse_percent(width), parse_percent(height)) {
            (Some(w), Some(h)) => {
                let (new_w, new_h) = ((w - original.w).abs() > 0.0005, (h - original.h).abs() > 0.0005);
                if !new_w && !new_h {
                    return true;
                }
                match resize_zone(&self.zones, zone, new_w.then_some(w), new_h.then_some(h)) {
                    Some(next) => {
                        self.commit(next);
                        return true;
                    }
                    None => NO_EDGE,
                }
            }
            _ => BAD_NUMBER,
        };
        let height = match (self.canvas.as_ref(), self.fonts.as_ref()) {
            (Some(c), Some(f)) => (c.measure_wrapped(problem, &f.small, POPUP_INNER * self.scale) / self.scale).ceil(),
            _ => 32.0,
        };
        if let Some(p) = self.popup.as_mut() {
            p.error = Some(problem);
            p.error_height = height;
        }
        false
    }
}

// ---- actions that talk to windows (never called with the state borrowed) -------------------------------

fn redraw() {
    with_ed(|e| e.redraw());
}

fn run(hwnd: HWND, cmd: Cmd) {
    match cmd {
        Cmd::None => {}
        Cmd::Capture => unsafe {
            SetCapture(hwnd);
        },
        Cmd::Release => unsafe {
            if GetCapture() == hwnd {
                ReleaseCapture();
            }
        },
        Cmd::Close => close(hwnd),
        Cmd::Save => save(hwnd),
        Cmd::ShowLayout => show_layout(hwnd),
        Cmd::NextMonitor => next_monitor(hwnd),
        Cmd::OpenPopup(zone, plate) => open_popup(hwnd, zone, plate),
        Cmd::ClosePopup => close_popup(hwnd),
        Cmd::ApplyPopup => apply_popup(hwnd),
        Cmd::FocusCanvas => unsafe {
            SetFocus(hwnd);
            redraw();
        },
        Cmd::FocusInput(input, select_all) => {
            input.focus(select_all);
            redraw();
        }
    }
}

/// Copies what is typed in the name box into the layout being edited.
fn sync_name() {
    let Some(name) = with_ed(|e| e.name.as_ref().map(|n| n.handle())).flatten() else { return };
    let text = name.text();
    with_ed(|e| {
        if let Some(l) = e.layouts.get_mut(e.index) {
            l.name = text;
        }
    });
}

/// Shows the layout at the current index: its zones, its name, a fresh undo history.
fn show_layout(hwnd: HWND) {
    let Some((popup, name)) = with_ed(|e| {
        e.index = e.index.min(e.layouts.len().saturating_sub(1));
        e.zones = e.layouts.get(e.index).map(|l| l.zones.clone()).unwrap_or_default();
        e.undo.clear();
        e.drag = None;
        e.rejected = None;
        e.relayout();
        let name = e.name.as_ref().map(|n| n.handle()).zip(e.item_rect(Item::Name).map(|r| e.to_screen(r)));
        let text = e.layouts.get(e.index).map(|l| l.name.clone()).unwrap_or_default();
        (e.popup.take(), name.map(|(n, frame)| (n, frame, text)))
    }) else {
        return;
    };
    unsafe {
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
    if let Some((name, frame, text)) = name {
        name.set_text(&text);
        name.place(frame);
    }
    if popup.is_some() {
        drop(popup); // destroys its text fields
        unsafe { SetFocus(hwnd) };
    }
    redraw();
}

/// Sizes the window, its drawing surface, fonts and name box for the monitor being edited.
fn fit_to_monitor(hwnd: HWND) -> bool {
    let Some((monitor, old_name)) = with_ed(|e| (e.monitor.clone(), e.name.take())) else { return false };
    drop(old_name);
    let area = monitor.work_area;
    unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), area.x, area.y, area.w, area.h, SWP_NOZORDER | SWP_NOACTIVATE) };
    let s = scale_of(&monitor) as f32;
    let (Some(canvas), Some(fonts)) = (Canvas::new(area.w, area.h), Fonts::new(s)) else {
        log::write("the editor's drawing surface or fonts could not be created");
        return false;
    };
    let Some((frame, style)) = with_ed(|e| {
        e.scale = s;
        e.palette = Palette::current();
        e.canvas = Some(canvas);
        e.fonts = Some(fonts);
        e.relayout();
        (e.item_rect(Item::Name).map(|r| e.to_screen(r)).unwrap_or_default(), e.input_style(false))
    }) else {
        return false;
    };
    let Some(name) = TextInput::create(hwnd, INPUT_NAME, frame, &style, "") else {
        log::write("the editor's name box could not be created");
        return false;
    };
    with_ed(|e| e.name = Some(name));
    true
}

fn show_name() {
    if let Some(name) = with_ed(|e| e.name.as_ref().map(|n| n.handle())).flatten() {
        name.show();
    }
}

fn monitor_label(at: usize, count: usize) -> Option<String> {
    (count > 1).then(|| format!("모니터 {} / {}", at + 1, count))
}

/// Moves the editor to the next monitor, keeping every edit made so far.
fn next_monitor(hwnd: HWND) {
    let Some(current) = with_ed(|e| e.monitor.id.clone()) else { return };
    let next = with_app(|app| {
        let list = &app.monitors.list;
        let at = (list.iter().position(|m| m.id == current).unwrap_or(0) + 1) % list.len().max(1);
        let monitor = list.get(at)?.clone();
        let assigned = app.layout_for(&monitor.id).id.clone();
        Some((monitor, monitor_label(at, list.len()), assigned))
    })
    .flatten();
    let Some((monitor, label, assigned)) = next.filter(|(m, _, _)| m.id != current) else { return };
    with_ed(|e| {
        e.store_zones();
        e.monitor = monitor;
        e.monitor_label = label;
        e.mouse = None;
        if let Some(found) = e.layouts.iter().position(|l| l.id == assigned) {
            e.index = found;
        }
    });
    if !fit_to_monitor(hwnd) {
        close(hwnd);
        return;
    }
    show_layout(hwnd);
    show_name();
}

fn open_popup(hwnd: HWND, zone: usize, plate: Rect) {
    close_popup(hwnd);
    let Some((original, origin, frames, style)) = with_ed(|e| {
        let z = *e.zones.get(zone)?;
        let (s, l) = (e.scale, popup_layout(0.0));
        let (w, h) = e.size();
        let origin = popup_origin(plate, (l.size.0 * s, l.size.1 * s), (w as f32, h as f32), 12.0 * s, 8.0 * s);
        Some((z, origin, l.placed(s, origin).boxes.map(|r| e.to_screen(r)), e.input_style(true)))
    })
    .flatten() else {
        return;
    };
    let width = TextInput::create(hwnd, INPUT_WIDTH, frames[0], &style, &percent_text(original.w));
    let height = TextInput::create(hwnd, INPUT_HEIGHT, frames[1], &style, &percent_text(original.h));
    let (Some(width), Some(height)) = (width, height) else {
        log::write("the size popup's text boxes could not be created");
        return;
    };
    let handles = [width.handle(), height.handle()];
    let popup = Popup { zone, original, origin, error: None, error_height: 0.0, boxes: [width, height] };
    // Should the state be unavailable the popup comes back and is dropped here, taking its text boxes with it.
    let leftover = EDITOR.with(|slot| match slot.try_borrow_mut() {
        Ok(mut guard) => match guard.as_mut() {
            Some(e) => {
                e.popup = Some(popup);
                e.focus = None;
                None
            }
            None => Some(popup),
        },
        Err(_) => Some(popup),
    });
    if leftover.is_some() {
        return;
    }
    handles[0].show();
    handles[1].show();
    handles[0].focus(true);
    redraw();
}

fn close_popup(hwnd: HWND) {
    let popup = with_ed(|e| e.popup.take()).flatten();
    if popup.is_some() {
        drop(popup); // destroys its text fields
        unsafe { SetFocus(hwnd) };
        redraw();
    }
}

fn apply_popup(hwnd: HWND) {
    let Some(boxes) = with_ed(|e| e.popup.as_ref().map(|p| [p.boxes[0].handle(), p.boxes[1].handle()])).flatten() else { return };
    let (width, height) = (boxes[0].text(), boxes[1].text());
    if with_ed(|e| e.apply_size(&width, &height)).unwrap_or(false) {
        close_popup(hwnd);
    } else {
        redraw();
    }
}

fn save(hwnd: HWND) {
    let Some((layouts, selected, monitor_id)) = with_ed(|e| {
        e.store_zones();
        let (layouts, selected) = finalize_layouts(e.layouts.clone(), e.index, &builtin_layouts(), new_id);
        (layouts, selected, e.monitor.id.clone())
    }) else {
        return;
    };
    if layouts.is_empty() {
        return;
    }
    let stored = with_app(|app| {
        app.settings.layouts = layouts;
        app.set_layout(&monitor_id, &selected);
    });
    if stored.is_none() {
        log::write("the editor could not save: the program state was busy");
        with_ed(|e| {
            e.show_notice(SAVE_FAILED);
            e.redraw();
        });
        return;
    }
    close(hwnd);
}

/// Closes the editor without saving. Everything it holds is released here; WM_DESTROY hands control back.
fn close(hwnd: HWND) {
    let state = EDITOR.with(|slot| slot.try_borrow_mut().map(|mut guard| guard.take()));
    let Ok(state) = state else {
        // In use further up the stack (should not happen): try again once that has unwound.
        unsafe { PostMessageW(hwnd, WM_CLOSE, 0, 0) };
        return;
    };
    unsafe {
        KillTimer(hwnd, TIMER_REJECT);
        KillTimer(hwnd, TIMER_NOTICE);
        if GetCapture() == hwnd {
            ReleaseCapture();
        }
    }
    drop(state); // text fields, drawing surface, fonts
    unsafe { DestroyWindow(hwnd) };
}

/// Drag snapping and the keyboard commands stood down while the editor was open; this switches them back on.
fn resume() {
    let resumed = with_app(|app| {
        app.suspended = false;
        app.publish_stand_down();
        app.main
    });
    if resumed.is_none() {
        // The program state is busy right now; the main window finishes the job when it gets to this message.
        log::write("editor closed while the program state was busy; resuming from the main window");
        let main = unsafe { FindWindowW(wide(crate::MAIN_CLASS).as_ptr(), std::ptr::null()) };
        if main.is_null() || unsafe { PostMessageW(main, WM_APP_EDITOR_CLOSED, 0, 0) } == 0 {
            log::write("could not reach the main window; snapping stays off until ZoneSnap is restarted");
        }
    }
}

fn point(lparam: LPARAM) -> (f32, f32) {
    ((lparam & 0xFFFF) as u16 as i16 as f32, ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32)
}

unsafe extern "system" fn editor_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let (x, y) = point(lparam);
            if with_ed(|e| !std::mem::replace(&mut e.tracking_leave, true)).unwrap_or(false) {
                let mut track = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut track);
            }
            with_ed(|e| e.mouse_move(x, y));
            0
        }
        WM_MOUSELEAVE => {
            with_ed(|e| e.mouse_leave());
            0
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(lparam);
            if let Some(cmd) = with_ed(|e| e.left_down(x, y)) {
                run(hwnd, cmd);
            }
            0
        }
        WM_LBUTTONUP => {
            let (x, y) = point(lparam);
            sync_name();
            if let Some(cmd) = with_ed(|e| e.left_up(x, y)) {
                run(hwnd, cmd);
            }
            0
        }
        WM_RBUTTONDOWN => {
            let (x, y) = point(lparam);
            with_ed(|e| e.right_down(x, y));
            0
        }
        WM_CAPTURECHANGED => {
            with_ed(|e| e.capture_lost());
            0
        }
        WM_KEYDOWN => {
            sync_name();
            if let Some(cmd) = with_ed(|e| e.key_down(wparam as u16)) {
                run(hwnd, cmd);
            }
            0
        }
        WM_KEYUP => {
            if wparam as u16 == VK_SHIFT {
                with_ed(|e| e.refresh());
            }
            0
        }
        WM_APP_INPUT_KEY => {
            sync_name();
            if let Some(cmd) = with_ed(|e| e.input_key(wparam, lparam as u16)) {
                run(hwnd, cmd);
            }
            0
        }
        // The focus mark moved: on a toolbar button, or the line under a text box.
        WM_APP_INPUT_FOCUS | WM_SETFOCUS | WM_KILLFOCUS => {
            redraw();
            0
        }
        WM_TIMER => {
            with_ed(|e| e.timer(wparam));
            0
        }
        WM_SETCURSOR if (lparam & 0xFFFF) as u32 == HTCLIENT => {
            let cursor = with_ed(|e| e.cursor()).unwrap_or(IDC_ARROW);
            SetCursor(LoadCursorW(std::ptr::null_mut(), cursor));
            1
        }
        WM_ERASEBKGND => 1,
        WM_CLOSE => {
            close(hwnd);
            0
        }
        WM_DESTROY => {
            // Reached on every way out, including the window being destroyed by something other than `close`.
            let leftover = EDITOR.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.take()));
            drop(leftover);
            WINDOW.with(|w| w.set(std::ptr::null_mut()));
            resume();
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
            lpfnWndProc: Some(editor_proc),
            hInstance: unsafe { GetModuleHandleW(std::ptr::null()) },
            lpszClassName: name.as_ptr(),
            ..unsafe { std::mem::zeroed() }
        };
        unsafe { RegisterClassW(&class) };
    });
}

/// Opens the editor on the given monitor, or the one under the cursor. A second call brings the open editor forward.
pub fn open(monitor_id: Option<String>) {
    let existing = WINDOW.with(|w| w.get());
    if !existing.is_null() {
        unsafe { SetForegroundWindow(existing) };
        return;
    }
    let start = with_app(|app| {
        let list = &app.monitors.list;
        // A monitor named by the caller may have been unplugged since; then the one under the cursor is edited.
        let wanted = monitor_id.as_deref().and_then(|id| app.monitors.current(id)).and_then(|m| list.iter().position(|other| other.id == m.id));
        let under_cursor = || cursor_pos().and_then(|(x, y)| list.iter().position(|m| m.bounds.contains(x, y)));
        let at = wanted.or_else(under_cursor).unwrap_or(0);
        let monitor = list.get(at)?.clone();
        let assigned = app.layout_for(&monitor.id).id.clone();
        Some((monitor, monitor_label(at, list.len()), app.settings.layouts.clone(), assigned))
    });
    let Some((monitor, label, layouts, assigned)) = start.flatten().filter(|(_, _, layouts, _)| !layouts.is_empty()) else {
        log::write("the editor was not opened: no monitor or no layout to edit, or the program state was busy");
        return;
    };
    super::picker::close();

    register_class();
    let area = monitor.work_area;
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            wide(CLASS).as_ptr(),
            wide("ZoneSnap 구역 편집").as_ptr(),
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
        log::write("the editor window could not be created");
        return;
    }

    let index = layouts.iter().position(|l| l.id == assigned).unwrap_or(0);
    let editor = Editor {
        hwnd,
        monitor,
        monitor_label: label,
        scale: 1.0,
        palette: Palette::current(),
        layouts,
        index,
        zones: Vec::new(),
        undo: Vec::new(),
        mouse: None,
        tracking_leave: false,
        drag: None,
        rejected: None,
        notice: None,
        hover: Hover::default(),
        pressed: None,
        focus: None,
        bar: Vec::new(),
        bar_rect: Rect::default(),
        popup: None,
        name: None,
        canvas: None,
        fonts: None,
        present_failed: false,
    };
    let installed = EDITOR.with(|slot| slot.try_borrow_mut().map(|mut guard| *guard = Some(editor)).is_ok());
    if !installed {
        log::write("the editor was not opened: its state was busy");
        unsafe { DestroyWindow(hwnd) };
        return;
    }
    WINDOW.with(|w| w.set(hwnd));
    // From here on WM_DESTROY switches snapping back on, whichever way the editor goes away.
    if with_app(|app| {
        app.suspended = true;
        app.publish_stand_down();
    })
    .is_none()
    {
        log::write("the program state was busy when the editor opened; snapping stays on while editing");
    }

    if !fit_to_monitor(hwnd) {
        close(hwnd);
        return;
    }
    show_layout(hwnd); // draws the first frame, so the window appears complete
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
    show_name();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn halves() -> Vec<RectD> {
        vec![RectD::new(0.0, 0.0, 0.5, 1.0), RectD::new(0.5, 0.0, 0.5, 1.0)]
    }

    fn layout(id: &str, name: &str, zones: Vec<RectD>) -> Layout {
        Layout { id: id.into(), name: name.into(), zones }
    }

    #[test]
    fn toolbar_items_follow_each_other_with_the_designed_gaps() {
        let (items, width) = toolbar_layout(None, 20.0);
        assert_eq!(width, 608.0);
        let rect = |item: Item| items.iter().find(|(i, _)| *i == item).map(|(_, r)| *r).unwrap();
        assert_eq!(rect(Item::Prev), Rect::new(13.0, 12.0, 32.0, 32.0));
        assert_eq!(rect(Item::Counter), Rect::new(49.0, 12.0, 34.0, 32.0));
        assert_eq!(rect(Item::Next).x, 91.0);
        assert_eq!(rect(Item::Name), Rect::new(131.0, 12.0, 180.0, 32.0));
        assert_eq!(rect(Item::Separator), Rect::new(423.0, 18.0, 1.0, 20.0));
        assert_eq!(rect(Item::Cancel).right(), width - 13.0);
        assert!(!items.iter().any(|(i, _)| *i == Item::Monitor));
    }

    #[test]
    fn toolbar_grows_by_the_monitor_button_and_a_wide_counter() {
        let (items, width) = toolbar_layout(Some(77.5), 41.2);
        assert_eq!(items[0], (Item::Monitor, Rect::new(13.0, 12.0, 100.0, 32.0)));
        assert_eq!(width, 608.0 + 100.0 + 12.0 + (42.0 - 34.0));
    }

    #[test]
    fn tab_walks_the_toolbar_and_passes_through_the_canvas() {
        let order = [Item::Prev, Item::Next, Item::Name];
        assert_eq!(next_focus(&order, None, false), Some(Item::Prev));
        assert_eq!(next_focus(&order, Some(Item::Next), false), Some(Item::Name));
        assert_eq!(next_focus(&order, Some(Item::Name), false), None);
        assert_eq!(next_focus(&order, None, true), Some(Item::Name));
        assert_eq!(next_focus(&order, Some(Item::Prev), true), None);
        // An item that is no longer in the order (a button that became disabled) starts over.
        assert_eq!(next_focus(&order, Some(Item::Delete), false), Some(Item::Prev));
    }

    #[test]
    fn popup_layout_matches_the_design_and_grows_with_an_error() {
        let l = popup_layout(0.0);
        assert_eq!(l.size, (254.0, 191.0));
        assert_eq!(l.boxes[0], Rect::new(137.0, 50.0, 100.0, 32.0));
        assert_eq!(l.boxes[1].y, 90.0);
        assert_eq!((l.apply.x, l.cancel.x, l.apply.y), (93.0, 169.0, 142.0));
        let e = popup_layout(32.0);
        assert_eq!(e.error, Rect::new(17.0, 136.0, 220.0, 32.0));
        assert_eq!(e.size.1, 191.0 + 6.0 + 32.0);
        assert_eq!(e.boxes, l.boxes);
    }

    #[test]
    fn popup_layout_is_placed_at_the_popup_corner_in_pixels() {
        let l = popup_layout(0.0).placed(1.5, (100.0, 200.0));
        assert_eq!(l.size, (381.0, 287.0));
        assert_eq!(l.boxes[0], Rect::new(100.0 + 206.0, 200.0 + 75.0, 150.0, 48.0));
    }

    #[test]
    fn popup_goes_under_the_plate_or_above_it_and_stays_inside() {
        let size = (254.0, 191.0);
        let window = (1920.0, 1040.0);
        assert_eq!(popup_origin(Rect::new(900.0, 500.0, 120.0, 40.0), size, window, 12.0, 8.0), (833.0, 548.0));
        // No room below: above the plate.
        assert_eq!(popup_origin(Rect::new(900.0, 900.0, 120.0, 40.0), size, window, 12.0, 8.0).1, 900.0 - 8.0 - 191.0);
        // Near the sides it is pushed back in.
        assert_eq!(popup_origin(Rect::new(0.0, 100.0, 40.0, 40.0), size, window, 12.0, 8.0).0, 12.0);
        assert_eq!(popup_origin(Rect::new(1880.0, 100.0, 40.0, 40.0), size, window, 12.0, 8.0).0, 1920.0 - 254.0 - 12.0);
        // A window smaller than the popup still gets a sane corner.
        assert_eq!(popup_origin(Rect::new(0.0, 0.0, 40.0, 40.0), size, (200.0, 150.0), 12.0, 8.0), (12.0, 12.0));
    }

    #[test]
    fn edges_are_found_within_reach_and_only_along_their_length() {
        let zones = vec![RectD::new(0.0, 0.0, 0.5, 0.5), RectD::new(0.5, 0.0, 0.5, 0.5), RectD::new(0.0, 0.5, 1.0, 0.5)];
        let e = edge_at(&zones, 1003.0, 100.0, 2000.0, 1000.0, 6.0).expect("vertical edge");
        assert_eq!((e.orientation, e.pos), (Orientation::Vertical, 0.5));
        assert!(edge_at(&zones, 1010.0, 100.0, 2000.0, 1000.0, 6.0).is_none());
        // Below the horizontal line the vertical one does not exist.
        assert!(edge_at(&zones, 1000.0, 700.0, 2000.0, 1000.0, 6.0).is_none());
        assert_eq!(edge_at(&zones, 300.0, 495.0, 2000.0, 1000.0, 6.0).map(|e| e.orientation), Some(Orientation::Horizontal));
    }

    #[test]
    fn zone_under_a_point() {
        let zones = halves();
        assert_eq!(zone_at(&zones, 0.25, 0.5), Some(0));
        assert_eq!(zone_at(&zones, 0.5, 0.5), Some(1));
        assert_eq!(zone_at(&zones, 1.0, 0.5), None);
    }

    #[test]
    fn split_snaps_to_centres_and_other_lines_unless_free() {
        let zones = vec![RectD::new(0.0, 0.0, 0.6, 1.0), RectD::new(0.6, 0.0, 0.4, 0.5), RectD::new(0.6, 0.5, 0.4, 0.5)];
        // Near the middle of zone 0.
        assert_eq!(split_position(&zones, 0, Orientation::Vertical, 0.302, 0.004, false), 0.3);
        // A horizontal split of zone 0 lines up with the line between zones 1 and 2.
        assert_eq!(split_position(&zones, 0, Orientation::Horizontal, 0.497, 0.004, false), 0.5);
        assert_eq!(split_position(&zones, 0, Orientation::Vertical, 0.302, 0.004, true), 0.302);
        assert_eq!(split_position(&zones, 0, Orientation::Vertical, 0.2, 0.004, false), 0.2);
        assert!(split_allowed(&zones[0], Orientation::Vertical, 0.3));
        assert!(!split_allowed(&zones[0], Orientation::Vertical, 0.58));
        assert!(!split_allowed(&zones[1], Orientation::Horizontal, 0.02));
    }

    #[test]
    fn a_dragged_line_snaps_to_fractions_and_other_lines_but_not_to_itself() {
        let zones = vec![RectD::new(0.0, 0.0, 0.4, 1.0), RectD::new(0.4, 0.0, 0.3, 1.0), RectD::new(0.7, 0.0, 0.3, 1.0)];
        let edge = layout_ops::find_edges(&zones)[0];
        assert_eq!(edge.pos, 0.4);
        assert_eq!(drag_target(&zones, edge, 0.335, 0.004, false), 1.0 / 3.0);
        assert_eq!(drag_target(&zones, edge, 0.402, 0.004, false), 0.402); // its own position is not a magnet
        assert_eq!(drag_target(&zones, edge, 0.335, 0.004, true), 0.335);
    }

    #[test]
    fn the_dragged_line_is_followed_even_when_the_move_is_clamped() {
        let start = halves();
        let edge = layout_ops::find_edges(&start)[0];
        let moved = layout_ops::move_edge(&start, edge, 0.99);
        let pos = current_position(&start, &moved, edge);
        assert!((pos - 0.95).abs() < 1e-9);
        let now = layout_ops::find_edges(&moved)[0];
        assert!(is_dragged(&now, &edge, pos));
        assert!(!is_dragged(&now, &edge, 0.5));
    }

    #[test]
    fn resizing_moves_the_far_line_or_the_near_one_at_the_screen_edge() {
        let zones = halves();
        let wider = resize_zone(&zones, 0, Some(0.7), None).expect("left zone has a right line");
        assert!((wider[0].w - 0.7).abs() < 1e-9 && (wider[1].x - 0.7).abs() < 1e-9);
        let last = resize_zone(&zones, 1, Some(0.3), None).expect("right zone moves its left line");
        assert!((last[1].x - 0.7).abs() < 1e-9 && (last[1].w - 0.3).abs() < 1e-9);
        // Full height: there is no horizontal line to move.
        assert_eq!(resize_zone(&zones, 0, None, Some(0.5)), None);
        assert_eq!(resize_zone(&zones, 5, Some(0.5), None), None);
        // Width works even though height cannot.
        assert!(resize_zone(&zones, 0, Some(0.6), Some(0.5)).is_some());
    }

    #[test]
    fn percentages_show_one_decimal_only_when_needed() {
        assert_eq!(percent_text(0.5), "50");
        assert_eq!(percent_text(1.0 / 3.0), "33.3");
        assert_eq!(percent_text(0.125), "12.5");
        assert_eq!(percent_text(1.0), "100");
        assert_eq!(percent_text(0.29999999999), "30");
    }

    #[test]
    fn size_entry_accepts_numbers_from_5_to_100() {
        assert_eq!(parse_percent(" 50 "), Some(0.5));
        assert!(parse_percent("33.3%").is_some_and(|v| (v - 0.333).abs() < 1e-12));
        assert_eq!(parse_percent("12.5 %"), Some(0.125));
        assert_eq!(parse_percent("5"), Some(0.05));
        assert_eq!(parse_percent("100"), Some(1.0));
        for bad in ["", "abc", "4.9", "100.1", "-20", "NaN", "inf", "50,5", "%"] {
            assert_eq!(parse_percent(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn plate_shows_number_share_and_pixels() {
        let text = plate_text(1, &RectD::new(0.5, 0.0, 0.5, 1.0 / 3.0), PixelRect::new(0, 0, 1920, 1040));
        assert_eq!(text, "2  ·  50% × 33.3%  ·  960 × 347 px");
    }

    #[test]
    fn an_edited_builtin_is_saved_as_a_copy_and_stays_selected() {
        let builtins = builtin_layouts();
        let mut edited = builtins[0].clone();
        edited.zones = vec![RectD::new(0.0, 0.0, 0.3, 1.0), RectD::new(0.3, 0.0, 0.7, 1.0)];
        let layouts = vec![edited.clone(), builtins[1].clone(), layout("mine", "  ", halves())];
        let (result, selected) = finalize_layouts(layouts, 0, &builtins, || "fresh".to_string());
        assert_eq!(result.len(), 4);
        assert_eq!(result[0], builtins[0]);
        assert_eq!((result[1].id.as_str(), result[1].name.as_str()), ("fresh", "2분할 (수정)"));
        assert_eq!(result[1].zones, edited.zones);
        assert_eq!(result[2], builtins[1]);
        assert_eq!(result[3].name, "레이아웃 4");
        assert_eq!(selected, "fresh");
    }

    #[test]
    fn untouched_and_renamed_layouts_are_saved_as_they_are() {
        let builtins = builtin_layouts();
        let mut renamed = builtins[0].clone();
        renamed.name = "둘".into();
        let mut edited_and_renamed = builtins[1].clone();
        edited_and_renamed.name = "내 것".into();
        edited_and_renamed.zones = halves();
        let layouts = vec![renamed.clone(), edited_and_renamed, layout("mine", "작업", halves())];
        let (result, selected) = finalize_layouts(layouts, 2, &builtins, || "fresh".to_string());
        assert_eq!(result[0], renamed);
        assert_eq!(result[1], builtins[1]);
        assert_eq!((result[2].id.as_str(), result[2].name.as_str()), ("fresh", "내 것"));
        assert_eq!(selected, "mine");
    }
}
