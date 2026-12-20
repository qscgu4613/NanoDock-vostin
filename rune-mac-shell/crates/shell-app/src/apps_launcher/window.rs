// Apps Launcher Win32 window placement, HWND attach/release, backdrop, and latency tracing.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rune::WindowHandle;
use shell_compositor::{
    BackdropRegion, BackdropStyle, FocusDismissSubclass, HostBackdropController,
    MenuSurfaceSubclass, MonitorBoundsPx, OutsideClickDismissGuard, OutsideClickDismissOptions,
    POPOVER_ANCHOR_GAP_DIP, POPOVER_EDGE_MARGIN_DIP, PopoverDismissTarget, RectPx, RepositionGuard,
    acquire_overlay_foreground_focus, configure_spotlight_window,
    expand_card_rect_with_shadow_margin_px, get_hwnd_dpi_scale, get_window_rect_px,
    hide_overlay_window, notify_window_geometry_sync, position_overlay_window_cloaked,
    position_overlay_window_hidden, reposition_window_px_atomic,
};
use shell_ui::{
    APPS_LAUNCHER_CORNER_RADIUS_DIP, APPS_LAUNCHER_HEIGHT_DIP, APPS_LAUNCHER_WIDTH_DIP,
    DOCK_BOTTOM_MARGIN_DIP, POPOVER_SHADOW_MARGIN_DIP,
};
use shell_win32::MonitorMetrics;

use crate::state::ShellRuntime;
use crate::watchdog::{UiStage, enter_ui_stage};

use super::controller::AppsLauncherController;

/// Pending open-latency sample `(open() entered, UI-thread prepare time)`, consumed by the first
/// presented frame so every open logs one click-to-first-frame line in `rune-mac-shell.log`.
static OPEN_LATENCY_TRACE: Mutex<Option<(Instant, Duration)>> = Mutex::new(None);
static OPEN_LATENCY_PENDING: AtomicBool = AtomicBool::new(false);

pub(super) fn begin_open_latency_trace(open_started: Instant) {
    let prepare = open_started.elapsed();
    *OPEN_LATENCY_TRACE.lock().unwrap_or_else(|e| e.into_inner()) = Some((open_started, prepare));
    OPEN_LATENCY_PENDING.store(true, Ordering::Release);
}

/// Invoked from the `"apps_launcher"` window's `on_frame_drawn` hook (cheap atomic check per frame).
pub(crate) fn note_apps_launcher_frame_drawn() {
    if !OPEN_LATENCY_PENDING.swap(false, Ordering::AcqRel) {
        return;
    }
    let Some((started, prepare)) = OPEN_LATENCY_TRACE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
    else {
        return;
    };
    shell_win32::log_info(format!(
        "apps launcher open: first frame {} ms (UI prepare {} ms)",
        started.elapsed().as_millis(),
        prepare.as_millis()
    ));
}

/// Computes the physical screen rect of the Apps Launcher card centered horizontally above the
/// Dock on `monitor`, clamped safely within `monitor` bounds with `6 DIP` edge clearance.
pub fn compute_apps_launcher_card_rect_px(
    monitor: MonitorMetrics,
    dock_pill_height_dip: f32,
) -> RectPx {
    let scale = monitor.scale.max(0.5);
    let bounds = MonitorBoundsPx::new(
        monitor.origin_phys.0,
        monitor.origin_phys.1,
        monitor.origin_phys.0 + monitor.size_phys.0,
        monitor.origin_phys.1 + monitor.size_phys.1,
    );
    let w_px = (APPS_LAUNCHER_WIDTH_DIP * scale).round().max(1.0) as i32;
    let h_px = (APPS_LAUNCHER_HEIGHT_DIP * scale).round().max(1.0) as i32;
    let margin_px = (POPOVER_EDGE_MARGIN_DIP * scale).round() as i32;
    let gap_px = ((POPOVER_ANCHOR_GAP_DIP + 6.0) * scale).round() as i32;
    let dock_reserve_px = ((dock_pill_height_dip + DOCK_BOTTOM_MARGIN_DIP) * scale).round() as i32;

    let raw_x = bounds.left + (bounds.width() - w_px) / 2;
    let raw_y = bounds.bottom - dock_reserve_px - gap_px - h_px;

    let min_x = bounds.left + margin_px;
    let max_x = (bounds.right - margin_px - w_px).max(min_x);
    let min_y = bounds.top + margin_px;
    let max_y = (bounds.bottom - margin_px - h_px).max(min_y);

    let x = raw_x.clamp(min_x, max_x);
    let y = raw_y.clamp(min_y, max_y);
    RectPx::new(x, y, x + w_px, y + h_px)
}

/// Fullscreen Launchpad renders its own fullscreen `HostBackdropController` blur + dimmed veil;
/// binding raw desktop `BackdropCapture` (`lens_source`) in fullscreen mode would let `OpticalPass`
/// desktop lenses inside expanded folders sample raw unblurred desktop pixels straight through the
/// Launchpad backdrop. Restrict live desktop lens capture strictly to the floating Start Menu card.
#[inline]
fn wants_desktop_lens_capture(
    fullscreen: bool,
    reduce_transparency: bool,
    surface_style: shell_ui::GlobalSurfaceStyle,
) -> bool {
    !fullscreen && !reduce_transparency && surface_style.is_liquid_glass()
}

fn launcher_rects(
    monitor: MonitorMetrics,
    pill_height: f32,
    fullscreen: bool,
) -> (RectPx, RectPx) {
    if fullscreen {
        let (x, y) = monitor.origin_phys;
        let (w, h) = monitor.size_phys;
        return (RectPx::new(x, y, x + w, y + h), RectPx::new(0, 0, w, h));
    }
    expand_card_rect_with_shadow_margin_px(
        compute_apps_launcher_card_rect_px(monitor, pill_height),
        POPOVER_SHADOW_MARGIN_DIP,
        monitor.scale.max(0.5),
    )
}

/// Computes the exact interior [`PopoverDismissTarget`] for `OutsideClickDismissGuard`:
/// - In floating Nano Start Menu mode, protects strictly the visible card bounds (excluding the
///   20 DIP transparent shadow margin) so clicking blank desktop, Wallpaper Engine, Desktop
///   Widgets (`WS_EX_NOACTIVATE`), Dock, MenuBar, shadow margin, or another display dismisses it.
/// - In fullscreen Launchpad mode, protects the active monitor bounds so clicks on secondary
///   displays dismiss Launchpad while in-monitor blank clicks stay handled by Launchpad itself.
pub(super) fn compute_apps_launcher_dismiss_target(
    monitor: MonitorMetrics,
    dock_pill_height_dip: f32,
    fullscreen: bool,
) -> PopoverDismissTarget {
    let protected_rect = if fullscreen {
        let (x, y) = monitor.origin_phys;
        let (w, h) = monitor.size_phys;
        RectPx::new(x, y, x + w, y + h)
    } else {
        compute_apps_launcher_card_rect_px(monitor, dock_pill_height_dip)
    };
    PopoverDismissTarget::from_rects(protected_rect, None)
}

#[test]
fn classic_covers_negative_origin_monitor_and_floating_keeps_shadow_margin() {
    let mon = MonitorMetrics::from_raw(-2560, -120, 0, 1320, 144);
    let (screen, client) = launcher_rects(mon, 64.0, true);
    assert_eq!(screen, RectPx::new(-2560, -120, 0, 1320));
    assert_eq!(client, RectPx::new(0, 0, 2560, 1440));
    assert_eq!(
        launcher_rects(mon, 64.0, false),
        expand_card_rect_with_shadow_margin_px(
            compute_apps_launcher_card_rect_px(mon, 64.0),
            POPOVER_SHADOW_MARGIN_DIP,
            mon.scale,
        )
    );
}

#[test]
fn fullscreen_launchpad_disables_raw_desktop_lens_capture() {
    let liquid = shell_ui::GlobalSurfaceStyle::default();
    let frosted = liquid.with_frosted(true);
    assert!(!wants_desktop_lens_capture(true, false, liquid));
    assert!(!wants_desktop_lens_capture(true, true, liquid));
    assert!(!wants_desktop_lens_capture(true, false, frosted));
    assert!(wants_desktop_lens_capture(false, false, liquid));
    assert!(!wants_desktop_lens_capture(false, true, liquid));
    assert!(!wants_desktop_lens_capture(false, false, frosted));
}

impl AppsLauncherController {
    /// Attaches native Win32 styling (`WS_EX_TOOLWINDOW`, focusable), `BackdropStyle::popover()`
    /// `HostBackdropController`, and `FocusDismissSubclass` (`WA_INACTIVE`) to the lazily created
    /// `"apps_launcher"` HWND on the STA UI thread.
    pub fn attach_hwnd(
        &mut self,
        handle: &WindowHandle,
        hwnd: isize,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        self.window_handle = Some(handle.clone());
        self.hwnd = hwnd;
        self.self_weak = Some(Arc::downgrade(self_arc));
        runtime.register_own_hwnd(hwnd);
        runtime.set_apps_launcher_hwnd(hwnd);

        if let Err(err) = configure_spotlight_window(hwnd) {
            eprintln!("[shell-app] AppsLauncher configure_spotlight_window failed: {err}");
        }
        match MenuSurfaceSubclass::install(hwnd, true, None, None) {
            Ok(sub) => self.surface_subclass = Some(sub),
            Err(err) => eprintln!("[shell-app] AppsLauncher MenuSurfaceSubclass failed: {err}"),
        }
        self.dpi_scale = get_hwnd_dpi_scale(hwnd).max(0.5);

        match HostBackdropController::attach_with_style(
            hwnd,
            BackdropStyle::dock_liquid_glass(self.surface_style.blur_percent),
        ) {
            Ok(mut controller) => {
                let _ = controller.hide();
                self.backdrop = Some(controller);
            }
            Err(err) => eprintln!("[shell-app] AppsLauncher HostBackdropController failed: {err}"),
        }

        let self_weak = Arc::downgrade(self_arc);
        let rt_weak = Arc::downgrade(runtime);
        let on_focus_lost = Arc::new(move || {
            let Some(rt_ui) = rt_weak.upgrade() else {
                return;
            };
            let weak_ui = self_weak.clone();
            let rt_for_cb = Arc::clone(&rt_ui);
            rt_ui.update_apps_launcher(move |state| {
                if let Some(ctrl_arc) = weak_ui.upgrade()
                    && let Ok(mut ctrl) = ctrl_arc.lock()
                    && ctrl.is_open
                {
                    ctrl.close_with_state(state, &rt_for_cb);
                }
            });
        });

        match FocusDismissSubclass::install(hwnd, on_focus_lost) {
            Ok(sub) => {
                sub.set_enabled(false);
                sub.set_suppress_tasklist(true);
                self.focus_subclass = Some(sub);
            }
            Err(err) => eprintln!("[shell-app] AppsLauncher FocusDismissSubclass failed: {err}"),
        }

        if self.pending_open {
            self.pending_open = false;
            let mon = self.resolved_monitor(runtime);
            // Rune's `Host::try_create` holds `DWMWA_CLOAK = 1` until Frame 0 finishes presenting,
            // so restore `WS_VISIBLE` (`keep_visible = true`) without activating yet; focus and
            // focus-dismiss arm inside `on_frame_drawn` right after `cloak.lift()`.
            self.prepare_on_monitor_for_reveal(mon, runtime.current_dock_pill_height_dip(), true);
        } else if !self.is_open {
            let mon = self.resolved_monitor(runtime);
            let (compact_rect, _) =
                launcher_rects(mon, runtime.current_dock_pill_height_dip(), false);
            let _ = hide_overlay_window(hwnd, self.backdrop.as_mut());
            let _reposition_guard = RepositionGuard::enter(hwnd);
            if position_overlay_window_hidden(hwnd, compact_rect).is_ok() {
                let _ = notify_window_geometry_sync(
                    hwnd,
                    compact_rect.width(),
                    compact_rect.height(),
                    None,
                );
            }
            runtime.hide_apps_launcher_window();
        }
    }

    /// Invoked by Rune's `on_window_released` hook right before `Host::release()` tears down the
    /// hidden Win32 HWND + DX12 SwapChain (0 VRAM & 0 FPS while closed).
    pub fn on_hwnd_released(&mut self, runtime: &ShellRuntime) {
        let _stage = enter_ui_stage(UiStage::WindowLifecycle);
        let old_hwnd = self.hwnd;
        self.disarm_outside_click_dismiss_guard();
        if let Some(sub) = self.focus_subclass.as_ref() {
            sub.set_enabled(false);
        }
        self.pending_reveal_focus = false;
        self.closing_anim = false;
        if let Some(capture) = self.capture.as_mut() {
            capture.stop();
        }
        self.focus_subclass = None;
        self.backdrop = None;
        self.surface_subclass = None;
        self.hwnd = 0;
        self.window_handle = None;
        if let Ok(mut session) = self.session_icons.lock() {
            session.clear();
            session.shrink_to_fit();
        }
        if old_hwnd != 0 {
            runtime.set_apps_launcher_hwnd(0);
            runtime.unregister_own_hwnd(old_hwnd);
        }
    }

    /// Invoked from the `"apps_launcher"` window's `on_frame_drawn` hook immediately after Rune
    /// presents Frame 0 and lifts `DWMWA_CLOAK`. Acquires foreground keyboard focus and arms
    /// `FocusDismissSubclass` at the exact instant the rendered Launchpad becomes visible.
    pub fn on_frame_drawn(&mut self) {
        note_apps_launcher_frame_drawn();
        if self.is_open && self.pending_reveal_focus && self.hwnd != 0 {
            self.pending_reveal_focus = false;
            if let Err(err) = acquire_overlay_foreground_focus(self.hwnd) {
                eprintln!("[shell-app] acquire_overlay_foreground_focus(AppsLauncher) failed: {err}");
            }
            if let Some(sub) = self.focus_subclass.as_ref() {
                sub.set_enabled(true);
            }
        }
    }

    pub(super) fn show_or_request_open(&mut self, runtime: &ShellRuntime) {
        let mon = self.resolved_monitor(runtime);
        let pill_h = runtime.current_dock_pill_height_dip();
        if self.hwnd == 0 {
            let (outer_rect, _) = launcher_rects(mon, pill_h, self.fullscreen);
            self.pending_open = true;
            self.pending_reveal_focus = false;
            self.set_open_state(true);
            runtime.open_apps_launcher_window_at((outer_rect.left, outer_rect.top));
            return;
        }
        // Prepare geometry, DPI sync, and HostBackdrop while the HWND is STILL hidden (`WS_VISIBLE == 0`),
        // then let Rune's `Request::Open` -> `Win::show` apply `DWMWA_CLOAK = 1` before revealing,
        // render Frame 0 at the exact target size, and lift the cloak atomically (zero flash).
        self.prepare_on_monitor_for_reveal(mon, pill_h, false);
        runtime.open_apps_launcher_window();
    }

    pub(super) fn sync_backdrop_opacity(&mut self, opacity: f32) {
        if self.reduce_transparency {
            return;
        }
        if let Some(bd) = self.backdrop.as_mut() {
            let _ = bd.set_opacity(opacity);
        }
    }

    fn update_backdrop_for_monitor(&mut self, monitor: MonitorMetrics, dock_pill_height_dip: f32) {
        let want_liquid =
            wants_desktop_lens_capture(self.fullscreen, self.reduce_transparency, self.surface_style);
        let (outer_rect, inner_card_client) =
            launcher_rects(monitor, dock_pill_height_dip, self.fullscreen);
        if want_liquid && self.hwnd != 0 {
            let card_rect = compute_apps_launcher_card_rect_px(monitor, dock_pill_height_dip);
            if let Some(capture) = self.capture.as_mut() {
                capture.sync_with_lens(
                    self.hwnd,
                    (outer_rect.left, outer_rect.top),
                    (outer_rect.width(), outer_rect.height()),
                    Some([
                        card_rect.left,
                        card_rect.top,
                        card_rect.right,
                        card_rect.bottom,
                    ]),
                    true,
                    self.allow_screenshots,
                );
            }
        } else if let Some(capture) = self.capture.as_mut() {
            capture.stop();
        }
        let Some(bd) = self.backdrop.as_mut() else {
            return;
        };
        if self.reduce_transparency {
            let _ = bd.hide();
            return;
        }
        let target_scale = monitor.scale.max(0.5);
        let radius = if self.fullscreen {
            0.0
        } else {
            APPS_LAUNCHER_CORNER_RADIUS_DIP
        };
        let outer_w_dip = (outer_rect.width() as f32) / target_scale;
        let outer_h_dip = (outer_rect.height() as f32) / target_scale;
        let card_offset_dip = (
            (inner_card_client.left as f32) / target_scale,
            (inner_card_client.top as f32) / target_scale,
        );
        let inset_px = if self.fullscreen {
            0.0
        } else {
            0.5 / target_scale
        };
        let (width, height) = if self.fullscreen {
            (outer_w_dip, outer_h_dip)
        } else {
            (APPS_LAUNCHER_WIDTH_DIP, APPS_LAUNCHER_HEIGHT_DIP)
        };
        let region = BackdropRegion::new(
            card_offset_dip.0 + inset_px,
            card_offset_dip.1 + inset_px,
            (width - 2.0 * inset_px).max(0.0),
            (height - 2.0 * inset_px).max(0.0),
            (radius - inset_px).max(0.0),
        );
        let backdrop_blur = if self.fullscreen {
            self.fullscreen_blur_percent
        } else {
            self.surface_style.blur_percent
        };
        let _ = bd.set_blur_sigma(shell_ui::dock::dock_frost_radius(backdrop_blur) * 0.5);
        let res = if self.fullscreen {
            bd.update_circular_rounded_region(region, target_scale)
        } else {
            bd.update_region(region, target_scale)
        };
        if let Err(err) = res {
            eprintln!("[shell-app] AppsLauncher backdrop update failed: {err}");
        }
    }

    pub(super) fn prepare_on_monitor_for_reveal(
        &mut self,
        monitor: MonitorMetrics,
        dock_pill_height_dip: f32,
        keep_visible_while_cloaked: bool,
    ) {
        if self.hwnd == 0 {
            return;
        }
        let target_scale = monitor.scale.max(0.5);
        let rune_scale = self.window_handle.as_ref().and_then(WindowHandle::scale);
        let prev_hwnd_scale = get_hwnd_dpi_scale(self.hwnd).max(0.5);
        let needs_dpi_sync = rune_scale
            .map(|s| (s as f32 - target_scale).abs() > 1e-3)
            .unwrap_or_else(|| (prev_hwnd_scale - target_scale).abs() > 1e-3);
        self.dpi_scale = target_scale;
        let (outer_rect, inner_card_client) =
            launcher_rects(monitor, dock_pill_height_dip, self.fullscreen);

        if let Some(sub) = self.surface_subclass.as_ref() {
            sub.set_interactive_client_rect(Some(inner_card_client));
        }
        if let Some(sub) = self.focus_subclass.as_ref() {
            sub.set_enabled(false);
        }
        let already_positioned =
            !keep_visible_while_cloaked && !needs_dpi_sync && get_window_rect_px(self.hwnd) == Some(outer_rect);
        if !already_positioned {
            // Position and size atomically under `RepositionGuard` while hidden or DWM-cloaked WITHOUT
            // `WindowHandle::resize_instant` (which clamps to `rcWork` and clips the bottom strip in
            // fullscreen mode), then synchronize winit/Rune DPI & swapchain dimensions before Frame 0.
            let pos_res = {
                let _reposition_guard = RepositionGuard::enter(self.hwnd);
                if keep_visible_while_cloaked {
                    position_overlay_window_cloaked(self.hwnd, outer_rect)
                } else {
                    position_overlay_window_hidden(self.hwnd, outer_rect)
                }
            };
            if let Err(err) = pos_res {
                eprintln!("[shell-app] AppsLauncher position_overlay_window failed: {err}");
                return;
            }
            let target_w = outer_rect.width();
            let target_h = outer_rect.height();
            let _ = notify_window_geometry_sync(
                self.hwnd,
                target_w,
                target_h,
                needs_dpi_sync.then_some(monitor.dpi),
            );
            if needs_dpi_sync && get_window_rect_px(self.hwnd) != Some(outer_rect) {
                let _ = reposition_window_px_atomic(
                    self.hwnd,
                    outer_rect.left,
                    outer_rect.top,
                    target_w,
                    target_h,
                );
                let _ = notify_window_geometry_sync(self.hwnd, target_w, target_h, None);
            }
        }
        self.update_backdrop_for_monitor(monitor, dock_pill_height_dip);
        if let Some(bd) = self.backdrop.as_mut()
            && !self.reduce_transparency
        {
            let init_alpha = if self.fullscreen {
                shell_ui::motion::LAUNCHPAD_ENTER_INITIAL_OPACITY
            } else {
                0.08
            };
            let _ = bd.set_opacity(init_alpha);
        }
        self.pending_reveal_focus = true;
        self.set_open_state(true);
    }

    /// Arms or updates `OutsideClickDismissGuard` (raw mouse input only; `dismiss_on_escape: false`
    /// so `AppsLauncher`'s own hierarchical Escape handler stays intact) so clicking empty desktop,
    /// Wallpaper Engine, Desktop Widgets, Dock, MenuBar, or transparent shadow margins closes the
    /// Nano Start Menu immediately even when no other window steals Win32 focus.
    pub(super) fn arm_outside_click_dismiss_guard(&mut self, runtime: &Arc<ShellRuntime>) {
        if runtime.is_headless {
            return;
        }
        let Some(self_weak) = self.self_weak.clone() else {
            return;
        };
        let mon = self.resolved_monitor(runtime);
        let pill_h = runtime.current_dock_pill_height_dip();
        let target = compute_apps_launcher_dismiss_target(mon, pill_h, self.fullscreen);
        self.dismiss_generation = self.dismiss_generation.wrapping_add(1);
        let expected_gen = self.dismiss_generation;
        let rt_clone = Arc::clone(runtime);
        let on_dismiss = Arc::new(move || {
            let weak_ui = self_weak.clone();
            let rt_ui = Arc::clone(&rt_clone);
            rt_clone.update_apps_launcher(move |state| {
                let screenshot_active = !rt_ui.is_headless
                    && (rt_ui.is_screenshot_yield_active()
                        || shell_win32::query_active_screenshot_overlay(&rt_ui.own_hwnds_vec())
                            .active);
                if let Some(ctrl_arc) = weak_ui.upgrade()
                    && let Ok(mut ctrl) = ctrl_arc.lock()
                    && ctrl.is_open
                    && ctrl.dismiss_generation == expected_gen
                {
                    if screenshot_active {
                        ctrl.arm_outside_click_dismiss_guard(&rt_ui);
                        return;
                    }
                    ctrl.close_with_state(state, &rt_ui);
                }
            });
        });
        let options = OutsideClickDismissOptions {
            dismiss_on_escape: false,
            initially_paused: false,
            on_alt_changed: None,
        };
        match OutsideClickDismissGuard::start_with_callbacks(target, options, on_dismiss) {
            Ok(guard) => self.dismiss_guard = Some(guard),
            Err(err) => {
                eprintln!("[shell-app] AppsLauncher OutsideClickDismissGuard failed: {err}");
            }
        }
    }

    pub(super) fn disarm_outside_click_dismiss_guard(&mut self) {
        self.dismiss_generation = self.dismiss_generation.wrapping_add(1);
        self.dismiss_guard = None;
    }

    pub(super) fn hide_and_release_native(&mut self, runtime: &ShellRuntime) {
        self.disarm_outside_click_dismiss_guard();
        self.pending_reveal_focus = false;
        self.closing_anim = false;
        if let Some(capture) = self.capture.as_mut() {
            capture.stop();
        }
        if let Some(sub) = self.focus_subclass.as_ref() {
            sub.set_enabled(false);
        }
        if self.hwnd != 0 {
            if let Some(bd) = self.backdrop.as_mut() {
                let _ = bd.set_opacity(1.0);
            }
            if let Err(err) = hide_overlay_window(self.hwnd, self.backdrop.as_mut()) {
                eprintln!("[shell-app] AppsLauncher hide_overlay_window failed: {err}");
            }
            // When closing a fullscreen Launchpad while keeping the HWND warm for fast floating
            // Start Menu wakeups, shrink the hidden surface back to compact floating size so no
            // fullscreen swapchain lingers in VRAM.
            if self.fullscreen {
                let mon = self.resolved_monitor(runtime);
                let (compact_rect, _) =
                    launcher_rects(mon, runtime.current_dock_pill_height_dip(), false);
                let _reposition_guard = RepositionGuard::enter(self.hwnd);
                if position_overlay_window_hidden(self.hwnd, compact_rect).is_ok() {
                    let _ = notify_window_geometry_sync(
                        self.hwnd,
                        compact_rect.width(),
                        compact_rect.height(),
                        None,
                    );
                }
            }
        }
        runtime.hide_apps_launcher_window();
    }

    pub fn sync_reduce_transparency_backdrop(
        &mut self,
        reduce_transparency: bool,
        runtime: &ShellRuntime,
    ) {
        self.reduce_transparency = reduce_transparency;
        {
            let store = runtime
                .settings_store
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let s = store.settings();
            self.surface_style = shell_ui::GlobalSurfaceStyle::from_flags(
                s.preferences.frosted,
                s.glass_style == shell_win32::dock_store::GlassStyle::Tinted,
                s.preferences.effective_dock_blur(),
            );
            self.fullscreen_blur_percent = s.preferences.blur;
            self.allow_screenshots = s.dock_allow_screenshots;
        }
        if !self.is_open || self.hwnd == 0 {
            return;
        }
        let mon = self.resolved_monitor(runtime);
        let pill_h = runtime.current_dock_pill_height_dip();
        self.update_backdrop_for_monitor(mon, pill_h);
        if let Some(guard) = self.dismiss_guard.as_ref() {
            guard.update_target(compute_apps_launcher_dismiss_target(
                mon,
                pill_h,
                self.fullscreen,
            ));
        }
    }

    pub fn set_allow_screenshots(&mut self, allow: bool, runtime: Option<&ShellRuntime>) {
        if self.allow_screenshots == allow {
            return;
        }
        self.allow_screenshots = allow;
        if !self.is_open || self.hwnd == 0 {
            return;
        }
        if let Some(rt) = runtime {
            let mon = self.resolved_monitor(rt);
            self.update_backdrop_for_monitor(mon, rt.current_dock_pill_height_dip());
        }
    }
}

struct CachedUserAvatar {
    path: Option<std::path::PathBuf>,
    modified: Option<std::time::SystemTime>,
    pixels: Option<rune::Pixels>,
}

/// Loads the Windows display name and cached circular account avatar for the Nano Start Menu
/// footer. Returns `None` for the avatar when no real Windows user picture is available so the
/// UI cleanly omits the avatar circle instead of showing a fake placeholder.
pub(super) fn load_start_menu_user_profile(
    is_classic: bool,
    is_headless: bool,
) -> (String, Option<rune::Pixels>) {
    if is_classic {
        return (String::new(), None);
    }
    let name = shell_win32::current_windows_user_display_name();
    if is_headless {
        return (name, None);
    }
    (name, cached_windows_user_avatar())
}

fn cached_windows_user_avatar() -> Option<rune::Pixels> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<CachedUserAvatar>>> =
        std::sync::OnceLock::new();
    let path = shell_win32::current_windows_user_avatar_path();
    let modified = path
        .as_ref()
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    let cell = CACHE.get_or_init(|| std::sync::Mutex::new(None));
    let mut guard = cell.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(entry) = guard.as_ref()
        && entry.path == path
        && entry.modified == modified
    {
        return entry.pixels.clone();
    }
    let pixels = path
        .as_deref()
        .and_then(shell_win32::load_windows_user_avatar_rgba_from_path)
        .map(|(w, h, rgba)| rune::Pixels::from_rgba(w, h, rgba));
    *guard = Some(CachedUserAvatar {
        path,
        modified,
        pixels: pixels.clone(),
    });
    pixels
}
