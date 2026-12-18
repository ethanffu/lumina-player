//! Pure action and error mapping helpers for Windows power actions.
//!
//! This module is `std`-only and has no `windows-sys` imports so it can be
//! compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_power_inhibit_logic.rs` with
//! `#[path = "../src/windows/power_logic.rs"] mod power_logic;`.

/// Action label matching shared `power::PowerAction::Suspend.as_str()`.
pub const ACTION_SUSPEND: &str = "suspend";
/// Action label matching shared `power::PowerAction::LockScreen.as_str()`.
pub const ACTION_LOCK_SCREEN: &str = "lock_screen";

/// `SetSuspendState` arguments: suspend to RAM (no hibernate), do not force,
/// and allow wake events.
pub const SUSPEND_HIBERNATE: bool = false;
pub const SUSPEND_FORCE: bool = false;
pub const SUSPEND_WAKE_EVENTS_DISABLED: bool = false;

/// Win32 `ERROR_ACCESS_DENIED`.
pub const ERROR_ACCESS_DENIED: u32 = 5;
/// Win32 `ERROR_NOT_SUPPORTED`.
pub const ERROR_NOT_SUPPORTED: u32 = 50;
/// Win32 `ERROR_CALL_NOT_IMPLEMENTED`.
pub const ERROR_CALL_NOT_IMPLEMENTED: u32 = 120;
/// Win32 `ERROR_PRIVILEGE_NOT_HELD`.
pub const ERROR_PRIVILEGE_NOT_HELD: u32 = 1314;

/// Classification for a failed Windows power call.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerErrorKind {
    AccessDenied,
    NotSupported,
    Other,
}

/// Classify a raw Win32 error code from `GetLastError`.
pub fn classify_error(raw_os_error: Option<u32>) -> PowerErrorKind {
    match raw_os_error {
        Some(ERROR_ACCESS_DENIED | ERROR_PRIVILEGE_NOT_HELD) => PowerErrorKind::AccessDenied,
        Some(ERROR_NOT_SUPPORTED | ERROR_CALL_NOT_IMPLEMENTED) => PowerErrorKind::NotSupported,
        _ => PowerErrorKind::Other,
    }
}

/// Human-readable label for a power action, preserving unknown labels.
pub fn action_description(action: &str) -> &str {
    match action {
        ACTION_SUSPEND => "system suspend",
        ACTION_LOCK_SCREEN => "lock screen",
        other => other,
    }
}

/// Format the failure detail for a raw Win32 error code.
pub fn error_detail(raw_os_error: Option<u32>) -> String {
    match raw_os_error {
        Some(code) => match classify_error(Some(code)) {
            PowerErrorKind::AccessDenied => {
                format!("permission denied (Windows error {code})")
            }
            PowerErrorKind::NotSupported => {
                format!("not supported by this system (Windows error {code})")
            }
            PowerErrorKind::Other => format!("Windows error {code}"),
        },
        None => "unknown Windows error".to_string(),
    }
}

/// Format a clean, non-fatal error message for a failed power action.
pub fn format_error(action: &str, raw_os_error: Option<u32>) -> String {
    format!(
        "{} failed: {}",
        action_description(action),
        error_detail(raw_os_error)
    )
}

/// Map a Win32 call result plus `GetLastError` into a clean result.
pub fn map_call_result(
    action: &str,
    success: bool,
    raw_os_error: Option<u32>,
) -> Result<(), String> {
    if success {
        Ok(())
    } else {
        Err(format_error(action, raw_os_error))
    }
}
