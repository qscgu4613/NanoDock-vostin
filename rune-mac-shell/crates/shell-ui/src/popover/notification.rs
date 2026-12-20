use std::collections::HashMap;
use std::sync::atomic::Ordering;

#[path = "notification_glass.rs"]
mod glass;
use glass::CARD_RADIUS;
pub(super) use glass::{card_surface, card_tint};

use macos_kit::{VirtualViewportSpec, compute_virtual_slice};
use rune::{
    Color, El, Pixels, ScrollFade, ScrollPos, ScrollSpec, Spring, SurfaceFit, TextStyle, Tx, col,
    el, icon, row, spacer, text,
};

use crate::colors::{
    cc_pill_press_energize_fill, fallback_monogram, fallback_tile_gradient, fg_primary,
    fg_secondary, popover_hover_fill, srgb_rgba,
};
use crate::i18n::{I18nStrings, UiLocale};
use crate::motion::{GLASS_PRESS_PILL_SCALE, ShellMotionProfile, glass_press_motion_pair};
use crate::tokens::{CC_GAP_DIP, CC_PAD_DIP, CONTROL_CENTER_WIDTH_DIP};

use super::icons::{
    CC_CHEVRON_DOWN_ICON, CC_CHEVRON_RIGHT_ICON, DND_MOON_ICON, NC_BELL_ICON, NC_DISMISS_X_ICON,
};
use super::model::{PopoverContent, PopoverState, RgbaImage};

/// Width (DIPs) of the Notification Center popover anchored beneath the MenuBar clock.
pub const NOTIFICATION_CENTER_WIDTH_DIP: f32 = CONTROL_CENTER_WIDTH_DIP;
/// Application group header row height (DIPs) (`[16×16 icon] App Name [Clear Group]`).
pub const NC_GROUP_HEADER_HEIGHT_DIP: f32 = 24.0;
/// Vertical gap (DIPs) between distinct application notification groups.
pub const NC_GROUP_GAP_DIP: f32 = 10.0;
/// Base height (DIPs) of a single notification card (time row + title + body).
pub const NC_CARD_HEIGHT_DIP: f32 = 72.0;
/// Extra height (DIPs) added when a notification card includes an attribution row (e.g. `通过 Microsoft Edge`).
pub const NC_CARD_ATTRIBUTION_EXTRA_DIP: f32 = 16.0;
/// Vertical gap (DIPs) between notification cards inside an expanded group.
pub const NC_CARD_GAP_DIP: f32 = 6.0;
/// Empty-state canvas height (DIPs) when no notifications are present.
pub const NC_EMPTY_HEIGHT_DIP: f32 = 132.0;
/// Footer action row height in DIP.
pub const NC_FOOTER_HEIGHT_DIP: f32 = 30.0;
/// Maximum height (DIPs) of the scrollable grouped notification list viewport.
pub const NC_MAX_LIST_HEIGHT_DIP: f32 = 460.0;
/// Legacy constant preserved for backwards compatibility.
pub const NC_MAX_VISIBLE_CARDS: usize = 5;

/// Pure-Rust notification card payload rendered inside [`PopoverContent::NotificationCenter`].
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct NotificationItemView {
    pub id: u32,
    pub group_key: String,
    pub app_name: String,
    pub attribution: String,
    pub title: String,
    pub body: String,
    pub relative_time: String,
    pub icon_key: String,
    pub icon: Option<RgbaImage>,
}

/// Live state for the MenuBar Clock Notification Center popover (`320 DIP` Liquid Glass panel)
/// with per-application grouped aggregation, inline icons, and click-to-activate support.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NotificationCenterState {
    pub glass_tinted: bool,
    pub frosted_cards: bool,
    pub widget_card_style: shell_widget_ir::WidgetCardStyle,
    pub items: Vec<NotificationItemView>,
    pub collapsed_groups: Vec<String>,
    pub do_not_disturb: bool,
    pub accessory_widgets: Vec<crate::widget_renderer::DesktopWidgetItemView>,
    pub aod_mode: bool,
    pub locale: UiLocale,
    pub clock: super::panels_status::PanelClock,
    pub weather: Option<super::panels_status::PanelWeather>,
}

/// Aggregated application group derived deterministically from [`NotificationCenterState::items`].
pub struct NotificationGroup<'a> {
    pub group_key: String,
    pub app_name: &'a str,
    pub icon_key: &'a str,
    pub items: Vec<&'a NotificationItemView>,
}

/// Groups notification items by canonical `group_key` (falling back to lowercased `app_name`),
/// preserving newest-application-first order.
pub fn group_notification_items(items: &[NotificationItemView]) -> Vec<NotificationGroup<'_>> {
    let mut index_by_key: HashMap<String, usize> = HashMap::new();
    let mut groups: Vec<NotificationGroup<'_>> = Vec::new();

    for item in items {
        let key = if !item.group_key.trim().is_empty() {
            item.group_key.trim().to_ascii_lowercase()
        } else if !item.app_name.trim().is_empty() {
            item.app_name.trim().to_ascii_lowercase()
        } else {
            "windows".to_string()
        };
        if let Some(&idx) = index_by_key.get(&key) {
            groups[idx].items.push(item);
        } else {
            let idx = groups.len();
            index_by_key.insert(key.clone(), idx);
            let app_name = if item.app_name.trim().is_empty() {
                "Windows"
            } else {
                item.app_name.as_str()
            };
            groups.push(NotificationGroup {
                group_key: key,
                app_name,
                icon_key: item.icon_key.as_str(),
                items: vec![item],
            });
        }
    }
    groups
}

fn notification_card_height_dip(item: &NotificationItemView) -> f32 {
    let mut h = NC_CARD_HEIGHT_DIP;
    if !item.attribution.trim().is_empty() {
        h += NC_CARD_ATTRIBUTION_EXTRA_DIP;
    }
    h
}

fn compute_list_height_from_groups(
    groups: &[NotificationGroup<'_>],
    collapsed_groups: &[String],
) -> (f32, f32, bool) {
    let mut total_h = 0.0_f32;
    for (g_idx, grp) in groups.iter().enumerate() {
        if g_idx > 0 {
            total_h += NC_GROUP_GAP_DIP;
        }
        total_h += NC_GROUP_HEADER_HEIGHT_DIP;
        if !collapsed_groups.contains(&grp.group_key) {
            total_h += 4.0;
            for (c_idx, item) in grp.items.iter().enumerate() {
                if c_idx > 0 {
                    total_h += NC_CARD_GAP_DIP;
                }
                total_h += notification_card_height_dip(item);
            }
        }
    }
    if total_h > NC_MAX_LIST_HEIGHT_DIP {
        (NC_MAX_LIST_HEIGHT_DIP, total_h, true)
    } else {
        (total_h, total_h, false)
    }
}

/// Computes `(viewport_height_dip, needs_scroll)` for [`NotificationCenterState`]'s grouped list.
pub fn compute_notification_center_list_height_dip(nc: &NotificationCenterState) -> (f32, bool) {
    if nc.items.is_empty() {
        return (NC_EMPTY_HEIGHT_DIP, false);
    }
    let groups = group_notification_items(&nc.items);
    let (list_h, _, needs_scroll) = compute_list_height_from_groups(&groups, &nc.collapsed_groups);
    (list_h, needs_scroll)
}

fn render_notification_icon_badge(
    icon_key: &str,
    app_name: &str,
    size_dip: f32,
    radius_dip: f32,
    icon_map: &HashMap<String, Pixels>,
    dark: bool,
) -> El {
    if !icon_key.is_empty()
        && let Some(px) = icon_map.get(icon_key)
    {
        return el()
            .size(size_dip, size_dip)
            .radius(radius_dip)
            .clip_rounded(radius_dip)
            .pixels_fit(px, SurfaceFit::Fit)
            .motion(Spring::NONE);
    }
    let monogram = fallback_monogram(app_name, icon_key);
    let (top, bot) = fallback_tile_gradient(app_name);
    el().size(size_dip, size_dip)
        .center()
        .radius(radius_dip)
        .continuous_corners()
        .gradient(top, bot)
        .border(
            1.0,
            if dark {
                Color::WHITE.alpha(0.16)
            } else {
                srgb_rgba(0, 0, 0, 0.12)
            },
        )
        .child(
            text(monogram)
                .font(TextStyle::new((size_dip * 0.56).max(9.0), 650.0))
                .color(Color::WHITE.alpha(0.95))
                .motion(Spring::NONE),
        )
}

struct NotificationPalette {
    primary: Color,
    secondary: Color,
    muted: Color,
    hover_bg: Color,
    pill_press: Color,
    card_bg: Color,
    card_hover_bg: Color,
    surface_style: crate::surface_material::GlobalSurfaceStyle,
    footer_style: crate::surface_material::GlobalSurfaceStyle,
    dark: bool,
    reduce_transparency: bool,
    reduce_motion: bool,
    press_down_anim: rune::Anim,
    press_up_anim: rune::Anim,
}

fn render_notification_empty_state(
    nc: &NotificationCenterState,
    strings: &I18nStrings,
    p: &NotificationPalette,
) -> El {
    let empty_icon = if nc.do_not_disturb {
        &DND_MOON_ICON
    } else {
        &NC_BELL_ICON
    };
    let empty_title = if nc.do_not_disturb {
        strings.nc_empty_dnd_title
    } else {
        strings.nc_empty_title
    };
    let empty = col()
        .key("nc-empty-state")
        .w_full()
        .h(NC_EMPTY_HEIGHT_DIP)
        .radius(CARD_RADIUS)
        .continuous_corners()
        .fill(p.card_bg)
        .center()
        .gap(8.0)
        .child(
            el().size(38.0, 38.0)
                .center()
                .radius(19.0)
                .fill(if p.dark {
                    Color::WHITE.alpha(0.08)
                } else {
                    srgb_rgba(0, 0, 0, 0.06)
                })
                .child(icon(empty_icon, 18.0).color(p.muted).motion(Spring::NONE)),
        )
        .child(
            text(empty_title)
                .font(TextStyle::new(13.0, 600.0))
                .color(p.primary)
                .motion(Spring::NONE),
        )
        .child(
            text(strings.nc_empty_hint)
                .font(TextStyle::new(11.0, 460.0))
                .color(p.muted)
                .motion(Spring::NONE),
        );
    card_surface(empty, p.surface_style, p.dark, p.reduce_transparency)
}

fn render_notification_group_header(
    g_idx: usize,
    grp: &NotificationGroup<'_>,
    group_key: &str,
    is_expanded: bool,
    notification_icons: &HashMap<String, Pixels>,
    strings: &I18nStrings,
    p: &NotificationPalette,
) -> El {
    let app_icon_el = render_notification_icon_badge(
        grp.icon_key,
        grp.app_name,
        16.0,
        4.0,
        notification_icons,
        p.dark,
    );

    let toggle_key = group_key.to_owned();
    let arrow = if is_expanded {
        &CC_CHEVRON_DOWN_ICON
    } else {
        &CC_CHEVRON_RIGHT_ICON
    };
    let title = row()
        .key(format!("nc-group-header-{g_idx}"))
        .role("button")
        .label(grp.app_name)
        .grow(1.0)
        .min_w(0.0)
        .h(NC_GROUP_HEADER_HEIGHT_DIP)
        .gap(7.0)
        .center_y()
        .hit()
        .on_press(move |state: &mut PopoverState| {
            if let PopoverContent::NotificationCenter(inner) = &mut state.content {
                if is_expanded {
                    inner.collapsed_groups.push(toggle_key.clone());
                } else {
                    inner.collapsed_groups.retain(|k| k != &toggle_key);
                }
            }
            if let Some(cb) = &state.callbacks.on_toggle_notification_group {
                cb(&toggle_key);
            }
        })
        .child(app_icon_el)
        .child(
            text(grp.app_name)
                .font(TextStyle::new(12.5, 620.0))
                .color(fg_primary(true))
                .truncate()
                .min_w(0.0)
                .motion(Spring::NONE),
        )
        .child(icon(arrow, 10.0).color(fg_secondary(true)));
    let grp_header = row()
        .w_full()
        .h(NC_GROUP_HEADER_HEIGHT_DIP)
        .px(6.0)
        .center_y()
        .child(title);

    let clear_group_key = group_key.to_string();
    grp_header.child(
        row()
            .key(format!("nc-group-dismiss-{g_idx}"))
            .role("button")
            .label(strings.nc_dismiss_group)
            .size(20.0, 20.0)
            .center()
            .radius(10.0)
            .fill(Color::TRANSPARENT)
            .hover(popover_hover_fill(true))
            .press(p.pill_press)
            .hit()
            .on_press(move |state: &mut PopoverState| {
                if let PopoverContent::NotificationCenter(inner) = &mut state.content {
                    inner.items.retain(|n| {
                        let k = if !n.group_key.trim().is_empty() {
                            n.group_key.trim().to_ascii_lowercase()
                        } else {
                            n.app_name.trim().to_ascii_lowercase()
                        };
                        k != clear_group_key
                    });
                    inner.collapsed_groups.retain(|k| k != &clear_group_key);
                }
                if let Some(cb) = &state.callbacks.on_dismiss_notification_group {
                    cb(&clear_group_key);
                }
            })
            .child(
                icon(&NC_DISMISS_X_ICON, 16.0)
                    .color(fg_secondary(true))
                    .motion(Spring::NONE),
            ),
    )
}

fn render_notification_card_top_row(
    g_idx: usize,
    c_idx: usize,
    notif_id: u32,
    relative_time: &str,
    strings: &I18nStrings,
    p: &NotificationPalette,
) -> El {
    let dismiss_btn = row()
        .key(format!("nc-dismiss-{g_idx}-{c_idx}"))
        .role("button")
        .label(strings.nc_dismiss)
        .size(20.0, 20.0)
        .center()
        .radius(10.0)
        .fill(Color::TRANSPARENT)
        .hover(p.hover_bg)
        .press(p.pill_press)
        .hit()
        .on_press(move |state: &mut PopoverState| {
            if let PopoverContent::NotificationCenter(inner) = &mut state.content {
                inner.items.retain(|n| n.id != notif_id);
            }
            if let Some(cb) = &state.callbacks.on_dismiss_notification {
                cb(notif_id);
            }
        })
        .child(
            icon(&NC_DISMISS_X_ICON, 16.0)
                .color(p.muted)
                .motion(Spring::NONE),
        );

    let time_label = if relative_time.is_empty() {
        strings.nc_just_now
    } else {
        relative_time
    };
    row()
        .w_full()
        .h(18.0)
        .gap(6.0)
        .center_y()
        .child(
            text(time_label)
                .font(TextStyle::new(10.5, 500.0).features("'tnum' 1"))
                .color(p.muted)
                .motion(Spring::NONE),
        )
        .child(spacer())
        .child(dismiss_btn)
}

fn render_notification_card(
    g_idx: usize,
    c_idx: usize,
    item: &NotificationItemView,
    app_name: &str,
    locale: UiLocale,
    notification_icons: &HashMap<String, Pixels>,
    p: &NotificationPalette,
) -> El {
    let strings = locale.strings();
    let notif_id = item.id;
    let card_h = notification_card_height_dip(item);
    let title_repeats_app = !item.title.trim().is_empty()
        && item.title.trim().eq_ignore_ascii_case(app_name.trim())
        && !item.body.trim().is_empty();
    let (title_text, body_text, promote_body_as_primary) = if title_repeats_app {
        (item.body.as_str(), "", true)
    } else if !item.title.is_empty() {
        (item.title.as_str(), item.body.as_str(), false)
    } else if !item.body.is_empty() {
        (item.body.as_str(), "", true)
    } else {
        (app_name, "", false)
    };

    // Sibling 1: Top metadata row (relative time + independent single-dismiss `×`).
    let top_row = render_notification_card_top_row(
        g_idx,
        c_idx,
        notif_id,
        item.relative_time.as_str(),
        strings,
        p,
    );

    // Sibling 2: Clickable notification body (triggers native app activation!).
    // If this notification carries a dedicated avatar/logo (`logo:...`), display it inline.
    let has_dedicated_logo =
        item.icon_key.starts_with("logo:") && notification_icons.contains_key(&item.icon_key);

    let primary_el = if promote_body_as_primary {
        text(title_text)
            .font(TextStyle::new(12.0, 520.0))
            .color(p.primary)
            .max_lines(2)
            .w_full()
            .motion(Spring::NONE)
    } else {
        text(title_text)
            .font(TextStyle::new(12.5, 620.0))
            .color(p.primary)
            .truncate()
            .w_full()
            .motion(Spring::NONE)
    };
    let mut text_stack = col().grow(1.0).min_w(0.0).gap(2.0).child(primary_el);
    if !body_text.is_empty() {
        text_stack = text_stack.child(
            text(body_text)
                .font(TextStyle::new(11.5, 460.0))
                .color(p.secondary)
                .truncate()
                .w_full()
                .motion(Spring::NONE),
        );
    }
    if !item.attribution.trim().is_empty() {
        text_stack = text_stack.child(
            text(item.attribution.as_str())
                .font(TextStyle::new(10.5, 480.0))
                .color(p.muted)
                .truncate()
                .w_full()
                .motion(Spring::NONE),
        );
    }

    let mut body_click_row = row()
        .key(format!("nc-card-open-{g_idx}-{c_idx}"))
        .role("button")
        .label(title_text)
        .w_full()
        .grow(1.0)
        .gap(8.0)
        .center_y()
        .radius(6.0)
        .hit()
        .on_press(move |state: &mut PopoverState| {
            if let Some(cb) = &state.callbacks.on_activate_notification {
                cb(notif_id);
            }
        });
    if has_dedicated_logo {
        body_click_row = body_click_row.child(render_notification_icon_badge(
            &item.icon_key,
            app_name,
            30.0,
            8.0,
            notification_icons,
            p.dark,
        ));
    }
    body_click_row = body_click_row.child(text_stack);

    let card = col()
        .key(format!("nc-card-{g_idx}-{c_idx}"))
        .w_full()
        .h(card_h)
        .px(10.0)
        .py(7.0)
        .gap(3.0)
        .radius(CARD_RADIUS)
        .continuous_corners()
        .fill(p.card_bg)
        .hover(p.card_hover_bg)
        .child(top_row)
        .child(body_click_row);

    card_surface(card, p.surface_style, p.dark, p.reduce_transparency)
}

enum NcFlatEntry<'a> {
    Header {
        g_idx: usize,
        is_expanded: bool,
    },
    Card {
        g_idx: usize,
        c_idx: usize,
        item: &'a NotificationItemView,
    },
}

struct NcFlatRow<'a> {
    entry: NcFlatEntry<'a>,
    top_gap: f32,
    height: f32,
    y_start: f32,
}

fn flatten_notification_rows<'a>(
    groups: &'a [NotificationGroup<'a>],
    collapsed_groups: &[String],
) -> Vec<NcFlatRow<'a>> {
    let mut out = Vec::new();
    let mut y = 0.0_f32;
    for (g_idx, grp) in groups.iter().enumerate() {
        let is_expanded = !collapsed_groups.contains(&grp.group_key);
        let top_gap = if g_idx > 0 { NC_GROUP_GAP_DIP } else { 0.0 };
        y += top_gap;
        out.push(NcFlatRow {
            entry: NcFlatEntry::Header { g_idx, is_expanded },
            top_gap,
            height: NC_GROUP_HEADER_HEIGHT_DIP,
            y_start: y,
        });
        y += NC_GROUP_HEADER_HEIGHT_DIP;
        if is_expanded {
            for (c_idx, item) in grp.items.iter().enumerate() {
                let gap = if c_idx == 0 { 4.0 } else { NC_CARD_GAP_DIP };
                y += gap;
                let h = notification_card_height_dip(item);
                out.push(NcFlatRow {
                    entry: NcFlatEntry::Card { g_idx, c_idx, item },
                    top_gap: gap,
                    height: h,
                    y_start: y,
                });
                y += h;
            }
        }
    }
    out
}

fn compute_nc_virtual_range(rows: &[NcFlatRow<'_>], total_h: f32, scroll_y: f32, list_h: f32) -> (usize, usize) {
    if rows.is_empty() {
        return (0, 0);
    }
    let avg_stride = (total_h / rows.len() as f32).max(NC_GROUP_HEADER_HEIGHT_DIP);
    let base = compute_virtual_slice(VirtualViewportSpec::new(
        rows.len(),
        avg_stride,
        scroll_y,
        list_h,
    ));
    let vis_top = (scroll_y - 160.0).max(0.0);
    let vis_bot = scroll_y + list_h + 160.0;
    let mut start = base.start.min(rows.len() - 1);
    while start > 0 && rows[start].y_start > vis_top {
        start -= 1;
    }
    let mut end = base.end.min(rows.len());
    while end < rows.len() && rows[end].y_start <= vis_bot {
        end += 1;
    }
    (start, end.max(start + 1).min(rows.len()))
}

fn render_notification_list_section(
    s: &PopoverState,
    nc: &NotificationCenterState,
    notification_icons: &HashMap<String, Pixels>,
    strings: &I18nStrings,
    p: &NotificationPalette,
) -> El {
    if nc.items.is_empty() {
        return render_notification_empty_state(nc, strings, p);
    }

    let groups = group_notification_items(&nc.items);
    let (list_h, total_h, needs_scroll) =
        compute_list_height_from_groups(&groups, &nc.collapsed_groups);

    if needs_scroll {
        let flat = flatten_notification_rows(&groups, &nc.collapsed_groups);
        let scroll_y = f32::from_bits(s.nc_scroll_y_bits.load(Ordering::Relaxed)).max(0.0);
        let (start, end) = compute_nc_virtual_range(&flat, total_h, scroll_y, list_h);
        let top_spacer = flat.get(start).map_or(0.0, |r| r.y_start);
        let bottom_y = flat
            .get(end.saturating_sub(1))
            .map_or(total_h, |r| r.y_start + r.height);
        let bottom_spacer = (total_h - bottom_y).max(0.0);

        let mut groups_col = col().key("nc-groups-col").w_full();
        if top_spacer > 0.0 {
            groups_col = groups_col.child(
                el().key("nc-vtop")
                    .w_full()
                    .h(top_spacer)
                    .a11y_hidden(),
            );
        }
        for (i, row_item) in flat[start..end].iter().enumerate() {
            let mut node = match row_item.entry {
                NcFlatEntry::Header { g_idx, is_expanded } => {
                    let grp = &groups[g_idx];
                    render_notification_group_header(
                        g_idx,
                        grp,
                        grp.group_key.as_str(),
                        is_expanded,
                        notification_icons,
                        strings,
                        p,
                    )
                }
                NcFlatEntry::Card { g_idx, c_idx, item } => render_notification_card(
                    g_idx,
                    c_idx,
                    item,
                    groups[g_idx].app_name,
                    nc.locale,
                    notification_icons,
                    p,
                ),
            };
            if i > 0 && row_item.top_gap > 0.0 {
                node = node.mt(row_item.top_gap);
            }
            groups_col = groups_col.child(node);
        }
        if bottom_spacer > 0.0 {
            groups_col = groups_col.child(
                el().key("nc-vbot")
                    .w_full()
                    .h(bottom_spacer)
                    .a11y_hidden(),
            );
        }

        let scroll_bits_write = s.nc_scroll_y_bits.clone();
        return col()
            .key("nc-scroll-viewport")
            .w_full()
            .h(list_h)
            .radius(10.0)
            .clip_rounded(10.0)
            .scroll(ScrollSpec::default())
            .scroll_fade(ScrollFade::feather(18.0))
            .on_scroll_offset(move |pos: ScrollPos| {
                scroll_bits_write.store(pos.offset[1].max(0.0).to_bits(), Ordering::Relaxed);
            })
            .child(groups_col.on_layout_tx(
                move |st: &mut PopoverState, _rect, tx: &mut Tx| {
                    let cur_y =
                        f32::from_bits(st.nc_scroll_y_bits.load(Ordering::Relaxed)).max(0.0);
                    let changed = if let PopoverContent::NotificationCenter(inner) = &st.content {
                        let grps = group_notification_items(&inner.items);
                        let (lh, th, _) =
                            compute_list_height_from_groups(&grps, &inner.collapsed_groups);
                        let rows = flatten_notification_rows(&grps, &inner.collapsed_groups);
                        let next_range = compute_nc_virtual_range(&rows, th, cur_y, lh);
                        if next_range != st.nc_visible_range {
                            st.nc_visible_range = next_range;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if !changed {
                        tx.live_only();
                    }
                },
            ));
    }

    let mut groups_col = col().key("nc-groups-col").w_full().gap(NC_GROUP_GAP_DIP);

    for (g_idx, grp) in groups.iter().enumerate() {
        let group_key = grp.group_key.as_str();
        let is_expanded = !nc.collapsed_groups.contains(&grp.group_key);

        let grp_header = render_notification_group_header(
            g_idx,
            grp,
            group_key,
            is_expanded,
            notification_icons,
            strings,
            p,
        );

        let mut group_block = col()
            .key(format!("nc-group-{g_idx}"))
            .w_full()
            .gap(4.0)
            .child(grp_header);
        if is_expanded {
            let mut cards_col = col().w_full().gap(NC_CARD_GAP_DIP);
            for (c_idx, item) in grp.items.iter().enumerate() {
                cards_col = cards_col.child(render_notification_card(
                    g_idx,
                    c_idx,
                    item,
                    grp.app_name,
                    nc.locale,
                    notification_icons,
                    p,
                ));
            }
            group_block = group_block.child(cards_col);
        }
        groups_col = groups_col.child(group_block);
    }

    col()
        .key("nc-list-viewport")
        .w_full()
        .h(list_h)
        .child(groups_col)
}

pub(super) fn edit_widgets(state: &mut PopoverState) {
    if let Some(cb) = &state.callbacks.on_edit_widgets {
        cb();
    }
}

fn render_notification_footer(
    nc: &NotificationCenterState,
    p: &NotificationPalette,
    reduce_transparency: bool,
) -> El {
    let edit = crate::settings_window::Label::WidgetGallery.text(nc.locale);
    let clear = nc.locale.strings().nc_clear_all;
    let button = |key: &'static str| {
        let base = row()
            .key(key)
            .h(NC_FOOTER_HEIGHT_DIP)
            .center()
            .radius(NC_FOOTER_HEIGHT_DIP / 2.0)
            .continuous_corners()
            .fill(card_tint(p.footer_style, p.dark, reduce_transparency))
            .hover(p.hover_bg)
            .press(p.pill_press)
            .press_scale(if p.reduce_motion {
                1.0
            } else {
                GLASS_PRESS_PILL_SCALE
            })
            .press_motion(p.press_down_anim, p.press_up_anim)
            .hit();
        card_surface(base, p.footer_style, p.dark, reduce_transparency)
    };
    let edit_button = button("nc-edit-widgets")
        .role("button")
        .label(edit)
        .px(14.0)
        .on_press(edit_widgets)
        .child(
            text(edit)
                .font(TextStyle::new(12.0, 560.0))
                .color(p.primary),
        );
    let mut footer = row()
        .key("nc-footer")
        .w_full()
        .h(NC_FOOTER_HEIGHT_DIP)
        .center_y();
    // Reserve equal space opposite the clear button so editing stays centered.
    if !nc.items.is_empty() {
        footer = footer.child(el().w(NC_FOOTER_HEIGHT_DIP));
    }
    footer = footer.child(spacer()).child(edit_button).child(spacer());
    if !nc.items.is_empty() {
        let clear_button = button("nc-clear-all")
            .role("button")
            .label(clear)
            .w(NC_FOOTER_HEIGHT_DIP)
            .help(clear)
            .on_press(|state: &mut PopoverState| {
                if let PopoverContent::NotificationCenter(inner) = &mut state.content {
                    inner.items.clear();
                    inner.collapsed_groups.clear();
                }
                if let Some(cb) = &state.callbacks.on_clear_all_notifications {
                    cb();
                }
            })
            .child(icon(&NC_DISMISS_X_ICON, 22.0).color(p.primary));
        footer = footer.child(clear_button);
    }
    footer
}

#[allow(clippy::too_many_arguments)]
pub(super) fn notification_center_body(
    s: &PopoverState,
    nc: &NotificationCenterState,
    notification_icons: &HashMap<String, Pixels>,
    dark: bool,
    global_style: crate::surface_material::GlobalSurfaceStyle,
    reduce_transparency: bool,
    motion_profile: ShellMotionProfile,
    on_widget_node_action: Option<crate::widget_renderer::WidgetNodeActionCallback>,
) -> El {
    let strings = nc.locale.strings();
    let reduce_motion = motion_profile.reduce_motion;
    let (press_down_anim, press_up_anim) = glass_press_motion_pair(motion_profile);
    let footer_style = global_style.with_tinted(nc.glass_tinted);
    let surface_style = footer_style.frosted_or(nc.frosted_cards);
    let card_bg = card_tint(surface_style, dark, reduce_transparency);
    let (primary, secondary, muted) = super::floating_panels::mist_panel_ink(dark);
    let p = NotificationPalette {
        primary,
        secondary,
        muted,
        hover_bg: popover_hover_fill(dark),
        pill_press: cc_pill_press_energize_fill(dark, reduce_transparency),
        card_bg,
        card_hover_bg: if reduce_transparency {
            card_bg
        } else if surface_style.is_liquid_glass() {
            popover_hover_fill(dark)
        } else {
            card_bg.alpha(0.87)
        },
        surface_style,
        footer_style,
        dark,
        reduce_transparency,
        reduce_motion,
        press_down_anim,
        press_up_anim,
    };

    let list_section = render_notification_list_section(s, nc, notification_icons, strings, &p);
    let footer = render_notification_footer(nc, &p, reduce_transparency);

    let mut root = col()
        .key("popover-notification-center")
        .w_full()
        .h_full()
        .padding(CC_PAD_DIP)
        .gap(0.0);
    if !nc.accessory_widgets.is_empty() {
        root = root
            .child(super::notification_widgets::render_nc_accessory_strip(
                nc,
                dark,
                surface_style,
                reduce_transparency,
                on_widget_node_action,
            ))
            .child(el().h(CC_GAP_DIP));
    }
    root.child(list_section)
        .child(el().h(CC_GAP_DIP))
        .child(footer)
        .grayscale(if nc.aod_mode { 1.0 } else { 0.0 })
}
