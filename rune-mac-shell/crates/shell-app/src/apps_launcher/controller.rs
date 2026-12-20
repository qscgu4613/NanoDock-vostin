// `AppsLauncherController` state, open/close/query/launch/pin orchestration, and callbacks.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use rune::WindowHandle;
use shell_compositor::{FocusDismissSubclass, HostBackdropController, MenuSurfaceSubclass, OutsideClickDismissGuard};
use shell_ui::{
    AppsLauncherCategory, AppsLauncherItem, AppsLauncherState, GlobalSurfaceStyle,
    POPOVER_SHADOW_MARGIN_DIP, UiLocale,
};
use shell_win32::dock_store::GlassStyle;
use shell_win32::{
    AppsRecentRecord, MonitorMetrics, PinnedShortcut, SpotlightEntry,
    allow_set_foreground_window_any, log_warn,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};

use crate::popovers::PopoverController;
use crate::state::{ShellRuntime, resolve_uwp_aumid};
use crate::watchdog::{UiStage, enter_ui_stage};

use super::catalog::{
    APPS_LAUNCHER_WARM_GPU_ICONS, SessionIconHandles, build_apps_launcher_items_cached_only,
    build_recent_launcher_items_cached_only, clear_closed_launcher_state, filter_apps_for_launcher,
    resolve_pinned_launcher_item_ids, retain_warm_session_icons,
};
use super::hydration::{
    LauncherIconMiss, hydrate_launcher_misses_on_sta, hydrate_uwp_launcher_misses_on_mta,
    ordered_priority_app_ids, partition_launcher_misses, remap_misses_to_tile_order,
};
use super::classic;
use super::window::begin_open_latency_trace;

/// Live Win32 compositor, focus-dismiss subclass, and catalog/icon coordinator for the dedicated
/// focusable `"apps_launcher"` Rune window.
pub struct AppsLauncherController {
    pub(super) window_handle: Option<WindowHandle>,
    pub(super) hwnd: isize,
    pub(super) dpi_scale: f32,
    pub(super) surface_subclass: Option<MenuSurfaceSubclass>,
    pub(super) backdrop: Option<HostBackdropController>,
    pub(crate) capture:
        Option<crate::os_services::live_window_capture::dock::worker::BackdropCapture>,
    pub(super) surface_style: GlobalSurfaceStyle,
    pub(super) fullscreen_blur_percent: u32,
    pub(super) allow_screenshots: bool,
    pub(super) focus_subclass: Option<FocusDismissSubclass>,
    pub(super) dismiss_guard: Option<OutsideClickDismissGuard>,
    pub(super) dismiss_generation: u64,
    pub(super) is_open: bool,
    pub(super) closing_anim: bool,
    pub(super) is_open_flag: Arc<AtomicBool>,
    pub(super) reduce_transparency: bool,
    pub(super) query_gen: Arc<AtomicU64>,
    pub(super) visible_start_idx: Arc<AtomicUsize>,
    pub(super) release_on_close: bool,
    pub(super) pending_open: bool,
    pub(super) pending_reveal_focus: bool,
    pub(super) target_monitor: Option<MonitorMetrics>,
    pub(super) fullscreen: bool,
    pub(super) classic_config: Option<classic::Config>,
    pub(super) catalog: Vec<SpotlightEntry>,
    pub(super) last_ranked_entries: Vec<SpotlightEntry>,
    pub(super) start_search_targets: HashMap<String, super::start_search::StartSearchTarget>,
    pub(super) self_weak: Option<Weak<Mutex<Self>>>,
    pub(super) last_query: String,
    pub(super) last_category: AppsLauncherCategory,
    pub(super) session_icons: SessionIconHandles,
    pub(super) session_icon_epoch: u64,
    pub(super) warm_priority_ids: Vec<String>,
}

impl AppsLauncherController {
    pub fn new(release_on_close: bool) -> Self {
        Self {
            window_handle: None,
            hwnd: 0,
            dpi_scale: 1.0,
            surface_subclass: None,
            backdrop: None,
            capture: None,
            surface_style: GlobalSurfaceStyle::default(),
            fullscreen_blur_percent: 100,
            allow_screenshots: true,
            focus_subclass: None,
            dismiss_guard: None,
            dismiss_generation: 0,
            is_open: false,
            closing_anim: false,
            is_open_flag: Arc::new(AtomicBool::new(false)),
            reduce_transparency: false,
            query_gen: Arc::new(AtomicU64::new(0)),
            visible_start_idx: Arc::new(AtomicUsize::new(0)),
            release_on_close,
            pending_open: false,
            pending_reveal_focus: false,
            target_monitor: None,
            fullscreen: false,
            classic_config: None,
            catalog: Vec::new(),
            last_ranked_entries: Vec::new(),
            start_search_targets: HashMap::new(),
            self_weak: None,
            last_query: String::new(),
            last_category: AppsLauncherCategory::All,
            session_icons: Arc::new(Mutex::new(HashMap::new())),
            session_icon_epoch: 0,
            warm_priority_ids: Vec::new(),
        }
    }

    /// Drops warm GPU icon handles whenever Dock's icon mask setting (`icon_tiles` / `dark_tiles`)
    /// has changed since this controller last populated `session_icons`.
    pub(super) fn sync_session_icon_epoch(&mut self, runtime: &ShellRuntime) {
        let epoch = runtime.icon_store.launcher_icon_epoch();
        if self.session_icon_epoch != epoch {
            self.session_icon_epoch = epoch;
            if let Ok(mut session) = self.session_icons.lock() {
                session.clear();
            }
        }
    }

    /// Clones the Rune `WindowHandle` and raw HWND for UI-thread scale resynchronization.
    pub(crate) fn window_handle_and_hwnd(&self) -> (Option<WindowHandle>, isize) {
        (self.window_handle.clone(), self.hwnd)
    }

    /// Returns a lock-free atomic handle updated by the UI when scrolling changes the first
    /// visible grid index, letting the background STA hydrator jump straight to the visible rows.
    pub(crate) fn visible_start_handle(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.visible_start_idx)
    }

    #[allow(dead_code)]
    pub fn is_open(&self) -> bool {
        self.is_open
    }

    pub(super) fn set_open_state(&mut self, open: bool) {
        self.is_open = open;
        self.is_open_flag.store(open, Ordering::Release);
    }

    pub(super) fn resolved_monitor(&self, runtime: &ShellRuntime) -> MonitorMetrics {
        self.target_monitor
            .unwrap_or_else(|| runtime.current_dock_monitor_metrics())
    }

    /// Toggles Apps Launcher open or closed on `monitor` (defaults to primary display).
    #[allow(dead_code)]
    pub fn toggle(
        &mut self,
        monitor: Option<MonitorMetrics>,
        runtime: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
    ) {
        if self.is_open {
            self.close(runtime);
        } else {
            self.open(monitor, runtime, popovers);
        }
    }

    /// Toggles fullscreen Launchpad directly inside the `"apps_launcher"` host turn, mutating
    /// `state` in place so state population, hidden HWND positioning, and `Request::Open` land in one turn.
    pub fn toggle_with_state(
        &mut self,
        state: &mut AppsLauncherState,
        monitor: Option<MonitorMetrics>,
        runtime: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
    ) {
        self.toggle_surface_with_state(state, monitor, runtime, popovers, true);
    }

    /// Toggles the floating Nano Start Menu directly inside the `"apps_launcher"` host turn.
    pub fn toggle_start_menu_with_state(
        &mut self,
        state: &mut AppsLauncherState,
        monitor: Option<MonitorMetrics>,
        runtime: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
    ) {
        self.toggle_surface_with_state(state, monitor, runtime, popovers, false);
    }

    fn toggle_surface_with_state(
        &mut self,
        state: &mut AppsLauncherState,
        monitor: Option<MonitorMetrics>,
        runtime: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
        fullscreen: bool,
    ) {
        if self.is_open {
            let same_surface = self.fullscreen == fullscreen;
            if same_surface {
                self.close_with_state(state, runtime);
            } else {
                self.close_immediate_with_state(state, runtime);
                self.open_impl(Some(state), monitor, runtime, popovers, fullscreen);
            }
        } else {
            self.open_impl(Some(state), monitor, runtime, popovers, fullscreen);
        }
    }

    /// Opens fullscreen Launchpad on `monitor`, populating immediately from the in-memory `SpotlightIndexer`
    /// snapshot (zero disk scan) and spawning a bounded background icon hydration batch.
    pub fn open(
        &mut self,
        monitor: Option<MonitorMetrics>,
        runtime: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
    ) {
        self.open_impl(None, monitor, runtime, popovers, true);
    }

    /// Opens the floating Nano Start Menu on `monitor`.
    #[allow(dead_code)]
    pub fn open_start_menu(
        &mut self,
        monitor: Option<MonitorMetrics>,
        runtime: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
    ) {
        self.open_impl(None, monitor, runtime, popovers, false);
    }

    fn load_open_preferences(
        &mut self,
        runtime: &ShellRuntime,
    ) -> (shell_win32::dock_store::Preferences, GlobalSurfaceStyle) {
        let store = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let settings = store.settings();
        let p = settings.preferences.clone();
        let style = GlobalSurfaceStyle::from_flags(
            p.frosted,
            settings.glass_style == GlassStyle::Tinted,
            p.effective_dock_blur(),
        );
        self.surface_style = style;
        self.fullscreen_blur_percent = p.blur;
        self.allow_screenshots = settings.dock_allow_screenshots;
        (p, style)
    }

    fn collect_open_catalog(&self, runtime: &Arc<ShellRuntime>) -> (Vec<shell_win32::SpotlightEntry>, bool) {
        runtime.ensure_uwp_discovery_started();
        runtime
            .spotlight_indexer
            .as_ref()
            .map(|idx| {
                idx.ensure_scan_started();
                let ready_before_snapshot = idx.is_ready();
                let raw_snap = idx.list_launcher_apps_snapshot();
                let waiting = if self.fullscreen {
                    !ready_before_snapshot || !runtime.uwp_discovery_complete()
                } else {
                    raw_snap.is_empty() && !idx.is_ready()
                };
                let merged = runtime.merged_launcher_catalog(raw_snap);
                (merged, waiting)
            })
            .unwrap_or_else(|| (runtime.merged_launcher_catalog(Vec::new()), self.fullscreen))
    }

    fn open_impl(
        &mut self,
        state_opt: Option<&mut AppsLauncherState>,
        monitor: Option<MonitorMetrics>,
        runtime: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
        want_fullscreen: bool,
    ) {
        let _stage = enter_ui_stage(UiStage::SpotlightToggle);
        if self.hwnd == 0 && !self.release_on_close {
            return;
        }
        let open_started = Instant::now();
        let was_closing_same_surface = self.closing_anim && self.fullscreen == want_fullscreen;
        self.closing_anim = false;
        if let Ok(mut pop) = popovers.lock() {
            pop.close(runtime);
        }

        let (preferences, surface_style) = self.load_open_preferences(runtime);
        let icon_tiles = runtime.icon_tiles_enabled();
        let _ = runtime
            .icon_store
            .set_launcher_tile_style(icon_tiles, preferences.dark_tiles);
        self.sync_session_icon_epoch(runtime);
        let classic = want_fullscreen.then(|| classic::Config::for_launchpad(runtime));
        self.classic_config = classic.clone();
        self.fullscreen = want_fullscreen;
        self.target_monitor = if self.fullscreen && !runtime.is_headless {
            Some(classic::cursor_monitor())
        } else {
            monitor
        };
        self.last_query.clear();
        self.last_category = AppsLauncherCategory::All;
        self.visible_start_idx.store(0, Ordering::Release);

        let (mut catalog, waiting_for_initial_scan) = self.collect_open_catalog(runtime);
        let (layout_path, per_page, layout_doc) =
            classic::load_layout_and_merge_catalog(runtime, &mut catalog);
        self.catalog = catalog.clone();
        self.last_ranked_entries = catalog.clone();
        let expected_gen = self.query_gen.fetch_add(1, Ordering::AcqRel).wrapping_add(1);

        let pinned_ids = runtime.pinned_app_id_set();
        let (recents, recent_ui_items, mut misses) = if self.fullscreen {
            (Vec::new(), Vec::new(), Vec::new())
        } else {
            super::catalog::collect_start_recents(
                &preferences.start_menu_pinned_ids, &catalog, &pinned_ids, runtime, &self.session_icons,
            )
        };
        let recent_miss_ids: HashSet<String> = misses.iter().map(|m| m.app_id.clone()).collect();
        let (all_ui_items, grid_misses) = build_apps_launcher_items_cached_only(
            &catalog,
            &pinned_ids,
            runtime,
            &self.session_icons,
        );
        misses.extend(
            grid_misses
                .into_iter()
                .filter(|m| !recent_miss_ids.contains(&m.app_id)),
        );

        let locale = runtime.locale();
        let cfg = runtime.current_motion_config();
        let rm = runtime.effective_reduce_motion();
        let rt_flag = runtime.effective_reduce_transparency();
        let is_headless = runtime.is_headless;
        let dark = runtime.effective_dark_theme();
        self.reduce_transparency = rt_flag;
        let shadow_margin = if self.release_on_close && !self.fullscreen {
            POPOVER_SHADOW_MARGIN_DIP
        } else {
            0.0
        };
        let (built_tiles, edit_handler, final_layout) = classic::prepare_tiles_and_handler(
            layout_path,
            per_page,
            layout_doc,
            &catalog,
            &all_ui_items,
            locale,
            !waiting_for_initial_scan,
        );
        remap_misses_to_tile_order(&mut misses, &built_tiles);
        let priority_ids = ordered_priority_app_ids(&built_tiles, &recents);
        self.warm_priority_ids = priority_ids.clone();
        let sort_mode = classic::map_store_sort(final_layout.sort_mode());
        let scroll_mode = final_layout.scroll_mode();
        let (classic_state, floating_layout) = match classic.clone() {
            Some(c_cfg) => (
                Some(shell_ui::apps_launcher_classic::ClassicState::new(
                    c_cfg.columns,
                    c_cfg.rows,
                    built_tiles,
                    Some(edit_handler),
                )),
                None,
            ),
            None => (None, Some((built_tiles, edit_handler))),
        };
        let is_classic = classic_state.is_some();
        let (user_name, user_avatar) =
            super::window::load_start_menu_user_profile(is_classic, is_headless);
        let apply_state = move |state: &mut AppsLauncherState| {
            state.hide_labels = preferences.hide_labels;
            state.icon_tiles = icon_tiles;
            state.search_bottom = preferences.search_position == 1;
            state.allow_folders = preferences.folders;
            state.vertical_pages = preferences.paging == 1;
            state.show_shortcut = preferences.shortcut;
            if !user_name.is_empty() {
                state.user_name = user_name;
            }
            state.set_locale(locale);
            if !is_headless {
                state.dark = dark;
                state.user_avatar = user_avatar;
            }
            state.set_motion_config(cfg);
            state.set_reduce_motion(rm);
            state.set_reduce_transparency(rt_flag);
            state.set_surface_style(surface_style);
            state.set_shadow_margin_dip(shadow_margin);
            if was_closing_same_surface {
                state.resume_open_from_closing();
            } else {
                state.reset_for_open();
                if is_classic {
                    state.arm_classic_fast_enter();
                }
            }
            state.sort_mode = sort_mode;
            state.scroll_mode = scroll_mode;
            state.view_mode = shell_ui::StartMenuViewMode::from_pref(preferences.start_menu_view_mode);
            state.classic = classic_state;
            if let Some((tiles, edit)) = floating_layout {
                state.set_floating_layout(tiles, Some(edit));
            }
            state.set_all_apps(all_ui_items);
            state.set_recent_apps(recent_ui_items);
        };
        if let Some(state) = state_opt {
            apply_state(state);
        } else {
            runtime.update_apps_launcher(apply_state);
        }

        if was_closing_same_surface && self.hwnd != 0 {
            self.set_open_state(true);
            self.pending_reveal_focus = true;
            runtime.wake_apps_launcher_window();
        } else {
            self.show_or_request_open(runtime);
        }
        self.arm_outside_click_dismiss_guard(runtime);
        runtime.set_apps_launcher_open(true);
        runtime.icon_store.prioritize_launcher_icon_lru(&priority_ids);
        if waiting_for_initial_scan {
            self.spawn_icon_hydrator(misses, expected_gen, runtime);
            self.spawn_deferred_catalog_ready_hydrator(expected_gen, runtime, classic);
        } else {
            self.spawn_icon_hydrator(misses, expected_gen, runtime);
        }
        begin_open_latency_trace(open_started);
    }

    /// Refreshes displayed locale when `UiLocale` switches globally.
    #[allow(dead_code)]
    pub fn refresh_locale(&mut self, locale: UiLocale, runtime: &Arc<ShellRuntime>) {
        if !self.is_open {
            runtime.update_apps_launcher(move |state| {
                state.set_locale(locale);
            });
            return;
        }
        let query = self.last_query.clone();
        let cat = self.last_category;
        self.apply_query_or_category(&query, cat, runtime);
        runtime.update_apps_launcher(move |state| {
            state.set_locale(locale);
        });
    }

    fn apply_query_or_category_inner(
        &mut self,
        query: &str,
        category: AppsLauncherCategory,
        runtime: &Arc<ShellRuntime>,
    ) -> Vec<AppsLauncherItem> {
        self.last_query = query.to_string();
        self.last_category = category;
        self.visible_start_idx.store(0, Ordering::Release);
        let expected_gen = self.query_gen.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
        let is_zh = runtime.is_zh();
        let ranked = filter_apps_for_launcher(runtime, &self.catalog, query, category, is_zh);
        self.last_ranked_entries = ranked.clone();
        if query.trim().is_empty() && category == AppsLauncherCategory::All && !ranked.is_empty() {
            self.catalog = ranked.clone();
        }
        let pinned_ids = runtime.pinned_app_id_set();
        let (ui_items, misses) = build_apps_launcher_items_cached_only(
            &ranked,
            &pinned_ids,
            runtime,
            &self.session_icons,
        );
        self.spawn_icon_hydrator(misses, expected_gen, runtime);
        ui_items
    }

    /// Synchronous query/category filter used inline inside `on_query_or_category_change_sync` so
    /// typing + immediate `Enter` always sees the newly filtered list and `last_ranked_entries`.
    pub fn apply_query_or_category_sync(
        &mut self,
        query: &str,
        category: AppsLauncherCategory,
        runtime: &Arc<ShellRuntime>,
    ) -> Vec<AppsLauncherItem> {
        self.apply_query_or_category_inner(query, category, runtime)
    }

    /// Updates filtered grid results using `SpotlightIndexer::search_apps_localized` (passing
    /// `AppCategory::All` whenever `!query.trim().is_empty()` per Batch 3 spec).
    pub fn apply_query_or_category(
        &mut self,
        query: &str,
        category: AppsLauncherCategory,
        runtime: &Arc<ShellRuntime>,
    ) {
        let ui_items = self.apply_query_or_category_inner(query, category, runtime);
        runtime.update_apps_launcher(move |state| {
            state.set_filtered_apps(ui_items);
        });
    }

    /// Resolves `app_id` across ranked entries, live catalog, recents, UWP discovery, or disk path.
    pub fn resolve_entry_by_id(
        &self,
        app_id: &str,
        runtime: &ShellRuntime,
    ) -> Option<SpotlightEntry> {
        super::actions::resolve_entry_by_id_impl(
            &self.last_ranked_entries,
            &self.catalog,
            app_id,
            runtime,
        )
    }

    /// Launches the selected application, records it in `AppsRecentStore` (atomic write on launch
    /// only, max 6 MRU), and dismisses the Apps Launcher **after** foreground permission handoff
    /// (`AllowSetForegroundWindow` + `ShellExecuteExW` / `ActivateApplication`) completes so
    /// Windows does not return the foreground lock to the previous window before launch.
    pub fn launch_app_by_id(&mut self, app_id: &str, runtime: &Arc<ShellRuntime>) {
        if runtime.open_managed_window(app_id) {
            self.close(runtime);
            return;
        }
        let entry_opt = self.resolve_entry_by_id(app_id, runtime);
        let Some(entry) = entry_opt else {
            self.close(runtime);
            let msg = format!("AppsLauncher launch_app_by_id unresolved app_id='{app_id}'");
            log_warn(&msg);
            eprintln!("[shell-app] {msg}");
            return;
        };
        if runtime.open_managed_window(&entry.id) {
            self.close(runtime);
            return;
        }
        let resolved_aumid =
            resolve_uwp_aumid(entry.aumid.as_deref(), entry.launch_path.as_deref());
        let effective_launch_path = entry
            .launch_path
            .clone()
            .filter(|p| {
                crate::state::is_virtual_uwp_launch_path(p)
                    || !p.is_absolute()
                    || p.exists()
            })
            .or_else(|| {
                resolved_aumid
                    .as_ref()
                    .map(|a| PathBuf::from(format!(r"shell:AppsFolder\{a}")))
            })
            .or_else(|| {
                entry.icon_path.clone().filter(|p| {
                    p.exists()
                        && p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                })
            })
            .or_else(|| entry.launch_path.clone());
        let Some(launch_path) = effective_launch_path else {
            self.close(runtime);
            let msg = format!(
                "AppsLauncher launch_app_by_id missing launch_path/aumid app_id='{app_id}'"
            );
            log_warn(&msg);
            eprintln!("[shell-app] {msg}");
            return;
        };
        runtime.record_apps_launcher_launch(AppsRecentRecord {
            id: entry.id.clone(),
            title: entry.title.clone(),
            launch_path: Some(launch_path.clone()),
            icon_path: entry.icon_path.clone(),
            aumid: resolved_aumid.clone().or_else(|| entry.aumid.clone()),
        });
        classic::record_app_launch_timestamp(runtime, &entry.id);
        let shift_held = unsafe { GetAsyncKeyState(i32::from(VK_SHIFT.0)) < 0 };
        let exe_path = if launch_path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
        {
            Some(launch_path.clone())
        } else {
            None
        };
        let target = crate::os_services::AppTargetSpec {
            app_id: entry.id.clone(),
            title: entry.title.clone(),
            exe_path,
            launch_path: Some(launch_path),
            aumid: resolved_aumid,
            ..Default::default()
        };

        // Grant foreground activation permission and register the launch transaction BEFORE
        // closing the overlay so Windows' foreground lock stays valid through `ShellExecuteExW` /
        // `ActivateApplication`.
        allow_set_foreground_window_any();
        let tx_id = runtime.begin_launch_transaction(&target);

        let deferred_close: Option<Box<dyn FnOnce() + Send + 'static>> =
            self.self_weak.clone().map(|weak| {
                let rt_close = Arc::clone(runtime);
                let cb: Box<dyn FnOnce() + Send + 'static> = Box::new(move || {
                    let rt_ui = Arc::clone(&rt_close);
                    rt_close.update_apps_launcher(move |state| {
                        if let Some(ctrl_arc) = weak.upgrade()
                            && let Ok(mut ctrl) = ctrl_arc.lock()
                            && ctrl.is_open
                        {
                            ctrl.close_with_state(state, &rt_ui);
                        }
                    });
                });
                cb
            });
        let close_inline_after_dispatch = deferred_close.is_none();

        crate::os_services::activate_or_launch_from_runtime_with_tx(
            "AppsLauncher",
            Arc::clone(runtime),
            target,
            shift_held,
            Some(tx_id),
            None,
            deferred_close,
        );
        if close_inline_after_dispatch {
            self.close(runtime);
        }
    }

    /// Toggles pinning/unpinning `app_id` in `ShellRuntime`'s single-writer `PinStore` and updates
    /// tile pin badges live WITHOUT closing the Apps Launcher window.
    pub fn toggle_pin_app(&self, app_id: &str, should_pin: bool, runtime: &Arc<ShellRuntime>) {
        let catalog_snapshot = if self.catalog.is_empty() {
            runtime
                .spotlight_indexer
                .as_ref()
                .map(|idx| runtime.merged_launcher_catalog(idx.list_launcher_apps_snapshot()))
                .unwrap_or_else(|| runtime.merged_launcher_catalog(Vec::new()))
        } else {
            self.catalog.clone()
        };
        let entry_opt = catalog_snapshot.iter().find(|e| e.id == app_id).cloned();
        if should_pin {
            if let Some(entry) = entry_opt
                && let Some(launch_path) = entry.launch_path.clone().or_else(|| {
                    entry
                        .aumid
                        .as_ref()
                        .map(|a| PathBuf::from(format!(r"shell:AppsFolder\{a}")))
                })
            {
                let exe_path = if launch_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                {
                    Some(launch_path.clone())
                } else {
                    entry.icon_path.clone().filter(|p| {
                        p.extension()
                            .and_then(|e| e.to_str())
                            .is_some_and(|e| e.eq_ignore_ascii_case("exe"))
                    })
                };
                let pin = PinnedShortcut {
                    app_id: entry.id.clone(),
                    title: entry.title.clone(),
                    exe_path,
                    launch_path,
                    profile_directory: None,
                };
                runtime.pin_app_from_apps_launcher(pin);
            }
        } else {
            let launch_path = entry_opt.as_ref().and_then(|e| e.launch_path.as_deref());
            runtime.unpin_app_from_apps_launcher(app_id, launch_path);
        }
        let normalized_pins = runtime.pinned_app_id_set();
        let recents = runtime.apps_recent_records();
        let matched_ids =
            resolve_pinned_launcher_item_ids(&catalog_snapshot, &recents, &normalized_pins);
        runtime.update_apps_launcher(move |state| {
            state.set_pinned_app_ids(&matched_ids);
        });
    }

    fn spawn_deferred_catalog_ready_hydrator(
        &self,
        expected_gen: u64,
        runtime: &Arc<ShellRuntime>,
        classic: Option<classic::Config>,
    ) {
        let Some(indexer) = runtime.spotlight_indexer.clone() else {
            return;
        };
        let gen_ref = Arc::clone(&self.query_gen);
        let open_ref = Arc::clone(&self.is_open_flag);
        let vis_ref = Arc::clone(&self.visible_start_idx);
        let self_weak = self.self_weak.clone();
        let rt = Arc::clone(runtime);
        let session = Arc::clone(&self.session_icons);

        let _ = thread::Builder::new()
            .name("shell-apps-launcher-catalog-wait".into())
            .spawn(move || {
                let deadline = Instant::now() + Duration::from_secs(5);
                while (!indexer.is_ready() || (classic.is_some() && !rt.uwp_discovery_complete()))
                    && Instant::now() < deadline
                {
                    if gen_ref.load(Ordering::Acquire) != expected_gen
                        || !open_ref.load(Ordering::Acquire)
                    {
                        return;
                    }
                    thread::sleep(Duration::from_millis(25));
                }
                if gen_ref.load(Ordering::Acquire) != expected_gen
                    || !open_ref.load(Ordering::Acquire)
                {
                    return;
                }
                let complete = indexer.is_ready() && rt.uwp_discovery_complete();
                let mut catalog = rt.merged_launcher_catalog(indexer.list_launcher_apps_snapshot());
                let (layout_path, per_page, layout_doc) =
                    classic::load_layout_and_merge_catalog(&rt, &mut catalog);
                if catalog.is_empty() {
                    return;
                }
                if let Some(ctrl_arc) = self_weak.as_ref().and_then(Weak::upgrade)
                    && let Ok(mut ctrl) = ctrl_arc.lock()
                {
                    if ctrl.query_gen.load(Ordering::Acquire) != expected_gen || !ctrl.is_open {
                        return;
                    }
                    ctrl.catalog = catalog.clone();
                    ctrl.last_ranked_entries = catalog.clone();
                }
                let pinned_ids = rt.pinned_app_id_set();
                let recents = rt.apps_recent_records();
                let (recent_ui_items, mut misses) = build_recent_launcher_items_cached_only(
                    &recents,
                    &catalog,
                    &pinned_ids,
                    &rt,
                    &session,
                );
                let recent_miss_ids: HashSet<String> =
                    misses.iter().map(|m| m.app_id.clone()).collect();
                let (all_ui_items, grid_misses) =
                    build_apps_launcher_items_cached_only(&catalog, &pinned_ids, &rt, &session);
                misses.extend(
                    grid_misses
                        .into_iter()
                        .filter(|m| !recent_miss_ids.contains(&m.app_id)),
                );
                let locale = rt.locale();
                let (built_tiles, edit_handler, final_layout) = classic::prepare_tiles_and_handler(
                    layout_path,
                    per_page,
                    layout_doc,
                    &catalog,
                    &all_ui_items,
                    locale,
                    complete,
                );
                remap_misses_to_tile_order(&mut misses, &built_tiles);
                let priority_ids = ordered_priority_app_ids(&built_tiles, &recents);
                rt.icon_store.prioritize_launcher_icon_lru(&priority_ids);
                let sort_mode = classic::map_store_sort(final_layout.sort_mode());
                let generation = Arc::clone(&gen_ref);
                let want_classic = classic.is_some();
                let latest = Arc::clone(&rt);
                rt.update_apps_launcher(move |state| {
                    if !state.is_open || generation.load(Ordering::Acquire) != expected_gen {
                        return;
                    }
                    state.sort_mode = sort_mode;
                    if want_classic {
                        let cfg = classic::Config::for_launchpad(&latest);
                        state.classic = Some(shell_ui::apps_launcher_classic::ClassicState::new(
                            cfg.columns,
                            cfg.rows,
                            built_tiles,
                            Some(edit_handler),
                        ));
                    } else {
                        state.classic = None;
                        state.set_floating_layout(built_tiles, Some(edit_handler));
                    }
                    state.set_all_apps(all_ui_items);
                    state.set_recent_apps(recent_ui_items);
                });
                let (uwp_misses, sta_misses) = partition_launcher_misses(misses);
                if !uwp_misses.is_empty() {
                    let g_mta = Arc::clone(&gen_ref);
                    let o_mta = Arc::clone(&open_ref);
                    let v_mta = Arc::clone(&vis_ref);
                    let rt_mta = Arc::clone(&rt);
                    let s_mta = Arc::clone(&session);
                    crate::os_services::thread_pool::submit_mta(move || {
                        hydrate_uwp_launcher_misses_on_mta(
                            uwp_misses,
                            expected_gen,
                            &g_mta,
                            &o_mta,
                            &v_mta,
                            &rt_mta,
                            &s_mta,
                        );
                    });
                }
                hydrate_launcher_misses_on_sta(
                    sta_misses,
                    expected_gen,
                    &gen_ref,
                    &open_ref,
                    &vis_ref,
                    &rt,
                    &session,
                );
            });
    }

    pub(super) fn spawn_icon_hydrator(
        &self,
        misses: Vec<LauncherIconMiss>,
        expected_gen: u64,
        runtime: &Arc<ShellRuntime>,
    ) {
        if misses.is_empty() {
            return;
        }
        let (uwp_misses, sta_misses) = partition_launcher_misses(misses);

        if !uwp_misses.is_empty() {
            let gen_ref = Arc::clone(&self.query_gen);
            let open_ref = Arc::clone(&self.is_open_flag);
            let vis_ref = Arc::clone(&self.visible_start_idx);
            let rt = Arc::clone(runtime);
            let session = Arc::clone(&self.session_icons);
            crate::os_services::thread_pool::submit_mta(move || {
                hydrate_uwp_launcher_misses_on_mta(
                    uwp_misses,
                    expected_gen,
                    &gen_ref,
                    &open_ref,
                    &vis_ref,
                    &rt,
                    &session,
                );
            });
        }

        if !sta_misses.is_empty() {
            let gen_ref = Arc::clone(&self.query_gen);
            let open_ref = Arc::clone(&self.is_open_flag);
            let vis_ref = Arc::clone(&self.visible_start_idx);
            let rt = Arc::clone(runtime);
            let session = Arc::clone(&self.session_icons);
            let _ = thread::Builder::new()
                .name("shell-apps-launcher-icons".into())
                .spawn(move || {
                    hydrate_launcher_misses_on_sta(
                        sta_misses,
                        expected_gen,
                        &gen_ref,
                        &open_ref,
                        &vis_ref,
                        &rt,
                        &session,
                    );
                });
        }
    }

    pub(super) fn clear_closed_catalog(&mut self) {
        self.catalog.clear();
        self.catalog.shrink_to_fit();
        self.last_ranked_entries.clear();
        self.last_ranked_entries.shrink_to_fit();
        super::start_search::clear_start_search_targets(&mut self.start_search_targets);
        retain_warm_session_icons(
            &self.session_icons,
            &self.warm_priority_ids,
            APPS_LAUNCHER_WARM_GPU_ICONS,
        );
    }

    fn close_immediate_with_state(
        &mut self,
        state: &mut AppsLauncherState,
        runtime: &ShellRuntime,
    ) {
        let _stage = enter_ui_stage(UiStage::SpotlightToggle);
        self.disarm_outside_click_dismiss_guard();
        self.set_open_state(false);
        self.closing_anim = false;
        runtime.set_apps_launcher_open(false);
        self.query_gen.fetch_add(1, Ordering::AcqRel);
        self.pending_open = false;
        self.last_query.clear();
        self.last_category = AppsLauncherCategory::All;
        self.clear_closed_catalog();
        self.hide_and_release_native(runtime);
        clear_closed_launcher_state(state);
    }

    pub fn finish_close_animation(
        &mut self,
        state: &mut AppsLauncherState,
        runtime: &ShellRuntime,
    ) {
        if self.is_open || !self.closing_anim {
            return;
        }
        self.closing_anim = false;
        self.hide_and_release_native(runtime);
        clear_closed_launcher_state(state);
    }

    pub fn close_with_state(&mut self, state: &mut AppsLauncherState, runtime: &ShellRuntime) {
        if runtime.is_headless || self.hwnd == 0 {
            self.close_immediate_with_state(state, runtime);
            return;
        }
        let _stage = enter_ui_stage(UiStage::SpotlightToggle);
        self.disarm_outside_click_dismiss_guard();
        self.set_open_state(false);
        runtime.set_apps_launcher_open(false);
        self.query_gen.fetch_add(1, Ordering::AcqRel);
        self.pending_open = false;
        self.pending_reveal_focus = false;
        if let Some(sub) = self.focus_subclass.as_ref() {
            sub.set_enabled(false);
        }
        self.last_query.clear();
        self.last_category = AppsLauncherCategory::All;
        self.clear_closed_catalog();
        if state.begin_close_animation() {
            self.closing_anim = true;
            runtime.wake_apps_launcher_window();
        } else {
            self.closing_anim = false;
            self.hide_and_release_native(runtime);
            clear_closed_launcher_state(state);
        }
    }

    pub fn close(&mut self, runtime: &ShellRuntime) {
        let _stage = enter_ui_stage(UiStage::SpotlightToggle);
        self.disarm_outside_click_dismiss_guard();
        let was_open = self.is_open || self.pending_open || self.hwnd != 0;
        self.set_open_state(false);
        self.query_gen.fetch_add(1, Ordering::AcqRel);
        self.pending_open = false;
        self.pending_reveal_focus = false;
        if let Some(sub) = self.focus_subclass.as_ref() {
            sub.set_enabled(false);
        }
        self.last_query.clear();
        self.last_category = AppsLauncherCategory::All;
        self.clear_closed_catalog();
        if !was_open {
            return;
        }
        runtime.set_apps_launcher_open(false);
        if runtime.is_headless || self.hwnd == 0 {
            self.closing_anim = false;
            self.hide_and_release_native(runtime);
            runtime.update_apps_launcher(clear_closed_launcher_state);
            return;
        }
        self.closing_anim = true;
        runtime.update_apps_launcher(|state| {
            let _ = state.begin_close_animation();
        });
        runtime.wake_apps_launcher_window();
    }
}
