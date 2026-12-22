//! Decides which windows may be snapped, places them, and remembers what it changed about them.
use super::log;
use super::monitors::covers_monitor;
use super::win::{dwm_get, ex_style, hwnd_text, style, to_pixel_rect, window_rect, EMPTY_RECT};
use crate::model::PixelRect;
use std::collections::HashMap;
use std::ffi::c_void;
use windows_sys::Win32::Foundation::{GetLastError, HWND, POINT};
use windows_sys::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DEFAULT, DWMWCP_DONOTROUND,
};
use windows_sys::Win32::Graphics::Gdi::{ClientToScreen, MonitorFromPoint, MonitorFromWindow, MONITOR_DEFAULTTONEAREST};
use windows_sys::Win32::System::Threading::GetCurrentProcessId;
use windows_sys::Win32::UI::HiDpi::{GetWindowDpiAwarenessContext, SetThreadDpiAwarenessContext};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetAncestor, GetClientRect, GetWindow, GetWindowThreadProcessId, IsHungAppWindow, IsIconic, IsWindow, IsWindowVisible, IsZoomed,
    SetWindowPos, ShowWindow, GA_ROOT, GW_OWNER, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SW_RESTORE, WS_CAPTION, WS_CHILD, WS_EX_TOOLWINDOW,
    WS_THICKFRAME,
};

/// What ZoneSnap has changed about one window, so it can be undone.
struct Entry {
    /// Process and thread that owned the handle when the entry was made: handles are reused after a window dies.
    owner: (u32, u32),
    /// Outer size before the first snap.
    original_size: Option<(i32, i32)>,
    /// Corners were squared by us.
    squared: bool,
}

#[derive(Default)]
pub struct Mover {
    entries: HashMap<usize, Entry>,
}

pub fn owner_of(hwnd: HWND) -> (u32, u32) {
    let mut pid = 0u32;
    let tid = unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    (pid, tid)
}

/// An app's own window, minimized or not: visible, resizable, and neither a dialog nor a tool window.
pub fn is_app_window(hwnd: HWND) -> bool {
    unsafe {
        !hwnd.is_null()
            && IsWindowVisible(hwnd) != 0
            && style(hwnd) as u32 & (WS_CHILD | WS_THICKFRAME) == WS_THICKFRAME
            && ex_style(hwnd) as u32 & WS_EX_TOOLWINDOW == 0
            && GetWindow(hwnd, GW_OWNER).is_null()
            && GetAncestor(hwnd, GA_ROOT) == hwnd
            && owner_of(hwnd).0 != GetCurrentProcessId()
            && !dwm_get(hwnd, DWMWA_CLOAKED as u32, 0i32).is_some_and(|cloaked| cloaked != 0)
    }
}

/// A normal, resizable top-level window of another program that is not in full screen.
pub fn is_snappable(hwnd: HWND) -> bool {
    unsafe {
        if hwnd.is_null() || IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 || GetAncestor(hwnd, GA_ROOT) != hwnd {
            return false;
        }
        let (style, ex) = (style(hwnd) as u32, ex_style(hwnd) as u32);
        if style & WS_CHILD != 0 || style & WS_THICKFRAME == 0 || ex & WS_EX_TOOLWINDOW != 0 {
            return false;
        }
        if dwm_get(hwnd, DWMWA_CLOAKED as u32, 0i32).is_some_and(|cloaked| cloaked != 0) {
            return false;
        }
        if owner_of(hwnd).0 == GetCurrentProcessId() {
            return false;
        }
        if style & WS_CAPTION != WS_CAPTION {
            if let Some(rect) = window_rect(hwnd) {
                if covers_monitor(hwnd, &rect) {
                    return false;
                }
            }
        }
        true
    }
}

/// The rectangle the user sees (without the invisible resize borders).
pub fn visible_rect(hwnd: HWND) -> Option<PixelRect> {
    dwm_get(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, EMPTY_RECT)
        .or_else(|| window_rect(hwnd))
        .map(|r| to_pixel_rect(&r))
}

fn set_corners(hwnd: HWND, preference: i32) -> bool {
    unsafe { DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE as u32, &preference as *const i32 as *const c_void, 4) == 0 }
}

/// Width in pixels of the translucent border inside the window's visible frame. DWM reports a nominal value, but
/// some programs (Discord, for one) leave a wider strip undrawn, so the distance from the frame to the client
/// area on the left, right and bottom is measured too and the largest value wins.
fn border_thickness(hwnd: HWND) -> i32 {
    const MAX: i32 = 8; // anything larger is not a border but real non-client area such as a side panel
    let mut border = dwm_get(hwnd, DWMWA_VISIBLE_FRAME_BORDER_THICKNESS as u32, 0i32).filter(|px| (1..=MAX).contains(px)).unwrap_or(0);

    let (mut client, mut origin) = (EMPTY_RECT, POINT { x: 0, y: 0 });
    let measured = unsafe { GetClientRect(hwnd, &mut client) != 0 && ClientToScreen(hwnd, &mut origin) != 0 };
    if let (true, Some(frame)) = (measured, visible_rect(hwnd)) {
        for inset in [origin.x - frame.x, frame.right() - (origin.x + client.right), frame.bottom() - (origin.y + client.bottom)] {
            if inset > border && inset <= MAX {
                border = inset;
            }
        }
    }
    border
}

/// Moves and sizes a window. `zone` is where its content goes; `outer` can reach a little past it.
///
/// A program that does not handle display scaling itself has its coordinates converted by Windows. When the
/// window's corner reaches over onto a neighbouring monitor of another scale - and the invisible resize border
/// does, for a zone at the monitor's edge - the conversion uses the wrong scale and the window lands far off.
fn set_outer_rect(hwnd: HWND, outer: PixelRect, zone: PixelRect) -> bool {
    let set = |x: i32, y: i32| unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), x, y, outer.w, outer.h, SWP_NOZORDER | SWP_NOACTIVATE) != 0 };
    let landed = || window_rect(hwnd).is_some_and(|r| (r.left - outer.x).abs() <= 2 && (r.top - outer.y).abs() <= 2);
    if !set(outer.x, outer.y) {
        return false;
    }
    if landed() {
        return true;
    }
    // Speaking to it in its own terms avoids the conversion; that is right where the monitor is not scaled.
    let ours = unsafe { SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(hwnd)) };
    let placed = set(outer.x, outer.y);
    if !ours.is_null() {
        unsafe { SetThreadDpiAwarenessContext(ours) };
    }
    if placed && landed() {
        return true;
    }
    // Otherwise keep the corner on the zone's own monitor, at the price of a gap as wide as the border.
    set(outer.x.max(zone.x), outer.y.max(zone.y))
}

fn fail(hwnd: HWND, call: &str) -> bool {
    let error = unsafe { GetLastError() };
    log::write(&format!("{call} failed for window {} (error {error}); the window may belong to an elevated process", hwnd_text(hwnd)));
    false
}

impl Mover {
    /// Drops entries whose window is gone or whose handle now belongs to another window.
    fn prune(&mut self) {
        self.entries.retain(|&h, e| unsafe { IsWindow(h as HWND) } != 0 && owner_of(h as HWND) == e.owner);
    }

    fn entry(&mut self, hwnd: HWND) -> Option<&mut Entry> {
        self.prune();
        self.entries.get_mut(&(hwnd as usize))
    }

    /// Places the window so its content fills `target`. Returns false (and logs) when the window cannot be placed.
    pub fn snap(&mut self, hwnd: HWND, target: PixelRect) -> bool {
        self.prune();
        // The window may have changed since the gesture began (gone full screen, been closed).
        if unsafe { IsZoomed(hwnd) } == 0 && !is_snappable(hwnd) {
            return false;
        }
        if unsafe { IsHungAppWindow(hwnd) } != 0 {
            log::write(&format!("window {} is not responding; not moved", hwnd_text(hwnd)));
            return false;
        }
        if unsafe { IsZoomed(hwnd) } != 0 {
            unsafe { ShowWindow(hwnd, SW_RESTORE) };
            if unsafe { IsZoomed(hwnd) } != 0 || !is_snappable(hwnd) {
                return fail(hwnd, "ShowWindow(SW_RESTORE)");
            }
        }
        let Some(before) = window_rect(hwnd) else { return fail(hwnd, "GetWindowRect") };

        // Onto the target monitor first, at its own size: when a window that Windows scales itself is moved and
        // resized across monitors of different scale in one step, Windows converts the position with the old scale.
        let (cx, cy) = (target.x + target.w / 2, target.y + target.h / 2);
        let elsewhere = unsafe { MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST) != MonitorFromPoint(POINT { x: cx, y: cy }, MONITOR_DEFAULTTONEAREST) };
        if elsewhere {
            let moved = unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), target.x, target.y, 0, 0, SWP_NOZORDER | SWP_NOACTIVATE | SWP_NOSIZE) };
            if moved == 0 {
                return fail(hwnd, "SetWindowPos");
            }
        }

        // Twice: crossing to a monitor with a different DPI changes the border sizes after the first move.
        for _ in 0..2 {
            // Windows 11 draws a thin translucent border just inside the frame of a window that is not maximized
            // or snapped by Windows itself; the desktop shows through it. Push that border outside the zone so
            // the window's content, not the border, is flush with the zone and the screen edge.
            let border = border_thickness(hwnd);
            let wanted = PixelRect::new(target.x - border, target.y - border, target.w + border * 2, target.h + border * 2);
            let (Some(rect), Some(frame)) = (window_rect(hwnd), visible_rect(hwnd)) else { return fail(hwnd, "GetWindowRect") };
            let (left, top) = (frame.x - rect.left, frame.y - rect.top);
            let (right, bottom) = (rect.right - frame.right(), rect.bottom - frame.bottom());
            let outer = PixelRect::new(wanted.x - left, wanted.y - top, wanted.w + left + right, wanted.h + top + bottom);
            if !set_outer_rect(hwnd, outer, target) {
                return fail(hwnd, "SetWindowPos");
            }
            if visible_rect(hwnd) == Some(wanted) {
                break;
            }
        }

        // Only now, with the window placed, is anything remembered about it.
        let entry = self.entries.entry(hwnd as usize).or_insert(Entry { owner: owner_of(hwnd), original_size: None, squared: false });
        entry.original_size.get_or_insert((before.right - before.left, before.bottom - before.top));
        // Windows squares the corners of windows it snaps itself; a window that was merely resized keeps rounded
        // corners, which leaves the desktop showing at the four corners of the zone. Ask DWM for square corners
        // while the window sits in a zone (Windows 11; the call fails harmlessly on Windows 10, which has none).
        if set_corners(hwnd, DWMWCP_DONOTROUND) {
            entry.squared = true;
        }
        true
    }

    /// Whether the window's content currently fills `zone`, give or take the border and a size the program insisted on.
    pub fn sits_in(&self, hwnd: HWND, zone: PixelRect) -> bool {
        const TOLERANCE: i32 = 8;
        visible_rect(hwnd).is_some_and(|v| {
            (v.x - zone.x).abs() <= TOLERANCE
                && (v.y - zone.y).abs() <= TOLERANCE
                && (v.right() - zone.right()).abs() <= TOLERANCE
                && (v.bottom() - zone.bottom()).abs() <= TOLERANCE
        })
    }

    /// The outer size the window had before it was first snapped.
    pub fn original_size(&mut self, hwnd: HWND) -> Option<(i32, i32)> {
        self.entry(hwnd).and_then(|e| e.original_size)
    }

    /// The size from before an earlier run, for a window that was put back into its zone.
    pub fn set_original_size(&mut self, hwnd: HWND, size: (i32, i32)) {
        if let Some(e) = self.entry(hwnd) {
            e.original_size = Some(size);
        }
    }

    /// Called once the window has really been given its original size back.
    pub fn forget_size(&mut self, hwnd: HWND) {
        if let Some(e) = self.entry(hwnd) {
            e.original_size = None;
        }
    }

    /// Gives a window its normal corners back once it leaves its zone.
    pub fn restore_corners(&mut self, hwnd: HWND) {
        if let Some(e) = self.entry(hwnd) {
            if e.squared {
                if !set_corners(hwnd, DWMWCP_DEFAULT) {
                    log::write(&format!("could not restore the corners of window {}", hwnd_text(hwnd)));
                }
                e.squared = false;
            }
        }
    }

    /// Called on exit so no window keeps square corners after ZoneSnap is gone.
    pub fn restore_all_corners(&mut self) {
        self.prune();
        for (&h, e) in self.entries.iter_mut() {
            if e.squared {
                set_corners(h as HWND, DWMWCP_DEFAULT);
                e.squared = false;
            }
        }
    }
}
