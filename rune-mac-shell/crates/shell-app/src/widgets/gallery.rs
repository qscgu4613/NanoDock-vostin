//! Library editing keeps the staged order separate from mounted instances.
use super::{
    DesktopWidgetsController,
    layout_store::{
        PersistedAccessorySlot, PersistedWidgetCard, PersistedWidgetItem, WidgetsLayoutFile,
        save_layout_atomic, script_path_for,
    },
    monitor_surfaces::WidgetMonitorTarget,
};
use crate::state::ShellRuntime;
use shell_ui::{
    popover::gallery_window::{Draft, Gallery, Item},
    widget_renderer::{CardRectDip, resolve_non_overlapping_position},
};
use shell_widgets::{WidgetCommand, WidgetMountSpec};
use std::{
    collections::{BTreeMap, HashSet},
    sync::Arc,
};

impl DesktopWidgetsController {
    pub fn open_gallery(&self, rt: &Arc<ShellRuntime>, nc: bool) {
        let Some(handle) = std::sync::OnceLock::get(&rt.widget_gallery) else {
            return;
        };
        if handle.is_visible() {
            let tiled_sidebar = rt
                .settings_store
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .settings()
                .preferences
                .tiled_sidebar;
            handle.update(move |s, _| {
                s.tiled_sidebar = tiled_sidebar;
                s.select(nc, None);
            });
        } else {
            let snapshot = self.gallery_snapshot(rt, nc);
            handle.update(move |s, _| *s = snapshot);
        }
        crate::state::window_focus::present_own_app_window(handle, shell_win32::OWN_APP_ID_WIDGETS);
    }

    pub fn gallery_snapshot(&self, rt: &Arc<ShellRuntime>, nc: bool) -> Gallery {
        let locale = rt.locale();
        let target = self.monitor_target_for_id(Some(self.last_active_widget_monitor_id));
        let (hidden, blur_percent, glass_tinted, frosted, tiled_sidebar) = {
            let store = rt
                .settings_store
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            let cfg = store.settings();
            (
                cfg.hidden_notification_widgets.clone(),
                cfg.preferences.blur,
                cfg.glass_style == shell_win32::dock_store::GlassStyle::Tinted,
                cfg.preferences.frosted,
                cfg.preferences.tiled_sidebar,
            )
        };
        let mut gallery = Gallery {
            locale,
            dark: rt.effective_dark_theme(),
            reduced: rt.effective_reduce_transparency(),
            tiled_sidebar,
            blur_percent,
            glass_tinted,
            frosted,
            notifications: nc,
            templates: self.collect_templates(locale),
            workshop: self.build_workshop_state(rt),
            ..Default::default()
        };
        gallery.draft.desktop_style = self.layout.desktop_card_style;
        gallery.draft.nc_style = self.layout.nc_card_style;
        for t in &gallery.templates {
            for &size in &t.supported_sizes {
                if let Some(tree) = self.evaluate_preview_tree(&t.widget_id, size, locale) {
                    gallery.trees.insert((t.widget_id.clone(), size), tree);
                }
            }
        }
        for card in &self.cards {
            if self.card_monitor_id(card.card_id) != Some(target.monitor_id) {
                continue;
            }
            let Some(item) = card.active_entry().or_else(|| card.entries.first()) else {
                continue;
            };
            gallery.draft.desktop.push(Item {
                existing: Some(card.card_id),
                widget: item.widget_id.clone(),
                size: card.size,
                name: item.display_name.clone(),
            });
            if let Some(tree) = &item.tree {
                gallery
                    .live_trees
                    .insert((false, card.card_id), tree.clone());
            }
        }
        for (slot, item) in self
            .layout
            .accessory_slots
            .iter()
            .zip(&self.accessory_items)
        {
            if hidden.contains(&item.widget_id) {
                continue;
            }
            gallery.draft.accessories.push(Item {
                existing: Some(item.instance_id),
                widget: item.widget_id.clone(),
                size: slot.size,
                name: item.display_name.clone(),
            });
            if let Some(tree) = &item.tree {
                gallery
                    .live_trees
                    .insert((true, item.instance_id), tree.clone());
            }
        }
        gallery.notices = rt
            .last_notifications
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .items
            .iter()
            .take(3)
            .map(|n| (n.app_name.clone(), n.title.clone()))
            .collect();
        let base = gallery.draft.clone();
        let weak = Arc::downgrade(rt);
        gallery.save = Some(Arc::new(move |draft| {
            let rt = weak.upgrade().ok_or("NanoDock")?;
            let widgets = super::resolve_widgets_controller(&rt).ok_or("Widgets")?;
            {
                let mut ctrl = widgets.lock().unwrap_or_else(|e| e.into_inner());
                ctrl.commit_gallery(&base, draft, &target, &rt)?;
            }
            rt.refresh_settings_window();
            Ok(())
        }));
        gallery
    }

    fn commit_gallery(
        &mut self,
        base: &Draft,
        draft: &Draft,
        target: &WidgetMonitorTarget,
        rt: &ShellRuntime,
    ) -> Result<(), String> {
        if base == draft {
            return Ok(());
        }
        let mut settings = rt.settings_store.lock().unwrap_or_else(|e| e.into_inner());
        let old = settings.settings().clone();
        let mut cfg = old.clone();
        let mut next = self.layout.clone();
        next.desktop_card_style = draft.desktop_style;
        next.nc_card_style = draft.nc_style;
        if base.desktop != draft.desktop {
            let live = self
                .cards
                .iter()
                .filter(|card| self.card_monitor_id(card.card_id) == Some(target.monitor_id))
                .map(|c| c.card_id)
                .collect::<Vec<_>>();
            if live
                != base
                    .desktop
                    .iter()
                    .filter_map(|item| item.existing)
                    .collect::<Vec<_>>()
            {
                return Err("桌面布局已改变，请重新打开小组件库".into());
            }
            let updated = self.monitor_target_for_id(Some(target.monitor_id));
            if updated.monitor_id != target.monitor_id {
                return Err("显示器已断开".into());
            }
            let packed = self.pack_desktop(&draft.desktop, &updated)?;
            next.cards.retain(|card| !live.contains(&card.card_id));
            next.cards.extend(packed);
            if !draft.desktop.is_empty() {
                next.show_desktop_widgets = true;
            }
        }
        if base.accessories != draft.accessories {
            let hidden = &old.hidden_notification_widgets;
            let live = self
                .layout
                .accessory_slots
                .iter()
                .filter(|slot| !hidden.contains(&slot.widget_id))
                .map(|s| s.instance_id);
            if !live.eq(base.accessories.iter().filter_map(|item| item.existing)) {
                return Err("通知中心布局已改变，请重新打开小组件库".into());
            }
            next.accessory_slots.clear();
            for item in &draft.accessories {
                let slot = if let Some(id) = item.existing {
                    self.layout
                        .accessory_slots
                        .iter()
                        .find(|s| s.instance_id == id)
                        .cloned()
                        .ok_or("小组件已移除")?
                } else {
                    PersistedAccessorySlot {
                        instance_id: self.alloc_id(),
                        widget_id: item.widget.clone(),
                        size: item.size,
                        settings: BTreeMap::new(),
                    }
                };
                next.accessory_slots.push(slot);
            }
            cfg.hidden_notification_widgets
                .retain(|id| !draft.accessories.iter().any(|v| &v.widget == id));
            next.accessory_slots.extend(
                self.layout
                    .accessory_slots
                    .iter()
                    .filter(|s| cfg.hidden_notification_widgets.contains(&s.widget_id))
                    .cloned(),
            );
        }
        let changed = cfg != old;
        if changed {
            settings.update(cfg).map_err(|e| e.to_string())?;
        }
        if let Err(err) = save_layout_atomic(&self.layout_path, &next) {
            if changed {
                settings.update(old).map_err(|e| format!("{err} · {e}"))?;
            }
            return Err(err.to_string());
        }
        drop(settings);
        if changed {
            rt.record_self_settings_write();
        }
        self.apply_gallery(next, rt);
        Ok(())
    }

    fn pack_desktop(
        &mut self,
        items: &[Item],
        target: &WidgetMonitorTarget,
    ) -> Result<Vec<PersistedWidgetCard>, String> {
        let mut occupied = Vec::new();
        let mut result = Vec::new();
        for item in items {
            let (x, y) = resolve_non_overlapping_position(
                24.,
                44.,
                item.size,
                &occupied,
                target.work_area_dip,
            );
            let (w, h) = item.size.dimensions_dip();
            let rect = CardRectDip { x, y, w, h };
            if occupied.iter().any(|other| rect.overlap_ratio(*other) > 0.)
                || x + w > target.work_area_dip[0] + target.work_area_dip[2] + 1.
                || y + h > target.work_area_dip[1] + target.work_area_dip[3] + 1.
            {
                return Err("桌面空间不足，请移除小组件或选择较小尺寸".into());
            }
            occupied.push(rect);
            let mut card = if let Some(id) = item.existing {
                self.layout
                    .cards
                    .iter()
                    .find(|c| c.card_id == id)
                    .cloned()
                    .ok_or("小组件已移除")?
            } else {
                PersistedWidgetCard {
                    card_id: self.alloc_id(),
                    x_dip: x,
                    y_dip: y,
                    size: item.size,
                    monitor_key: target.monitor_key.clone(),
                    mode_override: None,
                    smart_rotate_enabled: false,
                    active_index: 0,
                    entries: vec![PersistedWidgetItem {
                        instance_id: self.alloc_id(),
                        widget_id: item.widget.clone(),
                        enabled: true,
                        settings: BTreeMap::new(),
                    }],
                }
            };
            card.x_dip = x;
            card.y_dip = y;
            result.push(card);
        }
        Ok(result)
    }

    fn apply_gallery(&mut self, next: WidgetsLayoutFile, rt: &ShellRuntime) {
        if let Some(handle) = &self.runtime_handle {
            let old = instances(&self.layout);
            let new = instances(&next);
            for &id in old.difference(&new) {
                handle.send(WidgetCommand::Unmount(id));
            }
            for card in &next.cards {
                for entry in &card.entries {
                    if !old.contains(&entry.instance_id) {
                        handle.send(WidgetCommand::Mount(WidgetMountSpec {
                            instance_id: entry.instance_id,
                            widget_id: entry.widget_id.clone(),
                            script_path: script_path_for(&self.scripts_dir, &entry.widget_id),
                            size: card.size,
                            settings: entry.settings.clone(),
                        }));
                    }
                }
            }
            for slot in &next.accessory_slots {
                if !old.contains(&slot.instance_id) {
                    handle.send(WidgetCommand::Mount(WidgetMountSpec {
                        instance_id: slot.instance_id,
                        widget_id: slot.widget_id.clone(),
                        script_path: script_path_for(&self.scripts_dir, &slot.widget_id),
                        size: slot.size,
                        settings: slot.settings.clone(),
                    }));
                }
            }
        }
        self.layout = next;
        self.rebuild_views_from_layout();
        self.sync_active_worker_instances(rt.is_notification_center_open());
        self.sync_runtime_summary(rt);
        self.sync_ui_and_surface();
        if rt.is_notification_center_open() {
            let next_nc = crate::popovers::build_notification_center_state(rt);
            rt.popover_handle.update(move |st, tx| {
                st.update_notification_center(next_nc);
                tx.wake_after(std::time::Duration::ZERO);
            });
        }
    }
}

fn instances(layout: &WidgetsLayoutFile) -> HashSet<u64> {
    layout
        .cards
        .iter()
        .flat_map(|c| c.entries.iter().map(|i| i.instance_id))
        .chain(layout.accessory_slots.iter().map(|s| s.instance_id))
        .collect()
}
