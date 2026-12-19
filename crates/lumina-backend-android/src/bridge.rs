//! Pure-Rust JSON projection helpers shared with the JNI bridge crate.
//!
//! Core `PlayerSnapshot` and `ControllerEvent` intentionally do not implement
//! serde traits, so the JNI bridge projects them through the additive DTOs in
//! this module. Keeping the projections here makes them host-testable without
//! compiling the JNI cdylib.

use lumina_core::backend::{MAX_SPEED, MAX_VOLUME, MIN_SPEED, MIN_VOLUME};
use lumina_core::{
    BackendFeature, ChapterInfo, ControllerEvent, HwDecMode, MediaSource, OsdMessage,
    PlaybackCapabilities, PlaybackController, PlaybackStatus, PlayerSnapshot, Playlist,
    QueueSortBy, RepeatMode, TrackInfo,
};
use serde::{Deserialize, Serialize};

use crate::exoplayer::{ExoPlayerCapabilities, ExoPlayerEvent, ViewportSize};
use crate::parity::AndroidParitySnapshot;

/// Upper bound applied to viewport dimensions accepted by the bridge action.
///
/// The Compose shell reports logical window/surface dimensions; extreme
/// values are clamped so malformed payloads cannot overflow downstream state.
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
    /// Validate and open (or enqueue) a direct URL through core.
    OpenUrl {
        url: String,
        #[serde(default)]
        enqueue: bool,
    },
    /// Jump to a queue entry and start playback.
    PlayIndex {
        index: usize,
    },
    /// Remove a queue entry by index.
    RemovePlaylistItem {
        index: usize,
    },
    /// Move a queue entry to another index.
    MovePlaylistItem {
        from: usize,
        to: usize,
    },
    /// Clear the queue and stop any active media.
    ClearPlaylist,
    /// Set the queue repeat mode (`off`, `repeat_one`, `repeat_all`, `shuffle`).
    SetRepeatMode {
        mode: RepeatMode,
    },
    /// Cycle the queue repeat mode.
    CycleRepeatMode,
    /// Select an embedded audio track by reported track id (`null` = default).
    SetAudioTrack {
        track_id: Option<i64>,
    },
    /// Select an embedded subtitle track by reported track id (`null` = off).
    SetSubtitleTrack {
        track_id: Option<i64>,
    },
    /// Attach a sidecar external subtitle file by absolute local path.
    AddExternalSubtitle {
        path: String,
    },
    /// Report logical viewport size; clamped to [`MAX_VIEWPORT_DIMENSION`].
    ResizeViewport {
        width: u32,
        height: u32,
    },
    /// Restore the queue persisted in the core SQLite database.
    RestoreSavedQueue,
    /// Sort the queue by title or duration and persist it.
    SortQueue {
        sort_by: QueueSortBy,
    },
    /// Reverse the queue order (remapping the cursor) and persist it.
    ReverseQueue,
    /// Remove duplicate queue entries and persist it.
    DeduplicateQueue,
    /// Delete one persisted core SQLite playback-history/resume row.
    DeleteHistory {
        uri: String,
    },
    /// Clear all persisted core SQLite playback-history/resume rows.
    ClearHistory,
}

/// Parse a `dispatch` action JSON payload with stable bridge error prefixes.
pub fn parse_bridge_action(input: &str) -> Result<BridgeAction, String> {
    let value: serde_json::Value = serde_json::from_str(input)
        .map_err(|err| format!("invalid_json: failed to parse action JSON: {err}"))?;
    serde_json::from_value(value).map_err(|err| format!("invalid_action: {err}"))
}

/// Parse an input JSON string as an [`ExoPlayerEvent`].
pub fn parse_exoplayer_event(input: &str) -> Result<ExoPlayerEvent, String> {
    serde_json::from_str(input)
        .map_err(|err| format!("invalid_json: failed to parse ExoPlayer event JSON: {err}"))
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
        BridgeAction::NextTrack => controller.next_track(),
        BridgeAction::PreviousTrack => controller.previous_track(),
        BridgeAction::SetHwdec { mode } => controller.set_hwdec(mode),
        BridgeAction::SetAbLoop { a, b } => controller.set_ab_loop(a, b),
        BridgeAction::OpenUrl { url, enqueue } => controller.open_url(&url, enqueue),
        BridgeAction::PlayIndex { index } => controller.play_index(index),
        BridgeAction::RemovePlaylistItem { index } => controller.remove_playlist_item(index),
        BridgeAction::MovePlaylistItem { from, to } => controller.move_playlist_item(from, to),
        BridgeAction::ClearPlaylist => controller.clear_playlist(),
        BridgeAction::SetRepeatMode { mode } => controller.set_repeat_mode(mode),
        BridgeAction::CycleRepeatMode => controller.cycle_repeat_mode(),
        BridgeAction::SetAudioTrack { track_id } => controller.set_audio_track(track_id),
        BridgeAction::SetSubtitleTrack { track_id } => controller.set_subtitle_track(track_id),
        BridgeAction::AddExternalSubtitle { path } => {
            controller.add_external_subtitle(std::path::PathBuf::from(path))
        }
        BridgeAction::ResizeViewport { width, height } => {
            controller.resize_viewport(
                clamp_viewport_dimension(width),
                clamp_viewport_dimension(height),
            );
            Vec::new()
        }
        BridgeAction::RestoreSavedQueue => controller.restore_saved_queue(),
        BridgeAction::SortQueue { sort_by } => controller.sort_queue(sort_by),
        BridgeAction::ReverseQueue => controller.reverse_queue(),
        BridgeAction::DeduplicateQueue => controller.deduplicate_queue(),
        BridgeAction::DeleteHistory { uri } => controller.delete_history(&uri),
        BridgeAction::ClearHistory => controller.clear_history(),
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
    Osd { kind: String, text: String },
    Notice { text: String },
    SleepQuit,
    SleepSuspend,
    SleepLock,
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
                Self::Osd { kind, text }
            }
            ControllerEvent::Notice(text) => Self::Notice { text },
            ControllerEvent::SleepTimerTriggeredQuit => Self::SleepQuit,
            ControllerEvent::SleepTimerTriggeredSuspend => Self::SleepSuspend,
            ControllerEvent::SleepTimerTriggeredLockScreen => Self::SleepLock,
        }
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
    pub chapters: Vec<ChapterInfo>,
    pub current_chapter: Option<usize>,
    pub hwdec_requested: HwDecMode,
    pub hwdec_in_use: Option<String>,
    pub capabilities: PlaybackCapabilities,
    pub viewport: ViewportSize,
    pub playlist: BridgePlaylist,
    /// Additive W0 parity/exemption projection for the Android shell.
    #[serde(flatten)]
    pub parity: AndroidParitySnapshot,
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
            capabilities: snapshot.capabilities.clone(),
            viewport,
            playlist: BridgePlaylist {
                items,
                cursor: playlist.current_index(),
                repeat: playlist.repeat_mode(),
            },
            parity: AndroidParitySnapshot::from_exoplayer_base(),
        }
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

/// JSON response shape for `dispatch`, `pollEvents` and `onExoPlayerEvent`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeEventsResponse {
    pub events: Vec<BridgeEvent>,
}

impl BridgeEventsResponse {
    pub fn new(events: Vec<BridgeEvent>) -> Self {
        Self { events }
    }
}

/// UI-facing capability projection mirroring `lumina_mobile_core::UiCapabilitySnapshot`.
///
/// Serializes in the snake_case shape consumed by `UiCapabilitySnapshot::from_parts`
/// (known + unknown feature strings, hwdec modes, sanitized volume/speed bounds
/// and revision). Unknown feature strings are preserved forward-compatibly
/// instead of failing; bounds are clamped with the same rules as
/// `UiCapabilitySnapshot::sanitized`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct UiCapabilitiesJson {
    pub features: Vec<String>,
    #[serde(default)]
    pub unknown_features: Vec<String>,
    #[serde(default)]
    pub hwdec_modes: Vec<String>,
    pub volume_min: f64,
    pub volume_max: f64,
    pub speed_min: f64,
    pub speed_max: f64,
    #[serde(default)]
    pub revision: u32,
}

impl UiCapabilitiesJson {
    /// Project shared `PlaybackCapabilities` onto the UI snapshot JSON shape.
    pub fn from_playback_capabilities(capabilities: &PlaybackCapabilities) -> Self {
        Self::from_parts(
            capabilities.features.iter().map(|feature| feature.as_str()),
            capabilities.hwdec.modes.iter().map(|mode| mode.as_str()),
            capabilities.volume_min,
            capabilities.volume_max,
            capabilities.speed_range.min,
            capabilities.speed_range.max,
            capabilities.revision,
        )
    }

    /// Sanitize and canonicalize raw bridge/wire capability parts.
    #[allow(clippy::too_many_arguments)]
    pub fn from_parts<I, S, J, T>(
        feature_strings: I,
        hwdec_mode_strings: J,
        volume_min: f64,
        volume_max: f64,
        speed_min: f64,
        speed_max: f64,
        revision: u32,
    ) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
        J: IntoIterator<Item = T>,
        T: AsRef<str>,
    {
        let raw_features: Vec<String> = feature_strings
            .into_iter()
            .map(|raw| raw.as_ref().trim().to_string())
            .filter(|raw| !raw.is_empty())
            .collect();
        let known_raw: Vec<String> = raw_features
            .iter()
            .map(|raw| raw.to_ascii_lowercase())
            .collect();
        let features: Vec<String> = BackendFeature::ALL
            .into_iter()
            .filter(|feature| known_raw.iter().any(|raw| raw == feature.as_str()))
            .map(|feature| feature.as_str().to_string())
            .collect();
        let mut unknown_features: Vec<String> = raw_features
            .into_iter()
            .filter(|raw| {
                let lowered = raw.to_ascii_lowercase();
                !BackendFeature::ALL
                    .iter()
                    .any(|feature| feature.as_str() == lowered)
            })
            .collect();
        unknown_features.sort();
        unknown_features.dedup();

        let parsed_modes: Vec<HwDecMode> = hwdec_mode_strings
            .into_iter()
            .filter_map(|raw| raw.as_ref().trim().parse::<HwDecMode>().ok())
            .collect();
        let hwdec_modes: Vec<String> = HwDecMode::ALL
            .into_iter()
            .filter(|mode| parsed_modes.contains(mode))
            .map(|mode| mode.as_str().to_string())
            .collect();

        let safe_volume_min = if volume_min.is_finite() {
            volume_min.clamp(MIN_VOLUME, MAX_VOLUME)
        } else {
            MIN_VOLUME
        };
        let safe_volume_max = if volume_max.is_finite() {
            volume_max.clamp(safe_volume_min, MAX_VOLUME)
        } else {
            MAX_VOLUME
        };
        let valid_speed = speed_min.is_finite()
            && speed_max.is_finite()
            && speed_min > 0.0
            && speed_min <= speed_max;
        let (safe_speed_min, safe_speed_max) = if valid_speed {
            let min = speed_min.clamp(MIN_SPEED, MAX_SPEED);
            let max = speed_max.clamp(min, MAX_SPEED);
            (min, max)
        } else {
            (MIN_SPEED, MAX_SPEED)
        };

        Self {
            features,
            unknown_features,
            hwdec_modes,
            volume_min: safe_volume_min,
            volume_max: safe_volume_max,
            speed_min: safe_speed_min,
            speed_max: safe_speed_max,
            revision,
        }
    }
}

/// Additive bridge capabilities payload: preserves every existing
/// `ExoPlayerCapabilities` field and adds the shared `PlaybackCapabilities`
/// projection plus the UI snapshot JSON shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BridgeCapabilitiesResponse {
    #[serde(flatten)]
    pub capabilities: ExoPlayerCapabilities,
    pub playback_capabilities: PlaybackCapabilities,
    pub ui_capabilities: UiCapabilitiesJson,
    #[serde(flatten)]
    pub parity: AndroidParitySnapshot,
}

impl BridgeCapabilitiesResponse {
    /// Build from the Android P2 platform capability object.
    pub fn from_exoplayer(capabilities: ExoPlayerCapabilities) -> Self {
        let playback_capabilities = capabilities.shared_playback_capabilities();
        let ui_capabilities =
            UiCapabilitiesJson::from_playback_capabilities(&playback_capabilities);
        let parity = AndroidParitySnapshot::android_current(&capabilities);
        Self {
            capabilities,
            playback_capabilities,
            ui_capabilities,
            parity,
        }
    }
}
