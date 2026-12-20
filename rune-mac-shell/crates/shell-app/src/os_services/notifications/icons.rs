//! Multi-tier straight-alpha `48×48` RGBA icon extraction and cache (`appLogoOverride` ->
//! WinRT `AppDisplayInfo::GetLogo` -> `shell:AppsFolder\<AUMID>` / `.exe`).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::UNIX_EPOCH;

use shell_win32::{extract_icon_from_path, load_image_icon_from_path_no_shell_fallback};

use super::super::app_discovery::extract_app_display_logo_straight_rgba_on_mta;
use super::types::NOTIFICATION_ICON_PX;

type NotificationIconPixels = (u32, u32, Vec<u8>);
type NotificationIconCacheMap = HashMap<String, NotificationIconPixels>;

static ICON_CACHE: OnceLock<Mutex<NotificationIconCacheMap>> = OnceLock::new();

fn icon_cache() -> &'static Mutex<NotificationIconCacheMap> {
    ICON_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

fn cache_lookup_icon(key: &str) -> Option<NotificationIconPixels> {
    icon_cache()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(key)
        .cloned()
}

fn cache_store_icon(key: String, val: NotificationIconPixels) {
    let mut map = icon_cache().lock().unwrap_or_else(|e| e.into_inner());
    if map.len() >= 128 && !map.contains_key(&key) {
        map.clear();
    }
    map.insert(key, val);
}

fn file_fingerprint(path: &str) -> Option<(u64, u128)> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis());
    Some((meta.len(), mtime_ms))
}

fn load_image_file_straight_rgba(path: &str) -> Option<NotificationIconPixels> {
    let p = Path::new(path);
    if !p.is_file() {
        return None;
    }
    if let Ok(icon) = load_image_icon_from_path_no_shell_fallback(p, NOTIFICATION_ICON_PX) {
        let straight = icon.to_straight_rgba();
        return Some((icon.width, icon.height, straight));
    }
    // Only allow Shell icon extraction for explicit executable/shortcut/ICO files; NEVER fall back
    // to Shell `SIIGBF_ICONONLY` on extensionless/temporary/image avatar files (which returns the
    // blank white document placeholder icon).
    let ext = p
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if matches!(ext.as_str(), "exe" | "dll" | "lnk" | "ico")
        && let Ok(icon) = extract_icon_from_path(p, NOTIFICATION_ICON_PX)
    {
        let straight = icon.to_straight_rgba();
        return Some((icon.width, icon.height, straight));
    }
    None
}

fn extract_shell_aumid_icon_straight_rgba(aumid: &str) -> Option<NotificationIconPixels> {
    let clean = aumid.trim();
    if clean.is_empty() {
        return None;
    }
    // 1. Direct filesystem `.exe` path (if primary_id is a path)
    if (clean.contains('\\') || clean.contains('/'))
        && Path::new(clean).is_file()
        && let Ok(icon) = extract_icon_from_path(Path::new(clean), NOTIFICATION_ICON_PX)
    {
        let straight = icon.to_straight_rgba();
        return Some((icon.width, icon.height, straight));
    }
    // 2. Shell `shell:AppsFolder\<AUMID>` extraction (works for UWP, MSIX, and Electron/Win32 AUMIDs)
    let virtual_path = PathBuf::from(format!(r"shell:AppsFolder\{clean}"));
    if let Ok(icon) = extract_icon_from_path(&virtual_path, NOTIFICATION_ICON_PX) {
        let straight = icon.to_straight_rgba();
        return Some((icon.width, icon.height, straight));
    }
    None
}

fn is_windows_security_identifier(id: &str) -> bool {
    let lower = id.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return false;
    }
    lower.contains("sechealthui")
        || lower.contains("securityhealth")
        || lower.contains("windowsdefender")
        || lower.contains("windows.defender")
        || lower.contains("securityandmaintenance")
        || lower.contains("windows security")
        || id.contains("安全中心")
}

/// Extracts the real Windows Security shield icon from the local OS (`Microsoft.SecHealthUI`
/// UWP/MSIX package on Windows 11, legacy `Microsoft.Windows.SecHealthUI`, or
/// `%SystemRoot%\System32\SecurityHealthSystray.exe`) so Windows Security notifications render
/// their authentic icon instead of a single-letter `"S"` fallback badge.
fn extract_windows_security_icon_straight_rgba() -> Option<NotificationIconPixels> {
    const AUMID_CANDIDATES: &[&str] = &[
        "Microsoft.SecHealthUI_8wekyb3d8bbwe!SecHealthUI",
        "Microsoft.Windows.SecHealthUI_cw5n1h2txyewy!SecHealthUI",
    ];
    for aumid in AUMID_CANDIDATES {
        let virtual_path = PathBuf::from(format!(r"shell:AppsFolder\{aumid}"));
        if let Ok(icon) = extract_icon_from_path(&virtual_path, NOTIFICATION_ICON_PX) {
            let straight = icon.to_straight_rgba();
            return Some((icon.width, icon.height, straight));
        }
    }
    let sys_root = std::env::var_os("SystemRoot")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    for exe in ["SecurityHealthSystray.exe", "SecurityHealthUI.exe"] {
        let path = sys_root.join("System32").join(exe);
        if path.is_file()
            && let Ok(icon) = extract_icon_from_path(&path, NOTIFICATION_ICON_PX)
        {
            let straight = icon.to_straight_rgba();
            return Some((icon.width, icon.height, straight));
        }
    }
    None
}

pub(super) fn resolve_notification_icon_on_mta(
    icon_key: &str,
    logo_override_path: Option<&str>,
    secondary_icon_path: Option<&str>,
    winrt_display_info: Option<&windows::ApplicationModel::AppDisplayInfo>,
    app_id: &str,
    parent_id: Option<&str>,
) -> Option<NotificationIconPixels> {
    let effective_cache_key = match logo_override_path.and_then(file_fingerprint) {
        Some((len, mtime_ms)) => format!("{icon_key}#{len}:{mtime_ms}"),
        None => icon_key.to_string(),
    };
    if let Some(cached) = cache_lookup_icon(&effective_cache_key) {
        return Some(cached);
    }

    let is_win_sec = is_windows_security_identifier(app_id)
        || parent_id.is_some_and(is_windows_security_identifier)
        || is_windows_security_identifier(icon_key);

    let resolved = logo_override_path
        .and_then(load_image_file_straight_rgba)
        .or_else(|| {
            secondary_icon_path
                .filter(|sec| Some(*sec) != logo_override_path)
                .and_then(load_image_file_straight_rgba)
        })
        .or_else(|| {
            winrt_display_info
                .and_then(|d| extract_app_display_logo_straight_rgba_on_mta(d, NOTIFICATION_ICON_PX))
        })
        .or_else(|| extract_shell_aumid_icon_straight_rgba(app_id))
        .or_else(|| parent_id.and_then(extract_shell_aumid_icon_straight_rgba))
        .or_else(|| is_win_sec.then(extract_windows_security_icon_straight_rgba).flatten());

    // Cache positive hits only so transiently unreadable/empty avatar files can resolve on retry.
    if let Some(ref hit) = resolved {
        cache_store_icon(effective_cache_key, hit.clone());
    }
    resolved
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_security_identifier_matches_modern_and_legacy_toast_aumids() {
        assert!(is_windows_security_identifier("Windows.SystemToast.SecurityAndMaintenance"));
        assert!(is_windows_security_identifier("Microsoft.SecHealthUI_8wekyb3d8bbwe!SecHealthUI"));
        assert!(is_windows_security_identifier("Microsoft.Windows.SecHealthUI_cw5n1h2txyewy!SecHealthUI"));
        assert!(is_windows_security_identifier("Windows.Defender.SecurityCenter"));
        assert!(is_windows_security_identifier("SecurityHealth"));
        assert!(is_windows_security_identifier("Windows 安全中心"));
        assert!(!is_windows_security_identifier("NanoDock.Bluetooth"));
        assert!(!is_windows_security_identifier("com.tencent.xin"));
    }

    #[test]
    fn windows_security_notification_resolves_real_non_empty_icon_on_windows() {
        let icon = resolve_notification_icon_on_mta(
            "windows.systemtoast.securityandmaintenance",
            None,
            None,
            None,
            "Windows.SystemToast.SecurityAndMaintenance",
            None,
        )
        .expect("Windows Security real shield icon should resolve on Windows");
        assert_eq!(icon.0, NOTIFICATION_ICON_PX);
        assert_eq!(icon.1, NOTIFICATION_ICON_PX);
        assert!(
            icon.2.as_chunks::<4>().0.iter().any(|px| px[3] > 16),
            "Windows Security icon should have visible non-transparent pixels"
        );
    }
}
