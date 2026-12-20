//! Active popover trigger source identification and shared tooltip constants.

use shell_ui::MenuBarTriggerKind;

/// Delay before releasing `PopoverWindow`'s DX12 SwapChain after hiding a tray hover tooltip so
/// gliding horizontally across adjacent tray icons reuses the live surface without GPU thrash.
pub(super) const TOOLTIP_RELEASE_DEBOUNCE_MS: u64 = 1200;

/// Synthetic [`ActivePopoverSource::TrayTooltip`] identifier reserved for the MenuBar external
/// network icon's hover focus-tooltip bubble so hiding it never disturbs third-party tray tooltips.
pub(crate) const MENUBAR_NETWORK_TOOLTIP_ID: &str = "__menubar_network__";

/// Identifies what triggered the currently visible `PopoverWindow`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ActivePopoverSource {
    MenuBar(MenuBarTriggerKind),
    DockApp(String),
    DockWindowFan(String),
    DockAppsLauncherMenu,
    DockDownloadsStack,
    DockDownloadsStackMenu,
    DockRecycleBin,
    DockSettings,
    AboutPc,
    TrayTooltip(String),
    TraySafelyRemove,
    WidgetGallery,
    WidgetStackEditor(u64),
    WidgetInspector(u64),
    WidgetSettings(u64),
    WidgetCardMenu(u64),
}

impl ActivePopoverSource {
    #[inline]
    pub fn is_dock_popover(&self) -> bool {
        matches!(
            self,
            Self::DockApp(_)
                | Self::DockWindowFan(_)
                | Self::DockAppsLauncherMenu
                | Self::DockDownloadsStack
                | Self::DockDownloadsStackMenu
                | Self::DockRecycleBin
                | Self::DockSettings
                | Self::WidgetGallery
                | Self::WidgetStackEditor(_)
                | Self::WidgetInspector(_)
                | Self::WidgetSettings(_)
                | Self::WidgetCardMenu(_)
        )
    }

    #[inline]
    pub fn is_dock_context_menu(&self) -> bool {
        matches!(
            self,
            Self::DockSettings
                | Self::DockApp(_)
                | Self::DockAppsLauncherMenu
                | Self::DockDownloadsStackMenu
                | Self::DockRecycleBin
        )
    }

    #[inline]
    pub fn is_window_fan(&self) -> bool {
        matches!(self, Self::DockWindowFan(_))
    }

    #[inline]
    pub fn is_tooltip(&self) -> bool {
        matches!(self, Self::TrayTooltip(_))
    }

    #[inline]
    pub fn menubar_trigger_kind(&self) -> Option<MenuBarTriggerKind> {
        match self {
            Self::MenuBar(kind) => Some(*kind),
            Self::AboutPc => Some(MenuBarTriggerKind::AppleMenu),
            Self::DockApp(_)
            | Self::DockWindowFan(_)
            | Self::DockAppsLauncherMenu
            | Self::DockDownloadsStack
            | Self::DockDownloadsStackMenu
            | Self::DockRecycleBin
            | Self::DockSettings
            | Self::TrayTooltip(_)
            | Self::TraySafelyRemove
            | Self::WidgetGallery
            | Self::WidgetStackEditor(_)
            | Self::WidgetInspector(_)
            | Self::WidgetSettings(_)
            | Self::WidgetCardMenu(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dock_context_menu_frosted_scope_is_strictly_isolated_from_other_surfaces() {
        assert!(ActivePopoverSource::DockSettings.is_dock_context_menu());
        assert!(ActivePopoverSource::DockApp("demo".into()).is_dock_context_menu());
        assert!(ActivePopoverSource::DockAppsLauncherMenu.is_dock_context_menu());
        assert!(ActivePopoverSource::DockDownloadsStackMenu.is_dock_context_menu());
        assert!(ActivePopoverSource::DockRecycleBin.is_dock_context_menu());

        // Non-Dock-context-menu surfaces must NEVER be forced to frosted glass.
        assert!(!ActivePopoverSource::MenuBar(MenuBarTriggerKind::AppleMenu).is_dock_context_menu());
        assert!(!ActivePopoverSource::MenuBar(MenuBarTriggerKind::ControlCenter).is_dock_context_menu());
        assert!(!ActivePopoverSource::MenuBar(MenuBarTriggerKind::Clock).is_dock_context_menu());
        assert!(!ActivePopoverSource::DockDownloadsStack.is_dock_context_menu());
        assert!(!ActivePopoverSource::DockWindowFan("demo".into()).is_dock_context_menu());
        assert!(!ActivePopoverSource::WidgetGallery.is_dock_context_menu());
        assert!(!ActivePopoverSource::AboutPc.is_dock_context_menu());
    }
}
