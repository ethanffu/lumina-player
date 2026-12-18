//! Bundled SQLite storage for playback history, resume positions and queues.
//!
//! Uses `rusqlite` with the `bundled` feature so no system SQLite version is
//! required on any target platform (Linux, Windows, macOS, HarmonyOS NEXT).

use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, OptionalExtension, params};

use crate::backend::{CoreError, MediaSource};
use crate::library::{ExistingMediaFingerprint, MediaKind, ScannedMediaItem};
use crate::playlist::PlaylistItem;

/// Reserved playlist name holding the queue persisted on exit.
pub(crate) const SAVED_QUEUE_NAME: &str = "__lumina_saved_queue__";
/// `app_state` key for the saved queue cursor.
const QUEUE_CURSOR_KEY: &str = "saved_queue.current_index";
/// Current schema version stored in `PRAGMA user_version`.
///
/// v5 adds the subtitle study bookmark segment columns; v6 adds `media_tags`;
/// v7 adds playback-history watched state and playlist item range boundaries;
/// v8 adds first-seen `library_items.added_at` and the many-to-many
/// `library_folder_items` membership table for nested/overlapping root folders;
/// v9 adds nullable `video_width`/`video_height` dimensions to `library_items`;
/// v10 adds the `custom_smart_playlists` table for user-defined dynamic rules;
/// v11 adds custom smart playlist tag, duration, date-added and resume filters;
/// v12 adds tag exclusions/require-all matching, folder scope mode and the
/// `custom_smart_playlist_folders` selection table.
/// All additive migrations are idempotent and preserve data from v1–v11.
const SCHEMA_VERSION: i64 = 12;

/// Persisted resume data for a media source.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ResumeEntry {
    pub uri: String,
    pub title: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub audio_track: Option<i64>,
    pub subtitle_track: Option<i64>,
    pub secondary_subtitle_track: Option<i64>,
}

/// Row shown in the History tab of the sidebar.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct HistoryEntry {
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
}

impl HistoryEntry {
    /// Resume progress as a fraction in `0.0..=1.0`.
    pub fn progress(&self) -> f32 {
        if self.duration_secs > 0.0 && self.position_secs > 0.0 {
            (self.position_secs / self.duration_secs).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    /// Convert the stored URI back into a playable source.
    pub fn source(&self) -> MediaSource {
        MediaSource::from_storage_uri(&self.uri)
    }
}

/// Saved user playlist summary.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaylistRecord {
    pub id: i64,
    pub name: String,
    pub item_count: u32,
    pub updated_at: i64,
}

/// Persisted timestamp bookmark for a media source.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Bookmark {
    pub id: i64,
    pub uri: String,
    pub position_secs: f64,
    pub label: String,
    pub created_at: i64,
    // --- Subtitle Study Tools ---
    /// Optional inclusive end time for named segment bookmarks.
    pub end_secs: Option<f64>,
    /// Optional free-form note attached to the bookmark.
    pub note: String,
}

/// A monitored local library folder.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryFolder {
    pub id: i64,
    pub path: String,
    pub added_at: i64,
    pub last_scanned_at: Option<i64>,
    pub item_count: u32,
}

/// An indexed local media file.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryItem {
    pub id: i64,
    pub folder_id: i64,
    pub uri: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub media_kind: MediaKind,
    pub duration_secs: Option<f64>,
    pub video_width: Option<u32>,
    pub video_height: Option<u32>,
    pub file_size: Option<u64>,
    pub modified_at: Option<i64>,
    pub scanned_at: i64,
}

impl LibraryItem {
    /// Convert the stored URI back into a playable source.
    pub fn source(&self) -> MediaSource {
        MediaSource::from_storage_uri(&self.uri)
    }

    /// Convert to a queue item.
    pub fn playlist_item(&self) -> PlaylistItem {
        PlaylistItem {
            source: self.source(),
            title: self.title.clone(),
            duration_secs: self.duration_secs,
            start_secs: None,
            end_secs: None,
        }
    }
}

/// Sort order for indexed library items.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LibrarySortBy {
    #[default]
    TitleAsc,
    TitleDesc,
    RecentlyAdded,
    DurationDesc,
    DurationAsc,
}

impl LibrarySortBy {
    /// Explicit allowlisted SQL `ORDER BY` clause for this sort mode.
    fn order_by_clause(self) -> &'static str {
        match self {
            Self::TitleAsc => "unicode_lower(title) ASC, id ASC",
            Self::TitleDesc => "unicode_lower(title) DESC, id DESC",
            Self::RecentlyAdded => "COALESCE(added_at, scanned_at) DESC, id DESC",
            Self::DurationDesc => {
                "CASE WHEN duration_secs IS NULL THEN 1 ELSE 0 END ASC, duration_secs DESC, unicode_lower(title) ASC, id ASC"
            }
            Self::DurationAsc => {
                "CASE WHEN duration_secs IS NULL THEN 1 ELSE 0 END ASC, duration_secs ASC, unicode_lower(title) ASC, id ASC"
            }
        }
    }
}

/// Built-in dynamic smart playlists computed directly from SQLite library and
/// playback-history tables. They need no extra tables or schema migrations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartPlaylistKind {
    /// Most recently added library items, newest first (up to 50).
    RecentlyAdded,
    /// Library items with the highest play count (up to 50).
    MostPlayed,
    /// Unwatched video library items, newest first (up to 100).
    UnwatchedVideos,
    /// Resumable library items with playback progress, newest first.
    InProgress,
}

impl SmartPlaylistKind {
    /// Stable display order used by the Saved sidebar section and tests.
    pub const ALL: [Self; 4] = [
        Self::RecentlyAdded,
        Self::MostPlayed,
        Self::UnwatchedVideos,
        Self::InProgress,
    ];
}

/// Default item limit for custom smart playlists.
pub const CUSTOM_SMART_PLAYLIST_DEFAULT_LIMIT: u32 = 50;
/// Minimum allowed item limit for custom smart playlists.
pub const CUSTOM_SMART_PLAYLIST_MIN_LIMIT: u32 = 1;
/// Maximum allowed item limit for custom smart playlists.
pub const CUSTOM_SMART_PLAYLIST_MAX_LIMIT: u32 = 500;

/// Media-kind filter for a custom smart playlist rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartPlaylistMediaKind {
    #[default]
    Any,
    Video,
    Audio,
}

impl SmartPlaylistMediaKind {
    pub const ALL: [Self; 3] = [Self::Any, Self::Video, Self::Audio];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }

    fn from_db_str(value: &str) -> Self {
        match value {
            "video" => Self::Video,
            "audio" => Self::Audio,
            _ => Self::Any,
        }
    }
}

/// Watched-state filter for a custom smart playlist rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartPlaylistWatched {
    #[default]
    Any,
    Watched,
    Unwatched,
}

impl SmartPlaylistWatched {
    pub const ALL: [Self; 3] = [Self::Any, Self::Watched, Self::Unwatched];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Watched => "watched",
            Self::Unwatched => "unwatched",
        }
    }

    fn from_db_str(value: &str) -> Self {
        match value {
            "watched" => Self::Watched,
            "unwatched" => Self::Unwatched,
            _ => Self::Any,
        }
    }
}

/// Resume/in-progress filter for a custom smart playlist rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartPlaylistResume {
    #[default]
    Any,
    InProgress,
    NotInProgress,
}

impl SmartPlaylistResume {
    pub const ALL: [Self; 3] = [Self::Any, Self::InProgress, Self::NotInProgress];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::InProgress => "in_progress",
            Self::NotInProgress => "not_in_progress",
        }
    }

    fn from_db_str(value: &str) -> Self {
        match value {
            "in_progress" => Self::InProgress,
            "not_in_progress" => Self::NotInProgress,
            _ => Self::Any,
        }
    }
}

/// Allowlisted sort order for a custom smart playlist rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartPlaylistSort {
    #[default]
    RecentlyAdded,
    MostPlayed,
    Title,
    Duration,
}

impl SmartPlaylistSort {
    pub const ALL: [Self; 4] = [
        Self::RecentlyAdded,
        Self::MostPlayed,
        Self::Title,
        Self::Duration,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::RecentlyAdded => "recently_added",
            Self::MostPlayed => "most_played",
            Self::Title => "title",
            Self::Duration => "duration",
        }
    }

    fn from_db_str(value: &str) -> Self {
        match value {
            "most_played" => Self::MostPlayed,
            "title" => Self::Title,
            "duration" => Self::Duration,
            _ => Self::RecentlyAdded,
        }
    }

    /// Explicit allowlisted SQL `ORDER BY` clause for this sort mode.
    fn order_by_clause(self) -> &'static str {
        match self {
            Self::RecentlyAdded => "COALESCE(i.added_at, i.scanned_at) DESC, i.id DESC",
            Self::MostPlayed => {
                "COALESCE(h.play_count, 0) DESC, COALESCE(h.updated_at, 0) DESC, i.id DESC"
            }
            Self::Title => "unicode_lower(i.title) ASC, i.id ASC",
            Self::Duration => {
                "CASE WHEN i.duration_secs IS NULL THEN 1 ELSE 0 END ASC, i.duration_secs DESC, unicode_lower(i.title) ASC, i.id ASC"
            }
        }
    }
}

/// How multiple selected library folders scope a custom smart playlist.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SmartPlaylistFolderScope {
    /// Match items belonging to any selected folder.
    #[default]
    Any,
    /// Match only items belonging to every selected folder.
    All,
}

impl SmartPlaylistFolderScope {
    pub const ALL: [Self; 2] = [Self::Any, Self::All];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::All => "all",
        }
    }

    fn from_db_str(value: &str) -> Self {
        match value {
            "all" => Self::All,
            _ => Self::Any,
        }
    }
}

/// User-editable rule definition for a custom smart playlist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomSmartPlaylistDraft {
    pub name: String,
    pub media_kind: SmartPlaylistMediaKind,
    pub query: String,
    /// Comma-separated required tags (matched case-insensitively).
    pub tag: String,
    /// Comma-separated tags whose presence excludes an item.
    pub excluded_tags: String,
    /// Require every tag in `tag` instead of at least one.
    pub require_all_tags: bool,
    pub watched: SmartPlaylistWatched,
    pub resume: SmartPlaylistResume,
    pub min_play_count: Option<u32>,
    pub min_duration_secs: Option<u32>,
    pub max_duration_secs: Option<u32>,
    pub added_within_days: Option<u32>,
    pub sort: SmartPlaylistSort,
    pub limit: u32,
    /// Selected library folder ids; empty means no folder restriction.
    pub folder_ids: Vec<i64>,
    pub folder_scope: SmartPlaylistFolderScope,
}

impl Default for CustomSmartPlaylistDraft {
    fn default() -> Self {
        Self {
            name: String::new(),
            media_kind: SmartPlaylistMediaKind::Any,
            query: String::new(),
            tag: String::new(),
            excluded_tags: String::new(),
            require_all_tags: true,
            watched: SmartPlaylistWatched::Any,
            resume: SmartPlaylistResume::Any,
            min_play_count: None,
            min_duration_secs: None,
            max_duration_secs: None,
            added_within_days: None,
            sort: SmartPlaylistSort::RecentlyAdded,
            limit: CUSTOM_SMART_PLAYLIST_DEFAULT_LIMIT,
            folder_ids: Vec::new(),
            folder_scope: SmartPlaylistFolderScope::Any,
        }
    }
}

impl CustomSmartPlaylistDraft {
    /// Validate and trim user input into a normalized rule definition.
    pub fn normalized(&self) -> Result<Self, CoreError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(CoreError::InvalidInput(
                "smart playlist name cannot be empty".into(),
            ));
        }
        if !(CUSTOM_SMART_PLAYLIST_MIN_LIMIT..=CUSTOM_SMART_PLAYLIST_MAX_LIMIT)
            .contains(&self.limit)
        {
            return Err(CoreError::InvalidInput(format!(
                "smart playlist limit must be between {CUSTOM_SMART_PLAYLIST_MIN_LIMIT} and {CUSTOM_SMART_PLAYLIST_MAX_LIMIT}"
            )));
        }
        if let (Some(min), Some(max)) = (self.min_duration_secs, self.max_duration_secs)
            && min > max
        {
            return Err(CoreError::InvalidInput(
                "smart playlist minimum duration cannot exceed maximum duration".into(),
            ));
        }
        if self.added_within_days == Some(0) {
            return Err(CoreError::InvalidInput(
                "smart playlist added within days must be a positive whole number".into(),
            ));
        }
        let folder_ids = normalized_folder_ids(&self.folder_ids);
        Ok(Self {
            name: name.to_string(),
            media_kind: self.media_kind,
            query: self.query.trim().to_string(),
            tag: normalize_media_tag_list(&self.tag),
            excluded_tags: normalize_media_tag_list(&self.excluded_tags),
            require_all_tags: self.require_all_tags,
            watched: self.watched,
            resume: self.resume,
            min_play_count: self.min_play_count,
            min_duration_secs: self.min_duration_secs,
            max_duration_secs: self.max_duration_secs,
            added_within_days: self.added_within_days,
            sort: self.sort,
            limit: self.limit,
            folder_ids,
            folder_scope: self.folder_scope,
        })
    }
}

/// Persisted custom smart playlist rule and timestamps.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomSmartPlaylist {
    pub id: i64,
    pub name: String,
    pub media_kind: SmartPlaylistMediaKind,
    pub query: String,
    pub tag: String,
    pub excluded_tags: String,
    pub require_all_tags: bool,
    pub watched: SmartPlaylistWatched,
    pub resume: SmartPlaylistResume,
    pub min_play_count: Option<u32>,
    pub min_duration_secs: Option<u32>,
    pub max_duration_secs: Option<u32>,
    pub added_within_days: Option<u32>,
    pub sort: SmartPlaylistSort,
    pub limit: u32,
    pub folder_ids: Vec<i64>,
    pub folder_scope: SmartPlaylistFolderScope,
    pub created_at: i64,
    pub updated_at: i64,
}

impl CustomSmartPlaylist {
    /// Build an editable draft pre-filled from this stored rule.
    pub fn draft(&self) -> CustomSmartPlaylistDraft {
        CustomSmartPlaylistDraft {
            name: self.name.clone(),
            media_kind: self.media_kind,
            query: self.query.clone(),
            tag: self.tag.clone(),
            excluded_tags: self.excluded_tags.clone(),
            require_all_tags: self.require_all_tags,
            watched: self.watched,
            resume: self.resume,
            min_play_count: self.min_play_count,
            min_duration_secs: self.min_duration_secs,
            max_duration_secs: self.max_duration_secs,
            added_within_days: self.added_within_days,
            sort: self.sort,
            limit: self.limit,
            folder_ids: self.folder_ids.clone(),
            folder_scope: self.folder_scope,
        }
    }
}

/// A starred media entry.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FavoriteEntry {
    pub uri: String,
    pub title: String,
    pub media_kind: MediaKind,
    pub added_at: i64,
}

impl FavoriteEntry {
    /// Convert the stored URI back into a playable source.
    pub fn source(&self) -> MediaSource {
        MediaSource::from_storage_uri(&self.uri)
    }

    /// Convert to a queue item.
    pub fn playlist_item(&self) -> PlaylistItem {
        PlaylistItem {
            source: self.source(),
            title: self.title.clone(),
            duration_secs: None,
            start_secs: None,
            end_secs: None,
        }
    }
}

/// One entry in the Top Played list.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct TopPlayedItem {
    pub uri: String,
    pub title: String,
    pub play_count: u32,
    pub total_watch_secs: f64,
    pub duration_secs: f64,
}

impl TopPlayedItem {
    /// Convert the stored URI back into a playable source.
    pub fn source(&self) -> MediaSource {
        MediaSource::from_storage_uri(&self.uri)
    }
}

/// Aggregate playback and library statistics shown in Settings → Stats.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackStatsSummary {
    pub total_watch_secs: f64,
    pub total_plays: u64,
    pub unique_items: u64,
    pub library_videos: u64,
    pub library_audios: u64,
    pub favorite_count: u64,
    pub bookmark_count: u64,
    pub top_played: Vec<TopPlayedItem>,
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

// --- Subtitle Study Tools ---
/// Idempotently add the segment bookmark columns (`end_secs`, `note`) to the
/// `bookmarks` table. Safe to call on every startup and concurrent migrations.
pub fn ensure_bookmark_segment_columns(conn: &Connection) -> Result<(), CoreError> {
    let mut stmt = conn.prepare("PRAGMA table_info(bookmarks)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if columns.is_empty() {
        return Ok(());
    }
    if !columns.iter().any(|name| name == "end_secs") {
        conn.execute_batch("ALTER TABLE bookmarks ADD COLUMN end_secs REAL;")?;
    }
    if !columns.iter().any(|name| name == "note") {
        conn.execute_batch("ALTER TABLE bookmarks ADD COLUMN note TEXT NOT NULL DEFAULT '';")?;
    }
    Ok(())
}

// --- Library Watch, Grid, Gestures & Tray ---
/// Idempotently create the `media_tags` table and lookup index. Safe to call
/// on every startup, including after parallel schema migrations.
pub fn ensure_media_tags_table(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS media_tags (
            uri TEXT NOT NULL,
            tag TEXT NOT NULL,
            created_at INTEGER NOT NULL,
            PRIMARY KEY (uri, tag)
        );
        CREATE INDEX IF NOT EXISTS idx_media_tags_tag
            ON media_tags(tag, created_at);
        "#,
    )?;
    Ok(())
}

/// Idempotently add the `watched` column to `playback_history`. Safe to call
/// on every startup and after parallel migrations.
pub fn ensure_playback_history_watched_column(conn: &Connection) -> Result<(), CoreError> {
    let mut stmt = conn.prepare("PRAGMA table_info(playback_history)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if columns.is_empty() || columns.iter().any(|name| name == "watched") {
        return Ok(());
    }
    conn.execute_batch(
        "ALTER TABLE playback_history ADD COLUMN watched INTEGER NOT NULL DEFAULT 0;",
    )?;
    Ok(())
}

/// Idempotently add `start_secs` / `end_secs` range columns to `playlist_items`.
pub fn ensure_playlist_item_range_columns(conn: &Connection) -> Result<(), CoreError> {
    let mut stmt = conn.prepare("PRAGMA table_info(playlist_items)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if columns.is_empty() {
        return Ok(());
    }
    if !columns.iter().any(|name| name == "start_secs") {
        conn.execute_batch("ALTER TABLE playlist_items ADD COLUMN start_secs REAL;")?;
    }
    if !columns.iter().any(|name| name == "end_secs") {
        conn.execute_batch("ALTER TABLE playlist_items ADD COLUMN end_secs REAL;")?;
    }
    Ok(())
}

/// Idempotently add the nullable `video_width` / `video_height` columns to
/// `library_items` (schema v9). Safe to call on every startup and after
/// parallel migrations.
pub fn ensure_library_item_video_columns(conn: &Connection) -> Result<(), CoreError> {
    let mut stmt = conn.prepare("PRAGMA table_info(library_items)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if columns.is_empty() {
        return Ok(());
    }
    if !columns.iter().any(|name| name == "video_width") {
        conn.execute_batch("ALTER TABLE library_items ADD COLUMN video_width INTEGER;")?;
    }
    if !columns.iter().any(|name| name == "video_height") {
        conn.execute_batch("ALTER TABLE library_items ADD COLUMN video_height INTEGER;")?;
    }
    Ok(())
}

/// Idempotently create the `custom_smart_playlists` table and its timestamp
/// index (schema v10, extended in v11/v12). Safe to call on every startup and after
/// parallel migrations; existing tables and rows are never touched.
pub fn ensure_custom_smart_playlists_table(conn: &Connection) -> Result<(), CoreError> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS custom_smart_playlists (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            name TEXT NOT NULL UNIQUE,
            media_kind TEXT NOT NULL DEFAULT 'any',
            search_query TEXT NOT NULL DEFAULT '',
            watched TEXT NOT NULL DEFAULT 'any',
            min_play_count INTEGER,
            sort TEXT NOT NULL DEFAULT 'recently_added',
            item_limit INTEGER NOT NULL DEFAULT 50,
            tag TEXT NOT NULL DEFAULT '',
            min_duration_secs INTEGER,
            max_duration_secs INTEGER,
            added_within_days INTEGER,
            resume TEXT NOT NULL DEFAULT 'any',
            created_at INTEGER NOT NULL,
            updated_at INTEGER NOT NULL
        );
        CREATE INDEX IF NOT EXISTS idx_custom_smart_playlists_updated
            ON custom_smart_playlists(updated_at DESC, id DESC);
        "#,
    )?;
    Ok(())
}

/// Idempotently add the schema v11 rule columns to `custom_smart_playlists`.
/// Existing v10 rules keep their behavior through column defaults (no tag,
/// unbounded duration/date, any resume state).
pub fn ensure_custom_smart_playlist_rule_columns(conn: &Connection) -> Result<(), CoreError> {
    let mut stmt = conn.prepare("PRAGMA table_info(custom_smart_playlists)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if columns.is_empty() {
        return Ok(());
    }
    let additions = [
        (
            "tag",
            "ALTER TABLE custom_smart_playlists ADD COLUMN tag TEXT NOT NULL DEFAULT '';",
        ),
        (
            "min_duration_secs",
            "ALTER TABLE custom_smart_playlists ADD COLUMN min_duration_secs INTEGER;",
        ),
        (
            "max_duration_secs",
            "ALTER TABLE custom_smart_playlists ADD COLUMN max_duration_secs INTEGER;",
        ),
        (
            "added_within_days",
            "ALTER TABLE custom_smart_playlists ADD COLUMN added_within_days INTEGER;",
        ),
        (
            "resume",
            "ALTER TABLE custom_smart_playlists ADD COLUMN resume TEXT NOT NULL DEFAULT 'any';",
        ),
    ];
    for (name, sql) in additions {
        if !columns.iter().any(|column| column == name) {
            conn.execute_batch(sql)?;
        }
    }
    Ok(())
}

/// Idempotently add the schema v12 scope columns to `custom_smart_playlists`.
/// Existing v10/v11 rules keep matching all items, requiring any supplied
/// legacy tag(s) and excluding nothing.
pub fn ensure_custom_smart_playlist_scope_columns(conn: &Connection) -> Result<(), CoreError> {
    let mut stmt = conn.prepare("PRAGMA table_info(custom_smart_playlists)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if columns.is_empty() {
        return Ok(());
    }
    let additions = [
        (
            "excluded_tags",
            "ALTER TABLE custom_smart_playlists ADD COLUMN excluded_tags TEXT NOT NULL DEFAULT '';",
        ),
        (
            "require_all_tags",
            "ALTER TABLE custom_smart_playlists ADD COLUMN require_all_tags INTEGER NOT NULL DEFAULT 1;",
        ),
        (
            "folder_scope",
            "ALTER TABLE custom_smart_playlists ADD COLUMN folder_scope TEXT NOT NULL DEFAULT 'any';",
        ),
    ];
    for (name, sql) in additions {
        if !columns.iter().any(|column| column == name) {
            conn.execute_batch(sql)?;
        }
    }
    Ok(())
}

/// Idempotently create the schema v12 folder-selection join table for custom
/// smart playlists. `folder_id` intentionally has no foreign key so deleting
/// a library folder preserves the scope selection (the rule then matches no
/// stale folder items instead of turning into an unrestricted playlist);
/// playlist deletion cascades selection rows.
pub fn ensure_custom_smart_playlist_folders_table(conn: &Connection) -> Result<(), CoreError> {
    let playlists_exist: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'custom_smart_playlists')",
        [],
        |row| row.get(0),
    )?;
    if !playlists_exist {
        return Ok(());
    }
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS custom_smart_playlist_folders (
            playlist_id INTEGER NOT NULL REFERENCES custom_smart_playlists(id) ON DELETE CASCADE,
            folder_id INTEGER NOT NULL,
            PRIMARY KEY (playlist_id, folder_id)
        );
        CREATE INDEX IF NOT EXISTS idx_custom_smart_playlist_folders_folder
            ON custom_smart_playlist_folders(folder_id);
        "#,
    )?;
    Ok(())
}

/// Idempotently add the first-seen `added_at` column to `library_items` and
/// backfill existing rows from `scanned_at`. Safe to call on every startup.
pub fn ensure_library_item_added_at_column(conn: &Connection) -> Result<(), CoreError> {
    let mut stmt = conn.prepare("PRAGMA table_info(library_items)")?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(stmt);
    if columns.is_empty() {
        return Ok(());
    }
    if !columns.iter().any(|name| name == "added_at") {
        conn.execute_batch("ALTER TABLE library_items ADD COLUMN added_at INTEGER;")?;
    }
    conn.execute_batch("UPDATE library_items SET added_at = scanned_at WHERE added_at IS NULL;")?;
    Ok(())
}

/// Canonicalize the longest existing prefix of an absolute path and append any
/// missing trailing components back unchanged.
fn canonicalize_existing_prefix(path: &Path) -> Option<PathBuf> {
    let mut suffix: Vec<std::ffi::OsString> = Vec::new();
    let mut current = path;
    loop {
        if let Ok(canonical) = std::fs::canonicalize(current) {
            let mut resolved = canonical;
            for part in suffix.iter().rev() {
                resolved.push(part);
            }
            return Some(resolved);
        }
        let parent = current.parent()?;
        let name = current.file_name()?.to_os_string();
        suffix.push(name);
        if parent == current {
            return None;
        }
        current = parent;
    }
}

/// Normalize a stored local library path for containment checks.
///
/// Relative paths are resolved against the process working directory, `.` and
/// `..` components are folded, trailing/repeated separators are dropped, and
/// existing filesystem prefixes are canonicalized so symlinked roots and items
/// compare consistently. Synthetic paths (common in tests and stale rows) keep
/// their non-existing suffix after the canonical existing prefix.
fn normalize_library_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let path = Path::new(trimmed);
    let absolute = if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir().ok()?.join(path)
    };
    let mut normalized = PathBuf::new();
    for component in absolute.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    Some(canonicalize_existing_prefix(&normalized).unwrap_or(normalized))
}

/// Idempotently create the `library_folder_items` membership table mapping
/// each indexed item to every monitored folder that covers it, backfilling
/// existing rows from `library_items.folder_id` and from path containment for
/// nested/overlapping roots.
pub fn ensure_library_folder_items_table(conn: &Connection) -> Result<(), CoreError> {
    let table_exists = |name: &str| -> Result<bool, CoreError> {
        let exists: i64 = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
            params![name],
            |row| row.get(0),
        )?;
        Ok(exists != 0)
    };
    if !table_exists("library_folders")? || !table_exists("library_items")? {
        return Ok(());
    }
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS library_folder_items (
            folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
            item_id INTEGER NOT NULL REFERENCES library_items(id) ON DELETE CASCADE,
            PRIMARY KEY (folder_id, item_id)
        );
        CREATE INDEX IF NOT EXISTS idx_library_folder_items_item
            ON library_folder_items(item_id);
        INSERT OR IGNORE INTO library_folder_items (folder_id, item_id)
        SELECT folder_id, id FROM library_items
        WHERE EXISTS (
            SELECT 1 FROM library_folders WHERE id = library_items.folder_id
        );
        "#,
    )?;

    let folders: Vec<(i64, String)> = {
        let mut stmt = conn.prepare("SELECT id, path FROM library_folders")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let normalized_folders: Vec<(i64, PathBuf)> = folders
        .into_iter()
        .filter_map(|(id, path)| normalize_library_path(&path).map(|path| (id, path)))
        .collect();
    if normalized_folders.is_empty() {
        return Ok(());
    }

    let items: Vec<(i64, String)> = {
        let mut stmt = conn.prepare("SELECT id, uri FROM library_items")?;
        let rows = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let mut add_membership = conn.prepare(
        "INSERT OR IGNORE INTO library_folder_items (folder_id, item_id) VALUES (?1, ?2)",
    )?;
    for (item_id, uri) in items {
        let source = MediaSource::from_storage_uri(&uri);
        if source.local_path().is_none() {
            continue;
        }
        let Some(item_path) = normalize_library_path(&uri) else {
            continue;
        };
        for (folder_id, folder_path) in &normalized_folders {
            if item_path.starts_with(folder_path) {
                add_membership.execute(params![folder_id, item_id])?;
            }
        }
    }
    Ok(())
}

/// Normalize a user tag by trimming whitespace and a leading `#`.
pub fn normalize_media_tag(tag: &str) -> String {
    tag.trim().trim_start_matches('#').trim().to_string()
}

/// Parse and normalize a comma-separated tag list, trimming each entry,
/// removing empty values and case-insensitive duplicates while preserving
/// input order.
fn parse_media_tag_list(tags: &str) -> Vec<String> {
    let mut normalized: Vec<String> = Vec::new();
    for raw in tags.split(',') {
        let tag = normalize_media_tag(raw);
        if tag.is_empty() {
            continue;
        }
        let lower = tag.to_lowercase();
        if normalized
            .iter()
            .any(|existing| existing.to_lowercase() == lower)
        {
            continue;
        }
        normalized.push(tag);
    }
    normalized
}

/// Normalize a comma-separated tag list into its canonical stored form.
pub fn normalize_media_tag_list(tags: &str) -> String {
    parse_media_tag_list(tags).join(", ")
}

/// Canonicalize selected folder ids by dropping non-positive values, sorting
/// and de-duplicating. Unknown/deleted ids are retained so a scoped rule stays
/// scoped (and matches nothing) rather than silently expanding to all items.
fn normalized_folder_ids(folder_ids: &[i64]) -> Vec<i64> {
    let mut ids: Vec<i64> = folder_ids.iter().copied().filter(|id| *id > 0).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

/// Handle to the SQLite library database (`$XDG_DATA_HOME/lumina-player/library.db`).
pub struct LibraryDb {
    conn: Connection,
}

fn is_sqlite_busy(err: &rusqlite::Error) -> bool {
    matches!(
        err,
        rusqlite::Error::SqliteFailure(code, _)
            if matches!(
                code.code,
                rusqlite::ErrorCode::DatabaseBusy | rusqlite::ErrorCode::DatabaseLocked
            )
    )
}

impl LibraryDb {
    /// Open (creating if necessary) the database at `path`.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    /// Open a transient in-memory database (tests, previews).
    pub fn open_in_memory() -> Result<Self, CoreError> {
        let conn = Connection::open_in_memory()?;
        let db = Self { conn };
        db.init()?;
        Ok(db)
    }

    fn init(&self) -> Result<(), CoreError> {
        // Enable WAL for concurrent reads while the UI/render threads access
        // the same database file. In-memory databases report `memory` instead
        // of failing here, so the same init path stays valid for tests.
        self.conn.execute_batch(
            "PRAGMA busy_timeout = 5000;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;",
        )?;
        // Concurrent first-time opens can race on changing the journal mode:
        // SQLite returns SQLITE_BUSY without invoking the busy handler while
        // another connection is already switching to WAL, so retry briefly.
        let mut attempts = 0;
        loop {
            match self.conn.execute_batch("PRAGMA journal_mode = WAL;") {
                Ok(()) => break,
                Err(err) if is_sqlite_busy(&err) && attempts < 499 => {
                    attempts += 1;
                    std::thread::sleep(std::time::Duration::from_millis(10));
                }
                Err(err) => return Err(err.into()),
            }
        }
        self.conn.create_scalar_function(
            "unicode_lower",
            1,
            FunctionFlags::SQLITE_UTF8 | FunctionFlags::SQLITE_DETERMINISTIC,
            |ctx| {
                let value: Option<String> = ctx.get(0)?;
                Ok(value.map(|text| text.to_lowercase()))
            },
        )?;
        self.migrate()
    }

    /// Run all schema migrations (v1–v4 preserved verbatim, v5 additive).
    ///
    /// The whole migration runs inside a `BEGIN IMMEDIATE` transaction so
    /// concurrent processes opening the same fresh/old database serialize
    /// before reading `user_version` or issuing schema-changing DDL. Any error
    /// rolls the transaction back, leaving the previous schema intact.
    fn migrate(&self) -> Result<(), CoreError> {
        self.conn.execute_batch("BEGIN IMMEDIATE;")?;
        match self.migrate_locked() {
            Ok(()) => {
                if let Err(error) = self.conn.execute_batch("COMMIT;") {
                    let _ = self.conn.execute_batch("ROLLBACK;");
                    return Err(error.into());
                }
                Ok(())
            }
            Err(error) => {
                let _ = self.conn.execute_batch("ROLLBACK;");
                Err(error)
            }
        }
    }

    fn migrate_locked(&self) -> Result<(), CoreError> {
        let version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version < 1 {
            self.conn.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE IF NOT EXISTS playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL
                );
                CREATE INDEX IF NOT EXISTS idx_playlist_items_playlist
                    ON playlist_items(playlist_id, position);
                CREATE TABLE IF NOT EXISTS app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                PRAGMA user_version = 1;
                "#,
            )?;
        }
        if version < 2 {
            self.conn.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL,
                    position_secs REAL NOT NULL,
                    label TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_bookmarks_uri_pos
                    ON bookmarks(uri, position_secs);
                PRAGMA user_version = 2;
                "#,
            )?;
        }
        if version < 3 {
            self.conn.execute_batch(
                r#"
                CREATE TABLE IF NOT EXISTS library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE IF NOT EXISTS library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_library_items_folder
                    ON library_items(folder_id);
                CREATE INDEX IF NOT EXISTS idx_library_items_kind_title
                    ON library_items(media_kind, title);
                CREATE TABLE IF NOT EXISTS favorites (
                    uri TEXT PRIMARY KEY,
                    title TEXT NOT NULL DEFAULT '',
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    added_at INTEGER NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_favorites_added
                    ON favorites(added_at DESC);
                PRAGMA user_version = 3;
                "#,
            )?;
        }
        if version < 4 {
            let has_watch_col = self.has_column("playback_history", "total_watch_secs")?;
            if has_watch_col {
                self.conn.execute_batch("PRAGMA user_version = 4;")?;
            } else {
                self.conn.execute_batch(
                    r#"
                    ALTER TABLE playback_history
                        ADD COLUMN total_watch_secs REAL NOT NULL DEFAULT 0.0;
                    PRAGMA user_version = 4;
                    "#,
                )?;
            }
        }
        // --- Subtitle Study Tools ---
        // Unconditional column-presence migration: safe even if a parallel
        // branch already added the columns or a rebase bumps SCHEMA_VERSION.
        ensure_bookmark_segment_columns(&self.conn)?;
        // --- Library Watch, Grid, Gestures & Tray ---
        ensure_media_tags_table(&self.conn)?;
        ensure_playback_history_watched_column(&self.conn)?;
        ensure_playlist_item_range_columns(&self.conn)?;
        ensure_library_item_added_at_column(&self.conn)?;
        ensure_library_folder_items_table(&self.conn)?;
        ensure_library_item_video_columns(&self.conn)?;
        ensure_custom_smart_playlists_table(&self.conn)?;
        ensure_custom_smart_playlist_rule_columns(&self.conn)?;
        ensure_custom_smart_playlist_scope_columns(&self.conn)?;
        ensure_custom_smart_playlist_folders_table(&self.conn)?;
        if version < SCHEMA_VERSION {
            self.conn
                .execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION};"))?;
        }
        Ok(())
    }

    fn has_column(&self, table: &str, column: &str) -> Result<bool, CoreError> {
        let mut stmt = self.conn.prepare(&format!("PRAGMA table_info({table})"))?;
        let names = stmt
            .query_map([], |row| row.get::<_, String>(1))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(names.iter().any(|name| name == column))
    }

    // ------------------------------------------------------------------
    // History & resume
    // ------------------------------------------------------------------

    /// Record that playback of `uri` started. Increments `play_count` and
    /// updates the title/duration while preserving the resume position.
    pub fn record_play(&self, uri: &str, title: &str, duration_secs: f64) -> Result<(), CoreError> {
        let now = now_millis();
        self.conn.execute(
            r#"
            INSERT INTO playback_history (uri, title, duration_secs, play_count, updated_at)
            VALUES (?1, ?2, ?3, 1, ?4)
            ON CONFLICT(uri) DO UPDATE SET
                title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE playback_history.title END,
                duration_secs = CASE WHEN excluded.duration_secs > 0.0 THEN excluded.duration_secs ELSE playback_history.duration_secs END,
                play_count = playback_history.play_count + 1,
                updated_at = excluded.updated_at
            "#,
            params![uri, title, duration_secs.max(0.0), now],
        )?;
        Ok(())
    }

    /// Create or update the history row and store the playback position and
    /// preferred track selection. Called every 5 seconds and on pause/switch/exit.
    #[allow(clippy::too_many_arguments)]
    pub fn save_position(
        &self,
        uri: &str,
        title: &str,
        position_secs: f64,
        duration_secs: f64,
        audio_track: Option<i64>,
        subtitle_track: Option<i64>,
        secondary_subtitle_track: Option<i64>,
    ) -> Result<(), CoreError> {
        self.save_position_with_watched(
            uri,
            title,
            position_secs,
            duration_secs,
            audio_track,
            subtitle_track,
            secondary_subtitle_track,
            false,
        )
    }

    /// Like [`LibraryDb::save_position`], optionally marking the media as
    /// watched (for natural EOF). Positions at or beyond 90% of a known
    /// duration are also marked watched automatically.
    #[allow(clippy::too_many_arguments)]
    pub fn save_position_with_watched(
        &self,
        uri: &str,
        title: &str,
        position_secs: f64,
        duration_secs: f64,
        audio_track: Option<i64>,
        subtitle_track: Option<i64>,
        secondary_subtitle_track: Option<i64>,
        mark_watched: bool,
    ) -> Result<(), CoreError> {
        let now = now_millis();
        let position = if position_secs.is_finite() {
            position_secs.max(0.0)
        } else {
            0.0
        };
        let duration = if duration_secs.is_finite() {
            duration_secs.max(0.0)
        } else {
            0.0
        };
        let reached_end = mark_watched || (duration > 0.0 && (position / duration) >= 0.9);
        let watched = i64::from(reached_end);
        self.conn.execute(
            r#"
            INSERT INTO playback_history (
                uri, title, duration_secs, last_position_secs,
                last_audio_track, last_sub_track, last_secondary_sub_track,
                watched, play_count, updated_at
            )
            VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9)
            ON CONFLICT(uri) DO UPDATE SET
                title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE playback_history.title END,
                duration_secs = CASE WHEN excluded.duration_secs > 0.0 THEN excluded.duration_secs ELSE playback_history.duration_secs END,
                last_position_secs = excluded.last_position_secs,
                last_audio_track = excluded.last_audio_track,
                last_sub_track = excluded.last_sub_track,
                last_secondary_sub_track = excluded.last_secondary_sub_track,
                watched = CASE WHEN excluded.watched <> 0 THEN 1 ELSE playback_history.watched END,
                updated_at = excluded.updated_at
            "#,
            params![
                uri,
                title,
                duration,
                position,
                audio_track,
                subtitle_track,
                secondary_subtitle_track,
                watched,
                now
            ],
        )?;
        Ok(())
    }

    /// Mark an existing history entry as watched. Returns `true` when a row
    /// was updated.
    pub fn mark_watched(&self, uri: &str) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "UPDATE playback_history SET watched = 1 WHERE uri = ?1",
            params![uri],
        )?;
        Ok(changed > 0)
    }

    /// Fetch the stored resume entry for `uri`.
    pub fn get_resume(&self, uri: &str) -> Result<Option<ResumeEntry>, CoreError> {
        let entry = self
            .conn
            .query_row(
                r#"
                SELECT uri, title, duration_secs, last_position_secs,
                       last_audio_track, last_sub_track, last_secondary_sub_track
                FROM playback_history WHERE uri = ?1
                "#,
                params![uri],
                |row| {
                    Ok(ResumeEntry {
                        uri: row.get(0)?,
                        title: row.get(1)?,
                        duration_secs: row.get(2)?,
                        position_secs: row.get(3)?,
                        audio_track: row.get(4)?,
                        subtitle_track: row.get(5)?,
                        secondary_subtitle_track: row.get(6)?,
                    })
                },
            )
            .optional()?;
        Ok(entry)
    }

    /// Convenience accessor returning only the stored position.
    pub fn resume_position(&self, uri: &str) -> Result<Option<f64>, CoreError> {
        Ok(self.get_resume(uri)?.map(|entry| entry.position_secs))
    }

    /// Most recently played entries first.
    pub fn history(&self, limit: usize) -> Result<Vec<HistoryEntry>, CoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT uri, title, duration_secs, last_position_secs,
                   last_audio_track, last_sub_track, last_secondary_sub_track,
                   play_count, updated_at
            FROM playback_history
            ORDER BY updated_at DESC, id DESC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt.query_map(params![limit as i64], |row| {
            Ok(HistoryEntry {
                uri: row.get(0)?,
                title: row.get(1)?,
                duration_secs: row.get(2)?,
                position_secs: row.get(3)?,
                audio_track: row.get(4)?,
                subtitle_track: row.get(5)?,
                secondary_subtitle_track: row.get(6)?,
                play_count: row.get::<_, i64>(7)?.max(0) as u32,
                updated_at: row.get(8)?,
            })
        })?;
        let entries = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(entries)
    }

    /// Remove one history entry. Returns true when a row was deleted.
    pub fn delete_history(&self, uri: &str) -> Result<bool, CoreError> {
        let changed = self
            .conn
            .execute("DELETE FROM playback_history WHERE uri = ?1", params![uri])?;
        Ok(changed > 0)
    }

    /// Remove all history entries.
    pub fn clear_history(&self) -> Result<(), CoreError> {
        self.conn.execute("DELETE FROM playback_history", [])?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Playback statistics (schema v4)
    // ------------------------------------------------------------------

    /// Accumulate true playback watch time for `uri`.
    pub fn add_watch_time(
        &self,
        uri: &str,
        title: &str,
        duration_secs: f64,
        delta_secs: f64,
    ) -> Result<(), CoreError> {
        if !delta_secs.is_finite() || delta_secs <= 0.0 {
            return Ok(());
        }
        let duration = if duration_secs.is_finite() {
            duration_secs.max(0.0)
        } else {
            0.0
        };
        let now = now_millis();
        self.conn.execute(
            r#"
            INSERT INTO playback_history (
                uri, title, duration_secs, play_count, total_watch_secs, updated_at
            )
            VALUES (?1, ?2, ?3, 0, ?4, ?5)
            ON CONFLICT(uri) DO UPDATE SET
                title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE playback_history.title END,
                duration_secs = CASE WHEN excluded.duration_secs > 0.0 THEN excluded.duration_secs ELSE playback_history.duration_secs END,
                total_watch_secs = playback_history.total_watch_secs + excluded.total_watch_secs,
                updated_at = excluded.updated_at
            "#,
            params![uri, title, duration, delta_secs, now],
        )?;
        Ok(())
    }

    /// Aggregate playback and library statistics plus the top played items.
    pub fn playback_stats(&self, top_limit: usize) -> Result<PlaybackStatsSummary, CoreError> {
        let (total_watch_secs, total_plays, unique_items): (f64, i64, i64) = self.conn.query_row(
            r#"
            SELECT
                COALESCE(SUM(total_watch_secs), 0.0),
                COALESCE(SUM(play_count), 0),
                COALESCE(SUM(CASE WHEN play_count > 0 OR total_watch_secs > 0.0 THEN 1 ELSE 0 END), 0)
            FROM playback_history
            "#,
            [],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )?;
        let (library_videos, library_audios): (i64, i64) = self.conn.query_row(
            r#"
            SELECT
                COALESCE(SUM(CASE WHEN media_kind = 'video' THEN 1 ELSE 0 END), 0),
                COALESCE(SUM(CASE WHEN media_kind = 'audio' THEN 1 ELSE 0 END), 0)
            FROM library_items
            "#,
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )?;
        let favorite_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM favorites", [], |row| row.get(0))?;
        let bookmark_count: i64 =
            self.conn
                .query_row("SELECT COUNT(*) FROM bookmarks", [], |row| row.get(0))?;
        let top_played = if top_limit == 0 {
            Vec::new()
        } else {
            let mut stmt = self.conn.prepare(
                r#"
                SELECT uri, title, play_count, total_watch_secs, duration_secs
                FROM playback_history
                WHERE play_count > 0 OR total_watch_secs > 0.0
                ORDER BY total_watch_secs DESC, play_count DESC, updated_at DESC, id DESC
                LIMIT ?1
                "#,
            )?;
            let rows = stmt.query_map(params![top_limit as i64], |row| {
                Ok(TopPlayedItem {
                    uri: row.get(0)?,
                    title: row.get(1)?,
                    play_count: row.get::<_, i64>(2)?.max(0) as u32,
                    total_watch_secs: row.get::<_, f64>(3)?.max(0.0),
                    duration_secs: row.get::<_, f64>(4)?.max(0.0),
                })
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        Ok(PlaybackStatsSummary {
            total_watch_secs: if total_watch_secs.is_finite() {
                total_watch_secs.max(0.0)
            } else {
                0.0
            },
            total_plays: total_plays.max(0) as u64,
            unique_items: unique_items.max(0) as u64,
            library_videos: library_videos.max(0) as u64,
            library_audios: library_audios.max(0) as u64,
            favorite_count: favorite_count.max(0) as u64,
            bookmark_count: bookmark_count.max(0) as u64,
            top_played,
        })
    }

    /// Reset watch-time and play-count counters while keeping resume positions
    /// and history metadata intact.
    pub fn reset_watch_stats(&self) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE playback_history SET total_watch_secs = 0.0, play_count = 0",
            [],
        )?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Saved queue (last session)
    // ------------------------------------------------------------------

    /// Persist the current queue and cursor so the next launch restores it.
    pub fn save_queue(
        &mut self,
        items: &[PlaylistItem],
        current_index: Option<usize>,
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction()?;
        let now = now_millis();
        tx.execute(
            "INSERT INTO playlists (name, updated_at) VALUES (?1, ?2)
             ON CONFLICT(name) DO UPDATE SET updated_at = excluded.updated_at",
            params![SAVED_QUEUE_NAME, now],
        )?;
        let playlist_id: i64 = tx.query_row(
            "SELECT id FROM playlists WHERE name = ?1",
            params![SAVED_QUEUE_NAME],
            |row| row.get(0),
        )?;
        tx.execute(
            "DELETE FROM playlist_items WHERE playlist_id = ?1",
            params![playlist_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO playlist_items (
                    playlist_id, position, uri, title, duration_secs, start_secs, end_secs
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for (position, item) in items.iter().enumerate() {
                stmt.execute(params![
                    playlist_id,
                    position as i64,
                    item.source.storage_uri(),
                    item.title,
                    item.duration_secs,
                    item.start_secs,
                    item.end_secs
                ])?;
            }
        }
        match current_index {
            Some(index) if index < items.len() => {
                tx.execute(
                    "INSERT INTO app_state (key, value) VALUES (?1, ?2)
                     ON CONFLICT(key) DO UPDATE SET value = excluded.value",
                    params![QUEUE_CURSOR_KEY, index.to_string()],
                )?;
            }
            _ => {
                tx.execute(
                    "DELETE FROM app_state WHERE key = ?1",
                    params![QUEUE_CURSOR_KEY],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Restore the queue persisted by [`LibraryDb::save_queue`].
    pub fn load_queue(&self) -> Result<(Vec<PlaylistItem>, Option<usize>), CoreError> {
        let Some(playlist_id) = self
            .conn
            .query_row(
                "SELECT id FROM playlists WHERE name = ?1",
                params![SAVED_QUEUE_NAME],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
        else {
            return Ok((Vec::new(), None));
        };
        let mut stmt = self.conn.prepare(
            "SELECT uri, title, duration_secs, start_secs, end_secs FROM playlist_items
             WHERE playlist_id = ?1 ORDER BY position ASC, id ASC",
        )?;
        let items = stmt
            .query_map(params![playlist_id], |row| {
                let uri: String = row.get(0)?;
                let title: String = row.get(1)?;
                let duration: Option<f64> = row.get(2)?;
                Ok(PlaylistItem {
                    source: MediaSource::from_storage_uri(&uri),
                    title,
                    duration_secs: duration,
                    start_secs: row.get(3)?,
                    end_secs: row.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let cursor = self
            .conn
            .query_row(
                "SELECT value FROM app_state WHERE key = ?1",
                params![QUEUE_CURSOR_KEY],
                |row| row.get::<_, String>(0),
            )
            .optional()?
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|index| *index < items.len());
        Ok((items, cursor))
    }

    // ------------------------------------------------------------------
    // User playlists
    // ------------------------------------------------------------------

    /// Create (or fetch) a named playlist without touching an existing row's
    /// timestamp. Callers that need duplicate detection should query
    /// [`LibraryDb::playlist_by_name`] first.
    pub fn create_playlist(&self, name: &str) -> Result<i64, CoreError> {
        let now = now_millis();
        self.conn.execute(
            "INSERT INTO playlists (name, updated_at) VALUES (?1, ?2)
             ON CONFLICT(name) DO NOTHING",
            params![name, now],
        )?;
        let id = self.conn.query_row(
            "SELECT id FROM playlists WHERE name = ?1",
            params![name],
            |row| row.get(0),
        )?;
        Ok(id)
    }

    /// Look up a playlist by exact name (including the internal saved queue).
    pub fn playlist_by_name(&self, name: &str) -> Result<Option<PlaylistRecord>, CoreError> {
        Ok(self
            .conn
            .query_row(
                r#"
                SELECT p.id, p.name, p.updated_at, COUNT(i.id)
                FROM playlists p
                LEFT JOIN playlist_items i ON i.playlist_id = p.id
                WHERE p.name = ?1
                GROUP BY p.id
                "#,
                params![name],
                |row| {
                    Ok(PlaylistRecord {
                        id: row.get(0)?,
                        name: row.get(1)?,
                        updated_at: row.get(2)?,
                        item_count: row.get::<_, i64>(3)?.max(0) as u32,
                    })
                },
            )
            .optional()?)
    }

    /// List user playlists (excluding the internal saved queue).
    pub fn list_playlists(&self) -> Result<Vec<PlaylistRecord>, CoreError> {
        let mut stmt = self.conn.prepare(
            r#"
            SELECT p.id, p.name, p.updated_at, COUNT(i.id)
            FROM playlists p
            LEFT JOIN playlist_items i ON i.playlist_id = p.id
            WHERE p.name <> ?1
            GROUP BY p.id
            ORDER BY p.updated_at DESC, p.id DESC
            "#,
        )?;
        let rows = stmt.query_map(params![SAVED_QUEUE_NAME], |row| {
            Ok(PlaylistRecord {
                id: row.get(0)?,
                name: row.get(1)?,
                updated_at: row.get(2)?,
                item_count: row.get::<_, i64>(3)?.max(0) as u32,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Append an item to a playlist.
    pub fn add_playlist_item(
        &self,
        playlist_id: i64,
        item: &PlaylistItem,
    ) -> Result<(), CoreError> {
        let next_position: i64 = self.conn.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM playlist_items WHERE playlist_id = ?1",
            params![playlist_id],
            |row| row.get(0),
        )?;
        self.conn.execute(
            "INSERT INTO playlist_items (
                playlist_id, position, uri, title, duration_secs, start_secs, end_secs
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![
                playlist_id,
                next_position,
                item.source.storage_uri(),
                item.title,
                item.duration_secs,
                item.start_secs,
                item.end_secs
            ],
        )?;
        self.conn.execute(
            "UPDATE playlists SET updated_at = MAX(?1, updated_at + 1) WHERE id = ?2",
            params![now_millis(), playlist_id],
        )?;
        Ok(())
    }

    /// Load the items of a user playlist in order.
    pub fn playlist_items(&self, playlist_id: i64) -> Result<Vec<PlaylistItem>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT uri, title, duration_secs, start_secs, end_secs FROM playlist_items
             WHERE playlist_id = ?1 ORDER BY position ASC, id ASC",
        )?;
        let items = stmt
            .query_map(params![playlist_id], |row| {
                let uri: String = row.get(0)?;
                Ok(PlaylistItem {
                    source: MediaSource::from_storage_uri(&uri),
                    title: row.get(1)?,
                    duration_secs: row.get(2)?,
                    start_secs: row.get(3)?,
                    end_secs: row.get(4)?,
                })
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(items)
    }

    /// Rename a user playlist. Rejects empty/whitespace names and the reserved
    /// saved-queue name.
    pub fn rename_playlist(&self, playlist_id: i64, new_name: &str) -> Result<bool, CoreError> {
        let new_name = new_name.trim();
        if new_name.is_empty() || new_name == SAVED_QUEUE_NAME {
            return Ok(false);
        }
        let changed = self.conn.execute(
            "UPDATE playlists SET name = ?1, updated_at = MAX(?2, updated_at + 1)
             WHERE id = ?3 AND name <> ?4",
            params![new_name, now_millis(), playlist_id, SAVED_QUEUE_NAME],
        )?;
        Ok(changed > 0)
    }

    /// Transactionally replace all entries of a playlist and bump its timestamp.
    pub fn replace_playlist_items(
        &mut self,
        playlist_id: i64,
        items: &[PlaylistItem],
    ) -> Result<(), CoreError> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM playlist_items WHERE playlist_id = ?1",
            params![playlist_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO playlist_items (
                    playlist_id, position, uri, title, duration_secs, start_secs, end_secs
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )?;
            for (position, item) in items.iter().enumerate() {
                stmt.execute(params![
                    playlist_id,
                    position as i64,
                    item.source.storage_uri(),
                    item.title,
                    item.duration_secs,
                    item.start_secs,
                    item.end_secs
                ])?;
            }
        }
        tx.execute(
            "UPDATE playlists SET updated_at = MAX(?1, updated_at + 1) WHERE id = ?2",
            params![now_millis(), playlist_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Remove the item at `position` and compact the remaining positions.
    pub fn remove_playlist_item(
        &self,
        playlist_id: i64,
        position: usize,
    ) -> Result<bool, CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        let target_id: Option<i64> = tx
            .query_row(
                "SELECT id FROM playlist_items
                 WHERE playlist_id = ?1 AND position = ?2
                 ORDER BY id LIMIT 1",
                params![playlist_id, position as i64],
                |row| row.get(0),
            )
            .optional()?;
        let Some(target_id) = target_id else {
            return Ok(false);
        };
        tx.execute(
            "DELETE FROM playlist_items WHERE id = ?1",
            params![target_id],
        )?;
        let remaining: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT id FROM playlist_items
                 WHERE playlist_id = ?1 ORDER BY position ASC, id ASC",
            )?;
            let rows = stmt.query_map(params![playlist_id], |row| row.get(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        {
            let mut stmt = tx.prepare("UPDATE playlist_items SET position = ?1 WHERE id = ?2")?;
            for (position, id) in remaining.iter().enumerate() {
                stmt.execute(params![position as i64, id])?;
            }
        }
        tx.execute(
            "UPDATE playlists SET updated_at = MAX(?1, updated_at + 1) WHERE id = ?2",
            params![now_millis(), playlist_id],
        )?;
        tx.commit()?;
        Ok(true)
    }

    /// Delete a user playlist (the reserved saved queue cannot be deleted).
    pub fn delete_playlist(&self, playlist_id: i64) -> Result<bool, CoreError> {
        let changed = self.conn.execute(
            "DELETE FROM playlists WHERE id = ?1 AND name <> ?2",
            params![playlist_id, SAVED_QUEUE_NAME],
        )?;
        Ok(changed > 0)
    }

    // ------------------------------------------------------------------
    // Timestamp bookmarks
    // ------------------------------------------------------------------

    /// Add a timestamp bookmark for `uri` and return the inserted row.
    pub fn add_bookmark(
        &self,
        uri: &str,
        position_secs: f64,
        label: &str,
    ) -> Result<Bookmark, CoreError> {
        self.add_segment_bookmark(uri, position_secs, None, label, "")
    }

    // --- Subtitle Study Tools ---
    /// Add a point or named segment bookmark with optional note.
    pub fn add_segment_bookmark(
        &self,
        uri: &str,
        position_secs: f64,
        end_secs: Option<f64>,
        label: &str,
        note: &str,
    ) -> Result<Bookmark, CoreError> {
        let position = if position_secs.is_finite() {
            position_secs.max(0.0)
        } else {
            0.0
        };
        let end = end_secs.filter(|value| value.is_finite()).map(|value| {
            let end = value.max(0.0);
            if end < position { position } else { end }
        });
        let now = now_millis();
        self.conn.execute(
            "INSERT INTO bookmarks (uri, position_secs, label, created_at, end_secs, note)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![uri, position, label, now, end, note],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(Bookmark {
            id,
            uri: uri.to_string(),
            position_secs: position,
            label: label.to_string(),
            created_at: now,
            end_secs: end,
            note: note.to_string(),
        })
    }

    /// List bookmarks for `uri`, ordered by timestamp then insertion order.
    pub fn list_bookmarks(&self, uri: &str) -> Result<Vec<Bookmark>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT id, uri, position_secs, label, created_at, end_secs, note
             FROM bookmarks WHERE uri = ?1
             ORDER BY position_secs ASC, id ASC",
        )?;
        let rows = stmt.query_map(params![uri], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                uri: row.get(1)?,
                position_secs: row.get(2)?,
                label: row.get(3)?,
                created_at: row.get(4)?,
                end_secs: row.get(5)?,
                note: row.get(6)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Change the label of an existing bookmark.
    pub fn rename_bookmark(&self, id: i64, label: &str) -> Result<(), CoreError> {
        self.conn.execute(
            "UPDATE bookmarks SET label = ?1 WHERE id = ?2",
            params![label, id],
        )?;
        Ok(())
    }

    /// Change the note of an existing bookmark.
    pub fn set_bookmark_note(&self, id: i64, note: &str) -> Result<(), CoreError> {
        let updated = self.conn.execute(
            "UPDATE bookmarks SET note = ?1 WHERE id = ?2",
            params![note, id],
        )?;
        if updated == 0 {
            return Err(CoreError::InvalidInput(format!("bookmark {id} not found")));
        }
        Ok(())
    }

    /// Change both the label and note of an existing bookmark atomically.
    pub fn update_bookmark(&self, id: i64, label: &str, note: &str) -> Result<(), CoreError> {
        let updated = self.conn.execute(
            "UPDATE bookmarks SET label = ?1, note = ?2 WHERE id = ?3",
            params![label, note, id],
        )?;
        if updated == 0 {
            return Err(CoreError::InvalidInput(format!("bookmark {id} not found")));
        }
        Ok(())
    }

    /// Delete a bookmark by id.
    pub fn delete_bookmark(&self, id: i64) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Remove all bookmarks associated with `uri`.
    pub fn clear_bookmarks(&self, uri: &str) -> Result<(), CoreError> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE uri = ?1", params![uri])?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // Custom media tags & watched state (Library Watch, Grid, Gestures & Tray)
    // ------------------------------------------------------------------

    /// Add a custom tag to `uri`. Returns `true` when a new tag row was added.
    pub fn add_tag(&self, uri: &str, tag: &str) -> Result<bool, CoreError> {
        let uri = uri.trim();
        let tag = normalize_media_tag(tag);
        if uri.is_empty() || tag.is_empty() {
            return Ok(false);
        }
        let changed = self.conn.execute(
            "INSERT OR IGNORE INTO media_tags (uri, tag, created_at) VALUES (?1, ?2, ?3)",
            params![uri, tag, now_millis()],
        )?;
        Ok(changed > 0)
    }

    /// Remove a custom tag from `uri`. Returns `true` when a row was removed.
    pub fn remove_tag(&self, uri: &str, tag: &str) -> Result<bool, CoreError> {
        let uri = uri.trim();
        let tag = normalize_media_tag(tag);
        if uri.is_empty() || tag.is_empty() {
            return Ok(false);
        }
        let changed = self.conn.execute(
            "DELETE FROM media_tags WHERE uri = ?1 AND tag = ?2",
            params![uri, tag],
        )?;
        Ok(changed > 0)
    }

    /// List all distinct tags, alphabetically.
    pub fn list_tags(&self) -> Result<Vec<String>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT tag FROM media_tags ORDER BY unicode_lower(tag) ASC, tag ASC",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// List tags attached to a specific media URI.
    pub fn tags_for_uri(&self, uri: &str) -> Result<Vec<String>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT tag FROM media_tags WHERE uri = ?1 ORDER BY unicode_lower(tag) ASC, tag ASC",
        )?;
        let rows = stmt.query_map(params![uri], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Map every tagged URI to its sorted tag list (for grid rendering).
    pub fn all_media_tags(&self) -> Result<HashMap<String, Vec<String>>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT uri, tag FROM media_tags ORDER BY uri ASC, unicode_lower(tag) ASC, tag ASC",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?;
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for row in rows {
            let (uri, tag) = row?;
            map.entry(uri).or_default().push(tag);
        }
        Ok(map)
    }

    /// List indexed library items carrying `tag`.
    pub fn library_items_by_tag(&self, tag: &str) -> Result<Vec<LibraryItem>, CoreError> {
        let tag = normalize_media_tag(tag);
        if tag.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(
            r#"
            SELECT DISTINCT i.id, i.folder_id, i.uri, i.title, i.artist, i.album,
                   i.media_kind, i.duration_secs, i.file_size, i.modified_at,
                   i.scanned_at, i.video_width, i.video_height
            FROM library_items i
            INNER JOIN media_tags t ON t.uri = i.uri
            WHERE unicode_lower(t.tag) = unicode_lower(?1)
            ORDER BY unicode_lower(i.title) ASC, i.id ASC
            "#,
        )?;
        let rows = stmt.query_map(params![tag], |row| {
            let media_kind: String = row.get(6)?;
            let file_size: Option<i64> = row.get(8)?;
            let video_width: Option<i64> = row.get(11)?;
            let video_height: Option<i64> = row.get(12)?;
            Ok(LibraryItem {
                id: row.get(0)?,
                folder_id: row.get(1)?,
                uri: row.get(2)?,
                title: row.get(3)?,
                artist: row.get(4)?,
                album: row.get(5)?,
                media_kind: MediaKind::from_db_str(&media_kind),
                duration_secs: row.get(7)?,
                video_width: video_width.and_then(|value| u32::try_from(value).ok()),
                video_height: video_height.and_then(|value| u32::try_from(value).ok()),
                file_size: file_size.and_then(|value| u64::try_from(value).ok()),
                modified_at: row.get(9)?,
                scanned_at: row.get(10)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// True when `uri` has been marked watched or watched to at least 90% in
    /// playback history.
    pub fn is_watched(&self, uri: &str) -> Result<bool, CoreError> {
        let watched: Option<i64> = self
            .conn
            .query_row(
                "SELECT CASE                  WHEN watched <> 0 THEN 1                  WHEN duration_secs > 0.0 \
                   AND last_position_secs / duration_secs >= 0.9 THEN 1                  ELSE 0 END                  FROM playback_history WHERE uri = ?1",
                params![uri],
                |row| row.get(0),
            )
            .optional()?;
        Ok(watched.is_some_and(|value| value != 0))
    }

    /// URIs marked watched or whose playback history progress is at least 90%.
    pub fn watched_uris(&self) -> Result<HashSet<String>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT uri FROM playback_history \
             WHERE watched <> 0 \
                OR (duration_secs > 0.0 AND last_position_secs > 0.0 \
                    AND (last_position_secs / duration_secs) >= 0.9)",
        )?;
        let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
        Ok(rows.collect::<Result<HashSet<_>, _>>()?)
    }

    /// Progress fractions (`0.0..=1.0`) for any media with playback history.
    pub fn playback_progress_by_uri(&self) -> Result<HashMap<String, f32>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT uri, CASE WHEN duration_secs > 0.0 \
             THEN MIN(1.0, MAX(0.0, last_position_secs / duration_secs)) ELSE 0.0 END \
             FROM playback_history",
        )?;
        let rows = stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, f64>(1)?))
        })?;
        let mut map = HashMap::new();
        for row in rows {
            let (uri, progress) = row?;
            if progress.is_finite() && progress > 0.0 {
                map.insert(uri, progress.clamp(0.0, 1.0) as f32);
            }
        }
        Ok(map)
    }

    // ------------------------------------------------------------------
    // Local media library
    // ------------------------------------------------------------------

    fn folder_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<LibraryFolder> {
        Ok(LibraryFolder {
            id: row.get(0)?,
            path: row.get(1)?,
            added_at: row.get(2)?,
            last_scanned_at: row.get(3)?,
            item_count: row.get::<_, i64>(4)?.max(0) as u32,
        })
    }

    const FOLDER_SELECT: &'static str = r#"
        SELECT f.id, f.path, f.added_at, f.last_scanned_at,
               (SELECT COUNT(*)
                FROM library_folder_items fi
                INNER JOIN library_items i ON i.id = fi.item_id
                WHERE fi.folder_id = f.id)
        FROM library_folders f
    "#;

    /// Add a monitored folder (or return the existing row for `path`).
    pub fn add_library_folder(&self, path: &str) -> Result<LibraryFolder, CoreError> {
        let path = path.trim();
        if path.is_empty() {
            return Err(CoreError::InvalidInput(
                "library folder path cannot be empty".to_string(),
            ));
        }
        let now = now_millis();
        self.conn.execute(
            "INSERT INTO library_folders (path, added_at) VALUES (?1, ?2)
             ON CONFLICT(path) DO NOTHING",
            params![path, now],
        )?;
        let folder = self.conn.query_row(
            &format!("{} WHERE f.path = ?1", Self::FOLDER_SELECT),
            params![path],
            Self::folder_from_row,
        )?;
        Ok(folder)
    }

    /// Remove a monitored folder and its memberships. Items still covered by
    /// another monitored folder remain indexed (reassigned to a remaining
    /// owner); items covered only by this folder are deleted.
    pub fn remove_library_folder(&self, id: i64) -> Result<bool, CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM library_folders WHERE id = ?1",
                params![id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Ok(false);
        }
        let item_ids: Vec<i64> = {
            let mut stmt =
                tx.prepare("SELECT item_id FROM library_folder_items WHERE folder_id = ?1")?;
            let rows = stmt.query_map(params![id], |row| row.get(0))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for item_id in item_ids {
            tx.execute(
                "DELETE FROM library_folder_items WHERE folder_id = ?1 AND item_id = ?2",
                params![id, item_id],
            )?;
            let next_owner: Option<i64> = tx.query_row(
                "SELECT MIN(folder_id) FROM library_folder_items WHERE item_id = ?1",
                params![item_id],
                |row| row.get(0),
            )?;
            match next_owner {
                Some(owner) => {
                    tx.execute(
                        "UPDATE library_items SET folder_id = ?1
                         WHERE id = ?2 AND folder_id = ?3",
                        params![owner, item_id, id],
                    )?;
                }
                None => {
                    tx.execute("DELETE FROM library_items WHERE id = ?1", params![item_id])?;
                }
            }
        }
        let changed = tx.execute("DELETE FROM library_folders WHERE id = ?1", params![id])?;
        tx.commit()?;
        Ok(changed > 0)
    }

    /// List all monitored folders with their item counts.
    pub fn list_library_folders(&self) -> Result<Vec<LibraryFolder>, CoreError> {
        let mut stmt = self.conn.prepare(&format!(
            "{} ORDER BY f.added_at ASC, f.id ASC",
            Self::FOLDER_SELECT
        ))?;
        let rows = stmt.query_map([], Self::folder_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Fetch the stored size/modified fingerprints for a folder's items
    /// (including items shared with nested or overlapping roots).
    pub fn folder_fingerprints(
        &self,
        folder_id: i64,
    ) -> Result<HashMap<String, ExistingMediaFingerprint>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT i.uri, i.file_size, i.modified_at
             FROM library_items i
             INNER JOIN library_folder_items fi ON fi.item_id = i.id
             WHERE fi.folder_id = ?1",
        )?;
        let rows = stmt.query_map(params![folder_id], |row| {
            let uri: String = row.get(0)?;
            let file_size: Option<i64> = row.get(1)?;
            let modified_at: Option<i64> = row.get(2)?;
            Ok((
                uri,
                ExistingMediaFingerprint {
                    file_size: file_size.and_then(|value| u64::try_from(value).ok()),
                    modified_at,
                },
            ))
        })?;
        let mut map = HashMap::new();
        for row in rows {
            let (uri, fingerprint) = row?;
            map.insert(uri, fingerprint);
        }
        Ok(map)
    }

    /// Transactionally upsert scanned items for a folder, add its folder
    /// membership, remove entries that disappeared from this folder (deleting
    /// only items no longer covered by any root) and update
    /// `last_scanned_at`.
    pub fn sync_folder_items(
        &self,
        folder_id: i64,
        items: &[ScannedMediaItem],
    ) -> Result<(), CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT id FROM library_folders WHERE id = ?1",
                params![folder_id],
                |row| row.get(0),
            )
            .optional()?;
        if exists.is_none() {
            return Err(CoreError::InvalidInput(format!(
                "library folder {folder_id} does not exist"
            )));
        }
        let now = now_millis();
        {
            let mut upsert = tx.prepare(
                r#"
                INSERT INTO library_items (
                    folder_id, uri, title, artist, album, media_kind,
                    duration_secs, file_size, modified_at, scanned_at, added_at
                )
                VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                ON CONFLICT(uri) DO UPDATE SET
                    title = CASE WHEN excluded.title <> '' THEN excluded.title ELSE library_items.title END,
                    artist = CASE WHEN excluded.title <> '' THEN excluded.artist ELSE library_items.artist END,
                    album = CASE WHEN excluded.title <> '' THEN excluded.album ELSE library_items.album END,
                    duration_secs = CASE
                        WHEN excluded.title = '' THEN library_items.duration_secs
                        WHEN excluded.duration_secs IS NOT NULL THEN excluded.duration_secs
                        WHEN library_items.media_kind = 'video' THEN library_items.duration_secs
                        ELSE excluded.duration_secs
                    END,
                    file_size = excluded.file_size,
                    modified_at = excluded.modified_at,
                    scanned_at = excluded.scanned_at
                "#,
            )?;
            let mut select_id = tx.prepare("SELECT id FROM library_items WHERE uri = ?1")?;
            let mut add_membership = tx.prepare(
                "INSERT OR IGNORE INTO library_folder_items (folder_id, item_id)
                 VALUES (?1, ?2)",
            )?;
            for item in items {
                upsert.execute(params![
                    folder_id,
                    item.uri,
                    item.title,
                    item.artist,
                    item.album,
                    item.media_kind.as_str(),
                    item.duration_secs,
                    item.file_size.map(|value| value as i64),
                    item.modified_at,
                    now,
                    now
                ])?;
                let item_id: i64 = select_id.query_row(params![item.uri], |row| row.get(0))?;
                add_membership.execute(params![folder_id, item_id])?;
            }
        }
        let incoming: HashSet<&str> = items.iter().map(|item| item.uri.as_str()).collect();
        let existing: Vec<(i64, String)> = {
            let mut stmt = tx.prepare(
                "SELECT i.id, i.uri
                 FROM library_items i
                 INNER JOIN library_folder_items fi ON fi.item_id = i.id
                 WHERE fi.folder_id = ?1",
            )?;
            let rows = stmt.query_map(params![folder_id], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        for (item_id, uri) in existing {
            if incoming.contains(uri.as_str()) {
                continue;
            }
            tx.execute(
                "DELETE FROM library_folder_items WHERE folder_id = ?1 AND item_id = ?2",
                params![folder_id, item_id],
            )?;
            let next_owner: Option<i64> = tx.query_row(
                "SELECT MIN(folder_id) FROM library_folder_items WHERE item_id = ?1",
                params![item_id],
                |row| row.get(0),
            )?;
            match next_owner {
                Some(owner) => {
                    tx.execute(
                        "UPDATE library_items SET folder_id = ?1
                         WHERE id = ?2 AND folder_id = ?3",
                        params![owner, item_id, folder_id],
                    )?;
                }
                None => {
                    tx.execute("DELETE FROM library_items WHERE id = ?1", params![item_id])?;
                }
            }
        }
        tx.execute(
            "UPDATE library_folders SET last_scanned_at = ?1 WHERE id = ?2",
            params![now, folder_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// List indexed library items, optionally filtered by kind and search query,
    /// sorted by title ascending.
    pub fn list_library_items(
        &self,
        kind_filter: Option<MediaKind>,
        query: &str,
        limit: usize,
    ) -> Result<Vec<LibraryItem>, CoreError> {
        self.list_library_items_sorted(kind_filter, query, LibrarySortBy::TitleAsc, limit)
    }

    /// List indexed library items with an explicit allowlisted sort order.
    pub fn list_library_items_sorted(
        &self,
        kind_filter: Option<MediaKind>,
        query: &str,
        sort_by: LibrarySortBy,
        limit: usize,
    ) -> Result<Vec<LibraryItem>, CoreError> {
        self.list_library_items_filtered(kind_filter, query, sort_by, None, None, 0..limit)
    }

    /// List indexed library items with watched-state and tag filters applied
    /// in SQL before `LIMIT`/`OFFSET`, allowing callers to page past any fixed
    /// UI page size without losing rows hidden behind the first page.
    ///
    /// `watched_filter`: `None` = all, `Some(true)` = watched, `Some(false)` =
    /// unwatched. The page is a zero-based, half-open range of matching rows.
    pub fn list_library_items_filtered(
        &self,
        kind_filter: Option<MediaKind>,
        query: &str,
        sort_by: LibrarySortBy,
        watched_filter: Option<bool>,
        tag: Option<&str>,
        page: std::ops::Range<usize>,
    ) -> Result<Vec<LibraryItem>, CoreError> {
        let offset = page.start;
        let limit = page.len();
        if limit == 0 {
            return Ok(Vec::new());
        }
        let mut sql = String::from(
            "SELECT i.id, i.folder_id, i.uri, i.title, i.artist, i.album, i.media_kind, \
             i.duration_secs, i.file_size, i.modified_at, i.scanned_at, \
             i.video_width, i.video_height \
             FROM library_items i WHERE 1 = 1",
        );
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        if !push_library_item_filters(
            &mut sql,
            &mut values,
            kind_filter,
            query,
            watched_filter,
            tag,
        ) {
            return Ok(Vec::new());
        }
        sql.push_str(" ORDER BY ");
        sql.push_str(sort_by.order_by_clause());
        sql.push_str(" LIMIT ? OFFSET ?");
        let sql_limit = if limit > i64::MAX as usize {
            -1
        } else {
            limit as i64
        };
        let sql_offset = i64::try_from(offset).unwrap_or(i64::MAX);
        values.push(rusqlite::types::Value::Integer(sql_limit));
        values.push(rusqlite::types::Value::Integer(sql_offset));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values.iter()), |row| {
            let media_kind: String = row.get(6)?;
            let file_size: Option<i64> = row.get(8)?;
            let video_width: Option<i64> = row.get(11)?;
            let video_height: Option<i64> = row.get(12)?;
            Ok(LibraryItem {
                id: row.get(0)?,
                folder_id: row.get(1)?,
                uri: row.get(2)?,
                title: row.get(3)?,
                artist: row.get(4)?,
                album: row.get(5)?,
                media_kind: MediaKind::from_db_str(&media_kind),
                duration_secs: row.get(7)?,
                video_width: video_width.and_then(|value| u32::try_from(value).ok()),
                video_height: video_height.and_then(|value| u32::try_from(value).ok()),
                file_size: file_size.and_then(|value| u64::try_from(value).ok()),
                modified_at: row.get(9)?,
                scanned_at: row.get(10)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Count indexed library items matching kind/query/watched/tag filters.
    pub fn count_library_items_filtered(
        &self,
        kind_filter: Option<MediaKind>,
        query: &str,
        watched_filter: Option<bool>,
        tag: Option<&str>,
    ) -> Result<usize, CoreError> {
        let mut sql = String::from("SELECT COUNT(*) FROM library_items i WHERE 1 = 1");
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        if !push_library_item_filters(
            &mut sql,
            &mut values,
            kind_filter,
            query,
            watched_filter,
            tag,
        ) {
            return Ok(0);
        }
        let count: i64 =
            self.conn
                .query_row(&sql, rusqlite::params_from_iter(values.iter()), |row| {
                    row.get(0)
                })?;
        Ok(count.max(0) as usize)
    }

    // ------------------------------------------------------------------
    // Favorites
    // ------------------------------------------------------------------

    /// True when `uri` is in the favorites table.
    pub fn is_favorite(&self, uri: &str) -> Result<bool, CoreError> {
        let found: Option<i64> = self
            .conn
            .query_row(
                "SELECT 1 FROM favorites WHERE uri = ?1",
                params![uri],
                |row| row.get(0),
            )
            .optional()?;
        Ok(found.is_some())
    }

    /// Toggle `uri` in favorites. Returns `true` when it was added.
    pub fn toggle_favorite(
        &self,
        uri: &str,
        title: &str,
        media_kind: MediaKind,
    ) -> Result<bool, CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        let exists: Option<i64> = tx
            .query_row(
                "SELECT 1 FROM favorites WHERE uri = ?1",
                params![uri],
                |row| row.get(0),
            )
            .optional()?;
        let added = if exists.is_some() {
            tx.execute("DELETE FROM favorites WHERE uri = ?1", params![uri])?;
            false
        } else {
            tx.execute(
                "INSERT INTO favorites (uri, title, media_kind, added_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![uri, title, media_kind.as_str(), now_millis()],
            )?;
            true
        };
        tx.commit()?;
        Ok(added)
    }

    /// Remove a favorite by URI.
    pub fn remove_favorite(&self, uri: &str) -> Result<bool, CoreError> {
        let changed = self
            .conn
            .execute("DELETE FROM favorites WHERE uri = ?1", params![uri])?;
        Ok(changed > 0)
    }

    /// List favorites, newest first, optionally filtered by search query.
    pub fn list_favorites(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<FavoriteEntry>, CoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let query = query.trim();
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        let mut sql =
            String::from("SELECT uri, title, media_kind, added_at FROM favorites WHERE 1 = 1");
        if !query.is_empty() {
            let pattern = format!("%{}%", escape_like(&query.to_lowercase()));
            sql.push_str(" AND (unicode_lower(title) LIKE ? ESCAPE '\\' OR unicode_lower(uri) LIKE ? ESCAPE '\\')");
            values.push(rusqlite::types::Value::Text(pattern.clone()));
            values.push(rusqlite::types::Value::Text(pattern));
        }
        sql.push_str(" ORDER BY added_at DESC, rowid DESC LIMIT ?");
        let sql_limit = if limit > i64::MAX as usize {
            -1
        } else {
            limit as i64
        };
        values.push(rusqlite::types::Value::Integer(sql_limit));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values.iter()), |row| {
            let media_kind: String = row.get(2)?;
            Ok(FavoriteEntry {
                uri: row.get(0)?,
                title: row.get(1)?,
                media_kind: MediaKind::from_db_str(&media_kind),
                added_at: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Cross-table search over library items and playback history.
    pub fn search_library_and_history(
        &self,
        query: &str,
        limit_per_group: usize,
    ) -> Result<(Vec<LibraryItem>, Vec<HistoryEntry>), CoreError> {
        let library = self.list_library_items(None, query, limit_per_group)?;
        if limit_per_group == 0 {
            return Ok((library, Vec::new()));
        }
        let mut sql = String::from(
            "SELECT uri, title, duration_secs, last_position_secs, \
             last_audio_track, last_sub_track, last_secondary_sub_track, \
             play_count, updated_at FROM playback_history WHERE 1 = 1",
        );
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        let query = query.trim();
        if !query.is_empty() {
            let pattern = format!("%{}%", escape_like(&query.to_lowercase()));
            sql.push_str(" AND (unicode_lower(title) LIKE ? ESCAPE '\\' OR unicode_lower(uri) LIKE ? ESCAPE '\\')");
            values.push(rusqlite::types::Value::Text(pattern.clone()));
            values.push(rusqlite::types::Value::Text(pattern));
        }
        sql.push_str(" ORDER BY updated_at DESC, id DESC LIMIT ?");
        values.push(rusqlite::types::Value::Integer(limit_per_group as i64));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(rusqlite::params_from_iter(values.iter()), |row| {
            Ok(HistoryEntry {
                uri: row.get(0)?,
                title: row.get(1)?,
                duration_secs: row.get(2)?,
                position_secs: row.get(3)?,
                audio_track: row.get(4)?,
                subtitle_track: row.get(5)?,
                secondary_subtitle_track: row.get(6)?,
                play_count: row.get::<_, i64>(7)?.max(0) as u32,
                updated_at: row.get(8)?,
            })
        })?;
        let history = rows.collect::<Result<Vec<_>, _>>()?;
        Ok((library, history))
    }

    // --- Dynamic smart playlists ---
    /// Return the indexed library items belonging to the dynamic smart
    /// playlist `kind`. All queries read the existing `library_items` and
    /// `playback_history` tables without any schema change.
    pub fn smart_playlist_items(
        &self,
        kind: SmartPlaylistKind,
    ) -> Result<Vec<LibraryItem>, CoreError> {
        const COLUMNS: &str = "SELECT i.id, i.folder_id, i.uri, i.title, i.artist, i.album, \
             i.media_kind, i.duration_secs, i.file_size, i.modified_at, i.scanned_at, \
             i.video_width, i.video_height FROM library_items i";
        match kind {
            SmartPlaylistKind::RecentlyAdded => {
                let sql = format!(
                    "{COLUMNS} ORDER BY COALESCE(i.added_at, i.scanned_at) DESC, i.id DESC LIMIT 50"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map([], library_item_from_row)?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            }
            SmartPlaylistKind::MostPlayed => {
                let sql = format!(
                    "{COLUMNS} INNER JOIN playback_history h ON h.uri = i.uri \
                     WHERE h.play_count > 0 \
                     ORDER BY h.play_count DESC, h.updated_at DESC, i.id DESC LIMIT 50"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map([], library_item_from_row)?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            }
            SmartPlaylistKind::UnwatchedVideos => {
                let sql = format!(
                    "{COLUMNS} WHERE i.media_kind = 'video' AND NOT EXISTS (\
                     SELECT 1 FROM playback_history h WHERE h.uri = i.uri AND \
                     (h.watched <> 0 OR (h.duration_secs > 0.0 AND h.last_position_secs > 0.0 \
                     AND (h.last_position_secs / h.duration_secs) >= 0.9))) \
                     ORDER BY COALESCE(i.added_at, i.scanned_at) DESC, i.id DESC LIMIT 100"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map([], library_item_from_row)?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            }
            SmartPlaylistKind::InProgress => {
                // Keep the SQL predicate in lockstep with `recent_in_progress`
                // and `resume_decision`; only indexed library items are returned.
                let sql = format!(
                    "{COLUMNS} INNER JOIN playback_history h ON h.uri = i.uri \
                     WHERE h.last_position_secs >= ?1 AND h.last_position_secs <= ?2 \
                     AND (h.duration_secs <= 0.0 \
                     OR h.last_position_secs <= h.duration_secs - ?3) \
                     ORDER BY h.updated_at DESC, h.id DESC LIMIT 100"
                );
                let mut stmt = self.conn.prepare(&sql)?;
                let rows = stmt.query_map(
                    params![
                        crate::state::RESUME_MIN_SECS,
                        f64::MAX,
                        crate::state::RESUME_END_MARGIN_SECS
                    ],
                    library_item_from_row,
                )?;
                Ok(rows.collect::<Result<Vec<_>, _>>()?)
            }
        }
    }

    // --- Custom smart playlists (schema v10, extended in v11/v12) ---

    fn custom_smart_playlist_folders(&self, playlist_id: i64) -> Result<Vec<i64>, CoreError> {
        self.custom_smart_playlist_folders_for(&self.conn, playlist_id)
    }

    fn custom_smart_playlist_folders_for(
        &self,
        conn: &Connection,
        playlist_id: i64,
    ) -> Result<Vec<i64>, CoreError> {
        let mut stmt = conn.prepare(
            "SELECT folder_id FROM custom_smart_playlist_folders \
             WHERE playlist_id = ?1 ORDER BY folder_id ASC",
        )?;
        let rows = stmt.query_map(params![playlist_id], |row| row.get(0))?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    fn custom_smart_playlist_folder_map(&self) -> Result<HashMap<i64, Vec<i64>>, CoreError> {
        let mut stmt = self.conn.prepare(
            "SELECT playlist_id, folder_id FROM custom_smart_playlist_folders \
             ORDER BY playlist_id ASC, folder_id ASC",
        )?;
        let rows = stmt.query_map([], |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)))?;
        let mut map: HashMap<i64, Vec<i64>> = HashMap::new();
        for row in rows {
            let (playlist_id, folder_id) = row?;
            map.entry(playlist_id).or_default().push(folder_id);
        }
        Ok(map)
    }

    fn replace_custom_smart_playlist_folders(
        conn: &Connection,
        playlist_id: i64,
        folder_ids: &[i64],
    ) -> Result<(), CoreError> {
        conn.execute(
            "DELETE FROM custom_smart_playlist_folders WHERE playlist_id = ?1",
            params![playlist_id],
        )?;
        let mut insert = conn.prepare(
            "INSERT OR IGNORE INTO custom_smart_playlist_folders (playlist_id, folder_id) \
             VALUES (?1, ?2)",
        )?;
        for folder_id in normalized_folder_ids(folder_ids) {
            insert.execute(params![playlist_id, folder_id])?;
        }
        Ok(())
    }

    /// Create a custom smart playlist after validating and normalizing its
    /// rule. Duplicate names (including SQL metacharacters) are stored and
    /// compared as plain parameters.
    pub fn create_custom_smart_playlist(
        &self,
        draft: &CustomSmartPlaylistDraft,
    ) -> Result<CustomSmartPlaylist, CoreError> {
        let draft = draft.normalized()?;
        let tx = self.conn.unchecked_transaction()?;
        let duplicate: Option<i64> = tx
            .query_row(
                "SELECT id FROM custom_smart_playlists WHERE name = ?1",
                params![draft.name],
                |row| row.get(0),
            )
            .optional()?;
        if duplicate.is_some() {
            return Err(CoreError::InvalidInput(format!(
                "smart playlist already exists: {}",
                draft.name
            )));
        }
        let now = now_millis();
        tx.execute(
            "INSERT INTO custom_smart_playlists (
                name, media_kind, search_query, watched, min_play_count,
                sort, item_limit, tag, min_duration_secs, max_duration_secs,
                added_within_days, resume, excluded_tags, require_all_tags,
                folder_scope, created_at, updated_at
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17)",
            params![
                draft.name,
                draft.media_kind.as_str(),
                draft.query,
                draft.watched.as_str(),
                draft.min_play_count.map(i64::from),
                draft.sort.as_str(),
                i64::from(draft.limit),
                draft.tag,
                draft.min_duration_secs.map(i64::from),
                draft.max_duration_secs.map(i64::from),
                draft.added_within_days.map(i64::from),
                draft.resume.as_str(),
                draft.excluded_tags,
                i64::from(draft.require_all_tags),
                draft.folder_scope.as_str(),
                now,
                now
            ],
        )?;
        let id = tx.last_insert_rowid();
        Self::replace_custom_smart_playlist_folders(&tx, id, &draft.folder_ids)?;
        tx.commit()?;
        Ok(CustomSmartPlaylist {
            id,
            name: draft.name,
            media_kind: draft.media_kind,
            query: draft.query,
            tag: draft.tag,
            excluded_tags: draft.excluded_tags,
            require_all_tags: draft.require_all_tags,
            watched: draft.watched,
            resume: draft.resume,
            min_play_count: draft.min_play_count,
            min_duration_secs: draft.min_duration_secs,
            max_duration_secs: draft.max_duration_secs,
            added_within_days: draft.added_within_days,
            sort: draft.sort,
            limit: draft.limit,
            folder_ids: draft.folder_ids,
            folder_scope: draft.folder_scope,
            created_at: now,
            updated_at: now,
        })
    }

    /// List custom smart playlists, most recently updated first.
    pub fn list_custom_smart_playlists(&self) -> Result<Vec<CustomSmartPlaylist>, CoreError> {
        let sql = format!(
            "SELECT {CUSTOM_SMART_PLAYLIST_COLUMNS} FROM custom_smart_playlists \
             ORDER BY updated_at DESC, id DESC"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], custom_smart_playlist_from_row)?;
        let mut rules = rows.collect::<Result<Vec<_>, _>>()?;
        let mut folders = self.custom_smart_playlist_folder_map()?;
        for rule in &mut rules {
            rule.folder_ids = folders.remove(&rule.id).unwrap_or_default();
        }
        Ok(rules)
    }

    /// Look up a custom smart playlist by exact name.
    pub fn custom_smart_playlist_by_name(
        &self,
        name: &str,
    ) -> Result<Option<CustomSmartPlaylist>, CoreError> {
        let sql = format!(
            "SELECT {CUSTOM_SMART_PLAYLIST_COLUMNS} FROM custom_smart_playlists WHERE name = ?1"
        );
        let mut rule = self
            .conn
            .query_row(&sql, params![name], custom_smart_playlist_from_row)
            .optional()?;
        if let Some(rule) = &mut rule {
            rule.folder_ids = self.custom_smart_playlist_folders(rule.id)?;
        }
        Ok(rule)
    }

    /// Look up a custom smart playlist by id.
    pub fn custom_smart_playlist(&self, id: i64) -> Result<Option<CustomSmartPlaylist>, CoreError> {
        let sql = format!(
            "SELECT {CUSTOM_SMART_PLAYLIST_COLUMNS} FROM custom_smart_playlists WHERE id = ?1"
        );
        let mut rule = self
            .conn
            .query_row(&sql, params![id], custom_smart_playlist_from_row)
            .optional()?;
        if let Some(rule) = &mut rule {
            rule.folder_ids = self.custom_smart_playlist_folders(rule.id)?;
        }
        Ok(rule)
    }

    /// Update a custom smart playlist rule. Returns `false` when no row has
    /// the given id; rejects empty names, invalid limits, invalid ranges and
    /// duplicate names.
    pub fn update_custom_smart_playlist(
        &self,
        id: i64,
        draft: &CustomSmartPlaylistDraft,
    ) -> Result<bool, CoreError> {
        let draft = draft.normalized()?;
        let tx = self.conn.unchecked_transaction()?;
        let duplicate: Option<i64> = tx
            .query_row(
                "SELECT id FROM custom_smart_playlists WHERE name = ?1 AND id <> ?2",
                params![draft.name, id],
                |row| row.get(0),
            )
            .optional()?;
        if duplicate.is_some() {
            return Err(CoreError::InvalidInput(format!(
                "smart playlist already exists: {}",
                draft.name
            )));
        }
        let changed = tx.execute(
            "UPDATE custom_smart_playlists SET name = ?1, media_kind = ?2, \
             search_query = ?3, watched = ?4, min_play_count = ?5, sort = ?6, \
             item_limit = ?7, tag = ?8, min_duration_secs = ?9, \
             max_duration_secs = ?10, added_within_days = ?11, resume = ?12, \
             excluded_tags = ?13, require_all_tags = ?14, folder_scope = ?15, \
             updated_at = MAX(?16, updated_at + 1) WHERE id = ?17",
            params![
                draft.name,
                draft.media_kind.as_str(),
                draft.query,
                draft.watched.as_str(),
                draft.min_play_count.map(i64::from),
                draft.sort.as_str(),
                i64::from(draft.limit),
                draft.tag,
                draft.min_duration_secs.map(i64::from),
                draft.max_duration_secs.map(i64::from),
                draft.added_within_days.map(i64::from),
                draft.resume.as_str(),
                draft.excluded_tags,
                i64::from(draft.require_all_tags),
                draft.folder_scope.as_str(),
                now_millis(),
                id
            ],
        )?;
        if changed > 0 {
            Self::replace_custom_smart_playlist_folders(&tx, id, &draft.folder_ids)?;
        }
        tx.commit()?;
        Ok(changed > 0)
    }

    /// Delete a custom smart playlist by id.
    pub fn delete_custom_smart_playlist(&self, id: i64) -> Result<bool, CoreError> {
        let tx = self.conn.unchecked_transaction()?;
        tx.execute(
            "DELETE FROM custom_smart_playlist_folders WHERE playlist_id = ?1",
            params![id],
        )?;
        let changed = tx.execute(
            "DELETE FROM custom_smart_playlists WHERE id = ?1",
            params![id],
        )?;
        tx.commit()?;
        Ok(changed > 0)
    }

    /// Evaluate the stored rule for custom smart playlist `id` against the
    /// indexed library and playback history. Unknown ids return an empty list.
    pub fn custom_smart_playlist_items(&self, id: i64) -> Result<Vec<LibraryItem>, CoreError> {
        let Some(rule) = self.custom_smart_playlist(id)? else {
            return Ok(Vec::new());
        };
        self.query_custom_smart_playlist(&rule)
    }

    /// Evaluate a draft rule without persisting it (used by the editor's
    /// match preview). Unknown ids are not required.
    pub fn preview_custom_smart_playlist(
        &self,
        draft: &CustomSmartPlaylistDraft,
    ) -> Result<Vec<LibraryItem>, CoreError> {
        let draft = draft.normalized()?;
        let rule = CustomSmartPlaylist {
            id: 0,
            name: draft.name,
            media_kind: draft.media_kind,
            query: draft.query,
            tag: draft.tag,
            excluded_tags: draft.excluded_tags,
            require_all_tags: draft.require_all_tags,
            watched: draft.watched,
            resume: draft.resume,
            min_play_count: draft.min_play_count,
            min_duration_secs: draft.min_duration_secs,
            max_duration_secs: draft.max_duration_secs,
            added_within_days: draft.added_within_days,
            sort: draft.sort,
            limit: draft.limit,
            folder_ids: draft.folder_ids,
            folder_scope: draft.folder_scope,
            created_at: 0,
            updated_at: 0,
        };
        self.query_custom_smart_playlist(&rule)
    }

    /// Evaluate a custom smart playlist rule using parameterized filters and
    /// an allowlisted `ORDER BY` clause. Query text matches title, artist,
    /// album and URI with `%`, `_` and `\` escaped as literals.
    pub fn query_custom_smart_playlist(
        &self,
        rule: &CustomSmartPlaylist,
    ) -> Result<Vec<LibraryItem>, CoreError> {
        let limit = rule.limit.clamp(
            CUSTOM_SMART_PLAYLIST_MIN_LIMIT,
            CUSTOM_SMART_PLAYLIST_MAX_LIMIT,
        );
        let mut sql = String::from(
            "SELECT i.id, i.folder_id, i.uri, i.title, i.artist, i.album, \
             i.media_kind, i.duration_secs, i.file_size, i.modified_at, i.scanned_at, \
             i.video_width, i.video_height \
             FROM library_items i \
             LEFT JOIN playback_history h ON h.uri = i.uri WHERE 1 = 1",
        );
        let mut values: Vec<rusqlite::types::Value> = Vec::new();
        match rule.media_kind {
            SmartPlaylistMediaKind::Any => {}
            SmartPlaylistMediaKind::Video => {
                sql.push_str(" AND i.media_kind = ?");
                values.push(rusqlite::types::Value::Text("video".to_string()));
            }
            SmartPlaylistMediaKind::Audio => {
                sql.push_str(" AND i.media_kind = ?");
                values.push(rusqlite::types::Value::Text("audio".to_string()));
            }
        }
        let query = rule.query.trim();
        if !query.is_empty() {
            let pattern = format!("%{}%", escape_like(&query.to_lowercase()));
            sql.push_str(
                " AND (unicode_lower(i.title) LIKE ? ESCAPE '\\' \
                 OR unicode_lower(COALESCE(i.artist, '')) LIKE ? ESCAPE '\\' \
                 OR unicode_lower(COALESCE(i.album, '')) LIKE ? ESCAPE '\\' \
                 OR unicode_lower(i.uri) LIKE ? ESCAPE '\\')",
            );
            for _ in 0..4 {
                values.push(rusqlite::types::Value::Text(pattern.clone()));
            }
        }
        let tags = parse_media_tag_list(&rule.tag);
        if !tags.is_empty() {
            if rule.require_all_tags {
                for tag in tags {
                    sql.push_str(
                        " AND EXISTS (SELECT 1 FROM media_tags mt WHERE mt.uri = i.uri \
                         AND unicode_lower(mt.tag) = unicode_lower(?))",
                    );
                    values.push(rusqlite::types::Value::Text(tag));
                }
            } else {
                sql.push_str(" AND EXISTS (SELECT 1 FROM media_tags mt WHERE mt.uri = i.uri AND (");
                for (index, tag) in tags.into_iter().enumerate() {
                    if index > 0 {
                        sql.push_str(" OR ");
                    }
                    sql.push_str("unicode_lower(mt.tag) = unicode_lower(?)");
                    values.push(rusqlite::types::Value::Text(tag));
                }
                sql.push_str("))");
            }
        }
        let excluded_tags = parse_media_tag_list(&rule.excluded_tags);
        if !excluded_tags.is_empty() {
            sql.push_str(" AND NOT EXISTS (SELECT 1 FROM media_tags mt WHERE mt.uri = i.uri AND (");
            for (index, tag) in excluded_tags.into_iter().enumerate() {
                if index > 0 {
                    sql.push_str(" OR ");
                }
                sql.push_str("unicode_lower(mt.tag) = unicode_lower(?)");
                values.push(rusqlite::types::Value::Text(tag));
            }
            sql.push_str("))");
        }
        let folder_ids = normalized_folder_ids(&rule.folder_ids);
        if !folder_ids.is_empty() {
            match rule.folder_scope {
                SmartPlaylistFolderScope::Any => {
                    sql.push_str(
                        " AND EXISTS (SELECT 1 FROM library_folder_items fi \
                         WHERE fi.item_id = i.id AND fi.folder_id IN (",
                    );
                    for (index, folder_id) in folder_ids.into_iter().enumerate() {
                        if index > 0 {
                            sql.push(',');
                        }
                        sql.push('?');
                        values.push(rusqlite::types::Value::Integer(folder_id));
                    }
                    sql.push_str("))");
                }
                SmartPlaylistFolderScope::All => {
                    for folder_id in folder_ids {
                        sql.push_str(
                            " AND EXISTS (SELECT 1 FROM library_folder_items fi \
                             WHERE fi.item_id = i.id AND fi.folder_id = ?)",
                        );
                        values.push(rusqlite::types::Value::Integer(folder_id));
                    }
                }
            }
        }
        const WATCHED_EXISTS: &str = "EXISTS (SELECT 1 FROM playback_history hw \
            WHERE hw.uri = i.uri AND (hw.watched <> 0 OR (hw.duration_secs > 0.0 \
            AND hw.last_position_secs > 0.0 \
            AND (hw.last_position_secs / hw.duration_secs) >= 0.9)))";
        match rule.watched {
            SmartPlaylistWatched::Any => {}
            SmartPlaylistWatched::Watched => {
                sql.push_str(" AND ");
                sql.push_str(WATCHED_EXISTS);
            }
            SmartPlaylistWatched::Unwatched => {
                sql.push_str(" AND NOT ");
                sql.push_str(WATCHED_EXISTS);
            }
        }
        if let Some(min_play_count) = rule.min_play_count {
            sql.push_str(" AND COALESCE(h.play_count, 0) >= ?");
            values.push(rusqlite::types::Value::Integer(i64::from(min_play_count)));
        }
        if let Some(min_duration_secs) = rule.min_duration_secs {
            sql.push_str(" AND i.duration_secs IS NOT NULL AND i.duration_secs >= ?");
            values.push(rusqlite::types::Value::Integer(i64::from(
                min_duration_secs,
            )));
        }
        if let Some(max_duration_secs) = rule.max_duration_secs {
            sql.push_str(" AND i.duration_secs IS NOT NULL AND i.duration_secs <= ?");
            values.push(rusqlite::types::Value::Integer(i64::from(
                max_duration_secs,
            )));
        }
        // Keep the SQL predicate in lockstep with `recent_in_progress` and
        // `resume_decision`; only indexed library items are returned.
        const IN_PROGRESS_EXISTS: &str = "EXISTS (SELECT 1 FROM playback_history hr \
            WHERE hr.uri = i.uri AND hr.last_position_secs >= ? \
            AND hr.last_position_secs <= ? \
            AND (hr.duration_secs <= 0.0 \
            OR hr.last_position_secs <= hr.duration_secs - ?))";
        if rule.resume != SmartPlaylistResume::Any {
            sql.push_str(" AND ");
            if rule.resume == SmartPlaylistResume::NotInProgress {
                sql.push_str("NOT ");
            }
            sql.push_str(IN_PROGRESS_EXISTS);
            values.push(rusqlite::types::Value::Real(crate::state::RESUME_MIN_SECS));
            values.push(rusqlite::types::Value::Real(f64::MAX));
            values.push(rusqlite::types::Value::Real(
                crate::state::RESUME_END_MARGIN_SECS,
            ));
        }
        if let Some(added_within_days) = rule.added_within_days {
            let window_ms = i64::from(added_within_days).saturating_mul(86_400_000);
            let cutoff = now_millis().saturating_sub(window_ms);
            sql.push_str(" AND COALESCE(i.added_at, i.scanned_at) >= ?");
            values.push(rusqlite::types::Value::Integer(cutoff));
        }
        sql.push_str(" ORDER BY ");
        sql.push_str(rule.sort.order_by_clause());
        sql.push_str(" LIMIT ?");
        values.push(rusqlite::types::Value::Integer(i64::from(limit)));
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(
            rusqlite::params_from_iter(values.iter()),
            library_item_from_row,
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    // --- Profiles & Workflow ---
    /// Recent history entries that have a resumable position according to
    /// [`crate::state::resume_decision`], newest first, capped at `limit`.
    pub fn recent_in_progress(&self, limit: usize) -> Result<Vec<HistoryEntry>, CoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        // Keep the SQL predicate in lockstep with `resume_decision`:
        // finite position >= RESUME_MIN_SECS; unknown duration (<= 0) resumes
        // from any valid position, otherwise the position must be at least
        // RESUME_END_MARGIN_SECS before the end.
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let mut stmt = self.conn.prepare(
            r#"
            SELECT uri, title, duration_secs, last_position_secs,
                   last_audio_track, last_sub_track, last_secondary_sub_track,
                   play_count, updated_at
            FROM playback_history
            WHERE last_position_secs >= ?1
              AND last_position_secs <= ?2
              AND (
                  duration_secs <= 0.0
                  OR last_position_secs <= duration_secs - ?3
              )
            ORDER BY updated_at DESC, id DESC
            LIMIT ?4
            "#,
        )?;
        let rows = stmt.query_map(
            params![
                crate::state::RESUME_MIN_SECS,
                f64::MAX,
                crate::state::RESUME_END_MARGIN_SECS,
                limit
            ],
            |row| {
                Ok(HistoryEntry {
                    uri: row.get(0)?,
                    title: row.get(1)?,
                    duration_secs: row.get(2)?,
                    position_secs: row.get(3)?,
                    audio_track: row.get(4)?,
                    subtitle_track: row.get(5)?,
                    secondary_subtitle_track: row.get(6)?,
                    play_count: row.get::<_, i64>(7)?.max(0) as u32,
                    updated_at: row.get(8)?,
                })
            },
        )?;
        let entries = rows.collect::<Result<Vec<_>, _>>()?;
        Ok(entries)
    }
}

const CUSTOM_SMART_PLAYLIST_COLUMNS: &str = "id, name, media_kind, search_query, watched, min_play_count, sort, item_limit, \
     tag, min_duration_secs, max_duration_secs, added_within_days, resume, \
     created_at, updated_at, excluded_tags, require_all_tags, folder_scope";

fn custom_smart_playlist_from_row(
    row: &rusqlite::Row<'_>,
) -> rusqlite::Result<CustomSmartPlaylist> {
    let media_kind: String = row.get(2)?;
    let watched: String = row.get(4)?;
    let min_play_count: Option<i64> = row.get(5)?;
    let sort: String = row.get(6)?;
    let item_limit: i64 = row.get(7)?;
    let min_duration_secs: Option<i64> = row.get(9)?;
    let max_duration_secs: Option<i64> = row.get(10)?;
    let added_within_days: Option<i64> = row.get(11)?;
    let resume: String = row.get(12)?;
    let excluded_tags: String = row.get(15)?;
    let require_all_tags: i64 = row.get(16)?;
    let folder_scope: String = row.get(17)?;
    Ok(CustomSmartPlaylist {
        id: row.get(0)?,
        name: row.get(1)?,
        media_kind: SmartPlaylistMediaKind::from_db_str(&media_kind),
        query: row.get(3)?,
        tag: row.get(8)?,
        excluded_tags,
        require_all_tags: require_all_tags != 0,
        watched: SmartPlaylistWatched::from_db_str(&watched),
        resume: SmartPlaylistResume::from_db_str(&resume),
        min_play_count: min_play_count.and_then(|value| u32::try_from(value).ok()),
        min_duration_secs: min_duration_secs.and_then(|value| u32::try_from(value).ok()),
        max_duration_secs: max_duration_secs.and_then(|value| u32::try_from(value).ok()),
        added_within_days: added_within_days.and_then(|value| u32::try_from(value).ok()),
        sort: SmartPlaylistSort::from_db_str(&sort),
        limit: u32::try_from(item_limit)
            .unwrap_or(CUSTOM_SMART_PLAYLIST_DEFAULT_LIMIT)
            .clamp(
                CUSTOM_SMART_PLAYLIST_MIN_LIMIT,
                CUSTOM_SMART_PLAYLIST_MAX_LIMIT,
            ),
        folder_ids: Vec::new(),
        folder_scope: SmartPlaylistFolderScope::from_db_str(&folder_scope),
        created_at: row.get(13)?,
        updated_at: row.get(14)?,
    })
}

fn library_item_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<LibraryItem> {
    let media_kind: String = row.get(6)?;
    let file_size: Option<i64> = row.get(8)?;
    let video_width: Option<i64> = row.get(11)?;
    let video_height: Option<i64> = row.get(12)?;
    Ok(LibraryItem {
        id: row.get(0)?,
        folder_id: row.get(1)?,
        uri: row.get(2)?,
        title: row.get(3)?,
        artist: row.get(4)?,
        album: row.get(5)?,
        media_kind: MediaKind::from_db_str(&media_kind),
        duration_secs: row.get(7)?,
        video_width: video_width.and_then(|value| u32::try_from(value).ok()),
        video_height: video_height.and_then(|value| u32::try_from(value).ok()),
        file_size: file_size.and_then(|value| u64::try_from(value).ok()),
        modified_at: row.get(9)?,
        scanned_at: row.get(10)?,
    })
}

fn push_library_item_filters(
    sql: &mut String,
    values: &mut Vec<rusqlite::types::Value>,
    kind_filter: Option<MediaKind>,
    query: &str,
    watched_filter: Option<bool>,
    tag: Option<&str>,
) -> bool {
    if let Some(tag) = tag {
        let tag = normalize_media_tag(tag);
        if tag.is_empty() {
            return false;
        }
        sql.push_str(
            " AND EXISTS (SELECT 1 FROM media_tags t WHERE t.uri = i.uri \
             AND unicode_lower(t.tag) = unicode_lower(?))",
        );
        values.push(rusqlite::types::Value::Text(tag));
    }
    if let Some(kind) = kind_filter {
        sql.push_str(" AND i.media_kind = ?");
        values.push(rusqlite::types::Value::Text(kind.as_str().to_string()));
    }
    let query = query.trim();
    if !query.is_empty() {
        let pattern = format!("%{}%", escape_like(&query.to_lowercase()));
        sql.push_str(
            " AND (unicode_lower(i.title) LIKE ? ESCAPE '\\' \
            OR unicode_lower(COALESCE(i.artist, '')) LIKE ? ESCAPE '\\' \
            OR unicode_lower(COALESCE(i.album, '')) LIKE ? ESCAPE '\\' \
            OR unicode_lower(i.uri) LIKE ? ESCAPE '\\')",
        );
        for _ in 0..4 {
            values.push(rusqlite::types::Value::Text(pattern.clone()));
        }
    }
    const WATCHED_EXISTS: &str = "EXISTS (SELECT 1 FROM playback_history h \
        WHERE h.uri = i.uri AND (h.watched <> 0 OR (h.duration_secs > 0.0 \
        AND h.last_position_secs > 0.0 AND (h.last_position_secs / h.duration_secs) >= 0.9)))";
    match watched_filter {
        Some(true) => {
            sql.push_str(" AND ");
            sql.push_str(WATCHED_EXISTS);
        }
        Some(false) => {
            sql.push_str(" AND NOT ");
            sql.push_str(WATCHED_EXISTS);
        }
        None => {}
    }
    true
}

fn escape_like(value: &str) -> String {
    value
        .replace('\\', "\\\\")
        .replace('%', "\\%")
        .replace('_', "\\_")
}

// --- Audio Visuals, Tags & Groups ---

/// A grouped view of indexed audio library items (by artist or album).
#[derive(Debug, Clone, PartialEq)]
pub struct AudioLibraryGroup {
    pub name: String,
    /// Secondary detail (albums for an artist group, artists for an album
    /// group), or an empty string when no secondary tags are present.
    pub subtitle: String,
    pub item_count: usize,
    pub total_duration_secs: f64,
    pub items: Vec<LibraryItem>,
}

fn group_key_text<'a>(value: Option<&'a str>, unknown_label: &'a str) -> &'a str {
    value
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or(unknown_label)
}

fn join_distinct_tags<'a>(values: impl Iterator<Item = Option<&'a str>>) -> String {
    let mut tags: Vec<&str> = values
        .filter_map(|value| value.map(str::trim).filter(|text| !text.is_empty()))
        .collect();
    tags.sort_by_key(|tag| tag.to_lowercase());
    tags.dedup_by(|a, b| a.eq_ignore_ascii_case(b));
    tags.join(" · ")
}

fn group_audio_library(
    items: &[LibraryItem],
    unknown_label: &str,
    by_artist: bool,
) -> Vec<AudioLibraryGroup> {
    let unknown = {
        let trimmed = unknown_label.trim();
        if trimmed.is_empty() {
            if by_artist {
                "Unknown Artist"
            } else {
                "Unknown Album"
            }
        } else {
            trimmed
        }
    };
    let mut groups: Vec<AudioLibraryGroup> = Vec::new();
    let mut key_to_index: HashMap<String, usize> = HashMap::new();

    for item in items
        .iter()
        .filter(|item| item.media_kind == MediaKind::Audio)
    {
        let key = if by_artist {
            group_key_text(item.artist.as_deref(), unknown)
        } else {
            group_key_text(item.album.as_deref(), unknown)
        };
        let lookup_key = key.to_lowercase();
        let index = if let Some(&index) = key_to_index.get(&lookup_key) {
            index
        } else {
            let index = groups.len();
            key_to_index.insert(lookup_key, index);
            groups.push(AudioLibraryGroup {
                name: key.to_string(),
                subtitle: String::new(),
                item_count: 0,
                total_duration_secs: 0.0,
                items: Vec::new(),
            });
            index
        };
        groups[index].items.push(item.clone());
    }

    let is_unknown = |name: &str| name.eq_ignore_ascii_case(unknown);
    for group in &mut groups {
        group.items.sort_by(|a, b| {
            let a_title = a.title.to_lowercase();
            let b_title = b.title.to_lowercase();
            a_title.cmp(&b_title).then_with(|| a.id.cmp(&b.id))
        });
        group.subtitle = if by_artist {
            join_distinct_tags(group.items.iter().map(|item| item.album.as_deref()))
        } else {
            join_distinct_tags(group.items.iter().map(|item| item.artist.as_deref()))
        };
        group.item_count = group.items.len();
        group.total_duration_secs = group
            .items
            .iter()
            .filter_map(|item| item.duration_secs)
            .filter(|duration| duration.is_finite() && *duration > 0.0)
            .sum();
    }

    groups.sort_by(|a, b| {
        let a_unknown = is_unknown(&a.name);
        let b_unknown = is_unknown(&b.name);
        a_unknown
            .cmp(&b_unknown)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
            .then_with(|| a.name.cmp(&b.name))
    });
    groups
}

/// Group indexed audio library items by artist. Missing artist tags are
/// collected in the localized `unknown_label` group, which sorts last.
pub fn group_audio_by_artist(items: &[LibraryItem], unknown_label: &str) -> Vec<AudioLibraryGroup> {
    group_audio_library(items, unknown_label, true)
}

/// Group indexed audio library items by album. Missing album tags are
/// collected in the localized `unknown_label` group, which sorts last.
pub fn group_audio_by_album(items: &[LibraryItem], unknown_label: &str) -> Vec<AudioLibraryGroup> {
    group_audio_library(items, unknown_label, false)
}

/// Keyset cursor for bounded traversal of missing video metadata rows in the
/// same order as [`LibraryDb::library_items_missing_video_metadata_after`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VideoMetadataProbeCursor {
    /// `0` when duration is missing/non-positive, `1` otherwise.
    pub duration_priority: u8,
    pub scanned_at: i64,
    pub id: i64,
}

impl VideoMetadataProbeCursor {
    /// Cursor positioned immediately after `item` in metadata-probe order.
    pub fn after(item: &LibraryItem) -> Self {
        let duration_priority = u8::from(item.duration_secs.is_some_and(|duration| duration > 0.0));
        Self {
            duration_priority,
            scanned_at: item.scanned_at,
            id: item.id,
        }
    }
}

/// Result of persisting probed video metadata with a freshness guard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VideoMetadataUpdateOutcome {
    /// The matching row matched `expected_modified_at` and was updated.
    Updated,
    /// The matching row is still current but already held the same values.
    Unchanged,
    /// The row was removed or its `modified_at` changed while probing.
    Stale,
}

impl LibraryDb {
    /// List local video library items whose duration or video dimensions are
    /// still missing, ordered with missing durations first for background
    /// metadata probing. URIs containing `://` are treated as remote and
    /// skipped.
    pub fn library_items_missing_video_metadata(
        &self,
        limit: usize,
    ) -> Result<Vec<LibraryItem>, CoreError> {
        self.library_items_missing_video_metadata_after(limit, None)
    }

    /// Bounded keyset page of missing-metadata local videos after `cursor`.
    /// Traversing with [`VideoMetadataProbeCursor::after`] advances past an
    /// arbitrarily large first batch of corrupt/unsupported files without
    /// increasing the per-query limit.
    pub fn library_items_missing_video_metadata_after(
        &self,
        limit: usize,
        cursor: Option<VideoMetadataProbeCursor>,
    ) -> Result<Vec<LibraryItem>, CoreError> {
        if limit == 0 {
            return Ok(Vec::new());
        }
        let sql_limit = if limit > i64::MAX as usize {
            -1
        } else {
            limit as i64
        };
        let cursor_priority: Option<i64> = cursor.map(|value| i64::from(value.duration_priority));
        let cursor_scanned_at: Option<i64> = cursor.map(|value| value.scanned_at);
        let cursor_id: Option<i64> = cursor.map(|value| value.id);
        let mut stmt = self.conn.prepare(
            r#"
            SELECT i.id, i.folder_id, i.uri, i.title, i.artist, i.album, i.media_kind,
                   i.duration_secs, i.file_size, i.modified_at, i.scanned_at,
                   i.video_width, i.video_height
            FROM library_items i
            WHERE i.media_kind = 'video'
              AND instr(i.uri, '://') = 0
              AND (
                  i.duration_secs IS NULL OR i.duration_secs <= 0.0
                  OR i.video_width IS NULL OR i.video_width <= 0
                  OR i.video_height IS NULL OR i.video_height <= 0
              )
              AND (
                  ?2 IS NULL
                  OR CASE WHEN i.duration_secs IS NULL OR i.duration_secs <= 0.0 THEN 0 ELSE 1 END > ?2
                  OR (
                      CASE WHEN i.duration_secs IS NULL OR i.duration_secs <= 0.0 THEN 0 ELSE 1 END = ?2
                      AND (
                          i.scanned_at > ?3
                          OR (i.scanned_at = ?3 AND i.id > ?4)
                      )
                  )
              )
            ORDER BY
                CASE WHEN i.duration_secs IS NULL OR i.duration_secs <= 0.0 THEN 0 ELSE 1 END ASC,
                i.scanned_at ASC,
                i.id ASC
            LIMIT ?1
            "#,
        )?;
        let rows = stmt.query_map(
            params![sql_limit, cursor_priority, cursor_scanned_at, cursor_id],
            |row| {
                let media_kind: String = row.get(6)?;
                let file_size: Option<i64> = row.get(8)?;
                let video_width: Option<i64> = row.get(11)?;
                let video_height: Option<i64> = row.get(12)?;
                Ok(LibraryItem {
                    id: row.get(0)?,
                    folder_id: row.get(1)?,
                    uri: row.get(2)?,
                    title: row.get(3)?,
                    artist: row.get(4)?,
                    album: row.get(5)?,
                    media_kind: MediaKind::from_db_str(&media_kind),
                    duration_secs: row.get(7)?,
                    video_width: video_width.and_then(|value| u32::try_from(value).ok()),
                    video_height: video_height.and_then(|value| u32::try_from(value).ok()),
                    file_size: file_size.and_then(|value| u64::try_from(value).ok()),
                    modified_at: row.get(9)?,
                    scanned_at: row.get(10)?,
                })
            },
        )?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    /// Persist probed or live-playback video duration and dimensions for an
    /// indexed library item. `None` fields are left unchanged (preserving
    /// previously stored values); non-positive or non-finite inputs are
    /// ignored like `None`. Returns true when a matching row changed.
    pub fn update_video_metadata(
        &self,
        uri: &str,
        duration_secs: Option<f64>,
        video_width: Option<u32>,
        video_height: Option<u32>,
    ) -> Result<bool, CoreError> {
        let duration = duration_secs.filter(|value| value.is_finite() && *value > 0.0);
        let width = video_width.filter(|value| *value > 0).map(i64::from);
        let height = video_height.filter(|value| *value > 0).map(i64::from);
        if duration.is_none() && width.is_none() && height.is_none() {
            return Ok(false);
        }
        let changed = self.conn.execute(
            r#"
            UPDATE library_items
            SET duration_secs = COALESCE(?2, duration_secs),
                video_width = COALESCE(?3, video_width),
                video_height = COALESCE(?4, video_height)
            WHERE uri = ?1
              AND (
                  (?2 IS NOT NULL AND duration_secs IS NOT ?2)
                  OR (?3 IS NOT NULL AND video_width IS NOT ?3)
                  OR (?4 IS NOT NULL AND video_height IS NOT ?4)
              )
            "#,
            params![uri, duration, width, height],
        )?;
        Ok(changed > 0)
    }

    /// Persist probed video metadata only while the row still matches the
    /// `modified_at` observed when the probe was queued, preventing a probe of
    /// a replaced file from overwriting the new file's metadata.
    pub fn update_video_metadata_if_modified(
        &self,
        uri: &str,
        expected_modified_at: Option<i64>,
        duration_secs: Option<f64>,
        video_width: Option<u32>,
        video_height: Option<u32>,
    ) -> Result<VideoMetadataUpdateOutcome, CoreError> {
        let duration = duration_secs.filter(|value| value.is_finite() && *value > 0.0);
        let width = video_width.filter(|value| *value > 0).map(i64::from);
        let height = video_height.filter(|value| *value > 0).map(i64::from);
        if duration.is_none() && width.is_none() && height.is_none() {
            return Ok(VideoMetadataUpdateOutcome::Unchanged);
        }
        let changed = self.conn.execute(
            r#"
            UPDATE library_items
            SET duration_secs = COALESCE(?2, duration_secs),
                video_width = COALESCE(?3, video_width),
                video_height = COALESCE(?4, video_height)
            WHERE uri = ?1
              AND modified_at IS ?5
              AND (
                  (?2 IS NOT NULL AND duration_secs IS NOT ?2)
                  OR (?3 IS NOT NULL AND video_width IS NOT ?3)
                  OR (?4 IS NOT NULL AND video_height IS NOT ?4)
              )
            "#,
            params![uri, duration, width, height, expected_modified_at],
        )?;
        if changed > 0 {
            return Ok(VideoMetadataUpdateOutcome::Updated);
        }
        let current: Option<Option<i64>> = self
            .conn
            .query_row(
                "SELECT modified_at FROM library_items WHERE uri = ?1",
                params![uri],
                |row| row.get(0),
            )
            .optional()?;
        match current {
            Some(modified_at) if modified_at == expected_modified_at => {
                Ok(VideoMetadataUpdateOutcome::Unchanged)
            }
            _ => Ok(VideoMetadataUpdateOutcome::Stale),
        }
    }

    /// Update the cached title/artist/album of an indexed library item after
    /// editing its embedded tags. Returns true when a matching row existed.
    pub fn update_library_item_metadata(
        &self,
        uri: &str,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
    ) -> Result<bool, CoreError> {
        let clean = |value: Option<&str>| {
            value
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
        };
        let artist = clean(artist);
        let album = clean(album);
        let changed = self.conn.execute(
            "UPDATE library_items SET title = ?2, artist = ?3, album = ?4 WHERE uri = ?1",
            params![uri, title, artist, album],
        )?;
        Ok(changed > 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_database_has_no_history_or_queue() {
        let db = LibraryDb::open_in_memory().unwrap();
        assert!(db.history(10).unwrap().is_empty());
        assert!(db.get_resume("/nope").unwrap().is_none());
        let (items, cursor) = db.load_queue().unwrap();
        assert!(items.is_empty());
        assert_eq!(cursor, None);
        assert!(db.list_playlists().unwrap().is_empty());
    }

    #[test]
    fn record_play_increments_count_and_preserves_position() {
        let db = LibraryDb::open_in_memory().unwrap();
        db.record_play("/a.mp4", "a.mp4", 120.0).unwrap();
        db.save_position("/a.mp4", "a.mp4", 42.5, 120.0, Some(2), Some(5), Some(1))
            .unwrap();
        db.record_play("/a.mp4", "a.mp4", 120.0).unwrap();

        let entry = db.get_resume("/a.mp4").unwrap().unwrap();
        assert_eq!(entry.title, "a.mp4");
        assert_eq!(entry.duration_secs, 120.0);
        assert_eq!(entry.position_secs, 42.5);
        assert_eq!(entry.audio_track, Some(2));
        assert_eq!(entry.subtitle_track, Some(5));
        assert_eq!(entry.secondary_subtitle_track, Some(1));

        let history = db.history(10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].play_count, 2);
        assert_eq!(history[0].position_secs, 42.5);
        assert!((history[0].progress() - 0.354).abs() < 0.01);
    }

    #[test]
    fn save_position_creates_row_when_missing_and_switching_clears_tracks() {
        let db = LibraryDb::open_in_memory().unwrap();
        db.save_position("/b.mkv", "b.mkv", 10.0, 300.0, Some(1), None, None)
            .unwrap();
        let entry = db.get_resume("/b.mkv").unwrap().unwrap();
        assert_eq!(entry.position_secs, 10.0);
        assert_eq!(entry.audio_track, Some(1));
        assert_eq!(entry.subtitle_track, None);

        db.save_position("/b.mkv", "b.mkv", 15.0, 300.0, Some(2), Some(3), None)
            .unwrap();
        let entry = db.get_resume("/b.mkv").unwrap().unwrap();
        assert_eq!(entry.audio_track, Some(2));
        assert_eq!(entry.subtitle_track, Some(3));
        // Duration is retained if a later tick reports an unknown duration.
        db.save_position("/b.mkv", "b.mkv", 20.0, 0.0, Some(2), Some(3), None)
            .unwrap();
        let entry = db.get_resume("/b.mkv").unwrap().unwrap();
        assert_eq!(entry.duration_secs, 300.0);
        assert_eq!(entry.position_secs, 20.0);
    }

    #[test]
    fn history_orders_most_recent_first_and_supports_limits() {
        let db = LibraryDb::open_in_memory().unwrap();
        db.record_play("/first.mp4", "first.mp4", 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        db.record_play("/second.mp4", "second.mp4", 90.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        db.record_play("/third.mp4", "third.mp4", 30.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(3));
        // Replaying the oldest entry moves it back to the top.
        db.record_play("/first.mp4", "first.mp4", 60.0).unwrap();

        let titles: Vec<String> = db
            .history(10)
            .unwrap()
            .into_iter()
            .map(|entry| entry.title)
            .collect();
        assert_eq!(titles, vec!["first.mp4", "third.mp4", "second.mp4"]);
        assert_eq!(db.history(2).unwrap().len(), 2);

        assert!(db.delete_history("/third.mp4").unwrap());
        assert!(!db.delete_history("/third.mp4").unwrap());
        assert_eq!(db.history(10).unwrap().len(), 2);
        db.clear_history().unwrap();
        assert!(db.history(10).unwrap().is_empty());
    }

    #[test]
    fn history_entries_round_trip_sources() {
        let db = LibraryDb::open_in_memory().unwrap();
        db.record_play("/media/film.mkv", "film.mkv", 100.0)
            .unwrap();
        db.record_play("https://example.com/live.m3u8", "live.m3u8", 0.0)
            .unwrap();
        let history = db.history(10).unwrap();
        let sources: Vec<MediaSource> = history.iter().map(HistoryEntry::source).collect();
        assert!(sources.contains(&MediaSource::LocalPath("/media/film.mkv".into())));
        assert!(sources.contains(&MediaSource::Uri("https://example.com/live.m3u8".into())));
        // Unknown durations never divide by zero.
        assert_eq!(history[0].progress(), 0.0);
    }

    #[test]
    fn queue_save_and_restore_round_trip() {
        let mut db = LibraryDb::open_in_memory().unwrap();
        let items = vec![
            PlaylistItem::with_title(MediaSource::LocalPath("/media/a.mp4".into()), "a.mp4"),
            PlaylistItem::with_title(
                MediaSource::Uri("https://example.com/b.m3u8".into()),
                "b.m3u8",
            ),
        ];
        db.save_queue(&items, Some(1)).unwrap();
        let (loaded, cursor) = db.load_queue().unwrap();
        assert_eq!(loaded.len(), 2);
        assert_eq!(
            loaded[0].source,
            MediaSource::LocalPath("/media/a.mp4".into())
        );
        assert_eq!(
            loaded[1].source,
            MediaSource::Uri("https://example.com/b.m3u8".into())
        );
        assert_eq!(loaded[1].title, "b.m3u8");
        assert_eq!(cursor, Some(1));

        // Saving a new queue replaces the old one completely.
        db.save_queue(&items[..1], Some(0)).unwrap();
        let (loaded, cursor) = db.load_queue().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(cursor, Some(0));

        // Empty queue clears the cursor and items.
        db.save_queue(&[], None).unwrap();
        let (loaded, cursor) = db.load_queue().unwrap();
        assert!(loaded.is_empty());
        assert_eq!(cursor, None);
    }

    #[test]
    fn saved_queue_does_not_leak_into_user_playlists() {
        let mut db = LibraryDb::open_in_memory().unwrap();
        db.save_queue(
            &[PlaylistItem::new(MediaSource::LocalPath("/a.mp4".into()))],
            Some(0),
        )
        .unwrap();
        let id = db.create_playlist("Favorites").unwrap();
        db.add_playlist_item(
            id,
            &PlaylistItem::new(MediaSource::LocalPath("/fav.flac".into())),
        )
        .unwrap();
        db.add_playlist_item(
            id,
            &PlaylistItem::new(MediaSource::LocalPath("/fav2.flac".into())),
        )
        .unwrap();

        let lists = db.list_playlists().unwrap();
        assert_eq!(lists.len(), 1);
        assert_eq!(lists[0].name, "Favorites");
        assert_eq!(lists[0].item_count, 2);
        let items = db.playlist_items(id).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].title, "fav.flac");
        assert_eq!(items[1].title, "fav2.flac");

        assert!(db.delete_playlist(id).unwrap());
        assert!(!db.delete_playlist(id).unwrap());
        assert!(db.list_playlists().unwrap().is_empty());
    }

    #[test]
    fn rename_replace_and_remove_playlist_items_with_reserved_protection() {
        let mut db = LibraryDb::open_in_memory().unwrap();
        let id = db.create_playlist("Road Trip").unwrap();
        let items = vec![
            PlaylistItem::with_title(MediaSource::LocalPath("/a.mp4".into()), "A"),
            PlaylistItem::with_title(MediaSource::Uri("https://x/b".into()), "B"),
            PlaylistItem::with_title(MediaSource::LocalPath("/c.mp4".into()), "C"),
        ];
        db.replace_playlist_items(id, &items).unwrap();
        let loaded = db.playlist_items(id).unwrap();
        assert_eq!(loaded.len(), 3);
        assert_eq!(loaded[1].title, "B");

        let replaced = vec![
            PlaylistItem::with_title(MediaSource::LocalPath("/x.mp4".into()), "X"),
            PlaylistItem::with_title(MediaSource::LocalPath("/y.mp4".into()), "Y"),
            PlaylistItem::with_title(MediaSource::LocalPath("/z.mp4".into()), "Z"),
        ];
        db.replace_playlist_items(id, &replaced).unwrap();
        let loaded = db.playlist_items(id).unwrap();
        assert_eq!(
            loaded.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["X", "Y", "Z"]
        );

        assert!(!db.rename_playlist(id, "   ").unwrap());
        assert!(!db.rename_playlist(id, SAVED_QUEUE_NAME).unwrap());
        assert!(db.rename_playlist(id, "  Summer Mix  ").unwrap());
        let lists = db.list_playlists().unwrap();
        assert_eq!(lists[0].name, "Summer Mix");
        assert!(!db.rename_playlist(9999, "Missing").unwrap());

        // Removing a middle entry compacts the remaining positions.
        assert!(db.remove_playlist_item(id, 1).unwrap());
        let loaded = db.playlist_items(id).unwrap();
        assert_eq!(
            loaded.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["X", "Z"]
        );
        assert!(!db.remove_playlist_item(id, 9).unwrap());
        // Appending after removal continues from compacted positions.
        db.add_playlist_item(
            id,
            &PlaylistItem::with_title(MediaSource::LocalPath("/w.mp4".into()), "W"),
        )
        .unwrap();
        let loaded = db.playlist_items(id).unwrap();
        assert_eq!(
            loaded.iter().map(|i| i.title.as_str()).collect::<Vec<_>>(),
            vec!["X", "Z", "W"]
        );

        // The reserved saved queue cannot be renamed or deleted.
        let reserved_id = db.create_playlist(SAVED_QUEUE_NAME).unwrap();
        assert!(!db.rename_playlist(reserved_id, "Hijack").unwrap());
        assert!(!db.delete_playlist(reserved_id).unwrap());
    }

    #[test]
    fn bookmarks_crud_and_ordering() {
        let db = LibraryDb::open_in_memory().unwrap();
        let first = db.add_bookmark("/movie.mkv", 90.0, "Act II").unwrap();
        let second = db.add_bookmark("/movie.mkv", 12.5, "Intro").unwrap();
        let _other = db.add_bookmark("/other.mkv", 5.0, "Other").unwrap();
        assert!(first.id > 0);
        assert_eq!(first.uri, "/movie.mkv");
        assert_eq!(first.position_secs, 90.0);
        assert_eq!(first.label, "Act II");
        assert!(first.created_at > 0);

        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed.len(), 2);
        assert_eq!(listed[0].label, "Intro");
        assert_eq!(listed[1].label, "Act II");
        assert_eq!(listed[0].position_secs, 12.5);

        db.rename_bookmark(second.id, "Opening").unwrap();
        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed[0].label, "Opening");

        db.delete_bookmark(first.id).unwrap();
        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, second.id);

        db.clear_bookmarks("/movie.mkv").unwrap();
        assert!(db.list_bookmarks("/movie.mkv").unwrap().is_empty());
        assert_eq!(db.list_bookmarks("/other.mkv").unwrap().len(), 1);

        // Invalid positions are clamped to zero.
        let clamped = db.add_bookmark("/x.mp4", f64::NAN, "").unwrap();
        assert_eq!(clamped.position_secs, 0.0);
    }

    #[test]
    fn schema_v1_migrates_to_v3_preserving_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL
                );
                CREATE TABLE app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                INSERT INTO playback_history
                    (uri, title, duration_secs, last_position_secs, play_count, updated_at)
                VALUES ('/old.mp4', 'old.mp4', 100.0, 42.0, 3, 1700000000000);
                PRAGMA user_version = 1;
                COMMIT;
                "#,
            )
            .unwrap();
        }

        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let table_count: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type IN ('table') AND name IN ('bookmarks', 'library_folders', 'library_items', 'favorites')",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(table_count, 4);
        assert_eq!(db.resume_position("/old.mp4").unwrap(), Some(42.0));
        let bookmark = db.add_bookmark("/old.mp4", 20.0, "Chapter").unwrap();
        assert_eq!(bookmark.position_secs, 20.0);
        assert_eq!(db.list_bookmarks("/old.mp4").unwrap().len(), 1);

        // Reopening a v2 database is idempotent.
        drop(db);
        let db = LibraryDb::open(&path).unwrap();
        assert_eq!(db.list_bookmarks("/old.mp4").unwrap().len(), 1);
    }

    #[test]
    fn file_database_persists_across_reopen() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("library.db");
        {
            let mut db = LibraryDb::open(&path).unwrap();
            let items = vec![PlaylistItem::new(MediaSource::LocalPath("/x.mp4".into()))];
            db.save_queue(&items, Some(0)).unwrap();
            db.save_position("/x.mp4", "x.mp4", 33.0, 100.0, None, None, None)
                .unwrap();
        }
        // Reopening runs init again; migrations must be idempotent.
        let db = LibraryDb::open(&path).unwrap();
        assert_eq!(db.resume_position("/x.mp4").unwrap(), Some(33.0));
        let (items, cursor) = db.load_queue().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(cursor, Some(0));
    }
    fn scanned_item(uri: &str, title: &str, kind: MediaKind) -> ScannedMediaItem {
        ScannedMediaItem {
            uri: uri.to_string(),
            title: title.to_string(),
            artist: Some("Artist".into()),
            album: Some("Album".into()),
            media_kind: kind,
            duration_secs: Some(120.0),
            file_size: Some(1234),
            modified_at: Some(5678),
        }
    }

    #[test]
    fn concurrent_opens_migrate_same_database_file_safely() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        let workers = 8;
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(workers));
        let handles: Vec<_> = (0..workers)
            .map(|index| {
                let path = path.clone();
                let barrier = std::sync::Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    let db = LibraryDb::open(&path).unwrap();
                    let version: i64 = db
                        .conn
                        .query_row("PRAGMA user_version", [], |row| row.get(0))
                        .unwrap();
                    assert_eq!(version, SCHEMA_VERSION);
                    let uri = format!("/media/concurrent-{index}.mp4");
                    db.record_play(&uri, "Concurrent", 10.0).unwrap();
                    assert!(db.list_library_folders().unwrap().is_empty());
                    db
                })
            })
            .collect();
        let connections: Vec<LibraryDb> = handles
            .into_iter()
            .map(|handle| handle.join().expect("worker thread panicked"))
            .collect();

        let db = &connections[0];
        assert_eq!(db.history(100).unwrap().len(), workers);
        let folder = db.add_library_folder("/media/concurrent").unwrap();
        db.sync_folder_items(
            folder.id,
            &[scanned_item(
                "/media/concurrent/clip.mkv",
                "Clip",
                MediaKind::Video,
            )],
        )
        .unwrap();
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].item_count, 1);
        drop(connections);
    }

    #[test]
    fn schema_v2_migrates_to_v3_preserving_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL
                );
                CREATE TABLE app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                CREATE TABLE bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL,
                    position_secs REAL NOT NULL,
                    label TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL
                );
                INSERT INTO playback_history
                    (uri, title, duration_secs, last_position_secs, play_count, updated_at)
                VALUES ('/v2.mp4', 'v2.mp4', 100.0, 25.0, 2, 1700000000000);
                INSERT INTO bookmarks (uri, position_secs, label, created_at)
                VALUES ('/v2.mp4', 12.0, 'Intro', 1700000000000);
                PRAGMA user_version = 2;
                COMMIT;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(db.resume_position("/v2.mp4").unwrap(), Some(25.0));
        assert_eq!(db.list_bookmarks("/v2.mp4").unwrap().len(), 1);
        assert!(db.list_library_folders().unwrap().is_empty());
        assert!(db.list_favorites("", 10).unwrap().is_empty());
        drop(db);
        let db = LibraryDb::open(&path).unwrap();
        assert_eq!(db.resume_position("/v2.mp4").unwrap(), Some(25.0));
    }

    #[test]
    fn library_folders_sync_preserve_metadata_and_cascade() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/music").unwrap();
        assert_eq!(folder.path, "/media/music");
        assert_eq!(folder.item_count, 0);
        let same = db.add_library_folder("  /media/music  ").unwrap();
        assert_eq!(same.id, folder.id);
        assert_eq!(db.list_library_folders().unwrap().len(), 1);

        let items = vec![
            scanned_item("/media/music/a.flac", "Song A", MediaKind::Audio),
            scanned_item("/media/music/b.mp4", "Video B", MediaKind::Video),
        ];
        db.sync_folder_items(folder.id, &items).unwrap();
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders[0].item_count, 2);
        assert!(folders[0].last_scanned_at.is_some());
        let stored = db.list_library_items(None, "", 10).unwrap();
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0].title, "Song A");
        assert_eq!(stored[0].artist.as_deref(), Some("Artist"));

        // Skipped audio parse (empty title) preserves stored metadata.
        let skipped = ScannedMediaItem {
            uri: "/media/music/a.flac".into(),
            title: String::new(),
            artist: None,
            album: None,
            media_kind: MediaKind::Audio,
            duration_secs: None,
            file_size: Some(4321),
            modified_at: Some(9999),
        };
        db.sync_folder_items(folder.id, &[skipped]).unwrap();
        let stored = db.list_library_items(None, "", 10).unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].title, "Song A");
        assert_eq!(stored[0].artist.as_deref(), Some("Artist"));
        assert_eq!(stored[0].album.as_deref(), Some("Album"));
        assert_eq!(stored[0].duration_secs, Some(120.0));
        assert_eq!(stored[0].file_size, Some(4321));

        let fingerprints = db.folder_fingerprints(folder.id).unwrap();
        assert_eq!(fingerprints.len(), 1);
        assert_eq!(fingerprints["/media/music/a.flac"].file_size, Some(4321));
        assert_eq!(fingerprints["/media/music/a.flac"].modified_at, Some(9999));

        assert_eq!(
            db.list_library_items(Some(MediaKind::Audio), "song", 10)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            db.list_library_items(Some(MediaKind::Video), "song", 10)
                .unwrap()
                .len(),
            0
        );

        assert!(db.remove_library_folder(folder.id).unwrap());
        assert!(db.list_library_folders().unwrap().is_empty());
        assert!(db.list_library_items(None, "", 10).unwrap().is_empty());
        assert!(!db.remove_library_folder(folder.id).unwrap());
    }

    #[test]
    fn favorites_crud_and_cross_table_search() {
        let db = LibraryDb::open_in_memory().unwrap();
        assert!(!db.is_favorite("/a.mp3").unwrap());
        assert!(
            db.toggle_favorite("/a.mp3", "Night Drive", MediaKind::Audio)
                .unwrap()
        );
        assert!(db.is_favorite("/a.mp3").unwrap());
        assert!(
            db.toggle_favorite("/v.mp4", "Night Video", MediaKind::Video)
                .unwrap()
        );
        let favorites = db.list_favorites("night", 10).unwrap();
        assert_eq!(favorites.len(), 2);
        assert_eq!(favorites[0].title, "Night Video");
        let audio = db.list_favorites("drive", 10).unwrap();
        assert_eq!(audio.len(), 1);
        assert_eq!(audio[0].media_kind, MediaKind::Audio);
        assert!(
            !db.toggle_favorite("/a.mp3", "Night Drive", MediaKind::Audio)
                .unwrap()
        );
        assert!(!db.is_favorite("/a.mp3").unwrap());
        assert!(db.remove_favorite("/v.mp4").unwrap());
        assert!(!db.remove_favorite("/v.mp4").unwrap());
        assert!(db.list_favorites("", 10).unwrap().is_empty());

        let folder = db.add_library_folder("/media").unwrap();
        db.sync_folder_items(
            folder.id,
            &[scanned_item(
                "/media/music/night.flac",
                "Night Song",
                MediaKind::Audio,
            )],
        )
        .unwrap();
        db.record_play("/media/music/night.flac", "Night Song", 200.0)
            .unwrap();
        db.record_play("/other/day.mp4", "Day Video", 100.0)
            .unwrap();
        db.toggle_favorite("/media/music/night.flac", "Night Song", MediaKind::Audio)
            .unwrap();
        let (library, history) = db.search_library_and_history("night", 5).unwrap();
        assert_eq!(library.len(), 1);
        assert_eq!(library[0].title, "Night Song");
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].title, "Night Song");
        let (_, none) = db.search_library_and_history("zzz", 5).unwrap();
        assert!(none.is_empty());
    }

    #[test]
    fn schema_v3_migrates_to_v4_preserving_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL
                );
                CREATE TABLE app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                CREATE TABLE bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL,
                    position_secs REAL NOT NULL,
                    label TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL
                );
                CREATE TABLE library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL
                );
                CREATE TABLE favorites (
                    uri TEXT PRIMARY KEY,
                    title TEXT NOT NULL DEFAULT '',
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    added_at INTEGER NOT NULL
                );
                INSERT INTO playback_history
                    (uri, title, duration_secs, last_position_secs, play_count, updated_at)
                VALUES ('/v3.mp4', 'v3.mp4', 200.0, 45.0, 4, 1700000000000);
                PRAGMA user_version = 3;
                COMMIT;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(db.resume_position("/v3.mp4").unwrap(), Some(45.0));
        db.add_watch_time("/v3.mp4", "v3.mp4", 200.0, 120.5)
            .unwrap();
        let stats = db.playback_stats(5).unwrap();
        assert!((stats.total_watch_secs - 120.5).abs() < 1e-6);
        assert_eq!(stats.total_plays, 4);
        assert_eq!(stats.unique_items, 1);

        // Reopen is idempotent.
        drop(db);
        let db = LibraryDb::open(&path).unwrap();
        assert!((db.playback_stats(5).unwrap().total_watch_secs - 120.5).abs() < 1e-6);
    }

    #[test]
    fn watch_time_playback_stats_and_reset() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media").unwrap();
        db.sync_folder_items(
            folder.id,
            &[
                scanned_item("/media/v1.mp4", "Movie One", MediaKind::Video),
                scanned_item("/media/v2.mp4", "Movie Two", MediaKind::Video),
                scanned_item("/media/a1.flac", "Track One", MediaKind::Audio),
            ],
        )
        .unwrap();
        db.toggle_favorite("/media/v1.mp4", "Movie One", MediaKind::Video)
            .unwrap();
        db.add_bookmark("/media/v1.mp4", 30.0, "Scene").unwrap();
        db.add_bookmark("/media/v1.mp4", 90.0, "Finale").unwrap();

        db.record_play("/media/v1.mp4", "Movie One", 300.0).unwrap();
        db.record_play("/media/v1.mp4", "Movie One", 300.0).unwrap();
        db.save_position("/media/v1.mp4", "Movie One", 75.0, 300.0, None, None, None)
            .unwrap();
        db.add_watch_time("/media/v1.mp4", "Movie One", 300.0, 180.0)
            .unwrap();
        db.add_watch_time("/media/v1.mp4", "Movie One", 300.0, -5.0)
            .unwrap();
        db.add_watch_time("/media/v1.mp4", "Movie One", 300.0, f64::NAN)
            .unwrap();

        db.record_play("/media/v2.mp4", "Movie Two", 600.0).unwrap();
        db.add_watch_time("/media/v2.mp4", "Movie Two", 600.0, 420.0)
            .unwrap();

        let stats = db.playback_stats(5).unwrap();
        assert!((stats.total_watch_secs - 600.0).abs() < 1e-6);
        assert_eq!(stats.total_plays, 3);
        assert_eq!(stats.unique_items, 2);
        assert_eq!(stats.library_videos, 2);
        assert_eq!(stats.library_audios, 1);
        assert_eq!(stats.favorite_count, 1);
        assert_eq!(stats.bookmark_count, 2);
        assert_eq!(stats.top_played.len(), 2);
        assert_eq!(stats.top_played[0].uri, "/media/v2.mp4");
        assert!((stats.top_played[0].total_watch_secs - 420.0).abs() < 1e-6);
        assert_eq!(stats.top_played[1].uri, "/media/v1.mp4");
        assert_eq!(stats.top_played[1].play_count, 2);

        db.reset_watch_stats().unwrap();
        let after = db.playback_stats(5).unwrap();
        assert_eq!(after.total_watch_secs, 0.0);
        assert_eq!(after.total_plays, 0);
        assert_eq!(after.unique_items, 0);
        assert!(after.top_played.is_empty());
        // Library/favorites/bookmarks and resume position are preserved.
        assert_eq!(after.library_videos, 2);
        assert_eq!(after.favorite_count, 1);
        assert_eq!(after.bookmark_count, 2);
        assert_eq!(db.resume_position("/media/v1.mp4").unwrap(), Some(75.0));
    }
    #[test]
    fn audio_grouping_by_artist_and_album_handles_missing_tags_and_updates_library() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/groups").unwrap();
        let mut a1 = scanned_item("/media/groups/a1.flac", "Song A", MediaKind::Audio);
        a1.artist = Some("Alpha".into());
        a1.album = Some("First".into());
        a1.duration_secs = Some(100.0);
        let mut a2 = scanned_item("/media/groups/a2.flac", "Song B", MediaKind::Audio);
        a2.artist = Some(" alpha ".into());
        a2.album = Some("First".into());
        a2.duration_secs = Some(50.5);
        let mut b1 = scanned_item("/media/groups/b1.flac", "Song C", MediaKind::Audio);
        b1.artist = Some("Beta".into());
        b1.album = None;
        b1.duration_secs = None;
        let mut untagged = scanned_item("/media/groups/u.flac", "Song D", MediaKind::Audio);
        untagged.artist = Some("   ".into());
        untagged.album = None;
        untagged.duration_secs = Some(30.0);
        let video = scanned_item("/media/groups/v.mp4", "Video", MediaKind::Video);
        db.sync_folder_items(folder.id, &[a1, a2, b1, untagged, video])
            .unwrap();
        let items = db
            .list_library_items(Some(MediaKind::Audio), "", 10)
            .unwrap();

        let artists = group_audio_by_artist(&items, "Unknown Artist");
        assert_eq!(artists.len(), 3);
        assert_eq!(artists[0].name, "Alpha");
        assert_eq!(artists[0].item_count, 2);
        assert_eq!(artists[0].subtitle, "First");
        assert_eq!(artists[0].total_duration_secs, 150.5);
        assert_eq!(
            artists[0]
                .items
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Song A", "Song B"]
        );
        assert_eq!(artists[1].name, "Beta");
        assert_eq!(artists[1].subtitle, "");
        assert_eq!(artists[2].name, "Unknown Artist");
        assert_eq!(artists[2].total_duration_secs, 30.0);

        let albums = group_audio_by_album(&items, "未知专辑");
        let names: Vec<&str> = albums.iter().map(|group| group.name.as_str()).collect();
        assert_eq!(names, vec!["First", "未知专辑"]);
        assert_eq!(albums[0].item_count, 2);
        assert_eq!(albums[0].total_duration_secs, 150.5);
        assert_eq!(albums[0].subtitle, "Alpha");
        assert_eq!(albums[1].item_count, 2);
        assert_eq!(albums[1].subtitle, "Beta");

        // Tag edit updates the matching library row in place.
        let uri = "/media/groups/a1.flac";
        assert!(
            db.update_library_item_metadata(uri, "Renamed", Some("Alpha"), Some("New Album"))
                .unwrap()
        );
        assert!(
            !db.update_library_item_metadata("/missing.flac", "X", None, None)
                .unwrap()
        );
        let refreshed = db
            .list_library_items(Some(MediaKind::Audio), "renamed", 10)
            .unwrap();
        assert_eq!(refreshed.len(), 1);
        assert_eq!(refreshed[0].title, "Renamed");
        assert_eq!(refreshed[0].album.as_deref(), Some("New Album"));
    }

    #[test]
    fn list_library_items_sorted_supports_all_five_orders() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/sort").unwrap();
        let mut charlie = scanned_item("/media/sort/c.mp4", "Charlie", MediaKind::Video);
        charlie.duration_secs = Some(30.0);
        let mut alpha = scanned_item("/media/sort/a.mp4", "alpha", MediaKind::Video);
        alpha.duration_secs = Some(10.0);
        let mut bravo = scanned_item("/media/sort/b.mp4", "Bravo", MediaKind::Video);
        bravo.duration_secs = None;
        db.sync_folder_items(folder.id, &[charlie, alpha, bravo])
            .unwrap();
        db.conn
            .execute(
                "UPDATE library_items SET added_at = 200 WHERE title = 'Charlie'",
                [],
            )
            .unwrap();
        db.conn
            .execute(
                "UPDATE library_items SET added_at = 100 WHERE title = 'alpha'",
                [],
            )
            .unwrap();
        db.conn
            .execute(
                "UPDATE library_items SET added_at = 300 WHERE title = 'Bravo'",
                [],
            )
            .unwrap();

        let titles = |sort: LibrarySortBy| {
            db.list_library_items_sorted(None, "", sort, 10)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            titles(LibrarySortBy::TitleAsc),
            vec!["alpha", "Bravo", "Charlie"]
        );
        assert_eq!(
            titles(LibrarySortBy::TitleDesc),
            vec!["Charlie", "Bravo", "alpha"]
        );
        assert_eq!(
            titles(LibrarySortBy::RecentlyAdded),
            vec!["Bravo", "Charlie", "alpha"]
        );
        assert_eq!(
            titles(LibrarySortBy::DurationDesc),
            vec!["Charlie", "alpha", "Bravo"]
        );
        assert_eq!(
            titles(LibrarySortBy::DurationAsc),
            vec!["alpha", "Charlie", "Bravo"]
        );
        assert_eq!(
            db.list_library_items(None, "", 10)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>(),
            vec!["alpha", "Bravo", "Charlie"]
        );
        assert_eq!(
            db.list_library_items_sorted(Some(MediaKind::Audio), "", LibrarySortBy::TitleAsc, 10)
                .unwrap()
                .len(),
            0
        );
    }

    #[test]
    fn segment_bookmark_crud_and_note_round_trip() {
        let db = LibraryDb::open_in_memory().unwrap();
        let segment = db
            .add_segment_bookmark(
                "/movie.mkv",
                10.0,
                Some(20.5),
                "Dialogue drill",
                "Study line",
            )
            .unwrap();
        assert_eq!(segment.end_secs, Some(20.5));
        assert_eq!(segment.note, "Study line");
        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].end_secs, Some(20.5));
        assert_eq!(listed[0].note, "Study line");

        db.rename_bookmark(segment.id, "Renamed segment").unwrap();
        db.set_bookmark_note(segment.id, "Updated note").unwrap();
        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed[0].label, "Renamed segment");
        assert_eq!(listed[0].note, "Updated note");

        db.update_bookmark(segment.id, "Combined", "Combined note")
            .unwrap();
        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed[0].label, "Combined");
        assert_eq!(listed[0].note, "Combined note");

        db.set_bookmark_note(segment.id, "").unwrap();
        let listed = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(listed[0].note, "");
        db.rename_bookmark(segment.id, "Dialogue drill").unwrap();
        assert!(db.set_bookmark_note(99999, "Missing").is_err());
        assert!(db.update_bookmark(99999, "Missing", "Missing").is_err());

        // End before start is clamped to the start position; non-finite ends are dropped.
        let clamped = db
            .add_segment_bookmark("/movie.mkv", 30.0, Some(5.0), "Clamped", "")
            .unwrap();
        assert_eq!(clamped.end_secs, Some(30.0));
        let point = db
            .add_segment_bookmark("/movie.mkv", 5.0, Some(f64::NAN), "Point", "")
            .unwrap();
        assert_eq!(point.end_secs, None);
        assert_eq!(point.note, "");

        db.delete_bookmark(segment.id).unwrap();
        let remaining = db.list_bookmarks("/movie.mkv").unwrap();
        assert_eq!(remaining.len(), 2);
        db.clear_bookmarks("/movie.mkv").unwrap();
        assert!(db.list_bookmarks("/movie.mkv").unwrap().is_empty());
    }

    #[test]
    fn schema_v4_migrates_to_v5_and_segment_columns_are_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    total_watch_secs REAL NOT NULL DEFAULT 0.0
                );
                CREATE TABLE playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL
                );
                CREATE TABLE app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                CREATE TABLE bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL,
                    position_secs REAL NOT NULL,
                    label TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL
                );
                CREATE TABLE library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL
                );
                CREATE TABLE favorites (
                    uri TEXT PRIMARY KEY,
                    title TEXT NOT NULL DEFAULT '',
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    added_at INTEGER NOT NULL
                );
                INSERT INTO bookmarks (uri, position_secs, label, created_at)
                VALUES ('/v4.mp4', 12.0, 'Legacy', 1700000000000);
                PRAGMA user_version = 4;
                COMMIT;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let legacy = db.list_bookmarks("/v4.mp4").unwrap();
        assert_eq!(legacy.len(), 1);
        assert_eq!(legacy[0].label, "Legacy");
        assert_eq!(legacy[0].end_secs, None);
        assert_eq!(legacy[0].note, "");

        // Calling the helper directly repeatedly must be a no-op.
        ensure_bookmark_segment_columns(&db.conn).unwrap();
        ensure_bookmark_segment_columns(&db.conn).unwrap();
        let segment = db
            .add_segment_bookmark("/v4.mp4", 12.0, Some(18.0), "Study", "note")
            .unwrap();
        assert_eq!(segment.end_secs, Some(18.0));
        assert_eq!(db.list_bookmarks("/v4.mp4").unwrap().len(), 2);

        drop(db);
        let db = LibraryDb::open(&path).unwrap();
        assert_eq!(db.list_bookmarks("/v4.mp4").unwrap().len(), 2);
    }

    #[test]
    fn sqlite_open_configures_wal_timeout_and_keeps_in_memory_databases_compatible() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wal.db");
        let db = LibraryDb::open(&path).unwrap();
        let journal: String = db
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal.to_ascii_lowercase(), "wal");
        let sync: i64 = db
            .conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .unwrap();
        assert_eq!(sync, 1, "synchronous should be NORMAL");
        let timeout: i64 = db
            .conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .unwrap();
        assert_eq!(timeout, 5000);
        db.record_play("/movie.mp4", "Movie", 60.0).unwrap();
        drop(db);

        // Reopening an existing database keeps WAL enabled and data intact.
        let db = LibraryDb::open(&path).unwrap();
        let journal: String = db
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal.to_ascii_lowercase(), "wal");
        assert_eq!(db.history(10).unwrap().len(), 1);

        // In-memory databases accept the shared init path and report `memory`.
        let memory = LibraryDb::open_in_memory().unwrap();
        let journal: String = memory
            .conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        assert_eq!(journal.to_ascii_lowercase(), "memory");
        let sync: i64 = memory
            .conn
            .query_row("PRAGMA synchronous", [], |row| row.get(0))
            .unwrap();
        assert_eq!(sync, 1);
        let timeout: i64 = memory
            .conn
            .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
            .unwrap();
        assert_eq!(timeout, 5000);
        memory.record_play("/memory.mp4", "Memory", 30.0).unwrap();
        assert_eq!(memory.history(10).unwrap().len(), 1);
    }

    // --- Profiles & Workflow ---
    #[test]
    fn recent_in_progress_filters_resume_rules_and_orders_newest_first() {
        let db = LibraryDb::open_in_memory().unwrap();
        assert!(db.recent_in_progress(4).unwrap().is_empty());
        assert!(db.recent_in_progress(0).unwrap().is_empty());

        // Too close to the start (not resumable).
        db.save_position("/a.mp4", "A", 2.0, 100.0, None, None, None)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        // Resumable oldest.
        db.save_position("/b.mp4", "B", 25.0, 100.0, None, None, None)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        // Inside the end margin (not resumable).
        db.save_position("/c.mp4", "C", 95.0, 100.0, None, None, None)
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
        // Resumable newest.
        db.save_position("/d.mp4", "D", 40.0, 120.0, None, None, None)
            .unwrap();

        let recent = db.recent_in_progress(4).unwrap();
        let uris: Vec<&str> = recent.iter().map(|entry| entry.uri.as_str()).collect();
        assert_eq!(uris, vec!["/d.mp4", "/b.mp4"]);
        assert_eq!(recent[0].title, "D");
        assert!((recent[0].progress() - (40.0 / 120.0)).abs() < 1e-6);

        let limited = db.recent_in_progress(1).unwrap();
        assert_eq!(limited.len(), 1);
        assert_eq!(limited[0].uri, "/d.mp4");
    }

    #[test]
    fn recent_in_progress_sql_predicate_matches_resume_decision_at_boundaries() {
        use crate::state::resume_decision;

        let db = LibraryDb::open_in_memory().unwrap();
        let cases: &[(&str, f64, f64, i64)] = &[
            ("/below-min", 4.99, 100.0, 1_000),
            ("/at-min", 5.0, 100.0, 2_000),
            ("/inside-end", 119.0, 120.0, 3_000),
            ("/just-past-end-margin", 110.01, 120.0, 4_000),
            ("/at-end-margin", 110.0, 120.0, 5_000),
            ("/short-clip-too-late", 5.01, 15.0, 6_000),
            ("/short-clip-at-min", 5.0, 15.0, 7_000),
            ("/duration-10-at-min", 5.0, 10.0, 8_000),
            ("/unknown-duration-below-min", 4.99, 0.0, 9_000),
            ("/unknown-duration", 30.0, 0.0, 10_000),
            ("/negative-duration", 30.0, 5.0, 11_000),
            ("/at-duration", 15.0, 15.0, 12_000),
            // Same timestamp as `/at-end-margin`; ordered by id DESC next.
            ("/at-end-margin-tied", 110.0, 120.0, 5_000),
        ];
        for (uri, position, duration, updated_at) in cases {
            db.save_position(uri, uri, *position, *duration, None, None, None)
                .unwrap();
            db.conn
                .execute(
                    "UPDATE playback_history SET duration_secs = ?2, updated_at = ?3 WHERE uri = ?1",
                    params![uri, duration, updated_at],
                )
                .unwrap();
        }
        db.conn
            .execute(
                "UPDATE playback_history SET duration_secs = -5.0 WHERE uri = '/negative-duration'",
                [],
            )
            .unwrap();
        db.save_position("/inf-position", "Inf", 30.0, 0.0, None, None, None)
            .unwrap();
        db.conn
            .execute(
                "UPDATE playback_history SET last_position_secs = ?1, updated_at = 20_000 WHERE uri = '/inf-position'",
                params![f64::INFINITY],
            )
            .unwrap();

        let all = db.history(100).unwrap();
        let expected: Vec<HistoryEntry> = all
            .iter()
            .filter(|entry| resume_decision(entry.position_secs, entry.duration_secs).is_some())
            .cloned()
            .collect();
        let expected_uris: Vec<&str> = expected.iter().map(|entry| entry.uri.as_str()).collect();
        assert_eq!(
            expected_uris,
            vec![
                "/negative-duration",
                "/unknown-duration",
                "/short-clip-at-min",
                "/at-end-margin-tied",
                "/at-end-margin",
                "/at-min",
            ]
        );
        assert!(!expected_uris.contains(&"/inf-position"));
        assert!(!expected_uris.contains(&"/short-clip-too-late"));

        assert_eq!(db.recent_in_progress(100).unwrap(), expected);
        for limit in [0, 1, 2, 3, 5, 100] {
            let limited = db.recent_in_progress(limit).unwrap();
            let expected_limited: Vec<HistoryEntry> =
                expected.iter().take(limit).cloned().collect();
            assert_eq!(limited, expected_limited, "limit {limit}");
        }
    }

    #[test]
    fn schema_v4_migrates_to_v6_and_media_tags_helper_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let db = LibraryDb::open(&path).unwrap();
            db.record_play("/media/movie.mp4", "Movie", 100.0).unwrap();
            db.conn
                .execute_batch("DROP TABLE media_tags; PRAGMA user_version = 4;")
                .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        // v4 data preserved and the table exists.
        assert_eq!(db.history(10).unwrap().len(), 1);
        db.add_tag("/media/movie.mp4", "favorite").unwrap();
        // Calling the helper repeatedly is safe.
        ensure_media_tags_table(&db.conn).unwrap();
        ensure_media_tags_table(&db.conn).unwrap();
        assert_eq!(
            db.tags_for_uri("/media/movie.mp4").unwrap(),
            vec!["favorite"]
        );
        drop(db);
        // Reopening an already-migrated database stays at the current schema version.
        let reopened = LibraryDb::open(&path).unwrap();
        let version: i64 = reopened
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(
            reopened.tags_for_uri("/media/movie.mp4").unwrap(),
            vec!["favorite"]
        );
    }

    #[test]
    fn media_tag_crud_filtering_and_watched_state() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/tags").unwrap();
        let video = scanned_item("/media/tags/a.mp4", "Alpha", MediaKind::Video);
        let audio = scanned_item("/media/tags/b.flac", "Beta", MediaKind::Audio);
        db.sync_folder_items(folder.id, &[video, audio]).unwrap();

        assert!(db.add_tag("/media/tags/a.mp4", " #favorite ").unwrap());
        assert!(!db.add_tag("/media/tags/a.mp4", "favorite").unwrap());
        assert!(db.add_tag("/media/tags/a.mp4", "Anime").unwrap());
        assert!(db.add_tag("/media/tags/b.flac", "favorite").unwrap());
        assert!(!db.add_tag("", "empty").unwrap());
        assert!(!db.add_tag("/media/tags/a.mp4", "  ").unwrap());

        assert_eq!(db.list_tags().unwrap(), vec!["Anime", "favorite"]);
        assert_eq!(
            db.tags_for_uri("/media/tags/a.mp4").unwrap(),
            vec!["Anime", "favorite"]
        );
        let favs = db.library_items_by_tag("favorite").unwrap();
        assert_eq!(
            favs.iter()
                .map(|item| item.uri.as_str())
                .collect::<Vec<_>>(),
            vec!["/media/tags/a.mp4", "/media/tags/b.flac"]
        );
        let anime = db.library_items_by_tag("#anime").unwrap();
        assert_eq!(anime.len(), 1);
        assert_eq!(anime[0].uri, "/media/tags/a.mp4");
        assert!(db.library_items_by_tag("missing").unwrap().is_empty());

        let map = db.all_media_tags().unwrap();
        assert_eq!(map.len(), 2);
        assert_eq!(
            map.get("/media/tags/a.mp4").unwrap(),
            &vec!["Anime".to_string(), "favorite".to_string()]
        );

        assert!(!db.remove_tag("/media/tags/a.mp4", "anime").unwrap());
        assert!(db.remove_tag("/media/tags/a.mp4", "Anime").unwrap());
        assert!(!db.remove_tag("/media/tags/a.mp4", "Anime").unwrap());
        assert_eq!(
            db.tags_for_uri("/media/tags/a.mp4").unwrap(),
            vec!["favorite"]
        );
        assert_eq!(db.list_tags().unwrap(), vec!["favorite"]);

        // Watched state: progress >= 90%.
        db.save_position("/media/tags/a.mp4", "Alpha", 89.0, 100.0, None, None, None)
            .unwrap();
        assert!(!db.is_watched("/media/tags/a.mp4").unwrap());
        db.save_position("/media/tags/a.mp4", "Alpha", 90.0, 100.0, None, None, None)
            .unwrap();
        assert!(db.is_watched("/media/tags/a.mp4").unwrap());
        assert!(!db.is_watched("/media/tags/missing.mp4").unwrap());
        db.save_position("/media/tags/b.flac", "Beta", 10.0, 100.0, None, None, None)
            .unwrap();
        assert_eq!(
            db.watched_uris().unwrap().into_iter().collect::<Vec<_>>(),
            vec!["/media/tags/a.mp4".to_string()]
        );
        let progress = db.playback_progress_by_uri().unwrap();
        assert!((progress.get("/media/tags/a.mp4").copied().unwrap() - 0.9).abs() < 1e-4);
        assert!((progress.get("/media/tags/b.flac").copied().unwrap() - 0.1).abs() < 1e-4);
        // Zero-duration history rows are never watched.
        db.record_play("/media/tags/zero.mp4", "Zero", 0.0).unwrap();
        assert!(!db.is_watched("/media/tags/zero.mp4").unwrap());
    }
    #[test]
    fn watched_column_migration_is_idempotent_and_persists_watched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("legacy.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                BEGIN;
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    total_watch_secs REAL NOT NULL DEFAULT 0.0
                );
                CREATE TABLE playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL
                );
                CREATE TABLE app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                INSERT INTO playback_history
                    (uri, title, duration_secs, last_position_secs, play_count, updated_at)
                VALUES ('/legacy.mp4', 'legacy.mp4', 100.0, 20.0, 1, 1700000000000);
                INSERT INTO playlists (name, updated_at) VALUES ('Legacy', 1700000000000);
                INSERT INTO playlist_items (playlist_id, position, uri, title, duration_secs)
                VALUES (1, 0, '/legacy.mp4', 'legacy.mp4', 100.0);
                PRAGMA user_version = 6;
                COMMIT;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        assert_eq!(
            db.conn
                .query_row(
                    "SELECT watched FROM playback_history WHERE uri = '/legacy.mp4'",
                    [],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            0
        );
        let legacy = db.playlist_items(1).unwrap();
        assert_eq!(legacy[0].start_secs, None);
        assert_eq!(legacy[0].end_secs, None);
        ensure_playback_history_watched_column(&db.conn).unwrap();
        ensure_playback_history_watched_column(&db.conn).unwrap();
        ensure_playlist_item_range_columns(&db.conn).unwrap();
        ensure_playlist_item_range_columns(&db.conn).unwrap();

        db.save_position_with_watched(
            "/legacy.mp4",
            "legacy.mp4",
            0.0,
            100.0,
            None,
            None,
            None,
            true,
        )
        .unwrap();
        assert!(db.is_watched("/legacy.mp4").unwrap());
        assert!(db.watched_uris().unwrap().contains("/legacy.mp4"));
        // A later ordinary position update keeps the watched flag.
        db.save_position("/legacy.mp4", "legacy.mp4", 5.0, 100.0, None, None, None)
            .unwrap();
        assert!(db.is_watched("/legacy.mp4").unwrap());

        db.save_position("/ninety.mp4", "ninety.mp4", 90.0, 100.0, None, None, None)
            .unwrap();
        assert!(db.is_watched("/ninety.mp4").unwrap());
        db.save_position("/early.mp4", "early.mp4", 10.0, 100.0, None, None, None)
            .unwrap();
        assert!(!db.is_watched("/early.mp4").unwrap());
        assert!(db.mark_watched("/early.mp4").unwrap());
        assert!(db.is_watched("/early.mp4").unwrap());
        assert!(!db.mark_watched("/missing.mp4").unwrap());

        drop(db);
        let reopened = LibraryDb::open(&path).unwrap();
        assert!(reopened.is_watched("/legacy.mp4").unwrap());
    }

    #[test]
    fn queue_and_playlist_items_persist_cue_ranges() {
        let mut db = LibraryDb::open_in_memory().unwrap();
        let ranged = PlaylistItem {
            source: MediaSource::LocalPath("/media/album.flac".into()),
            title: "Track One".into(),
            duration_secs: Some(60.0),
            start_secs: Some(0.0),
            end_secs: Some(60.0),
        };
        let tail = PlaylistItem {
            source: MediaSource::LocalPath("/media/album.flac".into()),
            title: "Track Two".into(),
            duration_secs: Some(90.0),
            start_secs: Some(60.0),
            end_secs: None,
        };
        db.save_queue(&[ranged.clone(), tail.clone()], Some(1))
            .unwrap();
        let (loaded, cursor) = db.load_queue().unwrap();
        assert_eq!(cursor, Some(1));
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0].start_secs, Some(0.0));
        assert_eq!(loaded[0].end_secs, Some(60.0));
        assert_eq!(loaded[1].start_secs, Some(60.0));
        assert_eq!(loaded[1].end_secs, None);

        let id = db.create_playlist("CUE").unwrap();
        db.add_playlist_item(id, &ranged).unwrap();
        let items = db.playlist_items(id).unwrap();
        assert_eq!(items[0].start_secs, Some(0.0));
        assert_eq!(items[0].end_secs, Some(60.0));
        db.replace_playlist_items(id, std::slice::from_ref(&tail))
            .unwrap();
        let items = db.playlist_items(id).unwrap();
        assert_eq!(items[0].start_secs, Some(60.0));
        assert_eq!(items[0].end_secs, None);
    }

    #[test]
    fn unicode_lower_search_matches_non_ascii_titles_in_library_favorites_and_history() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/unicode").unwrap();
        db.sync_folder_items(
            folder.id,
            &[
                scanned_item("/media/unicode/uber.flac", "Über", MediaKind::Audio),
                scanned_item("/media/unicode/eclair.flac", "Éclair", MediaKind::Audio),
            ],
        )
        .unwrap();
        db.toggle_favorite("/media/unicode/eclair.flac", "Éclair", MediaKind::Audio)
            .unwrap();
        db.record_play("/media/unicode/moscow.mp4", "Москва", 100.0)
            .unwrap();

        assert_eq!(db.list_library_items(None, "Über", 10).unwrap().len(), 1);
        assert_eq!(db.list_library_items(None, "über", 10).unwrap().len(), 1);
        assert_eq!(db.list_library_items(None, "Éclair", 10).unwrap().len(), 1);
        assert_eq!(db.list_favorites("Éclair", 10).unwrap().len(), 1);
        assert_eq!(db.list_favorites("éclair", 10).unwrap().len(), 1);
        let (library, history) = db.search_library_and_history("Москва", 5).unwrap();
        assert!(library.is_empty());
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].title, "Москва");
        let (library, _) = db.search_library_and_history("Über", 5).unwrap();
        assert_eq!(library.len(), 1);
    }

    #[test]
    fn library_items_by_tag_deduplicates_case_variant_tags() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/tags-dedupe").unwrap();
        db.sync_folder_items(
            folder.id,
            &[scanned_item(
                "/media/tags-dedupe/a.mp4",
                "Alpha",
                MediaKind::Video,
            )],
        )
        .unwrap();
        assert!(db.add_tag("/media/tags-dedupe/a.mp4", "Anime").unwrap());
        assert!(db.add_tag("/media/tags-dedupe/a.mp4", "anime").unwrap());
        let items = db.library_items_by_tag("Anime").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].uri, "/media/tags-dedupe/a.mp4");
    }

    #[test]
    fn recently_added_order_is_stable_across_rescans() {
        let db = LibraryDb::open_in_memory().unwrap();
        let first_folder = db.add_library_folder("/media/first").unwrap();
        let first = scanned_item("/media/first/one.mp4", "One", MediaKind::Video);
        db.sync_folder_items(first_folder.id, std::slice::from_ref(&first))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(15));
        let second_folder = db.add_library_folder("/media/second").unwrap();
        let second = scanned_item("/media/second/two.mp4", "Two", MediaKind::Video);
        db.sync_folder_items(second_folder.id, std::slice::from_ref(&second))
            .unwrap();
        std::thread::sleep(std::time::Duration::from_millis(15));
        // Rescanning the older folder updates scanned_at but not added_at.
        db.sync_folder_items(first_folder.id, &[first]).unwrap();
        let titles: Vec<String> = db
            .list_library_items_sorted(None, "", LibrarySortBy::RecentlyAdded, 10)
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect();
        assert_eq!(titles, vec!["Two", "One"]);
    }

    #[test]
    fn nested_overlapping_roots_keep_items_and_counts_on_sync_and_remove() {
        let db = LibraryDb::open_in_memory().unwrap();
        let outer = db.add_library_folder("/media").unwrap();
        let inner = db.add_library_folder("/media/movies").unwrap();
        let shared = scanned_item("/media/movies/clip.mkv", "Clip", MediaKind::Video);

        db.sync_folder_items(outer.id, std::slice::from_ref(&shared))
            .unwrap();
        assert_eq!(db.list_library_folders().unwrap()[0].item_count, 1);
        assert_eq!(db.list_library_folders().unwrap()[1].item_count, 0);

        db.sync_folder_items(inner.id, std::slice::from_ref(&shared))
            .unwrap();
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders[0].item_count, 1);
        assert_eq!(folders[1].item_count, 1);
        assert_eq!(db.list_library_items(None, "", 10).unwrap().len(), 1);

        // Rescanning either root preserves both memberships and counts.
        db.sync_folder_items(outer.id, std::slice::from_ref(&shared))
            .unwrap();
        db.sync_folder_items(inner.id, std::slice::from_ref(&shared))
            .unwrap();
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders[0].item_count, 1);
        assert_eq!(folders[1].item_count, 1);

        // Removing the inner root keeps the item covered by the outer root.
        assert!(db.remove_library_folder(inner.id).unwrap());
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].id, outer.id);
        assert_eq!(folders[0].item_count, 1);
        assert_eq!(
            db.list_library_items(None, "", 10).unwrap()[0].uri,
            shared.uri
        );

        // Re-add the inner root, then remove the outer root: the item survives
        // via the inner membership.
        let inner = db.add_library_folder("/media/movies").unwrap();
        db.sync_folder_items(inner.id, std::slice::from_ref(&shared))
            .unwrap();
        assert!(db.remove_library_folder(outer.id).unwrap());
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].id, inner.id);
        assert_eq!(folders[0].item_count, 1);
        assert_eq!(db.list_library_items(None, "", 10).unwrap().len(), 1);
    }

    #[test]
    fn schema_v8_migrates_video_columns_preserving_rows_and_metadata_roundtrips() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    total_watch_secs REAL NOT NULL DEFAULT 0.0,
                    watched INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL,
                    start_secs REAL,
                    end_secs REAL
                );
                CREATE TABLE app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                CREATE TABLE bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL,
                    position_secs REAL NOT NULL,
                    label TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL,
                    end_secs REAL,
                    note TEXT NOT NULL DEFAULT ''
                );
                CREATE TABLE library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL,
                    added_at INTEGER
                );
                CREATE TABLE library_folder_items (
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    item_id INTEGER NOT NULL REFERENCES library_items(id) ON DELETE CASCADE,
                    PRIMARY KEY (folder_id, item_id)
                );
                CREATE TABLE media_tags (
                    uri TEXT NOT NULL,
                    tag TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    PRIMARY KEY (uri, tag)
                );
                CREATE TABLE favorites (
                    uri TEXT PRIMARY KEY,
                    title TEXT NOT NULL DEFAULT '',
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    added_at INTEGER NOT NULL
                );
                INSERT INTO playback_history
                    (uri, title, duration_secs, last_position_secs, play_count, updated_at)
                VALUES ('/media/old.mp4', 'Old Video', 100.0, 42.0, 3, 1700000000000);
                INSERT INTO playlists (name, updated_at) VALUES ('Watchlist', 1700000000000);
                INSERT INTO playlist_items (playlist_id, position, uri, title, duration_secs)
                VALUES (1, 0, '/media/old.mp4', 'Old Video', 100.0);
                INSERT INTO bookmarks (uri, position_secs, label, created_at, note)
                VALUES ('/media/old.mp4', 12.0, 'Scene', 1700000000000, 'keep me');
                INSERT INTO library_folders (path, added_at, last_scanned_at)
                VALUES ('/media', 10, 20);
                INSERT INTO library_items
                    (folder_id, uri, title, media_kind, duration_secs, scanned_at, added_at)
                VALUES (1, '/media/old.mp4', 'Old Video', 'video', 100.0, 20, 10);
                INSERT INTO library_items
                    (folder_id, uri, title, media_kind, duration_secs, scanned_at, added_at)
                VALUES (1, '/media/new.mkv', 'New Video', 'video', NULL, 30, 10);
                INSERT INTO library_folder_items (folder_id, item_id) VALUES (1, 1), (1, 2);
                INSERT INTO media_tags (uri, tag, created_at)
                VALUES ('/media/old.mp4', 'favorite', 1700000000000);
                INSERT INTO favorites (uri, title, media_kind, added_at)
                VALUES ('/media/old.mp4', 'Old Video', 'video', 1700000000000);
                PRAGMA user_version = 8;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        assert_eq!(version, 12);
        let columns: Vec<String> = db
            .conn
            .prepare("PRAGMA table_info(library_items)")
            .unwrap()
            .query_map([], |row| row.get(1))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert!(columns.iter().any(|name| name == "video_width"));
        assert!(columns.iter().any(|name| name == "video_height"));

        // Existing rows and relationships survive the v8 -> v9 migration.
        assert_eq!(db.resume_position("/media/old.mp4").unwrap(), Some(42.0));
        assert_eq!(db.list_playlists().unwrap()[0].name, "Watchlist");
        let bookmarks = db.list_bookmarks("/media/old.mp4").unwrap();
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].note, "keep me");
        assert_eq!(db.tags_for_uri("/media/old.mp4").unwrap(), vec!["favorite"]);
        assert!(db.is_favorite("/media/old.mp4").unwrap());
        let items = db.list_library_items(None, "", 10).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].video_width, None);
        assert_eq!(items[0].video_height, None);

        assert!(
            db.update_video_metadata("/media/old.mp4", Some(101.5), Some(1920), Some(1080))
                .unwrap()
        );
        let old = db
            .list_library_items(None, "old", 10)
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(old.duration_secs, Some(101.5));
        assert_eq!(old.video_width, Some(1920));
        assert_eq!(old.video_height, Some(1080));

        // Partial updates preserve unspecified fields; no-op updates report false.
        assert!(
            db.update_video_metadata("/media/old.mp4", None, Some(3840), None)
                .unwrap()
        );
        let old = db
            .list_library_items(None, "old", 10)
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(old.duration_secs, Some(101.5));
        assert_eq!(old.video_width, Some(3840));
        assert_eq!(old.video_height, Some(1080));
        assert!(
            !db.update_video_metadata("/media/old.mp4", Some(101.5), Some(3840), Some(1080))
                .unwrap()
        );
        assert!(
            !db.update_video_metadata("/media/old.mp4", Some(-1.0), Some(0), None)
                .unwrap()
        );
        assert!(
            !db.update_video_metadata("/missing.mp4", Some(10.0), None, None)
                .unwrap()
        );

        // The migration helper is idempotent and reopening preserves data.
        ensure_library_item_video_columns(&db.conn).unwrap();
        drop(db);
        let reopened = LibraryDb::open(&path).unwrap();
        let items = reopened.list_library_items(None, "old", 10).unwrap();
        assert_eq!(items[0].video_width, Some(3840));
        assert_eq!(items[0].video_height, Some(1080));
        assert_eq!(items[0].duration_secs, Some(101.5));
        assert_eq!(reopened.list_library_items(None, "", 10).unwrap().len(), 2);
    }

    #[test]
    fn missing_video_metadata_query_filters_local_incomplete_videos_and_rescan_preserves() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/probe").unwrap();
        let video_missing = ScannedMediaItem {
            uri: "/media/probe/missing.mp4".into(),
            title: "Missing".into(),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: None,
            file_size: Some(1),
            modified_at: Some(1),
        };
        let mut video_duration_only = scanned_item(
            "/media/probe/duration-only.mp4",
            "Duration Only",
            MediaKind::Video,
        );
        video_duration_only.duration_secs = Some(95.0);
        let mut video_complete =
            scanned_item("/media/probe/complete.mp4", "Complete", MediaKind::Video);
        video_complete.duration_secs = None;
        let audio_missing = scanned_item("/media/probe/song.flac", "Song", MediaKind::Audio);
        let remote_video =
            scanned_item("https://example.com/remote.mp4", "Remote", MediaKind::Video);
        let scan_items = vec![
            video_missing.clone(),
            video_duration_only,
            video_complete,
            audio_missing,
            remote_video,
        ];
        db.sync_folder_items(folder.id, &scan_items).unwrap();
        assert!(
            db.update_video_metadata(
                "/media/probe/complete.mp4",
                Some(60.0),
                Some(1920),
                Some(1080)
            )
            .unwrap()
        );

        let missing = db.library_items_missing_video_metadata(10).unwrap();
        let uris: Vec<&str> = missing.iter().map(|item| item.uri.as_str()).collect();
        assert_eq!(
            uris,
            vec!["/media/probe/missing.mp4", "/media/probe/duration-only.mp4"]
        );
        assert_eq!(missing[0].duration_secs, None);
        assert_eq!(missing[1].duration_secs, Some(95.0));
        assert!(
            db.library_items_missing_video_metadata(0)
                .unwrap()
                .is_empty()
        );
        assert_eq!(db.library_items_missing_video_metadata(1).unwrap().len(), 1);

        // Rescanning the folder must not wipe probed/backfilled video metadata.
        assert!(
            db.update_video_metadata(
                "/media/probe/missing.mp4",
                Some(42.0),
                Some(1280),
                Some(720)
            )
            .unwrap()
        );
        let mut rescan = scan_items;
        rescan[0].duration_secs = None;
        db.sync_folder_items(folder.id, &rescan).unwrap();
        let complete = db
            .list_library_items(None, "complete", 10)
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(complete.duration_secs, Some(60.0));
        assert_eq!(complete.video_width, Some(1920));
        assert_eq!(complete.video_height, Some(1080));
        let probed = db
            .list_library_items(None, "missing", 10)
            .unwrap()
            .into_iter()
            .next()
            .unwrap();
        assert_eq!(probed.duration_secs, Some(42.0));
        assert_eq!(probed.video_width, Some(1280));
        assert_eq!(probed.video_height, Some(720));
        let missing = db.library_items_missing_video_metadata(10).unwrap();
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].uri, "/media/probe/duration-only.mp4");
    }

    #[test]
    fn missing_video_metadata_cursor_pages_without_starving_later_candidates() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/cursor").unwrap();
        let mut items = Vec::new();
        for index in 0..5 {
            let mut item = scanned_item(
                &format!("/media/cursor/clip{index}.mp4"),
                &format!("Clip {index}"),
                MediaKind::Video,
            );
            item.duration_secs = None;
            item.modified_at = Some(100 + index);
            items.push(item);
        }
        // Duration-present rows sort after duration-missing rows.
        let mut dimensions_only = scanned_item(
            "/media/cursor/dimensions-only.mp4",
            "Dimensions Only",
            MediaKind::Video,
        );
        dimensions_only.duration_secs = Some(95.0);
        dimensions_only.modified_at = Some(200);
        items.push(dimensions_only);
        db.sync_folder_items(folder.id, &items).unwrap();

        let mut seen = Vec::new();
        let mut page_sizes = Vec::new();
        let mut cursor = None;
        loop {
            let page = db
                .library_items_missing_video_metadata_after(2, cursor)
                .unwrap();
            assert!(page.len() <= 2, "page must respect the fixed limit");
            if page.is_empty() {
                break;
            }
            page_sizes.push(page.len());
            seen.extend(page.iter().map(|item| item.uri.clone()));
            cursor = Some(VideoMetadataProbeCursor::after(page.last().unwrap()));
        }

        assert_eq!(page_sizes, vec![2, 2, 2]);
        assert_eq!(seen.len(), 6);
        assert_eq!(seen[0], "/media/cursor/clip0.mp4");
        assert_eq!(seen[5], "/media/cursor/dimensions-only.mp4");
        assert!(
            db.library_items_missing_video_metadata_after(2, None)
                .unwrap()
                .len()
                == 2
        );
    }

    #[test]
    fn stale_probe_write_after_file_replacement_is_rejected() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/replace").unwrap();
        let uri = "/media/replace/clip.mp4";
        let mut original = scanned_item(uri, "Original", MediaKind::Video);
        original.duration_secs = None;
        original.modified_at = Some(100);
        db.sync_folder_items(folder.id, &[original]).unwrap();

        assert_eq!(
            db.update_video_metadata_if_modified(uri, Some(100), Some(10.0), Some(640), Some(360))
                .unwrap(),
            VideoMetadataUpdateOutcome::Updated
        );
        assert_eq!(
            db.update_video_metadata_if_modified(uri, Some(100), Some(10.0), Some(640), Some(360))
                .unwrap(),
            VideoMetadataUpdateOutcome::Unchanged
        );
        // A probe queued for an older file version cannot overwrite it.
        assert_eq!(
            db.update_video_metadata_if_modified(uri, Some(99), Some(20.0), Some(1280), Some(720))
                .unwrap(),
            VideoMetadataUpdateOutcome::Stale
        );
        let stored = db.list_library_items(None, "clip", 10).unwrap();
        assert_eq!(stored[0].duration_secs, Some(10.0));
        assert_eq!(stored[0].video_width, Some(640));
        assert_eq!(stored[0].video_height, Some(360));

        let mut replacement = scanned_item(uri, "Replacement", MediaKind::Video);
        replacement.duration_secs = None;
        replacement.modified_at = Some(200);
        db.sync_folder_items(folder.id, &[replacement]).unwrap();
        assert_eq!(
            db.update_video_metadata_if_modified(
                uri,
                Some(100),
                Some(30.0),
                Some(1920),
                Some(1080)
            )
            .unwrap(),
            VideoMetadataUpdateOutcome::Stale
        );
        let stored = db.list_library_items(None, "clip", 10).unwrap();
        assert_eq!(stored[0].modified_at, Some(200));
        assert_eq!(stored[0].duration_secs, Some(10.0));
        assert_eq!(stored[0].video_width, Some(640));

        assert_eq!(
            db.update_video_metadata_if_modified(
                uri,
                Some(200),
                Some(30.0),
                Some(1920),
                Some(1080)
            )
            .unwrap(),
            VideoMetadataUpdateOutcome::Updated
        );
        assert_eq!(
            db.update_video_metadata_if_modified(
                "/media/replace/missing.mp4",
                None,
                Some(30.0),
                None,
                None
            )
            .unwrap(),
            VideoMetadataUpdateOutcome::Stale
        );
        let stored = db.list_library_items(None, "clip", 10).unwrap();
        assert_eq!(stored[0].duration_secs, Some(30.0));
        assert_eq!(stored[0].video_width, Some(1920));
        assert_eq!(stored[0].video_height, Some(1080));
    }

    #[test]
    fn stale_probe_write_handles_missing_modified_at_and_updates_via_probe() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/null-mtime").unwrap();
        let uri = "/media/null-mtime/clip.mp4";
        let mut original = scanned_item(uri, "Clip", MediaKind::Video);
        original.modified_at = None;
        db.sync_folder_items(folder.id, std::slice::from_ref(&original))
            .unwrap();
        assert_eq!(
            db.update_video_metadata_if_modified(uri, None, Some(12.5), Some(1280), Some(720))
                .unwrap(),
            VideoMetadataUpdateOutcome::Updated
        );
        assert_eq!(
            db.update_video_metadata_if_modified(uri, None, Some(12.5), Some(1280), Some(720))
                .unwrap(),
            VideoMetadataUpdateOutcome::Unchanged
        );

        let mut replacement = scanned_item(uri, "Clip", MediaKind::Video);
        replacement.duration_secs = None;
        replacement.modified_at = Some(77);
        db.sync_folder_items(folder.id, &[replacement]).unwrap();
        assert_eq!(
            db.update_video_metadata_if_modified(uri, None, Some(40.0), Some(1920), Some(1080))
                .unwrap(),
            VideoMetadataUpdateOutcome::Stale
        );
        let stored = db.list_library_items(None, "clip", 10).unwrap();
        assert_eq!(stored[0].modified_at, Some(77));
        assert_eq!(stored[0].duration_secs, Some(12.5));
        assert_eq!(stored[0].video_width, Some(1280));
        assert_eq!(stored[0].video_height, Some(720));
    }

    #[test]
    fn probed_video_metadata_updates_duration_sort_order() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/duration-probe").unwrap();
        let items: Vec<ScannedMediaItem> = ["Alpha", "Bravo", "Charlie", "Delta"]
            .into_iter()
            .enumerate()
            .map(|(index, title)| {
                let mut item = scanned_item(
                    &format!("/media/duration-probe/{}.mp4", title.to_lowercase()),
                    title,
                    MediaKind::Video,
                );
                item.duration_secs = None;
                item.modified_at = Some(10 + index as i64);
                item
            })
            .collect();
        db.sync_folder_items(folder.id, &items).unwrap();
        let probe = |uri: &str, expected: i64, duration: f64| {
            assert_eq!(
                db.update_video_metadata_if_modified(
                    uri,
                    Some(expected),
                    Some(duration),
                    Some(1280),
                    Some(720)
                )
                .unwrap(),
                VideoMetadataUpdateOutcome::Updated
            );
        };
        probe("/media/duration-probe/alpha.mp4", 10, 30.0);
        probe("/media/duration-probe/bravo.mp4", 11, 10.0);
        probe("/media/duration-probe/charlie.mp4", 12, 20.0);

        let order = |sort: LibrarySortBy| -> Vec<String> {
            db.list_library_items_sorted(Some(MediaKind::Video), "", sort, 10)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect()
        };
        assert_eq!(
            order(LibrarySortBy::DurationDesc),
            vec!["Alpha", "Charlie", "Bravo", "Delta"]
        );
        assert_eq!(
            order(LibrarySortBy::DurationAsc),
            vec!["Bravo", "Charlie", "Alpha", "Delta"]
        );
        let missing = db.library_items_missing_video_metadata(10).unwrap();
        assert_eq!(missing.len(), 1);
        assert_eq!(missing[0].title, "Delta");
    }

    #[test]
    fn schema_v7_migrates_membership_and_added_at_preserving_data() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL
                );
                INSERT INTO library_folders (path, added_at) VALUES ('/media', 10);
                INSERT INTO library_items (folder_id, uri, title, media_kind, scanned_at)
                VALUES (1, '/media/old.mp4', 'Older', 'video', 100);
                INSERT INTO library_items (folder_id, uri, title, media_kind, scanned_at)
                VALUES (1, '/media/new.mp4', 'Newer', 'video', 300);
                PRAGMA user_version = 7;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].item_count, 2);
        assert_eq!(db.folder_fingerprints(1).unwrap().len(), 2);
        let recent: Vec<String> = db
            .list_library_items_sorted(None, "", LibrarySortBy::RecentlyAdded, 10)
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect();
        assert_eq!(recent, vec!["Newer", "Older"]);

        ensure_library_item_added_at_column(&db.conn).unwrap();
        ensure_library_folder_items_table(&db.conn).unwrap();
        drop(db);
        let reopened = LibraryDb::open(&path).unwrap();
        assert_eq!(reopened.list_library_folders().unwrap()[0].item_count, 2);
        let added: Vec<Option<i64>> = reopened
            .conn
            .prepare("SELECT added_at FROM library_items ORDER BY id ASC")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(added, vec![Some(100), Some(300)]);
    }

    #[test]
    fn schema_v7_backfills_nested_folder_memberships_before_removal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL
                );
                INSERT INTO library_folders (path, added_at) VALUES ('/media', 10);
                INSERT INTO library_folders (path, added_at) VALUES ('/media/movies/', 20);
                INSERT INTO library_items (folder_id, uri, title, media_kind, scanned_at)
                VALUES (1, '/media/movies/clip.mkv', 'Clip', 'video', 100);
                INSERT INTO library_items (folder_id, uri, title, media_kind, scanned_at)
                VALUES (1, 'https://example.com/stream.m3u8', 'Stream', 'video', 100);
                PRAGMA user_version = 7;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);

        let memberships: Vec<(i64, i64)> = db
            .conn
            .prepare(
                "SELECT folder_id, item_id FROM library_folder_items ORDER BY folder_id, item_id",
            )
            .unwrap()
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(memberships, vec![(1, 1), (1, 2), (2, 1)]);
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders.len(), 2);
        assert_eq!(folders[0].item_count, 2);
        assert_eq!(folders[1].item_count, 1);

        assert!(db.remove_library_folder(1).unwrap());
        let folders = db.list_library_folders().unwrap();
        assert_eq!(folders.len(), 1);
        assert_eq!(folders[0].id, 2);
        assert_eq!(folders[0].item_count, 1);
        let items = db.list_library_items(None, "", 10).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].uri, "/media/movies/clip.mkv");
        assert_eq!(items[0].folder_id, 2);
    }

    #[test]
    fn smart_playlists_query_all_kinds_from_library_and_history() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/smart").unwrap();
        let items = vec![
            scanned_item("/media/smart/old-video.mp4", "Old Video", MediaKind::Video),
            scanned_item("/media/smart/new-video.mp4", "New Video", MediaKind::Video),
            scanned_item("/media/smart/song.flac", "Song", MediaKind::Audio),
            scanned_item(
                "/media/smart/watched-video.mp4",
                "Watched Video",
                MediaKind::Video,
            ),
            scanned_item(
                "/media/smart/progress-video.mp4",
                "Progress Video",
                MediaKind::Video,
            ),
        ];
        db.sync_folder_items(folder.id, &items).unwrap();
        for (uri, added_at) in [
            ("/media/smart/old-video.mp4", 100_i64),
            ("/media/smart/song.flac", 200),
            ("/media/smart/progress-video.mp4", 300),
            ("/media/smart/watched-video.mp4", 400),
            ("/media/smart/new-video.mp4", 500),
        ] {
            db.conn
                .execute(
                    "UPDATE library_items SET added_at = ?2 WHERE uri = ?1",
                    params![uri, added_at],
                )
                .unwrap();
        }

        db.record_play("/media/smart/old-video.mp4", "Old Video", 120.0)
            .unwrap();
        db.record_play("/media/smart/old-video.mp4", "Old Video", 120.0)
            .unwrap();
        db.record_play("/media/smart/old-video.mp4", "Old Video", 120.0)
            .unwrap();
        db.record_play("/media/smart/song.flac", "Song", 180.0)
            .unwrap();
        db.record_play("/media/smart/song.flac", "Song", 180.0)
            .unwrap();
        db.record_play("/media/smart/new-video.mp4", "New Video", 120.0)
            .unwrap();
        db.save_position_with_watched(
            "/media/smart/watched-video.mp4",
            "Watched Video",
            100.0,
            100.0,
            None,
            None,
            None,
            true,
        )
        .unwrap();
        db.save_position(
            "/media/smart/progress-video.mp4",
            "Progress Video",
            40.0,
            100.0,
            None,
            None,
            None,
        )
        .unwrap();
        db.save_position(
            "/media/smart/new-video.mp4",
            "New Video",
            25.0,
            120.0,
            None,
            None,
            None,
        )
        .unwrap();
        // History-only media is not part of the indexed library playlists.
        db.record_play("/media/smart/not-indexed.mp4", "Not Indexed", 60.0)
            .unwrap();
        for _ in 0..9 {
            db.record_play("/media/smart/not-indexed.mp4", "Not Indexed", 60.0)
                .unwrap();
        }
        db.save_position(
            "/media/smart/not-indexed.mp4",
            "Not Indexed",
            30.0,
            60.0,
            None,
            None,
            None,
        )
        .unwrap();
        for (uri, updated_at) in [
            ("/media/smart/watched-video.mp4", 1_000_i64),
            ("/media/smart/progress-video.mp4", 2_000),
            ("/media/smart/new-video.mp4", 3_000),
            ("/media/smart/old-video.mp4", 4_000),
            ("/media/smart/song.flac", 5_000),
        ] {
            db.conn
                .execute(
                    "UPDATE playback_history SET updated_at = ?2 WHERE uri = ?1",
                    params![uri, updated_at],
                )
                .unwrap();
        }

        let titles = |kind: SmartPlaylistKind| {
            let listed: Vec<String> = db
                .smart_playlist_items(kind)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect();
            listed
        };
        assert_eq!(
            titles(SmartPlaylistKind::RecentlyAdded),
            vec![
                "New Video",
                "Watched Video",
                "Progress Video",
                "Song",
                "Old Video"
            ]
        );
        assert_eq!(
            titles(SmartPlaylistKind::MostPlayed),
            vec![
                "Old Video",
                "Song",
                "New Video",
                "Progress Video",
                "Watched Video"
            ]
        );
        assert_eq!(
            titles(SmartPlaylistKind::UnwatchedVideos),
            vec!["New Video", "Progress Video", "Old Video"]
        );
        assert_eq!(
            titles(SmartPlaylistKind::InProgress),
            vec!["New Video", "Progress Video"]
        );
        assert_eq!(SmartPlaylistKind::ALL.len(), 4);
    }

    #[test]
    fn filtered_library_queries_apply_watched_and_tag_before_limit_and_page_beyond_500() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/filter").unwrap();
        let items: Vec<ScannedMediaItem> = (0..510)
            .map(|index| {
                let title = format!("Item {index:03}");
                let mut item = scanned_item(
                    &format!("/media/filter/item-{index:03}.mp4"),
                    &title,
                    MediaKind::Video,
                );
                item.duration_secs = Some(index as f64);
                item
            })
            .collect();
        db.sync_folder_items(folder.id, &items).unwrap();
        let late_uri = "/media/filter/item-509.mp4";
        assert!(db.add_tag(late_uri, "#late").unwrap());
        db.save_position(late_uri, "Item 509", 95.0, 100.0, None, None, None)
            .unwrap();

        let matched = db
            .list_library_items_filtered(
                Some(MediaKind::Video),
                "Item",
                LibrarySortBy::TitleAsc,
                Some(true),
                Some("#late"),
                0..500,
            )
            .unwrap();
        assert_eq!(matched.len(), 1);
        assert_eq!(matched[0].uri, late_uri);
        assert_eq!(
            db.count_library_items_filtered(
                Some(MediaKind::Video),
                "Item",
                Some(true),
                Some("#late")
            )
            .unwrap(),
            1
        );
        let unwatched = db
            .list_library_items_filtered(
                None,
                "",
                LibrarySortBy::TitleAsc,
                Some(false),
                Some("late"),
                0..500,
            )
            .unwrap();
        assert!(unwatched.is_empty());

        let first_page = db
            .list_library_items_filtered(None, "", LibrarySortBy::DurationAsc, None, None, 0..500)
            .unwrap();
        let second_page = db
            .list_library_items_filtered(
                None,
                "",
                LibrarySortBy::DurationAsc,
                None,
                None,
                500..1000,
            )
            .unwrap();
        assert_eq!(first_page.len(), 500);
        assert_eq!(second_page.len(), 10);
        assert_eq!(first_page[0].title, "Item 000");
        assert_eq!(second_page.last().unwrap().title, "Item 509");
        assert_eq!(
            db.count_library_items_filtered(None, "", None, None)
                .unwrap(),
            510
        );
    }

    #[test]
    fn schema_v9_migrates_preserving_data_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    total_watch_secs REAL NOT NULL DEFAULT 0.0,
                    watched INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    updated_at INTEGER NOT NULL
                );
                CREATE TABLE playlist_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    playlist_id INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
                    position INTEGER NOT NULL,
                    uri TEXT NOT NULL,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL,
                    start_secs REAL,
                    end_secs REAL
                );
                CREATE TABLE app_state (
                    key TEXT PRIMARY KEY,
                    value TEXT NOT NULL
                );
                CREATE TABLE bookmarks (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL,
                    position_secs REAL NOT NULL,
                    label TEXT NOT NULL DEFAULT '',
                    created_at INTEGER NOT NULL,
                    end_secs REAL,
                    note TEXT NOT NULL DEFAULT ''
                );
                CREATE TABLE library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL,
                    added_at INTEGER,
                    video_width INTEGER,
                    video_height INTEGER
                );
                CREATE TABLE library_folder_items (
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    item_id INTEGER NOT NULL REFERENCES library_items(id) ON DELETE CASCADE,
                    PRIMARY KEY (folder_id, item_id)
                );
                CREATE TABLE media_tags (
                    uri TEXT NOT NULL,
                    tag TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    PRIMARY KEY (uri, tag)
                );
                CREATE TABLE favorites (
                    uri TEXT PRIMARY KEY,
                    title TEXT NOT NULL DEFAULT '',
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    added_at INTEGER NOT NULL
                );
                INSERT INTO playback_history
                    (uri, title, duration_secs, last_position_secs, play_count, updated_at, watched)
                VALUES ('/media/old.mp4', 'Old Video', 100.0, 42.0, 3, 1700000000000, 1);
                INSERT INTO playlists (name, updated_at) VALUES ('Watchlist', 1700000000000);
                INSERT INTO playlist_items (playlist_id, position, uri, title, duration_secs, start_secs, end_secs)
                VALUES (1, 0, '/media/old.mp4', 'Old Video', 100.0, 2.0, 8.0);
                INSERT INTO app_state (key, value) VALUES ('saved_queue.current_index', '0');
                INSERT INTO bookmarks (uri, position_secs, label, created_at, end_secs, note)
                VALUES ('/media/old.mp4', 12.0, 'Scene', 1700000000000, 15.0, 'keep me');
                INSERT INTO library_folders (path, added_at, last_scanned_at)
                VALUES ('/media', 10, 20);
                INSERT INTO library_items
                    (folder_id, uri, title, media_kind, duration_secs, scanned_at, added_at, video_width, video_height)
                VALUES (1, '/media/old.mp4', 'Old Video', 'video', 100.0, 20, 10, 1920, 1080);
                INSERT INTO library_folder_items (folder_id, item_id) VALUES (1, 1);
                INSERT INTO media_tags (uri, tag, created_at)
                VALUES ('/media/old.mp4', 'favorite', 1700000000000);
                INSERT INTO favorites (uri, title, media_kind, added_at)
                VALUES ('/media/old.mp4', 'Old Video', 'video', 1700000000000);
                PRAGMA user_version = 9;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 12);
        assert_eq!(version, SCHEMA_VERSION);

        let custom_columns: Vec<String> = db
            .conn
            .prepare("PRAGMA table_info(custom_smart_playlists)")
            .unwrap()
            .query_map([], |row| row.get(1))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        for expected in [
            "id",
            "name",
            "media_kind",
            "search_query",
            "watched",
            "min_play_count",
            "sort",
            "item_limit",
            "tag",
            "min_duration_secs",
            "max_duration_secs",
            "added_within_days",
            "resume",
            "created_at",
            "updated_at",
            "excluded_tags",
            "require_all_tags",
            "folder_scope",
        ] {
            assert!(
                custom_columns.iter().any(|name| name == expected),
                "missing column {expected}"
            );
        }
        let folder_table: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'custom_smart_playlist_folders'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(folder_table, 1);
        assert!(db.list_custom_smart_playlists().unwrap().is_empty());

        // Existing v9 rows survive the additive v9 -> v10 migration.
        assert_eq!(db.resume_position("/media/old.mp4").unwrap(), Some(42.0));
        assert_eq!(db.list_playlists().unwrap()[0].name, "Watchlist");
        let playlist_items = db.playlist_items(1).unwrap();
        assert_eq!(playlist_items.len(), 1);
        assert_eq!(playlist_items[0].start_secs, Some(2.0));
        assert_eq!(playlist_items[0].end_secs, Some(8.0));
        let bookmarks = db.list_bookmarks("/media/old.mp4").unwrap();
        assert_eq!(bookmarks.len(), 1);
        assert_eq!(bookmarks[0].note, "keep me");
        assert_eq!(bookmarks[0].end_secs, Some(15.0));
        assert_eq!(db.tags_for_uri("/media/old.mp4").unwrap(), vec!["favorite"]);
        assert!(db.is_favorite("/media/old.mp4").unwrap());
        let items = db.list_library_items(None, "", 10).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].video_width, Some(1920));
        assert_eq!(items[0].video_height, Some(1080));

        let rule = db
            .create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                name: "Migration Rule".into(),
                query: "old".into(),
                tag: String::new(),
                media_kind: SmartPlaylistMediaKind::Video,
                watched: SmartPlaylistWatched::Watched,
                resume: SmartPlaylistResume::Any,
                min_play_count: Some(1),
                min_duration_secs: None,
                max_duration_secs: None,
                added_within_days: None,
                sort: SmartPlaylistSort::Title,
                limit: 10,
                excluded_tags: String::new(),
                require_all_tags: true,
                folder_ids: Vec::new(),
                folder_scope: SmartPlaylistFolderScope::Any,
            })
            .unwrap();
        assert_eq!(rule.name, "Migration Rule");

        // The migration helper and reopening are idempotent and keep data.
        ensure_custom_smart_playlists_table(&db.conn).unwrap();
        ensure_custom_smart_playlist_rule_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_scope_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_folders_table(&db.conn).unwrap();
        ensure_custom_smart_playlists_table(&db.conn).unwrap();
        ensure_custom_smart_playlist_rule_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_scope_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_folders_table(&db.conn).unwrap();
        drop(db);
        let reopened = LibraryDb::open(&path).unwrap();
        let version: i64 = reopened
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 12);
        let rules = reopened.list_custom_smart_playlists().unwrap();
        assert_eq!(rules.len(), 1);
        assert_eq!(rules[0].name, "Migration Rule");
        assert_eq!(rules[0].query, "old");
        assert_eq!(rules[0].min_play_count, Some(1));
        assert_eq!(
            reopened.resume_position("/media/old.mp4").unwrap(),
            Some(42.0)
        );
        assert_eq!(reopened.list_playlists().unwrap()[0].name, "Watchlist");
        assert!(reopened.is_favorite("/media/old.mp4").unwrap());
        assert_eq!(
            reopened.list_library_items(None, "old", 10).unwrap().len(),
            1
        );
    }

    #[test]
    fn custom_smart_playlist_crud_validates_and_rejects_duplicate_names() {
        let db = LibraryDb::open_in_memory().unwrap();
        assert_eq!(
            CustomSmartPlaylistDraft::default().limit,
            CUSTOM_SMART_PLAYLIST_DEFAULT_LIMIT
        );

        // Empty and whitespace-only names are rejected.
        for name in ["", "   ", "\t\n"] {
            let draft = CustomSmartPlaylistDraft {
                name: name.to_string(),
                ..CustomSmartPlaylistDraft::default()
            };
            let err = db.create_custom_smart_playlist(&draft).unwrap_err();
            assert!(matches!(err, CoreError::InvalidInput(_)));
        }
        // Limit must be within 1..=500.
        for limit in [0, 501, u32::MAX] {
            let draft = CustomSmartPlaylistDraft {
                name: "Bad Limit".into(),
                limit,
                ..CustomSmartPlaylistDraft::default()
            };
            let err = db.create_custom_smart_playlist(&draft).unwrap_err();
            assert!(matches!(err, CoreError::InvalidInput(_)));
        }
        assert!(db.list_custom_smart_playlists().unwrap().is_empty());
        let max_draft = CustomSmartPlaylistDraft {
            name: "Boundary".into(),
            limit: 500,
            ..CustomSmartPlaylistDraft::default()
        };
        let boundary = db.create_custom_smart_playlist(&max_draft).unwrap();
        assert_eq!(boundary.limit, 500);
        assert!(db.delete_custom_smart_playlist(boundary.id).unwrap());

        let draft = CustomSmartPlaylistDraft {
            name: "  Night Drive  ".into(),
            media_kind: SmartPlaylistMediaKind::Audio,
            query: "  synth  ".into(),
            tag: "  #Synthwave  ".into(),
            watched: SmartPlaylistWatched::Unwatched,
            resume: SmartPlaylistResume::InProgress,
            min_play_count: Some(2),
            min_duration_secs: Some(60),
            max_duration_secs: Some(300),
            added_within_days: Some(30),
            sort: SmartPlaylistSort::MostPlayed,
            limit: 25,
            excluded_tags: String::new(),
            require_all_tags: true,
            folder_ids: Vec::new(),
            folder_scope: SmartPlaylistFolderScope::Any,
        };
        let created = db.create_custom_smart_playlist(&draft).unwrap();
        assert!(created.id > 0);
        assert_eq!(created.name, "Night Drive");
        assert_eq!(created.query, "synth");
        assert_eq!(created.tag, "Synthwave");
        assert_eq!(created.media_kind, SmartPlaylistMediaKind::Audio);
        assert_eq!(created.watched, SmartPlaylistWatched::Unwatched);
        assert_eq!(created.resume, SmartPlaylistResume::InProgress);
        assert_eq!(created.min_play_count, Some(2));
        assert_eq!(created.min_duration_secs, Some(60));
        assert_eq!(created.max_duration_secs, Some(300));
        assert_eq!(created.added_within_days, Some(30));
        assert_eq!(created.sort, SmartPlaylistSort::MostPlayed);
        assert_eq!(created.limit, 25);
        assert!(created.created_at > 0);
        assert!(created.updated_at >= created.created_at);
        assert_eq!(created.draft(), {
            let mut expected = draft.clone();
            expected.name = "Night Drive".into();
            expected.query = "synth".into();
            expected.tag = "Synthwave".into();
            expected
        });
        assert_eq!(
            db.list_custom_smart_playlists()
                .unwrap()
                .into_iter()
                .map(|rule| rule.name)
                .collect::<Vec<_>>(),
            vec!["Night Drive"]
        );
        assert_eq!(
            db.custom_smart_playlist_by_name("Night Drive")
                .unwrap()
                .unwrap()
                .id,
            created.id
        );
        assert!(
            db.custom_smart_playlist_by_name("night drive")
                .unwrap()
                .is_none()
        );
        assert!(db.custom_smart_playlist(created.id).unwrap().is_some());
        assert!(db.custom_smart_playlist(9_999).unwrap().is_none());

        // Duplicate names (after trimming) are rejected on create and update.
        let duplicate = CustomSmartPlaylistDraft {
            name: " Night Drive ".into(),
            ..CustomSmartPlaylistDraft::default()
        };
        assert!(matches!(
            db.create_custom_smart_playlist(&duplicate),
            Err(CoreError::InvalidInput(_))
        ));
        let second = db
            .create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                name: "Second".into(),
                ..CustomSmartPlaylistDraft::default()
            })
            .unwrap();
        let rename = CustomSmartPlaylistDraft {
            name: "Night Drive".into(),
            ..CustomSmartPlaylistDraft::default()
        };
        assert!(matches!(
            db.update_custom_smart_playlist(second.id, &rename),
            Err(CoreError::InvalidInput(_))
        ));

        // Update validates input, reports missing ids and persists fields.
        let blank = CustomSmartPlaylistDraft {
            name: "  ".into(),
            ..CustomSmartPlaylistDraft::default()
        };
        assert!(matches!(
            db.update_custom_smart_playlist(created.id, &blank),
            Err(CoreError::InvalidInput(_))
        ));
        let bad_limit = CustomSmartPlaylistDraft {
            name: "Night Drive".into(),
            limit: 0,
            ..CustomSmartPlaylistDraft::default()
        };
        assert!(matches!(
            db.update_custom_smart_playlist(created.id, &bad_limit),
            Err(CoreError::InvalidInput(_))
        ));
        let bad_duration_range = CustomSmartPlaylistDraft {
            name: "Night Drive".into(),
            min_duration_secs: Some(120),
            max_duration_secs: Some(60),
            ..CustomSmartPlaylistDraft::default()
        };
        assert!(matches!(
            db.create_custom_smart_playlist(&bad_duration_range),
            Err(CoreError::InvalidInput(message)) if message.contains("duration")
        ));
        assert!(matches!(
            db.update_custom_smart_playlist(created.id, &bad_duration_range),
            Err(CoreError::InvalidInput(_))
        ));
        let zero_added_days = CustomSmartPlaylistDraft {
            name: "Night Drive".into(),
            added_within_days: Some(0),
            ..CustomSmartPlaylistDraft::default()
        };
        assert!(matches!(
            db.create_custom_smart_playlist(&zero_added_days),
            Err(CoreError::InvalidInput(message)) if message.contains("added within days")
        ));
        assert!(
            !db.update_custom_smart_playlist(
                9_999,
                &CustomSmartPlaylistDraft {
                    name: "Missing".into(),
                    ..CustomSmartPlaylistDraft::default()
                }
            )
            .unwrap()
        );
        let updated_draft = CustomSmartPlaylistDraft {
            name: "Early Morning".into(),
            media_kind: SmartPlaylistMediaKind::Video,
            query: "   ".into(),
            tag: String::new(),
            watched: SmartPlaylistWatched::Watched,
            resume: SmartPlaylistResume::NotInProgress,
            min_play_count: None,
            min_duration_secs: Some(10),
            max_duration_secs: Some(10),
            added_within_days: Some(7),
            sort: SmartPlaylistSort::Duration,
            limit: 1,
            excluded_tags: String::new(),
            require_all_tags: true,
            folder_ids: Vec::new(),
            folder_scope: SmartPlaylistFolderScope::Any,
        };
        assert!(
            db.update_custom_smart_playlist(created.id, &updated_draft)
                .unwrap()
        );
        let updated = db.custom_smart_playlist(created.id).unwrap().unwrap();
        assert_eq!(updated.name, "Early Morning");
        assert_eq!(updated.media_kind, SmartPlaylistMediaKind::Video);
        assert_eq!(updated.query, "");
        assert_eq!(updated.tag, "");
        assert_eq!(updated.watched, SmartPlaylistWatched::Watched);
        assert_eq!(updated.resume, SmartPlaylistResume::NotInProgress);
        assert_eq!(updated.min_play_count, None);
        assert_eq!(updated.min_duration_secs, Some(10));
        assert_eq!(updated.max_duration_secs, Some(10));
        assert_eq!(updated.added_within_days, Some(7));
        assert_eq!(updated.sort, SmartPlaylistSort::Duration);
        assert_eq!(updated.limit, 1);
        assert!(updated.updated_at >= created.updated_at);

        // SQL metacharacters are stored and matched literally as parameters.
        let injection_name = "x'); DROP TABLE library_items; --";
        let injection = db
            .create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                name: injection_name.into(),
                query: "' OR '1'='1".into(),
                ..CustomSmartPlaylistDraft::default()
            })
            .unwrap();
        assert_eq!(injection.name, injection_name);
        assert!(matches!(
            db.create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                name: injection_name.into(),
                ..CustomSmartPlaylistDraft::default()
            }),
            Err(CoreError::InvalidInput(_))
        ));
        assert_eq!(
            db.custom_smart_playlist_by_name(injection_name)
                .unwrap()
                .unwrap()
                .id,
            injection.id
        );
        assert!(
            db.query_custom_smart_playlist(&injection)
                .unwrap()
                .is_empty()
        );
        // Both tables still exist and work after the injection-style name.
        assert!(db.list_library_items(None, "", 10).unwrap().is_empty());
        assert_eq!(db.list_custom_smart_playlists().unwrap().len(), 3);

        assert!(db.delete_custom_smart_playlist(injection.id).unwrap());
        assert!(!db.delete_custom_smart_playlist(injection.id).unwrap());
        assert!(db.delete_custom_smart_playlist(second.id).unwrap());
        assert!(db.delete_custom_smart_playlist(created.id).unwrap());
        assert!(db.list_custom_smart_playlists().unwrap().is_empty());
    }

    #[test]
    fn custom_smart_playlist_rules_filter_sort_and_escape_like_wildcards() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/rules").unwrap();
        let make_item = |uri: &str,
                         title: &str,
                         artist: &str,
                         album: &str,
                         kind: MediaKind,
                         duration: Option<f64>| {
            let mut item = scanned_item(uri, title, kind);
            item.artist = Some(artist.into());
            item.album = Some(album.into());
            item.duration_secs = duration;
            item
        };
        let items = vec![
            make_item(
                "/media/rules/song-100pct.flac",
                "100% Pure",
                "Alpha",
                "Gold",
                MediaKind::Audio,
                Some(180.0),
            ),
            make_item(
                "/media/rules/under_score.flac",
                "Under_Score",
                "Beta",
                "Silver",
                MediaKind::Audio,
                Some(90.0),
            ),
            make_item(
                "/media/rules/video-one.mp4",
                "Ocean Video",
                "Gamma",
                "Blue",
                MediaKind::Video,
                Some(300.0),
            ),
            make_item(
                "/media/rules/video-two.mp4",
                "Ocean Sequel",
                "Alpha",
                "Blue",
                MediaKind::Video,
                Some(60.0),
            ),
            make_item(
                "/media/rules/video-three.mp4",
                "Mountain",
                "Delta",
                "Green",
                MediaKind::Video,
                Some(500.0),
            ),
            make_item(
                "/media/rules/video-1000.mp4",
                "1000 Points",
                "Gamma",
                "Blue",
                MediaKind::Video,
                Some(120.0),
            ),
            make_item(
                "/media/rules/video-undone.mp4",
                "Under Score",
                "Beta",
                "Blue",
                MediaKind::Video,
                Some(240.0),
            ),
            make_item(
                "/media/rules/video-nodur.mp4",
                "No Duration",
                "Gamma",
                "Green",
                MediaKind::Video,
                None,
            ),
        ];
        db.sync_folder_items(folder.id, &items).unwrap();
        for (uri, added_at) in [
            ("/media/rules/song-100pct.flac", 100_i64),
            ("/media/rules/under_score.flac", 200),
            ("/media/rules/video-one.mp4", 300),
            ("/media/rules/video-two.mp4", 400),
            ("/media/rules/video-three.mp4", 500),
            ("/media/rules/video-1000.mp4", 600),
            ("/media/rules/video-undone.mp4", 700),
            ("/media/rules/video-nodur.mp4", 800),
        ] {
            db.conn
                .execute(
                    "UPDATE library_items SET added_at = ?2 WHERE uri = ?1",
                    params![uri, added_at],
                )
                .unwrap();
        }

        for _ in 0..5 {
            db.record_play("/media/rules/song-100pct.flac", "100% Pure", 180.0)
                .unwrap();
        }
        for _ in 0..3 {
            db.record_play("/media/rules/video-two.mp4", "Ocean Sequel", 60.0)
                .unwrap();
        }
        db.save_position(
            "/media/rules/video-two.mp4",
            "Ocean Sequel",
            10.0,
            60.0,
            None,
            None,
            None,
        )
        .unwrap();
        db.record_play("/media/rules/video-one.mp4", "Ocean Video", 300.0)
            .unwrap();
        db.save_position_with_watched(
            "/media/rules/video-one.mp4",
            "Ocean Video",
            300.0,
            300.0,
            None,
            None,
            None,
            true,
        )
        .unwrap();
        db.save_position_with_watched(
            "/media/rules/video-three.mp4",
            "Mountain",
            480.0,
            500.0,
            None,
            None,
            None,
            false,
        )
        .unwrap();
        for (uri, updated_at) in [
            ("/media/rules/song-100pct.flac", 5_000_i64),
            ("/media/rules/video-two.mp4", 3_000),
            ("/media/rules/video-one.mp4", 2_000),
            ("/media/rules/video-three.mp4", 1_000),
        ] {
            db.conn
                .execute(
                    "UPDATE playback_history SET updated_at = ?2 WHERE uri = ?1",
                    params![uri, updated_at],
                )
                .unwrap();
        }

        let titles_for = |draft: &CustomSmartPlaylistDraft| {
            let rule = db.create_custom_smart_playlist(draft).unwrap();
            let titles = db
                .custom_smart_playlist_items(rule.id)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>();
            db.delete_custom_smart_playlist(rule.id).unwrap();
            titles
        };
        let rule = |name: &str| CustomSmartPlaylistDraft {
            name: name.into(),
            ..CustomSmartPlaylistDraft::default()
        };

        // Default rule: all items, recently added first, capped at 50.
        let all = titles_for(&rule("All Recent"));
        assert_eq!(all.len(), 8);
        assert_eq!(all.first().map(String::as_str), Some("No Duration"));
        assert_eq!(all.last().map(String::as_str), Some("100% Pure"));

        // Media kind, query (title/artist/album/URI) and watched filters.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                media_kind: SmartPlaylistMediaKind::Audio,
                ..rule("Audio Only")
            }),
            vec!["Under_Score", "100% Pure"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                media_kind: SmartPlaylistMediaKind::Video,
                sort: SmartPlaylistSort::Title,
                ..rule("Video Only")
            }),
            vec![
                "1000 Points",
                "Mountain",
                "No Duration",
                "Ocean Sequel",
                "Ocean Video",
                "Under Score"
            ]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "OCEAN".into(),
                ..rule("Ocean")
            }),
            vec!["Ocean Sequel", "Ocean Video"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "alpha".into(),
                sort: SmartPlaylistSort::Title,
                ..rule("Alpha")
            }),
            vec!["100% Pure", "Ocean Sequel"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "blue".into(),
                media_kind: SmartPlaylistMediaKind::Audio,
                ..rule("Blue Audio")
            }),
            Vec::<String>::new()
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "blue".into(),
                sort: SmartPlaylistSort::Title,
                ..rule("Blue")
            }),
            vec!["1000 Points", "Ocean Sequel", "Ocean Video", "Under Score"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "VIDEO-THREE.MP4".into(),
                ..rule("Uri Search")
            }),
            vec!["Mountain"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                watched: SmartPlaylistWatched::Watched,
                ..rule("Watched")
            }),
            vec!["Mountain", "Ocean Video"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                media_kind: SmartPlaylistMediaKind::Video,
                watched: SmartPlaylistWatched::Unwatched,
                sort: SmartPlaylistSort::Title,
                ..rule("Unwatched Videos")
            }),
            vec!["1000 Points", "No Duration", "Ocean Sequel", "Under Score"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "ocean".into(),
                watched: SmartPlaylistWatched::Unwatched,
                ..rule("Unwatched Ocean")
            }),
            vec!["Ocean Sequel"]
        );

        // `%` and `_` are escaped as literals, and quotes are parameterized.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "100%".into(),
                ..rule("Percent")
            }),
            vec!["100% Pure"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "_".into(),
                ..rule("Underscore")
            }),
            vec!["Under_Score"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                query: "' OR '1'='1".into(),
                ..rule("Injection")
            }),
            Vec::<String>::new()
        );

        // Minimum play count and Most Played ordering.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                min_play_count: Some(3),
                sort: SmartPlaylistSort::MostPlayed,
                ..rule("Played 3+")
            }),
            vec!["100% Pure", "Ocean Sequel"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                min_play_count: Some(1),
                sort: SmartPlaylistSort::MostPlayed,
                ..rule("Played")
            }),
            vec!["100% Pure", "Ocean Sequel", "Ocean Video", "Mountain"]
        );

        // Title/duration sorts and bounded limit.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                sort: SmartPlaylistSort::Title,
                limit: 2,
                ..rule("Limited")
            }),
            vec!["100% Pure", "1000 Points"]
        );
        let duration_sorted = titles_for(&CustomSmartPlaylistDraft {
            sort: SmartPlaylistSort::Duration,
            ..rule("Duration")
        });
        assert_eq!(
            duration_sorted.first().map(String::as_str),
            Some("Mountain")
        );
        assert_eq!(
            duration_sorted.last().map(String::as_str),
            Some("No Duration")
        );
        assert_eq!(
            duration_sorted,
            vec![
                "Mountain",
                "Ocean Video",
                "Under Score",
                "100% Pure",
                "1000 Points",
                "Under_Score",
                "Ocean Sequel",
                "No Duration"
            ]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                limit: 500,
                ..rule("Max Limit")
            })
            .len(),
            8
        );
    }

    #[test]
    fn schema_v10_migrates_to_v11_preserving_rules_and_is_idempotent() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    total_watch_secs REAL NOT NULL DEFAULT 0.0,
                    watched INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL,
                    added_at INTEGER,
                    video_width INTEGER,
                    video_height INTEGER
                );
                CREATE TABLE media_tags (
                    uri TEXT NOT NULL,
                    tag TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    PRIMARY KEY (uri, tag)
                );
                CREATE TABLE custom_smart_playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    media_kind TEXT NOT NULL DEFAULT 'any',
                    search_query TEXT NOT NULL DEFAULT '',
                    watched TEXT NOT NULL DEFAULT 'any',
                    min_play_count INTEGER,
                    sort TEXT NOT NULL DEFAULT 'recently_added',
                    item_limit INTEGER NOT NULL DEFAULT 50,
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                INSERT INTO playback_history
                    (uri, title, duration_secs, last_position_secs, play_count, updated_at)
                VALUES ('/media/old.mp4', 'Old Video', 100.0, 42.0, 2, 1700000000000);
                INSERT INTO library_folders (path, added_at, last_scanned_at)
                VALUES ('/media', 10, 20);
                INSERT INTO library_items
                    (folder_id, uri, title, media_kind, duration_secs, scanned_at, added_at)
                VALUES (1, '/media/old.mp4', 'Old Video', 'video', 100.0, 20, 10);
                INSERT INTO media_tags (uri, tag, created_at)
                VALUES ('/media/old.mp4', 'favorite', 1700000000000);
                INSERT INTO custom_smart_playlists
                    (name, media_kind, search_query, watched, min_play_count, sort, item_limit, created_at, updated_at)
                VALUES ('Legacy Rule', 'video', 'old', 'any', 1, 'title', 50, 100, 100);
                PRAGMA user_version = 10;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 12);
        assert_eq!(version, SCHEMA_VERSION);

        let columns: Vec<String> = db
            .conn
            .prepare("PRAGMA table_info(custom_smart_playlists)")
            .unwrap()
            .query_map([], |row| row.get(1))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        for expected in [
            "tag",
            "min_duration_secs",
            "max_duration_secs",
            "added_within_days",
            "resume",
            "excluded_tags",
            "require_all_tags",
            "folder_scope",
        ] {
            assert!(
                columns.iter().any(|name| name == expected),
                "missing column {expected}"
            );
        }

        // Existing v10 rules keep their behavior through defaulted new fields.
        let rules = db.list_custom_smart_playlists().unwrap();
        assert_eq!(rules.len(), 1);
        let legacy = &rules[0];
        assert_eq!(legacy.name, "Legacy Rule");
        assert_eq!(legacy.query, "old");
        assert_eq!(legacy.tag, "");
        assert_eq!(legacy.resume, SmartPlaylistResume::Any);
        assert_eq!(legacy.min_duration_secs, None);
        assert_eq!(legacy.max_duration_secs, None);
        assert_eq!(legacy.added_within_days, None);
        assert_eq!(legacy.excluded_tags, "");
        assert!(legacy.require_all_tags);
        assert_eq!(legacy.folder_scope, SmartPlaylistFolderScope::Any);
        assert!(legacy.folder_ids.is_empty());
        let items = db.custom_smart_playlist_items(legacy.id).unwrap();
        assert_eq!(
            items
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Old Video"]
        );

        // The v11 rule-column helper is idempotent, and new filters persist.
        ensure_custom_smart_playlist_rule_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_rule_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_scope_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_scope_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_folders_table(&db.conn).unwrap();
        ensure_custom_smart_playlist_folders_table(&db.conn).unwrap();
        let extended = db
            .create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                name: "Extended Rule".into(),
                media_kind: SmartPlaylistMediaKind::Video,
                query: "old".into(),
                tag: "#favorite".into(),
                watched: SmartPlaylistWatched::Any,
                resume: SmartPlaylistResume::NotInProgress,
                min_play_count: Some(1),
                min_duration_secs: Some(30),
                max_duration_secs: Some(120),
                added_within_days: Some(365),
                sort: SmartPlaylistSort::Title,
                limit: 10,
                excluded_tags: String::new(),
                require_all_tags: true,
                folder_ids: Vec::new(),
                folder_scope: SmartPlaylistFolderScope::Any,
            })
            .unwrap();
        assert_eq!(extended.tag, "favorite");
        assert_eq!(extended.resume, SmartPlaylistResume::NotInProgress);
        assert_eq!(extended.min_duration_secs, Some(30));
        assert_eq!(extended.max_duration_secs, Some(120));
        assert_eq!(extended.added_within_days, Some(365));

        drop(db);
        let reopened = LibraryDb::open(&path).unwrap();
        let version: i64 = reopened
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 12);
        let rules = reopened.list_custom_smart_playlists().unwrap();
        assert_eq!(rules.len(), 2);
        let legacy = rules
            .iter()
            .find(|rule| rule.name == "Legacy Rule")
            .unwrap();
        assert_eq!(legacy.tag, "");
        assert_eq!(legacy.resume, SmartPlaylistResume::Any);
        assert_eq!(legacy.min_duration_secs, None);
        assert_eq!(legacy.max_duration_secs, None);
        assert_eq!(legacy.added_within_days, None);
        assert_eq!(legacy.excluded_tags, "");
        assert!(legacy.require_all_tags);
        assert_eq!(legacy.folder_scope, SmartPlaylistFolderScope::Any);
        assert!(legacy.folder_ids.is_empty());
        let extended = rules
            .iter()
            .find(|rule| rule.name == "Extended Rule")
            .unwrap();
        assert_eq!(extended.tag, "favorite");
        assert_eq!(extended.resume, SmartPlaylistResume::NotInProgress);
        assert_eq!(extended.min_duration_secs, Some(30));
        assert_eq!(extended.max_duration_secs, Some(120));
        assert_eq!(extended.added_within_days, Some(365));
    }

    #[test]
    fn custom_smart_playlist_extended_rules_filter_individually_and_combined() {
        let db = LibraryDb::open_in_memory().unwrap();
        let folder = db.add_library_folder("/media/extended").unwrap();
        let make_item =
            |uri: &str, title: &str, artist: &str, kind: MediaKind, duration: Option<f64>| {
                let mut item = scanned_item(uri, title, kind);
                item.artist = Some(artist.into());
                item.album = Some("Album".into());
                item.duration_secs = duration;
                item
            };
        let items = vec![
            make_item(
                "/media/extended/one.mp4",
                "One",
                "Alpha",
                MediaKind::Video,
                Some(120.0),
            ),
            make_item(
                "/media/extended/two.flac",
                "Two",
                "Beta",
                MediaKind::Audio,
                Some(45.0),
            ),
            make_item(
                "/media/extended/three.mp4",
                "Three",
                "Gamma",
                MediaKind::Video,
                Some(600.0),
            ),
            make_item(
                "/media/extended/four.flac",
                "Four",
                "Delta",
                MediaKind::Audio,
                Some(20.0),
            ),
            make_item(
                "/media/extended/five.mp4",
                "Five",
                "Epsilon",
                MediaKind::Video,
                None,
            ),
        ];
        db.sync_folder_items(folder.id, &items).unwrap();

        let now = now_millis();
        for (uri, days_ago) in [
            ("/media/extended/one.mp4", 2_i64),
            ("/media/extended/two.flac", 15),
            ("/media/extended/three.mp4", 45),
            ("/media/extended/four.flac", 100),
        ] {
            db.conn
                .execute(
                    "UPDATE library_items SET added_at = ?2 WHERE uri = ?1",
                    params![uri, now - days_ago * 86_400_000],
                )
                .unwrap();
        }
        // Five relies on the scanned_at fallback for its date-added window.
        db.conn
            .execute(
                "UPDATE library_items SET added_at = NULL WHERE uri = '/media/extended/five.mp4'",
                [],
            )
            .unwrap();

        db.add_tag("/media/extended/one.mp4", "favorite").unwrap();
        db.add_tag("/media/extended/two.flac", "chill").unwrap();
        db.add_tag("/media/extended/three.mp4", "#favorite")
            .unwrap();
        db.add_tag("/media/extended/five.mp4", "FAVORITE").unwrap();

        db.save_position(
            "/media/extended/one.mp4",
            "One",
            30.0,
            120.0,
            None,
            None,
            None,
        )
        .unwrap();
        db.save_position(
            "/media/extended/two.flac",
            "Two",
            45.0,
            45.0,
            None,
            None,
            None,
        )
        .unwrap();
        db.save_position(
            "/media/extended/four.flac",
            "Four",
            2.0,
            20.0,
            None,
            None,
            None,
        )
        .unwrap();
        db.save_position(
            "/media/extended/five.mp4",
            "Five",
            40.0,
            100.0,
            None,
            None,
            None,
        )
        .unwrap();

        let titles_for = |draft: &CustomSmartPlaylistDraft| {
            let rule = db.create_custom_smart_playlist(draft).unwrap();
            let titles = db
                .custom_smart_playlist_items(rule.id)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>();
            db.delete_custom_smart_playlist(rule.id).unwrap();
            titles
        };
        let rule = |name: &str| CustomSmartPlaylistDraft {
            name: name.into(),
            sort: SmartPlaylistSort::Title,
            ..CustomSmartPlaylistDraft::default()
        };

        // Tag filter is normalized and matched case-insensitively.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                tag: " #FAVORITE ".into(),
                ..rule("Tagged")
            }),
            vec!["Five", "One", "Three"]
        );
        assert!(
            titles_for(&CustomSmartPlaylistDraft {
                tag: "missing".into(),
                ..rule("Missing Tag")
            })
            .is_empty()
        );

        // Duration bounds exclude unknown durations and honor each endpoint.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                min_duration_secs: Some(60),
                max_duration_secs: Some(200),
                ..rule("Duration Range")
            }),
            vec!["One"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                min_duration_secs: Some(30),
                ..rule("Min Duration")
            }),
            vec!["One", "Three", "Two"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                max_duration_secs: Some(50),
                ..rule("Max Duration")
            }),
            vec!["Four", "Two"]
        );

        // Relative date-added windows include scanned_at fallback rows.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                added_within_days: Some(7),
                ..rule("Added 7d")
            }),
            vec!["Five", "One"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                added_within_days: Some(20),
                ..rule("Added 20d")
            }),
            vec!["Five", "One", "Two"]
        );

        // Resume state reuses the same predicate as recent_in_progress.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                resume: SmartPlaylistResume::InProgress,
                ..rule("In Progress")
            }),
            vec!["Five", "One"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                resume: SmartPlaylistResume::NotInProgress,
                ..rule("Not In Progress")
            }),
            vec!["Four", "Three", "Two"]
        );

        // Combined extended filters narrow to a single matching item.
        let combined = CustomSmartPlaylistDraft {
            media_kind: SmartPlaylistMediaKind::Video,
            tag: "favorite".into(),
            watched: SmartPlaylistWatched::Unwatched,
            resume: SmartPlaylistResume::InProgress,
            min_play_count: Some(1),
            min_duration_secs: Some(100),
            max_duration_secs: Some(700),
            added_within_days: Some(10),
            ..rule("Combined")
        };
        assert_eq!(titles_for(&combined), vec!["One"]);
        let preview = db.preview_custom_smart_playlist(&combined).unwrap();
        assert_eq!(
            preview
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            vec!["One"]
        );

        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                media_kind: SmartPlaylistMediaKind::Audio,
                resume: SmartPlaylistResume::NotInProgress,
                max_duration_secs: Some(100),
                added_within_days: Some(120),
                ..rule("Combined Audio")
            }),
            vec!["Four", "Two"]
        );

        // Preview validates the same eager rules as persistence.
        let invalid = CustomSmartPlaylistDraft {
            min_duration_secs: Some(90),
            max_duration_secs: Some(30),
            ..rule("Invalid Preview")
        };
        assert!(matches!(
            db.preview_custom_smart_playlist(&invalid),
            Err(CoreError::InvalidInput(_))
        ));
    }

    #[test]
    fn schema_v11_migrates_to_v12_preserving_rules_and_scope_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.db");
        {
            let conn = Connection::open(&path).unwrap();
            conn.execute_batch(
                r#"
                CREATE TABLE playback_history (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    duration_secs REAL NOT NULL DEFAULT 0.0,
                    last_position_secs REAL NOT NULL DEFAULT 0.0,
                    last_audio_track INTEGER,
                    last_sub_track INTEGER,
                    last_secondary_sub_track INTEGER,
                    play_count INTEGER NOT NULL DEFAULT 1,
                    updated_at INTEGER NOT NULL,
                    total_watch_secs REAL NOT NULL DEFAULT 0.0,
                    watched INTEGER NOT NULL DEFAULT 0
                );
                CREATE TABLE library_folders (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    path TEXT NOT NULL UNIQUE,
                    added_at INTEGER NOT NULL,
                    last_scanned_at INTEGER
                );
                CREATE TABLE library_items (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    uri TEXT NOT NULL UNIQUE,
                    title TEXT NOT NULL DEFAULT '',
                    artist TEXT,
                    album TEXT,
                    media_kind TEXT NOT NULL DEFAULT 'video',
                    duration_secs REAL,
                    file_size INTEGER,
                    modified_at INTEGER,
                    scanned_at INTEGER NOT NULL,
                    added_at INTEGER,
                    video_width INTEGER,
                    video_height INTEGER
                );
                CREATE TABLE library_folder_items (
                    folder_id INTEGER NOT NULL REFERENCES library_folders(id) ON DELETE CASCADE,
                    item_id INTEGER NOT NULL REFERENCES library_items(id) ON DELETE CASCADE,
                    PRIMARY KEY (folder_id, item_id)
                );
                CREATE TABLE media_tags (
                    uri TEXT NOT NULL,
                    tag TEXT NOT NULL,
                    created_at INTEGER NOT NULL,
                    PRIMARY KEY (uri, tag)
                );
                CREATE TABLE custom_smart_playlists (
                    id INTEGER PRIMARY KEY AUTOINCREMENT,
                    name TEXT NOT NULL UNIQUE,
                    media_kind TEXT NOT NULL DEFAULT 'any',
                    search_query TEXT NOT NULL DEFAULT '',
                    watched TEXT NOT NULL DEFAULT 'any',
                    min_play_count INTEGER,
                    sort TEXT NOT NULL DEFAULT 'recently_added',
                    item_limit INTEGER NOT NULL DEFAULT 50,
                    tag TEXT NOT NULL DEFAULT '',
                    min_duration_secs INTEGER,
                    max_duration_secs INTEGER,
                    added_within_days INTEGER,
                    resume TEXT NOT NULL DEFAULT 'any',
                    created_at INTEGER NOT NULL,
                    updated_at INTEGER NOT NULL
                );
                INSERT INTO library_folders (path, added_at, last_scanned_at)
                VALUES ('/media/v11', 10, 20);
                INSERT INTO library_items
                    (folder_id, uri, title, media_kind, duration_secs, scanned_at, added_at)
                VALUES (1, '/media/v11/old.mp4', 'Old Video', 'video', 100.0, 20, 10);
                INSERT INTO library_folder_items (folder_id, item_id) VALUES (1, 1);
                INSERT INTO media_tags (uri, tag, created_at)
                VALUES ('/media/v11/old.mp4', 'Favorite', 1700000000000);
                INSERT INTO custom_smart_playlists
                    (name, media_kind, search_query, watched, min_play_count, sort, item_limit,
                     tag, min_duration_secs, max_duration_secs, added_within_days, resume,
                     created_at, updated_at)
                VALUES ('V11 Rule', 'video', '', 'any', NULL, 'recently_added', 50,
                        'favorite', NULL, NULL, NULL, 'any', 100, 100);
                PRAGMA user_version = 11;
                "#,
            )
            .unwrap();
        }
        let db = LibraryDb::open(&path).unwrap();
        let version: i64 = db
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 12);
        assert_eq!(version, SCHEMA_VERSION);

        let rules = db.list_custom_smart_playlists().unwrap();
        assert_eq!(rules.len(), 1);
        let legacy = &rules[0];
        assert_eq!(legacy.name, "V11 Rule");
        assert_eq!(legacy.tag, "favorite");
        assert_eq!(legacy.excluded_tags, "");
        assert!(legacy.require_all_tags);
        assert!(legacy.folder_ids.is_empty());
        assert_eq!(legacy.folder_scope, SmartPlaylistFolderScope::Any);
        assert_eq!(
            db.custom_smart_playlist_items(legacy.id)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>(),
            vec!["Old Video"]
        );

        // The v12 helpers are idempotent and preserve existing rule queries.
        ensure_custom_smart_playlist_scope_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_scope_columns(&db.conn).unwrap();
        ensure_custom_smart_playlist_folders_table(&db.conn).unwrap();
        ensure_custom_smart_playlist_folders_table(&db.conn).unwrap();
        let folder_id = db.list_library_folders().unwrap()[0].id;
        let scoped = db
            .create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                name: "Scoped Rule".into(),
                media_kind: SmartPlaylistMediaKind::Video,
                query: "old".into(),
                tag: "#Favorite".into(),
                excluded_tags: "#Blocked, favorite".into(),
                require_all_tags: false,
                watched: SmartPlaylistWatched::Any,
                resume: SmartPlaylistResume::Any,
                min_play_count: None,
                min_duration_secs: None,
                max_duration_secs: None,
                added_within_days: None,
                sort: SmartPlaylistSort::Title,
                limit: 10,
                folder_ids: vec![folder_id, folder_id],
                folder_scope: SmartPlaylistFolderScope::All,
            })
            .unwrap();
        assert_eq!(scoped.tag, "Favorite");
        assert_eq!(scoped.excluded_tags, "Blocked, favorite");
        assert!(!scoped.require_all_tags);
        assert_eq!(scoped.folder_ids, vec![folder_id]);
        assert_eq!(scoped.folder_scope, SmartPlaylistFolderScope::All);
        // The exclusion wins over the inclusion for the same tag.
        assert!(
            db.custom_smart_playlist_items(scoped.id)
                .unwrap()
                .is_empty()
        );

        drop(db);
        let reopened = LibraryDb::open(&path).unwrap();
        let version: i64 = reopened
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 12);
        let rules = reopened.list_custom_smart_playlists().unwrap();
        assert_eq!(rules.len(), 2);
        let legacy = rules.iter().find(|rule| rule.name == "V11 Rule").unwrap();
        assert_eq!(legacy.tag, "favorite");
        assert!(legacy.require_all_tags);
        assert_eq!(legacy.folder_scope, SmartPlaylistFolderScope::Any);
        assert!(legacy.folder_ids.is_empty());
        assert_eq!(
            reopened
                .custom_smart_playlist_items(legacy.id)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>(),
            vec!["Old Video"]
        );
        let scoped = rules
            .iter()
            .find(|rule| rule.name == "Scoped Rule")
            .unwrap();
        assert_eq!(scoped.excluded_tags, "Blocked, favorite");
        assert!(!scoped.require_all_tags);
        assert_eq!(scoped.folder_ids, vec![folder_id]);
        assert_eq!(scoped.folder_scope, SmartPlaylistFolderScope::All);
    }

    #[test]
    fn custom_smart_playlist_folder_scope_and_tag_modes_filter_and_survive_changes() {
        let db = LibraryDb::open_in_memory().unwrap();
        let outer = db.add_library_folder("/media/lib").unwrap();
        let inner = db.add_library_folder("/media/lib/movies").unwrap();
        let other = db.add_library_folder("/media/other").unwrap();
        let make_item = |uri: &str, title: &str, kind: MediaKind| {
            let mut item = scanned_item(uri, title, kind);
            item.artist = Some("Artist".into());
            item.album = Some("Album".into());
            item.duration_secs = Some(120.0);
            item
        };
        let song = make_item("/media/lib/song.flac", "Song", MediaKind::Audio);
        let film = make_item("/media/lib/movies/film.mp4", "Film", MediaKind::Video);
        let short = make_item("/media/lib/movies/short.mp4", "Short", MediaKind::Video);
        let podcast = make_item("/media/other/podcast.mp3", "Podcast", MediaKind::Audio);
        db.sync_folder_items(outer.id, &[song.clone(), film.clone(), short.clone()])
            .unwrap();
        db.sync_folder_items(inner.id, &[film.clone(), short.clone()])
            .unwrap();
        db.sync_folder_items(other.id, std::slice::from_ref(&podcast))
            .unwrap();

        db.add_tag("/media/lib/song.flac", "Chill").unwrap();
        db.add_tag("/media/lib/song.flac", "Road").unwrap();
        db.add_tag("/media/lib/movies/film.mp4", "road").unwrap();
        db.add_tag("/media/lib/movies/film.mp4", "FAVORITE")
            .unwrap();
        db.add_tag("/media/lib/movies/short.mp4", "road").unwrap();
        db.add_tag("/media/other/podcast.mp3", "chill").unwrap();

        let titles_for = |draft: &CustomSmartPlaylistDraft| {
            let rule = db.create_custom_smart_playlist(draft).unwrap();
            let titles = db
                .custom_smart_playlist_items(rule.id)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>();
            db.delete_custom_smart_playlist(rule.id).unwrap();
            titles
        };
        let rule = |name: &str| CustomSmartPlaylistDraft {
            name: name.into(),
            sort: SmartPlaylistSort::Title,
            ..CustomSmartPlaylistDraft::default()
        };

        // Unset folder scope preserves existing unfiltered behavior.
        assert_eq!(
            titles_for(&rule("All")),
            vec!["Film", "Podcast", "Short", "Song"]
        );

        // Folder scope "any" uses library_folder_items memberships, including
        // nested roots (Film/Short belong to both outer and inner).
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                folder_ids: vec![outer.id],
                ..rule("Outer")
            }),
            vec!["Film", "Short", "Song"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                folder_ids: vec![inner.id],
                ..rule("Inner")
            }),
            vec!["Film", "Short"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                folder_ids: vec![outer.id, other.id],
                ..rule("Outer Or Other")
            }),
            vec!["Film", "Podcast", "Short", "Song"]
        );

        // Folder scope "all" requires membership in every selected folder.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                folder_ids: vec![outer.id, inner.id],
                folder_scope: SmartPlaylistFolderScope::All,
                ..rule("Outer And Inner")
            }),
            vec!["Film", "Short"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                folder_ids: vec![outer.id, other.id],
                folder_scope: SmartPlaylistFolderScope::All,
                ..rule("Outer And Other")
            }),
            Vec::<String>::new()
        );

        // Nonexistent folder ids stay scoped and match nothing (they never
        // broaden to all library items).
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                folder_ids: vec![999_999],
                ..rule("Missing Folder")
            }),
            Vec::<String>::new()
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                folder_ids: vec![outer.id, 999_999],
                ..rule("Outer Or Missing")
            }),
            vec!["Film", "Short", "Song"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                folder_ids: vec![outer.id, 999_999],
                folder_scope: SmartPlaylistFolderScope::All,
                ..rule("Outer And Missing")
            }),
            Vec::<String>::new()
        );
        assert_eq!(
            db.preview_custom_smart_playlist(&CustomSmartPlaylistDraft {
                folder_ids: vec![999_999],
                ..rule("Preview Missing")
            })
            .unwrap(),
            Vec::new()
        );

        // Tag requirements: existing single tag, require-all, match-any and
        // exclusion are all case-insensitive and normalized.
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                tag: " #ROAD ".into(),
                ..rule("Legacy Tag")
            }),
            vec!["Film", "Short", "Song"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                tag: "road, FAVORITE".into(),
                ..rule("Require All")
            }),
            vec!["Film"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                tag: "road, favorite".into(),
                require_all_tags: false,
                ..rule("Match Any")
            }),
            vec!["Film", "Short", "Song"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                tag: "ROAD".into(),
                excluded_tags: "#favorite".into(),
                ..rule("Exclude Favorite")
            }),
            vec!["Short", "Song"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                excluded_tags: " #Chill , FAVORITE ".into(),
                ..rule("Exclude Only")
            }),
            vec!["Short"]
        );
        assert_eq!(
            titles_for(&CustomSmartPlaylistDraft {
                tag: "chill, road".into(),
                ..rule("Require Chill And Road")
            }),
            vec!["Song"]
        );
        let combined = CustomSmartPlaylistDraft {
            folder_ids: vec![inner.id],
            tag: "road".into(),
            excluded_tags: "FAVORITE".into(),
            ..rule("Combined Scope")
        };
        assert_eq!(titles_for(&combined), vec!["Short"]);
        assert_eq!(
            db.preview_custom_smart_playlist(&combined)
                .unwrap()
                .into_iter()
                .map(|item| item.title)
                .collect::<Vec<_>>(),
            vec!["Short"]
        );

        // Canonical normalization de-duplicates tags and folder ids.
        let normalized = db
            .create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                tag: " #Road ,  chill , ROAD ".into(),
                excluded_tags: "#Skip, road, SKIP".into(),
                folder_ids: vec![inner.id, outer.id, inner.id, 0, -4],
                folder_scope: SmartPlaylistFolderScope::All,
                ..rule("Normalized")
            })
            .unwrap();
        assert_eq!(normalized.tag, "Road, chill");
        assert_eq!(normalized.excluded_tags, "Skip, road");
        assert_eq!(normalized.folder_ids, vec![outer.id, inner.id]);
        assert_eq!(normalized.folder_scope, SmartPlaylistFolderScope::All);
        assert_eq!(normalized.draft().folder_ids, vec![outer.id, inner.id]);
        db.delete_custom_smart_playlist(normalized.id).unwrap();

        // Updating a rule replaces its folder selection and deleting a rule
        // cascades its selection rows.
        let saved = db
            .create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                folder_ids: vec![outer.id],
                ..rule("Editable Scope")
            })
            .unwrap();
        assert_eq!(db.custom_smart_playlist_items(saved.id).unwrap().len(), 3);
        assert!(
            db.update_custom_smart_playlist(
                saved.id,
                &CustomSmartPlaylistDraft {
                    folder_ids: vec![inner.id],
                    ..rule("Editable Scope")
                }
            )
            .unwrap()
        );
        let updated = db.custom_smart_playlist(saved.id).unwrap().unwrap();
        assert_eq!(updated.folder_ids, vec![inner.id]);
        assert_eq!(
            db.custom_smart_playlist_items(saved.id)
                .unwrap()
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Film", "Short"]
        );
        let join_rows: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM custom_smart_playlist_folders WHERE playlist_id = ?1",
                params![saved.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(join_rows, 1);
        assert!(db.delete_custom_smart_playlist(saved.id).unwrap());
        let join_rows: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM custom_smart_playlist_folders WHERE playlist_id = ?1",
                params![saved.id],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(join_rows, 0);

        // Deleting a selected library folder keeps the rule scoped to that
        // now-missing folder instead of expanding to all items.
        let deleted_scope = db
            .create_custom_smart_playlist(&CustomSmartPlaylistDraft {
                folder_ids: vec![other.id],
                ..rule("Deleted Folder")
            })
            .unwrap();
        assert_eq!(
            db.custom_smart_playlist_items(deleted_scope.id)
                .unwrap()
                .iter()
                .map(|item| item.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Podcast"]
        );
        assert!(db.remove_library_folder(other.id).unwrap());
        let retained = db.custom_smart_playlist(deleted_scope.id).unwrap().unwrap();
        assert_eq!(retained.folder_ids, vec![other.id]);
        assert!(
            db.custom_smart_playlist_items(deleted_scope.id)
                .unwrap()
                .is_empty()
        );
    }
}
