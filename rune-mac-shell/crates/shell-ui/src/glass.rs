//! Clear glass surfaces and heavy rounded glyphs shared by the top bar and its panels.

use rune::{Color, El, Icon, Shadow, Spring, TextStyle, el, icon, text};

use crate::colors::srgb_rgba;

/// Backdrops brighter than this get light glass with dark lettering, like the Dock.
pub const LIGHT_GLASS_LUMA: f32 = 0.5;

thread_local! {
    static ON_LIGHT: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Chooses light or dark glass for the view that is about to be built on this thread.
pub fn set_backdrop(luma: f32, solid: bool) {
    ON_LIGHT.set(!solid && luma > LIGHT_GLASS_LUMA);
}

pub fn on_light() -> bool {
    ON_LIGHT.get()
}

/// Lettering and glyphs: white on dark glass, near black on light glass.
#[must_use]
pub fn ink(alpha: f32) -> Color {
    if on_light() { srgb_rgba(22, 24, 30, 1.0).alpha(alpha) } else { Color::WHITE.alpha(alpha) }
}

/// Faint tile behind an icon.
#[must_use]
pub fn tile() -> Color {
    ink(if on_light() { 0.07 } else { 0.17 })
}

/// `(track, fill)` of a slider; the fill is white on either glass.
#[must_use]
pub fn slider_colors() -> (Color, Color) {
    let track = if on_light() { ink(0.2) } else { Color::TRANSPARENT };
    (track, Color::WHITE.alpha(0.97))
}

/// Lettering on a surface filled with [`ink`].
#[must_use]
pub fn inverse() -> Color {
    if on_light() { Color::WHITE } else { srgb_rgba(18, 21, 31, 1.0) }
}

/// Text style of the bar and its panels.
#[must_use]
pub fn font(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight).features("'tnum' 1")
}

#[must_use]
pub fn label(value: impl Into<String>, size: f32, weight: f32, color: Color) -> El {
    text(value.into()).font(font(size, weight)).color(color).motion(Spring::NONE)
}

#[must_use]
pub fn glyph(source: &'static Icon, size: f32, color: Color) -> El {
    icon(source, size).color(color).motion(Spring::NONE)
}

/// Thin tint under the glass of the bar, its card and its menus: the official menu track.
#[must_use]
pub fn veil() -> Color {
    crate::surface_material::lens_track_color(!on_light())
}

/// Turns `base` into a large pane: like on macOS, big glass is thicker, so it bends more light at
/// its edge and lies deeper above the desktop than the pills and round buttons.
#[must_use]
pub fn pane(base: El, radius: f32) -> El {
    shadowed(surface(base, radius, liquid_spec(true)), 7.0, 18.0, 0.22)
}

/// A small pane, such as a round button inside a panel.
#[must_use]
pub fn thin_pane(base: El, radius: f32) -> El {
    shadowed(surface(base, radius, liquid_spec(false)), 5.0, 16.0, 0.16)
}

/// The tray card: thick glass whose shadow stays within the margin of the bar's window region.
#[must_use]
pub fn card_pane(base: El, radius: f32) -> El {
    shadowed(surface(base, radius, liquid_spec(true)), 4.0, 12.0, 0.20)
}

fn shadowed(base: El, y: f32, blur: f32, alpha: f32) -> El {
    base.box_shadow(Shadow {
        x: 0.0,
        y,
        blur,
        spread: 0.0,
        color: Color::BLACK.alpha(alpha),
        inset: false,
    })
    .shadow_outside()
}

/// Same pane without an outer shadow, for surfaces cut out by a window region.
#[must_use]
pub fn flat_pane(base: El, radius: f32) -> El {
    surface(base, radius, liquid_spec(false))
}

/// The Dock's liquid glass (refracting edge, directional light), without its grey fills: the veil
/// of the caller alone keeps the white lettering readable.
fn liquid_spec(thick: bool) -> macos_optical::LiquidGlassSpec {
    // A desktop lens needs a frost radius above zero; without one it never refracts.
    let mut spec = crate::surface_material::base_liquid_glass_spec(
        !on_light(),
        false,
        crate::surface_material::LIQUID_GLASS_MAX_CARD_BLUR_PERCENT,
    );
    spec.base_fills = Default::default();
    if let Some(physical) = &mut spec.physical {
        physical.tint_alpha = 0.0;
        physical.specular_opacity = (physical.specular_opacity * 1.18).min(0.84);
        if thick {
            physical.bezel_width_pt *= 1.5;
            physical.glass_thickness_pt *= 1.7;
        }
    }
    spec
}

fn surface(base: El, radius: f32, spec: macos_optical::LiquidGlassSpec) -> El {
    use macos_optical::MacosOpticalElExt;
    base.radius(radius).continuous_corners().liquid_glass(spec)
}

/// Round badge behind a glyph: saturated when the feature is on, faint glass otherwise.
#[must_use]
pub fn badge(size: f32, source: &'static Icon, glyph_size: f32, on: Option<Color>) -> El {
    el().size(size, size)
        .center()
        .radius(size * 0.5)
        .fill(on.unwrap_or(ink(0.15)))
        .child(glyph(source, glyph_size, if on.is_some() { Color::WHITE } else { ink(1.0) }))
}

#[must_use]
pub fn hairline() -> El {
    el().w_full().h(0.75).fill(ink(0.16)).inert()
}

pub mod hue {
    use rune::Color;

    use crate::colors::srgb_rgba;

    #[must_use]
    pub fn blue() -> Color {
        srgb_rgba(10, 132, 255, 1.0)
    }
    #[must_use]
    pub fn check_blue() -> Color {
        srgb_rgba(84, 170, 255, 1.0)
    }
    #[must_use]
    pub fn green() -> Color {
        srgb_rgba(52, 199, 89, 1.0)
    }
    #[must_use]
    pub fn red() -> Color {
        srgb_rgba(255, 59, 48, 1.0)
    }
    #[must_use]
    pub fn soft_red() -> Color {
        srgb_rgba(255, 112, 104, 1.0)
    }
    #[must_use]
    pub fn sun() -> Color {
        srgb_rgba(255, 179, 0, 1.0)
    }
    #[must_use]
    pub fn indigo() -> Color {
        srgb_rgba(94, 92, 230, 1.0)
    }
    #[must_use]
    pub fn orange() -> Color {
        srgb_rgba(255, 149, 0, 1.0)
    }
    #[must_use]
    pub fn yellow() -> Color {
        srgb_rgba(245, 190, 0, 1.0)
    }
    #[must_use]
    pub fn night() -> Color {
        srgb_rgba(28, 28, 30, 1.0)
    }
}

macro_rules! glyphs {
    ($($(#[$doc:meta])* $name:ident = $id:literal, $body:literal;)*) => {
        $($(#[$doc])* pub static $name: Icon = Icon { name: $id, view: 24.0, body: $body };)*
    };
}

glyphs! {
    GRID = "g-grid", r#"<rect x="3.5" y="3.5" width="7.6" height="7.6" rx="2" fill="currentColor"/><rect x="12.9" y="3.5" width="7.6" height="7.6" rx="2" fill="currentColor"/><rect x="3.5" y="12.9" width="7.6" height="7.6" rx="2" fill="currentColor"/><rect x="12.9" y="12.9" width="7.6" height="7.6" rx="2" fill="currentColor"/>"#;
    CHEVRON_DOWN = "g-chevron-down", r#"<path d="M6 9.5l6 5.6 6-5.6" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>"#;
    CHEVRON_UP = "g-chevron-up", r#"<path d="M6 14.7l6-5.6 6 5.6" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>"#;
    CHEVRON_LEFT = "g-chevron-left", r#"<path d="M14.4 5.4L8.2 12l6.2 6.6" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>"#;
    CHEVRON_RIGHT = "g-chevron-right", r#"<path d="M9.2 5.8l5.8 6.2-5.8 6.2" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round"/>"#;
    WIFI = "g-wifi", r#"<path d="M2.6 9.3a13.3 13.3 0 0 1 18.8 0M6.2 13.1a8.2 8.2 0 0 1 11.6 0" fill="none" stroke="currentColor" stroke-width="2.7" stroke-linecap="round"/><path d="M12 20.4l-3-3.3a4.1 4.1 0 0 1 6 0z" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"/>"#;
    WIFI_MID = "g-wifi-mid", r#"<path d="M2.6 9.3a13.3 13.3 0 0 1 18.8 0" opacity="0.32" fill="none" stroke="currentColor" stroke-width="2.7" stroke-linecap="round"/><path d="M6.2 13.1a8.2 8.2 0 0 1 11.6 0" fill="none" stroke="currentColor" stroke-width="2.7" stroke-linecap="round"/><path d="M12 20.4l-3-3.3a4.1 4.1 0 0 1 6 0z" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"/>"#;
    WIFI_LOW = "g-wifi-low", r#"<path d="M2.6 9.3a13.3 13.3 0 0 1 18.8 0M6.2 13.1a8.2 8.2 0 0 1 11.6 0" opacity="0.32" fill="none" stroke="currentColor" stroke-width="2.7" stroke-linecap="round"/><path d="M12 20.4l-3-3.3a4.1 4.1 0 0 1 6 0z" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"/>"#;
    WIFI_OFF = "g-wifi-off", r#"<path d="M2.6 9.3a13.3 13.3 0 0 1 18.8 0M6.2 13.1a8.2 8.2 0 0 1 11.6 0" opacity="0.32" fill="none" stroke="currentColor" stroke-width="2.7" stroke-linecap="round"/><path d="M12 20.4l-3-3.3a4.1 4.1 0 0 1 6 0z" opacity="0.32" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"/><path d="M4.4 3.6l15.2 17" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/>"#;
    WIRED = "g-wired", r#"<rect x="3.2" y="4.4" width="17.6" height="15.2" rx="3.6" fill="none" stroke="currentColor" stroke-width="2.2"/><path d="M8 16.6v-5h2.2V9.2h3.6v2.4H16v5" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>"#;
    SWITCHES_TRACK = "g-switches-track", r#"<rect x="2" y="3.2" width="20" height="8" rx="4" fill="currentColor"/><rect x="3" y="13.8" width="18" height="6.2" rx="3.1" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="6.4" cy="16.9" r="2.2" fill="currentColor"/>"#;
    SWITCHES_KNOB = "g-switches-knob", r#"<circle cx="17.6" cy="7.2" r="2.5" fill="currentColor"/>"#;
    BLUETOOTH = "g-bluetooth", r#"<path d="M7 7.4l10 9.2-5 4.3V3.1l5 4.3-10 9.2" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round" stroke-linejoin="round"/>"#;
    SUN = "g-sun", r#"<circle cx="12" cy="12" r="4.6" fill="currentColor"/><path d="M12 2.1v2.1M12 19.8v2.1M2.1 12h2.1M19.8 12h2.1M5 5l1.5 1.5M17.5 17.5 19 19M19 5l-1.5 1.5M6.5 17.5 5 19" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>"#;
    SPEAKER = "g-speaker", r#"<path d="M3.2 9.2h3.1l4.4-3.9c.5-.4 1.2-.1 1.2.6v12.2c0 .7-.7 1-1.2.6l-4.4-3.9H3.2c-.7 0-1.2-.5-1.2-1.2v-3.2c0-.7.5-1.2 1.2-1.2z" fill="currentColor"/><path d="M15.2 9a4.4 4.4 0 0 1 0 6M18.2 6.2a8.4 8.4 0 0 1 0 11.6" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/>"#;
    SPEAKER_OFF = "g-speaker-off", r#"<path d="M3.2 9.2h3.1l4.4-3.9c.5-.4 1.2-.1 1.2.6v12.2c0 .7-.7 1-1.2.6l-4.4-3.9H3.2c-.7 0-1.2-.5-1.2-1.2v-3.2c0-.7.5-1.2 1.2-1.2z" fill="currentColor"/><path d="M15.6 9.2l5.6 5.6M21.2 9.2l-5.6 5.6" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>"#;
    MOON = "g-moon", r#"<path d="M10.6 3.1A9 9 0 1 0 20.9 13.4 7.2 7.2 0 0 1 10.6 3.1Z" fill="currentColor"/>"#;
    CONTRAST = "g-contrast", r#"<circle cx="12" cy="12" r="9" fill="none" stroke="currentColor" stroke-width="2.1"/><path d="M12 3a9 9 0 0 1 0 18z" fill="currentColor"/>"#;
    NIGHT_SHIFT = "g-night-shift", r#"<path d="M12 2.2v2.3M12 19.5v2.3M2.2 12h2.3M19.5 12h2.3M5.1 5.1l1.6 1.6M17.3 17.3l1.6 1.6M18.9 5.1l-1.6 1.6M6.7 17.3l-1.6 1.6" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round"/><path d="M11.6 6.9a5.2 5.2 0 1 0 5.5 5.5 4.1 4.1 0 0 1-5.5-5.5z" fill="currentColor"/>"#;
    BOLT = "g-bolt", r#"<path d="M13.9 2.2 5.7 13.2h5.4l-1.2 8.6 8.4-11.2h-5.5z" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"/>"#;
    CHECK = "g-check", r#"<path d="M5 12.8l4.6 4.6L19 7" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" stroke-linejoin="round"/>"#;
    LOCK = "g-lock", r#"<rect x="5" y="10.4" width="14" height="10.4" rx="2.8" fill="currentColor"/><path d="M8.1 11V7.8a3.9 3.9 0 0 1 7.8 0V11" fill="none" stroke="currentColor" stroke-width="2.1"/>"#;
    RESTART = "g-restart", r#"<path d="M19.6 13.2A7.8 7.8 0 1 1 17 6.6" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/><path d="M17.9 2.9v5h-5z" fill="currentColor" stroke="currentColor" stroke-width="1" stroke-linejoin="round"/>"#;
    POWER = "g-power", r#"<path d="M12 2.8v8.4M17.2 6.2a8.2 8.2 0 1 1-10.4 0" fill="none" stroke="currentColor" stroke-width="2.3" stroke-linecap="round"/>"#;
    TILE_LEFT = "g-tile-left", r#"<rect x="2.5" y="4.5" width="19" height="15" rx="3.6" fill="none" stroke="currentColor" stroke-width="2"/><rect x="5" y="7" width="6.6" height="10" rx="1.6" fill="currentColor"/>"#;
    TILE_CENTER = "g-tile-center", r#"<rect x="2.5" y="4.5" width="19" height="15" rx="3.6" fill="none" stroke="currentColor" stroke-width="2"/><rect x="7" y="8" width="10" height="8" rx="1.6" fill="currentColor"/>"#;
    TILE_RIGHT = "g-tile-right", r#"<rect x="2.5" y="4.5" width="19" height="15" rx="3.6" fill="none" stroke="currentColor" stroke-width="2"/><rect x="12.4" y="7" width="6.6" height="10" rx="1.6" fill="currentColor"/>"#;
    SEARCH = "g-search", r#"<circle cx="10.6" cy="10.6" r="6.9" fill="none" stroke="currentColor" stroke-width="2.4"/><path d="M15.8 15.8l5 5" fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round"/>"#;
    DESKTOP_ICONS = "g-desktop-icons", r#"<rect x="2.5" y="4" width="19" height="13.4" rx="3.2" fill="none" stroke="currentColor" stroke-width="2"/><rect x="6" y="7.4" width="3" height="3" rx=".9" fill="currentColor"/><rect x="6" y="11.4" width="3" height="3" rx=".9" fill="currentColor"/><rect x="10.4" y="7.4" width="3" height="3" rx=".9" fill="currentColor"/><path d="M8.6 20.6h6.8" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round"/>"#;
    HIDE_DOCK = "g-hide-dock", r#"<rect x="2.5" y="4.5" width="19" height="15" rx="3.6" fill="none" stroke="currentColor" stroke-width="2"/><rect x="6.2" y="14" width="11.6" height="3" rx="1.5" fill="currentColor"/>"#;
    PREVIOUS = "g-previous", r#"<path d="M11.6 6.5v11L3.6 12zM20.4 6.5v11l-8-5.5z" fill="currentColor" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>"#;
    NEXT = "g-next", r#"<path d="M12.4 6.5v11l8-5.5zM3.6 6.5v11l8-5.5z" fill="currentColor" stroke="currentColor" stroke-width="1.4" stroke-linejoin="round"/>"#;
    PLAY = "g-play", r#"<path d="M7.2 5.2v13.6L18.6 12z" fill="currentColor" stroke="currentColor" stroke-width="1.8" stroke-linejoin="round"/>"#;
    PAUSE = "g-pause", r#"<rect x="5.6" y="4.6" width="4.4" height="14.8" rx="1.5" fill="currentColor"/><rect x="14" y="4.6" width="4.4" height="14.8" rx="1.5" fill="currentColor"/>"#;
    MUSIC = "g-music", r#"<path d="M9.4 17.2V6.6l9.4-2v10.4" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linejoin="round"/><ellipse cx="6.9" cy="17.4" rx="2.9" ry="2.4" fill="currentColor"/><ellipse cx="16.3" cy="15.2" rx="2.9" ry="2.4" fill="currentColor"/>"#;
    CLOSE = "g-close", r#"<path d="M6.6 6.6l10.8 10.8M17.4 6.6L6.6 17.4" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round"/>"#;
    DEVICE = "g-device", r#"<rect x="5.4" y="2.8" width="13.2" height="18.4" rx="3.4" fill="none" stroke="currentColor" stroke-width="2.1"/><circle cx="12" cy="15.4" r="2.2" fill="currentColor"/><circle cx="12" cy="8" r="1.4" fill="currentColor"/>"#;
    EYE = "g-eye", r#"<path d="M2.4 12S6 5.6 12 5.6 21.6 12 21.6 12 18 18.4 12 18.4 2.4 12 2.4 12z" fill="none" stroke="currentColor" stroke-width="2" stroke-linejoin="round"/><circle cx="12" cy="12" r="3.1" fill="currentColor"/>"#;
    CLOUD = "g-cloud", r#"<path d="M7.2 18.6a4.6 4.6 0 0 1-.6-9.1 6 6 0 0 1 11.5 1.2 4 4 0 0 1-.7 7.9z" fill="currentColor"/>"#;
    CLOUD_SUN = "g-cloud-sun", r#"<circle cx="8.6" cy="8.2" r="3.4" fill="currentColor"/><path d="M8.6 1.6v1.2M2 8.2h1.2M3.9 3.5l.9.9M13.3 3.5l-.9.9" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/><path d="M9.8 20.4a3.9 3.9 0 0 1-.4-7.8 5 5 0 0 1 9.6 1 3.4 3.4 0 0 1-.6 6.8z" fill="currentColor"/>"#;
    RAIN = "g-rain", r#"<path d="M7.2 14.6a4.2 4.2 0 0 1-.5-8.4 5.6 5.6 0 0 1 10.8 1.2 3.7 3.7 0 0 1-.7 7.2z" fill="currentColor"/><path d="M8 17.6l-1 3M12.4 17.6l-1 3M16.8 17.6l-1 3" fill="none" stroke="currentColor" stroke-width="1.9" stroke-linecap="round"/>"#;
    SNOW = "g-snow", r#"<path d="M7.2 14.6a4.2 4.2 0 0 1-.5-8.4 5.6 5.6 0 0 1 10.8 1.2 3.7 3.7 0 0 1-.7 7.2z" fill="currentColor"/><circle cx="7.6" cy="19" r="1.3" fill="currentColor"/><circle cx="12" cy="20.4" r="1.3" fill="currentColor"/><circle cx="16.4" cy="19" r="1.3" fill="currentColor"/>"#;
    THUNDER = "g-thunder", r#"<path d="M7.2 14a4.2 4.2 0 0 1-.5-8.4 5.6 5.6 0 0 1 10.8 1.2 3.7 3.7 0 0 1-.7 7.2z" fill="currentColor"/><path d="M12.6 14.6l-2.8 4h2.6l-1.2 3.6 3.6-4.6h-2.6z" fill="currentColor"/>"#;
}

/// Wi-Fi glyph for a 0..=3 bar signal.
#[must_use]
pub fn wifi_glyph(bars: u8) -> &'static Icon {
    match bars {
        0 | 1 => &WIFI_LOW,
        2 => &WIFI_MID,
        _ => &WIFI,
    }
}
