//! Rune `WindowSpec` host registration, Win32 non-layered transparent window setup, and
//! `ShellRuntime` hook binding for NanoFiles.

use std::sync::{Arc, Mutex, Weak};

use rune::{AnyWindowSpec, App, AppSpec, Tx, WindowGeometry, WindowHandle, WindowOptions, WindowSpec};
use shell_ui::files::{
    NANOFILES_COMMAND_BAR_HEIGHT_DIP, NANOFILES_DEFAULT_SIZE, NANOFILES_MIN_SIZE,
    NANOFILES_TAB_BAR_HEIGHT_DIP, NANOFILES_TOOLBAR_HEIGHT_DIP, NanoFilesState, files_view,
    handle_files_key_shortcut,
};
use shell_win32::{FilesDropEffect, FilesDropEvent, register_files_drop_target};
use shell_win32::folder_handler::FolderOpen;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, IsWindow, SetWindowLongPtrW, WS_EX_LAYERED,
};

use crate::app::bootstrap::extract_win32_hwnd;
use crate::app::standalone;
use crate::state::ShellRuntime;

use super::controller::FilesWindowController;
use super::instances::{self, Controller};
use super::routing::map_new_file_templates;
use super::scenes::{FILES_SCENES, apply_initial_scene};

fn on_files_window_geometry(state: &mut NanoFilesState, geom: WindowGeometry, tx: &mut Tx) -> bool {
    let scale = if geom.scale_factor.is_finite() && geom.scale_factor > 0.0 {
        geom.scale_factor as f32
    } else {
        1.0
    };
    let w_dip = (geom.physical_size.0 as f32) / scale;
    let h_dip = (geom.physical_size.1 as f32) / scale;
    let top_tabs_h = if state.primary_pane.tabs.len() >= 2 {
        NANOFILES_TAB_BAR_HEIGHT_DIP
    } else {
        0.0
    };
    let header_h = top_tabs_h + NANOFILES_TOOLBAR_HEIGHT_DIP + NANOFILES_COMMAND_BAR_HEIGHT_DIP;
    state.viewport_height = (h_dip - header_h).max(160.0);
    if let Some(arc) = tx.window_key().and_then(instances::find)
        && let Ok(mut ctrl) = arc.lock()
    {
        ctrl.on_window_geometry(w_dip, h_dip);
    }
    false
}

/// Builds the lazy `"files"` Rune `WindowSpec` and wires `open_files_cb`, `files_prefs_sync_cb`,
/// and `files_appearance_sync_cb` onto `runtime`.
///
/// In live mode (`headless == false`), the window uses `.windowless().release_gpu_when_closed()`
/// and creates **zero** `FilesEngine`, directory watcher, thumbnail worker, or GPU surface until
/// the user explicitly opens NanoFiles.
pub fn window_spec(
    runtime: &Arc<ShellRuntime>,
    initially_visible: bool,
    initial_theme: (bool, bool),
    headless: bool,
    initial_scene: Option<&str>,
) -> AnyWindowSpec {
    let (mut app, controller) = build_window(runtime, initial_theme, headless, initial_scene);
    if !headless {
        app = app.windowless().release_gpu_when_closed();
    }
    wire_runtime_callbacks(runtime, &controller);
    WindowSpec::from_app("files", app)
        .options(files_window_options(runtime, initially_visible, 0))
        .boxed()
}

pub(super) fn build_window(
    runtime: &Arc<ShellRuntime>,
    initial_theme: (bool, bool),
    headless: bool,
    initial_scene: Option<&str>,
) -> (App<NanoFilesState>, Controller) {
    let (dark, reduce_transparency) = initial_theme;
    let locale = runtime.locale();
    let prefs = runtime.files_preferences();
    let tiled_sidebar = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .preferences
        .tiled_sidebar;

    let spec = AppSpec {
        scenes: FILES_SCENES,
        ..AppSpec::new(
            "NanoFiles",
            NANOFILES_DEFAULT_SIZE,
            NanoFilesState::default,
            files_view,
        )
    };

    let mut initial_state = if headless {
        let mut st = NanoFilesState::sample_state(dark, reduce_transparency, false);
        if let Some(scene) = initial_scene {
            apply_initial_scene(&mut st, scene);
        }
        st
    } else {
        NanoFilesState {
            locale,
            dark,
            reduce_transparency,
            tiled_sidebar,
            show_drop_shelf: prefs.show_drop_shelf,
            archive_enabled: runtime.archive_preferences().enabled,
            show_path_bar: prefs.show_path_bar,
            new_file_templates: map_new_file_templates(&prefs.new_file_templates),
            compact_rows: prefs.compact_rows,
            folders_first: prefs.folders_first,
            ..NanoFilesState::default()
        }
    };

    if !headless {
        super::sidebar::sync_sidebar(&prefs, &mut initial_state);
    }
    let mut app = standalone::app(spec);
    let handle = app.handle();
    let mut controller = FilesWindowController::new(
        handle.clone(),
        Arc::downgrade(runtime),
        prefs,
        locale,
        dark,
        reduce_transparency,
        tiled_sidebar,
        headless,
    );
    controller.drop_bounds = initial_state.drop_bounds.clone();
    let controller = Arc::new(Mutex::new(controller));

    let source = Arc::downgrade(&controller);
    initial_state.on_window_drop = Some(Arc::new(move |point, paths, move_items| {
        super::windows::drop_at(&source, point, paths, move_items)
    }));
    initial_state.on_build_drag_ghost = Some(Arc::new(move |label, count, is_dir, dark, scale| {
        let bmp = shell_win32::render_compact_drag_ghost_pill(label, count, is_dir, dark, scale)?;
        let img = rune::DragImage::rgba(bmp.width_px, bmp.height_px, &bmp.rgba)?;
        Some(
            img.size(bmp.width_dip, bmp.height_dip)
                .hotspot(bmp.hotspot_dip.0, bmp.hotspot_dip.1),
        )
    }));
    let ctrl_act = Arc::downgrade(&controller);
    let handle_act = handle.clone();
    initial_state.on_action = Some(Arc::new(move |action| {
        let weak_ui = std::sync::Weak::clone(&ctrl_act);
        handle_act.update(move |state, _| {
            if let Some(arc) = weak_ui.upgrade()
                && let Ok(mut ctrl) = arc.lock()
            {
                ctrl.handle_action(action, state, &weak_ui);
            }
        });
    }));

    app = app
        .init(move || initial_state)
        .on_modifiers(|state, mods, _| state.option_alt_held = mods.shift)
        .on_key_capture(handle_files_key_shortcut)
        .on_window_geometry(on_files_window_geometry);

    if !headless {
        let ctrl_open = Arc::clone(&controller);
        let ctrl_rel = Arc::clone(&controller);
        app = app
            .on_focus(|state, focused, tx| {
                state.window_active = focused;
                if focused && let Some(key) = tx.window_key() {
                    instances::focus(key);
                    if let Some(arc) = instances::find(key)
                        && let Ok(mut ctrl) = arc.try_lock()
                    {
                        ctrl.refresh_cut_state_from_clipboard(state);
                    }
                }
            })
            .on_window(move |wh| {
                instances::register(wh.key(), &ctrl_open);
                if let Some(hwnd) = extract_win32_hwnd(wh)
                    && let Ok(mut ctrl) = ctrl_open.lock()
                {
                    ctrl.attach_hwnd(wh, hwnd, &ctrl_open);
                }
            })
            .on_window_released(move |wh| {
                instances::unregister(wh.key());
                if let Ok(mut ctrl) = ctrl_rel.lock() {
                    ctrl.on_window_released();
                }
            });
    }

    (app, controller)
}

fn wire_runtime_callbacks(
    runtime: &Arc<ShellRuntime>,
    controller: &Arc<Mutex<FilesWindowController>>,
) {
    let primary = Arc::downgrade(controller);
    let owner = Arc::downgrade(runtime);
    let _ = runtime.open_files_cb.set(Arc::new(move |path| {
        let Some(runtime) = owner.upgrade() else { return };
        let rt = runtime.clone();
        let primary = primary.clone();
        runtime.menubar_handle.update_if(move |_, _| {
            let target = instances::preferred(&primary);
            let Some(host) = target.upgrade() else { return false };
            let Ok(mut ctrl) = host.lock() else { return false };
            let prefer_existing = rt.nano_window_open_behavior()
                == shell_win32::NanoWindowOpenBehavior::PreferExisting;
            let live_open =
                ctrl.is_open && ctrl.hwnd != 0 && shell_win32::is_live_window(ctrl.hwnd);
            if live_open && path.is_none() && prefer_existing {
                ctrl.present_window();
            } else if live_open && (path.is_none() || !ctrl.prefs.open_in_new_tab) {
                drop(ctrl);
                instances::spawn_on_ui(&rt, path);
            } else {
                ctrl.open_window(&target, path);
            }
            false
        });
    }));

    let new_primary = Arc::downgrade(controller);
    let new_owner = Arc::downgrade(runtime);
    let _ = runtime.open_new_files_cb.set(Arc::new(move |path| {
        let Some(runtime) = new_owner.upgrade() else { return };
        let rt = runtime.clone();
        let primary = new_primary.clone();
        runtime.menubar_handle.update_if(move |_, _| {
            let target = instances::preferred(&primary);
            let Some(host) = target.upgrade() else { return false };
            let Ok(mut ctrl) = host.lock() else { return false };
            if ctrl.is_open {
                drop(ctrl);
                instances::spawn_on_ui(&rt, path);
            } else {
                ctrl.open_window(&target, path);
            }
            false
        });
    }));

    let reveal_primary = Arc::downgrade(controller);
    let reveal_owner = Arc::downgrade(runtime);
    let _ = runtime.reveal_files_cb.set(Arc::new(move |dir, select| {
        let Some(runtime) = reveal_owner.upgrade() else { return };
        let rt = runtime.clone();
        let primary = reveal_primary.clone();
        runtime.menubar_handle.update_if(move |_, _| {
            let target = instances::preferred(&primary);
            let Some(host) = target.upgrade() else { return false };
            let Ok(mut ctrl) = host.lock() else { return false };
            if ctrl.is_open && !ctrl.prefs.open_in_new_tab {
                drop(ctrl);
                instances::spawn_on_ui_reveal(&rt, dir, select);
            } else {
                ctrl.reveal_in_window(&target, dir, select);
            }
            false
        });
    }));

    let external = Arc::downgrade(controller);
    let rt = Arc::downgrade(runtime);
    let _ = runtime.open_shell_folder_cb.set(Arc::new(move |request| {
        match request {
            FolderOpen::NewWindow => {
                if let Some(runtime) = rt.upgrade()
                    && runtime.nano_window_open_behavior()
                        == shell_win32::NanoWindowOpenBehavior::PreferExisting
                {
                    runtime.open_files(None);
                    true
                } else {
                    instances::open_new(&rt)
                }
            }
            FolderOpen::Browse { path, selection } => {
                open_shell_folder(&instances::preferred(&external), path, selection)
            }
        }
    }));

    let _ = runtime.files_prefs_sync_cb.set(Arc::new(move |prefs| {
        for arc in instances::live() {
            if let Ok(mut ctrl) = arc.lock() {
                ctrl.apply_preferences(prefs);
            }
        }
    }));

    let _ = runtime.files_archive_enabled_sync_cb.set(Arc::new(move |enabled| {
        for arc in instances::live() {
            if let Ok(mut ctrl) = arc.lock() {
                ctrl.apply_archive_enabled(enabled);
            }
        }
    }));

    let _ = runtime
        .files_appearance_sync_cb
        .set(Arc::new(move |dark, reduce_tp, locale, tiled| {
            for arc in instances::live() {
                if let Ok(mut ctrl) = arc.lock() {
                    ctrl.sync_appearance(dark, reduce_tp, locale, tiled);
                }
            }
        }));
}

pub(super) fn open_shell_folder(
    external: &Weak<Mutex<FilesWindowController>>,
    path: std::path::PathBuf,
    selection: Vec<std::path::PathBuf>,
) -> bool {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    let Some(arc) = external.upgrade() else { return false };
    let (reply, result) = std::sync::mpsc::sync_channel(1);
    let handle = {
        let Ok(mut ctrl) = arc.lock() else { return false };
        if std::time::Instant::now() >= deadline {
            return false;
        }
        let request = super::workspace::PendingOpen {
            generation: 0,
            location: shell_files::BrowseLocation::Local(path),
            deadline,
            selection,
            reply,
        };
        ctrl.prepare_shell_folder(external, request);
        ctrl.handle.clone()
    };
    let remaining = deadline.saturating_duration_since(std::time::Instant::now());
    let acknowledgement = result.recv_timeout(remaining);
    if let Ok(false) = acknowledgement {
        return false;
    }
    if acknowledgement.is_err() {
        // A slow frame or pane refresh can consume the mount callback. Check
        // ownership under the same lock that commits or cancels the navigation.
        let Ok(mut ctrl) = arc.lock() else { return false };
        if ctrl.pending_open.as_ref().is_some_and(|r| r.deadline == deadline) {
            ctrl.reject_shell_folder();
            return false;
        }
        if ctrl.last_shell_open != Some(deadline) || !ctrl.is_open {
            return false;
        }
    }
    // Rune mounts the first pane before showing the native window. Only
    // relinquish the original Explorer view after Windows has a replacement.
    let show_deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
    while !handle.is_visible() {
        if handle.window_error().is_some() || std::time::Instant::now() >= show_deadline {
            shell_win32::log_warn("[NanoFiles] Folder view did not become visible");
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    true
}

pub(super) fn files_window_options(
    runtime: &ShellRuntime,
    visible: bool,
    cascade: usize,
) -> WindowOptions {
    standalone::options(
        runtime,
        NANOFILES_DEFAULT_SIZE,
        NANOFILES_MIN_SIZE,
        visible,
        cascade,
    )
}

/// Keep NanoFiles on Rune's non-layered DirectComposition surface.
pub(super) fn prepare_files_hwnd(hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    standalone::prepare_window(hwnd);
    let hwnd_win = HWND(hwnd as *mut _);
    // SAFETY: `IsWindow` validates `hwnd_win` before modifying extended styles.
    unsafe {
        if !IsWindow(Some(hwnd_win)).as_bool() {
            return;
        }
        let ex_style = GetWindowLongPtrW(hwnd_win, GWL_EXSTYLE) as u32;
        if (ex_style & WS_EX_LAYERED.0) != 0 {
            let cleaned = ex_style & !WS_EX_LAYERED.0;
            SetWindowLongPtrW(hwnd_win, GWL_EXSTYLE, cleaned as isize);
        }
    }
}

impl FilesWindowController {
    /// Attaches Win32 styling and OLE `IDropTarget` to the live HWND.
    pub(super) fn attach_hwnd(
        &mut self,
        handle: &WindowHandle,
        hwnd: isize,
        self_arc: &Arc<Mutex<Self>>,
    ) {
        self.window_handle = Some(handle.clone());
        let prev_hwnd = self.hwnd;
        self.hwnd = hwnd;
        if prev_hwnd != 0 && prev_hwnd != hwnd {
            shell_win32::unregister_own_app_window(prev_hwnd);
            if let Some(rt) = self.runtime.upgrade() {
                rt.notify_stage_manager_own_app_closed(prev_hwnd);
            }
        }
        shell_win32::register_own_app_window(
            hwnd,
            shell_win32::OwnAppWindowSpec::new(shell_win32::OWN_APP_ID_FILES, "NanoFiles"),
        );
        prepare_files_hwnd(hwnd);
        if let Some(rt) = self.runtime.upgrade() {
            rt.request_tracker_refresh(false);
            rt.notify_stage_manager_own_app_shown(hwnd);
        }

        // A repeated callback for the same window must keep its staged attachments alive.
        if prev_hwnd == hwnd && self.drop_target.is_some() {
            return;
        }
        self.drop_target = None;
        let weak_drop = Arc::downgrade(self_arc);
        match register_files_drop_target(
            hwnd,
            Arc::new(move |ev: FilesDropEvent| {
                let Some(arc) = weak_drop.upgrade() else {
                    return FilesDropEffect::None;
                };
                let Ok(mut ctrl) = arc.lock() else {
                    return FilesDropEffect::None;
                };
                ctrl.handle_ole_drop_event(ev)
            }),
        ) {
            Ok(guard) => self.drop_target = Some(guard),
            Err(err) => eprintln!("[shell-app] NanoFiles register_files_drop_target failed: {err}"),
        }
    }

    pub(super) fn on_window_geometry(&mut self, width_dip: f32, height_dip: f32) {
        self.window_size_dip = (width_dip.max(1.0), height_dip.max(1.0));
    }

    /// LIFO teardown invoked by Rune's `on_window_released` right before HWND/GPU destruction.
    pub(super) fn on_window_released(&mut self) {
        let old_hwnd = self.hwnd;
        self.drop_target = None;
        self.window_handle = None;
        self.hwnd = 0;
        if old_hwnd != 0 {
            shell_win32::unregister_own_app_window(old_hwnd);
            if let Some(rt) = self.runtime.upgrade() {
                rt.request_tracker_refresh(false);
                rt.notify_stage_manager_own_app_closed(old_hwnd);
            }
        }
        self.on_window_closed();
    }
}
