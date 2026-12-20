//! Semantic `FilesAction` routing for navigation, tree expansion, selection, tabs,
//! view/sort toggles, search/filter, and window controls.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, Weak};

use shell_files::archive::is_supported_archive;
use shell_files::fs_listing::{SearchOptions, list_directory};
use shell_files::{BrowseLocation, FilterSpec};
use shell_ui::files::{FilesAction, FilesToolbarMenu, NanoFilesState};

use super::controller::FilesWindowController;
use super::mapping::format_status_text;
use super::routing::{default_initial_directory, to_engine_sort};
use super::workspace::TabMeta;

impl FilesWindowController {
    /// Handles a semantic UI action dispatched from `NanoFilesState::on_action`.
    pub(super) fn handle_action(
        &mut self,
        action: FilesAction,
        state: &mut NanoFilesState,
        self_weak: &Weak<Mutex<Self>>,
    ) {
        if matches!(action, FilesAction::Navigate(..) | FilesAction::GoBack(_) | FilesAction::GoForward(_)
            | FilesAction::GoUp(_) | FilesAction::NewTab(_) | FilesAction::CloseTab(..) | FilesAction::SwitchTab(..))
        {
            Self::reset_navigation_ui(state);
        }
        if self.handle_sidebar_action(&action, state, self_weak) {
            return;
        }
        if self.handle_navigation_or_view_action(&action, state, self_weak) {
            return;
        }
        if self.handle_tabs_or_search_action(&action, state) {
            return;
        }
        if self.handle_shelf_or_transfer_action(&action, state) {
            return;
        }
        if self.handle_file_mutation_action(&action, state, self_weak) {
            return;
        }
        self.handle_shell_or_window_action(action, state, self_weak);
    }

    fn handle_navigation_or_view_action(
        &mut self,
        action: &FilesAction,
        state: &mut NanoFilesState,
        self_weak: &Weak<Mutex<Self>>,
    ) -> bool {
        match action {
            FilesAction::Navigate(pane, raw_path) => {
                self.navigate_to_raw_path(*pane, raw_path, state);
            }
            FilesAction::GoBack(pane) => self.go_back(*pane, state),
            FilesAction::GoForward(pane) => self.go_forward(*pane, state),
            FilesAction::GoUp(pane) => self.go_up(*pane, state),
            FilesAction::OpenEntry(pane, raw_path) => self.open_entry(*pane, raw_path, state),
            FilesAction::ToggleExpand(pane, raw_path) => {
                self.toggle_expand_dir(*pane, raw_path, state, self_weak);
            }
            FilesAction::SelectEntry {
                pane,
                index,
                ctrl,
                shift,
            } => self.select_entry(*pane, *index, *ctrl, *shift, state),
            FilesAction::SetSelectionPaths { pane, paths } => {
                self.set_selection_paths(*pane, paths, state);
            }
            FilesAction::SelectAll(pane) | FilesAction::InvertSelection(pane) => {
                let invert = matches!(action, FilesAction::InvertSelection(_));
                self.select_visible((*pane).min(self.panes.len() - 1), invert, state);
            }
            FilesAction::SetFilter(filter) => {
                let pane = state.active_pane;
                if let Some(tab) = self.panes[pane].current_mut() {
                    tab.filter = *filter;
                    tab.selected_paths.clear();
                    tab.last_anchor_index = None;
                    self.sync_pane_into_ui(pane, state);
                    self.sync_inline_preview(state);
                }
            }
            FilesAction::SetViewMode(mode) => {
                self.view_mode = *mode;
                state.view_mode = *mode;
                self.sync_inline_preview(state);
            }
            FilesAction::SetSort(field, dir) => {
                self.sort_field = *field;
                self.sort_dir = *dir;
                state.sort_field = *field;
                state.sort_dir = *dir;
                self.reload_active_pane(self.active_pane);
                self.sync_pane_into_ui(self.active_pane, state);
            }
            FilesAction::ToggleFoldersFirst => {
                self.folders_first = !self.folders_first;
                state.folders_first = self.folders_first;
                self.reload_active_pane(self.active_pane);
                self.sync_pane_into_ui(self.active_pane, state);
            }
            FilesAction::ToggleInspectorPreview => {
                state.inspector_visible = !state.inspector_visible;
                self.sync_inline_preview(state);
            }
            FilesAction::ToggleSidebarMoreMenu => {
                toggle_toolbar_menu(state, FilesToolbarMenu::SidebarMore);
            }
            FilesAction::ToggleToolbarMoreMenu => {
                toggle_toolbar_menu(state, FilesToolbarMenu::Actions);
            }
            FilesAction::ArchiveOpenCurrent(pane) => {
                if self.archive_enabled
                    && let Some(archive_path) = self
                        .panes
                        .get(*pane)
                        .and_then(|p| p.current())
                        .and_then(|t| match &t.location {
                            BrowseLocation::Archive(uri) => Some(uri.archive_path.clone()),
                            _ => None,
                        })
                    && let Some(rt) = self.runtime.upgrade()
                {
                    rt.open_archive_window(Some(archive_path));
                }
            }
            FilesAction::ArchiveExtractCurrent(pane) => {
                if self.archive_enabled
                    && let Some(archive_path) = self
                        .panes
                        .get(*pane)
                        .and_then(|p| p.current())
                        .and_then(|t| match &t.location {
                            BrowseLocation::Archive(uri) => Some(uri.archive_path.clone()),
                            _ => None,
                        })
                    && let Some(rt) = self.runtime.upgrade()
                {
                    rt.open_archive_smart_extract(archive_path);
                }
            }
            FilesAction::ToggleSortMenu => toggle_toolbar_menu(state, FilesToolbarMenu::Sort),
            _ => return false,
        }
        true
    }

    fn handle_tabs_or_search_action(
        &mut self,
        action: &FilesAction,
        state: &mut NanoFilesState,
    ) -> bool {
        match action {
            FilesAction::NewWindow => {
                if let Some(rt) = self.runtime.upgrade() {
                    rt.open_new_files(None);
                }
            }
            FilesAction::ReorderTab { id, target } => self.reorder_tab(*id, *target, state),
            FilesAction::NewTab(pane) => self.new_tab(*pane, state),
            FilesAction::CloseTab(pane, idx) => self.close_tab(*pane, *idx, state),
            FilesAction::SwitchTab(pane, idx) => self.switch_tab(*pane, *idx, state),
            FilesAction::TriggerSearch(q) => self.trigger_search(q, state),
            FilesAction::ClearSearch => {
                state.search_query.clear();
                state.search_active = false;
                if let Some(eng) = self.engine.as_mut() {
                    eng.cancel_search();
                }
                let pane = self.active_pane;
                self.reload_active_pane(pane);
                self.sync_pane_into_ui(pane, state);
            }
            FilesAction::UpdateScrollOffset(pane, offset) => {
                if let Some(tab) = state.pane_mut(*pane).current_tab_mut() {
                    tab.scroll_offset = offset.max(0.0);
                }
            }
            FilesAction::UpdateViewportHeight(h) => {
                if h.is_finite() && *h > 0.0 {
                    state.viewport_height = *h;
                }
            }
            _ => return false,
        }
        true
    }

    fn navigate_to_raw_path(
        &mut self,
        pane_idx: usize,
        raw_path: &str,
        state: &mut NanoFilesState,
    ) {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            return;
        }
        if trimmed.eq_ignore_ascii_case("shell:RecycleBinFolder") {
            let _ = std::thread::Builder::new()
                .name("nanofiles-open-trash".into())
                .spawn(|| {
                    let _ = shell_win32::open_recycle_bin();
                });
            return;
        }
        let pane = pane_idx.min(self.panes.len() - 1);
        self.active_pane = pane;
        state.active_pane = pane;
        let loc = if trimmed == shell_ui::files::HOME_PATH {
            BrowseLocation::Home
        } else {
            BrowseLocation::from_user_path(
                PathBuf::from(trimmed),
                self.archive_enabled && self.prefs.browse_archives_as_folders,
            )
        };
        self.navigate_pane_internal(pane, loc, true);
        self.sync_pane_into_ui(pane, state);
    }

    fn go_back(&mut self, pane_idx: usize, state: &mut NanoFilesState) {
        let pane = pane_idx.min(self.panes.len() - 1);
        let prev = self.panes[pane].current_mut().and_then(|tab| {
            if tab.history_index > 0 {
                tab.history_index -= 1;
                tab.history.get(tab.history_index).cloned()
            } else {
                None
            }
        });
        if let Some(loc) = prev {
            self.navigate_pane_internal(pane, loc, false);
            self.sync_pane_into_ui(pane, state);
            self.sync_inline_preview(state);
        }
    }

    fn go_forward(&mut self, pane_idx: usize, state: &mut NanoFilesState) {
        let pane = pane_idx.min(self.panes.len() - 1);
        let next = self.panes[pane].current_mut().and_then(|tab| {
            if tab.history_index + 1 < tab.history.len() {
                tab.history_index += 1;
                tab.history.get(tab.history_index).cloned()
            } else {
                None
            }
        });
        if let Some(loc) = next {
            self.navigate_pane_internal(pane, loc, false);
            self.sync_pane_into_ui(pane, state);
            self.sync_inline_preview(state);
        }
    }

    fn go_up(&mut self, pane_idx: usize, state: &mut NanoFilesState) {
        let pane = pane_idx.min(self.panes.len() - 1);
        let parent_loc = self.panes[pane]
            .current()
            .and_then(|tab| shell_files::parent_browse_location(&tab.location));
        if let Some(loc) = parent_loc {
            self.navigate_pane_internal(pane, loc, true);
            self.sync_pane_into_ui(pane, state);
            self.sync_inline_preview(state);
        }
    }

    fn open_entry(&mut self, pane_idx: usize, raw_path: &str, state: &mut NanoFilesState) {
        let pane = pane_idx.min(self.panes.len() - 1);
        let path = PathBuf::from(raw_path);
        let entry_meta = self.panes[pane].current().and_then(|tab| {
            tab.raw_entries
                .iter()
                .find(|e| e.path == path)
                .map(|e| (e.is_dir, e.is_archive))
        });
        let is_dir = entry_meta
            .map_or_else(|| shell_files::is_unc_server_root(&path) || path.is_dir(), |(d, _)| d);
        let is_archive = entry_meta.is_some_and(|(_, a)| a) || is_supported_archive(&path);
        if !is_dir && is_archive && self.archive_enabled
            && let Some(rt) = self.runtime.upgrade()
        {
            let arch_prefs = rt.archive_preferences();
            if arch_prefs.enabled && arch_prefs.nanofiles_double_click_mode == 1 {
                rt.open_archive_window(Some(path));
                return;
            }
        }
        let browse_archives = self.archive_enabled && self.prefs.browse_archives_as_folders;
        let is_browsable_archive = browse_archives && is_archive;

        if is_dir || is_browsable_archive {
            let loc = BrowseLocation::from_user_path(path, browse_archives);
            self.navigate_pane_internal(pane, loc, true);
            self.sync_pane_into_ui(pane, state);
            return;
        }
        if let Some(sta) = self.sta_shell.clone() {
            let _ = std::thread::Builder::new()
                .name("nanofiles-open-file".into())
                .spawn(move || {
                    if let Err(err) = sta.open_file(path) {
                        eprintln!("[shell-app] NanoFiles open_file failed: {err}");
                    }
                });
        }
    }

    fn toggle_expand_dir(
        &mut self,
        pane_idx: usize,
        raw_path: &str,
        state: &mut NanoFilesState,
        self_weak: &Weak<Mutex<Self>>,
    ) {
        let pane = pane_idx.min(self.panes.len() - 1);
        let dir = PathBuf::from(raw_path);
        let Some(tab) = self.panes[pane].current_mut() else {
            return;
        };
        if tab.expanded_dirs.remove(&dir) {
            tab.expanded_children.remove(&dir);
            self.sync_pane_into_ui(pane, state);
            return;
        }
        tab.expanded_dirs.insert(dir.clone());
        let expected_gen = tab.generation;
        let sort = to_engine_sort(self.sort_field, self.sort_dir, self.folders_first);
        let filter = self.current_filter();
        let handle = self.handle.clone();
        let weak = Weak::clone(self_weak);
        let _ = std::thread::Builder::new()
            .name("nanofiles-expand-dir".into())
            .spawn(move || {
                let Ok(snap) = list_directory(&dir, sort, &filter, expected_gen, None) else {
                    return;
                };
                handle.update(move |st, _| {
                    if let Some(arc) = weak.upgrade()
                        && let Ok(mut ctrl) = arc.lock()
                        && let Some(tab) = ctrl.panes[pane].current_mut()
                        && tab.generation == expected_gen
                        && tab.expanded_dirs.contains(&dir)
                    {
                        tab.expanded_children.insert(dir, snap.entries);
                        ctrl.sync_pane_into_ui(pane, st);
                    }
                });
            });
        self.sync_pane_into_ui(pane, state);
    }

    fn select_visible(&mut self, pane: usize, invert: bool, state: &mut NanoFilesState) {
        let Some(visible) = state.pane(pane).current_tab() else { return };
        let Some(tab) = self.panes[pane].current_mut() else { return };
        let selected: std::collections::HashSet<_> = tab.selected_paths.iter().collect();
        self.active_pane = pane;
        let mut paths = Vec::new();
        tab.last_anchor_index = None;
        for (index, entry) in visible.entries.iter().enumerate() {
            let path = PathBuf::from(&entry.path);
            if !invert || !selected.contains(&path) {
                tab.last_anchor_index.get_or_insert(index);
                paths.push(path);
            }
        }
        tab.selected_paths = paths;
        state.active_pane = pane;
        self.sync_pane_into_ui(pane, state);
        self.sync_inline_preview(state);
    }

    fn select_entry(
        &mut self,
        pane_idx: usize,
        index: usize,
        ctrl: bool,
        shift: bool,
        state: &mut NanoFilesState,
    ) {
        let pane = pane_idx.min(self.panes.len() - 1);
        self.active_pane = pane;
        state.active_pane = pane;
        let Some(ui_tab) = state.pane(pane).current_tab() else {
            return;
        };
        let Some(clicked) = ui_tab.entries.get(index) else {
            return;
        };
        let clicked_path = PathBuf::from(&clicked.path);
        let total = ui_tab.entries.len();

        let Some(tab) = self.panes[pane].current_mut() else {
            return;
        };
        if shift && let Some(anchor) = tab.last_anchor_index {
            let lo = anchor.min(index);
            let hi = anchor.max(index).min(total.saturating_sub(1));
            tab.selected_paths = ui_tab.entries[lo..=hi].iter()
                .map(|entry| PathBuf::from(&entry.path)).collect();
        } else if ctrl {
            if let Some(pos) = tab.selected_paths.iter().position(|p| p == &clicked_path) {
                tab.selected_paths.remove(pos);
            } else {
                tab.selected_paths.push(clicked_path);
            }
            tab.last_anchor_index = Some(index);
        } else {
            tab.selected_paths = vec![clicked_path];
            tab.last_anchor_index = Some(index);
        }

        let selected_ids: Vec<String> = tab
            .selected_paths
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let status = format_status_text(total, selected_ids.len(), self.locale);
        if let Some(ui_tab_mut) = state.pane_mut(pane).current_tab_mut() {
            ui_tab_mut.selected_ids = selected_ids;
            ui_tab_mut.focused_index = Some(index);
            ui_tab_mut.status_text = status;
        }
        self.sync_inline_preview(state);
    }

    fn set_selection_paths(
        &mut self,
        pane_idx: usize,
        paths: &[String],
        state: &mut NanoFilesState,
    ) {
        let pane = pane_idx.min(self.panes.len() - 1);
        self.active_pane = pane;
        state.active_pane = pane;
        let total = state
            .pane(pane)
            .current_tab()
            .map_or(0, |tab| tab.entries.len());
        let first_idx = paths.first().and_then(|first| {
            state.pane(pane).current_tab().and_then(|tab| {
                tab.entries
                    .iter()
                    .position(|e| e.path.eq_ignore_ascii_case(first))
            })
        });
        let Some(tab) = self.panes[pane].current_mut() else {
            return;
        };
        tab.selected_paths = paths.iter().map(PathBuf::from).collect();
        tab.last_anchor_index = first_idx;
        let selected_ids: Vec<String> = paths.to_vec();
        let status = format_status_text(total, selected_ids.len(), self.locale);
        if let Some(ui_tab_mut) = state.pane_mut(pane).current_tab_mut() {
            ui_tab_mut.selected_ids = selected_ids;
            ui_tab_mut.focused_index = first_idx;
            ui_tab_mut.status_text = status;
        }
        self.sync_inline_preview(state);
    }

    fn reorder_tab(&mut self, id: u64, target: u64, state: &mut NanoFilesState) {
        let pane = &mut self.panes[0];
        let Some(selected) = pane.current().map(|tab| tab.id) else { return };
        let Some(from) = pane.tabs.iter().position(|tab| tab.id == id) else { return };
        let Some(to) = pane.tabs.iter().position(|tab| tab.id == target) else { return };
        if from != to {
            let tab = pane.tabs.remove(from);
            pane.tabs.insert(to, tab);
            pane.active_tab = pane.tabs.iter().position(|tab| tab.id == selected).unwrap_or_default();
            // Reorder the existing UI tabs so scroll offsets and pending reveals
            // stay with their original tab.
            let ui = &mut state.primary_pane;
            if ui.tabs.get(from).is_some_and(|t| t.id == id)
                && ui.tabs.get(to).is_some_and(|t| t.id == target)
            {
                let tab = ui.tabs.remove(from);
                ui.tabs.insert(to, tab);
                ui.active_tab = pane.active_tab;
            } else {
                self.sync_pane_into_ui(0, state);
            }
        }
    }

    fn new_tab(&mut self, pane_idx: usize, state: &mut NanoFilesState) {
        let pane = pane_idx.min(self.panes.len() - 1);
        let loc = self.panes[pane]
            .current()
            .map(|t| t.location.clone())
            .unwrap_or_else(|| BrowseLocation::Local(default_initial_directory()));
        self.append_tab(pane, loc);
        state.active_pane = pane;
        self.sync_pane_into_ui(pane, state);
        self.sync_viewport_height(state);
    }

    pub(super) fn append_tab(&mut self, pane: usize, loc: BrowseLocation) {
        self.insert_tab(pane, loc.clone());
        self.navigate_pane_internal(pane, loc, false);
    }

    pub(super) fn insert_tab(&mut self, pane: usize, loc: BrowseLocation) {
        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.saturating_add(1);
        self.panes[pane].tabs.push(TabMeta::new(id, loc));
        self.panes[pane].active_tab = self.panes[pane].tabs.len().saturating_sub(1);
        self.active_pane = pane;
    }

    fn close_tab(&mut self, pane_idx: usize, tab_idx: usize, state: &mut NanoFilesState) {
        let pane = pane_idx.min(self.panes.len() - 1);
        if self.panes[pane].tabs.len() <= 1 {
            return;
        }
        if tab_idx < self.panes[pane].tabs.len() {
            let was_active = self.panes[pane].active_tab == tab_idx;
            let removed = self.panes[pane].tabs.remove(tab_idx);
            state.tab_bounds.remove(&removed.id);
            if tab_idx < self.panes[pane].active_tab {
                self.panes[pane].active_tab -= 1;
            } else {
                let max_idx = self.panes[pane].tabs.len().saturating_sub(1);
                self.panes[pane].active_tab = self.panes[pane].active_tab.min(max_idx);
            }
            if was_active {
                self.reload_active_pane(pane);
            }
            self.sync_pane_into_ui(pane, state);
            self.sync_viewport_height(state);
        }
    }

    fn switch_tab(&mut self, pane_idx: usize, tab_idx: usize, state: &mut NanoFilesState) {
        let pane = pane_idx.min(self.panes.len() - 1);
        if tab_idx < self.panes[pane].tabs.len() {
            let changed = self.panes[pane].active_tab != tab_idx;
            self.panes[pane].active_tab = tab_idx;
            self.active_pane = pane;
            state.active_pane = pane;
            // Each engine watches one directory. Reattach the watcher even if
            // this tab already has a populated listing from an earlier visit.
            if changed || self.panes[pane]
                .current()
                .is_some_and(|t| t.listing_stale || t.loading || t.raw_entries.is_empty())
            {
                self.reload_active_pane(pane);
            }
            self.sync_pane_into_ui(pane, state);
            self.sync_inline_preview(state);
        }
    }

    fn trigger_search(&mut self, query: &str, state: &mut NanoFilesState) {
        let trimmed = query.trim().to_owned();
        state.search_query = trimmed.clone();
        let pane = self.active_pane;
        if trimmed.is_empty() {
            state.search_active = false;
            self.reload_active_pane(pane);
            self.sync_pane_into_ui(pane, state);
            return;
        }
        let root = self.panes[pane]
            .current()
            .and_then(|t| t.location.local_path().map(Path::to_path_buf))
            .unwrap_or_else(default_initial_directory);
        let opts = SearchOptions {
            filter: FilterSpec {
                query: trimmed,
                show_hidden: self.prefs.show_hidden_files,
                ..FilterSpec::default()
            },
            sort: to_engine_sort(self.sort_field, self.sort_dir, self.folders_first),
            ..SearchOptions::default()
        };
        if let Some(eng) = self.engine.as_mut() {
            let gen_id = eng.search(root, opts);
            if let Some(tab) = self.panes[pane].current_mut() {
                tab.search_generation = gen_id;
                tab.loading = true;
            }
            state.search_active = true;
            self.sync_pane_into_ui(pane, state);
            self.sync_inline_preview(state);
        }
    }
}

fn toggle_toolbar_menu(state: &mut NanoFilesState, which: FilesToolbarMenu) {
    state.open_toolbar_menu = if state.open_toolbar_menu == Some(which) {
        None
    } else {
        Some(which)
    };
}
