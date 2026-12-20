//! Virtualized macOS Finder Icon Grid view for NanoFiles.

use std::sync::{Arc, Mutex};

use macos_kit::icons::MacIcon;
use macos_kit::{MacTheme, VirtualViewportSpec, compute_virtual_slice};
use rune::{
    Color, El, PointerPress, ScrollPos, ScrollSpec, TextStyle, Tx, col, el, icon, row, text,
};

use crate::colors::FilesColors;
use crate::i18n::files::files_strings;

use super::content_list::{SelectionLookup, collect_context_paths};
use super::drag::{attach_entry_drag, entry_dim_opacity};
use super::entry_icon::build_entry_icon_slot;
use super::marquee::{clear_pane_selection, handle_grid_marquee_drag};
use super::model::{FilesAction, FilesContextMenuState, FilesEntryItem, FilesTabState};
use super::state::NanoFilesState;

pub(super) const GRID_TILE_W_DIP: f32 = 112.0;
pub(super) const GRID_TILE_H_DIP: f32 = 114.0;
pub(super) const GRID_GAP_DIP: f32 = 10.0;
pub(super) const GRID_PAD_DIP: f32 = 14.0;
pub(super) const GRID_ROW_STRIDE_DIP: f32 = GRID_TILE_H_DIP + GRID_GAP_DIP;

pub(super) fn grid_columns(content_width: f32) -> usize {
    let usable_w = (content_width - GRID_PAD_DIP * 2.0).max(GRID_TILE_W_DIP);
    (((usable_w + GRID_GAP_DIP) / (GRID_TILE_W_DIP + GRID_GAP_DIP)).floor() as usize).max(1)
}

/// Builds the continuous-rounded thumbnail icon grid view for `pane_idx`.
#[allow(clippy::too_many_arguments)]
pub fn build_grid_view(
    state: &NanoFilesState,
    pane_idx: usize,
    tab: &FilesTabState,
    content_width: f32,
    viewport_h: f32,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let s = files_strings(state.locale);
    let palette = theme.palette();

    if tab.entries.is_empty() {
        let msg = if tab.loading {
            s.loading_directory
        } else if !state.search_active && tab.filter == super::model::FilesFilter::All {
            s.empty_folder
        } else {
            s.empty_filter_result
        };
        return col()
            .key(format!("nanofiles-grid-empty-p{pane_idx}"))
            .w_full()
            .grow(1.0)
            .center()
            .gap(8.0)
            .fill(colors.content_bg)
            .child(
                icon(&MacIcon::FOLDER, 28.0)
                    .color(palette.label_quaternary)
                    .a11y_hidden(),
            )
            .child(
                text(msg)
                    .font(TextStyle::new(13.0, 500.0))
                    .color(palette.label_tertiary),
            );
    }

    const GRID_PRELOAD_OVERSCAN_ROWS: usize = 12;
    let cols = grid_columns(content_width);
    let total_rows = tab.entries.len().div_ceil(cols);
    let slice = compute_virtual_slice(
        VirtualViewportSpec::new(
            total_rows,
            GRID_ROW_STRIDE_DIP,
            tab.scroll_offset,
            viewport_h.max(1.0),
        )
        .with_overscan(GRID_PRELOAD_OVERSCAN_ROWS),
    );

    let mut grid_col = col()
        .key(format!("nanofiles-grid-rows-p{pane_idx}"))
        .w_full()
        .padding(GRID_PAD_DIP)
        .gap(GRID_GAP_DIP);

    if slice.top_spacer_height > 0.0 {
        grid_col = grid_col.child(
            el().key(format!("nanofiles-grid-vtop-p{pane_idx}"))
                .w_full()
                .h(slice.top_spacer_height)
                .a11y_hidden(),
        );
    }

    let selection = SelectionLookup::new(&tab.selected_ids);
    for row_idx in slice.range() {
        let start = row_idx * cols;
        let end = (start + cols).min(tab.entries.len());
        let mut r = row()
            .key(format!("nanofiles-grid-row-p{pane_idx}-{row_idx}"))
            .w_full()
            .gap(GRID_GAP_DIP);
        for (offset, entry) in tab.entries[start..end].iter().enumerate() {
            let entry_idx = start + offset;
            r = r.child(build_grid_tile(
                state,
                pane_idx,
                &selection,
                entry,
                entry_idx,
                theme,
                colors,
            ));
        }
        grid_col = grid_col.child(r);
    }

    if slice.bottom_spacer_height > 0.0 {
        grid_col = grid_col.child(
            el().key(format!("nanofiles-grid-vbot-p{pane_idx}"))
                .w_full()
                .h(slice.bottom_spacer_height)
                .a11y_hidden(),
        );
    }

    let on_action = state.on_action.clone();
    let current_path = tab.path.clone();
    let vp_h = viewport_h.max(1.0);
    let last_window = Arc::new(Mutex::new((slice.start, slice.end)));

    col()
        .key(format!("nanofiles-grid-scroll-p{pane_idx}"))
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(colors.content_bg)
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
            handle_grid_marquee_drag(st, d, tx, pane_idx, cols);
        })
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |pos: ScrollPos| {
            let offset_y = pos.offset[1].max(0.0);
            let next = compute_virtual_slice(
                VirtualViewportSpec::new(total_rows, GRID_ROW_STRIDE_DIP, offset_y, vp_h)
                    .with_overscan(GRID_PRELOAD_OVERSCAN_ROWS),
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
        .child(grid_col)
}

#[allow(clippy::too_many_arguments)]
fn build_grid_tile(
    state: &NanoFilesState,
    pane_idx: usize,
    selection: &SelectionLookup<'_>,
    entry: &FilesEntryItem,
    entry_idx: usize,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    let is_selected = selection.contains(&entry.id);
    let active_selection = is_selected && state.window_active && state.active_pane == pane_idx;

    let has_thumb = entry.thumbnail.is_some();
    let thumb_well = el()
        .size(64.0, 64.0)
        .radius(12.0)
        .continuous_corners()
        .center()
        .fill(if is_selected {
            colors.grid_selected_border.alpha(0.14)
        } else if has_thumb {
            colors.grid_thumb_bg
        } else {
            Color::TRANSPARENT
        })
        .border(
            if is_selected { 2.0 } else { 0.0 },
            if active_selection {
                colors.grid_selected_border
            } else {
                colors.row_selected_inactive_bg
            },
        )
        .child(build_entry_icon_slot(
            entry.thumbnail.as_ref(),
            entry.icon_kind,
            48.0,
            false,
            colors,
            theme,
        ));

    let is_renaming = state.inline_rename_path.as_deref() == Some(entry.path.as_str());
    let label_pill = if is_renaming {
        row()
            .w(GRID_TILE_W_DIP - 8.0)
            .child(super::content_list::build_inline_rename_input(
                state,
                pane_idx,
                &entry.path,
                theme,
                colors,
            ))
    } else {
        row()
            .max_w(GRID_TILE_W_DIP - 8.0)
            .px(6.0)
            .py(2.0)
            .radius(5.0)
            .center()
            .fill(if active_selection {
                colors.row_selected_bg
            } else if is_selected {
                colors.row_selected_inactive_bg
            } else {
                Color::TRANSPARENT
            })
            .child(
                text(&entry.display_name)
                    .font(TextStyle::new(
                        11.5,
                        if is_selected { 550.0 } else { 450.0 },
                    ))
                    .color(if active_selection {
                        Color::WHITE
                    } else {
                        palette.label_primary
                    })
                    .max_lines(2)
                    .truncate(),
            )
    };

    let open_path = entry.path.clone();
    let ctx_path = entry.path.clone();
    let drag_path = entry.path.clone();
    let entry_id = entry.id.clone();
    let drag_id = entry.id.clone();
    let drag_is_dir = entry.is_dir;
    let dim_opacity = entry_dim_opacity(state, &entry.path);

    let tile = attach_entry_drag(
        col()
            .key(format!("nanofiles-tile-p{pane_idx}-{entry_idx}"))
            .role("listitem")
            .label(&entry.display_name)
            .size(GRID_TILE_W_DIP, GRID_TILE_H_DIP)
            .px(4.0)
            .py(6.0)
            .gap(6.0)
            .radius(10.0)
            .continuous_corners()
            .items_center()
            .opacity(dim_opacity)
            .hover(if is_selected {
                Color::TRANSPARENT
            } else {
                colors.row_hover_bg
            })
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
                let paths = collect_context_paths(st, pane_idx, &entry_id, &ctx_path);
                let ctx = FilesContextMenuState {
                    open: true,
                    x_dip: press.x,
                    y_dip: press.y,
                    target_paths: paths,
                    is_background: false,
                    ..Default::default()
                };
                st.context_menu = ctx.clone();
                st.dispatch(FilesAction::OpenContextMenu(ctx));
            },
        )
        .child(thumb_well)
        .child(label_pill)
        .children(super::content_list::item_checkbox(
            state, pane_idx, entry_idx, is_selected, &entry.display_name, theme,
        ).map(|checkbox| checkbox.absolute(4.0, 4.0)));
    state.drop_bounds.folder(tile, &entry.path, entry.is_dir)
}
