//! Watch statistics, sleep timer and continue-watching contracts.

use std::fmt;
use std::str::FromStr;

use super::{
    ModelValidationError, progress_percent, require_non_empty, require_position_within_duration,
};

/// Per-media watch statistics.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WatchStats {
    /// Library/media identifier.
    pub media_id: String,
    /// Total watched time in milliseconds.
    pub watch_time_ms: u64,
    /// Number of playback sessions/plays started.
    pub play_count: u32,
    /// Number of sessions that reached completion.
    pub completed_count: u32,
    /// Most recent watch time in Unix epoch milliseconds (`0` = never).
    pub last_watched_unix_ms: u64,
}

impl WatchStats {
    /// Validate the media id and completion count bound.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("media_id", &self.media_id)?;
        if self.completed_count > self.play_count {
            return Err(ModelValidationError::new(
                "completed_count",
                "must not exceed play_count",
            ));
        }
        Ok(())
    }
}

/// Aggregate watch statistics across the library/history.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WatchStatsSummary {
    /// Total watched time across all media in milliseconds.
    pub total_watch_time_ms: u64,
    /// Total number of playback sessions/plays started.
    pub total_play_count: u32,
    /// Number of distinct media items marked completed.
    pub completed_media_count: u32,
    /// Number of distinct media items watched at least once.
    pub distinct_media_count: u32,
    /// Most recent watch time in Unix epoch milliseconds (`0` = never).
    pub last_watched_unix_ms: u64,
}

impl WatchStatsSummary {
    /// Validate the aggregate completion/distinct count relationship.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        if self.completed_media_count > self.distinct_media_count {
            return Err(ModelValidationError::new(
                "completed_media_count",
                "must not exceed distinct_media_count",
            ));
        }
        Ok(())
    }
}

/// Sleep timer mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SleepTimerMode {
    /// Timer disabled.
    #[default]
    Off,
    /// Countdown for `SleepTimer::duration_ms`.
    Duration,
    /// Stop/pause when the current track reaches its end.
    EndOfTrack,
    /// Stop/pause when the current chapter ends.
    EndOfChapter,
}

impl SleepTimerMode {
    /// All modes in canonical wire order.
    pub const ALL: [Self; 4] = [
        Self::Off,
        Self::Duration,
        Self::EndOfTrack,
        Self::EndOfChapter,
    ];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Duration => "duration",
            Self::EndOfTrack => "end_of_track",
            Self::EndOfChapter => "end_of_chapter",
        }
    }
}

impl fmt::Display for SleepTimerMode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SleepTimerMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "off" | "none" | "disabled" => Ok(Self::Off),
            "duration" | "timer" => Ok(Self::Duration),
            "end_of_track" | "end-of-track" | "track" | "end_of_media" => Ok(Self::EndOfTrack),
            "end_of_chapter" | "end-of-chapter" | "chapter" => Ok(Self::EndOfChapter),
            other => Err(format!("unknown sleep timer mode '{other}'")),
        }
    }
}

/// Sleep timer configuration/state shared by mobile shells.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SleepTimer {
    /// Active timer mode (`Off` by default).
    pub mode: SleepTimerMode,
    /// Total countdown duration in milliseconds for `Duration` mode (`0` for
    /// non-duration modes).
    pub duration_ms: u64,
    /// Remaining countdown milliseconds for `Duration` mode (`0` for
    /// non-duration modes or once expired).
    pub remaining_ms: u64,
    /// Optional fade-out duration in milliseconds before pausing/stopping.
    pub fade_out_ms: u64,
    /// Whether expiry pauses playback rather than stopping it.
    pub pause_on_expiry: bool,
}

impl SleepTimer {
    /// Validate mode-specific duration invariants.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        match self.mode {
            SleepTimerMode::Duration => {
                if self.duration_ms == 0 {
                    return Err(ModelValidationError::new(
                        "duration_ms",
                        "must be greater than zero in duration mode",
                    ));
                }
                if self.remaining_ms > self.duration_ms {
                    return Err(ModelValidationError::new(
                        "remaining_ms",
                        "must not exceed duration_ms in duration mode",
                    ));
                }
                if self.fade_out_ms > self.duration_ms {
                    return Err(ModelValidationError::new(
                        "fade_out_ms",
                        "must not exceed duration_ms in duration mode",
                    ));
                }
            }
            SleepTimerMode::Off | SleepTimerMode::EndOfTrack | SleepTimerMode::EndOfChapter => {
                if self.duration_ms != 0 || self.remaining_ms != 0 {
                    return Err(ModelValidationError::new(
                        "duration_ms",
                        "duration_ms and remaining_ms must be zero outside duration mode",
                    ));
                }
            }
        }
        Ok(())
    }

    /// True when the timer is disabled.
    pub const fn is_off(&self) -> bool {
        matches!(self.mode, SleepTimerMode::Off)
    }

    /// True when any non-`Off` timer mode is selected.
    pub const fn is_active(&self) -> bool {
        !self.is_off()
    }

    /// Start a countdown timer with a fade-out duration (pauses on expiry).
    pub const fn for_duration(duration_ms: u64, fade_out_ms: u64, pause_on_expiry: bool) -> Self {
        Self {
            mode: SleepTimerMode::Duration,
            duration_ms,
            remaining_ms: duration_ms,
            fade_out_ms,
            pause_on_expiry,
        }
    }

    /// Stop/pause at the end of the current track with the given fade-out.
    pub const fn until_end_of_track(fade_out_ms: u64, pause_on_expiry: bool) -> Self {
        Self {
            mode: SleepTimerMode::EndOfTrack,
            duration_ms: 0,
            remaining_ms: 0,
            fade_out_ms,
            pause_on_expiry,
        }
    }

    /// Stop/pause at the end of the current chapter with the given fade-out.
    pub const fn until_end_of_chapter(fade_out_ms: u64, pause_on_expiry: bool) -> Self {
        Self {
            mode: SleepTimerMode::EndOfChapter,
            duration_ms: 0,
            remaining_ms: 0,
            fade_out_ms,
            pause_on_expiry,
        }
    }
}

/// One continue-watching entry used by the mobile P3 resume shelf.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ContinueWatchingEntry {
    /// Library/media identifier.
    pub media_id: String,
    /// Display title.
    pub title: String,
    /// Local path or network URI.
    pub uri: String,
    /// Last saved position in milliseconds.
    pub position_ms: u64,
    /// Total duration in milliseconds (`0` = unknown).
    pub duration_ms: u64,
    /// Last update time in Unix epoch milliseconds.
    pub updated_unix_ms: u64,
    /// True when the item is marked finished and should leave the shelf.
    pub completed: bool,
}

impl ContinueWatchingEntry {
    /// Validate required fields and position/duration consistency.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("media_id", &self.media_id)?;
        require_non_empty("title", &self.title)?;
        require_non_empty("uri", &self.uri)?;
        require_position_within_duration("position_ms", self.position_ms, self.duration_ms)?;
        Ok(())
    }

    /// Progress percentage (`None` when duration is unknown).
    pub fn progress_percent(&self) -> Option<f64> {
        progress_percent(self.position_ms, self.duration_ms)
    }

    /// True when the item is unfinished and should appear in continue-watching.
    pub fn is_resumable(&self) -> bool {
        !self.completed
            && self.position_ms > 0
            && (self.duration_ms == 0 || self.position_ms < self.duration_ms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn watch_stats_and_summary_validate_counts() {
        let stats = WatchStats {
            media_id: "media-1".to_string(),
            watch_time_ms: 120_000,
            play_count: 3,
            completed_count: 1,
            last_watched_unix_ms: 1_700_000_000_000,
        };
        assert!(stats.validate().is_ok());
        assert!(WatchStats::default().validate().is_err());

        let invalid = WatchStats {
            completed_count: 4,
            ..stats.clone()
        };
        assert_eq!(invalid.validate().unwrap_err().field, "completed_count");
        let mut missing_id = stats;
        missing_id.media_id.clear();
        assert_eq!(missing_id.validate().unwrap_err().field, "media_id");

        let summary = WatchStatsSummary {
            total_watch_time_ms: 500_000,
            total_play_count: 10,
            completed_media_count: 2,
            distinct_media_count: 4,
            last_watched_unix_ms: 1,
        };
        assert!(summary.validate().is_ok());
        assert!(WatchStatsSummary::default().validate().is_ok());
        let invalid_summary = WatchStatsSummary {
            completed_media_count: 5,
            ..summary
        };
        assert_eq!(
            invalid_summary.validate().unwrap_err().field,
            "completed_media_count"
        );
    }

    #[test]
    fn sleep_timer_mode_roundtrips_and_validation_modes() {
        assert_eq!(SleepTimerMode::default(), SleepTimerMode::Off);
        for mode in SleepTimerMode::ALL {
            assert_eq!(mode.as_str().parse::<SleepTimerMode>().unwrap(), mode);
            assert_eq!(mode.to_string(), mode.as_str());
        }
        assert_eq!(
            "end-of-chapter".parse::<SleepTimerMode>().unwrap(),
            SleepTimerMode::EndOfChapter
        );
        assert!("forever".parse::<SleepTimerMode>().is_err());

        let default = SleepTimer::default();
        assert!(default.is_off());
        assert!(!default.is_active());
        assert!(default.validate().is_ok());

        let duration = SleepTimer::for_duration(30 * 60_000, 5_000, true);
        assert!(duration.is_active());
        assert_eq!(duration.remaining_ms, 30 * 60_000);
        assert!(duration.validate().is_ok());

        let expired = SleepTimer {
            remaining_ms: 0,
            ..duration.clone()
        };
        assert!(expired.validate().is_ok());

        let mut bad_duration = duration.clone();
        bad_duration.duration_ms = 0;
        assert_eq!(bad_duration.validate().unwrap_err().field, "duration_ms");
        bad_duration.duration_ms = 10_000;
        bad_duration.remaining_ms = 10_001;
        assert_eq!(bad_duration.validate().unwrap_err().field, "remaining_ms");
        bad_duration.remaining_ms = 0;
        bad_duration.fade_out_ms = 10_001;
        assert_eq!(bad_duration.validate().unwrap_err().field, "fade_out_ms");

        let end_of_track = SleepTimer::until_end_of_track(2_000, true);
        assert!(end_of_track.validate().is_ok());
        let end_of_chapter = SleepTimer::until_end_of_chapter(2_000, false);
        assert!(end_of_chapter.validate().is_ok());

        let invalid_non_duration = SleepTimer {
            mode: SleepTimerMode::EndOfTrack,
            duration_ms: 100,
            ..SleepTimer::default()
        };
        assert_eq!(
            invalid_non_duration.validate().unwrap_err().field,
            "duration_ms"
        );
        let invalid_remaining = SleepTimer {
            mode: SleepTimerMode::Off,
            remaining_ms: 1,
            ..SleepTimer::default()
        };
        assert_eq!(
            invalid_remaining.validate().unwrap_err().field,
            "duration_ms"
        );
    }

    #[test]
    fn continue_watching_entry_validates_and_resumes() {
        let entry = ContinueWatchingEntry {
            media_id: "media-1".to_string(),
            title: "Sample".to_string(),
            uri: "/sandbox/sample.mp4".to_string(),
            position_ms: 30_000,
            duration_ms: 120_000,
            updated_unix_ms: 1_700_000_000_000,
            completed: false,
        };
        assert!(entry.validate().is_ok());
        assert!(entry.is_resumable());
        assert_eq!(entry.progress_percent(), Some(25.0));

        let default = ContinueWatchingEntry::default();
        assert!(!default.is_resumable());
        assert!(default.validate().is_err());

        let completed = ContinueWatchingEntry {
            completed: true,
            position_ms: 120_000,
            ..entry.clone()
        };
        assert!(completed.validate().is_ok());
        assert!(!completed.is_resumable());

        let mut invalid = entry;
        invalid.position_ms = 120_001;
        assert_eq!(invalid.validate().unwrap_err().field, "position_ms");
        invalid.position_ms = 0;
        invalid.completed = true;
        invalid.media_id.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "media_id");
        invalid.media_id = "media-1".to_string();
        invalid.title.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "title");
        invalid.title = "Sample".to_string();
        invalid.uri.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "uri");
    }
}
