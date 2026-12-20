//! macOS cascading Miller Columns view and reusable metadata inspector/preview pane.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use macos_kit::icons::MacIcon;
use macos_kit::{MacTheme, VirtualViewportSpec, compute_virtual_slice};
use rune::{
    Color, Cursor, Drag, El, Phase, PointerPress, ScrollPos, ScrollSpec, TextStyle, Tx, col, el,
    icon, row, spacer, text,
};

use crate::colors::FilesColors;
use crate::i18n::files::files_strings;

use super::content_list::collect_context_paths;
use super::drag::{attach_entry_drag, entry_dim_opacity};
use super::entry_icon::build_entry_icon_slot;
use super::inline_preview::{build_inline_preview_hero, build_inspector_details};
use super::model::{
    FilesAction, FilesColumnPreview, FilesContextMenuState, FilesEntryItem, FilesTabState,
    INSPECTOR_MIN_W_DIP,
};
use super::state::NanoFilesState;

const MILLER_ROW_H_DIP: f32 = 26.0;
const MILLER_ROW_GAP_DIP: f32 = 2.0;
pub(super) const MILLER_ROW_STRIDE_DIP: f32 = MILLER_ROW_H_DIP + MILLER_ROW_GAP_DIP;
const COLUMN_DIVIDER_HIT_W_DIP: f32 = 7.0;
const MAX_COLUMN_SCROLL_ENTRIES: usize = 64;

type ColumnScrollCache = Mutex<HashMap<(usize, usize, String), f32>>;

fn column_scroll_cache() -> &'static ColumnScrollCache {
    static CACHE: OnceLock<ColumnScrollCache> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn read_column_scroll_offset(
    pane_idx: usize,
    level_idx: usize,
    level_path: &str,
    fallback_scroll: f32,
    use_tab_scroll: bool,
) -> f32 {
    if use_tab_scroll {
        return fallback_scroll.max(0.0);
    }
    let guard = column_scroll_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    guard
        .get(&(pane_idx, level_idx, level_path.to_owned()))
        .copied()
        .unwrap_or(0.0)
        .max(0.0)
}

fn write_column_scroll_offset(pane_idx: usize, level_idx: usize, level_path: &str, offset_y: f32) {
    let mut guard = column_scroll_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if guard.len() >= MAX_COLUMN_SCROLL_ENTRIES {
        guard.clear();
    }
    guard.insert(
        (pane_idx, level_idx, level_path.to_owned()),
        offset_y.max(0.0),
    );
}

/// Builds the cascading Miller columns view with draggable column dividers and trailing
/// Quick Look + metadata preview column.
pub fn build_columns_view(
    state: &NanoFilesState,
    pane_idx: usize,
    tab: &FilesTabState,
    pane_w: f32,
    viewport_h: f32,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let hairline = theme.hairline_dip();
    let mut columns_row = row()
        .key(format!("nanofiles-cols-p{pane_idx}"))
        .w_full()
        .grow(1.0)
        .min_w(0.0)
        .min_h(0.0)
        .fill(colors.content_bg);

    let level_count = if tab.column_levels.is_empty() {
        1
    } else {
        tab.column_levels.len()
    };
    let mut splitters: Vec<El> = Vec::with_capacity(level_count);
    let mut cum_x = 0.0_f32;

    if tab.column_levels.is_empty() {
        let selected_path = tab
            .selected_ids
            .first()
            .and_then(|id| tab.entries.iter().find(|e| &e.id == id))
            .map(|e| e.path.as_str());
        let col_w = state.column_width_for(0, 1, pane_w);
        let max_w = state.max_column_width_for(0, 1, pane_w);
        columns_row = columns_row
            .child(build_single_column(
                state,
                pane_idx,
                0,
                col_w,
                &tab.path,
                &tab.entries,
                selected_path,
                tab.scroll_offset,
                true,
                theme,
                colors,
            ))
            .child(
                el().w(hairline)
                    .h_full()
                    .fill(colors.column_divider)
                    .a11y_hidden(),
            );
        cum_x += col_w;
        splitters.push(build_column_splitter(
            pane_idx, 0, cum_x, col_w, max_w, theme,
        ));
        cum_x += hairline;
    } else {
        for (level_idx, level) in tab.column_levels.iter().enumerate() {
            let col_w = state.column_width_for(level_idx, level_count, pane_w);
            let max_w = state.max_column_width_for(level_idx, level_count, pane_w);
            columns_row = columns_row
                .child(build_single_column(
                    state,
                    pane_idx,
                    level_idx,
                    col_w,
                    &level.path,
                    &level.entries,
                    level.selected_path.as_deref(),
                    tab.scroll_offset,
                    false,
                    theme,
                    colors,
                ))
                .child(
                    el().w(hairline)
                        .h_full()
                        .fill(colors.column_divider)
                        .a11y_hidden(),
                );
            cum_x += col_w;
            splitters.push(build_column_splitter(
                pane_idx, level_idx, cum_x, col_w, max_w, theme,
            ));
            cum_x += hairline;
        }
    }

    let inspector_w = (pane_w - cum_x).max(INSPECTOR_MIN_W_DIP);
    let preview = state.selected_preview();
    columns_row = columns_row.child(build_inspector_panel(
        state,
        preview.as_ref(),
        None,
        inspector_w,
        viewport_h,
        theme,
        colors,
    ));

    for splitter in splitters {
        columns_row = columns_row.child(splitter);
    }
    columns_row
}

fn build_column_splitter(
    pane_idx: usize,
    level_idx: usize,
    seam_x: f32,
    start_w: f32,
    max_w: f32,
    theme: &MacTheme,
) -> El {
    let hit_x = (seam_x - COLUMN_DIVIDER_HIT_W_DIP * 0.5).max(0.0);
    el().key(format!("nanofiles-col-splitter-p{pane_idx}-{level_idx}"))
        .role("splitter")
        .label("Resize column")
        .pin(Some(hit_x), Some(0.0), None, Some(0.0))
        .w(COLUMN_DIVIDER_HIT_W_DIP)
        .hit()
        .no_window_drag()
        .cursor(Cursor::ResizeColumn)
        .hover(theme.accent_color().alpha(0.18))
        .on_drag(move |st: &mut NanoFilesState, d: &mut Drag, tx: &mut Tx| {
            match d.phase {
                Phase::Down => {
                    d.data = start_w;
                    if d.clicks == 2 {
                        st.reset_column_width(level_idx);
                    }
                }
                Phase::Move => {
                    tx.instant();
                    st.set_column_width(level_idx, d.data + d.dx, max_w);
                }
                Phase::Up => {
                    if d.clicks == 2 && d.dx.abs() < 4.0 {
                        return;
                    }
                    let target = if d.cancelled() {
                        d.data
                    } else {
                        d.data + d.dx
                    };
                    st.set_column_width(level_idx, target, max_w);
                }
            }
        })
}

#[allow(clippy::too_many_arguments)]
fn build_single_column(
    state: &NanoFilesState,
    pane_idx: usize,
    level_idx: usize,
    column_w: f32,
    level_path: &str,
    entries: &[FilesEntryItem],
    selected_path: Option<&str>,
    tab_scroll_offset: f32,
    use_tab_scroll: bool,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let viewport_h = state.viewport_height.max(120.0);
    let scroll_y = read_column_scroll_offset(
        pane_idx,
        level_idx,
        level_path,
        tab_scroll_offset,
        use_tab_scroll,
    );
    const COLUMN_PRELOAD_OVERSCAN_ROWS: usize = 36;
    let slice = compute_virtual_slice(
        VirtualViewportSpec::new(entries.len(), MILLER_ROW_STRIDE_DIP, scroll_y, viewport_h)
            .with_overscan(COLUMN_PRELOAD_OVERSCAN_ROWS),
    );

    let mut list = col()
        .key(format!("nanofiles-col-list-p{pane_idx}-{level_idx}"))
        .role("list")
        .w_full()
        .padding(6.0)
        .gap(MILLER_ROW_GAP_DIP);

    if slice.top_spacer_height > 0.0 {
        list = list.child(
            el().key(format!("nanofiles-col-vtop-p{pane_idx}-{level_idx}"))
                .w_full()
                .h(slice.top_spacer_height)
                .a11y_hidden(),
        );
    }

    let tab = state.pane(pane_idx).current_tab();
    let active_level = tab.is_some_and(|t| t.path == level_path);
    let selected = tab.map(|t| super::content_list::SelectionLookup::new(&t.selected_ids));
    for entry_idx in slice.range() {
        let entry = &entries[entry_idx];
        let is_selected = if active_level {
            selected.as_ref().is_some_and(|sel| sel.contains(&entry.id))
        } else {
            selected_path.is_some_and(|p| p.eq_ignore_ascii_case(&entry.path))
        };
        list = list.child(build_column_row(
            state,
            pane_idx,
            level_idx,
            entry_idx,
            entry,
            is_selected,
            active_level,
            theme,
            colors,
        ));
    }

    if slice.bottom_spacer_height > 0.0 {
        list = list.child(
            el().key(format!("nanofiles-col-vbot-p{pane_idx}-{level_idx}"))
                .w_full()
                .h(slice.bottom_spacer_height)
                .a11y_hidden(),
        );
    }

    let on_action = state.on_action.clone();
    let entry_count = entries.len();
    let last_window = Arc::new(Mutex::new((slice.start, slice.end)));
    let col_path = level_path.to_owned();

    col()
        .key(format!("nanofiles-col-p{pane_idx}-{level_idx}"))
        .w(column_w)
        .h_full()
        .min_h(0.0)
        .hit()
        .no_window_drag()
        .on_press(move |st: &mut NanoFilesState, _tx: &mut Tx| {
            st.finish_inline_rename(pane_idx);
        })
        .scroll(ScrollSpec::default())
        .on_scroll_offset(move |pos: ScrollPos| {
            let offset_y = pos.offset[1].max(0.0);
            let next = compute_virtual_slice(
                VirtualViewportSpec::new(entry_count, MILLER_ROW_STRIDE_DIP, offset_y, viewport_h)
                    .with_overscan(COLUMN_PRELOAD_OVERSCAN_ROWS),
            );
            let next_win = (next.start, next.end);
            let mut prev_win = last_window.lock().unwrap_or_else(|e| e.into_inner());
            if *prev_win != next_win {
                *prev_win = next_win;
                if !use_tab_scroll {
                    write_column_scroll_offset(pane_idx, level_idx, &col_path, offset_y);
                }
                if let Some(cb) = &on_action {
                    cb(FilesAction::UpdateScrollOffset(pane_idx, offset_y));
                }
            }
        })
        .child(list)
}

#[allow(clippy::too_many_arguments)]
fn build_column_row(
    state: &NanoFilesState,
    pane_idx: usize,
    level_idx: usize,
    entry_idx: usize,
    entry: &FilesEntryItem,
    is_selected: bool,
    active_level: bool,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let palette = theme.palette();
    let active_sel = is_selected && state.window_active && state.active_pane == pane_idx;
    let bg = if active_sel {
        colors.row_selected_bg
    } else if is_selected {
        colors.row_selected_inactive_bg
    } else {
        Color::TRANSPARENT
    };
    let fg = if active_sel {
        Color::WHITE
    } else {
        palette.label_primary
    };

    let nav_path = entry.path.clone();
    let open_path = entry.path.clone();
    let ctx_path = entry.path.clone();
    let drag_path = entry.path.clone();
    let entry_id = entry.id.clone();
    let drag_id = entry.id.clone();
    let drag_is_dir = entry.is_dir;
    let is_dir = entry.is_dir || entry.is_archive;
    let dim_opacity = entry_dim_opacity(state, &entry.path);

    let mut r = attach_entry_drag(
        row()
            .key(format!(
                "nanofiles-col-row-p{pane_idx}-{level_idx}-{entry_idx}"
            ))
            .role("listitem")
            .label(&entry.display_name)
            .w_full()
            .h(MILLER_ROW_H_DIP)
            .px(7.0)
            .gap(6.0)
            .radius(6.0)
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
            if is_dir {
                st.dispatch(FilesAction::Navigate(pane_idx, nav_path.clone()));
            } else {
                let mods = tx.mods();
                st.dispatch(FilesAction::SelectEntry {
                    pane: pane_idx,
                    index: entry_idx,
                    ctrl: mods.ctrl || mods.cmd,
                    shift: mods.shift,
                });
            }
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
        .children(super::content_list::item_checkbox(
            state, pane_idx, entry_idx, is_selected, &entry.display_name, theme,
        ).filter(|_| active_level))
        .child(build_entry_icon_slot(
            entry.thumbnail.as_ref(),
            entry.icon_kind,
            16.0,
            active_sel,
            colors,
            theme,
        ))
        .child(if state.inline_rename_path.as_deref() == Some(entry.path.as_str()) {
            super::content_list::build_inline_rename_input(
                state,
                pane_idx,
                &entry.path,
                theme,
                colors,
            )
        } else {
            text(&entry.display_name)
                .font(TextStyle::new(
                    12.0,
                    if entry.is_dir { 520.0 } else { 440.0 },
                ))
                .color(fg)
                .truncate()
                .grow(1.0)
                .shrink()
        });

    if is_dir {
        r = r.child(
            icon(&MacIcon::CHEVRON_RIGHT, 9.5)
                .color(if active_sel {
                    Color::WHITE.alpha(0.88)
                } else {
                    palette.label_tertiary
                })
                .a11y_hidden(),
        );
    }
    state.drop_bounds.folder(r, &entry.path, entry.is_dir)
}

/// Builds the trailing Quick Look + metadata preview panel shared by Miller Columns view and the
/// toggleable right-hand inspector sidebar.
#[allow(clippy::too_many_arguments)]
pub fn build_inspector_panel(
    state: &NanoFilesState,
    preview: Option<&FilesColumnPreview>,
    fixed_width: Option<f32>,
    available_width: f32,
    viewport_h: f32,
    theme: &MacTheme,
    colors: &FilesColors,
) -> El {
    let s = files_strings(state.locale);
    let palette = theme.palette();

    let mut panel = col()
        .key("nanofiles-inspector-panel")
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .fill(colors.content_bg);

    panel = if let Some(w) = fixed_width {
        panel.w(w)
    } else {
        panel.grow(1.0).shrink().min_w(INSPECTOR_MIN_W_DIP)
    };

    let Some(item) = preview else {
        return panel.center().child(
            text(s.preview_no_selection)
                .font(TextStyle::new(12.5, 450.0))
                .color(palette.label_tertiary),
        );
    };

    let effective_w = fixed_width.unwrap_or(available_width).max(INSPECTOR_MIN_W_DIP);
    let preview_max_w = (effective_w - 32.0).max(160.0);
    let preview_max_h = (viewport_h * 0.48).clamp(150.0, 320.0);
    let hero = build_inline_preview_hero(item, preview_max_w, preview_max_h, s, theme, colors);
    let details = build_inspector_details(item, s, theme);

    panel
        .child(hero)
        .child(
            text(&item.title)
                .font(TextStyle::new(14.0, 620.0))
                .color(palette.label_primary)
                .max_lines(2)
                .truncate(),
        )
        .child(el().w_full().h(theme.hairline_dip()).fill(colors.hairline))
        .child(details)
        .child(spacer())
}
