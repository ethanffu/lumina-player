//! JSON wire contract between the Rust iOS playback adapter and the Swift
//! AVFoundation host.
//!
//! Every command op is tagged by `op` and carries an envelope with `seq` and
//! `generation`. Every host event is tagged by `type` and carries `generation`
//! plus an optional `seq` (required for `command_result`).

use std::path::PathBuf;

use lumina_core::backend::{
    BackendFeature, HwDecCapabilities, MAX_SPEED, MIN_SPEED, PlaybackCapabilities,
};
use lumina_core::{
    ChapterInfo, MediaSource, ScreenshotMode, TrackInfo, VideoAdjustments, VideoTransform,
};
use lumina_mobile_core::UiParityFeature;
use serde::{Deserialize, Serialize};

use crate::parity::{
    IOS_CONTENT_PARITY_FEATURES, IosExemptions, IosP2PlatformCapabilities, IosParityCapabilities,
    IosUiCapabilities, build_capability_wire,
};

/// Version of the JSON contract exposed to the Swift shell.
///
/// This is the bridge/contract API version, not the iOS deployment target
/// (iOS/iPadOS 18.0).
pub const IOS_API_VERSION: u32 = 1;

/// Volume ceiling enforced by the AVFoundation adapter (`AVPlayer.volume` is
/// exposed as `0.0..=1.0`).
pub const IOS_VOLUME_MAX_PERCENT: u32 = 100;

/// Playback commands advertised as supported by the iOS v1 contract.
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
    SetHwDecMode,
    SetAbLoop,
    SeekChapter,
    TakeScreenshot,
    AddExternalSubtitle,
    UpdateSubtitleStyle,
    SetVideoTransform,
    SetVideoAdjustments,
}

/// Supported playback speed interval.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpeedRange {
    pub min: f64,
    pub max: f64,
}

/// Capability matrix negotiated by the Swift shell after `init`.
///
/// Values reflect the currently implemented AVFoundation host behavior:
/// transport, local/direct-URL playback, surface resizing, embedded track
/// selection, A-B loop, external subtitle sidecar discovery/parsing/basic
/// styling overlay, in-app themes/locale, keyboard/pointer shortcuts,
/// AVAudioSession background audio, the persistent compact mini player /
/// Picture-in-Picture host, and `MPNowPlayingInfoCenter`/
/// `MPRemoteCommandCenter` system media-session integration are supported;
/// chapters, screenshots, video transforms/adjustments and stats reporting
/// are not implemented in the host and are advertised as unsupported until
/// those phases land. ASS authored styling (override tags are stripped, not
/// styled), libmpv filters (deinterlace/deband/interpolation/GLSL/tone-map
/// modes), external helper binaries (yt-dlp/ffmpeg) and the v1 audio DSP
/// surface (EQ/delay/normalization/ReplayGain) are not.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IosCapabilities {
    pub api_version: u32,
    pub supported_commands: Vec<CommandKind>,
    pub hwdec_modes: Vec<String>,
    pub speed_range: SpeedRange,
    pub volume_max_percent: u32,
    pub supports_local_playback: bool,
    pub supports_network: bool,
    pub supports_direct_url: bool,
    pub supports_custom_headers: bool,
    pub supports_fd: bool,
    pub supports_surface: bool,
    pub supports_background_audio: bool,
    pub supports_picture_in_picture: bool,
    /// Persistent compact/mini playback surface (P2).
    #[serde(default)]
    pub supports_mini_player: bool,
    /// `MPNowPlayingInfoCenter` + `MPRemoteCommandCenter` integration (P2).
    #[serde(default)]
    pub supports_media_session: bool,
    pub supports_track_select: bool,
    pub supports_external_subtitle: bool,
    pub supports_ass_styling: bool,
    pub supports_dual_subtitles: bool,
    pub supports_subtitle_delay: bool,
    pub supports_subtitle_style: bool,
    pub supports_chapters: bool,
    pub supports_ab_loop: bool,
    pub supports_screenshot: bool,
    pub supports_frame_step: bool,
    pub supports_video_transform: bool,
    pub supports_video_adjustments: bool,
    pub supports_video_crop: bool,
    pub supports_deinterlace: bool,
    pub supports_tone_mapping_modes: bool,
    pub supports_deband: bool,
    pub supports_interpolation: bool,
    pub supports_glsl_shaders: bool,
    pub supports_audio_delay: bool,
    pub supports_audio_eq: bool,
    pub supports_audio_normalization: bool,
    pub supports_replaygain: bool,
    pub supports_gapless: bool,
    pub supports_channel_mix: bool,
    pub supports_visualizer: bool,
    pub supports_audio_devices: bool,
    pub supports_network_config: bool,
    pub supports_ytdl: bool,
    pub supports_ffmpeg: bool,
    pub supports_embedded_subtitle_extraction: bool,
    pub supports_stats: bool,
    pub supports_hwdec_control: bool,
    /// In-app theme switching (System/Dark/Light + six accents).
    #[serde(default)]
    pub supports_themes: bool,
    /// In-app English / Simplified Chinese locale switching.
    #[serde(default)]
    pub supports_locale: bool,
    /// Hardware keyboard / pointer shortcuts.
    #[serde(default)]
    pub supports_shortcuts: bool,
    /// Generic core capability projection (`lumina_core::PlaybackCapabilities`)
    /// exposed alongside the legacy flags for backward compatibility.
    #[serde(rename = "playbackCapabilities")]
    pub playback_capabilities: PlaybackCapabilities,
    /// Additive mobile-core T2 snapshot shape (`uiCapabilities`).
    #[serde(rename = "uiCapabilities", default)]
    pub ui_capabilities: IosUiCapabilities,
    /// Additive canonical 35-flag parity feature list (`parityCapabilities`).
    #[serde(rename = "parityCapabilities", default)]
    pub parity_capabilities: IosParityCapabilities,
    /// Additive legacy six P2 aliases derived from the 35 parity flags.
    #[serde(rename = "p2Capabilities", default)]
    pub p2_capabilities: IosP2PlatformCapabilities,
    /// Additive fixed owner-approved exemption deny flags.
    #[serde(default)]
    pub exemptions: IosExemptions,
}

impl IosCapabilities {
    /// Conservative iOS v1 contract capabilities derived from the AVFoundation
    /// feasibility survey (runtime behavior remains UNVERIFIED until device /
    /// simulator validation).
    pub fn ios_v1() -> Self {
        let mut capabilities = Self {
            api_version: IOS_API_VERSION,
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
                CommandKind::SetHwDecMode,
                CommandKind::SetAbLoop,
                CommandKind::AddExternalSubtitle,
                CommandKind::UpdateSubtitleStyle,
            ],
            hwdec_modes: vec!["auto-safe".to_string(), "videotoolbox".to_string()],
            speed_range: SpeedRange {
                min: MIN_SPEED,
                max: MAX_SPEED,
            },
            volume_max_percent: IOS_VOLUME_MAX_PERCENT,
            supports_local_playback: true,
            // Direct HTTP(S)/HLS URLs only; no proxy/header/cache controls and
            // no external resolver binaries.
            supports_network: true,
            supports_direct_url: true,
            supports_custom_headers: false,
            // No fdSrc equivalent in AVFoundation; pass a sandbox path or URL.
            supports_fd: false,
            supports_surface: true,
            // AVAudioSession playback category/activation + interruptions and
            // the Info.plist `audio` background mode keep AVPlayer audio alive
            // when the app leaves the foreground.
            supports_background_audio: true,
            // AVPictureInPictureController over the AVPlayerLayer with runtime
            // device/video gating in the Swift host.
            supports_picture_in_picture: true,
            supports_mini_player: true,
            supports_media_session: true,
            // Embedded audio/subtitle selection via AVMediaSelectionGroup.
            supports_track_select: true,
            // External sidecar discovery/parsing and styled Swift overlay.
            supports_external_subtitle: true,
            // ASS/SSA override tags are stripped by the core parser; authored
            // ASS styling is not rendered.
            supports_ass_styling: false,
            supports_dual_subtitles: false,
            supports_subtitle_delay: false,
            // Basic external subtitle style overlay (scale/position/color/
            // outline/background opacity/bold).
            supports_subtitle_style: true,
            supports_chapters: false,
            supports_ab_loop: true,
            supports_screenshot: false,
            supports_frame_step: false,
            supports_video_transform: false,
            supports_video_adjustments: false,
            supports_video_crop: false,
            supports_deinterlace: false,
            supports_tone_mapping_modes: false,
            supports_deband: false,
            supports_interpolation: false,
            supports_glsl_shaders: false,
            supports_audio_delay: false,
            supports_audio_eq: false,
            supports_audio_normalization: false,
            supports_replaygain: false,
            supports_gapless: false,
            supports_channel_mix: false,
            supports_visualizer: false,
            // AVFoundation has no mpv-style sink list; system route UI owns it.
            supports_audio_devices: false,
            supports_network_config: false,
            supports_ytdl: false,
            supports_ffmpeg: false,
            supports_embedded_subtitle_extraction: false,
            supports_stats: false,
            // AVFoundation chooses decoding automatically; VideoToolbox mode is
            // accepted as an advisory alias only.
            supports_hwdec_control: false,
            // P2 in-app theme/locale switching and keyboard/pointer shortcuts
            // are implemented in the Swift host.
            supports_themes: true,
            supports_locale: true,
            supports_shortcuts: true,
            // Populated below from the legacy flags so all capability views
            // always agree.
            playback_capabilities: PlaybackCapabilities::default(),
            ui_capabilities: IosUiCapabilities::default(),
            parity_capabilities: IosParityCapabilities::default(),
            p2_capabilities: IosP2PlatformCapabilities::default(),
            exemptions: IosExemptions::fixed(),
        };
        capabilities.playback_capabilities = capabilities.shared_playback_capabilities();
        let wire = build_capability_wire(
            &capabilities.playback_capabilities,
            &capabilities.hwdec_modes,
            capabilities.volume_max_percent,
            capabilities.speed_range.min,
            capabilities.speed_range.max,
            capabilities.implemented_parity_features(),
        );
        capabilities.ui_capabilities = wire.ui_capabilities;
        capabilities.parity_capabilities = wire.parity_capabilities;
        capabilities.p2_capabilities = wire.p2_capabilities;
        capabilities.exemptions = wire.exemptions;
        capabilities
    }

    /// Host-declared P2/P3 parity features implemented by this iOS build,
    /// derived from the legacy flags so the 35-flag list cannot contradict
    /// them.
    pub fn implemented_parity_features(&self) -> Vec<UiParityFeature> {
        let mut features = Vec::new();
        if self.supports_external_subtitle {
            features.push(UiParityFeature::SubtitleDiscovery);
        }
        if self.supports_subtitle_style {
            features.push(UiParityFeature::SubtitleBasicStyling);
        }
        if self.supports_themes {
            features.push(UiParityFeature::Themes);
        }
        if self.supports_locale {
            features.push(UiParityFeature::Locale);
        }
        if self.supports_shortcuts {
            features.push(UiParityFeature::Shortcuts);
        }
        if self.supports_background_audio {
            features.push(UiParityFeature::BackgroundAudio);
        }
        if self.supports_mini_player {
            features.push(UiParityFeature::MiniPlayer);
        }
        if self.supports_media_session {
            features.push(UiParityFeature::MediaSession);
        }
        // P2 content features are backed by the additive bridge actions and
        // Swift P2 screens; they have no legacy playback flags.
        features.extend(IOS_CONTENT_PARITY_FEATURES);
        // Return canonical 35-flag order so the host-declared list matches the
        // shared mobile parity ordering.
        UiParityFeature::ALL
            .into_iter()
            .filter(|feature| features.contains(feature))
            .collect()
    }

    /// Project this platform contract onto the shared core capability DTO.
    ///
    /// The feature list is derived from the legacy platform flags in the
    /// canonical [`BackendFeature::ALL`] order so the two capability views can
    /// never contradict each other. Only features honestly supported by the
    /// iOS AVFoundation contract are advertised; desktop/libmpv features stay
    /// absent.
    pub fn shared_playback_capabilities(&self) -> PlaybackCapabilities {
        let features = BackendFeature::ALL
            .into_iter()
            .filter(|feature| self.supports_backend_feature(*feature))
            .collect();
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

    fn supports_backend_feature(&self, feature: BackendFeature) -> bool {
        match feature {
            BackendFeature::FileDescriptorSource => self.supports_fd,
            BackendFeature::NetworkUriSource => self.supports_network,
            BackendFeature::LocalPathSource => self.supports_local_playback,
            BackendFeature::VolumeBoost => self.volume_max_percent > 100,
            BackendFeature::AudioTrackSelection | BackendFeature::SubtitleTrackSelection => {
                self.supports_track_select
            }
            BackendFeature::SecondarySubtitle => self.supports_dual_subtitles,
            BackendFeature::ExternalSubtitles => self.supports_external_subtitle,
            BackendFeature::SubtitleDelay => self.supports_subtitle_delay,
            BackendFeature::SubtitleStyle => self.supports_subtitle_style,
            BackendFeature::Chapters => self.supports_chapters,
            BackendFeature::AbLoop => self.supports_ab_loop,
            BackendFeature::Screenshot => self.supports_screenshot,
            BackendFeature::FrameStep => self.supports_frame_step,
            BackendFeature::VideoTransform => self.supports_video_transform,
            BackendFeature::VideoCrop => self.supports_video_crop,
            BackendFeature::VideoAdjustments => self.supports_video_adjustments,
            BackendFeature::Deinterlace => self.supports_deinterlace,
            BackendFeature::ToneMapping => self.supports_tone_mapping_modes,
            BackendFeature::Deband => self.supports_deband,
            BackendFeature::Interpolation => self.supports_interpolation,
            BackendFeature::GlslShaders => self.supports_glsl_shaders,
            BackendFeature::AudioDelay => self.supports_audio_delay,
            BackendFeature::AudioEqualizer => self.supports_audio_eq,
            BackendFeature::AudioDevices => self.supports_audio_devices,
            BackendFeature::AudioNormalization => self.supports_audio_normalization,
            BackendFeature::ReplayGain => self.supports_replaygain,
            BackendFeature::GaplessAudio => self.supports_gapless,
            BackendFeature::AudioChannelMix => self.supports_channel_mix,
            BackendFeature::Visualizer => self.supports_visualizer,
            BackendFeature::NetworkConfig => self.supports_network_config,
            BackendFeature::Stats => self.supports_stats,
            BackendFeature::SubtitleVisibility
            | BackendFeature::SubtitleCodepage
            | BackendFeature::SubtitleCueSeek
            | BackendFeature::PreferredLanguages
            | BackendFeature::CrossfadeGain
            | BackendFeature::LiveMetadata
            | BackendFeature::ActiveSubtitleCue => false,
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

/// Command op consumed by the Swift AVFoundation host.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IosOp {
    pub seq: u64,
    pub generation: u64,
    #[serde(flatten)]
    pub op: IosOpKind,
}

/// Payload of an [`IosOp`]; internally tagged by `op` in snake_case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum IosOpKind {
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
    SetAudioTrack {
        track_id: Option<i64>,
    },
    SetSubtitleTrack {
        track_id: Option<i64>,
    },
    SetViewport {
        width: u32,
        height: u32,
    },
    SetAbLoop {
        a: Option<f64>,
        b: Option<f64>,
    },
    SeekChapter {
        index: usize,
    },
    TakeScreenshot {
        path: PathBuf,
        mode: ScreenshotMode,
    },
    AddExternalSubtitle {
        path: PathBuf,
    },
    SetVideoTransform {
        transform: VideoTransform,
    },
    SetVideoAdjustments {
        adjustments: VideoAdjustments,
    },
}

/// Playback state reported by the Swift AVFoundation host.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IosState {
    Idle,
    Initialized,
    Prepared,
    Playing,
    Paused,
    Stopped,
}

/// Event reported from the Swift host back into Rust; tagged by `type` in
/// snake_case.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IosEventKind {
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
        #[serde(default, skip_serializing_if = "Option::is_none")]
        artist: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        album: Option<String>,
    },
    State {
        state: IosState,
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
    Chapters {
        chapters: Vec<ChapterInfo>,
    },
    CurrentChapter {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        index: Option<usize>,
    },
    ScreenshotSaved {
        path: PathBuf,
    },
    ScreenshotFailed {
        message: String,
    },
    CommandResult {
        ok: bool,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        error: Option<String>,
    },
}

/// Host event envelope: `{generation, seq?, type, ...}`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IosEvent {
    pub generation: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seq: Option<u64>,
    #[serde(flatten)]
    pub event: IosEventKind,
}

impl IosEvent {
    /// Build a host event envelope.
    pub fn new(generation: u64, seq: Option<u64>, event: IosEventKind) -> Self {
        Self {
            generation,
            seq,
            event,
        }
    }
}
