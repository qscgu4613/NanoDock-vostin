//! Pure `Win+E`, `Ctrl+Shift+Esc`, and physical non-`Win` modifier state machines shared by
//! `win_e_state.rs`'s unified `WH_KEYBOARD_LL` pump.

use std::mem::size_of;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering};

use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT,
    KEYEVENTF_KEYUP, SendInput, VIRTUAL_KEY, VK_CONTROL, VK_LCONTROL, VK_LMENU, VK_LSHIFT,
    VK_LWIN, VK_MENU, VK_RCONTROL, VK_RMENU, VK_RSHIFT, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
};

use super::win_start_state::VK_MASKED_START_SUPPRESS;

pub(super) const VK_E_CODE: u32 = b'E' as u32;
pub(super) const VK_ESCAPE_CODE: u32 = 0x1B;

/// Returns `true` iff `vk_code` can participate in `Win+E`, solo `Win`, or `Ctrl+Shift+Esc`.
/// All other keys short-circuit with 0 `GetAsyncKeyState` syscalls.
#[inline]
pub(super) const fn is_watched_kbd_ll_vk(vk_code: u32) -> bool {
    vk_code == (VK_LWIN.0 as u32)
        || vk_code == (VK_RWIN.0 as u32)
        || vk_code == VK_E_CODE
        || vk_code == VK_ESCAPE_CODE
}

static WIN_E_LWIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_E_RWIN_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_E_KEY_DOWN: AtomicBool = AtomicBool::new(false);
static WIN_E_KEY_DOWN_AT: AtomicU32 = AtomicU32::new(0);
/// Set when a fresh `LWin`/`RWin` key-down arrives while `WIN_E_KEY_DOWN` is still latched from an
/// earlier press whose `E UP` was dropped (e.g. across window close / focus handoff / UAC).
static WIN_E_FRESH_WIN_SINCE_E: AtomicBool = AtomicBool::new(false);
static WIN_CONFIRMED_AT: AtomicU32 = AtomicU32::new(0);
const WIN_GRACE_MS: u32 = 1_200;
const WIN_E_KEY_STALE_MS: u32 = 4_000;

/// Bitmask of **physical** (non-injected) `Ctrl`/`Alt`/`Shift` keys observed by `WH_KEYBOARD_LL`.
/// Tracking physical transitions directly avoids `GetAsyncKeyState` focus-handoff lag (e.g. closing
/// NanoFiles with `Ctrl+W`/`Alt+F4` and immediately pressing `Win+E`) and is 100% immune to
/// synthetic `SendInput(VK_LMENU | KEYEVENTF_EXTENDEDKEY)` pulses from `winit::force_window_active`.
static PHYSICAL_OTHER_MODS: AtomicU8 = AtomicU8::new(0);
static PHYSICAL_OTHER_MODS_AT: AtomicU32 = AtomicU32::new(0);
const PHYSICAL_MOD_STALE_RECONCILE_MS: u32 = 1_500;
const MOD_BIT_LSHIFT: u8 = 1 << 0;
const MOD_BIT_RSHIFT: u8 = 1 << 1;
const MOD_BIT_LCTRL: u8 = 1 << 2;
const MOD_BIT_RCTRL: u8 = 1 << 3;
const MOD_BIT_LALT: u8 = 1 << 4;
const MOD_BIT_RALT: u8 = 1 << 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum WinEKeyAction {
    PassThrough,
    Suppress,
    TriggerAndSuppress,
}

pub(super) fn reset_win_e_key_tracking() {
    WIN_CONFIRMED_AT.store(0, Ordering::Release);
    WIN_E_LWIN_DOWN.store(false, Ordering::Release);
    WIN_E_RWIN_DOWN.store(false, Ordering::Release);
    WIN_E_KEY_DOWN.store(false, Ordering::Release);
    WIN_E_KEY_DOWN_AT.store(0, Ordering::Release);
    WIN_E_FRESH_WIN_SINCE_E.store(false, Ordering::Release);
}

#[inline]
pub(super) fn clear_win_e_tracked_win_on_other_keydown() {
    if WIN_E_LWIN_DOWN.load(Ordering::Relaxed) {
        WIN_E_LWIN_DOWN.store(false, Ordering::Release);
    }
    if WIN_E_RWIN_DOWN.load(Ordering::Relaxed) {
        WIN_E_RWIN_DOWN.store(false, Ordering::Release);
    }
}

#[inline]
pub(super) fn reset_physical_other_mods() {
    PHYSICAL_OTHER_MODS.store(0, Ordering::Release);
    PHYSICAL_OTHER_MODS_AT.store(0, Ordering::Release);
}

#[inline]
fn other_mod_vk_bit(vk_code: u32) -> u8 {
    match vk_code {
        v if v == u32::from(VK_LSHIFT.0) => MOD_BIT_LSHIFT,
        v if v == u32::from(VK_RSHIFT.0) => MOD_BIT_RSHIFT,
        v if v == u32::from(VK_LCONTROL.0) => MOD_BIT_LCTRL,
        v if v == u32::from(VK_RCONTROL.0) => MOD_BIT_RCTRL,
        v if v == u32::from(VK_LMENU.0) => MOD_BIT_LALT,
        v if v == u32::from(VK_RMENU.0) => MOD_BIT_RALT,
        _ => 0,
    }
}

/// Updates the physical (non-injected) `Ctrl`/`Alt`/`Shift` bitmask synchronously inside
/// `WH_KEYBOARD_LL`. Fast-paths all non-modifier keys in a single range check (0 atomics/syscalls).
#[inline]
pub(super) fn update_physical_other_mod_state(msg: u32, vk_code: u32, timestamp: u32) {
    if !(0xA0..=0xA5).contains(&vk_code) {
        return;
    }
    let bit = other_mod_vk_bit(vk_code);
    if bit == 0 {
        return;
    }
    if msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN {
        PHYSICAL_OTHER_MODS.fetch_or(bit, Ordering::AcqRel);
        PHYSICAL_OTHER_MODS_AT.store(timestamp, Ordering::Release);
    } else if msg == WM_KEYUP || msg == WM_SYSKEYUP {
        PHYSICAL_OTHER_MODS.fetch_and(!bit, Ordering::AcqRel);
    }
}

#[inline]
pub(super) fn reconcile_stale_physical_other_mods(
    now_ms: u32,
    is_vk_async_down: impl Fn(u16) -> bool,
) -> u8 {
    let mut mask = PHYSICAL_OTHER_MODS.load(Ordering::Acquire);
    if mask == 0 {
        return 0;
    }
    let down_at = PHYSICAL_OTHER_MODS_AT.load(Ordering::Acquire);
    if now_ms.wrapping_sub(down_at) <= PHYSICAL_MOD_STALE_RECONCILE_MS {
        return mask;
    }
    let checks: [(u8, u16); 6] = [
        (MOD_BIT_LSHIFT, VK_LSHIFT.0),
        (MOD_BIT_RSHIFT, VK_RSHIFT.0),
        (MOD_BIT_LCTRL, VK_LCONTROL.0),
        (MOD_BIT_RCTRL, VK_RCONTROL.0),
        (MOD_BIT_LALT, VK_LMENU.0),
        (MOD_BIT_RALT, VK_RMENU.0),
    ];
    let mut clear_bits = 0u8;
    for (bit, vk) in checks {
        if (mask & bit) != 0 && !is_vk_async_down(vk) {
            clear_bits |= bit;
        }
    }
    if clear_bits != 0 {
        mask = PHYSICAL_OTHER_MODS.fetch_and(!clear_bits, Ordering::AcqRel) & !clear_bits;
    }
    mask
}

#[inline]
pub(super) fn query_physical_other_mods_down(now_ms: u32) -> bool {
    reconcile_stale_physical_other_mods(now_ms, |vk| unsafe {
        (GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000) != 0
    }) != 0
}

#[inline]
pub(super) fn query_async_win_down() -> bool {
    let down = |vk: u16| unsafe { (GetAsyncKeyState(i32::from(vk)) as u16 & 0x8000) != 0 };
    down(VK_LWIN.0) || down(VK_RWIN.0)
}

pub(super) fn evaluate_win_e_key_event(
    msg: u32,
    vk_code: u32,
    async_win_down: bool,
    other_mods_down: bool,
    timestamp: u32,
) -> WinEKeyAction {
    let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
    let is_up = msg == WM_KEYUP || msg == WM_SYSKEYUP;
    if vk_code == u32::from(VK_MASKED_START_SUPPRESS) {
        return WinEKeyAction::PassThrough;
    }
    if vk_code == u32::from(VK_LWIN.0) || vk_code == u32::from(VK_RWIN.0) {
        let held = if vk_code == u32::from(VK_LWIN.0) {
            &WIN_E_LWIN_DOWN
        } else {
            &WIN_E_RWIN_DOWN
        };
        let was_held = held.swap(is_down, Ordering::AcqRel);
        if is_down {
            WIN_CONFIRMED_AT.store(timestamp, Ordering::Release);
            if !was_held && WIN_E_KEY_DOWN.load(Ordering::Acquire) {
                // A brand-new physical `Win` press started while `WIN_E_KEY_DOWN` was still set
                // from an earlier press whose `E UP` was missed -> allow the upcoming `E DOWN` to
                // self-heal immediately instead of silently swallowing `Win+E`.
                WIN_E_FRESH_WIN_SINCE_E.store(true, Ordering::Release);
            }
        }
        return WinEKeyAction::PassThrough;
    }
    if vk_code != VK_E_CODE {
        if is_down {
            WIN_E_LWIN_DOWN.store(false, Ordering::Release);
            WIN_E_RWIN_DOWN.store(false, Ordering::Release);
        }
        return WinEKeyAction::PassThrough;
    }
    if is_up {
        // E-up ends just this press. Win may still be held while focus moves
        // to a new window and the next asynchronous modifier sample lags.
        let swallowed = WIN_E_KEY_DOWN.swap(false, Ordering::AcqRel);
        WIN_E_KEY_DOWN_AT.store(0, Ordering::Release);
        WIN_E_FRESH_WIN_SINCE_E.store(false, Ordering::Release);
        let tracked_win =
            WIN_E_LWIN_DOWN.load(Ordering::Acquire) || WIN_E_RWIN_DOWN.load(Ordering::Acquire);
        if swallowed && (async_win_down || tracked_win) {
            WIN_CONFIRMED_AT.store(timestamp, Ordering::Release);
        }
        return if swallowed {
            WinEKeyAction::Suppress
        } else {
            WinEKeyAction::PassThrough
        };
    }
    if !is_down {
        return WinEKeyAction::PassThrough;
    }
    let tracked_win =
        WIN_E_LWIN_DOWN.load(Ordering::Acquire) || WIN_E_RWIN_DOWN.load(Ordering::Acquire);
    // Auto-repeat belongs to the original E press even after Win-up, but self-heal immediately if
    // a fresh `Win DOWN` occurred since `WIN_E_KEY_DOWN_AT` OR if the hold exceeded
    // `WIN_E_KEY_STALE_MS` (regardless of `tracked_win`), so a dropped `E UP` across focus/window
    // close transitions can never wedge `Win+E` or leak a solo Start Menu trigger.
    if WIN_E_KEY_DOWN.load(Ordering::Acquire) {
        let down_at = WIN_E_KEY_DOWN_AT.load(Ordering::Acquire);
        let fresh_win = WIN_E_FRESH_WIN_SINCE_E.load(Ordering::Acquire);
        let stale = fresh_win || timestamp.wrapping_sub(down_at) > WIN_E_KEY_STALE_MS;
        if stale {
            WIN_E_KEY_DOWN.store(false, Ordering::Release);
            WIN_E_KEY_DOWN_AT.store(0, Ordering::Release);
            WIN_E_FRESH_WIN_SINCE_E.store(false, Ordering::Release);
        } else {
            return WinEKeyAction::Suppress;
        }
    }
    let recent_win = tracked_win
        && timestamp.wrapping_sub(WIN_CONFIRMED_AT.load(Ordering::Acquire)) <= WIN_GRACE_MS;
    if other_mods_down || !(async_win_down || recent_win) {
        reset_win_e_key_tracking();
        return WinEKeyAction::PassThrough;
    }
    // Always refresh confirmation timestamp on trigger (including when GetAsyncKeyState lags
    // right after a NanoFiles focus handoff) so repeated Win+E presses never alternate to Explorer.
    WIN_CONFIRMED_AT.store(timestamp, Ordering::Release);
    WIN_E_KEY_DOWN.store(true, Ordering::Release);
    WIN_E_KEY_DOWN_AT.store(timestamp, Ordering::Release);
    WIN_E_FRESH_WIN_SINCE_E.store(false, Ordering::Release);
    WinEKeyAction::TriggerAndSuppress
}

/// Sends a harmless masked key (`vk = 0xE8` down + up) while `Win` is held so releasing `Win`
/// does not pop open the Windows Start menu (AutoHotkey `#MenuMaskKey` standard technique).
pub(super) fn send_start_menu_suppress_masked_key() {
    let make = |flags: KEYBD_EVENT_FLAGS| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: VIRTUAL_KEY(VK_MASKED_START_SUPPRESS),
                wScan: 0,
                dwFlags: flags,
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let inputs = [make(KEYBD_EVENT_FLAGS(0)), make(KEYEVENTF_KEYUP)];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

/// Pure predicate returning `true` iff the keyboard event matches `Ctrl+Shift+Esc` (no Alt/Win).
#[inline]
pub fn is_ctrl_shift_esc_chord(vk: u32, ctrl: bool, shift: bool, alt: bool, win: bool) -> bool {
    vk == VK_ESCAPE_CODE && ctrl && shift && !alt && !win
}

/// Evaluates a raw `WH_KEYBOARD_LL` event against the live async modifier state for `Ctrl+Shift+Esc`.
pub(super) fn evaluate_ctrl_shift_esc_event(msg: u32, vk_code: u32) -> bool {
    if msg != WM_KEYDOWN && msg != WM_SYSKEYDOWN {
        return false;
    }
    let down = |vk: u16| unsafe { GetAsyncKeyState(i32::from(vk)) < 0 };
    let ctrl = down(VK_CONTROL.0);
    let shift = down(VK_SHIFT.0);
    let alt = down(VK_MENU.0);
    let win = down(VK_LWIN.0) || down(VK_RWIN.0);
    is_ctrl_shift_esc_chord(vk_code, ctrl, shift, alt, win)
}
