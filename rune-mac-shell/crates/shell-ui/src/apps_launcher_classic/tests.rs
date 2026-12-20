use super::*;
use crate::{AppsLauncherCategory, AppsLauncherItem};
use rune::{Env, Key, KeyEvent, Runtime};
use std::sync::Arc;
use std::sync::Mutex;

fn fixture() -> AppsLauncherState {
    let mut s = AppsLauncherState::default();
    s.set_all_apps(
        (0..40)
            .map(|i| {
                AppsLauncherItem::new(
                    i.to_string(),
                    format!("App {i}"),
                    AppsLauncherCategory::Utilities,
                )
            })
            .collect(),
    );
    let tiles = s
        .all_apps
        .iter()
        .map(|app| Tile::App(app.id.clone()))
        .collect();
    s.classic = Some(ClassicState::new(7, 5, tiles, None));
    s.set_reduce_motion(true);
    s.snap_open_settled();
    s
}

#[test]
fn classic_grid_refresh_preserves_selection_and_folder_draft() {
    let mut old = fixture().classic.unwrap();
    old.tiles[35] = Tile::Folder {
        name: "Tools".into(),
        members: vec!["35".into(), "36".into()],
    };
    let mut next = ClassicState::new(4, 3, old.tiles.clone(), None);
    next.reflow(&old, 38);
    assert_eq!(next.page, 3);
    old.open_folder(35);
    old.title.replace_text("Draft");
    next.reflow(&old, 1);
    assert_eq!(next.page, 2);
    assert_eq!(next.folder, Some(35));
    assert_eq!(next.title.text, "Draft");
}

#[test]
fn classic_pages_follow_keyboard_search_and_launch_in_persisted_order() {
    let mut s = fixture();
    let launched = Arc::new(Mutex::new(Vec::new()));
    let out = Arc::clone(&launched);
    s.callbacks.on_launch_app = Some(Arc::new(move |id| out.lock().unwrap().push(id.to_string())));
    s.classic.as_mut().unwrap().tiles.swap(35, 37);
    let mut rt = Runtime::new(s, launcher_view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    rt.key(KeyEvent::from(Key::PageDown));
    rt.frame(0.02);
    assert_eq!(rt.state.classic.as_ref().unwrap().page, 1);
    rt.key(KeyEvent::from(Key::Enter));
    rt.frame(0.02);
    assert_eq!(&*launched.lock().unwrap(), &["37"]);
    rt.state.query.replace_text("App 19");
    gestures::search(&mut rt.state);
    rt.frame(0.02);
    rt.key(KeyEvent::from(Key::Enter));
    rt.frame(0.02);
    assert_eq!(&*launched.lock().unwrap(), &["37", "19"]);
    rt.state.close();
    rt.state.reset_for_open();
    rt.state.snap_open_settled();
    let size = rt.state.window_size_dip();
    let mut rt = Runtime::new(rt.state, launcher_view, size, Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.presented("apps-launcher-search-input").is_some());
    assert!(rt.presented("apps-tile-0").is_some());
    assert!(rt.state.classic.is_none());
}

#[test]
fn classic_drag_uses_the_same_grid_at_fractional_dpi() {
    let mut s = fixture();
    let edits = Arc::new(Mutex::new(Vec::new()));
    let out = Arc::clone(&edits);
    s.classic.as_mut().unwrap().edit = Some(Arc::new(move |edit| {
        out.lock().unwrap().push(edit);
        None
    }));
    let mut rt = Runtime::new(s, launcher_view, (1080.0, 720.0), Env::new(true, 1.5));
    rt.frame(0.0);
    let (x, y) = rt.find("classic-desktop-0").unwrap();
    let (tx, ty) = rt.find("classic-desktop-1").unwrap();
    rt.pointer_down(x, y);
    rt.pointer_move(tx, ty);
    rt.pointer_up(tx, ty);
    rt.frame(0.02);
    assert!(matches!(
        edits.lock().unwrap().as_slice(),
        [Edit::Merge {
            from: 0,
            onto: 1,
            ..
        }]
    ));
}

#[test]
fn classic_edit_mode_hides_delete_on_folders_and_exits_on_blank_click() {
    let mut s = fixture();
    s.classic.as_mut().unwrap().tiles[1] = Tile::Folder {
        name: "系统设置".into(),
        members: vec!["1".into(), "2".into()],
    };
    s.editing = true;
    let mut rt = Runtime::new(s, launcher_view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);
    assert!(rt.presented("classic-rm-desktop-0").is_some());
    assert!(rt.presented("classic-rm-desktop-1").is_none());
    assert!(rt.presented("apps-launcher-search-more-btn").is_some());
    assert!(rt.presented("classic-gray-backdrop-mask").is_some());

    // Clicking empty margin exits edit mode instead of dismissing Launchpad.
    rt.pointer_down(12.0, 12.0);
    rt.pointer_up(12.0, 12.0);
    rt.frame(0.02);
    assert!(!rt.state.editing);
}

#[test]
fn classic_toolbar_menu_context_menu_and_background_swipe_work() {
    let s = fixture();
    let mut rt = Runtime::new(s, launcher_view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);

    // Click `⋮` toolbar menu button inside the search bar.
    let (bx, by) = rt.find("apps-launcher-search-more-btn").unwrap();
    rt.pointer_down(bx, by);
    rt.pointer_up(bx, by);
    rt.frame(0.02);
    assert!(rt.presented("apps-launcher-toolbar-menu").is_some());
    assert!(rt.presented("apps-tb-add-apps").is_some());
    assert!(rt.presented("apps-tb-auto-organize").is_some());
    assert!(rt.presented("apps-tb-toggle-mode").is_some());

    // Open 7-item right-click context menu.
    rt.update(|st, _| st.open_tile_context_menu("0", 120.0, 120.0));
    rt.frame(0.02);
    assert!(rt.presented("apps-launcher-tile-context-menu").is_some());
    assert!(rt.presented("apps-launcher-ctx-open").is_some());
    assert!(rt.presented("apps-launcher-ctx-open-folder").is_some());
    assert!(rt.presented("apps-launcher-ctx-rename").is_some());
    assert!(rt.presented("apps-launcher-ctx-properties").is_some());
    assert!(rt.presented("apps-launcher-ctx-remove").is_some());
    assert!(rt.presented("apps-launcher-ctx-uninstall").is_some());

    // Drag blank margin left > 60 DIP flips from page 0 to page 1.
    rt.update(|st, _| st.dismiss_tile_context_menu());
    rt.frame(0.02);
    rt.pointer_down(200.0, 740.0);
    rt.pointer_move(80.0, 740.0);
    rt.pointer_up(80.0, 740.0);
    rt.frame(0.02);
    assert_eq!(rt.state.classic.as_ref().unwrap().page, 1);
}

#[test]
fn classic_drag_makes_way_live_and_records_drop_key() {
    let mut s = fixture();
    s.set_reduce_motion(false);
    s.classic.as_mut().unwrap().edit = Some(Arc::new(|edit| match edit {
        Edit::Move { .. } => None,
        _ => None,
    }));
    let mut rt = Runtime::new(s, launcher_view, (1280.0, 800.0), Env::new(true, 1.0));
    rt.frame(0.0);

    let (x0, y0) = rt.find("classic-desktop-0").unwrap();
    let (x1, _y1) = rt.find("classic-desktop-1").unwrap();
    let (x2, y2) = rt.find("classic-desktop-2").unwrap();

    // Drag tile 0 toward the right edge of tile 2 (outside tile 2's merge center) so tiles 1 & 2 make way.
    rt.pointer_down(x0, y0);
    rt.pointer_move(x2 + 62.0, y2);
    rt.frame(0.02);
    assert_eq!(
        rt.state.classic.as_ref().unwrap().drag.as_ref().unwrap().preview_target,
        Some(2),
        "dragging past tile 2 edge must set live make-way preview target"
    );
    assert!(
        rt.presented("classic-drop-guide-desktop").is_some(),
        "live drop-slot guide must render while dragging"
    );
    let (x1_after, _) = rt.find("classic-desktop-1").unwrap();
    assert!(
        x1_after < x1,
        "sibling tile 1 should glide left toward slot 0 while tile 0 hovers over slot 2 (before={x1}, after={x1_after})"
    );

    // Releasing records `just_dropped_key` so the unified keyed tile springs from cursor to target slot.
    rt.pointer_up(x2 + 62.0, y2);
    rt.frame(0.02);
    assert_eq!(
        rt.state.classic.as_ref().unwrap().just_dropped_key.as_deref(),
        Some("classic-desktop-0")
    );
}

#[test]
fn classic_rubber_band_scroll_momentum_and_folder_anim_settle_cleanly() {
    assert_eq!(gestures::visual_slot_index(1, 0, Some(3)), 0);
    assert_eq!(gestures::visual_slot_index(3, 0, Some(3)), 2);
    assert_eq!(gestures::visual_slot_index(4, 0, Some(3)), 4);
    assert_eq!(gestures::visual_slot_index(2, 4, Some(1)), 3);

    let damped = gestures::rubber_band(200.0, 140.0);
    assert!(damped > 0.0 && damped < 140.0);

    // Enlarged desktop & folder grids expand cleanly on 1080p screens.
    let c = ClassicState::new(7, 5, Vec::new(), None);
    let g1080 = gestures::Grid::desktop((1920.0, 1080.0), &c, false);
    assert!(g1080.w > 1700.0, "1080p desktop grid should use wide area, got {}", g1080.w);
    assert!(g1080.h > 920.0, "1080p desktop grid should use tall area, got {}", g1080.h);
    let gf = gestures::Grid::folder_layout((1920.0, 1080.0), &c, 15, false);
    assert_eq!(gf.grid.columns, 7);
    assert_eq!(gf.grid.rows, 3);
    assert_eq!(gf.total_rows, 3);
    assert!(gf.grid.w >= 900.0 && gf.grid.h >= 360.0);
    let gf_overflow = gestures::Grid::folder_layout((1920.0, 1080.0), &c, 35, false);
    assert_eq!(gf_overflow.grid.columns, 7);
    assert_eq!(gf_overflow.grid.rows, 4);
    assert_eq!(gf_overflow.total_rows, 5);
    assert!(gf_overflow.max_scroll_y(35) > 0.0);

    // Folder open/close spring animates smoothly and settles with zero lingering closing folder.
    let mut s = fixture();
    s.set_reduce_motion(false);
    s.classic.as_mut().unwrap().tiles[0] = Tile::Folder {
        name: "Tools".into(),
        members: vec!["0".into(), "1".into()],
    };
    let mut tx = rune::Tx::default();
    s.classic.as_mut().unwrap().open_folder_with_motion(0, false);
    assert!(!s.classic.as_ref().unwrap().folder_anim.settled);
    let mut open_rebuilds = 0usize;
    for step in 1..=120 {
        if launcher_poll(&mut s, step as f64 * (1.0 / 60.0), &mut tx) {
            open_rebuilds += 1;
        }
        if s.classic.as_ref().unwrap().last_poll_at.is_none() {
            break;
        }
    }
    assert_eq!(open_rebuilds, 0, "folder open spring should animate via Live handles with 0 rebuilds");
    assert!(s.classic.as_ref().unwrap().folder_anim.settled);
    assert!((s.classic.as_ref().unwrap().folder_anim.pos - 1.0).abs() < 1e-3);

    let closed = s.classic.as_mut().unwrap().close_folder_with_motion(false);
    assert_eq!(closed, Some(0));
    assert_eq!(s.classic.as_ref().unwrap().closing_folder, Some(0));
    let mut close_rebuilds = 0usize;
    for step in 121..=260 {
        if launcher_poll(&mut s, step as f64 * (1.0 / 60.0), &mut tx) {
            close_rebuilds += 1;
        }
        if s.classic.as_ref().unwrap().last_poll_at.is_none() {
            break;
        }
    }
    assert_eq!(close_rebuilds, 1, "folder close should only rebuild once on unmount");
    assert!(s.classic.as_ref().unwrap().folder_anim.settled);
    assert_eq!(s.classic.as_ref().unwrap().closing_folder, None);
    assert!(s.classic.as_ref().unwrap().last_poll_at.is_none());

    // Scroll-mode momentum & overscroll bounce settle cleanly with zero idle polling.
    s.scroll_mode = true;
    {
        let c = s.classic.as_mut().unwrap();
        c.scroll.max_y = 600.0;
        c.scroll.y = -60.0;
        c.scroll.spring.pos = -60.0;
        c.scroll.spring.retarget(0.0);
        let _ = c.sync_scroll_live();
    }
    let mut scroll_rebuilds = 0usize;
    for step in 261..=400 {
        if launcher_poll(&mut s, step as f64 * (1.0 / 60.0), &mut tx) {
            scroll_rebuilds += 1;
        }
        if s.classic.as_ref().unwrap().last_poll_at.is_none() {
            break;
        }
    }
    assert_eq!(scroll_rebuilds, 0, "in-row overscroll rebound should animate via Live offset with 0 rebuilds");
    assert!(s.classic.as_ref().unwrap().scroll.spring.settled);
    assert_eq!(s.classic.as_ref().unwrap().scroll.y, 0.0);
    assert!(s.classic.as_ref().unwrap().last_poll_at.is_none());
}

#[test]
fn classic_fast_enter_and_liquid_glass_materials_cover_search_and_folders() {
    use crate::surface_material::GlobalSurfaceStyle;

    let mut s = fixture();
    s.set_reduce_motion(false);
    s.reset_for_open();
    s.arm_classic_fast_enter();
    assert!(
        (s.enter_opacity.get() - crate::motion::LAUNCHPAD_ENTER_INITIAL_OPACITY).abs() < 1e-4,
        "Frame 0 fullscreen Launchpad opacity should start at fast-enter initial alpha"
    );
    assert!(
        (s.enter_scale.get() - crate::motion::LAUNCHPAD_ENTER_INITIAL_SCALE).abs() < 1e-4
    );

    s.classic.as_mut().unwrap().tiles[0] = Tile::Folder {
        name: "Productivity".into(),
        members: vec!["0".into(), "1".into(), "2".into()],
    };
    s.snap_open_settled();

    for (style, dark, reduced) in [
        (GlobalSurfaceStyle::from_flags(false, true, 25), true, false),
        (GlobalSurfaceStyle::from_flags(false, false, 25), false, false),
        (GlobalSurfaceStyle::from_flags(true, true, 25), true, false),
        (GlobalSurfaceStyle::from_flags(false, true, 25), true, true),
    ] {
        let mut st = fixture();
        st.dark = dark;
        st.set_reduce_transparency(reduced);
        st.set_surface_style(style);
        st.classic.as_mut().unwrap().tiles[0] = Tile::Folder {
            name: "Productivity".into(),
            members: vec!["0".into(), "1".into(), "2".into()],
        };
        st.snap_open_settled();
        let mut rt = Runtime::new(st, launcher_view, (1280.0, 800.0), Env::new(dark, 1.0));
        rt.frame(0.0);
        assert!(rt.presented("classic-search").is_some());
        if !reduced {
            assert!(rt.presented("classic-gray-backdrop-mask").is_some());
        } else {
            assert!(rt.presented("classic-gray-backdrop-mask").is_none());
        }

        // Open folder and render expanded Liquid Glass folder panel.
        rt.update(|state, _| {
            if let Some(c) = &mut state.classic {
                c.open_folder(0);
            }
        });
        rt.frame(0.02);
        assert!(rt.presented("classic-folder-name").is_some());
    }
}

#[test]
fn classic_folder_nxm_scroll_expand_gap_dismiss_and_no_blue_pin_badge() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    for (size, scale) in [((1280.0, 800.0), 1.0), ((1536.0, 864.0), 1.25)] {
        let mut s = AppsLauncherState::default();
        s.set_all_apps(
            (0..35)
                .map(|i| {
                    AppsLauncherItem::new(
                        i.to_string(),
                        format!("Utility App {i}"),
                        AppsLauncherCategory::Utilities,
                    )
                    .with_pinned(true)
                })
                .collect(),
        );
        let tiles = vec![
            Tile::Folder {
                name: "实用程序与工具".into(),
                members: (0..35).map(|i| i.to_string()).collect(),
            },
            Tile::App("0".into()),
        ];
        s.classic = Some(ClassicState::new(7, 5, tiles, None));
        s.set_reduce_motion(false);
        s.snap_open_settled();

        let mut rt = Runtime::new(s, launcher_view, size, Env::new(false, scale));
        rt.frame(0.0);

        // No blue top-right pin badge on Launchpad icons even when `is_pinned == true`.
        assert!(rt.presented("desktop-pinned-dot-0").is_none());
        assert!(rt.presented("apps-grid-pinned-dot-0").is_none());

        // Clicking folder tile expands it from its tile origin to Launchpad center and hides desktop icons.
        let (fx, fy) = rt.find("classic-desktop-folder-0").expect("folder tile");
        rt.pointer_down(fx, fy);
        rt.pointer_up(fx, fy);
        rt.frame(0.0);
        let origin = rt.state.classic.as_ref().unwrap().folder_origin_offset;
        assert!(
            origin[0].hypot(origin[1]) > 50.0,
            "folder should animate from its off-center desktop tile position, got {origin:?}"
        );
        let mut t = 0.0;
        let mut tx = rune::Tx::default();
        for _ in 0..90 {
            t += 1.0 / 60.0;
            launcher_poll(&mut rt.state, t, &mut tx);
            rt.frame(1.0 / 60.0);
        }
        let c_ref = rt.state.classic.as_ref().unwrap();
        assert_eq!(c_ref.grid_live_opacity.get(), 0.0, "other desktop icons must hide while folder is open");
        assert!(rt.presented("classic-folder-panel").is_some());
        assert!(rt.presented("classic-folder-scrollbar").is_some());

        // Verify 7-column layout & vertical scroll down reveals row 5 (index 28..35).
        let fl = gestures::Grid::folder_layout(size, c_ref, 35, false);
        assert_eq!(fl.grid.columns, 7);
        assert_eq!(fl.grid.rows, 4);
        let (x0, y0) = rt.find("classic-folder-0").expect("col 0 row 0");
        let (x1, _y1) = rt.find("classic-folder-1").expect("col 1 row 0");
        assert!(x1 > x0 + 60.0);

        // Clicking folder title must NOT dismiss folder.
        let (tx_pos, ty_pos) = rt.find("classic-folder-name").expect("folder title");
        rt.pointer_down(tx_pos, ty_pos);
        rt.pointer_up(tx_pos, ty_pos);
        rt.frame(0.02);
        assert!(rt.state.classic.as_ref().unwrap().folder.is_some());

        // Wheel scroll down smoothly advances folder_scroll.y to reveal row 5.
        rt.update(|st, tx| {
            gestures::wheel(st, -180.0, 1.0, size, tx);
        });
        for _ in 0..60 {
            t += 1.0 / 60.0;
            launcher_poll(&mut rt.state, t, &mut tx);
            rt.frame(1.0 / 60.0);
        }
        assert!(
            rt.state.classic.as_ref().unwrap().folder_scroll.y > 40.0,
            "wheel scrolling must scroll >4-row folder vertically"
        );
        assert!(rt.presented("classic-folder-34").is_some());

        // Clicking the empty gap between icon 0 and icon 1 inside the folder shrinks the folder back!
        let gap_x = (x0 + x1) * 0.5;
        rt.pointer_down(gap_x, y0);
        rt.pointer_up(gap_x, y0);
        rt.frame(0.02);
        assert!(
            rt.state.classic.as_ref().unwrap().folder.is_none(),
            "clicking gap between folder icons must shrink/close the folder"
        );
        for _ in 0..90 {
            t += 1.0 / 60.0;
            launcher_poll(&mut rt.state, t, &mut tx);
            rt.frame(1.0 / 60.0);
        }
        assert!(
            (rt.state.classic.as_ref().unwrap().grid_live_opacity.get() - 1.0).abs() < 1e-3,
            "desktop icons must reappear after folder shrinks back"
        );
    }

    // Fast Launchpad open & close animation lifecycle (and mid-close reopen reversal).
    let mut s = fixture();
    s.set_reduce_motion(false);
    let close_done = Arc::new(AtomicUsize::new(0));
    let close_done_cb = Arc::clone(&close_done);
    let last_prog = Arc::new(Mutex::new(0.0f32));
    let last_prog_cb = Arc::clone(&last_prog);
    s.callbacks.on_close_animation_complete = Some(Arc::new(move || {
        close_done_cb.fetch_add(1, Ordering::SeqCst);
    }));
    s.callbacks.on_open_progress = Some(Arc::new(move |p| {
        *last_prog_cb.lock().unwrap() = p;
    }));
    s.reset_for_open();
    s.arm_classic_fast_enter();
    let mut tx = rune::Tx::default();
    let mut t = 0.0;
    for _ in 0..60 {
        t += 1.0 / 60.0;
        launcher_poll(&mut s, t, &mut tx);
    }
    assert!(s.open_anim.settled && (s.enter_opacity.get() - 1.0).abs() < 1e-3);
    assert!((*last_prog.lock().unwrap() - 1.0).abs() < 1e-3);

    // Mid-close reopen reverses cleanly without firing close completion.
    assert!(s.begin_close_animation());
    t += 1.0 / 60.0;
    launcher_poll(&mut s, t, &mut tx);
    assert!(s.closing && s.enter_opacity.get() < 1.0);
    s.resume_open_from_closing();
    for _ in 0..60 {
        t += 1.0 / 60.0;
        launcher_poll(&mut s, t, &mut tx);
    }
    assert_eq!(close_done.load(Ordering::SeqCst), 0);
    assert!((s.enter_opacity.get() - 1.0).abs() < 1e-3);

    // Full fast close completes and fires `on_close_animation_complete`.
    assert!(s.begin_close_animation());
    for _ in 0..60 {
        t += 1.0 / 60.0;
        launcher_poll(&mut s, t, &mut tx);
        if close_done.load(Ordering::SeqCst) > 0 {
            break;
        }
    }
    assert_eq!(close_done.load(Ordering::SeqCst), 1);
    assert!(!s.is_open && !s.closing && s.enter_opacity.get() <= 0.001);
}

#[test]
fn fullscreen_launchpad_folder_panel_never_uses_external_desktop_lens_passthrough() {
    use super::view::{LaunchpadGlassRole, configure_launchpad_liquid_spec};
    use crate::surface_material::{GlobalSurfaceStyle, SurfaceMaterial};

    // Launchpad defaults to native icons (no forced squircle mask), matching Dock's default.
    assert!(!AppsLauncherState::default().icon_tiles);

    for dark in [true, false] {
        for tinted in [true, false] {
            let style = GlobalSurfaceStyle::default().with_tinted(tinted);
            for role in [
                LaunchpadGlassRole::SearchBar,
                LaunchpadGlassRole::FolderTile,
                LaunchpadGlassRole::FolderPanel,
            ] {
                let mut spec = SurfaceMaterial::card(style, dark, false).liquid_glass_spec();
                configure_launchpad_liquid_spec(&mut spec, dark, role);
                assert!(
                    !spec.lip_bezel,
                    "fullscreen Launchpad {role:?} (dark={dark}, tinted={tinted}) must keep lip_bezel=false so OpticalPass never bypasses the Launchpad backdrop with raw desktop capture"
                );
                if role == LaunchpadGlassRole::FolderPanel {
                    assert!(spec.frost_radius >= 12.0);
                    assert!(spec.physical.expect("physical params").frost_mix > 0.0);
                } else {
                    assert_eq!(spec.frost_radius, 0.0);
                }
            }
        }
    }
}

#[test]
fn light_launchpad_folder_tile_and_panel_share_stable_light_glass_fill() {
    use super::view::{LaunchpadGlassRole, configure_launchpad_liquid_spec};
    use crate::colors::launchpad_folder_dim_alpha;
    use crate::surface_material::{GlobalSurfaceStyle, SurfaceMaterial};

    assert!(
        launchpad_folder_dim_alpha(false) <= 0.08,
        "Light Launchpad folder veil must stay subtle so opening a folder never darkens the surface"
    );
    for tinted in [true, false] {
        let style = GlobalSurfaceStyle::default().with_tinted(tinted);
        let mut tile_spec = SurfaceMaterial::card(style, false, false).liquid_glass_spec();
        let mut panel_spec = SurfaceMaterial::card(style, false, false).liquid_glass_spec();
        configure_launchpad_liquid_spec(&mut tile_spec, false, LaunchpadGlassRole::FolderTile);
        configure_launchpad_liquid_spec(&mut panel_spec, false, LaunchpadGlassRole::FolderPanel);
        assert_eq!(
            tile_spec.base_fills, panel_spec.base_fills,
            "Light Launchpad closed FolderTile and expanded FolderPanel must use identical glass base fills (tinted={tinted})"
        );
        assert_eq!(
            tile_spec.base_fills[0].1,
            macos_optical::FigmaBlendMode::Normal,
            "Light Launchpad folders must use luminous Normal white glass fill rather than downward-darkening Luminosity"
        );
        assert!(tile_spec.base_fills[0].0[3] >= 0.30);
        assert_eq!(panel_spec.physical.expect("physical").tint_alpha, 0.0);
    }

    let mut classic = ClassicState::new(
        7,
        5,
        vec![Tile::Folder {
            name: "Tools".into(),
            members: vec!["a".into(), "b".into()],
        }],
        None,
    );
    classic.open_folder_with_motion(0, false);
    classic.folder_anim.pos = 0.55;
    classic.sync_folder_live(false);
    assert!(
        (classic.folder_backdrop_live_opacity.get() - classic.folder_live_opacity.get()).abs()
            < 1e-4,
        "backdrop veil opacity must stay locked to folder_live_opacity to avoid trailing color shift"
    );
}
