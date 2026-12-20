//! Interactive editable tile grid (apps + folders, long-press jiggle edit mode, drag reorder,
//! drag-to-merge `"未命名"` folders, scroll/paging mode, mouse drag scroll/swipe, and folder modal)
//! for the Floating Apps Launcher card.

use std::time::Duration;

use rune::{Color, Drag, El, Phase, Spring, TextStyle, Tx, col, el, row, text, text_input};

use crate::apps_launcher_classic::{Edit, LONG_PRESS_EDIT_SECS, Tile};
use crate::colors::{
    FloatingElevation, GlassMaterialVariant, accent_blue_for, apply_floating_elevation_shadow,
    apply_glass_surface, apply_popover_dual_hairline_bezel_with_accessibility, fg_primary,
};
use crate::motion::SPRING_WIDGET_GRID_SNAP;
use crate::tokens::{
    APPS_LAUNCHER_GRID_COLUMNS, APPS_LAUNCHER_HEIGHT_DIP, APPS_LAUNCHER_PADDING_DIP,
    APPS_LAUNCHER_SEARCH_HEIGHT_DIP, APPS_LAUNCHER_TILE_GAP_DIP, APPS_LAUNCHER_TILE_HEIGHT_DIP,
    APPS_LAUNCHER_TILE_ICON_SIZE_DIP, APPS_LAUNCHER_TILE_WIDTH_DIP, APPS_LAUNCHER_WIDTH_DIP,
    START_MENU_FOOTER_HEIGHT_DIP,
};

use super::menus::{jiggle_sequence, remove_badge_el, untitled_folder_name};
use super::sections::LauncherThemeCtx;
use super::state::{AppsLauncherState, FloatingTileDrag};

const SWIPE_THRESHOLD_DIP: f32 = 52.0;

#[derive(Clone, Copy)]
struct FloatingGridGeom {
    w: f32,
    h: f32,
    cols: usize,
    rows_per_page: usize,
    cell_w: f32,
    cell_h: f32,
}

impl FloatingGridGeom {
    fn for_state(s: &AppsLauncherState) -> Self {
        let w = APPS_LAUNCHER_WIDTH_DIP - APPS_LAUNCHER_PADDING_DIP * 2.0;
        let full_h = s.grid_viewport_height_dip();
        let h = if s.scroll_mode {
            full_h
        } else {
            (full_h - 24.0).max(APPS_LAUNCHER_TILE_HEIGHT_DIP)
        };
        let cell_w = APPS_LAUNCHER_TILE_WIDTH_DIP + APPS_LAUNCHER_TILE_GAP_DIP;
        let cell_h = APPS_LAUNCHER_TILE_HEIGHT_DIP + APPS_LAUNCHER_TILE_GAP_DIP;
        let rows_per_page = ((h / cell_h).floor() as usize).max(1);
        Self {
            w,
            h,
            cols: APPS_LAUNCHER_GRID_COLUMNS,
            rows_per_page,
            cell_w,
            cell_h,
        }
    }

    fn capacity(self) -> usize {
        self.cols * self.rows_per_page
    }

    fn max_scroll_y(self, count: usize) -> f32 {
        let rows = count.div_ceil(self.cols);
        (rows as f32 * self.cell_h - self.h).max(0.0)
    }

    fn hit(self, local: [f32; 2], scroll_y: f32, icon_only: bool) -> Option<(usize, bool)> {
        if !(0.0..self.w).contains(&local[0]) || !(0.0..self.h).contains(&local[1]) {
            return None;
        }
        let col = local[0] / self.cell_w;
        let row = (local[1] + scroll_y) / self.cell_h;
        if col < 0.0 || col >= self.cols as f32 || row < 0.0 {
            return None;
        }
        if icon_only
            && ((col.fract() - 0.5).abs() >= 0.42 || (row.fract() - 0.48).abs() >= 0.44)
        {
            return None;
        }
        let center = (col.fract() - 0.5).abs() < 0.25 && (row.fract() - 0.44).abs() < 0.28;
        Some((row as usize * self.cols + col as usize, center))
    }
}

fn folder_mini_preview(s: &AppsLauncherState, members: &[String], size: f32) -> El {
    let side = size * 0.88;
    let cell = side * 0.29;
    let inset = (side - 3.0 * cell) * 0.5;
    let mut box_el = apply_glass_surface(
        el().size(side, side)
            .radius(side * 0.22)
            .continuous_corners(),
        GlassMaterialVariant::Regular,
        s.dark,
        s.reduce_transparency,
    );
    for (i, id) in members.iter().take(9).enumerate() {
        if let Some(app) = s.app_by_id(id.as_str()) {
            let x = inset + (i % 3) as f32 * cell;
            let y = inset + (i / 3) as f32 * cell;
            box_el = box_el.child(app.classic_icon(cell, "flt-fold", s.icon_tiles).absolute(x, y));
        }
    }
    el().size(size, size).center().child(box_el)
}

#[allow(clippy::too_many_arguments)]
fn build_tile_el(
    s: &AppsLauncherState,
    entry: &Tile,
    index: usize,
    merge_highlight: bool,
    show_edit: bool,
    ctx: &LauncherThemeCtx,
    prefix: &str,
) -> El {
    let (name, mut visual, app_id_opt) = match entry {
        Tile::App(id) => {
            let Some(app) = s.app_by_id(id.as_str()) else {
                return el();
            };
            (
                app.title.as_str(),
                app.classic_icon(APPS_LAUNCHER_TILE_ICON_SIZE_DIP, prefix, s.icon_tiles),
                Some(id.clone()),
            )
        }
        Tile::Folder { name, members } => (
            name.as_str(),
            folder_mini_preview(s, members, APPS_LAUNCHER_TILE_ICON_SIZE_DIP),
            None,
        ),
    };
    if merge_highlight {
        let sz = APPS_LAUNCHER_TILE_ICON_SIZE_DIP + 6.0;
        visual = el()
            .size(sz, sz)
            .radius(13.0)
            .continuous_corners()
            .center()
            .fill(accent_blue_for(ctx.dark).alpha(0.24))
            .border(2.0, accent_blue_for(ctx.dark).alpha(0.85))
            .child(visual);
    }
    if show_edit && let Some(app_id) = app_id_opt {
        let badge = remove_badge_el(format!("flt-rm-{prefix}-{app_id}"), app_id, ctx.dark)
            .absolute(-3.0, -3.0);
        visual = el()
            .size(
                APPS_LAUNCHER_TILE_ICON_SIZE_DIP,
                APPS_LAUNCHER_TILE_ICON_SIZE_DIP,
            )
            .center()
            .child(visual)
            .child(badge);
    }
    if show_edit && !s.reduce_motion {
        visual = visual.sequence(jiggle_sequence(index));
    }
    col()
        .size(APPS_LAUNCHER_TILE_WIDTH_DIP, APPS_LAUNCHER_TILE_HEIGHT_DIP)
        .px(6.0)
        .py(7.0)
        .gap(5.0)
        .center()
        .radius(10.0)
        .continuous_corners()
        .hover(ctx.hover_bg)
        .child(visual)
        .child(
            text(if s.hide_labels { "" } else { name })
                .truncate()
                .max_w(APPS_LAUNCHER_TILE_WIDTH_DIP - 10.0)
                .font(TextStyle::new(11.5, 520.0))
                .color(ctx.primary),
        )
}

fn handle_floating_drag_down(
    s: &mut AppsLauncherState,
    local: [f32; 2],
    geom: FloatingGridGeom,
    len: usize,
    now: f64,
    tx: &mut Tx,
) {
    if s.context_menu_app_id.is_some() || s.toolbar_menu_open {
        s.dismiss_tile_context_menu();
        s.floating_drag = None;
        return;
    }
    let scroll_y = if s.scroll_mode { s.scroll_offset_y } else { 0.0 };
    let page_offset = if s.scroll_mode {
        0
    } else {
        s.floating_page * geom.capacity()
    };
    let hit = geom
        .hit(local, scroll_y, true)
        .map(|(slot, _)| slot + page_offset)
        .filter(|i| *i < len);
    s.floating_entered_edit = false;
    if let Some(index) = hit {
        s.floating_long_press = Some((now, index));
        s.floating_drag = Some(FloatingTileDrag {
            index,
            in_folder: false,
            is_background: false,
            start: local,
            point: local,
            start_scroll_y: s.scroll_offset_y,
            moving: false,
        });
        if !s.editing {
            tx.wake_after(Duration::from_millis((LONG_PRESS_EDIT_SECS * 1000.0) as u64));
        }
    } else {
        s.floating_long_press = None;
        s.floating_drag = Some(FloatingTileDrag {
            index: 0,
            in_folder: false,
            is_background: true,
            start: local,
            point: local,
            start_scroll_y: s.scroll_offset_y,
            moving: false,
        });
    }
}

fn handle_floating_drag(
    s: &mut AppsLauncherState,
    d: &mut Drag,
    geom: FloatingGridGeom,
    tx: &mut Tx,
) {
    if s.renaming_app.is_some() || s.floating_folder.is_some() {
        return;
    }
    let local = [d.x, d.y];
    let len = s.floating_tiles.len();
    let now = tx.clock();
    match d.phase {
        Phase::Down => handle_floating_drag_down(s, local, geom, len, now, tx),
        Phase::Move => {
            let Some(mut g) = s.floating_drag.clone() else {
                return;
            };
            g.point = local;
            let dist = (local[0] - g.start[0]).hypot(local[1] - g.start[1]);
            if dist > 6.0 {
                g.moving = true;
                s.floating_long_press = None;
            } else if let Some((down_at, _)) = s.floating_long_press
                && !g.is_background
                && now - down_at >= LONG_PRESS_EDIT_SECS
            {
                s.floating_long_press = None;
                s.floating_entered_edit = true;
                s.editing = true;
            }
            if g.moving && g.is_background {
                if s.scroll_mode {
                    let max_y = geom.max_scroll_y(len);
                    s.scroll_offset_y = (g.start_scroll_y - (local[1] - g.start[1])).clamp(0.0, max_y);
                } else {
                    s.floating_swipe_offset = if s.vertical_pages {
                        local[1] - g.start[1]
                    } else {
                        local[0] - g.start[0]
                    };
                }
            }
            s.floating_drag = Some(g);
        }
        Phase::Up => {
            s.floating_long_press = None;
            let drag = s.floating_drag.take();
            let swipe = std::mem::take(&mut s.floating_swipe_offset);
            let entered_edit = std::mem::take(&mut s.floating_entered_edit);
            if d.cancelled() {
                return;
            }
            let Some(g) = drag else { return };
            if g.is_background {
                if g.moving {
                    if !s.scroll_mode {
                        let max_page = len.saturating_sub(1) / geom.capacity();
                        if swipe < -SWIPE_THRESHOLD_DIP {
                            s.floating_page = (s.floating_page + 1).min(max_page);
                        } else if swipe > SWIPE_THRESHOLD_DIP {
                            s.floating_page = s.floating_page.saturating_sub(1);
                        }
                    }
                    return;
                }
                if s.editing {
                    s.editing = false;
                }
                return;
            }
            if !g.moving {
                if entered_edit {
                    return;
                }
                match s.floating_tiles.get(g.index).cloned() {
                    Some(Tile::Folder { name, .. }) => {
                        s.floating_folder = Some(g.index);
                        s.floating_folder_title = rune::TextEdit::new(name);
                        s.query.focused = false;
                    }
                    Some(Tile::App(id)) if !s.editing => {
                        if let Some(cb) = &s.callbacks.on_launch_app {
                            cb(&id);
                        }
                    }
                    _ => {}
                }
                return;
            }
            let scroll_y = if s.scroll_mode { s.scroll_offset_y } else { 0.0 };
            let page_offset = if s.scroll_mode {
                0
            } else {
                s.floating_page * geom.capacity()
            };
            let (to, center) = geom
                .hit(local, scroll_y, false)
                .map(|(slot, c)| (slot + page_offset, c))
                .unwrap_or((len.saturating_sub(1), false));
            if s.allow_folders
                && center
                && to < len
                && to != g.index
                && matches!(s.floating_tiles.get(g.index), Some(Tile::App(_)))
            {
                let name = untitled_folder_name(s.locale).to_owned();
                s.apply_floating_edit(Edit::Merge {
                    from: g.index,
                    onto: to,
                    name,
                });
            } else {
                s.apply_floating_edit(Edit::Move { from: g.index, to });
            }
        }
    }
}

fn populate_floating_stage(
    mut stage: El,
    s: &AppsLauncherState,
    geom: FloatingGridGeom,
    lifted: Option<&FloatingTileDrag>,
    merge_target: Option<usize>,
    ctx: &LauncherThemeCtx,
) -> El {
    let len = s.floating_tiles.len();
    let spring = if s.reduce_motion {
        Spring::NONE
    } else {
        SPRING_WIDGET_GRID_SNAP
    };
    if s.scroll_mode {
        let first_row = ((s.scroll_offset_y / geom.cell_h).floor() as isize - 1).max(0) as usize;
        let vis_rows = (geom.h / geom.cell_h).ceil() as usize + 3;
        let first = first_row * geom.cols;
        let last = ((first_row + vis_rows) * geom.cols).min(len);
        for (idx, entry) in s.floating_tiles.iter().enumerate().take(last).skip(first) {
            let x = (idx % geom.cols) as f32 * geom.cell_w;
            let y = (idx / geom.cols) as f32 * geom.cell_h - s.scroll_offset_y;
            let is_lifted = lifted.is_some_and(|g| g.index == idx);
            let tile_el = build_tile_el(
                s,
                entry,
                idx,
                merge_target == Some(idx),
                s.editing && !is_lifted,
                ctx,
                "flt",
            );
            stage = stage.child(
                tile_el
                    .key(floating_tile_key(entry, idx))
                    .absolute(x, y)
                    .motion(spring)
                    .opacity(if is_lifted { 0.30 } else { 1.0 }),
            );
        }
    } else {
        let cap = geom.capacity();
        let first = s.floating_page.saturating_sub(1) * cap;
        let last = ((s.floating_page + 2) * cap).min(len);
        let swipe = s.floating_swipe_offset;
        let swipe_motion = if swipe.abs() > 0.5 {
            Spring::NONE
        } else {
            spring
        };
        for (idx, entry) in s.floating_tiles.iter().enumerate().take(last).skip(first) {
            let slot = idx % cap;
            let page_delta = (idx / cap) as f32 - s.floating_page as f32;
            let base_x = (slot % geom.cols) as f32 * geom.cell_w;
            let base_y = (slot / geom.cols) as f32 * geom.cell_h;
            let (x, y) = if s.vertical_pages {
                (base_x, base_y + geom.h * page_delta + swipe)
            } else {
                (base_x + geom.w * page_delta + swipe, base_y)
            };
            let is_lifted = lifted.is_some_and(|g| g.index == idx);
            let tile_el = build_tile_el(
                s,
                entry,
                idx,
                merge_target == Some(idx),
                s.editing && !is_lifted,
                ctx,
                "flt",
            );
            stage = stage.child(
                tile_el
                    .key(floating_tile_key(entry, idx))
                    .absolute(x, y)
                    .motion(swipe_motion)
                    .opacity(if is_lifted { 0.30 } else { 1.0 }),
            );
        }
    }
    if let Some(g) = lifted
        && let Some(entry) = s.floating_tiles.get(g.index)
    {
        stage = stage.child(
            build_tile_el(s, entry, g.index, false, false, ctx, "flt-lift")
                .absolute(
                    g.point[0] - APPS_LAUNCHER_TILE_WIDTH_DIP * 0.5,
                    g.point[1] - APPS_LAUNCHER_TILE_HEIGHT_DIP * 0.5,
                )
                .scale(1.06)
                .motion(Spring::NONE),
        );
    }
    stage
}

fn build_floating_page_dots(current: usize, total_pages: usize, dark: bool) -> El {
    let mut dots_row = row().key("flt-page-dots").w_full().h(22.0).center().gap(2.0);
    for p in 0..total_pages {
        let ink = fg_primary(dark).alpha(if current == p { 0.92 } else { 0.32 });
        dots_row = dots_row.child(
            el().size(16.0, 22.0)
                .center()
                .role("button")
                .label(format!("{} / {total_pages}", p + 1))
                .hit()
                .on_press(move |st: &mut AppsLauncherState| {
                    st.floating_page = p;
                })
                .child(el().size(6.5, 6.5).radius(3.25).fill(ink)),
        );
    }
    dots_row
}

/// Builds the interactive editable grid for Floating Launchpad (`All` category & empty query).
pub(super) fn build_floating_editable_grid(
    s: &AppsLauncherState,
    ctx: &LauncherThemeCtx,
) -> El {
    let geom = FloatingGridGeom::for_state(s);
    let len = s.floating_tiles.len();
    let bottom_reserved = APPS_LAUNCHER_PADDING_DIP
        + START_MENU_FOOTER_HEIGHT_DIP
        + 8.0
        + if s.search_bottom {
            APPS_LAUNCHER_SEARCH_HEIGHT_DIP + 8.0
        } else {
            0.0
        };
    let grid_top_in_card =
        APPS_LAUNCHER_HEIGHT_DIP - bottom_reserved - s.grid_viewport_height_dip();
    let lifted = s
        .floating_drag
        .as_ref()
        .filter(|g| g.moving && !g.is_background && !g.in_folder);
    let merge_target = lifted.and_then(|g| {
        if !s.allow_folders || !matches!(s.floating_tiles.get(g.index), Some(Tile::App(_))) {
            return None;
        }
        let scroll_y = if s.scroll_mode { s.scroll_offset_y } else { 0.0 };
        let page_offset = if s.scroll_mode {
            0
        } else {
            s.floating_page * geom.capacity()
        };
        let (slot, center) = geom.hit(g.point, scroll_y, false)?;
        let to = slot + page_offset;
        (center && to != g.index && to < len).then_some(to)
    });

    let stage = el()
        .key("apps-floating-editable-stage")
        .w_full()
        .h(geom.h)
        .clip_x()
        .clip_y()
        .hit()
        .on_drag(move |st: &mut AppsLauncherState, d, tx| handle_floating_drag(st, d, geom, tx))
        .on_wheel(move |st: &mut AppsLauncherState, ev, _| {
            if st.floating_folder.is_some() || ev.dy.abs() < 0.05 {
                return false;
            }
            st.context_menu_app_id = None;
            st.toolbar_menu_open = false;
            if st.scroll_mode {
                let max_y = geom.max_scroll_y(st.floating_tiles.len());
                st.scroll_offset_y = (st.scroll_offset_y - ev.dy * 1.2).clamp(0.0, max_y);
            } else {
                let max_page = st.floating_tiles.len().saturating_sub(1) / geom.capacity();
                if ev.dy < 0.0 {
                    st.floating_page = (st.floating_page + 1).min(max_page);
                } else {
                    st.floating_page = st.floating_page.saturating_sub(1);
                }
            }
            true
        })
        .on_secondary_press_local(move |st: &mut AppsLauncherState, pt, _| {
            let scroll_y = if st.scroll_mode { st.scroll_offset_y } else { 0.0 };
            let page_offset = if st.scroll_mode {
                0
            } else {
                st.floating_page * geom.capacity()
            };
            let hit = geom
                .hit([pt.x, pt.y], scroll_y, true)
                .map(|(slot, _)| slot + page_offset)
                .and_then(|idx| match st.floating_tiles.get(idx) {
                    Some(Tile::App(id)) => Some(id.clone()),
                    _ => None,
                });
            if let Some(id) = hit {
                st.open_tile_context_menu(
                    id,
                    APPS_LAUNCHER_PADDING_DIP + pt.x,
                    grid_top_in_card + pt.y,
                );
            } else {
                st.dismiss_tile_context_menu();
            }
        });

    let stage = populate_floating_stage(stage, s, geom, lifted, merge_target, ctx);
    if s.scroll_mode {
        stage
    } else {
        let total_pages = len.div_ceil(geom.capacity()).max(1);
        col()
            .w_full()
            .h_full()
            .child(stage)
            .child(build_floating_page_dots(s.floating_page, total_pages, ctx.dark))
    }
}

fn build_floating_folder_panel_material(
    s: &AppsLauncherState,
    ctx: &LauncherThemeCtx,
) -> crate::surface_material::SurfaceMaterial {
    crate::surface_material::SurfaceMaterial::card(
        s.surface_style,
        ctx.dark,
        ctx.reduce_transparency,
    )
    .with_dpi_scale(ctx.scale)
    .with_shadow(crate::surface_material::SurfaceShadow::Dock)
    .map_liquid_spec(|spec| {
        let mut s_spec = crate::surface_material::base_liquid_glass_spec_with_backdrop(
            ctx.dark,
            s.surface_style.glass_tinted,
            s.surface_style
                .blur_percent
                .clamp(20, crate::surface_material::LIQUID_GLASS_MAX_CARD_BLUR_PERCENT),
            macos_kit::theme::GlassBackdropMode::InWindowBlur,
        );
        s_spec.lip_bezel = false;
        s_spec.frost_radius = s_spec.frost_radius.max(14.0);
        if !ctx.dark {
            let light_alpha = if s.surface_style.glass_tinted { 0.56 } else { 0.44 };
            s_spec.base_fills = Default::default();
            s_spec.base_fills[0] = (
                [1.0, 1.0, 1.0, light_alpha],
                macos_optical::FigmaBlendMode::Normal,
            );
        }
        if let Some(physical) = &mut s_spec.physical {
            physical.frost_mix = 0.85;
            if !ctx.dark {
                physical.tint_alpha = 0.0;
            }
            physical.bezel_width_pt = 14.0;
            physical.glass_thickness_pt = 20.0;
            physical.specular_opacity = if ctx.dark { 0.86 } else { 0.90 };
            physical.opposite_rim_gain = 0.48;
        }
        *spec = s_spec;
    })
}

/// Renders the open-folder modal overlay inside the Floating Apps Launcher card.
pub(super) fn build_floating_folder_overlay(
    s: &AppsLauncherState,
    ctx: &LauncherThemeCtx,
) -> Option<El> {
    let folder_idx = s.floating_folder?;
    let Tile::Folder { members, .. } = s.floating_tiles.get(folder_idx)? else {
        return None;
    };
    const FOLDER_COLS: usize = 4;
    const FOLDER_PAD_DIP: f32 = 16.0;
    const FOLDER_GAP_DIP: f32 = 8.0;
    let panel_w = (FOLDER_COLS as f32 * APPS_LAUNCHER_TILE_WIDTH_DIP
        + (FOLDER_COLS - 1) as f32 * FOLDER_GAP_DIP
        + FOLDER_PAD_DIP * 2.0)
        .min(APPS_LAUNCHER_WIDTH_DIP - 40.0);
    let panel_h = 340.0_f32;
    let px = (APPS_LAUNCHER_WIDTH_DIP - panel_w) * 0.5;
    let py = (APPS_LAUNCHER_HEIGHT_DIP - panel_h) * 0.5;

    let title_input = text_input(&s.floating_folder_title, TextStyle::new(18.0, 620.0))
        .key("flt-folder-name")
        .label(untitled_folder_name(s.locale))
        .single_line()
        .w(240.0)
        .color(ctx.primary)
        .on_edit(|st: &mut AppsLauncherState| &mut st.floating_folder_title)
        .on_submit(|st: &mut AppsLauncherState, _| {
            if let Some(fi) = st.floating_folder {
                let name = st.floating_folder_title.text.clone();
                st.apply_floating_edit(Edit::Rename { folder: fi, name });
            }
        });

    let mut rows_col = col().w_full().gap(FOLDER_GAP_DIP);
    for (r_idx, chunk) in members.chunks(FOLDER_COLS).enumerate() {
        let mut r = row().w_full().gap(FOLDER_GAP_DIP);
        for (c_idx, app_id) in chunk.iter().enumerate() {
            let member_idx = r_idx * FOLDER_COLS + c_idx;
            let entry = Tile::App(app_id.clone());
            let launch_id = app_id.clone();
            let ctx_id = app_id.clone();
            let mut tile_el = build_tile_el(
                s,
                &entry,
                member_idx,
                false,
                s.editing,
                ctx,
                "flt-in-fold",
            )
            .hit()
            .on_press(move |st: &mut AppsLauncherState| {
                if !st.editing
                    && let Some(cb) = &st.callbacks.on_launch_app
                {
                    cb(&launch_id);
                }
            })
            .on_secondary_press_local(move |st: &mut AppsLauncherState, pt, _| {
                st.open_tile_context_menu(ctx_id.clone(), px + 16.0 + pt.x, py + 56.0 + pt.y);
            });
            if s.editing {
                tile_el = tile_el.on_drag(move |st: &mut AppsLauncherState, d: &mut Drag, _| {
                    if d.phase == Phase::Up && !d.cancelled() {
                        let [wx, wy] = d.window_point();
                        let m = st.shadow_margin_dip.max(0.0);
                        let cx = wx - m;
                        let cy = wy - m;
                        let outside =
                            cx < px || cx > px + panel_w || cy < py || cy > py + panel_h;
                        if outside && let Some(fi) = st.floating_folder {
                            let to = st.floating_tiles.len();
                            st.apply_floating_edit(Edit::Extract {
                                folder: fi,
                                member: member_idx,
                                to,
                            });
                            st.floating_folder = None;
                            st.query.focused = true;
                        }
                    }
                });
            }
            r = r.child(tile_el);
        }
        rows_col = rows_col.child(r);
    }

    let panel_mat = build_floating_folder_panel_material(s, ctx);
    let panel_is_liquid = panel_mat.is_liquid_glass();
    let panel_base = apply_floating_elevation_shadow(
        panel_mat.apply(
            col()
                .key("flt-folder-panel")
                .absolute(px, py)
                .size(panel_w, panel_h)
                .padding(FOLDER_PAD_DIP)
                .gap(10.0)
                .radius(22.0)
                .continuous_corners(),
        ),
        FloatingElevation::Popover,
        ctx.dark,
    );
    let panel = if panel_is_liquid {
        panel_base
    } else {
        apply_popover_dual_hairline_bezel_with_accessibility(
            panel_base,
            ctx.scale,
            ctx.dark,
            ctx.reduce_transparency,
        )
    }
    .hit()
    .on_press(|_: &mut AppsLauncherState| {})
    .child(row().w_full().center().child(title_input))
    .child(
        el().key("flt-folder-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .clip_rounded(10.0)
            .scroll(rune::ScrollSpec::default())
            .child(rows_col),
    );

    Some(
        el().key("flt-folder-scrim")
            .absolute(0.0, 0.0)
            .size(APPS_LAUNCHER_WIDTH_DIP, APPS_LAUNCHER_HEIGHT_DIP)
            .fill(Color::BLACK.alpha(if ctx.dark { 0.36 } else { 0.16 }))
            .hit()
            .on_press(|st: &mut AppsLauncherState| {
                if let Some(fi) = st.floating_folder {
                    let name = st.floating_folder_title.text.clone();
                    st.apply_floating_edit(Edit::Rename { folder: fi, name });
                }
                st.floating_folder = None;
                st.query.focused = true;
            })
            .child(panel),
    )
}

fn floating_tile_key(entry: &Tile, index: usize) -> String {
    match entry {
        Tile::App(id) => format!("flt-tile-{id}"),
        Tile::Folder { name, members } => {
            format!(
                "flt-folder-{}-{}",
                members.first().map_or(name.as_str(), String::as_str),
                index
            )
        }
    }
}
