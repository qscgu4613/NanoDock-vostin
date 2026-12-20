//! Surface wakeup hooks, tracker callbacks, Recycle Bin sync, and Desktop icon visibility.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use shell_win32::{
    RecycleBinStatus, are_desktop_icons_visible, query_recycle_bin, set_desktop_icons_visible,
};

use super::types::{
    DockAutoHideSyncFn, DockLayoutReconfigureFn, RefreshTrackerFn, ShellRuntime, ShotTriggerAction,
    SurfaceWakeFn,
};
use crate::state::tray::{TrayClickNotifyFn, TrayLocalLayoutSyncFn};

impl ShellRuntime {
    /// Registers the `NanoShotController` action trigger callback.
    pub fn set_shot_trigger_callback(&self, cb: Arc<dyn Fn(ShotTriggerAction) + Send + Sync>) {
        let _ = self.shot_trigger_cb.set(cb);
    }

    /// Dispatches a NanoShot action to the mounted `NanoShotController`, if wired.
    pub fn trigger_shot_action(&self, action: ShotTriggerAction) {
        if let Some(cb) = std::sync::OnceLock::get(&self.shot_trigger_cb) {
            cb(action);
        }
    }

    /// Registers a callback notified whenever persistent `NanoShotPreferences` change.
    pub fn set_shot_prefs_changed_callback(
        &self,
        cb: Arc<dyn Fn(shell_win32::NanoShotPreferences) + Send + Sync>,
    ) {
        let _ = self.shot_prefs_changed_cb.set(cb);
    }

    /// Notifies the mounted `NanoShotController` that `NanoShotPreferences` were updated.
    pub fn notify_shot_prefs_changed(&self, prefs: shell_win32::NanoShotPreferences) {
        if let Some(cb) = std::sync::OnceLock::get(&self.shot_prefs_changed_cb) {
            cb(prefs);
        }
    }

    /// Registers a callback notified whenever global surface material, theme, Reduce Transparency,
    /// or locale changes so open NanoShot surfaces (such as the History rail) stay in sync.
    pub fn set_shot_appearance_sync_callback(&self, cb: SurfaceWakeFn) {
        let _ = self.shot_appearance_sync_cb.set(cb);
    }

    /// Synchronizes global surface material, theme, Reduce Transparency, and locale into NanoShot.
    pub fn sync_shot_appearance(&self) {
        if let Some(cb) = std::sync::OnceLock::get(&self.shot_appearance_sync_cb) {
            cb();
        }
    }

    /// Registers a click interceptor for NanoShot completion toast banners.
    pub fn set_shot_toast_click_callback(&self, cb: Arc<dyn Fn(u32) -> bool + Send + Sync>) {
        let _ = self.shot_toast_click_cb.set(cb);
    }

    /// Attempts to handle a toast banner click belonging to NanoShot.
    pub fn try_handle_shot_toast_click(&self, id: u32) -> bool {
        std::sync::OnceLock::get(&self.shot_toast_click_cb).is_some_and(|cb| cb(id))
    }

    /// Registers the live `ExplorerGuard` taskbar visibility synchronization callback.
    pub fn set_taskbar_visibility_sync(&self, cb: Arc<dyn Fn(bool) + Send + Sync>) {
        let _ = self.taskbar_visibility_sync.set(cb);
    }

    /// Dynamically hides or restores native Windows taskbars at runtime via `ExplorerGuard`
    /// and updates the workarea taskbar-hiding flag.
    pub fn sync_taskbar_visibility(&self, hide: bool) {
        self.set_hide_native_taskbars(hide);
        if let Some(cb) = std::sync::OnceLock::get(&self.taskbar_visibility_sync) {
            cb(hide);
        }
    }

    /// Installs the `DockCompositorState::set_auto_hidden` synchronization hook.
    pub fn set_dock_autohide_sync(&self, cb: DockAutoHideSyncFn) {
        *self
            .core_callbacks
            .dock_autohide_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Installs the `DockCompositorState::reconfigure_layout` synchronization hook so live Dock
    /// sizing / magnification / utility slot changes resize the HWND & `HostBackdrop` immediately.
    pub fn set_dock_layout_reconfigure(&self, cb: DockLayoutReconfigureFn) {
        *self
            .dock_layout_reconfigure_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Installs the `WindowTracker::refresh_now` callback once the live tracker starts.
    pub fn set_tracker_refresh(&self, cb: RefreshTrackerFn) {
        *self
            .core_callbacks
            .tracker_refresh_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Requests `WindowTracker` to refresh immediately (optionally reloading `PinStore`).
    pub fn request_tracker_refresh(&self, reload_pinned: bool) {
        if let Some(cb) = self
            .core_callbacks
            .tracker_refresh_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned()
        {
            cb(reload_pinned);
        }
    }

    /// Installs the `TrayTracker::refresh_now` callback once the live tray tracker starts.
    pub fn set_tray_refresh(&self, cb: SurfaceWakeFn) {
        *self
            .core_callbacks
            .tray_refresh_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Installs the `TrayTracker::apply_local_layout_sync` callback once the live tray tracker starts.
    pub fn set_tray_local_layout_sync(&self, cb: TrayLocalLayoutSyncFn) {
        *self
            .tray_local_layout_sync_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Installs the lock-free `TrayTracker` click-clear hook once the live tray tracker starts.
    pub fn set_tray_click_notify(&self, cb: TrayClickNotifyFn) {
        *self
            .tray_click_notify_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Requests `TrayTracker` to rescan process liveness and tray icons immediately.
    pub fn request_tray_refresh(&self) {
        if let Some(cb) = self
            .core_callbacks
            .tray_refresh_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned()
        {
            cb();
        }
    }

    /// Installs the `DockCompositorState::post_state_updated` wakeup hook.
    pub fn set_dock_wake(&self, cb: SurfaceWakeFn) {
        *self
            .core_callbacks
            .dock_wake_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Wakes an idle `0 FPS` Dock window so queued `dock_handle.update(...)` mutations present immediately.
    pub fn wake_dock_surface(&self) {
        if let Some(cb) = self
            .core_callbacks
            .dock_wake_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned()
        {
            cb();
        }
    }

    /// Installs the `MenuBarCompositorState::post_state_updated` wakeup hook.
    pub fn set_menubar_wake(&self, cb: SurfaceWakeFn) {
        *self
            .core_callbacks
            .menubar_wake_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Wakes an idle `0 FPS` MenuBar window so queued `menubar_handle.update(...)` mutations present immediately.
    pub fn wake_menubar_surface(&self) {
        if let Some(cb) = self
            .core_callbacks
            .menubar_wake_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned()
        {
            cb();
        }
    }

    /// Installs a hook notified whenever [`Self::refresh_recycle_bin`] commits a status change
    /// (e.g. refreshing an open `DockRecycleBin` context menu in place).
    pub fn set_recycle_bin_change(&self, cb: SurfaceWakeFn) {
        *self
            .core_callbacks
            .recycle_bin_change_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(cb);
    }

    /// Applies an already-queried [`RecycleBinStatus`] (from async background `SHQueryRecycleBinW`)
    /// to `last_recycle_status` and updates the Dock Recycle Bin view only when changed, waking
    /// the `0 FPS` Dock window immediately on change.
    pub fn apply_recycle_bin_status(&self, status: RecycleBinStatus) {
        let changed = {
            let mut guard = self
                .last_recycle_status
                .write()
                .unwrap_or_else(|e| e.into_inner());
            if *guard == status {
                false
            } else {
                *guard = status;
                true
            }
        };
        if !changed {
            return;
        }
        let view = self
            .icon_store
            .build_recycle_bin_view(status, self.locale());
        self.dock_handle.update(move |state, _| {
            state.set_recycle_bin(view);
        });
        self.wake_dock_surface();
        if let Some(cb) = self
            .core_callbacks
            .recycle_bin_change_cb
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .cloned()
        {
            cb();
        }
    }

    pub fn set_cli_hide_desktop_icons(&self, hide: bool) {
        self.cli_hide_desktop_icons.store(hide, Ordering::Release);
        if hide {
            self.desktop_icons_visible.store(false, Ordering::Release);
        }
    }

    /// Returns `true` when desktop icons must stay hidden (via `preferences.hide_desktop`
    /// or CLI `--hide-desktop-icons`) in live desktop mode.
    pub fn should_hide_desktop_icons(&self) -> bool {
        if self.is_headless {
            return false;
        }
        if self.cli_hide_desktop_icons.load(Ordering::Acquire) {
            return true;
        }
        self.settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .hide_desktop
    }

    /// Refreshes `desktop_icons_visible` off the UI startup critical path and enforces
    /// `preferences.hide_desktop` if Explorer created or re-showed `SysListView32` after startup.
    pub fn enforce_desktop_icons_preference(&self) {
        if self.is_headless {
            return;
        }
        let want_hide = self.should_hide_desktop_icons();
        let currently_visible = are_desktop_icons_visible();
        if want_hide && currently_visible {
            match set_desktop_icons_visible(false) {
                Ok(vis) => self.desktop_icons_visible.store(vis, Ordering::Release),
                Err(_) => self.desktop_icons_visible.store(currently_visible, Ordering::Release),
            }
        } else {
            self.desktop_icons_visible
                .store(currently_visible, Ordering::Release);
        }
    }

    /// Persists an explicit user desktop-icon visibility toggle (Control Center / MenuBar)
    /// into `preferences.hide_desktop` so Settings and background enforcement stay in sync.
    pub fn persist_desktop_icons_visible_toggle(&self, now_visible: bool) {
        let hide_desktop = !now_visible;
        if !hide_desktop {
            self.cli_hide_desktop_icons.store(false, Ordering::Release);
        }
        self.desktop_icons_visible
            .store(now_visible, Ordering::Release);
        let changed = {
            let mut store = self
                .settings_store
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let mut cfg = store.settings().clone();
            if cfg.preferences.hide_desktop == hide_desktop {
                false
            } else {
                cfg.preferences.hide_desktop = hide_desktop;
                store.update(cfg).is_ok()
            }
        };
        if changed {
            self.record_self_settings_write();
            self.refresh_settings_window();
        }
    }

    /// Queries the live Recycle Bin status & updates the Dock Recycle Bin view only when changed,
    /// waking the `0 FPS` Dock window immediately on change.
    pub fn refresh_recycle_bin(&self) {
        self.apply_recycle_bin_status(query_recycle_bin());
    }

    /// Refreshes the Recycle Bin immediately and schedules multi-step follow-up checks (`60ms`,
    /// `180ms`, `450ms`, `900ms`) to catch asynchronous `$Recycle.Bin\$I*` metadata flushes after
    /// `SHFileOperationW` or `SHEmptyRecycleBinW`.
    pub fn refresh_recycle_bin_with_followup(&self) {
        self.refresh_recycle_bin();
        for delay_ms in [60u64, 120, 270, 450] {
            std::thread::sleep(Duration::from_millis(delay_ms));
            self.refresh_recycle_bin();
        }
    }

    /// Returns a cloned snapshot of live desktop widget settings and Notification Center Accessory items.
    pub fn widget_summary_snapshot(&self) -> super::types::WidgetRuntimeSummary {
        self.widget_summary
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Publishes an updated desktop widget summary from [`DesktopWidgetsController`].
    pub fn set_widget_summary(&self, summary: super::types::WidgetRuntimeSummary) {
        *self
            .widget_summary
            .write()
            .unwrap_or_else(|e| e.into_inner()) = summary;
    }

    /// Registers a weak handle to the active desktop widget controller (`Arc<Mutex<DesktopWidgetsController>>`).
    pub fn set_desktop_widgets_controller_any(
        &self,
        ctrl: std::sync::Weak<dyn std::any::Any + Send + Sync>,
    ) {
        *self
            .desktop_widgets_ctrl
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(ctrl);
    }

    /// Upgrades the active desktop widget controller when mounted.
    pub fn desktop_widgets_controller_any(
        &self,
    ) -> Option<std::sync::Arc<dyn std::any::Any + Send + Sync>> {
        self.desktop_widgets_ctrl
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .and_then(std::sync::Weak::upgrade)
    }

    /// Registers the lock-free `DesktopWidgetsSurfaceWakeHandle` for cursor click-through sync.
    pub fn set_desktop_widgets_surface_wake(
        &self,
        wake: shell_compositor::DesktopWidgetsSurfaceWakeHandle,
    ) {
        let _ = self.desktop_widgets_surface_wake.set(wake);
    }

    /// Returns the lock-free `DesktopWidgetsSurfaceWakeHandle` when mounted.
    pub fn desktop_widgets_surface_wake(
        &self,
    ) -> Option<&shell_compositor::DesktopWidgetsSurfaceWakeHandle> {
        std::sync::OnceLock::get(&self.desktop_widgets_surface_wake)
    }

    /// Registers the desktop widgets Rune `AppHandle` for lock-free hover clearing.
    pub fn set_desktop_widgets_handle(
        &self,
        handle: rune::AppHandle<shell_ui::widget_renderer::DesktopWidgetsState>,
    ) {
        let _ = self.desktop_widgets_handle.set(handle);
    }

    /// Returns the desktop widgets Rune `AppHandle` when mounted.
    pub fn desktop_widgets_handle(
        &self,
    ) -> Option<&rune::AppHandle<shell_ui::widget_renderer::DesktopWidgetsState>> {
        std::sync::OnceLock::get(&self.desktop_widgets_handle)
    }

    /// Registers a secondary display's `desktop_widgets` surface handle, wake handle, and `HWND`.
    pub fn register_secondary_desktop_widgets_surface(
        &self,
        monitor_id: isize,
        wake: shell_compositor::DesktopWidgetsSurfaceWakeHandle,
        handle: rune::AppHandle<shell_ui::widget_renderer::DesktopWidgetsState>,
        hwnd: isize,
    ) {
        if monitor_id == 0 {
            return;
        }
        self.register_own_hwnd(hwnd);
        self.secondary_desktop_widgets_surfaces
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(monitor_id, (wake, handle, hwnd));
        self.sync_stage_manager_anchors();
    }

    /// Unregisters a detached secondary display's `desktop_widgets` surface and `HWND`.
    pub fn unregister_secondary_desktop_widgets_surface(&self, monitor_id: isize) {
        let removed = self
            .secondary_desktop_widgets_surfaces
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&monitor_id);
        if let Some((_, _, hwnd)) = removed {
            self.unregister_own_hwnd(hwnd);
            self.sync_stage_manager_anchors();
        }
    }

    /// Snapshots all mounted `(surface_key, wake, app_handle)` desktop widget surfaces
    /// (`surface_key == 0` for primary, `hmonitor` for secondaries).
    pub fn desktop_widgets_surfaces_snapshot(
        &self,
    ) -> Vec<(
        isize,
        shell_compositor::DesktopWidgetsSurfaceWakeHandle,
        Option<rune::AppHandle<shell_ui::widget_renderer::DesktopWidgetsState>>,
    )> {
        let mut out = Vec::with_capacity(4);
        if let Some(wake) = self.desktop_widgets_surface_wake() {
            out.push((0, wake.clone(), self.desktop_widgets_handle().cloned()));
        }
        let guard = self
            .secondary_desktop_widgets_surfaces
            .read()
            .unwrap_or_else(|e| e.into_inner());
        for (&hmon, (wake, handle, _)) in guard.iter() {
            out.push((hmon, wake.clone(), Some(handle.clone())));
        }
        out
    }

    /// Returns a cloned snapshot of persisted `NanoSearchPreferences`.
    pub fn search_preferences(&self) -> shell_win32::NanoSearchPreferences {
        self.settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .search
            .clone()
    }

    /// Returns the shared background `SearchEngine` once initialized.
    pub fn search_engine(&self) -> Option<std::sync::Arc<shell_search::service::SearchEngine>> {
        std::sync::OnceLock::get(&self.search_engine).cloned()
    }

    /// Opens or focuses the NanoSearch window with an optional pre-filled query string.
    pub fn open_search_window(&self, initial_query: Option<String>) {
        if !self.search_preferences().enabled {
            return;
        }
        if let Some(cb) = std::sync::OnceLock::get(&self.open_search_cb) {
            cb(initial_query);
        }
    }

    /// Pushes updated `NanoSearchPreferences` to the live `SearchEngine`, NanoFiles acceleration flag,
    /// and NanoSearch window UI.
    pub fn notify_search_preferences_changed(&self, prefs: &shell_win32::NanoSearchPreferences) {
        self.search_accelerate_files.store(
            prefs.enabled && prefs.accelerate_nanofiles_search,
            Ordering::Release,
        );
        if let Some(cb) = std::sync::OnceLock::get(&self.search_prefs_sync_cb) {
            cb(prefs);
        }
    }

    /// Syncs NanoSearch window dark/RT/locale theme when global appearance changes.
    pub fn sync_search_appearance(&self) {
        if let Some(cb) = std::sync::OnceLock::get(&self.search_appearance_sync_cb) {
            cb(
                self.effective_dark_theme(),
                self.effective_reduce_transparency(),
                self.locale(),
            );
        }
    }

    /// Shuts down the background `SearchEngine` cleanly (cancelling USN/IPC loops and saving snapshot).
    pub fn shutdown_search_engine(&self) {
        if let Some(engine) = std::sync::OnceLock::get(&self.search_engine) {
            engine.shutdown();
        }
    }

    /// Queries the live updater UI snapshot `(summary_text, has_available_update, is_error)`
    /// without coupling `state` / `settings_window` / integration test harnesses to `crate::updater`.
    pub fn updater_ui_snapshot(&self, locale: shell_ui::UiLocale) -> (String, bool, bool) {
        if let Some(provider) = std::sync::OnceLock::get(&UPDATER_STATUS_PROVIDER) {
            return provider(locale);
        }
        let ver = env!("CARGO_PKG_VERSION");
        let summary = match locale {
            shell_ui::UiLocale::ZhCn => format!("当前版本 v{ver}（尚未检查）"),
            shell_ui::UiLocale::ZhTw | shell_ui::UiLocale::ZhHk => {
                format!("目前版本 v{ver}（尚未檢查）")
            }
            shell_ui::UiLocale::EnUs => format!("Current v{ver} (not checked yet)"),
        };
        (summary, false, false)
    }

    /// Dispatches clicks on update-reminder Toast Banners to the registered updater handler.
    pub fn try_handle_updater_toast_click(&self, id: u32) -> bool {
        std::sync::OnceLock::get(&UPDATER_TOAST_CLICK_HANDLER)
            .is_some_and(|handler| handler(id, self))
    }
}

pub type UpdaterUiSnapshotFn = fn(shell_ui::UiLocale) -> (String, bool, bool);
pub type UpdaterToastClickFn = fn(u32, &ShellRuntime) -> bool;

static UPDATER_STATUS_PROVIDER: std::sync::OnceLock<UpdaterUiSnapshotFn> =
    std::sync::OnceLock::new();
static UPDATER_TOAST_CLICK_HANDLER: std::sync::OnceLock<UpdaterToastClickFn> =
    std::sync::OnceLock::new();

#[allow(dead_code)]
pub fn register_updater_hooks(
    status_fn: UpdaterUiSnapshotFn,
    toast_click_fn: UpdaterToastClickFn,
) {
    let _ = UPDATER_STATUS_PROVIDER.set(status_fn);
    let _ = UPDATER_TOAST_CLICK_HANDLER.set(toast_click_fn);
}
