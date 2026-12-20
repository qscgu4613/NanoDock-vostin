use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::window_tracker::PinnedShortcut;

use super::*;

#[test]
fn pin_store_json_roundtrip_and_mutations() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-pinstore-test-{}",
        std::process::id()
    ));
    let json_path = tmp_dir.join("dock_pins.json");
    let _ = std::fs::remove_file(&json_path);

    let initial = vec![
        PinnedShortcut {
            app_id: "google.chrome".into(),
            title: "Google Chrome".into(),
            exe_path: Some(PathBuf::from(r"C:\Program Files\Google\Chrome\chrome.exe")),
            launch_path: PathBuf::from(r"C:\Users\me\TaskBar\Google Chrome.lnk"),
            profile_directory: None,
        },
        PinnedShortcut {
            app_id: "unicode.app".into(),
            title: "完美世界 \"Launcher\" \\ Test".into(),
            exe_path: None,
            launch_path: PathBuf::from(r"C:\Apps\完美世界\app.lnk"),
            profile_directory: None,
        },
    ];

    // Seed on first load
    let mut store = PinStore::load_or_seed_at(json_path.clone(), || initial.clone());
    assert_eq!(store.pins().len(), 2);
    assert!(store.is_pinned("GOOGLE.CHROME"));
    assert!(!store.is_pinned("notepad"));
    assert!(json_path.exists());

    // Reload from disk (seed closure must NOT run)
    let reloaded = PinStore::load_or_seed_at(json_path.clone(), || {
        panic!("seed_fn must not run when JSON already exists");
    });
    assert_eq!(reloaded.pins(), initial.as_slice());

    // Pin new app + reject duplicate
    let added = store
        .pin_app(PinnedShortcut {
            app_id: "code".into(),
            title: "Visual Studio Code".into(),
            exe_path: Some(PathBuf::from(r"C:\Users\me\VSCode\Code.exe")),
            launch_path: PathBuf::from(r"C:\Users\me\VSCode\Code.exe"),
            profile_directory: None,
        })
        .expect("pin_app should succeed");
    assert!(added);
    assert!(store.is_pinned("code"));

    let dup = store
        .pin_app(PinnedShortcut {
            app_id: "CODE".into(),
            title: "VS Code Dup".into(),
            exe_path: None,
            launch_path: PathBuf::from(r"C:\Users\me\VSCode\Code.exe"),
            profile_directory: None,
        })
        .expect("duplicate pin should not error");
    assert!(!dup);
    assert_eq!(store.pins().len(), 3);

    // Unpin app and verify persisted JSON
    let removed = store.unpin_app("google.chrome").expect("unpin should succeed");
    assert!(removed);
    assert!(!store.is_pinned("google.chrome"));
    assert_eq!(store.pins().len(), 2);

    let reloaded_after = PinStore::load_or_seed_at(json_path.clone(), Vec::new);
    assert_eq!(reloaded_after.pins().len(), 2);
    assert_eq!(reloaded_after.pins()[0].title, "完美世界 \"Launcher\" \\ Test");
    assert_eq!(reloaded_after.pins()[1].app_id, "code");

    // Importing the desktop is additive and idempotent, even after a reorder.
    let desktop = store.pins().to_vec();
    assert!(!store.import_desktop_apps(desktop.clone()).unwrap());
    for app in &desktop {
        assert!(store.unpin_app(&app.app_id).unwrap());
    }
    let mut saved = PinStore::load_or_seed_at(json_path.clone(), || panic!("reseeded an empty list"));
    assert!(saved.pins().is_empty());
    assert!(saved.import_desktop_apps(desktop.clone()).unwrap());
    assert_eq!(PinStore::load_or_seed_at(json_path, Vec::new).pins(), desktop);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn pin_store_move_pin_reorders_and_persists_atomically() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-pinstore-move-reorder-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let json_path = tmp_dir.join("dock_pins.json");

    let initial = vec![
        PinnedShortcut {
            app_id: "app.a".into(),
            title: "Alpha".into(),
            exe_path: Some(PathBuf::from(r"C:\Apps\A\a.exe")),
            launch_path: PathBuf::from(r"C:\Pins\A.lnk"),
            profile_directory: None,
        },
        PinnedShortcut {
            app_id: "app.b".into(),
            title: "Beta \"中文\"".into(),
            exe_path: Some(PathBuf::from(r"C:\Apps\B\b.exe")),
            launch_path: PathBuf::from(r"C:\Pins\B.lnk"),
            profile_directory: Some("profile 1".into()),
        },
        PinnedShortcut {
            app_id: "app.c".into(),
            title: "Gamma".into(),
            exe_path: Some(PathBuf::from(r"C:\Apps\C\c.exe")),
            launch_path: PathBuf::from(r"C:\Pins\C.lnk"),
            profile_directory: None,
        },
        PinnedShortcut {
            app_id: "app.d".into(),
            title: "Delta".into(),
            exe_path: None,
            launch_path: PathBuf::from(r"C:\Pins\D.lnk"),
            profile_directory: None,
        },
    ];

    fn ids(pins: &[PinnedShortcut]) -> Vec<&str> {
        pins.iter().map(|p| p.app_id.as_str()).collect()
    }

    let mut store = PinStore::load_or_seed_at(json_path.clone(), || initial.clone());
    assert_eq!(ids(store.pins()), vec!["app.a", "app.b", "app.c", "app.d"]);

    // Adjacent forward swap: 0 -> 1 => [B, A, C, D]
    assert!(store.move_pin(0, 1).expect("adjacent move_pin(0, 1)"));
    assert_eq!(ids(store.pins()), vec!["app.b", "app.a", "app.c", "app.d"]);
    let reloaded = PinStore::load_or_seed_at(json_path.clone(), || {
        panic!("seed_fn must not run after move_pin");
    });
    assert_eq!(reloaded.pins(), store.pins());

    // Multi-slot forward move: 0 -> 3 => [A, C, D, B]
    assert!(store.move_pin(0, 3).expect("forward move_pin(0, 3)"));
    assert_eq!(ids(store.pins()), vec!["app.a", "app.c", "app.d", "app.b"]);
    let reloaded = PinStore::load_or_seed_at(json_path.clone(), Vec::new);
    assert_eq!(reloaded.pins(), store.pins());
    assert_eq!(reloaded.pins()[3].title, "Beta \"中文\"");
    assert_eq!(
        reloaded.pins()[3].profile_directory.as_deref(),
        Some("profile 1")
    );

    // Multi-slot backward move: 3 -> 0 => [B, A, C, D]
    assert!(store.move_pin(3, 0).expect("backward move_pin(3, 0)"));
    assert_eq!(ids(store.pins()), vec!["app.b", "app.a", "app.c", "app.d"]);
    let reloaded = PinStore::load_or_seed_at(json_path.clone(), Vec::new);
    assert_eq!(reloaded.pins(), store.pins());

    // Adjacent backward swap: 2 -> 1 => [B, C, A, D]
    assert!(store.move_pin(2, 1).expect("adjacent move_pin(2, 1)"));
    assert_eq!(ids(store.pins()), vec!["app.b", "app.c", "app.a", "app.d"]);
    let reloaded = PinStore::load_or_seed_at(json_path.clone(), Vec::new);
    assert_eq!(reloaded.pins(), store.pins());

    // Verify atomic temp file was cleaned up / renamed away.
    let leftover_tmp: Vec<_> = std::fs::read_dir(&tmp_dir)
        .expect("read tmp_dir")
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
        .collect();
    assert!(leftover_tmp.is_empty(), "no temp files should remain");

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn pin_store_move_pin_identical_indices_is_noop_without_disk_write() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-pinstore-move-noop-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let json_path = tmp_dir.join("dock_pins.json");

    let initial = vec![
        PinnedShortcut {
            app_id: "app.a".into(),
            title: "Alpha".into(),
            exe_path: Some(PathBuf::from(r"C:\Apps\A\a.exe")),
            launch_path: PathBuf::from(r"C:\Pins\A.lnk"),
            profile_directory: None,
        },
        PinnedShortcut {
            app_id: "app.b".into(),
            title: "Beta".into(),
            exe_path: Some(PathBuf::from(r"C:\Apps\B\b.exe")),
            launch_path: PathBuf::from(r"C:\Pins\B.lnk"),
            profile_directory: None,
        },
    ];

    let mut store = PinStore::load_or_seed_at(json_path.clone(), || initial.clone());

    // Append harmless trailing whitespace sentinel to verify file bytes are untouched.
    let mut raw_with_sentinel = std::fs::read_to_string(&json_path).expect("read json");
    raw_with_sentinel.push_str("\n   \n");
    std::fs::write(&json_path, &raw_with_sentinel).expect("write sentinel");

    let changed = store.move_pin(1, 1).expect("identical indices must succeed");
    assert!(!changed, "identical indices must return Ok(false)");
    assert_eq!(store.pins(), initial.as_slice());
    assert_eq!(
        std::fs::read_to_string(&json_path).expect("re-read json"),
        raw_with_sentinel,
        "identical-index move_pin must not rewrite the file on disk"
    );

    // Also prove zero disk write by deleting the file and calling move_pin(0, 0).
    std::fs::remove_file(&json_path).expect("remove json");
    let changed_zero = store.move_pin(0, 0).expect("move_pin(0, 0) must succeed");
    assert!(!changed_zero);
    assert!(
        !json_path.exists(),
        "identical-index move_pin must perform zero disk writes"
    );

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn pin_store_move_pin_rejects_out_of_bounds_without_mutation_or_disk_write() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-pinstore-move-oob-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let json_path = tmp_dir.join("dock_pins.json");

    let initial = vec![
        PinnedShortcut {
            app_id: "app.a".into(),
            title: "Alpha".into(),
            exe_path: Some(PathBuf::from(r"C:\Apps\A\a.exe")),
            launch_path: PathBuf::from(r"C:\Pins\A.lnk"),
            profile_directory: None,
        },
        PinnedShortcut {
            app_id: "app.b".into(),
            title: "Beta".into(),
            exe_path: Some(PathBuf::from(r"C:\Apps\B\b.exe")),
            launch_path: PathBuf::from(r"C:\Pins\B.lnk"),
            profile_directory: None,
        },
    ];

    let mut store = PinStore::load_or_seed_at(json_path.clone(), || initial.clone());
    std::fs::remove_file(&json_path).expect("remove json");

    assert!(store.move_pin(2, 0).is_err(), "from_idx == len must error");
    assert!(store.move_pin(0, 2).is_err(), "to_idx == len must error");
    assert!(
        store.move_pin(5, 5).is_err(),
        "identical out-of-bounds indices must error, not no-op"
    );
    assert_eq!(store.pins(), initial.as_slice());
    assert!(
        !json_path.exists(),
        "rejected out-of-bounds move_pin must not write to disk"
    );

    // Empty store must also reject (0, 0).
    let empty_path = tmp_dir.join("empty_pins.json");
    let mut empty_store = PinStore::load_or_seed_at(empty_path.clone(), Vec::new);
    std::fs::remove_file(&empty_path).expect("remove empty json");
    assert!(
        empty_store.move_pin(0, 0).is_err(),
        "empty store move_pin(0, 0) must be rejected"
    );
    assert!(!empty_path.exists());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn recycle_bin_status_and_icon_extraction_succeed() {
    let _gui_serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let status = query_recycle_bin();
    assert_eq!(status.is_empty, status.item_count == 0);

    let empty_icon =
        extract_recycle_bin_icon(true).expect("empty recycle bin stock icon should extract");
    assert!(empty_icon.width >= 32 && empty_icon.height >= 32);
    assert_eq!(
        empty_icon.pixels.len(),
        (empty_icon.width * empty_icon.height * 4) as usize
    );

    let full_icon =
        extract_recycle_bin_icon(false).expect("full recycle bin stock icon should extract");
    assert!(full_icon.width >= 32 && full_icon.height >= 32);
}

#[test]
fn shell_settings_store_atomic_roundtrip_and_defaults() {
    let defs = ShellSettings::default();
    assert_eq!(defs.schema_version, SHELL_SETTINGS_SCHEMA_VERSION);
    assert!(!defs.dock_auto_hide);
    assert!(defs.dodge_maximized);
    assert_eq!(defs.preferences.tray_visibility, 1);
    assert!(defs.preferences.protect_exit);
    assert!(!defs.icon_tiles);
    assert_eq!(defs.launcher_mode, super::LauncherMode::ClassicFullscreen);
    assert!(
        matches!(defs.language.as_str(), "zh-CN" | "zh-TW" | "zh-HK" | "en-US")
    );

    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-settings-test-{}",
        std::process::id()
    ));
    let settings_path = tmp_dir.join("settings.json");
    let _ = std::fs::remove_file(&settings_path);

    let mut store = ShellSettingsStore::load_or_default_at(settings_path.clone());
    assert!(!store.settings().dock_auto_hide);
    assert!(store.settings().dock_allow_screenshots);
    assert!(!store.settings().notification_frosted_cards);
    assert!(store.settings().hidden_notification_widgets.is_empty());
    let mut hidden = store.settings().clone();
    hidden.dock_allow_screenshots = false;
    hidden.notification_frosted_cards = true;
    hidden.hidden_notification_widgets.push("weather_air".into());
    store.update(hidden).expect("save screenshot preference");
    assert!(store.settings().dodge_maximized);
    assert!(settings_path.exists());

    // Canonical BCP 47 roundtrip (`zh-TW` / `zh-HK`) and legacy short code compatibility (`zh-tw`/`en`).
    store
        .set_language("zh-TW")
        .expect("set_language zh-TW should save atomically");
    assert!(store.settings().is_zh());
    assert_eq!(store.settings().locale(), crate::window_tracker::SystemLocale::ZhTw);
    let reloaded_tw = ShellSettingsStore::load_or_default_at(settings_path.clone());
    assert_eq!(reloaded_tw.settings().language, "zh-TW");
    assert_eq!(reloaded_tw.settings().locale(), crate::window_tracker::SystemLocale::ZhTw);

    store
        .set_language("zh-hk")
        .expect("set_language legacy zh-hk should load cleanly");
    assert!(store.settings().is_zh());
    assert_eq!(store.settings().locale(), crate::window_tracker::SystemLocale::ZhHk);
    let reloaded_hk = ShellSettingsStore::load_or_default_at(settings_path.clone());
    assert_eq!(reloaded_hk.settings().language, "zh-hk");
    assert_eq!(reloaded_hk.settings().locale(), crate::window_tracker::SystemLocale::ZhHk);

    store
        .set_language("en")
        .expect("set_language should save atomically");
    assert!(!store.settings().is_zh());
    store
        .set_dock_auto_hide(true)
        .expect("set_dock_auto_hide should save atomically");

    let reloaded = ShellSettingsStore::load_or_seed_at(settings_path.clone(), || {
        panic!("seed_fn must not run when settings.json exists");
    });
    assert_eq!(reloaded.settings().language, "en");
    assert!(!reloaded.settings().dock_allow_screenshots);
    assert!(reloaded.settings().notification_frosted_cards);
    assert_eq!(reloaded.settings().hidden_notification_widgets, ["weather_air"]);
    assert!(reloaded.settings().dock_auto_hide);
    assert!(reloaded.settings().dodge_maximized);

    // Verify forward-compatibility with extra JSON keys and zh toggle
    let custom_json = "{\n  \"schema_version\": 3,\n  \"language\": \"zh\",\n  \"dock_auto_hide\": true,\n  \"dodge_maximized\": true,\n  \"tray_proxy_on_demand\": true,\n  \"dock_badges_enabled\": false,\n  \"genie_enabled\": false,\n  \"future_flag\": [1, 2, 3]\n}\n";
    let decoded = decode_settings_json(custom_json).expect("decode with unknown field");
    assert_eq!(decoded.language, "zh");
    assert!(decoded.is_zh());
    assert!(decoded.dock_auto_hide);
    assert!(decoded.dock_allow_screenshots, "older settings allow screenshots");
    assert!(decoded.dodge_maximized);
    assert!(decoded.tray_proxy_on_demand);
    assert!(!decoded.dock_badges_enabled);
    assert!(!decoded.genie_enabled);

    // Existing v3 JSON omitting new P0/P1 flags keeps safe defaults.
    let v3_compat = "{\n  \"schema_version\": 3,\n  \"language\": \"en\",\n  \"dock_auto_hide\": false,\n  \"dodge_maximized\": true\n}\n";
    let compat = decode_settings_json(v3_compat).expect("decode v3 compat");
    assert!(!compat.tray_proxy_on_demand);
    assert!(compat.dock_badges_enabled);
    assert!(compat.genie_enabled);

    // Legacy v1 file without `schema_version` migrates `dock_auto_hide` to false and `dodge_maximized` to true.
    let legacy_path = tmp_dir.join("legacy_settings.json");
    std::fs::write(
        &legacy_path,
        "{\n  \"language\": \"en\",\n  \"dock_auto_hide\": true\n}\n",
    )
    .expect("write legacy settings");
    let migrated = ShellSettingsStore::load_or_default_at(legacy_path.clone());
    assert_eq!(migrated.settings().schema_version, SHELL_SETTINGS_SCHEMA_VERSION);
    assert_eq!(migrated.settings().language, "en");
    assert!(!migrated.settings().dock_auto_hide);
    assert!(migrated.settings().dodge_maximized);

    // Legacy v2 file with stale `dodge_maximized: false` upgrades to v4 with `dodge_maximized: true`
    // while preserving user's explicit `dock_auto_hide: true`.
    let v2_path = tmp_dir.join("v2_settings.json");
    std::fs::write(
        &v2_path,
        "{\n  \"schema_version\": 2,\n  \"language\": \"zh\",\n  \"dock_auto_hide\": true,\n  \"dodge_maximized\": false\n}\n",
    )
    .expect("write v2 settings");
    let migrated_v2 = ShellSettingsStore::load_or_default_at(v2_path.clone());
    assert_eq!(migrated_v2.settings().schema_version, SHELL_SETTINGS_SCHEMA_VERSION);
    assert!(migrated_v2.settings().dock_auto_hide);
    assert!(migrated_v2.settings().dodge_maximized);
    assert!(!migrated_v2.settings().show_recents);
    assert!(migrated_v2.settings().downloads_stack);
    assert!(!migrated_v2.settings().icon_tiles);
    assert_eq!(migrated_v2.settings().dock_icon_size_dip, DEFAULT_DOCK_ICON_SIZE_DIP);
    assert_eq!(migrated_v2.settings().dock_magnify_percent, DEFAULT_DOCK_MAGNIFY_PERCENT);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn shell_settings_v3_to_v5_migration_and_clamping() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-settings-v4-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).expect("create v4 test dir");

    // v3 file with explicit user choices (`dodge_maximized: false`, `genie_enabled: false`)
    // must preserve all v3 fields and populate clamped v4 defaults.
    let v3_path = tmp_dir.join("v3_settings.json");
    std::fs::write(
        &v3_path,
        "{\n  \"schema_version\": 3,\n  \"language\": \"en\",\n  \"dock_auto_hide\": true,\n  \"dodge_maximized\": false,\n  \"tray_proxy_on_demand\": true,\n  \"dock_badges_enabled\": false,\n  \"genie_enabled\": false\n}\n",
    )
    .expect("write v3 settings");

    let mut migrated = ShellSettingsStore::load_or_default_at(v3_path.clone());
    assert_eq!(migrated.settings().schema_version, SHELL_SETTINGS_SCHEMA_VERSION);
    assert_eq!(migrated.settings().language, "en");
    assert!(migrated.settings().dock_auto_hide);
    assert!(
        !migrated.settings().dodge_maximized,
        "v3 -> v4 migration must preserve explicit v3 dodge_maximized = false"
    );
    assert!(migrated.settings().tray_proxy_on_demand);
    assert!(!migrated.settings().dock_badges_enabled);
    assert!(!migrated.settings().genie_enabled);
    assert!(!migrated.settings().show_recents);
    assert!(migrated.settings().downloads_stack);
    assert_eq!(migrated.settings().downloads_folder, None);
    assert!(!migrated.settings().icon_tiles);
    assert_eq!(migrated.settings().dock_icon_size_dip, 44);
    assert_eq!(migrated.settings().dock_magnify_percent, 148);
    assert!((migrated.settings().dock_magnify_scale() - 1.48).abs() < 1e-4);

    // Setter clamping + roundtrip persistence.
    migrated.set_dock_icon_size_dip(10).expect("clamp min icon size");
    assert_eq!(migrated.settings().dock_icon_size_dip, 32);
    migrated.set_dock_icon_size_dip(200).expect("clamp max icon size");
    assert_eq!(migrated.settings().dock_icon_size_dip, 72);
    migrated.set_dock_magnify_percent(50).expect("clamp min magnify");
    assert_eq!(migrated.settings().dock_magnify_percent, 100);
    migrated.set_dock_magnify_percent(350).expect("clamp max magnify");
    assert_eq!(migrated.settings().dock_magnify_percent, 200);
    migrated.set_show_recents(false).expect("set_show_recents");
    migrated.set_downloads_stack(false).expect("set_downloads_stack");
    migrated
        .set_downloads_folder(Some(r"  D:\My Downloads  ".into()))
        .expect("set_downloads_folder");
    migrated.set_icon_tiles(false).expect("set_icon_tiles");

    let reloaded = ShellSettingsStore::load_or_default_at(v3_path.clone());
    assert_eq!(reloaded.settings().schema_version, SHELL_SETTINGS_SCHEMA_VERSION);
    assert!(!reloaded.settings().show_recents);
    assert!(!reloaded.settings().downloads_stack);
    assert_eq!(
        reloaded.settings().downloads_folder.as_deref(),
        Some(r"D:\My Downloads")
    );
    assert!(!reloaded.settings().icon_tiles);
    assert_eq!(reloaded.settings().dock_icon_size_dip, 72);
    assert_eq!(reloaded.settings().dock_magnify_percent, 200);

    // Direct JSON decoding with out-of-range values and empty downloads_folder clamps cleanly.
    let clamped_json = "{\n  \"schema_version\": 4,\n  \"downloads_folder\": \"   \",\n  \"dock_icon_size_dip\": 12,\n  \"dock_magnify_percent\": 450\n}\n";
    let decoded = decode_settings_json(clamped_json).expect("decode clamped v4");
    assert_eq!(decoded.downloads_folder, None);
    assert_eq!(decoded.dock_icon_size_dip, 32);
    assert_eq!(decoded.dock_magnify_percent, 200);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn recent_app_store_mru_dedup_pin_exclusion_and_persistence() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-recents-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let recents_path = tmp_dir.join("dock_recents.json");

    let pinned = vec![PinnedShortcut {
        app_id: "pinned.browser".into(),
        title: "Browser".into(),
        exe_path: Some(PathBuf::from(r"C:\Apps\Browser\browser.exe")),
        launch_path: PathBuf::from(r"C:\Pins\Browser.lnk"),
        profile_directory: None,
    }];

    let mk_rec = |id: &str, title: &str, exe: &str| RecentAppRecord {
        app_id: id.into(),
        title: title.into(),
        exe_path: Some(PathBuf::from(exe)),
        launch_path: Some(PathBuf::from(exe)),
    };

    let mut store = RecentAppStore::load_or_empty_at(recents_path.clone());
    assert!(store.recents().is_empty());
    assert!(!recents_path.exists(), "load_or_empty_at must not touch disk when missing");

    // Pinned app quit must be rejected.
    assert!(
        !store
            .record_quit(
                mk_rec("PINNED.BROWSER", "Browser", r"C:\Apps\Browser\browser.exe"),
                &pinned
            )
            .expect("pinned quit should succeed as false")
    );
    assert!(store.recents().is_empty());

    // Record 4 unpinned apps -> MRU capped at 3 (newest first).
    assert!(store.record_quit(mk_rec("app.1", "One", r"C:\Apps\1.exe"), &pinned).unwrap());
    assert!(store.record_quit(mk_rec("app.2", "Two", r"C:\Apps\2.exe"), &pinned).unwrap());
    assert!(store.record_quit(mk_rec("app.3", "Three", r"C:\Apps\3.exe"), &pinned).unwrap());
    assert!(store.record_quit(mk_rec("app.4", "Four", r"C:\Apps\4.exe"), &pinned).unwrap());
    let ids: Vec<&str> = store.recents().iter().map(|r| r.app_id.as_str()).collect();
    assert_eq!(ids, vec!["app.4", "app.3", "app.2"]);

    // Re-quitting `app.2` promotes it to MRU index 0 without duplicating.
    assert!(
        store
            .record_quit(mk_rec("APP.2", "Two Updated", r"C:\Apps\2.exe"), &pinned)
            .unwrap()
    );
    let ids: Vec<&str> = store.recents().iter().map(|r| r.app_id.as_str()).collect();
    assert_eq!(ids, vec!["APP.2", "app.4", "app.3"]);

    // Roundtrip from disk preserves order & metadata after explicit flush.
    store.flush().expect("flush should persist debounced recents");
    let reloaded = RecentAppStore::load_or_empty_at(recents_path.clone());
    assert_eq!(reloaded.recents(), store.recents());

    // Pinning `app.4` prunes it cleanly.
    let expanded_pins = vec![
        pinned[0].clone(),
        PinnedShortcut {
            app_id: "app.4".into(),
            title: "Four".into(),
            exe_path: Some(PathBuf::from(r"C:\Apps\4.exe")),
            launch_path: PathBuf::from(r"C:\Apps\4.exe"),
            profile_directory: None,
        },
    ];
    assert!(store.prune_pinned(&expanded_pins).unwrap());
    let ids: Vec<&str> = store.recents().iter().map(|r| r.app_id.as_str()).collect();
    assert_eq!(ids, vec!["APP.2", "app.3"]);

    // Individual remove (case-insensitive) & non-existent no-op.
    assert!(store.remove("app.2").unwrap());
    assert!(!store.remove("does.not.exist").unwrap());
    assert_eq!(store.recents().len(), 1);
    assert_eq!(store.recents()[0].app_id, "app.3");

    // Clear and verify disk roundtrip after explicit flush.
    assert!(store.clear().unwrap());
    assert!(!store.clear().unwrap());
    store.flush().expect("flush after clear should persist");
    let after_clear = RecentAppStore::load_or_empty_at(recents_path.clone());
    assert!(after_clear.recents().is_empty());

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn recent_app_store_async_debounced_coalesces_and_flushes_on_drop() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-recent-async-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let recents_path = tmp_dir.join("dock_recents.json");

    let mk_rec = |id: &str, title: &str| RecentAppRecord {
        app_id: id.into(),
        title: title.into(),
        exe_path: Some(PathBuf::from(format!(r"C:\Apps\{id}.exe"))),
        launch_path: Some(PathBuf::from(format!(r"C:\Apps\{id}.exe"))),
    };

    // 1. Rapid `record_quit` calls must NOT synchronously write to disk on the calling thread,
    //    and must flush cleanly on Drop even before the debounce window expires.
    {
        let mut store =
            RecentAppStore::load_or_empty_with_debounce(recents_path.clone(), Duration::from_secs(5));
        assert!(store.record_quit(mk_rec("a", "App A"), &[]).unwrap());
        assert!(store.record_quit(mk_rec("b", "App B"), &[]).unwrap());
        assert!(
            !recents_path.exists(),
            "record_quit must be non-blocking and defer disk I/O to the background debounce writer"
        );
    }
    let after_drop = RecentAppStore::load_or_empty_at(recents_path.clone());
    let ids: Vec<&str> = after_drop.recents().iter().map(|r| r.app_id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["b", "a"],
        "dropping RecentAppStore must flush coalesced pending recents to disk"
    );

    // 2. Short debounce window persists automatically in the background without calling flush().
    let _ = std::fs::remove_file(&recents_path);
    let mut store = RecentAppStore::load_or_empty_with_debounce(
        recents_path.clone(),
        Duration::from_millis(60),
    );
    assert!(store.record_quit(mk_rec("c", "App C"), &[]).unwrap());
    assert!(store.record_quit(mk_rec("d", "App D"), &[]).unwrap());
    let deadline = Instant::now() + Duration::from_secs(2);
    while !recents_path.exists() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(15));
    }
    assert!(recents_path.exists(), "background writer must persist after debounce window");
    let reloaded = RecentAppStore::load_or_empty_at(recents_path.clone());
    let ids: Vec<&str> = reloaded.recents().iter().map(|r| r.app_id.as_str()).collect();
    assert_eq!(ids, vec!["d", "c"]);

    // 3. `save_now()` immediately persists synchronously.
    assert!(store.remove("d").unwrap());
    store.save_now().expect("save_now should persist synchronously");
    let reloaded2 = RecentAppStore::load_or_empty_at(recents_path.clone());
    let ids2: Vec<&str> = reloaded2.recents().iter().map(|r| r.app_id.as_str()).collect();
    assert_eq!(ids2, vec!["c"]);

    drop(store);
    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn icon_override_store_case_insensitive_roundtrip_and_noop_guards() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-icon-overrides-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let path = tmp_dir.join("icon_overrides.json");

    let mut store = IconOverrideStore::load_or_empty_at(path.clone());
    assert!(store.is_empty());
    assert!(!path.exists());

    // Reject empty app_id / path.
    assert!(store.set_override("", r"C:\Icons\a.png").is_err());
    assert!(store.set_override("code", "").is_err());

    // Set overrides (case-insensitive key + Unicode path).
    assert!(
        store
            .set_override("Microsoft.VSCode", r"C:\Icons\自定义\code.png")
            .unwrap()
    );
    assert!(store.contains("microsoft.vscode"));
    assert_eq!(
        store.get("MICROSOFT.VSCODE"),
        Some(Path::new(r"C:\Icons\自定义\code.png"))
    );

    // Identical override is a zero-write no-op.
    std::fs::remove_file(&path).expect("remove json before no-op check");
    assert!(
        !store
            .set_override("microsoft.vscode", r"C:\Icons\自定义\code.png")
            .unwrap()
    );
    assert!(!path.exists(), "identical override must not rewrite disk");

    // Update path and verify atomic persistence roundtrip.
    assert!(
        store
            .set_override("MICROSOFT.VSCODE", r"C:\Icons\code_v2.ico")
            .unwrap()
    );
    assert!(store.set_override("discord", r"C:\Icons\discord.png").unwrap());
    let reloaded = IconOverrideStore::load_or_empty_at(path.clone());
    assert_eq!(reloaded.len(), 2);
    assert_eq!(
        reloaded.get("microsoft.vscode"),
        Some(Path::new(r"C:\Icons\code_v2.ico"))
    );
    assert_eq!(
        reloaded.get("DISCORD"),
        Some(Path::new(r"C:\Icons\discord.png"))
    );

    // Remove override (case-insensitive) and verify roundtrip.
    assert!(store.remove_override("Microsoft.VSCode").unwrap());
    assert!(!store.remove_override("Microsoft.VSCode").unwrap());
    assert!(!store.contains("microsoft.vscode"));
    let reloaded_after = IconOverrideStore::load_or_empty_at(path.clone());
    assert_eq!(reloaded_after.len(), 1);
    assert!(reloaded_after.contains("discord"));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn shell_settings_p2_flags_and_apps_recent_store_mru6_roundtrip() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-p2-stores-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    std::fs::create_dir_all(&tmp_dir).expect("create p2 test dir");

    // Legacy v4 JSON without P2 flags defaults both `secondary_docks` and `show_apps_launcher` to `true`.
    let settings_path = tmp_dir.join("settings.json");
    std::fs::write(
        &settings_path,
        "{\n  \"schema_version\": 4,\n  \"language\": \"zh\",\n  \"icon_tiles\": true\n}\n",
    )
    .expect("write v4 settings without P2 flags");
    let mut settings = ShellSettingsStore::load_or_default_at(settings_path.clone());
    assert!(settings.settings().secondary_docks);
    assert!(settings.settings().show_apps_launcher);

    settings.set_secondary_docks(false).expect("set_secondary_docks");
    settings
        .set_show_apps_launcher(false)
        .expect("set_show_apps_launcher");
    let reloaded_settings = ShellSettingsStore::load_or_default_at(settings_path);
    assert!(!reloaded_settings.settings().secondary_docks);
    assert!(!reloaded_settings.settings().show_apps_launcher);

    // AppsRecentStore: MRU cap = 6, dedup, zero disk write when empty/unchanged, disk roundtrip.
    let recent_path = tmp_dir.join("apps_recent.json");
    let mut recent = AppsRecentStore::load_or_empty_at(recent_path.clone());
    assert!(recent.items().is_empty());
    assert!(!recent_path.exists());

    let mk = |n: u32| AppsRecentRecord {
        id: format!("app:{n}"),
        title: format!("App {n}"),
        launch_path: Some(PathBuf::from(format!(r"C:\Apps\app{n}.lnk"))),
        icon_path: Some(PathBuf::from(format!(r"C:\Apps\app{n}.exe"))),
        aumid: n.is_multiple_of(2).then(|| format!("Vendor.App{n}_abc!App")),
    };
    for n in 1..=8 {
        assert!(recent.record_launch(mk(n)).expect("record_launch"));
    }
    let ids: Vec<&str> = recent.items().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["app:8", "app:7", "app:6", "app:5", "app:4", "app:3"]
    );

    // Re-launching `app:5` moves it to index 0 without duplicating.
    assert!(recent.record_launch(mk(5)).expect("promote app:5"));
    let ids: Vec<&str> = recent.items().iter().map(|r| r.id.as_str()).collect();
    assert_eq!(
        ids,
        vec!["app:5", "app:8", "app:7", "app:6", "app:4", "app:3"]
    );

    // Identical launch already at index 0 is a zero-write no-op.
    std::fs::remove_file(&recent_path).expect("remove apps_recent.json");
    assert!(!recent.record_launch(mk(5)).expect("no-op launch"));
    assert!(!recent_path.exists(), "identical top launch must not write disk");

    // Save, reload, remove, clear.
    recent.save().expect("save apps_recent");
    let reloaded_recent = AppsRecentStore::load_or_empty_at(recent_path);
    assert_eq!(reloaded_recent.items(), recent.items());
    assert!(recent.remove("APP:7").expect("remove APP:7"));
    assert_eq!(recent.items().len(), 5);
    assert!(recent.clear().expect("clear"));
    assert!(!recent.clear().expect("clear empty noop"));

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn initial_recycle_bin_status_is_zero_io_and_consistent_default() {
    let init = initial_recycle_bin_status();
    assert!(init.is_empty);
    assert_eq!(init.item_count, 0);
    assert_eq!(init.size_bytes, 0);
    assert_eq!(RecycleBinStatus::default(), init);
}

#[test]
fn query_recycle_bin_async_and_watcher_deliver_off_caller_thread() {
    let t0 = std::time::Instant::now();
    let rx = query_recycle_bin_channel();
    assert!(
        t0.elapsed() < std::time::Duration::from_millis(50),
        "query_recycle_bin_channel must return immediately"
    );
    let ch_status = rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("background SHQueryRecycleBinW should complete");
    assert_eq!(ch_status.is_empty, ch_status.item_count == 0);

    let watcher = AsyncRecycleBinWatcher::new();
    assert_eq!(watcher.cached_status(), RecycleBinStatus::initial_fast());
    assert!(watcher.try_take_updated().is_none());

    watcher.request_refresh();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut updated = None;
    while std::time::Instant::now() < deadline {
        if let Some(st) = watcher.try_take_updated() {
            updated = Some(st);
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let live = updated.expect("AsyncRecycleBinWatcher must report update after request_refresh");
    assert_eq!(live.is_empty, live.item_count == 0);
    assert_eq!(watcher.cached_status(), live);
    assert!(watcher.try_take_updated().is_none());
}

#[test]
fn decode_apps_recent_json_accepts_legacy_payload_without_aumid() {
    let legacy_json = r#"[
  {
"id": "app:legacy",
"title": "Legacy App",
"launch_path": "C:\\Apps\\legacy.lnk",
"icon_path": "C:\\Apps\\legacy.exe"
  },
  {
"id": "app:modern",
"title": "Modern App",
"launch_path": "C:\\Apps\\modern.lnk",
"icon_path": null,
"aumid": "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App"
  }
]"#;
    let decoded = decode_apps_recent_json(legacy_json).expect("decode legacy apps_recent");
    assert_eq!(decoded.len(), 2);
    assert_eq!(decoded[0].id, "app:legacy");
    assert_eq!(decoded[0].aumid, None);
    assert_eq!(decoded[1].id, "app:modern");
    assert_eq!(
        decoded[1].aumid.as_deref(),
        Some("Microsoft.WindowsNotepad_8wekyb3d8bbwe!App")
    );

    let reencoded = encode_apps_recent_json(&decoded);
    let roundtrip = decode_apps_recent_json(&reencoded).expect("roundtrip apps_recent");
    assert_eq!(roundtrip, decoded);
}

#[test]
fn pin_store_pin_app_at_inserts_at_drop_slot_and_dedupes() {
    let tmp_dir = std::env::temp_dir().join(format!(
        "rune-mac-shell-pinstore-pin-at-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&tmp_dir);
    let json_path = tmp_dir.join("dock_pins.json");

    let pin = |id: &str, exe: &str| PinnedShortcut {
        app_id: id.into(),
        title: id.into(),
        exe_path: Some(PathBuf::from(exe)),
        launch_path: PathBuf::from(exe),
        profile_directory: None,
    };
    fn ids(pins: &[PinnedShortcut]) -> Vec<&str> {
        pins.iter().map(|p| p.app_id.as_str()).collect()
    }

    let mut store = PinStore::load_or_seed_at(json_path.clone(), || {
        vec![pin("app.a", r"C:\A\a.exe"), pin("app.b", r"C:\B\b.exe")]
    });

    // Drop a running app between A and B.
    assert!(store.pin_app_at(pin("app.c", r"C:\C\c.exe"), 1).expect("pin_app_at(1)"));
    assert_eq!(ids(store.pins()), vec!["app.a", "app.c", "app.b"]);
    let reloaded = PinStore::load_or_seed_at(json_path.clone(), Vec::new);
    assert_eq!(reloaded.pins(), store.pins());

    // Out-of-range drop slots clamp to the end of the pinned zone.
    assert!(store.pin_app_at(pin("app.d", r"C:\D\d.exe"), 99).expect("pin_app_at(99)"));
    assert_eq!(ids(store.pins()), vec!["app.a", "app.c", "app.b", "app.d"]);

    // Already pinned (matched by exe path, different id casing) is a no-op.
    assert!(!store.pin_app_at(pin("APP.C", r"c:\c\C.EXE"), 0).expect("dedupe"));
    assert_eq!(ids(store.pins()), vec!["app.a", "app.c", "app.b", "app.d"]);

    let _ = std::fs::remove_dir_all(&tmp_dir);
}

#[test]
fn v5_default_pairs_media_and_preserves_custom_control_layouts() {
    use ControlTile::*;
    let old = vec![Connectivity, Toggles, NightLight, Display, Sound, Media];
    let original = ShellSettings {
        schema_version: 5,
        control_tiles: old.clone(),
        ..ShellSettings::default()
    };
    assert_eq!(original.clone().normalized().control_tiles, ShellSettings::default().control_tiles);
    let mut custom = original;
    custom.control_tiles.swap(0, 2);
    assert_eq!(custom.clone().normalized().control_tiles, custom.control_tiles);
    custom.schema_version = SHELL_SETTINGS_SCHEMA_VERSION;
    custom.control_tiles = old;
    assert_eq!(decode_settings_json(&encode_settings_json(&custom)).unwrap(), custom);
}

#[test]
fn v4_dock_values_survive_migration_and_round_trip() {
    let path = std::env::temp_dir().join(format!("settings-v5-{}.json",std::process::id()));
    std::fs::write(&path, r#"{"schema_version":4,"language":"zh-HK","dock_position":"RIGHT","downloads_folder":"D:\\測試","dock_auto_hide":true,"dodge_maximized":false,"show_recents":false,"genie_enabled":false,"dock_icon_size_dip":64}"#).unwrap();
    let mut store = ShellSettingsStore::load_or_default_at(path.clone());
    let mut next = store.settings().clone();
    assert_eq!(next.schema_version, SHELL_SETTINGS_SCHEMA_VERSION);
    assert_eq!(next.dock_position, crate::monitor_topology::DockEdge::Right);
    assert_eq!(next.downloads_folder.as_deref(), Some(r"D:\測試"));
    assert!(next.dock_auto_hide && !next.dodge_maximized && !next.show_recents && !next.genie_enabled);
    assert_eq!(next.dock_icon_size_dip, 64);
    assert_eq!(next.launcher_mode, super::LauncherMode::ClassicFullscreen);
    next.hot_corners[2] = super::HotCornerAction::Launcher;
    next.excluded_processes = vec![" Game.exe ".into(), "game.EXE".into()];
    next.folder_stacks.push(super::FolderStackSettings { path:r"C:\Games".into(), view:super::StackView::Fan, sort:super::StackSort::Added });
    next.control_tiles.reverse();
    store.update(next).unwrap();
    assert_eq!(store.settings().excluded_processes, ["Game.exe"]);
    assert_eq!(ShellSettingsStore::load_or_default_at(path.clone()).settings(),store.settings());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn dock_preferences_ignore_legacy_recents_and_validate_preview_and_indicator() {
    let settings = decode_settings_json(
        r#"{"schema_version":8,"show_recents":true,"dock_separate_minimized":true,"dock_preview_size":42,
            "dock_preview_fullscreen":true,"indicator_length":8,"indicator_thickness":100}"#,
    ).unwrap();
    assert!(!settings.show_recents);
    assert!(settings.dock_separate_minimized && settings.dock_preview_fullscreen);
    assert_eq!(settings.dock_preview_size, 2);
    assert_eq!((settings.indicator_length, settings.indicator_thickness), (48, 10));
    assert!(!settings.indicator_white);
    assert!(settings.preferences.ignore_background_processes);
    assert_eq!(decode_settings_json(&encode_settings_json(&settings)).unwrap(), settings);

    let disabled = decode_settings_json(
        r#"{"schema_version":6,"preferences":{"ignore_background_processes":false}}"#,
    )
    .unwrap();
    assert!(!disabled.preferences.ignore_background_processes);
}

#[test]
fn nanoshot_preferences_backward_compat_defaults_and_normalize() {
    // Legacy JSON omitting `preferences.shot` entirely populates safe defaults.
    let legacy = decode_settings_json(
        r#"{"schema_version":6,"preferences":{"theme":1}}"#,
    )
    .expect("decode legacy settings without shot");
    assert_eq!(legacy.preferences.shot, NanoShotPreferences::default());
    let def = &legacy.preferences.shot;
    assert!(def.enabled);
    assert!(!def.finish_on_release);
    assert!(!def.copy_also_saves);
    assert_eq!(def.save_directory, "");
    assert_eq!(def.file_name_template, DEFAULT_NANOSHOT_FILE_NAME_TEMPLATE);
    assert_eq!(def.image_format, 0);
    assert_eq!(def.jpeg_quality, 92);
    assert!(!def.hide_shell_during_capture);
    assert!(def.show_magnifier_loupe);
    assert!(def.auto_snap_windows);
    assert!(def.show_completion_toast);
    assert_eq!(def.default_stroke_width, 4);
    assert_eq!(def.default_accent_color, 0);
    assert_eq!(def.mosaic_block_size, 12);
    assert_eq!(def.ocr_language_tag, "");
    assert_eq!(def.history_limit, 20);
    assert_eq!(def.pin_default_opacity, 100);
    assert!(def.pin_keep_shadow);
    assert!(def.control_center_uses_nanoshot);
    assert_eq!(def.custom_send_command, "");

    // Out-of-range fields and blank templates normalize cleanly through `decode_settings_json`.
    let out_of_range = decode_settings_json(
        r#"{
            "schema_version": 6,
            "preferences": {
                "shot": {
                    "enabled": false,
                    "save_directory": "  D:\\Shots  ",
                    "file_name_template": "   ",
                    "image_format": 99,
                    "jpeg_quality": 10,
                    "default_stroke_width": 1,
                    "default_accent_color": 42,
                    "mosaic_block_size": 100,
                    "ocr_language_tag": "  zh-Hans-CN ",
                    "history_limit": 200,
                    "pin_default_opacity": 15,
                    "custom_send_command": "  code {path}  "
                }
            }
        }"#,
    )
    .expect("decode out-of-range shot preferences");
    let shot = &out_of_range.preferences.shot;
    assert!(!shot.enabled);
    assert_eq!(shot.save_directory, r"D:\Shots");
    assert_eq!(shot.file_name_template, DEFAULT_NANOSHOT_FILE_NAME_TEMPLATE);
    assert_eq!(shot.image_format, 2);
    assert_eq!(shot.jpeg_quality, 60);
    assert_eq!(shot.default_stroke_width, 2);
    assert_eq!(shot.default_accent_color, 7);
    assert_eq!(shot.mosaic_block_size, 24);
    assert_eq!(shot.ocr_language_tag, "zh-Hans-CN");
    assert_eq!(shot.history_limit, 20);
    assert_eq!(shot.pin_default_opacity, 50);
    assert_eq!(shot.custom_send_command, "code {path}");

    // Verify stroke width snapping across 2 / 4 / 6 and upper clamps.
    let mut s = NanoShotPreferences {
        jpeg_quality: 150,
        mosaic_block_size: 2,
        pin_default_opacity: 180,
        default_stroke_width: 3,
        ..NanoShotPreferences::default()
    };
    s.normalize();
    assert_eq!(s.jpeg_quality, 100);
    assert_eq!(s.mosaic_block_size, 6);
    assert_eq!(s.pin_default_opacity, 100);
    assert_eq!(s.default_stroke_width, 4);

    s.default_stroke_width = 5;
    s.normalize();
    assert_eq!(s.default_stroke_width, 6);

    // Roundtrip serialization preserves normalized values.
    let roundtrip =
        decode_settings_json(&encode_settings_json(&out_of_range)).expect("roundtrip shot");
    assert_eq!(roundtrip.preferences.shot, out_of_range.preferences.shot);
}

#[test]
fn legacy_settings_json_without_files_field_deserializes_with_safe_defaults() {
    let legacy = r#"{
        "schema_version": 6,
        "language": "zh-CN",
        "preferences": {
            "blur": 80,
            "shortcuts": {
                "open_dock": { "enabled": true, "chord": "Alt+D" }
            }
        }
    }"#;
    let decoded = decode_settings_json(legacy).expect("legacy JSON without files must decode");
    let files = &decoded.preferences.files;
    assert_eq!(*files, NanoFilesPreferences::default());
    assert!(files.enabled);
    assert_eq!(files.default_view, 0);
    assert_eq!(files.default_sort, 1);
    assert!(files.folders_first);
    assert!(!files.show_hidden_files);
    assert!(files.show_extensions);
    assert!(files.show_drop_shelf);
    assert!(files.show_bookmarks_section);
    assert!(files.show_locations_section);
    assert!(files.confirm_eject_disk);
    assert!(!files.sidebar_on_right);
    assert!(files.custom_sidebar_groups.is_empty());
    assert!(files.show_path_bar);
    assert!(files.double_click_open);
    assert!(!files.compact_rows);
    assert!(files.quick_look_enabled);
    assert!(files.browse_archives_as_folders);
    assert!(!files.calculate_folder_sizes);
    assert!(files.confirm_permanent_delete);
    assert!(files.show_thumbnails);
    assert_eq!(files.default_terminal, 0);
    assert!(files.intercept_dock_finder);
    assert!(files.intercept_radial_explorer);
    assert!(files.intercept_win_e, "intercept_win_e must default to true");
    assert!(files.index_for_spotlight);
    assert!(files.custom_bookmarks.is_empty());
    assert_eq!(files.new_file_templates, default_new_file_templates());
    assert_eq!(files.new_file_templates.len(), 4);

    // Legacy shortcuts JSON omitting `open_files` must populate `Alt+E` enabled.
    assert!(decoded.preferences.shortcuts.open_files.enabled);
    assert_eq!(decoded.preferences.shortcuts.open_files.chord, "Alt+E");
}

#[test]
fn legacy_files_json_without_new_file_templates_populates_four_defaults() {
    let legacy_with_files = r#"{
        "schema_version": 6,
        "preferences": {
            "files": {
                "default_view": 1,
                "show_hidden_files": true
            }
        }
    }"#;
    let decoded = decode_settings_json(legacy_with_files).expect("decode legacy files prefs");
    let templates = &decoded.preferences.files.new_file_templates;
    assert_eq!(templates, &default_new_file_templates());
    assert_eq!(templates.len(), 4);
    assert_eq!(templates[0].label, "文本文档");
    assert_eq!(templates[0].extension, "txt");
    assert_eq!(templates[1].label, "Markdown 文档");
    assert_eq!(templates[1].extension, "md");
    assert_eq!(templates[2].label, "JSON 文件");
    assert_eq!(templates[2].extension, "json");
    assert_eq!(templates[3].label, "PowerShell 脚本");
    assert_eq!(templates[3].extension, "ps1");
}

#[test]
fn nanofiles_preferences_normalize_sanitizes_deduplicates_and_caps_new_file_templates() {
    let mut prefs = NanoFilesPreferences {
        new_file_templates: vec![
            NanoFilesNewItemTemplate {
                label: "  笔记  ".into(),
                extension: "  ..MD ".into(),
            },
            NanoFilesNewItemTemplate {
                label: "   ".into(),
                extension: ".YAML".into(),
            },
            NanoFilesNewItemTemplate {
                label: "重复 MD".into(),
                extension: "md".into(),
            },
            NanoFilesNewItemTemplate {
                label: "带非法字符".into(),
                extension: r#"/\:*?"<>|.t*x?t"#.into(),
            },
            NanoFilesNewItemTemplate {
                label: "空扩展名".into(),
                extension: "  .../:*?\"<>|  ".into(),
            },
        ],
        ..NanoFilesPreferences::default()
    };
    for idx in 0..30 {
        prefs.new_file_templates.push(NanoFilesNewItemTemplate {
            label: format!("Item {idx}"),
            extension: format!("e{idx}"),
        });
    }

    prefs.normalize();
    assert_eq!(prefs.new_file_templates.len(), 24);
    assert_eq!(
        prefs.new_file_templates[0],
        NanoFilesNewItemTemplate {
            label: "笔记".into(),
            extension: "md".into(),
        }
    );
    assert_eq!(
        prefs.new_file_templates[1],
        NanoFilesNewItemTemplate {
            label: "YAML".into(),
            extension: "yaml".into(),
        }
    );
    assert_eq!(
        prefs.new_file_templates[2],
        NanoFilesNewItemTemplate {
            label: "带非法字符".into(),
            extension: "txt".into(),
        }
    );
    assert_eq!(prefs.new_file_templates[3].extension, "e0");
    assert_eq!(prefs.new_file_templates[23].extension, "e20");
}

#[test]
fn nanofiles_preferences_normalize_clamps_enums_and_deduplicates_bookmarks() {
    let raw = r#"{
        "schema_version": 6,
        "preferences": {
            "files": {
                "default_view": 99,
                "default_sort": 77,
                "default_terminal": 42,
                "intercept_win_e": true,
                "custom_bookmarks": [
                    "  C:\\Projects  ",
                    "",
                    "   ",
                    "c:\\projects",
                    "D:\\Media\\Photos",
                    "d:\\media\\photos"
                ]
            }
        }
    }"#;
    let decoded = decode_settings_json(raw).expect("decode nanofiles prefs");
    let files = &decoded.preferences.files;
    assert_eq!(files.default_view, 2);
    assert_eq!(files.default_sort, 3);
    assert_eq!(files.default_terminal, 2);
    assert!(files.intercept_win_e);
    assert_eq!(
        files.custom_bookmarks,
        vec![r"C:\Projects".to_string(), r"D:\Media\Photos".to_string()]
    );

    let roundtrip = decode_settings_json(&encode_settings_json(&decoded)).expect("roundtrip");
    assert_eq!(roundtrip.preferences.files, *files);
}

#[test]
fn nanomonitor_preferences_v2_defaults_backward_compat_and_tab_clamp() {
    // Legacy v1 JSON omitting the 5 new v2 fields must deserialize with safe v2 defaults.
    let legacy = r#"{
        "schema_version": 6,
        "preferences": {
            "nano_monitor": {
                "enabled": true,
                "sample_interval_ms": 2000,
                "default_tab": 8
            }
        }
    }"#;
    let decoded = decode_settings_json(legacy).expect("decode v1 nano_monitor JSON");
    let m = &decoded.preferences.nano_monitor;
    assert_eq!(m.sample_interval_ms, 2000);
    assert_eq!(m.default_tab, 8);
    assert!(!m.replace_system_taskmgr_ifeo);
    assert!(m.intercept_ctrl_shift_esc);
    assert!(m.show_heat_shading);
    assert!(m.default_group_by_app);
    assert!(m.show_device_drawer);

    // Out-of-range default_tab clamps to 10 (11 tabs: 0..=10) and custom bool flags round-trip.
    let raw = r#"{
        "schema_version": 6,
        "preferences": {
            "nano_monitor": {
                "default_tab": 99,
                "replace_system_taskmgr_ifeo": true,
                "intercept_ctrl_shift_esc": false,
                "show_heat_shading": false,
                "default_group_by_app": false,
                "show_device_drawer": false
            }
        }
    }"#;
    let updated = decode_settings_json(raw).expect("decode v2 nano_monitor JSON");
    let mv2 = &updated.preferences.nano_monitor;
    assert_eq!(mv2.default_tab, 10);
    assert!(mv2.replace_system_taskmgr_ifeo);
    assert!(!mv2.intercept_ctrl_shift_esc);
    assert!(!mv2.show_heat_shading);
    assert!(!mv2.default_group_by_app);
    assert!(!mv2.show_device_drawer);

    let roundtrip = decode_settings_json(&encode_settings_json(&updated)).expect("roundtrip");
    assert_eq!(roundtrip.preferences.nano_monitor, *mv2);
}

#[test]
fn nanofiles_preferences_sidebar_groups_and_flags_compat_and_normalize() {
    // Legacy JSON containing `preferences.files` without the 5 new sidebar fields must decode cleanly.
    let legacy_files_json = r#"{
        "schema_version": 6,
        "preferences": {
            "files": {
                "default_view": 2,
                "show_drop_shelf": true
            }
        }
    }"#;
    let legacy = decode_settings_json(legacy_files_json).expect("decode legacy files prefs");
    let lf = &legacy.preferences.files;
    assert!(lf.show_drop_shelf);
    assert!(lf.show_bookmarks_section);
    assert!(lf.show_locations_section);
    assert!(lf.confirm_eject_disk);
    assert!(!lf.sidebar_on_right);
    assert!(lf.custom_sidebar_groups.is_empty());

    // Normalize trims titles/ids/paths, removes blank titles/ids/paths, deduplicates by id, and caps at 16.
    let mut prefs = NanoFilesPreferences {
        show_bookmarks_section: false,
        show_locations_section: false,
        confirm_eject_disk: false,
        sidebar_on_right: true,
        custom_sidebar_groups: vec![
            NanoFilesSidebarGroup {
                id: "  grp-work  ".into(),
                title: "  工作区  ".into(),
                paths: vec![
                    "  C:\\Work\\Docs  ".into(),
                    "".into(),
                    "   ".into(),
                    "c:\\work\\docs".into(),
                    "D:\\Work\\Assets".into(),
                ],
            },
            NanoFilesSidebarGroup {
                id: "GRP-WORK".into(),
                title: "重复 ID 应被去重".into(),
                paths: vec![r"C:\Ignored".into()],
            },
            NanoFilesSidebarGroup {
                id: "empty-title".into(),
                title: "   ".into(),
                paths: vec![r"C:\Ignored".into()],
            },
            NanoFilesSidebarGroup {
                id: "   ".into(),
                title: "无 ID".into(),
                paths: vec![r"C:\Ignored".into()],
            },
        ],
        ..NanoFilesPreferences::default()
    };
    for idx in 0..20 {
        prefs.custom_sidebar_groups.push(NanoFilesSidebarGroup {
            id: format!("grp-{idx}"),
            title: format!("Group {idx}"),
            paths: vec![format!(r"C:\Dir{idx}")],
        });
    }

    prefs.normalize();
    assert_eq!(prefs.custom_sidebar_groups.len(), MAX_CUSTOM_SIDEBAR_GROUPS);
    assert_eq!(
        prefs.custom_sidebar_groups[0],
        NanoFilesSidebarGroup {
            id: "grp-work".into(),
            title: "工作区".into(),
            paths: vec![r"C:\Work\Docs".into(), r"D:\Work\Assets".into()],
        }
    );
    assert_eq!(prefs.custom_sidebar_groups[1].id, "grp-0");
    assert_eq!(prefs.custom_sidebar_groups[15].id, "grp-14");

    // Full settings JSON roundtrip preserves all new sidebar fields & custom groups.
    let mut settings = ShellSettings::default();
    settings.preferences.files = prefs.clone();
    let roundtrip =
        decode_settings_json(&encode_settings_json(&settings)).expect("roundtrip sidebar prefs");
    assert_eq!(roundtrip.preferences.files, prefs);
}

#[test]
fn schema_v8_migrates_legacy_win_e_takeover_and_preserves_explicit_v8_opt_out() {
    let legacy_v7 = r#"{"schema_version":7,"preferences":{"files":{"enabled":true,"intercept_win_e":false}}}"#;
    let migrated = decode_settings_json(legacy_v7).expect("decode v7 settings");
    assert!(migrated.preferences.files.intercept_win_e);

    let legacy_disabled = r#"{"schema_version":7,"preferences":{"files":{"enabled":false,"intercept_win_e":false}}}"#;
    let kept_off = decode_settings_json(legacy_disabled).expect("decode v7 disabled files");
    assert!(!kept_off.preferences.files.intercept_win_e);

    let explicit_v8_off = r#"{"schema_version":8,"preferences":{"files":{"enabled":true,"intercept_win_e":false}}}"#;
    let opted_out = decode_settings_json(explicit_v8_off).expect("decode v8 opt-out");
    assert!(!opted_out.preferences.files.intercept_win_e);
}

#[test]
fn nano_window_open_behavior_defaults_to_prefer_existing_and_roundtrips() {
    use super::NanoWindowOpenBehavior;

    let defaults = ShellSettings::default();
    assert_eq!(
        defaults.preferences.nano_window_open_behavior,
        NanoWindowOpenBehavior::PreferExisting
    );
    assert_eq!(NanoWindowOpenBehavior::NewWindow.to_choice_index(), 0);
    assert_eq!(NanoWindowOpenBehavior::PreferExisting.to_choice_index(), 1);
    assert_eq!(
        NanoWindowOpenBehavior::from_choice_index(0),
        NanoWindowOpenBehavior::NewWindow
    );
    assert_eq!(
        NanoWindowOpenBehavior::from_choice_index(1),
        NanoWindowOpenBehavior::PreferExisting
    );

    // Legacy JSON without `nano_window_open_behavior` defaults to PreferExisting.
    let legacy = decode_settings_json(r#"{"schema_version":8,"preferences":{}}"#)
        .expect("decode legacy without nano_window_open_behavior");
    assert_eq!(
        legacy.preferences.nano_window_open_behavior,
        NanoWindowOpenBehavior::PreferExisting
    );

    // Explicit `new_window` persists cleanly through encode/decode.
    let mut cfg = ShellSettings::default();
    cfg.preferences.nano_window_open_behavior = NanoWindowOpenBehavior::NewWindow;
    let encoded = encode_settings_json(&cfg);
    let decoded = decode_settings_json(&encoded).expect("decode new_window");
    assert_eq!(
        decoded.preferences.nano_window_open_behavior,
        NanoWindowOpenBehavior::NewWindow
    );
}
