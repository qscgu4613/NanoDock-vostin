//! Focused unit tests for NanoFiles inline rename and rename modal dismissal.

use std::sync::{Arc, Mutex};

use rune::{Env, Key, KeyEvent, Runtime};

use super::{
    FilesAction, FilesDialogState, FilesViewMode, NANOFILES_DEFAULT_SIZE, NanoFilesState,
    files_view,
};

#[test]
fn inline_rename_f2_exits_on_escape_and_outside_click_across_all_views() {
    for mode in [FilesViewMode::List, FilesViewMode::Grid, FilesViewMode::Columns] {
        let emitted = Arc::new(Mutex::new(Vec::new()));
        let sink = emitted.clone();
        let mut st = NanoFilesState::sample_state(false, false, false);
        st.view_mode = mode;
        st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));

        let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);

        // 1. F2 starts inline rename, mounts and focuses the inline input, and Escape cancels cleanly.
        rt.key(KeyEvent::from(Key::Function(2)));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.inline_rename_path.is_some(),
            "F2 should enter inline rename in {mode:?}"
        );
        assert!(
            rt.find("nanofiles-inline-rename-input").is_some(),
            "inline rename input should mount in {mode:?}"
        );
        rt.key(KeyEvent::from(Key::Escape));
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.inline_rename_path.is_none(),
            "Escape must exit inline rename in {mode:?}"
        );
        assert!(
            emitted
                .lock()
                .unwrap()
                .iter()
                .any(|a| matches!(a, FilesAction::CancelInlineRename)),
            "Escape must dispatch CancelInlineRename in {mode:?}"
        );

        // 2. Clicking empty background space outside the rename box also exits inline rename.
        emitted.lock().unwrap().clear();
        rt.key(KeyEvent::from(Key::Function(2)));
        rt.frame(1.0 / 60.0);
        assert!(rt.state.inline_rename_path.is_some());

        // Click on the empty pane area well outside the rename input.
        let click_pt = if mode == FilesViewMode::Columns {
            let (cx, cy) = rt.find("nanofiles-col-p0-0").unwrap();
            (cx, cy + 120.0)
        } else {
            let vp = rune::Live::get(&rt.state.content_viewport_rect);
            (vp[0] + vp[2] - 24.0, vp[1] + vp[3] - 24.0)
        };
        rt.pointer_move(click_pt.0, click_pt.1);
        rt.pointer_down(click_pt.0, click_pt.1);
        rt.pointer_up(click_pt.0, click_pt.1);
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.inline_rename_path.is_none(),
            "Clicking outside blank area must exit inline rename in {mode:?}"
        );
    }
}

#[test]
fn rename_dialog_exits_on_escape_and_scrim_outside_click() {
    let emitted = Arc::new(Mutex::new(Vec::new()));
    let sink = emitted.clone();
    let mut st = NanoFilesState::sample_state(false, false, false);
    st.on_action = Some(Arc::new(move |act| sink.lock().unwrap().push(act)));
    st.new_folder_edit = NanoFilesState::rename_text_edit("notes.txt".into(), false);
    assert_eq!(st.new_folder_edit.anchor, 0);
    assert_eq!(st.new_folder_edit.focus, 5);
    st.dialog = FilesDialogState::Rename {
        pane: 0,
        path: r"C:\Users\Demo\notes.txt".into(),
    };

    let mut rt = Runtime::new(st, files_view, NANOFILES_DEFAULT_SIZE, Env::new(false, 1.0));
    rt.frame(0.0);
    rt.frame(1.0 / 60.0);
    assert!(rt.find("nf-name").is_some());

    // Escape closes the rename dialog even while the text field holds focus.
    rt.key(KeyEvent::from(Key::Escape));
    rt.frame(1.0 / 60.0);
    assert_eq!(rt.state.dialog, FilesDialogState::None);

    // Clicking the outer scrim closes the rename dialog too.
    rt.update(|s, _| {
        s.dialog = FilesDialogState::Rename {
            pane: 0,
            path: r"C:\Users\Demo\notes.txt".into(),
        };
    });
    rt.frame(2.0 / 60.0);
    rt.frame(3.0 / 60.0);
    rt.pointer_move(20.0, 20.0);
    rt.pointer_down(20.0, 20.0);
    rt.pointer_up(20.0, 20.0);
    rt.frame(4.0 / 60.0);
    assert_eq!(rt.state.dialog, FilesDialogState::None);
}
