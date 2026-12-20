use crate::app::standalone;

pub(crate) fn gallery_spec(
    runtime: &std::sync::Arc<crate::state::ShellRuntime>,
    visible: bool,
    controller: &std::sync::Arc<std::sync::Mutex<crate::widgets::DesktopWidgetsController>>,
) -> rune::AnyWindowSpec {
    use shell_ui::popover::gallery_window::{Gallery, SIZE, view};
    let spec = rune::AppSpec {
        scenes: &[
            ("library-light", |s: &mut Gallery| s.dark = false),
            ("library-dark", |s: &mut Gallery| s.dark = true),
            ("library-rt", |s: &mut Gallery| {
                s.dark = true;
                s.reduced = true;
            }),
            ("library-tiled-light", |s: &mut Gallery| {
                s.dark = false;
                s.tiled_sidebar = true;
            }),
            ("library-tiled-dark", |s: &mut Gallery| {
                s.dark = true;
                s.tiled_sidebar = true;
            }),
            ("library-tiled-rt", |s: &mut Gallery| {
                s.dark = true;
                s.reduced = true;
                s.tiled_sidebar = true;
            }),
            ("library-nc", |s: &mut Gallery| s.select(true, None)),
            ("library-original", |s: &mut Gallery| {
                s.dark = true;
                s.set_active_card_style(shell_widget_ir::WidgetCardStyle::OriginalCard);
            }),
        ],
        ..rune::AppSpec::new("NanoDock · Widgets", SIZE, Gallery::default, view)
    };
    let initial = if runtime.is_headless && visible {
        controller
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .gallery_snapshot(runtime, false)
    } else {
        Gallery::default()
    };
    let mut app = standalone::app(spec).init(move || initial);
    if !runtime.is_headless {
        let tracked_hwnd = std::sync::Arc::new(std::sync::atomic::AtomicIsize::new(0));
        let tracked_open = std::sync::Arc::clone(&tracked_hwnd);
        let rt_open = std::sync::Arc::downgrade(runtime);
        let tracked_rel = std::sync::Arc::clone(&tracked_hwnd);
        let rt_rel = std::sync::Arc::downgrade(runtime);
        app = app
            .windowless()
            .release_gpu_when_closed()
            .on_window(move |handle| {
                if let Some(hwnd) = crate::app::bootstrap::extract_win32_hwnd(handle) {
                    standalone::prepare_window(hwnd);
                    let prev = tracked_open.swap(hwnd, std::sync::atomic::Ordering::AcqRel);
                    if prev != 0 && prev != hwnd {
                        shell_win32::unregister_own_app_window(prev);
                    }
                    shell_win32::register_own_app_window(
                        hwnd,
                        shell_win32::OwnAppWindowSpec::new(
                            shell_win32::OWN_APP_ID_WIDGETS,
                            "NanoDock · Widgets",
                        ),
                    );
                    if let Some(rt) = rt_open.upgrade() {
                        rt.request_tracker_refresh(false);
                        if prev != 0 && prev != hwnd {
                            rt.notify_stage_manager_own_app_closed(prev);
                        }
                        rt.notify_stage_manager_own_app_shown(hwnd);
                    }
                }
            })
            .on_window_released(move |_handle| {
                let prev = tracked_rel.swap(0, std::sync::atomic::Ordering::AcqRel);
                if prev != 0 {
                    shell_win32::unregister_own_app_window(prev);
                    if let Some(rt) = rt_rel.upgrade() {
                        rt.request_tracker_refresh(false);
                        rt.notify_stage_manager_own_app_closed(prev);
                    }
                }
            });
    }
    let _ = runtime.widget_gallery.set(app.handle());
    rune::WindowSpec::from_app("widget_library", app)
        // Leave room for both columns of preview cards beside the library.
        .options(standalone::options(runtime, SIZE, (990., 500.), visible, 0))
        .boxed()
}
