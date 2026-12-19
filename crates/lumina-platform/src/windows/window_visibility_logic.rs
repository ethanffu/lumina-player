//! Pure ShowWindow decision and error helpers for Windows window visibility.
//!
//! This module is `std`-only and has no `windows-sys` or crate imports so it
//! can be compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_window_visibility_logic.rs` with
//! `#[path = "../src/windows/window_visibility_logic.rs"]`.
//!
//! The constants mirror `Win32::UI::WindowsAndMessaging` in `windows-sys`.
//!
//! # `ShowWindow` return-value caveat
//!
//! `ShowWindow` returns nonzero only when the window was previously visible
//! and zero when it was previously hidden (or when the call fails). A zero
//! return therefore does **not** by itself indicate an error: callers must
//! not treat "previously hidden" as a failure. The wrapper validates the
//! handle with `IsWindow` before calling `ShowWindow` and does not map the
//! `ShowWindow` return value to an error.

/// `SW_HIDE`: hides the window and activates another window.
pub const SW_HIDE: i32 = 0;
/// `SW_SHOW`: activates the window and displays it in its current size/position.
pub const SW_SHOW: i32 = 5;
/// `SW_RESTORE`: activates and displays the window, restoring it if minimized
/// or maximized.
pub const SW_RESTORE: i32 = 9;

/// Reason returned when a null HWND is passed.
pub const INVALID_HWND_REASON: &str = "invalid window handle (HWND is null)";

/// Reason returned when `IsWindow` rejects a handle.
pub const NOT_A_WINDOW_REASON: &str = "invalid window handle (IsWindow returned false)";

/// Validate a nonzero Win32 HWND.
pub fn validate_hwnd(hwnd: isize) -> Result<(), String> {
    if hwnd == 0 {
        Err(INVALID_HWND_REASON.to_string())
    } else {
        Ok(())
    }
}

/// Map an `IsWindow` check to a clean error when the handle is not a window.
pub fn map_is_window_result(is_window: bool) -> Result<(), String> {
    if is_window {
        Ok(())
    } else {
        Err(NOT_A_WINDOW_REASON.to_string())
    }
}

/// The visibility operation selected for a window state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowVisibilityOp {
    /// Hide the window (`SW_HIDE`), removing it from the taskbar and Alt-Tab.
    Hide,
    /// Show the window in its current state (`SW_SHOW`).
    Show,
    /// Restore a minimized/iconic window (`SW_RESTORE`).
    Restore,
}

impl WindowVisibilityOp {
    /// The `ShowWindow` command value for this operation.
    pub const fn show_window_command(self) -> i32 {
        match self {
            Self::Hide => SW_HIDE,
            Self::Show => SW_SHOW,
            Self::Restore => SW_RESTORE,
        }
    }

    /// Whether this operation should bring the window to the foreground.
    pub const fn raises_foreground(self) -> bool {
        !matches!(self, Self::Hide)
    }
}

/// Choose the visibility operation from the requested visibility and whether
/// the window is currently minimized (`IsIconic`).
///
/// Hiding always uses `SW_HIDE`; showing restores an iconic window with
/// `SW_RESTORE` and otherwise uses `SW_SHOW`.
pub const fn select_operation(visible: bool, is_iconic: bool) -> WindowVisibilityOp {
    if !visible {
        WindowVisibilityOp::Hide
    } else if is_iconic {
        WindowVisibilityOp::Restore
    } else {
        WindowVisibilityOp::Show
    }
}

/// The `ShowWindow` command value for the requested visibility and iconic state.
pub const fn choose_show_command(visible: bool, is_iconic: bool) -> i32 {
    select_operation(visible, is_iconic).show_window_command()
}

/// Whether to call `SetForegroundWindow` after `ShowWindow` (only when showing).
pub const fn should_bring_to_foreground(visible: bool) -> bool {
    visible
}

/// Interpret the `ShowWindow` return value: nonzero means the window was
/// previously visible, zero means it was previously hidden (or the call
/// failed). Zero is never treated as an error by this module.
pub const fn was_previously_visible(show_window_return: i32) -> bool {
    show_window_return != 0
}

/// Human-readable description of a raw Win32 error code from `GetLastError`.
pub fn describe_win32_error(raw_os_error: u32) -> String {
    match raw_os_error {
        0 => "unknown Windows error".to_string(),
        code => format!("Windows error {code}"),
    }
}

/// Format a clean debug/error message for a failed window operation.
pub fn format_operation_error(operation: &str, raw_os_error: u32) -> String {
    format!("{operation} failed: {}", describe_win32_error(raw_os_error))
}
