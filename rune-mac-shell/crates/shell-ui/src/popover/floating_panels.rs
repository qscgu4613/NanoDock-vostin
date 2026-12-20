//! Shared DIP geometry for the Rune layout, window sizing, and HostBackdrop slots.
use super::model::{
    ControlCenterState, ControlTile, PopoverContent, control_center_sound_outputs_extra_height_dip,
};
use crate::tokens::{
    CC_BENTO_ROW1_HEIGHT_DIP, CC_FOOTER_HEIGHT_DIP, CC_FULL_CARD_HEIGHT_DIP, CC_GAP_DIP,
    CC_PAD_DIP, CC_TOGGLE_CARD_HEIGHT_DIP,
};

pub(super) const EDIT_HEIGHT: f32 = CC_FOOTER_HEIGHT_DIP;
pub(super) const EDIT_ROW: f32 = 42.0;
pub(super) const SLIDER_RADIUS: f32 = crate::tokens::CC_MODULE_RADIUS_DIP;
pub type PanelRegion = (f32, f32, f32, f32, f32);

/// The layout editor may move either square. Only adjacent squares share a row.
pub(super) fn control_rows(cc: &ControlCenterState) -> impl Iterator<Item = (ControlTile, bool)> + '_ {
    use super::control_center::preferences;
    use ControlTile::{Connectivity, Media};
    let mut tiles = cc.control_tiles.iter().copied().filter(|&tile| {
        cc.item_styles.as_ref().is_none_or(|styles| preferences::show_standard(tile, styles))
    }).peekable();
    std::iter::from_fn(move || {
        let first = tiles.next()?;
        let paired = matches!((first, tiles.peek()), (Connectivity, Some(Media)) | (Media, Some(Connectivity)));
        if paired {
            tiles.next();
        }
        Some((first, paired))
    })
}

fn tile_height(cc: &ControlCenterState, tile: ControlTile) -> Option<f32> {
    match tile {
        ControlTile::Connectivity => Some(CC_BENTO_ROW1_HEIGHT_DIP),
        ControlTile::Toggles => Some(CC_TOGGLE_CARD_HEIGHT_DIP),
        ControlTile::NightLight => cc.night_light_enabled.is_some()
            .then_some(CC_TOGGLE_CARD_HEIGHT_DIP),
        ControlTile::Display => cc.brightness_percent.map(|_| CC_FULL_CARD_HEIGHT_DIP),
        ControlTile::Sound => {
            Some(CC_FULL_CARD_HEIGHT_DIP + control_center_sound_outputs_extra_height_dip(cc))
        }
        ControlTile::Media => Some(CC_FULL_CARD_HEIGHT_DIP),
    }
}

pub(super) fn control_height(cc: &ControlCenterState) -> f32 {
    let body = if cc.editing_controls {
        ControlTile::ALL.len() as f32 * (EDIT_ROW + CC_GAP_DIP)
    } else {
        control_rows(cc)
            .filter_map(|(tile, paired)| if paired {
                Some(CC_BENTO_ROW1_HEIGHT_DIP)
            } else {
                tile_height(cc, tile)
            })
            .map(|h| h + CC_GAP_DIP)
            .sum::<f32>()
            + cc.item_styles.as_ref().map_or(0.0, super::control_center::preferences::custom_height)
            + CC_FOOTER_HEIGHT_DIP
            + CC_GAP_DIP
    };
    CC_PAD_DIP * 2.0 + body + EDIT_HEIGHT
}

/// Control Center, Notification Center, and standalone MenuBar status sheets
/// (`NetworkMenu`, `Battery`, `Ime`) share the feathered dark desktop mist veil behind their
/// Liquid Glass cards.
pub fn has_center_mist(content: &PopoverContent) -> bool {
    matches!(
        content,
        PopoverContent::ControlCenter(_)
            | PopoverContent::NotificationCenter(_)
            | PopoverContent::NetworkMenu(_)
            | PopoverContent::Battery(_)
            | PopoverContent::Ime(_)
    )
}

/// Resolves the effective foreground/surface polarity for popover content.
///
/// Panels backed by the always-dark `CenterMist` veil (and the dark charcoal `center_backdrop`
/// under Reduce Transparency) always render with dark-surface white foreground typography —
/// even in Light theme — matching macOS Control Center / Notification Center legibility over any
/// desktop wallpaper.
#[inline]
pub(super) fn effective_panel_dark(content: &PopoverContent, dark: bool) -> bool {
    dark || has_center_mist(content)
}

/// The desktop veil lives in a click-through composition surface behind the card window.
/// Single-sheet standalone panels (`NetworkMenu`, `Battery`, `Ime`) already paint an opaque
/// accessible card under Reduce Transparency, so they never add an extra outer box.
pub(super) fn panel_background(stage: rune::El, state: &super::PopoverState, radius: f32) -> rune::El {
    if has_center_mist(&state.content) && !state.reduce_transparency {
        return stage;
    }
    if matches!(state.content, PopoverContent::Ime(_)) {
        return stage;
    }
    stage.radius(radius).continuous_corners()
        .fill(crate::colors::center_backdrop(state.reduce_transparency))
}

/// Surface material for floating cards over the tinted `CenterMist` backdrop (Control Center,
/// Notification Center, and companion status sheets).
///
/// In Liquid Glass mode, strips card-level glass tinting (`base_fills` and `physical.tint_alpha`)
/// so cards remain completely crystal clear over `CenterMist` without a milky white layer, while
/// gently lifting directional rim specular opacity so floating card contours stay crisp.
pub(super) fn mist_backed_card_material(
    style: crate::surface_material::GlobalSurfaceStyle,
    dark: bool,
    reduce_transparency: bool,
) -> crate::surface_material::SurfaceMaterial {
    let mat = crate::surface_material::SurfaceMaterial::card(style, dark, reduce_transparency);
    if !reduce_transparency && style.is_liquid_glass() {
        mat.map_liquid_spec(|spec| {
            spec.base_fills = Default::default();
            if let Some(physical) = &mut spec.physical {
                physical.tint_alpha = 0.0;
                physical.specular_opacity = (physical.specular_opacity * 1.18).min(0.84);
            }
        })
    } else {
        mat
    }
}

/// High-contrast `(primary, secondary, muted)` foreground text hierarchy for crystal-clear
/// Liquid Glass cards over the dark `CenterMist` backdrop.
#[inline]
pub(super) fn mist_panel_ink(dark: bool) -> (rune::Color, rune::Color, rune::Color) {
    if dark {
        (
            rune::Color::WHITE.alpha(0.98),
            rune::Color::WHITE.alpha(0.84),
            rune::Color::WHITE.alpha(0.68),
        )
    } else {
        (
            crate::colors::fg_primary(false),
            crate::colors::fg_secondary(false),
            crate::colors::fg_muted(false),
        )
    }
}

/// UI backing fill for cards over the tinted `CenterMist` backdrop.
///
/// Returns `Color::TRANSPARENT` in Liquid Glass mode so cards stay crystal clear without a second
/// translucent tint layer over the mist; Frosted and Reduce Transparency retain their opaque fills.
#[inline]
pub(super) fn mist_backed_card_fill(
    style: crate::surface_material::GlobalSurfaceStyle,
    dark: bool,
    reduce_transparency: bool,
) -> rune::Color {
    if !reduce_transparency && style.is_liquid_glass() {
        rune::Color::TRANSPARENT
    } else {
        crate::surface_material::SurfaceMaterial::card(style, dark, reduce_transparency)
            .backdrop_fill()
    }
}

/// Match the borderless stage exactly, leaving the transparent window margin untouched.
pub fn floating_panel_regions(content: &PopoverContent) -> Option<Vec<PanelRegion>> {
    if !matches!(
        content,
        PopoverContent::ControlCenter(_)
            | PopoverContent::NotificationCenter(_)
            | PopoverContent::NetworkMenu(_)
            | PopoverContent::Battery(_)
            | PopoverContent::Ime(_)
    ) {
        return None;
    }
    let (width, height) = super::layout::compute_popover_size_dip(content);
    let radius = super::model::popover_corner_radius_dip(content);
    Some(vec![(0.0, 0.0, width, height, radius)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mist_backed_cards_strip_liquid_glass_tint_while_preserving_frosted_and_rt() {
        use crate::surface_material::{GlobalMaterialMode, GlobalSurfaceStyle};

        for dark in [false, true] {
            for tinted in [false, true] {
                let liquid = GlobalSurfaceStyle {
                    mode: GlobalMaterialMode::LiquidGlass,
                    glass_tinted: tinted,
                    blur_percent: 25,
                };
                assert_eq!(
                    mist_backed_card_fill(liquid, dark, false),
                    rune::Color::TRANSPARENT
                );
                let spec = mist_backed_card_material(liquid, dark, false).liquid_glass_spec();
                assert!(
                    spec.base_fills.iter().all(|(rgba, _)| rgba[3] == 0.0),
                    "mist-backed card must clear base_fills for dark={dark} tinted={tinted}"
                );
                assert_eq!(
                    spec.physical.expect("physical optics").tint_alpha,
                    0.0,
                    "mist-backed card must clear physical tint_alpha"
                );

                let frosted = liquid.with_frosted(true);
                assert!(mist_backed_card_fill(frosted, dark, false).a > 0.5);
                assert!(mist_backed_card_fill(liquid, dark, true).a >= 0.99);
            }
        }
    }

    #[test]
    fn media_and_connectivity_reflow_after_reordering_or_hiding_a_card() {
        use crate::popover::{PopoverCallbacks, PopoverState, popover_view};
        use crate::tokens::{CC_BENTO_COL_W_DIP, CC_FULL_CARD_WIDTH_DIP};
        use rune::{Env, Runtime};
        use ControlTile::{Connectivity, Media, Sound};

        for (tiles, paired) in [
            (vec![Media, Connectivity], true),
            (vec![Connectivity, Sound, Media], false),
            (vec![Media], false),
        ] {
            let cc = ControlCenterState { control_tiles: tiles, ..Default::default() };
            let mut state = PopoverState::new(PopoverContent::ControlCenter(cc), PopoverCallbacks::default());
            state.snap_open_settled();
            let size = state.size_dip();
            let mut rt = Runtime::new(state, popover_view, size, Env::new(true, 1.0));
            rt.frame(0.0);
            let media = rt.presented("cc-media-card").unwrap().0;
            let edit = rt.presented("cc-edit-controls").unwrap().0;
            assert_eq!(media[0], CC_PAD_DIP);
            assert_eq!(media[2], if paired { CC_BENTO_COL_W_DIP } else { CC_FULL_CARD_WIDTH_DIP });
            assert_eq!(edit[1] + edit[3] + CC_PAD_DIP, size.1);
        }
    }

    #[test]
    fn editor_clicks_persist_only_changed_layouts() {
        use crate::popover::{PopoverCallbacks, PopoverState, popover_view};
        use rune::{Env, Runtime};
        use std::sync::{Arc, Mutex};

        let saves = Arc::new(Mutex::new(Vec::new()));
        let sink = Arc::clone(&saves);
        let callbacks = PopoverCallbacks {
            on_control_layout: Some(Arc::new(move |layout, editing| {
                sink.lock().unwrap().push((layout, editing));
            })),
            ..Default::default()
        };
        let mut state =
            PopoverState::new(PopoverContent::ControlCenter(Default::default()), callbacks);
        state.snap_open_settled();
        let size = state.size_dip();
        let mut rt = Runtime::new(state, popover_view, size, Env::new(true, 1.0));
        rt.frame(0.0);
        for key in [
            "cc-edit-controls",
            "cc-edit-Media-↑",
            "cc-edit-Sound-−",
            "cc-edit-Sound-+",
            "cc-edit-controls",
        ] {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        }
        let events = saves.lock().unwrap();
        assert_eq!(events.len(), 5);
        assert_eq!(events[0], (None, true));
        assert_eq!(events[1].0.as_ref().unwrap()[0], ControlTile::Media);
        assert!(!events[2].0.as_ref().unwrap().contains(&ControlTile::Sound));
        assert_eq!(
            events[3].0.as_ref().unwrap().last(),
            Some(&ControlTile::Sound)
        );
        assert_eq!(events[4], (None, false));
    }

    #[test]
    fn center_backdrop_matches_only_the_panel_bounds() {
        for content in [
            PopoverContent::ControlCenter(Default::default()),
            PopoverContent::ControlCenter(ControlCenterState {
                editing_controls: true,
                ..Default::default()
            }),
            PopoverContent::NotificationCenter(Default::default()),
            PopoverContent::NetworkMenu(Default::default()),
            PopoverContent::Battery(Default::default()),
            PopoverContent::Ime(Default::default()),
        ] {
            let (width, height) = super::super::layout::compute_popover_size_dip(&content);
            let radius = super::super::model::popover_corner_radius_dip(&content);
            assert!(has_center_mist(&content));
            assert_eq!(
                floating_panel_regions(&content),
                Some(vec![(0.0, 0.0, width, height, radius)])
            );
        }
        assert!(!has_center_mist(&PopoverContent::AboutPc(Default::default())));
        assert!(floating_panel_regions(&PopoverContent::AboutPc(Default::default())).is_none());
    }

    #[test]
    fn mist_backed_panels_always_use_dark_white_foreground_even_in_light_theme() {
        for content in [
            PopoverContent::ControlCenter(Default::default()),
            PopoverContent::NotificationCenter(Default::default()),
            PopoverContent::NetworkMenu(Default::default()),
            PopoverContent::Battery(Default::default()),
            PopoverContent::Ime(Default::default()),
        ] {
            assert!(
                effective_panel_dark(&content, false),
                "mist-backed panel must use dark-surface white text in Light theme"
            );
            assert!(effective_panel_dark(&content, true));
        }
        for content in [
            PopoverContent::Menu {
                title: None,
                items: Vec::new(),
            },
            PopoverContent::AboutPc(Default::default()),
            PopoverContent::Tooltip("test".into()),
        ] {
            assert!(
                !effective_panel_dark(&content, false),
                "non-mist popover must preserve Light theme polarity"
            );
            assert!(effective_panel_dark(&content, true));
        }
    }
}
