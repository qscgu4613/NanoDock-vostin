use super::settings_preferences::{ACTIONS, CORNERS};
use crate::state::ShellRuntime;
use Label::*;
use shell_ui::settings_window::{
    Control, Label, PAGE_MONITOR_GENERAL, PAGE_MONITOR_GOVERNOR, RadialOptionData, SettingsData,
    ShortcutControlData, ShortcutStatus, middle_hold_token_text,
};
use shell_win32::{
    DockEdge, ParsedShortcut, RADIAL_BUILTIN_APPMGR, RADIAL_BUILTIN_ARCHIVE,
    RADIAL_BUILTIN_CONTROL,
    RADIAL_BUILTIN_EXPLORER, RADIAL_BUILTIN_IDS, RADIAL_BUILTIN_SEARCH, RADIAL_BUILTIN_SETTINGS,
    RADIAL_BUILTIN_TASKMGR,
    RADIAL_BUILTIN_TERMINAL, RADIAL_MAX_SLOTS, SHORTCUT_ACTION_COUNT, ShellSettings,
    ShortcutAction, ShortcutSettings, ShortcutTrigger, parse_shortcut_chord,
};

#[path = "appmgr_pages.rs"]
pub(super) mod appmgr_pages;
#[path = "archive_pages.rs"]
pub(super) mod archive_pages;
#[path = "files_pages.rs"]
pub(super) mod files_pages;
#[path = "search_pages.rs"]
pub(super) mod search_pages;

use Control::*;
pub(super) type Pages = [Vec<(Label, Control)>; shell_ui::settings_window::PAGES.len()];

pub(super) fn choices(locale: shell_ui::UiLocale) -> impl Fn(usize, &[Label]) -> Control {
    move |index, labels| Choice(index, labels.iter().map(|item| item.text(locale)).collect())
}

impl ShellRuntime {
    pub fn settings_data(&self) -> SettingsData {
        let cfg = self
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .clone();
        let locale = self.locale();
        let mut pages = Pages::default();
        self.global_settings(&cfg, &mut pages);
        self.dock_general_settings(&cfg, &mut pages);
        self.dock_advanced_settings(&cfg, &mut pages);
        pages[16] =
            shell_ui::settings_window::dock_menu_controls(locale, &cfg.preferences.dock_menu);
        self.apps_settings(&cfg, &mut pages);
        self.launcher_settings(&cfg, &mut pages);
        self.tray_settings(&cfg, &mut pages);
        self.centers_settings(&cfg, &mut pages);
        self.shortcuts_settings(&cfg, &mut pages);
        self.files_settings(&cfg, &mut pages);
        self.shot_settings_pages(&cfg, &mut pages);
        self.monitor_settings(&cfg, &mut pages);
        search_pages::build_search_settings_pages(self, &cfg, &mut pages);
        self.archive_settings(&cfg, &mut pages);
        self.appmgr_settings(&cfg, &mut pages);
        SettingsData {
            locale,
            tiled_sidebar: cfg.preferences.tiled_sidebar,
            dark: self.effective_dark_theme(),
            reduce_transparency: self.effective_reduce_transparency(),
            components: super::settings_preferences::current_component_selection(&cfg),
            onboarding_completed: cfg.preferences.onboarding_completed,
            pages,
        }
    }

    fn global_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        let locale = self.locale();
        let choice = choices(self.locale());
        let prefs = &cfg.preferences;
        pages[0] = vec![
            (Material, choice(prefs.frosted as usize, &[Glass, Frosted])),
            (Blur, Step(prefs.blur, 0, 100, 5)),
            (UiScale, Step(prefs.scale, 75, 200, 5)),
            (
                MenuStyle,
                choice(prefs.tiled_sidebar as usize, &[FloatingMenu, TiledMenu]),
            ),
            (Theme, choice(prefs.theme as usize, &[System, Light, Dark])),
        ];
        if !prefs.frosted {
            pages[0].push((Glass, choice(cfg.glass_style as usize, &[Clear, Tinted])));
        }
        pages[0].push((Animations, Switch(prefs.animations)));
        if prefs.animations {
            pages[0].push((Speed, Step(cfg.minimize_speed_percent, 25, 400, 25)));
        }
        pages[0].extend([
            (Exclusions, Navigate(6)),
            (Interface, Section),
            (Renderer, choice(prefs.renderer as usize, &[Auto, Gpu])),
            (
                Language,
                Choice(
                    locale.to_u8() as usize,
                    vec!["简体", "繁體", "香港", "English"],
                ),
            ),
            (
                Font,
                Choice(
                    prefs.font as usize,
                    vec![System.text(locale), "Segoe UI", "Microsoft YaHei"],
                ),
            ),
            (
                NanoWindowOpenBehavior,
                choice(
                    prefs.nano_window_open_behavior.to_choice_index(),
                    &[NanoWindowOpenNew, NanoWindowOpenPreferExisting],
                ),
            ),
        ]);
        let count = self.current_monitor_topology().len().max(1) as u32;
        pages[9] = vec![
            (
                Refresh,
                Stops(
                    prefs.refresh_rate,
                    shell_win32::dpi::refresh_stops(self.active_dock_monitor()),
                ),
            ),
            (
                Login,
                choice(cfg.autostart as usize, &[Off, User, Elevated]),
            ),
            (Protect, Switch(prefs.protect_exit)),
            (HideTaskbar, Switch(prefs.hide_taskbar)),
            (Monitor, Section),
        ];
        if !prefs.dock_all_displays {
            pages[9].push((Follow, Switch(cfg.separate_spaces)));
        }
        if !prefs.dock_all_displays && !cfg.separate_spaces {
            pages[9].push((Monitor, Step((prefs.monitor + 1).min(count), 1, count, 1)));
        }
        let widgets = self.widget_summary_snapshot();
        pages[10] = vec![
            (HideDesktop, Switch(prefs.hide_desktop)),
            (AutoWidgets, Switch(prefs.auto_widgets)),
            (Widgets, Switch(widgets.show_desktop_widgets)),
            (WidgetGallery, Command),
            (WidgetMono, Switch(widgets.aod_mode)),
            (Collection, Section),
            (Hardware, Switch(prefs.hardware)),
            (CaptureNotifications, Switch(prefs.notifications)),
            (CaptureMedia, Switch(prefs.media)),
        ];
        if let Some(handle) = self.stage_manager_handle() {
            pages[10].push((Stage, Switch(handle.is_enabled())));
        }
    }
    fn dock_general_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        let choice = choices(self.locale());
        let prefs = &cfg.preferences;
        let position = match cfg.dock_position {
            DockEdge::Left => 0,
            DockEdge::Bottom => 1,
            DockEdge::Right => 2,
        };
        let visibility = if cfg.dock_auto_hide {
            0
        } else if cfg.dodge_maximized {
            1
        } else {
            2
        };
        let minimize = if !cfg.dock_separate_minimized {
            0
        } else if prefs.group_minimized {
            2
        } else {
            1
        };
        pages[1] = vec![
            (
                DockSource,
                choice(
                    prefs.dock_source as usize,
                    &[TaskbarFrequent, DesktopStart, DockManualOnly],
                ),
            ),
            (Size, Step(cfg.dock_icon_size_dip, 32, 72, 2)),
            (Magnify, Switch(cfg.dock_magnify_percent > 100)),
        ];
        if cfg.dock_magnify_percent > 100 {
            pages[1].push((Zoom, Step(cfg.dock_magnify_percent, 102, 200, 2)));
        }
        pages[1].extend([
            (
                Spacing,
                choice(prefs.spacing as usize, &[Narrow, Medium, Wide]),
            ),
            (DockHeight, Step(prefs.dock_offset, 0, 60, 2)),
            (DockBlur, Step(prefs.dock_blur, 0, 100, 1)),
            (
                Visibility,
                choice(visibility, &[AlwaysHide, Avoid, AlwaysShow]),
            ),
            (Position, choice(position, &[Left, Bottom, Right])),
            (DockDisplays, choice(prefs.dock_all_displays as usize, &[DockFollowPointer, DockAllDisplays])),
            (WindowBehavior, Section),
            (
                IgnoreBackgroundProcesses,
                Switch(prefs.ignore_background_processes),
            ),
            (
                MinimizeTo,
                choice(minimize, &[AppIcon, WindowTile, Grouped]),
            ),
            (MinAnimation, Switch(cfg.genie_enabled)),
        ]);
        if cfg.genie_enabled && prefs.animations {
            pages[1].push((
                Effect,
                choice(cfg.minimize_effect as usize, &[Genie, Scale]),
            ));
        }
    }
    fn dock_advanced_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        let choice = choices(self.locale());
        let prefs = &cfg.preferences;
        pages[4] = vec![(Indicator, Switch(prefs.indicator))];
        if prefs.indicator {
            pages[4].extend([
                (IndicatorLength, Step(cfg.indicator_length, 48, 168, 2)),
                (IndicatorThickness, Step(cfg.indicator_thickness, 2, 10, 1)),
                (Distance, Step(prefs.indicator_offset, 0, 24, 1)),
                (ActivationDelay, Step(prefs.activation_delay, 0, 2000, 50)),
                (
                    IndicatorColor,
                    choice(cfg.indicator_white as usize, &[Black, White]),
                ),
            ]);
        }
        let mask = if !cfg.icon_tiles {
            0
        } else if prefs.dark_tiles {
            2
        } else {
            1
        };
        pages[4].extend([
            (DockItems, Section),
            (ManageApps, Navigate(8)),
            (MacIcons, Switch(prefs.mac_icons)),
            (Tiles, choice(mask, &[Native, LightMask, DarkMask])),
            (DockBlock, Navigate(14)),
            (ShowRunning, Switch(prefs.show_running)),
            (Actions, Section),
            (HoverPreview, Switch(prefs.preview)),
        ]);
        if prefs.preview {
            pages[4].extend([
                (
                    PreviewSize,
                    choice(cfg.dock_preview_size as usize, &[Small, Medium, Large]),
                ),
                (FullscreenPreview, Switch(cfg.dock_preview_fullscreen)),
            ]);
        }
        pages[4].extend([
            (ActivityBounce, Switch(prefs.activity_bounce)),
            (LaunchBounce, Switch(prefs.launch_bounce)),
            (Corners, Section),
        ]);
        for (corner, action) in CORNERS.into_iter().zip(cfg.hot_corners) {
            pages[4].push((
                corner,
                choice(action as usize, &ACTIONS.map(|(_, label)| label)),
            ));
        }
        pages[4].extend([
            (Extras, Section),
            (AllowScreenshots, Switch(cfg.dock_allow_screenshots)),
            (Progress, Switch(cfg.dock_progress)),
            (Badges, Switch(cfg.dock_badges_enabled)),
            (Downloads, Switch(cfg.downloads_stack)),
        ]);
    }
    fn apps_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        pages[8] = vec![
            (AddApp, Command),
            (ImportTaskbar, Command),
            (ImportDesktop, Command),
        ];
        self.append_dock_preferences(&mut pages[8]);
        for stack in &cfg.folder_stacks {
            let path = stack.path.clone();
            pages[8].extend([
                (
                    DockItems,
                    DockApp {
                        id: format!("rune:stack:{path}"),
                        title: std::path::Path::new(&path).file_name().map_or_else(
                            || path.clone(),
                            |name| name.to_string_lossy().into_owned(),
                        ),
                        actions: vec![Remove],
                    },
                ),
                (
                    StackViewMode,
                    Stack(
                        path.clone(),
                        stack.view as usize,
                        [ListView, GridView, FanView],
                    ),
                ),
                (
                    StackOrder,
                    Stack(path, stack.sort as usize, [Modified, ByName, Added]),
                ),
            ]);
        }
    }
    fn launcher_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        let choice = choices(self.locale());
        let prefs = &cfg.preferences;
        pages[3] = vec![
            (Visible, Switch(cfg.show_apps_launcher)),
            (StartMenuWinKey, Switch(prefs.intercept_win_start_menu)),
            (Rows, Step(cfg.launcher_rows, 3, 8, 1)),
            (Columns, Step(cfg.launcher_columns, 4, 10, 1)),
            (HideLabels, Switch(prefs.hide_labels)),
            (
                SearchPosition,
                choice(prefs.search_position as usize, &[Top, Bottom]),
            ),
            (
                Source,
                choice(
                    match prefs.source {
                        2 => 1,
                        3 => 2,
                        _ => 0,
                    },
                    &[Executables, LauncherStartStore, DesktopStart],
                ),
            ),
            (Folders, Switch(prefs.folders)),
            (Shortcut, Switch(prefs.shortcut)),
            (
                Paging,
                choice(prefs.paging as usize, &[Horizontal, Vertical]),
            ),
        ];
    }
    fn tray_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        let choice = choices(self.locale());
        let prefs = &cfg.preferences;
        pages[2] = vec![
            (TrayHeight, Step(prefs.tray_height, 22, 48, 1)),
            (TraySpacing, Step(prefs.tray_spacing, 0, 24, 1)),
            (Collapse, Switch(prefs.collapse)),
            (Colored, Switch(prefs.colored)),
            (
                Background,
                choice(
                    prefs.background as usize,
                    &[BlurOnly, Transparent, BorderBlur],
                ),
            ),
            (
                TrayVisibility,
                choice(prefs.tray_visibility as usize, &[AlwaysShow, Avoid, Hide]),
            ),
        ];
        if prefs.tray_visibility != 0 {
            pages[2].extend([
                (TrayDelay, Step(prefs.tray_delay, 0, 2000, 50)),
                (HideDelay, Step(prefs.hide_delay, 0, 5000, 50)),
            ]);
        }
        pages[2].extend([
            (
                LeftIcon,
                Choice(prefs.left_icon as usize, vec!["Windows", "macOS"]),
            ),
            (TrayDefaults, Section),
            (NetIcon, Switch(prefs.network)),
            (Controls, Switch(prefs.control_center)),
            (Notifications, Switch(prefs.notification_center)),
        ]);
        if prefs.hardware {
            pages[2].push((MonitorIcon, Switch(prefs.monitor_icon)));
        }
        pages[2].extend([
            (Spotlight, Switch(prefs.spotlight)),
            (Brightness, Switch(prefs.brightness)),
            (CustomTray, Command),
        ]);
        pages[2].extend(
            prefs
                .tray_apps
                .iter()
                .map(|path| (TrayApps, Excluded(path.clone()))),
        );
        pages[2].extend([
            (Extras, Section),
            (Global, Switch(cfg.global_menu)),
            (Network, Switch(cfg.show_network_speed)),
        ]);
        if prefs.hardware {
            pages[2].extend([
                (Cpu, Switch(cfg.show_cpu)),
                (Memory, Switch(cfg.show_memory)),
                (Temperature, Switch(cfg.show_temperature)),
            ]);
        }
        pages[2].push((Ime, Switch(cfg.show_ime)));
        if prefs.media {
            pages[2].push((Lyrics, Switch(cfg.show_lyrics)));
        }
        let tray = self.tray_settings_items();
        if !tray.is_empty() {
            pages[2].push((Tray, Section));
        }
        for item in tray {
            let caption = if item.tooltip.trim().is_empty() {
                item.id.clone()
            } else {
                item.tooltip
            };
            pages[2].push((Tray, TrayIcon(item.id, caption, item.is_promoted)));
        }
    }
    fn centers_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        let locale = self.locale();
        let choice = choices(self.locale());
        let prefs = &cfg.preferences;
        let widgets = self.widget_summary_snapshot();
        for (index, label) in [
            Wired,
            Wifi,
            Bluetooth,
            Focus,
            Energy,
            Stage,
            Brightness,
            Volume,
            Player,
            MonitorIcon,
            Panel,
            Security,
            Apps,
            Spotlight,
        ]
        .into_iter()
        .enumerate()
        {
            pages[11].push((
                label,
                CenterItem(index, prefs.controls[index], prefs.cards[index]),
            ));
        }
        pages[5] = vec![
            (EditAccessories, Command),
            (SystemAlerts, Section),
            (DriveAlert, Switch(prefs.drive_alert)),
            (BluetoothAlert, Switch(prefs.bluetooth_alert)),
            (NotificationBlock, Navigate(15)),
            (NotificationSettings, Command),
            (
                NotificationMaterial,
                choice(cfg.notification_frosted_cards as usize, &[Glass, Frosted]),
            ),
        ];
        if !widgets.accessory_items.is_empty() {
            pages[5].push((Widgets, Section));
        }
        for item in widgets.accessory_items {
            let shown = !cfg.hidden_notification_widgets.contains(&item.widget_id);
            pages[5].push((
                Notifications,
                Accessory(item.widget_id, item.display_name, shown),
            ));
        }

        for (page, label, entries) in [
            (6, Exclusions, &cfg.excluded_processes),
            (14, DockBlock, &prefs.dock_block),
            (15, NotificationBlock, &prefs.notification_block),
        ] {
            pages[page].push((label, Link(Choose.text(locale).into())));
            pages[page].extend(entries.iter().map(|p| (label, Excluded(p.clone()))));
        }
        pages[12] = vec![
            (
                FirstDay,
                choice(prefs.first_day as usize, &[Sunday, Monday]),
            ),
            (
                Style,
                Choice(
                    prefs.date_style as usize,
                    vec![System.text(locale), "YYYY/MM/DD", "YYYY-MM-DD", "MM/DD"],
                ),
            ),
            (
                ClockMode,
                Choice(prefs.twelve_hour as usize, vec!["24 h", "12 h"]),
            ),
            (
                Zone,
                choice(prefs.zone as usize, &[System, Beijing, London, Washington]),
            ),
        ];
        let locale = self.locale();
        let (update_summary, has_available_update, update_is_error) =
            self.updater_ui_snapshot(locale);
        let mut about_rows = vec![
            (
                Version,
                Detail(format!(
                    "{} · NanoDock-vostin (unofficial modified build)",
                    env!("CARGO_PKG_VERSION")
                )),
            ),
            (Repo, Link("github.com/DimoADE/NanoDock".into())),
            (License, Link("GPL-3.0".into())),
            (Changelog, Command),
            (
                Contact,
                Detail("Unofficial build: do not report issues to the original author".into()),
            ),
            (UpdateSection, Section),
            (AutoCheckUpdates, Switch(prefs.auto_check_updates)),
            (UpdateStatus, Detail(update_summary)),
            (CheckForUpdates, Command),
        ];
        if has_available_update {
            about_rows.push((DownloadAndInstallUpdate, Command));
            about_rows.push((SkipThisVersion, Command));
            about_rows.push((OpenReleasePage, Command));
        } else if update_is_error {
            about_rows.push((OpenReleasePage, Command));
        }
        pages[7] = about_rows;
        pages[13] = vec![
            (Schema, Detail(cfg.schema_version.to_string())),
            (OpenFolder, Command),
            (ClearCache, Command),
            (Reset, ConfirmAction),
            (ClearData, ConfirmAction),
        ];
    }

    fn shortcuts_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        let locale = self.locale();
        let sc = &cfg.preferences.shortcuts;
        let statuses = std::sync::OnceLock::get(&self.shortcut_statuses_cb)
            .map(|cb| cb())
            .unwrap_or_else(|| offline_shortcut_statuses(self, sc));
        let mid_token = middle_hold_token_text(locale);
        let action_rows = [
            (ShortcutAction::OpenDock, ShortcutOpenDock),
            (ShortcutAction::OpenTray, ShortcutOpenTray),
            (ShortcutAction::OpenLauncher, ShortcutOpenLauncher),
            (ShortcutAction::OpenNotifications, ShortcutOpenNotifications),
            (ShortcutAction::OpenSpotlight, ShortcutOpenSpotlight),
            (ShortcutAction::RadialMenu, ShortcutRadialMenu),
            (ShortcutAction::OpenFiles, ShortcutOpenFiles),
            (ShortcutAction::CaptureScreenshot, ShortcutCaptureScreenshot),
            (ShortcutAction::OpenShotHistory, ShortcutOpenShotHistory),
            (ShortcutAction::OpenMonitor, ShortcutOpenMonitor),
            (ShortcutAction::OpenSearch, ShortcutOpenSearch),
            (ShortcutAction::OpenArchive, ShortcutOpenArchive),
            (ShortcutAction::OpenAppManager, ShortcutOpenAppManager),
        ];

        let mut rows = vec![(GlobalShortcuts, Section)];
        for (action, label) in action_rows {
            let idx = action.index();
            let binding = sc.binding(action);
            let keycaps = binding
                .parsed()
                .map(|p| p.keycap_tokens(mid_token))
                .unwrap_or_else(|| vec![binding.chord.clone()]);
            rows.push((
                label,
                ShortcutBinding(ShortcutControlData {
                    action_index: idx,
                    enabled: binding.enabled,
                    chord: binding.chord.clone(),
                    keycaps,
                    status: statuses[idx].clone(),
                    allows_middle_hold: action == ShortcutAction::RadialMenu,
                }),
            ));
        }
        rows.push((CheckShortcutConflicts, Command));
        rows.push((RestoreDefaultShortcuts, ConfirmAction));

        rows.push((RadialMenuSection, Section));
        let selected_count = sc.radial.selected_ids.len();
        let can_check_more = selected_count < RADIAL_MAX_SLOTS;
        rows.push((
            RadialMenuHint,
            Detail(format!("{selected_count} / {RADIAL_MAX_SLOTS}")),
        ));
        for builtin_id in RADIAL_BUILTIN_IDS {
            let title = builtin_radial_label(builtin_id)
                .map_or(builtin_id, |l| l.text(locale))
                .to_owned();
            let slot_order = sc.radial.slot_index_of(builtin_id);
            rows.push((
                RadialMenuSection,
                RadialOption(RadialOptionData {
                    id: builtin_id.to_owned(),
                    title,
                    subtitle: None,
                    slot_order,
                    can_check: slot_order.is_some() || can_check_more,
                    removable: false,
                }),
            ));
        }
        for custom in &sc.radial.custom_items {
            let slot_order = sc.radial.slot_index_of(&custom.id);
            rows.push((
                RadialMenuSection,
                RadialOption(RadialOptionData {
                    id: custom.id.clone(),
                    title: custom.title.clone(),
                    subtitle: Some(custom.path.clone()),
                    slot_order,
                    can_check: slot_order.is_some() || can_check_more,
                    removable: true,
                }),
            ));
        }
        rows.push((RadialAddCustom, Link(Choose.text(locale).to_owned())));
        pages[17] = rows;
    }

    fn monitor_settings(&self, cfg: &ShellSettings, pages: &mut Pages) {
        let locale = self.locale();
        let choice = choices(locale);
        let mon = &cfg.preferences.nano_monitor;
        let interval_idx = match mon.sample_interval_ms {
            500 => 0,
            1000 => 1,
            2000 => 2,
            _ => 3,
        };
        let ifeo_status = if self.is_headless {
            shell_win32::TaskMgrTakeoverStatus::Inactive
        } else {
            shell_win32::query_taskmgr_ifeo_status()
        };
        let ifeo_active = matches!(ifeo_status, shell_win32::TaskMgrTakeoverStatus::ActiveOurs);
        let admin = *self.monitor_authorization.lock().unwrap_or_else(|e| e.into_inner());
        let admin_switch = if admin.pending {
            LockedSwitch(admin.enabled)
        } else {
            Switch(admin.enabled)
        };
        let takeover_detail = format_takeover_status_detail(
            &ifeo_status,
            mon.intercept_ctrl_shift_esc,
            locale,
        );
        pages[PAGE_MONITOR_GENERAL] = vec![
            (MonitorSectionGeneral, Section),
            (MonitorEnabled, Switch(mon.enabled)),
            (
                MonitorSampleInterval,
                choice(
                    interval_idx,
                    &[
                        MonitorInterval500ms,
                        MonitorInterval1000ms,
                        MonitorInterval2000ms,
                        MonitorInterval5000ms,
                    ],
                ),
            ),
            (
                MonitorDefaultTab,
                choice(
                    (mon.default_tab as usize).min(10),
                    &[
                        MonitorTabOverview,
                        MonitorTabProcesses,
                        MonitorTabCpu,
                        MonitorTabMemory,
                        MonitorTabGpu,
                        MonitorTabDisk,
                        MonitorTabNetwork,
                        MonitorTabStartup,
                        MonitorTabServices,
                        MonitorTabPorts,
                        MonitorGovernor,
                    ],
                ),
            ),
            (MonitorDefaultGroupByApp, Switch(mon.default_group_by_app)),
            (MonitorDefaultTreeView, Switch(mon.default_tree_view)),
            (MonitorShowHeatShading, Switch(mon.show_heat_shading)),
            (MonitorShowDeviceDrawer, Switch(mon.show_device_drawer)),
            (MonitorShowSystemProcesses, Switch(mon.show_system_processes)),
            (
                MonitorHighlightSingleCoreSpike,
                Switch(mon.highlight_single_core_spike),
            ),
            (MonitorSectionTakeover, Section),
            (MonitorTakeoverStatus, Detail(takeover_detail)),
            (MonitorAdminAuthorization, admin_switch),
            (MonitorReplaceTaskMgrIfeo, Switch(ifeo_active)),
            (
                MonitorInterceptCtrlShiftEsc,
                Switch(mon.intercept_ctrl_shift_esc),
            ),
            (MonitorRestoreNativeTaskMgr, ConfirmAction),
            (MonitorLaunchNativeTaskMgr, Command),
            (MonitorSectionSafety, Section),
            (MonitorConfirmBeforeKill, Switch(mon.confirm_before_kill)),
            (MonitorProtectCriticalProcesses, LockedSwitch(true)),
            (MonitorSectionIntegration, Section),
            (
                MonitorMenubarClickOpens,
                Switch(mon.menubar_click_opens_monitor),
            ),
            (
                MonitorInterceptRadialTaskmgr,
                Switch(mon.intercept_radial_taskmgr),
            ),
            (MonitorShowNvmeHealth, Switch(mon.show_nvme_health)),
            (MonitorOpenNow, Command),
        ];

        let mut gov_rows = vec![
            (MonitorGovernorSection, Section),
            (MonitorGovernorEnabled, Switch(mon.governor_enabled)),
            (MonitorGovernorDryRun, Switch(mon.governor_dry_run)),
            (
                MonitorGovernorCpuThreshold,
                Step(mon.governor_cpu_threshold, 50, 98, 1),
            ),
            (
                MonitorGovernorProtectForeground,
                Switch(mon.governor_protect_foreground),
            ),
            (MonitorGovernorUseEcoQos, Switch(mon.governor_use_eco_qos)),
            (MonitorRulesSection, Section),
        ];
        if mon.app_rules.is_empty() {
            gov_rows.push((MonitorRulesEmpty, Detail(String::new())));
        } else {
            for rule in &mon.app_rules {
                let base_label = monitor_rule_action_label(rule.action, locale);
                let action_summary = match rule.affinity_mask {
                    Some(mask) => format!("{base_label} · 0x{mask:X}"),
                    None => base_label.to_owned(),
                };
                gov_rows.push((
                    MonitorRulesSection,
                    ProcessRule {
                        process_name: rule.process_name.clone(),
                        action_summary,
                        enabled: rule.enabled,
                    },
                ));
            }
            gov_rows.push((MonitorRulesClearAll, ConfirmAction));
        }
        pages[PAGE_MONITOR_GOVERNOR] = gov_rows;
    }
}

fn format_takeover_status_detail(
    ifeo: &shell_win32::TaskMgrTakeoverStatus,
    hook_enabled: bool,
    locale: shell_ui::UiLocale,
) -> String {
    match ifeo {
        shell_win32::TaskMgrTakeoverStatus::ActiveOurs => match locale {
            shell_ui::UiLocale::EnUs => "Active (IFEO + Ctrl+Shift+Esc)".to_owned(),
            shell_ui::UiLocale::ZhTw | shell_ui::UiLocale::ZhHk => "已完全接管（IFEO + 快捷鍵）".to_owned(),
            shell_ui::UiLocale::ZhCn => "已完全接管（IFEO + 快捷键）".to_owned(),
        },
        shell_win32::TaskMgrTakeoverStatus::TakenByOther(other) => match locale {
            shell_ui::UiLocale::EnUs => format!("Taken by another tool: {other}"),
            shell_ui::UiLocale::ZhTw | shell_ui::UiLocale::ZhHk => format!("已被其他程式接管：{other}"),
            shell_ui::UiLocale::ZhCn => format!("已被其他程序接管：{other}"),
        },
        shell_win32::TaskMgrTakeoverStatus::Inactive if hook_enabled => match locale {
            shell_ui::UiLocale::EnUs => "Hotkey only (Ctrl+Shift+Esc)".to_owned(),
            shell_ui::UiLocale::ZhTw | shell_ui::UiLocale::ZhHk => "僅接管 Ctrl+Shift+Esc 快捷鍵".to_owned(),
            shell_ui::UiLocale::ZhCn => "仅接管 Ctrl+Shift+Esc 快捷键".to_owned(),
        },
        shell_win32::TaskMgrTakeoverStatus::Inactive => match locale {
            shell_ui::UiLocale::EnUs => "Not taken over (Native Task Manager)".to_owned(),
            shell_ui::UiLocale::ZhTw | shell_ui::UiLocale::ZhHk => "未接管（使用系統工作管理員）".to_owned(),
            shell_ui::UiLocale::ZhCn => "未接管（使用系统任务管理器）".to_owned(),
        },
    }
}

fn monitor_rule_action_label(
    action: shell_win32::ProcessRuleAction,
    locale: shell_ui::UiLocale,
) -> &'static str {
    let label = match action {
        shell_win32::ProcessRuleAction::EcoQos => MonitorRuleEcoQos,
        shell_win32::ProcessRuleAction::BelowNormal => MonitorRuleBelowNormal,
        shell_win32::ProcessRuleAction::Idle => MonitorRuleIdle,
        shell_win32::ProcessRuleAction::Normal => MonitorRuleNormal,
        shell_win32::ProcessRuleAction::High => MonitorRuleHigh,
        shell_win32::ProcessRuleAction::AffinityOnly => MonitorRuleAffinityOnly,
        shell_win32::ProcessRuleAction::Exempt => MonitorRuleExempt,
    };
    label.text(locale)
}

fn builtin_radial_label(id: &str) -> Option<Label> {
    match id {
        RADIAL_BUILTIN_EXPLORER => Some(RadialExplorer),
        RADIAL_BUILTIN_TASKMGR => Some(RadialTaskManager),
        RADIAL_BUILTIN_CONTROL => Some(RadialControlPanel),
        RADIAL_BUILTIN_SETTINGS => Some(RadialSystemSettings),
        RADIAL_BUILTIN_TERMINAL => Some(RadialTerminal),
        RADIAL_BUILTIN_SEARCH => Some(RadialSearch),
        RADIAL_BUILTIN_ARCHIVE => Some(RadialBuiltinArchive),
        RADIAL_BUILTIN_APPMGR => Some(RadialBuiltinAppManager),
        _ => None,
    }
}

fn offline_shortcut_statuses(
    runtime: &ShellRuntime,
    cfg: &ShortcutSettings,
) -> [ShortcutStatus; SHORTCUT_ACTION_COUNT] {
    let locale = runtime.locale();
    let reserved: Vec<(ParsedShortcut, String)> = [
        ("Ctrl+,", "设置", "Settings"),
        ("Alt+~", "窗口切换", "Window Cycle"),
        ("Win+Shift+M", "台前调度", "Stage Manager"),
        ("Ctrl+Alt+Shift+Q", "紧急恢复", "Emergency Restore"),
    ]
    .into_iter()
    .filter_map(|(spec, zh, en)| {
        let parsed = parse_shortcut_chord(spec)?;
        let name = if matches!(locale, shell_ui::UiLocale::EnUs) {
            en
        } else {
            zh
        };
        Some((parsed, name.to_owned()))
    })
    .collect();
    let action_labels = [
        ShortcutOpenDock,
        ShortcutOpenTray,
        ShortcutOpenLauncher,
        ShortcutOpenNotifications,
        ShortcutRadialMenu,
        ShortcutOpenSpotlight,
        ShortcutOpenFiles,
        ShortcutCaptureScreenshot,
        ShortcutOpenMonitor,
        ShortcutOpenShotHistory,
        ShortcutOpenSearch,
        ShortcutOpenArchive,
        ShortcutOpenAppManager,
    ];
    let mut claimed: Vec<(ParsedShortcut, String)> = Vec::new();
    let mut out: [ShortcutStatus; SHORTCUT_ACTION_COUNT] =
        std::array::from_fn(|_| ShortcutStatus::Disabled);
    for action in ShortcutAction::ALL {
        let idx = action.index();
        let binding = cfg.binding(action);
        let Some(parsed) = binding.parsed() else {
            out[idx] = ShortcutStatus::Invalid;
            continue;
        };
        if matches!(parsed.trigger, ShortcutTrigger::MiddleMouseHold)
            && action != ShortcutAction::RadialMenu
        {
            out[idx] = ShortcutStatus::Invalid;
            continue;
        }
        if let Some((_, other)) = reserved.iter().find(|(r, _)| *r == parsed) {
            out[idx] = ShortcutStatus::ConflictWithApp(other.clone());
            continue;
        }
        if let Some((_, other)) = claimed.iter().find(|(c, _)| *c == parsed) {
            out[idx] = ShortcutStatus::ConflictWithApp(other.clone());
            continue;
        }
        claimed.push((parsed, action_labels[idx].text(locale).to_owned()));
        out[idx] = if binding.enabled {
            ShortcutStatus::Available
        } else {
            ShortcutStatus::Disabled
        };
    }
    out
}
