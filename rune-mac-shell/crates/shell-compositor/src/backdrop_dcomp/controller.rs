//! [`HostBackdropController`] visual lifecycle, multi-region updates, and COM/WinRT LIFO drop.

use windows::Foundation::Numerics::Plane;
use windows::Win32::Foundation::HWND;
use windows::Win32::Graphics::Direct2D::ID2D1Factory;
use windows::Win32::System::WinRT::Composition::ICompositorDesktopInterop;
use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::UI::Composition::Desktop::DesktopWindowTarget;
use windows::UI::Composition::{
    CompositionBackdropBrush, CompositionBorderMode, CompositionBrush,
    CompositionEffectFactory, Compositor, ContainerVisual, SpriteVisual,
};
use windows_core::Interface;

use crate::{CompositorError, Result};

use super::contour::FIGMA_CORNER_SMOOTHING_DEFAULT;
use super::geometry_interop::{
    ActiveClip, build_squircle_composition_path, create_rounded_rect_clip,
    create_squircle_path_geometry, update_rounded_rect_geometry, vec2_zero,
};
use super::thread_state::{
    ensure_dispatcher_queue, set_dwm_host_backdrop, shared_compositor, shared_d2d_factory,
};
use super::{
    BackdropRegion, BackdropStyle, CenterMistStyle,
    PhysicalBackdropRegion, RAW_HOST_BACKDROP_ENV, raw_host_backdrop_override_enabled,
    saturation_color_matrix, try_create_color_matrix_effect_brush,
};

#[path = "controller_lifecycle.rs"]
mod lifecycle;

/// Part of the mist radius over which the blur is complete.
const MIST_PLATEAU: f32 = 0.72;

struct ExtraBackdropSlot {
    visual: SpriteVisual,
    clip: ActiveClip,
    last_region: Option<PhysicalBackdropRegion>,
    last_clip_region: Option<PhysicalBackdropRegion>,
    last_corner_smoothing: f32,
    is_visible: bool,
    cleared_hidden: bool,
}

impl ExtraBackdropSlot {
    fn hide(&mut self, compositor: &Compositor) -> Result<()> {
        if !self.is_visible && self.last_region.is_none() && self.cleared_hidden {
            return Ok(());
        }
        let _ = match &self.clip {
            ActiveClip::RoundedRect(_, geo) => update_rounded_rect_geometry(geo, 0.0, 0.0, 0.0),
            _ => {
                if let Ok((clip, geo)) = create_rounded_rect_clip(compositor, 0.0, 0.0, 0.0) {
                    if self.visual.SetClip(&clip).is_ok() {
                        std::mem::replace(&mut self.clip, ActiveClip::RoundedRect(clip, geo))
                            .close();
                    } else {
                        let _ = clip.Close();
                        let _ = geo.Close();
                    }
                }
                Ok(())
            }
        };
        let zero_size = vec2_zero(SpriteVisual::Size);
        let _ = self.visual.SetSize(zero_size);
        self.visual.SetIsVisible(false).map_err(|e| {
            CompositorError::win32("SpriteVisual::SetIsVisible(false, extra)", e.to_string())
        })?;
        self.is_visible = false;
        self.last_region = None;
        self.last_clip_region = None;
        self.cleared_hidden = true;
        Ok(())
    }

    fn close(mut self) {
        let clip = std::mem::replace(&mut self.clip, ActiveClip::None);
        clip.close();
        let _ = self.visual.SetClip(None);
        let _ = self.visual.SetBrush(None);
        let _ = self.visual.Close();
    }
}

fn apply_rounded_rect_clip(
    compositor: &Compositor,
    visual: &SpriteVisual,
    clip: &mut ActiveClip,
    width: f32,
    height: f32,
    corner_radius: f32,
    new_clip_context: &'static str,
) -> Result<()> {
    match clip {
        ActiveClip::RoundedRect(_, geo) => {
            update_rounded_rect_geometry(geo, width, height, corner_radius).map_err(|e| {
                CompositorError::win32("update_rounded_rect_geometry", e.to_string())
            })?;
        }
        _ => {
            let (new_clip, geo) = create_rounded_rect_clip(compositor, width, height, corner_radius)
                .map_err(|e| CompositorError::win32("create_rounded_rect_clip", e.to_string()))?;
            visual
                .SetClip(&new_clip)
                .map_err(|e| CompositorError::win32(new_clip_context, e.to_string()))?;
            std::mem::replace(clip, ActiveClip::RoundedRect(new_clip, geo)).close();
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_squircle_or_fallback_clip(
    compositor: &Compositor,
    d2d_factory: Option<&ID2D1Factory>,
    visual: &SpriteVisual,
    clip: &mut ActiveClip,
    last_fallback_reason: &mut Option<String>,
    phys: PhysicalBackdropRegion,
    eff_sm: f32,
) -> Result<()> {
    if let (Some(factory), ActiveClip::Squircle(_, path_geo)) = (d2d_factory, &*clip) {
        match build_squircle_composition_path(
            factory,
            phys.width,
            phys.height,
            phys.corner_radius,
            eff_sm,
        )
        .and_then(|path| path_geo.SetPath(&path))
        {
            Ok(()) => return Ok(()),
            Err(err) => {
                let msg = format!(
                    "squircle path in-place SetPath failed ({err}); falling back to RoundedRectangleGeometry"
                );
                eprintln!("[shell-compositor] warning: {msg}");
                *last_fallback_reason = Some(msg);
            }
        }
    }

    let squircle_result = match d2d_factory {
        Some(factory) => create_squircle_path_geometry(
            factory,
            compositor,
            phys.width,
            phys.height,
            phys.corner_radius,
            eff_sm,
        )
        .map_err(|err| {
            let msg = format!(
                "squircle CompositionPathGeometry creation failed ({err}); falling back to RoundedRectangleGeometry"
            );
            eprintln!("[shell-compositor] warning: {msg}");
            *last_fallback_reason = Some(msg);
        })
        .ok(),
        None => None,
    };

    match squircle_result {
        Some((new_clip, geo)) => {
            visual
                .SetClip(&new_clip)
                .map_err(|e| CompositorError::win32("SpriteVisual::SetClip(squircle)", e.to_string()))?;
            std::mem::replace(clip, ActiveClip::Squircle(new_clip, geo)).close();
            Ok(())
        }
        None => apply_rounded_rect_clip(
            compositor,
            visual,
            clip,
            phys.width,
            phys.height,
            phys.corner_radius,
            "SpriteVisual::SetClip(rounded)",
        ),
    }
}

#[test]
fn moving_cards_reuse_clips_but_resizing_or_changing_radius_does_not() {
    let a = BackdropRegion::new(3.0, 4.0, 100.0, 40.0, 15.0).to_physical_px(1.5);
    let mut b = a;
    b.y += 50.0;
    assert!(same_clip_geometry(a, b));
    b.width += 1.0;
    assert!(!same_clip_geometry(a, b));
    b.width = a.width;
    b.corner_radius -= 1.0;
    assert!(!same_clip_geometry(a, b));
}

const CLIP_REBUILD_EPSILON_PX: f32 = 0.25;

fn same_clip_geometry(previous: PhysicalBackdropRegion, next: PhysicalBackdropRegion) -> bool {
    (previous.corner_radius <= 0.0) == (next.corner_radius <= 0.0)
        && (previous.width - next.width).abs() <= CLIP_REBUILD_EPSILON_PX
        && (previous.height - next.height).abs() <= CLIP_REBUILD_EPSILON_PX
        && (previous.corner_radius - next.corner_radius).abs() <= CLIP_REBUILD_EPSILON_PX
}

#[allow(clippy::too_many_arguments)]
fn update_sprite_visual_region(
    compositor: &Compositor,
    d2d_factory: Option<&ID2D1Factory>,
    visual: &SpriteVisual,
    clip: &mut ActiveClip,
    last_region: &mut Option<PhysicalBackdropRegion>,
    last_clip_region: &mut Option<PhysicalBackdropRegion>,
    last_corner_smoothing: &mut f32,
    is_visible: &mut bool,
    cleared_hidden: &mut bool,
    last_fallback_reason: &mut Option<String>,
    phys: PhysicalBackdropRegion,
    eff_sm: f32,
) -> Result<bool> {
    if !*is_visible {
        // A fade cut short when the region was hidden would leave it fully transparent.
        let _ = visual.StopAnimation(&windows_core::HSTRING::from("Opacity"));
        let _ = visual.SetOpacity(1.0);
    }

    let want_squircle = eff_sm > 0.001 && phys.corner_radius > 0.0;
    let geometry_unchanged = last_clip_region.is_some_and(|prev| same_clip_geometry(prev, phys))
        && clip.is_squircle() == want_squircle
        && (!want_squircle || (*last_corner_smoothing - eff_sm).abs() < 1e-4)
        && !matches!(clip, ActiveClip::None);

    if geometry_unchanged && *last_region == Some(phys) {
        if !*is_visible {
            visual.SetIsVisible(true).map_err(|e| {
                CompositorError::win32("SpriteVisual::SetIsVisible(true)", e.to_string())
            })?;
            *is_visible = true;
            *cleared_hidden = false;
            return Ok(true);
        }
        return Ok(false);
    }

    let mut offset = Plane::default().Normal;
    offset.X = phys.x;
    offset.Y = phys.y;
    offset.Z = 0.0;
    visual
        .SetOffset(offset)
        .map_err(|e| CompositorError::win32("SpriteVisual::SetOffset", e.to_string()))?;

    // Pure translation or sub-0.25px micro-jitter: the clip lives in visual-local coordinates, so
    // skip SetSize and D2D PathGeometry / SetPath rebuilding completely while preserving
    // `last_clip_region` so cumulative drift > 0.25px still triggers a clean rebuild.
    if geometry_unchanged {
        if !*is_visible {
            visual.SetIsVisible(true).map_err(|e| {
                CompositorError::win32("SpriteVisual::SetIsVisible(true)", e.to_string())
            })?;
            *is_visible = true;
        }
        *last_region = Some(phys);
        *cleared_hidden = false;
        return Ok(true);
    }

    let mut size = vec2_zero(SpriteVisual::Size);
    size.X = phys.width;
    size.Y = phys.height;
    visual
        .SetSize(size)
        .map_err(|e| CompositorError::win32("SpriteVisual::SetSize", e.to_string()))?;

    if !want_squircle {
        let corner_radius = if phys.corner_radius <= 0.0 {
            0.0
        } else {
            phys.corner_radius
        };
        let clip_context = if corner_radius == 0.0 {
            "SpriteVisual::SetClip(rect)"
        } else {
            "SpriteVisual::SetClip(circular_rounded)"
        };
        apply_rounded_rect_clip(
            compositor,
            visual,
            clip,
            phys.width,
            phys.height,
            corner_radius,
            clip_context,
        )?;
    } else {
        apply_squircle_or_fallback_clip(
            compositor,
            d2d_factory,
            visual,
            clip,
            last_fallback_reason,
            phys,
            eff_sm,
        )?;
    }

    visual
        .SetIsVisible(true)
        .map_err(|e| CompositorError::win32("SpriteVisual::SetIsVisible(true)", e.to_string()))?;
    *is_visible = true;
    *cleared_hidden = false;
    *last_region = Some(phys);
    *last_clip_region = Some(phys);
    *last_corner_smoothing = eff_sm;
    Ok(true)
}

/// Manages a synchronized `Windows.UI.Composition` `HostBackdrop` visual hosted underneath a
/// Rune `composition_topmost(true)` window.
///
/// Call [`HostBackdropController::attach`] inside `WindowSpec::on_created` with the window's raw
/// `HWND`, then call [`HostBackdropController::update_region`] (single card) or
/// [`HostBackdropController::update_regions`] (stacked toast cards) whenever geometry changes.
///
/// Implements `Send` so it can be stored inside `Arc<Mutex<Option<HostBackdropController>>>` for
/// `Send + Sync` UI layout callbacks invoked on the window thread.
pub struct HostBackdropController {
    hwnd: HWND,
    style: BackdropStyle,
    custom_color_matrix: Option<[f32; 20]>,
    compositor: Compositor,
    target: DesktopWindowTarget,
    pub(super) root: ContainerVisual,
    visual: SpriteVisual,
    extra_visuals: Vec<ExtraBackdropSlot>,
    host_backdrop: CompositionBackdropBrush,
    active_brush: CompositionBrush,
    /// Reach of the radial mask when this backdrop is the mist behind a top-bar panel.
    mist_reach: Option<(f32, f32)>,
    effect_factory: Option<CompositionEffectFactory>,
    blur_sigma_animatable: bool,
    d2d_factory: Option<ID2D1Factory>,
    pub(super) clip: ActiveClip,
    root_clip: ActiveClip,
    root_clip_size_px: Option<(i32, i32)>,
    last_region: Option<PhysicalBackdropRegion>,
    last_clip_region: Option<PhysicalBackdropRegion>,
    last_corner_smoothing: f32,
    pub(super) last_opacity: f32,
    is_visible: bool,
    cleared_hidden: bool,
    last_fallback_reason: Option<String>,
    scratch_phys: Vec<PhysicalBackdropRegion>,
    scratch_regions: Vec<BackdropRegion>,
}

// SAFETY: WinRT `Windows.UI.Composition` types are agile COM objects, `ID2D1Factory` is created
// with `D2D1_FACTORY_TYPE_MULTI_THREADED`, and `HWND` is an opaque Win32 handle. Synchronized
// ownership transfer (e.g. via `Mutex`) to UI-thread callbacks is safe.
unsafe impl Send for HostBackdropController {}

impl HostBackdropController {
    /// Attaches a `HostBackdrop` composition target (`isTopmost = false`) to `hwnd` using the
    /// default macOS-grade frosted glass [`BackdropStyle`].
    pub fn attach(hwnd: isize) -> Result<Self> {
        Self::attach_with_style(hwnd, BackdropStyle::default())
    }

    /// Attaches a `HostBackdrop` composition target (`isTopmost = false`) to `hwnd` with a custom
    /// [`BackdropStyle`].
    pub fn attach_with_style(hwnd: isize, style: BackdropStyle) -> Result<Self> {
        Self::attach_with_style_and_matrix(hwnd, style, None)
    }

    fn attach_with_style_and_matrix(
        hwnd: isize,
        style: BackdropStyle,
        custom_color_matrix: Option<[f32; 20]>,
    ) -> Result<Self> {
        if hwnd == 0 {
            return Err(CompositorError::InvalidHwnd(hwnd));
        }
        let hwnd_win = HWND(hwnd as *mut _);
        // SAFETY: `IsWindow` safely validates any HWND value.
        if unsafe { !IsWindow(Some(hwnd_win)).as_bool() } {
            return Err(CompositorError::InvalidHwnd(hwnd));
        }

        // 1. Enable DWM host backdrop brush sampling for this HWND (Windows 11 Build 22000+).
        set_dwm_host_backdrop(hwnd_win, true)?;

        // 2. Ensure a WinRT DispatcherQueue exists on this UI thread.
        ensure_dispatcher_queue()?;

        // 3. Reuse thread-shared WinRT Compositor and bind the non-topmost (`isTopmost = false`)
        //    slot so our HostBackdrop sits strictly underneath Rune's `composition_topmost(true)`
        //    swapchain without allocating duplicate Compositor instances across shell windows.
        let compositor = shared_compositor()?;
        let interop: ICompositorDesktopInterop = compositor.cast().map_err(|e| {
            CompositorError::win32("cast ICompositorDesktopInterop", e.to_string())
        })?;

        // SAFETY: `hwnd_win` is a live window whose `isTopmost = false` composition slot is free.
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd_win, false) }.map_err(|e| {
            CompositorError::win32("CreateDesktopWindowTarget(isTopmost=false)", e.to_string())
        })?;
        // Ensure partial-init failures immediately close `target` so the HWND's `isTopmost = false`
        // DirectComposition slot is released cleanly for subsequent attach retries.
        struct TargetInitGuard(Option<DesktopWindowTarget>);
        impl Drop for TargetInitGuard {
            fn drop(&mut self) {
                if let Some(t) = self.0.take() {
                    let _ = t.SetRoot(None);
                    let _ = t.Close();
                }
            }
        }
        let mut target_guard = TargetInitGuard(Some(target));
        let target_ref = target_guard.0.as_ref().expect("target initialized");

        let root = compositor
            .CreateContainerVisual()
            .map_err(|e| CompositorError::win32("CreateContainerVisual", e.to_string()))?;
        // DComp defaults an all-`Inherit` tree to aliased clips; `Soft` antialiases every child
        // backdrop `GeometricClip` so its edge matches Rune's SDF coverage instead of stair-stepping.
        root.SetBorderMode(CompositionBorderMode::Soft)
            .map_err(|e| CompositorError::win32("ContainerVisual::SetBorderMode", e.to_string()))?;
        target_ref
            .SetRoot(&root)
            .map_err(|e| CompositorError::win32("DesktopWindowTarget::SetRoot", e.to_string()))?;

        // 4. Create HostBackdropBrush + optional D2D1 GaussianBlur/ColorMatrix effect brush (single pass).
        let host_backdrop = compositor
            .CreateHostBackdropBrush()
            .map_err(|e| CompositorError::win32("CreateHostBackdropBrush", e.to_string()))?;

        let raw_backdrop_override = raw_host_backdrop_override_enabled();
        if raw_backdrop_override && style.use_effect_brush {
            eprintln!(
                "[shell-compositor] info: {RAW_HOST_BACKDROP_ENV} enabled; skipping D2D1 effect brush and using raw HostBackdropBrush"
            );
        }
        let use_effect_brush = style.use_effect_brush && !raw_backdrop_override;

        let mut last_fallback_reason = None;
        let (active_brush, effect_factory, blur_sigma_animatable) = if use_effect_brush {
            let matrix =
                custom_color_matrix.unwrap_or_else(|| saturation_color_matrix(style.saturation));
            match try_create_color_matrix_effect_brush(
                &compositor,
                &host_backdrop,
                style.blur_sigma,
                matrix,
            ) {
                Ok((brush, factory, animatable)) => (brush, Some(factory), animatable),
                Err(err) => {
                    let msg = format!(
                        "HostBackdrop D2D1 effect brush failed ({err}); falling back to raw HostBackdropBrush"
                    );
                    eprintln!("[shell-compositor] warning: {msg}");
                    last_fallback_reason = Some(msg);
                    let fallback: CompositionBrush = host_backdrop.cast().map_err(|e| {
                        CompositorError::win32("cast HostBackdropBrush", e.to_string())
                    })?;
                    (fallback, None, false)
                }
            }
        } else {
            let brush: CompositionBrush = host_backdrop
                .cast()
                .map_err(|e| CompositorError::win32("cast HostBackdropBrush", e.to_string()))?;
            (brush, None, false)
        };

        let visual = compositor
            .CreateSpriteVisual()
            .map_err(|e| CompositorError::win32("CreateSpriteVisual", e.to_string()))?;
        visual
            .SetBrush(&active_brush)
            .map_err(|e| CompositorError::win32("SpriteVisual::SetBrush", e.to_string()))?;
        visual
            .SetIsVisible(false)
            .map_err(|e| CompositorError::win32("SpriteVisual::SetIsVisible", e.to_string()))?;

        root.Children()
            .map_err(|e| CompositorError::win32("ContainerVisual::Children", e.to_string()))?
            .InsertAtTop(&visual)
            .map_err(|e| CompositorError::win32("VisualCollection::InsertAtTop", e.to_string()))?;

        // 5. Reuse thread-shared multi-threaded D2D1 factory for continuous `n = 4.0` squircle clips.
        let d2d_factory = match shared_d2d_factory() {
            Ok(factory) => Some(factory),
            Err(err) => {
                let msg = format!(
                    "D2D1CreateFactory failed ({err}); squircle clips will fall back to RoundedRectangleGeometry"
                );
                eprintln!("[shell-compositor] warning: {msg}");
                last_fallback_reason = Some(msg);
                None
            }
        };

        let target = target_guard.0.take().expect("target live");
        Ok(Self {
            hwnd: hwnd_win,
            style,
            custom_color_matrix,
            compositor,
            target,
            root,
            visual,
            extra_visuals: Vec::new(),
            host_backdrop,
            active_brush,
            mist_reach: None,
            effect_factory,
            blur_sigma_animatable,
            d2d_factory,
            clip: ActiveClip::None,
            root_clip: ActiveClip::None,
            root_clip_size_px: None,
            last_region: None,
            last_clip_region: None,
            last_corner_smoothing: FIGMA_CORNER_SMOOTHING_DEFAULT,
            last_opacity: 1.0,
            is_visible: false,
            cleared_hidden: false,
            last_fallback_reason,
            scratch_phys: Vec::new(),
            scratch_regions: Vec::new(),
        })
    }

    /// Updates the `SpriteVisual` offset, size, and continuous Apple-curve (`sm = 0.6`,
    /// `CONTINUOUS_K = 1.52866483`) geometric clip in physical pixels derived from `region` (DIPs)
    /// and `dpi_scale`.
    pub fn update_region(&mut self, region: BackdropRegion, dpi_scale: f32) -> Result<()> {
        self.update_region_with_smoothing(region, dpi_scale, FIGMA_CORNER_SMOOTHING_DEFAULT)
    }

    /// Updates the `SpriteVisual` offset, size, and parameterized Figma `cornerSmoothing`
    /// geometric clip matching `liquid_glass.wgsl`'s `sd_figma_squircle` (`0.0` = circular,
    /// `0.6` = Apple `CONTINUOUS_K`, `1.0` = Menu/Notification full superellipse `K = 2.0, n = 2.75`).
    pub fn update_region_with_smoothing(
        &mut self,
        region: BackdropRegion,
        dpi_scale: f32,
        corner_smoothing: f32,
    ) -> Result<()> {
        let sm = if corner_smoothing.is_finite() {
            corner_smoothing.clamp(0.0, 1.0)
        } else {
            FIGMA_CORNER_SMOOTHING_DEFAULT
        };
        self.update_region_internal(region, dpi_scale, sm)
    }

    /// Updates the `SpriteVisual` offset, size, and circular (`n = 2.0`, `sm = 0.0`)
    /// rounded-rectangle geometric clip in physical pixels, matching Rune's `.radius(r).clip_rounded(r)`
    /// contour for popovers, Control Center, and Spotlight without superellipse corner mismatch.
    pub fn update_circular_rounded_region(
        &mut self,
        region: BackdropRegion,
        dpi_scale: f32,
    ) -> Result<()> {
        self.hide_extra_visuals()?;
        self.update_region_internal(region, dpi_scale, 0.0)
    }

    /// Updates multiple disjoint `HostBackdrop` squircle regions (`sm = 0.6`, Apple continuous
    /// corners) inside a single transparent overlay HWND (e.g. stacked desktop toast notification
    /// banners separated by transparent `10 DIP` gaps).
    pub fn update_regions(&mut self, regions: &[BackdropRegion], dpi_scale: f32) -> Result<()> {
        self.update_regions_with_smoothing(regions, dpi_scale, FIGMA_CORNER_SMOOTHING_DEFAULT)
    }

    /// Alpha-only radial mask centred on the top right corner. The blur is complete over the inner
    /// part, where the glass modules are, and dissolves into the desktop beyond it. `reach` is the
    /// ellipse radius relative to the surface and may exceed `1.0` at a screen edge.
    pub(super) fn mist_alpha_mask(
        &self,
        reach: (f32, f32),
    ) -> windows_core::Result<windows::UI::Composition::CompositionRadialGradientBrush> {
        let gradient = self.compositor.CreateRadialGradientBrush()?;
        let mut center = vec2_zero(SpriteVisual::Size);
        (center.X, center.Y) = (1.0, 0.0);
        gradient.SetEllipseCenter(center)?;
        let mut radius = vec2_zero(SpriteVisual::Size);
        (radius.X, radius.Y) = reach;
        gradient.SetEllipseRadius(radius)?;
        let stops = gradient.ColorStops()?;
        for i in 0..=16 {
            let u = i as f32 / 16.0;
            let weight = 1.0 - u * u * (3.0 - 2.0 * u);
            let offset = MIST_PLATEAU + (1.0 - MIST_PLATEAU) * u;
            let color = windows::UI::Color {
                A: (weight * 255.0).round() as u8,
                R: 255, G: 255, B: 255,
            };
            stops.Append(&self.compositor.CreateColorGradientStopWithOffsetAndColor(offset, color)?)?;
        }
        Ok(gradient)
    }

    /// The active blur seen through [`Self::mist_alpha_mask`].
    fn mist_brush(&self, reach: (f32, f32)) -> windows_core::Result<CompositionBrush> {
        let mask = self.compositor.CreateMaskBrush()?;
        mask.SetSource(&self.active_brush)?;
        mask.SetMask(&self.mist_alpha_mask(reach)?)?;
        mask.cast()
    }

    /// Fades every visible blur region in from nothing over `millis`.
    pub fn fade_in(&self, millis: i64) {
        let start = || -> windows_core::Result<()> {
            let animation = self.compositor.CreateScalarKeyFrameAnimation()?;
            animation.InsertKeyFrame(0.0, 0.0)?;
            animation.InsertKeyFrame(1.0, 1.0)?;
            animation.SetDuration(windows::Foundation::TimeSpan { Duration: millis * 10_000 })?;
            let property = windows_core::HSTRING::from("Opacity");
            self.visual.StartAnimation(&property, &animation)?;
            for slot in self.extra_visuals.iter().filter(|slot| slot.is_visible) {
                slot.visual.StartAnimation(&property, &animation)?;
            }
            Ok(())
        };
        if start().is_ok() {
            self.request_commit();
        }
    }

    /// Attach the blurred, tinted desktop behind a top-bar panel.
    pub fn attach_center_mist_styled(
        hwnd: isize,
        width: i32,
        height: i32,
        reach: (f32, f32),
        mist_style: CenterMistStyle,
    ) -> Result<Self> {
        let style = BackdropStyle {
            blur_sigma: mist_style.blur_sigma(),
            saturation: mist_style.saturation(),
            use_effect_brush: true,
        };
        let mut backdrop =
            Self::attach_with_style_and_matrix(hwnd, style, Some(mist_style.color_matrix()))?;
        backdrop
            .mist_brush(reach)
            .and_then(|brush| backdrop.visual.SetBrush(&brush))
            .map_err(|e| CompositorError::win32("Set panel blur mask", e.to_string()))?;
        backdrop.mist_reach = Some(reach);
        backdrop.update_region(BackdropRegion::new(0., 0., width as f32, height as f32, 0.), 1.)?;
        backdrop.request_commit();
        Ok(backdrop)
    }

    /// Synchronize disjoint continuous-corner cards in a shared client area.
    pub fn sync_panel_regions(
        &mut self,
        cards: &[(f32, f32, f32, f32, f32)],
        offset: (f32, f32),
        dpi_scale: f32,
        reduce_transparency: bool,
    ) -> Result<()> {
        if reduce_transparency || cards.is_empty() {
            return self.atomic_clear_and_hide();
        }
        let mut scratch = std::mem::take(&mut self.scratch_regions);
        scratch.clear();
        scratch.extend(cards.iter().map(|&(x, y, w, h, r)| {
            BackdropRegion::new(x + offset.0, y + offset.1, w, h, r)
        }));
        let res = self.update_regions(&scratch, dpi_scale);
        self.scratch_regions = scratch;
        res
    }

    /// Updates multiple disjoint `HostBackdrop` regions with explicit Figma `cornerSmoothing`
    /// (`0.0` circular, `0.6` Apple continuous, `1.0` full superellipse). Passing an empty slice
    /// (or all zero-area regions) atomically clears and hides every visual.
    pub fn update_regions_with_smoothing(
        &mut self,
        regions: &[BackdropRegion],
        dpi_scale: f32,
        corner_smoothing: f32,
    ) -> Result<()> {
        let eff_sm = if corner_smoothing.is_finite() {
            corner_smoothing.clamp(0.0, 1.0)
        } else {
            FIGMA_CORNER_SMOOTHING_DEFAULT
        };
        self.scratch_phys.clear();
        self.scratch_phys.extend(
            regions
                .iter()
                .map(|r| r.to_physical_px(dpi_scale))
                .filter(|p| !p.is_empty()),
        );

        if self.scratch_phys.is_empty() {
            return self.atomic_clear_and_hide();
        }

        let primary_phys = self.scratch_phys[0];
        let mut needs_commit = update_sprite_visual_region(
            &self.compositor,
            self.d2d_factory.as_ref(),
            &self.visual,
            &mut self.clip,
            &mut self.last_region,
            &mut self.last_clip_region,
            &mut self.last_corner_smoothing,
            &mut self.is_visible,
            &mut self.cleared_hidden,
            &mut self.last_fallback_reason,
            primary_phys,
            eff_sm,
        )?;

        let needed_extra = self.scratch_phys.len().saturating_sub(1);
        while self.extra_visuals.len() < needed_extra {
            let visual = self.compositor.CreateSpriteVisual().map_err(|e| {
                CompositorError::win32("CreateSpriteVisual(extra)", e.to_string())
            })?;
            visual
                .SetBrush(&self.active_brush)
                .map_err(|e| CompositorError::win32("SpriteVisual::SetBrush(extra)", e.to_string()))?;
            visual.SetIsVisible(false).map_err(|e| {
                CompositorError::win32("SpriteVisual::SetIsVisible(extra)", e.to_string())
            })?;
            self.root
                .Children()
                .map_err(|e| CompositorError::win32("ContainerVisual::Children", e.to_string()))?
                .InsertAtTop(&visual)
                .map_err(|e| {
                    CompositorError::win32("VisualCollection::InsertAtTop(extra)", e.to_string())
                })?;
            self.extra_visuals.push(ExtraBackdropSlot {
                visual,
                clip: ActiveClip::None,
                last_region: None,
                last_clip_region: None,
                last_corner_smoothing: eff_sm,
                is_visible: false,
                cleared_hidden: false,
            });
            needs_commit = true;
        }

        for slot_idx in 0..needed_extra {
            let phys = self.scratch_phys[slot_idx + 1];
            let slot = &mut self.extra_visuals[slot_idx];
            if update_sprite_visual_region(
                &self.compositor,
                self.d2d_factory.as_ref(),
                &slot.visual,
                &mut slot.clip,
                &mut slot.last_region,
                &mut slot.last_clip_region,
                &mut slot.last_corner_smoothing,
                &mut slot.is_visible,
                &mut slot.cleared_hidden,
                &mut self.last_fallback_reason,
                phys,
                eff_sm,
            )? {
                needs_commit = true;
            }
        }

        for slot in self.extra_visuals.iter_mut().skip(needed_extra) {
            if slot.is_visible || !slot.cleared_hidden {
                slot.hide(&self.compositor)?;
                needs_commit = true;
            }
        }

        if needs_commit {
            self.request_commit();
        }
        Ok(())
    }

    fn hide_extra_visuals(&mut self) -> Result<bool> {
        let mut changed = false;
        for slot in &mut self.extra_visuals {
            if slot.is_visible || !slot.cleared_hidden {
                slot.hide(&self.compositor)?;
                changed = true;
            }
        }
        Ok(changed)
    }

    fn update_region_internal(
        &mut self,
        region: BackdropRegion,
        dpi_scale: f32,
        corner_smoothing: f32,
    ) -> Result<()> {
        let extra_changed = self.hide_extra_visuals()?;
        let phys = region.to_physical_px(dpi_scale);
        if phys.is_empty() {
            if self.is_visible || !self.cleared_hidden || extra_changed {
                return self.atomic_clear_and_hide();
            }
            self.last_region = Some(phys);
            return Ok(());
        }

        let eff_sm = corner_smoothing.clamp(0.0, 1.0);
        let primary_changed = update_sprite_visual_region(
            &self.compositor,
            self.d2d_factory.as_ref(),
            &self.visual,
            &mut self.clip,
            &mut self.last_region,
            &mut self.last_clip_region,
            &mut self.last_corner_smoothing,
            &mut self.is_visible,
            &mut self.cleared_hidden,
            &mut self.last_fallback_reason,
            phys,
            eff_sm,
        )?;
        if primary_changed || extra_changed {
            self.request_commit();
        }
        Ok(())
    }

    /// Atomically shrinks the geometric clip & visual size to `0x0`, clears cached region state,
    /// hides the primary and all extra `SpriteVisual`s, and commits so no blank frosted-glass
    /// frame ever lingers behind hiding overlays (Volume HUD / Popover / Spotlight / ToastBanner).
    pub fn atomic_clear_and_hide(&mut self) -> Result<()> {
        let extra_changed = self.hide_extra_visuals()?;
        if !self.is_visible && self.last_region.is_none() && self.cleared_hidden {
            if extra_changed {
                self.request_commit();
            }
            return Ok(());
        }
        let _ = match &self.clip {
            ActiveClip::RoundedRect(_, geo) => update_rounded_rect_geometry(geo, 0.0, 0.0, 0.0),
            _ => {
                if let Ok((clip, geo)) = create_rounded_rect_clip(&self.compositor, 0.0, 0.0, 0.0) {
                    if self.visual.SetClip(&clip).is_ok() {
                        std::mem::replace(&mut self.clip, ActiveClip::RoundedRect(clip, geo))
                            .close();
                    } else {
                        let _ = clip.Close();
                        let _ = geo.Close();
                    }
                }
                Ok(())
            }
        };
        let zero_size = vec2_zero(SpriteVisual::Size);
        let _ = self.visual.SetSize(zero_size);
        self.visual
            .SetIsVisible(false)
            .map_err(|e| CompositorError::win32("SpriteVisual::SetIsVisible(false)", e.to_string()))?;
        self.is_visible = false;
        self.last_region = None;
        self.last_clip_region = None;
        self.cleared_hidden = true;
        self.request_commit();
        Ok(())
    }

    /// Hides the backdrop visual without tearing down the `DesktopWindowTarget`.
    pub fn hide(&mut self) -> Result<()> {
        self.atomic_clear_and_hide()
    }

    /// Clips the root `ContainerVisual` strictly to physical window bounds
    /// `[0, width_px] x [0, height_px]` so an internally sliding Dock backdrop (`translate_y > 0`
    /// during auto-hide, maximized dodge, or cross-monitor retraction) never bleeds past
    /// `HWND.bottom` into a stacked lower display.
    pub fn set_bounds_clip_px(&mut self, width_px: f32, height_px: f32) -> Result<()> {
        if !width_px.is_finite() || !height_px.is_finite() || width_px <= 0.0 || height_px <= 0.0 {
            return self.clear_bounds_clip();
        }
        let w = width_px.ceil() as i32;
        let h = height_px.ceil() as i32;
        if self.root_clip_size_px == Some((w, h)) && !matches!(self.root_clip, ActiveClip::None) {
            return Ok(());
        }
        let cw = w as f32;
        let ch = h as f32;
        match &self.root_clip {
            ActiveClip::RoundedRect(_, geo) => {
                update_rounded_rect_geometry(geo, cw, ch, 0.0).map_err(|e| {
                    CompositorError::win32("update_rounded_rect_geometry(root_clip)", e.to_string())
                })?;
            }
            _ => {
                let (clip, geo) =
                    create_rounded_rect_clip(&self.compositor, cw, ch, 0.0).map_err(
                        |e| {
                            CompositorError::win32(
                                "create_rounded_rect_clip(root_clip)",
                                e.to_string(),
                            )
                        },
                    )?;
                self.root.SetClip(&clip).map_err(|e| {
                    CompositorError::win32("ContainerVisual::SetClip(root_clip)", e.to_string())
                })?;
                std::mem::replace(&mut self.root_clip, ActiveClip::RoundedRect(clip, geo)).close();
            }
        }
        self.root_clip_size_px = Some((w, h));
        self.request_commit();
        Ok(())
    }

    /// Clears any outer window-bounds clip previously installed by [`Self::set_bounds_clip_px`].
    pub fn clear_bounds_clip(&mut self) -> Result<()> {
        if matches!(self.root_clip, ActiveClip::None) && self.root_clip_size_px.is_none() {
            return Ok(());
        }
        let _ = self.root.SetClip(None);
        std::mem::replace(&mut self.root_clip, ActiveClip::None).close();
        self.root_clip_size_px = None;
        self.request_commit();
        Ok(())
    }

    /// Returns the currently applied outer window-bounds clip size `(width_px, height_px)`, if any.
    pub fn bounds_clip_size_px(&self) -> Option<(i32, i32)> {
        self.root_clip_size_px
    }

    /// Returns `true` if the backdrop visual is currently visible.
    pub fn is_visible(&self) -> bool {
        self.is_visible
    }

    /// Returns the number of currently visible disjoint backdrop regions (`0` when hidden).
    pub fn active_region_count(&self) -> usize {
        let primary = usize::from(self.is_visible);
        let extra = self.extra_visuals.iter().filter(|s| s.is_visible).count();
        primary + extra
    }

    /// Returns the attached `HWND` as `isize`.
    pub fn hwnd(&self) -> isize {
        self.hwnd.0 as isize
    }
}
