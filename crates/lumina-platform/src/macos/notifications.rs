//! Pure macOS notification payload, environment setup and delegate decisions.
//!
//! This module is self-contained (Rust `std` only, no platform FFI) so it can
//! be unit-tested on Linux/Windows. The macOS-only adapter in
//! `super::notifications_native` feeds the payload to
//! `NSUserNotificationCenter` / `NSUserNotification` (available through the
//! already-declared `objc2-foundation` dependency without adding a new crate).
//!
//! Setup is deliberately lazy and never prompts at startup:
//!
//! 1. When a track notification is requested, the adapter calls
//!    [`NotificationState::decide_setup`] with the feature flag, the main
//!    bundle identifier (from `NSBundle.mainBundle.bundleIdentifier`) and
//!    whether the caller is on the main thread.
//! 2. [`NotificationSetupAction::InstallDelegate`] asks the adapter to install
//!    its `NSUserNotificationCenterDelegate` object (so banners are presented
//!    even while Lumina is frontmost and notification clicks raise the window)
//!    and retain it for the process lifetime. [`NotificationSetupAction::Ready`]
//!    means the delegate was already installed; `Disabled` carries a clean
//!    reason that the adapter logs at debug level and skips.
//! 3. [`NotificationState::decide`] suppresses duplicate consecutive payloads
//!    and reports whether a previous delivered notification should be replaced.
//! 4. Delegate callbacks are mapped through
//!    [`NotificationDelegateState`]/[`NotificationActivation`] into pure
//!    [`NotificationDelegateAction`] decisions (`RaiseWindow` on a real click,
//!    `None` otherwise).
//!
//! Trace notifications are best-effort: missing bundle identity, feature
//! disablement, shutdown or non-main-thread setup never panic or block
//! playback.

/// Application name passed to the notification presenter.
pub const APP_NAME: &str = "Lumina Player";
/// Desktop entry / icon identifier used for notifications.
pub const APP_ICON: &str = "lumina-player";
/// Preferred notification timeout (milliseconds), matching the Linux and
/// Windows notifiers for payload parity.
pub const NOTIFICATION_TIMEOUT_MS: i32 = 3000;
/// Stable `NSUserNotification.identifier` used for track-change notifications
/// so repeated track changes replace the previous notification in Notification
/// Center instead of stacking indefinitely.
pub const TRACK_NOTIFICATION_IDENTIFIER: &str = "io.github.ethanffu.luminaplayer.track";
/// `NSUserNotification` has no arbitrary image-path field (only an action
/// button/sound), so cached cover artwork is preserved in the payload but not
/// rendered by this adapter.
pub const ARTWORK_PATH_SUPPORTED: bool = false;

/// Formatted track-change notification payload (pure data, unit-testable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackNotification {
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub icon: String,
    pub timeout_ms: i32,
    /// Optional local path to cached cover artwork. Retained for contract
    /// parity with the Linux notifier; `NSUserNotification` does not render an
    /// arbitrary image path (see [`ARTWORK_PATH_SUPPORTED`]).
    pub image_path: Option<String>,
}

/// Build the notification payload for a track change using the English
/// "Now playing" fallback.
pub fn format_track_notification(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
) -> TrackNotification {
    format_track_notification_with_fallback(title, artist, album, "Now playing", None)
}

/// Build the notification payload with a localized fallback body and an
/// optional local artwork path retained for payload parity.
pub fn format_track_notification_with_fallback(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    now_playing_fallback: &str,
    image_path: Option<&str>,
) -> TrackNotification {
    let title = title.trim();
    let summary = if title.is_empty() {
        APP_NAME.to_string()
    } else {
        title.to_string()
    };
    let mut parts: Vec<&str> = Vec::new();
    if let Some(artist) = artist.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(artist);
    }
    if let Some(album) = album.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(album);
    }
    let fallback = now_playing_fallback.trim();
    let body = if parts.is_empty() {
        if fallback.is_empty() {
            "Now playing".to_string()
        } else {
            fallback.to_string()
        }
    } else {
        parts.join(" · ")
    };
    TrackNotification {
        app_name: APP_NAME.to_string(),
        summary,
        body,
        icon: APP_ICON.to_string(),
        timeout_ms: NOTIFICATION_TIMEOUT_MS,
        image_path: image_path
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
    }
}

/// Deterministic identity of a notification payload, used for duplicate
/// suppression. Includes the artwork path so a late-arriving cover image can
/// update the same track's notification.
pub fn notification_key(notification: &TrackNotification) -> String {
    format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}",
        notification.summary,
        notification.body,
        notification.image_path.as_deref().unwrap_or("")
    )
}

/// Why macOS notifications are currently disabled by the pure state machine.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationUnavailableReason {
    /// The `desktop_notifications` feature/config gate is off.
    FeatureDisabled,
    /// The process is not running from an app bundle with a bundle identifier.
    NotInAppBundle,
    /// AppKit notification objects must be configured from the main thread.
    RequiresMainThread,
    /// [`NotificationState::shutdown`] was called.
    ShutDown,
    /// Setup was never decided before a notification was requested.
    NotConfigured,
}

impl NotificationUnavailableReason {
    /// Stable identifier used in debug logs and tests.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::FeatureDisabled => "feature_disabled",
            Self::NotInAppBundle => "not_in_app_bundle",
            Self::RequiresMainThread => "requires_main_thread",
            Self::ShutDown => "shut_down",
            Self::NotConfigured => "not_configured",
        }
    }
}

/// Environment setup decision returned by [`NotificationState::decide_setup`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationSetupAction {
    /// Install and retain the `NSUserNotificationCenterDelegate` and continue.
    InstallDelegate,
    /// Delegate already installed; continue without platform setup.
    Ready,
    /// Notifications are unavailable for the reported reason.
    Disabled(NotificationUnavailableReason),
}

/// Present/duplicate decision returned by [`NotificationState::decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationAction {
    /// Deliver the notification now. `replace_previous` is true when a prior
    /// notification is being tracked and should be removed first.
    Present { replace_previous: bool },
    /// The same payload was already presented; skip duplicate delivery.
    SkipDuplicate,
    /// Notifications are currently unavailable for the reported reason.
    Disabled(NotificationUnavailableReason),
}

/// Pure notification presenter state machine.
#[derive(Debug, Clone, Default)]
pub struct NotificationState {
    environment: Option<NotificationUnavailableReason>,
    delegate_installed: bool,
    last_presented_key: Option<String>,
    presented_count: u64,
    shut_down: bool,
}

impl NotificationState {
    pub const fn new() -> Self {
        Self {
            environment: None,
            delegate_installed: false,
            last_presented_key: None,
            presented_count: 0,
            shut_down: false,
        }
    }

    /// Current unavailability reason, or `None` when available/not configured
    /// (unconfigured is represented by [`Self::is_configured`]).
    pub const fn unavailability(&self) -> Option<NotificationUnavailableReason> {
        self.environment
    }

    /// True once `decide_setup` ran (available or unavailable).
    pub const fn is_configured(&self) -> bool {
        self.environment.is_some() || self.delegate_installed
    }

    /// True after a delegate was requested or installed.
    pub const fn is_delegate_installed(&self) -> bool {
        self.delegate_installed
    }

    /// Key of the most recently presented notification payload.
    pub fn last_presented_key(&self) -> Option<&str> {
        self.last_presented_key.as_deref()
    }

    /// Number of unique notification payloads presented.
    pub const fn presented_count(&self) -> u64 {
        self.presented_count
    }

    pub const fn is_shut_down(&self) -> bool {
        self.shut_down
    }

    /// Decide whether the native adapter should install its delegate and
    /// whether notifications are available right now.
    ///
    /// Checks feature enablement first, then bundle identity, then main-thread
    /// availability. Unavailability is re-evaluated on each call so a transient
    /// condition (for example an off-main-thread call) does not permanently
    /// wedge the presenter.
    pub fn decide_setup(
        &mut self,
        feature_enabled: bool,
        bundle_identifier: Option<&str>,
        main_thread: bool,
    ) -> NotificationSetupAction {
        if self.shut_down {
            self.environment = Some(NotificationUnavailableReason::ShutDown);
            return NotificationSetupAction::Disabled(NotificationUnavailableReason::ShutDown);
        }
        if !feature_enabled {
            self.environment = Some(NotificationUnavailableReason::FeatureDisabled);
            return NotificationSetupAction::Disabled(
                NotificationUnavailableReason::FeatureDisabled,
            );
        }
        let has_bundle = bundle_identifier
            .map(str::trim)
            .is_some_and(|value| !value.is_empty());
        if !has_bundle {
            self.environment = Some(NotificationUnavailableReason::NotInAppBundle);
            return NotificationSetupAction::Disabled(
                NotificationUnavailableReason::NotInAppBundle,
            );
        }
        if !main_thread {
            self.environment = Some(NotificationUnavailableReason::RequiresMainThread);
            return NotificationSetupAction::Disabled(
                NotificationUnavailableReason::RequiresMainThread,
            );
        }
        self.environment = None;
        if self.delegate_installed {
            NotificationSetupAction::Ready
        } else {
            self.delegate_installed = true;
            NotificationSetupAction::InstallDelegate
        }
    }

    /// Decide how to handle a track notification after setup.
    ///
    /// Consecutive identical payloads are suppressed; any change from the last
    /// presented payload reports `replace_previous = true` and records the new
    /// key as presented.
    pub fn decide(&mut self, notification: &TrackNotification) -> NotificationAction {
        if self.shut_down {
            return NotificationAction::Disabled(NotificationUnavailableReason::ShutDown);
        }
        if let Some(reason) = self.environment {
            return NotificationAction::Disabled(reason);
        }
        if !self.delegate_installed {
            return NotificationAction::Disabled(NotificationUnavailableReason::NotConfigured);
        }
        let key = notification_key(notification);
        if self.last_presented_key.as_deref() == Some(key.as_str()) {
            return NotificationAction::SkipDuplicate;
        }
        let replace_previous = self.last_presented_key.is_some();
        self.last_presented_key = Some(key);
        self.presented_count = self.presented_count.saturating_add(1);
        NotificationAction::Present { replace_previous }
    }

    /// Terminal shutdown: suppress further notifications while preserving
    /// counters for diagnostics/tests.
    pub fn shutdown(&mut self) {
        self.shut_down = true;
        self.environment = Some(NotificationUnavailableReason::ShutDown);
        self.delegate_installed = false;
    }
}

/// Pure mapping of `NSUserNotificationActivationType` raw values.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationActivation {
    None,
    ContentsClicked,
    ActionButtonClicked,
    Replied,
    AdditionalActionClicked,
    Unknown,
}

impl NotificationActivation {
    /// Map the raw `NSUserNotificationActivationType` integer value.
    pub const fn from_raw(raw: isize) -> Self {
        match raw {
            0 => Self::None,
            1 => Self::ContentsClicked,
            2 => Self::ActionButtonClicked,
            3 => Self::Replied,
            4 => Self::AdditionalActionClicked,
            _ => Self::Unknown,
        }
    }
}

/// Platform-neutral action produced by the notification delegate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationDelegateAction {
    None,
    RaiseWindow,
}

/// Pure `NSUserNotificationCenterDelegate` state machine.
#[derive(Debug, Clone, Default)]
pub struct NotificationDelegateState {
    delivered_count: u64,
    activation_count: u64,
    last_activated_identifier: Option<String>,
}

impl NotificationDelegateState {
    pub const fn new() -> Self {
        Self {
            delivered_count: 0,
            activation_count: 0,
            last_activated_identifier: None,
        }
    }

    /// `shouldPresentNotification:` decision.
    ///
    /// Track-change notifications are always presented, including when Lumina
    /// is the frontmost app; the user enabled desktop notifications explicitly.
    pub const fn should_present_notification(&self, _app_active: bool) -> bool {
        true
    }

    /// Record a `didDeliverNotification:` callback.
    pub fn on_did_deliver(&mut self, _identifier: Option<&str>) {
        self.delivered_count = self.delivered_count.saturating_add(1);
    }

    /// Map `didActivateNotification:` into a delegate action.
    ///
    /// Any real click (`ContentsClicked`, `ActionButtonClicked`, `Replied`,
    /// `AdditionalActionClicked`) raises the Lumina window; `None`/unknown
    /// activations are ignored.
    pub fn on_did_activate(
        &mut self,
        identifier: Option<&str>,
        activation: NotificationActivation,
    ) -> NotificationDelegateAction {
        if matches!(
            activation,
            NotificationActivation::None | NotificationActivation::Unknown
        ) {
            return NotificationDelegateAction::None;
        }
        self.activation_count = self.activation_count.saturating_add(1);
        self.last_activated_identifier = identifier.map(str::to_string);
        NotificationDelegateAction::RaiseWindow
    }

    pub const fn delivered_count(&self) -> u64 {
        self.delivered_count
    }

    pub const fn activation_count(&self) -> u64 {
        self.activation_count
    }

    pub fn last_activated_identifier(&self) -> Option<&str> {
        self.last_activated_identifier.as_deref()
    }
}

/// Pure support check given the process bundle identifier.
pub fn support_for_bundle_identifier(
    bundle_identifier: Option<&str>,
) -> Result<(), NotificationUnavailableReason> {
    let has_bundle = bundle_identifier
        .map(str::trim)
        .is_some_and(|value| !value.is_empty());
    if has_bundle {
        Ok(())
    } else {
        Err(NotificationUnavailableReason::NotInAppBundle)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_notification_payload_formats_title_and_metadata() {
        let payload = format_track_notification("  Movie  ", Some("Artist"), Some("Album"));
        assert_eq!(payload.app_name, "Lumina Player");
        assert_eq!(payload.summary, "Movie");
        assert_eq!(payload.body, "Artist · Album");
        assert_eq!(payload.icon, "lumina-player");
        assert_eq!(payload.timeout_ms, 3000);

        let only_artist = format_track_notification("Song", Some("Artist"), Some("  "));
        assert_eq!(only_artist.body, "Artist");

        let fallback = format_track_notification("   ", None, None);
        assert_eq!(fallback.summary, "Lumina Player");
        assert_eq!(fallback.body, "Now playing");
        assert_eq!(fallback.image_path, None);
    }

    #[test]
    fn localized_fallback_and_artwork_hint_are_preserved() {
        let payload = format_track_notification_with_fallback(
            "Song",
            None,
            None,
            "正在播放",
            Some("/tmp/cover.png"),
        );
        assert_eq!(payload.body, "正在播放");
        assert_eq!(payload.image_path.as_deref(), Some("/tmp/cover.png"));

        let without_art =
            format_track_notification_with_fallback("Song", Some("Artist"), None, "正在播放", None);
        assert_ne!(notification_key(&payload), notification_key(&without_art));

        let trimmed =
            format_track_notification_with_fallback("Song", None, None, "Now playing", Some("  "));
        assert_eq!(trimmed.image_path, None);
    }

    #[test]
    fn setup_requires_feature_bundle_and_main_thread() {
        let mut state = NotificationState::new();
        assert_eq!(
            state.decide_setup(false, Some("io.github.ethanffu.luminaplayer"), true),
            NotificationSetupAction::Disabled(NotificationUnavailableReason::FeatureDisabled)
        );
        assert_eq!(
            state.unavailability(),
            Some(NotificationUnavailableReason::FeatureDisabled)
        );

        assert_eq!(
            state.decide_setup(true, None, true),
            NotificationSetupAction::Disabled(NotificationUnavailableReason::NotInAppBundle)
        );
        assert_eq!(
            state.decide_setup(true, Some("  "), true),
            NotificationSetupAction::Disabled(NotificationUnavailableReason::NotInAppBundle)
        );
        assert_eq!(
            state.decide_setup(true, Some("io.github.ethanffu.luminaplayer"), false),
            NotificationSetupAction::Disabled(NotificationUnavailableReason::RequiresMainThread)
        );
        // A later main-thread call recovers from the transient unavailability.
        assert_eq!(
            state.decide_setup(true, Some("io.github.ethanffu.luminaplayer"), true),
            NotificationSetupAction::InstallDelegate
        );
        assert!(state.is_delegate_installed());
        assert_eq!(
            state.decide_setup(true, Some("io.github.ethanffu.luminaplayer"), true),
            NotificationSetupAction::Ready
        );
        assert!(state.unavailability().is_none());
    }

    #[test]
    fn decide_presents_unique_payloads_and_suppresses_duplicates() {
        let mut state = NotificationState::new();
        let payload = format_track_notification("Song", Some("Artist"), None);
        assert_eq!(
            state.decide(&payload),
            NotificationAction::Disabled(NotificationUnavailableReason::NotConfigured)
        );
        assert_eq!(
            state.decide_setup(true, Some("io.github.ethanffu.luminaplayer"), true),
            NotificationSetupAction::InstallDelegate
        );
        assert_eq!(
            state.decide(&payload),
            NotificationAction::Present {
                replace_previous: false
            }
        );
        assert_eq!(state.decide(&payload), NotificationAction::SkipDuplicate);
        assert_eq!(state.presented_count(), 1);

        let next = format_track_notification("Next Song", Some("Artist"), None);
        assert_eq!(
            state.decide(&next),
            NotificationAction::Present {
                replace_previous: true
            }
        );
        assert_eq!(state.presented_count(), 2);
        assert_eq!(
            state.last_presented_key(),
            Some(notification_key(&next).as_str())
        );
    }

    #[test]
    fn deferred_setup_blocks_decide_until_available() {
        let payload = format_track_notification("Song", None, None);
        let mut state = NotificationState::new();
        assert_eq!(
            state.decide_setup(true, None, true),
            NotificationSetupAction::Disabled(NotificationUnavailableReason::NotInAppBundle)
        );
        assert_eq!(
            state.decide(&payload),
            NotificationAction::Disabled(NotificationUnavailableReason::NotInAppBundle)
        );
    }

    #[test]
    fn shutdown_is_terminal_and_blocks_setup_and_present() {
        let mut state = NotificationState::new();
        assert_eq!(
            state.decide_setup(true, Some("io.github.ethanffu.luminaplayer"), true),
            NotificationSetupAction::InstallDelegate
        );
        state.shutdown();
        assert!(state.is_shut_down());
        assert!(!state.is_delegate_installed());
        assert_eq!(
            state.decide_setup(true, Some("io.github.ethanffu.luminaplayer"), true),
            NotificationSetupAction::Disabled(NotificationUnavailableReason::ShutDown)
        );
        assert_eq!(
            state.decide(&format_track_notification("Song", None, None)),
            NotificationAction::Disabled(NotificationUnavailableReason::ShutDown)
        );
    }

    #[test]
    fn activation_raw_values_map_to_pure_variants() {
        assert_eq!(
            NotificationActivation::from_raw(0),
            NotificationActivation::None
        );
        assert_eq!(
            NotificationActivation::from_raw(1),
            NotificationActivation::ContentsClicked
        );
        assert_eq!(
            NotificationActivation::from_raw(2),
            NotificationActivation::ActionButtonClicked
        );
        assert_eq!(
            NotificationActivation::from_raw(3),
            NotificationActivation::Replied
        );
        assert_eq!(
            NotificationActivation::from_raw(4),
            NotificationActivation::AdditionalActionClicked
        );
        assert_eq!(
            NotificationActivation::from_raw(99),
            NotificationActivation::Unknown
        );
    }

    #[test]
    fn delegate_presents_always_and_raises_on_real_click() {
        let mut delegate = NotificationDelegateState::new();
        assert!(delegate.should_present_notification(false));
        assert!(delegate.should_present_notification(true));
        delegate.on_did_deliver(Some(TRACK_NOTIFICATION_IDENTIFIER));
        assert_eq!(delegate.delivered_count(), 1);

        assert_eq!(
            delegate.on_did_activate(
                Some(TRACK_NOTIFICATION_IDENTIFIER),
                NotificationActivation::None
            ),
            NotificationDelegateAction::None
        );
        assert_eq!(
            delegate.on_did_activate(
                Some(TRACK_NOTIFICATION_IDENTIFIER),
                NotificationActivation::Unknown
            ),
            NotificationDelegateAction::None
        );
        assert_eq!(delegate.activation_count(), 0);

        assert_eq!(
            delegate.on_did_activate(
                Some(TRACK_NOTIFICATION_IDENTIFIER),
                NotificationActivation::ContentsClicked
            ),
            NotificationDelegateAction::RaiseWindow
        );
        assert_eq!(delegate.activation_count(), 1);
        assert_eq!(
            delegate.last_activated_identifier(),
            Some(TRACK_NOTIFICATION_IDENTIFIER)
        );

        assert_eq!(
            delegate.on_did_activate(
                Some(TRACK_NOTIFICATION_IDENTIFIER),
                NotificationActivation::ActionButtonClicked
            ),
            NotificationDelegateAction::RaiseWindow
        );
        assert_eq!(delegate.activation_count(), 2);
    }

    #[test]
    fn bundle_support_check_matches_setup_requirement() {
        assert_eq!(
            support_for_bundle_identifier(Some("io.github.ethanffu.luminaplayer")),
            Ok(())
        );
        assert_eq!(
            support_for_bundle_identifier(None),
            Err(NotificationUnavailableReason::NotInAppBundle)
        );
        assert_eq!(
            support_for_bundle_identifier(Some(" ")),
            Err(NotificationUnavailableReason::NotInAppBundle)
        );
        assert_eq!(
            NotificationUnavailableReason::FeatureDisabled.as_str(),
            "feature_disabled"
        );
        let path_supported = std::hint::black_box(ARTWORK_PATH_SUPPORTED);
        assert!(!path_supported);
    }
}
