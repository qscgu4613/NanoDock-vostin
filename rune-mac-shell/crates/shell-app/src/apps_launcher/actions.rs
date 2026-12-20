// Real OS actions for Launchpad right-click icon menu & search-bar `⋮` toolbar menu.

use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::thread;

use shell_ui::{
    AppsLauncherCallbacks, AppsLauncherCategory, LauncherToolbarAction, StartMenuAction,
};
use shell_win32::dock_store::launchpad_layout::LauncherSortMode as StoreSortMode;
use shell_win32::{
    AppCategory, SpotlightEntry, SpotlightItemKind, find_win32_uninstall_command, log_warn,
    open_path_safely, resolve_shortcut_target_path, reveal_in_explorer, run_uninstall_command,
    show_file_properties,
};

use super::controller::AppsLauncherController;
use crate::state::{AppMgrFocusTarget, ShellRuntime, resolve_uwp_aumid};

pub(super) fn resolve_entry_by_id_impl(
    last_ranked_entries: &[SpotlightEntry],
    catalog: &[SpotlightEntry],
    app_id: &str,
    runtime: &ShellRuntime,
) -> Option<SpotlightEntry> {
    let needle = app_id.trim();
    if needle.is_empty() {
        return None;
    }
    let matches_entry = |e: &SpotlightEntry| {
        e.id == needle
            || e.id.eq_ignore_ascii_case(needle)
            || e.aumid
                .as_deref()
                .is_some_and(|a| a.eq_ignore_ascii_case(needle))
    };
    if let Some(found) = last_ranked_entries.iter().find(|e| matches_entry(e)).cloned() {
        return Some(found);
    }
    if let Some(found) = catalog.iter().find(|e| matches_entry(e)).cloned() {
        return Some(found);
    }
    let merged_live = runtime.merged_launcher_catalog(
        runtime
            .spotlight_indexer
            .as_ref()
            .map(|idx| idx.list_launcher_apps_snapshot())
            .unwrap_or_default(),
    );
    if let Some(found) = merged_live.into_iter().find(|e| matches_entry(e)) {
        return Some(found);
    }
    if let Some(rec) = runtime
        .apps_recent_records()
        .into_iter()
        .find(|r| r.id == needle || r.id.eq_ignore_ascii_case(needle))
    {
        return Some(SpotlightEntry {
            id: rec.id,
            title: rec.title,
            subtitle: String::new(),
            kind: SpotlightItemKind::Application,
            category: AppCategory::All,
            launch_path: rec.launch_path,
            hwnd: None,
            command_id: None,
            icon_path: rec.icon_path,
            aumid: rec.aumid,
        });
    }
    let stripped_uwp = needle
        .strip_prefix("uwp:")
        .or_else(|| needle.strip_prefix("UWP:"))
        .map(str::trim)
        .filter(|s| !s.is_empty());
    if let Some(uwp) = runtime.discovered_uwp_apps_snapshot().into_iter().find(|u| {
        let target = stripped_uwp.unwrap_or(needle);
        u.aumid.eq_ignore_ascii_case(target)
    }) {
        return Some(SpotlightEntry {
            id: format!("uwp:{}", uwp.aumid),
            title: uwp.display_name,
            subtitle: uwp.description,
            kind: SpotlightItemKind::Application,
            category: AppCategory::Utilities,
            launch_path: Some(uwp.shell_launch_path),
            hwnd: None,
            command_id: None,
            icon_path: None,
            aumid: Some(uwp.aumid),
        });
    }
    if let Some(aumid) = stripped_uwp {
        return Some(SpotlightEntry {
            id: needle.to_string(),
            title: aumid.to_string(),
            subtitle: String::new(),
            kind: SpotlightItemKind::Application,
            category: AppCategory::Utilities,
            launch_path: Some(PathBuf::from(format!(r"shell:AppsFolder\{aumid}"))),
            hwnd: None,
            command_id: None,
            icon_path: None,
            aumid: Some(aumid.to_string()),
        });
    }
    let direct_path = PathBuf::from(needle);
    if direct_path.is_file() {
        let title = direct_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or(needle)
            .to_string();
        return Some(SpotlightEntry {
            id: needle.to_string(),
            title,
            subtitle: String::new(),
            kind: SpotlightItemKind::Application,
            category: AppCategory::Utilities,
            launch_path: Some(direct_path.clone()),
            hwnd: None,
            command_id: None,
            icon_path: Some(direct_path),
            aumid: None,
        });
    }
    None
}

fn resolve_filesystem_target(
    entry: &shell_win32::SpotlightEntry,
    prefer_target_exe: bool,
) -> Option<PathBuf> {
    if let Some(lp) = entry.launch_path.as_ref() {
        let lp_str = lp.to_string_lossy();
        if !lp_str.to_ascii_lowercase().starts_with("shell:") {
            if prefer_target_exe
                && let Some(target) = resolve_shortcut_target_path(lp)
            {
                return Some(target);
            }
            if lp.exists() {
                return Some(lp.clone());
            }
        }
    }
    if let Some(icon_p) = entry.icon_path.as_ref()
        && icon_p.exists()
    {
        return Some(icon_p.clone());
    }
    None
}

fn find_uwp_install_dir(runtime: &ShellRuntime, aumid: &str) -> Option<PathBuf> {
    runtime
        .discovered_uwp_apps_snapshot()
        .into_iter()
        .find(|u| u.aumid.eq_ignore_ascii_case(aumid))
        .and_then(|u| u.install_dir)
        .filter(|p| p.exists())
}

impl AppsLauncherController {
    /// Reveals the application's target executable/shortcut or UWP install folder in File Explorer.
    pub fn open_app_in_folder(&mut self, app_id: &str, runtime: &Arc<ShellRuntime>) {
        let Some(entry) = self.resolve_entry_by_id(app_id, runtime) else {
            return;
        };
        let target = resolve_filesystem_target(&entry, true);
        let uwp_dir = if target.is_none() {
            resolve_uwp_aumid(entry.aumid.as_deref(), entry.launch_path.as_deref())
                .and_then(|aumid| find_uwp_install_dir(runtime, &aumid))
        } else {
            None
        };
        self.close(runtime);
        if runtime.files_preferences().enabled {
            if let Some(path) = target.or(uwp_dir) {
                runtime.open_files(Some(path));
            }
            return;
        }
        let _ = thread::Builder::new()
            .name("shell-apps-open-folder".into())
            .spawn(move || {
                if let Some(path) = target {
                    if let Err(err) = reveal_in_explorer(&path) {
                        log_warn(format!("Launchpad reveal_in_explorer failed: {err}"));
                    }
                } else if let Some(dir) = uwp_dir
                    && let Err(err) = open_path_safely(&dir)
                {
                    log_warn(format!("Launchpad open UWP install_dir failed: {err}"));
                }
            });
    }

    /// Persists a user-defined display title for `app_id` in `launchpad_layout.json`.
    pub fn rename_app(&mut self, app_id: &str, new_name: &str, runtime: &Arc<ShellRuntime>) {
        let trimmed = new_name.trim();
        if trimmed.is_empty() {
            return;
        }
        let (path, _, _, per_page) = super::classic::layout_path_and_per_page(runtime);
        let mut layout = super::classic::load_cached_layout(&path);
        if layout.rename_app(app_id, trimmed) {
            super::classic::save_layout_async(path, per_page, layout);
        }
        for entry in &mut self.catalog {
            if entry.id == app_id {
                entry.title = trimmed.to_owned();
            }
        }
        for entry in &mut self.last_ranked_entries {
            if entry.id == app_id {
                entry.title = trimmed.to_owned();
            }
        }
    }

    /// Removes `app_id` from in-memory catalog and ensures `launchpad_layout.json` hides/removes it.
    pub fn remove_app_from_launcher(&mut self, app_id: &str, runtime: &Arc<ShellRuntime>) {
        let (path, _, _, per_page) = super::classic::layout_path_and_per_page(runtime);
        let mut layout = super::classic::load_cached_layout(&path);
        if layout.remove_app(app_id) {
            super::classic::save_layout_async(path, per_page, layout);
        }
        self.catalog.retain(|e| e.id != app_id);
        self.last_ranked_entries.retain(|e| e.id != app_id);
    }

    /// Opens the native Windows File Properties dialog for `app_id`.
    pub fn show_app_properties(&mut self, app_id: &str, runtime: &Arc<ShellRuntime>) {
        let Some(entry) = self.resolve_entry_by_id(app_id, runtime) else {
            return;
        };
        let target = resolve_filesystem_target(&entry, false).or_else(|| {
            resolve_uwp_aumid(entry.aumid.as_deref(), entry.launch_path.as_deref())
                .and_then(|aumid| find_uwp_install_dir(runtime, &aumid))
        });
        let Some(path) = target else {
            return;
        };
        self.close(runtime);
        let _ = thread::Builder::new()
            .name("shell-apps-properties".into())
            .spawn(move || {
                if let Err(err) = show_file_properties(0, &path) {
                    log_warn(format!("Launchpad show_file_properties failed: {err}"));
                }
            });
    }

    /// Routes Launchpad right-click uninstallation directly into the built-in NanoAppManager
    /// Uninstall Wizard with full identity hints (`title`, `app_id`, resolved `exe_path`, `aumid`),
    /// never jumping to Windows System Settings (`ms-settings:appsfeatures`).
    pub fn uninstall_app(&mut self, app_id: &str, runtime: &Arc<ShellRuntime>) {
        let Some(entry) = self.resolve_entry_by_id(app_id, runtime) else {
            return;
        };
        let title = entry.title.clone();
        let target_exe = resolve_filesystem_target(&entry, true);
        let aumid = resolve_uwp_aumid(entry.aumid.as_deref(), entry.launch_path.as_deref());
        self.close(runtime);

        let focus_target = AppMgrFocusTarget {
            title: title.clone(),
            app_id: Some(entry.id.clone()),
            exe_path: target_exe.clone(),
            aumid: aumid.clone(),
        };
        if runtime.open_app_manager_for_uninstall(focus_target) {
            return;
        }

        // Fallback only when NanoAppManager window is not mounted (e.g. isolated tests): run
        // registered Win32 uninstaller directly without ever opening Windows Settings.
        let is_uwp = aumid.is_some();
        let _ = thread::Builder::new()
            .name("shell-apps-uninstall".into())
            .spawn(move || {
                if !is_uwp
                    && let Some(cmd) = find_win32_uninstall_command(&title, target_exe.as_deref())
                    && let Err(err) = run_uninstall_command(&cmd)
                {
                    log_warn(format!("Launchpad run_uninstall_command failed: {err}"));
                }
            });
    }

    /// Executes an action from the search-bar rightmost `⋮` menu.
    pub fn handle_toolbar_action(
        &mut self,
        action: LauncherToolbarAction,
        runtime: &Arc<ShellRuntime>,
    ) {
        if action == LauncherToolbarAction::AddApps {
            self.close(runtime);
            runtime.open_add_apps_dialog();
            return;
        }
        if action == LauncherToolbarAction::OpenSettings {
            self.close(runtime);
            runtime.open_settings_page(3);
            return;
        }
        let (path, _, _, per_page) = super::classic::layout_path_and_per_page(runtime);
        let mut layout = super::classic::load_cached_layout(&path);
        let titles = super::classic::catalog_titles_map(&self.catalog);
        let locale = runtime.locale();

        match action {
            LauncherToolbarAction::AutoOrganize => {
                let util_ids = super::classic::collect_utilities_and_tools_ids(&self.catalog);
                layout.auto_organize(
                    &titles,
                    &util_ids,
                    super::classic::utilities_folder_name(locale),
                );
            }
            LauncherToolbarAction::SortByName => {
                layout.sort_items(StoreSortMode::Name, &titles);
            }
            LauncherToolbarAction::SortByDateAdded => {
                layout.sort_items(StoreSortMode::DateAdded, &titles);
            }
            LauncherToolbarAction::SortByRecentlyUsed => {
                layout.sort_items(StoreSortMode::RecentlyUsed, &titles);
            }
            LauncherToolbarAction::ToggleScrollMode => {
                let next = !layout.scroll_mode();
                layout.set_scroll_mode(next);
                super::classic::save_layout_async(path, per_page, layout);
                return;
            }
            LauncherToolbarAction::AddApps | LauncherToolbarAction::OpenSettings => unreachable!(),
        }

        super::classic::save_layout_async(path.clone(), per_page, layout.clone());
        let next_tiles = super::classic::tiles(&layout);
        let next_sort = super::classic::map_store_sort(layout.sort_mode());
        let next_edit = super::classic::edit_handler(layout, path, per_page);
        runtime.update_apps_launcher(move |state| {
            state.sort_mode = next_sort;
            if let Some(c) = &mut state.classic {
                c.set_tiles(next_tiles);
            } else {
                state.set_floating_layout(next_tiles, Some(next_edit));
            }
        });
    }

    /// Executes an action from the persistent Nano Start Menu footer or upward power menu.
    pub fn handle_start_menu_action(
        &mut self,
        action: StartMenuAction,
        runtime: &Arc<ShellRuntime>,
    ) {
        if action == StartMenuAction::OpenLaunchpad {
            let mon = self.target_monitor;
            self.close(runtime);
            runtime.toggle_apps_launcher(mon);
            return;
        }
        self.close(runtime);
        match action {
            StartMenuAction::OpenFiles => {
                if runtime.files_preferences().enabled
                    && let Some(cb) = std::sync::OnceLock::get(&runtime.open_files_cb)
                {
                    cb(None);
                } else {
                    crate::os_services::thread_pool::submit_mta(|| {
                        if let Err(err) = shell_win32::open_file_explorer() {
                            log_warn(format!("StartMenu open_file_explorer failed: {err}"));
                        }
                    });
                }
            }
            StartMenuAction::OpenLaunchpad => unreachable!(),
            StartMenuAction::OpenSystemSettings => {
                crate::os_services::thread_pool::submit_mta(|| {
                    if let Err(err) = shell_win32::open_system_settings() {
                        log_warn(format!("StartMenu open_system_settings failed: {err}"));
                    }
                });
            }
            StartMenuAction::OpenNanoSettings => {
                runtime.open_settings_page(3);
            }
            StartMenuAction::OpenAccountSettings => {
                crate::os_services::thread_pool::submit_mta(|| {
                    if let Err(err) = shell_win32::open_settings_uri("ms-settings:yourinfo") {
                        log_warn(format!("StartMenu open account settings failed: {err}"));
                    }
                });
            }
            StartMenuAction::Lock => {
                crate::os_services::thread_pool::submit_mta(|| {
                    if let Err(err) = shell_win32::lock_workstation() {
                        log_warn(format!("StartMenu lock_workstation failed: {err}"));
                    }
                });
            }
            StartMenuAction::Sleep => {
                crate::os_services::thread_pool::submit_mta(|| {
                    if let Err(err) = shell_win32::sleep_system() {
                        log_warn(format!("StartMenu sleep_system failed: {err}"));
                    }
                });
            }
            StartMenuAction::Restart => {
                crate::os_services::thread_pool::submit_mta(|| {
                    if let Err(err) = shell_win32::restart_system() {
                        log_warn(format!("StartMenu restart_system failed: {err}"));
                    }
                });
            }
            StartMenuAction::Shutdown => {
                crate::os_services::thread_pool::submit_mta(|| {
                    if let Err(err) = shell_win32::shutdown_system() {
                        log_warn(format!("StartMenu shutdown_system failed: {err}"));
                    }
                });
            }
            StartMenuAction::SignOut => {
                crate::os_services::thread_pool::submit_mta(|| {
                    if let Err(err) = shell_win32::sign_out_user() {
                        log_warn(format!("StartMenu sign_out_user failed: {err}"));
                    }
                });
            }
        }
    }
}

/// Builds [`AppsLauncherCallbacks`] routing search/category filtering, launch + recent tracking,
/// live Pin/Unpin, Start Menu footer/power actions, and Escape dismissal into
/// `AppsLauncherController` and `ShellRuntime`.
pub fn build_apps_launcher_callbacks(
    runtime: Arc<ShellRuntime>,
    controller: Arc<Mutex<AppsLauncherController>>,
) -> AppsLauncherCallbacks {
    super::classic::wire_refresh(&runtime, &controller);
    if let Ok(mut ctrl) = controller.lock() {
        ctrl.self_weak = Some(Arc::downgrade(&controller));
    }

    let rt_q = Arc::clone(&runtime);
    let ctrl_q = Arc::clone(&controller);
    let on_query_or_category_change_sync = Arc::new(move |query: &str, cat: AppsLauncherCategory| {
        if let Ok(mut ctrl) = ctrl_q.lock() {
            ctrl.apply_query_or_category_sync(query, cat, &rt_q)
        } else {
            Vec::new()
        }
    });

    let rt_ssearch = Arc::clone(&runtime);
    let ctrl_ssearch = Arc::clone(&controller);
    let on_start_search_sync = Arc::new(move |query: &str| {
        if let Ok(mut ctrl) = ctrl_ssearch.lock() {
            ctrl.run_start_search_sync(query, &rt_ssearch)
        } else {
            Vec::new()
        }
    });

    let rt_sact = Arc::clone(&runtime);
    let ctrl_sact = Arc::clone(&controller);
    let on_start_search_action =
        Arc::new(move |item_id: &str, action: shell_ui::StartSearchAction| {
            if let Ok(mut ctrl) = ctrl_sact.lock() {
                ctrl.execute_start_search_action(item_id, action, &rt_sact);
            }
        });

    let rt_vmode = Arc::clone(&runtime);
    let ctrl_vmode = Arc::clone(&controller);
    let on_view_mode_change = Arc::new(move |mode: shell_ui::StartMenuViewMode| {
        if let Ok(ctrl) = ctrl_vmode.lock() {
            ctrl.handle_view_mode_change(mode, &rt_vmode);
        }
    });

    let rt_launch = Arc::clone(&runtime);
    let ctrl_launch = Arc::clone(&controller);
    let on_launch_app = Arc::new(move |app_id: &str| {
        if let Ok(mut ctrl) = ctrl_launch.lock() {
            ctrl.launch_app_by_id(app_id, &rt_launch);
        }
    });

    let rt_pin = Arc::clone(&runtime);
    let ctrl_pin = Arc::clone(&controller);
    let on_toggle_pin_app = Arc::new(move |app_id: &str, should_pin: bool| {
        if let Ok(ctrl) = ctrl_pin.lock() {
            ctrl.toggle_pin_app(app_id, should_pin, &rt_pin);
        }
    });

    let rt_dismiss = Arc::clone(&runtime);
    let ctrl_dismiss = Arc::clone(&controller);
    let on_dismiss = Arc::new(move || {
        if let Ok(mut ctrl) = ctrl_dismiss.lock() {
            ctrl.close(&rt_dismiss);
        }
    });

    let visible_start = controller
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .visible_start_handle();
    let on_visible_range_change = Arc::new(move |first_idx: usize| {
        visible_start.store(first_idx, Ordering::Relaxed);
    });

    let rt_folder = Arc::clone(&runtime);
    let ctrl_folder = Arc::clone(&controller);
    let on_open_in_folder = Arc::new(move |app_id: &str| {
        if let Ok(mut ctrl) = ctrl_folder.lock() {
            ctrl.open_app_in_folder(app_id, &rt_folder);
        }
    });

    let rt_rename = Arc::clone(&runtime);
    let ctrl_rename = Arc::clone(&controller);
    let on_rename_app = Arc::new(move |app_id: &str, new_name: &str| {
        if let Ok(mut ctrl) = ctrl_rename.lock() {
            ctrl.rename_app(app_id, new_name, &rt_rename);
        }
    });

    let rt_remove = Arc::clone(&runtime);
    let ctrl_remove = Arc::clone(&controller);
    let on_remove_app = Arc::new(move |app_id: &str| {
        if let Ok(mut ctrl) = ctrl_remove.lock() {
            ctrl.remove_app_from_launcher(app_id, &rt_remove);
        }
    });

    let rt_props = Arc::clone(&runtime);
    let ctrl_props = Arc::clone(&controller);
    let on_show_properties = Arc::new(move |app_id: &str| {
        if let Ok(mut ctrl) = ctrl_props.lock() {
            ctrl.show_app_properties(app_id, &rt_props);
        }
    });

    let rt_uninstall = Arc::clone(&runtime);
    let ctrl_uninstall = Arc::clone(&controller);
    let on_uninstall_app = Arc::new(move |app_id: &str| {
        if let Ok(mut ctrl) = ctrl_uninstall.lock() {
            ctrl.uninstall_app(app_id, &rt_uninstall);
        }
    });

    let rt_toolbar = Arc::clone(&runtime);
    let ctrl_toolbar = Arc::clone(&controller);
    let on_toolbar_action = Arc::new(move |action: LauncherToolbarAction| {
        if let Ok(mut ctrl) = ctrl_toolbar.lock() {
            ctrl.handle_toolbar_action(action, &rt_toolbar);
        }
    });

    let rt_drop = Arc::clone(&runtime);
    let on_drop_add_apps = Arc::new(move |paths: Vec<PathBuf>| {
        if !paths.is_empty() {
            let _ = rt_drop.add_custom_apps_to_launchpad(&paths);
        }
    });

    let rt_start = Arc::clone(&runtime);
    let ctrl_start = Arc::clone(&controller);
    let on_start_menu_action = Arc::new(move |action: StartMenuAction| {
        if let Ok(mut ctrl) = ctrl_start.lock() {
            ctrl.handle_start_menu_action(action, &rt_start);
        }
    });

    let ctrl_progress = Arc::clone(&controller);
    let on_open_progress = Arc::new(move |progress: f32| {
        if let Ok(mut ctrl) = ctrl_progress.lock() {
            ctrl.sync_backdrop_opacity(progress);
        }
    });

    let rt_close_done = Arc::clone(&runtime);
    let ctrl_close_done = Arc::clone(&controller);
    let on_close_animation_complete = Arc::new(move || {
        let rt_ui = Arc::clone(&rt_close_done);
        let ctrl_ui = Arc::clone(&ctrl_close_done);
        rt_close_done.update_apps_launcher(move |state| {
            if let Ok(mut ctrl) = ctrl_ui.lock() {
                ctrl.finish_close_animation(state, &rt_ui);
            }
        });
    });

    AppsLauncherCallbacks {
        on_query_or_category_change: None,
        on_query_or_category_change_sync: Some(on_query_or_category_change_sync),
        on_start_search_sync: Some(on_start_search_sync),
        on_start_search_action: Some(on_start_search_action),
        on_view_mode_change: Some(on_view_mode_change),
        on_launch_app: Some(on_launch_app),
        on_toggle_pin_app: Some(on_toggle_pin_app),
        on_open_in_folder: Some(on_open_in_folder),
        on_rename_app: Some(on_rename_app),
        on_remove_app: Some(on_remove_app),
        on_show_properties: Some(on_show_properties),
        on_uninstall_app: Some(on_uninstall_app),
        on_toolbar_action: Some(on_toolbar_action),
        on_drop_add_apps: Some(on_drop_add_apps),
        on_start_menu_action: Some(on_start_menu_action),
        on_dismiss: Some(on_dismiss),
        on_visible_range_change: Some(on_visible_range_change),
        on_open_progress: Some(on_open_progress),
        on_close_animation_complete: Some(on_close_animation_complete),
    }
}
