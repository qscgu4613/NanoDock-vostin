//! Core `ShellRuntime` type definitions and subsystem state containers.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicU8, AtomicU32, AtomicU64};
use std::sync::{Arc, Condvar, Mutex, OnceLock, RwLock, Weak};
use std::time::SystemTime;

use rune::AppHandle;
use shell_compositor::{DockDragCaptureHandle, InteractiveHitRegions};
use shell_ui::widget_renderer::DesktopWidgetItemView;
use shell_ui::{
    AppsLauncherState, DockItemState, DockState, MenuBarState, MotionConfig, PopoverState,
    SpotlightState, ToastBannerState, UiLocale,
};
use shell_widget_ir::{WidgetAppearancePolicy, WidgetCardStyle};
use shell_win32::dock_store::HotCornerAction;
use shell_win32::tray::TrayLayoutStore;
use shell_win32::{
    AboutPcInfo, ActionCenterToast, AppsRecentStore, BadgeSeenStore, DirChangeWatcher, DockAppEntry,
    DockEdge, IconOverrideStore, MediaStatus, MenuSessionFsm, MonitorMetrics, MonitorTopology,
    MonitorWindowMode, PinStore, RecentAppStore, RecycleBinStatus, ShellSettingsStore,
    SpotlightIndexer, SystemStatus, TrayIconEntry, TrayScreenRectMap, WifiStatus,
};

use crate::layout::ShellWindowLayout;
use crate::state::dock::{DockLiveHitSnapshot, DockPressSnapshot, DockWindowSeqTracker};
use crate::state::icons::UiIconStore;
use crate::state::menubar::VolumeOverrideTracker;
use crate::state::monitors::WorkAreaTopologySig;
use crate::state::overlays::WindowFanHoverMachine;
use crate::state::tray::{TrayClickNotifyFn, TrayLocalLayoutSyncFn, TrayUiSlotSig};

/// Callback hook invoked to ask `WindowTracker` to reload pins & refresh the Dock immediately.
pub type RefreshTrackerFn = Arc<dyn Fn(bool) + Send + Sync>;
/// Zero-arg callback hook used to wake sleeping `0 FPS` Win32 surfaces or trigger immediate tray rescans.
pub type SurfaceWakeFn = Arc<dyn Fn() + Send + Sync>;
/// Callback synchronizing `DockCompositorState::set_auto_hidden` when Auto-Hide is toggled at runtime.
pub type DockAutoHideSyncFn = Arc<dyn Fn(bool) + Send + Sync>;
/// Callback invoked when live Dock preference changes (`dock_icon_size_dip`, `dock_magnify_percent`,
/// `downloads_stack`, `show_recents`) require reconfiguring the Dock Win32 HWND / `HostBackdrop`.
pub type DockLayoutReconfigureFn = Arc<dyn Fn(ShellWindowLayout) + Send + Sync>;
/// Callback pushing updated `NanoMonitorPreferences` into the background `MonitorService`.
pub type MonitorPrefsSyncFn = Arc<dyn Fn(&shell_win32::NanoMonitorPreferences) + Send + Sync>;
/// Callback toggling the background `MonitorService` window-open flag and optional active tab.
pub type MonitorOpenSyncFn = Arc<dyn Fn(bool, Option<shell_ui::monitor::MonitorTab>) + Send + Sync>;
/// Callback invoked whenever persisted NanoFiles preferences change so open NanoFiles windows refresh.
pub type FilesPrefsSyncFn = Arc<dyn Fn(&shell_win32::NanoFilesPreferences) + Send + Sync>;
/// Callback invoked to open or focus a NanoFiles window at an optional initial directory path.
pub type OpenFilesFn = Arc<dyn Fn(Option<PathBuf>) + Send + Sync>;
/// Non-blocking callback invoked to open or focus NanoFiles at `dir` and select an optional item.
pub type RevealFilesFn = Arc<dyn Fn(PathBuf, Option<PathBuf>) + Send + Sync>;
pub type OpenShellFolderFn = Arc<dyn Fn(shell_win32::folder_handler::FolderOpen) -> bool + Send + Sync>;
/// Callback synchronizing NanoFiles window appearance `(dark, reduce_transparency, locale, tiled_sidebar)`.
pub type FilesAppearanceSyncFn = Arc<dyn Fn(bool, bool, UiLocale, bool) + Send + Sync>;
/// Callback invoked to open or focus the NanoSearch window with an optional pre-filled query.
pub type OpenSearchFn = Arc<dyn Fn(Option<String>) + Send + Sync>;
/// Callback pushing updated `NanoSearchPreferences` into the background `SearchEngine` and UI.
pub type SearchPrefsSyncFn = Arc<dyn Fn(&shell_win32::NanoSearchPreferences) + Send + Sync>;
/// Callback synchronizing NanoSearch window appearance `(dark, reduce_transparency, locale)`.
pub type SearchAppearanceSyncFn = Arc<dyn Fn(bool, bool, UiLocale) + Send + Sync>;
/// Callback pushing updated `NanoArchivePreferences` into the mounted NanoArchive controller.
pub type ArchivePrefsSyncFn = Arc<dyn Fn(&shell_win32::NanoArchivePreferences) + Send + Sync>;
/// Callback synchronizing NanoArchive window appearance `(dark, reduce_transparency, locale, tiled_sidebar)`.
pub type ArchiveAppearanceSyncFn = Arc<dyn Fn(bool, bool, UiLocale, bool) + Send + Sync>;
/// Callback opening NanoArchive Hub (`None`) or a specific archive path (`Some`).
pub type ArchiveOpenFn = Arc<dyn Fn(Option<PathBuf>) + Send + Sync>;
/// Callback opening the NanoArchive Compress Wizard prefilled with source paths.
pub type ArchiveCompressWizardFn = Arc<dyn Fn(Vec<PathBuf>) + Send + Sync>;
/// Callback triggering archive extraction (`path`, `mode`, `optional_dest`).
pub type ArchiveExtractFn =
    Arc<dyn Fn(PathBuf, shell_archive::ExtractMode, Option<PathBuf>) + Send + Sync>;
/// Callback triggering quick one-click compression (`sources`, `use_7z`).
pub type ArchiveQuickCompressFn = Arc<dyn Fn(Vec<PathBuf>, bool) + Send + Sync>;
/// Callback triggering archive integrity verification (`path`).
pub type ArchiveTestFn = Arc<dyn Fn(PathBuf) + Send + Sync>;
/// Multi-signal focus/uninstall target handed from Launchpad / Dock / Spotlight to NanoAppManager.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AppMgrFocusTarget {
    pub title: String,
    pub app_id: Option<String>,
    pub exe_path: Option<PathBuf>,
    pub aumid: Option<String>,
}

/// Callback opening NanoAppManager with optional `(focus_target, start_uninstall)`.
pub type AppMgrOpenFn = Arc<dyn Fn(Option<AppMgrFocusTarget>, bool) + Send + Sync>;
/// Callback pushing updated `NanoAppManagerPreferences` into the mounted NanoAppManager controller.
pub type AppMgrPrefsSyncFn = Arc<dyn Fn(&shell_win32::NanoAppManagerPreferences) + Send + Sync>;
/// Callback synchronizing NanoAppManager appearance `(dark, reduce_transparency, reduce_motion, locale, tiled_sidebar)`.
pub type AppMgrAppearanceSyncFn = Arc<dyn Fn(bool, bool, bool, UiLocale, bool) + Send + Sync>;

pub(in crate::state) type PendingDockUiItems = (
    Option<ShellWindowLayout>,
    Vec<DockItemState>,
    Vec<String>,
    Vec<String>,
    Option<String>,
);
pub(in crate::state) type AppsLauncherToggleFn = Arc<dyn Fn(Option<MonitorMetrics>) + Send + Sync>;
pub(in crate::state) type OverlayBackdropSyncFn = Arc<dyn Fn(bool) + Send + Sync>;
pub(in crate::state) type SecondaryMenuBarHandleEntry =
    (AppHandle<MenuBarState>, SurfaceWakeFn, isize);
pub(crate) type SecondaryDesktopWidgetsSurfaceEntry = (
    shell_compositor::DesktopWidgetsSurfaceWakeHandle,
    AppHandle<shell_ui::widget_renderer::DesktopWidgetsState>,
    isize,
);

/// Read-only snapshot of live desktop widget settings and Notification Center Accessory items.
#[derive(Clone, Debug, Default)]
pub struct WidgetRuntimeSummary {
    pub appearance_policy: WidgetAppearancePolicy,
    pub nc_card_style: WidgetCardStyle,
    pub show_desktop_widgets: bool,
    pub has_visible_desktop_widgets: bool,
    pub dev_mode: bool,
    pub aod_mode: bool,
    pub accessory_items: Vec<DesktopWidgetItemView>,
}

/// Actions dispatched from global hotkeys, Control Center, or Settings to `NanoShotController`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShotTriggerAction {
    Capture,
    PinClipboard,
    TogglePinsVisibility,
    RestoreClosedPin,
    OpenHistory,
    ToggleHistory,
    ClearHistory,
}

/// Pending Home Indicator wake signal emitted on `WM_MOUSEMOVE` or 28 ms seam recheck.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HomeIndicatorWakeRequest {
    pub monitor_id: isize,
    pub now_ms: u64,
}

#[derive(Default)]
pub(in crate::state) struct RuntimeCoreCallbacks {
    pub(in crate::state) tracker_refresh_cb: Mutex<Option<RefreshTrackerFn>>,
    pub(in crate::state) tray_refresh_cb: Mutex<Option<SurfaceWakeFn>>,
    pub(in crate::state) dock_wake_cb: Mutex<Option<SurfaceWakeFn>>,
    pub(in crate::state) menubar_wake_cb: Mutex<Option<SurfaceWakeFn>>,
    pub(in crate::state) recycle_bin_change_cb: Mutex<Option<SurfaceWakeFn>>,
    pub(in crate::state) dock_autohide_cb: Mutex<Option<DockAutoHideSyncFn>>,
    pub(in crate::state) dismiss_popovers_cb: Mutex<Option<SurfaceWakeFn>>,
    pub(in crate::state) apps_launcher_close_cb: Mutex<Option<SurfaceWakeFn>>,
    pub(in crate::state) apps_launcher_refresh_cb: Mutex<Option<SurfaceWakeFn>>,
    pub(in crate::state) overlay_backdrop_sync_cb: Mutex<Option<OverlayBackdropSyncFn>>,
}

#[inline]
const fn hot_corner_to_u8(action: HotCornerAction) -> u8 {
    match action {
        HotCornerAction::Off => 0,
        HotCornerAction::Launcher => 1,
        HotCornerAction::Desktop => 2,
        HotCornerAction::TaskView => 3,
        HotCornerAction::ControlCenter => 4,
        HotCornerAction::Notifications => 5,
    }
}

#[inline]
const fn hot_corner_from_u8(byte: u8) -> HotCornerAction {
    match byte {
        1 => HotCornerAction::Launcher,
        2 => HotCornerAction::Desktop,
        3 => HotCornerAction::TaskView,
        4 => HotCornerAction::ControlCenter,
        5 => HotCornerAction::Notifications,
        _ => HotCornerAction::Off,
    }
}

#[inline]
pub(in crate::state) const fn pack_hot_corners(actions: [HotCornerAction; 4]) -> u32 {
    u32::from_le_bytes([
        hot_corner_to_u8(actions[0]),
        hot_corner_to_u8(actions[1]),
        hot_corner_to_u8(actions[2]),
        hot_corner_to_u8(actions[3]),
    ])
}

#[inline]
pub(in crate::state) const fn unpack_hot_corners(packed: u32) -> [HotCornerAction; 4] {
    let bytes = packed.to_le_bytes();
    [
        hot_corner_from_u8(bytes[0]),
        hot_corner_from_u8(bytes[1]),
        hot_corner_from_u8(bytes[2]),
        hot_corner_from_u8(bytes[3]),
    ]
}

pub(in crate::state) struct RuntimeCoreFlags {
    pub(in crate::state) toast_banner_handle: Mutex<Option<AppHandle<ToastBannerState>>>,
    pub(in crate::state) volume_hud_handle: Mutex<Option<AppHandle<PopoverState>>>,
    pub(in crate::state) wpn_user_originally_disabled: AtomicBool,
    pub(in crate::state) uwp_discovery_started: AtomicBool,
    pub(in crate::state) uwp_discovery_complete: AtomicBool,
    pub(in crate::state) own_hwnds: Mutex<HashSet<isize>>,
    pub(in crate::state) locale_code: AtomicU8,
    pub(in crate::state) hot_corners_packed: AtomicU32,
    pub(in crate::state) about_pc_cache: OnceLock<AboutPcInfo>,
    pub(in crate::state) window_event_dirty: AtomicBool,
    pub(in crate::state) display_dirty: AtomicBool,
    pub(in crate::state) tray_proxy_on_demand: AtomicBool,
    pub(in crate::state) cc_floating_sheet_open: AtomicBool,
    pub(in crate::state) screenshot_yield_active: AtomicBool,
    pub(in crate::state) spotlight_hwnd: AtomicIsize,
    pub(in crate::state) toast_banner_hwnd: AtomicIsize,
    pub(in crate::state) apps_launcher_hwnd: AtomicIsize,
    pub(in crate::state) apps_launcher_open: AtomicBool,
    pub(in crate::state) apps_launcher_idle_trim_due_ms: AtomicU64,
    pub(in crate::state) desktop_widgets_hwnd: AtomicIsize,
    pub(in crate::state) genie_client_slot: Mutex<Option<crate::genie_actor::GenieActorClient>>,
    pub(in crate::state) stage_manager_slot:
        Mutex<Option<crate::os_services::stage_manager::service::StageManagerHandle>>,
}

impl RuntimeCoreFlags {
    pub(super) fn new(
        locale: UiLocale,
        tray_proxy_on_demand: bool,
        hot_corners: [HotCornerAction; 4],
    ) -> Self {
        Self {
            toast_banner_handle: Mutex::new(None),
            volume_hud_handle: Mutex::new(None),
            wpn_user_originally_disabled: AtomicBool::new(false),
            uwp_discovery_started: AtomicBool::new(false),
            uwp_discovery_complete: AtomicBool::new(false),
            own_hwnds: Mutex::new(HashSet::new()),
            locale_code: AtomicU8::new(locale.to_u8()),
            hot_corners_packed: AtomicU32::new(pack_hot_corners(hot_corners)),
            about_pc_cache: OnceLock::new(),
            window_event_dirty: AtomicBool::new(true),
            display_dirty: AtomicBool::new(false),
            tray_proxy_on_demand: AtomicBool::new(tray_proxy_on_demand),
            cc_floating_sheet_open: AtomicBool::new(false),
            screenshot_yield_active: AtomicBool::new(false),
            spotlight_hwnd: AtomicIsize::new(0),
            toast_banner_hwnd: AtomicIsize::new(0),
            apps_launcher_hwnd: AtomicIsize::new(0),
            apps_launcher_open: AtomicBool::new(false),
            apps_launcher_idle_trim_due_ms: AtomicU64::new(0),
            desktop_widgets_hwnd: AtomicIsize::new(0),
            genie_client_slot: Mutex::new(None),
            stage_manager_slot: Mutex::new(None),
        }
    }
}

pub(in crate::state) struct MotionRuntimeState {
    pub(in crate::state) motion_config: RwLock<MotionConfig>,
    pub(in crate::state) motion_config_mtime: Mutex<Option<(SystemTime, u64)>>,
    pub(in crate::state) settings_file_mtime: Mutex<Option<(SystemTime, u64)>>,
    pub(in crate::state) motion_config_watcher: Mutex<Option<DirChangeWatcher>>,
    pub(in crate::state) motion_config_watcher_inited: AtomicBool,
    pub(in crate::state) os_reduce_motion: AtomicBool,
    pub(in crate::state) os_min_animate: AtomicBool,
    pub(in crate::state) effective_reduce_motion: AtomicBool,
    pub(in crate::state) window_animations_disabled: Arc<AtomicBool>,
    pub(in crate::state) os_reduce_transparency: AtomicBool,
}

pub(in crate::state) struct HomeIndicatorRuntimeState {
    pub(in crate::state) dock_hide_progress_bits: AtomicU32,
    pub(in crate::state) home_indicator_hwnds: RwLock<HashMap<isize, isize>>,
    pub(in crate::state) last_cursor_sample_valid: AtomicBool,
    pub(in crate::state) last_cursor_sample_x: AtomicI32,
    pub(in crate::state) last_cursor_sample_y: AtomicI32,
    pub(in crate::state) last_cursor_sample_ms: AtomicU64,
    pub(in crate::state) pending_home_indicator_wake: Mutex<Option<HomeIndicatorWakeRequest>>,
    pub(in crate::state) autohide_wake: Arc<(Mutex<bool>, Condvar)>,
}

impl Default for HomeIndicatorRuntimeState {
    fn default() -> Self {
        Self {
            dock_hide_progress_bits: AtomicU32::new(0.0f32.to_bits()),
            home_indicator_hwnds: RwLock::new(HashMap::new()),
            last_cursor_sample_valid: AtomicBool::new(false),
            last_cursor_sample_x: AtomicI32::new(0),
            last_cursor_sample_y: AtomicI32::new(0),
            last_cursor_sample_ms: AtomicU64::new(0),
            pending_home_indicator_wake: Mutex::new(None),
            autohide_wake: Arc::new((Mutex::new(false), Condvar::new())),
        }
    }
}

pub(in crate::state) struct DockSurfaceMetricsState {
    pub(in crate::state) dock_window_pos_x_px: AtomicI32,
    pub(in crate::state) dock_window_pos_y_px: AtomicI32,
    pub(in crate::state) dock_anim_x_min_bits: AtomicU32,
    pub(in crate::state) dock_anim_x_max_bits: AtomicU32,
    pub(in crate::state) dock_anim_valid: AtomicBool,
    pub(in crate::state) dock_click_through_applied: AtomicBool,
}

impl DockSurfaceMetricsState {
    pub(super) fn new(dock_pos_px: (i32, i32)) -> Self {
        Self {
            dock_window_pos_x_px: AtomicI32::new(dock_pos_px.0),
            dock_window_pos_y_px: AtomicI32::new(dock_pos_px.1),
            dock_anim_x_min_bits: AtomicU32::new(0),
            dock_anim_x_max_bits: AtomicU32::new(0),
            dock_anim_valid: AtomicBool::new(false),
            dock_click_through_applied: AtomicBool::new(false),
        }
    }
}

#[derive(Default)]
pub(in crate::state) struct DockDragRuntimeState {
    pub(in crate::state) dock_long_press_consumed: AtomicBool,
    pub(in crate::state) dock_drag_capture_handle: Mutex<Option<DockDragCaptureHandle>>,
    pub(in crate::state) dock_drag_active: AtomicBool,
    pub(in crate::state) dock_drag_click_suppressed: AtomicBool,
}

#[derive(Default)]
pub(in crate::state) struct DockClickGuardState {
    pub(in crate::state) last_dock_activated_app: Mutex<Option<String>>,
    pub(in crate::state) pending_dock_press: Mutex<Option<DockPressSnapshot>>,
    pub(in crate::state) last_known_main_windows:
        RwLock<crate::os_services::app_activator::MainWindowMemory>,
    pub(in crate::state) pending_launch_guard:
        Mutex<crate::os_services::app_activator::PendingLaunchGuard>,
    pub(in crate::state) tray_single_click_hijacked: Mutex<HashSet<String>>,
    pub(in crate::state) middle_click_debounce:
        Mutex<crate::os_services::app_activator::MiddleClickDebounceGuard>,
    pub(in crate::state) launch_tx: crate::os_services::launch_tx::LaunchTransactionManager,
}

#[derive(Default)]
pub(in crate::state) struct DockAttentionState {
    pub(in crate::state) flash_debounce_ms: Mutex<HashMap<String, u64>>,
    pub(in crate::state) dock_attention_peek_until_ms: AtomicU64,
    pub(in crate::state) pending_bounce_apps: Mutex<HashSet<String>>,
}

#[derive(Default)]
pub(in crate::state) struct WindowPreview {
    pub(in crate::state) pixels: rune::Pixels,
    pub(in crate::state) retry_at: Option<std::time::Instant>,
}

/// Cached last-visible main window thumbnail kept across close-to-tray (`SW_HIDE`) / window
/// destroy while the owning application stays resident in the background.
#[derive(Clone, Default)]
pub(crate) struct ClosedAppPreview {
    pub(crate) hwnd: isize,
    pub(crate) title: String,
    pub(crate) pixels: rune::Pixels,
}

pub(in crate::state) struct WindowFanRuntimeState {
    pub(in crate::state) previews: Mutex<HashMap<isize, WindowPreview>>,
    pub(in crate::state) app_previews: Mutex<HashMap<String, ClosedAppPreview>>,
    pub(in crate::state) active_bg_preview: Mutex<Option<(isize, String)>>,
    pub(in crate::state) window_fan_machine: Mutex<WindowFanHoverMachine>,
    pub(in crate::state) fan_request_id: AtomicU64,
}

impl Default for WindowFanRuntimeState {
    fn default() -> Self {
        Self {
            window_fan_machine: Mutex::new(WindowFanHoverMachine::new()),
            previews: Mutex::default(),
            app_previews: Mutex::default(),
            active_bg_preview: Mutex::default(),
            fan_request_id: AtomicU64::new(0),
        }
    }
}

#[derive(Default)]
pub(in crate::state) struct WorkareaRuntimeState {
    pub(in crate::state) tray_covering_windows: RwLock<HashMap<isize, isize>>,
    pub(in crate::state) post_frame0_handoff_done: AtomicBool,
    pub(in crate::state) enforce_menubar_workarea: AtomicBool,
    pub(in crate::state) hide_native_taskbars: AtomicBool,
    pub(in crate::state) workarea_topology_epoch: AtomicU64,
    pub(in crate::state) last_applied_workarea_sig: Mutex<Option<WorkAreaTopologySig>>,
    pub(in crate::state) workarea_stop_flag: Mutex<Option<Arc<AtomicBool>>>,
    pub(in crate::state) workarea_setup_thread: Mutex<Option<std::thread::JoinHandle<()>>>,
}

pub(in crate::state) struct MonitorTrackingState {
    pub(in crate::state) monitor_topology: RwLock<MonitorTopology>,
    pub(in crate::state) fullscreen_monitors: RwLock<Vec<isize>>,
    pub(in crate::state) monitor_window_modes: RwLock<HashMap<isize, MonitorWindowMode>>,
    pub(in crate::state) multi_monitor_reconcile_due_ms: AtomicU64,
    pub(in crate::state) raw_mouse_dy_handle: Mutex<Option<Arc<AtomicI32>>>,
    pub(in crate::state) raw_mouse_abs_handle: Mutex<Option<Arc<AtomicBool>>>,
}

impl MonitorTrackingState {
    pub(super) fn new(initial_topology: MonitorTopology) -> Self {
        Self {
            monitor_topology: RwLock::new(initial_topology),
            fullscreen_monitors: RwLock::new(Vec::new()),
            monitor_window_modes: RwLock::new(HashMap::new()),
            multi_monitor_reconcile_due_ms: AtomicU64::new(0),
            raw_mouse_dy_handle: Mutex::new(None),
            raw_mouse_abs_handle: Mutex::new(None),
        }
    }
}

/// Shared runtime hub connecting all Rune shell windows (`menubar` + per-monitor secondary
/// MenuBars, singleton migrating `dock`, `popover`, `spotlight`, `apps_launcher`, `volume_hud`)
/// and Win32 backend services.
pub struct ShellRuntime {
    pub(in crate::state) layout: RwLock<ShellWindowLayout>,
    pub(in crate::state) primary_monitor_id: AtomicIsize,
    pub(in crate::state) active_dock_monitor: AtomicIsize,
    pub(in crate::state) active_focus_monitor: AtomicIsize,
    pub(in crate::state) active_dock_layout: RwLock<ShellWindowLayout>,
    pub(in crate::state) monitor_tracking: MonitorTrackingState,
    pub(in crate::state) workarea_state: WorkareaRuntimeState,
    pub(crate) workarea_setup_in_flight: AtomicBool,
    pub(crate) workarea_setup_dirty: AtomicBool,
    pub(in crate::state) shell_quitting: Arc<AtomicBool>,
    pub is_headless: bool,
    pub icon_store: Arc<UiIconStore>,

    pub menubar_handle: AppHandle<MenuBarState>,
    pub(crate) finder: crate::os_services::finder::FinderServices,
    pub dock_handle: AppHandle<DockState>,
    pub popover_handle: AppHandle<PopoverState>,
    pub spotlight_handle: AppHandle<SpotlightState>,

    pub dock_entries: RwLock<Vec<DockAppEntry>>,
    pub tray_entries: RwLock<Vec<TrayIconEntry>>,
    pub tray_screen_rects: RwLock<TrayScreenRectMap>,
    pub(in crate::state) tray_tracker_rects: Mutex<Option<Arc<RwLock<TrayScreenRectMap>>>>,
    pub tray_layout_store: Mutex<TrayLayoutStore>,
    pub pin_store: Mutex<PinStore>,
    pub recent_store: Mutex<RecentAppStore>,
    pub icon_override_store: Mutex<IconOverrideStore>,
    pub apps_recent_store: Mutex<AppsRecentStore>,
    pub settings_store: Mutex<ShellSettingsStore>,
    pub widget_gallery:OnceLock<AppHandle<shell_ui::popover::gallery_window::Gallery>>,
    pub add_apps_dialog: OnceLock<AppHandle<shell_ui::add_apps_dialog::AddAppsDialogState>>,
    pub onboarding_window: OnceLock<AppHandle<shell_ui::onboarding::OnboardingState>>,
    pub settings_window: OnceLock<AppHandle<shell_ui::settings_window::SettingsState>>,
    pub monitor_window: OnceLock<AppHandle<shell_ui::monitor::NanoMonitorState>>,
    pub monitor_service_ctrl: OnceLock<Arc<dyn std::any::Any + Send + Sync>>,
    pub monitor_authorization: Mutex<shell_ui::monitor::AdminAuthorization>,
    pub monitor_prefs_sync_cb: OnceLock<MonitorPrefsSyncFn>,
    pub monitor_open_sync_cb: OnceLock<MonitorOpenSyncFn>,
    pub monitor_shutdown_cb: OnceLock<SurfaceWakeFn>,
    pub search_window: OnceLock<AppHandle<shell_ui::search::NanoSearchState>>,
    pub search_engine: Arc<OnceLock<Arc<shell_search::service::SearchEngine>>>,
    pub search_ready_cb: OnceLock<SurfaceWakeFn>,
    pub open_search_cb: OnceLock<OpenSearchFn>,
    pub search_prefs_sync_cb: OnceLock<SearchPrefsSyncFn>,
    pub search_appearance_sync_cb: OnceLock<SearchAppearanceSyncFn>,
    pub search_accelerate_files: Arc<AtomicBool>,
    pub shortcut_reload_cb: OnceLock<SurfaceWakeFn>,
    pub shortcut_statuses_cb: OnceLock<
        Arc<
            dyn Fn() -> [shell_ui::settings_window::ShortcutStatus;
                    shell_win32::SHORTCUT_ACTION_COUNT]
                + Send
                + Sync,
        >,
    >,
    pub shortcut_recording_cb: OnceLock<Arc<dyn Fn(Option<usize>) + Send + Sync>>,
    pub files_visits: Mutex<Option<Vec<String>>>,
    pub monitor_windows: Arc<Mutex<HashMap<isize, AppHandle<shell_ui::monitor::NanoMonitorState>>>>,
    pub settings_windows: Mutex<HashMap<isize, AppHandle<shell_ui::settings_window::SettingsState>>>,
    pub new_settings_cb: OnceLock<Arc<dyn Fn(Option<usize>) + Send + Sync>>,
    pub new_monitor_cb: OnceLock<Arc<dyn Fn(Option<shell_ui::monitor::MonitorTab>) + Send + Sync>>,
    pub files_prefs_sync_cb: OnceLock<FilesPrefsSyncFn>,
    pub files_archive_enabled_sync_cb: OnceLock<Arc<dyn Fn(bool) + Send + Sync>>,
    pub files_appearance_sync_cb: OnceLock<FilesAppearanceSyncFn>,
    pub open_files_cb: OnceLock<OpenFilesFn>,
    pub open_new_files_cb: OnceLock<OpenFilesFn>,
    pub reveal_files_cb: OnceLock<RevealFilesFn>,
    pub open_shell_folder_cb: OnceLock<OpenShellFolderFn>,
    pub archive_prefs_sync_cb: OnceLock<ArchivePrefsSyncFn>,
    pub archive_appearance_sync_cb: OnceLock<ArchiveAppearanceSyncFn>,
    pub archive_open_cb: OnceLock<ArchiveOpenFn>,
    pub archive_smart_extract_cb: OnceLock<Arc<dyn Fn(PathBuf) + Send + Sync>>,
    pub archive_compress_wizard_cb: OnceLock<ArchiveCompressWizardFn>,
    pub archive_extract_cb: OnceLock<ArchiveExtractFn>,
    pub archive_quick_compress_cb: OnceLock<ArchiveQuickCompressFn>,
    pub archive_test_cb: OnceLock<ArchiveTestFn>,
    pub archive_shutdown_cb: OnceLock<SurfaceWakeFn>,
    pub archive_ipc_server: Mutex<Option<Arc<dyn std::any::Any + Send + Sync>>>,
    pub appmgr_open_cb: OnceLock<AppMgrOpenFn>,
    pub appmgr_prefs_sync_cb: OnceLock<AppMgrPrefsSyncFn>,
    pub appmgr_appearance_sync_cb: OnceLock<AppMgrAppearanceSyncFn>,
    pub appmgr_shutdown_cb: OnceLock<SurfaceWakeFn>,
    pub shot_trigger_cb: OnceLock<Arc<dyn Fn(ShotTriggerAction) + Send + Sync>>,
    pub shot_prefs_changed_cb:
        OnceLock<Arc<dyn Fn(shell_win32::NanoShotPreferences) + Send + Sync>>,
    pub shot_appearance_sync_cb: OnceLock<SurfaceWakeFn>,
    pub shot_toast_click_cb: OnceLock<Arc<dyn Fn(u32) -> bool + Send + Sync>>,
    pub radial_backdrop_sync_cb: OnceLock<Arc<dyn Fn(bool) + Send + Sync>>,
    pub surface_style_sync_cb:
        OnceLock<Arc<dyn Fn(shell_ui::GlobalSurfaceStyle) + Send + Sync>>,
    pub radial_menu_controller: OnceLock<Arc<dyn std::any::Any + Send + Sync>>,
    pub spotlight_hotkey_chord: RwLock<String>,
    pub notification_service_sync: OnceLock<SurfaceWakeFn>,
    pub refresh_service_panels: OnceLock<SurfaceWakeFn>,
    pub populate_empty_desktop: OnceLock<SurfaceWakeFn>,
    pub dock_screenshot_sync: OnceLock<Arc<dyn Fn(bool) + Send + Sync>>,
    pub taskbar_visibility_sync: OnceLock<Arc<dyn Fn(bool) + Send + Sync>>,
    pub spotlight_indexer: Option<SpotlightIndexer>,
    pub(in crate::state) apps_launcher_handle: Mutex<Option<AppHandle<AppsLauncherState>>>,
    pub(in crate::state) apps_launcher_toggle_cb: Mutex<Option<AppsLauncherToggleFn>>,
    pub(in crate::state) start_menu_toggle_cb: Mutex<Option<AppsLauncherToggleFn>>,
    pub(in crate::state) wpn_notifications:
        RwLock<HashMap<u32, crate::os_services::wpn::WpnNotification>>,
    pub(in crate::state) secondary_menubar_handles:
        RwLock<HashMap<isize, SecondaryMenuBarHandleEntry>>,
    pub(in crate::state) window_fan: WindowFanRuntimeState,
    pub(in crate::state) raw_tracker_apps: RwLock<Vec<DockAppEntry>>,
    pub(in crate::state) prev_unpinned_running: Mutex<HashMap<String, DockAppEntry>>,

    pub last_system_status: RwLock<SystemStatus>,
    pub last_battery_sample: RwLock<Option<crate::os_services::PowerMeterSample>>,
    pub last_media_status: RwLock<MediaStatus>,
    pub last_recycle_status: RwLock<RecycleBinStatus>,
    pub last_wifi_status: RwLock<WifiStatus>,
    pub last_network_status: RwLock<crate::os_services::NetworkStatusSnapshot>,
    pub last_ethernet_status: RwLock<crate::os_services::EthernetStatusSnapshot>,
    pub last_wifi_networks: RwLock<Vec<crate::os_services::WifiNetworkEntry>>,
    pub last_wifi_radio_on: AtomicBool,
    pub last_bluetooth_status: RwLock<crate::os_services::BluetoothStatusSnapshot>,
    pub last_bluetooth_devices: RwLock<crate::os_services::BluetoothDevicesSnapshot>,
    pub last_bluetooth_nearby: RwLock<Vec<crate::os_services::BluetoothDeviceEntry>>,
    pub cc_wifi_scanning: AtomicBool,
    pub cc_bt_scanning_nearby: AtomicBool,
    pub cc_wifi_connecting_ssid: RwLock<Option<String>>,
    pub cc_wifi_status_error: RwLock<Option<String>>,
    pub cc_wired_permission_hint: RwLock<Option<String>>,
    pub cc_bt_status_hint: RwLock<Option<String>>,
    pub cc_bt_connecting_ids: RwLock<HashSet<String>>,
    pub last_audio_outputs: RwLock<Vec<crate::os_services::AudioOutputDevice>>,
    pub last_night_light: RwLock<Option<bool>>,
    pub last_energy_saver: RwLock<Option<bool>>,
    pub last_hotspot: RwLock<crate::os_services::HotspotStatusSnapshot>,
    pub last_notifications: RwLock<crate::os_services::SystemNotificationsSnapshot>,
    pub nc_collapsed_groups: RwLock<Vec<String>>,
    pub(in crate::state) nc_icon_warm_busy: AtomicBool,
    pub last_media_playback: RwLock<crate::os_services::MediaPlaybackSnapshot>,
    pub last_personalize: RwLock<crate::os_services::PersonalizeSnapshot>,
    pub discovered_uwp_apps: RwLock<Vec<crate::os_services::AppLaunchEntry>>,
    pub(in crate::state) os_services_hub: Mutex<Option<Arc<crate::os_services::OsServicesHub>>>,
    pub last_brightness: AtomicU8,
    pub cc_sound_outputs_expanded: AtomicBool,
    pub cc_active_hmonitor: AtomicIsize,

    /// Currently focused real external (non-shell) foreground HWND (`0` when Desktop/taskbar focused).
    pub active_foreground_hwnd: AtomicIsize,
    pub(in crate::state) dock_progress_sample: Mutex<crate::state::dock::ProgressSample>,
    /// Last known real external (non-shell) foreground HWND (kept separately from Desktop focus).
    pub last_target_hwnd: AtomicIsize,
    /// Live top MenuBar window `HWND` (registered on window creation).
    pub menubar_hwnd: AtomicIsize,
    /// Live bottom Dock window `HWND` (registered on window creation).
    pub dock_hwnd: AtomicIsize,

    /// Always Auto-Hide preference (persisted in `ShellSettingsStore`) and live Dock dodge/peek state.
    pub dock_auto_hide_enabled: AtomicBool,
    pub dock_currently_hidden: AtomicBool,
    /// Live read-only Smart Dodge state (`true` when a primary-monitor window is maximized,
    /// fullscreen, or overlaps the resting bottom Dock safe zone).
    pub dock_dodge_active: AtomicBool,
    /// Live Bottom-Edge Peek state (`true` while cursor dwell or open Dock popover holds Dock up).
    pub dock_peek_active: AtomicBool,
    /// Lock-free popover open indicators synced by `PopoverController`.
    #[allow(dead_code)]
    pub popover_open: AtomicBool,
    pub dock_popover_open: AtomicBool,
    pub is_control_center_open: Arc<AtomicBool>,
    pub is_network_menu_open: AtomicBool,
    pub is_notification_center_open: AtomicBool,
    pub is_battery_popover_open: AtomicBool,
    pub is_ime_popover_open: AtomicBool,
    pub is_window_fan_open: AtomicBool,
    /// Monotonic deadline (ms) for debounced tray-tooltip GPU release (`0` = none scheduled).
    pub tooltip_release_deadline_ms: AtomicU64,
    /// Shared lock-free Dock hit regions read directly by `WM_NCHITTEST` and the autohide poller.
    pub dock_hit_regions: InteractiveHitRegions,
    pub(in crate::state) dock_surface: DockSurfaceMetricsState,
    /// Coalescing flags preventing background threads from flooding Rune's `WakeEvent::App`.
    pub status_ui_pending: AtomicBool,
    pub cc_ui_pending: AtomicBool,
    pub dock_ui_pending: AtomicBool,
    pub tooltip_release_ui_pending: AtomicBool,
    pub(in crate::state) media_refresh_requested: AtomicBool,
    pub(in crate::state) status_wake: Arc<(Mutex<bool>, Condvar)>,
    pub(in crate::state) pending_ui_dock_items: Mutex<Option<PendingDockUiItems>>,
    pub(in crate::state) last_tray_ui_sig: Mutex<Option<Vec<TrayUiSlotSig>>>,
    /// Live fullscreen suspension state (`true` while MenuBar + Dock are hidden for fullscreen).
    pub fullscreen_active: AtomicBool,
    /// Live desktop icon visibility state.
    pub desktop_icons_visible: AtomicBool,
    /// Set when `--hide-desktop-icons` was explicitly passed on the CLI.
    pub(in crate::state) cli_hide_desktop_icons: AtomicBool,

    pub(in crate::state) core_callbacks: RuntimeCoreCallbacks,
    pub(in crate::state) tray_local_layout_sync_cb: Mutex<Option<TrayLocalLayoutSyncFn>>,
    pub(in crate::state) tray_click_notify_cb: Mutex<Option<TrayClickNotifyFn>>,
    pub(in crate::state) dock_layout_reconfigure_cb: Mutex<Option<DockLayoutReconfigureFn>>,

    /// 3-tier `MotionConfig` (`%APPDATA%\rune-mac-shell\motion_config.json`) + event-driven
    /// directory change watcher (zero `fs::metadata` I/O while idle), shared with `settings.json`.
    pub(in crate::state) motion_state: MotionRuntimeState,
    pub(in crate::state) show_recents: AtomicBool,
    pub(in crate::state) downloads_stack: AtomicBool,
    pub(in crate::state) downloads_folder: RwLock<Option<String>>,
    pub(in crate::state) icon_tiles: AtomicBool,
    pub(in crate::state) show_apps_launcher: AtomicBool,
    pub(in crate::state) separate_spaces: AtomicBool,
    pub(crate) dock_all_displays: AtomicBool,
    pub(in crate::state) dock_position: RwLock<DockEdge>,
    pub(in crate::state) dock_icon_size_dip: AtomicU32,
    pub(in crate::state) dock_magnify_percent: AtomicU32,
    pub(in crate::state) use_dark_running_dots: AtomicBool,
    pub(in crate::state) menubar_light_wallpaper: AtomicBool,
    pub(in crate::state) dock_attention: DockAttentionState,
    pub do_not_disturb: AtomicBool,
    pub dodge_maximized_enabled: AtomicBool,
    pub option_alt_held: AtomicBool,
    pub popover_hwnd: AtomicIsize,
    pub center_mist_hwnd: AtomicIsize,
    pub volume_hud_hwnd: AtomicIsize,
    pub menubar_popover_open: AtomicBool,
    pub(in crate::state) dock_drag: DockDragRuntimeState,
    pub(in crate::state) dock_pill_height_dip_bits: Arc<AtomicU32>,
    pub(in crate::state) dock_live_hit: Arc<RwLock<Option<DockLiveHitSnapshot>>>,
    pub(in crate::state) window_seq_tracker: Mutex<DockWindowSeqTracker>,
    pub(in crate::state) menu_session: Mutex<MenuSessionFsm>,
    pub(in crate::state) volume_override: Mutex<VolumeOverrideTracker>,
    pub(in crate::state) badge_seen: Mutex<BadgeSeenStore>,
    pub(in crate::state) latest_toasts: RwLock<Vec<ActionCenterToast>>,
    pub(in crate::state) latest_wpn_badges:
        RwLock<Vec<crate::os_services::wpn::wpndb::ActionCenterBadge>>,
    pub(in crate::state) dock_badges_enabled: AtomicBool,
    pub(in crate::state) genie_enabled: AtomicBool,
    pub(in crate::state) click_guards: DockClickGuardState,
    pub(in crate::state) core_flags: RuntimeCoreFlags,
    pub(in crate::state) home_indicator: HomeIndicatorRuntimeState,
    pub(crate) widget_summary: RwLock<WidgetRuntimeSummary>,
    pub(crate) desktop_widgets_ctrl: Mutex<Option<Weak<dyn std::any::Any + Send + Sync>>>,
    pub(crate) desktop_widgets_surface_wake:
        OnceLock<shell_compositor::DesktopWidgetsSurfaceWakeHandle>,
    pub(crate) desktop_widgets_handle:
        OnceLock<AppHandle<shell_ui::widget_renderer::DesktopWidgetsState>>,
    pub(crate) secondary_desktop_widgets_surfaces:
        RwLock<HashMap<isize, SecondaryDesktopWidgetsSurfaceEntry>>,
}
