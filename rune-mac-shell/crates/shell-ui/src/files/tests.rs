//! Unit tests for NanoFiles pure declarative UI views, 4-locale i18n, colors,
//! O(1) virtual viewport slicing on 100,000 entries, Windows 11 window controls,
//! reorderable top tab bars, editable path bar, command bar,
//! context menu edge clamping, containerless Quick Look, and keyboard shortcuts.

use std::sync::{Arc, Mutex};

use rune::{Env, Key, KeyEvent, Mods, Runtime, TextEdit};

use crate::UiLocale;
use crate::colors::files_colors;
use crate::i18n::files::files_strings;
use crate::i18n::settings::Label;

use super::context_menu::clamp_menu_origin;
use super::quick_look::format_quick_look_meta;
use super::{
    FilesAction, FilesContextCommand, FilesContextMenuState, FilesCustomSidebarGroup, FilesDialogState,
    FilesEntryIconKind, FilesEntryItem, FilesNewTemplateItem, FilesOpenWithApp, FilesQuickLookState,
    FilesShelfItem, FilesToolbarMenu, FilesTransferStatus, FilesViewMode, NANOFILES_DEFAULT_SIZE,
    NanoFilesState, QuickLookPreviewKind, default_new_file_templates, files_view,
};

fn make_entry(idx: usize) -> FilesEntryItem {
    FilesEntryItem {
        id: format!("item-{idx}"),
        path: format!(r"C:\Bench\file-{idx:06}.txt"),
        name: format!("file-{idx:06}.txt"),
        display_name: format!("file-{idx:06}.txt"),
        kind_label: "Text".into(),
        size_label: "12 KB".into(),
        modified_label: "2026/12/15 12:00".into(),
        is_dir: false,
        is_archive: false,
        is_hidden: false,
        depth: 0,
        expanded: false,
        has_children: false,
        icon_kind: FilesEntryIconKind::Document,
        thumbnail: None,
    }
}

#[test]
fn i18n_four_locales_complete_and_clean() {
    for locale in [
        UiLocale::ZhCn,
        UiLocale::ZhTw,
        UiLocale::ZhHk,
        UiLocale::EnUs,
    ] {
        let s = files_strings(locale);
        let fields = [
            s.app_title,
            s.shelf_title,
            s.shelf_empty_hint,
            s.shelf_copy_here,
            s.shelf_move_here,
            s.shelf_zip_here,
            s.shelf_clear,
            s.section_bookmarks,
            s.section_cloud,
            s.section_locations,
            s.section_network,
            s.filter_placeholder,
            s.nav_back,
            s.nav_forward,
            s.nav_up,
            s.open_terminal,
            s.view_grid,
            s.view_list,
            s.view_columns,
            s.col_name,
            s.col_modified,
            s.col_size,
            s.col_kind,
            s.empty_folder,
            s.ctx_open,
            s.ctx_quick_look,
            s.ctx_batch_rename,
            s.ctx_move_to_trash,
            s.ctx_delete_permanently,
            s.dlg_batch_rename_title,
            s.dlg_conflict_title,
            s.dlg_new_folder_title,
            s.transfer_title,
            s.ql_title,
            s.win_minimize,
            s.win_maximize,
            s.win_close,
            s.path_bar_placeholder,
            s.cmd_new,
            s.cmd_new_folder,
            s.cmd_cut,
            s.cmd_copy,
            s.cmd_paste,
            s.cmd_rename,
            s.cmd_move,
            s.cmd_delete,
            s.cmd_sort,
            s.tpl_text_doc,
            s.tpl_markdown_doc,
            s.tpl_json_file,
            s.tpl_powershell_script,
            s.ctx_remove_from_shelf,
            s.ctx_shelf_read_clipboard,
            s.ctx_shelf_clear,
            s.sb_menu_open_settings,
            s.sb_menu_add_group,
            s.sb_menu_show_sections,
            s.sb_menu_confirm_eject,
            s.sb_menu_sidebar_position,
            s.sb_menu_pos_left,
            s.sb_menu_pos_right,
            s.dlg_add_group_title,
            s.dlg_add_group_placeholder,
        ];
        for f in fields {
            assert!(!f.trim().is_empty(), "empty i18n string in {locale:?}");
            assert!(!f.contains("DIP"), "i18n string must not contain DIP: {f}");
            assert!(!f.contains("::"), "i18n string must not contain :: : {f}");
        }

        for label in [
            Label::FilesShowDropShelf,
            Label::FilesNewMenuSection,
            Label::FilesNewMenuCount,
            Label::FilesAddNewTemplate,
            Label::FilesResetNewTemplates,
        ] {
            let txt = label.text(locale);
            assert!(!txt.trim().is_empty(), "empty settings label {label:?}");
            assert!(!txt.contains("DIP"), "settings label must not contain DIP");
            assert!(!txt.contains("::"), "settings label must not contain ::");
        }
    }
    assert_ne!(
        files_strings(UiLocale::ZhCn).shelf_title,
        files_strings(UiLocale::EnUs).shelf_title
    );
    assert_ne!(
        files_strings(UiLocale::ZhCn).section_bookmarks,
        files_strings(UiLocale::ZhTw).section_bookmarks
    );
    assert_eq!(Label::FilesShowDropShelf.text(UiLocale::ZhCn), "启用暂存架");
    assert_eq!(Label::FilesShowDropShelf.text(UiLocale::ZhTw), "啟用暫存架");
    assert_eq!(Label::FilesShowDropShelf.text(UiLocale::ZhHk), "啟用暫存架");
    assert_eq!(
        Label::FilesShowDropShelf.text(UiLocale::EnUs),
        "Enable Drop Shelf"
    );
    assert_eq!(default_new_file_templates(UiLocale::EnUs).len(), 4);
}

#[test]
fn files_colors_resolve_three_visual_modes() {
    let light = files_colors(false, false);
    let dark = files_colors(true, false);
    let rt_light = files_colors(false, true);
    let rt_dark = files_colors(true, true);

    assert!(rt_light.shelf_bg.a > light.shelf_bg.a);
    assert!(rt_dark.shelf_bg.a > dark.shelf_bg.a);
    assert!(rt_light.quick_look_surface_bg.a >= 0.98);
    assert!(rt_dark.quick_look_surface_bg.a >= 0.98);
    assert!(rt_light.quick_look_pill_bg.a >= 0.96);
    assert!(rt_dark.quick_look_pill_bg.a >= 0.96);
    assert_ne!(light.content_bg, dark.content_bg);
    assert!(
        light.win_ctrl_close_hover_bg.r > 0.5
            && light.win_ctrl_close_hover_bg.r > light.win_ctrl_close_hover_bg.g * 5.0
    );
}

#[test]
fn three_themes_build_complete_view_tree() {
    for (dark, reduce_transparency) in [(false, false), (true, false), (false, true), (true, true)]
    {
        let st = NanoFilesState::sample_state(dark, reduce_transparency, false);
        let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(dark, 1.0));
        rt.frame(0.0);

        assert!(rt.presented("nanofiles-root").is_some());
        assert!(rt.presented("nanofiles-drop-shelf").is_some());
        assert!(rt.presented("nanofiles-sidebar-filter-box").is_none());
        assert!(rt.presented("nanofiles-sidebar-filter-input").is_none());
        assert!(rt.presented("nanofiles-sidebar-more").is_some());
        // Row 1 path navigation toolbar & Windows 11 window controls (zero macOS traffic lights)
        assert!(rt.presented("nanofiles-toolbar").is_some());
        assert!(rt.presented("nanofiles-tb-nav-group").is_some());
        assert!(rt.presented("nanofiles-path-bar").is_some());
        assert!(rt.presented("nanofiles-tb-new-tab").is_some());
        assert!(rt.presented("nanofiles-tb-more").is_some());
        assert!(rt.presented("nanofiles-tb-view-group").is_some());
        assert!(rt.presented("nanofiles-tb-split").is_none());
        assert!(rt.presented("nanofiles-crumb-3").is_some());
        assert!(rt.presented("nanofiles-win-controls").is_some());
        assert!(rt.presented("nanofiles-win-minimize").is_some());
        assert!(rt.presented("nanofiles-win-maximize").is_some());
        assert!(rt.presented("nanofiles-win-close").is_some());
        assert!(rt.presented("nanofiles-window-lights-anchor").is_none());
        // Row 2 command bar & expandable search (bottom bar removed)
        assert!(rt.presented("nanofiles-command-bar").is_some());
        assert!(rt.presented("nanofiles-cmd-new").is_some());
        assert!(rt.presented("nanofiles-cmd-cut").is_some());
        assert!(rt.presented("nanofiles-cmd-copy").is_some());
        assert!(rt.presented("nanofiles-cmd-paste").is_some());
        assert!(rt.presented("nanofiles-cmd-rename").is_some());
        assert!(rt.presented("nanofiles-cmd-move").is_some());
        assert!(rt.presented("nanofiles-cmd-delete").is_some());
        assert!(rt.presented("nanofiles-cmd-sort").is_some());
        assert!(rt.presented("nanofiles-cmd-search-btn").is_some());
        assert!(rt.presented("nanofiles-bottom-bar").is_none());
        // Content rows
        assert!(rt.presented("nanofiles-list-header").is_some());
        assert!(rt.presented("nanofiles-row-p0-0").is_some());
        assert!(rt.presented("nanofiles-row-p0-1").is_some());
        // Single tab hides the top multi-tab strip
        assert!(rt.presented("nanofiles-top-tab-bar").is_none());
    }
}

#[test]
fn shell_reveal_scrolls_to_the_selected_item_on_mount() {
    for mode in [FilesViewMode::List, FilesViewMode::Grid, FilesViewMode::Columns] {
        let mut st = NanoFilesState::sample_state(false, false, false);
        st.view_mode = mode;
        let tab = st.active_tab_mut().unwrap();
        tab.entries = (0..1000).map(make_entry).collect();
        tab.column_levels.clear();
        tab.focused_index = Some(999);
        tab.selected_ids = vec![tab.entries[999].id.clone()];
        let (reply, result) = std::sync::mpsc::sync_channel(1);
        tab.pending_reveal = Some((42, reply));
        let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        assert_eq!(result.try_recv(), Ok(true));
        let key = match mode {
            FilesViewMode::List => "nanofiles-row-p0-999",
            FilesViewMode::Grid => "nanofiles-tile-p0-999",
            FilesViewMode::Columns => "nanofiles-col-p0-0",
        };
        assert!(rt.presented(key).is_some(), "{key}");
    }
}

#[test]
fn virtual_viewport_slices_100k_entries_in_o1_nodes() {
    let mut st = NanoFilesState::sample_state(false, false, false);
    let total = 100_000usize;
    let tab = st.active_tab_mut().expect("active tab");
    tab.entries = (0..total).map(make_entry).collect();
    tab.scroll_offset = 50_000.0 * 28.0;
    st.viewport_height = 560.0;

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);

    assert!(rt.presented("nanofiles-row-p0-50000").is_some());
    assert!(rt.presented("nanofiles-row-p0-50010").is_some());
    assert!(rt.presented("nanofiles-row-p0-0").is_none());
    assert!(rt.presented("nanofiles-row-p0-99999").is_none());
    assert!(rt.presented("nanofiles-vtop-p0").is_some());
    assert!(rt.presented("nanofiles-vbot-p0").is_some());
}

#[test]
fn consecutive_tab_drags_follow_each_tab_after_reordering() {
    let mut st = NanoFilesState::sample_state(false, false, false);
    let mut second = st.primary_pane.tabs[0].clone();
    st.primary_pane.tabs[0].id = 71;
    second.id = 72;
    st.primary_pane.tabs.push(second);
    let actions = Arc::new(Mutex::new(Vec::new()));
    let sink = actions.clone();
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    for _ in 0..2 {
        rt.frame(0.016);
        let (x, y) = rt.find("nanofiles-tab-p0-71").unwrap();
        let (to, _) = rt.find("nanofiles-tab-p0-72").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(to, y);
        rt.frame(0.016);
        rt.pointer_up(to, y);
        rt.frame(0.016);
        let events = std::mem::take(&mut *actions.lock().unwrap());
        assert!(events.contains(&FilesAction::ReorderTab { id: 71, target: 72 }), "{events:?}");
        rt.update(|state, _| state.primary_pane.tabs.swap(0, 1));
    }
}

#[test]
fn home_shortcut_tracks_navigation_and_drop_target() {
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.active_tab_mut().unwrap().is_home = true;
    let actions = Arc::new(Mutex::new(Vec::new()));
    let sink = actions.clone();
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(0.016);
    let key = "nanofiles-home-shortcut-0";
    let (x, y) = rt.find(key).unwrap();
    let path = r"C:\Users\Alex\Desktop";
    assert_eq!(rt.state.drop_bounds.folder_at([x, y]).as_deref(), Some(path), "{x}, {y} {:?}", rt.state.drop_bounds);
    click_key(&mut rt, key);
    assert_eq!(actions.lock().unwrap().pop(), Some(FilesAction::Navigate(0, path.into())));
    click_key(&mut rt, "nanofiles-home-Favorites");
    assert_eq!(rt.state.home_section, super::HomeSection::Favorites);
    rt.update(|state, _| state.show_cloud = false);
    rt.frame(0.016);
    assert!(rt.find("nanofiles-sec-cloud").is_none());
}

#[test]
fn grid_columns_and_top_tabs_render() {
    let mut st = NanoFilesState::sample_state(true, false, false);
    st.inspector_visible = true;
    let mut second = st.primary_pane.tabs[0].clone();
    second.id += 1;
    st.primary_pane.tabs.push(second);
    st.shelf_items.push(FilesShelfItem {
        path: r"C:\Users\Alex\Downloads\profile-config.yaml".into(),
        name: "profile-config.yaml".into(),
        is_dir: false,
        icon: FilesEntryIconKind::Code,
    });

    for mode in [
        FilesViewMode::List,
        FilesViewMode::Grid,
        FilesViewMode::Columns,
    ] {
        st.view_mode = mode;
        let mut rt = Runtime::new(
            std::mem::take(&mut st),
            files_view,
            NANOFILES_DEFAULT_SIZE,
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(rt.presented("nanofiles-dual-panes").is_none());
        assert!(rt.presented("nanofiles-top-tab-bar").is_some());
        assert!(rt.presented("nanofiles-tabs-p0").is_some());
        assert!(rt.presented("nanofiles-tabs-p1").is_none());
        assert!(rt.presented("nanofiles-tab-add-p0").is_some());
        assert!(rt.presented("nanofiles-tab-add-p1").is_none());
        assert!(rt.presented("nanofiles-win-controls").is_some());
        assert!(rt.presented("nanofiles-shelf-populated").is_some());
        match mode {
            FilesViewMode::List => assert!(rt.presented("nanofiles-list-view-p0").is_some()),
            FilesViewMode::Grid => assert!(rt.presented("nanofiles-tile-p0-0").is_some()),
            FilesViewMode::Columns => assert!(rt.presented("nanofiles-cols-p0").is_some()),
        }
        st = rt.state;
    }
}

#[test]
fn path_bar_edit_mode_and_new_item_dropdown_render() {
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.path_bar_editing = true;
    st.path_bar_edit = TextEdit::new(r"C:\Users\Alex\Downloads");
    st.search_active = true;
    st.open_toolbar_menu = Some(FilesToolbarMenu::NewItem);
    st.new_file_templates = vec![
        FilesNewTemplateItem {
            label: "文本文档".into(),
            extension: "txt".into(),
        },
        FilesNewTemplateItem {
            label: "Rust 源码".into(),
            extension: "rs".into(),
        },
    ];

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(rt.presented("nanofiles-path-bar-editor").is_some());
    assert!(rt.presented("nanofiles-path-bar-input").is_some());
    assert!(rt.presented("nanofiles-cmd-search-box").is_some());
    assert!(rt.presented("nanofiles-cmd-search-input").is_some());
    assert!(rt.presented("nanofiles-new-item-menu").is_some());
}

#[test]
fn containerless_quick_look_and_context_menu_clamping() {
    // 1. Containerless Quick Look (no header, no close button, floating pill present)
    let st = NanoFilesState::sample_state(true, false, true);
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.presented("nanofiles-ql-stage").is_some());
    assert!(rt.presented("nanofiles-ql-pill").is_some());
    assert!(rt.presented("nanofiles-ql-card").is_none());
    assert!(rt.presented("nanofiles-ql-header").is_none());
    assert!(rt.presented("nanofiles-ql-close").is_none());

    // Image Quick Look metadata formatting includes dimensions in pill
    let img_ql = FilesQuickLookState {
        visible: true,
        title: "beeapi-image-1.png".into(),
        path: r"C:\Users\Alex\Pictures\beeapi-image-1.png".into(),
        kind_label: "PNG".into(),
        size_label: "1.6 MB".into(),
        modified_label: "2026/12/14 09:48".into(),
        preview_kind: QuickLookPreviewKind::Image(None, 1536, 1024),
    };
    assert_eq!(
        format_quick_look_meta(&img_ql),
        "PNG · 1536 × 1024 · 1.6 MB · 2026/12/14 09:48"
    );

    // Archive Quick Look
    rt.update(|s, _| {
        s.quick_look = FilesQuickLookState {
            visible: true,
            title: "nanodock-assets.zip".into(),
            path: r"C:\Users\Alex\Downloads\nanodock-assets.zip".into(),
            kind_label: "ZIP".into(),
            size_label: "18.6 MB".into(),
            modified_label: "2026/08/29".into(),
            preview_kind: QuickLookPreviewKind::Archive {
                items: vec![
                    ("icons/finder.svg".into(), "4 KB".into()),
                    ("manifest.json".into(), "2 KB".into()),
                ],
                total: 2,
            },
        };
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-ql-arc-0").is_some());
    assert!(rt.presented("nanofiles-ql-pill").is_some());

    // 2. Context menu corner clamping stays strictly inside viewport
    let (cx, cy) = clamp_menu_origin(1055.0, 675.0, 1060.0, 680.0, 15, 6);
    assert!(cx <= 1060.0 - 248.0 - 8.0 + 0.01);
    assert!(cy <= 680.0 - (15.0 * 28.0 + 6.0 * 9.0 + 18.0) - 8.0 + 0.01);
    assert!(cx >= 8.0 && cy >= 8.0);
    let (lx, ly) = clamp_menu_origin(-12.0, -5.0, 1060.0, 680.0, 4, 2);
    assert_eq!((lx, ly), (8.0, 8.0));

    // 3. Context menu + Transfer popover + Sort menu + Dialogs
    rt.update(|s, _| {
        s.quick_look.visible = false;
        s.context_menu = FilesContextMenuState {
            open: true,
            x_dip: 1050.0,
            y_dip: 670.0,
            target_paths: vec![r"C:\Users\Alex\Downloads\profile-config.yaml".into()],
            is_background: false,
            extra_shell_items: vec![(101, "Open in VS Code".into())],
            ..Default::default()
        };
        s.transfers.push(FilesTransferStatus {
            task_id: 7,
            label: "Copying 4 items".into(),
            current_item: "orca-macos-26.2-arm64.dmg".into(),
            items_done: 2,
            items_total: 4,
            progress: 0.52,
            finished: false,
            error: None,
        });
        s.show_transfer_popover = true;
        s.open_toolbar_menu = Some(FilesToolbarMenu::Sort);
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-context-menu").is_some());
    assert!(rt.presented("nanofiles-transfer-popover").is_some());
    assert!(rt.presented("nanofiles-sort-menu").is_some());

    rt.update(|s, _| {
        s.dismiss_popups();
        s.dialog = FilesDialogState::BatchRename {
            paths: vec![r"C:\Users\Alex\Downloads\profile-config.yaml".into()],
            prefix: "2026-".into(),
            suffix: String::new(),
            find: "profile".into(),
            replace: "nanofiles".into(),
            start_index: 1,
        };
        s.sync_dialog_edits();
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-batch-rename-sheet").is_some());

    rt.update(|s, _| {
        s.dialog = FilesDialogState::ConfirmDelete {
            paths: vec![r"C:\Users\Alex\Downloads\profile-config.yaml".into()],
            permanent: false,
            dont_ask_again: false,
        };
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-delete-alert").is_some());

    rt.update(|s, _| {
        s.dialog = FilesDialogState::Conflict {
            source_name: "profile-config.yaml".into(),
            dest_path: r"C:\Users\Alex\Documents\profile-config.yaml".into(),
        };
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-conflict-alert").is_some());

    rt.update(|s, _| {
        s.dialog = FilesDialogState::NewFolder {
            name: "Untitled".into(),
        };
        s.sync_dialog_edits();
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-new-folder-sheet").is_some());
}

#[test]
fn keyboard_shortcuts_emit_expected_actions() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();

    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| {
        sink.lock().unwrap().push(act);
    }));

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);

    // Space -> ToggleQuickLook
    rt.key(KeyEvent::from(Key::Text(" ".into())));
    rt.frame(1.0 / 60.0);
    // Ctrl+T -> NewTab
    let mut ctrl_t = KeyEvent::from(Key::Command('t'));
    ctrl_t.mods = Mods {
        ctrl: true,
        ..Default::default()
    };
    rt.key(ctrl_t);
    rt.frame(1.0 / 60.0);
    // Ctrl+Z -> Undo
    let mut ctrl_z = KeyEvent::from(Key::Command('z'));
    ctrl_z.mods = Mods {
        ctrl: true,
        ..Default::default()
    };
    rt.key(ctrl_z);
    rt.frame(1.0 / 60.0);
    // F2 -> StartInlineRename (auto-focuses inline input), Escape exits cleanly before Delete.
    rt.key(KeyEvent::from(Key::Function(2)));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.inline_rename_path.is_some());
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.inline_rename_path.is_none());
    // Delete -> DeleteSelected { permanent: false }
    rt.key(KeyEvent::from(Key::Delete));
    rt.frame(1.0 / 60.0);
    // Backspace -> GoUp
    rt.key(KeyEvent::from(Key::Backspace));
    rt.frame(1.0 / 60.0);
    // Ctrl+L -> enters path bar edit mode, Escape exits
    let mut ctrl_l = KeyEvent::from(Key::Command('l'));
    ctrl_l.mods = Mods {
        ctrl: true,
        ..Default::default()
    };
    rt.key(ctrl_l);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.path_bar_editing);
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.path_bar_editing);
    // Ctrl+F -> expands command bar search
    let mut ctrl_f = KeyEvent::from(Key::Command('f'));
    ctrl_f.mods = Mods {
        ctrl: true,
        ..Default::default()
    };
    rt.key(ctrl_f);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.search_active);

    let actions = emitted.lock().unwrap().clone();
    assert!(actions.contains(&FilesAction::ToggleQuickLook(0)));
    assert!(actions.contains(&FilesAction::NewTab(0)));
    assert!(actions.contains(&FilesAction::Undo));
    assert!(actions.iter().any(|a| matches!(a, FilesAction::StartInlineRename(0, _))));
    assert!(actions.contains(&FilesAction::DeleteSelected {
        pane: 0,
        permanent: false
    }));
    assert!(actions.contains(&FilesAction::GoUp(0)));
}

fn click_key<S: 'static>(rt: &mut Runtime<S>, key: &str) {
    let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing key {key}"));
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_up(x, y);
    rt.frame(1.0 / 60.0);
}

#[test]
fn drop_shelf_clean_list_and_context_menus() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();

    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| {
        sink.lock().unwrap().push(act);
    }));
    // Hit the empty shelf itself, including its hint text.
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("nanofiles-drop-shelf").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.context_menu.is_shelf_background);
    assert!(rt.presented("nf-ctx-item-shelf-read-clipboard").is_some());
    assert!(rt.presented("nf-ctx-item-shelf-clear").is_none());
    click_key(&mut rt, "nf-ctx-item-shelf-read-clipboard");

    // 2. Populated shelf hides old count badge & micro buttons, shows clean list item,
    // and background menu includes Clear Drop Shelf.
    let staged = r"C:\Users\Alex\Downloads\profile-config.yaml".to_owned();
    rt.update(|s, _| {
        s.shelf_items.push(FilesShelfItem {
            path: staged.clone(),
            name: "profile-config.yaml".into(),
            is_dir: false,
            icon: FilesEntryIconKind::Code,
        });
    });
    rt.frame(1.0 / 60.0);
    let ([x, y, w, h], _) = rt.presented("nanofiles-drop-shelf").unwrap();
    rt.secondary_down(x + w / 2.0, y + h - 10.0);
    rt.secondary_up(x + w / 2.0, y + h - 10.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-shelf-populated").is_some());
    assert!(rt.presented("nanofiles-shelf-item-0").is_some());
    assert!(rt.presented("nanofiles-shelf-count").is_none());
    assert!(rt.presented("nanofiles-shelf-copy").is_none());
    assert!(rt.presented("nanofiles-shelf-zip").is_none());
    assert!(rt.presented("nanofiles-shelf-clear").is_none());
    assert!(rt.presented("nf-ctx-item-shelf-read-clipboard").is_some());
    assert!(rt.presented("nf-ctx-item-shelf-clear").is_some());
    click_key(&mut rt, "nf-ctx-item-shelf-clear");

    // 3. Shelf item context menu shows Remove from Drop Shelf instead of Add.
    let (x, y) = rt.find("nanofiles-shelf-item-0").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nf-ctx-item-remove-shelf").is_some());
    assert!(rt.presented("nf-ctx-item-add-shelf").is_none());
    assert!(rt.presented("nf-ctx-item-open").is_some());
    assert!(rt.presented("nf-ctx-item-copy").is_some());
    click_key(&mut rt, "nf-ctx-item-remove-shelf");

    // 4. Regular file context menu Add to Drop Shelf emits ShelfDropPaths directly.
    let target = rt.state.active_tab().unwrap().entries[0].path.clone();
    let (x, y) = rt.find("nanofiles-row-p0-0").unwrap();
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nf-ctx-item-add-shelf").is_some());
    click_key(&mut rt, "nf-ctx-item-add-shelf");

    let actions = emitted.lock().unwrap().clone();
    assert!(actions.contains(&FilesAction::ShelfReadClipboard));
    assert!(actions.contains(&FilesAction::ShelfClear));
    assert!(actions.contains(&FilesAction::ShelfRemove(staged)));
    assert!(actions.contains(&FilesAction::ShelfDropPaths(vec![target])));
}

#[test]
fn menu_shortcuts_follow_the_clicked_file_instead_of_the_pane_selection() {
    let emitted = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |action| sink.lock().unwrap().push(action)));
    let path = r"C:\Staged\design.png";
    st.shelf_items.push(FilesShelfItem {
        path: path.into(),
        name: "design.png".into(),
        is_dir: false,
        icon: FilesEntryIconKind::Image,
    });
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    let (x, y) = rt.find("nanofiles-shelf-item-0").unwrap();
    let mut copy = KeyEvent::from(Key::Command('c'));
    copy.mods.ctrl = true;
    let mut delete = KeyEvent::from(Key::Delete);
    delete.mods.shift = true;
    for (key, command) in [
        (copy, FilesContextCommand::Copy),
        (KeyEvent::from(Key::Function(2)), FilesContextCommand::Rename),
        (delete, FilesContextCommand::Delete { permanent: true }),
    ] {
        rt.secondary_down(x, y);
        rt.secondary_up(x, y);
        rt.frame(1.0 / 60.0);
        emitted.lock().unwrap().clear();
        rt.key(key);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.context_menu.open);
        let mut actions = std::mem::take(&mut *emitted.lock().unwrap());
        actions.retain(|action| !matches!(action, FilesAction::UpdateScrollOffset(..)));
        assert_eq!(actions, [FilesAction::ContextCommand {
            pane: 0,
            paths: vec![path.into()],
            command,
        }]);
    }
}

#[test]
fn outbound_drag_from_list_and_shelf_emits_lifecycle_and_drop_shelf_accepts_files() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();

    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| {
        sink.lock().unwrap().push(act);
    }));
    let first_path = st.active_tab().unwrap().entries[0].path.clone();
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);

    // Dragging list row 0 past threshold triggers OS drag-out without firing Select/Open.
    let (rx, ry) = rt.find("nanofiles-row-p0-0").expect("list row 0");
    let (sx, sy) = rt.find("nanofiles-drop-shelf").expect("drop shelf");
    rt.pointer_move(rx, ry);
    rt.pointer_down(rx, ry);
    rt.pointer_move(sx, sy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(sx, sy);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.outbound_drag_paths.is_empty());
    assert!(rt.state.drop_bounds.outbound_drag_snapshot().is_none());

    // Dropping the dragged path onto the Drop Shelf stages it cleanly.
    rt.drag_files(vec![first_path.clone().into()], Some((sx, sy)));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.shelf_drag_hover);
    rt.drop_files(vec![first_path.clone().into()], Some((sx, sy)));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.shelf_drag_hover);

    // Dragging a staged shelf item out also triggers OS drag-out cleanly.
    rt.update(|s, _| {
        s.shelf_items.push(FilesShelfItem {
            path: first_path.clone(),
            name: "orca-macos-26.2-arm64.dmg".into(),
            is_dir: false,
            icon: FilesEntryIconKind::DiskImage,
        });
    });
    rt.frame(1.0 / 60.0);
    let (ix, iy) = rt.find("nanofiles-shelf-item-0").expect("shelf item 0");
    rt.pointer_move(ix, iy);
    rt.pointer_down(ix, iy);
    rt.pointer_move(520.0, 320.0);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(520.0, 320.0);
    rt.frame(1.0 / 60.0);

    let actions = emitted.lock().unwrap().clone();
    assert!(actions.contains(&FilesAction::ShelfDropPaths(vec![first_path.clone()])));
    assert!(actions.iter().any(|a| matches!(
        a,
        FilesAction::OutboundDragEnded { paths, from_shelf: false, .. }
            if paths == &vec![first_path.clone()]
    )));
    assert!(actions.iter().any(|a| matches!(
        a,
        FilesAction::OutboundDragEnded { paths, from_shelf: true, .. }
            if paths == &vec![first_path.clone()]
    )));
    assert!(!actions.iter().any(|a| matches!(
        a,
        FilesAction::SelectEntry { .. } | FilesAction::OpenEntry(..)
    )));
}

#[test]
fn sidebar_more_menu_custom_groups_and_right_position() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();

    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| {
        sink.lock().unwrap().push(act);
    }));
    st.custom_sidebar_groups.push(FilesCustomSidebarGroup {
        id: "work".into(),
        title: "项目分组".into(),
        paths: vec![r"C:\Users\Alex\Documents".into()],
    });
    st.open_toolbar_menu = Some(FilesToolbarMenu::SidebarMore);

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);

    assert!(rt.presented("nanofiles-sec-custom-work").is_some());
    assert!(rt.presented("nanofiles-sidebar-more-menu").is_some());
    assert!(rt.presented("nf-sb-more-item-open-settings").is_some());
    assert!(rt.presented("nf-sb-more-item-add-group").is_some());
    assert!(rt.presented("nf-sb-more-item-show-shelf").is_some());
    assert!(rt.presented("nf-sb-more-item-show-bookmarks").is_some());
    assert!(rt.presented("nf-sb-more-item-show-locations").is_some());
    assert!(rt.presented("nf-sb-more-item-confirm-eject").is_some());
    assert!(rt.presented("nf-sb-more-item-pos-left").is_some());
    assert!(rt.presented("nf-sb-more-item-pos-right").is_some());

    // Switch sidebar to right side.
    click_key(&mut rt, "nf-sb-more-item-pos-right");
    assert!(rt.state.sidebar_on_right);
    assert!(rt.presented("nanofiles-sidebar-divider").is_some());
    assert!(rt.presented("nanofiles-win-controls-top-right").is_some());
    assert!(rt.presented("nanofiles-win-controls").is_some());
    let (wc_x, _) = rt.find("nanofiles-win-controls").expect("win controls");
    assert!(wc_x > NANOFILES_DEFAULT_SIZE.0 - 160.0);

    // Toggle shelf off and open Add Sidebar Group dialog.
    rt.update(|s, _| {
        s.open_toolbar_menu = Some(FilesToolbarMenu::SidebarMore);
    });
    rt.frame(1.0 / 60.0);
    click_key(&mut rt, "nf-sb-more-item-show-shelf");
    assert!(!rt.state.show_drop_shelf);
    assert!(rt.find("nanofiles-drop-shelf").is_none());
    rt.settle_all();
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-drop-shelf").is_none());

    rt.update(|s, _| {
        s.open_toolbar_menu = Some(FilesToolbarMenu::SidebarMore);
    });
    rt.frame(1.0 / 60.0);
    click_key(&mut rt, "nf-sb-more-item-add-group");
    assert!(matches!(
        rt.state.dialog,
        FilesDialogState::AddSidebarGroup { .. }
    ));
    assert!(rt.presented("nanofiles-add-group-sheet").is_some());

    let actions = emitted.lock().unwrap().clone();
    assert!(actions.contains(&FilesAction::SetSidebarOnRight(true)));
    assert!(actions.contains(&FilesAction::ToggleShowDropShelf));
}

#[test]
fn shelf_drop_geometry_uses_drawn_pixels_and_right_click_hits_items() {
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.sidebar_on_right = true;
    let staged = r"C:\Files\notes.txt";
    st.shelf_items.push(FilesShelfItem {
        path: staged.into(),
        name: "notes.txt".into(),
        is_dir: false,
        icon: FilesEntryIconKind::Document,
    });
    let bounds = st.drop_bounds.clone();
    let scale = 1.5;
    let mut rt = Runtime::new(
        st,
        files_view,
        NANOFILES_DEFAULT_SIZE,
        Env::new(false, scale),
    );
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    let (x, y) = rt.find("nanofiles-shelf-item-0").unwrap();
    assert!(x > NANOFILES_DEFAULT_SIZE.0 - rt.state.sidebar_width);
    assert!(
        bounds.over_shelf([x * scale, y * scale]),
        "{bounds:?} vs {x},{y} at {scale}"
    );
    assert!(!bounds.over_shelf([20.0, y * scale]));
    assert_eq!(bounds.pane_at([x * scale, y * scale]), None);
    let (px, py) = rt.find("nanofiles-pane-0").unwrap();
    assert_eq!(bounds.pane_at([px * scale, py * scale]), Some(0));
    assert!(rt.elements().iter().any(|e| {
        e.key.as_deref() == Some("nanofiles-shelf-item-0") && e.help.as_deref() == Some(staged)
    }));
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.context_menu.from_shelf);
    assert!(!rt.state.context_menu.is_shelf_background);
    assert_eq!(rt.state.context_menu.target_paths, [staged]);
    assert!(rt.find("nf-ctx-item-remove-shelf").is_some());
}

#[test]
fn shelf_drag_across_views_and_cancel_preserves_selection() {
    for (mode, key) in [
        (FilesViewMode::Grid, "nanofiles-tile-p0-0"),
        (FilesViewMode::Columns, "nanofiles-col-row-p0-0-0"),
    ] {
        let mut st = NanoFilesState::sample_state(false, false, false);
        st.view_mode = mode;
        st.sidebar_on_right = true;
        let emitted = Arc::new(Mutex::new(Vec::new()));
        let sink = emitted.clone();
        st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
        let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.5));
        rt.frame(0.0);
        let (x, y) = rt.find(key).unwrap();
        let (sx, sy) = rt.find("nanofiles-drop-shelf").unwrap();
        rt.pointer_move(x, y);
        rt.pointer_down(x, y);
        rt.pointer_move(sx, sy);
        rt.frame(1.0 / 60.0);
        rt.key(KeyEvent::from(Key::Escape));
        rt.pointer_up(sx, sy);
        rt.frame(1.0 / 60.0);
        assert!(!rt.state.shelf_drag_hover);
        assert!(rt.state.outbound_drag_paths.is_empty());

        let actions = emitted.lock().unwrap().clone();
        assert!(actions.iter().any(|a| matches!(
            a,
            FilesAction::OutboundDragEnded { from_shelf: false, .. }
        )));
        assert!(!actions.iter().any(|a| matches!(
            a,
            FilesAction::SelectEntry { .. } | FilesAction::Navigate(..)
        )));

        // The same element should still accept a normal click after releasing a drag.
        click_key(&mut rt, key);
        assert!(emitted.lock().unwrap().iter().any(|a| matches!(
            a,
            FilesAction::SelectEntry { .. } | FilesAction::Navigate(..)
        )));
    }
}

#[test]
fn breadcrumb_menu_caps_six_rows_and_more_menu_dispatches() {
    let emitted = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    let tab = st.active_tab_mut().unwrap();
    for i in 4..10 {
        tab.breadcrumbs.push(super::FilesBreadcrumbItem {
            label: format!("folder-{i}"), path: format!(r"C:\folder-{i}"), is_archive_root: false,
        });
    }
    let mut rt = Runtime::new(st, files_view, super::NANOFILES_MIN_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(rt.find("nanofiles-crumb-7").is_none());
    click_key(&mut rt, "nanofiles-crumb-8");
    assert!(!rt.state.path_bar_editing);
    click_key(&mut rt, "nanofiles-path-levels");
    let (bounds, _) = rt.presented("nanofiles-path-menu").unwrap();
    assert!((bounds[3] - 178.0).abs() < 1.0, "{bounds:?}");
    click_key(&mut rt, "nf-path-item-1");
    click_key(&mut rt, "nanofiles-tb-more");
    for id in ["terminal", "prefs", "filter", "select", "invert", "hidden", "extensions", "checkboxes", "compact"] {
        assert!(rt.find(&format!("nf-act-item-{id}")).is_some(), "{id}");
    }
    click_key(&mut rt, "nf-act-item-invert");
    let actions = emitted.lock().unwrap();
    assert!(actions.contains(&FilesAction::Navigate(0, r"C:\folder-8".into())));
    assert!(actions.contains(&FilesAction::Navigate(0, r"C:\Users".into())));
    assert!(actions.contains(&FilesAction::InvertSelection(0)));
}

#[test]
fn folder_drag_and_hover_submenu_pin_to_the_same_empty_group_without_shelf() {
    let emitted = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    st.show_drop_shelf = false;
    st.custom_sidebar_groups.push(FilesCustomSidebarGroup {
        id: "work".into(), title: "Work".into(), paths: vec![],
    });
    let path = std::env::temp_dir().to_string_lossy().into_owned();
    st.primary_pane.tabs[0].entries[2].path = path.clone();
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.5));
    rt.frame(0.0);
    rt.frame(0.016);
    let (x, y) = rt.find("nanofiles-row-p0-2").unwrap();
    let (gx, gy) = rt.find("nanofiles-sec-custom-work").unwrap();
    rt.pointer_move(x, y);
    rt.pointer_down(x, y);
    rt.pointer_move(gx, gy);
    rt.frame(0.016);
    rt.pointer_up(gx, gy);
    rt.frame(0.016);
    rt.drag_files(vec![path.clone().into()], Some((gx, gy)));
    rt.frame(0.016);
    assert_eq!(rt.state.group_hover.as_deref(), Some("work"));
    rt.drop_files(vec![path.clone().into()], Some((gx, gy)));
    rt.frame(0.016);
    assert!(rt.state.group_hover.is_none());
    rt.secondary_down(x, y);
    rt.secondary_up(x, y);
    rt.frame(0.016);
    let (px, py) = rt.find("nf-ctx-item-pin").unwrap();
    rt.pointer_move(px, py);
    rt.frame(0.016);
    click_key(&mut rt, "nanofiles-context-menu-submenu-item-work");
    let pin = FilesAction::PinFolders { group: "work".into(), paths: vec![path] };
    assert_eq!(emitted.lock().unwrap().iter().filter(|a| **a == pin).count(), 2);
    let (qx, qy) = rt.find("nanofiles-quick-0").unwrap();
    rt.secondary_down(qx, qy);
    rt.secondary_up(qx, qy);
    rt.frame(0.016);
    assert!(rt.find("nf-sb-more-item-show-quick").is_some());
}

#[test]
fn external_drop_on_a_populated_shelf_routes_to_the_card() {
    let mut st = NanoFilesState::sample_state(false, false, false);
    let emitted = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    st.shelf_items.push(FilesShelfItem {
        path: r"C:\Files\one".into(),
        name: "one".into(),
        is_dir: true,
        icon: FilesEntryIconKind::Folder,
    });
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    let point = rt.find("nanofiles-shelf-item-0").unwrap();
    let path = r"C:\Files\two.txt";
    rt.drag_files(vec![path.into()], Some(point));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.shelf_drag_hover);
    rt.drop_files(vec![path.into()], Some(point));
    rt.frame(1.0 / 60.0);
    assert!(!rt.state.shelf_drag_hover);
    assert!(
        emitted
            .lock()
            .unwrap()
            .contains(&FilesAction::ShelfDropPaths(vec![path.into()]))
    );
}

#[test]
fn outbound_drag_item_carries_files_dirs_multiselect_and_marks_all_views() {
    use std::path::PathBuf;
    use super::drag::{build_entry_drag_item, build_shelf_drag_item, normalize_drag_out_path};

    assert_eq!(
        normalize_drag_out_path(r"\\?\C:\Users\Alex\Report.pdf"),
        Some(PathBuf::from(r"C:\Users\Alex\Report.pdf"))
    );
    assert_eq!(
        normalize_drag_out_path(r"\\?\UNC\nas\share\Project"),
        Some(PathBuf::from(r"\\nas\share\Project"))
    );
    assert_eq!(normalize_drag_out_path("shell:RecycleBinFolder"), None);

    let mut st = NanoFilesState::sample_state(false, false, false);
    let (id0, path0, _id1, path1) = {
        let tab = st.pane_mut(0).current_tab_mut().unwrap();
        let e0 = tab.entries[0].clone();
        let e1 = tab.entries[1].clone();
        tab.selected_ids = vec![e0.id.clone(), e1.id.clone()];
        (e0.id, e0.path, e1.id, e1.path)
    };
    let item = build_entry_drag_item(&st, 0, &id0, &path0, false).expect("multi-select drag item");
    assert_eq!(item.paths(), &[PathBuf::from(&path0), PathBuf::from(&path1)]);
    assert!(item.offers(rune::DragOperation::Copy));
    assert!(item.offers(rune::DragOperation::Move));
    assert!(item.offers(rune::DragOperation::Link));
    assert!(item.drops_within_app());
    assert_eq!(
        st.drop_bounds.outbound_drag_snapshot().map(|d| (d.paths.len(), d.from_shelf)),
        Some((2, false))
    );

    // Inline rename and virtual archive views suppress outbound OS drag.
    st.inline_rename_path = Some(path0.clone());
    assert!(build_entry_drag_item(&st, 0, &id0, &path0, false).is_none());
    st.inline_rename_path = None;
    st.pane_mut(0).current_tab_mut().unwrap().is_archive_view = true;
    assert!(build_entry_drag_item(&st, 0, &id0, &path0, false).is_none());
    st.pane_mut(0).current_tab_mut().unwrap().is_archive_view = false;

    // Shelf item drag builds OS DragItem and marks from_shelf=true.
    let shelf_item = build_shelf_drag_item(&st, r"C:\Work\Docs", true).expect("shelf dir drag");
    assert_eq!(shelf_item.paths(), &[PathBuf::from(r"C:\Work\Docs")]);
    assert!(st.drop_bounds.outbound_drag_snapshot().unwrap().from_shelf);

    // All three content views plus Drop Shelf expose `drag_out = true` in the element tree.
    st.shelf_items.push(FilesShelfItem {
        path: r"C:\Work\Docs".into(),
        name: "Docs".into(),
        is_dir: true,
        icon: FilesEntryIconKind::Folder,
    });
    for (mode, key) in [
        (FilesViewMode::List, "nanofiles-row-p0-0"),
        (FilesViewMode::Grid, "nanofiles-tile-p0-0"),
        (FilesViewMode::Columns, "nanofiles-col-row-p0-0-0"),
        (FilesViewMode::List, "nanofiles-shelf-item-0"),
    ] {
        let mut s = NanoFilesState::sample_state(false, false, false);
        s.view_mode = mode;
        s.shelf_items = st.shelf_items.clone();
        let mut rt = Runtime::new(s, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
        rt.frame(0.0);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(key) && e.drag_out),
            "{key} in {mode:?} must register El::drag_out"
        );
    }
}

#[test]
fn sidebar_collapse_arrow_swaps_with_more_on_right_and_toggles_sidebar() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);

    // Left sidebar: collapse button sits at bottom-left, left of More button.
    let (collapse_l, _) = rt.presented("nanofiles-sidebar-collapse").unwrap();
    let (more_l, _) = rt.presented("nanofiles-sidebar-more").unwrap();
    assert!(collapse_l[0] < more_l[0], "left sidebar: collapse must be left of more");

    // Click collapse -> hides sidebar and shows bottom-left expand button.
    click_key(&mut rt, "nanofiles-sidebar-collapse");
    assert!(rt.state.sidebar_collapsed);
    assert!(rt.find("nanofiles-sidebar-collapse").is_none());
    let (expand_l, _) = rt.presented("nanofiles-sidebar-expand").unwrap();
    assert!(expand_l[0] < 60.0);

    // Click expand -> restores sidebar.
    click_key(&mut rt, "nanofiles-sidebar-expand");
    assert!(!rt.state.sidebar_collapsed);
    assert!(rt.presented("nanofiles-sidebar-collapse").is_some());

    // Right sidebar: More button swaps to left, collapse button moves to bottom-right.
    rt.update(|s, _| s.sidebar_on_right = true);
    for _ in 0..45 {
        rt.frame(1.0 / 60.0);
    }
    let (collapse_rx, _) = rt.find("nanofiles-sidebar-collapse").unwrap();
    let (more_rx, _) = rt.find("nanofiles-sidebar-more").unwrap();
    assert!(
        collapse_rx > more_rx,
        "right sidebar: collapse ({collapse_rx}) must be right of more ({more_rx})"
    );

    // Collapse on right -> expand button sits at bottom-right.
    click_key(&mut rt, "nanofiles-sidebar-collapse");
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
    let (expand_rx, _) = rt.find("nanofiles-sidebar-expand").unwrap();
    assert!(expand_rx > NANOFILES_DEFAULT_SIZE.0 - 80.0);
    assert!(
        emitted
            .lock()
            .unwrap()
            .iter()
            .filter(|a| matches!(a, FilesAction::ToggleSidebarCollapsed))
            .count()
            == 3
    );
}

#[test]
fn ctrl_w_closes_active_tab_or_last_window_even_when_input_focused() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    // Add a second tab so first Ctrl+W closes tab 1.
    let mut second = st.primary_pane.tabs[0].clone();
    second.id = 2;
    second.title = "Second".into();
    st.primary_pane.tabs.push(second);
    st.primary_pane.active_tab = 1;
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);

    // Focus path bar first, then press Ctrl+W -> still closes active tab!
    let mut ctrl_l = KeyEvent::from(Key::Command('l'));
    ctrl_l.mods = Mods { ctrl: true, ..Default::default() };
    rt.key(ctrl_l);
    rt.frame(1.0 / 60.0);
    assert!(rt.state.path_bar_editing);

    let mut ctrl_w = KeyEvent::from(Key::Command('w'));
    ctrl_w.mods = Mods { ctrl: true, ..Default::default() };
    rt.key(ctrl_w.clone());
    rt.frame(1.0 / 60.0);
    assert!(emitted.lock().unwrap().contains(&FilesAction::CloseTab(0, 1)));

    // With only 1 tab left, Ctrl+W dispatches CloseWindow.
    rt.update(|s, _| {
        s.primary_pane.tabs.truncate(1);
        s.primary_pane.active_tab = 0;
    });
    rt.frame(1.0 / 60.0);
    rt.key(ctrl_w);
    rt.frame(1.0 / 60.0);
    assert!(emitted.lock().unwrap().contains(&FilesAction::CloseWindow));
}

#[test]
fn context_menu_exposes_copy_path_and_open_with_submenu() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    let file_path = r"C:\Users\Demo\report.txt".to_owned();
    st.context_menu = FilesContextMenuState {
        open: true,
        x_dip: 260.0,
        y_dip: 160.0,
        target_paths: vec![file_path.clone()],
        open_with_apps: vec![
            FilesOpenWithApp {
                id: r"C:\Windows\notepad.exe".into(),
                name: "Notepad".into(),
                icon: Some(rune::Pixels::from_rgba(4, 4, vec![255; 64])),
            },
            FilesOpenWithApp {
                id: r"C:\Apps\code.exe".into(),
                name: "VS Code".into(),
                icon: None,
            },
        ],
        ..Default::default()
    };

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);

    // Explicit "Delete Immediately" item sits directly below "Move to Trash".
    assert!(rt.presented("nf-ctx-item-trash").is_some());
    assert!(rt.presented("nf-ctx-item-delete-perm").is_some());

    // Click "Open With" -> opens inline submenu right beside it without closing context menu.
    click_key(&mut rt, "nf-ctx-item-open-with");
    assert!(rt.state.context_menu.open);
    assert_eq!(rt.state.open_context_submenu, Some("open-with"));
    assert!(rt.presented("nanofiles-context-menu-submenu-item-open-with-app-0").is_some());
    assert!(rt.presented("nanofiles-context-menu-submenu-item-open-with-other").is_some());

    // Click associated app -> dispatches OpenWithApp.
    click_key(&mut rt, "nanofiles-context-menu-submenu-item-open-with-app-0");
    assert!(emitted.lock().unwrap().contains(&FilesAction::OpenWithApp {
        path: file_path.clone(),
        app_id: r"C:\Windows\notepad.exe".into(),
    }));

    // Reopen context menu and click Copy Path -> dispatches CopyPath command.
    rt.update(|s, _| s.context_menu.open = true);
    rt.frame(1.0 / 60.0);
    click_key(&mut rt, "nf-ctx-item-copy-path");
    assert!(emitted.lock().unwrap().contains(&FilesAction::ContextCommand {
        pane: 0,
        paths: vec![file_path.clone()],
        command: FilesContextCommand::CopyPath,
    }));

    // Reopen context menu and click Delete Immediately -> dispatches Delete { permanent: true }.
    rt.update(|s, _| {
        s.context_menu.open = true;
        s.context_menu.target_paths = vec![file_path.clone()];
    });
    rt.frame(1.0 / 60.0);
    click_key(&mut rt, "nf-ctx-item-delete-perm");
    assert!(emitted.lock().unwrap().contains(&FilesAction::ContextCommand {
        pane: 0,
        paths: vec![file_path],
        command: FilesContextCommand::Delete { permanent: true },
    }));
}

#[test]
fn cut_dimming_compact_drag_image_and_escape_clear() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    let target_path = r"C:\Users\Alex\Downloads\profile-config.yaml";
    st.cut_paths = vec![target_path.into()];

    // Cut item dims to CUT_ITEM_OPACITY while non-cut items stay opaque.
    assert!(super::drag::is_cut_path(&st, target_path));
    assert!(super::drag::entry_dim_opacity(&st, target_path) < 0.6);
    assert_eq!(
        super::drag::entry_dim_opacity(&st, r"C:\Users\Alex\Downloads\nanodock-assets.zip"),
        1.0
    );

    // Outbound drag item attaches a compact pill DragImage instead of leaving None (full row).
    let drag_item = super::drag::build_entry_drag_item(&st, 0, "dl-yaml", target_path, false)
        .expect("drag item builds");
    let drag_img = drag_item.drag_image().expect("compact drag image attached");
    let (w, h) = drag_img.points().expect("compact image has DIP size");
    assert!((84.0..=240.0).contains(&w));
    assert_eq!(h, 30.0);

    // Pressing Escape clears cut highlight and emits ClearCut.
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(1.0 / 60.0);
    assert!(rt.state.cut_paths.is_empty());
    assert!(emitted.lock().unwrap().contains(&FilesAction::ClearCut));
}

#[test]
fn permanent_delete_dialog_checkbox_toggles_dont_ask_again() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    st.dialog = FilesDialogState::ConfirmDelete {
        paths: vec![r"C:\Users\Alex\Downloads\profile-config.yaml".into()],
        permanent: true,
        dont_ask_again: false,
    };

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    assert!(rt.presented("nanofiles-delete-dont-ask").is_some());

    click_key(&mut rt, "nanofiles-delete-dont-ask");
    assert!(matches!(
        rt.state.dialog,
        FilesDialogState::ConfirmDelete {
            dont_ask_again: true,
            ..
        }
    ));

    click_key(&mut rt, "nf-del-btn-1");
    assert!(
        emitted
            .lock()
            .unwrap()
            .contains(&FilesAction::ConfirmDelete {
                dont_ask_again: true
            })
    );
}

#[test]
fn selected_sidebar_disk_displays_usage_bar_only_for_active_disk() {
    let mut st = NanoFilesState::sample_state(false, false, false);
    if let Some(tab) = st.primary_pane.current_tab_mut() {
        tab.path = r"C:\".into();
    }
    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);

    assert!(rt.presented("nanofiles-disk-usage-loc-c").is_some());
    assert!(rt.presented("nanofiles-disk-usage-loc-d").is_none());

    // Switching to D:\ moves the usage bar to D:\.
    rt.update(|s, _| {
        if let Some(tab) = s.primary_pane.current_tab_mut() {
            tab.path = r"D:\".into();
        }
    });
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-disk-usage-loc-c").is_none());
    assert!(rt.presented("nanofiles-disk-usage-loc-d").is_some());
}

#[test]
fn mouse_marquee_drag_selects_multiple_entries_in_list_and_grid_views() {
    let emitted: Arc<Mutex<Vec<FilesAction>>> = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    // Start with nothing selected so row 0..3 metadata columns accept marquee drags.
    st.primary_pane.current_tab_mut().unwrap().selected_ids.clear();

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);

    let scroll = rune::Live::get(&rt.state.content_viewport_rect);
    assert!(scroll[2] > 100.0 && scroll[3] > 100.0);
    let start_x = scroll[0] + scroll[2] - 40.0;
    let start_y = scroll[1] + 14.0;
    let end_y = scroll[1] + 92.0;

    rt.pointer_down(start_x, start_y);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(start_x - 30.0, end_y);
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-marquee-box").is_some());
    assert!(rt.state.primary_pane.current_tab().unwrap().selected_ids.len() >= 3);

    rt.pointer_up(start_x - 30.0, end_y);
    rt.frame(1.0 / 60.0);
    assert!(rt.presented("nanofiles-marquee-box").is_none());
    assert!(
        emitted
            .lock()
            .unwrap()
            .iter()
            .any(|a| matches!(a, FilesAction::SetSelectionPaths { paths, .. } if paths.len() >= 3))
    );
}
