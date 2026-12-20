//! Background update checker, Liquid Glass Toast reminder dispatcher, and Settings UI bridge.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use shell_ui::{ToastBannerInput, ToastPresentationPolicy, UiLocale};

use crate::popovers::ToastBannerController;
use crate::state::ShellRuntime;

use super::client::{download_verified_asset, fetch_latest_manifest, updates_cache_dir};
use super::installer::{detect_install_mode, spawn_verified_update};
use super::model::{
    AvailableUpdate, CURRENT_VERSION, RELEASES_PAGE_URL, SemVer, UpdateStatus,
};

/// NanoDock-vostin is an unofficial modified build: it never queries, downloads or installs
/// official releases. Set to `false` to restore the upstream updater behaviour.
const NANODOCK_VOSTIN_UPDATES_DISABLED: bool = true;

const STARTUP_CHECK_DELAY_SECS: u64 = 18;
const PERIODIC_CHECK_INTERVAL_SECS: u64 = 12 * 60 * 60;
const SETTINGS_PAGE_ABOUT: usize = 7;

const UPDATE_TOAST_AUMID: &str = "rune.nanodock.updater";
const UPDATE_TOAST_TAG: &str = "nanodock-update-available";
const UPDATE_TOAST_ID_BASE: u32 = 0x5200_0001;

static NEXT_UPDATE_TOAST_ID: AtomicU32 = AtomicU32::new(UPDATE_TOAST_ID_BASE);
static UPDATER_STATE: OnceLock<Mutex<UpdaterCoordinator>> = OnceLock::new();
static TOAST_CONTROLLER_SLOT: OnceLock<Mutex<Option<Arc<Mutex<ToastBannerController>>>>> =
    OnceLock::new();
static BACKGROUND_STARTED: AtomicBool = AtomicBool::new(false);

#[derive(Default)]
struct UpdaterCoordinator {
    status: UpdateStatus,
    reminded_version: Option<String>,
    active_toast_id: Option<u32>,
}

fn coordinator() -> &'static Mutex<UpdaterCoordinator> {
    UPDATER_STATE.get_or_init(|| Mutex::new(UpdaterCoordinator::default()))
}

fn toast_slot() -> &'static Mutex<Option<Arc<Mutex<ToastBannerController>>>> {
    TOAST_CONTROLLER_SLOT.get_or_init(|| Mutex::new(None))
}

fn allocate_update_toast_id() -> u32 {
    let raw = NEXT_UPDATE_TOAST_ID.fetch_add(1, Ordering::Relaxed);
    if raw < UPDATE_TOAST_ID_BASE {
        UPDATE_TOAST_ID_BASE
    } else {
        raw
    }
}

/// Returns a snapshot of the current [`UpdateStatus`] for Settings → About rendering.
pub fn current_status() -> UpdateStatus {
    coordinator()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .status
        .clone()
}

/// Registers status-provider and toast-click hooks with [`crate::state`] so `settings_window`
/// and `toast_banner` remain decoupled from the updater binary module.
pub fn register_runtime_hooks() {
    crate::state::register_updater_hooks(ui_status_snapshot, try_handle_update_toast_click);
}

fn ui_status_snapshot(locale: UiLocale) -> (String, bool, bool) {
    let status = current_status();
    let summary = status.summary_text(locale);
    let has_available = status.available_update().is_some();
    let is_error = matches!(status, UpdateStatus::Error { .. });
    (summary, has_available, is_error)
}

/// Starts the delayed background update checker thread (idempotent, skipped in headless mode).
pub fn start_background_updater(
    runtime: &Arc<ShellRuntime>,
    toast_controller: Option<Arc<Mutex<ToastBannerController>>>,
    stop_flag: Arc<AtomicBool>,
) {
    register_runtime_hooks();
    if let Ok(mut slot) = toast_slot().lock() {
        *slot = toast_controller;
    }
    if runtime.is_headless {
        return;
    }
    // NanoDock-vostin: no background update checks.
    if NANODOCK_VOSTIN_UPDATES_DISABLED {
        return;
    }
    if BACKGROUND_STARTED.swap(true, Ordering::AcqRel) {
        return;
    }

    let rt = Arc::clone(runtime);
    let _ = std::thread::Builder::new()
        .name("nanodock-updater".into())
        .spawn(move || {
            if sleep_interruptible(&stop_flag, Duration::from_secs(STARTUP_CHECK_DELAY_SECS)) {
                return;
            }
            loop {
                if stop_flag.load(Ordering::Acquire) {
                    return;
                }
                if is_auto_check_enabled(&rt) {
                    run_check(&rt, false);
                }
                if sleep_interruptible(
                    &stop_flag,
                    Duration::from_secs(PERIODIC_CHECK_INTERVAL_SECS),
                ) {
                    return;
                }
            }
        });
}

fn sleep_interruptible(stop_flag: &AtomicBool, total: Duration) -> bool {
    let step = Duration::from_millis(500);
    let mut elapsed = Duration::ZERO;
    while elapsed < total {
        if stop_flag.load(Ordering::Acquire) {
            return true;
        }
        let remain = total.saturating_sub(elapsed);
        std::thread::sleep(remain.min(step));
        elapsed = elapsed.saturating_add(step);
    }
    stop_flag.load(Ordering::Acquire)
}

fn is_auto_check_enabled(runtime: &ShellRuntime) -> bool {
    runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .preferences
        .auto_check_updates
}

fn skipped_version(runtime: &ShellRuntime) -> String {
    runtime
        .settings_store
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .settings()
        .preferences
        .skipped_update_version
        .trim()
        .trim_start_matches('v')
        .to_owned()
}

/// Triggers an immediate manual update check from Settings → About.
pub fn check_for_updates_manual(runtime: &Arc<ShellRuntime>) {
    register_runtime_hooks();
    // NanoDock-vostin: no network request; only show an explanation.
    if NANODOCK_VOSTIN_UPDATES_DISABLED {
        set_status_and_refresh(runtime, UpdateStatus::Disabled);
        return;
    }
    {
        let guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
        if guard.status.is_busy() {
            return;
        }
    }
    let rt = Arc::clone(runtime);
    let _ = std::thread::Builder::new()
        .name("nanodock-update-check".into())
        .spawn(move || {
            run_check(&rt, true);
        });
}

fn set_status_and_refresh(runtime: &ShellRuntime, status: UpdateStatus) {
    {
        let mut guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
        guard.status = status;
    }
    runtime.refresh_settings_window();
}

pub(crate) fn should_notify_for_version(
    available_version: &str,
    skipped_ver: &str,
    already_reminded: Option<&str>,
    is_manual: bool,
) -> bool {
    if is_manual {
        return false;
    }
    let clean = available_version.trim().trim_start_matches('v');
    let skipped = skipped_ver.trim().trim_start_matches('v');
    if !skipped.is_empty() && clean.eq_ignore_ascii_case(skipped) {
        return false;
    }
    !already_reminded.is_some_and(|r| r.eq_ignore_ascii_case(clean))
}

fn run_check(runtime: &ShellRuntime, manual: bool) {
    let previous_available = {
        let mut guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
        if guard.status.is_busy() {
            return;
        }
        let prev = guard.status.available_update().cloned();
        if manual {
            guard.status = UpdateStatus::Checking;
        }
        prev
    };
    if manual {
        runtime.refresh_settings_window();
    }

    match fetch_latest_manifest() {
        Ok(manifest) => {
            let Some(current) = SemVer::parse(CURRENT_VERSION) else {
                set_status_and_refresh(
                    runtime,
                    UpdateStatus::UpToDate {
                        checked_version: CURRENT_VERSION.to_owned(),
                    },
                );
                return;
            };
            let Some(remote) = SemVer::parse(&manifest.version) else {
                if manual {
                    set_status_and_refresh(
                        runtime,
                        UpdateStatus::Error {
                            message: format!("invalid remote version `{}`", manifest.version),
                            last_available: previous_available,
                        },
                    );
                }
                return;
            };

            if remote.is_newer_than(&current) {
                let mode = detect_install_mode();
                let available = AvailableUpdate::from_manifest(manifest, mode);
                let skipped = skipped_version(runtime);
                let mut should_toast = false;
                {
                    let mut guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
                    if should_notify_for_version(
                        &available.version,
                        &skipped,
                        guard.reminded_version.as_deref(),
                        manual,
                    ) {
                        guard.reminded_version = Some(available.version.clone());
                        should_toast = true;
                    }
                    // For silent background checks, still surface the available version in Settings
                    // unless the user explicitly skipped it.
                    if manual
                        || skipped.is_empty()
                        || !available.version.eq_ignore_ascii_case(&skipped)
                    {
                        guard.status = UpdateStatus::Available(available.clone());
                    } else {
                        guard.status = UpdateStatus::UpToDate {
                            checked_version: CURRENT_VERSION.to_owned(),
                        };
                    }
                }
                runtime.refresh_settings_window();
                if should_toast {
                    show_update_reminder_toast(runtime, &available);
                }
            } else {
                set_status_and_refresh(
                    runtime,
                    UpdateStatus::UpToDate {
                        checked_version: CURRENT_VERSION.to_owned(),
                    },
                );
            }
        }
        Err(err) => {
            shell_win32::log_warn(format!("updater check failed: {err}"));
            if manual {
                set_status_and_refresh(
                    runtime,
                    UpdateStatus::Error {
                        message: err,
                        last_available: previous_available,
                    },
                );
            }
        }
    }
}

/// Downloads the verified update package for the currently available version and launches it.
pub fn download_and_install_update(runtime: &Arc<ShellRuntime>) -> Result<(), String> {
    let available = {
        let mut guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
        if guard.status.is_busy() {
            return Ok(());
        }
        let Some(avail) = guard.status.available_update().cloned() else {
            return Err("no available update to download".into());
        };
        if !avail.has_verified_package() {
            let url = avail.release_url.clone();
            drop(guard);
            let _ = shell_win32::open_settings_uri(&url);
            return Ok(());
        }
        guard.status = UpdateStatus::Downloading {
            update: avail.clone(),
            percent: 0,
        };
        avail
    };
    runtime.refresh_settings_window();

    let rt = Arc::clone(runtime);
    let _ = std::thread::Builder::new()
        .name("nanodock-update-download".into())
        .spawn(move || {
            let Some(asset) = available.asset.clone() else {
                set_status_and_refresh(
                    &rt,
                    UpdateStatus::Error {
                        message: "missing release asset".into(),
                        last_available: Some(available),
                    },
                );
                return;
            };
            let dest_dir = match updates_cache_dir() {
                Ok(dir) => dir,
                Err(err) => {
                    set_status_and_refresh(
                        &rt,
                        UpdateStatus::Error {
                            message: err,
                            last_available: Some(available),
                        },
                    );
                    return;
                }
            };

            let progress_rt = Arc::clone(&rt);
            let progress_avail = available.clone();
            let downloaded = download_verified_asset(&asset, &dest_dir, move |pct| {
                set_status_and_refresh(
                    &progress_rt,
                    UpdateStatus::Downloading {
                        update: progress_avail.clone(),
                        percent: pct,
                    },
                );
            });

            let staged_path = match downloaded {
                Ok(path) => path,
                Err(err) => {
                    shell_win32::log_warn(format!("updater download failed: {err}"));
                    set_status_and_refresh(
                        &rt,
                        UpdateStatus::Error {
                            message: err,
                            last_available: Some(available),
                        },
                    );
                    return;
                }
            };

            set_status_and_refresh(
                &rt,
                UpdateStatus::Verifying {
                    update: available.clone(),
                },
            );

            match spawn_verified_update(&available, &staged_path) {
                Ok(()) => {
                    set_status_and_refresh(
                        &rt,
                        UpdateStatus::Installing {
                            version: available.version.clone(),
                            staged_path,
                        },
                    );
                    std::thread::sleep(Duration::from_millis(250));
                    rt.quit_shell();
                }
                Err(err) => {
                    shell_win32::log_warn(format!("updater launch failed: {err}"));
                    set_status_and_refresh(
                        &rt,
                        UpdateStatus::Error {
                            message: err,
                            last_available: Some(available),
                        },
                    );
                }
            }
        });

    Ok(())
}

/// Persists the currently available version as skipped so future background reminders stay silent.
pub fn skip_available_version(runtime: &ShellRuntime) -> Result<(), String> {
    let version = {
        let mut guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
        let Some(avail) = guard.status.available_update().cloned() else {
            return Ok(());
        };
        guard.reminded_version = Some(avail.version.clone());
        guard.status = UpdateStatus::UpToDate {
            checked_version: CURRENT_VERSION.to_owned(),
        };
        avail.version
    };

    {
        let mut store = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let mut cfg = store.settings().clone();
        cfg.preferences.skipped_update_version = version;
        store.update(cfg).map_err(|e| e.to_string())?;
    }
    runtime.record_self_settings_write();
    runtime.refresh_settings_window();
    Ok(())
}

/// Opens either the available release's tag page or the general GitHub Releases page.
pub fn open_release_page() {
    let url = {
        let guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
        guard
            .status
            .available_update()
            .map(|u| u.release_url.clone())
            .filter(|u| !u.is_empty())
            .unwrap_or_else(|| RELEASES_PAGE_URL.to_owned())
    };
    let _ = shell_win32::open_settings_uri(&url);
}

/// Intercepts clicks on NanoDock update reminder Toast Banners and opens Settings → About.
pub fn try_handle_update_toast_click(id: u32, runtime: &ShellRuntime) -> bool {
    let matched = {
        let mut guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
        if guard.active_toast_id == Some(id) {
            guard.active_toast_id = None;
            true
        } else {
            false
        }
    };
    if matched {
        runtime.open_settings_page(SETTINGS_PAGE_ABOUT);
    }
    matched
}

fn show_update_reminder_toast(runtime: &ShellRuntime, update: &AvailableUpdate) {
    if runtime.is_headless {
        return;
    }
    let locale = runtime.locale();
    let (title, body) = build_update_toast_copy(locale, &update.tag);
    let id = allocate_update_toast_id();
    {
        let mut guard = coordinator().lock().unwrap_or_else(|e| e.into_inner());
        guard.active_toast_id = Some(id);
    }
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);

    let input = ToastBannerInput::new(id, UPDATE_TOAST_AUMID, "NanoDock", title, body)
        .with_tag(UPDATE_TOAST_TAG)
        .with_arrival_time(now_unix)
        .with_lifetime_secs(8.0);

    let policy = ToastPresentationPolicy {
        is_dnd_enabled: runtime.is_do_not_disturb(),
        user_originally_disabled: false,
        user_notification_state_fullscreen_or_presentation: false,
    };

    let controller = toast_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .clone();
    if let Some(ctrl) = controller {
        ToastBannerController::submit_banner(&ctrl, runtime, input, policy, None);
    } else {
        let dark = runtime.effective_dark_theme();
        let cfg = runtime.current_motion_config();
        let rm = runtime.effective_reduce_motion();
        let rt_flag = runtime.effective_reduce_transparency();
        runtime.update_toast_banner(move |state| {
            state.set_locale(locale);
            state.set_dark(dark);
            state.set_motion_config(cfg);
            state.set_reduce_motion(rm);
            state.set_reduce_transparency(rt_flag);
            state.set_now_unix_secs(now_unix);
            let _ = state.push_with_policy(input, policy);
        });
    }
}

pub(crate) fn build_update_toast_copy(locale: UiLocale, tag: &str) -> (String, String) {
    match locale {
        UiLocale::ZhCn => (
            format!("发现 NanoDock 新版本 {tag}"),
            "点击打开设置查看更新详情并自动安装".into(),
        ),
        UiLocale::ZhTw => (
            format!("發現 NanoDock 新版本 {tag}"),
            "點擊開啟設定檢視更新詳情並自動安裝".into(),
        ),
        UiLocale::ZhHk => (
            format!("發現 NanoDock 新版本 {tag}"),
            "點擊開啟設定查看更新詳情並自動安裝".into(),
        ),
        UiLocale::EnUs => (
            format!("NanoDock {tag} is available"),
            "Click to open Settings to review and install the update".into(),
        ),
    }
}
