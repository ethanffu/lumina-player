//! Pure-data mobile P2/P3 domain models shared by Android, iOS/iPadOS and
//! HarmonyOS shells.
//!
//! These types are platform-agnostic value objects with no I/O, no runtime
//! dependency, no `lumina-core`/GPUI/libmpv coupling and no `serde` dependency.
//! Every model provides [`Default`] (neutral/empty values), canonical
//! snake_case enum identifiers via `as_str`/`FromStr` where applicable, and a
//! `validate()` method returning a structured [`ModelValidationError`].
//!
//! Time values are explicit milliseconds (`*_ms`) or Unix epoch milliseconds
//! (`*_unix_ms`); ratio/percentage values are finite `f64` percentages in the
//! documented ranges. Empty strings and zero durations are allowed only where
//! documented (for example empty labels or unknown durations).
//!
//! Modules:
//!
//! * [`library`] — library entries, scan request/progress and resume points.
//! * [`history`] — playback history, playlists, favorites, search query/hits.
//! * [`subtitles`] — external subtitle discovery and basic styling sets.
//! * [`profiles`] — playback profiles and smart chapter-skip configuration.
//! * [`bookmarks`] — media bookmarks.
//! * [`watch`] — watch statistics, sleep timer and continue-watching entries.
//! * [`danmaku`] — danmaku configuration (all booleans default to `false`;
//!   `DanmakuConfig::default()` keeps danmaku disabled).

pub mod bookmarks;
pub mod danmaku;
pub mod history;
pub mod library;
pub mod profiles;
pub mod subtitles;
pub mod watch;

pub use bookmarks::Bookmark;
pub use danmaku::{
    DanmakuConfig, DanmakuPosition, MAX_DANMAKU_FONT_SCALE_PERCENT, MAX_DANMAKU_ON_SCREEN,
    MAX_DANMAKU_SPEED_PERCENT, MIN_DANMAKU_FONT_SCALE_PERCENT, MIN_DANMAKU_SPEED_PERCENT,
};
pub use history::{
    DEFAULT_SEARCH_LIMIT, FavoriteEntry, HistoryEntry, MAX_SEARCH_LIMIT, Playlist, PlaylistEntry,
    SearchHit, SearchQuery, SearchResultSet,
};
pub use library::{
    LibraryEntry, LibraryMediaKind, LibraryResumePoint, LibraryScanProgress, LibraryScanRequest,
    LibraryScanStatus,
};
pub use profiles::{PlaybackProfile, SmartChapterSkipConfig};
pub use subtitles::{
    BASIC_SUBTITLE_STYLE_PRESETS, ExternalSubtitleCandidate, SubtitleAlignment,
    SubtitleDiscoveryRequest, SubtitleDiscoveryResult, SubtitleFormat, SubtitleStyle,
    SubtitleStylePreset,
};
pub use watch::{ContinueWatchingEntry, SleepTimer, SleepTimerMode, WatchStats, WatchStatsSummary};

use std::fmt;

/// Structured validation failure returned by model `validate()` methods.
///
/// `field` is a stable Rust/wire field name for diagnostics; `message` is an
/// English developer-facing explanation. Shells should surface a translated
/// validation error through their own i18n catalog rather than displaying the
/// raw `message` to end users.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelValidationError {
    /// Offending field name (Rust snake_case canonical wire key).
    pub field: &'static str,
    /// English developer-facing detail.
    pub message: String,
}

impl ModelValidationError {
    /// Construct a validation error for `field`.
    pub fn new(field: &'static str, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

impl fmt::Display for ModelValidationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "invalid {}: {}", self.field, self.message)
    }
}

impl std::error::Error for ModelValidationError {}

pub(crate) fn require_non_empty(
    field: &'static str,
    value: &str,
) -> Result<(), ModelValidationError> {
    if value.trim().is_empty() {
        Err(ModelValidationError::new(field, "must not be empty"))
    } else {
        Ok(())
    }
}

pub(crate) fn require_finite_range(
    field: &'static str,
    value: f64,
    min: f64,
    max: f64,
) -> Result<(), ModelValidationError> {
    if !value.is_finite() || !(min..=max).contains(&value) {
        Err(ModelValidationError::new(
            field,
            format!("must be a finite value between {min} and {max}"),
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn require_rgb_color(
    field: &'static str,
    value: u32,
) -> Result<(), ModelValidationError> {
    if value > 0x00FF_FFFF {
        Err(ModelValidationError::new(
            field,
            "must be a 24-bit RGB value (0x000000..=0xFFFFFF)",
        ))
    } else {
        Ok(())
    }
}

pub(crate) fn require_position_within_duration(
    position_field: &'static str,
    position_ms: u64,
    duration_ms: u64,
) -> Result<(), ModelValidationError> {
    if duration_ms > 0 && position_ms > duration_ms {
        Err(ModelValidationError::new(
            position_field,
            "must not exceed duration_ms when duration_ms is known (non-zero)",
        ))
    } else {
        Ok(())
    }
}

/// Percentage helper used by model progress methods.
pub(crate) fn progress_percent(position_ms: u64, duration_ms: u64) -> Option<f64> {
    if duration_ms == 0 {
        return None;
    }
    Some(((position_ms as f64 / duration_ms as f64) * 100.0).clamp(0.0, 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validation_helpers_cover_empty_range_color_and_duration() {
        assert!(require_non_empty("field", "  ").is_err());
        assert!(require_non_empty("field", "value").is_ok());
        assert!(require_finite_range("ratio", f64::NAN, 0.0, 1.0).is_err());
        assert!(require_finite_range("ratio", 0.5, 0.0, 1.0).is_ok());
        assert!(require_finite_range("ratio", 1.5, 0.0, 1.0).is_err());
        assert!(require_rgb_color("color", 0x00FF_FFFF).is_ok());
        assert!(require_rgb_color("color", 0x0100_0000).is_err());
        assert!(require_position_within_duration("position", 120, 100).is_err());
        assert!(require_position_within_duration("position", 120, 0).is_ok());
        assert_eq!(progress_percent(50, 200), Some(25.0));
        assert_eq!(progress_percent(1, 0), None);
        assert_eq!(progress_percent(500, 200), Some(100.0));
        let error = ModelValidationError::new("name", "must not be empty");
        assert_eq!(error.to_string(), "invalid name: must not be empty");
    }
}
