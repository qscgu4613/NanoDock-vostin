//! Rune `WindowSpec` host registration for `"archive"` and `"archive_hud"`, OLE drop target
//! wiring, non-layered DirectComposition setup, and `ShellRuntime` callback binding.

use std::sync::{Arc, Mutex, Weak};

use rune::{AnyWindowSpec, App, AppSpec, WindowOptions, WindowSpec};
use shell_compositor::{BackdropStyle, HostBackdropController};
use shell_ui::UiLocale;
use shell_ui::archive::{
    ARCHIVE_BOTTOM_BAR_HEIGHT_DIP, ARCHIVE_TITLEBAR_HEIGHT_DIP, ARCHIVE_TOOLBAR_HEIGHT_DIP,
    ArchiveAction, ArchiveWindowMode, CompressWizardWindowState, NANOARCHIVE_DEFAULT_SIZE,
    NANOARCHIVE_HUD_CARD_WIDTH_DIP, NANOARCHIVE_HUD_SHADOW_MARGIN_DIP, NANOARCHIVE_HUD_SIZE,
    NANOARCHIVE_MIN_SIZE, NANOARCHIVE_WIZARD_MIN_SIZE, NANOARCHIVE_WIZARD_SIZE, NanoArchiveState,
    ProgressHudState, archive_view, compress_wizard_window_view, handle_archive_key_shortcut,
    progress_hud_view,
};
use shell_ui::{
    MENUBAR_HEIGHT_DIP, TOAST_BANNER_MARGIN_RIGHT_DIP, TOAST_BANNER_TOP_GAP_DIP,
};
use shell_win32::{
    FilesDropEffect, FilesDropEvent, NanoArchivePreferences, register_files_drop_target,
};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, IsWindow, SetWindowLongPtrW, WS_EX_LAYERED,
};

use crate::app::bootstrap::extract_win32_hwnd;
use crate::app::standalone;
use crate::state::ShellRuntime;

use super::actions::{
    handle_archive_action, handle_window_control, handle_wizard_action,
    handle_wizard_window_control,
};
use super::controller::{ArchiveWindowController, host_cmd_from_ipc};
use super::ipc::ArchiveIpcServer;
use super::scenes::{
    ARCHIVE_SCENES, HUD_SCENES, WIZARD_SCENES, apply_initial_archive_scene,
    apply_initial_hud_scene, apply_initial_wizard_scene,
};

/// Starts the live single-instance NanoArchive IPC receiver and stores its guard on `runtime`.
pub fn start_live_ipc_server(runtime: &Arc<ShellRuntime>) {
    if runtime.is_headless {
        return;
    }
    let rt_weak = Arc::downgrade(runtime);
    match ArchiveIpcServer::start(Arc::new(move |ipc_cmd| {
        let Some(rt) = rt_weak.upgrade() else { return };
        match host_cmd_from_ipc(ipc_cmd) {
            super::controller::ArchiveHostCommand::Hub => rt.open_archive_hub(),
            super::controller::ArchiveHostCommand::Open(path) => rt.open_archive_window(Some(path)),
            super::controller::ArchiveHostCommand::Extract { archive, mode, dest } => {
                rt.trigger_archive_extract_mode(archive, mode, dest);
            }
            super::controller::ArchiveHostCommand::QuickCompress { sources, use_7z } => {
                rt.trigger_archive_quick_compress(sources, use_7z);
            }
            super::controller::ArchiveHostCommand::CompressUi(sources) => {
                rt.open_archive_compress_wizard(sources);
            }
            super::controller::ArchiveHostCommand::Test(path) => rt.trigger_archive_test(path),
        }
    })) {
        Ok(server) => runtime.set_archive_ipc_server(Arc::new(server)),
        Err(err) => shell_win32::log_warn(format!("NanoArchive IPC server start failed: {err}")),
    }
}

/// Builds the lazy `"archive"`, `"archive_wizard"`, and `"archive_hud"` Rune `AnyWindowSpec`
/// trio for the main shell and binds all NanoArchive callbacks onto `runtime`.
pub fn window_specs(
    runtime: &Arc<ShellRuntime>,
    archive_visible: bool,
    wizard_visible: bool,
    hud_visible: bool,
    headless: bool,
    initial_scene: Option<&str>,
) -> [AnyWindowSpec; 3] {
    let prefs = runtime.archive_preferences();
    let locale = runtime.locale();
    let dark = runtime.effective_dark_theme();
    let reduce_tp = runtime.effective_reduce_transparency();
    let tiled = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .preferences
        .tiled_sidebar;

    let (archive_app, wizard_app, hud_app, controller) = build_apps_and_controller(
        Some(Arc::downgrade(runtime)),
        prefs,
        locale,
        dark,
        reduce_tp,
        tiled,
        headless,
        false,
        initial_scene,
    );
    wire_runtime_callbacks(runtime, &controller);

    let archive_spec = WindowSpec::from_app("archive", archive_app)
        .options(standalone::options(
            runtime,
            NANOARCHIVE_DEFAULT_SIZE,
            NANOARCHIVE_MIN_SIZE,
            archive_visible,
            0,
        ))
        .boxed();
    let wizard_spec = WindowSpec::from_app("archive_wizard", wizard_app)
        .options(standalone::options(
            runtime,
            NANOARCHIVE_WIZARD_SIZE,
            NANOARCHIVE_WIZARD_MIN_SIZE,
            wizard_visible,
            0,
        ))
        .boxed();
    let hud_spec = WindowSpec::from_app("archive_hud", hud_app)
        .options(hud_window_options(
            runtime.current_layout().monitor_origin,
            runtime.current_layout().monitor_size_px,
            runtime.current_layout().scale as f32,
            hud_visible,
            headless,
        ))
        .boxed();
    [archive_spec, wizard_spec, hud_spec]
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_apps_and_controller(
    runtime: Option<Weak<ShellRuntime>>,
    prefs: NanoArchivePreferences,
    locale: UiLocale,
    dark: bool,
    reduce_transparency: bool,
    tiled_sidebar: bool,
    headless: bool,
    is_standalone: bool,
    initial_scene: Option<&str>,
) -> (
    App<NanoArchiveState>,
    App<CompressWizardWindowState>,
    App<ProgressHudState>,
    Arc<Mutex<ArchiveWindowController>>,
) {
    let archive_spec = AppSpec {
        scenes: ARCHIVE_SCENES,
        ..AppSpec::new(
            "NanoArchive",
            NANOARCHIVE_DEFAULT_SIZE,
            NanoArchiveState::default,
            archive_view,
        )
    };
    let wizard_spec = AppSpec {
        scenes: WIZARD_SCENES,
        ..AppSpec::new(
            "NanoArchive Compress",
            NANOARCHIVE_WIZARD_SIZE,
            CompressWizardWindowState::default,
            compress_wizard_window_view,
        )
    };
    let hud_spec = AppSpec {
        scenes: HUD_SCENES,
        ..AppSpec::new(
            "NanoArchive HUD",
            NANOARCHIVE_HUD_SIZE,
            ProgressHudState::default,
            progress_hud_view,
        )
    };

    let mut archive_app = standalone::app(archive_spec);
    let mut wizard_app = standalone::app(wizard_spec);
    let mut hud_app = standalone::app(hud_spec);
    let archive_handle = archive_app.handle();
    let wizard_handle = wizard_app.handle();
    let hud_handle = hud_app.handle();

    let controller = Arc::new(Mutex::new(ArchiveWindowController::new(
        archive_handle.clone(),
        wizard_handle.clone(),
        hud_handle.clone(),
        runtime,
        prefs.clone(),
        locale,
        dark,
        reduce_transparency,
        tiled_sidebar,
        headless,
        is_standalone,
    )));
    ArchiveWindowController::bind_queue_observer(&controller);

    let mut initial_archive = if headless {
        let mut st = shell_ui::archive::sample_explorer_state(dark, reduce_transparency);
        if let Some(scene) = initial_scene {
            apply_initial_archive_scene(&mut st, scene);
        }
        st
    } else {
        NanoArchiveState {
            locale,
            dark,
            reduce_transparency,
            tiled_sidebar,
            sidebar_visible: prefs.show_tree_sidebar,
            queue_parallel: prefs.max_parallel_tasks > 1,
            ..Default::default()
        }
    };

    let mut initial_wizard = if headless {
        let mut st =
            shell_ui::archive::sample_wizard_window_state(dark, reduce_transparency, false);
        if let Some(scene) = initial_scene {
            apply_initial_wizard_scene(&mut st, scene);
        }
        st
    } else {
        CompressWizardWindowState {
            locale,
            dark,
            reduce_transparency,
            ..Default::default()
        }
    };

    let mut initial_hud = if headless {
        let mut st = shell_ui::archive::sample_hud_state(dark, reduce_transparency);
        if let Some(scene) = initial_scene {
            apply_initial_hud_scene(&mut st, scene);
        }
        st
    } else {
        ProgressHudState {
            locale,
            dark,
            reduce_transparency,
            ..Default::default()
        }
    };

    wire_app_callbacks(
        &controller,
        &archive_handle,
        &wizard_handle,
        &mut initial_archive,
        &mut initial_wizard,
        &mut initial_hud,
    );

    archive_app = archive_app
        .init(move || initial_archive)
        .on_key_capture(|state, ev, tx| {
            if ev.key != rune::Key::Escape && tx.text_focused() {
                return false;
            }
            let handled = handle_archive_key_shortcut(state, &ev.key, ev.mods);
            if state.search_focus_requested {
                state.search_focus_requested = false;
                tx.focus("archive-toolbar-search-input", true);
            }
            handled
        })
        .on_window_geometry(|state, geom, _| {
            let scale = if geom.scale_factor.is_finite() && geom.scale_factor > 0.0 {
                geom.scale_factor as f32
            } else {
                1.0
            };
            let h_dip = (geom.physical_size.1 as f32) / scale;
            let chrome = ARCHIVE_TITLEBAR_HEIGHT_DIP
                + ARCHIVE_BOTTOM_BAR_HEIGHT_DIP
                + if state.mode == ArchiveWindowMode::Explorer {
                    ARCHIVE_TOOLBAR_HEIGHT_DIP
                } else {
                    0.0
                };
            let next_h = (h_dip - chrome).max(160.0);
            let changed = (state.viewport_height - next_h).abs() > 0.5;
            state.viewport_height = next_h;
            changed
        });

    wizard_app = wizard_app.init(move || initial_wizard);
    hud_app = hud_app.init(move || initial_hud);

    if !headless {
        archive_app = attach_live_archive_lifecycle(archive_app, &controller);
        wizard_app = attach_live_wizard_lifecycle(wizard_app, &controller);
        hud_app = attach_live_hud_lifecycle(hud_app, &controller);
    }

    (archive_app, wizard_app, hud_app, controller)
}

fn wire_app_callbacks(
    controller: &Arc<Mutex<ArchiveWindowController>>,
    archive_handle: &rune::AppHandle<NanoArchiveState>,
    wizard_handle: &rune::AppHandle<CompressWizardWindowState>,
    initial_archive: &mut NanoArchiveState,
    initial_wizard: &mut CompressWizardWindowState,
    initial_hud: &mut ProgressHudState,
) {
    let ctrl_act = Arc::downgrade(controller);
    let handle_act = archive_handle.clone();
    initial_archive.on_action = Some(Arc::new(move |action| {
        let weak = Weak::clone(&ctrl_act);
        handle_act.update(move |state, _| {
            if let Some(arc) = weak.upgrade()
                && let Ok(mut ctrl) = arc.lock()
            {
                handle_archive_action(&mut ctrl, action, Some(state), &weak);
            }
        });
    }));

    let ctrl_win = Arc::downgrade(controller);
    initial_archive.on_window_control = Some(Arc::new(move |control| {
        if let Some(arc) = ctrl_win.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            handle_window_control(&mut ctrl, control);
        }
    }));

    let ctrl_wiz_act = Arc::downgrade(controller);
    let handle_wiz = wizard_handle.clone();
    initial_wizard.on_action = Some(Arc::new(move |action| {
        let weak = Weak::clone(&ctrl_wiz_act);
        handle_wiz.update(move |state, _| {
            if let Some(arc) = weak.upgrade()
                && let Ok(mut ctrl) = arc.lock()
            {
                handle_wizard_action(&mut ctrl, action, state, &weak);
            }
        });
    }));

    let ctrl_wiz_win = Arc::downgrade(controller);
    initial_wizard.on_window_control = Some(Arc::new(move |control| {
        if let Some(arc) = ctrl_wiz_win.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            handle_wizard_window_control(&mut ctrl, control);
        }
    }));

    let ctrl_hud_act = Arc::downgrade(controller);
    initial_hud.on_action = Some(Arc::new(move |action| {
        if let Some(arc) = ctrl_hud_act.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            handle_archive_action(&mut ctrl, action, None, &ctrl_hud_act);
        }
    }));
}

fn attach_live_archive_lifecycle(
    app: App<NanoArchiveState>,
    controller: &Arc<Mutex<ArchiveWindowController>>,
) -> App<NanoArchiveState> {
    let ctrl_open = Arc::clone(controller);
    let ctrl_rel = Arc::clone(controller);
    app.windowless()
        .release_gpu_when_closed()
        .on_focus(|state, focused, _| state.window_active = focused)
        .on_window(move |wh| {
            if let Some(hwnd) = extract_win32_hwnd(wh) {
                prepare_archive_hwnd(hwnd);
                if let Ok(mut ctrl) = ctrl_open.lock() {
                    let prev = ctrl.archive_hwnd;
                    ctrl.archive_hwnd = hwnd;
                    ctrl.archive_open = true;
                    if prev != 0 && prev != hwnd {
                        shell_win32::unregister_own_app_window(prev);
                        if let Some(rt) = ctrl.runtime.as_ref().and_then(Weak::upgrade) {
                            rt.notify_stage_manager_own_app_closed(prev);
                        }
                    }
                    shell_win32::register_own_app_window(
                        hwnd,
                        shell_win32::OwnAppWindowSpec::new(
                            shell_win32::OWN_APP_ID_ARCHIVE,
                            "NanoArchive",
                        ),
                    );
                    if let Some(rt) = ctrl.runtime.as_ref().and_then(Weak::upgrade) {
                        rt.request_tracker_refresh(false);
                        rt.notify_stage_manager_own_app_shown(hwnd);
                    }
                    ctrl.drop_target = install_drop_target(hwnd, &ctrl_open);
                    ctrl.refresh_vault_and_assoc();
                }
            }
        })
        .on_window_released(move |_wh| {
            if let Ok(mut ctrl) = ctrl_rel.lock() {
                let old = ctrl.archive_hwnd;
                ctrl.archive_hwnd = 0;
                ctrl.archive_open = false;
                ctrl.drop_target = None;
                ctrl.index_cache.clear();
                if old != 0 {
                    shell_win32::unregister_own_app_window(old);
                    if let Some(rt) = ctrl.runtime.as_ref().and_then(Weak::upgrade) {
                        rt.request_tracker_refresh(false);
                        rt.notify_stage_manager_own_app_closed(old);
                    }
                }
                ctrl.maybe_quit_standalone();
            }
        })
}

fn attach_live_wizard_lifecycle(
    app: App<CompressWizardWindowState>,
    controller: &Arc<Mutex<ArchiveWindowController>>,
) -> App<CompressWizardWindowState> {
    let ctrl_open = Arc::clone(controller);
    let ctrl_rel = Arc::clone(controller);
    app.windowless()
        .release_gpu_when_closed()
        .on_focus(|state, focused, _| state.window_active = focused)
        .on_window(move |wh| {
            if let Some(hwnd) = extract_win32_hwnd(wh) {
                prepare_archive_hwnd(hwnd);
                if let Ok(mut ctrl) = ctrl_open.lock() {
                    let prev = ctrl.wizard_hwnd;
                    ctrl.wizard_hwnd = hwnd;
                    ctrl.wizard_window_handle = Some(wh.clone());
                    ctrl.wizard_open = true;
                    if prev != 0 && prev != hwnd {
                        shell_win32::unregister_own_app_window(prev);
                        if let Some(rt) = ctrl.runtime.as_ref().and_then(Weak::upgrade) {
                            rt.notify_stage_manager_own_app_closed(prev);
                        }
                    }
                    shell_win32::register_own_app_window(
                        hwnd,
                        shell_win32::OwnAppWindowSpec::new(
                            shell_win32::OWN_APP_ID_ARCHIVE,
                            "NanoArchive",
                        ),
                    );
                    if let Some(rt) = ctrl.runtime.as_ref().and_then(Weak::upgrade) {
                        rt.request_tracker_refresh(false);
                        rt.notify_stage_manager_own_app_shown(hwnd);
                    }
                    ctrl.wizard_drop_target = install_wizard_drop_target(hwnd, &ctrl_open);
                }
            }
        })
        .on_window_released(move |_wh| {
            if let Ok(mut ctrl) = ctrl_rel.lock() {
                let old = ctrl.wizard_hwnd;
                ctrl.wizard_hwnd = 0;
                ctrl.wizard_window_handle = None;
                ctrl.wizard_open = false;
                ctrl.wizard_drop_target = None;
                if old != 0 {
                    shell_win32::unregister_own_app_window(old);
                    if let Some(rt) = ctrl.runtime.as_ref().and_then(Weak::upgrade) {
                        rt.request_tracker_refresh(false);
                        rt.notify_stage_manager_own_app_closed(old);
                    }
                }
                ctrl.maybe_quit_standalone();
            }
        })
}

fn attach_live_hud_lifecycle(
    app: App<ProgressHudState>,
    controller: &Arc<Mutex<ArchiveWindowController>>,
) -> App<ProgressHudState> {
    let ctrl_open = Arc::clone(controller);
    let ctrl_rel = Arc::clone(controller);
    app.windowless()
        .release_gpu_when_closed()
        .on_focus(|state, focused, _| state.window_active = focused)
        .on_window(move |wh| {
            if let Some(hwnd) = extract_win32_hwnd(wh) {
                strip_layered_style(hwnd);
                if let Ok(mut ctrl) = ctrl_open.lock() {
                    ctrl.hud_hwnd = hwnd;
                    ctrl.hud_open = true;
                    if let Some(rt) = ctrl.runtime.as_ref().and_then(Weak::upgrade) {
                        rt.register_own_hwnd(hwnd);
                    }
                    if let Ok(backdrop) =
                        HostBackdropController::attach_with_style(hwnd, BackdropStyle::popover())
                    {
                        ctrl.hud_backdrop = Some(backdrop);
                        ctrl.sync_hud_backdrop();
                    }
                }
            }
        })
        .on_window_released(move |_wh| {
            if let Ok(mut ctrl) = ctrl_rel.lock() {
                let old = ctrl.hud_hwnd;
                ctrl.hud_backdrop = None;
                ctrl.hud_hwnd = 0;
                ctrl.hud_open = false;
                if old != 0
                    && let Some(rt) = ctrl.runtime.as_ref().and_then(Weak::upgrade)
                {
                    rt.unregister_own_hwnd(old);
                }
                ctrl.maybe_quit_standalone();
            }
        })
}

fn install_wizard_drop_target(
    hwnd: isize,
    controller: &Arc<Mutex<ArchiveWindowController>>,
) -> Option<shell_win32::OleDropTargetGuard> {
    let weak = Arc::downgrade(controller);
    register_files_drop_target(
        hwnd,
        Arc::new(move |ev: FilesDropEvent| {
            let Some(arc) = weak.upgrade() else {
                return FilesDropEffect::None;
            };
            let Ok(mut ctrl) = arc.lock() else {
                return FilesDropEffect::None;
            };
            match ev {
                FilesDropEvent::DragEnter { .. } | FilesDropEvent::DragOver { .. } => {
                    ctrl.wizard_handle.update(|st, _| st.drag_over_active = true);
                    FilesDropEffect::Copy
                }
                FilesDropEvent::DragLeave => {
                    ctrl.wizard_handle.update(|st, _| st.drag_over_active = false);
                    FilesDropEffect::None
                }
                FilesDropEvent::Drop { files, .. } => {
                    ctrl.wizard_handle.update(|st, _| st.drag_over_active = false);
                    ctrl.append_wizard_sources(files);
                    FilesDropEffect::Copy
                }
            }
        }),
    )
    .ok()
}

fn install_drop_target(
    hwnd: isize,
    controller: &Arc<Mutex<ArchiveWindowController>>,
) -> Option<shell_win32::OleDropTargetGuard> {
    let weak = Arc::downgrade(controller);
    register_files_drop_target(
        hwnd,
        Arc::new(move |ev: FilesDropEvent| {
            let Some(arc) = weak.upgrade() else {
                return FilesDropEffect::None;
            };
            let Ok(ctrl) = arc.lock() else {
                return FilesDropEffect::None;
            };
            match ev {
                FilesDropEvent::DragEnter { .. } | FilesDropEvent::DragOver { .. } => {
                    ctrl.archive_handle.update(|st, _| st.drag_over_active = true);
                    FilesDropEffect::Copy
                }
                FilesDropEvent::DragLeave => {
                    ctrl.archive_handle.update(|st, _| st.drag_over_active = false);
                    FilesDropEffect::None
                }
                FilesDropEvent::Drop { files, .. } => {
                    let strs: Vec<String> = files
                        .into_iter()
                        .map(|p| p.to_string_lossy().into_owned())
                        .collect();
                    let weak_drop = Weak::clone(&weak);
                    ctrl.archive_handle.update(move |st, _| {
                        st.drag_over_active = false;
                        if let Some(a) = weak_drop.upgrade()
                            && let Ok(mut c) = a.lock()
                        {
                            handle_archive_action(
                                &mut c,
                                ArchiveAction::DropPaths(strs),
                                Some(st),
                                &weak_drop,
                            );
                        }
                    });
                    FilesDropEffect::Copy
                }
            }
        }),
    )
    .ok()
}

fn wire_runtime_callbacks(
    runtime: &Arc<ShellRuntime>,
    controller: &Arc<Mutex<ArchiveWindowController>>,
) {
    let weak_open = Arc::downgrade(controller);
    let _ = runtime.archive_open_cb.set(Arc::new(move |path| {
        if let Some(arc) = weak_open.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            match path {
                Some(p) => ctrl.open_archive(p, None),
                None => ctrl.open_hub(),
            }
        }
    }));

    let weak_smart_ext = Arc::downgrade(controller);
    let _ = runtime.archive_smart_extract_cb.set(Arc::new(move |path| {
        if let Some(arc) = weak_smart_ext.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            ctrl.open_archive_smart_extract(path);
        }
    }));

    let weak_wiz = Arc::downgrade(controller);
    let _ = runtime.archive_compress_wizard_cb.set(Arc::new(move |sources| {
        if let Some(arc) = weak_wiz.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            ctrl.open_compress_wizard(sources);
        }
    }));

    let weak_ext = Arc::downgrade(controller);
    let _ = runtime.archive_extract_cb.set(Arc::new(move |archive, mode, dest| {
        if let Some(arc) = weak_ext.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            ctrl.start_extract(archive, mode, dest, None, true);
        }
    }));

    let weak_qcomp = Arc::downgrade(controller);
    let _ = runtime.archive_quick_compress_cb.set(Arc::new(move |sources, use_7z| {
        if let Some(arc) = weak_qcomp.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            ctrl.start_quick_compress(sources, use_7z);
        }
    }));

    let weak_test = Arc::downgrade(controller);
    let _ = runtime.archive_test_cb.set(Arc::new(move |archive| {
        if let Some(arc) = weak_test.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            ctrl.start_test_archive(archive, &weak_test);
        }
    }));

    let weak_prefs = Arc::downgrade(controller);
    let _ = runtime.archive_prefs_sync_cb.set(Arc::new(move |prefs| {
        if let Some(arc) = weak_prefs.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            ctrl.apply_preferences(prefs);
        }
    }));

    let weak_app = Arc::downgrade(controller);
    let _ = runtime
        .archive_appearance_sync_cb
        .set(Arc::new(move |dark, reduce_tp, locale, tiled| {
            if let Some(arc) = weak_app.upgrade()
                && let Ok(mut ctrl) = arc.lock()
            {
                ctrl.sync_appearance(dark, reduce_tp, locale, tiled);
            }
        }));

    let weak_shut = Arc::downgrade(controller);
    let _ = runtime.archive_shutdown_cb.set(Arc::new(move || {
        if let Some(arc) = weak_shut.upgrade()
            && let Ok(mut ctrl) = arc.lock()
        {
            ctrl.shutdown();
        }
    }));
}

pub(super) fn hud_window_options(
    monitor_origin: (i32, i32),
    monitor_size_px: (u32, u32),
    scale: f32,
    visible: bool,
    headless: bool,
) -> WindowOptions {
    let scale = scale.max(0.5);
    let w_px = (NANOARCHIVE_HUD_SIZE.0 * scale).round() as u32;
    let h_px = (NANOARCHIVE_HUD_SIZE.1 * scale).round() as u32;
    let card_w_px = (NANOARCHIVE_HUD_CARD_WIDTH_DIP * scale).round() as i32;
    let margin_right_px = (TOAST_BANNER_MARGIN_RIGHT_DIP * scale).round() as i32;
    let top_inset_px = ((MENUBAR_HEIGHT_DIP + TOAST_BANNER_TOP_GAP_DIP) * scale).round() as i32;
    let shadow_px = (NANOARCHIVE_HUD_SHADOW_MARGIN_DIP * scale).round() as i32;

    // Align the visible Liquid Glass card with the top-right system notification lane:
    // right edge at `monitor_right - 16pt`, top edge at `monitor_top + menubar + 12pt`,
    // then expand outward by the transparent `36pt` shadow breathing margin.
    let card_left = monitor_origin.0 + (monitor_size_px.0 as i32) - margin_right_px - card_w_px;
    let card_top = monitor_origin.1 + top_inset_px;
    let win_x = (card_left - shadow_px).max(monitor_origin.0);
    let win_y = (card_top - shadow_px).max(monitor_origin.1);
    let mut opts = WindowOptions::default()
        .transparent(true)
        .borderless(true)
        .always_on_top(true)
        .resizable(false)
        .position((win_x, win_y))
        .visible(visible)
        .windows(|w| {
            w.tool_window(true)
                .skip_taskbar(true)
                .no_activate(true)
                .composition_topmost(true)
                .undecorated_shadow(false)
        });
    opts.physical_size = (!headless).then_some((w_px, h_px));
    opts
}

/// Strips `WS_EX_LAYERED` (Gate 17) and installs borderless resize hit-testing on resizable
/// NanoArchive HWNDs (`archive` and `archive_wizard`).
pub(super) fn prepare_archive_hwnd(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    standalone::prepare_window(hwnd);
    strip_layered_style(hwnd);
}

/// Strips `WS_EX_LAYERED` (Gate 17) without adding resize handles (used for the fixed-size HUD).
fn strip_layered_style(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let hwnd_win = HWND(hwnd as *mut _);
    // SAFETY: `IsWindow` validates `hwnd_win` before modifying extended styles.
    unsafe {
        if !IsWindow(Some(hwnd_win)).as_bool() {
            return;
        }
        let ex_style = GetWindowLongPtrW(hwnd_win, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_LAYERED.0) != 0 {
            SetWindowLongPtrW(hwnd_win, GWL_EXSTYLE, (ex_style & !WS_EX_LAYERED.0) as isize);
        }
    }
}
