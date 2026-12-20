use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{HWND, LPARAM};
use windows::Win32::Graphics::Gdi::{COLOR_DESKTOP, GetSysColor};
use windows::Win32::System::Console::SetConsoleCtrlHandler;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, FindWindowExW, FindWindowW, GetClassNameW, SPI_GETDESKWALLPAPER,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
};
use windows::core::{BOOL, PCWSTR, w};

use crate::{Result, utf16_slice_to_string};

use super::tray_cloak::restore_all_cloaked_trays;
use super::tray_guard::{
    TaskbarKeepHiddenGuard, clear_tracked_tray_hwnds, hide_tray_window_async,
    is_explorer_exe_hwnd, is_own_process_hwnd, is_tray_window_class, is_valid_explorer_tray_hwnd,
    mark_autohide_settled, record_tracked_tray_hwnd, shell_owner_pid,
};
use super::workarea::{
    HID_SHELL_WINDOWS, HOOKS_INSTALLED, capture_original_workarea_once, console_ctrl_handler,
    emergency_restore_all, push_unique, refresh_maximized_windows,
    refresh_maximized_windows_on_monitor, register_hidden_hwnd, registry,
    restore_all_original_workareas, restore_original_tray_state, restore_single_hwnd,
    unregister_hidden_hwnd,
};

/// Configuration for [`ExplorerGuard`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExplorerGuardOptions {
    /// Hide `Shell_TrayWnd` and all `Shell_SecondaryTrayWnd` windows via `SW_HIDE`.
    pub hide_taskbar: bool,
    /// Hide the desktop icon `SysListView32` (`--hide-desktop-icons`) via `SW_HIDE`.
    pub hide_desktop_icons: bool,
    /// When `true`, [`ExplorerGuard::engage`] installs all four fail-safe restoration paths and
    /// captures original workarea state WITHOUT hiding `Shell_TrayWnd`/`Shell_SecondaryTrayWnd`
    /// or mutating `ABM_SETSTATE` yet. Call [`ExplorerGuard::hide_taskbars_now`] strictly AFTER
    /// Dock Frame 0 is presented (`on_frame_drawn`) for an atomic 0 ms taskbar handoff.
    pub defer_taskbar_hide: bool,
}

impl Default for ExplorerGuardOptions {
    fn default() -> Self {
        Self {
            hide_taskbar: true,
            hide_desktop_icons: false,
            defer_taskbar_hide: false,
        }
    }
}

struct ExplorerGuardInner {
    hide_taskbar: bool,
    hidden_hwnds: Vec<isize>,
    taskbar_hwnds: Vec<isize>,
    tray_guard: Option<TaskbarKeepHiddenGuard>,
    taskbars_hidden: bool,
    restored: bool,
}

/// Win32 thread ID of the main UI thread that armed [`ExplorerGuard::install_panic_and_ctrlc_hooks`].
///
/// Only a panic on this main thread terminates the desktop shell process and requires immediate
/// `emergency_restore_all()` inside the global panic hook. Panics on non-critical background
/// worker threads leave the shell process alive, so invoking `emergency_restore_all()` for them
/// would silently strip taskbar hiding, Win/Win+E hooks, folder associations, AppBar, and WPN.
static PANIC_HOOK_MAIN_TID: AtomicU32 = AtomicU32::new(0);

#[inline]
pub(super) fn should_emergency_restore_on_panic(current_tid: u32, main_tid: u32) -> bool {
    main_tid == 0 || current_tid == main_tid
}

/// RAII safety guard that hides Explorer taskbar (and optionally desktop icons) via
/// `ShowWindowAsync(SW_HIDE)` — NEVER killing `explorer.exe` — and guarantees restoration on
/// drop, panic, Ctrl+C, or escape hotkey.
///
/// Supports atomic deferred hiding (`ExplorerGuardOptions { defer_taskbar_hide: true, .. }`):
/// wrap in `Arc<ExplorerGuard>` and invoke [`Self::hide_taskbars_now`] from Dock's Frame-0
/// `on_frame_drawn` callback strictly after `surface.present()`.
pub struct ExplorerGuard {
    inner: Mutex<ExplorerGuardInner>,
}

impl ExplorerGuard {
    /// Installs global panic hook (preserving existing hook output) and
    /// `SetConsoleCtrlHandler` (`CTRL_C`, `CTRL_BREAK`, `CTRL_CLOSE`, `CTRL_LOGOFF`,
    /// `CTRL_SHUTDOWN`) calling [`emergency_restore_all`].
    ///
    /// Idempotent: calling multiple times only installs the hooks once.
    pub fn install_panic_and_ctrlc_hooks() {
        HOOKS_INSTALLED.call_once(|| {
            let main_tid = unsafe { GetCurrentThreadId() };
            PANIC_HOOK_MAIN_TID.store(main_tid, Ordering::Release);
            let prev_hook = std::panic::take_hook();
            std::panic::set_hook(Box::new(move |panic_info| {
                let cur_tid = unsafe { GetCurrentThreadId() };
                let expected_main = PANIC_HOOK_MAIN_TID.load(Ordering::Acquire);
                let thread = std::thread::current();
                let tname = thread.name().unwrap_or("<unnamed>");
                if should_emergency_restore_on_panic(cur_tid, expected_main) {
                    crate::logger::log_warn(format!(
                        "PANIC on main thread `{tname}` (tid={cur_tid}): {panic_info}"
                    ));
                    emergency_restore_all();
                } else {
                    crate::logger::log_warn(format!(
                        "PANIC on background thread `{tname}` (tid={cur_tid}, main_tid={expected_main}); preserving live shell takeover: {panic_info}"
                    ));
                }
                prev_hook(panic_info);
            }));

            unsafe {
                let _ = SetConsoleCtrlHandler(Some(console_ctrl_handler), true);
            }
        });
    }

    /// Engages the guard according to `options`.
    ///
    /// Automatically calls [`Self::install_panic_and_ctrlc_hooks`] and
    /// [`capture_original_workarea_once`] first so crashes during startup cannot leave the user
    /// without a taskbar. When `options.defer_taskbar_hide` is `true`, native taskbars remain
    /// untouched until [`Self::hide_taskbars_now`] is called.
    pub fn engage(options: ExplorerGuardOptions) -> Result<Self> {
        Self::install_panic_and_ctrlc_hooks();
        let _ = capture_original_workarea_once();

        let guard = Self {
            inner: Mutex::new(ExplorerGuardInner {
                hide_taskbar: options.hide_taskbar,
                hidden_hwnds: Vec::new(),
                taskbar_hwnds: Vec::new(),
                tray_guard: None,
                taskbars_hidden: false,
                restored: false,
            }),
        };

        if options.hide_taskbar {
            if options.defer_taskbar_hide {
                crate::logger::log_info(
                    "ExplorerGuard::engage(hide_taskbar=true, defer_taskbar_hide=true) armed fail-safe hooks; deferring taskbar SW_HIDE until Dock Frame 0",
                );
            } else {
                let _ = guard.hide_taskbars_now();
            }
        }

        if options.hide_desktop_icons
            && let Some(listview) = find_desktop_listview_hwnd()
        {
            let mut inner = guard.inner.lock().unwrap_or_else(|e| e.into_inner());
            hide_desktop_listview_and_track(listview, &mut inner.hidden_hwnds);
        }

        Ok(guard)
    }

    /// Executes `SW_HIDE` on `Shell_TrayWnd` and all `Shell_SecondaryTrayWnd` windows and arms
    /// the background keep-hidden guard (`SetWinEventHook` + `ABM_SETSTATE(ABS_AUTOHIDE)`).
    ///
    /// Idempotent, thread-safe (`&self`), and non-blocking (`< 0.5 ms`): safe to call directly
    /// from Dock's Frame-0 `on_frame_drawn` callback (strictly after `surface.present()`).
    /// Returns `true` if this invocation performed the taskbar hide, or `false` if taskbars were
    /// already hidden, `hide_taskbar` was `false`, or this guard was already restored.
    pub fn hide_taskbars_now(&self) -> bool {
        self.hide_taskbars_with_finder(find_all_tray_hwnds, true, true)
    }

    pub(super) fn hide_taskbars_with_finder<F>(
        &self,
        find_trays: F,
        start_guard_thread: bool,
        enable_autohide: bool,
    ) -> bool
    where
        F: FnOnce() -> Vec<isize>,
    {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        if !inner.hide_taskbar || inner.restored || inner.taskbars_hidden {
            return false;
        }
        hide_taskbars_locked(&mut inner, find_trays, start_guard_thread, enable_autohide);
        true
    }

    /// Dynamically hides or restores native Windows taskbars (`Shell_TrayWnd` and all
    /// `Shell_SecondaryTrayWnd` windows) at runtime without ever terminating `explorer.exe`.
    ///
    /// Idempotent and thread-safe (`&self`). Returns `true` if the taskbar visibility state
    /// changed, or `false` if it was already in the requested state or this guard has already
    /// been permanently restored via [`Self::restore_now`].
    pub fn set_taskbar_hidden(&self, hidden: bool) -> bool {
        self.set_taskbar_hidden_with_finder(hidden, find_all_tray_hwnds, true, true)
    }

    pub(super) fn set_taskbar_hidden_with_finder<F>(
        &self,
        hidden: bool,
        find_trays: F,
        start_guard_thread: bool,
        enable_autohide: bool,
    ) -> bool
    where
        F: FnOnce() -> Vec<isize>,
    {
        if hidden {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.restored {
                return false;
            }
            inner.hide_taskbar = true;
            if inner.taskbars_hidden && HID_SHELL_WINDOWS.load(Ordering::Acquire) {
                return false;
            }
            if let Some(mut stale_guard) = inner.tray_guard.take() {
                stale_guard.stop();
            }
            hide_taskbars_locked(&mut inner, find_trays, start_guard_thread, enable_autohide);
            return true;
        }

        let (tray_guard, taskbar_hwnds) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.restored {
                return false;
            }
            inner.hide_taskbar = false;
            if !inner.taskbars_hidden {
                return false;
            }
            inner.taskbars_hidden = false;
            let tray_guard = inner.tray_guard.take();
            let taskbar_hwnds = std::mem::take(&mut inner.taskbar_hwnds);
            inner.hidden_hwnds.retain(|h| !taskbar_hwnds.contains(h));
            (tray_guard, taskbar_hwnds)
        };

        // Disarm and join TaskbarKeepHiddenGuard FIRST so Explorer's taskbar cannot be re-hidden
        // while we restore ABM_SETSTATE and SW_SHOW.
        HID_SHELL_WINDOWS.store(false, Ordering::Release);
        mark_autohide_settled(true);
        if let Some(mut guard) = tray_guard {
            guard.stop();
        }
        clear_tracked_tray_hwnds();

        // Ensure original tray auto-hide state is restored BEFORE showing Shell_TrayWnd so
        // Explorer immediately reclaims its native taskbar geometry cleanly.
        restore_original_tray_state();

        for raw in taskbar_hwnds {
            unregister_hidden_hwnd(raw);
            restore_single_hwnd(raw);
        }

        let mut tray_extras = find_trays();
        {
            let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
            let taken = std::mem::take(&mut reg.hidden_hwnds);
            let mut keep = Vec::new();
            for raw in taken {
                if tray_extras.contains(&raw) || is_tray_window_class(HWND(raw as *mut c_void)) {
                    push_unique(&mut tray_extras, raw);
                } else {
                    keep.push(raw);
                }
            }
            reg.hidden_hwnds = keep;
        }
        for raw in tray_extras {
            restore_single_hwnd(raw);
        }
        restore_all_cloaked_trays();

        if enable_autohide && !crate::tray::has_active_tray_proxy() {
            crate::tray::broadcast_taskbar_created();
        }
        true
    }

    /// Returns `true` once this guard has hidden native taskbars (either immediately on `engage`
    /// or via [`Self::hide_taskbars_now`]) and has not yet been restored.
    pub fn are_taskbars_hidden(&self) -> bool {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.taskbars_hidden && !inner.restored && HID_SHELL_WINDOWS.load(Ordering::Acquire)
    }

    /// Returns a snapshot of the HWNDs currently tracked as hidden by this guard instance.
    pub fn hidden_hwnds(&self) -> Vec<isize> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .hidden_hwnds
            .clone()
    }

    /// Explicitly restores the native taskbar state (`ABM_SETSTATE`), hidden windows (`SW_SHOW`),
    /// and original primary monitor `rcWork`. Idempotent and thread-safe (`&self`).
    pub fn restore_now(&self) {
        let (was_hide_taskbar, was_taskbars_hidden, tray_guard, hidden_hwnds) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.restored {
                return;
            }
            inner.restored = true;
            let was_hide = inner.hide_taskbar;
            let was_hidden = inner.taskbars_hidden;
            inner.taskbars_hidden = false;
            inner.taskbar_hwnds.clear();
            (
                was_hide,
                was_hidden,
                inner.tray_guard.take(),
                std::mem::take(&mut inner.hidden_hwnds),
            )
        };

        // Disarm and join TaskbarKeepHiddenGuard FIRST so Explorer's taskbar cannot be re-hidden
        // while we restore ABM_SETSTATE and SW_SHOW.
        if was_hide_taskbar && was_taskbars_hidden {
            HID_SHELL_WINDOWS.store(false, Ordering::Release);
            mark_autohide_settled(true);
            if let Some(mut guard) = tray_guard {
                guard.stop();
            }
            clear_tracked_tray_hwnds();
        }

        // Ensure original tray auto-hide state is restored BEFORE showing Shell_TrayWnd so
        // Explorer immediately reclaims its native taskbar geometry cleanly.
        restore_original_tray_state();

        for raw in hidden_hwnds {
            unregister_hidden_hwnd(raw);
            restore_single_hwnd(raw);
        }
        let _ = crate::dock_click::restore_all_app_hidden_windows();
        if was_hide_taskbar && was_taskbars_hidden {
            let mut tray_extras = find_all_tray_hwnds();
            {
                let mut reg = registry().lock().unwrap_or_else(|e| e.into_inner());
                let taken = std::mem::take(&mut reg.hidden_hwnds);
                let mut keep = Vec::new();
                for raw in taken {
                    if tray_extras.contains(&raw)
                        || is_tray_window_class(HWND(raw as *mut c_void))
                    {
                        push_unique(&mut tray_extras, raw);
                    } else {
                        keep.push(raw);
                    }
                }
                reg.hidden_hwnds = keep;
            }
            for raw in tray_extras {
                restore_single_hwnd(raw);
            }
            restore_all_cloaked_trays();
        }

        // Tray hand-back on the normal exit path: once no `Shell_TrayWnd` proxy remains, the
        // applications that registered with us must re-register with Explorer's native tray.
        if !crate::tray::has_active_tray_proxy() {
            crate::tray::broadcast_taskbar_created();
        }

        let still_hidden = {
            let reg = registry().lock().unwrap_or_else(|e| e.into_inner());
            !reg.hidden_hwnds.is_empty()
        };
        if !still_hidden {
            HID_SHELL_WINDOWS.store(false, Ordering::Release);
            let no_appbars = {
                let reg = registry().lock().unwrap_or_else(|e| e.into_inner());
                reg.registered_appbars.is_empty()
            };
            if no_appbars {
                for (hmon, orig_work) in restore_all_original_workareas(true) {
                    if hmon != 0 {
                        let _ = refresh_maximized_windows_on_monitor(hmon, orig_work);
                    } else {
                        let _ = refresh_maximized_windows(orig_work);
                    }
                }
            }
        }
    }

    /// Explicitly restores the native taskbar state (`ABM_SETSTATE`), hidden windows (`SW_SHOW`),
    /// and original primary monitor `rcWork`. Idempotent.
    pub fn restore(&mut self) {
        self.restore_now();
    }
}

impl Drop for ExplorerGuard {
    fn drop(&mut self) {
        self.restore_now();
    }
}

fn hide_taskbars_locked<F>(
    inner: &mut ExplorerGuardInner,
    find_trays: F,
    start_guard_thread: bool,
    enable_autohide: bool,
) where
    F: FnOnce() -> Vec<isize>,
{
    inner.taskbars_hidden = true;

    let trays = find_trays();
    if crate::logger::is_debug_log_enabled() {
        let shell_pid = shell_owner_pid();
        crate::log_info_fmt!(
            "ExplorerGuard::hide_taskbars_now() shell_owner_pid={shell_pid:?} trays={:?}",
            trays
                .iter()
                .map(|h| format!("0x{h:x}"))
                .collect::<Vec<_>>()
        );
    }
    for &raw in &trays {
        record_tracked_tray_hwnd(raw);
    }
    HID_SHELL_WINDOWS.store(true, Ordering::Release);
    for raw in trays.iter().copied() {
        hide_and_track(raw, &mut inner.hidden_hwnds);
        push_unique(&mut inner.taskbar_hwnds, raw);
    }
    if start_guard_thread {
        match TaskbarKeepHiddenGuard::start_async(enable_autohide && !trays.is_empty()) {
            Ok(guard) => inner.tray_guard = Some(guard),
            Err(err) => {
                eprintln!("[shell-win32] warning: TaskbarKeepHiddenGuard failed: {err}");
            }
        }
    }
}

fn hide_and_track(raw: isize, local: &mut Vec<isize>) {
    if raw == 0 || local.contains(&raw) {
        return;
    }
    // Register BEFORE hiding so even a crash immediately after hiding restores it.
    register_hidden_hwnd(raw);
    local.push(raw);
    let hwnd = HWND(raw as *mut c_void);
    hide_tray_window_async(hwnd);
}

fn hide_desktop_listview_and_track(raw: isize, local: &mut Vec<isize>) {
    if raw == 0 || local.contains(&raw) {
        return;
    }
    register_hidden_hwnd(raw);
    local.push(raw);
    let _ = crate::controls::set_desktop_icons_visible(false);
}

/// Pure offline descriptor of a discovered top-level window for multi-monitor Explorer tray
/// enumeration tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoveredTrayCandidate<'a> {
    pub hwnd: isize,
    pub class_name: &'a str,
    pub pid: u32,
    pub is_own_process: bool,
    pub is_explorer_binary: bool,
}

/// Pure deduplicated multi-monitor tray collection matching `Shell_TrayWnd` and **ALL**
/// `Shell_SecondaryTrayWnd` instances (2, 3, or more displays) while excluding own-process proxy
/// windows and non-Explorer windows.
///
/// Merges matches against `shell_owner_pid` AND secondary `explorer.exe` PIDs so a second or third
/// `Shell_SecondaryTrayWnd` is NEVER dropped when `Shell_TrayWnd` already matched.
pub fn collect_explorer_tray_hwnds_pure(
    candidates: &[DiscoveredTrayCandidate<'_>],
    shell_owner_pid: Option<u32>,
) -> Vec<isize> {
    let mut out = Vec::new();
    for cand in candidates {
        if cand.hwnd == 0 || cand.is_own_process {
            continue;
        }
        if cand.class_name != "Shell_TrayWnd" && cand.class_name != "Shell_SecondaryTrayWnd" {
            continue;
        }
        let pid_matches = shell_owner_pid.is_none_or(|expected| cand.pid == expected);
        if (pid_matches || cand.is_explorer_binary) && !out.contains(&cand.hwnd) {
            out.push(cand.hwnd);
        }
    }
    out
}

/// Pure offline hide/restore state ledger modeling `RestoreRegistry` + `emergency_restore_all()`
/// across primary `Shell_TrayWnd` and multiple `Shell_SecondaryTrayWnd` handles (2, 3+ displays).
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct TrayHideRestoreLedger {
    hidden_hwnds: Vec<isize>,
    restored_hwnds: Vec<isize>,
}

impl TrayHideRestoreLedger {
    /// Records and returns every newly hidden tray HWND (deduplicated, preserving discovery order).
    pub fn hide_all(&mut self, tray_hwnds: &[isize]) -> Vec<isize> {
        let mut newly_hidden = Vec::new();
        for &hwnd in tray_hwnds {
            if hwnd != 0 && !self.hidden_hwnds.contains(&hwnd) {
                self.hidden_hwnds.push(hwnd);
                newly_hidden.push(hwnd);
            }
        }
        newly_hidden
    }

    #[inline]
    pub fn hidden_hwnds(&self) -> &[isize] {
        &self.hidden_hwnds
    }

    /// Drains all hidden tray HWNDs (primary + all secondary taskbars) and records them as restored.
    pub fn emergency_restore_all(&mut self) -> Vec<isize> {
        let drained = std::mem::take(&mut self.hidden_hwnds);
        for &hwnd in &drained {
            if !self.restored_hwnds.contains(&hwnd) {
                self.restored_hwnds.push(hwnd);
            }
        }
        drained
    }

    #[inline]
    pub fn restored_hwnds(&self) -> &[isize] {
        &self.restored_hwnds
    }
}

/// Exhaustively enumerates Explorer's `Shell_TrayWnd` and **ALL** `Shell_SecondaryTrayWnd` HWNDs
/// (2, 3, or more displays) by combining looping `FindWindowExW` over both classes AND a
/// top-level `EnumWindows` class-name sweep, excluding only our own process proxy windows.
///
/// Merges matches against `shell_owner_pid()` (`GetShellWindow()`) AND any additional non-self
/// `explorer.exe` tray windows so a 2nd or 3rd `Shell_SecondaryTrayWnd` can NEVER be skipped.
pub fn find_all_tray_hwnds() -> Vec<isize> {
    let expected_pid = shell_owner_pid();
    let mut hwnds = Vec::new();

    fn try_record(hwnds: &mut Vec<isize>, hwnd: HWND, expected_pid: Option<u32>) {
        if hwnd.0.is_null() || is_own_process_hwnd(hwnd) {
            return;
        }
        let raw = hwnd.0 as isize;
        if hwnds.contains(&raw) {
            return;
        }
        if is_valid_explorer_tray_hwnd(hwnd, expected_pid) || is_explorer_exe_hwnd(hwnd) {
            hwnds.push(raw);
        }
    }

    unsafe {
        // 1. Looping `FindWindowExW` over `Shell_TrayWnd`.
        let mut prev_primary: Option<HWND> = None;
        for _ in 0..64 {
            let Ok(primary) =
                FindWindowExW(None, prev_primary, w!("Shell_TrayWnd"), PCWSTR::null())
            else {
                break;
            };
            if primary.0.is_null() {
                break;
            }
            try_record(&mut hwnds, primary, expected_pid);
            prev_primary = Some(primary);
        }

        // 2. Looping `FindWindowExW` over ALL `Shell_SecondaryTrayWnd` instances (2, 3, ...).
        let mut prev_sec: Option<HWND> = None;
        for _ in 0..64 {
            let Ok(sec) = FindWindowExW(
                None,
                prev_sec,
                w!("Shell_SecondaryTrayWnd"),
                PCWSTR::null(),
            ) else {
                break;
            };
            if sec.0.is_null() {
                break;
            }
            try_record(&mut hwnds, sec, expected_pid);
            prev_sec = Some(sec);
        }

        // 3. Fallback `EnumWindows` sweep ONLY when `FindWindowExW` returned nothing (e.g.
        //    transient Explorer restart), eliminating a redundant full top-level scan on every call.
        if hwnds.is_empty() {
            struct EnumTrayCtx {
                expected_pid: Option<u32>,
                found: Vec<HWND>,
            }
            unsafe extern "system" fn enum_tray_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
                let ctx = unsafe { &mut *(lparam.0 as *mut EnumTrayCtx) };
                if !hwnd.0.is_null()
                    && !is_own_process_hwnd(hwnd)
                    && is_tray_window_class(hwnd)
                    && (is_valid_explorer_tray_hwnd(hwnd, ctx.expected_pid)
                        || is_explorer_exe_hwnd(hwnd))
                {
                    ctx.found.push(hwnd);
                }
                BOOL(1)
            }
            let mut enum_ctx = EnumTrayCtx {
                expected_pid,
                found: Vec::with_capacity(8),
            };
            let _ = EnumWindows(
                Some(enum_tray_proc),
                LPARAM(&mut enum_ctx as *mut EnumTrayCtx as isize),
            );
            for h in enum_ctx.found {
                try_record(&mut hwnds, h, expected_pid);
            }
        }
    }
    hwnds
}

/// Computes normalized BT.709 luminance `[0.0, 1.0]` over a top-down 32bpp `BGRA` buffer.
pub fn compute_bgra_mean_luma(bgra: &[u8]) -> f32 {
    let chunks = bgra.as_chunks::<4>().0;
    if chunks.is_empty() {
        return 0.0;
    }
    let mut sum = 0.0_f64;
    for &[b, g, r, _a] in chunks {
        let luma = (0.0722 * f64::from(b) + 0.7152 * f64::from(g) + 0.2126 * f64::from(r)) / 255.0;
        sum += luma;
    }
    (sum / (chunks.len() as f64)) as f32
}

/// Captures Windows' desktop wallpaper into a `target_w x target_h` top-down 32bpp `BGRA` buffer
/// purely via `SPI_GETDESKWALLPAPER` + WIC decode (or solid `COLOR_DESKTOP` fill), NEVER calling
/// `PrintWindow` on `Progman` / `SHELLDLL_DefView` so desktop icons never flicker or refresh.
pub fn capture_desktop_wallpaper_bgra(target_w: u32, target_h: u32) -> Option<Vec<u8>> {
    let out_w = target_w.clamp(16, 1024);
    let out_h = target_h.clamp(16, 1024);

    let mut wp_buf = [0u16; 520];
    let ok = unsafe {
        SystemParametersInfoW(
            SPI_GETDESKWALLPAPER,
            wp_buf.len() as u32,
            Some(wp_buf.as_mut_ptr() as *mut c_void),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    }
    .is_ok();
    if ok {
        let wp_path = utf16_slice_to_string(&wp_buf);
        let trimmed = wp_path.trim();
        if !trimmed.is_empty()
            && let Ok(bytes) = std::fs::read(trimmed)
            && let Ok(rgba) = crate::tray::decode_image_bytes_wic(&bytes)
        {
            let scaled = crate::tray::downscale_icon_rgba(rgba, out_w.max(out_h));
            let mut bgra = Vec::with_capacity(scaled.pixels.len());
            for &[r, g, b, a] in scaled.pixels.as_chunks::<4>().0 {
                bgra.extend_from_slice(&[b, g, r, a]);
            }
            return Some(bgra);
        }
    }

    // Solid-color desktop wallpaper fallback (zero Progman interaction).
    let rgb = unsafe { GetSysColor(COLOR_DESKTOP) };
    let r = (rgb & 0xFF) as u8;
    let g = ((rgb >> 8) & 0xFF) as u8;
    let b = ((rgb >> 16) & 0xFF) as u8;
    let px = [b, g, r, 255u8];
    let mut bgra = Vec::with_capacity((out_w as usize) * (out_h as usize) * 4);
    for _ in 0..(out_w as usize) * (out_h as usize) {
        bgra.extend_from_slice(&px);
    }
    Some(bgra)
}

/// Locates the desktop icon `SysListView32` window:
/// 1. Direct `Progman -> SHELLDLL_DefView -> SysListView32`
/// 2. Child `Progman -> WorkerW -> SHELLDLL_DefView -> SysListView32` (Win11 24H2+ / live wallpaper)
/// 3. Top-level `WorkerW -> SHELLDLL_DefView -> SysListView32` (classic Win10/11 layout)
pub fn find_desktop_listview_hwnd() -> Option<isize> {
    unsafe {
        if let Ok(progman) = FindWindowW(w!("Progman"), PCWSTR::null())
            && !progman.0.is_null()
        {
            if let Some(lv) = find_defview_listview(progman) {
                return Some(lv);
            }
            // Win11 24H2+ / live wallpaper tools can host `SHELLDLL_DefView` inside a child `WorkerW`.
            let mut child_worker = HWND::default();
            loop {
                let next = FindWindowExW(
                    Some(progman),
                    (!child_worker.0.is_null()).then_some(child_worker),
                    w!("WorkerW"),
                    PCWSTR::null(),
                );
                let Ok(w) = next else { break };
                if w.0.is_null() {
                    break;
                }
                if let Some(lv) = find_defview_listview(w) {
                    return Some(lv);
                }
                child_worker = w;
            }
        }

        let mut found: isize = 0;
        let _ = EnumWindows(
            Some(enum_workerw_proc),
            LPARAM(&mut found as *mut isize as isize),
        );
        if found != 0 { Some(found) } else { None }
    }
}

unsafe fn find_defview_listview(parent: HWND) -> Option<isize> {
    let defview = unsafe {
        FindWindowExW(
            Some(parent),
            None,
            w!("SHELLDLL_DefView"),
            PCWSTR::null(),
        )
        .ok()?
    };
    if defview.0.is_null() {
        return None;
    }
    let listview = unsafe {
        FindWindowExW(
            Some(defview),
            None,
            w!("SysListView32"),
            PCWSTR::null(),
        )
        .ok()?
    };
    if listview.0.is_null() {
        None
    } else {
        Some(listview.0 as isize)
    }
}

unsafe extern "system" fn enum_workerw_proc(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let mut class_buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut class_buf) } as usize;
    if len == 0 {
        return BOOL(1);
    }
    let class_name = utf16_slice_to_string(&class_buf[..len]);
    if class_name == "WorkerW"
        && let Some(lv) = unsafe { find_defview_listview(hwnd) }
    {
        unsafe {
            *(lparam.0 as *mut isize) = lv;
        }
        return BOOL(0);
    }
    BOOL(1)
}

