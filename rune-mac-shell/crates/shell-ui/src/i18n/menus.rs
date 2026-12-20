use shell_widget_ir::{WidgetAppearancePolicy, WidgetRenderMode, WidgetSize};

use crate::popover::{MenuTile, PopoverMenuItem};

use super::UiLocale;

/// Builds localized Apple/Shell dropdown menu items covering every Windows `Win+X` Quick Link
/// capability alongside Rune Shell controls, with `search_hotkey` displayed beside `Search…`.
pub fn build_apple_menu_items_with_search_hotkey(
    locale: UiLocale,
    dock_auto_hide: bool,
    search_hotkey: &str,
) -> Vec<PopoverMenuItem> {
    let s = locale.strings();
    let short = |zh: &'static str, tw: &'static str, en: &'static str| match locale {
        UiLocale::ZhCn => zh,
        UiLocale::ZhTw | UiLocale::ZhHk => tw,
        UiLocale::EnUs => en,
    };
    let mut search_item = PopoverMenuItem::action("apple:search", s.menu_search)
        .alt("apple:win_search", s.menu_windows_search);
    if !search_hotkey.trim().is_empty() {
        search_item = search_item.shortcut(search_hotkey);
    }
    // The leading empty tile row gives the submenu the same large style as its parent.
    let tools = vec![
        PopoverMenuItem::Tiles(Vec::new()),
        PopoverMenuItem::action("shell:preferences", super::settings::Label::Preferences.text(locale)),
        PopoverMenuItem::action("apple:autohide", s.menu_dock_autohide).checked(dock_auto_hide),
        search_item,
        PopoverMenuItem::action("apple:desktop", s.menu_show_desktop),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("apple:terminal_admin", s.menu_terminal_admin),
        PopoverMenuItem::action("apple:installed_apps", s.menu_installed_apps),
        PopoverMenuItem::action("apple:network_connections", s.menu_network_connections)
            .alt("apple:network_adapters", s.menu_network_adapters),
        PopoverMenuItem::action("apple:device_manager", s.menu_device_manager),
        PopoverMenuItem::action("apple:system_about", s.menu_system_about)
            .alt("apple:system_info", s.menu_system_info),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("apple:sleep", s.menu_sleep)
            .alt("apple:sleep_direct", s.menu_sleep_direct),
        PopoverMenuItem::action("apple:sign_out", s.menu_sign_out)
            .alt("apple:sign_out_direct", s.menu_sign_out),
        PopoverMenuItem::action("apple:quit", s.menu_quit_shell),
    ];
    vec![
        PopoverMenuItem::Tiles(vec![
            MenuTile::new("apple:lock", short("锁定", "鎖定", "Lock")),
            MenuTile::new("apple:restart", short("重启", "重新啟動", "Restart")),
            MenuTile::new("apple:shutdown", short("关机", "關機", "Shut Down")),
        ]),
        PopoverMenuItem::action("apple:taskmgr", s.menu_task_manager),
        PopoverMenuItem::action("apple:explorer", s.menu_file_explorer),
        PopoverMenuItem::action("apple:terminal", s.menu_terminal),
        PopoverMenuItem::action("apple:settings", s.menu_system_settings),
        PopoverMenuItem::action("apple:run", s.menu_run),
        PopoverMenuItem::Separator,
        PopoverMenuItem::submenu(
            "apple:sub:system_tools",
            short("全部工具", "所有工具", "All Tools"),
            tools,
        ),
    ]
}

/// Builds localized Apple/Shell dropdown menu items using `shell-app`'s canonical action IDs,
/// with embedded `Option/Alt` alternate labels (`System Information…`, direct Lock/Sleep) and
/// cascading `System Tools` / `Shut Down or Sign Out` Win+X submenus.
pub fn build_apple_menu_items(locale: UiLocale, dock_auto_hide: bool) -> Vec<PopoverMenuItem> {
    build_apple_menu_items_with_search_hotkey(locale, dock_auto_hide, "Alt+Space")
}

/// Builds localized `Window` dropdown menu items using `shell-app`'s canonical action IDs,
/// with embedded `Option/Alt` alternates (`Minimize All Windows`, `Close All Windows`).
pub fn build_window_menu_items(
    locale: UiLocale,
    has_target: bool,
    topmost: bool,
) -> Vec<PopoverMenuItem> {
    let s = locale.strings();
    let short = |zh: &'static str, tw: &'static str, en: &'static str| match locale {
        UiLocale::ZhCn => zh,
        UiLocale::ZhTw | UiLocale::ZhHk => tw,
        UiLocale::EnUs => en,
    };
    vec![
        PopoverMenuItem::Tiles(vec![
            MenuTile::new("win:tile_left", short("左半屏", "左半邊", "Left")).enabled(has_target),
            MenuTile::new("win:center_75", short("居中", "置中", "Center")).enabled(has_target),
            MenuTile::new("win:tile_right", short("右半屏", "右半邊", "Right")).enabled(has_target),
        ]),
        PopoverMenuItem::action("win:maximize", s.menu_maximize).enabled(has_target),
        PopoverMenuItem::action("win:minimize", s.menu_minimize)
            .enabled(has_target)
            .alt("win:minimize_all", s.menu_minimize_all_windows),
        PopoverMenuItem::action("win:topmost", s.menu_always_on_top)
            .checked(topmost)
            .enabled(has_target),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("win:close", s.menu_close_window)
            .enabled(has_target)
            .alt("win:close_all", s.menu_close_all_windows),
        PopoverMenuItem::action("win:force_quit", s.menu_force_quit_process)
            .destructive(true)
            .enabled(has_target),
    ]
}

/// Builds localized `Workspace` dropdown menu items using `shell-app`'s canonical action IDs.
pub fn build_workspace_menu_items(
    locale: UiLocale,
    hotkey_label: &str,
    dock_auto_hide: bool,
    desktop_icons_visible: bool,
) -> Vec<PopoverMenuItem> {
    let s = locale.strings();
    let _ = hotkey_label;
    let short = |zh: &'static str, tw: &'static str, en: &'static str| match locale {
        UiLocale::ZhCn => zh,
        UiLocale::ZhTw | UiLocale::ZhHk => tw,
        UiLocale::EnUs => en,
    };
    vec![
        PopoverMenuItem::Tiles(vec![
            MenuTile::new("ws:spotlight", short("搜索", "搜尋", "Search")),
            MenuTile::new("ws:desktop_icons", short("桌面图标", "桌面圖示", "Icons"))
                .active(desktop_icons_visible),
            MenuTile::new("ws:autohide", short("自动隐藏", "自動隱藏", "Auto-Hide"))
                .active(dock_auto_hide),
        ]),
        PopoverMenuItem::action("ws:taskmgr", s.menu_task_manager),
        PopoverMenuItem::action("ws:settings", s.menu_system_settings),
    ]
}

/// Builds localized Dock Trash / Recycle Bin context menu `(title, items)` using `shell-app`'s
/// canonical action IDs (`trash:open`, `trash:empty`).
pub fn build_trash_menu(
    locale: UiLocale,
    is_empty: bool,
    item_count: u64,
) -> (String, Vec<PopoverMenuItem>) {
    let s = locale.strings();
    let title = locale.trash_label(is_empty, item_count);
    let items = vec![
        PopoverMenuItem::action("trash:open", s.menu_open_trash),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("trash:empty", s.menu_empty_trash)
            .destructive(true)
            .enabled(!is_empty && item_count > 0),
    ];
    (title, items)
}

/// Builds localized Dock Downloads Stack context menu `(title, items)` with canonical action IDs
/// (`downloads:open`, `downloads:remove`).
pub fn build_downloads_stack_menu(locale: UiLocale) -> (String, Vec<PopoverMenuItem>) {
    let s = locale.strings();
    let title = s.dock_downloads_label.to_string();
    let items = vec![
        PopoverMenuItem::action("downloads:open", s.menu_open_downloads),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("downloads:remove", s.menu_remove_from_dock),
    ];
    (title, items)
}

/// Default Dock actions for clients without a custom layout.
pub fn build_dock_settings_menu(
    locale: UiLocale,
    _dock_auto_hide: bool,
    _show_recents: bool,
    _downloads_stack: bool,
    _icon_tiles: bool,
    _icon_size_dip: u32,
    _magnify_percent: u32,
) -> Vec<PopoverMenuItem> {
    super::dock_menu::build_dock_menu(locale, &[], Default::default())
}

/// Builds localized context menu `(title, items)` for the virtual `rune:apps` Dock icon
/// (`apps:open`, `apps:add`, `apps:remove`).
pub fn build_apps_launcher_dock_menu(locale: UiLocale) -> (String, Vec<PopoverMenuItem>) {
    let s = locale.strings();
    let title = s.dock_apps_label.to_string();
    let add_label = match locale {
        UiLocale::ZhCn => "添加应用",
        UiLocale::ZhTw | UiLocale::ZhHk => "新增應用程式",
        UiLocale::EnUs => "Add Applications...",
    };
    let items = vec![
        PopoverMenuItem::action("apps:open", s.menu_open_apps_launcher),
        PopoverMenuItem::action("apps:add", add_label),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("apps:remove", s.menu_remove_from_dock),
    ];
    (title, items)
}

/// Default Dock actions for clients without a custom layout.
#[allow(clippy::too_many_arguments)]
pub fn build_dock_settings_menu_full(
    locale: UiLocale,
    _dock_auto_hide: bool,
    _show_recents: bool,
    _downloads_stack: bool,
    _show_apps_launcher: bool,
    _secondary_docks: bool,
    _icon_tiles: bool,
    _icon_size_dip: u32,
    _magnify_percent: u32,
) -> Vec<PopoverMenuItem> {
    super::dock_menu::build_dock_menu(locale, &[], Default::default())
}

/// Builds localized MenuBar `"Widgets"` dropdown items covering Widget Gallery, appearance mode
/// presets, Show Desktop Widgets toggle, Dev Mode toggle (`Ctrl+Shift+D`), reload, and scripts folder.
pub fn build_widgets_menu_items(
    locale: UiLocale,
    policy: WidgetAppearancePolicy,
    show_desktop_widgets: bool,
    dev_mode: bool,
) -> Vec<PopoverMenuItem> {
    let s = locale.strings();
    vec![
        PopoverMenuItem::action("widgets:gallery", s.menu_widgets_add),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("widgets:toggle_desktop", s.menu_widgets_show_desktop)
            .checked(show_desktop_widgets),
        PopoverMenuItem::Header(s.menu_widgets_mode_header.to_string()),
        PopoverMenuItem::action("widgets:mode:auto", s.menu_widgets_mode_auto)
            .checked(policy == WidgetAppearancePolicy::Auto),
        PopoverMenuItem::action("widgets:mode:full", s.menu_widgets_mode_full)
            .checked(policy == WidgetAppearancePolicy::AlwaysFullColor),
        PopoverMenuItem::action("widgets:mode:vibrant", s.menu_widgets_mode_vibrant)
            .checked(policy == WidgetAppearancePolicy::AlwaysVibrant),
        PopoverMenuItem::action("widgets:mode:clear", s.menu_widgets_mode_clear)
            .checked(policy == WidgetAppearancePolicy::AlwaysClear),
        PopoverMenuItem::action("widgets:mode:tinted", s.menu_widgets_mode_tinted)
            .checked(policy == WidgetAppearancePolicy::AlwaysTinted),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("widgets:dev_mode", s.menu_widgets_dev_mode)
            .checked(dev_mode)
            .shortcut("Ctrl+Shift+D"),
        PopoverMenuItem::action("widgets:reload_all", s.menu_widgets_reload_all),
        PopoverMenuItem::action("widgets:open_folder", s.menu_widgets_open_folder),
    ]
}

/// Builds localized right-click context menu for one desktop widget card or Smart Stack.
pub fn build_widget_card_context_menu(
    locale: UiLocale,
    card_id: u64,
    size: WidgetSize,
    supported_sizes: &[WidgetSize],
    is_stack: bool,
    mode_override: Option<WidgetRenderMode>,
    dev_mode: bool,
) -> Vec<PopoverMenuItem> {
    let s = locale.strings();
    let desktop_sizes = [
        (WidgetSize::Small, "small", s.menu_widgets_size_s),
        (WidgetSize::Medium, "medium", s.menu_widgets_size_m),
        (WidgetSize::Large, "large", s.menu_widgets_size_l),
        (WidgetSize::XLarge, "xlarge", s.menu_widgets_size_xl),
    ];
    let mut size_items: Vec<PopoverMenuItem> = desktop_sizes
        .iter()
        .filter(|(sz, _, _)| supported_sizes.contains(sz))
        .map(|(sz, id, lbl)| {
            PopoverMenuItem::action(format!("wcard:{card_id}:size:{id}"), *lbl)
                .checked(size == *sz)
        })
        .collect();
    if size_items.is_empty()
        && let Some((_, id, lbl)) = desktop_sizes.iter().find(|(sz, _, _)| *sz == size)
    {
        size_items.push(
            PopoverMenuItem::action(format!("wcard:{card_id}:size:{id}"), *lbl).checked(true),
        );
    }
    let mode_items = vec![
        PopoverMenuItem::action(
            format!("wcard:{card_id}:mode:auto"),
            s.menu_widgets_mode_follow_global,
        )
        .checked(mode_override.is_none()),
        PopoverMenuItem::action(format!("wcard:{card_id}:mode:full"), s.menu_widgets_mode_full)
            .checked(mode_override == Some(WidgetRenderMode::FullColor)),
        PopoverMenuItem::action(
            format!("wcard:{card_id}:mode:vibrant"),
            s.menu_widgets_mode_vibrant,
        )
        .checked(mode_override == Some(WidgetRenderMode::Vibrant)),
        PopoverMenuItem::action(format!("wcard:{card_id}:mode:clear"), s.menu_widgets_mode_clear)
            .checked(mode_override == Some(WidgetRenderMode::Clear)),
        PopoverMenuItem::action(format!("wcard:{card_id}:mode:tinted"), s.menu_widgets_mode_tinted)
            .checked(mode_override == Some(WidgetRenderMode::Tinted)),
    ];

    let mut items = Vec::new();
    items.push(PopoverMenuItem::action(
        format!("wcard:{card_id}:edit_settings"),
        s.menu_widgets_edit_settings,
    ));
    if is_stack || !size.is_accessory() {
        items.push(PopoverMenuItem::action(
            format!("wcard:{card_id}:edit_stack"),
            s.menu_widgets_edit_stack,
        ));
    }
    items.push(PopoverMenuItem::Separator);
    items.push(PopoverMenuItem::submenu(
        format!("wcard:{card_id}:sub_size"),
        s.menu_widgets_size_submenu,
        size_items,
    ));
    items.push(PopoverMenuItem::submenu(
        format!("wcard:{card_id}:sub_mode"),
        s.menu_widgets_mode_header,
        mode_items,
    ));
    if dev_mode {
        items.push(PopoverMenuItem::action(
            format!("wcard:{card_id}:inspect"),
            s.menu_widgets_inspect,
        ));
        items.push(PopoverMenuItem::action(
            format!("wcard:{card_id}:reload"),
            s.widget_dev_reload,
        ));
    }
    items.push(PopoverMenuItem::Separator);
    items.push(PopoverMenuItem::action("widgets:gallery", s.menu_widgets_add));
    items.push(PopoverMenuItem::Separator);
    items.push(
        PopoverMenuItem::action(format!("wcard:{card_id}:remove"), s.menu_widgets_remove)
            .destructive(true),
    );
    items
}
