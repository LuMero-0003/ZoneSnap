//! Every colour used by the windows, and the drawing of the controls they share (buttons, text input
//! frames, check boxes). Sizes passed in are already in pixels; `s` is the window's display scale.
use crate::app::autostart::personalize_dword;
use crate::app::gfx::{Align, Canvas, Font};
use std::ffi::c_void;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

/// The light or dark set of colours, following the "app mode" chosen in Windows' settings.
#[derive(Clone, Copy, PartialEq)]
pub struct Palette {
    pub dark: bool,
}

macro_rules! colours {
    ($($name:ident: $light:literal, $dark:literal;)*) => {
        impl Palette {
            $(pub fn $name(&self) -> u32 { if self.dark { $dark } else { $light } })*
        }
    };
}

// The accent is a fixed blue, not the system accent, so contrast over arbitrary wallpapers stays predictable.
colours! {
    accent: 0xFF0067C0, 0xFF60CDFF;
    accent_hover: 0xFF005DAE, 0xFF76D6FF;
    accent_pressed: 0xFF004F96, 0xFF4BB9EB;
    on_accent: 0xFFFFFFFF, 0xFF00344D;
    accent_subtle: 0xFFE5F1FB, 0xFF163B50;
    window_surface: 0xFFF3F3F3, 0xFF202020;
    surface: 0xFFFFFFFF, 0xFF2B2B2B;
    surface_hover: 0xFFF5F5F5, 0xFF363636;
    surface_pressed: 0xFFEBEBEB, 0xFF404040;
    input_surface: 0xFFFFFFFF, 0xFF323232;
    text_primary: 0xFF1A1A1A, 0xFFF5F5F5;
    text_secondary: 0xFF5C5C5C, 0xFFC4C4C4;
    text_disabled: 0xFF888888, 0xFF929292;
    border: 0xFFD6D6D6, 0xFF484848;
    border_strong: 0xFF909090, 0xFF858585;
    danger: 0xFFC42B1C, 0xFFFF99A4;
    danger_subtle: 0xFFFDE7E9, 0xFF44262B;
    thumb_frame: 0xFFE9EDF2, 0xFF191F26;
    thumb_zone_fill: 0xFFBDD7ED, 0xFF365B76;
    thumb_zone_stroke: 0xFF668DAE, 0xFF719AB8;
    thumb_zone_selected_fill: 0xFF74B8EF, 0xFF377DA2;
}

impl Palette {
    pub fn current() -> Palette {
        Palette { dark: personalize_dword("AppsUseLightTheme", 1) == 0 }
    }

    pub fn shadow_opacity(&self) -> f32 {
        if self.dark { 0.40 } else { 0.20 }
    }
}

// Drawn over arbitrary screen content, so identical in light and dark.
pub const ZONE_HIGHLIGHT_OUTLINE: u32 = 0xFF83D3FF;
pub const PLATE_FILL: u32 = 0xF21B2633;
pub const PLATE_BORDER: u32 = 0x806F91AB;
pub const PLATE_HOVER_FILL: u32 = 0xFF24394D;
pub const PLATE_TEXT: u32 = 0xFFFFFFFF;

pub const EDITOR_BACKDROP: u32 = 0x800B1420;
pub const EDITOR_ZONE_FILL: u32 = 0x301683D8;
pub const EDITOR_ZONE_BORDER: u32 = 0xB3D8EEFF;
pub const EDITOR_ZONE_HOVER_FILL: u32 = 0x501683D8;
pub const EDITOR_ZONE_HOVER_BORDER: u32 = 0xFFB9E6FF;
pub const EDITOR_EDGE: u32 = 0xFFB9D8ED;
pub const EDITOR_EDGE_BACKING: u32 = 0xCC102338;
pub const EDITOR_EDGE_HOVER: u32 = 0xFF83D3FF;
pub const EDITOR_EDGE_DRAG: u32 = 0xFFFFFFFF;
pub const EDITOR_EDGE_DRAG_BACKING: u32 = 0xFF0067C0;
pub const EDITOR_PREVIEW: u32 = 0xFFFFFFFF;
pub const EDITOR_PREVIEW_BACKING: u32 = 0xB3102338;
pub const EDITOR_REJECT: u32 = 0xFFFF8995;

/// A rectangle in window pixels.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect { x, y, w, h }
    }
    pub fn right(&self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f32 {
        self.y + self.h
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
    pub fn inflate(&self, by: f32) -> Rect {
        Rect::new(self.x - by, self.y - by, self.w + by * 2.0, self.h + by * 2.0)
    }
    pub fn offset(&self, dx: f32, dy: f32) -> Rect {
        Rect::new(self.x + dx, self.y + dy, self.w, self.h)
    }
    /// Multiplies by the display scale and puts every edge on a whole pixel, so neighbours stay aligned.
    pub fn scaled(&self, s: f32) -> Rect {
        let (left, top) = ((self.x * s).round(), (self.y * s).round());
        Rect::new(left, top, (self.right() * s).round() - left, (self.bottom() * s).round() - top)
    }
}

/// Display scale of the monitor a window is on: 1.0 at 96 DPI.
pub fn scale_for(hwnd: HWND) -> f32 {
    match unsafe { GetDpiForWindow(hwnd) } {
        0 => 1.0,
        dpi => dpi as f32 / 96.0,
    }
}

/// Makes the title bar follow the dark theme.
pub fn apply_title_bar(hwnd: HWND, dark: bool) {
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    let value: i32 = dark as i32;
    // Older systems refuse the attribute; the title bar then simply stays light.
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &value as *const i32 as *const c_void, 4) };
}

/// Fills a rounded rectangle and draws a border that lies wholly inside it.
pub fn panel(c: &mut Canvas, r: Rect, radius: f32, fill: u32, border: u32, width: f32) {
    c.fill_round(r.x, r.y, r.w, r.h, radius, fill);
    outline(c, r, radius, border, width);
}

/// A border lying wholly inside the rectangle.
pub fn outline(c: &mut Canvas, r: Rect, radius: f32, argb: u32, width: f32) {
    if argb >> 24 == 0 {
        return;
    }
    let half = width / 2.0;
    c.stroke_round(r.x + half, r.y + half, r.w - width, r.h - width, (radius - half).max(0.0), argb, width);
}

/// A soft shadow beneath a rounded panel, built from a few translucent layers (GDI+ has no blur).
pub fn shadow(c: &mut Canvas, r: Rect, radius: f32, blur: f32, depth: f32, opacity: f32) {
    const LAYERS: i32 = 8;
    let alpha = ((opacity * 255.0 * 1.6 / LAYERS as f32).round() as u32).clamp(1, 255);
    for i in 0..LAYERS {
        let grow = blur / 2.0 * (1.0 - i as f32 / LAYERS as f32);
        let l = r.inflate(grow).offset(0.0, depth);
        c.fill_round(l.x, l.y, l.w, l.h, radius + grow, alpha << 24);
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum ButtonKind {
    Primary,
    Secondary,
    Icon,
    DangerIcon,
}

#[derive(Clone, Copy, Default)]
pub struct ButtonState {
    pub hover: bool,
    pub pressed: bool,
    pub focused: bool,
    pub disabled: bool,
}

/// (background, border, text) of a button in the given state.
pub fn button_colours(p: &Palette, kind: ButtonKind, st: ButtonState) -> (u32, u32, u32) {
    let (hover, pressed) = (st.hover && !st.disabled, st.pressed && st.hover && !st.disabled);
    match kind {
        ButtonKind::Primary if st.disabled => (p.surface_pressed(), p.border(), p.text_disabled()),
        ButtonKind::Primary => {
            let bg = if pressed { p.accent_pressed() } else if hover { p.accent_hover() } else { p.accent() };
            (bg, bg, p.on_accent())
        }
        ButtonKind::Secondary => {
            let bg = if pressed { p.surface_pressed() } else if hover { p.surface_hover() } else { p.surface() };
            (bg, p.border(), if st.disabled { p.text_disabled() } else { p.text_primary() })
        }
        ButtonKind::Icon | ButtonKind::DangerIcon => {
            let danger = kind == ButtonKind::DangerIcon && hover;
            let bg = if danger {
                p.danger_subtle()
            } else if pressed {
                p.surface_pressed()
            } else if hover {
                p.surface_hover()
            } else {
                0
            };
            (bg, 0, if st.disabled { p.text_disabled() } else if danger { p.danger() } else { p.text_primary() })
        }
    }
}

/// A button with its label (or icon glyph) centred. `border` replaces the usual border colour when given.
#[allow(clippy::too_many_arguments)]
pub fn button(c: &mut Canvas, p: &Palette, kind: ButtonKind, r: Rect, label: &str, font: &Font, st: ButtonState, s: f32, border: Option<u32>) {
    let (bg, edge, fg) = button_colours(p, kind, st);
    if bg >> 24 != 0 {
        c.fill_round(r.x, r.y, r.w, r.h, 4.0 * s, bg);
    }
    outline(c, r, 4.0 * s, border.unwrap_or(edge), s.max(1.0));
    if st.focused {
        focus_ring(c, p, r, s);
    }
    c.text(label, font, r.x, r.y, r.w, r.h, fg, Align::Center, Align::Center);
}

/// The keyboard-focus mark: an accent outline a little outside the control.
pub fn focus_ring(c: &mut Canvas, p: &Palette, r: Rect, s: f32) {
    outline(c, r.inflate(3.0 * s), 6.0 * s, p.accent(), 2.0 * s);
}

/// The box a text field sits in; the text itself is a child edit control placed inside.
pub fn input_frame(c: &mut Canvas, p: &Palette, r: Rect, focused: bool, s: f32) {
    panel(c, r, 4.0 * s, p.input_surface(), p.border(), s.max(1.0));
    let (colour, thickness) = if focused { (p.accent(), 2.0 * s) } else { (p.border_strong(), s.max(1.0)) };
    let inset = 3.0 * s;
    c.fill_rect(r.x + inset, r.bottom() - thickness, r.w - inset * 2.0, thickness, colour);
}

/// A 20-unit check box whose top-left corner is at (x, y).
#[allow(clippy::too_many_arguments)]
pub fn checkbox(c: &mut Canvas, p: &Palette, x: f32, y: f32, checked: bool, focused: bool, icon_font: &Font, s: f32) {
    let r = Rect::new(x, y, 20.0 * s, 20.0 * s);
    if checked {
        panel(c, r, 4.0 * s, p.accent(), p.accent(), s.max(1.0));
        c.text("\u{E73E}", icon_font, r.x, r.y, r.w, r.h, p.on_accent(), Align::Center, Align::Center);
    } else {
        panel(c, r, 4.0 * s, p.input_surface(), p.border_strong(), s.max(1.0));
    }
    if focused {
        focus_ring(c, p, r, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaled_rect_edges_land_on_whole_pixels_and_neighbours_meet() {
        let (a, b) = (Rect::new(0.0, 0.0, 33.0, 10.0).scaled(1.25), Rect::new(33.0, 0.0, 33.0, 10.0).scaled(1.25));
        assert_eq!(a.right(), b.x);
        assert_eq!(a.x.fract() + a.w.fract() + b.w.fract(), 0.0);
    }

    #[test]
    fn rect_contains_excludes_the_far_edges() {
        let r = Rect::new(10.0, 10.0, 5.0, 5.0);
        assert!(r.contains(10.0, 10.0) && r.contains(14.9, 14.9));
        assert!(!r.contains(15.0, 12.0) && !r.contains(12.0, 15.0) && !r.contains(9.9, 12.0));
    }

    #[test]
    fn disabled_buttons_ignore_hover_and_danger_buttons_turn_red_on_hover() {
        let p = Palette { dark: false };
        let hover = ButtonState { hover: true, ..Default::default() };
        let disabled = ButtonState { hover: true, disabled: true, ..Default::default() };
        assert_eq!(button_colours(&p, ButtonKind::DangerIcon, hover), (p.danger_subtle(), 0, p.danger()));
        assert_eq!(button_colours(&p, ButtonKind::DangerIcon, disabled), (0, 0, p.text_disabled()));
        assert_eq!(button_colours(&p, ButtonKind::Primary, disabled).0, p.surface_pressed());
    }
}
