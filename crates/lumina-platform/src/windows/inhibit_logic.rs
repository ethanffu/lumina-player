//! Pure execution-state transition and flag logic for Windows idle inhibition.
//!
//! This module is `std`-only and has no `windows-sys` imports so it can be
//! compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_power_inhibit_logic.rs` with
//! `#[path = "../src/windows/inhibit_logic.rs"] mod inhibit_logic;`.
//!
//! The flag values mirror the `Win32::System::Power::EXECUTION_STATE`
//! constants in `windows-sys` (`ES_CONTINUOUS = 0x8000_0000`,
//! `ES_SYSTEM_REQUIRED = 0x1`, `ES_DISPLAY_REQUIRED = 0x2`).

/// Keeps the execution state in effect until the next call.
pub const ES_CONTINUOUS: u32 = 0x8000_0000;
/// Keeps the system awake (prevents idle system sleep).
pub const ES_SYSTEM_REQUIRED: u32 = 0x0000_0001;
/// Keeps the display awake (prevents screen saver / display idle).
pub const ES_DISPLAY_REQUIRED: u32 = 0x0000_0002;

/// Execution-state flags passed to `SetThreadExecutionState` while active.
pub const ACTIVE_FLAGS: u32 = ES_CONTINUOUS | ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED;
/// Execution-state flags passed to clear inhibition on release.
pub const RELEASED_FLAGS: u32 = ES_CONTINUOUS;

/// Idempotent inhibitor lifecycle action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InhibitAction {
    /// Call `SetThreadExecutionState(flags)` with the given flags.
    SetFlags(u32),
    /// The desired state already matches; no platform call is needed.
    None,
}

/// Pure state machine for one Windows thread's execution-state inhibitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InhibitState {
    active: bool,
    shut_down: bool,
}

impl InhibitState {
    pub const fn new() -> Self {
        Self {
            active: false,
            shut_down: false,
        }
    }

    pub const fn is_active(&self) -> bool {
        self.active
    }

    pub const fn is_shut_down(&self) -> bool {
        self.shut_down
    }

    /// Effective execution-state flags for the current state.
    pub const fn flags(&self) -> u32 {
        flags_for_active(self.active)
    }

    /// Request or release inhibition. Repeated calls with the same desired
    /// state, and calls after shutdown, return [`InhibitAction::None`].
    pub fn set_active(&mut self, active: bool) -> InhibitAction {
        if self.shut_down || self.active == active {
            return InhibitAction::None;
        }
        self.active = active;
        InhibitAction::SetFlags(flags_for_active(active))
    }

    /// Release inhibition (if active) and make the state terminal.
    pub fn shutdown(&mut self) -> InhibitAction {
        if self.shut_down {
            return InhibitAction::None;
        }
        let was_active = self.active;
        self.active = false;
        self.shut_down = true;
        if was_active {
            InhibitAction::SetFlags(RELEASED_FLAGS)
        } else {
            InhibitAction::None
        }
    }
}

/// Flags to pass to `SetThreadExecutionState` for the desired active state.
pub const fn flags_for_active(active: bool) -> u32 {
    if active { ACTIVE_FLAGS } else { RELEASED_FLAGS }
}
