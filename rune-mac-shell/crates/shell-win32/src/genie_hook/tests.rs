use super::*;

#[test]
fn snapshot_cache_enforces_lru_and_wic_disk_roundtrip() {
    let dir = std::env::temp_dir().join(format!(
        "rune_genie_cache_test_{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);

    let mut cache = GenieSnapshotCache::new(2, 1024, Some(dir.clone()));
    let mk_snap = |b: u8| WindowBgraSnapshot {
        bgra: [b, 128, 200, 255].repeat(16),
        width: 4,
        height: 4,
        x_px: 100,
        y_px: 120,
        w_px: 800,
        h_px: 600,
        pid: 4242,
        is_maximized: false,
        seq: 0,
        normal_rect_px: None,
    };

    // Pre-capture stays in RAM without flushing PNG until promoted.
    cache.insert_pre_capture(202, mk_snap(55));
    assert!(cache.promote_to_minimized(202).is_some());
    cache.remove(202);

    cache.insert(101, mk_snap(10));
    cache.insert(102, mk_snap(20));
    cache.insert(103, mk_snap(30));

    // In-memory LRU cap = 2 keeps newest two in RAM while older entry spills cleanly to WIC PNG disk.
    assert_eq!(cache.len(), 2);
    assert!(cache.lookup(103).is_some());
    let reloaded = cache.lookup(101).expect("disk WIC fallback reloads evicted hwnd");
    assert_eq!(reloaded.width, 4);
    assert_eq!(reloaded.height, 4);
    assert_eq!(reloaded.bgra[3], 255);
    assert_eq!(reloaded.bgra[0], 10);

    assert_eq!(query_window_restore_rect(0), None);

    cache.remove(101);
    cache.remove(102);
    cache.remove(103);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bgra_rgba_conversions_preserve_channels_and_set_opaque_alpha() {
    let bgra = [10u8, 20, 30, 0, 5, 6, 7, 128];
    let rgba = bgra_to_rgba_bytes(&bgra);
    assert_eq!(rgba, [30u8, 20, 10, 0, 7, 6, 5, 128]);
    let back = rgba_to_bgra_opaque(&rgba);
    assert_eq!(back, [10u8, 20, 30, 255, 5, 6, 7, 255]);
}

#[test]
fn print_window_crop_strips_dwm_invisible_frame_borders() {
    let raw = RECT {
        left: 535,
        top: 140,
        right: 1757,
        bottom: 951,
    };
    let vis = RECT {
        left: 546,
        top: 140,
        right: 1746,
        bottom: 940,
    };
    let (cx, cy, vw, vh) = compute_print_window_crop(raw, vis).expect("valid crop");
    assert_eq!((cx, cy), (11, 0));
    assert_eq!((vw, vh), (1200, 800));
}

#[test]
fn downscale_bgra_to_rgba_thumbnail_preserves_aspect_swizzles_and_reads_cache_preview() {
    // 1920x1080 wide snapshot -> fits <= 220x140 at 220x124 with BGRA(40, 120, 200) -> RGBA(200, 120, 40, 255).
    let wide_snap = WindowBgraSnapshot {
        bgra: [40u8, 120, 200, 0].repeat(1920 * 1080),
        width: 1920,
        height: 1080,
        x_px: 0,
        y_px: 0,
        w_px: 1920,
        h_px: 1080,
        pid: 0,
        is_maximized: false,
        seq: 1,
        normal_rect_px: None,
    };
    let (tw, th, rgba) =
        downscale_bgra_to_rgba_thumbnail(&wide_snap, 220, 140).expect("wide thumbnail");
    assert_eq!((tw, th), (220, 124));
    assert_eq!(rgba.len(), (tw * th * 4) as usize);
    assert_eq!(&rgba[0..4], &[200, 120, 40, 255]);

    // Tall 600x1200 snapshot -> fits <= 220x140 at 70x140.
    let tall_snap = WindowBgraSnapshot {
        bgra: [10u8, 20, 30, 255].repeat(600 * 1200),
        width: 600,
        height: 1200,
        x_px: 0,
        y_px: 0,
        w_px: 600,
        h_px: 1200,
        pid: 0,
        is_maximized: false,
        seq: 2,
        normal_rect_px: None,
    };
    let (tw2, th2, _) =
        downscale_bgra_to_rgba_thumbnail(&tall_snap, 220, 140).expect("tall thumbnail");
    assert_eq!((tw2, th2), (70, 140));

    // Small 100x80 snapshot -> kept at exact 100x80 without upscaling, and read-only `load_preview` works.
    let small_snap = WindowBgraSnapshot {
        bgra: [15u8, 90, 220, 0].repeat(100 * 80),
        width: 100,
        height: 80,
        x_px: 10,
        y_px: 20,
        w_px: 100,
        h_px: 80,
        pid: 999999,
        is_maximized: false,
        seq: 3,
        normal_rect_px: None,
    };
    let mut cache = GenieSnapshotCache::new(4, 4 * 1024 * 1024, None);
    cache.insert_pre_capture(555, small_snap);
    let peeked = cache.load_preview(555).expect("read-only preview hit");
    let (sw, sh, srgba) =
        downscale_bgra_to_rgba_thumbnail(&peeked, 220, 140).expect("small thumbnail");
    assert_eq!((sw, sh), (100, 80));
    assert_eq!(&srgba[0..4], &[220, 90, 15, 255]);
}

#[test]
fn print_window_buffer_content_detection_rejects_zero_and_black_dx12_frames() {
    let raw_w = 100usize;
    let raw_h = 80usize;

    // 1. UIPI-blocked elevated window: untouched all-zero DIB buffer -> rejected.
    let zeros = vec![0u8; raw_w * raw_h * 4];
    assert!(!print_window_buffer_has_visible_content(
        &zeros, raw_w, 10, 10, 80, 60
    ));

    // 2. DX12 / GPUI DirectComposition black PrintWindow frame (opaque alpha=255, RGB=0) -> rejected.
    let opaque_black = [0u8, 0, 0, 255].repeat(raw_w * raw_h);
    assert!(!print_window_buffer_has_visible_content(
        &opaque_black,
        raw_w,
        10,
        10,
        80,
        60
    ));

    // 3. Near-black RGB (<16) or bright pixels strictly outside the crop rect -> rejected.
    let mut outside_only = [8u8, 10, 12, 255].repeat(raw_w * raw_h);
    for y in 0..10 {
        for x in 0..raw_w {
            let idx = (y * raw_w + x) * 4;
            outside_only[idx..idx + 4].copy_from_slice(&[240, 240, 240, 255]);
        }
    }
    assert!(!print_window_buffer_has_visible_content(
        &outside_only,
        raw_w,
        10,
        10,
        80,
        60
    ));

    // 4. Real UI content (> 1% lit pixels inside crop rect) -> accepted.
    let mut real_ui = opaque_black;
    for y in 20..35 {
        for x in 20..60 {
            let idx = (y * raw_w + x) * 4;
            real_ui[idx..idx + 4].copy_from_slice(&[64, 128, 220, 255]);
        }
    }
    assert!(print_window_buffer_has_visible_content(
        &real_ui, raw_w, 10, 10, 80, 60
    ));
}

#[test]
fn capture_screen_rect_bgra_grabs_opaque_desktop_pixels_and_respects_dimensions() {
    let _gui_serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let screen_dc = OwnedScreenDc::acquire().expect("acquire screen DC");

    // Paint a deterministic 128x96 BGRA source DIB (alpha=0) into a compatible memory DC so
    // both 1:1 BitBlt and HALFTONE StretchBlt work deterministically even in non-interactive
    // / headless CI window stations where `BitBlt` from `GetDC(None)` returns ERROR_INVALID_HANDLE.
    let src_dc = OwnedCompatDc::create_compatible(Some(screen_dc.0)).expect("src compat dc");
    let src_bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: 128,
            biHeight: -96,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut src_bits = std::ptr::null_mut();
    let src_bmp = OwnedHBitmap(
        unsafe {
            CreateDIBSection(
                Some(screen_dc.0),
                &src_bmi,
                DIB_RGB_COLORS,
                &mut src_bits,
                None,
                0,
            )
        }
        .expect("create source DIB"),
    );
    assert!(!src_bits.is_null());
    unsafe {
        let slice = std::slice::from_raw_parts_mut(src_bits as *mut u8, 128 * 96 * 4);
        for px in slice.as_chunks_mut::<4>().0 {
            px.copy_from_slice(&[40, 120, 200, 0]);
        }
        let _selected = SelectedGdiObject::select(&src_dc, src_bmp.0.into());
        let rect = RECT {
            left: 0,
            top: 0,
            right: 128,
            bottom: 96,
        };
        let exact = capture_dc_rect_bgra(src_dc.0, rect, 128, 96).expect("1:1 BitBlt capture");
        assert_eq!(exact.len(), 128 * 96 * 4);
        assert!(exact.as_chunks::<4>().0.iter().all(|px| *px == [40, 120, 200, 255]));

        let scaled = capture_dc_rect_bgra(src_dc.0, rect, 64, 48)
            .expect("HALFTONE StretchBlt capture");
        assert_eq!(scaled.len(), 64 * 48 * 4);
        assert!(scaled.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
        assert_eq!(&scaled[0..4], &[40, 120, 200, 255]);
    }

    // Live screen-DC path must never panic or leak GDI handles; if the current desktop permits
    // screen BitBlt, verify dimensions and stamped opaque alpha.
    if let Some(live) = capture_screen_rect_bgra(
        &screen_dc,
        RECT {
            left: 0,
            top: 0,
            right: 64,
            bottom: 48,
        },
        64,
        48,
    ) {
        assert_eq!(live.len(), 64 * 48 * 4);
        assert!(live.as_chunks::<4>().0.iter().all(|px| px[3] == 255));
    }
}

#[test]
fn genie_hook_worker_bypasses_all_captures_and_triggers_when_animations_disabled() {
    struct MockHookOps {
        hit_test_calls: usize,
        capture_calls: usize,
        up_check_calls: usize,
        eligible_root_calls: usize,
    }

    impl GenieHookWorkerOps for MockHookOps {
        fn hit_test_min_button_root(&mut self, _x: i32, _y: i32) -> Option<isize> {
            self.hit_test_calls += 1;
            Some(0x1234)
        }

        fn capture_bgra(&mut self, _hwnd: isize) -> Option<WindowBgraSnapshot> {
            self.capture_calls += 1;
            Some(WindowBgraSnapshot {
                bgra: vec![255; 16],
                width: 2,
                height: 2,
                x_px: 0,
                y_px: 0,
                w_px: 200,
                h_px: 100,
                pid: 42,
                is_maximized: false,
                seq: 1,
                normal_rect_px: None,
            })
        }

        fn is_min_button_or_iconic(&mut self, _hwnd: isize, _x: i32, _y: i32) -> bool {
            self.up_check_calls += 1;
            true
        }

        fn is_eligible_root(&mut self, _hwnd: isize) -> bool {
            self.eligible_root_calls += 1;
            true
        }
    }

    let disabled = Arc::new(AtomicBool::new(true));
    let mut core = GenieHookWorkerCore::new(Arc::clone(&disabled));
    let mut ops = MockHookOps {
        hit_test_calls: 0,
        capture_calls: 0,
        up_check_calls: 0,
        eligible_root_calls: 0,
    };
    let triggers = Arc::new(std::sync::Mutex::new(Vec::<isize>::new()));
    let triggers_cb = Arc::clone(&triggers);
    let on_min = move |t: GenieMinimizeTrigger| {
        triggers_cb.lock().unwrap().push(t.hwnd);
    };

    let t0 = Instant::now();
    // 1. While animations_disabled == true: Down, Up, and WinEventMinimizeStart perform ZERO
    //    hit-tests, ZERO PrintWindow/BitBlt captures, and ZERO overlay triggers.
    assert!(core.handle_event(HookMouseEvent::Down(100, 12), t0, &mut ops, &on_min));
    assert!(core.handle_event(HookMouseEvent::Up(100, 12), t0, &mut ops, &on_min));
    assert!(core.handle_event(
        HookMouseEvent::WinEventMinimizeStart(0x5678),
        t0,
        &mut ops,
        &on_min
    ));
    assert_eq!(ops.hit_test_calls, 0);
    assert_eq!(ops.capture_calls, 0);
    assert_eq!(ops.up_check_calls, 0);
    assert_eq!(ops.eligible_root_calls, 0);
    assert!(triggers.lock().unwrap().is_empty());

    // 2. If animations become disabled mid-click (after Down, before Up), Up clears armed state
    //    and emits zero trigger.
    disabled.store(false, Ordering::Release);
    assert!(core.handle_event(HookMouseEvent::Down(100, 12), t0, &mut ops, &on_min));
    assert_eq!(ops.capture_calls, 1);
    disabled.store(true, Ordering::Release);
    assert!(core.handle_event(HookMouseEvent::Up(100, 12), t0, &mut ops, &on_min));
    assert_eq!(ops.up_check_calls, 0);
    assert!(triggers.lock().unwrap().is_empty());

    // 3. Re-enabling animations restores normal capture & trigger behavior.
    disabled.store(false, Ordering::Release);
    assert!(core.handle_event(HookMouseEvent::Down(100, 12), t0, &mut ops, &on_min));
    assert!(core.handle_event(HookMouseEvent::Up(100, 12), t0, &mut ops, &on_min));
    assert_eq!(ops.capture_calls, 2);
    assert_eq!(ops.up_check_calls, 1);
    assert_eq!(*triggers.lock().unwrap(), vec![0x1234]);
}

#[test]
fn ctrl_shift_esc_chord_predicate_matches_exact_combination_only() {
    assert!(is_ctrl_shift_esc_chord(0x1B, true, true, false, false));
    // Missing Ctrl or Shift
    assert!(!is_ctrl_shift_esc_chord(0x1B, false, true, false, false));
    assert!(!is_ctrl_shift_esc_chord(0x1B, true, false, false, false));
    assert!(!is_ctrl_shift_esc_chord(0x1B, false, false, false, false));
    // Extra Alt or Win modifier must not trigger
    assert!(!is_ctrl_shift_esc_chord(0x1B, true, true, true, false));
    assert!(!is_ctrl_shift_esc_chord(0x1B, true, true, false, true));
    assert!(!is_ctrl_shift_esc_chord(0x1B, true, true, true, true));
    // Non-Escape virtual keys must not trigger
    assert!(!is_ctrl_shift_esc_chord(0x20, true, true, false, false));
    assert!(!is_ctrl_shift_esc_chord(b'Q' as u32, true, true, false, false));
}

#[test]
fn ctrl_shift_esc_hook_starts_and_drops_cleanly_without_hanging() {
    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hook = CtrlShiftEscHook::start(|| {}).expect("CtrlShiftEscHook::start should succeed");
    assert_ne!(SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire), 0);
    drop(hook);
    assert_eq!(ACTIVE_CTRL_SHIFT_ESC_HOOKS.load(Ordering::Acquire), 0);
    assert_eq!(SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire), 0);
}

#[test]
fn shared_kbd_ll_hook_merges_ctrl_shift_esc_and_win_e_into_single_pump() {
    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert!(!win_e_state::is_watched_kbd_ll_vk(b'A' as u32));
    assert!(win_e_state::is_watched_kbd_ll_vk(b'E' as u32));
    assert!(win_e_state::is_watched_kbd_ll_vk(0x1B));

    let cse = CtrlShiftEscHook::start(|| {}).expect("start CtrlShiftEscHook");
    let first_hook = SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire);
    let first_tid = SHARED_KBD_PUMP_TID.load(Ordering::Acquire);
    assert_ne!(first_hook, 0);
    assert_ne!(first_tid, 0);

    let win_e = WinEHotkeyHook::install(Arc::new(|| {})).expect("install WinEHotkeyHook");
    assert_eq!(SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire), first_hook);
    assert_eq!(SHARED_KBD_PUMP_TID.load(Ordering::Acquire), first_tid);
    assert_eq!(WIN_E_HOOK_HANDLE.load(Ordering::Acquire), first_hook);

    drop(cse);
    // Shared hook stays live while WinEHotkeyHook is still held.
    assert_eq!(SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire), first_hook);
    drop(win_e);
    assert_eq!(SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire), 0);
    assert_eq!(SHARED_KBD_PUMP_TID.load(Ordering::Acquire), 0);
}

#[test]
fn win_e_key_state_machine_handles_trigger_repeat_modifiers_and_stuck_win_recovery() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_RWIN};
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN};

    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    win_e_state::reset_win_e_key_tracking();

    let vk_lwin = u32::from(VK_LWIN.0);
    let vk_rwin = u32::from(VK_RWIN.0);
    let vk_e = b'E' as u32;
    use win_e_state::{WinEKeyAction, evaluate_win_e_key_event as event};
    event(WM_KEYDOWN, vk_lwin, false, false, u32::MAX - 50);
    assert_eq!(event(WM_KEYDOWN, vk_e, false, false, 30), WinEKeyAction::TriggerAndSuppress);
    event(WM_KEYUP, vk_lwin, false, false, 50);
    assert_eq!(event(WM_KEYUP, vk_e, false, false, 55), WinEKeyAction::Suppress);
    assert_eq!(event(WM_KEYDOWN, vk_e, false, false, 60), WinEKeyAction::PassThrough);
    assert_eq!(event(WM_KEYUP, vk_e, false, false, 70), WinEKeyAction::PassThrough);
    event(WM_KEYDOWN, vk_rwin, false, false, 100);
    assert_eq!(event(WM_KEYDOWN, vk_e, false, false, 1800), WinEKeyAction::PassThrough);

    // Plain 'E' without Win passes through.
    assert_eq!(
        event(WM_KEYDOWN, vk_e, false, false, 2000),
        win_e_state::WinEKeyAction::PassThrough
    );

    // LWin down + E down triggers once, repeat suppresses without re-triggering, E up resets.
    assert_eq!(
        event(WM_KEYDOWN, vk_lwin, true, false, 2000),
        win_e_state::WinEKeyAction::PassThrough
    );
    assert_eq!(
        event(WM_KEYDOWN, vk_e, true, false, 2000),
        win_e_state::WinEKeyAction::TriggerAndSuppress
    );
    assert_eq!(
        event(WM_KEYDOWN, vk_e, true, false, 2000),
        win_e_state::WinEKeyAction::Suppress
    );
    assert_eq!(
        event(WM_KEYUP, vk_e, true, false, 2000),
        win_e_state::WinEKeyAction::Suppress
    );
    // Second distinct press while Win is still held triggers again (including WM_SYSKEYDOWN).
    assert_eq!(
        event(WM_SYSKEYDOWN, vk_e, true, false, 2000),
        win_e_state::WinEKeyAction::TriggerAndSuppress
    );
    // Releasing LWin first must still swallow the corresponding E release.
    assert_eq!(
        event(WM_KEYUP, vk_lwin, false, false, 2000),
        win_e_state::WinEKeyAction::PassThrough
    );

    assert_eq!(event(WM_KEYUP, vk_e, false, false, 2001), WinEKeyAction::Suppress);

    // Ctrl/Alt/Shift + Win + E must pass through cleanly.
    assert_eq!(
        event(WM_KEYDOWN, vk_rwin, true, false, 2000),
        win_e_state::WinEKeyAction::PassThrough
    );
    assert_eq!(
        event(WM_KEYDOWN, vk_e, true, true, 2000),
        win_e_state::WinEKeyAction::PassThrough
    );

    // Missed RWin keyup (tracked true, async_win false) self-heals and passes plain 'E' through.
    assert_eq!(
        event(WM_KEYDOWN, vk_e, false, false, 2000),
        win_e_state::WinEKeyAction::PassThrough
    );
    win_e_state::reset_win_e_key_tracking();
}

#[test]
fn win_e_keeps_held_win_across_focus_changes_and_swallows_repeats() {
    use win_e_state::{WinEKeyAction::*, evaluate_win_e_key_event as event};
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LWIN, VK_RWIN};
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KEYUP};

    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let e = u32::from(b'E');
    for win in [VK_LWIN, VK_RWIN] {
        win_e_state::reset_win_e_key_tracking();
        let win = u32::from(win.0);
        event(WM_KEYDOWN, win, false, false, 100);
        for (time, sampled) in [(120, true), (310, false), (530, true), (1070, false)] {
            assert_eq!(event(WM_KEYDOWN, e, sampled, false, time), TriggerAndSuppress);
            assert_eq!(event(WM_KEYDOWN, e, sampled, false, time + 1), Suppress);
            assert_eq!(event(WM_KEYUP, e, sampled, false, time + 2), Suppress);
        }
        event(WM_KEYUP, win, false, false, 1100);
        assert_eq!(event(WM_KEYDOWN, e, false, false, 1101), PassThrough);
        assert_eq!(event(WM_KEYUP, e, false, false, 1102), PassThrough);
        for time in [2000, 3000, 4000] {
            event(WM_KEYDOWN, win, false, false, time);
            assert_eq!(event(WM_KEYDOWN, e, false, false, time + 5), TriggerAndSuppress);
            assert_eq!(event(WM_KEYUP, e, false, false, time + 10), Suppress);
            event(WM_KEYUP, win, false, false, time + 15);
        }
    }
}

#[test]
fn win_e_owns_e_until_keyup_even_if_win_is_released_first() {
    use win_e_state::{WinEKeyAction::*, evaluate_win_e_key_event as event};
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_LWIN;
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KEYUP};

    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    win_e_state::reset_win_e_key_tracking();
    let win = u32::from(VK_LWIN.0);
    let e = u32::from(b'E');
    event(WM_KEYDOWN, win, false, false, 10);
    assert_eq!(event(WM_KEYDOWN, e, true, false, 20), TriggerAndSuppress);
    event(WM_KEYUP, win, false, false, 40);
    assert_eq!(event(WM_KEYDOWN, e, false, false, 200), Suppress);
    assert_eq!(event(WM_KEYUP, e, false, false, 201), Suppress);
    assert_eq!(event(WM_KEYDOWN, e, false, false, 202), PassThrough);
}

#[test]
fn win_e_self_heals_missed_e_up_on_next_fresh_win_press_without_swallowing() {
    use win_e_state::{WinEKeyAction::*, evaluate_win_e_key_event as event};
    use windows::Win32::UI::Input::KeyboardAndMouse::VK_LWIN;
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KEYUP};

    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    win_e_state::reset_win_e_key_tracking();
    let win = u32::from(VK_LWIN.0);
    let e = u32::from(b'E');

    // First Win+E triggers, then E UP is dropped (e.g. during NanoFiles close/focus handoff).
    assert_eq!(event(WM_KEYDOWN, win, false, false, 100), PassThrough);
    assert_eq!(event(WM_KEYDOWN, e, true, false, 120), TriggerAndSuppress);
    assert_eq!(event(WM_KEYUP, win, false, false, 150), PassThrough);

    // Next fresh Win+E only 200ms later MUST self-heal and trigger immediately (never swallow!).
    assert_eq!(event(WM_KEYDOWN, win, false, false, 350), PassThrough);
    assert_eq!(event(WM_KEYDOWN, e, true, false, 370), TriggerAndSuppress);
    // Genuine auto-repeat of E during the same press stays suppressed.
    assert_eq!(event(WM_KEYDOWN, e, true, false, 410), Suppress);
    assert_eq!(event(WM_KEYUP, e, true, false, 430), Suppress);
    assert_eq!(event(WM_KEYUP, win, false, false, 450), PassThrough);
    win_e_state::reset_win_e_key_tracking();
}

#[test]
fn physical_other_mods_tracker_clears_immediately_on_keyup_and_reconciles_stale_bits() {
    use windows::Win32::UI::Input::KeyboardAndMouse::{VK_LCONTROL, VK_LMENU, VK_LSHIFT};
    use windows::Win32::UI::WindowsAndMessaging::{WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP};

    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    win_e_state::reset_physical_other_mods();

    // Closing NanoFiles with Ctrl+W or Alt+F4 clears physical modifier synchronously on KEYUP
    // (0ms GetAsyncKeyState lag before an immediate Win+E press).
    win_e_state::update_physical_other_mod_state(WM_KEYDOWN, u32::from(VK_LCONTROL.0), 1000);
    assert_ne!(win_e_state::reconcile_stale_physical_other_mods(1020, |_| false), 0);
    win_e_state::update_physical_other_mod_state(WM_KEYUP, u32::from(VK_LCONTROL.0), 1030);
    assert_eq!(win_e_state::reconcile_stale_physical_other_mods(1031, |_| true), 0);

    win_e_state::update_physical_other_mod_state(WM_SYSKEYDOWN, u32::from(VK_LMENU.0), 2000);
    assert_ne!(win_e_state::reconcile_stale_physical_other_mods(2010, |_| false), 0);
    win_e_state::update_physical_other_mod_state(WM_SYSKEYUP, u32::from(VK_LMENU.0), 2020);
    assert_eq!(win_e_state::reconcile_stale_physical_other_mods(2021, |_| true), 0);

    // Lost physical Shift KEYUP across UAC/lock screen reconciles cleanly after stale ceiling.
    win_e_state::update_physical_other_mod_state(WM_KEYDOWN, u32::from(VK_LSHIFT.0), 3000);
    assert_ne!(win_e_state::reconcile_stale_physical_other_mods(3500, |_| false), 0);
    assert_eq!(win_e_state::reconcile_stale_physical_other_mods(5000, |_| false), 0);
    win_e_state::reset_physical_other_mods();
}

#[test]
fn win_e_hotkey_hook_install_drop_and_emergency_uninstall_are_clean_and_reversible() {
    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let hits = Arc::new(std::sync::atomic::AtomicUsize::new(0));

    // 1. Normal install + clean Drop teardown.
    {
        let hits_cb = Arc::clone(&hits);
        let hook = WinEHotkeyHook::install(Arc::new(move || {
            hits_cb.fetch_add(1, Ordering::Relaxed);
        }))
        .expect("WinEHotkeyHook::install should succeed");
        assert_ne!(WIN_E_HOOK_HANDLE.load(Ordering::Acquire), 0);
        assert_ne!(WIN_E_PUMP_TID.load(Ordering::Acquire), 0);
        drop(hook);
    }
    assert_eq!(WIN_E_HOOK_HANDLE.load(Ordering::Acquire), 0);
    assert_eq!(WIN_E_PUMP_TID.load(Ordering::Acquire), 0);

    // 2. Emergency uninstall immediately removes hook + stops pump; subsequent Drop is idempotent.
    let hits_cb = Arc::clone(&hits);
    let hook = WinEHotkeyHook::install(Arc::new(move || {
        hits_cb.fetch_add(1, Ordering::Relaxed);
    }))
    .expect("second WinEHotkeyHook::install should succeed");
    assert_ne!(WIN_E_HOOK_HANDLE.load(Ordering::Acquire), 0);
    emergency_uninstall_win_e_hook();
    assert_eq!(WIN_E_HOOK_HANDLE.load(Ordering::Acquire), 0);
    assert_eq!(WIN_E_PUMP_TID.load(Ordering::Acquire), 0);
    // Repeated emergency calls and Drop must remain 100% idempotent.
    emergency_uninstall_win_e_hook();
    drop(hook);
    assert_eq!(WIN_E_HOOK_HANDLE.load(Ordering::Acquire), 0);
}

#[test]
fn win_start_menu_hook_shares_pump_and_drops_cleanly() {
    let _serial = crate::raii::PROCESS_GUI_SINGLETON_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert!(!WinStartMenuHook::installed());

    let start_hook = WinStartMenuHook::install(Arc::new(|| {}))
        .expect("WinStartMenuHook::install should succeed");
    assert!(WinStartMenuHook::installed());
    let shared_hook = SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire);
    let shared_tid = SHARED_KBD_PUMP_TID.load(Ordering::Acquire);
    assert_ne!(shared_hook, 0);
    assert_ne!(shared_tid, 0);

    let win_e_hook =
        WinEHotkeyHook::install(Arc::new(|| {})).expect("WinEHotkeyHook::install should succeed");
    assert_eq!(SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire), shared_hook);
    assert_eq!(SHARED_KBD_PUMP_TID.load(Ordering::Acquire), shared_tid);

    drop(start_hook);
    assert!(!WinStartMenuHook::installed());
    assert!(WinEHotkeyHook::installed());
    assert_eq!(SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire), shared_hook);

    drop(win_e_hook);
    assert!(!WinEHotkeyHook::installed());
    assert_eq!(SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire), 0);
    assert_eq!(SHARED_KBD_PUMP_TID.load(Ordering::Acquire), 0);
}
