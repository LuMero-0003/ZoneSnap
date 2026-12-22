//! The running program: settings, monitors, and the logic that turns a drag or a key press into a snap.
use super::monitors::{scale_of, Monitors};
use super::mover::{is_snappable, visible_rect, Mover};
use super::overlay::Overlay;
use super::restore::Restorer;
use super::win::{cursor_pos, drag_button_down, hwnd_text, key_down, point_lparam, window_rect};
use super::{hotkeys, log, tray};
use crate::model::{store, zone_query, Direction, Layout, MonitorInfo, RectD, Settings};
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetForegroundWindow, IsHungAppWindow, IsWindow, IsZoomed, KillTimer, PostMessageW, SendMessageTimeoutW, SetTimer, SetWindowPos,
    HTBOTTOMRIGHT, HTCAPTION, HTLEFT, SC_MOVE, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOZORDER, WM_CANCELMODE, WM_NCHITTEST,
    WM_SYSCOMMAND,
};

pub const DRAG_TIMER: usize = 1;
const MOVE_THRESHOLD: i32 = 8;
const HIT_TOLERANCE: f64 = 20.0;
const RESTART_TIMEOUT: Duration = Duration::from_millis(400);
const RELEASE_WATCHDOG: Duration = Duration::from_millis(300);

/// Read by the keyboard-hook thread: true while snapping is paused or the editor is open.
pub static STAND_DOWN: AtomicBool = AtomicBool::new(false);

#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Idle,
    /// A move loop has begun; the cursor has not travelled far enough yet.
    Armed,
    /// A real move is under way and reported.
    Active,
    /// The gesture turned out to be a resize, or the window is not one we handle. Wait for it to end.
    Rejected,
    /// We asked the window to end its move so it can be given its own size back.
    Cancelling { size: (i32, i32), since: Instant },
    /// The window has been resized and asked to start moving again.
    Restarting { since: Instant },
}

struct Drag {
    phase: Phase,
    hwnd: HWND,
    start_cursor: (i32, i32),
    /// Where on the window it was grabbed: fraction of its width, and pixels below its top.
    grab: (f64, i32),
    /// Outer size when the move began; None until a maximized window has been restored by Windows.
    start_size: Option<(i32, i32)>,
    /// The window said the cursor is on its caption, so this is certainly a move.
    known_move: bool,
    escaped: bool,
    button_up_since: Option<Instant>,
}

impl Drag {
    fn idle() -> Drag {
        Drag {
            phase: Phase::Idle,
            hwnd: std::ptr::null_mut(),
            start_cursor: (0, 0),
            grab: (0.5, 0),
            start_size: None,
            known_move: false,
            escaped: false,
            button_up_since: None,
        }
    }
}

pub struct App {
    pub main: HWND,
    pub settings: Settings,
    pub settings_path: PathBuf,
    /// False when an unreadable settings file could not be set aside: saving would destroy it.
    pub may_save: bool,
    pub monitors: Monitors,
    pub mover: Mover,
    pub restorer: Restorer,
    /// Set while the editor is open: drag snapping and keyboard commands stand down.
    pub suspended: bool,
    drag: Drag,
    overlay: Option<Overlay>,
    pub hotkeys: hotkeys::Registered,
}

thread_local! {
    static APP: RefCell<Option<App>> = const { RefCell::new(None) };
}

pub fn install(app: App) {
    APP.with(|slot| *slot.borrow_mut() = Some(app));
}

/// Runs `f` with the program state. Returns None when the state is already in use further up the call stack
/// (a window message arriving in the middle of another one) or the program is shutting down.
pub fn with_app<R>(f: impl FnOnce(&mut App) -> R) -> Option<R> {
    APP.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.as_mut().map(f)))
}

pub fn take() -> Option<App> {
    APP.with(|slot| slot.try_borrow_mut().ok().and_then(|mut guard| guard.take()))
}

fn snap_key_down(name: &str) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT};
    match name.to_ascii_lowercase().as_str() {
        "alt" => key_down(VK_MENU),
        "ctrl" => key_down(VK_CONTROL),
        "shift" => key_down(VK_SHIFT),
        "win" => key_down(VK_LWIN) || key_down(VK_RWIN),
        // "None": snapping needs no key.
        _ => true,
    }
}

impl App {
    pub fn new(main: HWND, settings: Settings, settings_path: PathBuf, may_save: bool) -> App {
        let mut monitors = Monitors::default();
        monitors.refresh();
        App {
            main,
            settings,
            settings_path,
            may_save,
            monitors,
            mover: Mover::default(),
            restorer: Restorer::default(),
            suspended: false,
            drag: Drag::idle(),
            overlay: None,
            hotkeys: hotkeys::Registered::default(),
        }
    }

    pub fn off(&self) -> bool {
        self.suspended || self.settings.paused
    }

    /// Tells the keyboard-hook thread whether to stand down. Call after changing `suspended` or the pause setting.
    pub fn publish_stand_down(&self) {
        STAND_DOWN.store(self.off(), Ordering::Relaxed);
    }

    pub fn layout_for(&self, monitor_id: &str) -> &Layout {
        self.settings.layout_for(&self.monitors.key, monitor_id)
    }

    pub fn set_layout(&mut self, monitor_id: &str, layout_id: &str) {
        let key = self.monitors.key.clone();
        self.settings.assign(&key, monitor_id, layout_id);
        self.save();
    }

    pub fn save(&mut self) {
        if !self.may_save {
            return;
        }
        if let Err(e) = store::save(&self.settings_path, &self.settings) {
            log::write(&format!("saving settings failed: {e}"));
            tray::balloon(self.main, &format!("설정을 저장하지 못했습니다: {e}"));
        }
    }

    pub fn monitors_changed(&mut self) {
        self.monitors.refresh();
        // The overlay belongs to an arrangement that no longer exists; the next cursor sample rebuilds it.
        self.overlay = None;
    }

    // ---- drag gesture -------------------------------------------------------------------------------

    pub fn move_size_start(&mut self, hwnd: HWND) {
        self.restorer.cancel(hwnd);
        if let Phase::Restarting { .. } = self.drag.phase {
            if hwnd == self.drag.hwnd {
                // The move we restarted ourselves: carry on as the same drag.
                self.drag.phase = Phase::Active;
                self.drag.start_size = window_rect(hwnd).map(|r| (r.right - r.left, r.bottom - r.top));
                return;
            }
        }
        if self.drag.phase != Phase::Idle {
            self.finish(true); // superseded by another gesture
        }
        // A move started from the keyboard (Alt+Space, M) has no button held: leave it alone.
        if !drag_button_down() {
            return;
        }
        let zoomed = unsafe { IsZoomed(hwnd) } != 0;
        if !zoomed && !is_snappable(hwnd) {
            return;
        }
        let (Some(cursor), Some(rect)) = (cursor_pos(), window_rect(hwnd)) else { return };

        // Ask the window what is under the cursor: a caption means a move, an edge means a resize.
        let mut hit = 0usize;
        let answered = unsafe {
            SendMessageTimeoutW(hwnd, WM_NCHITTEST, 0, point_lparam(cursor.0, cursor.1), SMTO_ABORTIFHUNG, 50, &mut hit) != 0
        };
        let code = hit as u32;
        if answered && (HTLEFT..=HTBOTTOMRIGHT).contains(&code) {
            return;
        }

        self.monitors.refresh();
        let (w, h) = (rect.right - rect.left, rect.bottom - rect.top);
        self.drag = Drag {
            phase: Phase::Armed,
            hwnd,
            start_cursor: cursor,
            grab: (((cursor.0 - rect.left) as f64 / w.max(1) as f64).clamp(0.0, 1.0), cursor.1 - rect.top),
            start_size: (!zoomed).then_some((w, h)),
            known_move: answered && code == HTCAPTION,
            escaped: false,
            button_up_since: None,
        };
        unsafe { SetTimer(self.main, DRAG_TIMER, 16, None) };
    }

    pub fn move_size_end(&mut self, hwnd: HWND) {
        if hwnd != self.drag.hwnd {
            return;
        }
        match self.drag.phase {
            Phase::Idle | Phase::Restarting { .. } => {}
            Phase::Cancelling { size, .. } => self.continue_restart(size),
            // A drop means the button was let go. An end that arrives with the button still held is the move
            // being cancelled by something else, and must not snap.
            _ => {
                let cancelled = self.drag.escaped || key_down(VK_ESCAPE) || drag_button_down();
                self.finish(cancelled);
            }
        }
    }

    /// Every 16 ms while a gesture is in progress.
    pub fn drag_tick(&mut self) {
        let hwnd = self.drag.hwnd;
        if self.drag.phase == Phase::Idle {
            unsafe { KillTimer(self.main, DRAG_TIMER) };
            return;
        }
        if unsafe { IsWindow(hwnd) } == 0 {
            self.finish(true);
            return;
        }
        if key_down(VK_ESCAPE) {
            self.drag.escaped = true;
        }

        match self.drag.phase {
            Phase::Cancelling { since, .. } => {
                if since.elapsed() > RESTART_TIMEOUT {
                    // The window ignored the request: the drag simply continues at its snapped size.
                    log::write(&format!("window {} did not end its move when asked; original size not restored", hwnd_text(hwnd)));
                    self.drag.phase = Phase::Active;
                }
                return;
            }
            Phase::Restarting { since } => {
                if since.elapsed() > RESTART_TIMEOUT {
                    log::write(&format!("window {} did not restart its move after being resized", hwnd_text(hwnd)));
                    self.finish(true);
                }
                return;
            }
            _ => {}
        }

        // The end-of-move event can go missing (the program hung, or was closed oddly). With the button up
        // for a while and no event, the gesture is over.
        if drag_button_down() {
            self.drag.button_up_since = None;
        } else if self.drag.button_up_since.get_or_insert_with(Instant::now).elapsed() > RELEASE_WATCHDOG {
            self.finish(true);
            return;
        }
        if self.drag.phase == Phase::Rejected {
            return;
        }
        let Some((x, y)) = cursor_pos() else { return };

        // A maximized window is restored by Windows as the drag starts; its size counts from then.
        if unsafe { IsZoomed(hwnd) } != 0 {
            return;
        }
        let size = window_rect(hwnd).map(|r| (r.right - r.left, r.bottom - r.top));
        if self.drag.start_size.is_none() {
            self.drag.start_size = size;
        }
        // Without the window's word that this is a move, a changing size means it is a resize after all.
        let resized = !self.drag.known_move
            && matches!((self.drag.start_size, size), (Some(a), Some(b)) if (a.0 - b.0).abs() > 2 || (a.1 - b.1).abs() > 2);

        if self.drag.phase == Phase::Armed {
            let (sx, sy) = self.drag.start_cursor;
            if (x - sx).abs() < MOVE_THRESHOLD && (y - sy).abs() < MOVE_THRESHOLD {
                return;
            }
            if resized || !is_snappable(hwnd) {
                self.drag.phase = Phase::Rejected;
                return;
            }
            self.drag.phase = Phase::Active;
            self.drag_started(hwnd);
            if self.drag.phase != Phase::Active {
                return;
            }
        } else if resized {
            self.drag.phase = Phase::Rejected;
            self.overlay = None;
            return;
        }
        self.drag_moved(hwnd, x, y);
    }

    fn finish(&mut self, cancelled: bool) {
        unsafe { KillTimer(self.main, DRAG_TIMER) };
        let was = std::mem::replace(&mut self.drag, Drag::idle());
        let overlay = self.overlay.take();
        if was.phase == Phase::Active && !cancelled {
            self.drag_dropped(was.hwnd);
        }
        drop(overlay);
    }

    /// The window's move loop has ended because we cancelled it: resize under the cursor and start a new move.
    ///
    /// Windows' move loop remembers the size the window had when the drag began and re-applies it on every
    /// mouse move, so a plain resize would be undone at once.
    fn continue_restart(&mut self, size: (i32, i32)) {
        let hwnd = self.drag.hwnd;
        let cursor = cursor_pos();
        let usable = drag_button_down() && unsafe { IsWindow(hwnd) != 0 && IsHungAppWindow(hwnd) == 0 };
        let (true, Some((cx, cy))) = (usable, cursor) else {
            // The button was released in the meantime (or the window is gone): the gesture is simply over.
            self.finish(true);
            return;
        };

        // Keep the cursor at the same relative spot on the title bar it was grabbed at.
        let (ratio, down) = self.drag.grab;
        let x = cx - (ratio * size.0 as f64).round() as i32;
        let y = cy - down;
        if unsafe { SetWindowPos(hwnd, std::ptr::null_mut(), x, y, size.0, size.1, SWP_NOZORDER | SWP_NOACTIVATE) } == 0 {
            log::write(&format!("could not restore the original size of window {}", hwnd_text(hwnd)));
            self.finish(true);
            return;
        }
        self.mover.forget_size(hwnd);

        // The resize may have taken a moment; the user may have let go during it.
        let Some((cx, cy)) = cursor_pos().filter(|_| drag_button_down()) else {
            self.finish(true);
            return;
        };
        if unsafe { PostMessageW(hwnd, WM_SYSCOMMAND, (SC_MOVE | HTCAPTION) as usize, point_lparam(cx, cy)) } == 0 {
            log::write(&format!("could not restart the move of window {}", hwnd_text(hwnd)));
            self.finish(true);
            return;
        }
        self.drag.phase = Phase::Restarting { since: Instant::now() };
    }

    fn drag_started(&mut self, hwnd: HWND) {
        if self.off() {
            return;
        }
        self.mover.restore_corners(hwnd);
        self.left_zone(hwnd);
        // The window was snapped earlier: dragging it out gives it back its own size. This does not wait for the
        // snap key, which is usually pressed only after the drag is under way.
        if let Some(size) = self.mover.original_size(hwnd) {
            if unsafe { PostMessageW(hwnd, WM_CANCELMODE, 0, 0) } != 0 {
                self.drag.phase = Phase::Cancelling { size, since: Instant::now() };
            }
        }
    }

    /// Without the snap key the drag is left entirely to Windows.
    fn bypassed(&self) -> bool {
        self.off() || !snap_key_down(&self.settings.hotkeys.snap_key)
    }

    /// The monitor under a point, its zones, and which of them the point selects.
    fn hit_at(&self, x: i32, y: i32) -> Option<(MonitorInfo, Vec<RectD>, Vec<usize>)> {
        let monitor = self.monitors.from_point(x, y)?.clone();
        let zones = self.layout_for(&monitor.id).zones.clone();
        let area = monitor.work_area;
        let tolerance = HIT_TOLERANCE * scale_of(&monitor);
        let hit = zone_query::hit_test(
            &zones,
            (x - area.x) as f64 / area.w as f64,
            (y - area.y) as f64 / area.h as f64,
            tolerance / area.w as f64,
            tolerance / area.h as f64,
        );
        Some((monitor, zones, hit))
    }

    fn drag_moved(&mut self, hwnd: HWND, x: i32, y: i32) {
        if self.bypassed() {
            self.overlay = None;
            return;
        }
        let Some((monitor, zones, hit)) = self.hit_at(x, y) else {
            self.overlay = None;
            return;
        };
        let stale = self.overlay.as_ref().map_or(true, |o| o.monitor_id != monitor.id || o.zones() != zones.as_slice());
        if stale {
            self.overlay = None; // close the old one before the new one appears
            self.overlay = Overlay::show(&monitor, scale_of(&monitor), &zones, hwnd);
        }
        if let Some(overlay) = self.overlay.as_mut() {
            overlay.highlight(hit);
        }
    }

    /// The button was released on a real move: snap to whatever is under the cursor now.
    fn drag_dropped(&mut self, hwnd: HWND) {
        if self.bypassed() {
            return;
        }
        self.monitors.refresh();
        let Some((x, y)) = cursor_pos() else { return };
        let Some((monitor, zones, hit)) = self.hit_at(x, y) else { return };
        if hit.is_empty() {
            return;
        }
        self.snap_to(hwnd, &monitor, zone_query::union(&zones, &hit));
    }

    // ---- keyboard commands --------------------------------------------------------------------------

    fn active_window(&self, expected: Option<HWND>) -> Option<(HWND, MonitorInfo)> {
        let hwnd = unsafe { GetForegroundWindow() };
        // The key was pressed for one window; if focus has moved since, do nothing rather than move another.
        if self.off() || expected.is_some_and(|e| e != hwnd) || !is_snappable(hwnd) {
            return None;
        }
        Some((hwnd, self.monitors.from_window(hwnd)?.clone()))
    }

    pub fn send_active_to_zone(&mut self, index: usize) {
        let Some((hwnd, monitor)) = self.active_window(None) else { return };
        if let Some(zone) = self.layout_for(&monitor.id).zones.get(index).copied() {
            self.snap_to(hwnd, &monitor, zone);
        }
    }

    pub fn move_active(&mut self, dir: Direction, expected: HWND) {
        let Some((hwnd, monitor)) = self.active_window(Some(expected)) else { return };
        let zones = self.layout_for(&monitor.id).zones.clone();
        let Some(visible) = visible_rect(hwnd) else { return };
        let Some(current) = zone_query::nearest(&zones, RectD::from_pixels(visible, monitor.work_area)) else { return };

        // A window that is not sitting in a zone yet is first put into the nearest one.
        let current_rect = zones[current].to_pixels(monitor.work_area);
        if !self.mover.sits_in(hwnd, current_rect) {
            self.snap_to(hwnd, &monitor, zones[current]);
            return;
        }
        if let Some(next) = zone_query::neighbor(&zones, current, dir) {
            self.snap_to(hwnd, &monitor, zones[next]);
            return;
        }

        let Some(adjacent) = self.monitors.adjacent(&monitor, dir).cloned() else { return };
        let adjacent_zones = self.layout_for(&adjacent.id).zones.clone();
        let along = match dir {
            Direction::Left | Direction::Right => zones[current].center_y(),
            _ => zones[current].center_x(),
        };
        if let Some(entry) = zone_query::entry_zone(&adjacent_zones, dir, along) {
            self.snap_to(hwnd, &adjacent, adjacent_zones[entry]);
        }
    }
}
