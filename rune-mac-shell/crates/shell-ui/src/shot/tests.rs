//! Unit and Rune layout tests for `shell-ui::shot`.

use rune::{Env, Runtime, TextEdit};

use crate::i18n::UiLocale;

use super::{
    SHOT_PRIMARY_TOOLBAR_H_DIP, SHOT_PRIMARY_TOOLBAR_W_DIP, SHOT_SECONDARY_TOOLBAR_H_DIP,
    SHOT_VIEWPORT_MARGIN_DIP, ShotHistoryItemView, ShotHistoryState, ShotHudRipple,
    ShotOcrLineView, ShotOverlayState, ShotPhase, ShotPinState, ShotRecordAudio,
    ShotRecordCallbacks, ShotRecordHudState, ShotRecordState, ShotRectDip, ShotStitchState,
    ShotToolKind, ShotToolbarTooltip, compute_loupe_placement, compute_toolbar_placement,
    shot_copy, shot_history_view, shot_overlay_view, shot_pin_view, shot_record_hud_view,
    shot_record_view, shot_stitch_view,
};

#[test]
fn toolbar_placement_prefers_below_selection_and_clamps_horizontal() {
    let sel = ShotRectDip::new(300.0, 200.0, 600.0, 320.0);
    let p = compute_toolbar_placement(
        sel,
        1920.0,
        1080.0,
        SHOT_PRIMARY_TOOLBAR_W_DIP,
        SHOT_PRIMARY_TOOLBAR_H_DIP,
        SHOT_SECONDARY_TOOLBAR_H_DIP,
        true,
    );
    assert!(!p.placed_above);
    assert!(!p.inside_fallback);
    assert!(p.primary_y > sel.bottom());
    assert!(p.secondary_y > p.primary_y);
    assert!(p.primary_x >= SHOT_VIEWPORT_MARGIN_DIP);
    assert!(p.primary_x + SHOT_PRIMARY_TOOLBAR_W_DIP <= 1920.0 - SHOT_VIEWPORT_MARGIN_DIP + 0.01);

    // Narrow selection at far left edge must clamp to left margin.
    let left_sel = ShotRectDip::new(4.0, 200.0, 80.0, 100.0);
    let p_left = compute_toolbar_placement(
        left_sel,
        1280.0,
        720.0,
        SHOT_PRIMARY_TOOLBAR_W_DIP,
        SHOT_PRIMARY_TOOLBAR_H_DIP,
        SHOT_SECONDARY_TOOLBAR_H_DIP,
        true,
    );
    assert!((p_left.primary_x - SHOT_VIEWPORT_MARGIN_DIP).abs() < 0.01);
}

#[test]
fn toolbar_placement_flips_above_near_bottom_and_falls_back_inside_for_fullscreen() {
    let bottom_sel = ShotRectDip::new(400.0, 740.0, 620.0, 310.0);
    let p_above = compute_toolbar_placement(
        bottom_sel,
        1920.0,
        1080.0,
        SHOT_PRIMARY_TOOLBAR_W_DIP,
        SHOT_PRIMARY_TOOLBAR_H_DIP,
        SHOT_SECONDARY_TOOLBAR_H_DIP,
        true,
    );
    assert!(p_above.placed_above);
    assert!(!p_above.inside_fallback);
    assert!(p_above.primary_y + SHOT_PRIMARY_TOOLBAR_H_DIP < bottom_sel.y);
    assert!(p_above.secondary_y < p_above.primary_y);
    assert!(p_above.secondary_y >= SHOT_VIEWPORT_MARGIN_DIP);

    // Fullscreen selection leaves insufficient space above and below -> inside bottom fallback.
    let full_sel = ShotRectDip::new(0.0, 0.0, 1920.0, 1080.0);
    let p_in = compute_toolbar_placement(
        full_sel,
        1920.0,
        1080.0,
        SHOT_PRIMARY_TOOLBAR_W_DIP,
        SHOT_PRIMARY_TOOLBAR_H_DIP,
        SHOT_SECONDARY_TOOLBAR_H_DIP,
        true,
    );
    assert!(p_in.inside_fallback);
    assert!(!p_in.placed_above);
    assert!(p_in.primary_y >= SHOT_VIEWPORT_MARGIN_DIP);
    assert!(p_in.secondary_y + SHOT_SECONDARY_TOOLBAR_H_DIP <= 1080.0 - SHOT_VIEWPORT_MARGIN_DIP + 0.01);

    // Single-tier bar fits below where two-tier bar would need flipping.
    let tight_sel = ShotRectDip::new(300.0, 500.0, 600.0, 505.0);
    let p_one = compute_toolbar_placement(
        tight_sel,
        1920.0,
        1080.0,
        SHOT_PRIMARY_TOOLBAR_W_DIP,
        SHOT_PRIMARY_TOOLBAR_H_DIP,
        SHOT_SECONDARY_TOOLBAR_H_DIP,
        false,
    );
    assert!(!p_one.placed_above);
    assert!(!p_one.inside_fallback);
}

#[test]
fn loupe_placement_mirrors_at_right_and_bottom_edges() {
    let (lw, lh) = (152.0, 192.0);
    let (vw, vh) = (1280.0, 720.0);

    let (x1, y1) = compute_loupe_placement(120.0, 140.0, vw, vh, lw, lh);
    assert!(x1 > 120.0 && y1 > 140.0);

    let (x2, y2) = compute_loupe_placement(1260.0, 700.0, vw, vh, lw, lh);
    assert!(x2 + lw <= vw - SHOT_VIEWPORT_MARGIN_DIP + 0.01);
    assert!(y2 + lh <= vh - SHOT_VIEWPORT_MARGIN_DIP + 0.01);
    assert!(x2 < 1260.0 && y2 < 700.0);

    let (x3, y3) = compute_loupe_placement(0.0, 0.0, 100.0, 100.0, lw, lh);
    assert!((x3 - SHOT_VIEWPORT_MARGIN_DIP).abs() < 0.01);
    assert!((y3 - SHOT_VIEWPORT_MARGIN_DIP).abs() < 0.01);
}

#[test]
fn all_four_locales_provide_clean_plain_copy() {
    for &loc in UiLocale::ALL {
        let c = shot_copy(loc);
        for s in [
            c.tool_rectangle,
            c.tool_mosaic,
            c.action_ocr,
            c.action_pin,
            c.ocr_copy_all,
            c.ocr_open_lang_settings,
            c.history_title,
            c.loupe_copy_hint,
        ] {
            assert!(!s.is_empty());
            assert!(!s.contains("DIP"));
            assert!(!s.contains("::"));
        }
    }
}

#[test]
fn overlay_pin_and_history_views_layout_cleanly_across_three_states() {
    for (dark, rt_flag) in [(true, false), (false, false), (true, true)] {
        let mut st = ShotOverlayState {
            phase: ShotPhase::OcrOverlay,
            viewport_w_dip: 1280.0,
            viewport_h_dip: 720.0,
            dpi_scale: 1.5,
            theme_dark: dark,
            reduce_transparency: rt_flag,
            locale: UiLocale::ZhCn,
            selection: Some(ShotRectDip::new(180.0, 120.0, 560.0, 340.0)),
            active_tool: ShotToolKind::Rectangle,
            can_undo: true,
            can_redo: false,
            ..ShotOverlayState::default()
        };
        st.loupe.visible = true;
        st.loupe.cursor_x_dip = 420.0;
        st.loupe.cursor_y_dip = 260.0;
        st.loupe.hex_label = "#0A84FF".into();
        st.loupe.rgb_label = "RGB(10, 132, 255)".into();
        st.ocr.language_tag = "zh-Hans".into();
        st.ocr.full_text = "NanoShot OCR".into();
        st.ocr.text_edit = TextEdit::new("NanoShot OCR");
        st.ocr.lines.push(ShotOcrLineView {
            text: "NanoShot OCR".into(),
            translated_text: Some("NanoShot 翻译".into()),
            x_dip: 24.0,
            y_dip: 30.0,
            width_dip: 180.0,
            height_dip: 24.0,
        });
        st.ocr.show_translation = true;
        st.ocr.translated_text = "NanoShot 翻译".into();
        st.ruler_enabled = true;
        st.cursor_dip = Some((420.0, 260.0));
        st.hovered_tooltip = Some(ShotToolbarTooltip {
            label: "矩形 (1)".into(),
            anchor_x_in_bar: 25.0,
        });
        st.color_picker_open = true;
        st.color_history_hex = vec!["#0A84FF".into(), "#FF3B30".into()];

        let mut runtime = Runtime::new(
            st,
            |s, _| shot_overlay_view(s),
            (1280.0, 720.0),
            Env::new(dark, 1.5),
        );
        runtime.frame(0.0);
        let keys: Vec<String> = runtime
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .collect();
        assert!(keys.iter().any(|k| k == "shot-dim-top"));
        assert!(keys.iter().any(|k| k == "shot-handle-7"));
        assert!(keys.iter().any(|k| k == "shot-toolbar-primary"));
        assert!(keys.iter().any(|k| k == "shot-toolbar-secondary"));
        assert!(keys.iter().any(|k| k == "shot-toolbar-tooltip"));
        assert!(keys.iter().any(|k| k == "shot-color-picker-popover"));
        assert!(keys.iter().any(|k| k == "shot-pixel-ruler-layer"));
        assert!(!keys.iter().any(|k| k == "shot-shortcut-hint-card"));
        assert!(keys.iter().any(|k| k == "shot-ocr-panel"));
        assert!(keys.iter().any(|k| k == "shot-ocr-translation-box"));
        assert!(keys.iter().any(|k| k == "shot-loupe-card"));

        let sel_hint_st = ShotOverlayState {
            phase: ShotPhase::Selecting,
            viewport_w_dip: 1280.0,
            viewport_h_dip: 720.0,
            theme_dark: dark,
            reduce_transparency: rt_flag,
            show_shortcut_hints: true,
            ..ShotOverlayState::default()
        };
        let mut hint_rt = Runtime::new(
            sel_hint_st,
            |s, _| shot_overlay_view(s),
            (1280.0, 720.0),
            Env::new(dark, 1.5),
        );
        hint_rt.frame(0.0);
        assert!(
            hint_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-shortcut-hint-card"))
        );

        let stitch = ShotStitchState {
            output_width: 800,
            output_height: 2400,
            frame_count: 5,
            theme_dark: dark,
            reduce_transparency: rt_flag,
            ..ShotStitchState::default()
        };
        let mut stitch_rt = Runtime::new(
            stitch,
            |s, _| shot_stitch_view(s),
            (300.0, 460.0),
            Env::new(dark, 1.5),
        );
        stitch_rt.frame(0.0);
        assert!(
            stitch_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-stitch-panel"))
        );

        let rec = ShotRecordState {
            recording: true,
            elapsed_secs: 12.5,
            region_w: 960,
            region_h: 540,
            theme_dark: dark,
            reduce_transparency: rt_flag,
            ..ShotRecordState::default()
        };
        let mut rec_rt = Runtime::new(
            rec,
            |s, _| shot_record_view(s),
            (640.0, 80.0),
            Env::new(dark, 1.5),
        );
        rec_rt.frame(0.0);
        assert!(
            rec_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-record-bar"))
        );

        let hud = ShotRecordHudState {
            width_dip: 640.0,
            height_dip: 360.0,
            key_badges: vec!["Ctrl".into(), "S".into()],
            ripples: vec![ShotHudRipple {
                x_dip: 160.0,
                y_dip: 120.0,
                progress: 0.4,
                is_right: false,
            }],
            theme_dark: dark,
            reduce_transparency: rt_flag,
        };
        let mut hud_rt = Runtime::new(
            hud,
            |s, _| shot_record_hud_view(s),
            (640.0, 360.0),
            Env::new(dark, 1.5),
        );
        hud_rt.frame(0.0);
        assert!(
            hud_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-hud-keycaps"))
        );

        let pin = ShotPinState {
            width_dip: 320.0,
            height_dip: 200.0,
            zoom_percent: 125,
            opacity_percent: 85,
            hovered: true,
            hud_text: Some("125%".into()),
            menu_open: true,
            theme_dark: dark,
            reduce_transparency: rt_flag,
            ..ShotPinState::default()
        };
        let mut pin_rt = Runtime::new(
            pin,
            |s, _| shot_pin_view(s),
            (360.0, 240.0),
            Env::new(dark, 1.5),
        );
        pin_rt.frame(0.0);
        assert!(
            pin_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-pin-hover-toolbar"))
        );
        assert!(
            pin_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-pin-hud"))
        );

        let mut hist = ShotHistoryState {
            theme_dark: dark,
            reduce_transparency: rt_flag,
            expanded_ids: vec!["cap-1".into()],
            menu_target_id: Some("cap-1".into()),
            menu_pos_dip: (120.0, 80.0),
            panel_width_dip: 304.0,
            panel_height_dip: 640.0,
            ..ShotHistoryState::default()
        };
        hist.items.push(ShotHistoryItemView {
            id: "cap-1".into(),
            source_app: "VS Code".into(),
            timestamp_label: "14:20".into(),
            resolution_label: "1280 × 720".into(),
            annotated_children: vec![ShotHistoryItemView {
                id: "ann-1".into(),
                parent_id: Some("cap-1".into()),
                source_app: "VS Code".into(),
                timestamp_label: "14:22".into(),
                resolution_label: "1280 × 720".into(),
                annotation_count: 3,
                is_annotated_image: true,
                ..ShotHistoryItemView::default()
            }],
            ..ShotHistoryItemView::default()
        });
        let mut hist_rt = Runtime::new(
            hist,
            |s, _| shot_history_view(s),
            (304.0, 640.0),
            Env::new(dark, 1.5),
        );
        hist_rt.frame(0.0);
        assert!(
            hist_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-hist-row-cap-1"))
        );
        assert!(
            hist_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-hist-more-cap-1"))
        );
        assert!(
            hist_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-hist-nested-ann-1"))
        );
        assert!(
            hist_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-history-context-menu"))
        );

        // Flat mode renders annotated images directly without nested drawers.
        let mut flat_hist = ShotHistoryState {
            show_annotated_directly: true,
            theme_dark: dark,
            reduce_transparency: rt_flag,
            ..ShotHistoryState::default()
        };
        flat_hist.items.push(ShotHistoryItemView {
            id: "ann-2".into(),
            parent_id: Some("cap-1".into()),
            source_app: "Figma".into(),
            timestamp_label: "14:25".into(),
            resolution_label: "1440 × 900".into(),
            annotation_count: 2,
            is_annotated_image: true,
            ..ShotHistoryItemView::default()
        });
        let mut flat_rt = Runtime::new(
            flat_hist,
            |s, _| shot_history_view(s),
            (304.0, 640.0),
            Env::new(dark, 1.5),
        );
        flat_rt.frame(0.0);
        assert!(
            flat_rt
                .elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-hist-flat-badge-ann-2"))
        );
    }
}

#[test]
fn snap_window_highlight_uses_transparent_fill_blue_border_and_outer_dim_mask() {
    for &(dark, rt_flag) in &[(false, false), (true, false), (true, true)] {
        let pal = crate::colors::shot_palette(dark, rt_flag);
        assert_eq!(
            pal.snap_fill.a, 0.0,
            "snapped window interior must remain transparent without blue tint"
        );
        assert!(pal.snap_border.a > 0.9, "snapped window border must stay crisp blue");
    }

    let snap_state = ShotOverlayState {
        phase: ShotPhase::Selecting,
        viewport_w_dip: 1280.0,
        viewport_h_dip: 720.0,
        snap_rect: Some(ShotRectDip::new(200.0, 120.0, 640.0, 420.0)),
        snap_window_title: "VS Code".into(),
        ..ShotOverlayState::default()
    };
    let mut rt = Runtime::new(
        snap_state,
        |s, _| shot_overlay_view(s),
        (1280.0, 720.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("shot-snap-frame"))
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("shot-dim-top"))
    );
    assert!(
        rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("shot-dim-bottom"))
    );
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("shot-toolbar-primary")),
        "toolbar must not appear before selection is finalized"
    );
}

#[test]
fn pin_hover_toolbar_does_not_flicker_and_accepts_clicks() {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let copy_clicks = Arc::new(AtomicUsize::new(0));
    let copy_counter = Arc::clone(&copy_clicks);
    let mut state = ShotPinState {
        width_dip: 360.0,
        height_dip: 240.0,
        ..ShotPinState::default()
    };
    state.callbacks.on_copy = Some(Arc::new(move || {
        copy_counter.fetch_add(1, Ordering::SeqCst);
    }));

    let mut rt = Runtime::new(
        state,
        |s, _| shot_pin_view(s),
        (360.0, 240.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("shot-pin-hover-toolbar")),
        "hover toolbar starts hidden"
    );

    // Move pointer into pin body -> hover toolbar appears.
    rt.pointer_move(180.0, 140.0);
    rt.frame(0.016);
    let copy_btn = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("shot-pin-btn-copy"))
        .expect("shot-pin-btn-copy should appear on pin hover");

    // Move pointer directly onto the top toolbar button and step multiple frames:
    // the toolbar must remain visible with zero hover ping-pong flicker.
    let bx = copy_btn.rect[0] + copy_btn.rect[2] * 0.5;
    let by = copy_btn.rect[1] + copy_btn.rect[3] * 0.5;
    for _ in 0..5 {
        rt.pointer_move(bx, by);
        rt.frame(0.016);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("shot-pin-hover-toolbar")),
            "hover toolbar must stay visible without flickering while pointer hovers toolbar buttons"
        );
    }

    // Click the toolbar button and confirm the callback fires reliably.
    rt.pointer_down(bx, by);
    rt.frame(0.016);
    rt.pointer_up(bx, by);
    rt.frame(0.016);
    assert_eq!(copy_clicks.load(Ordering::SeqCst), 1);

    // Leaving the pin window hides the hover toolbar cleanly.
    rt.pointer_leave();
    rt.frame(0.016);
    rt.frame(0.5);
    assert!(
        !rt.state.hovered && !rt.state.bar_hovered,
        "pointer_leave must clear hover flags (hovered={}, bar_hovered={})",
        rt.state.hovered,
        rt.state.bar_hovered
    );
    assert!(
        !rt.elements()
            .iter()
            .any(|e| e.key.as_deref() == Some("shot-pin-hover-toolbar")),
        "hover toolbar hides once pointer leaves the pin window"
    );
}

#[test]
fn stitch_view_preserves_dim_mask_selection_frame_and_renders_pure_auto_growing_preview() {
    let sel = ShotRectDip::new(160.0, 100.0, 480.0, 320.0);
    let st = ShotStitchState {
        frame_count: 4,
        output_width: 800,
        output_height: 1800,
        viewport_w_dip: 1280.0,
        viewport_h_dip: 720.0,
        selection_dip: Some(sel),
        use_external_backdrop: false,
        ..ShotStitchState::default()
    };
    let mut rt = Runtime::new(
        st,
        |s, _| shot_stitch_view(s),
        (1280.0, 720.0),
        Env::new(true, 1.5),
    );
    rt.frame(0.0);
    let keys: Vec<String> = rt
        .elements()
        .into_iter()
        .filter_map(|e| e.key)
        .collect();
    assert!(keys.iter().any(|k| k == "shot-stitch-panel"));
    assert!(keys.iter().any(|k| k == "shot-stitch-dim-top"));
    assert!(keys.iter().any(|k| k == "shot-stitch-dim-bottom"));
    assert!(keys.iter().any(|k| k == "shot-stitch-selection-border"));
    assert!(keys.iter().any(|k| k == "shot-stitch-preview"));
    assert!(
        !keys.iter().any(|k| k == "shot-stitch-header"),
        "stitch preview must not render a container header"
    );
    assert!(
        !keys.iter().any(|k| k == "shot-stitch-actions"),
        "stitch preview must not render a bottom action/text container"
    );
    assert!(
        !keys.iter().any(|k| k == "shot-stitch-dir-horizontal"),
        "horizontal scroll stitch must not be offered"
    );
}

#[test]
fn record_bar_stop_and_cancel_buttons_stay_within_bounds_and_dispatch_callbacks() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;

    for locale in [UiLocale::ZhCn, UiLocale::EnUs] {
        let stop_hits = Arc::new(AtomicUsize::new(0));
        let cancel_hits = Arc::new(AtomicUsize::new(0));
        let sh = Arc::clone(&stop_hits);
        let ch = Arc::clone(&cancel_hits);
        let rec = ShotRecordState {
            recording: true,
            paused: false,
            elapsed_secs: 42.0,
            audio: ShotRecordAudio::Both,
            include_cursor: true,
            show_hud: true,
            region_w: 1920,
            region_h: 1080,
            locale,
            callbacks: ShotRecordCallbacks {
                on_start_or_stop: Some(Arc::new(move || {
                    sh.fetch_add(1, Ordering::SeqCst);
                })),
                on_cancel: Some(Arc::new(move || {
                    ch.fetch_add(1, Ordering::SeqCst);
                })),
                ..ShotRecordCallbacks::default()
            },
            ..ShotRecordState::default()
        };
        let mut rt = Runtime::new(
            rec,
            |s, _| rune::el().w(680.0).h(74.0).center().child(shot_record_view(s)),
            (680.0, 74.0),
            Env::new(true, 1.5),
        );
        rt.frame(0.0);

        let stop_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("shot-rec-start-stop"))
            .expect("stop button must render");
        let cancel_el = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("shot-rec-cancel"))
            .expect("cancel button must render");

        assert!(
            stop_el.rect[0] >= 0.0 && stop_el.rect[0] + stop_el.rect[2] <= 680.0,
            "stop button {:?} must fit inside 680 DIP host width for {locale:?}",
            stop_el.rect
        );
        assert!(
            cancel_el.rect[0] >= 0.0 && cancel_el.rect[0] + cancel_el.rect[2] <= 680.0,
            "cancel button {:?} must fit inside 680 DIP host width for {locale:?}",
            cancel_el.rect
        );

        let sx = stop_el.rect[0] + stop_el.rect[2] * 0.5;
        let sy = stop_el.rect[1] + stop_el.rect[3] * 0.5;
        rt.pointer_move(sx, sy);
        rt.frame(0.016);
        rt.pointer_down(sx, sy);
        rt.frame(0.016);
        rt.pointer_up(sx, sy);
        rt.frame(0.016);
        assert_eq!(stop_hits.load(Ordering::SeqCst), 1);

        let cx = cancel_el.rect[0] + cancel_el.rect[2] * 0.5;
        let cy = cancel_el.rect[1] + cancel_el.rect[3] * 0.5;
        rt.pointer_move(cx, cy);
        rt.frame(0.016);
        rt.pointer_down(cx, cy);
        rt.frame(0.016);
        rt.pointer_up(cx, cy);
        rt.frame(0.016);
        assert_eq!(cancel_hits.load(Ordering::SeqCst), 1);
    }
}

#[test]
fn shot_history_follows_global_surface_style_and_omits_header_divider() {
    use crate::surface_material::GlobalSurfaceStyle;

    let styles = [
        GlobalSurfaceStyle::from_flags(false, false, 25),
        GlobalSurfaceStyle::from_flags(false, true, 25),
        GlobalSurfaceStyle::from_flags(true, true, 40),
    ];

    for style in styles {
        for &(dark, rt_flag) in &[(false, false), (true, false), (true, true)] {
            let mut state = ShotHistoryState {
                theme_dark: dark,
                reduce_transparency: rt_flag,
                panel_width_dip: 304.0,
                panel_height_dip: 480.0,
                use_external_backdrop: false,
                ..ShotHistoryState::default()
            };
            state.set_surface_style(style);
            state.items.push(ShotHistoryItemView {
                id: "cap-glass".into(),
                source_app: "Dimo".into(),
                timestamp_label: "刚刚".into(),
                resolution_label: "1280 × 720".into(),
                ..ShotHistoryItemView::default()
            });

            let mut rt = Runtime::new(
                state,
                |s, _| shot_history_view(s),
                (304.0, 480.0),
                Env::new(dark, 1.5),
            );
            rt.frame(0.0);

            let elements = rt.elements();
            assert!(
                elements
                    .iter()
                    .any(|e| e.key.as_deref() == Some("shot-history-panel")),
                "outer history panel shell must mount"
            );
            assert!(
                elements
                    .iter()
                    .any(|e| e.key.as_deref() == Some("shot-history-content-clip")),
                "inner rounded clip container must mount separately from glass shell"
            );
            let header = elements
                .iter()
                .find(|e| e.key.as_deref() == Some("shot-history-header"))
                .expect("history header must mount");
            let has_header_divider = elements.iter().any(|e| {
                (e.rect[3] - 1.0).abs() < 0.25
                    && e.rect[2] > 200.0
                    && (e.rect[1] - (header.rect[1] + header.rect[3])).abs() < 3.0
            });
            assert!(
                !has_header_divider,
                "horizontal 1px divider below history header must be removed"
            );
        }
    }
}
