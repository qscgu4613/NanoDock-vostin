//! Curated Windows built-in System Tools catalog and fast Registry GUI app supplement.
//!
//! Runs strictly on the background low-priority scan thread (never on the UI thread) so Launchpad
//! and Nano Start Menu expose the full installed application + system administration catalog while
//! staying strictly deduplicated against Start Menu, Desktop, and UWP/MSIX entries.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use windows_registry::{CURRENT_USER, Key, LOCAL_MACHINE};

use crate::icons::expand_env_strings;
use crate::window_tracker::{SystemLocale, normalize_path_key};

use super::categories::{AppCategory, SpotlightEntry, SpotlightItemKind, classify_app_category};
use super::filter::{canonical_target_key, is_blacklisted_title_or_target, is_launchpad_noise_app};

struct BuiltinSystemToolSpec {
    rel_path: &'static str,
    title_zh_cn: &'static str,
    title_zh_tw: &'static str,
    title_en: &'static str,
    category: AppCategory,
}

const BUILTIN_SYSTEM_TOOLS: &[BuiltinSystemToolSpec] = &[
    BuiltinSystemToolSpec {
        rel_path: r"System32\control.exe",
        title_zh_cn: "控制面板",
        title_zh_tw: "控制台",
        title_en: "Control Panel",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"regedit.exe",
        title_zh_cn: "注册表编辑器",
        title_zh_tw: "登錄編輯程式",
        title_en: "Registry Editor",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\Taskmgr.exe",
        title_zh_cn: "任务管理器",
        title_zh_tw: "工作管理員",
        title_en: "Task Manager",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\resmon.exe",
        title_zh_cn: "资源监视器",
        title_zh_tw: "資源監視器",
        title_en: "Resource Monitor",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\perfmon.exe",
        title_zh_cn: "性能监视器",
        title_zh_tw: "效能監視器",
        title_en: "Performance Monitor",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\msinfo32.exe",
        title_zh_cn: "系统信息",
        title_zh_tw: "系統資訊",
        title_en: "System Information",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\devmgmt.msc",
        title_zh_cn: "设备管理器",
        title_zh_tw: "裝置管理員",
        title_en: "Device Manager",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\diskmgmt.msc",
        title_zh_cn: "磁盘管理",
        title_zh_tw: "磁碟管理",
        title_en: "Disk Management",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\services.msc",
        title_zh_cn: "服务",
        title_zh_tw: "服務",
        title_en: "Services",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\eventvwr.msc",
        title_zh_cn: "事件查看器",
        title_zh_tw: "事件檢視器",
        title_en: "Event Viewer",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\compmgmt.msc",
        title_zh_cn: "计算机管理",
        title_zh_tw: "電腦管理",
        title_en: "Computer Management",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\taskschd.msc",
        title_zh_cn: "任务计划程序",
        title_zh_tw: "工作排程器",
        title_en: "Task Scheduler",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\wf.msc",
        title_zh_cn: "Windows Defender 防火墙",
        title_zh_tw: "Windows Defender 防火牆",
        title_en: "Windows Defender Firewall",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\gpedit.msc",
        title_zh_cn: "本地组策略编辑器",
        title_zh_tw: "本機群組原則編輯器",
        title_en: "Local Group Policy Editor",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\msconfig.exe",
        title_zh_cn: "系统配置",
        title_zh_tw: "系統設定",
        title_en: "System Configuration",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\cleanmgr.exe",
        title_zh_cn: "磁盘清理",
        title_zh_tw: "磁碟清理",
        title_en: "Disk Cleanup",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\dxdiag.exe",
        title_zh_cn: "DirectX 诊断工具",
        title_zh_tw: "DirectX 診斷工具",
        title_en: "DirectX Diagnostic Tool",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\SystemPropertiesAdvanced.exe",
        title_zh_cn: "高级系统设置与环境变量",
        title_zh_tw: "進階系統設定與環境變數",
        title_en: "System Properties & Env Vars",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\mstsc.exe",
        title_zh_cn: "远程桌面连接",
        title_zh_tw: "遠端桌面連線",
        title_en: "Remote Desktop Connection",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\cmd.exe",
        title_zh_cn: "命令提示符",
        title_zh_tw: "命令提示字元",
        title_en: "Command Prompt",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\WindowsPowerShell\v1.0\powershell.exe",
        title_zh_cn: "Windows PowerShell",
        title_zh_tw: "Windows PowerShell",
        title_en: "Windows PowerShell",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\charmap.exe",
        title_zh_cn: "字符映射表",
        title_zh_tw: "字元對應表",
        title_en: "Character Map",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\dfrgui.exe",
        title_zh_cn: "优化驱动器",
        title_zh_tw: "最佳化磁碟機",
        title_en: "Defragment and Optimize Drives",
        category: AppCategory::System,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\notepad.exe",
        title_zh_cn: "记事本",
        title_zh_tw: "記事本",
        title_en: "Notepad",
        category: AppCategory::Utilities,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\mspaint.exe",
        title_zh_cn: "画图",
        title_zh_tw: "小畫家",
        title_en: "Paint",
        category: AppCategory::Utilities,
    },
    BuiltinSystemToolSpec {
        rel_path: r"System32\calc.exe",
        title_zh_cn: "计算器",
        title_zh_tw: "小算盤",
        title_en: "Calculator",
        category: AppCategory::Utilities,
    },
];

fn system_root_dir() -> PathBuf {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("WINDIR"))
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
}

fn localized_tool_title(spec: &BuiltinSystemToolSpec, locale: SystemLocale) -> &'static str {
    match locale {
        SystemLocale::ZhCn => spec.title_zh_cn,
        SystemLocale::ZhTw | SystemLocale::ZhHk => spec.title_zh_tw,
        SystemLocale::EnUs => spec.title_en,
    }
}

/// Returns curated built-in Windows system tools present on disk (`%SystemRoot%`), localized to
/// `locale`, ready to merge into Launchpad / Start Menu catalogs without duplicating shortcuts.
pub fn builtin_system_tool_entries(locale: SystemLocale) -> Vec<SpotlightEntry> {
    let root = system_root_dir();
    let mut out = Vec::with_capacity(BUILTIN_SYSTEM_TOOLS.len());
    for spec in BUILTIN_SYSTEM_TOOLS {
        let full_path = root.join(spec.rel_path);
        if !full_path.is_file() {
            continue;
        }
        let title = localized_tool_title(spec, locale);
        let subtitle = full_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_owned();
        let id = format!("app:{}", normalize_path_key(&full_path));
        out.push(SpotlightEntry {
            id,
            title: title.to_owned(),
            subtitle,
            kind: SpotlightItemKind::Application,
            category: spec.category,
            launch_path: Some(full_path.clone()),
            hwnd: None,
            command_id: None,
            icon_path: Some(full_path),
            aumid: None,
        });
    }
    out
}

/// Supplements `entries` with any built-in Windows system tools not already represented by
/// normalized path stem or localized title.
pub fn merge_builtin_system_tools(
    entries: &mut Vec<SpotlightEntry>,
    locale: SystemLocale,
) {
    let mut seen_stems: HashSet<String> = HashSet::with_capacity(entries.len() * 2);
    let mut seen_titles: HashSet<String> = HashSet::with_capacity(entries.len() * 2);
    for e in entries.iter() {
        seen_titles.insert(e.title.trim().to_lowercase());
        if let Some(p) = e.launch_path.as_deref()
            && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
        {
            seen_stems.insert(stem.to_ascii_lowercase());
        }
        if let Some(p) = e.icon_path.as_deref()
            && let Some(stem) = p.file_stem().and_then(|s| s.to_str())
        {
            seen_stems.insert(stem.to_ascii_lowercase());
        }
        if let Some(ref aumid) = e.aumid {
            let low = aumid.to_ascii_lowercase();
            if low.contains("windowscalculator") {
                seen_stems.insert("calc".to_owned());
            } else if low.contains("windowsnotepad") {
                seen_stems.insert("notepad".to_owned());
            } else if low.contains("paint") {
                seen_stems.insert("mspaint".to_owned());
            }
        }
    }

    for tool in builtin_system_tool_entries(locale) {
        let title_key = tool.title.trim().to_lowercase();
        let stem_key = tool
            .launch_path
            .as_deref()
            .and_then(|p| p.file_stem())
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if seen_titles.contains(&title_key) || (!stem_key.is_empty() && seen_stems.contains(&stem_key)) {
            continue;
        }
        seen_titles.insert(title_key);
        if !stem_key.is_empty() {
            seen_stems.insert(stem_key);
        }
        entries.push(tool);
    }
}

fn read_reg_string(key: &Key, value_name: &str) -> Option<String> {
    let raw = key.get_string(value_name).ok()?;
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

fn extract_exe_from_reg_value(raw: &str) -> Option<PathBuf> {
    let expanded = expand_env_strings(raw);
    let trimmed = expanded.trim();
    if trimmed.is_empty() {
        return None;
    }
    let candidate = if let Some(rest) = trimmed.strip_prefix('"') {
        rest.split('"').next().unwrap_or("")
    } else {
        // Strip trailing `,0` icon index from `DisplayIcon` values.
        let before_comma = trimmed.split(',').next().unwrap_or(trimmed).trim();
        if let Some(idx) = before_comma.to_ascii_lowercase().find(".exe") {
            &before_comma[..idx + 4]
        } else {
            before_comma
        }
    };
    let clean = candidate.trim().trim_matches('"');
    if clean.is_empty() || !clean.to_ascii_lowercase().ends_with(".exe") {
        return None;
    }
    let path = PathBuf::from(clean);
    path.is_file().then_some(path)
}

fn is_system_dir_exe(path: &Path) -> bool {
    let low = path.to_string_lossy().to_ascii_lowercase();
    low.contains(r"\windows\system32\")
        || low.contains(r"\windows\syswow64\")
        || low.contains(r"\windows\winsxs\")
        || low.contains(r"\windows\installer\")
        || low.contains(r"\package cache\")
}

fn is_generic_install_root(dir: &Path) -> bool {
    let norm = normalize_path_key(dir);
    let trimmed = norm.trim_end_matches('\\');
    if trimmed.len() <= 3 {
        return true;
    }
    let Some(leaf) = dir.file_name().and_then(|n| n.to_str()) else {
        return true;
    };
    let leaf_low = leaf.to_ascii_lowercase();
    matches!(
        leaf_low.as_str(),
        "program files"
            | "program files (x86)"
            | "common files"
            | "windows"
            | "system32"
            | "syswow64"
            | "appdata"
            | "local"
            | "roaming"
            | "programs"
            | "users"
            | "desktop"
    )
}

fn find_primary_gui_exe_in_install_dir(
    dir: &Path,
    display_name: &str,
    max_depth: usize,
    is_gui_exe: &impl Fn(&Path) -> bool,
    is_helper_name: &impl Fn(&str) -> bool,
) -> Option<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return None;
    };
    let dir_low = dir
        .file_name()
        .and_then(|n| n.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let name_tokens: Vec<String> = display_name
        .split(|c: char| !c.is_alphanumeric())
        .map(|t| t.trim().to_ascii_lowercase())
        .filter(|t| t.len() >= 2)
        .collect();

    let mut subdirs = Vec::new();
    let mut best: Option<(u8, PathBuf)> = None;
    for entry in entries.flatten() {
        let cp = entry.path();
        if cp.is_dir() {
            if max_depth > 0 {
                subdirs.push(cp);
            }
            continue;
        }
        if !cp.is_file() {
            continue;
        }
        let Some(fname) = cp.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let fname_low = fname.to_ascii_lowercase();
        if !fname_low.ends_with(".exe") || is_helper_name(&fname_low) || is_system_dir_exe(&cp) {
            continue;
        }
        if !is_gui_exe(&cp) {
            continue;
        }
        let stem_low = cp
            .file_stem()
            .and_then(|s| s.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let score = if !dir_low.is_empty() && stem_low == dir_low {
            3
        } else if name_tokens.contains(&stem_low) {
            2
        } else if name_tokens.iter().any(|tok| stem_low.contains(tok)) {
            1
        } else {
            0
        };
        if score == 3 {
            return Some(cp);
        }
        if best.as_ref().is_none_or(|(best_score, _)| score > *best_score) {
            best = Some((score, cp));
        }
    }
    if let Some((_, path)) = best {
        return Some(path);
    }
    for sub in subdirs {
        let sub_low = sub
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if matches!(
            sub_low.as_str(),
            "locales" | "resources" | "cache" | "logs" | "crashpad" | "temp" | "tmp" | "docs"
        ) {
            continue;
        }
        if let Some(found) = find_primary_gui_exe_in_install_dir(
            &sub,
            display_name,
            max_depth - 1,
            is_gui_exe,
            is_helper_name,
        ) {
            return Some(found);
        }
    }
    None
}

fn is_uninstall_update_release(key: &Key) -> bool {
    let Some(rel) = read_reg_string(key, "ReleaseType") else {
        return false;
    };
    let low = rel.to_ascii_lowercase();
    low.contains("update") || low.contains("hotfix") || low.contains("service pack")
}

/// Scans `App Paths` and `Uninstall` registry keys for installed Windows GUI apps that did not
/// create a Start Menu or Desktop shortcut, strictly filtered to verified PE-GUI `.exe` targets
/// and deduplicated against `existing_keys` / `existing_titles`.
pub(super) fn collect_registry_gui_apps(
    existing_keys: &HashSet<String>,
    existing_titles: &HashSet<String>,
    is_gui_exe: impl Fn(&Path) -> bool,
    is_helper_name: impl Fn(&str) -> bool,
) -> Vec<SpotlightEntry> {
    let mut found: Vec<SpotlightEntry> = Vec::new();
    let mut local_keys: HashSet<String> = existing_keys.clone();
    let mut local_titles: HashSet<String> = existing_titles.clone();

    let mut try_push = |display_title: String, exe_path: PathBuf| {
        if is_system_dir_exe(&exe_path) {
            return;
        }
        let fname_low = exe_path
            .file_name()
            .and_then(|n| n.to_str())
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        if is_helper_name(&fname_low) {
            return;
        }
        let title = display_title.trim().to_owned();
        if title.is_empty() {
            return;
        }
        let title_low = title.to_lowercase();
        if local_titles.contains(&title_low)
            || is_blacklisted_title_or_target(&title, Some(&exe_path), "")
            || is_launchpad_noise_app(&title, Some(&exe_path), None)
        {
            return;
        }
        let target_key = format!("target:{}|", canonical_target_key(&exe_path));
        if local_keys.contains(&target_key) || !is_gui_exe(&exe_path) {
            return;
        }
        local_keys.insert(target_key);
        local_titles.insert(title_low);
        let category = classify_app_category(Some(&exe_path), &title, Some(&exe_path));
        let subtitle = exe_path
            .parent()
            .and_then(|p| p.file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_owned();
        found.push(SpotlightEntry {
            id: format!("app:{}", normalize_path_key(&exe_path)),
            title,
            subtitle,
            kind: SpotlightItemKind::Application,
            category,
            launch_path: Some(exe_path.clone()),
            hwnd: None,
            command_id: None,
            icon_path: Some(exe_path),
            aumid: None,
        });
    };

    // 1. Uninstall keys (have accurate `DisplayName` + `DisplayIcon` exe path or `InstallLocation`).
    let uninstall_roots: [(&Key, &str); 3] = [
        (CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall"),
        (LOCAL_MACHINE, r"SOFTWARE\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall"),
    ];
    for (hive, subkey) in uninstall_roots {
        enumerate_uninstall_root(hive, subkey, &is_gui_exe, &is_helper_name, &mut try_push);
    }

    // 2. App Paths keys (registered executable aliases without Start Menu shortcuts).
    let app_path_roots: [(&Key, &str); 2] = [
        (CURRENT_USER, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
        (LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths"),
    ];
    for (hive, subkey) in app_path_roots {
        enumerate_app_paths_root(hive, subkey, &mut try_push);
    }

    found
}

fn enumerate_uninstall_root(
    hive: &Key,
    subkey: &str,
    is_gui_exe: &impl Fn(&Path) -> bool,
    is_helper_name: &impl Fn(&str) -> bool,
    on_app: &mut impl FnMut(String, PathBuf),
) {
    let Ok(root_key) = hive.open(subkey) else {
        return;
    };
    let Ok(names) = root_key.keys() else {
        return;
    };
    for child_name in names.take(1024) {
        let Ok(child_key) = root_key.open(&child_name) else {
            continue;
        };
        let is_sys_component = child_key.get_u32("SystemComponent").ok() == Some(1);
        let is_parent = read_reg_string(&child_key, "ParentKeyName").is_some();
        if is_sys_component || is_parent || is_uninstall_update_release(&child_key) {
            continue;
        }
        let Some(display_name) = read_reg_string(&child_key, "DisplayName") else {
            continue;
        };
        let icon_exe = read_reg_string(&child_key, "DisplayIcon")
            .and_then(|raw| extract_exe_from_reg_value(&raw))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| !is_helper_name(&n.to_ascii_lowercase()))
            });
        let exe_path = icon_exe.or_else(|| {
            let loc_raw = read_reg_string(&child_key, "InstallLocation")?;
            let expanded = expand_env_strings(&loc_raw);
            let dir = PathBuf::from(expanded.trim().trim_matches('"'));
            if !dir.is_dir() || is_generic_install_root(&dir) {
                return None;
            }
            find_primary_gui_exe_in_install_dir(&dir, &display_name, 1, is_gui_exe, is_helper_name)
        });
        if let Some(exe_path) = exe_path {
            on_app(display_name, exe_path);
        }
    }
}

fn enumerate_app_paths_root(
    hive: &Key,
    subkey: &str,
    on_app: &mut impl FnMut(String, PathBuf),
) {
    let Ok(root_key) = hive.open(subkey) else {
        return;
    };
    let Ok(names) = root_key.keys() else {
        return;
    };
    let mut seen_stems: HashMap<String, ()> = HashMap::new();
    for child_name in names.take(512) {
        let Ok(child_key) = root_key.open(&child_name) else {
            continue;
        };
        if let Some(default_val) = read_reg_string(&child_key, "")
            && let Some(exe_path) = extract_exe_from_reg_value(&default_val)
            && let Some(stem) = exe_path.file_stem().and_then(|s| s.to_str())
        {
            let stem_low = stem.to_ascii_lowercase();
            if seen_stems.insert(stem_low, ()).is_none() {
                on_app(stem.to_owned(), exe_path);
            }
        }
    }
}
