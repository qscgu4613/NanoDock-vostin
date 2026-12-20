// Apps Launcher catalog filtering, pin matching, session GPU icon cache, and item builders.

use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use shell_ui::{AppsLauncherCategory, AppsLauncherItem, AppsLauncherState, MipmapIconHandle};
use shell_win32::{AppCategory, AppsRecentRecord, SpotlightEntry, filter_and_rank_apps};

use crate::state::ShellRuntime;

use super::hydration::LauncherIconMiss;

/// Per-open-session `app_id -> MipmapIconHandle` map shared by the UI thread and icon hydrators.
/// Handles wrap CPU mips cached in `UiIconStore` (built once on decoder workers), so building
/// 100s of tiles costs O(1) per tile; clearing the map on close drops every handle so the shared
/// optical texture cache releases the launcher's VRAM.
pub(super) type SessionIconHandles = std::sync::Arc<Mutex<HashMap<String, MipmapIconHandle>>>;

/// Maximum number of highest-priority GPU icon handles kept warm across close/reopen so
/// Page 1 tiles hit `SharedOpticalCache` in O(1) without synchronous DX12 texture uploads on Frame 0.
pub(super) const APPS_LAUNCHER_WARM_GPU_ICONS: usize = 96;

/// Returns the session GPU icon handle for `app_id`, wrapping the cached mip payload on first use.
pub(super) fn session_icon_handle(
    session: &Mutex<HashMap<String, MipmapIconHandle>>,
    runtime: &ShellRuntime,
    app_id: &str,
) -> Option<MipmapIconHandle> {
    let mut map = session.lock().unwrap_or_else(|e| e.into_inner());
    session_icon_handle_locked(&mut map, runtime, app_id)
}

fn session_icon_handle_locked(
    map: &mut HashMap<String, MipmapIconHandle>,
    runtime: &ShellRuntime,
    app_id: &str,
) -> Option<MipmapIconHandle> {
    if let Some(handle) = map.get(app_id) {
        return Some(handle.clone());
    }
    let payload = runtime.icon_store.get_cached_launcher_icon_mips(app_id)?;
    let handle = MipmapIconHandle::from_payload(payload);
    map.insert(app_id.to_string(), handle.clone());
    Some(handle)
}

/// Retains up to `max_retain` highest-priority GPU icon handles (Page 1 tiles, folder previews,
/// and recents) while releasing offscreen pages so VRAM stays bounded and reopens stay instant.
pub(super) fn retain_warm_session_icons(
    session: &Mutex<HashMap<String, MipmapIconHandle>>,
    priority_ids: &[String],
    max_retain: usize,
) {
    let mut map = session.lock().unwrap_or_else(|e| e.into_inner());
    if map.len() <= max_retain {
        return;
    }
    let keep: HashSet<&str> = priority_ids
        .iter()
        .take(max_retain)
        .map(String::as_str)
        .collect();
    map.retain(|id, _| keep.contains(id.as_str()));
    map.shrink_to_fit();
}

/// Maps `shell_win32::AppCategory` to `shell_ui::AppsLauncherCategory`.
#[inline]
pub const fn map_win32_category(cat: AppCategory) -> AppsLauncherCategory {
    match cat {
        AppCategory::All => AppsLauncherCategory::All,
        AppCategory::Productivity => AppsLauncherCategory::Productivity,
        AppCategory::Utilities => AppsLauncherCategory::Utilities,
        AppCategory::Developer => AppsLauncherCategory::Developer,
        AppCategory::Media => AppsLauncherCategory::Media,
        AppCategory::Social => AppsLauncherCategory::Social,
        AppCategory::Games => AppsLauncherCategory::Games,
        AppCategory::System => AppsLauncherCategory::System,
    }
}

/// Maps `shell_ui::AppsLauncherCategory` to `shell_win32::AppCategory`.
#[inline]
pub const fn map_ui_category(cat: AppsLauncherCategory) -> AppCategory {
    match cat {
        AppsLauncherCategory::All => AppCategory::All,
        AppsLauncherCategory::Productivity => AppCategory::Productivity,
        AppsLauncherCategory::Utilities => AppCategory::Utilities,
        AppsLauncherCategory::Developer => AppCategory::Developer,
        AppsLauncherCategory::Media => AppCategory::Media,
        AppsLauncherCategory::Social => AppCategory::Social,
        AppsLauncherCategory::Games => AppCategory::Games,
        AppsLauncherCategory::System => AppCategory::System,
    }
}

/// Filters and ranks installed applications for the Apps Launcher honoring the Batch 3 spec:
/// whenever `query` is non-empty (`!query.trim().is_empty()`), passes `AppCategory::All` so search
/// queries override any active category filter chip across all installed apps with zero disk I/O.
pub fn filter_apps_for_launcher(
    runtime: &ShellRuntime,
    fallback_catalog: &[SpotlightEntry],
    query: &str,
    category: AppsLauncherCategory,
    is_zh: bool,
) -> Vec<SpotlightEntry> {
    let effective_cat = if !query.trim().is_empty() {
        AppCategory::All
    } else {
        map_ui_category(category)
    };
    let raw = if let Some(ref idx) = runtime.spotlight_indexer {
        idx.ensure_scan_started();
        idx.list_launcher_apps_snapshot()
    } else {
        fallback_catalog.to_vec()
    };
    let merged = runtime.merged_launcher_catalog(raw);
    filter_and_rank_apps(&merged, query, effective_cat, is_zh)
}

/// Clears closed Apps Launcher UI lists and cached tile `Pixels` handles so hidden state retains
/// minimal heap/texture references (`open()` repopulates fresh items from `SpotlightIndexer`).
pub(super) fn clear_closed_launcher_state(state: &mut AppsLauncherState) {
    state.close();
    state.set_all_apps(Vec::new());
    state.set_recent_apps(Vec::new());
    state.filtered_apps = None;
    state.external_filtering = false;
}

/// Resolves the exact original-case item IDs from `catalog` and `recents` that match any entry in
/// `normalized_pinned` (case-insensitive `id` OR `launch_path`), so `AppsLauncherState::set_pinned_app_ids`
/// preserves pin badges on both mixed-case IDs and pre-existing Dock pins matched by `launch_path`.
pub fn resolve_pinned_launcher_item_ids(
    catalog: &[SpotlightEntry],
    recents: &[AppsRecentRecord],
    normalized_pinned: &HashSet<String>,
) -> HashSet<String> {
    let mut matched = HashSet::new();
    for entry in catalog {
        if entry_matches_pinned_set(entry, normalized_pinned) {
            matched.insert(entry.id.clone());
        }
    }
    for rec in recents {
        let id_match = normalized_pinned.contains(&rec.id.trim().to_ascii_lowercase());
        let path_match = rec.launch_path.as_ref().is_some_and(|lp| {
            normalized_pinned.contains(&lp.to_string_lossy().trim().to_ascii_lowercase())
        });
        if id_match || path_match {
            matched.insert(rec.id.clone());
        }
    }
    matched
}

fn entry_matches_pinned_set(entry: &SpotlightEntry, pinned_ids: &HashSet<String>) -> bool {
    if pinned_ids.contains(&entry.id.trim().to_ascii_lowercase()) {
        return true;
    }
    if let Some(ref lp) = entry.launch_path
        && pinned_ids.contains(&lp.to_string_lossy().trim().to_ascii_lowercase())
    {
        return true;
    }
    false
}

pub(super) fn build_apps_launcher_items_cached_only(
    entries: &[SpotlightEntry],
    pinned_ids: &HashSet<String>,
    runtime: &ShellRuntime,
    session: &Mutex<HashMap<String, MipmapIconHandle>>,
) -> (Vec<AppsLauncherItem>, Vec<LauncherIconMiss>) {
    let mut items = Vec::with_capacity(entries.len());
    let mut misses = Vec::new();
    let mut session_map = session.lock().unwrap_or_else(|e| e.into_inner());
    for (grid_idx, entry) in entries.iter().enumerate() {
        let cat = map_win32_category(entry.category);
        let pinned = entry_matches_pinned_set(entry, pinned_ids);
        let mut item = AppsLauncherItem::new_with_subtitle(
            entry.id.clone(),
            entry.title.clone(),
            entry.subtitle.clone(),
            cat,
        )
        .with_pinned(pinned);
        if let Some(handle) = session_icon_handle_locked(&mut session_map, runtime, &entry.id) {
            item.set_gpu_icon(handle);
        } else if entry.icon_path.is_some() || entry.launch_path.is_some() || entry.aumid.is_some()
        {
            misses.push(LauncherIconMiss {
                grid_idx: Some(grid_idx),
                app_id: entry.id.clone(),
                icon_path: entry.icon_path.clone(),
                launch_path: entry.launch_path.clone(),
                aumid: entry.aumid.clone(),
            });
        }
        items.push(item);
    }
    (items, misses)
}

pub(super) fn build_recent_launcher_items_cached_only(
    recents: &[AppsRecentRecord],
    catalog: &[SpotlightEntry],
    pinned_ids: &HashSet<String>,
    runtime: &ShellRuntime,
    session: &Mutex<HashMap<String, MipmapIconHandle>>,
) -> (Vec<AppsLauncherItem>, Vec<LauncherIconMiss>) {
    let mut items = Vec::with_capacity(recents.len());
    let mut misses = Vec::new();
    let mut session_map = session.lock().unwrap_or_else(|e| e.into_inner());
    for rec in recents {
        let cat = catalog
            .iter()
            .find(|e| e.id == rec.id)
            .map(|e| map_win32_category(e.category))
            .unwrap_or(AppsLauncherCategory::All);
        let pinned = pinned_ids.contains(&rec.id.trim().to_ascii_lowercase())
            || rec.launch_path.as_ref().is_some_and(|lp| {
                pinned_ids.contains(&lp.to_string_lossy().trim().to_ascii_lowercase())
            });
        let mut item =
            AppsLauncherItem::new(rec.id.clone(), rec.title.clone(), cat).with_pinned(pinned);
        if let Some(handle) = session_icon_handle_locked(&mut session_map, runtime, &rec.id) {
            item.set_gpu_icon(handle);
        } else if rec.icon_path.is_some() || rec.launch_path.is_some() || rec.aumid.is_some() {
            misses.push(LauncherIconMiss {
                grid_idx: None,
                app_id: rec.id.clone(),
                icon_path: rec.icon_path.clone(),
                launch_path: rec.launch_path.clone(),
                aumid: rec.aumid.clone(),
            });
        }
        items.push(item);
    }
    (items, misses)
}

pub(super) fn collect_start_recents(
    pins: &[String],
    catalog: &[SpotlightEntry],
    pinned_ids: &HashSet<String>,
    runtime: &ShellRuntime,
    session: &Mutex<HashMap<String, MipmapIconHandle>>,
) -> (Vec<AppsRecentRecord>, Vec<AppsLauncherItem>, Vec<LauncherIconMiss>) {
    let mut recents: Vec<AppsRecentRecord> = Vec::new();
    let mut seen_recent: HashSet<String> = HashSet::new();
    for pin_id in pins {
        if let Some(entry) = catalog
            .iter()
            .find(|e| e.id.eq_ignore_ascii_case(pin_id))
            && seen_recent.insert(entry.id.to_ascii_lowercase())
        {
            recents.push(AppsRecentRecord {
                id: entry.id.clone(),
                title: entry.title.clone(),
                launch_path: entry.launch_path.clone(),
                icon_path: entry.icon_path.clone(),
                aumid: entry.aumid.clone(),
            });
        }
    }
    for rec in runtime.apps_recent_records() {
        if seen_recent.insert(rec.id.to_ascii_lowercase()) {
            recents.push(rec);
        }
    }
    let (recent_ui_items, misses) = build_recent_launcher_items_cached_only(
        &recents,
        catalog,
        pinned_ids,
        runtime,
        session,
    );
    (recents, recent_ui_items, misses)
}
