//! Main `T4` Stage Manager orchestrator thread (`MsgWaitForMultipleObjectsEx` `0.0% CPU` idle
//! loop), atomic `%APPDATA%\rune-mac-shell\stage_manager.json` persistence, and [`StageManagerHandle`].

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use arc_swap::{ArcSwap, ArcSwapOption};
use shell_ui::{
    STAGE_SIDEBAR_MAX_VISIBLE_GROUPS, Spring1D, StageManagerConfig, StageManagerEngine,
    compute_physical_swapchain_size,
};
use shell_win32::dpi::ThreadDpiAwarenessGuard;
use shell_win32::query_system_reduce_motion;
use windows::Win32::System::Threading::INFINITE;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, MWMO_INPUTAVAILABLE, MsgWaitForMultipleObjectsEx, PM_REMOVE,
    PeekMessageW, QS_ALLINPUT, TranslateMessage,
};

use super::bus::{BusEvent, LockFreeShellBus, OverlayYieldSnapshot, SeamBarrierSnapshot};
use super::cloak::{
    ActiveFlightController, WindowCloakTable, reveal_incoming_group_atomically,
};
use super::drag_overlay::StageDragVisualState;
use super::filter::{enumerate_stage_windows, query_foreground_root_owner_hwnd};
use super::flight_wnd::StageFlightCanvasWindow;
use super::icon_extractor::{DockIconLookupFn, IconArrayGpuCache, StaIconWorker};
use super::mouse_hook::MouseSeamHookGuard;
use super::overlay_scene::StageGpuShared;
use super::overlay_wnd::{OverlayHostSet, StageSidebarWindow};
use super::process_watch::ProcessExitWatcher;
use super::drag_freeze::poll_external_drag_sample;
use super::service_events::{
    apply_effects, drain_pending_cloaks_after_frame0, handle_bus_event, process_flight_arrivals,
    process_wake_collapse_deadlines, prune_dead_windows, register_record_bookkeeping,
};
use super::service_render::{
    any_spring_active, render_all_monitors, sync_wgc_tiers, tick_springs,
};
use super::shm_watchdog::WatchdogShmGuard;
use super::sidebar_fan::MonitorSidebarAnimState;
use super::topology::{
    MonitorStageTopology, build_multi_monitor_topology, detect_rdp_or_remote_session,
    enumerate_monitor_geo_inputs,
};
use super::wgc_capture::WgcCapturePool;
use super::winevent_pump::WinEventPumpGuard;

pub type DismissPopoversFn = Arc<dyn Fn() + Send + Sync>;

pub fn decode_stage_config_json(raw: &str) -> StageManagerConfig {
    serde_json::from_str::<StageManagerConfig>(raw).unwrap_or_default()
}

pub fn encode_stage_config_json(cfg: &StageManagerConfig) -> String {
    serde_json::to_string_pretty(cfg).unwrap_or_else(|_| "{}".to_string())
}

fn config_file_path() -> Option<PathBuf> {
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .map(|p| p.join("rune-mac-shell").join("stage_manager.json"))
}

fn load_config_from_disk() -> StageManagerConfig {
    config_file_path()
        .and_then(|p| std::fs::read_to_string(p).ok())
        .map(|s| decode_stage_config_json(&s))
        .unwrap_or_default()
}

pub(super) fn save_config_to_disk(cfg: &StageManagerConfig) {
    let Some(path) = config_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let tmp = path.with_extension("json.tmp");
    let json = encode_stage_config_json(cfg);
    if std::fs::write(&tmp, json).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

#[cfg(test)]
type TestWorkerRunnerFn = Arc<dyn Fn(StageManagerHandle, Arc<LockFreeShellBus>) + Send + Sync>;

struct LazyStageRuntime {
    generation: u64,
    active_bus: Option<Arc<LockFreeShellBus>>,
    worker: Option<JoinHandle<()>>,
    permanently_shutdown: bool,
    persist_to_disk: bool,
    dock_icon_lookup: Option<DockIconLookupFn>,
    dismiss_popovers: Option<DismissPopoversFn>,
    #[cfg(test)]
    test_runner: Option<TestWorkerRunnerFn>,
}

struct SessionActiveGuard {
    handle: StageManagerHandle,
    bus: Arc<LockFreeShellBus>,
}

impl Drop for SessionActiveGuard {
    fn drop(&mut self) {
        if let Ok(mut rt) = self.handle.runtime.lock()
            && rt.active_bus.as_ref().is_some_and(|b| Arc::ptr_eq(b, &self.bus))
        {
            rt.active_bus = None;
            self.handle.active_bus.store(None);
        }
        self.handle.live_workers.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Lock-free runtime handle cloned across UI callbacks, hotkey listener, Dock click router, and safety teardown.
#[derive(Clone)]
pub struct StageManagerHandle {
    active_bus: Arc<ArcSwapOption<LockFreeShellBus>>,
    pub(super) config: Arc<ArcSwap<StageManagerConfig>>,
    pub(super) own_hwnds: Arc<Mutex<HashSet<isize>>>,
    pub(super) sidebar_app_keys: Arc<ArcSwap<HashSet<(String, String)>>>,
    pub(super) active_app_keys: Arc<ArcSwap<HashSet<(String, String)>>>,
    pub(super) managed_hwnds: Arc<ArcSwap<HashSet<isize>>>,
    pub(super) hwnd_to_monitor: Arc<ArcSwap<HashMap<isize, String>>>,
    pub(super) shell_anchors: Arc<ArcSwap<Vec<isize>>>,
    pub(super) popover_hwnd: Arc<AtomicIsize>,
    pub(super) desktop_widgets_hwnd: Arc<AtomicIsize>,
    pub(super) desktop_widgets_hwnds: Arc<ArcSwap<Vec<isize>>>,
    reduce_motion_override: Arc<AtomicBool>,
    overlay_yield: Arc<ArcSwap<OverlayYieldSnapshot>>,
    live_workers: Arc<AtomicUsize>,
    runtime: Arc<Mutex<LazyStageRuntime>>,
}

impl StageManagerHandle {
    #[inline]
    fn post_if_active(&self, ev: BusEvent) {
        if let Some(bus) = self.active_bus.load().as_ref() {
            bus.post(ev);
        }
    }

    fn spawn_worker_locked(&self, rt: &mut LazyStageRuntime) -> Result<(), String> {
        let new_bus = LockFreeShellBus::new().map_err(|e| format!("LockFreeShellBus::new: {e}"))?;
        rt.generation = rt.generation.wrapping_add(1);
        rt.active_bus = Some(Arc::clone(&new_bus));
        self.active_bus.store(Some(Arc::clone(&new_bus)));
        new_bus.set_stage_enabled(true);
        new_bus.set_reduce_motion_override(self.reduce_motion_override.load(Ordering::Acquire));
        new_bus.set_screenshot_yielded(self.overlay_yield.load().screenshot_yielded);

        let prev_slot = Arc::new(Mutex::new(rt.worker.take()));
        let prev_slot_child = Arc::clone(&prev_slot);
        let t4_handle = self.clone();
        let t4_bus = Arc::clone(&new_bus);
        let dock_icon_lookup = rt.dock_icon_lookup.clone();
        let dismiss_popovers = rt.dismiss_popovers.clone();
        #[cfg(test)]
        let test_runner = rt.test_runner.clone();

        self.live_workers.fetch_add(1, Ordering::AcqRel);
        let spawn_res = thread::Builder::new()
            .name("stage-dcomp-t4".into())
            .spawn(move || {
                let _session_guard = SessionActiveGuard {
                    handle: t4_handle.clone(),
                    bus: Arc::clone(&t4_bus),
                };
                if let Some(prev) = prev_slot_child.lock().ok().and_then(|mut g| g.take()) {
                    let _ = prev.join();
                }
                if t4_bus.is_shutdown() {
                    return;
                }
                #[cfg(test)]
                if let Some(runner) = test_runner {
                    runner(t4_handle, t4_bus);
                    return;
                }
                run_t4_orchestrator(t4_handle, t4_bus, dock_icon_lookup, dismiss_popovers);
            });
        match spawn_res {
            Ok(join) => {
                rt.worker = Some(join);
                Ok(())
            }
            Err(err) => {
                self.live_workers.fetch_sub(1, Ordering::AcqRel);
                rt.worker = prev_slot.lock().ok().and_then(|mut g| g.take());
                rt.active_bus = None;
                self.active_bus.store(None);
                Err(format!("spawn stage-dcomp-t4: {err}"))
            }
        }
    }

    fn apply_config_locked(&self, rt: &mut LazyStageRuntime, cfg: &StageManagerConfig) {
        self.config.store(Arc::new(cfg.clone()));
        if rt.permanently_shutdown {
            return;
        }
        if cfg.enabled {
            if let Some(bus) = rt.active_bus.as_ref() {
                bus.set_stage_enabled(true);
                bus.post(BusEvent::ConfigUpdated(cfg.clone()));
            } else {
                let _ = self.spawn_worker_locked(rt);
            }
        } else if let Some(old_bus) = rt.active_bus.take() {
            self.active_bus.store(None);
            old_bus.set_stage_enabled(false);
            old_bus.request_shutdown();
        }
    }

    pub fn current_config(&self) -> StageManagerConfig {
        StageManagerConfig::clone(&self.config.load())
    }

    #[inline]
    pub fn is_enabled(&self) -> bool {
        self.config.load().enabled
    }

    /// Returns `true` when the lazy `T4` orchestrator worker is currently running or draining.
    #[inline]
    pub fn is_worker_active(&self) -> bool {
        self.active_bus.load().is_some() || self.live_workers.load(Ordering::Acquire) > 0
    }

    pub fn update_config(&self, cfg: StageManagerConfig) {
        let persist = if let Ok(mut rt) = self.runtime.lock() {
            self.apply_config_locked(&mut rt, &cfg);
            rt.persist_to_disk
        } else {
            false
        };
        if persist {
            save_config_to_disk(&cfg);
        }
    }

    pub fn toggle_enabled(&self) -> StageManagerConfig {
        let (cfg, persist) = if let Ok(mut rt) = self.runtime.lock() {
            let mut cfg = self.current_config();
            cfg.enabled = !cfg.enabled;
            self.apply_config_locked(&mut rt, &cfg);
            (cfg, rt.persist_to_disk)
        } else {
            (self.current_config(), false)
        };
        if persist {
            save_config_to_disk(&cfg);
        }
        cfg
    }

    pub fn on_dock_app_click(&self, monitor: &str, app_key: &str, alt_held: bool) {
        self.post_if_active(BusEvent::DockAppClick {
            monitor: monitor.to_string(),
            app_key: app_key.to_string(),
            alt_held,
        });
    }

    pub fn eject_or_stash_active_app(&self, monitor: &str, app_key: &str) {
        self.post_if_active(BusEvent::DockStashActiveApp {
            monitor: monitor.to_string(),
            app_key: app_key.to_string(),
        });
    }

    /// Feeds a pre-minimize BGRA frame captured on `HTMINBUTTON` press so the minimize-to-stage
    /// flight animates with an up-to-date window image instead of a blank or stale frame.
    pub fn supply_pre_minimize_snapshot(&self, hwnd: isize, bgra: Vec<u8>, width: u32, height: u32) {
        if hwnd != 0 && width > 0 && height > 0 && !bgra.is_empty() {
            self.post_if_active(BusEvent::PreMinimizeSnapshot {
                hwnd,
                bgra,
                width,
                height,
            });
        }
    }

    pub fn notify_display_changed(&self) {
        self.post_if_active(BusEvent::DisplayTopologyChanged);
    }

    pub fn notify_hotkey_toggle(&self) {
        let _ = self.toggle_enabled();
    }

    pub fn register_own_hwnd(&self, hwnd: isize) {
        if hwnd != 0
            && let Ok(mut set) = self.own_hwnds.lock()
        {
            set.insert(hwnd);
        }
    }

    pub fn unregister_own_hwnd(&self, hwnd: isize) {
        if hwnd != 0
            && let Ok(mut set) = self.own_hwnds.lock()
        {
            set.remove(&hwnd);
        }
    }

    /// Notifies Stage Manager immediately after an in-process NanoDock application window finishes
    /// registering via `shell_win32::register_own_app_window`, eliminating the creation race where
    /// Win32 emits `EVENT_OBJECT_SHOW` before Rune's `.on_window` callback registers the HWND.
    pub fn notify_own_app_window_shown(&self, hwnd: isize) {
        if hwnd == 0 || !self.is_enabled() {
            return;
        }
        self.post_if_active(BusEvent::WinShow(hwnd));
        let fg = unsafe { windows::Win32::UI::WindowsAndMessaging::GetForegroundWindow().0 as isize };
        if fg == hwnd {
            self.post_if_active(BusEvent::WinForeground(hwnd));
        }
    }

    /// Notifies Stage Manager immediately when an in-process NanoDock application window closes.
    pub fn notify_own_app_window_closed(&self, hwnd: isize) {
        if hwnd == 0 || !self.is_enabled() {
            return;
        }
        self.post_if_active(BusEvent::WinDestroy(hwnd));
    }

    /// Returns `true` wait-free when Stage Manager is enabled and actively manages `hwnd`.
    #[inline]
    pub fn is_enabled_and_manages(&self, hwnd: isize) -> bool {
        self.config.load().enabled && self.managed_hwnds.load().contains(&hwnd)
    }

    #[inline]
    pub fn monitor_for_tracked_hwnd(&self, hwnd: isize) -> Option<String> {
        self.hwnd_to_monitor.load().get(&hwnd).cloned()
    }

    #[inline]
    pub fn is_app_in_active_stage(&self, monitor: &str, app_key: &str) -> bool {
        self.active_app_keys
            .load()
            .contains(&(monitor.to_string(), app_key.to_string()))
    }

    pub fn is_app_in_background_sidebar(&self, monitor: &str, app_key: &str) -> bool {
        self.sidebar_app_keys
            .load()
            .contains(&(monitor.to_string(), app_key.to_string()))
    }

    pub fn shutdown(&self) {
        if let Ok(mut rt) = self.runtime.lock() {
            rt.permanently_shutdown = true;
            if let Some(bus) = rt.active_bus.take() {
                self.active_bus.store(None);
                bus.set_stage_enabled(false);
                bus.request_shutdown();
            }
        }
    }

    pub fn set_shell_anchors(&self, menubar: isize, dock: isize, popover: isize) {
        self.set_shell_overlay_anchors(vec![menubar, dock, popover], popover);
    }

    pub fn set_shell_overlay_anchors(&self, anchors: Vec<isize>, popover_hwnd: isize) {
        self.popover_hwnd.store(popover_hwnd, Ordering::Release);
        let mut dedup = Vec::with_capacity(anchors.len());
        for h in anchors {
            if h != 0 && !dedup.contains(&h) {
                dedup.push(h);
            }
        }
        self.shell_anchors.store(Arc::new(dedup));
    }

    pub fn set_reduce_motion_override(&self, enabled: bool) {
        self.reduce_motion_override.store(enabled, Ordering::Release);
        if let Some(bus) = self.active_bus.load().as_ref() {
            bus.set_reduce_motion_override(enabled);
            bus.post(BusEvent::ThemeOrMotionChanged);
        }
    }

    pub fn notify_theme_changed(&self) {
        self.post_if_active(BusEvent::ThemeOrMotionChanged);
    }

    pub fn set_desktop_widgets_hwnd(&self, hwnd: isize) {
        self.desktop_widgets_hwnd.store(hwnd, Ordering::Release);
    }

    pub fn set_desktop_widgets_hwnds(&self, hwnds: Vec<isize>) {
        let primary = hwnds.first().copied().unwrap_or(0);
        self.desktop_widgets_hwnd.store(primary, Ordering::Release);
        self.desktop_widgets_hwnds.store(Arc::new(hwnds));
    }

    /// Asynchronously asks desktop widgets to verify Z-order after wallpaper clicks or Stage Manager reveal-desktop.
    pub fn notify_desktop_revealed(&self) {
        let hwnds = self.desktop_widgets_hwnds.load();
        if !hwnds.is_empty() {
            for &hwnd in hwnds.iter() {
                if hwnd != 0 {
                    let _ = shell_compositor::post_desktop_widgets_zorder_sync(hwnd);
                }
            }
            return;
        }
        let hwnd = self.desktop_widgets_hwnd.load(Ordering::Acquire);
        if hwnd != 0 {
            let _ = shell_compositor::post_desktop_widgets_zorder_sync(hwnd);
        }
    }

    pub fn set_overlay_yield_state(
        &self,
        screenshot_yielded: bool,
        non_topmost_target_hwnd: Option<isize>,
        fullscreen_monitor_rects: Vec<(i32, i32, i32, i32)>,
    ) {
        self.overlay_yield.store(Arc::new(OverlayYieldSnapshot {
            screenshot_yielded,
            non_topmost_target_hwnd,
            fullscreen_monitor_rects: fullscreen_monitor_rects.clone(),
        }));
        if let Some(bus) = self.active_bus.load().as_ref() {
            bus.set_screenshot_yielded(screenshot_yielded);
            bus.post(BusEvent::OverlayYieldChanged {
                screenshot_yielded,
                non_topmost_target_hwnd,
                fullscreen_monitor_rects,
            });
        }
    }

    #[inline]
    pub(super) fn should_persist_config(&self) -> bool {
        self.runtime.lock().is_ok_and(|rt| rt.persist_to_disk)
    }

    #[inline]
    pub(super) fn reduce_motion_override(&self) -> bool {
        self.reduce_motion_override.load(Ordering::Acquire)
    }

    #[inline]
    pub(super) fn overlay_yield_snapshot(&self) -> OverlayYieldSnapshot {
        OverlayYieldSnapshot::clone(&self.overlay_yield.load())
    }

    #[inline]
    pub(super) fn shell_anchors(&self) -> Arc<Vec<isize>> {
        self.shell_anchors.load_full()
    }

    #[inline]
    pub(super) fn popover_hwnd(&self) -> isize {
        self.popover_hwnd.load(Ordering::Acquire)
    }
}

/// Owns the lazily-started Stage Manager `T1..T4` worker architecture and joins `T4` on drop.
pub struct StageManagerService {
    handle: StageManagerHandle,
}

impl StageManagerService {
    pub fn start(
        initial_own_hwnds: Vec<isize>,
        dock_icon_lookup: Option<DockIconLookupFn>,
        dismiss_popovers: Option<DismissPopoversFn>,
    ) -> Result<Self, String> {
        Self::start_internal(
            load_config_from_disk(),
            initial_own_hwnds,
            dock_icon_lookup,
            dismiss_popovers,
            true,
            #[cfg(test)]
            None,
        )
    }

    fn start_internal(
        initial_cfg: StageManagerConfig,
        initial_own_hwnds: Vec<isize>,
        dock_icon_lookup: Option<DockIconLookupFn>,
        dismiss_popovers: Option<DismissPopoversFn>,
        persist_to_disk: bool,
        #[cfg(test)] test_runner: Option<TestWorkerRunnerFn>,
    ) -> Result<Self, String> {
        let initial_enabled = initial_cfg.enabled;
        let own_set: HashSet<isize> = initial_own_hwnds.into_iter().filter(|&h| h != 0).collect();
        let runtime = Arc::new(Mutex::new(LazyStageRuntime {
            generation: 0,
            active_bus: None,
            worker: None,
            permanently_shutdown: false,
            persist_to_disk,
            dock_icon_lookup,
            dismiss_popovers,
            #[cfg(test)]
            test_runner,
        }));
        let handle = StageManagerHandle {
            active_bus: Arc::new(ArcSwapOption::empty()),
            config: Arc::new(ArcSwap::from_pointee(initial_cfg)),
            own_hwnds: Arc::new(Mutex::new(own_set)),
            sidebar_app_keys: Arc::new(ArcSwap::from_pointee(HashSet::new())),
            active_app_keys: Arc::new(ArcSwap::from_pointee(HashSet::new())),
            managed_hwnds: Arc::new(ArcSwap::from_pointee(HashSet::new())),
            hwnd_to_monitor: Arc::new(ArcSwap::from_pointee(HashMap::new())),
            shell_anchors: Arc::new(ArcSwap::from_pointee(Vec::new())),
            popover_hwnd: Arc::new(AtomicIsize::new(0)),
            desktop_widgets_hwnd: Arc::new(AtomicIsize::new(0)),
            desktop_widgets_hwnds: Arc::new(ArcSwap::from_pointee(Vec::new())),
            reduce_motion_override: Arc::new(AtomicBool::new(false)),
            overlay_yield: Arc::new(ArcSwap::from_pointee(OverlayYieldSnapshot::default())),
            live_workers: Arc::new(AtomicUsize::new(0)),
            runtime,
        };
        if initial_enabled {
            let mut rt = handle
                .runtime
                .lock()
                .map_err(|_| "StageManager runtime lock poisoned".to_string())?;
            handle.spawn_worker_locked(&mut rt)?;
        }
        Ok(Self { handle })
    }

    #[inline]
    pub fn handle(&self) -> StageManagerHandle {
        self.handle.clone()
    }

    /// Returns `true` when the lazy `T4` orchestrator worker is currently running or draining.
    #[inline]
    pub fn is_worker_active(&self) -> bool {
        self.handle.is_worker_active()
    }
}

impl Drop for StageManagerService {
    fn drop(&mut self) {
        self.handle.shutdown();
        let worker = self
            .handle
            .runtime
            .lock()
            .ok()
            .and_then(|mut rt| rt.worker.take());
        if let Some(j) = worker {
            let _ = j.join();
        }
    }
}

pub(super) struct OrchestratorState {
    pub(super) handle: StageManagerHandle,
    pub(super) bus: Arc<LockFreeShellBus>,
    pub(super) gpu: StageGpuShared,
    pub(super) icons: IconArrayGpuCache,
    pub(super) wgc: WgcCapturePool,
    pub(super) overlays: OverlayHostSet,
    pub(super) cloaks: WindowCloakTable,
    pub(super) flights: ActiveFlightController,
    pub(super) engine: StageManagerEngine,
    pub(super) topo: Vec<MonitorStageTopology>,
    pub(super) is_rdp: bool,
    pub(super) hovered_slot: HashMap<String, Option<usize>>,
    pub(super) hover_springs: HashMap<String, [Spring1D; STAGE_SIDEBAR_MAX_VISIBLE_GROUPS]>,
    pub(super) slot_y_springs: HashMap<String, [Option<Spring1D>; STAGE_SIDEBAR_MAX_VISIBLE_GROUPS]>,
    pub(super) slide_springs: HashMap<String, Spring1D>,
    pub(super) anim_states: HashMap<String, MonitorSidebarAnimState>,
    pub(super) rdp_peek_revealed: HashMap<String, bool>,
    pub(super) wake_expanded: HashMap<String, bool>,
    pub(super) wake_collapse_deadline: HashMap<String, Instant>,
    pub(super) pending_cloak_after_frame0: Vec<(String, Vec<isize>, Instant)>,
    pub(super) drag_visuals: StageDragVisualState,
    pub(super) last_drag_sample_at: Option<Instant>,
    pub(super) wgc_resume_after: Option<Instant>,
    pub(super) pending_post_drag_wgc_hwnd: Option<isize>,
    pub(super) post_drag_cloak_grace: HashMap<isize, Instant>,
    pub(super) proc_watch: ProcessExitWatcher,
    pub(super) saved_desk_rect_px: HashMap<isize, (i32, i32, i32, i32)>,
    pub(super) last_liveness_sweep_at: Instant,
    pub(super) dismiss_popovers: Option<DismissPopoversFn>,
    pub(super) dirty_monitors: HashSet<String>,
    pub(super) screenshot_yielded: bool,
    pub(super) screenshot_non_topmost_target: Option<isize>,
    pub(super) fullscreen_monitor_rects: Vec<(i32, i32, i32, i32)>,
    pub(super) wal: Option<WatchdogShmGuard>,
    pub(super) _icon_worker: StaIconWorker,
    pub(super) _winevent_guard: WinEventPumpGuard,
    pub(super) mouse_hook: MouseSeamHookGuard,
}

impl OrchestratorState {
    #[inline]
    pub(super) fn mark_monitor_dirty(&mut self, monitor: &str) {
        if !monitor.is_empty() {
            self.dirty_monitors.insert(monitor.to_string());
        }
    }

    pub(super) fn mark_all_monitors_dirty(&mut self) {
        for m in &self.topo {
            self.dirty_monitors.insert(m.device.clone());
        }
    }

    #[inline]
    pub(super) fn effective_reduce_motion(&self) -> bool {
        self.handle.reduce_motion_override() || query_system_reduce_motion()
    }
}

fn run_t4_orchestrator(
    handle: StageManagerHandle,
    bus: Arc<LockFreeShellBus>,
    dock_icon_lookup: Option<DockIconLookupFn>,
    dismiss_popovers: Option<DismissPopoversFn>,
) {
    let _dpi_guard = ThreadDpiAwarenessGuard::enter_per_monitor_v2();
    let Ok(gpu) = StageGpuShared::new() else {
        return;
    };
    let Ok(icons) = IconArrayGpuCache::new(&gpu) else {
        return;
    };
    if bus.is_shutdown() {
        return;
    }

    let wal = WatchdogShmGuard::create_and_spawn().ok();
    let icon_worker = StaIconWorker::spawn(Arc::clone(&bus), dock_icon_lookup);
    let winevent_guard = WinEventPumpGuard::start(Arc::clone(&bus));
    let mouse_hook = MouseSeamHookGuard::start(Arc::clone(&bus));
    let initial_cfg = handle.current_config();
    let yield_snap = handle.overlay_yield_snapshot();

    bus.set_stage_enabled(initial_cfg.enabled);
    bus.set_reduce_motion_override(handle.reduce_motion_override());
    bus.set_screenshot_yielded(yield_snap.screenshot_yielded);
    let mut st = OrchestratorState {
        wgc: WgcCapturePool::new(Arc::clone(&bus)),
        gpu,
        icons,
        overlays: OverlayHostSet::new(),
        cloaks: WindowCloakTable::default(),
        flights: ActiveFlightController::default(),
        engine: StageManagerEngine::new(initial_cfg.clone()),
        topo: Vec::new(),
        is_rdp: detect_rdp_or_remote_session(),
        hovered_slot: HashMap::new(),
        hover_springs: HashMap::new(),
        slot_y_springs: HashMap::new(),
        slide_springs: HashMap::new(),
        anim_states: HashMap::new(),
        rdp_peek_revealed: HashMap::new(),
        wake_expanded: HashMap::new(),
        wake_collapse_deadline: HashMap::new(),
        pending_cloak_after_frame0: Vec::new(),
        drag_visuals: StageDragVisualState::default(),
        last_drag_sample_at: None,
        wgc_resume_after: None,
        pending_post_drag_wgc_hwnd: None,
        post_drag_cloak_grace: HashMap::new(),
        proc_watch: ProcessExitWatcher::default(),
        saved_desk_rect_px: HashMap::new(),
        last_liveness_sweep_at: Instant::now(),
        dismiss_popovers,
        dirty_monitors: HashSet::new(),
        screenshot_yielded: yield_snap.screenshot_yielded,
        screenshot_non_topmost_target: yield_snap.non_topmost_target_hwnd,
        fullscreen_monitor_rects: yield_snap.fullscreen_monitor_rects,
        wal,
        _icon_worker: icon_worker,
        _winevent_guard: winevent_guard,
        mouse_hook,
        bus,
        handle,
    };

    if !st.bus.is_shutdown() && st.engine.config.enabled {
        rebuild_topology_and_hosts(&mut st);
        if st.screenshot_yielded {
            st.overlays
                .demote_all_below_screenshot(st.screenshot_non_topmost_target);
        }
        sync_all_windows_initial(&mut st);
        let eff = st.engine.enable_all();
        apply_effects(&mut st, eff);

        run_t4_event_loop(&mut st);
    }

    st.drag_visuals.external = None;
    st.last_drag_sample_at = None;
    st.wgc_resume_after = None;
    st.pending_post_drag_wgc_hwnd = None;
    st.post_drag_cloak_grace.clear();
    st.pending_cloak_after_frame0.clear();
    shell_compositor::set_shell_overlay_topmost_drag_paused(false);
    st.bus.set_stage_enabled(false);
    st.bus.set_wgc_drag_paused(false);
    st.bus.set_screenshot_yielded(false);
    let eff = st.engine.disable_all();
    apply_effects(&mut st, eff);
    let lingering = st.cloaks.cloaked_hwnds();
    if !lingering.is_empty() {
        reveal_incoming_group_atomically(&lingering, None, &mut st.cloaks, st.wal.as_ref());
    }
    st.proc_watch.clear_all();
    if st.overlays.hide_all(&st.gpu) {
        st.gpu.commit_dcomp();
    }
    st.wgc.close_all();
}

fn run_t4_event_loop(st: &mut OrchestratorState) {
    let mut last_tick = Instant::now();
    loop {
        let now_wait = Instant::now();
        let in_move_size = st.drag_visuals.external.is_some();
        let titlebar_drag = st
            .drag_visuals
            .external
            .as_ref()
            .is_some_and(|e| e.intent == super::drag_overlay::DragIntent::TitlebarMove);
        let animating = st.flights.is_animating()
            || any_spring_active(st)
            || !st.pending_cloak_after_frame0.is_empty();
        let timeout_ms = if titlebar_drag {
            32
        } else if in_move_size {
            INFINITE
        } else if animating {
            8
        } else {
            let mut next_ms: Option<u32> = st.wake_collapse_deadline.values().min().map(|&dl| {
                dl.saturating_duration_since(now_wait).as_millis().clamp(8, 260) as u32
            });
            if let Some(resume_dl) = st.wgc_resume_after {
                let wgc_ms = resume_dl
                    .saturating_duration_since(now_wait)
                    .as_millis()
                    .clamp(8, 250) as u32;
                next_ms = Some(next_ms.map_or(wgc_ms, |w| w.min(wgc_ms)));
            }
            if st.engine.config.enabled && !st.engine.windows.is_empty() {
                let sweep_due = st.last_liveness_sweep_at + Duration::from_millis(1000);
                let sweep_ms = sweep_due
                    .saturating_duration_since(now_wait)
                    .as_millis()
                    .clamp(8, 1000) as u32;
                next_ms = Some(next_ms.map_or(sweep_ms, |w| w.min(sweep_ms)));
            }
            next_ms.unwrap_or(INFINITE)
        };
        let wake_handles = [st.bus.wake_handle()];
        unsafe {
            let _ = MsgWaitForMultipleObjectsEx(
                Some(&wake_handles),
                timeout_ms,
                QS_ALLINPUT,
                MWMO_INPUTAVAILABLE,
            );
        }
        pump_t4_thread_messages();
        if st.bus.is_shutdown() {
            break;
        }

        let mut should_break = false;
        let mut pruned_this_batch = false;
        while let Some(ev) = st.bus.try_pop_event() {
            if !pruned_this_batch {
                if st.drag_visuals.external.is_none() {
                    prune_dead_windows(st);
                }
                pruned_this_batch = true;
            }
            if matches!(ev, BusEvent::Shutdown) {
                should_break = true;
                break;
            }
            handle_bus_event(st, ev);
        }
        if should_break || st.bus.is_shutdown() || !st.engine.config.enabled {
            break;
        }

        let now = Instant::now();
        let in_move_size_now = st.drag_visuals.external.is_some();
        if st.engine.config.enabled
            && !in_move_size_now
            && !st.engine.windows.is_empty()
            && now.saturating_duration_since(st.last_liveness_sweep_at) >= Duration::from_millis(1000)
        {
            prune_dead_windows(st);
        }
        let dt = if animating {
            now.saturating_duration_since(last_tick).as_secs_f32().clamp(0.001, 0.064)
        } else {
            0.001
        };
        last_tick = now;

        drain_pending_cloaks_after_frame0(st, now);
        if st
            .drag_visuals
            .external
            .as_ref()
            .is_some_and(|e| e.intent == super::drag_overlay::DragIntent::TitlebarMove)
            && st
                .last_drag_sample_at
                .is_none_or(|t| now.saturating_duration_since(t) >= Duration::from_millis(32))
        {
            st.last_drag_sample_at = Some(now);
            poll_external_drag_sample(st);
        }

        process_wake_collapse_deadlines(st, now);
        if !in_move_size_now {
            super::service_sidebar_input::reconcile_stale_sidebar_hover(st);
        }
        if !in_move_size_now && st.wgc_resume_after.is_some_and(|dl| now >= dl) {
            st.wgc_resume_after = None;
            let refresh_hwnd = st.pending_post_drag_wgc_hwnd.take();
            st.wgc.resume_after_drag(refresh_hwnd);
        }
        if st.engine.config.enabled && !in_move_size_now && st.wgc_resume_after.is_none() {
            sync_wgc_tiers(st, now);
            let updated_hwnds = st.wgc.drain_dirty_slots(&st.gpu, now);
            for h in updated_hwnds {
                if let Some(mon) = st.engine.windows.get(&h).map(|r| r.monitor_device.clone())
                    && st.overlays.sidebars.get(&mon).is_some_and(|s| s.is_visible_expanded())
                {
                    st.mark_monitor_dirty(&mon);
                }
            }
        }

        let reduce_motion = st.effective_reduce_motion();
        let tick_out = st.flights.tick(dt, reduce_motion, &st.wgc, now);
        process_flight_arrivals(st, tick_out);

        for mon in tick_springs(st, dt, reduce_motion) {
            st.mark_monitor_dirty(&mon);
        }
        let flight_mons: Vec<String> = st.flights.flights.iter().map(|fw| fw.monitor.clone()).collect();
        for mon in flight_mons {
            st.mark_monitor_dirty(&mon);
        }
        if !in_move_size_now {
            let visible_flights: Vec<String> = st
                .overlays
                .flights
                .iter()
                .filter(|&(_, win)| win.is_visible())
                .map(|(mon, _)| mon.clone())
                .collect();
            for mon in visible_flights {
                st.mark_monitor_dirty(&mon);
            }
        }

        if !st.dirty_monitors.is_empty() {
            render_all_monitors(st);
        }
    }
}

fn pump_t4_thread_messages() {
    let mut msg = MSG::default();
    while unsafe { PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE) }.as_bool() {
        unsafe {
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
    }
}

pub(super) fn now_epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub(super) fn snapshot_own_hwnds(st: &OrchestratorState) -> HashSet<isize> {
    let mut set = st
        .handle
        .own_hwnds
        .lock()
        .map(|g| g.clone())
        .unwrap_or_default();
    st.overlays.collect_own_hwnds(&mut set);
    set
}

pub(super) fn sync_all_windows_initial(st: &mut OrchestratorState) {
    let own = snapshot_own_hwnds(st);
    let cloaked_set: HashSet<isize> = st.cloaks.cloaked_hwnds().into_iter().collect();
    let fg_hwnd = query_foreground_root_owner_hwnd();
    let records = enumerate_stage_windows(&own, &cloaked_set);
    for rec in &records {
        register_record_bookkeeping(st, rec);
    }
    st.engine.seed_initial_windows(records, fg_hwnd);
}

pub(super) fn rebuild_topology_and_hosts(st: &mut OrchestratorState) {
    st.topo = build_multi_monitor_topology(
        &enumerate_monitor_geo_inputs(),
        st.engine.config.force_left_on_all_monitors,
    );
    let active_names: Vec<String> = st.topo.iter().map(|m| m.device.clone()).collect();
    st.overlays.retain_monitors(&active_names);
    for m in &st.topo {
        let preset = st.engine.config.spring_preset;
        st.hover_springs.entry(m.device.clone()).or_insert_with(|| {
            std::array::from_fn(|_| Spring1D::hover_for_preset(0.0, preset))
        });
        st.anim_states
            .entry(m.device.clone())
            .or_insert_with(|| MonitorSidebarAnimState::new(preset));
        st.slide_springs
            .entry(m.device.clone())
            .or_insert_with(|| Spring1D::sidebar_slide(1.0));
        if !st.overlays.sidebars.contains_key(&m.device)
            && let Ok(sidebar) = StageSidebarWindow::new(
                &st.gpu,
                m.device.clone(),
                (m.monitor_rect_phys.0, m.monitor_rect_phys.1),
                m.scale,
                Arc::clone(&st.bus),
            )
        {
            st.overlays.sidebars.insert(m.device.clone(), sidebar);
        }
        if !st.overlays.flights.contains_key(&m.device) {
            let size_phys = compute_physical_swapchain_size(
                m.monitor_rect_dip.width(),
                m.monitor_rect_dip.height(),
                m.scale,
            );
            if let Ok(flight) = StageFlightCanvasWindow::new(
                &st.gpu,
                (m.monitor_rect_phys.0, m.monitor_rect_phys.1),
                size_phys,
            ) {
                st.overlays.flights.insert(m.device.clone(), flight);
            }
        }
    }
    st.mark_all_monitors_dirty();
    publish_seams_to_bus(st);
}

pub(super) fn publish_seams_to_bus(st: &OrchestratorState) {
    let barriers = st.topo.iter().filter_map(|m| m.barrier).collect::<Vec<_>>();
    let want_hook = st.engine.config.enabled
        && (!barriers.is_empty() || st.engine.config.click_wallpaper_to_reveal_desktop);
    st.bus.publish_seams(SeamBarrierSnapshot {
        enabled: st.engine.config.enabled,
        is_rdp_session: st.is_rdp,
        is_elevated_drag_exempt: false,
        barriers,
    });
    st.mouse_hook
        .sync_requirements(want_hook, st.engine.config.click_wallpaper_to_reveal_desktop);
}

#[cfg(test)]
mod lazy_tests {
    use super::*;
    use windows::Win32::System::Threading::WaitForSingleObject;

    fn wait_until(timeout: Duration, mut pred: impl FnMut() -> bool) -> bool {
        let dl = Instant::now() + timeout;
        while Instant::now() < dl {
            if pred() {
                return true;
            }
            thread::sleep(Duration::from_millis(5));
        }
        pred()
    }

    #[test]
    fn disabled_start_spawns_zero_workers_and_preserves_dormant_state() {
        let cfg = StageManagerConfig { enabled: false, ..Default::default() };
        let svc = StageManagerService::start_internal(cfg, vec![0x101, 0], None, None, false, None)
            .expect("dormant start");
        let h = svc.handle();

        assert!(!svc.is_worker_active());
        assert!(!h.is_enabled());
        assert_eq!(h.runtime.lock().unwrap().generation, 0);

        h.register_own_hwnd(0x102);
        h.unregister_own_hwnd(0x101);
        h.set_shell_overlay_anchors(vec![0x201, 0x202, 0x201, 0], 0x202);
        h.set_desktop_widgets_hwnds(vec![0x301, 0x302]);
        h.set_overlay_yield_state(true, Some(0x401), vec![(0, 0, 1920, 1080)]);
        h.set_reduce_motion_override(true);
        h.notify_display_changed();
        h.notify_theme_changed();
        h.on_dock_app_click("MON1", "app", false);
        h.eject_or_stash_active_app("MON1", "app");
        h.update_config(StageManagerConfig {
            enabled: false,
            show_recent_apps_sidebar: false,
            ..Default::default()
        });

        assert!(!svc.is_worker_active());
        assert_eq!(h.runtime.lock().unwrap().generation, 0);
        assert!(h.own_hwnds.lock().unwrap().contains(&0x102));
        assert!(!h.own_hwnds.lock().unwrap().contains(&0x101));
        assert_eq!(h.shell_anchors().as_slice(), &[0x201, 0x202]);
        assert_eq!(h.popover_hwnd(), 0x202);
        assert_eq!(h.desktop_widgets_hwnds.load().as_slice(), &[0x301, 0x302]);
        assert_eq!(
            h.overlay_yield_snapshot(),
            OverlayYieldSnapshot {
                screenshot_yielded: true,
                non_topmost_target_hwnd: Some(0x401),
                fullscreen_monitor_rects: vec![(0, 0, 1920, 1080)],
            }
        );
        assert!(h.reduce_motion_override());
        assert!(!h.current_config().show_recent_apps_sidebar);
    }

    #[test]
    fn lazy_start_via_hotkey_and_config_inherits_dormant_state_and_reclaims_on_disable() {
        let starts = Arc::new(AtomicUsize::new(0));
        let seen = Arc::new(Mutex::new(None::<(bool, OverlayYieldSnapshot, Vec<isize>, Vec<isize>, bool)>));
        let starts_cb = Arc::clone(&starts);
        let seen_cb = Arc::clone(&seen);
        let runner: TestWorkerRunnerFn = Arc::new(move |h, bus| {
            starts_cb.fetch_add(1, Ordering::AcqRel);
            let own = h.own_hwnds.lock().unwrap().contains(&0x501);
            *seen_cb.lock().unwrap() = Some((
                h.reduce_motion_override() && bus.is_reduce_motion_override(),
                h.overlay_yield_snapshot(),
                h.shell_anchors().as_ref().clone(),
                h.desktop_widgets_hwnds.load().as_ref().clone(),
                own && bus.is_screenshot_yielded() && bus.is_stage_enabled(),
            ));
            while !bus.is_shutdown() {
                unsafe {
                    let _ = WaitForSingleObject(bus.wake_handle(), 50);
                }
            }
        });

        let svc = StageManagerService::start_internal(
            StageManagerConfig { enabled: false, ..Default::default() },
            vec![0x501],
            None,
            None,
            false,
            Some(runner),
        )
        .expect("start");
        let h = svc.handle();
        assert!(!svc.is_worker_active());
        assert_eq!(starts.load(Ordering::Acquire), 0);

        h.set_shell_overlay_anchors(vec![0x601, 0x602], 0x602);
        h.set_desktop_widgets_hwnds(vec![0x701]);
        h.set_overlay_yield_state(true, Some(0x801), vec![(0, 0, 2560, 1440)]);
        h.set_reduce_motion_override(true);

        // Hotkey toggle while dormant must flip config to enabled and lazily start T4.
        h.notify_hotkey_toggle();
        assert!(h.is_enabled());
        assert!(wait_until(Duration::from_secs(2), || starts.load(Ordering::Acquire) == 1));
        assert!(svc.is_worker_active());
        let snap = seen.lock().unwrap().clone().expect("worker observed state");
        assert_eq!(
            snap,
            (
                true,
                OverlayYieldSnapshot {
                    screenshot_yielded: true,
                    non_topmost_target_hwnd: Some(0x801),
                    fullscreen_monitor_rects: vec![(0, 0, 2560, 1440)],
                },
                vec![0x601, 0x602],
                vec![0x701],
                true,
            )
        );

        // Hotkey toggle while active must disable and reclaim worker completely.
        h.notify_hotkey_toggle();
        assert!(!h.is_enabled());
        assert!(wait_until(Duration::from_secs(2), || !svc.is_worker_active()));

        // Re-enable via update_config, then disable via toggle_enabled.
        h.update_config(StageManagerConfig { enabled: true, ..Default::default() });
        assert!(wait_until(Duration::from_secs(2), || starts.load(Ordering::Acquire) == 2));
        let after = h.toggle_enabled();
        assert!(!after.enabled);
        assert!(wait_until(Duration::from_secs(2), || !svc.is_worker_active()));
    }

    #[test]
    fn rapid_toggle_generation_handoff_never_overlaps_or_blocks_caller() {
        let concurrent = Arc::new(AtomicUsize::new(0));
        let max_concurrent = Arc::new(AtomicUsize::new(0));
        let entered = Arc::new(AtomicUsize::new(0));
        let c_cb = Arc::clone(&concurrent);
        let m_cb = Arc::clone(&max_concurrent);
        let e_cb = Arc::clone(&entered);

        let runner: TestWorkerRunnerFn = Arc::new(move |_h, bus| {
            let cur = c_cb.fetch_add(1, Ordering::AcqRel) + 1;
            m_cb.fetch_max(cur, Ordering::AcqRel);
            e_cb.fetch_add(1, Ordering::AcqRel);
            thread::sleep(Duration::from_millis(4));
            while !bus.is_shutdown() {
                unsafe {
                    let _ = WaitForSingleObject(bus.wake_handle(), 20);
                }
            }
            thread::sleep(Duration::from_millis(2));
            c_cb.fetch_sub(1, Ordering::AcqRel);
        });

        let svc = StageManagerService::start_internal(
            StageManagerConfig { enabled: false, ..Default::default() },
            vec![],
            None,
            None,
            false,
            Some(runner),
        )
        .expect("start");
        let h = svc.handle();

        // 25 rapid toggles end in enabled=true; caller must never block on join().
        let t0 = Instant::now();
        for _ in 0..25 {
            let _ = h.toggle_enabled();
        }
        assert!(t0.elapsed() < Duration::from_millis(500));
        assert!(h.is_enabled());
        assert!(wait_until(Duration::from_secs(3), || {
            entered.load(Ordering::Acquire) >= 1 && concurrent.load(Ordering::Acquire) == 1
        }));
        assert_eq!(max_concurrent.load(Ordering::Acquire), 1);

        // Final disable reclaims all workers; Drop joins cleanly with zero overlap.
        let _ = h.toggle_enabled();
        assert!(wait_until(Duration::from_secs(3), || !svc.is_worker_active()));
        drop(svc);
        assert_eq!(concurrent.load(Ordering::Acquire), 0);
        assert_eq!(max_concurrent.load(Ordering::Acquire), 1);
    }
}
