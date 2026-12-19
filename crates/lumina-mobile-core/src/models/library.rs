//! Media library entry, scan and resume contracts.
//!
//! These models describe the shared data layer shells persist (library entries
//! with resume position, scan requests/progress and standalone resume points).
//! They do not perform scanning or filesystem I/O; platform shells own
//! MediaStore/SAF, document picker or sandbox library access and fill these
//! values.

use std::fmt;
use std::str::FromStr;

use super::{
    ModelValidationError, progress_percent, require_non_empty, require_position_within_duration,
};

/// Kind of media represented by a library entry.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LibraryMediaKind {
    /// Feature film or generic video.
    Movie,
    /// Episode of a series.
    Episode,
    /// Music or other audio-only media.
    Audio,
    /// Unclassified/unknown media (default for legacy payloads).
    #[default]
    Other,
}

impl LibraryMediaKind {
    /// All kinds in canonical wire order.
    pub const ALL: [Self; 4] = [Self::Movie, Self::Episode, Self::Audio, Self::Other];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Movie => "movie",
            Self::Episode => "episode",
            Self::Audio => "audio",
            Self::Other => "other",
        }
    }
}

impl fmt::Display for LibraryMediaKind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for LibraryMediaKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "movie" | "film" | "video" => Ok(Self::Movie),
            "episode" | "series" | "tv" => Ok(Self::Episode),
            "audio" | "music" | "song" => Ok(Self::Audio),
            "other" | "unknown" | "" => Ok(Self::Other),
            other => Err(format!("unknown library media kind '{other}'")),
        }
    }
}

/// One imported library entry with its persisted resume position.
///
/// `duration_ms == 0` means the duration is unknown; in that case
/// `position_ms` is not range-checked against the duration. A zero position
/// means "not started / no resume position".
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryEntry {
    /// Stable library identifier assigned by the shared persistence layer.
    pub id: String,
    /// Display title.
    pub title: String,
    /// Local path, sandbox URI or network URI.
    pub uri: String,
    /// Media classification.
    pub kind: LibraryMediaKind,
    /// Total duration in milliseconds (`0` = unknown).
    pub duration_ms: u64,
    /// Last saved resume position in milliseconds.
    pub position_ms: u64,
    /// Last playback time in Unix epoch milliseconds (`0` = never played).
    pub last_played_unix_ms: u64,
    /// Import/scan time in Unix epoch milliseconds (`0` = unknown).
    pub added_unix_ms: u64,
    /// Whether the user marked this entry as a favorite.
    pub favorite: bool,
}

impl LibraryEntry {
    /// Validate required identifiers and position/duration consistency.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("id", &self.id)?;
        require_non_empty("title", &self.title)?;
        require_non_empty("uri", &self.uri)?;
        require_position_within_duration("position_ms", self.position_ms, self.duration_ms)?;
        Ok(())
    }

    /// Resume progress percentage (`None` when duration is unknown).
    pub fn progress_percent(&self) -> Option<f64> {
        progress_percent(self.position_ms, self.duration_ms)
    }

    /// True when a non-zero resume position exists and the media is not
    /// treated as finished. Unknown duration (`0`) is considered resumable when
    /// `position_ms > 0`.
    pub fn is_resumable(&self) -> bool {
        self.position_ms > 0 && (self.duration_ms == 0 || self.position_ms < self.duration_ms)
    }

    /// Build the persisted resume point view for this entry.
    ///
    /// Returns `None` when both the resume position and last-played timestamp
    /// are zero (the entry was imported but never played).
    pub fn resume_point(&self) -> Option<LibraryResumePoint> {
        if self.position_ms == 0 && self.last_played_unix_ms == 0 {
            return None;
        }
        Some(LibraryResumePoint {
            media_id: self.id.clone(),
            position_ms: self.position_ms,
            duration_ms: self.duration_ms,
            updated_unix_ms: self.last_played_unix_ms,
            completed: self.duration_ms > 0 && self.position_ms >= self.duration_ms,
        })
    }
}

/// Standalone persisted resume point for a library media item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryResumePoint {
    /// Library media identifier.
    pub media_id: String,
    /// Saved position in milliseconds.
    pub position_ms: u64,
    /// Total duration in milliseconds (`0` = unknown).
    pub duration_ms: u64,
    /// Last update time in Unix epoch milliseconds.
    pub updated_unix_ms: u64,
    /// True when playback reached the end and the item is marked finished.
    pub completed: bool,
}

impl LibraryResumePoint {
    /// Validate the media identifier and position/duration consistency.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("media_id", &self.media_id)?;
        require_position_within_duration("position_ms", self.position_ms, self.duration_ms)?;
        Ok(())
    }

    /// Resume progress percentage (`None` when duration is unknown).
    pub fn progress_percent(&self) -> Option<f64> {
        progress_percent(self.position_ms, self.duration_ms)
    }

    /// True when the item is unfinished and can be resumed.
    pub fn is_in_progress(&self) -> bool {
        !self.completed
            && self.position_ms > 0
            && (self.duration_ms == 0 || self.position_ms < self.duration_ms)
    }
}

/// Status of a library scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LibraryScanStatus {
    /// No scan requested/running.
    #[default]
    Idle,
    /// Scan is running.
    Running,
    /// Scan was paused and can resume from saved progress.
    Paused,
    /// Scan finished successfully.
    Completed,
    /// Scan stopped with an error; `failed_files`/`message` explain it.
    Failed,
    /// Scan was cancelled by the user.
    Cancelled,
}

impl LibraryScanStatus {
    /// All states in canonical order.
    pub const ALL: [Self; 6] = [
        Self::Idle,
        Self::Running,
        Self::Paused,
        Self::Completed,
        Self::Failed,
        Self::Cancelled,
    ];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    /// True for terminal scan states (`Completed`, `Failed`, `Cancelled`).
    pub const fn is_terminal(self) -> bool {
        matches!(self, Self::Completed | Self::Failed | Self::Cancelled)
    }
}

impl fmt::Display for LibraryScanStatus {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for LibraryScanStatus {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "idle" => Ok(Self::Idle),
            "running" | "scanning" => Ok(Self::Running),
            "paused" => Ok(Self::Paused),
            "completed" | "done" => Ok(Self::Completed),
            "failed" | "error" => Ok(Self::Failed),
            "cancelled" | "canceled" => Ok(Self::Cancelled),
            other => Err(format!("unknown library scan status '{other}'")),
        }
    }
}

/// Shell-provided request for a library scan.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryScanRequest {
    /// Root directories/URIs to scan; must contain at least one non-empty
    /// entry. Platform shells supply sandbox paths explicitly (no XDG
    /// assumptions).
    pub roots: Vec<String>,
    /// Include hidden files/directories.
    pub include_hidden: bool,
    /// Refresh metadata for entries that already exist.
    pub refresh_metadata: bool,
    /// Generate/refresh thumbnails during or after the scan.
    pub generate_thumbnails: bool,
}

impl LibraryScanRequest {
    /// Validate that at least one non-empty root was provided.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        if self.roots.is_empty() {
            return Err(ModelValidationError::new(
                "roots",
                "must contain at least one scan root",
            ));
        }
        for root in &self.roots {
            require_non_empty("roots", root)?;
        }
        Ok(())
    }
}

/// Progress/result snapshot for a library scan (also usable for resumable
/// scans persisted across process death).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibraryScanProgress {
    /// Current scan status.
    pub status: LibraryScanStatus,
    /// Total known candidate files (`0` = not yet counted/unknown).
    pub total_files: u64,
    /// Files scanned so far.
    pub scanned_files: u64,
    /// New/updated entries written to the library.
    pub imported_entries: u64,
    /// Files skipped (unsupported, ignored or hidden).
    pub skipped_files: u64,
    /// Files that failed to import.
    pub failed_files: u64,
    /// Optional human-readable diagnostic message (English developer hint;
    /// shells localize user-facing errors).
    pub message: Option<String>,
}

impl LibraryScanProgress {
    /// Validate counter consistency.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        if self.total_files > 0 && self.scanned_files > self.total_files {
            return Err(ModelValidationError::new(
                "scanned_files",
                "must not exceed total_files when total_files is known (non-zero)",
            ));
        }
        Ok(())
    }

    /// Scan progress percentage (`None` when total files are not yet known).
    pub fn progress_percent(&self) -> Option<f64> {
        progress_percent(self.scanned_files, self.total_files)
    }

    /// True for terminal states.
    pub const fn is_terminal(&self) -> bool {
        self.status.is_terminal()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_entry() -> LibraryEntry {
        LibraryEntry {
            id: "media-1".to_string(),
            title: "Sample".to_string(),
            uri: "file:///sandbox/sample.mp4".to_string(),
            kind: LibraryMediaKind::Movie,
            duration_ms: 120_000,
            position_ms: 30_000,
            last_played_unix_ms: 1_700_000_000_000,
            added_unix_ms: 1_699_000_000_000,
            favorite: true,
        }
    }

    #[test]
    fn library_media_kind_roundtrips_and_defaults_to_other() {
        assert_eq!(LibraryMediaKind::default(), LibraryMediaKind::Other);
        for kind in LibraryMediaKind::ALL {
            assert_eq!(kind.as_str().parse::<LibraryMediaKind>().unwrap(), kind);
            assert_eq!(kind.to_string(), kind.as_str());
        }
        assert_eq!(
            "MOVIE".parse::<LibraryMediaKind>().unwrap(),
            LibraryMediaKind::Movie
        );
        assert_eq!(
            "video".parse::<LibraryMediaKind>().unwrap(),
            LibraryMediaKind::Movie
        );
        assert!("podcast".parse::<LibraryMediaKind>().is_err());
    }

    #[test]
    fn library_entry_validation_resume_helpers_and_defaults() {
        let entry = sample_entry();
        assert!(entry.validate().is_ok());
        assert!(entry.is_resumable());
        assert_eq!(entry.progress_percent(), Some(25.0));
        let resume = entry.resume_point().unwrap();
        assert_eq!(resume.media_id, "media-1");
        assert_eq!(resume.position_ms, 30_000);
        assert!(!resume.completed);
        assert!(resume.is_in_progress());
        assert!(resume.validate().is_ok());

        let default = LibraryEntry::default();
        assert_eq!(default.kind, LibraryMediaKind::Other);
        assert_eq!(default.duration_ms, 0);
        assert!(!default.is_resumable());
        assert!(default.resume_point().is_none());
        assert!(default.validate().is_err());

        let mut unknown_duration = sample_entry();
        unknown_duration.duration_ms = 0;
        unknown_duration.position_ms = 999_999;
        assert!(unknown_duration.validate().is_ok());
        assert!(unknown_duration.is_resumable());
        assert_eq!(unknown_duration.progress_percent(), None);

        let mut invalid = sample_entry();
        invalid.position_ms = 300_000;
        assert_eq!(invalid.validate().unwrap_err().field, "position_ms");
        invalid.position_ms = 30_000;
        invalid.id = " ".to_string();
        assert_eq!(invalid.validate().unwrap_err().field, "id");
        invalid.id = "media-1".to_string();
        invalid.title.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "title");
        invalid.title = "Sample".to_string();
        invalid.uri.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "uri");
    }

    #[test]
    fn library_resume_point_marks_completed_and_handles_unknown_duration() {
        let finished = LibraryResumePoint {
            media_id: "media-1".to_string(),
            position_ms: 120_000,
            duration_ms: 120_000,
            updated_unix_ms: 1,
            completed: true,
        };
        assert!(finished.validate().is_ok());
        assert!(!finished.is_in_progress());
        assert_eq!(finished.progress_percent(), Some(100.0));

        let unknown = LibraryResumePoint {
            media_id: "media-2".to_string(),
            position_ms: 500,
            duration_ms: 0,
            updated_unix_ms: 0,
            completed: false,
        };
        assert!(unknown.validate().is_ok());
        assert!(unknown.is_in_progress());
        assert_eq!(unknown.progress_percent(), None);

        let mut invalid = finished.clone();
        invalid.media_id.clear();
        assert!(invalid.validate().is_err());
    }

    #[test]
    fn library_scan_status_roundtrips_and_terminals() {
        assert_eq!(LibraryScanStatus::default(), LibraryScanStatus::Idle);
        for status in LibraryScanStatus::ALL {
            assert_eq!(
                status.as_str().parse::<LibraryScanStatus>().unwrap(),
                status
            );
            assert_eq!(status.to_string(), status.as_str());
            assert_eq!(
                status.is_terminal(),
                matches!(
                    status,
                    LibraryScanStatus::Completed
                        | LibraryScanStatus::Failed
                        | LibraryScanStatus::Cancelled
                )
            );
        }
        assert!(!"paused".parse::<LibraryScanStatus>().unwrap().is_terminal());
        assert!("canceled".parse::<LibraryScanStatus>().unwrap() == LibraryScanStatus::Cancelled);
        assert!("mystery".parse::<LibraryScanStatus>().is_err());
    }

    #[test]
    fn library_scan_request_and_progress_validate() {
        let default_request = LibraryScanRequest::default();
        assert!(!default_request.include_hidden);
        assert!(!default_request.refresh_metadata);
        assert!(!default_request.generate_thumbnails);
        assert!(default_request.validate().is_err());

        let request = LibraryScanRequest {
            roots: vec!["/sandbox/media".to_string()],
            include_hidden: true,
            refresh_metadata: true,
            generate_thumbnails: true,
        };
        assert!(request.validate().is_ok());
        let blank = LibraryScanRequest {
            roots: vec![" ".to_string()],
            ..LibraryScanRequest::default()
        };
        assert_eq!(blank.validate().unwrap_err().field, "roots");

        let progress = LibraryScanProgress {
            status: LibraryScanStatus::Running,
            total_files: 100,
            scanned_files: 25,
            imported_entries: 20,
            skipped_files: 3,
            failed_files: 2,
            message: None,
        };
        assert!(progress.validate().is_ok());
        assert_eq!(progress.progress_percent(), Some(25.0));
        assert!(!progress.is_terminal());
        assert_eq!(
            LibraryScanProgress::default().status,
            LibraryScanStatus::Idle
        );
        assert_eq!(LibraryScanProgress::default().progress_percent(), None);

        let invalid = LibraryScanProgress {
            total_files: 10,
            scanned_files: 11,
            ..LibraryScanProgress::default()
        };
        assert_eq!(invalid.validate().unwrap_err().field, "scanned_files");
        let unknown_total = LibraryScanProgress {
            total_files: 0,
            scanned_files: 500,
            ..LibraryScanProgress::default()
        };
        assert!(unknown_total.validate().is_ok());
        assert!(
            LibraryScanProgress {
                status: LibraryScanStatus::Completed,
                ..LibraryScanProgress::default()
            }
            .is_terminal()
        );
    }
}
