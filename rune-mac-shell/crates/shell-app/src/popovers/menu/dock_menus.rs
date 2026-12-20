//! Dock application context menus, Downloads Stack popover/menu, Dock settings menu,
//! and Recycle Bin context menu openers.

use std::sync::{Arc, Mutex};

use shell_ui::{PopoverContent, is_virtual_apps_launcher_id};

use crate::state::ShellRuntime;

use super::super::controller::{ActivePopoverSource, PopoverController, PopoverMonitorContext};
use super::builders::{
    build_apps_launcher_menu_content, build_dock_app_menu_content, build_dock_settings_menu_content,
    build_downloads_stack_content, build_downloads_stack_menu_content,
    build_recycle_bin_menu_content,
};

/// Shows a Dock context menu. Like the native taskbar, another right-click always shows the menu
/// again instead of toggling it off.
fn present_dock_menu(
    source: ActivePopoverSource,
    anchor_x_dip: f32,
    monitor_ctx: PopoverMonitorContext,
    content: PopoverContent,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    let anchor = monitor_ctx.dock_anchor(anchor_x_dip);
    if let Ok(mut ctrl) = popovers.lock() {
        let animate = ctrl.active_source.as_ref().is_none_or(ActivePopoverSource::is_tooltip);
        ctrl.show_content_on_monitor(
            source,
            anchor,
            Some(monitor_ctx),
            content,
            animate,
            true,
            runtime,
            popovers,
        );
    }
}

/// Opens a localized right-click context menu above a Dock application icon on the active Dock.
/// `anchor_x_dip` is Dock-window-local and translated to monitor-relative DIPs via `dock_offset_x_dip`.
pub fn open_dock_app_context_menu(
    app_id: &str,
    anchor_x_dip: f32,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    let ctx = PopoverMonitorContext::active_dock(runtime);
    open_dock_app_context_menu_on_monitor(app_id, anchor_x_dip, ctx, runtime, popovers);
}

/// Monitor-aware variant of [`open_dock_app_context_menu`] supporting both the primary Dock and
/// multi-monitor secondary Docks (and routing virtual `rune:apps` to its compact 2-item menu).
pub fn open_dock_app_context_menu_on_monitor(
    app_id: &str,
    anchor_x_dip: f32,
    monitor_ctx: PopoverMonitorContext,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    runtime.dismiss_window_fan_visit();
    let locale = runtime.locale();
    let (source, content) = if is_virtual_apps_launcher_id(app_id) {
        (
            ActivePopoverSource::DockAppsLauncherMenu,
            build_apps_launcher_menu_content(locale),
        )
    } else {
        let Some(content) = build_dock_app_menu_content(app_id, locale, runtime) else {
            return;
        };
        (ActivePopoverSource::DockApp(app_id.to_string()), content)
    };
    present_dock_menu(source, anchor_x_dip, monitor_ctx, content, runtime, popovers);
}

/// Opens the frosted-glass Downloads Stack popover above the primary Dock Downloads icon.
/// Directory enumeration executes on a short background worker thread so slow/network paths never
/// stall the UI event loop.
pub fn open_downloads_stack_popover(
    anchor_x_dip: f32,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    open_downloads_stack_popover_on_monitor(
        anchor_x_dip,
        PopoverMonitorContext::active_dock(runtime),
        runtime,
        popovers,
    );
}

/// Monitor-aware variant of [`open_downloads_stack_popover`].
pub fn open_downloads_stack_popover_on_monitor(
    anchor_x_dip: f32,
    monitor_ctx: PopoverMonitorContext,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    open_folder_stack(anchor_x_dip, monitor_ctx, None, runtime, popovers);
}

pub fn open_folder_stack(
    anchor_x_dip: f32,
    monitor_ctx: PopoverMonitorContext,
    stack: Option<shell_win32::dock_store::FolderStackSettings>,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    use std::sync::atomic::{AtomicU64, Ordering};
    static REQUEST: AtomicU64 = AtomicU64::new(0);
    let request = REQUEST.fetch_add(1, Ordering::AcqRel).wrapping_add(1);
    runtime.dismiss_window_fan_visit();
    if let Ok(mut ctrl) = popovers.lock()
        && ctrl.active_source == Some(ActivePopoverSource::DockDownloadsStack)
    {
        ctrl.close(runtime);
        return;
    }

    let locale = runtime.locale();
    let folder_override = stack.as_ref().map(|s| s.path.clone()).or_else(|| runtime.downloads_folder_override());
    let rt_bg = Arc::clone(runtime);
    let pop_bg = Arc::clone(popovers);
    crate::os_services::thread_pool::submit_mta(move || {
        let content = if let Some(stack) = &stack {
            super::builders::build_folder_stack_content(folder_override.as_deref(), locale, Some(stack))
        } else {
            build_downloads_stack_content(folder_override.as_deref(), locale)
        };
        let rt_ui = Arc::clone(&rt_bg);
        let pop_ui = Arc::clone(&pop_bg);
        rt_bg.menubar_handle.update_if(move |_, _| {
            let anchor = monitor_ctx.dock_anchor(anchor_x_dip);
            if REQUEST.load(Ordering::Acquire) == request
                && let Ok(mut ctrl) = pop_ui.lock()
                && ctrl.active_source.is_none()
            {
                ctrl.open_or_toggle_on_monitor(
                    ActivePopoverSource::DockDownloadsStack,
                    anchor,
                    Some(monitor_ctx),
                    content,
                    &rt_ui,
                    &pop_ui,
                );
            }
            false
        });
    });
}

/// Opens the localized right-click context menu above the primary Dock Downloads Stack icon.
pub fn open_downloads_stack_context_menu(
    anchor_x_dip: f32,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    open_downloads_stack_context_menu_on_monitor(
        anchor_x_dip,
        PopoverMonitorContext::active_dock(runtime),
        runtime,
        popovers,
    );
}

/// Monitor-aware variant of [`open_downloads_stack_context_menu`].
pub fn open_downloads_stack_context_menu_on_monitor(
    anchor_x_dip: f32,
    monitor_ctx: PopoverMonitorContext,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    runtime.dismiss_window_fan_visit();
    let content = build_downloads_stack_menu_content(runtime.locale());
    present_dock_menu(ActivePopoverSource::DockDownloadsStackMenu, anchor_x_dip, monitor_ctx, content, runtime, popovers);
}

/// Opens the settings shortcut for the active Dock.
pub fn open_dock_settings_menu(
    anchor_x_dip: f32,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    open_dock_settings_menu_on_monitor(
        anchor_x_dip,
        PopoverMonitorContext::active_dock(runtime),
        runtime,
        popovers,
    );
}

/// Monitor-aware variant of [`open_dock_settings_menu`].
pub fn open_dock_settings_menu_on_monitor(
    anchor_x_dip: f32,
    monitor_ctx: PopoverMonitorContext,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    runtime.dismiss_window_fan_visit();
    let content = build_dock_settings_menu_content(runtime.locale());
    present_dock_menu(ActivePopoverSource::DockSettings, anchor_x_dip, monitor_ctx, content, runtime, popovers);
}

/// Opens the localized right-click context menu above the active Dock Recycle Bin icon.
pub fn open_recycle_bin_context_menu(
    anchor_x_dip: f32,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    open_recycle_bin_context_menu_on_monitor(
        anchor_x_dip,
        PopoverMonitorContext::active_dock(runtime),
        runtime,
        popovers,
    );
}

/// Monitor-aware variant of [`open_recycle_bin_context_menu`].
pub fn open_recycle_bin_context_menu_on_monitor(
    anchor_x_dip: f32,
    monitor_ctx: PopoverMonitorContext,
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    runtime.dismiss_window_fan_visit();
    let content = build_recycle_bin_menu_content(runtime.locale(), runtime);
    present_dock_menu(ActivePopoverSource::DockRecycleBin, anchor_x_dip, monitor_ctx, content, runtime, popovers);
}
