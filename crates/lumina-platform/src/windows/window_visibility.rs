//! Windows hide/show window helper used by tray hide/restore wiring.
//!
//! [`set_window_visible`] resolves the Win32 `HWND` from any
//! [`raw_window_handle::HasWindowHandle`] window and delegates to
//! [`set_window_visible_hwnd`]:
//!
//! * `visible == false`: `ShowWindow(hwnd, SW_HIDE)`, a true hide that removes
//!   the window from the taskbar and Alt-Tab.
//! * `visible == true`: if `IsIconic(hwnd) != 0` calls
//!   `ShowWindow(hwnd, SW_RESTORE)`, otherwise `ShowWindow(hwnd, SW_SHOW)`,
//!   then best-effort `SetForegroundWindow(hwnd)` to bring it to the
//!   foreground.
//!
//! Null handles, non-Win32 handles, and handles rejected by `IsWindow` return
//! clean `Err(String)` values. Pure command selection/error helpers live in
//! [`crate::windows::window_visibility_logic`] and are tested on Linux.
//!
//! # `ShowWindow` semantics
//!
//! `ShowWindow` returns zero when the window was previously hidden (as well as
//! when the call fails), so a zero return is not treated as an error; the
//! handle is validated with `IsWindow` beforehand instead. `SetForegroundWindow`
//! can be refused by the Windows foreground lock when another process owns the
//! foreground; that is logged at debug level and does not fail the show.
//!
//! Real Windows 10/11 device runtime behavior (taskbar/Alt-Tab removal and
//! restore-to-foreground from the tray) remains UNVERIFIED.

use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::Foundation::{GetLastError, HWND};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsIconic, IsWindow, SetForegroundWindow, ShowWindow,
};

use crate::windows::window_visibility_logic;

/// Show or hide the window behind any [`HasWindowHandle`] window.
///
/// On Windows the handle must be a non-null `RawWindowHandle::Win32` whose
/// `HWND` passes `IsWindow`. Returns `Err` with a clean reason for missing,
/// non-Win32, zero, or invalid handles; otherwise returns `Ok(())` after the
/// `ShowWindow` call (and best-effort `SetForegroundWindow` when showing).
pub fn set_window_visible<W: HasWindowHandle>(window: &W, visible: bool) -> Result<(), String> {
    let handle = window
        .window_handle()
        .map_err(|error| format!("window handle unavailable: {error}"))?;
    match handle.as_raw() {
        RawWindowHandle::Win32(win32) => set_window_visible_hwnd(win32.hwnd.get(), visible),
        other => Err(format!("unsupported non-Windows window handle: {other:?}")),
    }
}

/// Show or hide a raw Win32 `HWND` (`isize`, matching
/// `raw_window_handle::Win32WindowHandle::hwnd.get()`).
///
/// `visible == false` hides the window with `SW_HIDE`. `visible == true`
/// restores an iconic window with `SW_RESTORE` or shows it with `SW_SHOW`,
/// then attempts `SetForegroundWindow`.
pub fn set_window_visible_hwnd(hwnd: isize, visible: bool) -> Result<(), String> {
    window_visibility_logic::validate_hwnd(hwnd)?;
    let window: HWND = hwnd as HWND;

    // SAFETY: `window` is a nonzero caller-supplied HWND; all called Win32
    // functions validate it and have no other pointer preconditions.
    unsafe {
        window_visibility_logic::map_is_window_result(IsWindow(window) != 0)?;

        let is_iconic = IsIconic(window) != 0;
        let operation = window_visibility_logic::select_operation(visible, is_iconic);
        let command = operation.show_window_command();
        // `ShowWindow` returns 0 both when the window was previously hidden
        // and on failure, so do not map its return value to an error; the
        // handle was validated with `IsWindow` above.
        let show_result = ShowWindow(window, command);
        if show_result == 0 {
            tracing::debug!(
                were_previously_visible = window_visibility_logic::was_previously_visible(show_result),
                operation = ?operation,
                "Windows ShowWindow returned zero (window may have been hidden)"
            );
        }

        if window_visibility_logic::should_bring_to_foreground(visible)
            && SetForegroundWindow(window) == 0
        {
            let error = GetLastError();
            tracing::debug!(
                error,
                detail = %window_visibility_logic::format_operation_error(
                    "SetForegroundWindow",
                    error
                ),
                "Windows window was shown but could not be brought to the foreground"
            );
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_null_and_non_window_handles() {
        let null_error = set_window_visible_hwnd(0, true)
            .expect_err("null HWND must be rejected before calling Win32");
        assert!(null_error.contains("HWND"));
        assert!(set_window_visible_hwnd(0, false).is_err());

        // 0x1234 is not expected to be a live window handle on a test host;
        // `IsWindow` must reject it cleanly for both hide and show.
        assert!(set_window_visible_hwnd(0x1234, true).is_err());
        assert!(set_window_visible_hwnd(0x1234, false).is_err());
    }
}
