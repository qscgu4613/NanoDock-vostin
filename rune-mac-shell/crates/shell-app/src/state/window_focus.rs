/// Brings an existing Nano component window to the foreground, restoring it first if minimized.
/// Uses non-blocking Win32 activation (`restore_window_preserve_others`) when a live HWND exists
/// so we never trigger `winit::force_window_active`'s synthetic `VK_LMENU | KEYEVENTF_EXTENDEDKEY`
/// `SendInput` pulse (which can race with `Win` / `Win+E` keyboard hooks).
pub(crate) fn present_window_handle<S: 'static>(handle: &rune::AppHandle<S>, hwnd: isize) {
    if hwnd != 0 && shell_win32::is_live_window(hwnd) {
        let _ = shell_win32::restore_window_preserve_others(hwnd);
        handle.show();
        return;
    }
    handle.open();
    handle.show();
}

/// Brings a single-instance Nano component window registered under `app_id` to the foreground,
/// restoring any minimized HWND for that app before focusing.
pub(crate) fn present_own_app_window<S: 'static>(handle: &rune::AppHandle<S>, app_id: &str) {
    let hwnd = shell_win32::own_app_hwnds_for_id(app_id)
        .into_iter()
        .next()
        .unwrap_or(0);
    present_window_handle(handle, hwnd);
}

#[derive(Default)]
struct FocusTracker {
    key_to_hwnd: std::collections::HashMap<String, isize>,
    last_by_prefix: std::collections::HashMap<String, isize>,
}

fn focus_tracker() -> &'static std::sync::Mutex<FocusTracker> {
    static TRACKER: std::sync::OnceLock<std::sync::Mutex<FocusTracker>> =
        std::sync::OnceLock::new();
    TRACKER.get_or_init(|| std::sync::Mutex::new(FocusTracker::default()))
}

fn key_prefix(key: &str) -> &str {
    key.split('-').next().unwrap_or(key)
}

/// Registers a native window key -> HWND mapping and marks it as the latest active window for its
/// component prefix (`"settings"`, `"monitor"`, etc.).
pub(crate) fn register_focus_window(key: &str, hwnd: isize) {
    if hwnd == 0 {
        return;
    }
    let mut tracker = focus_tracker().lock().unwrap_or_else(|e| e.into_inner());
    tracker.key_to_hwnd.insert(key.to_owned(), hwnd);
    tracker
        .last_by_prefix
        .insert(key_prefix(key).to_owned(), hwnd);
}

/// Records focus gain for a Rune window key from a non-capturing `App::on_focus` function pointer.
pub(crate) fn record_focus_window(key: &str) {
    let mut tracker = focus_tracker().lock().unwrap_or_else(|e| e.into_inner());
    if let Some(&hwnd) = tracker.key_to_hwnd.get(key)
        && hwnd != 0
    {
        tracker
            .last_by_prefix
            .insert(key_prefix(key).to_owned(), hwnd);
    }
}

/// Removes a released window key / HWND from focus tracking.
pub(crate) fn unregister_focus_window(key: &str, hwnd: isize) {
    let mut tracker = focus_tracker().lock().unwrap_or_else(|e| e.into_inner());
    tracker.key_to_hwnd.remove(key);
    let prefix = key_prefix(key);
    if tracker.last_by_prefix.get(prefix).copied() == Some(hwnd) {
        tracker.last_by_prefix.remove(prefix);
    }
}

/// Returns the most recently focused live HWND for a component prefix (`"settings"`, `"monitor"`).
pub(crate) fn last_focused_hwnd(prefix: &str) -> isize {
    focus_tracker()
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .last_by_prefix
        .get(prefix)
        .copied()
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn focus_tracker_tracks_latest_window_per_prefix_and_cleans_up_on_release() {
        register_focus_window("testprefix", 101);
        register_focus_window("testprefix-2", 202);
        assert_eq!(last_focused_hwnd("testprefix"), 202);

        record_focus_window("testprefix");
        assert_eq!(last_focused_hwnd("testprefix"), 101);

        unregister_focus_window("testprefix", 101);
        assert_eq!(last_focused_hwnd("testprefix"), 0);

        record_focus_window("testprefix-2");
        assert_eq!(last_focused_hwnd("testprefix"), 202);

        unregister_focus_window("testprefix-2", 202);
        assert_eq!(last_focused_hwnd("testprefix"), 0);
    }
}
