//! Spotlight Application Indexer, Fuzzy Search Scorer, Safe Recursive-Descent Calculator,
//! and Win32 Unicode Clipboard Writer.

mod calculator;
mod categories;
mod clipboard;
mod commands;
mod filter;
mod fuzzy;
mod ranking;
mod roots;
mod scanner;
mod spotlight_indexer;
mod system_tools;
#[cfg(test)]
mod tests;
mod win_settings;

pub use calculator::evaluate_calculator;
pub use categories::{
    AppCategory, SpotlightEntry, SpotlightItemKind, classify_app_category,
    is_windows_utility_or_system_tool,
};
pub use clipboard::{
    clipboard_sequence_number, copy_text_to_clipboard, try_read_clipboard_text_preview,
};
pub use commands::{
    CMD_EMPTY_RECYCLE_BIN, CMD_LOCK_SCREEN, CMD_QUIT_SHELL, CMD_SLEEP, CMD_SYSTEM_SETTINGS,
    CMD_TASK_MANAGER, CMD_TOGGLE_DOCK_AUTOHIDE, CMD_TOGGLE_LANGUAGE, builtin_commands,
    builtin_commands_for_locale, builtin_commands_localized, score_builtin_command_query,
};
pub use filter::{
    is_accessibility_app, is_accessibility_folder_name, is_launchpad_noise_app,
    is_supported_launch_url, normalize_shortcut_arguments,
};
pub use fuzzy::{extract_pinyin_initials, fuzzy_score};
pub use ranking::filter_and_rank_apps;
pub(crate) use roots::resolve_known_folder_path;
pub use roots::{AppScanRoot, DEFAULT_SPOTLIGHT_SCAN_DELAY_MS, ScanRootKind};
pub use scanner::scan_app_roots;
pub use spotlight_indexer::SpotlightIndexer;
pub use system_tools::{builtin_system_tool_entries, merge_builtin_system_tools};
pub use win_settings::{
    CMD_WIN_RUN_PREFIX, CMD_WIN_SETTING_PREFIX, parse_direct_run_target, search_windows_settings,
};

#[cfg(test)]
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::time::{Duration, Instant};

#[cfg(test)]
use crate::window_tracker::RunningWindowInfo;
#[cfg(test)]
use ranking::{rank_spotlight_results, rank_spotlight_results_localized};
