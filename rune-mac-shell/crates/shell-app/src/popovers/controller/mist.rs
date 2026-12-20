//! A click-through DWM surface below the popover keeps its WGC crop and hit region small.
use std::sync::atomic::{AtomicIsize, Ordering};

use shell_compositor::{CenterMistStyle, HostBackdropController, MonitorBoundsPx, RectPx};
use windows::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, IsWindow, IsWindowVisible, LWA_ALPHA, SWP_NOACTIVATE,
        SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_SHOWWINDOW, SetLayeredWindowAttributes,
        SetWindowPos, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
    },
};
use windows_core::w;

use crate::state::ShellRuntime;

use super::state::PopoverController;

pub(super) struct CenterMist {
    hwnd: isize,
    bounds: RectPx,
    style: CenterMistStyle,
    backdrop: Option<HostBackdropController>,
    visible: bool,
}

fn resolve_center_mist_style(runtime: Option<&ShellRuntime>) -> CenterMistStyle {
    let Some(rt) = runtime else {
        return CenterMistStyle::default();
    };
    let dark = rt.effective_dark_theme();
    let (frosted, tinted, blur_percent) = {
        let store = rt
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let cfg = store.settings();
        (
            cfg.preferences.frosted,
            cfg.glass_style == shell_win32::dock_store::GlassStyle::Tinted,
            cfg.preferences.blur,
        )
    };
    CenterMistStyle {
        dark,
        frosted,
        tinted,
        blur_percent,
    }
}

/// Ellipse radius, relative to the distance from the screen corner to the far corner of the panel,
/// at which the fully blurred inner part just covers the panel.
const MIST_REACH: f32 = 1.965;

/// Blurred area around `card` and the ellipse radius relative to it. The area grows out of the top
/// right screen corner and stops at the edges of the monitor.
fn mist_bounds_for_card(screen: MonitorBoundsPx, card: RectPx) -> (RectPx, (f32, f32)) {
    let wide = (screen.right - card.left).max(1) as f32 * MIST_REACH;
    let tall = (card.bottom - screen.top).max(1) as f32 * MIST_REACH;
    let width = (wide.ceil() as i32).min(screen.right - screen.left).max(1);
    let height = (tall.ceil() as i32).min(screen.bottom - screen.top).max(1);
    let bounds = RectPx {
        left: screen.right - width,
        top: screen.top,
        right: screen.right,
        bottom: screen.top + height,
    };
    (bounds, (wide / width as f32, tall / height as f32))
}

/// Keeps `mist_hwnd` immediately behind `popover_hwnd` in Z-order without activating or moving
/// either window (used during screenshot yield demotion and topmost restoration).
pub(crate) fn keep_center_mist_behind_popover(mist_hwnd: isize, popover_hwnd: isize) {
    if mist_hwnd == 0 || popover_hwnd == 0 || mist_hwnd == popover_hwnd {
        return;
    }
    let mist = HWND(mist_hwnd as *mut _);
    let pop = HWND(popover_hwnd as *mut _);
    unsafe {
        if !IsWindow(Some(mist)).as_bool()
            || !IsWindowVisible(mist).as_bool()
            || !IsWindow(Some(pop)).as_bool()
            || !IsWindowVisible(pop).as_bool()
        {
            return;
        }
        let _ = SetWindowPos(
            mist,
            Some(raise_bar_behind(pop)),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        );
    }
}

/// Bar window of the monitor showing the mist.
static BAR_ABOVE_MIST: AtomicIsize = AtomicIsize::new(0);

/// Puts the visible bar right behind `popover` and returns the window the mist belongs behind, so
/// the mist never covers the bar.
fn raise_bar_behind(popover: HWND) -> HWND {
    let bar = HWND(BAR_ABOVE_MIST.load(Ordering::Acquire) as *mut _);
    // SAFETY: both calls tolerate stale window handles and only change the window order.
    let raised = unsafe {
        IsWindowVisible(bar).as_bool()
            && SetWindowPos(
                bar,
                Some(popover),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
            )
            .is_ok()
    };
    if raised { bar } else { popover }
}

impl CenterMist {
    pub(super) fn tint_rgba(&self) -> [f32; 4] {
        self.style.tint_rgba()
    }

    fn new(bounds: RectPx, reach: (f32, f32), style: CenterMistStyle) -> Result<Self, String> {
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOOLWINDOW
                    | WS_EX_NOACTIVATE
                    | WS_EX_TRANSPARENT
                    | WS_EX_TOPMOST
                    | WS_EX_NOREDIRECTIONBITMAP
                    | WS_EX_LAYERED,
                w!("STATIC"),
                w!(""),
                WS_POPUP,
                bounds.left,
                bounds.top,
                bounds.width(),
                bounds.height(),
                None,
                None,
                None,
                None,
            )
        }
        .map_err(|e| e.to_string())?;
        let mut mist = Self {
            hwnd: hwnd.0 as isize,
            bounds,
            style,
            backdrop: None,
            visible: false,
        };
        // Initialize per-window opacity before the first SWP_SHOWWINDOW. The
        // feathered alpha mask blends the single-pass tinted blur smoothly into the desktop.
        // Intentionally do NOT set `WDA_EXCLUDEFROMCAPTURE` on the mist surface so
        // screenshots capture the mist halo cleanly alongside the popover cards.
        unsafe { SetLayeredWindowAttributes(hwnd, Default::default(), 255, LWA_ALPHA) }
            .map_err(|e| e.to_string())?;
        mist.backdrop = Some(
            HostBackdropController::attach_center_mist_styled(
                mist.hwnd,
                bounds.width(),
                bounds.height(),
                reach,
                style,
            )
            .map_err(|e| e.to_string())?,
        );
        Ok(mist)
    }

    pub(super) fn show_behind(&mut self, popover: isize) -> Result<(), String> {
        let rect = self.bounds;
        unsafe {
            SetWindowPos(
                HWND(self.hwnd as *mut _),
                Some(raise_bar_behind(HWND(popover as *mut _))),
                rect.left,
                rect.top,
                rect.width(),
                rect.height(),
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
        }
        .map_err(|e| e.to_string())?;
        if !self.visible
            && let Some(backdrop) = &self.backdrop
        {
            backdrop.fade_in(90);
        }
        self.visible = true;
        Ok(())
    }

    fn ensure_behind_if_visible(&self, popover: isize) {
        if self.visible {
            keep_center_mist_behind_popover(self.hwnd, popover);
        }
    }
}

impl Drop for CenterMist {
    fn drop(&mut self) {
        self.backdrop = None;
        unsafe {
            let _ = DestroyWindow(HWND(self.hwnd as *mut _));
        }
    }
}

impl PopoverController {
    pub(super) fn sync_center_mist(
        &mut self,
        monitor: MonitorBoundsPx,
        card: RectPx,
        runtime: Option<&ShellRuntime>,
        defer_show: bool,
    ) -> Result<(), String> {
        let (bounds, reach) = mist_bounds_for_card(monitor, card);
        let style = resolve_center_mist_style(runtime);
        let recreated = self
            .mist
            .as_ref()
            .is_none_or(|mist| mist.bounds != bounds || mist.style != style);
        if recreated {
            self.mist = Some(CenterMist::new(bounds, reach, style)?);
        }
        let should_defer = defer_show || self.pending_mist_reveal;
        let popover_hwnd = self.hwnd;
        if let Some(mist) = self.mist.as_mut() {
            if let Some(rt) = runtime {
                rt.set_center_mist_hwnd(mist.hwnd);
                let monitor_id = self.last_monitor_ctx.map_or(0, |ctx| ctx.monitor_id);
                BAR_ABOVE_MIST.store(rt.menubar_hwnd_for_monitor(monitor_id), Ordering::Release);
            }
            if should_defer && !mist.visible {
                self.pending_mist_reveal = true;
            } else if !mist.visible {
                self.pending_mist_reveal = false;
                mist.show_behind(popover_hwnd)?;
            } else {
                self.pending_mist_reveal = false;
                mist.ensure_behind_if_visible(popover_hwnd);
            }
        }
        Ok(())
    }

    /// Reveals a deferred `CenterMist` surface on the exact vsync that Rune uncloaks the lazily
    /// created `PopoverWindow` after Frame 0 presents, eliminating the pre-frame dark veil flash.
    pub fn on_frame_drawn(&mut self) {
        if !self.pending_mist_reveal {
            return;
        }
        self.pending_mist_reveal = false;
        let popover_hwnd = self.hwnd;
        if popover_hwnd == 0 || self.active_source.is_none() {
            return;
        }
        if let Some(mist) = self.mist.as_mut()
            && !mist.visible
            && let Err(err) = mist.show_behind(popover_hwnd)
        {
            eprintln!("[shell-app] desktop mist deferred reveal: {err}");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    use shell_compositor::{
        PopoverAnchor, compute_popover_rect_px, expand_card_rect_with_shadow_margin_px,
    };
    use shell_ui::{PopoverContent, compute_popover_size_dip};

    fn top_right_crop(bounds: MonitorBoundsPx, scale: f32, content: PopoverContent) -> RectPx {
        let mut controller = PopoverController::new(String::new(), true);
        let size = compute_popover_size_dip(&content);
        controller.active_content = Some(content);
        let card = compute_popover_rect_px(
            PopoverAnchor::TopRight {
                margin_right_dip: 8.,
                menubar_height_dip: shell_ui::MENUBAR_HEIGHT_DIP,
            },
            size,
            bounds,
            scale,
        );
        let margin = controller.active_shadow_margin();
        let (outer, inner) = expand_card_rect_with_shadow_margin_px(card, margin, scale);
        assert_eq!(inner.left + outer.left, card.left);
        assert!(controller.is_window_point_in_card_dip(margin + 1., margin + 1.));
        assert!(!controller.is_window_point_in_card_dip(margin - 1., margin + 1.));
        outer
    }

    #[test]
    fn center_capture_including_the_shadow_stays_inside_the_trigger_monitor() {
        for scale in [1., 1.25, 1.5, 1.75, 2.] {
            let bounds = MonitorBoundsPx::new(-2560, -200, 0, 1240);
            for content in [
                PopoverContent::ControlCenter(Default::default()),
                PopoverContent::NotificationCenter(Default::default()),
            ] {
                let outer = top_right_crop(bounds, scale, content);
                assert!(
                    outer.left >= bounds.left && outer.right <= bounds.right,
                    "{outer:?}"
                );
                assert!(
                    outer.top >= bounds.top && outer.bottom <= bounds.bottom,
                    "{outer:?}"
                );
            }
        }
    }

    // Requires an unlocked interactive Windows desktop with monitor capture enabled.
    // Only inspect shared texture dimensions. No desktop pixels are mapped or saved.
    #[test]
    #[ignore = "live Windows Graphics Capture"]
    fn wgc_publishes_client_sized_center_textures_at_the_screen_edge() {
        use crate::os_services::live_window_capture::dock::worker::BackdropCapture;
        use std::time::Duration;

        let bounds = shell_compositor::get_primary_monitor_bounds_px();
        let host = CenterMist::new(panel_mist(bounds), (1., 1.), CenterMistStyle::default()).unwrap();
        let hwnd = HWND(host.hwnd as *mut _);
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::SetWindowDisplayAffinity(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::WDA_NONE,
            )
        }
        .unwrap();
        let surface = rune::NativeSurface::new();
        let (tx, rx) = std::sync::mpsc::channel();
        let mut worker = BackdropCapture::start(surface.clone(), move || {
            let _ = tx.send(());
        })
        .unwrap();
        for content in [
            PopoverContent::ControlCenter(Default::default()),
            PopoverContent::NotificationCenter(Default::default()),
        ] {
            let rect = top_right_crop(bounds, 1., content);
            worker.sync(
                host.hwnd,
                (rect.left, rect.top),
                (rect.width(), rect.height()),
                true,
                false,
            );
            let deadline = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                rx.recv_timeout(deadline.saturating_duration_since(std::time::Instant::now()))
                    .unwrap();
                if surface
                    .latest()
                    .is_some_and(|frame| frame.size == [rect.width() as u32, rect.height() as u32])
                {
                    break;
                }
            }
        }
        worker.stop();
        drop(worker);
        while surface.latest().is_some() {
            rx.recv_timeout(Duration::from_secs(2)).unwrap();
        }
    }

    #[test]
    fn hidden_mist_attaches_blur_and_releases_its_native_window() {
        use windows::Win32::UI::WindowsAndMessaging::{IsWindow, IsWindowVisible};
        let bounds = panel_mist(MonitorBoundsPx::new(0, 0, 1280, 720));
        let mist = CenterMist::new(bounds, (1., 1.), CenterMistStyle::default()).unwrap();
        let hwnd = HWND(mist.hwnd as *mut _);
        assert!(!unsafe { IsWindowVisible(hwnd) }.as_bool());
        assert!(mist.backdrop.as_ref().unwrap().uses_effect_brush());
        drop(mist);
        assert!(!unsafe { IsWindow(Some(hwnd)) }.as_bool());
    }

    fn panel_mist(screen: MonitorBoundsPx) -> RectPx {
        let card = RectPx::new(screen.right - 342, screen.top + 64, screen.right - 12, screen.top + 516);
        mist_bounds_for_card(screen, card).0
    }

    #[test]
    fn mist_covers_the_whole_panel_before_it_starts_to_fade() {
        // A roomy monitor left of the primary one, and a small one that clips the mist.
        for screen in [MonitorBoundsPx::new(-2560, -180, 0, 1420), MonitorBoundsPx::new(0, 0, 1280, 720)] {
            let card = RectPx::new(screen.right - 342, screen.top + 64, screen.right - 12, screen.top + 516);
            let (bounds, reach) = mist_bounds_for_card(screen, card);
            assert_eq!((bounds.right, bounds.top), (screen.right, screen.top));
            assert!(bounds.left >= screen.left && bounds.bottom <= screen.bottom);
            let x = (screen.right - card.left) as f32 / (bounds.width() as f32 * reach.0);
            let y = (card.bottom - screen.top) as f32 / (bounds.height() as f32 * reach.1);
            assert!((x * x + y * y).sqrt() <= 0.721, "{x} {y}");
        }
    }
}
