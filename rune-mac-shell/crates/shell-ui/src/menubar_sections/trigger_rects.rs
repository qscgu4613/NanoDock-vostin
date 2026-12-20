use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{OnceLock, RwLock};

use rune::El;

use crate::state::{MenuBarPopoverTrigger, MenuBarState, MenuBarTriggerKind};
use crate::tokens::MENUBAR_HEIGHT_DIP;

/// Tracks whether the current MenuBar primary press cycle already consumed a Toggle-Off on
/// `WM_LBUTTONDOWN`, ensuring any subsequent `WM_LBUTTONUP` in the same cycle is ignored.
static MENUBAR_CONSUMED_TOGGLE: AtomicBool = AtomicBool::new(false);

/// Returns `true` if the active MenuBar press cycle already closed an open popover on pointer-down.
#[inline]
pub fn is_menubar_toggle_consumed() -> bool {
    MENUBAR_CONSUMED_TOGGLE.load(Ordering::Acquire)
}

/// Explicitly clears the MenuBar toggle-consumed latch (called on pointer-up).
#[inline]
pub fn clear_menubar_toggle_consumed() {
    MENUBAR_CONSUMED_TOGGLE.store(false, Ordering::Release);
}

/// Latest Rune-measured logical DIP rects (`[x, y, width, height]`) for every MenuBar popover
/// trigger button, used to derive exact physical screen rects from `GetWindowRect(menubar_hwnd)`.
#[derive(Clone, Copy, Debug, Default)]
pub struct MenuBarTriggerLayoutRects {
    pub apple: [f32; 4],
    pub application: [([f32; 4], bool); 32],
    pub window: [f32; 4],
    pub workspace: [f32; 4],
    pub widgets: [f32; 4],
    pub ime: [f32; 4],
    pub network: [f32; 4],
    pub battery: [f32; 4],
    pub control_center: [f32; 4],
    pub clock: [f32; 4],
}

static MENUBAR_TRIGGER_RECTS: OnceLock<RwLock<MenuBarTriggerLayoutRects>> = OnceLock::new();
static MENUBAR_TRIGGER_RECTS_BY_MONITOR: OnceLock<RwLock<HashMap<isize, MenuBarTriggerLayoutRects>>> =
    OnceLock::new();

fn trigger_rects_lock() -> &'static RwLock<MenuBarTriggerLayoutRects> {
    MENUBAR_TRIGGER_RECTS.get_or_init(|| RwLock::new(MenuBarTriggerLayoutRects::default()))
}

fn trigger_rects_by_monitor_lock() -> &'static RwLock<HashMap<isize, MenuBarTriggerLayoutRects>> {
    MENUBAR_TRIGGER_RECTS_BY_MONITOR.get_or_init(|| RwLock::new(HashMap::new()))
}

const TRIGGER_RECT_EPSILON_DIP: f32 = 0.1;

#[inline]
fn rect_differs_gt_epsilon(a: [f32; 4], b: [f32; 4]) -> bool {
    (a[0] - b[0]).abs() > TRIGGER_RECT_EPSILON_DIP
        || (a[1] - b[1]).abs() > TRIGGER_RECT_EPSILON_DIP
        || (a[2] - b[2]).abs() > TRIGGER_RECT_EPSILON_DIP
        || (a[3] - b[3]).abs() > TRIGGER_RECT_EPSILON_DIP
}

fn trigger_rects_changed(
    prev: &MenuBarTriggerLayoutRects,
    next: &MenuBarTriggerLayoutRects,
) -> bool {
    if rect_differs_gt_epsilon(prev.apple, next.apple)
        || rect_differs_gt_epsilon(prev.window, next.window)
        || rect_differs_gt_epsilon(prev.workspace, next.workspace)
        || rect_differs_gt_epsilon(prev.widgets, next.widgets)
        || rect_differs_gt_epsilon(prev.ime, next.ime)
        || rect_differs_gt_epsilon(prev.network, next.network)
        || rect_differs_gt_epsilon(prev.battery, next.battery)
        || rect_differs_gt_epsilon(prev.control_center, next.control_center)
        || rect_differs_gt_epsilon(prev.clock, next.clock)
    {
        return true;
    }
    prev.application
        .iter()
        .zip(next.application.iter())
        .any(|(a, b)| a.1 != b.1 || rect_differs_gt_epsilon(a.0, b.0))
}

pub(super) fn record_trigger_rect_for(
    monitor_id: isize,
    update: impl Fn(&mut MenuBarTriggerLayoutRects),
) {
    if monitor_id == 0 {
        {
            let prev = *trigger_rects_lock()
                .read()
                .unwrap_or_else(|e| e.into_inner());
            let mut next = prev;
            update(&mut next);
            if !trigger_rects_changed(&prev, &next) {
                return;
            }
        }
        let mut guard = trigger_rects_lock()
            .write()
            .unwrap_or_else(|e| e.into_inner());
        update(&mut guard);
    } else {
        {
            let map = trigger_rects_by_monitor_lock()
                .read()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(&prev) = map.get(&monitor_id) {
                let mut next = prev;
                update(&mut next);
                if !trigger_rects_changed(&prev, &next) {
                    return;
                }
            }
        }
        let mut map = trigger_rects_by_monitor_lock()
            .write()
            .unwrap_or_else(|e| e.into_inner());
        let entry = map.entry(monitor_id).or_default();
        update(entry);
    }
}

pub(super) fn clear_battery_trigger_rect_for(monitor_id: isize) {
    let cur = read_trigger_rects_snapshot(monitor_id);
    if is_valid_rect(cur.battery) {
        record_trigger_rect_for(monitor_id, |r| r.battery = [0.0; 4]);
    }
}

/// Copies any valid trigger rects from `from_monitor_id` into `to_monitor_id` for fields not yet
/// measured on `to_monitor_id`.
///
/// Primary `MenuBarState` lays out Frame 0 with `monitor_id == 0` before `on_created` assigns the
/// live `HMONITOR`. Because right-aligned triggers (`ControlCenter`, `Clock`) rarely move after
/// Frame 0, Rune's `on_layout_tx` will not re-fire for them; migrating preserves those measured
/// rects under the live `HMONITOR` key instead of leaving zeroed slots.
pub fn migrate_menubar_trigger_rects(from_monitor_id: isize, to_monitor_id: isize) {
    if from_monitor_id == to_monitor_id || to_monitor_id == 0 {
        return;
    }
    let src = if from_monitor_id == 0 {
        *trigger_rects_lock()
            .read()
            .unwrap_or_else(|e| e.into_inner())
    } else {
        let map = trigger_rects_by_monitor_lock()
            .read()
            .unwrap_or_else(|e| e.into_inner());
        let Some(&snap) = map.get(&from_monitor_id) else {
            return;
        };
        snap
    };
    let mut map = trigger_rects_by_monitor_lock()
        .write()
        .unwrap_or_else(|e| e.into_inner());
    let dst = map.entry(to_monitor_id).or_default();
    if !is_valid_rect(dst.apple) && is_valid_rect(src.apple) {
        dst.apple = src.apple;
    }
    if !is_valid_rect(dst.window) && is_valid_rect(src.window) {
        dst.window = src.window;
    }
    if !is_valid_rect(dst.workspace) && is_valid_rect(src.workspace) {
        dst.workspace = src.workspace;
    }
    if !is_valid_rect(dst.widgets) && is_valid_rect(src.widgets) {
        dst.widgets = src.widgets;
    }
    if !is_valid_rect(dst.ime) && is_valid_rect(src.ime) {
        dst.ime = src.ime;
    }
    if !is_valid_rect(dst.network) && is_valid_rect(src.network) {
        dst.network = src.network;
    }
    if !is_valid_rect(dst.battery) && is_valid_rect(src.battery) {
        dst.battery = src.battery;
    }
    if !is_valid_rect(dst.control_center) && is_valid_rect(src.control_center) {
        dst.control_center = src.control_center;
    }
    if !is_valid_rect(dst.clock) && is_valid_rect(src.clock) {
        dst.clock = src.clock;
    }
    for (dst_slot, src_slot) in dst.application.iter_mut().zip(src.application.iter()) {
        if !is_valid_rect(dst_slot.0) && is_valid_rect(src_slot.0) {
            *dst_slot = *src_slot;
        }
    }
}

/// Removes cached layout trigger rects when a secondary display is disconnected.
pub fn clear_menubar_trigger_rects_for_monitor(monitor_id: isize) {
    if monitor_id != 0 {
        let mut map = trigger_rects_by_monitor_lock()
            .write()
            .unwrap_or_else(|e| e.into_inner());
        map.remove(&monitor_id);
    }
}

/// Horizontal centre of a laid-out bar button, in window DIPs.
pub(crate) fn trigger_center_x(monitor_id: isize, kind: MenuBarTriggerKind) -> Option<f32> {
    let rects = read_trigger_rects_snapshot(monitor_id);
    let rect = match kind {
        MenuBarTriggerKind::AppleMenu => rects.apple,
        MenuBarTriggerKind::Application { index, .. } => rects.application.get(index)?.0,
        MenuBarTriggerKind::WindowMenu => rects.window,
        MenuBarTriggerKind::WorkspaceMenu => rects.workspace,
        MenuBarTriggerKind::Widgets => rects.widgets,
        MenuBarTriggerKind::Ime => rects.ime,
        MenuBarTriggerKind::Network => rects.network,
        MenuBarTriggerKind::Battery => rects.battery,
        MenuBarTriggerKind::ControlCenter => rects.control_center,
        MenuBarTriggerKind::Clock => rects.clock,
    };
    is_valid_rect(rect).then_some(rect[0] + rect[2] * 0.5)
}

#[inline]
fn read_trigger_rects_snapshot(monitor_id: isize) -> MenuBarTriggerLayoutRects {
    if monitor_id != 0
        && let Some(snap) = trigger_rects_by_monitor_lock()
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&monitor_id)
            .copied()
    {
        return snap;
    }
    *trigger_rects_lock()
        .read()
        .unwrap_or_else(|e| e.into_inner())
}

#[inline]
fn is_valid_rect(r: [f32; 4]) -> bool {
    r[2] > 0.5 && r[3] > 0.5 && r[0].is_finite() && r[1].is_finite()
}

/// Returns the Rune-measured local DIP rect(s) (`[x, y, width, height]`) for the active MenuBar
/// trigger button(s) owning `kind` on `monitor_id` (falling back to default / center anchor).
pub fn menubar_trigger_rects_dip_for_monitor(
    monitor_id: isize,
    kind: MenuBarTriggerKind,
    anchor_x_dip: f32,
) -> Vec<[f32; 4]> {
    let snap = read_trigger_rects_snapshot(monitor_id);
    let mut out = Vec::with_capacity(3);
    match kind {
        MenuBarTriggerKind::Application { index, overflow } => {
            if let Some(&(rect, folded)) = snap.application.get(index)
                && folded == overflow && is_valid_rect(rect)
            {
                out.push(rect);
            }
        }
        MenuBarTriggerKind::AppleMenu => {
            if is_valid_rect(snap.apple) {
                out.push(snap.apple);
            }
        }
        MenuBarTriggerKind::WindowMenu => {
            if is_valid_rect(snap.window) {
                out.push(snap.window);
            }
        }
        MenuBarTriggerKind::WorkspaceMenu => {
            if is_valid_rect(snap.workspace) {
                out.push(snap.workspace);
            }
        }
        MenuBarTriggerKind::Widgets => {
            if is_valid_rect(snap.widgets) {
                out.push(snap.widgets);
            }
        }
        MenuBarTriggerKind::Ime => {
            if is_valid_rect(snap.ime) {
                out.push(snap.ime);
            }
        }
        MenuBarTriggerKind::Network => {
            if is_valid_rect(snap.network) {
                out.push(snap.network);
            }
        }
        MenuBarTriggerKind::Battery => {
            if is_valid_rect(snap.battery) {
                out.push(snap.battery);
            }
        }
        MenuBarTriggerKind::ControlCenter => {
            if is_valid_rect(snap.control_center) {
                out.push(snap.control_center);
            }
        }
        MenuBarTriggerKind::Clock => {
            if is_valid_rect(snap.clock) {
                out.push(snap.clock);
            }
        }
    }
    if out.is_empty() && anchor_x_dip.is_finite() {
        let fallback_w = match kind {
            MenuBarTriggerKind::AppleMenu => 28.0,
            MenuBarTriggerKind::Application { .. } => 48.0,
            MenuBarTriggerKind::WindowMenu
            | MenuBarTriggerKind::WorkspaceMenu
            | MenuBarTriggerKind::Widgets => 56.0,
            MenuBarTriggerKind::Ime => 36.0,
            MenuBarTriggerKind::Network => 26.0,
            MenuBarTriggerKind::Battery => 64.0,
            MenuBarTriggerKind::ControlCenter => 36.0,
            MenuBarTriggerKind::Clock => 112.0,
        };
        out.push([
            (anchor_x_dip - fallback_w * 0.5).max(0.0),
            0.0,
            fallback_w,
            crate::tokens::tray_height().max(MENUBAR_HEIGHT_DIP),
        ]);
    }
    out
}

/// Returns the Rune-measured local DIP rect(s) (`[x, y, width, height]`) for the active MenuBar
/// trigger button(s) owning `kind`, falling back to a tight rect centered on `anchor_x_dip` if
/// layout has not yet reported that button.
pub fn menubar_trigger_rects_dip(kind: MenuBarTriggerKind, anchor_x_dip: f32) -> Vec<[f32; 4]> {
    menubar_trigger_rects_dip_for_monitor(0, kind, anchor_x_dip)
}

/// Returns `true` if `(x_dip, y_dip)` in MenuBar-window DIPs falls inside the measured Clock button rect.
pub fn is_clock_hit_dip(x_dip: f32, y_dip: f32) -> bool {
    let snap = read_trigger_rects_snapshot(0);
    let r = snap.clock;
    is_valid_rect(r)
        && x_dip >= r[0]
        && x_dip <= r[0] + r[2]
        && y_dip >= r[1]
        && y_dip <= r[1] + r[3]
}

/// Hit-tests `(x_dip, y_dip)` in MenuBar-window DIPs for a specific `monitor_id`.
///
/// Honors Fitts's Law across the full vertical MenuBar height (`0.0..=tray_height()`) so clicks
/// slammed against the top screen edge (`y = 0..3 DIP`) or lower margin hit the trigger capsule
/// cleanly instead of missing its inner `22 DIP` pill vertically.
pub fn hit_test_menubar_trigger_dip_for_monitor(
    monitor_id: isize,
    x_dip: f32,
    y_dip: f32,
) -> Option<MenuBarPopoverTrigger> {
    let bar_h = crate::tokens::tray_height().max(MENUBAR_HEIGHT_DIP);
    if !x_dip.is_finite() || !y_dip.is_finite() || !(0.0..=bar_h).contains(&y_dip) {
        return None;
    }
    let snap = read_trigger_rects_snapshot(monitor_id);
    let rect_contains = |r: [f32; 4]| -> bool {
        is_valid_rect(r) && x_dip >= r[0] && x_dip <= r[0] + r[2]
    };
    let anchor = |r: [f32; 4]| r[0] + r[2] * 0.5;

    if let Some((index, &(rect, overflow))) = snap.application.iter().enumerate()
        .find(|(_, (rect, _))| rect_contains(*rect)) {
        Some(MenuBarPopoverTrigger::Application { index, overflow, anchor_x_dip: anchor(rect) })
    } else if rect_contains(snap.apple) {
        Some(MenuBarPopoverTrigger::AppleMenu {
            anchor_x_dip: anchor(snap.apple),
        })
    } else if rect_contains(snap.window) {
        Some(MenuBarPopoverTrigger::WindowMenu {
            anchor_x_dip: anchor(snap.window),
        })
    } else if rect_contains(snap.workspace) {
        Some(MenuBarPopoverTrigger::WorkspaceMenu {
            anchor_x_dip: anchor(snap.workspace),
        })
    } else if rect_contains(snap.widgets) {
        Some(MenuBarPopoverTrigger::Widgets {
            anchor_x_dip: anchor(snap.widgets),
        })
    } else if rect_contains(snap.ime) {
        Some(MenuBarPopoverTrigger::Ime {
            anchor_x_dip: anchor(snap.ime),
        })
    } else if rect_contains(snap.network) {
        Some(MenuBarPopoverTrigger::Network {
            anchor_x_dip: anchor(snap.network),
        })
    } else if rect_contains(snap.battery) {
        Some(MenuBarPopoverTrigger::Battery {
            anchor_x_dip: anchor(snap.battery),
        })
    } else if rect_contains(snap.control_center) {
        Some(MenuBarPopoverTrigger::ControlCenter {
            anchor_x_dip: anchor(snap.control_center),
        })
    } else if rect_contains(snap.clock) {
        Some(MenuBarPopoverTrigger::Clock {
            anchor_x_dip: anchor(snap.clock),
        })
    } else {
        None
    }
}

/// Hit-tests `(x_dip, y_dip)` in default MenuBar-window DIPs (`monitor_id == 0`).
pub fn hit_test_menubar_trigger_dip(x_dip: f32, y_dip: f32) -> Option<MenuBarPopoverTrigger> {
    hit_test_menubar_trigger_dip_for_monitor(0, x_dip, y_dip)
}

/// Identity pass-through preserved for MenuBar popover trigger buttons.
///
/// MenuBar popover clicks and hover-to-switch transitions are 100% driven by `shell-app`'s Win32
/// `MenuSessionFsm` via [`hit_test_menubar_trigger_dip`], so Rune MUST NOT bind `.press_on_down()`,
/// `.on_press_tx(...)`, `.on_hover_change(...)`, or `.on_drag(...)` popover handlers here.
#[inline]
pub(super) fn bind_menubar_popover_trigger(el: El) -> El {
    el
}

/// Attaches direct Rune `.on_press` popover dispatch when `enabled` (`--desktop` headless runs
/// where Win32 `MenuBarCompositor` subclasses do not exist), leaving live mode single-channel.
pub(super) fn bind_headless_menubar_trigger(
    el: El,
    enabled: bool,
    kind: MenuBarTriggerKind,
) -> El {
    if !enabled {
        return el;
    }
    el.on_press(move |state: &mut MenuBarState| {
        let trigger = match kind {
            MenuBarTriggerKind::Application { index, overflow } => {
                let rect = read_trigger_rects_snapshot(state.monitor_id).application[index].0;
                MenuBarPopoverTrigger::Application { index, overflow, anchor_x_dip: rect[0] + rect[2] * 0.5 }
            }
            MenuBarTriggerKind::AppleMenu => MenuBarPopoverTrigger::AppleMenu {
                anchor_x_dip: state.anchors.apple_x,
            },
            MenuBarTriggerKind::WindowMenu => MenuBarPopoverTrigger::WindowMenu {
                anchor_x_dip: state.anchors.window_x,
            },
            MenuBarTriggerKind::WorkspaceMenu => MenuBarPopoverTrigger::WorkspaceMenu {
                anchor_x_dip: state.anchors.workspace_x,
            },
            MenuBarTriggerKind::Widgets => MenuBarPopoverTrigger::Widgets {
                anchor_x_dip: state.anchors.widgets_x,
            },
            MenuBarTriggerKind::Ime => MenuBarPopoverTrigger::Ime {
                anchor_x_dip: state.anchors.ime_x,
            },
            MenuBarTriggerKind::Network => MenuBarPopoverTrigger::Network {
                anchor_x_dip: state.anchors.network_x,
            },
            MenuBarTriggerKind::Battery => MenuBarPopoverTrigger::Battery {
                anchor_x_dip: state.anchors.battery_x,
            },
            MenuBarTriggerKind::ControlCenter => MenuBarPopoverTrigger::ControlCenter {
                anchor_x_dip: state.anchors.control_center_x,
            },
            MenuBarTriggerKind::Clock => MenuBarPopoverTrigger::Clock {
                anchor_x_dip: state.anchors.clock_x,
            },
        };
        if let Some(ref cb) = state.callbacks.on_popover_trigger {
            cb(trigger);
        }
    })
}

pub fn application_trigger_rects(monitor_id: isize) -> Vec<[f32; 4]> {
    read_trigger_rects_snapshot(monitor_id).application.into_iter()
        .filter_map(|(rect, _)| is_valid_rect(rect).then_some(rect)).collect()
}
