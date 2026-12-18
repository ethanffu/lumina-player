//! Windows post-playback system power actions (suspend and lock screen).
//!
//! Mirrors the shared [`crate::power`] contract:
//! [`PowerAction`], [`suspend`], [`lock_screen`], [`suspend_blocking`] and
//! [`lock_screen_blocking`]. Suspend calls
//! `SetSuspendState(false, false, false)` (suspend to RAM, non-forced, wake
//! events enabled) and lock screen calls `LockWorkStation()`. Both return a
//! clean, non-fatal [`PlatformError::Other`] on failure so the UI can surface
//! an OSD message without panicking. Pure action/error mapping lives in
//! [`crate::windows::power_logic`].
//!
//! # Compass wiring request
//!
//! Adds `Win32_System_Power` (`SetSuspendState`) and `Win32_System_Shutdown`
//! (`LockWorkStation`) to the existing `windows-sys` target dependency. In
//! `crates/lumina-platform/src/power.rs`, replace the Windows arms of
//! `suspend`, `lock_screen`, `suspend_blocking` and `lock_screen_blocking`
//! with delegation to `crate::windows::power` (for example
//! `#[cfg(target_os = "windows")] pub async fn suspend() -> Result<(), PlatformError> { crate::windows::power::suspend().await }`),
//! narrowing the existing `#[cfg(not(all(target_os = "linux", not(target_env = "ohos"))))]`
//! stubs to also exclude `target_os = "windows"`.

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Power::SetSuspendState;
use windows_sys::Win32::System::Shutdown::LockWorkStation;

use crate::PlatformError;
pub use crate::power::PowerAction;
use crate::windows::power_logic;

/// Suspend the machine via `SetSuspendState(false, false, false)`.
/// Returns a clean, non-fatal error if Windows rejects the request.
pub fn suspend_blocking() -> Result<(), PlatformError> {
    // SAFETY: SetSuspendState takes three plain boolean flags and has no
    // pointer preconditions; failure is reported by its return value and
    // GetLastError.
    let success = unsafe {
        SetSuspendState(
            power_logic::SUSPEND_HIBERNATE,
            power_logic::SUSPEND_FORCE,
            power_logic::SUSPEND_WAKE_EVENTS_DISABLED,
        )
    };
    let raw_error = if success {
        None
    } else {
        // SAFETY: GetLastError has no preconditions and is read immediately
        // after the failed Win32 call.
        Some(unsafe { GetLastError() })
    };
    power_logic::map_call_result(PowerAction::Suspend.as_str(), success, raw_error)
        .map_err(to_platform_error)
}

/// Lock the current session via `LockWorkStation`.
/// Returns a clean, non-fatal error if Windows rejects the request.
pub fn lock_screen_blocking() -> Result<(), PlatformError> {
    // SAFETY: LockWorkStation takes no arguments and has no pointer
    // preconditions; failure is reported by a zero return value and
    // GetLastError.
    let success = unsafe { LockWorkStation() } != 0;
    let raw_error = if success {
        None
    } else {
        // SAFETY: GetLastError has no preconditions and is read immediately
        // after the failed Win32 call.
        Some(unsafe { GetLastError() })
    };
    power_logic::map_call_result(PowerAction::LockScreen.as_str(), success, raw_error)
        .map_err(to_platform_error)
}

/// Suspend the machine. Async facade matching shared [`crate::power::suspend`].
pub async fn suspend() -> Result<(), PlatformError> {
    suspend_blocking()
}

/// Lock the current session. Async facade matching shared
/// [`crate::power::lock_screen`].
pub async fn lock_screen() -> Result<(), PlatformError> {
    lock_screen_blocking()
}

fn to_platform_error(message: String) -> PlatformError {
    tracing::debug!(%message, "Windows power action failed");
    PlatformError::Other(message)
}
