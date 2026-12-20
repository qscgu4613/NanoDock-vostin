//! Standalone NanoMonitor Rune `WindowSpec` builder with Liquid Glass `OpticalCompositor`,
//! `.windowless().release_gpu_when_closed()`, and lifecycle wake/sleep wiring.

use std::sync::Arc;

use rune::{AnyWindowSpec, AppSpec, WindowSpec};
use shell_ui::monitor::{NanoMonitorState, ProcessViewMode, SIZE, view};

use crate::app::bootstrap::extract_win32_hwnd;
use crate::app::standalone;
use crate::state::ShellRuntime;

use super::actions::handle_monitor_action;
use super::mapper::{map_governor_view, tab_from_pref_index};
use super::scenes::SCENES;
use super::service::MonitorService;
use super::takeover::query_live_takeover_state;

/// Resolves the registered [`MonitorService`] from `runtime`.
pub(super) fn resolve_monitor_service(runtime: &ShellRuntime) -> Option<&MonitorService> {
    std::sync::OnceLock::get(&runtime.monitor_service_ctrl)?.downcast_ref::<MonitorService>()
}

/// Builds the standalone `"monitor"` [`AnyWindowSpec`] backed by `shell_ui::monitor::view`.
pub fn window_spec(
    runtime: &Arc<ShellRuntime>,
    visible: bool,
    open_on_start: bool,
) -> AnyWindowSpec {
    let initial_mon = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .preferences
        .nano_monitor
        .clone();
    let mut service = MonitorService::new(initial_mon, runtime.is_headless, open_on_start);
    service.bind_windows(runtime.monitor_windows.clone());
    service.attach_runtime(runtime);
    let service = Arc::new(service);
    register_service_hooks(runtime, &service);
    let weak = Arc::downgrade(runtime);
    let sampler = service.clone();
    let _ = runtime.new_monitor_cb.set(Arc::new(move |tab| {
        let Some(rt) = weak.upgrade() else { return };
        let ui = rt.menubar_handle.clone();
        let service = sampler.clone();
        ui.update(move |_, _| {
            rune::open_window(monitor_spec(&rt, &service, true, tab, false)).focus();
        });
    }));
    monitor_spec(runtime, &service, visible, None, true).boxed()
}

fn monitor_spec(
    runtime: &Arc<ShellRuntime>,
    service: &Arc<MonitorService>,
    visible: bool,
    tab: Option<shell_ui::monitor::MonitorTab>,
    primary: bool,
) -> WindowSpec<NanoMonitorState> {
    let spec = AppSpec {
        scenes: SCENES,
        ..AppSpec::new("NanoMonitor", SIZE, NanoMonitorState::default, view)
    };
    let mut opts = standalone::options(runtime, SIZE, (860.0, 560.0), visible, 0);
    let count = runtime.monitor_windows.lock().unwrap_or_else(|e| e.into_inner()).len();
    let key = crate::settings_window::window_key("monitor", primary, count, &mut opts);
    let mut initial = build_initial_state(runtime, key.clone());
    if let Some(tab) = tab {
        initial.active_tab = tab;
        initial.sort_col = tab.default_sort_column();
    }
    let initial_tab = initial.active_tab;
    let mut app = standalone::app(spec).init(move || initial);

    let handle = app.handle();
    apply_initial_font(runtime, &handle);
    if primary {
        let _ = runtime.monitor_window.set(handle.clone());
    }
    if !runtime.is_headless {
        let rt_open = Arc::clone(runtime);
        let svc_open = Arc::clone(service);
        let rt_closed = Arc::clone(runtime);
        let svc_closed = Arc::clone(service);
        let tracked = Arc::new(std::sync::atomic::AtomicIsize::new(0));
        let released = tracked.clone();
        if primary {
            app = app.windowless().release_gpu_when_closed();
        }
        app = app
            .on_focus(|_, focused, tx| {
                if focused && let Some(key) = tx.window_key() {
                    standalone::record_focus_window(key);
                }
            })
            .on_window(move |window| {
            if let Some(hwnd) = extract_win32_hwnd(window) {
                let previous = tracked.swap(hwnd, std::sync::atomic::Ordering::AcqRel);
                if previous != 0 && previous != hwnd {
                    svc_open.closed(window.key(), previous);
                    shell_win32::unregister_own_app_window(previous);
                    rt_open.notify_stage_manager_own_app_closed(previous);
                }
                standalone::prepare_window(hwnd);
                shell_win32::register_own_app_window(hwnd,
                    shell_win32::OwnAppWindowSpec::new(shell_win32::OWN_APP_ID_MONITOR, "NanoMonitor"));
                standalone::register_focus_window(window.key(), hwnd);
                rt_open.request_tracker_refresh(false);
                rt_open.notify_stage_manager_own_app_shown(hwnd);
                svc_open.opened(window.key(), hwnd, handle.clone(), initial_tab);
                let admin = *rt_open.monitor_authorization.lock().unwrap_or_else(|e| e.into_inner());
                handle.update(move |state, _| {
                    state.sync_admin_authorization(admin.enabled, admin.pending, None);
                });
            }
        }).on_window_released(move |window| {
            let prev = released.swap(0, std::sync::atomic::Ordering::AcqRel);
            if prev != 0 {
                standalone::unregister_focus_window(window.key(), prev);
                shell_win32::unregister_own_app_window(prev);
                rt_closed.request_tracker_refresh(false);
                rt_closed.notify_stage_manager_own_app_closed(prev);
                svc_closed.closed(window.key(), prev);
            }
        });
    }
    WindowSpec::from_app(key, app).options(opts)
}

fn register_service_hooks(runtime: &ShellRuntime, service: &Arc<MonitorService>) {
    let _ = runtime
        .monitor_service_ctrl
        .set(Arc::clone(service) as Arc<dyn std::any::Any + Send + Sync>);

    let svc_prefs = Arc::downgrade(service);
    let _ = runtime.monitor_prefs_sync_cb.set(Arc::new(move |prefs| {
        if let Some(svc) = svc_prefs.upgrade() {
            svc.apply_preferences(prefs);
        }
    }));

    let svc_open = Arc::downgrade(service);
    let _ = runtime
        .monitor_open_sync_cb
        .set(Arc::new(move |open, tab| {
            if let Some(svc) = svc_open.upgrade() {
                if let Some(t) = tab {
                    svc.set_active_tab("monitor", t);
                }
                svc.set_window_open(open);
            }
        }));

    let svc_shut = Arc::downgrade(service);
    let _ = runtime.monitor_shutdown_cb.set(Arc::new(move || {
        if let Some(svc) = svc_shut.upgrade() {
            svc.shutdown();
        }
    }));
}

fn build_initial_state(runtime: &Arc<ShellRuntime>, key: String) -> NanoMonitorState {
    let prefs = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .preferences
        .clone();
    let mon = &prefs.nano_monitor;
    let active_tab = tab_from_pref_index(mon.default_tab);
    let proc_view_mode = if mon.default_tree_view {
        ProcessViewMode::Tree
    } else if mon.default_group_by_app {
        ProcessViewMode::Grouped
    } else {
        ProcessViewMode::Flat
    };
    let (ifeo_enabled, takeover_status) = if runtime.is_headless {
        (mon.replace_system_taskmgr_ifeo, Default::default())
    } else {
        query_live_takeover_state(mon.intercept_ctrl_shift_esc)
    };
    let rt_weak = Arc::downgrade(runtime);
    NanoMonitorState {
        locale: runtime.locale(),
        dark: runtime.effective_dark_theme(),
        reduce_transparency: runtime.effective_reduce_transparency(),
        reduce_motion: runtime.effective_reduce_motion(),
        tiled_sidebar: prefs.tiled_sidebar,
        window_active: true,
        sample_interval_ms: mon.sample_interval_ms,
        paused: false,
        highlight_single_core_spike: mon.highlight_single_core_spike,
        confirm_before_kill: mon.confirm_before_kill,
        show_system_processes: mon.show_system_processes,
        show_bottom_charts: mon.show_bottom_charts,
        active_tab,
        proc_view_mode,
        tree_mode: proc_view_mode == ProcessViewMode::Tree,
        heat_shading: mon.show_heat_shading,
        device_drawer_open: mon.show_device_drawer,
        sort_col: active_tab.default_sort_column(),
        governor: map_governor_view(mon, &shell_sysmon::GovernorStateSnapshot::default()),
        takeover_status,
        ifeo_enabled,
        ctrl_shift_esc_hook_enabled: mon.intercept_ctrl_shift_esc,
        on_action: Some(Arc::new(move |action| {
            if let Some(rt) = rt_weak.upgrade() {
                handle_monitor_action(action, &rt, &key);
            }
        })),
        ..NanoMonitorState::default()
    }
}

fn apply_initial_font(runtime: &ShellRuntime, handle: &rune::AppHandle<NanoMonitorState>) {
    let font_id = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .preferences
        .font;
    if font_id != 0 {
        let font = match font_id {
            1 => "Segoe UI",
            2 => "Microsoft YaHei",
            _ => "system-ui",
        };
        handle.update(move |_, tx| tx.set_font_families(font, "Consolas"));
    }
}
