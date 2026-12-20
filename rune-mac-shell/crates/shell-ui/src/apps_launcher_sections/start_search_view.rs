//! Native-Windows-grade local unified search view inside the Nano Start Menu:
//! top scope tabs (`All` / `Apps` / `Files` / `Settings` / `Commands`), scrollable ranked results
//! list on the left, and a frosted preview + quick-actions card on the right (strictly local,
//! never redirecting unmatched queries to web search).

use rune::Icon;
use macos_kit::icons::MacIcon;
use macos_optical::{MacosOpticalElExt, SquircleIconSpec};
use rune::{
    Align, Anim, Color, El, ScrollFade, ScrollSpec, SurfaceFit, TextStyle, Tx, col, el, icon, row,
    spacer, text,
};

use crate::colors::{
    accent_blue, accent_blue_for, fallback_monogram, fallback_tile_gradient,
    start_search_calc_badge_bg, start_search_calc_glyph_fg, start_search_command_badge_bg,
    start_search_folder_badge_bg,
};
use crate::i18n::UiLocale;
use crate::tokens::APPS_LAUNCHER_INNER_RADIUS_DIP;

use super::model::{StartSearchAction, StartSearchItem, StartSearchResultKind, StartSearchScope};
use super::palette;
use super::sections::LauncherThemeCtx;
use super::state::AppsLauncherState;

const START_SEARCH_SCROLL_KEY: &str = "start-menu-search-scroll";

static OPEN_EXTERNAL_ICON: Icon = Icon {
    name: "start-detail-open",
    view: 16.0,
    body: r#"<path d="M9.5 2.5h4v4M13.5 2.5L7.5 8.5M12.5 9.2v3.3a1 1 0 0 1-1 1h-8a1 1 0 0 1-1-1v-8a1 1 0 0 1 1-1h3.3" fill="none" stroke="currentColor" stroke-width="1.35" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

static PIN_ACTION_ICON: Icon = Icon {
    name: "start-detail-pin",
    view: 16.0,
    body: r#"<path d="M9.8 2.2l4 4-1.4 1.4-1.1-.4-2.5 2.5.4 1.8-1.2 1.2-2.6-2.6L2.5 13l2.9-2.9L2.8 7.5 4 6.3l1.8.4 2.5-2.5-.4-1.1 1.9-.9z" fill="none" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" stroke-linejoin="round"/>"#,
};

impl AppsLauncherState {
    /// Returns `true` when the Nano Start Menu (floating mode) is displaying unified local search
    /// results instead of the app browsing grid/groups/list.
    #[inline]
    pub fn is_start_search_active(&self) -> bool {
        self.classic.is_none()
            && !self.query.text.trim().is_empty()
            && (!self.start_search_results.is_empty() || self.callbacks.on_start_search_sync.is_some())
    }

    /// Indices into [`Self::start_search_results`] matching the active [`Self::start_search_scope`].
    pub fn filtered_start_search_indices(&self) -> Vec<usize> {
        self.start_search_results
            .iter()
            .enumerate()
            .filter(|(_, item)| self.start_search_scope.matches_kind(item.kind))
            .map(|(i, _)| i)
            .collect()
    }

    /// Cycles [`Self::start_search_scope`] forward (triggered via `Tab` while searching).
    pub fn cycle_start_search_scope(&mut self) {
        let cur = StartSearchScope::ALL
            .iter()
            .position(|&sc| sc == self.start_search_scope)
            .unwrap_or(0);
        self.start_search_scope = StartSearchScope::ALL[(cur + 1) % StartSearchScope::ALL.len()];
        self.start_search_selected = 0;
    }
}

fn kind_icon_glyph(kind: StartSearchResultKind) -> &'static Icon {
    match kind {
        StartSearchResultKind::App => &MacIcon::APP_GRID,
        StartSearchResultKind::OpenWindow => &MacIcon::DESKTOP,
        StartSearchResultKind::Setting => &MacIcon::GEAR,
        StartSearchResultKind::File => &MacIcon::DOC,
        StartSearchResultKind::Folder => &MacIcon::FOLDER,
        StartSearchResultKind::Command => &MacIcon::TERMINAL,
        StartSearchResultKind::Calculator => &MacIcon::SPARKLES,
    }
}

fn render_search_item_icon(
    item: &StartSearchItem,
    size_dip: f32,
    key_prefix: &str,
    ctx: &LauncherThemeCtx,
) -> El {
    if item.has_icon {
        let icon_el = el()
            .key(format!("{key_prefix}-img-{}", item.id))
            .size(size_dip, size_dip);
        return if item.gpu_icon.generation() > 0 {
            icon_el.squircle_icon(
                SquircleIconSpec::new(item.gpu_icon.clone()).with_squircle_mask(ctx.icon_tiles),
            )
        } else {
            icon_el
                .pixels_fit(&item.icon, SurfaceFit::Fit)
                .surface_anchor(Align::Center, Align::Center)
        };
    }

    if item.kind == StartSearchResultKind::App {
        let (top, bottom) = fallback_tile_gradient(&item.id);
        let letter = fallback_monogram(&item.title, &item.id);
        return el()
            .size(size_dip, size_dip)
            .center()
            .radius((size_dip * 0.24).clamp(6.0, 12.0))
            .continuous_corners()
            .gradient(top, bottom)
            .child(
                text(letter)
                    .font(TextStyle::new((size_dip * 0.46).clamp(11.0, 22.0), 680.0))
                    .color(Color::WHITE.alpha(0.95)),
            );
    }

    let badge_bg = match item.kind {
        StartSearchResultKind::Setting => accent_blue().alpha(0.18),
        StartSearchResultKind::Calculator => start_search_calc_badge_bg(),
        StartSearchResultKind::Folder => start_search_folder_badge_bg(),
        StartSearchResultKind::Command => start_search_command_badge_bg(),
        _ => ctx.card_well,
    };
    let glyph_color = match item.kind {
        StartSearchResultKind::Setting | StartSearchResultKind::Folder => accent_blue_for(ctx.dark),
        StartSearchResultKind::Calculator => start_search_calc_glyph_fg(ctx.dark),
        _ => ctx.primary,
    };
    el().size(size_dip, size_dip)
        .center()
        .radius((size_dip * 0.24).clamp(6.0, 12.0))
        .continuous_corners()
        .fill(badge_bg)
        .border(1.0, ctx.card_border)
        .child(icon(kind_icon_glyph(item.kind), (size_dip * 0.52).clamp(13.0, 24.0)).color(glyph_color))
}

fn build_scope_tabs_row(s: &AppsLauncherState, ctx: &LauncherThemeCtx) -> El {
    let mut tabs = row()
        .key("start-search-scope-tabs")
        .w_full()
        .h(28.0)
        .gap(6.0)
        .center_y()
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT);

    for scope in StartSearchScope::ALL {
        let count = s
            .start_search_results
            .iter()
            .filter(|it| scope.matches_kind(it.kind))
            .count();
        let active = s.start_search_scope == scope;
        let label = if count > 0 && scope != StartSearchScope::All {
            format!("{} ({count})", scope.label(s.locale))
        } else {
            scope.label(s.locale).to_owned()
        };
        let chip = row()
            .key(format!("start-search-scope-{}", scope.key_suffix()))
            .role("tab")
            .label(label.clone())
            .h(25.0)
            .px(10.0)
            .center()
            .radius(12.5)
            .fill(if active {
                accent_blue().alpha(0.92)
            } else {
                palette::chip_inactive_bg(ctx.dark)
            })
            .border(
                1.0,
                if active {
                    Color::WHITE.alpha(0.22)
                } else {
                    ctx.card_border
                },
            )
            .hover(if active {
                Color::TRANSPARENT
            } else {
                ctx.hover_bg
            })
            .hit()
            .on_press(move |state: &mut AppsLauncherState, tx: &mut Tx| {
                state.start_search_scope = scope;
                state.start_search_selected = 0;
                tx.scroll_to_instant(START_SEARCH_SCROLL_KEY, 0.0, 0.0);
            })
            .child(
                text(label)
                    .font(TextStyle::new(11.5, if active { 640.0 } else { 520.0 }))
                    .color(if active { Color::WHITE } else { ctx.secondary }),
            );
        tabs = tabs.child(chip);
    }
    tabs
}

fn build_action_row(
    key: &str,
    label: &str,
    glyph: &'static Icon,
    item_id: String,
    action: StartSearchAction,
    ctx: &LauncherThemeCtx,
) -> El {
    row()
        .key(key)
        .role("button")
        .label(label)
        .w_full()
        .h(34.0)
        .px(10.0)
        .gap(12.0)
        .center_y()
        .radius(8.0)
        .continuous_corners()
        .fill(Color::TRANSPARENT)
        .hover(ctx.hover_bg)
        .hit()
        .on_press(move |state: &mut AppsLauncherState| {
            if let Some(cb) = &state.callbacks.on_start_search_action {
                cb(&item_id, action);
            }
        })
        .child(icon(glyph, 15.5).color(ctx.secondary))
        .child(
            text(label)
                .truncate()
                .max_w(180.0)
                .font(TextStyle::new(13.0, 480.0))
                .color(ctx.primary),
        )
}

struct DetailActionLabels {
    primary: &'static str,
    admin: &'static str,
    location: &'static str,
    start_pin: &'static str,
    dock_pin: &'static str,
    copy: &'static str,
    properties: &'static str,
    uninstall: &'static str,
}

fn detail_action_labels(item: &StartSearchItem, locale: UiLocale) -> DetailActionLabels {
    let primary = match (item.kind, locale) {
        (StartSearchResultKind::Calculator, UiLocale::EnUs) => "Copy Result",
        (StartSearchResultKind::Calculator, _) => "复制结果",
        (StartSearchResultKind::OpenWindow, UiLocale::EnUs) => "Switch to Window",
        (StartSearchResultKind::OpenWindow, _) => "切换到窗口",
        (StartSearchResultKind::Command, UiLocale::EnUs) => "Run Command",
        (StartSearchResultKind::Command, _) => "运行",
        (_, UiLocale::EnUs) => "Open",
        (_, UiLocale::ZhTw | UiLocale::ZhHk) => "開啟",
        (_, UiLocale::ZhCn) => "打开",
    };
    let admin = match locale {
        UiLocale::ZhCn => "以管理员身份运行",
        UiLocale::ZhTw | UiLocale::ZhHk => "以系統管理員身分執行",
        UiLocale::EnUs => "Run as administrator",
    };
    let location = match locale {
        UiLocale::ZhCn => "打开文件位置",
        UiLocale::ZhTw | UiLocale::ZhHk => "開啟檔案位置",
        UiLocale::EnUs => "Open file location",
    };
    let start_pin = match (item.is_start_pinned, locale) {
        (true, UiLocale::ZhCn) => "从“开始”屏幕取消固定",
        (true, UiLocale::ZhTw | UiLocale::ZhHk) => "從「開始」取消釘選",
        (true, UiLocale::EnUs) => "Unpin from Start",
        (false, UiLocale::ZhCn) => "固定到“开始”屏幕",
        (false, UiLocale::ZhTw | UiLocale::ZhHk) => "釘選到「開始」",
        (false, UiLocale::EnUs) => "Pin to Start",
    };
    let dock_pin = match (item.is_pinned, locale) {
        (true, UiLocale::ZhCn) => "从程序坞取消固定",
        (true, UiLocale::ZhTw | UiLocale::ZhHk) => "從 Dock 取消釘選",
        (true, UiLocale::EnUs) => "Unpin from Dock",
        (false, UiLocale::ZhCn) => "固定到程序坞",
        (false, UiLocale::ZhTw | UiLocale::ZhHk) => "釘選到 Dock",
        (false, UiLocale::EnUs) => "Pin to Dock",
    };
    let copy = match (item.kind, locale) {
        (StartSearchResultKind::Setting, UiLocale::EnUs) => "Copy setting URI",
        (StartSearchResultKind::Setting, _) => "复制设置链接",
        (_, UiLocale::ZhCn) => "复制完整路径",
        (_, UiLocale::ZhTw | UiLocale::ZhHk) => "複製完整路徑",
        (_, UiLocale::EnUs) => "Copy full path",
    };
    let properties = match locale {
        UiLocale::ZhCn => "属性",
        UiLocale::ZhTw | UiLocale::ZhHk => "內容",
        UiLocale::EnUs => "Properties",
    };
    let uninstall = match locale {
        UiLocale::ZhCn => "卸载",
        UiLocale::ZhTw | UiLocale::ZhHk => "解除安裝",
        UiLocale::EnUs => "Uninstall",
    };
    DetailActionLabels {
        primary,
        admin,
        location,
        start_pin,
        dock_pin,
        copy,
        properties,
        uninstall,
    }
}

fn build_detail_actions(item: &StartSearchItem, locale: UiLocale, ctx: &LauncherThemeCtx) -> El {
    let labels = detail_action_labels(item, locale);
    let primary_action = if item.kind == StartSearchResultKind::Calculator {
        StartSearchAction::CopyText
    } else {
        StartSearchAction::Open
    };
    let primary_glyph = if item.kind == StartSearchResultKind::Calculator {
        &MacIcon::SHARE
    } else {
        &OPEN_EXTERNAL_ICON
    };

    let mut actions = col()
        .w_full()
        .gap(2.0)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT)
        .child(build_action_row(
            "start-det-open",
            labels.primary,
            primary_glyph,
            item.id.clone(),
            primary_action,
            ctx,
        ));

    if item.can_run_as_admin {
        actions = actions.child(build_action_row(
            "start-det-admin",
            labels.admin,
            &MacIcon::SHIELD_CHECK,
            item.id.clone(),
            StartSearchAction::RunAsAdmin,
            ctx,
        ));
    }
    if item.can_open_location {
        actions = actions.child(build_action_row(
            "start-det-loc",
            labels.location,
            &MacIcon::FOLDER,
            item.id.clone(),
            StartSearchAction::OpenLocation,
            ctx,
        ));
    }
    if item.can_start_pin {
        actions = actions.child(build_action_row(
            "start-det-start-pin",
            labels.start_pin,
            &PIN_ACTION_ICON,
            item.id.clone(),
            StartSearchAction::ToggleStartPin,
            ctx,
        ));
    }
    if item.can_pin {
        actions = actions.child(build_action_row(
            "start-det-pin",
            labels.dock_pin,
            &PIN_ACTION_ICON,
            item.id.clone(),
            StartSearchAction::TogglePin,
            ctx,
        ));
    }
    if item.copy_payload.is_some()
        && item.kind != StartSearchResultKind::Calculator
        && item.kind != StartSearchResultKind::App
    {
        actions = actions.child(build_action_row(
            "start-det-copy",
            labels.copy,
            &MacIcon::SHARE,
            item.id.clone(),
            StartSearchAction::CopyText,
            ctx,
        ));
    }
    if item.can_properties {
        actions = actions.child(build_action_row(
            "start-det-props",
            labels.properties,
            &MacIcon::INFO_CIRCLE,
            item.id.clone(),
            StartSearchAction::Properties,
            ctx,
        ));
    }
    if item.can_uninstall {
        actions = actions.child(build_action_row(
            "start-det-uninstall",
            labels.uninstall,
            &MacIcon::TRASH,
            item.id.clone(),
            StartSearchAction::Uninstall,
            ctx,
        ));
    }
    actions
}

fn build_detail_pane(item: &StartSearchItem, locale: UiLocale, ctx: &LauncherThemeCtx) -> El {
    let mut pane = col()
        .key("start-search-detail-pane")
        .w(248.0)
        .h_full()
        .pt(18.0)
        .pb(12.0)
        .px(14.0)
        .gap(12.0)
        .radius(APPS_LAUNCHER_INNER_RADIUS_DIP)
        .continuous_corners()
        .fill(ctx.card_well)
        .border(1.0, ctx.card_border);

    let mut hero = col()
        .w_full()
        .gap(5.0)
        .align(Align::Center)
        .child(
            row()
                .w_full()
                .pb(4.0)
                .center()
                .child(render_search_item_icon(item, 56.0, "start-det", ctx)),
        )
        .child(
            row().w_full().center().child(
                text(item.title.as_str())
                    .truncate()
                    .max_w(218.0)
                    .font(TextStyle::new(
                        if item.kind == StartSearchResultKind::Calculator {
                            22.0
                        } else {
                            17.0
                        },
                        630.0,
                    ))
                    .color(ctx.primary),
            ),
        )
        .child(
            row().w_full().center().child(
                text(item.kind.badge_label(locale))
                    .font(TextStyle::new(12.0, 460.0))
                    .color(ctx.muted),
            ),
        );

    if item.kind != StartSearchResultKind::App && !item.detail_path.is_empty() {
        hero = hero.child(
            row().w_full().pt(2.0).center().child(
                text(item.detail_path.as_str())
                    .truncate()
                    .max_w(218.0)
                    .font(TextStyle::new(10.5, 440.0))
                    .color(ctx.muted),
            ),
        );
    }

    pane = pane
        .child(hero)
        .child(el().w_full().h(1.0).fill(ctx.sep))
        .child(
            el().key("start-search-detail-actions-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(build_detail_actions(item, locale, ctx)),
        );
    pane
}

fn build_search_result_row(
    item: &StartSearchItem,
    vis_idx: usize,
    is_selected: bool,
    locale: UiLocale,
    ctx: &LauncherThemeCtx,
) -> El {
    let click_id = item.id.clone();
    let primary_act = if item.kind == StartSearchResultKind::Calculator {
        StartSearchAction::CopyText
    } else {
        StartSearchAction::Open
    };
    let row_bg = if is_selected {
        accent_blue().alpha(if ctx.dark { 0.28 } else { 0.16 })
    } else {
        Color::TRANSPARENT
    };
    let row_border = if is_selected {
        accent_blue().alpha(0.50)
    } else {
        Color::TRANSPARENT
    };
    row()
        .key(format!("start-search-row-{vis_idx}-{}", item.id))
        .role("button")
        .label(item.title.clone())
        .w_full()
        .h(if vis_idx == 0 { 48.0 } else { 42.0 })
        .px(8.0)
        .gap(10.0)
        .center_y()
        .radius(9.0)
        .continuous_corners()
        .fill(row_bg)
        .border(1.0, row_border)
        .hover(if is_selected {
            Color::TRANSPARENT
        } else {
            ctx.hover_bg
        })
        .hit()
        .on_hover(move |state: &mut AppsLauncherState| {
            if state.start_search_selected != vis_idx {
                state.start_search_selected = vis_idx;
            }
        })
        .on_press(move |state: &mut AppsLauncherState| {
            state.start_search_selected = vis_idx;
            if let Some(cb) = &state.callbacks.on_start_search_action {
                cb(&click_id, primary_act);
            }
        })
        .child(render_search_item_icon(
            item,
            if vis_idx == 0 { 30.0 } else { 26.0 },
            "start-res",
            ctx,
        ))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(1.0)
                .child(
                    text(item.title.as_str())
                        .truncate()
                        .font(TextStyle::new(
                            if vis_idx == 0 { 13.0 } else { 12.5 },
                            if is_selected || vis_idx == 0 { 620.0 } else { 520.0 },
                        ))
                        .color(ctx.primary),
                )
                .child(
                    text(item.subtitle.as_str())
                        .truncate()
                        .font(TextStyle::new(10.5, 450.0))
                        .color(ctx.muted),
                ),
        )
        .child(spacer())
        .child(
            text(item.kind.badge_label(locale))
                .font(TextStyle::new(10.0, 520.0))
                .color(ctx.muted),
        )
}

/// Renders the complete Nano Start Menu local search results experience (zero web search).
pub(super) fn build_start_search_view(s: &AppsLauncherState, ctx: &LauncherThemeCtx) -> El {
    let indices = s.filtered_start_search_indices();
    let sel_pos = if indices.is_empty() {
        0
    } else {
        s.start_search_selected.min(indices.len() - 1)
    };
    let tabs = build_scope_tabs_row(s, ctx);

    if indices.is_empty() {
        let empty_title = match s.locale {
            UiLocale::ZhCn => "未找到本地匹配项",
            UiLocale::ZhTw | UiLocale::ZhHk => "找不到本機相符項目",
            UiLocale::EnUs => "No local results found",
        };
        let empty_hint = match s.locale {
            UiLocale::ZhCn => "支持搜索全部应用、本机文档、系统设置（如 蓝牙/代理）、运行命令（如 cmd）与算式换算（如 16gb to mb）",
            UiLocale::ZhTw | UiLocale::ZhHk => "支援搜尋全部應用、本機檔案、系統設定、執行命令與算式換算",
            UiLocale::EnUs => "Search apps, local files, Windows Settings (e.g. bluetooth), Run commands (cmd), or math/unit conversions",
        };
        return col()
            .key("start-search-view")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(8.0)
            .child(tabs)
            .child(
                col()
                    .key("start-search-empty")
                    .w_full()
                    .grow(1.0)
                    .center()
                    .gap(8.0)
                    .px(32.0)
                    .child(icon(&MacIcon::SEARCH, 28.0).color(ctx.muted))
                    .child(
                        text(empty_title)
                            .font(TextStyle::new(14.0, 620.0))
                            .color(ctx.primary),
                    )
                    .child(
                        text(empty_hint)
                            .font(TextStyle::new(11.5, 450.0))
                            .color(ctx.muted),
                    ),
            );
    }

    let best_label = match s.locale {
        UiLocale::ZhCn => "最佳匹配",
        UiLocale::ZhTw | UiLocale::ZhHk => "最佳相符",
        UiLocale::EnUs => "Best match",
    };

    let mut list_col = col()
        .w_full()
        .gap(3.0)
        .pb(6.0)
        .hover_motion_within(Anim::INSTANT, Anim::INSTANT);

    for (vis_idx, &item_idx) in indices.iter().enumerate() {
        if vis_idx == 0 {
            list_col = list_col.child(
                row()
                    .w_full()
                    .h(18.0)
                    .px(6.0)
                    .center_y()
                    .child(
                        text(best_label)
                            .font(TextStyle::new(10.5, 640.0))
                            .color(ctx.muted),
                    ),
            );
        }
        let item = &s.start_search_results[item_idx];
        list_col = list_col.child(build_search_result_row(
            item,
            vis_idx,
            vis_idx == sel_pos,
            s.locale,
            ctx,
        ));
    }

    let left_list = el()
        .key(START_SEARCH_SCROLL_KEY)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .scroll(ScrollSpec::default())
        .scroll_fade(ScrollFade::feather(14.0))
        .child(list_col);

    let selected_item = &s.start_search_results[indices[sel_pos]];
    let right_pane = build_detail_pane(selected_item, s.locale, ctx);

    col()
        .key("start-search-view")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(8.0)
        .child(tabs)
        .child(
            row()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(10.0)
                .child(left_list)
                .child(right_pane),
        )
}
