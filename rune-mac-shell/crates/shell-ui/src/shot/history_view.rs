//! Floating right-docked Liquid Glass screenshot history rail for NanoShot.
//!
//! Displays captures in a narrow single-column vertical list between the top MenuBar and bottom
//! Dock. Annotated derivative images either fold neatly under their parent screenshot (default) or
//! display directly in chronological order when `show_annotated_directly` is enabled in Settings.
//! Each row exposes a top-right 3-dot trigger (`⋮`) and right-click context menu sharing the same
//! Liquid Glass action sheet.

use std::cell::Cell;

use macos_kit::containers::MacScrollArea;
use macos_kit::controls::{ButtonRole, MacIconButton};
use macos_kit::icons::MacIcon;
use macos_kit::overlays::{MacMenu, MacMenuItem};
use macos_kit::tokens::glass::ScrollEdgeStyle;
use macos_kit::tokens::typography::{MacTextRole, MacTypography};
use macos_kit::{ControlSize, MacTextStyleExt, MacTheme, VirtualViewportSpec, compute_virtual_slice};
use rune::{Color, El, PointerPress, ScrollPos, Spring, SurfaceFit, Transition, Tx, col, el, icon, row, spacer, text};

use crate::colors::{shot_annotation_swatches, shot_palette};

use super::copy::shot_copy;
use super::state::{
    ShotHistoryItemView, ShotHistoryState, apply_shot_history_surface_material, build_shot_theme,
};

/// Outer continuous corner radius of the right-docked history rail (`20 - 8 = 12` concentric rows).
pub const HISTORY_RAIL_RADIUS_DIP: f32 = 20.0;
/// Recommended narrow rail width in logical DIPs.
pub const HISTORY_RAIL_WIDTH_DIP: f32 = 304.0;

const HISTORY_LIST_PAD_DIP: f32 = 8.0;
const HISTORY_ROW_GAP_DIP: f32 = 4.0;
const HISTORY_ROW_RADIUS_DIP: f32 = 12.0;
const HISTORY_THUMB_W_DIP: f32 = 96.0;
const HISTORY_THUMB_H_DIP: f32 = 60.0;
const HISTORY_ROW_EST_H_DIP: f32 = HISTORY_THUMB_H_DIP + 16.0;
const HISTORY_NESTED_THUMB_W_DIP: f32 = 64.0;
const HISTORY_NESTED_THUMB_H_DIP: f32 = 40.0;
const HISTORY_NESTED_ROW_EST_H_DIP: f32 = HISTORY_NESTED_THUMB_H_DIP + 10.0;
const HISTORY_NESTED_ROW_GAP_DIP: f32 = 3.0;
const HISTORY_MENU_W_DIP: f32 = 164.0;
const HISTORY_MENU_EST_H_DIP: f32 = 186.0;
const HISTORY_MENU_MARGIN_DIP: f32 = 8.0;

thread_local! {
    /// `(scroll_y_dip, viewport_h_dip, rendered_start, rendered_end)` tracked per UI thread so
    /// [`ShotHistoryState`] preserves its public struct layout while virtualizing long lists.
    static HISTORY_VIRTUAL_SCROLL: Cell<(f32, f32, usize, usize)> =
        const { Cell::new((0.0, 0.0, 0, 0)) };
}

fn estimated_history_item_height(item: &ShotHistoryItemView, state: &ShotHistoryState) -> f32 {
    let ann_count = item.annotated_children.len();
    let is_expanded = !state.show_annotated_directly && ann_count > 0 && state.is_expanded(&item.id);
    if !is_expanded {
        HISTORY_ROW_EST_H_DIP
    } else {
        let nested_h = ann_count as f32 * HISTORY_NESTED_ROW_EST_H_DIP
            + ann_count.saturating_sub(1) as f32 * HISTORY_NESTED_ROW_GAP_DIP
            + 6.0;
        HISTORY_ROW_EST_H_DIP + nested_h
    }
}

fn compute_history_virtual_window(
    state: &ShotHistoryState,
    scroll_y: f32,
    viewport_h: f32,
) -> (usize, usize, f32, f32) {
    let n = state.items.len();
    if n == 0 {
        return (0, 0, 0.0, 0.0);
    }
    let has_expanded = !state.show_annotated_directly
        && !state.expanded_ids.is_empty()
        && state
            .items
            .iter()
            .any(|it| !it.annotated_children.is_empty() && state.is_expanded(&it.id));
    const HISTORY_PRELOAD_OVERSCAN_ROWS: usize = 20;
    if !has_expanded {
        let stride = HISTORY_ROW_EST_H_DIP + HISTORY_ROW_GAP_DIP;
        let slice = compute_virtual_slice(
            VirtualViewportSpec::new(n, stride, scroll_y, viewport_h)
                .with_overscan(HISTORY_PRELOAD_OVERSCAN_ROWS),
        );
        let top_spacer = if slice.start > 0 {
            (slice.top_spacer_height - HISTORY_ROW_GAP_DIP).max(0.0)
        } else {
            0.0
        };
        let bottom_spacer = if slice.end < n {
            (slice.bottom_spacer_height - HISTORY_ROW_GAP_DIP).max(0.0)
        } else {
            0.0
        };
        return (slice.start, slice.end, top_spacer, bottom_spacer);
    }

    let mut offsets: Vec<(f32, f32)> = Vec::with_capacity(n);
    let mut y = 0.0f32;
    for (i, item) in state.items.iter().enumerate() {
        let h = estimated_history_item_height(item, state);
        offsets.push((y, h));
        y += h;
        if i + 1 < n {
            y += HISTORY_ROW_GAP_DIP;
        }
    }
    let total_h = y;
    let avg_stride = (total_h / n as f32).max(HISTORY_ROW_EST_H_DIP + HISTORY_ROW_GAP_DIP);
    let base = compute_virtual_slice(
        VirtualViewportSpec::new(n, avg_stride, scroll_y, viewport_h)
            .with_overscan(HISTORY_PRELOAD_OVERSCAN_ROWS),
    );
    let overscan_px = avg_stride * 12.0;
    let vis_top = (scroll_y - overscan_px).max(0.0);
    let vis_bot = scroll_y + viewport_h + overscan_px;

    let mut start = base.start.min(n - 1);
    while start > 0 && offsets[start].0 > vis_top {
        start -= 1;
    }
    let mut end = base.end.min(n);
    while end < n && offsets[end].0 <= vis_bot {
        end += 1;
    }
    let end = end.max(start + 1).min(n);
    let top_spacer = if start > 0 {
        (offsets[start].0 - HISTORY_ROW_GAP_DIP).max(0.0)
    } else {
        0.0
    };
    let rendered_end_y = offsets[end - 1].0 + offsets[end - 1].1;
    let bottom_spacer = if end < n {
        (total_h - rendered_end_y - HISTORY_ROW_GAP_DIP).max(0.0)
    } else {
        0.0
    };
    (start, end, top_spacer, bottom_spacer)
}

fn source_app_dot_color(source_app: &str, fallback: Color) -> Color {
    let trimmed = source_app.trim();
    if trimmed.is_empty() {
        return fallback;
    }
    let swatches = shot_annotation_swatches();
    let hash = trimmed.bytes().fold(0usize, |acc, b| {
        acc.wrapping_mul(31).wrapping_add(usize::from(b))
    });
    swatches[hash % 6]
}

fn display_source_app<'a>(source_app: &'a str, fallback: &'a str) -> &'a str {
    let trimmed = source_app.trim();
    if trimmed.is_empty() {
        fallback
    } else {
        trimmed
    }
}

fn history_row_surface_colors(state: &ShotHistoryState, highlighted: bool) -> (Color, Color) {
    let pal = shot_palette(state.theme_dark, state.reduce_transparency);
    if state.reduce_transparency {
        let fill = if highlighted {
            pal.card_hover_bg
        } else {
            pal.card_bg
        };
        return (fill, pal.card_border);
    }
    if state.theme_dark {
        if highlighted {
            (Color::WHITE.alpha(0.15), Color::WHITE.alpha(0.18))
        } else {
            (Color::WHITE.alpha(0.08), Color::WHITE.alpha(0.10))
        }
    } else if highlighted {
        (Color::WHITE.alpha(0.46), Color::BLACK.alpha(0.12))
    } else {
        (Color::WHITE.alpha(0.26), Color::BLACK.alpha(0.07))
    }
}

fn build_history_header(state: &ShotHistoryState, theme: &MacTheme) -> El {
    let copy = shot_copy(state.locale);
    let pal = shot_palette(state.theme_dark, state.reduce_transparency);
    let count = state.items.len();

    let settings_btn = MacIconButton::new(&MacIcon::GEAR)
        .key("shot-history-settings")
        .role(ButtonRole::Borderless)
        .size(ControlSize::Mini)
        .circular(true)
        .label(copy.action_settings)
        .on_press(|st: &mut ShotHistoryState| {
            st.close_item_menu();
            if let Some(cb) = &st.callbacks.on_open_settings {
                cb();
            }
        })
        .build(theme);

    let clear_btn = MacIconButton::new(&MacIcon::TRASH)
        .key("shot-history-clear-all")
        .role(ButtonRole::Borderless)
        .size(ControlSize::Mini)
        .circular(true)
        .disabled(count == 0)
        .label(copy.history_clear_all)
        .on_press(|st: &mut ShotHistoryState| {
            st.close_item_menu();
            if let Some(cb) = &st.callbacks.on_clear_all {
                cb();
            }
        })
        .build(theme);

    let close_btn = MacIconButton::new(&MacIcon::XMARK)
        .key("shot-history-close")
        .role(ButtonRole::Borderless)
        .size(ControlSize::Mini)
        .circular(true)
        .label(copy.action_close)
        .on_press(|st: &mut ShotHistoryState| {
            st.close_item_menu();
            if let Some(cb) = &st.callbacks.on_close {
                cb();
            }
        })
        .build(theme);

    row()
        .key("shot-history-header")
        .w_full()
        .px(14.0)
        .pt(12.0)
        .pb(4.0)
        .gap(6.0)
        .center_y()
        .child(
            text(copy.history_title)
                .font(MacTypography::single_line(MacTextRole::Headline, false))
                .color(pal.text_primary),
        )
        .child(
            text(count.to_string())
                .font(MacTypography::single_line(MacTextRole::Caption1, true).tabular_nums())
                .color(pal.text_muted),
        )
        .child(spacer())
        .child(settings_btn)
        .child(clear_btn)
        .child(close_btn)
}

fn build_empty_state(state: &ShotHistoryState) -> El {
    let copy = shot_copy(state.locale);
    let pal = shot_palette(state.theme_dark, state.reduce_transparency);
    col()
        .key("shot-history-empty")
        .w_full()
        .py(48.0)
        .px(20.0)
        .gap(8.0)
        .center()
        .child(
            icon(&MacIcon::HISTORY_CLOCK, 24.0)
                .color(pal.text_muted)
                .a11y_hidden(),
        )
        .child(
            text(copy.history_empty_title)
                .font(MacTypography::style(MacTextRole::Subheadline, true))
                .color(pal.text_primary),
        )
        .child(
            text(copy.history_empty_body)
                .font(MacTypography::style(MacTextRole::Caption1, false))
                .color(pal.text_muted)
                .wrap(),
        )
}

fn build_more_button(item_id: &str, state: &ShotHistoryState) -> El {
    let copy = shot_copy(state.locale);
    let pal = shot_palette(state.theme_dark, state.reduce_transparency);
    let is_active = state.menu_target_id.as_deref() == Some(item_id);
    let is_row_hovered = state.hovered_id.as_deref() == Some(item_id);
    let id_press = item_id.to_owned();

    let icon_color = if is_active || is_row_hovered {
        pal.text_primary
    } else {
        pal.text_muted
    };

    el().key(format!("shot-hist-more-{item_id}"))
        .role("button")
        .label(copy.history_more)
        .size(22.0, 22.0)
        .radius(6.0)
        .continuous_corners()
        .center()
        .fill(if is_active {
            pal.toolbar_hover_bg
        } else {
            Color::TRANSPARENT
        })
        .hover(pal.toolbar_hover_bg)
        .hit()
        .on_press(move |st: &mut ShotHistoryState| {
            if st.menu_target_id.as_deref() == Some(id_press.as_str()) {
                st.close_item_menu();
            } else {
                let (px, py) = st.last_pointer_dip;
                let anchor_x = (px - HISTORY_MENU_W_DIP + 14.0).max(HISTORY_MENU_MARGIN_DIP);
                st.open_item_menu(id_press.clone(), (anchor_x, py + 12.0));
            }
        })
        .child(icon(&MacIcon::ELLIPSIS_VERTICAL, 13.0).color(icon_color).a11y_hidden())
}

fn build_thumbnail(
    item: &ShotHistoryItemView,
    w: f32,
    h: f32,
    radius: f32,
    show_flat_badge: bool,
    state: &ShotHistoryState,
) -> El {
    let pal = shot_palette(state.theme_dark, state.reduce_transparency);
    let copy = shot_copy(state.locale);
    let mut thumb = el()
        .key(format!("shot-hist-thumb-{}", item.id))
        .size(w, h)
        .radius(radius)
        .continuous_corners()
        .clip_rounded(radius)
        .fill(pal.card_thumb_fallback);

    if let Some(px) = &item.thumbnail {
        thumb = thumb.child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .pixels_fit(px, SurfaceFit::Fill)
                .a11y_hidden(),
        );
    }

    if show_flat_badge {
        thumb = thumb.child(
            row()
                .key(format!("shot-hist-flat-badge-{}", item.id))
                .pin(Some(4.0), None, None, Some(4.0))
                .h(16.0)
                .px(5.0)
                .center()
                .radius(4.0)
                .fill(pal.toolbar_active_bg)
                .a11y_hidden()
                .child(
                    text(copy.history_annotated_badge)
                        .font(MacTypography::single_line(MacTextRole::Caption2, true))
                        .color(pal.toolbar_active_fg),
                ),
        );
    }

    thumb
}

fn build_nested_annotated_row(
    child: &ShotHistoryItemView,
    display_index: usize,
    state: &ShotHistoryState,
) -> El {
    let copy = shot_copy(state.locale);
    let pal = shot_palette(state.theme_dark, state.reduce_transparency);
    let is_selected = state.selected_id.as_deref() == Some(child.id.as_str());
    let is_hovered = state.hovered_id.as_deref() == Some(child.id.as_str());
    let fill = if is_selected || is_hovered {
        history_row_surface_colors(state, true).0
    } else {
        Color::TRANSPARENT
    };

    let id_hover = child.id.clone();
    let id_select = child.id.clone();
    let id_ctx = child.id.clone();

    let label = format!("{}{}", copy.history_annotated_item_prefix, display_index);

    row()
        .key(format!("shot-hist-nested-{}", child.id))
        .w_full()
        .px(6.0)
        .py(5.0)
        .gap(8.0)
        .center_y()
        .radius(9.0)
        .continuous_corners()
        .fill(fill)
        .hit()
        .on_hover_change(move |st: &mut ShotHistoryState, inside: bool, _tx: &mut Tx| {
            if inside {
                st.hovered_id = Some(id_hover.clone());
            } else if st.hovered_id.as_deref() == Some(id_hover.as_str()) {
                st.hovered_id = None;
            }
        })
        .on_press(move |st: &mut ShotHistoryState| {
            st.close_item_menu();
            st.selected_id = Some(id_select.clone());
        })
        .on_secondary_press(
            move |st: &mut ShotHistoryState, press: PointerPress, _tx: &mut Tx| {
                st.open_item_menu(id_ctx.clone(), (press.x, press.y));
            },
        )
        .child(build_thumbnail(
            child,
            HISTORY_NESTED_THUMB_W_DIP,
            HISTORY_NESTED_THUMB_H_DIP,
            6.0,
            false,
            state,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(
                    text(label)
                        .font(MacTypography::single_line(MacTextRole::Caption1, true))
                        .color(pal.text_primary)
                        .truncate(),
                )
                .child(
                    text(child.timestamp_label.clone())
                        .font(
                            MacTypography::single_line(MacTextRole::Caption2, false).tabular_nums(),
                        )
                        .color(pal.text_muted),
                ),
        )
        .child(build_more_button(&child.id, state))
}

fn build_nested_annotated_list(item: &ShotHistoryItemView, state: &ShotHistoryState) -> El {
    let pal = shot_palette(state.theme_dark, state.reduce_transparency);
    let total = item.annotated_children.len();
    let mut list = col()
        .key(format!("shot-hist-nested-list-{}", item.id))
        .w_full()
        .pl(10.0)
        .gap(3.0)
        .border_sides([0.0, 0.0, 0.0, 1.5], pal.accent.alpha(0.36));

    for (idx, child) in item.annotated_children.iter().enumerate() {
        let display_number = total.saturating_sub(idx);
        list = list.child(build_nested_annotated_row(child, display_number, state));
    }

    el().w_full().pl(14.0).pr(6.0).pb(6.0).child(list)
}

fn build_history_row_meta(
    item: &ShotHistoryItemView,
    state: &ShotHistoryState,
    ann_children_count: usize,
    is_expanded: bool,
) -> El {
    let copy = shot_copy(state.locale);
    let pal = shot_palette(state.theme_dark, state.reduce_transparency);
    let app_name = display_source_app(&item.source_app, copy.history_source_desktop).to_owned();
    let app_dot = source_app_dot_color(&item.source_app, pal.accent);

    let top_line = row()
        .w_full()
        .gap(5.0)
        .center_y()
        .child(
            el().size(7.0, 7.0)
                .radius(3.5)
                .fill(app_dot)
                .a11y_hidden(),
        )
        .child(
            text(app_name)
                .font(MacTypography::single_line(MacTextRole::Caption1, true))
                .color(pal.text_primary)
                .grow(1.0)
                .min_w(0.0)
                .truncate(),
        )
        .child(
            text(item.timestamp_label.clone())
                .font(MacTypography::single_line(MacTextRole::Caption2, false).tabular_nums())
                .color(pal.text_muted),
        );

    let mut sub_line = row().w_full().gap(6.0).center_y().child(
        text(item.resolution_label.clone())
            .font(MacTypography::single_line(MacTextRole::Caption2, false).tabular_nums())
            .color(pal.text_secondary),
    );

    if !state.show_annotated_directly && ann_children_count > 0 {
        let id_fold = item.id.clone();
        let fold_icon = if is_expanded {
            &MacIcon::CHEVRON_UP
        } else {
            &MacIcon::CHEVRON_DOWN
        };
        let fold_label = format!(
            "{ann_children_count}{}",
            copy.history_annotated_images_suffix
        );
        sub_line = sub_line.child(
            row()
                .key(format!("shot-hist-fold-{}", item.id))
                .role("button")
                .label(fold_label.clone())
                .h(18.0)
                .px(6.0)
                .gap(3.0)
                .center_y()
                .radius(6.0)
                .continuous_corners()
                .fill(pal.translate_bg)
                .border(0.5, pal.translate_border)
                .hit()
                .on_press(move |st: &mut ShotHistoryState| {
                    st.close_item_menu();
                    st.toggle_expanded(&id_fold);
                })
                .child(
                    text(fold_label)
                        .font(MacTypography::single_line(MacTextRole::Caption2, true))
                        .color(pal.accent),
                )
                .child(icon(fold_icon, 9.0).color(pal.accent).a11y_hidden()),
        );
    } else if state.show_annotated_directly && item.is_annotated_image {
        sub_line = sub_line.child(
            text(format!("· {}", copy.history_annotated_badge))
                .font(MacTypography::single_line(MacTextRole::Caption2, true))
                .color(pal.accent),
        );
    }

    col()
        .grow(1.0)
        .min_w(0.0)
        .pt(2.0)
        .gap(6.0)
        .child(top_line)
        .child(sub_line)
}

fn build_history_row(item: &ShotHistoryItemView, state: &ShotHistoryState) -> El {
    let is_selected = state.selected_id.as_deref() == Some(item.id.as_str());
    let is_hovered = state.hovered_id.as_deref() == Some(item.id.as_str());
    let ann_children_count = item.annotated_children.len();
    let is_expanded =
        !state.show_annotated_directly && ann_children_count > 0 && state.is_expanded(&item.id);

    let (row_fill, row_border) = history_row_surface_colors(state, is_selected || is_hovered);
    let (group_fill, group_border) = history_row_surface_colors(state, false);

    let id_hover = item.id.clone();
    let id_select = item.id.clone();
    let id_ctx = item.id.clone();

    let main_row = row()
        .key(format!("shot-hist-row-{}", item.id))
        .w_full()
        .pl(8.0)
        .pr(6.0)
        .py(8.0)
        .gap(9.0)
        .radius(HISTORY_ROW_RADIUS_DIP)
        .continuous_corners()
        .fill(if is_expanded && !(is_selected || is_hovered) {
            Color::TRANSPARENT
        } else {
            row_fill
        })
        .border(
            if is_expanded { 0.0 } else { 0.75 },
            if is_expanded {
                Color::TRANSPARENT
            } else {
                row_border
            },
        )
        .hit()
        .on_hover_change(move |st: &mut ShotHistoryState, inside: bool, _tx: &mut Tx| {
            if inside {
                st.hovered_id = Some(id_hover.clone());
            } else if st.hovered_id.as_deref() == Some(id_hover.as_str()) {
                st.hovered_id = None;
            }
        })
        .on_press(move |st: &mut ShotHistoryState| {
            st.close_item_menu();
            st.selected_id = Some(id_select.clone());
        })
        .on_secondary_press(
            move |st: &mut ShotHistoryState, press: PointerPress, _tx: &mut Tx| {
                st.open_item_menu(id_ctx.clone(), (press.x, press.y));
            },
        )
        .child(build_thumbnail(
            item,
            HISTORY_THUMB_W_DIP,
            HISTORY_THUMB_H_DIP,
            8.0,
            state.show_annotated_directly && item.is_annotated_image,
            state,
        ))
        .child(build_history_row_meta(item, state, ann_children_count, is_expanded))
        .child(build_more_button(&item.id, state));

    if is_expanded {
        col()
            .key(format!("shot-hist-group-{}", item.id))
            .w_full()
            .radius(HISTORY_ROW_RADIUS_DIP)
            .continuous_corners()
            .fill(group_fill)
            .border(0.75, group_border)
            .child(main_row)
            .child(build_nested_annotated_list(item, state))
    } else {
        main_row
    }
}

fn build_history_context_menu(
    state: &ShotHistoryState,
    target_id: &str,
    theme: &MacTheme,
) -> El {
    let copy = shot_copy(state.locale);
    let (raw_x, raw_y) = state.menu_pos_dip;
    let max_x = (state.panel_width_dip - HISTORY_MENU_W_DIP - HISTORY_MENU_MARGIN_DIP)
        .max(HISTORY_MENU_MARGIN_DIP);
    let max_y = (state.panel_height_dip - HISTORY_MENU_EST_H_DIP - HISTORY_MENU_MARGIN_DIP)
        .max(HISTORY_MENU_MARGIN_DIP);
    let mx = raw_x.clamp(HISTORY_MENU_MARGIN_DIP, max_x);
    let my = raw_y.clamp(HISTORY_MENU_MARGIN_DIP, max_y);

    let id_edit = target_id.to_owned();
    let id_save = target_id.to_owned();
    let id_copy = target_id.to_owned();
    let id_pin = target_id.to_owned();
    let id_del = target_id.to_owned();

    let menu = MacMenu::new()
        .key("shot-history-context-menu")
        .item_key_prefix("shot-hist-ctx")
        .width(HISTORY_MENU_W_DIP)
        .min_width(HISTORY_MENU_W_DIP)
        .max_width(HISTORY_MENU_W_DIP)
        .no_shadow_margin()
        .liquid_glass(!state.reduce_transparency && state.surface_style.is_liquid_glass())
        .animated(false)
        .item(
            MacMenuItem::new("edit", copy.history_edit)
                .icon(&MacIcon::PENCIL)
                .on_select(move |st: &mut ShotHistoryState| {
                    st.close_item_menu();
                    if let Some(cb) = &st.callbacks.on_edit {
                        cb(&id_edit);
                    }
                }),
        )
        .item(
            MacMenuItem::new("save", copy.history_save)
                .icon(&MacIcon::FLOPPY_SAVE)
                .on_select(move |st: &mut ShotHistoryState| {
                    st.close_item_menu();
                    if let Some(cb) = &st.callbacks.on_save {
                        cb(&id_save);
                    }
                }),
        )
        .item(
            MacMenuItem::new("copy", copy.history_copy)
                .icon(&MacIcon::CHECKMARK)
                .on_select(move |st: &mut ShotHistoryState| {
                    st.close_item_menu();
                    if let Some(cb) = &st.callbacks.on_copy {
                        cb(&id_copy);
                    }
                }),
        )
        .item(
            MacMenuItem::new("pin", copy.history_pin)
                .icon(&MacIcon::PIN)
                .on_select(move |st: &mut ShotHistoryState| {
                    st.close_item_menu();
                    if let Some(cb) = &st.callbacks.on_pin {
                        cb(&id_pin);
                    }
                }),
        )
        .separator()
        .item(
            MacMenuItem::new("delete", copy.history_delete)
                .icon(&MacIcon::TRASH)
                .destructive(true)
                .on_select(move |st: &mut ShotHistoryState| {
                    st.close_item_menu();
                    if let Some(cb) = &st.callbacks.on_delete {
                        cb(&id_del);
                    }
                }),
        )
        .build(theme);

    let dismiss_backdrop = el()
        .key("shot-history-menu-backdrop")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .hit()
        .on_press(|st: &mut ShotHistoryState| {
            st.close_item_menu();
        })
        .on_secondary_press(|st: &mut ShotHistoryState, _press: PointerPress, _tx: &mut Tx| {
            st.close_item_menu();
        });

    el().key("shot-history-menu-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .child(dismiss_backdrop)
        .child(
            el().absolute(mx, my)
                .transition(Transition::none())
                .motion(Spring::NONE)
                .child(menu),
        )
}

/// Renders the narrow floating Liquid Glass right-docked NanoShot history panel.
pub fn shot_history_view(state: &ShotHistoryState) -> El {
    let theme = build_shot_theme(state.theme_dark, state.reduce_transparency, state.locale);

    let scroll_body = if state.items.is_empty() {
        build_empty_state(state)
    } else {
        let (saved_y, saved_vh, _, _) = HISTORY_VIRTUAL_SCROLL.with(Cell::get);
        let viewport_h = if saved_vh > 40.0 {
            saved_vh
        } else {
            (state.panel_height_dip - 48.0).max(240.0)
        };
        let (start, end, top_spacer, bottom_spacer) =
            compute_history_virtual_window(state, saved_y, viewport_h);
        HISTORY_VIRTUAL_SCROLL.with(|c| c.set((saved_y, viewport_h, start, end)));

        let mut list = col()
            .key("shot-history-list")
            .w_full()
            .padding(HISTORY_LIST_PAD_DIP)
            .gap(HISTORY_ROW_GAP_DIP);
        if top_spacer > 0.0 {
            list = list.child(
                el().key("shot-history-vtop")
                    .w_full()
                    .h(top_spacer)
                    .a11y_hidden(),
            );
        }
        for item in &state.items[start..end] {
            list = list.child(build_history_row(item, state));
        }
        if bottom_spacer > 0.0 {
            list = list.child(
                el().key("shot-history-vbot")
                    .w_full()
                    .h(bottom_spacer)
                    .a11y_hidden(),
            );
        }
        list.on_mount(|_st: &mut ShotHistoryState, tx: &mut Tx| {
            HISTORY_VIRTUAL_SCROLL.with(|c| c.set((0.0, 0.0, 0, 0)));
            tx.live_only();
        })
        .on_layout_tx(|st: &mut ShotHistoryState, _rect, tx: &mut Tx| {
            let (cur_y, cur_vh, prev_start, prev_end) = HISTORY_VIRTUAL_SCROLL.with(Cell::get);
            let eff_vh = if cur_vh > 40.0 {
                cur_vh
            } else {
                (st.panel_height_dip - 48.0).max(240.0)
            };
            let (next_start, next_end, _, _) = compute_history_virtual_window(st, cur_y, eff_vh);
            if (next_start, next_end) != (prev_start, prev_end) {
                HISTORY_VIRTUAL_SCROLL.with(|c| c.set((cur_y, eff_vh, next_start, next_end)));
            } else {
                tx.live_only();
            }
        })
    };

    let scrollable = MacScrollArea::new("shot-history-scroll", scroll_body)
        .edge_style(ScrollEdgeStyle::Soft)
        .grow(1.0)
        .on_scroll_offset(|pos: ScrollPos| {
            HISTORY_VIRTUAL_SCROLL.with(|c| {
                let (_, _, s, e) = Cell::get(c);
                c.set((pos.offset[1].max(0.0), pos.viewport[1].max(0.0), s, e));
            });
        })
        .build(&theme);

    let clipped_content = col()
        .key("shot-history-content-clip")
        .w_full()
        .h_full()
        .radius(HISTORY_RAIL_RADIUS_DIP)
        .continuous_corners()
        .clip_rounded(HISTORY_RAIL_RADIUS_DIP)
        .motion(Spring::NONE)
        .child(build_history_header(state, &theme))
        .child(scrollable);

    let panel_shell = col()
        .key("shot-history-panel")
        .w_full()
        .h_full()
        .radius(HISTORY_RAIL_RADIUS_DIP)
        .continuous_corners()
        .motion(Spring::NONE)
        .child(clipped_content);

    let glass_panel = apply_shot_history_surface_material(
        panel_shell,
        state.surface_style,
        state.theme_dark,
        state.reduce_transparency,
        state.dpi_scale,
        !state.use_external_backdrop,
        !state.use_external_backdrop,
    );

    let mut root = el()
        .key("shot-history-root")
        .w_full()
        .h_full()
        .motion(Spring::NONE)
        .on_pointer_move_local(|st: &mut ShotHistoryState, pt, tx: &mut Tx| {
            st.last_pointer_dip = (pt.x, pt.y);
            tx.live_only();
        })
        .child(glass_panel);

    if let Some(target_id) = state.menu_target_id.as_deref() {
        root = root.child(build_history_context_menu(state, target_id, &theme));
    }

    root
}
