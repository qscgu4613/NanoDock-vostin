//! Rune `App` / `AppSpec` builders for primary and overlay windows plus `ShellRuntime` wiring.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use rune::{App, AppHandle, AppSpec, Display};
use shell_ui::dock::DockOrientation;
use shell_ui::{
    AppsLauncherState, DockBoundsDip, DockCallbacks, DockLayoutConfig, DockState,
    MenuBarCallbacks, MenuBarState, PopoverState,
    SpotlightState, ToastBannerState, UiLocale, menubar_poll, menubar_view,
};
use shell_win32::{
    AsyncDockIconLoader, DockAppEntry, ExplorerGuard, IconOverrideStore, PinStore, RecentAppStore,
    ShellSettingsStore, SpotlightIndexer, TrayIconEntry, emergency_restore_all,
    enumerate_notify_icon_settings, resolve_downloads_folder,
};

use crate::app::bootstrap::{
    build_fallback_demo_items, build_fast_initial_dock_entries_with_recents,
    build_fast_initial_menubar_state, build_initial_dock_entries_with_recents,
    build_initial_menubar_state, dock_scene_hover, dock_scene_hover_multi_dark,
    dock_scene_hover_multi_light, dock_scene_hover_multi_rt, menubar_scene_battery_80_on_battery,
    menubar_scene_battery_full_charging, select_primary_display,
};
use crate::app::dock_compositor::{
    DOCK_COMPOSITOR_SLOT, DOCK_LIVE_MONITOR_WIDTH_DIP_BITS, PendingDockReposition,
    current_dock_vsync_dpi, enqueue_dock_reposition, publish_dock_vsync_dpi,
    publish_live_dock_monitor_width_dip, shell_dock_poll, shell_dock_view,
};
use crate::app::menubar_compositor::MENUBAR_COMPOSITOR_SLOT;
use crate::app::safety::sync_wgpu_ready_metric;
use crate::layout::ShellWindowLayout;
use crate::popovers::{ToastBannerController, VolumeHudController, build_toast_banner_callbacks};
use crate::startup_metrics;
use crate::state::{ShellRuntime, UiIconStore, sync_apps_launcher_pin};
use crate::watchdog::{UiStage, enter_ui_stage, record_ui_heartbeat};

use super::host_bundle::ShellHostBundle;
use super::overlay_apps::{OverlayAppsBundle, build_secondary_overlay_apps};
use super::startup::StartupLaunchConfig;

/// Constructed Rune window apps, handles, secondary controllers, and `ShellRuntime` ready
/// for callback wiring and `WindowSpec` assembly.
pub(super) struct ShellSurfaceApps {
    pub(super) layout: ShellWindowLayout,
    pub(super) icon_store: Arc<UiIconStore>,
    pub(super) dock_app: App<DockState>,
    pub(super) dock_handle: AppHandle<DockState>,
    pub(super) menubar_app: App<MenuBarState>,
    pub(super) menubar_handle: AppHandle<MenuBarState>,
    pub(super) popover_app: App<PopoverState>,
    pub(super) popover_handle: AppHandle<PopoverState>,
    pub(super) popover_size_dip: (f32, f32),
    pub(super) spotlight_app: App<SpotlightState>,
    pub(super) spotlight_handle: AppHandle<SpotlightState>,
    pub(super) apps_launcher_app: App<AppsLauncherState>,
    pub(super) apps_launcher_handle: AppHandle<AppsLauncherState>,
    pub(super) volume_hud_app: App<PopoverState>,
    pub(super) volume_hud_controller: Arc<Mutex<VolumeHudController>>,
    pub(super) volume_hud_visible: Arc<AtomicBool>,
    pub(super) toast_banner_app: Option<App<ToastBannerState>>,
    pub(super) toast_banner_controller: Option<Arc<Mutex<ToastBannerController>>>,
    pub(super) desktop_widgets_app: App<shell_ui::widget_renderer::DesktopWidgetsState>,
    pub(super) desktop_widgets_handle: AppHandle<shell_ui::widget_renderer::DesktopWidgetsState>,
    pub(super) desktop_widgets_controller: Arc<Mutex<crate::widgets::DesktopWidgetsController>>,
    pub(super) runtime: Arc<ShellRuntime>,
}

struct InitialDockPrep {
    layout: ShellWindowLayout,
    icon_store: Arc<UiIconStore>,
    initial_entries: Vec<DockAppEntry>,
    pin_store: PinStore,
    settings_store: ShellSettingsStore,
    initial_dock_size_dip: (f32, f32),
    initial_dock_state: DockState,
}

/// Restores Explorer, AppBar, tray tap, and `NOC_GLOBAL_SETTING_TOASTS_ENABLED` synchronously
/// when a primary shell surface (`menubar` or `dock`) receives `WM_CLOSE` (e.g. `taskkill /PID`
/// or `Alt+F4`), then quits the multi-window Rune loop so `.windowless()` helper hosts
/// (`keep_running = true`) never keep the process alive headless.
fn on_primary_shell_window_close<S>(_state: &mut S, tx: &mut rune::Tx) {
    shell_win32::log_warn(format!(
        "primary shell surface received WM_CLOSE (pid={}); restoring Explorer and quitting",
        std::process::id()
    ));
    emergency_restore_all();
    tx.quit();
}

/// Idempotent quit-hook restoration guard covering programmatic/user quit paths.
///
/// NOTE: On Windows, Rune invokes `App::on_quit` during `WM_QUERYENDSESSION` (including Restart
/// Manager `ENDSESSION_CLOSEAPP` probes from installers/updaters) *before* the OS commits to
/// ending the process (`QuitReason::SessionEnd`). Restoring Explorer, keyboard hooks, and folder
/// associations during `WM_QUERYENDSESSION` would leave a still-running NanoDock process in a
/// silently stripped state if `WM_ENDSESSION(FALSE)` cancels or never follows. Real session end
/// (`WM_ENDSESSION(TRUE)`) triggers `Effect::CloseAndExit`, returning from `try_run_windows_with_args`
/// where `main()` and `Drop for ExplorerGuard` run `emergency_restore_all()` synchronously.
fn on_primary_shell_window_quit<S>(_state: &mut S, _tx: &mut rune::Tx) {
    let reason = rune::quit_reason();
    if reason == Some(rune::QuitReason::SessionEnd) {
        shell_win32::log_warn(format!(
            "primary shell surface received SessionEnd quit hook (pid={}); deferring restore until actual exit",
            std::process::id()
        ));
        return;
    }
    shell_win32::log_warn(format!(
        "primary shell surface running on_quit (pid={}, reason={reason:?}); restoring Explorer",
        std::process::id()
    ));
    emergency_restore_all();
}

/// Builds all Rune `App` instances, initializes [`ShellRuntime`], syncs motion/accessibility
/// defaults, and binds primary compositor hooks.
#[allow(clippy::too_many_arguments)]
pub(super) fn build_shell_surface_apps(
    displays: &[Display],
    is_headless: bool,
    launch_cfg: &StartupLaunchConfig,
    settings_store: ShellSettingsStore,
    initial_locale: UiLocale,
    initial_dock_auto_hide: bool,
    explorer_guard_for_frame0: Option<Weak<ExplorerGuard>>,
    hide_taskbars_on_frame0: fn(&ExplorerGuard) -> bool,
    hosts: &ShellHostBundle,
) -> ShellSurfaceApps {
    let prefs=&settings_store.settings().preferences;
    let fps=shell_win32::dpi::capped_refresh_rate(prefs.refresh_rate,0) as f32;
    shell_ui::tokens::configure_tray_height(prefs.tray_height);
    shell_ui::tokens::configure_scale(prefs.scale);
    let dock_prep = prepare_initial_dock_state(
        displays,
        is_headless,
        launch_cfg,
        settings_store,
        initial_locale,
        hosts,
    );
    let initial_dock_size_dip = dock_prep.initial_dock_size_dip;
    let layout = dock_prep.layout;
    let icon_store = Arc::clone(&dock_prep.icon_store);

    let explorer_guard_for_runtime = explorer_guard_for_frame0.clone();
    let (dock_app, dock_handle) = build_dock_app(
        is_headless,
        launch_cfg.want_hide_taskbar,
        initial_dock_size_dip,
        dock_prep.initial_dock_state,
        explorer_guard_for_frame0,
        hide_taskbars_on_frame0,
        hosts,
    );
    let (menubar_app, menubar_handle, seeded_tray) = build_menubar_app(
        is_headless,
        launch_cfg,
        layout,
        initial_locale,
        &icon_store,
        hosts,
    );
    let dock_app = dock_app.ambient_fps(fps);
    let menubar_app = menubar_app.ambient_fps(fps);
    let apps_launcher_initial_size_dip = if !is_headless {
        (
            shell_ui::APPS_LAUNCHER_WIDTH_DIP + shell_ui::POPOVER_SHADOW_MARGIN_DIP * 2.0,
            shell_ui::APPS_LAUNCHER_HEIGHT_DIP + shell_ui::POPOVER_SHADOW_MARGIN_DIP * 2.0,
        )
    } else {
        (
            shell_ui::APPS_LAUNCHER_WIDTH_DIP,
            shell_ui::APPS_LAUNCHER_HEIGHT_DIP,
        )
    };
    let overlays = build_secondary_overlay_apps(
        is_headless,
        launch_cfg,
        initial_locale,
        apps_launcher_initial_size_dip,
        hosts,
    );

    let runtime = create_and_bind_runtime(
        is_headless,
        launch_cfg,
        dock_prep.layout,
        Arc::clone(&icon_store),
        dock_handle.clone(),
        menubar_handle.clone(),
        overlays.popover_handle.clone(),
        overlays.spotlight_handle.clone(),
        dock_prep.initial_entries,
        dock_prep.pin_store,
        dock_prep.settings_store,
        initial_locale,
        initial_dock_auto_hide,
        seeded_tray,
        &overlays,
        hosts,
    );
    if let Some(eg_weak) = explorer_guard_for_runtime {
        runtime.set_taskbar_visibility_sync(Arc::new(move |hide| {
            if let Some(eg) = eg_weak.upgrade() {
                let _ = eg.set_taskbar_hidden(hide);
            }
        }));
    }
    let (desktop_widgets_app, desktop_widgets_handle, desktop_widgets_controller) =
        crate::widgets::init_desktop_widgets_surface(
            is_headless,
            launch_cfg.is_virtual_desktop,
            launch_cfg.widget_dev,
            layout,
            &runtime,
        );

    ShellSurfaceApps {
        layout,
        icon_store,
        dock_app,
        dock_handle,
        menubar_app,
        menubar_handle,
        popover_app: overlays.popover_app.ambient_fps(fps),
        popover_handle: overlays.popover_handle,
        popover_size_dip: overlays.popover_size_dip,
        spotlight_app: overlays.spotlight_app.ambient_fps(fps),
        spotlight_handle: overlays.spotlight_handle,
        apps_launcher_app: overlays.apps_launcher_app.ambient_fps(fps),
        apps_launcher_handle: overlays.apps_launcher_handle,
        volume_hud_app: overlays.volume_hud_app.ambient_fps(fps),
        volume_hud_controller: overlays.volume_hud_controller,
        volume_hud_visible: overlays.volume_hud_visible,
        toast_banner_app: overlays.toast_banner_app.map(|app| app.ambient_fps(fps)),
        toast_banner_controller: overlays.toast_banner_controller,
        desktop_widgets_app: desktop_widgets_app.ambient_fps(fps),
        desktop_widgets_handle,
        desktop_widgets_controller,
        runtime,
    }
}

fn prepare_initial_dock_state(
    displays: &[Display],
    is_headless: bool,
    launch_cfg: &StartupLaunchConfig,
    settings_store: ShellSettingsStore,
    initial_locale: UiLocale,
    hosts: &ShellHostBundle,
) -> InitialDockPrep {
    let base_layout = select_primary_display(displays);
    let icon_store = if is_headless {
        Arc::new(UiIconStore::default())
    } else {
        Arc::new(UiIconStore::with_async_loader(Arc::new(
            AsyncDockIconLoader::start_default(),
        )))
    };
    let initial_settings = settings_store.settings().clone().normalized();
    let mut pin_store = PinStore::load_or_seed_for_source(initial_settings.preferences.dock_source);
    let prefs=&initial_settings.preferences;
    shell_ui::tokens::configure_spacing(prefs.spacing,prefs.tray_spacing,prefs.dock_offset);
    *icon_store.dock_style.lock().unwrap_or_else(|e|e.into_inner())=(initial_settings.preferences.dark_tiles,initial_settings.preferences.mac_icons);
    icon_store.set_launcher_tile_style(
        initial_settings.icon_tiles,
        initial_settings.preferences.dark_tiles,
    );
    if !is_headless {
        let _ = sync_apps_launcher_pin(
            &mut pin_store,
            initial_settings.show_apps_launcher,
            initial_locale,
        );
    }
    let initial_recent_store = if is_headless {
        RecentAppStore::load_or_empty_at(std::env::temp_dir().join(format!(
            "rune_shell_headless_init_recents_{}.json",
            std::process::id()
        )))
    } else {
        RecentAppStore::load_or_empty()
    };
    let initial_override_store = if is_headless {
        IconOverrideStore::load_or_empty_at(std::env::temp_dir().join(format!(
            "rune_shell_headless_init_overrides_{}.json",
            std::process::id()
        )))
    } else {
        IconOverrideStore::load_or_empty()
    };

    let (initial_entries, initial_recent_ids) = if is_headless {
        build_initial_dock_entries_with_recents(
            &pin_store,
            &initial_recent_store,
            initial_settings.show_recents,
        )
    } else {
        build_fast_initial_dock_entries_with_recents(
            &pin_store,
            &initial_recent_store,
            initial_settings.show_recents,
        )
    };
    let initial_pinned_count = initial_entries.iter().filter(|e| e.is_pinned).count();
    let initial_dock_cfg = DockLayoutConfig {
        base_icon_dip: initial_settings.dock_icon_size_dip as f32,
        max_scale: initial_settings.dock_magnify_percent as f32 / 100.0,
        pinned_count: initial_pinned_count,
        trailing_utility_count: if initial_settings.downloads_stack { 2 } else { 1 },
    };
    let layout = if is_headless {
        base_layout.with_dock_scale_metrics_for_layout(initial_entries.len(), initial_dock_cfg)
    } else {
        base_layout.with_edge(initial_settings.dock_position).with_dock_layout_config(initial_entries.len(), initial_dock_cfg)
    };
    let initial_items = if initial_entries.is_empty() && is_headless {
        build_fallback_demo_items()
    } else {
        icon_store.build_dock_items_with_options(
            &initial_entries,
            initial_settings.icon_tiles,
            Some(&initial_override_store),
        )
    };
    icon_store.set_utility_icons(&initial_override_store);
    let initial_downloads_path =
        resolve_downloads_folder(initial_settings.downloads_folder.as_deref());
    let initial_downloads_stack = icon_store.build_downloads_stack_view(
        initial_settings.downloads_stack,
        initial_downloads_path.as_deref(),
        initial_locale,
    );

    let initial_dock_size_dip = if is_headless && !launch_cfg.is_virtual_desktop {
        launch_cfg.requested_size_dip.unwrap_or(layout.dock_size_dip)
    } else {
        layout.dock_size_dip
    };

    // Dynamic Dock squircle bounds mirror (live `HostBackdrop` commits post-Present in
    // `.on_frame_drawn`, while `InteractiveHitRegions` updates lockstep on every frame).
    let dock_comp_for_bounds = Arc::clone(&hosts.dock_compositor);
    let on_bounds_changed = Arc::new(move |bounds: DockBoundsDip| {
        let _stage = enter_ui_stage(UiStage::BoundsSync);
        if let Ok(mut comp) = dock_comp_for_bounds.lock() {
            comp.record_bounds_from_callback(bounds);
        }
    });
    let dock_comp_for_anim = Arc::clone(&hosts.dock_compositor);
    let on_animation_active = Arc::new(move |active: bool| {
        if let Ok(comp) = dock_comp_for_anim.lock() {
            comp.set_anim_timer_active(active);
        }
    });

    let initial_dock_callbacks = DockCallbacks {
        on_bounds_changed: Some(on_bounds_changed),
        on_animation_active: Some(on_animation_active),
        ..Default::default()
    };
    let initial_monitor_width_dip = if is_headless && !launch_cfg.is_virtual_desktop {
        launch_cfg
            .requested_size_dip
            .map(|(w, _)| w)
            .unwrap_or(layout.monitor_width_dip())
    } else {
        publish_live_dock_monitor_width_dip(layout.dock_axis_extent());
        layout.dock_axis_extent()
    };
    let mut initial_dock_state =
        DockState::new(initial_items, initial_dock_callbacks, initial_dock_size_dip);
    initial_dock_state.blur_percent = initial_settings.preferences.effective_dock_blur();
    initial_dock_state.glass_tinted =
        initial_settings.glass_style == shell_win32::dock_store::GlassStyle::Tinted;
    initial_dock_state.frosted = initial_settings.preferences.frosted;
    initial_dock_state.set_orientation(layout.dock_orientation());
    initial_dock_state.set_window_size(initial_dock_size_dip.0, initial_dock_size_dip.1);
    initial_dock_state.set_external_cursor_sampling(!is_headless);
    initial_dock_state.set_monitor_width_dip(initial_monitor_width_dip);
    initial_dock_state.set_base_icon_size_dip(initial_dock_cfg.base_icon_dip);
    initial_dock_state.set_max_scale(initial_dock_cfg.max_scale);
    initial_dock_state.set_recent_app_ids(initial_recent_ids);
    initial_dock_state.set_locale(initial_locale);
    initial_dock_state.set_downloads_stack(initial_downloads_stack);
    let initial_recycle_status = if is_headless {
        shell_win32::query_recycle_bin()
    } else {
        shell_win32::initial_recycle_bin_status()
    };
    let initial_recycle =
        icon_store.build_recycle_bin_view(initial_recycle_status, initial_locale);
    initial_dock_state.set_recycle_bin(initial_recycle);

    InitialDockPrep {
        layout,
        icon_store,
        initial_entries,
        pin_store,
        settings_store,
        initial_dock_size_dip,
        initial_dock_state,
    }
}

fn build_dock_app(
    is_headless: bool,
    want_hide_taskbar: bool,
    initial_dock_size_dip: (f32, f32),
    initial_dock_state: DockState,
    explorer_guard_for_frame0: Option<Weak<ExplorerGuard>>,
    hide_taskbars_on_frame0: fn(&ExplorerGuard) -> bool,
    hosts: &ShellHostBundle,
) -> (App<DockState>, AppHandle<DockState>) {
    let dock_spec = AppSpec {
        scenes: &[
            ("hover", dock_scene_hover),
            ("left-dark", |s| side_scene(s, DockOrientation::Left, true, false)),
            ("left-light", |s| side_scene(s, DockOrientation::Left, false, false)),
            ("left-rt", |s| side_scene(s, DockOrientation::Left, true, true)),
            ("right-dark", |s| side_scene(s, DockOrientation::Right, true, false)),
            ("right-light", |s| side_scene(s, DockOrientation::Right, false, false)),
            ("right-rt", |s| side_scene(s, DockOrientation::Right, true, true)),
            ("hover-multi-dark", dock_scene_hover_multi_dark),
            ("hover-multi-light", dock_scene_hover_multi_light),
            ("hover-multi-rt", dock_scene_hover_multi_rt),
        ],
        poll: Some(shell_dock_poll),
        ..AppSpec::new(
            "Rune Dock",
            initial_dock_size_dip,
            DockState::default,
            shell_dock_view,
        )
    };
    let dock_comp_for_frame = Arc::clone(&hosts.dock_compositor);
    let frame0_gate_for_dock = Arc::clone(&hosts.frame0_gate);
    let surface = rune::NativeSurface::new();
    let mut optics = macos_optical::OpticalCompositor::new();
    if !is_headless {
        optics = optics.with_lens_surface(surface.clone());
    }
    let mut dock_app = App::new(dock_spec)
        .compositor(optics)
        .frame_latency(1)
        .init(move || initial_dock_state)
        .on_frame_drawn(move |rt| {
            let _tick_probe = startup_metrics::MainThreadTickProbe::enter();
            let presented_rt = rt.state.reduce_transparency;
            let presented_bounds = rt.state.current_animated_bounds();
            let presented_hit_rect = rt.state.current_pill_hit_rect();
            let presented_hide_progress = rt.state.hide_progress();
            if let Ok(mut guard) = dock_comp_for_frame.lock() {
                // Hover-only fisheye motion can move slots without changing the item list.
                if let Some(runtime) = guard.runtime.as_ref().and_then(Weak::upgrade) {
                    runtime.sync_dock_live_hit_snapshot(&rt.state);
                }
                guard.sync_presented_hide_progress(presented_hide_progress);
                guard.set_blur_percent(rt.state.blur_percent);
                guard.sync_presented_frame(presented_bounds, presented_hit_rect, presented_rt);
            }
            if startup_metrics::global().on_dock_frame_presented()
                == startup_metrics::StartupHandoffAction::TriggerDeferredHideAndBootstrap
            {
                sync_wgpu_ready_metric();
                if !is_headless {
                    let mut hid_native = false;
                    if want_hide_taskbar
                        && let Some(eg) = explorer_guard_for_frame0.as_ref().and_then(Weak::upgrade)
                    {
                        hid_native = hide_taskbars_on_frame0(&eg);
                    }
                    startup_metrics::global().record_native_tray_hidden(!hid_native);
                    frame0_gate_for_dock.notify_ready();
                    if let Some(snap) = startup_metrics::global().take_ready_summary_once() {
                        startup_metrics::emit_metrics_line(&snap);
                    }
                } else {
                    startup_metrics::global().record_native_tray_hidden(true);
                }
            }
        })
        .on_window_geometry(|state, geom, _| {
            let scale = if geom.scale_factor.is_finite() && geom.scale_factor > 0.0 {
                geom.scale_factor as f32
            } else {
                1.0
            };
            let width_dip = (geom.physical_size.0 as f32) / scale;
            let height_dip = (geom.physical_size.1 as f32) / scale;
            let prev_scale = current_dock_vsync_dpi();
            publish_dock_vsync_dpi(scale);
            let prev_size = state.canvas_size();
            state.set_pixel_scale(scale);
            let live_mw =
                f32::from_bits(DOCK_LIVE_MONITOR_WIDTH_DIP_BITS.load(Ordering::Acquire));
            if live_mw.is_finite() && live_mw > 0.0 {
                state.set_monitor_width_dip(live_mw);
            } else if width_dip.is_finite() && width_dip > 0.0 {
                state.set_monitor_width_dip(width_dip);
            }
            state.set_window_size(width_dip, height_dip);
            (prev_scale - scale).abs() > 1e-3
                || (prev_size.0 - width_dip).abs() > 0.25
                || (prev_size.1 - height_dip).abs() > 0.25
        });
    if !is_headless {
        dock_app = dock_app
            .on_close(on_primary_shell_window_close)
            .on_quit(on_primary_shell_window_quit);
    }
    let dock_handle = dock_app.handle();
    if !is_headless && let Ok(mut host) = hosts.dock_compositor.lock() {
        let wake = dock_handle.clone();
        host.capture = crate::os_services::live_window_capture::dock::worker::BackdropCapture::start(
            surface,
            move || wake.wake(),
        );
    }
    (dock_app, dock_handle)
}

fn side_scene(state: &mut DockState, edge: DockOrientation, dark: bool, rt: bool) {
    let (width, height) = state.canvas_size();
    state.dark = dark;
    state.set_reduce_transparency(rt);
    state.set_orientation(edge);
    state.set_monitor_width_dip(height);
    state.set_window_size(width, height);
    let mut items = build_fallback_demo_items();
    if let Some(item) = items.get_mut(1) {
        item.progress_percent = Some(63);
    }
    state.set_reduce_motion(true);
    state.set_items(items);
    state.set_reduce_motion(false);
    dock_scene_hover(state);
    state.snap_fisheye_envelope(1.0);
}

fn build_menubar_app(
    is_headless: bool,
    launch_cfg: &StartupLaunchConfig,
    layout: ShellWindowLayout,
    initial_locale: UiLocale,
    icon_store: &UiIconStore,
    hosts: &ShellHostBundle,
) -> (App<MenuBarState>, AppHandle<MenuBarState>, Vec<TrayIconEntry>) {
    // MenuBar window state + spec (fixed 28 DIP height — never resized for dropdowns!).
    *DOCK_COMPOSITOR_SLOT
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(&hosts.dock_compositor));
    let menu_comp_for_geom = Arc::clone(&hosts.menubar_compositor);
    *MENUBAR_COMPOSITOR_SLOT
        .get_or_init(|| Mutex::new(None))
        .lock()
        .unwrap_or_else(|e| e.into_inner()) = Some(menu_comp_for_geom);

    // In headless `--snap` mode (`TrayTracker` is disabled), seed real Win11
    // `NotifyIconSettings` icons directly for crisp snapshots. In live mode, `TrayTracker`
    // runs asynchronously after Dock Frame 0 so startup never blocks on COM/UIA/WIC.
    let seeded_tray = if is_headless {
        enumerate_notify_icon_settings()
    } else {
        Vec::new()
    };
    let initial_menubar_width_dip = if is_headless && !launch_cfg.is_virtual_desktop {
        launch_cfg
            .requested_size_dip
            .map(|(w, _)| w)
            .unwrap_or(layout.menubar_size_dip.0)
    } else {
        layout.menubar_size_dip.0
    };
    let mut initial_menubar_state = if is_headless {
        build_initial_menubar_state(
            MenuBarCallbacks::default(),
            initial_locale,
            icon_store,
            &seeded_tray,
        )
    } else {
        build_fast_initial_menubar_state(
            MenuBarCallbacks::default(),
            initial_locale,
            icon_store,
            &seeded_tray,
        )
    };
    initial_menubar_state.window_width_dip = initial_menubar_width_dip;
    let menubar_spec = AppSpec {
        scenes: &[
            ("battery-full-charging", menubar_scene_battery_full_charging),
            ("battery-80-on-battery", menubar_scene_battery_80_on_battery),
        ],
        poll: Some(menubar_poll),
        ..AppSpec::new(
            "Rune MenuBar",
            (initial_menubar_width_dip, shell_ui::tokens::BAR_WINDOW_HEIGHT_DIP),
            MenuBarState::default,
            menubar_view,
        )
    };
    let bar_surface = rune::NativeSurface::new();
    let mut bar_optics = macos_optical::OpticalCompositor::new();
    if !is_headless {
        bar_optics = bar_optics.with_lens_surface(bar_surface.clone());
    }
    let mut menubar_app = App::new(menubar_spec)
        .compositor(bar_optics)
        .frame_latency(1)
        .init(move || initial_menubar_state)
        .on_window_geometry(|state, geom, _| {
            let scale = if geom.scale_factor.is_finite() && geom.scale_factor > 0.0 {
                geom.scale_factor as f32
            } else {
                1.0
            };
            let width_dip = (geom.physical_size.0 as f32) / scale;
            let height_dip = (geom.physical_size.1 as f32) / scale;
            let width_changed = (state.window_width_dip - width_dip).abs() > 0.5;
            state.window_width_dip = width_dip;
            let comp = MENUBAR_COMPOSITOR_SLOT.get().and_then(|slot| {
                slot.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .cloned()
            });
            if let Some(comp) = comp
                && let Ok(mut guard) = comp.lock()
            {
                guard.apply_geometry(width_dip, height_dip, scale);
            }
            width_changed
        })
        .on_frame_drawn(|rt| {
            let _tick_probe = startup_metrics::MainThreadTickProbe::enter();
            let presented_mode = rt.state.backdrop_mode;
            let presented_rt = rt.state.reduce_transparency;
            let presented_bg = rt.state.tray_background;
            let presented_blur = rt.state.blur_percent;
            let comp = MENUBAR_COMPOSITOR_SLOT.get().and_then(|slot| {
                slot.lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .as_ref()
                    .cloned()
            });
            if let Some(comp) = comp
                && let Ok(mut guard) = comp.lock()
            {
                guard.sync_presented_backdrop_appearance(
                    presented_mode,
                    presented_rt,
                    presented_bg,
                    presented_blur,
                );
            }
            if startup_metrics::global().record_menubar_first_frame() {
                sync_wgpu_ready_metric();
                if let Some(snap) = startup_metrics::global().take_ready_summary_once() {
                    startup_metrics::emit_metrics_line(&snap);
                }
            }
        });
    if !is_headless {
        menubar_app = menubar_app
            .on_close(on_primary_shell_window_close)
            .on_quit(on_primary_shell_window_quit);
    }
    let menubar_handle = menubar_app.handle();
    if !is_headless && let Ok(mut host) = hosts.menubar_compositor.lock() {
        let wake = menubar_handle.clone();
        host.capture = crate::os_services::live_window_capture::dock::worker::BackdropCapture::start(
            bar_surface,
            move || wake.wake(),
        );
    }
    (menubar_app, menubar_handle, seeded_tray)
}

#[allow(clippy::too_many_arguments)]
fn create_and_bind_runtime(
    is_headless: bool,
    launch_cfg: &StartupLaunchConfig,
    layout: ShellWindowLayout,
    icon_store: Arc<UiIconStore>,
    dock_handle: AppHandle<DockState>,
    menubar_handle: AppHandle<MenuBarState>,
    popover_handle: AppHandle<PopoverState>,
    spotlight_handle: AppHandle<SpotlightState>,
    initial_entries: Vec<DockAppEntry>,
    pin_store: PinStore,
    settings_store: ShellSettingsStore,
    initial_locale: UiLocale,
    initial_dock_auto_hide: bool,
    seeded_tray: Vec<TrayIconEntry>,
    overlays: &OverlayAppsBundle,
    hosts: &ShellHostBundle,
) -> Arc<ShellRuntime> {
    // Create deferred SpotlightIndexer only outside headless mode: scanning `%ProgramData%`
    // Start Menu `.lnk` shortcuts starts `>= 350ms` AFTER Dock Frame 0 presents!
    let spotlight_indexer = if !is_headless {
        let idx = SpotlightIndexer::new_deferred();
        idx.set_locale(crate::state::ui_to_system_locale(initial_locale));
        Some(idx)
    } else {
        None
    };

    let runtime = Arc::new(ShellRuntime::new(
        layout,
        is_headless,
        icon_store,
        menubar_handle.clone(),
        dock_handle.clone(),
        popover_handle.clone(),
        spotlight_handle.clone(),
        initial_entries,
        pin_store,
        settings_store,
        initial_locale,
        initial_dock_auto_hide,
        spotlight_indexer,
    ));
    runtime.set_enforce_menubar_workarea(launch_cfg.enforce_menubar_workarea);
    runtime.set_hide_native_taskbars(launch_cfg.want_hide_taskbar);
    runtime.set_cli_hide_desktop_icons(launch_cfg.cli_hide_desktop_icons);
    let cfg=runtime.settings_store.lock().unwrap_or_else(|e|e.into_inner()).settings().clone();
    runtime.apply_surface_preferences(&cfg);

    sync_initial_motion_and_toast_callbacks(
        is_headless,
        initial_locale,
        &runtime,
        &dock_handle,
        &menubar_handle,
        &popover_handle,
        &spotlight_handle,
        overlays,
    );
    bind_runtime_compositor_hooks(&runtime, seeded_tray, hosts);
    runtime
}

#[allow(clippy::too_many_arguments)]
fn sync_initial_motion_and_toast_callbacks(
    is_headless: bool,
    initial_locale: UiLocale,
    runtime: &Arc<ShellRuntime>,
    dock_handle: &AppHandle<DockState>,
    menubar_handle: &AppHandle<MenuBarState>,
    popover_handle: &AppHandle<PopoverState>,
    spotlight_handle: &AppHandle<SpotlightState>,
    overlays: &OverlayAppsBundle,
) {
    let init_cfg = runtime.current_motion_config();
    let init_rm = runtime.effective_reduce_motion();
    let init_rt = runtime.effective_reduce_transparency();
    let init_dark = runtime.effective_dark_theme();
    runtime.set_volume_hud_handle(Some(overlays.volume_hud_handle.clone()));
    let cfg_d = init_cfg.clone();
    dock_handle.update(move |st, _| {
        st.set_motion_config(cfg_d);
        if !is_headless {
            st.dark = init_dark;
            st.set_reduce_motion(init_rm);
            st.set_reduce_transparency(init_rt);
        }
    });
    let cfg_m = init_cfg.clone();
    menubar_handle.update(move |st, _| {
        st.motion_config = cfg_m;
        if !is_headless {
            st.dark = init_dark;
        }
        st.reduce_motion = init_rm;
        st.set_reduce_transparency(init_rt);
    });
    let cfg_p = init_cfg.clone();
    popover_handle.update(move |st, _| {
        st.set_motion_config(cfg_p);
        if !is_headless {
            st.dark = init_dark;
            st.set_reduce_motion(init_rm);
            st.set_reduce_transparency(init_rt);
        }
    });
    let cfg_sp = init_cfg.clone();
    spotlight_handle.update(move |st, _| {
        st.set_motion_config(cfg_sp);
        if !is_headless {
            st.dark = init_dark;
        }
        st.set_reduce_motion(init_rm);
        st.set_reduce_transparency(init_rt);
    });
    let cfg_apps = init_cfg.clone();
    let init_surface_style = {
        let store = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let s = store.settings();
        shell_ui::GlobalSurfaceStyle::from_flags(
            s.preferences.frosted,
            s.glass_style == shell_win32::dock_store::GlassStyle::Tinted,
            s.preferences.blur,
        )
    };
    overlays.apps_launcher_handle.update(move |st, _| {
        st.set_motion_config(cfg_apps);
        st.set_surface_style(init_surface_style);
        if !is_headless {
            st.dark = init_dark;
            st.set_reduce_motion(init_rm);
            st.set_reduce_transparency(init_rt);
        }
    });
    overlays.volume_hud_handle.update(move |st, _| {
        st.set_motion_config(init_cfg);
        if !is_headless {
            st.dark = init_dark;
            st.set_reduce_motion(init_rm);
            st.set_reduce_transparency(init_rt);
        }
    });
    if let (Some(tb_handle), Some(tb_ctrl)) = (
        overlays.toast_banner_handle.as_ref(),
        overlays.toast_banner_controller.as_ref(),
    ) {
        runtime.set_toast_banner_handle(Some(tb_handle.clone()));
        let tb_callbacks = build_toast_banner_callbacks(Arc::clone(runtime), Arc::clone(tb_ctrl));
        if let Some(slot) = overlays.toast_banner_callbacks_slot.as_ref()
            && let Ok(mut guard) = slot.lock()
        {
            *guard = Some(tb_callbacks.clone());
        }
        let cfg_tb = runtime.current_motion_config();
        let init_dark = runtime.effective_dark_theme();
        tb_handle.update(move |st, _| {
            st.callbacks = tb_callbacks;
            st.set_locale(initial_locale);
            st.set_dark(init_dark);
            st.set_motion_config(cfg_tb);
            st.set_reduce_motion(init_rm);
            st.set_reduce_transparency(init_rt);
        });
    }
}

fn bind_runtime_compositor_hooks(
    runtime: &Arc<ShellRuntime>,
    seeded_tray: Vec<TrayIconEntry>,
    hosts: &ShellHostBundle,
) {
    if let Ok(mut comp) = hosts.dock_compositor.lock() {
        comp.bind_runtime(runtime);
    }
    let dock = Arc::downgrade(&hosts.dock_compositor);
    let bar = Arc::downgrade(&hosts.menubar_compositor);
    let popovers = Arc::downgrade(&hosts.popover_controller);
    let launcher = Arc::downgrade(&hosts.apps_launcher_controller);
    let rt_weak = Arc::downgrade(runtime);
    let sync = runtime.dock_screenshot_sync.get_or_init(|| {
        Arc::new(move |allow| {
            if let Some(host) = dock.upgrade()
                && let Ok(mut host) = host.lock()
            {
                host.set_allow_screenshots(allow);
            }
            if let Some(bar) = bar.upgrade()
                && let Ok(mut bar) = bar.lock()
            {
                bar.set_allow_screenshots(allow);
            }
            let rt_opt = rt_weak.upgrade();
            if let Some(pop) = popovers.upgrade()
                && let Ok(mut pop) = pop.lock()
            {
                let reduce_transparency = rt_opt
                    .as_deref()
                    .is_some_and(ShellRuntime::effective_reduce_transparency);
                pop.set_allow_screenshots(allow, reduce_transparency, rt_opt.as_deref());
            }
            if let Some(apps) = launcher.upgrade()
                && let Ok(mut apps) = apps.lock()
            {
                apps.set_allow_screenshots(allow, rt_opt.as_deref());
            }
            if let Some(rt) = rt_opt.as_deref()
                && let Some(widgets_arc) = crate::widgets::resolve_widgets_controller(rt)
                && let Ok(mut widgets) = widgets_arc.lock()
            {
                widgets.set_allow_screenshots(allow);
            }
        })
    });
    let allow = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .dock_allow_screenshots;
    sync(allow);
    record_ui_heartbeat();
    {
        let mut tray_guard = runtime
            .tray_entries
            .write()
            .unwrap_or_else(|e| e.into_inner());
        *tray_guard = seeded_tray;
    }

    let dock_comp_sync_weak = Arc::downgrade(&hosts.dock_compositor);
    runtime.set_dock_autohide_sync(Arc::new(move |hidden| {
        if let Some(comp_arc) = dock_comp_sync_weak.upgrade()
            && let Ok(mut comp) = comp_arc.lock()
        {
            comp.set_auto_hidden(hidden);
        }
    }));
    let dock_comp_reconf_weak = Arc::downgrade(&hosts.dock_compositor);
    let rt_reconf_weak = Arc::downgrade(runtime);
    runtime.set_dock_layout_reconfigure(Arc::new(move |next_layout| {
        if let Some(rt_live) = rt_reconf_weak.upgrade() {
            let dc_opt = dock_comp_reconf_weak.upgrade();
            enqueue_dock_reposition(
                PendingDockReposition {
                    layout: next_layout,
                    preserve_zorder: false,
                    post_action: None,
                },
                dc_opt.as_ref(),
                &rt_live,
            );
        }
    }));
    let dock_comp_weak = Arc::downgrade(&hosts.dock_compositor);
    runtime.set_dock_wake(Arc::new(move || {
        if let Some(comp_arc) = dock_comp_weak.upgrade()
            && let Ok(dc) = comp_arc.lock()
        {
            let _ = dc.post_state_updated();
        }
    }));
    let menu_comp_weak = Arc::downgrade(&hosts.menubar_compositor);
    let primary_mb_wake_handle = runtime.menubar_handle.clone();
    runtime.set_menubar_wake(Arc::new(move || {
        if let Some(comp_arc) = menu_comp_weak.upgrade()
            && let Ok(mc) = comp_arc.lock()
        {
            let _ = mc.post_state_updated();
        }
        primary_mb_wake_handle.wake();
    }));
}
