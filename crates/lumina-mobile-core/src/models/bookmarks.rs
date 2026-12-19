//! Media bookmark contract.
//!
//! Bookmark records are shared across the P3 "Playback profiles / smart chapter
//! skip / bookmarks" group. Persistence is owned by the shared data layer or
//! platform shell; this module only defines the canonical record and helpers.

use super::{
    ModelValidationError, progress_percent, require_non_empty, require_position_within_duration,
};

/// One saved bookmark inside a media item.
///
/// `label` may be empty (unlabeled bookmark). `duration_ms == 0` means the
/// duration is unknown and disables the position/duration range check.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Bookmark {
    /// Stable bookmark identifier.
    pub id: String,
    /// Library/media identifier.
    pub media_id: String,
    /// Local path or network URI.
    pub uri: String,
    /// Bookmarked position in milliseconds.
    pub position_ms: u64,
    /// Media duration in milliseconds (`0` = unknown).
    pub duration_ms: u64,
    /// Optional user label; empty = unlabeled.
    pub label: String,
    /// Creation time in Unix epoch milliseconds (`0` = unknown).
    pub created_unix_ms: u64,
}

impl Bookmark {
    /// Validate identifiers and position/duration consistency.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("id", &self.id)?;
        require_non_empty("media_id", &self.media_id)?;
        require_non_empty("uri", &self.uri)?;
        require_position_within_duration("position_ms", self.position_ms, self.duration_ms)?;
        Ok(())
    }

    /// Bookmark position as a percentage of duration (`None` when duration is
    /// unknown).
    pub fn progress_percent(&self) -> Option<f64> {
        progress_percent(self.position_ms, self.duration_ms)
    }

    /// True when the bookmark has a non-empty user label.
    pub fn is_labeled(&self) -> bool {
        !self.label.trim().is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bookmark_defaults_validation_and_helpers() {
        let default = Bookmark::default();
        assert_eq!(default.position_ms, 0);
        assert!(!default.is_labeled());
        assert_eq!(default.progress_percent(), None);
        assert!(default.validate().is_err());

        let bookmark = Bookmark {
            id: "bookmark-1".to_string(),
            media_id: "media-1".to_string(),
            uri: "file:///sandbox/movie.mp4".to_string(),
            position_ms: 60_000,
            duration_ms: 240_000,
            label: " ".to_string(),
            created_unix_ms: 1_700_000_000_000,
        };
        assert!(bookmark.validate().is_ok());
        assert!(!bookmark.is_labeled());
        assert_eq!(bookmark.progress_percent(), Some(25.0));

        let labeled = Bookmark {
            label: "Favorite scene".to_string(),
            ..bookmark.clone()
        };
        assert!(labeled.is_labeled());

        let mut invalid = bookmark.clone();
        invalid.position_ms = 240_001;
        assert_eq!(invalid.validate().unwrap_err().field, "position_ms");
        invalid.position_ms = 0;
        invalid.id.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "id");
        invalid.id = "bookmark-1".to_string();
        invalid.media_id.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "media_id");
        invalid.media_id = "media-1".to_string();
        invalid.uri = " ".to_string();
        assert_eq!(invalid.validate().unwrap_err().field, "uri");

        let unknown_duration = Bookmark {
            duration_ms: 0,
            position_ms: 999_999,
            ..bookmark
        };
        assert!(unknown_duration.validate().is_ok());
        assert_eq!(unknown_duration.progress_percent(), None);
    }
}
