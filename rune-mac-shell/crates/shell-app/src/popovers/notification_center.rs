//! Notification Center popover state builder and async refresh kickoff.

use std::sync::{Arc, Mutex};

use shell_ui::popover::{PanelClock, PanelWeather};
use shell_ui::{NotificationCenterState, NotificationItemView, RgbaImage};

use crate::state::ShellRuntime;

use super::controller::PopoverController;

/// Builds the live [`NotificationCenterState`] from shared runtime snapshots, populating
/// per-app grouping metadata, optional attribution (`通过 Microsoft Edge`), cached `48×48` / Dock /
/// Launcher app icons, and currently collapsed group keys.
/// Local time for the time panel, in the zone and hour style chosen for the bar clock.
pub(crate) fn panel_clock(prefs: &shell_win32::dock_store::Preferences) -> PanelClock {
    let (year, month, day, weekday, hour, minute) = prefs.clock_parts();
    PanelClock {
        year,
        month: month as u8,
        day: day as u8,
        weekday: weekday as u8,
        time: if prefs.twelve_hour {
            format!("{}:{minute:02}", (hour + 11) % 12 + 1)
        } else {
            format!("{hour:02}:{minute:02}")
        },
    }
}

/// Reads city, temperature and sky out of the weather widget, which owns the weather refresh.
fn panel_weather(widgets: &[shell_ui::widget_renderer::DesktopWidgetItemView]) -> Option<PanelWeather> {
    use shell_ui::glass;
    use shell_widget_ir::{KeyedWidgetNode, SfSymbol, WidgetNode};

    #[derive(Default)]
    struct Found {
        city: Option<String>,
        degrees: Option<i32>,
        sky: Option<SfSymbol>,
    }
    fn walk(node: &KeyedWidgetNode, found: &mut Found) {
        match &node.node {
            WidgetNode::Column { children, .. }
            | WidgetNode::Row { children, .. }
            | WidgetNode::ZStack { children } => children.iter().for_each(|c| walk(c, found)),
            WidgetNode::CardSection { child, .. } => walk(child, found),
            WidgetNode::Text { value, .. } => match node.key.as_str() {
                "c" | "city" => found.city = Some(value.clone()),
                "tp" | "temp" => found.degrees = value.trim_end_matches('°').parse().ok(),
                _ => {}
            },
            WidgetNode::Icon { symbol, .. } if node.key == "ico" => found.sky = Some(*symbol),
            _ => {}
        }
    }
    let tree = widgets.iter().find(|w| w.widget_id == "weather_air")?.tree.as_ref()?;
    let mut found = Found::default();
    walk(&tree.root, &mut found);
    let icon = match found.sky {
        Some(SfSymbol::SunMax) => &glass::SUN,
        Some(SfSymbol::Moon) => &glass::MOON,
        Some(SfSymbol::CloudSun) => &glass::CLOUD_SUN,
        Some(SfSymbol::CloudRain) => &glass::RAIN,
        Some(SfSymbol::CloudBolt) => &glass::THUNDER,
        Some(SfSymbol::Snow) => &glass::SNOW,
        _ => &glass::CLOUD,
    };
    Some(PanelWeather { city: found.city?, degrees: found.degrees?, icon })
}

pub fn build_notification_center_state(runtime: &ShellRuntime) -> NotificationCenterState {
    let locale = runtime.locale();
    let mut ws = runtime.widget_summary_snapshot();
    let (glass_tinted, frosted_cards,prefs) = {
        let store = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let cfg = store.settings();
        ws.accessory_items
            .retain(|item| !cfg.hidden_notification_widgets.contains(&item.widget_id));
        (
            cfg.glass_style == shell_win32::dock_store::GlassStyle::Tinted,
            cfg.notification_frosted_cards || cfg.preferences.frosted,
            cfg.preferences.clone(),
        )
    };
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    let snap = runtime
        .last_notifications
        .read()
        .unwrap_or_else(|e| e.into_inner());
    let items = snap
        .items
        .iter()
        .filter(|n|prefs.allows_notification(&n.app_id,&n.app_name))
        .map(|n| {
            let group_key = if !n.group_key.trim().is_empty() {
                n.group_key.clone()
            } else {
                n.app_name.trim().to_ascii_lowercase()
            };
            let (icon_key, icon) = if let Some((w, h, ref px)) = n.icon_rgba
                && let Some(img) = RgbaImage::new(w, h, px.clone())
            {
                let key = if !n.icon_key.is_empty() {
                    n.icon_key.clone()
                } else {
                    format!("app:{group_key}")
                };
                (key, Some(img))
            } else if let Some(fallback) = runtime.resolve_notification_fallback_icon(n) {
                (format!("app:{group_key}"), Some(fallback))
            } else {
                (format!("app:{group_key}"), None)
            };
            NotificationItemView {
                id: n.id,
                group_key,
                app_name: n.app_name.clone(),
                attribution: n.attribution.clone(),
                title: n.title.clone(),
                body: n.body.clone(),
                relative_time: locale
                    .format_relative_notification_time(n.timestamp_unix_secs, now_unix),
                icon_key,
                icon,
            }
        })
        .collect();
    let weather = panel_weather(&ws.accessory_items);
    NotificationCenterState {
        clock: panel_clock(&prefs),
        weather,
        glass_tinted,
        frosted_cards,
        widget_card_style: ws.nc_card_style,
        items,
        collapsed_groups: runtime.nc_collapsed_groups_snapshot(),
        do_not_disturb: runtime.is_do_not_disturb(),
        accessory_widgets: ws.accessory_items,
        aod_mode: ws.aod_mode,
        locale,
    }
}

/// Triggers a non-blocking single-flight Notification Center refresh on MTA and warms any missing
/// Start Menu / Desktop app icons off the UI thread whenever the Clock popover opens or switches
/// into view.
pub(super) fn kickoff_notification_center_async_refresh(
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
) {
    if runtime.is_headless || !runtime.notifications_enabled() {
        return;
    }
    if let Some(hub) = runtime.os_services_hub() {
        hub.refresh_notifications_async();
    }
    let rt_warm = Arc::clone(runtime);
    let pop_warm = Arc::clone(popovers);
    runtime.warm_missing_notification_icons_async(move || {
        if rt_warm.is_notification_center_open() {
            let rt_ui = Arc::clone(&rt_warm);
            let pop_ui = Arc::clone(&pop_warm);
            rt_warm.popover_handle.update(move |state, _| {
                if let Ok(mut ctrl) = pop_ui.try_lock() {
                    ctrl.refresh_open_notification_center_in_place_with_state(
                        Some(state),
                        &rt_ui,
                        &pop_ui,
                    );
                } else {
                    let next_nc = build_notification_center_state(&rt_ui);
                    state.update_notification_center(next_nc);
                }
            });
        }
    });
}
