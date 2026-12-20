//! Native NanoFiles windows in focus order. Rune owns each controller through
//! its window callbacks. The registry must not keep closed hosts alive.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use super::controller::FilesWindowController;
use super::host;
use crate::state::ShellRuntime;
use rune::WindowSpec;

pub(super) type Controller = Arc<Mutex<FilesWindowController>>;
type WindowRef = Weak<Mutex<FilesWindowController>>;

static WINDOWS: Mutex<Vec<(String, WindowRef)>> = Mutex::new(Vec::new());
static NEXT_WINDOW: AtomicU64 = AtomicU64::new(1);

pub(super) fn register(key: &str, controller: &Controller) {
    let mut windows = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    windows.retain(|(id, weak)| id != key && weak.strong_count() > 0);
    windows.push((key.to_owned(), Arc::downgrade(controller)));
}

pub(super) fn unregister(key: &str) {
    WINDOWS
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .retain(|(id, _)| id != key);
}

pub(super) fn focus(key: &str) {
    let mut windows = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(index) = windows.iter().position(|(id, _)| id == key) {
        windows[index..].rotate_left(1);
    }
}

pub(super) fn find(key: &str) -> Option<Controller> {
    let windows = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    windows.iter().find(|(id, _)| id == key)?.1.upgrade()
}

pub(super) fn live() -> Vec<Controller> {
    let windows = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    windows
        .iter()
        .filter_map(|(_, weak)| weak.upgrade())
        .collect()
}

pub(super) fn preferred(primary: &WindowRef) -> WindowRef {
    let windows = WINDOWS.lock().unwrap_or_else(|e| e.into_inner());
    windows
        .iter()
        .rev()
        .find(|(_, weak)| weak.strong_count() > 0)
        .map_or_else(|| primary.clone(), |(_, weak)| weak.clone())
}

/// Win+E owns a new window as soon as its UI task is queued. Waiting for
/// first paint here used to turn a slow frame into an Explorer launch.
pub(super) fn open_new(runtime: &Weak<ShellRuntime>) -> bool {
    let Some(rt) = runtime.upgrade() else {
        return false;
    };
    if rt.is_headless {
        return false;
    }
    let runtime = runtime.clone();
    rt.menubar_handle.update_if(move |_, _| {
        if let Some(runtime) = runtime.upgrade() {
            spawn_on_ui(&runtime, None);
        }
        false
    });
    true
}

pub(super) fn spawn_on_ui(runtime: &Arc<ShellRuntime>, path: Option<std::path::PathBuf>) {
    spawn_window_on_ui(runtime, move |ctrl, weak| ctrl.open_window(weak, path));
}

pub(super) fn spawn_on_ui_reveal(
    runtime: &Arc<ShellRuntime>,
    dir: std::path::PathBuf,
    select: Option<std::path::PathBuf>,
) {
    spawn_window_on_ui(runtime, move |ctrl, weak| {
        ctrl.reveal_in_window(weak, dir, select)
    });
}

fn spawn_window_on_ui(
    runtime: &Arc<ShellRuntime>,
    init: impl FnOnce(&mut FilesWindowController, &WindowRef) + Send + 'static,
) {
    let theme = (
        runtime.effective_dark_theme(),
        runtime.effective_reduce_transparency(),
    );
    let (app, controller) = host::build_window(runtime, theme, false, None);
    let id = NEXT_WINDOW.fetch_add(1, Ordering::Relaxed);
    let options = host::files_window_options(runtime, true, live().len());
    let app = app.on_open_failed(|_, reason, _| {
        shell_win32::log_warn(format!("[NanoFiles] Window creation failed: {reason}"));
    });
    let mut init = Some(init);
    let spec = WindowSpec::from_app(format!("files-{id}"), app)
        .options(options)
        .on_created(move |window| {
            let hwnd = crate::app::bootstrap::extract_win32_hwnd(&window).unwrap_or(0);
            if let Some(init) = init.take()
                && let Ok(mut ctrl) = controller.lock()
            {
                if ctrl.hwnd == 0 && hwnd != 0 {
                    ctrl.hwnd = hwnd;
                }
                init(&mut ctrl, &Arc::downgrade(&controller));
            }
            // Focus via clean Win32 activation (`SetForegroundWindow` + `AttachThreadInput`)
            // rather than `window.focus()` (`winit::force_window_active`), avoiding synthetic
            // `VK_LMENU | KEYEVENTF_EXTENDEDKEY` `SendInput` pulses right after `Win+E`.
            if hwnd != 0 {
                let _ = shell_win32::restore_window_preserve_others(hwnd);
            }
        });
    rune::open_window(spec);
}
