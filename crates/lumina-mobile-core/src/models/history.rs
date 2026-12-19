//! Playback history, playlists, favorites and search contracts.
//!
//! Pure data shared by the mobile shells for the P2 "History / playlists /
//! favorites / search" group. Persistence stays in the shared storage layer /
//! platform shell; these types define the canonical records and validation.

use std::collections::HashSet;

use super::library::LibraryMediaKind;
use super::{
    ModelValidationError, progress_percent, require_non_empty, require_position_within_duration,
};

/// Default search result page size when `SearchQuery::limit == 0`.
pub const DEFAULT_SEARCH_LIMIT: u32 = 50;
/// Maximum accepted search result page size.
pub const MAX_SEARCH_LIMIT: u32 = 500;

/// One persisted playback-history record.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HistoryEntry {
    /// Stable history record identifier.
    pub id: String,
    /// Library/media identifier (`media_id` may repeat across history rows).
    pub media_id: String,
    /// Display title at play time.
    pub title: String,
    /// Local path or network URI that was played.
    pub uri: String,
    /// Play time in Unix epoch milliseconds.
    pub played_unix_ms: u64,
    /// Position reached in milliseconds.
    pub position_ms: u64,
    /// Known duration in milliseconds (`0` = unknown).
    pub duration_ms: u64,
    /// True when playback reached the end.
    pub completed: bool,
}

impl HistoryEntry {
    /// Validate required identifiers and position/duration consistency.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("id", &self.id)?;
        require_non_empty("media_id", &self.media_id)?;
        require_non_empty("title", &self.title)?;
        require_non_empty("uri", &self.uri)?;
        require_position_within_duration("position_ms", self.position_ms, self.duration_ms)?;
        Ok(())
    }

    /// Playback progress percentage (`None` when duration is unknown).
    pub fn progress_percent(&self) -> Option<f64> {
        progress_percent(self.position_ms, self.duration_ms)
    }
}

/// One entry inside a saved playlist.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct PlaylistEntry {
    /// Library/media identifier.
    pub media_id: String,
    /// Display title.
    pub title: String,
    /// Local path or network URI.
    pub uri: String,
    /// Known duration in milliseconds (`0` = unknown).
    pub duration_ms: u64,
}

impl PlaylistEntry {
    /// Validate required fields.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("media_id", &self.media_id)?;
        require_non_empty("title", &self.title)?;
        require_non_empty("uri", &self.uri)?;
        Ok(())
    }
}

/// A saved playlist with ordered entries.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Playlist {
    /// Stable playlist identifier.
    pub id: String,
    /// User-visible playlist name.
    pub name: String,
    /// Ordered playlist entries; `media_id` values must be unique.
    pub entries: Vec<PlaylistEntry>,
    /// Creation time in Unix epoch milliseconds (`0` = unknown).
    pub created_unix_ms: u64,
    /// Last update time in Unix epoch milliseconds (`0` = unknown).
    pub updated_unix_ms: u64,
}

impl Playlist {
    /// Validate metadata, each entry, unique media ids and timestamps.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("id", &self.id)?;
        require_non_empty("name", &self.name)?;
        if self.created_unix_ms > 0
            && self.updated_unix_ms > 0
            && self.updated_unix_ms < self.created_unix_ms
        {
            return Err(ModelValidationError::new(
                "updated_unix_ms",
                "must not be earlier than created_unix_ms when both are known",
            ));
        }
        let mut seen = HashSet::new();
        for entry in &self.entries {
            entry.validate()?;
            if !seen.insert(entry.media_id.as_str()) {
                return Err(ModelValidationError::new(
                    "entries.media_id",
                    "must be unique within a playlist",
                ));
            }
        }
        Ok(())
    }

    /// Number of entries in the playlist.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when the playlist has no entries.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// One favorited media item.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FavoriteEntry {
    /// Library/media identifier.
    pub media_id: String,
    /// Display title.
    pub title: String,
    /// Local path or network URI.
    pub uri: String,
    /// Time favorited in Unix epoch milliseconds (`0` = unknown).
    pub added_unix_ms: u64,
}

impl FavoriteEntry {
    /// Validate required fields.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("media_id", &self.media_id)?;
        require_non_empty("title", &self.title)?;
        require_non_empty("uri", &self.uri)?;
        Ok(())
    }
}

/// Search query shared by library/history/playlist search UIs.
///
/// `limit == 0` means "use [`DEFAULT_SEARCH_LIMIT`]"; `limit` above
/// [`MAX_SEARCH_LIMIT`] is rejected by [`Self::validate`], while
/// [`Self::effective_limit`] clamps defensively for UI callers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchQuery {
    /// Raw search text (trimmed/lowercased by [`Self::normalized_text`]). Empty
    /// text requests a filtered listing rather than a text match.
    pub text: String,
    /// Optional media-kind filter.
    pub kind: Option<LibraryMediaKind>,
    /// Restrict results to favorites.
    pub favorites_only: bool,
    /// Requested page size (`0` = default 50).
    pub limit: u32,
    /// Requested offset into the ordered result set.
    pub offset: u32,
}

impl Default for SearchQuery {
    fn default() -> Self {
        Self {
            text: String::new(),
            kind: None,
            favorites_only: false,
            limit: DEFAULT_SEARCH_LIMIT,
            offset: 0,
        }
    }
}

impl SearchQuery {
    /// Validate the page size bound.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        if self.limit > MAX_SEARCH_LIMIT {
            return Err(ModelValidationError::new(
                "limit",
                format!("must not exceed {MAX_SEARCH_LIMIT}"),
            ));
        }
        Ok(())
    }

    /// Effective page size after treating `0` as default and clamping to the
    /// maximum.
    pub fn effective_limit(&self) -> u32 {
        if self.limit == 0 {
            DEFAULT_SEARCH_LIMIT
        } else {
            self.limit.min(MAX_SEARCH_LIMIT)
        }
    }

    /// Trimmed, lowercased search text used for case-insensitive matching.
    pub fn normalized_text(&self) -> String {
        self.text.trim().to_lowercase()
    }

    /// True when the query has no text term (a filtered listing).
    pub fn is_browse_query(&self) -> bool {
        self.text.trim().is_empty()
    }
}

/// One search hit.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchHit {
    /// Library/media identifier.
    pub media_id: String,
    /// Display title.
    pub title: String,
    /// Local path or network URI.
    pub uri: String,
    /// Media classification.
    pub kind: LibraryMediaKind,
    /// Optional higher-is-better backend ranking score (`0` = unranked).
    pub score: u32,
}

impl SearchHit {
    /// Validate required fields.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("media_id", &self.media_id)?;
        require_non_empty("title", &self.title)?;
        require_non_empty("uri", &self.uri)?;
        Ok(())
    }
}

/// A page of search hits plus the total match count across all pages.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SearchResultSet {
    /// Hits in backend ranking order for this page.
    pub hits: Vec<SearchHit>,
    /// Total matches available across all pages.
    pub total_matches: u32,
}

impl SearchResultSet {
    /// Validate each hit and the total count.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        for hit in &self.hits {
            hit.validate()?;
        }
        if u32::try_from(self.hits.len()).is_ok_and(|len| self.total_matches < len) {
            return Err(ModelValidationError::new(
                "total_matches",
                "must be greater than or equal to the number of hits in this page",
            ));
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_history() -> HistoryEntry {
        HistoryEntry {
            id: "hist-1".to_string(),
            media_id: "media-1".to_string(),
            title: "Sample".to_string(),
            uri: "https://example.invalid/sample.m3u8".to_string(),
            played_unix_ms: 1_700_000_000_000,
            position_ms: 50_000,
            duration_ms: 200_000,
            completed: false,
        }
    }

    #[test]
    fn history_entry_validates_and_reports_progress() {
        let entry = sample_history();
        assert!(entry.validate().is_ok());
        assert_eq!(entry.progress_percent(), Some(25.0));
        assert_eq!(HistoryEntry::default().progress_percent(), None);
        assert!(HistoryEntry::default().validate().is_err());

        let mut invalid = entry;
        invalid.position_ms = 200_001;
        assert_eq!(invalid.validate().unwrap_err().field, "position_ms");
        invalid.position_ms = 1;
        invalid.completed = true;
        invalid.id.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "id");
        invalid.id = "hist-1".to_string();
        invalid.media_id.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "media_id");
        invalid.media_id = "media-1".to_string();
        invalid.title.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "title");
        invalid.title = "Sample".to_string();
        invalid.uri.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "uri");
    }

    #[test]
    fn playlist_entry_and_playlist_validate_uniqueness_and_timestamps() {
        let entry = PlaylistEntry {
            media_id: "media-1".to_string(),
            title: "One".to_string(),
            uri: "/sandbox/one.mp4".to_string(),
            duration_ms: 1_000,
        };
        assert!(entry.validate().is_ok());
        assert!(PlaylistEntry::default().validate().is_err());

        let playlist = Playlist {
            id: "playlist-1".to_string(),
            name: "Favorites".to_string(),
            entries: vec![entry.clone()],
            created_unix_ms: 100,
            updated_unix_ms: 200,
        };
        assert!(playlist.validate().is_ok());
        assert_eq!(playlist.len(), 1);
        assert!(!playlist.is_empty());
        assert!(Playlist::default().is_empty());
        assert!(Playlist::default().validate().is_err());

        let duplicate = Playlist {
            entries: vec![entry.clone(), entry],
            ..playlist.clone()
        };
        assert_eq!(duplicate.validate().unwrap_err().field, "entries.media_id");
        let reversed = Playlist {
            created_unix_ms: 200,
            updated_unix_ms: 100,
            ..playlist
        };
        assert_eq!(reversed.validate().unwrap_err().field, "updated_unix_ms");
    }

    #[test]
    fn favorite_entry_validates_required_fields() {
        let favorite = FavoriteEntry {
            media_id: "media-1".to_string(),
            title: "One".to_string(),
            uri: "/sandbox/one.mp4".to_string(),
            added_unix_ms: 1_700_000_000_000,
        };
        assert!(favorite.validate().is_ok());
        assert!(FavoriteEntry::default().validate().is_err());
        let mut invalid = favorite;
        invalid.title = " ".to_string();
        assert_eq!(invalid.validate().unwrap_err().field, "title");
    }

    #[test]
    fn search_query_defaults_limits_and_normalization() {
        let default = SearchQuery::default();
        assert!(default.text.is_empty());
        assert_eq!(default.kind, None);
        assert!(!default.favorites_only);
        assert_eq!(default.limit, DEFAULT_SEARCH_LIMIT);
        assert_eq!(default.offset, 0);
        assert!(default.validate().is_ok());
        assert!(default.is_browse_query());
        assert_eq!(default.effective_limit(), DEFAULT_SEARCH_LIMIT);

        let query = SearchQuery {
            text: "  My Film  ".to_string(),
            kind: Some(LibraryMediaKind::Movie),
            favorites_only: true,
            limit: 0,
            offset: 10,
        };
        assert!(query.validate().is_ok());
        assert_eq!(query.effective_limit(), DEFAULT_SEARCH_LIMIT);
        assert_eq!(query.normalized_text(), "my film");
        assert!(!query.is_browse_query());

        let oversized = SearchQuery {
            limit: MAX_SEARCH_LIMIT + 1,
            ..SearchQuery::default()
        };
        assert_eq!(oversized.validate().unwrap_err().field, "limit");
        assert_eq!(oversized.effective_limit(), MAX_SEARCH_LIMIT);
        let maximum = SearchQuery {
            limit: MAX_SEARCH_LIMIT,
            ..SearchQuery::default()
        };
        assert!(maximum.validate().is_ok());
    }

    #[test]
    fn search_hit_and_result_set_validate() {
        let hit = SearchHit {
            media_id: "media-1".to_string(),
            title: "One".to_string(),
            uri: "/sandbox/one.mp4".to_string(),
            kind: LibraryMediaKind::Episode,
            score: 42,
        };
        assert!(hit.validate().is_ok());
        assert!(SearchHit::default().validate().is_err());

        let result = SearchResultSet {
            hits: vec![hit.clone()],
            total_matches: 10,
        };
        assert!(result.validate().is_ok());
        assert!(SearchResultSet::default().validate().is_ok());

        let too_small = SearchResultSet {
            hits: vec![hit],
            total_matches: 0,
        };
        assert_eq!(too_small.validate().unwrap_err().field, "total_matches");

        let bad_hit = SearchResultSet {
            hits: vec![SearchHit::default()],
            total_matches: 1,
        };
        assert_eq!(bad_hit.validate().unwrap_err().field, "media_id");
    }
}
