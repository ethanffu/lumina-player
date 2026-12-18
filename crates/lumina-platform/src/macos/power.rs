//! Pure macOS power-action selection and error mapping.
//!
//! This module is self-contained (Rust `std` only, no platform FFI) so it can
//! be unit-tested on Linux/Windows. The macOS-only adapter in
//! `super::power_native` executes the selected strategy:
//!
//! * [`PowerStrategy::IokitSleep`] resolves `IOPMFindPowerManagement` /
//!   `IOPMSleepSystem` from IOKit at runtime, with an AppleScript `System
//!   Events` sleep fallback when the IOKit symbols cannot be resolved.
//! * [`PowerStrategy::AppleScriptSystemEvents`] uses `NSAppleScript` for
//!   system shutdown (`System Events` reports errors through the AppleScript
//!   error dictionary).
//! * [`PowerStrategy::LoginFrameworkLock`] resolves `SACLockScreenImmediate`
//!   from `login.framework` at runtime and calls it on the main thread.
//!
//! None of these actions shell out to `pmset`, `CGSession` or another helper
//! binary without status checks. All failures map to clean, non-fatal strings
//! that the shared `power.rs` facade wraps in `PlatformError::Other`.

/// Action label matching shared `power::PowerAction::Suspend.as_str()`.
pub const ACTION_SUSPEND: &str = "suspend";
/// Extra macOS-native shutdown action label.
pub const ACTION_SHUTDOWN: &str = "shutdown";
/// Action label matching shared `power::PowerAction::LockScreen.as_str()`.
pub const ACTION_LOCK_SCREEN: &str = "lock_screen";

/// `kern_return_t` / `IOReturn` success value used by IOKit power calls.
pub const KERN_SUCCESS: i32 = 0;

/// macOS-native power actions supported by [`super::power_native`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacPowerAction {
    /// Put the system to sleep (shared [`PowerAction::Suspend`]).
    Suspend,
    /// Shut the system down (macOS-native extra equivalent).
    Shutdown,
    /// Lock the current user session (shared [`PowerAction::LockScreen`]).
    LockScreen,
}

impl MacPowerAction {
    /// Stable identifier used in debug logs and tests.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Suspend => ACTION_SUSPEND,
            Self::Shutdown => ACTION_SHUTDOWN,
            Self::LockScreen => ACTION_LOCK_SCREEN,
        }
    }

    /// Human-readable label used in error messages.
    pub const fn description(self) -> &'static str {
        match self {
            Self::Suspend => "system suspend",
            Self::Shutdown => "system shutdown",
            Self::LockScreen => "lock screen",
        }
    }

    /// Native strategy chosen for this action.
    pub const fn strategy(self) -> PowerStrategy {
        match self {
            Self::Suspend => PowerStrategy::IokitSleep,
            Self::Shutdown => PowerStrategy::AppleScriptSystemEvents,
            Self::LockScreen => PowerStrategy::LoginFrameworkLock,
        }
    }
}

/// Native execution strategy for a macOS power action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerStrategy {
    /// IOKit power-management sleep call with AppleScript sleep fallback.
    IokitSleep,
    /// `NSAppleScript` targeting `System Events`.
    AppleScriptSystemEvents,
    /// `SACLockScreenImmediate` resolved from `login.framework`.
    LoginFrameworkLock,
}

/// AppleScript source for actions that use the `System Events` strategy (or
/// the suspend fallback). Returns `None` for actions with a direct native API.
pub const fn applescript_source(action: MacPowerAction) -> Option<&'static str> {
    match action {
        MacPowerAction::Suspend => Some("tell application \"System Events\" to sleep"),
        MacPowerAction::Shutdown => Some("tell application \"System Events\" to shut down"),
        MacPowerAction::LockScreen => None,
    }
}

/// Format a clean, non-fatal error message for a failed power action.
pub fn format_power_error(action: MacPowerAction, detail: &str) -> String {
    let detail = detail.trim();
    if detail.is_empty() {
        format!("{} failed", action.description())
    } else {
        format!("{} failed: {detail}", action.description())
    }
}

/// Map a boolean native call result into a clean result string.
pub fn map_call_result(
    action: MacPowerAction,
    success: bool,
    detail: Option<&str>,
) -> Result<(), String> {
    if success {
        Ok(())
    } else {
        Err(format_power_error(
            action,
            detail.unwrap_or("unknown error"),
        ))
    }
}

/// Map an IOKit `kern_return_t`/`IOReturn` result into a clean result.
pub fn map_kern_return(action: MacPowerAction, code: i32) -> Result<(), String> {
    if code == KERN_SUCCESS {
        Ok(())
    } else {
        Err(format_power_error(
            action,
            &format!("IOKit returned 0x{:08x}", code as u32),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_expose_stable_labels_and_strategies() {
        assert_eq!(MacPowerAction::Suspend.as_str(), "suspend");
        assert_eq!(MacPowerAction::Shutdown.as_str(), "shutdown");
        assert_eq!(MacPowerAction::LockScreen.as_str(), "lock_screen");
        assert_eq!(MacPowerAction::Suspend.description(), "system suspend");
        assert_eq!(MacPowerAction::Shutdown.description(), "system shutdown");
        assert_eq!(MacPowerAction::LockScreen.description(), "lock screen");
        assert_eq!(
            MacPowerAction::Suspend.strategy(),
            PowerStrategy::IokitSleep
        );
        assert_eq!(
            MacPowerAction::Shutdown.strategy(),
            PowerStrategy::AppleScriptSystemEvents
        );
        assert_eq!(
            MacPowerAction::LockScreen.strategy(),
            PowerStrategy::LoginFrameworkLock
        );
    }

    #[test]
    fn applescript_sources_cover_system_events_actions_only() {
        assert_eq!(
            applescript_source(MacPowerAction::Suspend),
            Some("tell application \"System Events\" to sleep")
        );
        assert_eq!(
            applescript_source(MacPowerAction::Shutdown),
            Some("tell application \"System Events\" to shut down")
        );
        assert_eq!(applescript_source(MacPowerAction::LockScreen), None);
    }

    #[test]
    fn call_results_format_clean_errors() {
        assert_eq!(
            map_call_result(MacPowerAction::LockScreen, true, None),
            Ok(())
        );
        assert_eq!(
            map_call_result(MacPowerAction::Suspend, false, Some("symbol unavailable")),
            Err("system suspend failed: symbol unavailable".to_string())
        );
        assert_eq!(
            map_call_result(MacPowerAction::Shutdown, false, None),
            Err("system shutdown failed: unknown error".to_string())
        );
        assert_eq!(
            format_power_error(MacPowerAction::LockScreen, "  "),
            "lock screen failed"
        );
    }

    #[test]
    fn iokit_kern_return_maps_success_and_codes() {
        assert_eq!(
            map_kern_return(MacPowerAction::Suspend, KERN_SUCCESS),
            Ok(())
        );
        assert_eq!(
            map_kern_return(MacPowerAction::Suspend, 0x2c),
            Err("system suspend failed: IOKit returned 0x0000002c".to_string())
        );
        assert_eq!(
            map_kern_return(MacPowerAction::Suspend, -1),
            Err("system suspend failed: IOKit returned 0xffffffff".to_string())
        );
    }
}
