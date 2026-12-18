//! Pure Now Playing metadata/state and remote-command mapping for macOS.
//!
//! This module is intentionally self-contained (Rust `std` only, no `crate::`
//! imports and no platform FFI) so it can be unit-tested on Linux with a
//! standalone harness. Compass's macOS adapter maps `PlayerSnapshot`,
//! `Playlist`, tags and `art_url` into [`NowPlayingState`], feeds it into a
//! [`NowPlayingPublisher`], and publishes the returned [`NowPlayingAction`] to
//! `MPNowPlayingInfoCenter.default().nowPlayingInfo`. Remote commands from
//! `MPRemoteCommandCenter` are converted with [`map_remote_command`] into
//! [`AppCommandIntent`] values, which the adapter forwards as
//! `PlatformCommand` values on the existing command channel.
//!
//! Adapter notes:
//! * Track identity should come from `snapshot_track_identity(snapshot)` so
//!   CUE track ranges and ordinary tracks keep distinct identities.
//! * `Publish` updates now-playing metadata and the reported playback
//!   position/rate. `Clear` sets `nowPlayingInfo` to `None`/empty and the
//!   playback state to stopped. `None` leaves both untouched.
//! * Periodic refreshes keep elapsed time/rate fresh; `now_ms` is a monotonic
//!   millisecond clock supplied by the caller (for example derived from
//!   `Instant`), never wall-clock time.
//! * `SetPositionForTrackMicros` must be resolved against the current
//!   snapshot with `track_position_relative_secs`; `SetPositionMicros` is the
//!   legacy untracked fallback when no track identity is available.

/// Periodic refresh interval in milliseconds.
pub const PERIODIC_REFRESH_MS: u64 = 1_000;

/// Same-track position jump threshold in milliseconds used for seek detection.
pub const SEEK_JUMP_THRESHOLD_MS: u64 = 2_000;

/// Playback status projection mirrored from `lumina_core::PlaybackStatus`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Idle,
    Loading,
    Playing,
    Paused,
    Stopped,
}

impl PlaybackState {
    /// True only while media is actively advancing.
    pub const fn is_playing(self) -> bool {
        matches!(self, Self::Playing)
    }

    /// True while a loaded track is playing or paused.
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Playing | Self::Paused)
    }

    /// True when now-playing metadata should be cleared.
    pub const fn should_clear(self) -> bool {
        matches!(self, Self::Idle | Self::Stopped)
    }
}

/// Normalized now-playing metadata and playback state.
#[derive(Debug, Clone, PartialEq)]
pub struct NowPlayingState {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_ms: u64,
    pub position_ms: u64,
    /// Effective playback rate: `0.0` unless playing, always finite and
    /// positive while playing.
    pub playback_rate: f64,
    pub state: PlaybackState,
    pub track_id: u64,
}

impl NowPlayingState {
    /// Build a normalized state from simple snapshot/tag inputs.
    ///
    /// Text fields are trimmed and empty optional fields become `None`.
    /// Negative or non-finite durations/positions clamp to zero. While
    /// playing, an invalid/non-positive speed falls back to `1.0`; paused,
    /// loading, stopped and idle states report a playback rate of `0.0`.
    #[allow(clippy::too_many_arguments)]
    pub fn normalized(
        state: PlaybackState,
        track_id: u64,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
        duration_secs: f64,
        position_secs: f64,
        speed: f64,
    ) -> Self {
        Self {
            title: normalize_title(title),
            artist: normalize_optional_text(artist),
            album: normalize_optional_text(album),
            duration_ms: secs_to_millis(duration_secs),
            position_ms: secs_to_millis(position_secs),
            playback_rate: normalize_playback_rate(state, speed),
            state,
            track_id,
        }
    }

    /// True when now-playing metadata should be cleared for this state.
    pub const fn should_clear(&self) -> bool {
        self.state.should_clear()
    }

    /// True when identity and displayed track metadata match.
    ///
    /// Position and playback rate are deliberately excluded; those changes
    /// are handled by the publisher's drift/seek/rate checks.
    pub fn same_track(&self, other: &Self) -> bool {
        self.track_id == other.track_id
            && self.title == other.title
            && self.artist == other.artist
            && self.album == other.album
            && self.duration_ms == other.duration_ms
    }
}

/// Convert seconds to non-negative saturating milliseconds.
pub fn secs_to_millis(secs: f64) -> u64 {
    if !secs.is_finite() || secs <= 0.0 {
        return 0;
    }
    let max_secs = u64::MAX as f64 / 1_000.0;
    if secs >= max_secs {
        u64::MAX
    } else {
        (secs * 1_000.0).round() as u64
    }
}

fn normalize_title(title: &str) -> String {
    title.trim().to_string()
}

fn normalize_optional_text(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn normalize_playback_rate(state: PlaybackState, speed: f64) -> f64 {
    if !state.is_playing() {
        return 0.0;
    }
    if speed.is_finite() && speed > 0.0 {
        speed
    } else {
        1.0
    }
}

/// Action produced by [`NowPlayingPublisher::decide`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NowPlayingAction {
    /// Republish now-playing metadata/state and the current position/rate.
    Publish,
    /// Clear now-playing metadata and stop reporting an active track.
    Clear,
    /// No OS update is needed.
    None,
}

/// True when both active states describe a seek jump on the same track.
///
/// Expected position drift uses the previous published position and effective
/// rate over `elapsed_ms`; paused playback does not drift. Track/state
/// transitions and inactive states never report a seek jump.
pub fn is_seek_jump(previous: &NowPlayingState, next: &NowPlayingState, elapsed_ms: u64) -> bool {
    if !previous.state.is_active() || !next.state.is_active() {
        return false;
    }
    if !previous.same_track(next) {
        return false;
    }
    let expected_drift_ms = if previous.state.is_playing() {
        elapsed_ms as f64 * previous.playback_rate
    } else {
        0.0
    };
    let expected_position_ms = previous.position_ms as f64 + expected_drift_ms;
    (next.position_ms as f64 - expected_position_ms).abs() > SEEK_JUMP_THRESHOLD_MS as f64
}

/// Deterministic now-playing publication state machine.
///
/// The caller supplies monotonic `now_ms` timestamps. The publisher republishes
/// on track/metadata change, playback-state change, rate change, same-track
/// seeks, periodic refresh after [`PERIODIC_REFRESH_MS`], or after a clear.
/// Stop/idle transitions emit [`NowPlayingAction::Clear`] exactly once until
/// a publishable state arrives.
#[derive(Debug, Default)]
pub struct NowPlayingPublisher {
    published: Option<NowPlayingState>,
    last_publish_ms: Option<u64>,
    cleared: bool,
}

impl NowPlayingPublisher {
    pub fn new() -> Self {
        Self::default()
    }

    /// Most recently published state, or `None` after a clear or before the
    /// first publish.
    pub fn published_state(&self) -> Option<&NowPlayingState> {
        self.published.as_ref()
    }

    /// True when the central now-playing state is currently cleared.
    pub fn is_cleared(&self) -> bool {
        self.cleared
    }

    /// Decide whether to publish, clear or skip this update.
    pub fn decide(&mut self, next: &NowPlayingState, now_ms: u64) -> NowPlayingAction {
        let elapsed_ms = self.last_publish_ms.map(|last| now_ms.saturating_sub(last));

        if next.should_clear() {
            if self.cleared {
                return NowPlayingAction::None;
            }
            self.cleared = true;
            self.published = None;
            self.last_publish_ms = Some(now_ms);
            return NowPlayingAction::Clear;
        }

        let should_publish = match &self.published {
            None => true,
            Some(previous) => {
                let elapsed = elapsed_ms.unwrap_or(0);
                !previous.same_track(next)
                    || previous.state != next.state
                    || !rates_match(previous.playback_rate, next.playback_rate)
                    || is_seek_jump(previous, next, elapsed)
                    || elapsed_ms.is_some_and(|elapsed| elapsed >= PERIODIC_REFRESH_MS)
            }
        };

        if should_publish {
            self.published = Some(next.clone());
            self.last_publish_ms = Some(now_ms);
            self.cleared = false;
            NowPlayingAction::Publish
        } else {
            NowPlayingAction::None
        }
    }
}

fn rates_match(left: f64, right: f64) -> bool {
    (left - right).abs() <= f64::EPSILON
}

/// Remote-media command received from macOS `MPRemoteCommandCenter`.
#[derive(Debug, Clone, PartialEq)]
pub enum RemoteCommand {
    Play,
    Pause,
    TogglePlayPause,
    Next,
    Previous,
    /// Skip forward/backward by `offset_secs` (negative skips backward).
    SeekRelative {
        offset_secs: f64,
    },
    /// Change playback position to `position_secs` within the current track.
    ChangePlaybackPosition {
        position_secs: f64,
    },
}

/// App-level command intent mirroring the relevant `PlatformCommand` variants
/// without depending on shared crate types.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AppCommandIntent {
    Play,
    Pause,
    TogglePlayPause,
    Next,
    Previous,
    SeekRelativeMicros(i64),
    /// Legacy untracked track-relative seek in microseconds.
    SetPositionMicros(i64),
    /// Track-relative seek in microseconds scoped to `track_id`.
    SetPositionForTrackMicros {
        track_id: u64,
        position_micros: i64,
    },
}

/// Convert relative offset seconds to finite saturating microseconds.
pub fn relative_secs_to_micros(offset_secs: f64) -> Option<i64> {
    if !offset_secs.is_finite() {
        return None;
    }
    let micros = (offset_secs * 1_000_000.0).round();
    if micros >= i64::MAX as f64 {
        Some(i64::MAX)
    } else if micros <= i64::MIN as f64 {
        Some(i64::MIN)
    } else {
        Some(micros as i64)
    }
}

/// Convert absolute position seconds to non-negative saturating microseconds.
pub fn position_secs_to_micros(position_secs: f64) -> Option<i64> {
    if !position_secs.is_finite() {
        return None;
    }
    let clamped = position_secs.max(0.0);
    let micros = (clamped * 1_000_000.0).round();
    if micros >= i64::MAX as f64 {
        Some(i64::MAX)
    } else {
        Some(micros as i64)
    }
}

/// Map a macOS remote command to an app command intent.
///
/// Absolute `ChangePlaybackPosition` commands become track-scoped
/// [`AppCommandIntent::SetPositionForTrackMicros`] when a track identity is
/// available, otherwise the legacy [`AppCommandIntent::SetPositionMicros`].
/// Invalid/non-finite inputs and zero-length relative skips return `None`.
pub fn map_remote_command(
    command: RemoteCommand,
    track_id: Option<u64>,
) -> Option<AppCommandIntent> {
    match command {
        RemoteCommand::Play => Some(AppCommandIntent::Play),
        RemoteCommand::Pause => Some(AppCommandIntent::Pause),
        RemoteCommand::TogglePlayPause => Some(AppCommandIntent::TogglePlayPause),
        RemoteCommand::Next => Some(AppCommandIntent::Next),
        RemoteCommand::Previous => Some(AppCommandIntent::Previous),
        RemoteCommand::SeekRelative { offset_secs } => {
            let micros = relative_secs_to_micros(offset_secs)?;
            (micros != 0).then_some(AppCommandIntent::SeekRelativeMicros(micros))
        }
        RemoteCommand::ChangePlaybackPosition { position_secs } => {
            let position_micros = position_secs_to_micros(position_secs)?;
            Some(match track_id {
                Some(track_id) => AppCommandIntent::SetPositionForTrackMicros {
                    track_id,
                    position_micros,
                },
                None => AppCommandIntent::SetPositionMicros(position_micros),
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(
        status: PlaybackState,
        track_id: u64,
        position_secs: f64,
        speed: f64,
    ) -> NowPlayingState {
        NowPlayingState::normalized(
            status,
            track_id,
            "  Track Title  ",
            Some("  Artist "),
            Some(" Album  "),
            120.0,
            position_secs,
            speed,
        )
    }

    #[test]
    fn normalized_state_trims_fields_and_sanitizes_timing_and_rate() {
        let normalized = NowPlayingState::normalized(
            PlaybackState::Playing,
            42,
            "  Track Title  ",
            Some("  Artist "),
            Some("   "),
            125.5,
            12.25,
            1.5,
        );
        assert_eq!(normalized.title, "Track Title");
        assert_eq!(normalized.artist.as_deref(), Some("Artist"));
        assert_eq!(normalized.album, None);
        assert_eq!(normalized.duration_ms, 125_500);
        assert_eq!(normalized.position_ms, 12_250);
        assert_eq!(normalized.playback_rate, 1.5);
        assert_eq!(normalized.track_id, 42);
        assert_eq!(normalized.state, PlaybackState::Playing);

        let invalid = NowPlayingState::normalized(
            PlaybackState::Playing,
            1,
            "",
            None,
            None,
            f64::NAN,
            -5.0,
            -2.0,
        );
        assert_eq!(invalid.duration_ms, 0);
        assert_eq!(invalid.position_ms, 0);
        assert_eq!(invalid.playback_rate, 1.0);

        let paused = NowPlayingState::normalized(
            PlaybackState::Paused,
            1,
            "Title",
            None,
            None,
            10.0,
            5.0,
            2.0,
        );
        assert_eq!(paused.playback_rate, 0.0);
        assert!(paused.state.is_active());
        assert_eq!(secs_to_millis(f64::INFINITY), 0);
        assert_eq!(secs_to_millis(1.2346), 1_235);
    }

    #[test]
    fn publisher_publishes_initially_and_skips_unchanged_updates() {
        let mut publisher = NowPlayingPublisher::new();
        let snapshot = state(PlaybackState::Playing, 10, 1.0, 1.0);
        assert_eq!(publisher.decide(&snapshot, 100), NowPlayingAction::Publish);
        assert_eq!(publisher.published_state(), Some(&snapshot));
        assert_eq!(publisher.decide(&snapshot, 200), NowPlayingAction::None);
        assert_eq!(publisher.decide(&snapshot, 1_099), NowPlayingAction::None);
    }

    #[test]
    fn publisher_refreshes_periodically() {
        let mut publisher = NowPlayingPublisher::new();
        let mut snapshot = state(PlaybackState::Playing, 10, 1.0, 1.0);
        assert_eq!(publisher.decide(&snapshot, 0), NowPlayingAction::Publish);

        snapshot.position_ms = 2_000;
        assert_eq!(
            publisher.decide(&snapshot, 1_000),
            NowPlayingAction::Publish
        );
        snapshot.position_ms = 2_500;
        assert_eq!(publisher.decide(&snapshot, 1_500), NowPlayingAction::None);
    }

    #[test]
    fn publisher_republishes_on_track_state_rate_and_metadata_changes() {
        let mut publisher = NowPlayingPublisher::new();
        let first = state(PlaybackState::Playing, 1, 1.0, 1.0);
        assert_eq!(publisher.decide(&first, 0), NowPlayingAction::Publish);

        let mut next_track = first.clone();
        next_track.track_id = 2;
        assert_eq!(
            publisher.decide(&next_track, 100),
            NowPlayingAction::Publish
        );

        let mut renamed = next_track.clone();
        renamed.title = "Renamed".into();
        assert_eq!(publisher.decide(&renamed, 200), NowPlayingAction::Publish);

        let mut paused = renamed.clone();
        paused.state = PlaybackState::Paused;
        paused.playback_rate = 0.0;
        assert_eq!(publisher.decide(&paused, 300), NowPlayingAction::Publish);

        let mut resumed = paused.clone();
        resumed.state = PlaybackState::Playing;
        resumed.playback_rate = 2.0;
        assert_eq!(publisher.decide(&resumed, 400), NowPlayingAction::Publish);

        let mut faster = resumed.clone();
        faster.playback_rate = 1.25;
        assert_eq!(publisher.decide(&faster, 500), NowPlayingAction::Publish);
    }

    #[test]
    fn publisher_republishes_on_seek_but_not_expected_drift() {
        let mut publisher = NowPlayingPublisher::new();
        let mut snapshot = state(PlaybackState::Playing, 7, 10.0, 2.0);
        assert_eq!(publisher.decide(&snapshot, 0), NowPlayingAction::Publish);

        // 0.5 s at 2x = 1 s expected drift; 0.5 s offset is within threshold.
        snapshot.position_ms = 11_500;
        assert_eq!(publisher.decide(&snapshot, 500), NowPlayingAction::None);

        // Jump to 30 s on the same track is a seek.
        snapshot.position_ms = 30_000;
        assert_eq!(publisher.decide(&snapshot, 600), NowPlayingAction::Publish);

        // After republishing, normal drift stays quiet (and no periodic yet).
        snapshot.position_ms = 31_000;
        assert_eq!(publisher.decide(&snapshot, 700), NowPlayingAction::None);
    }

    #[test]
    fn seek_detection_handles_paused_seeks_thresholds_and_inactive_states() {
        let playing = state(PlaybackState::Playing, 3, 10.0, 1.0);
        let paused = state(PlaybackState::Paused, 3, 10.0, 1.0);

        let mut exact_threshold = paused.clone();
        exact_threshold.position_ms = 12_000;
        assert!(!is_seek_jump(&paused, &exact_threshold, 5_000));

        let mut past_threshold = paused.clone();
        past_threshold.position_ms = 12_001;
        assert!(is_seek_jump(&paused, &past_threshold, 5_000));

        let mut drift_explained = playing.clone();
        drift_explained.position_ms = 15_000;
        assert!(!is_seek_jump(&playing, &drift_explained, 5_000));

        let mut other_track = playing.clone();
        other_track.track_id = 4;
        other_track.position_ms = 90_000;
        assert!(!is_seek_jump(&playing, &other_track, 0));

        let stopped = state(PlaybackState::Stopped, 3, 0.0, 1.0);
        assert!(!is_seek_jump(&playing, &stopped, 0));
        let loading = state(PlaybackState::Loading, 3, 0.0, 1.0);
        assert!(!is_seek_jump(&playing, &loading, 0));
    }

    #[test]
    fn publisher_clears_once_on_stop_or_idle_and_republishes_after_clear() {
        let mut publisher = NowPlayingPublisher::new();
        let playing = state(PlaybackState::Playing, 5, 10.0, 1.0);
        assert_eq!(publisher.decide(&playing, 0), NowPlayingAction::Publish);

        let stopped = state(PlaybackState::Stopped, 5, 0.0, 1.0);
        assert_eq!(publisher.decide(&stopped, 100), NowPlayingAction::Clear);
        assert!(publisher.is_cleared());
        assert_eq!(publisher.published_state(), None);
        assert_eq!(publisher.decide(&stopped, 200), NowPlayingAction::None);

        let idle = state(PlaybackState::Idle, 0, 0.0, 1.0);
        assert_eq!(publisher.decide(&idle, 300), NowPlayingAction::None);

        let next = state(PlaybackState::Playing, 6, 0.0, 1.0);
        assert_eq!(publisher.decide(&next, 400), NowPlayingAction::Publish);
        assert!(!publisher.is_cleared());
        assert_eq!(publisher.published_state(), Some(&next));
    }

    #[test]
    fn publisher_emits_initial_clear_and_keeps_loading_publishable() {
        let mut publisher = NowPlayingPublisher::new();
        let idle = state(PlaybackState::Idle, 0, 0.0, 1.0);
        assert_eq!(publisher.decide(&idle, 0), NowPlayingAction::Clear);
        assert_eq!(publisher.decide(&idle, 1_000), NowPlayingAction::None);

        let loading = state(PlaybackState::Loading, 9, 0.0, 1.0);
        assert_eq!(publisher.decide(&loading, 1_100), NowPlayingAction::Publish);
        assert!(!publisher.is_cleared());
    }

    #[test]
    fn remote_transport_commands_map_to_intents() {
        assert_eq!(
            map_remote_command(RemoteCommand::Play, None),
            Some(AppCommandIntent::Play)
        );
        assert_eq!(
            map_remote_command(RemoteCommand::Pause, Some(1)),
            Some(AppCommandIntent::Pause)
        );
        assert_eq!(
            map_remote_command(RemoteCommand::TogglePlayPause, None),
            Some(AppCommandIntent::TogglePlayPause)
        );
        assert_eq!(
            map_remote_command(RemoteCommand::Next, None),
            Some(AppCommandIntent::Next)
        );
        assert_eq!(
            map_remote_command(RemoteCommand::Previous, None),
            Some(AppCommandIntent::Previous)
        );
    }

    #[test]
    fn remote_seek_commands_convert_seconds_to_micros_safely() {
        assert_eq!(
            map_remote_command(RemoteCommand::SeekRelative { offset_secs: 15.0 }, Some(9)),
            Some(AppCommandIntent::SeekRelativeMicros(15_000_000))
        );
        assert_eq!(
            map_remote_command(RemoteCommand::SeekRelative { offset_secs: -2.5 }, Some(9)),
            Some(AppCommandIntent::SeekRelativeMicros(-2_500_000))
        );
        assert_eq!(
            map_remote_command(RemoteCommand::SeekRelative { offset_secs: 0.0 }, None),
            None
        );
        assert_eq!(
            map_remote_command(
                RemoteCommand::SeekRelative {
                    offset_secs: f64::NAN
                },
                None
            ),
            None
        );
        assert_eq!(relative_secs_to_micros(f64::INFINITY), None);
        assert_eq!(relative_secs_to_micros(1e20), Some(i64::MAX));
        assert_eq!(relative_secs_to_micros(-1e20), Some(i64::MIN));
    }

    #[test]
    fn remote_position_commands_are_track_scoped_when_identity_is_known() {
        assert_eq!(
            map_remote_command(
                RemoteCommand::ChangePlaybackPosition {
                    position_secs: 12.5
                },
                Some(77)
            ),
            Some(AppCommandIntent::SetPositionForTrackMicros {
                track_id: 77,
                position_micros: 12_500_000,
            })
        );
        assert_eq!(
            map_remote_command(
                RemoteCommand::ChangePlaybackPosition {
                    position_secs: 12.5
                },
                None
            ),
            Some(AppCommandIntent::SetPositionMicros(12_500_000))
        );
        assert_eq!(
            map_remote_command(
                RemoteCommand::ChangePlaybackPosition {
                    position_secs: -3.0
                },
                None
            ),
            Some(AppCommandIntent::SetPositionMicros(0))
        );
        assert_eq!(
            map_remote_command(
                RemoteCommand::ChangePlaybackPosition {
                    position_secs: f64::NAN
                },
                Some(1)
            ),
            None
        );
        assert_eq!(position_secs_to_micros(1e20), Some(i64::MAX));
    }

    #[test]
    fn publisher_republishes_on_track_identity_change_with_identical_text() {
        let mut publisher = NowPlayingPublisher::new();
        let first = state(PlaybackState::Playing, 11, 0.0, 1.0);
        assert_eq!(publisher.decide(&first, 0), NowPlayingAction::Publish);

        // CUE tracks can share the same backing file and title, so identity is
        // the only thing distinguishing them.
        let mut next_cue_track = first.clone();
        next_cue_track.track_id = 12;
        assert_eq!(
            publisher.decide(&next_cue_track, 100),
            NowPlayingAction::Publish
        );
        assert_eq!(
            publisher.published_state().map(|state| state.track_id),
            Some(12)
        );
    }

    #[test]
    fn publisher_treats_large_paused_seek_as_jump_and_quiet_small_drift() {
        let mut publisher = NowPlayingPublisher::new();
        let paused = state(PlaybackState::Paused, 3, 10.0, 1.0);
        assert_eq!(publisher.decide(&paused, 0), NowPlayingAction::Publish);

        let mut small_drift = paused.clone();
        small_drift.position_ms = 10_500;
        assert_eq!(publisher.decide(&small_drift, 500), NowPlayingAction::None);

        let mut large_seek = paused.clone();
        large_seek.position_ms = 13_000;
        assert_eq!(
            publisher.decide(&large_seek, 600),
            NowPlayingAction::Publish
        );

        let mut quiet_after_seek = large_seek.clone();
        quiet_after_seek.position_ms = 13_500;
        assert_eq!(
            publisher.decide(&quiet_after_seek, 700),
            NowPlayingAction::None
        );
    }

    #[test]
    fn playback_state_predicates_and_same_track_ignore_timing() {
        for (state, is_playing, is_active, should_clear) in [
            (PlaybackState::Idle, false, false, true),
            (PlaybackState::Loading, false, false, false),
            (PlaybackState::Playing, true, true, false),
            (PlaybackState::Paused, false, true, false),
            (PlaybackState::Stopped, false, false, true),
        ] {
            assert_eq!(state.is_playing(), is_playing);
            assert_eq!(state.is_active(), is_active);
            assert_eq!(state.should_clear(), should_clear);
        }

        let playing = state(PlaybackState::Playing, 4, 1.0, 1.0);
        let mut moved = playing.clone();
        moved.position_ms = 90_000;
        moved.playback_rate = 2.0;
        moved.state = PlaybackState::Paused;
        assert!(playing.same_track(&moved));

        let mut changed_duration = playing.clone();
        changed_duration.duration_ms += 1;
        assert!(!playing.same_track(&changed_duration));

        let mut changed_album = playing.clone();
        changed_album.album = Some("Other Album".into());
        assert!(!playing.same_track(&changed_album));
    }
}
