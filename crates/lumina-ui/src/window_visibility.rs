//! Window visibility decisions shared by tray hide/restore and Raise handling.
//!
//! Windows tray hide/restore uses the platform window-visibility helper so the
//! top-level window truly leaves the taskbar/Alt-Tab list (`SW_HIDE`) and is
//! restored to the foreground (`SW_RESTORE`/`SW_SHOW` + `SetForegroundWindow`).
//! Other targets keep GPUI's minimize/activate behavior and Linux Niri parking.

/// How a Raise/OpenPaths request should restore the main window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RaiseAction {
    /// The window is hidden in the tray: restore and show it first.
    ShowFromTray,
    /// The window is visible or minimized: activate, restore and focus it.
    ActivateAndFocus,
}

/// Decide whether a raise request restores a hidden tray window or activates
/// and focuses the existing window.
pub(crate) fn raise_action(window_hidden_in_tray: bool) -> RaiseAction {
    if window_hidden_in_tray {
        RaiseAction::ShowFromTray
    } else {
        RaiseAction::ActivateAndFocus
    }
}

/// Show or hide the top-level window on Windows via the platform helper.
///
/// GPUI's `Window::minimize_window` leaves the taskbar entry behind, so tray
/// hide/restore on Windows uses `SW_HIDE` / foreground restore instead.
#[cfg(target_os = "windows")]
pub(crate) fn set_window_visible(window: &mut gpui::Window, visible: bool) -> Result<(), String> {
    lumina_platform::windows::window_visibility::set_window_visible(&*window, visible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raise_restores_hidden_tray_window_and_activates_visible_window() {
        assert_eq!(raise_action(true), RaiseAction::ShowFromTray);
        assert_eq!(raise_action(false), RaiseAction::ActivateAndFocus);
    }
}
