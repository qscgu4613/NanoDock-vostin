//! Second-row `40 DIP` command action bar (New, Cut, Copy, Paste, Rename, Move, Delete, Sort)
//! with compact status/transfer indicators and an expandable right-aligned search field.

use macos_kit::MacTheme;
use macos_kit::icons::MacIcon;
use rune::{
    Color, El, Icon, Key, KeyEvent, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text,
    text_input,
};

use crate::colors::FilesColors;
use crate::i18n::files::{FilesStrings, files_strings};

use super::model::{FilesAction, FilesToolbarMenu, NANOFILES_COMMAND_BAR_HEIGHT_DIP};
use super::state::NanoFilesState;

/// Pure vector scissors icon for Cut.
pub(super) const ICON_CUT: Icon = Icon {
    name: "nf-cmd-cut",
    view: 16.0,
    body: r#"<circle cx="4.6" cy="11.5" r="2.0" fill="none" stroke="currentColor" stroke-width="1.35"/><circle cx="11.4" cy="11.5" r="2.0" fill="none" stroke="currentColor" stroke-width="1.35"/><path d="M5.9 10.0L11.5 2.8M10.1 10.0L4.5 2.8" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#,
};

/// Pure vector overlapping sheets icon for Copy.
pub(super) const ICON_COPY: Icon = Icon {
    name: "nf-cmd-copy",
    view: 16.0,
    body: r#"<rect x="5.4" y="4.6" width="7.6" height="9.0" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.35"/><path d="M10.4 4.6V3.6A1.4 1.4 0 0 0 9.0 2.2H4.2A1.4 1.4 0 0 0 2.8 3.6v6.6a1.4 1.4 0 0 0 1.4 1.4h1.2" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round"/>"#,
};

/// Pure vector clipboard icon for Paste.
pub(super) const ICON_PASTE: Icon = Icon {
    name: "nf-cmd-paste",
    view: 16.0,
    body: r#"<rect x="3.2" y="3.6" width="9.6" height="10.2" rx="1.6" fill="none" stroke="currentColor" stroke-width="1.35"/><rect x="5.6" y="2.0" width="4.8" height="2.6" rx="1.0" fill="none" stroke="currentColor" stroke-width="1.3"/><path d="M5.6 8.2h4.8M5.6 10.8h3.4" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round"/>"#,
};

/// Pure vector text-edit cursor icon for Rename.
pub(super) const ICON_RENAME: Icon = Icon {
    name: "nf-cmd-rename",
    view: 16.0,
    body: r#"<rect x="1.8" y="4.5" width="12.4" height="7.0" rx="1.8" fill="none" stroke="currentColor" stroke-width="1.3"/><path d="M10.2 2.4v11.2M8.8 2.4h2.8M8.8 13.6h2.8M4.2 8.0h4.2" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round"/>"#,
};

/// Pure vector folder-with-arrow icon for Move.
const ICON_MOVE: Icon = Icon {
    name: "nf-cmd-move",
    view: 16.0,
    body: r#"<path d="M2.2 4.6A1.4 1.4 0 0 1 3.6 3.2h2.6l1.2 1.3h5.0a1.4 1.4 0 0 1 1.4 1.4v5.6a1.4 1.4 0 0 1-1.4 1.4H3.6a1.4 1.4 0 0 1-1.4-1.4V4.6z" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linejoin="round"/><path d="M5.8 8.7h4.4M8.4 6.9l1.8 1.8-1.8 1.8" fill="none" stroke="currentColor" stroke-width="1.3" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

/// Builds the second-row `40 DIP` command action bar placed directly below the path navigation bar.
pub fn build_command_bar(
    state: &NanoFilesState,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let s = files_strings(state.locale);
    let left_actions = build_left_actions(state, s, theme, colors);
    let status_cluster = build_status_and_transfers(state, s, theme, colors);
    let search_cluster = build_expandable_search(state, s, theme, colors);

    col()
        .key("nanofiles-command-bar-wrap")
        .w_full()
        .child(
            row()
                .key("nanofiles-command-bar")
                .role("toolbar")
                .w_full()
                .h(NANOFILES_COMMAND_BAR_HEIGHT_DIP)
                .px(12.0)
                .gap(6.0)
                .center_y()
                .fill(colors.command_bar_bg)
                .child(left_actions)
                .child(spacer().window_drag())
                .child(status_cluster)
                .child(search_cluster),
        )
        .child(
            el().w_full()
                .h(theme.hairline_dip())
                .fill(colors.hairline)
                .a11y_hidden(),
        )
}

struct CmdBtn {
    key: &'static str,
    glyph: &'static Icon,
    label: &'static str,
    enabled: bool,
    active: bool,
    dropdown: bool,
}

fn build_left_actions(
    state: &NanoFilesState,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let pane = state.active_pane;
    let tab = state.active_tab();
    let sel_count = tab.map_or(0, |t| t.selected_ids.len());
    let has_selection = sel_count > 0;
    let first_selected_path = tab.and_then(|t| {
        let id = t.selected_ids.first()?;
        t.entries.iter().find(|e| &e.id == id).map(|e| e.path.clone())
    });
    let new_open = state.open_toolbar_menu == Some(FilesToolbarMenu::NewItem);
    let sort_open = state.open_toolbar_menu == Some(FilesToolbarMenu::Sort);
    let plain_btn = |key, glyph, label, enabled, on_press: Box<dyn Fn(&mut NanoFilesState)>| {
        cmd_button(
            CmdBtn { key, glyph, label, enabled, active: false, dropdown: false },
            theme,
            colors,
            move |st| on_press(st),
        )
    };

    let new_btn = build_primary_new_button(s.cmd_new, new_open, theme, colors);
    let cut_btn = plain_btn("nanofiles-cmd-cut", &ICON_CUT, s.cmd_cut, has_selection, Box::new(move |st| {
        st.dismiss_popups();
        st.dispatch(FilesAction::CutSelected(pane));
    }));
    let copy_btn = plain_btn("nanofiles-cmd-copy", &ICON_COPY, s.cmd_copy, has_selection, Box::new(move |st| {
        st.dismiss_popups();
        st.dispatch(FilesAction::CopySelected(pane));
    }));
    let paste_btn = plain_btn("nanofiles-cmd-paste", &ICON_PASTE, s.cmd_paste, true, Box::new(move |st| {
        st.dismiss_popups();
        st.dispatch(FilesAction::Paste(pane));
    }));
    let rename_btn = plain_btn("nanofiles-cmd-rename", &ICON_RENAME, s.cmd_rename, has_selection, Box::new(move |st| {
        st.dismiss_popups();
        if sel_count > 1 {
            st.dispatch(FilesAction::OpenBatchRename(pane));
        } else if let Some(path) = &first_selected_path {
            let is_dir = st
                .active_tab()
                .and_then(|t| t.entries.iter().find(|e| e.path == *path))
                .is_some_and(|e| e.is_dir);
            st.begin_inline_rename(path.clone(), is_dir);
            st.dispatch(FilesAction::StartInlineRename(pane, path.clone()));
        }
    }));
    let move_btn = plain_btn("nanofiles-cmd-move", &ICON_MOVE, s.cmd_move, has_selection, Box::new(move |st| {
        st.dismiss_popups();
        st.dispatch(FilesAction::MoveSelectedToDir(pane));
    }));
    let delete_btn = plain_btn("nanofiles-cmd-delete", &MacIcon::TRASH, s.cmd_delete, has_selection, Box::new(move |st| {
        st.dismiss_popups();
        st.dispatch(FilesAction::DeleteSelected { pane, permanent: false });
    }));
    let sort_btn = cmd_button(
        CmdBtn {
            key: "nanofiles-cmd-sort",
            glyph: &MacIcon::ARROW_UP_ARROW_DOWN,
            label: s.cmd_sort,
            enabled: true,
            active: sort_open,
            dropdown: true,
        },
        theme,
        colors,
        |st| st.dispatch(FilesAction::ToggleSortMenu),
    );

    row()
        .key("nanofiles-cmd-left-group")
        .gap(2.0)
        .center_y()
        .child(new_btn)
        .child(cmd_divider(theme, colors))
        .child(cut_btn)
        .child(copy_btn)
        .child(paste_btn)
        .child(cmd_divider(theme, colors))
        .child(rename_btn)
        .child(move_btn)
        .child(delete_btn)
        .child(cmd_divider(theme, colors))
        .child(sort_btn)
}

fn build_primary_new_button(
    label: &'static str,
    active: bool,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let accent = theme.accent_color();
    row()
        .key("nanofiles-cmd-new")
        .role("button")
        .label(label)
        .help(label)
        .h(26.0)
        .px(9.0)
        .gap(4.0)
        .radius(7.0)
        .continuous_corners()
        .center_y()
        .fill(if active {
            colors.command_primary_hover_bg
        } else {
            colors.command_primary_bg
        })
        .hover(colors.command_primary_hover_bg)
        .no_window_drag()
        .hit()
        .on_press(|st: &mut NanoFilesState| {
            st.context_menu.open = false;
            st.show_transfer_popover = false;
            st.open_toolbar_menu = if st.open_toolbar_menu == Some(FilesToolbarMenu::NewItem) {
                None
            } else {
                Some(FilesToolbarMenu::NewItem)
            };
        })
        .child(icon(&MacIcon::PLUS, 12.0).color(accent).a11y_hidden())
        .child(
            text(label)
                .font(TextStyle::new(12.0, 600.0))
                .color(accent),
        )
        .child(icon(&MacIcon::CHEVRON_DOWN, 9.0).color(accent).a11y_hidden())
}

fn cmd_button(
    spec: CmdBtn,
    theme: &MacTheme,
    colors: &FilesColors,
    on_press: impl Fn(&mut NanoFilesState) + 'static,
) -> El {
    let palette = theme.palette();
    let fg = if spec.active {
        theme.accent_color()
    } else if spec.enabled {
        palette.label_primary
    } else {
        palette.label_tertiary
    };
    let mut btn = row()
        .key(spec.key)
        .role("button")
        .label(spec.label)
        .help(spec.label)
        .h(26.0)
        .px(7.0)
        .gap(4.0)
        .radius(6.5)
        .continuous_corners()
        .center_y()
        .fill(if spec.active {
            colors.command_btn_hover_bg
        } else {
            Color::TRANSPARENT
        })
        .no_window_drag()
        .child(icon(spec.glyph, 13.0).color(fg).a11y_hidden())
        .child(
            text(spec.label)
                .font(TextStyle::new(12.0, if spec.active { 600.0 } else { 480.0 }))
                .color(fg),
        );
    if spec.dropdown {
        btn = btn.child(icon(&MacIcon::CHEVRON_DOWN, 8.5).color(fg).a11y_hidden());
    }
    if spec.enabled {
        btn.hover(colors.command_btn_hover_bg).hit().on_press(on_press)
    } else {
        btn.opacity(0.38).inert()
    }
}

fn cmd_divider(theme: &MacTheme, colors: &FilesColors) -> El {
    el().mx(4.0)
        .size(theme.hairline_dip(), 16.0)
        .fill(colors.column_divider)
        .a11y_hidden()
}

fn build_status_and_transfers(
    state: &NanoFilesState,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    let status_text = state
        .active_tab()
        .map(|t| {
            if !t.status_text.is_empty() {
                t.status_text.clone()
            } else if t.selected_ids.is_empty() {
                format!("{} {}", t.entries.len(), s.items_unit)
            } else {
                format!(
                    "{} {} · {} {}",
                    t.entries.len(),
                    s.items_unit,
                    t.selected_ids.len(),
                    s.selected_unit
                )
            }
        })
        .unwrap_or_default();

    let mut cluster = row().key("nanofiles-cmd-status").gap(8.0).center_y();
    if !status_text.is_empty() {
        cluster = cluster.child(
            text(status_text)
                .font(TextStyle::new(11.0, 450.0))
                .color(palette.label_tertiary)
                .truncate(),
        );
    }

    if !state.transfers.is_empty() {
        let active_count = state.transfers.iter().filter(|t| !t.finished).count();
        let pill_label = if active_count > 0 {
            let pct = state
                .transfers
                .iter()
                .find(|t| !t.finished)
                .map(|t| (t.progress.clamp(0.0, 1.0) * 100.0).round() as u32)
                .unwrap_or(0);
            format!("{} {active_count} ({pct}%)", s.active_transfers)
        } else {
            format!("{} ({})", s.transfer_title, state.transfers.len())
        };
        cluster = cluster.child(
            row()
                .key("nanofiles-transfer-pill")
                .role("button")
                .label(s.transfer_title)
                .help(s.transfer_title)
                .h(22.0)
                .px(8.0)
                .gap(4.0)
                .radius(11.0)
                .center_y()
                .fill(colors.status_pill_bg)
                .hover(colors.shelf_badge_bg)
                .no_window_drag()
                .hit()
                .on_press(|st: &mut NanoFilesState| {
                    st.open_toolbar_menu = None;
                    st.context_menu.open = false;
                    st.show_transfer_popover = !st.show_transfer_popover;
                })
                .child(
                    icon(&MacIcon::REFRESH, 10.5)
                        .color(theme.accent_color())
                        .a11y_hidden(),
                )
                .child(
                    text(pill_label)
                        .font(TextStyle::new(11.0, 600.0))
                        .color(theme.accent_color()),
                ),
        );
    }

    cluster
}

fn build_expandable_search(
    state: &NanoFilesState,
    s: &FilesStrings,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    let expanded = state.search_active || !state.search_query.is_empty();

    if !expanded {
        return el()
            .key("nanofiles-cmd-search-btn")
            .role("button")
            .label(s.search_placeholder)
            .help(s.search_placeholder)
            .size(28.0, 26.0)
            .radius(6.5)
            .center()
            .hover(colors.command_btn_hover_bg)
            .no_window_drag()
            .hit()
            .on_press(|st: &mut NanoFilesState, tx: &mut Tx| {
                st.dismiss_popups();
                st.search_active = true;
                tx.focus("nanofiles-cmd-search-input", true);
            })
            .child(
                icon(&MacIcon::SEARCH, 13.0)
                    .color(palette.label_secondary)
                    .a11y_hidden(),
            );
    }

    row()
        .key("nanofiles-cmd-search-box")
        .w(196.0)
        .h(26.0)
        .px(8.0)
        .gap(5.0)
        .radius(13.0)
        .center_y()
        .fill(colors.input_well_bg)
        .border(1.0, colors.input_well_border)
        .no_window_drag()
        .child(
            icon(&MacIcon::SEARCH, 12.0)
                .color(palette.label_tertiary)
                .a11y_hidden(),
        )
        .child(
            text_input(&state.search_edit, TextStyle::new(12.0, 440.0))
                .key("nanofiles-cmd-search-input")
                .label(s.search_placeholder)
                .single_line()
                .grow(1.0)
                .shrink()
                .color(palette.label_primary)
                .placeholder(s.search_placeholder, palette.label_tertiary)
                .on_edit(|st: &mut NanoFilesState| &mut st.search_edit)
                .on_input_change(|st: &mut NanoFilesState, _tx: &mut Tx| {
                    let q = st.search_edit.text.trim().to_owned();
                    st.search_query = st.search_edit.text.clone();
                    if q.is_empty() {
                        st.dispatch(FilesAction::ClearSearch);
                    } else {
                        st.dispatch(FilesAction::TriggerSearch(q));
                    }
                })
                .on_submit(|st: &mut NanoFilesState, _tx: &mut Tx| {
                    let q = st.search_edit.text.trim().to_owned();
                    st.search_query = q.clone();
                    if q.is_empty() {
                        st.dispatch(FilesAction::ClearSearch);
                    } else {
                        st.dispatch(FilesAction::TriggerSearch(q));
                    }
                })
                .on_key(|st: &mut NanoFilesState, ev: &KeyEvent, tx: &mut Tx| {
                    if ev.key == Key::Escape {
                        st.search_active = false;
                        st.search_query.clear();
                        st.search_edit = TextEdit::default();
                        st.dispatch(FilesAction::ClearSearch);
                        tx.focus("nanofiles-root", false);
                        true
                    } else {
                        false
                    }
                }),
        )
        .child(
            el().key("nanofiles-cmd-search-clear")
                .role("button")
                .label(s.clear_search)
                .help(s.clear_search)
                .size(16.0, 16.0)
                .radius(8.0)
                .center()
                .hover(colors.command_btn_hover_bg)
                .hit()
                .on_press(|st: &mut NanoFilesState, tx: &mut Tx| {
                    st.search_active = false;
                    st.search_query.clear();
                    st.search_edit = TextEdit::default();
                    st.dispatch(FilesAction::ClearSearch);
                    tx.focus("nanofiles-root", false);
                })
                .child(
                    icon(&MacIcon::XMARK_CIRCLE_FILL, 12.0)
                        .color(palette.label_tertiary)
                        .a11y_hidden(),
                ),
        )
}
