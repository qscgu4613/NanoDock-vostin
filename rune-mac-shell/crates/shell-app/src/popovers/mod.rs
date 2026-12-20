//! Shared `PopoverWindow` lifecycle, localized macOS menu/Control Center/About PC builders,
//! `OutsideClickDismissGuard` management, live `UiLocale` switching, and Win32 action dispatch.

mod battery;
mod callbacks;
mod control_center;
mod controller;
mod ime;
mod menu;
pub(crate) mod notification_center;
mod safely_remove;
mod toast_banner;
mod volume_hud;
mod window_fan;

#[allow(unused_imports)]
pub use battery::kickoff_battery_popover_refresh;
#[allow(unused_imports)]
pub use ime::{build_ime_popover_state, dispatch_ime_action, kickoff_ime_popover_refresh};
#[allow(unused_imports)]
pub(crate) use ime::{popover_scene_ime_dark, popover_scene_ime_light, popover_scene_ime_rt};
#[allow(unused_imports)]
pub use callbacks::{animate_window_placement, build_popover_callbacks};
#[allow(unused_imports)]
pub use control_center::{
    apply_locale_everywhere, build_about_pc_state, build_control_center_state,
    build_network_menu_state, volume_scalar_from_slider_rect_x_dip,
};
#[allow(unused_imports)]
pub(crate) use controller::keep_center_mist_behind_popover;
#[allow(unused_imports)]
pub use controller::{
    ActivePopoverSource, PopoverController, PopoverMonitorContext, compute_dock_popover_rects_px,
};
#[allow(unused_imports)]
pub(crate) use menu::cursor_within_tray_icon;
#[allow(unused_imports)]
pub use menu::{
    open_folder_stack,
    build_dock_app_menu_content, build_downloads_stack_content, handle_menubar_hover_switch,
    handle_menubar_hover_switch_on_monitor, handle_menubar_trigger,
    handle_menubar_trigger_on_monitor, hard_hide_tray_tooltip_bubble,
    hide_menubar_network_hover_tooltip, hide_tray_tooltip_bubble, open_dock_app_context_menu,
    open_dock_app_context_menu_on_monitor, open_dock_settings_menu,
    open_dock_settings_menu_on_monitor, open_downloads_stack_context_menu,
    open_downloads_stack_context_menu_on_monitor, open_downloads_stack_popover,
    open_downloads_stack_popover_on_monitor, open_recycle_bin_context_menu,
    open_recycle_bin_context_menu_on_monitor, show_menubar_network_hover_tooltip_on_monitor,
    show_tray_tooltip_bubble, show_tray_tooltip_bubble_on_monitor, switch_menubar_menu_in_place,
    switch_menubar_menu_in_place_on_monitor, toggle_apple_menu_from_hotkey,
    toggle_menubar_trigger_settled_on_monitor, toggle_notification_center_from_hotkey,
};
#[allow(unused_imports)]
pub use notification_center::build_notification_center_state;
#[allow(unused_imports)]
pub use safely_remove::{
    handle_safely_remove_action, kickoff_safely_remove_scan, open_or_toggle_safely_remove_popover,
};
#[allow(unused_imports)]
pub use toast_banner::{
    ToastBannerController, allocate_tray_balloon_id, build_toast_banner_callbacks, build_toast_banner_input,
    convert_shell_tray_balloon_event, handle_incoming_tray_balloon, handle_incoming_wpn_event,
};
#[allow(unused_imports)]
pub use volume_hud::VolumeHudController;
#[allow(unused_imports)]
pub use window_fan::{
    build_window_fan_content, handle_window_fan_select_action, open_window_fan_on_monitor,
    spawn_window_fan_thumbnail_worker, wake_background_resident_app_by_id,
};

#[cfg(test)]
mod tests;
