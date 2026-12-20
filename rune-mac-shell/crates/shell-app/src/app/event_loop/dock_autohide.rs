//! Singleton Dock fullscreen suspension, dual-channel bottom-edge peek, smart auto-hide /
//! maximized SmartDodge state machine, and click-through synchronization.

use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use shell_compositor::{MonitorBoundsPx, sync_window_click_through_ex_style};
use shell_ui::{MotionConfig, compute_dock_pill_bounds_for_layout_with_metrics};
use shell_win32::interaction::{CoveredSeamRecallConfig, EdgeSummonSeamInput};
use shell_win32::{
    EdgeSummonConfig, EdgeSummonGate, EdgeSummonInput, EdgeSummonScenario, FullscreenOverlayPeek,
    FullscreenOverlayPeekInput, FullscreenTransitionEvent, FullscreenTransitionMachine,
    HOME_INDICATOR_DOCK_HIDE_DELAY_MS, HOME_INDICATOR_KEEP_OPEN_MARGIN_DIP, MonitorTopology,
    ScreenRectPx, SubOverlayHoldLock,
    compute_expanded_dock_keep_open_rect_px_with_margin, is_native_popup_menu_open,
};

use crate::apps_launcher::AppsLauncherController;
use crate::layout::ShellWindowLayout;
use crate::popovers::PopoverController;
use crate::state::{DockAutoHideInput, DockAutoHideMachine, ShellRuntime};
use crate::watchdog::{UiStage, enter_ui_stage};

use super::super::dock_compositor::{DOCK_VSYNC_ENTER_HINT, DockCompositorState};

pub(super) struct DockAutohideState {
    pub(super) machine: DockAutoHideMachine,
    pub(super) fs_machine: FullscreenTransitionMachine,
    pub(super) fs_peek: FullscreenOverlayPeek,
    pub(super) fs_peeking: bool,
    pub(super) same_mon_edge_gate: EdgeSummonGate,
    pub(super) sub_overlay_hold: SubOverlayHoldLock,
    pub(super) was_cursor_hitting_dock: bool,
    next_visibility_check_ms: u64,
    pub(super) pointer_monitor: Option<(isize, u64)>,
}

impl DockAutohideState {
    pub(super) fn new() -> Self {
        Self {
            machine: DockAutoHideMachine::new(),
            fs_machine: FullscreenTransitionMachine::new(),
            fs_peek: FullscreenOverlayPeek::new(),
            fs_peeking: false,
            same_mon_edge_gate: EdgeSummonGate::new(),
            sub_overlay_hold: SubOverlayHoldLock::new(),
            was_cursor_hitting_dock: false,
            next_visibility_check_ms: 0,
            pointer_monitor: None,
        }
    }
}

pub(super) struct DockAutohideTickCtx<'a> {
    pub(super) now_ms: u64,
    pub(super) app_count: usize,
    pub(super) cursor_opt: Option<(i32, i32)>,
    pub(super) raw_mouse_dy_px: i32,
    pub(super) raw_mouse_is_absolute: bool,
    pub(super) mouse_button_down: bool,
    pub(super) window_movesize_active: bool,
    pub(super) dock_horiz_speed_dip_per_sec: f32,
    pub(super) dock_vert_speed_dip_per_sec: f32,
    pub(super) user_auto_hide: bool,
    pub(super) protected_game: bool,
    pub(super) cached_dock_fs: bool,
    pub(super) cached_should_dodge: bool,
    pub(super) is_migrating: bool,
    pub(super) motion_cfg: &'a MotionConfig,
    pub(super) topology: &'a MonitorTopology,
    pub(super) runtime: &'a Arc<ShellRuntime>,
    pub(super) dock_compositor: &'a Arc<Mutex<DockCompositorState>>,
    pub(super) popovers: &'a Arc<Mutex<PopoverController>>,
    pub(super) apps_launcher: &'a Arc<Mutex<AppsLauncherController>>,
}

pub(super) struct DockAutohideTickResult {
    pub(super) active_motion: bool,
    pub(super) dock_drag_active: bool,
    pub(super) dock_hold_visible: bool,
    pub(super) dock_layout: ShellWindowLayout,
    pub(super) dock_scale: f32,
}

struct DockEdgeProbe {
    edge: shell_win32::DockEdge,
    dock_monitor: MonitorBoundsPx,
    dock_scale: f32,
    expanded_keep_open: ScreenRectPx,
    exposed_dock_bottom: bool,
    in_covered_dock_seam: bool,
    dock_popover_open: bool,
    dock_drag_active: bool,
    dock_hold_visible: bool,
    edge_cfg: EdgeSummonConfig,
    seam_recall_cfg: CoveredSeamRecallConfig,
}

pub(super) fn tick_dock_fullscreen_and_autohide(
    state: &mut DockAutohideState,
    ctx: &DockAutohideTickCtx<'_>,
) -> DockAutohideTickResult {
    let dock_layout = ctx.runtime.current_dock_layout();
    let dock_monitor = dock_layout.monitor_bounds_px();
    let dock_scale = (dock_layout.scale as f32).max(0.5);
    let dock_metrics = dock_layout.dock_scale_metrics();
    let resting_pill = compute_dock_pill_bounds_for_layout_with_metrics(
        dock_layout.dock_axis_size().0,
        dock_layout.dock_axis_size().1,
        ctx.app_count,
        &dock_layout.dock_layout_config,
        &dock_metrics,
    );
    let anim_x_span = ctx.runtime.dock_anim_x_span_dip(resting_pill);
    let expanded_keep_open = compute_expanded_dock_keep_open_rect_px_with_margin(
        dock_layout.dock_pos_px,
        dock_monitor.bottom,
        (
            resting_pill.x,
            resting_pill.y,
            resting_pill.width,
            resting_pill.height,
        ),
        anim_x_span,
        dock_scale,
        HOME_INDICATOR_KEEP_OPEN_MARGIN_DIP,
    );

    let side = dock_layout.dock_edge != shell_win32::DockEdge::Bottom;
    let expanded_keep_open = if side {
        let reach = ((resting_pill.height + 54.0) * dock_scale) as i32;
        let left = if dock_layout.dock_edge == shell_win32::DockEdge::Left {
            dock_monitor.left
        } else {
            dock_monitor.right - reach
        };
        ScreenRectPx {
            left, right: left + reach,
            top: dock_layout.dock_pos_px.1 + ((anim_x_span.0 - 20.0) * dock_scale) as i32,
            bottom: dock_layout.dock_pos_px.1 + ((anim_x_span.1 + 20.0) * dock_scale) as i32,
        }
    } else { expanded_keep_open };
    let dock_popover_open = ctx.runtime.is_dock_popover_open();
    let dock_drag_active = ctx.runtime.is_dock_drag_active();
    let apps_launcher_open = ctx.apps_launcher.try_lock().is_ok_and(|a| a.is_open());
    let hold_probe_needed = !ctx.runtime.dock_currently_hidden.load(Ordering::Acquire)
        || state.sub_overlay_hold.is_holding()
        || dock_popover_open
        || apps_launcher_open;
    let native_or_tray_open = hold_probe_needed && is_native_popup_menu_open();
    let dock_hold_visible = state.sub_overlay_hold.update(
        ctx.now_ms,
        dock_popover_open || apps_launcher_open || native_or_tray_open,
        u64::from(ctx.motion_cfg.tunables.dock_sub_overlay_hold_grace_ms),
    );
    let active_dock_hmon = ctx.runtime.active_dock_monitor();
    let exposed_dock_bottom = side || ctx.cursor_opt.is_some_and(|(cx, _)| {
        active_dock_hmon == 0 || ctx.topology.is_exposed_bottom_edge(active_dock_hmon, cx)
    });
    let in_covered_dock_seam = ctx.cursor_opt.is_some_and(|pt| {
        active_dock_hmon != 0
            && !exposed_dock_bottom
            && ctx
                .topology
                .is_cursor_in_monitor_covered_seam(active_dock_hmon, pt)
    });

    let probe = DockEdgeProbe {
        edge: dock_layout.dock_edge,
        dock_monitor,
        dock_scale,
        expanded_keep_open,
        exposed_dock_bottom,
        in_covered_dock_seam,
        dock_popover_open,
        dock_drag_active,
        dock_hold_visible,
        edge_cfg: build_edge_summon_config(ctx.motion_cfg),
        seam_recall_cfg: CoveredSeamRecallConfig::default(),
    };

    let mut active_motion = false;
    if ctx.is_migrating || ctx.cached_dock_fs || state.fs_machine.target_fullscreen() {
        shell_win32::taskbar_menu::sync_taskbar_strip(None, 0);
    }
    if !ctx.is_migrating {
        for event in state.fs_machine.update(ctx.now_ms, ctx.cached_dock_fs) {
            handle_dock_fs_transition_event(state, event, ctx);
        }
        if ctx.cached_dock_fs || state.fs_machine.target_fullscreen() {
            active_motion = tick_dock_fullscreen_peek(state, ctx, &probe);
        } else {
            active_motion = tick_dock_normal_autohide(state, ctx, &probe);
        }
    }

    if !ctx.is_migrating && !state.fs_machine.is_transitioning()
        && !ctx.runtime.dock_currently_hidden.load(Ordering::Acquire)
        && ctx.now_ms >= state.next_visibility_check_ms
    {
        state.next_visibility_check_ms = ctx.now_ms.saturating_add(1_000);
        recover_missing_dock(ctx);
    }

    DockAutohideTickResult {
        active_motion,
        dock_drag_active,
        dock_hold_visible,
        dock_layout,
        dock_scale,
    }
}

// A failed OS show or external hide can leave the logical Dock visible indefinitely.
// Revalidate on the UI thread so a queued recovery never overrides a later hide.
fn recover_missing_dock(ctx: &DockAutohideTickCtx<'_>) {
    use super::screenshot_yield::{is_hwnd_visible, is_internal_shot_active};
    let hwnd = ctx.runtime.dock_hwnd();
    if hwnd == 0 || is_hwnd_visible(hwnd) || is_internal_shot_active() || ctx.protected_game {
        return;
    }
    let runtime = Arc::clone(ctx.runtime);
    let compositor = Arc::clone(ctx.dock_compositor);
    ctx.runtime.dock_handle.update_if(move |dock, _| {
        if runtime.dock_hwnd() != hwnd || runtime.dock_currently_hidden.load(Ordering::Acquire)
            || runtime.is_screenshot_yield_active() || is_internal_shot_active()
            || is_hwnd_visible(hwnd)
        {
            return false;
        }
        let Ok(mut comp) = compositor.lock() else { return false };
        comp.set_fullscreen_hidden(false, false, dock.current_resting_bounds());
        dock.snap_auto_hidden(false);
        true
    });
}

fn build_edge_summon_config(motion_cfg: &MotionConfig) -> EdgeSummonConfig {
    EdgeSummonConfig {
        max_horizontal_sweep_dip_per_sec: 500.0,
        autohide_overpush_dip: motion_cfg.tunables.dock_autohide_overpush_dip,
        autohide_touch_ms: u64::from(motion_cfg.tunables.dock_autohide_touch_ms),
        autohide_static_dwell_ms: u64::from(motion_cfg.tunables.dock_autohide_static_dwell_ms),
        cross_monitor_overpush_dip: motion_cfg.tunables.dock_monitor_overpush_dip,
        cross_monitor_overpush_max_ms: 80,
        cross_monitor_static_dwell_ms: u64::from(motion_cfg.tunables.dock_monitor_summon_dwell_ms),
        fullscreen_overpush_dip: motion_cfg.tunables.dock_fullscreen_overpush_dip,
        fullscreen_static_dwell_ms: u64::from(motion_cfg.measured.dock_fullscreen_peek_delay_ms),
    }
}

fn handle_dock_fs_transition_event(
    state: &mut DockAutohideState,
    event: FullscreenTransitionEvent,
    ctx: &DockAutohideTickCtx<'_>,
) {
    match event {
        FullscreenTransitionEvent::BeginHide => {
            ctx.runtime.fullscreen_active.store(true, Ordering::Release);
            state.fs_peek.reset();
            state.fs_peeking = false;
            state.machine.reset_peek();
            ctx.runtime.dock_peek_active.store(false, Ordering::Release);
            let pop_fs = Arc::clone(ctx.popovers);
            let rt_fs = Arc::clone(ctx.runtime);
            ctx.runtime.popover_handle.update(move |pop_state, _| {
                if rt_fs.is_dock_popover_open()
                    && let Ok(mut pop) = pop_fs.lock()
                {
                    pop.close_with_state(pop_state, &rt_fs);
                }
            });
            ctx.runtime
                .dock_currently_hidden
                .store(true, Ordering::Release);
            ctx.runtime.set_dock_drag_active(false);
            ctx.runtime.set_dock_drag_click_suppressed(false);
            let dock_comp_ui = Arc::clone(ctx.dock_compositor);
            ctx.runtime.dock_handle.update(move |dock_state, _| {
                let _stage = enter_ui_stage(UiStage::WindowLifecycle);
                dock_state.cancel_drag();
                dock_state.set_auto_hidden(true);
                if let Ok(mut comp) = dock_comp_ui.lock() {
                    comp.set_auto_hidden(true);
                }
            });
        }
        FullscreenTransitionEvent::FinishHide => {
            ctx.runtime.set_dock_hide_progress(1.0);
            ctx.runtime.set_dock_drag_active(false);
            ctx.runtime.set_dock_drag_click_suppressed(false);
            let dock_comp_ui = Arc::clone(ctx.dock_compositor);
            ctx.runtime.dock_handle.update(move |dock_state, _| {
                let _stage = enter_ui_stage(UiStage::WindowLifecycle);
                dock_state.cancel_drag();
                dock_state.snap_auto_hidden(true);
                let resting = dock_state.current_resting_bounds();
                if let Ok(mut comp) = dock_comp_ui.lock() {
                    comp.set_fullscreen_hidden(true, true, resting);
                }
            });
        }
        FullscreenTransitionEvent::BeginShow => {
            ctx.runtime
                .fullscreen_active
                .store(false, Ordering::Release);
            state.fs_peek.reset();
            state.fs_peeking = false;
            let dock_remain_hidden = ctx.user_auto_hide || ctx.cached_should_dodge;
            ctx.runtime
                .dock_currently_hidden
                .store(dock_remain_hidden, Ordering::Release);
            if !dock_remain_hidden {
                ctx.runtime.set_dock_hide_progress(0.0);
            } else {
                ctx.runtime.set_dock_hide_progress(1.0);
            }
            let dock_comp_ui = Arc::clone(ctx.dock_compositor);
            ctx.runtime.dock_handle.update(move |dock_state, _| {
                let _stage = enter_ui_stage(UiStage::WindowLifecycle);
                let resting = dock_state.current_resting_bounds();
                let mut was_os_hidden = true;
                if let Ok(mut comp) = dock_comp_ui.lock() {
                    was_os_hidden = comp.is_fullscreen_hidden();
                    comp.set_fullscreen_hidden(false, true, resting);
                }
                if dock_remain_hidden {
                    dock_state.snap_auto_hidden(true);
                } else {
                    if was_os_hidden {
                        dock_state.snap_auto_hidden(true);
                    }
                    dock_state.set_auto_hidden(false);
                    if let Ok(mut comp) = dock_comp_ui.lock() {
                        comp.set_auto_hidden(false);
                    }
                }
            });
        }
        FullscreenTransitionEvent::FinishShow => {}
    }
}

fn tick_dock_fullscreen_peek(
    state: &mut DockAutohideState,
    ctx: &DockAutohideTickCtx<'_>,
    probe: &DockEdgeProbe,
) -> bool {
    if ctx.cached_dock_fs && !state.fs_machine.is_transitioning() {
        let suppress_edge_summon = ctx.protected_game;
        let show = if suppress_edge_summon {
            // Explicit popovers and drags still hold the Dock open over a game.
            state.same_mon_edge_gate.reset();
            let explicit_hold = probe.dock_hold_visible || probe.dock_drag_active;
            if !explicit_hold {
                state.fs_peek.reset();
                false
            } else {
                state
                    .fs_peek
                    .update_with_hide_delay(
                        FullscreenOverlayPeekInput {
                            now_ms: ctx.now_ms,
                            is_fullscreen: true,
                            cursor_at_top_2dip: false,
                            cursor_in_menubar: false,
                            menubar_popover_open: false,
                            cursor_at_bottom_4dip: false,
                            cursor_in_dock: false,
                            dock_popover_open: true,
                            dock_autohide_delay_ms: 0,
                        },
                        HOME_INDICATOR_DOCK_HIDE_DELAY_MS,
                    )
                    .show_dock_overlay
            }
        } else {
            let at_bottom_4dip = ctx.cursor_opt.is_some_and(|pt| {
                if probe.edge != shell_win32::DockEdge::Bottom {
                    return probe.at_side(pt, (probe.dock_scale * 4.0).round() as i32);
                }
                crate::state::is_cursor_at_bottom_wake_edge(
                    pt,
                    probe.dock_monitor.left,
                    probe.dock_monitor.right,
                    probe.dock_monitor.bottom,
                    probe.dock_scale,
                )
            });
            let gate_res = if state.fs_peeking {
                state.same_mon_edge_gate.reset();
                None
            } else {
                Some(state.same_mon_edge_gate.update_with_seam(
                    &probe.edge_cfg,
                    &probe.seam_recall_cfg,
                    EdgeSummonSeamInput {
                        base: EdgeSummonInput {
                            now_ms: ctx.now_ms,
                            scenario: EdgeSummonScenario::FullscreenPeek,
                            at_bottom_edge: at_bottom_4dip,
                            exposed_bottom_edge: probe.exposed_dock_bottom,
                            mouse_button_down: ctx.mouse_button_down,
                            window_movesize_active: ctx.window_movesize_active,
                            horizontal_speed_dip_per_sec: ctx.dock_horiz_speed_dip_per_sec,
                            raw_mouse_dy_px: ctx.raw_mouse_dy_px,
                            raw_mouse_is_absolute: ctx.raw_mouse_is_absolute,
                            dpi_scale: probe.dock_scale,
                        },
                        in_covered_seam_band: probe.in_covered_dock_seam,
                        vertical_speed_dip_per_sec: ctx.dock_vert_speed_dip_per_sec,
                    },
                ))
            };
            let cursor_at_bottom_4dip =
                gate_res.map_or(at_bottom_4dip && probe.exposed_dock_bottom, |r| r.triggered);
            let cursor_in_dock = state.fs_peeking
                && ctx
                    .cursor_opt
                    .is_some_and(|(cx, cy)| probe.expanded_keep_open.contains_point(cx, cy));
            state
                .fs_peek
                .update_with_hide_delay(
                    FullscreenOverlayPeekInput {
                        now_ms: ctx.now_ms,
                        is_fullscreen: true,
                        cursor_at_top_2dip: false,
                        cursor_in_menubar: false,
                        menubar_popover_open: false,
                        cursor_at_bottom_4dip,
                        cursor_in_dock,
                        dock_popover_open: probe.dock_hold_visible || probe.dock_drag_active,
                        dock_autohide_delay_ms: 0,
                    },
                    HOME_INDICATOR_DOCK_HIDE_DELAY_MS,
                )
                .show_dock_overlay
        };

        if show != state.fs_peeking {
            state.fs_peeking = show;
            ctx.runtime
                .dock_currently_hidden
                .store(!show, Ordering::Release);
            ctx.runtime.dock_peek_active.store(show, Ordering::Release);
            ctx.runtime
                .set_dock_hide_progress(if show { 0.0 } else { 1.0 });
            if !show {
                ctx.runtime.set_dock_drag_active(false);
                ctx.runtime.set_dock_drag_click_suppressed(false);
            }
            let dc_ui = Arc::clone(ctx.dock_compositor);
            ctx.runtime.dock_handle.update(move |dock_state, _| {
                let resting = dock_state.current_resting_bounds();
                if show {
                    dock_state.snap_auto_hidden(true);
                    dock_state.set_auto_hidden(false);
                    if let Ok(mut comp) = dc_ui.lock() {
                        comp.set_fullscreen_hidden(false, false, resting);
                        comp.set_auto_hidden(false);
                    }
                } else {
                    dock_state.cancel_drag();
                    dock_state.snap_auto_hidden(true);
                    if let Ok(mut comp) = dc_ui.lock() {
                        comp.set_fullscreen_hidden(true, true, resting);
                    }
                }
            });
        }

        let dock_hwnd = ctx.runtime.dock_hwnd();
        if dock_hwnd != 0 {
            let hits = state.fs_peeking
                && (probe.dock_drag_active
                    || ctx.cursor_opt.is_some_and(|(cx, cy)| {
                        ctx.runtime.dock_hit_contains_screen_point(cx, cy)
                    }));
            let want_ct = !hits;
            if ctx.runtime.should_apply_dock_click_through(want_ct) {
                let _ = sync_window_click_through_ex_style(dock_hwnd, want_ct);
            }
        }
    }

    state.fs_machine.is_transitioning() || state.fs_peeking || probe.dock_drag_active
}

impl DockEdgeProbe {
    fn at_side(&self, (x, y): (i32, i32), strip: i32) -> bool {
        let mon = self.dock_monitor;
        y >= mon.top && y < mon.bottom && x >= mon.left && x < mon.right
            && match self.edge {
                shell_win32::DockEdge::Left => x < mon.left + strip,
                shell_win32::DockEdge::Right => x >= mon.right - strip,
                shell_win32::DockEdge::Bottom => false,
            }
    }
}

fn tick_dock_normal_autohide(
    state: &mut DockAutohideState,
    ctx: &DockAutohideTickCtx<'_>,
    probe: &DockEdgeProbe,
) -> bool {
    // Normal Smart Auto-Hide / Maximized SmartDodge & Dual-Channel Bottom-Edge Peek.
    let strip_2dip_px = (2.0 * probe.dock_scale).round().max(1.0) as i32;
    let at_bottom_2dip = ctx.cursor_opt.is_some_and(|(cx, cy)| {
        if probe.edge != shell_win32::DockEdge::Bottom {
            return probe.at_side((cx, cy), strip_2dip_px);
        }
        cx >= probe.dock_monitor.left
            && cx < probe.dock_monitor.right
            && cy >= probe.dock_monitor.bottom - strip_2dip_px
            && cy <= probe.dock_monitor.bottom
    });
    let cursor_at_bottom_edge = if ctx.runtime.dock_currently_hidden.load(Ordering::Acquire) {
        state
            .same_mon_edge_gate
            .update_with_seam(
                &probe.edge_cfg,
                &probe.seam_recall_cfg,
                EdgeSummonSeamInput {
                    base: EdgeSummonInput {
                        now_ms: ctx.now_ms,
                        scenario: EdgeSummonScenario::AutoHideOrDodge,
                        at_bottom_edge: at_bottom_2dip,
                        exposed_bottom_edge: probe.exposed_dock_bottom,
                        mouse_button_down: ctx.mouse_button_down,
                        window_movesize_active: ctx.window_movesize_active,
                        horizontal_speed_dip_per_sec: ctx.dock_horiz_speed_dip_per_sec,
                        raw_mouse_dy_px: ctx.raw_mouse_dy_px,
                        raw_mouse_is_absolute: ctx.raw_mouse_is_absolute,
                        dpi_scale: probe.dock_scale,
                    },
                    in_covered_seam_band: probe.in_covered_dock_seam,
                    vertical_speed_dip_per_sec: ctx.dock_vert_speed_dip_per_sec,
                },
            )
            .triggered
    } else {
        state.same_mon_edge_gate.reset();
        at_bottom_2dip && probe.exposed_dock_bottom
    };
    let cursor_in_expanded_dock = ctx
            .cursor_opt
            .is_some_and(|(cx, cy)| {
                probe.expanded_keep_open.contains_point(cx, cy)
                    || shell_win32::taskbar_menu::taskbar_strip_contains(cx, cy)
            });

    let decision = state.machine.update_with_delays(
        DockAutoHideInput {
            now_ms: ctx.now_ms,
            user_auto_hide: ctx.user_auto_hide,
            should_dodge_windows: ctx.cached_should_dodge,
            cursor_at_bottom_edge,
            cursor_in_expanded_dock,
            dock_popover_open: probe.dock_hold_visible || probe.dock_drag_active,
        },
        0,
        HOME_INDICATOR_DOCK_HIDE_DELAY_MS,
    );
    ctx.runtime
        .dock_peek_active
        .store(decision.dock_peek_active, Ordering::Release);

    let currently_hidden = ctx.runtime.dock_currently_hidden.load(Ordering::Acquire);
    if decision.should_hide != currently_hidden {
        ctx.runtime
            .dock_currently_hidden
            .store(decision.should_hide, Ordering::Release);
        let next_hidden = decision.should_hide;
        if next_hidden {
            ctx.runtime.set_dock_drag_active(false);
            ctx.runtime.set_dock_drag_click_suppressed(false);
        }
        let dock_comp_ui = Arc::clone(ctx.dock_compositor);
        ctx.runtime.dock_handle.update(move |dock_state, _| {
            let _stage = enter_ui_stage(UiStage::DockSync);
            if next_hidden {
                dock_state.cancel_drag();
            }
            dock_state.set_auto_hidden(next_hidden);
            if let Ok(mut comp) = dock_comp_ui.lock() {
                comp.set_auto_hidden(next_hidden);
            }
        });
    }

    sync_native_taskbar_strip(ctx, probe, decision.should_hide);

    sync_dock_click_through_and_hover(
        state,
        ctx.runtime,
        ctx.cursor_opt,
        decision.should_hide,
        probe.dock_drag_active,
    );

    decision.dock_peek_active
        || at_bottom_2dip
        || probe.in_covered_dock_seam
        || cursor_in_expanded_dock
        || probe.dock_hold_visible
        || probe.dock_popover_open
}

/// While an auto-hiding bottom Dock is revealed, the whole bottom edge behaves like the native
/// taskbar: right-click anywhere on it opens the taskbar menu. An always-visible Dock never gets
/// the strip, since it would cover the bottom of ordinary windows permanently.
fn sync_native_taskbar_strip(
    ctx: &DockAutohideTickCtx<'_>,
    probe: &DockEdgeProbe,
    dock_hidden: bool,
) {
    let wanted = !dock_hidden
        && ctx.user_auto_hide
        && !ctx.protected_game
        && !probe.dock_drag_active
        && probe.edge == shell_win32::DockEdge::Bottom
        && !ctx.runtime.is_screenshot_yield_active()
        // Never appear underneath a drag that is already in progress.
        && (!ctx.mouse_button_down || shell_win32::taskbar_menu::taskbar_strip_shown());
    let rect = wanted.then(|| {
        let mon = probe.dock_monitor;
        let height = (shell_win32::taskbar_menu::TASKBAR_STRIP_HEIGHT_DIP * probe.dock_scale)
            .round() as i32;
        (mon.left, mon.bottom - height, mon.right, mon.bottom)
    });
    shell_win32::taskbar_menu::sync_taskbar_strip(rect, ctx.runtime.dock_hwnd());
}

fn sync_dock_click_through_and_hover(
    state: &mut DockAutohideState,
    runtime: &ShellRuntime,
    cursor_opt: Option<(i32, i32)>,
    should_hide: bool,
    dock_drag_active: bool,
) {
    let dock_hwnd = runtime.dock_hwnd();
    let screenshot_yield = runtime.is_screenshot_yield_active();
    let cursor_hits_dock = if dock_hwnd != 0 && !screenshot_yield {
        !should_hide
            && (dock_drag_active
                || cursor_opt.is_some_and(|(cx, cy)| runtime.dock_hit_contains_screen_point(cx, cy)))
    } else {
        false
    };
    if dock_hwnd != 0 {
        let want_click_through = !cursor_hits_dock;
        if runtime.should_apply_dock_click_through(want_click_through) {
            let _ = sync_window_click_through_ex_style(dock_hwnd, want_click_through);
        }
    }
    if !state.was_cursor_hitting_dock && cursor_hits_dock && !dock_drag_active {
        DOCK_VSYNC_ENTER_HINT.store(true, Ordering::Release);
        runtime.wake_dock_surface();
    }
    if state.was_cursor_hitting_dock && !cursor_hits_dock && !dock_drag_active {
        runtime.dock_handle.update_if(|dock_state, _| {
            if dock_state.is_hovering() || dock_state.hovered_index.is_some() {
                dock_state.on_pointer_leave();
                true
            } else {
                false
            }
        });
        runtime.wake_dock_surface();
    }
    state.was_cursor_hitting_dock = cursor_hits_dock;
}
