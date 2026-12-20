//! Lazy floating right-docked Liquid Glass screenshot history rail host.
//!
//! Positions a narrow rounded floating window on the right edge of the cursor's monitor, spanning
//! vertically from just below the top MenuBar to just above the bottom Dock. Supports folding
//! annotated derivative images under their parent capture (default) or displaying them directly in
//! chronological order when `NanoShotPreferences::history_show_annotated_directly` is enabled.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rune::{
    App, AppHandle, AppSpec, Cx, El, Key, KeyEvent, Spring, Tx, WindowHandle, WindowOptions,
    WindowSpec, el,
};
use shell_capture::{
    ColorHistoryStore, HistoryRecord, RgbaBuffer, ShotHistoryStore, composite_annotations,
    copy_image_to_clipboard, copy_text_to_clipboard, parse_hex_color, render_color_swatch_card,
    run_custom_send_command, save_image_to_file,
};
use shell_compositor::{
    BackdropRegion, BackdropStyle, HostBackdropController, RectPx, configure_spotlight_window,
    show_spotlight_window,
};
use shell_ui::shot::{
    HISTORY_RAIL_RADIUS_DIP, HISTORY_RAIL_WIDTH_DIP, ShotHistoryCallbacks, ShotHistoryItemView,
    ShotHistoryState, shot_history_view,
};
use shell_ui::{DOCK_BOTTOM_MARGIN_DIP, GlobalSurfaceStyle, MENUBAR_HEIGHT_DIP, UiLocale};
use shell_win32::{MonitorTopology, NanoShotPreferences, get_cursor_pos_px};

use crate::app::bootstrap::extract_win32_hwnd;
use crate::os_services::live_window_capture::dock::worker::BackdropCapture;
use crate::os_services::thread_pool::submit_mta;
use crate::state::ShellRuntime;

use super::capture_bridge::{
    ShotImageWithItemsCallback, export_options_from_prefs, rgba_buffer_to_pixels,
};

const HISTORY_RAIL_MARGIN_RIGHT_DIP: f32 = 12.0;
const HISTORY_RAIL_TOP_GAP_DIP: f32 = 10.0;
const HISTORY_RAIL_BOTTOM_GAP_DIP: f32 = 12.0;
const HISTORY_RAIL_MIN_HEIGHT_DIP: f32 = 320.0;
const DOCK_PILL_VERTICAL_PADDING_DIP: f32 = 16.0;

static HISTORY_WINDOW_GEN: AtomicU64 = AtomicU64::new(1);

/// Host callbacks connecting the History rail actions to `NanoShotController`.
#[derive(Clone)]
pub(crate) struct HistoryHostHooks {
    pub(crate) on_edit: ShotImageWithItemsCallback,
    pub(crate) on_pin: ShotImageWithItemsCallback,
    pub(crate) on_copy_done: Arc<dyn Fn(RgbaBuffer) + Send + Sync>,
    pub(crate) on_save_done: Arc<dyn Fn(RgbaBuffer, PathBuf) + Send + Sync>,
    pub(crate) read_prefs: Arc<dyn Fn() -> NanoShotPreferences + Send + Sync>,
}

struct HistoryRailGeometry {
    origin_px: (i32, i32),
    size_px: (u32, u32),
    size_dip: (f32, f32),
    dpi_scale: f32,
}

struct OpenHistoryWindow {
    hwnd: isize,
    window_handle: Option<WindowHandle>,
    app_handle: AppHandle<ShotHistoryState>,
    backdrop: Option<HostBackdropController>,
    capture: Option<BackdropCapture>,
    origin_px: (i32, i32),
    size_px: (u32, u32),
    size_dip: (f32, f32),
    dpi_scale: f32,
}

fn current_history_surface_style(runtime: &ShellRuntime) -> (GlobalSurfaceStyle, bool) {
    let store = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let s = store.settings();
    let style = GlobalSurfaceStyle::from_flags(
        s.preferences.frosted,
        s.glass_style == shell_win32::dock_store::GlassStyle::Tinted,
        s.preferences.effective_dock_blur(),
    );
    (style, s.dock_allow_screenshots)
}

fn sync_open_window_backdrop_and_capture(
    win: &mut OpenHistoryWindow,
    surface_style: GlobalSurfaceStyle,
    reduce_tp: bool,
    allow_screenshots: bool,
) {
    let want_liquid = !reduce_tp && surface_style.is_liquid_glass() && win.hwnd != 0;
    if want_liquid {
        let w_px = win.size_px.0 as i32;
        let h_px = win.size_px.1 as i32;
        let (ox, oy) = win.origin_px;
        if let Some(capture) = win.capture.as_mut() {
            capture.sync_with_lens(
                win.hwnd,
                (ox, oy),
                (w_px, h_px),
                Some([ox, oy, ox + w_px, oy + h_px]),
                true,
                allow_screenshots,
            );
        }
    } else if let Some(capture) = win.capture.as_mut() {
        capture.stop();
    }

    let Some(bd) = win.backdrop.as_mut() else {
        return;
    };
    if reduce_tp {
        let _ = bd.hide();
        return;
    }
    let scale = win.dpi_scale.max(0.5);
    let inset_dip = 0.5 / scale;
    let region = BackdropRegion::new(
        inset_dip,
        inset_dip,
        (win.size_dip.0 - 2.0 * inset_dip).max(0.0),
        (win.size_dip.1 - 2.0 * inset_dip).max(0.0),
        (HISTORY_RAIL_RADIUS_DIP - inset_dip).max(0.0),
    );
    let _ = bd.set_blur_sigma(shell_ui::dock::dock_frost_radius(surface_style.blur_percent) * 0.5);
    if let Err(err) = bd.update_region(region, scale) {
        shell_win32::log_warn(format!(
            "[nanoshot] history HostBackdrop update_region failed: {err}"
        ));
    }
}

/// Lazy host managing the floating right-docked Liquid Glass NanoShot history rail.
pub(crate) struct HistoryPanelHost {
    runtime: Arc<ShellRuntime>,
    hooks: HistoryHostHooks,
    open_window: Mutex<Option<OpenHistoryWindow>>,
}

impl HistoryPanelHost {
    pub(crate) fn new(runtime: Arc<ShellRuntime>, hooks: HistoryHostHooks) -> Arc<Self> {
        Arc::new(Self {
            runtime,
            hooks,
            open_window: Mutex::new(None),
        })
    }

    /// Toggles the floating History rail: closes it if already open, or opens & refreshes it.
    pub(crate) fn toggle_on_ui_thread(self: &Arc<Self>) {
        if self.focus_existing_if_open().is_some() {
            self.close();
        } else {
            self.open_on_ui_thread();
        }
    }

    /// Opens (or focuses & refreshes) the floating right-docked History rail on the Rune UI thread.
    pub(crate) fn open_on_ui_thread(self: &Arc<Self>) {
        if let Some(existing) = self.focus_existing_if_open() {
            existing.focus();
            self.sync_appearance_on_ui_thread();
            self.refresh_entries_async();
            return;
        }

        let geom = compute_right_rail_window_px(&self.runtime);
        let origin_px = geom.origin_px;
        let size_px = geom.size_px;
        let size_dip = geom.size_dip;
        let dpi_scale = geom.dpi_scale;
        let dark = self.runtime.effective_dark_theme();
        let reduce_tp = self.runtime.effective_reduce_transparency();
        let (surface_style, _allow_screenshots) = current_history_surface_style(&self.runtime);
        let locale = self.runtime.locale();
        let show_direct = (self.hooks.read_prefs)().history_show_annotated_directly;
        let callbacks = self.build_callbacks();

        let initial_state = ShotHistoryState {
            items: Vec::new(),
            color_history: Vec::new(),
            show_annotated_directly: show_direct,
            expanded_ids: Vec::new(),
            hovered_id: None,
            selected_id: None,
            menu_target_id: None,
            menu_pos_dip: (16.0, 56.0),
            last_pointer_dip: (16.0, 56.0),
            panel_width_dip: size_dip.0,
            panel_height_dip: size_dip.1,
            theme_dark: dark,
            reduce_transparency: reduce_tp,
            blur_percent: surface_style.blur_percent,
            surface_style,
            dpi_scale,
            use_external_backdrop: true,
            locale,
            callbacks,
        };

        let lens_surface = rune::NativeSurface::new();
        let optics = macos_optical::OpticalCompositor::new()
            .with_lens_surface(lens_surface.clone());
        let app_spec = AppSpec::new(
            "NanoShot History",
            size_dip,
            ShotHistoryState::default,
            history_host_view,
        );
        let app = App::new(app_spec)
            .compositor(optics)
            .frame_latency(1)
            .init(move || initial_state);
        let app_handle = app.handle();
        let wake_handle = app_handle.clone();
        let capture = BackdropCapture::start(lens_surface, move || wake_handle.wake());

        {
            let mut guard = self.open_window.lock().unwrap_or_else(|e| e.into_inner());
            *guard = Some(OpenHistoryWindow {
                hwnd: 0,
                window_handle: None,
                app_handle: app_handle.clone(),
                backdrop: None,
                capture,
                origin_px,
                size_px,
                size_dip,
                dpi_scale,
            });
        }

        let weak_host = Arc::downgrade(self);
        let app_handle_for_focus = app_handle;
        let gen_id = HISTORY_WINDOW_GEN.fetch_add(1, Ordering::Relaxed);
        let opts = WindowOptions::default()
            .transparent(true)
            .borderless(true)
            .always_on_top(true)
            .visible(true)
            .resizable(false)
            .position(origin_px)
            .physical_size(size_px)
            .min_size((0.0, 0.0))
            .windows(|w| {
                w.tool_window(true)
                    .no_activate(false)
                    .composition_topmost(true)
            });

        let win_spec = WindowSpec::from_app(format!("nanoshot_history_{gen_id}"), app)
            .options(opts)
            .on_created(move |wh| {
                if let Some(host) = weak_host.upgrade()
                    && let Some(hwnd) = extract_win32_hwnd(&wh)
                {
                    host.attach_hwnd(hwnd, origin_px, size_px, dpi_scale);
                    wh.focus();
                    app_handle_for_focus.update(|_st, tx| {
                        tx.focus("shot-history-host-wrap", false);
                    });
                }
            });

        let wh = rune::open_window(win_spec);
        let should_close = {
            let mut guard = self.open_window.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(slot) = guard.as_mut() {
                slot.window_handle = Some(wh.clone());
                false
            } else {
                true
            }
        };
        if should_close {
            wh.close();
        }

        self.refresh_entries_async();
    }

    /// Rebuilds the open history rail immediately when NanoShot preferences change in Settings.
    pub(crate) fn sync_preferences(self: &Arc<Self>, _prefs: &NanoShotPreferences) {
        self.refresh_entries_async();
    }

    /// Synchronizes live global material (`LiquidGlass` vs `Frosted`, `Clear` vs `Tinted`, blur),
    /// theme polarity, Reduce Transparency, locale, and desktop lens capture onto the open history
    /// rail on the UI thread.
    pub(crate) fn sync_appearance_on_ui_thread(&self) {
        let dark = self.runtime.effective_dark_theme();
        let reduce_tp = self.runtime.effective_reduce_transparency();
        let locale = self.runtime.locale();
        let (surface_style, allow_screenshots) = current_history_surface_style(&self.runtime);

        let mut guard = self.open_window.lock().unwrap_or_else(|e| e.into_inner());
        let Some(slot) = guard.as_mut() else {
            return;
        };
        sync_open_window_backdrop_and_capture(slot, surface_style, reduce_tp, allow_screenshots);
        let dpi_scale = slot.dpi_scale;
        slot.app_handle.update(move |st, _| {
            st.theme_dark = dark;
            st.reduce_transparency = reduce_tp;
            st.set_surface_style(surface_style);
            st.dpi_scale = dpi_scale;
            st.locale = locale;
        });
    }

    fn focus_existing_if_open(&self) -> Option<WindowHandle> {
        let guard = self.open_window.lock().unwrap_or_else(|e| e.into_inner());
        guard.as_ref().and_then(|w| w.window_handle.clone())
    }

    fn attach_hwnd(
        &self,
        hwnd: isize,
        origin_px: (i32, i32),
        size_px: (u32, u32),
        dpi_scale: f32,
    ) {
        self.runtime.register_own_hwnd(hwnd);
        if let Err(err) = configure_spotlight_window(hwnd) {
            shell_win32::log_warn(format!(
                "[nanoshot] history configure_spotlight_window failed: {err}"
            ));
        }
        let reduce_tp = self.runtime.effective_reduce_transparency();
        let (surface_style, allow_screenshots) = current_history_surface_style(&self.runtime);
        let mut backdrop = match HostBackdropController::attach_with_style(
            hwnd,
            BackdropStyle::dock_liquid_glass(surface_style.blur_percent),
        ) {
            Ok(mut bd) => {
                if reduce_tp {
                    let _ = bd.hide();
                }
                Some(bd)
            }
            Err(err) => {
                shell_win32::log_warn(format!(
                    "[nanoshot] history HostBackdropController failed: {err}"
                ));
                None
            }
        };
        let rect_px = RectPx::new(
            origin_px.0,
            origin_px.1,
            origin_px.0 + size_px.0 as i32,
            origin_px.1 + size_px.1 as i32,
        );
        let bd_opt = if reduce_tp { None } else { backdrop.as_mut() };
        if let Err(err) = show_spotlight_window(
            hwnd,
            rect_px,
            HISTORY_RAIL_RADIUS_DIP,
            dpi_scale,
            bd_opt,
        ) {
            shell_win32::log_warn(format!(
                "[nanoshot] history show_spotlight_window failed: {err}"
            ));
        }
        let mut guard = self.open_window.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(slot) = guard.as_mut() {
            slot.hwnd = hwnd;
            slot.backdrop = backdrop;
            slot.origin_px = origin_px;
            slot.size_px = size_px;
            slot.dpi_scale = dpi_scale;
            sync_open_window_backdrop_and_capture(slot, surface_style, reduce_tp, allow_screenshots);
        }
    }

    /// Refreshes the open History rail by loading thumbnails + metadata and applying the current
    /// nested/flat annotated-image display preference.
    pub(crate) fn refresh_entries_async(self: &Arc<Self>) {
        let win_info = {
            let guard = self.open_window.lock().unwrap_or_else(|e| e.into_inner());
            guard
                .as_ref()
                .map(|w| (w.app_handle.clone(), w.size_dip, w.dpi_scale))
        };
        let Some((handle, size_dip, dpi_scale)) = win_info else {
            return;
        };
        let locale = self.runtime.locale();
        let dark = self.runtime.effective_dark_theme();
        let reduce_tp = self.runtime.effective_reduce_transparency();
        let (surface_style, _allow_screenshots) = current_history_surface_style(&self.runtime);
        let show_direct = (self.hooks.read_prefs)().history_show_annotated_directly;

        submit_mta(move || {
            let records = ShotHistoryStore::default_store().list_entries();
            let colors: Vec<String> = ColorHistoryStore::default_store()
                .list()
                .into_iter()
                .map(|e| e.hex)
                .collect();
            let now_ms = current_unix_ms();
            let views = build_history_views(records, show_direct, now_ms, locale);
            handle.update(move |st, _| {
                st.items = views;
                st.color_history = colors;
                st.show_annotated_directly = show_direct;
                st.panel_width_dip = size_dip.0;
                st.panel_height_dip = size_dip.1;
                st.theme_dark = dark;
                st.reduce_transparency = reduce_tp;
                st.set_surface_style(surface_style);
                st.dpi_scale = dpi_scale;
                st.locale = locale;
            });
        });
    }

    /// Clears all persisted history entries on MTA and empties the UI list if open.
    pub(crate) fn clear_all_async(self: &Arc<Self>) {
        let app_handle = {
            let guard = self.open_window.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().map(|w| w.app_handle.clone())
        };
        submit_mta(move || {
            if let Err(err) = ShotHistoryStore::default_store().clear_all() {
                shell_win32::log_warn(format!("[nanoshot] clear history failed: {err}"));
            }
            if let Some(handle) = app_handle {
                handle.update(|st, _| {
                    st.items.clear();
                    st.expanded_ids.clear();
                    st.hovered_id = None;
                    st.selected_id = None;
                    st.menu_target_id = None;
                });
            }
        });
    }

    fn clear_colors_async(self: &Arc<Self>) {
        let app_handle = {
            let guard = self.open_window.lock().unwrap_or_else(|e| e.into_inner());
            guard.as_ref().map(|w| w.app_handle.clone())
        };
        submit_mta(move || {
            ColorHistoryStore::default_store().clear();
            if let Some(handle) = app_handle {
                handle.update(|st, _| {
                    st.color_history.clear();
                });
            }
        });
    }

    /// Closes the History window outside the mutex lock and frees GPU/thumbnail textures.
    pub(crate) fn close(&self) {
        let taken = self
            .open_window
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take();
        if let Some(mut win) = taken {
            if let Some(mut cap) = win.capture.take() {
                cap.stop();
            }
            if let Some(mut bd) = win.backdrop.take() {
                let _ = bd.hide();
            }
            win.app_handle.update(|st, _| {
                st.items.clear();
                st.menu_target_id = None;
            });
            if let Some(wh) = win.window_handle {
                wh.close();
            }
            if win.hwnd != 0 {
                self.runtime.unregister_own_hwnd(win.hwnd);
            }
        }
    }

    fn build_callbacks(self: &Arc<Self>) -> ShotHistoryCallbacks {
        let w_edit = Arc::downgrade(self);
        let w_save = Arc::downgrade(self);
        let w_pin = Arc::downgrade(self);
        let w_copy = Arc::downgrade(self);
        let w_del = Arc::downgrade(self);
        let w_pin_color = Arc::downgrade(self);
        let w_clear_colors = Arc::downgrade(self);
        let w_clear = Arc::downgrade(self);
        let w_settings = Arc::downgrade(self);
        let w_close = Arc::downgrade(self);

        ShotHistoryCallbacks {
            on_edit: Some(Arc::new(move |id: &str| {
                if let Some(host) = w_edit.upgrade() {
                    host.edit_entry_async(id.to_owned());
                }
            })),
            on_save: Some(Arc::new(move |id: &str| {
                if let Some(host) = w_save.upgrade() {
                    host.save_entry_async(id.to_owned());
                }
            })),
            on_pin: Some(Arc::new(move |id: &str| {
                if let Some(host) = w_pin.upgrade() {
                    host.pin_entry_async(id.to_owned());
                }
            })),
            on_copy: Some(Arc::new(move |id: &str| {
                if let Some(host) = w_copy.upgrade() {
                    host.copy_entry_async(id.to_owned());
                }
            })),
            on_delete: Some(Arc::new(move |id: &str| {
                if let Some(host) = w_del.upgrade() {
                    host.delete_entry_async(id.to_owned());
                }
            })),
            on_copy_color: Some(Arc::new(move |hex: &str| {
                let hex_owned = hex.to_owned();
                submit_mta(move || {
                    let _ = copy_text_to_clipboard(&hex_owned);
                });
            })),
            on_pin_color: Some(Arc::new(move |hex: &str| {
                if let Some(host) = w_pin_color.upgrade()
                    && let Some((norm_hex, rgba)) = parse_hex_color(hex)
                {
                    let card = render_color_swatch_card(&norm_hex, rgba);
                    (host.hooks.on_pin)(card, Vec::new(), None, None);
                }
            })),
            on_clear_colors: Some(Arc::new(move || {
                if let Some(host) = w_clear_colors.upgrade() {
                    host.clear_colors_async();
                }
            })),
            on_clear_all: Some(Arc::new(move || {
                if let Some(host) = w_clear.upgrade() {
                    host.clear_all_async();
                }
            })),
            on_open_settings: Some(Arc::new(move || {
                if let Some(host) = w_settings.upgrade() {
                    host.runtime.open_settings_window();
                }
            })),
            on_close: Some(Arc::new(move || {
                if let Some(host) = w_close.upgrade() {
                    host.close();
                }
            })),
        }
    }

    fn edit_entry_async(self: &Arc<Self>, id: String) {
        self.close();
        let on_edit = Arc::clone(&self.hooks.on_edit);
        submit_mta(move || {
            let store = ShotHistoryStore::default_store();
            let source_app = store
                .load_entry_meta(&id)
                .map(|m| m.source_app)
                .filter(|s| !s.trim().is_empty());
            match store.load_full_image(&id) {
                Ok((base, annotations)) => on_edit(base, annotations, Some(id), source_app),
                Err(err) => {
                    shell_win32::log_warn(format!("[nanoshot] load history `{id}` failed: {err}"));
                }
            }
        });
    }

    fn save_entry_async(self: &Arc<Self>, id: String) {
        let on_save_done = Arc::clone(&self.hooks.on_save_done);
        let prefs = (self.hooks.read_prefs)();
        submit_mta(move || {
            let Ok((base, annotations)) = ShotHistoryStore::default_store().load_full_image(&id)
            else {
                return;
            };
            let composited = composite_annotations(&base, &annotations);
            let opts = export_options_from_prefs(&prefs);
            match save_image_to_file(&composited, &opts) {
                Ok(path) => {
                    let _ = run_custom_send_command(&prefs.custom_send_command, &path);
                    on_save_done(composited, path);
                }
                Err(err) => {
                    shell_win32::log_warn(format!("[nanoshot] save history `{id}` failed: {err}"));
                }
            }
        });
    }

    fn pin_entry_async(self: &Arc<Self>, id: String) {
        let on_pin = Arc::clone(&self.hooks.on_pin);
        submit_mta(move || match ShotHistoryStore::default_store().load_full_image(&id) {
            Ok((base, annotations)) => on_pin(base, annotations, Some(id), None),
            Err(err) => {
                shell_win32::log_warn(format!("[nanoshot] pin history `{id}` failed: {err}"));
            }
        });
    }

    fn copy_entry_async(self: &Arc<Self>, id: String) {
        let on_copy_done = Arc::clone(&self.hooks.on_copy_done);
        submit_mta(move || {
            let Ok((base, annotations)) = ShotHistoryStore::default_store().load_full_image(&id)
            else {
                return;
            };
            let composited = composite_annotations(&base, &annotations);
            if copy_image_to_clipboard(&composited).is_ok() {
                on_copy_done(composited);
            }
        });
    }

    fn delete_entry_async(self: &Arc<Self>, id: String) {
        let weak_host = Arc::downgrade(self);
        let cascade_children = !(self.hooks.read_prefs)().history_show_annotated_directly;
        submit_mta(move || {
            let _ = ShotHistoryStore::default_store()
                .delete_entry_with_children(&id, cascade_children);
            if let Some(host) = weak_host.upgrade() {
                host.refresh_entries_async();
            }
        });
    }
}

fn history_host_view(state: &ShotHistoryState, _cx: &mut Cx<ShotHistoryState>) -> El {
    let inner = shot_history_view(state);
    el().key("shot-history-host-wrap")
        .w(state.panel_width_dip)
        .h(state.panel_height_dip)
        .motion(Spring::NONE)
        .focusable(true)
        .no_focus_ring()
        .on_key_preview(|st: &mut ShotHistoryState, ev: &KeyEvent, _tx: &mut Tx| {
            if ev.key == Key::Escape {
                if st.menu_target_id.is_some() {
                    st.close_item_menu();
                } else if let Some(cb) = &st.callbacks.on_close {
                    cb();
                }
                true
            } else {
                false
            }
        })
        .child(inner)
}

/// Computes the physical origin, physical size, logical DIP size, and DPI scale for the
/// right-docked floating history rail spanning from below the top MenuBar to above the Dock.
fn compute_right_rail_window_px(runtime: &ShellRuntime) -> HistoryRailGeometry {
    let topo = MonitorTopology::enumerate_live();
    let target = get_cursor_pos_px()
        .and_then(|(cx, cy)| topo.monitor_at_point(cx, cy))
        .or_else(|| topo.primary());
    let Some(desc) = target else {
        let dip = (HISTORY_RAIL_WIDTH_DIP, 640.0);
        return HistoryRailGeometry {
            origin_px: (960, 38),
            size_px: (dip.0 as u32, dip.1 as u32),
            size_dip: dip,
            dpi_scale: 1.0,
        };
    };

    let scale = desc.metrics.scale.clamp(0.5, 4.0);
    let mon_w_dip = (desc.metrics.size_phys.0 as f32 / scale).max(HISTORY_RAIL_WIDTH_DIP + 24.0);
    let mon_h_dip = (desc.metrics.size_phys.1 as f32 / scale).max(400.0);

    let top_dip = MENUBAR_HEIGHT_DIP + HISTORY_RAIL_TOP_GAP_DIP;
    let dock_auto_hide = runtime.dock_auto_hide_enabled.load(Ordering::Acquire);
    let active_dock_mon = runtime.active_dock_monitor();
    let dock_on_this_monitor = !dock_auto_hide
        && (active_dock_mon == 0 || active_dock_mon == desc.hmonitor);
    let dock_icon_dip = runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .dock_icon_size_dip
        .clamp(36, 72) as f32;
    let bottom_reserve_dip = if dock_on_this_monitor {
        dock_icon_dip
            + DOCK_PILL_VERTICAL_PADDING_DIP
            + DOCK_BOTTOM_MARGIN_DIP
            + HISTORY_RAIL_BOTTOM_GAP_DIP
    } else {
        HISTORY_RAIL_BOTTOM_GAP_DIP + 4.0
    };

    let panel_w_dip = HISTORY_RAIL_WIDTH_DIP.min(mon_w_dip - 24.0).max(260.0);
    let panel_h_dip = (mon_h_dip - top_dip - bottom_reserve_dip)
        .max(HISTORY_RAIL_MIN_HEIGHT_DIP)
        .min((mon_h_dip - top_dip - 12.0).max(HISTORY_RAIL_MIN_HEIGHT_DIP));

    let w_px = (panel_w_dip * scale).round().max(260.0) as i32;
    let h_px = (panel_h_dip * scale).round().max(300.0) as i32;
    let margin_right_px = (HISTORY_RAIL_MARGIN_RIGHT_DIP * scale).round() as i32;
    let top_px = (top_dip * scale).round() as i32;

    let x = desc.metrics.origin_phys.0 + desc.metrics.size_phys.0 - w_px - margin_right_px;
    let y = desc.metrics.origin_phys.1 + top_px;
    HistoryRailGeometry {
        origin_px: (x, y),
        size_px: (w_px as u32, h_px as u32),
        size_dip: (panel_w_dip, panel_h_dip),
        dpi_scale: scale,
    }
}

/// Organizes persisted history records into either flat chronological rows or nested parent rows
/// with their derived annotated images folded underneath.
pub(crate) fn build_history_views(
    records: Vec<HistoryRecord>,
    show_annotated_directly: bool,
    now_ms: u64,
    locale: UiLocale,
) -> Vec<ShotHistoryItemView> {
    if show_annotated_directly {
        return records
            .into_iter()
            .map(|rec| map_record_to_view(rec, now_ms, locale))
            .collect();
    }

    let mut roots: Vec<ShotHistoryItemView> = Vec::new();
    let mut children_by_parent: HashMap<String, Vec<ShotHistoryItemView>> = HashMap::new();
    let mut root_ids: HashMap<String, usize> = HashMap::new();

    for rec in records {
        let view = map_record_to_view(rec, now_ms, locale);
        if let Some(pid) = view.parent_id.clone() {
            children_by_parent.entry(pid).or_default().push(view);
        } else {
            let idx = roots.len();
            root_ids.insert(view.id.clone(), idx);
            roots.push(view);
        }
    }

    let mut orphans: Vec<ShotHistoryItemView> = Vec::new();
    for (pid, children) in children_by_parent {
        if let Some(&idx) = root_ids.get(&pid) {
            roots[idx].annotated_children = children;
        } else {
            orphans.extend(children);
        }
    }
    roots.extend(orphans);
    roots
}

fn map_record_to_view(
    record: HistoryRecord,
    now_ms: u64,
    locale: UiLocale,
) -> ShotHistoryItemView {
    let resolution_label = format!("{} × {}", record.meta.width, record.meta.height);
    let timestamp_label = format_relative_age(now_ms, record.meta.created_unix_ms, locale);
    let is_annotated_image = record.meta.is_annotated_image() || record.meta.annotation_count > 0;
    let thumbnail = record.thumbnail.as_ref().and_then(rgba_buffer_to_pixels);
    ShotHistoryItemView {
        id: record.meta.id,
        parent_id: record.meta.parent_id,
        source_app: record.meta.source_app,
        timestamp_label,
        resolution_label,
        annotation_count: record.meta.annotation_count,
        is_annotated_image,
        thumbnail,
        annotated_children: Vec::new(),
    }
}

fn format_relative_age(now_ms: u64, created_ms: u64, locale: UiLocale) -> String {
    let elapsed_secs = now_ms.saturating_sub(created_ms) / 1000;
    let zh = locale.is_chinese();
    if elapsed_secs < 60 {
        if zh { "刚刚" } else { "Just now" }.to_owned()
    } else if elapsed_secs < 3600 {
        let m = elapsed_secs / 60;
        if zh { format!("{m} 分钟前") } else { format!("{m}m ago") }
    } else if elapsed_secs < 86_400 {
        let h = elapsed_secs / 3600;
        if zh { format!("{h} 小时前") } else { format!("{h}h ago") }
    } else {
        let d = elapsed_secs / 86_400;
        if zh { format!("{d} 天前") } else { format!("{d}d ago") }
    }
}

fn current_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use shell_capture::HistoryEntryMeta;

    use super::*;

    fn mk_rec(id: &str, parent_id: Option<&str>, app: &str, anns: usize) -> HistoryRecord {
        HistoryRecord {
            meta: HistoryEntryMeta {
                id: id.to_owned(),
                created_unix_ms: 1_700_000_000_000,
                width: 1920,
                height: 1080,
                annotation_count: anns,
                image_file: format!("{id}.png"),
                annotations_file: format!("{id}.ann.json"),
                thumb_file: format!("{id}.thumb.png"),
                source_app: app.to_owned(),
                parent_id: parent_id.map(str::to_owned),
            },
            annotations: Vec::new(),
            thumbnail: None,
        }
    }

    #[test]
    fn build_history_views_nests_or_flattens_annotated_images_by_setting() {
        let records = vec![
            mk_rec("ann-2", Some("cap-1"), "VS Code", 3),
            mk_rec("ann-1", Some("cap-1"), "VS Code", 1),
            mk_rec("cap-1", None, "VS Code", 0),
            mk_rec("cap-2", None, "Figma", 0),
        ];

        let nested = build_history_views(records.clone(), false, 1_700_000_060_000, UiLocale::ZhCn);
        assert_eq!(nested.len(), 2);
        assert_eq!(nested[0].id, "cap-1");
        assert_eq!(nested[0].source_app, "VS Code");
        assert_eq!(nested[0].annotated_children.len(), 2);
        assert_eq!(nested[0].annotated_children[0].id, "ann-2");
        assert_eq!(nested[0].annotated_children[1].id, "ann-1");
        assert!(nested[1].annotated_children.is_empty());

        let flat = build_history_views(records, true, 1_700_000_060_000, UiLocale::ZhCn);
        assert_eq!(flat.len(), 4);
        assert_eq!(flat[0].id, "ann-2");
        assert!(flat[0].is_annotated_image);
        assert!(flat[0].annotated_children.is_empty());
        assert_eq!(flat[2].id, "cap-1");
        assert!(!flat[2].is_annotated_image);
    }
}
