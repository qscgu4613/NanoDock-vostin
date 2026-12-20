//! Floating frosted-glass Dock Apps Launcher controller (`"apps_launcher"` Rune window):
//! focus-acquiring show/hide with `.windowless().release_gpu_when_closed()` (0 VRAM & 0 FPS when
//! closed), `FocusDismissSubclass` auto-dismiss on `WA_INACTIVE`, shared `SpotlightIndexer` zero-
//! rescan catalog + Pinyin search (non-empty query overrides category chips), bounded background
//! icon hydration, `AppsRecentStore` launch history (`<= 6` MRU), and live Pin/Unpin sync.

mod actions {
    include!("apps_launcher/actions.rs");
}
mod add_dialog {
    include!("apps_launcher/add_dialog.rs");
}
mod catalog {
    include!("apps_launcher/catalog.rs");
}
mod classic {
    include!("apps_launcher/classic.rs");
}
mod controller {
    include!("apps_launcher/controller.rs");
}
mod hydration {
    include!("apps_launcher/hydration.rs");
}
mod start_search {
    include!("apps_launcher/start_search.rs");
}
mod window {
    include!("apps_launcher/window.rs");
}

#[allow(unused_imports)]
pub(crate) use add_dialog::add_apps_dialog_spec;
#[allow(unused_imports)]
pub use catalog::{
    filter_apps_for_launcher, map_ui_category, map_win32_category, resolve_pinned_launcher_item_ids,
};
#[allow(unused_imports)]
pub(crate) use classic::{invalidate_layout_cache, prewarm_layout_cache, spawn_deferred_prewarm};
#[allow(unused_imports)]
pub use actions::build_apps_launcher_callbacks;
#[allow(unused_imports)]
pub use controller::AppsLauncherController;
#[allow(unused_imports)]
pub use window::compute_apps_launcher_card_rect_px;
#[allow(unused_imports)]
pub(crate) use window::note_apps_launcher_frame_drawn;

#[cfg(test)]
use catalog::clear_closed_launcher_state;
#[cfg(test)]
use hydration::{LauncherIconMiss, pick_next_hydration_index};

#[cfg(test)]
mod tests {
    include!("apps_launcher/tests.rs");
}
