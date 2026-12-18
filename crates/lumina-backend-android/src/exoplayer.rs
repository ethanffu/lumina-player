//! JSON wire contract between the Rust contract backend and the Kotlin
//! Media3/ExoPlayer host.
//!
//! Every command op is tagged by `op` and carries an envelope with `seq` and
//! `generation`. Every host event is tagged by `type` and carries `generation`
//! plus an optional `seq` (required for `command_result`).

use lumina_core::backend::{MAX_SPEED, MIN_SPEED};
use lumina_core::{MediaSource, TrackInfo};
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
    pub supports_screenshot: bool,
    pub supports_ab_loop: bool,
}

impl ExoPlayerCapabilities {
    /// Conservative v1 skeleton capabilities.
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
                CommandKind::ResizeViewport,
            ],
            hwdec_modes: vec!["auto-safe".to_string(), "off".to_string()],
            speed_range: SpeedRange {
                min: MIN_SPEED,
                max: MAX_SPEED,
            },
            volume_max_percent: EXOPLAYER_VOLUME_MAX_PERCENT,
            supports_network: false,
            // FileDescriptor handoff is reserved for the Kotlin Media3 host
            // but remains unverified on device.
            supports_fd: true,
            supports_surface: true,
            supports_track_select: false,
            supports_external_subtitle: false,
            supports_screenshot: false,
            supports_ab_loop: false,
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
