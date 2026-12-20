//! Nano Start Menu 3-mode application views (`Grid` / `Category Grouped` / `A–Z List`) and
//! compact header view-mode switcher.

use std::time::Duration;

use rune::{Anim, Color, El, ScrollFade, ScrollSpec, TextStyle, Tx, col, el, row, text};

use crate::apps_launcher_classic::{LaunchpadGlassRole, launchpad_glass};
use crate::colors::{accent_blue, accent_blue_for, launchpad_folder_dim_alpha};
use crate::tokens::{APPS_LAUNCHER_HEIGHT_DIP, APPS_LAUNCHER_PADDING_DIP, APPS_LAUNCHER_WIDTH_DIP};

use super::model::{AppsLauncherCategory, AppsLauncherItem, StartMenuViewMode};
use super::sections::{LauncherThemeCtx, launcher_tile_icon};
use super::state::AppsLauncherState;

const START_GROUPED_SCROLL_KEY: &str = "start-menu-grouped-scroll";
const START_LIST_SCROLL_KEY: &str = "start-menu-list-scroll";

const GROUPED_CATEGORY_ORDER: [AppsLauncherCategory; 7] = [
    AppsLauncherCategory::Productivity,
    AppsLauncherCategory::Developer,
    AppsLauncherCategory::Social,
    AppsLauncherCategory::Media,
    AppsLauncherCategory::Games,
    AppsLauncherCategory::Utilities,
    AppsLauncherCategory::System,
];

impl AppsLauncherState {
    /// Switches Nano Start Menu browsing layout (`Grid`, `Grouped`, `List`) and notifies host.
    pub fn set_view_mode(&mut self, mode: StartMenuViewMode) {
        self.view_mode = mode;
        self.reset_group_folder_immediate();
        self.context_menu_app_id = None;
        self.reset_scroll_tracking();
        if let Some(cb) = &self.callbacks.on_view_mode_change {
            cb(mode);
        }
    }
}

/// Compact 3-segment switcher (`Grid` / `Category` / `List`) embedded in the Start Menu header.
pub(super) fn build_view_mode_switcher(s: &AppsLauncherState, ctx: &LauncherThemeCtx) -> El {
    let pill_bg = if ctx.dark {
        Color::WHITE.alpha(0.07)
    } else {
        Color::BLACK.alpha(0.055)
    };
    let active_bg = if ctx.dark {
        Color::WHITE.alpha(0.18)
    } else {
        Color::WHITE.alpha(0.88)
    };
    let mut bar = row()
        .key("start-menu-view-switcher")
        .h(22.0)
        .padding(2.0)
        .gap(2.0)
        .center_y()
        .radius(7.0)
        .continuous_corners()
        .fill(pill_bg)
        .border(1.0, ctx.card_border)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT);

    for mode in StartMenuViewMode::ALL {
        let active = s.view_mode == mode;
        let label = mode.label(s.locale);
        let btn = row()
            .key(format!("start-view-mode-{}", mode.key_suffix()))
            .role("tab")
            .label(label)
            .h(18.0)
            .px(7.0)
            .center()
            .radius(5.0)
            .fill(if active { active_bg } else { Color::TRANSPARENT })
            .hover(if active {
                Color::TRANSPARENT
            } else {
                ctx.hover_bg
            })
            .hit()
            .on_press(move |state: &mut AppsLauncherState, tx: &mut Tx| {
                state.set_view_mode(mode);
                tx.scroll_to_instant(START_GROUPED_SCROLL_KEY, 0.0, 0.0);
                tx.scroll_to_instant(START_LIST_SCROLL_KEY, 0.0, 0.0);
            })
            .child(
                text(label)
                    .font(TextStyle::new(10.5, if active { 640.0 } else { 500.0 }))
                    .color(if active { ctx.primary } else { ctx.muted }),
            );
        bar = bar.child(btn);
    }
    bar
}

const GROUPED_FOLDER_COLS: usize = 4;
const GROUPED_TILE_W: f32 = 148.0;
const GROUPED_TILE_H: f32 = 114.0;
const GROUPED_TILE_GAP: f32 = 12.0;
const GROUPED_FOLDER_ICON_BOX: f32 = 76.0;

fn launchpad_style_folder_preview(
    s: &AppsLauncherState,
    apps: &[&AppsLauncherItem],
    size: f32,
    scale: f32,
) -> El {
    let side = size * 0.90;
    let cell = side * 0.285;
    let inset = (side - 3.0 * cell) * 0.5;
    let mut preview = launchpad_glass(
        el().size(side, side).radius(side * 0.22),
        s,
        scale,
        LaunchpadGlassRole::FolderTile,
    );
    for (i, app) in apps.iter().take(9).enumerate() {
        let x = inset + (i % 3) as f32 * cell;
        let y = inset + (i / 3) as f32 * cell;
        preview = preview.child(app.classic_icon(cell, "start-fold-mini", s.icon_tiles).absolute(x, y));
    }
    el().size(size, size).center().child(preview)
}

fn build_launchpad_category_folder_tile(
    s: &AppsLauncherState,
    cat: AppsLauncherCategory,
    apps: &[&AppsLauncherItem],
    slot_idx: usize,
    ctx: &LauncherThemeCtx,
) -> El {
    let cat_label = cat.label(s.locale);
    let col_idx = slot_idx % GROUPED_FOLDER_COLS;
    let row_idx = slot_idx / GROUPED_FOLDER_COLS;
    let grid_w = GROUPED_FOLDER_COLS as f32 * GROUPED_TILE_W
        + (GROUPED_FOLDER_COLS - 1) as f32 * GROUPED_TILE_GAP;
    let left_margin = ((APPS_LAUNCHER_WIDTH_DIP - APPS_LAUNCHER_PADDING_DIP * 2.0) - grid_w) * 0.5;
    let tile_cx = APPS_LAUNCHER_PADDING_DIP
        + left_margin.max(0.0)
        + col_idx as f32 * (GROUPED_TILE_W + GROUPED_TILE_GAP)
        + GROUPED_TILE_W * 0.5;
    let tile_cy = 128.0 + row_idx as f32 * (GROUPED_TILE_H + GROUPED_TILE_GAP) + GROUPED_TILE_H * 0.5;
    let origin_offset = [
        tile_cx - APPS_LAUNCHER_WIDTH_DIP * 0.5,
        tile_cy - APPS_LAUNCHER_HEIGHT_DIP * 0.5,
    ];

    col()
        .key(format!("start-cat-folder-{}", cat.as_str()))
        .role("button")
        .label(cat_label)
        .size(GROUPED_TILE_W, GROUPED_TILE_H)
        .py(6.0)
        .gap(6.0)
        .center()
        .radius(14.0)
        .continuous_corners()
        .hover(ctx.hover_bg)
        .hit()
        .on_press(move |state: &mut AppsLauncherState, tx: &mut Tx| {
            state.open_category_group(cat, origin_offset);
            tx.wake_after(Duration::ZERO);
        })
        .child(launchpad_style_folder_preview(
            s,
            apps,
            GROUPED_FOLDER_ICON_BOX,
            ctx.scale,
        ))
        .child(
            text(cat_label)
                .truncate()
                .max_w(GROUPED_TILE_W - 12.0)
                .font(TextStyle::new(12.0, 560.0))
                .color(ctx.primary),
        )
}

/// Renders the Launchpad-identical Category Folder grid inside Nano Start Menu.
pub(super) fn build_grouped_category_view(s: &AppsLauncherState, ctx: &LauncherThemeCtx) -> El {
    let mut groups: Vec<(AppsLauncherCategory, Vec<&AppsLauncherItem>)> = Vec::new();
    for cat in GROUPED_CATEGORY_ORDER {
        let mut bucket: Vec<&AppsLauncherItem> = s
            .all_apps
            .iter()
            .filter(|a| a.category == cat)
            .collect();
        if !bucket.is_empty() {
            bucket.sort_by(|a, b| {
                b.is_pinned
                    .cmp(&a.is_pinned)
                    .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
            });
            groups.push((cat, bucket));
        }
    }

    let mut content = col()
        .w_full()
        .gap(GROUPED_TILE_GAP)
        .pt(6.0)
        .pb(10.0)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT);
    for (r_idx, chunk) in groups.chunks(GROUPED_FOLDER_COLS).enumerate() {
        let mut r = row().w_full().gap(GROUPED_TILE_GAP);
        for (c_idx, (cat, apps)) in chunk.iter().enumerate() {
            let slot_idx = r_idx * GROUPED_FOLDER_COLS + c_idx;
            r = r.child(build_launchpad_category_folder_tile(
                s,
                *cat,
                apps,
                slot_idx,
                ctx,
            ));
        }
        content = content.child(r);
    }

    el().key(START_GROUPED_SCROLL_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .origin(0.5, 0.5)
        .live_opacity(&s.group_grid_live_opacity)
        .live_scale(&s.group_grid_live_scale)
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::feather(14.0))
        .child(content)
}

fn build_grouped_folder_grid(
    cat_apps: &[&AppsLauncherItem],
    cols: usize,
    tile_w: f32,
    tile_h: f32,
    gap: f32,
    anchor_origin: [f32; 2],
    ctx: &LauncherThemeCtx,
) -> El {
    let mut rows_col = col()
        .w_full()
        .gap(gap)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT);
    for (r_idx, chunk) in cat_apps.chunks(cols).enumerate() {
        let mut r = row().key(format!("start-gfold-row-{r_idx}")).w_full().gap(gap);
        for item in chunk {
            let app_id = item.id.clone();
            let app_id_sec = item.id.clone();
            let tile = col()
                .key(format!("start-gfold-tile-{}", item.id))
                .role("button")
                .label(item.title.clone())
                .size(tile_w, tile_h)
                .px(6.0)
                .py(7.0)
                .gap(6.0)
                .center()
                .radius(12.0)
                .continuous_corners()
                .hover(ctx.hover_bg)
                .hit()
                .on_press(move |state: &mut AppsLauncherState| {
                    state.dismiss_tile_context_menu();
                    if let Some(cb) = &state.callbacks.on_launch_app {
                        cb(&app_id);
                    }
                })
                .on_secondary_press_local(move |state: &mut AppsLauncherState, pt, _| {
                    state.open_tile_context_menu(
                        app_id_sec.clone(),
                        anchor_origin[0] + pt.x,
                        anchor_origin[1] + pt.y,
                    );
                })
                .child(launcher_tile_icon(item, 48.0, "start-gfold", ctx.icon_tiles))
                .child(
                    text(item.title.as_str())
                        .truncate()
                        .max_w(tile_w - 12.0)
                        .font(TextStyle::new(11.5, 520.0))
                        .color(ctx.primary),
                );
            r = r.child(tile);
        }
        rows_col = rows_col.child(r);
    }
    rows_col
}

/// Renders the Launchpad-style zooming expanded folder overlay confined within the Nano Start Menu
/// card bounds (identical `FolderPanel` liquid glass, backdrop dim veil, and spring zoom physics).
pub(super) fn build_grouped_folder_overlay(
    s: &AppsLauncherState,
    ctx: &LauncherThemeCtx,
) -> Option<El> {
    if s.view_mode != StartMenuViewMode::Grouped || s.is_start_search_active() {
        return None;
    }
    let cat = s.expanded_category_group.or(s.closing_category_group)?;
    let is_interactive = s.expanded_category_group.is_some();

    let mut cat_apps: Vec<&AppsLauncherItem> = s
        .all_apps
        .iter()
        .filter(|a| a.category == cat)
        .collect();
    cat_apps.sort_by(|a, b| {
        b.is_pinned
            .cmp(&a.is_pinned)
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    const COLS: usize = 4;
    const TILE_W: f32 = 116.0;
    const TILE_H: f32 = 96.0;
    const GAP: f32 = 10.0;
    const PAD: f32 = 20.0;
    let panel_w = (COLS as f32 * TILE_W + (COLS - 1) as f32 * GAP + PAD * 2.0)
        .min(APPS_LAUNCHER_WIDTH_DIP - 44.0);
    let visible_rows = cat_apps.len().div_ceil(COLS).clamp(1, 3);
    let panel_h = (56.0
        + visible_rows as f32 * TILE_H
        + (visible_rows.saturating_sub(1)) as f32 * GAP
        + PAD * 2.0)
        .clamp(220.0, APPS_LAUNCHER_HEIGHT_DIP - 88.0);
    let px = (APPS_LAUNCHER_WIDTH_DIP - panel_w) * 0.5;
    let py = (APPS_LAUNCHER_HEIGHT_DIP - panel_h) * 0.5;

    let rows_col = build_grouped_folder_grid(
        &cat_apps,
        COLS,
        TILE_W,
        TILE_H,
        GAP,
        [px + PAD, py + 64.0],
        ctx,
    );

    let panel_body = launchpad_glass(
        col()
            .key("start-group-folder-panel")
            .absolute(px, py)
            .size(panel_w, panel_h)
            .padding(PAD)
            .gap(12.0)
            .radius(28.0),
        s,
        ctx.scale,
        LaunchpadGlassRole::FolderPanel,
    )
    .hit()
    .on_press(|_: &mut AppsLauncherState| {})
    .child(
        row().w_full().center().child(
            text(cat.label(s.locale))
                .font(TextStyle::new(20.0, 600.0))
                .color(ctx.primary),
        ),
    )
    .child(
        el().key("start-group-folder-scroll")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .clip_rounded(12.0)
            .scroll(ScrollSpec::default())
            .scroll_fade(ScrollFade::feather(12.0))
            .child(rows_col),
    );

    let mut content = el()
        .key("start-group-folder-content")
        .absolute(0.0, 0.0)
        .size(APPS_LAUNCHER_WIDTH_DIP, APPS_LAUNCHER_HEIGHT_DIP)
        .origin(0.5, 0.5)
        .live_offset(&s.group_folder_live_offset)
        .live_scale(&s.group_folder_live_scale)
        .live_opacity(&s.group_folder_live_opacity)
        .child(panel_body);
    if !is_interactive {
        content = content.inert();
    }

    let mut backdrop_veil = el()
        .key("start-group-folder-veil")
        .absolute(0.0, 0.0)
        .size(APPS_LAUNCHER_WIDTH_DIP, APPS_LAUNCHER_HEIGHT_DIP)
        .fill(Color::BLACK.alpha(launchpad_folder_dim_alpha(ctx.dark)))
        .live_opacity(&s.group_folder_backdrop_live_opacity);
    if is_interactive {
        backdrop_veil = backdrop_veil
            .hit()
            .on_press(|state: &mut AppsLauncherState, tx: &mut Tx| {
                state.close_category_group();
                tx.wake_after(Duration::ZERO);
            });
    } else {
        backdrop_veil = backdrop_veil.inert();
    }

    Some(
        el().key("start-group-folder-overlay")
            .absolute(0.0, 0.0)
            .size(APPS_LAUNCHER_WIDTH_DIP, APPS_LAUNCHER_HEIGHT_DIP)
            .child(backdrop_veil)
            .child(content),
    )
}

fn bucket_letter_for_title(title: &str) -> char {
    let trimmed = title.trim();
    let Some(ch) = trimmed.chars().next() else {
        return '#';
    };
    if ch.is_ascii_alphabetic() {
        ch.to_ascii_uppercase()
    } else if ch.is_ascii_digit() {
        '#'
    } else {
        // CJK / non-ASCII titles grouped cleanly under a dedicated bucket after Z.
        '中'
    }
}

/// Renders the A–Z / alphabetical single-column List view for Nano Start Menu.
pub(super) fn build_list_view(s: &AppsLauncherState, ctx: &LauncherThemeCtx) -> El {
    let visible = s.visible_apps();
    let mut sorted: Vec<&AppsLauncherItem> = visible;
    sorted.sort_by(|a, b| {
        let ba = bucket_letter_for_title(&a.title);
        let bb = bucket_letter_for_title(&b.title);
        let key_ord = |c: char| -> (u8, char) {
            if c.is_ascii_alphabetic() {
                (0, c)
            } else if c == '中' {
                (1, c)
            } else {
                (2, c)
            }
        };
        key_ord(ba)
            .cmp(&key_ord(bb))
            .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
    });

    // Build section letter jump bar + grouped rows.
    let mut buckets: Vec<(char, Vec<&AppsLauncherItem>)> = Vec::new();
    for item in sorted {
        let b = bucket_letter_for_title(&item.title);
        if buckets.last().is_some_and(|(last, _)| *last == b) {
            buckets.last_mut().unwrap().1.push(item);
        } else {
            buckets.push((b, vec![item]));
        }
    }

    let mut jump_bar = row()
        .key("start-list-jump-bar")
        .w_full()
        .h(22.0)
        .gap(2.0)
        .center_y()
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT);
    for &(letter, _) in &buckets {
        let target_key = format!("start-list-sec-{letter}");
        let pill = row()
            .key(format!("start-list-jump-{letter}"))
            .role("button")
            .h(20.0)
            .px(5.0)
            .center()
            .radius(5.0)
            .hover(ctx.hover_bg)
            .hit()
            .on_press(move |_state: &mut AppsLauncherState, tx: &mut Tx| {
                tx.scroll_into_view_in(START_LIST_SCROLL_KEY, target_key.clone());
            })
            .child(
                text(letter.to_string())
                    .font(TextStyle::new(10.5, 620.0))
                    .color(accent_blue_for(ctx.dark)),
            );
        jump_bar = jump_bar.child(pill);
    }

    let mut list_col = col()
        .w_full()
        .gap(2.0)
        .pb(6.0)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT);
    for (letter, items) in buckets {
        let heading = if letter == '中' {
            match s.locale {
                crate::UiLocale::EnUs => "CJK / Other".to_owned(),
                _ => "中文应用".to_owned(),
            }
        } else {
            letter.to_string()
        };
        list_col = list_col.child(
            row()
                .key(format!("start-list-sec-{letter}"))
                .w_full()
                .h(22.0)
                .px(6.0)
                .center_y()
                .child(
                    text(heading)
                        .font(TextStyle::new(11.0, 700.0))
                        .color(accent_blue().alpha(0.9)),
                ),
        );
        for item in items {
            let app_id = item.id.clone();
            let app_id_sec = item.id.clone();
            let cat_tag = item.category.label(s.locale);
            let row_el = row()
                .key(format!("start-list-row-{}", item.id))
                .role("button")
                .label(item.title.clone())
                .w_full()
                .h(36.0)
                .px(8.0)
                .gap(10.0)
                .center_y()
                .radius(8.0)
                .continuous_corners()
                .hover(ctx.hover_bg)
                .hit()
                .on_press(move |state: &mut AppsLauncherState| {
                    state.dismiss_tile_context_menu();
                    if let Some(cb) = &state.callbacks.on_launch_app {
                        cb(&app_id);
                    }
                })
                .on_secondary_press(move |state: &mut AppsLauncherState, pt, _| {
                    state.open_tile_context_menu(
                        app_id_sec.clone(),
                        pt.x + APPS_LAUNCHER_PADDING_DIP,
                        pt.y,
                    );
                })
                .child(launcher_tile_icon(item, 24.0, "start-list", ctx.icon_tiles))
                .child(
                    text(item.title.as_str())
                        .truncate()
                        .grow(1.0)
                        .min_w(0.0)
                        .font(TextStyle::new(12.5, 520.0))
                        .color(ctx.primary),
                )
                .child(
                    text(cat_tag)
                        .font(TextStyle::new(10.5, 480.0))
                        .color(ctx.muted),
                );
            list_col = list_col.child(row_el);
        }
    }

    col()
        .key("start-menu-list-viewport")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(4.0)
        .child(jump_bar)
        .child(
            el().key(START_LIST_SCROLL_KEY)
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .scroll_fade(ScrollFade::feather(14.0))
                .child(list_col),
        )
}
