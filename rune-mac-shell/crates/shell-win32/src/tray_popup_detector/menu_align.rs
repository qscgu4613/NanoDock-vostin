use std::collections::{HashMap, HashSet};

use crate::window_tracker::ScreenRectPx;

use super::constants::{
    TRAY_POPUP_WS_CAPTION_OR_THICKFRAME, TRAY_POPUP_WS_POPUP, WINEVENT_OBJECT_LOCATIONCHANGE,
    WINEVENT_OBJECT_SHOW, WINEVENT_SYSTEM_MENUPOPUPSTART,
};

// ---------------------------------------------------------------------------
// Click-Triggered MenuBar Alignment (`TrayMenuMenubarAlignFsm`)
// ---------------------------------------------------------------------------

/// Time window (ms) after a tray click during which newly shown popups / `#32768` menus owned by
/// the clicked process tree are positioned directly beneath the clicked icon on its monitor.
pub const TRAY_CLICK_MENU_ALIGN_WINDOW_MS: u64 = 1_000;
/// Window (ms) after our move in which a popup repositioned by its app may be re-aligned once more.
pub const TRAY_CLICK_MENU_ALIGN_RECORRECT_WINDOW_MS: u64 = 300;
/// Maximum corrective moves allowed per `HWND` before yielding control (`app_managed = true`).
pub const TRAY_CLICK_MENU_ALIGN_MAX_MOVES_PER_HWND: u8 = 2;
/// Position tolerance (px) within which an already-aligned popup is left untouched.
pub const TRAY_CLICK_MENU_ALIGN_TOLERANCE_PX: i32 = 2;
/// Maximum popup width (DIP) eligible for MenuBar alignment (wider windows are app main windows).
pub const TRAY_CLICK_MENU_ALIGN_MAX_WIDTH_DIP: f32 = 520.0;
/// Gap (physical px) between the MenuBar bottom edge and an aligned popup's new top edge.
pub const TRAY_CLICK_MENU_ALIGN_GAP_PX: i32 = 2;
const TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX: i32 = 4;

/// One root-window WinEvent observed after a tray click (`EVENT_OBJECT_SHOW`,
/// `EVENT_SYSTEM_MENUPOPUPSTART`, or `EVENT_OBJECT_LOCATIONCHANGE`), resolved to physical geometry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayMenuAlignEvent {
    pub event: u32,
    pub pid: u32,
    pub hwnd: isize,
    pub rect: ScreenRectPx,
    pub style: u32,
    pub is_maximized: bool,
    /// `true` when the window class is `"#32768"` (native popup menu).
    pub is_menu_class: bool,
    /// `TRAY_CLICK_MENU_ALIGN_MAX_WIDTH_DIP` converted to physical px at the popup's own DPI.
    pub max_width_px: i32,
    pub now_ms: u64,
}

/// `SetWindowPos(popup, ..., x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE)` request emitted by
/// [`TrayMenuMenubarAlignFsm`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TrayMenuAlignMove {
    pub hwnd: isize,
    pub x: i32,
    pub y: i32,
}

/// Computes the target `(x, y)` top-left origin for a click-opened tray menu/popup on the clicked
/// monitor (`bar` and `work`): centered horizontally on `icon` (clamped inside `work` with a 4 px
/// margin) and flush at `bar.bottom + 2` (clamped upward only if taller than remaining height).
#[inline]
pub fn compute_tray_popup_anchor_origin(
    popup: ScreenRectPx,
    icon: ScreenRectPx,
    bar: ScreenRectPx,
    work: ScreenRectPx,
) -> (i32, i32) {
    let w = popup.right.saturating_sub(popup.left).max(1);
    let h = popup.bottom.saturating_sub(popup.top).max(1);
    let work_w = work.right.saturating_sub(work.left);
    let x = if w >= work_w {
        work.left
    } else {
        let icon_cx = (icon.left + icon.right) / 2;
        let min_x = work.left + TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX;
        let max_x = (work.right - TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX - w).max(min_x);
        (icon_cx - w / 2).clamp(min_x, max_x)
    };
    let ideal_y = bar.bottom + TRAY_CLICK_MENU_ALIGN_GAP_PX;
    let max_y = (work.bottom - TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX - h).max(ideal_y);
    let y = if ideal_y + h > work.bottom - TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX {
        max_y
    } else {
        ideal_y
    };
    (x, y)
}

#[inline]
fn compute_submenu_clamp_origin(
    popup: ScreenRectPx,
    bar: ScreenRectPx,
    work: ScreenRectPx,
) -> (i32, i32) {
    let w = popup.right.saturating_sub(popup.left).max(1);
    let h = popup.bottom.saturating_sub(popup.top).max(1);
    let work_w = work.right.saturating_sub(work.left);
    let x = if w >= work_w {
        work.left
    } else {
        let min_x = work.left + TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX;
        let max_x = (work.right - TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX - w).max(min_x);
        popup.left.clamp(min_x, max_x)
    };
    let min_y = bar.bottom + TRAY_CLICK_MENU_ALIGN_GAP_PX;
    let max_y = (work.bottom - TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX - h).max(min_y);
    let y = popup.top.clamp(min_y, max_y);
    (x, y)
}

#[inline]
fn is_within_align_tolerance(popup: ScreenRectPx, target: (i32, i32)) -> bool {
    (popup.left - target.0).abs() <= TRAY_CLICK_MENU_ALIGN_TOLERANCE_PX
        && (popup.top - target.1).abs() <= TRAY_CLICK_MENU_ALIGN_TOLERANCE_PX
}

/// Pure candidate predicate: a native `#32768` menu, or a borderless `WS_POPUP` top-level popup
/// without `WS_CAPTION | WS_THICKFRAME` that is not maximized and narrower than `max_width_px`.
#[inline]
pub fn is_tray_menu_align_candidate(ev: &TrayMenuAlignEvent) -> bool {
    let width = ev.rect.right.saturating_sub(ev.rect.left);
    let height = ev.rect.bottom.saturating_sub(ev.rect.top);
    ev.is_menu_class
        || ((ev.style & TRAY_POPUP_WS_POPUP) != 0
            && (ev.style & TRAY_POPUP_WS_CAPTION_OR_THICKFRAME) == 0
            && !ev.is_maximized
            && width >= 16
            && height >= 16
            && width < ev.max_width_px)
}

/// Maximum emergency offscreen-above-top rescues per `HWND` in the popup stabilizer guard once
/// `app_managed = true`, preventing pathological apps from spinning while defeating multi-pass
/// Electron/Chromium animations that push a menu above `y = 0`.
const TRAY_OFFSCREEN_TOP_RESCUE_BUDGET: u8 = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct TrackedPopupState {
    last_moved_ms: u64,
    moves: u8,
    app_managed: bool,
    is_primary: bool,
    offscreen_rescues: u8,
}

/// Deterministic, unit-testable alignment state machine armed for one tray click.
///
/// Invariants:
/// - Armed before dispatching any click message / UIA invoke, across `TRAY_CLICK_MENU_ALIGN_WINDOW_MS`.
/// - First candidate popup (not in `baseline`) is anchored beneath `icon_rect_px` at
///   `bar.bottom + 2` inside `work_area_px` on the clicked monitor regardless of where the app
///   initially placed it (above MenuBar, off-screen `(0, 0)`, or on another monitor).
/// - Popups that fire `EVENT_OBJECT_SHOW` while still `0x0` / `< 16x16` (common for Electron /
///   Chromium `BrowserWindow` menus) are recorded as pending and aligned on their first
///   materialized `EVENT_OBJECT_LOCATIONCHANGE` inside the discovery window.
/// - Cascading secondary popups already below `bar.bottom` on the clicked monitor stay beside
///   their parent menu; off-monitor or MenuBar-invading submenus are clamped onto the clicked
///   monitor below `bar.bottom + 2`.
/// - Bounded `EVENT_OBJECT_LOCATIONCHANGE` re-correction: at most 2 moves per `HWND` within 300 ms
///   of our move (or initial `SHOW`); after 2 moves the `HWND` is marked `app_managed = true` and
///   never touched again by the FSM.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuMenubarAlignFsm {
    armed_at_ms: u64,
    tree_pids: HashSet<u32>,
    menubar_rect_px: ScreenRectPx,
    icon_rect_px: ScreenRectPx,
    work_area_px: ScreenRectPx,
    baseline: HashSet<isize>,
    pending_resize: HashSet<isize>,
    tracked: HashMap<isize, TrackedPopupState>,
    total_moves: usize,
}

impl TrayMenuMenubarAlignFsm {
    /// Arms a fresh alignment window for `tree_pids` beneath `icon_rect_px` on the monitor
    /// owning `menubar_rect_px` / `work_area_px` at `now_ms`.
    pub fn arm(
        tree_pids: HashSet<u32>,
        menubar_rect_px: ScreenRectPx,
        icon_rect_px: ScreenRectPx,
        work_area_px: ScreenRectPx,
        baseline: HashSet<isize>,
        now_ms: u64,
    ) -> Self {
        let effective_icon = if !icon_rect_px.is_empty() {
            icon_rect_px
        } else {
            let cx = (menubar_rect_px.left + menubar_rect_px.right) / 2;
            ScreenRectPx::new(cx - 12, menubar_rect_px.top, cx + 12, menubar_rect_px.bottom)
        };
        Self {
            armed_at_ms: now_ms,
            tree_pids,
            menubar_rect_px,
            icon_rect_px: effective_icon,
            work_area_px,
            baseline,
            pending_resize: HashSet::new(),
            tracked: HashMap::new(),
            total_moves: 0,
        }
    }

    /// `true` while `now_ms` is still inside the `TRAY_CLICK_MENU_ALIGN_WINDOW_MS` window.
    #[inline]
    pub fn is_within_window(&self, now_ms: u64) -> bool {
        now_ms.saturating_sub(self.armed_at_ms) <= TRAY_CLICK_MENU_ALIGN_WINDOW_MS
    }

    /// `true` while either the initial discovery window OR an active 300 ms post-show/post-move
    /// re-correction window for a tracked popup is still open.
    #[inline]
    pub fn is_active_at(&self, now_ms: u64) -> bool {
        self.is_within_window(now_ms)
            || self.tracked.values().any(|st| {
                !st.app_managed
                    && st.last_moved_ms > 0
                    && now_ms.saturating_sub(st.last_moved_ms)
                        <= TRAY_CLICK_MENU_ALIGN_RECORRECT_WINDOW_MS
            })
    }

    #[inline]
    pub fn contains_pid(&self, pid: u32) -> bool {
        self.tree_pids.contains(&pid)
    }

    /// `true` when `EVENT_OBJECT_LOCATIONCHANGE` for `hwnd` should be probed by the WinEvent fast
    /// path (either a freshly shown `0x0`/`<16x16` window materializing inside the discovery window
    /// or a tracked popup still inside its 300 ms re-correction window).
    #[inline]
    pub(crate) fn should_probe_location_change(&self, hwnd: isize, now_ms: u64) -> bool {
        (self.pending_resize.contains(&hwnd) && self.is_within_window(now_ms))
            || self.tracked.get(&hwnd).is_some_and(|st| {
                !st.app_managed
                    && now_ms.saturating_sub(st.last_moved_ms)
                        <= TRAY_CLICK_MENU_ALIGN_RECORRECT_WINDOW_MS
            })
    }

    /// Consumes one bounded emergency rescue credit when an `app_managed` popup was pushed
    /// offscreen strictly above the monitor's top edge (`rect.top < menubar.top`).
    #[inline]
    pub(crate) fn try_consume_offscreen_top_rescue(&mut self, hwnd: isize) -> bool {
        let Some(st) = self.tracked.get_mut(&hwnd) else {
            return true;
        };
        if st.offscreen_rescues >= TRAY_OFFSCREEN_TOP_RESCUE_BUDGET {
            return false;
        }
        st.offscreen_rescues += 1;
        true
    }

    /// Number of moves emitted so far (diagnostic + bounded-move assertion).
    #[inline]
    pub fn moved_count(&self) -> usize {
        self.total_moves
    }

    /// `true` once `hwnd` has been moved at least once by this FSM.
    #[inline]
    pub fn has_moved(&self, hwnd: isize) -> bool {
        self.tracked.get(&hwnd).is_some_and(|st| st.moves > 0)
    }

    /// `true` once `hwnd` exhausted its move budget (`>= 2`) and yielded to the application.
    #[inline]
    pub fn is_app_managed(&self, hwnd: isize) -> bool {
        self.tracked.get(&hwnd).is_some_and(|st| st.app_managed)
    }

    fn target_for_popup(&self, rect: ScreenRectPx, is_primary: bool) -> (i32, i32) {
        if is_primary {
            compute_tray_popup_anchor_origin(
                rect,
                self.icon_rect_px,
                self.menubar_rect_px,
                self.work_area_px,
            )
        } else {
            compute_submenu_clamp_origin(rect, self.menubar_rect_px, self.work_area_px)
        }
    }

    fn on_location_change(&mut self, ev: &TrayMenuAlignEvent) -> Option<TrayMenuAlignMove> {
        let st = self.tracked.get_mut(&ev.hwnd)?;
        if st.app_managed
            || ev.now_ms.saturating_sub(st.last_moved_ms)
                > TRAY_CLICK_MENU_ALIGN_RECORRECT_WINDOW_MS
        {
            return None;
        }
        if !is_tray_menu_align_candidate(ev) {
            return None;
        }
        let target = if st.is_primary {
            compute_tray_popup_anchor_origin(
                ev.rect,
                self.icon_rect_px,
                self.menubar_rect_px,
                self.work_area_px,
            )
        } else {
            compute_submenu_clamp_origin(ev.rect, self.menubar_rect_px, self.work_area_px)
        };
        if is_within_align_tolerance(ev.rect, target) {
            return None;
        }
        if st.moves >= TRAY_CLICK_MENU_ALIGN_MAX_MOVES_PER_HWND {
            st.app_managed = true;
            return None;
        }
        st.moves += 1;
        st.last_moved_ms = ev.now_ms;
        if st.moves >= TRAY_CLICK_MENU_ALIGN_MAX_MOVES_PER_HWND {
            st.app_managed = true;
        }
        self.total_moves += 1;
        Some(TrayMenuAlignMove {
            hwnd: ev.hwnd,
            x: target.0,
            y: target.1,
        })
    }

    fn align_newly_materialized(&mut self, ev: &TrayMenuAlignEvent) -> Option<TrayMenuAlignMove> {
        let work_h = self.work_area_px.bottom.saturating_sub(self.work_area_px.top);
        let popup_h = ev.rect.bottom.saturating_sub(ev.rect.top);
        if !ev.is_menu_class && work_h > 0 && popup_h >= work_h {
            return None;
        }
        if !is_tray_menu_align_candidate(ev) {
            return None;
        }

        let is_primary = self.tracked.is_empty();
        if !is_primary {
            let work = self.work_area_px;
            let bar = self.menubar_rect_px;
            let on_clicked_monitor = ev.rect.right > work.left
                && ev.rect.left < work.right
                && ev.rect.bottom > bar.top
                && ev.rect.top < work.bottom;
            if on_clicked_monitor
                && ev.rect.top >= bar.bottom
                && ev.rect.bottom <= work.bottom - TRAY_CLICK_MENU_ALIGN_EDGE_MARGIN_PX
            {
                self.tracked.insert(
                    ev.hwnd,
                    TrackedPopupState {
                        last_moved_ms: ev.now_ms,
                        moves: 0,
                        app_managed: false,
                        is_primary: false,
                        offscreen_rescues: 0,
                    },
                );
                return None;
            }
        }

        let target = self.target_for_popup(ev.rect, is_primary);
        if is_within_align_tolerance(ev.rect, target) {
            self.tracked.insert(
                ev.hwnd,
                TrackedPopupState {
                    last_moved_ms: ev.now_ms,
                    moves: 0,
                    app_managed: false,
                    is_primary,
                    offscreen_rescues: 0,
                },
            );
            return None;
        }
        self.tracked.insert(
            ev.hwnd,
            TrackedPopupState {
                last_moved_ms: ev.now_ms,
                moves: 1,
                app_managed: false,
                is_primary,
                offscreen_rescues: 0,
            },
        );
        self.total_moves += 1;
        Some(TrayMenuAlignMove {
            hwnd: ev.hwnd,
            x: target.0,
            y: target.1,
        })
    }

    /// Feeds one WinEvent. Emits anchored `SetWindowPos` moves bounded to at most 2 per `HWND`.
    pub fn on_event(&mut self, ev: &TrayMenuAlignEvent) -> Option<TrayMenuAlignMove> {
        if ev.hwnd == 0
            || !self.tree_pids.contains(&ev.pid)
            || self.baseline.contains(&ev.hwnd)
            || self.menubar_rect_px.is_empty()
            || self.work_area_px.is_empty()
        {
            return None;
        }
        if ev.event == WINEVENT_OBJECT_LOCATIONCHANGE {
            if ev.rect.is_empty() {
                return None;
            }
            if self.pending_resize.contains(&ev.hwnd) {
                if !self.is_within_window(ev.now_ms) || self.tracked.contains_key(&ev.hwnd) {
                    self.pending_resize.remove(&ev.hwnd);
                    return None;
                }
                let width = ev.rect.right.saturating_sub(ev.rect.left);
                let height = ev.rect.bottom.saturating_sub(ev.rect.top);
                if width < 16 || height < 16 {
                    return None;
                }
                self.pending_resize.remove(&ev.hwnd);
                return self.align_newly_materialized(ev);
            }
            return self.on_location_change(ev);
        }
        if !matches!(
            ev.event,
            WINEVENT_OBJECT_SHOW | WINEVENT_SYSTEM_MENUPOPUPSTART
        ) {
            return None;
        }
        if !self.is_within_window(ev.now_ms) || self.tracked.contains_key(&ev.hwnd) {
            return None;
        }
        let width = ev.rect.right.saturating_sub(ev.rect.left);
        let height = ev.rect.bottom.saturating_sub(ev.rect.top);
        if ev.rect.is_empty() || (!ev.is_menu_class && (width < 16 || height < 16)) {
            self.pending_resize.insert(ev.hwnd);
            return None;
        }
        self.pending_resize.remove(&ev.hwnd);
        self.align_newly_materialized(ev)
    }
}
