//! Shared Launchpad menus, rename dialog, edit-mode `×` remove badge, and jiggle animation
//! used by both Fullscreen (`apps_launcher_classic`) and Floating (`apps_launcher`) views.

use rune::{
    Beat, Color, El, Icon, Key, KeyEvent, Sequence, TextStyle, Tx, col, el, icon, row, spacer, text,
    text_input,
};

use crate::apps_launcher_classic::Edit;
use crate::colors::{
    FloatingElevation, GlassMaterialVariant, accent_blue_for, apply_floating_elevation_shadow,
    apply_glass_surface, apply_popover_dual_hairline_bezel_with_accessibility, destructive_red,
    fg_muted, fg_primary, fg_secondary, popover_card_border, popover_card_fill, popover_hover_fill,
    popover_separator,
};
use crate::i18n::UiLocale;

use super::model::{LauncherSortMode, LauncherToolbarAction};
use super::state::AppsLauncherState;

const JIGGLE_FRAMES: &[Beat] = &[
    Beat::new(0.0).rotate(0.0),
    Beat::new(0.065).rotate(0.040).translate(0.5, -0.35),
    Beat::new(0.195).rotate(-0.040).translate(-0.5, 0.35),
    Beat::new(0.26).rotate(0.0),
];

pub(crate) static DOTS_VERTICAL_ICON: Icon = Icon {
    name: "apps-launcher-dots-vertical",
    view: 16.0,
    body: r#"<circle cx="8" cy="3.2" r="1.4" fill="currentColor"/><circle cx="8" cy="8" r="1.4" fill="currentColor"/><circle cx="8" cy="12.8" r="1.4" fill="currentColor"/>"#,
};

/// Returns a GPU-clock repeating jiggle animation with staggered phase per tile index.
pub(crate) fn jiggle_sequence(index: usize) -> Sequence {
    Sequence::new(JIGGLE_FRAMES)
        .delay((index % 5) as f64 * 0.042)
        .repeating()
}

/// Default folder name when dragging App A onto App B (`未命名` / `Untitled`).
pub(crate) fn untitled_folder_name(locale: UiLocale) -> &'static str {
    match locale {
        UiLocale::ZhCn | UiLocale::ZhTw | UiLocale::ZhHk => "未命名",
        UiLocale::EnUs => "Untitled",
    }
}

/// Top-left circular `×` removal badge shown ONLY on app icons while in edit mode.
pub(crate) fn remove_badge_el(
    key: String,
    app_id: String,
    dark: bool,
) -> El {
    let bg = if dark {
        Color::WHITE.alpha(0.86)
    } else {
        Color::BLACK.alpha(0.72)
    };
    let fg = if dark {
        Color::BLACK.alpha(0.88)
    } else {
        Color::WHITE
    };
    el().key(key)
        .role("button")
        .label("Remove")
        .size(20.0, 20.0)
        .radius(10.0)
        .center()
        .fill(bg)
        .border(1.0, Color::BLACK.alpha(0.18))
        .hover(destructive_red())
        .hit()
        .on_press(move |s: &mut AppsLauncherState| {
            s.trigger_remove_app(&app_id);
        })
        .child(
            text("×")
                .font(TextStyle::new(13.5, 700.0))
                .color(fg),
        )
}

/// 3-vertical-dots (`⋮`) button rendered inside the rightmost end of the search bar.
pub(crate) fn build_dots_menu_button(dark: bool, open: bool, locale: UiLocale) -> El {
    let label = match locale {
        UiLocale::ZhCn => "启动台选项",
        UiLocale::ZhTw | UiLocale::ZhHk => "啟動台選項",
        UiLocale::EnUs => "Launchpad Options",
    };
    let hover = popover_hover_fill(dark);
    el().key("apps-launcher-search-more-btn")
        .role("button")
        .label(label)
        .size(26.0, 26.0)
        .radius(13.0)
        .center()
        .fill(if open { hover } else { Color::TRANSPARENT })
        .hover(hover)
        .hit()
        .on_press(|s: &mut AppsLauncherState| {
            s.context_menu_app_id = None;
            s.toolbar_menu_open = !s.toolbar_menu_open;
        })
        .child(icon(&DOTS_VERTICAL_ICON, 15.0).color(fg_secondary(dark)))
}

struct MenuLabels {
    open: &'static str,
    open_folder: &'static str,
    pin: &'static str,
    unpin: &'static str,
    rename: &'static str,
    properties: &'static str,
    remove: &'static str,
    uninstall: &'static str,
    add_apps: &'static str,
    auto_organize: &'static str,
    sort_name: &'static str,
    sort_added: &'static str,
    sort_recent: &'static str,
    switch_to_scroll: &'static str,
    switch_to_paging: &'static str,
    open_settings: &'static str,
    rename_title: &'static str,
    confirm: &'static str,
    cancel: &'static str,
}

fn labels(locale: UiLocale) -> MenuLabels {
    match locale {
        UiLocale::ZhCn => MenuLabels {
            open: "打开",
            open_folder: "在文件夹中打开",
            pin: "添加到程序坞",
            unpin: "从程序坞移除",
            rename: "重命名",
            properties: "查看属性",
            remove: "移除",
            uninstall: "卸载应用",
            add_apps: "添加应用…",
            auto_organize: "自动整理",
            sort_name: "按名称排序",
            sort_added: "按添加日期排序",
            sort_recent: "按最近使用排序",
            switch_to_scroll: "切换为滚动模式",
            switch_to_paging: "切换为分页模式",
            open_settings: "打开 NanoDock 设置",
            rename_title: "重命名应用",
            confirm: "确定",
            cancel: "取消",
        },
        UiLocale::ZhTw | UiLocale::ZhHk => MenuLabels {
            open: "打開",
            open_folder: "在資料夾中打開",
            pin: "新增至程式塢",
            unpin: "從程式塢移除",
            rename: "重新命名",
            properties: "檢視內容",
            remove: "移除",
            uninstall: "解除安裝應用程式",
            add_apps: "新增應用程式…",
            auto_organize: "自動整理",
            sort_name: "按名稱排序",
            sort_added: "按新增日期排序",
            sort_recent: "按最近使用排序",
            switch_to_scroll: "切換為捲動模式",
            switch_to_paging: "切換為分頁模式",
            open_settings: "打開 NanoDock 設定",
            rename_title: "重新命名應用程式",
            confirm: "確定",
            cancel: "取消",
        },
        UiLocale::EnUs => MenuLabels {
            open: "Open",
            open_folder: "Open in Folder",
            pin: "Add to Dock",
            unpin: "Remove from Dock",
            rename: "Rename",
            properties: "Properties",
            remove: "Remove",
            uninstall: "Uninstall App",
            add_apps: "Add Applications…",
            auto_organize: "Auto Organize",
            sort_name: "Sort by Name",
            sort_added: "Sort by Date Added",
            sort_recent: "Sort by Recently Used",
            switch_to_scroll: "Switch to Scroll Mode",
            switch_to_paging: "Switch to Paging Mode",
            open_settings: "Open NanoDock Settings",
            rename_title: "Rename Application",
            confirm: "OK",
            cancel: "Cancel",
        },
    }
}

fn menu_shell(
    key: &'static str,
    x: f32,
    y: f32,
    w: f32,
    dark: bool,
    reduced: bool,
    scale: f32,
) -> El {
    apply_popover_dual_hairline_bezel_with_accessibility(
        apply_floating_elevation_shadow(
            apply_glass_surface(
                col()
                    .key(key)
                    .absolute(x, y)
                    .w(w)
                    .padding(5.0)
                    .gap(2.0)
                    .radius(12.0),
                GlassMaterialVariant::Regular,
                dark,
                reduced,
            ),
            FloatingElevation::Popover,
            dark,
        ),
        scale,
        dark,
        reduced,
    )
}

fn menu_row(
    key: &'static str,
    label: &'static str,
    checked: bool,
    destructive: bool,
    dark: bool,
    on_press: impl Fn(&mut AppsLauncherState) + 'static,
) -> El {
    let ink = if destructive {
        destructive_red()
    } else {
        fg_primary(dark)
    };
    row()
        .key(key)
        .role("menuitem")
        .label(label)
        .w_full()
        .h(28.0)
        .px(10.0)
        .gap(6.0)
        .center_y()
        .radius(6.0)
        .hover(if destructive {
            destructive_red().alpha(0.16)
        } else {
            popover_hover_fill(dark)
        })
        .hit()
        .on_press(on_press)
        .child(
            text(label)
                .font(TextStyle::new(12.5, if checked { 640.0 } else { 500.0 }))
                .color(ink),
        )
        .child(spacer())
        .children(checked.then(|| {
            text("✓")
                .font(TextStyle::new(12.0, 700.0))
                .color(accent_blue_for(dark))
        }))
}

/// Builds the 6-item dropdown menu anchored to the search-bar `⋮` button.
pub(crate) fn build_toolbar_dropdown_menu(
    s: &AppsLauncherState,
    anchor: [f32; 2],
    bounds: (f32, f32),
    scale: f32,
) -> El {
    let l = labels(s.locale);
    let w = 188.0_f32;
    let est_h = 236.0_f32;
    let x = (anchor[0] - w).clamp(10.0, (bounds.0 - w - 10.0).max(10.0));
    let y = if anchor[1] + est_h + 10.0 <= bounds.1 {
        anchor[1]
    } else {
        (anchor[1] - est_h - 42.0).max(10.0)
    };
    let scroll_mode = s.effective_scroll_mode();
    let mode_label = if scroll_mode {
        l.switch_to_paging
    } else {
        l.switch_to_scroll
    };
    let sep = popover_separator(s.dark);

    menu_shell(
        "apps-launcher-toolbar-menu",
        x,
        y,
        w,
        s.dark,
        s.reduce_transparency,
        scale,
    )
    .child(menu_row(
        "apps-tb-add-apps",
        l.add_apps,
        false,
        false,
        s.dark,
        |st| st.trigger_toolbar_action(LauncherToolbarAction::AddApps),
    ))
    .child(menu_row(
        "apps-tb-auto-organize",
        l.auto_organize,
        false,
        false,
        s.dark,
        |st| st.trigger_toolbar_action(LauncherToolbarAction::AutoOrganize),
    ))
    .child(el().w_full().h(1.0).my(2.0).fill(sep))
    .child(menu_row(
        "apps-tb-sort-name",
        l.sort_name,
        s.sort_mode == LauncherSortMode::Name,
        false,
        s.dark,
        |st| st.trigger_toolbar_action(LauncherToolbarAction::SortByName),
    ))
    .child(menu_row(
        "apps-tb-sort-added",
        l.sort_added,
        s.sort_mode == LauncherSortMode::DateAdded,
        false,
        s.dark,
        |st| st.trigger_toolbar_action(LauncherToolbarAction::SortByDateAdded),
    ))
    .child(menu_row(
        "apps-tb-sort-recent",
        l.sort_recent,
        s.sort_mode == LauncherSortMode::RecentlyUsed,
        false,
        s.dark,
        |st| st.trigger_toolbar_action(LauncherToolbarAction::SortByRecentlyUsed),
    ))
    .child(el().w_full().h(1.0).my(2.0).fill(sep))
    .child(menu_row(
        "apps-tb-toggle-mode",
        mode_label,
        false,
        false,
        s.dark,
        |st| st.trigger_toolbar_action(LauncherToolbarAction::ToggleScrollMode),
    ))
    .child(menu_row(
        "apps-tb-open-settings",
        l.open_settings,
        false,
        false,
        s.dark,
        |st| st.trigger_toolbar_action(LauncherToolbarAction::OpenSettings),
    ))
}

/// Builds the full 7-item right-click icon context menu (shared by fullscreen & floating Launchpad).
pub(crate) fn build_app_context_menu(
    s: &AppsLauncherState,
    target_id: &str,
    anchor: [f32; 2],
    bounds: (f32, f32),
    scale: f32,
) -> El {
    let l = labels(s.locale);
    let pinned = s.is_app_pinned(target_id);
    let w = 178.0_f32;
    let est_h = 232.0_f32;
    let x = anchor[0].clamp(10.0, (bounds.0 - w - 10.0).max(10.0));
    let y = anchor[1].clamp(10.0, (bounds.1 - est_h - 10.0).max(10.0));
    let sep = popover_separator(s.dark);

    let id_open = target_id.to_owned();
    let id_folder = target_id.to_owned();
    let id_rename = target_id.to_owned();
    let id_props = target_id.to_owned();
    let id_remove = target_id.to_owned();
    let id_uninstall = target_id.to_owned();

    menu_shell(
        "apps-launcher-tile-context-menu",
        x,
        y,
        w,
        s.dark,
        s.reduce_transparency,
        scale,
    )
    .child(menu_row(
        "apps-launcher-ctx-open",
        l.open,
        false,
        false,
        s.dark,
        move |st| {
            st.dismiss_tile_context_menu();
            if let Some(cb) = &st.callbacks.on_launch_app {
                cb(&id_open);
            }
        },
    ))
    .child(menu_row(
        "apps-launcher-ctx-open-folder",
        l.open_folder,
        false,
        false,
        s.dark,
        move |st| {
            st.dismiss_tile_context_menu();
            if let Some(cb) = &st.callbacks.on_open_in_folder {
                cb(&id_folder);
            }
        },
    ))
    .child(menu_row(
        "apps-launcher-ctx-pin-toggle",
        if pinned { l.unpin } else { l.pin },
        false,
        false,
        s.dark,
        |st| {
            let _ = st.trigger_context_menu_pin_toggle();
        },
    ))
    .child(el().w_full().h(1.0).my(2.0).fill(sep))
    .child(menu_row(
        "apps-launcher-ctx-rename",
        l.rename,
        false,
        false,
        s.dark,
        move |st| {
            st.open_rename_dialog(&id_rename);
        },
    ))
    .child(menu_row(
        "apps-launcher-ctx-properties",
        l.properties,
        false,
        false,
        s.dark,
        move |st| {
            st.dismiss_tile_context_menu();
            if let Some(cb) = &st.callbacks.on_show_properties {
                cb(&id_props);
            }
        },
    ))
    .child(el().w_full().h(1.0).my(2.0).fill(sep))
    .child(menu_row(
        "apps-launcher-ctx-remove",
        l.remove,
        false,
        false,
        s.dark,
        move |st| {
            st.dismiss_tile_context_menu();
            st.trigger_remove_app(&id_remove);
        },
    ))
    .child(menu_row(
        "apps-launcher-ctx-uninstall",
        l.uninstall,
        false,
        true,
        s.dark,
        move |st| {
            st.dismiss_tile_context_menu();
            if let Some(cb) = &st.callbacks.on_uninstall_app {
                cb(&id_uninstall);
            }
        },
    ))
}

/// Centered macOS glass rename overlay when the user picks "重命名" from the context menu.
pub(crate) fn build_rename_modal(
    s: &AppsLauncherState,
    bounds: (f32, f32),
    scale: f32,
) -> Option<El> {
    let (_, edit) = s.renaming_app.as_ref()?;
    let l = labels(s.locale);
    let modal_w = 320.0_f32.min(bounds.0 - 24.0);
    let modal_h = 132.0_f32;
    let mx = (bounds.0 - modal_w) * 0.5;
    let my = (bounds.1 - modal_h) * 0.5;
    let accent = accent_blue_for(s.dark);
    let primary = fg_primary(s.dark);
    let well = popover_card_fill(s.dark);
    let border = popover_card_border(s.dark);
    let hover = popover_hover_fill(s.dark);

    let input = text_input(edit, TextStyle::new(14.0, 500.0))
        .key("apps-launcher-rename-input")
        .label(l.rename_title)
        .single_line()
        .w_full()
        .color(primary)
        .caret(accent, accent.alpha(0.32))
        .placeholder(l.rename_title, fg_muted(s.dark))
        .on_edit(|st: &mut AppsLauncherState| {
            &mut st.renaming_app.as_mut().expect("rename modal mounted").1
        })
        .on_input_key(|st: &mut AppsLauncherState, ev: &KeyEvent, _tx: &mut Tx| {
            if ev.key == Key::Escape {
                st.cancel_rename_dialog();
                true
            } else {
                false
            }
        })
        .on_submit(|st: &mut AppsLauncherState, _| st.commit_rename_dialog());

    let card = apply_popover_dual_hairline_bezel_with_accessibility(
        apply_floating_elevation_shadow(
            apply_glass_surface(
                col()
                    .key("apps-launcher-rename-modal")
                    .absolute(mx, my)
                    .size(modal_w, modal_h)
                    .padding(16.0)
                    .gap(12.0)
                    .radius(16.0),
                GlassMaterialVariant::Regular,
                s.dark,
                s.reduce_transparency,
            ),
            FloatingElevation::Popover,
            s.dark,
        ),
        scale,
        s.dark,
        s.reduce_transparency,
    )
    .child(
        text(l.rename_title)
            .font(TextStyle::new(14.0, 620.0))
            .color(primary),
    )
    .child(
        row()
            .w_full()
            .h(34.0)
            .px(10.0)
            .center_y()
            .radius(8.0)
            .fill(well)
            .border(1.0, accent.alpha(0.65))
            .child(input),
    )
    .child(
        row()
            .w_full()
            .gap(8.0)
            .child(spacer())
            .child(
                row()
                    .key("apps-launcher-rename-cancel")
                    .role("button")
                    .label(l.cancel)
                    .h(28.0)
                    .px(12.0)
                    .radius(7.0)
                    .center()
                    .fill(well)
                    .border(1.0, border)
                    .hover(hover)
                    .hit()
                    .on_press(|st: &mut AppsLauncherState| st.cancel_rename_dialog())
                    .child(text(l.cancel).font(TextStyle::new(12.0, 520.0)).color(primary)),
            )
            .child(
                row()
                    .key("apps-launcher-rename-ok")
                    .role("button")
                    .label(l.confirm)
                    .h(28.0)
                    .px(14.0)
                    .radius(7.0)
                    .center()
                    .fill(accent)
                    .hit()
                    .on_press(|st: &mut AppsLauncherState| st.commit_rename_dialog())
                    .child(
                        text(l.confirm)
                            .font(TextStyle::new(12.0, 600.0))
                            .color(Color::WHITE),
                    ),
            ),
    );

    Some(
        el().key("apps-launcher-rename-scrim")
            .absolute(0.0, 0.0)
            .size(bounds.0, bounds.1)
            .fill(Color::BLACK.alpha(if s.dark { 0.36 } else { 0.18 }))
            .hit()
            .on_press(|st: &mut AppsLauncherState| st.cancel_rename_dialog())
            .child(card.hit().on_press(|_: &mut AppsLauncherState| {})),
    )
}

impl AppsLauncherState {
    pub fn cancel_rename_dialog(&mut self) {
        self.renaming_app = None;
        self.query.focused = true;
    }

    pub fn commit_rename_dialog(&mut self) {
        let Some((app_id, edit)) = self.renaming_app.take() else {
            return;
        };
        let trimmed = edit.text.trim().to_owned();
        self.query.focused = true;
        if trimmed.is_empty() {
            return;
        }
        for item in &mut self.all_apps {
            if item.id == app_id {
                item.title = trimmed.clone();
                item.rebuild_search_blob();
            }
        }
        if let Some(ref mut filtered) = self.filtered_apps {
            for item in filtered {
                if item.id == app_id {
                    item.title = trimmed.clone();
                    item.rebuild_search_blob();
                }
            }
        }
        for item in &mut self.recent_apps {
            if item.id == app_id {
                item.title = trimmed.clone();
                item.rebuild_search_blob();
            }
        }
        if let Some(cb) = &self.callbacks.on_rename_app {
            cb(&app_id, &trimmed);
        }
    }

    pub fn trigger_remove_app(&mut self, app_id: &str) {
        self.context_menu_app_id = None;
        if let Some(c) = &mut self.classic {
            c.apply(Edit::RemoveApp {
                id: app_id.to_owned(),
            });
        } else {
            self.apply_floating_edit(Edit::RemoveApp {
                id: app_id.to_owned(),
            });
        }
        self.all_apps.retain(|a| a.id != app_id);
        self.rebuild_app_index();
        if let Some(ref mut filtered) = self.filtered_apps {
            filtered.retain(|a| a.id != app_id);
        }
        self.recent_apps.retain(|a| a.id != app_id);
        if let Some(cb) = &self.callbacks.on_remove_app {
            cb(app_id);
        }
    }

    pub fn trigger_toolbar_action(&mut self, action: LauncherToolbarAction) {
        self.toolbar_menu_open = false;
        self.context_menu_app_id = None;
        if action == LauncherToolbarAction::ToggleScrollMode {
            self.scroll_mode = !self.scroll_mode;
            self.floating_page = 0;
            self.floating_swipe_offset = 0.0;
            if let Some(c) = &mut self.classic {
                c.reset_navigation();
            }
            self.reset_scroll_tracking();
        }
        if let Some(cb) = &self.callbacks.on_toolbar_action {
            cb(action);
        }
    }

    /// Returns whether `app_id` is currently marked pinned in this state.
    pub fn is_app_pinned(&self, app_id: &str) -> bool {
        self.all_apps
            .iter()
            .chain(self.filtered_apps.iter().flatten())
            .chain(self.recent_apps.iter())
            .find(|it| it.id == app_id)
            .is_some_and(|it| it.is_pinned)
    }

    /// Toggles pin state for the active right-click menu target, updating local badges
    /// optimistically and emitting `callbacks.on_toggle_pin_app(app_id, should_pin)` without
    /// closing the Apps Launcher window.
    pub fn trigger_context_menu_pin_toggle(&mut self) -> Option<(String, bool)> {
        let app_id = self.context_menu_app_id.take()?;
        self.query.focused = true;
        let next_pinned = !self.is_app_pinned(&app_id);
        for item in &mut self.all_apps {
            if item.id == app_id {
                item.is_pinned = next_pinned;
            }
        }
        if let Some(ref mut filtered) = self.filtered_apps {
            for item in filtered {
                if item.id == app_id {
                    item.is_pinned = next_pinned;
                }
            }
        }
        for item in &mut self.recent_apps {
            if item.id == app_id {
                item.is_pinned = next_pinned;
            }
        }
        if let Some(cb) = &self.callbacks.on_toggle_pin_app {
            cb(&app_id, next_pinned);
        }
        Some((app_id, next_pinned))
    }
}
