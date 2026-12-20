use std::path::Path;

use shell_ui::UiLocale;

use super::client::{
    apply_sha256sums, build_download_agent_config, build_manifest_agent_config,
    is_allowed_release_host, sanitize_filename, sha256_file, validate_release_url,
};
use super::installer::{build_portable_update_script, detect_install_mode_from_exe};
use super::model::{
    AvailableUpdate, InstallMode, ReleaseManifest, SemVer, UpdateStatus, is_valid_sha256_hex,
    parse_github_release_api_json, parse_sha256sums,
};
use super::service::{build_update_toast_copy, should_notify_for_version};

#[test]
fn semver_parsing_and_ordering_handle_v_prefix_and_prerelease() {
    let v016 = SemVer::parse("0.1.6").expect("0.1.6");
    let v017_tag = SemVer::parse("v0.1.7").expect("v0.1.7");
    let v017_rc = SemVer::parse("v0.1.7-rc.1").expect("v0.1.7-rc.1");
    let v017_beta = SemVer::parse("0.1.7-beta.2").expect("0.1.7-beta.2");
    let v100 = SemVer::parse("V1.0.0+build42").expect("1.0.0");

    assert!(v017_tag.is_newer_than(&v016));
    assert!(v017_tag.is_newer_than(&v017_rc));
    assert!(v017_rc.is_newer_than(&v017_beta));
    assert!(v017_beta.is_newer_than(&v016));
    assert!(v100.is_newer_than(&v017_tag));
    assert!(!v016.is_newer_than(&v016));

    assert!(SemVer::parse("").is_none());
    assert!(SemVer::parse("not-a-version").is_none());
    assert!(SemVer::parse("1.2.3.4").is_none());
}

#[test]
fn latest_json_manifest_and_install_mode_selection() {
    let sample_sha = "a".repeat(64);
    let portable_sha = "b".repeat(64);
    let raw = format!(
        r#"{{
          "schema_version": 1,
          "version": "0.1.7",
          "tag": "v0.1.7",
          "published_at": "2026-12-20T00:00:00Z",
          "release_url": "https://github.com/DimoADE/NanoDock/releases/tag/v0.1.7",
          "notes": "Auto-updater release",
          "installer": {{
            "filename": "NanoDock-v0.1.7-x64-Setup.exe",
            "latest_filename": "NanoDock-x64-Setup.exe",
            "url": "https://github.com/DimoADE/NanoDock/releases/download/v0.1.7/NanoDock-v0.1.7-x64-Setup.exe",
            "sha256": "{sample_sha}",
            "size_bytes": 12345678
          }},
          "portable": {{
            "filename": "NanoDock-v0.1.7-x64-portable.zip",
            "latest_filename": "NanoDock-x64-portable.zip",
            "url": "https://github.com/DimoADE/NanoDock/releases/download/v0.1.7/NanoDock-v0.1.7-x64-portable.zip",
            "sha256": "{portable_sha}",
            "size_bytes": 11345678
          }}
        }}"#
    );
    let manifest: ReleaseManifest = serde_json::from_str(&raw).expect("parse latest.json");
    let inst = AvailableUpdate::from_manifest(manifest.clone(), InstallMode::Installer);
    assert_eq!(inst.mode, InstallMode::Installer);
    assert!(inst.has_verified_package());
    assert_eq!(
        inst.asset.as_ref().map(|a| a.filename.as_str()),
        Some("NanoDock-v0.1.7-x64-Setup.exe")
    );

    let port = AvailableUpdate::from_manifest(manifest, InstallMode::Portable);
    assert_eq!(port.mode, InstallMode::Portable);
    assert!(port.has_verified_package());
    assert_eq!(
        port.asset.as_ref().map(|a| a.filename.as_str()),
        Some("NanoDock-v0.1.7-x64-portable.zip")
    );
}

#[test]
fn github_api_fallback_parses_assets_and_applies_sha256sums() {
    let api = r#"{
      "tag_name": "v0.1.8",
      "html_url": "https://github.com/DimoADE/NanoDock/releases/tag/v0.1.8",
      "published_at": "2026-12-21T10:00:00Z",
      "body": "Bug fixes",
      "draft": false,
      "prerelease": false,
      "assets": [
        {
          "name": "NanoDock-v0.1.8-x64-Setup.exe",
          "browser_download_url": "https://github.com/DimoADE/NanoDock/releases/download/v0.1.8/NanoDock-v0.1.8-x64-Setup.exe",
          "size": 15000000
        },
        {
          "name": "NanoDock-v0.1.8-x64-portable.zip",
          "browser_download_url": "https://github.com/DimoADE/NanoDock/releases/download/v0.1.8/NanoDock-v0.1.8-x64-portable.zip",
          "size": 14000000
        },
        {
          "name": "SHA256SUMS.txt",
          "browser_download_url": "https://github.com/DimoADE/NanoDock/releases/download/v0.1.8/SHA256SUMS.txt",
          "size": 300
        }
      ]
    }"#;

    let (mut manifest, sums_url) = parse_github_release_api_json(api).expect("parse api json");
    assert_eq!(manifest.version, "0.1.8");
    assert!(sums_url.is_some());

    let h_setup = "1".repeat(64);
    let h_zip = "2".repeat(64);
    let sums_text = format!(
        "{h_setup}  NanoDock-v0.1.8-x64-Setup.exe\n{h_zip}  *NanoDock-v0.1.8-x64-portable.zip\n"
    );
    let parsed = parse_sha256sums(&sums_text);
    assert_eq!(parsed.len(), 2);
    apply_sha256sums(&mut manifest, &parsed);
    assert_eq!(manifest.installer.as_ref().unwrap().sha256, h_setup);
    assert_eq!(manifest.portable.as_ref().unwrap().sha256, h_zip);
}

#[test]
fn url_allowlist_and_filename_sanitizer_block_unsafe_inputs() {
    assert!(is_allowed_release_host("github.com"));
    assert!(is_allowed_release_host("objects.githubusercontent.com"));
    assert!(!is_allowed_release_host("evil.example.com"));
    assert!(!is_allowed_release_host("github.com.evil.test"));

    assert!(validate_release_url("http://github.com/DimoADE/NanoDock").is_err());
    assert!(validate_release_url("https://127.0.0.1/latest.json").is_err());
    assert!(validate_release_url("https://evil.example.com/setup.exe").is_err());

    assert_eq!(
        sanitize_filename("NanoDock-v0.1.7-x64-Setup.exe").unwrap(),
        "NanoDock-v0.1.7-x64-Setup.exe"
    );
    assert!(sanitize_filename("../evil.exe").is_err());
    assert!(sanitize_filename(r"a\b.exe").is_err());
    assert!(sanitize_filename("C:\\evil.exe").is_err());
}

#[test]
fn sha256_file_matches_known_vector_and_validates_hex() {
    let dir = std::env::temp_dir().join(format!(
        "nanodock-updater-test-{}",
        std::process::id()
    ));
    let _ = std::fs::create_dir_all(&dir);
    let path = dir.join("vector.bin");
    std::fs::write(&path, b"abc").expect("write test vector");

    let digest = sha256_file(&path).expect("hash file");
    assert_eq!(
        digest,
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert!(is_valid_sha256_hex(&digest));
    assert!(!is_valid_sha256_hex("short"));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn skip_version_and_reminder_deduplication_rules() {
    assert!(should_notify_for_version("0.1.7", "", None, false));
    assert!(!should_notify_for_version("0.1.7", "0.1.7", None, false));
    assert!(!should_notify_for_version("0.1.7", "v0.1.7", None, false));
    assert!(!should_notify_for_version("0.1.7", "", Some("0.1.7"), false));
    assert!(should_notify_for_version("0.1.8", "0.1.7", Some("0.1.7"), false));
    assert!(!should_notify_for_version("0.1.8", "", None, true));
}

#[test]
fn install_mode_detection_and_portable_script_escaping() {
    let dir = std::env::temp_dir().join(format!(
        "nanodock-mode-test-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    let exe = dir.join("NanoDock.exe");
    std::fs::write(&exe, b"").expect("exe");
    assert_eq!(detect_install_mode_from_exe(&exe), InstallMode::Portable);

    std::fs::write(dir.join("unins000.exe"), b"").expect("unins");
    assert_eq!(detect_install_mode_from_exe(&exe), InstallMode::Installer);
    let _ = std::fs::remove_dir_all(&dir);

    let script = build_portable_update_script(
        4242,
        Path::new(r"C:\Users\O'Reilly\updates\NanoDock.zip"),
        Path::new(r"C:\Apps\NanoDock"),
        Path::new(r"C:\Apps\NanoDock\NanoDock.exe"),
        Path::new(r"C:\Users\O'Reilly\updates\apply.ps1"),
    );
    assert!(script.contains("$pidToWait = 4242"));
    assert!(script.contains("O''Reilly"));
    assert!(script.contains("Expand-Archive"));
}

#[test]
fn update_status_and_toast_copy_cover_all_four_locales_cleanly() {
    let avail = AvailableUpdate {
        version: "0.2.0".into(),
        tag: "v0.2.0".into(),
        published_at: String::new(),
        release_url: "https://github.com/DimoADE/NanoDock/releases/tag/v0.2.0".into(),
        notes: String::new(),
        mode: InstallMode::Installer,
        asset: None,
    };
    let statuses = [
        UpdateStatus::Idle,
        UpdateStatus::Checking,
        UpdateStatus::UpToDate {
            checked_version: "0.1.6".into(),
        },
        UpdateStatus::Available(avail.clone()),
        UpdateStatus::Downloading {
            update: avail.clone(),
            percent: 42,
        },
        UpdateStatus::Verifying {
            update: avail.clone(),
        },
        UpdateStatus::Error {
            message: "network timeout".into(),
            last_available: None,
        },
    ];
    for &locale in UiLocale::ALL {
        let (title, body) = build_update_toast_copy(locale, "v0.2.0");
        assert!(!title.is_empty() && !body.is_empty());
        for st in &statuses {
            let text = st.summary_text(locale);
            assert!(!text.is_empty());
            assert!(!text.contains("DIP"));
            assert!(!text.contains("::"));
        }
    }
}

#[test]
fn updater_http_configs_explicitly_select_native_tls_and_https_only() {
    for cfg in [build_manifest_agent_config(), build_download_agent_config()] {
        assert!(cfg.https_only(), "updater client must enforce HTTPS-only");
        assert_eq!(
            cfg.tls_config().provider(),
            ureq::tls::TlsProvider::NativeTls,
            "ureq 3.x defaults to Rustls (unenabled feature) and panics on HTTPS unless NativeTls is explicit"
        );
    }
}
