//! The floating glass top bar: separate pills on both sides plus the tray card below the chevron.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{OnceLock, RwLock};

use rune::{Anim, Color, El, SurfaceFit, Spring, Transition, Tx, col, el, row, spacer, text};

use crate::colors::srgb_rgba;
use crate::glass::{self, card_pane, flat_pane, font, glyph, hue, ink, label};
use crate::motion::{SPRING_FULLSCREEN_SLIDE, ShellMotionProfile};
use crate::popover::PopoverMenuActionCallback;
use crate::state::{MenuBarNetworkIconState, MenuBarState, MenuBarTriggerKind, TrayIconViewItem};
use crate::tokens::{
    BAR_BUTTON_HEIGHT_DIP, BAR_PANEL_TOP_DIP, BAR_PANEL_WIDTH_DIP, BAR_PILL_GAP_DIP,
    BAR_PILL_HEIGHT_DIP, BAR_PILL_TOP_DIP, BAR_SIDE_DIP, BAR_WINDOW_HEIGHT_DIP,
};

use super::trigger_rects::{bind_headless_menubar_trigger, record_trigger_rect_for};
use super::{split_clock_date_time, tray};

const PILL_RADIUS: f32 = BAR_PILL_HEIGHT_DIP * 0.5;
const BUTTON_RADIUS: f32 = BAR_BUTTON_HEIGHT_DIP * 0.5;
const BUTTON_INSET: f32 = (BAR_PILL_HEIGHT_DIP - BAR_BUTTON_HEIGHT_DIP) * 0.5;
const TRAY_COLUMNS: usize = 5;
const TRAY_PAD: f32 = 14.0;
const TRAY_GAP: f32 = 9.0;
const TRAY_CELL_H: f32 = 53.0;
const TRAY_CELL_W: f32 = (BAR_PANEL_WIDTH_DIP - TRAY_PAD * 2.0 - TRAY_GAP * (TRAY_COLUMNS as f32 - 1.0))
    / TRAY_COLUMNS as f32;
const TRAY_RADIUS: f32 = 34.0;

/// One pane of glass in the bar window, in window DIPs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarSurface {
    pub rect: [f32; 4],
    pub radius: f32,
    /// Area the pane needs on screen; larger than `rect` while the tray card grows out of its button.
    pub bounds: [f32; 4],
    /// The tray card floats below the pills and is hit-tested on its own.
    pub card: bool,
}

const SLOTS: usize = 8;
const SLOT_TRAY_BUTTON: usize = 2;
const SLOT_TRAY_CARD: usize = 5;
/// Not a pane of its own: the area reserved for the tray card.
const SLOT_TRAY_BOUNDS: usize = 6;
/// Not a pane either: where the tray card will be once open, known while it is closed.
const SLOT_TRAY_AREA: usize = 7;
type SlotRects = [Option<[f32; 4]>; SLOTS];

static SURFACES: OnceLock<RwLock<HashMap<isize, SlotRects>>> = OnceLock::new();
static SURFACES_REVISION: AtomicU64 = AtomicU64::new(1);

fn surfaces_lock() -> &'static RwLock<HashMap<isize, SlotRects>> {
    SURFACES.get_or_init(Default::default)
}

fn record_surface(monitor_id: isize, slot: usize, rect: [f32; 4]) {
    let mut map = surfaces_lock().write().unwrap_or_else(|e| e.into_inner());
    let entry = &mut map.entry(monitor_id).or_default()[slot];
    let same = entry.is_some_and(|old| old.iter().zip(rect).all(|(a, b)| (a - b).abs() < 0.1));
    if !same {
        *entry = Some(rect);
        SURFACES_REVISION.fetch_add(1, Ordering::Release);
    }
}

/// Forgets the tray card at once; a hidden bar draws no further frame that could do it.
pub fn clear_tray_card(monitor_id: isize) {
    for slot in [SLOT_TRAY_CARD, SLOT_TRAY_BOUNDS] {
        record_surface(monitor_id, slot, [0.0; 4]);
        if monitor_id != 0 {
            record_surface(0, slot, [0.0; 4]);
        }
    }
}

/// Changes whenever a pill moves, resizes, appears or disappears.
#[must_use]
pub fn bar_surfaces_revision() -> u64 {
    SURFACES_REVISION.load(Ordering::Acquire)
}

/// Glass panes currently laid out for `monitor_id`. The primary bar lays out its first frame
/// before its monitor is known, so missing slots fall back to id `0`.
#[must_use]
pub fn bar_surfaces(monitor_id: isize, is_primary: bool) -> Vec<BarSurface> {
    let map = surfaces_lock().read().unwrap_or_else(|e| e.into_inner());
    let own = map.get(&monitor_id).copied().unwrap_or_default();
    let first = if is_primary { map.get(&0).copied().unwrap_or_default() } else { SlotRects::default() };
    (0..SLOT_TRAY_BOUNDS)
        .filter_map(|slot| {
            let rect = own[slot].or(first[slot])?;
            let card = slot == SLOT_TRAY_CARD;
            (rect[2] > 1.0 && rect[3] > 1.0).then_some(BarSurface {
                rect,
                radius: if card { TRAY_RADIUS.min(rect[3] * 0.5) } else { rect[3] * 0.5 },
                bounds: own[SLOT_TRAY_BOUNDS].filter(|b| card && b[2] > 1.0).unwrap_or(rect),
                card,
            })
        })
        .collect()
}

/// Place of the open tray card, also while it is closed. `None` without tray icons.
#[must_use]
pub fn tray_card_area(monitor_id: isize, is_primary: bool) -> Option<[f32; 4]> {
    slot_rect(monitor_id, SLOT_TRAY_AREA).or_else(|| slot_rect(0, SLOT_TRAY_AREA).filter(|_| is_primary))
}

struct Look {
    /// Centre and progress of the light running through the glass.
    glow: Option<(f32, f32)>,
    monitor_id: isize,
    fg: f32,
    solid: bool,
    still: bool,
    direct: bool,
}

impl Look {
    fn ink(&self, alpha: f32) -> Color {
        ink(alpha * self.fg)
    }
}

fn pill(key: &'static str, slot: usize, look: &Look) -> El {
    let base = row()
        .key(key)
        .h(BAR_PILL_HEIGHT_DIP)
        .px(BUTTON_INSET)
        .center_y()
        .instant_changes()
        .fill(if look.solid { srgb_rgba(38, 42, 54, 1.0) } else { glass::veil() })
        .on_layout_tx(move |state: &mut MenuBarState, rect: [f32; 4], tx: &mut Tx| {
            record_surface(state.monitor_id, slot, rect);
            tx.live_only();
        });
    let pane = flat_pane(base, PILL_RADIUS);
    match glow(slot, look) {
        Some(light) => pane.child(light),
        None => pane,
    }
}

fn slot_rect(monitor_id: isize, slot: usize) -> Option<[f32; 4]> {
    let map = surfaces_lock().read().unwrap_or_else(|e| e.into_inner());
    map.get(&monitor_id).and_then(|slots| slots[slot]).filter(|r| r[2] > 1.0 && r[3] > 1.0)
}

/// This pill's part of the light that spreads through the bar from the pressed button.
fn glow(slot: usize, look: &Look) -> Option<El> {
    let (x, t) = look.glow?;
    let rect = slot_rect(look.monitor_id, slot)?;
    let reach = 28.0 + 240.0 * (1.0 - (1.0 - t).powi(3));
    if x + reach < rect[0] || x - reach > rect[0] + rect[2] {
        return None;
    }
    let alpha = (1.0 - t).powf(1.5) * if glass::on_light() { 0.80 } else { 0.40 };
    Some(
        el().key("glow")
            .absolute(0.0, 0.0)
            .size(rect[2], rect[3])
            .radius(PILL_RADIUS)
            .continuous_corners()
            .motion(Spring::NONE)
            .radial_gradient(
                [(x - rect[0]) / rect[2], 0.5],
                reach,
                [
                    (0.0, Color::WHITE.alpha(alpha)),
                    (0.5, Color::WHITE.alpha(alpha * 0.5)),
                    (1.0, Color::WHITE.alpha(0.0)),
                ],
            )
            .inert(),
    )
}

fn button(key: impl Into<String>, name: impl Into<String>, active: bool, look: &Look) -> El {
    row()
        .key(key.into())
        .role("button")
        .label(name.into())
        .h(BAR_BUTTON_HEIGHT_DIP)
        .min_w(40.0)
        .center()
        .radius(BUTTON_RADIUS)
        .fill(if active { ink(0.24) } else { Color::TRANSPARENT })
        .hover(if active { ink(0.24) } else { ink(0.12) })
        .press(ink(0.32))
        .press_scale(if look.still { 1.0 } else { 0.94 })
        .no_focus_ring()
}

fn trigger(
    key: &'static str,
    name: &str,
    kind: MenuBarTriggerKind,
    s: &MenuBarState,
    look: &Look,
    record: fn(&mut MenuBarState, [f32; 4]),
) -> El {
    bind_headless_menubar_trigger(
        button(key, name, s.active_trigger == Some(kind), look).on_layout_tx(
            move |state: &mut MenuBarState, rect: [f32; 4], tx: &mut Tx| {
                record(state, rect);
                tx.live_only();
            },
        ),
        look.direct,
        kind,
    )
}

fn mid(rect: [f32; 4]) -> f32 {
    rect[0] + rect[2] * 0.5
}

fn left_side(s: &MenuBarState, look: &Look) -> El {
    let strings = s.locale.strings();
    let logo = pill("bar-logo", 0, look).w(BAR_PILL_HEIGHT_DIP).child(
        trigger(
            "menubar-shell-btn",
            strings.menubar_shell_menu,
            MenuBarTriggerKind::AppleMenu,
            s,
            look,
            |state, rect| {
                state.anchors.apple_x = mid(rect);
                record_trigger_rect_for(state.monitor_id, |r| r.apple = rect);
            },
        )
        .min_w(BAR_BUTTON_HEIGHT_DIP)
        .w(BAR_BUTTON_HEIGHT_DIP)
        .child(glyph(
            if s.apple_icon { &macos_kit::icons::MacIcon::APPLE } else { &glass::GRID },
            20.0,
            look.ink(1.0),
        )),
    );
    let app_name = match s.active_app_name.trim() {
        "" => strings.menubar_desktop,
        name => name,
    };
    let menus = pill("bar-menus", 1, look)
        .child(
            row().h(BAR_BUTTON_HEIGHT_DIP).px(13.0).center().child(
                text(app_name)
                    .key("menubar-app-name")
                    .max_w(220.0)
                    .truncate()
                    .font(font(16.0, 620.0))
                    .color(look.ink(1.0))
                    .motion(Spring::NONE)
                    .transition(Transition::none()),
            ),
        )
        .child(
            trigger(
                "menubar-item-Window",
                strings.menubar_window,
                MenuBarTriggerKind::WindowMenu,
                s,
                look,
                |state, rect| {
                    state.anchors.window_x = mid(rect);
                    record_trigger_rect_for(state.monitor_id, |r| r.window = rect);
                },
            )
            .px(13.0)
            .child(label(strings.menubar_window, 16.0, 500.0, look.ink(0.96))),
        )
        .child(
            trigger(
                "menubar-item-Workspace",
                strings.menubar_workspace,
                MenuBarTriggerKind::WorkspaceMenu,
                s,
                look,
                |state, rect| {
                    state.anchors.workspace_x = mid(rect);
                    record_trigger_rect_for(state.monitor_id, |r| r.workspace = rect);
                },
            )
            .px(13.0)
            .child(label(strings.menubar_workspace, 16.0, 500.0, look.ink(0.96))),
        );
    record_trigger_rect_for(s.monitor_id, |r| r.widgets = [0.0; 4]);
    row()
        .key("menubar-left")
        .gap(BAR_PILL_GAP_DIP)
        .center_y()
        .instant_changes()
        .child(logo)
        .child(menus)
}

fn network(s: &MenuBarState, look: &Look) -> El {
    let (source, alpha) = match s.network_icon {
        MenuBarNetworkIconState::Wifi { bars } => (glass::wifi_glyph(bars), 1.0),
        MenuBarNetworkIconState::Ethernet => (&glass::WIRED, 1.0),
        MenuBarNetworkIconState::Disconnected => (&glass::WIFI_OFF, 0.85),
    };
    trigger(
        "menubar-network",
        s.locale.strings().menubar_network,
        MenuBarTriggerKind::Network,
        s,
        look,
        |state, rect| {
            state.anchors.network_x = mid(rect);
            record_trigger_rect_for(state.monitor_id, |r| r.network = rect);
        },
    )
    .on_hover_change(|state: &mut MenuBarState, hovered: bool, tx: &mut Tx| {
        tx.live_only();
        let Some(callback) = &state.callbacks.on_network_hover else { return };
        if !hovered {
            callback(None);
        } else if state.active_trigger.is_none() && !state.tray_expanded {
            let name = match state.network_tooltip.trim() {
                "" => state.locale.strings().menubar_network,
                name => name,
            };
            callback(Some((name, state.anchors.network_x)));
        }
    })
    .child(glyph(source, 21.0, look.ink(alpha)))
}

/// White battery with the level cut into it, like the one on a phone.
fn battery(percent: u8, charging: bool, s: &MenuBarState, look: &Look) -> El {
    let low = percent <= 20 && !charging;
    let (fill, number) = if low {
        (hue::red(), Color::WHITE)
    } else {
        (ink(1.0), glass::inverse())
    };
    let width = if percent >= 100 { 35.0 } else { 31.0 };
    let body = el()
        .size(width, 17.0)
        .radius(5.5)
        .clip_rounded(5.5)
        .fill(fill.alpha(0.55 * look.fg))
        .child(
            el().absolute(0.0, 0.0)
                .size(width * f32::from(percent) / 100.0, 17.0)
                .fill(fill.alpha(look.fg)),
        )
        .child(
            row().absolute(0.0, 0.0).size(width, 17.0).center().child(label(
                percent.to_string(),
                12.5,
                660.0,
                number,
            )),
        );
    trigger(
        "menubar-battery",
        s.locale.strings().menubar_battery,
        MenuBarTriggerKind::Battery,
        s,
        look,
        |state, rect| {
            state.anchors.battery_x = mid(rect);
            record_trigger_rect_for(state.monitor_id, |r| r.battery = rect);
        },
    )
    .min_w(52.0)
    .gap(1.3)
    .child(body)
    .child(el().size(2.2, 6.0).radius(1.1).fill(look.ink(0.65)))
}

fn controls(s: &MenuBarState, look: &Look) -> El {
    trigger(
        "menubar-control-center",
        s.locale.strings().menubar_control_center,
        MenuBarTriggerKind::ControlCenter,
        s,
        look,
        |state, rect| {
            state.anchors.control_center_x = mid(rect);
            record_trigger_rect_for(state.monitor_id, |r| r.control_center = rect);
        },
    )
    .child(
        el().size(21.0, 21.0)
            .child(glyph(&glass::SWITCHES_TRACK, 21.0, look.ink(1.0)))
            .child(
                glyph(&glass::SWITCHES_KNOB, 21.0, srgb_rgba(43, 49, 66, 1.0)).absolute(0.0, 0.0),
            ),
    )
}

fn clock(s: &MenuBarState, look: &Look) -> El {
    s.sync_clock_live_text();
    let live = |value: &str, channel: &rune::LiveText, size: f32, weight: f32, alpha: f32| {
        text(value)
            .live_text_reflow(channel)
            .font(font(size, weight))
            .color(look.ink(alpha))
            .motion(Spring::NONE)
            .transition(Transition::none())
    };
    let mut btn = trigger(
        "menubar-clock",
        s.locale.strings().menubar_clock,
        MenuBarTriggerKind::Clock,
        s,
        look,
        |state, rect| {
            state.anchors.clock_x = mid(rect);
            state.clock_rect_dip = rect;
            record_trigger_rect_for(state.monitor_id, |r| r.clock = rect);
        },
    )
    .px(15.0)
    .gap(9.0);
    if s.do_not_disturb {
        btn = btn.child(glyph(&glass::MOON, 15.0, look.ink(0.9)).key("menubar-dnd-moon"));
    }
    if let Some((date, time)) = split_clock_date_time(&s.clock_text) {
        btn.child(live(date, &s.clock_date_live, 15.0, 500.0, 0.86).key("menubar-clock-date"))
            .child(live(time, &s.clock_time_live, 17.0, 620.0, 1.0).key("menubar-clock-time"))
    } else {
        btn.child(live(&s.clock_text, &s.clock_date_live, 17.0, 620.0, 1.0).key("menubar-clock-text"))
    }
}

/// Custom launchers the user pinned to the bar in settings.
fn launchers(s: &MenuBarState, look: &Look) -> Vec<El> {
    use crate::settings_window::Label;
    use macos_kit::icons::MacIcon;
    let run = |id: &str, title: &str, child: El| {
        let id = id.to_owned();
        button(format!("quick-{id}"), title, false, look)
            .help(title.to_owned())
            .on_press(move |s: &mut MenuBarState| {
                let callback: Option<PopoverMenuActionCallback> = s.on_tray_launcher.clone();
                if let Some(callback) = callback {
                    callback(&id);
                }
            })
            .child(child)
    };
    let mut out: Vec<El> = s
        .tray_launchers
        .iter()
        .map(|(path, pixels)| {
            let title = std::path::Path::new(path).file_stem().and_then(|n| n.to_str()).unwrap_or(path);
            run(path, title, el().size(22.0, 22.0).pixels_fit(pixels, SurfaceFit::Fit))
        })
        .collect();
    for (shown, id, name, source) in [
        (s.monitor_icon, "monitor", Label::MonitorIcon, &super::clusters::MONITOR_ICON),
        (s.spotlight_icon, "search", Label::Spotlight, &glass::SEARCH),
        (s.brightness_icon, "brightness", Label::Brightness, &MacIcon::SUN),
    ] {
        if shown {
            out.push(run(id, name.text(s.locale), glyph(source, 20.0, look.ink(1.0))));
        }
    }
    out
}

/// Icons asking for attention (an unread chat, for instance) stay reachable next to the chevron.
fn blinking(s: &MenuBarState) -> Vec<&TrayIconViewItem> {
    if s.tray_expanded {
        return Vec::new();
    }
    s.tray_items.iter().filter(|item| item.is_blinking).take(3).collect()
}

fn right_side(s: &MenuBarState, look: &Look) -> El {
    let strings = s.locale.strings();
    let mut side = row()
        .key("menubar-right")
        .gap(BAR_PILL_GAP_DIP)
        .center_y()
        .instant_changes();
    if s.tray_items.is_empty() {
        record_surface(s.monitor_id, 2, [0.0; 4]);
    } else {
        let mut tray_pill = pill("bar-tray", 2, look);
        for item in blinking(s) {
            tray_pill = tray_pill.child(tray::grid_button(item, 40.0, BAR_BUTTON_HEIGHT_DIP, BUTTON_RADIUS, 22.0, Color::TRANSPARENT));
        }
        side = side.child(
            tray_pill.child(
                button(
                    "menubar-tray-chevron",
                    if s.tray_expanded { strings.menubar_tray_collapse } else { strings.menubar_tray_expand },
                    s.tray_expanded,
                    look,
                )
                .min_w(BAR_BUTTON_HEIGHT_DIP)
                .w(BAR_BUTTON_HEIGHT_DIP)
                .on_layout_tx(|state: &mut MenuBarState, rect: [f32; 4], tx: &mut Tx| {
                    state.tray_chevron_rect = Some(rect);
                    if let Some(callback) = &state.callbacks.on_tray_rect {
                        callback(None, rect);
                    }
                    tx.live_only();
                })
                .on_press(|state: &mut MenuBarState, tx: &mut Tx| {
                    if let Some(command) = state.toggle_tray_expanded(tx.clock()) {
                        state.emit_tray_tooltip_hide_command(command);
                    }
                    tx.wake_after(std::time::Duration::ZERO);
                })
                .child(glyph(
                    if s.tray_expanded { &glass::CHEVRON_UP } else { &glass::CHEVRON_DOWN },
                    19.0,
                    look.ink(1.0),
                )),
            ),
        );
    }
    let mut status = pill("bar-status", 3, look);
    let mut any = false;
    for item in launchers(s, look) {
        status = status.child(item);
        any = true;
    }
    if s.show_network {
        status = status.child(network(s, look));
        any = true;
    } else {
        record_trigger_rect_for(s.monitor_id, |r| r.network = [0.0; 4]);
    }
    if let Some(percent) = s.battery_percent {
        status = status.child(battery(percent.min(100), s.is_charging, s, look));
        any = true;
    } else {
        record_trigger_rect_for(s.monitor_id, |r| r.battery = [0.0; 4]);
    }
    if s.show_controls {
        status = status.child(controls(s, look));
        any = true;
    } else {
        record_trigger_rect_for(s.monitor_id, |r| r.control_center = [0.0; 4]);
    }
    if any {
        side = side.child(status);
    } else {
        record_surface(s.monitor_id, 3, [0.0; 4]);
    }
    if s.show_clock {
        side = side.child(pill("bar-clock", 4, look).child(clock(s, look)));
    } else {
        record_trigger_rect_for(s.monitor_id, |r| r.clock = [0.0; 4]);
        record_surface(s.monitor_id, 4, [0.0; 4]);
    }
    side
}

/// Height of the tray card for `count` icons.
#[must_use]
pub fn tray_card_height(count: usize) -> f32 {
    let rows = count.div_ceil(TRAY_COLUMNS).max(1) as f32;
    TRAY_PAD * 2.0 + rows * TRAY_CELL_H + (rows - 1.0) * TRAY_GAP
}

fn tray_card(s: &MenuBarState, look: &Look, width: f32) -> Option<El> {
    let progress = s.tray_expand_progress();
    if !s.tray_expanded || s.tray_items.is_empty() {
        record_surface(s.monitor_id, SLOT_TRAY_CARD, [0.0; 4]);
        record_surface(s.monitor_id, SLOT_TRAY_BOUNDS, [0.0; 4]);
    }
    let full = [
        (width - BAR_SIDE_DIP - BAR_PANEL_WIDTH_DIP).max(0.0),
        BAR_PANEL_TOP_DIP,
        BAR_PANEL_WIDTH_DIP,
        tray_card_height(s.tray_items.len()),
    ];
    record_surface(s.monitor_id, SLOT_TRAY_AREA, if s.tray_items.is_empty() { [0.0; 4] } else { full });
    if s.tray_items.is_empty() || (!s.tray_expanded && progress <= 0.01) {
        return None;
    }
    // The pane starts as the glass of its button and grows to full size; the icons keep their place
    // on screen and fade in once there is room for them.
    let growing = s.tray_expanded && progress < 0.999;
    let from = slot_rect(s.monitor_id, SLOT_TRAY_BUTTON).filter(|_| growing);
    let at: [f32; 4] = std::array::from_fn(|i| from.map_or(full[i], |f| f[i] + (full[i] - f[i]) * progress));
    if s.tray_expanded {
        record_surface(s.monitor_id, SLOT_TRAY_BOUNDS, from.map_or(full, |f| union(f, full)));
        // Recorded here rather than after layout, so that the blur has the rect of this very frame.
        record_surface(s.monitor_id, SLOT_TRAY_CARD, at);
    }
    let ramp = |from: f32, to: f32| {
        let t = ((progress - from) / (to - from)).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    let mut grid = col()
        .key("bar-tray-grid")
        .w(full[2])
        .h(full[3])
        .padding(TRAY_PAD)
        .gap(TRAY_GAP)
        .absolute(full[0] - at[0], full[1] - at[1])
        .opacity(if s.tray_expanded { ramp(0.45, 1.0) } else { 1.0 });
    for line in s.tray_items.chunks(TRAY_COLUMNS) {
        let mut cells = row().w_full().h(TRAY_CELL_H).gap(TRAY_GAP);
        for item in line {
            cells = cells.child(tray::grid_button(item, TRAY_CELL_W, TRAY_CELL_H, 18.0, 26.0, glass::tile()));
        }
        grid = grid.child(cells);
    }
    let mut window = el().key("bar-tray-window").absolute(0.0, 0.0).size(at[2], at[3]).instant_changes();
    if growing {
        window = window.clip_soft(12.0);
    }
    let card = el()
        .key("bar-tray-card")
        .size(at[2], at[3])
        .instant_changes()
        .fill(if look.solid { srgb_rgba(38, 42, 54, 1.0) } else { glass::veil() })
        .absolute(at[0], at[1])
        .opacity(if s.tray_expanded { ramp(0.0, 0.3) } else { progress.clamp(0.0, 1.0) })
        .on_hover_change(|state: &mut MenuBarState, hovered: bool, tx: &mut Tx| {
            tx.live_only();
            if !hovered {
                if let Some(callback) = &state.callbacks.on_tray_pointer_move {
                    callback(None);
                }
                if let Some(command) = state.tray_tooltip.leave_zone() {
                    state.emit_tray_tooltip_hide_command(command);
                }
            }
        })
        .child(window.child(grid));
    Some(card_pane(card, TRAY_RADIUS.min(at[3] * 0.5)))
}

fn union(a: [f32; 4], b: [f32; 4]) -> [f32; 4] {
    let (x, y) = (a[0].min(b[0]), a[1].min(b[1]));
    [x, y, (a[0] + a[2]).max(b[0] + b[2]) - x, (a[1] + a[3]).max(b[1] + b[3]) - y]
}

pub(super) fn bar_view(s: &MenuBarState, motion: ShellMotionProfile, width: f32) -> El {
    glass::set_backdrop(s.backdrop_luma, s.reduce_transparency);
    let look = Look {
        glow: (s.press_glow < 1.0).then_some((s.press_glow_x, s.press_glow)),
        monitor_id: s.monitor_id,
        fg: s.effective_foreground_opacity(),
        solid: s.reduce_transparency,
        still: s.reduce_motion,
        direct: s.headless_direct_triggers,
    };
    let bar = row()
        .key("menubar-content")
        .w_full()
        .h(BAR_PILL_TOP_DIP + BAR_PILL_HEIGHT_DIP)
        .pt(BAR_PILL_TOP_DIP)
        .px(BAR_SIDE_DIP)
        .center_y()
        .child(left_side(s, &look))
        .child(spacer())
        .child(right_side(s, &look));
    let mut root = col()
        .key("menubar-root")
        .w_full()
        .h(BAR_WINDOW_HEIGHT_DIP)
        .motion(Spring::NONE)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT)
        .live_offset(
            s.fullscreen_offset
                .smooth(motion.spring_or_instant(SPRING_FULLSCREEN_SLIDE)),
        )
        .live_opacity(
            s.fullscreen_opacity
                .smooth(motion.opacity_spring(SPRING_FULLSCREEN_SLIDE)),
        )
        .on_layout_tx(|state: &mut MenuBarState, rect: [f32; 4], tx: &mut Tx| {
            if rect[2] > 0.0 && (state.window_width_dip - rect[2]).abs() > 0.25 {
                state.window_width_dip = rect[2];
            } else {
                tx.live_only();
            }
        })
        .child(bar);
    if let Some(card) = tray_card(s, &look, width) {
        root = root.child(card);
    }
    root
}
