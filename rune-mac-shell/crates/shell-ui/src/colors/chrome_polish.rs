//! Polished macOS Sequoia / Tahoe chrome surface & control tokens for Dock and Control Center.

use rune::Color;

use super::core::srgb_rgba;

pub(crate) fn launchpad_surface(dark: bool) -> Color {
    if dark {
        srgb_rgba(10, 12, 16, 0.72)
    } else {
        srgb_rgba(168, 174, 186, 0.68)
    }
}

/// Deepened translucent backdrop veil layered over the fullscreen Launchpad blur.
pub(crate) fn launchpad_gray_mask(dark: bool) -> Color {
    if dark {
        srgb_rgba(8, 10, 14, 0.32)
    } else {
        srgb_rgba(44, 48, 58, 0.22)
    }
}

/// Outer radial vignette color around the fullscreen Launchpad edges.
pub(crate) fn launchpad_vignette_edge(dark: bool) -> Color {
    Color::BLACK.alpha(if dark { 0.46 } else { 0.24 })
}

/// Backdrop dim alpha behind an expanded fullscreen Launchpad folder.
pub(crate) fn launchpad_folder_dim_alpha(dark: bool) -> f32 {
    if dark { 0.48 } else { 0.06 }
}

/// Both themes use a charcoal veil above the native blur. Solid when transparency is reduced.
pub(crate) fn center_backdrop(reduced: bool) -> Color {
    srgb_rgba(26, 27, 32, if reduced { 1.0 } else { 0.68 })
}

/// Unified frosted-glass surface fill used across cards, dock, and overlays when
/// `GlobalMaterialMode::Frosted` (or `reduce_transparency`) is active.
pub fn frosted_surface_fill(dark: bool, reduced: bool, tinted: bool) -> Color {
    match (reduced, tinted, dark) {
        (true, _, true) => srgb_rgba(53, 54, 59, 1.0),
        (true, _, false) => srgb_rgba(246, 246, 248, 1.0),
        (_, true, true) => srgb_rgba(55, 59, 76, 0.82),
        (_, true, false) => srgb_rgba(227, 233, 251, 0.84),
        (_, false, true) => srgb_rgba(56, 57, 63, 0.65),
        (_, false, false) => srgb_rgba(250, 250, 252, 0.65),
    }
}

/// Vibrant blend tint for the `1px` Dock vertical zone divider:
/// - Dark mode uses subtle white additive `LinearDodge` (`rgba(255, 255, 255, 0.25)`).
/// - Light mode uses crisp charcoal subtractive `LinearBurn` (`rgba(26, 26, 32, 0.18)`) so the
///   divider remains clearly legible over bright `#F2F4F8` Liquid Glass plates.
#[inline]
pub fn dock_divider_vibrant_tint(dark: bool) -> Color {
    if dark {
        srgb_rgba(0xFF, 0xFF, 255, 0x40 as f32 / 255.0)
    } else {
        srgb_rgba(26, 26, 32, 0.18)
    }
}

/// Control Center capsule slider active fill color (macOS Sequoia pure white fill across both
/// Dark and Light themes; subtle neutral tint when muted).
#[inline]
pub fn cc_slider_fill_color(dark: bool, muted: bool) -> Color {
    if muted {
        if dark {
            Color::WHITE.alpha(0.34)
        } else {
            srgb_rgba(24, 26, 34, 0.22)
        }
    } else if dark {
        Color::WHITE.alpha(0.95)
    } else {
        Color::WHITE
    }
}

/// Control Center capsule slider active fill hairline border (provides crisp contrast against
/// light-mode silver troughs when the slider fill is pure white).
#[inline]
pub fn cc_slider_fill_border_color(dark: bool, muted: bool) -> Color {
    if dark || muted {
        Color::TRANSPARENT
    } else {
        srgb_rgba(0, 0, 0, 0.08)
    }
}

/// Control Center capsule slider trough border color across Dark and Light themes.
#[inline]
pub fn cc_slider_trough_border_color(dark: bool) -> Color {
    if dark {
        Color::WHITE.alpha(0.09)
    } else {
        srgb_rgba(0, 0, 0, 0.08)
    }
}

/// Embedded leading glyph color inside Control Center Sequoia capsule sliders.
#[inline]
pub fn cc_slider_embedded_glyph_color(dark: bool, muted: bool, over_white_fill: bool) -> Color {
    if muted {
        if dark && !over_white_fill {
            Color::WHITE.alpha(0.55)
        } else {
            srgb_rgba(28, 30, 38, 0.52)
        }
    } else if over_white_fill {
        srgb_rgba(28, 30, 38, 0.78)
    } else if dark {
        Color::WHITE.alpha(0.82)
    } else {
        srgb_rgba(28, 30, 38, 0.72)
    }
}

/// Vertical divider line inside the Control Center footer CPU/RAM telemetry pill.
#[inline]
pub fn cc_telemetry_divider_color(dark: bool) -> Color {
    if dark {
        Color::WHITE.alpha(0.14)
    } else {
        srgb_rgba(0, 0, 0, 0.12)
    }
}
