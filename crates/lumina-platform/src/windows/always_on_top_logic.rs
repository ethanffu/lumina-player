//! Pure extended-style and error-mapping helpers for Windows always-on-top.
//!
//! This module is `std`-only and has no `windows-sys` imports so it can be
//! compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_power_inhibit_logic.rs` with
//! `#[path = "../src/windows/always_on_top_logic.rs"] mod always_on_top_logic;`.
//!
//! The constants mirror `Win32::UI::WindowsAndMessaging` in `windows-sys`.

/// `WS_EX_TOPMOST` extended window style bit.
pub const WS_EX_TOPMOST: u32 = 0x0000_0008;
/// `SWP_NOSIZE`: retain the current size.
pub const SWP_NOSIZE: u32 = 0x0001;
/// `SWP_NOMOVE`: retain the current position.
pub const SWP_NOMOVE: u32 = 0x0002;
/// `SWP_NOACTIVATE`: do not activate the window.
pub const SWP_NOACTIVATE: u32 = 0x0010;
/// `SWP_NOOWNERZORDER`: do not change the owner window's z-order position.
pub const SWP_NOOWNERZORDER: u32 = 0x0200;
/// Combined `SetWindowPos` flags used when toggling topmost.
pub const SET_WINDOW_POS_FLAGS: u32 = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;

/// Reason returned when a null HWND is passed.
pub const INVALID_HWND_REASON: &str = "invalid window handle (HWND is null)";

/// Compute the new extended window style, preserving every other bit.
pub const fn compute_ex_style(current_ex_style: u32, enabled: bool) -> u32 {
    if enabled {
        current_ex_style | WS_EX_TOPMOST
    } else {
        current_ex_style & !WS_EX_TOPMOST
    }
}

/// Whether the extended window style currently has `WS_EX_TOPMOST` set.
pub const fn is_topmost(ex_style: u32) -> bool {
    ex_style & WS_EX_TOPMOST != 0
}

/// Validate a nonzero Win32 HWND.
pub fn validate_hwnd(hwnd: isize) -> Result<(), String> {
    if hwnd == 0 {
        Err(INVALID_HWND_REASON.to_string())
    } else {
        Ok(())
    }
}

/// Classification for failures from Win32 window style/z-order calls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowErrorKind {
    InvalidWindowHandle,
    AccessDenied,
    NotSupported,
    Other,
}

/// Classify a raw Win32 error code from `GetLastError`.
pub fn classify_error(raw_os_error: u32) -> WindowErrorKind {
    match raw_os_error {
        // ERROR_INVALID_HANDLE, ERROR_INVALID_WINDOW_HANDLE.
        6 | 1400 => WindowErrorKind::InvalidWindowHandle,
        // ERROR_ACCESS_DENIED.
        5 => WindowErrorKind::AccessDenied,
        // ERROR_NOT_SUPPORTED, ERROR_CALL_NOT_IMPLEMENTED.
        50 | 120 => WindowErrorKind::NotSupported,
        _ => WindowErrorKind::Other,
    }
}

/// Human-readable description of a raw Win32 error code.
pub fn describe_error(raw_os_error: u32) -> String {
    match classify_error(raw_os_error) {
        WindowErrorKind::InvalidWindowHandle => {
            format!("invalid window handle (Windows error {raw_os_error})")
        }
        WindowErrorKind::AccessDenied => {
            format!("permission denied (Windows error {raw_os_error})")
        }
        WindowErrorKind::NotSupported => {
            format!("operation not supported (Windows error {raw_os_error})")
        }
        WindowErrorKind::Other if raw_os_error == 0 => "unknown Windows error".to_string(),
        WindowErrorKind::Other => format!("Windows error {raw_os_error}"),
    }
}

/// Format a clean error message for a failed window operation.
pub fn format_operation_error(operation: &str, raw_os_error: u32) -> String {
    format!("{operation} failed: {}", describe_error(raw_os_error))
}

/// Interpret `GetWindowLongPtrW`/`SetWindowLongPtrW` output: zero is only an
/// error when `GetLastError` is also nonzero, because zero is a valid style
/// or previous style value.
pub fn check_style_call(operation: &str, returned: isize, raw_os_error: u32) -> Result<(), String> {
    if returned == 0 && raw_os_error != 0 {
        Err(format_operation_error(operation, raw_os_error))
    } else {
        Ok(())
    }
}

/// Interpret a `SetWindowPos` result: zero is always a failure.
pub fn map_window_pos_result(success: bool, raw_os_error: u32) -> Result<(), String> {
    if success {
        Ok(())
    } else {
        Err(format_operation_error(
            "updating window z-order",
            raw_os_error,
        ))
    }
}
