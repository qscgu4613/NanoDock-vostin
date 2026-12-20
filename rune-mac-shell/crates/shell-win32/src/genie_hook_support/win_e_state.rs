//! Shared `WH_KEYBOARD_LL` pump, key-state tracking, and Start-menu suppression helper for
//! [`CtrlShiftEscHook`] and [`WinEHotkeyHook`].

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, OnceLock};
use std::thread::JoinHandle;
use std::time::Duration;

use windows::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Threading::{
    GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_HIGHEST,
    THREAD_PRIORITY_TIME_CRITICAL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, DispatchMessageW, GetForegroundWindow, GetMessageW, HHOOK, KBDLLHOOKSTRUCT,
    LLKHF_INJECTED, MSG, PM_NOREMOVE, PeekMessageW, PostThreadMessageW, UnhookWindowsHookEx,
    WM_KEYDOWN, WM_QUIT, WM_SYSKEYDOWN,
};

pub use super::win_e_fsm::is_ctrl_shift_esc_chord;
pub(super) use super::win_e_fsm::{
    VK_E_CODE, VK_ESCAPE_CODE, clear_win_e_tracked_win_on_other_keydown,
    evaluate_ctrl_shift_esc_event, evaluate_win_e_key_event, is_watched_kbd_ll_vk,
    query_async_win_down, query_physical_other_mods_down, reset_physical_other_mods,
    reset_win_e_key_tracking, send_start_menu_suppress_masked_key, update_physical_other_mod_state,
    WinEKeyAction,
};
#[cfg(test)]
pub(super) use super::win_e_fsm::reconcile_stale_physical_other_mods;
use super::win_start_state::{
    MASK_RETRY_POLL_MS, MaskWorkerCommand, SoloWinAction, evaluate_solo_win_event,
    has_pending_mask_retry, is_in_masked_win_up_settle_window, is_win_dirty, is_win_pending,
    is_win_pending_clean, is_win_vk, mark_solo_win_consumed, mark_solo_win_dirty,
    record_mask_retry, reset_solo_win_tracking, retry_pending_mask_release_if_needed,
    send_masked_win_key_up,
};
use crate::{Result, ShellWin32Error};

const KBD_LL_RENEWAL_INTERVAL_MS: u32 = 30_000;

#[inline]
fn current_fg_hwnd() -> isize {
    unsafe { GetForegroundWindow() }.0 as isize
}

static CTRL_SHIFT_ESC_TX: OnceLock<std::sync::Mutex<Option<SyncSender<()>>>> = OnceLock::new();
pub(super) static ACTIVE_CTRL_SHIFT_ESC_HOOKS: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_WIN_E_HOOKS: AtomicUsize = AtomicUsize::new(0);
static ACTIVE_WIN_START_HOOKS: AtomicUsize = AtomicUsize::new(0);
static WIN_E_HOOK_TX: OnceLock<std::sync::Mutex<Option<mpsc::Sender<bool>>>> = OnceLock::new();
static WIN_START_TOGGLE_TX: OnceLock<std::sync::Mutex<Option<mpsc::Sender<()>>>> = OnceLock::new();
static WIN_START_MASK_TX: OnceLock<std::sync::Mutex<Option<mpsc::Sender<MaskWorkerCommand>>>> =
    OnceLock::new();
pub(super) static WIN_E_PUMP_TID: AtomicU32 = AtomicU32::new(0);
pub(super) static WIN_E_HOOK_HANDLE: AtomicUsize = AtomicUsize::new(0);

pub(super) static SHARED_KBD_HOOK_HANDLE: AtomicUsize = AtomicUsize::new(0);
pub(super) static SHARED_KBD_PUMP_TID: AtomicU32 = AtomicU32::new(0);
static KBD_RENEWAL_OVERLAP: AtomicBool = AtomicBool::new(false);
static LAST_RENEWAL_EVENT_SIG: AtomicU64 = AtomicU64::new(0);
static LAST_RENEWAL_SUPPRESSED: AtomicBool = AtomicBool::new(false);

struct SharedKbdLlPump {
    ref_count: usize,
    pump_thread: Option<JoinHandle<()>>,
}

static SHARED_KBD_PUMP: OnceLock<std::sync::Mutex<SharedKbdLlPump>> = OnceLock::new();

fn shared_kbd_pump_slot() -> &'static std::sync::Mutex<SharedKbdLlPump> {
    SHARED_KBD_PUMP.get_or_init(|| {
        std::sync::Mutex::new(SharedKbdLlPump {
            ref_count: 0,
            pump_thread: None,
        })
    })
}

fn ctrl_shift_esc_tx_slot() -> &'static std::sync::Mutex<Option<SyncSender<()>>> {
    CTRL_SHIFT_ESC_TX.get_or_init(|| std::sync::Mutex::new(None))
}

fn win_e_tx_slot() -> &'static std::sync::Mutex<Option<mpsc::Sender<bool>>> {
    WIN_E_HOOK_TX.get_or_init(|| std::sync::Mutex::new(None))
}

fn win_start_toggle_tx_slot() -> &'static std::sync::Mutex<Option<mpsc::Sender<()>>> {
    WIN_START_TOGGLE_TX.get_or_init(|| std::sync::Mutex::new(None))
}

fn win_start_mask_tx_slot() -> &'static std::sync::Mutex<Option<mpsc::Sender<MaskWorkerCommand>>> {
    WIN_START_MASK_TX.get_or_init(|| std::sync::Mutex::new(None))
}

#[inline]
fn send_win_start_toggle() -> bool {
    win_start_toggle_tx_slot()
        .try_lock()
        .is_ok_and(|slot| slot.as_ref().is_some_and(|tx| tx.send(()).is_ok()))
}

#[inline]
fn send_win_mask_cmd(cmd: MaskWorkerCommand) -> bool {
    win_start_mask_tx_slot()
        .try_lock()
        .is_ok_and(|slot| slot.as_ref().is_some_and(|tx| tx.send(cmd).is_ok()))
}

#[inline]
fn pack_kbd_event_sig(msg: u32, vk: u32, scan: u32, time: u32) -> u64 {
    ((u64::from(msg & 0xFFFF)) << 48)
        | ((u64::from(vk & 0xFF)) << 40)
        | ((u64::from(scan & 0xFF)) << 32)
        | u64::from(time)
}

fn clear_win_start_tx_slots() {
    if let Ok(mut slot) = win_start_toggle_tx_slot().lock() {
        *slot = None;
    }
    if let Ok(mut slot) = win_start_mask_tx_slot().lock() {
        *slot = None;
    }
}

fn handle_watched_kbd_ll_event(msg: u32, vk: u32, kb: &KBDLLHOOKSTRUCT) -> bool {
    if vk == VK_ESCAPE_CODE {
        if ACTIVE_CTRL_SHIFT_ESC_HOOKS.load(Ordering::Acquire) > 0
            && evaluate_ctrl_shift_esc_event(msg, vk)
            && let Ok(guard) = ctrl_shift_esc_tx_slot().try_lock()
            && let Some(tx) = guard.as_ref()
        {
            let _ = tx.try_send(());
            return true;
        }
        if (msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN) && is_win_pending() {
            mark_solo_win_dirty(kb.time);
        }
        return false;
    }
    if vk == VK_E_CODE {
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        let win_pending = is_win_pending();
        let other = query_physical_other_mods_down(kb.time);
        let win_e_active = ACTIVE_WIN_E_HOOKS.load(Ordering::Acquire) > 0;
        if win_e_active {
            let effective_win = win_pending
                || (!is_in_masked_win_up_settle_window(kb.time) && query_async_win_down());
            let action = evaluate_win_e_key_event(msg, vk, effective_win, other, kb.time);
            if crate::logger::is_debug_log_enabled() && (win_pending || effective_win) {
                crate::log_info_fmt!(
                    "WinEHotkeyHook action={action:?} msg=0x{msg:x} win_pending={win_pending} effective_win={effective_win} other_mods={other}"
                );
            }
            match action {
                WinEKeyAction::Suppress => {
                    if win_pending && is_down {
                        mark_solo_win_consumed();
                    }
                    return true;
                }
                WinEKeyAction::TriggerAndSuppress => {
                    let win_start_will_mask = ACTIVE_WIN_START_HOOKS.load(Ordering::Acquire) > 0
                        && is_win_pending_clean();
                    if win_pending {
                        mark_solo_win_consumed();
                    }
                    let sent = win_e_tx_slot().try_lock().is_ok_and(|slot| {
                        slot.as_ref()
                            .is_some_and(|tx| tx.send(!win_start_will_mask).is_ok())
                    });
                    if !sent {
                        reset_win_e_key_tracking();
                    }
                    return sent;
                }
                WinEKeyAction::PassThrough => {}
            }
        }
        if is_down && win_pending {
            mark_solo_win_dirty(kb.time);
        }
        return false;
    }
    if ACTIVE_WIN_E_HOOKS.load(Ordering::Acquire) > 0 {
        let _ = evaluate_win_e_key_event(msg, vk, false, false, kb.time);
    }
    if is_win_vk(vk) && ACTIVE_WIN_START_HOOKS.load(Ordering::Acquire) > 0 {
        let other = query_physical_other_mods_down(kb.time);
        let fg = current_fg_hwnd();
        let action = evaluate_solo_win_event(msg, vk, other, fg, kb.time);
        if crate::logger::is_debug_log_enabled() {
            crate::log_info_fmt!(
                "WinStartMenuHook action={action:?} msg=0x{msg:x} vk=0x{vk:x} other_mods={other} fg=0x{fg:x}"
            );
        }
        return match action {
            SoloWinAction::PassThrough => false,
            SoloWinAction::MaskOnly(win_vk) => {
                send_win_mask_cmd(MaskWorkerCommand::MaskAndReleaseWin(win_vk))
            }
            SoloWinAction::MaskAndTrigger(win_vk) => {
                let masked = send_win_mask_cmd(MaskWorkerCommand::MaskAndReleaseWin(win_vk));
                if masked {
                    let _ = send_win_start_toggle();
                }
                masked
            }
        };
    }
    false
}

/// Unified `WH_KEYBOARD_LL` callback shared by [`CtrlShiftEscHook`], [`WinEHotkeyHook`], and
/// [`WinStartMenuHook`].
///
/// Fast-path invariants:
/// - First line bypasses `LLKHF_INJECTED` so synthetic `SendInput` (atomic `[0xE8, Win UP]` mask)
///   never re-enters; also observes `WinXHotkeyGuard`'s `0xFF` mask to prevent false Start Menu
///   toggles on `Win+X`.
/// - Never invokes `SendInput` synchronously inside the hook callback and NEVER injects synthetic
///   `Win DOWN` or chord partner `KEY DOWN` anywhere (eliminating stuck-modifier races).
/// - Normal typing keys (`vk` not in `{VK_LWIN, VK_RWIN, 'E', VK_ESCAPE}`) when no `Win` press is
///   active return immediately via `CallNextHookEx` with 1 atomic load, 0 syscalls, and 0 locks.
unsafe extern "system" fn shared_kbd_ll_proc(
    code: i32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if code < 0 || lparam.0 == 0 {
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
    if (kb.flags.0 & LLKHF_INJECTED.0) != 0 {
        // `WinXHotkeyGuard` in `shell-compositor` may swallow physical `'X'` before our hook sees
        // it and inject an unassigned `0xFF` mask key-up; mark the active `Win` hold consumed so
        // releasing `Win` masks cleanly instead of toggling Nano Start Menu.
        if kb.vkCode == 0xFF && is_win_pending() {
            mark_solo_win_consumed();
        }
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }
    let vk = kb.vkCode;
    let msg = wparam.0 as u32;
    let renewal_overlap = KBD_RENEWAL_OVERLAP.load(Ordering::Relaxed);
    let event_sig = if renewal_overlap {
        let sig = pack_kbd_event_sig(msg, vk, kb.scanCode, kb.time);
        if sig != 0 && LAST_RENEWAL_EVENT_SIG.load(Ordering::Acquire) == sig {
            return if LAST_RENEWAL_SUPPRESSED.load(Ordering::Acquire) {
                LRESULT(1)
            } else {
                unsafe { CallNextHookEx(None, code, wparam, lparam) }
            };
        }
        sig
    } else {
        0
    };
    update_physical_other_mod_state(msg, vk, kb.time);
    if !is_watched_kbd_ll_vk(vk) {
        let is_down = msg == WM_KEYDOWN || msg == WM_SYSKEYDOWN;
        if is_down {
            clear_win_e_tracked_win_on_other_keydown();
            if is_win_pending() {
                if is_win_dirty() && !query_async_win_down() {
                    // Self-heal lost `Win UP` (e.g. after `Win+L` lock screen) on first typed key.
                    reset_solo_win_tracking();
                } else {
                    let _ = evaluate_solo_win_event(msg, vk, false, 0, kb.time);
                }
            }
        }
        if renewal_overlap && event_sig != 0 {
            LAST_RENEWAL_SUPPRESSED.store(false, Ordering::Release);
            LAST_RENEWAL_EVENT_SIG.store(event_sig, Ordering::Release);
        }
        return unsafe { CallNextHookEx(None, code, wparam, lparam) };
    }

    let suppress = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        handle_watched_kbd_ll_event(msg, vk, kb)
    }))
    .unwrap_or(false);

    if renewal_overlap && event_sig != 0 {
        LAST_RENEWAL_SUPPRESSED.store(suppress, Ordering::Release);
        LAST_RENEWAL_EVENT_SIG.store(event_sig, Ordering::Release);
    }

    if suppress {
        LRESULT(1)
    } else {
        unsafe { CallNextHookEx(None, code, wparam, lparam) }
    }
}

fn run_shared_kbd_ll_pump(ready_tx: SyncSender<Result<()>>) {
    // Elevate the low-level keyboard hook thread to time-critical priority so rapid Win+E bursts
    // (which spawn concurrent GPU/DX12 windows) never delay WH_KEYBOARD_LL past Windows'
    // LowLevelHooksTimeout and leak a keypress to explorer.exe.
    unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
    }
    let mut msg = MSG::default();
    unsafe {
        let _ = PeekMessageW(&mut msg, None, 0, 0, PM_NOREMOVE);
    }
    reset_physical_other_mods();
    let tid = unsafe { GetCurrentThreadId() };
    let hook = match super::install_low_level_keyboard_hook(Some(shared_kbd_ll_proc)) {
        Ok(h) => h,
        Err(err) => {
            let _ = ready_tx.send(Err(err));
            return;
        }
    };
    let mut raw_hook = hook.0 as usize;
    SHARED_KBD_HOOK_HANDLE.store(raw_hook, Ordering::Release);
    SHARED_KBD_PUMP_TID.store(tid, Ordering::Release);
    let _ = ready_tx.send(Ok(()));

    use windows::Win32::UI::WindowsAndMessaging::{KillTimer, SetTimer, WM_TIMER};
    // Renew low-level hook periodically so Windows timeout detachment self-heals promptly.
    let timer = unsafe { SetTimer(None, 0, KBD_LL_RENEWAL_INTERVAL_MS, None) };
    while unsafe { GetMessageW(&mut msg, None, 0, 0) }.0 > 0 {
        if timer != 0 && msg.message == WM_TIMER && msg.wParam.0 == timer {
            retry_pending_mask_release_if_needed();
            LAST_RENEWAL_EVENT_SIG.store(0, Ordering::Release);
            KBD_RENEWAL_OVERLAP.store(true, Ordering::Release);
            match super::install_low_level_keyboard_hook(Some(shared_kbd_ll_proc)) {
                Ok(next) => {
                    let new_raw = next.0 as usize;
                    if SHARED_KBD_HOOK_HANDLE
                        .compare_exchange(raw_hook, new_raw, Ordering::AcqRel, Ordering::Acquire)
                        .is_err()
                    {
                        KBD_RENEWAL_OVERLAP.store(false, Ordering::Release);
                        unsafe {
                            let _ = UnhookWindowsHookEx(next);
                        }
                        break;
                    }
                    let _ = WIN_E_HOOK_HANDLE.compare_exchange(
                        raw_hook,
                        new_raw,
                        Ordering::AcqRel,
                        Ordering::Acquire,
                    );
                    unsafe {
                        let _ = UnhookWindowsHookEx(HHOOK(raw_hook as *mut c_void));
                    }
                    KBD_RENEWAL_OVERLAP.store(false, Ordering::Release);
                    raw_hook = new_raw;
                }
                Err(err) => {
                    KBD_RENEWAL_OVERLAP.store(false, Ordering::Release);
                    crate::log_warn(format!("WH_KEYBOARD_LL renewal failed: {err}"));
                }
            }
            continue;
        }
        unsafe {
            let _ = DispatchMessageW(&msg);
        }
    }
    if timer != 0 {
        unsafe {
            let _ = KillTimer(None, timer);
        }
    }
    if SHARED_KBD_HOOK_HANDLE
        .compare_exchange(raw_hook, 0, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(raw_hook as *mut c_void));
        }
    }
    let _ = SHARED_KBD_PUMP_TID.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire);
    let _ = WIN_E_HOOK_HANDLE.compare_exchange(raw_hook, 0, Ordering::AcqRel, Ordering::Acquire);
    let _ = WIN_E_PUMP_TID.compare_exchange(tid, 0, Ordering::AcqRel, Ordering::Acquire);
}

fn spawn_shared_kbd_ll_pump() -> Result<JoinHandle<()>> {
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<()>>(1);
    let join_handle = std::thread::Builder::new()
        .name("rune-shared-kbd-ll".to_owned())
        .spawn(move || run_shared_kbd_ll_pump(ready_tx))
        .map_err(|e| ShellWin32Error::InvalidState(format!("spawn rune-shared-kbd-ll: {e}")))?;
    match ready_rx.recv() {
        Ok(Ok(())) => Ok(join_handle),
        Ok(Err(err)) => {
            let _ = join_handle.join();
            Err(err)
        }
        Err(_) => {
            let _ = join_handle.join();
            Err(ShellWin32Error::InvalidState(
                "rune-shared-kbd-ll exited before startup".into(),
            ))
        }
    }
}

fn acquire_shared_kbd_ll_pump(sync_win_e_slots: bool) -> Result<()> {
    let mut stale_thread: Option<JoinHandle<()>> = None;
    {
        let mut state = shared_kbd_pump_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let needs_spawn =
            state.pump_thread.is_none() || SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire) == 0;
        if needs_spawn {
            stale_thread = state.pump_thread.take();
        }
    }
    if let Some(handle) = stale_thread {
        let _ = handle.join();
    }

    let mut state = shared_kbd_pump_slot()
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if state.pump_thread.is_none() || SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire) == 0 {
        let handle = spawn_shared_kbd_ll_pump()?;
        state.pump_thread = Some(handle);
    }
    state.ref_count = state.ref_count.saturating_add(1);
    if sync_win_e_slots {
        WIN_E_HOOK_HANDLE.store(
            SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire),
            Ordering::Release,
        );
        WIN_E_PUMP_TID.store(
            SHARED_KBD_PUMP_TID.load(Ordering::Acquire),
            Ordering::Release,
        );
    }
    Ok(())
}

fn release_shared_kbd_ll_pump(clear_win_e_slots: bool) {
    let (tid_to_quit, thread_to_join) = {
        let mut state = shared_kbd_pump_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if clear_win_e_slots {
            WIN_E_HOOK_HANDLE.store(0, Ordering::Release);
            WIN_E_PUMP_TID.store(0, Ordering::Release);
        }
        state.ref_count = state.ref_count.saturating_sub(1);
        if state.ref_count == 0 {
            let tid = SHARED_KBD_PUMP_TID.swap(0, Ordering::AcqRel);
            (tid, state.pump_thread.take())
        } else {
            (0, None)
        }
    };
    if tid_to_quit != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid_to_quit, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    if let Some(handle) = thread_to_join {
        let _ = handle.join();
    }
}

fn spawn_kbd_worker(
    name: &str,
    on_trigger: impl Fn() + Send + 'static,
) -> Result<(SyncSender<()>, JoinHandle<()>)> {
    let (tx, rx) = mpsc::sync_channel::<()>(4);
    let handle = std::thread::Builder::new()
        .name(name.to_owned())
        .spawn(move || {
            while rx.recv().is_ok() {
                let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(&on_trigger));
            }
        })
        .map_err(|e| ShellWin32Error::InvalidState(format!("spawn {name}: {e}")))?;
    Ok((tx, handle))
}

/// Non-admin, fully reversible `WH_KEYBOARD_LL` hook intercepting `Ctrl+Shift+Esc`.
pub struct CtrlShiftEscHook {
    worker_tx: Option<SyncSender<()>>,
    worker_thread: Option<JoinHandle<()>>,
}

impl CtrlShiftEscHook {
    /// Starts the `Ctrl+Shift+Esc` low-level keyboard hook and async trigger worker.
    pub fn start<F: Fn() + Send + Sync + 'static>(on_trigger: F) -> Result<Self> {
        let (tx, worker_thread) = spawn_kbd_worker("rune-ctrl-shift-esc-worker", on_trigger)?;
        *ctrl_shift_esc_tx_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
        ACTIVE_CTRL_SHIFT_ESC_HOOKS.fetch_add(1, Ordering::AcqRel);
        if let Err(err) = acquire_shared_kbd_ll_pump(false) {
            if ACTIVE_CTRL_SHIFT_ESC_HOOKS.fetch_sub(1, Ordering::AcqRel) <= 1
                && let Ok(mut slot) = ctrl_shift_esc_tx_slot().lock()
            {
                *slot = None;
            }
            drop(tx);
            let handle = worker_thread;
            let _ = handle.join();
            return Err(err);
        }
        Ok(Self {
            worker_tx: Some(tx),
            worker_thread: Some(worker_thread),
        })
    }
}

impl Drop for CtrlShiftEscHook {
    fn drop(&mut self) {
        let prev = ACTIVE_CTRL_SHIFT_ESC_HOOKS
            .try_update(Ordering::AcqRel, Ordering::Acquire, |v| {
                Some(v.saturating_sub(1))
            })
            .unwrap_or(0);
        if prev <= 1
            && let Ok(mut slot) = ctrl_shift_esc_tx_slot().try_lock()
        {
            *slot = None;
        }
        release_shared_kbd_ll_pump(false);
        let _ = self.worker_tx.take();
        if let Some(handle) = self.worker_thread.take() {
            let _ = handle.join();
        }
    }
}

/// Immediately and idempotently uninstalls any active [`WinEHotkeyHook`], [`WinStartMenuHook`],
/// and [`CtrlShiftEscHook`].
pub fn emergency_uninstall_win_e_hook() {
    WIN_E_HOOK_HANDLE.store(0, Ordering::Release);
    WIN_E_PUMP_TID.store(0, Ordering::Release);
    ACTIVE_WIN_E_HOOKS.store(0, Ordering::Release);
    ACTIVE_WIN_START_HOOKS.store(0, Ordering::Release);
    ACTIVE_CTRL_SHIFT_ESC_HOOKS.store(0, Ordering::Release);
    let raw_hook = SHARED_KBD_HOOK_HANDLE.swap(0, Ordering::AcqRel);
    if raw_hook != 0 {
        unsafe {
            let _ = UnhookWindowsHookEx(HHOOK(raw_hook as *mut c_void));
        }
    }
    let tid = SHARED_KBD_PUMP_TID.swap(0, Ordering::AcqRel);
    if tid != 0 {
        unsafe {
            let _ = PostThreadMessageW(tid, WM_QUIT, WPARAM(0), LPARAM(0));
        }
    }
    if let Ok(mut slot) = win_e_tx_slot().try_lock() {
        *slot = None;
    }
    if let Ok(mut slot) = win_start_toggle_tx_slot().try_lock() {
        *slot = None;
    }
    if let Ok(mut slot) = win_start_mask_tx_slot().try_lock() {
        *slot = None;
    }
    if let Ok(mut slot) = ctrl_shift_esc_tx_slot().try_lock() {
        *slot = None;
    }
    reset_physical_other_mods();
    reset_win_e_key_tracking();
    reset_solo_win_tracking();
    retry_pending_mask_release_if_needed();
}

/// Reversible low-level keyboard hook (`WH_KEYBOARD_LL`) that intercepts `Win+E` before `explorer.exe`.
pub struct WinEHotkeyHook {
    dispatch_tx: Option<mpsc::Sender<bool>>,
    dispatch_thread: Option<JoinHandle<()>>,
}

impl WinEHotkeyHook {
    /// The last successful installation. Windows provides no query for silent removal.
    pub fn installed() -> bool {
        WIN_E_HOOK_HANDLE.load(Ordering::Acquire) != 0
            && SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire) != 0
            && ACTIVE_WIN_E_HOOKS.load(Ordering::Acquire) > 0
    }

    /// Installs the shared low-level keyboard hook and asynchronous `Win+E` dispatch thread.
    pub fn install(on_trigger: Arc<dyn Fn() + Send + Sync>) -> Result<Self> {
        reset_win_e_key_tracking();
        // Only distinct presses reach this queue. A busy worker must never
        // cause the next shortcut to fall through to the Windows shell.
        let (tx, rx) = mpsc::channel::<bool>();
        let dispatch_thread = std::thread::Builder::new()
            .name("win-e-hotkey-dispatch".to_owned())
            .spawn(move || {
                // High priority ensures standalone `0xE8` Start-menu mask runs before fast `Win UP`.
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                }
                while let Ok(needs_mask) = rx.recv() {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        // Return the hook's suppression result without waiting for SendInput.
                        if needs_mask {
                            send_start_menu_suppress_masked_key();
                        }
                        on_trigger();
                    }));
                }
            })
            .map_err(|e| {
                ShellWin32Error::InvalidState(format!("spawn win-e-hotkey-dispatch: {e}"))
            })?;
        *win_e_tx_slot().lock().unwrap_or_else(|e| e.into_inner()) = Some(tx.clone());
        ACTIVE_WIN_E_HOOKS.fetch_add(1, Ordering::AcqRel);
        if let Err(err) = acquire_shared_kbd_ll_pump(true) {
            if ACTIVE_WIN_E_HOOKS.fetch_sub(1, Ordering::AcqRel) <= 1
                && let Ok(mut slot) = win_e_tx_slot().lock()
            {
                *slot = None;
            }
            drop(tx);
            let handle = dispatch_thread;
            let _ = handle.join();
            return Err(err);
        }
        Ok(Self {
            dispatch_tx: Some(tx),
            dispatch_thread: Some(dispatch_thread),
        })
    }
}

impl Drop for WinEHotkeyHook {
    fn drop(&mut self) {
        let prev = ACTIVE_WIN_E_HOOKS.load(Ordering::Acquire);
        if prev > 0 && ACTIVE_WIN_E_HOOKS.fetch_sub(1, Ordering::AcqRel) <= 1 {
            if let Ok(mut slot) = win_e_tx_slot().lock() {
                *slot = None;
            }
        } else if prev == 0
            && let Ok(mut slot) = win_e_tx_slot().lock()
        {
            *slot = None;
        }
        release_shared_kbd_ll_pump(true);
        let _ = self.dispatch_tx.take();
        if let Some(handle) = self.dispatch_thread.take() {
            let _ = handle.join();
        }
        reset_win_e_key_tracking();
    }
}

/// Reversible low-level keyboard hook (`WH_KEYBOARD_LL`) that intercepts solo `LWin`/`RWin` taps
/// to toggle the Nano Start Menu while leaving all `Win+<key>` system chords 100% hardware-native.
pub struct WinStartMenuHook {
    toggle_tx: Option<mpsc::Sender<()>>,
    toggle_thread: Option<JoinHandle<()>>,
    mask_tx: Option<mpsc::Sender<MaskWorkerCommand>>,
    mask_thread: Option<JoinHandle<()>>,
}

impl WinStartMenuHook {
    /// Returns `true` while the solo-`Win` low-level keyboard hook and shared pump are active.
    pub fn installed() -> bool {
        SHARED_KBD_HOOK_HANDLE.load(Ordering::Acquire) != 0
            && ACTIVE_WIN_START_HOOKS.load(Ordering::Acquire) > 0
    }

    /// Installs the shared low-level keyboard hook, a dedicated high-priority atomic menu-mask
    /// release thread (never blocked by UI callbacks), and an asynchronous solo-`Win` toggle worker.
    pub fn install(on_trigger: Arc<dyn Fn() + Send + Sync>) -> Result<Self> {
        reset_solo_win_tracking();
        let (toggle_tx, toggle_rx) = mpsc::channel::<()>();
        let toggle_thread = std::thread::Builder::new()
            .name("win-start-menu-toggle".to_owned())
            .spawn(move || {
                while toggle_rx.recv().is_ok() {
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| on_trigger()));
                }
            })
            .map_err(|e| {
                ShellWin32Error::InvalidState(format!("spawn win-start-menu-toggle: {e}"))
            })?;
        let (mask_tx, mask_rx) = mpsc::channel::<MaskWorkerCommand>();
        let mask_thread = match std::thread::Builder::new()
            .name("win-start-mask-release".to_owned())
            .spawn(move || {
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
                }
                loop {
                    let cmd = if has_pending_mask_retry() {
                        match mask_rx.recv_timeout(Duration::from_millis(MASK_RETRY_POLL_MS)) {
                            Ok(cmd) => cmd,
                            Err(mpsc::RecvTimeoutError::Timeout) => {
                                retry_pending_mask_release_if_needed();
                                continue;
                            }
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match mask_rx.recv() {
                            Ok(cmd) => cmd,
                            Err(_) => break,
                        }
                    };
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| match cmd {
                        MaskWorkerCommand::MaskAndReleaseWin(win_vk) => {
                            if !send_masked_win_key_up(win_vk) {
                                record_mask_retry(win_vk);
                            }
                        }
                    }));
                }
            }) {
            Ok(handle) => handle,
            Err(e) => {
                drop(toggle_tx);
                let handle = toggle_thread;
                let _ = handle.join();
                return Err(ShellWin32Error::InvalidState(format!(
                    "spawn win-start-mask-release: {e}"
                )));
            }
        };
        *win_start_toggle_tx_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(toggle_tx.clone());
        *win_start_mask_tx_slot()
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = Some(mask_tx.clone());
        ACTIVE_WIN_START_HOOKS.fetch_add(1, Ordering::AcqRel);
        if let Err(err) = acquire_shared_kbd_ll_pump(false) {
            if ACTIVE_WIN_START_HOOKS.fetch_sub(1, Ordering::AcqRel) <= 1 {
                clear_win_start_tx_slots();
            }
            drop(toggle_tx);
            drop(mask_tx);
            for handle in [toggle_thread, mask_thread] {
                let _ = handle.join();
            }
            return Err(err);
        }
        Ok(Self {
            toggle_tx: Some(toggle_tx),
            toggle_thread: Some(toggle_thread),
            mask_tx: Some(mask_tx),
            mask_thread: Some(mask_thread),
        })
    }
}

impl Drop for WinStartMenuHook {
    fn drop(&mut self) {
        let prev = ACTIVE_WIN_START_HOOKS.load(Ordering::Acquire);
        if prev == 0 || ACTIVE_WIN_START_HOOKS.fetch_sub(1, Ordering::AcqRel) <= 1 {
            clear_win_start_tx_slots();
        }
        release_shared_kbd_ll_pump(false);
        let _ = self.toggle_tx.take();
        let _ = self.mask_tx.take();
        if let Some(handle) = self.mask_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.toggle_thread.take() {
            let _ = handle.join();
        }
        reset_solo_win_tracking();
        retry_pending_mask_release_if_needed();
    }
}
