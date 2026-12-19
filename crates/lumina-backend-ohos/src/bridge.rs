//! Pure-Rust JSON projection helpers shared with the NAPI bridge crate.
//!
//! Core `PlayerSnapshot` and `ControllerEvent` intentionally do not implement
//! serde traits, so the NAPI bridge projects them through the additive DTOs in
//! this module. Keeping the projections here makes them host-testable without
//! compiling the NAPI cdylib.

use lumina_core::{
    AccentColor, AppThemeMode, AppearanceConfig, BackendFeature, ChapterInfo, ControllerEvent,
    CustomSmartPlaylistDraft, HwDecMode, Language, MediaKind, MediaSource, OsdMessage,
    ParityCapabilities, ParityFeature, PlatformCapabilities, PlaybackCapabilities,
    PlaybackController, PlaybackStatus, PlayerSnapshot, Playlist, QueueSortBy, RepeatMode,
    ScannedMediaItem, SmartPlaylistKind, SubtitleConfig, TrackInfo,
};
use lumina_mobile_core::{UiExemptFeature, UiP2PlatformCapabilities, UiParityCapabilities};
use serde::{Deserialize, Serialize};

use crate::avplayer::{
    AvPlayerCapabilities, AvPlayerEvent, UiCapabilityProjection, ViewportSize,
    validate_media_source, validate_url,
};
use crate::backend::AvPlayerBackend;
use crate::content::{
    BridgeContentSnapshot, LibraryFilter, execute_apply_library_scan, execute_export_m3u,
    execute_import_m3u, execute_scan_library_folder, execute_toggle_favorite,
    execute_update_media_tag, favorite_items, library_filter_items, open_or_enqueue_items,
    validate_content_action, validate_media_reference,
};
use crate::subtitles::{
    ExternalSubtitleCandidate, SubtitleCue, SubtitleStyle, SubtitleStylePreset,
    is_supported_subtitle_path, resolve_sandbox_path,
};

/// Upper bound applied to viewport dimensions accepted by the bridge action.
///
/// ArkTS reports logical window/surface sizes (in vp) via `resize_viewport`;
/// dimensions above this bound are clamped so malformed or extreme values
/// cannot overflow downstream UI/state calculations.
pub const MAX_VIEWPORT_DIMENSION: u32 = 16_384;

fn clamp_viewport_dimension(value: u32) -> u32 {
    value.min(MAX_VIEWPORT_DIMENSION)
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
    NextTrack,
    PreviousTrack,
    SetHwdec {
        mode: HwDecMode,
    },
    SetAbLoop {
        a: Option<f64>,
        b: Option<f64>,
    },
    /// Report the logical window/surface size (vp) to the playback backend.
    /// Zero dimensions are ignored by the controller; dimensions above
    /// [`MAX_VIEWPORT_DIMENSION`] are clamped before dispatch.
    ResizeViewport {
        width: u32,
        height: u32,
    },
    /// Open or enqueue a raw media URL string (validated/gated on the network
    /// capability before reaching the controller).
    OpenUrl {
        url: String,
        #[serde(default)]
        enqueue: bool,
    },
    /// Restore the queue persisted by the previous session without starting playback.
    RestoreSavedQueue,
    /// Jump to and play a specific queue position.
    PlayIndex {
        index: usize,
    },
    /// Remove one item from the queue.
    RemovePlaylistItem {
        index: usize,
    },
    /// Clear the queue and stop playback if active.
    ClearPlaylist,
    /// Replace the queue repeat/shuffle mode.
    SetRepeatMode {
        mode: RepeatMode,
    },
    /// Cycle the queue repeat/shuffle mode.
    CycleRepeatMode,
    /// Select an audio track id (`null` selects the backend default/off state).
    SetAudioTrack {
        track_id: Option<i64>,
    },
    /// Cycle through the reported audio tracks.
    CycleAudioTrack,
    /// Select a subtitle track id (`null` disables subtitles).
    SetSubtitleTrack {
        track_id: Option<i64>,
    },
    /// Cycle through the reported subtitle tracks.
    CycleSubtitleTrack,
    /// Report the XComponent surface id bound to the AVPlayer host (`null` clears).
    SetSurface {
        surface_id: Option<String>,
    },
    /// Discover sidecar external subtitles for a local sandbox media file.
    DiscoverExternalSubtitles {
        media_path: String,
    },
    /// Import an external subtitle file already copied into the app sandbox.
    AddExternalSubtitle {
        path: String,
    },
    /// Apply a canonical basic preset or a complete platform-neutral style.
    SetSubtitleStyle {
        #[serde(default)]
        preset: Option<SubtitleStylePreset>,
        #[serde(default)]
        style: Option<SubtitleStyle>,
    },
    /// Show or hide the external subtitle overlay.
    SetSubtitleVisibility {
        visible: bool,
    },
    /// Adjust the active subtitle cue delay in seconds (clamped by core).
    SetSubtitleDelay {
        delay_secs: f64,
    },
    /// Override the external subtitle encoding and reload the active cue.
    SetSubtitleCodepage {
        codepage: String,
    },
    /// Enable or disable automatic first-sidecar loading for local media.
    SetSubtitleAutoLoad {
        auto_load: bool,
    },
    /// Patch persisted shared `AppearanceConfig` fields.
    UpdateAppearance {
        #[serde(default)]
        language: Option<Language>,
        #[serde(default)]
        theme_mode: Option<AppThemeMode>,
        #[serde(default)]
        accent_color: Option<AccentColor>,
        #[serde(default)]
        hud_opacity: Option<f32>,
        #[serde(default)]
        hud_auto_hide_secs: Option<f32>,
    },
    /// Dispatch one discoverable keyboard/pointer/remote shortcut by stable id.
    Shortcut {
        id: String,
    },
    /// Sort the active queue using the shared `QueueSortBy` order.
    SortQueue {
        sort_by: QueueSortBy,
    },
    /// Reverse the active queue order while preserving the current cursor.
    ReverseQueue,
    /// Remove duplicate queue entries while preserving cursor consistency.
    DeduplicateQueue,
    /// Move one queue item to a new zero-based position.
    MovePlaylistItem {
        from: usize,
        to: usize,
    },

    // --- P2 media library (HarmonyOS W-A2) ---
    /// Refresh library folders in the next snapshot (query marker).
    ListLibraryFolders,
    /// Add a local sandbox folder to the monitored library.
    AddLibraryFolder {
        path: String,
    },
    /// Remove a monitored folder and its exclusive indexed items.
    RemoveLibraryFolder {
        id: i64,
    },
    /// Scan one registered folder id or a local sandbox folder path through
    /// the shared `lumina-core` scanner and synchronize it into `LibraryDb`.
    ScanLibraryFolder {
        #[serde(default)]
        folder_id: Option<i64>,
        #[serde(default)]
        path: Option<String>,
    },
    /// Apply host-supplied scanned items for a registered folder id.
    ApplyLibraryScan {
        folder_id: i64,
        items: Vec<ScannedMediaItem>,
    },
    /// Replace the snapshot library filter/sort state.
    SetLibraryFilter {
        #[serde(default)]
        filter: LibraryFilter,
    },
    /// Replace the queue with the currently filtered library items and play.
    PlayLibrary,
    /// Append the currently filtered library items to the queue.
    EnqueueLibrary,
    /// Play a library item at its resume position (core resume rule applies).
    PlayLibraryItem {
        uri: String,
    },
    /// Append a library item to the queue.
    EnqueueLibraryItem {
        uri: String,
    },
    /// Attach a custom tag to an media URI.
    AddMediaTag {
        uri: String,
        tag: String,
    },
    /// Remove a custom tag from a media URI.
    RemoveMediaTag {
        uri: String,
        tag: String,
    },

    // --- P2 history / playlists / favorites / search ---
    /// Refresh history rows in the next snapshot (query marker).
    ListHistory,
    /// Update the snapshot history limit (`0` uses the default).
    QueryHistory {
        #[serde(default)]
        limit: Option<usize>,
    },
    /// Delete one history row by URI.
    DeleteHistory {
        uri: String,
    },
    /// Clear all playback history.
    ClearHistory,
    /// Play a history entry at its saved resume position.
    PlayHistory {
        uri: String,
    },
    /// Append a history entry to the queue.
    EnqueueHistory {
        uri: String,
    },
    /// Refresh saved playlists in the next snapshot (query marker).
    ListSavedPlaylists,
    /// Create an empty named saved playlist.
    CreateSavedPlaylist {
        name: String,
    },
    /// Rename an existing saved playlist.
    RenameSavedPlaylist {
        id: i64,
        name: String,
    },
    /// Delete a saved playlist.
    DeleteSavedPlaylist {
        id: i64,
    },
    /// Append the currently playing item to a saved playlist.
    AddCurrentToSavedPlaylist {
        playlist_id: i64,
    },
    /// Save the current queue as a named playlist (existing names require
    /// explicit `overwrite: true`).
    SaveQueueAsPlaylist {
        name: String,
        #[serde(default)]
        overwrite: bool,
    },
    /// Remove one item from a saved playlist by zero-based position.
    RemoveSavedPlaylistItem {
        playlist_id: i64,
        position: usize,
    },
    /// Load a saved playlist into the queue and start at `position` (default 0).
    PlaySavedPlaylist {
        playlist_id: i64,
        #[serde(default)]
        position: Option<usize>,
    },
    /// Append a saved playlist's items to the queue without replacing it.
    EnqueueSavedPlaylist {
        playlist_id: i64,
    },
    /// Import an M3U/M3U8 playlist from the sandbox (shared decoder supports
    /// UTF-8/UTF-16/GBK and CUE ranges).
    ImportM3u {
        path: String,
        #[serde(default)]
        enqueue: bool,
        /// Optional directory used to resolve relative playlist entries
        /// (defaults to the playlist file's parent directory).
        #[serde(default)]
        base_dir: Option<String>,
    },
    /// Export the active queue to an M3U file inside the sandbox.
    ExportM3u {
        path: String,
    },
    /// Toggle a favorite by URI, optional title and media kind.
    ToggleFavorite {
        uri: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        media_kind: Option<MediaKind>,
    },
    /// Toggle the favorite flag for the currently loaded media.
    ToggleCurrentFavorite,
    /// Remove a favorite by URI.
    RemoveFavorite {
        uri: String,
    },
    /// Update the snapshot favorites search query.
    QueryFavorites {
        #[serde(default)]
        query: String,
    },
    /// Replace the queue with matching favorites and play.
    PlayFavorites {
        #[serde(default)]
        query: Option<String>,
    },
    /// Append matching favorites to the queue.
    EnqueueFavorites {
        #[serde(default)]
        query: Option<String>,
    },
    /// Update the merged global-search query projected in snapshots.
    GlobalSearch {
        query: String,
    },
    /// Replace the queue with a built-in smart playlist and play.
    PlaySmartPlaylist {
        kind: SmartPlaylistKind,
    },
    /// Append a built-in smart playlist to the queue.
    EnqueueSmartPlaylist {
        kind: SmartPlaylistKind,
    },
    /// Create a custom smart playlist rule.
    CreateCustomSmartPlaylist {
        draft: CustomSmartPlaylistDraft,
    },
    /// Update an existing custom smart playlist rule.
    UpdateCustomSmartPlaylist {
        id: i64,
        draft: CustomSmartPlaylistDraft,
    },
    /// Delete a custom smart playlist rule.
    DeleteCustomSmartPlaylist {
        id: i64,
    },
    /// Replace the queue with a custom smart playlist and play.
    PlayCustomSmartPlaylist {
        id: i64,
    },
    /// Append a custom smart playlist to the queue.
    EnqueueCustomSmartPlaylist {
        id: i64,
    },
}

/// Parse a `dispatch` action JSON payload with stable NAPI error prefixes.
pub fn parse_bridge_action(input: &str) -> Result<BridgeAction, String> {
    let value: serde_json::Value = serde_json::from_str(input)
        .map_err(|err| format!("invalid_json: failed to parse action JSON: {err}"))?;
    serde_json::from_value(value).map_err(|err| format!("invalid_action: {err}"))
}

/// Parse an input JSON string as an [`AvPlayerEvent`].
pub fn parse_av_player_event(input: &str) -> Result<AvPlayerEvent, String> {
    serde_json::from_str(input)
        .map_err(|err| format!("invalid_json: failed to parse AVPlayer event JSON: {err}"))
}

/// Validate a bridge action against the backend capabilities before dispatch.
///
/// Returns an `invalid_action:`-prefixed message for malformed URL/source
/// values, network sources when the network capability is disabled, and track
/// selection actions when track selection is unsupported. The NAPI bridge calls
/// this before [`execute_action_with_backend`]; contract tests exercise the
/// gating directly with modified capability snapshots.
pub fn validate_bridge_action(
    action: &BridgeAction,
    capabilities: &AvPlayerCapabilities,
) -> Result<(), String> {
    let invalid = |message: String| format!("invalid_action: {message}");
    let shared = capabilities.shared_playback_capabilities();
    validate_content_action(action, &capabilities.parity_capabilities(), capabilities)?;
    let require_feature = |feature: BackendFeature, label: &str| -> Result<(), String> {
        if shared.supports(feature) {
            Ok(())
        } else {
            Err(invalid(format!(
                "{label} is not supported by the current OHOS AVPlayer capabilities"
            )))
        }
    };
    match action {
        BridgeAction::OpenSource { source } => {
            validate_media_source(source, capabilities.supports_network).map_err(invalid)
        }
        BridgeAction::OpenSources { sources } | BridgeAction::EnqueueSources { sources } => {
            for source in sources {
                validate_media_source(source, capabilities.supports_network).map_err(invalid)?;
            }
            Ok(())
        }
        BridgeAction::OpenUrl { url, .. } => {
            validate_url(url, capabilities.supports_network).map_err(invalid)
        }
        BridgeAction::SetAudioTrack { .. }
        | BridgeAction::CycleAudioTrack
        | BridgeAction::SetSubtitleTrack { .. }
        | BridgeAction::CycleSubtitleTrack => {
            if capabilities.supports_track_select {
                Ok(())
            } else {
                Err(invalid(
                    "track selection is not supported by the current OHOS AVPlayer capabilities"
                        .to_string(),
                ))
            }
        }
        BridgeAction::DiscoverExternalSubtitles { media_path } => {
            require_feature(
                BackendFeature::ExternalSubtitles,
                "external subtitle discovery",
            )?;
            let path = resolve_sandbox_path(media_path).map_err(invalid)?;
            if !path.is_file() {
                return Err(invalid(format!(
                    "media file does not exist: {}",
                    path.display()
                )));
            }
            Ok(())
        }
        BridgeAction::AddExternalSubtitle { path } => {
            require_feature(
                BackendFeature::ExternalSubtitles,
                "external subtitle loading",
            )?;
            let path = resolve_sandbox_path(path).map_err(invalid)?;
            if !is_supported_subtitle_path(&path) {
                return Err(invalid(format!(
                    "unsupported subtitle format for '{}' (supported: srt, vtt, ass, ssa)",
                    path.display()
                )));
            }
            if !path.is_file() {
                return Err(invalid(format!(
                    "subtitle file does not exist: {}",
                    path.display()
                )));
            }
            Ok(())
        }
        BridgeAction::SetSubtitleStyle { preset, style } => {
            require_feature(BackendFeature::SubtitleStyle, "subtitle styling")?;
            match (preset, style) {
                (None, None) => Err(invalid(
                    "set_subtitle_style requires either preset or style".to_string(),
                )),
                (Some(_), Some(_)) => Err(invalid(
                    "set_subtitle_style accepts either preset or style, not both".to_string(),
                )),
                (_, Some(style)) => style.validate().map_err(invalid),
                (Some(_), None) => Ok(()),
            }
        }
        BridgeAction::SetSubtitleVisibility { .. } => {
            require_feature(BackendFeature::SubtitleVisibility, "subtitle visibility")
        }
        BridgeAction::SetSubtitleDelay { delay_secs } => {
            require_feature(BackendFeature::SubtitleDelay, "subtitle delay")?;
            if !delay_secs.is_finite() {
                return Err(invalid(
                    "subtitle delay must be a finite number of seconds".to_string(),
                ));
            }
            Ok(())
        }
        BridgeAction::SetSubtitleCodepage { codepage } => {
            require_feature(BackendFeature::SubtitleCodepage, "subtitle codepage")?;
            let normalized = lumina_core::subtitles::normalize_codepage(codepage);
            if normalized != lumina_core::subtitles::SUBTITLE_CODEPAGE_AUTO
                && lumina_core::subtitles::encoding_for_label(&normalized).is_none()
            {
                return Err(invalid(format!(
                    "unsupported subtitle codepage '{codepage}'"
                )));
            }
            Ok(())
        }
        BridgeAction::SetSubtitleAutoLoad { .. } => require_feature(
            BackendFeature::ExternalSubtitles,
            "external subtitle auto-load",
        ),
        BridgeAction::UpdateAppearance {
            hud_opacity,
            hud_auto_hide_secs,
            ..
        } => {
            if hud_opacity.is_some_and(|value| !value.is_finite()) {
                return Err(invalid("hud_opacity must be a finite number".to_string()));
            }
            if hud_auto_hide_secs.is_some_and(|value| !value.is_finite()) {
                return Err(invalid(
                    "hud_auto_hide_secs must be a finite number".to_string(),
                ));
            }
            Ok(())
        }
        BridgeAction::Shortcut { id } => {
            if ohos_shortcut(id).is_some() {
                Ok(())
            } else {
                Err(invalid(format!("unknown shortcut id '{id}'")))
            }
        }
        _ => Ok(()),
    }
}

/// Apply one bridge action to the shared playback controller.
///
pub fn execute_action(
    controller: &mut PlaybackController,
    action: BridgeAction,
) -> Vec<ControllerEvent> {
    execute_action_impl(controller, None, action)
}

/// Apply one bridge action including backend-owned platform metadata (surface
/// binding). The NAPI bridge uses this entry point so `set_surface` updates the
/// AVPlayer backend snapshot state.
pub fn execute_action_with_backend(
    controller: &mut PlaybackController,
    backend: &AvPlayerBackend,
    action: BridgeAction,
) -> Vec<ControllerEvent> {
    execute_action_impl(controller, Some(backend), action)
}

fn execute_action_impl(
    controller: &mut PlaybackController,
    backend: Option<&AvPlayerBackend>,
    action: BridgeAction,
) -> Vec<ControllerEvent> {
    match action {
        BridgeAction::OpenSource { source } => controller.open_source(source),
        BridgeAction::OpenSources { sources } => controller.open_sources(sources),
        BridgeAction::EnqueueSources { sources } => controller.enqueue_sources(sources),
        BridgeAction::OpenUrl { url, enqueue } => controller.open_url(&url, enqueue),
        BridgeAction::RestoreSavedQueue => controller.restore_saved_queue(),
        BridgeAction::Play => controller.play(),
        BridgeAction::Pause => controller.pause(),
        BridgeAction::TogglePause => controller.toggle_pause(),
        BridgeAction::Stop => controller.stop(),
        BridgeAction::SeekAbsolute { seconds } => controller.seek_absolute(seconds),
        BridgeAction::SeekRelative { delta_secs } => controller.seek_relative(delta_secs),
        BridgeAction::SetVolume { volume } => controller.set_volume(volume),
        BridgeAction::SetMuted { muted } => controller.set_muted(muted),
        BridgeAction::SetSpeed { speed } => controller.set_speed(speed),
        BridgeAction::NextTrack => controller.next_track(),
        BridgeAction::PreviousTrack => controller.previous_track(),
        BridgeAction::PlayIndex { index } => controller.play_index(index),
        BridgeAction::RemovePlaylistItem { index } => controller.remove_playlist_item(index),
        BridgeAction::ClearPlaylist => controller.clear_playlist(),
        BridgeAction::SetRepeatMode { mode } => controller.set_repeat_mode(mode),
        BridgeAction::CycleRepeatMode => controller.cycle_repeat_mode(),
        BridgeAction::SetAudioTrack { track_id } => controller.set_audio_track(track_id),
        BridgeAction::CycleAudioTrack => controller.cycle_audio_track(),
        BridgeAction::SetSubtitleTrack { track_id } => controller.set_subtitle_track(track_id),
        BridgeAction::CycleSubtitleTrack => controller.cycle_subtitle_track(),
        BridgeAction::SetHwdec { mode } => controller.set_hwdec(mode),
        BridgeAction::SetAbLoop { a, b } => controller.set_ab_loop(a, b),
        BridgeAction::ResizeViewport { width, height } => {
            controller.resize_viewport(
                clamp_viewport_dimension(width),
                clamp_viewport_dimension(height),
            );
            Vec::new()
        }
        BridgeAction::SetSurface { surface_id } => {
            if let Some(backend) = backend {
                backend.set_surface(surface_id);
            }
            Vec::new()
        }
        BridgeAction::DiscoverExternalSubtitles { media_path } => {
            let Some(backend) = backend else {
                return Vec::new();
            };
            match resolve_sandbox_path(&media_path) {
                Ok(path) => {
                    let preferred = parse_preferred_languages(
                        &controller.config().subtitles.preferred_languages,
                    );
                    let _ = backend.discover_subtitles(&path, &[], &preferred);
                }
                Err(message) => {
                    return vec![ControllerEvent::Osd(OsdMessage::Error(message))];
                }
            }
            Vec::new()
        }
        BridgeAction::AddExternalSubtitle { path } => match resolve_sandbox_path(&path) {
            Ok(path) => controller.add_external_subtitle(path),
            Err(message) => vec![ControllerEvent::Osd(OsdMessage::Error(message))],
        },
        BridgeAction::SetSubtitleStyle { preset, style } => {
            let target = match style {
                Some(style) => style,
                None => preset.unwrap_or_default().style(),
            };
            if let Err(message) = target.validate() {
                return vec![ControllerEvent::Osd(OsdMessage::Error(message))];
            }
            let mut next = controller.config().clone();
            target.apply_to_config(&mut next.subtitles);
            next.validate();
            match controller.update_config(next) {
                Ok(events) => events,
                Err(err) => vec![ControllerEvent::Osd(OsdMessage::Error(format!(
                    "ohos: failed to save subtitle style: {err}"
                )))],
            }
        }
        BridgeAction::SetSubtitleVisibility { visible } => {
            controller.set_subtitle_visibility(visible)
        }
        BridgeAction::SetSubtitleDelay { delay_secs } => controller.set_subtitle_delay(delay_secs),
        BridgeAction::SetSubtitleCodepage { codepage } => {
            controller.set_subtitle_codepage(codepage)
        }
        BridgeAction::SetSubtitleAutoLoad { auto_load } => {
            let mut next = controller.config().clone();
            next.subtitles.auto_load = auto_load;
            next.validate();
            match controller.update_config(next) {
                Ok(events) => events,
                Err(err) => vec![ControllerEvent::Osd(OsdMessage::Error(format!(
                    "ohos: failed to save subtitle auto-load: {err}"
                )))],
            }
        }
        BridgeAction::UpdateAppearance {
            language,
            theme_mode,
            accent_color,
            hud_opacity,
            hud_auto_hide_secs,
        } => {
            let mut appearance = controller.config().appearance.clone();
            if let Some(language) = language {
                appearance.language = language;
            }
            if let Some(theme_mode) = theme_mode {
                appearance.theme_mode = theme_mode;
            }
            if let Some(accent_color) = accent_color {
                appearance.accent_color = accent_color;
            }
            if let Some(hud_opacity) = hud_opacity {
                appearance.hud_opacity = hud_opacity;
            }
            if let Some(hud_auto_hide_secs) = hud_auto_hide_secs {
                appearance.hud_auto_hide_secs = hud_auto_hide_secs;
            }
            match controller.update_appearance_config(appearance) {
                Ok(events) => events,
                Err(err) => vec![ControllerEvent::Osd(OsdMessage::Error(format!(
                    "ohos: failed to save appearance: {err}"
                )))],
            }
        }
        BridgeAction::Shortcut { id } => execute_shortcut(controller, &id),
        BridgeAction::SortQueue { sort_by } => controller.sort_queue(sort_by),
        BridgeAction::ReverseQueue => controller.reverse_queue(),
        BridgeAction::DeduplicateQueue => controller.deduplicate_queue(),
        BridgeAction::MovePlaylistItem { from, to } => controller.move_playlist_item(from, to),
        BridgeAction::ListLibraryFolders
        | BridgeAction::ListHistory
        | BridgeAction::ListSavedPlaylists => Vec::new(),
        BridgeAction::SetLibraryFilter { filter } => {
            if let Some(backend) = backend {
                let filter = filter.normalized();
                backend.update_content_state(|state| state.library_filter = filter);
            }
            Vec::new()
        }
        BridgeAction::QueryHistory { limit } => {
            if let Some(backend) = backend {
                backend.update_content_state(|state| {
                    if let Some(limit) = limit {
                        state.history_limit = limit;
                    }
                });
            }
            Vec::new()
        }
        BridgeAction::QueryFavorites { query } => {
            if let Some(backend) = backend {
                let query = query.trim().to_string();
                backend.update_content_state(|state| state.favorites_query = query);
            }
            Vec::new()
        }
        BridgeAction::GlobalSearch { query } => {
            if let Some(backend) = backend {
                let query = query.trim().to_string();
                backend.update_content_state(|state| state.global_search_query = query);
            }
            Vec::new()
        }
        BridgeAction::AddLibraryFolder { path } => match resolve_sandbox_path(&path) {
            Ok(path) => controller.add_library_folder(path),
            Err(message) => vec![ControllerEvent::Osd(OsdMessage::Error(message))],
        },
        BridgeAction::RemoveLibraryFolder { id } => controller.remove_library_folder(id),
        BridgeAction::ScanLibraryFolder { folder_id, path } => {
            execute_scan_library_folder(controller, backend, folder_id, path)
        }
        BridgeAction::ApplyLibraryScan { folder_id, items } => {
            execute_apply_library_scan(controller, backend, folder_id, items)
        }
        BridgeAction::PlayLibrary => {
            let filter = backend
                .map(|backend| backend.content_state().library_filter.normalized())
                .unwrap_or_default();
            let items = library_filter_items(controller, &filter);
            open_or_enqueue_items(controller, items, false)
        }
        BridgeAction::EnqueueLibrary => {
            let filter = backend
                .map(|backend| backend.content_state().library_filter.normalized())
                .unwrap_or_default();
            let items = library_filter_items(controller, &filter);
            open_or_enqueue_items(controller, items, true)
        }
        BridgeAction::PlayLibraryItem { uri } | BridgeAction::PlayHistory { uri } => {
            match validate_media_reference(&uri, &AvPlayerCapabilities::ohos_v1()) {
                Ok(source) => controller.open_source(source),
                Err(message) => vec![ControllerEvent::Osd(OsdMessage::Error(message))],
            }
        }
        BridgeAction::EnqueueLibraryItem { uri } | BridgeAction::EnqueueHistory { uri } => {
            match validate_media_reference(&uri, &AvPlayerCapabilities::ohos_v1()) {
                Ok(source) => controller.enqueue_sources(vec![source]),
                Err(message) => vec![ControllerEvent::Osd(OsdMessage::Error(message))],
            }
        }
        BridgeAction::AddMediaTag { uri, tag } => {
            execute_update_media_tag(controller, &uri, &tag, true)
        }
        BridgeAction::RemoveMediaTag { uri, tag } => {
            execute_update_media_tag(controller, &uri, &tag, false)
        }
        BridgeAction::DeleteHistory { uri } => controller.delete_history(&uri),
        BridgeAction::ClearHistory => controller.clear_history(),
        BridgeAction::CreateSavedPlaylist { name } => controller.create_saved_playlist(&name),
        BridgeAction::RenameSavedPlaylist { id, name } => {
            controller.rename_saved_playlist(id, &name)
        }
        BridgeAction::DeleteSavedPlaylist { id } => controller.delete_saved_playlist(id),
        BridgeAction::AddCurrentToSavedPlaylist { playlist_id } => {
            controller.add_current_to_playlist(playlist_id)
        }
        BridgeAction::SaveQueueAsPlaylist { name, overwrite } => {
            controller.save_queue_as_playlist_with_overwrite(&name, overwrite)
        }
        BridgeAction::RemoveSavedPlaylistItem {
            playlist_id,
            position,
        } => controller.remove_saved_playlist_item(playlist_id, position),
        BridgeAction::PlaySavedPlaylist {
            playlist_id,
            position,
        } => controller.load_saved_playlist_track(playlist_id, position.unwrap_or(0)),
        BridgeAction::EnqueueSavedPlaylist { playlist_id } => {
            let items = controller.saved_playlist_items(playlist_id);
            if items.is_empty() {
                vec![ControllerEvent::Osd(OsdMessage::PlaylistEmpty)]
            } else {
                controller.open_resolved_items(items, true)
            }
        }
        BridgeAction::ImportM3u {
            path,
            enqueue,
            base_dir,
        } => match resolve_sandbox_path(&path) {
            Ok(path) => {
                let resolved_base = match base_dir {
                    Some(raw) => match resolve_sandbox_path(&raw) {
                        Ok(base) => Some(base),
                        Err(message) => {
                            return vec![ControllerEvent::Osd(OsdMessage::Error(message))];
                        }
                    },
                    None => None,
                };
                execute_import_m3u(controller, &path, resolved_base.as_deref(), enqueue)
            }
            Err(message) => vec![ControllerEvent::Osd(OsdMessage::Error(message))],
        },
        BridgeAction::ExportM3u { path } => match resolve_sandbox_path(&path) {
            Ok(path) => execute_export_m3u(controller, &path),
            Err(message) => vec![ControllerEvent::Osd(OsdMessage::Error(message))],
        },
        BridgeAction::ToggleFavorite {
            uri,
            title,
            media_kind,
        } => execute_toggle_favorite(controller, &uri, title, media_kind),
        BridgeAction::ToggleCurrentFavorite => controller.toggle_current_favorite(),
        BridgeAction::RemoveFavorite { uri } => controller.remove_favorite(&uri),
        BridgeAction::PlayFavorites { query } => {
            let query = query.unwrap_or_else(|| {
                backend
                    .map(|backend| backend.content_state().favorites_query)
                    .unwrap_or_default()
            });
            let items = favorite_items(controller, &query);
            open_or_enqueue_items(controller, items, false)
        }
        BridgeAction::EnqueueFavorites { query } => {
            let query = query.unwrap_or_else(|| {
                backend
                    .map(|backend| backend.content_state().favorites_query)
                    .unwrap_or_default()
            });
            let items = favorite_items(controller, &query);
            open_or_enqueue_items(controller, items, true)
        }
        BridgeAction::PlaySmartPlaylist { kind } => controller.play_smart_playlist(kind),
        BridgeAction::EnqueueSmartPlaylist { kind } => controller.enqueue_smart_playlist(kind),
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
    }
}

/// One discoverable shortcut definition exposed to the ArkTS shell.
///
/// `label_key` is a Prism shared i18n catalog stable key id; `action` is the
/// stable action id understood by the shell (controller shortcuts dispatch
/// through `{"action":"shortcut","id":"<id>"}`, window/navigation actions
/// are handled by ArkTS).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BridgeShortcutDefinition {
    pub id: String,
    pub chord: String,
    pub action: String,
    pub label_key: String,
}

fn shortcut(id: &str, chord: &str, action: &str, label_key: &str) -> BridgeShortcutDefinition {
    BridgeShortcutDefinition {
        id: id.to_string(),
        chord: chord.to_string(),
        action: action.to_string(),
        label_key: label_key.to_string(),
    }
}

/// Discoverable keyboard/pointer/remote shortcut help definitions.
///
/// Every entry uses an unmodified key/chord that the ArkTS `shortcutIdForEvent`
/// handler maps directly (no modifier state is required), or is a window/
/// navigation action handled by the shell. `label_key` values are Prism shared
/// catalog ids where available; missing labels use the documented OHOS-local
/// `ohos.*` namespace.
pub fn ohos_shortcuts() -> Vec<BridgeShortcutDefinition> {
    vec![
        shortcut("play_pause", "space", "toggle_pause", "ActionPlayPause"),
        shortcut(
            "seek_backward",
            "left",
            "seek_relative",
            "ActionSeekBackward",
        ),
        shortcut(
            "seek_forward",
            "right",
            "seek_relative",
            "ActionSeekForward",
        ),
        shortcut("volume_up", "up", "set_volume", "ActionVolumeUp"),
        shortcut("volume_down", "down", "set_volume", "ActionVolumeDown"),
        shortcut("mute", "m", "set_muted", "ActionMute"),
        shortcut("speed_down", "[", "set_speed", "ActionSpeedDown"),
        shortcut("speed_up", "]", "set_speed", "ActionSpeedUp"),
        shortcut("speed_reset", "backspace", "set_speed", "ActionSpeedReset"),
        shortcut(
            "toggle_fullscreen",
            "f",
            "toggle_fullscreen",
            "ActionFullscreen",
        ),
        shortcut(
            "exit_fullscreen",
            "escape/back",
            "exit_fullscreen",
            "ActionExitFullscreen",
        ),
        shortcut("rotate_orientation", "r", "rotate_orientation", "Rotate"),
        shortcut("next_track", "n", "next_track", "ActionNext"),
        shortcut("previous_track", "p", "previous_track", "ActionPrevious"),
        shortcut(
            "cycle_subtitle",
            "v",
            "cycle_subtitle_track",
            "ActionCycleSubtitle",
        ),
        shortcut(
            "toggle_subtitles",
            "u",
            "toggle_subtitle_visibility",
            "ActionToggleSubVisibility",
        ),
        shortcut("cycle_audio", "a", "cycle_audio_track", "ActionCycleAudio"),
        shortcut("focus_next", "tab", "focus_next", "ohos.shortcut.focusNext"),
    ]
}

/// Find one shortcut definition by stable id.
pub fn ohos_shortcut(id: &str) -> Option<BridgeShortcutDefinition> {
    ohos_shortcuts().into_iter().find(|item| item.id == id)
}

fn execute_shortcut(controller: &mut PlaybackController, id: &str) -> Vec<ControllerEvent> {
    match id {
        "play_pause" => controller.toggle_pause(),
        // Matches Prism `ActionSeekBackward`/`ActionSeekForward` labels (5s).
        "seek_backward" => controller.seek_relative(-5.0),
        "seek_forward" => controller.seek_relative(5.0),
        "volume_up" => {
            let max = controller.capabilities().volume_max;
            let next = (controller.snapshot().volume + 10.0).clamp(0.0, max);
            controller.set_volume(next)
        }
        "volume_down" => {
            let next = (controller.snapshot().volume - 10.0)
                .clamp(0.0, controller.capabilities().volume_max);
            controller.set_volume(next)
        }
        "mute" => {
            let muted = !controller.snapshot().muted;
            controller.set_muted(muted)
        }
        "speed_down" => {
            let next = (controller.snapshot().speed - 0.25).max(0.25);
            controller.set_speed(next)
        }
        "speed_up" => {
            let next = (controller.snapshot().speed + 0.25).min(4.0);
            controller.set_speed(next)
        }
        "speed_reset" => controller.set_speed(1.0),
        "next_track" => controller.next_track(),
        "previous_track" => controller.previous_track(),
        "cycle_subtitle" => controller.cycle_subtitle_track(),
        "toggle_subtitles" => controller.toggle_subtitle_visibility(),
        "cycle_audio" => controller.cycle_audio_track(),
        // Window/navigation shortcuts are handled by the ArkTS shell.
        _ => Vec::new(),
    }
}

fn parse_preferred_languages(raw: &str) -> Vec<String> {
    raw.split(',')
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .collect()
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
        /// Stable Prism catalog/local i18n key for the OSD message when known
        /// (additive; omitted from JSON when absent so legacy events stay
        /// byte-compatible).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        message_key: Option<String>,
        /// Template arguments for [`Self::Osd::message_key`] in order.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        message_args: Vec<String>,
    },
    Notice {
        text: String,
    },
    SleepQuit,
    SleepSuspend,
    SleepLock,
    /// Sidecar subtitle discovery returned these candidates.
    SubtitlesDiscovered {
        candidates: Vec<ExternalSubtitleCandidate>,
    },
    /// The active external subtitle cue changed (or was cleared).
    SubtitleCueChanged {
        text: Option<String>,
        start_secs: Option<f64>,
        end_secs: Option<f64>,
    },
}

/// Tracks active subtitle cue transitions for event emission in the bridge.
#[derive(Debug, Default)]
pub struct SubtitleCueTracker {
    last: Option<(String, f64, f64)>,
}

impl SubtitleCueTracker {
    /// Reset the tracker (for example after media load/shutdown).
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// Observe the current active cue and return a `SubtitleCueChanged` event
    /// only when the displayed cue or timing changed.
    pub fn observe(&mut self, cue: Option<(&str, f64, f64)>) -> Option<BridgeEvent> {
        let next = cue.map(|(text, start, end)| (text.to_string(), start, end));
        if next == self.last {
            return None;
        }
        self.last = next.clone();
        Some(match next {
            Some((text, start, end)) => BridgeEvent::SubtitleCueChanged {
                text: Some(text),
                start_secs: Some(start),
                end_secs: Some(end),
            },
            None => BridgeEvent::SubtitleCueChanged {
                text: None,
                start_secs: None,
                end_secs: None,
            },
        })
    }
}

/// Pure bridge event assembly used by the NAPI layer on every dispatch,
/// poll/event translation and discovery command.
#[derive(Debug, Default)]
pub struct BridgeEventAssembler {
    cue_tracker: SubtitleCueTracker,
}

impl BridgeEventAssembler {
    /// Reset transient cue state.
    pub fn reset(&mut self) {
        self.cue_tracker.reset();
    }

    /// Append mapped controller events in order.
    pub fn push_controller_events(
        &mut self,
        events: &mut Vec<BridgeEvent>,
        controller_events: impl IntoIterator<Item = ControllerEvent>,
    ) {
        events.extend(controller_events.into_iter().map(BridgeEvent::from));
    }

    /// Append the `SubtitlesDiscovered` event with the cached candidates.
    pub fn push_discovery(
        &mut self,
        events: &mut Vec<BridgeEvent>,
        candidates: Vec<ExternalSubtitleCandidate>,
    ) {
        events.push(BridgeEvent::SubtitlesDiscovered { candidates });
    }

    /// Observe the active cue and append a `SubtitleCueChanged` event only when
    /// the cue text/timing transitioned (including clearing a previous cue).
    pub fn observe_cue(&mut self, events: &mut Vec<BridgeEvent>, cue: Option<(&str, f64, f64)>) {
        if let Some(event) = self.cue_tracker.observe(cue) {
            events.push(event);
        }
    }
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
                let (message_key, message_args) = osd_localization(&message);
                Self::Osd {
                    kind,
                    text,
                    message_key,
                    message_args,
                }
            }
            ControllerEvent::Notice(text) => Self::Notice { text },
            ControllerEvent::SleepTimerTriggeredQuit => Self::SleepQuit,
            ControllerEvent::SleepTimerTriggeredSuspend => Self::SleepSuspend,
            ControllerEvent::SleepTimerTriggeredLockScreen => Self::SleepLock,
        }
    }
}

/// Stable Prism catalog `Osd*` key ids and ordered template arguments for OSD
/// messages that can surface in the ArkTS content/queue flows. Existing
/// messages without an entry keep the legacy text-only event (no additive
/// fields serialized).
fn osd_localization(message: &OsdMessage) -> (Option<String>, Vec<String>) {
    let key = |key: &str| (Some(key.to_string()), Vec::new());
    let key_args = |key: &str, args: Vec<String>| (Some(key.to_string()), args);
    match message {
        OsdMessage::Error(detail) => key_args("OsdError", vec![detail.clone()]),
        OsdMessage::QueueSorted(sort_by) => {
            let label = match sort_by {
                QueueSortBy::TitleAsc => "A–Z",
                QueueSortBy::TitleDesc => "Z–A",
                QueueSortBy::DurationAsc => "duration ascending",
                QueueSortBy::DurationDesc => "duration descending",
            };
            key_args("OsdQueueSorted", vec![label.to_string()])
        }
        OsdMessage::QueueReversed => key("OsdQueueReversed"),
        OsdMessage::NoQueueDuplicates => key("OsdNoQueueDuplicates"),
        OsdMessage::QueueDuplicatesRemoved(count) => {
            if *count == 1 {
                key("OsdQueueDuplicatesRemovedOne")
            } else {
                key_args("OsdQueueDuplicatesRemovedMany", vec![count.to_string()])
            }
        }
        OsdMessage::FavoriteAdded => key("OsdFavoriteAdded"),
        OsdMessage::FavoriteRemoved => key("OsdFavoriteRemoved"),
        OsdMessage::FavoriteUpdateFailed(error) => {
            key_args("OsdFavoriteUpdateFailed", vec![error.clone()])
        }
        OsdMessage::LibraryFolderAdded => key("OsdLibraryFolderAdded"),
        OsdMessage::LibraryFolderRemoved => key("OsdLibraryFolderRemoved"),
        OsdMessage::LibraryFolderAddFailed(error) => {
            key_args("OsdLibraryFolderAddFailed", vec![error.clone()])
        }
        OsdMessage::LibraryFolderRemoveFailed(error) => {
            key_args("OsdLibraryFolderRemoveFailed", vec![error.clone()])
        }
        OsdMessage::LibraryScanComplete(count) => {
            key_args("OsdLibraryScanComplete", vec![count.to_string()])
        }
        OsdMessage::LibraryScanFailed(error) => {
            key_args("OsdLibraryScanFailed", vec![error.clone()])
        }
        OsdMessage::NotAFolder(path) => key_args("OsdNotAFolder", vec![path.clone()]),
        OsdMessage::NotAMediaFile(path) => key_args("OsdNotAMediaFile", vec![path.clone()]),
        OsdMessage::InvalidPlaylistName => key("OsdInvalidPlaylistName"),
        OsdMessage::PlaylistAlreadyExists(name) => {
            key_args("OsdPlaylistAlreadyExists", vec![name.clone()])
        }
        OsdMessage::PlaylistCreateFailed(error) => {
            key_args("OsdPlaylistCreateFailed", vec![error.clone()])
        }
        OsdMessage::PlaylistCreated(name) => key_args("OsdPlaylistCreated", vec![name.clone()]),
        OsdMessage::PlaylistSaveFailed(error) => {
            key_args("OsdPlaylistSaveFailed", vec![error.clone()])
        }
        OsdMessage::PlaylistSaved(name) => key_args("OsdPlaylistSaved", vec![name.clone()]),
        OsdMessage::NothingPlaying => key("OsdNothingPlaying"),
        OsdMessage::PlaylistItemAdded => key("OsdPlaylistItemAdded"),
        OsdMessage::PlaylistUpdateFailed(error) => {
            key_args("OsdPlaylistUpdateFailed", vec![error.clone()])
        }
        OsdMessage::PlaylistEmpty => key("OsdPlaylistEmpty"),
        OsdMessage::SmartPlaylistEmpty => key("OsdSmartPlaylistEmpty"),
        OsdMessage::SmartPlaylistNameEmpty => key("OsdSmartPlaylistNameEmpty"),
        OsdMessage::SmartPlaylistAlreadyExists(name) => {
            key_args("OsdSmartPlaylistAlreadyExists", vec![name.clone()])
        }
        OsdMessage::SmartPlaylistInvalidLimit => key("OsdSmartPlaylistInvalidLimit"),
        OsdMessage::SmartPlaylistInvalidDurationRange => {
            key("OsdSmartPlaylistInvalidDurationRange")
        }
        OsdMessage::SmartPlaylistInvalidAddedWithin => key("OsdSmartPlaylistInvalidAddedWithin"),
        OsdMessage::SmartPlaylistCreated(name) => {
            key_args("OsdSmartPlaylistCreated", vec![name.clone()])
        }
        OsdMessage::SmartPlaylistUpdated(name) => {
            key_args("OsdSmartPlaylistUpdated", vec![name.clone()])
        }
        OsdMessage::SmartPlaylistCreateFailed(error) => {
            key_args("OsdSmartPlaylistCreateFailed", vec![error.clone()])
        }
        OsdMessage::SmartPlaylistUpdateFailed(error) => {
            key_args("OsdSmartPlaylistUpdateFailed", vec![error.clone()])
        }
        OsdMessage::SmartPlaylistDeleted => key("OsdSmartPlaylistDeleted"),
        OsdMessage::SmartPlaylistNotFound => key("OsdSmartPlaylistNotFound"),
        OsdMessage::SmartPlaylistDeleteFailed(error) => {
            key_args("OsdSmartPlaylistDeleteFailed", vec![error.clone()])
        }
        OsdMessage::PlaylistItemNotFound => key("OsdPlaylistItemNotFound"),
        OsdMessage::PlaylistLoaded => key("OsdPlaylistLoaded"),
        OsdMessage::PlaylistRenamed(name) => key_args("OsdPlaylistRenamed", vec![name.clone()]),
        OsdMessage::PlaylistNameUnavailable => key("OsdPlaylistNameUnavailable"),
        OsdMessage::PlaylistRenameFailed(error) => {
            key_args("OsdPlaylistRenameFailed", vec![error.clone()])
        }
        OsdMessage::PlaylistDeleted => key("OsdPlaylistDeleted"),
        OsdMessage::PlaylistNotFound => key("OsdPlaylistNotFound"),
        OsdMessage::PlaylistDeleteFailed(error) => {
            key_args("OsdPlaylistDeleteFailed", vec![error.clone()])
        }
        OsdMessage::PlaylistItemRemoved => key("OsdPlaylistItemRemoved"),
        OsdMessage::PlaylistReadFailed { path, error } => {
            key_args("OsdPlaylistReadFailed", vec![path.clone(), error.clone()])
        }
        OsdMessage::PlaylistNoEntries(path) => key_args("OsdPlaylistNoEntries", vec![path.clone()]),
        OsdMessage::PlaylistImported(count) => {
            if *count == 1 {
                key("OsdPlaylistImportedOne")
            } else {
                key_args("OsdPlaylistImportedMany", vec![count.to_string()])
            }
        }
        _ => (None, Vec::new()),
    }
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
    /// Favorite membership for the active media source (additive).
    #[serde(default)]
    pub is_favorite: bool,
    pub chapters: Vec<ChapterInfo>,
    pub current_chapter: Option<usize>,
    pub hwdec_requested: HwDecMode,
    pub hwdec_in_use: Option<String>,
    pub viewport: ViewportSize,
    pub playlist: BridgePlaylist,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub surface_id: Option<String>,
    #[serde(default)]
    pub surface_bound: bool,
    /// Persisted shared `lumina-core` appearance configuration (language,
    /// theme mode, accent palette, HUD behavior).
    #[serde(default)]
    pub appearance: AppearanceConfig,
    /// Active subtitle delay in seconds.
    #[serde(default)]
    pub subtitle_delay: f64,
    /// External subtitle codepage override (`auto` or encoding label).
    #[serde(default)]
    pub subtitle_codepage: String,
    /// Shared `SubtitleConfig::auto_load` preference used by the shell to gate
    /// automatic first-sidecar loading after local media opens.
    #[serde(default = "default_subtitle_auto_load")]
    pub subtitle_auto_load: bool,
    /// Basic subtitle style normalized for the ArkTS overlay renderer.
    #[serde(default)]
    pub subtitle_style: SubtitleStyle,
    /// External subtitle cue active at the current position (if any).
    #[serde(default)]
    pub active_subtitle_cue: Option<SubtitleCue>,
    /// Discovered sidecar subtitle candidates for the current local media.
    #[serde(default)]
    pub subtitle_candidates: Vec<ExternalSubtitleCandidate>,
    /// Discoverable keyboard/pointer/remote shortcut help.
    #[serde(default)]
    pub shortcuts: Vec<BridgeShortcutDefinition>,
    /// Canonical 35-flag parity declaration (additive; same shape as capabilities).
    #[serde(rename = "parityCapabilities", default)]
    pub parity_capabilities: ParityCapabilitiesProjection,
    /// Legacy six P2 platform aliases derived from the canonical flags.
    #[serde(rename = "p2Capabilities", default)]
    pub p2_capabilities: P2PlatformCapabilitiesProjection,
    /// Shared platform external-tool capabilities (OHOS mobile sandbox).
    #[serde(rename = "platformCapabilities", default)]
    pub platform_capabilities: PlatformCapabilitiesProjection,
    /// Fixed owner-approved mobile exemptions (always unsupported).
    #[serde(default, deserialize_with = "deserialize_exemptions")]
    pub exemptions: BridgeExemptions,
    /// Additive P2 library/history/playlists/favorites/search content projected
    /// at the top level of the snapshot JSON (snake_case fields).
    #[serde(flatten, default)]
    pub content: BridgeContentSnapshot,
}

fn default_subtitle_auto_load() -> bool {
    true
}

impl BridgeSnapshot {
    /// Project core controller state into the bridge DTO.
    pub fn project(snapshot: &PlayerSnapshot, playlist: &Playlist, viewport: ViewportSize) -> Self {
        Self::project_with_surface(snapshot, playlist, viewport, None)
    }

    /// Project core controller state plus the ArkTS-reported surface id.
    pub fn project_with_surface(
        snapshot: &PlayerSnapshot,
        playlist: &Playlist,
        viewport: ViewportSize,
        surface_id: Option<&str>,
    ) -> Self {
        let default_config = SubtitleConfig::default();
        Self::project_full(
            snapshot,
            playlist,
            viewport,
            surface_id,
            &AppearanceConfig::default(),
            SubtitleStyle::from_config(&default_config),
            &default_config.codepage,
            default_config.auto_load,
            None,
            Vec::new(),
        )
    }

    /// Full bridge projection including persisted appearance, subtitle style,
    /// active external cue and sidecar discovery candidates.
    #[allow(clippy::too_many_arguments)]
    pub fn project_full(
        snapshot: &PlayerSnapshot,
        playlist: &Playlist,
        viewport: ViewportSize,
        surface_id: Option<&str>,
        appearance: &AppearanceConfig,
        subtitle_style: SubtitleStyle,
        subtitle_codepage: &str,
        subtitle_auto_load: bool,
        active_subtitle_cue: Option<SubtitleCue>,
        subtitle_candidates: Vec<ExternalSubtitleCandidate>,
    ) -> Self {
        let surface_id = surface_id
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string);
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
        let capability =
            BridgeCapabilityMetadata::from_capabilities(&AvPlayerCapabilities::ohos_v1());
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
            is_favorite: snapshot.is_favorite,
            chapters: snapshot.chapters.clone(),
            current_chapter: snapshot.current_chapter,
            hwdec_requested: snapshot.hwdec_requested,
            hwdec_in_use,
            viewport,
            playlist: BridgePlaylist {
                items,
                cursor: playlist.current_index(),
                repeat: playlist.repeat_mode(),
            },
            last_error: snapshot.last_error.clone(),
            surface_bound: surface_id.is_some(),
            surface_id,
            appearance: appearance.clone(),
            subtitle_delay: snapshot.subtitle_delay,
            subtitle_codepage: subtitle_codepage.to_string(),
            subtitle_auto_load,
            subtitle_style,
            active_subtitle_cue,
            subtitle_candidates,
            shortcuts: ohos_shortcuts(),
            parity_capabilities: capability.parity_capabilities,
            p2_capabilities: capability.p2_capabilities,
            platform_capabilities: capability.platform_capabilities,
            exemptions: capability.exemptions,
            content: BridgeContentSnapshot::default(),
        }
    }

    /// Attach the projected P2 library/history/playlists/favorites/search
    /// content snapshot (used by the NAPI bridge snapshot entry point).
    pub fn with_content(mut self, content: BridgeContentSnapshot) -> Self {
        self.content = content;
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

/// JSON response shape for `dispatch`, `pollEvents` and `onAvPlayerEvent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeEventsResponse {
    pub events: Vec<BridgeEvent>,
}

impl BridgeEventsResponse {
    pub fn new(events: Vec<BridgeEvent>) -> Self {
        Self { events }
    }
}

/// Canonical 35-flag parity capability projection mirroring the shared
/// `lumina_core::ParityFeature` identifiers.
///
/// Serializes as `{"features": [...]}` (snake_case identifiers). Unknown
/// future strings are preserved verbatim in `features`; missing objects default
/// to an empty list (all flags off).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ParityCapabilitiesProjection {
    pub features: Vec<String>,
}

fn parse_parity_feature(raw: &str) -> Option<ParityFeature> {
    ParityFeature::ALL
        .into_iter()
        .find(|feature| feature.as_str() == raw)
}

impl ParityCapabilitiesProjection {
    /// Build from a shared [`ParityCapabilities`] declaration.
    pub fn from_parity(parity: &ParityCapabilities) -> Self {
        Self {
            features: parity
                .features
                .iter()
                .map(|feature| feature.as_str().to_string())
                .collect(),
        }
    }

    /// Parse arbitrary strings, normalizing known features and preserving
    /// unknown/future identifiers in deterministic order.
    ///
    /// Delegates the canonical 35-flag mirror and unknown-string preservation
    /// to the merged `lumina-mobile-core` contract.
    pub fn from_feature_strings<I, S>(features: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let parsed = UiParityCapabilities::from_feature_strings(features);
        let mut result: Vec<String> = parsed
            .features
            .iter()
            .map(|feature| feature.as_str().to_string())
            .collect();
        result.extend(parsed.unknown_features);
        Self { features: result }
    }

    /// Known shared parity flags.
    pub fn known_features(&self) -> ParityCapabilities {
        ParityCapabilities::from_features(
            self.features
                .iter()
                .filter_map(|value| parse_parity_feature(value)),
        )
    }

    /// Preserved unknown/future feature identifiers.
    pub fn unknown_features(&self) -> Vec<String> {
        UiParityCapabilities::from_feature_strings(self.features.clone()).unknown_features
    }

    /// True when the known shared feature is declared.
    pub fn supports(&self, feature: ParityFeature) -> bool {
        self.features.iter().any(|value| value == feature.as_str())
    }

    /// True when the canonical or unknown identifier is declared.
    pub fn declares(&self, feature: &str) -> bool {
        self.features.iter().any(|value| value == feature)
    }
}

/// Legacy six P2 platform capability aliases corresponding 1:1 to
/// `lumina-mobile-core::UiP2PlatformCapabilities`, derived from the canonical
/// shared 35 `lumina_core::ParityFeature` flags. OHOS/NAPI emits camelCase
/// nested keys per the W0 mobile FFI contract.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct P2PlatformCapabilitiesProjection {
    pub media_library: bool,
    pub history_playlists_favorites_search: bool,
    pub themes_locale: bool,
    pub background_audio_mini_player: bool,
    pub media_session: bool,
    pub keyboard_pointer_shortcuts: bool,
}

impl P2PlatformCapabilitiesProjection {
    /// Derive legacy booleans from the canonical parity declaration using the
    /// shared mobile-core conjunction mapping.
    pub fn from_parity(parity: &ParityCapabilitiesProjection) -> Self {
        let legacy = UiParityCapabilities::from_feature_strings(parity.features.clone())
            .legacy_p2_platform();
        Self {
            media_library: legacy.media_library,
            history_playlists_favorites_search: legacy.history_playlists_favorites_search,
            themes_locale: legacy.themes_locale,
            background_audio_mini_player: legacy.background_audio_mini_player,
            media_session: legacy.media_session,
            keyboard_pointer_shortcuts: legacy.keyboard_pointer_shortcuts,
        }
    }

    /// Map legacy booleans back to canonical parity feature strings (fallback
    /// when a payload omits `parityCapabilities`).
    pub fn to_parity_features(&self) -> Vec<String> {
        let legacy = UiP2PlatformCapabilities {
            media_library: self.media_library,
            history_playlists_favorites_search: self.history_playlists_favorites_search,
            themes_locale: self.themes_locale,
            background_audio_mini_player: self.background_audio_mini_player,
            media_session: self.media_session,
            keyboard_pointer_shortcuts: self.keyboard_pointer_shortcuts,
        };
        UiParityCapabilities::from_legacy_p2_platform(legacy)
            .features
            .iter()
            .map(|feature| feature.as_str().to_string())
            .collect()
    }
}

/// Additive shared `lumina-core::PlatformCapabilities` projection for the
/// OHOS mobile sandbox (external helper CLIs unavailable).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PlatformCapabilitiesProjection {
    pub external_ffmpeg: bool,
    pub external_ytdlp: bool,
}

impl PlatformCapabilitiesProjection {
    /// OHOS mobile sandbox profile: external ffmpeg/yt-dlp helpers are absent.
    pub fn ohos_mobile() -> Self {
        let capabilities = PlatformCapabilities::mobile_disabled();
        Self {
            external_ffmpeg: capabilities.external_ffmpeg,
            external_ytdlp: capabilities.external_ytdlp,
        }
    }
}

/// Fixed owner-approved mobile exemption status entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExemptionStatus {
    pub supported: bool,
    pub reason: String,
    pub reason_key: String,
}

impl ExemptionStatus {
    fn owner_approved(reason: &str, reason_key: &str) -> Self {
        Self {
            supported: false,
            reason: reason.to_string(),
            reason_key: reason_key.to_string(),
        }
    }
}

/// Fixed owner-approved mobile exemptions (always unsupported) emitted with
/// camelCase keys for the OHOS/NAPI bridge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeExemptions {
    pub glsl_shaders_mpv_filters: ExemptionStatus,
    pub ytdlp_stream_resolution: ExemptionStatus,
    pub ffmpeg_cli_dependent_features: ExemptionStatus,
}

impl Default for BridgeExemptions {
    fn default() -> Self {
        Self::owner_approved()
    }
}

fn deserialize_exemptions<'de, D>(deserializer: D) -> Result<BridgeExemptions, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let _ = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(BridgeExemptions::owner_approved())
}

impl BridgeExemptions {
    /// Fixed owner-approved deny flags derived from the merged mobile-core
    /// deny-flag contract (never declarable supported).
    pub fn owner_approved() -> Self {
        let status = |feature: UiExemptFeature| {
            debug_assert!(!feature.is_supported());
            ExemptionStatus::owner_approved(feature.reason(), feature.reason_key())
        };
        Self {
            glsl_shaders_mpv_filters: status(UiExemptFeature::GlslShadersMpvFilters),
            ytdlp_stream_resolution: status(UiExemptFeature::YtdlpStreamResolution),
            ffmpeg_cli_dependent_features: status(UiExemptFeature::FfmpegCliDependentFeatures),
        }
    }
}

/// Additive shared capability metadata attached to bridge `init`, `health` and
/// `capabilities` responses (camelCase top-level keys per T4 alignment).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeCapabilityMetadata {
    /// Shared `lumina-core` `PlaybackCapabilities` JSON (snake_case fields:
    /// `features`, `hwdec`, `volume_min`, `volume_max`, `speed_range`,
    /// `revision`).
    #[serde(rename = "playbackCapabilities")]
    pub playback_capabilities: PlaybackCapabilities,
    /// UI capability snapshot projection consumable by
    /// `UiCapabilitySnapshot::from_parts`.
    #[serde(rename = "uiCapabilities")]
    pub ui_capabilities: UiCapabilityProjection,
    /// Canonical shared 35 `ParityFeature` declaration (unknown future strings
    /// are preserved in `features`).
    #[serde(rename = "parityCapabilities", default)]
    pub parity_capabilities: ParityCapabilitiesProjection,
    /// Legacy six P2 platform aliases derived from `parityCapabilities`.
    #[serde(rename = "p2Capabilities", default)]
    pub p2_capabilities: P2PlatformCapabilitiesProjection,
    /// Shared host tooling capabilities (OHOS mobile sandbox profile).
    #[serde(rename = "platformCapabilities", default)]
    pub platform_capabilities: PlatformCapabilitiesProjection,
    /// Fixed owner-approved mobile exemptions (always unsupported).
    #[serde(default, deserialize_with = "deserialize_exemptions")]
    pub exemptions: BridgeExemptions,
}

impl BridgeCapabilityMetadata {
    pub fn from_capabilities(capabilities: &AvPlayerCapabilities) -> Self {
        let parity = ParityCapabilitiesProjection::from_parity(&capabilities.parity_capabilities());
        Self {
            playback_capabilities: capabilities.shared_playback_capabilities(),
            ui_capabilities: capabilities.ui_capability_projection(),
            p2_capabilities: P2PlatformCapabilitiesProjection::from_parity(&parity),
            parity_capabilities: parity,
            platform_capabilities: PlatformCapabilitiesProjection::ohos_mobile(),
            exemptions: BridgeExemptions::owner_approved(),
        }
    }
}

/// Additive `capabilities()` response: all existing platform fields are kept
/// at the top level via `flatten`, with `playbackCapabilities`,
/// `uiCapabilities`, `parityCapabilities`, `p2Capabilities`,
/// `platformCapabilities` and `exemptions` added alongside them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeCapabilitiesResponse {
    #[serde(flatten)]
    pub platform: AvPlayerCapabilities,
    #[serde(rename = "playbackCapabilities")]
    pub playback_capabilities: PlaybackCapabilities,
    #[serde(rename = "uiCapabilities")]
    pub ui_capabilities: UiCapabilityProjection,
    #[serde(rename = "parityCapabilities", default)]
    pub parity_capabilities: ParityCapabilitiesProjection,
    #[serde(rename = "p2Capabilities", default)]
    pub p2_capabilities: P2PlatformCapabilitiesProjection,
    #[serde(rename = "platformCapabilities", default)]
    pub platform_capabilities: PlatformCapabilitiesProjection,
    #[serde(default, deserialize_with = "deserialize_exemptions")]
    pub exemptions: BridgeExemptions,
}

impl BridgeCapabilitiesResponse {
    pub fn from_capabilities(capabilities: AvPlayerCapabilities) -> Self {
        let metadata = BridgeCapabilityMetadata::from_capabilities(&capabilities);
        Self {
            platform: capabilities,
            playback_capabilities: metadata.playback_capabilities,
            ui_capabilities: metadata.ui_capabilities,
            parity_capabilities: metadata.parity_capabilities,
            p2_capabilities: metadata.p2_capabilities,
            platform_capabilities: metadata.platform_capabilities,
            exemptions: metadata.exemptions,
        }
    }
}
