//! Control centre and network panels opened from the right half of the top bar. Every panel is a
//! column of separate glass modules floating directly on the blurred desktop.
use std::f32::consts::PI;

use rune::{
    Color, Drag, El, Icon, Key, KeyEvent, Phase, ScrollSpec, Spring, Tx, WheelEvent, col, el, row,
    spacer, text, text_input,
};

use super::model::{
    BluetoothDeviceViewItem, ControlCenterSheetKind, ControlCenterSliderKind, ControlCenterState,
    NetworkMenuState, PopoverContent, PopoverSimpleCallback, PopoverState, WifiNetworkViewItem,
};
use crate::glass::{self, badge, font, glyph, hairline, hue, ink, label, pane};
use crate::i18n::UiLocale;
use crate::tokens::BAR_PANEL_WIDTH_DIP;

pub(super) const WIDTH: f32 = BAR_PANEL_WIDTH_DIP;
pub(super) const GAP: f32 = 14.0;
const CELL: f32 = 72.0;
const HALF: f32 = CELL * 2.0 + GAP;
const HEADER_H: f32 = 68.0;
const ROW_H: f32 = 58.0;
const LIST_PAD: f32 = 5.0;
const LIST_ROWS: usize = 5;
const LIST_H: f32 = ROW_H * LIST_ROWS as f32 + LIST_PAD * 2.0;
const FOOTER_H: f32 = 56.0;
const MEDIA_H: f32 = 92.0;
const PAGE_H: f32 = HEADER_H + LIST_H + FOOTER_H + GAP * 2.0;

/// Picks the simplified, Taiwan, Hong Kong or English wording.
pub(super) fn tr(locale: UiLocale, words: [&'static str; 4]) -> &'static str {
    words[usize::from(locale.to_u8())]
}

/// Column of modules. A click between or below them closes the panel, as on a phone.
pub(super) fn stage(key: &'static str, height: f32, modules: El) -> El {
    el().key(key)
        .size(WIDTH, height)
        .child(
            el().key("panel-blank")
                .absolute(0.0, 0.0)
                .size(WIDTH, height)
                .hit()
                .on_press(|s: &mut PopoverState| dismiss(s)),
        )
        .child(modules.absolute(0.0, 0.0).w(WIDTH))
}

fn dismiss(s: &mut PopoverState) {
    if let Some(callback) = &s.callbacks.on_dismiss {
        callback();
    }
}

pub(super) fn call(callback: &Option<PopoverSimpleCallback>) {
    if let Some(callback) = callback {
        callback();
    }
}

pub(super) fn truncated(value: &str, size: f32, weight: f32, color: Color) -> El {
    text(value)
        .font(font(size, weight))
        .color(color)
        .motion(Spring::NONE)
        .truncate()
        .w_full()
}

pub(super) fn press_scale(s: &PopoverState, scale: f32) -> f32 {
    if s.reduce_motion { 1.0 } else { scale }
}

fn playing(cc: &ControlCenterState) -> Option<&str> {
    cc.media_title.as_deref().map(str::trim).filter(|t| !t.is_empty())
}

/// Height of the modules visible when the control centre opens.
pub(super) fn control_visible_height(cc: &ControlCenterState) -> f32 {
    HALF + GAP + CELL + if playing(cc).is_some() { GAP + MEDIA_H } else { 0.0 }
}

/// Window height: the Wi-Fi, Bluetooth and sound pages replace the grid in the same window.
pub(super) fn control_height(cc: &ControlCenterState) -> f32 {
    control_visible_height(cc).max(PAGE_H)
}

pub(super) fn control_center(s: &PopoverState, cc: &ControlCenterState) -> El {
    let height = control_height(cc);
    match s.active_floating_sheet {
        Some(ControlCenterSheetKind::Wifi | ControlCenterSheetKind::Wired) => {
            return stage("panel-control-wifi", height, wifi_page(s, cc, true));
        }
        Some(ControlCenterSheetKind::Bluetooth) => {
            return stage("panel-control-bluetooth", height, bluetooth_page(s, cc));
        }
        Some(ControlCenterSheetKind::Sound) => {
            return stage("panel-control-sound", height, sound_page(s, cc));
        }
        _ => {}
    }
    let strings = cc.locale.strings();
    let wifi_on = cc.wifi_adapter_present && cc.wifi_radio_on;
    let wifi_name = if cc.wifi_connected {
        cc.wifi_ssid
            .as_deref()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or(strings.cc_connected)
    } else if cc.ethernet_connected {
        strings.cc_wired_network
    } else if wifi_on {
        strings.cc_disconnected
    } else {
        strings.cc_off
    };
    let bt_on = cc.bluetooth_available && cc.bluetooth_enabled;
    let bt_name = if !cc.bluetooth_available {
        strings.cc_bluetooth_unavailable
    } else if !bt_on {
        strings.cc_off
    } else {
        cc.bluetooth_paired_devices
            .iter()
            .find(|d| d.is_connected)
            .map_or(strings.cc_on, |d| d.name.as_str())
    };
    let connections = col()
        .w(HALF)
        .gap(GAP)
        .child(connection(
            s,
            "cc-wifi",
            ControlCenterSheetKind::Wifi,
            strings.cc_wireless_network,
            wifi_name,
            if wifi_on { &glass::WIFI } else { &glass::WIFI_OFF },
            wifi_on,
            PopoverState::trigger_wifi_circle_toggle,
        ))
        .child(connection(
            s,
            "cc-bluetooth",
            ControlCenterSheetKind::Bluetooth,
            strings.cc_bluetooth,
            bt_name,
            &glass::BLUETOOTH,
            bt_on,
            PopoverState::trigger_bluetooth_circle_toggle,
        ));
    let volume = if cc.is_muted { 0 } else { cc.volume_percent.min(100) };
    let top = row()
        .w_full()
        .h(HALF)
        .gap(GAP)
        .child(connections)
        .child(slider(
            s,
            "cc-brightness-slider",
            strings.cc_display,
            ControlCenterSliderKind::Brightness,
            cc.brightness_percent.map(|b| b.min(100)),
            &glass::SUN,
            hue::sun(),
        ))
        .child(slider(
            s,
            "cc-volume-slider",
            strings.cc_sound,
            ControlCenterSliderKind::Volume,
            Some(volume),
            if volume == 0 { &glass::SPEAKER_OFF } else { &glass::SPEAKER },
            hue::blue(),
        ));
    let mut modules = col().gap(GAP).child(top).child(toggles(s, cc));
    if let Some(title) = playing(cc) {
        modules = modules.child(media(s, cc, title));
    }
    stage("panel-control", height, modules)
}

fn toggles(s: &PopoverState, cc: &ControlCenterState) -> El {
    let strings = cc.locale.strings();
    row()
        .w_full()
        .h(CELL)
        .gap(GAP)
        .child(round(
            s,
            "cc-toggle-dnd",
            strings.cc_do_not_disturb,
            &glass::MOON,
            Some(cc.do_not_disturb),
            hue::indigo(),
            |s| {
                if let Some(inner) = s.control_center_mut() {
                    inner.do_not_disturb = !inner.do_not_disturb;
                }
                call(&s.callbacks.on_toggle_do_not_disturb);
            },
        ))
        .child(round(
            s,
            "cc-toggle-theme",
            tr(cc.locale, ["深色外观", "深色外觀", "深色外觀", "Dark mode"]),
            &glass::CONTRAST,
            Some(s.dark),
            hue::night(),
            |s| {
                s.dark = !s.dark;
                call(&s.callbacks.on_toggle_theme);
            },
        ))
        .child(round(
            s,
            "cc-toggle-night-light",
            strings.cc_night_light,
            &glass::NIGHT_SHIFT,
            cc.night_light_enabled,
            hue::orange(),
            |s| {
                if let Some(inner) = s.control_center_mut() {
                    inner.night_light_enabled = inner.night_light_enabled.map(|on| !on);
                }
                call(&s.callbacks.on_toggle_night_light);
            },
        ))
        .child(round(
            s,
            "cc-toggle-energy-saver",
            strings.cc_energy_saver,
            &glass::BOLT,
            Some(cc.energy_saver_enabled.unwrap_or(false)),
            hue::yellow(),
            |s| {
                if let Some(inner) = s.control_center_mut() {
                    inner.energy_saver_enabled = Some(!inner.energy_saver_enabled.unwrap_or(false));
                }
                call(&s.callbacks.on_toggle_energy_saver);
            },
        ))
}

#[allow(clippy::too_many_arguments)]
fn connection(
    s: &PopoverState,
    key: &'static str,
    kind: ControlCenterSheetKind,
    title: &'static str,
    detail: &str,
    source: &'static Icon,
    on: bool,
    toggle: fn(&mut PopoverState),
) -> El {
    let circle = badge(52.0, source, 28.0, on.then(hue::blue))
        .key(format!("{key}-switch"))
        .role("switch")
        .label(title)
        .hover(if on { hue::blue().mix(Color::WHITE, 0.12) } else { ink(0.24) })
        .press_scale(press_scale(s, 0.92))
        .on_press(move |s: &mut PopoverState| {
            if !s.active_slider_drag {
                toggle(s);
            }
        });
    let words = col()
        .key(format!("{key}-open"))
        .role("button")
        .label(title)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .justify_center()
        .gap(1.0)
        .on_press(move |s: &mut PopoverState, tx: &mut Tx| {
            if !s.active_slider_drag {
                s.open_cc_floating_sheet(kind, Some(tx));
            }
        })
        .child(truncated(title, 16.0, 620.0, ink(1.0)))
        .child(truncated(detail, 13.5, 450.0, ink(0.74)));
    pane(
        row()
            .key(key)
            .size(HALF, CELL)
            .pl(10.0)
            .pr(14.0)
            .gap(11.0)
            .center_y()
            .child(circle)
            .child(words),
        CELL * 0.5,
    )
}

/// Tall slider filled with white from the bottom; the wheel and a press on it work as well.
fn slider(
    s: &PopoverState,
    key: &'static str,
    title: &'static str,
    kind: ControlCenterSliderKind,
    percent: Option<u8>,
    source: &'static Icon,
    tint: Color,
) -> El {
    let filled = HALF * f32::from(percent.unwrap_or(0)) / 100.0;
    let held = s.active_slider_target == Some(kind);
    let apply = move |s: &mut PopoverState, fraction: f32| match kind {
        ControlCenterSliderKind::Volume => s.apply_volume_from_fraction(fraction),
        ControlCenterSliderKind::Brightness => s.apply_brightness_from_fraction(fraction),
    };
    let (track_color, fill_color) = crate::glass::slider_colors();
    let mut body = el()
        .key(key)
        .role("slider")
        .label(title)
        .size(CELL, HALF)
        .fill(track_color)
        .clip_rounded(CELL * 0.5)
        .child(
            el().key("fill")
                .absolute(0.0, HALF - filled)
                .size(CELL, filled)
                .fill(fill_color)
                .motion(Spring::NONE)
                .instant_changes(),
        )
        .child(
            glyph(source, 30.0, if filled > 38.0 { tint } else { ink(0.95) })
                .absolute((CELL - 30.0) * 0.5, HALF - 50.0)
                .inert(),
        );
    if percent.is_some() {
        body = body
            .on_drag(move |s: &mut PopoverState, d: &mut Drag, _: &mut Tx| {
                if d.phase == Phase::Up {
                    s.active_slider_drag = false;
                    s.active_slider_target = None;
                    if d.cancelled() {
                        return;
                    }
                } else {
                    s.active_slider_drag = true;
                    s.active_slider_target = Some(kind);
                }
                apply(s, (1.0 - d.y / d.h.max(1.0)).clamp(0.0, 1.0));
            })
            .on_wheel(move |s: &mut PopoverState, ev: WheelEvent, _: &mut Tx| {
                if ev.dy.abs() < 0.01 {
                    return false;
                }
                let now = match &s.content {
                    PopoverContent::ControlCenter(cc) => match kind {
                        ControlCenterSliderKind::Volume => cc.volume_percent,
                        ControlCenterSliderKind::Brightness => cc.brightness_percent.unwrap_or(0),
                    },
                    _ => return false,
                };
                let step = if ev.dy > 0.0 { 4 } else { -4 };
                apply(s, f32::from((i16::from(now) + step).clamp(0, 100)) / 100.0);
                true
            });
        if kind == ControlCenterSliderKind::Volume {
            body = body.on_secondary_press(|s: &mut PopoverState, _, tx: &mut Tx| {
                s.open_cc_floating_sheet(ControlCenterSheetKind::Sound, Some(tx));
                call(&s.callbacks.on_toggle_sound_outputs);
            });
        }
    } else {
        body = body.opacity(0.45);
    }
    let held_scale = if held { press_scale(s, 1.03) } else { 1.0 };
    pane(
        el().key(format!("{key}-pane"))
            .size(CELL, HALF)
            .scale(held_scale)
            .child(body),
        CELL * 0.5,
    )
}

fn round(
    s: &PopoverState,
    key: &'static str,
    title: &'static str,
    source: &'static Icon,
    on: Option<bool>,
    tint: Color,
    toggle: fn(&mut PopoverState),
) -> El {
    let active = on == Some(true);
    let mut base = el()
        .key(key)
        .role("switch")
        .label(title)
        .help(title)
        .size(CELL, CELL)
        .center();
    if on.is_some() {
        base = base
            .press_scale(press_scale(s, 1.06))
            .on_press(move |s: &mut PopoverState| {
                if !s.active_slider_drag {
                    toggle(s);
                }
            });
    } else {
        base = base.opacity(0.45);
    }
    let base = base.child(glyph(source, 30.0, if active { tint } else { ink(1.0) }));
    if active {
        base.radius(CELL * 0.5)
            .fill(Color::WHITE)
            .shadow(5.0, 16.0, Color::BLACK.alpha(0.16))
    } else {
        crate::glass::thin_pane(base.hover(ink(0.1)), CELL * 0.5)
    }
}

fn media(s: &PopoverState, cc: &ControlCenterState, title: &str) -> El {
    let art = el()
        .size(64.0, 64.0)
        .radius(17.0)
        .continuous_corners()
        .center()
        .linear_gradient(
            150.0 / 180.0 * PI,
            [
                (0.0, crate::colors::srgb_rgba(255, 134, 120, 1.0)),
                (1.0, crate::colors::srgb_rgba(233, 44, 92, 1.0)),
            ],
        )
        .child(glyph(&glass::MUSIC, 34.0, ink(1.0)));
    let key = |id: &'static str,
               name: &'static str,
               source: &'static Icon,
               size: f32,
               ready: bool,
               run: fn(&mut PopoverState)| {
        let mut button = el()
            .key(id)
            .role("button")
            .label(name)
            .size(38.0, 46.0)
            .center()
            .radius(19.0);
        if ready {
            button = button
                .hover(ink(0.14))
                .press_scale(press_scale(s, 0.88))
                .on_press(run);
        }
        button.child(glyph(source, size, ink(if ready { 1.0 } else { 0.35 })))
    };
    let artist = cc
        .media_artist
        .as_deref()
        .map(str::trim)
        .filter(|a| !a.is_empty());
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(truncated(title, 17.0, 620.0, ink(1.0)))
        .children(artist.map(|a| truncated(a, 14.0, 450.0, ink(0.74))));
    let transport = row()
        .center_y()
        .child(key(
            "cc-media-prev",
            tr(cc.locale, ["上一首", "上一首", "上一首", "Previous"]),
            &glass::PREVIOUS,
            25.0,
            cc.media_can_prev,
            |s| call(&s.callbacks.on_media_prev),
        ))
        .child(key(
            "cc-media-play",
            tr(cc.locale, ["播放或暂停", "播放或暫停", "播放或暫停", "Play or pause"]),
            if cc.media_is_playing { &glass::PAUSE } else { &glass::PLAY },
            32.0,
            true,
            |s| {
                if let Some(inner) = s.control_center_mut() {
                    inner.media_is_playing = !inner.media_is_playing;
                }
                call(&s.callbacks.on_media_play_pause);
            },
        ))
        .child(key(
            "cc-media-next",
            tr(cc.locale, ["下一首", "下一首", "下一首", "Next"]),
            &glass::NEXT,
            25.0,
            cc.media_can_next,
            |s| call(&s.callbacks.on_media_next),
        ));
    pane(
        row()
            .key("cc-media-card")
            .hit()
            .w_full()
            .h(MEDIA_H)
            .pl(14.0)
            .pr(12.0)
            .gap(13.0)
            .center_y()
            .child(art)
            .child(words)
            .child(transport),
        34.0,
    )
}

// ---------------------------------------------------------------------------
// List pages: Wi-Fi, Bluetooth, sound output
// ---------------------------------------------------------------------------

fn switch(key: &'static str, title: &'static str, on: bool, toggle: fn(&mut PopoverState)) -> El {
    el().key(key)
        .role("switch")
        .label(title)
        .size(62.0, 30.0)
        .radius(15.0)
        .fill(if on { hue::green() } else { ink(0.2) })
        .on_press(toggle)
        .child(
            el().key("knob")
                .absolute(if on { 22.5 } else { 2.5 }, 2.5)
                .size(37.0, 25.0)
                .radius(12.5)
                .fill(Color::WHITE)
                .shadow(2.0, 6.0, Color::BLACK.alpha(0.25)),
        )
}

fn header(
    s: &PopoverState,
    title: &'static str,
    source: &'static Icon,
    on: bool,
    back: bool,
    trailing: Option<El>,
) -> El {
    let lead = if back {
        badge(52.0, &glass::CHEVRON_LEFT, 26.0, None)
            .key("panel-back")
            .role("button")
            .label(tr(s.locale, ["返回", "返回", "返回", "Back"]))
            .hover(ink(0.26))
            .press_scale(press_scale(s, 0.92))
            .on_press(|s: &mut PopoverState, tx: &mut Tx| s.close_cc_floating_sheet(Some(tx)))
    } else {
        badge(52.0, source, 28.0, on.then(hue::blue))
    };
    pane(
        row()
            .key("panel-header")
            .hit()
            .w_full()
            .h(HEADER_H)
            .pl(8.0)
            .pr(16.0)
            .gap(12.0)
            .center_y()
            .child(lead)
            .child(label(title, 18.0, 620.0, ink(1.0)))
            .child(spacer())
            .children(trailing),
        HEADER_H * 0.5,
    )
}

fn footer(
    s: &PopoverState,
    key: &'static str,
    title: &'static str,
    open: fn(&mut PopoverState),
) -> El {
    pane(
        row()
            .key(key)
            .role("button")
            .label(title)
            .w_full()
            .h(FOOTER_H)
            .center()
            .hover(ink(0.12))
            .press_scale(press_scale(s, 0.97))
            .on_press(move |s: &mut PopoverState| {
                dismiss(s);
                open(s);
            })
            .child(label(title, 18.0, 500.0, ink(1.0))),
        FOOTER_H * 0.5,
    )
}

fn list(rows: Vec<El>) -> El {
    let count = rows.len();
    let mut lines = col().key("panel-rows").w_full();
    for (index, line) in rows.into_iter().enumerate() {
        let mut slot = el().w_full().h(ROW_H).child(line);
        if index > 0 {
            slot = slot.child(hairline().absolute(0.0, 0.0));
        }
        lines = lines.child(slot);
    }
    let height = count.min(LIST_ROWS) as f32 * ROW_H;
    let mut view = el().key("panel-scroll").w_full().h(height);
    if count > LIST_ROWS {
        view = view.scroll(ScrollSpec::default());
    }
    pane(
        el().key("panel-list")
            .hit()
            .w_full()
            .h(height + LIST_PAD * 2.0)
            .py(LIST_PAD)
            .clip_rounded(34.0)
            .child(view.child(lines)),
        34.0,
    )
}

fn message(value: &str) -> El {
    pane(
        row()
            .key("panel-message")
            .hit()
            .w_full()
            .h(96.0)
            .px(24.0)
            .center()
            .child(label(value, 16.0, 500.0, ink(0.82))),
        34.0,
    )
}

fn line(key: String, title: &str, strong: bool, lead: Option<El>, tail: Vec<El>) -> El {
    let mut line = row()
        .key(key)
        .role("button")
        .label(title.to_owned())
        .w_full()
        .h(ROW_H)
        .pl(17.0)
        .pr(20.0)
        .gap(11.0)
        .center_y()
        .hover(ink(0.1))
        .press(ink(0.18))
        .no_focus_ring()
        .child(el().size(22.0, 22.0).center().children(lead))
        .child(
            text(title)
                .font(font(18.0, if strong { 620.0 } else { 500.0 }))
                .color(ink(1.0))
                .motion(Spring::NONE)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        );
    for item in tail {
        line = line.child(item);
    }
    line
}

fn check() -> El {
    glyph(&glass::CHECK, 22.0, hue::check_blue())
}

fn wifi_page(s: &PopoverState, cc: &ControlCenterState, back: bool) -> El {
    let strings = cc.locale.strings();
    let on = cc.wifi_adapter_present && cc.wifi_radio_on;
    let toggle = cc.wifi_adapter_present.then(|| {
        switch(
            "wifi-switch",
            strings.cc_wireless_network,
            on,
            PopoverState::trigger_wifi_circle_toggle,
        )
    });
    let mut page = col().gap(GAP).child(header(
        s,
        strings.cc_wireless_network,
        if on { &glass::WIFI } else { &glass::WIFI_OFF },
        on,
        back,
        toggle,
    ));
    let error = s
        .wifi_password_error
        .as_deref()
        .or(cc.wifi_status_error.as_deref())
        .filter(|e| !e.trim().is_empty());
    if let Some(name) = s.wifi_password_target_ssid.as_deref() {
        page = page.child(password(s, cc, name, error));
    } else {
        let mut rows = Vec::new();
        if cc.ethernet_connected {
            rows.push(line(
                "net-wired".into(),
                strings.cc_wired_network,
                true,
                Some(check()),
                vec![glyph(&glass::WIRED, 22.0, ink(1.0))],
            ));
        }
        if on {
            let mut found: Vec<&WifiNetworkViewItem> = cc
                .wifi_networks
                .iter()
                .filter(|n| !n.ssid.trim().is_empty())
                .collect();
            found.sort_by_key(|n| (!n.connected, !n.has_profile));
            rows.extend(
                found
                    .iter()
                    .enumerate()
                    .map(|(index, net)| wifi_line(cc, index, net)),
            );
        }
        page = page.child(if !rows.is_empty() {
            list(rows)
        } else if !cc.wifi_adapter_present {
            message(strings.cc_no_wifi_adapter)
        } else if !on {
            message(tr(
                cc.locale,
                ["无线网络已关闭", "無線網路已關閉", "無線網絡已關閉", "Wi-Fi is off"],
            ))
        } else if cc.wifi_scanning {
            message(strings.cc_scanning)
        } else {
            message(strings.cc_no_wifi_networks)
        });
        if let Some(error) = error {
            page = page.child(message(error));
        }
    }
    page.child(footer(
        s,
        "wifi-settings",
        tr(
            cc.locale,
            ["其他网络与设置", "其他網路與設定", "其他網絡與設定", "More networks & settings"],
        ),
        |s| call(&s.callbacks.on_open_wifi_settings),
    ))
}

fn wifi_line(cc: &ControlCenterState, index: usize, net: &WifiNetworkViewItem) -> El {
    let strings = cc.locale.strings();
    let connecting = cc.wifi_connecting_ssid.as_deref() == Some(net.ssid.as_str());
    let mut tail = Vec::new();
    if net.connected {
        tail.push(
            row()
                .key("wifi-disconnect")
                .role("button")
                .label(strings.cc_disconnect)
                .h(34.0)
                .px(14.0)
                .center()
                .radius(17.0)
                .fill(ink(0.2))
                .hover(ink(0.32))
                .group_opacity(0.0, 1.0)
                .on_press(|s: &mut PopoverState| {
                    if let Some(inner) = s.control_center_mut() {
                        inner.wifi_connected = false;
                        for item in &mut inner.wifi_networks {
                            item.connected = false;
                        }
                    }
                    call(&s.callbacks.on_wifi_disconnect);
                })
                .child(label(strings.cc_disconnect, 14.5, 560.0, ink(1.0))),
        );
    } else if connecting {
        tail.push(label(strings.cc_connecting, 14.0, 500.0, ink(0.7)));
    }
    if net.secured && !connecting {
        tail.push(glyph(&glass::LOCK, 17.0, ink(0.55)));
    }
    tail.push(glyph(glass::wifi_glyph(net.signal_bars), 22.0, ink(1.0)));
    let line = line(
        format!("wifi-row-{index}"),
        &net.ssid,
        net.connected,
        net.connected.then(check),
        tail,
    )
    .hover_group();
    if net.connected {
        return line;
    }
    let (ssid, security, cipher, guid) = (
        net.ssid.clone(),
        net.security_tag.clone(),
        net.cipher_tag.clone(),
        net.interface_guid_u128,
    );
    let (known, secured) = (net.has_profile, net.secured);
    line.on_press(move |s: &mut PopoverState, tx: &mut Tx| {
        if !known && secured {
            s.open_wifi_password_for(
                ssid.clone(),
                security.clone(),
                cipher.clone(),
                guid,
                Some(tx),
            );
            return;
        }
        s.close_wifi_password(true);
        if let Some(inner) = s.control_center_mut() {
            inner.wifi_connecting_ssid = Some(ssid.clone());
            inner.wifi_status_error = None;
        }
        if known {
            if let Some(callback) = &s.callbacks.on_wifi_connect_saved {
                callback(&ssid, guid);
            }
        } else if let Some(callback) = &s.callbacks.on_wifi_connect_password {
            callback(&ssid, &[], &security, &cipher, guid);
        }
    })
}

fn password(s: &PopoverState, cc: &ControlCenterState, name: &str, error: Option<&str>) -> El {
    let strings = cc.locale.strings();
    let field = text_input(&s.wifi_password_edit, font(17.0, 500.0))
        .key("cc-wifi-password-input")
        .label(strings.cc_password_placeholder)
        .single_line()
        .secure()
        .revealed(s.wifi_password_revealed)
        .grow(1.0)
        .min_w(0.0)
        .color(ink(1.0))
        .caret(hue::check_blue(), hue::check_blue().alpha(0.35))
        .placeholder(strings.cc_password_placeholder, ink(0.5))
        .on_edit(|s: &mut PopoverState| &mut s.wifi_password_edit)
        .on_input_key(
            |s: &mut PopoverState, ev: &KeyEvent, _: &mut Tx| match ev.key {
                Key::Enter => {
                    s.submit_wifi_password();
                    true
                }
                Key::Escape => {
                    s.close_wifi_password(true);
                    true
                }
                _ => false,
            },
        );
    let eye = el()
        .key("wifi-password-eye")
        .role("button")
        .label(tr(cc.locale, ["显示密码", "顯示密碼", "顯示密碼", "Show password"]))
        .size(34.0, 34.0)
        .center()
        .radius(17.0)
        .hover(ink(0.16))
        .on_press(|s: &mut PopoverState| s.wifi_password_revealed = !s.wifi_password_revealed)
        .child(glyph(
            &glass::EYE,
            21.0,
            ink(if s.wifi_password_revealed { 1.0 } else { 0.55 }),
        ));
    let button = |key: &'static str, title: &'static str, fill: Color, run: fn(&mut PopoverState)| {
        row()
            .key(key)
            .role("button")
            .label(title)
            .grow(1.0)
            .h(48.0)
            .center()
            .radius(24.0)
            .fill(fill)
            .hover(fill.mix(Color::WHITE, 0.14).alpha((fill.a + 0.08).min(1.0)))
            .press_scale(press_scale(s, 0.97))
            .on_press(run)
            .child(label(title, 17.0, 600.0, ink(1.0)))
    };
    pane(
        col()
            .key("wifi-password")
            .hit()
            .w_full()
            .padding(16.0)
            .gap(13.0)
            .child(
                row()
                    .w_full()
                    .px(6.0)
                    .gap(10.0)
                    .center_y()
                    .child(glyph(&glass::LOCK, 18.0, ink(0.8)))
                    .child(truncated(name, 18.0, 620.0, ink(1.0))),
            )
            .child(
                row()
                    .w_full()
                    .h(50.0)
                    .pl(18.0)
                    .pr(8.0)
                    .gap(6.0)
                    .center_y()
                    .radius(25.0)
                    .fill(Color::BLACK.alpha(0.22))
                    .child(field)
                    .child(eye),
            )
            .children(error.map(|e| label(e, 14.0, 500.0, hue::soft_red())))
            .child(
                row()
                    .w_full()
                    .gap(10.0)
                    .child(button(
                        "wifi-password-cancel",
                        strings.cc_cancel,
                        ink(0.17),
                        |s| s.close_wifi_password(true),
                    ))
                    .child(button(
                        "wifi-password-join",
                        strings.cc_join,
                        hue::blue(),
                        PopoverState::submit_wifi_password,
                    )),
            ),
        34.0,
    )
}

pub(super) const NETWORK_HEIGHT: f32 = PAGE_H;

pub(super) fn network(s: &PopoverState, net: &NetworkMenuState) -> El {
    stage("panel-network", NETWORK_HEIGHT, wifi_page(s, &net.cc, false))
}

fn bluetooth_page(s: &PopoverState, cc: &ControlCenterState) -> El {
    let strings = cc.locale.strings();
    let on = cc.bluetooth_available && cc.bluetooth_enabled;
    let toggle = cc.bluetooth_available.then(|| {
        switch(
            "bluetooth-switch",
            strings.cc_bluetooth,
            on,
            PopoverState::trigger_bluetooth_circle_toggle,
        )
    });
    let rows: Vec<El> = cc
        .bluetooth_paired_devices
        .iter()
        .filter(|d| !d.name.trim().is_empty())
        .enumerate()
        .map(|(index, device)| bluetooth_line(cc, index, device))
        .collect();
    col()
        .gap(GAP)
        .child(header(s, strings.cc_bluetooth, &glass::BLUETOOTH, on, true, toggle))
        .child(if !on {
            message(tr(
                cc.locale,
                ["蓝牙已关闭", "藍牙已關閉", "藍牙已關閉", "Bluetooth is off"],
            ))
        } else if rows.is_empty() {
            message(tr(
                cc.locale,
                ["没有已配对的设备", "沒有已配對的裝置", "沒有已配對的裝置", "No paired devices"],
            ))
        } else {
            list(rows)
        })
        .child(footer(
            s,
            "bluetooth-settings",
            tr(
                cc.locale,
                ["配对新设备", "配對新裝置", "配對新裝置", "Pair a new device"],
            ),
            |s| call(&s.callbacks.on_open_bluetooth_settings),
        ))
}

fn bluetooth_line(cc: &ControlCenterState, index: usize, device: &BluetoothDeviceViewItem) -> El {
    let strings = cc.locale.strings();
    let state = if device.is_connecting {
        Some(strings.cc_connecting.to_string())
    } else if device.is_connected {
        Some(
            device
                .battery_percent
                .map_or_else(|| strings.cc_connected.to_string(), |b| format!("{b}%")),
        )
    } else {
        None
    };
    let (id, container, connected) = (
        device.id.clone(),
        device.container_id.clone(),
        device.is_connected,
    );
    line(
        format!("bluetooth-row-{index}"),
        &device.name,
        device.is_connected,
        Some(if device.is_connected {
            check()
        } else {
            glyph(&glass::DEVICE, 21.0, ink(0.6))
        }),
        state
            .map(|t| label(t, 15.0, 500.0, ink(0.72)))
            .into_iter()
            .collect(),
    )
    .on_press(move |s: &mut PopoverState| {
        if let PopoverContent::ControlCenter(inner) = &mut s.content
            && let Some(item) = inner
                .bluetooth_paired_devices
                .iter_mut()
                .find(|d| d.id == id)
        {
            item.is_connecting = true;
        }
        if let Some(callback) = &s.callbacks.on_bt_toggle_device {
            callback(&id, container.as_deref(), connected);
        }
    })
}

fn sound_page(s: &PopoverState, cc: &ControlCenterState) -> El {
    let strings = cc.locale.strings();
    let rows: Vec<El> = cc
        .audio_output_devices
        .iter()
        .enumerate()
        .map(|(index, device)| {
            let id = device.id.clone();
            line(
                format!("sound-row-{index}"),
                &device.name,
                device.is_default,
                device.is_default.then(check),
                Vec::new(),
            )
            .on_press(move |s: &mut PopoverState| {
                if let Some(inner) = s.control_center_mut() {
                    for item in &mut inner.audio_output_devices {
                        item.is_default = item.id == id;
                    }
                }
                if let Some(callback) = &s.callbacks.on_select_audio_output {
                    callback(&id);
                }
            })
        })
        .collect();
    col()
        .gap(GAP)
        .child(header(s, strings.cc_output_devices, &glass::SPEAKER, true, true, None))
        .child(if rows.is_empty() {
            message(strings.cc_scanning)
        } else {
            list(rows)
        })
        .child(footer(
            s,
            "sound-settings",
            tr(cc.locale, ["声音设置", "音效設定", "聲音設定", "Sound settings"]),
            |s| call(&s.callbacks.on_open_sound_settings),
        ))
}
