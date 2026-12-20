use std::sync::Arc;

use macos_optical::MipmapIconHandle;
use rune::Pixels;

use crate::i18n::UiLocale;
use crate::state::load_straight_rgba_synced;

/// Application category filter chip inside [`super::AppsLauncherState`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum AppsLauncherCategory {
    #[default]
    All,
    Productivity,
    Utilities,
    Developer,
    Media,
    Social,
    Games,
    System,
}

impl AppsLauncherCategory {
    /// Complete ordered list of category filter chips (`All` + 7 categories).
    pub const ALL: [Self; 8] = [
        Self::All,
        Self::Productivity,
        Self::Utilities,
        Self::Developer,
        Self::Media,
        Self::Social,
        Self::Games,
        Self::System,
    ];

    /// Canonical stable identifier (`"all"`, `"productivity"`, ...).
    #[inline]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Productivity => "productivity",
            Self::Utilities => "utilities",
            Self::Developer => "developer",
            Self::Media => "media",
            Self::Social => "social",
            Self::Games => "games",
            Self::System => "system",
        }
    }

    /// Parses a category identifier case-insensitively, defaulting to [`Self::All`].
    pub fn from_str_lossy(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "productivity" => Self::Productivity,
            "utilities" => Self::Utilities,
            "developer" => Self::Developer,
            "media" => Self::Media,
            "social" => Self::Social,
            "games" => Self::Games,
            "system" => Self::System,
            _ => Self::All,
        }
    }

    /// Returns the localized chip label for `locale`.
    #[inline]
    pub const fn label(self, locale: UiLocale) -> &'static str {
        let s = locale.strings();
        match self {
            Self::All => s.apps_cat_all,
            Self::Productivity => s.apps_cat_productivity,
            Self::Utilities => s.apps_cat_utilities,
            Self::Developer => s.apps_cat_developer,
            Self::Media => s.apps_cat_media,
            Self::Social => s.apps_cat_social,
            Self::Games => s.apps_cat_games,
            Self::System => s.apps_cat_system,
        }
    }
}

/// One application entry displayed inside the Apps Launcher grid or Recently Launched row.
#[derive(Clone)]
pub struct AppsLauncherItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    /// Optional space-separated search keywords / Pinyin initials used by local filtering.
    pub search_keywords: String,
    pub category: AppsLauncherCategory,
    pub is_pinned: bool,
    pub icon: Pixels,
    pub gpu_icon: MipmapIconHandle,
    pub has_icon: bool,
    pub(super) search_blob_lower: String,
}

impl AppsLauncherItem {
    /// Creates a new application item with a stylized fallback monogram tile.
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        category: AppsLauncherCategory,
    ) -> Self {
        Self::new_with_subtitle(id, title, String::new(), category)
    }

    /// Creates a new application item with an initial subtitle, building the search index once.
    pub fn new_with_subtitle(
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        category: AppsLauncherCategory,
    ) -> Self {
        let mut item = Self {
            id: id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            search_keywords: String::new(),
            category,
            is_pinned: false,
            icon: Pixels::new(),
            gpu_icon: MipmapIconHandle::new(),
            has_icon: false,
            search_blob_lower: String::new(),
        };
        item.rebuild_search_blob();
        item
    }

    /// Attaches an optional subtitle label.
    pub fn with_subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = subtitle.into();
        self.rebuild_search_blob();
        self
    }

    /// Attaches optional search keywords / Pinyin initials for local filtering.
    pub fn with_keywords(mut self, keywords: impl Into<String>) -> Self {
        self.search_keywords = keywords.into();
        self.rebuild_search_blob();
        self
    }

    /// Recomputes the pre-lowercased search key (`title`, `subtitle`, `id`, `search_keywords`).
    pub(super) fn rebuild_search_blob(&mut self) {
        let cap = self.title.len()
            + self.subtitle.len()
            + self.id.len()
            + self.search_keywords.len()
            + 3;
        let mut blob = String::with_capacity(cap);
        blob.push_str(&self.title.to_ascii_lowercase());
        blob.push('\n');
        if !self.subtitle.is_empty() {
            blob.push_str(&self.subtitle.to_ascii_lowercase());
            blob.push('\n');
        }
        blob.push_str(&self.id.to_ascii_lowercase());
        if !self.search_keywords.is_empty() {
            blob.push('\n');
            blob.push_str(&self.search_keywords.to_ascii_lowercase());
        }
        self.search_blob_lower = blob;
    }

    #[inline]
    pub(super) fn matches_lowercase_query(&self, q_lower: &str) -> bool {
        if !self.search_blob_lower.is_empty() {
            self.search_blob_lower.contains(q_lower)
        } else {
            self.title.to_ascii_lowercase().contains(q_lower)
                || self.subtitle.to_ascii_lowercase().contains(q_lower)
                || self.id.to_ascii_lowercase().contains(q_lower)
                || self.search_keywords.to_ascii_lowercase().contains(q_lower)
        }
    }

    /// Sets whether this application is currently pinned to the Dock.
    pub fn with_pinned(mut self, pinned: bool) -> Self {
        self.is_pinned = pinned;
        self
    }

    /// Loads straight-alpha sRGB RGBA8 icon pixels into this item's [`Pixels`] handle.
    pub fn set_straight_rgba(&mut self, width: u32, height: u32, rgba: Vec<u8>) {
        if load_straight_rgba_synced(&self.icon, &self.gpu_icon, width, height, rgba) {
            self.has_icon = true;
        }
    }

    /// Adopts an already-mipmapped GPU icon handle in O(1) (no CPU mip generation on the UI
    /// thread). Empty handles (`generation() == 0`) are ignored so the monogram tile stays.
    pub fn set_gpu_icon(&mut self, gpu_icon: MipmapIconHandle) {
        if gpu_icon.generation() > 0 {
            self.gpu_icon = gpu_icon;
            self.has_icon = true;
        }
    }

    /// Builder form of [`Self::set_gpu_icon`].
    pub fn with_gpu_icon(mut self, gpu_icon: MipmapIconHandle) -> Self {
        self.set_gpu_icon(gpu_icon);
        self
    }

    /// Creates an application item pre-populated with straight-alpha RGBA8 icon pixels.
    pub fn with_straight_rgba(
        id: impl Into<String>,
        title: impl Into<String>,
        category: AppsLauncherCategory,
        width: u32,
        height: u32,
        rgba: Vec<u8>,
    ) -> Self {
        let mut item = Self::new(id, title, category);
        item.set_straight_rgba(width, height, rgba);
        item
    }
}

/// Sort mode displayed and selected in the Launchpad search-bar `⋮` menu.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LauncherSortMode {
    #[default]
    Manual,
    Name,
    DateAdded,
    RecentlyUsed,
}

/// Actions in the Launchpad search-bar rightmost `⋮` menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LauncherToolbarAction {
    AddApps,
    AutoOrganize,
    SortByName,
    SortByDateAdded,
    SortByRecentlyUsed,
    ToggleScrollMode,
    OpenSettings,
}

/// Actions triggered from the persistent bottom footer and power menu of the Nano Start Menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartMenuAction {
    OpenFiles,
    OpenLaunchpad,
    OpenSystemSettings,
    OpenNanoSettings,
    OpenAccountSettings,
    Lock,
    Sleep,
    Restart,
    Shutdown,
    SignOut,
}

/// Browsing layout mode for the Nano Start Menu "All Apps" area (`Grid`, `Grouped`, `List`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StartMenuViewMode {
    #[default]
    Grid,
    Grouped,
    List,
}

impl StartMenuViewMode {
    pub const ALL: [Self; 3] = [Self::Grid, Self::Grouped, Self::List];

    #[inline]
    pub const fn from_pref(raw: u32) -> Self {
        match raw {
            1 => Self::Grouped,
            2 => Self::List,
            _ => Self::Grid,
        }
    }

    #[inline]
    pub const fn to_pref(self) -> u32 {
        match self {
            Self::Grid => 0,
            Self::Grouped => 1,
            Self::List => 2,
        }
    }

    #[inline]
    pub const fn key_suffix(self) -> &'static str {
        match self {
            Self::Grid => "grid",
            Self::Grouped => "grouped",
            Self::List => "list",
        }
    }

    #[inline]
    pub const fn label(self, locale: UiLocale) -> &'static str {
        match (self, locale) {
            (Self::Grid, UiLocale::ZhCn) => "网格",
            (Self::Grid, UiLocale::ZhTw | UiLocale::ZhHk) => "格狀",
            (Self::Grid, UiLocale::EnUs) => "Grid",
            (Self::Grouped, UiLocale::ZhCn) => "分组",
            (Self::Grouped, UiLocale::ZhTw | UiLocale::ZhHk) => "分組",
            (Self::Grouped, UiLocale::EnUs) => "Category",
            (Self::List, UiLocale::ZhCn) => "列表",
            (Self::List, UiLocale::ZhTw | UiLocale::ZhHk) => "清單",
            (Self::List, UiLocale::EnUs) => "List",
        }
    }
}

/// Top filter tab inside the Nano Start Menu local search results view.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum StartSearchScope {
    #[default]
    All,
    Apps,
    Files,
    Settings,
    Commands,
}

impl StartSearchScope {
    pub const ALL: [Self; 5] = [
        Self::All,
        Self::Apps,
        Self::Files,
        Self::Settings,
        Self::Commands,
    ];

    #[inline]
    pub const fn key_suffix(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Apps => "apps",
            Self::Files => "files",
            Self::Settings => "settings",
            Self::Commands => "commands",
        }
    }

    #[inline]
    pub const fn label(self, locale: UiLocale) -> &'static str {
        match (self, locale) {
            (Self::All, UiLocale::ZhCn) => "全部",
            (Self::All, UiLocale::ZhTw | UiLocale::ZhHk) => "全部",
            (Self::All, UiLocale::EnUs) => "All",
            (Self::Apps, UiLocale::ZhCn) => "应用",
            (Self::Apps, UiLocale::ZhTw | UiLocale::ZhHk) => "應用",
            (Self::Apps, UiLocale::EnUs) => "Apps",
            (Self::Files, UiLocale::ZhCn) => "文档与文件",
            (Self::Files, UiLocale::ZhTw | UiLocale::ZhHk) => "文件與檔案",
            (Self::Files, UiLocale::EnUs) => "Files",
            (Self::Settings, UiLocale::ZhCn) => "系统设置",
            (Self::Settings, UiLocale::ZhTw | UiLocale::ZhHk) => "系統設定",
            (Self::Settings, UiLocale::EnUs) => "Settings",
            (Self::Commands, UiLocale::ZhCn) => "命令与换算",
            (Self::Commands, UiLocale::ZhTw | UiLocale::ZhHk) => "命令與換算",
            (Self::Commands, UiLocale::EnUs) => "Commands",
        }
    }

    #[inline]
    pub const fn matches_kind(self, kind: StartSearchResultKind) -> bool {
        match self {
            Self::All => true,
            Self::Apps => matches!(
                kind,
                StartSearchResultKind::App | StartSearchResultKind::OpenWindow
            ),
            Self::Files => matches!(
                kind,
                StartSearchResultKind::File | StartSearchResultKind::Folder
            ),
            Self::Settings => matches!(kind, StartSearchResultKind::Setting),
            Self::Commands => matches!(
                kind,
                StartSearchResultKind::Command | StartSearchResultKind::Calculator
            ),
        }
    }
}

/// Semantic kind of one local search hit in the Nano Start Menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StartSearchResultKind {
    App,
    OpenWindow,
    Setting,
    File,
    Folder,
    Command,
    Calculator,
}

impl StartSearchResultKind {
    #[inline]
    pub const fn badge_label(self, locale: UiLocale) -> &'static str {
        match (self, locale) {
            (Self::App, UiLocale::ZhCn) => "应用",
            (Self::App, UiLocale::ZhTw | UiLocale::ZhHk) => "應用程式",
            (Self::App, UiLocale::EnUs) => "App",
            (Self::OpenWindow, UiLocale::ZhCn) => "已打开窗口",
            (Self::OpenWindow, UiLocale::ZhTw | UiLocale::ZhHk) => "已開啟視窗",
            (Self::OpenWindow, UiLocale::EnUs) => "Open Window",
            (Self::Setting, UiLocale::ZhCn) => "系统设置",
            (Self::Setting, UiLocale::ZhTw | UiLocale::ZhHk) => "系統設定",
            (Self::Setting, UiLocale::EnUs) => "Setting",
            (Self::File, UiLocale::ZhCn) => "文件",
            (Self::File, UiLocale::ZhTw | UiLocale::ZhHk) => "檔案",
            (Self::File, UiLocale::EnUs) => "File",
            (Self::Folder, UiLocale::ZhCn) => "文件夹",
            (Self::Folder, UiLocale::ZhTw | UiLocale::ZhHk) => "資料夾",
            (Self::Folder, UiLocale::EnUs) => "Folder",
            (Self::Command, UiLocale::ZhCn) => "运行命令",
            (Self::Command, UiLocale::ZhTw | UiLocale::ZhHk) => "執行命令",
            (Self::Command, UiLocale::EnUs) => "Command",
            (Self::Calculator, UiLocale::ZhCn) => "计算与换算",
            (Self::Calculator, UiLocale::ZhTw | UiLocale::ZhHk) => "計算與換算",
            (Self::Calculator, UiLocale::EnUs) => "Calculator",
        }
    }
}

/// Action triggered on a Nano Start Menu local search result.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartSearchAction {
    Open,
    RunAsAdmin,
    OpenLocation,
    CopyText,
    TogglePin,
    ToggleStartPin,
    Properties,
    Uninstall,
}

/// One rich local search result rendered inside the Nano Start Menu search view.
#[derive(Clone)]
pub struct StartSearchItem {
    pub id: String,
    pub title: String,
    pub subtitle: String,
    pub detail_path: String,
    pub kind: StartSearchResultKind,
    pub is_pinned: bool,
    pub is_start_pinned: bool,
    pub can_run_as_admin: bool,
    pub can_open_location: bool,
    pub can_pin: bool,
    pub can_start_pin: bool,
    pub can_properties: bool,
    pub can_uninstall: bool,
    pub copy_payload: Option<String>,
    pub icon: Pixels,
    pub gpu_icon: MipmapIconHandle,
    pub has_icon: bool,
}

impl StartSearchItem {
    pub fn new(
        id: impl Into<String>,
        title: impl Into<String>,
        subtitle: impl Into<String>,
        kind: StartSearchResultKind,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            subtitle: subtitle.into(),
            detail_path: String::new(),
            kind,
            is_pinned: false,
            is_start_pinned: false,
            can_run_as_admin: false,
            can_open_location: false,
            can_pin: false,
            can_start_pin: false,
            can_properties: false,
            can_uninstall: false,
            copy_payload: None,
            icon: Pixels::new(),
            gpu_icon: MipmapIconHandle::new(),
            has_icon: false,
        }
    }

    pub fn set_gpu_icon(&mut self, handle: MipmapIconHandle) {
        if handle.generation() > 0 {
            self.gpu_icon = handle;
            self.has_icon = true;
        }
    }
}

/// Synchronous Nano Start Menu unified local search callback.
pub type StartMenuSearchSyncCallback = Arc<dyn Fn(&str) -> Vec<StartSearchItem> + Send + Sync>;
/// Action callback executed on a Nano Start Menu search result `(item_id, action)`.
pub type StartMenuSearchActionCallback = Arc<dyn Fn(&str, StartSearchAction) + Send + Sync>;
/// Callback invoked when the user switches Start Menu view mode (`Grid` / `Grouped` / `List`).
pub type StartMenuViewModeCallback = Arc<dyn Fn(StartMenuViewMode) + Send + Sync>;

/// Callback receiving a string identifier (e.g. launched app ID).
pub type AppsLauncherStringCallback = Arc<dyn Fn(&str) + Send + Sync>;
/// Callback invoked when renaming an application `(app_id, new_title)`.
pub type AppsLauncherRenameCallback = Arc<dyn Fn(&str, &str) + Send + Sync>;
/// Callback invoked when picking an action from the search-bar `⋮` menu.
pub type AppsLauncherToolbarCallback = Arc<dyn Fn(LauncherToolbarAction) + Send + Sync>;
/// Callback invoked when clicking a Start Menu footer or power-menu action.
pub type StartMenuActionCallback = Arc<dyn Fn(StartMenuAction) + Send + Sync>;
/// Callback invoked when the search query or selected category changes.
pub type AppsLauncherQueryCallback = Arc<dyn Fn(&str, AppsLauncherCategory) + Send + Sync>;
/// Synchronous query/category callback returning updated launcher items inline on the UI thread.
pub type AppsLauncherSyncQueryCallback =
    Arc<dyn Fn(&str, AppsLauncherCategory) -> Vec<AppsLauncherItem> + Send + Sync>;
/// Callback invoked with `(app_id, should_pin)` when toggling Pin/Unpin from a tile context menu.
pub type AppsLauncherPinCallback = Arc<dyn Fn(&str, bool) + Send + Sync>;
/// Callback invoked with dropped file paths when the user drags `.exe`/`.lnk`/`.url`/`.appref-ms`
/// files directly onto Nano Start Menu or Launchpad to add custom applications.
pub type AppsLauncherDropFilesCallback = Arc<dyn Fn(Vec<std::path::PathBuf>) + Send + Sync>;
/// Zero-argument Apps Launcher callback (e.g. dismiss).
pub type AppsLauncherSimpleCallback = Arc<dyn Fn() + Send + Sync>;
/// Callback invoked with the first visible grid item index when scrolling changes the viewport.
pub type AppsLauncherVisibleStartCallback = Arc<dyn Fn(usize) + Send + Sync>;
/// Callback invoked with normalized open/close progress in `0.0..=1.0` so native DWM backdrop
/// opacity fades smoothly in lockstep with the Rune window animation.
pub type AppsLauncherProgressCallback = Arc<dyn Fn(f32) + Send + Sync>;

/// Action callbacks emitted by [`super::apps_launcher_view`].
#[derive(Clone, Default)]
pub struct AppsLauncherCallbacks {
    /// Fired whenever search text or active category changes (for `SpotlightIndexer` integration).
    pub on_query_or_category_change: Option<AppsLauncherQueryCallback>,
    /// Optional synchronous filter callback updating `filtered_apps` inline on the UI thread before
    /// an immediate `Enter` submit can read stale results.
    pub on_query_or_category_change_sync: Option<AppsLauncherSyncQueryCallback>,
    /// Optional synchronous unified local search callback for the Nano Start Menu (Apps, Files via
    /// NanoSearch, Windows Settings, Run Commands, Calculator & Conversions — never web search).
    pub on_start_search_sync: Option<StartMenuSearchSyncCallback>,
    /// Action callback for Nano Start Menu search results (`Open`, `RunAsAdmin`, `OpenLocation`, etc.).
    pub on_start_search_action: Option<StartMenuSearchActionCallback>,
    /// Fired when the user switches Start Menu browsing mode (`Grid`, `Grouped`, `List`).
    pub on_view_mode_change: Option<StartMenuViewModeCallback>,
    /// Fired with the activated application's `id` on click or `Enter`.
    pub on_launch_app: Option<AppsLauncherStringCallback>,
    /// Fired with `(app_id, should_pin)` when choosing "Pin to Dock" (`true`) or "Unpin from Dock"
    /// (`false`) from a tile's right-click menu.
    pub on_toggle_pin_app: Option<AppsLauncherPinCallback>,
    /// Fired when revealing the application's target file/folder in File Explorer.
    pub on_open_in_folder: Option<AppsLauncherStringCallback>,
    /// Fired when renaming an application `(app_id, new_title)`.
    pub on_rename_app: Option<AppsLauncherRenameCallback>,
    /// Fired when removing an application from Launchpad (via edit-mode `×` or context menu).
    pub on_remove_app: Option<AppsLauncherStringCallback>,
    /// Fired when opening the native Windows file Properties dialog for an application.
    pub on_show_properties: Option<AppsLauncherStringCallback>,
    /// Fired when invoking real uninstallation for an application.
    pub on_uninstall_app: Option<AppsLauncherStringCallback>,
    /// Fired when selecting an item from the search-bar rightmost `⋮` menu.
    pub on_toolbar_action: Option<AppsLauncherToolbarCallback>,
    /// Fired when the user drags application/shortcut files directly onto Start Menu or Launchpad.
    pub on_drop_add_apps: Option<AppsLauncherDropFilesCallback>,
    /// Fired when clicking a Start Menu footer or power-menu action.
    pub on_start_menu_action: Option<StartMenuActionCallback>,
    /// Fired when `Escape` dismisses the Apps Launcher window.
    pub on_dismiss: Option<AppsLauncherSimpleCallback>,
    /// Fired with the first visible grid item index when wheel/keyboard scrolling moves the grid.
    pub on_visible_range_change: Option<AppsLauncherVisibleStartCallback>,
    /// Fired with normalized open/close progress (`0.0..=1.0`) while opening/closing animates.
    pub on_open_progress: Option<AppsLauncherProgressCallback>,
    /// Fired once the fast close animation finishes so the host can hide the HWND cleanly.
    pub on_close_animation_complete: Option<AppsLauncherSimpleCallback>,
}
