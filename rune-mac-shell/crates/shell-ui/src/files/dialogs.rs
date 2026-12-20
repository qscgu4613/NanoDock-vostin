//! Modal dialogs and sheets (`ConfirmDelete`, `Conflict`, `BatchRename`, `NewFolder`)
//! mounted in `DualPlaneOverlayHost`.

use macos_kit::MacTheme;
use macos_kit::controls::{ButtonRole, CheckState, MacButton, MacCheckbox};
use macos_kit::icons::MacIcon;
use macos_kit::overlays::{AlertAction, AlertLayout, MacAlert, MacSheet};
use rune::{El, Key, KeyEvent, TextEdit, TextStyle, Tx, col, row, spacer, text, text_input};

use crate::colors::FilesColors;
use crate::i18n::files::{FilesStrings, files_strings};

use super::model::{FilesAction, FilesDialogState};
use super::state::NanoFilesState;

/// Builds the active modal dialog (`ConfirmDelete`, `Conflict`, `BatchRename`, `NewFolder`).
pub fn build_dialog_overlay(
    state: &NanoFilesState,
    theme: &MacTheme,
    colors: &FilesColors,
) -> Option<El> {
    let s = files_strings(state.locale);
    match &state.dialog {
        FilesDialogState::None => None,
        FilesDialogState::ConfirmEject(path) | FilesDialogState::EjectFailed(path) => {
            let failed = matches!(state.dialog, FilesDialogState::EjectFailed(_));
            let title = if failed { s.sb_eject_failed } else { s.sb_eject };
            let mut alert = MacAlert::new(title, path.clone())
                .key("nf-eject-alert")
                .key_prefix("nf-eject")
                .icon(&MacIcon::HARD_DRIVE)
                .action(AlertAction::cancel(s.dlg_cancel).on_press(|st: &mut NanoFilesState| {
                    st.dialog = FilesDialogState::None;
                }));
            if !failed {
                let target = path.clone();
                alert = alert.action(AlertAction::primary(s.sb_eject).on_press(move |st: &mut NanoFilesState| {
                    st.dialog = FilesDialogState::None;
                    st.dispatch(FilesAction::EjectDisk(target.clone()));
                }));
            }
            Some(col().w_full().h_full().fill(colors.modal_scrim).center().child(alert.build(theme)))
        }
        FilesDialogState::Rename { .. } => Some(build_new_folder_sheet(state, s, theme, colors)),
        FilesDialogState::ConfirmDelete {
            paths,
            permanent,
            dont_ask_again,
        } => Some(build_delete_alert(
            paths.len(),
            *permanent,
            *dont_ask_again,
            s,
            theme,
            colors,
        )),
        FilesDialogState::Conflict {
            source_name,
            dest_path,
        } => Some(build_conflict_alert(source_name, dest_path, s, theme, colors)),
        FilesDialogState::BatchRename {
            paths, start_index, ..
        } => Some(build_batch_rename_sheet(
            state,
            paths,
            *start_index,
            s,
            theme,
            colors,
        )),
        FilesDialogState::NewFolder { .. } => Some(build_new_folder_sheet(state, s, theme, colors)),
        FilesDialogState::AddSidebarGroup { .. } => {
            Some(build_add_sidebar_group_sheet(state, s, theme, colors))
        }
    }
}

fn build_delete_alert(
    count: usize,
    permanent: bool,
    dont_ask_again: bool,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let title = if permanent {
        s.dlg_delete_perm_title
    } else {
        s.dlg_delete_trash_title
    };
    let body = format!(
        "{} ({count} {})",
        if permanent {
            s.dlg_delete_perm_body
        } else {
            s.dlg_delete_trash_body
        },
        s.items_unit
    );
    let confirm_label = if permanent {
        s.ctx_delete_permanently
    } else {
        s.ctx_move_to_trash
    };

    let mut alert = MacAlert::new(title, body)
        .key("nanofiles-delete-alert")
        .key_prefix("nf-del")
        .icon(&MacIcon::TRASH)
        .layout(AlertLayout::SideBySide)
        .action(AlertAction::cancel(s.dlg_cancel).on_press(|st: &mut NanoFilesState| {
            st.dialog = FilesDialogState::None;
            st.dispatch(FilesAction::CancelDialog);
        }))
        .action(AlertAction::destructive(confirm_label).on_press(move |st: &mut NanoFilesState| {
            let suppress = matches!(
                st.dialog,
                FilesDialogState::ConfirmDelete {
                    dont_ask_again: true,
                    ..
                }
            );
            st.dialog = FilesDialogState::None;
            st.dispatch(FilesAction::ConfirmDelete {
                dont_ask_again: suppress,
            });
        }));

    if permanent {
        let checkbox = MacCheckbox::new(if dont_ask_again {
            CheckState::Checked
        } else {
            CheckState::Unchecked
        })
        .key("nanofiles-delete-dont-ask")
        .label(s.dlg_dont_ask_again)
        .on_toggle(|st: &mut NanoFilesState| {
            if let FilesDialogState::ConfirmDelete { dont_ask_again, .. } = &mut st.dialog {
                *dont_ask_again = !*dont_ask_again;
            }
        })
        .build(theme);
        alert = alert.accessory(row().w_full().center_y().pt(2.0).child(checkbox));
    }

    let alert = alert.build(theme);

    col().key("nanofiles-delete-scrim")
        .w_full()
        .h_full()
        .fill(colors.modal_scrim)
        .center()
        .child(alert)
}

fn build_conflict_alert(
    source_name: &str,
    dest_path: &str,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let body = format!("{}\n{source_name}\n{dest_path}", s.dlg_conflict_body);
    let alert = MacAlert::new(s.dlg_conflict_title, body)
        .key("nanofiles-conflict-alert")
        .key_prefix("nf-conf")
        .icon(&MacIcon::EXCLAMATION_TRIANGLE)
        .layout(AlertLayout::Stacked)
        .action(
            AlertAction::primary(s.dlg_conflict_keep_both).on_press(|st: &mut NanoFilesState| {
                st.dialog = FilesDialogState::None;
                st.dispatch(FilesAction::ResolveConflict(2));
            }),
        )
        .action(
            AlertAction::destructive(s.dlg_conflict_replace).on_press(|st: &mut NanoFilesState| {
                st.dialog = FilesDialogState::None;
                st.dispatch(FilesAction::ResolveConflict(0));
            }),
        )
        .action(
            AlertAction::cancel(s.dlg_conflict_skip).on_press(|st: &mut NanoFilesState| {
                st.dialog = FilesDialogState::None;
                st.dispatch(FilesAction::ResolveConflict(1));
            }),
        )
        .build(theme);

    col().key("nanofiles-conflict-scrim")
        .w_full()
        .h_full()
        .fill(colors.modal_scrim)
        .center()
        .child(alert)
}

fn build_batch_rename_sheet(
    state: &NanoFilesState,
    paths: &[String],
    start_index: u32,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    let sample_src = paths
        .first()
        .and_then(|p| p.rsplit(['\\', '/']).next())
        .unwrap_or("file.txt");
    let find_str = state.batch_find_edit.text.as_str();
    let replaced = if find_str.is_empty() {
        sample_src.to_owned()
    } else {
        sample_src.replace(find_str, state.batch_replace_edit.text.as_str())
    };
    let preview_name = format!(
        "{}{replaced}{}",
        state.batch_prefix_edit.text, state.batch_suffix_edit.text
    );

    let submit_paths = paths.to_vec();
    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(spacer())
        .child(
            MacButton::new(s.dlg_cancel)
                .key("nanofiles-br-cancel")
                .cancel_button(true)
                .on_press(|st: &mut NanoFilesState| {
                    st.dialog = FilesDialogState::None;
                    st.dispatch(FilesAction::CancelDialog);
                })
                .build(theme),
        )
        .child(
            MacButton::new(s.dlg_apply)
                .key("nanofiles-br-apply")
                .role(ButtonRole::Prominent)
                .default_button(true)
                .on_press(move |st: &mut NanoFilesState| {
                    let action = FilesAction::SubmitBatchRename {
                        paths: submit_paths.clone(),
                        prefix: st.batch_prefix_edit.text.clone(),
                        suffix: st.batch_suffix_edit.text.clone(),
                        find: st.batch_find_edit.text.clone(),
                        replace: st.batch_replace_edit.text.clone(),
                        start_index,
                    };
                    st.dialog = FilesDialogState::None;
                    st.dispatch(action);
                })
                .build(theme),
        );

    let form = col()
        .w_full()
        .px(20.0)
        .gap(10.0)
        .child(sheet_field_row(
            "br-prefix",
            s.dlg_prefix,
            &state.batch_prefix_edit,
            |st| &mut st.batch_prefix_edit,
            theme,
            colors,
        ))
        .child(sheet_field_row(
            "br-suffix",
            s.dlg_suffix,
            &state.batch_suffix_edit,
            |st| &mut st.batch_suffix_edit,
            theme,
            colors,
        ))
        .child(sheet_field_row(
            "br-find",
            s.dlg_find,
            &state.batch_find_edit,
            |st| &mut st.batch_find_edit,
            theme,
            colors,
        ))
        .child(sheet_field_row(
            "br-replace",
            s.dlg_replace,
            &state.batch_replace_edit,
            |st| &mut st.batch_replace_edit,
            theme,
            colors,
        ))
        .child(
            row()
                .w_full()
                .px(10.0)
                .py(8.0)
                .radius(8.0)
                .fill(colors.quick_look_code_bg)
                .gap(8.0)
                .child(
                    text(format!("{}:", s.dlg_preview))
                        .font(TextStyle::new(11.5, 550.0))
                        .color(palette.label_secondary),
                )
                .child(
                    text(preview_name)
                        .font(TextStyle::new(12.0, 500.0))
                        .color(palette.label_primary)
                        .truncate()
                        .grow(1.0)
                        .shrink(),
                ),
        );

    let sheet = MacSheet::new()
        .key("nanofiles-batch-rename-sheet")
        .title(s.dlg_batch_rename_title)
        .subtitle(s.dlg_batch_rename_subtitle)
        .width(420.0)
        .no_shadow_margin()
        .child(form)
        .footer(footer)
        .build(theme);

    col().key("nanofiles-br-scrim")
        .w_full()
        .h_full()
        .fill(colors.modal_scrim)
        .center()
        .hit()
        .no_window_drag()
        .on_background_press(|st: &mut NanoFilesState, tx: &mut Tx| {
            st.dialog = FilesDialogState::None;
            st.dispatch(FilesAction::CancelDialog);
            tx.focus("nanofiles-root", false);
        })
        .child(
            col()
                .hit()
                .no_window_drag()
                .on_background_press(|_: &mut NanoFilesState| {})
                .child(sheet),
        )
}

fn submit_rename_or_new_folder(st: &mut NanoFilesState, pane: usize, tx: Option<&mut Tx>) {
    let name = st.new_folder_edit.text.trim().to_owned();
    if let FilesDialogState::Rename { pane, path } = &st.dialog {
        if !name.is_empty() {
            let orig = path.rsplit(['\\', '/']).next().unwrap_or_default();
            if name != orig {
                st.dispatch(FilesAction::CommitInlineRename(*pane, path.clone(), name));
            } else {
                st.dispatch(FilesAction::CancelDialog);
            }
            st.dialog = FilesDialogState::None;
            if let Some(tx) = tx {
                tx.focus("nanofiles-root", false);
            }
        }
        return;
    }
    let final_name = if name.is_empty() {
        files_strings(st.locale).dlg_new_folder_placeholder.to_owned()
    } else {
        name
    };
    st.dialog = FilesDialogState::None;
    st.dispatch(FilesAction::SubmitNewFolder(pane, final_name));
    if let Some(tx) = tx {
        tx.focus("nanofiles-root", false);
    }
}

fn build_new_folder_sheet(
    state: &NanoFilesState,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let pane = state.active_pane;
    let renaming = matches!(state.dialog, FilesDialogState::Rename { .. });
    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(spacer())
        .child(
            MacButton::new(s.dlg_cancel)
                .key("nanofiles-nf-cancel")
                .cancel_button(true)
                .on_press(|st: &mut NanoFilesState| {
                    st.dialog = FilesDialogState::None;
                    st.dispatch(FilesAction::CancelDialog);
                })
                .build(theme),
        )
        .child(
            MacButton::new(if renaming { s.ctx_rename } else { s.dlg_create })
                .key("nanofiles-nf-create")
                .role(ButtonRole::Prominent)
                .default_button(true)
                .on_press(move |st: &mut NanoFilesState| {
                    submit_rename_or_new_folder(st, pane, None);
                })
                .build(theme),
        );

    let palette = theme.palette();
    let body = col().w_full().px(20.0).child(
        row()
            .w_full()
            .gap(10.0)
            .center_y()
            .child(
                text(s.col_name)
                    .w(74.0)
                    .font(TextStyle::new(12.0, 500.0))
                    .color(palette.label_secondary),
            )
            .child(
                row()
                    .grow(1.0)
                    .shrink()
                    .h(26.0)
                    .px(8.0)
                    .radius(6.0)
                    .center_y()
                    .fill(colors.input_well_bg)
                    .border(1.0, colors.input_well_border)
                    .on_mount(|_st: &mut NanoFilesState, tx: &mut Tx| {
                        tx.focus("nf-name", false);
                    })
                    .child(
                        text_input(&state.new_folder_edit, TextStyle::new(12.5, 430.0))
                            .key("nf-name")
                            .label(s.col_name)
                            .single_line()
                            .select_all_on_focus(false)
                            .grow(1.0)
                            .shrink()
                            .color(palette.label_primary)
                            .on_edit(|st: &mut NanoFilesState| &mut st.new_folder_edit)
                            .on_input_change(|_: &mut NanoFilesState, _tx: &mut Tx| {})
                            .on_submit(move |st: &mut NanoFilesState, tx: &mut Tx| {
                                submit_rename_or_new_folder(st, pane, Some(tx));
                            })
                            .on_input_key(|st: &mut NanoFilesState, ev: &KeyEvent, tx: &mut Tx| {
                                if ev.key == Key::Escape {
                                    st.dialog = FilesDialogState::None;
                                    st.dispatch(FilesAction::CancelDialog);
                                    tx.focus("nanofiles-root", false);
                                    true
                                } else {
                                    false
                                }
                            }),
                    ),
            ),
    );

    let sheet = MacSheet::new()
        .key("nanofiles-new-folder-sheet")
        .title(if renaming { s.ctx_rename } else { s.dlg_new_folder_title })
        .width(360.0)
        .no_shadow_margin()
        .child(body)
        .footer(footer)
        .build(theme);

    col().key("nanofiles-nf-scrim")
        .w_full()
        .h_full()
        .fill(colors.modal_scrim)
        .center()
        .hit()
        .no_window_drag()
        .on_background_press(|st: &mut NanoFilesState, tx: &mut Tx| {
            st.dialog = FilesDialogState::None;
            st.dispatch(FilesAction::CancelDialog);
            tx.focus("nanofiles-root", false);
        })
        .child(
            col()
                .hit()
                .no_window_drag()
                .on_background_press(|_: &mut NanoFilesState| {})
                .child(sheet),
        )
}

fn build_add_sidebar_group_sheet(
    state: &NanoFilesState,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let footer = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(spacer())
        .child(
            MacButton::new(s.dlg_cancel)
                .key("nanofiles-sg-cancel")
                .cancel_button(true)
                .on_press(|st: &mut NanoFilesState| {
                    st.dialog = FilesDialogState::None;
                    st.dispatch(FilesAction::CancelDialog);
                })
                .build(theme),
        )
        .child(
            MacButton::new(s.dlg_create)
                .key("nanofiles-sg-create")
                .role(ButtonRole::Prominent)
                .default_button(true)
                .on_press(|st: &mut NanoFilesState| {
                    let name = st.sidebar_group_edit.text.trim().to_owned();
                    let final_name = if name.is_empty() {
                        files_strings(st.locale).dlg_add_group_placeholder.to_owned()
                    } else {
                        name
                    };
                    if let FilesDialogState::AddSidebarGroup { paths, .. } = std::mem::take(&mut st.dialog) {
                    st.dispatch(if paths.is_empty() {
                        FilesAction::AddSidebarGroup(final_name)
                    } else {
                        FilesAction::CreatePinnedGroup { name: final_name, paths }
                    });
                }
                })
                .build(theme),
        );

    let body = col().w_full().px(20.0).child(sheet_field_row(
        "sb-group-name",
        s.col_name,
        &state.sidebar_group_edit,
        |st| &mut st.sidebar_group_edit,
        theme,
        colors,
    ));

    let sheet = MacSheet::new()
        .key("nanofiles-add-group-sheet")
        .title(s.dlg_add_group_title)
        .width(360.0)
        .no_shadow_margin()
        .child(body)
        .footer(footer)
        .build(theme);

    col().key("nanofiles-sg-scrim")
        .w_full()
        .h_full()
        .fill(colors.modal_scrim)
        .center()
        .hit()
        .no_window_drag()
        .on_background_press(|st: &mut NanoFilesState, tx: &mut Tx| {
            st.dialog = FilesDialogState::None;
            st.dispatch(FilesAction::CancelDialog);
            tx.focus("nanofiles-root", false);
        })
        .child(
            col()
                .hit()
                .no_window_drag()
                .on_background_press(|_: &mut NanoFilesState| {})
                .child(sheet),
        )
}

fn sheet_field_row(
    key: &'static str,
    label: &'static str,
    edit: &TextEdit,
    lens: fn(&mut NanoFilesState) -> &mut TextEdit,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    row()
        .w_full()
        .gap(10.0)
        .center_y()
        .child(
            text(label)
                .w(74.0)
                .font(TextStyle::new(12.0, 500.0))
                .color(palette.label_secondary),
        )
        .child(
            row()
                .grow(1.0)
                .shrink()
                .h(26.0)
                .px(8.0)
                .radius(6.0)
                .center_y()
                .fill(colors.input_well_bg)
                .border(1.0, colors.input_well_border)
                .child(
                    text_input(edit, TextStyle::new(12.5, 430.0))
                        .key(key)
                        .label(label)
                        .single_line()
                        .grow(1.0)
                        .shrink()
                        .color(palette.label_primary)
                        .on_edit(lens)
                        .on_input_change(|_: &mut NanoFilesState, _tx: &mut Tx| {})
                        .on_input_key(|st: &mut NanoFilesState, ev: &KeyEvent, tx: &mut Tx| {
                            if ev.key == Key::Escape {
                                st.dialog = FilesDialogState::None;
                                st.dispatch(FilesAction::CancelDialog);
                                tx.focus("nanofiles-root", false);
                                true
                            } else {
                                false
                            }
                        }),
                ),
        )
}
