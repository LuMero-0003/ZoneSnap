use serde::{Deserialize, Serialize};

/// A rectangle in fractions (0..1) of a monitor's work area.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
pub struct RectD {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl RectD {
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    pub fn center_x(&self) -> f64 {
        self.x + self.w / 2.0
    }
    pub fn center_y(&self) -> f64 {
        self.y + self.h / 2.0
    }

    /// Edges are rounded independently so adjacent zones share a pixel edge with no gap or overlap.
    pub fn to_pixels(&self, area: PixelRect) -> PixelRect {
        let left = area.x + round(self.x * area.w as f64);
        let top = area.y + round(self.y * area.h as f64);
        let right = area.x + round(self.right() * area.w as f64);
        let bottom = area.y + round(self.bottom() * area.h as f64);
        PixelRect::new(left, top, right - left, bottom - top)
    }

    pub fn from_pixels(r: PixelRect, area: PixelRect) -> Self {
        let (aw, ah) = (area.w as f64, area.h as f64);
        Self::new((r.x - area.x) as f64 / aw, (r.y - area.y) as f64 / ah, r.w as f64 / aw, r.h as f64 / ah)
    }
}

/// Rounds half away from zero, like the placement code has always done.
fn round(v: f64) -> i32 {
    v.round() as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct PixelRect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl PixelRect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(&self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(&self) -> i32 {
        self.y + self.h
    }
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }
}

/// Direction of a dividing line. Vertical = a vertical line (splits left/right).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Vertical,
    Horizontal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}
