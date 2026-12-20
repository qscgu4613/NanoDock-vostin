//! Drop Shelf, clipboard/paste/conflict resolution, delete/rename/new-folder, Quick Look,
//! context menu shell extensions, and window control handlers for `FilesWindowController`.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, Weak};

use shell_files::{BatchRenameRule, ConflictPolicy};
use shell_ui::files::{FilesAction, FilesDialogState, NanoFilesState};

use super::controller::FilesWindowController;
use super::mapping::map_shelf_item;
use super::routing::{default_initial_directory, map_terminal_kind, unique_archive_name};
use super::workspace::PendingConflict;

impl FilesWindowController {
    pub(super) fn handle_shelf_or_transfer_action(
        &mut self,
        action: &FilesAction,
        state: &mut NanoFilesState,
    ) -> bool {
        match action {
            FilesAction::ShelfReadClipboard if self.prefs.show_drop_shelf => {
                let paths = shell_win32::read_clipboard_file_paths();
                if !paths.is_empty() && let Some(eng) = self.engine.as_mut() {
                    eng.shelf_mut().add_many(paths);
                    state.shelf_items = eng.shelf().items().iter().map(map_shelf_item).collect();
                }
            }
            FilesAction::ShelfAddSelected(pane) if self.prefs.show_drop_shelf => {
                let paths = self.selected_paths_in(*pane);
                if let Some(eng) = self.engine.as_mut() {
                    eng.shelf_mut().add_many(paths);
                    state.shelf_items = eng.shelf().items().iter().map(map_shelf_item).collect();
                }
            }
            FilesAction::ShelfDropPaths(paths) if self.prefs.show_drop_shelf => {
                if let Some(eng) = self.engine.as_mut() {
                    eng.shelf_mut().add_many(paths.iter().map(PathBuf::from));
                    state.shelf_items = eng.shelf().items().iter().map(map_shelf_item).collect();
                }
            }
            FilesAction::ShelfRemove(raw) => {
                if let Some(eng) = self.engine.as_mut() {
                    eng.shelf_mut().remove(Path::new(raw));
                    state.shelf_items = eng.shelf().items().iter().map(map_shelf_item).collect();
                }
            }
            FilesAction::ShelfClear => {
                if let Some(eng) = self.engine.as_mut() {
                    eng.shelf_mut().clear();
                    state.shelf_items.clear();
                }
            }
            FilesAction::ShelfCopyToActive => self.execute_shelf_transfer(false, false),
            FilesAction::ShelfMoveToActive => self.execute_shelf_transfer(true, false),
            FilesAction::ShelfZipToActive => {
                let shelf_paths: Vec<PathBuf> = self
                    .engine
                    .as_ref()
                    .map(|eng| eng.shelf().items().iter().map(|i| i.path.clone()).collect())
                    .unwrap_or_default();
                if !shelf_paths.is_empty()
                    && let Some(rt) = self.runtime.upgrade()
                    && rt.archive_preferences().enabled
                {
                    rt.open_archive_compress_wizard(shelf_paths);
                } else {
                    self.execute_shelf_transfer(false, true);
                }
            }
            FilesAction::CancelTransfer(task_id) => {
                if let Some(eng) = self.engine.as_ref() {
                    eng.cancel_task(*task_id);
                }
            }
            FilesAction::DismissTransfer(task_id) => {
                state.transfers.retain(|t| t.task_id != *task_id);
            }
            _ => return false,
        }
        true
    }

    pub(super) fn handle_file_mutation_action(
        &mut self,
        action: &FilesAction,
        state: &mut NanoFilesState,
        self_weak: &Weak<Mutex<Self>>,
    ) -> bool {
        match action {
            FilesAction::ContextCommand { pane, paths, command } => {
                self.run_context_command(*pane, paths, *command, state);
            }
            FilesAction::CopySelected(pane) | FilesAction::CutSelected(pane) => {
                self.copy_paths(
                    self.selected_paths_in(*pane),
                    matches!(action, FilesAction::CutSelected(_)),
                    state,
                );
            }
            FilesAction::ClearCut => {
                if self.clipboard_cut {
                    self.clipboard_cut = false;
                    self.clipboard_paths.clear();
                }
                state.cut_paths.clear();
            }
            FilesAction::Paste(pane) => self.paste_into_pane(*pane, state),
            FilesAction::DeleteSelected { pane, permanent } => {
                self.request_delete(self.selected_paths_in(*pane), *permanent, state);
            }
            FilesAction::Undo => {
                if let Some(eng) = self.engine.as_ref() {
                    let _ = eng.undo();
                    self.reload_active_pane(self.active_pane);
                }
            }
            FilesAction::Redo => {
                if let Some(eng) = self.engine.as_ref() {
                    let _ = eng.redo();
                    self.reload_active_pane(self.active_pane);
                }
            }
            FilesAction::StartInlineRename(_pane, raw_path) => {
                if state.inline_rename_path.as_deref() != Some(raw_path.as_str()) {
                    let is_dir = Path::new(raw_path).is_dir();
                    state.begin_inline_rename(raw_path.clone(), is_dir);
                }
            }
            FilesAction::CommitInlineRename(pane, raw_path, new_name) => {
                state.inline_rename_path = None;
                let trimmed = new_name.trim();
                let orig = Path::new(raw_path)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or_default();
                if !trimmed.is_empty()
                    && trimmed != orig
                    && let Some(eng) = self.engine.as_mut()
                    && let Ok(target) = eng.rename_item(Path::new(raw_path), trimmed)
                {
                    if eng.shelf_mut().remove(Path::new(raw_path)) {
                        eng.shelf_mut().add_path(target);
                        state.shelf_items = eng.shelf().items().iter().map(map_shelf_item).collect();
                    }
                    self.reload_active_pane(*pane);
                }
            }
            FilesAction::CancelInlineRename => {
                state.inline_rename_path = None;
            }
            FilesAction::OpenBatchRename(pane) => {
                let paths: Vec<String> = self
                    .selected_paths_in(*pane)
                    .into_iter()
                    .map(|p| p.to_string_lossy().into_owned())
                    .collect();
                Self::open_batch_rename(paths, state);
            }
            FilesAction::SubmitBatchRename {
                paths,
                prefix,
                suffix,
                find,
                replace,
                start_index,
            } => self.submit_batch_rename(paths, prefix, suffix, find, replace, *start_index, state),
            FilesAction::OpenNewFolder(_pane) => {
                state.dialog = FilesDialogState::NewFolder {
                    name: String::new(),
                };
                state.sync_dialog_edits();
            }
            FilesAction::SubmitNewFolder(pane, name) => {
                if let (Some(dir), Some(eng)) = (self.active_local_dir(*pane), self.engine.as_ref())
                    && let Ok(created) = eng.create_directory(&dir, name.trim())
                {
                    self.pending_select_path = Some(created);
                    self.reload_active_pane(*pane);
                }
            }
            FilesAction::CreateNewFile {
                pane,
                label,
                extension,
            } => self.create_new_file_in_pane(*pane, label, extension),
            FilesAction::MoveSelectedToDir(pane) => {
                self.move_selected_to_dir(*pane, self_weak);
            }
            FilesAction::ConfirmDialog => self.confirm_pending_delete(false, state),
            FilesAction::ConfirmDelete { dont_ask_again } => {
                self.confirm_pending_delete(*dont_ask_again, state);
            }
            FilesAction::CancelDialog => {
                self.pending_delete = None;
                self.pending_conflict = None;
                state.dialog = FilesDialogState::None;
            }
            FilesAction::ResolveConflict(choice) => self.resolve_conflict(*choice, state),
            FilesAction::DropFilesIntoPath { target_path, paths } => {
                let sources: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
                if !sources.is_empty()
                    && let Some(eng) = self.engine.as_ref()
                {
                    eng.copy_items_async(
                        sources,
                        PathBuf::from(target_path),
                        ConflictPolicy::KeepBoth,
                    );
                }
            }
            FilesAction::OutboundDragEnded { paths, moved, .. } => {
                self.handle_outbound_drag_ended(paths, *moved, state);
            }
            FilesAction::ToggleQuickLook(pane) => self.toggle_quick_look(*pane, state),
            FilesAction::CloseQuickLook => {
                state.quick_look.visible = false;
                self.quick_look_path = None;
            }
            FilesAction::OpenContextMenu(ctx) => self.open_context_menu(ctx.clone(), state, self_weak),
            FilesAction::CloseContextMenu => {
                state.context_menu.open = false;
                self.context_menu_target = None;
            }
            _ => return false,
        }
        true
    }

    pub(super) fn handle_shell_or_window_action(
        &mut self,
        action: FilesAction,
        state: &mut NanoFilesState,
        _self_weak: &Weak<Mutex<Self>>,
    ) {
        match action {
            FilesAction::OpenTerminal(pane) => {
                let dir = self
                    .active_local_dir(pane)
                    .unwrap_or_else(default_initial_directory);
                let kind = map_terminal_kind(self.prefs.default_terminal);
                if let Some(sta) = self.sta_shell.clone() {
                    let _ = std::thread::Builder::new()
                        .name("nanofiles-terminal".into())
                        .spawn(move || {
                            let _ = sta.open_in_terminal(dir, kind);
                        });
                }
            }
            FilesAction::ShowProperties(paths) => {
                if let (Some(first), Some(sta)) = (paths.first().cloned(), self.sta_shell.clone()) {
                    let _ = std::thread::Builder::new()
                        .name("nanofiles-properties".into())
                        .spawn(move || {
                            let _ = sta.show_properties(PathBuf::from(first));
                        });
                }
            }
            FilesAction::OpenWith(path) => {
                if let Some(sta) = self.sta_shell.clone() {
                    let _ = std::thread::Builder::new()
                        .name("nanofiles-open-with".into())
                        .spawn(move || {
                            let _ = sta.open_with_dialog(PathBuf::from(path));
                        });
                }
            }
            FilesAction::OpenWithApp { path, app_id } => {
                if let Some(sta) = self.sta_shell.clone() {
                    let _ = std::thread::Builder::new()
                        .name("nanofiles-open-with-app".into())
                        .spawn(move || {
                            let _ = sta.open_with_app(PathBuf::from(path), app_id);
                        });
                }
            }
            FilesAction::InvokeContextAction(cmd) => {
                if cmd == "compress_zip" {
                    let pane = self.active_pane;
                    let sources = self.selected_paths_in(pane);
                    if !sources.is_empty()
                        && let (Some(dest_dir), Some(eng)) =
                            (self.active_local_dir(pane), self.engine.as_ref())
                    {
                        let out_zip = unique_archive_name(&dest_dir);
                        eng.create_zip_async(sources, out_zip);
                    }
                }
            }
            FilesAction::InvokeShellMenuCmd(cmd_id) => {
                if let (Some(target), Some(sta)) =
                    (self.context_menu_target.clone(), self.sta_shell.clone())
                {
                    let _ = std::thread::Builder::new()
                        .name("nanofiles-shell-cmd".into())
                        .spawn(move || {
                            let _ = sta.invoke_system_context_menu(target, cmd_id);
                        });
                }
            }
            FilesAction::OpenSettings => {
                if let Some(rt) = self.runtime.upgrade() {
                    rt.open_settings_page(18);
                }
            }
            FilesAction::CloseWindow => {
                state.dismiss_popups();
                state.quick_look.visible = false;
                self.on_window_closed();
            }
            FilesAction::MinimizeWindow | FilesAction::ZoomWindow => {}
            _ => {}
        }
    }

    fn selected_paths_in(&self, pane_idx: usize) -> Vec<PathBuf> {
        self.panes[pane_idx.min(self.panes.len() - 1)]
            .current()
            .map(|t| t.selected_paths.clone())
            .unwrap_or_default()
    }

    pub(super) fn active_local_dir(&self, pane_idx: usize) -> Option<PathBuf> {
        self.panes[pane_idx.min(self.panes.len() - 1)]
            .current()
            .and_then(|t| t.location.local_path().map(Path::to_path_buf))
    }

    fn execute_shelf_transfer(&mut self, is_move: bool, as_zip: bool) {
        let Some(dest_dir) = self.active_local_dir(self.active_pane) else {
            return;
        };
        let Some(eng) = self.engine.as_ref() else {
            return;
        };
        if eng.shelf().is_empty() {
            return;
        }
        if as_zip {
            let plan = eng.shelf().build_zip_plan(unique_archive_name(&dest_dir));
            eng.create_zip_async(plan.sources, plan.destination);
        } else if is_move {
            let plan = eng.shelf().build_move_plan(dest_dir);
            eng.move_items_async(plan.sources, plan.destination, ConflictPolicy::KeepBoth);
        } else {
            let plan = eng.shelf().build_copy_plan(dest_dir);
            eng.copy_items_async(plan.sources, plan.destination, ConflictPolicy::KeepBoth);
        }
    }

    fn paste_into_pane(&mut self, pane_idx: usize, state: &mut NanoFilesState) {
        let sequence = shell_win32::clipboard_sequence_number();
        if self.clipboard_sequence != sequence {
            let (paths, cut) = shell_win32::read_clipboard_file_transfer();
            if paths.is_empty() {
                return;
            }
            self.clipboard_paths = paths;
            self.clipboard_cut = cut;
            self.clipboard_sequence = sequence;
        }
        if self.clipboard_paths.is_empty() {
            return;
        }
        let Some(dest_dir) = self.active_local_dir(pane_idx) else {
            return;
        };
        if !super::windows::valid_transfer(&self.clipboard_paths, &dest_dir, self.clipboard_cut) {
            return;
        }
        let conflict = self.clipboard_paths.iter().find_map(|src| {
            let name = src.file_name()?.to_string_lossy().into_owned();
            let candidate = dest_dir.join(&name);
            candidate.exists().then_some((name, candidate))
        });
        if let Some((source_name, dest_path)) = conflict {
            self.pending_conflict = Some(PendingConflict {
                sources: self.clipboard_paths.clone(),
                dest_dir,
                is_move: self.clipboard_cut,
            });
            state.dialog = FilesDialogState::Conflict {
                source_name,
                dest_path: dest_path.to_string_lossy().into_owned(),
            };
            return;
        }
        let sources = self.clipboard_paths.clone();
        let is_move = self.clipboard_cut;
        if let Some(eng) = self.engine.as_ref() {
            if is_move {
                eng.move_items_async(sources, dest_dir, ConflictPolicy::KeepBoth);
                self.clipboard_paths.clear();
                self.clipboard_cut = false;
                state.cut_paths.clear();
            } else {
                eng.copy_items_async(sources, dest_dir, ConflictPolicy::KeepBoth);
            }
        }
    }

    fn resolve_conflict(&mut self, choice: u32, state: &mut NanoFilesState) {
        state.dialog = FilesDialogState::None;
        let Some(pending) = self.pending_conflict.take() else {
            return;
        };
        let policy = match choice {
            0 => ConflictPolicy::Overwrite,
            1 => ConflictPolicy::Skip,
            _ => ConflictPolicy::KeepBoth,
        };
        if let Some(eng) = self.engine.as_ref() {
            if pending.is_move {
                eng.move_items_async(pending.sources, pending.dest_dir, policy);
                self.clipboard_paths.clear();
                self.clipboard_cut = false;
                state.cut_paths.clear();
            } else {
                eng.copy_items_async(pending.sources, pending.dest_dir, policy);
            }
        }
    }

    pub(super) fn request_delete(
        &mut self,
        paths: Vec<PathBuf>,
        permanent: bool,
        state: &mut NanoFilesState,
    ) {
        if paths.is_empty() {
            return;
        }
        if permanent && self.prefs.confirm_permanent_delete {
            let path_strs = paths
                .iter()
                .map(|p| p.to_string_lossy().into_owned())
                .collect();
            self.pending_delete = Some((paths, true));
            state.dialog = FilesDialogState::ConfirmDelete {
                paths: path_strs,
                permanent: true,
                dont_ask_again: false,
            };
            return;
        }
        if let Some(eng) = self.engine.as_ref() {
            if permanent {
                eng.permanent_delete_async(paths);
            } else {
                eng.delete_to_trash_async(paths);
            }
        }
    }

    fn confirm_pending_delete(&mut self, dont_ask_again: bool, state: &mut NanoFilesState) {
        state.dialog = FilesDialogState::None;
        let Some((paths, permanent)) = self.pending_delete.take() else {
            return;
        };
        if permanent && dont_ask_again {
            self.disable_permanent_delete_confirmation();
        }
        if let Some(eng) = self.engine.as_ref() {
            if permanent {
                eng.permanent_delete_async(paths);
            } else {
                eng.delete_to_trash_async(paths);
            }
        }
    }

    fn disable_permanent_delete_confirmation(&mut self) {
        self.prefs.confirm_permanent_delete = false;
        let Some(runtime) = self.runtime.upgrade() else {
            return;
        };
        let mut store = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut cfg = store.settings().clone();
        if cfg.preferences.files.confirm_permanent_delete {
            cfg.preferences.files.confirm_permanent_delete = false;
            let saved = store
                .update(cfg)
                .map_err(|err| {
                    eprintln!("[NanoFiles] Failed to save confirm_permanent_delete: {err}");
                })
                .is_ok();
            self.prefs = store.settings().preferences.files.clone();
            drop(store);
            if saved {
                runtime.record_self_settings_write();
                let weak = std::sync::Arc::downgrade(&runtime);
                runtime.menubar_handle.update_if(move |_, _| {
                    if let Some(rt) = weak.upgrade()
                        && let Some(sync) = std::sync::OnceLock::get(&rt.files_prefs_sync_cb)
                    {
                        sync(&rt.files_preferences());
                    }
                    false
                });
            }
            runtime.refresh_settings_window();
        }
    }

    fn create_new_file_in_pane(&mut self, pane_idx: usize, label: &str, extension: &str) {
        let pane = pane_idx.min(self.panes.len() - 1);
        let Some(dest_dir) = self.active_local_dir(pane) else {
            return;
        };
        let Some(eng) = self.engine.as_ref() else {
            return;
        };
        match eng.create_new_file(dest_dir, label.to_owned(), extension.to_owned()) {
            Ok(created) => {
                self.pending_select_path = Some(created);
                self.reload_active_pane(pane);
            }
            Err(err) => {
                eprintln!("[shell-app] NanoFiles create_new_file failed: {err}");
            }
        }
    }

    fn move_selected_to_dir(&mut self, pane_idx: usize, self_weak: &Weak<Mutex<Self>>) {
        let pane = pane_idx.min(self.panes.len() - 1);
        let sources = self.selected_paths_in(pane);
        if sources.is_empty() {
            return;
        }
        let current_dir = self.active_local_dir(pane);
        if self.is_headless {
            return;
        }
        let owner_hwnd = self.hwnd;
        let title = shell_ui::i18n::files::files_strings(self.locale)
            .cmd_move
            .to_owned();
        let weak = Weak::clone(self_weak);
        let _ = std::thread::Builder::new()
            .name("nanofiles-move-picker".into())
            .spawn(move || {
                let Some(dest_dir) = shell_win32::pick_folder_dialog(owner_hwnd, &title) else {
                    return;
                };
                if current_dir.as_deref() == Some(dest_dir.as_path()) {
                    return;
                }
                if let Some(arc) = weak.upgrade()
                    && let Ok(ctrl) = arc.lock()
                    && let Some(eng) = ctrl.engine.as_ref()
                {
                    eng.move_items_async(sources, dest_dir, ConflictPolicy::KeepBoth);
                }
            });
    }

    #[allow(clippy::too_many_arguments)]
    fn submit_batch_rename(
        &mut self,
        paths: &[String],
        prefix: &str,
        suffix: &str,
        find: &str,
        replace: &str,
        start_index: u32,
        state: &mut NanoFilesState,
    ) {
        let pbufs: Vec<PathBuf> = paths.iter().map(PathBuf::from).collect();
        let rule = BatchRenameRule {
            prefix: prefix.to_owned(),
            suffix: suffix.to_owned(),
            find: find.to_owned(),
            replace: replace.to_owned(),
            start_index: start_index as usize,
            ..BatchRenameRule::default()
        };
        if let Some(eng) = self.engine.as_mut()
            && let Ok(items) = eng.batch_rename(&pbufs, &rule)
        {
            let renamed: Vec<_> = items
                .into_iter()
                .filter(|item| item.changed && eng.shelf_mut().remove(&item.original))
                .map(|item| item.target)
                .collect();
            if !renamed.is_empty() {
                eng.shelf_mut().add_many(renamed);
                state.shelf_items = eng.shelf().items().iter().map(map_shelf_item).collect();
            }
            self.reload_active_pane(self.active_pane);
        }
    }

    fn handle_outbound_drag_ended(
        &mut self,
        paths: &[String],
        moved: bool,
        state: &mut NanoFilesState,
    ) {
        self.set_shelf_hover(false);
        if !moved {
            return;
        }
        if let Some(eng) = self.engine.as_mut() {
            let mut shelf_changed = false;
            for raw in paths {
                let p = Path::new(raw);
                if !p.exists() && eng.shelf_mut().remove(p) {
                    shelf_changed = true;
                }
            }
            if shelf_changed {
                state.shelf_items = eng.shelf().items().iter().map(map_shelf_item).collect();
            }
        }
        self.reload_active_pane(self.active_pane);
    }
}
