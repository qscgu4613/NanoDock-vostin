//! Battery and time panels of the top bar.
use std::f32::consts::PI;

use rune::{
    Color, El, Gradient, Icon, ScrollSpec, Spring, SurfaceFit, col, el, row, spacer, text,
};

use super::battery::{BatteryPopoverState, subtitle_text};
use super::model::{PopoverContent, PopoverState};
use super::notification::{NotificationCenterState, NotificationItemView};
use super::panels::{GAP, WIDTH, call, press_scale, stage, tr};
use crate::glass::{self, font, glyph, hue, ink, label, pane};

// ---------------------------------------------------------------------------
// Battery
// ---------------------------------------------------------------------------

const CELL_H: f32 = 118.0;
const TILE_H: f32 = 102.0;
const HEALTH_H: f32 = 60.0;

pub(super) fn battery_height(b: &BatteryPopoverState) -> f32 {
    let mut height = CELL_H + GAP + TILE_H;
    if health(b).is_some() {
        height += GAP + HEALTH_H;
    }
    height
}

fn health(b: &BatteryPopoverState) -> Option<u32> {
    let (full, design) = (b.full_mwh?, b.design_mwh?);
    (design > 0).then(|| ((f64::from(full) / f64::from(design) * 100.0).round() as u32).min(100))
}

pub(super) fn battery(b: &BatteryPopoverState) -> El {
    let strings = b.locale.strings();
    let percent = b.percent.unwrap_or(0).min(100);
    let powered = b.charging || b.on_ac;
    let rgb = |r, g, bl| crate::colors::srgb_rgba(r, g, bl, 1.0);
    let (light, deep) = if percent <= 20 && !powered {
        (rgb(255, 122, 112), rgb(232, 48, 40))
    } else {
        (rgb(95, 226, 131), rgb(40, 184, 79))
    };
    let status = if powered && !b.charging {
        strings.battery_status_plugged.to_string()
    } else {
        subtitle_text(b, strings, b.locale)
    };
    let mut level = el()
        .absolute(0.0, 0.0)
        .size((WIDTH * f32::from(percent) / 100.0).max(8.0), CELL_H)
        .gradient(light, deep)
        .inert();
    if percent < 98 {
        level = level.radius(12.0);
    }
    let mut number = row().gap(5.0).center_y();
    if powered {
        number = number.child(glyph(&glass::BOLT, 36.0, ink(1.0)));
    }
    number = number.child(
        row()
            .items_end()
            .gap(3.0)
            .child(
                text(
                    b.percent
                        .map_or_else(|| "—".to_string(), |p| p.min(100).to_string()),
                )
                .font(font(62.0, 620.0).tracking(-2.0))
                .color(ink(1.0))
                .motion(Spring::NONE),
            )
            .child(el().pb(9.0).child(label("%", 30.0, 600.0, ink(1.0)))),
    );
    let hero = pane(
        el().key("battery-hero")
            .hit()
            .size(WIDTH, CELL_H)
            .clip_rounded(40.0)
            .child(level)
            .child(
                row()
                    .absolute(0.0, 0.0)
                    .size(WIDTH, CELL_H)
                    .pl(26.0)
                    .pr(34.0)
                    .center_y()
                    .child(number)
                    .child(spacer())
                    .child(label(status, 16.0, 620.0, ink(1.0))),
            ),
        40.0,
    );
    let watts = |mw: Option<u32>| {
        mw.filter(|_| b.sample_ready)
            .map(|v| ((f64::from(v) / 1000.0).round() as u32).to_string())
    };
    let power = row()
        .w_full()
        .gap(12.0)
        .child(power_tile(
            "battery-cpu",
            tr(b.locale, ["处理器", "處理器", "處理器", "CPU"]),
            watts(b.cpu_mw),
        ))
        .child(power_tile(
            "battery-gpu",
            tr(b.locale, ["显卡", "顯示卡", "顯示卡", "GPU"]),
            watts(if b.gpu_asleep { Some(0) } else { b.gpu_mw }),
        ))
        .child(power_tile(
            "battery-rest",
            tr(b.locale, ["其余", "其餘", "其餘", "Other"]),
            watts(Some(b.rest_mw)),
        ));
    let mut modules = col().gap(GAP).child(hero).child(power);
    if let Some(health) = health(b) {
        modules = modules.child(pane(
            row()
                .key("battery-health")
                .hit()
                .w_full()
                .h(HEALTH_H)
                .px(24.0)
                .center_y()
                .child(label(
                    tr(
                        b.locale,
                        ["电池健康", "電池健康度", "電池健康度", "Battery health"],
                    ),
                    18.0,
                    620.0,
                    ink(1.0),
                ))
                .child(spacer())
                .child(label(format!("{health}%"), 18.0, 620.0, ink(1.0))),
            HEALTH_H * 0.5,
        ));
    }
    stage("panel-battery", battery_height(b), modules)
}

fn power_tile(key: &'static str, name: &'static str, value: Option<String>) -> El {
    let unit = value
        .is_some()
        .then(|| el().pb(5.0).child(label("W", 17.0, 600.0, ink(0.78))));
    pane(
        col()
            .key(key)
            .hit()
            .grow(1.0)
            
            .h(TILE_H)
            .pl(17.0)
            .justify_center()
            .gap(1.0)
            .child(
                row()
                    .items_end()
                    .gap(3.0)
                    .child(
                        text(value.unwrap_or_else(|| "—".into()))
                            .font(font(34.0, 620.0).tracking(-0.8))
                            .color(ink(1.0))
                            .motion(Spring::NONE),
                    )
                    .children(unit),
            )
            .child(label(name, 15.0, 450.0, ink(0.8))),
        30.0,
    )
}

// ---------------------------------------------------------------------------
// Time
// ---------------------------------------------------------------------------

/// Local wall-clock time shown on the time panel.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PanelClock {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    /// `0` is Sunday.
    pub weekday: u8,
    /// Hours and minutes, already in the user's 12/24-hour style.
    pub time: String,
}

/// Current weather shown in the corner of the calendar.
#[derive(Clone, Debug)]
pub struct PanelWeather {
    pub city: String,
    pub degrees: i32,
    pub icon: &'static Icon,
}

impl PartialEq for PanelWeather {
    fn eq(&self, other: &Self) -> bool {
        self.city == other.city
            && self.degrees == other.degrees
            && self.icon.name == other.icon.name
    }
}

const LOCK_H: f32 = 124.0;
const CAL_CELL_H: f32 = 35.0;
const CAL_HEAD_H: f32 = 34.0;
const CAL_WEEK_H: f32 = 24.0;
const CAL_PAD_TOP: f32 = 16.0;
const CAL_PAD_BOTTOM: f32 = 14.0;
const NOTE_H: f32 = 78.0;
const NOTE_GAP: f32 = 10.0;
const NOTES_SHOWN: usize = 4;
const CLEAR_H: f32 = 44.0;

fn days_in_month(year: u16, month: u8) -> u8 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Empty cells before the first day, with weeks starting on Monday.
fn lead_cells(clock: &PanelClock) -> usize {
    let back = usize::from(clock.day.max(1) - 1) % 7;
    let first = (usize::from(clock.weekday) + 7 - back) % 7;
    (first + 6) % 7
}

fn weeks(clock: &PanelClock) -> usize {
    (lead_cells(clock) + usize::from(days_in_month(clock.year, clock.month))).div_ceil(7)
}

fn calendar_height(clock: &PanelClock) -> f32 {
    CAL_PAD_TOP + CAL_HEAD_H + CAL_WEEK_H + weeks(clock) as f32 * CAL_CELL_H + CAL_PAD_BOTTOM
}

fn notes_view_height(count: usize) -> f32 {
    let shown = count.min(NOTES_SHOWN) as f32;
    shown * NOTE_H + (shown - 1.0) * NOTE_GAP
}

pub(super) fn time_height(nc: &NotificationCenterState) -> f32 {
    let notes = match nc.items.len() {
        0 => 0.0,
        n => GAP + notes_view_height(n) + GAP + CLEAR_H,
    };
    LOCK_H + GAP + calendar_height(&nc.clock) + notes
}

pub(super) fn time(s: &PopoverState, nc: &NotificationCenterState) -> El {
    let clock = &nc.clock;
    let zh = nc.locale.is_chinese();
    let day_name = if zh {
        ["星期日", "星期一", "星期二", "星期三", "星期四", "星期五", "星期六"]
    } else {
        ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"]
    }[usize::from(clock.weekday) % 7];
    let month_name = if zh {
        [
            "一月", "二月", "三月", "四月", "五月", "六月", "七月", "八月", "九月", "十月",
            "十一月", "十二月",
        ]
    } else {
        [
            "January", "February", "March", "April", "May", "June", "July", "August", "September",
            "October", "November", "December",
        ]
    }[usize::from(clock.month.clamp(1, 12)) - 1];
    let date = if zh {
        format!("{}月{}日 {day_name}", clock.month, clock.day)
    } else {
        format!("{day_name}, {month_name} {}", clock.day)
    };
    let digits = if clock.time.chars().count() > 5 { 74.0 } else { 104.0 };
    let face = col()
        .key("time-face")
        .w_full()
        .h(LOCK_H)
        .items_center()
        .child(label(date, 19.0, 620.0, ink(0.94)))
        .child(
            text(clock.time.as_str())
                .font(font(digits, 500.0).tracking(-4.5).lh(digits * 0.96))
                .color(ink(1.0))
                .text_gradient(Gradient::linear(
                    PI,
                    [(0.1, ink(1.0)), (0.62, ink(0.74)), (1.0, ink(0.95))],
                ))
                .motion(Spring::NONE),
        );
    let mut modules = col()
        .gap(GAP)
        .child(face)
        .child(calendar(nc, month_name, zh));
    if !nc.items.is_empty() {
        modules = modules
            .child(notes(s, nc))
            .child(row().w_full().justify_center().child(clear_button(s, nc)));
    }
    stage("panel-time", time_height(nc), modules)
}

fn clear_button(s: &PopoverState, nc: &NotificationCenterState) -> El {
    pane(
        row()
            .key("notes-clear")
            .role("button")
            .label(nc.locale.strings().nc_clear_all)
            .h(CLEAR_H)
            .px(22.0)
            .center()
            .hover(ink(0.12))
            .press_scale(press_scale(s, 0.96))
            .on_press(|s: &mut PopoverState| {
                if let PopoverContent::NotificationCenter(inner) = &mut s.content {
                    inner.items.clear();
                }
                call(&s.callbacks.on_clear_all_notifications);
            })
            .child(label(
                tr(
                    nc.locale,
                    ["清除全部通知", "清除全部通知", "清除全部通知", "Clear all"],
                ),
                16.0,
                500.0,
                ink(1.0),
            )),
        CLEAR_H * 0.5,
    )
}

fn calendar(nc: &NotificationCenterState, month_name: &str, zh: bool) -> El {
    let clock = &nc.clock;
    let slot = |height: f32| row().grow(1.0).h(height).center();
    let names = if zh {
        ["一", "二", "三", "四", "五", "六", "日"]
    } else {
        ["M", "T", "W", "T", "F", "S", "S"]
    };
    let mut head = row().w_full();
    for name in names {
        head = head.child(slot(CAL_WEEK_H).child(label(name, 13.0, 500.0, ink(0.62))));
    }
    let weather = nc.weather.as_ref().map(|w| {
        let degrees = w.degrees.to_string().replace('-', "−");
        row()
            .gap(6.0)
            .center_y()
            .child(glyph(w.icon, 19.0, ink(1.0)))
            .child(label(format!("{} {degrees}°", w.city), 16.0, 500.0, ink(1.0)))
    });
    let mut card = col()
        .key("time-calendar")
        .hit()
        .w_full()
        .h(calendar_height(clock))
        .px(16.0)
        .pt(CAL_PAD_TOP)
        .child(
            row()
                .w_full()
                .h(CAL_HEAD_H)
                .px(9.0)
                .pb(6.0)
                .center_y()
                .child(label(month_name, 19.0, 620.0, ink(1.0)))
                .child(spacer())
                .children(weather),
        )
        .child(head);
    let (lead, count) = (
        lead_cells(clock),
        usize::from(days_in_month(clock.year, clock.month)),
    );
    for week in 0..weeks(clock) {
        let mut line = row().w_full().h(CAL_CELL_H);
        for column in 0..7 {
            let day = (week * 7 + column + 1)
                .checked_sub(lead)
                .filter(|d| (1..=count).contains(d));
            line = line.child(slot(CAL_CELL_H).children(day.map(|day| {
                if day == usize::from(clock.day) {
                    row()
                        .size(36.0, 36.0)
                        .center()
                        .radius(18.0)
                        .fill(hue::red())
                        .child(label(day.to_string(), 17.0, 660.0, Color::WHITE))
                } else {
                    let alpha = if column >= 5 { 0.55 } else { 1.0 };
                    label(day.to_string(), 17.0, 500.0, ink(alpha))
                }
            })));
        }
        card = card.child(line);
    }
    pane(card, 34.0)
}

fn notes(s: &PopoverState, nc: &NotificationCenterState) -> El {
    let mut view = el()
        .key("notes-scroll")
        .w_full()
        .h(notes_view_height(nc.items.len()));
    if nc.items.len() > NOTES_SHOWN {
        view = view.scroll(ScrollSpec::default()).clip_rounded(26.0);
    }
    let mut cards = col().w_full().gap(NOTE_GAP);
    for item in &nc.items {
        cards = cards.child(note(s, item));
    }
    view.child(cards)
}

fn note(s: &PopoverState, item: &NotificationItemView) -> El {
    let id = item.id;
    let picture = match s.notification_icons.get(&item.icon_key) {
        Some(pixels) => el()
            .size(44.0, 44.0)
            .radius(11.0)
            .continuous_corners()
            .clip_rounded(11.0)
            .pixels_fit(pixels, SurfaceFit::Fit),
        None => el()
            .size(44.0, 44.0)
            .radius(11.0)
            .fill(ink(0.18))
            .center()
            .child(label(
                crate::colors::fallback_monogram(&item.app_name, &item.icon_key),
                20.0,
                620.0,
                ink(0.95),
            )),
    };
    let title = [item.title.trim(), item.app_name.trim()]
        .into_iter()
        .find(|t| !t.is_empty())
        .unwrap_or("Windows");
    let close = el()
        .key(format!("note-close-{id}"))
        .role("button")
        .label(tr(s.locale, ["清除", "清除", "清除", "Dismiss"]))
        .absolute(WIDTH - 36.0, 8.0)
        .size(28.0, 28.0)
        .center()
        .radius(14.0)
        .fill(ink(0.24))
        .hover(ink(0.4))
        .group_opacity(0.0, 1.0)
        .on_press(move |s: &mut PopoverState| {
            if let PopoverContent::NotificationCenter(inner) = &mut s.content {
                inner.items.retain(|n| n.id != id);
            }
            if let Some(callback) = &s.callbacks.on_dismiss_notification {
                callback(id);
            }
        })
        .child(glyph(&glass::CLOSE, 15.0, ink(1.0)));
    let heading = row()
        .w_full()
        .gap(8.0)
        .center_y()
        .child(
            text(title)
                .font(font(16.0, 620.0))
                .color(ink(1.0))
                .motion(Spring::NONE)
                .truncate()
                .grow(1.0)
                .min_w(0.0),
        )
        .child(label(item.relative_time.as_str(), 13.0, 450.0, ink(0.66)));
    let words = col()
        .grow(1.0)
        .min_w(0.0)
        .gap(1.0)
        .child(heading)
        .child(
            text(item.body.trim())
                .font(font(14.0, 450.0))
                .color(ink(0.84))
                .motion(Spring::NONE)
                .max_lines(2)
                .w_full(),
        );
    pane(
        row()
            .key(format!("note-{id}"))
            .role("button")
            .label(title.to_owned())
            .hover_group()
            .w_full()
            .h(NOTE_H)
            .px(16.0)
            .gap(13.0)
            .center_y()
            .hover(ink(0.08))
            .on_press(move |s: &mut PopoverState| {
                if let Some(callback) = &s.callbacks.on_activate_notification {
                    callback(id);
                }
            })
            .child(picture)
            .child(words)
            .child(close),
        26.0,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_places_the_first_day_under_its_weekday() {
        let day = |year, month, day, weekday| PanelClock {
            year,
            month,
            day,
            weekday,
            time: String::new(),
        };
        // 20 December 2026 is a Sunday; the month starts on a Tuesday and needs five weeks.
        let december = day(2026, 12, 20, 0);
        assert_eq!((lead_cells(&december), weeks(&december)), (1, 5));
        // 1 February 2027 is a Monday, so the month fills exactly four weeks.
        let february = day(2027, 2, 1, 1);
        assert_eq!((lead_cells(&february), weeks(&february)), (0, 4));
        assert_eq!(days_in_month(2028, 2), 29);
    }
}
