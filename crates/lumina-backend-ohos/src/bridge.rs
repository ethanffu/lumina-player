//! Pure-Rust JSON projection helpers shared with the NAPI bridge crate.
//!
//! Core `PlayerSnapshot` and `ControllerEvent` intentionally do not implement
//! serde traits, so the NAPI bridge projects them through the additive DTOs in
//! this module. Keeping the projections here makes them host-testable without
//! compiling the NAPI cdylib.

use lumina_core::{
    ChapterInfo, ControllerEvent, HwDecMode, MediaSource, OsdMessage, PlaybackCapabilities,
    PlaybackController, PlaybackStatus, PlayerSnapshot, Playlist, RepeatMode, TrackInfo,
};
use serde::{Deserialize, Serialize};

use crate::avplayer::{
    AvPlayerCapabilities, AvPlayerEvent, UiCapabilityProjection, ViewportSize,
    validate_media_source, validate_url,
};
use crate::backend::AvPlayerBackend;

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
    pub viewport: ViewportSize,
    pub playlist: BridgePlaylist,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub surface_id: Option<String>,
    #[serde(default)]
    pub surface_bound: bool,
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
            viewport,
            playlist: BridgePlaylist {
                items,
                cursor: playlist.current_index(),
                repeat: playlist.repeat_mode(),
            },
            last_error: snapshot.last_error.clone(),
            surface_bound: surface_id.is_some(),
            surface_id,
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
}

impl BridgeCapabilityMetadata {
    pub fn from_capabilities(capabilities: &AvPlayerCapabilities) -> Self {
        Self {
            playback_capabilities: capabilities.shared_playback_capabilities(),
            ui_capabilities: capabilities.ui_capability_projection(),
        }
    }
}

/// Additive `capabilities()` response: all existing platform fields are kept
/// at the top level via `flatten`, with `playbackCapabilities` and
/// `uiCapabilities` added alongside them.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeCapabilitiesResponse {
    #[serde(flatten)]
    pub platform: AvPlayerCapabilities,
    #[serde(rename = "playbackCapabilities")]
    pub playback_capabilities: PlaybackCapabilities,
    #[serde(rename = "uiCapabilities")]
    pub ui_capabilities: UiCapabilityProjection,
}

impl BridgeCapabilitiesResponse {
    pub fn from_capabilities(capabilities: AvPlayerCapabilities) -> Self {
        let metadata = BridgeCapabilityMetadata::from_capabilities(&capabilities);
        Self {
            platform: capabilities,
            playback_capabilities: metadata.playback_capabilities,
            ui_capabilities: metadata.ui_capabilities,
        }
    }
}
