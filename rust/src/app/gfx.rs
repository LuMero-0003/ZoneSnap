//! A small drawing surface: a 32-bit bitmap with alpha, drawn with GDI+, shown either as a layered
//! (see-through) window or blitted into an ordinary one.
use super::win::wide;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{HWND, POINT, SIZE};
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, SelectObject, AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO,
    BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS, HBITMAP, HDC, HGDIOBJ, SRCCOPY,
};
use windows_sys::Win32::Graphics::GdiPlus::*;
use windows_sys::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

const PIXEL_FORMAT_32_PARGB: i32 = 0x000E_200B;

/// Starts GDI+ for the process. Returns false when it is unavailable.
pub fn startup() -> bool {
    let input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: 0,
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 1,
    };
    let mut token = 0usize;
    unsafe { GdiplusStartup(&mut token, &input, std::ptr::null_mut()) == 0 }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Start,
    Center,
    End,
}

pub struct Font {
    font: *mut GpFont,
    family: *mut GpFontFamily,
}

impl Font {
    /// `families` are tried in order; the first one installed wins. `px` is the em size in pixels.
    pub fn new(families: &[&str], px: f32, bold: bool) -> Option<Font> {
        for name in families {
            let mut family = std::ptr::null_mut();
            if unsafe { GdipCreateFontFamilyFromName(wide(name).as_ptr(), std::ptr::null_mut(), &mut family) } != 0 {
                continue;
            }
            let mut font = std::ptr::null_mut();
            if unsafe { GdipCreateFont(family, px, if bold { 1 } else { 0 }, UnitPixel, &mut font) } == 0 {
                return Some(Font { font, family });
            }
            unsafe { GdipDeleteFontFamily(family) };
        }
        None
    }
}

impl Drop for Font {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteFont(self.font);
            GdipDeleteFontFamily(self.family);
        }
    }
}

pub const UI_FONTS: &[&str] = &["Segoe UI Variable Text", "Segoe UI", "Malgun Gothic"];
pub const DISPLAY_FONTS: &[&str] = &["Segoe UI Variable Display", "Segoe UI", "Malgun Gothic"];
pub const ICON_FONTS: &[&str] = &["Segoe Fluent Icons", "Segoe MDL2 Assets"];

pub struct Canvas {
    pub w: i32,
    pub h: i32,
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
    image: *mut GpBitmap,
    g: *mut GpGraphics,
}

impl Canvas {
    pub fn new(w: i32, h: i32) -> Option<Canvas> {
        let (w, h) = (w.max(1), h.max(1));
        unsafe {
            let mut info: BITMAPINFO = std::mem::zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: -h, // top-down
                biPlanes: 1,
                biBitCount: 32,
                ..std::mem::zeroed()
            };
            let dc = CreateCompatibleDC(std::ptr::null_mut());
            if dc.is_null() {
                return None;
            }
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bitmap = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if bitmap.is_null() || bits.is_null() {
                DeleteDC(dc);
                return None;
            }
            let previous = SelectObject(dc, bitmap as HGDIOBJ);
            let mut image = std::ptr::null_mut();
            let mut g = std::ptr::null_mut();
            if GdipCreateBitmapFromScan0(w, h, w * 4, PIXEL_FORMAT_32_PARGB, bits as *const u8, &mut image) != 0
                || GdipGetImageGraphicsContext(image as *mut GpImage, &mut g) != 0
            {
                if !image.is_null() {
                    GdipDisposeImage(image as *mut GpImage);
                }
                SelectObject(dc, previous);
                DeleteObject(bitmap as HGDIOBJ);
                DeleteDC(dc);
                return None;
            }
            GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
            GdipSetPixelOffsetMode(g, PixelOffsetModeHalf);
            GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
            Some(Canvas { w, h, dc, bitmap, previous, image, g })
        }
    }

    pub fn clear(&mut self, argb: u32) {
        unsafe { GdipGraphicsClear(self.g, argb) };
    }

    fn with_round_path(x: f32, y: f32, w: f32, h: f32, radius: f32, f: impl FnOnce(*mut GpPath)) {
        unsafe {
            let mut path = std::ptr::null_mut();
            if GdipCreatePath(FillModeAlternate, &mut path) != 0 {
                return;
            }
            let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
            if r < 0.5 {
                GdipAddPathRectangle(path, x, y, w, h);
            } else {
                let d = r * 2.0;
                GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
                GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
                GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
                GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
                GdipClosePathFigure(path);
            }
            f(path);
            GdipDeletePath(path);
        }
    }

    pub fn fill_round(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, argb: u32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let g = self.g;
        Self::with_round_path(x, y, w, h, radius, |path| unsafe {
            let mut brush = std::ptr::null_mut();
            if GdipCreateSolidFill(argb, &mut brush) == 0 {
                GdipFillPath(g, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        });
    }

    /// Fills with a vertical gradient from `top` to `bottom`.
    pub fn fill_round_gradient(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, top: u32, bottom: u32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let g = self.g;
        Self::with_round_path(x, y, w, h, radius, |path| unsafe {
            let rect = RectF { X: x, Y: y - 1.0, Width: w, Height: h + 2.0 };
            let mut brush = std::ptr::null_mut();
            if GdipCreateLineBrushFromRect(&rect, top, bottom, LinearGradientModeVertical, WrapModeTileFlipXY, &mut brush) == 0 {
                GdipFillPath(g, brush as *mut GpBrush, path);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        });
    }

    /// Strokes the outline centred on the rectangle's edge.
    pub fn stroke_round(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, argb: u32, width: f32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let g = self.g;
        Self::with_round_path(x, y, w, h, radius, |path| unsafe {
            let mut pen = std::ptr::null_mut();
            if GdipCreatePen1(argb, width, UnitPixel, &mut pen) == 0 {
                GdipDrawPath(g, pen, path);
                GdipDeletePen(pen);
            }
        });
    }

    pub fn fill_rect(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        self.fill_round(x, y, w, h, 0.0, argb);
    }

    pub fn fill_ellipse(&mut self, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        unsafe {
            let mut brush = std::ptr::null_mut();
            if GdipCreateSolidFill(argb, &mut brush) == 0 {
                GdipFillEllipse(self.g, brush as *mut GpBrush, x, y, w, h);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
        }
    }

    pub fn line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32, width: f32) {
        unsafe {
            let mut pen = std::ptr::null_mut();
            if GdipCreatePen1(argb, width, UnitPixel, &mut pen) == 0 {
                GdipDrawLine(self.g, pen, x1, y1, x2, y2);
                GdipDeletePen(pen);
            }
        }
    }

    /// A dashed line; `dash` is lengths of dashes and gaps in multiples of the line width.
    #[allow(clippy::too_many_arguments)]
    pub fn dashed_line(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, argb: u32, width: f32, dash: &[f32]) {
        unsafe {
            let mut pen = std::ptr::null_mut();
            if GdipCreatePen1(argb, width, UnitPixel, &mut pen) == 0 {
                GdipSetPenDashArray(pen, dash.as_ptr(), dash.len() as i32);
                GdipDrawLine(self.g, pen, x1, y1, x2, y2);
                GdipDeletePen(pen);
            }
        }
    }

    /// Replaces the pixels of a rectangle with a colour (no blending with what was there).
    pub fn replace_rect(&mut self, x: i32, y: i32, w: i32, h: i32, argb: u32) {
        unsafe { GdipSetCompositingMode(self.g, CompositingModeSourceCopy) };
        self.crisp(|c| c.fill_rect(x as f32, y as f32, w as f32, h as f32, argb));
        unsafe { GdipSetCompositingMode(self.g, CompositingModeSourceOver) };
    }

    /// Limits drawing to a rectangle until `reset_clip`.
    pub fn set_clip(&mut self, x: i32, y: i32, w: i32, h: i32) {
        unsafe { GdipSetClipRectI(self.g, x, y, w, h, CombineModeReplace) };
    }

    pub fn reset_clip(&mut self) {
        unsafe { GdipResetClip(self.g) };
    }

    /// Square, unsmoothed drawing for pixel-exact icon work; `f` draws with it switched on.
    pub fn crisp(&mut self, f: impl FnOnce(&mut Canvas)) {
        unsafe { GdipSetSmoothingMode(self.g, SmoothingModeNone) };
        f(self);
        unsafe { GdipSetSmoothingMode(self.g, SmoothingModeAntiAlias) };
    }

    fn format(h: Align, v: Align, wrap: bool) -> *mut GpStringFormat {
        let code = |a: Align| match a {
            Align::Start => StringAlignmentNear,
            Align::Center => StringAlignmentCenter,
            Align::End => StringAlignmentFar,
        };
        let mut format = std::ptr::null_mut();
        unsafe {
            // Typographic format: no extra side padding, so measured widths match what is drawn.
            let mut generic = std::ptr::null_mut();
            if GdipStringFormatGetGenericTypographic(&mut generic) == 0 && GdipCloneStringFormat(generic, &mut format) == 0 {
                GdipSetStringFormatAlign(format, code(h));
                GdipSetStringFormatLineAlign(format, code(v));
                let no_wrap = if wrap { 0 } else { StringFormatFlagsNoWrap };
                GdipSetStringFormatFlags(format, no_wrap | StringFormatFlagsMeasureTrailingSpaces);
                GdipSetStringFormatTrimming(format, StringTrimmingEllipsisCharacter);
            }
        }
        format
    }

    /// Draws one line of text inside the rectangle; text that does not fit ends in an ellipsis.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, s: &str, font: &Font, x: f32, y: f32, w: f32, h: f32, argb: u32, halign: Align, valign: Align) {
        self.draw_text(s, font, x, y, w, h, argb, Self::format(halign, valign, false));
    }

    /// Draws text broken into as many lines as the width needs, from the top of the rectangle.
    #[allow(clippy::too_many_arguments)]
    pub fn text_wrapped(&mut self, s: &str, font: &Font, x: f32, y: f32, w: f32, h: f32, argb: u32) {
        self.draw_text(s, font, x, y, w, h, argb, Self::format(Align::Start, Align::Start, true));
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_text(&mut self, s: &str, font: &Font, x: f32, y: f32, w: f32, h: f32, argb: u32, format: *mut GpStringFormat) {
        let text = wide(s);
        unsafe {
            let rect = RectF { X: x, Y: y, Width: w, Height: h };
            let mut brush = std::ptr::null_mut();
            if GdipCreateSolidFill(argb, &mut brush) == 0 {
                GdipDrawString(self.g, text.as_ptr(), text.len() as i32 - 1, font.font, &rect, format, brush as *mut GpBrush);
                GdipDeleteBrush(brush as *mut GpBrush);
            }
            if !format.is_null() {
                GdipDeleteStringFormat(format);
            }
        }
    }

    /// Width and height of one line of text.
    pub fn measure(&self, s: &str, font: &Font) -> (f32, f32) {
        self.measure_in(s, font, 100_000.0, false)
    }

    /// Height of text wrapped to `width`.
    pub fn measure_wrapped(&self, s: &str, font: &Font, width: f32) -> f32 {
        self.measure_in(s, font, width.max(1.0), true).1
    }

    fn measure_in(&self, s: &str, font: &Font, width: f32, wrap: bool) -> (f32, f32) {
        let text = wide(s);
        let format = Self::format(Align::Start, Align::Start, wrap);
        let layout = RectF { X: 0.0, Y: 0.0, Width: width, Height: 10_000.0 };
        let mut bounds = RectF { X: 0.0, Y: 0.0, Width: 0.0, Height: 0.0 };
        unsafe {
            GdipMeasureString(
                self.g,
                text.as_ptr(),
                text.len() as i32 - 1,
                font.font,
                &layout,
                format,
                &mut bounds,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            );
            if !format.is_null() {
                GdipDeleteStringFormat(format);
            }
        }
        (bounds.Width, bounds.Height)
    }

    /// Shows the bitmap as the whole content of a layered window, at the given screen position.
    pub fn present_layered(&self, hwnd: HWND, x: i32, y: i32) -> bool {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            let position = POINT { x, y };
            let size = SIZE { cx: self.w, cy: self.h };
            let source = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
            UpdateLayeredWindow(hwnd, std::ptr::null_mut(), &position, &size, self.dc, &source, 0, &blend, ULW_ALPHA) != 0
        }
    }

    /// Copies the bitmap to a window's device context (for ordinary, opaque windows).
    pub fn blit(&self, target: HDC, x: i32, y: i32) {
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            BitBlt(target, x, y, self.w, self.h, self.dc, 0, 0, SRCCOPY);
        }
    }

    /// The bitmap as an icon handle (caller destroys it with DestroyIcon).
    pub fn to_icon(&self) -> windows_sys::Win32::UI::WindowsAndMessaging::HICON {
        let mut icon = std::ptr::null_mut();
        unsafe {
            GdipFlush(self.g, FlushIntentionSync);
            GdipCreateHICONFromBitmap(self.image, &mut icon);
        }
        icon
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.g);
            GdipDisposeImage(self.image as *mut GpImage);
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap as HGDIOBJ);
            DeleteDC(self.dc);
        }
    }
}
