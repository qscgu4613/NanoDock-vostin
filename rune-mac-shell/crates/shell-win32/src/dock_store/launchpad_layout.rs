//! User ordering is independent of the catalog's sort order and the current display DPI.
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::atomic_write_json_file;
use crate::{Result, ShellWin32Error};

pub const FILE_NAME: &str = "launchpad_layout.json";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Item {
    App(String),
    Folder { name: String, apps: Vec<String> },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomLauncherApp {
    pub id: String,
    pub title: String,
    pub launch_path: PathBuf,
    #[serde(default)]
    pub icon_path: Option<PathBuf>,
    #[serde(default)]
    pub added_at_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LauncherSortMode {
    #[default]
    Manual,
    Name,
    DateAdded,
    RecentlyUsed,
}

#[derive(Serialize, Deserialize)]
struct Document {
    version: u32,
    pages: Vec<Vec<Item>>,
    #[serde(default)]
    system_grouped: bool,
    #[serde(default)]
    utilities_grouped: bool,
    #[serde(default)]
    scroll_mode: bool,
    #[serde(default)]
    sort_mode: LauncherSortMode,
    #[serde(default)]
    hidden_ids: Vec<String>,
    #[serde(default)]
    custom_apps: Vec<CustomLauncherApp>,
    #[serde(default)]
    custom_names: BTreeMap<String, String>,
    #[serde(default)]
    added_at_ms: BTreeMap<String, u64>,
    #[serde(default)]
    last_used_at_ms: BTreeMap<String, u64>,
}

/// A flat order makes moving between pages and changing the grid size lossless.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Layout {
    items: Vec<Item>,
    system_grouped: bool,
    utilities_grouped: bool,
    scroll_mode: bool,
    sort_mode: LauncherSortMode,
    hidden_ids: HashSet<String>,
    custom_apps: Vec<CustomLauncherApp>,
    custom_names: BTreeMap<String, String>,
    added_at_ms: BTreeMap<String, u64>,
    last_used_at_ms: BTreeMap<String, u64>,
}

impl Layout {
    pub fn load(path: &Path) -> Result<Self> {
        let json = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => {
                return Err(ShellWin32Error::InvalidState(format!(
                    "read {FILE_NAME}: {e}"
                )));
            }
        };
        let doc: Document = serde_json::from_slice(&json).map_err(layout_error)?;
        if doc.version != 1 && doc.version != 2 {
            return Err(ShellWin32Error::InvalidState(format!(
                "unsupported {FILE_NAME} version"
            )));
        }
        Ok(Self {
            items: doc.pages.into_iter().flatten().collect(),
            system_grouped: doc.system_grouped,
            utilities_grouped: doc.utilities_grouped,
            scroll_mode: doc.scroll_mode,
            sort_mode: doc.sort_mode,
            hidden_ids: doc.hidden_ids.into_iter().collect(),
            custom_apps: doc.custom_apps,
            custom_names: doc.custom_names,
            added_at_ms: doc.added_at_ms,
            last_used_at_ms: doc.last_used_at_ms,
        })
    }

    pub fn save(&self, path: &Path, per_page: usize) -> Result<()> {
        let mut hidden_ids: Vec<String> = self.hidden_ids.iter().cloned().collect();
        hidden_ids.sort();
        let doc = Document {
            version: 2,
            pages: self
                .items
                .chunks(per_page.max(1))
                .map(<[Item]>::to_vec)
                .collect(),
            system_grouped: self.system_grouped,
            utilities_grouped: self.utilities_grouped,
            scroll_mode: self.scroll_mode,
            sort_mode: self.sort_mode,
            hidden_ids,
            custom_apps: self.custom_apps.clone(),
            custom_names: self.custom_names.clone(),
            added_at_ms: self.added_at_ms.clone(),
            last_used_at_ms: self.last_used_at_ms.clone(),
        };
        let json = serde_json::to_string_pretty(&doc).map_err(layout_error)?;
        atomic_write_json_file(path, &json, FILE_NAME)
    }

    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn system_grouped(&self) -> bool {
        self.system_grouped
    }

    pub fn utilities_grouped(&self) -> bool {
        self.utilities_grouped
    }

    pub fn scroll_mode(&self) -> bool {
        self.scroll_mode
    }

    pub fn set_scroll_mode(&mut self, scroll: bool) {
        self.scroll_mode = scroll;
    }

    pub fn sort_mode(&self) -> LauncherSortMode {
        self.sort_mode
    }

    pub fn set_sort_mode(&mut self, mode: LauncherSortMode) {
        self.sort_mode = mode;
    }

    pub fn hidden_ids(&self) -> &HashSet<String> {
        &self.hidden_ids
    }

    pub fn custom_apps(&self) -> &[CustomLauncherApp] {
        &self.custom_apps
    }

    pub fn custom_name(&self, id: &str) -> Option<&str> {
        self.custom_names.get(id).map(String::as_str)
    }

    pub fn added_at_ms(&self, id: &str) -> u64 {
        self.added_at_ms.get(id).copied().unwrap_or(0)
    }

    pub fn last_used_at_ms(&self, id: &str) -> u64 {
        self.last_used_at_ms.get(id).copied().unwrap_or(0)
    }

    pub fn record_last_used(&mut self, id: &str, now_ms: u64) {
        if !id.trim().is_empty() && now_ms > 0 {
            self.last_used_at_ms.insert(id.to_owned(), now_ms);
        }
    }

    pub fn ensure_added_timestamp(&mut self, id: &str, fallback_ms: u64) {
        if !id.trim().is_empty() && fallback_ms > 0 {
            self.added_at_ms.entry(id.to_owned()).or_insert(fallback_ms);
        }
    }

    /// Adds a user-chosen custom application (`.exe`, `.lnk`, `.url`, `.appref-ms`).
    /// Deduplicates by normalized `launch_path` or `id` and unhides if previously removed.
    pub fn add_custom_app(&mut self, app: CustomLauncherApp) -> bool {
        if app.id.trim().is_empty() {
            return false;
        }
        let norm_new = app
            .launch_path
            .to_string_lossy()
            .trim()
            .to_ascii_lowercase();
        self.hidden_ids.remove(&app.id);
        let existing_id = self
            .custom_apps
            .iter()
            .find(|c| {
                c.id == app.id
                    || c.launch_path
                        .to_string_lossy()
                        .trim()
                        .to_ascii_lowercase()
                        == norm_new
            })
            .map(|c| c.id.clone());
        let id = if let Some(id) = existing_id {
            self.hidden_ids.remove(&id);
            id
        } else {
            let id = app.id.clone();
            if app.added_at_ms > 0 {
                self.added_at_ms.insert(id.clone(), app.added_at_ms);
            }
            self.custom_apps.push(app);
            id
        };
        let already_in_items = self.items.iter().any(|item| match item {
            Item::App(existing) => existing == &id,
            Item::Folder { apps, .. } => apps.iter().any(|existing| existing == &id),
        });
        if !already_in_items {
            self.items.push(Item::App(id));
        }
        true
    }

    /// Only reconcile against a complete scan. Preserve the relative order of surviving apps
    /// and append installations once, in catalog order, skipping user-removed `hidden_ids`.
    pub fn reconcile<'a>(&mut self, ids: impl IntoIterator<Item = &'a str>) {
        let ids: Vec<_> = ids
            .into_iter()
            .filter(|id| !id.trim().is_empty() && !self.hidden_ids.contains(*id))
            .collect();
        let mut pending: HashSet<_> = ids.iter().copied().collect();
        self.items.retain_mut(|item| match item {
            Item::App(id) => pending.remove(id.as_str()),
            Item::Folder { apps, .. } => {
                apps.retain(|id| pending.remove(id.as_str()));
                if apps.is_empty() {
                    return false;
                }
                if apps.len() == 1 {
                    *item = Item::App(apps.remove(0));
                }
                true
            }
        });
        self.items.extend(
            ids.into_iter()
                .filter(|id| pending.remove(id))
                .map(|id| Item::App(id.into())),
        );
    }

    /// Groups scattered top-level System Settings apps into a single folder so they do not
    /// clutter the Launchpad grid. Returns `true` if items or `system_grouped` changed.
    pub fn group_system_apps(&mut self, system_ids: &HashSet<&str>, folder_name: &str) -> bool {
        if system_ids.is_empty() {
            return false;
        }
        let existing_folder_idx = self.items.iter().position(|item| match item {
            Item::Folder { name, apps } => {
                name == folder_name
                    || name == "系统设置"
                    || name == "系統設定"
                    || name == "System Settings"
                    || (!apps.is_empty() && apps.iter().all(|id| system_ids.contains(id.as_str())))
            }
            Item::App(_) => false,
        });
        let top_level_sys: Vec<String> = self
            .items
            .iter()
            .filter_map(|item| match item {
                Item::App(id) if system_ids.contains(id.as_str()) => Some(id.clone()),
                _ => None,
            })
            .collect();
        let first_pos = self.items.iter().position(|item| match item {
            Item::App(id) => system_ids.contains(id.as_str()),
            _ => false,
        });
        if top_level_sys.is_empty() {
            let changed = !self.system_grouped;
            self.system_grouped = true;
            return changed;
        }
        if let Some(folder_idx) = existing_folder_idx {
            let mut moved = Vec::new();
            let mut adjusted_idx = folder_idx;
            let mut idx = 0;
            self.items.retain(|item| {
                let keep = !matches!(item, Item::App(id) if system_ids.contains(id.as_str()));
                if !keep {
                    if let Item::App(id) = item {
                        moved.push(id.clone());
                    }
                    if idx < adjusted_idx {
                        adjusted_idx -= 1;
                    }
                }
                idx += 1;
                keep
            });
            if let Some(Item::Folder { apps, .. }) = self.items.get_mut(adjusted_idx) {
                for id in moved {
                    if !apps.contains(&id) {
                        apps.push(id);
                    }
                }
            }
            self.system_grouped = true;
            return true;
        }
        if top_level_sys.len() < 2 {
            let changed = !self.system_grouped;
            self.system_grouped = true;
            return changed;
        }
        let insert_at = first_pos.unwrap_or(self.items.len());
        self.items
            .retain(|item| !matches!(item, Item::App(id) if system_ids.contains(id.as_str())));
        let pos = insert_at.min(self.items.len());
        self.items.insert(
            pos,
            Item::Folder {
                name: folder_name.to_owned(),
                apps: top_level_sys,
            },
        );
        self.system_grouped = true;
        true
    }

    /// Groups newly discovered top-level Windows System Tools (IDs in `newly_added_util_ids`)
    /// into the existing Utilities/System Tools folder (or creates one if `>= 2` newly added
    /// system tools appeared while no such folder exists yet), leaving any tools the user
    /// previously dragged out untouched.
    pub fn group_newly_added_utilities(
        &mut self,
        newly_added_util_ids: &HashSet<&str>,
        all_util_ids: &HashSet<&str>,
        folder_name: &str,
    ) -> bool {
        if newly_added_util_ids.is_empty() {
            return false;
        }
        let existing_folder_idx = self.items.iter().position(|item| match item {
            Item::Folder { name, apps } => {
                matches!(
                    name.as_str(),
                    "系统工具"
                        | "系統工具"
                        | "System Tools"
                        | "实用程序与工具"
                        | "實用程式與工具"
                        | "Utilities & Tools"
                        | "系统设置"
                        | "系統設定"
                        | "System Settings"
                ) || name == folder_name
                    || (!apps.is_empty()
                        && apps.iter().all(|id| all_util_ids.contains(id.as_str())))
            }
            Item::App(_) => false,
        });
        let top_level_new: Vec<String> = self
            .items
            .iter()
            .filter_map(|item| match item {
                Item::App(id) if newly_added_util_ids.contains(id.as_str()) => Some(id.clone()),
                _ => None,
            })
            .collect();
        if top_level_new.is_empty() {
            return false;
        }
        if let Some(folder_idx) = existing_folder_idx {
            let mut moved = Vec::new();
            let mut adjusted_idx = folder_idx;
            let mut idx = 0;
            self.items.retain(|item| {
                let keep =
                    !matches!(item, Item::App(id) if newly_added_util_ids.contains(id.as_str()));
                if !keep {
                    if let Item::App(id) = item {
                        moved.push(id.clone());
                    }
                    if idx < adjusted_idx {
                        adjusted_idx -= 1;
                    }
                }
                idx += 1;
                keep
            });
            if let Some(Item::Folder { apps, .. }) = self.items.get_mut(adjusted_idx) {
                for id in moved {
                    if !apps.contains(&id) {
                        apps.push(id);
                    }
                }
            }
            self.system_grouped = true;
            self.utilities_grouped = true;
            return true;
        }
        if top_level_new.len() < 2 {
            return false;
        }
        self.items
            .retain(|item| !matches!(item, Item::App(id) if newly_added_util_ids.contains(id.as_str())));
        self.items.push(Item::Folder {
            name: folder_name.to_owned(),
            apps: top_level_new,
        });
        self.system_grouped = true;
        self.utilities_grouped = true;
        true
    }

    /// Groups scattered top-level Windows Utilities & Tools (and legacy System Settings apps)
    /// into a single folder (`系统工具` / `System Tools`). Smoothly migrates any
    /// pre-existing auto-created `"系统设置"` / `"System Settings"` folder into the unified group.
    pub fn group_utilities_and_tools(
        &mut self,
        utility_ids: &HashSet<&str>,
        folder_name: &str,
    ) -> bool {
        if utility_ids.is_empty() {
            return false;
        }
        let existing_folder_idx = self.items.iter().position(|item| match item {
            Item::Folder { name, apps } => {
                name == folder_name
                    || name == "系统工具"
                    || name == "系統工具"
                    || name == "System Tools"
                    || name == "实用程序与工具"
                    || name == "實用程式與工具"
                    || name == "Utilities & Tools"
                    || name == "系统设置"
                    || name == "系統設定"
                    || name == "System Settings"
                    || (!apps.is_empty()
                        && apps.iter().all(|id| utility_ids.contains(id.as_str())))
            }
            Item::App(_) => false,
        });
        let top_level_util: Vec<String> = self
            .items
            .iter()
            .filter_map(|item| match item {
                Item::App(id) if utility_ids.contains(id.as_str()) => Some(id.clone()),
                _ => None,
            })
            .collect();
        if let Some(folder_idx) = existing_folder_idx {
            let mut moved = Vec::new();
            let mut adjusted_idx = folder_idx;
            let mut idx = 0;
            self.items.retain(|item| {
                let keep = !matches!(item, Item::App(id) if utility_ids.contains(id.as_str()));
                if !keep {
                    if let Item::App(id) = item {
                        moved.push(id.clone());
                    }
                    if idx < adjusted_idx {
                        adjusted_idx -= 1;
                    }
                }
                idx += 1;
                keep
            });
            let mut changed = !self.utilities_grouped || !self.system_grouped;
            if let Some(Item::Folder { name, apps }) = self.items.get_mut(adjusted_idx) {
                if matches!(name.as_str(), "系统设置" | "系統設定" | "System Settings")
                    && name != folder_name
                {
                    *name = folder_name.to_owned();
                    changed = true;
                }
                for id in moved {
                    if !apps.contains(&id) {
                        apps.push(id);
                        changed = true;
                    }
                }
            }
            self.system_grouped = true;
            self.utilities_grouped = true;
            return changed;
        }
        if top_level_util.len() < 2 {
            let changed = !self.utilities_grouped || !self.system_grouped;
            self.system_grouped = true;
            self.utilities_grouped = true;
            return changed;
        }
        self.items
            .retain(|item| !matches!(item, Item::App(id) if utility_ids.contains(id.as_str())));
        self.items.push(Item::Folder {
            name: folder_name.to_owned(),
            apps: top_level_util,
        });
        self.system_grouped = true;
        self.utilities_grouped = true;
        true
    }

    /// `to` is the final absolute slot, including the target page offset.
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        if from >= self.items.len() {
            return false;
        }
        let to = to.min(self.items.len() - 1);
        if from == to {
            return false;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        self.sort_mode = LauncherSortMode::Manual;
        true
    }

    pub fn move_in_folder(&mut self, folder: usize, from: usize, to: usize) -> bool {
        let Some(Item::Folder { apps, .. }) = self.items.get_mut(folder) else {
            return false;
        };
        if from >= apps.len() {
            return false;
        }
        let to = to.min(apps.len() - 1);
        if from == to {
            return false;
        }
        let app = apps.remove(from);
        apps.insert(to, app);
        self.sort_mode = LauncherSortMode::Manual;
        true
    }

    pub fn merge(&mut self, from: usize, onto: usize, default_name: &str) -> bool {
        if from == onto || onto >= self.items.len() {
            return false;
        }
        let Some(Item::App(id)) = self.items.get(from) else {
            return false;
        };
        let id = id.clone();
        match &mut self.items[onto] {
            Item::App(other) => {
                self.items[onto] = Item::Folder {
                    name: default_name.to_owned(),
                    apps: vec![other.clone(), id],
                }
            }
            Item::Folder { apps, .. } => apps.push(id),
        }
        self.items.remove(from);
        self.sort_mode = LauncherSortMode::Manual;
        true
    }

    pub fn rename(&mut self, folder: usize, input: &str) -> bool {
        let Some(Item::Folder { name, .. }) = self.items.get_mut(folder) else {
            return false;
        };
        let trimmed = input.trim();
        if trimmed.is_empty() || trimmed == name || trimmed.chars().any(char::is_control) {
            return false;
        }
        *name = trimmed.to_owned();
        true
    }

    pub fn rename_app(&mut self, id: &str, input: &str) -> bool {
        let trimmed = input.trim();
        if id.trim().is_empty() || trimmed.is_empty() || trimmed.chars().any(char::is_control) {
            return false;
        }
        if let Some(custom) = self.custom_apps.iter_mut().find(|c| c.id == id) {
            custom.title = trimmed.to_owned();
        }
        self.custom_names.insert(id.to_owned(), trimmed.to_owned());
        true
    }

    /// Removes a single app from Launchpad (top-level or inside a folder).
    /// Folders cannot be directly deleted; dissolving a 1-member folder leaves the survivor.
    pub fn remove_app(&mut self, id: &str) -> bool {
        if id.trim().is_empty() {
            return false;
        }
        let mut removed = false;
        self.items.retain_mut(|item| match item {
            Item::App(app_id) => {
                if app_id == id {
                    removed = true;
                    false
                } else {
                    true
                }
            }
            Item::Folder { apps, .. } => {
                let before = apps.len();
                apps.retain(|app_id| app_id != id);
                if apps.len() != before {
                    removed = true;
                }
                if apps.is_empty() {
                    return false;
                }
                if apps.len() == 1 {
                    *item = Item::App(apps.remove(0));
                }
                true
            }
        });
        let before_custom = self.custom_apps.len();
        self.custom_apps.retain(|c| c.id != id);
        if self.custom_apps.len() != before_custom {
            removed = true;
        } else {
            self.hidden_ids.insert(id.to_owned());
        }
        self.custom_names.remove(id);
        removed
    }

    pub fn extract(&mut self, folder: usize, member: usize, to: usize) -> bool {
        let Some(Item::Folder { apps, .. }) = self.items.get_mut(folder) else {
            return false;
        };
        if member >= apps.len() {
            return false;
        }
        let id = apps.remove(member);
        match apps.len() {
            0 => {
                self.items.remove(folder);
            }
            1 => self.items[folder] = Item::App(apps.remove(0)),
            _ => {}
        }
        self.items.insert(to.min(self.items.len()), Item::App(id));
        self.sort_mode = LauncherSortMode::Manual;
        true
    }

    pub fn auto_organize(
        &mut self,
        titles: &HashMap<String, String>,
        system_ids: &HashSet<&str>,
        system_folder_name: &str,
    ) {
        self.group_utilities_and_tools(system_ids, system_folder_name);
        self.sort_items(LauncherSortMode::Name, titles);
        self.sort_mode = LauncherSortMode::Manual;
    }

    pub fn sort_items(&mut self, mode: LauncherSortMode, titles: &HashMap<String, String>) {
        self.sort_mode = mode;
        if mode == LauncherSortMode::Manual {
            return;
        }
        let display_name = |id: &str| -> String {
            self.custom_names
                .get(id)
                .or_else(|| titles.get(id))
                .map(|s| s.to_lowercase())
                .unwrap_or_else(|| id.to_lowercase())
        };
        let added_map = &self.added_at_ms;
        let used_map = &self.last_used_at_ms;
        for item in &mut self.items {
            if let Item::Folder { apps, .. } = item {
                apps.sort_by(|a, b| compare_ids(mode, a, b, &display_name, added_map, used_map));
            }
        }
        let item_key = |item: &Item| -> (u64, String) {
            match item {
                Item::App(id) => {
                    let ts = match mode {
                        LauncherSortMode::DateAdded => added_map.get(id).copied().unwrap_or(0),
                        LauncherSortMode::RecentlyUsed => used_map.get(id).copied().unwrap_or(0),
                        LauncherSortMode::Name | LauncherSortMode::Manual => 0,
                    };
                    (ts, display_name(id))
                }
                Item::Folder { name, apps } => {
                    let ts = match mode {
                        LauncherSortMode::DateAdded => apps
                            .iter()
                            .filter_map(|id| added_map.get(id).copied())
                            .max()
                            .unwrap_or(0),
                        LauncherSortMode::RecentlyUsed => apps
                            .iter()
                            .filter_map(|id| used_map.get(id).copied())
                            .max()
                            .unwrap_or(0),
                        LauncherSortMode::Name | LauncherSortMode::Manual => 0,
                    };
                    (ts, name.to_lowercase())
                }
            }
        };
        self.items.sort_by(|a, b| {
            let (ta, na) = item_key(a);
            let (tb, nb) = item_key(b);
            tb.cmp(&ta).then_with(|| na.cmp(&nb))
        });
    }
}

fn compare_ids(
    mode: LauncherSortMode,
    a: &str,
    b: &str,
    name_of: &impl Fn(&str) -> String,
    added_map: &BTreeMap<String, u64>,
    used_map: &BTreeMap<String, u64>,
) -> std::cmp::Ordering {
    match mode {
        LauncherSortMode::Name | LauncherSortMode::Manual => name_of(a).cmp(&name_of(b)),
        LauncherSortMode::DateAdded => added_map
            .get(b)
            .copied()
            .unwrap_or(0)
            .cmp(&added_map.get(a).copied().unwrap_or(0))
            .then_with(|| name_of(a).cmp(&name_of(b))),
        LauncherSortMode::RecentlyUsed => used_map
            .get(b)
            .copied()
            .unwrap_or(0)
            .cmp(&used_map.get(a).copied().unwrap_or(0))
            .then_with(|| name_of(a).cmp(&name_of(b))),
    }
}

fn layout_error(error: serde_json::Error) -> ShellWin32Error {
    ShellWin32Error::InvalidState(format!("{FILE_NAME}: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_and_cross_page_moves_survive_reopening_and_grid_changes() {
        let path = std::env::temp_dir().join(format!("launchpad-{}.json", std::process::id()));
        let mut layout = Layout::default();
        layout.reconcile(["a", "b", "c", "d", "e"]);
        assert!(layout.move_item(0, 4));
        assert!(layout.merge(4, 0, "Folder"));
        assert!(layout.merge(3, 0, "Folder"));
        assert!(layout.rename(0, "  创作  "));
        assert!(!layout.rename(0, "  "));
        layout.save(&path, 2).unwrap();
        let document: Document = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(document.pages.len(), 2);
        let mut loaded = Layout::load(&path).unwrap();
        assert_eq!(layout, loaded);
        loaded.save(&path, 7).unwrap();
        assert_eq!(Layout::load(&path).unwrap(), layout);
        std::fs::remove_file(path).unwrap();
        assert!(loaded.extract(0, 1, 3));
        assert_eq!(
            loaded.items()[0],
            Item::Folder {
                name: "创作".into(),
                apps: vec!["b".into(), "e".into()]
            }
        );
        assert!(loaded.extract(0, 1, 1));
        assert_eq!(loaded.items()[0], Item::App("b".into()));
        assert_eq!(loaded.items()[1], Item::App("e".into()));
    }

    #[test]
    fn reconcile_stably_deduplicates_dissolves_and_appends() {
        let mut layout = Layout::default();
        layout.reconcile(["a", "b", "c", "c", " "]);
        assert!(layout.merge(0, 1, "Tools"));
        assert!(!layout.merge(0, 1, "Nested"));
        assert!(!layout.extract(0, usize::MAX, 0));
        assert!(!layout.move_item(99, 0));
        layout.reconcile(["d", "c", "a", "d"]);
        assert_eq!(
            layout.items(),
            ["a", "c", "d"].map(|id| Item::App(id.into()))
        );
        layout.reconcile([]);
        assert!(layout.items().is_empty());
    }

    #[test]
    fn system_grouping_remove_rename_custom_and_sorting_work() {
        let mut layout = Layout::default();
        layout.reconcile(["app:z", "sys:1", "app:a", "sys:2"]);
        let sys: HashSet<&str> = ["sys:1", "sys:2"].into_iter().collect();
        assert!(layout.group_system_apps(&sys, "系统设置"));
        assert!(layout.system_grouped());
        assert_eq!(
            layout.items()[1],
            Item::Folder {
                name: "系统设置".into(),
                apps: vec!["sys:1".into(), "sys:2".into()]
            }
        );
        assert!(layout.rename_app("app:z", "Beta"));
        assert_eq!(layout.custom_name("app:z"), Some("Beta"));
        assert!(layout.remove_app("sys:1"));
        assert_eq!(layout.items()[1], Item::App("sys:2".into()));
        assert!(layout.hidden_ids().contains("sys:1"));
        layout.reconcile(["app:z", "sys:1", "app:a", "sys:2"]);
        assert!(!layout.items().iter().any(|i| matches!(i, Item::App(id) if id == "sys:1")));
        assert!(layout.add_custom_app(CustomLauncherApp {
            id: "custom:1".into(),
            title: "MyTool".into(),
            launch_path: PathBuf::from(r"C:\Tools\mytool.exe"),
            icon_path: None,
            added_at_ms: 900,
        }));
        layout.record_last_used("app:a", 5000);
        let titles: HashMap<String, String> = [
            ("app:a".into(), "Alpha".into()),
            ("app:z".into(), "Zebra".into()),
            ("sys:2".into(), "Settings".into()),
            ("custom:1".into(), "MyTool".into()),
        ]
        .into_iter()
        .collect();
        layout.sort_items(LauncherSortMode::RecentlyUsed, &titles);
        assert_eq!(layout.items()[0], Item::App("app:a".into()));
        layout.sort_items(LauncherSortMode::DateAdded, &titles);
        assert_eq!(layout.items()[0], Item::App("custom:1".into()));
        layout.sort_items(LauncherSortMode::Name, &titles);
        assert_eq!(layout.items()[0], Item::App("app:a".into()));
        assert_eq!(layout.items()[1], Item::App("app:z".into()));
    }
}
