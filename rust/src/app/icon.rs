//! The ZoneSnap mark: a dark workspace with two pale zones and a blue window snapping into its upper-right
//! corner. Every size is drawn from geometry, never resampled; 16, 20 and 24 px use hand-placed pixel grids.
use super::gfx::Canvas;
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;

type Box4 = (i32, i32, i32, i32, i32); // x, y, w, h, corner radius

struct Palette {
    workspace: u32,
    zone: u32,
    window_backing: u32,
    window: u32,
    title_bar: u32,
}

const ON_LIGHT: Palette = Palette { workspace: 0xFF102338, zone: 0xFFBDD7ED, window_backing: 0xFF102338, window: 0xFF0067C0, title_bar: 0xFFFFFFFF };
const ON_DARK: Palette = Palette { workspace: 0xFFD9EAF7, zone: 0xFF365B76, window_backing: 0xFFE1F3FF, window: 0xFF60CDFF, title_bar: 0xFF00344D };
const PAUSED_WINDOW: u32 = 0xFF526D85;
const PAUSED_SYMBOL: u32 = 0xFFFFFFFF;

/// Workspace, left zone, lower-right zone, window backing, window surface, title bar.
fn small_grid(size: i32) -> Option<[Box4; 6]> {
    match size {
        16 => Some([(1, 3, 13, 12, 2), (2, 4, 4, 10, 0), (7, 10, 6, 4, 0), (6, 1, 9, 9, 2), (7, 2, 7, 7, 1), (8, 3, 5, 1, 0)]),
        20 => Some([(1, 4, 17, 15, 3), (2, 5, 5, 13, 1), (9, 13, 8, 5, 1), (8, 1, 11, 12, 2), (9, 2, 9, 10, 1), (10, 3, 7, 1, 0)]),
        24 => Some([(1, 5, 20, 18, 3), (3, 6, 6, 15, 1), (11, 15, 8, 6, 1), (9, 1, 14, 14, 3), (10, 2, 12, 12, 2), (11, 4, 10, 2, 1)]),
        _ => None,
    }
}

fn pause_bars(size: i32) -> (Box4, Box4) {
    match size {
        16 => ((8, 4, 2, 3, 0), (11, 4, 2, 3, 0)),
        20 => ((11, 5, 2, 4, 0), (14, 5, 2, 4, 0)),
        24 => ((13, 5, 2, 6, 0), (17, 5, 2, 6, 0)),
        _ => (scale(size, 17 * 8, 7 * 8, 3 * 8, 8 * 8, 0), scale(size, 23 * 8, 7 * 8, 3 * 8, 8 * 8, 0)),
    }
}

/// Scales master (256 px) coordinates, rounding each edge on its own so neighbours stay aligned.
fn scale(size: i32, x: i32, y: i32, w: i32, h: i32, r: i32) -> Box4 {
    let snap = |v: i32| (v as f64 * size as f64 / 256.0).round() as i32;
    let (left, top) = (snap(x), snap(y));
    (left, top, (snap(x + w) - left).max(1), (snap(y + h) - top).max(1), snap(r))
}

fn fill(canvas: &mut Canvas, b: Box4, argb: u32) {
    let (x, y, w, h, r) = (b.0 as f32, b.1 as f32, b.2 as f32, b.3 as f32, b.4 as f32);
    if b.4 <= 0 {
        canvas.crisp(|c| c.fill_rect(x, y, w, h, argb)); // square shapes stay crisp
    } else {
        canvas.fill_round(x, y, w, h, r, argb);
    }
}

/// The notification-area icon, in the palette that suits the taskbar. The caller destroys it.
pub fn tray_icon(size: i32, dark_taskbar: bool, paused: bool) -> HICON {
    // Sizes without a hand-placed grid use the nearest one below; Windows scales the difference.
    let drawn = if size >= 32 { 32 } else if size >= 24 { 24 } else if size >= 20 { 20 } else { 16 };
    let p = if dark_taskbar { &ON_DARK } else { &ON_LIGHT };
    let Some(mut canvas) = Canvas::new(drawn, drawn) else { return std::ptr::null_mut() };
    canvas.clear(0);

    let [workspace, left, lower, backing, surface, title] = small_grid(drawn).unwrap_or_else(|| {
        let s = |x, y, w, h, r| scale(drawn, x, y, w, h, r);
        [s(16, 48, 208, 192, 36), s(32, 64, 64, 160, 12), s(112, 160, 96, 64, 12), s(96, 16, 144, 144, 28), s(104, 24, 128, 128, 20), s(120, 40, 96, 16, 8)]
    });
    fill(&mut canvas, workspace, p.workspace);
    fill(&mut canvas, left, p.zone);
    fill(&mut canvas, lower, p.zone);
    fill(&mut canvas, backing, p.window_backing);
    if paused {
        fill(&mut canvas, surface, PAUSED_WINDOW);
        let (a, b) = pause_bars(drawn);
        fill(&mut canvas, a, PAUSED_SYMBOL);
        fill(&mut canvas, b, PAUSED_SYMBOL);
    } else {
        fill(&mut canvas, surface, p.window);
        fill(&mut canvas, title, p.title_bar);
    }
    canvas.to_icon()
}
