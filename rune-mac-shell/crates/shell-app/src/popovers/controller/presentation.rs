//! `PopoverController` show/toggle transitions, tooltip scheduling, and live HWND presentation.

use std::sync::{Arc, Mutex, Weak};

use shell_compositor::{
    MonitorBoundsPx, PopoverAnchor, RectPx, compute_popover_rect_px,
    expand_card_rect_with_shadow_margin_px, get_hwnd_dpi_scale, get_primary_monitor_bounds_px,
    is_alt_key_down, show_popover_window_with_margin, sync_window_click_through_ex_style,
    sync_window_dpi_scale,
};
use shell_ui::{
    MENUBAR_HEIGHT_DIP, MenuBarTriggerKind, MenuSubmenuSide,
    POPOVER_SUBMENU_GAP_DIP, PopoverContent, compute_max_submenu_width_dip,
    compute_popover_size_dip, popover_corner_radius_dip,
};
use shell_win32::{PopoverToggleDecision, decide_toggle_transition, log_info};

use crate::layout::ShellWindowLayout;
use crate::state::ShellRuntime;
use crate::watchdog::{UiStage, enter_ui_stage};

use super::super::control_center::build_about_pc_state;
use super::dismiss_guard::build_popover_dismiss_target;
use super::monitor_context::PopoverMonitorContext;
use super::source::ActivePopoverSource;
use super::state::{PendingPopoverShow, PopoverController};

fn compute_submenu_side_for_content(
    content: &PopoverContent,
    pre_monitor: MonitorBoundsPx,
    parent_card_rect_px: RectPx,
    pre_scale: f32,
) -> MenuSubmenuSide {
    let max_sub_w = compute_max_submenu_width_dip(content);
    if max_sub_w > 0.0 {
        let right_avail_dip = (pre_monitor.right - parent_card_rect_px.right) as f32 / pre_scale;
        let left_avail_dip = (parent_card_rect_px.left - pre_monitor.left) as f32 / pre_scale;
        if right_avail_dip < max_sub_w + POPOVER_SUBMENU_GAP_DIP + 4.0
            && left_avail_dip > right_avail_dip
        {
            MenuSubmenuSide::Left
        } else {
            MenuSubmenuSide::Right
        }
    } else {
        MenuSubmenuSide::Right
    }
}

/// Brightness of the screen inside `card`, or `None` when nothing can be captured.
fn screen_luma(runtime: &ShellRuntime, card: RectPx) -> Option<f32> {
    if runtime.is_headless {
        return None;
    }
    shell_win32::screen_rect_mean_luma(card.left, card.top, card.right, card.bottom)
}

/// Clear glass takes on the color of what lies behind it, so with the automatic theme the text of a
/// Dock menu follows the actual backdrop: dark lettering would vanish over a dark desktop.
fn follows_backdrop_luma(runtime: &ShellRuntime) -> bool {
    runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .preferences
        .theme
        == 0
}

#[allow(clippy::too_many_arguments)]
fn push_popover_state_content(
    state: Option<&mut shell_ui::PopoverState>,
    runtime: &ShellRuntime,
    content: PopoverContent,
    animate_entrance: bool,
    shadow_margin: f32,
    submenu_side: MenuSubmenuSide,
    active_alt: bool,
    over_dark: bool,
    backdrop_luma: f32,
    force_frosted: bool,
) {
    let active_locale = runtime.locale();
    let active_rm = runtime.effective_reduce_motion();
    let active_rt = runtime.effective_reduce_transparency();
    let active_cfg = runtime.current_motion_config();
    let is_headless = runtime.is_headless;
    let active_dark = runtime.effective_dark_theme() || over_dark;
    let (frosted, glass_tinted, blur_percent) = {
        let store = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let s = store.settings();
        (
            s.preferences.frosted,
            s.glass_style == shell_win32::dock_store::GlassStyle::Tinted,
            s.preferences.blur,
        )
    };
    let apply_common = move |state: &mut shell_ui::PopoverState| {
        state.set_locale(active_locale);
        if !is_headless {
            state.dark = active_dark;
        }
        state.backdrop_luma = backdrop_luma;
        state.frosted = frosted;
        state.force_frosted = force_frosted;
        state.glass_tinted = glass_tinted;
        state.blur_percent = blur_percent;
        state.set_motion_config(active_cfg);
        state.set_reduce_motion(active_rm);
        state.set_reduce_transparency(active_rt);
        state.set_option_alt_held(active_alt);
        state.set_shadow_margin_dip(shadow_margin);
        state.set_submenu_side(submenu_side);
        if animate_entrance {
            state.open(content);
        } else {
            state.switch_content(content);
        }
    };
    if let Some(state) = state {
        apply_common(state);
    } else {
        runtime.popover_handle.update(move |state, _| {
            apply_common(state);
        });
    }
}

/// Bottom edge of a tray icon inside the open tray card, relative to the top of its monitor.
fn tray_icon_bottom_dip(
    runtime: &ShellRuntime,
    tray_id: &str,
    monitor_ctx: Option<PopoverMonitorContext>,
) -> Option<f32> {
    let rect = runtime
        .tray_screen_rects
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .items
        .get(tray_id)
        .copied()?;
    let layout = monitor_ctx.map_or_else(|| runtime.current_layout(), |ctx| ctx.dock_layout);
    let bottom = (rect.bottom - layout.menubar_pos_px.1) as f32 / (layout.scale as f32).max(0.5);
    (bottom > MENUBAR_HEIGHT_DIP && bottom < shell_ui::tokens::BAR_WINDOW_HEIGHT_DIP).then_some(bottom)
}

fn sync_menubar_active_trigger(
    runtime: &ShellRuntime,
    monitor_ctx: Option<PopoverMonitorContext>,
    menubar_trigger: Option<MenuBarTriggerKind>,
) {
    let active_mon_id = monitor_ctx
        .map(|c| c.monitor_id)
        .unwrap_or_else(|| runtime.primary_monitor_id());
    runtime.broadcast_to_all_menubars_if(move |state| {
        let desired = if state.monitor_id == active_mon_id
            || (active_mon_id == 0 && state.monitor_id == 0)
        {
            menubar_trigger
        } else {
            None
        };
        let collapsed = menubar_trigger.is_some() && state.collapse_tray_card();
        if state.active_trigger != desired {
            state.active_trigger = desired;
            true
        } else {
            collapsed
        }
    });
}

fn resolve_present_monitor_context(
    hwnd: isize,
    dpi_scale: &mut f32,
    pending: &PendingPopoverShow,
    runtime: &ShellRuntime,
) -> (MonitorBoundsPx, f32, ShellWindowLayout, isize, isize, isize) {
    if let Some(ctx) = pending.monitor_ctx {
        let target_scale = ctx.dpi_scale();
        let current_scale = get_hwnd_dpi_scale(hwnd).max(0.5);
        if (current_scale - target_scale).abs() > 1e-3 {
            let _ = sync_window_dpi_scale(hwnd, ctx.monitor.dpi);
        }
        *dpi_scale = target_scale;
        let mb_hwnd = if ctx.trigger_owner_hwnd != 0 && !pending.source.is_dock_popover() {
            ctx.trigger_owner_hwnd
        } else {
            runtime.menubar_hwnd_for_monitor(ctx.monitor_id)
        };
        (
            ctx.monitor_bounds_px(),
            target_scale,
            ctx.dock_layout,
            ctx.trigger_dock_hwnd,
            mb_hwnd,
            ctx.monitor_id,
        )
    } else {
        let cur_scale = get_hwnd_dpi_scale(hwnd).max(0.5);
        *dpi_scale = cur_scale;
        let default_layout = if pending.source.is_dock_popover() {
            runtime.current_dock_layout()
        } else {
            runtime.current_layout()
        };
        (
            get_primary_monitor_bounds_px(),
            cur_scale,
            default_layout,
            runtime.dock_hwnd(),
            runtime.menubar_hwnd(),
            runtime.primary_monitor_id(),
        )
    }
}

fn sync_control_center_slider_cache(
    ctrl: &PopoverController,
    source: &ActivePopoverSource,
    runtime: &ShellRuntime,
) {
    if matches!(
        source,
        ActivePopoverSource::MenuBar(MenuBarTriggerKind::ControlCenter)
    ) {
        *ctrl
            .slider_rect_win_dip
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
        let slider_cache = Arc::clone(&ctrl.slider_rect_win_dip);
        runtime.popover_handle.update(move |st, _| {
            if let Some(r) = st.volume_slider_rect_in_window_dip() {
                *slider_cache.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            }
        });
        if let Some(ref sub_arc) = ctrl.surface_subclass
            && let Ok(sub) = sub_arc.lock()
        {
            let _ = sub.post_state_updated();
        }
    } else {
        *ctrl
            .slider_rect_win_dip
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;
    }
}

impl PopoverController {
    /// Opens or toggles a popover anchored at `anchor` with `content` strictly on pointer-down
    /// (`WM_LBUTTONDOWN` for MenuBar triggers) or context menu trigger.
    ///
    /// If `source` matches the currently open `active_source` (and was not just switched via
    /// Hover-to-Switch within the click grace window), closes the popover (Toggle Off) and marks
    /// `consumed_toggle = true` for that press cycle (never reopening on `WM_LBUTTONUP`).
    #[allow(dead_code)]
    pub fn open_or_toggle(
        &mut self,
        source: ActivePopoverSource,
        anchor: PopoverAnchor,
        content: PopoverContent,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        self.open_or_toggle_on_monitor(source, anchor, None, content, runtime, self_arc);
    }

    /// Monitor-aware variant of [`Self::open_or_toggle`] anchoring Dock popovers onto a specific
    /// monitor's bounds and DPI scale (supporting mixed-DPI multi-monitor secondary Docks).
    pub fn open_or_toggle_on_monitor(
        &mut self,
        source: ActivePopoverSource,
        anchor: PopoverAnchor,
        monitor_ctx: Option<PopoverMonitorContext>,
        content: PopoverContent,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        let hover_elapsed_ms = self
            .last_hover_switch_at
            .map(|t| t.elapsed().as_millis() as u64);
        match decide_toggle_transition(self.active_source.as_ref(), &source, hover_elapsed_ms) {
            PopoverToggleDecision::KeepOpenAfterHoverSwitch => {
                self.last_hover_switch_at = None;
                self.consumed_toggle = false;
            }
            PopoverToggleDecision::ToggleOff => {
                self.close(runtime);
                self.consumed_toggle = true;
            }
            PopoverToggleDecision::Open => {
                self.last_hover_switch_at = None;
                self.consumed_toggle = false;
                let animate = self
                    .active_source
                    .as_ref()
                    .is_none_or(ActivePopoverSource::is_tooltip);
                self.show_content_on_monitor(
                    source,
                    anchor,
                    monitor_ctx,
                    content,
                    animate,
                    true,
                    runtime,
                    self_arc,
                );
            }
        }
    }

    /// Shows a lightweight tray tooltip bubble below a MenuBar system tray icon without overriding
    /// any open MenuBar menu, Control Center, or Dock context menu.
    #[allow(dead_code)]
    pub fn show_tray_tooltip(
        &mut self,
        tray_id: String,
        tooltip: String,
        anchor_x_dip: f32,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        self.show_tray_tooltip_on_monitor(tray_id, tooltip, anchor_x_dip, None, runtime, self_arc);
    }

    /// Monitor-aware variant of [`Self::show_tray_tooltip`].
    pub fn show_tray_tooltip_on_monitor(
        &mut self,
        tray_id: String,
        tooltip: String,
        anchor_x_dip: f32,
        monitor_ctx: Option<PopoverMonitorContext>,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        let trimmed = tooltip.trim();
        if trimmed.is_empty() {
            self.close_tooltip_only(runtime);
            return;
        }
        if let Some(ref active) = self.active_source {
            if !active.is_tooltip() {
                return;
            }
            if *active == ActivePopoverSource::TrayTooltip(tray_id.clone())
                && self.last_monitor_ctx.map(|c| c.monitor_id)
                    == monitor_ctx.map(|c| c.monitor_id)
                && self
                    .active_content
                    .as_ref()
                    .is_some_and(|c| matches!(c, PopoverContent::Tooltip(prev) if prev == trimmed))
            {
                return;
            }
        }
        let content = PopoverContent::Tooltip(trimmed.to_string());
        let (tip_w, _) = compute_popover_size_dip(&content);
        let anchor = PopoverAnchor::BelowMenuBar {
            anchor_x_dip: (anchor_x_dip - tip_w * 0.5).max(6.0),
            menubar_height_dip: tray_icon_bottom_dip(runtime, &tray_id, monitor_ctx)
                .unwrap_or(MENUBAR_HEIGHT_DIP),
        };
        if self.hwnd != 0 {
            let expected_tip_gen = self.tooltip_generation;
            let self_weak: Weak<Mutex<Self>> = Arc::downgrade(self_arc);
            let rt_ui = Arc::clone(runtime);
            let arc_ui = Arc::clone(self_arc);
            let source = ActivePopoverSource::TrayTooltip(tray_id);
            let was_visible = self.active_source.is_some();
            runtime.popover_handle.update(move |state, _| {
                let Some(ctrl_arc) = self_weak.upgrade() else {
                    return;
                };
                let Ok(mut ctrl) = ctrl_arc.lock() else {
                    return;
                };
                if ctrl.tooltip_generation != expected_tip_gen {
                    return;
                }
                if let Some(ref active) = ctrl.active_source
                    && !active.is_tooltip()
                {
                    return;
                }
                if was_visible && ctrl.active_source.is_none() {
                    return;
                }
                let animate = ctrl.active_source.is_none();
                ctrl.show_content_with_state(
                    Some(state),
                    source,
                    anchor,
                    monitor_ctx,
                    content,
                    animate,
                    false,
                    &rt_ui,
                    &arc_ui,
                );
            });
            return;
        }

        let animate = self.active_source.is_none();
        self.show_content_on_monitor(
            ActivePopoverSource::TrayTooltip(tray_id),
            anchor,
            monitor_ctx,
            content,
            animate,
            false,
            runtime,
            self_arc,
        );
    }

    /// Transitions the currently open popover in-place to the About This PC card.
    pub fn switch_to_about_pc(
        &mut self,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        let anchor = self.last_anchor.unwrap_or(PopoverAnchor::BelowMenuBar {
            anchor_x_dip: 8.0,
            menubar_height_dip: MENUBAR_HEIGHT_DIP,
        });
        let content = PopoverContent::AboutPc(build_about_pc_state(runtime.locale(), runtime));
        self.show_content(
            ActivePopoverSource::AboutPc,
            anchor,
            content,
            true,
            true,
            runtime,
            self_arc,
        );
    }

    #[allow(clippy::too_many_arguments)]
    fn show_content(
        &mut self,
        source: ActivePopoverSource,
        anchor: PopoverAnchor,
        content: PopoverContent,
        animate_entrance: bool,
        needs_dismiss_guard: bool,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        self.show_content_on_monitor(
            source,
            anchor,
            None,
            content,
            animate_entrance,
            needs_dismiss_guard,
            runtime,
            self_arc,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn show_content_on_monitor(
        &mut self,
        source: ActivePopoverSource,
        anchor: PopoverAnchor,
        monitor_ctx: Option<PopoverMonitorContext>,
        content: PopoverContent,
        animate_entrance: bool,
        needs_dismiss_guard: bool,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        self.show_content_with_state(
            None,
            source,
            anchor,
            monitor_ctx,
            content,
            animate_entrance,
            needs_dismiss_guard,
            runtime,
            self_arc,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn show_content_with_state(
        &mut self,
        state: Option<&mut shell_ui::PopoverState>,
        source: ActivePopoverSource,
        anchor: PopoverAnchor,
        monitor_ctx: Option<PopoverMonitorContext>,
        content: PopoverContent,
        animate_entrance: bool,
        needs_dismiss_guard: bool,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        let _stage = enter_ui_stage(UiStage::PopoverShow);
        self.deferred_release_at = None;
        runtime.set_tooltip_release_delay(None);
        self.consumed_toggle = false;
        self.last_outside_menubar_dismiss = None;

        // When Hover-to-Switch or in-place resize updates an already-open popover with an active
        // dismiss guard, reuse that guard in-place via `update_target` without tearing down and
        // respawning the low-level mouse/keyboard hook thread.
        let reuse_guard = needs_dismiss_guard
            && self.hwnd != 0
            && self
                .dismiss_guard
                .as_ref()
                .is_some_and(|g| !g.is_dismissed());
        if !reuse_guard {
            self.dismiss_guard = None;
            self.dismiss_generation = self.dismiss_generation.wrapping_add(1);
        }
        let expected_gen = self.dismiss_generation;

        let size_dip = compute_popover_size_dip(&content);
        let corner_radius_dip = popover_corner_radius_dip(&content);
        let menubar_trigger = source.menubar_trigger_kind();
        let is_dock_popover = source.is_dock_popover();

        let active_alt = is_alt_key_down();
        runtime.set_option_alt_held(active_alt);
        let shadow_margin = self.shadow_margin(&content);
        let (pre_monitor, pre_scale) = monitor_ctx
            .map(|c| (c.monitor_bounds_px(), c.dpi_scale()))
            .unwrap_or_else(|| {
                if self.hwnd == 0 && !self.release_on_close {
                    let ctx = PopoverMonitorContext::primary(runtime);
                    (ctx.monitor_bounds_px(), ctx.dpi_scale())
                } else {
                    (
                        get_primary_monitor_bounds_px(),
                        (runtime.current_layout().scale as f32).max(0.5),
                    )
                }
            });
        let parent_card_rect_px = compute_popover_rect_px(anchor, size_dip, pre_monitor, pre_scale);
        let submenu_side =
            compute_submenu_side_for_content(&content, pre_monitor, parent_card_rect_px, pre_scale);
        let cached_content = content.clone();
        // A popover that is already open covers the area, so its replacement keeps the old value.
        if self.active_source.as_ref().is_none_or(ActivePopoverSource::is_tooltip) {
            self.backdrop_luma = screen_luma(runtime, parent_card_rect_px).unwrap_or(0.3);
        }
        let over_dark =
            is_dock_popover && self.backdrop_luma < 0.45 && follows_backdrop_luma(runtime);
        push_popover_state_content(
            state,
            runtime,
            content,
            animate_entrance,
            shadow_margin,
            submenu_side,
            active_alt,
            over_dark,
            self.backdrop_luma,
            source.is_dock_context_menu(),
        );
        sync_menubar_active_trigger(runtime, monitor_ctx, menubar_trigger);

        let pending = PendingPopoverShow {
            source: source.clone(),
            anchor,
            monitor_ctx,
            size_dip,
            corner_radius_dip,
            needs_dismiss_guard,
            dismiss_generation: expected_gen,
        };

        let is_cc = matches!(
            source,
            ActivePopoverSource::MenuBar(MenuBarTriggerKind::ControlCenter)
        );
        let is_net_menu = matches!(
            source,
            ActivePopoverSource::MenuBar(MenuBarTriggerKind::Network)
        );
        let is_nc = matches!(
            source,
            ActivePopoverSource::MenuBar(MenuBarTriggerKind::Clock)
        );
        let is_battery = matches!(
            source,
            ActivePopoverSource::MenuBar(MenuBarTriggerKind::Battery)
        );
        let is_ime = matches!(
            source,
            ActivePopoverSource::MenuBar(MenuBarTriggerKind::Ime)
        );
        let is_window_fan = source.is_window_fan();
        if is_cc || is_nc || is_net_menu || is_battery || is_ime {
            self.hide_volume_hud_now();
        }
        self.active_source = Some(source);
        self.active_content = Some(cached_content);
        self.active_submenu_side = submenu_side;
        self.active_open_submenu = None;
        self.active_submenu_card_rect_px = None;
        self.active_parent_card_rect_px = Some(parent_card_rect_px);
        self.last_anchor = Some(anchor);
        self.last_monitor_ctx = monitor_ctx;
        runtime.set_popover_open(true, is_dock_popover);
        runtime.set_menubar_popover_open(menubar_trigger.is_some());
        runtime.set_control_center_open(is_cc);
        runtime.set_network_menu_open(is_net_menu);
        runtime.set_notification_center_open(is_nc);
        runtime.set_battery_popover_open(is_battery);
        runtime.set_ime_popover_open(is_ime);
        runtime.set_window_fan_open(is_window_fan);

        if self.hwnd == 0 {
            let card_rect_px = compute_popover_rect_px(anchor, size_dip, pre_monitor, pre_scale);
            self.active_card_rect_px = Some(card_rect_px);
            if !self.release_on_close {
                let frame_dip = [
                    card_rect_px.left as f32 / pre_scale,
                    card_rect_px.top as f32 / pre_scale,
                    size_dip.0.max(1.0),
                    size_dip.1.max(1.0),
                ];
                runtime.popover_handle.update(move |_, tx| {
                    tx.instant();
                    tx.set_window_frame(frame_dip);
                });
                runtime.popover_handle.show();
                return;
            }
            let (outer_rect_px, _) = expand_card_rect_with_shadow_margin_px(
                card_rect_px,
                shadow_margin,
                pre_scale,
            );
            self.pending_show = Some(pending);
            runtime
                .popover_handle
                .set_position((outer_rect_px.left, outer_rect_px.top));
            runtime.popover_handle.show();
            return;
        }

        // Route show through `AppHandle` to cancel any pending queued `Hide` before revealing.
        runtime.popover_handle.show();
        self.present_on_live_hwnd(pending, false, runtime, self_arc);
    }

    pub(super) fn present_on_live_hwnd(
        &mut self,
        pending: PendingPopoverShow,
        defer_mist_reveal: bool,
        runtime: &Arc<ShellRuntime>,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        if self.hwnd == 0 {
            return;
        }

        let expected_gen = pending.dismiss_generation;
        let (
            monitor,
            scale,
            dismiss_layout,
            trigger_dock_hwnd,
            trigger_menubar_hwnd,
            trigger_monitor_id,
        ) = resolve_present_monitor_context(self.hwnd, &mut self.dpi_scale, &pending, runtime);
        let card_rect_px =
            compute_popover_rect_px(pending.anchor, pending.size_dip, monitor, scale);
        let (outer_rect_px, inner_card_client_rect_px) =
            expand_card_rect_with_shadow_margin_px(card_rect_px, self.active_shadow_margin(), scale);
        self.active_card_rect_px = Some(card_rect_px);
        self.active_parent_card_rect_px = Some(card_rect_px);
        self.active_submenu_card_rect_px = None;
        self.active_open_submenu = None;

        if let Some(ref sub_arc) = self.surface_subclass
            && let Ok(sub) = sub_arc.lock()
        {
            sub.set_interactive_client_rect(Some(inner_card_client_rect_px));
        }

        let trigger_owner_hwnd = if pending.source.is_dock_popover() {
            trigger_dock_hwnd
        } else {
            trigger_menubar_hwnd
        };
        // Pass `popover_hwnd = 0` so `PopoverDismissTarget` resolves against `card_rect_px`
        // rather than the expanded 20 DIP shadow-margin window rect.
        let dismiss_target = build_popover_dismiss_target(
            0,
            card_rect_px,
            &pending.source,
            pending.anchor,
            trigger_owner_hwnd,
            trigger_monitor_id,
            dismiss_layout,
            scale,
        );
        self.active_dismiss_target = Some(dismiss_target.clone());

        let outer_w_dip = (outer_rect_px.width() as f32) / scale;
        let outer_h_dip = (outer_rect_px.height() as f32) / scale;
        let card_offset_dip = (
            (inner_card_client_rect_px.left as f32) / scale,
            (inner_card_client_rect_px.top as f32) / scale,
        );

        let _ = sync_window_click_through_ex_style(self.hwnd, pending.source.is_tooltip());
        if let Some(wh) = &self.window_handle {
            wh.resize_instant((outer_w_dip, outer_h_dip));
            wh.set_position((outer_rect_px.left, outer_rect_px.top));
        }
        log_info(format!(
            "popover show gen={expected_gen} source={:?} card_rect=({}, {}, {}, {}) outer_rect=({}, {}, {}, {}) card_dip=({:.1}, {:.1}) scale={}",
            pending.source,
            card_rect_px.left,
            card_rect_px.top,
            card_rect_px.right,
            card_rect_px.bottom,
            outer_rect_px.left,
            outer_rect_px.top,
            outer_rect_px.right,
            outer_rect_px.bottom,
            pending.size_dip.0,
            pending.size_dip.1,
            self.dpi_scale
        ));
        let wants_keyboard_focus = matches!(
            pending.source,
            ActivePopoverSource::WidgetGallery | ActivePopoverSource::WidgetSettings(_)
        );
        if !wants_keyboard_focus {
            self.set_keyboard_focusable(false);
        }
        let reduce_transparency = runtime.effective_reduce_transparency();
        let is_floating_panel = self.is_window_fan_open()
            || self
                .active_content
                .as_ref()
                .and_then(shell_ui::popover::floating_panel_regions)
                .is_some();
        let mut hidden_backdrop = None;
        let active_backdrop = if is_floating_panel || reduce_transparency {
            if let Some(bd) = self.backdrop.as_mut() {
                let _ = bd.hide();
            }
            &mut hidden_backdrop
        } else {
            &mut self.backdrop
        };
        if let Err(err) = show_popover_window_with_margin(
            self.hwnd,
            active_backdrop,
            outer_rect_px,
            card_offset_dip,
            pending.size_dip,
            pending.corner_radius_dip,
            self.dpi_scale,
        ) {
            eprintln!("[shell-app] show_popover_window_with_margin failed: {err}");
            self.close_inner(runtime, false, true);
            return;
        }
        if is_floating_panel {
            let _ = self.sync_floating_backdrop_with_mist_defer(
                reduce_transparency,
                Some(runtime),
                defer_mist_reveal,
            );
        } else {
            self.sync_standard_popover_glass_capture(
                runtime,
                outer_rect_px,
                [
                    card_rect_px.left,
                    card_rect_px.top,
                    card_rect_px.right,
                    card_rect_px.bottom,
                ],
                reduce_transparency,
            );
        }

        if wants_keyboard_focus {
            self.set_keyboard_focusable(true);
        }

        sync_control_center_slider_cache(self, &pending.source, runtime);
        self.install_or_update_dismiss_guard(
            pending.needs_dismiss_guard,
            dismiss_target,
            expected_gen,
            runtime,
            self_arc,
        );
    }

    pub(super) fn stop_glass_capture(&mut self, runtime: Option<&ShellRuntime>) {
        self.mist = None;
        self.pending_mist_reveal = false;
        if let Some(rt) = runtime {
            rt.set_center_mist_hwnd(0);
        }
        if let Some(slot) = &self.lens_backdrop_tint {
            slot.set([0.0; 4]);
        }
        if let Some(capture) = &mut self.capture {
            capture.stop();
        }
    }

    pub(super) fn sync_floating_backdrop(
        &mut self,
        reduce_transparency: bool,
        runtime: Option<&ShellRuntime>,
    ) -> bool {
        self.sync_floating_backdrop_with_mist_defer(reduce_transparency, runtime, false)
    }

    pub(super) fn sync_floating_backdrop_with_mist_defer(
        &mut self,
        reduce_transparency: bool,
        runtime: Option<&ShellRuntime>,
        defer_mist_reveal: bool,
    ) -> bool {
        if self.is_window_fan_open() {
            self.stop_glass_capture(runtime);
            if let Some(backdrop) = &mut self.backdrop {
                let _ = backdrop.hide();
            }
            return true;
        }
        let regions = self.active_content.as_ref().and_then(shell_ui::popover::floating_panel_regions);
        // The footer still uses the Dock lens when notification cards are frosted.
        let liquid = !reduce_transparency && regions.is_some();
        if !liquid || self.active_card_rect_px.is_none() {
            self.stop_glass_capture(runtime);
        }
        let mist = liquid && self.active_content.as_ref().is_some_and(shell_ui::popover::has_center_mist);
        if !mist {
            self.mist = None;
            self.pending_mist_reveal = false;
            if let Some(rt) = runtime {
                rt.set_center_mist_hwnd(0);
            }
        }
        let Some(regions) = regions else {
            return false;
        };
        let Some(card) = self.active_card_rect_px else { return true };
        let scale = self.dpi_scale.max(0.5);
        let margin = self.active_shadow_margin();
        let (outer, inner) = expand_card_rect_with_shadow_margin_px(card, margin, scale);
        let offset = (inner.left as f32 / scale, inner.top as f32 / scale);
        let mut mist_active = false;
        if let Some(slot) = &self.lens_backdrop_tint {
            slot.set([0.0; 4]);
        }
        if mist {
            let monitor = self.last_monitor_ctx.map(|ctx| ctx.monitor_bounds_px())
                .unwrap_or_else(get_primary_monitor_bounds_px);
            if let Err(error) = self.sync_center_mist(monitor, card, runtime, defer_mist_reveal) {
                self.mist = None;
                self.pending_mist_reveal = false;
                if let Some(rt) = runtime {
                    rt.set_center_mist_hwnd(0);
                }
                eprintln!("[shell-app] desktop mist: {error}");
            } else {
                if let Some(backdrop) = &mut self.backdrop {
                    let _ = backdrop.hide();
                }
                mist_active = true;
            }
        }
        // With a tint the lens keeps the flat part clear for the mist and refracts at the edge.
        if mist_active
            && let Some(slot) = &self.lens_backdrop_tint
            && let Some(mist) = &self.mist
        {
            slot.set(mist.tint_rgba());
        }
        if liquid && let Some(capture) = &mut self.capture {
            // Include the transparent shadow margin so the WGC crop and Rune viewport
            // share physical pixel coordinates, while passing the tight card rect as the
            // Z-order lens probe so real windows/wallpaper behind the card refract cleanly
            // without setting `WDA_EXCLUDEFROMCAPTURE` when screenshots are allowed.
            capture.sync_with_lens(
                self.hwnd,
                (outer.left, outer.top),
                (outer.width(), outer.height()),
                Some([card.left, card.top, card.right, card.bottom]),
                true,
                self.allow_screenshots,
            );
        }
        if !mist_active
            && let Some(backdrop) = &mut self.backdrop
            && let Err(error) = backdrop.sync_panel_regions(&regions, offset, scale, reduce_transparency)
        {
            let _ = backdrop.hide();
            eprintln!("[shell-app] panel regions: {error}");
        }
        true
    }

    pub(super) fn sync_standard_popover_glass_capture(
        &mut self,
        runtime: &ShellRuntime,
        outer_rect_px: RectPx,
        lens_rect_px: [i32; 4],
        reduce_transparency: bool,
    ) {
        let (frosted, blur_percent) = {
            let store = runtime
                .settings_store
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let p = &store.settings().preferences;
            (p.frosted, p.blur)
        };
        // Top-bar menus and tooltips lie on a stronger blur; only tooltips go without the lens.
        let is_tooltip = matches!(self.active_content, Some(PopoverContent::Tooltip(_)));
        let blurred = self.active_content.as_ref().is_some_and(|content| {
            shell_ui::popover::is_large_menu(content) || matches!(content, PopoverContent::Tooltip(_))
        });
        if let Some(bd) = self.backdrop.as_mut() {
            let sigma = if blurred {
                30.0
            } else {
                shell_ui::surface_material::frost_radius_for_blur(blur_percent) * 0.5
            };
            let _ = bd.set_blur_sigma(sigma);
        }
        if let Some(slot) = &self.lens_backdrop_tint {
            slot.set([0.0; 4]);
        }
        self.mist = None;
        self.pending_mist_reveal = false;
        runtime.set_center_mist_hwnd(0);
        let force_frosted = self
            .active_source
            .as_ref()
            .is_some_and(ActivePopoverSource::is_dock_context_menu);
        let effective_frosted = frosted || force_frosted;
        let want_liquid = !reduce_transparency
            && !effective_frosted
            && !is_tooltip
            && self.hwnd != 0
            && !self.is_window_fan_open();
        if want_liquid && let Some(capture) = &mut self.capture {
            capture.sync_with_lens(
                self.hwnd,
                (outer_rect_px.left, outer_rect_px.top),
                (outer_rect_px.width(), outer_rect_px.height()),
                Some(lens_rect_px),
                true,
                self.allow_screenshots,
            );
        } else if let Some(capture) = &mut self.capture {
            capture.stop();
        }
    }

    /// Synchronizes an open Popover window's `HostBackdropController` and Liquid Glass capture
    /// immediately when OS `Reduce Transparency` or global surface style toggles.
    pub fn sync_reduce_transparency_backdrop(
        &mut self,
        reduce_transparency: bool,
        runtime: &ShellRuntime,
    ) {
        if self.hwnd == 0 || self.active_source.is_none() {
            return;
        }
        if self.sync_floating_backdrop(reduce_transparency, Some(runtime)) {
            return;
        }
        if self.active_open_submenu.is_some() {
            self.sync_submenu_geometry(self.active_open_submenu, runtime);
            return;
        }
        if reduce_transparency {
            self.stop_glass_capture(Some(runtime));
            if let Some(bd) = self.backdrop.as_mut() {
                let _ = bd.hide();
            }
            return;
        }
        let (Some(card_rect_px), Some(content)) =
            (self.active_card_rect_px, self.active_content.as_ref())
        else {
            return;
        };
        let scale = self.dpi_scale.max(0.5);
        let shadow_margin = self.shadow_margin(content);
        let (outer_rect_px, inner_card_client) =
            expand_card_rect_with_shadow_margin_px(card_rect_px, shadow_margin, scale);
        let card_offset_dip = (
            inner_card_client.left as f32 / scale,
            inner_card_client.top as f32 / scale,
        );
        let size_dip = compute_popover_size_dip(content);
        let radius_dip = popover_corner_radius_dip(content);
        let _ = show_popover_window_with_margin(
            self.hwnd,
            &mut self.backdrop,
            outer_rect_px,
            card_offset_dip,
            size_dip,
            radius_dip,
            scale,
        );
        self.sync_standard_popover_glass_capture(
            runtime,
            outer_rect_px,
            [
                card_rect_px.left,
                card_rect_px.top,
                card_rect_px.right,
                card_rect_px.bottom,
            ],
            reduce_transparency,
        );
    }
}
