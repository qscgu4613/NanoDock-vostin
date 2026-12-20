//! Unit tests for NanoFiles Miller Columns default wide width, draggable column dividers,
//! and containerless inline Quick Look + metadata preview pane.

use rune::{Env, Pixels, Runtime};

use super::{
    DEFAULT_MILLER_COLUMN_W_DIP, FilesEntryIconKind, FilesEntryItem, FilesViewMode,
    INSPECTOR_MIN_W_DIP, MIN_MILLER_COLUMN_W_DIP, NANOFILES_DEFAULT_SIZE, NanoFilesState,
    QuickLookPreviewKind, files_view,
};

fn build_columns_runtime(state: NanoFilesState) -> Runtime<NanoFilesState> {
    let dark = state.dark;
    let mut rt = Runtime::new(state, files_view, NANOFILES_DEFAULT_SIZE, Env::new(dark, 1.0));
    rt.frame(0.0);
    rt
}

fn find_rect(rt: &Runtime<NanoFilesState>, key: &str) -> [f32; 4] {
    rt.presented(key)
        .map(|(rect, _)| rect)
        .unwrap_or_else(|| panic!("expected node `{key}` in rendered tree"))
}

#[test]
fn single_column_uses_wider_default_and_clamps_to_preserve_inspector() {
    let mut state = NanoFilesState::sample_state(false, false, false);
    state.view_mode = FilesViewMode::Columns;
    if let Some(tab) = state.primary_pane.current_tab_mut() {
        tab.column_levels.clear();
    }
    let rt = build_columns_runtime(state);
    let col_rect = find_rect(&rt, "nanofiles-col-p0-0");
    let inspector_rect = find_rect(&rt, "nanofiles-inspector-panel");

    assert!(
        (col_rect[2] - DEFAULT_MILLER_COLUMN_W_DIP).abs() < 1.5,
        "expected wide default column width ~{DEFAULT_MILLER_COLUMN_W_DIP}, got {}",
        col_rect[2]
    );
    assert!(
        col_rect[2] > 320.0,
        "default column width must be noticeably wider than legacy 220 DIP"
    );
    assert!(
        inspector_rect[2] >= INSPECTOR_MIN_W_DIP - 1.0,
        "inspector column must keep at least {INSPECTOR_MIN_W_DIP} DIP, got {}",
        inspector_rect[2]
    );
}

#[test]
fn dragging_column_divider_resizes_column_and_reset_restores_default() {
    let mut state = NanoFilesState::sample_state(true, false, false);
    state.view_mode = FilesViewMode::Columns;
    if let Some(tab) = state.primary_pane.current_tab_mut() {
        tab.column_levels.clear();
    }
    let mut rt = build_columns_runtime(state);
    let before_col = find_rect(&rt, "nanofiles-col-p0-0");
    let splitter = find_rect(&rt, "nanofiles-col-splitter-p0-0");
    let sx = splitter[0] + splitter[2] * 0.5;
    let sy = splitter[1] + splitter[3] * 0.5;

    // Drag divider right by +110 DIP to widen the file list column.
    rt.pointer_move(sx, sy);
    rt.pointer_down(sx, sy);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(sx + 110.0, sy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(sx + 110.0, sy);
    rt.frame(1.0 / 60.0);

    let widened_col = find_rect(&rt, "nanofiles-col-p0-0");
    assert!(
        widened_col[2] > before_col[2] + 90.0,
        "expected column to widen after dragging right: before={}, after={}",
        before_col[2],
        widened_col[2]
    );

    // Drag far left to verify clamping at MIN_MILLER_COLUMN_W_DIP.
    let splitter2 = find_rect(&rt, "nanofiles-col-splitter-p0-0");
    let sx2 = splitter2[0] + splitter2[2] * 0.5;
    rt.pointer_move(sx2, sy);
    rt.pointer_down(sx2, sy);
    rt.frame(1.0 / 60.0);
    rt.pointer_move(sx2 - 500.0, sy);
    rt.frame(1.0 / 60.0);
    rt.pointer_up(sx2 - 500.0, sy);
    rt.frame(1.0 / 60.0);

    let min_col = find_rect(&rt, "nanofiles-col-p0-0");
    assert!(
        (min_col[2] - MIN_MILLER_COLUMN_W_DIP).abs() < 1.5,
        "expected min clamp ~{MIN_MILLER_COLUMN_W_DIP}, got {}",
        min_col[2]
    );

    // Reset restores adaptive default width.
    rt.update(|st, tx| {
        tx.instant();
        st.reset_column_width(0);
    });
    rt.frame(1.0 / 60.0);
    let reset_col = find_rect(&rt, "nanofiles-col-p0-0");
    assert!(
        (reset_col[2] - DEFAULT_MILLER_COLUMN_W_DIP).abs() < 1.5,
        "expected reset width ~{DEFAULT_MILLER_COLUMN_W_DIP}, got {}",
        reset_col[2]
    );
}

#[test]
fn inline_quick_look_renders_image_text_and_archive_without_outer_container() {
    let img_path = r"C:\Users\Alex\Downloads\sample.png".to_owned();
    let px = Pixels::from_rgba(320, 200, vec![120; 320 * 200 * 4]);

    let mut state = NanoFilesState::sample_state(true, false, false);
    state.view_mode = FilesViewMode::Columns;
    if let Some(tab) = state.primary_pane.current_tab_mut() {
        tab.column_levels.clear();
        tab.entries.insert(
            0,
            FilesEntryItem {
                id: "img-0".into(),
                path: img_path.clone(),
                name: "sample.png".into(),
                display_name: "sample.png".into(),
                kind_label: "PNG".into(),
                size_label: "1.2 MB".into(),
                modified_label: "2026/12/18 10:00".into(),
                is_dir: false,
                is_archive: false,
                is_hidden: false,
                depth: 0,
                expanded: false,
                has_children: false,
                icon_kind: FilesEntryIconKind::Image,
                thumbnail: Some(px.clone()),
            },
        );
        tab.selected_ids = vec!["img-0".into()];
    }
    state.inline_preview = Some((img_path, QuickLookPreviewKind::Image(Some(px), 1920, 1080)));

    let mut rt = build_columns_runtime(state);
    let img_rect = find_rect(&rt, "nanofiles-inspector-preview-image");
    assert!(
        img_rect[2] > 140.0 && img_rect[3] > 80.0,
        "expected spacious bare image preview, got {:?}",
        img_rect
    );
    assert!(
        rt.presented("nanofiles-inspector-preview-icon").is_none(),
        "image preview should replace icon placeholder"
    );

    // Switch selection to YAML text file with inline text preview.
    let yaml_path = r"C:\Users\Alex\Downloads\profile-config.yaml".to_owned();
    let yaml_for_text = yaml_path.clone();
    rt.update(move |st, _| {
        if let Some(tab) = st.primary_pane.current_tab_mut() {
            tab.selected_ids = vec!["dl-yaml".into()];
        }
        st.inline_preview = Some((
            yaml_for_text,
            QuickLookPreviewKind::Text {
                content: "version: 2\nworkspace: NanoDock\n".into(),
                language: "yaml".into(),
                truncated: false,
            },
        ));
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("nanofiles-inspector-preview-text").is_some(),
        "expected bare text preview node in inspector hero position"
    );

    // Switch preview payload to Archive contents list.
    rt.update(move |st, _| {
        st.inline_preview = Some((
            yaml_path,
            QuickLookPreviewKind::Archive {
                items: vec![
                    ("README.md".into(), "4.2 KB".into()),
                    ("Cargo.toml".into(), "1.8 KB".into()),
                ],
                total: 2,
            },
        ));
    });
    rt.frame(1.0 / 60.0);
    assert!(
        rt.presented("nanofiles-inspector-preview-archive").is_some(),
        "expected bare archive listing preview node in inspector hero position"
    );
}
