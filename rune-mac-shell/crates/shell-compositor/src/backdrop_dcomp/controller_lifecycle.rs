//! Blur-sigma live updates, read-only accessors, and LIFO COM/WinRT cleanup for
//! [`HostBackdropController`].

use windows::Win32::UI::WindowsAndMessaging::IsWindow;
use windows::UI::Composition::CompositionEffectBrush;
use windows_core::{HSTRING, Interface};

use crate::{CompositorError, Result};

use super::super::geometry_interop::ActiveClip;
use super::super::thread_state::set_dwm_host_backdrop;
use super::super::{
    BLUR_SIGMA_ANIMATABLE_PROP, BackdropStyle, PhysicalBackdropRegion, saturation_color_matrix,
    try_create_color_matrix_effect_brush,
};
use super::HostBackdropController;

impl HostBackdropController {
    /// Updates the DirectComposition root visual opacity in `[0.0, 1.0]` so behind-window DWM
    /// blur fades smoothly in lockstep with Rune open/close transitions.
    pub fn set_opacity(&mut self, opacity: f32) -> Result<()> {
        if !opacity.is_finite() {
            return Ok(());
        }
        let clamped = opacity.clamp(0.0, 1.0);
        if (self.last_opacity - clamped).abs() < 1e-3 {
            return Ok(());
        }
        self.root
            .SetOpacity(clamped)
            .map_err(|e| CompositorError::win32("ContainerVisual::SetOpacity", e.to_string()))?;
        self.last_opacity = clamped;
        self.request_commit();
        Ok(())
    }

    /// Change the single-surface blur without recreating the window target or its clip.
    pub fn set_blur_sigma(&mut self, sigma: f32) -> Result<()> {
        if !sigma.is_finite() {
            return Ok(());
        }
        let sigma = sigma.clamp(0.0, 250.0);
        if (self.style.blur_sigma - sigma).abs() < 1e-4 || !self.uses_effect_brush() {
            return Ok(());
        }
        // Fast path: live-update the animatable `BackdropBlur.StandardDeviation` scalar property
        // directly on the active `CompositionEffectBrush` (zero COM/EffectFactory rebuild).
        if self.blur_sigma_animatable
            && let Ok(effect_brush) = self.active_brush.cast::<CompositionEffectBrush>()
            && let Ok(props) = effect_brush.Properties()
            && props
                .InsertScalar(&HSTRING::from(BLUR_SIGMA_ANIMATABLE_PROP), sigma)
                .is_ok()
        {
            self.style.blur_sigma = sigma;
            self.request_commit();
            return Ok(());
        }

        // Smooth fallback: rebuild the effect brush while preserving any custom tint ColorMatrix
        // and closing the replaced COM objects cleanly.
        let style = BackdropStyle {
            blur_sigma: sigma,
            ..self.style
        };
        let matrix = self
            .custom_color_matrix
            .unwrap_or_else(|| saturation_color_matrix(style.saturation));
        let (brush, factory, animatable) = try_create_color_matrix_effect_brush(
            &self.compositor,
            &self.host_backdrop,
            style.blur_sigma,
            matrix,
        )
        .map_err(|e| CompositorError::win32("Update backdrop blur", e.to_string()))?;

        let old_brush = std::mem::replace(&mut self.active_brush, brush);
        let old_factory = self.effect_factory.replace(factory);
        let old_animatable = self.blur_sigma_animatable;
        self.blur_sigma_animatable = animatable;

        let apply_res = if let Some(reach) = self.mist_reach {
            self.mist_brush(reach)
                .and_then(|masked| self.visual.SetBrush(&masked))
        } else {
            self.visual.SetBrush(&self.active_brush)
        };
        if let Err(e) = apply_res {
            let new_brush = std::mem::replace(&mut self.active_brush, old_brush);
            let new_factory = std::mem::replace(&mut self.effect_factory, old_factory);
            self.blur_sigma_animatable = old_animatable;
            let _ = new_brush.Close();
            if let Some(f) = new_factory {
                let _ = f.Close();
            }
            return Err(CompositorError::win32("Update backdrop brush", e.to_string()));
        }
        for slot in &self.extra_visuals {
            let _ = slot.visual.SetBrush(&self.active_brush);
        }
        let _ = old_brush.Close();
        if let Some(f) = old_factory {
            let _ = f.Close();
        }
        self.style = style;
        self.request_commit();
        Ok(())
    }

    #[cfg(test)]
    pub(crate) fn active_brush_raw_ptr(&self) -> *mut core::ffi::c_void {
        self.active_brush.as_raw()
    }

    #[cfg(test)]
    pub(crate) fn is_blur_sigma_animatable(&self) -> bool {
        self.blur_sigma_animatable
    }

    /// Returns the [`BackdropStyle`] (`blur_sigma`, `saturation`, `use_effect_brush`) bound to
    /// this DirectComposition `HostBackdrop` visual.
    #[inline]
    pub const fn style(&self) -> BackdropStyle {
        self.style
    }

    /// Returns `true` if the enhanced D2D1 `GaussianBlur` + `ColorMatrix` effect brush is active.
    pub fn uses_effect_brush(&self) -> bool {
        self.effect_factory.is_some()
    }

    /// Returns `true` if the active clip is a continuous `n = 4.0` superellipse `CompositionPath`.
    pub fn uses_squircle_clip(&self) -> bool {
        self.clip.is_squircle()
    }

    /// Returns the most recently committed physical-pixel backdrop region, or `None` when hidden
    /// or not yet updated.
    pub fn last_physical_region(&self) -> Option<PhysicalBackdropRegion> {
        self.last_region
    }

    /// Returns the most recent fallback diagnostic message if the D2D1 effect brush or squircle
    /// geometry had to fall back, or `None` when running at full optical fidelity.
    pub fn last_fallback_reason(&self) -> Option<&str> {
        self.last_fallback_reason.as_deref()
    }

    /// Visibility, opacity and geometry of every blurred region, for the diagnostic log.
    pub fn debug_state(&self) -> String {
        let describe = |visual: &windows::UI::Composition::SpriteVisual, shown: bool| {
            let size = visual.Size().map_or((0.0, 0.0), |s| (s.X, s.Y));
            let offset = visual.Offset().map_or((0.0, 0.0), |o| (o.X, o.Y));
            format!(
                "[shown={shown} visible={:?} opacity={:?} at={offset:?} size={size:?}]",
                visual.IsVisible().ok(),
                visual.Opacity().ok(),
            )
        };
        let mut out = describe(&self.visual, self.is_visible);
        for slot in &self.extra_visuals {
            out.push_str(&describe(&slot.visual, slot.is_visible));
        }
        out
    }

    pub(super) fn request_commit(&self) {
        // Fire-and-forget asynchronous composition commit; never blocks the UI thread.
        let _ = self.compositor.RequestCommitAsync();
    }
}

impl Drop for HostBackdropController {
    fn drop(&mut self) {
        let clip = std::mem::replace(&mut self.clip, ActiveClip::None);
        clip.close();
        let root_clip = std::mem::replace(&mut self.root_clip, ActiveClip::None);
        let _ = self.root.SetClip(None);
        root_clip.close();

        // Best-effort COM/WinRT cleanup in reverse creation order: detach brush & child visuals
        // before closing them, detach the HWND root, and commit on the thread-shared Compositor
        // so DWM retires server-side resources even when sibling shell windows sit at 0 FPS idle.
        let _ = self.visual.SetClip(None);
        let _ = self.visual.SetBrush(None);
        if let Ok(children) = self.root.Children() {
            let _ = children.RemoveAll();
        }
        for slot in self.extra_visuals.drain(..) {
            slot.close();
        }
        let _ = self.visual.Close();
        let _ = self.active_brush.Close();
        if let Some(factory) = self.effect_factory.take() {
            let _ = factory.Close();
        }
        let _ = self.host_backdrop.Close();
        let _ = self.target.SetRoot(None);
        let _ = self.target.Close();
        let _ = self.root.Close();
        let _ = self.compositor.RequestCommitAsync();
        // NOTE: `self.compositor` is thread-shared across all shell windows; never `.Close()` it
        // here or active MenuBar/Dock HostBackdrops on the same thread would lose their visuals.

        // SAFETY: Best-effort attribute cleanup only if the HWND is still live.
        unsafe {
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = set_dwm_host_backdrop(self.hwnd, false);
            }
        }
    }
}
