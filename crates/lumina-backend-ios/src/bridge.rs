//! Pure-Rust JSON projection helpers shared with the C ABI bridge crate.
//!
//! Core `PlayerSnapshot` and `ControllerEvent` intentionally do not implement
//! serde traits, so the C ABI bridge projects them through the additive DTOs in
//! this module. Keeping the projections here makes them host-testable without
//! compiling the static library.

use std::path::PathBuf;

use lumina_core::{
    AccentColor, AppThemeMode, AppearanceConfig, ChapterInfo, ControllerEvent, HwDecMode, Language,
    MediaSource, OsdMessage, PlaybackController, PlaybackStatus, PlayerSnapshot, Playlist,
    RepeatMode, TrackInfo,
};
use serde::{Deserialize, Serialize};

use crate::avplayer::{IosEvent, ViewportSize};
use crate::backend::IosBackend;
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
}

/// Outcome of one dispatched bridge action: additive events plus an optional
/// subtitle discovery result.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct BridgeActionOutcome {
    pub events: Vec<BridgeEvent>,
    pub subtitle_discovery: Option<SubtitleDiscoveryResultDto>,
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
    }
}

fn warning_osd(text: impl Into<String>) -> BridgeEvent {
    BridgeEvent::Osd {
        kind: "warning".to_string(),
        text: text.into(),
    }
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
                };
            }
            let result =
                backend.discover_subtitles(&media_uri, &extra_search_paths, &preferred_languages);
            let count = result.candidates.len();
            BridgeActionOutcome {
                events: vec![BridgeEvent::SubtitleDiscovery { count }],
                subtitle_discovery: Some(result),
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
                    }
                }
                Err(err) => BridgeActionOutcome {
                    events: vec![warning_osd(format!(
                        "ios: failed to save subtitle style: {err}"
                    ))],
                    subtitle_discovery: None,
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
                }
            }
            Err(err) => BridgeActionOutcome {
                events: vec![warning_osd(format!(
                    "ios: failed to update appearance: {err}"
                ))],
                subtitle_discovery: None,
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
            }
        }
        other => BridgeActionOutcome {
            events: execute_action(controller, other)
                .into_iter()
                .map(BridgeEvent::from)
                .collect(),
            subtitle_discovery: None,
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
        };
    }
    match backend.load_external_subtitle(&path) {
        Err(err) => BridgeActionOutcome {
            events: vec![warning_osd(format!("ios: {err}"))],
            subtitle_discovery: None,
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
        }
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
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BridgeEventsResponse {
    pub events: Vec<BridgeEvent>,
    /// Additive discovery result for `discover_external_subtitles`; omitted for
    /// every other event response so legacy JSON shapes stay unchanged.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtitle_discovery: Option<SubtitleDiscoveryResultDto>,
}

impl BridgeEventsResponse {
    pub fn new(events: Vec<BridgeEvent>) -> Self {
        Self {
            events,
            subtitle_discovery: None,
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
        }
    }
}
