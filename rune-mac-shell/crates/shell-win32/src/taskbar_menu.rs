//! Native Windows taskbar reach for the Dock: while an auto-hiding Dock is revealed, an invisible
//! strip spans the whole bottom edge (like the real taskbar) and forwards right-clicks, so the Dock
//! can open its context menu there.

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetCapture, ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, IDC_ARROW,
    LWA_ALPHA, LoadCursorW, MA_NOACTIVATE, MSG, PostMessageW, RegisterClassW, SW_HIDE,
    SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_SHOWWINDOW, SetLayeredWindowAttributes, SetWindowPos,
    ShowWindow, WM_APP, WM_MOUSEACTIVATE, WM_RBUTTONDOWN, WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_core::w;

/// Height of the Windows 11 taskbar in DIPs.
pub const TASKBAR_STRIP_HEIGHT_DIP: f32 = 48.0;

const WM_APP_SYNC: u32 = WM_APP + 1;

/// Receives a right-click at a physical screen point, on the strip's own thread.
type RightClickCallback = Arc<dyn Fn(i32, i32) + Send + Sync>;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
struct StripState {
    /// `(left, top, right, bottom)` in physical pixels; `None` hides the strip.
    rect: Option<(i32, i32, i32, i32)>,
    dock_hwnd: isize,
}

static STATE: Mutex<StripState> = Mutex::new(StripState { rect: None, dock_hwnd: 0 });
static STRIP_HWND: AtomicIsize = AtomicIsize::new(0);
static THREAD_STARTED: AtomicBool = AtomicBool::new(false);
static RIGHT_CLICK_CALLBACK: OnceLock<RightClickCallback> = OnceLock::new();

/// Registers the handler for right-clicks on the strip. The point can lie over the Dock: the Dock
/// window is click-through until its next tick after the cursor enters it.
pub fn set_taskbar_strip_right_click(callback: RightClickCallback) {
    let _ = RIGHT_CLICK_CALLBACK.set(callback);
}

/// Shows (or hides, with `None`) the bottom-edge strip directly beneath the Dock window.
pub fn sync_taskbar_strip(rect: Option<(i32, i32, i32, i32)>, dock_hwnd: isize) {
    let next = StripState { rect, dock_hwnd };
    {
        let mut state = STATE.lock().unwrap_or_else(|e| e.into_inner());
        if *state == next || (rect.is_none() && state.rect.is_none()) {
            return;
        }
        *state = next;
    }
    post(WM_APP_SYNC);
}

/// Returns `true` while the strip is requested visible.
pub fn taskbar_strip_shown() -> bool {
    STATE.lock().unwrap_or_else(|e| e.into_inner()).rect.is_some()
}

/// Returns `true` if the visible strip contains the screen point.
pub fn taskbar_strip_contains(x: i32, y: i32) -> bool {
    STATE
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .rect
        .is_some_and(|(l, t, r, b)| x >= l && x < r && y >= t && y <= b)
}

fn post(message: u32) {
    if !THREAD_STARTED.swap(true, Ordering::AcqRel) {
        let (tx, rx) = std::sync::mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("shell-taskbar-strip".into())
            .spawn(move || run_window_thread(&tx));
        if spawned.is_err() || rx.recv() != Ok(true) {
            THREAD_STARTED.store(false, Ordering::Release);
            crate::logger::log_warn("taskbar strip window creation failed");
            return;
        }
    }
    let hwnd = STRIP_HWND.load(Ordering::Acquire);
    if hwnd != 0 {
        unsafe {
            let _ = PostMessageW(Some(HWND(hwnd as *mut _)), message, WPARAM(0), LPARAM(0));
        }
    }
}

fn run_window_thread(ready: &std::sync::mpsc::Sender<bool>) {
    let _dpi_guard = crate::dpi::ThreadDpiAwarenessGuard::enter_per_monitor_v2();
    let Some(hwnd) = create_strip_window() else {
        let _ = ready.send(false);
        return;
    };
    STRIP_HWND.store(hwnd.0 as isize, Ordering::Release);
    let _ = ready.send(true);
    let mut msg = MSG::default();
    unsafe {
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
}

fn create_strip_window() -> Option<HWND> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(strip_wnd_proc),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("NanoDockTaskbarStrip"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_LAYERED,
            w!("NanoDockTaskbarStrip"),
            w!(""),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(module.into()),
            None,
        )
        .ok()?;
        // Alpha 1 is invisible to the eye but still receives mouse input.
        SetLayeredWindowAttributes(hwnd, COLORREF(0), 1, LWA_ALPHA).ok()?;
        Some(hwnd)
    }
}

unsafe extern "system" fn strip_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_APP_SYNC => {
            apply_state(hwnd);
            LRESULT(0)
        }
        // Capture keeps press and release together although the Dock window may start taking
        // input between the two.
        WM_RBUTTONDOWN => {
            unsafe {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            unsafe {
                if GetCapture() == hwnd {
                    let _ = ReleaseCapture();
                    let mut pt = POINT::default();
                    if GetCursorPos(&mut pt).is_ok()
                        && let Some(callback) = RIGHT_CLICK_CALLBACK.get()
                    {
                        callback(pt.x, pt.y);
                    }
                }
            }
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn apply_state(hwnd: HWND) {
    let state = *STATE.lock().unwrap_or_else(|e| e.into_inner());
    unsafe {
        match state.rect {
            Some((l, t, r, b)) => {
                let after = (state.dock_hwnd != 0).then_some(HWND(state.dock_hwnd as *mut _));
                let _ = SetWindowPos(
                    hwnd,
                    after,
                    l,
                    t,
                    r - l,
                    b - t,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER | SWP_SHOWWINDOW,
                );
            }
            None => {
                let _ = ShowWindow(hwnd, SW_HIDE);
            }
        }
    }
}
