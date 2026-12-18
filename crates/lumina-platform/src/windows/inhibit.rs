//! Windows idle / screen-saver inhibition via `SetThreadExecutionState`.
//!
//! Mirrors the Linux `crate::inhibit::Inhibitor` contract:
//!
//! * [`Inhibitor::start`] creates an inactive inhibitor (never fails);
//! * [`Inhibitor::set_active`] requests or releases inhibition idempotently;
//! * [`Inhibitor::shutdown`] (and `Drop`) releases any active inhibition and
//!   makes the state terminal.
//!
//! While active, the module applies
//! `ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED`; releasing
//! applies `ES_CONTINUOUS` alone. The pure flag/transition logic lives in
//! [`crate::windows::inhibit_logic`] so it is testable on Linux.
//!
//! # Thread affinity
//!
//! `SetThreadExecutionState` applies to the **calling thread**, not the whole
//! process. The UI must call `start`, `set_active` and `shutdown` from one
//! consistent thread (the UI/event-loop thread that also drives
//! `PlatformBridge::update` and `PlatformBridge::shutdown`). Calling
//! `set_active` from a different thread will not clear the execution state
//! previously set on the original thread.
//!
//! # Compass wiring request
//!
//! Adds `Win32_System_Power` to the existing `windows-sys` target dependency
//! for `SetThreadExecutionState`. In `crates/lumina-platform/src/lib.rs`:
//! add `#[cfg(target_os = "windows")] windows_inhibitor:
//! Option<windows::inhibit::Inhibitor>` and a matching `inhibit_active` flag
//! to `PlatformBridge`, initialize `Some(windows::inhibit::Inhibitor::start())`
//! in `start_with_channel`, update it from `PlatformBridge::update` using the
//! same `Playing && source.is_some()` condition as Linux, and call
//! `shutdown()` from `PlatformBridge::shutdown` on the same UI thread.

use std::sync::{Mutex, MutexGuard};

use windows_sys::Win32::System::Power::SetThreadExecutionState;

use crate::windows::inhibit_logic::{self, InhibitAction, InhibitState};

/// Handle to the Windows idle / screen-saver inhibitor.
///
/// See the module docs for the per-thread `SetThreadExecutionState` caveat.
pub struct Inhibitor {
    state: Mutex<InhibitState>,
}

impl Inhibitor {
    /// Create an inactive inhibitor and establish a clean released state for
    /// the calling thread. Never fails.
    pub fn start() -> Self {
        let inhibitor = Self {
            state: Mutex::new(InhibitState::new()),
        };
        Self::apply_action(InhibitAction::SetFlags(inhibit_logic::RELEASED_FLAGS));
        inhibitor
    }

    /// Request or release idle/display inhibition. Repeated calls are
    /// idempotent; calls after [`Inhibitor::shutdown`] are ignored.
    ///
    /// Must be called from the same thread as [`Inhibitor::start`].
    pub fn set_active(&self, active: bool) {
        let mut state = self.state_lock();
        let action = state.set_active(active);
        Self::apply_action(action);
    }

    /// Release any active inhibition and make the inhibitor terminal.
    /// Idempotent; must be called from the same thread as `start`.
    pub fn shutdown(&mut self) {
        let mut state = self.state_lock();
        let action = state.shutdown();
        Self::apply_action(action);
    }

    /// Whether inhibition is currently requested and applied.
    pub fn is_active(&self) -> bool {
        self.state_lock().is_active()
    }

    fn state_lock(&self) -> MutexGuard<'_, InhibitState> {
        self.state
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn apply_action(action: InhibitAction) {
        let InhibitAction::SetFlags(flags) = action else {
            return;
        };
        // SAFETY: SetThreadExecutionState takes only the flag bitmask and has
        // no pointer preconditions. A return value of 0 means failure.
        let previous = unsafe { SetThreadExecutionState(flags) };
        if previous == 0 {
            tracing::warn!(flags, "SetThreadExecutionState failed");
        }
    }
}

impl Default for Inhibitor {
    fn default() -> Self {
        Self::start()
    }
}

impl Drop for Inhibitor {
    fn drop(&mut self) {
        self.shutdown();
    }
}
