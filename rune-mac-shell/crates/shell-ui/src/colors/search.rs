//! Centralized color tokens for NanoSearch views (Light Glass, Dark Glass, and Reduce
//! Transparency matte high-contrast).

use rune::Color;

use super::srgb_rgba;

/// Complete semantic color palette for NanoSearch window chrome, search capsule, category filter
/// chips, virtualized table, multi-span match highlights, right inspector, bottom health bar,
/// syntax popover, context menu, and Quick Look overlay.
#[derive(Clone, Copy, Debug)]
pub struct SearchColors {
    /// Main window backdrop tint over DWM `HostBackdrop` (opaque matte under Reduce Transparency).
    pub window_bg: Color,
    /// Top 54pt search toolbar surface tint.
    pub top_bar_bg: Color,
    /// Hairline horizontal separator between bars and panels.
    pub hairline: Color,
    /// Subtle vertical column divider in sticky header and inspector split.
    pub column_divider: Color,

    /// 36pt rounded search capsule fill.
    pub search_capsule_bg: Color,
    /// 36pt rounded search capsule resting hairline border.
    pub search_capsule_border: Color,
    /// 36pt rounded search capsule active/focused accent stroke.
    pub search_capsule_focus_border: Color,
    /// Unselected inline option chip (`Aa` / `Path` / `.*`) resting fill.
    pub search_option_bg: Color,
    /// Unselected inline option chip hover fill.
    pub search_option_hover_bg: Color,
    /// Active inline option chip fill.
    pub search_option_active_bg: Color,
    /// Active inline option chip icon/text foreground.
    pub search_option_active_fg: Color,
    /// Active inline option chip border.
    pub search_option_active_border: Color,

    /// 32pt category filter chip bar background.
    pub chip_bar_bg: Color,
    /// Inactive category filter chip fill.
    pub chip_bg: Color,
    /// Inactive category filter chip hover fill.
    pub chip_hover_bg: Color,
    /// Inactive category filter chip hairline border.
    pub chip_border: Color,
    /// Active category filter chip fill.
    pub chip_active_bg: Color,
    /// Active category filter chip text/icon foreground.
    pub chip_active_fg: Color,
    /// Active category filter chip border.
    pub chip_active_border: Color,
    /// Category hit count badge fill on inactive chips.
    pub chip_badge_bg: Color,
    /// Category hit count badge fill on the active chip.
    pub chip_badge_active_bg: Color,

    /// 28pt sticky sortable column header background.
    pub header_bg: Color,
    /// Sticky column header cell hover fill.
    pub header_hover_bg: Color,
    /// Result list viewport background.
    pub content_bg: Color,
    /// Alternating even-row subtle zebra capsule fill (`r = 8pt`).
    pub row_zebra_bg: Color,
    /// Unselected row hover pill fill.
    pub row_hover_bg: Color,
    /// Active window selected row accent capsule fill (`r = 8pt`).
    pub row_selected_bg: Color,
    /// Inactive window selected row neutral capsule fill (`r = 8pt`).
    pub row_selected_inactive_bg: Color,
    /// Thin scanning indicator track color.
    pub loading_bar_track: Color,
    /// Thin scanning indicator active bar color.
    pub loading_bar_fill: Color,

    /// Match substring highlight pill fill on unselected rows (Light `0.14` / Dark `0.24`).
    pub match_highlight_bg: Color,
    /// Match substring highlight text foreground on unselected rows (WCAG AA).
    pub match_highlight_fg: Color,
    /// Match substring highlight pill fill on accent-selected rows.
    pub match_highlight_selected_bg: Color,
    /// Match substring highlight text foreground on accent-selected rows.
    pub match_highlight_selected_fg: Color,

    /// 26pt bottom health & telemetry status bar surface.
    pub status_bar_bg: Color,
    /// Healthy instant NTFS/USN mode dot & badge tint (macOS green).
    pub status_dot_fast: Color,
    /// Portable fallback mode dot & badge tint (macOS amber).
    pub status_dot_portable: Color,
    /// Active scanning dot tint (macOS accent blue).
    pub status_dot_scanning: Color,
    /// Tier C upgrade CTA pill background.
    pub upgrade_pill_bg: Color,
    /// Tier C upgrade CTA pill hover background.
    pub upgrade_pill_hover_bg: Color,
    /// Tier C upgrade CTA pill foreground.
    pub upgrade_pill_fg: Color,
    /// Tier C upgrade CTA pill hairline border.
    pub upgrade_pill_border: Color,

    /// Optional 260pt right inspector glass pane background.
    pub inspector_bg: Color,
    /// Recessed metadata card fill inside the inspector.
    pub inspector_card_bg: Color,
    /// Recessed metadata card hairline border.
    pub inspector_card_border: Color,
    /// Secondary inspector action button fill.
    pub inspector_action_bg: Color,
    /// Secondary inspector action button hover fill.
    pub inspector_action_hover_bg: Color,
    /// Primary ("Open") inspector action button fill.
    pub inspector_action_primary_bg: Color,
    /// Primary ("Open") inspector action button hover fill.
    pub inspector_action_primary_hover_bg: Color,

    /// Floating syntax help popover card fill (opaque matte under Reduce Transparency).
    pub popover_bg: Color,
    /// Floating syntax help popover hairline border.
    pub popover_border: Color,
    /// Interactive syntax example row hover fill.
    pub popover_row_hover_bg: Color,
    /// Inline monospace syntax badge fill.
    pub popover_code_bg: Color,
    /// Inline monospace syntax badge foreground.
    pub popover_code_fg: Color,

    /// Dimmed modal scrim behind Quick Look overlay.
    pub quicklook_scrim: Color,
    /// Quick Look floating card fill.
    pub quicklook_surface_bg: Color,
    /// Quick Look monospace code / text excerpt surface fill.
    pub quicklook_code_bg: Color,
    /// Quick Look floating card hairline border.
    pub quicklook_border: Color,

    /// Destructive action red tint (e.g. Move to Recycle Bin).
    pub destructive_fg: Color,

    /// Semantic file-type icon tints.
    pub icon_folder: Color,
    pub icon_document: Color,
    pub icon_image: Color,
    pub icon_video: Color,
    pub icon_audio: Color,
    pub icon_archive: Color,
    pub icon_code: Color,
    pub icon_app: Color,
}

/// Resolves the semantic NanoSearch palette for `(dark, reduce_transparency)`.
pub fn search_colors(dark: bool, reduce_transparency: bool) -> SearchColors {
    if dark {
        dark_search_colors(reduce_transparency)
    } else {
        light_search_colors(reduce_transparency)
    }
}

fn light_search_colors(rt: bool) -> SearchColors {
    SearchColors {
        window_bg: if rt {
            srgb_rgba(244, 245, 248, 1.0)
        } else {
            srgb_rgba(248, 249, 252, 0.90)
        },
        top_bar_bg: if rt {
            srgb_rgba(240, 242, 246, 1.0)
        } else {
            srgb_rgba(250, 251, 254, 0.78)
        },
        hairline: srgb_rgba(15, 23, 42, if rt { 0.16 } else { 0.09 }),
        column_divider: srgb_rgba(15, 23, 42, if rt { 0.15 } else { 0.09 }),

        search_capsule_bg: if rt {
            srgb_rgba(255, 255, 255, 1.0)
        } else {
            srgb_rgba(255, 255, 255, 0.84)
        },
        search_capsule_border: srgb_rgba(15, 23, 42, if rt { 0.24 } else { 0.12 }),
        search_capsule_focus_border: srgb_rgba(0, 122, 255, if rt { 0.95 } else { 0.78 }),
        search_option_bg: srgb_rgba(15, 23, 42, if rt { 0.07 } else { 0.05 }),
        search_option_hover_bg: srgb_rgba(15, 23, 42, if rt { 0.13 } else { 0.09 }),
        search_option_active_bg: srgb_rgba(0, 122, 255, if rt { 0.20 } else { 0.15 }),
        search_option_active_fg: srgb_rgba(0, 88, 204, 1.0),
        search_option_active_border: srgb_rgba(0, 122, 255, if rt { 0.65 } else { 0.42 }),

        chip_bar_bg: if rt {
            srgb_rgba(244, 246, 250, 1.0)
        } else {
            srgb_rgba(248, 249, 253, 0.72)
        },
        chip_bg: if rt {
            srgb_rgba(255, 255, 255, 1.0)
        } else {
            srgb_rgba(15, 23, 42, 0.045)
        },
        chip_hover_bg: srgb_rgba(15, 23, 42, if rt { 0.10 } else { 0.075 }),
        chip_border: srgb_rgba(15, 23, 42, if rt { 0.20 } else { 0.08 }),
        chip_active_bg: srgb_rgba(0, 122, 255, if rt { 0.96 } else { 0.90 }),
        chip_active_fg: Color::WHITE,
        chip_active_border: srgb_rgba(0, 102, 224, if rt { 1.0 } else { 0.85 }),
        chip_badge_bg: srgb_rgba(15, 23, 42, if rt { 0.10 } else { 0.07 }),
        chip_badge_active_bg: srgb_rgba(255, 255, 255, 0.24),

        header_bg: if rt {
            srgb_rgba(242, 244, 248, 1.0)
        } else {
            srgb_rgba(249, 250, 253, 0.90)
        },
        header_hover_bg: srgb_rgba(15, 23, 42, 0.055),
        content_bg: srgb_rgba(255, 255, 255, if rt { 1.0 } else { 0.95 }),
        row_zebra_bg: srgb_rgba(15, 23, 42, if rt { 0.045 } else { 0.030 }),
        row_hover_bg: srgb_rgba(15, 23, 42, if rt { 0.08 } else { 0.055 }),
        row_selected_bg: srgb_rgba(0, 122, 255, if rt { 0.96 } else { 0.92 }),
        row_selected_inactive_bg: srgb_rgba(142, 142, 147, if rt { 0.30 } else { 0.22 }),
        loading_bar_track: srgb_rgba(0, 122, 255, 0.12),
        loading_bar_fill: srgb_rgba(0, 122, 255, 0.88),

        match_highlight_bg: srgb_rgba(0, 122, 255, if rt { 0.18 } else { 0.14 }),
        match_highlight_fg: srgb_rgba(0, 82, 196, 1.0),
        match_highlight_selected_bg: srgb_rgba(255, 255, 255, 0.26),
        match_highlight_selected_fg: Color::WHITE,

        status_bar_bg: if rt {
            srgb_rgba(240, 242, 246, 1.0)
        } else {
            srgb_rgba(246, 247, 251, 0.88)
        },
        status_dot_fast: srgb_rgba(32, 168, 68, 1.0),
        status_dot_portable: srgb_rgba(217, 119, 6, 1.0),
        status_dot_scanning: srgb_rgba(0, 122, 255, 1.0),
        upgrade_pill_bg: srgb_rgba(217, 119, 6, if rt { 0.18 } else { 0.13 }),
        upgrade_pill_hover_bg: srgb_rgba(217, 119, 6, if rt { 0.26 } else { 0.20 }),
        upgrade_pill_fg: srgb_rgba(146, 64, 14, 1.0),
        upgrade_pill_border: srgb_rgba(217, 119, 6, if rt { 0.55 } else { 0.36 }),

        inspector_bg: if rt {
            srgb_rgba(244, 246, 250, 1.0)
        } else {
            srgb_rgba(248, 249, 253, 0.84)
        },
        inspector_card_bg: if rt {
            srgb_rgba(255, 255, 255, 1.0)
        } else {
            srgb_rgba(255, 255, 255, 0.72)
        },
        inspector_card_border: srgb_rgba(15, 23, 42, if rt { 0.18 } else { 0.09 }),
        inspector_action_bg: srgb_rgba(15, 23, 42, if rt { 0.08 } else { 0.06 }),
        inspector_action_hover_bg: srgb_rgba(15, 23, 42, if rt { 0.14 } else { 0.11 }),
        inspector_action_primary_bg: srgb_rgba(0, 122, 255, 0.92),
        inspector_action_primary_hover_bg: srgb_rgba(0, 106, 230, 0.98),

        popover_bg: if rt {
            srgb_rgba(250, 251, 254, 1.0)
        } else {
            srgb_rgba(252, 253, 255, 0.92)
        },
        popover_border: srgb_rgba(15, 23, 42, if rt { 0.24 } else { 0.13 }),
        popover_row_hover_bg: srgb_rgba(0, 122, 255, if rt { 0.12 } else { 0.09 }),
        popover_code_bg: srgb_rgba(15, 23, 42, if rt { 0.09 } else { 0.06 }),
        popover_code_fg: srgb_rgba(0, 82, 196, 1.0),

        quicklook_scrim: srgb_rgba(15, 23, 42, 0.24),
        quicklook_surface_bg: if rt {
            srgb_rgba(250, 251, 254, 1.0)
        } else {
            srgb_rgba(252, 253, 255, 0.90)
        },
        quicklook_code_bg: srgb_rgba(15, 23, 42, if rt { 0.06 } else { 0.045 }),
        quicklook_border: srgb_rgba(15, 23, 42, if rt { 0.22 } else { 0.13 }),

        destructive_fg: srgb_rgba(215, 38, 34, 1.0),

        icon_folder: srgb_rgba(28, 146, 244, 1.0),
        icon_document: srgb_rgba(71, 85, 105, 1.0),
        icon_image: srgb_rgba(225, 29, 72, 1.0),
        icon_video: srgb_rgba(124, 58, 237, 1.0),
        icon_audio: srgb_rgba(168, 85, 247, 1.0),
        icon_archive: srgb_rgba(217, 119, 6, 1.0),
        icon_code: srgb_rgba(13, 148, 136, 1.0),
        icon_app: srgb_rgba(37, 99, 235, 1.0),
    }
}

fn dark_search_colors(rt: bool) -> SearchColors {
    SearchColors {
        window_bg: if rt {
            srgb_rgba(28, 29, 35, 1.0)
        } else {
            srgb_rgba(26, 27, 34, 0.90)
        },
        top_bar_bg: if rt {
            srgb_rgba(34, 36, 44, 1.0)
        } else {
            srgb_rgba(32, 34, 42, 0.78)
        },
        hairline: srgb_rgba(255, 255, 255, if rt { 0.18 } else { 0.10 }),
        column_divider: srgb_rgba(255, 255, 255, if rt { 0.16 } else { 0.10 }),

        search_capsule_bg: if rt {
            srgb_rgba(44, 46, 56, 1.0)
        } else {
            srgb_rgba(255, 255, 255, 0.085)
        },
        search_capsule_border: srgb_rgba(255, 255, 255, if rt { 0.26 } else { 0.14 }),
        search_capsule_focus_border: srgb_rgba(56, 152, 255, if rt { 0.96 } else { 0.82 }),
        search_option_bg: srgb_rgba(255, 255, 255, if rt { 0.10 } else { 0.07 }),
        search_option_hover_bg: srgb_rgba(255, 255, 255, if rt { 0.17 } else { 0.13 }),
        search_option_active_bg: srgb_rgba(10, 132, 255, if rt { 0.34 } else { 0.26 }),
        search_option_active_fg: srgb_rgba(120, 192, 255, 1.0),
        search_option_active_border: srgb_rgba(64, 156, 255, if rt { 0.75 } else { 0.52 }),

        chip_bar_bg: if rt {
            srgb_rgba(31, 33, 40, 1.0)
        } else {
            srgb_rgba(28, 30, 38, 0.74)
        },
        chip_bg: if rt {
            srgb_rgba(42, 44, 54, 1.0)
        } else {
            srgb_rgba(255, 255, 255, 0.065)
        },
        chip_hover_bg: srgb_rgba(255, 255, 255, if rt { 0.15 } else { 0.11 }),
        chip_border: srgb_rgba(255, 255, 255, if rt { 0.22 } else { 0.10 }),
        chip_active_bg: srgb_rgba(10, 132, 255, if rt { 0.96 } else { 0.90 }),
        chip_active_fg: Color::WHITE,
        chip_active_border: srgb_rgba(64, 156, 255, if rt { 1.0 } else { 0.85 }),
        chip_badge_bg: srgb_rgba(255, 255, 255, if rt { 0.14 } else { 0.10 }),
        chip_badge_active_bg: srgb_rgba(255, 255, 255, 0.24),

        header_bg: if rt {
            srgb_rgba(34, 36, 44, 1.0)
        } else {
            srgb_rgba(32, 34, 42, 0.92)
        },
        header_hover_bg: srgb_rgba(255, 255, 255, 0.075),
        content_bg: srgb_rgba(26, 27, 33, if rt { 1.0 } else { 0.95 }),
        row_zebra_bg: srgb_rgba(255, 255, 255, if rt { 0.055 } else { 0.038 }),
        row_hover_bg: srgb_rgba(255, 255, 255, if rt { 0.10 } else { 0.075 }),
        row_selected_bg: srgb_rgba(10, 132, 255, if rt { 0.95 } else { 0.90 }),
        row_selected_inactive_bg: srgb_rgba(255, 255, 255, if rt { 0.22 } else { 0.16 }),
        loading_bar_track: srgb_rgba(10, 132, 255, 0.20),
        loading_bar_fill: srgb_rgba(64, 156, 255, 0.95),

        match_highlight_bg: srgb_rgba(10, 132, 255, if rt { 0.30 } else { 0.24 }),
        match_highlight_fg: srgb_rgba(116, 192, 255, 1.0),
        match_highlight_selected_bg: srgb_rgba(255, 255, 255, 0.28),
        match_highlight_selected_fg: Color::WHITE,

        status_bar_bg: if rt {
            srgb_rgba(32, 34, 42, 1.0)
        } else {
            srgb_rgba(30, 31, 39, 0.90)
        },
        status_dot_fast: srgb_rgba(48, 209, 88, 1.0),
        status_dot_portable: srgb_rgba(255, 180, 36, 1.0),
        status_dot_scanning: srgb_rgba(64, 156, 255, 1.0),
        upgrade_pill_bg: srgb_rgba(255, 159, 10, if rt { 0.24 } else { 0.18 }),
        upgrade_pill_hover_bg: srgb_rgba(255, 159, 10, if rt { 0.34 } else { 0.26 }),
        upgrade_pill_fg: srgb_rgba(255, 206, 102, 1.0),
        upgrade_pill_border: srgb_rgba(255, 179, 64, if rt { 0.62 } else { 0.42 }),

        inspector_bg: if rt {
            srgb_rgba(32, 34, 42, 1.0)
        } else {
            srgb_rgba(30, 32, 40, 0.86)
        },
        inspector_card_bg: if rt {
            srgb_rgba(40, 42, 52, 1.0)
        } else {
            srgb_rgba(255, 255, 255, 0.055)
        },
        inspector_card_border: srgb_rgba(255, 255, 255, if rt { 0.20 } else { 0.10 }),
        inspector_action_bg: srgb_rgba(255, 255, 255, if rt { 0.12 } else { 0.08 }),
        inspector_action_hover_bg: srgb_rgba(255, 255, 255, if rt { 0.19 } else { 0.14 }),
        inspector_action_primary_bg: srgb_rgba(10, 132, 255, 0.92),
        inspector_action_primary_hover_bg: srgb_rgba(40, 148, 255, 0.98),

        popover_bg: if rt {
            srgb_rgba(38, 40, 50, 1.0)
        } else {
            srgb_rgba(36, 38, 48, 0.92)
        },
        popover_border: srgb_rgba(255, 255, 255, if rt { 0.26 } else { 0.16 }),
        popover_row_hover_bg: srgb_rgba(10, 132, 255, if rt { 0.24 } else { 0.18 }),
        popover_code_bg: srgb_rgba(255, 255, 255, if rt { 0.14 } else { 0.09 }),
        popover_code_fg: srgb_rgba(120, 192, 255, 1.0),

        quicklook_scrim: srgb_rgba(0, 0, 0, 0.44),
        quicklook_surface_bg: if rt {
            srgb_rgba(36, 38, 46, 1.0)
        } else {
            srgb_rgba(36, 38, 48, 0.88)
        },
        quicklook_code_bg: srgb_rgba(0, 0, 0, if rt { 0.36 } else { 0.28 }),
        quicklook_border: srgb_rgba(255, 255, 255, if rt { 0.24 } else { 0.16 }),

        destructive_fg: srgb_rgba(255, 69, 58, 1.0),

        icon_folder: srgb_rgba(74, 174, 255, 1.0),
        icon_document: srgb_rgba(148, 163, 184, 1.0),
        icon_image: srgb_rgba(251, 113, 133, 1.0),
        icon_video: srgb_rgba(167, 139, 250, 1.0),
        icon_audio: srgb_rgba(192, 132, 252, 1.0),
        icon_archive: srgb_rgba(245, 158, 11, 1.0),
        icon_code: srgb_rgba(45, 212, 191, 1.0),
        icon_app: srgb_rgba(96, 165, 250, 1.0),
    }
}

/// Translucent green badge fill for Start Menu inline calculator & conversion results.
#[inline]
pub fn start_search_calc_badge_bg() -> Color {
    srgb_rgba(46, 184, 112, 0.20)
}

/// Translucent blue badge fill for Start Menu local folder results.
#[inline]
pub fn start_search_folder_badge_bg() -> Color {
    srgb_rgba(64, 143, 245, 0.20)
}

/// Translucent violet badge fill for Start Menu command & direct-run results.
#[inline]
pub fn start_search_command_badge_bg() -> Color {
    srgb_rgba(140, 107, 235, 0.20)
}

/// High-contrast green glyph foreground for Start Menu calculator badges.
#[inline]
pub fn start_search_calc_glyph_fg(dark: bool) -> Color {
    if dark {
        srgb_rgba(92, 230, 148, 1.0)
    } else {
        srgb_rgba(31, 148, 87, 1.0)
    }
}
