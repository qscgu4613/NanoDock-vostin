use std::sync::{Arc, Mutex, OnceLock, RwLock};

use rune::WindowHandle;
use shell_compositor::{
    BackdropRegion, BackdropStyle, HostBackdropController, InteractiveHitRegions,
    MenuSurfaceSubclass, PendingDpiSlot, ensure_menubar_overlay_topmost_interactive,
    get_hwnd_dpi_scale, set_menubar_fullscreen_hidden,
};
use shell_ui::MenuBarBackdropMode;
use shell_ui::menubar::{bar_surfaces, bar_surfaces_revision, tray_card_area};
use shell_win32::MonitorMetrics;

use crate::layout::{
    MAX_GPU_SURFACE_DIM_PX, ShellWindowLayout, compute_shell_layout,
    menubar_interactive_client_rect_px,
};
use crate::popovers::PopoverMonitorContext;
use crate::state::ShellRuntime;

use super::hit_test::sync_menubar_title_capture_regions_for_monitor;

/// Global slot cleared on exit so `App::on_window_geometry` (plain `fn` pointer) can forward
/// MenuBar resize/DPI events to `MenuBarCompositorState`.
pub(crate) static MENUBAR_COMPOSITOR_SLOT: OnceLock<Mutex<Option<Arc<Mutex<MenuBarCompositorState>>>>> =
    OnceLock::new();

/// Scales the MenuBar's DirectComposition `HostBackdrop` Gaussian blur sigma by `blur_percent`
/// (`0..=100`), matching `BackdropStyle::dock_and_menubar().blur_sigma` at `100%`.
#[inline]
pub(super) fn menubar_backdrop_blur_sigma(blur_percent: u32) -> f32 {
    BackdropStyle::dock_and_menubar().blur_sigma * (blur_percent.min(100) as f32 / 100.0)
}

/// Live Win32 compositor attachment for one `MenuBar` window (primary or secondary monitor,
/// fixed `28 DIP` height).
pub(crate) struct MenuBarCompositorState {
    pub(crate) monitor_id: isize,
    pub(crate) is_primary: bool,
    pub(crate) layout_slot: Arc<RwLock<ShellWindowLayout>>,
    pub(crate) pending_reconfigure: Arc<Mutex<Option<ShellWindowLayout>>>,
    pub(crate) window_handle: Option<WindowHandle>,
    pub(crate) hwnd: isize,
    pub(crate) dpi_scale: f32,
    pub(crate) size_dip: (f32, f32),
    pub(crate) backdrop_mode: MenuBarBackdropMode,
    pub(crate) reduce_transparency: bool,
    pub(crate) tray_background: u32,
    pub(crate) blur_percent: u32,
    pub(crate) fullscreen_hidden: bool,
    pub(crate) backdrop_visible_applied: bool,
    pub(crate) capture_regions: InteractiveHitRegions,
    pub(crate) surface_subclass: Option<MenuSurfaceSubclass>,
    pub(crate) pending_dpi_slot: Option<Arc<PendingDpiSlot>>,
    pub(crate) backdrop: Option<HostBackdropController>,
    /// Live picture of what lies behind the bar, refracted by its glass.
    pub(crate) capture: Option<crate::os_services::live_window_capture::dock::worker::BackdropCapture>,
    pub(crate) allow_screenshots: bool,
    /// Rectangles last applied with `SetWindowRgn`.
    window_region: Vec<(i32, i32, i32, i32)>,
    /// Layout revision of the glass panes last mirrored into the blur and the window region.
    surfaces_revision: u64,
}

/// Records a failed bar blur update, at most once every ten seconds.
fn log_blur_failure(err: &dyn std::fmt::Display) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static LAST_WARN_SECS: AtomicU64 = AtomicU64::new(0);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    if now.saturating_sub(LAST_WARN_SECS.load(Ordering::Relaxed)) >= 10 {
        LAST_WARN_SECS.store(now, Ordering::Relaxed);
        shell_win32::log_warn(format!("menu bar blur update failed, retrying: {err}"));
    }
}

impl MenuBarCompositorState {
    pub(crate) fn new() -> Self {
        Self::new_for_monitor(0, true, compute_shell_layout((0, 0), (1920, 1080), 1.0))
    }

    pub(crate) fn new_for_monitor(monitor_id: isize, is_primary: bool, layout: ShellWindowLayout) -> Self {
        Self {
            monitor_id,
            is_primary,
            layout_slot: Arc::new(RwLock::new(layout)),
            pending_reconfigure: Arc::new(Mutex::new(None)),
            window_handle: None,
            hwnd: 0,
            dpi_scale: layout.scale.max(0.5) as f32,
            size_dip: layout.menubar_window_size_dip(),
            backdrop_mode: MenuBarBackdropMode::TahoeTransparent,
            reduce_transparency: false,
            tray_background: 2,
            blur_percent: 100,
            fullscreen_hidden: false,
            backdrop_visible_applied: false,
            capture_regions: InteractiveHitRegions::new(),
            surface_subclass: None,
            pending_dpi_slot: None,
            backdrop: None,
            capture: None,
            allow_screenshots: true,
            window_region: Vec::new(),
            surfaces_revision: 0,
        }
    }

    pub(crate) fn with_initial_appearance(
        mut self,
        backdrop_mode: MenuBarBackdropMode,
        reduce_transparency: bool,
    ) -> Self {
        self.backdrop_mode = backdrop_mode;
        self.reduce_transparency = reduce_transparency;
        self
    }

    pub(crate) fn with_initial_tray_backdrop(
        mut self,
        tray_background: u32,
        blur_percent: u32,
    ) -> Self {
        self.tray_background = tray_background;
        self.blur_percent = blur_percent.min(100);
        self
    }

    /// One blurred region per glass pane, or `None` while nothing should be blurred.
    pub(crate) fn desired_backdrop_regions(&self) -> Option<Vec<BackdropRegion>> {
        if self.fullscreen_hidden
            || self.reduce_transparency
            || self.tray_background == 1
            || self.blur_percent == 0
        {
            return None;
        }
        let regions: Vec<BackdropRegion> = bar_surfaces(self.monitor_id, self.is_primary)
            .iter()
            .map(|s| BackdropRegion::new(s.rect[0], s.rect[1], s.rect[2], s.rect[3], s.radius))
            .collect();
        (!regions.is_empty()).then_some(regions)
    }

    pub(crate) fn reconcile_backdrop_visibility(&mut self, force_update: bool) {
        // The window region uncovers the tray card, so its blur has to be in place by then.
        self.update_backdrop_regions(force_update);
        self.sync_window_region();
        self.sync_capture();
    }

    pub(crate) fn set_allow_screenshots(&mut self, allow: bool) {
        if self.allow_screenshots != allow {
            self.allow_screenshots = allow;
            self.sync_capture();
        }
    }

    /// Feeds the lens while the glass of the bar is on screen and stops it otherwise.
    fn sync_capture(&mut self) {
        if self.capture.is_none() {
            return;
        }
        let shown = self.hwnd != 0 && self.desired_backdrop_regions().is_some();
        let Some(capture) = &mut self.capture else {
            return;
        };
        if !shown {
            capture.stop();
            return;
        }
        let monitor = self
            .layout_slot
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .monitor_bounds_px();
        let scale = self.dpi_scale.max(0.5);
        let px = |v: f32| (v * scale).round() as i32;
        let mut lens = [i32::MAX, i32::MAX, i32::MIN, i32::MIN];
        // The tray card's place is captured before the card opens; its glass would otherwise have
        // nothing to show while it grows for the first time.
        let card = tray_card_area(self.monitor_id, self.is_primary);
        for [x, y, w, h] in bar_surfaces(self.monitor_id, self.is_primary)
            .into_iter()
            .map(|surface| surface.bounds)
            .chain(card)
        {
            lens[0] = lens[0].min(monitor.left + px(x));
            lens[1] = lens[1].min(monitor.top + px(y));
            lens[2] = lens[2].max(monitor.left + px(x + w));
            lens[3] = lens[3].max(monitor.top + px(y + h));
        }
        capture.sync_with_lens(
            self.hwnd,
            (monitor.left, monitor.top),
            (px(self.size_dip.0), px(self.size_dip.1)),
            Some(lens),
            true,
            self.allow_screenshots,
        );
    }

    fn update_backdrop_regions(&mut self, force_update: bool) {
        let desired = self.desired_backdrop_regions();
        let scale = self.dpi_scale.max(0.5);
        let Some(backdrop) = self.backdrop.as_mut() else {
            self.backdrop_visible_applied = false;
            return;
        };
        match desired {
            Some(regions) => {
                if force_update || !self.backdrop_visible_applied {
                    let appearing = !self.backdrop_visible_applied;
                    let result = backdrop.update_regions_with_smoothing(&regions, scale, 0.0);
                    if shell_win32::is_debug_log_enabled() {
                        shell_win32::log_info(format!(
                            "bar blur: regions={} appearing={appearing} result={result:?} {}",
                            regions.len(),
                            backdrop.debug_state(),
                        ));
                    }
                    match result {
                        Ok(()) => {
                            if appearing {
                                backdrop.fade_in(140);
                            }
                            self.backdrop_visible_applied = true;
                        }
                        Err(err) => {
                            // Not applied, so the next frame tries again; otherwise an opened card
                            // would stay without its blur until it closes.
                            self.backdrop_visible_applied = false;
                            log_blur_failure(&err);
                        }
                    }
                }
            }
            None => {
                if force_update || self.backdrop_visible_applied {
                    let _ = backdrop.hide();
                    self.backdrop_visible_applied = false;
                    shell_win32::log_info("bar blur: hidden");
                }
            }
        }
    }

    /// Limits the bar window to its glass, so that clicks anywhere else reach the window below.
    fn sync_window_region(&mut self) {
        const MARGIN_DIP: f32 = 8.0;
        // Room for the shadow of the card.
        const CARD_MARGIN_DIP: f32 = 12.0;
        if self.hwnd == 0 {
            return;
        }
        let surfaces = bar_surfaces(self.monitor_id, self.is_primary);
        if surfaces.is_empty() {
            return;
        }
        let scale = self.dpi_scale.max(0.5);
        let middle = self.size_dip.0 * 0.5;
        let mut strips = [[f32::MAX, f32::MIN]; 2];
        let mut rects = Vec::with_capacity(3);
        let px = |v: f32| (v * scale).round() as i32;
        for surface in &surfaces {
            let [x, y, w, h] = surface.bounds;
            if surface.card {
                rects.push((
                    px(x - CARD_MARGIN_DIP),
                    px(y - CARD_MARGIN_DIP),
                    px(x + w + CARD_MARGIN_DIP),
                    px(y + h + CARD_MARGIN_DIP),
                ));
            } else {
                let strip = &mut strips[usize::from(x + w * 0.5 > middle)];
                *strip = [strip[0].min(x), strip[1].max(x + w)];
            }
        }
        let bar_height = px(shell_ui::MENUBAR_HEIGHT_DIP);
        for (index, [left, right]) in strips.into_iter().enumerate() {
            if right > left {
                // Both ends reach the screen edge, where the pointer arrives without aiming.
                let left = if index == 0 { 0 } else { px(left - MARGIN_DIP) };
                let right = if index == 1 { px(self.size_dip.0) } else { px(right + MARGIN_DIP) };
                rects.push((left, 0, right, bar_height));
            }
        }
        rects.sort_unstable();
        if rects != self.window_region {
            shell_win32::apply_window_rect_region(self.hwnd, Some(&rects));
            shell_win32::log_info(format!("bar region: {rects:?}"));
            self.window_region = rects;
        }
    }

    pub(crate) fn current_monitor_context(&self, runtime: &ShellRuntime) -> PopoverMonitorContext {
        let lay = *self.layout_slot.read().unwrap_or_else(|e| e.into_inner());
        let metrics = MonitorMetrics::from_raw(
            lay.monitor_origin.0,
            lay.monitor_origin.1,
            lay.monitor_origin.0 + lay.monitor_size_px.0 as i32,
            lay.monitor_origin.1 + lay.monitor_size_px.1 as i32,
            (lay.scale * 96.0).round().max(48.0) as u32,
        );
        let eff_id = if self.is_primary {
            let pid = runtime.primary_monitor_id();
            if pid != 0 { pid } else { self.monitor_id }
        } else {
            self.monitor_id
        };
        PopoverMonitorContext::for_menubar(eff_id, metrics, lay, self.hwnd)
    }

    /// Synchronizes the DirectComposition `HostBackdrop` visual strictly after Rune presents a
    /// frame with `(mode, reduce_transparency)`, preserving previously synced `tray_background`
    /// and `blur_percent`.
    #[allow(dead_code)]
    pub(crate) fn sync_presented_backdrop_mode(
        &mut self,
        mode: MenuBarBackdropMode,
        reduce_transparency: bool,
    ) {
        self.sync_presented_backdrop_appearance(
            mode,
            reduce_transparency,
            self.tray_background,
            self.blur_percent,
        );
    }

    /// Synchronizes the DirectComposition `HostBackdrop` visual strictly after Rune presents a
    /// frame with `(mode, reduce_transparency, tray_background, blur_percent)`, preventing
    /// dual-slot DWM desynchronization, hiding blur when `tray_background == 1` (transparent) or
    /// `blur_percent == 0`, and skipping Win32/DComp calls when nothing changed.
    pub(crate) fn sync_presented_backdrop_appearance(
        &mut self,
        mode: MenuBarBackdropMode,
        reduce_transparency: bool,
        tray_background: u32,
        blur_percent: u32,
    ) {
        let blur_percent = blur_percent.min(100);
        let visibility_inputs_changed = self.backdrop_mode != mode
            || self.reduce_transparency != reduce_transparency
            || self.tray_background != tray_background
            || (self.blur_percent == 0) != (blur_percent == 0);
        let blur_changed = self.blur_percent != blur_percent;
        self.backdrop_mode = mode;
        self.reduce_transparency = reduce_transparency;
        self.tray_background = tray_background;
        self.blur_percent = blur_percent;

        if blur_changed
            && blur_percent > 0
            && let Some(backdrop) = self.backdrop.as_mut()
        {
            let sigma = menubar_backdrop_blur_sigma(blur_percent);
            if let Err(err) = backdrop.set_blur_sigma(sigma) {
                eprintln!("[shell-app] MenuBar HostBackdrop set_blur_sigma failed: {err}");
            }
        }

        if self.fullscreen_hidden {
            return;
        }
        let want_backdrop = !reduce_transparency && tray_background != 1 && blur_percent > 0;
        let revision = bar_surfaces_revision();
        let moved = self.surfaces_revision != revision;
        if !moved && !visibility_inputs_changed && self.backdrop_visible_applied == want_backdrop {
            return;
        }
        self.surfaces_revision = revision;
        self.reconcile_backdrop_visibility(moved || visibility_inputs_changed);
    }

    pub(crate) fn begin_fullscreen_hide(&mut self) {
        self.fullscreen_hidden = true;
        self.backdrop_visible_applied = false;
        self.sync_capture();
        if self.hwnd == 0 {
            return;
        }
        if let Some(backdrop) = self.backdrop.as_mut() {
            let _ = backdrop.hide();
        }
    }

    pub(crate) fn finish_fullscreen_hide(&mut self) {
        self.fullscreen_hidden = true;
        self.backdrop_visible_applied = false;
        if let Some(ref sub) = self.surface_subclass {
            sub.set_paint_suppressed(true);
        }
        if self.hwnd == 0 {
            return;
        }
        if let Err(err) =
            set_menubar_fullscreen_hidden(self.hwnd, true, self.backdrop.as_mut(), None)
        {
            eprintln!("[shell-app] MenuBar finish_fullscreen_hide failed: {err}");
        }
    }

    pub(crate) fn begin_fullscreen_show(&mut self) {
        self.fullscreen_hidden = false;
        if let Some(ref sub) = self.surface_subclass {
            sub.set_paint_suppressed(false);
        }
        if self.hwnd == 0 {
            return;
        }
        if let Err(err) = set_menubar_fullscreen_hidden(self.hwnd, false, None, None) {
            eprintln!("[shell-app] MenuBar begin_fullscreen_show failed: {err}");
        }
        self.reconcile_backdrop_visibility(true);
    }

    pub(crate) fn finish_fullscreen_show(&mut self) {
        self.fullscreen_hidden = false;
        self.apply_geometry(self.size_dip.0, self.size_dip.1, self.dpi_scale);
        if self.hwnd != 0 {
            let _ = ensure_menubar_overlay_topmost_interactive(self.hwnd);
        }
    }

    pub(crate) fn apply_geometry(&mut self, width_dip: f32, height_dip: f32, scale: f32) {
        self.size_dip = (width_dip, height_dip);
        self.dpi_scale = if scale.is_finite() && scale > 0.0 {
            scale
        } else if self.hwnd != 0 {
            get_hwnd_dpi_scale(self.hwnd)
        } else {
            1.0
        };
        sync_menubar_title_capture_regions_for_monitor(
            &self.capture_regions,
            self.monitor_id,
            self.is_primary,
            self.dpi_scale,
        );
        // Always lock `MenuSurfaceSubclass` interactive hit rect to pure local client coordinates
        // `(0, 0, client_w, client_h)` — NEVER carrying negative X or positive Y monitor origin!
        if width_dip > 0.0 && height_dip > 0.0 {
            let client_w_px = (width_dip * self.dpi_scale)
                .round()
                .clamp(1.0, MAX_GPU_SURFACE_DIM_PX as f32) as u32;
            let client_h_px = (height_dip * self.dpi_scale)
                .round()
                .clamp(1.0, MAX_GPU_SURFACE_DIM_PX as f32) as u32;
            if let Some(ref sub) = self.surface_subclass {
                sub.set_interactive_client_rect(Some(menubar_interactive_client_rect_px((
                    client_w_px,
                    client_h_px,
                ))));
            }
        }
        if self.fullscreen_hidden {
            return;
        }
        self.reconcile_backdrop_visibility(true);
    }

    /// Enqueues an unlocked atomic MenuBar reposition/DPI resync to execute on the next top-level
    /// `WM_APP_STATE_UPDATED` pump tick (NEVER invokes `SetWindowPos` while locked!).
    pub(crate) fn enqueue_reconfigure_layout(&mut self, layout: ShellWindowLayout) {
        *self.layout_slot.write().unwrap_or_else(|e| e.into_inner()) = layout;
        if self.hwnd == 0 {
            return;
        }
        *self
            .pending_reconfigure
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(layout);
        let _ = self.post_state_updated();
    }

    pub(crate) fn post_state_updated(&self) -> bool {
        self.surface_subclass
            .as_ref()
            .is_some_and(MenuSurfaceSubclass::post_state_updated)
    }

    pub(crate) fn begin_drag_capture(&self) {
        if let Some(sub) = self.surface_subclass.as_ref() {
            let _ = sub.begin_drag_capture();
        }
    }

    pub(crate) fn end_drag_capture(&self) {
        if let Some(sub) = self.surface_subclass.as_ref() {
            sub.end_drag_capture();
        }
    }

    pub(crate) fn detach_hwnd(&mut self, runtime: &ShellRuntime) {
        let old_hwnd = self.hwnd;
        self.pending_dpi_slot = None;
        self.surface_subclass = None;
        self.backdrop = None;
        self.window_handle = None;
        self.hwnd = 0;
        self.window_region.clear();
        if old_hwnd != 0 {
            runtime.unregister_own_hwnd(old_hwnd);
        }
    }
}
