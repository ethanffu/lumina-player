//! Pure idle-inhibit state machine for macOS `IOPMAssertion` lifecycle.
//!
//! The state machine is self-contained (Rust `std` only, no platform FFI) and
//! emits idempotent [`IdleInhibitAction`] values. Compass's macOS adapter owns
//! the actual assertion id/cookie and performs the IOKit calls:
//!
//! 1. Convert the desired playback condition into [`IdleInhibitInput`]. Only
//!    `PlayingMediaLoaded` requests an assertion; `Paused`, `StoppedOrIdle`,
//!    `Shutdown` and `FeatureDisabled` release it.
//! 2. Call [`IdleInhibitorState::decide`] on every update.
//! 3. On `Acquire`, call `IOPMAssertionCreateWithName` (for example
//!    `kIOPMAssertionTypeNoDisplaySleep`, `kIOPMAssertionLevelOn`, and a
//!    `CFString` reason) and immediately report the result with
//!    [`IdleInhibitorState::on_acquire_result`]. `kIOReturnSuccess` means
//!    `true`; any other return means `false`. Store the returned
//!    `IOPMAssertionID` only on success.
//! 4. On `Release`, call `IOPMAssertionRelease` for the stored id (if any) and
//!    drop it. Release is idempotent; a failed release is logged but the
//!    machine returns to inactive so playback/shutdown cannot wedge.
//! 5. On acquire failure the machine records `Failed`, does not claim active
//!    and suppresses repeated `Acquire` spam. Call
//!    [`IdleInhibitorState::retry`] for a timed/backoff retry, or transition
//!    the input away from `PlayingMediaLoaded` (for example pause) before
//!    playing again. `Shutdown` is terminal.
//!
//! Compass wires this behind `PlatformBridge`: add a state field and an
//! `Option<IOPMAssertionID>` (or wrapper type), call `decide` from `update`,
//! and call `shutdown`/release from `PlatformBridge::shutdown` and `Drop`.

/// Desired idle-inhibit condition derived from the player snapshot/feature
/// state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleInhibitInput {
    /// Playback is active and a media source is loaded.
    PlayingMediaLoaded,
    /// Media is loaded but paused.
    Paused,
    /// Stopped, EOF, idle or playing without a loaded source.
    StoppedOrIdle,
    /// Application shutdown; release any assertion and stay terminal.
    Shutdown,
    /// Idle inhibition is disabled in settings/feature gates.
    FeatureDisabled,
}

impl IdleInhibitInput {
    /// True only for [`IdleInhibitInput::PlayingMediaLoaded`].
    pub const fn wants_inhibit(self) -> bool {
        matches!(self, Self::PlayingMediaLoaded)
    }
}

/// Idempotent IOPMAssertion lifecycle action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdleInhibitAction {
    /// Create/retain the platform assertion, then call `on_acquire_result`.
    Acquire,
    /// Release any held assertion. Safe to call when no id is stored.
    Release,
    /// No platform work is needed.
    None,
}

/// Internal lifecycle status, exposed for logging/tests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum IdleInhibitStatus {
    /// No assertion is held or pending.
    #[default]
    Inactive,
    /// `Acquire` was emitted; waiting for `on_acquire_result`.
    Acquiring,
    /// An assertion is held.
    Active,
    /// The most recent acquisition attempt failed; no assertion is held.
    Failed,
}

/// Pure lifecycle state machine for a single IOPMAssertion.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct IdleInhibitorState {
    status: IdleInhibitStatus,
    shut_down: bool,
}

impl IdleInhibitorState {
    pub const fn new() -> Self {
        Self {
            status: IdleInhibitStatus::Inactive,
            shut_down: false,
        }
    }

    pub const fn status(&self) -> IdleInhibitStatus {
        self.status
    }

    /// True only while an assertion is actually held (`Active`).
    pub const fn is_active(&self) -> bool {
        matches!(self.status, IdleInhibitStatus::Active)
    }

    /// True after an acquisition failure until a transition or retry.
    pub const fn is_failed(&self) -> bool {
        matches!(self.status, IdleInhibitStatus::Failed)
    }

    pub const fn is_shut_down(&self) -> bool {
        self.shut_down
    }

    /// Apply the desired condition and return the idempotent platform action.
    pub fn decide(&mut self, input: IdleInhibitInput) -> IdleInhibitAction {
        if input == IdleInhibitInput::Shutdown {
            self.shut_down = true;
            return self.release_held();
        }
        if self.shut_down {
            return IdleInhibitAction::None;
        }

        if input.wants_inhibit() {
            match self.status {
                IdleInhibitStatus::Inactive => {
                    self.status = IdleInhibitStatus::Acquiring;
                    IdleInhibitAction::Acquire
                }
                IdleInhibitStatus::Acquiring
                | IdleInhibitStatus::Active
                | IdleInhibitStatus::Failed => IdleInhibitAction::None,
            }
        } else {
            match self.status {
                IdleInhibitStatus::Active | IdleInhibitStatus::Acquiring => {
                    self.status = IdleInhibitStatus::Inactive;
                    IdleInhibitAction::Release
                }
                IdleInhibitStatus::Inactive | IdleInhibitStatus::Failed => {
                    self.status = IdleInhibitStatus::Inactive;
                    IdleInhibitAction::None
                }
            }
        }
    }

    /// Report the result of the `Acquire` action. Stale results (when the
    /// machine is no longer `Acquiring`) are ignored.
    pub fn on_acquire_result(&mut self, success: bool) {
        if self.status != IdleInhibitStatus::Acquiring {
            return;
        }
        self.status = if success {
            IdleInhibitStatus::Active
        } else {
            IdleInhibitStatus::Failed
        };
    }

    /// Clear a failed state so the next `PlayingMediaLoaded` emits `Acquire`.
    /// No-op in every other state (including after shutdown).
    pub fn retry(&mut self) {
        if !self.shut_down && self.status == IdleInhibitStatus::Failed {
            self.status = IdleInhibitStatus::Inactive;
        }
    }

    /// Convenience terminal shutdown transition.
    pub fn shutdown(&mut self) -> IdleInhibitAction {
        self.decide(IdleInhibitInput::Shutdown)
    }

    fn release_held(&mut self) -> IdleInhibitAction {
        let was_held = matches!(
            self.status,
            IdleInhibitStatus::Active | IdleInhibitStatus::Acquiring
        );
        self.status = IdleInhibitStatus::Inactive;
        if was_held {
            IdleInhibitAction::Release
        } else {
            IdleInhibitAction::None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acquires_once_while_playing_and_stays_active_idempotently() {
        let mut state = IdleInhibitorState::new();
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::Acquire
        );
        assert_eq!(state.status(), IdleInhibitStatus::Acquiring);
        assert!(!state.is_active());

        // Repeated updates before the result do not emit duplicate acquires.
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::None
        );

        state.on_acquire_result(true);
        assert!(state.is_active());
        assert_eq!(state.status(), IdleInhibitStatus::Active);
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::None
        );
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::None
        );
    }

    #[test]
    fn non_playing_inputs_release_once_then_noop() {
        let mut state = IdleInhibitorState::new();
        state.decide(IdleInhibitInput::PlayingMediaLoaded);
        state.on_acquire_result(true);

        assert_eq!(
            state.decide(IdleInhibitInput::Paused),
            IdleInhibitAction::Release
        );
        assert_eq!(state.status(), IdleInhibitStatus::Inactive);
        assert_eq!(
            state.decide(IdleInhibitInput::Paused),
            IdleInhibitAction::None
        );
        assert_eq!(
            state.decide(IdleInhibitInput::Paused),
            IdleInhibitAction::None
        );
    }

    #[test]
    fn paused_stopped_idle_and_disabled_start_inactive() {
        for input in [
            IdleInhibitInput::Paused,
            IdleInhibitInput::StoppedOrIdle,
            IdleInhibitInput::FeatureDisabled,
        ] {
            let mut state = IdleInhibitorState::new();
            assert_eq!(state.decide(input), IdleInhibitAction::None);
            assert_eq!(state.status(), IdleInhibitStatus::Inactive);
            assert!(!state.is_active());
        }
    }

    #[test]
    fn stop_idle_and_feature_disabled_release_active_assertion() {
        for input in [
            IdleInhibitInput::StoppedOrIdle,
            IdleInhibitInput::FeatureDisabled,
        ] {
            let mut state = IdleInhibitorState::new();
            assert_eq!(
                state.decide(IdleInhibitInput::PlayingMediaLoaded),
                IdleInhibitAction::Acquire
            );
            state.on_acquire_result(true);
            assert_eq!(state.decide(input), IdleInhibitAction::Release);
            assert!(!state.is_active());
            assert_eq!(state.decide(input), IdleInhibitAction::None);
        }
    }

    #[test]
    fn acquire_failure_does_not_claim_active_and_suppresses_spam() {
        let mut state = IdleInhibitorState::new();
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::Acquire
        );
        state.on_acquire_result(false);
        assert_eq!(state.status(), IdleInhibitStatus::Failed);
        assert!(state.is_failed());
        assert!(!state.is_active());

        // While still playing, failure is not retried every UI tick.
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::None
        );
        assert_eq!(state.status(), IdleInhibitStatus::Failed);
    }

    #[test]
    fn retry_after_failure_allows_fresh_acquire() {
        let mut state = IdleInhibitorState::new();
        state.decide(IdleInhibitInput::PlayingMediaLoaded);
        state.on_acquire_result(false);

        state.retry();
        assert_eq!(state.status(), IdleInhibitStatus::Inactive);
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::Acquire
        );
        state.on_acquire_result(true);
        assert!(state.is_active());
    }

    #[test]
    fn pause_after_failure_resets_without_release_then_play_retries() {
        let mut state = IdleInhibitorState::new();
        state.decide(IdleInhibitInput::PlayingMediaLoaded);
        state.on_acquire_result(false);

        assert_eq!(
            state.decide(IdleInhibitInput::Paused),
            IdleInhibitAction::None
        );
        assert_eq!(state.status(), IdleInhibitStatus::Inactive);
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::Acquire
        );
    }

    #[test]
    fn stale_acquire_results_are_ignored() {
        let mut state = IdleInhibitorState::new();
        state.decide(IdleInhibitInput::PlayingMediaLoaded);
        state.on_acquire_result(true);
        // Not acquiring anymore; a late failure cannot flip active to failed.
        state.on_acquire_result(false);
        assert!(state.is_active());

        let mut inactive = IdleInhibitorState::new();
        inactive.on_acquire_result(true);
        assert_eq!(inactive.status(), IdleInhibitStatus::Inactive);
    }

    #[test]
    fn shutdown_releases_once_is_terminal_and_ignores_retry() {
        let mut state = IdleInhibitorState::new();
        state.decide(IdleInhibitInput::PlayingMediaLoaded);
        state.on_acquire_result(true);

        assert_eq!(state.shutdown(), IdleInhibitAction::Release);
        assert!(state.is_shut_down());
        assert_eq!(state.shutdown(), IdleInhibitAction::None);
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::None
        );
        assert_eq!(state.status(), IdleInhibitStatus::Inactive);
    }

    #[test]
    fn shutdown_without_assertion_is_noop_and_failed_retry_is_cleared_by_shutdown() {
        let mut state = IdleInhibitorState::new();
        assert_eq!(state.shutdown(), IdleInhibitAction::None);
        assert!(state.is_shut_down());

        let mut failed = IdleInhibitorState::new();
        failed.decide(IdleInhibitInput::PlayingMediaLoaded);
        failed.on_acquire_result(false);
        assert_eq!(failed.shutdown(), IdleInhibitAction::None);
        assert!(failed.is_shut_down());
        assert_eq!(failed.status(), IdleInhibitStatus::Inactive);
        failed.retry();
        assert_eq!(failed.status(), IdleInhibitStatus::Inactive);
        assert_eq!(
            failed.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::None
        );
    }

    #[test]
    fn release_while_acquiring_cancels_and_late_result_is_ignored() {
        let mut state = IdleInhibitorState::new();
        assert_eq!(
            state.decide(IdleInhibitInput::PlayingMediaLoaded),
            IdleInhibitAction::Acquire
        );
        assert_eq!(
            state.decide(IdleInhibitInput::StoppedOrIdle),
            IdleInhibitAction::Release
        );
        assert_eq!(state.status(), IdleInhibitStatus::Inactive);
        state.on_acquire_result(true);
        assert_eq!(state.status(), IdleInhibitStatus::Inactive);
        assert!(!state.is_active());
    }
}
