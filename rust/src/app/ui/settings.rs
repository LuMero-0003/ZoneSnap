//! The settings window: hotkeys, the snap key and the start-up options. An ordinary window, drawn as a whole
//! (no child controls), with its own keyboard focus among the controls.
use super::theme::{self, ButtonKind, ButtonState, Palette, Rect};
use crate::app::gfx::{Align, Canvas, Font, ICON_FONTS, UI_FONTS};
use crate::app::monitors::scale_of;
use crate::app::state::with_app;
use crate::app::win::{cursor_pos, wide};
use crate::app::{arrows, autostart, hotkeys, log};
use crate::model::HotkeySettings;
use std::cell::{Cell, RefCell};
use std::sync::Once;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, TrackMouseEvent, MOD_ALT, MOD_CONTROL, MOD_SHIFT, MOD_WIN, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_ESCAPE, VK_LWIN,
    VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const CLASS: &str = "ZoneSnapSettings";
const STYLE: u32 = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU;
const SNAP_KEYS: [&str; 5] = ["Alt", "Ctrl", "Shift", "Win", "None"];

const NEEDS_MODIFIER: &str = "단축키에는 Ctrl, Alt, Shift, Win 중 하나 이상이 포함되어야 합니다.";
const SAME_HOTKEY: &str = "구역 편집과 레이아웃 선택에 같은 단축키를 쓸 수 없습니다.";
const BUSY: &str = "지금은 설정을 적용할 수 없습니다. 잠시 후 다시 시도하세요.";
const AUTOSTART_FAILED: &str = "단축키는 저장했지만 Windows 시작 시 실행 설정을 바꾸지 못했습니다.";

// ---- pure logic (unit tested) ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Ctl {
    Editor,
    Picker,
    Number,
    SnapKey,
    Arrows,
    Autostart,
    Save,
    Cancel,
}

/// The order the Tab key visits the controls in.
const TAB_ORDER: [Ctl; 8] = [Ctl::Editor, Ctl::Picker, Ctl::Number, Ctl::SnapKey, Ctl::Arrows, Ctl::Autostart, Ctl::Save, Ctl::Cancel];

impl Ctl {
    fn is_check(self) -> bool {
        matches!(self, Ctl::Arrows | Ctl::Autostart)
    }

    /// Which of the three hotkey values a capture box edits.
    fn capture_index(self) -> Option<usize> {
        [Ctl::Editor, Ctl::Picker, Ctl::Number].iter().position(|&c| c == self)
    }
}

fn next_in_tab_order(current: Option<Ctl>, back: bool) -> Ctl {
    let n = TAB_ORDER.len();
    match current.and_then(|c| TAB_ORDER.iter().position(|&t| t == c)) {
        Some(i) => TAB_ORDER[if back { (i + n - 1) % n } else { (i + 1) % n }],
        None => TAB_ORDER[if back { n - 1 } else { 0 }],
    }
}

struct RowSpec {
    ctl: Ctl,
    label: &'static str,
    description: Option<&'static str>,
}

const HOTKEY_ROWS: [RowSpec; 5] = [
    RowSpec { ctl: Ctl::Editor, label: "구역 편집", description: None },
    RowSpec { ctl: Ctl::Picker, label: "레이아웃 선택", description: None },
    RowSpec { ctl: Ctl::Number, label: "구역 번호로 이동", description: Some("여기서 정한 키 + 숫자 1~9") },
    RowSpec { ctl: Ctl::SnapKey, label: "스냅 키", description: Some("드래그 중 이 키를 누르고 있을 때만 구역에 맞춥니다") },
    RowSpec { ctl: Ctl::Arrows, label: "Win+방향키로 이웃 구역 이동 (Windows 기본 스냅 대신)", description: None },
];
const GENERAL_ROWS: [RowSpec; 1] = [RowSpec { ctl: Ctl::Autostart, label: "Windows 시작 시 실행", description: None }];

#[derive(Clone, Debug, PartialEq)]
struct Row {
    ctl: Ctl,
    label: &'static str,
    description: Option<(&'static str, Rect)>,
    label_rect: Rect,
    /// The button, or for a check box the strip that takes its clicks (the box is at its left end).
    control: Rect,
    /// The hairline above the row, for every row but a card's first.
    separator: Option<Rect>,
}

/// Everything in the window, in 96-DPI units.
#[derive(Clone, Debug, PartialEq)]
struct Layout {
    size: (f32, f32),
    headers: [Rect; 2],
    cards: [Rect; 2],
    rows: Vec<Row>,
    error: Option<Rect>,
    footer: Rect,
    save: Rect,
    cancel: Rect,
}

const WIDTH: f32 = 520.0;
const CONTENT: f32 = WIDTH - 48.0;
const CONTROL_WIDTH: f32 = 196.0;

/// Lays out one card's rows from `top` down; returns the card's rectangle.
fn card(specs: &[RowSpec], top: f32, wrapped_height: &dyn Fn(&str, f32) -> f32, rows: &mut Vec<Row>) -> Rect {
    let text_x = 24.0 + 1.0 + 16.0;
    let inner = CONTENT - 2.0 - 32.0;
    let mut y = top + 1.0;
    for (i, spec) in specs.iter().enumerate() {
        let separator = (i > 0).then(|| Rect::new(text_x, y, inner, 1.0));
        if separator.is_some() {
            y += 1.0;
        }
        let check = spec.ctl.is_check();
        let text_width = if check { inner } else { inner - CONTROL_WIDTH };
        let label_height = if check { 20.0 } else { 19.0 };
        let description_height = spec.description.map(|d| wrapped_height(d, text_width));
        let text_height = label_height + description_height.map_or(0.0, |h| 4.0 + h);
        let content = text_height.max(52.0);
        let (row_top, text_top) = (y + 10.0, y + 10.0 + ((content - text_height) / 2.0).floor());
        let label_rect = Rect::new(text_x, text_top, text_width, label_height);
        rows.push(Row {
            ctl: spec.ctl,
            label: spec.label,
            description: spec.description.zip(description_height).map(|(d, h)| (d, Rect::new(text_x, text_top + label_height + 4.0, text_width, h))),
            label_rect,
            control: if check { label_rect } else { Rect::new(text_x + text_width, row_top + ((content - 32.0) / 2.0).floor(), CONTROL_WIDTH, 32.0) },
            separator,
        });
        y += content + 20.0;
    }
    Rect::new(24.0, top, CONTENT, y + 1.0 - top)
}

/// `wrapped_height(text, width)` is the height of 12-unit text wrapped to a width; `error_height` that of the
/// error message, when one is showing.
fn layout(wrapped_height: &dyn Fn(&str, f32) -> f32, error_height: Option<f32>) -> Layout {
    let mut rows = Vec::new();
    let header = |y: f32| Rect::new(24.0, y, CONTENT, 21.0);
    let first_header = header(24.0);
    let first_card = card(&HOTKEY_ROWS, first_header.bottom() + 8.0, wrapped_height, &mut rows);
    let second_header = header(first_card.bottom() + 24.0);
    let second_card = card(&GENERAL_ROWS, second_header.bottom() + 8.0, wrapped_height, &mut rows);
    let mut y = second_card.bottom() + 24.0;
    let error = error_height.map(|h| Rect::new(24.0, y + 12.0, CONTENT, h));
    if let Some(e) = error {
        y = e.bottom();
    }
    let footer = Rect::new(0.0, y + 24.0, WIDTH, 72.0);
    let cancel = Rect::new(WIDTH - 24.0 - 96.0, footer.y + 20.0, 96.0, 32.0);
    Layout {
        size: (WIDTH, footer.bottom()),
        headers: [first_header, second_header],
        cards: [first_card, second_card],
        rows,
        error,
        footer,
        save: Rect::new(cancel.x - 8.0 - 96.0, cancel.y, 96.0, 32.0),
        cancel,
    }
}

impl Layout {
    fn control(&self, ctl: Ctl) -> Rect {
        match ctl {
            Ctl::Save => self.save,
            Ctl::Cancel => self.cancel,
            _ => self.rows.iter().find(|r| r.ctl == ctl).map(|r| r.control).unwrap_or_default(),
        }
    }

    fn control_at(&self, x: f32, y: f32) -> Option<Ctl> {
        TAB_ORDER.into_iter().find(|&c| self.control(c).contains(x, y))
    }
}

#[derive(Debug, PartialEq)]
enum Capture {
    Ignore,
    /// Modifiers held so far, shown until they are released.
    Pending(String),
    Accept(String),
    Cancel,
}

fn is_modifier_key(vk: u32) -> bool {
    matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5)
}

/// What a key press means to a hotkey box that is recording. `modifiers` are the MOD_ flags held right now.
fn capture_key(modifiers_only: bool, vk: u32, modifiers: u32) -> Capture {
    if vk == VK_ESCAPE as u32 {
        return Capture::Cancel;
    }
    let modifier = is_modifier_key(vk);
    if modifiers_only {
        // Shown as it is held; accepted when the keys are released.
        return if modifier && modifiers != 0 { Capture::Pending(hotkeys::format_modifiers(modifiers)) } else { Capture::Ignore };
    }
    if modifier || modifiers == 0 {
        return Capture::Ignore;
    }
    match hotkeys::key_name(vk) {
        Some(key) => Capture::Accept(format!("{}+{}", hotkeys::format_modifiers(modifiers), key)),
        None => Capture::Ignore, // a key that cannot be a hotkey: keep waiting
    }
}

/// How a stored hotkey is shown: "Ctrl+Alt+E" → "Ctrl + Alt + E".
fn display(value: &str) -> String {
    value.replace('+', " + ")
}

/// Why these hotkeys cannot be used, before even trying to register them.
fn validate(h: &HotkeySettings) -> Option<&'static str> {
    if hotkeys::parse(&h.editor).is_none() || hotkeys::parse(&h.picker).is_none() || hotkeys::parse_modifiers(&h.zone_number_modifiers).is_none() {
        Some(NEEDS_MODIFIER)
    } else if h.editor.eq_ignore_ascii_case(&h.picker) {
        Some(SAME_HOTKEY)
    } else {
        None
    }
}

fn normalize_snap_key(name: &str) -> &'static str {
    SNAP_KEYS.into_iter().find(|k| k.eq_ignore_ascii_case(name)).unwrap_or("None")
}

fn next_snap_key(current: &str) -> &'static str {
    let at = SNAP_KEYS.iter().position(|k| *k == current).unwrap_or(SNAP_KEYS.len() - 1);
    SNAP_KEYS[(at + 1) % SNAP_KEYS.len()]
}

// ---- window ----------------------------------------------------------------------------------------------

enum Cmd {
    None,
    Save,
    Close,
}

struct State {
    hwnd: HWND,
    scale: f32,
    layout: Layout,
    /// Editor hotkey, picker hotkey, zone-number modifiers.
    values: [String; 3],
    /// The box that is recording a key combination, and what has been held so far.
    capturing: Option<usize>,
    pending: String,
    snap_key: &'static str,
    arrows: bool,
    autostart: bool,
    error: Option<String>,
    focus: Option<Ctl>,
    hover: Option<Ctl>,
    pressed: Option<Ctl>,
    tracking_leave: bool,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static WINDOW: Cell<HWND> = const { Cell::new(std::ptr::null_mut()) };
}

fn with_state<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.as_mut().map(f)))
}

fn held_modifiers() -> u32 {
    let held = |vk: u16| unsafe { GetKeyState(vk as i32) < 0 };
    let mut flags = 0;
    for (keys, flag) in [(&[VK_CONTROL][..], MOD_CONTROL), (&[VK_MENU][..], MOD_ALT), (&[VK_SHIFT][..], MOD_SHIFT), (&[VK_LWIN, VK_RWIN][..], MOD_WIN)] {
        if keys.iter().any(|&k| held(k)) {
            flags |= flag;
        }
    }
    flags
}

/// Measures the wrapping texts at this scale and lays the window out.
fn measured_layout(scale: f32, error: Option<&str>) -> Layout {
    let tools = Canvas::new(1, 1).zip(Font::new(UI_FONTS, 12.0 * scale, false));
    let height = |text: &str, width: f32| match &tools {
        Some((c, font)) => (c.measure_wrapped(text, font, width * scale) / scale).ceil(),
        None => 16.0,
    };
    layout(&height, error.map(|e| height(e, CONTENT)))
}

impl State {
    fn relayout(&mut self) {
        self.layout = measured_layout(self.scale, self.error.as_deref());
    }

    /// The window's outer size in pixels for its content at this scale.
    fn outer_size(&self) -> (i32, i32) {
        outer_size(&self.layout, self.scale)
    }

    fn invalidate(&self) {
        unsafe { InvalidateRect(self.hwnd, std::ptr::null(), 0) };
    }

    fn control_at(&self, lparam: LPARAM) -> Option<Ctl> {
        let (x, y) = ((lparam & 0xFFFF) as u16 as i16 as f32, ((lparam >> 16) & 0xFFFF) as u16 as i16 as f32);
        self.layout.control_at(x / self.scale, y / self.scale)
    }

    fn stop_capture(&mut self, accept: bool) {
        if let Some(i) = self.capturing.take() {
            if accept && !self.pending.is_empty() {
                self.values[i] = std::mem::take(&mut self.pending);
            }
        }
        self.pending.clear();
    }

    fn set_focus(&mut self, ctl: Option<Ctl>) {
        // A box stops recording when the focus leaves it.
        if self.capturing.is_some() && ctl.and_then(Ctl::capture_index) != self.capturing {
            self.stop_capture(false);
        }
        self.focus = ctl;
    }

    fn activate(&mut self, ctl: Ctl) -> Cmd {
        match ctl {
            Ctl::Editor | Ctl::Picker | Ctl::Number => {
                self.capturing = ctl.capture_index();
                self.pending.clear();
            }
            Ctl::SnapKey => self.snap_key = next_snap_key(self.snap_key),
            Ctl::Arrows => self.arrows = !self.arrows,
            Ctl::Autostart => self.autostart = !self.autostart,
            Ctl::Save => return Cmd::Save,
            Ctl::Cancel => return Cmd::Close,
        }
        Cmd::None
    }

    /// Returns None when the key is not ours and should get its default handling.
    fn key_down(&mut self, vk: u32, system: bool) -> Option<Cmd> {
        if let Some(i) = self.capturing {
            match capture_key(i == 2, vk, held_modifiers()) {
                Capture::Cancel => self.stop_capture(false),
                Capture::Pending(text) => self.pending = text,
                Capture::Accept(text) => {
                    self.pending = text;
                    self.stop_capture(true);
                }
                Capture::Ignore => {}
            }
            self.invalidate();
            return Some(Cmd::None);
        }
        if system {
            return None;
        }
        let cmd = match vk as u16 {
            VK_ESCAPE => Cmd::Close,
            VK_TAB => {
                let back = unsafe { GetKeyState(VK_SHIFT as i32) < 0 };
                self.focus = Some(next_in_tab_order(self.focus, back));
                Cmd::None
            }
            VK_SPACE => self.focus.map_or(Cmd::None, |c| self.activate(c)),
            // Enter presses a button but, as usual, does not tick a check box.
            VK_RETURN => self.focus.filter(|c| !c.is_check()).map_or(Cmd::None, |c| self.activate(c)),
            _ => return None,
        };
        self.invalidate();
        Some(cmd)
    }

    /// The zone-number box takes the modifiers held when the first of them is released.
    fn key_up(&mut self) -> bool {
        if self.capturing == Some(2) && !self.pending.is_empty() {
            self.stop_capture(true);
            self.invalidate();
            return true;
        }
        self.capturing.is_some()
    }

    fn candidate(&self) -> HotkeySettings {
        HotkeySettings {
            editor: self.values[0].clone(),
            picker: self.values[1].clone(),
            zone_number_modifiers: self.values[2].clone(),
            override_win_arrows: self.arrows,
            snap_key: self.snap_key.to_string(),
        }
    }

    fn button_state(&self, ctl: Ctl) -> ButtonState {
        ButtonState { hover: self.hover == Some(ctl), pressed: self.pressed == Some(ctl), focused: self.focus == Some(ctl), disabled: false }
    }

    fn draw(&self, c: &mut Canvas) {
        let (s, p) = (self.scale, Palette::current());
        let fonts = (
            Font::new(UI_FONTS, 14.0 * s, false),
            Font::new(UI_FONTS, 14.0 * s, true),
            Font::new(UI_FONTS, 12.0 * s, false),
            Font::new(UI_FONTS, 16.0 * s, true),
            Font::new(UI_FONTS, 13.0 * s, true),
            Font::new(ICON_FONTS, 12.0 * s, false), // icon fonts have no bold face
        );
        c.clear(p.window_surface());
        let (Some(text), Some(bold), Some(small), Some(title), Some(key), Some(icon)) = fonts else {
            log::write("the settings window could not be drawn: no usable font");
            return;
        };
        let l = &self.layout;
        let thin = s.max(1.0);

        for (header, name) in l.headers.iter().zip(["단축키", "일반"]) {
            let r = header.scaled(s);
            c.text(name, &title, r.x, r.y, r.w, r.h, p.text_primary(), Align::Start, Align::Center);
        }
        for card in l.cards {
            theme::panel(c, card.scaled(s), 8.0 * s, p.surface(), p.border(), thin);
        }
        for row in &l.rows {
            if let Some(line) = row.separator {
                let r = line.scaled(s);
                c.fill_rect(r.x, r.y, r.w, r.h, p.border());
            }
            let (label, control) = (row.label_rect.scaled(s), row.control.scaled(s));
            let st = self.button_state(row.ctl);
            let checked = match row.ctl {
                Ctl::Arrows => Some(self.arrows),
                Ctl::Autostart => Some(self.autostart),
                _ => None,
            };
            if let Some(checked) = checked {
                theme::checkbox(c, &p, control.x, control.y, checked, st.focused, &icon, s);
                c.text(row.label, &text, label.x + 30.0 * s, label.y, label.w - 30.0 * s, label.h, p.text_primary(), Align::Start, Align::Center);
                continue;
            }
            c.text(row.label, &text, label.x, label.y, label.w, label.h, p.text_primary(), Align::Start, Align::Center);
            if let Some((description, rect)) = row.description {
                let r = rect.scaled(s);
                c.text_wrapped(description, &small, r.x, r.y, r.w, r.h + 2.0 * s, p.text_secondary());
            }
            match row.ctl.capture_index() {
                Some(i) => {
                    let recording = self.capturing == Some(i);
                    let shown = if !recording {
                        display(&self.values[i])
                    } else if self.pending.is_empty() {
                        "단축키를 누르세요".to_string()
                    } else {
                        self.pending.clone()
                    };
                    theme::button(c, &p, ButtonKind::Secondary, control, &shown, &key, st, s, recording.then(|| p.accent()));
                }
                None => {
                    let shown = if self.snap_key == "None" { "키 없이 항상" } else { self.snap_key };
                    theme::button(c, &p, ButtonKind::Secondary, control, shown, &key, st, s, None);
                }
            }
        }
        if let (Some(rect), Some(message)) = (l.error, self.error.as_deref()) {
            let r = rect.scaled(s);
            c.text_wrapped(message, &small, r.x, r.y, r.w, r.h + 2.0 * s, p.danger());
        }

        let footer = l.footer.scaled(s);
        c.fill_rect(footer.x, footer.y, footer.w, footer.h, p.surface());
        c.fill_rect(footer.x, footer.y, footer.w, thin, p.border());
        theme::button(c, &p, ButtonKind::Primary, l.save.scaled(s), "저장", &bold, self.button_state(Ctl::Save), s, None);
        theme::button(c, &p, ButtonKind::Secondary, l.cancel.scaled(s), "취소", &text, self.button_state(Ctl::Cancel), s, None);
    }
}

fn outer_size(layout: &Layout, scale: f32) -> (i32, i32) {
    let (w, h) = ((layout.size.0 * scale).round() as i32, (layout.size.1 * scale).round() as i32);
    let mut r = RECT { left: 0, top: 0, right: w, bottom: h };
    if unsafe { AdjustWindowRectExForDpi(&mut r, STYLE, 0, 0, (scale * 96.0).round() as u32) } == 0 {
        log::write("AdjustWindowRectExForDpi failed; the settings window may be cut short");
    }
    (r.right - r.left, r.bottom - r.top)
}

/// Registers the candidate hotkeys and stores them. When any cannot be registered the previous ones are put
/// back, nothing is stored, and the reason is returned.
fn apply_hotkeys(candidate: HotkeySettings) -> Option<String> {
    let failed = with_app(|app| {
        let failed = app.hotkeys.apply(app.main, &candidate);
        if !failed.is_empty() {
            let previous = app.settings.hotkeys.clone();
            let lost = app.hotkeys.apply(app.main, &previous);
            if !lost.is_empty() {
                log::write(&format!("after a refused change, these hotkeys could not be registered again: {}", lost.join(", ")));
            }
            return failed;
        }
        arrows::set_enabled(candidate.override_win_arrows);
        app.settings.hotkeys = candidate;
        app.save();
        failed
    });
    match failed {
        None => {
            log::write("settings not applied: the program state was busy");
            Some(BUSY.to_string())
        }
        Some(failed) if failed.is_empty() => None,
        Some(failed) => Some(format!("다른 프로그램이 사용 중이라 등록할 수 없습니다: {}. 변경 내용은 저장되지 않았습니다.", failed.join(", "))),
    }
}

/// Shows a message above the buttons; the window grows to make room.
fn show_error(hwnd: HWND, message: String) {
    let size = with_state(|st| {
        st.error = Some(message);
        st.relayout();
        st.outer_size()
    });
    if let Some((w, h)) = size {
        unsafe {
            SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE);
            InvalidateRect(hwnd, std::ptr::null(), 0);
        }
    }
}

fn save(hwnd: HWND) {
    let Some((candidate, autostart_wanted)) = with_state(|st| (st.candidate(), st.autostart)) else { return };
    let problem = validate(&candidate).map(str::to_string).or_else(|| apply_hotkeys(candidate));
    if let Some(problem) = problem {
        show_error(hwnd, problem);
        return;
    }
    if let Err(code) = autostart::set(autostart_wanted) {
        log::write(&format!("changing the startup entry failed (error {code})"));
        show_error(hwnd, AUTOSTART_FAILED.to_string());
        return;
    }
    unsafe { DestroyWindow(hwnd) };
}

fn run(hwnd: HWND, cmd: Cmd) {
    match cmd {
        Cmd::None => {}
        Cmd::Save => save(hwnd),
        Cmd::Close => unsafe {
            DestroyWindow(hwnd);
        },
    }
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(hwnd, &mut ps);
            if !dc.is_null() {
                let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut client);
                if let Some(mut canvas) = Canvas::new(client.right, client.bottom) {
                    if with_state(|st| st.draw(&mut canvas)).is_some() {
                        canvas.blit(dc, 0, 0);
                    }
                }
            }
            EndPaint(hwnd, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_MOUSEMOVE => {
            let track = with_state(|st| {
                let hover = st.control_at(lparam);
                if hover != st.hover {
                    st.hover = hover;
                    st.invalidate();
                }
                !std::mem::replace(&mut st.tracking_leave, true)
            });
            if track == Some(true) {
                let mut event = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut event);
            }
            0
        }
        WM_MOUSELEAVE => {
            with_state(|st| {
                st.tracking_leave = false;
                st.hover = None;
                st.pressed = None;
                st.invalidate();
            });
            0
        }
        WM_LBUTTONDOWN => {
            with_state(|st| {
                if let Some(ctl) = st.control_at(lparam) {
                    st.set_focus(Some(ctl));
                    st.pressed = Some(ctl);
                    st.invalidate();
                }
            });
            0
        }
        WM_LBUTTONUP => {
            let cmd = with_state(|st| {
                let cmd = match st.pressed.take() {
                    Some(ctl) if st.control_at(lparam) == Some(ctl) => st.activate(ctl),
                    _ => Cmd::None,
                };
                st.invalidate();
                cmd
            });
            run(hwnd, cmd.unwrap_or(Cmd::None));
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => match with_state(|st| st.key_down(wparam as u32, msg == WM_SYSKEYDOWN)).flatten() {
            Some(cmd) => {
                run(hwnd, cmd);
                0
            }
            None => DefWindowProcW(hwnd, msg, wparam, lparam),
        },
        WM_KEYUP | WM_SYSKEYUP => {
            if with_state(|st| st.key_up()) == Some(true) {
                0
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        // While a box is recording, Alt combinations must not ring the bell or open the window menu.
        WM_SYSCHAR if with_state(|st| st.capturing.is_some()) == Some(true) => 0,
        WM_KILLFOCUS => {
            with_state(|st| {
                st.stop_capture(false);
                st.pressed = None;
                st.invalidate();
            });
            0
        }
        WM_DPICHANGED => {
            let suggested = (lparam as *const RECT).as_ref().copied();
            let size = with_state(|st| {
                st.scale = ((wparam & 0xFFFF) as f32 / 96.0).max(0.25);
                st.relayout();
                st.outer_size()
            });
            if let (Some(r), Some((w, h))) = (suggested, size) {
                SetWindowPos(hwnd, std::ptr::null_mut(), r.left, r.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                InvalidateRect(hwnd, std::ptr::null(), 0);
            }
            0
        }
        WM_DESTROY => {
            let state = STATE.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.take()));
            drop(state);
            WINDOW.with(|w| w.set(std::ptr::null_mut()));
            0
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| unsafe {
        let name = wide(CLASS);
        let instance = GetModuleHandleW(std::ptr::null());
        let class = WNDCLASSW {
            lpfnWndProc: Some(settings_proc),
            hInstance: instance,
            hIcon: LoadIconW(instance, 1 as _), // the program's icon, resource 1
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            lpszClassName: name.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&class);
    });
}

/// Opens the settings window, or brings it forward when it is already open.
pub fn open() {
    let existing = WINDOW.with(|w| w.get());
    if !existing.is_null() {
        unsafe { SetForegroundWindow(existing) };
        return;
    }
    let start = with_app(|app| {
        let list = &app.monitors.list;
        let monitor = cursor_pos().and_then(|(x, y)| list.iter().find(|m| m.bounds.contains(x, y))).or_else(|| list.first());
        (app.settings.hotkeys.clone(), monitor.map(|m| (m.work_area, scale_of(m) as f32)))
    });
    let Some((current, monitor)) = start else {
        log::write("the settings window was not opened: the program state was busy");
        return;
    };
    let scale = monitor.map_or(1.0, |(_, s)| s);
    let layout = measured_layout(scale, None);
    let (w, h) = outer_size(&layout, scale);
    let (x, y) = monitor.map_or((CW_USEDEFAULT, CW_USEDEFAULT), |(a, _)| (a.x + (a.w - w) / 2, a.y + ((a.h - h) / 2).max(0)));

    register_class();
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            wide(CLASS).as_ptr(),
            wide("ZoneSnap 설정").as_ptr(),
            STYLE,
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
        log::write("the settings window could not be created");
        return;
    }
    let state = State {
        hwnd,
        scale,
        layout,
        values: [current.editor, current.picker, current.zone_number_modifiers],
        capturing: None,
        pending: String::new(),
        snap_key: normalize_snap_key(&current.snap_key),
        arrows: current.override_win_arrows,
        autostart: autostart::is_enabled(),
        error: None,
        focus: None,
        hover: None,
        pressed: None,
        tracking_leave: false,
    };
    let installed = STATE.with(|slot| slot.try_borrow_mut().map(|mut guard| *guard = Some(state)).is_ok());
    if !installed {
        log::write("the settings window was not opened: its state was busy");
        unsafe { DestroyWindow(hwnd) };
        return;
    }
    WINDOW.with(|w| w.set(hwnd));
    theme::apply_title_bar(hwnd, Palette::current().dark);

    // The window may have landed on a monitor with another scale than the one it was measured for.
    let actual = theme::scale_for(hwnd);
    if (actual - scale).abs() > 0.01 {
        let size = with_state(|st| {
            st.scale = actual;
            st.relayout();
            st.outer_size()
        });
        if let Some((w, h)) = size {
            unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE) };
        }
    }
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one_line(_: &str, _: f32) -> f32 {
        16.0
    }

    fn settings(editor: &str, picker: &str, numbers: &str) -> HotkeySettings {
        HotkeySettings { editor: editor.into(), picker: picker.into(), zone_number_modifiers: numbers.into(), override_win_arrows: true, snap_key: "Alt".into() }
    }

    #[test]
    fn window_layout_matches_the_design() {
        let l = layout(&one_line, None);
        assert_eq!(l.size, (520.0, 666.0));
        assert_eq!(l.cards[0], Rect::new(24.0, 53.0, 472.0, 366.0));
        assert_eq!(l.cards[1], Rect::new(24.0, 472.0, 472.0, 74.0));
        assert_eq!(l.footer, Rect::new(0.0, 594.0, 520.0, 72.0));
        assert_eq!(l.control(Ctl::Editor), Rect::new(283.0, 74.0, 196.0, 32.0));
        assert_eq!(l.control(Ctl::Picker).y, 74.0 + 73.0);
        assert_eq!((l.save.x, l.cancel.x, l.save.y), (296.0, 400.0, 614.0));
        assert_eq!(l.rows.iter().map(|r| r.ctl).collect::<Vec<_>>(), TAB_ORDER[..6]);
        assert!(l.rows[0].separator.is_none() && l.rows[1].separator.is_some() && l.rows[5].separator.is_none());
        assert_eq!(l.error, None);
    }

    #[test]
    fn a_long_description_makes_its_row_taller_and_an_error_makes_room_for_itself() {
        let two_lines = |text: &str, _: f32| if text.starts_with("드래그") { 32.0 } else { 16.0 };
        let l = layout(&two_lines, None);
        assert_eq!(l.size.1, 666.0 + 3.0); // 19 + 4 + 32 is 3 more than the 52-unit minimum
        let e = layout(&one_line, Some(32.0));
        assert_eq!(e.error, Some(Rect::new(24.0, 582.0, 472.0, 32.0)));
        assert_eq!(e.size.1, 666.0 + 12.0 + 32.0);
    }

    #[test]
    fn descriptions_wrap_beside_the_control() {
        let seen = std::cell::RefCell::new(Vec::new());
        let record = |_: &str, width: f32| {
            seen.borrow_mut().push(width);
            16.0
        };
        layout(&record, None);
        assert_eq!(*seen.borrow(), vec![242.0, 242.0]);
    }

    #[test]
    fn pointer_finds_controls() {
        let l = layout(&one_line, None);
        assert_eq!(l.control_at(300.0, 80.0), Some(Ctl::Editor));
        assert_eq!(l.control_at(100.0, 80.0), None); // the label is not the button
        let arrows = l.control(Ctl::Arrows);
        assert_eq!(l.control_at(arrows.x + 200.0, arrows.y + 10.0), Some(Ctl::Arrows)); // a check box's text ticks it too
        assert_eq!(l.control_at(l.save.x + 1.0, l.save.y + 1.0), Some(Ctl::Save));
        assert_eq!(l.control_at(l.cancel.x + 1.0, l.cancel.y + 1.0), Some(Ctl::Cancel));
    }

    #[test]
    fn tab_goes_round_the_controls() {
        assert_eq!(next_in_tab_order(None, false), Ctl::Editor);
        assert_eq!(next_in_tab_order(None, true), Ctl::Cancel);
        assert_eq!(next_in_tab_order(Some(Ctl::SnapKey), false), Ctl::Arrows);
        assert_eq!(next_in_tab_order(Some(Ctl::Cancel), false), Ctl::Editor);
        assert_eq!(next_in_tab_order(Some(Ctl::Editor), true), Ctl::Cancel);
    }

    #[test]
    fn a_hotkey_box_takes_a_key_with_modifiers() {
        let ctrl_alt = MOD_CONTROL | MOD_ALT;
        assert_eq!(capture_key(false, 0x45, ctrl_alt), Capture::Accept("Ctrl+Alt+E".into()));
        assert_eq!(capture_key(false, 0x70, MOD_SHIFT | MOD_WIN), Capture::Accept("Shift+Win+F1".into()));
        assert_eq!(capture_key(false, 0x31, MOD_ALT), Capture::Accept("Alt+1".into()));
        assert_eq!(capture_key(false, 0x45, 0), Capture::Ignore); // no modifier: would swallow typing
        assert_eq!(capture_key(false, VK_CONTROL as u32, MOD_CONTROL), Capture::Ignore); // still waiting for the key
        assert_eq!(capture_key(false, 0xA2, MOD_CONTROL), Capture::Ignore);
        assert_eq!(capture_key(false, 0xBC, ctrl_alt), Capture::Ignore); // a key with no name
        assert_eq!(capture_key(false, VK_ESCAPE as u32, ctrl_alt), Capture::Cancel);
    }

    #[test]
    fn what_a_hotkey_box_accepts_can_be_parsed_back() {
        for vk in [0x41, 0x5A, 0x30, 0x39, 0x70, 0x87, 0x20, 0x09, 0x0D, 0x24, 0x23, 0x2D, 0x2E, 0x21, 0x22, 0x25, 0x26, 0x27, 0x28] {
            let Capture::Accept(text) = capture_key(false, vk, MOD_CONTROL | MOD_SHIFT) else { panic!("key {vk:#x} was not accepted") };
            assert_eq!(hotkeys::parse(&text), Some((MOD_CONTROL | MOD_SHIFT, vk)), "{text}");
        }
    }

    #[test]
    fn the_number_box_takes_modifiers_only() {
        assert_eq!(capture_key(true, VK_MENU as u32, MOD_CONTROL | MOD_ALT), Capture::Pending("Ctrl+Alt".into()));
        assert_eq!(capture_key(true, VK_LWIN as u32, MOD_WIN), Capture::Pending("Win".into()));
        assert_eq!(capture_key(true, 0x45, MOD_CONTROL), Capture::Ignore);
        assert_eq!(capture_key(true, VK_ESCAPE as u32, 0), Capture::Cancel);
    }

    #[test]
    fn hotkeys_are_checked_before_they_are_tried() {
        assert_eq!(validate(&settings("Ctrl+Alt+E", "Ctrl+Alt+L", "Ctrl+Alt")), None);
        assert_eq!(validate(&settings("E", "Ctrl+Alt+L", "Ctrl+Alt")), Some(NEEDS_MODIFIER));
        assert_eq!(validate(&settings("Ctrl+Alt+E", "Ctrl+Alt+L", "")), Some(NEEDS_MODIFIER));
        assert_eq!(validate(&settings("Ctrl+Alt+E", "Ctrl+Alt+L", "E")), Some(NEEDS_MODIFIER));
        assert_eq!(validate(&settings("Ctrl+Alt+E", "ctrl+alt+e", "Ctrl+Alt")), Some(SAME_HOTKEY));
    }

    #[test]
    fn snap_key_cycles_through_the_choices() {
        assert_eq!(normalize_snap_key("alt"), "Alt");
        assert_eq!(normalize_snap_key("something else"), "None");
        let mut key = "Alt";
        let mut seen = Vec::new();
        for _ in 0..5 {
            key = next_snap_key(key);
            seen.push(key);
        }
        assert_eq!(seen, ["Ctrl", "Shift", "Win", "None", "Alt"]);
    }

    #[test]
    fn stored_hotkeys_are_shown_spaced_out() {
        assert_eq!(display("Ctrl+Alt+E"), "Ctrl + Alt + E");
    }
}
