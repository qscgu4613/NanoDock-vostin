//! Resizable desktop windows with application-drawn titlebars and controls.

use crate::state::ShellRuntime;
use rune::{App, AppSpec, WindowOptions};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE, DwmSetWindowAttribute};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass};
use windows::Win32::UI::WindowsAndMessaging::{
    GWL_STYLE, GetWindowLongPtrW, GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT,
    HTRIGHT, HTTOP, HTTOPLEFT, HTTOPRIGHT, IsZoomed, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER, SetWindowLongPtrW, SetWindowPos, WM_NCDESTROY,
    WM_NCHITTEST, WS_THICKFRAME,
};

pub(crate) fn app<S: 'static>(spec: AppSpec<S>) -> App<S> {
    App::new(spec).compositor(macos_optical::OpticalCompositor::new())
}

/// Called on the owning UI thread for every new or recreated native window.
pub(crate) fn prepare_window(raw: isize) {
    shell_win32::apply_process_icon_to_hwnd(raw);
    let hwnd = HWND(raw as *mut _);
    // SAFETY: Rune supplies a live HWND. The subclass has no borrowed state and
    // installing the same callback and ID again updates the existing entry.
    unsafe {
        if shell_compositor::is_win11_or_newer() {
            let color = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                (&raw const color).cast(),
                size_of_val(&color) as u32,
            );
        }
        let style = GetWindowLongPtrW(hwnd, GWL_STYLE) as u32;
        if (style & WS_THICKFRAME.0) == 0 {
            SetWindowLongPtrW(hwnd, GWL_STYLE, (style | WS_THICKFRAME.0) as isize);
        }
        if !SetWindowSubclass(hwnd, Some(resize_proc), 1, 0).as_bool() {
            shell_win32::log_warn("[NanoDock] Failed to install window resize hit testing");
        }
        // Trigger `WM_NCCALCSIZE(wparam = 1)` immediately so winit's borderless handler expands
        // `rcClient` to match `rcWindow`. Otherwise windows created with explicit physical size
        // and position retain Win32's default `WS_CAPTION | WS_THICKFRAME` inset (`rcClient <
        // rcWindow`), exposing transparent dead bands in DWM thumbnails and offsetting edge hits.
        let _ = SetWindowPos(
            hwnd,
            None,
            0,
            0,
            0,
            0,
            SWP_NOMOVE
                | SWP_NOSIZE
                | SWP_NOZORDER
                | SWP_NOACTIVATE
                | SWP_FRAMECHANGED
                | SWP_NOOWNERZORDER,
        );
    }
}

unsafe extern "system" fn resize_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    id: usize,
    _: usize,
) -> LRESULT {
    // SAFETY: The callback runs on this HWND's thread until WM_NCDESTROY.
    unsafe {
        if message == WM_NCDESTROY {
            let _ = RemoveWindowSubclass(hwnd, Some(resize_proc), id);
        } else if message == WM_NCHITTEST && !IsZoomed(hwnd).as_bool() {
            let mut rect = RECT::default();
            if GetWindowRect(hwnd, &mut rect).is_ok() {
                // Both packed screen coordinates are signed on secondary monitors.
                let x = i32::from(lparam.0 as i16);
                let y = i32::from((lparam.0 >> 16) as i16);
                if let Some(hit) = resize_hit(rect, x, y, GetDpiForWindow(hwnd)) {
                    return LRESULT(hit as isize);
                }
            }
        }
        DefSubclassProc(hwnd, message, wparam, lparam)
    }
}

fn resize_hit(rect: RECT, x: i32, y: i32, dpi: u32) -> Option<u32> {
    if !(rect.left..rect.right).contains(&x) || !(rect.top..rect.bottom).contains(&y) {
        return None;
    }
    let scale_dip = |dip: i32| (dip * dpi.max(96) as i32 + 48) / 96;
    // Forgiving 8 DIP grab strip along straight edges plus rounded-corner diagonal zones
    // (windows clip to a 16 DIP continuous superellipse whose outer ~4.7 DIP corner vertex is
    // transparent click-through under DirectComposition). Keep top-right narrow so the Close
    // caption button stays easy to click.
    let edge = scale_dip(8);
    let top_right_edge = scale_dip(5);
    let corner = scale_dip(16);
    let corner_diag = scale_dip(22);
    let left = x - rect.left;
    let right = rect.right - 1 - x;
    let top = y - rect.top;
    let bottom = rect.bottom - 1 - y;

    if left + top < corner_diag {
        return Some(HTTOPLEFT);
    }
    if left + bottom < corner_diag {
        return Some(HTBOTTOMLEFT);
    }
    if right + bottom < corner_diag {
        return Some(HTBOTTOMRIGHT);
    }
    if right < corner && top < corner && right.min(top) < top_right_edge {
        return Some(HTTOPRIGHT);
    }
    if left.min(right).min(top).min(bottom) >= edge {
        return None;
    }
    // Near the top-right caption control strip, only allow the narrow outer edge for resize so
    // clicking caption buttons (Minimize / Maximize / Close) is never intercepted.
    let caption_w = scale_dip(126);
    if right < caption_w && top < edge && top >= top_right_edge && right >= top_right_edge {
        return None;
    }
    Some(match (left < corner, right < corner, top < corner, bottom < corner) {
        (true, _, true, _) => HTTOPLEFT,
        (_, true, true, _) => HTTOPRIGHT,
        (true, _, _, true) => HTBOTTOMLEFT,
        (_, true, _, true) => HTBOTTOMRIGHT,
        (true, _, _, _) => HTLEFT,
        (_, true, _, _) => HTRIGHT,
        (_, _, true, _) => HTTOP,
        _ => HTBOTTOM,
    })
}

pub(crate) fn options(
    runtime: &ShellRuntime,
    logical: (f32, f32),
    minimum: (f32, f32),
    visible: bool,
    cascade: usize,
) -> WindowOptions {
    let layout = runtime.current_layout();
    let scale = (layout.scale as f32).max(0.5);
    let size = (
        (logical.0 * scale).round() as u32,
        (logical.1 * scale).round() as u32,
    );
    let offset = ((cascade % 6) as f32 * 26.0 * scale).round() as i32;
    let place = |origin: i32, available: u32, extent: u32| {
        let margin = available.saturating_sub(extent) as i32 / 2;
        origin + margin + offset.min(margin)
    };
    let pos = (
        place(layout.monitor_origin.0, layout.monitor_size_px.0, size.0),
        place(layout.monitor_origin.1, layout.monitor_size_px.1, size.1),
    );
    let mut options = WindowOptions::default()
        .transparent(true)
        // Let the transparent surface own the entire rounded outline. Win32
        // still performs the resize loop when resize_proc returns an edge.
        .borderless(true)
        .always_on_top(false)
        .resizable(true)
        .min_size(minimum)
        .position(pos)
        .visible(visible)
        .windows(|w| {
            w.tool_window(false)
                .skip_taskbar(false)
                .no_activate(false)
                .composition_topmost(false)
                .undecorated_shadow(false)
        });
    options.physical_size = (!runtime.is_headless).then_some(size);
    options
}

pub(crate) use crate::state::window_focus::{
    present_own_app_window, present_window_handle, record_focus_window, register_focus_window,
    unregister_focus_window,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rounded_windows_resize_only_at_the_edges_on_scaled_secondary_displays() {
        let rect = RECT {
            left: -1600,
            top: -900,
            right: -100,
            bottom: -100,
        };
        for (x, y, hit) in [
            (-1599, -500, HTLEFT),
            (-101, -500, HTRIGHT),
            (-800, -899, HTTOP),
            (-800, -101, HTBOTTOM),
            (-1584, -884, HTTOPLEFT),
            (-112, -896, HTTOPRIGHT),
            (-1584, -116, HTBOTTOMLEFT),
            (-116, -116, HTBOTTOMRIGHT),
        ] {
            assert_eq!(resize_hit(rect, x, y, 168), Some(hit));
        }
        // Inside rounded bottom-right corner arc (`left/right/bottom >= edge` individually,
        // yet inside the 22 DIP diagonal corner band).
        assert_eq!(resize_hit(rect, -110, -110, 96), Some(HTBOTTOMRIGHT));
        assert_eq!(resize_hit(rect, -800, -891, 96), None);
        assert_eq!(resize_hit(rect, -800, -891, 168), Some(HTTOP));
        // Close caption button interior at top-right stays clickable (HTCLIENT).
        assert_eq!(resize_hit(rect, -115, -888, 96), None);
        assert_eq!(resize_hit(rect, -1575, -875, 168), None);
        assert_eq!(resize_hit(rect, -100, -500, 168), None);
        assert_eq!(resize_hit(rect, -800, -100, 168), None);
    }
}
