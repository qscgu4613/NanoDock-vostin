//! Deterministic `--snap` offline visual verification scenes for NanoFiles.

use rune::Pixels;
use shell_ui::files::{
    FilesBreadcrumbItem, FilesEntryIconKind, FilesEntryItem, FilesQuickLookState, FilesShelfItem,
    FilesTabState, FilesToolbarMenu, NanoFilesState, QuickLookPreviewKind,
};
use shell_ui::i18n::files::files_strings;

pub(super) type FilesSceneEntry = (&'static str, fn(&mut NanoFilesState));

/// Named offline snapshot scenes registered on the `"files"` Rune `AppSpec`.
pub(super) const FILES_SCENES: &[FilesSceneEntry] = &[
    ("files-home-light", |st| scene_home(st, false, false)),
    ("files-home-dark", |st| scene_home(st, true, false)),
    ("files-home-rt", |st| scene_home(st, true, true)),
    ("files-light", scene_files_light),
    ("files-dark", scene_files_dark),
    ("files-rt", scene_files_rt),
    ("files-context-light", |state| scene_context(state, false, false)),
    ("files-context-dark", |state| scene_context(state, true, false)),
    ("files-context-rt", |state| scene_context(state, true, true)),
    ("files-context-archive-enabled", |state| {
        scene_context_archive(state, false, true);
    }),
    ("files-context-archive-disabled", |state| {
        scene_context_archive(state, false, false);
    }),
    ("files-sidebar-right", |state| {
        scene_files_dark(state);
        state.sidebar_on_right = true;
        state.open_toolbar_menu = Some(FilesToolbarMenu::SidebarMore);
    }),
    ("files-quicklook-dark", scene_files_quicklook_dark),
    ("files-columns-light", |state| scene_files_columns_image(state, false, false)),
    ("files-columns-dark", |state| scene_files_columns_image(state, true, false)),
    ("files-columns-rt", |state| scene_files_columns_image(state, true, true)),
    ("files-columns-text-dark", scene_files_columns_text_dark),
    ("files-multitab-dark", scene_files_multitab_dark),
    ("files-ux-light", |state| scene_ux_showcase(state, false, false)),
    ("files-ux-dark", |state| scene_ux_showcase(state, true, false)),
    ("files-ux-rt", |state| scene_ux_showcase(state, true, true)),
    ("files-delete-confirm-dark", scene_delete_confirm_dark),
];

/// Applies a named `--scene` preset when starting in headless single-window mode.
pub(super) fn apply_initial_scene(state: &mut NanoFilesState, scene_name: &str) {
    for &(name, apply) in FILES_SCENES {
        if name == scene_name {
            apply(state);
            return;
        }
    }
}

fn seed_sample_shelf(state: &mut NanoFilesState) {
    state.show_drop_shelf = true;
    state.shelf_items = vec![
        FilesShelfItem {
            path: r"C:\Users\Alex\Downloads\profile-config.yaml".into(),
            name: "profile-config.yaml".into(),
            is_dir: false,
            icon: FilesEntryIconKind::Code,
        },
        FilesShelfItem {
            path: r"C:\Users\Alex\Downloads\2026综合测评资料".into(),
            name: "2026综合测评资料".into(),
            is_dir: true,
            icon: FilesEntryIconKind::Folder,
        },
    ];
}

fn scene_context_archive(state: &mut NanoFilesState, dark: bool, archive_enabled: bool) {
    *state = NanoFilesState::sample_state(dark, false, false);
    state.archive_enabled = archive_enabled;
    seed_sample_shelf(state);
    state.context_menu = shell_ui::files::FilesContextMenuState {
        open: true,
        x_dip: 320.0,
        y_dip: 90.0,
        target_paths: vec![r"C:\Users\Alex\Downloads\project-release.zip".into()],
        extra_shell_items: vec![
            (901, "7-Zip -> 解压到当前文件夹".into()),
            (902, "7-Zip -> 添加到压缩包…".into()),
        ],
        ..Default::default()
    };
}

fn scene_context(state: &mut NanoFilesState, dark: bool, reduce: bool) {
    *state = NanoFilesState::sample_state(dark, reduce, false);
    seed_sample_shelf(state);
    state.context_menu = shell_ui::files::FilesContextMenuState {
        open: true,
        x_dip: 156.0,
        y_dip: 58.0,
        target_paths: vec![state.shelf_items[0].path.clone()],
        from_shelf: true,
        ..Default::default()
    };
}

fn build_procedural_gradient_pixels(width: u32, height: u32) -> Pixels {
    let mut rgba = Vec::with_capacity((width as usize) * (height as usize) * 4);
    let w_f = width.max(1) as f32;
    let h_f = height.max(1) as f32;
    for y in 0..height {
        let ty = y as f32 / h_f;
        for x in 0..width {
            let tx = x as f32 / w_f;
            let dx = tx - 0.68;
            let dy = ty - 0.32;
            let glow = (1.0 - ((dx * dx + dy * dy).sqrt() * 2.1)).clamp(0.0, 1.0);
            let r = (28.0 + 185.0 * tx + 52.0 * (1.0 - ty) + 70.0 * glow).clamp(0.0, 255.0) as u8;
            let g = (42.0 + 96.0 * (1.0 - ty) + 64.0 * tx * (1.0 - ty) + 58.0 * glow)
                .clamp(0.0, 255.0) as u8;
            let b = (118.0 + 115.0 * (1.0 - tx) + 54.0 * ty + 35.0 * glow).clamp(0.0, 255.0) as u8;
            rgba.extend_from_slice(&[r, g, b, 255]);
        }
    }
    Pixels::from_rgba(width, height, rgba)
}

struct ExtraTabSpec<'a> {
    id: u64,
    title: &'a str,
    path: &'a str,
    item_unit: &'a str,
    item_name: &'a str,
    kind_label: &'a str,
    size_label: &'a str,
    icon_kind: FilesEntryIconKind,
}

fn make_extra_tab(spec: ExtraTabSpec<'_>) -> FilesTabState {
    let item_path = format!(r"{}\{}", spec.path, spec.item_name);
    FilesTabState {
        id: spec.id,
        title: spec.title.to_owned(),
        path: spec.path.to_owned(),
        breadcrumbs: vec![
            FilesBreadcrumbItem {
                label: "C:".into(),
                path: r"C:\".into(),
                is_archive_root: false,
            },
            FilesBreadcrumbItem {
                label: spec.title.to_owned(),
                path: spec.path.to_owned(),
                is_archive_root: false,
            },
        ],
        entries: vec![FilesEntryItem {
            id: format!("tab-{}-item-0", spec.id),
            path: item_path,
            name: spec.item_name.to_owned(),
            display_name: spec.item_name.to_owned(),
            kind_label: spec.kind_label.to_owned(),
            size_label: spec.size_label.to_owned(),
            modified_label: "2026/12/15 16:40".into(),
            is_dir: false,
            is_archive: false,
            is_hidden: false,
            depth: 0,
            expanded: false,
            has_children: false,
            icon_kind: spec.icon_kind,
            thumbnail: None,
        }],
        selected_ids: Vec::new(),
        filter: Default::default(),
        focused_index: None,
        can_go_back: true,
        can_go_forward: false,
        can_go_up: true,
        scroll_offset: 0.0,
        pending_reveal: None,
        loading: false,
        status_text: format!("1 {}", spec.item_unit),
        is_home: false,
        is_archive_view: false,
        column_levels: Vec::new(),
        column_preview: None,
    }
}

pub(super) fn scene_files_light(state: &mut NanoFilesState) {
    *state = NanoFilesState::sample_state(false, false, false);
    seed_sample_shelf(state);
}

pub(super) fn scene_files_dark(state: &mut NanoFilesState) {
    *state = NanoFilesState::sample_state(true, false, false);
    seed_sample_shelf(state);
}

pub(super) fn scene_files_rt(state: &mut NanoFilesState) {
    *state = NanoFilesState::sample_state(true, true, false);
    seed_sample_shelf(state);
}

pub(super) fn scene_files_quicklook_dark(state: &mut NanoFilesState) {
    *state = NanoFilesState::sample_state(true, false, false);
    seed_sample_shelf(state);
    if let Some(tab) = state.primary_pane.current_tab_mut() {
        tab.selected_ids = vec!["dl-img".into()];
    }
    let px = build_procedural_gradient_pixels(480, 320);
    state.quick_look = FilesQuickLookState {
        visible: true,
        title: "wallpaper-tahoe.png".into(),
        path: r"C:\Users\Alex\Downloads\wallpaper-tahoe.png".into(),
        kind_label: "PNG".into(),
        size_label: "1.6 MB".into(),
        modified_label: "2026/08/21 08:30".into(),
        preview_kind: QuickLookPreviewKind::Image(Some(px), 1536, 1024),
    };
}

pub(super) fn scene_files_multitab_dark(state: &mut NanoFilesState) {
    *state = NanoFilesState::sample_state(true, false, false);
    seed_sample_shelf(state);
    let s = files_strings(state.locale);
    state.active_pane = 0;
    state.primary_pane.tabs.push(make_extra_tab(ExtraTabSpec {
        id: 10,
        title: s.folder_desktop,
        path: r"C:\Users\Alex\Desktop",
        item_unit: s.items_unit,
        item_name: "release-notes.md",
        kind_label: "Markdown",
        size_label: "18 KB",
        icon_kind: FilesEntryIconKind::Document,
    }));
    state.primary_pane.active_tab = 0;
}

fn scene_home(state: &mut NanoFilesState, dark: bool, reduced: bool) {
    *state = NanoFilesState::sample_state(dark, reduced, false);
    // Home scenes cover an installation with no cloud drives mounted.
    state.sidebar_items.retain(|item| item.section != shell_ui::files::FilesSidebarSectionKind::Cloud);
    let title = files_strings(state.locale).home_folder;
    let tab = state.active_tab_mut().unwrap();
    let recent_files = tab.entries.iter().filter(|item| !item.is_dir).map(|item|
        shell_ui::files::HomeItem {
            path: item.path.clone(), name: item.name.clone(),
            accessed: item.modified_label.clone(), icon: item.icon_kind,
        }).collect();
    *tab = FilesTabState { title: title.into(), path: shell_ui::files::HOME_PATH.into(), is_home: true, ..Default::default() };
    state.recent_files = recent_files;
}

fn scene_ux_showcase(state: &mut NanoFilesState, dark: bool, reduce: bool) {
    *state = NanoFilesState::sample_state(dark, reduce, false);
    state.show_drop_shelf = false;
    state.sidebar_items.retain(|item| {
        matches!(
            item.section,
            shell_ui::files::FilesSidebarSectionKind::Locations
                | shell_ui::files::FilesSidebarSectionKind::Network
        ) || item.id == "qa-home"
            || item.id == "qa-downloads"
    });
    if let Some(tab) = state.primary_pane.current_tab_mut() {
        tab.path = r"C:\".into();
    }
    state.cut_paths = vec![r"C:\Users\Alex\Downloads\orca-macos-26.2-arm64.dmg".into()];
    state.open_context_submenu = Some("open-with");
    state.context_menu = shell_ui::files::FilesContextMenuState {
        open: true,
        x_dip: 320.0,
        y_dip: 92.0,
        target_paths: vec![r"C:\Users\Alex\Downloads\profile-config.yaml".into()],
        open_with_apps: vec![
            shell_ui::files::FilesOpenWithApp {
                id: r"C:\Apps\Code.exe".into(),
                name: "Visual Studio Code".into(),
                icon: Some(build_procedural_gradient_pixels(32, 32)),
            },
            shell_ui::files::FilesOpenWithApp {
                id: r"C:\Windows\notepad.exe".into(),
                name: "记事本".into(),
                icon: Some(build_procedural_gradient_pixels(32, 32)),
            },
        ],
        ..Default::default()
    };
}

fn scene_delete_confirm_dark(state: &mut NanoFilesState) {
    *state = NanoFilesState::sample_state(true, false, false);
    if let Some(tab) = state.primary_pane.current_tab_mut() {
        tab.path = r"C:\".into();
    }
    state.dialog = shell_ui::files::FilesDialogState::ConfirmDelete {
        paths: vec![
            r"C:\Users\Alex\Downloads\profile-config.yaml".into(),
            r"C:\Users\Alex\Downloads\nanodock-assets.zip".into(),
        ],
        permanent: true,
        dont_ask_again: true,
    };
}

fn scene_files_columns_image(state: &mut NanoFilesState, dark: bool, reduce: bool) {
    *state = NanoFilesState::sample_state(dark, reduce, false);
    state.view_mode = shell_ui::files::FilesViewMode::Columns;
    let img_path = r"C:\Users\Alex\Downloads\wallpaper-tahoe-sunrise.png".to_owned();
    let preview_px = build_procedural_gradient_pixels(640, 400);
    if let Some(tab) = state.primary_pane.current_tab_mut() {
        tab.column_levels.clear();
        tab.entries.insert(
            0,
            FilesEntryItem {
                id: "dl-photo".into(),
                path: img_path.clone(),
                name: "wallpaper-tahoe-sunrise.png".into(),
                display_name: "wallpaper-tahoe-sunrise.png".into(),
                kind_label: "PNG 图像".into(),
                size_label: "2.4 MB".into(),
                modified_label: "2026/12/18 09:15".into(),
                is_dir: false,
                is_archive: false,
                is_hidden: false,
                icon_kind: FilesEntryIconKind::Image,
                thumbnail: Some(preview_px.clone()),
                depth: 0,
                expanded: false,
                has_children: false,
            },
        );
        tab.selected_ids = vec!["dl-photo".into()];
        tab.focused_index = Some(0);
    }
    state.inline_preview = Some((
        img_path,
        QuickLookPreviewKind::Image(Some(preview_px), 1920, 1200),
    ));
}

fn scene_files_columns_text_dark(state: &mut NanoFilesState) {
    *state = NanoFilesState::sample_state(true, false, false);
    state.view_mode = shell_ui::files::FilesViewMode::Columns;
    if let Some(tab) = state.primary_pane.current_tab_mut() {
        tab.column_levels.clear();
        tab.selected_ids = vec!["dl-yaml".into()];
        tab.focused_index = Some(1);
    }
    state.inline_preview = Some((
        r"C:\Users\Alex\Downloads\profile-config.yaml".into(),
        QuickLookPreviewKind::Text {
            content: "version: 2\nworkspace: NanoDock\nwindow_open_behavior: prefer_existing\nfiles:\n  view: columns\n  column_width: 380\n  inline_quick_look: true\n  folders_first: true\n  drop_shelf: enabled\n".into(),
            language: "yaml".into(),
            truncated: false,
        },
    ));
}
