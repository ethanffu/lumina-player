//! Additive P2 content DTOs and projections for the iOS/iPadOS bridge.
//!
//! Media library (folders/scan/filtered pages/metadata probe/global search),
//! history, saved playlists, favorites and built-in smart playlists are backed
//! by the existing `lumina_core` controller/storage operations. Every type
//! here is an additive snake_case wire projection; fields consumed by the
//! Swift shell use the shared `lumina_mobile_core::models` naming/validation
//! where a mobile model exists (conversion helpers live beside the DTOs).

use lumina_core::{
    CustomSmartPlaylist, GlobalSearchHit, GlobalSearchKind, HistoryEntry as CoreHistoryEntry,
    LibraryDb, LibraryFolder, LibraryItem, LibrarySortBy, MediaKind, PlaylistItem, PlaylistRecord,
    ScannedMediaItem, VideoMetadataProbeCursor, scan_library_folder,
};
use lumina_mobile_core::{
    FavoriteEntry as MobileFavoriteEntry, HistoryEntry as MobileHistoryEntry,
    LibraryEntry as MobileLibraryEntry, LibraryMediaKind, Playlist as MobilePlaylist,
    PlaylistEntry as MobilePlaylistEntry, SearchHit as MobileSearchHit,
};
use serde::{Deserialize, Serialize};

/// Default page size for `query_library` (clamped to [`MAX_LIBRARY_PAGE`]).
pub const DEFAULT_LIBRARY_PAGE: usize = 100;
/// Maximum accepted page size for `query_library`.
pub const MAX_LIBRARY_PAGE: usize = 500;
/// Default history page size.
pub const DEFAULT_HISTORY_LIMIT: usize = 200;
/// Maximum accepted history page size.
pub const MAX_HISTORY_LIMIT: usize = 500;
/// Default limit for the missing-video-metadata probe query.
pub const DEFAULT_PROBE_LIMIT: usize = 20;
/// Maximum accepted limit for the missing-video-metadata probe query.
pub const MAX_PROBE_LIMIT: usize = 100;

fn default_library_limit() -> usize {
    DEFAULT_LIBRARY_PAGE
}

/// Watched-state filter for `query_library`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibraryWatchedFilter {
    #[default]
    All,
    Watched,
    Unwatched,
}

impl LibraryWatchedFilter {
    pub fn as_filter(self) -> Option<bool> {
        match self {
            Self::All => None,
            Self::Watched => Some(true),
            Self::Unwatched => Some(false),
        }
    }
}

/// A monitored library folder with its indexed item count.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryFolderDto {
    pub id: i64,
    pub path: String,
    pub added_at: i64,
    pub last_scanned_at: Option<i64>,
    pub item_count: u32,
}

impl From<LibraryFolder> for LibraryFolderDto {
    fn from(folder: LibraryFolder) -> Self {
        Self {
            id: folder.id,
            path: folder.path,
            added_at: folder.added_at,
            last_scanned_at: folder.last_scanned_at,
            item_count: folder.item_count,
        }
    }
}

/// One indexed library item enriched with watched/tags/favorite/progress
/// state used by the iOS library grid/list and filters.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryItemDto {
    pub id: i64,
    pub folder_id: i64,
    pub uri: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub media_kind: String,
    pub duration_secs: Option<f64>,
    pub video_width: Option<u32>,
    pub video_height: Option<u32>,
    pub file_size: Option<u64>,
    pub modified_at: Option<i64>,
    pub scanned_at: i64,
    pub watched: bool,
    pub tags: Vec<String>,
    pub favorite: bool,
    /// Playback progress fraction in `0.0..=1.0` (`0.0` when unplayed).
    pub progress: f32,
}

impl LibraryItemDto {
    /// Create the wire DTO from an indexed item plus its derived state.
    pub fn from_item(
        item: &LibraryItem,
        watched: bool,
        tags: Vec<String>,
        favorite: bool,
        progress: f32,
    ) -> Self {
        Self {
            id: item.id,
            folder_id: item.folder_id,
            uri: item.uri.clone(),
            title: item.title.clone(),
            artist: item.artist.clone(),
            album: item.album.clone(),
            media_kind: item.media_kind.as_str().to_string(),
            duration_secs: item.duration_secs,
            video_width: item.video_width,
            video_height: item.video_height,
            file_size: item.file_size,
            modified_at: item.modified_at,
            scanned_at: item.scanned_at,
            watched,
            tags,
            favorite,
            progress: if progress.is_finite() {
                progress.clamp(0.0, 1.0)
            } else {
                0.0
            },
        }
    }

    /// Convert to the shared mobile model (validated in tests).
    pub fn to_mobile_entry(&self) -> MobileLibraryEntry {
        let kind = match self.media_kind.as_str() {
            "audio" => LibraryMediaKind::Audio,
            "video" => LibraryMediaKind::Movie,
            _ => LibraryMediaKind::Other,
        };
        let duration_ms = self
            .duration_secs
            .filter(|secs| secs.is_finite() && *secs > 0.0)
            .map(|secs| (secs * 1000.0).round() as u64)
            .unwrap_or(0);
        let position_ms =
            ((self.progress.clamp(0.0, 1.0) as f64) * duration_ms as f64).round() as u64;
        MobileLibraryEntry {
            id: self.id.to_string(),
            title: if self.title.trim().is_empty() {
                self.uri.clone()
            } else {
                self.title.clone()
            },
            uri: self.uri.clone(),
            kind,
            duration_ms,
            position_ms,
            last_played_unix_ms: 0,
            added_unix_ms: self.scanned_at.max(0) as u64,
            favorite: self.favorite,
        }
    }
}

/// One page of filtered, sorted library items plus counts/filter metadata.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryPageDto {
    pub items: Vec<LibraryItemDto>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    /// All known media tags (for the filter picker).
    pub tags: Vec<String>,
    /// True when this page lists items missing video metadata.
    pub missing_metadata: bool,
}

/// Query parameters for `query_library`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LibraryQueryDto {
    #[serde(default)]
    pub kind: Option<MediaKind>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub sort_by: LibrarySortBy,
    #[serde(default)]
    pub watched: LibraryWatchedFilter,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default)]
    pub offset: usize,
    #[serde(default = "default_library_limit")]
    pub limit: usize,
}

impl Default for LibraryQueryDto {
    fn default() -> Self {
        Self {
            kind: None,
            query: String::new(),
            sort_by: LibrarySortBy::default(),
            watched: LibraryWatchedFilter::default(),
            tag: None,
            offset: 0,
            limit: DEFAULT_LIBRARY_PAGE,
        }
    }
}

impl LibraryQueryDto {
    fn effective_limit(&self) -> usize {
        self.limit.clamp(1, MAX_LIBRARY_PAGE)
    }
}

/// One playback-history entry with resume-rule annotations.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEntryDto {
    pub uri: String,
    pub title: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub audio_track: Option<i64>,
    pub subtitle_track: Option<i64>,
    pub secondary_subtitle_track: Option<i64>,
    pub play_count: u32,
    /// Unix timestamp in milliseconds of the last activity.
    pub updated_at: i64,
    /// Progress fraction in `0.0..=1.0`.
    pub progress: f32,
    /// True when [`lumina_core::resume_decision`] would resume this entry.
    pub resumable: bool,
    /// True when playback reached the end of a known duration.
    pub completed: bool,
}

impl HistoryEntryDto {
    pub fn from_entry(entry: &CoreHistoryEntry) -> Self {
        let resumable =
            lumina_core::resume_decision(entry.position_secs, entry.duration_secs).is_some();
        let completed = entry.duration_secs.is_finite()
            && entry.duration_secs > 0.0
            && entry.position_secs >= entry.duration_secs;
        Self {
            uri: entry.uri.clone(),
            title: entry.title.clone(),
            duration_secs: entry.duration_secs,
            position_secs: entry.position_secs,
            audio_track: entry.audio_track,
            subtitle_track: entry.subtitle_track,
            secondary_subtitle_track: entry.secondary_subtitle_track,
            play_count: entry.play_count,
            updated_at: entry.updated_at,
            progress: entry.progress(),
            resumable,
            completed,
        }
    }

    /// Convert to the shared mobile model (validated in tests).
    pub fn to_mobile_entry(&self) -> MobileHistoryEntry {
        let duration_ms = if self.duration_secs.is_finite() && self.duration_secs > 0.0 {
            (self.duration_secs * 1000.0).round() as u64
        } else {
            0
        };
        let raw_position_ms = if self.position_secs.is_finite() && self.position_secs > 0.0 {
            (self.position_secs * 1000.0).round() as u64
        } else {
            0
        };
        let position_ms = if duration_ms > 0 {
            raw_position_ms.min(duration_ms)
        } else {
            raw_position_ms
        };
        assign_mobile_history(self, position_ms, duration_ms)
    }
}

fn assign_mobile_history(
    entry: &HistoryEntryDto,
    position_ms: u64,
    duration_ms: u64,
) -> MobileHistoryEntry {
    MobileHistoryEntry {
        id: entry.uri.clone(),
        media_id: entry.uri.clone(),
        title: if entry.title.trim().is_empty() {
            entry.uri.clone()
        } else {
            entry.title.clone()
        },
        uri: entry.uri.clone(),
        played_unix_ms: entry.updated_at.max(0) as u64,
        position_ms,
        duration_ms,
        completed: entry.completed,
    }
}

/// Saved user playlist summary.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedPlaylistDto {
    pub id: i64,
    pub name: String,
    pub item_count: u32,
    pub updated_at: i64,
}

impl From<PlaylistRecord> for SavedPlaylistDto {
    fn from(record: PlaylistRecord) -> Self {
        Self {
            id: record.id,
            name: record.name,
            item_count: record.item_count,
            updated_at: record.updated_at,
        }
    }
}

/// One saved-playlist entry matching the core `PlaylistItem` wire shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SavedPlaylistItemDto {
    pub source: lumina_core::MediaSource,
    pub title: String,
    pub duration_secs: Option<f64>,
    #[serde(default)]
    pub start_secs: Option<f64>,
    #[serde(default)]
    pub end_secs: Option<f64>,
}

impl From<PlaylistItem> for SavedPlaylistItemDto {
    fn from(item: PlaylistItem) -> Self {
        Self {
            source: item.source,
            title: item.title,
            duration_secs: item.duration_secs,
            start_secs: item.start_secs,
            end_secs: item.end_secs,
        }
    }
}

impl SavedPlaylistItemDto {
    pub fn to_mobile_entry(&self) -> MobilePlaylistEntry {
        MobilePlaylistEntry {
            media_id: self.source.storage_uri(),
            title: if self.title.trim().is_empty() {
                self.source.display_name()
            } else {
                self.title.clone()
            },
            uri: self.source.storage_uri(),
            duration_ms: self
                .duration_secs
                .filter(|secs| secs.is_finite() && *secs > 0.0)
                .map(|secs| (secs * 1000.0).round() as u64)
                .unwrap_or(0),
        }
    }
}

/// Convert a saved playlist + items into the shared mobile `Playlist` model.
pub fn saved_playlist_to_mobile(
    playlist: &SavedPlaylistDto,
    items: &[SavedPlaylistItemDto],
) -> MobilePlaylist {
    MobilePlaylist {
        id: playlist.id.to_string(),
        name: playlist.name.clone(),
        entries: items
            .iter()
            .map(SavedPlaylistItemDto::to_mobile_entry)
            .collect(),
        created_unix_ms: 0,
        updated_unix_ms: playlist.updated_at.max(0) as u64,
    }
}

/// One favorited media item.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FavoriteEntryDto {
    pub uri: String,
    pub title: String,
    pub media_kind: String,
    pub added_at: i64,
}

impl FavoriteEntryDto {
    pub fn from_parts(uri: String, title: String, media_kind: MediaKind, added_at: i64) -> Self {
        Self {
            uri,
            title,
            media_kind: media_kind.as_str().to_string(),
            added_at,
        }
    }

    pub fn to_mobile_entry(&self) -> MobileFavoriteEntry {
        MobileFavoriteEntry {
            media_id: self.uri.clone(),
            title: if self.title.trim().is_empty() {
                self.uri.clone()
            } else {
                self.title.clone()
            },
            uri: self.uri.clone(),
            added_unix_ms: self.added_at.max(0) as u64,
        }
    }
}

/// One merged global-search hit.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct GlobalSearchHitDto {
    pub kind: String,
    pub title: String,
    pub uri: String,
    pub subtitle: String,
    pub source: Option<lumina_core::MediaSource>,
    pub playlist_id: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub playlist_item_count: Option<u32>,
    pub media_kind: Option<MediaKind>,
    pub duration_secs: Option<f64>,
}

impl GlobalSearchHitDto {
    pub fn from_hit(hit: &GlobalSearchHit) -> Self {
        Self {
            kind: hit.kind.as_str().to_string(),
            title: hit.title.clone(),
            uri: hit.uri.clone(),
            subtitle: hit.subtitle.clone(),
            source: hit.source.clone(),
            playlist_id: hit.playlist_id,
            playlist_item_count: None,
            media_kind: hit.media_kind,
            duration_secs: hit.duration_secs,
        }
    }

    /// Convert to the shared mobile `SearchHit` model (validated in tests).
    pub fn to_mobile_hit(&self) -> MobileSearchHit {
        let kind = match self.media_kind {
            Some(MediaKind::Audio) => LibraryMediaKind::Audio,
            Some(MediaKind::Video) => LibraryMediaKind::Movie,
            None => LibraryMediaKind::Other,
        };
        let media_id = if !self.uri.trim().is_empty() {
            self.uri.clone()
        } else if let Some(id) = self.playlist_id {
            format!("playlist:{id}")
        } else {
            self.title.clone()
        };
        MobileSearchHit {
            media_id,
            title: if self.title.trim().is_empty() {
                self.uri.clone()
            } else {
                self.title.clone()
            },
            uri: if self.uri.trim().is_empty() {
                media_id_for_saved_playlist(self.playlist_id, &self.title)
            } else {
                self.uri.clone()
            },
            kind,
            score: 0,
        }
    }
}

fn media_id_for_saved_playlist(playlist_id: Option<i64>, title: &str) -> String {
    playlist_id
        .map(|id| format!("playlist:{id}"))
        .unwrap_or_else(|| title.to_string())
}

/// One category group of global search hits.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GlobalSearchGroupDto {
    pub kind: String,
    pub hits: Vec<GlobalSearchHitDto>,
}

impl GlobalSearchGroupDto {
    pub fn count(&self) -> usize {
        self.hits.len()
    }
}

/// Result of `global_search`, grouped by source category in canonical order
/// (`queue`, `library`, `favorite`, `history`, `saved_playlist`).
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct GlobalSearchResultDto {
    pub query: String,
    pub groups: Vec<GlobalSearchGroupDto>,
    pub total: usize,
}

impl GlobalSearchResultDto {
    pub fn from_hits(query: &str, hits: &[GlobalSearchHit]) -> Self {
        let order = [
            GlobalSearchKind::Queue,
            GlobalSearchKind::Library,
            GlobalSearchKind::Favorite,
            GlobalSearchKind::History,
            GlobalSearchKind::SavedPlaylist,
        ];
        let mut groups = Vec::new();
        for kind in order {
            let kind_str = kind.as_str();
            let matching: Vec<GlobalSearchHitDto> = hits
                .iter()
                .filter(|hit| hit.kind == kind)
                .map(GlobalSearchHitDto::from_hit)
                .collect();
            if !matching.is_empty() {
                groups.push(GlobalSearchGroupDto {
                    kind: kind_str.to_string(),
                    hits: matching,
                });
            }
        }
        let total = groups.iter().map(|group| group.hits.len()).sum();
        Self {
            query: query.to_string(),
            groups,
            total,
        }
    }

    /// Attach structured saved-playlist item counts so the iOS shell can
    /// localize search subtitles (ItemCountOne/ItemCountMany) instead of
    /// showing the core's English N items subtitle.
    pub fn enrich_saved_playlist_counts(&mut self, counts: &std::collections::HashMap<i64, u32>) {
        for group in &mut self.groups {
            if group.kind == GlobalSearchKind::SavedPlaylist.as_str() {
                for hit in &mut group.hits {
                    if let Some(playlist_id) = hit.playlist_id {
                        hit.playlist_item_count = counts.get(&playlist_id).copied();
                    }
                }
            }
        }
    }
}

/// Keyset cursor returned by the iOS shell to continue the bounded
/// missing-video-metadata backfill across batches without raising the page
/// limit. Mirrors `lumina_core::VideoMetadataProbeCursor`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VideoMetadataProbeCursorDto {
    /// `0` when duration is missing/non-positive, `1` otherwise.
    pub duration_priority: u8,
    pub scanned_at: i64,
    pub id: i64,
}

impl From<VideoMetadataProbeCursorDto> for VideoMetadataProbeCursor {
    fn from(cursor: VideoMetadataProbeCursorDto) -> Self {
        Self {
            duration_priority: cursor.duration_priority,
            scanned_at: cursor.scanned_at,
            id: cursor.id,
        }
    }
}

impl From<VideoMetadataProbeCursor> for VideoMetadataProbeCursorDto {
    fn from(cursor: VideoMetadataProbeCursor) -> Self {
        Self {
            duration_priority: cursor.duration_priority,
            scanned_at: cursor.scanned_at,
            id: cursor.id,
        }
    }
}

/// One persisted custom smart playlist rule plus its current match count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomSmartPlaylistViewDto {
    #[serde(flatten)]
    pub playlist: CustomSmartPlaylist,
    pub item_count: usize,
}

impl CustomSmartPlaylistViewDto {
    pub fn from_parts(playlist: CustomSmartPlaylist, item_count: usize) -> Self {
        Self {
            playlist,
            item_count,
        }
    }
}

/// Outcome of a probed-video-metadata update.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MetadataUpdateOutcomeDto {
    Updated,
    Unchanged,
    Stale,
}

impl MetadataUpdateOutcomeDto {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Updated => "updated",
            Self::Unchanged => "unchanged",
            Self::Stale => "stale",
        }
    }
}

impl From<lumina_core::VideoMetadataUpdateOutcome> for MetadataUpdateOutcomeDto {
    fn from(outcome: lumina_core::VideoMetadataUpdateOutcome) -> Self {
        match outcome {
            lumina_core::VideoMetadataUpdateOutcome::Updated => Self::Updated,
            lumina_core::VideoMetadataUpdateOutcome::Unchanged => Self::Unchanged,
            lumina_core::VideoMetadataUpdateOutcome::Stale => Self::Stale,
        }
    }
}

/// Built-in smart playlist kind accepted by the bridge (snake_case ids match
/// `lumina_core::SmartPlaylistKind`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartPlaylistKindDto {
    RecentlyAdded,
    MostPlayed,
    UnwatchedVideos,
    InProgress,
}

impl From<SmartPlaylistKindDto> for lumina_core::SmartPlaylistKind {
    fn from(kind: SmartPlaylistKindDto) -> Self {
        match kind {
            SmartPlaylistKindDto::RecentlyAdded => Self::RecentlyAdded,
            SmartPlaylistKindDto::MostPlayed => Self::MostPlayed,
            SmartPlaylistKindDto::UnwatchedVideos => Self::UnwatchedVideos,
            SmartPlaylistKindDto::InProgress => Self::InProgress,
        }
    }
}

/// Project one filtered page of library items with watched/tags/favorite/
/// progress state resolved once per page.
pub fn project_library_page(
    db: &LibraryDb,
    query: &LibraryQueryDto,
    items: Vec<LibraryItem>,
    total: usize,
    missing_metadata: bool,
) -> LibraryPageDto {
    let watched = db.watched_uris().unwrap_or_default();
    let tags_by_uri = db.all_media_tags().unwrap_or_default();
    let progress_by_uri = db.playback_progress_by_uri().unwrap_or_default();
    let favorites: std::collections::HashSet<String> = db
        .list_favorites("", usize::MAX)
        .map(|entries| entries.into_iter().map(|entry| entry.uri).collect())
        .unwrap_or_default();
    let projected = items
        .into_iter()
        .map(|item| {
            let item_tags = tags_by_uri.get(&item.uri).cloned().unwrap_or_default();
            let item_progress = progress_by_uri.get(&item.uri).copied().unwrap_or(0.0);
            LibraryItemDto::from_item(
                &item,
                watched.contains(&item.uri),
                item_tags,
                favorites.contains(&item.uri),
                item_progress,
            )
        })
        .collect();
    LibraryPageDto {
        items: projected,
        total,
        offset: query.offset,
        limit: query.effective_limit(),
        tags: db.list_tags().unwrap_or_default(),
        missing_metadata,
    }
}

/// Project arbitrary library items (smart playlists / missing metadata) with
/// state resolved from the database.
pub fn project_library_items(db: &LibraryDb, items: Vec<LibraryItem>) -> Vec<LibraryItemDto> {
    let query = LibraryQueryDto {
        limit: items.len().clamp(1, MAX_LIBRARY_PAGE),
        ..LibraryQueryDto::default()
    };
    project_library_page(db, &query, items, 0, false).items
}

/// Project an unpaged smart-playlist/preview result into a `library_page`
/// response so the iOS shell can reuse the same item DTO and filter metadata.
pub fn project_library_items_page(db: &LibraryDb, items: Vec<LibraryItem>) -> LibraryPageDto {
    let total = items.len();
    let query = LibraryQueryDto {
        limit: total.clamp(1, MAX_LIBRARY_PAGE),
        ..LibraryQueryDto::default()
    };
    let mut page = project_library_page(db, &query, items, total, false);
    page.total = total;
    page
}

/// Project missing-video-metadata items for the background probe worker.
pub fn project_missing_metadata_page(
    db: &LibraryDb,
    items: Vec<LibraryItem>,
    limit: usize,
) -> LibraryPageDto {
    let query = LibraryQueryDto {
        limit: limit.clamp(1, MAX_PROBE_LIMIT),
        ..LibraryQueryDto::default()
    };
    let total = items.len();
    let mut page = project_library_page(db, &query, items, total, true);
    page.total = page.items.len();
    page
}

/// Recursively scan a folder and synchronize it into the database. When
/// `refresh_metadata` is true the cached fingerprints are ignored so audio
/// metadata is re-parsed and existing rows are refreshed; otherwise unchanged
/// audio files reuse stored metadata.
pub fn scan_and_sync_folder(
    db: &LibraryDb,
    folder_id: i64,
    path: &str,
    refresh_metadata: bool,
) -> Result<Vec<ScannedMediaItem>, String> {
    let existing = if refresh_metadata {
        std::collections::HashMap::new()
    } else {
        db.folder_fingerprints(folder_id).unwrap_or_default()
    };
    let items = scan_library_folder(std::path::Path::new(path), &existing)
        .map_err(|err| err.to_string())?;
    db.sync_folder_items(folder_id, &items)
        .map_err(|err| err.to_string())?;
    Ok(items)
}

/// Convert a stored URI (local path or network/file URI) back into a playable
/// [`lumina_core::MediaSource`], matching `MediaSource::from_storage_uri`.
pub fn source_from_storage_uri(uri: &str) -> lumina_core::MediaSource {
    lumina_core::MediaSource::from_storage_uri(uri)
}

/// Convert a local path into a core `MediaKind` value for favorite toggles.
pub fn media_kind_for_uri(uri: &str) -> MediaKind {
    if uri.contains("://") {
        return MediaKind::Video;
    }
    lumina_core::classify_media_path(std::path::Path::new(uri)).unwrap_or(MediaKind::Video)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_item_dto_converts_to_valid_mobile_entry() {
        let item = LibraryItem {
            id: 7,
            folder_id: 1,
            uri: "/sandbox/a.mp4".to_string(),
            title: "A".to_string(),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: Some(120.0),
            video_width: Some(1280),
            video_height: Some(720),
            file_size: Some(1024),
            modified_at: Some(10),
            scanned_at: 20,
        };
        let dto = LibraryItemDto::from_item(&item, true, vec!["tag".to_string()], true, 0.25);
        assert_eq!(dto.media_kind, "video");
        assert!(dto.watched);
        assert!(dto.favorite);
        assert_eq!(dto.tags, vec!["tag"]);
        let mobile = dto.to_mobile_entry();
        assert!(mobile.validate().is_ok());
        assert_eq!(mobile.duration_ms, 120_000);
        assert_eq!(mobile.position_ms, 30_000);
        assert!(mobile.favorite);
        assert!(mobile.is_resumable());
    }

    #[test]
    fn history_entry_dto_flags_follow_resume_rules_and_mobile_validation() {
        let entry = CoreHistoryEntry {
            uri: "https://example.invalid/a.m3u8".to_string(),
            title: "A".to_string(),
            duration_secs: 100.0,
            position_secs: 30.0,
            audio_track: None,
            subtitle_track: None,
            secondary_subtitle_track: None,
            play_count: 2,
            updated_at: 1_700_000_000_000,
        };
        let dto = HistoryEntryDto::from_entry(&entry);
        assert!(dto.resumable);
        assert!(!dto.completed);
        assert!((dto.progress - 0.3).abs() < 0.001);
        assert!(dto.to_mobile_entry().validate().is_ok());

        let near_start = CoreHistoryEntry {
            position_secs: 4.9,
            ..entry.clone()
        };
        assert!(!HistoryEntryDto::from_entry(&near_start).resumable);
        let near_end = CoreHistoryEntry {
            position_secs: 91.0,
            ..entry.clone()
        };
        assert!(!HistoryEntryDto::from_entry(&near_end).resumable);
        let finished = CoreHistoryEntry {
            position_secs: 100.0,
            ..entry
        };
        let finished_dto = HistoryEntryDto::from_entry(&finished);
        assert!(finished_dto.completed);
        assert!(!finished_dto.resumable);
        assert!(finished_dto.to_mobile_entry().validate().is_ok());
    }

    #[test]
    fn playlist_and_favorite_and_search_dtos_convert_to_mobile_models() {
        let item = SavedPlaylistItemDto {
            source: lumina_core::MediaSource::LocalPath("/sandbox/a.mp4".into()),
            title: "A".to_string(),
            duration_secs: Some(12.5),
            start_secs: None,
            end_secs: None,
        };
        let playlist = SavedPlaylistDto {
            id: 3,
            name: "Mix".to_string(),
            item_count: 1,
            updated_at: 100,
        };
        let mobile = saved_playlist_to_mobile(&playlist, &[item]);
        assert!(mobile.validate().is_ok());
        assert_eq!(mobile.len(), 1);

        let favorite = FavoriteEntryDto::from_parts(
            "/sandbox/a.mp4".to_string(),
            "A".to_string(),
            MediaKind::Video,
            5,
        );
        assert!(favorite.to_mobile_entry().validate().is_ok());

        let hit = GlobalSearchHitDto {
            kind: "saved_playlist".to_string(),
            title: "Mix".to_string(),
            uri: String::new(),
            subtitle: "1 items".to_string(),
            source: None,
            playlist_id: Some(3),
            playlist_item_count: Some(1),
            media_kind: None,
            duration_secs: None,
        };
        let mobile_hit = hit.to_mobile_hit();
        assert!(mobile_hit.validate().is_ok());
        assert_eq!(mobile_hit.media_id, "playlist:3");
        assert_eq!(mobile_hit.kind, LibraryMediaKind::Other);
    }

    #[test]
    fn global_search_groups_hits_in_canonical_category_order() {
        let hits = vec![
            GlobalSearchHit {
                kind: GlobalSearchKind::SavedPlaylist,
                title: "Mix".to_string(),
                uri: String::new(),
                subtitle: "2 items".to_string(),
                source: None,
                playlist_id: Some(1),
                media_kind: None,
                duration_secs: None,
            },
            GlobalSearchHit {
                kind: GlobalSearchKind::Library,
                title: "Clip".to_string(),
                uri: "/sandbox/clip.mp4".to_string(),
                subtitle: "Video".to_string(),
                source: Some(lumina_core::MediaSource::LocalPath(
                    "/sandbox/clip.mp4".into(),
                )),
                playlist_id: None,
                media_kind: Some(MediaKind::Video),
                duration_secs: Some(10.0),
            },
            GlobalSearchHit {
                kind: GlobalSearchKind::Queue,
                title: "Clip".to_string(),
                uri: "/sandbox/clip.mp4".to_string(),
                subtitle: "clip.mp4".to_string(),
                source: Some(lumina_core::MediaSource::LocalPath(
                    "/sandbox/clip.mp4".into(),
                )),
                playlist_id: None,
                media_kind: Some(MediaKind::Video),
                duration_secs: Some(10.0),
            },
        ];
        let result = GlobalSearchResultDto::from_hits("clip", &hits);
        let kinds: Vec<&str> = result
            .groups
            .iter()
            .map(|group| group.kind.as_str())
            .collect();
        assert_eq!(kinds, vec!["queue", "library", "saved_playlist"]);
        assert_eq!(result.total, 3);
        assert_eq!(result.groups[0].count(), 1);
    }
}
