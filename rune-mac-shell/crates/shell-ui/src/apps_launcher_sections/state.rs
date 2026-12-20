use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use macos_kit::containers::scroll::SCROLLBAR_MIN_THUMB_DIP;
use macos_kit::tokens::sizes::SCROLLBAR_INSET_DIP;
use macos_optical::MipmapIconHandle;
use rune::{Color, Live, Pixels, ScrollPos, TextEdit};

use crate::i18n::UiLocale;
use crate::motion::{
    AnalyticSpring1D, LAUNCHPAD_ENTER_INITIAL_OPACITY, LAUNCHPAD_ENTER_INITIAL_SCALE,
    PANEL_POP_INITIAL_SCALE,
};
use crate::motion_config::MotionConfig;
use crate::surface_material::GlobalSurfaceStyle;
use crate::tokens::{
    APPS_LAUNCHER_CHIPS_HEIGHT_DIP, APPS_LAUNCHER_GRID_COLUMNS, APPS_LAUNCHER_HEIGHT_DIP,
    APPS_LAUNCHER_MAX_RECENT, APPS_LAUNCHER_PADDING_DIP, APPS_LAUNCHER_RECENT_SECTION_HEIGHT_DIP,
    APPS_LAUNCHER_SEARCH_HEIGHT_DIP, APPS_LAUNCHER_SECTION_HEADER_HEIGHT_DIP,
    APPS_LAUNCHER_TILE_GAP_DIP, APPS_LAUNCHER_TILE_HEIGHT_DIP, APPS_LAUNCHER_WIDTH_DIP,
    POPOVER_SHADOW_MARGIN_DIP, START_MENU_FOOTER_HEIGHT_DIP,
};

use super::model::{
    AppsLauncherCallbacks, AppsLauncherCategory, AppsLauncherItem, LauncherSortMode,
    StartMenuViewMode, StartSearchItem, StartSearchScope,
};
use crate::apps_launcher_classic::{EditHandler, Tile};
use super::scrollbar::{
    compute_scrollbar_thumb_metrics, first_visible_item_index_for_offset, scrollbar_thumb_color,
    scrollbar_thumb_rect_for, scrollbar_track_color,
};

/// Active pointer drag state inside the Floating Apps Launcher tile grid.
#[derive(Clone, Debug)]
pub struct FloatingTileDrag {
    pub index: usize,
    pub in_folder: bool,
    pub is_background: bool,
    pub start: [f32; 2],
    pub point: [f32; 2],
    pub start_scroll_y: f32,
    pub moving: bool,
}

/// Complete state owned by the floating frosted-glass Apps Launcher Rune window.
pub struct AppsLauncherState {
    pub classic: Option<crate::apps_launcher_classic::ClassicState>,
    pub query: TextEdit,
    pub selected_category: AppsLauncherCategory,
    pub all_apps: Vec<AppsLauncherItem>,
    pub filtered_apps: Option<Vec<AppsLauncherItem>>,
    pub recent_apps: Vec<AppsLauncherItem>,
    pub selected_index: usize,
    /// Only draws the keyboard-selection ring after Arrow-key navigation so scrolling never
    /// flashes or bolds tiles under a stationary pointer.
    pub keyboard_nav_active: bool,
    pub scroll_offset_y: f32,
    pub dark: bool,
    pub is_open: bool,
    pub hide_labels: bool,
    /// Mirrors Dock's icon mask setting (`false` default = native icons, `true` = squircle tile mask).
    pub icon_tiles: bool,
    pub search_bottom: bool,
    pub allow_folders: bool,
    pub vertical_pages:bool,
    pub show_shortcut:bool,
    pub reduce_motion: bool,
    pub reduce_transparency: bool,
    pub surface_style: GlobalSurfaceStyle,
    pub motion_config: MotionConfig,
    pub locale: UiLocale,
    pub shadow_margin_dip: f32,
    /// When `true`, [`Self::visible_apps`] renders `filtered_apps` directly (populated externally
    /// by `SpotlightIndexer::search_launcher_apps_localized`); when `false`, filters `all_apps` locally.
    pub external_filtering: bool,
    pub context_menu_app_id: Option<String>,
    pub context_menu_anchor_dip: [f32; 2],
    pub editing: bool,
    pub toolbar_menu_open: bool,
    pub power_menu_open: bool,
    pub user_name: String,
    pub user_avatar: Option<Pixels>,
    pub renaming_app: Option<(String, TextEdit)>,
    pub sort_mode: LauncherSortMode,
    /// Nano Start Menu browsing layout (`Grid` / `Grouped` / `List`).
    pub view_mode: StartMenuViewMode,
    /// When browsing in `Grouped` view, optional expanded category folder showing all its apps.
    pub expanded_category_group: Option<AppsLauncherCategory>,
    pub(crate) closing_category_group: Option<AppsLauncherCategory>,
    pub(crate) group_folder_anim: AnalyticSpring1D,
    pub(crate) group_folder_origin_offset: [f32; 2],
    pub(crate) last_group_folder_poll_at: Option<f64>,
    pub(crate) group_folder_live_opacity: Live<f32>,
    pub(crate) group_folder_live_scale: Live<f32>,
    pub(crate) group_folder_live_offset: Live<[f32; 2]>,
    pub(crate) group_folder_backdrop_live_opacity: Live<f32>,
    pub(crate) group_grid_live_opacity: Live<f32>,
    pub(crate) group_grid_live_scale: Live<f32>,
    /// Rich unified local search results for the Nano Start Menu (Apps, Files, Settings, Commands, Calc).
    pub start_search_results: Vec<StartSearchItem>,
    pub start_search_scope: StartSearchScope,
    pub start_search_selected: usize,
    /// `true` = continuous scrolling mode, `false` = paged mode.
    pub scroll_mode: bool,
    pub floating_tiles: Vec<Tile>,
    pub floating_edit: Option<EditHandler>,
    pub floating_folder: Option<usize>,
    pub floating_folder_title: TextEdit,
    pub floating_page: usize,
    pub floating_swipe_offset: f32,
    pub floating_drag: Option<FloatingTileDrag>,
    pub floating_long_press: Option<(f64, usize)>,
    pub floating_entered_edit: bool,
    pub callbacks: AppsLauncherCallbacks,
    pub(crate) open_generation: u64,
    pub(crate) open_anim: AnalyticSpring1D,
    pub(crate) closing: bool,
    pub(crate) last_open_poll_at: Option<f64>,
    pub(crate) last_reported_open_progress: f32,
    pub(crate) enter_scale: Live<f32>,
    pub(crate) enter_opacity: Live<f32>,
    pub(super) live_scroll_pos: Arc<Mutex<ScrollPos>>,
    pub(super) last_reported_vis_idx: Arc<AtomicUsize>,
    pub(super) scrollbar_hovered: Arc<AtomicBool>,
    pub(super) scrollbar_dragging: Arc<AtomicBool>,
    pub(super) scrollbar_grab_y_dip: f32,
    pub(super) scrollbar_thumb_rect: Live<[f32; 4]>,
    pub(super) scrollbar_thumb_fill: Live<Color>,
    pub(super) scrollbar_track_fill: Live<Color>,
    pub(super) scrollbar_opacity: Live<f32>,
    pub(super) visible_row_range: (usize, usize),
    pub(crate) app_index_by_id: HashMap<String, usize>,
}

impl Default for AppsLauncherState {
    fn default() -> Self {
        Self::new(AppsLauncherCallbacks::default())
    }
}

impl AppsLauncherState {
    /// Creates a new `AppsLauncherState` with an immediately focused search field and `20 DIP`
    /// outer shadow margin.
    pub fn new(callbacks: AppsLauncherCallbacks) -> Self {
        let mut query = TextEdit::new("");
        query.focused = true;
        Self {
            classic: None,
            query,
            selected_category: AppsLauncherCategory::All,
            all_apps: Vec::new(),
            filtered_apps: None,
            recent_apps: Vec::new(),
            selected_index: 0,
            keyboard_nav_active: false,
            scroll_offset_y: 0.0,
            dark: true,
            is_open: true,
            hide_labels:false,
            icon_tiles: false,
            search_bottom:false,
            allow_folders:true,
            vertical_pages:false,
            show_shortcut:false,
            reduce_motion: false,
            reduce_transparency: false,
            surface_style: GlobalSurfaceStyle::default(),
            motion_config: MotionConfig::default(),
            locale: UiLocale::default(),
            shadow_margin_dip: POPOVER_SHADOW_MARGIN_DIP,
            external_filtering: false,
            context_menu_app_id: None,
            context_menu_anchor_dip: [0.0, 0.0],
            editing: false,
            toolbar_menu_open: false,
            power_menu_open: false,
            user_name: String::from("User"),
            user_avatar: None,
            renaming_app: None,
            sort_mode: LauncherSortMode::Manual,
            view_mode: StartMenuViewMode::Grid,
            expanded_category_group: None,
            closing_category_group: None,
            group_folder_anim: AnalyticSpring1D::normalized(0.0),
            group_folder_origin_offset: [0.0, 0.0],
            last_group_folder_poll_at: None,
            group_folder_live_opacity: Live::new(0.0),
            group_folder_live_scale: Live::new(0.24),
            group_folder_live_offset: Live::new([0.0, 0.0]),
            group_folder_backdrop_live_opacity: Live::new(0.0),
            group_grid_live_opacity: Live::new(1.0),
            group_grid_live_scale: Live::new(1.0),
            start_search_results: Vec::new(),
            start_search_scope: StartSearchScope::All,
            start_search_selected: 0,
            scroll_mode: false,
            floating_tiles: Vec::new(),
            floating_edit: None,
            floating_folder: None,
            floating_folder_title: TextEdit::new(""),
            floating_page: 0,
            floating_swipe_offset: 0.0,
            floating_drag: None,
            floating_long_press: None,
            floating_entered_edit: false,
            callbacks,
            open_generation: 0,
            open_anim: AnalyticSpring1D::normalized(1.0),
            closing: false,
            last_open_poll_at: None,
            last_reported_open_progress: 1.0,
            enter_scale: Live::new(1.0),
            enter_opacity: Live::new(1.0),
            live_scroll_pos: Arc::new(Mutex::new(ScrollPos::default())),
            last_reported_vis_idx: Arc::new(AtomicUsize::new(0)),
            scrollbar_hovered: Arc::new(AtomicBool::new(false)),
            scrollbar_dragging: Arc::new(AtomicBool::new(false)),
            scrollbar_grab_y_dip: 0.0,
            scrollbar_thumb_rect: Live::new([0.0; 4]),
            scrollbar_thumb_fill: Live::new(scrollbar_thumb_color(true, false, false)),
            scrollbar_track_fill: Live::new(Color::TRANSPARENT),
            scrollbar_opacity: Live::new(0.0),
            visible_row_range: (0, 6),
            app_index_by_id: HashMap::new(),
        }
    }

    /// Returns the logical `(width_dip, height_dip)` of the frosted-glass Apps card itself.
    #[inline]
    pub const fn card_size_dip(&self) -> (f32, f32) {
        (APPS_LAUNCHER_WIDTH_DIP, APPS_LAUNCHER_HEIGHT_DIP)
    }

    /// Returns the full host-window logical `(width_dip, height_dip)` including symmetric
    /// [`Self::shadow_margin_dip`] headroom on every side.
    #[inline]
    pub fn window_size_dip(&self) -> (f32, f32) {
        let m = self.shadow_margin_dip.max(0.0);
        (
            APPS_LAUNCHER_WIDTH_DIP + 2.0 * m,
            APPS_LAUNCHER_HEIGHT_DIP + 2.0 * m,
        )
    }

    /// Configures the transparent outer shadow margin (in DIPs, `>= 20.0 DIP` recommended).
    pub fn set_shadow_margin_dip(&mut self, margin_dip: f32) {
        self.shadow_margin_dip = if margin_dip.is_finite() {
            margin_dip.max(0.0)
        } else {
            0.0
        };
    }

    /// Updates the active display locale.
    pub fn set_locale(&mut self, locale: UiLocale) {
        self.locale = locale;
    }

    /// Updates `reduce_motion` and immediately snaps any spatial scale to `1.0` when enabled.
    pub fn set_reduce_motion(&mut self, reduce_motion: bool) {
        self.reduce_motion = reduce_motion;
        if reduce_motion {
            self.enter_scale.snap(1.0);
        }
    }

    /// Updates `reduce_transparency` (Windows Transparency Effects Off / High Contrast).
    pub fn set_reduce_transparency(&mut self, reduce_transparency: bool) {
        self.reduce_transparency = reduce_transparency;
    }

    /// Updates the 3-tier [`MotionConfig`] controlling Reduce Motion opacity fade timing.
    pub fn set_motion_config(&mut self, cfg: MotionConfig) {
        self.motion_config = cfg;
    }

    /// Returns the current search query text.
    #[inline]
    pub fn query_text(&self) -> &str {
        &self.query.text
    }

    /// Replaces the full application catalog snapshot (from `SpotlightIndexer::list_apps_snapshot`).
    pub fn set_all_apps(&mut self, mut apps: Vec<AppsLauncherItem>) {
        for item in &mut apps {
            if item.search_blob_lower.is_empty() {
                item.rebuild_search_blob();
            }
        }
        self.all_apps = apps;
        self.rebuild_app_index();
        self.clamp_selection_and_scroll();
    }

    pub(crate) fn rebuild_app_index(&mut self) {
        self.app_index_by_id.clear();
        self.app_index_by_id.reserve(self.all_apps.len());
        for (idx, item) in self.all_apps.iter().enumerate() {
            self.app_index_by_id.insert(item.id.clone(), idx);
        }
    }

    #[inline]
    pub(crate) fn app_by_id(&self, id: &str) -> Option<&AppsLauncherItem> {
        if let Some(&idx) = self.app_index_by_id.get(id)
            && let Some(item) = self.all_apps.get(idx)
            && item.id == id
        {
            return Some(item);
        }
        self.all_apps.iter().find(|item| item.id == id)
    }

    /// Replaces the externally ranked filtered application list (from `SpotlightIndexer::search_apps_localized`)
    /// and switches [`Self::external_filtering`] to `true`.
    pub fn set_filtered_apps(&mut self, mut apps: Vec<AppsLauncherItem>) {
        for item in &mut apps {
            if item.search_blob_lower.is_empty() {
                item.rebuild_search_blob();
            }
        }
        self.external_filtering = true;
        self.filtered_apps = Some(apps);
        self.clamp_selection_and_scroll();
    }

    /// Replaces the Recently Launched row (capped at `APPS_LAUNCHER_MAX_RECENT = 6`).
    pub fn set_recent_apps(&mut self, mut recent: Vec<AppsLauncherItem>) {
        recent.truncate(APPS_LAUNCHER_MAX_RECENT);
        self.recent_apps = recent;
        self.clamp_selection_and_scroll();
    }

    /// Synchronizes `is_pinned` flags across `all_apps`, `filtered_apps`, and `recent_apps`
    /// without resetting search text, scroll offset, or selection.
    pub fn set_pinned_app_ids(&mut self, pinned_ids: &HashSet<String>) {
        let sync_slice = |items: &mut [AppsLauncherItem]| {
            for item in items {
                item.is_pinned = pinned_ids.contains(&item.id);
            }
        };
        sync_slice(&mut self.all_apps);
        if let Some(ref mut filtered) = self.filtered_apps {
            sync_slice(filtered);
        }
        sync_slice(&mut self.recent_apps);
    }

    /// Hydrates a lazily decoded straight-alpha RGBA8 icon into every matching entry across
    /// `all_apps`, `filtered_apps`, and `recent_apps`, sharing one uploaded `Pixels`/`MipmapIconHandle`
    /// pair across all matching lists with zero redundant `rgba.clone()` or uploads.
    /// Returns `true` if any item matched.
    pub fn update_app_icon_rgba(
        &mut self,
        app_id: &str,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> bool {
        let has_match = self.all_apps.iter().any(|item| item.id == app_id)
            || self
                .filtered_apps
                .as_ref()
                .is_some_and(|items| items.iter().any(|item| item.id == app_id))
            || self.recent_apps.iter().any(|item| item.id == app_id);
        if !has_match {
            return false;
        }
        let shared_pixels = rune::Pixels::new();
        let shared_gpu = MipmapIconHandle::new();
        let loaded = crate::state::load_straight_rgba_synced(
            &shared_pixels,
            &shared_gpu,
            width,
            height,
            rgba,
        );
        if loaded {
            let apply = |items: &mut [AppsLauncherItem]| {
                for item in items.iter_mut().filter(|item| item.id == app_id) {
                    item.icon = shared_pixels.clone();
                    item.gpu_icon = shared_gpu.clone();
                    item.has_icon = true;
                }
            };
            apply(&mut self.all_apps);
            if let Some(ref mut filtered) = self.filtered_apps {
                apply(filtered);
            }
            apply(&mut self.recent_apps);
        }
        true
    }

    /// Hydrates a batch of lazily decoded straight-alpha RGBA8 icons in a single UI update pass.
    /// Returns the number of updates that matched at least one tile.
    pub fn update_app_icons_batch(
        &mut self,
        updates: Vec<(String, u32, u32, Vec<u8>)>,
    ) -> usize {
        let mut applied = 0usize;
        for (app_id, width, height, rgba) in updates {
            if self.update_app_icon_rgba(&app_id, width, height, rgba) {
                applied += 1;
            }
        }
        applied
    }

    /// Hydrates prebuilt GPU icon handles (mipmaps generated off the UI thread) into every
    /// matching tile across `all_apps`, `filtered_apps`, and `recent_apps` in O(tiles).
    /// Returns the number of updates that matched at least one tile.
    pub fn update_app_icon_handles_batch(&mut self, updates: Vec<(String, MipmapIconHandle)>) -> usize {
        let mut applied = 0usize;
        for (app_id, handle) in updates {
            let mut matched = false;
            let mut adopt = |items: &mut [AppsLauncherItem]| {
                for item in items.iter_mut().filter(|item| item.id == app_id) {
                    item.set_gpu_icon(handle.clone());
                    matched = true;
                }
            };
            adopt(&mut self.all_apps);
            if let Some(ref mut filtered) = self.filtered_apps {
                adopt(filtered);
            }
            adopt(&mut self.recent_apps);
            for item in self
                .start_search_results
                .iter_mut()
                .filter(|item| item.id == app_id)
            {
                item.set_gpu_icon(handle.clone());
                matched = true;
            }
            if matched {
                applied += 1;
            }
        }
        applied
    }

    /// Returns the 0-based index of the first grid item currently visible in the scrolled viewport.
    #[inline]
    pub fn first_visible_item_index(&self) -> usize {
        first_visible_item_index_for_offset(self.current_scroll_offset_y())
    }

    /// Returns the live native scroll offset reported by Rune (or the tracked `scroll_offset_y`
    /// before the first native layout pass).
    #[inline]
    pub fn current_scroll_offset_y(&self) -> f32 {
        let live_y = self
            .live_scroll_pos
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .offset[1];
        if live_y > 0.0 {
            live_y
        } else {
            self.scroll_offset_y.max(0.0)
        }
    }

    pub(super) fn notify_visible_range_changed(&self) {
        let idx = self.first_visible_item_index();
        self.last_reported_vis_idx.store(idx, Ordering::Relaxed);
        if let Some(cb) = &self.callbacks.on_visible_range_change {
            cb(idx);
        }
    }

    pub(super) fn reset_scroll_tracking(&mut self) {
        self.scroll_offset_y = 0.0;
        self.visible_row_range = (0, 6);
        self.keyboard_nav_active = false;
        self.scrollbar_hovered.store(false, Ordering::Relaxed);
        self.scrollbar_dragging.store(false, Ordering::Relaxed);
        self.scrollbar_grab_y_dip = 0.0;
        self.last_reported_vis_idx.store(0, Ordering::Relaxed);
        if let Ok(mut pos) = self.live_scroll_pos.lock() {
            pos.offset = [0.0, 0.0];
        }
        self.sync_scrollbar_visuals(true);
    }

    pub(super) fn sync_scrollbar_visuals(&self, instant: bool) {
        let hovered = self.scrollbar_hovered.load(Ordering::Relaxed);
        let dragging = self.scrollbar_dragging.load(Ordering::Relaxed);
        let active = hovered || dragging;
        let thumb_color = scrollbar_thumb_color(self.dark, hovered, dragging);
        let track_color = scrollbar_track_color(self.dark, active);
        if instant {
            self.scrollbar_thumb_fill.snap(thumb_color);
            self.scrollbar_track_fill.snap(track_color);
        } else {
            self.scrollbar_thumb_fill.set(thumb_color);
            self.scrollbar_track_fill.set(track_color);
        }
        let pos = self.effective_scroll_pos();
        if let Some((top, h, _)) =
            compute_scrollbar_thumb_metrics(pos, SCROLLBAR_INSET_DIP, SCROLLBAR_MIN_THUMB_DIP)
        {
            let rect = scrollbar_thumb_rect_for(top, h, active);
            if instant {
                self.scrollbar_thumb_rect.snap(rect);
                self.scrollbar_opacity.snap(1.0);
            } else {
                self.scrollbar_thumb_rect.set(rect);
                self.scrollbar_opacity.set(1.0);
            }
        } else {
            self.scrollbar_opacity.snap(0.0);
            self.scrollbar_thumb_rect.snap([0.0; 4]);
        }
    }

    pub(super) fn effective_scroll_pos(&self) -> ScrollPos {
        let live = *self
            .live_scroll_pos
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if live.drawn[1] > 1.0 || live.viewport[1] > 1.0 {
            live
        } else {
            let vp_h = self.grid_viewport_height_dip();
            let max_y = self.max_scroll_offset_y();
            let mut fallback = ScrollPos::default();
            fallback.offset = [0.0, self.scroll_offset_y.clamp(0.0, max_y)];
            fallback.max = [0.0, max_y];
            fallback.viewport = [APPS_LAUNCHER_WIDTH_DIP - APPS_LAUNCHER_PADDING_DIP * 2.0, vp_h];
            fallback.drawn = fallback.viewport;
            fallback
        }
    }

    /// Resets transient search/category/scroll/menu state, bumps `open_generation` for clean
    /// remount across `release_gpu_when_closed()`, and arms entrance transition (`Reduce Motion`
    /// collapses scale to `1.0` with `<= 80 ms` pure opacity fade).
    pub fn reset_for_open(&mut self) {
        self.query.clear();
        self.query.focused = true;
        self.selected_category = AppsLauncherCategory::All;
        self.filtered_apps = None;
        self.selected_index = 0;
        self.context_menu_app_id = None;
        self.editing = false;
        self.toolbar_menu_open = false;
        self.power_menu_open = false;
        self.renaming_app = None;
        self.reset_group_folder_immediate();
        self.start_search_results.clear();
        self.start_search_scope = StartSearchScope::All;
        self.start_search_selected = 0;
        self.floating_folder = None;
        self.floating_drag = None;
        self.floating_long_press = None;
        self.floating_entered_edit = false;
        self.floating_page = 0;
        self.floating_swipe_offset = 0.0;
        self.reset_scroll_tracking();
        self.is_open = true;
        self.closing = false;
        self.last_open_poll_at = None;
        self.open_generation = self.open_generation.wrapping_add(1);
        self.open_anim.snap(0.0);
        self.open_anim.retarget(1.0);
        self.sync_open_live(false);
    }

    /// Updates the global surface material style (Liquid Glass vs Frosted, Clear/Tinted, blur).
    pub fn set_surface_style(&mut self, style: GlobalSurfaceStyle) {
        self.surface_style = style;
    }

    /// Arms a snappy, clearly animated Frame 0 entrance for fullscreen Launchpad (`0.08 -> 1.0`).
    pub fn arm_classic_fast_enter(&mut self) {
        self.closing = false;
        self.last_open_poll_at = None;
        self.open_anim.snap(0.0);
        self.open_anim.retarget(1.0);
        self.sync_open_live(true);
    }

    /// Starts the fast Launchpad close animation (`1.0 -> 0.0`). Returns `true` when animating out.
    pub fn begin_close_animation(&mut self) -> bool {
        if !self.is_open && !self.closing {
            return false;
        }
        self.closing = true;
        self.context_menu_app_id = None;
        self.toolbar_menu_open = false;
        self.power_menu_open = false;
        self.renaming_app = None;
        self.last_open_poll_at = None;
        self.open_anim.retarget(0.0);
        true
    }

    /// Cancels an in-flight close animation and smoothly reverses back toward `1.0`.
    pub fn resume_open_from_closing(&mut self) {
        self.closing = false;
        self.is_open = true;
        self.last_open_poll_at = None;
        self.open_anim.retarget(1.0);
        self.sync_open_live(self.classic.is_some());
    }

    /// Synchronizes `enter_opacity` and `enter_scale` Live handles from `open_anim.pos`.
    pub(crate) fn sync_open_live(&mut self, is_classic: bool) {
        let p = self.open_anim.pos.clamp(0.0, 1.0);
        let init_scale = if self.reduce_motion {
            1.0
        } else if is_classic {
            LAUNCHPAD_ENTER_INITIAL_SCALE
        } else {
            PANEL_POP_INITIAL_SCALE
        };
        let init_alpha = if self.is_open && !self.closing && is_classic {
            if self.reduce_motion {
                0.35
            } else {
                LAUNCHPAD_ENTER_INITIAL_OPACITY
            }
        } else {
            0.0
        };
        self.enter_scale.snap(init_scale + (1.0 - init_scale) * p);
        self.enter_opacity.snap(init_alpha + (1.0 - init_alpha) * p);
    }

    /// Marks the Apps Launcher closed and clears transient menu/search state.
    pub fn close(&mut self) {
        self.classic = None;
        self.query.clear();
        self.context_menu_app_id = None;
        self.editing = false;
        self.toolbar_menu_open = false;
        self.power_menu_open = false;
        self.renaming_app = None;
        self.reset_group_folder_immediate();
        self.start_search_results.clear();
        self.start_search_scope = StartSearchScope::All;
        self.start_search_selected = 0;
        self.floating_folder = None;
        self.floating_drag = None;
        self.floating_long_press = None;
        self.floating_entered_edit = false;
        self.floating_swipe_offset = 0.0;
        self.selected_index = 0;
        self.reset_scroll_tracking();
        self.is_open = false;
        self.closing = false;
        self.last_open_poll_at = None;
        self.open_anim.snap(0.0);
        self.last_reported_open_progress = 0.0;
        self.sync_open_live(false);
    }

    /// Immediately settles entrance scale and opacity to `1.0` for deterministic headless snapshots.
    pub fn snap_open_settled(&mut self) {
        self.is_open = true;
        self.closing = false;
        self.last_open_poll_at = None;
        self.open_anim.snap(1.0);
        self.last_reported_open_progress = 1.0;
        self.enter_scale.snap(1.0);
        self.enter_opacity.snap(1.0);
        if let Some(classic) = &mut self.classic {
            classic.snap_settled();
        }
        if self.expanded_category_group.is_some() {
            self.group_folder_anim.snap(1.0);
            self.closing_category_group = None;
        } else {
            self.group_folder_anim.snap(0.0);
            self.closing_category_group = None;
        }
        self.last_group_folder_poll_at = None;
        self.sync_group_folder_live();
        self.sync_scrollbar_visuals(true);
    }

    /// Opens a category folder in `Grouped` view with the exact Launchpad spring zoom animation
    /// originating from `origin_offset` relative to the Start Menu card center.
    pub fn open_category_group(&mut self, cat: AppsLauncherCategory, origin_offset: [f32; 2]) {
        self.expanded_category_group = Some(cat);
        self.closing_category_group = None;
        self.group_folder_origin_offset = origin_offset;
        self.last_group_folder_poll_at = None;
        self.context_menu_app_id = None;
        self.toolbar_menu_open = false;
        self.power_menu_open = false;
        self.group_folder_anim.snap(0.0);
        self.group_folder_anim.retarget(1.0);
        self.sync_group_folder_live();
    }

    /// Closes the expanded category folder in `Grouped` view with Launchpad reverse-zoom animation.
    pub fn close_category_group(&mut self) {
        if let Some(active) = self.expanded_category_group.take() {
            self.closing_category_group = Some(active);
            self.last_group_folder_poll_at = None;
            self.group_folder_anim.retarget(0.0);
            self.sync_group_folder_live();
        }
    }

    /// Resets any open/closing category folder immediately without animation.
    pub(crate) fn reset_group_folder_immediate(&mut self) {
        self.expanded_category_group = None;
        self.closing_category_group = None;
        self.group_folder_origin_offset = [0.0, 0.0];
        self.last_group_folder_poll_at = None;
        self.group_folder_anim.snap(0.0);
        self.sync_group_folder_live();
    }

    /// Synchronizes GPU `Live` handles for Start Menu grouped folder zoom/fade (identical curve to
    /// Launchpad `ClassicState::sync_folder_live`).
    #[inline]
    pub(crate) fn sync_group_folder_live(&self) {
        let progress = self.group_folder_anim.pos.clamp(0.0, 1.0);
        let (scale, offset, grid_scale) = if self.reduce_motion {
            (1.0, [0.0, 0.0], 1.0)
        } else {
            let inv = 1.0 - progress;
            (
                0.24 + 0.76 * progress,
                [
                    self.group_folder_origin_offset[0] * inv,
                    self.group_folder_origin_offset[1] * inv,
                ],
                1.0 + 0.035 * progress,
            )
        };
        let folder_alpha = (progress * 1.45).clamp(0.0, 1.0);
        let grid_alpha = (1.0 - progress * 1.35).clamp(0.0, 1.0);
        self.group_folder_live_opacity.snap(folder_alpha);
        self.group_folder_live_scale.snap(scale);
        self.group_folder_live_offset.snap(offset);
        self.group_folder_backdrop_live_opacity.snap(progress);
        self.group_grid_live_opacity.snap(grid_alpha);
        self.group_grid_live_scale.snap(grid_scale);
    }

    pub(crate) fn dispatch_query_or_category_change(&mut self) {
        if self.classic.is_none() && let Some(cb) = self.callbacks.on_start_search_sync.clone() {
            if self.query.text.trim().is_empty() {
                self.start_search_results.clear();
                self.start_search_scope = StartSearchScope::All;
                self.start_search_selected = 0;
            } else {
                self.start_search_results = cb(&self.query.text);
                self.start_search_selected = 0;
            }
        }
        if let Some(cb) = self.callbacks.on_query_or_category_change_sync.clone() {
            let items = cb(&self.query.text, self.selected_category);
            self.set_filtered_apps(items);
        } else if let Some(cb) = &self.callbacks.on_query_or_category_change {
            cb(&self.query.text, self.selected_category);
        }
    }

    /// Updates the search query, resets scroll & selection, dismisses any tile context menu, and
    /// notifies `on_query_or_category_change_sync` / `on_query_or_category_change`.
    pub fn set_query(&mut self, value: impl Into<String>) {
        self.query.replace_text(value);
        self.query.focused = true;
        self.selected_index = 0;
        self.context_menu_app_id = None;
        self.editing = false;
        self.toolbar_menu_open = false;
        self.power_menu_open = false;
        self.renaming_app = None;
        self.reset_group_folder_immediate();
        self.start_search_results.clear();
        self.start_search_scope = StartSearchScope::All;
        self.start_search_selected = 0;
        self.floating_folder = None;
        self.floating_drag = None;
        self.floating_long_press = None;
        self.floating_entered_edit = false;
        self.floating_page = 0;
        self.floating_swipe_offset = 0.0;
        self.reset_scroll_tracking();
        self.dispatch_query_or_category_change();
    }

    /// Switches the active category filter chip, resets scroll & selection, dismisses any tile
    /// context menu, keeps search focus active for immediate typing/Escape, and notifies
    /// `on_query_or_category_change_sync` / `on_query_or_category_change`.
    pub fn set_category(&mut self, category: AppsLauncherCategory) {
        self.selected_category = category;
        self.query.focused = true;
        self.selected_index = 0;
        self.context_menu_app_id = None;
        self.editing = false;
        self.toolbar_menu_open = false;
        self.power_menu_open = false;
        self.renaming_app = None;
        self.reset_group_folder_immediate();
        self.start_search_results.clear();
        self.start_search_scope = StartSearchScope::All;
        self.start_search_selected = 0;
        self.floating_folder = None;
        self.floating_drag = None;
        self.floating_long_press = None;
        self.floating_entered_edit = false;
        self.floating_page = 0;
        self.floating_swipe_offset = 0.0;
        self.reset_scroll_tracking();
        self.dispatch_query_or_category_change();
    }

    /// Returns `true` when the dedicated Recently Launched row is visible (empty query, `All`
    /// category selected, and at least one recent launch recorded).
    #[inline]
    pub fn should_show_recent_row(&self) -> bool {
        self.query.text.trim().is_empty()
            && self.selected_category == AppsLauncherCategory::All
            && !self.recent_apps.is_empty()
    }

    /// Returns the currently visible application tiles in display order.
    ///
    /// When [`Self::external_filtering`] is `true` and [`Self::filtered_apps`] is `Some`, returns
    /// those pre-ranked items directly; otherwise filters [`Self::all_apps`] locally (non-empty
    /// search queries override category filtering across all installed apps per spec).
    pub fn visible_apps(&self) -> Vec<&AppsLauncherItem> {
        if self.external_filtering
            && let Some(ref filtered) = self.filtered_apps
        {
            return filtered.iter().collect();
        }
        let q = self.query.text.trim().to_ascii_lowercase();
        self.all_apps
            .iter()
            .filter(|item| {
                if !q.is_empty() {
                    item.matches_lowercase_query(&q)
                } else {
                    self.selected_category == AppsLauncherCategory::All
                        || item.category == self.selected_category
                }
            })
            .collect()
    }

    /// Available logical viewport height (DIPs) for the scrollable application grid inside the card.
    pub fn grid_viewport_height_dip(&self) -> f32 {
        let mut used = APPS_LAUNCHER_PADDING_DIP * 2.0
            + APPS_LAUNCHER_SEARCH_HEIGHT_DIP
            + 8.0
            + APPS_LAUNCHER_CHIPS_HEIGHT_DIP
            + 8.0
            + APPS_LAUNCHER_SECTION_HEADER_HEIGHT_DIP
            + 6.0
            + START_MENU_FOOTER_HEIGHT_DIP
            + 8.0;
        if self.should_show_recent_row() {
            used += APPS_LAUNCHER_RECENT_SECTION_HEIGHT_DIP + 10.0;
        }
        (APPS_LAUNCHER_HEIGHT_DIP - used).max(APPS_LAUNCHER_TILE_HEIGHT_DIP)
    }

    /// Total logical content height (DIPs) of the visible multi-column application grid.
    pub fn grid_content_height_dip(&self) -> f32 {
        let count = self.visible_apps_count();
        if count == 0 {
            return 0.0;
        }
        let rows = count.div_ceil(APPS_LAUNCHER_GRID_COLUMNS);
        (rows as f32) * APPS_LAUNCHER_TILE_HEIGHT_DIP
            + (rows.saturating_sub(1) as f32) * APPS_LAUNCHER_TILE_GAP_DIP
    }

    #[inline]
    pub(super) fn visible_apps_count(&self) -> usize {
        if self.external_filtering
            && let Some(ref filtered) = self.filtered_apps
        {
            return filtered.len();
        }
        let q = self.query.text.trim().to_ascii_lowercase();
        if q.is_empty() && self.selected_category == AppsLauncherCategory::All {
            return self.all_apps.len();
        }
        self.all_apps
            .iter()
            .filter(|item| {
                if !q.is_empty() {
                    item.matches_lowercase_query(&q)
                } else {
                    item.category == self.selected_category
                }
            })
            .count()
    }

    pub(super) fn compute_virtual_row_window(&self, total_rows: usize) -> (usize, usize) {
        if total_rows == 0 {
            return (0, 0);
        }
        let stride = (APPS_LAUNCHER_TILE_HEIGHT_DIP + APPS_LAUNCHER_TILE_GAP_DIP).max(1.0);
        let scroll_y = self.current_scroll_offset_y();
        let vp_h = self.grid_viewport_height_dip();
        let mut first = (scroll_y / stride).floor().max(0.0) as usize;
        first = first.saturating_sub(2).min(total_rows - 1);
        let mut last = ((scroll_y + vp_h) / stride).ceil().max(0.0) as usize;
        last = (last + 2).min(total_rows - 1).max(first);
        if self.keyboard_nav_active {
            let sel_row = (self.selected_index / APPS_LAUNCHER_GRID_COLUMNS).min(total_rows - 1);
            first = first.min(sel_row);
            last = last.max(sel_row);
        }
        (first, last)
    }

    pub(super) fn sync_virtual_row_window(&mut self) -> bool {
        let total_rows = self.visible_apps_count().div_ceil(APPS_LAUNCHER_GRID_COLUMNS);
        let next = self.compute_virtual_row_window(total_rows);
        if next != self.visible_row_range {
            self.visible_row_range = next;
            true
        } else {
            false
        }
    }
}
