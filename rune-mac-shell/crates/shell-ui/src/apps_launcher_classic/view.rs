use std::collections::HashMap;
use std::time::Duration;

use macos_kit::icons::MacIcon;
use rune::{Anim, Color, Cx, El, Spring, TextStyle, col, el, icon, row, text, text_input};

use super::gestures;
use super::grid::{FOLDER_MAX_VISIBLE_ROWS, FolderLayout, Grid, tile_icon_side};
use super::{AppsLauncherState, ClassicState, Tile, folder_name};
use crate::AppsLauncherItem;
use crate::apps_launcher::menus::{
    build_app_context_menu, build_dots_menu_button, build_rename_modal,
    build_toolbar_dropdown_menu, jiggle_sequence, remove_badge_el,
};
use crate::colors::{
    GlassMaterialVariant, accent_blue_for, apply_glass_surface,
    apply_popover_dual_hairline_bezel_with_accessibility, fg_primary, fg_secondary,
    launchpad_folder_dim_alpha, launchpad_gray_mask, launchpad_surface, launchpad_vignette_edge,
};
use crate::motion::{
    SPRING_LAUNCHPAD_DROP, SPRING_LAUNCHPAD_LIFT, SPRING_LAUNCHPAD_PAGE,
    SPRING_LAUNCHPAD_REORDER, spring_for_motion,
};
use crate::surface_material::{SurfaceMaterial, SurfaceShadow};

enum Catalog<'a> {
    Indexed(&'a AppsLauncherState),
    Filtered(HashMap<&'a str, &'a AppsLauncherItem>),
}

impl<'a> Catalog<'a> {
    #[inline]
    fn get_app(&self, id: &str) -> Option<&'a AppsLauncherItem> {
        match self {
            Self::Indexed(state) => state.app_by_id(id),
            Self::Filtered(map) => map.get(id).copied(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LaunchpadGlassRole {
    SearchBar,
    FolderTile,
    FolderPanel,
}

pub(super) fn configure_launchpad_liquid_spec(
    spec: &mut macos_optical::LiquidGlassSpec,
    dark: bool,
    role: LaunchpadGlassRole,
) {
    let tinted = spec.base_fills[0].0[3] > 0.01;
    spec.directional_specular_rim = true;
    // Fullscreen Launchpad sits atop its own `HostBackdropController` blur + dimmed veil;
    // keep `lip_bezel = false` so `OpticalPass` never routes Launchpad chrome or expanded
    // folder panels to an external raw-desktop `lens_source` (which would punch straight
    // through the Launchpad backdrop).
    spec.lip_bezel = false;
    spec.corner_smoothing = 0.6;
    spec.inside_stroke = None;
    spec.frost_radius = match role {
        LaunchpadGlassRole::FolderPanel => spec.frost_radius.max(12.0),
        LaunchpadGlassRole::SearchBar | LaunchpadGlassRole::FolderTile => 0.0,
    };
    if !dark {
        // In Light Launchpad, Dock's downward-darkening Luminosity fill (`172.5/255`) combined
        // with the translucent Launchpad surface shifts opened folders into murky dark gray.
        // Use a unified luminous light glass coating across SearchBar, closed FolderTile, and
        // expanded FolderPanel so opening a folder preserves a stable Light glass background.
        let light_alpha = match (role, tinted) {
            (LaunchpadGlassRole::SearchBar, true) => 0.42,
            (LaunchpadGlassRole::SearchBar, false) => 0.30,
            (_, true) => 0.48,
            (_, false) => 0.36,
        };
        spec.base_fills = Default::default();
        spec.base_fills[0] = (
            [1.0, 1.0, 1.0, light_alpha],
            macos_optical::FigmaBlendMode::Normal,
        );
    }
    if let Some(physical) = &mut spec.physical {
        if !dark {
            physical.tint_alpha = 0.0;
        }
        match role {
            LaunchpadGlassRole::SearchBar => {
                physical.frost_mix = 0.0;
                physical.bezel_width_pt = 10.0;
                physical.glass_thickness_pt = 16.0;
                physical.specular_opacity = if dark { 0.84 } else { 0.88 };
                physical.opposite_rim_gain = 0.48;
            }
            LaunchpadGlassRole::FolderTile => {
                physical.frost_mix = 0.0;
                physical.bezel_width_pt = 9.0;
                physical.glass_thickness_pt = 15.0;
                physical.specular_opacity = if dark { 0.82 } else { 0.85 };
                physical.opposite_rim_gain = 0.45;
            }
            LaunchpadGlassRole::FolderPanel => {
                // Sample & blur the in-window Launchpad backdrop so fading desktop tiles
                // softly refract beneath the expanded folder without ever leaking raw desktop.
                physical.frost_mix = 0.45;
                physical.bezel_width_pt = 16.0;
                physical.glass_thickness_pt = 22.0;
                physical.specular_opacity = if dark { 0.88 } else { 0.92 };
                physical.opposite_rim_gain = 0.50;
            }
        }
    }
}

/// Applies the project's canonical Liquid Glass (`SurfaceMaterial` -> `base_liquid_glass_spec`)
/// for Launchpad search bar, folder preview tiles, and expanded folder panels, with automatic
/// Frosted and Reduce Transparency fallbacks.
pub(crate) fn launchpad_glass(
    base: El,
    s: &AppsLauncherState,
    scale: f32,
    role: LaunchpadGlassRole,
) -> El {
    let dark = s.dark;
    let reduced = s.reduce_transparency;
    if reduced || s.surface_style.is_frosted() {
        let styled = apply_glass_surface(
            base.continuous_corners(),
            GlassMaterialVariant::Regular,
            dark,
            reduced,
        );
        return apply_popover_dual_hairline_bezel_with_accessibility(styled, scale, dark, reduced);
    }

    let shadow = match role {
        LaunchpadGlassRole::SearchBar | LaunchpadGlassRole::FolderTile => SurfaceShadow::Card,
        LaunchpadGlassRole::FolderPanel => SurfaceShadow::Dock,
    };
    SurfaceMaterial::card(s.surface_style, dark, false)
        .with_dpi_scale(scale)
        .with_shadow(shadow)
        .map_liquid_spec(|spec| configure_launchpad_liquid_spec(spec, dark, role))
        .apply(base)
}

fn search_bar_rect(width: f32, height: f32, search_bottom: bool) -> (f32, f32, f32) {
    let w = (width * 0.52).clamp(280.0, 380.0);
    let x = (width - w) * 0.5;
    let y = if search_bottom { height - 52.0 } else { 18.0 };
    (x, y, w)
}

fn search_bar(s: &AppsLauncherState, width: f32, height: f32, scale: f32) -> El {
    let (x, y, w) = search_bar_rect(width, height, s.search_bottom);
    let strings = s.locale.strings();
    let accent = accent_blue_for(s.dark);
    let field = text_input(&s.query, TextStyle::new(15.0, 460.0))
        .key("classic-search")
        .label(strings.apps_launcher_title)
        .single_line()
        .grow(1.0)
        .color(fg_primary(s.dark))
        .caret(accent, accent.alpha(0.30))
        .placeholder(strings.apps_search_placeholder, fg_secondary(s.dark))
        .on_edit(|s: &mut AppsLauncherState| &mut s.query)
        .on_input_change(|s: &mut AppsLauncherState, _| gestures::search(s));
    launchpad_glass(
        row().absolute(x, y).size(w, 36.0).radius(18.0),
        s,
        scale,
        LaunchpadGlassRole::SearchBar,
    )
    .center_y()
    .gap(8.0)
    .pl(14.0)
    .pr(6.0)
    .child(icon(&MacIcon::SEARCH, 16.0).color(fg_secondary(s.dark)))
    .child(field)
    .children(s.show_shortcut.then(|| {
        text("Ctrl+Shift+L")
            .font(TextStyle::new(11.0, 470.0))
            .color(fg_secondary(s.dark))
    }))
    .child(build_dots_menu_button(
        s.dark,
        s.toolbar_menu_open,
        s.locale,
    ))
}

fn folder_preview(
    s: &AppsLauncherState,
    catalog: &Catalog<'_>,
    members: &[String],
    size: f32,
    scale: f32,
    prefix: &str,
) -> El {
    let side = size * 0.88;
    let cell = side * 0.29;
    let inset = (side - 3.0 * cell) * 0.5;
    let mut preview = launchpad_glass(
        el().size(side, side).radius(side * 0.22),
        s,
        scale,
        LaunchpadGlassRole::FolderTile,
    );
    for (i, id) in members.iter().take(9).enumerate() {
        if let Some(app) = catalog.get_app(id.as_str()) {
            let x = inset + (i % 3) as f32 * cell;
            let y = inset + (i / 3) as f32 * cell;
            preview = preview.child(app.classic_icon(cell, prefix, s.icon_tiles).absolute(x, y));
        }
    }
    el().size(size, size).center().child(preview)
}

#[allow(clippy::too_many_arguments)]
fn tile(
    s: &AppsLauncherState,
    catalog: &Catalog<'_>,
    entry: &Tile,
    cell: (f32, f32),
    scale: f32,
    selected: bool,
    merge_highlight: bool,
    show_edit_chrome: bool,
    is_lifted: bool,
    index: usize,
    prefix: &str,
) -> El {
    let (w, h) = cell;
    let side = tile_icon_side(cell);
    let (name, mut image, app_id_for_delete) = match entry {
        Tile::App(id) => {
            let Some(app) = catalog.get_app(id.as_str()) else {
                return el();
            };
            (
                app.title.as_str(),
                app.classic_icon(side, prefix, s.icon_tiles),
                Some(id.clone()),
            )
        }
        Tile::Folder { name, members } => (
            name.as_str(),
            folder_preview(s, catalog, members, side, scale, prefix),
            None,
        ),
    };
    if !is_lifted && !s.reduce_motion {
        image = image.hover_scale(1.045).press_scale(0.95);
    }
    if merge_highlight {
        image = el()
            .size(side + 10.0, side + 10.0)
            .radius((side + 10.0) * 0.24)
            .continuous_corners()
            .center()
            .fill(accent_blue_for(s.dark).alpha(0.22))
            .border(2.0, accent_blue_for(s.dark).alpha(0.88))
            .child(image);
    }
    if show_edit_chrome && let Some(app_id) = app_id_for_delete {
        let badge = remove_badge_el(
            format!("classic-rm-{prefix}-{app_id}"),
            app_id,
            s.dark,
        )
        .absolute(-3.0, -3.0);
        image = el().size(side, side).center().child(image).child(badge);
    }
    if show_edit_chrome && !s.reduce_motion {
        image = image.sequence(jiggle_sequence(index));
    }
    let ink = fg_primary(s.dark);
    col()
        .size(w, h)
        .center()
        .gap(4.0)
        .role("button")
        .label(name.to_owned())
        .child(image)
        .child(
            el().radius(6.0)
                .px(6.0)
                .center()
                .h(20.0)
                .fill(if selected {
                    accent_blue_for(s.dark)
                } else {
                    Color::TRANSPARENT
                })
                .child(
                    text(if s.hide_labels { "" } else { name })
                        .truncate()
                        .max_w((w - 16.0).max(1.0))
                        .font(TextStyle::new(13.0, 540.0))
                        .color(if selected { Color::WHITE } else { ink }),
                ),
        )
}

fn drop_slot_guide(cell: (f32, f32), dark: bool) -> El {
    let (w, h) = cell;
    let side = tile_icon_side(cell) * 0.90;
    let ink = if dark { Color::WHITE } else { Color::BLACK };
    col().size(w, h).center().pb(22.0).inert().child(
        el().size(side, side)
            .radius(side * 0.24)
            .continuous_corners()
            .fill(ink.alpha(if dark { 0.08 } else { 0.05 }))
            .border(1.5, ink.alpha(if dark { 0.22 } else { 0.14 })),
    )
}

fn dots(
    current: usize,
    total: usize,
    width: f32,
    y: f32,
    dark: bool,
    prefix: &str,
    spring: Spring,
) -> El {
    let total = total.max(1);
    let shown = total.min(((width - 32.0) / 22.0).max(1.0) as usize);
    let first = current.saturating_sub(shown / 2).min(total - shown);
    let group_w = shown as f32 * 22.0;
    let mut group = row()
        .absolute((width - group_w) * 0.5, y)
        .h(24.0)
        .center_y();
    for i in first..first + shown {
        let active = current == i;
        let ink = fg_primary(dark).alpha(if active { 0.96 } else { 0.34 });
        group = group.child(
            el().size(22.0, 24.0)
                .center()
                .role("button")
                .label(format!("{} / {total}", i + 1))
                .on_press(move |s: &mut AppsLauncherState| gestures::page(s, i))
                .child(
                    el().key(format!("classic-dot-{prefix}-{i}"))
                        .size(if active { 18.0 } else { 7.0 }, 7.0)
                        .radius(3.5)
                        .fill(ink)
                        .motion(spring),
                ),
        );
    }
    group
}

fn folder_scrollbar(fl: FolderLayout, scroll_y: f32, max_y: f32, dark: bool) -> El {
    let track_h = (fl.grid.h - 12.0).max(24.0);
    let content_h = fl.grid.h + max_y;
    let thumb_h = ((fl.grid.h / content_h) * track_h).clamp(28.0, track_h);
    let ratio = (scroll_y / max_y).clamp(0.0, 1.0);
    let thumb_y = fl.grid.y + 6.0 + ratio * (track_h - thumb_h);
    let thumb_x = fl.panel_x + fl.panel_w - 14.0;
    let ink = if dark {
        Color::WHITE.alpha(0.36)
    } else {
        Color::BLACK.alpha(0.28)
    };
    el().key("classic-folder-scrollbar")
        .absolute(thumb_x, thumb_y)
        .size(4.5, thumb_h)
        .radius(2.25)
        .fill(ink)
        .inert()
}

struct GridSprings {
    page: Spring,
    reorder: Spring,
    drop: Spring,
    lift: Spring,
}

impl GridSprings {
    fn for_motion(reduce_motion: bool) -> Self {
        Self {
            page: spring_for_motion(SPRING_LAUNCHPAD_PAGE, reduce_motion),
            reorder: spring_for_motion(SPRING_LAUNCHPAD_REORDER, reduce_motion),
            drop: spring_for_motion(SPRING_LAUNCHPAD_DROP, reduce_motion),
            lift: spring_for_motion(SPRING_LAUNCHPAD_LIFT, reduce_motion),
        }
    }
}

struct GridRenderCtx<'a> {
    grid: Grid,
    viewport_origin: (f32, f32),
    page_stride: (f32, f32),
    page: usize,
    capacity: usize,
    swipe: f32,
    prefix: &'static str,
    active: bool,
    gesture: Option<&'a gestures::Gesture>,
    merge_target: Option<usize>,
    preview_target: Option<usize>,
    show_edit: bool,
    springs: GridSprings,
}

struct Scene<'a> {
    state: &'a AppsLauncherState,
    classic: &'a ClassicState,
    catalog: Catalog<'a>,
    size: (f32, f32),
    scale: f32,
}

impl Scene<'_> {
    fn build_tile_node(
        &self,
        ctx: &GridRenderCtx<'_>,
        entry: &Tile,
        index: usize,
        pos: (f32, f32),
        frame_anim: Anim,
    ) -> El {
        let s = self.state;
        let is_lifted = ctx.gesture.is_some_and(|g| g.index == index);
        let is_merge = ctx.merge_target == Some(index);
        let selected = ctx.active && s.keyboard_nav_active && s.selected_index == index;
        let id = tile_key(entry);
        let full_key = format!("classic-{}-{id}", ctx.prefix);
        let is_just_dropped = self.classic.just_dropped_key.as_deref() == Some(full_key.as_str());
        let content = tile(
            s,
            &self.catalog,
            entry,
            ctx.grid.cell(),
            self.scale,
            selected,
            is_merge,
            ctx.show_edit && !is_lifted,
            is_lifted,
            index,
            ctx.prefix,
        );
        let target_scale = if is_lifted {
            1.10
        } else if is_merge {
            1.08
        } else {
            1.0
        };
        let scale_curve: Anim = if is_just_dropped {
            ctx.springs.drop.into()
        } else {
            ctx.springs.lift.into()
        };
        let node = content
            .key(full_key)
            .absolute(pos.0, pos.1)
            .frame_motion(frame_anim)
            .scale(target_scale)
            .scale_motion(scale_curve)
            .opacity(if is_lifted { 0.94 } else { 1.0 })
            .opacity_motion(ctx.springs.lift);
        if is_lifted {
            node.paint_order(100)
        } else if is_merge {
            node.paint_order(20)
        } else {
            node
        }
    }

    fn grid_scroll(&self, items: &[Tile], ctx: &GridRenderCtx<'_>, folder: bool) -> El {
        let s = self.state;
        let axis = if folder {
            &self.classic.folder_scroll
        } else {
            &self.classic.scroll
        };
        let scroll_y = axis.y;
        let (_, cell_h) = ctx.grid.cell();
        let first_row = ((scroll_y / cell_h).floor() as isize - 1).max(0) as usize;
        let visible_rows = (ctx.grid.h / cell_h).ceil() as usize + 3;
        let first = first_row * ctx.grid.columns;
        let last = ((first_row + visible_rows) * ctx.grid.columns).min(items.len());
        axis.live_offset.snap([0.0, -scroll_y]);

        let clip_x = if folder { ctx.viewport_origin.0 } else { 0.0 };
        let clip_w = if folder {
            ctx.page_stride.0
        } else {
            self.size.0
        };
        let mut canvas = el()
            .absolute(0.0, 0.0)
            .size(clip_w, ctx.grid.h)
            .live_offset(&axis.live_offset);

        if let Some(slot) = ctx.preview_target {
            let (gx, raw_gy) = ctx.grid.position(slot);
            canvas = canvas.child(
                drop_slot_guide(ctx.grid.cell(), s.dark)
                    .key(format!("classic-drop-guide-{}", ctx.prefix))
                    .absolute(gx - clip_x, raw_gy - ctx.grid.y)
                    .frame_motion(ctx.springs.reorder)
                    .paint_order(-1),
            );
        }

        let dragged_idx = ctx.gesture.map(|g| g.index);
        for index in first..last {
            if folder && dragged_idx == Some(index) {
                continue;
            }
            if let Some(entry) = items.get(index) {
                canvas = self.append_scroll_tile(canvas, ctx, entry, index, clip_x, scroll_y);
            }
        }
        if !folder
            && let Some(di) = dragged_idx
            && !(first..last).contains(&di)
            && let Some(entry) = items.get(di)
        {
            canvas = self.append_scroll_tile(canvas, ctx, entry, di, clip_x, scroll_y);
        }

        let clipped = el()
            .absolute(clip_x, ctx.grid.y)
            .size(clip_w, ctx.grid.h)
            .clip_soft(0.0)
            .child(canvas);

        if folder
            && let Some(di) = dragged_idx
            && let Some(entry) = items.get(di)
            && let Some(g) = ctx.gesture
        {
            // Render actively dragged folder tile above and outside the clipped folder viewport
            // so extracting an app out of the folder onto the desktop is never clipped.
            let lifted = self.build_tile_node(
                ctx,
                entry,
                di,
                (g.point[0] - g.grab_offset[0], g.point[1] - g.grab_offset[1]),
                Anim::INSTANT,
            );
            return el()
                .absolute(0.0, 0.0)
                .size(self.size.0, self.size.1)
                .child(clipped)
                .child(lifted);
        }
        clipped
    }

    fn append_scroll_tile(
        &self,
        canvas: El,
        ctx: &GridRenderCtx<'_>,
        entry: &Tile,
        index: usize,
        clip_x: f32,
        scroll_y: f32,
    ) -> El {
        let is_lifted = ctx.gesture.is_some_and(|g| g.index == index);
        let (x, y, frame_anim) = if let Some(g) = ctx.gesture.filter(|_| is_lifted) {
            (
                g.point[0] - clip_x - g.grab_offset[0],
                g.point[1] - ctx.grid.y + scroll_y - g.grab_offset[1],
                Anim::INSTANT,
            )
        } else {
            let vis = match ctx.gesture {
                Some(g) => gestures::visual_slot_index(index, g.index, ctx.preview_target),
                None => index,
            };
            let (sx, raw_y) = ctx.grid.position(vis);
            let full_key = format!("classic-{}-{}", ctx.prefix, tile_key(entry));
            let spring = if self.classic.just_dropped_key.as_deref() == Some(full_key.as_str()) {
                ctx.springs.drop
            } else {
                ctx.springs.reorder
            };
            (sx - clip_x, raw_y - ctx.grid.y, spring.into())
        };
        canvas.child(self.build_tile_node(ctx, entry, index, (x, y), frame_anim))
    }

    fn append_paged_tile(
        &self,
        layer: El,
        ctx: &GridRenderCtx<'_>,
        entry: &Tile,
        index: usize,
    ) -> El {
        let s = self.state;
        let is_lifted = ctx.gesture.is_some_and(|g| g.index == index);
        let (x, y, frame_anim) = if let Some(g) = ctx.gesture.filter(|_| is_lifted) {
            (
                g.point[0] - g.grab_offset[0],
                g.point[1] - g.grab_offset[1],
                Anim::INSTANT,
            )
        } else {
            let vis = match ctx.gesture {
                Some(g) => gestures::visual_slot_index(index, g.index, ctx.preview_target),
                None => index,
            };
            let (sx, sy) = ctx.grid.position(vis % ctx.capacity);
            let dx = (vis / ctx.capacity) as f32 - ctx.page as f32;
            let local_x = sx - ctx.viewport_origin.0;
            let local_y = sy - ctx.viewport_origin.1;
            let px = if s.vertical_pages {
                local_x
            } else {
                local_x + ctx.page_stride.0 * dx + ctx.swipe
            };
            let py = if s.vertical_pages {
                local_y + ctx.page_stride.1 * dx + ctx.swipe
            } else {
                local_y
            };
            let anim = if ctx.swipe.abs() > 0.5 {
                Anim::INSTANT
            } else {
                let full_key = format!("classic-{}-{}", ctx.prefix, tile_key(entry));
                if self.classic.just_dropped_key.as_deref() == Some(full_key.as_str()) {
                    ctx.springs.drop.into()
                } else if ctx.gesture.is_some() {
                    ctx.springs.reorder.into()
                } else {
                    ctx.springs.page.into()
                }
            };
            (px, py, anim)
        };
        layer.child(self.build_tile_node(ctx, entry, index, (x, y), frame_anim))
    }

    fn grid(&self, items: &[Tile], grid: Grid, page: usize, folder_panel: Option<FolderLayout>) -> El {
        let folder = folder_panel.is_some();
        let capacity = grid.columns * grid.rows;
        let s = self.state;
        let scroll_mode = folder || s.scroll_mode;
        let (viewport_origin, page_stride) = match folder_panel {
            Some(fl) => ((fl.panel_x, fl.grid.y), (fl.panel_w, fl.grid.h)),
            None => ((0.0, 0.0), self.size),
        };
        let active = self.classic.folder.is_some() == folder;
        let gesture = self
            .classic
            .drag
            .as_ref()
            .filter(|g| g.moving && !g.is_background && active);
        let merge_target = if !folder {
            gestures::active_merge_target(s, self.classic, self.size)
        } else {
            None
        };
        let preview_target = if active && gesture.is_some() {
            gestures::active_preview_target(s, self.classic, self.size, folder)
        } else {
            None
        };
        let ctx = GridRenderCtx {
            grid,
            viewport_origin,
            page_stride,
            page,
            capacity,
            swipe: if active { self.classic.swipe_offset } else { 0.0 },
            prefix: if folder { "folder" } else { "desktop" },
            active,
            gesture,
            merge_target,
            preview_target,
            show_edit: s.editing && s.query.text.trim().is_empty(),
            springs: GridSprings::for_motion(s.reduce_motion),
        };

        if scroll_mode {
            return self.grid_scroll(items, &ctx, folder);
        }

        let mut layer = el().absolute(0.0, 0.0).size(self.size.0, self.size.1);
        let first = page.saturating_sub(1) * capacity;
        let last = ((page + 2) * capacity).min(items.len());

        if let Some(slot) = ctx.preview_target {
            let (gx, gy) = grid.position(slot % capacity);
            let dx = (slot / capacity) as f32 - page as f32;
            let px = if s.vertical_pages {
                gx
            } else {
                gx + self.size.0 * dx + ctx.swipe
            };
            let py = if s.vertical_pages {
                gy + self.size.1 * dx + ctx.swipe
            } else {
                gy
            };
            layer = layer.child(
                drop_slot_guide(grid.cell(), s.dark)
                    .key(format!("classic-drop-guide-{}", ctx.prefix))
                    .absolute(px, py)
                    .frame_motion(ctx.springs.reorder)
                    .paint_order(-1),
            );
        }

        let dragged_idx = ctx.gesture.map(|g| g.index);
        for index in first..last {
            if let Some(entry) = items.get(index) {
                layer = self.append_paged_tile(layer, &ctx, entry, index);
            }
        }
        if let Some(di) = dragged_idx
            && !(first..last).contains(&di)
            && let Some(entry) = items.get(di)
        {
            layer = self.append_paged_tile(layer, &ctx, entry, di);
        }
        layer
    }

    fn folder(&self, members: &[String]) -> El {
        let (w, h) = self.size;
        let s = self.state;
        let c = self.classic;
        let fl = Grid::folder_layout(self.size, c, members.len(), s.search_bottom);
        let [tx, ty, tw, th] = fl.title_rect;
        let input = text_input(&c.title, TextStyle::new(22.0, 580.0))
            .key("classic-folder-name")
            .label(folder_name(s.locale))
            .absolute(tx, ty)
            .size(tw, th)
            .align(rune::Align::Center)
            .single_line()
            .color(fg_primary(s.dark))
            .on_edit(|s: &mut AppsLauncherState| {
                &mut s.classic.as_mut().expect("mounted folder").title
            })
            .on_submit(|s: &mut AppsLauncherState, _| {
                if let Some(c) = &mut s.classic {
                    c.commit_title();
                }
            });
        let items: Vec<_> = members.iter().cloned().map(Tile::App).collect();
        let panel = launchpad_glass(
            el().key("classic-folder-panel")
                .absolute(fl.panel_x, fl.panel_y)
                .size(fl.panel_w, fl.panel_h)
                .radius(34.0),
            s,
            self.scale,
            LaunchpadGlassRole::FolderPanel,
        );
        let max_scroll_y = fl.max_scroll_y(members.len());
        let mut content = el()
            .key("classic-folder-content")
            .absolute(0.0, 0.0)
            .size(w, h)
            .origin(0.5, 0.5)
            .live_offset(&c.folder_live_offset)
            .live_scale(&c.folder_live_scale)
            .live_opacity(&c.folder_live_opacity)
            .child(panel)
            .child(self.grid(&items, fl.grid, 0, Some(fl)))
            .child(input);
        if fl.total_rows > FOLDER_MAX_VISIBLE_ROWS && max_scroll_y > 0.5 {
            content = content.child(folder_scrollbar(
                fl,
                c.folder_scroll.y,
                max_scroll_y,
                s.dark,
            ));
        }
        let backdrop_veil = el()
            .key("classic-folder-blur-veil")
            .absolute(0.0, 0.0)
            .size(w, h)
            .fill(Color::BLACK.alpha(launchpad_folder_dim_alpha(s.dark)))
            .live_opacity(&c.folder_backdrop_live_opacity)
            .inert();
        el().absolute(0.0, 0.0)
            .size(w, h)
            .child(backdrop_veil)
            .child(content)
    }
}

/// Stable animation key for desktop & folder tiles (folders stay keyed across slot reorders).
pub(super) fn tile_key(entry: &Tile) -> String {
    match entry {
        Tile::App(id) => id.clone(),
        Tile::Folder { name, members } => {
            format!(
                "folder-{}",
                members.first().map_or(name.as_str(), String::as_str)
            )
        }
    }
}

pub(super) fn fullscreen(
    s: &AppsLauncherState,
    c: &ClassicState,
    cx: &mut Cx<AppsLauncherState>,
) -> El {
    let size = cx.window_size();
    let (w, h) = size;
    let searching = !s.query.text.trim().is_empty();
    let results: Vec<_>;
    let (catalog, tiles) = if searching {
        let visible = s.visible_apps();
        let filtered_map = visible.iter().map(|app| (app.id.as_str(), *app)).collect();
        results = visible
            .iter()
            .map(|app| Tile::App(app.id.clone()))
            .collect();
        (Catalog::Filtered(filtered_map), &results)
    } else {
        (Catalog::Indexed(s), &c.tiles)
    };
    let scene = Scene {
        state: s,
        classic: c,
        catalog,
        size,
        scale: cx.env().scale,
    };
    let page_spring = spring_for_motion(SPRING_LAUNCHPAD_PAGE, s.reduce_motion);

    let mut grid = scene.grid(tiles, Grid::desktop(size, c, s.search_bottom), c.page, None);
    if tiles.is_empty() && searching {
        grid = grid.center().child(
            text(s.locale.strings().apps_empty_search)
                .font(TextStyle::new(18.0, 500.0))
                .color(fg_primary(s.dark)),
        );
    }

    let surface = launchpad_surface(s.dark);
    let mut root = el()
        .key(format!("classic-root-{}", s.open_generation))
        .size(w, h)
        .clip_soft(0.0)
        .live_opacity(&s.enter_opacity)
        .focusable(true)
        .no_focus_ring()
        .on_mount(|state: &mut AppsLauncherState, tx| {
            if !state.open_anim.settled {
                tx.wake_after(Duration::ZERO);
            }
        })
        .on_key_preview(move |s: &mut AppsLauncherState, ev, tx| gestures::key(s, ev, size, tx))
        .on_wheel(move |s: &mut AppsLauncherState, e, tx| {
            gestures::wheel(s, e.dy, tx.clock(), size, tx)
        })
        .on_drag(move |s: &mut AppsLauncherState, d, tx| gestures::drag(s, d, size, tx))
        .on_secondary_press(move |s: &mut AppsLauncherState, pt, _| {
            gestures::secondary_press(s, [pt.x, pt.y], size);
        })
        .fill(if s.reduce_transparency {
            surface.alpha(1.0)
        } else {
            surface
        })
        .children((!s.reduce_transparency).then(|| {
            el().key("classic-gray-backdrop-mask")
                .absolute(0.0, 0.0)
                .size(w, h)
                .fill(launchpad_gray_mask(s.dark))
                .inert()
        }))
        .child(
            el().absolute(0.0, 0.0)
                .size(w, h)
                .radial_gradient(
                    [0.5, 0.5],
                    [w * 0.72, h * 0.72],
                    [
                        (0.16, Color::TRANSPARENT),
                        (1.0, launchpad_vignette_edge(s.dark)),
                    ],
                )
                .inert(),
        );

    let folder_presented = c.presented_folder();
    let mut desktop_layer = el()
        .key("classic-desktop-layer")
        .absolute(0.0, 0.0)
        .size(w, h)
        .origin(0.5, 0.5)
        .child(grid)
        .child(search_bar(s, w, h, scene.scale));
    if !s.scroll_mode {
        desktop_layer = desktop_layer.child(dots(
            c.page,
            tiles.len().div_ceil(c.capacity()),
            w,
            if s.search_bottom { 14.0 } else { h - 36.0 },
            s.dark,
            "desktop",
            page_spring,
        ));
    }

    let mut foreground = el()
        .key(format!("classic-fg-{}", s.open_generation))
        .absolute(0.0, 0.0)
        .size(w, h)
        .origin(0.5, 0.5)
        .live_scale(&s.enter_scale);

    if let Some((_, members, _progress)) = folder_presented {
        c.sync_folder_live(s.reduce_motion);
        desktop_layer = desktop_layer
            .live_scale(&c.grid_live_scale)
            .live_opacity(&c.grid_live_opacity)
            .inert();
        foreground = foreground
            .child(desktop_layer)
            .child(scene.folder(members));
    } else {
        foreground = foreground.child(desktop_layer);
    }

    root = root.child(foreground);
    if s.toolbar_menu_open {
        let (sx, sy, sw) = search_bar_rect(w, h, s.search_bottom);
        root = root.child(build_toolbar_dropdown_menu(
            s,
            [sx + sw, sy + 42.0],
            size,
            scene.scale,
        ));
    }
    if let Some(ref target_id) = s.context_menu_app_id {
        root = root.child(build_app_context_menu(
            s,
            target_id,
            s.context_menu_anchor_dip,
            size,
            scene.scale,
        ));
    }
    if let Some(modal) = build_rename_modal(s, size, scene.scale) {
        root = root.child(modal);
    }
    root.on_drop_files(|state: &mut AppsLauncherState, paths, _| {
        if !paths.is_empty()
            && let Some(cb) = &state.callbacks.on_drop_add_apps
        {
            cb(paths.to_vec());
        }
    })
}
