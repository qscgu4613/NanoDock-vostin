//! Independent Rune Dock surfaces on displays other than the existing primary Dock.
use std::collections::HashMap;
use std::sync::atomic::{AtomicIsize, Ordering};
use std::sync::{Arc, Mutex};

use rune::{App, AppHandle, AppSpec, WindowHandle, WindowSpec};
use shell_compositor::{BackdropStyle, ClickThroughSubclass, HostBackdropController, InteractiveHitRegions};
use shell_ui::{DockState, MaximizedDockPolicy, dock_poll, dock_view};
use shell_win32::{DisplayDescriptor, DockAutoHideInput, DockAutoHideMachine, DockEdge};

use crate::app::bootstrap::{extract_win32_hwnd, shell_overlay_window_options};
use crate::layout::ShellWindowLayout;
use crate::multi_monitor::compute_monitor_shell_layout;
use crate::popovers::{
    PopoverController, PopoverMonitorContext, open_dock_app_context_menu_on_monitor,
    open_downloads_stack_context_menu_on_monitor, open_downloads_stack_popover_on_monitor,
    open_recycle_bin_context_menu_on_monitor,
};
use crate::state::ShellRuntime;
use super::vsync_bridge::{compute_effective_dock_hit_rect_px, dock_backdrop_region};
use super::{execute_dock_app_click, prepare_dock_hwnd_unlocked};

#[derive(Default)]
pub(crate) struct SecondaryDocks {
    instances: HashMap<isize, Instance>,
    generation: u64,
}

struct Instance {
    layout: ShellWindowLayout,
    window: WindowHandle,
    handle: AppHandle<DockState>,
    hwnd: Arc<AtomicIsize>,
    machine: DockAutoHideMachine,
    hidden: bool,
    suspended: bool,
}

impl Instance {
    fn close(self, rt: &ShellRuntime) {
        let hwnd = self.hwnd.swap(-1, Ordering::AcqRel);
        if hwnd > 0 {
            rt.unregister_own_hwnd(hwnd);
        }
        self.window.close();
    }
}

impl SecondaryDocks {
    pub(crate) fn expanded(&self, monitor: isize) -> bool {
        self.instances.get(&monitor).is_some_and(|dock| !dock.hidden)
    }

    pub(crate) fn clear(&mut self, rt: &ShellRuntime) {
        for (_, instance) in self.instances.drain() {
            instance.close(rt);
        }
    }

    pub(crate) fn reconcile(
        &mut self,
        rt: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
        source: &DockState,
    ) {
        if !rt.dock_all_displays.load(Ordering::Acquire) {
            self.clear(rt);
            return;
        }
        let topology = rt.current_monitor_topology();
        let primary = rt.active_dock_monitor();
        let mut previous = std::mem::take(&mut self.instances);
        for &desc in topology.monitors() {
            if desc.hmonitor == primary || primary == 0 {
                continue;
            }
            let cfg = source.layout_config();
            let count = source.items.len();
            let layout = compute_monitor_shell_layout(desc.metrics, count, cfg)
                .with_edge(rt.dock_position()).with_dock_layout_config(count, cfg);
            if let Some(instance) = previous.remove(&desc.hmonitor) {
                if instance.layout == layout {
                    let update = model_update(source);
                    instance.handle.update(move |state, _| update(state));
                    self.instances.insert(desc.hmonitor, instance);
                    continue;
                }
                instance.close(rt);
            }
            self.generation = self.generation.wrapping_add(1);
            let key = format!("dock_secondary_{:x}_{}", desc.hmonitor, self.generation);
            let instance = open_display(key, desc, layout, source, rt, popovers);
            self.instances.insert(desc.hmonitor, instance);
        }
        for (_, stale) in previous {
            stale.close(rt);
        }
    }

    pub(crate) fn tick(
        &mut self,
        rt: &ShellRuntime,
        now_ms: u64,
        cursor: Option<(i32, i32)>,
        game: Option<isize>,
        busy: bool,
        policy: MaximizedDockPolicy,
    ) {
        for (&monitor, dock) in &mut self.instances {
            let mode = rt.monitor_window_mode(monitor);
            let (edge, inside) = cursor.map_or((false, false), |pt| pointer_zone(dock.layout, pt));
            let protected = game == Some(monitor);
            let decision = dock.machine.update_with_delays(DockAutoHideInput {
                now_ms,
                user_auto_hide: rt.dock_auto_hide_enabled.load(Ordering::Acquire),
                should_dodge_windows: rt.should_dodge_dock_on_monitor(monitor, mode, policy),
                cursor_at_bottom_edge: edge && !busy && !protected,
                cursor_in_expanded_dock: inside && !protected,
                dock_popover_open: !protected && !dock.hidden && rt.is_dock_popover_open(),
            }, if mode.is_fullscreen() { 450 } else { 80 }, 350);
            let hidden = protected || decision.should_hide;
            let suspended = mode.is_fullscreen() && hidden;
            if hidden == dock.hidden && suspended == dock.suspended {
                continue;
            }
            dock.hidden = hidden;
            dock.suspended = suspended;
            let hwnd = Arc::clone(&dock.hwnd);
            dock.handle.update(move |state, _| {
                let raw = hwnd.load(Ordering::Acquire);
                if raw > 0 {
                    let _ = shell_compositor::set_shell_overlay_fullscreen_hidden(raw, suspended, None, None);
                }
                if hidden {
                    state.on_pointer_leave();
                }
                state.set_auto_hidden(hidden);
            });
        }
    }
}

fn pointer_zone(layout: ShellWindowLayout, (x, y): (i32, i32)) -> (bool, bool) {
    let mon = layout.monitor_bounds_px();
    if x < mon.left || x >= mon.right || y < mon.top || y >= mon.bottom {
        return (false, false);
    }
    let distance = match layout.dock_edge {
        DockEdge::Bottom => mon.bottom - 1 - y,
        DockEdge::Left => x - mon.left,
        DockEdge::Right => mon.right - 1 - x,
    };
    let (left, top, right, bottom) = layout.dock_rect_px();
    (distance < (layout.scale * 2.0).round() as i32,
        x >= left && x < right && y >= top && y < bottom)
}

fn display_model(source: &DockState, layout: ShellWindowLayout) -> DockState {
    let mut model = DockState::default();
    model.set_orientation(layout.dock_orientation());
    model.set_pixel_scale(layout.scale as f32);
    model.set_monitor_width_dip(layout.dock_axis_extent());
    model.set_window_size(layout.dock_size_dip.0, layout.dock_size_dip.1);
    model.set_base_icon_size_dip(source.base_icon_size_dip());
    model.set_max_scale(source.max_scale());
    model_update(source)(&mut model);
    model
}

// Copy only the shared model, never the active window's live springs or pointer state.
fn model_update(source: &DockState) -> impl FnOnce(&mut DockState) + Send + 'static {
    let dark = source.dark;
    let tinted = source.glass_tinted;
    let frosted = source.frosted;
    let blur = source.blur_percent;
    let launch = source.launch_bounce;
    let activity = source.activity_bounce;
    let locale = source.locale;
    let reduce_tp = source.reduce_transparency;
    let motion = source.motion_config.clone();
    let reduce_motion = source.reduce_motion;
    let dots = source.use_dark_running_dots;
    let stack = source.downloads_stack.clone();
    let bin = source.recycle_bin.clone();
    let items = source.items.clone();
    move |state| {
        state.dark = dark;
        state.glass_tinted = tinted;
        state.frosted = frosted;
        state.blur_percent = blur;
        state.launch_bounce = launch;
        state.activity_bounce = activity;
        state.set_locale(locale);
        state.set_reduce_transparency(reduce_tp);
        state.set_motion_config(motion);
        state.set_reduce_motion(reduce_motion);
        state.set_use_dark_running_dots(dots);
        state.set_downloads_stack(stack);
        state.set_recycle_bin(bin);
        state.set_items(items);
    }
}

fn open_display(
    key: String,
    desc: DisplayDescriptor,
    layout: ShellWindowLayout,
    source: &DockState,
    rt: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) -> Instance {
    let hwnd = Arc::new(AtomicIsize::new(0));
    let mut model = display_model(source, layout);
    wire_actions(&mut model, source, desc, layout, &hwnd, rt, popovers);
    let mode = rt.monitor_window_mode(desc.hmonitor);
    let suspended = mode.is_fullscreen();
    let hidden = rt.dock_auto_hide_enabled.load(Ordering::Acquire)
        || rt.should_dodge_dock_on_monitor(desc.hmonitor, mode, source.motion_config.tunables.dock_maximized_policy);
    model.snap_auto_hidden(hidden);
    let spec = AppSpec {
        poll: Some(dock_poll),
        ..AppSpec::new("NanoDock", layout.dock_size_dip, DockState::default, dock_view)
    };
    let regions = InteractiveHitRegions::new();
    let live_regions = regions.clone();
    let resources = Arc::new(Mutex::new(None::<(ClickThroughSubclass, Option<HostBackdropController>)>));
    let frame_resources = Arc::clone(&resources);
    let app = App::new(spec)
        .compositor(macos_optical::OpticalCompositor::new())
        .frame_latency(1)
        .init(move || model)
        .on_frame_drawn(move |frame| {
            let state = &frame.state;
            let width = layout.dock_size_dip.0;
            let bounds = state.orientation.bounds(width, state.current_animated_bounds());
            let hit = state.orientation.bounds(width, state.current_pill_hit_rect());
            let scale = layout.scale as f32;
            live_regions.set_click_through_all(state.is_auto_hidden());
            live_regions.set_single_region(compute_effective_dock_hit_rect_px(bounds, hit, false, scale));
            if let Ok(mut guard) = frame_resources.lock()
                && let Some((_, Some(backdrop))) = guard.as_mut()
            {
                if !state.is_auto_hidden() && !state.reduce_transparency && state.blur_percent > 0
                    && let Some(region) = dock_backdrop_region(bounds, layout.dock_size_dip.1)
                {
                    let _ = backdrop.update_circular_rounded_region(region, scale);
                } else {
                    let _ = backdrop.hide();
                }
            }
        });
    let handle = app.handle();
    let created = Arc::clone(&hwnd);
    let runtime = Arc::clone(rt);
    let blur = source.blur_percent;
    let spec = WindowSpec::from_app(key, app)
        .options(shell_overlay_window_options(layout.dock_pos_px, Some(layout.dock_size_px), true, !suspended))
        .on_created(move |window| {
            let Some(raw) = extract_win32_hwnd(&window) else { return };
            if created.compare_exchange(0, raw, Ordering::AcqRel, Ordering::Acquire).is_err() {
                window.close();
                return;
            }
            runtime.register_own_hwnd(raw);
            prepare_dock_hwnd_unlocked(raw, layout);
            if suspended {
                let _ = shell_compositor::set_shell_overlay_fullscreen_hidden(raw, true, None, None);
            }
            if let Ok(subclass) = ClickThroughSubclass::install(raw, regions) {
                let backdrop = HostBackdropController::attach_with_style(raw, BackdropStyle::dock_liquid_glass(blur)).ok();
                *resources.lock().unwrap_or_else(|e| e.into_inner()) = Some((subclass, backdrop));
            }
        });
    let window = rune::open_window(spec);
    Instance { layout, window, handle, hwnd, machine: DockAutoHideMachine::new(), hidden, suspended }
}

fn wire_actions(
    model: &mut DockState,
    source: &DockState,
    desc: DisplayDescriptor,
    layout: ShellWindowLayout,
    hwnd: &Arc<AtomicIsize>,
    rt: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    let callbacks = &mut model.callbacks;
    callbacks.on_middle_click_app = source.callbacks.on_middle_click_app.clone();
    callbacks.on_pin_drag_in = source.callbacks.on_pin_drag_in.clone();
    callbacks.on_reorder_pin = source.callbacks.on_reorder_pin.clone();
    callbacks.on_unpin_drag_out = source.callbacks.on_unpin_drag_out.clone();
    let raw = Arc::clone(hwnd);
    let context = move || {
        let mut ctx = PopoverMonitorContext::for_monitor(desc.metrics, layout, raw.load(Ordering::Acquire));
        ctx.monitor_id = desc.hmonitor;
        ctx
    };
    let runtime = Arc::clone(rt);
    let pop = Arc::clone(popovers);
    callbacks.on_click_app = Some(Arc::new(move |id| {
        execute_dock_app_click(id, Some(desc.metrics), &runtime, &pop, &runtime.dock_handle,
            &|| runtime.wake_dock_surface());
    }));
    let runtime = Arc::clone(rt);
    let pop = Arc::clone(popovers);
    let app_context = context.clone();
    callbacks.on_secondary_click_app = Some(Arc::new(move |id, x| {
        open_dock_app_context_menu_on_monitor(id, x, app_context(), &runtime, &pop);
    }));
    let runtime = Arc::clone(rt);
    let pop = Arc::clone(popovers);
    let downloads_context = context.clone();
    callbacks.on_downloads_stack_click = Some(Arc::new(move |right, x| {
        if right {
            open_downloads_stack_context_menu_on_monitor(x, downloads_context(), &runtime, &pop);
        } else {
            open_downloads_stack_popover_on_monitor(x, downloads_context(), &runtime, &pop);
        }
    }));
    let runtime = Arc::clone(rt);
    let pop = Arc::clone(popovers);
    let trash = source.callbacks.on_recycle_bin_click.clone();
    callbacks.on_recycle_bin_click = Some(Arc::new(move |right, x| {
        if right {
            open_recycle_bin_context_menu_on_monitor(x, context(), &runtime, &pop);
        } else if let Some(click) = &trash {
            click(false, x);
        }
    }));
}
