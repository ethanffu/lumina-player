//! Native macOS idle-inhibit adapter backed by IOKit power assertions.
//!
//! Wraps the pure [`IdleInhibitorState`] lifecycle with the actual
//! `IOPMAssertionCreateWithName` / `IOPMAssertionRelease` calls from
//! `objc2-io-kit` (`pwr_mgt`). Failures are logged and never abort playback:
//! the pure state records `Failed` and suppresses retry spam until the input
//! changes or [`IdleInhibitAdapter::retry`] is called.
//!
//! IOKit power assertions are process-local kernel handles and do not require a
//! main-thread caller; `PlatformBridge::update` and `shutdown`/`Drop` may call
//! this adapter from any thread.

use lumina_core::PlaybackStatus;
use objc2_core_foundation::CFString;
use objc2_io_kit::{
    IOPMAssertionCreateWithName, IOPMAssertionID, IOPMAssertionRelease, IOReturn,
    kIOPMAssertionLevelOn, kIOPMNullAssertionID, kIOReturnSuccess,
};

use super::idle_inhibit::{
    IdleInhibitAction, IdleInhibitInput, IdleInhibitStatus, IdleInhibitorState,
};

/// `IOPMLib.h` assertion type requesting that the display not sleep while
/// playing media. `objc2-io-kit` 0.3.2 does not export the `CFStringRef`
/// `kIOPMAssertionType*` constants, so we spell out the documented value for
/// `kIOPMAssertionTypePreventUserIdleDisplaySleep` (the modern replacement for
/// the deprecated `kIOPMAssertionTypeNoDisplaySleep`).
pub const ASSERTION_TYPE_NO_DISPLAY_SLEEP: &str = "PreventUserIdleDisplaySleep";

/// Human-readable reason shown by macOS power-assertion diagnostics.
pub const ASSERTION_REASON: &str = "Lumina Player is playing media";

/// Map a player snapshot's playback status/source/feature flag to the pure
/// idle-inhibit input.
///
/// Only `Playing` with a loaded media source requests display sleep
/// inhibition. Disabled feature gates always release an existing assertion.
pub fn input_for_snapshot(
    status: PlaybackStatus,
    source_loaded: bool,
    feature_enabled: bool,
) -> IdleInhibitInput {
    if !feature_enabled {
        return IdleInhibitInput::FeatureDisabled;
    }
    match (status, source_loaded) {
        (PlaybackStatus::Playing, true) => IdleInhibitInput::PlayingMediaLoaded,
        (PlaybackStatus::Paused, _) => IdleInhibitInput::Paused,
        _ => IdleInhibitInput::StoppedOrIdle,
    }
}

/// Owns the pure idle-inhibit state machine and the live `IOPMAssertionID`.
pub struct IdleInhibitAdapter {
    state: IdleInhibitorState,
    assertion_id: Option<IOPMAssertionID>,
}

impl IdleInhibitAdapter {
    pub const fn new() -> Self {
        Self {
            state: IdleInhibitorState::new(),
            assertion_id: None,
        }
    }

    /// Apply the desired condition and perform the matching IOKit call.
    ///
    /// Returns the idempotent [`IdleInhibitAction`] decided by the pure state
    /// machine (`Acquire`, `Release` or `None`). An acquire failure is logged,
    /// reported to the pure state with `on_acquire_result(false)`, and leaves
    /// no assertion ID stored.
    pub fn apply(&mut self, input: IdleInhibitInput) -> IdleInhibitAction {
        let action = self.state.decide(input);
        match action {
            IdleInhibitAction::Acquire => match create_assertion() {
                Ok(assertion_id) => {
                    self.assertion_id = Some(assertion_id);
                    self.state.on_acquire_result(true);
                    tracing::debug!(
                        assertion_id,
                        assertion_type = ASSERTION_TYPE_NO_DISPLAY_SLEEP,
                        "acquired IOPMAssertion"
                    );
                }
                Err(code) => {
                    self.assertion_id = None;
                    self.state.on_acquire_result(false);
                    tracing::warn!(
                        result = code,
                        assertion_type = ASSERTION_TYPE_NO_DISPLAY_SLEEP,
                        "failed to acquire IOPMAssertion; continuing playback"
                    );
                }
            },
            IdleInhibitAction::Release => {
                self.release_assertion();
            }
            IdleInhibitAction::None => {
                // Keep any stored id consistent with the pure state; a stale
                // id should only be possible if release failed previously.
                if !self.state.is_active() && self.assertion_id.is_some() {
                    self.release_assertion();
                }
            }
        }
        action
    }

    /// Clear a recorded acquire failure so the next `PlayingMediaLoaded` update
    /// retries acquiring an assertion.
    pub fn retry(&mut self) {
        self.state.retry();
    }

    /// Release any held assertion and make the state machine terminal.
    pub fn shutdown(&mut self) {
        let _ = self.state.shutdown();
        self.release_assertion();
    }

    pub const fn status(&self) -> IdleInhibitStatus {
        self.state.status()
    }

    pub const fn is_active(&self) -> bool {
        self.state.is_active()
    }

    pub const fn is_failed(&self) -> bool {
        self.state.is_failed()
    }

    pub const fn is_shut_down(&self) -> bool {
        self.state.is_shut_down()
    }

    pub const fn assertion_id(&self) -> Option<IOPMAssertionID> {
        self.assertion_id
    }

    fn release_assertion(&mut self) {
        let Some(assertion_id) = self.assertion_id.take() else {
            return;
        };
        let result = IOPMAssertionRelease(assertion_id);
        if result != kIOReturnSuccess {
            tracing::warn!(assertion_id, result, "failed to release IOPMAssertion");
        } else {
            tracing::debug!(assertion_id, "released IOPMAssertion");
        }
    }
}

impl Default for IdleInhibitAdapter {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for IdleInhibitAdapter {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn create_assertion() -> Result<IOPMAssertionID, IOReturn> {
    let assertion_type = CFString::from_static_str(ASSERTION_TYPE_NO_DISPLAY_SLEEP);
    let reason = CFString::from_static_str(ASSERTION_REASON);
    let mut assertion_id: IOPMAssertionID = kIOPMNullAssertionID;
    // SAFETY: Both CFStrings outlive the call; `assertion_id` is a valid
    // out-pointer; the level constant is `kIOPMAssertionLevelOn`.
    let result = unsafe {
        IOPMAssertionCreateWithName(
            Some(&assertion_type),
            kIOPMAssertionLevelOn,
            Some(&reason),
            &mut assertion_id,
        )
    };
    if result != kIOReturnSuccess || assertion_id == kIOPMNullAssertionID {
        // Defensive: a successful call must return a non-null assertion id.
        return Err(result);
    }
    Ok(assertion_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snapshot_mapping_matches_pure_contract() {
        assert_eq!(
            input_for_snapshot(PlaybackStatus::Playing, true, true),
            IdleInhibitInput::PlayingMediaLoaded
        );
        assert_eq!(
            input_for_snapshot(PlaybackStatus::Playing, false, true),
            IdleInhibitInput::StoppedOrIdle
        );
        assert_eq!(
            input_for_snapshot(PlaybackStatus::Paused, true, true),
            IdleInhibitInput::Paused
        );
        assert_eq!(
            input_for_snapshot(PlaybackStatus::Loading, true, true),
            IdleInhibitInput::StoppedOrIdle
        );
        assert_eq!(
            input_for_snapshot(PlaybackStatus::Stopped, true, true),
            IdleInhibitInput::StoppedOrIdle
        );
        assert_eq!(
            input_for_snapshot(PlaybackStatus::Idle, false, true),
            IdleInhibitInput::StoppedOrIdle
        );
        assert_eq!(
            input_for_snapshot(PlaybackStatus::Playing, true, false),
            IdleInhibitInput::FeatureDisabled
        );
    }
}
