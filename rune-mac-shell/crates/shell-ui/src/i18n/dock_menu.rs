use super::{UiLocale, settings::Label};
use crate::popover::PopoverMenuItem;

#[derive(Clone, Copy, Debug)]
pub struct DockMenuEntry {
    pub id: &'static str,
    pub title: &'static str,
    pub visible: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum DockMenuEdit {
    Visible(bool),
    Up,
    Down,
}

/// Stored keys are action IDs, independent of translated labels and row indices.
/// Ignore obsolete or repeated entries and append any newly available commands.
pub fn dock_menu_entries(locale: UiLocale, saved: &[(String, bool)]) -> Vec<DockMenuEntry> {
    let strings = locale.strings();
    let commands = [
        ("apps:open", Label::Launcher.text(locale), true),
        ("ws:spotlight", strings.menu_spotlight_search, true),
        ("apple:desktop", strings.menu_show_desktop, true),
        ("downloads:open", strings.menu_open_downloads, true),
        ("shell:dock_items", Label::DockItems.text(locale), true),
        ("apple:explorer", strings.menu_file_explorer, false),
        ("trash:open", strings.menu_open_trash, false),
        ("apple:taskmgr", strings.menu_task_manager, false),
        ("apple:terminal", strings.menu_terminal, false),
        ("apple:settings", strings.menu_system_settings, false),
        ("dock_cfg:autohide", strings.menu_dock_autohide, false),
        ("dock_cfg:downloads_stack", strings.menu_show_downloads_stack, false),
        ("dock_cfg:show_apps_launcher", strings.menu_show_apps_launcher, false),
        ("dock_cfg:separate_spaces", strings.menu_secondary_docks, false),
        ("dock_cfg:icon_tiles", strings.menu_squircle_icon_tiles, false),
    ];
    let mut entries = commands.map(|(id, title, visible)| DockMenuEntry { id, title, visible });
    let mut next = 0;
    for (key, visible) in saved {
        if let Some(index) = entries[next..].iter().position(|entry| entry.id == key) {
            entries[next..=next + index].rotate_right(1);
            entries[next].visible = *visible;
            next += 1;
        }
    }
    entries.to_vec()
}

pub fn edit_dock_menu(
    locale: UiLocale,
    saved: &mut Vec<(String, bool)>,
    id: &str,
    change: DockMenuEdit,
) {
    let mut entries = dock_menu_entries(locale, saved);
    let Some(index) = entries.iter().position(|entry| entry.id == id) else {
        return;
    };
    match change {
        DockMenuEdit::Visible(visible) => entries[index].visible = visible,
        DockMenuEdit::Up if index > 0 => entries.swap(index, index - 1),
        DockMenuEdit::Down if index + 1 < entries.len() => entries.swap(index, index + 1),
        _ => return,
    }
    *saved = entries.into_iter().map(|entry| (entry.id.to_owned(), entry.visible)).collect();
}

#[derive(Default)]
pub struct DockMenuState {
    pub auto_hide: bool,
    pub downloads: bool,
    pub launcher: bool,
    pub follow_display: bool,
    pub icon_tiles: bool,
}

pub fn build_dock_menu(
    locale: UiLocale,
    saved: &[(String, bool)],
    state: DockMenuState,
) -> Vec<PopoverMenuItem> {
    let mut items = Vec::new();
    for entry in dock_menu_entries(locale, saved).into_iter().filter(|e| e.visible) {
        let checked = match entry.id {
            "dock_cfg:autohide" => state.auto_hide,
            "dock_cfg:downloads_stack" => state.downloads,
            "dock_cfg:show_apps_launcher" => state.launcher,
            "dock_cfg:separate_spaces" => state.follow_display,
            "dock_cfg:icon_tiles" => state.icon_tiles,
            _ => false,
        };
        items.push(PopoverMenuItem::action(entry.id, entry.title).checked(checked));
    }
    if !items.is_empty() {
        items.push(PopoverMenuItem::Separator);
    }
    let strings = locale.strings();
    items.push(PopoverMenuItem::action(
        "shell:dock_preferences",
        Label::DockPreferences.text(locale),
    ));
    items.push(PopoverMenuItem::Separator);
    items.push(PopoverMenuItem::action(
        "dock:restart_nanodock",
        strings.menu_restart_nanodock,
    ));
    items.push(
        PopoverMenuItem::action("dock:quit_nanodock", strings.menu_quit_nanodock)
            .destructive(true),
    );
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_context_menu_includes_restart_and_quit_nanodock_actions() {
        let items = build_dock_menu(UiLocale::ZhCn, &[], DockMenuState::default());
        assert!(items.iter().any(|it| matches!(
            it,
            PopoverMenuItem::Action { id, label, .. }
                if id == "dock:restart_nanodock" && label == "重启 NanoDock"
        )));
        assert!(items.iter().any(|it| matches!(
            it,
            PopoverMenuItem::Action { id, label, destructive, .. }
                if id == "dock:quit_nanodock" && label == "退出 NanoDock" && *destructive
        )));
    }
}
