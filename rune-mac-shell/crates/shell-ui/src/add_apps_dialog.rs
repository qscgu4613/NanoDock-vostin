//! Standalone frosted-glass "Add Applications" drop-zone & multi-file picker dialog
//! opened from the Dock Launchpad icon's right-click menu (`apps:add`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use macos_kit::MacTheme;
use macos_kit::chrome::{MacTrafficLights, MacWindowChrome, WindowChromeConfig};
use macos_kit::icons::MacIcon;
use rune::{
    Color, Cx, El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, icon, row, spacer, text,
};

use crate::UiLocale;
use crate::colors::{
    accent_blue_for, destructive_red, fg_muted, fg_primary, fg_secondary, popover_card_border,
    popover_card_fill, popover_hover_fill, popover_separator,
};
use crate::settings_window::window_frame;

pub const SIZE: (f32, f32) = (480.0, 390.0);

pub type AddAppsBrowseCallback = Arc<dyn Fn() + Send + Sync>;
pub type AddAppsConfirmCallback = Arc<dyn Fn(Vec<PathBuf>) + Send + Sync>;

#[derive(Default)]
pub struct AddAppsDialogState {
    pub locale: UiLocale,
    pub dark: bool,
    pub reduced: bool,
    pub staged_paths: Vec<PathBuf>,
    pub skipped_count: usize,
    pub on_browse: Option<AddAppsBrowseCallback>,
    pub on_confirm: Option<AddAppsConfirmCallback>,
}

impl AddAppsDialogState {
    pub fn reset(&mut self, locale: UiLocale, dark: bool, reduced: bool) {
        self.locale = locale;
        self.dark = dark;
        self.reduced = reduced;
        self.staged_paths.clear();
        self.skipped_count = 0;
    }

    /// Filters and appends supported `.exe` / `.lnk` / `.url` / `.appref-ms` paths,
    /// deduplicating case-insensitively. Returns `(added, skipped)`.
    pub fn add_paths(&mut self, paths: impl IntoIterator<Item = PathBuf>) -> (usize, usize) {
        let mut seen: HashSet<String> = self
            .staged_paths
            .iter()
            .map(|p| normalize_path_key(p))
            .collect();
        let mut added = 0usize;
        let mut skipped = 0usize;
        for path in paths {
            if !is_supported_app_path(&path) {
                skipped += 1;
                continue;
            }
            let key = normalize_path_key(&path);
            if seen.insert(key) {
                self.staged_paths.push(path);
                added += 1;
            }
        }
        self.skipped_count = skipped;
        (added, skipped)
    }

    pub fn remove_at(&mut self, idx: usize) {
        if idx < self.staged_paths.len() {
            self.staged_paths.remove(idx);
        }
    }

    pub fn clear(&mut self) {
        self.staged_paths.clear();
        self.skipped_count = 0;
    }
}

pub fn is_supported_app_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|ext| {
            ext.eq_ignore_ascii_case("exe")
                || ext.eq_ignore_ascii_case("lnk")
                || ext.eq_ignore_ascii_case("url")
                || ext.eq_ignore_ascii_case("appref-ms")
        })
}

fn normalize_path_key(path: &Path) -> String {
    path.to_string_lossy().trim().to_ascii_lowercase()
}

struct CopyText {
    title: &'static str,
    drop_title: &'static str,
    drop_hint: &'static str,
    clear: &'static str,
    cancel: &'static str,
    add_prefix: &'static str,
    selected_fmt: &'static str,
    skipped_fmt: &'static str,
}

fn copy_for(locale: UiLocale) -> CopyText {
    match locale {
        UiLocale::ZhCn => CopyText {
            title: "添加应用",
            drop_title: "点击选择快捷方式或应用程序，或拖拽到此处",
            drop_hint: "支持 .lnk、.exe、.url、.appref-ms，添加后同步到开始菜单与启动台",
            clear: "清空",
            cancel: "取消",
            add_prefix: "添加到开始菜单和启动台",
            selected_fmt: "已添加 {n} 项",
            skipped_fmt: "已忽略 {n} 个不支持的文件",
        },
        UiLocale::ZhTw | UiLocale::ZhHk => CopyText {
            title: "新增應用程式",
            drop_title: "點擊選擇捷徑或應用程式，或拖曳至此處",
            drop_hint: "支援 .lnk、.exe、.url、.appref-ms，新增後同步至開始選單與啟動台",
            clear: "清空",
            cancel: "取消",
            add_prefix: "新增至開始選單和啟動台",
            selected_fmt: "已選取 {n} 項",
            skipped_fmt: "已忽略 {n} 個不支援的檔案",
        },
        UiLocale::EnUs => CopyText {
            title: "Add Applications",
            drop_title: "Click to choose shortcuts or apps, or drop files here",
            drop_hint: "Supports .lnk, .exe, .url, .appref-ms — synced to Start Menu & Launchpad",
            clear: "Clear",
            cancel: "Cancel",
            add_prefix: "Add to Start & Launchpad",
            selected_fmt: "{n} selected",
            skipped_fmt: "Skipped {n} unsupported file(s)",
        },
    }
}

struct DialogPalette {
    primary: Color,
    secondary: Color,
    muted: Color,
    accent: Color,
    well: Color,
    border: Color,
    hover: Color,
    sep: Color,
}

impl DialogPalette {
    fn for_theme(dark: bool) -> Self {
        Self {
            primary: fg_primary(dark),
            secondary: fg_secondary(dark),
            muted: fg_muted(dark),
            accent: accent_blue_for(dark),
            well: popover_card_fill(dark),
            border: popover_card_border(dark),
            hover: popover_hover_fill(dark),
            sep: popover_separator(dark),
        }
    }
}

fn build_drop_zone(s: &AddAppsDialogState, c: &CopyText, p: &DialogPalette) -> El {
    let drop_h = if s.staged_paths.is_empty() { 220.0 } else { 112.0 };
    col()
        .key("add-apps-drop-zone")
        .role("button")
        .label(c.drop_title)
        .w_full()
        .h(drop_h)
        .radius(14.0)
        .continuous_corners()
        .fill(p.well)
        .border(1.5, p.accent.alpha(if s.dark { 0.45 } else { 0.38 }))
        .hover(p.hover)
        .center()
        .gap(8.0)
        .px(18.0)
        .hit()
        .on_press(|st: &mut AddAppsDialogState| {
            if let Some(cb) = &st.on_browse {
                cb();
            }
        })
        .child(
            el().size(40.0, 40.0)
                .radius(20.0)
                .center()
                .fill(p.accent.alpha(0.16))
                .child(icon(&MacIcon::PLUS, 18.0).color(p.accent)),
        )
        .child(
            text(c.drop_title)
                .font(TextStyle::new(13.5, 600.0))
                .color(p.primary),
        )
        .child(
            text(c.drop_hint)
                .font(TextStyle::new(11.5, 450.0))
                .color(p.secondary),
        )
}

fn build_staged_list(s: &AddAppsDialogState, p: &DialogPalette) -> El {
    let mut list = col().key("add-apps-staged-list").w_full().gap(6.0);
    for (idx, path) in s.staged_paths.iter().enumerate() {
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .unwrap_or("App")
            .to_owned();
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("APP")
            .to_ascii_uppercase();
        let display_path = path.to_string_lossy().into_owned();
        let item_row = row()
            .key(format!("add-apps-item-{idx}"))
            .w_full()
            .h(40.0)
            .px(10.0)
            .gap(8.0)
            .center_y()
            .radius(9.0)
            .continuous_corners()
            .fill(p.well)
            .border(1.0, p.border)
            .child(
                el().h(20.0)
                    .px(6.0)
                    .radius(5.0)
                    .center()
                    .fill(p.accent.alpha(0.18))
                    .child(text(ext).font(TextStyle::new(10.0, 650.0)).color(p.accent)),
            )
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(1.0)
                    .child(
                        text(name)
                            .truncate()
                            .font(TextStyle::new(12.5, 580.0))
                            .color(p.primary),
                    )
                    .child(
                        text(display_path)
                            .truncate()
                            .font(TextStyle::new(10.5, 420.0))
                            .color(p.muted),
                    ),
            )
            .child(
                el().key(format!("add-apps-remove-{idx}"))
                    .role("button")
                    .label("×")
                    .size(22.0, 22.0)
                    .radius(11.0)
                    .center()
                    .hover(destructive_red().alpha(0.18))
                    .hit()
                    .on_press(move |st: &mut AddAppsDialogState| st.remove_at(idx))
                    .child(
                        text("×")
                            .font(TextStyle::new(14.0, 620.0))
                            .color(p.secondary),
                    ),
            );
        list = list.child(item_row);
    }
    el().w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(list)
}

fn build_footer(s: &AddAppsDialogState, c: &CopyText, p: &DialogPalette) -> El {
    let status_text = if s.skipped_count > 0 {
        c.skipped_fmt.replace("{n}", &s.skipped_count.to_string())
    } else if !s.staged_paths.is_empty() {
        c.selected_fmt.replace("{n}", &s.staged_paths.len().to_string())
    } else {
        String::new()
    };
    let confirm_label = if s.staged_paths.is_empty() {
        c.add_prefix.to_owned()
    } else {
        format!("{} ({})", c.add_prefix, s.staged_paths.len())
    };
    let can_confirm = !s.staged_paths.is_empty();
    let mut confirm_btn = row()
        .key("add-apps-confirm")
        .role("button")
        .label(confirm_label.clone())
        .h(30.0)
        .px(14.0)
        .radius(8.0)
        .continuous_corners()
        .center()
        .fill(if can_confirm {
            p.accent
        } else {
            p.accent.alpha(0.32)
        })
        .child(
            text(confirm_label)
                .font(TextStyle::new(12.5, 600.0))
                .color(if can_confirm {
                    Color::WHITE
                } else {
                    Color::WHITE.alpha(0.6)
                }),
        );
    if can_confirm {
        confirm_btn = confirm_btn.hit().on_press(|st: &mut AddAppsDialogState, tx: &mut Tx| {
            let paths = std::mem::take(&mut st.staged_paths);
            if let Some(cb) = st.on_confirm.clone() {
                cb(paths);
            }
            tx.close_window();
        });
    }
    let cancel_btn = row()
        .key("add-apps-cancel")
        .role("button")
        .label(c.cancel)
        .h(30.0)
        .px(12.0)
        .radius(8.0)
        .continuous_corners()
        .center()
        .fill(p.well)
        .border(1.0, p.border)
        .hover(p.hover)
        .hit()
        .on_press(|st: &mut AddAppsDialogState, tx: &mut Tx| {
            st.clear();
            tx.close_window();
        })
        .child(text(c.cancel).font(TextStyle::new(12.5, 520.0)).color(p.primary));

    let mut footer = row()
        .key("add-apps-footer")
        .w_full()
        .h(36.0)
        .gap(8.0)
        .center_y()
        .child(
            text(status_text)
                .font(TextStyle::new(11.5, 500.0))
                .color(if s.skipped_count > 0 {
                    destructive_red()
                } else {
                    p.secondary
                }),
        )
        .child(spacer());
    if !s.staged_paths.is_empty() {
        footer = footer.child(
            row()
                .key("add-apps-clear")
                .role("button")
                .label(c.clear)
                .h(30.0)
                .px(10.0)
                .radius(8.0)
                .center()
                .hover(p.hover)
                .hit()
                .on_press(|st: &mut AddAppsDialogState| st.clear())
                .child(text(c.clear).font(TextStyle::new(12.0, 520.0)).color(p.secondary)),
        );
    }
    footer.child(cancel_btn).child(confirm_btn)
}

pub fn view(s: &AddAppsDialogState, cx: &mut Cx<AddAppsDialogState>) -> El {
    let theme = MacTheme {
        dark: s.dark,
        dpi_scale: cx.env().scale,
        reduce_transparency: s.reduced,
        ..Default::default()
    };
    let c = copy_for(s.locale);
    let p = DialogPalette::for_theme(s.dark);

    let mut body = col()
        .key("add-apps-body")
        .w_full()
        .h_full()
        .pt(14.0)
        .px(18.0)
        .pb(14.0)
        .gap(12.0)
        .child(build_drop_zone(s, &c, &p));
    if !s.staged_paths.is_empty() {
        body = body.child(build_staged_list(s, &p));
    } else {
        body = body.child(spacer());
    }
    let content = body
        .child(el().w_full().h(1.0).fill(p.sep))
        .child(build_footer(s, &c, &p));

    let chrome = MacWindowChrome::new(WindowChromeConfig::UnifiedToolbar)
        .title(c.title)
        .key("add-apps-dialog")
        .size(SIZE.0, SIZE.1)
        .shadow_headroom(Some(0.0))
        .traffic_lights(
            MacTrafficLights::new()
                .zoom_enabled(false)
                .minimize_enabled(false)
                .on_close(|st: &mut AddAppsDialogState, tx: &mut Tx| {
                    st.clear();
                    tx.close_window();
                }),
        )
        .content(content)
        .build(&theme);

    window_frame(chrome, Vec::new(), &theme)
        .focusable(true)
        .no_focus_ring()
        .on_drop_files(|st: &mut AddAppsDialogState, paths, _| {
            st.add_paths(paths.iter().cloned());
        })
        .on_key_preview(|st: &mut AddAppsDialogState, ev: &KeyEvent, tx: &mut Tx| {
            if ev.key == Key::Escape {
                st.clear();
                tx.close_window();
                true
            } else {
                false
            }
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_and_deduplicates_dropped_application_paths() {
        let mut st = AddAppsDialogState::default();
        let (added, skipped) = st.add_paths([
            PathBuf::from(r"C:\Apps\Demo.exe"),
            PathBuf::from(r"C:\Desktop\Demo.LNK"),
            PathBuf::from(r"c:\apps\demo.exe"),
            PathBuf::from(r"C:\Temp\notes.txt"),
        ]);
        assert_eq!(added, 2);
        assert_eq!(skipped, 1);
        assert_eq!(st.staged_paths.len(), 2);
        st.remove_at(0);
        assert_eq!(st.staged_paths.len(), 1);
    }
}
