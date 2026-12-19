//! Native macOS post-playback power actions.
//!
//! Mirrors the shared [`crate::power`] contract while adding a macOS-native
//! [`shutdown`] equivalent:
//!
//! * [`suspend`] / [`suspend_blocking`] resolve `IOPMFindPowerManagement` and
//!   `IOPMSleepSystem` from IOKit at runtime (`dlsym`) and check the returned
//!   `kern_return_t`. If the symbols cannot be resolved, an `NSAppleScript`
//!   `System Events` sleep request is attempted instead. No helper binary is
//!   spawned.
//! * [`lock_screen`] / [`lock_screen_blocking`] resolve
//!   `SACLockScreenImmediate` from `login.framework` at runtime and call it.
//! * [`shutdown`] / [`shutdown_blocking`] run the pure
//!   [`super::power::applescript_source`] `System Events` shutdown request via
//!   `NSAppleScript`, checking the returned AppleScript error dictionary.
//!
//! All failures map to clean, non-fatal [`PlatformError::Other`] values so the
//! UI can surface an OSD message. Private/legacy API availability, AppleScript
//! Automation consent, IOKit permission checks and real sleep/lock/shutdown
//! behavior remain UNVERIFIED without macOS runtime access.

use std::ffi::c_void;
use std::sync::OnceLock;

use objc2::AnyThread;
use objc2::rc::Retained;
use objc2_foundation::{NSAppleScript, NSAppleScriptErrorMessage, NSDictionary, NSString};

use crate::PlatformError;

use super::power::{
    MacPowerAction, PowerStrategy, applescript_source, format_power_error, map_kern_return,
};

const IOKIT_PATH: &std::ffi::CStr = c"/System/Library/Frameworks/IOKit.framework/IOKit";
const LOGIN_FRAMEWORK_PATHS: [&std::ffi::CStr; 2] = [
    c"/System/Library/PrivateFrameworks/login.framework/login",
    c"/System/Library/PrivateFrameworks/login.framework/Versions/A/login",
];

type IOPMFindPowerManagementFn = unsafe extern "C" fn(u32) -> u32;
type IOPMSleepSystemFn = unsafe extern "C" fn(u32) -> i32;
type IOServiceCloseFn = unsafe extern "C" fn(u32) -> i32;
type SacLockScreenImmediateFn = unsafe extern "C" fn();

struct IokitPowerFns {
    find_power_management: IOPMFindPowerManagementFn,
    sleep_system: IOPMSleepSystemFn,
    close_service: Option<IOServiceCloseFn>,
}

enum IokitSleepError {
    /// The IOKit symbols or power-management port were unavailable; try the
    /// AppleScript fallback.
    Unavailable(String),
    /// The sleep call was made and returned a failing `IOReturn`.
    Call(String),
}

/// Suspend the system using IOKit power management (with AppleScript sleep
/// fallback). Blocking; matching the shared blocking power facade.
pub fn suspend_blocking() -> Result<(), PlatformError> {
    let outcome = match iokit_sleep() {
        Ok(()) => Ok(()),
        Err(IokitSleepError::Call(message)) => Err(message),
        Err(IokitSleepError::Unavailable(reason)) => {
            tracing::debug!(%reason, "IOKit sleep unavailable; trying AppleScript sleep");
            run_applescript(MacPowerAction::Suspend)
        }
    };
    outcome.map_err(to_platform_error)
}

/// Async facade matching shared [`crate::power::suspend`].
pub async fn suspend() -> Result<(), PlatformError> {
    suspend_blocking()
}

/// Lock the current session through `login.framework`'s
/// `SACLockScreenImmediate`. Blocking convenience matching the shared facade.
pub fn lock_screen_blocking() -> Result<(), PlatformError> {
    lock_screen_native().map_err(to_platform_error)
}

/// Async facade matching shared [`crate::power::lock_screen`].
pub async fn lock_screen() -> Result<(), PlatformError> {
    lock_screen_blocking()
}

/// Shut the system down through an `NSAppleScript` `System Events` request.
/// This is an extra macOS-native equivalent beyond the shared
/// `PowerAction::{Suspend, LockScreen}` enum.
pub fn shutdown_blocking() -> Result<(), PlatformError> {
    run_applescript(MacPowerAction::Shutdown).map_err(to_platform_error)
}

/// Async facade for the extra macOS-native shutdown action.
pub async fn shutdown() -> Result<(), PlatformError> {
    shutdown_blocking()
}

fn to_platform_error(message: String) -> PlatformError {
    tracing::debug!(%message, "macOS power action failed");
    PlatformError::Other(message)
}

fn action_strategy(action: MacPowerAction) -> PowerStrategy {
    action.strategy()
}

fn iokit_power_fns() -> Option<&'static IokitPowerFns> {
    static FNS: OnceLock<Option<IokitPowerFns>> = OnceLock::new();
    FNS.get_or_init(|| {
        // SAFETY: the resolved symbols are documented IOKit C functions whose
        // pointer types match the declarations above; handles are kept loaded
        // for the process lifetime by `resolve_symbol`.
        unsafe { load_iokit_power_fns() }
    })
    .as_ref()
}

unsafe fn load_iokit_power_fns() -> Option<IokitPowerFns> {
    let find = resolve_symbol(IOKIT_PATH, c"IOPMFindPowerManagement")?;
    let sleep = resolve_symbol(IOKIT_PATH, c"IOPMSleepSystem")?;
    let close = resolve_symbol(IOKIT_PATH, c"IOServiceClose");
    // SAFETY: the symbol names above are the exact IOKit C entry points and
    // the target function pointer types match their documented signatures.
    let find_power_management =
        unsafe { std::mem::transmute::<*mut c_void, IOPMFindPowerManagementFn>(find) };
    // SAFETY: see above.
    let sleep_system = unsafe { std::mem::transmute::<*mut c_void, IOPMSleepSystemFn>(sleep) };
    let close_service = close.map(|pointer| {
        // SAFETY: see above.
        unsafe { std::mem::transmute::<*mut c_void, IOServiceCloseFn>(pointer) }
    });
    Some(IokitPowerFns {
        find_power_management,
        sleep_system,
        close_service,
    })
}

fn resolve_symbol(path: &std::ffi::CStr, name: &std::ffi::CStr) -> Option<*mut c_void> {
    // SAFETY: `RTLD_DEFAULT` and the symbol name are valid for `dlsym`; the
    // returned pointer is only checked for null here.
    let direct = unsafe { libc::dlsym(libc::RTLD_DEFAULT, name.as_ptr()) };
    if !direct.is_null() {
        return Some(direct);
    }
    // SAFETY: `path` is a NUL-terminated framework path and the flags are valid
    // `dlopen` flags. The handle is intentionally not closed so the resolved
    // symbol pointer stays valid for the process lifetime.
    let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL) };
    if handle.is_null() {
        return None;
    }
    // SAFETY: `handle` is a live dlopen handle and `name` is NUL-terminated.
    let symbol = unsafe { libc::dlsym(handle, name.as_ptr()) };
    if symbol.is_null() {
        tracing::debug!(
            path = %path.to_string_lossy(),
            symbol = %name.to_string_lossy(),
            "macOS framework symbol unavailable"
        );
        None
    } else {
        Some(symbol)
    }
}

fn iokit_sleep() -> Result<(), IokitSleepError> {
    debug_assert_eq!(
        action_strategy(MacPowerAction::Suspend),
        PowerStrategy::IokitSleep
    );
    let Some(fns) = iokit_power_fns() else {
        return Err(IokitSleepError::Unavailable(
            "IOKit power management symbols are unavailable".to_string(),
        ));
    };
    // SAFETY: `IOPMFindPowerManagement` accepts a master port (`MACH_PORT_NULL`
    // = 0) and returns a power-management connection port or 0 on failure.
    let root_domain = unsafe { (fns.find_power_management)(0) };
    if root_domain == 0 {
        return Err(IokitSleepError::Unavailable(
            "IOPMFindPowerManagement returned no power-management port".to_string(),
        ));
    }
    // SAFETY: `root_domain` is a live IOKit connection returned above.
    let result = unsafe { (fns.sleep_system)(root_domain) };
    if let Some(close_service) = fns.close_service {
        // SAFETY: `root_domain` is still owned by this call and has not been
        // closed yet.
        let _ = unsafe { close_service(root_domain) };
    }
    map_kern_return(MacPowerAction::Suspend, result).map_err(IokitSleepError::Call)
}

fn lock_screen_native() -> Result<(), String> {
    let Some(symbol) = resolve_login_symbol(c"SACLockScreenImmediate") else {
        return Err(format_power_error(
            MacPowerAction::LockScreen,
            "SACLockScreenImmediate is unavailable from login.framework",
        ));
    };
    // SAFETY: the symbol is resolved by name from `login.framework`; its
    // documented C signature takes no arguments and returns no value.
    let lock = unsafe { std::mem::transmute::<*mut c_void, SacLockScreenImmediateFn>(symbol) };
    // SAFETY: calling the resolved login.framework entry point on the current
    // thread locks the active session.
    unsafe { lock() };
    tracing::debug!("called SACLockScreenImmediate");
    Ok(())
}

fn resolve_login_symbol(name: &std::ffi::CStr) -> Option<*mut c_void> {
    for path in LOGIN_FRAMEWORK_PATHS {
        // SAFETY: `path` and `name` are valid C strings; `resolve_symbol`
        // handles null results and deliberately keeps any opened handle alive.
        let symbol = resolve_symbol(path, name);
        if symbol.is_some() {
            return symbol;
        }
    }
    None
}

fn run_applescript(action: MacPowerAction) -> Result<(), String> {
    debug_assert!(matches!(
        action.strategy(),
        PowerStrategy::AppleScriptSystemEvents | PowerStrategy::IokitSleep
    ));
    let Some(source) = applescript_source(action) else {
        return Err(format_power_error(
            action,
            "no AppleScript source is defined for this action",
        ));
    };
    let source = NSString::from_str(source);
    let Some(script) = NSAppleScript::initWithSource(NSAppleScript::alloc(), &source) else {
        return Err(format_power_error(
            action,
            "NSAppleScript initialization failed",
        ));
    };
    let mut error_info: Option<Retained<NSDictionary<NSString, objc2::runtime::AnyObject>>> = None;
    // SAFETY: `error_info` is a valid out-pointer for an optional NSDictionary
    // and the script was initialized above.
    let _result = unsafe { script.executeAndReturnError(Some(&mut error_info)) };
    if let Some(info) = error_info {
        // SAFETY: `NSAppleScriptErrorMessage` is an immutable Foundation
        // constant valid for the process lifetime.
        let key: &NSString = unsafe { NSAppleScriptErrorMessage };
        let message = info
            .objectForKey(key)
            .and_then(|value| value.downcast::<NSString>().ok())
            .map(|value| value.to_string())
            .unwrap_or_else(|| "AppleScript execution failed".to_string());
        return Err(format_power_error(action, &message));
    }
    tracing::debug!(
        action = action.as_str(),
        "AppleScript power action completed"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::power::map_call_result;
    use super::*;

    #[test]
    fn power_native_mappings_match_pure_contract() {
        assert_eq!(
            action_strategy(MacPowerAction::Suspend),
            PowerStrategy::IokitSleep
        );
        assert!(applescript_source(MacPowerAction::Shutdown).is_some());
        assert!(applescript_source(MacPowerAction::LockScreen).is_none());
        assert_eq!(map_call_result(MacPowerAction::Suspend, true, None), Ok(()));
    }
}
