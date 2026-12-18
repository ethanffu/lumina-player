//! Windows always-on-top window integration via `WS_EX_TOPMOST`.
//!
//! [`set_always_on_top_hwnd`] toggles the `WS_EX_TOPMOST` extended style bit
//! while preserving every other ex-style bit (`GetWindowLongPtrW` /
//! `SetWindowLongPtrW`), then updates the z-order with
//! `SetWindowPos(HWND_TOPMOST | HWND_NOTOPMOST, SWP_NOSIZE | SWP_NOMOVE |
//! SWP_NOACTIVATE | SWP_NOOWNERZORDER)`. It returns the shared
//! [`crate::AlwaysOnTopOutcome`] (`Applied(bool)` or `Unsupported(String)`,
//! never `WaylandCompositorManaged`). Pure ex-style computation and error
//! classification live in [`crate::windows::always_on_top_logic`].
//!
//! The entry point takes a raw HWND (`isize`, matching
//! `raw_window_handle::Win32WindowHandle::hwnd.get()`). `raw-window-handle` is
//! currently only a Linux/macOS target dependency of `lumina-platform`, so no
//! generic `HasWindowHandle` wrapper is provided here.
//!
//! # Compass wiring request
//!
//! Adds `Win32_UI_WindowsAndMessaging` (`GetWindowLongPtrW`,
//! `SetWindowLongPtrW`, `SetWindowPos`, `GWL_EXSTYLE`, `WS_EX_TOPMOST`,
//! `HWND_TOPMOST`, `HWND_NOTOPMOST`, `SWP_*`) to the existing `windows-sys`
//! target dependency. To wire the generic shared facade in
//! `crates/lumina-platform/src/lib.rs`, also add
//! `raw-window-handle.workspace = true` to
//! `[target.'cfg(target_os = "windows")'.dependencies]` in
//! `crates/lumina-platform/Cargo.toml`, narrow the non-Linux
//! `set_always_on_top` stub cfg to also exclude `target_os = "windows"`, and
//! add a Windows wrapper that extracts `RawWindowHandle::Win32(handle)` and
//! calls `crate::windows::always_on_top::set_always_on_top_hwnd(handle.hwnd.get(), enabled)`.

use windows_sys::Win32::Foundation::{GetLastError, HWND, SetLastError};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOOWNERZORDER, SWP_NOSIZE, SetWindowLongPtrW, SetWindowPos,
};

use crate::AlwaysOnTopOutcome;
use crate::windows::always_on_top_logic;

/// Request always-on-top (`enabled = true`) or normal stacking for a Win32
/// window handle.
///
/// `hwnd` is the raw `HWND` value (`0` is rejected as invalid). Returns
/// [`AlwaysOnTopOutcome::Applied`] only after both the extended style write
/// and the z-order update succeed; any failure returns
/// [`AlwaysOnTopOutcome::Unsupported`] with a clean reason. On a z-order
/// failure the previous ex-style bits are restored best-effort.
pub fn set_always_on_top_hwnd(hwnd: isize, enabled: bool) -> AlwaysOnTopOutcome {
    if let Err(reason) = always_on_top_logic::validate_hwnd(hwnd) {
        return AlwaysOnTopOutcome::Unsupported(reason);
    }
    let window: HWND = hwnd as HWND;

    // SAFETY: `window` is a non-null caller-supplied HWND. GetWindowLongPtrW
    // and SetLastError have no other pointer preconditions.
    let old_ex_style = unsafe {
        SetLastError(0);
        let value = GetWindowLongPtrW(window, GWL_EXSTYLE);
        let error = GetLastError();
        if let Err(reason) =
            always_on_top_logic::check_style_call("reading window extended style", value, error)
        {
            return AlwaysOnTopOutcome::Unsupported(reason);
        }
        value
    };

    let new_ex_style = always_on_top_logic::compute_ex_style(old_ex_style as u32, enabled);

    // SAFETY: `window` is a non-null caller-supplied HWND; GWL_EXSTYLE takes
    // an isize value and GetLastError is read immediately after the call.
    let style_result = unsafe {
        SetLastError(0);
        let previous = SetWindowLongPtrW(window, GWL_EXSTYLE, new_ex_style as isize);
        let error = GetLastError();
        always_on_top_logic::check_style_call("updating window extended style", previous, error)
    };
    if let Err(reason) = style_result {
        return AlwaysOnTopOutcome::Unsupported(reason);
    }

    let insert_after = if enabled {
        HWND_TOPMOST
    } else {
        HWND_NOTOPMOST
    };
    // SAFETY: `window` is a non-null caller-supplied HWND; SetWindowPos takes
    // plain integral position/size values and flags.
    let pos_success = unsafe {
        SetWindowPos(
            window,
            insert_after,
            0,
            0,
            0,
            0,
            SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE | SWP_NOOWNERZORDER,
        ) != 0
    };
    let raw_error = if pos_success {
        0
    } else {
        // SAFETY: GetLastError has no preconditions and is read immediately
        // after the failed SetWindowPos call.
        unsafe { GetLastError() }
    };
    if let Err(reason) = always_on_top_logic::map_window_pos_result(pos_success, raw_error) {
        // Best-effort rollback so a failed z-order update does not leave
        // WS_EX_TOPMOST out of sync with the window's actual state.
        // SAFETY: `window` is a non-null HWND and `old_ex_style` came from
        // GetWindowLongPtrW for the same handle.
        unsafe {
            SetLastError(0);
            let _ = SetWindowLongPtrW(window, GWL_EXSTYLE, old_ex_style);
        }
        return AlwaysOnTopOutcome::Unsupported(reason);
    }

    AlwaysOnTopOutcome::Applied(enabled)
}
