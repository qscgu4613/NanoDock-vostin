//! Core `ArchiveWindowController` coordinating `shell-archive` codecs, task queue, cached indices,
//! DPAPI password vault, Per-User associations, and Silent Operation HUD.

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use rune::{AppHandle, WindowHandle};
use shell_archive::codecs::open_archive;
use shell_archive::crypto::DpapiPasswordVault;
use shell_archive::encoding::redecode_index;
use shell_archive::ops::ArchiveTaskQueue;
use shell_archive::win_assoc;
use shell_archive::{
    ArchiveError, ArchiveIndex, Codepage, ExtractMode, ExtractOptions, TaskKind, TaskSnapshot,
    TaskState,
};
use shell_compositor::{BackdropRegion, HostBackdropController, get_hwnd_dpi_scale};
use shell_ui::UiLocale;
use shell_ui::archive::{
    ArchiveCodepageOption, ArchiveDialogState, ArchiveHubTab, ArchiveTabState, ArchiveWindowMode,
    AssocExtChip, CompressWizardWindowState, ExtractConflictOption, ExtractModeOption,
    NANOARCHIVE_HUD_CARD_WIDTH_DIP, NANOARCHIVE_HUD_RADIUS_DIP, NANOARCHIVE_HUD_SHADOW_MARGIN_DIP,
    NANOARCHIVE_WIZARD_EXPANDED_SIZE, NANOARCHIVE_WIZARD_SIZE, NanoArchiveState, ProgressHudKind,
    ProgressHudState, ProgressHudStatus, RecentArchiveCard, VaultPasswordItem, WizardSourceItem,
    format_bytes, hud_card_height_dip,
};
use shell_win32::{DEFAULT_ARCHIVE_EXTENSIONS, NanoArchivePreferences, OleDropTargetGuard};

use crate::cli::ArchiveCliAction;
use crate::state::ShellRuntime;

use super::ipc::ArchiveIpcCommand;
use super::projection::{
    build_entry_rows, build_tab_from_index, build_tree_nodes, file_name_str, format_eta,
    format_speed, map_task_to_card, path_size_hint, ui_to_engine_codepage,
};
use super::temp_edit::TempEditManager;

const MAX_RECENTS: usize = 16;
const MAX_CACHED_INDEXES: usize = 8;

#[derive(Default)]
pub(super) struct IndexCache(VecDeque<Arc<ArchiveIndex>>);

impl IndexCache {
    fn get(&mut self, path: &Path) -> Option<Arc<ArchiveIndex>> {
        let pos = self.0.iter().position(|idx| idx.archive_path == path)?;
        let index = self.0.remove(pos)?;
        self.0.push_front(Arc::clone(&index));
        Some(index)
    }

    pub(super) fn remove(&mut self, path: &Path) {
        self.0.retain(|idx| idx.archive_path != path);
    }

    fn insert(&mut self, index: Arc<ArchiveIndex>) {
        self.remove(&index.archive_path);
        self.0.push_front(index);
        self.0.truncate(MAX_CACHED_INDEXES);
    }

    pub(super) fn clear(&mut self) {
        self.0.clear();
    }
}

/// High-level command targeting the NanoArchive host controller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveHostCommand {
    Open(PathBuf),
    Hub,
    Extract {
        archive: PathBuf,
        mode: ExtractMode,
        dest: Option<PathBuf>,
    },
    QuickCompress {
        sources: Vec<PathBuf>,
        use_7z: bool,
    },
    CompressUi(Vec<PathBuf>),
    Test(PathBuf),
}

pub(super) fn host_cmd_from_cli(action: ArchiveCliAction) -> ArchiveHostCommand {
    match action {
        ArchiveCliAction::Open(p) => ArchiveHostCommand::Open(p),
        ArchiveCliAction::Hub => ArchiveHostCommand::Hub,
        ArchiveCliAction::ExtractSmart { archive, to } => ArchiveHostCommand::Extract {
            archive,
            mode: ExtractMode::Smart,
            dest: to,
        },
        ArchiveCliAction::ExtractHere(archive) => ArchiveHostCommand::Extract {
            archive,
            mode: ExtractMode::Here,
            dest: None,
        },
        ArchiveCliAction::ExtractFolder(archive) => ArchiveHostCommand::Extract {
            archive,
            mode: ExtractMode::Subfolder,
            dest: None,
        },
        ArchiveCliAction::QuickZip(sources) => ArchiveHostCommand::QuickCompress {
            sources,
            use_7z: false,
        },
        ArchiveCliAction::Quick7z(sources) => ArchiveHostCommand::QuickCompress {
            sources,
            use_7z: true,
        },
        ArchiveCliAction::CompressUi(sources) => ArchiveHostCommand::CompressUi(sources),
        ArchiveCliAction::Test(archive) => ArchiveHostCommand::Test(archive),
    }
}

pub(super) fn host_cmd_from_ipc(cmd: ArchiveIpcCommand) -> ArchiveHostCommand {
    match cmd {
        ArchiveIpcCommand::Open { path } => ArchiveHostCommand::Open(path),
        ArchiveIpcCommand::Hub => ArchiveHostCommand::Hub,
        ArchiveIpcCommand::ExtractSmart { archive, to } => ArchiveHostCommand::Extract {
            archive,
            mode: ExtractMode::Smart,
            dest: to,
        },
        ArchiveIpcCommand::ExtractHere { archive } => ArchiveHostCommand::Extract {
            archive,
            mode: ExtractMode::Here,
            dest: None,
        },
        ArchiveIpcCommand::ExtractFolder { archive } => ArchiveHostCommand::Extract {
            archive,
            mode: ExtractMode::Subfolder,
            dest: None,
        },
        ArchiveIpcCommand::QuickZip { paths } => ArchiveHostCommand::QuickCompress {
            sources: paths,
            use_7z: false,
        },
        ArchiveIpcCommand::Quick7z { paths } => ArchiveHostCommand::QuickCompress {
            sources: paths,
            use_7z: true,
        },
        ArchiveIpcCommand::CompressUi { paths } => ArchiveHostCommand::CompressUi(paths),
        ArchiveIpcCommand::Test { archive } => ArchiveHostCommand::Test(archive),
    }
}

#[derive(Clone)]
pub(super) enum PendingPasswordOp {
    OpenArchive(PathBuf),
    Extract {
        archive: PathBuf,
        options: ExtractOptions,
        show_hud: bool,
    },
    Test(PathBuf),
}

/// Stateful host controller owning the background `ArchiveTaskQueue`, parsed `ArchiveIndex` cache,
/// DPAPI password vault, temp-edit session watchers, and Rune handles for `"archive"`,
/// `"archive_wizard"`, and `"archive_hud"`.
pub struct ArchiveWindowController {
    pub(super) archive_handle: AppHandle<NanoArchiveState>,
    pub(super) wizard_handle: AppHandle<CompressWizardWindowState>,
    pub(super) hud_handle: AppHandle<ProgressHudState>,
    pub(super) runtime: Option<Weak<ShellRuntime>>,
    pub(super) prefs: NanoArchivePreferences,
    pub(super) locale: UiLocale,
    pub(super) dark: bool,
    pub(super) reduce_transparency: bool,
    pub(super) tiled_sidebar: bool,
    pub(super) headless: bool,
    pub(super) is_standalone: bool,

    pub(super) queue: OnceLock<Arc<ArchiveTaskQueue>>,
    observer: Weak<Mutex<Self>>,
    pub(super) index_cache: IndexCache,
    pub(super) tab_passwords: HashMap<PathBuf, String>,
    pub(super) pending_password: Option<PendingPasswordOp>,
    pub(super) pending_bomb_archive: Option<PathBuf>,
    pub(super) temp_edit: TempEditManager,
    pub(super) vault: DpapiPasswordVault,
    pub(super) recents: Vec<RecentArchiveCard>,
    pub(super) next_tab_id: u64,
    pub(super) active_hud_task_id: Option<u64>,
    pub(super) active_panel_task_id: Option<u64>,
    pub(super) panel_open_after_extract: bool,
    pub(super) archive_hwnd: isize,
    pub(super) wizard_hwnd: isize,
    pub(super) wizard_window_handle: Option<WindowHandle>,
    pub(super) hud_hwnd: isize,
    pub(super) archive_open: bool,
    pub(super) wizard_open: bool,
    pub(super) hud_open: bool,
    pub(super) hud_status: ProgressHudStatus,
    pub(super) drop_target: Option<OleDropTargetGuard>,
    pub(super) wizard_drop_target: Option<OleDropTargetGuard>,
    pub(super) hud_backdrop: Option<HostBackdropController>,
}

impl ArchiveWindowController {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        archive_handle: AppHandle<NanoArchiveState>,
        wizard_handle: AppHandle<CompressWizardWindowState>,
        hud_handle: AppHandle<ProgressHudState>,
        runtime: Option<Weak<ShellRuntime>>,
        prefs: NanoArchivePreferences,
        locale: UiLocale,
        dark: bool,
        reduce_transparency: bool,
        tiled_sidebar: bool,
        headless: bool,
        is_standalone: bool,
    ) -> Self {
        let panel_open_after_extract = prefs.open_dest_after_extract;
        Self {
            archive_handle,
            wizard_handle,
            hud_handle,
            runtime,
            prefs,
            locale,
            dark,
            reduce_transparency,
            tiled_sidebar,
            headless,
            is_standalone,
            queue: OnceLock::new(),
            observer: Weak::new(),
            index_cache: IndexCache::default(),
            tab_passwords: HashMap::new(),
            pending_password: None,
            pending_bomb_archive: None,
            temp_edit: TempEditManager::new(),
            vault: DpapiPasswordVault::new(),
            recents: Vec::new(),
            next_tab_id: 1,
            active_hud_task_id: None,
            active_panel_task_id: None,
            panel_open_after_extract,
            archive_hwnd: 0,
            wizard_hwnd: 0,
            wizard_window_handle: None,
            hud_hwnd: 0,
            archive_open: false,
            wizard_open: false,
            hud_open: false,
            hud_status: ProgressHudStatus::Running,
            drop_target: None,
            wizard_drop_target: None,
            hud_backdrop: None,
        }
    }

    pub fn bind_queue_observer(self_arc: &Arc<Mutex<Self>>) {
        if let Ok(mut ctrl) = self_arc.lock() {
            ctrl.observer = Arc::downgrade(self_arc);
        }
    }

    pub(super) fn queue(&self) -> &Arc<ArchiveTaskQueue> {
        self.queue.get_or_init(|| {
            let queue = Arc::new(ArchiveTaskQueue::new(
                self.prefs.max_parallel_tasks.clamp(1, 3) as usize,
            ));
            let weak = self.observer.clone();
            let archive_handle = self.archive_handle.clone();
            queue.set_on_update(Arc::new(move |snap| {
                // Never lock `self_arc` synchronously here: `ArchiveTaskQueue::submit`, `pause_task`,
                // `resume_task`, and `cancel_task` invoke this observer on the caller's thread while
                // the UI thread may already hold `Mutex<ArchiveWindowController>` (same-thread
                // re-entrancy deadlock). Dispatching via `AppHandle::update` is non-blocking, runs
                // FIFO on the UI thread even when the archive window is windowless/hidden, and ensures
                // `active_hud_task_id` / `active_panel_task_id` are assigned before `on_task_snapshot`.
                let weak_ui = Weak::clone(&weak);
                archive_handle.update(move |state, _| {
                    let open_action = {
                        let Some(arc) = weak_ui.upgrade() else { return };
                        let Ok(mut ctrl) = arc.lock() else { return };
                        ctrl.on_task_snapshot(state, snap)
                    };
                    if let Some(action) = open_action {
                        action.execute();
                    }
                });
            }));
            queue
        })
    }

    pub(super) fn archive_index(&mut self, path: &Path) -> Result<Arc<ArchiveIndex>, ArchiveError> {
        if let Some(index) = self.index_cache.get(path) {
            return Ok(index);
        }
        let password = self.tab_passwords.get(path).map(String::as_str);
        open_archive(path, password, self.locale.code()).map(Arc::new)
    }

    pub fn dispatch_host_command(&mut self, cmd: ArchiveHostCommand, self_weak: &Weak<Mutex<Self>>) {
        match cmd {
            ArchiveHostCommand::Hub => self.open_hub(),
            ArchiveHostCommand::Open(path) => self.open_archive(path, None),
            ArchiveHostCommand::Extract { archive, mode, dest } => {
                self.start_extract(archive, mode, dest, None, true);
            }
            ArchiveHostCommand::QuickCompress { sources, use_7z } => {
                self.start_quick_compress(sources, use_7z);
            }
            ArchiveHostCommand::CompressUi(sources) => self.open_compress_wizard(sources),
            ArchiveHostCommand::Test(archive) => self.start_test_archive(archive, self_weak),
        }
    }

    pub fn open_hub(&mut self) {
        self.refresh_vault_and_assoc();
        self.archive_handle.update(|state, _| {
            state.mode = ArchiveWindowMode::Hub;
            state.hub_tab = ArchiveHubTab::Workspace;
        });
        self.show_archive_window();
    }

    pub fn show_archive_window(&mut self) {
        self.archive_open = true;
        crate::app::standalone::present_window_handle(&self.archive_handle, self.archive_hwnd);
    }

    pub fn show_wizard_window(&mut self) {
        self.wizard_open = true;
        crate::app::standalone::present_window_handle(&self.wizard_handle, self.wizard_hwnd);
    }

    pub fn hide_wizard_window(&mut self) {
        self.wizard_open = false;
        self.wizard_handle.hide();
        self.maybe_quit_standalone();
    }

    pub fn resize_wizard_window(&mut self, advanced_open: bool) {
        let target = if advanced_open {
            NANOARCHIVE_WIZARD_EXPANDED_SIZE
        } else {
            NANOARCHIVE_WIZARD_SIZE
        };
        if let Some(wh) = &self.wizard_window_handle {
            wh.resize_instant(target);
        }
    }

    pub fn append_wizard_sources(&mut self, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let items: Vec<WizardSourceItem> = paths
            .iter()
            .map(|p| WizardSourceItem {
                path: p.to_string_lossy().into_owned(),
                name: file_name_str(p),
                is_dir: p.is_dir(),
                size_bytes: path_size_hint(p),
            })
            .collect();
        let fallback_dir = paths[0]
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_string_lossy().into_owned());
        let fallback_name = paths[0]
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .filter(|s| !s.is_empty());
        self.wizard_handle.update(move |st, _| {
            for item in items {
                if !st
                    .wizard
                    .source_paths
                    .iter()
                    .any(|p| p.eq_ignore_ascii_case(&item.path))
                {
                    st.wizard.source_paths.push(item.path.clone());
                    st.wizard.preview_items.push(item);
                }
            }
            st.wizard.source_total_bytes = st.wizard.preview_items.iter().map(|i| i.size_bytes).sum();
            if st.wizard.output_dir.trim().is_empty()
                && let Some(dir) = fallback_dir
            {
                st.wizard.output_dir = dir;
            }
            if (st.wizard.output_name.text.trim().is_empty()
                || st.wizard.output_name.text.eq_ignore_ascii_case("Archive"))
                && st.wizard.preview_items.len() == 1
                && let Some(name) = fallback_name
            {
                st.wizard.output_name = rune::TextEdit::new(name);
            }
        });
    }

    pub fn show_hud_window(&mut self) {
        self.hud_open = true;
        self.hud_handle.open();
        self.hud_handle.show();
        self.sync_hud_backdrop();
    }

    pub fn sync_hud_backdrop(&mut self) {
        let Some(backdrop) = self.hud_backdrop.as_mut() else {
            return;
        };
        if self.reduce_transparency || !self.hud_open {
            let _ = backdrop.hide();
            return;
        }
        let scale = if self.hud_hwnd != 0 {
            get_hwnd_dpi_scale(self.hud_hwnd).max(0.5)
        } else {
            1.0
        };
        let m = NANOARCHIVE_HUD_SHADOW_MARGIN_DIP;
        let region = BackdropRegion::new(
            m,
            m,
            NANOARCHIVE_HUD_CARD_WIDTH_DIP,
            hud_card_height_dip(self.hud_status),
            NANOARCHIVE_HUD_RADIUS_DIP,
        );
        let _ = backdrop.update_region(region, scale);
    }

    pub fn maybe_quit_standalone(&self) {
        if self.is_standalone && !self.archive_open && !self.wizard_open && !self.hud_open {
            self.archive_handle.quit();
        }
    }

    /// Opens an archive in Explorer view and automatically reveals the right-side Smart Extract
    /// drawer prefilled with its parent folder and user preferences.
    pub fn open_archive_smart_extract(&mut self, path: PathBuf) {
        let dest_dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_else(|| r"C:\".to_owned());
        let mode = if self.prefs.smart_extract_default {
            ExtractModeOption::Smart
        } else {
            ExtractModeOption::Subfolder
        };
        let conflict = ExtractConflictOption::from_pref(self.prefs.default_conflict_policy);
        let open_after = self.prefs.open_dest_after_extract;

        self.open_archive(path, None);
        self.archive_handle.update(move |state, _| {
            state.sidebar_visible = false;
            state.extract_panel.open = true;
            state.extract_panel.dest_dir = dest_dir;
            state.extract_panel.mode = mode;
            state.extract_panel.conflict = conflict;
            state.extract_panel.only_selected = false;
            state.extract_panel.open_after = open_after;
            state.extract_panel.active_task_id = None;
            state.extract_panel.status = None;
            state.extract_panel.progress = 0.0;
            state.extract_panel.current_file.clear();
            state.extract_panel.error_message = None;
        });
    }

    pub fn open_archive(&mut self, path: PathBuf, explicit_password: Option<String>) {
        let locale_tag = self.locale.code();
        let initial_pw = explicit_password.or_else(|| self.tab_passwords.get(&path).cloned());
        let mut used_pw = initial_pw.clone();
        let mut opened = open_archive(&path, initial_pw.as_deref(), locale_tag);

        if matches!(
            opened,
            Err(ArchiveError::PasswordRequired | ArchiveError::WrongPassword)
        ) && initial_pw.is_none()
            && self.prefs.auto_try_saved_passwords
        {
            for secret in self.vault.auto_try_secrets() {
                if let Ok(idx) = open_archive(&path, Some(&secret), locale_tag) {
                    used_pw = Some(secret);
                    opened = Ok(idx);
                    break;
                }
            }
        }

        match opened {
            Ok(mut index) => {
                let default_cp = Codepage::from_pref_index(self.prefs.default_codepage);
                if default_cp != Codepage::Auto {
                    redecode_index(&mut index, default_cp);
                }
                if let Some(pw) = used_pw {
                    self.tab_passwords.insert(path.clone(), pw);
                }
                let index_arc = Arc::new(index);
                self.index_cache.insert(Arc::clone(&index_arc));
                let tab_id = self.next_tab_id;
                self.next_tab_id += 1;
                let tab = build_tab_from_index(tab_id, &index_arc);
                self.record_recent(&index_arc);
                let recents = self.recents.clone();
                let show_tree = self.prefs.show_tree_sidebar && tab.tree_nodes.len() > 1;
                let path_str = path.to_string_lossy().into_owned();
                self.archive_handle.update(move |state, _| {
                    state.recents = recents;
                    state.dialog = ArchiveDialogState::None;
                    if let Some(existing_idx) = state
                        .tabs
                        .iter()
                        .position(|t| t.archive_path.eq_ignore_ascii_case(&path_str))
                    {
                        state.tabs[existing_idx] = tab;
                        state.active_tab = existing_idx;
                    } else {
                        state.tabs.push(tab);
                        state.active_tab = state.tabs.len() - 1;
                    }
                    state.mode = ArchiveWindowMode::Explorer;
                    state.sidebar_visible = show_tree;
                });
                self.show_archive_window();
            }
            Err(ArchiveError::PasswordRequired | ArchiveError::WrongPassword) => {
                let wrong = matches!(opened, Err(ArchiveError::WrongPassword));
                self.prompt_password(PendingPasswordOp::OpenArchive(path), wrong);
            }
            Err(ArchiveError::MissingVolume { missing_file, .. }) => {
                let title = file_name_str(&path);
                let path_str = path.to_string_lossy().into_owned();
                let tab_id = self.next_tab_id;
                self.next_tab_id += 1;
                self.archive_handle.update(move |state, _| {
                    state.tabs.push(ArchiveTabState {
                        id: tab_id,
                        title,
                        archive_path: path_str,
                        format_badge: "SPLIT".into(),
                        is_readonly: true,
                        missing_volume: Some(missing_file),
                        ..Default::default()
                    });
                    state.active_tab = state.tabs.len() - 1;
                    state.mode = ArchiveWindowMode::Explorer;
                });
                self.show_archive_window();
            }
            Err(err) => {
                let msg = err.to_string();
                let name = file_name_str(&path);
                self.archive_handle.update(move |state, _| {
                    state.dialog = ArchiveDialogState::TestReport {
                        archive_name: name,
                        passed: false,
                        checked_entries: 0,
                        total_bytes_label: "0 B".into(),
                        corrupted_items: vec![msg],
                        elapsed_ms: 0,
                    };
                });
                self.show_archive_window();
            }
        }
    }

    pub fn redecode_tab_codepage(&mut self, archive_path: &Path, cp_opt: ArchiveCodepageOption) {
        let Ok(cached) = self.archive_index(archive_path) else {
            return;
        };
        let mut updated = Arc::unwrap_or_clone(cached);
        redecode_index(&mut updated, ui_to_engine_codepage(cp_opt));
        let arc = Arc::new(updated);
        self.index_cache.insert(Arc::clone(&arc));
        let path_str = archive_path.to_string_lossy().into_owned();
        let rows = build_entry_rows(&arc);
        let tree = build_tree_nodes(&arc);
        let det_label = arc.detected_codepage.label().to_owned();
        self.archive_handle.update(move |state, _| {
            if let Some(tab) = state
                .tabs
                .iter_mut()
                .find(|t| t.archive_path.eq_ignore_ascii_case(&path_str))
            {
                tab.codepage = cp_opt;
                tab.detected_codepage_label = det_label;
                tab.entries = rows;
                tab.tree_nodes = tree;
            }
        });
    }

    pub fn refresh_vault_and_assoc(&self) {
        if self.headless {
            return;
        }
        let vault_items: Vec<VaultPasswordItem> = self
            .vault
            .load()
            .unwrap_or_default()
            .into_iter()
            .map(|e| VaultPasswordItem {
                id: e.id,
                label: e.label,
                masked_preview: "•".repeat(e.secret.chars().count().clamp(6, 16)),
                secret_preview: e.secret,
                revealed: false,
                use_count: 0,
            })
            .collect();
        let exts = if self.prefs.associated_extensions.is_empty() {
            DEFAULT_ARCHIVE_EXTENSIONS
                .iter()
                .map(|s| (*s).to_owned())
                .collect::<Vec<_>>()
        } else {
            self.prefs.associated_extensions.clone()
        };
        let assoc_chips: Vec<AssocExtChip> = win_assoc::query_association_status(&exts)
            .into_iter()
            .map(|st| AssocExtChip {
                label: st.extension.trim_start_matches('.').to_ascii_uppercase(),
                ext: st.extension,
                registered: st.registered_open_with,
                is_default: st.is_user_default,
            })
            .collect();
        self.archive_handle.update(move |state, _| {
            state.vault_items = vault_items;
            if !assoc_chips.is_empty() {
                state.assoc_chips = assoc_chips;
            }
        });
    }

    pub fn apply_preferences(&mut self, prefs: &NanoArchivePreferences) {
        self.prefs = prefs.clone();
        let show_tree = prefs.show_tree_sidebar;
        let parallel = prefs.max_parallel_tasks > 1;
        self.archive_handle.update(move |state, _| {
            state.sidebar_visible = show_tree;
            state.queue_parallel = parallel;
        });
        self.refresh_vault_and_assoc();
    }

    pub fn sync_appearance(&mut self, dark: bool, reduce_tp: bool, locale: UiLocale, tiled: bool) {
        self.dark = dark;
        self.reduce_transparency = reduce_tp;
        self.locale = locale;
        self.tiled_sidebar = tiled;
        self.archive_handle.update(move |state, _| {
            state.dark = dark;
            state.reduce_transparency = reduce_tp;
            state.locale = locale;
            state.tiled_sidebar = tiled;
        });
        self.wizard_handle.update(move |wiz, _| {
            wiz.dark = dark;
            wiz.reduce_transparency = reduce_tp;
            wiz.locale = locale;
        });
        self.hud_handle.update(move |hud, _| {
            hud.dark = dark;
            hud.reduce_transparency = reduce_tp;
            hud.locale = locale;
        });
        self.sync_hud_backdrop();
    }

    pub fn open_folder_destination(&self, dir: &Path) {
        self.build_open_folder_action(dir).execute();
    }

    fn build_open_folder_action(&self, dir: &Path) -> OpenFolderAction {
        OpenFolderAction {
            dir: dir.to_path_buf(),
            open_in_nanofiles: self.prefs.open_dest_in_nanofiles,
            runtime: self.runtime.as_ref().and_then(Weak::upgrade),
        }
    }

    pub fn shutdown(&mut self) {
        self.hud_backdrop = None;
        self.drop_target = None;
        self.wizard_drop_target = None;
        self.temp_edit.cleanup_all();
    }

    fn on_task_snapshot(
        &mut self,
        state: &mut NanoArchiveState,
        snap: TaskSnapshot,
    ) -> Option<OpenFolderAction> {
        let card = map_task_to_card(&snap);
        if let Some(existing) = state.queue.iter_mut().find(|c| c.task_id == card.task_id) {
            *existing = card;
        } else {
            state.queue.insert(0, card);
        }

        let mut open_action = None;

        if self.active_panel_task_id == Some(snap.task_id) {
            let status = match snap.state {
                TaskState::Queued | TaskState::Running => ProgressHudStatus::Running,
                TaskState::Paused => ProgressHudStatus::Paused,
                TaskState::Completed => ProgressHudStatus::Completed,
                TaskState::Cancelled | TaskState::Failed => ProgressHudStatus::Failed,
            };
            let out_dir = snap
                .output_path
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_default();
            state.extract_panel.progress = snap.progress_fraction();
            state.extract_panel.current_file = snap.current_entry.clone();
            state.extract_panel.speed_label = format_speed(snap.speed_bytes_per_sec);
            state.extract_panel.eta_label = format_eta(snap.eta_secs, self.locale);
            state.extract_panel.status = Some(status);
            if !out_dir.is_empty() {
                state.extract_panel.output_dir = out_dir;
            }
            state.extract_panel.error_message = snap.error_message.clone();

            if snap.state == TaskState::Completed
                && self.panel_open_after_extract
                && let Some(ref dest) = snap.output_path
            {
                open_action = Some(self.build_open_folder_action(dest));
            }
        }

        if self.active_hud_task_id == Some(snap.task_id) {
            let status = match snap.state {
                TaskState::Queued | TaskState::Running => ProgressHudStatus::Running,
                TaskState::Paused => ProgressHudStatus::Paused,
                TaskState::Completed => ProgressHudStatus::Completed,
                TaskState::Cancelled | TaskState::Failed => ProgressHudStatus::Failed,
            };
            let hud_kind = match snap.kind {
                TaskKind::Extract => ProgressHudKind::Extract,
                TaskKind::Compress | TaskKind::Edit => ProgressHudKind::Compress,
                TaskKind::Convert => ProgressHudKind::Convert,
                TaskKind::Test => ProgressHudKind::Test,
            };
            let progress = snap.progress_fraction();
            let current_file = snap.current_entry.clone();
            let speed_label = format_speed(snap.speed_bytes_per_sec);
            let eta_label = format_eta(snap.eta_secs, self.locale);
            let processed_items = snap.completed_items;
            let total_items = snap.total_items;
            let bytes = snap.total_bytes.max(snap.completed_bytes);
            let processed_bytes_label = if bytes > 0 {
                format_bytes(bytes)
            } else {
                String::new()
            };
            let out_dir = snap
                .output_path
                .as_ref()
                .map(|p| {
                    if p.is_dir() {
                        p.to_string_lossy().into_owned()
                    } else {
                        p.parent()
                            .unwrap_or(p)
                            .to_string_lossy()
                            .into_owned()
                    }
                })
                .unwrap_or_default();
            let err = snap.error_message.clone();
            let status_changed = self.hud_status != status;
            self.hud_status = status;
            self.hud_handle.update(move |hud, _| {
                hud.kind = hud_kind;
                hud.progress = progress;
                hud.current_file = current_file;
                hud.speed_label = speed_label;
                hud.eta_label = eta_label;
                hud.processed_items = processed_items;
                hud.total_items = total_items;
                hud.processed_bytes_label = processed_bytes_label;
                hud.status = status;
                if !out_dir.is_empty() {
                    hud.output_dir = out_dir;
                }
                hud.error_message = err;
            });
            if status_changed {
                self.sync_hud_backdrop();
            }
            if open_action.is_none()
                && snap.state == TaskState::Completed
                && snap.kind == TaskKind::Extract
                && self.prefs.open_dest_after_extract
                && let Some(ref dest) = snap.output_path
            {
                open_action = Some(self.build_open_folder_action(dest));
            }
        }

        open_action
    }

    fn record_recent(&mut self, index: &ArchiveIndex) {
        let path_str = index.archive_path.to_string_lossy().into_owned();
        self.recents
            .retain(|r| !r.path.eq_ignore_ascii_case(&path_str));
        let card = RecentArchiveCard {
            path: path_str,
            name: file_name_str(&index.archive_path),
            format_badge: index.format.badge().to_owned(),
            size_label: format_bytes(index.stats.archive_file_bytes),
            ratio_label: format!("{:.1}%", index.stats.savings_ratio() * 100.0),
            meta_label: index.detected_codepage.label().to_owned(),
            encrypted: index.stats.encrypted_count > 0 || index.stats.has_encrypted_headers,
        };
        self.recents.insert(0, card);
        self.recents.truncate(MAX_RECENTS);
    }
}

pub(super) struct OpenFolderAction {
    dir: PathBuf,
    open_in_nanofiles: bool,
    runtime: Option<Arc<ShellRuntime>>,
}

impl OpenFolderAction {
    pub(super) fn execute(self) {
        if self.open_in_nanofiles
            && let Some(rt) = self.runtime
            && rt.files_preferences().enabled
        {
            rt.open_files(Some(self.dir));
            return;
        }
        let dir = self.dir;
        let _ = std::thread::Builder::new()
            .name("nanoarchive-open-dir".into())
            .spawn(move || {
                let _ = shell_win32::open_path_safely(&dir);
            });
    }
}
