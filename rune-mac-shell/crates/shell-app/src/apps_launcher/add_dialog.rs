// Standalone "Add Applications" drop-zone & multi-select picker window specification.

use std::sync::Arc;

use shell_ui::add_apps_dialog::{AddAppsDialogState, SIZE, view};

use crate::state::ShellRuntime;

fn dialog_window_options(
    runtime: &ShellRuntime,
    logical: (f32, f32),
    visible: bool,
) -> rune::WindowOptions {
    let layout = runtime.current_layout();
    let size = (
        (logical.0 * layout.scale as f32).round() as u32,
        (logical.1 * layout.scale as f32).round() as u32,
    );
    let pos = (
        layout.monitor_origin.0 + layout.monitor_size_px.0.saturating_sub(size.0) as i32 / 2,
        layout.monitor_origin.1 + layout.monitor_size_px.1.saturating_sub(size.1) as i32 / 2,
    );
    let mut opts = rune::WindowOptions::default()
        .transparent(true)
        .borderless(true)
        .always_on_top(false)
        .resizable(false)
        .position(pos)
        .visible(visible)
        .windows(|w| {
            w.tool_window(false)
                .skip_taskbar(false)
                .no_activate(false)
                .composition_topmost(false)
                .undecorated_shadow(false)
        });
    opts.physical_size = (!runtime.is_headless).then_some(size);
    opts
}

pub(crate) fn add_apps_dialog_spec(runtime: &Arc<ShellRuntime>, visible: bool) -> rune::AnyWindowSpec {
    let spec = rune::AppSpec {
        scenes: &[
            ("add-apps-light", |s: &mut AddAppsDialogState| s.dark = false),
            ("add-apps-dark", |s: &mut AddAppsDialogState| s.dark = true),
            ("add-apps-rt", |s: &mut AddAppsDialogState| {
                s.dark = true;
                s.reduced = true;
            }),
        ],
        ..rune::AppSpec::new("NanoDock · Add Applications", SIZE, AddAppsDialogState::default, view)
    };
    let mut app = rune::App::new(spec)
        .compositor(macos_optical::OpticalCompositor::new());
    if !runtime.is_headless {
        app = app
            .windowless()
            .release_gpu_when_closed()
            .on_window(|handle| {
                let hwnd = handle
                    .with_raw_handle(|raw| match raw.as_raw() {
                        rune::raw_window_handle::RawWindowHandle::Win32(win32) => {
                            Some(win32.hwnd.get())
                        }
                        _ => None,
                    })
                    .ok()
                    .flatten();
                if let Some(hwnd) = hwnd {
                    use windows::Win32::Foundation::HWND;
                    use windows::Win32::UI::WindowsAndMessaging::{
                        SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
                        SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
                    };
                    unsafe {
                        let _ = SetWindowPos(
                            HWND(hwnd as *mut _),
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
            });
    }
    let _ = runtime.add_apps_dialog.set(app.handle());
    rune::WindowSpec::from_app("add_apps_dialog", app)
        .options(dialog_window_options(runtime, SIZE, visible))
        .boxed()
}
