//! Global shortcut registration, conflict/occupancy detection, and middle-wheel hold capture.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use shell_compositor::{
    CompositorHotkeySpec, GlobalHotkeyGuard, HOTKEY_MOD_NOREPEAT,
    RI_MOUSE_MIDDLE_BUTTON_DOWN_FLAG, RI_MOUSE_MIDDLE_BUTTON_UP_FLAG, RawMouseSubscription,
    ensure_raw_mouse_hub_started, probe_hotkey_available, subscribe_raw_mouse_buttons,
};
use shell_ui::UiLocale;
use shell_ui::settings_window::{Change, Label, ShortcutStatus};
use shell_win32::{
    ParsedShortcut, SHORTCUT_ACTION_COUNT, ShortcutAction, ShortcutSettings, ShortcutTrigger,
    WinEHotkeyHook, WinStartMenuHook, allow_set_foreground_window_any, get_cursor_pos_px, log_warn,
    parse_shortcut_chord,
};

use crate::popovers::PopoverController;
use crate::spotlight::SpotlightController;
use crate::state::ShellRuntime;

use super::actions::{begin_radial_hold_session, current_live_modifiers, trigger_instant_action};

const HOTKEY_ID_BASE: i32 = 0x5820;
const RECORDING_NONE: usize = usize::MAX;

const ACTION_SPECS: [(ShortcutAction, i32, &str); SHORTCUT_ACTION_COUNT] = [
    (ShortcutAction::OpenDock, HOTKEY_ID_BASE, "OpenDock"),
    (ShortcutAction::OpenTray, HOTKEY_ID_BASE + 1, "OpenTray"),
    (ShortcutAction::OpenLauncher, HOTKEY_ID_BASE + 2, "OpenLauncher"),
    (
        ShortcutAction::OpenNotifications,
        HOTKEY_ID_BASE + 3,
        "OpenNotifications",
    ),
    (ShortcutAction::RadialMenu, HOTKEY_ID_BASE + 4, "RadialMenu"),
    (
        ShortcutAction::OpenSpotlight,
        HOTKEY_ID_BASE + 5,
        "OpenSpotlight",
    ),
    (ShortcutAction::OpenFiles, HOTKEY_ID_BASE + 6, "OpenFiles"),
    (
        ShortcutAction::CaptureScreenshot,
        HOTKEY_ID_BASE + 7,
        "CaptureScreenshot",
    ),
    (
        ShortcutAction::OpenMonitor,
        HOTKEY_ID_BASE + 8,
        "OpenMonitor",
    ),
    (
        ShortcutAction::OpenShotHistory,
        HOTKEY_ID_BASE + 9,
        "OpenShotHistory",
    ),
    (
        ShortcutAction::OpenSearch,
        HOTKEY_ID_BASE + 10,
        "OpenSearch",
    ),
    (
        ShortcutAction::OpenArchive,
        HOTKEY_ID_BASE + 11,
        "OpenArchive",
    ),
    (
        ShortcutAction::OpenAppManager,
        HOTKEY_ID_BASE + 12,
        "OpenAppManager",
    ),
];

pub(crate) fn action_label(action: ShortcutAction) -> Label {
    match action {
        ShortcutAction::OpenDock => Label::ShortcutOpenDock,
        ShortcutAction::OpenTray => Label::ShortcutOpenTray,
        ShortcutAction::OpenLauncher => Label::ShortcutOpenLauncher,
        ShortcutAction::OpenNotifications => Label::ShortcutOpenNotifications,
        ShortcutAction::RadialMenu => Label::ShortcutRadialMenu,
        ShortcutAction::OpenSpotlight => Label::ShortcutOpenSpotlight,
        ShortcutAction::OpenFiles => Label::ShortcutOpenFiles,
        ShortcutAction::CaptureScreenshot => Label::ShortcutCaptureScreenshot,
        ShortcutAction::OpenMonitor => Label::ShortcutOpenMonitor,
        ShortcutAction::OpenShotHistory => Label::ShortcutOpenShotHistory,
        ShortcutAction::OpenSearch => Label::ShortcutOpenSearch,
        ShortcutAction::OpenArchive => Label::ShortcutOpenArchive,
        ShortcutAction::OpenAppManager => Label::ShortcutOpenAppManager,
    }
}

/// Built-in reserved hotkeys owned elsewhere in NanoDock so we report accurate in-app conflicts.
fn builtin_reserved_chords(locale: UiLocale) -> Vec<(ParsedShortcut, String)> {
    let mut out = Vec::new();
    let reserved: [(&str, &str, &str); 4] = [
        ("Ctrl+,", "设置", "Settings"),
        ("Alt+~", "窗口切换", "Window Cycle"),
        ("Win+Shift+M", "台前调度", "Stage Manager"),
        ("Ctrl+Alt+Shift+Q", "紧急恢复", "Emergency Restore"),
    ];
    for (spec, zh, en) in reserved {
        if let Some(parsed) = parse_shortcut_chord(spec) {
            let name = if matches!(locale, UiLocale::EnUs) { en } else { zh };
            out.push((parsed, name.to_owned()));
        }
    }
    out
}

fn empty_statuses() -> [ShortcutStatus; SHORTCUT_ACTION_COUNT] {
    std::array::from_fn(|_| ShortcutStatus::Disabled)
}

/// Central runtime manager for the 5 user-configurable global shortcuts and middle-wheel hold.
pub struct ShortcutManager {
    runtime: Weak<ShellRuntime>,
    popovers: Weak<Mutex<PopoverController>>,
    spotlight: Weak<Mutex<SpotlightController>>,
    lifecycle_lock: Mutex<()>,
    keyboard_guard: Mutex<Option<GlobalHotkeyGuard>>,
    win_e_guard: Mutex<Option<WinEHotkeyHook>>,
    win_start_guard: Mutex<Option<WinStartMenuHook>>,
    _raw_mouse_sub: Option<RawMouseSubscription>,
    statuses: Mutex<[ShortcutStatus; SHORTCUT_ACTION_COUNT]>,
    radial_middle_chord: Arc<Mutex<Option<ParsedShortcut>>>,
    radial_active: Arc<AtomicBool>,
    middle_released: Arc<AtomicBool>,
    recording_action: Arc<AtomicUsize>,
}

impl ShortcutManager {
    pub fn start(
        runtime: &Arc<ShellRuntime>,
        popovers: &Arc<Mutex<PopoverController>>,
        spotlight: &Arc<Mutex<SpotlightController>>,
    ) -> Arc<Self> {
        let radial_middle_chord = Arc::new(Mutex::new(None::<ParsedShortcut>));
        let radial_active = Arc::new(AtomicBool::new(false));
        let middle_released = Arc::new(AtomicBool::new(false));
        let recording_action = Arc::new(AtomicUsize::new(RECORDING_NONE));

        let raw_sub = if !runtime.is_headless {
            ensure_raw_mouse_hub_started();
            let rt_w = Arc::downgrade(runtime);
            let chord_slot = Arc::clone(&radial_middle_chord);
            let active_flag = Arc::clone(&radial_active);
            let released_flag = Arc::clone(&middle_released);
            let rec_slot = Arc::clone(&recording_action);
            Some(subscribe_raw_mouse_buttons(Arc::new(move |flags, _| {
                if (flags & RI_MOUSE_MIDDLE_BUTTON_UP_FLAG) != 0 {
                    released_flag.store(true, Ordering::Release);
                }
                if (flags & RI_MOUSE_MIDDLE_BUTTON_DOWN_FLAG) == 0 {
                    return;
                }
                let Some(rt) = rt_w.upgrade() else {
                    return;
                };
                // 1. If the Settings Shortcuts page is actively recording the Radial Menu shortcut,
                //    allow capturing `<Modifier>+MiddleHold` directly.
                let rec = rec_slot.load(Ordering::Acquire);
                if rec == ShortcutAction::RadialMenu.index() {
                    let mods = current_live_modifiers();
                    if mods != 0 {
                        let parsed = ParsedShortcut {
                            modifiers: mods,
                            trigger: ShortcutTrigger::MiddleMouseHold,
                        };
                        let canonical = parsed.canonical_string();
                        rec_slot.store(RECORDING_NONE, Ordering::Release);
                        let rt_save = Arc::clone(&rt);
                        let _ = std::thread::Builder::new()
                            .name("shell-shortcut-record".into())
                            .spawn(move || {
                                for win in rt_save.settings_windows.lock().unwrap_or_else(|e| e.into_inner()).values() {
                                    win.update(|s, _| s.recording_shortcut = None);
                                }
                                let _ = rt_save.change_preference(Change::SetShortcutChord(
                                    rec, canonical,
                                ));
                            });
                    }
                    return;
                }
                // 2. Otherwise check if the configured Radial Menu middle-hold chord matches.
                let configured = chord_slot.lock().ok().and_then(|g| *g);
                if let Some(chord) = configured {
                    let live_mods = current_live_modifiers();
                    if live_mods == chord.modifiers {
                        begin_radial_hold_session(chord, &rt, &active_flag, &released_flag);
                    }
                }
            })))
        } else {
            None
        };

        let mgr = Arc::new(Self {
            runtime: Arc::downgrade(runtime),
            popovers: Arc::downgrade(popovers),
            spotlight: Arc::downgrade(spotlight),
            lifecycle_lock: Mutex::new(()),
            keyboard_guard: Mutex::new(None),
            win_e_guard: Mutex::new(None),
            win_start_guard: Mutex::new(None),
            _raw_mouse_sub: raw_sub,
            statuses: Mutex::new(empty_statuses()),
            radial_middle_chord,
            radial_active,
            middle_released,
            recording_action,
        });
        mgr.reload_from_runtime();
        mgr
    }

    pub fn set_recording_action(self: &Arc<Self>, action: Option<usize>) {
        let next = action.unwrap_or(RECORDING_NONE);
        let prev = self.recording_action.swap(next, Ordering::AcqRel);
        if prev == next {
            return;
        }
        let mgr = Arc::clone(self);
        if next != RECORDING_NONE {
            // Temporarily release Win32 RegisterHotKey & Win+E hook while recording so Windows
            // delivers already-bound chords directly to the Settings window as WM_KEYDOWN.
            crate::os_services::thread_pool::submit_mta(move || {
                mgr.suspend_for_recording();
            });
        } else {
            crate::os_services::thread_pool::submit_mta(move || {
                mgr.reload_from_runtime();
            });
        }
    }

    fn suspend_for_recording(&self) {
        let _lifecycle = self.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
        if self.recording_action.load(Ordering::Acquire) == RECORDING_NONE {
            return;
        }
        if let Ok(mut guard_slot) = self.keyboard_guard.lock() {
            *guard_slot = None;
        }
        if let Ok(mut win_e_slot) = self.win_e_guard.lock() {
            *win_e_slot = None;
        }
        if let Ok(mut win_start_slot) = self.win_start_guard.lock() {
            *win_start_slot = None;
        }
    }

    pub fn statuses_snapshot(&self) -> [ShortcutStatus; SHORTCUT_ACTION_COUNT] {
        self.statuses
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn reload_from_runtime(&self) {
        let Some(rt) = self.runtime.upgrade() else {
            return;
        };
        let cfg = rt
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .shortcuts
            .clone();
        self.apply_settings(&rt, &cfg);
    }

    pub fn apply_settings(&self, runtime: &Arc<ShellRuntime>, cfg: &ShortcutSettings) {
        let _lifecycle = self.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());
        let is_recording = self.recording_action.load(Ordering::Acquire) != RECORDING_NONE;
        // Release existing Win32 RegisterHotKey registrations first so re-registration and
        // occupancy probing never collide with our own previous registrations. Keep the shared
        // WH_KEYBOARD_LL hooks (Win+E / solo Win) alive unless we are entering recording mode
        // or their desired/live state actually changed, avoiding needless thread teardowns and
        // brief interception gaps when unrelated shortcuts change.
        if let Ok(mut guard_slot) = self.keyboard_guard.lock() {
            *guard_slot = None;
        }
        if let Ok(mut mid_slot) = self.radial_middle_chord.lock() {
            *mid_slot = None;
        }
        if is_recording {
            if let Ok(mut win_e_slot) = self.win_e_guard.lock() {
                *win_e_slot = None;
            }
            if let Ok(mut win_start_slot) = self.win_start_guard.lock() {
                *win_start_slot = None;
            }
            return;
        }

        let locale = runtime.locale();
        let reserved = builtin_reserved_chords(locale);
        let mut statuses = empty_statuses();
        let mut claimed: Vec<(ParsedShortcut, String)> = Vec::new();
        let mut pending_specs: Vec<(ShortcutAction, i32, ParsedShortcut, &'static str)> = Vec::new();

        for (action, id, static_name) in ACTION_SPECS {
            let idx = action.index();
            let binding = cfg.binding(action);
            let Some(parsed) = binding.parsed() else {
                statuses[idx] = ShortcutStatus::Invalid;
                continue;
            };
            // Only RadialMenu supports MiddleMouseHold; other actions require a keyboard key.
            if matches!(parsed.trigger, ShortcutTrigger::MiddleMouseHold)
                && action != ShortcutAction::RadialMenu
            {
                statuses[idx] = ShortcutStatus::Invalid;
                continue;
            }
            if let Some((_, other_name)) = reserved.iter().find(|(r, _)| *r == parsed) {
                statuses[idx] = ShortcutStatus::ConflictWithApp(other_name.clone());
                continue;
            }
            if let Some((_, other_name)) = claimed.iter().find(|(c, _)| *c == parsed) {
                statuses[idx] = ShortcutStatus::ConflictWithApp(other_name.clone());
                continue;
            }
            claimed.push((parsed, action_label(action).text(locale).to_owned()));

            match parsed.trigger {
                ShortcutTrigger::MiddleMouseHold => {
                    if binding.enabled {
                        if let Ok(mut mid_slot) = self.radial_middle_chord.lock() {
                            *mid_slot = Some(parsed);
                        }
                        statuses[idx] = ShortcutStatus::Available;
                    } else {
                        statuses[idx] = ShortcutStatus::Disabled;
                    }
                }
                ShortcutTrigger::Key(vk) => {
                    if binding.enabled && !runtime.is_headless {
                        pending_specs.push((action, id, parsed, static_name));
                    } else if !runtime.is_headless {
                        statuses[idx] = if probe_hotkey_available(parsed.modifiers, vk) {
                            ShortcutStatus::Disabled
                        } else {
                            ShortcutStatus::OccupiedBySystem
                        };
                    } else {
                        statuses[idx] = if binding.enabled {
                            ShortcutStatus::Available
                        } else {
                            ShortcutStatus::Disabled
                        };
                    }
                }
            }
        }

        if !pending_specs.is_empty() && !runtime.is_headless {
            self.register_keyboard_hotkeys(&pending_specs, &mut statuses);
        }

        let files_prefs = runtime.files_preferences();
        let want_win_e = files_prefs.enabled && files_prefs.intercept_win_e && !runtime.is_headless;
        let intercept_win_start = runtime
            .settings_store
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .settings()
            .preferences
            .intercept_win_start_menu;
        let want_win_start = intercept_win_start && !runtime.is_headless;

        self.reconcile_win_e_hook(want_win_e);
        self.reconcile_win_start_menu_hook(want_win_start);

        if let Ok(mut slot) = self.statuses.lock() {
            *slot = statuses;
        }
    }

    fn reconcile_win_e_hook(&self, want: bool) {
        if !want {
            if let Ok(mut win_e_slot) = self.win_e_guard.lock() {
                *win_e_slot = None;
            }
            return;
        }
        let already_live = self
            .win_e_guard
            .lock()
            .is_ok_and(|slot| slot.is_some())
            && WinEHotkeyHook::installed();
        if already_live {
            return;
        }
        if let Ok(mut win_e_slot) = self.win_e_guard.lock() {
            *win_e_slot = None;
        }
        self.install_win_e_hook();
    }

    fn reconcile_win_start_menu_hook(&self, want: bool) {
        if !want {
            if let Ok(mut slot) = self.win_start_guard.lock() {
                *slot = None;
            }
            return;
        }
        let already_live = self
            .win_start_guard
            .lock()
            .is_ok_and(|slot| slot.is_some())
            && WinStartMenuHook::installed();
        if already_live {
            return;
        }
        if let Ok(mut slot) = self.win_start_guard.lock() {
            *slot = None;
        }
        self.install_win_start_menu_hook();
    }

    fn install_win_e_hook(&self) {
        let rt_w = Weak::clone(&self.runtime);
        let rec_slot = Arc::clone(&self.recording_action);
        match WinEHotkeyHook::install(Arc::new(move || {
            if rec_slot.load(Ordering::Acquire) != RECORDING_NONE {
                return;
            }
            if let Some(rt) = rt_w.upgrade() {
                shell_win32::log_info("[NanoFiles] Win+E dispatched");
                allow_set_foreground_window_any();
                if !shell_win32::folder_handler::queue_win_e()
                    && let Some(open) = std::sync::OnceLock::get(&rt.open_shell_folder_cb)
                {
                    open(shell_win32::folder_handler::FolderOpen::NewWindow);
                }
            }
        })) {
            Ok(hook) => {
                if let Ok(mut win_e_slot) = self.win_e_guard.lock() {
                    *win_e_slot = Some(hook);
                }
            }
            Err(err) => {
                log_warn(format!("[shell-app] WinEHotkeyHook::install failed: {err}"));
            }
        }
    }

    fn install_win_start_menu_hook(&self) {
        let rt_w = Weak::clone(&self.runtime);
        let rec_slot = Arc::clone(&self.recording_action);
        match WinStartMenuHook::install(Arc::new(move || {
            if rec_slot.load(Ordering::Acquire) != RECORDING_NONE {
                return;
            }
            if let Some(rt) = rt_w.upgrade() {
                allow_set_foreground_window_any();
                let topology = rt.current_monitor_topology();
                let monitor = get_cursor_pos_px()
                    .and_then(|(cx, cy)| topology.monitor_at_point(cx, cy))
                    .map(|m| m.metrics);
                rt.toggle_start_menu(monitor);
            }
        })) {
            Ok(hook) => {
                if let Ok(mut slot) = self.win_start_guard.lock() {
                    *slot = Some(hook);
                }
            }
            Err(err) => {
                log_warn(format!("[shell-app] WinStartMenuHook::install failed: {err}"));
            }
        }
    }

    fn register_keyboard_hotkeys(
        &self,
        pending_specs: &[(ShortcutAction, i32, ParsedShortcut, &'static str)],
        statuses: &mut [ShortcutStatus; SHORTCUT_ACTION_COUNT],
    ) {
        let specs: Vec<CompositorHotkeySpec> = pending_specs
            .iter()
            .filter_map(|&(_, id, parsed, name)| match parsed.trigger {
                ShortcutTrigger::Key(vk) => Some(CompositorHotkeySpec::new(
                    id,
                    parsed.modifiers | HOTKEY_MOD_NOREPEAT,
                    vk,
                    name,
                )),
                ShortcutTrigger::MiddleMouseHold => None,
            })
            .collect();

        let radial_key_chord = pending_specs
            .iter()
            .find(|(a, _, _, _)| *a == ShortcutAction::RadialMenu)
            .map(|(_, _, p, _)| *p);

        let rt_w = Weak::clone(&self.runtime);
        let pop_w = Weak::clone(&self.popovers);
        let spot_w = Weak::clone(&self.spotlight);
        let rec_slot = Arc::clone(&self.recording_action);
        let rad_active = Arc::clone(&self.radial_active);
        let mid_rel = Arc::clone(&self.middle_released);

        match GlobalHotkeyGuard::start(
            specs,
            Arc::new(move |id| {
                if rec_slot.load(Ordering::Acquire) != RECORDING_NONE {
                    return;
                }
                let (Some(rt), Some(pop), Some(spot)) =
                    (rt_w.upgrade(), pop_w.upgrade(), spot_w.upgrade())
                else {
                    return;
                };
                let Some((action, _, _)) = ACTION_SPECS.iter().find(|(_, hid, _)| *hid == id)
                else {
                    return;
                };
                if *action == ShortcutAction::RadialMenu {
                    if let Some(chord) = radial_key_chord {
                        begin_radial_hold_session(chord, &rt, &rad_active, &mid_rel);
                    }
                } else {
                    trigger_instant_action(*action, &rt, &pop, &spot);
                }
            }),
        ) {
            Ok(guard) => {
                for &(action, id, _, _) in pending_specs {
                    statuses[action.index()] = if guard.is_registered(id) {
                        ShortcutStatus::Available
                    } else {
                        ShortcutStatus::OccupiedBySystem
                    };
                }
                if let Ok(mut guard_slot) = self.keyboard_guard.lock() {
                    *guard_slot = Some(guard);
                }
            }
            Err(err) => {
                eprintln!("[shell-app] ShortcutManager start failed: {err}");
                for &(action, _, _, _) in pending_specs {
                    statuses[action.index()] = ShortcutStatus::OccupiedBySystem;
                }
            }
        }
    }
}

/// Bootstraps the global shortcut manager after Frame 0 and attaches its callbacks onto `runtime`.
pub fn bootstrap_shortcuts(
    runtime: &Arc<ShellRuntime>,
    popovers: &Arc<Mutex<PopoverController>>,
    spotlight: &Arc<Mutex<SpotlightController>>,
    spotlight_hotkey_label: &str,
) -> Arc<ShortcutManager> {
    if let Ok(mut slot) = runtime.spotlight_hotkey_chord.write() {
        *slot = spotlight_hotkey_label.to_owned();
    }
    let mgr = ShortcutManager::start(runtime, popovers, spotlight);
    let mgr_reload = Arc::downgrade(&mgr);
    let _ = runtime.shortcut_reload_cb.set(Arc::new(move || {
        if let Some(m) = mgr_reload.upgrade() {
            m.reload_from_runtime();
        }
    }));
    let mgr_status = Arc::downgrade(&mgr);
    let _ = runtime.shortcut_statuses_cb.set(Arc::new(move || {
        mgr_status
            .upgrade()
            .map(|m| m.statuses_snapshot())
            .unwrap_or_else(empty_statuses)
    }));
    let mgr_rec = Arc::downgrade(&mgr);
    let _ = runtime.shortcut_recording_cb.set(Arc::new(move |action| {
        if let Some(m) = mgr_rec.upgrade() {
            m.set_recording_action(action);
        }
    }));
    runtime.refresh_settings_window();
    mgr
}
