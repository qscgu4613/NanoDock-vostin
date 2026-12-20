//! Safe, low-frequency idle working-set trimming.
//!
//! Hints the Windows Memory Manager (`SetProcessWorkingSetSizeEx(..., usize::MAX, usize::MAX, 0)`)
//! once, ~15 seconds after startup settles (when no overlay or drag is active), to give back what
//! only startup needed. Trimming again after every idle minute made the next panel open slowly and
//! show before its blur was ready.

use windows::Win32::System::Memory::{
    SETPROCESSWORKINGSETSIZEEX_FLAGS, SetProcessWorkingSetSizeEx,
};
use windows::Win32::System::Threading::GetCurrentProcess;

/// Seconds after startup before the one-shot post-startup working-set trim may run.
pub const STARTUP_TRIM_SETTLE_SECS: u64 = 15;

/// Releases cold standby pages from the current process's working set without capping active growth.
pub fn trim_idle_working_set() -> bool {
    // SAFETY: `GetCurrentProcess()` returns the pseudo-handle for the current process, and passing
    // `(usize::MAX, usize::MAX, 0)` asks Windows to trim unused pages without setting hard limits.
    unsafe {
        SetProcessWorkingSetSizeEx(
            GetCurrentProcess(),
            usize::MAX,
            usize::MAX,
            SETPROCESSWORKINGSETSIZEEX_FLAGS(0),
        )
        .is_ok()
    }
}

/// Deterministic 1 Hz state machine governing the working-set trim after startup.
#[derive(Debug, Default)]
pub struct IdleWorkingSetTrimPolicy {
    startup_trim_done: bool,
}

impl IdleWorkingSetTrimPolicy {
    pub const fn new() -> Self {
        Self { startup_trim_done: false }
    }

    /// Evaluates one 1 Hz tick at monotonic `tick_secs`.
    ///
    /// - `overlay_open`: `true` while any popover, Spotlight, Apps Launcher, Settings, Gallery,
    ///   or Add-Apps overlay is open.
    /// - `interaction_active`: `true` while Dock drag or fullscreen/active transition is underway.
    ///
    /// Returns `true` strictly when a working-set trim should execute on this tick.
    pub fn should_trim_on_tick(
        &mut self,
        tick_secs: u64,
        overlay_open: bool,
        interaction_active: bool,
    ) -> bool {
        if self.startup_trim_done
            || overlay_open
            || interaction_active
            || tick_secs < STARTUP_TRIM_SETTLE_SECS
        {
            return false;
        }
        self.startup_trim_done = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trims_once_after_startup_and_never_while_an_overlay_is_open() {
        let mut policy = IdleWorkingSetTrimPolicy::new();
        for t in 0..STARTUP_TRIM_SETTLE_SECS {
            assert!(!policy.should_trim_on_tick(t, false, false));
        }
        assert!(!policy.should_trim_on_tick(15, true, false));
        assert!(!policy.should_trim_on_tick(16, false, true));
        assert!(policy.should_trim_on_tick(17, false, false));
        assert!(!policy.should_trim_on_tick(20, true, false));
        for t in 21..500 {
            assert!(!policy.should_trim_on_tick(t, false, false));
        }
    }
}
