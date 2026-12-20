//! Compile-time catalog of Windows 11 Settings (`ms-settings:`) & Control Panel deep-links plus
//! direct Run-command / path recognizer for Nano Start Menu local search.
//!
//! Zero heap allocations at startup, zero disk I/O, and sub-millisecond fuzzy + Pinyin matching.

use std::path::PathBuf;

use crate::icons::expand_env_strings;
use crate::window_tracker::SystemLocale;

use super::categories::{AppCategory, SpotlightEntry, SpotlightItemKind};
use super::fuzzy::fuzzy_score;

/// Prefix for `SpotlightEntry::command_id` values opening a Windows Settings URI or Control Panel item.
pub const CMD_WIN_SETTING_PREFIX: &str = "winsetting:";
/// Prefix for `SpotlightEntry::command_id` values executing a direct Win+R style command/path.
pub const CMD_WIN_RUN_PREFIX: &str = "winrun:";

struct WinSettingSpec {
    id: &'static str,
    target: &'static str,
    title_zh_cn: &'static str,
    title_zh_tw: &'static str,
    title_en: &'static str,
    group_zh_cn: &'static str,
    group_zh_tw: &'static str,
    group_en: &'static str,
    aliases: &'static [&'static str],
}

macro_rules! setting {
    ($id:expr, $target:expr, $zh:expr, $tw:expr, $en:expr, $gzh:expr, $gtw:expr, $gen:expr, [$($a:expr),* $(,)?]) => {
        WinSettingSpec {
            id: $id,
            target: $target,
            title_zh_cn: $zh,
            title_zh_tw: $tw,
            title_en: $en,
            group_zh_cn: $gzh,
            group_zh_tw: $gtw,
            group_en: $gen,
            aliases: &[$($a),*],
        }
    };
}

const WIN_SETTINGS_CATALOG: &[WinSettingSpec] = &[
    // --- System ---
    setting!("display", "ms-settings:display", "显示设置", "顯示設定", "Display Settings", "系统设置", "系統設定", "System Settings", ["显示器", "分辨率", "缩放", "刷新率", "多显示器", "亮度", "hdr", "resolution", "scale", "refresh rate", "monitor", "screen", "xianshi", "fenbianlv"]),
    setting!("nightlight", "ms-settings:nightlight", "夜间模式", "夜間光線", "Night Light", "系统设置", "系統設定", "System Settings", ["护眼", "蓝光", "夜览", "night light", "blue light", "yejian"]),
    setting!("sound", "ms-settings:sound", "声音设置", "音效設定", "Sound Settings", "系统设置", "系統設定", "System Settings", ["音频", "音量", "扬声器", "麦克风", "耳机", "输出设备", "audio", "volume", "speaker", "microphone", "shengyin"]),
    setting!("volume_mixer", "ms-settings:apps-volume", "音量合成器", "音量混音程式", "Volume Mixer", "系统设置", "系統設定", "System Settings", ["应用音量", "混音器", "mixer", "app volume"]),
    setting!("notifications", "ms-settings:notifications", "通知与操作", "通知與動作", "Notifications", "系统设置", "系統設定", "System Settings", ["通知", "免打扰", "横幅", "toast", "dnd", "tongzhi"]),
    setting!("focus", "ms-settings:quiethours", "专注助手 / 勿扰模式", "專注輔助", "Focus / Do Not Disturb", "系统设置", "系統設定", "System Settings", ["专注", "勿扰", "免打扰", "focus assist", "do not disturb", "zhuanzhu"]),
    setting!("power", "ms-settings:powersleep", "电源和电池", "電源與電池", "Power & Battery", "系统设置", "系統設定", "System Settings", ["睡眠", "息屏", "电池", "电源模式", "高性能", "节能", "sleep", "battery", "power", "dianyuan"]),
    setting!("battery_saver", "ms-settings:batterysaver", "节电模式", "省電模式", "Battery Saver", "系统设置", "系統設定", "System Settings", ["省电", "续航", "battery saver", "jiedian"]),
    setting!("storage", "ms-settings:storagesense", "存储空间与清理", "儲存空間", "Storage & Cleanup", "系统设置", "系統設定", "System Settings", ["存储感知", "磁盘空间", "清理垃圾", "临时文件", "disk space", "cleanup", "cunchu"]),
    setting!("multitasking", "ms-settings:multitasking", "多任务处理与贴靠窗口", "多工處理", "Multitasking & Snap", "系统设置", "系統設定", "System Settings", ["分屏", "贴靠", "虚拟桌面", "snap", "alt tab"]),
    setting!("clipboard", "ms-settings:clipboard", "剪贴板历史记录", "剪貼簿", "Clipboard Settings", "系统设置", "系統設定", "System Settings", ["剪贴板", "历史", "clipboard", "jiantieban"]),
    setting!("remote_desktop", "ms-settings:remotedesktop", "远程桌面设置", "遠端桌面", "Remote Desktop Settings", "系统设置", "系統設定", "System Settings", ["远程", "rdp", "remote desktop", "yuancheng"]),
    setting!("about", "ms-settings:about", "关于此电脑 / 设备规格", "關於此電腦", "About Your PC", "系统设置", "系統設定", "System Settings", ["系统版本", "电脑配置", "重命名电脑", "specs", "version", "winver", "guanyu"]),
    setting!("activation", "ms-settings:activation", "Windows 激活", "Windows 啟用", "Activation", "系统设置", "系統設定", "System Settings", ["激活", "密钥", "许可证", "license", "product key", "jihuo"]),
    setting!("recovery", "ms-settings:recovery", "恢复与重置此电脑", "復原", "Recovery & Reset PC", "系统设置", "系統設定", "System Settings", ["重置", "高级启动", "安全模式", "reset", "safe mode", "huifu"]),
    setting!("env_vars", "SystemPropertiesAdvanced.exe", "编辑系统环境变量", "編輯系統環境變數", "Environment Variables", "系统高级设置", "系統進階設定", "Advanced System", ["环境变量", "path", "env", "huanjingbianliang", "高级系统设置"]),
    // --- Bluetooth & Devices ---
    setting!("bluetooth", "ms-settings:bluetooth", "蓝牙和其他设备", "藍牙與裝置", "Bluetooth & Devices", "设备设置", "裝置設定", "Devices", ["蓝牙", "配对", "耳机", "手柄", "bluetooth", "devices", "lanya"]),
    setting!("printers", "ms-settings:printers", "打印机和扫描仪", "印表機與掃描器", "Printers & Scanners", "设备设置", "裝置設定", "Devices", ["打印", "扫描", "printer", "scanner", "dayinji"]),
    setting!("mouse", "ms-settings:mousetouchpad", "鼠标设置", "滑鼠設定", "Mouse Settings", "设备设置", "裝置設定", "Devices", ["鼠标速度", "指针", "滚轮", "mouse", "pointer", "shubiao"]),
    setting!("touchpad", "ms-settings:devices-touchpad", "触控板设置", "觸控板", "Touchpad Settings", "设备设置", "裝置設定", "Devices", ["触摸板", "手势", "touchpad", "chukongban"]),
    setting!("usb", "ms-settings:usb", "USB 设备设置", "USB 設定", "USB Settings", "设备设置", "裝置設定", "Devices", ["usb", "u盘", "外接设备"]),
    setting!("camera", "ms-settings:camera", "摄像头设置", "相機設定", "Cameras", "设备设置", "裝置設定", "Devices", ["相机", "摄像头", "webcam", "camera", "shexiangtou"]),
    // --- Network & Internet ---
    setting!("network", "ms-settings:network-status", "网络和 Internet", "網路與網際網路", "Network & Internet", "网络设置", "網路設定", "Network", ["网络", "连网", "网卡", "ip", "network", "internet", "wangluo"]),
    setting!("wifi", "ms-settings:network-wifi", "WLAN / Wi-Fi 设置", "Wi-Fi 設定", "Wi-Fi Settings", "网络设置", "網路設定", "Network", ["无线网络", "wifi", "wlan", "热点", "wuxian"]),
    setting!("ethernet", "ms-settings:network-ethernet", "以太网 / 有线网络", "乙太網路", "Ethernet", "网络设置", "網路設定", "Network", ["有线", "网线", "dns", "ip地址", "ethernet", "yitaiwang"]),
    setting!("vpn", "ms-settings:network-vpn", "VPN 设置", "VPN 設定", "VPN Settings", "网络设置", "網路設定", "Network", ["vpn", "虚拟专用网"]),
    setting!("proxy", "ms-settings:network-proxy", "代理服务器设置", "Proxy 伺服器", "Proxy Settings", "网络设置", "網路設定", "Network", ["代理", "http代理", "clash", "proxy", "daili"]),
    setting!("hotspot", "ms-settings:network-mobilehotspot", "移动热点", "行動熱點", "Mobile Hotspot", "网络设置", "網路設定", "Network", ["热点", "共享网络", "hotspot", "redian"]),
    setting!("airplane", "ms-settings:network-airplanemode", "飞行模式", "飛航模式", "Airplane Mode", "网络设置", "網路設定", "Network", ["飞行", "airplane", "feixing"]),
    setting!("ncpa", "ncpa.cpl", "网络连接 (适配器选项)", "網路連線 (介面卡)", "Network Connections (ncpa.cpl)", "控制面板", "控制台", "Control Panel", ["适配器", "网卡", "ncpa", "ipv4", "dns", "adapters"]),
    // --- Personalization ---
    setting!("wallpaper", "ms-settings:personalization-background", "壁纸与背景", "背景", "Background & Wallpaper", "个性化", "個人化", "Personalization", ["壁纸", "桌面背景", "wallpaper", "background", "bizhi"]),
    setting!("colors", "ms-settings:colors", "颜色与深色模式", "色彩與深色模式", "Colors & Dark Mode", "个性化", "個人化", "Personalization", ["主题色", "深色", "浅色", "透明效果", "暗黑", "dark mode", "theme color", "yanse"]),
    setting!("themes", "ms-settings:themes", "主题设置", "佈景主題", "Themes", "个性化", "個人化", "Personalization", ["主题", "光标", "桌面图标", "themes", "zhuti"]),
    setting!("lockscreen", "ms-settings:lockscreen", "锁屏界面", "鎖定畫面", "Lock Screen", "个性化", "個人化", "Personalization", ["锁屏", "屏保", "lock screen", "suoping"]),
    setting!("fonts", "ms-settings:fonts", "字体管理", "字型", "Fonts", "个性化", "個人化", "Personalization", ["字体", "安装字体", "fonts", "ziti"]),
    setting!("taskbar", "ms-settings:taskbar", "Windows 任务栏设置", "工作列設定", "Taskbar Settings", "个性化", "個人化", "Personalization", ["任务栏", "托盘", "taskbar", "renwulan"]),
    // --- Apps ---
    setting!("installed_apps", "ms-settings:appsfeatures", "已安装的应用 / 卸载程序", "已安裝的應用程式", "Installed Apps", "应用设置", "應用程式", "Apps", ["卸载", "应用列表", "软件", "apps", "uninstall", "xiezai"]),
    setting!("default_apps", "ms-settings:defaultapps", "默认应用与文件关联", "預設應用程式", "Default Apps", "应用设置", "應用程式", "Apps", ["默认浏览器", "打开方式", "文件关联", "default apps", "morenyingyong"]),
    setting!("startup_apps", "ms-settings:startupapps", "启动应用 / 开机自启", "啟動應用程式", "Startup Apps", "应用设置", "應用程式", "Apps", ["开机启动", "自启动", "启动项", "startup", "kaiji"]),
    setting!("optional_features", "ms-settings:optionalfeatures", "可选功能", "選用功能", "Optional Features", "应用设置", "應用程式", "Apps", ["可选功能", "wsl", "ssh", "features"]),
    // --- Accounts ---
    setting!("yourinfo", "ms-settings:yourinfo", "账户信息与头像", "您的資訊", "Your Account Info", "账户设置", "帳戶", "Accounts", ["账户", "用户", "头像", "微软账户", "account", "profile", "zhanghu"]),
    setting!("signin", "ms-settings:signinoptions", "登录选项 (PIN / 密码 / Hello)", "登入選項", "Sign-in Options", "账户设置", "帳戶", "Accounts", ["密码", "pin", "指纹", "人脸", "windows hello", "password", "mima"]),
    // --- Time & Language ---
    setting!("datetime", "ms-settings:dateandtime", "日期和时间 / 时区", "日期與時間", "Date & Time", "时间和语言", "時間與語言", "Time & Language", ["时间", "时区", "同步时间", "时钟", "date", "time", "timezone", "shijian"]),
    setting!("language", "ms-settings:regionlanguage", "语言和区域", "語言與地區", "Language & Region", "时间和语言", "時間與語言", "Time & Language", ["语言", "输入法", "地区", "中文", "英文", "language", "region", "ime", "yuyan", "shurufa"]),
    setting!("typing", "ms-settings:typing", "输入与键盘高级设置", "輸入", "Typing & Keyboard", "时间和语言", "時間與語言", "Time & Language", ["键盘", "拼写", "输入法切换", "typing", "keyboard", "jianpan"]),
    // --- Gaming ---
    setting!("gamemode", "ms-settings:gaming-gamemode", "游戏模式", "遊戲模式", "Game Mode", "游戏设置", "遊戲", "Gaming", ["游戏模式", "game mode", "youxi"]),
    setting!("gamebar", "ms-settings:gaming-gamebar", "Xbox Game Bar", "Xbox Game Bar", "Xbox Game Bar", "游戏设置", "遊戲", "Gaming", ["录屏", "xbox", "game bar"]),
    // --- Accessibility ---
    setting!("visual_effects", "ms-settings:easeofaccess-visualeffects", "视觉效果 / 透明与动画", "視覺效果", "Visual Effects", "辅助功能", "協助工具", "Accessibility", ["透明", "动画", "减少动态效果", "transparency", "animation"]),
    setting!("high_contrast", "ms-settings:easeofaccess-highcontrast", "对比度主题", "對比佈景主題", "Contrast Themes", "辅助功能", "協助工具", "Accessibility", ["高对比度", "contrast"]),
    // --- Privacy & Security + Update ---
    setting!("windows_update", "ms-settings:windowsupdate", "Windows 更新", "Windows Update", "Windows Update", "安全与更新", "安全性與更新", "Update & Security", ["更新", "系统更新", "检查更新", "补丁", "update", "gengxin"]),
    setting!("update_history", "ms-settings:windowsupdate-history", "Windows 更新历史记录", "更新歷程記錄", "Update History", "安全与更新", "安全性與更新", "Update & Security", ["更新记录", "卸载更新", "history"]),
    setting!("defender", "ms-settings:windowsdefender", "Windows 安全中心 / 杀毒", "Windows 安全性", "Windows Security", "隐私和安全性", "隱私權與安全性", "Privacy & Security", ["安全中心", "病毒", "杀毒", "defender", "security", "antivirus", "anquan"]),
    setting!("developers", "ms-settings:developers", "开发者选项", "開發人員專用", "For Developers", "隐私和安全性", "隱私權與安全性", "Privacy & Security", ["开发者模式", "符号链接", "sudo", "developer mode", "kaifazhe"]),
    setting!("bitlocker", "ms-settings:deviceencryption", "设备加密 / BitLocker", "裝置加密 / BitLocker", "Device Encryption / BitLocker", "隐私和安全性", "隱私權與安全性", "Privacy & Security", ["加密", "bitlocker", "encryption", "jiami"]),
    setting!("privacy_mic", "ms-settings:privacy-microphone", "麦克风隐私权限", "麥克風隱私權", "Microphone Privacy", "隐私和安全性", "隱私權與安全性", "Privacy & Security", ["麦克风权限", "录音", "microphone"]),
    setting!("privacy_cam", "ms-settings:privacy-webcam", "摄像头隐私权限", "相機隱私權", "Camera Privacy", "隐私和安全性", "隱私權與安全性", "Privacy & Security", ["摄像头权限", "相机权限", "camera privacy"]),
    // --- Control Panel & Classic Admin ---
    setting!("cpl_programs", "appwiz.cpl", "程序和功能 (经典卸载)", "程式與功能", "Programs and Features (appwiz.cpl)", "控制面板", "控制台", "Control Panel", ["卸载程序", "appwiz", "控制面板卸载", "programs"]),
    setting!("cpl_sound", "mmsys.cpl", "声音控制面板 (经典)", "音效控制台", "Sound Control Panel (mmsys.cpl)", "控制面板", "控制台", "Control Panel", ["mmsys", "播放设备", "录制设备"]),
    setting!("cpl_power", "powercfg.cpl", "电源选项 (电源计划)", "電源選項", "Power Options (powercfg.cpl)", "控制面板", "控制台", "Control Panel", ["电源计划", "合盖", "卓越性能", "powercfg"]),
    setting!("cpl_internet", "inetcpl.cpl", "Internet 选项", "網際網路選項", "Internet Options (inetcpl.cpl)", "控制面板", "控制台", "Control Panel", ["internet选项", "证书", "inetcpl", "ie代理"]),
    setting!("cpl_sysdm", "sysdm.cpl", "系统属性 (虚拟内存 / 远程)", "系統內容", "System Properties (sysdm.cpl)", "控制面板", "控制台", "Control Panel", ["虚拟内存", "计算机名", "sysdm", "system properties"]),
    setting!("cpl_cred", "control.exe /name Microsoft.CredentialManager", "凭据管理器", "認證管理員", "Credential Manager", "控制面板", "控制台", "Control Panel", ["凭据", "保存的密码", "git凭据", "credential", "pingju"]),
    setting!("cpl_firewall", "wf.msc", "高级安全 Windows 防火墙", "進階安全性 Windows 防火牆", "Windows Firewall Advanced (wf.msc)", "系统管理", "系統管理", "Admin Tools", ["防火墙", "入站规则", "端口", "firewall", "wf.msc", "fanghuoqiang"]),
    setting!("cpl_devmgmt", "devmgmt.msc", "设备管理器", "裝置管理員", "Device Manager (devmgmt.msc)", "系统管理", "系統管理", "Admin Tools", ["设备管理器", "驱动", "devmgmt", "device manager", "shebei"]),
    setting!("cpl_diskmgmt", "diskmgmt.msc", "磁盘管理", "磁碟管理", "Disk Management (diskmgmt.msc)", "系统管理", "系統管理", "Admin Tools", ["磁盘管理", "分区", "盘符", "diskmgmt", "disk management", "cipan"]),
    setting!("cpl_services", "services.msc", "Windows 服务管理", "Windows 服務", "Services (services.msc)", "系统管理", "系統管理", "Admin Tools", ["服务", "后台服务", "services.msc", "fuwu"]),
    setting!("cpl_taskschd", "taskschd.msc", "任务计划程序", "工作排程器", "Task Scheduler (taskschd.msc)", "系统管理", "系統管理", "Admin Tools", ["计划任务", "定时任务", "taskschd", "scheduler"]),
    setting!("cpl_eventvwr", "eventvwr.msc", "事件查看器", "事件檢視器", "Event Viewer (eventvwr.msc)", "系统管理", "系統管理", "Admin Tools", ["日志", "事件日志", "蓝屏日志", "eventvwr", "event viewer"]),
    setting!("cpl_regedit", "regedit.exe", "注册表编辑器", "登錄編輯程式", "Registry Editor (regedit)", "系统管理", "系統管理", "Admin Tools", ["注册表", "regedit", "registry", "zhucebiao"]),
    setting!("cpl_gpedit", "gpedit.msc", "本地组策略编辑器", "本機群組原則編輯器", "Group Policy Editor (gpedit.msc)", "系统管理", "系統管理", "Admin Tools", ["组策略", "gpedit", "group policy", "zucelue"]),
    setting!("cpl_control", "control.exe", "控制面板", "控制台", "Control Panel", "控制面板", "控制台", "Control Panel", ["控制面板", "control", "control panel", "kongzhimianban"]),
];

fn spec_title_and_group(spec: &WinSettingSpec, locale: SystemLocale) -> (&'static str, &'static str) {
    match locale {
        SystemLocale::ZhCn => (spec.title_zh_cn, spec.group_zh_cn),
        SystemLocale::ZhTw | SystemLocale::ZhHk => (spec.title_zh_tw, spec.group_zh_tw),
        SystemLocale::EnUs => (spec.title_en, spec.group_en),
    }
}

/// Fuzzy-searches the compile-time Windows Settings & Control Panel catalog for `query`,
/// returning up to `limit` ranked [`SpotlightEntry`] items (`command_id = "winsetting:<target>"`).
pub fn search_windows_settings(
    query: &str,
    locale: SystemLocale,
    limit: usize,
) -> Vec<SpotlightEntry> {
    let trimmed = query.trim();
    if trimmed.is_empty() || limit == 0 {
        return Vec::new();
    }
    let mut scored: Vec<(i32, &WinSettingSpec)> = Vec::new();
    for spec in WIN_SETTINGS_CATALOG {
        let (title, group) = spec_title_and_group(spec, locale);
        let mut best = fuzzy_score(trimmed, title).unwrap_or(0);
        best = best.max(fuzzy_score(trimmed, spec.title_en).unwrap_or(0));
        best = best.max(fuzzy_score(trimmed, spec.title_zh_cn).unwrap_or(0));
        best = best.max(fuzzy_score(trimmed, group).unwrap_or(0) / 2);
        best = best.max(fuzzy_score(trimmed, spec.target).unwrap_or(0));
        for &alias in spec.aliases {
            best = best.max(fuzzy_score(trimmed, alias).unwrap_or(0));
        }
        if best >= 28 {
            scored.push((best, spec));
        }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.id.cmp(b.1.id)));
    scored
        .into_iter()
        .take(limit)
        .map(|(_, spec)| {
            let (title, group) = spec_title_and_group(spec, locale);
            SpotlightEntry {
                id: format!("winsetting:{}", spec.id),
                title: title.to_owned(),
                subtitle: group.to_owned(),
                kind: SpotlightItemKind::Command,
                category: AppCategory::System,
                launch_path: None,
                hwnd: None,
                command_id: Some(format!("{CMD_WIN_SETTING_PREFIX}{}", spec.target)),
                icon_path: None,
                aumid: None,
            }
        })
        .collect()
}

const KNOWN_DIRECT_RUN_COMMANDS: &[&str] = &[
    "cmd",
    "powershell",
    "pwsh",
    "wt",
    "regedit",
    "msconfig",
    "dxdiag",
    "resmon",
    "perfmon",
    "msinfo32",
    "mstsc",
    "cleanmgr",
    "control",
    "explorer",
    "notepad",
    "mspaint",
    "calc",
    "taskmgr",
    "winver",
    "charmap",
    "magnify",
    "osk",
    "snippingtool",
    "dfrgui",
    "mdsched",
    "mrt",
    "OptionalFeatures",
];

fn looks_like_windows_path(raw: &str) -> bool {
    let bytes = raw.as_bytes();
    (bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':')
        || raw.starts_with(r"\\")
        || (raw.starts_with('%') && raw[1..].contains('%'))
}

/// Recognizes direct Win+R style run commands (`cmd`, `services.msc`, `ms-settings:...`, `*.cpl`,
/// `*.exe`) and direct filesystem/environment paths (`C:\Users`, `%appdata%`), returning an
/// immediate actionable entry with zero network calls.
pub fn parse_direct_run_target(query: &str, locale: SystemLocale) -> Option<SpotlightEntry> {
    let trimmed = query.trim();
    if trimmed.is_empty() || trimmed.len() > 260 {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();

    // 1. Direct `ms-settings:` or `shell:` URI
    if lower.starts_with("ms-settings:") || lower.starts_with("shell:") {
        let subtitle = match locale {
            SystemLocale::ZhCn => "直接打开系统页面",
            SystemLocale::ZhTw | SystemLocale::ZhHk => "直接開啟系統頁面",
            SystemLocale::EnUs => "Open Windows URI",
        };
        return Some(SpotlightEntry {
            id: format!("winrun:{lower}"),
            title: trimmed.to_owned(),
            subtitle: subtitle.to_owned(),
            kind: SpotlightItemKind::Command,
            category: AppCategory::System,
            launch_path: None,
            hwnd: None,
            command_id: Some(format!("{CMD_WIN_SETTING_PREFIX}{trimmed}")),
            icon_path: None,
            aumid: None,
        });
    }

    // 2. Direct filesystem / environment-expanded path (`C:\...`, `\\...`, `%appdata%`)
    if looks_like_windows_path(trimmed) {
        let expanded = expand_env_strings(trimmed);
        let p = PathBuf::from(expanded.trim().trim_matches('"'));
        if p.exists() {
            let is_dir = p.is_dir();
            let subtitle = match (is_dir, locale) {
                (true, SystemLocale::ZhCn) => "打开文件夹",
                (true, SystemLocale::ZhTw | SystemLocale::ZhHk) => "開啟資料夾",
                (true, SystemLocale::EnUs) => "Open Folder",
                (false, SystemLocale::ZhCn) => "打开文件",
                (false, SystemLocale::ZhTw | SystemLocale::ZhHk) => "開啟檔案",
                (false, SystemLocale::EnUs) => "Open File",
            };
            return Some(SpotlightEntry {
                id: format!("winpath:{}", p.display()),
                title: p.display().to_string(),
                subtitle: subtitle.to_owned(),
                kind: if is_dir {
                    SpotlightItemKind::Folder
                } else {
                    SpotlightItemKind::File
                },
                category: AppCategory::Utilities,
                launch_path: Some(p.clone()),
                hwnd: None,
                command_id: None,
                icon_path: Some(p),
                aumid: None,
            });
        }
    }

    // 3. Direct classic Run command (exact command token or `.msc`/`.cpl`/`.exe` verb)
    let first_token = trimmed.split_whitespace().next().unwrap_or("");
    let first_low = first_token.to_ascii_lowercase();
    let is_known_cmd = KNOWN_DIRECT_RUN_COMMANDS
        .iter()
        .any(|c| c.eq_ignore_ascii_case(first_token));
    let is_tool_ext = first_low.ends_with(".msc")
        || first_low.ends_with(".cpl")
        || (first_low.ends_with(".exe") && first_low.len() > 4);
    if is_known_cmd || is_tool_ext {
        let subtitle = match locale {
            SystemLocale::ZhCn => "运行命令",
            SystemLocale::ZhTw | SystemLocale::ZhHk => "執行命令",
            SystemLocale::EnUs => "Run Command",
        };
        return Some(SpotlightEntry {
            id: format!("winrun:{lower}"),
            title: trimmed.to_owned(),
            subtitle: subtitle.to_owned(),
            kind: SpotlightItemKind::Command,
            category: AppCategory::System,
            launch_path: None,
            hwnd: None,
            command_id: Some(format!("{CMD_WIN_RUN_PREFIX}{trimmed}")),
            icon_path: None,
            aumid: None,
        });
    }

    None
}
