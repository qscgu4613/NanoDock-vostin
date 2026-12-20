//! Pane/tab navigation metadata and OLE inbound drag-and-drop handling for NanoFiles.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, Weak};

use shell_files::{BrowseLocation, ConflictPolicy, FileEntry};
use shell_ui::files::{
    FilesContextMenuState, FilesEntryIconKind, FilesQuickLookState, NanoFilesState,
    QuickLookPreviewKind,
};
use shell_win32::{FilesDropEffect, FilesDropEvent};

use super::controller::FilesWindowController;
use super::mapping::map_shelf_item;
use super::routing::compute_drop_effect;

#[derive(Clone)]
pub(super) struct PendingConflict {
    pub(super) sources: Vec<PathBuf>,
    pub(super) dest_dir: PathBuf,
    pub(super) is_move: bool,
}

#[derive(Clone)]
pub(super) struct TabMeta {
    pub(super) id: u64,
    pub(super) location: BrowseLocation,
    pub(super) history: Vec<BrowseLocation>,
    pub(super) history_index: usize,
    pub(super) generation: u64,
    pub(super) search_generation: u64,
    pub(super) filter: shell_ui::files::FilesFilter,
    pub(super) visit_pending: bool,
    pub(super) listing_stale: bool,
    pub(super) raw_entries: Vec<FileEntry>,
    pub(super) expanded_dirs: HashSet<PathBuf>,
    pub(super) expanded_children: HashMap<PathBuf, Vec<FileEntry>>,
    pub(super) selected_paths: Vec<PathBuf>,
    pub(super) last_anchor_index: Option<usize>,
    pub(super) is_network_path: bool,
    pub(super) loading: bool,
}

impl TabMeta {
    pub(super) fn new(id: u64, location: BrowseLocation) -> Self {
        Self {
            id,
            history: vec![location.clone()],
            location,
            history_index: 0,
            generation: 0,
            search_generation: 0,
            filter: Default::default(),
            visit_pending: true,
            listing_stale: false,
            raw_entries: Vec::new(),
            expanded_dirs: HashSet::new(),
            expanded_children: HashMap::new(),
            selected_paths: Vec::new(),
            last_anchor_index: None,
            is_network_path: false,
            loading: true,
        }
    }

    pub(super) fn can_go_back(&self) -> bool {
        self.history_index > 0
    }

    pub(super) fn can_go_forward(&self) -> bool {
        self.history_index + 1 < self.history.len()
    }

    pub(super) fn can_go_up(&self) -> bool {
        shell_files::parent_browse_location(&self.location).is_some()
    }

    pub(super) fn push_location(&mut self, next: BrowseLocation) {
        if matches!(&self.location, BrowseLocation::Local(p) if p.as_os_str().is_empty()) {
            self.history.clear();
        }
        if self.history_index + 1 < self.history.len() {
            self.history.truncate(self.history_index + 1);
        }
        if self.history.last() != Some(&next) {
            self.history.push(next.clone());
            self.history_index = self.history.len().saturating_sub(1);
        }
        self.location = next;
        self.expanded_dirs.clear();
        self.expanded_children.clear();
        self.selected_paths.clear();
        self.last_anchor_index = None;
        self.loading = true;
    }

    /// Reconciles selection after a directory snapshot arrives, applying `pending_select` (and
    /// returning `true` if consumed) or pruning stale paths no longer in this tab.
    pub(super) fn reconcile_selection(
        &mut self,
        pending_select: Option<&Path>,
        is_search: bool,
    ) -> bool {
        if !is_search && let Some(target) = pending_select {
            let target_str = target.to_string_lossy();
            let target_key = normalize_win_path_key(target);
            if let Some((idx, entry)) = self.raw_entries.iter().enumerate().find(|(_, e)| {
                e.path == target
                    || e.path.to_string_lossy().eq_ignore_ascii_case(&target_str)
                    || (!target_key.is_empty() && normalize_win_path_key(&e.path) == target_key)
            }) {
                self.selected_paths = vec![entry.path.clone()];
                self.last_anchor_index = Some(idx);
                return true;
            }
            if self.location.local_path().is_some_and(|dir| {
                let dir_key = normalize_win_path_key(dir);
                target.parent().is_some_and(|p| {
                    p == dir
                        || p.to_string_lossy()
                            .eq_ignore_ascii_case(&dir.to_string_lossy())
                        || (!dir_key.is_empty() && normalize_win_path_key(p) == dir_key)
                })
            }) {
                return true;
            }
        } else if !self.selected_paths.is_empty() {
            self.selected_paths.retain(|sel| {
                self.raw_entries.iter().any(|e| &e.path == sel)
                    || self
                        .expanded_children
                        .values()
                        .any(|children| children.iter().any(|e| &e.path == sel))
            });
        }
        false
    }

    pub(super) fn external_selection(
        entries: &[FileEntry],
        paths: &[PathBuf],
    ) -> Option<(Vec<PathBuf>, Option<usize>)> {
        let mut remaining: HashSet<_> = paths
            .iter()
            .map(|path| path.as_os_str().to_ascii_lowercase())
            .collect();
        let mut selected = Vec::with_capacity(remaining.len());
        let mut anchor = None;
        for (index, entry) in entries.iter().enumerate() {
            if remaining.is_empty() {
                break;
            }
            if remaining.remove(&entry.path.as_os_str().to_ascii_lowercase()) {
                anchor.get_or_insert(index);
                selected.push(entry.path.clone());
            }
        }
        remaining.is_empty().then_some((selected, anchor))
    }
}

pub(super) struct PendingOpen {
    pub(super) generation: u64,
    pub(super) location: BrowseLocation,
    pub(super) deadline: std::time::Instant,
    pub(super) selection: Vec<PathBuf>,
    pub(super) reply: std::sync::mpsc::SyncSender<bool>,
}

pub(super) struct PaneMeta {
    pub(super) tabs: Vec<TabMeta>,
    pub(super) active_tab: usize,
}

impl PaneMeta {
    pub(super) fn new(tab: TabMeta) -> Self {
        Self {
            tabs: vec![tab],
            active_tab: 0,
        }
    }

    pub(super) fn current(&self) -> Option<&TabMeta> {
        self.tabs
            .get(self.active_tab.min(self.tabs.len().saturating_sub(1)))
    }

    pub(super) fn current_mut(&mut self) -> Option<&mut TabMeta> {
        let len = self.tabs.len();
        if len == 0 {
            return None;
        }
        let idx = self.active_tab.min(len - 1);
        self.tabs.get_mut(idx)
    }
}

fn normalize_win_path_key(path: &Path) -> String {
    let raw = path.to_string_lossy().replace('/', "\\");
    let stripped = raw
        .strip_prefix(r"\\?\UNC\")
        .or_else(|| raw.strip_prefix(r"\\?\unc\"))
        .map(|rest| format!(r"\\{rest}"))
        .or_else(|| raw.strip_prefix(r"\\?\").map(str::to_owned))
        .unwrap_or(raw);
    let trimmed = stripped.trim_end_matches('\\');
    if trimmed.len() == 2 && trimmed.as_bytes()[1] == b':' {
        format!("{trimmed}\\").to_ascii_lowercase()
    } else if trimmed.is_empty() {
        stripped.to_ascii_lowercase()
    } else {
        trimmed.to_ascii_lowercase()
    }
}

/// Validates whether `paths` may be dropped into `dest`, rejecting same-directory self-drops and
/// illegal drops of a directory into itself or any of its descendants.
pub(super) fn can_drop_paths_into_dir(paths: &[PathBuf], dest: &Path) -> bool {
    if paths.is_empty() {
        return false;
    }
    let dest_key = normalize_win_path_key(dest);
    if dest_key.is_empty() {
        return false;
    }
    let mut all_same_parent = true;
    for src in paths {
        let src_key = normalize_win_path_key(src);
        if src_key.is_empty() {
            continue;
        }
        if dest_key == src_key {
            return false;
        }
        let is_descendant = if src_key.ends_with('\\') {
            dest_key.starts_with(&src_key)
        } else {
            dest_key
                .strip_prefix(&src_key)
                .is_some_and(|rest| rest.starts_with('\\'))
        };
        if is_descendant {
            return false;
        }
        let same_parent = src
            .parent()
            .is_some_and(|parent| normalize_win_path_key(parent) == dest_key);
        if !same_parent {
            all_same_parent = false;
        }
    }
    !all_same_parent
}

impl FilesWindowController {
    pub(super) fn handle_ole_drop_event(&mut self, event: FilesDropEvent) -> FilesDropEffect {
        let (point, keys, allowed_effects, files) = match event {
            FilesDropEvent::DragEnter {
                client_x_px,
                client_y_px,
                keys,
                allowed_effects,
            }
            | FilesDropEvent::DragOver {
                client_x_px,
                client_y_px,
                keys,
                allowed_effects,
            } => (
                [client_x_px as f32, client_y_px as f32],
                keys,
                allowed_effects,
                None,
            ),
            FilesDropEvent::DragLeave => {
                self.set_shelf_hover(false);
                return FilesDropEffect::None;
            }
            FilesDropEvent::Drop {
                client_x_px,
                client_y_px,
                keys,
                allowed_effects,
                files,
            } => (
                [client_x_px as f32, client_y_px as f32],
                keys,
                allowed_effects,
                Some(files),
            ),
        };
        let outbound = self.drop_bounds.outbound_drag_snapshot();
        let over_shelf = self.prefs.show_drop_shelf && self.drop_bounds.over_shelf(point);
        if over_shelf && outbound.as_ref().is_some_and(|d| d.from_shelf) {
            self.set_shelf_hover(false);
            return FilesDropEffect::None;
        }
        let group = self.drop_bounds.group_at(point).filter(|_| !over_shelf);
        let effect = compute_drop_effect(keys, allowed_effects, over_shelf || group.is_some());
        if let Some(group) = group {
            self.set_shelf_hover(false);
            if effect == FilesDropEffect::None { return effect; }
            if let Some(files) = files {
                let paths: Vec<_> = files.into_iter().filter(|path| path.is_dir())
                    .map(|p| p.to_string_lossy().into_owned()).collect();
                if paths.is_empty() { return FilesDropEffect::None; }
                self.handle.update(move |state, _| {
                    state.dispatch(shell_ui::files::FilesAction::PinFolders { group, paths });
                });
            }
            return effect;
        }
        self.set_shelf_hover(over_shelf && files.is_none() && effect != FilesDropEffect::None);
        if effect == FilesDropEffect::None || files.as_ref().is_some_and(Vec::is_empty) {
            return FilesDropEffect::None;
        }
        let Some(eng) = self.engine.as_mut() else {
            return FilesDropEffect::None;
        };
        if over_shelf {
            if let Some(files) = files {
                eng.shelf_mut().add_many(files);
                let items = eng.shelf().items().iter().map(map_shelf_item).collect();
                self.handle.update(move |st, _| st.shelf_items = items);
            }
            return effect;
        }

        // Ignore sidebar whitespace, window controls and toolbars. Only actual pane surfaces
        // can initiate a disk transfer.
        let Some(pane) = self.drop_bounds.pane_at(point) else {
            return FilesDropEffect::None;
        };
        let Some(tab) = self.panes[pane].current() else {
            return FilesDropEffect::None;
        };
        let folder = self.drop_bounds.folder_at(point).map(PathBuf::from);
        let dest = match &tab.location {
            BrowseLocation::Home | BrowseLocation::Network => folder.as_deref(),
            BrowseLocation::Local(current) if shell_files::is_unc_server_root(current) => {
                folder.as_deref()
            }
            BrowseLocation::Local(current) => Some(folder.as_deref().unwrap_or(current)),
            _ => None,
        };
        let Some(dest) = dest else {
            return FilesDropEffect::None;
        };
        let candidate_paths = files
            .as_deref()
            .or_else(|| outbound.as_ref().map(|d| d.paths.as_slice()));
        if let Some(paths) = candidate_paths
            && !can_drop_paths_into_dir(paths, dest)
        {
            return FilesDropEffect::None;
        }
        if let Some(files) = files {
            let moving = effect == FilesDropEffect::OptimizedMove;
            if !super::windows::valid_transfer(&files, dest, moving) {
                return FilesDropEffect::None;
            }
            if moving {
                eng.move_items_async(files, dest.to_path_buf(), ConflictPolicy::KeepBoth);
            } else {
                eng.copy_items_async(files, dest.to_path_buf(), ConflictPolicy::KeepBoth);
            }
        }
        effect
    }

    pub(super) fn set_shelf_hover(&mut self, hovered: bool) {
        if self.shelf_hover != hovered {
            self.shelf_hover = hovered;
            self.handle
                .update(move |st, _| st.shelf_drag_hover = hovered);
        }
    }

    pub(super) fn toggle_quick_look(&mut self, pane_idx: usize, state: &mut NanoFilesState) {
        if !self.prefs.quick_look_enabled {
            return;
        }
        if state.quick_look.visible {
            state.quick_look.visible = false;
            self.quick_look_path = None;
            return;
        }
        let pane = pane_idx.min(self.panes.len() - 1);
        let Some(ui_tab) = state.pane(pane).current_tab() else {
            return;
        };
        let Some(first_id) = ui_tab.selected_ids.first() else {
            return;
        };
        let Some(item) = ui_tab
            .entries
            .iter()
            .find(|e| e.id == *first_id || e.path == *first_id)
            .cloned()
        else {
            return;
        };
        self.show_quick_look(item, state);
    }

    pub(super) fn show_quick_look(
        &mut self,
        item: shell_ui::files::FilesEntryItem,
        state: &mut NanoFilesState,
    ) {
        let path = PathBuf::from(&item.path);
        let req_id = self
            .engine
            .as_ref()
            .map_or(0, |eng| eng.request_preview(path.clone()));
        self.quick_look_request_id = req_id;
        let initial_preview = if item.icon_kind == FilesEntryIconKind::Image {
            let cached = self.thumb_pixels.get(&path).cloned().or(item.thumbnail);
            QuickLookPreviewKind::Image(cached, 0, 0)
        } else {
            QuickLookPreviewKind::default()
        };
        self.quick_look_path = Some(path);
        state.quick_look = FilesQuickLookState {
            visible: true,
            title: item.display_name,
            path: item.path,
            kind_label: item.kind_label,
            size_label: item.size_label,
            modified_label: item.modified_label,
            preview_kind: initial_preview,
        };
    }

    /// Keeps the trailing Columns / inspector inline Quick Look preview synced with the active
    /// selection whenever Columns view or the right-hand inspector is visible.
    pub(super) fn sync_inline_preview(&mut self, state: &mut NanoFilesState) {
        let needs_preview = self.view_mode == shell_ui::files::FilesViewMode::Columns
            || state.inspector_visible;
        if !needs_preview {
            self.inline_preview_path = None;
            self.inline_preview_request_id = 0;
            state.inline_preview = None;
            return;
        }
        let selected_item = state.active_tab().and_then(|tab| {
            let first_id = tab.selected_ids.first()?;
            tab.entries
                .iter()
                .find(|e| e.id == *first_id || e.path == *first_id)
                .cloned()
        });
        let Some(item) = selected_item else {
            self.inline_preview_path = None;
            self.inline_preview_request_id = 0;
            state.inline_preview = None;
            return;
        };

        let path = PathBuf::from(&item.path);
        if self.inline_preview_path.as_ref() == Some(&path)
            && state
                .inline_preview
                .as_ref()
                .is_some_and(|(p, _)| p.eq_ignore_ascii_case(&item.path))
        {
            return;
        }

        if state.quick_look.visible && state.quick_look.path.eq_ignore_ascii_case(&item.path) {
            self.inline_preview_path = Some(path);
            self.inline_preview_request_id = self.quick_look_request_id;
            state.inline_preview = Some((item.path, state.quick_look.preview_kind.clone()));
            return;
        }

        if item.icon_kind == FilesEntryIconKind::Image {
            let cached = self.thumb_pixels.get(&path).cloned().or(item.thumbnail);
            if cached.is_some() {
                state.inline_preview =
                    Some((item.path.clone(), QuickLookPreviewKind::Image(cached, 0, 0)));
            } else {
                state.inline_preview = None;
            }
        } else {
            state.inline_preview = None;
        }

        let req_id = self
            .engine
            .as_ref()
            .map_or(0, |eng| eng.request_preview(path.clone()));
        self.inline_preview_request_id = req_id;
        self.inline_preview_path = Some(path);
    }

    pub(super) fn open_context_menu(
        &mut self,
        ctx: FilesContextMenuState,
        state: &mut NanoFilesState,
        self_weak: &Weak<Mutex<Self>>,
    ) {
        self.active_pane = state.active_pane.min(self.panes.len() - 1);
        let single_target = (!ctx.is_background && ctx.target_paths.len() == 1)
            .then(|| PathBuf::from(&ctx.target_paths[0]));
        self.context_menu_target = single_target.clone();
        state.context_menu = ctx;

        let (Some(target), Some(sta)) = (single_target, self.sta_shell.clone()) else {
            return;
        };
        let handle = self.handle.clone();
        let weak = Weak::clone(self_weak);
        let target_clone = target.clone();
        let _ = std::thread::Builder::new()
            .name("nanofiles-ctx-query".into())
            .spawn(move || {
                if !target_clone.is_dir()
                    && let Ok(apps) = sta.query_open_with_apps(target_clone.clone())
                    && !apps.is_empty()
                {
                    let mapped: Vec<shell_ui::files::FilesOpenWithApp> = apps
                        .into_iter()
                        .map(|a| {
                            let icon = load_cached_open_with_icon(
                                &a.id,
                                a.icon_path.as_deref(),
                                a.icon_index,
                            );
                            shell_ui::files::FilesOpenWithApp {
                                id: a.id,
                                name: a.name,
                                icon,
                            }
                        })
                        .collect();
                    let weak_apps = Weak::clone(&weak);
                    let target_apps = target.clone();
                    handle.update(move |st, _| {
                        let still_same = weak_apps
                            .upgrade()
                            .and_then(|arc| {
                                arc.lock()
                                    .ok()
                                    .map(|c| c.context_menu_target.as_ref() == Some(&target_apps))
                            })
                            .unwrap_or(false);
                        if still_same && st.context_menu.open {
                            st.context_menu.open_with_apps = mapped;
                        }
                    });
                }

                let Ok(items) = sta.query_system_context_menu(target_clone) else {
                    return;
                };
                let extra: Vec<(u32, String)> = items
                    .into_iter()
                    .filter(|i| !i.is_separator && i.enabled)
                    .filter_map(|i| i.command_id.map(|cid| (cid, i.label)))
                    .take(12)
                    .collect();
                if extra.is_empty() {
                    return;
                }
                handle.update(move |st, _| {
                    let still_same = weak
                        .upgrade()
                        .and_then(|arc| {
                            arc.lock()
                                .ok()
                                .map(|c| c.context_menu_target.as_ref() == Some(&target))
                        })
                        .unwrap_or(false);
                    if still_same && st.context_menu.open {
                        st.context_menu.extra_shell_items = extra;
                    }
                });
            });
    }
}

fn load_cached_open_with_icon(
    handler_id: &str,
    icon_path: Option<&str>,
    icon_index: i32,
) -> Option<rune::Pixels> {
    use std::sync::OnceLock;
    type CacheMap = HashMap<String, Option<rune::Pixels>>;
    static ICON_CACHE: OnceLock<Mutex<CacheMap>> = OnceLock::new();

    let key = format!(
        "{}|{}|{icon_index}",
        handler_id.to_ascii_lowercase(),
        icon_path.unwrap_or("").to_ascii_lowercase()
    );
    let cache = ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Ok(guard) = cache.lock()
        && let Some(hit) = guard.get(&key)
    {
        return hit.clone();
    }

    let extracted = shell_win32::extract_open_with_app_icon(handler_id, icon_path, icon_index, 32)
        .map(|raw| rune::Pixels::from_rgba(raw.width, raw.height, raw.pixels));

    if let Ok(mut guard) = cache.lock() {
        if guard.len() >= 128 {
            guard.clear();
        }
        guard.insert(key, extracted.clone());
    }
    extracted
}
