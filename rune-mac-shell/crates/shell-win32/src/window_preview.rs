//! UI-thread-owned, non-activating transparent DWM preview behind the Dock thumbnails.

use std::cell::RefCell;
use std::sync::Once;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{
    DWM_THUMBNAIL_PROPERTIES, DWM_TNP_RECTDESTINATION, DWM_TNP_VISIBLE, DWMWA_BORDER_COLOR,
    DWMWA_COLOR_NONE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
    DwmExtendFrameIntoClientArea, DwmQueryThumbnailSourceSize, DwmRegisterThumbnail,
    DwmSetWindowAttribute, DwmUnregisterThumbnail, DwmUpdateThumbnailProperties,
};
use windows::Win32::Graphics::Gdi::{
    BLACK_BRUSH, BeginPaint, EndPaint, FillRect, GetMonitorInfoW, GetStockObject, HBRUSH, HDC,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow, PAINTSTRUCT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::MARGINS;
use windows::Win32::UI::WindowsAndMessaging::{
    CS_HREDRAW, CS_VREDRAW, CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect,
    HTTRANSPARENT, IsWindow, RegisterClassExW, SW_HIDE, SWP_NOACTIVATE, SWP_SHOWWINDOW,
    SetWindowPos, ShowWindow, WM_ERASEBKGND, WM_NCHITTEST, WM_PAINT, WNDCLASSEXW, WS_EX_NOACTIVATE,
    WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::core::{PCWSTR, w};

const PREVIEW_HOST_CLASS: PCWSTR = w!("NanoDockWindowPreviewHost");
static PREVIEW_CLASS_REG: Once = Once::new();

thread_local! {
    static PREVIEW: RefCell<Option<Preview>> = const { RefCell::new(None) };
}

struct Preview {
    window: HWND,
    thumbnail: isize,
}

impl Drop for Preview {
    fn drop(&mut self) {
        unsafe {
            if self.thumbnail != 0 {
                let _ = DwmUnregisterThumbnail(self.thumbnail);
                self.thumbnail = 0;
            }
            if !self.window.0.is_null() && IsWindow(Some(self.window)).as_bool() {
                let _ = DestroyWindow(self.window);
            }
        }
    }
}

unsafe extern "system" fn preview_host_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_NCHITTEST => LRESULT(HTTRANSPARENT as isize),
        WM_ERASEBKGND => unsafe {
            let hdc = HDC(wparam.0 as *mut _);
            let mut rc = RECT::default();
            if GetClientRect(hwnd, &mut rc).is_ok() {
                let brush = HBRUSH(GetStockObject(BLACK_BRUSH).0);
                let _ = FillRect(hdc, &rc, brush);
            }
            LRESULT(1)
        },
        WM_PAINT => unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if !hdc.0.is_null() {
                let brush = HBRUSH(GetStockObject(BLACK_BRUSH).0);
                let _ = FillRect(hdc, &ps.rcPaint, brush);
            }
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        },
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn ensure_preview_host_class_registered() {
    PREVIEW_CLASS_REG.call_once(|| unsafe {
        let hinstance = GetModuleHandleW(None).unwrap_or_default().into();
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(preview_host_wnd_proc),
            hInstance: hinstance,
            hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0),
            lpszClassName: PREVIEW_HOST_CLASS,
            ..Default::default()
        };
        let _ = RegisterClassExW(&wc);
    });
}

fn preview_bounds(work: RECT, source_width: i32, source_height: i32) -> Option<RECT> {
    let width = work.right - work.left;
    let height = work.bottom - work.top;
    if width <= 0 || height <= 0 || source_width <= 0 || source_height <= 0 {
        return None;
    }
    let scale = (f64::from(width) / f64::from(source_width))
        .min(f64::from(height) / f64::from(source_height))
        .min(1.0);
    let w = (f64::from(source_width) * scale).round().max(1.0) as i32;
    let h = (f64::from(source_height) * scale).round().max(1.0) as i32;
    let left = work.left + (width - w) / 2;
    let top = work.top + (height - h) / 2;
    Some(RECT { left, top, right: left + w, bottom: top + h })
}

impl Preview {
    fn create_hidden_host(x: i32, y: i32) -> Option<Self> {
        ensure_preview_host_class_registered();
        unsafe {
            let hinstance = GetModuleHandleW(None).ok().map(Into::into);
            // Host the DWM thumbnail on a click-through, non-layered popup with a full-sheet
            // transparent DWM glass frame (`BLACK_BRUSH` + `DwmExtendFrameIntoClientArea(-1)`).
            // Unlike `"STATIC"` (`COLOR_BTNFACE` `#F0F0F0` + `LWA_ALPHA(255)`), alpha=0 pixels
            // around rounded NanoDock windows and DWM shadows stay 100% transparent with no white
            // box or corner artifacts.
            let window = CreateWindowExW(
                WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT,
                PREVIEW_HOST_CLASS,
                None,
                WS_POPUP,
                x,
                y,
                1,
                1,
                None,
                None,
                hinstance,
                None,
            )
            .ok()?;
            let margins = MARGINS {
                cxLeftWidth: -1,
                cxRightWidth: -1,
                cyTopHeight: -1,
                cyBottomHeight: -1,
            };
            let _ = DwmExtendFrameIntoClientArea(window, &margins);
            let corner = DWMWCP_DONOTROUND;
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_WINDOW_CORNER_PREFERENCE,
                (&raw const corner).cast(),
                size_of_val(&corner) as u32,
            );
            let no_border = DWMWA_COLOR_NONE;
            let _ = DwmSetWindowAttribute(
                window,
                DWMWA_BORDER_COLOR,
                (&raw const no_border).cast(),
                size_of_val(&no_border) as u32,
            );
            Some(Self {
                window,
                thumbnail: 0,
            })
        }
    }

    fn hide(&mut self) {
        unsafe {
            if self.thumbnail != 0 {
                let _ = DwmUnregisterThumbnail(self.thumbnail);
                self.thumbnail = 0;
            }
            if !self.window.0.is_null() && IsWindow(Some(self.window)).as_bool() {
                let _ = ShowWindow(self.window, SW_HIDE);
            }
        }
    }

    fn show(&mut self, bubble: HWND, source: HWND) -> bool {
        self.hide();
        // Both HWNDs are borrowed. The preview reuses its hidden destination window across hover
        // visits to avoid repeated `CreateWindowExW`/`DestroyWindow` churn.
        unsafe {
            if !IsWindow(Some(bubble)).as_bool() || !IsWindow(Some(source)).as_bool() {
                return false;
            }
            let monitor = MonitorFromWindow(bubble, MONITOR_DEFAULTTONEAREST);
            let mut info = MONITORINFO {
                cbSize: size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(monitor, &mut info).ok().is_err() {
                return false;
            }
            let Ok(thumb) = DwmRegisterThumbnail(self.window, source) else {
                return false;
            };
            self.thumbnail = thumb;
            let Ok(size) = DwmQueryThumbnailSourceSize(thumb) else {
                self.hide();
                return false;
            };
            let Some(bounds) = preview_bounds(info.rcWork, size.cx, size.cy) else {
                self.hide();
                return false;
            };
            let width = bounds.right - bounds.left;
            let height = bounds.bottom - bounds.top;
            if DwmUpdateThumbnailProperties(
                thumb,
                &DWM_THUMBNAIL_PROPERTIES {
                    dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE,
                    rcDestination: RECT {
                        left: 0,
                        top: 0,
                        right: width,
                        bottom: height,
                    },
                    fVisible: true.into(),
                    ..Default::default()
                },
            )
            .is_err()
            {
                self.hide();
                return false;
            }
            if SetWindowPos(
                self.window,
                Some(bubble),
                bounds.left,
                bounds.top,
                width,
                height,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            )
            .is_err()
            {
                self.hide();
                return false;
            }
            true
        }
    }
}

/// Show the entire source at up to its native size without restoring or focusing it.
/// Call on the popover's UI thread. Passing `None` hides the preview and releases the DWM
/// thumbnail while keeping the hidden target window reusable for subsequent hover visits.
pub fn show_window_preview(bubble: isize, source: Option<isize>) {
    PREVIEW.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(hwnd) = source else {
            if let Some(preview) = guard.as_mut() {
                preview.hide();
            }
            return;
        };
        let bubble_hwnd = HWND(bubble as *mut _);
        let source_hwnd = HWND(hwnd as *mut _);
        let needs_create = guard
            .as_ref()
            .is_none_or(|p| p.window.0.is_null() || !unsafe { IsWindow(Some(p.window)) }.as_bool());
        if needs_create {
            *guard = Preview::create_hidden_host(0, 0);
        }
        if let Some(preview) = guard.as_mut() {
            let _ = preview.show(bubble_hwnd, source_hwnd);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_preview_preserves_native_size_and_fits_portrait_and_wide_windows() {
        let work = RECT { left: -1600, top: 40, right: 0, bottom: 1040 };
        assert_eq!(
            preview_bounds(work, 800, 600),
            Some(RECT { left: -1200, top: 240, right: -400, bottom: 840 })
        );
        assert_eq!(
            preview_bounds(work, 900, 1800),
            Some(RECT { left: -1050, top: 40, right: -550, bottom: 1040 })
        );
        assert_eq!(
            preview_bounds(work, 3200, 1200),
            Some(RECT { left: -1600, top: 240, right: 0, bottom: 840 })
        );
        assert_eq!(preview_bounds(work, 0, 1200), None);
    }
}
