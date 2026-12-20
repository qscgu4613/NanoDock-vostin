use crate::tokens::{
    ABOUT_PC_HEIGHT_DIP, ABOUT_PC_WIDTH_DIP, BATTERY_POPOVER_WIDTH_DIP,
    CC_CONNECTIVITY_ROW_HEIGHT_DIP, CC_FULL_CARD_HEIGHT_DIP,
    CC_GAP_DIP, CC_PAD_DIP, CC_TOGGLE_CARD_HEIGHT_DIP,
    CONTROL_CENTER_WIDTH_DIP, DOWNLOADS_STACK_FOOTER_HEIGHT_DIP, DOWNLOADS_STACK_HEADER_HEIGHT_DIP,
    DOWNLOADS_STACK_MAX_ITEMS, DOWNLOADS_STACK_POPOVER_WIDTH_DIP, DOWNLOADS_STACK_ROW_HEIGHT_DIP,
    NETWORK_POPOVER_HEIGHT_DIP, NETWORK_POPOVER_WIDTH_DIP, POPOVER_MENU_FONT_SIZE_DIP,
    POPOVER_MENU_HEADER_HEIGHT_DIP, POPOVER_MENU_ICON_SLOT_WIDTH_DIP, POPOVER_MENU_ITEM_GAP_DIP,
    POPOVER_MENU_MAX_WIDTH_DIP, POPOVER_MENU_MIN_WIDTH_DIP, POPOVER_MENU_PADDING_DIP,
    POPOVER_MENU_ROW_HEIGHT_DIP, POPOVER_MENU_SEPARATOR_SLOT_HEIGHT_DIP,
    POPOVER_MENU_SHORTCUT_FONT_SIZE_DIP, POPOVER_MENU_TITLE_HEIGHT_DIP, VOLUME_HUD_HEIGHT_DIP,
    VOLUME_HUD_WIDTH_DIP,
};

use super::battery::compute_battery_popover_height_dip;
use super::ime::{IME_POPOVER_WIDTH_DIP, compute_ime_popover_height_dip};
use super::menu::MENU_SHORTCUT_KEYCAP_W_DIP;
use super::model::{
    ControlCenterSheetKind, MenuSubmenuLayoutDip, MenuSubmenuSide, PopoverContent, PopoverMenuItem,
};
use super::notification::{
    NC_FOOTER_HEIGHT_DIP, NOTIFICATION_CENTER_WIDTH_DIP,
    compute_notification_center_list_height_dip,
};
use super::notification_widgets::compute_nc_accessory_section_height_dip;
use super::safely_remove::{
    SAFELY_REMOVE_POPOVER_WIDTH_DIP, compute_safely_remove_popover_height_dip,
};
use super::stack_editor::stack_editor_size_dip;
use super::widget_gallery::{WIDGET_GALLERY_HEIGHT_DIP, WIDGET_GALLERY_WIDTH_DIP};
use super::widget_inspector::{WIDGET_INSPECTOR_HEIGHT_DIP, WIDGET_INSPECTOR_WIDTH_DIP};
use super::widget_settings::{WIDGET_SETTINGS_HEIGHT_DIP, WIDGET_SETTINGS_WIDTH_DIP};
use super::window_fan_layout::compute_window_fan_arc_layout;

#[inline]
pub(super) fn default_cc_sheet_origin_rect(kind: ControlCenterSheetKind) -> [f32; 4] {
    match kind {
        ControlCenterSheetKind::Wired => [14.0, 14.0, 138.0, CC_CONNECTIVITY_ROW_HEIGHT_DIP],
        ControlCenterSheetKind::Wifi => [14.0, 72.0, 138.0, CC_CONNECTIVITY_ROW_HEIGHT_DIP],
        ControlCenterSheetKind::Bluetooth => [14.0, 130.0, 138.0, CC_CONNECTIVITY_ROW_HEIGHT_DIP],
        ControlCenterSheetKind::Sound => [10.0, 258.0, 300.0, CC_FULL_CARD_HEIGHT_DIP],
        ControlCenterSheetKind::StageManager => [164.0, 260.0, 146.0, CC_TOGGLE_CARD_HEIGHT_DIP],
        ControlCenterSheetKind::Screenshot => [216.0, 260.0, 40.0, 40.0],
    }
}

/// Estimates display text width in DIPs, accounting for fullwidth CJK ideographs (`~1.08 * font_px`)
/// vs proportional Latin/ASCII glyphs (`~0.62 * font_px`).
pub(super) fn estimate_text_width_dip(s: &str, font_px: f32) -> f32 {
    s.chars()
        .map(|ch| {
            if u32::from(ch) >= 0x2E80 {
                font_px * 1.08
            } else {
                font_px * 0.62
            }
        })
        .sum()
}

/// Horizontal breathing gap (in DIPs) separating a parent menu card from its cascading submenu card.
pub const POPOVER_SUBMENU_GAP_DIP: f32 = 4.0;

/// Reserved trailing chevron width + gap (in DIPs) for [`PopoverMenuItem::Submenu`] rows.
const MENU_SUBMENU_CHEVRON_RESERVE_DIP: f32 = 24.0;

/// Row geometry of a menu, shared by sizing, rendering and hit testing.
#[derive(Clone, Copy, Debug)]
pub(super) struct MenuMetrics {
    pub large: bool,
    pub pad: f32,
    pub gap: f32,
    pub row: f32,
    header: f32,
    separator: f32,
    pub radius: f32,
}

impl MenuMetrics {
    pub(super) fn of(items: &[PopoverMenuItem]) -> Self {
        if items.iter().any(|it| matches!(it, PopoverMenuItem::Tiles(_))) {
            Self {
                large: true,
                pad: 10.0,
                gap: 0.0,
                row: 45.0,
                header: 34.0,
                separator: 13.0,
                radius: 34.0,
            }
        } else {
            Self {
                large: false,
                pad: POPOVER_MENU_PADDING_DIP,
                gap: POPOVER_MENU_ITEM_GAP_DIP,
                row: POPOVER_MENU_ROW_HEIGHT_DIP,
                header: POPOVER_MENU_HEADER_HEIGHT_DIP,
                separator: POPOVER_MENU_SEPARATOR_SLOT_HEIGHT_DIP,
                radius: crate::tokens::POPOVER_MENU_CORNER_RADIUS_DIP,
            }
        }
    }

    pub(super) fn item(&self, item: &PopoverMenuItem) -> f32 {
        match item {
            PopoverMenuItem::Action { .. } | PopoverMenuItem::Submenu { .. } => self.row,
            PopoverMenuItem::Header(_) => self.header,
            PopoverMenuItem::Separator => self.separator,
            PopoverMenuItem::Tiles(tiles) if tiles.is_empty() => 0.0,
            PopoverMenuItem::Tiles(_) => super::menu_large::TILE_H + 7.0,
        }
    }
}

/// `true` for the large menus opened from the top bar.
pub fn is_large_menu(content: &PopoverContent) -> bool {
    matches!(content, PopoverContent::Menu { items, .. } if MenuMetrics::of(items).large)
}

/// Corner radius of a menu card holding `items`.
pub fn menu_corner_radius_dip(items: &[PopoverMenuItem]) -> f32 {
    MenuMetrics::of(items).radius
}

/// Computes exact `(width_dip, height_dip)` for a single menu card slice (`title` + `items`).
pub(super) fn compute_single_menu_size_dip(
    title: Option<&str>,
    items: &[PopoverMenuItem],
) -> (f32, f32) {
    let metrics = MenuMetrics::of(items);
    if metrics.large {
        let height = metrics.pad * 2.0 + items.iter().map(|it| metrics.item(it)).sum::<f32>();
        return (270.0, height);
    }
    let has_check_gutter = items
        .iter()
        .any(|it| matches!(it, PopoverMenuItem::Action { checked: true, .. }));
    let check_w = if has_check_gutter {
        POPOVER_MENU_ICON_SLOT_WIDTH_DIP
    } else {
        8.0
    };
    let mut max_text_w = 0.0_f32;
    if let Some(t) = title {
        max_text_w = max_text_w.max(check_w + estimate_text_width_dip(t, 12.0) + 28.0);
    }
    for item in items {
        match item {
            PopoverMenuItem::Action {
                label, shortcut, ..
            } => {
                let label_w = estimate_text_width_dip(label, POPOVER_MENU_FONT_SIZE_DIP);
                let shortcut_w = shortcut.as_ref().map_or(0.0, |s| {
                    if !s.contains('+') && s.chars().count() <= 4 {
                        (s.chars().count() as f32) * (MENU_SHORTCUT_KEYCAP_W_DIP + 1.0) + 18.0
                    } else {
                        estimate_text_width_dip(s, POPOVER_MENU_SHORTCUT_FONT_SIZE_DIP) + 22.0
                    }
                });
                max_text_w = max_text_w.max(check_w + 38.0 + label_w + shortcut_w);
            }
            PopoverMenuItem::Submenu { label, .. } => {
                let label_w = estimate_text_width_dip(label, POPOVER_MENU_FONT_SIZE_DIP);
                max_text_w =
                    max_text_w.max(check_w + 38.0 + label_w + MENU_SUBMENU_CHEVRON_RESERVE_DIP);
            }
            PopoverMenuItem::Header(text) => {
                max_text_w =
                    max_text_w.max(32.0 + estimate_text_width_dip(text, POPOVER_MENU_FONT_SIZE_DIP));
            }
            PopoverMenuItem::Separator | PopoverMenuItem::Tiles(_) => {}
        }
    }
    let width = max_text_w
        .ceil()
        .clamp(POPOVER_MENU_MIN_WIDTH_DIP, POPOVER_MENU_MAX_WIDTH_DIP);

    let mut row_count = items.len();
    let mut height = POPOVER_MENU_PADDING_DIP * 2.0;
    if title.is_some() {
        height += POPOVER_MENU_TITLE_HEIGHT_DIP;
        row_count += 1;
    }
    for item in items {
        height += metrics.item(item);
    }
    if row_count > 1 {
        height += (row_count - 1) as f32 * POPOVER_MENU_ITEM_GAP_DIP;
    }
    (width, height.max(40.0))
}

/// Returns the maximum width (in DIPs) among all child [`PopoverMenuItem::Submenu`] panels inside
/// `content` (or `0.0` if `content` contains no submenus), allowing callers to pick Left/Right
/// expansion direction up front without mid-interaction jitter.
pub fn compute_max_submenu_width_dip(content: &PopoverContent) -> f32 {
    let PopoverContent::Menu { items, .. } = content else {
        return 0.0;
    };
    items
        .iter()
        .filter_map(|item| match item {
            PopoverMenuItem::Submenu {
                items: sub_items,
                enabled: true,
                ..
            } if !sub_items.is_empty() => Some(compute_single_menu_size_dip(None, sub_items).0),
            _ => None,
        })
        .fold(0.0_f32, f32::max)
}

/// Computes parent + optional cascading submenu rectangles, bridge corridor, and combined canvas
/// dimensions in card-local DIPs for [`PopoverContent::Menu`].
pub fn compute_menu_submenu_layout_dip(
    content: &PopoverContent,
    open_submenu_index: Option<usize>,
    side: MenuSubmenuSide,
) -> Option<MenuSubmenuLayoutDip> {
    let PopoverContent::Menu { title, items } = content else {
        return None;
    };
    let (pw, ph) = compute_single_menu_size_dip(title.as_deref(), items);
    let metrics = MenuMetrics::of(items);
    let sub_gap = if metrics.large { 8.0 } else { POPOVER_SUBMENU_GAP_DIP };
    let mut trigger_row_y = metrics.pad;
    if title.is_some() {
        trigger_row_y += POPOVER_MENU_TITLE_HEIGHT_DIP + POPOVER_MENU_ITEM_GAP_DIP;
    }

    if let Some(target_idx) = open_submenu_index
        && let Some(PopoverMenuItem::Submenu {
            items: sub_items,
            enabled: true,
            ..
        }) = items.get(target_idx)
        && !sub_items.is_empty()
    {
        for item in &items[..target_idx] {
            trigger_row_y += metrics.item(item) + metrics.gap;
        }
        let (sw, sh) = compute_single_menu_size_dip(None, sub_items);
        let raw_sub_y = (trigger_row_y - metrics.pad).max(0.0);
        let sub_y = if ph >= sh {
            raw_sub_y.min(ph - sh)
        } else {
            0.0
        };
        let total_w = pw + sub_gap + sw;
        let total_h = ph.max(sub_y + sh);
        let bridge_top = trigger_row_y.min(sub_y);
        let bridge_bottom = (trigger_row_y + metrics.row).max(sub_y + sh);
        let bridge_h = (bridge_bottom - bridge_top).max(metrics.row);

        let (parent_rect, submenu_rect, bridge_x) = match side {
            MenuSubmenuSide::Right => (
                [0.0, 0.0, pw, ph],
                [pw + sub_gap, sub_y, sw, sh],
                pw,
            ),
            MenuSubmenuSide::Left => (
                [sw + sub_gap, 0.0, pw, ph],
                [0.0, sub_y, sw, sh],
                sw,
            ),
        };
        return Some(MenuSubmenuLayoutDip {
            parent_rect,
            submenu_rect: Some(submenu_rect),
            bridge_rect: Some([bridge_x, bridge_top, sub_gap, bridge_h]),
            total_size: (total_w, total_h),
            trigger_row_y,
            side,
        });
    }

    Some(MenuSubmenuLayoutDip {
        parent_rect: [0.0, 0.0, pw, ph],
        submenu_rect: None,
        bridge_rect: None,
        total_size: (pw, ph),
        trigger_row_y,
        side,
    })
}

/// Pure helper computing the exact `(width_dip, height_dip)` for any [`PopoverContent`] so
/// `shell-app` and `shell-compositor` size `PopoverWindow` and its `HostBackdrop` clip cleanly
/// with zero vertical clipping or slack.
pub fn compute_popover_size_dip(content: &PopoverContent) -> (f32, f32) {
    match content {
        PopoverContent::Menu { title, items } => {
            compute_single_menu_size_dip(title.as_deref(), items)
        }
        PopoverContent::ControlCenter(cc) => {
            (super::panels::WIDTH, super::panels::control_height(cc))
        }
        PopoverContent::NetworkMenu(_) => (super::panels::WIDTH, super::panels::NETWORK_HEIGHT),
        PopoverContent::NotificationCenter(nc) => {
            (super::panels::WIDTH, super::panels_status::time_height(nc))
        }
        PopoverContent::Battery(b) => (
            super::panels::WIDTH,
            super::panels_status::battery_height(b),
        ),
        PopoverContent::Ime(ime) => (IME_POPOVER_WIDTH_DIP, compute_ime_popover_height_dip(ime)),
        PopoverContent::SafelyRemove(sr) => (
            SAFELY_REMOVE_POPOVER_WIDTH_DIP,
            compute_safely_remove_popover_height_dip(sr),
        ),
        PopoverContent::AboutPc(_) => (ABOUT_PC_WIDTH_DIP, ABOUT_PC_HEIGHT_DIP),
        PopoverContent::Tooltip(label) => {
            let width = (estimate_text_width_dip(label, 14.0) + 28.0)
                .ceil()
                .clamp(48.0, 320.0);
            (width, 34.0)
        }
        PopoverContent::VolumeHud { .. } => (VOLUME_HUD_WIDTH_DIP, VOLUME_HUD_HEIGHT_DIP),
        PopoverContent::DownloadsStack { items, presentation, .. } => {
            let visible_rows = items.len().clamp(1, DOWNLOADS_STACK_MAX_ITEMS);
            let body_height = if !items.is_empty() && *presentation == super::FolderPresentation::Grid {
                visible_rows.div_ceil(3) as f32 * 72.0
            } else if !items.is_empty() && *presentation == super::FolderPresentation::Fan {
                visible_rows as f32 * 38.0
            } else {
                visible_rows as f32 * DOWNLOADS_STACK_ROW_HEIGHT_DIP
            };
            let height = POPOVER_MENU_PADDING_DIP * 2.0
                + DOWNLOADS_STACK_HEADER_HEIGHT_DIP
                + POPOVER_MENU_SEPARATOR_SLOT_HEIGHT_DIP * 2.0
                + body_height
                + DOWNLOADS_STACK_FOOTER_HEIGHT_DIP;
            (DOWNLOADS_STACK_POPOVER_WIDTH_DIP, height)
        }
        PopoverContent::WindowFan { windows, .. } => {
            let layout = compute_window_fan_arc_layout(windows);
            (layout.stage_w, layout.stage_h)
        }
        PopoverContent::WidgetGallery(_) => (WIDGET_GALLERY_WIDTH_DIP, WIDGET_GALLERY_HEIGHT_DIP),
        PopoverContent::StackEditor(ed) => stack_editor_size_dip(ed),
        PopoverContent::WidgetInspector(_) => {
            (WIDGET_INSPECTOR_WIDTH_DIP, WIDGET_INSPECTOR_HEIGHT_DIP)
        }
        PopoverContent::WidgetSettings(_) => {
            (WIDGET_SETTINGS_WIDTH_DIP, WIDGET_SETTINGS_HEIGHT_DIP)
        }
    }
}
