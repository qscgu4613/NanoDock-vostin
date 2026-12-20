//! Primary and secondary MenuBar fullscreen suspension and top 2 DIP edge-peek transitions.

use std::collections::BTreeMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use shell_compositor::ensure_menubar_overlay_topmost_interactive;
use shell_win32::{
    FullscreenOverlayPeek, FullscreenOverlayPeekInput, FullscreenTransitionEvent,
    FullscreenTransitionMachine, MENU_PEEK_CAPTION_GUARD_RIGHT_DIP, MonitorWindowMode,
    is_cursor_at_top_wake_edge_with_right_guard,
};

use crate::layout::ShellWindowLayout;
use crate::multi_monitor::{SecondaryMenuBarRuntime, resolve_menubar_backdrop_mode};
use crate::popovers::PopoverController;
use crate::state::ShellRuntime;
use crate::watchdog::{UiStage, enter_ui_stage};

use super::super::menubar_compositor::{MenuBarCompositorState, SecondaryMenuBarHost};

fn menubar_dwell_ms(configured_ms: u32, desktop: bool) -> u64 {
    let ms = u64::from(configured_ms);
    if desktop { ms / 2 } else { ms }
}

fn tray_peek_delays(rt: &ShellRuntime) -> (u64, u64) {
    let store = rt.settings_store.lock().unwrap_or_else(|e| e.into_inner());
    let prefs = &store.settings().preferences;
    if prefs.tray_visibility != 0 {
        let desktop = rt.active_foreground_hwnd.load(Ordering::Acquire) == 0;
        (menubar_dwell_ms(prefs.tray_delay, desktop), prefs.hide_delay.into())
    } else {
        (0, shell_win32::PEEK_HIDE_DELAY_MS)
    }
}

pub(super) struct PrimaryMenubarFsState {
    pub(super) machine: FullscreenTransitionMachine,
    pub(super) peek: FullscreenOverlayPeek,
    pub(super) peeking: bool,
    luma_checked_ms: u64,
    /// When the cursor came to rest on the top edge, and whether a missing bar was reported.
    edge_rest: Option<(u64, bool)>,
}

impl PrimaryMenubarFsState {
    pub(super) fn new() -> Self {
        Self {
            machine: FullscreenTransitionMachine::new(),
            peek: FullscreenOverlayPeek::new(),
            peeking: false,
            luma_checked_ms: 0,
            edge_rest: None,
        }
    }
}

pub(super) struct PrimaryMenubarFsCtx<'a> {
    pub(super) now_ms: u64,
    pub(super) mb_fs_exit_delay_ms: u64,
    pub(super) wake_dwell_ms: u64,
    pub(super) game_monitor: Option<isize>,
    pub(super) cursor_opt: Option<(i32, i32)>,
    pub(super) mouse_button_down: bool,
    /// A button went down since the last tick, even if it is already up again.
    pub(super) mouse_pressed: bool,
    pub(super) layout: &'a ShellWindowLayout,
    pub(super) runtime: &'a Arc<ShellRuntime>,
    pub(super) menubar_compositor: &'a Arc<Mutex<MenuBarCompositorState>>,
    pub(super) popovers: &'a Arc<Mutex<PopoverController>>,
}

pub(super) fn tick_primary_menubar_fullscreen(
    state: &mut PrimaryMenubarFsState,
    ctx: PrimaryMenubarFsCtx<'_>,
) -> bool {
    close_tray_card_on_outside_press(&ctx);
    let hidden = ctx.runtime.tray_hidden_on_monitor(ctx.runtime.primary_monitor_id());
    let events = state.machine.update_with_show_delay(
        ctx.now_ms,
        hidden,
        ctx.mb_fs_exit_delay_ms,
    );
    for event in events {
        handle_primary_menubar_fs_event(state, event, &ctx);
    }
    if hidden && !state.machine.is_transitioning() {
        tick_primary_menubar_fs_peek(state, &ctx);
    }
    report_missing_bar(state, &ctx, hidden);
    state.peek.is_menubar_armed()
}

/// Writes one line when the cursor has rested on the top edge well past the dwell time and the
/// hidden bar still has not been asked to show. No line means the drawing side failed instead.
fn report_missing_bar(state: &mut PrimaryMenubarFsState, ctx: &PrimaryMenubarFsCtx<'_>, hidden: bool) {
    const GRACE_MS: u64 = 600;
    let monitor = ctx.layout.monitor_bounds_px();
    let scale = (ctx.layout.scale as f32).max(0.5);
    let at_edge = |guard_dip: f32| {
        ctx.cursor_opt.is_some_and(|pt| {
            is_cursor_at_top_wake_edge_with_right_guard(
                pt, monitor.left, monitor.right, monitor.top, scale, guard_dip,
            )
        })
    };
    if !hidden || state.peeking || !at_edge(MENU_PEEK_CAPTION_GUARD_RIGHT_DIP) {
        state.edge_rest = None;
        return;
    }
    let (since, reported) = *state.edge_rest.get_or_insert((ctx.now_ms, false));
    let rested = ctx.now_ms.saturating_sub(since);
    let dwell = tray_peek_delays(ctx.runtime).0;
    if reported || rested < dwell + GRACE_MS {
        return;
    }
    state.edge_rest = Some((since, true));
    shell_win32::log_warn(format!(
        "menu bar did not show: rested={rested}ms dwell={dwell}ms cursor={:?} button_down={} game={} transitioning={} armed={}",
        ctx.cursor_opt,
        ctx.mouse_button_down,
        ctx.game_monitor == Some(ctx.runtime.primary_monitor_id()),
        state.machine.is_transitioning(),
        state.peek.is_menubar_armed(),
    ));
}

fn handle_primary_menubar_fs_event(
    state: &mut PrimaryMenubarFsState,
    event: FullscreenTransitionEvent,
    ctx: &PrimaryMenubarFsCtx<'_>,
) {
    match event {
        FullscreenTransitionEvent::BeginHide => {
            state.peeking = false;
            state.peek.reset();
            let pop_fs = Arc::clone(ctx.popovers);
            let rt_fs = Arc::clone(ctx.runtime);
            ctx.runtime.popover_handle.update(move |pop_state, _| {
                if !rt_fs.is_dock_popover_open()
                    && let Ok(mut pop) = pop_fs.lock()
                {
                    pop.close_with_state(pop_state, &rt_fs);
                }
            });
            let menu_comp_ui = Arc::clone(ctx.menubar_compositor);
            ctx.runtime.menubar_handle.update(move |mb_state, _| {
                let _stage = enter_ui_stage(UiStage::WindowLifecycle);
                mb_state.set_fullscreen_hidden(true);
                if let Ok(mut comp) = menu_comp_ui.lock() {
                    comp.begin_fullscreen_hide();
                }
            });
        }
        FullscreenTransitionEvent::FinishHide => {
            let menu_comp_ui = Arc::clone(ctx.menubar_compositor);
            ctx.runtime.menubar_handle.update_if(move |_state, _| {
                let _stage = enter_ui_stage(UiStage::WindowLifecycle);
                if let Ok(mut comp) = menu_comp_ui.lock() {
                    comp.finish_fullscreen_hide();
                }
                false
            });
        }
        FullscreenTransitionEvent::BeginShow => {
            state.peek.reset();
            state.peeking = false;
            let menu_comp_ui = Arc::clone(ctx.menubar_compositor);
            ctx.runtime.menubar_handle.update(move |mb_state, _| {
                let _stage = enter_ui_stage(UiStage::WindowLifecycle);
                if let Ok(mut comp) = menu_comp_ui.lock() {
                    comp.begin_fullscreen_show();
                }
                mb_state.set_fullscreen_hidden(false);
            });
        }
        FullscreenTransitionEvent::FinishShow => {
            let menu_comp_ui = Arc::clone(ctx.menubar_compositor);
            ctx.runtime.menubar_handle.update_if(move |_state, _| {
                let _stage = enter_ui_stage(UiStage::WindowLifecycle);
                if let Ok(mut comp) = menu_comp_ui.lock() {
                    comp.finish_fullscreen_show();
                }
                false
            });
        }
    }
}

/// `true` while the pointer is on the open tray card or between it and the bar.
fn cursor_over_tray_card(
    monitor_id: isize,
    is_primary: bool,
    cursor: (i32, i32),
    origin: (i32, i32),
    scale: f32,
) -> bool {
    const TOLERANCE_DIP: f32 = 12.0;
    let x = (cursor.0 - origin.0) as f32 / scale;
    let y = (cursor.1 - origin.1) as f32 / scale;
    shell_ui::menubar::bar_surfaces(monitor_id, is_primary)
        .iter()
        .filter(|surface| surface.card)
        .any(|surface| {
            let [left, top, width, height] = surface.rect;
            x >= left - TOLERANCE_DIP
                && x <= left + width + TOLERANCE_DIP
                && (0.0..=top + height + TOLERANCE_DIP).contains(&y)
        })
}

/// Brightness of the screen where the two halves of the bar are about to appear.
fn bar_backdrop_luma(layout: &ShellWindowLayout) -> Option<f32> {
    let monitor = layout.monitor_bounds_px();
    let scale = (layout.scale as f32).max(0.5);
    let (left_width, right_width) = ((300.0 * scale) as i32, (470.0 * scale) as i32);
    let bottom = monitor.top + layout.menubar_height_px();
    let left = shell_win32::screen_rect_mean_luma(monitor.left, monitor.top, monitor.left + left_width, bottom);
    let right = shell_win32::screen_rect_mean_luma(monitor.right - right_width, monitor.top, monitor.right, bottom);
    match (left, right) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (a, b) => a.or(b),
    }
}

/// Brightness right below the shown bar, which would otherwise measure its own glass.
fn shown_bar_backdrop_luma(layout: &ShellWindowLayout) -> Option<f32> {
    let monitor = layout.monitor_bounds_px();
    let scale = (layout.scale as f32).max(0.5);
    let top = monitor.top + layout.menubar_height_px();
    let bottom = top + (16.0 * scale) as i32;
    let width = (470.0 * scale) as i32;
    shell_win32::screen_rect_mean_luma(monitor.right - width, top, monitor.right, bottom)
}

/// Follows a window that opens, closes or moves behind the bar while the bar stays on screen.
fn refresh_shown_bar_luma(state: &mut PrimaryMenubarFsState, ctx: &PrimaryMenubarFsCtx<'_>) {
    const INTERVAL_MS: u64 = 700;
    const MIN_CHANGE: f32 = 0.12;
    if ctx.now_ms.saturating_sub(state.luma_checked_ms) < INTERVAL_MS {
        return;
    }
    state.luma_checked_ms = ctx.now_ms;
    // The open tray card covers the strip that is measured; the mist of a panel keeps its tone.
    if shell_ui::menubar::bar_surfaces(ctx.runtime.primary_monitor_id(), true).iter().any(|s| s.card) {
        return;
    }
    let Some(luma) = shown_bar_backdrop_luma(ctx.layout) else {
        return;
    };
    ctx.runtime.menubar_handle.update_if(move |bar, tx| {
        let changed = (bar.backdrop_luma - luma).abs() > MIN_CHANGE;
        shell_win32::log_info(format!("bar luma: now={luma:.2} used={:.2}", bar.backdrop_luma));
        if changed {
            bar.backdrop_luma = luma;
            tx.wake_after(std::time::Duration::ZERO);
        }
        changed
    });
}

/// A press outside the open tray card and the bar closes the card, as with any menu.
fn close_tray_card_on_outside_press(ctx: &PrimaryMenubarFsCtx<'_>) {
    if !ctx.mouse_pressed {
        return;
    }
    let monitor_id = ctx.runtime.primary_monitor_id();
    let surfaces = shell_ui::menubar::bar_surfaces(monitor_id, true);
    if !surfaces.iter().any(|s| s.card) {
        return;
    }
    let monitor = ctx.layout.monitor_bounds_px();
    let scale = (ctx.layout.scale as f32).max(0.5);
    let outside = ctx.cursor_opt.is_some_and(|(x, y)| {
        let x = (x - monitor.left) as f32 / scale;
        let y = (y - monitor.top) as f32 / scale;
        !surfaces.iter().any(|surface| {
            let [left, top, width, height] = surface.rect;
            (left - 6.0..=left + width + 6.0).contains(&x) && y <= top + height + 6.0
                && (!surface.card || y >= top - 6.0)
        })
    });
    if outside {
        ctx.runtime.menubar_handle.update_if(|state, tx| {
            let closed = state.collapse_tray_card();
            if closed {
                tx.wake_after(std::time::Duration::ZERO);
            }
            closed
        });
    }
}

fn tick_primary_menubar_fs_peek(state: &mut PrimaryMenubarFsState, ctx: &PrimaryMenubarFsCtx<'_>) {
    let monitor = ctx.layout.monitor_bounds_px();
    let primary_scale = (ctx.layout.scale as f32).max(0.5);
    let primary_hmon = ctx.runtime.primary_monitor_id();
    let suppress_edge_peek = ctx.game_monitor == Some(primary_hmon);
    let has_covering_window = ctx
        .runtime
        .has_top_covering_window_on_monitor(primary_hmon);
    let right_guard_dip = if !state.peeking && has_covering_window {
        MENU_PEEK_CAPTION_GUARD_RIGHT_DIP
    } else {
        0.0
    };
    let cursor_at_top_2dip = !suppress_edge_peek
        && !ctx.mouse_button_down
        && ctx.cursor_opt.is_some_and(|pt| {
            is_cursor_at_top_wake_edge_with_right_guard(
                pt,
                monitor.left,
                monitor.right,
                monitor.top,
                primary_scale,
                right_guard_dip,
            )
        });
    let cursor_in_menubar = !suppress_edge_peek
        && state.peeking
        && ctx.cursor_opt.is_some_and(|(cx, cy)| {
            cx >= monitor.left
                && cx < monitor.right
                && cy >= monitor.top
                && cy <= monitor.top + ctx.layout.menubar_height_px() + 4
                || cursor_over_tray_card(primary_hmon, true, (cx, cy), (monitor.left, monitor.top), primary_scale)
        });
    let primary_popover_open = ctx.runtime.is_menubar_popover_open()
        && (primary_hmon == 0 || ctx.runtime.active_focus_monitor() == primary_hmon);
    let show = if suppress_edge_peek && !primary_popover_open {
        state.peek.reset();
        false
    } else {
        let (activation, hide) = tray_peek_delays(ctx.runtime);
        let peek_dec = state.peek.update_menubar(
            FullscreenOverlayPeekInput {
                now_ms: ctx.now_ms,
                is_fullscreen: true,
                cursor_at_top_2dip,
                cursor_in_menubar,
                menubar_popover_open: primary_popover_open,
                cursor_at_bottom_4dip: false,
                cursor_in_dock: false,
                dock_popover_open: false,
                dock_autohide_delay_ms: ctx.wake_dwell_ms,
            },
            activation,
            hide,
        );
        peek_dec.show_menubar_overlay
    };
    if show == state.peeking {
        if show {
            refresh_shown_bar_luma(state, ctx);
        }
        return;
    }
    state.peeking = show;
    state.luma_checked_ms = ctx.now_ms;
    let mb_hwnd = ctx.runtime.menubar_hwnd();
    let mc_ui = Arc::clone(ctx.menubar_compositor);
    let luma = show.then(|| bar_backdrop_luma(ctx.layout)).flatten();
    ctx.runtime.menubar_handle.update(move |mb_state, _| {
        if let Some(luma) = luma {
            mb_state.backdrop_luma = luma;
        }
        mb_state.set_fullscreen_hidden(!show);
        if let Ok(mut comp) = mc_ui.lock() {
            if show {
                comp.begin_fullscreen_show();
                comp.finish_fullscreen_show();
            } else {
                comp.finish_fullscreen_hide();
            }
        }
        if show && mb_hwnd != 0 {
            let _ = ensure_menubar_overlay_topmost_interactive(mb_hwnd);
        }
    });
}

pub(super) struct SecondaryMenubarsFsCtx<'a> {
    pub(super) now_ms: u64,
    pub(super) modes_refreshed: bool,
    pub(super) game_monitor: Option<isize>,
    pub(super) cached_primary_mode: MonitorWindowMode,
    pub(super) cached_monitor_modes: &'a BTreeMap<isize, MonitorWindowMode>,
    pub(super) mb_fs_exit_delay_ms: u64,
    pub(super) wake_dwell_ms: u64,
    pub(super) cursor_opt: Option<(i32, i32)>,
    pub(super) mouse_button_down: bool,
    pub(super) runtime: &'a Arc<ShellRuntime>,
    pub(super) secondary_menubar_host: &'a Arc<Mutex<SecondaryMenuBarHost>>,
}

pub(super) fn tick_secondary_menubars_fullscreen(ctx: SecondaryMenubarsFsCtx<'_>) -> bool {
    let mut any_active_motion = false;
    let sec_menubars = ctx
        .secondary_menubar_host
        .try_lock()
        .map(|h| h.snapshot_instances())
        .unwrap_or_default();

    for (sec_rt, sec_comp) in &sec_menubars {
        let sec_mode = ctx
            .cached_monitor_modes
            .get(&sec_rt.hmonitor)
            .copied()
            .unwrap_or(MonitorWindowMode::NormalFloating);
        let sec_fs = ctx.runtime.tray_hidden_on_monitor(sec_rt.hmonitor);

        if ctx.modes_refreshed {
            sync_secondary_menubar_backdrop(
                sec_rt,
                sec_comp,
                ctx.cached_primary_mode,
                sec_mode,
                ctx.runtime.effective_reduce_transparency(),
            );
        }

        let (fs_events, sec_has_delayed_show) = {
            let mut fsm = sec_rt.fs_machine.lock().unwrap_or_else(|e| e.into_inner());
            let evs = fsm.update_with_show_delay(ctx.now_ms, sec_fs, ctx.mb_fs_exit_delay_ms);
            (evs, fsm.has_delayed_show() || fsm.is_transitioning())
        };
        if sec_has_delayed_show {
            any_active_motion = true;
        }
        for ev in fs_events {
            handle_secondary_menubar_fs_event(sec_rt, sec_comp, ev);
        }

        let sec_target_fs = sec_rt
            .fs_machine
            .lock()
            .map(|m| m.target_fullscreen())
            .unwrap_or(false);
        if sec_fs || sec_target_fs {
            let transitioning = sec_rt
                .fs_machine
                .lock()
                .map(|m| m.is_transitioning())
                .unwrap_or(false);
            if sec_fs
                && !transitioning
                && tick_secondary_menubar_fs_peek(sec_rt, sec_comp, &ctx)
            {
                any_active_motion = true;
            }
        }
    }
    any_active_motion
}

fn sync_secondary_menubar_backdrop(
    sec_rt: &Arc<SecondaryMenuBarRuntime>,
    sec_comp: &Arc<Mutex<MenuBarCompositorState>>,
    primary_mode: MonitorWindowMode,
    sec_mode: MonitorWindowMode,
    reduce_transparency: bool,
) {
    let desired_mode = resolve_menubar_backdrop_mode(primary_mode, sec_mode, reduce_transparency);
    if desired_mode == sec_rt.current_backdrop_mode() {
        return;
    }
    sec_rt.set_backdrop_mode(desired_mode);
    sec_rt.app_handle.update_if(move |state, _| {
        if state.backdrop_mode != desired_mode {
            state.backdrop_mode = desired_mode;
            true
        } else {
            false
        }
    });
    if let Ok(c) = sec_comp.lock() {
        let _ = c.post_state_updated();
    }
    sec_rt.app_handle.wake();
}

fn handle_secondary_menubar_fs_event(
    sec_rt: &Arc<SecondaryMenuBarRuntime>,
    sec_comp: &Arc<Mutex<MenuBarCompositorState>>,
    ev: FullscreenTransitionEvent,
) {
    match ev {
        FullscreenTransitionEvent::BeginHide => {
            sec_rt.fullscreen_active.store(true, Ordering::Release);
            sec_rt.fullscreen_peeking.store(false, Ordering::Release);
            if let Ok(mut pk) = sec_rt.fs_peek.lock() {
                pk.reset();
            }
            let comp_ui = Arc::clone(sec_comp);
            sec_rt.app_handle.update(move |state, _| {
                state.set_fullscreen_hidden(true);
                if let Ok(mut c) = comp_ui.lock() {
                    c.begin_fullscreen_hide();
                }
            });
        }
        FullscreenTransitionEvent::FinishHide => {
            let comp_ui = Arc::clone(sec_comp);
            sec_rt.app_handle.update_if(move |_, _| {
                if let Ok(mut c) = comp_ui.lock() {
                    c.finish_fullscreen_hide();
                }
                false
            });
        }
        FullscreenTransitionEvent::BeginShow => {
            sec_rt.fullscreen_active.store(false, Ordering::Release);
            sec_rt.fullscreen_peeking.store(false, Ordering::Release);
            if let Ok(mut pk) = sec_rt.fs_peek.lock() {
                pk.reset();
            }
            let comp_ui = Arc::clone(sec_comp);
            sec_rt.app_handle.update(move |state, _| {
                if let Ok(mut c) = comp_ui.lock() {
                    c.begin_fullscreen_show();
                }
                state.set_fullscreen_hidden(false);
            });
        }
        FullscreenTransitionEvent::FinishShow => {
            let comp_ui = Arc::clone(sec_comp);
            sec_rt.app_handle.update_if(move |_, _| {
                if let Ok(mut c) = comp_ui.lock() {
                    c.finish_fullscreen_show();
                }
                false
            });
        }
    }
}

fn tick_secondary_menubar_fs_peek(
    sec_rt: &Arc<SecondaryMenuBarRuntime>,
    sec_comp: &Arc<Mutex<MenuBarCompositorState>>,
    ctx: &SecondaryMenubarsFsCtx<'_>,
) -> bool {
    let sec_layout = sec_rt.current_layout();
    let sec_mon = sec_layout.monitor_bounds_px();
    let sec_scale = (sec_layout.scale as f32).max(0.5);
    let prev_peek = sec_rt.fullscreen_peeking.load(Ordering::Acquire);
    let suppress_edge_peek = ctx.game_monitor == Some(sec_rt.hmonitor);
    let has_covering_window = ctx
        .runtime
        .has_top_covering_window_on_monitor(sec_rt.hmonitor);
    let right_guard_dip = if !prev_peek && has_covering_window {
        MENU_PEEK_CAPTION_GUARD_RIGHT_DIP
    } else {
        0.0
    };
    let at_top_2dip = !suppress_edge_peek
        && !ctx.mouse_button_down
        && ctx.cursor_opt.is_some_and(|pt| {
            is_cursor_at_top_wake_edge_with_right_guard(
                pt,
                sec_mon.left,
                sec_mon.right,
                sec_mon.top,
                sec_scale,
                right_guard_dip,
            )
        });
    let in_mb = !suppress_edge_peek
        && prev_peek
        && ctx.cursor_opt.is_some_and(|(cx, cy)| {
            cx >= sec_mon.left
                && cx < sec_mon.right
                && cy >= sec_mon.top
                && cy <= sec_mon.top + sec_layout.menubar_height_px() + 4
                || cursor_over_tray_card(sec_rt.hmonitor, false, (cx, cy), (sec_mon.left, sec_mon.top), sec_scale)
        });
    let sec_popover_open = ctx.runtime.is_menubar_popover_open()
        && ctx.runtime.active_focus_monitor() == sec_rt.hmonitor;
    let show = if suppress_edge_peek && !sec_popover_open {
        sec_rt
            .fs_peek
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .reset();
        false
    } else {
        let (activation, hide) = tray_peek_delays(ctx.runtime);
        let peek_dec = sec_rt
            .fs_peek
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .update_menubar(
                FullscreenOverlayPeekInput {
                    now_ms: ctx.now_ms,
                    is_fullscreen: true,
                    cursor_at_top_2dip: at_top_2dip,
                    cursor_in_menubar: in_mb,
                    menubar_popover_open: sec_popover_open,
                    cursor_at_bottom_4dip: false,
                    cursor_in_dock: false,
                    dock_popover_open: false,
                    dock_autohide_delay_ms: ctx.wake_dwell_ms,
                },
                activation,
                hide,
            );
        peek_dec.show_menubar_overlay
    };
    if show != prev_peek {
        sec_rt.fullscreen_peeking.store(show, Ordering::Release);
        let comp_ui = Arc::clone(sec_comp);
        let sec_hwnd = sec_rt.menubar_hwnd.load(Ordering::Acquire);
        let luma = show.then(|| bar_backdrop_luma(&sec_layout)).flatten();
        sec_rt.app_handle.update(move |state, _| {
            if let Some(luma) = luma {
                state.backdrop_luma = luma;
            }
            state.set_fullscreen_hidden(!show);
            if let Ok(mut c) = comp_ui.lock() {
                if show {
                    c.begin_fullscreen_show();
                    c.finish_fullscreen_show();
                } else {
                    c.finish_fullscreen_hide();
                }
            }
            if show && sec_hwnd != 0 {
                let _ = ensure_menubar_overlay_topmost_interactive(sec_hwnd);
            }
        });
    }
    sec_rt.fullscreen_peeking.load(Ordering::Acquire) || at_top_2dip
}

#[cfg(test)]
mod tests {
    use super::menubar_dwell_ms;

    #[test]
    fn only_desktop_halves_the_top_edge_delay() {
        assert_eq!(menubar_dwell_ms(1200, true), 600);
        assert_eq!(menubar_dwell_ms(1200, false), 1200);
        assert_eq!(menubar_dwell_ms(0, true), 0);
    }
}
