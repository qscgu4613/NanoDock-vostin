use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};
use std::sync::{Arc, Mutex};

use rune::{Cx, El, PointerPress, Tx};
use shell_compositor::{
    BackdropRegion, InteractiveHitRegions, RectPx, ensure_shell_overlay_topmost,
    sample_cursor_client_dip,
};
use shell_ui::{DockBoundsDip, DockState, dock_poll, dock_poll_with_cursor, dock_view};

use crate::startup_metrics;
use crate::state::{ShellRuntime, is_dock_popover_open_global};

use super::reposition::{
    DOCK_BLANK_RCLICK_SLOT, DOCK_ICON_DRAIN_SLOT, DockCallbackSlot, DockIconDrainCb,
    MULTI_MONITOR_RECONCILE_SLOT, MultiMonitorReconcileCb,
};

/// Lock-free VSync Dock input & hit-region bridge shared between Win32 subclassing,
/// `shell_dock_poll`, and `DockCompositorState` (zero locks per frame).
pub(crate) static DOCK_VSYNC_HWND: AtomicIsize = AtomicIsize::new(0);
pub(super) static DOCK_VSYNC_DPI_BITS: AtomicU32 = AtomicU32::new(0);
pub(super) static DOCK_VSYNC_HIDDEN: AtomicBool = AtomicBool::new(false);
pub(super) static DOCK_VSYNC_POPOVER_OPEN: AtomicBool = AtomicBool::new(false);
pub(crate) static DOCK_VSYNC_ENTER_HINT: AtomicBool = AtomicBool::new(false);

pub(crate) struct DockVSyncUiHandles {
    pub(crate) pointer_dirty: Arc<AtomicBool>,
    pub(crate) dock_hovered: Arc<AtomicBool>,
    pub(crate) hit_regions: InteractiveHitRegions,
    pub(crate) last_hit_rect_px: Option<RectPx>,
}

struct CachedSlot<T> {
    epoch: u64,
    value: Option<T>,
}

impl<T> CachedSlot<T> {
    const fn new() -> Self {
        Self {
            epoch: 0,
            value: None,
        }
    }
}

thread_local! {
    pub(crate) static DOCK_VSYNC_HANDLES: RefCell<Option<DockVSyncUiHandles>> = const { RefCell::new(None) };
    static TLS_MULTI_MONITOR_RECONCILE: RefCell<CachedSlot<MultiMonitorReconcileCb>> =
        const { RefCell::new(CachedSlot::new()) };
    static TLS_DOCK_ICON_DRAIN: RefCell<CachedSlot<DockIconDrainCb>> =
        const { RefCell::new(CachedSlot::new()) };
}

pub(super) fn invalidate_tls_multi_monitor_reconcile() {
    let _ = TLS_MULTI_MONITOR_RECONCILE.try_with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            cache.epoch = 0;
            cache.value = None;
        }
    });
}

pub(super) fn invalidate_tls_dock_icon_drain() {
    let _ = TLS_DOCK_ICON_DRAIN.try_with(|cell| {
        if let Ok(mut cache) = cell.try_borrow_mut() {
            cache.epoch = 0;
            cache.value = None;
        }
    });
}

#[inline]
fn with_cached_slot<T: Clone + 'static, R>(
    tls: &'static std::thread::LocalKey<RefCell<CachedSlot<T>>>,
    slot: &'static DockCallbackSlot<T>,
    f: impl FnOnce(&T) -> R,
) -> Option<R> {
    let cur_epoch = slot.epoch();
    let taken = tls.with(|cell| {
        let mut cache = cell.borrow_mut();
        if cache.epoch != cur_epoch {
            let (next_val, snap_epoch) = slot.snapshot();
            cache.value = next_val;
            cache.epoch = snap_epoch;
        }
        cache.value.take().map(|val| (val, cache.epoch))
    });
    let (val, snap_epoch) = taken?;
    struct Restore<T: 'static> {
        tls: &'static std::thread::LocalKey<RefCell<CachedSlot<T>>>,
        slot: &'static DockCallbackSlot<T>,
        val: Option<T>,
        snap_epoch: u64,
    }
    impl<T: 'static> Drop for Restore<T> {
        fn drop(&mut self) {
            if let Some(val) = self.val.take()
                && self.slot.epoch() == self.snap_epoch
            {
                let _ = self.tls.try_with(|cell| {
                    if let Ok(mut cache) = cell.try_borrow_mut()
                        && cache.epoch == self.snap_epoch
                        && cache.value.is_none()
                    {
                        cache.value = Some(val);
                    }
                });
            }
        }
    }
    let lease = Restore {
        tls,
        slot,
        val: Some(val),
        snap_epoch,
    };
    lease.val.as_ref().map(f)
}

#[inline]
pub(super) fn reset_dock_vsync_hit_cache() {
    let _ = DOCK_VSYNC_HANDLES.try_with(|cell| {
        if let Some(h) = cell.borrow_mut().as_mut() {
            h.last_hit_rect_px = None;
        }
    });
}

#[inline]
pub(crate) fn publish_dock_vsync_dpi(scale: f32) {
    if scale.is_finite() && scale >= 0.5 {
        DOCK_VSYNC_DPI_BITS.store(scale.to_bits(), Ordering::Release);
    }
}

#[inline]
pub(crate) fn current_dock_vsync_dpi() -> f32 {
    let s = f32::from_bits(DOCK_VSYNC_DPI_BITS.load(Ordering::Acquire));
    if s.is_finite() && s >= 0.5 { s } else { 1.0 }
}

#[inline]
pub(super) fn compute_effective_dock_hit_rect_px(
    pill_bounds: DockBoundsDip,
    hit_rect_dip: DockBoundsDip,
    popover_open: bool,
    scale: f32,
) -> RectPx {
    if hit_rect_dip.width <= 0.0 || hit_rect_dip.height <= 0.0 {
        return RectPx::default();
    }
    let hit_x = hit_rect_dip.x.max(0.0);
    let hit_right = (hit_rect_dip.x + hit_rect_dip.width).max(hit_x);
    let hit_w = (hit_right - hit_x).max(0.0);
    if popover_open {
        // While an AboveDock popover (context menu, Window Fan, Downloads Stack) is open, clamp
        // upward hit headroom to the pill top so DockWindow never intercepts popover bottom rows.
        let hit_y = hit_rect_dip.y.max(pill_bounds.y).max(0.0);
        let hit_bottom =
            (hit_rect_dip.y + hit_rect_dip.height).max(pill_bounds.y + pill_bounds.height);
        let hit_h = (hit_bottom - hit_y).max(0.0);
        RectPx::from_dip(hit_x, hit_y, hit_w, hit_h, scale)
    } else {
        let hit_y = hit_rect_dip.y.max(0.0);
        let hit_bottom = (hit_rect_dip.y + hit_rect_dip.height).max(hit_y);
        let hit_h = (hit_bottom - hit_y).max(0.0);
        RectPx::from_dip(hit_x, hit_y, hit_w, hit_h, scale)
    }
}

/// Primary Dock `AppSpec::poll` wrapper: runs multi-monitor MenuBar reconciliation strictly on
/// Rune's STA UI thread, samples latest live cursor client coordinates once per display VSync
/// tick (`GetCursorPos` + `ScreenToClient`), advances `shell_ui::dock_poll_with_cursor`, and
/// immediately updates `InteractiveHitRegions` (including expanded edge hysteresis) with zero
/// `SetWindowPos` or `surface.configure` calls.
pub(crate) fn shell_dock_poll(s: &mut DockState, now: f64, tx: &mut Tx) -> bool {
    let _tick_probe = startup_metrics::MainThreadTickProbe::enter();
    if startup_metrics::global().is_dock_frame0_presented() {
        with_cached_slot(
            &TLS_MULTI_MONITOR_RECONCILE,
            &MULTI_MONITOR_RECONCILE_SLOT,
            |reconcile| reconcile(s, false),
        );
    }

    let icons_updated = with_cached_slot(
        &TLS_DOCK_ICON_DRAIN,
        &DOCK_ICON_DRAIN_SLOT,
        |drain| drain(),
    )
    .unwrap_or(false);

    let hwnd = DOCK_VSYNC_HWND.load(Ordering::Acquire);
    if hwnd == 0 {
        return dock_poll(s, now, tx) || icons_updated;
    }
    s.set_external_cursor_sampling(true);

    let hidden = DOCK_VSYNC_HIDDEN.load(Ordering::Acquire);
    let scale = current_dock_vsync_dpi();
    let enter_hint = DOCK_VSYNC_ENTER_HINT.swap(false, Ordering::AcqRel);
    let (was_dirty, win32_hovered) = DOCK_VSYNC_HANDLES.with(|cell| {
        if let Some(h) = cell.borrow().as_ref() {
            (
                h.pointer_dirty.swap(false, Ordering::AcqRel),
                h.dock_hovered.load(Ordering::Acquire),
            )
        } else {
            (false, false)
        }
    });

    let cursor_dip = if hidden || s.is_dragging() {
        None
    } else if win32_hovered || was_dirty || enter_hint || s.is_hovering() {
        sample_cursor_client_dip(hwnd, scale).filter(|&(cx, cy)| {
            cx >= -64.0
                && cx <= s.canvas_size().0 + 64.0
                && cy >= -64.0
                && cy <= s.canvas_size().1 + 64.0
        })
    } else {
        None
    };

    let dock_popover_open = is_dock_popover_open_global();
    let tooltip_suppressed_changed = s.set_tooltip_suppressed_by_popover(dock_popover_open);
    let needs_rebuild = dock_poll_with_cursor(s, cursor_dip, now, tx);
    if tooltip_suppressed_changed && !needs_rebuild {
        tx.live_only();
    }

    if !hidden {
        let pill_bounds = s.orientation.bounds(s.canvas_size().0, s.current_animated_bounds());
        let hit_rect_dip = s.orientation.bounds(s.canvas_size().0, s.current_pill_hit_rect());
        let hit_popover_open =
            dock_popover_open || DOCK_VSYNC_POPOVER_OPEN.load(Ordering::Acquire);
        let hit_px =
            compute_effective_dock_hit_rect_px(pill_bounds, hit_rect_dip, hit_popover_open, scale);
        DOCK_VSYNC_HANDLES.with(|cell| {
            if let Some(h) = cell.borrow_mut().as_mut() {
                if !s.is_hovering() {
                    h.dock_hovered.store(false, Ordering::Release);
                }
                if h.last_hit_rect_px != Some(hit_px) {
                    h.last_hit_rect_px = Some(hit_px);
                    h.hit_regions.set_click_through_all(false);
                    if hit_px.is_empty() {
                        h.hit_regions.clear();
                    } else {
                        h.hit_regions.set_single_region(hit_px);
                    }
                }
            }
        });
    }

    needs_rebuild || icons_updated
}

/// `shell_ui::dock_view` plus right-click handling for the whole Dock. The root takes every
/// right-click: a press only counts when it starts and ends on the same element, and icons move
/// under the cursor while the fisheye animates.
pub(crate) fn shell_dock_view(s: &DockState, cx: &mut Cx<DockState>) -> El {
    // Structural view changes carry new apps, badges, icons and preferences.
    // Live hover animation frames never traverse other displays.
    with_cached_slot(
        &TLS_MULTI_MONITOR_RECONCILE,
        &MULTI_MONITOR_RECONCILE_SLOT,
        |reconcile| reconcile(s, true),
    );
    dock_view(s, cx).on_secondary_press(|state: &mut DockState, pt: PointerPress, _| {
        dispatch_dock_secondary_click(state, pt.x, pt.y);
    })
}

/// Resolves a right-click on the Dock from its live (magnified) geometry. Like a native taskbar
/// button, a slot owns the gaps around its icon; edge padding and dividers count as blank taskbar.
pub(crate) fn dispatch_dock_secondary_click(state: &DockState, x: f32, y: f32) {
    if state.is_dragging() {
        return;
    }
    let slot = state.hit_test_slot_dip(x, y).filter(|_| !state.is_below_icon_row_dip(x, y));
    let Some(slot) = slot else {
        // The headroom above the pill is not part of the taskbar.
        if state.axis_point(x, y).1 < state.current_resting_bounds().y {
            return;
        }
        let cb = DOCK_BLANK_RCLICK_SLOT
            .get_or_init(|| Mutex::new(None))
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned();
        if let Some(cb) = cb {
            cb(state.axis_point(x, y).0);
        }
        return;
    };
    let anchor = state.slot_anchor_x_dip(slot);
    if state.downloads_stack_slot_index() == Some(slot) {
        if let Some(cb) = &state.callbacks.on_downloads_stack_click {
            cb(true, anchor);
        }
    } else if slot == state.recycle_bin_slot_index() {
        if let Some(cb) = &state.callbacks.on_recycle_bin_click {
            cb(true, anchor);
        }
    } else if let Some(app_id) = state.hit_test_app_id_dip(x, y)
        && let Some(cb) = &state.callbacks.on_secondary_click_app
    {
        cb(app_id, anchor);
    }
}

/// Clip the entire glass surface at the canvas edge during retraction.
#[inline]
pub(crate) fn dock_backdrop_region(
    bounds: DockBoundsDip,
    window_h_dip: f32,
) -> Option<BackdropRegion> {
    let height = if window_h_dip.is_finite() && window_h_dip > 0.0 {
        bounds.height.min(window_h_dip - bounds.y)
    } else {
        bounds.height
    };
    if height <= 1.0 || bounds.width <= 1.0 {
        return None;
    }
    let radius = bounds.radius.clamp(0.0, bounds.width.min(height) * 0.5);
    Some(BackdropRegion::new(bounds.x, bounds.y, bounds.width, height, radius))
}

/// Keeps any open `PopoverWindow` strictly above Dock windows in `HWND_TOPMOST` Z-order after
/// Dock layout reconfigurations or auto-hide peek reveals.
#[inline]
pub(crate) fn keep_open_popover_above_dock(runtime: &ShellRuntime) {
    if runtime.is_popover_open() {
        let pop_hwnd = runtime.popover_hwnd();
        if pop_hwnd != 0 {
            let _ = ensure_shell_overlay_topmost(pop_hwnd);
            crate::popovers::keep_center_mist_behind_popover(
                runtime.center_mist_hwnd(),
                pop_hwnd,
            );
        }
    }
    let launcher_hwnd = runtime.apps_launcher_hwnd();
    if launcher_hwnd != 0
        && unsafe {
            windows::Win32::UI::WindowsAndMessaging::IsWindowVisible(
                windows::Win32::Foundation::HWND(launcher_hwnd as *mut std::ffi::c_void),
            )
            .as_bool()
        }
    {
        let _ = ensure_shell_overlay_topmost(launcher_hwnd);
    }
}
