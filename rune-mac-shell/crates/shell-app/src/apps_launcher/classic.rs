use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

use shell_ui::apps_launcher_classic::{ClassicState, Edit, EditHandler, Tile};
use shell_ui::{AppsLauncherCategory, AppsLauncherItem, GlobalSurfaceStyle, LauncherSortMode, UiLocale};
use shell_win32::dock_store::GlassStyle;
use shell_win32::dock_store::launchpad_layout::{
    FILE_NAME, Item, LauncherSortMode as StoreSortMode, Layout,
};
use shell_win32::{
    MonitorMetrics, SpotlightEntry, SpotlightItemKind, file_added_timestamp_ms, log_warn,
};

use super::controller::AppsLauncherController;
use crate::state::ShellRuntime;

static LAYOUT_CACHE: OnceLock<Mutex<Option<(u64, PathBuf, Layout)>>> = OnceLock::new();

fn layout_cache() -> &'static Mutex<Option<(u64, PathBuf, Layout)>> {
    LAYOUT_CACHE.get_or_init(|| Mutex::new(None))
}

/// Loads `launchpad_layout.json` from the in-memory cache (0 disk I/O on warm opens), falling back
/// to a one-time disk read on cache miss or epoch bump.
pub(super) fn load_cached_layout(path: &Path) -> Layout {
    let epoch = crate::state::launchpad_layout_cache_epoch();
    if let Some((cached_epoch, cached_path, cached)) = layout_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        && *cached_epoch == epoch
        && cached_path == path
    {
        return cached.clone();
    }
    let loaded = Layout::load(path).unwrap_or_else(|err| {
        log_warn(format!("Load {FILE_NAME}: {err}"));
        Layout::default()
    });
    store_cached_layout(path, loaded.clone());
    loaded
}

pub(super) fn store_cached_layout(path: &Path, layout: Layout) {
    let epoch = crate::state::launchpad_layout_cache_epoch();
    *layout_cache().lock().unwrap_or_else(|e| e.into_inner()) =
        Some((epoch, path.to_path_buf(), layout));
}

/// Invalidates the cached `launchpad_layout.json` snapshot after external/custom-app writes.
#[allow(dead_code)]
pub(crate) fn invalidate_layout_cache() {
    crate::state::bump_launchpad_layout_cache_epoch();
    *layout_cache().lock().unwrap_or_else(|e| e.into_inner()) = None;
}

/// Pre-loads `launchpad_layout.json` into RAM on a background thread after Frame 0 so the very
/// first Launchpad open performs zero synchronous disk reads.
pub(crate) fn prewarm_layout_cache(runtime: &ShellRuntime) {
    let (path, _, _, _) = layout_path_and_per_page(runtime);
    let _ = load_cached_layout(&path);
}

/// Triggers deferred UWP discovery, Launchpad layout cache warmup, and Page 1 disk-cache
/// (`RNICON01`) icon prewarm so the very first Launchpad open is instant, WITHOUT eagerly
/// spawning a hidden fullscreen DX12 window (the Launchpad window is created lazily on open).
#[allow(dead_code)]
pub(crate) fn spawn_deferred_prewarm(
    runtime: &Arc<ShellRuntime>,
    prewarm_hwnd: bool,
    sleep: impl Fn(std::time::Duration) -> bool + Send + 'static,
    initial_delay: std::time::Duration,
) {
    let rt = Arc::clone(runtime);
    let _ = thread::Builder::new()
        .name("shell-launchpad-prewarm".into())
        .spawn(move || {
            if !sleep(initial_delay) {
                return;
            }
            rt.ensure_uwp_discovery_started();
            prewarm_layout_cache(&rt);
            // Wait briefly for the background Spotlight scan + UWP catalog to settle, then
            // pre-warm Page 1 icons from the `RNICON01` disk cache into RAM (zero COM/WinRT).
            for _ in 0..40 {
                let idx_ready = rt
                    .spotlight_indexer
                    .as_ref()
                    .is_none_or(|idx| idx.is_ready());
                if idx_ready && rt.uwp_discovery_complete() {
                    break;
                }
                if !sleep(std::time::Duration::from_millis(100)) {
                    return;
                }
            }
            prewarm_first_page_icons_from_disk(&rt);
            if prewarm_hwnd {
                // Lazily create and settle the compact hidden Floating Start Menu HWND at 0 FPS
                // once startup is idle so even the very first `Win` press reveals in ~1 frame.
                rt.prewarm_apps_launcher_window();
            }
        });
}

fn prewarm_first_page_icons_from_disk(runtime: &ShellRuntime) {
    let raw_snap = runtime
        .spotlight_indexer
        .as_ref()
        .map(|idx| idx.list_launcher_apps_snapshot())
        .unwrap_or_default();
    let mut catalog = runtime.merged_launcher_catalog(raw_snap);
    let (_, _, layout_doc) = load_layout_and_merge_catalog(runtime, &mut catalog);
    if catalog.is_empty() {
        return;
    }
    let by_id: HashMap<&str, &SpotlightEntry> =
        catalog.iter().map(|e| (e.id.as_str(), e)).collect();
    let mut seen: HashSet<&str> = HashSet::with_capacity(64);
    let mut ordered: Vec<&SpotlightEntry> = Vec::with_capacity(64);
    // Prioritize Page 1 layout entries (including folder preview members), then fall back to catalog order.
    for item in layout_doc.items().iter().take(48) {
        match item {
            Item::App(id) => {
                if seen.insert(id.as_str())
                    && let Some(&entry) = by_id.get(id.as_str())
                {
                    ordered.push(entry);
                }
            }
            Item::Folder { apps, .. } => {
                for id in apps.iter().take(9) {
                    if seen.insert(id.as_str())
                        && let Some(&entry) = by_id.get(id.as_str())
                    {
                        ordered.push(entry);
                    }
                }
            }
        }
    }
    if ordered.len() < 48 {
        for entry in &catalog {
            if ordered.len() >= 48 {
                break;
            }
            if seen.insert(entry.id.as_str()) {
                ordered.push(entry);
            }
        }
    }
    for entry in ordered {
        let aumid = crate::state::resolve_uwp_aumid(
            entry.aumid.as_deref(),
            entry.launch_path.as_deref(),
        );
        let _ = runtime.icon_store.try_warm_launcher_icon_from_disk(
            &entry.id,
            entry.icon_path.as_deref(),
            entry.launch_path.as_deref(),
            aumid.as_deref(),
        );
    }
}

/// Updates the in-memory layout cache immediately and persists `launchpad_layout.json` on a
/// background thread so the UI thread never stalls on atomic disk writes.
pub(super) fn save_layout_async(path: PathBuf, per_page: usize, layout: Layout) {
    store_cached_layout(&path, layout.clone());
    let _ = thread::Builder::new()
        .name("shell-launchpad-layout-save".into())
        .spawn(move || {
            if let Err(err) = layout.save(&path, per_page) {
                log_warn(format!("Save {FILE_NAME}: {err}"));
            }
        });
}

fn spawn_backfill_added_timestamps(
    path: PathBuf,
    per_page: usize,
    missing: Vec<(String, PathBuf)>,
) {
    if missing.is_empty() {
        return;
    }
    let _ = thread::Builder::new()
        .name("shell-launchpad-ts-backfill".into())
        .spawn(move || {
            let mut updates: Vec<(String, u64)> = Vec::new();
            for (id, launch_path) in missing {
                let ts = file_added_timestamp_ms(&launch_path);
                if ts > 0 {
                    updates.push((id, ts));
                }
            }
            if updates.is_empty() {
                return;
            }
            let mut layout = load_cached_layout(&path);
            let mut changed = false;
            for (id, ts) in updates {
                let prev = layout.added_at_ms(&id);
                if prev == 0 || ts < prev {
                    layout.ensure_added_timestamp(&id, ts);
                    changed = true;
                }
            }
            if changed {
                store_cached_layout(&path, layout.clone());
                if let Err(err) = layout.save(&path, per_page) {
                    log_warn(format!("Backfill {FILE_NAME}: {err}"));
                }
            }
        });
}

pub(super) fn utilities_folder_name(locale: UiLocale) -> &'static str {
    match locale {
        UiLocale::ZhCn => "系统工具",
        UiLocale::ZhTw | UiLocale::ZhHk => "系統工具",
        UiLocale::EnUs => "System Tools",
    }
}

pub(super) fn collect_utilities_and_tools_ids(catalog: &[SpotlightEntry]) -> HashSet<&str> {
    catalog
        .iter()
        .filter(|e| shell_win32::is_windows_utility_or_system_tool(e))
        .map(|e| e.id.as_str())
        .collect()
}

pub(super) fn map_store_sort(mode: StoreSortMode) -> LauncherSortMode {
    match mode {
        StoreSortMode::Manual => LauncherSortMode::Manual,
        StoreSortMode::Name => LauncherSortMode::Name,
        StoreSortMode::DateAdded => LauncherSortMode::DateAdded,
        StoreSortMode::RecentlyUsed => LauncherSortMode::RecentlyUsed,
    }
}

pub(super) fn layout_path_and_per_page(runtime: &ShellRuntime) -> (PathBuf, u32, u32, usize) {
    let store = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let settings = store.settings();
    let cols = settings.launcher_columns.clamp(4, 10);
    let rows = settings.launcher_rows.clamp(3, 8);
    (
        store.path().with_file_name(FILE_NAME),
        cols,
        rows,
        (cols * rows) as usize,
    )
}

pub(super) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis().min(u64::MAX as u128) as u64)
        .unwrap_or(0)
}

/// Loads `launchpad_layout.json`, merges custom user-added applications into `catalog`,
/// excludes user-removed `hidden_ids`, applies custom rename overrides, and hydrates
/// file-creation & recent-launch timestamps.
pub(super) fn load_layout_and_merge_catalog(
    runtime: &ShellRuntime,
    catalog: &mut Vec<SpotlightEntry>,
) -> (PathBuf, usize, Layout) {
    let (path, _, _, per_page) = layout_path_and_per_page(runtime);
    let mut layout = load_cached_layout(&path);
    let mut existing_ids: HashSet<String> = catalog.iter().map(|e| e.id.clone()).collect();
    let mut existing_paths: HashSet<String> = catalog
        .iter()
        .filter_map(|e| e.launch_path.as_ref())
        .map(|p| p.to_string_lossy().trim().to_ascii_lowercase())
        .collect();
    for custom in layout.custom_apps() {
        let norm_path = custom
            .launch_path
            .to_string_lossy()
            .trim()
            .to_ascii_lowercase();
        if existing_ids.contains(&custom.id) || existing_paths.contains(&norm_path) {
            continue;
        }
        existing_ids.insert(custom.id.clone());
        existing_paths.insert(norm_path);
        let category = shell_win32::classify_app_category(
            Some(&custom.launch_path),
            &custom.title,
            custom.icon_path.as_deref(),
        );
        catalog.push(SpotlightEntry {
            id: custom.id.clone(),
            title: custom.title.clone(),
            subtitle: custom
                .launch_path
                .parent()
                .map(|p| p.display().to_string())
                .unwrap_or_default(),
            kind: SpotlightItemKind::Application,
            category,
            launch_path: Some(custom.launch_path.clone()),
            hwnd: None,
            command_id: None,
            icon_path: custom.icon_path.clone().or_else(|| Some(custom.launch_path.clone())),
            aumid: None,
        });
    }
    let hidden = layout.hidden_ids().clone();
    catalog.retain(|entry| !hidden.contains(&entry.id));

    let fallback_now = now_epoch_ms();
    let mut missing_ts: Vec<(String, PathBuf)> = Vec::new();
    for entry in catalog.iter_mut() {
        if let Some(custom_name) = layout.custom_name(&entry.id) {
            entry.title = custom_name.to_owned();
        }
        if layout.added_at_ms(&entry.id) == 0 {
            layout.ensure_added_timestamp(&entry.id, fallback_now);
            if let Some(launch_path) = entry.launch_path.as_ref() {
                missing_ts.push((entry.id.clone(), launch_path.clone()));
            }
        }
    }
    if !missing_ts.is_empty() && !runtime.is_headless {
        spawn_backfill_added_timestamps(path.clone(), per_page, missing_ts);
    }
    // Seed last-used timestamps from recent launch history if not yet recorded.
    let recents = runtime.apps_recent_records();
    for (idx, rec) in recents.iter().enumerate() {
        if layout.last_used_at_ms(&rec.id) == 0 {
            let synthetic = fallback_now.saturating_sub((idx as u64 + 1) * 1000);
            layout.record_last_used(&rec.id, synthetic);
        }
    }
    (path, per_page, layout)
}

fn ordered_initial_ids<'a>(apps: &'a [AppsLauncherItem], util_ids: &HashSet<&str>) -> Vec<&'a str> {
    let mut pinned = Vec::new();
    let mut others = Vec::new();
    let mut utils = Vec::new();
    for app in apps {
        let id = app.id.as_str();
        if util_ids.contains(id) {
            utils.push(id);
        } else if app.is_pinned {
            pinned.push(id);
        } else {
            others.push(id);
        }
    }
    pinned.extend(others);
    pinned.extend(utils);
    pinned
}

pub(super) fn prepare_tiles_and_handler(
    path: PathBuf,
    per_page: usize,
    mut layout: Layout,
    catalog: &[SpotlightEntry],
    apps: &[AppsLauncherItem],
    locale: UiLocale,
    complete: bool,
) -> (Vec<Tile>, EditHandler, Layout) {
    let initial = layout.clone();
    let is_first_layout = layout.items().is_empty();
    let prev_known_ids: HashSet<String> = layout
        .items()
        .iter()
        .flat_map(|item| match item {
            Item::App(id) => vec![id.clone()],
            Item::Folder { apps, .. } => apps.clone(),
        })
        .collect();
    if complete {
        let util_ids = collect_utilities_and_tools_ids(catalog);
        if is_first_layout {
            layout.reconcile(ordered_initial_ids(apps, &util_ids));
        } else {
            layout.reconcile(apps.iter().map(|app| app.id.as_str()));
        }
        let folder_label = utilities_folder_name(locale);
        if !layout.utilities_grouped() {
            let _ = layout.group_utilities_and_tools(&util_ids, folder_label);
        } else {
            let newly_added_utils: HashSet<&str> = util_ids
                .iter()
                .copied()
                .filter(|id| !prev_known_ids.contains(*id))
                .collect();
            if !newly_added_utils.is_empty() {
                let _ = layout.group_newly_added_utilities(
                    &newly_added_utils,
                    &util_ids,
                    folder_label,
                );
            }
        }
        if initial != layout {
            save_layout_async(path.clone(), per_page, layout.clone());
        }
    } else if is_first_layout && !apps.is_empty() {
        let util_ids = collect_utilities_and_tools_ids(catalog);
        layout.reconcile(ordered_initial_ids(apps, &util_ids));
        let _ = layout.group_utilities_and_tools(&util_ids, utilities_folder_name(locale));
    }
    let built_tiles = tiles(&layout);
    let edit = edit_handler(layout.clone(), path, per_page);
    (built_tiles, edit, layout)
}

pub(super) fn wire_refresh(
    runtime: &Arc<ShellRuntime>,
    controller: &Arc<Mutex<AppsLauncherController>>,
) {
    let weak_runtime = Arc::downgrade(runtime);
    let weak_controller = Arc::downgrade(controller);
    runtime.set_apps_launcher_refresh(Arc::new(move || {
        let (Some(rt), Some(ctrl)) = (weak_runtime.upgrade(), weak_controller.upgrade()) else {
            return;
        };
        let ui = Arc::clone(&rt);
        rt.menubar_handle.update(move |_, _| {
            let mut ctrl = ctrl.lock().unwrap_or_else(|e| e.into_inner());
            if !ctrl.is_open {
                return;
            }
            let (prefs, surface_style, icon_tiles) = {
                let store = ui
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
                (p, style, settings.icon_tiles)
            };
            ctrl.surface_style = surface_style;
            ctrl.fullscreen_blur_percent = prefs.blur;
            let _ = ui
                .icon_store
                .set_launcher_tile_style(icon_tiles, prefs.dark_tiles);
            ctrl.sync_session_icon_epoch(&ui);
            ui.update_apps_launcher(move |state| {
                state.hide_labels = prefs.hide_labels;
                state.icon_tiles = icon_tiles;
                state.allow_folders = prefs.folders;
                state.vertical_pages = prefs.paging == 1;
                state.show_shortcut = prefs.shortcut;
                state.search_bottom = prefs.search_position == 1;
                state.set_surface_style(surface_style);
            });
            let config = ctrl
                .fullscreen
                .then(|| Config::for_launchpad(&ui));
            ctrl.classic_config = config.clone();
            let switch_mode = false;
            let complete = ui.spotlight_indexer.as_ref().is_some_and(|i| i.is_ready())
                && ui.uwp_discovery_complete();
            let margin = if ctrl.release_on_close && !ctrl.fullscreen {
                shell_ui::POPOVER_SHADOW_MARGIN_DIP
            } else {
                0.0
            };
            let locale = ui.locale();
            let mut catalog = ui.merged_launcher_catalog(
                ui.spotlight_indexer
                    .as_ref()
                    .map(|idx| idx.list_launcher_apps_snapshot())
                    .unwrap_or_default(),
            );
            let (layout_path, per_page, layout) = load_layout_and_merge_catalog(&ui, &mut catalog);
            ctrl.catalog = catalog.clone();
            ctrl.last_ranked_entries = catalog.clone();
            let pinned_ids = ui.pinned_app_id_set();
            let (all_ui_items, mut misses) = super::catalog::build_apps_launcher_items_cached_only(
                &catalog,
                &pinned_ids,
                &ui,
                &ctrl.session_icons,
            );
            let (built_tiles, edit, final_layout) = prepare_tiles_and_handler(
                layout_path,
                per_page,
                layout,
                &catalog,
                &all_ui_items,
                locale,
                complete,
            );
            super::hydration::remap_misses_to_tile_order(&mut misses, &built_tiles);
            let priority_ids = super::hydration::ordered_priority_app_ids(&built_tiles, &[]);
            ui.icon_store.prioritize_launcher_icon_lru(&priority_ids);
            let expected_gen = ctrl
                .query_gen
                .fetch_add(1, std::sync::atomic::Ordering::AcqRel)
                .wrapping_add(1);
            let sort_mode = map_store_sort(final_layout.sort_mode());
            let scroll_mode = final_layout.scroll_mode();
            ui.update_apps_launcher(move |state| {
                if !state.is_open {
                    return;
                }
                state.set_shadow_margin_dip(margin);
                state.sort_mode = sort_mode;
                if switch_mode {
                    state.scroll_mode = scroll_mode;
                    state.selected_index = 0;
                    state.keyboard_nav_active = false;
                    state.dismiss_tile_context_menu();
                    state.query.focused = true;
                    if state.selected_category != AppsLauncherCategory::All {
                        state.set_category(AppsLauncherCategory::All);
                    }
                }
                state.set_all_apps(all_ui_items);
                if let Some(cfg) = config {
                    let mut next = ClassicState::new(cfg.columns, cfg.rows, built_tiles, Some(edit));
                    if let Some(previous) = &state.classic {
                        next.reflow(previous, state.selected_index);
                    }
                    state.classic = Some(next);
                } else {
                    state.classic = None;
                    state.set_floating_layout(built_tiles, Some(edit));
                }
            });
            ctrl.spawn_icon_hydrator(misses, expected_gen, &ui);
            if switch_mode {
                let mon = if ctrl.fullscreen && !ui.is_headless {
                    cursor_monitor()
                } else {
                    ui.current_dock_monitor_metrics()
                };
                ctrl.target_monitor = Some(mon);
                ctrl.show_or_request_open(&ui);
            }
        });
        rt.wake_menubar_surface();
    }));
}

pub(super) fn cursor_monitor() -> MonitorMetrics {
    let info = shell_compositor::get_cursor_monitor_info();
    let bounds = info.monitor_bounds_px;
    MonitorMetrics::from_raw(
        bounds.left,
        bounds.top,
        bounds.right,
        bounds.bottom,
        (info.dpi_scale * 96.0).round() as u32,
    )
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Config {
    pub(super) columns: u32,
    pub(super) rows: u32,
    pub(super) path: PathBuf,
}

impl Config {
    pub(super) fn for_launchpad(runtime: &ShellRuntime) -> Self {
        let store = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let settings = store.settings();
        Self {
            columns: settings.launcher_columns.clamp(4, 10),
            rows: settings.launcher_rows.clamp(3, 8),
            path: store.path().with_file_name(FILE_NAME),
        }
    }
}

pub(super) fn tiles(layout: &Layout) -> Vec<Tile> {
    layout
        .items()
        .iter()
        .map(|item| match item {
            Item::App(id) => Tile::App(id.clone()),
            Item::Folder { name, apps } => Tile::Folder {
                name: name.clone(),
                members: apps.clone(),
            },
        })
        .collect()
}

pub(super) fn edit_handler(layout: Layout, path: PathBuf, per_page: usize) -> EditHandler {
    let state = Arc::new(Mutex::new(layout));
    Arc::new(move |edit| {
        let mut layout = state.lock().unwrap_or_else(|e| e.into_inner());
        let latest = load_cached_layout(&path);
        if !latest.items().is_empty() {
            *layout = latest;
        }
        let changed = match edit {
            Edit::Move { from, to } => layout.move_item(from, to),
            Edit::MoveInFolder { folder, from, to } => layout.move_in_folder(folder, from, to),
            Edit::Merge { from, onto, name } => layout.merge(from, onto, &name),
            Edit::Rename { folder, name } => layout.rename(folder, &name),
            Edit::Extract { folder, member, to } => layout.extract(folder, member, to),
            Edit::RemoveApp { id } => layout.remove_app(&id),
        };
        if !changed {
            return None;
        }
        save_layout_async(path.clone(), per_page, layout.clone());
        Some(tiles(&layout))
    })
}

pub(super) fn record_app_launch_timestamp(runtime: &ShellRuntime, app_id: &str) {
    let (path, _, _, per_page) = layout_path_and_per_page(runtime);
    let mut layout = load_cached_layout(&path);
    layout.record_last_used(app_id, now_epoch_ms());
    save_layout_async(path, per_page, layout);
}

pub(super) fn catalog_titles_map(entries: &[SpotlightEntry]) -> HashMap<String, String> {
    entries
        .iter()
        .map(|e| (e.id.clone(), e.title.clone()))
        .collect()
}
