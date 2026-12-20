//! Unit tests for NanoFiles lazy lifecycle, model/breadcrumb/sidebar mapping,
//! ecosystem entry routing predicates, OLE drop effects, `--snap` scenes, and Spotlight file scan.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, Weak};

use rune::{App, AppSpec};
use shell_files::{
    ArchiveUri, BrowseLocation, FileEntry, KnownFolderInfo, KnownFolderKind, VolumeInfo, VolumeKind,
};
use shell_ui::UiLocale;
use shell_ui::files::{
    FilesEntryIconKind, FilesSidebarSectionKind, NANOFILES_DEFAULT_SIZE,
    NanoFilesState, QuickLookPreviewKind, files_view,
};
use shell_win32::{DropKeyState, FilesDropEffect, NanoFilesPreferences, SpotlightItemKind};

use super::controller::FilesWindowController;
use super::mapping::{
    build_breadcrumbs, build_sidebar_entries, format_file_size, format_unix_timestamp,
    map_file_entry,
};
use super::routing::{
    compute_drop_effect, should_route_dock_finder_to_files,
    should_route_radial_explorer_to_files, should_route_spotlight_to_files,
};
use super::scenes::{FILES_SCENES, apply_initial_scene};

fn make_test_controller(is_headless: bool) -> Arc<Mutex<FilesWindowController>> {
    let app = App::new(AppSpec::new(
        "NanoFiles-Test",
        NANOFILES_DEFAULT_SIZE,
        NanoFilesState::default,
        files_view,
    ));
    let ctrl = FilesWindowController::new(
        app.handle(),
        Weak::new(),
        NanoFilesPreferences::default(),
        UiLocale::ZhCn,
        true,
        false,
        false,
        is_headless,
    );
    Arc::new(Mutex::new(ctrl))
}

#[test]
fn lazy_lifecycle_starts_dormant_and_cleans_up_across_cycles() {
    let ctrl_arc = make_test_controller(true);
    let weak = Arc::downgrade(&ctrl_arc);
    {
        let ctrl = ctrl_arc.lock().unwrap();
        assert!(!ctrl.is_open(), "new controller must start closed");
        assert!(
            !ctrl.has_live_engine(),
            "new controller must not spawn engine/watcher/thumbnail threads before open"
        );
    }

    // Repeated open/close cycles in headless mode remain strictly zero-engine and leak-free.
    for _ in 0..5 {
        let mut ctrl = ctrl_arc.lock().unwrap();
        ctrl.open_window(&weak, Some(PathBuf::from(r"C:\Temp")));
        assert!(!ctrl.has_live_engine());
        ctrl.on_window_closed();
        assert!(!ctrl.is_open());
        assert!(!ctrl.has_live_engine());
    }
}

#[test]
fn maps_file_entries_breadcrumbs_and_four_section_sidebar() {
    let entry_file = FileEntry::new(
        PathBuf::from(r"C:\Users\Alex\Downloads\report.pdf"),
        "report.pdf".into(),
        false,
        false,
        Some(3_565_158),
        1_735_689_600,
        1_735_689_600,
        false,
        false,
        false,
    );
    let ui_with_ext = map_file_entry(&entry_file, UiLocale::ZhCn, true, None);
    assert_eq!(ui_with_ext.display_name, "report.pdf");
    assert_eq!(ui_with_ext.kind_label, "PDF");
    assert_eq!(ui_with_ext.size_label, "3.4 MB");
    assert_eq!(ui_with_ext.icon_kind, FilesEntryIconKind::Document);

    let ui_no_ext = map_file_entry(&entry_file, UiLocale::EnUs, false, None);
    assert_eq!(ui_no_ext.display_name, "report");

    let entry_dmg = FileEntry::new(
        PathBuf::from(r"C:\Users\Alex\Downloads\installer.dmg"),
        "installer.dmg".into(),
        false,
        false,
        Some(1024 * 1024 * 250),
        1_735_689_600,
        1_735_689_600,
        false,
        false,
        false,
    );
    let ui_dmg = map_file_entry(&entry_dmg, UiLocale::EnUs, true, None);
    assert_eq!(ui_dmg.icon_kind, FilesEntryIconKind::DiskImage);
    assert_eq!(format_file_size(None), "--");
    assert_eq!(format_unix_timestamp(0), "--");

    // Local breadcrumbs
    let local_crumbs = build_breadcrumbs(
        &BrowseLocation::Local(PathBuf::from(r"C:\Users\Alex\Downloads")),
        UiLocale::ZhCn,
    );
    assert_eq!(local_crumbs.len(), 4);
    assert_eq!(local_crumbs[0].label, "C:");
    assert_eq!(local_crumbs[3].label, "Downloads");

    // Archive penetration breadcrumbs
    let archive_crumbs = build_breadcrumbs(
        &BrowseLocation::Archive(ArchiveUri::new(
            PathBuf::from(r"C:\Temp\bundle.zip"),
            "assets/icons",
        )),
        UiLocale::EnUs,
    );
    assert!(
        archive_crumbs
            .iter()
            .any(|b| b.label == "bundle.zip" && b.is_archive_root)
    );
    assert_eq!(archive_crumbs.last().map(|b| b.label.as_str()), Some("icons"));

    // 4-group sidebar: Bookmarks, Cloud, Locations, Network
    let known = vec![KnownFolderInfo {
        id: "downloads".into(),
        kind: KnownFolderKind::Downloads,
        path: PathBuf::from(r"C:\Users\Alex\Downloads"),
    }];
    let volumes = vec![
        VolumeInfo {
            id: "onedrive".into(),
            label: "OneDrive".into(),
            path: PathBuf::from(r"C:\Users\Alex\OneDrive"),
            kind: VolumeKind::CloudDrive,
            total_bytes: 0,
            free_bytes: 0,
        },
        VolumeInfo {
            id: "c".into(),
            label: "Windows (C:)".into(),
            path: PathBuf::from(r"C:\"),
            kind: VolumeKind::LocalFixed,
            total_bytes: 500_000_000_000,
            free_bytes: 120_000_000_000,
        },
        VolumeInfo {
            id: "nas".into(),
            label: "NAS-Share".into(),
            path: PathBuf::from(r"\\NAS\Share"),
            kind: VolumeKind::Network,
            total_bytes: 0,
            free_bytes: 0,
        },
    ];
    let sidebar = build_sidebar_entries(
        &known,
        &volumes,
        &[r"D:\Workspace".to_owned()],
        UiLocale::ZhCn,
    );
    assert_eq!(
        sidebar
            .iter()
            .filter(|i| i.section == FilesSidebarSectionKind::Bookmarks)
            .count(),
        2
    );
    assert!(
        sidebar
            .iter()
            .any(|i| i.section == FilesSidebarSectionKind::Cloud && i.label == "OneDrive")
    );
    assert!(
        sidebar
            .iter()
            .any(|i| i.section == FilesSidebarSectionKind::Locations && i.badge.is_some())
    );
    assert!(
        sidebar
            .iter()
            .any(|i| i.section == FilesSidebarSectionKind::Network && i.label == "NAS-Share")
    );
}

#[test]
fn ecosystem_entry_routing_respects_master_and_per_entry_switches() {
    let mut prefs = NanoFilesPreferences::default();
    assert!(should_route_dock_finder_to_files(&prefs));
    assert!(should_route_radial_explorer_to_files(&prefs));
    assert!(should_route_spotlight_to_files(&prefs));
    assert!(prefs.intercept_win_e, "Win+E takeover must default to true");

    prefs.intercept_dock_finder = false;
    assert!(!should_route_dock_finder_to_files(&prefs));
    assert!(should_route_radial_explorer_to_files(&prefs));

    prefs.intercept_radial_explorer = false;
    assert!(!should_route_radial_explorer_to_files(&prefs));

    prefs.index_for_spotlight = false;
    assert!(!should_route_spotlight_to_files(&prefs));

    // Master switch off disables all NanoFiles routes regardless of individual toggles.
    prefs.intercept_dock_finder = true;
    prefs.intercept_radial_explorer = true;
    prefs.index_for_spotlight = true;
    prefs.enabled = false;
    assert!(!should_route_dock_finder_to_files(&prefs));
    assert!(!should_route_radial_explorer_to_files(&prefs));
    assert!(!should_route_spotlight_to_files(&prefs));
}

#[test]
fn ole_drop_effect_and_snap_scenes_are_deterministic() {
    let all = 1 | 2;
    assert_eq!(
        compute_drop_effect(DropKeyState::default(), all, true),
        FilesDropEffect::Copy
    );
    assert_eq!(
        compute_drop_effect(
            DropKeyState {
                ctrl: false,
                shift: true,
                alt: false,
            },
            all,
            false
        ),
        FilesDropEffect::OptimizedMove
    );
    assert_eq!(
        compute_drop_effect(
            DropKeyState {
                ctrl: true,
                shift: false,
                alt: false,
            },
            all,
            false
        ),
        FilesDropEffect::Copy
    );

    assert_eq!(FILES_SCENES.len(), 22);
    let mut st = NanoFilesState::default();
    apply_initial_scene(&mut st, "files-columns-light");
    assert!(
        !st.dark
            && !st.reduce_transparency
            && st.view_mode == shell_ui::files::FilesViewMode::Columns
    );
    assert!(matches!(
        st.inline_preview.as_ref().map(|(_, k)| k),
        Some(QuickLookPreviewKind::Image(Some(_), 1920, 1200))
    ));
    apply_initial_scene(&mut st, "files-columns-rt");
    assert!(
        st.dark
            && st.reduce_transparency
            && st.view_mode == shell_ui::files::FilesViewMode::Columns
    );
    apply_initial_scene(&mut st, "files-columns-text-dark");
    assert!(matches!(
        st.inline_preview.as_ref().map(|(_, k)| k),
        Some(QuickLookPreviewKind::Text { .. })
    ));
    apply_initial_scene(&mut st, "files-context-archive-enabled");
    assert!(st.archive_enabled && st.context_menu.open);
    apply_initial_scene(&mut st, "files-context-archive-disabled");
    assert!(!st.archive_enabled && st.context_menu.open);
    apply_initial_scene(&mut st, "files-light");
    assert!(!st.dark && !st.reduce_transparency && !st.quick_look.visible);
    assert!(!st.shelf_items.is_empty());

    apply_initial_scene(&mut st, "files-rt");
    assert!(st.dark && st.reduce_transparency);

    apply_initial_scene(&mut st, "files-quicklook-dark");
    assert!(st.dark && !st.reduce_transparency && st.quick_look.visible);
    assert!(matches!(
        st.quick_look.preview_kind,
        QuickLookPreviewKind::Image(Some(_), 1536, 1024)
    ));
    assert_eq!(st.quick_look.kind_label, "PNG");
    assert_eq!(st.quick_look.size_label, "1.6 MB");

    apply_initial_scene(&mut st, "files-multitab-dark");
    assert!(st.dark);
    assert_eq!(st.primary_pane.tabs.len(), 2);
    apply_initial_scene(&mut st, "files-home-light");
    assert!(st.active_tab().unwrap().is_home);
    assert_eq!(st.open_toolbar_menu, None);
}

#[test]
fn spotlight_common_dir_search_bounds_results_and_matches_files_and_folders() {
    let root = std::env::temp_dir().join(format!(
        "nanofiles_spotlight_search_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("NanoReportFolder")).unwrap();
    for i in 0..8 {
        std::fs::write(root.join(format!("nanoreport_{i}.txt")), b"hello").unwrap();
    }

    // Query shorter than 2 characters yields zero results.
    assert!(
        crate::spotlight::search_user_common_dirs_in(std::slice::from_ref(&root), "n", 6, true)
            .is_empty()
    );

    let hits = crate::spotlight::search_user_common_dirs_in(
        std::slice::from_ref(&root),
        "nanoreport",
        6,
        true,
    );
    assert_eq!(hits.len(), 6);
    assert!(hits.iter().any(|h| h.kind == SpotlightItemKind::Folder));
    assert!(hits.iter().any(|h| h.kind == SpotlightItemKind::File));

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn independent_windows_keep_their_tabs_and_follow_focus_after_close() {
    use super::instances;
    let primary = make_test_controller(true);
    let first = make_test_controller(true);
    let second = make_test_controller(true);
    let fallback = Arc::downgrade(&primary);
    instances::register("test-first", &first);
    instances::register("test-second", &second);
    assert!(instances::preferred(&fallback).ptr_eq(&Arc::downgrade(&second)));
    let extra = BrowseLocation::Local(PathBuf::from(r"C:\Work"));
    first.lock().unwrap().append_tab(0, extra);
    assert_eq!(first.lock().unwrap().panes[0].tabs.len(), 2);
    assert_eq!(second.lock().unwrap().panes[0].tabs.len(), 1);
    instances::focus("test-first");
    assert!(instances::preferred(&fallback).ptr_eq(&Arc::downgrade(&first)));
    instances::unregister("test-first");
    assert!(instances::preferred(&fallback).ptr_eq(&Arc::downgrade(&second)));
    instances::unregister("test-second");
    assert!(instances::preferred(&fallback).ptr_eq(&fallback));
}

#[test]
fn tab_reorder_preserves_selection_and_pending_select_highlights_target() {
    let ctrl_arc = make_test_controller(true);
    let weak = Arc::downgrade(&ctrl_arc);
    let mut state = NanoFilesState::default();

    {
        let mut ctrl = ctrl_arc.lock().unwrap();
        use shell_ui::files::FilesAction;
        ctrl.handle_action(FilesAction::NewTab(0), &mut state, &weak);
        ctrl.handle_action(FilesAction::NewTab(0), &mut state, &weak);
        let id = state.active_tab().unwrap().id;
        let target = state.primary_pane.tabs[0].id;
        ctrl.handle_action(FilesAction::ReorderTab { id, target }, &mut state, &weak);
        assert_eq!(state.primary_pane.active_tab, 0);
        assert_eq!(state.active_tab().unwrap().id, id);
        ctrl.handle_action(FilesAction::CloseTab(0, 1), &mut state, &weak);
        assert_eq!(state.primary_pane.tabs.len(), 2);

        // Pending selection reconciles case-insensitively and highlights the newly created/revealed file.
        let target = PathBuf::from(r"C:\Temp\demo-note.txt");
        let tab = ctrl.panes[0].current_mut().unwrap();
        tab.location = BrowseLocation::Local(PathBuf::from(r"C:\Temp"));
        tab.raw_entries = vec![
            FileEntry::new(
                PathBuf::from(r"C:\Temp\alpha.txt"),
                "alpha.txt".into(),
                false,
                false,
                Some(12),
                100,
                100,
                false,
                false,
                false,
            ),
            FileEntry::new(
                target.clone(),
                "demo-note.txt".into(),
                false,
                false,
                Some(0),
                200,
                200,
                false,
                false,
                false,
            ),
        ];
        let consumed = tab.reconcile_selection(Some(&PathBuf::from(r"c:\temp\DEMO-NOTE.TXT")), false);
        assert!(consumed);
        assert_eq!(tab.selected_paths, vec![target]);
        assert_eq!(tab.last_anchor_index, Some(1));
    }
}

#[test]
fn shell_handoff_requires_the_active_directory_and_every_selected_item() {
    use super::workspace::PendingOpen;
    use shell_files::DirSnapshot;

    let controller = make_test_controller(true);
    let mut ctrl = controller.lock().unwrap();
    let mut state = NanoFilesState::default();
    ctrl.is_open = true;
    let location = BrowseLocation::Local(PathBuf::from(r"C:\Work"));
    let mut snapshot = DirSnapshot::empty(42, location.clone());
    for (name, is_dir) in [("keep.txt", false), ("文件", true), ("Demo.zip", false)] {
        snapshot.entries.push(FileEntry::new(
            PathBuf::from(r"C:\Work").join(name),
            name.into(), is_dir, false, None, 0, 0, false, false, false,
        ));
    }
    let (reply, result) = std::sync::mpsc::sync_channel(1);
    ctrl.pending_open = Some(PendingOpen {
        generation: 42,
        location: location.clone(),
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(4),
        selection: vec![r"C:\Work\DEMO.zip".into(), r"C:\Work\文件".into()],
        reply,
    });
    ctrl.apply_dir_snapshot(snapshot.clone(), false, &mut state);
    assert_eq!(ctrl.panes[0].tabs.len(), 2);
    let tab = state.active_tab().unwrap();
    assert_eq!(tab.selected_ids, [r"C:\Work\文件", r"C:\Work\Demo.zip"]);
    assert_eq!(tab.focused_index, Some(1));
    assert_eq!(result.try_recv(), Err(std::sync::mpsc::TryRecvError::Empty));
    let mut rt = rune::Runtime::new(state, files_view, NANOFILES_DEFAULT_SIZE, rune::Env::new(false, 1.0));
    rt.frame(0.0);
    assert_eq!(result.try_recv(), Ok(true));

    let (reply, result) = std::sync::mpsc::sync_channel(1);
    ctrl.pending_open = Some(PendingOpen {
        generation: 43,
        location,
        deadline: std::time::Instant::now() + std::time::Duration::from_secs(4),
        selection: vec![r"C:\Work\missing.txt".into()],
        reply,
    });
    snapshot.generation = 43;
    let mut state = NanoFilesState::sample_state(false, false, false);
    ctrl.apply_dir_snapshot(snapshot, false, &mut state);
    assert_eq!(ctrl.panes[0].tabs.len(), 2);
    assert!(state.active_tab().unwrap().pending_reveal.is_none());
    assert_eq!(result.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
}

#[test]
fn expired_shell_open_does_not_create_a_window_or_reuse_an_old_generation() {
    use super::workspace::PendingOpen;
    let controller = make_test_controller(true);
    let mut ctrl = controller.lock().unwrap();
    ctrl.panes[0].tabs[0].generation = 1;
    ctrl.panes[0].tabs[0].search_generation = 1;
    ctrl.on_window_closed();
    assert_eq!(ctrl.panes[0].tabs[0].generation, 0);
    assert_eq!(ctrl.panes[0].tabs[0].search_generation, 0);
    let (reply, result) = std::sync::mpsc::sync_channel(1);
    let location = BrowseLocation::Local(PathBuf::from(r"C:\Test"));
    ctrl.pending_open = Some(PendingOpen {
        generation: 1,
        location: location.clone(),
        deadline: std::time::Instant::now(),
        selection: Vec::new(),
        reply,
    });
    let mut state = NanoFilesState::default();
    ctrl.apply_dir_snapshot(shell_files::DirSnapshot::empty(1, location), false, &mut state);
    assert!(!ctrl.is_open());
    assert!(state.active_tab().is_none());
    assert_eq!(result.try_recv(), Err(std::sync::mpsc::TryRecvError::Disconnected));
}

#[test]
fn opening_folder_does_not_overwrite_fast_engine_events_with_stale_loading_snapshot() {
    let dir = std::env::temp_dir().join(format!("nf-race-open-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("hello.txt"), "ok").unwrap();

    let ctrl_arc = make_test_controller(false);
    let weak = Arc::downgrade(&ctrl_arc);
    let mut state = NanoFilesState::default();
    {
        let mut ctrl = ctrl_arc.lock().unwrap();
        ctrl.open_window(&weak, Some(dir.clone()));
        // Known folders must already be seeded synchronously before VolumesRefreshed even arrives.
        assert!(
            !ctrl.known_folders.is_empty(),
            "known_folders should be populated synchronously on open"
        );
    }

    // Wait for both refresh_volumes() and navigate(dir) worker jobs to finish and enqueue events.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    loop {
        {
            let mut ctrl = ctrl_arc.lock().unwrap();
            ctrl.drain_engine_events(&mut state, &weak);
            // Simulate the queued UI closure running *after* wake_cb already drained events:
            // rebuilding the snapshot from live controller state must preserve bookmarks & entries.
            ctrl.build_ui_sync_snapshot().apply_to(&mut state);
        }
        let has_bookmarks = state
            .sidebar_items
            .iter()
            .any(|it| it.section == FilesSidebarSectionKind::Bookmarks);
        let loaded = state
            .active_tab()
            .is_some_and(|tab| !tab.loading && tab.entries.iter().any(|e| e.name == "hello.txt"));
        if has_bookmarks && loaded {
            break;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "expected bookmarks and directory listing to settle; bookmarks={has_bookmarks}, loading={:?}",
            state.active_tab().map(|t| (t.loading, t.entries.len()))
        );
        std::thread::sleep(std::time::Duration::from_millis(15));
    }

    ctrl_arc.lock().unwrap().on_window_closed();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn quick_access_ranks_visits_and_filtered_selection_stays_visible() {
    use shell_ui::files::{FilesAction, FilesFilter};

    let ctrl = make_test_controller(true);
    let weak = Arc::downgrade(&ctrl);
    let mut ctrl = ctrl.lock().unwrap();
    let mut state = NanoFilesState::default();
    ctrl.visits = [r"C:\A", r"C:\B", r"C:\C", r"C:\D", r"C:\E", r"c:\b\", r"C:\F"]
        .map(str::to_owned).to_vec();
    let location = BrowseLocation::Local(PathBuf::from(r"C:\Work"));
    let tab = ctrl.panes[0].current_mut().unwrap();
    tab.location = location.clone();
    tab.generation = 99;
    let mut snapshot = shell_files::DirSnapshot::empty(99, location);
    for (name, is_dir) in [("notes.txt", false), ("Documents", true), ("image.png", false)] {
        snapshot.entries.push(FileEntry::new(
            PathBuf::from(r"C:\Work").join(name),
            name.into(), is_dir, false, None, 0, 0, false, false, false,
        ));
    }
    ctrl.apply_dir_snapshot(snapshot.clone(), false, &mut state);
    ctrl.apply_dir_snapshot(snapshot, false, &mut state);
    assert_eq!(state.quick_access, [r"C:\B", r"C:\Work", r"C:\A", r"C:\C", r"C:\D"]);
    assert_eq!(ctrl.visits.len(), 8);
    ctrl.handle_action(FilesAction::SetFilter(FilesFilter::Files), &mut state, &weak);
    ctrl.handle_action(FilesAction::SelectAll(0), &mut state, &weak);
    assert_eq!(state.active_tab().unwrap().selected_ids, [r"C:\Work\notes.txt", r"C:\Work\image.png"]);
    ctrl.handle_action(FilesAction::InvertSelection(0), &mut state, &weak);
    assert!(state.active_tab().unwrap().selected_ids.is_empty());
    ctrl.handle_action(FilesAction::SetFilter(FilesFilter::Folders), &mut state, &weak);
    ctrl.handle_action(FilesAction::InvertSelection(0), &mut state, &weak);
    assert_eq!(state.active_tab().unwrap().selected_ids, [r"C:\Work\Documents"]);
    for action in [FilesAction::ToggleQuickAccess, FilesAction::ToggleExtensions,
        FilesAction::ToggleCheckboxes, FilesAction::ToggleCompactRows, FilesAction::ToggleHiddenFiles] {
        ctrl.handle_action(action, &mut state, &weak);
    }
    let mut reopened = NanoFilesState::default();
    ctrl.build_ui_sync_snapshot().apply_to(&mut reopened);
    assert!(reopened.item_checkboxes && reopened.compact_rows && reopened.show_hidden_files);
    assert!(!reopened.show_quick_access && !reopened.show_extensions);
}

#[test]
fn sidebar_preferences_round_trip_and_groups_keep_their_paths() {
    use shell_ui::files::FilesAction;
    let ctrl = make_test_controller(true);
    let weak = Arc::downgrade(&ctrl);
    let mut ctrl = ctrl.lock().unwrap();
    let mut state = NanoFilesState::default();
    ctrl.panes[0].current_mut().unwrap().location = BrowseLocation::Local(PathBuf::from(r"C:\Work"));
    for action in [
        FilesAction::ToggleShowDropShelf,
        FilesAction::ToggleShowBookmarks,
        FilesAction::ToggleShowLocations,
        FilesAction::ToggleConfirmEjectDisk,
        FilesAction::SetSidebarOnRight(true),
        FilesAction::AddSidebarGroup("  Projects  ".into()),
    ] {
        ctrl.handle_action(action, &mut state, &weak);
    }
    let id = state.custom_sidebar_groups[0].id.clone();
    for _ in 0..2 {
        ctrl.handle_action(FilesAction::AddCurrentFolderToGroup(id.clone()), &mut state, &weak);
    }
    let mut reopened = NanoFilesState::default();
    ctrl.build_ui_sync_snapshot().apply_to(&mut reopened);
    assert!(!reopened.show_drop_shelf && !reopened.show_bookmarks_section);
    assert!(!reopened.show_locations_section && !reopened.confirm_eject_disk);
    assert!(reopened.sidebar_on_right);
    assert_eq!(reopened.custom_sidebar_groups[0].title, "Projects");
    assert_eq!(reopened.custom_sidebar_groups[0].paths, [r"C:\Work"]);
    ctrl.handle_action(FilesAction::RemoveSidebarGroup(id), &mut reopened, &weak);
    assert!(reopened.custom_sidebar_groups.is_empty());
}

#[test]
fn default_home_and_cloud_shortcuts_respect_preferences_and_local_roots() {
    use shell_ui::files::FilesAction;
    let prefs = NanoFilesPreferences::default();
    assert_eq!(super::routing::startup_location(prefs.startup_location), BrowseLocation::Home);
    assert_eq!(super::routing::startup_location(99), BrowseLocation::Home);
    let mounted = VolumeInfo {
        id: "quark".into(), label: "夸克网盘 (Q:)".into(), path: PathBuf::from(r"Q:\"),
        kind: VolumeKind::CloudDrive, total_bytes: 0, free_bytes: 0,
    };
    let empty_items = build_sidebar_entries(&[], &[], &[], UiLocale::ZhCn);
    assert!(empty_items.iter().all(|it| it.section == FilesSidebarSectionKind::Network));
    let items = build_sidebar_entries(&[], &[mounted], &[], UiLocale::ZhCn);
    let cloud_items: Vec<_> = items
        .iter()
        .filter(|it| it.section == FilesSidebarSectionKind::Cloud)
        .collect();
    assert_eq!(cloud_items.len(), 1);
    assert_eq!(cloud_items[0].path, r"Q:\");
    let ctrl = make_test_controller(true);
    let mut state = NanoFilesState::default();
    ctrl.lock().unwrap().handle_action(FilesAction::ToggleCloud, &mut state, &Arc::downgrade(&ctrl));
    assert!(!state.show_cloud);
    assert!(!ctrl.lock().unwrap().prefs.show_cloud);
}

#[test]
fn cross_window_drop_copies_and_moves_to_the_drawn_folder_at_target_scale() {
    use rune::{Env, Runtime};
    use windows::Win32::Foundation::POINT;
    use super::windows::{deliver_drop, valid_transfer};

    let root = std::env::temp_dir().join(format!("nf-drop-{}-{}", std::process::id(),
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()));
    let dest = root.join("target");
    let folder = dest.join("child");
    std::fs::create_dir_all(&folder).unwrap();
    let source = make_test_controller(true);
    let target = make_test_controller(true);
    let mut state = NanoFilesState::sample_state(false, false, false);
    let entry = &mut state.active_tab_mut().unwrap().entries[2];
    assert!(entry.is_dir);
    entry.path = folder.to_string_lossy().into_owned();
    {
        let mut ctrl = target.lock().unwrap();
        ctrl.engine = Some(shell_files::FilesEngine::new(None).unwrap());
        ctrl.hwnd = 42;
        ctrl.is_open = true;
        ctrl.drop_bounds = state.drop_bounds.clone();
        ctrl.panes[0].current_mut().unwrap().location = BrowseLocation::Local(dest.clone());
    }
    let scale = 1.5;
    let mut rt = Runtime::new(state, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, scale));
    rt.frame(0.0);
    rt.frame(0.016);
    let (x, y) = rt.find("nanofiles-row-p0-2").unwrap();
    let point = POINT { x: (x * scale).round() as i32, y: (y * scale).round() as i32 };
    for (name, moving) in [("copy.txt", false), ("move.txt", true)] {
        let src = root.join(name);
        std::fs::write(&src, name).unwrap();
        assert!(deliver_drop(vec![source.clone(), target.clone()], &Arc::downgrade(&source),
            42, point, &[src.to_string_lossy().into_owned()], moving));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while std::fs::read_to_string(folder.join(name)).as_deref().ok() != Some(name) {
            assert!(std::time::Instant::now() < deadline, "drop did not reach {folder:?}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(src.exists(), !moving);
    }
    assert!(!valid_transfer(std::slice::from_ref(&dest), &folder, false));
    assert!(!valid_transfer(std::slice::from_ref(&folder), &dest, true));
    source.lock().unwrap().on_window_closed();
    assert!(target.lock().unwrap().is_open());
    std::fs::remove_dir_all(root).unwrap();
}

#[test]
fn context_click_and_ole_drop_share_the_live_shelf_at_scaled_coordinates() {
    use rune::{Env, Runtime};
    use shell_win32::FilesDropEvent;

    let controller = make_test_controller(true);
    let weak = Arc::downgrade(&controller);
    let mut controller = controller.lock().unwrap();
    controller.engine = Some(shell_files::FilesEngine::new(None).unwrap());
    let mut state = NanoFilesState::sample_state(false, false, false);
    state.sidebar_on_right = true;
    controller.drop_bounds = state.drop_bounds.clone();
    let queue = Arc::new(Mutex::new(Vec::new()));
    let sink = queue.clone();
    state.on_action = Some(Arc::new(move |action| sink.lock().unwrap().push(action)));
    let scale = 1.5;
    let mut rt = Runtime::new(state, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, scale));
    rt.frame(0.0);
    let mut dispatch = |rt: &mut Runtime<NanoFilesState>| {
        // Rune calls the pointer handlers during the next frame, then the host drains actions.
        rt.frame(1.0 / 60.0);
        let actions = std::mem::take(&mut *queue.lock().unwrap());
        rt.update(|state, _| {
            for action in actions {
                controller.handle_action(action, state, &weak);
            }
        });
        rt.frame(1.0 / 60.0);
    };
    let first = rt.state.active_tab().unwrap().entries[0].path.clone();
    let (x, y) = rt.find("nanofiles-row-p0-0").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    dispatch(&mut rt);
    let (x, y) = rt.find("nf-ctx-item-add-shelf").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    dispatch(&mut rt);
    assert_eq!(rt.state.shelf_items[0].path, first);

    let (x, y) = rt.find("nanofiles-shelf-item-0").unwrap();
    let attachment = std::env::current_exe().unwrap();
    let effect = controller.handle_ole_drop_event(FilesDropEvent::Drop {
        client_x_px: (x * scale).round() as i32,
        client_y_px: (y * scale).round() as i32,
        allowed_effects: 3,
        keys: DropKeyState { shift: true, ..Default::default() },
        files: vec![PathBuf::from(&first), attachment.clone()],
    });
    assert_eq!(effect, FilesDropEffect::Copy);
    let items = controller.engine.as_ref().unwrap().shelf().items();
    assert_eq!(items.len(), 2);
    assert_eq!(items[1].path, attachment);
}

#[test]
fn shelf_commands_target_staged_file_even_when_pane_has_another_selection() {
    use shell_ui::files::{FilesAction, FilesContextCommand, FilesDialogState};
    let ctrl = make_test_controller(true);
    let weak = Arc::downgrade(&ctrl);
    let mut ctrl = ctrl.lock().unwrap();
    let mut state = NanoFilesState::default();
    let dir = std::env::temp_dir().join(format!("nanofiles-shelf-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let target = dir.join("staged.txt");
    let renamed = dir.join("renamed.txt");
    let other = dir.join("other.txt");
    std::fs::write(&target, "sample").unwrap();
    ctrl.engine = Some(shell_files::FilesEngine::new(None).unwrap());
    ctrl.panes[0].current_mut().unwrap().selected_paths = vec![other.clone()];
    let paths = vec![target.to_string_lossy().into_owned()];
    ctrl.handle_action(FilesAction::ShelfDropPaths(paths.clone()), &mut state, &weak);
    assert_eq!(state.shelf_items[0].name, "staged.txt");
    let action = |command| FilesAction::ContextCommand { pane: 0, paths: paths.clone(), command };
    ctrl.handle_action(action(FilesContextCommand::Copy), &mut state, &weak);
    assert_eq!(ctrl.clipboard_paths, std::slice::from_ref(&target));
    ctrl.handle_action(action(FilesContextCommand::QuickLook), &mut state, &weak);
    assert_eq!(state.quick_look.path, paths[0]);
    ctrl.handle_action(FilesAction::CloseQuickLook, &mut state, &weak);
    ctrl.prefs.confirm_permanent_delete = true;
    ctrl.handle_action(action(FilesContextCommand::Delete { permanent: true }), &mut state, &weak);
    assert!(matches!(&state.dialog, FilesDialogState::ConfirmDelete { paths: requested, .. } if requested == &paths));
    ctrl.handle_action(FilesAction::CancelDialog, &mut state, &weak);
    ctrl.handle_action(action(FilesContextCommand::Rename), &mut state, &weak);
    assert_eq!(state.new_folder_edit.text, "staged.txt");
    ctrl.handle_action(FilesAction::CommitInlineRename(0, paths[0].clone(), "renamed.txt".into()), &mut state, &weak);
    assert_eq!(state.shelf_items[0].name, "renamed.txt");
    assert_eq!(ctrl.panes[0].current().unwrap().selected_paths, [other]);
    ctrl.handle_action(FilesAction::ShelfRemove(renamed.to_string_lossy().into_owned()), &mut state, &weak);
    assert!(state.shelf_items.is_empty());
    assert_eq!(std::fs::read_to_string(&renamed).unwrap(), "sample");
    std::fs::remove_file(renamed).unwrap();
    std::fs::remove_dir(dir).unwrap();
}

#[test]
fn outbound_drag_blocks_self_and_recursive_drops_and_prunes_moved_shelf_items() {
    use super::workspace::can_drop_paths_into_dir;
    use shell_ui::files::FilesAction;
    use shell_win32::FilesDropEvent;

    assert!(!can_drop_paths_into_dir(
        &[PathBuf::from(r"C:\Work\a.txt")],
        std::path::Path::new(r"C:\Work"),
    ));
    assert!(!can_drop_paths_into_dir(
        &[PathBuf::from(r"C:\Work\Sub")],
        std::path::Path::new(r"C:\Work\Sub"),
    ));
    assert!(!can_drop_paths_into_dir(
        &[PathBuf::from(r"C:\Work\Sub")],
        std::path::Path::new(r"C:\Work\Sub\Deep"),
    ));
    assert!(can_drop_paths_into_dir(
        &[PathBuf::from(r"C:\Work\Sub")],
        std::path::Path::new(r"C:\Work\Sub2"),
    ));
    assert!(can_drop_paths_into_dir(
        &[PathBuf::from(r"C:\Work\a.txt")],
        std::path::Path::new(r"D:\Archive"),
    ));

    let ctrl_arc = make_test_controller(true);
    let weak = Arc::downgrade(&ctrl_arc);
    let mut ctrl = ctrl_arc.lock().unwrap();
    let state = NanoFilesState::sample_state(false, false, false);
    ctrl.drop_bounds = state.drop_bounds.clone();
    ctrl.engine = Some(shell_files::FilesEngine::new(None).unwrap());

    let mut rt = rune::Runtime::new(
        state,
        files_view,
        NANOFILES_DEFAULT_SIZE,
        rune::Env::new(false, 1.0),
    );
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let (sx, sy) = rt.find("nanofiles-drop-shelf").unwrap();
    let (px, py) = rt.find("nanofiles-pane-0").unwrap();
    assert!(ctrl.drop_bounds.over_shelf([sx, sy]));
    assert_eq!(ctrl.drop_bounds.pane_at([px, py]), Some(0));
    let src_dir = PathBuf::from(r"C:\Work");
    ctrl.panes[0].current_mut().unwrap().location = BrowseLocation::Local(src_dir.clone());

    // Dragging a shelf item over the Drop Shelf itself returns None.
    ctrl.drop_bounds
        .set_outbound_drag(vec![src_dir.join("a.txt")], true);
    let shelf_self = ctrl.handle_ole_drop_event(FilesDropEvent::DragOver {
        client_x_px: sx.round() as i32,
        client_y_px: sy.round() as i32,
        keys: DropKeyState::default(),
        allowed_effects: 3,
    });
    assert_eq!(shelf_self, FilesDropEffect::None);

    // Dragging a file from C:\Work over the pane showing C:\Work returns None (no self-copy).
    ctrl.drop_bounds
        .set_outbound_drag(vec![src_dir.join("a.txt")], false);
    let pane_self = ctrl.handle_ole_drop_event(FilesDropEvent::DragOver {
        client_x_px: px.round() as i32,
        client_y_px: py.round() as i32,
        keys: DropKeyState::default(),
        allowed_effects: 3,
    });
    assert_eq!(pane_self, FilesDropEffect::None);

    // Dragging a file from another folder over C:\Work is allowed.
    ctrl.drop_bounds
        .set_outbound_drag(vec![PathBuf::from(r"D:\Other\b.txt")], false);
    let pane_cross = ctrl.handle_ole_drop_event(FilesDropEvent::DragOver {
        client_x_px: px.round() as i32,
        client_y_px: py.round() as i32,
        keys: DropKeyState::default(),
        allowed_effects: 3,
    });
    assert_eq!(pane_cross, FilesDropEffect::Copy);
    ctrl.drop_bounds.clear_outbound_drag();

    // Post-move completion prunes moved-away shelf paths that no longer exist on disk.
    let dir = std::env::temp_dir().join(format!("nanofiles-move-prune-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let kept = dir.join("kept.txt");
    let gone = dir.join("moved_out.txt");
    std::fs::write(&kept, "still here").unwrap();
    let mut ui_state = NanoFilesState::default();
    let shelf_paths = vec![
        kept.to_string_lossy().into_owned(),
        gone.to_string_lossy().into_owned(),
    ];
    ctrl.handle_action(FilesAction::ShelfDropPaths(shelf_paths.clone()), &mut ui_state, &weak);
    assert_eq!(ui_state.shelf_items.len(), 2);

    ctrl.handle_action(
        FilesAction::OutboundDragEnded {
            paths: shelf_paths,
            from_shelf: true,
            moved: true,
        },
        &mut ui_state,
        &weak,
    );
    assert_eq!(ui_state.shelf_items.len(), 1);
    assert_eq!(ui_state.shelf_items[0].name, "kept.txt");

    let _ = std::fs::remove_file(kept);
    let _ = std::fs::remove_dir(dir);
}

#[test]
fn cut_state_and_permanent_delete_dont_ask_again_sync_with_controller() {
    use shell_ui::files::{FilesAction, FilesDialogState};

    let ctrl_arc = make_test_controller(true);
    let weak = Arc::downgrade(&ctrl_arc);
    let mut ctrl = ctrl_arc.lock().unwrap();
    let mut state = NanoFilesState::sample_state(false, false, false);
    let target = r"C:\Work\sample.txt".to_owned();

    ctrl.copy_paths(vec![PathBuf::from(&target)], true, &mut state);
    assert_eq!(state.cut_paths, vec![target.clone()]);

    ctrl.handle_action(FilesAction::ClearCut, &mut state, &weak);
    assert!(state.cut_paths.is_empty());

    ctrl.copy_paths(vec![PathBuf::from(&target)], true, &mut state);
    assert_eq!(state.cut_paths, vec![target.clone()]);
    ctrl.copy_paths(vec![PathBuf::from(&target)], false, &mut state);
    assert!(state.cut_paths.is_empty());

    assert!(ctrl.prefs.confirm_permanent_delete);
    ctrl.request_delete(vec![PathBuf::from(&target)], true, &mut state);
    assert!(matches!(
        state.dialog,
        FilesDialogState::ConfirmDelete {
            permanent: true,
            dont_ask_again: false,
            ..
        }
    ));
    ctrl.handle_action(
        FilesAction::ConfirmDelete {
            dont_ask_again: true,
        },
        &mut state,
        &weak,
    );
    assert!(!ctrl.prefs.confirm_permanent_delete);
    assert_eq!(state.dialog, FilesDialogState::None);
}

#[test]
fn sidebar_always_exposes_network_root_and_disk_usage_metadata() {
    let volumes = vec![shell_files::VolumeInfo {
        id: "C".into(),
        label: "Windows (C:)".into(),
        path: PathBuf::from(r"C:\"),
        kind: shell_files::VolumeKind::LocalFixed,
        total_bytes: 500 * 1024 * 1024 * 1024,
        free_bytes: 150 * 1024 * 1024 * 1024,
    }];
    let entries = build_sidebar_entries(&[], &volumes, &[], UiLocale::ZhCn);
    let net_root = entries
        .iter()
        .find(|e| e.id == "net-root")
        .expect("network root always present");
    assert_eq!(net_root.path, shell_files::NETWORK_LOCATION_URI);
    assert_eq!(net_root.section, shell_ui::files::FilesSidebarSectionKind::Network);

    let c_vol = entries
        .iter()
        .find(|e| e.id == "vol-C")
        .expect("C volume entry");
    let usage = c_vol.disk_usage.as_ref().expect("disk usage populated");
    assert_eq!(usage.used_percent(), 70);

    let net_crumbs = build_breadcrumbs(&BrowseLocation::Network, UiLocale::ZhCn);
    assert_eq!(net_crumbs.len(), 1);
    assert_eq!(net_crumbs[0].path, shell_files::NETWORK_LOCATION_URI);

    let unc_crumbs = build_breadcrumbs(
        &BrowseLocation::Local(PathBuf::from(r"\\NAS\Media\Photos")),
        UiLocale::ZhCn,
    );
    assert_eq!(unc_crumbs.len(), 4);
    assert_eq!(unc_crumbs[0].path, shell_files::NETWORK_LOCATION_URI);
    assert_eq!(unc_crumbs[1].path, r"\\NAS");
    assert_eq!(unc_crumbs[2].path, r"\\NAS\Media");
}
