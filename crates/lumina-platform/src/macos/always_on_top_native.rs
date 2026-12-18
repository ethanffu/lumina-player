//! Native macOS always-on-top adapter for `NSWindow.level`.
//!
//! Uses the pure [`AlwaysOnTopState`] decision machine in
//! [`super::always_on_top`], extracts the `NSWindow` from the GPUI window's
//! `RawWindowHandle::AppKit` (`nr_view` -> NSView), applies
//! `NSFloatingWindowLevel`/`NSNormalWindowLevel`, and converts the local
//! outcome into the shared [`crate::AlwaysOnTopOutcome`]. `WaylandCompositorManaged`
//! is never produced on macOS.
//!
//! AppKit window access must happen on the main thread. Requests from other
//! threads return `Unsupported` without touching Objective-C objects.

use std::sync::{Mutex, MutexGuard};

use objc2::MainThreadMarker;
use objc2_app_kit::{NSFloatingWindowLevel, NSNormalWindowLevel, NSView, NSWindow, NSWindowLevel};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawWindowHandle};

use super::always_on_top::{
    AlwaysOnTopAction, AlwaysOnTopOutcome as LocalOutcome, AlwaysOnTopState, WindowAvailability,
    WindowLevel,
};

static STATE: Mutex<AlwaysOnTopState> = Mutex::new(AlwaysOnTopState::new());

const MAIN_THREAD_REASON: &str = "NSWindow level changes must run on the main thread";

fn state_lock() -> MutexGuard<'static, AlwaysOnTopState> {
    STATE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn to_shared(outcome: LocalOutcome) -> crate::AlwaysOnTopOutcome {
    match outcome {
        LocalOutcome::Applied(enabled) => crate::AlwaysOnTopOutcome::Applied(enabled),
        LocalOutcome::Unsupported(reason) => crate::AlwaysOnTopOutcome::Unsupported(reason),
    }
}

/// Request always-on-top (`enabled = true`) or normal stacking for an AppKit
/// window.
///
/// Returns the shared [`crate::AlwaysOnTopOutcome`]. A window without an
/// `AppKit` handle, a missing `NSWindow`, or a request off the main thread is
/// reported as `Unsupported(reason)` (never `WaylandCompositorManaged`).
pub fn set_always_on_top<W: HasWindowHandle + HasDisplayHandle>(
    window: &W,
    enabled: bool,
) -> crate::AlwaysOnTopOutcome {
    let mut state = state_lock();

    if MainThreadMarker::new().is_none() {
        let decision = state.request(
            enabled,
            WindowAvailability::Unsupported(MAIN_THREAD_REASON.into()),
        );
        return to_shared(decision.outcome);
    }

    let handle = match window.window_handle() {
        Ok(handle) => handle,
        Err(err) => {
            let decision = state.request(
                enabled,
                WindowAvailability::Unsupported(format!("window handle unavailable: {err}")),
            );
            return to_shared(decision.outcome);
        }
    };

    let ns_window = match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => {
            // SAFETY: `ns_view` is a live NSView pointer supplied by GPUI's
            // window handle. We are on the main thread and only read its
            // associated window, returning a retained NSWindow handle.
            let view = unsafe { &*handle.ns_view.as_ptr().cast::<NSView>() };
            view.window()
        }
        other => {
            let decision = state.request(
                enabled,
                WindowAvailability::Unsupported(format!(
                    "always-on-top is not supported on this windowing system ({other:?})"
                )),
            );
            return to_shared(decision.outcome);
        }
    };

    let Some(ns_window) = ns_window else {
        let decision = state.request(enabled, WindowAvailability::Missing);
        return to_shared(decision.outcome);
    };

    let decision = state.request(enabled, WindowAvailability::Available);
    if let AlwaysOnTopAction::SetLevel(target) = decision.action {
        let native_level = window_level(target);
        ns_window.setLevel(native_level);
        if ns_window.level() != native_level {
            state.mark_apply_failed();
            return crate::AlwaysOnTopOutcome::Unsupported(
                "failed to update NSWindow.level".to_string(),
            );
        }
    }
    to_shared(decision.outcome)
}

fn window_level(level: WindowLevel) -> NSWindowLevel {
    match level {
        WindowLevel::Floating => NSFloatingWindowLevel,
        WindowLevel::Normal => NSNormalWindowLevel,
    }
}

/// Forget the cached window level after GPUI recreates the underlying
/// `NSWindow`; the next request re-applies the desired level.
pub fn window_replaced() {
    state_lock().window_replaced();
}

/// Last level successfully applied, for diagnostics/tests.
pub fn current_level() -> Option<WindowLevel> {
    state_lock().current_level()
}

/// Apply a level directly to an `NSWindow` on the main thread.
///
/// Kept as a small helper for tests and future native-view integration; the
/// main entry point is [`set_always_on_top`].
#[doc(hidden)]
pub fn apply_level(ns_window: &NSWindow, level: WindowLevel) -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    let native_level = window_level(level);
    ns_window.setLevel(native_level);
    ns_window.level() == native_level
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_level_mapping_matches_appkit_constants() {
        assert_eq!(window_level(WindowLevel::Floating), NSFloatingWindowLevel);
        assert_eq!(window_level(WindowLevel::Normal), NSNormalWindowLevel);
    }
}
