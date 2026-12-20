//! Thread-safe `NanoShotController` facade orchestrating single-entry region capture,
//! floating pin pool (including multi-source clipboard pin, hide/show all, and closed-pin
//! recovery), bidirectional scroll stitching, region MP4/GIF recording, 20-item editable
//! history + 10-color palette gallery, completion toasts, and clean shutdown.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use shell_capture::{
    AnnotationItem, ClipboardPinContent, RgbaBuffer, SelectionRect, capture_all_monitors,
    read_clipboard_pin_content, render_color_swatch_card, render_text_pin_card,
};
use shell_win32::{
    MonitorTopology, NanoShotPreferences, enumerate_visible_window_rects, get_cursor_pos_px,
};

use crate::os_services::thread_pool::submit_mta;
use crate::popovers::ToastBannerController;
use crate::state::ShellRuntime;

use super::history_host::{HistoryHostHooks, HistoryPanelHost};
use super::overlay_host::{OverlayHostHooks, OverlaySessionHost, OverlaySessionLaunch};
use super::overlay_sync::build_reedit_canvas_and_selection;
use super::pin_pool::{PinCreateRequest, PinPoolHostHooks, PinWindowPool};
use super::record_host::{RecordHostHooks, RecordSessionHost};
use super::stitch_host::{StitchHostHooks, StitchSessionHost};
use super::toast_bridge::{
    ShotCompletionToast, show_completion_toast, show_recording_saved_toast,
};

/// UI-thread trampoline closure scheduling work onto Rune's STA UI event loop.
pub type UiDispatcher = Arc<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

/// Thread-safe NanoShot subsystem controller wired into `ShellRuntime` by `main.rs`.
pub struct NanoShotController {
    runtime: Arc<ShellRuntime>,
    ui_dispatcher: UiDispatcher,
    prefs: Mutex<NanoShotPreferences>,
    last_selection: Mutex<Option<SelectionRect>>,
    toast_controller: Mutex<Option<Arc<Mutex<ToastBannerController>>>>,
    overlay: OnceLock<Arc<OverlaySessionHost>>,
    pins: OnceLock<Arc<PinWindowPool>>,
    history: OnceLock<Arc<HistoryPanelHost>>,
    stitch: OnceLock<Arc<StitchSessionHost>>,
    recorder: OnceLock<Arc<RecordSessionHost>>,
}

impl NanoShotController {
    /// Creates a new thread-safe [`NanoShotController`] bound to `runtime` and `ui_dispatcher`.
    pub fn new(runtime: Arc<ShellRuntime>, ui_dispatcher: UiDispatcher) -> Arc<Self> {
        let initial_prefs = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .shot
            .clone();

        let ctrl = Arc::new(Self {
            runtime: Arc::clone(&runtime),
            ui_dispatcher,
            prefs: Mutex::new(initial_prefs),
            last_selection: Mutex::new(None),
            toast_controller: Mutex::new(None),
            overlay: OnceLock::new(),
            pins: OnceLock::new(),
            history: OnceLock::new(),
            stitch: OnceLock::new(),
            recorder: OnceLock::new(),
        });
        ctrl.init_subsystems(runtime);
        ctrl
    }

    fn init_subsystems(self: &Arc<Self>, runtime: Arc<ShellRuntime>) {
        let pins = PinWindowPool::new(Arc::clone(&runtime), build_pin_hooks(self));
        let _ = self.pins.set(pins);

        let history = HistoryPanelHost::new(Arc::clone(&runtime), build_history_hooks(self));
        let _ = self.history.set(history);

        let stitch = StitchSessionHost::new(Arc::clone(&runtime), build_stitch_hooks(self));
        let _ = self.stitch.set(stitch);

        let recorder = RecordSessionHost::new(Arc::clone(&runtime), build_record_hooks(self));
        let _ = self.recorder.set(recorder);

        let overlay = OverlaySessionHost::new(runtime, build_overlay_hooks(self));
        let _ = self.overlay.set(overlay);
    }

    /// Attaches NanoDock's live [`ToastBannerController`] so completion notifications wake
    /// windowless toast surfaces immediately.
    #[allow(dead_code)]
    pub fn attach_toast_controller(&self, controller: Arc<Mutex<ToastBannerController>>) {
        *self
            .toast_controller
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(controller);
    }

    /// Single simplified screenshot entry: starts an interactive multi-monitor region capture &
    /// annotation session immediately.
    pub fn start_region_capture(self: &Arc<Self>) {
        self.start_capture_internal(None);
    }

    /// Pins whatever image, HEX color code, or text is currently in the Windows clipboard.
    pub fn pin_from_clipboard(self: &Arc<Self>) {
        let ctrl = Arc::clone(self);
        let dark = self.runtime.effective_dark_theme();
        submit_mta(move || match read_clipboard_pin_content() {
            Some(ClipboardPinContent::Image(img)) => {
                ctrl.spawn_pin_centered(img, Vec::new(), None);
            }
            Some(ClipboardPinContent::HexColor { hex, rgba }) => {
                let card = render_color_swatch_card(&hex, rgba);
                ctrl.spawn_pin_centered(card, Vec::new(), None);
            }
            Some(ClipboardPinContent::Text(txt)) => {
                let card = render_text_pin_card(&txt, dark);
                ctrl.spawn_pin_centered(card, Vec::new(), None);
            }
            None => {}
        });
    }

    /// Toggles visibility of all currently open floating desktop pin windows.
    pub fn toggle_all_pins_visibility(self: &Arc<Self>) {
        let Some(pins) = std::sync::OnceLock::get(&self.pins).cloned() else {
            return;
        };
        (self.ui_dispatcher)(Box::new(move || {
            let _ = pins.toggle_all_visibility();
        }));
    }

    /// Restores the most recently closed pin window from the compressed PNG archive stack.
    pub fn restore_last_closed_pin(self: &Arc<Self>) {
        let Some(pins) = std::sync::OnceLock::get(&self.pins).cloned() else {
            return;
        };
        (self.ui_dispatcher)(Box::new(move || {
            let _ = pins.restore_last_closed_on_ui_thread();
        }));
    }

    /// Starts bidirectional scroll stitching for `rect` on the UI thread.
    pub fn start_scroll_stitch(self: &Arc<Self>, rect: SelectionRect) {
        let Some(stitch) = std::sync::OnceLock::get(&self.stitch).cloned() else {
            return;
        };
        (self.ui_dispatcher)(Box::new(move || {
            stitch.start_on_ui_thread(rect);
        }));
    }

    /// Starts region MP4/GIF screen recording for `rect` on the UI thread.
    pub fn start_region_recording(self: &Arc<Self>, rect: SelectionRect) {
        let Some(rec) = std::sync::OnceLock::get(&self.recorder).cloned() else {
            return;
        };
        (self.ui_dispatcher)(Box::new(move || {
            rec.start_on_ui_thread(rect);
        }));
    }

    /// Opens (or focuses & refreshes) the floating right-docked Liquid Glass history rail.
    pub fn open_history_panel(self: &Arc<Self>) {
        let Some(history) = std::sync::OnceLock::get(&self.history).cloned() else {
            return;
        };
        (self.ui_dispatcher)(Box::new(move || {
            history.open_on_ui_thread();
        }));
    }

    /// Toggles the floating right-docked Liquid Glass history rail (used by global shortcut).
    pub fn toggle_history_panel(self: &Arc<Self>) {
        let Some(history) = std::sync::OnceLock::get(&self.history).cloned() else {
            return;
        };
        (self.ui_dispatcher)(Box::new(move || {
            history.toggle_on_ui_thread();
        }));
    }

    /// Refreshes the open history panel if visible (called after persisting a new capture).
    pub fn refresh_history_if_open(&self) {
        if let Some(history) = std::sync::OnceLock::get(&self.history) {
            history.refresh_entries_async();
        }
    }

    /// Clears all persisted screenshot history entries on disk and in the open UI panel.
    pub fn clear_history(self: &Arc<Self>) {
        if let Some(history) = std::sync::OnceLock::get(&self.history).cloned() {
            history.clear_all_async();
        }
    }

    /// Synchronizes live [`NanoShotPreferences`] updates from the Settings window.
    pub fn sync_preferences(&self, mut prefs: NanoShotPreferences) {
        prefs.normalize();
        *self.prefs.lock().unwrap_or_else(|e| e.into_inner()) = prefs.clone();
        if let Some(pins) = std::sync::OnceLock::get(&self.pins) {
            pins.sync_preferences(&prefs);
        }
        if let Some(history) = std::sync::OnceLock::get(&self.history) {
            history.sync_preferences(&prefs);
        }
    }

    /// Synchronizes live global material (`LiquidGlass` vs `Frosted`, `Clear` vs `Tinted`, blur),
    /// theme polarity, Reduce Transparency, and locale updates into the open NanoShot history rail.
    pub fn sync_appearance(&self) {
        let Some(history) = std::sync::OnceLock::get(&self.history).cloned() else {
            return;
        };
        (self.ui_dispatcher)(Box::new(move || {
            history.sync_appearance_on_ui_thread();
        }));
    }

    /// Opens the full-viewport annotation editor pre-loaded with an existing lossless image and its
    /// non-destructive vector annotations (used for history re-editing and pin double-click reflow).
    pub fn open_editor_with_image(
        self: &Arc<Self>,
        base: RgbaBuffer,
        annotations: Vec<AnnotationItem>,
        history_id: Option<String>,
        source_app: Option<String>,
    ) {
        if base.is_empty() {
            return;
        }
        let Some(overlay) = std::sync::OnceLock::get(&self.overlay).cloned() else {
            return;
        };
        let prefs = self.current_prefs();
        let topo = MonitorTopology::enumerate_live();
        let target = get_cursor_pos_px()
            .and_then(|(cx, cy)| topo.monitor_at_point(cx, cy))
            .or_else(|| topo.primary())
            .copied();
        let Some(desc) = target else {
            return;
        };
        let (canvas, sel) = build_reedit_canvas_and_selection(&base, &desc);
        let prev = *self.last_selection.lock().unwrap_or_else(|e| e.into_inner());
        (self.ui_dispatcher)(Box::new(move || {
            overlay.open_session_on_ui_thread(OverlaySessionLaunch {
                canvas,
                window_rects: Vec::new(),
                prefs,
                initial_selection: Some(sel),
                last_remembered_selection: prev,
                initial_annotations: annotations,
                history_id,
                source_app,
                reedit_mode: true,
                hidden_shell_hwnds: Vec::new(),
            });
        }));
    }

    /// Safely destroys all active overlay, stitch, recorder, history, and pin windows on shutdown.
    pub fn shutdown(&self) {
        if let Some(overlay) = std::sync::OnceLock::get(&self.overlay) {
            overlay.end_session();
        }
        if let Some(stitch) = std::sync::OnceLock::get(&self.stitch) {
            stitch.close();
        }
        if let Some(rec) = std::sync::OnceLock::get(&self.recorder) {
            rec.close();
        }
        if let Some(history) = std::sync::OnceLock::get(&self.history) {
            history.close();
        }
        if let Some(pins) = std::sync::OnceLock::get(&self.pins) {
            pins.close_all();
        }
    }

    fn current_prefs(&self) -> NanoShotPreferences {
        self.prefs.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    fn start_capture_internal(self: &Arc<Self>, initial_selection: Option<SelectionRect>) {
        let prefs = self.current_prefs();
        if !prefs.enabled {
            return;
        }
        let Some(overlay) = std::sync::OnceLock::get(&self.overlay).cloned() else {
            return;
        };
        let Some(capture) = crate::app::event_loop::PendingCapture::begin() else {
            return;
        };
        let hidden = if prefs.hide_shell_during_capture {
            overlay.hide_shell_overlays_for_capture()
        } else {
            Vec::new()
        };
        let own_hwnds = self.runtime.own_hwnds_vec();
        let dispatcher = Arc::clone(&self.ui_dispatcher);
        let remembered = *self.last_selection.lock().unwrap_or_else(|e| e.into_inner());

        submit_mta(move || {
            if !hidden.is_empty() {
                std::thread::sleep(Duration::from_millis(35));
            }
            let window_rects = if prefs.auto_snap_windows {
                enumerate_visible_window_rects(&own_hwnds)
            } else {
                Vec::new()
            };
            let canvas = match capture_all_monitors() {
                Ok(c) => c,
                Err(err) => {
                    shell_win32::log_warn(format!("[nanoshot] capture_all_monitors failed: {err}"));
                    super::overlay_sync::restore_hidden_shell_hwnds(&hidden);
                    return;
                }
            };
            let clamped_sel = initial_selection
                .map(|s| s.clamp_to_bounds(canvas.bounds()))
                .filter(|s| s.width() >= 12 && s.height() >= 12);

            dispatcher(Box::new(move || {
                overlay.open_session_on_ui_thread(OverlaySessionLaunch {
                    canvas,
                    window_rects,
                    prefs,
                    initial_selection: clamped_sel,
                    last_remembered_selection: remembered,
                    initial_annotations: Vec::new(),
                    history_id: None,
                    source_app: None,
                    reedit_mode: false,
                    hidden_shell_hwnds: hidden,
                });
                drop(capture);
            }));
        });
    }

    fn spawn_pin_at(
        &self,
        base: RgbaBuffer,
        annotations: Vec<AnnotationItem>,
        history_id: Option<String>,
        origin_px: (i32, i32),
        dpi_scale: f32,
    ) {
        let Some(pins) = std::sync::OnceLock::get(&self.pins).cloned() else {
            return;
        };
        (self.ui_dispatcher)(Box::new(move || {
            let _ = pins.spawn_pin_on_ui_thread(PinCreateRequest {
                base_image: base,
                annotations,
                history_id,
                origin_px,
                dpi_scale,
            });
        }));
    }

    fn spawn_pin_centered(
        &self,
        base: RgbaBuffer,
        annotations: Vec<AnnotationItem>,
        history_id: Option<String>,
    ) {
        let topo = MonitorTopology::enumerate_live();
        let target = get_cursor_pos_px()
            .and_then(|(cx, cy)| topo.monitor_at_point(cx, cy))
            .or_else(|| topo.primary());
        let (origin_px, scale) = match target {
            Some(desc) => {
                let ox = desc.metrics.origin_phys.0
                    + ((desc.metrics.size_phys.0 - base.width as i32) / 2).max(24);
                let oy = desc.metrics.origin_phys.1
                    + ((desc.metrics.size_phys.1 - base.height as i32) / 2).max(48);
                ((ox, oy), desc.metrics.scale.clamp(0.5, 4.0))
            }
            None => ((120, 120), 1.0),
        };
        self.spawn_pin_at(base, annotations, history_id, origin_px, scale);
    }

    fn notify_completion(&self, image: &RgbaBuffer, copied: bool, saved_path: Option<&PathBuf>) {
        if !self.current_prefs().show_completion_toast {
            return;
        }
        let toast_ctrl = self
            .toast_controller
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        show_completion_toast(
            &self.runtime,
            toast_ctrl.as_ref(),
            ShotCompletionToast {
                image,
                copied,
                saved_path,
            },
        );
    }

    fn notify_recording_saved(&self, path: &Path, width: u32, height: u32, elapsed_secs: f32) {
        if !self.current_prefs().show_completion_toast {
            return;
        }
        let toast_ctrl = self
            .toast_controller
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        show_recording_saved_toast(
            &self.runtime,
            toast_ctrl.as_ref(),
            path,
            width,
            height,
            elapsed_secs,
        );
    }
}

fn build_pin_hooks(ctrl: &Arc<NanoShotController>) -> PinPoolHostHooks {
    let w_reann = Arc::downgrade(ctrl);
    let w_export = Arc::downgrade(ctrl);
    let w_prefs = Arc::downgrade(ctrl);
    PinPoolHostHooks {
        on_reannotate: Arc::new(move |base, ann, hist_id, source_app| {
            if let Some(c) = w_reann.upgrade() {
                c.open_editor_with_image(base, ann, hist_id, source_app);
            }
        }),
        on_export_done: Arc::new(move |img, copied, path| {
            if let Some(c) = w_export.upgrade() {
                c.notify_completion(&img, copied, path.as_ref());
            }
        }),
        read_prefs: Arc::new(move || {
            w_prefs
                .upgrade()
                .map(|c| c.current_prefs())
                .unwrap_or_default()
        }),
    }
}

fn build_history_hooks(ctrl: &Arc<NanoShotController>) -> HistoryHostHooks {
    let w_edit = Arc::downgrade(ctrl);
    let w_pin = Arc::downgrade(ctrl);
    let w_copy = Arc::downgrade(ctrl);
    let w_save = Arc::downgrade(ctrl);
    let w_prefs = Arc::downgrade(ctrl);
    HistoryHostHooks {
        on_edit: Arc::new(move |base, ann, hist_id, source_app| {
            if let Some(c) = w_edit.upgrade() {
                c.open_editor_with_image(base, ann, hist_id, source_app);
            }
        }),
        on_pin: Arc::new(move |base, ann, hist_id, _source_app| {
            if let Some(c) = w_pin.upgrade() {
                c.spawn_pin_centered(base, ann, hist_id);
            }
        }),
        on_copy_done: Arc::new(move |img| {
            if let Some(c) = w_copy.upgrade() {
                c.notify_completion(&img, true, None);
            }
        }),
        on_save_done: Arc::new(move |img, path| {
            if let Some(c) = w_save.upgrade() {
                c.notify_completion(&img, false, Some(&path));
            }
        }),
        read_prefs: Arc::new(move || {
            w_prefs
                .upgrade()
                .map(|c| c.current_prefs())
                .unwrap_or_default()
        }),
    }
}

fn build_stitch_hooks(ctrl: &Arc<NanoShotController>) -> StitchHostHooks {
    let w_pin = Arc::downgrade(ctrl);
    let w_export = Arc::downgrade(ctrl);
    let w_prefs = Arc::downgrade(ctrl);
    StitchHostHooks {
        on_pin: Arc::new(move |base, ann, hist_id, _source_app| {
            if let Some(c) = w_pin.upgrade() {
                c.spawn_pin_centered(base, ann, hist_id);
            }
        }),
        on_export_done: Arc::new(move |img, copied, path| {
            if let Some(c) = w_export.upgrade() {
                c.notify_completion(&img, copied, path.as_ref());
            }
        }),
        read_prefs: Arc::new(move || {
            w_prefs
                .upgrade()
                .map(|c| c.current_prefs())
                .unwrap_or_default()
        }),
    }
}

fn build_record_hooks(ctrl: &Arc<NanoShotController>) -> RecordHostHooks {
    let w_saved = Arc::downgrade(ctrl);
    let w_prefs = Arc::downgrade(ctrl);
    RecordHostHooks {
        on_recording_saved: Arc::new(move |path, w, h, secs| {
            if let Some(c) = w_saved.upgrade() {
                c.notify_recording_saved(&path, w, h, secs);
            }
        }),
        read_prefs: Arc::new(move || {
            w_prefs
                .upgrade()
                .map(|c| c.current_prefs())
                .unwrap_or_default()
        }),
    }
}

fn build_overlay_hooks(ctrl: &Arc<NanoShotController>) -> OverlayHostHooks {
    let w_pin = Arc::downgrade(ctrl);
    let w_export = Arc::downgrade(ctrl);
    let w_hist_changed = Arc::downgrade(ctrl);
    let w_hist = Arc::downgrade(ctrl);
    let w_sel = Arc::downgrade(ctrl);
    let w_stitch = Arc::downgrade(ctrl);
    let w_rec = Arc::downgrade(ctrl);
    OverlayHostHooks {
        on_pin_selection: Arc::new(move |base, ann, hist_id, origin_px, scale| {
            if let Some(c) = w_pin.upgrade() {
                c.spawn_pin_at(base, ann, hist_id, origin_px, scale);
            }
        }),
        on_export_done: Arc::new(move |img, copied, path| {
            if let Some(c) = w_export.upgrade() {
                c.notify_completion(&img, copied, path.as_ref());
            }
        }),
        on_history_changed: Arc::new(move || {
            if let Some(c) = w_hist_changed.upgrade() {
                c.refresh_history_if_open();
            }
        }),
        on_open_history: Arc::new(move || {
            if let Some(c) = w_hist.upgrade() {
                c.open_history_panel();
            }
        }),
        on_remember_selection: Arc::new(move |sel| {
            if let Some(c) = w_sel.upgrade() {
                *c.last_selection.lock().unwrap_or_else(|e| e.into_inner()) = Some(sel);
            }
        }),
        on_start_scroll_stitch: Arc::new(move |sel| {
            if let Some(c) = w_stitch.upgrade() {
                c.start_scroll_stitch(sel);
            }
        }),
        on_start_recording: Arc::new(move |sel| {
            if let Some(c) = w_rec.upgrade() {
                c.start_region_recording(sel);
            }
        }),
    }
}
