//! Zero-synthetic-`Win`-DOWN state machine and atomic menu-mask release helper for solo
//! `LWin`/`RWin` Start Menu interception (`WinStartMenuHook`), sharing the unified
//! `WH_KEYBOARD_LL` pump in `win_e_state.rs`.
//!
//! Design (AutoHotkey `#MenuMaskKey vkE8` / StartAllBack model):
//! - **Invariant**: This module NEVER injects `Win DOWN` or any chord partner `KEY DOWN` via
//!   `SendInput`. Because no synthetic `DOWN` keystroke is ever emitted, kernel `SendInput`
//!   reordering can NEVER leave `Win`, `Shift`, `Ctrl`, or `Alt` stuck down in `win32k`.
//! - On physical `LWin`/`RWin` DOWN: always pass through (`CallNextHookEx`) so Windows sees real
//!   hardware `Win DOWN`.
//! - On any non-`Win` chord partner (`Win+D`, `Win+R`, `Win+Tab`, `Win+Shift+S`, `Win+Arrow`,
//!   `Win+L`, `Win+V`, `Win+.`, etc.): mark the active `Win` hold dirty and pass through natively
//!   with ZERO `SendInput`. Physical `Win UP` then passes through natively as well.
//! - On physical `Win` UP for a clean solo tap, long solo hold, or internally consumed chord
//!   (`Win+E`, `Win+X`): suppress the raw `Win UP` (`LRESULT(1)`) ONLY after successfully
//!   enqueueing an atomic `[0xE8 DOWN, 0xE8 UP, win_vk UP]` sequence to the dedicated
//!   `THREAD_PRIORITY_HIGHEST` mask-release worker, guaranteeing exact ordering so Windows 10/11
//!   never pops open the native Start Menu and `win_vk` is always cleanly released.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_EXTENDEDKEY, KEYEVENTF_KEYUP, MAPVK_VK_TO_VSC, MapVirtualKeyW, SendInput,
    VIRTUAL_KEY, VK_LWIN, VK_RWIN,
};
use windows::Win32::UI::WindowsAndMessaging::{
    WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

/// Unassigned valid virtual key (`0xE8`, AutoHotkey `#MenuMaskKey vkE8`) injected atomically
/// before `win_vk UP` so Windows 10/11 suppresses the native Start Menu latch on release.
pub(super) const VK_MASKED_START_SUPPRESS: u16 = 0xE8;
const NANO_WIN_MASK_EXTRA_INFO: usize = 0x4E44_574D;
/// Maximum duration a solo `Win` tap may be held and still toggle Nano Start Menu.
const SOLO_WIN_MAX_HOLD_MS: u32 = 1_200;
/// Maximum idle gap between consecutive events of a held `Win` session before a fresh physical
/// `Win DOWN` is treated as a brand-new session (self-heals lost `Win UP` across `Win+L` / UAC).
const SOLO_WIN_REPEAT_MAX_GAP_MS: u32 = 900;
/// Short grace window after suppressing a physical `Win UP` while `[0xE8, win_vk UP]` is in
/// flight so `Win+E` does not misread transiently-stale `GetAsyncKeyState(VK_LWIN)` on a plain
/// `'E'` keystroke typed immediately after releasing `Win`.
const MASKED_WIN_UP_SETTLE_MS: u32 = 80;
/// Polling interval on the mask-release worker **strictly while** retrying a UIPI-blocked
/// `SendInput` release (0% idle CPU under normal operation).
pub(super) const MASK_RETRY_POLL_MS: u64 = 100;

static PENDING_WIN_VK: AtomicU32 = AtomicU32::new(0);
static WIN_DIRTY: AtomicBool = AtomicBool::new(false);
static WIN_CHORD_CONSUMED: AtomicBool = AtomicBool::new(false);
static WIN_DOWN_AT: AtomicU32 = AtomicU32::new(0);
static WIN_LAST_EVENT_AT: AtomicU32 = AtomicU32::new(0);
static WIN_DOWN_FG_HWND: AtomicIsize = AtomicIsize::new(0);
/// Timestamp of the last physical `Win UP` swallowed for atomic `[0xE8, win_vk UP]` masking.
static LAST_MASKED_WIN_UP_AT: AtomicU32 = AtomicU32::new(0);
static HAS_MASKED_WIN_UP: AtomicBool = AtomicBool::new(false);
/// Non-zero ONLY if `SendInput([0xE8 DOWN, 0xE8 UP, win_vk UP])` failed transiently (e.g., an
/// elevated UIPI foreground transition coincided with `Win UP`), arming the worker retry loop.
static PENDING_MASK_RETRY_VK: AtomicU32 = AtomicU32::new(0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum MaskWorkerCommand {
    MaskAndReleaseWin(u16),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SoloWinAction {
    /// Let the physical event continue via `CallNextHookEx` (zero `SendInput`).
    PassThrough,
    /// Suppress raw physical `Win UP` (`LRESULT(1)`) and atomically emit
    /// `[0xE8 DOWN, 0xE8 UP, win_vk UP]` without toggling Nano Start Menu.
    MaskOnly(u16),
    /// Suppress raw physical `Win UP` (`LRESULT(1)`), atomically emit
    /// `[0xE8 DOWN, 0xE8 UP, win_vk UP]`, and toggle Nano Start Menu.
    MaskAndTrigger(u16),
}

pub(super) fn reset_solo_win_tracking() {
    PENDING_WIN_VK.store(0, Ordering::Release);
    WIN_DIRTY.store(false, Ordering::Release);
    WIN_CHORD_CONSUMED.store(false, Ordering::Release);
    WIN_DOWN_AT.store(0, Ordering::Release);
    WIN_LAST_EVENT_AT.store(0, Ordering::Release);
    WIN_DOWN_FG_HWND.store(0, Ordering::Release);
    HAS_MASKED_WIN_UP.store(false, Ordering::Release);
}

#[inline]
pub(super) fn is_win_pending() -> bool {
    PENDING_WIN_VK.load(Ordering::Acquire) != 0
}

#[inline]
pub(super) fn is_win_dirty() -> bool {
    WIN_DIRTY.load(Ordering::Acquire)
}

/// Returns `true` when an active `Win` hold has not forwarded any external chord key yet, so
/// `WinStartMenuHook` will atomically mask-and-release `Win UP` on release.
#[inline]
pub(super) fn is_win_pending_clean() -> bool {
    PENDING_WIN_VK.load(Ordering::Acquire) != 0 && !WIN_DIRTY.load(Ordering::Acquire)
}

/// Returns `true` during the brief window right after we swallowed a physical `Win UP` and
/// queued `[0xE8 DOWN, 0xE8 UP, win_vk UP]`, before `win32k` has necessarily cleared
/// `gafAsyncKeyState`.
#[inline]
pub(super) fn is_in_masked_win_up_settle_window(now_ms: u32) -> bool {
    HAS_MASKED_WIN_UP.load(Ordering::Acquire)
        && PENDING_WIN_VK.load(Ordering::Acquire) == 0
        && now_ms.wrapping_sub(LAST_MASKED_WIN_UP_AT.load(Ordering::Acquire))
            <= MASKED_WIN_UP_SETTLE_MS
}

/// Marks an active `Win` press as consumed by an internal intercepted chord (`Win+E`, `Win+X`)
/// so releasing `Win` emits `[0xE8 DOWN, 0xE8 UP, win_vk UP]` without toggling Nano Start Menu.
#[inline]
pub(super) fn mark_solo_win_consumed() {
    if PENDING_WIN_VK.load(Ordering::Acquire) != 0 {
        WIN_CHORD_CONSUMED.store(true, Ordering::Release);
    }
}

/// Marks an active `Win` press as dirty (a non-intercepted chord key passed through to Windows)
/// so physical `Win UP` will pass through natively with zero `SendInput`.
#[inline]
pub(super) fn mark_solo_win_dirty(timestamp: u32) {
    if PENDING_WIN_VK.load(Ordering::Acquire) != 0 {
        WIN_DIRTY.store(true, Ordering::Release);
        WIN_LAST_EVENT_AT.store(timestamp, Ordering::Release);
    }
}

#[inline]
pub(super) fn is_win_vk(vk_code: u32) -> bool {
    vk_code == u32::from(VK_LWIN.0) || vk_code == u32::from(VK_RWIN.0)
}

/// Returns `true` for non-chord sentinel / mouse / IME / OEM-reserved virtual keys (`0x00..=0x07`,
/// `0x15..=0x1F` IME control transitions, `VK_PROCESSKEY = 0xE5`, `VK_PACKET = 0xE7`,
/// `VK_MASKED_START_SUPPRESS = 0xE8`, `0xF0..=0xFF`) that must never dirty a solo `Win` tap.
#[inline]
pub(super) fn is_ignored_non_chord_vk(vk_code: u32) -> bool {
    matches!(
        vk_code,
        0x00..=0x07 | 0x15..=0x1F | 0xE5 | 0xE7 | 0xF0..=0xFF
    ) || vk_code == u32::from(VK_MASKED_START_SUPPRESS)
}

#[inline]
pub(super) fn has_pending_mask_retry() -> bool {
    PENDING_MASK_RETRY_VK.load(Ordering::Acquire) != 0
}

#[inline]
pub(super) fn record_mask_retry(win_vk: u16) {
    PENDING_MASK_RETRY_VK.store(u32::from(win_vk), Ordering::Release);
}

#[inline]
pub(super) fn take_pending_mask_retry() -> Option<u16> {
    let vk = PENDING_MASK_RETRY_VK.swap(0, Ordering::AcqRel);
    (vk != 0).then_some(vk as u16)
}

#[inline]
fn is_vk_async_down(vk: u16) -> bool {
    unsafe { (GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000) != 0 }
}

/// Atomically emits `[0xE8 DOWN, 0xE8 UP, win_vk UP]` on the dedicated high-priority worker so
/// releasing `Win` never pops open Windows' native Start Menu and `win_vk` is cleanly released.
///
/// Returns `true` if `win_vk UP` was accepted by Windows (or falls back cleanly). Returns `false`
/// only if `SendInput` was rejected (e.g., transient UIPI foreground transition), in which case
/// the caller arms `PENDING_MASK_RETRY_VK`.
pub(super) fn send_masked_win_key_up(win_vk: u16) -> bool {
    let win_scan = unsafe { MapVirtualKeyW(u32::from(win_vk), MAPVK_VK_TO_VSC) } as u16;
    let make = |vk: u16, scan: u16, flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(vk),
                wScan: scan,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: NANO_WIN_MASK_EXTRA_INFO,
            },
        },
    };
    let inputs = [
        make(VK_MASKED_START_SUPPRESS, 0, KEYBD_EVENT_FLAGS(0)),
        make(VK_MASKED_START_SUPPRESS, 0, KEYEVENTF_KEYUP),
        make(win_vk, win_scan, KEYEVENTF_EXTENDEDKEY | KEYEVENTF_KEYUP),
    ];
    let sent = unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    if sent as usize == inputs.len() {
        return true;
    }
    let release_only = [inputs[2]];
    let sent_up = unsafe { SendInput(&release_only, size_of::<INPUT>() as i32) };
    if sent_up == 1 {
        crate::log_warn(format!(
            "WinStartMenuHook SendInput masked Win UP fell back to raw Win UP (vk=0x{win_vk:x}, sent={sent}/3)"
        ));
        return true;
    }
    crate::log_warn(format!(
        "WinStartMenuHook SendInput masked Win UP blocked (vk=0x{win_vk:x}, sent={sent}/3, fallback={sent_up}/1)"
    ));
    false
}

/// Retries any UIPI-blocked masked `Win UP` release once Windows allows it (or clears it if
/// `gafAsyncKeyState` already reports the key up). Must ONLY be called outside `WH_KEYBOARD_LL`.
pub(super) fn retry_pending_mask_release_if_needed() {
    let Some(vk) = take_pending_mask_retry() else {
        return;
    };
    if !is_vk_async_down(vk) {
        return;
    }
    if !send_masked_win_key_up(vk) && is_vk_async_down(vk) {
        record_mask_retry(vk);
    }
}

/// Evaluates a raw non-injected `WH_KEYBOARD_LL` event under zero-synthetic-`Win`-DOWN
/// interception.
///
/// - Physical `Win DOWN` ALWAYS returns [`SoloWinAction::PassThrough`].
/// - Non-`Win` chord partner keys ALWAYS return [`SoloWinAction::PassThrough`] (marking the active
///   hold dirty so `Win UP` also passes through natively).
/// - Physical `Win UP` returns [`SoloWinAction::MaskAndTrigger`] or [`SoloWinAction::MaskOnly`]
///   only when the hold was clean (solo tap, long solo hold, or internally consumed `Win+E`/`Win+X`).
pub(super) fn evaluate_solo_win_event(
    msg: u32,
    vk_code: u32,
    other_mods_down: bool,
    fg_hwnd: isize,
    timestamp: u32,
) -> SoloWinAction {
    if is_ignored_non_chord_vk(vk_code) {
        return SoloWinAction::PassThrough;
    }
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;

    if !is_win_vk(vk_code) {
        if is_down && PENDING_WIN_VK.load(Ordering::Acquire) != 0 {
            WIN_DIRTY.store(true, Ordering::Release);
            WIN_LAST_EVENT_AT.store(timestamp, Ordering::Release);
        }
        return SoloWinAction::PassThrough;
    }

    if is_down {
        let current = PENDING_WIN_VK.load(Ordering::Acquire);
        let last_at = WIN_LAST_EVENT_AT.load(Ordering::Acquire);
        let down_fg = WIN_DOWN_FG_HWND.load(Ordering::Acquire);
        let focus_shifted = down_fg != 0 && fg_hwnd != 0 && down_fg != fg_hwnd;
        let idle_gap = timestamp.wrapping_sub(last_at);
        let stale = current != 0
            && (idle_gap > SOLO_WIN_REPEAT_MAX_GAP_MS
                || (focus_shifted && (!WIN_DIRTY.load(Ordering::Acquire) || idle_gap > 250)));

        if current == 0 || stale {
            if stale {
                reset_solo_win_tracking();
            }
            if other_mods_down {
                return SoloWinAction::PassThrough;
            }
            PENDING_WIN_VK.store(vk_code, Ordering::Release);
            WIN_DIRTY.store(false, Ordering::Release);
            WIN_CHORD_CONSUMED.store(false, Ordering::Release);
            WIN_DOWN_AT.store(timestamp, Ordering::Release);
            WIN_LAST_EVENT_AT.store(timestamp, Ordering::Release);
            WIN_DOWN_FG_HWND.store(fg_hwnd, Ordering::Release);
            HAS_MASKED_WIN_UP.store(false, Ordering::Release);
            return SoloWinAction::PassThrough;
        }

        WIN_LAST_EVENT_AT.store(timestamp, Ordering::Release);
        if current != vk_code {
            // Opposite Win key pressed while the first Win key is held: not a solo tap.
            WIN_DIRTY.store(true, Ordering::Release);
        }
        return SoloWinAction::PassThrough;
    }

    if !is_up {
        return SoloWinAction::PassThrough;
    }

    let pending = PENDING_WIN_VK.load(Ordering::Acquire);
    if pending == 0 || pending != vk_code {
        return SoloWinAction::PassThrough;
    }

    let dirty = WIN_DIRTY.load(Ordering::Acquire);
    let consumed = WIN_CHORD_CONSUMED.load(Ordering::Acquire);
    let down_at = WIN_DOWN_AT.load(Ordering::Acquire);

    PENDING_WIN_VK.store(0, Ordering::Release);
    WIN_DIRTY.store(false, Ordering::Release);
    WIN_CHORD_CONSUMED.store(false, Ordering::Release);
    WIN_DOWN_AT.store(0, Ordering::Release);
    WIN_LAST_EVENT_AT.store(0, Ordering::Release);
    WIN_DOWN_FG_HWND.store(0, Ordering::Release);

    if dirty {
        return SoloWinAction::PassThrough;
    }

    LAST_MASKED_WIN_UP_AT.store(timestamp, Ordering::Release);
    HAS_MASKED_WIN_UP.store(true, Ordering::Release);

    let win_vk = vk_code as u16;
    if consumed || other_mods_down || timestamp.wrapping_sub(down_at) > SOLO_WIN_MAX_HOLD_MS {
        return SoloWinAction::MaskOnly(win_vk);
    }
    SoloWinAction::MaskAndTrigger(win_vk)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;

    static STATE_TEST_LOCK: Mutex<()> = Mutex::new(());

    fn clear_all_state_for_test() {
        reset_solo_win_tracking();
        PENDING_MASK_RETRY_VK.store(0, Ordering::SeqCst);
        LAST_MASKED_WIN_UP_AT.store(0, Ordering::SeqCst);
    }

    #[test]
    fn solo_lwin_tap_passes_down_and_masks_up_repeatedly() {
        let _guard = STATE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_all_state_for_test();
        let lwin = u32::from(VK_LWIN.0);

        assert_eq!(
            evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 1000),
            SoloWinAction::PassThrough
        );
        assert!(is_win_pending_clean());
        // Auto-repeat preserves original down timestamp and stays clean.
        assert_eq!(
            evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 1400),
            SoloWinAction::PassThrough
        );
        assert_eq!(
            evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x100, 1500),
            SoloWinAction::MaskAndTrigger(VK_LWIN.0)
        );
        assert!(!is_win_pending());
        assert!(is_in_masked_win_up_settle_window(1520));
        assert!(!is_in_masked_win_up_settle_window(1600));

        // Immediate second tap while Nano Start Menu (`apps_launcher`) has foreground focus
        // MUST also return `MaskAndTrigger` (never leaking native Start Menu).
        assert_eq!(
            evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x200, 1800),
            SoloWinAction::PassThrough
        );
        assert_eq!(
            evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x200, 1860),
            SoloWinAction::MaskAndTrigger(VK_LWIN.0)
        );
    }

    #[test]
    fn all_system_chords_stay_100_percent_native_passthrough_with_zero_sendinput() {
        let _guard = STATE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_all_state_for_test();
        let lwin = u32::from(VK_LWIN.0);

        // Win+D
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 2000), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, b'D' as u32, false, 0x100, 2040), SoloWinAction::PassThrough);
        assert!(is_win_dirty());
        assert!(!is_win_pending_clean());
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, b'D' as u32, false, 0x100, 2070), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x100, 2100), SoloWinAction::PassThrough);
        assert!(!is_win_pending());

        // Win+Shift+S (3-key chord with modifier partner — ZERO synthetic Shift or Win DOWN!)
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 3000), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, 0xA0, true, 0x100, 3020), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, b'S' as u32, true, 0x100, 3050), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, b'S' as u32, true, 0x100, 3080), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, 0xA0, false, 0x100, 3100), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x100, 3120), SoloWinAction::PassThrough);

        // Multi-step Win+Left -> Win+Up held past 2 seconds stays dirty and passes Win UP natively.
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 5000), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, 0x25, false, 0x100, 5100), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 5600), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, 0x26, false, 0x100, 6200), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 6800), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x100, 7400), SoloWinAction::PassThrough);
    }

    #[test]
    fn win_e_and_win_x_consumed_holds_mask_win_up_without_toggling_start_menu() {
        let _guard = STATE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_all_state_for_test();
        let lwin = u32::from(VK_LWIN.0);

        // Clean Win+E -> MaskOnly(VK_LWIN) on Win UP (atomic [0xE8, Win UP], zero Start Menu leak).
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 3000), SoloWinAction::PassThrough);
        mark_solo_win_consumed();
        assert!(is_win_pending_clean());
        assert_eq!(
            evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x100, 3120),
            SoloWinAction::MaskOnly(VK_LWIN.0)
        );
        assert!(!is_win_pending());

        // If user holds Win, presses Win+E, then ALSO presses Win+D before releasing Win:
        // D marks the hold dirty so Win+D works natively and Win UP passes through.
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 4000), SoloWinAction::PassThrough);
        mark_solo_win_consumed();
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, b'D' as u32, false, 0x100, 4080), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x100, 4150), SoloWinAction::PassThrough);
    }

    #[test]
    fn dropped_win_up_after_win_l_or_uac_never_sticks_and_recovers_on_next_win_tap() {
        let _guard = STATE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_all_state_for_test();
        let lwin = u32::from(VK_LWIN.0);

        // Win+L enters lock screen; L UP and Win UP are lost on the secure desktop.
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 1000), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, b'L' as u32, false, 0x100, 1040), SoloWinAction::PassThrough);

        // After unlock, normal typing passes through 100% natively (never converted into Win+<key>).
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, b'H' as u32, false, 0x200, 5000), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, b'H' as u32, false, 0x200, 5040), SoloWinAction::PassThrough);

        // Next fresh solo Win tap self-heals immediately and triggers Nano Start Menu cleanly.
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x200, 6000), SoloWinAction::PassThrough);
        assert_eq!(
            evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x200, 6080),
            SoloWinAction::MaskAndTrigger(VK_LWIN.0)
        );

        // Dropped Win UP after solo Win into UAC (focus shift) also recovers on next Win tap.
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x200, 7000), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x300, 7100), SoloWinAction::PassThrough);
        assert_eq!(
            evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x300, 7160),
            SoloWinAction::MaskAndTrigger(VK_LWIN.0)
        );
    }

    #[test]
    fn preheld_modifier_passes_through_and_long_solo_hold_masks_without_toggling() {
        let _guard = STATE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_all_state_for_test();
        let rwin = u32::from(VK_RWIN.0);

        // Ctrl+Win+Left: Win DOWN with pre-held modifier never arms solo Win tracking.
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, rwin, true, 0x100, 3000), SoloWinAction::PassThrough);
        assert!(!is_win_pending());
        assert_eq!(evaluate_solo_win_event(WM_KEYUP, rwin, true, 0x100, 3100), SoloWinAction::PassThrough);

        // Long solo Win hold (> SOLO_WIN_MAX_HOLD_MS) masks Win UP without toggling Nano Start Menu
        // AND without leaking Windows' native Start Menu.
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, rwin, false, 0x100, 5000), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, rwin, false, 0x100, 5600), SoloWinAction::PassThrough);
        assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, rwin, false, 0x100, 6200), SoloWinAction::PassThrough);
        assert_eq!(
            evaluate_solo_win_event(WM_KEYUP, rwin, false, 0x100, 5000 + SOLO_WIN_MAX_HOLD_MS + 300),
            SoloWinAction::MaskOnly(VK_RWIN.0)
        );
    }

    #[test]
    fn ime_and_sentinel_vks_never_dirty_solo_win_tap() {
        let _guard = STATE_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        clear_all_state_for_test();
        let lwin = u32::from(VK_LWIN.0);
        let ignored = [
            0x00,
            0x01,
            0x04,
            0x15,
            0x16,
            0x19,
            0x1A,
            0x1C,
            0x1D,
            0x1F,
            0xE5,
            0xE7,
            u32::from(VK_MASKED_START_SUPPRESS),
            0xF5,
            0xFF,
        ];

        for ignored_vk in ignored {
            assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, lwin, false, 0x100, 7000), SoloWinAction::PassThrough);
            assert_eq!(evaluate_solo_win_event(WM_KEYDOWN, ignored_vk, false, 0x100, 7020), SoloWinAction::PassThrough);
            assert!(is_win_pending_clean());
            assert_eq!(
                evaluate_solo_win_event(WM_KEYUP, lwin, false, 0x100, 7050),
                SoloWinAction::MaskAndTrigger(VK_LWIN.0)
            );
        }
    }
}
