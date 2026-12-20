use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
use rune::{Cx, El, Env, Runtime, el};
use shell_ui::colors::srgb_rgba;
use shell_ui::widget_renderer::{
    DesktopWidgetCardView, DesktopWidgetItemView, DesktopWidgetsState, desktop_widgets_view,
};
use shell_ui::shot::{
    HISTORY_RAIL_WIDTH_DIP, ShotHistoryItemView, ShotHistoryState, shot_history_view,
};
use shell_ui::{
    APPS_LAUNCHER_HEIGHT_DIP, APPS_LAUNCHER_WIDTH_DIP, AppsLauncherCategory, AppsLauncherItem,
    AppsLauncherState, GlobalSurfaceStyle, POPOVER_SHADOW_MARGIN_DIP, UiLocale, apps_launcher_view,
};
use shell_widget_ir::{
    CrossAlign, FontRole, KeyedWidgetNode, SemanticRole, SfSymbol, WidgetBackground,
    WidgetCardStyle, WidgetHealthState, WidgetNode, WidgetSize, WidgetTree,
};

use crate::helpers::{make_demo_icon_rgba, snapshot_output_dir, write_png};

fn scenic_backdrop(w: f32, h: f32, dark: bool) -> El {
    let (sky_top, sky_bot) = if dark {
        (srgb_rgba(18, 28, 52, 1.0), srgb_rgba(32, 62, 74, 1.0))
    } else {
        (srgb_rgba(92, 162, 232, 1.0), srgb_rgba(154, 206, 174, 1.0))
    };
    let hill_back = if dark {
        srgb_rgba(24, 58, 52, 0.92)
    } else {
        srgb_rgba(86, 152, 92, 0.90)
    };
    let hill_front = if dark {
        srgb_rgba(36, 78, 48, 0.95)
    } else {
        srgb_rgba(118, 178, 72, 0.94)
    };
    let sun = if dark {
        srgb_rgba(220, 146, 86, 0.72)
    } else {
        srgb_rgba(255, 224, 118, 0.88)
    };
    let flower_a = if dark {
        srgb_rgba(232, 92, 138, 0.85)
    } else {
        srgb_rgba(248, 86, 118, 0.92)
    };
    let flower_b = if dark {
        srgb_rgba(88, 176, 255, 0.85)
    } else {
        srgb_rgba(255, 198, 46, 0.94)
    };
    let flower_c = if dark {
        srgb_rgba(156, 116, 255, 0.82)
    } else {
        srgb_rgba(96, 148, 255, 0.88)
    };
    el().absolute(0.0, 0.0)
        .size(w, h)
        .gradient(sky_top, sky_bot)
        .child(
            el().absolute(w * 0.62, h * 0.06)
                .size(160.0, 160.0)
                .radius(80.0)
                .fill(sun),
        )
        .child(
            el().absolute(-w * 0.08, h * 0.42)
                .size(w * 0.78, h * 0.72)
                .radius(h * 0.36)
                .fill(hill_back),
        )
        .child(
            el().absolute(w * 0.28, h * 0.48)
                .size(w * 0.84, h * 0.68)
                .radius(h * 0.34)
                .fill(hill_front),
        )
        .child(el().absolute(w * 0.10, h * 0.72).size(42.0, 42.0).radius(21.0).fill(flower_a))
        .child(el().absolute(w * 0.22, h * 0.80).size(34.0, 34.0).radius(17.0).fill(flower_b))
        .child(el().absolute(w * 0.48, h * 0.76).size(46.0, 46.0).radius(23.0).fill(flower_c))
        .child(el().absolute(w * 0.74, h * 0.70).size(38.0, 38.0).radius(19.0).fill(flower_a))
        .child(el().absolute(w * 0.86, h * 0.82).size(40.0, 40.0).radius(20.0).fill(flower_b))
        .child(el().absolute(w * 0.36, h * 0.20).size(52.0, 52.0).radius(26.0).fill(flower_c))
}

fn txt(key: &str, value: &str, font: FontRole, size: f32, bold: bool, role: SemanticRole) -> KeyedWidgetNode {
    KeyedWidgetNode::new(
        key,
        WidgetNode::Text {
            value: value.into(),
            font,
            size_dip: size,
            bold,
            tabular_nums: true,
            max_lines: 1,
            role,
        },
    )
}

fn build_weather_tree() -> WidgetTree {
    let hourly: Vec<KeyedWidgetNode> = [
        ("现在", SfSymbol::Cloud, "5°"),
        ("23:00", SfSymbol::Cloud, "5°"),
        ("01:00", SfSymbol::Cloud, "4°"),
        ("03:00", SfSymbol::Moon, "3°"),
        ("05:00", SfSymbol::Cloud, "2°"),
        ("07:00", SfSymbol::Cloud, "2°"),
    ]
    .iter()
    .enumerate()
    .map(|(i, (t, sym, deg))| {
        KeyedWidgetNode::new(
            format!("hr-{i}"),
            WidgetNode::Column {
                gap_dip: 4.0,
                padding_dip: 0.0,
                align: CrossAlign::Center,
                children: vec![
                    txt(&format!("ht-{i}"), t, FontRole::Caption, 11.0, false, SemanticRole::Secondary),
                    KeyedWidgetNode::new(
                        format!("hi-{i}"),
                        WidgetNode::Icon { symbol: *sym, size_dip: 14.0, role: SemanticRole::Primary },
                    ),
                    txt(&format!("hd-{i}"), deg, FontRole::Caption, 11.5, true, SemanticRole::Primary),
                ],
            },
        )
    })
    .collect();

    WidgetTree {
        manifest_id: "weather_chengdu".into(),
        size: WidgetSize::Medium,
        background: WidgetBackground::SystemGlass,
        root: KeyedWidgetNode::new(
            "w-root",
            WidgetNode::Column {
                gap_dip: 8.0,
                padding_dip: 14.0,
                align: CrossAlign::Stretch,
                children: vec![
                    KeyedWidgetNode::new(
                        "w-top",
                        WidgetNode::Row {
                            gap_dip: 8.0,
                            padding_dip: 0.0,
                            align: CrossAlign::Start,
                            children: vec![
                                KeyedWidgetNode::new(
                                    "w-left",
                                    WidgetNode::Column {
                                        gap_dip: 2.0,
                                        padding_dip: 0.0,
                                        align: CrossAlign::Start,
                                        children: vec![
                                            txt("city", "成都", FontRole::Title, 14.0, true, SemanticRole::Primary),
                                            txt("temp", "5°", FontRole::Display, 32.0, false, SemanticRole::Primary),
                                        ],
                                    },
                                ),
                                KeyedWidgetNode::new("w-sp", WidgetNode::Spacer { min_dip: 12.0 }),
                                KeyedWidgetNode::new(
                                    "w-right",
                                    WidgetNode::Column {
                                        gap_dip: 3.0,
                                        padding_dip: 0.0,
                                        align: CrossAlign::End,
                                        children: vec![
                                            KeyedWidgetNode::new(
                                                "w-ic",
                                                WidgetNode::Icon { symbol: SfSymbol::Cloud, size_dip: 18.0, role: SemanticRole::Primary },
                                            ),
                                            txt("cond", "阴", FontRole::Body, 12.5, true, SemanticRole::Primary),
                                            txt("hl", "最高 8° · 最低 4°", FontRole::Caption, 11.0, false, SemanticRole::Secondary),
                                        ],
                                    },
                                ),
                            ],
                        },
                    ),
                    KeyedWidgetNode::new("w-div", WidgetNode::Divider),
                    KeyedWidgetNode::new(
                        "w-hrs",
                        WidgetNode::Row {
                            gap_dip: 14.0,
                            padding_dip: 0.0,
                            align: CrossAlign::Center,
                            children: hourly,
                        },
                    ),
                ],
            },
        ),
        next_refresh_secs: 300,
        smart_relevance_score: 0.9,
        skeleton_loading: false,
    }
}

fn build_calendar_tree() -> WidgetTree {
    WidgetTree {
        manifest_id: "calendar_month".into(),
        size: WidgetSize::Medium,
        background: WidgetBackground::SystemGlass,
        root: KeyedWidgetNode::new(
            "c-root",
            WidgetNode::Row {
                gap_dip: 14.0,
                padding_dip: 14.0,
                align: CrossAlign::Center,
                children: vec![
                    KeyedWidgetNode::new(
                        "c-left",
                        WidgetNode::Column {
                            gap_dip: 4.0,
                            padding_dip: 0.0,
                            align: CrossAlign::Start,
                            children: vec![
                                txt("wk", "周五", FontRole::Title, 13.0, true, SemanticRole::Primary),
                                txt("day", "18", FontRole::Display, 34.0, false, SemanticRole::Primary),
                                txt("mo", "12月 · 21:27", FontRole::Caption, 11.0, false, SemanticRole::Secondary),
                                KeyedWidgetNode::new(
                                    "badge",
                                    WidgetNode::Badge {
                                        text: "60帧扫秒".into(),
                                        icon: Some(SfSymbol::Clock),
                                        role: SemanticRole::Secondary,
                                    },
                                ),
                            ],
                        },
                    ),
                    KeyedWidgetNode::new(
                        "c-grid",
                        WidgetNode::CalendarGrid {
                            year: 2026,
                            month: 12,
                            today: 18,
                            first_weekday_sun0: 2,
                            days_in_month: 31,
                            compact: false,
                        },
                    ),
                ],
            },
        ),
        next_refresh_secs: 60,
        smart_relevance_score: 0.85,
        skeleton_loading: false,
    }
}

fn build_telemetry_tree() -> WidgetTree {
    let ring = |key: &str, val: f32, center: &str, cap: &str| {
        KeyedWidgetNode::new(
            key,
            WidgetNode::Column {
                gap_dip: 6.0,
                padding_dip: 0.0,
                align: CrossAlign::Center,
                children: vec![
                    KeyedWidgetNode::new(
                        format!("{key}-r"),
                        WidgetNode::ProgressRing {
                            value_01: val,
                            diameter_dip: 66.0,
                            stroke_dip: 6.5,
                            role: SemanticRole::Primary,
                            center_label: Some(center.into()),
                            center_icon: None,
                        },
                    ),
                    txt(&format!("{key}-c"), cap, FontRole::Caption, 11.5, false, SemanticRole::Secondary),
                ],
            },
        )
    };

    WidgetTree {
        manifest_id: "system_telemetry".into(),
        size: WidgetSize::Large,
        background: WidgetBackground::SystemGlass,
        root: KeyedWidgetNode::new(
            "t-root",
            WidgetNode::Column {
                gap_dip: 12.0,
                padding_dip: 16.0,
                align: CrossAlign::Stretch,
                children: vec![
                    KeyedWidgetNode::new(
                        "t-hdr",
                        WidgetNode::Row {
                            gap_dip: 6.0,
                            padding_dip: 0.0,
                            align: CrossAlign::Center,
                            children: vec![
                                KeyedWidgetNode::new(
                                    "t-ic",
                                    WidgetNode::Icon { symbol: SfSymbol::Cpu, size_dip: 15.0, role: SemanticRole::Primary },
                                ),
                                txt("t-ttl", "系统实时遥测", FontRole::Title, 14.0, true, SemanticRole::Primary),
                                KeyedWidgetNode::new("t-sp", WidgetNode::Spacer { min_dip: 8.0 }),
                                txt("t-net", "↑6 KB/s ↓2 KB/s", FontRole::Caption, 11.0, false, SemanticRole::Secondary),
                            ],
                        },
                    ),
                    KeyedWidgetNode::new(
                        "t-rings",
                        WidgetNode::Row {
                            gap_dip: 24.0,
                            padding_dip: 4.0,
                            align: CrossAlign::Center,
                            children: vec![
                                ring("cpu", 0.14, "14%", "CPU"),
                                ring("mem", 0.39, "39%", "12.5/32 GB"),
                                ring("disk", 0.85, "85%", "C: 85%"),
                            ],
                        },
                    ),
                    KeyedWidgetNode::new("t-div", WidgetNode::Divider),
                    txt("t-curve-lbl", "CPU 负载曲线", FontRole::Caption, 12.0, true, SemanticRole::Secondary),
                    KeyedWidgetNode::new(
                        "t-spark",
                        WidgetNode::Sparkline {
                            points: vec![0.35, 0.78, 0.52, 0.30, 0.24, 0.32, 0.20, 0.18, 0.31, 0.14, 0.21],
                            height_dip: 72.0,
                            role: SemanticRole::Primary,
                            show_area: true,
                        },
                    ),
                    KeyedWidgetNode::new(
                        "t-foot",
                        WidgetNode::CardSection {
                            radius_dip: 10.0,
                            padding_dip: 9.0,
                            role: SemanticRole::Secondary,
                            child: Box::new(txt(
                                "t-foot-txt",
                                "内存 12.5/32 GB · C: 813/953 GB",
                                FontRole::Caption,
                                11.5,
                                false,
                                SemanticRole::Primary,
                            )),
                        },
                    ),
                ],
            },
        ),
        next_refresh_secs: 2,
        smart_relevance_score: 0.95,
        skeleton_loading: false,
    }
}

const WIDGETS_CANVAS: (f32, f32) = (750.0, 396.0);
const LAUNCHER_CANVAS: (f32, f32) = (
    APPS_LAUNCHER_WIDTH_DIP + POPOVER_SHADOW_MARGIN_DIP * 2.0,
    APPS_LAUNCHER_HEIGHT_DIP + POPOVER_SHADOW_MARGIN_DIP * 2.0,
);

fn widgets_scene(s: &DesktopWidgetsState, cx: &mut Cx<DesktopWidgetsState>) -> El {
    el().size(WIDGETS_CANVAS.0, WIDGETS_CANVAS.1)
        .child(scenic_backdrop(WIDGETS_CANVAS.0, WIDGETS_CANVAS.1, s.dark))
        .child(desktop_widgets_view(s, cx))
}

fn launcher_scene(s: &AppsLauncherState, cx: &mut Cx<AppsLauncherState>) -> El {
    el().size(LAUNCHER_CANVAS.0, LAUNCHER_CANVAS.1)
        .child(scenic_backdrop(LAUNCHER_CANVAS.0, LAUNCHER_CANVAS.1, s.dark))
        .child(apps_launcher_view(s, cx))
}

fn build_demo_widgets_state(
    canvas: (f32, f32),
    dark: bool,
    reduced: bool,
    frosted: bool,
) -> DesktopWidgetsState {
    let mut state = DesktopWidgetsState::new([0.0, 0.0, canvas.0, canvas.1], dark, reduced);
    state.locale = UiLocale::ZhCn;
    state.card_style = WidgetCardStyle::LiquidGlass;
    state.frosted = frosted;
    state.glass_tinted = true;
    state.blur_percent = 25;
    state.cards = vec![
        DesktopWidgetCardView {
            card_id: 1,
            x_dip: 28.0,
            y_dip: 28.0,
            size: WidgetSize::Medium,
            mode_override: None,
            smart_rotate_enabled: false,
            active_index: 0,
            entries: vec![DesktopWidgetItemView {
                instance_id: 1,
                widget_id: "weather_chengdu".into(),
                display_name: "天气".into(),
                enabled: true,
                tree: Some(build_weather_tree()),
                health: WidgetHealthState::Ok { render_us: 120 },
                ui_issues: Vec::new(),
            }],
        },
        DesktopWidgetCardView {
            card_id: 2,
            x_dip: 28.0,
            y_dip: 206.0,
            size: WidgetSize::Medium,
            mode_override: None,
            smart_rotate_enabled: false,
            active_index: 0,
            entries: vec![DesktopWidgetItemView {
                instance_id: 2,
                widget_id: "calendar_month".into(),
                display_name: "日历".into(),
                enabled: true,
                tree: Some(build_calendar_tree()),
                health: WidgetHealthState::Ok { render_us: 120 },
                ui_issues: Vec::new(),
            }],
        },
        DesktopWidgetCardView {
            card_id: 3,
            x_dip: 384.0,
            y_dip: 28.0,
            size: WidgetSize::Large,
            mode_override: None,
            smart_rotate_enabled: false,
            active_index: 0,
            entries: vec![DesktopWidgetItemView {
                instance_id: 3,
                widget_id: "system_telemetry".into(),
                display_name: "系统实时遥测".into(),
                enabled: true,
                tree: Some(build_telemetry_tree()),
                health: WidgetHealthState::Ok { render_us: 120 },
                ui_issues: Vec::new(),
            }],
        },
    ];
    state
}

fn build_demo_launcher_apps() -> Vec<AppsLauncherItem> {
    struct DemoApp(&'static str, &'static str, AppsLauncherCategory, [u8; 3], [u8; 3], bool);
    let entries = [
        DemoApp("recordly", "Recordly", AppsLauncherCategory::Utilities, [64, 114, 248], [32, 76, 212], true),
        DemoApp("steam", "Steam", AppsLauncherCategory::Games, [32, 62, 116], [16, 30, 62], true),
        DemoApp("t3code", "T3 Code", AppsLauncherCategory::Developer, [26, 28, 36], [12, 14, 18], true),
        DemoApp("warp", "Warp", AppsLauncherCategory::Developer, [224, 232, 244], [182, 198, 222], false),
        DemoApp("qq", "QQ", AppsLauncherCategory::Social, [242, 246, 252], [210, 222, 242], false),
        DemoApp("idle", "IDLE (Python)", AppsLauncherCategory::Developer, [248, 216, 86], [68, 134, 212], false),
        DemoApp("explorer", "File Explorer", AppsLauncherCategory::System, [252, 206, 76], [234, 162, 34], true),
        DemoApp("wps", "WPS Office", AppsLauncherCategory::Productivity, [252, 92, 96], [218, 42, 54], true),
        DemoApp("dimo", "Dimo", AppsLauncherCategory::Developer, [30, 32, 42], [14, 16, 22], true),
        DemoApp("orca", "Orca", AppsLauncherCategory::Developer, [22, 26, 34], [8, 10, 14], true),
        DemoApp("nanodock", "NanoDock", AppsLauncherCategory::Utilities, [244, 246, 250], [216, 222, 234], true),
        DemoApp("telegram", "Telegram", AppsLauncherCategory::Social, [58, 178, 246], [28, 134, 218], true),
    ];
    entries
        .iter()
        .enumerate()
        .map(|(i, DemoApp(id, name, cat, top, bot, pinned))| {
            let mut item = AppsLauncherItem::new(*id, *name, *cat);
            item.is_pinned = *pinned;
            item.set_straight_rgba(
                96,
                96,
                make_demo_icon_rgba(*top, *bot, [252, 253, 255], i as u8),
            );
            item
        })
        .collect()
}

#[test]
fn desktop_widgets_and_floating_launcher_liquid_glass_snapshots() {
    let Some(gpu) = Gpu::test_headless() else {
        eprintln!("skipping Liquid Glass widgets & launcher snapshots: no headless GPU adapter");
        return;
    };
    let dir = snapshot_output_dir("shell-ui-snapshots");
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let scale = 1.5_f32;

    // 1. Desktop Widgets (3 cards matching user's layout) across Light/Dark/RT + Frosted comparison
    let (wpw, wph) = ((WIDGETS_CANVAS.0 * scale) as u32, (WIDGETS_CANVAS.1 * scale) as u32);
    let w_target = Offscreen::new(&gpu.device, wpw, wph);
    for (tag, dark, reduced, frosted) in [
        ("liquid_glass_light", false, false, false),
        ("liquid_glass_dark", true, false, false),
        ("reduce_transparency", false, true, false),
        ("frosted_light", false, false, true),
    ] {
        let state = build_demo_widgets_state(WIDGETS_CANVAS, dark, reduced, frosted);
        let mut rt = Runtime::new(state, widgets_scene, WIDGETS_CANVAS, Env::new(dark, scale));
        rt.frame(0.0);
        rt.frame(0.05);
        let has_liquid_glass = rt
            .effect_slots()
            .any(|slot| slot.mark == macos_optical::MARK_LIQUID_GLASS);
        let expect_optical = !frosted && !reduced;
        assert_eq!(
            has_liquid_glass, expect_optical,
            "widgets {tag}: expected MARK_LIQUID_GLASS={expect_optical}, got {has_liquid_glass}"
        );
        macos_optical::render_runtime_to_offscreen(
            &mut renderer,
            &gpu.device,
            &gpu.queue,
            &w_target,
            &mut rt,
        );
        write_png(
            &dir.join(format!("widgets_{tag}.png")),
            wpw,
            wph,
            &w_target.read(&gpu.device),
        );
    }

    // 2. Floating Apps Launcher across Light/Dark/RT + Frosted comparison
    let apps = build_demo_launcher_apps();
    let recents = apps.iter().take(6).cloned().collect::<Vec<_>>();
    let mut floating_tiles = vec![shell_ui::apps_launcher_classic::Tile::Folder {
        name: "开发与效率".into(),
        members: apps.iter().take(8).map(|a| a.id.clone()).collect(),
    }];
    floating_tiles.extend(
        apps.iter()
            .skip(1)
            .map(|a| shell_ui::apps_launcher_classic::Tile::App(a.id.clone())),
    );
    let (lpw, lph) = ((LAUNCHER_CANVAS.0 * scale) as u32, (LAUNCHER_CANVAS.1 * scale) as u32);
    let l_target = Offscreen::new(&gpu.device, lpw, lph);
    for (tag, dark, reduced, frosted) in [
        ("liquid_glass_light", false, false, false),
        ("liquid_glass_dark", true, false, false),
        ("reduce_transparency", false, true, false),
        ("frosted_light", false, false, true),
    ] {
        let mut st = AppsLauncherState::default();
        st.set_locale(UiLocale::ZhCn);
        st.dark = dark;
        st.set_reduce_transparency(reduced);
        st.set_surface_style(GlobalSurfaceStyle::from_flags(frosted, true, 100));
        st.set_shadow_margin_dip(POPOVER_SHADOW_MARGIN_DIP);
        st.set_floating_layout(floating_tiles.clone(), None);
        st.set_all_apps(apps.clone());
        st.set_recent_apps(recents.clone());
        st.snap_open_settled();

        let mut rt = Runtime::new(st, launcher_scene, LAUNCHER_CANVAS, Env::new(dark, scale));
        rt.frame(0.0);
        rt.frame(0.05);
        let has_liquid_glass = rt
            .effect_slots()
            .any(|slot| slot.mark == macos_optical::MARK_LIQUID_GLASS);
        let expect_optical = !frosted && !reduced;
        assert_eq!(
            has_liquid_glass, expect_optical,
            "floating launcher {tag}: expected MARK_LIQUID_GLASS={expect_optical}, got {has_liquid_glass}"
        );
        // Blue pinned badge dots must no longer be rendered on any tile or folder mini-preview.
        assert!(
            rt.presented("apps-recent-pinned-dot-recordly").is_none()
                && rt.presented("flt-pinned-dot-recordly").is_none()
                && rt.presented("flt-fold-pinned-dot-recordly").is_none(),
            "blue pin badge dot should not be rendered on launcher icons"
        );
        macos_optical::render_runtime_to_offscreen(
            &mut renderer,
            &gpu.device,
            &gpu.queue,
            &l_target,
            &mut rt,
        );
        write_png(
            &dir.join(format!("floating_launcher_{tag}.png")),
            lpw,
            lph,
            &l_target.read(&gpu.device),
        );
    }

    // 3. Floating Launcher open-folder overlay geometry & clipping verification
    let mut folder_st = AppsLauncherState::default();
    folder_st.set_locale(UiLocale::ZhCn);
    folder_st.dark = false;
    folder_st.set_surface_style(GlobalSurfaceStyle::from_flags(false, true, 100));
    folder_st.set_shadow_margin_dip(POPOVER_SHADOW_MARGIN_DIP);
    folder_st.set_floating_layout(floating_tiles, None);
    folder_st.set_all_apps(apps);
    folder_st.set_recent_apps(recents);
    folder_st.floating_folder = Some(0);
    folder_st.floating_folder_title.text = "开发与效率".into();
    folder_st.snap_open_settled();
    let mut folder_rt = Runtime::new(folder_st, launcher_scene, LAUNCHER_CANVAS, Env::new(false, scale));
    folder_rt.frame(0.0);
    folder_rt.frame(0.05);
    let (panel_rect, _) = folder_rt
        .presented("flt-folder-panel")
        .expect("floating folder panel presented");
    for id in ["recordly", "steam", "t3code", "warp", "qq", "idle", "explorer", "wps"] {
        let key = format!("flt-in-fold-img-{id}");
        let (icon_rect, _) = folder_rt
            .presented(&key)
            .unwrap_or_else(|| panic!("folder member icon {key} presented"));
        assert!(
            icon_rect[0] >= panel_rect[0] - 0.5
                && icon_rect[0] + icon_rect[2] <= panel_rect[0] + panel_rect[2] + 0.5
                && icon_rect[1] >= panel_rect[1] - 0.5
                && icon_rect[1] + icon_rect[3] <= panel_rect[1] + panel_rect[3] + 0.5,
            "folder icon {key} ({icon_rect:?}) overflowed folder panel ({panel_rect:?})"
        );
    }
    macos_optical::render_runtime_to_offscreen(
        &mut renderer,
        &gpu.device,
        &gpu.queue,
        &l_target,
        &mut folder_rt,
    );
    write_png(
        &dir.join("floating_launcher_folder_open_light.png"),
        lpw,
        lph,
        &l_target.read(&gpu.device),
    );
}

const SHOT_HISTORY_CANVAS: (f32, f32) = (HISTORY_RAIL_WIDTH_DIP + 48.0, 560.0);

fn shot_history_scene(s: &ShotHistoryState, _cx: &mut Cx<ShotHistoryState>) -> El {
    el().size(SHOT_HISTORY_CANVAS.0, SHOT_HISTORY_CANVAS.1)
        .child(scenic_backdrop(
            SHOT_HISTORY_CANVAS.0,
            SHOT_HISTORY_CANVAS.1,
            s.theme_dark,
        ))
        .child(
            el().absolute(24.0, 24.0)
                .size(HISTORY_RAIL_WIDTH_DIP, SHOT_HISTORY_CANVAS.1 - 48.0)
                .child(shot_history_view(s)),
        )
}

#[test]
fn shot_history_liquid_glass_snapshots() {
    let Some(gpu) = Gpu::test_headless() else {
        eprintln!("skipping shot history Liquid Glass snapshots: no headless GPU adapter");
        return;
    };
    let dir = snapshot_output_dir("shell-ui-snapshots");
    let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
    let scale = 1.5_f32;
    let (pw, ph) = (
        (SHOT_HISTORY_CANVAS.0 * scale) as u32,
        (SHOT_HISTORY_CANVAS.1 * scale) as u32,
    );
    let target = Offscreen::new(&gpu.device, pw, ph);

    let thumb_a = rune::Pixels::from_rgba(96, 96, make_demo_icon_rgba([38, 42, 54], [20, 24, 34], [96, 178, 255], 0));
    let thumb_b = rune::Pixels::from_rgba(96, 96, make_demo_icon_rgba([92, 168, 232], [58, 128, 86], [255, 214, 102], 2));
    let thumb_c = rune::Pixels::from_rgba(96, 96, make_demo_icon_rgba([236, 242, 250], [210, 222, 240], [52, 120, 246], 1));

    let items = vec![
        ShotHistoryItemView {
            id: "hist-1".into(),
            source_app: "Dimo".into(),
            timestamp_label: "刚刚".into(),
            resolution_label: "1282 × 114".into(),
            thumbnail: Some(thumb_a),
            ..ShotHistoryItemView::default()
        },
        ShotHistoryItemView {
            id: "hist-2".into(),
            source_app: "桌面区域".into(),
            timestamp_label: "17 小时前".into(),
            resolution_label: "1929 × 263".into(),
            thumbnail: Some(thumb_b.clone()),
            annotated_children: vec![ShotHistoryItemView {
                id: "hist-2-ann".into(),
                parent_id: Some("hist-2".into()),
                source_app: "桌面区域".into(),
                timestamp_label: "16 小时前".into(),
                resolution_label: "1929 × 263".into(),
                annotation_count: 2,
                is_annotated_image: true,
                thumbnail: Some(thumb_b),
                ..ShotHistoryItemView::default()
            }],
            ..ShotHistoryItemView::default()
        },
        ShotHistoryItemView {
            id: "hist-3".into(),
            source_app: "微信".into(),
            timestamp_label: "1 天前".into(),
            resolution_label: "1521 × 1060".into(),
            thumbnail: Some(thumb_c),
            ..ShotHistoryItemView::default()
        },
    ];

    for (tag, dark, reduced, frosted) in [
        ("liquid_glass_light", false, false, false),
        ("liquid_glass_dark", true, false, false),
        ("reduce_transparency", false, true, false),
        ("frosted_dark", true, false, true),
    ] {
        let mut st = ShotHistoryState {
            items: items.clone(),
            hovered_id: Some("hist-1".into()),
            panel_width_dip: HISTORY_RAIL_WIDTH_DIP,
            panel_height_dip: SHOT_HISTORY_CANVAS.1 - 48.0,
            theme_dark: dark,
            reduce_transparency: reduced,
            dpi_scale: scale,
            use_external_backdrop: false,
            locale: UiLocale::ZhCn,
            ..ShotHistoryState::default()
        };
        st.set_surface_style(GlobalSurfaceStyle::from_flags(frosted, true, 25));

        let mut rt = Runtime::new(st, shot_history_scene, SHOT_HISTORY_CANVAS, Env::new(dark, scale));
        rt.frame(0.0);
        rt.frame(0.05);
        let has_liquid_glass = rt
            .effect_slots()
            .any(|slot| slot.mark == macos_optical::MARK_LIQUID_GLASS);
        let expect_optical = !frosted && !reduced;
        assert_eq!(
            has_liquid_glass, expect_optical,
            "shot history {tag}: expected MARK_LIQUID_GLASS={expect_optical}, got {has_liquid_glass}"
        );
        macos_optical::render_runtime_to_offscreen(
            &mut renderer,
            &gpu.device,
            &gpu.queue,
            &target,
            &mut rt,
        );
        write_png(
            &dir.join(format!("shot_history_{tag}.png")),
            pw,
            ph,
            &target.read(&gpu.device),
        );
    }
}
