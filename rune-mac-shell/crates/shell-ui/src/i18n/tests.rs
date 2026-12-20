use super::*;

#[test]
fn p1_bilingual_strings_and_menus_cover_recents_stacks_icons_and_sizing() {
    for locale in [UiLocale::ZhCn, UiLocale::ZhTw, UiLocale::ZhHk, UiLocale::EnUs] {
        let s = locale.strings();
        assert!(!s.dock_downloads_label.is_empty());
        assert!(!s.downloads_empty.is_empty());
        assert!(!s.downloads_unreachable.is_empty());
        assert!(!s.menu_open_in_explorer.is_empty());
        assert!(!s.menu_open_downloads.is_empty());
        assert!(!s.menu_show_downloads_stack.is_empty());
        assert!(!s.menu_show_recents.is_empty());
        assert!(!s.menu_remove_from_recents.is_empty());
        assert!(!s.menu_squircle_icon_tiles.is_empty());
        assert!(!s.menu_change_icon.is_empty());
        assert!(!s.menu_reset_icon.is_empty());
        assert!(!s.menu_dock_size_header.is_empty());
        assert!(!s.menu_dock_magnify_header.is_empty());

        let (title, dl_items) = build_downloads_stack_menu(locale);
        assert_eq!(title, s.dock_downloads_label);
        assert_eq!(dl_items[0].effective_id(false), Some("downloads:open"));
        assert_eq!(dl_items[2].effective_id(false), Some("downloads:remove"));

        let cfg_items = build_dock_settings_menu(locale, false, true, true, true, 44, 148);
        assert_eq!(cfg_items[0].effective_id(false), Some("apps:open"));
        assert!(
            cfg_items
                .iter()
                .any(|item| item.effective_id(false) == Some("shell:dock_preferences"))
        );
        assert!(
            cfg_items
                .iter()
                .any(|item| item.effective_id(false) == Some("dock:restart_nanodock"))
        );
        assert_eq!(cfg_items.last().unwrap().effective_id(false), Some("dock:quit_nanodock"));
    }
    assert_ne!(
        ZH_CN_STRINGS.menu_open_in_explorer,
        EN_US_STRINGS.menu_open_in_explorer
    );
    assert_ne!(
        ZH_TW_STRINGS.menu_open_in_explorer,
        ZH_CN_STRINGS.menu_open_in_explorer
    );
    assert_ne!(
        ZH_TW_STRINGS.menu_open_in_explorer,
        EN_US_STRINGS.menu_open_in_explorer
    );
    assert_ne!(ZH_CN_STRINGS.menu_change_icon, EN_US_STRINGS.menu_change_icon);
    assert_ne!(ZH_TW_STRINGS.menu_change_icon, ZH_CN_STRINGS.menu_change_icon);
    assert_ne!(
        ZH_CN_STRINGS.menu_remove_from_recents,
        EN_US_STRINGS.menu_remove_from_recents
    );
    assert_ne!(ZH_HK_STRINGS.cc_network, ZH_TW_STRINGS.cc_network);
    assert_ne!(ZH_HK_STRINGS.trash_empty, ZH_TW_STRINGS.trash_empty);
    assert_eq!(ZH_HK_STRINGS.cc_wired_network, "有線網絡");
}

#[test]
fn p2_bilingual_strings_and_menus_cover_window_fan_apps_launcher_and_secondary_docks() {
    for locale in [UiLocale::ZhCn, UiLocale::ZhTw, UiLocale::ZhHk, UiLocale::EnUs] {
        let s = locale.strings();
        assert!(!s.window_fan_active.is_empty());
        assert!(!s.window_fan_minimized.is_empty());
        assert!(!s.window_fan_untitled.is_empty());
        assert!(!s.dock_apps_label.is_empty());
        assert!(!s.apps_launcher_title.is_empty());
        assert!(!s.apps_search_placeholder.is_empty());
        assert!(!s.apps_recent_header.is_empty());
        assert!(!s.apps_all_header.is_empty());
        assert!(!s.apps_pin_to_dock.is_empty());
        assert!(!s.apps_unpin_from_dock.is_empty());
        assert!(!s.apps_cat_all.is_empty());
        assert!(!s.apps_cat_productivity.is_empty());
        assert!(!s.apps_cat_utilities.is_empty());
        assert!(!s.apps_cat_developer.is_empty());
        assert!(!s.apps_cat_media.is_empty());
        assert!(!s.apps_cat_social.is_empty());
        assert!(!s.apps_cat_games.is_empty());
        assert!(!s.apps_cat_system.is_empty());
        assert!(!s.menu_show_apps_launcher.is_empty());
        assert!(!s.menu_secondary_docks.is_empty());
        assert!(!locale.format_window_count(1).is_empty());
        assert!(!locale.format_window_count(4).is_empty());

        let (apps_title, apps_menu) = build_apps_launcher_dock_menu(locale);
        assert_eq!(apps_title, s.dock_apps_label);
        assert_eq!(apps_menu[0].effective_id(false), Some("apps:open"));
        assert_eq!(apps_menu[1].effective_id(false), Some("apps:add"));
        assert_eq!(apps_menu[3].effective_id(false), Some("apps:remove"));

        let full = build_dock_settings_menu_full(
            locale, false, true, true, true, true, true, 44, 148,
        );
        assert_eq!(full, build_dock_settings_menu(locale, false, true, true, true, 44, 148));
    }
    assert_eq!(UiLocale::ZhCn.format_window_count(3), "3 个窗口");
    assert_eq!(UiLocale::ZhTw.format_window_count(3), "3 個視窗");
    assert_eq!(UiLocale::EnUs.format_window_count(1), "1 Window");
    assert_eq!(UiLocale::EnUs.format_window_count(3), "3 Windows");
    assert_eq!(UiLocale::ZhTw.trash_label(true, 0), "垃圾桶（空）");
    assert_eq!(UiLocale::ZhTw.trash_label(false, 2), "垃圾桶（2 個項目）");
    assert_eq!(UiLocale::ZhHk.trash_label(true, 0), "廢紙簍（空）");
    assert_eq!(UiLocale::ZhHk.trash_label(false, 2), "廢紙簍（2 個項目）");
    assert_eq!(UiLocale::ZhTw.format_more_notifications(4), "+4 則通知");
    assert_eq!(UiLocale::ZhHk.format_more_notifications(4), "+4 個通知");
    assert_eq!(UiLocale::ZhHk.format_bt_connected_count(2), "已連接 2 部");
    assert_eq!(
        UiLocale::ZhHk.format_wired_connected_speed("2.5 Gbps"),
        "已連接 · 2.5 Gbps"
    );
    assert_eq!(
        format_localized_clock(UiLocale::ZhTw, 11, 26, 4, 10, 31),
        "11月26日 週四 10:31"
    );
    assert_eq!(
        format_localized_clock(UiLocale::ZhHk, 11, 26, 4, 10, 31),
        "11月26日 週四 10:31"
    );
    assert_eq!(UiLocale::from_code("zh-tw"), Some(UiLocale::ZhTw));
    assert_eq!(UiLocale::from_code("zh-HK"), Some(UiLocale::ZhHk));
    assert_eq!(UiLocale::from_code("zh-MO"), Some(UiLocale::ZhHk));
    assert_eq!(UiLocale::from_code("zh-Hant-MO"), Some(UiLocale::ZhHk));
    assert_eq!(UiLocale::from_code("香港繁體"), Some(UiLocale::ZhHk));
    assert_eq!(UiLocale::from_code("zh-Hant"), Some(UiLocale::ZhTw));
    assert_eq!(UiLocale::from_code("繁體中文"), Some(UiLocale::ZhTw));
    assert_eq!(UiLocale::ZhCn.code(), "zh-CN");
    assert_eq!(UiLocale::ZhTw.code(), "zh-TW");
    assert_eq!(UiLocale::ZhHk.code(), "zh-HK");
    assert_eq!(UiLocale::EnUs.code(), "en-US");
}

#[test]
fn dock_menu_custom_order_visibility_and_live_checks_survive_a_locale_change() {
    use super::dock_menu::*;
    use crate::popover::PopoverMenuItem;
    let mut saved = vec![("unknown".into(), true), ("dock_cfg:autohide".into(), true)];
    edit_dock_menu(UiLocale::ZhCn, &mut saved, "apps:open", DockMenuEdit::Visible(false));
    edit_dock_menu(UiLocale::ZhCn, &mut saved, "dock_cfg:autohide", DockMenuEdit::Down);
    edit_dock_menu(UiLocale::ZhCn, &mut saved, "ws:spotlight", DockMenuEdit::Up);
    for &locale in UiLocale::ALL {
        let menu = build_dock_menu(locale, &saved, DockMenuState { auto_hide: true, ..Default::default() });
        assert_eq!(menu[0].effective_id(false), Some("ws:spotlight"));
        assert!(matches!(&menu[1], PopoverMenuItem::Action { id, checked: true, label, .. }
            if id == "dock_cfg:autohide" && label == locale.strings().menu_dock_autohide));
        assert!(menu.iter().all(|item| item.effective_id(false) != Some("apps:open")));
        let menu = build_dock_menu(locale, &saved, DockMenuState::default());
        assert!(matches!(menu[1], PopoverMenuItem::Action { checked: false, .. }));
    }
    for (_, shown) in &mut saved {
        *shown = false;
    }
    let menu = build_dock_menu(UiLocale::ZhCn, &saved, DockMenuState::default());
    assert_eq!(menu.len(), 4);
    assert_eq!(menu[0].effective_id(false), Some("shell:dock_preferences"));
    assert_eq!(menu[2].effective_id(false), Some("dock:restart_nanodock"));
    assert_eq!(menu[3].effective_id(false), Some("dock:quit_nanodock"));
}

#[test]
fn centralized_bcp47_negotiation_and_formatters() {
    assert_eq!(
        UiLocale::negotiate_bcp47_list(&["ja-JP", "zh-Hant-MO", "en-US"]),
        Some(UiLocale::ZhHk)
    );
    assert_eq!(
        UiLocale::negotiate_bcp47_list(&["fr-FR", "zh-Hant", "en-US"]),
        Some(UiLocale::ZhTw)
    );
    assert_eq!(
        UiLocale::negotiate_bcp47_list(&["fr-FR"]),
        None
    );

    for &loc in UiLocale::ALL {
        assert_eq!(UiLocale::from_u8(loc.to_u8()), loc);
        assert_eq!(UiLocale::from_code(loc.code()), Some(loc));
        assert!(!loc.native_name().is_empty());
        assert!(!loc.short_label().is_empty());
        assert!(!loc.strings().cc_wifi_password_too_short.is_empty());
        assert!(!loc.strings().menu_language.is_empty());
    }

    assert_eq!(UiLocale::ZhCn.format_relative_file_time(950, 1000), "刚刚");
    assert_eq!(UiLocale::ZhHk.format_relative_file_time(800, 1000), "3 分鐘前");
    assert_eq!(UiLocale::EnUs.format_relative_file_time(2_800, 10_000), "2h ago");
    assert_eq!(
        UiLocale::ZhTw.format_wifi_join_error("Home", "bad", true),
        "無法加入「Home」，密碼可能不正確"
    );
    assert_eq!(
        UiLocale::ZhHk.format_wifi_join_error("Home", "err", false),
        "無法連接到「Home」：err"
    );
    assert_eq!(
        UiLocale::ZhHk.format_menubar_network_tooltip(false, None, false, true, false, false, None),
        "網絡：未連接（無線已關閉）"
    );
    assert_eq!(UiLocale::ZhHk.format_duration(3_600), "1 小時");
}

#[test]
fn nanoshot_labels_and_strings_cover_all_four_locales_without_layout_units() {
    use super::settings::Label;
    let shot_labels = [
        Label::ShotGroup,
        Label::ShotGeneral,
        Label::ShotAnnotation,
        Label::ShotCaptureSection,
        Label::ShotOutputSection,
        Label::ShotIntegrationSection,
        Label::ShotEnabled,
        Label::ShotFinishOnRelease,
        Label::ShotCopyAlsoSaves,
        Label::ShotSaveDirectory,
        Label::ShotChooseSaveDirectory,
        Label::ShotFileNameTemplate,
        Label::ShotImageFormat,
        Label::ShotJpegQuality,
        Label::ShotHideShellDuringCapture,
        Label::ShotShowMagnifierLoupe,
        Label::ShotAutoSnapWindows,
        Label::ShotShowCompletionToast,
        Label::ShotControlCenterUsesNanoShot,
        Label::ShotStyleSection,
        Label::ShotOcrSection,
        Label::ShotHistoryPinSection,
        Label::ShotDefaultStrokeWidth,
        Label::ShotDefaultAccentColor,
        Label::ShotMosaicBlockSize,
        Label::ShotOcrLanguage,
        Label::ShotHistoryLimit,
        Label::ShotHistoryShowAnnotatedDirectly,
        Label::ShotPinDefaultOpacity,
        Label::ShotPinKeepShadow,
        Label::ShotClearHistory,
        Label::ShotShortcutEntry,
        Label::ShotSmartUiSnap,
        Label::ShotShowPixelRuler,
        Label::ShotShowShortcutHint,
        Label::ShotPinGlowStyle,
        Label::ShotPinDoubleClickAction,
        Label::ShotDefaultCornerRadius,
        Label::ShotDefaultArrowStyle,
        Label::ShotDefaultLineStyle,
        Label::ShotDefaultMarkerStyle,
        Label::ShotOcrProvider,
        Label::ShotOcrFallbackWindows,
        Label::ShotTranslatorKind,
        Label::ShotAiProtocol,
        Label::ShotRecordSection,
        Label::ShotRecordFormat,
        Label::ShotRecordFps,
        Label::ShotRecordDelay,
        Label::ShotRecordAudio,
        Label::ShotRecordShowCursor,
        Label::ShotRecordShowHud,
        Label::ShortcutCaptureScreenshot,
        Label::ShortcutOpenShotHistory,
    ];
    for &locale in UiLocale::ALL {
        let s = locale.strings();
        let copy = [
            s.cc_shot_title,
            s.cc_shot_capture,
            s.cc_shot_pin_clipboard,
            s.cc_shot_toggle_pins,
            s.cc_shot_history,
            s.cc_shot_settings,
            s.shot_toast_copied_title,
            s.shot_toast_saved_title,
            s.shot_toast_action_pin,
            s.shot_toast_action_edit,
            s.shot_toast_action_reveal,
        ];
        for text in copy
            .into_iter()
            .chain(shot_labels.iter().map(|lbl| lbl.text(locale)))
        {
            assert!(!text.trim().is_empty(), "empty NanoShot copy in {locale:?}");
            assert!(!text.contains("DIP"), "layout unit DIP in `{text}`");
            assert!(!text.contains("::"), "Rust path `::` in `{text}`");
            assert!(
                !text.match_indices("px").any(|(i, _)| {
                    text[..i].trim_end().ends_with(|c: char| c.is_ascii_digit())
                }),
                "px layout unit in `{text}`"
            );
        }
    }
    assert_ne!(
        Label::ShotGeneral.text(UiLocale::ZhCn),
        Label::ShotGeneral.text(UiLocale::EnUs)
    );
    assert_ne!(
        ZH_CN_STRINGS.cc_shot_capture,
        EN_US_STRINGS.cc_shot_capture
    );
}
