//! Toast banner, WPN metadata, OsServicesHub, theme/personalization, and UWP catalog sync.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use rune::AppHandle;
use shell_ui::{PopoverState, ToastBannerState};
use shell_win32::window_tracker::normalize_path_key;
use shell_win32::{
    PinnedShortcut, SpotlightEntry, SpotlightIndexer, is_launchpad_noise_app,
    query_system_reduce_transparency,
};

use super::types::ShellRuntime;
use crate::state::icons::merge_shortcut_and_uwp_entries;

#[inline]
fn norm_id(s: &str) -> String {
    s.trim().to_ascii_lowercase()
}

#[allow(dead_code)]
fn enrich_pins_as_launcher_entries(
    pins: &[PinnedShortcut],
    indexed: &[SpotlightEntry],
) -> Vec<SpotlightEntry> {
    let mut by_id: HashMap<String, &SpotlightEntry> = HashMap::with_capacity(indexed.len());
    let mut by_path: HashMap<String, &SpotlightEntry> = HashMap::with_capacity(indexed.len());
    for entry in indexed {
        let id_key = norm_id(&entry.id);
        if !id_key.is_empty() {
            by_id.entry(id_key).or_insert(entry);
        }
        if let Some(ref lp) = entry.launch_path {
            let p_key = normalize_path_key(lp);
            if !p_key.is_empty() {
                by_path.entry(p_key).or_insert(entry);
            }
        }
    }

    pins.iter()
        .filter(|pin| !pin.app_id.starts_with("rune:"))
        .filter(|pin| {
            !is_launchpad_noise_app(&pin.title, pin.exe_path.as_deref(), Some(&pin.app_id))
                && !is_launchpad_noise_app(&pin.title, Some(&pin.launch_path), None)
        })
        .map(|pin| {
            let norm_id_val = norm_id(&pin.app_id);
            let norm_launch = normalize_path_key(&pin.launch_path);
            let norm_exe = pin.exe_path.as_deref().map(normalize_path_key);
            let matched = by_id
                .get(&norm_id_val)
                .or_else(|| by_path.get(&norm_launch))
                .or_else(|| norm_exe.as_ref().and_then(|k| by_path.get(k)))
                .copied();
            let launch_valid = !pin.launch_path.as_os_str().is_empty()
                && (pin.launch_path.exists()
                    || pin
                        .launch_path
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .starts_with("shell:"));
            let icon_path = launch_valid
                .then(|| pin.launch_path.clone())
                .or_else(|| pin.exe_path.clone())
                .or_else(|| matched.and_then(|m| m.icon_path.clone()))
                .or_else(|| (!pin.launch_path.as_os_str().is_empty()).then(|| pin.launch_path.clone()));
            SpotlightEntry {
                id: pin.app_id.clone(),
                title: pin.title.clone(),
                subtitle: matched.map_or_else(String::new, |m| m.subtitle.clone()),
                kind: shell_win32::SpotlightItemKind::Application,
                category: matched.map_or_else(
                    || {
                        shell_win32::classify_app_category(
                            Some(&pin.launch_path),
                            &pin.title,
                            pin.exe_path.as_deref(),
                        )
                    },
                    |m| m.category,
                ),
                launch_path: Some(pin.launch_path.clone()),
                hwnd: None,
                command_id: None,
                icon_path,
                aumid: matched.and_then(|m| m.aumid.clone()),
            }
        })
        .collect()
}

fn is_desktop_entry(entry: &SpotlightEntry, desktop_roots: &[String]) -> bool {
    let Some(ref lp) = entry.launch_path else {
        return false;
    };
    let Some(parent) = lp.parent() else {
        return false;
    };
    let parent_key = normalize_path_key(parent);
    if desktop_roots.contains(&parent_key) {
        return true;
    }
    parent
        .file_name()
        .and_then(|n| n.to_str())
        .is_some_and(|n| {
            let lower = n.to_ascii_lowercase();
            lower == "desktop" || lower == "userdesktop" || lower == "publicdesktop"
        })
}

impl ShellRuntime {
    /// Returns a cloned snapshot of persisted `NanoFilesPreferences`.
    pub fn files_preferences(&self) -> shell_win32::NanoFilesPreferences {
        self.settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .files
            .clone()
    }

    /// Returns `true` when Dock Finder, Downloads stack folder, and Apple Explorer route to NanoFiles.
    pub fn should_route_dock_finder_to_files(&self) -> bool {
        let p = self.files_preferences();
        p.enabled && p.intercept_dock_finder
    }

    /// Returns `true` when the radial quick-menu Explorer item routes to NanoFiles.
    #[allow(dead_code)]
    pub fn should_route_radial_explorer_to_files(&self) -> bool {
        let p = self.files_preferences();
        p.enabled && p.intercept_radial_explorer
    }

    /// Returns `true` when Spotlight should query user folders and reveal directories in NanoFiles.
    pub fn should_route_spotlight_to_files(&self) -> bool {
        let p = self.files_preferences();
        p.enabled && p.index_for_spotlight
    }

    /// Synchronizes theme, Reduce Transparency, locale, and sidebar presentation into NanoFiles.
    pub fn sync_files_appearance(&self) {
        if let Some(cb) = std::sync::OnceLock::get(&self.files_appearance_sync_cb) {
            let tiled = self
                .settings_store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .settings()
                .preferences
                .tiled_sidebar;
            cb(
                self.effective_dark_theme(),
                self.effective_reduce_transparency(),
                self.locale(),
                tiled,
            );
        }
    }

    /// Returns the user-configured default open behavior for Nano component windows.
    pub fn nano_window_open_behavior(&self) -> shell_win32::NanoWindowOpenBehavior {
        self.settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .nano_window_open_behavior
    }

    /// Picks the most recently focused live NanoDock Settings window, if any.
    pub(crate) fn pick_existing_settings_window(
        &self,
    ) -> Option<(isize, AppHandle<shell_ui::settings_window::SettingsState>)> {
        let preferred = crate::state::window_focus::last_focused_hwnd("settings");
        let windows = self
            .settings_windows
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if preferred != 0
            && let Some(handle) = windows.get(&preferred)
        {
            return Some((preferred, handle.clone()));
        }
        if let Some((&hwnd, handle)) = windows.iter().next() {
            return Some((hwnd, handle.clone()));
        }
        drop(windows);
        std::sync::OnceLock::get(&self.settings_window)
            .filter(|w| w.is_visible())
            .map(|w| (0, w.clone()))
    }

    /// Picks the most recently focused live NanoMonitor window, if any.
    pub(crate) fn pick_existing_monitor_window(
        &self,
    ) -> Option<(isize, AppHandle<shell_ui::monitor::NanoMonitorState>)> {
        let preferred = crate::state::window_focus::last_focused_hwnd("monitor");
        let windows = self
            .monitor_windows
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if preferred != 0
            && let Some(handle) = windows.get(&preferred)
        {
            return Some((preferred, handle.clone()));
        }
        if let Some((&hwnd, handle)) = windows.iter().next() {
            return Some((hwnd, handle.clone()));
        }
        drop(windows);
        std::sync::OnceLock::get(&self.monitor_window)
            .filter(|w| w.is_visible())
            .map(|w| (0, w.clone()))
    }

    /// Opens or focuses NanoFiles at `initial_path`, falling back to Windows File Explorer.
    pub fn open_files(&self, initial_path: Option<std::path::PathBuf>) {
        if let Some(cb) = std::sync::OnceLock::get(&self.open_files_cb) {
            cb(initial_path);
        } else if let Some(path) = initial_path {
            let _ = shell_win32::open_path_safely(&path);
        } else {
            let _ = shell_win32::open_file_explorer();
        }
    }

    /// Explicitly opens a new NanoFiles window regardless of the default reuse preference.
    pub fn open_new_files(&self, initial_path: Option<std::path::PathBuf>) {
        if let Some(cb) = std::sync::OnceLock::get(&self.open_new_files_cb) {
            cb(initial_path);
        } else {
            self.open_files(initial_path);
        }
    }

    /// Reveals `select` inside `dir` in NanoFiles asynchronously without blocking the UI thread.
    /// Returns `true` when NanoFiles accepted the request.
    pub fn reveal_in_files(
        &self,
        dir: std::path::PathBuf,
        select: Option<std::path::PathBuf>,
    ) -> bool {
        if let Some(cb) = std::sync::OnceLock::get(&self.reveal_files_cb) {
            cb(dir, select);
            true
        } else {
            false
        }
    }

    /// Opens a Nano component window using the configured default open behavior.
    pub(crate) fn open_managed_window(&self, app_id: &str) -> bool {
        let id = app_id.trim();
        if id.eq_ignore_ascii_case(shell_win32::OWN_APP_ID_SETTINGS) {
            self.open_settings_window();
        } else if id.eq_ignore_ascii_case(shell_win32::OWN_APP_ID_FILES) {
            self.open_files(None);
        } else if id.eq_ignore_ascii_case(shell_win32::OWN_APP_ID_MONITOR) {
            self.open_monitor_window(None);
        } else {
            return false;
        }
        true
    }

    /// Explicitly opens a new instance of a Nano component window (Dock right-click New Window,
    /// Shift+Click, Ctrl+N).
    pub(crate) fn open_new_managed_window(&self, app_id: &str) -> bool {
        let id = app_id.trim();
        if id.eq_ignore_ascii_case(shell_win32::OWN_APP_ID_SETTINGS) {
            self.open_new_settings_window(None);
        } else if id.eq_ignore_ascii_case(shell_win32::OWN_APP_ID_FILES) {
            self.open_new_files(None);
        } else if id.eq_ignore_ascii_case(shell_win32::OWN_APP_ID_MONITOR) {
            self.open_new_monitor_window(None);
        } else {
            return false;
        }
        true
    }

    /// Registers or clears the Volume HUD Rune [`AppHandle`].
    pub fn set_volume_hud_handle(&self, handle: Option<AppHandle<PopoverState>>) {
        *self
            .core_flags
            .volume_hud_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = handle;
    }

    /// Dispatches a state mutation closure onto the Volume HUD surface if registered.
    pub fn update_volume_hud(&self, f: impl FnOnce(&mut PopoverState) + Send + 'static) {
        let handle = self
            .core_flags
            .volume_hud_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(h) = handle {
            h.update(move |state, _| f(state));
        }
    }

    /// Registers or clears the desktop Toast Notification Banner Rune [`AppHandle`].
    pub fn set_toast_banner_handle(&self, handle: Option<AppHandle<ToastBannerState>>) {
        *self
            .core_flags
            .toast_banner_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = handle;
    }

    /// Dispatches a state mutation closure onto the desktop Toast Notification Banner surface if
    /// registered (no-op in headless mode).
    pub fn update_toast_banner(&self, f: impl FnOnce(&mut ToastBannerState) + Send + 'static) {
        let handle = self
            .core_flags
            .toast_banner_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        if let Some(h) = handle {
            h.update(move |state, _| f(state));
        }
    }

    /// Records whether the user's pre-takeover `NOC_GLOBAL_SETTING_TOASTS_ENABLED` value was `0`.
    pub fn set_wpn_user_originally_disabled(&self, disabled: bool) {
        self.core_flags
            .wpn_user_originally_disabled
            .store(disabled, Ordering::Release);
    }

    /// Returns whether the user originally had Windows native toast banners disabled (`0`).
    #[inline]
    pub fn wpn_user_originally_disabled(&self) -> bool {
        self.core_flags
            .wpn_user_originally_disabled
            .load(Ordering::Acquire)
    }

    /// Windows 10 defaults to a dark taskbar even with light apps. Follow the app preference
    /// there and the shell preference on Windows 11, unless the user chose a fixed theme.
    #[inline]
    pub fn effective_dark_theme(&self) -> bool {
        match self.settings_store.lock().unwrap_or_else(|e| e.into_inner()).settings().preferences.theme {
            1 => return false,
            2 => return true,
            _ => {}
        }
        let prefs = *self.last_personalize.read().unwrap_or_else(|e| e.into_inner());
        prefs.dark_for_build(crate::os_services::OsBuildInfo::current())
    }

    /// Looks up the captured [`crate::os_services::wpn::WpnNotification`] metadata for `id`.
    pub fn lookup_wpn_notification(
        &self,
        id: u32,
    ) -> Option<crate::os_services::wpn::WpnNotification> {
        self.wpn_notifications
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&id)
            .cloned()
    }

    /// Finds all tracked notification IDs matching `(aumid, tag)` (used for tray balloon withdrawal).
    pub fn find_wpn_notification_ids_by_tag(&self, aumid: &str, tag: &str) -> Vec<u32> {
        if aumid.is_empty() || tag.is_empty() {
            return Vec::new();
        }
        self.wpn_notifications
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .filter(|n| n.aumid.eq_ignore_ascii_case(aumid) && n.tag == tag)
            .map(|n| n.id)
            .collect()
    }

    /// Registers or clears the live event-driven [`crate::os_services::OsServicesHub`] handle.
    pub fn set_os_services_hub(&self, hub: Option<Arc<crate::os_services::OsServicesHub>>) {
        *self
            .os_services_hub
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = hub;
    }

    /// Clones the live [`crate::os_services::OsServicesHub`] handle if started.
    pub fn os_services_hub(&self) -> Option<Arc<crate::os_services::OsServicesHub>> {
        self.os_services_hub
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Stores the latest Windows Personalization snapshot and synchronizes `Reduce Transparency`
    /// while preserving the shell's default dark visual baseline.
    pub fn apply_personalize_snapshot(&self, snap: crate::os_services::PersonalizeSnapshot) {
        let changed = {
            let mut guard = self
                .last_personalize
                .write()
                .unwrap_or_else(|e| e.into_inner());
            let prev = *guard;
            *guard = snap;
            prev != snap
        };
        let reduce_tp = if self.is_headless {
            !snap.enable_transparency
        } else {
            !snap.enable_transparency || query_system_reduce_transparency()
        };
        let dark = self.effective_dark_theme();
        self.update_toast_banner(move |state| {
            state.set_dark(dark);
        });
        if !self.is_headless {
            self.dock_handle.update(move |state, _| {
                state.dark = dark;
            });
            self.broadcast_to_all_menubars(move |state| {
                state.dark = dark;
            });
            self.popover_handle.update(move |state, _| {
                state.dark = dark;
            });
            self.spotlight_handle.update(move |state, _| {
                state.dark = dark;
            });
            self.update_apps_launcher(move |state| {
                state.dark = dark;
            });
            self.update_volume_hud(move |state| {
                state.dark = dark;
            });
            self.sync_monitor_appearance();
            self.wake_dock_surface();
            self.wake_all_menubar_surfaces();
        }
        self.sync_os_reduce_transparency(reduce_tp);
        self.sync_files_appearance();
        self.sync_search_appearance();
        self.sync_archive_appearance();
        self.sync_appmgr_appearance();
        self.sync_shot_appearance();
        self.sync_widget_gallery_appearance();
        if changed && let Some(sm) = self.stage_manager_handle() {
            sm.notify_theme_changed();
        }
    }

    /// Re-reads `HKCU\...\Themes\Personalize` (e.g., on `WM_SETTINGCHANGE`) and applies updates.
    pub fn refresh_personalize_from_os(&self) -> crate::os_services::PersonalizeSnapshot {
        if self.is_headless {
            return *self
                .last_personalize
                .read()
                .unwrap_or_else(|e| e.into_inner());
        }
        if let Some(hub) = self.os_services_hub() {
            hub.refresh_personalize()
        } else {
            let fresh = crate::os_services::registry::read_personalize_snapshot();
            self.apply_personalize_snapshot(fresh);
            fresh
        }
    }

    /// Returns the latest cached [`crate::os_services::PersonalizeSnapshot`].
    #[allow(dead_code)]
    pub fn personalize_snapshot(&self) -> crate::os_services::PersonalizeSnapshot {
        *self
            .last_personalize
            .read()
            .unwrap_or_else(|e| e.into_inner())
    }

    /// Stores the latest WinRT `PackageManager` UWP/MSIX app catalog discovered on MTA.
    pub fn set_discovered_uwp_apps(&self, apps: Vec<crate::os_services::AppLaunchEntry>) {
        self.core_flags
            .uwp_discovery_started
            .store(true, Ordering::Release);
        *self
            .discovered_uwp_apps
            .write()
            .unwrap_or_else(|e| e.into_inner()) = apps;
        self.core_flags.uwp_discovery_complete.store(true, Ordering::Release);
    }

    pub(crate) fn uwp_discovery_complete(&self) -> bool {
        self.is_headless || self.core_flags.uwp_discovery_complete.load(Ordering::Acquire)
    }

    /// Ensures asynchronous MTA UWP/MSIX discovery has been kicked off at least once without
    /// blocking the UI thread or cold startup.
    pub fn ensure_uwp_discovery_started(self: &Arc<Self>) {
        if self.is_headless {
            return;
        }
        if self
            .core_flags
            .uwp_discovery_started
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_err()
        {
            return;
        }
        if let Some(hub) = self.os_services_hub() {
            hub.refresh_uwp_apps_async();
        } else {
            let rt = Arc::clone(self);
            crate::os_services::discover_uwp_apps_async(move |apps| {
                rt.set_discovered_uwp_apps(apps);
            });
        }
    }

    /// Returns a cloned snapshot of discovered UWP/MSIX applications.
    pub fn discovered_uwp_apps_snapshot(&self) -> Vec<crate::os_services::AppLaunchEntry> {
        self.discovered_uwp_apps
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Returns the canonical full application catalog (Start Menu + Desktop + Registry GUI +
    /// UWP/MSIX + curated Windows System Tools), completely decoupled from `preferences.source`,
    /// for Dock running-window icon enrichment, Spotlight lookup, Launchpad, and Start Menu.
    pub fn full_app_catalog(&self) -> Vec<SpotlightEntry> {
        let all_shortcuts = self
            .spotlight_indexer
            .as_ref()
            .map(SpotlightIndexer::list_apps_snapshot)
            .unwrap_or_default();
        let uwp = self.discovered_uwp_apps_snapshot();
        merge_shortcut_and_uwp_entries(all_shortcuts, uwp, self.locale())
    }

    /// Resolves the Launchpad / Start Menu application catalog according to `preferences.source`,
    /// strictly decoupled from Dock pins (Dock holds frequent pins; Launchpad & Start Menu show
    /// all installed applications & auto-categorized Windows System Tools):
    /// - `0 | 1` (default, migrates legacy `0`): All apps (Start Menu + Desktop + Registry GUI + UWP/MSIX + System Tools),
    /// - `2`: Start Menu & Store apps + System Tools (excludes Desktop shortcuts),
    /// - `3`: Desktop apps only.
    pub fn merged_launcher_catalog(&self, shortcuts: Vec<SpotlightEntry>) -> Vec<SpotlightEntry> {
        let source = self
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .source;
        let all_shortcuts = self
            .spotlight_indexer
            .as_ref()
            .map_or_else(|| shortcuts.clone(), SpotlightIndexer::list_apps_snapshot);
        let uwp = self.discovered_uwp_apps_snapshot();
        match source {
            2 => {
                let start_menu = self
                    .spotlight_indexer
                    .as_ref()
                    .map_or(shortcuts, SpotlightIndexer::list_launcher_apps_snapshot);
                merge_shortcut_and_uwp_entries(start_menu, uwp, self.locale())
            }
            3 => {
                let desktop_roots: Vec<String> = SpotlightIndexer::desktop_scan_roots()
                    .into_iter()
                    .map(|r| normalize_path_key(&r.path))
                    .collect();
                all_shortcuts
                    .into_iter()
                    .filter(|entry| {
                        is_desktop_entry(entry, &desktop_roots)
                            && !is_launchpad_noise_app(
                                &entry.title,
                                entry.launch_path.as_deref(),
                                entry.aumid.as_deref(),
                            )
                    })
                    .collect()
            }
            _ => merge_shortcut_and_uwp_entries(all_shortcuts, uwp, self.locale()),
        }
    }

    /// Dispatches a state mutation closure onto the standalone NanoMonitor window if registered.
    pub fn update_monitor_window(
        &self,
        f: impl FnOnce(&mut shell_ui::monitor::NanoMonitorState) + Clone + Send + 'static,
    ) {
        for handle in self.monitor_windows.lock().unwrap_or_else(|e| e.into_inner()).values() {
            let f = f.clone();
            handle.update(move |state, _| f(state));
        }
    }

    /// Opens or focuses the standalone NanoMonitor window using the configured default open behavior.
    pub fn open_monitor_window(&self, tab: Option<shell_ui::monitor::MonitorTab>) {
        self.open_monitor_window_with_mode(tab, false);
    }

    /// Explicitly opens a new standalone NanoMonitor window.
    pub fn open_new_monitor_window(&self, tab: Option<shell_ui::monitor::MonitorTab>) {
        self.open_monitor_window_with_mode(tab, true);
    }

    fn open_monitor_window_with_mode(
        &self,
        tab: Option<shell_ui::monitor::MonitorTab>,
        force_new: bool,
    ) {
        let Some(window) = std::sync::OnceLock::get(&self.monitor_window) else {
            return;
        };
        let prefer_existing = !force_new
            && self.nano_window_open_behavior()
                == shell_win32::NanoWindowOpenBehavior::PreferExisting;
        let existing = self.pick_existing_monitor_window();
        if let Some((hwnd, target)) = existing {
            if prefer_existing {
                if let Some(t) = tab {
                    target.update(move |state, _| {
                        state.active_tab = t;
                        if t.is_process_like_tab() {
                            state.sort_col = t.default_sort_column();
                        }
                    });
                    if let Some(cb) = std::sync::OnceLock::get(&self.monitor_open_sync_cb) {
                        cb(true, Some(t));
                    }
                }
                crate::state::window_focus::present_window_handle(&target, hwnd);
                return;
            }
            if let Some(open) = std::sync::OnceLock::get(&self.new_monitor_cb) {
                open(tab);
                return;
            }
        }
        let was_visible = window.is_visible();
        let prefs = self
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .clone();
        let mon = prefs.nano_monitor;
        let locale = self.locale();
        let dark = self.effective_dark_theme();
        let rt = self.effective_reduce_transparency();
        let rm = self.effective_reduce_motion();
        let tiled = prefs.tiled_sidebar;
        let target_tab = tab.or_else(|| {
            (!was_visible).then(|| {
                shell_ui::monitor::MonitorTab::from_index(mon.default_tab as usize)
                    .unwrap_or(shell_ui::monitor::MonitorTab::Overview)
            })
        });
        let (ifeo_active, takeover_badge) = if self.is_headless {
            (mon.replace_system_taskmgr_ifeo, Default::default())
        } else {
            query_live_monitor_takeover_state(mon.intercept_ctrl_shift_esc)
        };
        if self.monitor_windows.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
            && let Some(cb) = std::sync::OnceLock::get(&self.monitor_prefs_sync_cb)
        {
            cb(&mon);
        }
        window.update(move |state, _| {
            state.locale = locale;
            state.dark = dark;
            state.reduce_transparency = rt;
            state.reduce_motion = rm;
            state.tiled_sidebar = tiled;
            state.sample_interval_ms = mon.sample_interval_ms;
            state.highlight_single_core_spike = mon.highlight_single_core_spike;
            state.confirm_before_kill = mon.confirm_before_kill;
            state.show_system_processes = mon.show_system_processes;
            state.show_bottom_charts = mon.show_bottom_charts;
            state.heat_shading = mon.show_heat_shading;
            state.device_drawer_open = mon.show_device_drawer;
            state.ifeo_enabled = ifeo_active;
            state.ctrl_shift_esc_hook_enabled = mon.intercept_ctrl_shift_esc;
            state.takeover_status = takeover_badge;
            if let Some(t) = target_tab {
                state.active_tab = t;
                if t.is_process_like_tab() {
                    state.sort_col = t.default_sort_column();
                }
            }
            if !was_visible {
                let mode = if mon.default_tree_view {
                    shell_ui::monitor::ProcessViewMode::Tree
                } else if mon.default_group_by_app {
                    shell_ui::monitor::ProcessViewMode::Grouped
                } else {
                    shell_ui::monitor::ProcessViewMode::Flat
                };
                state.set_proc_view_mode(mode);
                state.paused = false;
                state.status_banner = None;
            }
        });
        window.open();
        window.show();
        window.focus();
        if let Some(cb) = std::sync::OnceLock::get(&self.monitor_open_sync_cb) {
            cb(true, target_tab);
        }
    }

    /// Gracefully shuts down the background NanoMonitor telemetry/Governor service if attached.
    pub fn shutdown_monitor_service(&self) {
        if let Some(cb) = std::sync::OnceLock::get(&self.monitor_shutdown_cb) {
            cb();
        }
    }

    /// Synchronizes theme, transparency, motion, locale, and sidebar style into NanoMonitor.
    pub fn sync_monitor_appearance(&self) {
        let locale = self.locale();
        let dark = self.effective_dark_theme();
        let rt = self.effective_reduce_transparency();
        let rm = self.effective_reduce_motion();
        let tiled = self
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .tiled_sidebar;
        self.update_monitor_window(move |state| {
            state.locale = locale;
            state.dark = dark;
            state.reduce_transparency = rt;
            state.reduce_motion = rm;
            state.tiled_sidebar = tiled;
        });
    }

    /// Synchronizes theme, Reduce Transparency, locale, and sidebar presentation into the
    /// standalone Widget Library window.
    pub fn sync_widget_gallery_appearance(&self) {
        let Some(gallery) = std::sync::OnceLock::get(&self.widget_gallery) else {
            return;
        };
        let locale = self.locale();
        let dark = self.effective_dark_theme();
        let rt = self.effective_reduce_transparency();
        let tiled = self
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .tiled_sidebar;
        gallery.update(move |state, _| {
            state.locale = locale;
            state.dark = dark;
            state.reduced = rt;
            state.tiled_sidebar = tiled;
        });
    }

    /// Synchronizes persisted `NanoMonitorPreferences` into both `MonitorService` and the UI window.
    pub fn sync_monitor_preferences(&self) {
        let mon = self
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .nano_monitor
            .clone();
        if let Some(cb) = std::sync::OnceLock::get(&self.monitor_prefs_sync_cb) {
            cb(&mon);
        }
        let rules: Vec<shell_ui::monitor::MonitorGovernorRule> = mon
            .app_rules
            .iter()
            .map(|r| shell_ui::monitor::MonitorGovernorRule {
                process_name: r.process_name.clone(),
                action: match r.action {
                    shell_win32::ProcessRuleAction::EcoQos => "eco_qos",
                    shell_win32::ProcessRuleAction::BelowNormal => "below_normal",
                    shell_win32::ProcessRuleAction::Idle => "idle",
                    shell_win32::ProcessRuleAction::Normal => "normal",
                    shell_win32::ProcessRuleAction::High => "high",
                    shell_win32::ProcessRuleAction::AffinityOnly => "affinity_only",
                    shell_win32::ProcessRuleAction::Exempt => "exempt",
                }
                .to_owned(),
                affinity_mask: r.affinity_mask,
                enabled: r.enabled,
            })
            .collect();
        let (ifeo_active, takeover_badge) = if self.is_headless {
            (mon.replace_system_taskmgr_ifeo, Default::default())
        } else {
            query_live_monitor_takeover_state(mon.intercept_ctrl_shift_esc)
        };
        self.update_monitor_window(move |state| {
            state.sample_interval_ms = mon.sample_interval_ms;
            state.highlight_single_core_spike = mon.highlight_single_core_spike;
            state.confirm_before_kill = mon.confirm_before_kill;
            state.show_system_processes = mon.show_system_processes;
            state.show_bottom_charts = mon.show_bottom_charts;
            state.heat_shading = mon.show_heat_shading;
            state.device_drawer_open = mon.show_device_drawer;
            state.ifeo_enabled = ifeo_active;
            state.ctrl_shift_esc_hook_enabled = mon.intercept_ctrl_shift_esc;
            state.takeover_status = takeover_badge;
            state.governor.enabled = mon.governor_enabled;
            state.governor.dry_run = mon.governor_dry_run;
            state.governor.cpu_threshold = mon.governor_cpu_threshold;
            state.governor.protect_foreground = mon.governor_protect_foreground;
            state.governor.use_eco_qos = mon.governor_use_eco_qos;
            state.governor.rules = rules;
        });
    }
}

fn query_live_monitor_takeover_state(
    hook_enabled: bool,
) -> (bool, shell_ui::monitor::TakeoverBadgeStatus) {
    let ifeo = shell_win32::query_taskmgr_ifeo_status();
    let active = matches!(ifeo, shell_win32::TaskMgrTakeoverStatus::ActiveOurs);
    let badge = match ifeo {
        shell_win32::TaskMgrTakeoverStatus::ActiveOurs => {
            shell_ui::monitor::TakeoverBadgeStatus::FullIfeo
        }
        shell_win32::TaskMgrTakeoverStatus::TakenByOther(other) => {
            shell_ui::monitor::TakeoverBadgeStatus::TakenByOther(other)
        }
        shell_win32::TaskMgrTakeoverStatus::Inactive if hook_enabled => {
            shell_ui::monitor::TakeoverBadgeStatus::HotkeyOnly
        }
        shell_win32::TaskMgrTakeoverStatus::Inactive => {
            shell_ui::monitor::TakeoverBadgeStatus::Inactive
        }
    };
    (active, badge)
}
