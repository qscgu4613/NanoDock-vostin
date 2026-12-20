//! Virtualized macOS Finder List/Outline view for NanoFiles.
//!
//! Uses `macos_kit::compute_virtual_slice` for O(1) rendering over 100,000+ entries,
//! 28pt sticky sortable column headers, `r = 8pt` rounded even-row zebra pills keyed to
//! global row indices, 15pt/level folder disclosure indentation, and inline rename.

use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use macos_kit::icons::MacIcon;
use macos_kit::{MacTheme, VirtualViewportSpec, compute_virtual_slice};
use rune::{
    Color, El, Key, KeyEvent, PointerPress, ScrollPos, ScrollSpec, TextStyle, Tx, col, el, icon,
    row, text, text_input,
};

use crate::colors::FilesColors;
use crate::i18n::files::files_strings;

use super::drag::{attach_entry_drag, entry_dim_opacity};
use super::entry_icon::build_entry_icon_slot;
use super::list_header::{
    COL_KIND_W_DIP, COL_MODIFIED_W_DIP, COL_SIZE_W_DIP, ROW_INSET_X_DIP, build_sticky_header,
};
use super::marquee::{clear_pane_selection, handle_list_marquee_drag};
use super::model::{
    FilesAction, FilesContextMenuState, FilesEntryItem, FilesTabState,
    NANOFILES_LIST_HEADER_HEIGHT_DIP, NANOFILES_OUTLINE_INDENT_DIP,
};
use super::state::NanoFilesState;

const ROW_HEIGHT_REGULAR_DIP: f32 = 28.0;
const ROW_HEIGHT_COMPACT_DIP: f32 = 24.0;
const ROW_ZEBRA_RADIUS_DIP: f32 = 8.0;

/// Fast O(1) membership lookup over `tab.selected_ids` (uses a borrowed `HashSet<&str>` when
/// selection exceeds 8 items, avoiding O(V*S) scans under multi-selection / Select All).
pub(super) enum SelectionLookup<'a> {
    Small(&'a [String]),
    Large(HashSet<&'a str>),
}

impl<'a> SelectionLookup<'a> {
    pub(super) fn new(selected_ids: &'a [String]) -> Self {
        if selected_ids.len() <= 8 {
            Self::Small(selected_ids)
        } else {
            let mut set = HashSet::with_capacity(selected_ids.len());
            for id in selected_ids {
                set.insert(id.as_str());
            }
            Self::Large(set)
        }
    }

    #[inline]
    pub(super) fn contains(&self, id: &str) -> bool {
        match self {
            Self::Small(ids) => ids.iter().any(|s| s == id),
            Self::Large(set) => set.contains(id),
        }
    }
}

/// Returns the logical row stride in DIPs for the current density setting.
#[inline]
pub const fn list_row_height_dip(compact: bool) -> f32 {
    if compact {
        ROW_HEIGHT_COMPACT_DIP
    } else {
        ROW_HEIGHT_REGULAR_DIP
    }
}

/// Builds the sticky header + virtualized scrollable outline list for `pane_idx`.
pub fn build_list_view(
    state: &NanoFilesState,
    pane_idx: usize,
    tab: &FilesTabState,
    viewport_h: f32,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let s = files_strings(state.locale);
    let header = build_sticky_header(state, s, theme, colors);
    let body_h = (viewport_h - NANOFILES_LIST_HEADER_HEIGHT_DIP).max(1.0);

    let scroll_body = if tab.loading && tab.entries.is_empty() {
        build_empty_placeholder(s.loading_directory, &MacIcon::REFRESH, theme)
    } else if tab.entries.is_empty() {
        let msg = if !state.search_active && tab.filter == super::model::FilesFilter::All {
            s.empty_folder
        } else {
            s.empty_filter_result
        };
        build_empty_placeholder(msg, &MacIcon::FOLDER, theme)
    } else {
        build_virtual_rows(state, pane_idx, tab, body_h, theme, colors)
    };

    col()
        .key(format!("nanofiles-list-view-p{pane_idx}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(colors.content_bg)
        .child(header)
        .child(el().w_full().h(theme.hairline_dip()).fill(colors.hairline))
        .child(scroll_body)
}

#[allow(clippy::too_many_arguments)]
fn build_virtual_rows(
    state: &NanoFilesState,
    pane_idx: usize,
    tab: &FilesTabState,
    body_h: f32,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    const LIST_PRELOAD_OVERSCAN_ROWS: usize = 36;
    let row_h = list_row_height_dip(state.compact_rows);
    let slice = compute_virtual_slice(
        VirtualViewportSpec::new(tab.entries.len(), row_h, tab.scroll_offset, body_h)
            .with_overscan(LIST_PRELOAD_OVERSCAN_ROWS),
    );

    let mut content = col()
        .key(format!("nanofiles-list-virtual-p{pane_idx}"))
        .role("list")
        .w_full()
        .py(4.0);

    if slice.top_spacer_height > 0.0 {
        content = content.child(
            el().key(format!("nanofiles-vtop-p{pane_idx}"))
                .w_full()
                .h(slice.top_spacer_height)
                .a11y_hidden(),
        );
    }

    let selection = SelectionLookup::new(&tab.selected_ids);
    for entry_idx in slice.range() {
        let entry = &tab.entries[entry_idx];
        content = content.child(build_list_row(
            state,
            pane_idx,
            &selection,
            entry,
            entry_idx,
            row_h,
            theme,
            colors,
        ));
    }

    if slice.bottom_spacer_height > 0.0 {
        content = content.child(
            el().key(format!("nanofiles-vbot-p{pane_idx}"))
                .w_full()
                .h(slice.bottom_spacer_height)
                .a11y_hidden(),
        );
    }

    let on_action = state.on_action.clone();
    let current_path = tab.path.clone();
    let entry_count = tab.entries.len();
    let last_window = Arc::new(Mutex::new((slice.start, slice.end)));

    col()
        .key(format!("nanofiles-list-scroll-p{pane_idx}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .drawn_rect_into(&state.content_viewport_rect)
        .hit()
        .no_window_drag()
        .click_slop(4.0)
        .on_press(move |st: &mut NanoFilesState, tx: &mut Tx| {
            st.finish_inline_rename(pane_idx);
            let mods = tx.mods();
            if !(mods.ctrl || mods.cmd || mods.shift) {
                clear_pane_selection(st, pane_idx);
            }
        })
        .on_drag(move |st: &mut NanoFilesState, d, tx| {
            handle_list_marquee_drag(st, d, tx, pane_idx);
        })
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |pos: ScrollPos| {
            let offset_y = pos.offset[1].max(0.0);
            let next = compute_virtual_slice(
                VirtualViewportSpec::new(entry_count, row_h, offset_y, body_h)
                    .with_overscan(LIST_PRELOAD_OVERSCAN_ROWS),
            );
            let next_win = (next.start, next.end);
            let mut prev_win = last_window.lock().unwrap_or_else(|e| e.into_inner());
            if *prev_win != next_win {
                *prev_win = next_win;
                if let Some(cb) = &on_action {
                    cb(FilesAction::UpdateScrollOffset(pane_idx, offset_y));
                }
            }
        })
        .on_secondary_press(
            move |st: &mut NanoFilesState, press: PointerPress, _tx: &mut Tx| {
                st.active_pane = pane_idx;
                let ctx = FilesContextMenuState {
                    open: true,
                    x_dip: press.x,
                    y_dip: press.y,
                    target_paths: vec![current_path.clone()],
                    is_background: true,
                    ..Default::default()
                };
                st.context_menu = ctx.clone();
                st.dispatch(FilesAction::OpenContextMenu(ctx));
            },
        )
        .child(content)
}

#[allow(clippy::too_many_arguments)]
fn build_list_row_columns(
    state: &NanoFilesState,
    pane_idx: usize,
    entry: &FilesEntryItem,
    entry_idx: usize,
    is_selected: bool,
    active_selection: bool,
    primary_fg: Color,
    secondary_fg: Color,
    theme: &MacTheme,
    colors: &FilesColors,
) -> (El, El, El, El) {
    let palette = theme.palette();
    let indent = f32::from(entry.depth) * NANOFILES_OUTLINE_INDENT_DIP;
    let disclosure =
        build_disclosure_slot(pane_idx, entry, active_selection, palette.label_secondary);
    let icon_el = build_entry_icon_slot(
        entry.thumbnail.as_ref(),
        entry.icon_kind,
        if state.compact_rows { 16.0 } else { 18.0 },
        active_selection,
        colors,
        theme,
    );
    let is_renaming = state.inline_rename_path.as_deref() == Some(entry.path.as_str());
    let name_widget = if is_renaming {
        build_inline_rename_input(state, pane_idx, &entry.path, theme, colors)
    } else {
        text(&entry.display_name)
            .font(TextStyle::new(
                12.5,
                if entry.is_dir { 520.0 } else { 440.0 },
            ))
            .color(primary_fg)
            .truncate()
            .grow(1.0)
            .shrink()
    };
    let name_col = row()
        .grow(1.0)
        .shrink()
        .min_w(160.0)
        .pl(6.0 + indent)
        .pr(8.0)
        .gap(6.0)
        .center_y()
        .children(item_checkbox(
            state,
            pane_idx,
            entry_idx,
            is_selected,
            &entry.display_name,
            theme,
        ))
        .child(disclosure)
        .child(icon_el)
        .child(name_widget);
    let modified_col = row().w(COL_MODIFIED_W_DIP).px(10.0).center_y().child(
        text(&entry.modified_label)
            .font(TextStyle::new(12.0, 420.0))
            .color(secondary_fg)
            .truncate(),
    );
    let size_col = row()
        .w(COL_SIZE_W_DIP)
        .px(10.0)
        .center_y()
        .child(rune::spacer())
        .child(
            text(&entry.size_label)
                .font(TextStyle::new(12.0, 420.0))
                .color(secondary_fg)
                .truncate(),
        );
    let kind_col = row().w(COL_KIND_W_DIP).px(10.0).center_y().child(
        text(&entry.kind_label)
            .font(TextStyle::new(12.0, 420.0))
            .color(secondary_fg)
            .truncate(),
    );
    (name_col, modified_col, size_col, kind_col)
}

#[allow(clippy::too_many_arguments)]
fn build_list_row(
    state: &NanoFilesState,
    pane_idx: usize,
    selection: &SelectionLookup<'_>,
    entry: &FilesEntryItem,
    entry_idx: usize,
    row_h: f32,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    let is_selected = selection.contains(&entry.id);
    let active_selection = is_selected && state.window_active && state.active_pane == pane_idx;
    let is_even_zebra = entry_idx % 2 == 1;

    let bg = if active_selection {
        colors.row_selected_bg
    } else if is_selected {
        colors.row_selected_inactive_bg
    } else if is_even_zebra {
        colors.row_zebra_bg
    } else {
        Color::TRANSPARENT
    };

    let primary_fg = if active_selection {
        Color::WHITE
    } else if entry.is_hidden {
        palette.label_tertiary
    } else {
        palette.label_primary
    };
    let secondary_fg = if active_selection {
        Color::WHITE.alpha(0.86)
    } else {
        palette.label_secondary
    };

    let (name_col, modified_col, size_col, kind_col) = build_list_row_columns(
        state,
        pane_idx,
        entry,
        entry_idx,
        is_selected,
        active_selection,
        primary_fg,
        secondary_fg,
        theme,
        colors,
    );

    let open_path = entry.path.clone();
    let ctx_path = entry.path.clone();
    let drag_path = entry.path.clone();
    let entry_id = entry.id.clone();
    let drag_id = entry.id.clone();
    let drag_is_dir = entry.is_dir;
    let dim_opacity = entry_dim_opacity(state, &entry.path);

    let meta_slot = if is_selected {
        row()
            .center_y()
            .child(modified_col)
            .child(size_col)
            .child(kind_col)
    } else {
        row()
            .center_y()
            .hit()
            .no_window_drag()
            .click_slop(4.0)
            .on_drag(move |st: &mut NanoFilesState, d, tx| {
                handle_list_marquee_drag(st, d, tx, pane_idx);
            })
            .child(modified_col)
            .child(size_col)
            .child(kind_col)
    };

    let pill = attach_entry_drag(
        row()
            .key(format!("nanofiles-row-p{pane_idx}-{entry_idx}"))
            .role("listitem")
            .label(&entry.display_name)
            .w_full()
            .h(row_h)
            .radius(ROW_ZEBRA_RADIUS_DIP)
            .continuous_corners()
            .center_y()
            .fill(bg)
            .opacity(dim_opacity)
            .hover(if is_selected { bg } else { colors.row_hover_bg })
            .hit()
            .no_window_drag(),
        pane_idx,
        drag_id,
        drag_path,
        drag_is_dir,
    )
        .on_press(move |st: &mut NanoFilesState, tx: &mut Tx| {
            st.finish_inline_rename(pane_idx);
            st.dismiss_popups();
            st.active_pane = pane_idx;
            let mods = tx.mods();
            st.dispatch(FilesAction::SelectEntry {
                pane: pane_idx,
                index: entry_idx,
                ctrl: mods.ctrl || mods.cmd,
                shift: mods.shift,
            });
        })
        .on_double_press(move |st: &mut NanoFilesState, _tx: &mut Tx| {
            if st.inline_rename_path.as_deref() == Some(open_path.as_str()) {
                return;
            }
            st.finish_inline_rename(pane_idx);
            st.dismiss_popups();
            st.active_pane = pane_idx;
            st.dispatch(FilesAction::OpenEntry(pane_idx, open_path.clone()));
        })
        .on_secondary_press(
            move |st: &mut NanoFilesState, press: PointerPress, _tx: &mut Tx| {
                st.active_pane = pane_idx;
                let selected_paths = collect_context_paths(st, pane_idx, &entry_id, &ctx_path);
                let ctx = FilesContextMenuState {
                    open: true,
                    x_dip: press.x,
                    y_dip: press.y,
                    target_paths: selected_paths,
                    is_background: false,
                    ..Default::default()
                };
                st.context_menu = ctx.clone();
                st.dispatch(FilesAction::OpenContextMenu(ctx));
            },
        )
        .child(name_col)
        .child(meta_slot);

    row()
        .key(format!("nanofiles-row-wrap-p{pane_idx}-{entry_idx}"))
        .w_full()
        .px(ROW_INSET_X_DIP)
        .child(state.drop_bounds.folder(pill, &entry.path, entry.is_dir))
}

pub(super) fn item_checkbox(
    state: &NanoFilesState, pane: usize, index: usize, selected: bool, label: &str, theme: &MacTheme,
) -> Option<El> {
    use macos_kit::controls::{CheckState, MacCheckbox};
    state.item_checkboxes.then(|| {
        MacCheckbox::new(if selected { CheckState::Checked } else { CheckState::Unchecked })
            .key(format!("nanofiles-check-p{pane}-{index}"))
            .label(label)
            .hide_label()
            .on_toggle(move |st: &mut NanoFilesState| {
                st.active_pane = pane;
                st.dispatch(FilesAction::SelectEntry { pane, index, ctrl: true, shift: false });
            })
            .build(theme)
    })
}

fn build_disclosure_slot(
    pane_idx: usize,
    entry: &FilesEntryItem,
    active_selection: bool,
    fallback_fg: Color,
) -> El {
    if !entry.is_dir {
        return el().size(16.0, 16.0).a11y_hidden();
    }
    let path = entry.path.clone();
    let glyph = if entry.expanded {
        &MacIcon::LIST_DISCLOSURE_DOWN
    } else {
        &MacIcon::LIST_DISCLOSURE_RIGHT
    };
    let color = if active_selection {
        Color::WHITE.alpha(0.92)
    } else {
        fallback_fg
    };
    el().key(format!("nanofiles-disc-p{pane_idx}-{}", entry.id))
        .role("button")
        .label(&entry.display_name)
        .size(16.0, 16.0)
        .radius(4.0)
        .center()
        .hit()
        .on_press(move |st: &mut NanoFilesState| {
            st.active_pane = pane_idx;
            st.dispatch(FilesAction::ToggleExpand(pane_idx, path.clone()));
        })
        .child(icon(glyph, 10.0).color(color).a11y_hidden())
}

pub(super) fn build_inline_rename_input(
    state: &NanoFilesState,
    pane_idx: usize,
    path: &str,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    row()
        .key(format!("nanofiles-inline-rename-wrap-{path}"))
        .grow(1.0)
        .shrink()
        .h(22.0)
        .px(6.0)
        .radius(5.0)
        .center_y()
        .fill(colors.content_bg)
        .border(1.5, theme.accent_color())
        .hit()
        .no_window_drag()
        .on_press(|_: &mut NanoFilesState| {})
        .on_mount(|_st: &mut NanoFilesState, tx: &mut Tx| {
            tx.focus("nanofiles-inline-rename-input", false);
        })
        .on_focus_within_change(move |st: &mut NanoFilesState, within, _tx: &mut Tx| {
            if !within && st.inline_rename_path.is_some() {
                st.finish_inline_rename(pane_idx);
            }
        })
        .child(
            text_input(&state.inline_rename_edit, TextStyle::new(12.5, 480.0))
                .key("nanofiles-inline-rename-input")
                .single_line()
                .select_all_on_focus(false)
                .grow(1.0)
                .shrink()
                .color(palette.label_primary)
                .on_edit(|st: &mut NanoFilesState| &mut st.inline_rename_edit)
                .on_input_change(|st: &mut NanoFilesState, _tx: &mut Tx| {
                    st.inline_rename_draft = st.inline_rename_edit.text.clone();
                })
                .on_submit(move |st: &mut NanoFilesState, tx: &mut Tx| {
                    st.finish_inline_rename(pane_idx);
                    tx.focus("nanofiles-root", false);
                })
                .on_input_key(|st: &mut NanoFilesState, ev: &KeyEvent, tx: &mut Tx| {
                    if ev.key == Key::Escape {
                        st.cancel_inline_rename();
                        tx.focus("nanofiles-root", false);
                        true
                    } else {
                        false
                    }
                }),
        )
}

fn build_empty_placeholder(message: &str, glyph: &'static rune::Icon, theme: &MacTheme) -> El {
    let palette = theme.palette();
    col()
        .w_full()
        .grow(1.0)
        .center()
        .gap(8.0)
        .child(
            icon(glyph, 28.0)
                .color(palette.label_quaternary)
                .a11y_hidden(),
        )
        .child(
            text(message)
                .font(TextStyle::new(13.0, 500.0))
                .color(palette.label_tertiary),
        )
}

pub(super) fn collect_context_paths(
    state: &NanoFilesState,
    pane_idx: usize,
    clicked_id: &str,
    clicked_path: &str,
) -> Vec<String> {
    if let Some(tab) = state.pane(pane_idx).current_tab()
        && tab.selected_ids.len() > 1
        && tab.selected_ids.iter().any(|id| id == clicked_id)
    {
        let selected: HashSet<_> = tab.selected_ids.iter().collect();
        let paths: Vec<String> = tab
            .entries
            .iter()
            .filter(|e| selected.contains(&e.id))
            .map(|e| e.path.clone())
            .collect();
        if !paths.is_empty() {
            return paths;
        }
    }
    vec![clicked_path.to_owned()]
}
