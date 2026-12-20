//! Dock layout/behavior preferences, live settings synchronization, and layout reconfiguration.

use std::sync::Arc;
use std::sync::atomic::Ordering;

use shell_win32::{
    MAX_DOCK_ICON_SIZE_DIP, MAX_DOCK_MAGNIFY_PERCENT, MIN_DOCK_ICON_SIZE_DIP,
    MIN_DOCK_MAGNIFY_PERCENT, ShellSettings,
};

use super::drag_and_pins::sync_apps_launcher_pin;
use super::hit_test::write_dock_live_hit_snapshot;
use crate::state::runtime::ShellRuntime;

impl ShellRuntime {
    #[inline]
    pub fn show_recents_enabled(&self) -> bool {
        self.show_recents.load(Ordering::Acquire)
    }

    #[inline]
    pub fn downloads_stack_enabled(&self) -> bool {
        self.downloads_stack.load(Ordering::Acquire)
    }

    pub fn downloads_folder_override(&self) -> Option<String> {
        self.downloads_folder
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    #[inline]
    pub fn icon_tiles_enabled(&self) -> bool {
        self.icon_tiles.load(Ordering::Acquire)
    }

    #[inline]
    pub fn dock_icon_size_dip(&self) -> u32 {
        self.dock_icon_size_dip
            .load(Ordering::Acquire)
            .clamp(MIN_DOCK_ICON_SIZE_DIP, MAX_DOCK_ICON_SIZE_DIP)
    }

    #[inline]
    pub fn dock_magnify_percent(&self) -> u32 {
        self.dock_magnify_percent
            .load(Ordering::Acquire)
            .clamp(MIN_DOCK_MAGNIFY_PERCENT, MAX_DOCK_MAGNIFY_PERCENT)
    }

    #[allow(dead_code)]
    #[inline]
    pub fn use_dark_running_dots(&self) -> bool {
        self.use_dark_running_dots.load(Ordering::Acquire)
    }

    /// Toggles Recent Apps display, persists to `settings.json`, and updates the Dock immediately.
    pub fn set_show_recents(&self, enabled: bool) {
        self.show_recents.store(enabled, Ordering::Release);
        if !self.is_headless
            && let Ok(mut store) = self.settings_store.lock()
            && let Err(err) = store.set_show_recents(enabled)
        {
            eprintln!("[shell-app] ShellSettingsStore::set_show_recents failed: {err}");
        }
        self.record_self_settings_write();
        self.rebuild_and_push_dock_items();
    }

    /// Toggles Downloads Stack visibility left of Recycle Bin, persists to `settings.json`, and
    /// updates layout / `DockState` immediately.
    pub fn set_downloads_stack_enabled(&self, enabled: bool) {
        self.downloads_stack.store(enabled, Ordering::Release);
        if !self.is_headless
            && let Ok(mut store) = self.settings_store.lock()
            && let Err(err) = store.set_downloads_stack(enabled)
        {
            eprintln!("[shell-app] ShellSettingsStore::set_downloads_stack failed: {err}");
        }
        self.record_self_settings_write();
        self.apply_dock_layout_preferences_now();
    }

    /// Toggles offline `n = 4.0` squircle icon tile normalization, persists to `settings.json`,
    /// invalidates all cached Dock & Launchpad icon textures, and hot-reloads them immediately.
    pub fn set_icon_tiles_enabled(&self, enabled: bool) {
        let prev = self.icon_tiles.swap(enabled, Ordering::AcqRel);
        if !self.is_headless
            && let Ok(mut store) = self.settings_store.lock()
            && let Err(err) = store.set_icon_tiles(enabled)
        {
            eprintln!("[shell-app] ShellSettingsStore::set_icon_tiles failed: {err}");
        }
        self.record_self_settings_write();
        let dark_tiles = self
            .icon_store
            .dock_style
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .0;
        let launcher_changed = self
            .icon_store
            .set_launcher_tile_style(enabled, dark_tiles);
        if prev != enabled || launcher_changed {
            self.icon_store.invalidate_all_dock_icons();
            self.rebuild_and_push_dock_items();
            self.refresh_apps_launcher();
        }
    }

    /// Updates configured resting Dock icon size (`32..=72 DIP`), persists to `settings.json`, and
    /// reconfigures `ShellWindowLayout`, `DockState`, `HostBackdropController`, and hit regions live.
    pub fn set_dock_icon_size_dip(&self, size_dip: u32) {
        let clamped = size_dip.clamp(MIN_DOCK_ICON_SIZE_DIP, MAX_DOCK_ICON_SIZE_DIP);
        self.dock_icon_size_dip.store(clamped, Ordering::Release);
        if !self.is_headless
            && let Ok(mut store) = self.settings_store.lock()
            && let Err(err) = store.set_dock_icon_size_dip(clamped)
        {
            eprintln!("[shell-app] ShellSettingsStore::set_dock_icon_size_dip failed: {err}");
        }
        self.record_self_settings_write();
        self.apply_dock_layout_preferences_now();
    }

    /// Updates configured Dock hover magnification (`100..=200%`), persists to `settings.json`, and
    /// reconfigures `ShellWindowLayout` and `DockState` live.
    pub fn set_dock_magnify_percent(&self, percent: u32) {
        let clamped = percent.clamp(MIN_DOCK_MAGNIFY_PERCENT, MAX_DOCK_MAGNIFY_PERCENT);
        self.dock_magnify_percent.store(clamped, Ordering::Release);
        if !self.is_headless
            && let Ok(mut store) = self.settings_store.lock()
            && let Err(err) = store.set_dock_magnify_percent(clamped)
        {
            eprintln!("[shell-app] ShellSettingsStore::set_dock_magnify_percent failed: {err}");
        }
        self.record_self_settings_write();
        self.apply_dock_layout_preferences_now();
    }

    /// Applies an externally hot-reloaded [`ShellSettings`] v4 snapshot immediately across
    /// `ShellRuntime`, `ShellWindowLayout`, `UiIconStore`, and `DockState`.
    pub fn apply_surface_preferences(&self, settings:&ShellSettings) {
        let p=&settings.preferences;
        shell_ui::tokens::set_calendar_start(p.first_day==1);
        let scale_changed=shell_ui::tokens::configure_scale(p.scale);
        if shell_ui::tokens::configure_tray_height(p.tray_height) || scale_changed {
            self.schedule_multi_monitor_reconcile_immediate();
        }
        *self.icon_store.dock_style.lock().unwrap_or_else(|e|e.into_inner())=(p.dark_tiles,p.mac_icons);
        let _ = self
            .icon_store
            .set_launcher_tile_style(settings.icon_tiles, p.dark_tiles);
        let dock_blur_percent = p.effective_dock_blur();
        let global_blur_percent = p.blur;
        let glass_tinted = settings.glass_style == shell_win32::dock_store::GlassStyle::Tinted;
        let frosted = p.frosted;
        let dock_surface_style =
            shell_ui::GlobalSurfaceStyle::from_flags(frosted, glass_tinted, dock_blur_percent);
        let launch = p.launch_bounce && p.animations;
        let attention = p.activity_bounce && p.animations;
        let font = match p.font {
            1 => "Segoe UI",
            2 => "Microsoft YaHei",
            _ => "system-ui",
        };
        self.dock_handle.update(move |s, tx| {
            tx.set_font_families(font, "Consolas");
            s.blur_percent = dock_blur_percent;
            s.glass_tinted = glass_tinted;
            s.frosted = frosted;
            s.launch_bounce = launch;
            s.activity_bounce = attention;
        });
        self.popover_handle.update(move |s, tx| {
            tx.set_font_families(font, "Consolas");
            s.blur_percent = global_blur_percent;
            s.glass_tinted = glass_tinted;
            s.frosted = frosted;
        });
        let tiled_sidebar = p.tiled_sidebar;
        if let Some(gallery) = std::sync::OnceLock::get(&self.widget_gallery) {
            gallery.update(move |s, tx| {
                tx.set_font_families(font, "Consolas");
                s.blur_percent = global_blur_percent;
                s.glass_tinted = glass_tinted;
                s.frosted = frosted;
                s.tiled_sidebar = tiled_sidebar;
            });
        }
        if let Some(cb) = std::sync::OnceLock::get(&self.surface_style_sync_cb) {
            cb(dock_surface_style);
        }
        self.sync_shot_appearance();
        if let Some(cb) = self
            .core_callbacks
            .overlay_backdrop_sync_cb
            .lock()
            .ok()
            .and_then(|g| g.clone())
        {
            cb(self.effective_reduce_transparency());
        }
        self.spotlight_handle.update(move |_, tx| {
            tx.set_font_families(font, "Consolas");
        });
        if let Some(handle) = self
            .apps_launcher_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            handle.update(move |s, tx| {
                tx.set_font_families(font, "Consolas");
                s.set_surface_style(dock_surface_style);
            });
        }
        self.apply_font_to_auxiliary_surfaces(font, tiled_sidebar);
        let (search, brightness, monitor_icon, colored, background) = (
            p.spotlight,
            p.brightness,
            p.monitor_icon,
            p.colored,
            p.background,
        );
        let menubar_blur_percent = global_blur_percent.min(100);
        let launchers = self.tray_launchers(&p.tray_apps);
        let apple_icon = p.left_icon == 1;
        let (network, controls, clock, collapse) = (
            p.network,
            p.control_center,
            p.notification_center,
            p.collapse,
        );
        self.broadcast_to_all_menubars_if_tx(move |s, tx| {
            tx.set_font_families(font, "Consolas");
            s.spotlight_icon = search;
            s.brightness_icon = brightness;
            s.monitor_icon = monitor_icon;
            s.blur_percent = menubar_blur_percent;
            s.color_icons = colored;
            s.tray_background = background;
            s.tray_launchers = launchers.clone();
            s.apple_icon = apple_icon;
            s.show_network = network;
            s.show_controls = controls;
            s.show_clock = clock;
            s.collapse_tray = collapse;
            true
        });
        self.wake_menubar_surface();
    }

    fn apply_font_to_auxiliary_surfaces(&self, font: &'static str, tiled_sidebar: bool) {
        for handle in self.settings_windows.lock().unwrap_or_else(|e| e.into_inner()).values() {
            handle.update(move |_, tx| {
                tx.set_font_families(font, "Consolas");
            });
        }
        for handle in self.monitor_windows.lock().unwrap_or_else(|e| e.into_inner()).values() {
            handle.update(move |s, tx| {
                tx.set_font_families(font, "Consolas");
                s.tiled_sidebar = tiled_sidebar;
            });
        }
        self.sync_files_appearance();
        if let Some(handle) = std::sync::OnceLock::get(&self.desktop_widgets_handle) {
            handle.update(move |_, tx| {
                tx.set_font_families(font, "Consolas");
            });
        }
        let secondary_widget_handles: Vec<_> = self
            .secondary_desktop_widgets_surfaces
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|(_, handle, _)| handle.clone())
            .collect();
        for handle in secondary_widget_handles {
            handle.update(move |_, tx| {
                tx.set_font_families(font, "Consolas");
            });
        }
        if let Some(handle) = std::sync::OnceLock::get(&self.add_apps_dialog) {
            handle.update(move |_, tx| {
                tx.set_font_families(font, "Consolas");
            });
        }
        if let Some(handle) = std::sync::OnceLock::get(&self.onboarding_window) {
            handle.update(move |_, tx| {
                tx.set_font_families(font, "Consolas");
            });
        }
        if let Some(handle) = self
            .core_flags
            .toast_banner_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            handle.update(move |_, tx| {
                tx.set_font_families(font, "Consolas");
            });
        }
        if let Some(handle) = self
            .core_flags
            .volume_hud_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
        {
            handle.update(move |_, tx| {
                tx.set_font_families(font, "Consolas");
            });
        }
    }

    #[allow(dead_code)]
    pub fn apply_live_dock_settings_from_struct(&self, settings: &ShellSettings) {
        self.apply_dock_changes(None, &settings.clone().normalized());
    }

    pub(in crate::state) fn apply_dock_changes(&self, previous: Option<&ShellSettings>, norm: &ShellSettings) {
        self.set_hot_corners_cached(norm.hot_corners);
        let p = &norm.preferences;
        let style_changed = previous.is_some_and(|old| {
            old.preferences.dark_tiles != p.dark_tiles || old.preferences.mac_icons != p.mac_icons
        });
        let spacing_changed=shell_ui::tokens::configure_spacing(p.spacing,p.tray_spacing,p.dock_offset);
        if previous.is_none_or(|old| old.preferences != *p || old.glass_style != norm.glass_style) {
            self.apply_surface_preferences(norm);
            self.wake_dock_surface();
            self.wake_all_menubar_surfaces();
        }
        if previous.is_none_or(|old| old.dock_allow_screenshots != norm.dock_allow_screenshots) {
            if let Some(sync) = std::sync::OnceLock::get(&self.dock_screenshot_sync) {
                sync(norm.dock_allow_screenshots);
            }
            self.sync_shot_appearance();
        }
        if !norm.dock_progress {
            *self.dock_progress_sample.lock().unwrap_or_else(|e| e.into_inner()) = Default::default();
        }
        if !self.is_headless && previous.is_none_or(|old| {
            old.minimize_effect != norm.minimize_effect
                || old.minimize_speed_percent != norm.minimize_speed_percent
                || old.genie_enabled != norm.genie_enabled
                || old.preferences.animations != p.animations
        }) {
            crate::genie_actor::apply_preferences(norm);
        }
        let badges_changed = self.dock_badges_enabled.swap(norm.dock_badges_enabled, Ordering::AcqRel)
            != norm.dock_badges_enabled;
        if badges_changed && norm.dock_badges_enabled {
            let items = self.last_notifications.read().unwrap_or_else(|e| e.into_inner()).items.clone();
            self.sync_dock_badges_from_notifications(&items);
        }
        let prev_tiles = self.icon_tiles.swap(norm.icon_tiles, Ordering::AcqRel);
        self.show_recents.store(norm.show_recents, Ordering::Release);
        let prev_dl = self
            .downloads_stack
            .swap(norm.downloads_stack, Ordering::AcqRel);
        let prev_folder = {
            let mut guard = self
                .downloads_folder
                .write()
                .unwrap_or_else(|e| e.into_inner());
            let prev = guard.clone();
            *guard = norm.downloads_folder.clone();
            prev
        };
        let prev_size = self
            .dock_icon_size_dip
            .swap(norm.dock_icon_size_dip, Ordering::AcqRel);
        let prev_mag = self
            .dock_magnify_percent
            .swap(norm.dock_magnify_percent, Ordering::AcqRel);
        let prev_apps_pin = self
            .show_apps_launcher
            .swap(norm.show_apps_launcher, Ordering::AcqRel);
        let prev_all = self.dock_all_displays.swap(norm.preferences.dock_all_displays, Ordering::AcqRel);
        let prev_separate_spaces = self
            .separate_spaces
            .swap(norm.separate_spaces, Ordering::AcqRel);
        let prev_dock_pos = {
            let mut guard = self
                .dock_position
                .write()
                .unwrap_or_else(|e| e.into_inner());
            let prev = *guard;
            *guard = norm.dock_position;
            prev
        };
        self.dock_auto_hide_enabled
            .store(norm.dock_auto_hide, Ordering::Release);
        self.dodge_maximized_enabled
            .store(norm.dodge_maximized, Ordering::Release);
        self.genie_enabled
            .store(norm.genie_enabled && norm.preferences.animations, Ordering::Release);
        self.recompute_window_animations_disabled();
        shell_win32::set_ignore_background_processes(norm.preferences.ignore_background_processes);
        if previous.is_some_and(|old| {
            old.preferences.ignore_background_processes
                != norm.preferences.ignore_background_processes
        }) {
            self.request_tracker_refresh(false);
        }

        if prev_apps_pin != norm.show_apps_launcher {
            let locale = self.locale();
            let pin_changed = {
                let mut pins = self.pin_store.lock().unwrap_or_else(|e| e.into_inner());
                sync_apps_launcher_pin(&mut pins, norm.show_apps_launcher, locale)
            };
            if pin_changed {
                self.sync_raw_apps_from_pins();
                self.request_tracker_refresh(true);
            }
        }
        let launcher_style_changed = self
            .icon_store
            .set_launcher_tile_style(norm.icon_tiles, p.dark_tiles);
        let icons_changed = prev_tiles != norm.icon_tiles || style_changed;
        if icons_changed {
            self.icon_store.invalidate_all_dock_icons();
        }
        if icons_changed || launcher_style_changed {
            self.refresh_apps_launcher();
        }
        if icons_changed || badges_changed || previous.is_none_or(|old| dock_items_changed(old, norm)) {
            self.rebuild_and_push_dock_items();
        }
        self.notify_autohide_poller();
        if spacing_changed || prev_dl != norm.downloads_stack
            || prev_dock_pos != norm.dock_position
            || prev_folder != norm.downloads_folder
            || prev_size != norm.dock_icon_size_dip
            || prev_mag != norm.dock_magnify_percent
        {
            self.apply_dock_layout_preferences_now();
        }
        if prev_all != p.dock_all_displays || prev_separate_spaces != norm.separate_spaces || prev_dock_pos != norm.dock_position
            || previous.is_some_and(|old| old.preferences.monitor != p.monitor)
        {
            self.mark_display_dirty();
            self.schedule_multi_monitor_reconcile_immediate();
        }
    }

    /// Recomputes `ShellWindowLayout` for the current `DockLayoutConfig` (size, magnification,
    /// Downloads Stack, pinned divider), reconfigures the Dock HWND & `HostBackdrop` on the UI
    /// thread if size changed (synchronously in headless unit tests), and pushes updated
    /// sizing/Downloads Stack state into `DockState`.
    pub fn apply_dock_layout_preferences_now(&self) {
        let entries = self
            .dock_entries
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let cfg = self.current_dock_layout_config(&entries);
        let cur_layout = self.current_dock_layout();
        let next_layout = cur_layout.with_edge(self.dock_position()).with_dock_layout_config(entries.len(), cfg);
        let window_changed = next_layout.dock_size_px != cur_layout.dock_size_px
            || next_layout.dock_pos_px != cur_layout.dock_pos_px;
        self.update_active_dock_layout(self.active_dock_monitor(), next_layout);
        let reconfigure_cb = if window_changed {
            self.dock_layout_reconfigure_cb
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .cloned()
        } else {
            None
        };
        if self.is_headless
            && let Some(ref cb) = reconfigure_cb
        {
            cb(next_layout);
        }
        let ui_reconfigure_cb = if self.is_headless {
            None
        } else {
            reconfigure_cb
        };

        let dl_view = self.build_current_downloads_stack_view();
        let base_icon_dip = cfg.base_icon_dip;
        let max_scale = cfg.max_scale;
        let mw = next_layout.dock_axis_extent();
        let (dw, dh) = next_layout.dock_size_dip;
        let live_hit = Arc::clone(&self.dock_live_hit);
        let pill_h_bits = Arc::clone(&self.dock_pill_height_dip_bits);
        self.dock_handle.update(move |state, _| {
            state.set_orientation(next_layout.dock_orientation());
            state.set_monitor_width_dip(mw);
            state.set_base_icon_size_dip(base_icon_dip);
            state.set_max_scale(max_scale);
            state.set_downloads_stack(dl_view);
            state.set_window_size(dw, dh);
            write_dock_live_hit_snapshot(&live_hit, &pill_h_bits, state);
        });
        if let Some(cb) = ui_reconfigure_cb {
            cb(next_layout);
        }
        self.wake_dock_surface();
    }
}

fn dock_items_changed(old: &ShellSettings, new: &ShellSettings) -> bool {
    old.excluded_processes != new.excluded_processes
        || old.preferences.dock_block != new.preferences.dock_block
        || old.preferences.show_running != new.preferences.show_running
        || old.preferences.group_minimized != new.preferences.group_minimized
        || old.dock_separate_minimized != new.dock_separate_minimized
        || old.folder_stacks != new.folder_stacks
        || old.dock_progress != new.dock_progress
        || old.show_apps_launcher != new.show_apps_launcher
        || old.show_recents != new.show_recents
        || old.downloads_stack != new.downloads_stack
        || old.dock_icon_size_dip != new.dock_icon_size_dip
}
