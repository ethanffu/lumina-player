//! JSON wire contract between the Rust contract backend and the Kotlin
//! Media3/ExoPlayer host.
//!
//! Every command op is tagged by `op` and carries an envelope with `seq` and
//! `generation`. Every host event is tagged by `type` and carries `generation`
//! plus an optional `seq` (required for `command_result`).

use lumina_core::backend::{MAX_SPEED, MIN_SPEED};
use lumina_core::{
    BackendFeature, HwDecCapabilities, MediaSource, PlaybackCapabilities, TrackInfo,
};
use serde::{Deserialize, Serialize};

/// Android API level targeted by the skeleton (`compileSdk`/`targetSdk` 35).
pub const ANDROID_API_VERSION: u32 = 35;

/// Volume ceiling enforced by the ExoPlayer adapter (ExoPlayer exposes `0.0..=1.0`).
pub const EXOPLAYER_VOLUME_MAX_PERCENT: u32 = 100;

/// High-level command kinds advertised in [`ExoPlayerCapabilities`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandKind {
    Load,
    Play,
    Pause,
    TogglePause,
    Stop,
    SeekAbsolute,
    SeekRelative,
    SetVolume,
    SetMute,
    SetSpeed,
    SetAudioTrack,
    SetSubtitleTrack,
    ResizeViewport,
}

/// Supported playback speed interval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpeedRange {
    pub min: f64,
    pub max: f64,
}

/// Capabilities negotiated by the Kotlin app shell after `init`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExoPlayerCapabilities {
    pub api_version: u32,
    pub supported_commands: Vec<CommandKind>,
    pub hwdec_modes: Vec<String>,
    pub speed_range: SpeedRange,
    pub volume_max_percent: u32,
    pub supports_network: bool,
    pub supports_fd: bool,
    pub supports_surface: bool,
    pub supports_track_select: bool,
    pub supports_external_subtitle: bool,
    pub supports_subtitle_style: bool,
    pub supports_screenshot: bool,
    pub supports_ab_loop: bool,
}

impl ExoPlayerCapabilities {
    /// Android P1 Media3/ExoPlayer capabilities.
    ///
    /// P1 adds direct HTTP(S) network playback (`INTERNET` permission) and
    /// embedded audio/subtitle track selection/reporting. P2 adds external
    /// sidecar subtitle attachment (`SubtitleConfiguration`) and basic subtitle
    /// styling (`SubtitleView`), so both features are declared here.
    /// Screenshots, A-B loops and raw file-descriptor handoff stay unsupported
    /// and are declared absent so core capability negotiation can gate them.
    pub fn android_v1() -> Self {
        Self {
            api_version: ANDROID_API_VERSION,
            supported_commands: vec![
                CommandKind::Load,
                CommandKind::Play,
                CommandKind::Pause,
                CommandKind::TogglePause,
                CommandKind::Stop,
                CommandKind::SeekAbsolute,
                CommandKind::SeekRelative,
                CommandKind::SetVolume,
                CommandKind::SetMute,
                CommandKind::SetSpeed,
                CommandKind::SetAudioTrack,
                CommandKind::SetSubtitleTrack,
                CommandKind::ResizeViewport,
            ],
            hwdec_modes: vec!["auto-safe".to_string(), "off".to_string()],
            speed_range: SpeedRange {
                min: MIN_SPEED,
                max: MAX_SPEED,
            },
            volume_max_percent: EXOPLAYER_VOLUME_MAX_PERCENT,
            // Direct http(s) URLs are handled by Media3's default HTTP data
            // source and the app declares the INTERNET permission.
            supports_network: true,
            // Raw file-descriptor handoff is not implemented by the Media3
            // host; content:// SAF URIs and file:// URIs are the supported
            // local source paths.
            supports_fd: false,
            supports_surface: true,
            supports_track_select: true,
            supports_external_subtitle: true,
            supports_subtitle_style: true,
            supports_screenshot: false,
            supports_ab_loop: false,
        }
    }

    /// Project the platform contract onto the shared core capability DTO.
    ///
    /// Only features exercised by the Android host are advertised: direct
    /// network URIs (`http(s)` and SAF `content://` media, which core maps to
    /// [`BackendFeature::NetworkUriSource`]), local paths, embedded audio and
    /// subtitle track selection, external subtitles and basic subtitle styling.
    /// File descriptors, volume boost, screenshots, A-B loops and every
    /// degraded libmpv feature family stay absent.
    pub fn shared_playback_capabilities(&self) -> PlaybackCapabilities {
        let mut features = Vec::new();
        if self.supports_fd {
            features.push(BackendFeature::FileDescriptorSource);
        }
        if self.supports_network {
            features.push(BackendFeature::NetworkUriSource);
        }
        features.push(BackendFeature::LocalPathSource);
        if self.supports_track_select {
            features.push(BackendFeature::AudioTrackSelection);
            features.push(BackendFeature::SubtitleTrackSelection);
        }
        if self.supports_external_subtitle {
            features.push(BackendFeature::ExternalSubtitles);
        }
        if self.supports_subtitle_style {
            features.push(BackendFeature::SubtitleStyle);
        }
        if self.supports_ab_loop {
            features.push(BackendFeature::AbLoop);
        }
        if self.supports_screenshot {
            features.push(BackendFeature::Screenshot);
        }

        let hwdec = HwDecCapabilities {
            modes: self
                .hwdec_modes
                .iter()
                .filter_map(|mode| mode.parse().ok())
                .collect(),
        };
        PlaybackCapabilities {
            features,
            hwdec,
            volume_min: 0.0,
            volume_max: f64::from(self.volume_max_percent),
            speed_range: lumina_core::SpeedRange {
                min: self.speed_range.min,
                max: self.speed_range.max,
            },
            revision: 0,
        }
    }
}

/// Logical viewport tracked by the adapter from `ResizeViewport`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewportSize {
    pub width: u32,
    pub height: u32,
}

impl Default for ViewportSize {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
        }
    }
}

/// Basic subtitle styling mirrored from core `SubtitleConfig` for the Kotlin
/// Media3/ExoPlayer host (`SubtitleView` styling fallback).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleStyleOp {
    /// Font scale multiplier (`0.5..=2.5`).
    pub scale: f32,
    /// Vertical position percentage (`0..=100`, `100` = bottom).
    pub pos: u8,
    /// Primary text color (`#RRGGBB` or `#AARRGGBB`).
    pub color: String,
    /// Outline thickness (`0.0..=6.0`).
    pub border_size: f32,
    /// Outline color (`#RRGGBB` or `#AARRGGBB`).
    pub border_color: String,
    /// Background box opacity (`0.0..=0.85`).
    pub bg_opacity: f32,
    /// Bold text.
    pub bold: bool,
}

/// Command op consumed by the Kotlin Media3/ExoPlayer host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExoPlayerOp {
    pub seq: u64,
    pub generation: u64,
    #[serde(flatten)]
    pub op: ExoPlayerOpKind,
}

/// Payload of an [`ExoPlayerOp`]; internally tagged by `op` in snake_case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum ExoPlayerOpKind {
    Load {
        source: MediaSource,
        start_position_secs: Option<f64>,
    },
    Play,
    Pause,
    Stop,
    Release,
    Seek {
        position_secs: f64,
    },
    SetVolume {
        volume_percent: f64,
    },
    SetMute {
        muted: bool,
    },
    SetSpeed {
        speed: f64,
    },
    /// Select an embedded audio track by the id reported in `Tracks`, or
    /// `None` to return to the default track selection.
    SetAudioTrack {
        track_id: Option<i64>,
    },
    /// Select an embedded text/subtitle track by the id reported in `Tracks`,
    /// or `None` to disable subtitle tracks.
    SetSubtitleTrack {
        track_id: Option<i64>,
    },
    /// Attach a sidecar external subtitle file by absolute filesystem path.
    AddExternalSubtitle {
        path: String,
    },
    /// Apply basic subtitle styling mirrored from core `SubtitleConfig`.
    UpdateSubtitleStyle {
        style: SubtitleStyleOp,
    },
}

/// Logical host state reported by the Kotlin Media3/ExoPlayer host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExoPlayerState {
    Idle,
    Initialized,
    Prepared,
    Playing,
    Paused,
    Stopped,
}

/// Event reported from the Kotlin host back into Rust; tagged by `type` in
/// snake_case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ExoPlayerEventKind {
    Prepared {
        duration_secs: f64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        width: Option<u32>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        height: Option<u32>,
        has_video: bool,
        has_audio: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        title: Option<String>,
    },
    State {
        state: ExoPlayerState,
    },
    Position {
        position_secs: f64,
        duration_secs: f64,
    },
    Buffering {
        buffering: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        percent: Option<u8>,
    },
    Completed,
    Error {
        message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        code: Option<String>,
    },
    Warning {
        message: String,
    },
    Tracks {
        audio: Vec<TrackInfo>,
        subtitle: Vec<TrackInfo>,
    },
    CommandResult {
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

/// Host event envelope: `{generation, seq?, type, ...}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExoPlayerEvent {
    pub generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    #[serde(flatten)]
    pub event: ExoPlayerEventKind,
}

impl ExoPlayerEvent {
    /// Build a host event envelope.
    pub fn new(generation: u64, seq: Option<u64>, event: ExoPlayerEventKind) -> Self {
        Self {
            generation,
            seq,
            event,
        }
    }
}
