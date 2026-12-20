//! Top-bar menus: a tall glass card with a row of tiles above large rounded rows.
use rune::{El, Icon, Spring, Tx, col, el, row, spacer, text};

use super::layout::MenuMetrics;
use super::menu::{attach_menu_action_handlers, attach_submenu_handlers};
use super::model::{MenuConfirmFlashPhase, MenuTile, PopoverMenuItem, PopoverState};
use crate::glass::{self, font, glyph, hue, ink, label};

pub(super) const TILE_H: f32 = 84.0;
pub(super) const TILE_GAP: f32 = 8.0;
/// Hover index of the first tile, kept clear of the row indices.
pub(super) const TILE_INDEX: usize = 1000;

fn tile_icon(id: &str) -> &'static Icon {
    match id {
        "apple:lock" => &glass::LOCK,
        "apple:restart" => &glass::RESTART,
        "apple:shutdown" => &glass::POWER,
        "win:tile_left" => &glass::TILE_LEFT,
        "win:center_75" => &glass::TILE_CENTER,
        "win:tile_right" => &glass::TILE_RIGHT,
        "ws:spotlight" => &glass::SEARCH,
        "ws:desktop_icons" => &glass::DESKTOP_ICONS,
        "ws:autohide" => &glass::HIDE_DOCK,
        _ => &glass::GRID,
    }
}

fn flashing(flash: Option<(&str, MenuConfirmFlashPhase)>, id: &str) -> bool {
    matches!(flash, Some((f, MenuConfirmFlashPhase::On | MenuConfirmFlashPhase::FadeOut)) if f == id)
}

fn tiles(tiles: &[MenuTile], flash: Option<(&str, MenuConfirmFlashPhase)>, hovered: Option<usize>) -> El {
    let mut line = row().key("menu-tiles").w_full().h(TILE_H).gap(TILE_GAP);
    for (index, tile) in tiles.iter().enumerate() {
        let slot = TILE_INDEX + index;
        let lit = flashing(flash, &tile.id) || (flash.is_none() && hovered == Some(slot));
        let (fill, fg) = match (tile.active, lit) {
            (true, _) => (ink(0.94), crate::colors::srgb_rgba(24, 28, 40, 1.0)),
            (false, true) => (ink(0.26), ink(1.0)),
            (false, false) => (ink(0.13), ink(1.0)),
        };
        let mut card = col()
            .key(format!("popover-item-{}", tile.id))
            .role("menuitem")
            .label(tile.label.clone())
            .grow(1.0)
            .h(TILE_H)
            .center()
            .gap(5.0)
            .radius(25.0)
            .fill(fill)
            .motion(Spring::NONE)
            .no_focus_ring();
        if !tile.enabled {
            card = card.opacity(0.4);
        } else if flash.is_none() {
            card = attach_menu_action_handlers(card, slot, false, tile.id.clone(), &tile.label);
        }
        line = line.child(
            card.child(glyph(tile_icon(&tile.id), 32.0, fg))
                .child(label(tile.label.as_str(), 14.0, 500.0, fg)),
        );
    }
    line
}

/// Rows of a large menu. Geometry comes from [`MenuMetrics`], which hit testing shares.
pub(super) fn body(
    items: &[PopoverMenuItem],
    flash: Option<(&str, MenuConfirmFlashPhase)>,
    option_alt_held: bool,
    hovered: Option<usize>,
    open_submenu: Option<usize>,
    submenu: bool,
) -> El {
    let metrics = MenuMetrics::of(items);
    let mut list = col()
        .key(if submenu { "popover-submenu-list" } else { "popover-menu-list" })
        .w_full()
        .h_full()
        .padding(metrics.pad);
    for (index, item) in items.iter().enumerate() {
        let height = metrics.item(item);
        let child = match item {
            PopoverMenuItem::Tiles(entries) if entries.is_empty() => continue,
            PopoverMenuItem::Tiles(entries) => {
                el().key("menu-tiles-slot").w_full().h(height).child(tiles(entries, flash, hovered))
            }
            PopoverMenuItem::Separator => row()
                .key(format!("popover-sep-{index}"))
                .w_full()
                .h(height)
                .px(16.0)
                .center_y()
                .child(el().w_full().h(0.75).fill(ink(0.18))),
            PopoverMenuItem::Header(title) => row()
                .key(format!("popover-header-{index}"))
                .w_full()
                .h(height)
                .px(16.0)
                .center_y()
                .child(label(title.as_str(), 14.0, 560.0, ink(0.6))),
            PopoverMenuItem::Submenu { id, label: title, enabled, .. } => {
                let lit = hovered == Some(index) || open_submenu == Some(index);
                let mut line = line(id, title, height, lit, *enabled, false);
                if *enabled && flash.is_none() && !submenu {
                    line = attach_submenu_handlers(line, index);
                }
                line.child(spacer())
                    .child(glyph(&glass::CHEVRON_RIGHT, 17.0, ink(0.7)))
            }
            PopoverMenuItem::Action { id, checked, enabled, .. } => {
                let run = item.effective_id(option_alt_held).unwrap_or(id).to_string();
                let title = item.effective_label(option_alt_held).unwrap_or_default();
                let lit = flashing(flash, &run) || (flash.is_none() && hovered == Some(index));
                let red = item.effective_destructive(option_alt_held);
                let mut line = line(id, title, height, lit, *enabled, red);
                if *enabled && flash.is_none() {
                    line = attach_menu_action_handlers(line, index, submenu, run, title);
                }
                line.child(spacer())
                    .children(checked.then(|| glyph(&glass::CHECK, 20.0, ink(1.0))))
            }
        };
        list = list.child(child);
    }
    list
}

fn line(id: &str, title: &str, height: f32, lit: bool, enabled: bool, red: bool) -> El {
    let fg = if red { hue::soft_red() } else { ink(1.0) };
    row()
        .key(format!("popover-item-{}", id.replace('/', "_")))
        .role("menuitem")
        .label(title.to_owned())
        .w_full()
        .h(height)
        .pl(16.0)
        .pr(14.0)
        .gap(8.0)
        .center_y()
        .radius(height * 0.5)
        .fill(ink(if lit { 0.2 } else { 0.0 }))
        .motion(Spring::NONE)
        .no_focus_ring()
        .child(
            text(title)
                .font(font(18.0, 500.0))
                .color(if enabled { fg } else { fg.alpha(0.38) })
                .motion(Spring::NONE)
                .truncate()
                .shrink(),
        )
}

/// Glass card around a large menu. The window behind it supplies the blurred desktop.
pub(super) fn card(s: &PopoverState, key: String, size: (f32, f32), body: El, radius: f32) -> El {
    let fill = if s.reduce_transparency {
        crate::colors::srgb_rgba(38, 42, 54, 1.0)
    } else {
        glass::veil(s.backdrop_luma)
    };
    glass::pane(
        el().key(key)
            .size(size.0, size.1)
            .fill(fill)
            .on_mount(|state: &mut PopoverState, _: &mut Tx| {
                if state.is_open && state.confirm_flash.is_none() {
                    state.enter_scale.set(1.0);
                    state.enter_opacity.set(1.0);
                    state.content_opacity.set(1.0);
                }
            })
            .child(body),
        radius,
    )
}
