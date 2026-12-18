//! JSON wire contract between the Rust AVPlayer adapter and the ArkTS host.
//!
//! Every command op is tagged by `op` and carries an envelope with `seq` and
//! `generation`. Every host event is tagged by `type` and carries `generation`
//! plus an optional `seq` (required for `command_result`).

use lumina_core::backend::{MAX_SPEED, MIN_SPEED};
use lumina_core::{
    BackendFeature, HwDecCapabilities, MediaSource, PlaybackCapabilities, TrackInfo,
};
use serde::{Deserialize, Serialize};

/// HarmonyOS API level targeted by the AVPlayer skeleton.
pub const OHOS_API_VERSION: u32 = 18;

/// Volume ceiling enforced by the AVPlayer adapter (AVPlayer exposes `0.0..=1.0`).
pub const AVPLAYER_VOLUME_MAX_PERCENT: u32 = 100;

/// High-level command kinds advertised in [`AvPlayerCapabilities`].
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

/// Capabilities negotiated by the ArkTS shell after `init`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AvPlayerCapabilities {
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

impl AvPlayerCapabilities {
    /// Conservative v1 skeleton capabilities.
    pub fn ohos_v1() -> Self {
        Self {
            api_version: OHOS_API_VERSION,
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
            volume_max_percent: AVPLAYER_VOLUME_MAX_PERCENT,
            supports_network: false,
            // fdSrc mapping is implemented by ArkTS but remains unverified on device.
            supports_fd: true,
            supports_surface: true,
            supports_track_select: false,
            supports_external_subtitle: false,
            supports_screenshot: false,
            supports_ab_loop: false,
        }
    }

    /// Project the platform contract onto the shared core capability DTO.
    ///
    /// Only features exercised by the OHOS v1 host are advertised; `file://`
    /// URIs and absolute sandbox `local_path` sources both map to local-path
    /// playback, while network URIs (and every other platform flag set to
    /// `false`) stay absent. `volume_max_percent` caps volume without
    /// advertising [`BackendFeature::VolumeBoost`].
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

/// Command op consumed by the ArkTS AVPlayer host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AvPlayerOp {
    pub seq: u64,
    pub generation: u64,
    #[serde(flatten)]
    pub op: AvPlayerOpKind,
}

/// Payload of an [`AvPlayerOp`]; internally tagged by `op` in snake_case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum AvPlayerOpKind {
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

/// AVPlayer state reported by ArkTS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AvPlayerState {
    Idle,
    Initialized,
    Prepared,
    Playing,
    Paused,
    Stopped,
}

/// Event reported from ArkTS back into Rust; tagged by `type` in snake_case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AvPlayerEventKind {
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
        state: AvPlayerState,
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
pub struct AvPlayerEvent {
    pub generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    #[serde(flatten)]
    pub event: AvPlayerEventKind,
}

impl AvPlayerEvent {
    /// Build a host event envelope.
    pub fn new(generation: u64, seq: Option<u64>, event: AvPlayerEventKind) -> Self {
        Self {
            generation,
            seq,
            event,
        }
    }
}
