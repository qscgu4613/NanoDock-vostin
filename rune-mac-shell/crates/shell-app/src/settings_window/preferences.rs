use super::settings_shot::{apply_shot_set_value, pick_shot_save_directory_sta};
use crate::state::{ShellRuntime, ShotTriggerAction};
use Label::*;
use shell_ui::{
    UiLocale,
    onboarding::OnboardingSelection,
    settings_window::{Change, Label, PAGE_COMPONENTS},
};
use shell_win32::{
    DockEdge, ShellSettings,
    dock_store::{AutostartMode, GlassStyle, HotCornerAction, MinimizeEffect},
};

pub(super) const ACTIONS: [(HotCornerAction, Label); 6] = [
    (HotCornerAction::Off, Off),
    (HotCornerAction::Launcher, Apps),
    (HotCornerAction::Desktop, Desktop),
    (HotCornerAction::TaskView, Tasks),
    (HotCornerAction::ControlCenter, Controls),
    (HotCornerAction::Notifications, Notifications),
];
pub(super) const CORNERS: [Label; 4] = [TopLeft, TopRight, BottomLeft, BottomRight];

impl ShellRuntime {
    pub fn pending_archive_recommend_prompt(
        &self,
    ) -> Option<shell_ui::settings_window::ArchiveRecommendPrompt> {
        if self.is_headless {
            return None;
        }
        let arc = self.archive_preferences();
        if arc.enabled || arc.onboarding_prompt_dismissed {
            return None;
        }
        let detected_tools = shell_archive::codecs::detect_installed_archive_tools();
        Some(shell_ui::settings_window::ArchiveRecommendPrompt { detected_tools })
    }

    pub fn is_onboarding_completed(&self) -> bool {
        self.settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .onboarding_completed
    }

    pub fn complete_first_run_with_all_enabled(&self) {
        if self.is_onboarding_completed() {
            return;
        }
        let _ = self.change_preference(Change::DismissFirstRunSetup);
    }

    pub fn open_first_run_components_settings(&self) {
        if let Some(window) = std::sync::OnceLock::get(&self.settings_window) {
            let data = self.settings_data();
            let already_done = data.onboarding_completed;
            window.update(move |s, _| {
                s.data = data;
                if already_done {
                    s.first_run_setup_locked = false;
                    s.lock_notice = None;
                    s.component_draft = s.data.components;
                } else {
                    s.enter_first_run_components();
                }
            });
            shell_win32::allow_set_foreground_window_any();
            window.open();
            window.show();
            window.focus();
        }
    }

    pub fn refresh_settings_window(&self) {
        let windows = self.settings_windows.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if windows.is_empty() { return; }
        let data = self.settings_data();
        let clear_prompt = {
            let arc = self.archive_preferences();
            arc.enabled || arc.onboarding_prompt_dismissed
        };
        for window in windows.into_values() {
            let data = data.clone();
            window.update(move |s, _| {
                let completed = data.onboarding_completed;
                let components = data.components;
                s.data = data;
                if completed {
                    if s.first_run_setup_locked {
                        s.first_run_setup_locked = false;
                        s.lock_notice = None;
                        s.component_draft = components;
                    } else if s.page != PAGE_COMPONENTS {
                        s.component_draft = components;
                    }
                }
                if clear_prompt {
                    s.archive_recommend_prompt = None;
                }
            });
        }
    }

    pub fn open_settings_page(&self, page: usize) {
        self.show_settings_window(Some(page), false);
    }

    pub fn open_settings_window(&self) {
        self.show_settings_window(None, false);
    }

    /// Explicitly opens a new NanoDock Settings window regardless of the default reuse preference.
    pub fn open_new_settings_window(&self, page: Option<usize>) {
        self.show_settings_window(page, true);
    }

    fn show_settings_window(&self, page: Option<usize>, force_new: bool) {
        if !self.is_onboarding_completed() && !self.is_headless {
            self.open_first_run_components_settings();
            return;
        }
        let prefer_existing = !force_new
            && self.nano_window_open_behavior()
                == shell_win32::NanoWindowOpenBehavior::PreferExisting;
        let existing = self.pick_existing_settings_window();
        if let Some((hwnd, target)) = existing {
            if prefer_existing {
                let data = self.settings_data();
                let prompt = self.pending_archive_recommend_prompt();
                target.update(move |s, _| {
                    s.first_run_setup_locked = false;
                    s.lock_notice = None;
                    s.components_saved_feedback = false;
                    s.component_draft = data.components;
                    if let Some(page) = page.filter(|&i| i < data.pages.len()) {
                        s.page = page;
                    } else if s.page == PAGE_COMPONENTS {
                        s.page = 0;
                    }
                    s.data = data;
                    s.archive_recommend_prompt = prompt;
                    s.error = None;
                    s.confirming = None;
                    s.open_list = None;
                    s.sliding = None;
                    s.set_recording_shortcut(None);
                });
                crate::state::window_focus::present_window_handle(&target, hwnd);
                return;
            }
            if let Some(open) = std::sync::OnceLock::get(&self.new_settings_cb) {
                open(page);
                return;
            }
        }
        if let Some(window) = std::sync::OnceLock::get(&self.settings_window) {
            let data = self.settings_data();
            let prompt = self.pending_archive_recommend_prompt();
            window.update(move |s, _| {
                s.first_run_setup_locked = false;
                s.lock_notice = None;
                s.components_saved_feedback = false;
                s.component_draft = data.components;
                if let Some(page) = page.filter(|&i| i < data.pages.len()) {
                    s.page = page;
                } else if s.page == PAGE_COMPONENTS {
                    s.page = 0;
                }
                s.data = data;
                s.archive_recommend_prompt = prompt;
                s.error = None;
                s.confirming = None;
                s.open_list = None;
                s.sliding = None;
                s.set_recording_shortcut(None);
            });
            window.open();
            window.show();
            window.focus();
        }
    }

    fn desktop_visibility_change(&self, change: &Change) -> Option<bool> {
        match change {
            Change::Set(HideDesktop, value) => Some(*value == 0),
            Change::Command(Reset | ClearData)
                if self
                    .settings_store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .settings()
                    .preferences
                    .hide_desktop =>
            {
                Some(true)
            }
            _ => None,
        }
    }

    pub fn change_preference(&self, change: Change) -> Result<(), String> {
        if matches!(
            change,
            Change::Command(AddApp | ImportTaskbar | ImportDesktop) | Change::DockAction(..)
        ) {
            return self.edit_dock_preference(change);
        }
        if matches!(change, Change::Command(ClearCache)) {
            return self.clear_icon_cache();
        }
        if matches!(change, Change::Command(ShotClearHistory)) {
            shell_capture::ShotHistoryStore::default_store().clear_all()?;
            self.trigger_shot_action(ShotTriggerAction::ClearHistory);
            self.refresh_settings_window();
            return Ok(());
        }
        if matches!(change, Change::Command(FilesClearThumbnailCache)) {
            if let Some(cache) =
                shell_win32::icon_cache::DiskIconCache::open_default_file_thumbnails()
            {
                let _ = cache.clear_all();
            }
            return Ok(());
        }
        if matches!(change, Change::Command(ArchiveClearVault)) {
            shell_archive::crypto::DpapiPasswordVault::new()
                .clear()
                .map_err(|e| e.to_string())?;
            self.sync_archive_prefs(&self.archive_preferences());
            self.refresh_settings_window();
            return Ok(());
        }
        if let Change::Command(label) = change
            && let Some(res) =
                super::settings_pages::search_pages::try_handle_search_command(self, label)
                    .or_else(|| {
                        super::settings_pages::appmgr_pages::try_handle_appmgr_command(self, label)
                    })
        {
            return res;
        }
        if matches!(change, Change::Command(CheckShortcutConflicts)) {
            if let Some(cb) = std::sync::OnceLock::get(&self.shortcut_reload_cb) {
                cb();
            }
            self.refresh_settings_window();
            return Ok(());
        }
        let desktop_change = self.desktop_visibility_change(&change);
        let restore_files = matches!(change, Change::Command(FilesRestoreExplorer));
        let restore_archive = matches!(change, Change::Command(ArchiveRestoreAssoc));
        let clear_all = matches!(change, Change::Command(ClearData));
        let components_changed = matches!(
            change,
            Change::SaveComponents(_) | Change::DismissFirstRunSetup
        );
        let chosen = if matches!(
            change,
            Change::Command(Exclusions | DockBlock | NotificationBlock | CustomTray)
        ) {
            let Some(path) = shell_win32::icons::pick_application_file(0) else {
                return Ok(());
            };
            Some(path)
        } else if matches!(change, Change::Command(RadialAddCustom)) {
            let Some(path) = shell_win32::icons::pick_shortcut_or_exe_file(0) else {
                return Ok(());
            };
            Some(path)
        } else if matches!(change, Change::Command(ShotChooseSaveDirectory)) {
            if self.is_headless {
                return Ok(());
            }
            let current_dir = {
                let store = self
                    .settings_store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let raw = store.settings().preferences.shot.save_directory.trim();
                if raw.is_empty() {
                    Some(shell_capture::default_save_directory())
                } else {
                    Some(std::path::PathBuf::from(raw))
                }
            };
            let Some(path) = pick_shot_save_directory_sta(current_dir) else {
                return Ok(());
            };
            Some(path)
        } else if matches!(change, Change::Command(FilesAddBookmark)) {
            if self.is_headless {
                return Ok(());
            }
            let title = FilesAddBookmark.text(self.locale()).to_owned();
            let picked = std::thread::Builder::new()
                .name("files-bookmark-picker".into())
                .spawn(move || shell_win32::pick_folder_dialog(0, &title))
                .ok()
                .and_then(|handle| handle.join().ok())
                .flatten();
            let Some(path) = picked else {
                return Ok(());
            };
            Some(path)
        } else {
            None
        };
        // Do RPC before taking the shared settings lock. Re-read the latest snapshot
        // afterwards so that concurrent edits to other pages are preserved.
        let login = match change {
            Change::Set(Login, index) => Some(index),
            Change::Command(Reset | ClearData) => Some(0),
            _ => None,
        };
        let old = if let Some(index) = login {
            let mode = login_mode(index);
            let previous = shell_win32::autostart::change(mode)
                .map_err(|error| login_error(self.locale(), error.code()))?;
            (mode != previous).then_some(previous)
        } else {
            None
        };
        let old_desktop = if let Some(show) = desktop_change {
            let previous = shell_win32::are_desktop_icons_visible();
            if let Err(e) = shell_win32::set_desktop_icons_visible(show) {
                return Err(rollback_login(old, self.locale(), e.to_string()));
            }
            Some(previous)
        } else {
            None
        };
        let mut store = self
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let previous = store.settings().clone();
        let mut cfg = previous.clone();

        match change {
            Change::StackChoice(path, label, index) => {
                use shell_win32::dock_store::{StackSort, StackView};
                if let Some(stack) = cfg.folder_stacks.iter_mut().find(|s| s.path == path) {
                    if label == StackViewMode {
                        stack.view =
                            [StackView::List, StackView::Grid, StackView::Fan][index.min(2)];
                    } else {
                        stack.sort =
                            [StackSort::Modified, StackSort::Name, StackSort::Added][index.min(2)];
                    }
                }
            }
            Change::DockAction(..) => unreachable!(),
            Change::EditDockMenu(id, edit) => {
                shell_ui::i18n::dock_menu::edit_dock_menu(
                    self.locale(),
                    &mut cfg.preferences.dock_menu,
                    id,
                    edit,
                );
            }
            Change::Command(RestoreDockMenu) => cfg.preferences.dock_menu.clear(),
            Change::ToggleAccessory(id, shown) => {
                cfg.hidden_notification_widgets
                    .retain(|widget| widget != &id);
                if !shown {
                    cfg.hidden_notification_widgets.push(id);
                }
            }
            Change::ConfigureAccessory(_) => return Ok(()),
            Change::RemoveEntry(FilesNewMenuSection, entry) => {
                super::settings_pages::files_pages::remove_new_file_template(
                    &mut cfg.preferences.files.new_file_templates,
                    &entry,
                );
            }
            Change::RemoveEntry(label, name) => entry_list(&mut cfg, label).retain(|p| p != &name),
            Change::ControlEnabled(index, on) => cfg.preferences.controls[index] = on,
            Change::ControlCard(index, on) => cfg.preferences.cards[index] = on,
            Change::DropApps(paths) => add_tray_apps(&mut cfg, paths)?,
            Change::Command(CustomTray) => add_tray_apps(&mut cfg, chosen.into_iter().collect())?,
            Change::Command(label @ (Exclusions | DockBlock | NotificationBlock)) => {
                if let Some(name) = chosen.as_ref().and_then(|path| path.file_name()) {
                    entry_list(&mut cfg, label).push(name.to_string_lossy().into_owned());
                }
            }
            Change::Command(RadialAddCustom) => {
                if let Some(path) = chosen.as_ref() {
                    let _ = cfg.preferences.shortcuts.radial.add_custom_path(path);
                }
            }
            Change::Command(ShotChooseSaveDirectory) => {
                if let Some(path) = chosen.as_ref() {
                    cfg.preferences.shot.save_directory = path.to_string_lossy().into_owned();
                }
            }
            Change::Command(FilesAddBookmark) => {
                if let Some(path) = chosen.as_ref() {
                    cfg.preferences
                        .files
                        .custom_bookmarks
                        .push(path.to_string_lossy().into_owned());
                }
            }
            Change::Command(FilesResetBookmarks) => {
                cfg.preferences.files.custom_bookmarks.clear();
            }
            Change::Command(FilesRestoreExplorer) => {
                let files = &mut cfg.preferences.files;
                files.default_file_manager = false;
                files.intercept_win_e = false;
                files.intercept_external_folders = false;
                files.intercept_reveal = false;
            }
            Change::Command(FilesAddNewTemplate) => {
                super::settings_pages::files_pages::append_next_new_file_template(
                    &mut cfg.preferences.files.new_file_templates,
                    self.locale(),
                );
            }
            Change::Command(FilesResetNewTemplates) => {
                cfg.preferences.files.new_file_templates =
                    shell_win32::default_new_file_templates();
            }
            Change::Command(RestoreDefaultShortcuts) => {
                cfg.preferences.shortcuts.reset_bindings_to_default();
                cfg.preferences.shortcuts.radial = shell_win32::RadialMenuConfig::default();
            }
            Change::Command(MonitorRulesClearAll) => {
                cfg.preferences.nano_monitor.app_rules.clear();
            }
            Change::Command(ArchiveRestoreAssoc) => {
                cfg.preferences.archive.register_file_associations = false;
                cfg.preferences.archive.register_explorer_menu = false;
            }
            Change::Command(SearchResetExcludedPatterns) => {
                cfg.preferences.search.excluded_patterns =
                    shell_win32::default_nanosearch_excluded_patterns();
            }
            Change::Command(Reset | ClearData) => cfg = ShellSettings::default(),
            Change::Command(label) => {
                if let Some(i) = CORNERS.iter().position(|l| *l == label) {
                    cfg.hot_corners[i] =
                        ACTIONS[(cfg.hot_corners[i] as usize + 1) % ACTIONS.len()].0;
                }
            }
            Change::Set(Refresh, v) => {
                cfg.preferences.refresh_rate =
                    shell_win32::dpi::capped_refresh_rate(v, self.active_dock_monitor())
            }
            Change::Set(label, v) => {
                if !apply_shot_set_value(self.is_headless, &mut cfg, label, v) {
                    set_value(&mut cfg, label, v);
                }
            }
            Change::ToggleShortcut(idx, enabled) => {
                if let Some(action) = shell_win32::ShortcutAction::from_index(idx) {
                    cfg.preferences.shortcuts.binding_mut(action).enabled = enabled;
                }
            }
            Change::SetShortcutChord(idx, chord) => {
                if let Some(action) = shell_win32::ShortcutAction::from_index(idx)
                    && let Some(parsed) = shell_win32::parse_shortcut_chord(&chord)
                    && (action == shell_win32::ShortcutAction::RadialMenu
                        || !matches!(parsed.trigger, shell_win32::ShortcutTrigger::MiddleMouseHold))
                {
                    let binding = cfg.preferences.shortcuts.binding_mut(action);
                    binding.chord = parsed.canonical_string();
                    binding.enabled = true;
                }
            }
            Change::ToggleRadialOption(id) => {
                cfg.preferences.shortcuts.radial.toggle_selected(&id);
            }
            Change::RemoveRadialCustom(id) => {
                cfg.preferences.shortcuts.radial.remove_custom_item(&id);
            }
            Change::DropRadialApps(paths) => {
                for path in paths {
                    let _ = cfg.preferences.shortcuts.radial.add_custom_path(&path);
                }
            }
            Change::ToggleMonitorRule(name, enabled) => {
                if let Some(rule) = cfg
                    .preferences
                    .nano_monitor
                    .app_rules
                    .iter_mut()
                    .find(|r| r.process_name.eq_ignore_ascii_case(&name))
                {
                    rule.enabled = enabled;
                }
            }
            Change::RemoveMonitorRule(name) => {
                cfg.preferences
                    .nano_monitor
                    .app_rules
                    .retain(|r| !r.process_name.eq_ignore_ascii_case(&name));
            }
            Change::ArchiveEnableAndReplace => {
                cfg.preferences.archive.enabled = true;
                cfg.preferences.archive.register_file_associations = true;
                cfg.preferences.archive.register_explorer_menu = true;
                cfg.preferences.archive.onboarding_prompt_dismissed = true;
            }
            Change::ArchiveDismissRecommendation => {
                cfg.preferences.archive.onboarding_prompt_dismissed = true;
            }
            Change::SaveComponents(sel) => {
                apply_component_selection_to_settings(&mut cfg, sel);
            }
            Change::DismissFirstRunSetup => {
                if cfg.preferences.onboarding_completed {
                    return Ok(());
                }
                apply_component_selection_to_settings(
                    &mut cfg,
                    OnboardingSelection::all_enabled(),
                );
            }
            Change::ToggleTray(..) => return Ok(()),
        }
        if let Err(err) = store.update(cfg) {
            drop(store);
            if let Some(show) = old_desktop {
                let _ = shell_win32::set_desktop_icons_visible(show);
            }
            return Err(rollback_login(old, self.locale(), err.to_string()));
        }
        let saved = store.settings().clone();
        drop(store);
        if let Some(show) = desktop_change {
            self.desktop_icons_visible
                .store(show, std::sync::atomic::Ordering::Release);
        }
        self.record_self_settings_write();
        self.apply_settings_changes(&previous, &saved);
        if previous.preferences.archive != saved.preferences.archive {
            super::settings_pages::archive_pages::sync_live_archive_associations(
                &previous.preferences.archive,
                &saved.preferences.archive,
                self.is_headless,
            );
            self.sync_archive_prefs(&saved.preferences.archive);
            self.refresh_settings_window();
        }
        if restore_archive && !self.is_headless {
            let _ = shell_archive::win_assoc::restore_all_associations();
            self.sync_archive_prefs(&saved.preferences.archive);
            self.refresh_settings_window();
        }
        if previous.preferences.app_manager != saved.preferences.app_manager {
            self.sync_appmgr_prefs(&saved.preferences.app_manager);
            self.refresh_settings_window();
        }
        if previous.preferences.theme != saved.preferences.theme
            || previous.preferences.tiled_sidebar != saved.preferences.tiled_sidebar
            || previous.language != saved.language
        {
            self.sync_archive_appearance();
            self.sync_appmgr_appearance();
        }
        if restore_files && !self.is_headless {
            shell_win32::folder_handler::restore();
            self.refresh_settings_window();
        }
        if previous.preferences.dock_source != saved.preferences.dock_source && !self.is_headless {
            self.rebuild_dock_pins_for_source(
                saved.preferences.dock_source,
                saved.show_apps_launcher,
            )?;
        }
        if clear_all {
            let result = self.clear_app_data();
            self.refresh_settings_window();
            result?;
        } else if components_changed {
            self.refresh_settings_window();
        }
        Ok(())
    }
}

fn rollback_login(previous: Option<AutostartMode>, locale: UiLocale, cause: String) -> String {
    if let Some(mode) = previous
        && let Err(error) = shell_win32::autostart::set(mode)
    {
        let warning = match locale {
            UiLocale::ZhCn => "恢复开机自启失败，请重新选择启动方式",
            UiLocale::ZhTw | UiLocale::ZhHk => "還原開機自啟失敗，請重新選擇啟動方式",
            UiLocale::EnUs => "Could not restore startup. Select the startup mode again.",
        };
        eprintln!("[settings] startup rollback failed: {error}, original error: {cause}");
        return warning.to_owned();
    }
    cause
}

fn login_error(locale: UiLocale, code: windows_core::HRESULT) -> String {
    use windows::Win32::Foundation::{
        ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_PRIVILEGE_NOT_HELD, E_ACCESSDENIED,
    };
    let messages = if code == ERROR_CANCELLED.to_hresult() {
        ["已取消授权，保留原来的开机自启方式。", "已取消授權，保留原來的開機自啟方式。",
         "Authorization was cancelled. Your previous startup mode is still selected."]
    } else if code == ERROR_PRIVILEGE_NOT_HELD.to_hresult() {
        ["当前账户没有管理员权限，请选择普通用户自启。", "目前帳戶沒有管理員權限，請選擇一般使用者自啟。",
         "This account needs administrator rights. Choose current-user startup."]
    } else if code == E_ACCESSDENIED {
        ["Windows 拒绝了开机自启更改，请检查当前账户和系统策略。", "Windows 拒絕變更開機自啟，請檢查目前帳戶與系統原則。",
         "Windows denied the startup change. Check this account and system policy."]
    } else if code == ERROR_ALREADY_EXISTS.to_hresult() {
        ["同名启动项指向其他程序，请检查现有 NanoDock 启动项。", "同名啟動項指向其他程式，請檢查現有 NanoDock 啟動項。",
         "A different program uses this startup entry. Check the existing NanoDock entry."]
    } else {
        eprintln!("[settings] startup change failed: {code:?}");
        ["开机自启设置失败，请检查 Windows 任务计划程序服务。", "開機自啟設定失敗，請檢查 Windows 工作排程器服務。",
         "Could not change startup. Check the Windows Task Scheduler service."]
    };
    messages[match locale {
        UiLocale::ZhCn => 0,
        UiLocale::ZhTw | UiLocale::ZhHk => 1,
        UiLocale::EnUs => 2,
    }].to_owned()
}

fn login_mode(index: u32) -> AutostartMode {
    match index {
        1 => AutostartMode::CurrentUserRun,
        2 => AutostartMode::ScheduledTaskElevated,
        _ => AutostartMode::Off,
    }
}

fn set_value(cfg: &mut ShellSettings, label: Label, v: u32) {
    let on = v != 0;
    match label {
        Material => cfg.preferences.frosted = on,
        AutoCheckUpdates => cfg.preferences.auto_check_updates = on,
        Blur => cfg.preferences.blur = v,
        UiScale => cfg.preferences.scale = v,
        Theme => cfg.preferences.theme = v,
        Animations => cfg.preferences.animations = on,
        Renderer => cfg.preferences.renderer = v,
        Font => cfg.preferences.font = v,
        MenuStyle => cfg.preferences.tiled_sidebar = on,
        NanoWindowOpenBehavior => {
            cfg.preferences.nano_window_open_behavior =
                shell_win32::NanoWindowOpenBehavior::from_choice_index(v);
        }

        TopLeft | TopRight | BottomLeft | BottomRight => {
            if let Some(i) = CORNERS.iter().position(|l| *l == label)
                && let Some((action, _)) = ACTIONS.get(v as usize)
            {
                cfg.hot_corners[i] = *action;
            }
        }
        Protect => cfg.preferences.protect_exit = on,
        Monitor => cfg.preferences.monitor = v.saturating_sub(1),
        HideTaskbar => cfg.preferences.hide_taskbar = on,
        HideDesktop => cfg.preferences.hide_desktop = on,
        AutoWidgets => cfg.preferences.auto_widgets = on,
        Hardware => cfg.preferences.hardware = on,
        CaptureNotifications => cfg.preferences.notifications = on,
        CaptureMedia => cfg.preferences.media = on,
        DockDisplays => {
            cfg.preferences.dock_all_displays = v == 1;
            cfg.separate_spaces = true;
        }
        DockSource => cfg.preferences.dock_source = v.clamp(0, 2),
        Spacing => cfg.preferences.spacing = v,
        DockHeight => cfg.preferences.dock_offset = v,
        DockBlur => cfg.preferences.dock_blur = v.min(100),
        Indicator => cfg.preferences.indicator = on,
        Distance => cfg.preferences.indicator_offset = v,
        ActivationDelay => cfg.preferences.activation_delay = v,
        MacIcons => cfg.preferences.mac_icons = on,
        HoverPreview => cfg.preferences.preview = on,
        ActivityBounce => cfg.preferences.activity_bounce = on,
        LaunchBounce => cfg.preferences.launch_bounce = on,
        ShowRunning => cfg.preferences.show_running = on,
        IgnoreBackgroundProcesses => cfg.preferences.ignore_background_processes = on,
        HideLabels => cfg.preferences.hide_labels = on,
        SearchPosition => cfg.preferences.search_position = v,
        Source => {
            cfg.preferences.source = match v {
                1 => 2,
                2 => 3,
                _ => 1,
            }
        }
        Folders => cfg.preferences.folders = on,
        Shortcut => cfg.preferences.shortcut = on,
        Paging => cfg.preferences.paging = v,
        TrayHeight => cfg.preferences.tray_height = v,
        TraySpacing => cfg.preferences.tray_spacing = v,
        Collapse => cfg.preferences.collapse = on,
        NetIcon => cfg.preferences.network = on,
        Controls => cfg.preferences.control_center = on,
        Notifications => cfg.preferences.notification_center = on,
        MonitorIcon => cfg.preferences.monitor_icon = on,
        Spotlight => cfg.preferences.spotlight = on,
        Brightness => cfg.preferences.brightness = on,
        Colored => cfg.preferences.colored = on,
        Background => cfg.preferences.background = v,
        TrayVisibility => cfg.preferences.tray_visibility = v,
        HideDelay => cfg.preferences.hide_delay = v,
        TrayDelay => cfg.preferences.tray_delay = v,
        LeftIcon => cfg.preferences.left_icon = v,
        DriveAlert => cfg.preferences.drive_alert = on,
        BluetoothAlert => cfg.preferences.bluetooth_alert = on,
        FirstDay => cfg.preferences.first_day = v,
        Style => cfg.preferences.date_style = v,
        ClockMode => cfg.preferences.twelve_hour = on,
        Zone => cfg.preferences.zone = v,
        NotificationMaterial => cfg.notification_frosted_cards = on,
        Login => cfg.autostart = login_mode(v),
        Glass => {
            cfg.glass_style = if on {
                GlassStyle::Tinted
            } else {
                GlassStyle::Clear
            }
        }
        Position => {
            cfg.dock_position = match v {
                0 => DockEdge::Left,
                2 => DockEdge::Right,
                _ => DockEdge::Bottom,
            }
        }
        Size => cfg.dock_icon_size_dip = v,
        Zoom => cfg.dock_magnify_percent = v,
        Magnify => {
            if !on {
                cfg.preferences.last_zoom = cfg.dock_magnify_percent;
            }
            cfg.dock_magnify_percent = if on { cfg.preferences.last_zoom } else { 100 };
        }
        Visibility => {
            cfg.dock_auto_hide = v == 0;
            cfg.dodge_maximized = v == 1;
        }
        MinAnimation => cfg.genie_enabled = on,
        Hide => cfg.dock_auto_hide = on,
        Dodge => cfg.dodge_maximized = on,
        AllowScreenshots => cfg.dock_allow_screenshots = on,
        Follow => cfg.separate_spaces = on,
        Effect => {
            cfg.minimize_effect = if on {
                MinimizeEffect::Scale
            } else {
                MinimizeEffect::Genie
            };
        }
        Speed => cfg.minimize_speed_percent = v,
        Progress => cfg.dock_progress = on,
        Badges => cfg.dock_badges_enabled = on,
        MinimizeTo => {
            cfg.dock_separate_minimized = on;
            cfg.preferences.group_minimized = v == 2;
        }
        PreviewSize => cfg.dock_preview_size = v,
        FullscreenPreview => cfg.dock_preview_fullscreen = on,
        IndicatorLength => cfg.indicator_length = v,
        IndicatorThickness => cfg.indicator_thickness = v,
        IndicatorColor => cfg.indicator_white = on,
        Downloads => cfg.downloads_stack = on,
        Tiles => {
            cfg.icon_tiles = on;
            cfg.preferences.dark_tiles = v == 2;
        }
        Global => cfg.global_menu = on,
        Network => cfg.show_network_speed = on,
        Cpu => cfg.show_cpu = on,
        Memory => cfg.show_memory = on,
        Temperature => cfg.show_temperature = on,
        Ime => cfg.show_ime = on,
        Lyrics => cfg.show_lyrics = on,
        Visible => cfg.show_apps_launcher = on,
        StartMenuWinKey => cfg.preferences.intercept_win_start_menu = on,
        Rows => cfg.launcher_rows = v,
        Columns => cfg.launcher_columns = v,
        other => {
            if !super::settings_pages::search_pages::apply_search_set_value(
                &mut cfg.preferences.search,
                other,
                v,
            ) && !super::settings_pages::archive_pages::apply_archive_set_value(
                &mut cfg.preferences.archive,
                other,
                v,
            ) && !super::settings_pages::appmgr_pages::apply_appmgr_set_value(
                &mut cfg.preferences.app_manager,
                other,
                v,
            ) {
                set_files_value(&mut cfg.preferences.files, other, v);
                set_monitor_value(&mut cfg.preferences.nano_monitor, other, v);
            }
        }
    }
}

fn set_files_value(files: &mut shell_win32::NanoFilesPreferences, label: Label, v: u32) {
    let on = v != 0;
    match label {
        FilesEnabled => files.enabled = on,
        FilesStartupLocation => files.startup_location = v,
        FilesDefaultView => files.default_view = v,
        FilesDefaultSort => files.default_sort = v,
        FilesFoldersFirst => files.folders_first = on,
        FilesShowHidden => files.show_hidden_files = on,
        FilesShowExtensions => files.show_extensions = on,
        FilesShowDropShelf => files.show_drop_shelf = on,
        FilesShowPathBar => files.show_path_bar = on,
        FilesDoubleClickOpen => files.double_click_open = on,
        FilesCompactRows => files.compact_rows = on,
        FilesQuickLook => files.quick_look_enabled = on,
        FilesBrowseArchives => files.browse_archives_as_folders = on,
        FilesShowThumbnails => files.show_thumbnails = on,
        FilesCalculateFolderSizes => files.calculate_folder_sizes = on,
        FilesConfirmPermanentDelete => files.confirm_permanent_delete = on,
        FilesDefaultTerminal => files.default_terminal = v,
        FilesInterceptDockFinder => files.intercept_dock_finder = on,
        FilesInterceptRadialExplorer => files.intercept_radial_explorer = on,
        FilesInterceptWinE => files.intercept_win_e = on,
        FilesDefaultHandler => files.default_file_manager = on,
        FilesExternalFolders => files.intercept_external_folders = on,
        FilesReveal => files.intercept_reveal = on,
        FilesNewTab => files.open_in_new_tab = on,
        FilesShiftBypass => files.shift_bypass = on,
        FilesIndexForSpotlight => files.index_for_spotlight = on,
        _ => {}
    }
}

fn set_monitor_value(
    mon: &mut shell_win32::NanoMonitorPreferences,
    label: Label,
    v: u32,
) {
    let on = v != 0;
    match label {
        MonitorEnabled => mon.enabled = on,
        MonitorSampleInterval => {
            mon.sample_interval_ms = [500, 1000, 2000, 5000][(v as usize).min(3)];
        }
        MonitorDefaultTab => mon.default_tab = v.min(10),
        MonitorDefaultGroupByApp => mon.default_group_by_app = on,
        MonitorDefaultTreeView => mon.default_tree_view = on,
        MonitorShowHeatShading => mon.show_heat_shading = on,
        MonitorShowDeviceDrawer => mon.show_device_drawer = on,
        MonitorShowSystemProcesses => mon.show_system_processes = on,
        MonitorShowBottomCharts => mon.show_bottom_charts = on,
        MonitorHighlightSingleCoreSpike => mon.highlight_single_core_spike = on,
        MonitorReplaceTaskMgrIfeo => mon.replace_system_taskmgr_ifeo = on,
        MonitorInterceptCtrlShiftEsc => mon.intercept_ctrl_shift_esc = on,
        MonitorConfirmBeforeKill => mon.confirm_before_kill = on,
        MonitorMenubarClickOpens => mon.menubar_click_opens_monitor = on,
        MonitorInterceptRadialTaskmgr => mon.intercept_radial_taskmgr = on,
        MonitorShowNvmeHealth => mon.show_nvme_health = on,
        MonitorGovernorEnabled => mon.governor_enabled = on,
        MonitorGovernorDryRun => mon.governor_dry_run = on,
        MonitorGovernorCpuThreshold => mon.governor_cpu_threshold = v.clamp(50, 98),
        MonitorGovernorProtectForeground => mon.governor_protect_foreground = on,
        MonitorGovernorUseEcoQos => mon.governor_use_eco_qos = on,
        _ => {}
    }
}

fn entry_list(cfg: &mut ShellSettings, label: Label) -> &mut Vec<String> {
    match label {
        DockBlock => &mut cfg.preferences.dock_block,
        NotificationBlock => &mut cfg.preferences.notification_block,
        TrayApps => &mut cfg.preferences.tray_apps,
        FilesBookmarksSection => &mut cfg.preferences.files.custom_bookmarks,
        _ => &mut cfg.excluded_processes,
    }
}

fn add_tray_apps(cfg: &mut ShellSettings, paths: Vec<std::path::PathBuf>) -> Result<(), String> {
    for path in paths {
        if !path.is_file()
            || !path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("exe") || ext.eq_ignore_ascii_case("lnk")
            })
        {
            return Err(path.display().to_string());
        }
        cfg.preferences
            .tray_apps
            .push(path.to_string_lossy().into_owned());
    }
    Ok(())
}

pub(super) fn current_component_selection(cfg: &ShellSettings) -> OnboardingSelection {
    let p = &cfg.preferences;
    OnboardingSelection {
        nanodock_taskbar: p.hide_taskbar,
        nanocenter_start_menu: p.intercept_win_start_menu,
        nanofiles: p.files.enabled,
        nanomonitor: p.nano_monitor.enabled,
        nanoshot: p.shot.enabled,
        nanoarchive: p.archive.enabled,
        nanoappmanager: p.app_manager.enabled,
    }
}

fn apply_component_selection_to_settings(cfg: &mut ShellSettings, sel: OnboardingSelection) {
    cfg.preferences.onboarding_completed = true;
    cfg.preferences.hide_taskbar = sel.nanodock_taskbar;
    cfg.preferences.intercept_win_start_menu = sel.nanocenter_start_menu;
    cfg.preferences.files.enabled = sel.nanofiles;
    cfg.preferences.files.intercept_dock_finder = sel.nanofiles;
    cfg.preferences.files.intercept_radial_explorer = sel.nanofiles;
    cfg.preferences.files.intercept_win_e = sel.nanofiles;
    cfg.preferences.nano_monitor.enabled = sel.nanomonitor;
    cfg.preferences.nano_monitor.intercept_ctrl_shift_esc = sel.nanomonitor;
    cfg.preferences.shot.enabled = sel.nanoshot;
    cfg.preferences.archive.enabled = sel.nanoarchive;
    cfg.preferences.app_manager.enabled = sel.nanoappmanager;
}

#[cfg(test)]
mod component_selection_tests {
    use super::*;

    #[test]
    fn component_selection_nanofiles_enables_win_e_takeover_and_disables_cleanly() {
        let mut cfg = ShellSettings::default();
        assert!(cfg.preferences.files.intercept_win_e);

        apply_component_selection_to_settings(&mut cfg, OnboardingSelection::all_enabled());
        assert!(cfg.preferences.onboarding_completed);
        assert!(cfg.preferences.files.enabled);
        assert!(cfg.preferences.files.intercept_dock_finder);
        assert!(cfg.preferences.files.intercept_radial_explorer);
        assert!(cfg.preferences.files.intercept_win_e);

        let mut off = OnboardingSelection::all_enabled();
        off.nanofiles = false;
        apply_component_selection_to_settings(&mut cfg, off);
        assert!(!cfg.preferences.files.enabled);
        assert!(!cfg.preferences.files.intercept_dock_finder);
        assert!(!cfg.preferences.files.intercept_radial_explorer);
        assert!(!cfg.preferences.files.intercept_win_e);
    }
}
