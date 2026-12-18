//! Pure always-on-top decision logic for macOS `NSWindow.level`.
//!
//! This module contains no AppKit FFI so it can be unit-tested on Linux.
//! Compass's macOS adapter maps `NSWindow`/support state into
//! [`WindowAvailability`], calls [`AlwaysOnTopState::request`] with the
//! requested pin state, applies [`AlwaysOnTopAction::SetLevel`]
//! (`Floating` -> `NSFloatingWindowLevel`, `Normal` -> `NSNormalWindowLevel`),
//! and converts the returned [`AlwaysOnTopOutcome`] into the shared
//! `lumina_platform::AlwaysOnTopOutcome`:
//!
//! * `AlwaysOnTopOutcome::Applied(enabled)` -> shared `Applied(enabled)`
//! * `AlwaysOnTopOutcome::Unsupported(reason)` -> shared `Unsupported(reason)`
//!
//! The shared `WaylandCompositorManaged` variant is never produced on macOS.
//!
//! If the AppKit level assignment itself fails after a `SetLevel` decision,
//! call [`AlwaysOnTopState::mark_apply_failed`] and return the shared
//! `Unsupported(reason)` outcome; repeated requests will then retry instead of
//! assuming the window already reached the target level. Call
//! [`AlwaysOnTopState::window_replaced`] when the underlying `NSWindow` is
//! recreated. The UI expects `Applied(applied)` to set its `always_on_top`
//! flag/OSD and `Unsupported(message)` to clear the flag and show the
//! localized unavailable message.

/// Target AppKit window stacking level.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowLevel {
    /// `NSNormalWindowLevel`.
    Normal,
    /// `NSFloatingWindowLevel`.
    Floating,
}

/// Whether a mutable `NSWindow` is currently available.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WindowAvailability {
    /// A window exists and supports mutating its level.
    Available,
    /// No window exists (for example before the first window opens or after
    /// it closes).
    Missing,
    /// The window exists but cannot be mutated, with a caller-supplied reason.
    Unsupported(String),
}

/// Platform action requested by the decision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlwaysOnTopAction {
    /// Assign the window's level to this value.
    SetLevel(WindowLevel),
    /// The window is already at the requested level or no window is usable.
    None,
}

/// macOS-local equivalent of the shared `AlwaysOnTopOutcome` variants that are
/// reachable on macOS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlwaysOnTopOutcome {
    /// The window level matches the requested pin state (`true` = pinned).
    Applied(bool),
    /// No window or a non-mutable window prevented the change.
    Unsupported(String),
}

/// Decision returned for one always-on-top request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlwaysOnTopDecision {
    pub action: AlwaysOnTopAction,
    pub outcome: AlwaysOnTopOutcome,
}

/// Reason used when no `NSWindow` is available.
pub const WINDOW_UNAVAILABLE_REASON: &str = "window is not available";

/// Stateful, idempotent always-on-top controller for a single window.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AlwaysOnTopState {
    current_level: Option<WindowLevel>,
}

impl AlwaysOnTopState {
    pub const fn new() -> Self {
        Self {
            current_level: None,
        }
    }

    /// Last level successfully applied by the adapter, if known.
    pub const fn current_level(&self) -> Option<WindowLevel> {
        self.current_level
    }

    /// Map the desired pin state and window availability into an idempotent
    /// action and outcome.
    pub fn request(
        &mut self,
        enabled: bool,
        availability: WindowAvailability,
    ) -> AlwaysOnTopDecision {
        match availability {
            WindowAvailability::Available => {
                let target = if enabled {
                    WindowLevel::Floating
                } else {
                    WindowLevel::Normal
                };
                if self.current_level == Some(target) {
                    AlwaysOnTopDecision {
                        action: AlwaysOnTopAction::None,
                        outcome: AlwaysOnTopOutcome::Applied(enabled),
                    }
                } else {
                    self.current_level = Some(target);
                    AlwaysOnTopDecision {
                        action: AlwaysOnTopAction::SetLevel(target),
                        outcome: AlwaysOnTopOutcome::Applied(enabled),
                    }
                }
            }
            WindowAvailability::Missing => {
                self.current_level = None;
                AlwaysOnTopDecision {
                    action: AlwaysOnTopAction::None,
                    outcome: AlwaysOnTopOutcome::Unsupported(WINDOW_UNAVAILABLE_REASON.to_string()),
                }
            }
            WindowAvailability::Unsupported(reason) => {
                self.current_level = None;
                AlwaysOnTopDecision {
                    action: AlwaysOnTopAction::None,
                    outcome: AlwaysOnTopOutcome::Unsupported(reason),
                }
            }
        }
    }

    /// Report that applying the previous `SetLevel` action failed. The next
    /// request will emit `SetLevel` again instead of assuming success.
    pub fn mark_apply_failed(&mut self) {
        self.current_level = None;
    }

    /// Forget the cached level after the `NSWindow` is replaced/recreated.
    pub fn window_replaced(&mut self) {
        self.current_level = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(state: &mut AlwaysOnTopState, enabled: bool) -> AlwaysOnTopDecision {
        state.request(enabled, WindowAvailability::Available)
    }

    #[test]
    fn first_pin_sets_floating_level() {
        let mut state = AlwaysOnTopState::new();
        assert_eq!(state.current_level(), None);
        let decision = request(&mut state, true);
        assert_eq!(
            decision.action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Floating)
        );
        assert_eq!(decision.outcome, AlwaysOnTopOutcome::Applied(true));
        assert_eq!(state.current_level(), Some(WindowLevel::Floating));
    }

    #[test]
    fn repeated_pin_and_unpin_requests_are_idempotent() {
        let mut state = AlwaysOnTopState::new();
        assert_eq!(
            request(&mut state, true).action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Floating)
        );

        let repeated = request(&mut state, true);
        assert_eq!(repeated.action, AlwaysOnTopAction::None);
        assert_eq!(repeated.outcome, AlwaysOnTopOutcome::Applied(true));

        let unpin = request(&mut state, false);
        assert_eq!(
            unpin.action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Normal)
        );
        assert_eq!(unpin.outcome, AlwaysOnTopOutcome::Applied(false));

        let repeated_unpin = request(&mut state, false);
        assert_eq!(repeated_unpin.action, AlwaysOnTopAction::None);
        assert_eq!(repeated_unpin.outcome, AlwaysOnTopOutcome::Applied(false));
    }

    #[test]
    fn alternating_requests_emit_each_level_change() {
        let mut state = AlwaysOnTopState::new();
        assert_eq!(
            request(&mut state, false).action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Normal)
        );
        assert_eq!(
            request(&mut state, true).action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Floating)
        );
        assert_eq!(
            request(&mut state, false).action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Normal)
        );
    }

    #[test]
    fn missing_window_is_unsupported_and_clears_cached_level() {
        let mut state = AlwaysOnTopState::new();
        request(&mut state, true);

        let missing = state.request(true, WindowAvailability::Missing);
        assert_eq!(missing.action, AlwaysOnTopAction::None);
        assert_eq!(
            missing.outcome,
            AlwaysOnTopOutcome::Unsupported(WINDOW_UNAVAILABLE_REASON.to_string())
        );
        assert_eq!(state.current_level(), None);

        // When the window returns, the same desired state must be applied.
        let applied = request(&mut state, true);
        assert_eq!(
            applied.action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Floating)
        );
        assert_eq!(applied.outcome, AlwaysOnTopOutcome::Applied(true));
    }

    #[test]
    fn unsupported_window_preserves_reason_and_does_not_claim_level() {
        let mut state = AlwaysOnTopState::new();
        request(&mut state, true);
        let decision = state.request(
            false,
            WindowAvailability::Unsupported("window is fullscreen-only".to_string()),
        );
        assert_eq!(decision.action, AlwaysOnTopAction::None);
        assert_eq!(
            decision.outcome,
            AlwaysOnTopOutcome::Unsupported("window is fullscreen-only".to_string())
        );
        assert_eq!(state.current_level(), None);
    }

    #[test]
    fn repeated_unsupported_requests_stay_unsupported() {
        let mut state = AlwaysOnTopState::new();
        for desired in [true, false, true] {
            let decision = state.request(desired, WindowAvailability::Missing);
            assert_eq!(decision.action, AlwaysOnTopAction::None);
            assert!(matches!(
                decision.outcome,
                AlwaysOnTopOutcome::Unsupported(_)
            ));
        }
    }

    #[test]
    fn failed_apply_allows_retry() {
        let mut state = AlwaysOnTopState::new();
        assert_eq!(
            request(&mut state, true).action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Floating)
        );
        state.mark_apply_failed();
        assert_eq!(state.current_level(), None);

        let retry = request(&mut state, true);
        assert_eq!(
            retry.action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Floating)
        );
        assert_eq!(retry.outcome, AlwaysOnTopOutcome::Applied(true));
    }

    #[test]
    fn replaced_window_forgets_cached_level() {
        let mut state = AlwaysOnTopState::new();
        request(&mut state, true);
        state.window_replaced();
        assert_eq!(state.current_level(), None);
        let decision = request(&mut state, true);
        assert_eq!(
            decision.action,
            AlwaysOnTopAction::SetLevel(WindowLevel::Floating)
        );
        assert_eq!(decision.outcome, AlwaysOnTopOutcome::Applied(true));
    }
}
