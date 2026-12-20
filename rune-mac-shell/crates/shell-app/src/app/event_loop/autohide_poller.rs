//! Unified autohide, fullscreen suspension, multi-monitor migration, Home Indicator, and
//! Window Fan background poller loop.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use shell_compositor::{is_alt_key_down, is_any_mouse_button_down, sync_cursor_screen_point};
use shell_ui::MotionConfig;
use shell_win32::interaction::compute_cursor_velocity_dip_per_sec;
use shell_win32::{
    ComGuard, DockMigrationController, is_window_movesize_active, set_screenshot_overlay_active_hint,
    set_screenshot_overlay_wake_callback,
};

use crate::apps_launcher::AppsLauncherController;
use crate::layout::ShellWindowLayout;
use crate::popovers::{PopoverController, VolumeHudController};
use crate::state::ShellRuntime;
use crate::watchdog::{UiStage, enter_ui_stage, monotonic_now_ms};

use super::super::dock_compositor::{DockCompositorState, SecondaryDocks, is_escape_key_down};
use super::super::home_indicator_host::HomeIndicatorHost;
use super::super::menubar_compositor::{MenuBarCompositorState, SecondaryMenuBarHost};
use super::display_layout::{apply_live_display_layout, display_layout_needs_refresh};
use super::dock_autohide::{
    DockAutohideState, DockAutohideTickCtx, tick_dock_fullscreen_and_autohide,
};
use super::dock_migration::{DockMigrationTickCtx, tick_dock_migration_and_wake};
use super::fullscreen_peek::{
    PrimaryMenubarFsCtx, PrimaryMenubarFsState, SecondaryMenubarsFsCtx,
    tick_primary_menubar_fullscreen, tick_secondary_menubars_fullscreen,
};
use super::screenshot_yield::ScreenshotYieldController;
use super::window_ecology::WindowEcologyState;
use super::window_fan_hover::{WindowFanTickCtx, tick_window_fan_hover};

const CURSOR_ACTIVE_TICK_MS: u64 = 20;
const CURSOR_IDLE_TICK_MS: u64 = 60;
const CURSOR_QUIET_TICK_MS: u64 = 250;

struct PollerServices {
    stop_flag: Arc<AtomicBool>,
    runtime: Arc<ShellRuntime>,
    menubar_compositor: Arc<Mutex<MenuBarCompositorState>>,
    dock_compositor: Arc<Mutex<DockCompositorState>>,
    popovers: Arc<Mutex<PopoverController>>,
    spotlight: Arc<Mutex<crate::spotlight::SpotlightController>>,
    apps_launcher: Arc<Mutex<AppsLauncherController>>,
    secondary_docks: Arc<Mutex<SecondaryDocks>>,
    secondary_menubar_host: Arc<Mutex<SecondaryMenuBarHost>>,
    home_indicator_host: Arc<Mutex<HomeIndicatorHost>>,
    volume_hud: Arc<Mutex<VolumeHudController>>,
    volume_hud_visible: Arc<AtomicBool>,
}

struct PollerLoopState {
    corners: shell_win32::interaction::hot_corners::HotCorners,
    /// Set by the raw mouse hub, so a click shorter than one tick is not lost.
    press_seen: Arc<AtomicBool>,
    started_at: Instant,
    display_burst_until_ms: u64,
    last_cursor: Option<(i32, i32)>,
    last_activity_ms: u64,
    prev_cursor_speed: Option<(i32, i32, u64)>,
    ecology: WindowEcologyState,
    mb_fs: PrimaryMenubarFsState,
    dock_state: DockAutohideState,
    hitting_widget_monitors: HashSet<isize>,
    migration_ctrl: DockMigrationController,
    screenshot_yield: ScreenshotYieldController,
}

struct CursorMotionFrame {
    layout: ShellWindowLayout,
    app_count: usize,
    cursor_opt: Option<(i32, i32)>,
    mono_now_ms: u64,
    motion_cfg: MotionConfig,
    wake_dwell_ms: u64,
    mb_fs_exit_delay_ms: u64,
    reduce_motion: bool,
    user_auto_hide: bool,
    raw_mouse_dy_px: i32,
    raw_mouse_is_absolute: bool,
    mouse_button_down: bool,
    window_movesize_active: bool,
    dock_horiz_speed_dip_per_sec: f32,
    dock_vert_speed_dip_per_sec: f32,
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn spawn_autohide_and_fullscreen_poller(
    stop_flag: Arc<AtomicBool>,
    runtime: Arc<ShellRuntime>,
    menubar_compositor: Arc<Mutex<MenuBarCompositorState>>,
    dock_compositor: Arc<Mutex<DockCompositorState>>,
    popovers: Arc<Mutex<PopoverController>>,
    spotlight: Arc<Mutex<crate::spotlight::SpotlightController>>,
    apps_launcher: Arc<Mutex<AppsLauncherController>>,
    secondary_docks: Arc<Mutex<SecondaryDocks>>,
    secondary_menubar_host: Arc<Mutex<SecondaryMenuBarHost>>,
    home_indicator_host: Arc<Mutex<HomeIndicatorHost>>,
    volume_hud: Arc<Mutex<VolumeHudController>>,
    volume_hud_visible: Arc<AtomicBool>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name("shell-app-fullscreen-autohide".into())
        .spawn(move || {
            let _com = ComGuard::init_mta();
            // Pure event-driven window ecology via discrete `WindowTracker` events
            // (`EVENT_SYSTEM_FOREGROUND`, `EVENT_SYSTEM_MOVESIZEEND`, `EVENT_SYSTEM_MINIMIZESTART/END`)
            // + `>= 120 ms` coalesced single-window foreground `F11` probe (`0 Hz` EnumWindows at idle).
            let services = PollerServices {
                stop_flag,
                runtime,
                menubar_compositor,
                dock_compositor,
                popovers,
                spotlight,
                apps_launcher,
                secondary_docks,
                secondary_menubar_host,
                home_indicator_host,
                volume_hud,
                volume_hud_visible,
            };
            run_autohide_poller_loop(services);
        })
        .expect("spawn shell-app-fullscreen-autohide")
}

struct PollerTickFlags {
    now_ms: u64,
    dirty: bool,
    cursor_moved: bool,
    modes_refreshed: bool,
    pending_mm_reconcile: bool,
}

fn run_autohide_poller_loop(svc: PollerServices) {
    let mut state = PollerLoopState {
        corners: Default::default(),
        press_seen: Arc::default(),
        started_at: Instant::now(),
        display_burst_until_ms: 0,
        last_cursor: None,
        last_activity_ms: 0,
        prev_cursor_speed: None,
        ecology: WindowEcologyState::new(),
        mb_fs: PrimaryMenubarFsState::new(),
        dock_state: DockAutohideState::new(),
        hitting_widget_monitors: HashSet::new(),
        migration_ctrl: DockMigrationController::new(svc.runtime.active_dock_monitor()),
        screenshot_yield: ScreenshotYieldController::new(),
    };

    let rt_mouse = Arc::downgrade(&svc.runtime);
    let press_seen = Arc::clone(&state.press_seen);
    let _buttons = shell_compositor::subscribe_raw_mouse_buttons(Arc::new(move |flags, _| {
        use shell_compositor::raw_mouse_hub::{
            RI_MOUSE_LEFT_BUTTON_DOWN_FLAG, RI_MOUSE_RIGHT_BUTTON_DOWN_FLAG,
        };
        if flags & (RI_MOUSE_LEFT_BUTTON_DOWN_FLAG | RI_MOUSE_RIGHT_BUTTON_DOWN_FLAG) != 0 {
            press_seen.store(true, Ordering::Release);
        }
        if let Some(rt) = rt_mouse.upgrade() {
            rt.notify_autohide_poller();
        }
    }));
    let rt_screenshot_wake = Arc::clone(&svc.runtime);
    set_screenshot_overlay_wake_callback(Some(Arc::new(move || {
        rt_screenshot_wake.notify_autohide_poller();
    })));

    while !svc.stop_flag.load(Ordering::Acquire) {
        let now_ms = state.started_at.elapsed().as_millis() as u64;
        let display_dirty = poll_display_change_burst(&svc, &mut state, now_ms);
        let pending_mm_reconcile = poll_hud_expiry_and_hot_actions(&svc);
        let frame = sample_cursor_and_motion_frame(&svc.runtime, &mut state.prev_cursor_speed, now_ms);

        let dirty = svc.runtime.take_window_event_dirty();
        let discrete_due = !state.ecology.initial_modes_seeded || dirty || display_dirty;
        let modes_refreshed = state.ecology.refresh_modes_tick(
            &svc.runtime,
            now_ms,
            frame.cursor_opt,
            discrete_due,
            frame.window_movesize_active,
            &svc.menubar_compositor,
        );
        if modes_refreshed {
            svc.runtime.request_workarea_setup_for_topology_if_changed(None);
        }
        let cursor_moved = frame.cursor_opt != state.last_cursor;
        let screenshot_yield_active = state.screenshot_yield.tick(
            &svc.runtime,
            &svc.popovers,
            now_ms,
            discrete_due,
            cursor_moved,
            dirty,
            &state.ecology.cached_fs_monitors,
        );
        if screenshot_yield_active {
            tick_hot_corners(&svc, &mut state, &frame, now_ms, true);
            sync_desktop_widgets_click_through(
                &mut state.hitting_widget_monitors,
                &svc.runtime,
                frame.cursor_opt,
                frame.mouse_button_down,
                true,
            );
            state.last_cursor = frame.cursor_opt;
            state.last_activity_ms = now_ms;
            svc.runtime
                .wait_autohide_poller_tick(Duration::from_millis(CURSOR_ACTIVE_TICK_MS));
            continue;
        }
        state.ecology.update_topmost(&svc.runtime, now_ms, dirty, frame.window_movesize_active);
        tick_hot_corners(&svc, &mut state, &frame, now_ms, false);
        state.ecology.update_dock_dodge(
            &svc.runtime,
            &frame.motion_cfg,
            svc.runtime.active_dock_monitor(),
        );

        let sleep_ms = tick_dock_and_overlay_surfaces(
            &svc,
            &mut state,
            &frame,
            PollerTickFlags {
                now_ms,
                dirty,
                cursor_moved,
                modes_refreshed,
                pending_mm_reconcile,
            },
        );
        svc.runtime
            .wait_autohide_poller_tick(Duration::from_millis(sleep_ms));
    }

    set_screenshot_overlay_wake_callback(None);
    set_screenshot_overlay_active_hint(false);
    shell_compositor::set_shell_overlay_screenshot_yielded(false);
    svc.runtime.set_screenshot_yield_active(false);
}

fn tick_hot_corners(
    svc: &PollerServices,
    state: &mut PollerLoopState,
    frame: &CursorMotionFrame,
    now_ms: u64,
    screenshot: bool,
) {
    use shell_win32::dock_store::HotCornerAction;
    use shell_ui::MenuBarPopoverTrigger;
    use crate::popovers::{PopoverMonitorContext, toggle_menubar_trigger_settled_on_monitor};

    let actions = svc.runtime.hot_corners();
    if actions == [HotCornerAction::Off; 4] {
        state.corners = Default::default();
        return;
    }
    let Some((x, y)) = frame.cursor_opt else {
        state.corners = Default::default();
        return;
    };
    let topology = svc.runtime.current_monitor_topology();
    let Some(&display) = topology.monitor_at_point(x, y) else {
        state.corners = Default::default();
        return;
    };
    let suppressed = screenshot
        || frame.window_movesize_active
        || state.ecology.game_monitor == Some(display.hmonitor);
    let Some(action) = state.corners.sample_with_click(
        now_ms,
        &display,
        (x, y),
        actions,
        suppressed,
        frame.mouse_button_down,
    ) else {
        return;
    };
    let rt = Arc::clone(&svc.runtime);
    let popovers = Arc::clone(&svc.popovers);
    let spotlight = Arc::clone(&svc.spotlight);
    svc.runtime.menubar_handle.update_if(move |_, _| {
        if rt.is_screenshot_yield_active() { return false; }
        match action {
            HotCornerAction::Off => (),
            HotCornerAction::Launcher => rt.toggle_apps_launcher(Some(display.metrics)),
            HotCornerAction::Desktop | HotCornerAction::TaskView => {
                crate::os_services::thread_pool::submit_mta(move || {
                    let result = if action == HotCornerAction::Desktop {
                        shell_win32::toggle_show_desktop()
                    } else {
                        shell_win32::controls::open_task_view()
                    };
                    if let Err(err) = result {
                        eprintln!("[shell-app] hot corner failed: {err}");
                    }
                });
            }
            HotCornerAction::ControlCenter | HotCornerAction::Notifications => {
                let layout = crate::layout::compute_shell_layout_from_metrics(display.metrics);
                let ctx = PopoverMonitorContext::for_menubar(display.hmonitor, display.metrics,
                    layout, rt.menubar_hwnd_for_monitor(display.hmonitor));
                let anchor_x_dip = layout.monitor_width_dip() - 20.0;
                let trigger = if action == HotCornerAction::ControlCenter {
                    MenuBarPopoverTrigger::ControlCenter { anchor_x_dip }
                } else {
                    MenuBarPopoverTrigger::Clock { anchor_x_dip }
                };
                toggle_menubar_trigger_settled_on_monitor(trigger, ctx, &rt, &popovers, &spotlight);
            }
        }
        false
    });
}

fn tick_dock_and_overlay_surfaces(
    svc: &PollerServices,
    state: &mut PollerLoopState,
    frame: &CursorMotionFrame,
    flags: PollerTickFlags,
) -> u64 {
    let PollerTickFlags {
        now_ms,
        dirty,
        cursor_moved,
        modes_refreshed,
        pending_mm_reconcile,
    } = flags;

    let mb_fs_armed = tick_primary_menubar_fullscreen(
        &mut state.mb_fs,
        PrimaryMenubarFsCtx {
            now_ms,
            mb_fs_exit_delay_ms: frame.mb_fs_exit_delay_ms,
            wake_dwell_ms: frame.wake_dwell_ms,
            game_monitor: state.ecology.game_monitor,
            cursor_opt: frame.cursor_opt,
            mouse_button_down: frame.mouse_button_down,
            mouse_pressed: state.press_seen.swap(false, Ordering::AcqRel) || frame.mouse_button_down,
            layout: &frame.layout,
            runtime: &svc.runtime,
            menubar_compositor: &svc.menubar_compositor,
            popovers: &svc.popovers,
        },
    );

    let topology = svc.runtime.current_monitor_topology();
    if svc.runtime.dock_all_displays.load(Ordering::Acquire)
        && let Ok(mut docks) = svc.secondary_docks.try_lock()
    {
        docks.tick(&svc.runtime, now_ms, frame.cursor_opt, state.ecology.game_monitor,
            frame.mouse_button_down || frame.window_movesize_active, frame.motion_cfg.tunables.dock_maximized_policy);
    }
    tick_dock_migration_and_wake(DockMigrationTickCtx {
        now_ms,
        cursor_opt: frame.cursor_opt,
        raw_mouse_dy_px: frame.raw_mouse_dy_px,
        raw_mouse_is_absolute: frame.raw_mouse_is_absolute,
        mouse_button_down: frame.mouse_button_down,
        window_movesize_active: frame.window_movesize_active,
        user_auto_hide: frame.user_auto_hide,
        reduce_motion: frame.reduce_motion,
        motion_cfg: &frame.motion_cfg,
        topology: &topology,
        runtime: &svc.runtime,
        dock_compositor: &svc.dock_compositor,
        popovers: &svc.popovers,
        apps_launcher: &svc.apps_launcher,
        migration_ctrl: &mut state.migration_ctrl,
        ecology: &mut state.ecology,
        dock_state: &mut state.dock_state,
    });

    let is_migrating = state.migration_ctrl.is_migrating();
    let mb_fs_active = mb_fs_armed
        || state.mb_fs.machine.has_delayed_show()
        || state.mb_fs.machine.is_transitioning();
    let dock_res = tick_dock_fullscreen_and_autohide(
        &mut state.dock_state,
        &DockAutohideTickCtx {
            now_ms,
            app_count: frame.app_count,
            cursor_opt: frame.cursor_opt,
            raw_mouse_dy_px: frame.raw_mouse_dy_px,
            raw_mouse_is_absolute: frame.raw_mouse_is_absolute,
            mouse_button_down: frame.mouse_button_down,
            window_movesize_active: frame.window_movesize_active,
            dock_horiz_speed_dip_per_sec: frame.dock_horiz_speed_dip_per_sec,
            dock_vert_speed_dip_per_sec: frame.dock_vert_speed_dip_per_sec,
            user_auto_hide: frame.user_auto_hide,
            protected_game: state.ecology.game_monitor == Some(svc.runtime.active_dock_monitor()),
            cached_dock_fs: state.ecology.cached_dock_fs,
            cached_should_dodge: state.ecology.cached_should_dodge,
            is_migrating,
            motion_cfg: &frame.motion_cfg,
            topology: &topology,
            runtime: &svc.runtime,
            dock_compositor: &svc.dock_compositor,
            popovers: &svc.popovers,
            apps_launcher: &svc.apps_launcher,
        },
    );
    sync_desktop_widgets_click_through(
        &mut state.hitting_widget_monitors,
        &svc.runtime,
        frame.cursor_opt,
        frame.mouse_button_down,
        false,
    );

    let sec_active = tick_secondary_menubars_fullscreen(SecondaryMenubarsFsCtx {
        now_ms,
        modes_refreshed,
        game_monitor: state.ecology.game_monitor,
        cached_primary_mode: state.ecology.cached_primary_mode,
        cached_monitor_modes: &state.ecology.cached_monitor_modes,
        mb_fs_exit_delay_ms: frame.mb_fs_exit_delay_ms,
        wake_dwell_ms: frame.wake_dwell_ms,
        cursor_opt: frame.cursor_opt,
        mouse_button_down: frame.mouse_button_down,
        runtime: &svc.runtime,
        secondary_menubar_host: &svc.secondary_menubar_host,
    });

    let hi_fast_tick = HomeIndicatorHost::sync_visibility_and_rechecks_unlocked(
        &svc.home_indicator_host,
        &svc.secondary_docks,
        &svc.runtime,
        frame.mono_now_ms,
        frame.cursor_opt,
        state.ecology.game_monitor,
        &state.ecology.cached_fs_monitors,
    );

    let fan_hover_active = tick_window_fan_hover(&WindowFanTickCtx {
        now_ms,
        cursor_opt: frame.cursor_opt,
        is_migrating,
        dock_drag_active: dock_res.dock_drag_active,
        dock_layout: &dock_res.dock_layout,
        dock_scale: dock_res.dock_scale,
        motion_cfg: &frame.motion_cfg,
        runtime: &svc.runtime,
        popovers: &svc.popovers,
    });

    state.last_cursor = frame.cursor_opt;
    let any_active_motion =
        is_migrating || mb_fs_active || dock_res.active_motion || sec_active;
    let active = hi_fast_tick
        || cursor_moved
        || dirty
        || frame.mouse_button_down
        || frame.window_movesize_active
        || svc.volume_hud_visible.load(Ordering::Acquire)
        || state.ecology.topmost_coalescer.has_pending()
        || any_active_motion
        || dock_res.dock_drag_active
        || dock_res.dock_hold_visible
        || fan_hover_active
        || pending_mm_reconcile
        || state.dock_state.pointer_monitor.is_some()
        || state.corners.is_armed();
    if active {
        state.last_activity_ms = now_ms;
        if hi_fast_tick { 10 } else { CURSOR_ACTIVE_TICK_MS }
    } else if now_ms.saturating_sub(state.last_activity_ms) >= 500
        && state.hitting_widget_monitors.is_empty()
        && now_ms >= state.display_burst_until_ms
    {
        CURSOR_QUIET_TICK_MS
    } else {
        CURSOR_IDLE_TICK_MS
    }
}

fn sync_desktop_widgets_click_through(
    hitting_monitors: &mut HashSet<isize>,
    runtime: &ShellRuntime,
    cursor_opt: Option<(i32, i32)>,
    mouse_button_down: bool,
    force_click_through: bool,
) {
    let surfaces = runtime.desktop_widgets_surfaces_snapshot();
    if surfaces.is_empty() {
        hitting_monitors.clear();
        return;
    }
    hitting_monitors.retain(|key| surfaces.iter().any(|(live, _, _)| live == key));
    for (surf_key, wake, handle_opt) in surfaces {
        let hitting = wake.sync_click_through_from_live_cursor(
            cursor_opt,
            mouse_button_down,
            force_click_through,
        );
        let was_hitting = hitting_monitors.contains(&surf_key);
        if was_hitting && !hitting
            && let Some(handle) = handle_opt
        {
            handle.update_if(|st, tx| {
                if st.clear_pointer_hover() {
                    tx.wake_after(Duration::ZERO);
                    true
                } else {
                    false
                }
            });
        }
        if hitting {
            hitting_monitors.insert(surf_key);
        } else {
            hitting_monitors.remove(&surf_key);
        }
    }
}

fn poll_display_change_burst(
    svc: &PollerServices,
    state: &mut PollerLoopState,
    now_ms: u64,
) -> bool {
    // Event-driven `WM_DISPLAYCHANGE` / `WM_DPICHANGED` relayout + DirChangeWatcher
    // `motion_config.json` hot-reload (0 Hz Win32 syscalls when idle).
    let _ = svc.runtime.poll_motion_config_reload();
    let display_dirty = svc.runtime.take_display_dirty();
    if display_dirty || now_ms < state.display_burst_until_ms {
        if display_dirty {
            state.display_burst_until_ms = now_ms.saturating_add(1500);
        }
        let menu_hwnd = svc.runtime.menubar_hwnd();
        if menu_hwnd != 0 && display_layout_needs_refresh(&svc.runtime) {
            state.display_burst_until_ms = now_ms.saturating_add(1500);
            let rt_ui = Arc::clone(&svc.runtime);
            let mc_ui = Arc::clone(&svc.menubar_compositor);
            let dc_ui = Arc::clone(&svc.dock_compositor);
            let pop_ui = Arc::clone(&svc.popovers);
            let sp_ui = Arc::clone(&svc.spotlight);
            let apps_ui = Arc::clone(&svc.apps_launcher);
            svc.runtime.menubar_handle.update(move |mb_state, _| {
                let _stage = enter_ui_stage(UiStage::DisplayChange);
                apply_live_display_layout(
                    mb_state,
                    menu_hwnd,
                    &rt_ui,
                    &mc_ui,
                    &dc_ui,
                    &pop_ui,
                    &sp_ui,
                    &apps_ui,
                    "wm_display_burst",
                );
            });
        }
    }
    display_dirty
}

fn poll_hud_expiry_and_hot_actions(svc: &PollerServices) -> bool {
    // Keep Option/Alt live for open popovers and Clock DND.
    if svc.runtime.is_popover_open() || svc.runtime.is_option_alt_held() {
        svc.runtime.set_option_alt_held(is_alt_key_down());
    }

    // Cancel active Dock drag immediately if Escape is pressed (Dock uses
    // WS_EX_NOACTIVATE so WM_KEYDOWN is not routed to the Dock HWND).
    if svc.runtime.is_dock_drag_active() && is_escape_key_down() {
        svc.runtime.cancel_active_dock_drag();
    }

    // Wake idle 0-FPS primary Dock once a 400 ms debounced multi-monitor reconcile
    // comes due (strictly 1 atomic Acquire load when nothing is pending).
    let pending_mm_reconcile = svc.runtime.has_pending_multi_monitor_reconcile();
    if pending_mm_reconcile
        && svc
            .runtime
            .has_due_multi_monitor_reconcile(monotonic_now_ms())
    {
        svc.runtime.dock_handle.wake();
        svc.runtime.wake_dock_surface();
    }

    // Clear Tahoe mini Volume HUD immediately on expiry (atomic clear & hide; no
    // 250ms translucent fade-out leaving an empty glass box).
    if svc.volume_hud_visible.load(Ordering::Acquire) {
        let now_mono = monotonic_now_ms();
        let hud_ref = Arc::clone(&svc.volume_hud);
        svc.runtime.menubar_handle.update_if(move |state, _| {
            let expired =
                now_mono >= state.volume_hud_deadline_ms || !state.tick_volume_hud(now_mono);
            if expired {
                state.volume_hud_deadline_ms = 0;
                if let Ok(mut hud) = hud_ref.lock() {
                    hud.hide();
                }
                true
            } else {
                false
            }
        });
    }

    pending_mm_reconcile
}

fn sample_cursor_and_motion_frame(
    runtime: &ShellRuntime,
    prev_cursor_speed: &mut Option<(i32, i32, u64)>,
    now_ms: u64,
) -> CursorMotionFrame {
    let layout = runtime.current_layout();
    let dock_layout = runtime.current_dock_layout();
    let dock_scale = (dock_layout.scale as f32).max(0.5);
    let app_count = runtime.dock_entries.read().map(|g| g.len()).unwrap_or(0);

    let cursor_opt = sync_cursor_screen_point();
    let mono_now_ms = monotonic_now_ms();
    if let Some((cx, cy)) = cursor_opt {
        runtime.record_cursor_sample(cx, cy, mono_now_ms);
    }
    let motion_cfg = runtime.current_motion_config();
    let wake_dwell_ms = u64::from(motion_cfg.measured.dock_autohide_delay_ms);
    let reduce_motion = runtime.effective_reduce_motion();
    let mb_fs_exit_delay_ms = if reduce_motion {
        0
    } else {
        u64::from(motion_cfg.measured.menubar_fullscreen_exit_delay_ms)
    };
    let user_auto_hide = runtime.dock_auto_hide_enabled.load(Ordering::Acquire);
    let raw_mouse_dy_px = runtime.take_raw_mouse_dy_px();
    let raw_mouse_is_absolute = runtime.raw_mouse_is_absolute();
    let mouse_button_down = is_any_mouse_button_down();
    let window_movesize_active = is_window_movesize_active();
    let (dock_horiz_speed_dip_per_sec, dock_vert_speed_dip_per_sec) =
        match (cursor_opt, *prev_cursor_speed) {
            (Some(curr_px), Some((px, py, pms))) => {
                let (vx, vy) = compute_cursor_velocity_dip_per_sec(
                    (px, py),
                    pms,
                    curr_px,
                    now_ms,
                    dock_scale.max(0.5),
                );
                (vx.abs(), vy)
            }
            _ => (0.0, 0.0),
        };
    if let Some((cx, cy)) = cursor_opt {
        *prev_cursor_speed = Some((cx, cy, now_ms));
    }

    CursorMotionFrame {
        layout,
        app_count,
        cursor_opt,
        mono_now_ms,
        motion_cfg,
        wake_dwell_ms,
        mb_fs_exit_delay_ms,
        reduce_motion,
        user_auto_hide,
        raw_mouse_dy_px,
        raw_mouse_is_absolute,
        mouse_button_down,
        window_movesize_active,
        dock_horiz_speed_dip_per_sec,
        dock_vert_speed_dip_per_sec,
    }
}
