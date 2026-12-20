//! `T4` bus event dispatcher, Frame-0 cover-then-cloak pipeline ("先盖后藏"), 16ms drag-merge
//! sampler, popover dismissal, and Win32 effect executor split from [`super::service`].

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::time::{Duration, Instant};

use shell_ui::{
    Rect2D, STAGE_FLIGHT_START_GUARD_MS, STAGE_SIDEBAR_WINDOW_WIDTH_DIP, SidebarEdge, StageEffect,
    StageManagerConfig, StageWindowRecord,
};
use shell_win32::read_apps_use_light_theme;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::UI::WindowsAndMessaging::{
    GetClassNameW, GetCursorPos, GetForegroundWindow, GetWindowRect, GetWindowThreadProcessId,
    IsIconic, IsWindow, SMTO_ABORTIFHUNG, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
    SendMessageTimeoutW, SetWindowPos,
};

use super::bus::{BusEvent, rect_phys_to_dip};
use super::cloak::{
    FlightHandoffPolicy, cloak_window_zero_flicker, pre_warm_incoming_iconic_window,
    reveal_incoming_group_atomically, self_heal_cloaked_window_before_remove,
};
use super::drag_freeze::{
    handle_move_size_end, handle_move_size_start, should_defer_cloak_purge_during_drag,
};
use super::flight_ctrl::FlightTickOutput;
use super::filter::{
    SingleProbe, probe_single_window, query_extended_or_window_rect,
    query_reliable_desktop_rect_px,
};
use super::flight_launch::launch_routed_flights;
use super::process_watch::is_managed_window_alive;
use super::service::{
    OrchestratorState, now_epoch_ms, rebuild_topology_and_hosts, save_config_to_disk,
    snapshot_own_hwnds, sync_all_windows_initial,
};
use super::service_render::{render_monitor_flight, render_monitor_sidebar};
use super::service_sidebar_input::{
    handle_overlay_click_px, handle_overlay_hover_leave, handle_overlay_hover_move_px,
    handle_overlay_right_click_px, handle_sidebar_drag_end, handle_sidebar_drag_move,
    handle_sidebar_drag_start,
};
use super::sidebar_fan::sync_spring_preset_and_pulse;
use super::topology::{clamp_window_rect_to_monitor_work_area, is_minimized_or_sentinel_rect};

pub(super) fn handle_bus_event(st: &mut OrchestratorState, ev: BusEvent) {
    let now_ms = now_epoch_ms();
    match ev {
        BusEvent::Shutdown => {}
        BusEvent::ConfigUpdated(cfg) => apply_config_change(st, cfg, now_ms),
        BusEvent::HotkeyToggleStageManager => {
            let mut cfg = st.engine.config.clone();
            cfg.enabled = !cfg.enabled;
            st.handle.config.store(std::sync::Arc::new(cfg.clone()));
            if st.handle.should_persist_config() {
                save_config_to_disk(&cfg);
            }
            apply_config_change(st, cfg, now_ms);
        }
        BusEvent::DisplayTopologyChanged => {
            st.is_rdp = super::topology::detect_rdp_or_remote_session();
            rebuild_topology_and_hosts(st);
            if st.engine.config.enabled {
                sync_all_windows_initial(st);
                let eff = st.engine.enable_all();
                apply_effects(st, eff);
            }
            st.mark_all_monitors_dirty();
        }
        BusEvent::IconTextureReady { app_key, rgba_mip0_128 } => {
            if st.icons.on_icon_ready(&st.gpu, &app_key, rgba_mip0_128) {
                st.mark_all_monitors_dirty();
            }
        }
        BusEvent::WinDestroy(hwnd)
        | BusEvent::WindowClosed(hwnd)
        | BusEvent::ShellWindowDestroyed(hwnd) => {
            if st.engine.is_tracked(hwnd) || st.cloaks.contains(hwnd) {
                purge_window_completely(st, hwnd);
            }
        }
        BusEvent::WinHide(hwnd) | BusEvent::WinCloaked(hwnd) => {
            let now = Instant::now();
            st.post_drag_cloak_grace.retain(|_, &mut dl| dl > now);
            let h = HWND(hwnd as *mut c_void);
            let active_drag_hwnd = st.drag_visuals.external.as_ref().map(|e| e.hwnd);
            let in_grace = st.post_drag_cloak_grace.get(&hwnd).is_some_and(|&dl| now < dl);
            let handle_alive = unsafe { IsWindow(Some(h)).as_bool() };
            if should_defer_cloak_purge_during_drag(hwnd, active_drag_hwnd, in_grace, handle_alive) {
                return;
            }
            if let Some(rec) = st.engine.windows.get(&hwnd).cloned()
                && !is_managed_window_alive(h, rec.owner_pid, st.cloaks.is_our_dwm_cloak(hwnd))
            {
                purge_window_completely(st, hwnd);
            }
        }
        BusEvent::ProcessTerminated(pid) => {
            st.proc_watch.remove_pid(pid);
            for hwnd in st.engine.hwnds_for_pid(pid) {
                purge_window_completely(st, hwnd);
            }
        }
        BusEvent::WinShow(hwnd) if !st.screenshot_yielded => handle_win_show(st, hwnd),
        BusEvent::WinForeground(hwnd) => {
            if st.screenshot_yielded {
                return;
            }
            if st.engine.config.enabled
                && !st.engine.is_tracked(hwnd)
                && !st.engine.is_self_mutated(hwnd, now_ms)
            {
                handle_win_show_with_focus(st, hwnd, true);
            }
            let is_cloaked = st.cloaks.contains(hwnd);
            let eff = st
                .engine
                .on_external_foreground_with_cloak_hint(hwnd, now_ms, is_cloaked);
            for e in &eff {
                if let StageEffect::ShowWindowGroup { monitor, .. } = e {
                    st.flights.cancel_incoming_for_monitor(monitor);
                }
            }
            apply_effects(st, eff);
            st.mark_all_monitors_dirty();
        }
        BusEvent::PreMinimizeSnapshot { hwnd, bgra, width, height } => {
            if st.engine.is_tracked(hwnd) {
                let _ = st.wgc.upload_external_bgra(&st.gpu, hwnd, &bgra, width, height);
            }
        }
        BusEvent::WinMinimizeStart(hwnd) => {
            if st.cloaks.contains(hwnd) {
                st.wgc.freeze_thumbnail(hwnd);
                return;
            }
            if !unsafe { IsIconic(HWND(hwnd as *mut c_void)).as_bool() } {
                let _ = st.wgc.capture_fresh_before_cloak(&st.gpu, hwnd);
            }
            st.wgc.freeze_thumbnail(hwnd);
            let eff = st.engine.on_minimize_started(hwnd, now_ms);
            apply_effects(st, eff);
            st.mark_all_monitors_dirty();
        }
        BusEvent::WinMoveSizeStart(hwnd) => handle_move_size_start(st, hwnd),
        BusEvent::WinMoveSizeEnd(hwnd) => handle_move_size_end(st, hwnd),
        BusEvent::ThemeOrMotionChanged => st.mark_all_monitors_dirty(),
        BusEvent::OverlayYieldChanged {
            screenshot_yielded,
            non_topmost_target_hwnd,
            fullscreen_monitor_rects,
        } => handle_overlay_yield_changed(
            st,
            screenshot_yielded,
            non_topmost_target_hwnd,
            fullscreen_monitor_rects,
        ),
        other => handle_interaction_bus_event(st, other, now_ms),
    }
}

fn handle_interaction_bus_event(st: &mut OrchestratorState, ev: BusEvent, now_ms: u64) {
    if st.screenshot_yielded
        && !matches!(ev, BusEvent::DockAppClick { .. } | BusEvent::DockStashActiveApp { .. })
    {
        return;
    }
    match ev {
        BusEvent::SidebarWakeHoverEnter { monitor } => {
            prune_dead_windows(st);
            st.wake_expanded.insert(monitor.clone(), true);
            st.wake_collapse_deadline.remove(&monitor);
            st.mark_monitor_dirty(&monitor);
        }
        BusEvent::SidebarScrollWheel { monitor, delta_steps } => {
            if let Some(ws) = st.engine.workspaces.get_mut(&monitor)
                && ws.scroll_sidebar(delta_steps)
            {
                st.hovered_slot.insert(monitor.clone(), None);
                st.mark_monitor_dirty(&monitor);
            }
        }
        BusEvent::OverlayHoverMovePx { monitor, client_px } => {
            handle_overlay_hover_move_px(st, &monitor, client_px);
        }
        BusEvent::OverlayHoverMove { monitor, cursor_dip } => {
            let scale = st
                .topo
                .iter()
                .find(|t| t.device == monitor)
                .map_or(1.0, |t| t.scale.max(0.5));
            handle_overlay_hover_move_px(
                st,
                &monitor,
                ((cursor_dip.0 * scale).round() as i32, (cursor_dip.1 * scale).round() as i32),
            );
        }
        BusEvent::OverlayHoverLeave { monitor } => handle_overlay_hover_leave(st, &monitor),
        BusEvent::OverlayClickPx { monitor, client_px, shift_held } => {
            dismiss_popovers_now(st);
            handle_overlay_click_px(st, &monitor, client_px, shift_held);
        }
        BusEvent::OverlayRightClickPx { monitor, client_px, shift_held } => {
            dismiss_popovers_now(st);
            handle_overlay_right_click_px(st, &monitor, client_px, shift_held);
        }
        BusEvent::OverlayClick { monitor, cursor_dip, shift_held } => {
            dismiss_popovers_now(st);
            let scale = st
                .topo
                .iter()
                .find(|t| t.device == monitor)
                .map_or(1.0, |t| t.scale.max(0.5));
            handle_overlay_click_px(
                st,
                &monitor,
                ((cursor_dip.0 * scale).round() as i32, (cursor_dip.1 * scale).round() as i32),
                shift_held,
            );
        }
        BusEvent::OverlayDragOutMerge { monitor, slot_idx, dist_dip } => {
            let eff = st.engine.drag_sidebar_slot_out(&monitor, slot_idx, dist_dip);
            apply_effects(st, eff);
            st.mark_monitor_dirty(&monitor);
        }
        BusEvent::SidebarDragStart { monitor, slot_idx, client_px, screen_phys } => {
            handle_sidebar_drag_start(st, &monitor, slot_idx, client_px, screen_phys);
        }
        BusEvent::SidebarDragMove { monitor, screen_phys } => {
            handle_sidebar_drag_move(st, &monitor, screen_phys);
        }
        BusEvent::SidebarDragEnd { monitor, screen_phys, cancelled } => {
            handle_sidebar_drag_end(st, &monitor, screen_phys, cancelled);
        }
        BusEvent::OverlayRdpPillClick { monitor } => {
            let cur = st.rdp_peek_revealed.get(&monitor).copied().unwrap_or(false);
            st.rdp_peek_revealed.insert(monitor.clone(), !cur);
            st.mark_monitor_dirty(&monitor);
        }
        BusEvent::SeamDwellTimeout { mon_idx } => {
            if let Some(dev) = st.topo.get(mon_idx).map(|m| m.device.clone()) {
                st.rdp_peek_revealed.insert(dev.clone(), true);
                st.mark_monitor_dirty(&dev);
            }
        }
        BusEvent::ExternalPointerDown { pt_phys } => {
            if !point_in_popover_rect(st.handle.popover_hwnd(), pt_phys) {
                dismiss_popovers_now(st);
            }
        }
        BusEvent::ExternalPointerClick { pt_phys, target_hwnd, move_px } => {
            if is_desktop_icon_selected_on_click(target_hwnd) {
                return;
            }
            if let Some(dev) = monitor_for_phys_point(st, pt_phys) {
                let eff = st.engine.on_desktop_wallpaper_click(&dev, move_px);
                if !eff.is_empty() {
                    apply_effects(st, eff);
                    st.handle.notify_desktop_revealed();
                    st.mark_monitor_dirty(&dev);
                }
            }
        }
        BusEvent::DesktopWallpaperClick { mon_idx, move_px } => {
            if let Some(dev) = st.topo.get(mon_idx).map(|m| m.device.clone()) {
                let eff = st.engine.on_desktop_wallpaper_click(&dev, move_px);
                if !eff.is_empty() {
                    apply_effects(st, eff);
                    st.handle.notify_desktop_revealed();
                    st.mark_monitor_dirty(&dev);
                }
            }
        }
        BusEvent::DockAppClick { monitor, app_key, alt_held } => {
            let eff = st.engine.on_dock_app_click(&monitor, &app_key, alt_held);
            apply_effects(st, eff);
            st.mark_monitor_dirty(&monitor);
        }
        BusEvent::DockStashActiveApp { monitor, app_key } => {
            let eff = st.engine.eject_or_stash_active_app(&monitor, &app_key, now_ms);
            apply_effects(st, eff);
            st.mark_monitor_dirty(&monitor);
        }
        _ => {}
    }
}

pub(super) fn register_record_bookkeeping(st: &mut OrchestratorState, rec: &StageWindowRecord) {
    if rec.owner_pid != 0 && !st.engine.windows.contains_key(&rec.hwnd) {
        st.proc_watch.watch_pid(rec.owner_pid, &st.bus);
    }
    if !rec.is_minimized {
        st.cloaks.record_healthy_orig_style(rec.hwnd);
        let h = HWND(rec.hwnd as *mut c_void);
        let rc = query_extended_or_window_rect(h);
        let px = (rc.left, rc.top, rc.right, rc.bottom);
        if !is_minimized_or_sentinel_rect(false, px) {
            st.saved_desk_rect_px.insert(rec.hwnd, px);
        }
    }
}

/// Complete leak-free teardown for dead/closed/cloaked windows across all subsystems.
pub(super) fn purge_window_completely(st: &mut OrchestratorState, hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let rec_opt = st.engine.windows.get(&hwnd).cloned();
    if rec_opt.is_none() && !st.cloaks.contains(hwnd) {
        return;
    }
    release_window_external_resources(st, hwnd, rec_opt.as_ref());
    let eff = st.engine.remove_window(hwnd);
    apply_effects(st, eff);
    if let Some(rec) = rec_opt {
        st.mark_monitor_dirty(&rec.monitor_device);
    }
    st.mark_all_monitors_dirty();
}

pub(super) fn release_window_external_resources(
    st: &mut OrchestratorState,
    hwnd: isize,
    rec_opt: Option<&StageWindowRecord>,
) {
    st.wgc.remove_window(hwnd);
    if let Some(rec) = rec_opt {
        st.icons.release_ref(&rec.app_key);
        if rec.owner_pid != 0 {
            st.proc_watch.release_pid(rec.owner_pid);
        }
    }
    st.flights.remove_hwnd(hwnd);
    for (_, hwnds, _) in &mut st.pending_cloak_after_frame0 {
        hwnds.retain(|&h| h != hwnd);
    }
    st.pending_cloak_after_frame0.retain(|(_, hwnds, _)| !hwnds.is_empty());
    if st.drag_visuals.external.as_ref().is_some_and(|e| e.hwnd == hwnd) {
        st.drag_visuals.external = None;
        st.last_drag_sample_at = None;
        shell_compositor::set_shell_overlay_topmost_drag_paused(false);
        st.wgc.resume_after_drag(None);
    }
    st.post_drag_cloak_grace.remove(&hwnd);
    self_heal_cloaked_window_before_remove(hwnd, &mut st.cloaks, st.wal.as_ref());
    st.cloaks.remove(hwnd);
    if let Some(ref shm) = st.wal {
        shm.table().unregister_after_reveal(hwnd);
    }
    st.saved_desk_rect_px.remove(&hwnd);
}

/// Nanosecond liveness sweep across all tracked HWNDs using ABA PID validation.
pub(super) fn prune_dead_windows(st: &mut OrchestratorState) {
    let now = Instant::now();
    st.last_liveness_sweep_at = now;
    st.post_drag_cloak_grace.retain(|_, &mut dl| dl > now);
    if !st.engine.config.enabled || st.engine.windows.is_empty() {
        return;
    }
    let active_drag_hwnd = st.drag_visuals.external.as_ref().map(|e| e.hwnd);
    let snapshot: Vec<(isize, u32)> = st
        .engine
        .windows
        .iter()
        .map(|(&h, r)| (h, r.owner_pid))
        .collect();
    for (hwnd, expected_pid) in snapshot {
        let h = HWND(hwnd as *mut c_void);
        let in_grace = st.post_drag_cloak_grace.get(&hwnd).is_some_and(|&dl| now < dl);
        if should_defer_cloak_purge_during_drag(
            hwnd,
            active_drag_hwnd,
            in_grace,
            unsafe { IsWindow(Some(h)).as_bool() },
        ) {
            continue;
        }
        let is_our_dwm = st.cloaks.is_our_dwm_cloak(hwnd);
        if !is_managed_window_alive(h, expected_pid, is_our_dwm) {
            purge_window_completely(st, hwnd);
        }
    }
}

fn dismiss_popovers_now(st: &OrchestratorState) {
    if let Some(cb) = &st.dismiss_popovers {
        cb();
    }
}

fn point_in_popover_rect(pop_hwnd: isize, pt: (i32, i32)) -> bool {
    if pop_hwnd == 0 || !unsafe { IsWindow(Some(HWND(pop_hwnd as *mut c_void))).as_bool() } {
        return false;
    }
    let mut rc = RECT::default();
    if unsafe { GetWindowRect(HWND(pop_hwnd as *mut c_void), &mut rc) }.is_err() {
        return false;
    }
    pt.0 >= rc.left && pt.0 <= rc.right && pt.1 >= rc.top && pt.1 <= rc.bottom
}

pub(super) fn monitor_for_phys_point(st: &OrchestratorState, pt: (i32, i32)) -> Option<String> {
    st.topo
        .iter()
        .find(|m| {
            pt.0 >= m.monitor_rect_phys.0
                && pt.0 < m.monitor_rect_phys.2
                && pt.1 >= m.monitor_rect_phys.1
                && pt.1 < m.monitor_rect_phys.3
        })
        .or_else(|| st.topo.first())
        .map(|m| m.device.clone())
}

/// Returns `true` when `target_hwnd` is the Explorer desktop `SysListView32` and at least one
/// desktop icon is selected on button-up (meaning the user clicked an icon, not blank wallpaper).
fn is_desktop_icon_selected_on_click(target_hwnd: isize) -> bool {
    const LVM_GETSELECTEDCOUNT: u32 = 0x1032;
    if target_hwnd == 0 {
        return false;
    }
    let hwnd = HWND(target_hwnd as *mut c_void);
    let mut cls_buf = [0u16; 32];
    let len = unsafe { GetClassNameW(hwnd, &mut cls_buf) };
    if len <= 0
        || !String::from_utf16_lossy(&cls_buf[..len as usize]).eq_ignore_ascii_case("SysListView32")
    {
        return false;
    }
    let mut sel_count: usize = 0;
    let ok = unsafe {
        SendMessageTimeoutW(
            hwnd,
            LVM_GETSELECTEDCOUNT,
            WPARAM(0),
            LPARAM(0),
            SMTO_ABORTIFHUNG,
            15,
            Some(&mut sel_count),
        )
    };
    ok.0 != 0 && sel_count > 0
}

pub(super) fn handle_win_show(st: &mut OrchestratorState, hwnd: isize) {
    handle_win_show_with_focus(st, hwnd, false);
}

fn handle_win_show_with_focus(st: &mut OrchestratorState, hwnd: isize, force_foreground: bool) {
    if !st.engine.config.enabled {
        return;
    }
    let now_ms = now_epoch_ms();
    let was_in_background_sidebar = st
        .engine
        .windows
        .get(&hwnd)
        .and_then(|r| st.engine.workspaces.get(&r.monitor_device))
        .is_some_and(|ws| {
            ws.sidebar_lru.iter().any(|&sid| {
                Some(sid) != ws.active_stage
                    && ws.groups.get(&sid).is_some_and(|g| g.contains_hwnd(hwnd))
            })
        });
    let own = snapshot_own_hwnds(st);
    let cloaked_set: HashSet<isize> = st.cloaks.cloaked_hwnds().into_iter().collect();
    if let SingleProbe::Record(rec) =
        probe_single_window(HWND(hwnd as *mut c_void), &own, &cloaked_set)
    {
        let mon = rec.monitor_device.clone();
        let is_unminimized = !rec.is_minimized;
        let is_foreground = if force_foreground {
            true
        } else {
            let fg = unsafe { GetForegroundWindow() };
            let fg_raw = fg.0 as isize;
            if fg_raw == hwnd {
                true
            } else if fg_raw != 0 && rec.owner_pid != 0 {
                let mut fg_pid = 0u32;
                unsafe {
                    let _ = GetWindowThreadProcessId(fg, Some(&mut fg_pid));
                }
                fg_pid == rec.owner_pid
            } else {
                false
            }
        };
        register_record_bookkeeping(st, &rec);
        let eff = st.engine.upsert_window_with_focus(rec, is_foreground);
        apply_effects(st, eff);

        // If a background window was externally restored onto the visible desktop (e.g., via tray
        // icon or hotkey without firing `EVENT_SYSTEM_FOREGROUND`), promote its group cleanly so
        // desktop visibility and FSM state never desynchronize.
        let uncloaked_or_min_fallback =
            !st.cloaks.contains(hwnd) || st.cloaks.is_minimized_fallback(hwnd);
        if was_in_background_sidebar
            && is_unminimized
            && uncloaked_or_min_fallback
            && !st.engine.is_self_mutated(hwnd, now_ms)
            && !st.flights.flying_hwnds().contains(&hwnd)
        {
            let fg_eff = st
                .engine
                .on_external_foreground_with_cloak_hint(hwnd, now_ms, false);
            apply_effects(st, fg_eff);
        }
        st.mark_monitor_dirty(&mon);
    }
}

fn apply_config_change(st: &mut OrchestratorState, new_cfg: StageManagerConfig, now_ms: u64) {
    let was_enabled = st.engine.config.enabled;
    let prev_preset = st.engine.config.spring_preset;
    st.bus.set_stage_enabled(new_cfg.enabled);
    let force_changed =
        st.engine.config.force_left_on_all_monitors != new_cfg.force_left_on_all_monitors;
    let live_eff = st.engine.apply_config_update(new_cfg.clone(), now_ms);
    if !new_cfg.anim_mode.expand_on_hover() {
        for anim in st.anim_states.values_mut() {
            anim.hovered_hwnd = None;
            for f in &mut anim.fan_springs {
                f.set_target_with_deadzone(0.0, 0.001);
            }
        }
    }
    if prev_preset != new_cfg.spring_preset {
        sync_spring_preset_and_pulse(st, new_cfg.spring_preset, true);
    }

    if force_changed {
        rebuild_topology_and_hosts(st);
    } else {
        super::service::publish_seams_to_bus(st);
    }

    if !was_enabled && new_cfg.enabled {
        sync_all_windows_initial(st);
        let eff = st.engine.enable_all();
        apply_effects(st, eff);
    } else if was_enabled && !new_cfg.enabled {
        st.drag_visuals.external = None;
        st.last_drag_sample_at = None;
        st.wgc_resume_after = None;
        st.pending_post_drag_wgc_hwnd = None;
        st.post_drag_cloak_grace.clear();
        shell_compositor::set_shell_overlay_topmost_drag_paused(false);
        st.bus.set_wgc_drag_paused(false);
        let eff = st.engine.disable_all();
        apply_effects(st, eff);
        if st.overlays.hide_all(&st.gpu) {
            st.gpu.commit_dcomp();
        }
        st.wgc.close_all();
    } else {
        apply_effects(st, live_eff);
    }
    st.mark_all_monitors_dirty();
}

pub(super) fn cloak_and_freeze_if_minimized(st: &mut OrchestratorState, hwnd: isize) -> bool {
    let cloaked = cloak_window_zero_flicker(hwnd, &mut st.cloaks, st.wal.as_ref());
    if cloaked {
        if st.cloaks.is_minimized_fallback(hwnd) {
            st.wgc.freeze_thumbnail(hwnd);
        } else {
            st.wgc.mark_post_cloak_verify(hwnd);
        }
    }
    cloaked
}

pub(super) fn apply_effects(st: &mut OrchestratorState, effects: Vec<StageEffect>) {
    let now_ms = now_epoch_ms();
    let reduce_motion = st.effective_reduce_motion();
    let dark = !read_apps_use_light_theme();
    let reduce_transparency = shell_win32::query_system_reduce_transparency();

    for eff in effects {
        match eff {
            StageEffect::MarkSelfMutation(hwnds) => st.engine.mark_self_mutation(&hwnds, now_ms),
            StageEffect::CloakWindowGroup { monitor, hwnds } => {
                st.engine.mark_self_mutation_for(&hwnds, now_ms, 300);
                for h in hwnds {
                    let _ = st.wgc.capture_fresh_before_cloak(&st.gpu, h);
                    let _ = cloak_and_freeze_if_minimized(st, h);
                }
                st.mark_monitor_dirty(&monitor);
            }
            StageEffect::ShowWindowGroup { monitor, hwnds, focus_hwnd } => {
                reveal_incoming_group_atomically(&hwnds, focus_hwnd, &mut st.cloaks, st.wal.as_ref());
                for &h in &hwnds {
                    st.wgc.unfreeze_thumbnail(h);
                }
                st.mark_monitor_dirty(&monitor);
            }
            StageEffect::RestorePreDragBounds { hwnd, rect_dip } => {
                let scale = st.engine.windows.get(&hwnd).map_or(1.0, |r| r.dpi_scale).max(0.5);
                unsafe {
                    let _ = SetWindowPos(
                        HWND(hwnd as *mut c_void),
                        None,
                        (rect_dip.left * scale).round() as i32,
                        (rect_dip.top * scale).round() as i32,
                        (rect_dip.width() * scale).round().max(120.0) as i32,
                        (rect_dip.height() * scale).round().max(80.0) as i32,
                        SWP_NOZORDER | SWP_NOACTIVATE,
                    );
                }
            }
            StageEffect::RefreshMonitorDpi { monitor, .. } => st.mark_monitor_dirty(&monitor),
            StageEffect::BeginFlightTransition {
                monitor,
                incoming_slot,
                incoming_hwnds,
                outgoing_hwnds,
            } => {
                execute_begin_flight(
                    st,
                    &monitor,
                    incoming_slot,
                    &incoming_hwnds,
                    &outgoing_hwnds,
                    now_ms,
                    reduce_motion,
                    dark,
                    reduce_transparency,
                );
            }
        }
    }
    super::service_render::publish_sidebar_app_keys(st);
}

#[allow(clippy::too_many_arguments)]
fn execute_begin_flight(
    st: &mut OrchestratorState,
    monitor: &str,
    incoming_slot: Option<usize>,
    incoming_hwnds: &[isize],
    outgoing_hwnds: &[isize],
    now_ms: u64,
    reduce_motion: bool,
    dark: bool,
    reduce_transparency: bool,
) {
    let mut all_flight = incoming_hwnds.to_vec();
    all_flight.extend_from_slice(outgoing_hwnds);
    st.engine.mark_transition_started(monitor, now_ms);
    st.engine
        .mark_self_mutation_for(&all_flight, now_ms, STAGE_FLIGHT_START_GUARD_MS);

    let mut policies = HashMap::new();
    for &h in incoming_hwnds {
        let p = pre_warm_incoming_iconic_window(h, &mut st.cloaks, st.wal.as_ref());
        policies.insert(h, p);
    }
    for &h in outgoing_hwnds {
        let raw = HWND(h as *mut c_void);
        if !unsafe { IsIconic(raw).as_bool() } {
            let rc = query_extended_or_window_rect(raw);
            let px = (rc.left, rc.top, rc.right, rc.bottom);
            if !is_minimized_or_sentinel_rect(false, px) {
                st.saved_desk_rect_px.insert(h, px);
            }
            let _ = st.wgc.capture_fresh_before_cloak(&st.gpu, h);
        }
    }

    launch_flight_pair(st, monitor, incoming_slot, incoming_hwnds, outgoing_hwnds, &policies, reduce_motion);
    if !outgoing_hwnds.is_empty() {
        st.pending_cloak_after_frame0
            .push((monitor.to_string(), outgoing_hwnds.to_vec(), Instant::now()));
    }

    // Cover-then-cloak (先盖后藏): paint Frame 0 on StageFlightCanvasWindow & hide sidebar slot NOW.
    if let Some(m) = st.topo.iter().find(|t| t.device == monitor).cloned() {
        let anchors = st.handle.shell_anchors();
        let u1 = render_monitor_flight(
            st,
            &m,
            dark,
            reduce_transparency,
            std::sync::Arc::clone(&anchors),
        );
        let u2 = render_monitor_sidebar(st, &m, dark, reduce_transparency, anchors);
        if u1 || u2 {
            st.gpu.commit_dcomp();
            if !outgoing_hwnds.is_empty() && !reduce_motion {
                // Ensure DWM has composited Frame 0 of the flight overlay onto the screen
                // before any outgoing real window is cloaked (zero black/empty-frame gap).
                unsafe {
                    let _ = DwmFlush();
                }
            }
        }
    }
    if reduce_motion {
        for &h in outgoing_hwnds {
            let _ = cloak_and_freeze_if_minimized(st, h);
        }
        st.pending_cloak_after_frame0.retain(|(m, _, _)| m != monitor);
    }
    st.mark_monitor_dirty(monitor);
}

fn build_flight_cards(
    st: &OrchestratorState,
    topo: &super::topology::MonitorStageTopology,
    hwnds: &[isize],
) -> Vec<shell_ui::StageCardInput> {
    let mon_left = topo.monitor_rect_dip.left;
    let mon_top = topo.monitor_rect_dip.top;
    hwnds
        .iter()
        .filter_map(|&h| {
            let rec = st.engine.windows.get(&h)?;
            let fallback = st
                .saved_desk_rect_px
                .get(&h)
                .copied()
                .or_else(|| st.cloaks.saved_normal_rect_px(h));
            let (l, t, r, b) = query_reliable_desktop_rect_px(HWND(h as *mut c_void), fallback);
            let abs_dip = rect_phys_to_dip(l, t, r, b, rec.dpi_scale.max(0.5));
            let local_dip = Rect2D::from_xywh(
                abs_dip.left - mon_left,
                abs_dip.top - mon_top,
                abs_dip.width().max(32.0),
                abs_dip.height().max(32.0),
            );
            Some(shell_ui::StageCardInput { hwnd: h, desktop_rect_dip: local_dip })
        })
        .collect()
}

fn launch_flight_pair(
    st: &mut OrchestratorState,
    monitor: &str,
    incoming_slot: Option<usize>,
    incoming_hwnds: &[isize],
    outgoing_hwnds: &[isize],
    policies: &HashMap<isize, FlightHandoffPolicy>,
    reduce_motion: bool,
) {
    let Some(topo) = st.topo.iter().find(|t| t.device == monitor).cloned() else {
        return;
    };
    launch_routed_flights(
        st,
        monitor,
        &topo,
        incoming_slot,
        incoming_hwnds,
        outgoing_hwnds,
        policies,
        build_flight_cards,
        reduce_motion,
    );
}

fn handle_overlay_yield_changed(
    st: &mut OrchestratorState,
    screenshot_yielded: bool,
    non_topmost_target_hwnd: Option<isize>,
    fullscreen_monitor_rects: Vec<(i32, i32, i32, i32)>,
) {
    st.bus.set_screenshot_yielded(screenshot_yielded);
    let was_yielded = st.screenshot_yielded;
    let prev_target = st.screenshot_non_topmost_target;
    let fs_changed = st.fullscreen_monitor_rects != fullscreen_monitor_rects;

    st.screenshot_yielded = screenshot_yielded;
    st.screenshot_non_topmost_target = non_topmost_target_hwnd;
    st.fullscreen_monitor_rects = fullscreen_monitor_rects;

    if screenshot_yielded {
        let mons: Vec<String> = st.topo.iter().map(|t| t.device.clone()).collect();
        for mon in mons {
            super::service_sidebar_input::clear_monitor_sidebar_hover_state(st, &mon);
        }
        if !was_yielded || prev_target != non_topmost_target_hwnd {
            st.overlays.demote_all_below_screenshot(non_topmost_target_hwnd);
        }
        if !was_yielded || fs_changed {
            st.mark_all_monitors_dirty();
        }
    } else if was_yielded {
        let anchors = st.handle.shell_anchors();
        st.overlays.restore_all_zorder_below_shell(&anchors);
        st.mark_all_monitors_dirty();
    } else if fs_changed {
        st.mark_all_monitors_dirty();
    }
}

pub(super) fn drain_pending_cloaks_after_frame0(st: &mut OrchestratorState, now: Instant) {
    if st.pending_cloak_after_frame0.is_empty() {
        return;
    }
    let mut keep = Vec::new();
    let items = std::mem::take(&mut st.pending_cloak_after_frame0);
    for (mon, hwnds, armed_at) in items {
        if now.saturating_duration_since(armed_at) >= Duration::from_millis(16) {
            for h in hwnds {
                let _ = cloak_and_freeze_if_minimized(st, h);
            }
            st.mark_monitor_dirty(&mon);
        } else {
            keep.push((mon, hwnds, armed_at));
        }
    }
    st.pending_cloak_after_frame0 = keep;
}

pub(super) fn process_wake_collapse_deadlines(st: &mut OrchestratorState, now: Instant) {
    let due: Vec<String> = st
        .wake_collapse_deadline
        .iter()
        .filter_map(|(mon, &dl)| if now >= dl { Some(mon.clone()) } else { None })
        .collect();
    if due.is_empty() {
        return;
    }
    let mut pt = POINT::default();
    let has_pt = unsafe { GetCursorPos(&mut pt) }.is_ok();
    for mon in due {
        if has_pt && let Some(topo) = st.topo.iter().find(|t| t.device == mon) {
            let scale = topo.scale.max(0.5);
            let mx_dip = (pt.x - topo.monitor_rect_phys.0) as f32 / scale;
            let my_dip = (pt.y - topo.monitor_rect_phys.1) as f32 / scale;
            let mon_w = topo.monitor_rect_dip.width();
            let mon_h = topo.monitor_rect_dip.height();
            let active_w = st
                .anim_states
                .get(&mon)
                .map_or(STAGE_SIDEBAR_WINDOW_WIDTH_DIP, |a| a.expanded_canvas_w_dip)
                + 24.0;
            let keep_open = (0.0..=mon_h).contains(&my_dip)
                && match topo.edge {
                    SidebarEdge::Left => (-4.0..=active_w).contains(&mx_dip),
                    SidebarEdge::Right => ((mon_w - active_w)..=(mon_w + 4.0)).contains(&mx_dip),
                };
            if keep_open {
                st.wake_collapse_deadline
                    .insert(mon, now + Duration::from_millis(120));
                continue;
            }
        }
        st.wake_collapse_deadline.remove(&mon);
        st.wake_expanded.insert(mon.clone(), false);
        st.mark_monitor_dirty(&mon);
    }
}

pub(super) fn process_flight_arrivals(
    st: &mut OrchestratorState,
    tick_out: FlightTickOutput,
) {
    let FlightTickOutput {
        arrived_in_by_mon,
        arrived_out,
        monitors_with_arrived_out,
    } = tick_out;
    let now_ms = now_epoch_ms();
    for (mon, in_hwnds) in arrived_in_by_mon {
        // Defensive guard against mid-flight interruption: only reveal arrived windows that still
        // belong to `ws.active_stage` (any superseded window stays cloaked cleanly).
        let still_active_in: Vec<isize> = st
            .engine
            .workspaces
            .get(&mon)
            .and_then(|ws| ws.active_stage.and_then(|aid| ws.groups.get(&aid)))
            .map(|g| {
                in_hwnds
                    .into_iter()
                    .filter(|&h| g.contains_hwnd(h))
                    .collect()
            })
            .unwrap_or_default();
        if !still_active_in.is_empty() {
            let (ordered_hwnds, focus) =
                super::flight_ctrl::resolve_landing_zorder_and_focus(&st.engine, &mon, &still_active_in);
            st.engine.on_flight_landing(&mon, &ordered_hwnds, now_ms);
            reveal_incoming_group_atomically(
                &ordered_hwnds,
                focus,
                &mut st.cloaks,
                st.wal.as_ref(),
            );
            if let Some(topo) = st.topo.iter().find(|t| t.device == mon).cloned() {
                for &h in &ordered_hwnds {
                    if let Some(rec) = st.engine.windows.get_mut(&h) {
                        let mut rc = RECT::default();
                        if unsafe { GetWindowRect(HWND(h as *mut c_void), &mut rc) }.is_ok() {
                            let cur_px = (rc.left, rc.top, rc.right, rc.bottom);
                            if let Some(fix_px) = clamp_window_rect_to_monitor_work_area(
                                cur_px,
                                st.saved_desk_rect_px.get(&h).copied(),
                                topo.work_rect_phys,
                            ) {
                                unsafe {
                                    let _ = SetWindowPos(
                                        HWND(h as *mut c_void),
                                        None,
                                        fix_px.0,
                                        fix_px.1,
                                        (fix_px.2 - fix_px.0).max(120),
                                        (fix_px.3 - fix_px.1).max(80),
                                        SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW,
                                    );
                                }
                                st.saved_desk_rect_px.insert(h, fix_px);
                                rec.desktop_rect_dip = rect_phys_to_dip(
                                    fix_px.0,
                                    fix_px.1,
                                    fix_px.2,
                                    fix_px.3,
                                    rec.dpi_scale,
                                );
                            }
                        }
                    }
                }
            }
            for &h in &ordered_hwnds {
                st.wgc.unfreeze_thumbnail(h);
            }
            st.mark_monitor_dirty(&mon);
        }
    }
    for h in arrived_out {
        let _ = cloak_and_freeze_if_minimized(st, h);
        if let Some(mon) = st.engine.windows.get(&h).map(|r| r.monitor_device.clone()) {
            st.mark_monitor_dirty(&mon);
        }
    }
    for mon in monitors_with_arrived_out {
        st.mark_monitor_dirty(&mon);
    }
    let active_mons: Vec<String> = st.engine.workspaces.keys().cloned().collect();
    for mon in active_mons {
        if let Some(ws) = st.engine.workspaces.get_mut(&mon)
            && ws.transition_in_progress
            && !st.flights.is_animating_monitor(&mon)
        {
            ws.transition_in_progress = false;
            ws.transition_started_ms = 0;
        }
    }
}
