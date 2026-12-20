//! Pure state machine, view models, callback tables, and geometry placement solvers for NanoShot.

use std::sync::Arc;

use macos_kit::{ControlSize, GlassBackdropMode, MacLanguage, MacTheme};
use macos_optical::{FigmaBlendMode, MacosOpticalElExt};
use rune::{Color, El, KeyEvent, Pixels, TextEdit};

use crate::colors::{frosted_surface_fill, shot_palette};
use crate::i18n::UiLocale;
use crate::surface_material::{
    DEFAULT_SURFACE_BLUR_PERCENT, GlobalSurfaceStyle, SurfaceMaterial, SurfaceShadow,
    base_liquid_glass_spec_with_backdrop,
};

pub use super::placement::{
    SHOT_LOUPE_CURSOR_OFFSET_DIP, SHOT_TOOLBAR_GAP_DIP, SHOT_TOOLBAR_TIER_GAP_DIP,
    SHOT_VIEWPORT_MARGIN_DIP, ToolbarPlacement, compute_loupe_placement, compute_toolbar_placement,
};
pub use super::subwindow_state::{
    ShotHudRipple, ShotRecordAudio, ShotRecordCallbacks, ShotRecordFormat, ShotRecordHudState,
    ShotRecordState, ShotStitchCallbacks, ShotStitchDirection, ShotStitchState,
};

/// Canonical stroke width stops in DIPs (`0 = 2`, `1 = 4`, `2 = 6`).
pub const SHOT_STROKE_WIDTHS_DIP: [f32; 3] = [2.0, 4.0, 6.0];
/// Supported rectangle corner radius presets (`0 = sharp`, `8 = soft`, `24 = rounded`, `999 = capsule`).
pub const SHOT_CORNER_RADIUS_PRESETS: [f32; 4] = [0.0, 8.0, 24.0, 999.0];
/// Recording FPS presets (`15 / 24 / 30 / 60`).
pub const SHOT_RECORD_FPS_PRESETS: [u32; 4] = [15, 24, 30, 60];
/// Recording countdown presets in seconds (`0 / 3 / 5 / 10`).
pub const SHOT_RECORD_COUNTDOWN_PRESETS: [u8; 4] = [0, 3, 5, 10];

/// Zero-argument NanoShot callback.
pub type ShotSimpleCallback = Arc<dyn Fn() + Send + Sync>;
/// String payload NanoShot callback.
pub type ShotStringCallback = Arc<dyn Fn(&str) + Send + Sync>;
/// Pointer coordinate `(x_dip, y_dip)` callback.
pub type ShotPointerCallback = Arc<dyn Fn(f32, f32) + Send + Sync>;
/// Mouse wheel callback `(delta_ticks, ctrl_pressed)`.
pub type ShotWheelCallback = Arc<dyn Fn(f32, bool) + Send + Sync>;
/// Tool selection callback.
pub type ShotToolCallback = Arc<dyn Fn(ShotToolKind) + Send + Sync>;
/// Index selection callback (color swatch, stroke width, arrow/line/marker style).
pub type ShotIndexCallback = Arc<dyn Fn(usize) + Send + Sync>;
/// Custom RGBA color selection callback.
pub type ShotRgbaCallback = Arc<dyn Fn([u8; 4]) + Send + Sync>;
/// Boolean toggle callback (outline vs filled, cursor, HUD).
pub type ShotBoolCallback = Arc<dyn Fn(bool) + Send + Sync>;
/// Normalized or numeric float parameter callback.
pub type ShotFloatCallback = Arc<dyn Fn(f32) + Send + Sync>;
/// Keyboard event forwarding callback.
pub type ShotKeyCallback = Arc<dyn Fn(&KeyEvent) + Send + Sync>;

/// Top-level interactive phase of the full-viewport NanoShot overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum ShotPhase {
    #[default]
    Idle,
    Selecting,
    Annotating,
    EditingText,
    OcrOverlay,
}

/// Complete set of NanoShot annotation and redaction tools (including RustPin extensions).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub enum ShotToolKind {
    #[default]
    Select,
    Rectangle,
    Ellipse,
    Arrow,
    Polyline,
    Freehand,
    Line,
    StepMarker,
    Text,
    Watermark,
    Highlighter,
    Spotlight,
    Mosaic,
    Blur,
    SolidRedact,
    Magnifier,
    Eraser,
}

impl ShotToolKind {
    /// Ordered 17 selection, annotation, and redaction tools rendered on the primary toolbar.
    pub const TOOLBAR_TOOLS: [ShotToolKind; 17] = [
        Self::Select,
        Self::Rectangle,
        Self::Ellipse,
        Self::Arrow,
        Self::Polyline,
        Self::Line,
        Self::Freehand,
        Self::StepMarker,
        Self::Text,
        Self::Watermark,
        Self::Highlighter,
        Self::Mosaic,
        Self::Blur,
        Self::SolidRedact,
        Self::Spotlight,
        Self::Magnifier,
        Self::Eraser,
    ];

    /// Single-key mnemonic shown in tooltips and accessibility descriptions.
    #[inline]
    pub const fn shortcut_key(self) -> Option<&'static str> {
        match self {
            Self::Select => Some("V"),
            Self::Rectangle => Some("1"),
            Self::Ellipse => Some("2"),
            Self::Arrow => Some("3"),
            Self::Polyline => Some("4"),
            Self::Line => Some("5"),
            Self::Freehand => Some("6"),
            Self::StepMarker => Some("7"),
            Self::Text => Some("8"),
            Self::Watermark => Some("9"),
            Self::Highlighter => Some("H"),
            Self::Mosaic => Some("X"),
            Self::Blur => Some("U"),
            Self::SolidRedact => Some("B"),
            Self::Spotlight => Some("S"),
            Self::Magnifier => Some("Z"),
            Self::Eraser => Some("E"),
        }
    }

    /// Returns `true` when selecting this tool reveals the secondary property capsule.
    #[inline]
    pub const fn shows_secondary_bar(self) -> bool {
        !matches!(self, Self::Select | Self::Eraser)
    }

    /// Returns `true` when this tool supports toggling between outline and filled shapes.
    #[inline]
    pub const fn supports_fill_toggle(self) -> bool {
        matches!(self, Self::Rectangle | Self::Ellipse)
    }

    /// Returns `true` when this tool exposes corner radius presets.
    #[inline]
    pub const fn supports_corner_radius(self) -> bool {
        matches!(self, Self::Rectangle)
    }

    /// Returns `true` when this tool exposes RustPin's 7 arrow styles.
    #[inline]
    pub const fn supports_arrow_style(self) -> bool {
        matches!(self, Self::Arrow)
    }

    /// Returns `true` when this tool exposes RustPin's 5 line dash styles.
    #[inline]
    pub const fn supports_line_style(self) -> bool {
        matches!(
            self,
            Self::Rectangle | Self::Ellipse | Self::Arrow | Self::Line | Self::Polyline
        )
    }

    /// Returns `true` when this tool exposes RustPin's 5 step-marker numbering styles.
    #[inline]
    pub const fn supports_marker_style(self) -> bool {
        matches!(self, Self::StepMarker)
    }

    /// Returns `true` when this tool exposes the normalized `effect_strength` slider.
    #[inline]
    pub const fn uses_effect_strength(self) -> bool {
        matches!(
            self,
            Self::Mosaic | Self::Blur | Self::Spotlight | Self::Magnifier
        )
    }

    /// Returns `true` when this tool displays stroke width dots and the color swatch row.
    #[inline]
    pub const fn uses_stroke_and_color(self) -> bool {
        !matches!(
            self,
            Self::Select | Self::Eraser | Self::Mosaic | Self::Blur | Self::Spotlight | Self::Magnifier
        )
    }
}

/// Axis-aligned rectangle in logical DIP coordinates.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ShotRectDip {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ShotRectDip {
    #[inline]
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    #[inline]
    pub fn right(self) -> f32 {
        self.x + self.width.max(0.0)
    }

    #[inline]
    pub fn bottom(self) -> f32 {
        self.y + self.height.max(0.0)
    }

    #[inline]
    pub fn is_valid(self) -> bool {
        self.width.is_finite()
            && self.height.is_finite()
            && self.width > 0.5
            && self.height > 0.5
    }
}

/// Live zoomed pixel magnifier and color picker card state.
#[derive(Clone, Default)]
pub struct ShotLoupeState {
    pub visible: bool,
    pub cursor_x_dip: f32,
    pub cursor_y_dip: f32,
    pub phys_x: i32,
    pub phys_y: i32,
    pub hex_label: String,
    pub rgb_label: String,
    pub show_rgb_primary: bool,
    pub grid_pixels: Option<Pixels>,
}

/// Single recognized OCR text line mapped onto selection DIP coordinates.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShotOcrLineView {
    pub text: String,
    pub translated_text: Option<String>,
    pub x_dip: f32,
    pub y_dip: f32,
    pub width_dip: f32,
    pub height_dip: f32,
}

/// OCR recognition & on-demand translation panel state.
pub struct ShotOcrState {
    pub loading: bool,
    pub language_tag: String,
    pub provider_label: String,
    pub full_text: String,
    pub text_edit: TextEdit,
    pub lines: Vec<ShotOcrLineView>,
    pub error_message: Option<String>,
    pub missing_language_pack: bool,
    pub translating: bool,
    pub show_translation: bool,
    pub overlay_translation_mode: bool,
    pub translated_text: String,
    pub translation_error: Option<String>,
}

impl Default for ShotOcrState {
    fn default() -> Self {
        Self {
            loading: false,
            language_tag: String::new(),
            provider_label: String::new(),
            full_text: String::new(),
            text_edit: TextEdit::new(""),
            lines: Vec::new(),
            error_message: None,
            missing_language_pack: false,
            translating: false,
            show_translation: false,
            overlay_translation_mode: false,
            translated_text: String::new(),
            translation_error: None,
        }
    }
}

/// Action callback table wired by `shell-app` into [`ShotOverlayState`].
#[derive(Clone, Default)]
pub struct ShotCallbacks {
    pub on_pointer_down: Option<ShotPointerCallback>,
    pub on_double_click: Option<ShotPointerCallback>,
    pub on_pointer_move: Option<ShotPointerCallback>,
    pub on_pointer_up: Option<ShotPointerCallback>,
    pub on_secondary_click: Option<ShotPointerCallback>,
    pub on_wheel_event: Option<ShotWheelCallback>,
    pub on_select_tool: Option<ShotToolCallback>,
    pub on_select_color: Option<ShotIndexCallback>,
    pub on_select_custom_color: Option<ShotRgbaCallback>,
    pub on_select_stroke: Option<ShotIndexCallback>,
    pub on_toggle_fill: Option<ShotBoolCallback>,
    pub on_set_corner_radius: Option<ShotFloatCallback>,
    pub on_select_arrow_style: Option<ShotIndexCallback>,
    pub on_select_line_style: Option<ShotIndexCallback>,
    pub on_select_marker_style: Option<ShotIndexCallback>,
    pub on_effect_strength: Option<ShotFloatCallback>,
    pub on_undo: Option<ShotSimpleCallback>,
    pub on_redo: Option<ShotSimpleCallback>,
    pub on_clear_annotations: Option<ShotSimpleCallback>,
    pub on_toggle_ruler: Option<ShotSimpleCallback>,
    pub on_start_scroll_stitch: Option<ShotSimpleCallback>,
    pub on_start_recording: Option<ShotSimpleCallback>,
    pub on_trigger_ocr: Option<ShotSimpleCallback>,
    pub on_request_translate: Option<ShotSimpleCallback>,
    pub on_copy_ocr_text: Option<ShotStringCallback>,
    pub on_copy_translated_text: Option<ShotStringCallback>,
    pub on_open_language_settings: Option<ShotSimpleCallback>,
    pub on_pin: Option<ShotSimpleCallback>,
    pub on_save: Option<ShotSimpleCallback>,
    pub on_copy: Option<ShotSimpleCallback>,
    pub on_cancel: Option<ShotSimpleCallback>,
    pub on_open_history: Option<ShotSimpleCallback>,
    pub on_open_settings: Option<ShotSimpleCallback>,
    pub on_commit_text: Option<ShotStringCallback>,
    pub on_key_event: Option<ShotKeyCallback>,
}

/// Hovered toolbar button tooltip payload anchored horizontally to the hovered icon.
#[derive(Clone, Debug, PartialEq)]
pub struct ShotToolbarTooltip {
    pub label: String,
    pub anchor_x_in_bar: f32,
}

/// Complete view model for the full-viewport NanoShot screenshot & annotation overlay.
pub struct ShotOverlayState {
    pub phase: ShotPhase,
    pub viewport_w_dip: f32,
    pub viewport_h_dip: f32,
    pub dpi_scale: f32,
    pub theme_dark: bool,
    pub reduce_transparency: bool,
    pub blur_percent: u32,
    pub locale: UiLocale,
    pub frozen_pixels: Option<Pixels>,
    pub annotation_layer_pixels: Option<Pixels>,
    pub selection: Option<ShotRectDip>,
    pub selected_annotation_rect: Option<ShotRectDip>,
    pub annotation_hovered: bool,
    pub annotation_dragging: bool,
    pub snap_rect: Option<ShotRectDip>,
    pub snap_window_title: String,
    pub snap_is_uia: bool,
    pub snap_hierarchy_label: String,
    pub active_tool: ShotToolKind,
    pub stroke_width_idx: usize,
    pub color_idx: usize,
    pub custom_color_rgba: [u8; 4],
    pub custom_color_active: bool,
    pub color_picker_open: bool,
    pub color_history_hex: Vec<String>,
    pub filled: bool,
    pub corner_radius: f32,
    pub arrow_style_idx: usize,
    pub line_style_idx: usize,
    pub marker_style_idx: usize,
    pub effect_strength: f32,
    pub ruler_enabled: bool,
    pub show_shortcut_hints: bool,
    pub cursor_dip: Option<(f32, f32)>,
    pub hovered_tooltip: Option<ShotToolbarTooltip>,
    pub can_undo: bool,
    pub can_redo: bool,
    pub annotation_count: usize,
    pub text_draft: TextEdit,
    pub text_anchor_dip: Option<(f32, f32)>,
    pub loupe: ShotLoupeState,
    pub ocr: ShotOcrState,
    pub status_hint: Option<String>,
    pub callbacks: ShotCallbacks,
}

impl Default for ShotOverlayState {
    fn default() -> Self {
        Self {
            phase: ShotPhase::Idle,
            viewport_w_dip: 1920.0,
            viewport_h_dip: 1080.0,
            dpi_scale: 1.0,
            theme_dark: true,
            reduce_transparency: false,
            blur_percent: DEFAULT_SURFACE_BLUR_PERCENT,
            locale: UiLocale::default(),
            frozen_pixels: None,
            annotation_layer_pixels: None,
            selection: None,
            selected_annotation_rect: None,
            annotation_hovered: false,
            annotation_dragging: false,
            snap_rect: None,
            snap_window_title: String::new(),
            snap_is_uia: false,
            snap_hierarchy_label: String::new(),
            active_tool: ShotToolKind::Select,
            stroke_width_idx: 1,
            color_idx: 0,
            custom_color_rgba: [255, 59, 48, 255],
            custom_color_active: false,
            color_picker_open: false,
            color_history_hex: Vec::new(),
            filled: false,
            corner_radius: 0.0,
            arrow_style_idx: 0,
            line_style_idx: 0,
            marker_style_idx: 0,
            effect_strength: 0.5,
            ruler_enabled: false,
            show_shortcut_hints: true,
            cursor_dip: None,
            hovered_tooltip: None,
            can_undo: false,
            can_redo: false,
            annotation_count: 0,
            text_draft: TextEdit::new(""),
            text_anchor_dip: None,
            loupe: ShotLoupeState::default(),
            ocr: ShotOcrState::default(),
            status_hint: None,
            callbacks: ShotCallbacks::default(),
        }
    }
}

/// Action callbacks for a pinned desktop screenshot window ([`ShotPinState`]).
#[derive(Clone, Default)]
pub struct ShotPinCallbacks {
    pub on_copy: Option<ShotSimpleCallback>,
    pub on_save: Option<ShotSimpleCallback>,
    pub on_ocr: Option<ShotSimpleCallback>,
    pub on_reannotate: Option<ShotSimpleCallback>,
    pub on_rotate_cw: Option<ShotSimpleCallback>,
    pub on_rotate_ccw: Option<ShotSimpleCallback>,
    pub on_flip_h: Option<ShotSimpleCallback>,
    pub on_flip_v: Option<ShotSimpleCallback>,
    pub on_toggle_fold: Option<ShotSimpleCallback>,
    pub on_toggle_click_through: Option<ShotSimpleCallback>,
    pub on_reset_zoom: Option<ShotSimpleCallback>,
    pub on_adjust_opacity: Option<ShotFloatCallback>,
    pub on_adjust_zoom: Option<ShotFloatCallback>,
    pub on_close: Option<ShotSimpleCallback>,
}

/// View model for a floating borderless pinned screenshot window.
pub struct ShotPinState {
    pub image_pixels: Option<Pixels>,
    pub width_dip: f32,
    pub height_dip: f32,
    pub zoom_percent: u32,
    pub opacity_percent: u32,
    pub keep_shadow: bool,
    pub glow_shadow: bool,
    pub folded: bool,
    pub click_through: bool,
    pub hovered: bool,
    pub bar_hovered: bool,
    pub hud_text: Option<String>,
    pub menu_open: bool,
    pub menu_pos_dip: (f32, f32),
    pub theme_dark: bool,
    pub reduce_transparency: bool,
    pub locale: UiLocale,
    pub callbacks: ShotPinCallbacks,
}

impl Default for ShotPinState {
    fn default() -> Self {
        Self {
            image_pixels: None,
            width_dip: 360.0,
            height_dip: 240.0,
            zoom_percent: 100,
            opacity_percent: 100,
            keep_shadow: true,
            glow_shadow: true,
            folded: false,
            click_through: false,
            hovered: false,
            bar_hovered: false,
            hud_text: None,
            menu_open: false,
            menu_pos_dip: (16.0, 16.0),
            theme_dark: true,
            reduce_transparency: false,
            locale: UiLocale::default(),
            callbacks: ShotPinCallbacks::default(),
        }
    }
}

/// Single screenshot (or derived annotated image) entry displayed in the NanoShot history rail.
#[derive(Clone, Default)]
pub struct ShotHistoryItemView {
    pub id: String,
    pub parent_id: Option<String>,
    pub source_app: String,
    pub timestamp_label: String,
    pub resolution_label: String,
    pub annotation_count: usize,
    pub is_annotated_image: bool,
    pub thumbnail: Option<Pixels>,
    /// Annotated derivative images nested under this base capture when flat mode is off.
    pub annotated_children: Vec<ShotHistoryItemView>,
}

/// Action callbacks for [`ShotHistoryState`].
#[derive(Clone, Default)]
pub struct ShotHistoryCallbacks {
    pub on_edit: Option<ShotStringCallback>,
    pub on_save: Option<ShotStringCallback>,
    pub on_pin: Option<ShotStringCallback>,
    pub on_copy: Option<ShotStringCallback>,
    pub on_delete: Option<ShotStringCallback>,
    pub on_copy_color: Option<ShotStringCallback>,
    pub on_pin_color: Option<ShotStringCallback>,
    pub on_clear_colors: Option<ShotSimpleCallback>,
    pub on_clear_all: Option<ShotSimpleCallback>,
    pub on_open_settings: Option<ShotSimpleCallback>,
    pub on_close: Option<ShotSimpleCallback>,
}

/// View model for the floating right-docked Liquid Glass NanoShot history rail.
pub struct ShotHistoryState {
    pub items: Vec<ShotHistoryItemView>,
    pub color_history: Vec<String>,
    pub show_annotated_directly: bool,
    pub expanded_ids: Vec<String>,
    pub hovered_id: Option<String>,
    pub selected_id: Option<String>,
    pub menu_target_id: Option<String>,
    pub menu_pos_dip: (f32, f32),
    pub last_pointer_dip: (f32, f32),
    pub panel_width_dip: f32,
    pub panel_height_dip: f32,
    pub theme_dark: bool,
    pub reduce_transparency: bool,
    pub blur_percent: u32,
    /// Propagated global material setting (`LiquidGlass` vs `Frosted`, `Clear` vs `Tinted`, and
    /// `blur_percent`) matching Desktop Widget cards and the Dock pill.
    pub surface_style: GlobalSurfaceStyle,
    /// Effective display DPI scale (`>= 0.5`) used for crisp 1px rim highlights.
    pub dpi_scale: f32,
    /// Uses Win32 DComp `ExternalHostBackdrop` on live floating windows (`true`) or in-window
    /// refraction (`false`) when embedded inside offline specimen views.
    pub use_external_backdrop: bool,
    pub locale: UiLocale,
    pub callbacks: ShotHistoryCallbacks,
}

impl Default for ShotHistoryState {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            color_history: Vec::new(),
            show_annotated_directly: false,
            expanded_ids: Vec::new(),
            hovered_id: None,
            selected_id: None,
            menu_target_id: None,
            menu_pos_dip: (16.0, 56.0),
            last_pointer_dip: (16.0, 56.0),
            panel_width_dip: 304.0,
            panel_height_dip: 640.0,
            theme_dark: true,
            reduce_transparency: false,
            blur_percent: DEFAULT_SURFACE_BLUR_PERCENT,
            surface_style: GlobalSurfaceStyle::default(),
            dpi_scale: 1.0,
            use_external_backdrop: true,
            locale: UiLocale::default(),
            callbacks: ShotHistoryCallbacks::default(),
        }
    }
}

impl ShotHistoryState {
    /// Toggles the expanded state of a parent screenshot's folded annotated-image drawer.
    pub fn toggle_expanded(&mut self, id: &str) {
        if let Some(pos) = self.expanded_ids.iter().position(|x| x == id) {
            self.expanded_ids.remove(pos);
        } else {
            self.expanded_ids.push(id.to_owned());
        }
    }

    /// Returns `true` if `id`'s nested annotated images are currently expanded.
    #[must_use]
    pub fn is_expanded(&self, id: &str) -> bool {
        self.expanded_ids.iter().any(|x| x == id)
    }

    /// Opens (or repositions) the unified context / 3-dot menu for `id`.
    pub fn open_item_menu(&mut self, id: String, pos_dip: (f32, f32)) {
        self.selected_id = Some(id.clone());
        self.menu_target_id = Some(id);
        self.menu_pos_dip = pos_dip;
    }

    /// Dismisses any open item context menu.
    pub fn close_item_menu(&mut self) {
        self.menu_target_id = None;
    }

    /// Updates the propagated global surface material and keeps legacy `blur_percent` in sync.
    #[inline]
    pub fn set_surface_style(&mut self, style: GlobalSurfaceStyle) {
        self.surface_style = style;
        self.blur_percent = style.blur_percent;
    }
}

/// Applies the exact Desktop Widget card / Dock [`SurfaceMaterial`] pipeline onto the floating
/// NanoShot history rail, respecting global `LiquidGlass` vs `Frosted`, `Clear` vs `Tinted`,
/// `blur_percent`, and `Reduce Transparency` settings with zero extra backing fill underneath.
pub(crate) fn apply_shot_history_surface_material(
    base: El,
    style: GlobalSurfaceStyle,
    dark: bool,
    reduce_transparency: bool,
    dpi_scale: f32,
    in_window: bool,
    with_shadow: bool,
) -> El {
    let mut material = SurfaceMaterial::dock(style, dark, reduce_transparency)
        .with_dpi_scale(dpi_scale.max(0.5))
        .with_shadow(SurfaceShadow::None);
    if material.is_frosted() {
        material = material.with_frosted_fill(frosted_surface_fill(dark, false, style.glass_tinted));
    } else if material.is_liquid_glass() && in_window {
        let tinted = style.glass_tinted;
        let blur = style.blur_percent;
        material = material.map_liquid_spec(|spec| {
            *spec = base_liquid_glass_spec_with_backdrop(
                dark,
                tinted,
                blur,
                GlassBackdropMode::InWindowBlur,
            );
        });
    }
    let styled = material.apply(base);
    if with_shadow {
        let shadow_alpha = if dark { 0.36 } else { 0.16 };
        styled.shadow(8.0, 22.0, Color::BLACK.alpha(shadow_alpha))
    } else {
        styled
    }
}

/// Applies a bright light-tinted Liquid Glass surface onto NanoShot capture toolbars so they
/// stand out clearly against the dark capture dim mask in both Light and Dark system themes.
pub(crate) fn apply_shot_toolbar_light_glass(
    base: El,
    reduce_transparency: bool,
    blur_percent: u32,
) -> El {
    let styled = if reduce_transparency {
        let pal = shot_palette(false, true);
        base.continuous_corners()
            .fill(pal.panel_bg)
            .border(1.0, pal.panel_border)
    } else {
        let mut spec = base_liquid_glass_spec_with_backdrop(
            false,
            true,
            blur_percent.max(28),
            GlassBackdropMode::InWindowBlur,
        );
        spec.base_fills[0] = (
            [246.0 / 255.0, 249.0 / 255.0, 254.0 / 255.0, 0.80],
            FigmaBlendMode::Normal,
        );
        spec.base_fills[1] = (
            [1.0, 1.0, 1.0, 0.24],
            FigmaBlendMode::Luminosity,
        );
        spec.inside_stroke = Some((1.0, 0.62, FigmaBlendMode::Normal));
        base.continuous_corners().liquid_glass(spec)
    };
    styled.shadow(8.0, 24.0, Color::BLACK.alpha(0.32))
}

/// Builds a [`MacTheme`] matching NanoShot's `(dark, reduce_transparency, locale)` flags.
#[inline]
pub(crate) fn build_shot_theme(
    dark: bool,
    reduce_transparency: bool,
    locale: UiLocale,
) -> MacTheme {
    let base = if dark {
        MacTheme::dark()
    } else {
        MacTheme::light()
    };
    let lang = if locale.is_chinese() {
        MacLanguage::Zh
    } else {
        MacLanguage::En
    };
    base.with_reduce_transparency(reduce_transparency)
        .with_language(lang)
        .with_size(ControlSize::Small)
        .with_backdrop_mode(GlassBackdropMode::InWindowBlur)
}
