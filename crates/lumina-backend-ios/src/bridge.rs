//! Pure-Rust JSON projection helpers shared with the C ABI bridge crate.
//!
//! Core `PlayerSnapshot` and `ControllerEvent` intentionally do not implement
//! serde traits, so the C ABI bridge projects them through the additive DTOs in
//! this module. Keeping the projections here makes them host-testable without
//! compiling the static library.

use std::path::PathBuf;

use lumina_core::{
    AccentColor, AppThemeMode, AppearanceConfig, ChapterInfo, ControllerEvent,
    CustomSmartPlaylistDraft, HwDecMode, Language, LibrarySortBy, MediaKind, MediaSource,
    OsdMessage, PlaybackController, PlaybackStatus, PlayerSnapshot, Playlist, PlaylistItem,
    QueueSortBy, RepeatMode, TrackInfo, format_m3u,
};
use serde::{Deserialize, Serialize};

use crate::avplayer::{IosEvent, ViewportSize};
use crate::backend::IosBackend;
use crate::p2::{
    CustomSmartPlaylistViewDto, DEFAULT_HISTORY_LIMIT, DEFAULT_LIBRARY_PAGE, DEFAULT_PROBE_LIMIT,
    FavoriteEntryDto, GlobalSearchResultDto, HistoryEntryDto, LibraryFolderDto, LibraryPageDto,
    LibraryQueryDto, LibraryWatchedFilter, MAX_HISTORY_LIMIT, MAX_LIBRARY_PAGE, MAX_PROBE_LIMIT,
    MetadataUpdateOutcomeDto, SavedPlaylistDto, SavedPlaylistItemDto, SmartPlaylistKindDto,
    VideoMetadataProbeCursorDto, media_kind_for_uri, project_library_items_page,
    project_library_page, project_missing_metadata_page, scan_and_sync_folder,
};
use crate::subtitle::{
    ExternalSubtitleCandidateDto, SubtitleDiscoveryResultDto, SubtitleOverlaySnapshot,
    SubtitleProjection, SubtitleStyleDto,
};

/// Appearance/theme/locale state projected from the persisted core `[appearance]`
/// config. Additive optional field on [`BridgeSnapshot`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSnapshotDto {
    pub language: String,
    pub theme_mode: String,
    pub accent_color: String,
}

impl Default for AppearanceSnapshotDto {
    fn default() -> Self {
        Self {
            language: "en".to_string(),
            theme_mode: "system".to_string(),
            accent_color: "sky".to_string(),
        }
    }
}

impl AppearanceSnapshotDto {
    /// Project the persisted core appearance config onto the iOS wire shape.
    /// `Language::System` maps to English so the iOS in-app locale never
    /// follows the system language implicitly.
    pub fn from_config(appearance: &AppearanceConfig) -> Self {
        Self {
            language: match appearance.language {
                Language::ZhCn => "zh_cn",
                Language::En | Language::System => "en",
            }
            .to_string(),
            theme_mode: match appearance.theme_mode {
                AppThemeMode::System => "system",
                AppThemeMode::Dark => "dark",
                AppThemeMode::Light => "light",
            }
            .to_string(),
            accent_color: appearance.accent_color.as_str().to_string(),
        }
    }
}

fn parse_language(raw: &str) -> Result<Language, String> {
    match raw.trim().to_ascii_lowercase().replace('-', "_").as_str() {
        "en" | "english" => Ok(Language::En),
        "zh_cn" | "zh" | "zh_hans" | "chinese" => Ok(Language::ZhCn),
        "system" | "auto" => Ok(Language::System),
        other => Err(format!("unknown language '{other}'")),
    }
}

fn parse_theme_mode(raw: &str) -> Result<AppThemeMode, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "system" | "auto" => Ok(AppThemeMode::System),
        "dark" => Ok(AppThemeMode::Dark),
        "light" => Ok(AppThemeMode::Light),
        other => Err(format!("unknown theme mode '{other}'")),
    }
}

fn parse_accent_color(raw: &str) -> Result<AccentColor, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "sky" => Ok(AccentColor::Sky),
        "violet" => Ok(AccentColor::Violet),
        "emerald" => Ok(AccentColor::Emerald),
        "amber" => Ok(AccentColor::Amber),
        "rose" => Ok(AccentColor::Rose),
        "coral" => Ok(AccentColor::Coral),
        other => Err(format!("unknown accent color '{other}'")),
    }
}

fn apply_subtitle_style(
    controller: &mut PlaybackController,
    style: SubtitleStyleDto,
) -> Result<Vec<ControllerEvent>, String> {
    let clamped = style.clamped();
    let mut config = controller.config().clone();
    clamped.apply_to_core_config(&mut config.subtitles);
    config.validate();
    controller
        .update_config(config)
        .map_err(|err| err.to_string())
}

fn apply_appearance_update(
    controller: &mut PlaybackController,
    language: Option<&str>,
    theme_mode: Option<&str>,
    accent_color: Option<&str>,
) -> Result<Vec<ControllerEvent>, String> {
    let mut appearance = controller.config().appearance.clone();
    if let Some(raw) = language {
        appearance.language = parse_language(raw)?;
    }
    if let Some(raw) = theme_mode {
        appearance.theme_mode = parse_theme_mode(raw)?;
    }
    if let Some(raw) = accent_color {
        appearance.accent_color = parse_accent_color(raw)?;
    }
    controller
        .update_appearance_config(appearance)
        .map_err(|err| err.to_string())
}

/// High-level action accepted by the bridge `dispatch` entry point.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum BridgeAction {
    OpenSource {
        source: MediaSource,
    },
    OpenSources {
        sources: Vec<MediaSource>,
    },
    EnqueueSources {
        sources: Vec<MediaSource>,
    },
    Play,
    Pause,
    TogglePause,
    Stop,
    SeekAbsolute {
        seconds: f64,
    },
    SeekRelative {
        delta_secs: f64,
    },
    SetVolume {
        volume: f64,
    },
    SetMuted {
        muted: bool,
    },
    SetSpeed {
        speed: f64,
    },
    SetAudioTrack {
        track_id: Option<i64>,
    },
    SetSubtitleTrack {
        track_id: Option<i64>,
    },
    AddExternalSubtitle {
        path: PathBuf,
    },
    NextTrack,
    PreviousTrack,
    PlayPlaylistIndex {
        index: usize,
    },
    RemovePlaylistItem {
        index: usize,
    },
    ClearPlaylist,
    SetRepeatMode {
        mode: RepeatMode,
    },
    SetHwdec {
        mode: HwDecMode,
    },
    SetAbLoop {
        a: Option<f64>,
        b: Option<f64>,
    },
    DiscoverExternalSubtitles {
        #[serde(default, alias = "media_path")]
        media_uri: String,
        #[serde(default)]
        extra_search_paths: Vec<String>,
        #[serde(default)]
        preferred_languages: Vec<String>,
    },
    SelectExternalSubtitle {
        #[serde(default)]
        path: Option<PathBuf>,
    },
    SetSubtitleStyle {
        style: SubtitleStyleDto,
    },
    SetAppearance {
        #[serde(default)]
        language: Option<String>,
        #[serde(default)]
        theme_mode: Option<String>,
        #[serde(default)]
        accent_color: Option<String>,
    },
    // --- P2 media library ---
    AddLibraryFolder {
        path: PathBuf,
    },
    RemoveLibraryFolder {
        id: i64,
    },
    ListLibraryFolders,
    ScanLibrary {
        #[serde(default)]
        folder_id: Option<i64>,
        #[serde(default)]
        refresh_metadata: bool,
    },
    CancelLibraryScan,
    QueryLibrary {
        #[serde(default)]
        kind: Option<MediaKind>,
        #[serde(default)]
        query: String,
        #[serde(default)]
        sort_by: LibrarySortBy,
        #[serde(default)]
        watched: LibraryWatchedFilter,
        #[serde(default)]
        tag: Option<String>,
        #[serde(default)]
        offset: usize,
        #[serde(default = "default_library_limit")]
        limit: usize,
    },
    MissingVideoMetadata {
        #[serde(default = "default_probe_limit")]
        limit: usize,
        /// Optional keyset cursor for bounded background/backfill paging.
        #[serde(default)]
        after: Option<VideoMetadataProbeCursorDto>,
    },
    UpdateProbedVideoMetadata {
        uri: String,
        #[serde(default)]
        expected_modified_at: Option<i64>,
        #[serde(default)]
        duration_secs: Option<f64>,
        #[serde(default)]
        video_width: Option<u32>,
        #[serde(default)]
        video_height: Option<u32>,
    },
    GlobalSearch {
        query: String,
    },
    // --- P2 history ---
    ListHistory {
        #[serde(default = "default_history_limit")]
        limit: usize,
    },
    RecentInProgress {
        #[serde(default = "default_history_limit")]
        limit: usize,
    },
    DeleteHistory {
        uri: String,
    },
    ClearHistory,
    // --- P2 saved playlists ---
    ListSavedPlaylists,
    SavedPlaylistItems {
        playlist_id: i64,
    },
    CreateSavedPlaylist {
        name: String,
    },
    RenameSavedPlaylist {
        playlist_id: i64,
        name: String,
    },
    DeleteSavedPlaylist {
        playlist_id: i64,
    },
    AppendCurrentToPlaylist {
        playlist_id: i64,
    },
    RemoveSavedPlaylistItem {
        playlist_id: i64,
        position: usize,
    },
    PlaySavedPlaylistTrack {
        playlist_id: i64,
        #[serde(default)]
        position: usize,
    },
    EnqueueSavedPlaylist {
        playlist_id: i64,
    },
    SaveQueueAsPlaylist {
        name: String,
        #[serde(default)]
        overwrite: bool,
    },
    ImportM3u {
        path: PathBuf,
        #[serde(default)]
        enqueue: bool,
    },
    ExportQueueM3u {
        path: PathBuf,
        #[serde(default)]
        playlist_id: Option<i64>,
    },
    // --- Built-in smart playlists ---
    QuerySmartPlaylist {
        kind: SmartPlaylistKindDto,
    },
    PlaySmartPlaylist {
        kind: SmartPlaylistKindDto,
    },
    EnqueueSmartPlaylist {
        kind: SmartPlaylistKindDto,
    },
    // --- Custom dynamic smart playlists ---
    ListCustomSmartPlaylists,
    QueryCustomSmartPlaylist {
        id: i64,
    },
    PreviewCustomSmartPlaylist {
        draft: Box<CustomSmartPlaylistDraft>,
    },
    CreateCustomSmartPlaylist {
        draft: Box<CustomSmartPlaylistDraft>,
    },
    UpdateCustomSmartPlaylist {
        id: i64,
        draft: Box<CustomSmartPlaylistDraft>,
    },
    DeleteCustomSmartPlaylist {
        id: i64,
    },
    PlayCustomSmartPlaylist {
        id: i64,
    },
    EnqueueCustomSmartPlaylist {
        id: i64,
    },
    // --- Queue operations ---
    SortQueue {
        sort_by: QueueSortBy,
    },
    ReverseQueue,
    DeduplicateQueue,
    // --- P2 favorites ---
    ToggleCurrentFavorite,
    ToggleFavorite {
        uri: String,
        #[serde(default)]
        title: String,
        #[serde(default)]
        media_kind: Option<MediaKind>,
    },
    RemoveFavorite {
        uri: String,
    },
    ListFavorites {
        #[serde(default)]
        query: String,
    },
    PlayAllFavorites {
        #[serde(default)]
        query: String,
    },
}

fn default_library_limit() -> usize {
    DEFAULT_LIBRARY_PAGE
}

fn default_history_limit() -> usize {
    DEFAULT_HISTORY_LIMIT
}

fn default_probe_limit() -> usize {
    DEFAULT_PROBE_LIMIT
}

/// Outcome of one dispatched bridge action: additive events plus optional
/// P2 query/result payloads (all omitted from JSON when absent).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BridgeActionOutcome {
    pub events: Vec<BridgeEvent>,
    pub subtitle_discovery: Option<SubtitleDiscoveryResultDto>,
    pub library_page: Option<LibraryPageDto>,
    pub library_folders: Option<Vec<LibraryFolderDto>>,
    pub history: Option<Vec<HistoryEntryDto>>,
    pub saved_playlists: Option<Vec<SavedPlaylistDto>>,
    pub saved_playlist_items: Option<Vec<SavedPlaylistItemDto>>,
    pub favorites: Option<Vec<FavoriteEntryDto>>,
    pub search: Option<GlobalSearchResultDto>,
    pub metadata_outcome: Option<String>,
    pub exported_items: Option<usize>,
    pub custom_smart_playlists: Option<Vec<CustomSmartPlaylistViewDto>>,
}

impl BridgeActionOutcome {
    fn from_events(events: Vec<ControllerEvent>) -> Self {
        Self {
            events: events.into_iter().map(BridgeEvent::from).collect(),
            ..Default::default()
        }
    }

    fn with_folders(mut self, controller: &PlaybackController) -> Self {
        self.library_folders = Some(
            controller
                .library_folders()
                .into_iter()
                .map(LibraryFolderDto::from)
                .collect(),
        );
        self
    }

    fn with_saved_playlists(mut self, controller: &PlaybackController) -> Self {
        self.saved_playlists = Some(
            controller
                .saved_playlists()
                .into_iter()
                .map(SavedPlaylistDto::from)
                .collect(),
        );
        self
    }

    fn with_playlist_items(mut self, controller: &PlaybackController, playlist_id: i64) -> Self {
        self.saved_playlist_items = Some(
            controller
                .saved_playlist_items(playlist_id)
                .into_iter()
                .map(SavedPlaylistItemDto::from)
                .collect(),
        );
        self
    }

    fn with_custom_smart_playlists(mut self, controller: &PlaybackController) -> Self {
        self.custom_smart_playlists = Some(
            controller
                .custom_smart_playlists()
                .into_iter()
                .map(|playlist| {
                    let item_count = controller.custom_smart_playlist_items(playlist.id).len();
                    CustomSmartPlaylistViewDto::from_parts(playlist, item_count)
                })
                .collect(),
        );
        self
    }
}

/// Parse a `dispatch` action JSON payload with stable bridge error prefixes.
pub fn parse_bridge_action(input: &str) -> Result<BridgeAction, String> {
    let value: serde_json::Value = serde_json::from_str(input)
        .map_err(|err| format!("invalid_json: failed to parse action JSON: {err}"))?;
    serde_json::from_value(value).map_err(|err| format!("invalid_action: {err}"))
}

/// Parse an input JSON string as an [`IosEvent`].
pub fn parse_ios_event(input: &str) -> Result<IosEvent, String> {
    serde_json::from_str(input)
        .map_err(|err| format!("invalid_json: failed to parse iOS host event JSON: {err}"))
}

/// Apply one bridge action to the shared playback controller.
pub fn execute_action(
    controller: &mut PlaybackController,
    action: BridgeAction,
) -> Vec<ControllerEvent> {
    match action {
        BridgeAction::OpenSource { source } => controller.open_source(source),
        BridgeAction::OpenSources { sources } => controller.open_sources(sources),
        BridgeAction::EnqueueSources { sources } => controller.enqueue_sources(sources),
        BridgeAction::Play => controller.play(),
        BridgeAction::Pause => controller.pause(),
        BridgeAction::TogglePause => controller.toggle_pause(),
        BridgeAction::Stop => controller.stop(),
        BridgeAction::SeekAbsolute { seconds } => controller.seek_absolute(seconds),
        BridgeAction::SeekRelative { delta_secs } => controller.seek_relative(delta_secs),
        BridgeAction::SetVolume { volume } => controller.set_volume(volume),
        BridgeAction::SetMuted { muted } => controller.set_muted(muted),
        BridgeAction::SetSpeed { speed } => controller.set_speed(speed),
        BridgeAction::SetAudioTrack { track_id } => controller.set_audio_track(track_id),
        BridgeAction::SetSubtitleTrack { track_id } => controller.set_subtitle_track(track_id),
        BridgeAction::AddExternalSubtitle { path } => controller.add_external_subtitle(path),
        BridgeAction::NextTrack => controller.next_track(),
        BridgeAction::PreviousTrack => controller.previous_track(),
        BridgeAction::PlayPlaylistIndex { index } => controller.play_index(index),
        BridgeAction::RemovePlaylistItem { index } => controller.remove_playlist_item(index),
        BridgeAction::ClearPlaylist => controller.clear_playlist(),
        BridgeAction::SetRepeatMode { mode } => controller.set_repeat_mode(mode),
        BridgeAction::SetHwdec { mode } => controller.set_hwdec(mode),
        BridgeAction::SetAbLoop { a, b } => controller.set_ab_loop(a, b),
        BridgeAction::DiscoverExternalSubtitles { .. } => Vec::new(),
        BridgeAction::SelectExternalSubtitle { path } => match path {
            Some(path) => controller.add_external_subtitle(path),
            None => Vec::new(),
        },
        BridgeAction::SetSubtitleStyle { style } => match apply_subtitle_style(controller, style) {
            Ok(events) => events,
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::Error(format!(
                "ios: failed to save subtitle style: {err}"
            )))],
        },
        BridgeAction::SetAppearance {
            language,
            theme_mode,
            accent_color,
        } => match apply_appearance_update(
            controller,
            language.as_deref(),
            theme_mode.as_deref(),
            accent_color.as_deref(),
        ) {
            Ok(events) => events,
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::Error(format!(
                "ios: failed to update appearance: {err}"
            )))],
        },
        BridgeAction::AddLibraryFolder { path } => controller.add_library_folder(&path),
        BridgeAction::RemoveLibraryFolder { id } => controller.remove_library_folder(id),
        BridgeAction::ScanLibrary {
            folder_id,
            refresh_metadata,
        } => scan_folders(controller, folder_id, refresh_metadata),
        BridgeAction::DeleteHistory { uri } => controller.delete_history(&uri),
        BridgeAction::ClearHistory => controller.clear_history(),
        BridgeAction::CreateSavedPlaylist { name } => controller.create_saved_playlist(&name),
        BridgeAction::RenameSavedPlaylist { playlist_id, name } => {
            controller.rename_saved_playlist(playlist_id, &name)
        }
        BridgeAction::DeleteSavedPlaylist { playlist_id } => {
            controller.delete_saved_playlist(playlist_id)
        }
        BridgeAction::AppendCurrentToPlaylist { playlist_id } => {
            controller.add_current_to_playlist(playlist_id)
        }
        BridgeAction::RemoveSavedPlaylistItem {
            playlist_id,
            position,
        } => controller.remove_saved_playlist_item(playlist_id, position),
        BridgeAction::PlaySavedPlaylistTrack {
            playlist_id,
            position,
        } => controller.load_saved_playlist_track(playlist_id, position),
        BridgeAction::EnqueueSavedPlaylist { playlist_id } => {
            let items = controller.saved_playlist_items(playlist_id);
            if items.is_empty() {
                vec![ControllerEvent::Osd(OsdMessage::PlaylistEmpty)]
            } else {
                controller.open_resolved_items(items, true)
            }
        }
        BridgeAction::SaveQueueAsPlaylist { name, overwrite } => {
            controller.save_queue_as_playlist_with_overwrite(&name, overwrite)
        }
        BridgeAction::ImportM3u { path, enqueue } => controller.import_m3u_file(&path, enqueue),
        BridgeAction::PlaySmartPlaylist { kind } => controller.play_smart_playlist(kind.into()),
        BridgeAction::EnqueueSmartPlaylist { kind } => {
            controller.enqueue_smart_playlist(kind.into())
        }
        BridgeAction::CreateCustomSmartPlaylist { draft } => {
            controller.create_custom_smart_playlist(&draft)
        }
        BridgeAction::UpdateCustomSmartPlaylist { id, draft } => {
            controller.update_custom_smart_playlist(id, &draft)
        }
        BridgeAction::DeleteCustomSmartPlaylist { id } => {
            controller.delete_custom_smart_playlist(id)
        }
        BridgeAction::PlayCustomSmartPlaylist { id } => controller.play_custom_smart_playlist(id),
        BridgeAction::EnqueueCustomSmartPlaylist { id } => {
            controller.enqueue_custom_smart_playlist(id)
        }
        BridgeAction::SortQueue { sort_by } => controller.sort_queue(sort_by),
        BridgeAction::ReverseQueue => controller.reverse_queue(),
        BridgeAction::DeduplicateQueue => controller.deduplicate_queue(),
        BridgeAction::ToggleCurrentFavorite => controller.toggle_current_favorite(),
        BridgeAction::ToggleFavorite {
            uri,
            title,
            media_kind,
        } => controller.toggle_favorite(
            &uri,
            &title,
            media_kind.unwrap_or_else(|| media_kind_for_uri(&uri)),
        ),
        BridgeAction::RemoveFavorite { uri } => controller.remove_favorite(&uri),
        BridgeAction::PlayAllFavorites { query } => {
            let items: Vec<PlaylistItem> = controller
                .favorites(&query)
                .iter()
                .map(lumina_core::FavoriteEntry::playlist_item)
                .collect();
            if items.is_empty() {
                vec![ControllerEvent::Osd(OsdMessage::PlaylistEmpty)]
            } else {
                controller.open_resolved_items(items, false)
            }
        }
        BridgeAction::ListLibraryFolders
        | BridgeAction::CancelLibraryScan
        | BridgeAction::QueryLibrary { .. }
        | BridgeAction::MissingVideoMetadata { .. }
        | BridgeAction::UpdateProbedVideoMetadata { .. }
        | BridgeAction::GlobalSearch { .. }
        | BridgeAction::ListHistory { .. }
        | BridgeAction::RecentInProgress { .. }
        | BridgeAction::ListSavedPlaylists
        | BridgeAction::SavedPlaylistItems { .. }
        | BridgeAction::ExportQueueM3u { .. }
        | BridgeAction::QuerySmartPlaylist { .. }
        | BridgeAction::ListCustomSmartPlaylists
        | BridgeAction::QueryCustomSmartPlaylist { .. }
        | BridgeAction::PreviewCustomSmartPlaylist { .. }
        | BridgeAction::ListFavorites { .. } => Vec::new(),
    }
}

fn write_m3u_atomic(path: &std::path::Path, content: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
    }
    let temp = path.with_extension("tmp");
    std::fs::write(&temp, content.as_bytes()).map_err(|err| err.to_string())?;
    std::fs::rename(&temp, path).map_err(|err| {
        let _ = std::fs::remove_file(&temp);
        err.to_string()
    })
}

fn scan_folders(
    controller: &mut PlaybackController,
    folder_id: Option<i64>,
    refresh_metadata: bool,
) -> Vec<ControllerEvent> {
    let folders: Vec<_> = controller
        .library_folders()
        .into_iter()
        .filter(|folder| folder_id.is_none_or(|id| folder.id == id))
        .collect();
    if folders.is_empty() {
        let detail = match folder_id {
            Some(id) => format!("library folder {id} was not found"),
            None => "no library folders configured".to_string(),
        };
        return vec![ControllerEvent::Osd(OsdMessage::LibraryScanFailed(detail))];
    }
    let mut events = Vec::new();
    for folder in folders {
        match scan_and_sync_folder(controller.db(), folder.id, &folder.path, refresh_metadata) {
            Ok(items) => {
                events.push(ControllerEvent::LibraryChanged);
                events.push(ControllerEvent::Osd(OsdMessage::LibraryScanComplete(
                    items.len(),
                )));
            }
            Err(err) => events.push(ControllerEvent::Osd(OsdMessage::LibraryScanFailed(err))),
        }
    }
    events
}

fn custom_smart_playlist_validation_osd(error: &str) -> OsdMessage {
    if error.contains("name cannot be empty") {
        OsdMessage::SmartPlaylistNameEmpty
    } else if error.contains("limit must be between") {
        OsdMessage::SmartPlaylistInvalidLimit
    } else if error.contains("minimum duration cannot exceed maximum duration") {
        OsdMessage::SmartPlaylistInvalidDurationRange
    } else if error.contains("added within days must be a positive whole number") {
        OsdMessage::SmartPlaylistInvalidAddedWithin
    } else {
        OsdMessage::SmartPlaylistCreateFailed(error.to_string())
    }
}

fn warning_osd(text: impl Into<String>) -> BridgeEvent {
    BridgeEvent::Osd {
        kind: "warning".to_string(),
        text: text.into(),
        i18n_key: None,
        i18n_args: Vec::new(),
    }
}

/// Execute one P2 content action (library/history/playlists/favorites/search)
/// with access to the controller/database. Returns `Err(action)` for playback
/// or subtitle actions so the caller can route them to the existing path.
fn execute_content_action(
    controller: &mut PlaybackController,
    action: BridgeAction,
) -> Result<BridgeActionOutcome, BridgeAction> {
    let outcome = match action {
        BridgeAction::AddLibraryFolder { path } => {
            let events = controller.add_library_folder(&path);
            BridgeActionOutcome::from_events(events).with_folders(controller)
        }
        BridgeAction::RemoveLibraryFolder { id } => {
            let events = controller.remove_library_folder(id);
            BridgeActionOutcome::from_events(events).with_folders(controller)
        }
        BridgeAction::ListLibraryFolders => BridgeActionOutcome::default().with_folders(controller),
        BridgeAction::ScanLibrary {
            folder_id,
            refresh_metadata,
        } => {
            let events = scan_folders(controller, folder_id, refresh_metadata);
            BridgeActionOutcome::from_events(events).with_folders(controller)
        }
        BridgeAction::QueryLibrary {
            kind,
            query,
            sort_by,
            watched,
            tag,
            offset,
            limit,
        } => {
            let limit = limit.clamp(1, MAX_LIBRARY_PAGE);
            let dto = LibraryQueryDto {
                kind,
                query: query.clone(),
                sort_by,
                watched,
                tag: tag.clone(),
                offset,
                limit,
            };
            let items = controller.library_items_filtered_sorted(
                kind,
                &query,
                sort_by,
                watched.as_filter(),
                tag.as_deref(),
                offset..offset.saturating_add(limit),
            );
            let total = controller.library_items_filtered_count(
                kind,
                &query,
                watched.as_filter(),
                tag.as_deref(),
            );
            let page = project_library_page(controller.db(), &dto, items, total, false);
            BridgeActionOutcome {
                library_page: Some(page),
                ..Default::default()
            }
        }
        BridgeAction::MissingVideoMetadata { limit, after } => {
            let limit = limit.clamp(1, MAX_PROBE_LIMIT);
            let cursor = after.map(Into::into);
            let items = controller.missing_video_metadata_items_after(limit, cursor);
            let page = project_missing_metadata_page(controller.db(), items, limit);
            BridgeActionOutcome {
                library_page: Some(page),
                ..Default::default()
            }
        }
        BridgeAction::UpdateProbedVideoMetadata {
            uri,
            expected_modified_at,
            duration_secs,
            video_width,
            video_height,
        } => match controller.update_probed_video_metadata(
            &uri,
            expected_modified_at,
            duration_secs,
            video_width,
            video_height,
        ) {
            Ok((events, outcome)) => {
                let outcome = MetadataUpdateOutcomeDto::from(outcome);
                BridgeActionOutcome {
                    metadata_outcome: Some(outcome.as_str().to_string()),
                    ..BridgeActionOutcome::from_events(events)
                }
            }
            Err(err) => BridgeActionOutcome {
                events: vec![warning_osd(format!(
                    "ios: failed to persist video metadata: {err}"
                ))],
                ..Default::default()
            },
        },
        BridgeAction::GlobalSearch { query } => {
            let hits = controller.global_search(&query);
            let mut result = GlobalSearchResultDto::from_hits(&query, &hits);
            let counts: std::collections::HashMap<i64, u32> = controller
                .saved_playlists()
                .into_iter()
                .map(|playlist| (playlist.id, playlist.item_count))
                .collect();
            result.enrich_saved_playlist_counts(&counts);
            BridgeActionOutcome {
                search: Some(result),
                ..Default::default()
            }
        }
        BridgeAction::ListHistory { limit } => {
            let limit = limit.clamp(1, MAX_HISTORY_LIMIT);
            let entries = controller
                .history(limit)
                .iter()
                .map(HistoryEntryDto::from_entry)
                .collect();
            BridgeActionOutcome {
                history: Some(entries),
                ..Default::default()
            }
        }
        BridgeAction::RecentInProgress { limit } => {
            let limit = limit.clamp(1, MAX_HISTORY_LIMIT);
            let entries = controller
                .recent_in_progress(limit)
                .iter()
                .map(HistoryEntryDto::from_entry)
                .collect();
            BridgeActionOutcome {
                history: Some(entries),
                ..Default::default()
            }
        }
        BridgeAction::DeleteHistory { uri } => {
            BridgeActionOutcome::from_events(controller.delete_history(&uri))
        }
        BridgeAction::ClearHistory => BridgeActionOutcome::from_events(controller.clear_history()),
        BridgeAction::ListSavedPlaylists => {
            BridgeActionOutcome::default().with_saved_playlists(controller)
        }
        BridgeAction::SavedPlaylistItems { playlist_id } => {
            BridgeActionOutcome::default().with_playlist_items(controller, playlist_id)
        }
        BridgeAction::CreateSavedPlaylist { name } => {
            let events = controller.create_saved_playlist(&name);
            BridgeActionOutcome::from_events(events).with_saved_playlists(controller)
        }
        BridgeAction::RenameSavedPlaylist { playlist_id, name } => {
            let events = controller.rename_saved_playlist(playlist_id, &name);
            BridgeActionOutcome::from_events(events).with_saved_playlists(controller)
        }
        BridgeAction::DeleteSavedPlaylist { playlist_id } => {
            let events = controller.delete_saved_playlist(playlist_id);
            BridgeActionOutcome::from_events(events).with_saved_playlists(controller)
        }
        BridgeAction::AppendCurrentToPlaylist { playlist_id } => {
            let events = controller.add_current_to_playlist(playlist_id);
            BridgeActionOutcome::from_events(events)
                .with_saved_playlists(controller)
                .with_playlist_items(controller, playlist_id)
        }
        BridgeAction::RemoveSavedPlaylistItem {
            playlist_id,
            position,
        } => {
            let events = controller.remove_saved_playlist_item(playlist_id, position);
            BridgeActionOutcome::from_events(events)
                .with_saved_playlists(controller)
                .with_playlist_items(controller, playlist_id)
        }
        BridgeAction::PlaySavedPlaylistTrack {
            playlist_id,
            position,
        } => BridgeActionOutcome::from_events(
            controller.load_saved_playlist_track(playlist_id, position),
        ),
        BridgeAction::EnqueueSavedPlaylist { playlist_id } => {
            let items = controller.saved_playlist_items(playlist_id);
            let events = if items.is_empty() {
                vec![ControllerEvent::Osd(OsdMessage::PlaylistEmpty)]
            } else {
                controller.open_resolved_items(items, true)
            };
            BridgeActionOutcome::from_events(events)
        }
        BridgeAction::SaveQueueAsPlaylist { name, overwrite } => {
            let events = controller.save_queue_as_playlist_with_overwrite(&name, overwrite);
            BridgeActionOutcome::from_events(events).with_saved_playlists(controller)
        }
        BridgeAction::ImportM3u { path, enqueue } => {
            BridgeActionOutcome::from_events(controller.import_m3u_file(&path, enqueue))
        }
        BridgeAction::ExportQueueM3u { path, playlist_id } => match playlist_id {
            None => match controller.export_queue_to_m3u(&path) {
                Ok(()) => BridgeActionOutcome {
                    exported_items: Some(controller.playlist().len()),
                    ..Default::default()
                },
                Err(err) => BridgeActionOutcome {
                    events: vec![warning_osd(format!(
                        "ios: failed to export playlist: {err}"
                    ))],
                    ..Default::default()
                },
            },
            Some(id) => {
                let items = controller.saved_playlist_items(id);
                if items.is_empty() {
                    BridgeActionOutcome {
                        events: vec![BridgeEvent::from(ControllerEvent::Osd(
                            OsdMessage::PlaylistEmpty,
                        ))],
                        ..Default::default()
                    }
                } else {
                    match write_m3u_atomic(&path, &format_m3u(&items)) {
                        Ok(()) => BridgeActionOutcome {
                            exported_items: Some(items.len()),
                            ..Default::default()
                        },
                        Err(err) => BridgeActionOutcome {
                            events: vec![warning_osd(format!(
                                "ios: failed to export playlist: {err}"
                            ))],
                            ..Default::default()
                        },
                    }
                }
            }
        },
        BridgeAction::QuerySmartPlaylist { kind } => {
            let items = controller.smart_playlist_items(kind.into());
            BridgeActionOutcome {
                library_page: Some(project_library_items_page(controller.db(), items)),
                ..Default::default()
            }
        }
        BridgeAction::PlaySmartPlaylist { kind } => {
            BridgeActionOutcome::from_events(controller.play_smart_playlist(kind.into()))
        }
        BridgeAction::EnqueueSmartPlaylist { kind } => {
            BridgeActionOutcome::from_events(controller.enqueue_smart_playlist(kind.into()))
        }
        BridgeAction::ListCustomSmartPlaylists => {
            BridgeActionOutcome::default().with_custom_smart_playlists(controller)
        }
        BridgeAction::QueryCustomSmartPlaylist { id } => {
            let items = controller.custom_smart_playlist_items(id);
            BridgeActionOutcome {
                library_page: Some(project_library_items_page(controller.db(), items)),
                ..Default::default()
            }
        }
        BridgeAction::PreviewCustomSmartPlaylist { draft } => {
            let preview_draft = if draft.name.trim().is_empty() {
                CustomSmartPlaylistDraft {
                    name: "Preview".to_string(),
                    ..*draft
                }
            } else {
                *draft
            };
            match preview_draft.normalized() {
                Ok(normalized) => {
                    let items = controller.preview_custom_smart_playlist(&normalized);
                    BridgeActionOutcome {
                        library_page: Some(project_library_items_page(controller.db(), items)),
                        ..Default::default()
                    }
                }
                Err(err) => BridgeActionOutcome {
                    events: vec![BridgeEvent::from(ControllerEvent::Osd(
                        custom_smart_playlist_validation_osd(&err.to_string()),
                    ))],
                    ..Default::default()
                },
            }
        }
        BridgeAction::CreateCustomSmartPlaylist { draft } => {
            BridgeActionOutcome::from_events(controller.create_custom_smart_playlist(&draft))
                .with_custom_smart_playlists(controller)
        }
        BridgeAction::UpdateCustomSmartPlaylist { id, draft } => {
            BridgeActionOutcome::from_events(controller.update_custom_smart_playlist(id, &draft))
                .with_custom_smart_playlists(controller)
        }
        BridgeAction::DeleteCustomSmartPlaylist { id } => {
            BridgeActionOutcome::from_events(controller.delete_custom_smart_playlist(id))
                .with_custom_smart_playlists(controller)
        }
        BridgeAction::PlayCustomSmartPlaylist { id } => {
            BridgeActionOutcome::from_events(controller.play_custom_smart_playlist(id))
        }
        BridgeAction::EnqueueCustomSmartPlaylist { id } => {
            BridgeActionOutcome::from_events(controller.enqueue_custom_smart_playlist(id))
        }
        BridgeAction::CancelLibraryScan => BridgeActionOutcome::default(),
        BridgeAction::SortQueue { sort_by } => {
            BridgeActionOutcome::from_events(controller.sort_queue(sort_by))
        }
        BridgeAction::ReverseQueue => BridgeActionOutcome::from_events(controller.reverse_queue()),
        BridgeAction::DeduplicateQueue => {
            BridgeActionOutcome::from_events(controller.deduplicate_queue())
        }
        BridgeAction::ToggleCurrentFavorite => {
            BridgeActionOutcome::from_events(controller.toggle_current_favorite())
        }
        BridgeAction::ToggleFavorite {
            uri,
            title,
            media_kind,
        } => {
            let kind = media_kind.unwrap_or_else(|| media_kind_for_uri(&uri));
            BridgeActionOutcome::from_events(controller.toggle_favorite(&uri, &title, kind))
        }
        BridgeAction::RemoveFavorite { uri } => {
            BridgeActionOutcome::from_events(controller.remove_favorite(&uri))
        }
        BridgeAction::ListFavorites { query } => {
            let favorites = controller
                .favorites(&query)
                .into_iter()
                .map(|entry| {
                    FavoriteEntryDto::from_parts(
                        entry.uri,
                        entry.title,
                        entry.media_kind,
                        entry.added_at,
                    )
                })
                .collect();
            BridgeActionOutcome {
                favorites: Some(favorites),
                ..Default::default()
            }
        }
        BridgeAction::PlayAllFavorites { query } => {
            let items: Vec<PlaylistItem> = controller
                .favorites(&query)
                .iter()
                .map(lumina_core::FavoriteEntry::playlist_item)
                .collect();
            let events = if items.is_empty() {
                vec![ControllerEvent::Osd(OsdMessage::PlaylistEmpty)]
            } else {
                controller.open_resolved_items(items, false)
            };
            BridgeActionOutcome::from_events(events)
        }
        other => return Err(other),
    };
    Ok(outcome)
}

/// Execute one bridge action with access to the backend overlay state.
///
/// Unlike [`execute_action`], this validates and loads external subtitle
/// documents, updates the backend style/document projection and persists
/// appearance changes through the core config path before reporting success.
/// Failed or unsupported subtitle/style requests emit a warning OSD instead of
/// an optimistic success OSD.
pub fn execute_host_action(
    controller: &mut PlaybackController,
    backend: &IosBackend,
    action: BridgeAction,
) -> BridgeActionOutcome {
    let action = match execute_content_action(controller, action) {
        Ok(outcome) => return outcome,
        Err(action) => action,
    };
    match action {
        BridgeAction::DiscoverExternalSubtitles {
            media_uri,
            extra_search_paths,
            preferred_languages,
        } => {
            if media_uri.trim().is_empty() {
                return BridgeActionOutcome {
                    events: vec![warning_osd(
                        "ios: media URI is required for subtitle discovery",
                    )],
                    subtitle_discovery: None,
                    ..Default::default()
                };
            }
            let result =
                backend.discover_subtitles(&media_uri, &extra_search_paths, &preferred_languages);
            let count = result.candidates.len();
            BridgeActionOutcome {
                events: vec![BridgeEvent::SubtitleDiscovery { count }],
                subtitle_discovery: Some(result),
                ..Default::default()
            }
        }
        BridgeAction::AddExternalSubtitle { path }
        | BridgeAction::SelectExternalSubtitle { path: Some(path) } => {
            load_external_subtitle_action(controller, backend, path)
        }
        BridgeAction::SelectExternalSubtitle { path: None } => {
            let cleared = backend.clear_external_subtitle();
            let revision = backend.subtitle_revision();
            let mut events = Vec::new();
            if cleared {
                events.push(BridgeEvent::StateChanged);
                events.push(BridgeEvent::Osd {
                    kind: "subtitle".to_string(),
                    text: "External subtitle disabled".to_string(),
                    i18n_key: None,
                    i18n_args: Vec::new(),
                });
            } else {
                events.push(warning_osd("ios: no external subtitle is active"));
            }
            events.push(BridgeEvent::SubtitleChanged {
                revision,
                cue_count: 0,
                active_path: None,
            });
            BridgeActionOutcome {
                events,
                subtitle_discovery: None,
                ..Default::default()
            }
        }
        BridgeAction::SetSubtitleStyle { style } => {
            match apply_subtitle_style(controller, style.clone()) {
                Ok(controller_events) => {
                    backend.set_subtitle_style(style);
                    let mut events: Vec<BridgeEvent> = controller_events
                        .into_iter()
                        .map(BridgeEvent::from)
                        .collect();
                    events.push(BridgeEvent::SubtitleStyleChanged);
                    BridgeActionOutcome {
                        events,
                        subtitle_discovery: None,
                        ..Default::default()
                    }
                }
                Err(err) => BridgeActionOutcome {
                    events: vec![warning_osd(format!(
                        "ios: failed to save subtitle style: {err}"
                    ))],
                    subtitle_discovery: None,
                    ..Default::default()
                },
            }
        }
        BridgeAction::SetAppearance {
            language,
            theme_mode,
            accent_color,
        } => match apply_appearance_update(
            controller,
            language.as_deref(),
            theme_mode.as_deref(),
            accent_color.as_deref(),
        ) {
            Ok(controller_events) => {
                let appearance =
                    AppearanceSnapshotDto::from_config(&controller.config().appearance);
                let mut events: Vec<BridgeEvent> = controller_events
                    .into_iter()
                    .map(BridgeEvent::from)
                    .collect();
                events.push(BridgeEvent::AppearanceChanged {
                    language: appearance.language,
                    theme_mode: appearance.theme_mode,
                    accent_color: appearance.accent_color,
                });
                BridgeActionOutcome {
                    events,
                    subtitle_discovery: None,
                    ..Default::default()
                }
            }
            Err(err) => BridgeActionOutcome {
                events: vec![warning_osd(format!(
                    "ios: failed to update appearance: {err}"
                ))],
                subtitle_discovery: None,
                ..Default::default()
            },
        },
        BridgeAction::SetSubtitleTrack { track_id } => {
            // Selecting an embedded subtitle (or Off) clears a custom external
            // sidecar overlay so AVMediaSelectionGroup and the UIKit/SwiftUI
            // overlay never render duplicate subtitles.
            let cleared = backend.clear_external_subtitle();
            let mut events: Vec<BridgeEvent> =
                execute_action(controller, BridgeAction::SetSubtitleTrack { track_id })
                    .into_iter()
                    .map(BridgeEvent::from)
                    .collect();
            if cleared {
                events.push(BridgeEvent::SubtitleChanged {
                    revision: backend.subtitle_revision(),
                    cue_count: 0,
                    active_path: None,
                });
            }
            BridgeActionOutcome {
                events,
                subtitle_discovery: None,
                ..Default::default()
            }
        }
        other => BridgeActionOutcome {
            events: execute_action(controller, other)
                .into_iter()
                .map(BridgeEvent::from)
                .collect(),
            subtitle_discovery: None,
            ..Default::default()
        },
    }
}

fn load_external_subtitle_action(
    controller: &mut PlaybackController,
    backend: &IosBackend,
    path: PathBuf,
) -> BridgeActionOutcome {
    // There is no player surface to render cues on before media is loaded;
    // warn instead of loading a document behind an empty player.
    if controller.snapshot().source.is_none() {
        return BridgeActionOutcome {
            events: vec![warning_osd(
                "ios: open a media file before loading subtitles",
            )],
            subtitle_discovery: None,
            ..Default::default()
        };
    }
    match backend.load_external_subtitle(&path) {
        Err(err) => BridgeActionOutcome {
            events: vec![warning_osd(format!("ios: {err}"))],
            subtitle_discovery: None,
            ..Default::default()
        },
        Ok(summary) => {
            let display_name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
            let active_path = Some(summary.path.to_string_lossy().into_owned());
            let mut events = Vec::new();
            if controller.snapshot().active_subtitle_track.is_some() {
                events.extend(
                    controller
                        .set_subtitle_track(None)
                        .into_iter()
                        .map(BridgeEvent::from),
                );
            }
            if summary.cue_count == 0 {
                events.push(BridgeEvent::StateChanged);
                events.push(BridgeEvent::SubtitleChanged {
                    revision: summary.revision,
                    cue_count: 0,
                    active_path,
                });
                events.push(warning_osd(format!(
                    "ios: subtitle '{display_name}' contains no cues; overlay is empty"
                )));
            } else {
                let controller_events = controller.add_external_subtitle(path);
                events.extend(controller_events.into_iter().map(BridgeEvent::from));
                events.push(BridgeEvent::SubtitleChanged {
                    revision: summary.revision,
                    cue_count: summary.cue_count,
                    active_path,
                });
            }
            BridgeActionOutcome {
                events,
                subtitle_discovery: None,
                ..Default::default()
            }
        }
    }
}

/// Serializable projection of a [`ControllerEvent`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum BridgeEvent {
    StateChanged,
    PlaylistChanged,
    HistoryChanged,
    SavedPlaylistsChanged,
    LibraryChanged,
    FavoritesChanged,
    Osd {
        kind: String,
        text: String,
        /// Optional Prism i18n catalog key id for localized display
        /// (`None` for legacy/custom messages that only carry English text).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        i18n_key: Option<String>,
        /// Optional substitution arguments for `i18n_key`. Arguments starting
        /// with `@` reference another catalog key id (e.g. queue sort labels).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        i18n_args: Vec<String>,
    },
    Notice {
        text: String,
    },
    SleepQuit,
    SleepSuspend,
    SleepLock,
    SubtitleDiscovery {
        count: usize,
    },
    SubtitleChanged {
        revision: u64,
        cue_count: usize,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        active_path: Option<String>,
    },
    SubtitleStyleChanged,
    AppearanceChanged {
        language: String,
        theme_mode: String,
        accent_color: String,
    },
}

impl From<ControllerEvent> for BridgeEvent {
    fn from(event: ControllerEvent) -> Self {
        match event {
            ControllerEvent::StateChanged => Self::StateChanged,
            ControllerEvent::PlaylistChanged => Self::PlaylistChanged,
            ControllerEvent::HistoryChanged => Self::HistoryChanged,
            ControllerEvent::SavedPlaylistsChanged => Self::SavedPlaylistsChanged,
            ControllerEvent::LibraryChanged => Self::LibraryChanged,
            ControllerEvent::FavoritesChanged => Self::FavoritesChanged,
            ControllerEvent::Osd(message) => {
                let (kind, text) = osd_kind_and_text(&message);
                let (i18n_key, i18n_args) = match osd_i18n(&message) {
                    Some((key, args)) => (Some(key), args),
                    None => (None, Vec::new()),
                };
                Self::Osd {
                    kind,
                    text,
                    i18n_key,
                    i18n_args,
                }
            }
            ControllerEvent::Notice(text) => Self::Notice { text },
            ControllerEvent::SleepTimerTriggeredQuit => Self::SleepQuit,
            ControllerEvent::SleepTimerTriggeredSuspend => Self::SleepSuspend,
            ControllerEvent::SleepTimerTriggeredLockScreen => Self::SleepLock,
        }
    }
}

/// Prism i18n catalog key/args for P2 content OSD messages that the Swift
/// shell displays (library/history/playlists/favorites/queue). Keys match
/// `crates/lumina-ui/assets/i18n_catalog.tsv`; args prefixed with `@` are
/// catalog key ids that the Swift side localizes before substitution.
fn osd_i18n(message: &OsdMessage) -> Option<(String, Vec<String>)> {
    let (key, args): (&str, Vec<String>) = match message {
        OsdMessage::ResumedAt(time) => ("OsdResumedAt", vec![time.clone()]),
        OsdMessage::QueueSorted(sort_by) => {
            let sort_key = match sort_by {
                QueueSortBy::TitleAsc => "@OsdQueueSortTitleAsc",
                QueueSortBy::TitleDesc => "@OsdQueueSortTitleDesc",
                QueueSortBy::DurationAsc => "@OsdQueueSortDurationAsc",
                QueueSortBy::DurationDesc => "@OsdQueueSortDurationDesc",
            };
            ("OsdQueueSorted", vec![sort_key.to_string()])
        }
        OsdMessage::QueueReversed => ("OsdQueueReversed", Vec::new()),
        OsdMessage::NoQueueDuplicates => ("OsdNoQueueDuplicates", Vec::new()),
        OsdMessage::QueueDuplicatesRemoved(count) => {
            if *count == 1 {
                ("OsdQueueDuplicatesRemovedOne", Vec::new())
            } else {
                ("OsdQueueDuplicatesRemovedMany", vec![count.to_string()])
            }
        }
        OsdMessage::FavoriteAdded => ("OsdFavoriteAdded", Vec::new()),
        OsdMessage::FavoriteRemoved => ("OsdFavoriteRemoved", Vec::new()),
        OsdMessage::FavoriteUpdateFailed(error) => ("OsdFavoriteUpdateFailed", vec![error.clone()]),
        OsdMessage::LibraryFolderAdded => ("OsdLibraryFolderAdded", Vec::new()),
        OsdMessage::LibraryFolderRemoved => ("OsdLibraryFolderRemoved", Vec::new()),
        OsdMessage::LibraryFolderAddFailed(error) => {
            ("OsdLibraryFolderAddFailed", vec![error.clone()])
        }
        OsdMessage::LibraryFolderRemoveFailed(error) => {
            ("OsdLibraryFolderRemoveFailed", vec![error.clone()])
        }
        OsdMessage::LibraryScanComplete(count) => {
            ("OsdLibraryScanComplete", vec![count.to_string()])
        }
        OsdMessage::LibraryScanFailed(error) => ("OsdLibraryScanFailed", vec![error.clone()]),
        OsdMessage::NotAFolder(path) => ("OsdNotAFolder", vec![path.clone()]),
        OsdMessage::InvalidPlaylistName => ("OsdInvalidPlaylistName", Vec::new()),
        OsdMessage::PlaylistAlreadyExists(name) => ("OsdPlaylistAlreadyExists", vec![name.clone()]),
        OsdMessage::PlaylistCreateFailed(error) => ("OsdPlaylistCreateFailed", vec![error.clone()]),
        OsdMessage::PlaylistCreated(name) => ("OsdPlaylistCreated", vec![name.clone()]),
        OsdMessage::PlaylistSaveFailed(error) => ("OsdPlaylistSaveFailed", vec![error.clone()]),
        OsdMessage::PlaylistSaved(name) => ("OsdPlaylistSaved", vec![name.clone()]),
        OsdMessage::NothingPlaying => ("OsdNothingPlaying", Vec::new()),
        OsdMessage::PlaylistItemAdded => ("OsdPlaylistItemAdded", Vec::new()),
        OsdMessage::PlaylistUpdateFailed(error) => ("OsdPlaylistUpdateFailed", vec![error.clone()]),
        OsdMessage::PlaylistEmpty => ("OsdPlaylistEmpty", Vec::new()),
        OsdMessage::SmartPlaylistEmpty => ("OsdSmartPlaylistEmpty", Vec::new()),
        OsdMessage::SmartPlaylistNameEmpty => ("OsdSmartPlaylistNameEmpty", Vec::new()),
        OsdMessage::SmartPlaylistAlreadyExists(name) => {
            ("OsdSmartPlaylistAlreadyExists", vec![name.clone()])
        }
        OsdMessage::SmartPlaylistInvalidLimit => ("OsdSmartPlaylistInvalidLimit", Vec::new()),
        OsdMessage::SmartPlaylistInvalidDurationRange => {
            ("OsdSmartPlaylistInvalidDurationRange", Vec::new())
        }
        OsdMessage::SmartPlaylistInvalidAddedWithin => {
            ("OsdSmartPlaylistInvalidAddedWithin", Vec::new())
        }
        OsdMessage::SmartPlaylistCreated(name) => ("OsdSmartPlaylistCreated", vec![name.clone()]),
        OsdMessage::SmartPlaylistUpdated(name) => ("OsdSmartPlaylistUpdated", vec![name.clone()]),
        OsdMessage::SmartPlaylistCreateFailed(error) => {
            ("OsdSmartPlaylistCreateFailed", vec![error.clone()])
        }
        OsdMessage::SmartPlaylistUpdateFailed(error) => {
            ("OsdSmartPlaylistUpdateFailed", vec![error.clone()])
        }
        OsdMessage::SmartPlaylistDeleted => ("OsdSmartPlaylistDeleted", Vec::new()),
        OsdMessage::SmartPlaylistNotFound => ("OsdSmartPlaylistNotFound", Vec::new()),
        OsdMessage::SmartPlaylistDeleteFailed(error) => {
            ("OsdSmartPlaylistDeleteFailed", vec![error.clone()])
        }
        OsdMessage::PlaylistItemNotFound => ("OsdPlaylistItemNotFound", Vec::new()),
        OsdMessage::PlaylistLoaded => ("OsdPlaylistLoaded", Vec::new()),
        OsdMessage::PlaylistRenamed(name) => ("OsdPlaylistRenamed", vec![name.clone()]),
        OsdMessage::PlaylistNameUnavailable => ("OsdPlaylistNameUnavailable", Vec::new()),
        OsdMessage::PlaylistRenameFailed(error) => ("OsdPlaylistRenameFailed", vec![error.clone()]),
        OsdMessage::PlaylistDeleted => ("OsdPlaylistDeleted", Vec::new()),
        OsdMessage::PlaylistNotFound => ("OsdPlaylistNotFound", Vec::new()),
        OsdMessage::PlaylistDeleteFailed(error) => ("OsdPlaylistDeleteFailed", vec![error.clone()]),
        OsdMessage::PlaylistItemRemoved => ("OsdPlaylistItemRemoved", Vec::new()),
        OsdMessage::PlaylistReadFailed { path, error } => {
            ("OsdPlaylistReadFailed", vec![path.clone(), error.clone()])
        }
        OsdMessage::PlaylistNoEntries(path) => ("OsdPlaylistNoEntries", vec![path.clone()]),
        OsdMessage::PlaylistImported(count) => {
            if *count == 1 {
                ("OsdPlaylistImportedOne", Vec::new())
            } else {
                ("OsdPlaylistImportedMany", vec![count.to_string()])
            }
        }
        _ => return None,
    };
    Some((key.to_string(), args))
}

fn osd_kind_and_text(message: &OsdMessage) -> (String, String) {
    let kind = match message {
        OsdMessage::Error(_)
        | OsdMessage::FileNotFound(_)
        | OsdMessage::NotAMediaFile(_)
        | OsdMessage::UnsupportedMediaFile(_)
        | OsdMessage::NoPlayableMedia
        | OsdMessage::NoMediaLoaded
        | OsdMessage::NoVideoLoaded
        | OsdMessage::BookmarkAddFailed(_)
        | OsdMessage::BookmarkRenameFailed(_)
        | OsdMessage::BookmarkUpdateFailed(_)
        | OsdMessage::BookmarkNoteUpdateFailed(_)
        | OsdMessage::BookmarkDeleteFailed(_)
        | OsdMessage::SegmentBookmarkAddFailed(_)
        | OsdMessage::SubtitleDelaySaveFailed(_)
        | OsdMessage::ScreenshotFailed(_)
        | OsdMessage::FavoriteUpdateFailed(_)
        | OsdMessage::LibraryFolderAddFailed(_)
        | OsdMessage::LibraryFolderRemoveFailed(_)
        | OsdMessage::LibraryScanFailed(_)
        | OsdMessage::PlaylistCreateFailed(_)
        | OsdMessage::PlaylistSaveFailed(_)
        | OsdMessage::PlaylistUpdateFailed(_)
        | OsdMessage::PlaylistDeleteFailed(_)
        | OsdMessage::PlaylistReadFailed { .. }
        | OsdMessage::InvalidPlaylistName
        | OsdMessage::PlaylistAlreadyExists(_)
        | OsdMessage::PlaylistNameUnavailable
        | OsdMessage::PlaylistItemNotFound
        | OsdMessage::PlaylistNotFound
        | OsdMessage::PlaylistRenameFailed(_)
        | OsdMessage::PlaylistNoEntries(_)
        | OsdMessage::SmartPlaylistNameEmpty
        | OsdMessage::SmartPlaylistAlreadyExists(_)
        | OsdMessage::SmartPlaylistInvalidLimit
        | OsdMessage::SmartPlaylistInvalidDurationRange
        | OsdMessage::SmartPlaylistInvalidAddedWithin
        | OsdMessage::SmartPlaylistNotFound
        | OsdMessage::SmartPlaylistCreateFailed(_)
        | OsdMessage::SmartPlaylistUpdateFailed(_)
        | OsdMessage::WatchStatsResetFailed(_)
        | OsdMessage::ProfileSaveFailed(_) => "error",
        OsdMessage::Seek(_) | OsdMessage::SeekRelative { .. } => "seek",
        OsdMessage::Volume(_) => "volume",
        OsdMessage::Muted | OsdMessage::Unmuted => "mute",
        OsdMessage::Speed(_) => "speed",
        OsdMessage::HardwareDecoding(_) => "hardware_decoding",
        OsdMessage::ScreenshotSaved(_) => "screenshot",
        OsdMessage::AudioTrack(_) => "audio_track",
        OsdMessage::SubtitleTrack(_)
        | OsdMessage::SecondarySubtitleTrack(_)
        | OsdMessage::SubtitleLoaded(_)
        | OsdMessage::SubtitleDelay(_)
        | OsdMessage::SubtitleScale(_)
        | OsdMessage::SubtitlePosition(_)
        | OsdMessage::SubtitlesVisible(_)
        | OsdMessage::SubtitleCue { .. }
        | OsdMessage::SubtitleEncoding(_)
        | OsdMessage::SubtitleDelayZero
        | OsdMessage::SubtitleDelaySavedToSrt(_)
        | OsdMessage::SubtitleDelaySavedToFile { .. }
        | OsdMessage::NoSubtitleCuesFound
        | OsdMessage::UnsupportedSubtitleDelayFormat
        | OsdMessage::NoExternalSubtitleSelected
        | OsdMessage::NoExternalSrtSelected
        | OsdMessage::SubtitleCacheWriteRefused
        | OsdMessage::OpenMediaBeforeSubtitles
        | OsdMessage::PreferredLanguagesUpdated => "subtitle",
        OsdMessage::AbLoopCleared
        | OsdMessage::AbLoopA(_)
        | OsdMessage::AbLoopB(_)
        | OsdMessage::AbLoopRange { .. }
        | OsdMessage::NoAbLoopOrSubtitleCue => "ab_loop",
        OsdMessage::SleepTimerOff
        | OsdMessage::SleepTimerEndOfFile
        | OsdMessage::SleepTimerSet(_)
        | OsdMessage::SleepTimerCancelled
        | OsdMessage::SleepTimerPausedAtEof
        | OsdMessage::SleepTimerQuittingAtEof
        | OsdMessage::SleepTimerSuspendAtEof
        | OsdMessage::SleepTimerLockAtEof
        | OsdMessage::SleepTimerFinishedPaused
        | OsdMessage::SleepTimerFinishedQuitting
        | OsdMessage::SleepTimerFinishedSuspending
        | OsdMessage::SleepTimerFinishedLocking => "sleep",
        OsdMessage::PlaybackMode(_) => "playback_mode",
        OsdMessage::Chapter { .. }
        | OsdMessage::NoChapters
        | OsdMessage::ChapterNotFound
        | OsdMessage::FirstChapter
        | OsdMessage::LastChapter
        | OsdMessage::NoSkippableChapter
        | OsdMessage::ChapterSkipSettingsUpdated => "chapter",
        _ => "info",
    };
    (kind.to_string(), message.to_english_string())
}

/// Serializable projection of a [`PlayerSnapshot`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeSnapshot {
    pub status: PlaybackStatus,
    pub source: Option<MediaSource>,
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub buffering: bool,
    pub buffering_percent: Option<u8>,
    pub audio_tracks: Vec<TrackInfo>,
    pub subtitle_tracks: Vec<TrackInfo>,
    pub active_audio_track: Option<i64>,
    pub active_subtitle_track: Option<i64>,
    pub subtitle_visible: bool,
    pub chapters: Vec<ChapterInfo>,
    pub current_chapter: Option<usize>,
    pub hwdec_requested: HwDecMode,
    pub hwdec_in_use: Option<String>,
    pub last_error: Option<String>,
    pub viewport: ViewportSize,
    pub playlist: BridgePlaylist,
    /// Additive basic subtitle style snapshot (nil for legacy decode).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_style: Option<SubtitleStyleDto>,
    /// Additive active external subtitle document/cue projection.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_overlay: Option<SubtitleOverlaySnapshot>,
    /// Additive cached sidecar discovery candidates for the current media.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtitle_candidates: Vec<ExternalSubtitleCandidateDto>,
    /// Additive theme/locale appearance snapshot.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub appearance: Option<AppearanceSnapshotDto>,
    /// Additive monitored library folders with item counts.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub library_folders: Vec<LibraryFolderDto>,
    /// Additive recent in-progress history entries (resume rules applied).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub recent_in_progress: Vec<HistoryEntryDto>,
    /// Whether the currently loaded media is favorited.
    #[serde(default, skip_serializing_if = "is_false")]
    pub is_favorite: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

impl BridgeSnapshot {
    /// Project core controller state into the bridge DTO.
    pub fn project(snapshot: &PlayerSnapshot, playlist: &Playlist, viewport: ViewportSize) -> Self {
        let hwdec_in_use = if snapshot.hwdec_current.trim().is_empty() {
            None
        } else {
            Some(snapshot.hwdec_current.clone())
        };
        let items = playlist
            .items()
            .iter()
            .map(|item| BridgePlaylistItem {
                title: item.title.clone(),
                source: item.source.clone(),
                duration: item.duration_secs,
            })
            .collect();
        Self {
            status: snapshot.status,
            source: snapshot.source.clone(),
            title: snapshot.title.clone(),
            position: snapshot.position,
            duration: snapshot.duration,
            volume: snapshot.volume,
            muted: snapshot.muted,
            speed: snapshot.speed,
            buffering: snapshot.buffering,
            buffering_percent: snapshot.buffering_percent,
            audio_tracks: snapshot.audio_tracks.clone(),
            subtitle_tracks: snapshot.subtitle_tracks.clone(),
            active_audio_track: snapshot.active_audio_track,
            active_subtitle_track: snapshot.active_subtitle_track,
            subtitle_visible: snapshot.subtitle_visible,
            chapters: snapshot.chapters.clone(),
            current_chapter: snapshot.current_chapter,
            hwdec_requested: snapshot.hwdec_requested,
            hwdec_in_use,
            last_error: snapshot.last_error.clone(),
            viewport,
            playlist: BridgePlaylist {
                items,
                cursor: playlist.current_index(),
                repeat: playlist.repeat_mode(),
            },
            subtitle_style: None,
            subtitle_overlay: None,
            subtitle_candidates: Vec::new(),
            appearance: None,
            library_folders: Vec::new(),
            recent_in_progress: Vec::new(),
            is_favorite: snapshot.is_favorite,
        }
    }

    /// Apply the additive P2 library/history projection from the controller
    /// and its database.
    pub fn with_p2_projection(mut self, controller: &PlaybackController) -> Self {
        self.library_folders = controller
            .library_folders()
            .into_iter()
            .map(LibraryFolderDto::from)
            .collect();
        self.recent_in_progress = controller
            .recent_in_progress(50)
            .iter()
            .map(HistoryEntryDto::from_entry)
            .collect();
        self
    }

    /// Apply the backend subtitle overlay projection (style, active document
    /// cue at the snapshot playback position and cached candidates).
    pub fn with_subtitle_projection(mut self, projection: &SubtitleProjection) -> Self {
        self.subtitle_style = Some(projection.style.clone());
        self.subtitle_overlay = projection.overlay.clone();
        self.subtitle_candidates = projection.candidates.clone();
        self
    }

    /// Apply the persisted appearance snapshot.
    pub fn with_appearance(mut self, appearance: AppearanceSnapshotDto) -> Self {
        self.appearance = Some(appearance);
        self
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgePlaylist {
    pub items: Vec<BridgePlaylistItem>,
    pub cursor: Option<usize>,
    pub repeat: RepeatMode,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgePlaylistItem {
    pub title: String,
    pub source: MediaSource,
    pub duration: Option<f64>,
}

/// JSON response shape for `dispatch`, `poll_events` and `on_host_event`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct BridgeEventsResponse {
    pub events: Vec<BridgeEvent>,
    /// Additive discovery result for `discover_external_subtitles`; omitted for
    /// every other event response so legacy JSON shapes stay unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_discovery: Option<SubtitleDiscoveryResultDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_page: Option<LibraryPageDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub library_folders: Option<Vec<LibraryFolderDto>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub history: Option<Vec<HistoryEntryDto>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_playlists: Option<Vec<SavedPlaylistDto>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub saved_playlist_items: Option<Vec<SavedPlaylistItemDto>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub favorites: Option<Vec<FavoriteEntryDto>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<GlobalSearchResultDto>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata_outcome: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub exported_items: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_smart_playlists: Option<Vec<CustomSmartPlaylistViewDto>>,
}

impl BridgeEventsResponse {
    pub fn new(events: Vec<BridgeEvent>) -> Self {
        Self {
            events,
            subtitle_discovery: None,
            ..Default::default()
        }
    }

    /// Build a response carrying an optional subtitle discovery result.
    pub fn with_discovery(
        events: Vec<BridgeEvent>,
        subtitle_discovery: Option<SubtitleDiscoveryResultDto>,
    ) -> Self {
        Self {
            events,
            subtitle_discovery,
            ..Default::default()
        }
    }

    /// Project a full action outcome (events plus additive P2 payloads).
    pub fn from_outcome(outcome: BridgeActionOutcome) -> Self {
        Self {
            events: outcome.events,
            subtitle_discovery: outcome.subtitle_discovery,
            library_page: outcome.library_page,
            library_folders: outcome.library_folders,
            history: outcome.history,
            saved_playlists: outcome.saved_playlists,
            saved_playlist_items: outcome.saved_playlist_items,
            favorites: outcome.favorites,
            search: outcome.search,
            metadata_outcome: outcome.metadata_outcome,
            exported_items: outcome.exported_items,
            custom_smart_playlists: outcome.custom_smart_playlists,
        }
    }
}
