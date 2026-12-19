//! HarmonyOS P2 media library, history, playlists, favorites, tags and search
//! bridge contracts.
//!
//! All persistence goes through the shared `lumina-core` `LibraryDb` and
//! `PlaybackController` APIs; this module only owns the serde wire projections
//! consumed by the ArkTS shell plus the sandbox library scan orchestration that
//! reuses `lumina_core::library::{scan_library_folder, ExistingMediaFingerprint}`.
//! Pure media helpers (thumbnail dimensions/time buckets and probe metadata)
//! and the P2 platform capability shape are consumed from `lumina-mobile-core`
//! so mobile shells share one contract without duplicating domain logic.
//!
//! Library scans are intentionally synchronous and bounded: they operate on
//! local sandbox folders (absolute paths or `file://` URIs without `..`
//! traversal), recurse to `lumina_core::MAX_SCAN_DEPTH` (16), skip hidden
//! entries/non-media files/symlink cycles in the shared scanner, and index
//! audio metadata offline. Video duration/dimensions stay unknown until the
//! shared controller backfills them from playback metadata, which the
//! snapshot reports through the additive `probe` fields.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use lumina_core::{
    ControllerEvent, CustomSmartPlaylist, CustomSmartPlaylistDraft, FavoriteEntry, GlobalSearchHit,
    GlobalSearchKind, HistoryEntry, LibraryDb, LibraryFolder, LibraryItem, LibrarySortBy,
    MediaKind, MediaSource, OsdMessage, ParityCapabilities, ParityFeature, PlaybackController,
    PlaylistItem, ScannedMediaItem, SmartPlaylistKind, classify_media_path, decode_lyrics_bytes,
    parse_m3u, resume_decision, scan_library_folder,
};
use lumina_mobile_core::media::probe::VideoProbeMetadata;
use lumina_mobile_core::media::thumbnail::{thumbnail_bucket_width, thumbnail_dimensions};
use lumina_mobile_core::models::{LibraryScanProgress, LibraryScanStatus};
use serde::{Deserialize, Serialize};

use crate::avplayer::{AvPlayerCapabilities, validate_media_source};
use crate::backend::AvPlayerBackend;
use crate::bridge::BridgeAction;
use crate::subtitles::resolve_sandbox_path;

/// Default maximum number of indexed library items projected per snapshot.
pub const DEFAULT_LIBRARY_ITEM_LIMIT: usize = 500;
/// Hard upper bound applied to `LibraryFilter::limit`.
pub const MAX_LIBRARY_ITEM_LIMIT: usize = 5_000;
/// Default maximum number of history entries projected per snapshot.
pub const DEFAULT_HISTORY_LIMIT: usize = 200;
/// Hard upper bound applied to `query_history { limit }`.
pub const MAX_HISTORY_LIMIT: usize = 2_000;
/// Number of resumable history entries projected for continue-watching rows
/// (matches the Linux Welcome Continue Watching shelf limit of four cards).
pub const CONTINUE_WATCHING_LIMIT: usize = 4;
/// Snapshot favorite-list projection cap (actions like `play_favorites` still
/// operate on every stored favorite through the shared controller).
pub const MAX_FAVORITES_PROJECTION: usize = 500;
/// Snapshot saved-playlist projection cap (controller/DB actions are uncapped).
pub const MAX_SAVED_PLAYLISTS_PROJECTION: usize = 200;
/// Per-playlist item projection cap inside snapshots.
pub const MAX_SAVED_PLAYLIST_ITEMS_PROJECTION: usize = 500;
/// Snapshot custom-smart-playlist projection cap.
pub const MAX_CUSTOM_SMART_PLAYLISTS_PROJECTION: usize = 100;
/// Distinct tag chip projection cap.
pub const MAX_TAGS_PROJECTION: usize = 200;

/// Snapshot query/filter state retained per bridge session.
///
/// Query actions (`set_library_filter`, `query_history`, `query_favorites`,
/// `global_search`) update this state; snapshots re-project the shared
/// `LibraryDb` with the current filters so no parallel storage exists.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ContentSessionState {
    pub library_filter: LibraryFilter,
    pub history_limit: usize,
    pub favorites_query: String,
    pub global_search_query: String,
}

impl Default for ContentSessionState {
    fn default() -> Self {
        Self {
            library_filter: LibraryFilter::default(),
            history_limit: DEFAULT_HISTORY_LIMIT,
            favorites_query: String::new(),
            global_search_query: String::new(),
        }
    }
}

impl ContentSessionState {
    /// Trim and clamp session query fields to their documented bounds.
    pub fn normalized(mut self) -> Self {
        self.library_filter = self.library_filter.normalized();
        self.history_limit = normalize_history_limit(self.history_limit);
        self.favorites_query = self.favorites_query.trim().to_string();
        self.global_search_query = self.global_search_query.trim().to_string();
        self
    }
}

/// Library grid/list filter and sort state shared by actions and snapshots.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryFilter {
    #[serde(default)]
    pub kind: Option<MediaKind>,
    #[serde(default)]
    pub query: String,
    #[serde(default)]
    pub sort: LibrarySortBy,
    #[serde(default)]
    pub watched: Option<bool>,
    #[serde(default)]
    pub tag: Option<String>,
    #[serde(default = "default_library_item_limit")]
    pub limit: usize,
}

fn default_library_item_limit() -> usize {
    DEFAULT_LIBRARY_ITEM_LIMIT
}

impl Default for LibraryFilter {
    fn default() -> Self {
        Self {
            kind: None,
            query: String::new(),
            sort: LibrarySortBy::TitleAsc,
            watched: None,
            tag: None,
            limit: DEFAULT_LIBRARY_ITEM_LIMIT,
        }
    }
}

impl LibraryFilter {
    /// Normalize query/tag whitespace and clamp the item limit (`0` -> default).
    pub fn normalized(mut self) -> Self {
        self.query = self.query.trim().to_string();
        self.tag = self
            .tag
            .map(|tag| tag.trim().to_string())
            .filter(|tag| !tag.is_empty());
        self.limit = if self.limit == 0 {
            DEFAULT_LIBRARY_ITEM_LIMIT
        } else {
            self.limit.min(MAX_LIBRARY_ITEM_LIMIT)
        };
        self
    }
}

fn normalize_history_limit(limit: usize) -> usize {
    if limit == 0 {
        DEFAULT_HISTORY_LIMIT
    } else {
        limit.min(MAX_HISTORY_LIMIT)
    }
}

/// Snapshot projection of one monitored library folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LibraryFolderView {
    pub id: i64,
    pub path: String,
    pub added_at: i64,
    pub last_scanned_at: Option<i64>,
    pub item_count: u32,
}

impl From<LibraryFolder> for LibraryFolderView {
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

/// Persisted resume/progress fields for one library item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LibraryItemResumeView {
    pub position_secs: f64,
    pub duration_secs: f64,
    pub progress_percent: Option<f64>,
    /// True only when `lumina_core::resume_decision` accepts the saved
    /// position (ignores first 5 s and last 10 s of a known duration).
    pub resumable: bool,
    pub updated_at: Option<i64>,
    pub watched: bool,
}

/// Thumbnail contract metadata derived from the shared mobile helpers.
///
/// Actual frame extraction is not performed in pure Rust; `available` stays
/// `false` so the ArkTS grid renders an adaptive placeholder card with the
/// exact contract dimensions/time-bucket width instead of claiming an image
/// exists. Device thumbnail generation remains UNVERIFIED.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LibraryThumbnailView {
    pub width: u32,
    pub height: u32,
    pub bucket_width_secs: u64,
    pub available: bool,
}

/// Probe metadata status derived from the shared mobile probe DTO.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LibraryProbeView {
    pub duration_secs: Option<f64>,
    pub video_width: Option<u32>,
    pub video_height: Option<u32>,
    pub metadata_empty: bool,
}

/// Snapshot projection of one indexed library item.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct LibraryItemView {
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
    pub tags: Vec<String>,
    pub favorite: bool,
    pub resume: LibraryItemResumeView,
    pub thumbnail: LibraryThumbnailView,
    pub probe: LibraryProbeView,
}

/// Snapshot projection of one playback-history row.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct HistoryEntryView {
    pub uri: String,
    pub title: String,
    pub duration_secs: f64,
    pub position_secs: f64,
    pub progress_percent: Option<f64>,
    /// True only when the saved position passes the shared resume rule
    /// (first 5 s and last 10 s ignored for known durations).
    pub resumable: bool,
    pub watched: bool,
    pub audio_track: Option<i64>,
    pub subtitle_track: Option<i64>,
    pub secondary_subtitle_track: Option<i64>,
    pub play_count: u32,
    pub updated_at: i64,
    pub media_kind: Option<String>,
}

/// Snapshot projection of one item in a saved playlist.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedPlaylistItemView {
    pub uri: String,
    pub title: String,
    pub duration_secs: Option<f64>,
    pub start_secs: Option<f64>,
    pub end_secs: Option<f64>,
}

/// Snapshot projection of one saved user playlist including ordered items.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SavedPlaylistView {
    pub id: i64,
    pub name: String,
    pub item_count: u32,
    pub updated_at: i64,
    pub items: Vec<SavedPlaylistItemView>,
}

/// Snapshot projection of one favorite entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct FavoriteView {
    pub uri: String,
    pub title: String,
    pub media_kind: String,
    pub added_at: i64,
}

/// Snapshot projection of tags attached to one URI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct MediaTagView {
    pub uri: String,
    pub tags: Vec<String>,
}

/// Snapshot projection of one merged global-search hit with a localized
/// category key id from the Prism shared i18n catalog.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct GlobalSearchHitView {
    pub kind: String,
    pub category_key: String,
    pub title: String,
    pub uri: String,
    pub subtitle: String,
    pub playlist_id: Option<i64>,
    pub media_kind: Option<String>,
    pub duration_secs: Option<f64>,
    pub source: Option<MediaSource>,
}

/// Snapshot projection of one built-in smart playlist summary.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct SmartPlaylistView {
    pub kind: String,
    pub name_key: String,
    pub item_count: usize,
}

/// Snapshot projection of one custom smart playlist rule and match count.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CustomSmartPlaylistView {
    #[serde(flatten)]
    pub playlist: CustomSmartPlaylist,
    pub item_count: usize,
}

/// Snapshot projection of the latest library scan state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryScanView {
    pub status: String,
    pub total_files: u64,
    pub scanned_files: u64,
    pub imported_entries: u64,
    pub skipped_files: u64,
    pub failed_files: u64,
    pub progress_percent: Option<f64>,
    pub message: Option<String>,
    pub folder_id: Option<i64>,
}

impl Default for LibraryScanView {
    fn default() -> Self {
        Self {
            status: LibraryScanStatus::Idle.as_str().to_string(),
            total_files: 0,
            scanned_files: 0,
            imported_entries: 0,
            skipped_files: 0,
            failed_files: 0,
            progress_percent: None,
            message: None,
            folder_id: None,
        }
    }
}

impl LibraryScanView {
    /// Build the running scan view for `folder_id`.
    pub fn running(folder_id: Option<i64>) -> Self {
        let progress = LibraryScanProgress {
            status: LibraryScanStatus::Running,
            ..LibraryScanProgress::default()
        };
        Self::from_progress(&progress, folder_id)
    }

    /// Build a view from the shared mobile scan progress model.
    pub fn from_progress(progress: &LibraryScanProgress, folder_id: Option<i64>) -> Self {
        Self {
            status: progress.status.as_str().to_string(),
            total_files: progress.total_files,
            scanned_files: progress.scanned_files,
            imported_entries: progress.imported_entries,
            skipped_files: progress.skipped_files,
            failed_files: progress.failed_files,
            progress_percent: progress.progress_percent(),
            message: progress.message.clone(),
            folder_id,
        }
    }

    /// Completed/failed helper used by scan execution.
    pub fn completed(folder_id: i64, count: usize) -> Self {
        let progress = LibraryScanProgress {
            status: LibraryScanStatus::Completed,
            total_files: count as u64,
            scanned_files: count as u64,
            imported_entries: count as u64,
            skipped_files: 0,
            failed_files: 0,
            message: None,
        };
        Self::from_progress(&progress, Some(folder_id))
    }

    /// Failed helper carrying the diagnostic message.
    pub fn failed(folder_id: Option<i64>, message: String) -> Self {
        let progress = LibraryScanProgress {
            status: LibraryScanStatus::Failed,
            message: Some(message),
            ..LibraryScanProgress::default()
        };
        Self::from_progress(&progress, folder_id)
    }
}

/// Additive snapshot content flattened into `BridgeSnapshot` in snake_case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BridgeContentSnapshot {
    pub library_filter: LibraryFilter,
    pub library_folders: Vec<LibraryFolderView>,
    pub library_items: Vec<LibraryItemView>,
    pub library_item_match_count: usize,
    pub library_scan: LibraryScanView,
    pub history_limit: usize,
    pub history: Vec<HistoryEntryView>,
    pub continue_watching: Vec<HistoryEntryView>,
    pub saved_playlists: Vec<SavedPlaylistView>,
    pub favorites_query: String,
    pub favorites: Vec<FavoriteView>,
    pub media_tags: Vec<MediaTagView>,
    pub all_tags: Vec<String>,
    pub global_search_query: String,
    pub global_search: Vec<GlobalSearchHitView>,
    pub smart_playlists: Vec<SmartPlaylistView>,
    pub custom_smart_playlists: Vec<CustomSmartPlaylistView>,
}

impl Default for BridgeContentSnapshot {
    fn default() -> Self {
        Self {
            library_filter: LibraryFilter::default(),
            library_folders: Vec::new(),
            library_items: Vec::new(),
            library_item_match_count: 0,
            library_scan: LibraryScanView::default(),
            history_limit: DEFAULT_HISTORY_LIMIT,
            history: Vec::new(),
            continue_watching: Vec::new(),
            saved_playlists: Vec::new(),
            favorites_query: String::new(),
            favorites: Vec::new(),
            media_tags: Vec::new(),
            all_tags: Vec::new(),
            global_search_query: String::new(),
            global_search: Vec::new(),
            smart_playlists: Vec::new(),
            custom_smart_playlists: Vec::new(),
        }
    }
}

/// Project the shared controller/library database plus session query state into
/// the additive bridge content snapshot.
/// All internal lookups are bounded to the configured page/filter limits or
/// documented projection caps (`MAX_FAVORITES_PROJECTION`,
/// `MAX_SAVED_PLAYLISTS_PROJECTION`, `MAX_SAVED_PLAYLIST_ITEMS_PROJECTION`,
/// `MAX_CUSTOM_SMART_PLAYLISTS_PROJECTION`, `MAX_TAGS_PROJECTION`) so a
/// snapshot never loads unbounded history/favorites/tag tables. The NAPI bridge
/// additionally caches this projection via [`ContentSnapshotCache`] and only
/// recomputes it when content/query state changes.
pub fn project_bridge_content(
    controller: &PlaybackController,
    session: &ContentSessionState,
    scan: &LibraryScanView,
) -> BridgeContentSnapshot {
    let session = session.clone().normalized();
    let filter = session.library_filter.clone();
    let db = controller.db();

    let all_tags: Vec<String> = match db.list_tags() {
        Ok(tags) => tags.into_iter().take(MAX_TAGS_PROJECTION).collect(),
        Err(err) => {
            tracing::warn!(%err, "failed to list media tags");
            Vec::new()
        }
    };

    let library_items: Vec<LibraryItem> = match db.list_library_items_filtered(
        filter.kind,
        &filter.query,
        filter.sort,
        filter.watched,
        filter.tag.as_deref(),
        0..filter.limit,
    ) {
        Ok(items) => items,
        Err(err) => {
            tracing::warn!(%err, "failed to query filtered library items");
            Vec::new()
        }
    };
    let library_item_match_count = db
        .count_library_items_filtered(
            filter.kind,
            &filter.query,
            filter.watched,
            filter.tag.as_deref(),
        )
        .unwrap_or(library_items.len());

    let library_folders = controller
        .library_folders()
        .into_iter()
        .map(LibraryFolderView::from)
        .collect();

    let bounded_history = controller.history(session.history_limit);
    let history_by_uri: HashMap<String, HistoryEntry> = bounded_history
        .iter()
        .cloned()
        .map(|entry| (entry.uri.clone(), entry))
        .collect();

    let library_items: Vec<LibraryItemView> = library_items
        .into_iter()
        .map(|item| project_library_item(&item, db, &history_by_uri))
        .collect();

    let history: Vec<HistoryEntryView> = bounded_history
        .into_iter()
        .map(|entry| {
            let watched = db.is_watched(&entry.uri).unwrap_or(false);
            project_history_entry(entry, watched)
        })
        .collect();
    let continue_watching: Vec<HistoryEntryView> = controller
        .recent_in_progress(CONTINUE_WATCHING_LIMIT)
        .into_iter()
        .map(|entry| {
            let watched = db.is_watched(&entry.uri).unwrap_or(false);
            project_history_entry(entry, watched)
        })
        .collect();

    let saved_playlists: Vec<SavedPlaylistView> = controller
        .saved_playlists()
        .into_iter()
        .take(MAX_SAVED_PLAYLISTS_PROJECTION)
        .map(|record| {
            let items = controller
                .saved_playlist_items(record.id)
                .into_iter()
                .take(MAX_SAVED_PLAYLIST_ITEMS_PROJECTION)
                .map(project_saved_playlist_item)
                .collect();
            SavedPlaylistView {
                id: record.id,
                name: record.name,
                item_count: record.item_count,
                updated_at: record.updated_at,
                items,
            }
        })
        .collect();

    let favorites: Vec<FavoriteView> =
        match db.list_favorites(&session.favorites_query, MAX_FAVORITES_PROJECTION) {
            Ok(entries) => entries.into_iter().map(project_favorite).collect(),
            Err(err) => {
                tracing::warn!(%err, "failed to query favorites");
                Vec::new()
            }
        };

    let mut media_tags: Vec<MediaTagView> = library_items
        .iter()
        .filter(|item| !item.tags.is_empty())
        .map(|item| MediaTagView {
            uri: item.uri.clone(),
            tags: item.tags.clone(),
        })
        .collect();
    media_tags.sort_by(|a, b| a.uri.cmp(&b.uri));

    let global_search: Vec<GlobalSearchHitView> = if session.global_search_query.is_empty() {
        Vec::new()
    } else {
        controller
            .global_search(&session.global_search_query)
            .into_iter()
            .map(project_global_search_hit)
            .collect()
    };

    let smart_playlists: Vec<SmartPlaylistView> = SmartPlaylistKind::ALL
        .into_iter()
        .map(|kind| {
            let (kind_id, name_key) = smart_playlist_identity(kind);
            SmartPlaylistView {
                kind: kind_id.to_string(),
                name_key: name_key.to_string(),
                item_count: controller.smart_playlist_items(kind).len(),
            }
        })
        .collect();

    let custom_smart_playlists: Vec<CustomSmartPlaylistView> = controller
        .custom_smart_playlists()
        .into_iter()
        .take(MAX_CUSTOM_SMART_PLAYLISTS_PROJECTION)
        .map(|playlist| {
            let item_count = controller.custom_smart_playlist_items(playlist.id).len();
            CustomSmartPlaylistView {
                playlist,
                item_count,
            }
        })
        .collect();

    BridgeContentSnapshot {
        library_filter: filter,
        library_folders,
        library_items,
        library_item_match_count,
        library_scan: scan.clone(),
        history_limit: session.history_limit,
        history,
        continue_watching,
        saved_playlists,
        favorites_query: session.favorites_query,
        favorites,
        media_tags,
        all_tags,
        global_search_query: session.global_search_query,
        global_search,
        smart_playlists,
        custom_smart_playlists,
    }
}

/// Cached bridge content projection.
///
/// The ArkTS shell polls `snapshot()` every 250 ms; caching the content
/// projection and invalidating it only on content-changing actions/events
/// avoids repeated SQLite scans while keeping the wire snapshot current. The
/// cache is explicit because the NAPI bridge holds it alongside the singleton
/// controller and invalidates it from dispatch/poll/AVPlayer event handlers.
#[derive(Debug, Default)]
pub struct ContentSnapshotCache {
    cached: Option<BridgeContentSnapshot>,
    dirty: bool,
}

impl ContentSnapshotCache {
    /// Create an empty cache that recomputes on first access.
    pub fn new() -> Self {
        Self {
            cached: None,
            dirty: true,
        }
    }

    /// Mark the cached projection stale after any content/query mutation.
    pub fn invalidate(&mut self) {
        self.dirty = true;
    }

    /// Return the cached projection, recomputing from `controller` only when
    /// invalidated or empty.
    pub fn snapshot(
        &mut self,
        controller: &PlaybackController,
        session: &ContentSessionState,
        scan: &LibraryScanView,
    ) -> &BridgeContentSnapshot {
        if self.dirty || self.cached.is_none() {
            self.cached = Some(project_bridge_content(controller, session, scan));
            self.dirty = false;
        }
        // The branch above guarantees `cached` is populated.
        self.cached
            .as_ref()
            .expect("content snapshot cache must be populated")
    }
}

fn progress_percent(position: f64, duration: f64) -> Option<f64> {
    if duration.is_finite() && duration > 0.0 && position.is_finite() {
        Some((position / duration).clamp(0.0, 1.0) * 100.0)
    } else {
        None
    }
}

fn media_kind_from_uri(uri: &str) -> Option<MediaKind> {
    MediaSource::from_storage_uri(uri)
        .local_path()
        .and_then(classify_media_path)
}

fn project_library_item(
    item: &LibraryItem,
    db: &LibraryDb,
    history_by_uri: &HashMap<String, HistoryEntry>,
) -> LibraryItemView {
    let history_entry = history_by_uri.get(&item.uri);
    let resume_row: Option<(f64, f64, Option<i64>)> = if let Some(entry) = history_entry {
        Some((
            entry.position_secs,
            entry.duration_secs,
            Some(entry.updated_at),
        ))
    } else {
        match db.get_resume(&item.uri) {
            Ok(Some(entry)) => Some((entry.position_secs, entry.duration_secs, None)),
            Ok(None) => None,
            Err(err) => {
                tracing::warn!(%err, "failed to load per-item resume position");
                None
            }
        }
    };
    let position_secs = resume_row.map(|row| row.0).unwrap_or(0.0);
    // Mirror `PlaybackController::load_index` + the History table exactly:
    // when a history row exists its stored duration is authoritative (0 means
    // unknown), otherwise fall back to the indexed item duration for display.
    let resume_duration = resume_row
        .map(|row| row.1)
        .unwrap_or_else(|| item.duration_secs.unwrap_or(0.0));
    let resumable = resume_decision(position_secs, resume_duration).is_some();
    let watched = db.is_watched(&item.uri).unwrap_or(false);
    let favorite = db.is_favorite(&item.uri).unwrap_or(false);
    let tags = match db.tags_for_uri(&item.uri) {
        Ok(tags) => tags,
        Err(err) => {
            tracing::warn!(%err, "failed to load tags for library item");
            Vec::new()
        }
    };
    let resume = LibraryItemResumeView {
        position_secs,
        duration_secs: resume_duration,
        progress_percent: progress_percent(position_secs, resume_duration),
        resumable,
        updated_at: resume_row.and_then(|row| row.2),
        watched,
    };
    let duration = item
        .duration_secs
        .filter(|value| value.is_finite() && *value > 0.0);
    // Audio/unknown-dimension rows use the shared default 16:9 placeholder
    // (thumbnail_dimensions(0, 0) -> 200x112).
    let (thumb_width, thumb_height) = thumbnail_dimensions(
        item.video_width.unwrap_or(0),
        item.video_height.unwrap_or(0),
    );
    let thumbnail = LibraryThumbnailView {
        width: thumb_width,
        height: thumb_height,
        bucket_width_secs: thumbnail_bucket_width(duration.unwrap_or(0.0)),
        available: false,
    };
    let probe_metadata = VideoProbeMetadata {
        duration_secs: item.duration_secs,
        video_width: item.video_width,
        video_height: item.video_height,
    };
    let probe = LibraryProbeView {
        duration_secs: probe_metadata.duration_secs,
        video_width: probe_metadata.video_width,
        video_height: probe_metadata.video_height,
        metadata_empty: probe_metadata.is_empty(),
    };
    LibraryItemView {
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
        tags,
        favorite,
        resume,
        thumbnail,
        probe,
    }
}

fn project_history_entry(entry: HistoryEntry, watched: bool) -> HistoryEntryView {
    let resumable = resume_decision(entry.position_secs, entry.duration_secs).is_some();
    let media_kind = media_kind_from_uri(&entry.uri).map(|kind| kind.as_str().to_string());
    HistoryEntryView {
        uri: entry.uri,
        title: entry.title,
        duration_secs: entry.duration_secs,
        position_secs: entry.position_secs,
        progress_percent: progress_percent(entry.position_secs, entry.duration_secs),
        resumable,
        watched,
        audio_track: entry.audio_track,
        subtitle_track: entry.subtitle_track,
        secondary_subtitle_track: entry.secondary_subtitle_track,
        play_count: entry.play_count,
        updated_at: entry.updated_at,
        media_kind,
    }
}

fn project_saved_playlist_item(item: PlaylistItem) -> SavedPlaylistItemView {
    SavedPlaylistItemView {
        uri: item.source.storage_uri(),
        title: item.title,
        duration_secs: item.duration_secs,
        start_secs: item.start_secs,
        end_secs: item.end_secs,
    }
}

fn project_favorite(entry: FavoriteEntry) -> FavoriteView {
    FavoriteView {
        uri: entry.uri,
        title: entry.title,
        media_kind: entry.media_kind.as_str().to_string(),
        added_at: entry.added_at,
    }
}

fn project_global_search_hit(hit: GlobalSearchHit) -> GlobalSearchHitView {
    let category_key = match hit.kind {
        GlobalSearchKind::Queue => "GlobalSearchQueue",
        GlobalSearchKind::Library => "GlobalSearchLibrary",
        GlobalSearchKind::Favorite => "GlobalSearchFavorites",
        GlobalSearchKind::History => "GlobalSearchHistory",
        GlobalSearchKind::SavedPlaylist => "GlobalSearchSaved",
    };
    GlobalSearchHitView {
        kind: hit.kind.as_str().to_string(),
        category_key: category_key.to_string(),
        title: hit.title,
        uri: hit.uri,
        subtitle: hit.subtitle,
        playlist_id: hit.playlist_id,
        media_kind: hit.media_kind.map(|kind| kind.as_str().to_string()),
        duration_secs: hit.duration_secs,
        source: hit.source,
    }
}

fn smart_playlist_identity(kind: SmartPlaylistKind) -> (&'static str, &'static str) {
    match kind {
        SmartPlaylistKind::RecentlyAdded => ("recently_added", "SmartPlaylistRecentlyAdded"),
        SmartPlaylistKind::MostPlayed => ("most_played", "SmartPlaylistMostPlayed"),
        SmartPlaylistKind::UnwatchedVideos => ("unwatched_videos", "SmartPlaylistUnwatchedVideos"),
        SmartPlaylistKind::InProgress => ("in_progress", "SmartPlaylistInProgress"),
    }
}

// ----------------------------------------------------------------------
// Action validation
// ----------------------------------------------------------------------

fn invalid(message: impl Into<String>) -> String {
    format!("invalid_action: {}", message.into())
}

fn require_parity(
    parity: &ParityCapabilities,
    feature: ParityFeature,
    label: &str,
) -> Result<(), String> {
    if parity.supports(feature) {
        Ok(())
    } else {
        Err(invalid(format!(
            "{label} is not supported by the current OHOS capabilities"
        )))
    }
}

fn validate_library_path(raw: &str, label: &str) -> Result<PathBuf, String> {
    let path = resolve_sandbox_path(raw).map_err(invalid)?;
    if !path.is_dir() {
        return Err(invalid(format!(
            "{label} '{}' does not exist or is not a directory",
            path.display()
        )));
    }
    Ok(path)
}

fn validate_playlist_file_path(raw: &str, must_exist: bool) -> Result<PathBuf, String> {
    let path = resolve_sandbox_path(raw).map_err(invalid)?;
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase());
    if !matches!(extension.as_deref(), Some("m3u") | Some("m3u8")) {
        return Err(invalid(format!(
            "playlist path '{}' must end with .m3u or .m3u8",
            path.display()
        )));
    }
    if must_exist && !path.is_file() {
        return Err(invalid(format!(
            "playlist file '{}' does not exist",
            path.display()
        )));
    }
    Ok(path)
}

/// Validate a stored media URI/local path for playback or favorite actions.
pub fn validate_media_reference(
    raw: &str,
    capabilities: &AvPlayerCapabilities,
) -> Result<MediaSource, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("uri must not be empty".to_string());
    }
    if trimmed.chars().any(|ch| ch.is_control()) {
        return Err("uri must not contain control characters".to_string());
    }
    if trimmed.contains("://") {
        if trimmed.to_ascii_lowercase().starts_with("file://") {
            // Validate local file URIs through the same sandbox path rules
            // (absolute path, no parent-directory traversal) as bare paths.
            resolve_sandbox_path(trimmed)?;
        }
        let source = MediaSource::Uri(trimmed.to_string());
        validate_media_source(&source, capabilities.supports_network)?;
        Ok(source)
    } else {
        let path = resolve_sandbox_path(trimmed)?;
        Ok(MediaSource::LocalPath(path))
    }
}

/// Validate content actions against canonical parity capabilities.
///
/// `validate_bridge_action` calls this with the active backend parity flags;
/// tests call it directly with `ParityCapabilities::none()` to prove that an
/// undeclared group rejects its actions rather than silently succeeding.
pub fn validate_content_action(
    action: &BridgeAction,
    parity: &ParityCapabilities,
    capabilities: &AvPlayerCapabilities,
) -> Result<(), String> {
    match action {
        BridgeAction::ListLibraryFolders
        | BridgeAction::AddLibraryFolder { .. }
        | BridgeAction::RemoveLibraryFolder { .. }
        | BridgeAction::ScanLibraryFolder { .. }
        | BridgeAction::ApplyLibraryScan { .. }
        | BridgeAction::SetLibraryFilter { .. }
        | BridgeAction::PlayLibrary
        | BridgeAction::EnqueueLibrary
        | BridgeAction::PlayLibraryItem { .. }
        | BridgeAction::EnqueueLibraryItem { .. }
        | BridgeAction::AddMediaTag { .. }
        | BridgeAction::RemoveMediaTag { .. } => {
            require_parity(parity, ParityFeature::LibraryScan, "media library")?;
        }
        BridgeAction::ListHistory
        | BridgeAction::QueryHistory { .. }
        | BridgeAction::DeleteHistory { .. }
        | BridgeAction::ClearHistory
        | BridgeAction::PlayHistory { .. }
        | BridgeAction::EnqueueHistory { .. } => {
            require_parity(parity, ParityFeature::History, "playback history")?;
        }
        BridgeAction::ListSavedPlaylists
        | BridgeAction::CreateSavedPlaylist { .. }
        | BridgeAction::RenameSavedPlaylist { .. }
        | BridgeAction::DeleteSavedPlaylist { .. }
        | BridgeAction::AddCurrentToSavedPlaylist { .. }
        | BridgeAction::SaveQueueAsPlaylist { .. }
        | BridgeAction::RemoveSavedPlaylistItem { .. }
        | BridgeAction::PlaySavedPlaylist { .. }
        | BridgeAction::EnqueueSavedPlaylist { .. }
        | BridgeAction::ImportM3u { .. }
        | BridgeAction::ExportM3u { .. }
        | BridgeAction::PlaySmartPlaylist { .. }
        | BridgeAction::EnqueueSmartPlaylist { .. }
        | BridgeAction::CreateCustomSmartPlaylist { .. }
        | BridgeAction::UpdateCustomSmartPlaylist { .. }
        | BridgeAction::DeleteCustomSmartPlaylist { .. }
        | BridgeAction::PlayCustomSmartPlaylist { .. }
        | BridgeAction::EnqueueCustomSmartPlaylist { .. } => {
            require_parity(parity, ParityFeature::Playlists, "saved playlists")?;
        }
        BridgeAction::ToggleFavorite { .. }
        | BridgeAction::ToggleCurrentFavorite
        | BridgeAction::RemoveFavorite { .. }
        | BridgeAction::QueryFavorites { .. }
        | BridgeAction::PlayFavorites { .. }
        | BridgeAction::EnqueueFavorites { .. } => {
            require_parity(parity, ParityFeature::Favorites, "favorites")?;
        }
        BridgeAction::GlobalSearch { .. } => {
            require_parity(parity, ParityFeature::Search, "global search")?;
        }
        _ => {}
    }
    match action {
        BridgeAction::AddLibraryFolder { path } => {
            validate_library_path(path, "library folder")?;
        }
        BridgeAction::RemoveLibraryFolder { id } => {
            if *id <= 0 {
                return Err(invalid("library folder id must be a positive integer"));
            }
        }
        BridgeAction::ScanLibraryFolder { folder_id, path } => match (folder_id, path) {
            (Some(_), Some(_)) => {
                return Err(invalid(
                    "scan_library_folder accepts either folder_id or path, not both",
                ));
            }
            (None, None) => {
                return Err(invalid(
                    "scan_library_folder requires either folder_id or path",
                ));
            }
            (Some(id), None) => {
                if *id <= 0 {
                    return Err(invalid("library folder id must be a positive integer"));
                }
            }
            (None, Some(path)) => {
                validate_library_path(path, "library folder")?;
            }
        },
        BridgeAction::ApplyLibraryScan { folder_id, items } => {
            if *folder_id <= 0 {
                return Err(invalid("library folder id must be a positive integer"));
            }
            for item in items {
                if item.uri.trim().is_empty() {
                    return Err(invalid("scanned library item uri must not be empty"));
                }
            }
        }
        BridgeAction::PlayLibraryItem { uri }
        | BridgeAction::EnqueueLibraryItem { uri }
        | BridgeAction::PlayHistory { uri }
        | BridgeAction::EnqueueHistory { uri } => {
            validate_media_reference(uri, capabilities).map_err(invalid)?;
        }
        BridgeAction::ToggleFavorite { uri, .. }
        | BridgeAction::RemoveFavorite { uri }
        | BridgeAction::DeleteHistory { uri } => {
            if uri.trim().is_empty() {
                return Err(invalid("media uri must not be empty"));
            }
        }
        BridgeAction::AddMediaTag { uri, tag } | BridgeAction::RemoveMediaTag { uri, tag } => {
            if uri.trim().is_empty() {
                return Err(invalid("media uri must not be empty"));
            }
            if tag.trim().is_empty() {
                return Err(invalid("media tag must not be empty"));
            }
        }
        BridgeAction::CreateSavedPlaylist { name }
        | BridgeAction::RenameSavedPlaylist { name, .. }
        | BridgeAction::SaveQueueAsPlaylist { name, .. } => {
            let trimmed = name.trim();
            if trimmed.is_empty() || trimmed == "__lumina_saved_queue__" {
                return Err(invalid("playlist name must be non-empty and not reserved"));
            }
        }
        BridgeAction::DeleteSavedPlaylist { id }
        | BridgeAction::AddCurrentToSavedPlaylist { playlist_id: id }
        | BridgeAction::PlaySavedPlaylist {
            playlist_id: id, ..
        }
        | BridgeAction::EnqueueSavedPlaylist { playlist_id: id }
        | BridgeAction::RemoveSavedPlaylistItem {
            playlist_id: id, ..
        }
        | BridgeAction::DeleteCustomSmartPlaylist { id }
        | BridgeAction::PlayCustomSmartPlaylist { id }
        | BridgeAction::EnqueueCustomSmartPlaylist { id } => {
            if *id <= 0 {
                return Err(invalid("playlist id must be a positive integer"));
            }
        }
        BridgeAction::UpdateCustomSmartPlaylist { id, draft } => {
            if *id <= 0 {
                return Err(invalid("smart playlist id must be a positive integer"));
            }
            draft.normalized().map_err(|err| invalid(err.to_string()))?;
        }
        BridgeAction::CreateCustomSmartPlaylist { draft } => {
            draft.normalized().map_err(|err| invalid(err.to_string()))?;
        }
        BridgeAction::ImportM3u { path, base_dir, .. } => {
            validate_playlist_file_path(path, true)?;
            if let Some(base_dir) = base_dir {
                resolve_sandbox_path(base_dir).map_err(invalid)?;
            }
        }
        BridgeAction::ExportM3u { path } => {
            validate_playlist_file_path(path, false)?;
        }
        _ => {}
    }
    Ok(())
}

// ----------------------------------------------------------------------
// Action execution helpers
// ----------------------------------------------------------------------

fn set_scan_view(backend: Option<&AvPlayerBackend>, view: LibraryScanView) {
    if let Some(backend) = backend {
        backend.set_library_scan_view(view);
    }
}

fn resolve_folder(
    controller: &mut PlaybackController,
    folder_id: Option<i64>,
    path: Option<String>,
    add_events: &mut Vec<ControllerEvent>,
) -> Result<(i64, PathBuf), String> {
    match (folder_id, path) {
        (Some(id), None) => {
            let folder = controller
                .library_folders()
                .into_iter()
                .find(|folder| folder.id == id)
                .ok_or_else(|| format!("library folder {id} does not exist"))?;
            Ok((folder.id, PathBuf::from(folder.path)))
        }
        (None, Some(raw)) => {
            let resolved = resolve_sandbox_path(&raw)?;
            let canonical = std::fs::canonicalize(&resolved).unwrap_or(resolved);
            if !canonical.is_dir() {
                return Err(format!(
                    "library folder '{}' does not exist or is not a directory",
                    canonical.display()
                ));
            }
            let existing = controller.library_folders().into_iter().find(|folder| {
                let path = PathBuf::from(&folder.path);
                std::fs::canonicalize(&path).unwrap_or(path) == canonical
            });
            if let Some(folder) = existing {
                return Ok((folder.id, canonical));
            }
            add_events.extend(controller.add_library_folder(&canonical));
            let folder = controller
                .library_folders()
                .into_iter()
                .find(|folder| {
                    let path = PathBuf::from(&folder.path);
                    std::fs::canonicalize(&path).unwrap_or(path) == canonical
                })
                .ok_or_else(|| format!("failed to add library folder '{}'", canonical.display()))?;
            Ok((folder.id, canonical))
        }
        (Some(_), Some(_)) => {
            Err("scan_library_folder accepts either folder_id or path, not both".to_string())
        }
        (None, None) => Err("scan_library_folder requires either folder_id or path".to_string()),
    }
}

/// Run a synchronous shared library scan and apply it to `LibraryDb`.
pub fn execute_scan_library_folder(
    controller: &mut PlaybackController,
    backend: Option<&AvPlayerBackend>,
    folder_id: Option<i64>,
    path: Option<String>,
) -> Vec<ControllerEvent> {
    let mut events = Vec::new();
    let (folder_id, root) = match resolve_folder(controller, folder_id, path, &mut events) {
        Ok(target) => target,
        Err(message) => {
            set_scan_view(backend, LibraryScanView::failed(folder_id, message.clone()));
            events.push(ControllerEvent::Osd(OsdMessage::LibraryScanFailed(message)));
            return events;
        }
    };
    set_scan_view(backend, LibraryScanView::running(Some(folder_id)));
    let existing = controller.folder_fingerprints(folder_id);
    match scan_library_folder(&root, &existing) {
        Ok(items) => {
            let count = items.len();
            let mut scan_events = controller.apply_library_scan(folder_id, items);
            let failed = scan_events.iter().any(|event| {
                matches!(
                    event,
                    ControllerEvent::Osd(OsdMessage::LibraryScanFailed(_))
                )
            });
            if failed {
                set_scan_view(
                    backend,
                    LibraryScanView::failed(
                        Some(folder_id),
                        "failed to update library".to_string(),
                    ),
                );
            } else {
                set_scan_view(backend, LibraryScanView::completed(folder_id, count));
            }
            events.append(&mut scan_events);
            events
        }
        Err(err) => {
            let message = err.to_string();
            set_scan_view(
                backend,
                LibraryScanView::failed(Some(folder_id), message.clone()),
            );
            events.push(ControllerEvent::Osd(OsdMessage::LibraryScanFailed(message)));
            events
        }
    }
}

/// Apply host-provided scanned items for a known folder id.
pub fn execute_apply_library_scan(
    controller: &mut PlaybackController,
    backend: Option<&AvPlayerBackend>,
    folder_id: i64,
    items: Vec<ScannedMediaItem>,
) -> Vec<ControllerEvent> {
    let exists = controller
        .library_folders()
        .iter()
        .any(|folder| folder.id == folder_id);
    if !exists {
        let message = format!("library folder {folder_id} does not exist");
        set_scan_view(
            backend,
            LibraryScanView::failed(Some(folder_id), message.clone()),
        );
        return vec![ControllerEvent::Osd(OsdMessage::LibraryScanFailed(message))];
    }
    set_scan_view(backend, LibraryScanView::running(Some(folder_id)));
    let count = items.len();
    let events = controller.apply_library_scan(folder_id, items);
    let failed = events.iter().any(|event| {
        matches!(
            event,
            ControllerEvent::Osd(OsdMessage::LibraryScanFailed(_))
        )
    });
    if failed {
        set_scan_view(
            backend,
            LibraryScanView::failed(Some(folder_id), "failed to update library".to_string()),
        );
    } else {
        set_scan_view(backend, LibraryScanView::completed(folder_id, count));
    }
    events
}

/// Build playlist items from a library filter query.
pub fn library_filter_items(
    controller: &PlaybackController,
    filter: &LibraryFilter,
) -> Vec<PlaylistItem> {
    let filter = filter.clone().normalized();
    match controller.db().list_library_items_filtered(
        filter.kind,
        &filter.query,
        filter.sort,
        filter.watched,
        filter.tag.as_deref(),
        0..filter.limit,
    ) {
        Ok(items) => items.into_iter().map(|item| item.playlist_item()).collect(),
        Err(err) => {
            tracing::warn!(%err, "failed to query library items for playback");
            Vec::new()
        }
    }
}

/// Open or enqueue a set of playlist items, reporting an OSD when empty.
pub fn open_or_enqueue_items(
    controller: &mut PlaybackController,
    items: Vec<PlaylistItem>,
    enqueue: bool,
) -> Vec<ControllerEvent> {
    if items.is_empty() {
        return vec![ControllerEvent::Osd(OsdMessage::NoPlayableMedia)];
    }
    controller.open_resolved_items(items, enqueue)
}

/// Favorite playlist items for a query, capped only by storage.
pub fn favorite_items(controller: &PlaybackController, query: &str) -> Vec<PlaylistItem> {
    controller
        .favorites(query)
        .into_iter()
        .map(|favorite| favorite.playlist_item())
        .collect()
}

fn default_media_kind_for_uri(uri: &str) -> MediaKind {
    media_kind_from_uri(uri).unwrap_or(MediaKind::Video)
}

/// Toggle a favorite by URI with a title/kind supplied by the shell.
pub fn execute_toggle_favorite(
    controller: &mut PlaybackController,
    uri: &str,
    title: Option<String>,
    media_kind: Option<MediaKind>,
) -> Vec<ControllerEvent> {
    let title = title
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| MediaSource::from_storage_uri(uri).display_name());
    let media_kind = media_kind.unwrap_or_else(|| default_media_kind_for_uri(uri));
    controller.toggle_favorite(uri, &title, media_kind)
}

/// Add or remove a custom tag on a media URI.
pub fn execute_update_media_tag(
    controller: &mut PlaybackController,
    uri: &str,
    tag: &str,
    add: bool,
) -> Vec<ControllerEvent> {
    let result = if add {
        controller.db().add_tag(uri, tag)
    } else {
        controller.db().remove_tag(uri, tag)
    };
    match result {
        Ok(changed) => {
            let mut events = Vec::new();
            if changed {
                events.push(ControllerEvent::LibraryChanged);
            }
            events
        }
        Err(err) => {
            tracing::warn!(%err, "failed to update media tag");
            vec![ControllerEvent::Osd(OsdMessage::Error(format!(
                "ohos: failed to update media tag: {err}"
            )))]
        }
    }
}

/// Import an M3U/M3U8 file, resolving relative entries against an explicit
/// source base directory when supplied (otherwise the playlist file's parent).
///
/// The shell copies a picked playlist into `${filesDir}/playlists/` so the
/// sandbox owns the file; relative entries still belong to the original
/// source directory reported by the picker, not the copy destination.
pub fn execute_import_m3u(
    controller: &mut PlaybackController,
    path: &Path,
    base_dir: Option<&Path>,
    enqueue: bool,
) -> Vec<ControllerEvent> {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(err) => {
            return vec![ControllerEvent::Osd(OsdMessage::PlaylistReadFailed {
                path: path.display().to_string(),
                error: err.to_string(),
            })];
        }
    };
    let content = decode_lyrics_bytes(&bytes);
    let resolved_base = base_dir.or_else(|| path.parent());
    let items = parse_m3u(&content, resolved_base);
    if items.is_empty() {
        return vec![ControllerEvent::Osd(OsdMessage::PlaylistNoEntries(
            path.display().to_string(),
        ))];
    }
    let count = items.len();
    let mut events = controller.open_resolved_items(items, enqueue);
    if !events
        .iter()
        .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::Error(_))))
    {
        events.push(ControllerEvent::Osd(OsdMessage::PlaylistImported(count)));
    }
    events
}

/// Export the active queue to an M3U file inside the injected sandbox.
pub fn execute_export_m3u(controller: &PlaybackController, path: &Path) -> Vec<ControllerEvent> {
    match controller.export_queue_to_m3u(path) {
        Ok(()) => Vec::new(),
        Err(err) => vec![ControllerEvent::Osd(OsdMessage::Error(format!(
            "ohos: failed to export playlist: {err}"
        )))],
    }
}

/// Validate a content media path for tests and callers that need the resolved
/// path without capability context (absolute sandbox path or local file URI).
pub fn resolve_library_path(raw: &str) -> Result<PathBuf, String> {
    resolve_sandbox_path(raw)
}

/// Current folder path lookup used by diagnostics/tests.
pub fn library_folder_path(controller: &PlaybackController, folder_id: i64) -> Option<PathBuf> {
    controller
        .library_folders()
        .into_iter()
        .find(|folder| folder.id == folder_id)
        .map(|folder| PathBuf::from(folder.path))
}

/// Small helper keeping `LibraryDb` usage visible for future thumbnail caches.
pub fn library_has_items(db: &LibraryDb) -> bool {
    db.count_library_items_filtered(None, "", None, None)
        .map(|count| count > 0)
        .unwrap_or(false)
}

/// Construct a custom smart playlist draft from action fields when used by
/// future UI editors; validates through the shared core model.
pub fn normalized_custom_draft(
    draft: &CustomSmartPlaylistDraft,
) -> Result<CustomSmartPlaylistDraft, String> {
    draft.normalized().map_err(|err| invalid(err.to_string()))
}

/// Convert one shared `PlaylistItem` into the saved-playlist wire projection.
pub fn playlist_item_view(item: PlaylistItem) -> SavedPlaylistItemView {
    project_saved_playlist_item(item)
}

/// Build a saved-playlist view for a record/items pair (diagnostics/tests).
pub fn saved_playlist_view(
    id: i64,
    name: String,
    item_count: u32,
    updated_at: i64,
    items: Vec<PlaylistItem>,
) -> SavedPlaylistView {
    SavedPlaylistView {
        id,
        name,
        item_count,
        updated_at,
        items: items.into_iter().map(project_saved_playlist_item).collect(),
    }
}

/// Access the shared mobile capability shape from a canonical parity list.
/// Kept here for contract tests that assert legacy aliases are derived from
/// `UiP2PlatformCapabilities` rather than hand-maintained booleans.
pub fn mobile_legacy_p2_platform(
    parity: &lumina_mobile_core::UiParityCapabilities,
) -> lumina_mobile_core::UiP2PlatformCapabilities {
    parity.legacy_p2_platform()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn library_filter_and_history_limits_clamp() {
        let filter = LibraryFilter {
            query: "  clip ".to_string(),
            tag: Some("  ".to_string()),
            limit: 0,
            ..LibraryFilter::default()
        }
        .normalized();
        assert_eq!(filter.query, "clip");
        assert_eq!(filter.tag, None);
        assert_eq!(filter.limit, DEFAULT_LIBRARY_ITEM_LIMIT);

        let huge = LibraryFilter {
            limit: usize::MAX,
            ..LibraryFilter::default()
        }
        .normalized();
        assert_eq!(huge.limit, MAX_LIBRARY_ITEM_LIMIT);
        assert_eq!(normalize_history_limit(0), DEFAULT_HISTORY_LIMIT);
        assert_eq!(normalize_history_limit(usize::MAX), MAX_HISTORY_LIMIT);
    }

    #[test]
    fn scan_view_uses_mobile_status_ids_and_progress() {
        let completed = LibraryScanView::completed(7, 3);
        assert_eq!(completed.status, "completed");
        assert_eq!(completed.folder_id, Some(7));
        assert_eq!(completed.total_files, 3);
        assert_eq!(completed.scanned_files, 3);
        assert_eq!(completed.imported_entries, 3);
        assert_eq!(completed.progress_percent, Some(100.0));

        let running = LibraryScanView::running(Some(7));
        assert_eq!(running.status, LibraryScanStatus::Running.as_str());
        assert_eq!(running.progress_percent, None);

        let failed = LibraryScanView::failed(Some(7), "boom".to_string());
        assert_eq!(failed.status, LibraryScanStatus::Failed.as_str());
        assert_eq!(failed.message.as_deref(), Some("boom"));
        assert_eq!(
            LibraryScanView::default().status,
            LibraryScanStatus::Idle.as_str()
        );
    }

    #[test]
    fn media_reference_validation_rejects_relative_and_traversal_paths() {
        let caps = AvPlayerCapabilities::ohos_v1();
        assert!(validate_media_reference("/sandbox/a.mp4", &caps).is_ok());
        assert!(validate_media_reference("https://example.com/a.mp4", &caps).is_ok());
        assert!(validate_media_reference("relative/a.mp4", &caps).is_err());
        assert!(validate_media_reference("/sandbox/../secret.mp4", &caps).is_err());
        assert!(validate_media_reference("ftp://example.com/a.mp4", &caps).is_err());
        assert!(validate_media_reference("  ", &caps).is_err());
    }
}
