//! MenuBar, Dock context menu, Downloads Stack, and Recycle Bin `PopoverContent` builders.

use std::sync::atomic::Ordering;

use shell_ui::{
    DownloadsStackItem, PopoverContent, PopoverMenuItem, UiLocale,
    build_apple_menu_items_with_search_hotkey,
    build_downloads_stack_menu, build_trash_menu,
    build_window_menu_items, build_workspace_menu_items,
};
use shell_ui::i18n::build_widgets_menu_items;
use shell_win32::{
    DEFAULT_FOLDER_STACK_LIMIT, hidden_app_hwnds, is_hwnd_app_hidden, is_window_topmost,
    list_recent_folder_items, resolve_downloads_folder,
};

use crate::state::ShellRuntime;

pub(crate) fn build_apple_popover_content(
    locale: UiLocale,
    search_hotkey: &str,
    runtime: &ShellRuntime,
) -> PopoverContent {
    let auto_hide = runtime.dock_auto_hide_enabled.load(Ordering::Acquire);
    let items = build_apple_menu_items_with_search_hotkey(locale, auto_hide, search_hotkey);
    PopoverContent::Menu { title: None, items }
}

pub(crate) fn build_window_popover_content(
    locale: UiLocale,
    runtime: &ShellRuntime,
) -> PopoverContent {
    let target_hwnd = runtime.active_foreground_target_hwnd();
    let has_target = target_hwnd.is_some();
    let topmost = target_hwnd.is_some_and(is_window_topmost);
    let items = build_window_menu_items(locale, has_target, topmost);
    PopoverContent::Menu { title: None, items }
}

pub(crate) fn build_workspace_popover_content(
    locale: UiLocale,
    hotkey_label: &str,
    runtime: &ShellRuntime,
) -> PopoverContent {
    let auto_hide = runtime.dock_auto_hide_enabled.load(Ordering::Acquire);
    let desktop_vis = runtime.desktop_icons_visible.load(Ordering::Acquire);
    let items = build_workspace_menu_items(locale, hotkey_label, auto_hide, desktop_vis);
    PopoverContent::Menu { title: None, items }
}

pub fn build_dock_app_menu_content(
    app_id: &str,
    locale: UiLocale,
    runtime: &ShellRuntime,
) -> Option<PopoverContent> {
    let entry = runtime.find_dock_entry_by_app_id(app_id)?;
    if let Some(bg_app_id) = app_id.strip_prefix(crate::state::MINIMIZED_BG_APP_PREFIX) {
        return Some(PopoverContent::Menu {
            title: None,
            items: vec![PopoverMenuItem::action(
                format!("dock:show_main:{bg_app_id}"),
                entry.title,
            )],
        });
    }
    if app_id.starts_with("rune:minimized:") {
        let window = entry.windows.first()?;
        return Some(PopoverContent::Menu {
            title: None,
            items: vec![PopoverMenuItem::action(
                format!("window_fan:select:{}:1", window.hwnd),
                entry.title,
            )],
        });
    }
    if let Some(path) = app_id.strip_prefix("rune:stack:") {
        let items = vec![
            PopoverMenuItem::action("shell:dock_items", shell_ui::settings_window::Label::DockItems.text(locale)),
            PopoverMenuItem::Separator,
            PopoverMenuItem::action(format!("stack:remove:{path}"), locale.strings().menu_remove_from_dock),
        ];
        return Some(PopoverContent::Menu { title: Some(entry.title), items });
    }

    let is_pinned = runtime
        .pin_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .is_pinned(&entry.app_id)
        || entry.is_pinned;

    let s = locale.strings();
    let open_windows_header = s.menu_open_windows_header;

    let is_background_tray_resident = runtime.is_entry_background_tray_resident(&entry);
    let mut items = Vec::new();
    if is_background_tray_resident && entry.windows.is_empty() {
        items.push(PopoverMenuItem::action(
            format!("dock:show_main:{}", entry.app_id),
            s.menu_show_main_window,
        ));
    }
    if !entry.windows.is_empty() {
        items.push(PopoverMenuItem::Header(open_windows_header.into()));
        for w in entry.windows.iter().take(8) {
            let label = truncate_menu_label(&w.title, 34, locale);
            items.push(
                PopoverMenuItem::action(format!("dock:focus:{}", w.hwnd), label)
                    .checked(w.is_active),
            );
        }
        items.push(PopoverMenuItem::Separator);
    }

    if entry.launch_path.is_some() || entry.exe_path.is_some()
        || matches!(entry.app_id.as_str(), shell_win32::OWN_APP_ID_SETTINGS
            | shell_win32::OWN_APP_ID_FILES | shell_win32::OWN_APP_ID_MONITOR)
    {
        items.push(PopoverMenuItem::action(
            format!("dock:new_window:{}", entry.app_id),
            s.menu_new_window,
        ));
    }

    if is_pinned {
        items.push(PopoverMenuItem::action(
            format!("dock:unpin:{}", entry.app_id),
            s.menu_remove_from_dock,
        ));
    } else {
        if entry.launch_path.is_some() || entry.exe_path.is_some() {
            items.push(PopoverMenuItem::action(
                format!("dock:pin:{}", entry.app_id),
                s.menu_keep_in_dock,
            ));
        }
        if !entry.is_running && runtime.is_recent_non_running_app(&entry.app_id) {
            items.push(PopoverMenuItem::action(
                format!("dock:remove_recent:{}", entry.app_id),
                s.menu_remove_from_recents,
            ));
        }
    }

    if entry.exe_path.is_some() || entry.launch_path.is_some() {
        items.push(PopoverMenuItem::action(
            format!("dock:reveal:{}", entry.app_id),
            s.menu_show_in_explorer,
        ));
    }

    items.push(PopoverMenuItem::Separator);
    items.push(PopoverMenuItem::action(
        "shell:dock_preferences",
        shell_ui::settings_window::Label::DockPreferences.text(locale),
    ));

    let hidden_hwnds = hidden_app_hwnds(&entry.app_id);
    let has_hidden = !hidden_hwnds.is_empty();
    let has_visible_unminimized = entry
        .windows
        .iter()
        .any(|w| !w.is_minimized && !is_hwnd_app_hidden(w.hwnd));
    let has_running_windows =
        entry.is_running && (!entry.hwnds.is_empty() || !entry.windows.is_empty() || has_hidden);
    items.push(PopoverMenuItem::Separator);
    if entry.is_running && has_hidden && !has_visible_unminimized {
        items.push(
            PopoverMenuItem::action(format!("dock:unhide:{}", entry.app_id), s.menu_show)
                .enabled(true)
                .alt(format!("dock:hide_others:{}", entry.app_id), s.menu_hide_others),
        );
    } else {
        items.push(
            PopoverMenuItem::action(format!("dock:hide:{}", entry.app_id), s.menu_hide)
                .enabled(entry.is_running && (has_visible_unminimized || !entry.hwnds.is_empty()))
                .alt(format!("dock:hide_others:{}", entry.app_id), s.menu_hide_others),
        );
    }
    items.push(
        PopoverMenuItem::action(
            format!("dock:close_all:{}", entry.app_id),
            s.menu_close_all_windows,
        )
        .enabled(has_running_windows),
    );
    items.push(
        PopoverMenuItem::action(format!("dock:quit:{}", entry.app_id), s.menu_quit)
            .enabled(entry.is_running || is_background_tray_resident)
            .alt(format!("dock:force_quit:{}", entry.app_id), s.menu_force_quit)
            .alt_destructive(true),
    );

    Some(PopoverContent::Menu {
        title: Some(truncate_menu_label(&entry.title, 30, locale)),
        items,
    })
}

/// Enumerates up to 15 newest visible files/folders inside the configured Downloads Stack folder
/// and builds a [`PopoverContent::DownloadsStack`] payload (safe to call off the UI thread).
pub fn build_downloads_stack_content(
    folder_override: Option<&str>,
    locale: UiLocale,
) -> PopoverContent {
    build_folder_stack_content(folder_override, locale, None)
}

pub(super) fn build_folder_stack_content(
    folder_override: Option<&str>,
    locale: UiLocale,
    stack: Option<&shell_win32::dock_store::FolderStackSettings>,
) -> PopoverContent {
    use shell_ui::FolderPresentation;
    use shell_win32::dock_store::StackView;
    let presentation = match stack.map(|s| s.view) {
        Some(StackView::Grid) => FolderPresentation::Grid,
        Some(StackView::Fan) => FolderPresentation::Fan,
        _ => FolderPresentation::List,
    };
    let s = locale.strings();
    let folder_opt = resolve_downloads_folder(folder_override);
    let Some(dir) = folder_opt else {
        return PopoverContent::DownloadsStack {
            presentation,
            folder_title: s.dock_downloads_label.to_string(),
            folder_path: String::new(),
            items: Vec::new(),
            error_or_empty_hint: Some(s.downloads_unreachable.to_string()),
            locale,
        };
    };

    let folder_path = dir.to_string_lossy().into_owned();
    let folder_title = if folder_override.is_some_and(|raw| !raw.trim().is_empty()) {
        dir.file_name()
            .and_then(|n| n.to_str())
            .filter(|n| !n.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| s.dock_downloads_label.to_string())
    } else {
        s.dock_downloads_label.to_string()
    };

    if !dir.exists() || !dir.is_dir() {
        return PopoverContent::DownloadsStack {
            presentation,
            folder_title,
            folder_path,
            items: Vec::new(),
            error_or_empty_hint: Some(s.downloads_unreachable.to_string()),
            locale,
        };
    }

    let now_unix_secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let entries = if let Some(stack) = stack {
        shell_win32::folder_stack::list_folder_items(&dir, DEFAULT_FOLDER_STACK_LIMIT, stack.sort)
    } else {
        list_recent_folder_items(&dir, DEFAULT_FOLDER_STACK_LIMIT)
    };
    let items: Vec<DownloadsStackItem> = entries
        .into_iter()
        .map(|entry| {
            let rel = locale.format_relative_file_time(entry.timestamp_unix_secs, now_unix_secs);
            let mut item = DownloadsStackItem::new(
                entry.name,
                entry.path.to_string_lossy().into_owned(),
                entry.is_dir,
                rel,
            );
            if stack.is_some() && let Ok(icon) = shell_win32::extract_icon_from_path(&entry.path, 48) {
                item.icon = shell_ui::RgbaImage::new(icon.width, icon.height, icon.to_straight_rgba());
            }
            item
        })
        .collect();
    let error_or_empty_hint = items.is_empty().then(|| s.downloads_empty.to_string());

    PopoverContent::DownloadsStack {
        presentation,
        folder_title,
        folder_path,
        items,
        error_or_empty_hint,
        locale,
    }
}

pub(crate) fn build_downloads_stack_menu_content(locale: UiLocale) -> PopoverContent {
    let (title, items) = build_downloads_stack_menu(locale);
    PopoverContent::Menu {
        title: Some(title),
        items,
    }
}

/// The launcher icon stands in for the Windows Start button: same entries and order as its
/// right-click menu.
pub(crate) fn build_apps_launcher_menu_content(locale: UiLocale) -> PopoverContent {
    let s = locale.strings();
    let power = vec![
        PopoverMenuItem::action("apple:sign_out", s.menu_sign_out),
        PopoverMenuItem::action("apple:sleep", s.menu_sleep),
        PopoverMenuItem::action("apple:shutdown", s.menu_shutdown),
        PopoverMenuItem::action("apple:restart", s.menu_restart),
    ];
    let items = vec![
        PopoverMenuItem::action("apple:installed_apps", s.menu_installed_apps),
        PopoverMenuItem::action("apple:power_options", s.menu_power_options),
        PopoverMenuItem::action("apple:event_viewer", s.menu_event_viewer),
        PopoverMenuItem::action("apple:system_about", s.menu_system_about),
        PopoverMenuItem::action("apple:device_manager", s.menu_device_manager),
        PopoverMenuItem::action("apple:network_connections", s.menu_network_connections),
        PopoverMenuItem::action("apple:disk_management", s.menu_disk_management),
        PopoverMenuItem::action("apple:computer_management", s.menu_computer_management),
        PopoverMenuItem::action("apple:terminal", s.menu_terminal),
        PopoverMenuItem::action("apple:terminal_admin", s.menu_terminal_admin),
        PopoverMenuItem::Separator,
        PopoverMenuItem::action("apple:taskmgr", s.menu_task_manager),
        PopoverMenuItem::action("apple:settings", s.menu_system_settings),
        PopoverMenuItem::action("apple:explorer", s.menu_file_explorer),
        PopoverMenuItem::action("apple:win_search", s.menu_windows_search),
        PopoverMenuItem::action("apple:run", s.menu_run),
        PopoverMenuItem::Separator,
        PopoverMenuItem::submenu("apple:sub:power", s.menu_power_or_sign_out, power),
        PopoverMenuItem::action("apple:desktop", s.menu_show_desktop),
    ];
    PopoverContent::Menu { title: None, items }
}

/// Blank Dock space and the bottom edge: the native taskbar's right-click menu.
pub(crate) fn build_dock_settings_menu_content(locale: UiLocale) -> PopoverContent {
    let settings = match locale {
        UiLocale::ZhCn => "任务栏设置",
        UiLocale::ZhTw | UiLocale::ZhHk => "工作列設定",
        UiLocale::EnUs => "Taskbar settings",
    };
    let items = vec![
        PopoverMenuItem::action("apple:taskmgr", locale.strings().menu_task_manager),
        PopoverMenuItem::action("shell:dock_preferences", settings),
    ];
    PopoverContent::Menu { title: None, items }
}

pub(crate) fn build_recycle_bin_menu_content(
    locale: UiLocale,
    runtime: &ShellRuntime,
) -> PopoverContent {
    let status = *runtime
        .last_recycle_status
        .read()
        .unwrap_or_else(|e| e.into_inner());
    let (title, items) = build_trash_menu(locale, status.is_empty, status.item_count);
    PopoverContent::Menu {
        title: Some(title),
        items,
    }
}

pub(crate) fn build_widgets_popover_content(
    locale: UiLocale,
    runtime: &ShellRuntime,
) -> PopoverContent {
    let ws = runtime.widget_summary_snapshot();
    let items = build_widgets_menu_items(
        locale,
        ws.appearance_policy,
        ws.show_desktop_widgets,
        ws.dev_mode,
    );
    PopoverContent::Menu { title: None, items }
}

fn truncate_menu_label(text: &str, max_chars: usize, locale: UiLocale) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return locale.strings().window_fan_untitled.to_string();
    }
    let count = trimmed.chars().count();
    if count <= max_chars {
        trimmed.to_string()
    } else {
        let kept: String = trimmed.chars().take(max_chars.saturating_sub(1)).collect();
        format!("{kept}…")
    }
}
