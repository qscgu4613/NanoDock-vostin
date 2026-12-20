//! Persistent Dock Pin Storage (`PinStore` at `%APPDATA%\rune-mac-shell\dock_pins.json`)
//! and Live Windows Recycle Bin status, 256px icon extraction, open, and empty APIs.

mod appmgr_preferences;
mod archive_preferences;
mod dedup;
mod icon_overrides;
mod json;
pub mod launchpad_layout;
mod pins;
mod preferences;
pub use appmgr_preferences::{
    DEFAULT_APPMGR_MIGRATION_ROOT, MAX_APPMGR_QUARANTINE_DAYS, MIN_APPMGR_QUARANTINE_DAYS,
    NanoAppManagerPreferences,
};
pub use archive_preferences::{DEFAULT_ARCHIVE_EXTENSIONS, NanoArchivePreferences};
pub use preferences::{
    DEFAULT_NANOSHOT_FILE_NAME_TEMPLATE, MAX_CUSTOM_SIDEBAR_GROUPS, MAX_NEW_FILE_TEMPLATES,
    NanoFilesNewItemTemplate, NanoFilesPreferences, NanoFilesSidebarGroup, NanoMonitorPreferences,
    NanoSearchPreferences, NanoShotPreferences, NanoWindowOpenBehavior, Preferences,
    ProcessRuleAction, ProcessRuleEntry, default_nanosearch_excluded_patterns,
    default_new_file_templates,
};
mod recents;
mod recycle_bin;
mod seed;
mod settings;
pub mod shortcuts;
#[cfg(test)]
mod seed_tests;
#[cfg(test)]
mod tests;

pub use icon_overrides::{
    IconOverrideStore, decode_icon_overrides_json, encode_icon_overrides_json,
};
pub(crate) use json::{DebouncedJsonWriter, atomic_write_json_file, json_escape_str};
pub use pins::{PinStore, decode_pins_json, encode_pins_json};
pub use recents::{
    APPS_LAUNCHER_APP_ID, AppsRecentRecord, AppsRecentStore, MAX_APPS_LAUNCHER_RECENTS,
    MAX_RECENT_APPS, RECENT_STORE_SAVE_DEBOUNCE_MS, RecentAppRecord, RecentAppStore,
    decode_apps_recent_json, decode_recents_json, encode_apps_recent_json, encode_recents_json,
};
pub use recycle_bin::{
    AsyncRecycleBinWatcher, RecycleBinStatus, empty_recycle_bin, extract_recycle_bin_icon,
    initial_recycle_bin_status, open_recycle_bin, query_recycle_bin, query_recycle_bin_async,
    query_recycle_bin_channel,
};
pub use settings::{
    AutostartMode, FolderStackSettings, GlassStyle, HotCornerAction, LauncherMode, MinimizeEffect,
    StackSort, StackView, ControlTile,
    DEFAULT_DOCK_ICON_SIZE_DIP, DEFAULT_DOCK_MAGNIFY_PERCENT, MAX_DOCK_ICON_SIZE_DIP,
    MAX_DOCK_MAGNIFY_PERCENT, MIN_DOCK_ICON_SIZE_DIP, MIN_DOCK_MAGNIFY_PERCENT,
    SHELL_SETTINGS_SCHEMA_VERSION, ShellSettings, ShellSettingsStore, decode_settings_json,
    encode_settings_json,
};
pub use shortcuts::{
    DEFAULT_CHORD_CAPTURE_SCREENSHOT, DEFAULT_CHORD_OPEN_APPMGR, DEFAULT_CHORD_OPEN_ARCHIVE,
    DEFAULT_CHORD_OPEN_DOCK, DEFAULT_CHORD_OPEN_FILES, DEFAULT_CHORD_OPEN_LAUNCHER,
    DEFAULT_CHORD_OPEN_MONITOR, DEFAULT_CHORD_OPEN_NOTIFICATIONS, DEFAULT_CHORD_OPEN_SEARCH,
    DEFAULT_CHORD_OPEN_SHOT_HISTORY, DEFAULT_CHORD_OPEN_SPOTLIGHT, DEFAULT_CHORD_OPEN_TRAY,
    DEFAULT_CHORD_RADIAL_MENU, ParsedShortcut, RADIAL_BUILTIN_APPMGR, RADIAL_BUILTIN_ARCHIVE,
    RADIAL_BUILTIN_CONTROL, RADIAL_BUILTIN_EXPLORER, RADIAL_BUILTIN_IDS, RADIAL_BUILTIN_SEARCH,
    RADIAL_BUILTIN_SETTINGS, RADIAL_BUILTIN_TASKMGR, RADIAL_BUILTIN_TERMINAL, RADIAL_MAX_SLOTS,
    RadialCustomItem, RadialMenuConfig, SHORTCUT_ACTION_COUNT, SHORTCUT_MOD_ALT,
    SHORTCUT_MOD_CTRL, SHORTCUT_MOD_SHIFT, SHORTCUT_MOD_WIN, ShortcutAction, ShortcutBinding,
    ShortcutSettings, ShortcutTrigger, parse_shortcut_chord, vk_canonical_name,
};
