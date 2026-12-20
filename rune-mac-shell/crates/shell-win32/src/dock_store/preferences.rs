use serde::{Deserialize, Serialize};

use super::appmgr_preferences::NanoAppManagerPreferences;
use super::archive_preferences::NanoArchivePreferences;
use super::shortcuts::ShortcutSettings;

/// Automatic or user-defined resource management action for a process rule.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProcessRuleAction {
    #[default]
    EcoQos,
    BelowNormal,
    Idle,
    Normal,
    High,
    AffinityOnly,
    Exempt,
}

/// Persistent per-process resource scheduling rule matched by executable file name.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProcessRuleEntry {
    pub process_name: String,
    pub action: ProcessRuleAction,
    pub affinity_mask: Option<u64>,
    pub enabled: bool,
}

impl Default for ProcessRuleEntry {
    fn default() -> Self {
        Self {
            process_name: String::new(),
            action: ProcessRuleAction::EcoQos,
            affinity_mask: None,
            enabled: true,
        }
    }
}

/// Default filename template used when saving screenshots.
pub const DEFAULT_NANOSHOT_FILE_NAME_TEMPLATE: &str = "NanoShot_{YYYYMMDD}_{HHMMSS}";

/// Persistent preferences for the built-in NanoShot (RustPin-powered) screenshot, annotation,
/// multi-engine OCR/translation, scroll-stitching, recording, and pinning suite.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NanoShotPreferences {
    // 常规与捕获
    pub enabled: bool,
    pub finish_on_release: bool,
    pub copy_also_saves: bool,
    pub save_directory: String,
    pub file_name_template: String,
    pub image_format: u32,
    pub jpeg_quality: u32,
    pub hide_shell_during_capture: bool,
    pub show_magnifier_loupe: bool,
    pub auto_snap_windows: bool,
    pub smart_ui_element_snap: bool,
    pub show_pixel_ruler: bool,
    pub show_shortcut_hint_card: bool,
    pub show_completion_toast: bool,
    // 标注、OCR 与历史
    pub default_stroke_width: u32,
    pub default_accent_color: u32,
    pub default_corner_radius: u32,
    pub default_arrow_style: u32,
    pub default_line_style: u32,
    pub default_marker_style: u32,
    pub mosaic_block_size: u32,
    pub watermark_text: String,
    pub ocr_language_tag: String,
    /// `0` = Windows Native, `1` = Local OCR, `2` = PP-OCRv4, `3` = AI Vision.
    pub ocr_provider: u32,
    pub ocr_fallback_to_windows: bool,
    /// `0` = OpenAI, `1` = Ollama, `2` = Anthropic.
    pub ai_protocol: u32,
    pub ai_endpoint: String,
    pub ai_api_key: String,
    pub ai_model: String,
    /// `0` = FreeWeb, `1` = AI Chat.
    pub translator_kind: u32,
    pub history_limit: u32,
    /// When `true`, annotated derivative images appear directly in the chronological history list
    /// instead of being nested under their original screenshot (default `false`).
    pub history_show_annotated_directly: bool,
    pub pin_default_opacity: u32,
    pub pin_keep_shadow: bool,
    /// `0` = Modern Blue Glow, `1` = Minimal Soft Gray Shadow.
    pub pin_glow_style: u32,
    /// `0` = Re-annotate, `1` = Close Pin, `2` = Copy Image.
    pub pin_double_click_action: u32,
    // 区域录屏
    /// `0` = MP4 (H.264), `1` = GIF.
    pub record_format: u32,
    pub record_fps: u32,
    pub record_delay_secs: u32,
    /// `0` = None, `1` = System, `2` = Microphone, `3` = Both.
    pub record_audio_source: u32,
    pub record_show_cursor: bool,
    pub record_show_input_hud: bool,
    // 入口与扩展
    pub control_center_uses_nanoshot: bool,
    pub custom_send_command: String,
}

impl Default for NanoShotPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            finish_on_release: false,
            copy_also_saves: false,
            save_directory: String::new(),
            file_name_template: DEFAULT_NANOSHOT_FILE_NAME_TEMPLATE.to_owned(),
            image_format: 0,
            jpeg_quality: 92,
            hide_shell_during_capture: false,
            show_magnifier_loupe: true,
            auto_snap_windows: true,
            smart_ui_element_snap: true,
            show_pixel_ruler: false,
            show_shortcut_hint_card: true,
            show_completion_toast: true,
            default_stroke_width: 4,
            default_accent_color: 0,
            default_corner_radius: 0,
            default_arrow_style: 0,
            default_line_style: 0,
            default_marker_style: 0,
            mosaic_block_size: 12,
            watermark_text: "NanoShot".to_owned(),
            ocr_language_tag: String::new(),
            ocr_provider: 0,
            ocr_fallback_to_windows: true,
            ai_protocol: 0,
            ai_endpoint: String::new(),
            ai_api_key: String::new(),
            ai_model: String::new(),
            translator_kind: 0,
            history_limit: 20,
            history_show_annotated_directly: false,
            pin_default_opacity: 100,
            pin_keep_shadow: true,
            pin_glow_style: 0,
            pin_double_click_action: 0,
            record_format: 0,
            record_fps: 30,
            record_delay_secs: 0,
            record_audio_source: 0,
            record_show_cursor: true,
            record_show_input_hud: true,
            control_center_uses_nanoshot: true,
            custom_send_command: String::new(),
        }
    }
}

impl NanoShotPreferences {
    /// Clamps and sanitizes all NanoShot settings to valid bounds.
    pub fn normalize(&mut self) {
        self.finish_on_release = false;
        self.save_directory = self.save_directory.trim().to_owned();
        self.file_name_template = self.file_name_template.trim().to_owned();
        if self.file_name_template.is_empty() {
            self.file_name_template = DEFAULT_NANOSHOT_FILE_NAME_TEMPLATE.to_owned();
        }
        self.image_format = self.image_format.min(2);
        self.jpeg_quality = self.jpeg_quality.clamp(60, 100);
        self.default_stroke_width = match self.default_stroke_width {
            ..=2 => 2,
            3..=4 => 4,
            _ => 6,
        };
        self.default_accent_color = self.default_accent_color.min(7);
        self.default_corner_radius = self.default_corner_radius.min(48);
        self.default_arrow_style = self.default_arrow_style.min(6);
        self.default_line_style = self.default_line_style.min(4);
        self.default_marker_style = self.default_marker_style.min(4);
        self.mosaic_block_size = self.mosaic_block_size.clamp(6, 24);
        self.watermark_text = self.watermark_text.trim().to_owned();
        if self.watermark_text.is_empty() {
            self.watermark_text = "NanoShot".to_owned();
        }
        self.ocr_language_tag = self.ocr_language_tag.trim().to_owned();
        self.ocr_provider = self.ocr_provider.min(3);
        self.ai_protocol = self.ai_protocol.min(2);
        self.ai_endpoint = self.ai_endpoint.trim().to_owned();
        self.ai_api_key = self.ai_api_key.trim().to_owned();
        self.ai_model = self.ai_model.trim().to_owned();
        self.translator_kind = self.translator_kind.min(1);
        self.history_limit = self.history_limit.min(20);
        self.pin_default_opacity = self.pin_default_opacity.clamp(50, 100);
        self.pin_glow_style = self.pin_glow_style.min(1);
        self.pin_double_click_action = self.pin_double_click_action.min(2);
        self.record_format = self.record_format.min(1);
        self.record_fps = match self.record_fps {
            ..=18 => 15,
            19..=26 => 24,
            27..=45 => 30,
            _ => 60,
        };
        self.record_delay_secs = self.record_delay_secs.min(10);
        self.record_audio_source = self.record_audio_source.min(3);
        self.custom_send_command = self.custom_send_command.trim().to_owned();
    }
}

/// Maximum number of editable "New File" menu templates kept in [`NanoFilesPreferences`].
pub const MAX_NEW_FILE_TEMPLATES: usize = 24;

/// Maximum number of user-created custom sidebar groups kept in [`NanoFilesPreferences`].
pub const MAX_CUSTOM_SIDEBAR_GROUPS: usize = 16;

const fn default_true() -> bool {
    true
}

/// Editable "New File" menu template entry stored in [`NanoFilesPreferences`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NanoFilesNewItemTemplate {
    pub label: String,
    /// File extension without a leading dot (e.g. `"txt"`, `"md"`, `"json"`, `"ps1"`).
    pub extension: String,
}

/// User-created custom sidebar folder group stored in [`NanoFilesPreferences`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NanoFilesSidebarGroup {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub paths: Vec<String>,
}

/// Default "New File" menu templates for NanoFiles.
#[must_use]
pub fn default_new_file_templates() -> Vec<NanoFilesNewItemTemplate> {
    vec![
        NanoFilesNewItemTemplate {
            label: "文本文档".into(),
            extension: "txt".into(),
        },
        NanoFilesNewItemTemplate {
            label: "Markdown 文档".into(),
            extension: "md".into(),
        },
        NanoFilesNewItemTemplate {
            label: "JSON 文件".into(),
            extension: "json".into(),
        },
        NanoFilesNewItemTemplate {
            label: "PowerShell 脚本".into(),
            extension: "ps1".into(),
        },
    ]
}

/// Persistent NanoFiles (built-in file manager) preferences stored under `Preferences::files`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NanoFilesPreferences {
    // General & View
    /// Master switch enabling the built-in NanoFiles file manager (`true`).
    pub enabled: bool,
    /// New window location: Home, profile, Downloads, or Documents.
    pub startup_location: u32,
    /// Show the Cloud section when sync roots are available.
    pub show_cloud: bool,
    /// Default directory view mode: `0` = List, `1` = Grid, `2` = Columns (`0..=2`, default `0`).
    pub default_view: u32,
    /// Default sort column: `0` = Name, `1` = Modified Date, `2` = Size, `3` = Kind (`0..=3`, default `1`).
    pub default_sort: u32,
    /// Keep folders pinned above files regardless of sort column (`true`).
    pub folders_first: bool,
    /// Show hidden files and dot-prefixed entries (`false`).
    pub show_hidden_files: bool,
    /// Always display file name extensions (`true`).
    pub show_extensions: bool,
    /// Display selection checkboxes alongside file names.
    pub item_checkboxes: bool,
    /// Include the five most frequently visited recent directories above bookmarks.
    pub show_quick_access: bool,
    /// Newest first, bounded to the last 64 successful directory visits.
    pub recent_directories: Vec<String>,
    /// Show the top Drop Shelf card in the sidebar (`true`).
    pub show_drop_shelf: bool,
    /// Show the Bookmarks / Favorites section in the sidebar (`true`).
    #[serde(default = "default_true")]
    pub show_bookmarks_section: bool,
    /// Show the Locations / Drives section in the sidebar (`true`).
    #[serde(default = "default_true")]
    pub show_locations_section: bool,
    /// Prompt for confirmation before ejecting a removable disk (`true`).
    #[serde(default = "default_true")]
    pub confirm_eject_disk: bool,
    /// Place the sidebar on the right edge instead of the left (`false`).
    #[serde(default)]
    pub sidebar_on_right: bool,
    /// Collapse the sidebar to give full width to the file workspace (`false`).
    #[serde(default)]
    pub sidebar_collapsed: bool,
    /// User-created custom sidebar folder groups (cleaned, deduplicated by `id`, capped at 16).
    #[serde(default)]
    pub custom_sidebar_groups: Vec<NanoFilesSidebarGroup>,
    /// Show breadcrumbs in the editable toolbar path field (`true`).
    pub show_path_bar: bool,
    /// Double-click to open items (`true`); when `false`, single-click opens.
    pub double_click_open: bool,
    /// Use compact list row height (`false`).
    pub compact_rows: bool,
    // Browsing & Preview
    /// Enable Spacebar Quick Look preview overlay (`true`).
    pub quick_look_enabled: bool,
    /// Browse archives (ZIP/7z/TAR/ISO) directly as virtual folders (`true`).
    pub browse_archives_as_folders: bool,
    /// Automatically compute recursive subfolder sizes (`false`).
    pub calculate_folder_sizes: bool,
    /// Prompt for confirmation before permanent deletion (`true`).
    pub confirm_permanent_delete: bool,
    /// Render image thumbnails in list and grid views (`true`).
    pub show_thumbnails: bool,
    /// Preferred terminal: `0` = Windows Terminal, `1` = PowerShell, `2` = CMD (`0..=2`, default `0`).
    pub default_terminal: u32,
    // System & Integration
    /// Route clicks on the Dock Finder icon to NanoFiles (`true`).
    pub intercept_dock_finder: bool,
    /// Route the radial quick-menu Explorer item to NanoFiles (`true`).
    pub intercept_radial_explorer: bool,
    /// Reversible `Win+E` shortcut interception (MUST default to `false`).
    pub intercept_win_e: bool,
    /// Route the current user's Directory and Drive shell verbs while NanoDock runs.
    pub default_file_manager: bool,
    pub intercept_external_folders: bool,
    pub intercept_reveal: bool,
    pub open_in_new_tab: bool,
    pub shift_bypass: bool,
    /// Provide file search entries to Spotlight (`true`).
    pub index_for_spotlight: bool,
    /// User-pinned custom sidebar bookmark paths (trimmed & deduplicated).
    pub custom_bookmarks: Vec<String>,
    /// Editable "New File" menu templates (sanitized, deduplicated by extension, capped at 24).
    #[serde(default = "default_new_file_templates")]
    pub new_file_templates: Vec<NanoFilesNewItemTemplate>,
}

impl Default for NanoFilesPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            startup_location: 0,
            show_cloud: true,
            default_view: 0,
            default_sort: 1,
            folders_first: true,
            show_hidden_files: false,
            show_extensions: true,
            item_checkboxes: false,
            show_quick_access: true,
            recent_directories: Vec::new(),
            show_drop_shelf: true,
            show_bookmarks_section: true,
            show_locations_section: true,
            confirm_eject_disk: true,
            sidebar_on_right: false,
            sidebar_collapsed: false,
            custom_sidebar_groups: Vec::new(),
            show_path_bar: true,
            double_click_open: true,
            compact_rows: false,
            quick_look_enabled: true,
            browse_archives_as_folders: true,
            calculate_folder_sizes: false,
            confirm_permanent_delete: true,
            show_thumbnails: true,
            default_terminal: 0,
            intercept_dock_finder: true,
            intercept_radial_explorer: true,
            intercept_win_e: true,
            default_file_manager: false,
            intercept_external_folders: false,
            intercept_reveal: false,
            open_in_new_tab: true,
            shift_bypass: true,
            index_for_spotlight: true,
            custom_bookmarks: Vec::new(),
            new_file_templates: default_new_file_templates(),
        }
    }
}

impl NanoFilesPreferences {
    /// Clamps enum indices to valid ranges and trims/deduplicates custom bookmarks.
    pub fn normalize(&mut self) {
        if self.startup_location > 3 {
            self.startup_location = 0;
        }
        self.default_view = self.default_view.clamp(0, 2);
        self.default_sort = self.default_sort.clamp(0, 3);
        self.default_terminal = self.default_terminal.clamp(0, 2);
        let mut seen = std::collections::HashSet::new();
        self.custom_bookmarks.retain_mut(|item| {
            *item = item.trim().to_owned();
            !item.is_empty() && seen.insert(item.to_lowercase())
        });
        let mut seen_ext = std::collections::HashSet::new();
        self.new_file_templates.retain_mut(|item| {
            let ext: String = item
                .extension
                .trim()
                .trim_start_matches('.')
                .chars()
                .filter(|&c| {
                    !matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
                        && (c as u32) >= 32
                })
                .collect::<String>()
                .trim()
                .trim_matches('.')
                .to_ascii_lowercase();
            if ext.is_empty() || !seen_ext.insert(ext.clone()) {
                return false;
            }
            let trimmed_label = item.label.trim();
            item.label = if trimmed_label.is_empty() {
                ext.to_ascii_uppercase()
            } else {
                trimmed_label.to_owned()
            };
            item.extension = ext;
            true
        });
        self.new_file_templates.truncate(MAX_NEW_FILE_TEMPLATES);
        self.recent_directories.truncate(64);
        normalize_custom_sidebar_groups(&mut self.custom_sidebar_groups);
    }
}

/// Persisted NanoMonitor task manager and Resource Governor preferences.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NanoMonitorPreferences {
    pub enabled: bool,
    pub sample_interval_ms: u32,
    pub default_tab: u32,
    pub default_tree_view: bool,
    pub show_system_processes: bool,
    pub show_bottom_charts: bool,
    pub highlight_single_core_spike: bool,
    pub confirm_before_kill: bool,
    pub protect_critical_processes: bool,
    pub governor_enabled: bool,
    pub governor_dry_run: bool,
    pub governor_cpu_threshold: u32,
    pub governor_protect_foreground: bool,
    pub governor_use_eco_qos: bool,
    pub app_rules: Vec<ProcessRuleEntry>,
    pub menubar_click_opens_monitor: bool,
    pub intercept_radial_taskmgr: bool,
    pub show_nvme_health: bool,
    pub replace_system_taskmgr_ifeo: bool,
    pub intercept_ctrl_shift_esc: bool,
    pub show_heat_shading: bool,
    pub default_group_by_app: bool,
    pub show_device_drawer: bool,
}

impl Default for NanoMonitorPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            sample_interval_ms: 1000,
            default_tab: 0,
            default_tree_view: false,
            show_system_processes: true,
            show_bottom_charts: true,
            highlight_single_core_spike: true,
            confirm_before_kill: true,
            protect_critical_processes: true,
            governor_enabled: false,
            governor_dry_run: true,
            governor_cpu_threshold: 85,
            governor_protect_foreground: true,
            governor_use_eco_qos: true,
            app_rules: Vec::new(),
            menubar_click_opens_monitor: true,
            intercept_radial_taskmgr: true,
            show_nvme_health: true,
            replace_system_taskmgr_ifeo: false,
            intercept_ctrl_shift_esc: true,
            show_heat_shading: true,
            default_group_by_app: true,
            show_device_drawer: true,
        }
    }
}

impl NanoMonitorPreferences {
    pub fn normalize(&mut self) {
        if !matches!(self.sample_interval_ms, 500 | 1000 | 2000 | 5000) {
            self.sample_interval_ms = 1000;
        }
        self.default_tab = self.default_tab.min(10);
        self.protect_critical_processes = true;
        self.governor_cpu_threshold = self.governor_cpu_threshold.clamp(50, 98);
        let mut seen = std::collections::HashSet::new();
        self.app_rules.retain_mut(|rule| {
            rule.process_name = rule.process_name.trim().to_owned();
            if rule.affinity_mask == Some(0) {
                rule.affinity_mask = None;
            }
            !rule.process_name.is_empty() && seen.insert(rule.process_name.to_ascii_lowercase())
        });
        self.app_rules.truncate(128);
    }
}

fn normalize_custom_sidebar_groups(groups: &mut Vec<NanoFilesSidebarGroup>) {
    let mut seen_ids = std::collections::HashSet::new();
    groups.retain_mut(|group| {
        group.id = group.id.trim().to_owned();
        group.title = group.title.trim().to_owned();
        if group.id.is_empty() || group.title.is_empty() {
            return false;
        }
        if !seen_ids.insert(group.id.to_lowercase()) {
            return false;
        }
        let mut seen_paths = std::collections::HashSet::new();
        group.paths.retain_mut(|path| {
            *path = path.trim().to_owned();
            !path.is_empty() && seen_paths.insert(path.to_lowercase())
        });
        true
    });
    groups.truncate(MAX_CUSTOM_SIDEBAR_GROUPS);
}

/// Options added after the original flat settings file. Older installations
/// inherit defaults without changing their existing pins or display choices.
/// Default Windows system directories excluded from NanoSearch full-volume indexing.
pub fn default_nanosearch_excluded_patterns() -> Vec<String> {
    vec![
        "$Recycle.Bin".to_owned(),
        "System Volume Information".to_owned(),
        r"Windows\WinSxS".to_owned(),
        r"Windows\servicing".to_owned(),
        "$Extend".to_owned(),
    ]
}

/// Persistent preferences for the built-in NanoSearch instant file search engine.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NanoSearchPreferences {
    pub enabled: bool,
    pub match_pinyin_initials: bool,
    pub match_case_default: bool,
    pub match_path_default: bool,
    pub open_single_click: bool,
    pub close_on_open: bool,
    pub show_preview_pane: bool,
    pub compact_rows: bool,
    pub show_hidden_files: bool,
    pub track_run_frequency: bool,
    pub integrate_spotlight: bool,
    pub accelerate_nanofiles_search: bool,
    pub reveal_in_nanofiles: bool,
    pub prefer_ntfs_service: bool,
    pub index_removable_ntfs: bool,
    pub excluded_volumes: Vec<String>,
    pub excluded_patterns: Vec<String>,
    pub fallback_roots: Vec<String>,
    pub max_spotlight_results: u32,
}

impl Default for NanoSearchPreferences {
    fn default() -> Self {
        Self {
            enabled: true,
            match_pinyin_initials: true,
            match_case_default: false,
            match_path_default: false,
            open_single_click: false,
            close_on_open: true,
            show_preview_pane: false,
            compact_rows: true,
            show_hidden_files: false,
            track_run_frequency: true,
            integrate_spotlight: true,
            accelerate_nanofiles_search: true,
            reveal_in_nanofiles: true,
            prefer_ntfs_service: true,
            index_removable_ntfs: false,
            excluded_volumes: Vec::new(),
            excluded_patterns: default_nanosearch_excluded_patterns(),
            fallback_roots: Vec::new(),
            max_spotlight_results: 5,
        }
    }
}

impl NanoSearchPreferences {
    /// Clamps and deduplicates NanoSearch settings to valid bounds.
    pub fn normalize(&mut self) {
        self.max_spotlight_results = self.max_spotlight_results.clamp(3, 10);
        for list in [
            &mut self.excluded_volumes,
            &mut self.excluded_patterns,
            &mut self.fallback_roots,
        ] {
            let mut seen = std::collections::HashSet::new();
            list.retain_mut(|item| {
                *item = item.trim().to_owned();
                !item.is_empty() && seen.insert(item.to_lowercase())
            });
        }
    }
}

/// Default behavior when opening a NanoDock built-in component window
/// (Settings, NanoFiles, NanoMonitor, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NanoWindowOpenBehavior {
    /// Open a new window whenever the component is launched.
    NewWindow,
    /// Focus or restore an existing window of the component when available.
    #[default]
    PreferExisting,
}

impl NanoWindowOpenBehavior {
    pub const fn to_choice_index(self) -> usize {
        match self {
            Self::NewWindow => 0,
            Self::PreferExisting => 1,
        }
    }

    pub const fn from_choice_index(index: u32) -> Self {
        match index {
            0 => Self::NewWindow,
            _ => Self::PreferExisting,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    pub tiled_sidebar: bool,
    pub frosted: bool,
    pub blur: u32,
    pub scale: u32,
    pub theme: u32,
    pub animations: bool,
    pub renderer: u32,
    pub font: u32,
    pub refresh_rate: u32,
    pub protect_exit: bool,
    pub monitor: u32,
    pub dock_all_displays: bool,
    pub hide_taskbar: bool,
    pub hide_desktop: bool,
    pub auto_widgets: bool,
    pub hardware: bool,
    pub notifications: bool,
    pub media: bool,
    #[serde(default)]
    pub sync_desktop: bool,
    /// Dock app icon source:
    /// `0` = Taskbar pinned & frequent apps (default, capped to keep Dock crisp),
    /// `1` = Desktop apps (opt-in auto-sync),
    /// `2` = Manual only (`Finder` + Launchpad; user pins/imports manually).
    #[serde(default)]
    pub dock_source: u32,
    pub spacing: u32,
    pub dock_offset: u32,
    pub dock_blur: u32,
    pub indicator: bool,
    pub indicator_offset: u32,
    pub activation_delay: u32,
    pub mac_icons: bool,
    pub preview: bool,
    pub activity_bounce: bool,
    pub launch_bounce: bool,
    pub show_running: bool,
    pub hide_labels: bool,
    pub search_position: u32,
    pub source: u32,
    pub folders: bool,
    pub shortcut: bool,
    pub paging: u32,
    /// Nano Start Menu browsing layout mode:
    /// `0` = Grid (default 6-column tile grid), `1` = Category / Grouped cards, `2` = A–Z List.
    #[serde(default)]
    pub start_menu_view_mode: u32,
    /// App IDs explicitly pinned to the Nano Start Menu top quick-launch bar.
    #[serde(default)]
    pub start_menu_pinned_ids: Vec<String>,
    pub intercept_win_start_menu: bool,
    /// `false` on fresh install so the first-launch component onboarding window opens once;
    /// legacy `settings.json` files without this key deserialize as `true` to avoid re-prompting.
    #[serde(default = "default_true")]
    pub onboarding_completed: bool,
    pub tray_height: u32,
    pub tray_spacing: u32,
    pub collapse: bool,
    pub network: bool,
    pub control_center: bool,
    pub notification_center: bool,
    pub monitor_icon: bool,
    pub spotlight: bool,
    pub brightness: bool,
    pub colored: bool,
    pub background: u32,
    pub tray_visibility: u32,
    pub hide_delay: u32,
    pub tray_delay: u32,
    pub left_icon: u32,
    pub drive_alert: bool,
    pub bluetooth_alert: bool,
    pub first_day: u32,
    pub date_style: u32,
    pub twelve_hour: bool,
    pub zone: u32,
    pub dark_tiles: bool,
    pub group_minimized: bool,
    pub ignore_background_processes: bool,
    pub last_zoom: u32,
    pub dock_block: Vec<String>,
    /// Ordered (action ID, visibility) pairs. Empty selects the built-in menu.
    pub dock_menu: Vec<(String, bool)>,
    pub notification_block: Vec<String>,
    pub tray_apps: Vec<String>,
    pub controls: [bool; 14],
    pub cards: [bool; 14],
    pub shortcuts: ShortcutSettings,
    #[serde(default)]
    pub files: NanoFilesPreferences,
    #[serde(default)]
    pub shot: NanoShotPreferences,
    #[serde(default)]
    pub nano_monitor: NanoMonitorPreferences,
    #[serde(default)]
    pub search: NanoSearchPreferences,
    #[serde(default)]
    pub archive: NanoArchivePreferences,
    #[serde(default)]
    pub app_manager: NanoAppManagerPreferences,
    #[serde(default = "default_auto_check_updates")]
    pub auto_check_updates: bool,
    #[serde(default)]
    pub skipped_update_version: String,
    #[serde(default)]
    pub nano_window_open_behavior: NanoWindowOpenBehavior,
}

fn default_auto_check_updates() -> bool {
    true
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            tiled_sidebar: false,
            frosted: false,
            blur: 100,
            scale: 100,
            theme: 0,
            animations: true,
            renderer: 0,
            font: 0,
            refresh_rate: 60,
            protect_exit: true,
            monitor: 0,
            dock_all_displays: false,
            hide_taskbar: true,
            hide_desktop: false,
            auto_widgets: false,
            hardware: true,
            notifications: true,
            media: true,
            sync_desktop: false,
            dock_source: 0,
            spacing: 1,
            dock_offset: 0,
            dock_blur: 25,
            indicator: true,
            indicator_offset: 0,
            activation_delay: 0,
            mac_icons: true,
            preview: true,
            activity_bounce: true,
            launch_bounce: true,
            show_running: true,
            hide_labels: false,
            search_position: 0,
            source: 1,
            folders: true,
            shortcut: true,
            paging: 0,
            start_menu_view_mode: 0,
            start_menu_pinned_ids: Vec::new(),
            intercept_win_start_menu: true,
            onboarding_completed: false,
            tray_height: 28,
            tray_spacing: 5,
            collapse: true,
            network: true,
            control_center: true,
            notification_center: true,
            monitor_icon: false,
            spotlight: false,
            brightness: false,
            colored: true,
            background: 0,
            tray_visibility: 1,
            hide_delay: 500,
            tray_delay: 200,
            left_icon: 0,
            drive_alert: true,
            bluetooth_alert: true,
            first_day: 0,
            date_style: 0,
            twelve_hour: false,
            zone: 0,
            dark_tiles: false,
            group_minimized: false,
            ignore_background_processes: true,
            last_zoom: 148,
            dock_block: Vec::new(),
            dock_menu: Vec::new(),
            notification_block: Vec::new(),
            tray_apps: Vec::new(),
            controls: [
                true, true, true, true, true, true, true, true, true, false, false, false, false,
                false,
            ],
            cards: [true; 14],
            shortcuts: ShortcutSettings::default(),
            files: NanoFilesPreferences::default(),
            shot: NanoShotPreferences::default(),
            nano_monitor: NanoMonitorPreferences::default(),
            search: NanoSearchPreferences::default(),
            archive: NanoArchivePreferences::default(),
            app_manager: NanoAppManagerPreferences::default(),
            auto_check_updates: true,
            skipped_update_version: String::new(),
            nano_window_open_behavior: NanoWindowOpenBehavior::PreferExisting,
        }
    }
}

impl Preferences {
    pub fn effective_dock_blur(&self) -> u32 {
        self.dock_blur.min(100) * self.blur.min(100) / 100
    }

    pub fn allows_notification(&self, id: &str, name: &str) -> bool {
        let origin = id.to_ascii_lowercase();
        if !self.drive_alert && (origin.contains("autoplay") || origin.contains("removablestorage"))
        {
            return false;
        }
        if !self.bluetooth_alert && origin.contains("bluetooth") {
            return false;
        }
        self.notifications
            && !self.notification_block.iter().any(|item| {
                let stem = std::path::Path::new(item)
                    .file_stem()
                    .and_then(|v| v.to_str())
                    .unwrap_or(item);
                id.eq_ignore_ascii_case(item)
                    || name.eq_ignore_ascii_case(stem)
                    || id
                        .split(['.', '!'])
                        .any(|part| part.eq_ignore_ascii_case(stem))
            })
    }

    pub(super) fn normalize(&mut self) {
        self.blur = self.blur.clamp(0, 100);
        self.scale = self.scale.clamp(75, 200);
        self.theme = self.theme.clamp(0, 2);
        self.renderer = self.renderer.clamp(0, 1);
        self.font = self.font.clamp(0, 2);
        self.refresh_rate = self.refresh_rate.clamp(1, 1000);
        self.monitor = self.monitor.clamp(0, 31);
        self.dock_source = self.dock_source.clamp(0, 2);
        self.spacing = self.spacing.clamp(0, 2);
        self.dock_offset = self.dock_offset.clamp(0, 60);
        self.dock_blur = self.dock_blur.min(100);
        self.indicator_offset = self.indicator_offset.clamp(0, 24);
        self.activation_delay = self.activation_delay.clamp(0, 2000);
        self.search_position = self.search_position.clamp(0, 1);
        self.source = self.source.clamp(0, 3);
        self.paging = self.paging.clamp(0, 1);
        self.tray_height = self.tray_height.clamp(22, 48);
        self.tray_spacing = self.tray_spacing.clamp(0, 24);
        self.background = self.background.clamp(0, 2);
        self.tray_visibility = self.tray_visibility.clamp(0, 2);
        self.hide_delay = self.hide_delay.clamp(0, 5000);
        self.tray_delay = self.tray_delay.clamp(0, 2000);
        self.left_icon = self.left_icon.clamp(0, 1);
        self.first_day = self.first_day.clamp(0, 1);
        self.date_style = self.date_style.clamp(0, 3);
        self.zone = self.zone.clamp(0, 3);
        self.last_zoom = self.last_zoom.clamp(102, 200);
        for list in [
            &mut self.dock_block,
            &mut self.notification_block,
            &mut self.tray_apps,
        ] {
            let mut seen = std::collections::HashSet::new();
            list.retain_mut(|item| {
                *item = item.trim().to_owned();
                !item.is_empty() && seen.insert(item.to_lowercase())
            });
        }
        self.shortcuts.normalize();
        self.files.normalize();
        self.shot.normalize();
        self.nano_monitor.normalize();
        self.search.normalize();
        self.archive.normalize();
        self.app_manager.normalize();
        self.skipped_update_version = self.skipped_update_version.trim().to_owned();
    }
}
