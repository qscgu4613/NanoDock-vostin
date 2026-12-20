//! Discrete window ecology tracking, per-monitor fullscreen/maximized mode caching,
//! coalesced topmost reassertion, and monitor-local game protection.

use std::collections::{BTreeMap, HashSet};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

use shell_ui::{MenuBarBackdropMode, MotionConfig};
use shell_win32::{
    MonitorWindowMode,
    is_foreground_location_dirty, query_active_focus_monitor,
    take_external_foreground_zorder_dirty, take_foreground_location_dirty,
};
use shell_win32::window_tracker::{
    FullscreenWatch, probe_foreground_window_mode_with_maximized, query_monitor_window_snapshot,
};

use crate::multi_monitor::{
    ForegroundLocationTracker, ForegroundLocationUpdate, resolve_menubar_backdrop_mode,
};
use crate::state::{ShellRuntime, TopmostReassertCoalescer};

use super::super::dock_compositor::{
    keep_open_popover_above_dock, reassert_non_fullscreen_menubars_topmost,
    reassert_visible_home_indicators_topmost,
};
use super::super::menubar_compositor::MenuBarCompositorState;

const FOREGROUND_LOCATION_COOLDOWN_MS: u64 = 120;

pub(super) struct WindowEcologyState {
    pub(super) initial_modes_seeded: bool,
    pub(super) last_fg_location_probe_ms: Option<u64>,
    pub(super) fg_location_tracker: ForegroundLocationTracker,
    pub(super) topmost_coalescer: TopmostReassertCoalescer,
    pub(super) cached_monitor_modes: BTreeMap<isize, MonitorWindowMode>,
    pub(super) cached_primary_mode: MonitorWindowMode,
    pub(super) cached_dock_mode: MonitorWindowMode,
    pub(super) cached_dock_fs: bool,
    pub(super) cached_fs_vec: Vec<isize>,
    pub(super) cached_fs_monitors: HashSet<isize>,
    pub(super) cached_menubar_mode: MenuBarBackdropMode,
    pub(super) game_monitor: Option<isize>,
    fullscreen_watch: FullscreenWatch,
    next_watch_ms: u64,
    pub(super) cached_should_dodge: bool,
}

impl WindowEcologyState {
    pub(super) fn new() -> Self {
        Self {
            initial_modes_seeded: false,
            last_fg_location_probe_ms: None,
            fg_location_tracker: ForegroundLocationTracker::new(),
            topmost_coalescer: TopmostReassertCoalescer::new(),
            cached_monitor_modes: BTreeMap::new(),
            cached_primary_mode: MonitorWindowMode::NormalFloating,
            cached_dock_mode: MonitorWindowMode::NormalFloating,
            cached_dock_fs: false,
            cached_fs_vec: Vec::new(),
            cached_fs_monitors: HashSet::new(),
            cached_menubar_mode: MenuBarBackdropMode::TahoeTransparent,
            game_monitor: None,
            fullscreen_watch: FullscreenWatch::default(),
            next_watch_ms: 0,
            cached_should_dodge: false,
        }
    }

    pub(super) fn refresh_modes_tick(
        &mut self,
        runtime: &ShellRuntime,
        now_ms: u64,
        cursor_opt: Option<(i32, i32)>,
        discrete_due: bool,
        window_movesize_active: bool,
        menubar_compositor: &Arc<Mutex<MenuBarCompositorState>>,
    ) -> bool {
        let mut modes_refreshed = false;
        let watch_due = !self.cached_fs_monitors.is_empty() && now_ms >= self.next_watch_ms;
        if discrete_due || watch_due {
            self.next_watch_ms = now_ms.saturating_add(1_000);
        }
        if discrete_due || (watch_due && self.fullscreen_watch.is_stale()) {
            self.initial_modes_seeded = true;
            self.last_fg_location_probe_ms = Some(now_ms);
            let _ = take_foreground_location_dirty();
            let own_hwnds = runtime.own_hwnds_vec();
            self.query_and_cache_all_modes(runtime, &own_hwnds);
            let focus_hmon = query_active_focus_monitor(&own_hwnds, cursor_opt);
            if focus_hmon != 0 {
                runtime.set_active_focus_monitor(focus_hmon);
            }
            self.fg_location_tracker.seed_focus_monitor(focus_hmon);
            modes_refreshed = true;
        } else if !window_movesize_active
            && is_foreground_location_dirty()
            && self
                .last_fg_location_probe_ms
                .is_none_or(|prev| now_ms.saturating_sub(prev) >= FOREGROUND_LOCATION_COOLDOWN_MS)
            && take_foreground_location_dirty()
        {
            modes_refreshed = self.probe_foreground_location_mode(runtime, now_ms);
        }

        if modes_refreshed {
            self.sync_primary_modes_and_menubar_backdrop(runtime, menubar_compositor);
            for (_key, wake, _) in runtime.desktop_widgets_surfaces_snapshot() {
                let dw_hwnd = wake.hwnd();
                if dw_hwnd != 0
                    && wake.is_expected_visible()
                    && shell_compositor::is_desktop_widgets_zorder_misplaced(dw_hwnd)
                {
                    let _ = shell_compositor::post_desktop_widgets_zorder_sync(dw_hwnd);
                }
            }
        }
        modes_refreshed
    }

    fn query_and_cache_all_modes(&mut self, runtime: &ShellRuntime, own_hwnds: &[isize]) {
        let snapshot = query_monitor_window_snapshot(own_hwnds);
        self.game_monitor = snapshot.game_monitor;
        self.fullscreen_watch = snapshot.fullscreen_watch;
        runtime.set_tray_covering_windows(snapshot.tray_covering_windows);
        let mode_map = snapshot.modes;
        let fs_vec: Vec<isize> = mode_map
            .iter()
            .filter_map(|(&hmon, &mode)| mode.is_fullscreen().then_some(hmon))
            .collect();
        self.cached_fs_monitors = fs_vec.iter().copied().collect();
        runtime.set_fullscreen_monitors(fs_vec.clone());
        runtime.set_monitor_window_modes(&mode_map);
        self.cached_fs_vec = fs_vec;
        self.cached_monitor_modes = mode_map;
    }

    fn probe_foreground_location_mode(&mut self, runtime: &ShellRuntime, now_ms: u64) -> bool {
        self.last_fg_location_probe_ms = Some(now_ms);
        let own_hwnds = runtime.own_hwnds_vec();
        let Some((fg_hwnd, fg_hmon, next_mode, maximized)) =
            probe_foreground_window_mode_with_maximized(&own_hwnds)
        else {
            return false;
        };
        runtime.set_active_focus_monitor(fg_hmon);
        match self
            .fg_location_tracker
            .on_probe(fg_hwnd, fg_hmon, next_mode)
        {
            ForegroundLocationUpdate::SingleMonitor { hmonitor, mode } => {
                // Rebuild the HWND watch and executable identity together on F11 transitions.
                if mode.is_fullscreen() || self.cached_fs_monitors.contains(&hmonitor) {
                    if self.cached_monitor_modes.get(&hmonitor) == Some(&mode)
                        && !self.fullscreen_watch.is_stale()
                    {
                        return false;
                    }
                    self.query_and_cache_all_modes(runtime, &own_hwnds);
                    return true;
                }
                let coverage_changed = runtime.update_tray_covering_window(fg_hwnd, hmonitor, maximized);
                if self.cached_monitor_modes.get(&hmonitor).copied() == Some(mode) {
                    return coverage_changed;
                }
                self.cached_monitor_modes.insert(hmonitor, mode);
                runtime.update_single_monitor_window_mode(hmonitor, mode);
                true
            }
            ForegroundLocationUpdate::RelocatedAcrossMonitors { .. } => {
                self.query_and_cache_all_modes(runtime, &own_hwnds);
                true
            }
        }
    }

    fn sync_primary_modes_and_menubar_backdrop(
        &mut self,
        runtime: &ShellRuntime,
        menubar_compositor: &Arc<Mutex<MenuBarCompositorState>>,
    ) {
        let primary_hmon = runtime.primary_monitor_id();
        let primary_mode = self
            .cached_monitor_modes
            .get(&primary_hmon)
            .copied()
            .unwrap_or_else(|| {
                if primary_hmon == 0 {
                    self.cached_monitor_modes
                        .values()
                        .copied()
                        .find(|m| m.is_fullscreen())
                        .unwrap_or(MonitorWindowMode::NormalFloating)
                } else {
                    MonitorWindowMode::NormalFloating
                }
            });
        self.cached_primary_mode = primary_mode;

        let desired_menubar_mode = resolve_menubar_backdrop_mode(
            primary_mode,
            primary_mode,
            runtime.effective_reduce_transparency(),
        );
        if desired_menubar_mode != self.cached_menubar_mode {
            self.cached_menubar_mode = desired_menubar_mode;
            runtime.menubar_handle.update_if(move |state, _| {
                if state.backdrop_mode != desired_menubar_mode {
                    state.backdrop_mode = desired_menubar_mode;
                    true
                } else {
                    false
                }
            });
            if let Ok(comp) = menubar_compositor.lock() {
                let _ = comp.post_state_updated();
            }
        }
    }

    pub(super) fn update_topmost(
        &mut self,
        runtime: &ShellRuntime,
        now_ms: u64,
        dirty: bool,
        window_movesize_active: bool,
    ) {
        if window_movesize_active || runtime.is_screenshot_yield_active() {
            return;
        }
        // Coalesce bursts of `EVENT_SYSTEM_FOREGROUND` / `EVENT_SYSTEM_MINIMIZESTART` /
        // `EVENT_SYSTEM_MINIMIZEEND` arriving within `< 16 ms` into a single topmost check.
        // Each call passes through `shell_compositor::needs_topmost_raise` (`0` SetWindowPos
        // when already above all non-Topmost external windows).
        if take_external_foreground_zorder_dirty() || dirty {
            self.topmost_coalescer.note_event(now_ms);
        }
        if self.topmost_coalescer.take_due(now_ms) {
            reassert_non_fullscreen_menubars_topmost(runtime);
            reassert_visible_home_indicators_topmost(runtime);
            keep_open_popover_above_dock(runtime);
        }
    }

    pub(super) fn update_dock_dodge(
        &mut self,
        runtime: &ShellRuntime,
        motion_cfg: &MotionConfig,
        monitor: isize,
    ) {
        self.cached_dock_mode = if monitor == 0 {
            self.cached_primary_mode
        } else {
            self.cached_monitor_modes.get(&monitor).copied().unwrap_or_default()
        };
        self.cached_dock_fs = self.cached_dock_mode.is_fullscreen();
        self.cached_should_dodge = runtime.should_dodge_dock_on_monitor(
            monitor,
            self.cached_dock_mode,
            motion_cfg.tunables.dock_maximized_policy,
        );
        runtime
            .dock_dodge_active
            .store(self.cached_should_dodge, Ordering::Release);
    }
}
