//! Backend-agnostic playback protocol shared by every platform.
//!
//! The types in this module are plain serializable data structures. A Linux
//! desktop build drives libmpv through them; future Windows, macOS and
//! HarmonyOS NEXT builds can implement [`PlaybackBackend`] with SMTC/D3D11,
//! VideoToolbox/Metal or ArkUI `AVPlayer` without touching the core logic.

use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use crossbeam_channel::Receiver;
use serde::{Deserialize, Serialize};

use crate::config::{NetworkConfig, SubtitleConfig};

/// Minimum supported playback speed.
pub const MIN_SPEED: f64 = 0.25;
/// Maximum supported playback speed.
pub const MAX_SPEED: f64 = 4.0;
/// Speed step used by keyboard shortcuts.
pub const SPEED_STEP: f64 = 0.25;
/// Presets offered in the speed menu.
pub const SPEED_PRESETS: [f64; 7] = [0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];
/// Minimum volume percentage.
pub const MIN_VOLUME: f64 = 0.0;
/// Maximum volume percentage (mpv allows up to 150% with soft clipping).
pub const MAX_VOLUME: f64 = 150.0;
/// Volume step used by keyboard shortcuts and the mouse wheel.
pub const VOLUME_STEP: f64 = 5.0;
/// Minimum audio delay in seconds.
pub const MIN_AUDIO_DELAY_SECS: f64 = -10.0;
/// Maximum audio delay in seconds.
pub const MAX_AUDIO_DELAY_SECS: f64 = 10.0;
/// Audio delay step in seconds.
pub const AUDIO_DELAY_STEP_SECS: f64 = 0.05;
/// Minimum video color adjustment value.
pub const MIN_VIDEO_ADJUSTMENT: f64 = -100.0;
/// Maximum video color adjustment value.
pub const MAX_VIDEO_ADJUSTMENT: f64 = 100.0;
/// Minimum video zoom exponent (`2^-2 = 25%`).
pub const MIN_VIDEO_ZOOM: f64 = -2.0;
/// Maximum video zoom exponent (`2^3 = 800%`).
pub const MAX_VIDEO_ZOOM: f64 = 3.0;
/// Zoom adjustment step used by shortcuts and menu controls.
pub const VIDEO_ZOOM_STEP: f64 = 0.1;
/// Minimum video pan offset.
pub const MIN_VIDEO_PAN: f64 = -1.0;
/// Maximum video pan offset.
pub const MAX_VIDEO_PAN: f64 = 1.0;
/// Pan adjustment step used by menu controls.
pub const VIDEO_PAN_STEP: f64 = 0.05;
/// Center frequencies of the ten-band ISO audio equalizer, in Hz.
pub const EQ_BAND_FREQS: [f32; 10] = [
    31.0, 62.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
/// Legacy five-band equalizer center frequencies used by older configs.
pub const LEGACY_EQ_BAND_FREQS: [f32; 5] = [60.0, 230.0, 910.0, 3600.0, 14000.0];
/// Number of equalizer bands.
pub const EQ_BAND_COUNT: usize = 10;
/// Minimum equalizer band gain in dB.
pub const EQ_MIN_GAIN_DB: f32 = -12.0;
/// Maximum equalizer band gain in dB.
pub const EQ_MAX_GAIN_DB: f32 = 12.0;
/// Minimum ReplayGain preamp in dB.
pub const MIN_REPLAYGAIN_PREAMP_DB: f32 = -12.0;
/// Maximum ReplayGain preamp in dB.
pub const MAX_REPLAYGAIN_PREAMP_DB: f32 = 12.0;
/// Maximum crossfade duration in seconds.
pub const MAX_CROSSFADE_SECS: f32 = 12.0;
/// Crossfade duration step in seconds.
pub const CROSSFADE_STEP_SECS: f32 = 0.5;

/// Platform-neutral description of something that can be played.
///
/// * Linux / Windows / macOS local files use [`MediaSource::LocalPath`].
/// * Network streams, macOS security-scoped bookmarks and HarmonyOS NEXT
///   `file://` / `fd://` URIs use [`MediaSource::Uri`].
/// * HarmonyOS NEXT `AVPlayer` and sandboxed portals may hand over an already
///   opened file descriptor via [`MediaSource::FileDescriptor`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaSource {
    LocalPath(PathBuf),
    Uri(String),
    FileDescriptor { fd: i32, display_name: String },
}

impl MediaSource {
    /// Convenience constructor for a local path.
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self::LocalPath(path.into())
    }

    /// A short human readable name suitable for titles and OSD messages.
    pub fn display_name(&self) -> String {
        match self {
            Self::LocalPath(path) => path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned()),
            Self::Uri(uri) => uri
                .trim_end_matches('/')
                .rsplit(['/', '\\'])
                .next()
                .filter(|segment| !segment.is_empty())
                .unwrap_or(uri)
                .to_string(),
            Self::FileDescriptor { display_name, .. } => display_name.clone(),
        }
    }

    /// Stable key used for history / resume persistence and MPRIS track IDs.
    ///
    /// Local paths are stored as absolute (ideally canonicalized) paths, URIs
    /// verbatim, and file descriptors by their display name since an fd is
    /// only valid for the lifetime of the process.
    pub fn storage_uri(&self) -> String {
        match self {
            Self::LocalPath(path) => {
                let absolute = std::fs::canonicalize(path).unwrap_or_else(|_| path.clone());
                absolute.to_string_lossy().into_owned()
            }
            Self::Uri(uri) => uri.clone(),
            Self::FileDescriptor { display_name, .. } => format!("fd://{display_name}"),
        }
    }

    /// Inverse of [`MediaSource::storage_uri`] for persisted queues.
    pub fn from_storage_uri(uri: &str) -> Self {
        if crate::playlist::has_uri_scheme(uri) {
            Self::Uri(uri.to_string())
        } else {
            Self::LocalPath(PathBuf::from(uri))
        }
    }

    /// A `file://` URI for MPRIS `xesam:url` metadata when the source is local.
    pub fn file_uri(&self) -> Option<String> {
        match self {
            Self::LocalPath(path) => {
                let absolute = crate::playlist::absolute_path(path);
                Some(crate::playlist::encode_file_uri(&absolute))
            }
            Self::Uri(uri) => Some(uri.clone()),
            Self::FileDescriptor { .. } => None,
        }
    }

    /// Local filesystem path, if this source refers to one.
    pub fn local_path(&self) -> Option<&Path> {
        match self {
            Self::LocalPath(path) => Some(path.as_path()),
            _ => None,
        }
    }
}

/// High level playback state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlaybackStatus {
    #[default]
    Idle,
    Loading,
    Playing,
    Paused,
    Stopped,
}

impl PlaybackStatus {
    /// True while audio/video is actively advancing.
    pub fn is_playing(self) -> bool {
        matches!(self, Self::Playing)
    }

    /// True when a media item is loaded (playing or paused).
    pub fn is_active(self) -> bool {
        matches!(self, Self::Playing | Self::Paused)
    }
}

impl fmt::Display for PlaybackStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::Idle => "Idle",
            Self::Loading => "Loading",
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        };
        f.write_str(label)
    }
}

/// Hardware decoding mode requested from the backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HwDecMode {
    /// Let libmpv pick a safe hardware path (VA-API / NVDEC / Vulkan) with
    /// software fallback when no GPU decoder is usable.
    #[default]
    AutoSafe,
    /// Intel/AMD VA-API (copy-back, required by the libmpv render API).
    VaApi,
    /// NVIDIA NVDEC (copy-back).
    NvDec,
    /// Vulkan Video (copy-back).
    Vulkan,
    /// Apple VideoToolbox (copy-back so the software renderer can read frames).
    VideoToolbox,
    /// Microsoft Direct3D 11 Video Acceleration (copy-back so the software
    /// renderer can read frames).
    D3d11va,
    /// Software decoding only.
    Off,
}

impl HwDecMode {
    /// Value passed to libmpv's `hwdec` option.
    pub fn as_mpv_value(self) -> &'static str {
        match self {
            Self::AutoSafe => "auto-safe",
            Self::VaApi => "vaapi-copy",
            Self::NvDec => "nvdec-copy",
            Self::Vulkan => "vulkan-copy",
            Self::VideoToolbox => "videotoolbox-copy",
            Self::D3d11va => "d3d11va-copy",
            Self::Off => "no",
        }
    }

    /// Stable identifier used in config files and CLI flags.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::AutoSafe => "auto-safe",
            Self::VaApi => "vaapi",
            Self::NvDec => "nvdec",
            Self::Vulkan => "vulkan",
            Self::VideoToolbox => "videotoolbox",
            Self::D3d11va => "d3d11va",
            Self::Off => "off",
        }
    }

    /// Compact badge label shown in the title bar.
    pub fn badge_label(self) -> &'static str {
        match self {
            Self::AutoSafe => "AUTO",
            Self::VaApi => "VA-API",
            Self::NvDec => "NVDEC",
            Self::Vulkan => "VULKAN",
            Self::VideoToolbox => "VT",
            Self::D3d11va => "D3D11",
            Self::Off => "SW",
        }
    }

    /// All modes in menu order.
    pub const ALL: [HwDecMode; 7] = [
        HwDecMode::AutoSafe,
        HwDecMode::VaApi,
        HwDecMode::NvDec,
        HwDecMode::Vulkan,
        HwDecMode::VideoToolbox,
        HwDecMode::D3d11va,
        HwDecMode::Off,
    ];
}

impl fmt::Display for HwDecMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for HwDecMode {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase().replace('_', "-");
        match normalized.as_str() {
            "auto" | "auto-safe" | "autosafe" | "copy" => Ok(Self::AutoSafe),
            "vaapi" | "va-api" | "vaapi-copy" => Ok(Self::VaApi),
            "nvdec" | "nvdec-copy" | "cuda" => Ok(Self::NvDec),
            "vulkan" | "vulkan-copy" | "vulkan-video" => Ok(Self::Vulkan),
            "videotoolbox" | "videotoolbox-copy" | "vt" | "vtb" | "h264-videotoolbox" => {
                Ok(Self::VideoToolbox)
            }
            "d3d11va" | "d3d11va-copy" | "d3d11" | "d3d11-va" => Ok(Self::D3d11va),
            "off" | "no" | "none" | "sw" | "software" => Ok(Self::Off),
            other => Err(format!(
                "unknown hwdec mode '{other}' (expected auto-safe, vaapi, nvdec, vulkan, videotoolbox, d3d11va or off)"
            )),
        }
    }
}

/// Hardware decoding modes supported by a [`PlaybackBackend`] in its current
/// runtime environment.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HwDecCapabilities {
    /// Supported modes in menu order.
    #[serde(default)]
    pub modes: Vec<HwDecMode>,
}

impl HwDecCapabilities {
    /// True when a backend did not report runtime capabilities.
    pub fn is_empty(&self) -> bool {
        self.modes.is_empty()
    }

    /// True when `mode` is supported. Empty capabilities are treated as
    /// unspecified and allow every mode for backward compatibility.
    pub fn supports(&self, mode: HwDecMode) -> bool {
        self.modes.is_empty() || self.modes.contains(&mode)
    }

    /// Supported modes in canonical [`HwDecMode::ALL`] menu order.
    /// Empty capabilities fall back to all modes.
    pub fn effective_modes(&self) -> Vec<HwDecMode> {
        if self.modes.is_empty() {
            return HwDecMode::ALL.to_vec();
        }
        HwDecMode::ALL
            .into_iter()
            .filter(|mode| self.modes.contains(mode))
            .collect()
    }

    /// Resolve a requested mode to one this backend supports.
    ///
    /// Unsupported modes map to [`HwDecMode::AutoSafe`] when available, or
    /// otherwise to the first supported mode in canonical menu order. Empty
    /// capabilities leave the requested mode unchanged.
    pub fn resolve(&self, requested: HwDecMode) -> HwDecMode {
        if self.supports(requested) {
            return requested;
        }
        let available = self.effective_modes();
        if available.contains(&HwDecMode::AutoSafe) {
            HwDecMode::AutoSafe
        } else {
            available.first().copied().unwrap_or(requested)
        }
    }
}

/// Backend capability flag covering command/event families and source kinds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackendFeature {
    // Transport / source
    FileDescriptorSource,
    NetworkUriSource,
    LocalPathSource,
    VolumeBoost,
    // Tracks / subtitles
    AudioTrackSelection,
    SubtitleTrackSelection,
    SecondarySubtitle,
    ExternalSubtitles,
    SubtitleDelay,
    SubtitleStyle,
    SubtitleVisibility,
    SubtitleCodepage,
    SubtitleCueSeek,
    PreferredLanguages,
    // Video
    Chapters,
    AbLoop,
    Screenshot,
    FrameStep,
    VideoTransform,
    VideoCrop,
    VideoAdjustments,
    Deinterlace,
    ToneMapping,
    Deband,
    Interpolation,
    GlslShaders,
    // Audio
    AudioDelay,
    AudioEqualizer,
    AudioDevices,
    AudioNormalization,
    ReplayGain,
    GaplessAudio,
    AudioChannelMix,
    CrossfadeGain,
    Visualizer,
    // Network / metadata
    NetworkConfig,
    LiveMetadata,
    Stats,
    ActiveSubtitleCue,
}

impl BackendFeature {
    /// All known features in canonical order.
    pub const ALL: [BackendFeature; 39] = [
        BackendFeature::FileDescriptorSource,
        BackendFeature::NetworkUriSource,
        BackendFeature::LocalPathSource,
        BackendFeature::VolumeBoost,
        BackendFeature::AudioTrackSelection,
        BackendFeature::SubtitleTrackSelection,
        BackendFeature::SecondarySubtitle,
        BackendFeature::ExternalSubtitles,
        BackendFeature::SubtitleDelay,
        BackendFeature::SubtitleStyle,
        BackendFeature::SubtitleVisibility,
        BackendFeature::SubtitleCodepage,
        BackendFeature::SubtitleCueSeek,
        BackendFeature::PreferredLanguages,
        BackendFeature::Chapters,
        BackendFeature::AbLoop,
        BackendFeature::Screenshot,
        BackendFeature::FrameStep,
        BackendFeature::VideoTransform,
        BackendFeature::VideoCrop,
        BackendFeature::VideoAdjustments,
        BackendFeature::Deinterlace,
        BackendFeature::ToneMapping,
        BackendFeature::Deband,
        BackendFeature::Interpolation,
        BackendFeature::GlslShaders,
        BackendFeature::AudioDelay,
        BackendFeature::AudioEqualizer,
        BackendFeature::AudioDevices,
        BackendFeature::AudioNormalization,
        BackendFeature::ReplayGain,
        BackendFeature::GaplessAudio,
        BackendFeature::AudioChannelMix,
        BackendFeature::CrossfadeGain,
        BackendFeature::Visualizer,
        BackendFeature::NetworkConfig,
        BackendFeature::LiveMetadata,
        BackendFeature::Stats,
        BackendFeature::ActiveSubtitleCue,
    ];

    /// Features that require a GPU compositing renderer or GPU-backed live
    /// visualization. Software renderers omit exactly these features from
    /// their [`PlaybackCapabilities`].
    ///
    /// Backends derive honesty from their declared renderer/capability profile
    /// rather than platform names: a GPU renderer keeps [`Self::ALL`] (see
    /// [`PlaybackCapabilities::desktop_full`]), while a software renderer uses
    /// [`PlaybackCapabilities::desktop_software`] /
    /// [`PlaybackCapabilities::without_gpu_only`].
    pub const GPU_ONLY: [BackendFeature; 5] = [
        BackendFeature::ToneMapping,
        BackendFeature::Deband,
        BackendFeature::Interpolation,
        BackendFeature::GlslShaders,
        BackendFeature::Visualizer,
    ];

    /// True when this feature depends on a GPU renderer / GPU compositing.
    pub const fn is_gpu_only(self) -> bool {
        matches!(
            self,
            Self::ToneMapping
                | Self::Deband
                | Self::Interpolation
                | Self::GlslShaders
                | Self::Visualizer
        )
    }

    /// Stable snake_case identifier used in logs, JSON and FFI payloads.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::FileDescriptorSource => "file_descriptor_source",
            Self::NetworkUriSource => "network_uri_source",
            Self::LocalPathSource => "local_path_source",
            Self::VolumeBoost => "volume_boost",
            Self::AudioTrackSelection => "audio_track_selection",
            Self::SubtitleTrackSelection => "subtitle_track_selection",
            Self::SecondarySubtitle => "secondary_subtitle",
            Self::ExternalSubtitles => "external_subtitles",
            Self::SubtitleDelay => "subtitle_delay",
            Self::SubtitleStyle => "subtitle_style",
            Self::SubtitleVisibility => "subtitle_visibility",
            Self::SubtitleCodepage => "subtitle_codepage",
            Self::SubtitleCueSeek => "subtitle_cue_seek",
            Self::PreferredLanguages => "preferred_languages",
            Self::Chapters => "chapters",
            Self::AbLoop => "ab_loop",
            Self::Screenshot => "screenshot",
            Self::FrameStep => "frame_step",
            Self::VideoTransform => "video_transform",
            Self::VideoCrop => "video_crop",
            Self::VideoAdjustments => "video_adjustments",
            Self::Deinterlace => "deinterlace",
            Self::ToneMapping => "tone_mapping",
            Self::Deband => "deband",
            Self::Interpolation => "interpolation",
            Self::GlslShaders => "glsl_shaders",
            Self::AudioDelay => "audio_delay",
            Self::AudioEqualizer => "audio_equalizer",
            Self::AudioDevices => "audio_devices",
            Self::AudioNormalization => "audio_normalization",
            Self::ReplayGain => "replay_gain",
            Self::GaplessAudio => "gapless_audio",
            Self::AudioChannelMix => "audio_channel_mix",
            Self::CrossfadeGain => "crossfade_gain",
            Self::Visualizer => "visualizer",
            Self::NetworkConfig => "network_config",
            Self::LiveMetadata => "live_metadata",
            Self::Stats => "stats",
            Self::ActiveSubtitleCue => "active_subtitle_cue",
        }
    }
}

impl fmt::Display for BackendFeature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Inclusive playback speed range supported by a backend.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct SpeedRange {
    pub min: f64,
    pub max: f64,
}

impl Default for SpeedRange {
    fn default() -> Self {
        Self {
            min: MIN_SPEED,
            max: MAX_SPEED,
        }
    }
}

impl SpeedRange {
    /// True when `speed` is finite and inside the inclusive range.
    pub fn contains(&self, speed: f64) -> bool {
        speed.is_finite() && speed >= self.min && speed <= self.max
    }

    /// Clamp a speed into the range, preserving the two-decimal rounding used
    /// by [`clamp_speed`].
    pub fn clamp(&self, speed: f64) -> f64 {
        if !speed.is_finite() {
            return 1.0_f64.clamp(self.min, self.max);
        }
        let clamped = speed.clamp(self.min, self.max);
        (clamped * 100.0).round() / 100.0
    }
}

/// Serializable capability declaration for a [`PlaybackBackend`].
///
/// Backends declare the feature bits, hardware-decoding modes, volume range
/// and speed range they support. [`Self::default`] represents the full
/// GPU-capable desktop libmpv capability set; software-rendered backends should
/// report [`Self::desktop_software`] (or strip [`BackendFeature::GPU_ONLY`]
/// features with [`Self::without_gpu_only`]).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaybackCapabilities {
    /// Supported features in canonical order, ordered and deduplicated.
    pub features: Vec<BackendFeature>,
    #[serde(default)]
    pub hwdec: HwDecCapabilities,
    pub volume_min: f64,
    pub volume_max: f64,
    pub speed_range: SpeedRange,
    #[serde(default)]
    pub revision: u32,
}

impl Default for PlaybackCapabilities {
    fn default() -> Self {
        Self::desktop_full(HwDecCapabilities::default())
    }
}

impl PlaybackCapabilities {
    /// Full GPU-capable desktop libmpv capabilities with the supplied hwdec
    /// modes.
    ///
    /// This is the unchanged desktop Linux baseline: it declares every
    /// feature in [`BackendFeature::ALL`], including
    /// [`BackendFeature::GPU_ONLY`] features, and is also
    /// [`PlaybackCapabilities::default`] for backward compatibility.
    pub fn desktop_full(hwdec: HwDecCapabilities) -> Self {
        Self {
            features: BackendFeature::ALL.to_vec(),
            hwdec,
            volume_min: MIN_VOLUME,
            volume_max: MAX_VOLUME,
            speed_range: SpeedRange {
                min: MIN_SPEED,
                max: MAX_SPEED,
            },
            revision: 0,
        }
    }

    /// Desktop software-renderer capability baseline with the supplied hwdec
    /// modes.
    ///
    /// Identical to [`Self::desktop_full`] except that every
    /// [`BackendFeature::GPU_ONLY`] feature is omitted. Callers with other
    /// capability profiles can start from [`Self::desktop_full`] and remove
    /// unsupported features explicitly.
    pub fn desktop_software(hwdec: HwDecCapabilities) -> Self {
        Self::desktop_full(hwdec).without_gpu_only()
    }

    /// Copy of these capabilities with all [`BackendFeature::GPU_ONLY`]
    /// features removed.
    pub fn without_gpu_only(&self) -> Self {
        let mut capabilities = self.clone();
        capabilities
            .features
            .retain(|feature| !feature.is_gpu_only());
        capabilities
    }

    /// True when `feature` is declared by this backend.
    pub fn supports(&self, feature: BackendFeature) -> bool {
        self.features.contains(&feature)
    }

    /// Backend feature required to load `source`.
    pub fn source_feature(source: &MediaSource) -> BackendFeature {
        source_required_feature(source)
    }

    /// True when `source` can be loaded by this backend.
    pub fn supports_source(&self, source: &MediaSource) -> bool {
        self.supports(Self::source_feature(source))
    }

    /// True when `cmd` can be forwarded to this backend.
    pub fn supports_command(&self, cmd: &PlaybackCommand) -> bool {
        if let Some(feature) = cmd.required_feature()
            && !self.supports(feature)
        {
            return false;
        }
        match cmd {
            PlaybackCommand::Load { source, .. } => self.supports_source(source),
            PlaybackCommand::SetVolume(volume) => {
                volume.is_finite() && *volume >= self.volume_min && *volume <= self.volume_max
            }
            PlaybackCommand::SetSpeed(speed) => self.speed_range.contains(*speed),
            PlaybackCommand::SetHwDecMode(mode) => self.hwdec.supports(*mode),
            _ => true,
        }
    }

    /// Clamp a volume percentage into this backend's inclusive volume range.
    pub fn clamp_volume(&self, volume: f64) -> f64 {
        if !volume.is_finite() {
            return 100.0_f64.clamp(self.volume_min, self.volume_max);
        }
        volume.clamp(self.volume_min, self.volume_max)
    }

    /// Clamp a playback speed into this backend's inclusive speed range.
    pub fn clamp_speed(&self, speed: f64) -> f64 {
        self.speed_range.clamp(speed)
    }
}

fn source_required_feature(source: &MediaSource) -> BackendFeature {
    match source {
        MediaSource::LocalPath(_) => BackendFeature::LocalPathSource,
        MediaSource::FileDescriptor { .. } => BackendFeature::FileDescriptorSource,
        MediaSource::Uri(uri) => {
            let normalized = uri.trim_start().to_ascii_lowercase();
            if normalized.starts_with("file://") {
                BackendFeature::LocalPathSource
            } else {
                BackendFeature::NetworkUriSource
            }
        }
    }
}

impl PlaybackCommand {
    /// Static feature bit required by this command, if any.
    ///
    /// `Load` maps its [`MediaSource`] kind to the matching source feature.
    pub fn required_feature(&self) -> Option<BackendFeature> {
        match self {
            Self::Load { source, .. } => Some(source_required_feature(source)),
            Self::Play => None,
            Self::Pause => None,
            Self::TogglePause => None,
            Self::Stop => None,
            Self::SeekAbsolute(_) => None,
            Self::SeekRelative(_) => None,
            Self::SetVolume(volume) => (*volume > 100.0).then_some(BackendFeature::VolumeBoost),
            Self::SetMute(_) => None,
            Self::SetSpeed(_) => None,
            Self::SetAudioTrack(_) => Some(BackendFeature::AudioTrackSelection),
            Self::SetSubtitleTrack(_) => Some(BackendFeature::SubtitleTrackSelection),
            Self::SetSecondarySubtitleTrack(_) => Some(BackendFeature::SecondarySubtitle),
            Self::AddExternalSubtitle(_) => Some(BackendFeature::ExternalSubtitles),
            Self::SetSubtitleDelay(_) => Some(BackendFeature::SubtitleDelay),
            Self::UpdateSubtitleStyle(_) => Some(BackendFeature::SubtitleStyle),
            Self::SetHwDecMode(_) => None,
            Self::ResizeViewport { .. } => None,
            Self::SeekChapter(_) => Some(BackendFeature::Chapters),
            Self::SetAbLoop { .. } => Some(BackendFeature::AbLoop),
            Self::TakeScreenshot { .. } => Some(BackendFeature::Screenshot),
            Self::FrameStepForward | Self::FrameStepBackward => Some(BackendFeature::FrameStep),
            Self::SetVideoTransform(_) => Some(BackendFeature::VideoTransform),
            Self::SetVideoAdjustments(_) => Some(BackendFeature::VideoAdjustments),
            Self::SetDeinterlace(_) => Some(BackendFeature::Deinterlace),
            Self::SetToneMapping(_) => Some(BackendFeature::ToneMapping),
            Self::SetAudioDelay(_) => Some(BackendFeature::AudioDelay),
            Self::SetAudioEqualizer(_) => Some(BackendFeature::AudioEqualizer),
            Self::SetAudioDevice(_) | Self::RefreshAudioDevices => {
                Some(BackendFeature::AudioDevices)
            }
            Self::SetAudioNormalization(_) => Some(BackendFeature::AudioNormalization),
            Self::UpdateNetworkConfig(_) => Some(BackendFeature::NetworkConfig),
            Self::SetDeband(_) => Some(BackendFeature::Deband),
            Self::SetInterpolation(_) => Some(BackendFeature::Interpolation),
            Self::SetGlslShaders(_) => Some(BackendFeature::GlslShaders),
            Self::SetSubtitleVisibility(_) => Some(BackendFeature::SubtitleVisibility),
            Self::SeekSubtitle(_) => Some(BackendFeature::SubtitleCueSeek),
            Self::SetPreferredLanguages { .. } => Some(BackendFeature::PreferredLanguages),
            Self::SetReplayGain { .. } => Some(BackendFeature::ReplayGain),
            Self::SetGaplessAudio(_) => Some(BackendFeature::GaplessAudio),
            Self::SetAudioChannelMix(_) => Some(BackendFeature::AudioChannelMix),
            Self::SetCrossfadeGain(_) => Some(BackendFeature::CrossfadeGain),
            Self::SetVisualizerEnabled(_) => Some(BackendFeature::Visualizer),
            Self::SetSubtitleCodepage(_) => Some(BackendFeature::SubtitleCodepage),
            Self::SetVideoCrop(_) => Some(BackendFeature::VideoCrop),
        }
    }
}

impl Serialize for HwDecMode {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for HwDecMode {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct HwDecVisitor;
        impl serde::de::Visitor<'_> for HwDecVisitor {
            type Value = HwDecMode;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter
                    .write_str("one of auto-safe, vaapi, nvdec, vulkan, videotoolbox, d3d11va, off")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                value.parse::<HwDecMode>().map_err(E::custom)
            }
        }
        deserializer.deserialize_str(HwDecVisitor)
    }
}

/// Why playback of the current file ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EofReason {
    Eof,
    Stopped,
    Error,
    Quit,
    Redirect,
}

/// Kind of a selectable track.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackType {
    Video,
    Audio,
    Subtitle,
}

/// A selectable audio or subtitle track reported by the backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackInfo {
    /// Backend track id (`track-list[i].id` in libmpv).
    pub id: i64,
    pub track_type: TrackType,
    pub title: Option<String>,
    pub lang: Option<String>,
    pub codec: Option<String>,
    /// Currently selected (`selected` in libmpv).
    pub selected: bool,
    /// Loaded from an external file rather than the container.
    pub external: bool,
    /// Full path of the external file when the backend exposes it (libmpv
    /// `external-filename` in `track-list`); `None` for embedded tracks.
    #[serde(default)]
    pub external_filename: Option<PathBuf>,
    /// Container default flag.
    pub default: bool,
}

/// Locale-neutral track label data for UI formatting.
///
/// The core does not embed English fallback words such as `Track` or
/// `(external)`; callers format [`Self::parts`] and the fallback from their
/// own localization catalog.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackLabel {
    /// Title / language / codec fragments in display order (possibly empty).
    pub parts: Vec<String>,
    /// Backend track id used for localized fallback text.
    pub id: i64,
    /// Loaded from an external file rather than the container.
    pub external: bool,
}

impl TrackInfo {
    /// Locale-neutral label fragments, e.g. `["English", "eng"]`.
    ///
    /// Returns an empty vector when the backend exposes no title, language or
    /// codec; callers should format a localized fallback from `self.id`.
    pub fn label_parts(&self) -> Vec<String> {
        let mut parts: Vec<String> = Vec::new();
        if let Some(title) = self.title.as_deref().filter(|s| !s.trim().is_empty()) {
            parts.push(title.trim().to_string());
        }
        if let Some(lang) = self.lang.as_deref().filter(|s| !s.trim().is_empty()) {
            let lang = lang.trim();
            if !parts.iter().any(|p| p.eq_ignore_ascii_case(lang)) {
                parts.push(lang.to_string());
            }
        }
        if let Some(codec) = self.codec.as_deref().filter(|s| !s.trim().is_empty())
            && parts.is_empty()
        {
            parts.push(codec.to_uppercase());
        }
        parts
    }

    /// Structured label data for menus, Media Info and OSD formatting.
    pub fn label_info(&self) -> TrackLabel {
        TrackLabel {
            parts: self.label_parts(),
            id: self.id,
            external: self.external,
        }
    }
}

/// A container chapter reported by the backend.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChapterInfo {
    /// Zero-based chapter index.
    pub index: usize,
    pub title: String,
    pub start_secs: f64,
}

impl ChapterInfo {
    /// Trimmed chapter title, or `None` when the container has no title.
    ///
    /// Callers localize the fallback label from `self.index + 1` instead of
    /// relying on core-generated English text.
    pub fn title_text(&self) -> Option<&str> {
        let title = self.title.trim();
        if title.is_empty() { None } else { Some(title) }
    }
}

/// Screenshot capture mode passed to libmpv's `screenshot-to-file`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ScreenshotMode {
    /// Include subtitles and OSD overlays.
    #[default]
    Subtitles,
    /// Capture the decoded video frame only.
    Video,
}

impl ScreenshotMode {
    /// Value passed to libmpv's `screenshot-to-file` command.
    pub fn as_mpv_arg(self) -> &'static str {
        match self {
            Self::Subtitles => "subtitles",
            Self::Video => "video",
        }
    }
}

/// Image format used when saving screenshots.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ScreenshotFormat {
    #[default]
    Png,
    Jpeg,
}

impl Serialize for ScreenshotFormat {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for ScreenshotFormat {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct ScreenshotFormatVisitor;
        impl serde::de::Visitor<'_> for ScreenshotFormatVisitor {
            type Value = ScreenshotFormat;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("png or jpeg")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                value.parse::<ScreenshotFormat>().map_err(E::custom)
            }
        }
        deserializer.deserialize_str(ScreenshotFormatVisitor)
    }
}

impl ScreenshotFormat {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpeg",
        }
    }

    /// File extension used for generated screenshot names.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
        }
    }
}

impl fmt::Display for ScreenshotFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ScreenshotFormat {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" => Ok(Self::Jpeg),
            other => Err(format!(
                "unknown screenshot format '{other}' (expected png or jpeg)"
            )),
        }
    }
}

/// Video rotation applied via libmpv's `video-rotate` property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoRotation {
    #[default]
    Deg0,
    Deg90,
    Deg180,
    Deg270,
}

impl VideoRotation {
    pub const ALL: [Self; 4] = [Self::Deg0, Self::Deg90, Self::Deg180, Self::Deg270];

    pub fn degrees(self) -> u32 {
        match self {
            Self::Deg0 => 0,
            Self::Deg90 => 90,
            Self::Deg180 => 180,
            Self::Deg270 => 270,
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Deg0 => Self::Deg90,
            Self::Deg90 => Self::Deg180,
            Self::Deg180 => Self::Deg270,
            Self::Deg270 => Self::Deg0,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Deg0 => "0°",
            Self::Deg90 => "90°",
            Self::Deg180 => "180°",
            Self::Deg270 => "270°",
        }
    }
}

/// Video aspect ratio override passed to `video-aspect-override`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectRatio {
    #[default]
    Auto,
    Ratio16x9,
    Ratio4x3,
    Ratio21x9,
    Ratio16x10,
    Ratio1x1,
    Ratio235,
}

impl AspectRatio {
    pub const ALL: [Self; 7] = [
        Self::Auto,
        Self::Ratio16x9,
        Self::Ratio4x3,
        Self::Ratio21x9,
        Self::Ratio16x10,
        Self::Ratio1x1,
        Self::Ratio235,
    ];

    /// Value for libmpv's `video-aspect-override` (`-1` resets to auto).
    pub fn mpv_value(self) -> &'static str {
        match self {
            Self::Auto => "-1",
            Self::Ratio16x9 => "16:9",
            Self::Ratio4x3 => "4:3",
            Self::Ratio21x9 => "21:9",
            Self::Ratio16x10 => "16:10",
            Self::Ratio1x1 => "1:1",
            Self::Ratio235 => "2.35:1",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Ratio16x9 => "16:9",
            Self::Ratio4x3 => "4:3",
            Self::Ratio21x9 => "21:9",
            Self::Ratio16x10 => "16:10",
            Self::Ratio1x1 => "1:1",
            Self::Ratio235 => "2.35:1",
        }
    }
}

/// Per-file video geometry transform (rotation, flips, aspect override, zoom and pan).
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoTransform {
    pub rotation: VideoRotation,
    pub flip_h: bool,
    pub flip_v: bool,
    pub aspect: AspectRatio,
    pub zoom: f64,
    pub pan_x: f64,
    pub pan_y: f64,
}

impl VideoTransform {
    /// Return a copy with zoom and pan clamped into supported ranges.
    pub fn clamped(mut self) -> Self {
        self.zoom = clamp_video_zoom(self.zoom);
        self.pan_x = clamp_video_pan(self.pan_x);
        self.pan_y = clamp_video_pan(self.pan_y);
        self
    }

    /// True when every geometry field is at its neutral default.
    pub fn is_default(&self) -> bool {
        self.rotation == VideoRotation::Deg0
            && !self.flip_h
            && !self.flip_v
            && self.aspect == AspectRatio::Auto
            && self.zoom.abs() < 1e-6
            && self.pan_x.abs() < 1e-6
            && self.pan_y.abs() < 1e-6
    }

    /// Zoom scale expressed as a percentage (`0.0` -> `100%`, `1.0` -> `200%`).
    pub fn zoom_percent(&self) -> u32 {
        (2.0_f64.powf(clamp_video_zoom(self.zoom)) * 100.0).round() as u32
    }
}

/// Clamp and sanitize a video zoom exponent into `MIN_VIDEO_ZOOM..=MAX_VIDEO_ZOOM`.
pub fn clamp_video_zoom(zoom: f64) -> f64 {
    if !zoom.is_finite() {
        return 0.0;
    }
    let clamped = zoom.clamp(MIN_VIDEO_ZOOM, MAX_VIDEO_ZOOM);
    let rounded = (clamped * 100.0).round() / 100.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

/// Clamp and sanitize a video pan offset into `MIN_VIDEO_PAN..=MAX_VIDEO_PAN`.
pub fn clamp_video_pan(pan: f64) -> f64 {
    if !pan.is_finite() {
        return 0.0;
    }
    let clamped = pan.clamp(MIN_VIDEO_PAN, MAX_VIDEO_PAN);
    let rounded = (clamped * 100.0).round() / 100.0;
    if rounded == 0.0 { 0.0 } else { rounded }
}

// --- Video Crop, Export & Danmaku ---

/// How video black bars are cropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VideoCropMode {
    #[default]
    Off,
    /// Detect black bars automatically with cropdetect and apply the result.
    AutoDetect,
    Ratio235,
    Ratio169,
    Ratio43,
    /// Manual pixel crop (`w`, `h`, `x`, `y`).
    Custom {
        w: u32,
        h: u32,
        x: u32,
        y: u32,
    },
}

impl VideoCropMode {
    /// Preset cycle used by the `cycle_video_crop` shortcut.
    pub const CYCLE: [Self; 5] = [
        Self::Off,
        Self::AutoDetect,
        Self::Ratio235,
        Self::Ratio169,
        Self::Ratio43,
    ];

    /// All ratio/preset modes shown in the Video menu.
    pub const ALL: [Self; 5] = [
        Self::Off,
        Self::AutoDetect,
        Self::Ratio235,
        Self::Ratio169,
        Self::Ratio43,
    ];

    /// Clamp custom pixel values into a safe range.
    pub fn sanitized(self) -> Self {
        match self {
            Self::Custom { w, h, x, y } => Self::Custom {
                w: w.clamp(1, 16_384),
                h: h.clamp(1, 16_384),
                x: x.min(16_384),
                y: y.min(16_384),
            },
            other => other,
        }
    }

    /// Next mode in the preset cycle (`Custom` resets to `Off`).
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::AutoDetect,
            Self::AutoDetect => Self::Ratio235,
            Self::Ratio235 => Self::Ratio169,
            Self::Ratio169 => Self::Ratio43,
            Self::Ratio43 | Self::Custom { .. } => Self::Off,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::AutoDetect => "auto",
            Self::Ratio235 => "2.35:1",
            Self::Ratio169 => "16:9",
            Self::Ratio43 => "4:3",
            Self::Custom { .. } => "custom",
        }
    }

    /// Human-readable label used in menus and OSD feedback.
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::AutoDetect => "Auto",
            Self::Ratio235 => "2.35:1",
            Self::Ratio169 => "16:9",
            Self::Ratio43 => "4:3",
            Self::Custom { .. } => "Custom",
        }
    }
}

impl fmt::Display for VideoCropMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Deinterlacing mode applied via libmpv's `deinterlace` property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeinterlaceMode {
    #[default]
    Off,
    Auto,
    On,
}

impl DeinterlaceMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Auto, Self::On];

    pub fn as_mpv_value(self) -> &'static str {
        match self {
            Self::Off => "no",
            Self::Auto => "auto",
            Self::On => "yes",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Auto => "auto",
            Self::On => "on",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Auto => "Auto",
            Self::On => "On",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::Auto,
            Self::Auto => Self::On,
            Self::On => Self::Off,
        }
    }
}

impl fmt::Display for DeinterlaceMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// HDR-to-SDR tone-mapping algorithm passed to libmpv's `tone-mapping` property.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToneMappingMode {
    #[default]
    Auto,
    Clip,
    Hable,
    Reinhard,
    Bt2390,
    Spline,
}

impl ToneMappingMode {
    pub const ALL: [Self; 6] = [
        Self::Auto,
        Self::Clip,
        Self::Hable,
        Self::Reinhard,
        Self::Bt2390,
        Self::Spline,
    ];

    pub fn as_mpv_value(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Clip => "clip",
            Self::Hable => "hable",
            Self::Reinhard => "reinhard",
            Self::Bt2390 => "bt.2390",
            Self::Spline => "spline",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Clip => "clip",
            Self::Hable => "hable",
            Self::Reinhard => "reinhard",
            Self::Bt2390 => "bt2390",
            Self::Spline => "spline",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Clip => "Clip",
            Self::Hable => "Hable",
            Self::Reinhard => "Reinhard",
            Self::Bt2390 => "BT.2390",
            Self::Spline => "Spline",
        }
    }
}

impl fmt::Display for ToneMappingMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// An available audio output device reported by the playback backend.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AudioDeviceInfo {
    pub name: String,
    pub description: String,
}

/// Audio loudness normalization mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioNormalization {
    #[default]
    Off,
    Dynamic,
    EbuR128,
}

impl AudioNormalization {
    pub const ALL: [Self; 3] = [Self::Off, Self::Dynamic, Self::EbuR128];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Dynamic => "dynamic",
            Self::EbuR128 => "ebu_r128",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Dynamic => "Dynamic",
            Self::EbuR128 => "EBU R128",
        }
    }
}

impl fmt::Display for AudioNormalization {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Video color adjustments mapped to libmpv's brightness/contrast/... properties.
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoAdjustments {
    pub brightness: f64,
    pub contrast: f64,
    pub saturation: f64,
    pub gamma: f64,
    pub hue: f64,
}

impl VideoAdjustments {
    pub fn clamped(mut self) -> Self {
        self.brightness = clamp_video_adjustment(self.brightness);
        self.contrast = clamp_video_adjustment(self.contrast);
        self.saturation = clamp_video_adjustment(self.saturation);
        self.gamma = clamp_video_adjustment(self.gamma);
        self.hue = clamp_video_adjustment(self.hue);
        self
    }

    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }
}

/// Clamp and sanitize a video color adjustment value.
pub fn clamp_video_adjustment(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    value.clamp(MIN_VIDEO_ADJUSTMENT, MAX_VIDEO_ADJUSTMENT)
}

/// Clamp and round an audio delay in seconds (step 0.01 precision).
pub fn clamp_audio_delay(delay_secs: f64) -> f64 {
    if !delay_secs.is_finite() {
        return 0.0;
    }
    let clamped = delay_secs.clamp(MIN_AUDIO_DELAY_SECS, MAX_AUDIO_DELAY_SECS);
    (clamped * 100.0).round() / 100.0
}

/// Built-in ten-band equalizer presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioEqPreset {
    #[default]
    Flat,
    BassBoost,
    Vocal,
    Treble,
    Cinema,
    Rock,
    Classical,
    Electronic,
    Custom,
}

impl AudioEqPreset {
    pub const ALL: [Self; 9] = [
        Self::Flat,
        Self::BassBoost,
        Self::Vocal,
        Self::Treble,
        Self::Cinema,
        Self::Rock,
        Self::Classical,
        Self::Electronic,
        Self::Custom,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Flat => "Flat",
            Self::BassBoost => "Bass Boost",
            Self::Vocal => "Vocal",
            Self::Treble => "Treble",
            Self::Cinema => "Cinema",
            Self::Rock => "Rock",
            Self::Classical => "Classical",
            Self::Electronic => "Electronic",
            Self::Custom => "Custom",
        }
    }

    /// Band gains in dB for the ten ISO bands (31 Hz .. 16 kHz).
    pub fn bands(self) -> Option<[f32; 10]> {
        match self {
            Self::Flat => Some([0.0; 10]),
            Self::BassBoost => Some([5.5, 5.0, 4.0, 2.5, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0]),
            Self::Vocal => Some([-2.0, -1.5, -0.5, 1.0, 3.0, 4.0, 2.5, 1.0, 0.0, -1.0]),
            Self::Treble => Some([-2.0, -1.5, -1.0, -0.5, 0.0, 0.5, 1.5, 3.0, 4.5, 5.5]),
            Self::Cinema => Some([3.0, 2.5, 2.0, 0.5, -1.0, -0.5, 1.5, 2.5, 3.0, 3.5]),
            Self::Rock => Some([4.0, 3.5, 2.5, 1.0, -0.5, -0.5, 0.5, 2.0, 3.0, 3.5]),
            Self::Classical => Some([3.0, 2.5, 1.5, 0.0, -1.0, -0.5, 0.0, 1.5, 2.5, 3.0]),
            Self::Electronic => Some([5.0, 4.5, 3.5, 1.0, -1.0, 0.0, 1.5, 2.5, 3.5, 4.0]),
            Self::Custom => None,
        }
    }
}

fn default_eq_bands() -> [f32; 10] {
    [0.0; 10]
}

/// Interpolate a legacy five-band equalizer curve onto the ten ISO bands.
pub fn migrate_legacy_eq_bands(legacy: &[f32; 5]) -> [f32; 10] {
    let mut out = [0.0f32; 10];
    for (index, freq) in EQ_BAND_FREQS.iter().copied().enumerate() {
        let mut value = legacy[0];
        if freq <= LEGACY_EQ_BAND_FREQS[0] {
            value = legacy[0];
        } else if freq >= *LEGACY_EQ_BAND_FREQS.last().unwrap_or(&14000.0) {
            value = legacy[4];
        } else {
            for pair in LEGACY_EQ_BAND_FREQS.windows(2).enumerate() {
                let (left_freq, right_freq) = (pair.1[0], pair.1[1]);
                if freq >= left_freq && freq <= right_freq {
                    let a = left_freq.ln();
                    let b = right_freq.ln();
                    let t = if (b - a).abs() < 1e-6 {
                        0.0
                    } else {
                        ((freq.ln() - a) / (b - a)).clamp(0.0, 1.0)
                    };
                    let left_gain = legacy[pair.0];
                    let right_gain = legacy[pair.0 + 1];
                    value = left_gain + (right_gain - left_gain) * t;
                    break;
                }
            }
        }
        out[index] = clamp_eq_gain(value);
    }
    out
}

fn deserialize_eq_bands<'de, D>(deserializer: D) -> Result<[f32; 10], D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error as _;
    let values = Vec::<f32>::deserialize(deserializer)?;
    match values.len() {
        10 => {
            let mut bands = [0.0f32; 10];
            bands.copy_from_slice(&values);
            Ok(bands)
        }
        5 => {
            let mut legacy = [0.0f32; 5];
            legacy.copy_from_slice(&values);
            Ok(migrate_legacy_eq_bands(&legacy))
        }
        other => Err(D::Error::invalid_length(
            other,
            &"an equalizer band array with 5 (legacy) or 10 values",
        )),
    }
}

/// Ten-band audio equalizer state (session-scoped).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioEqualizer {
    pub enabled: bool,
    pub preset: AudioEqPreset,
    #[serde(deserialize_with = "deserialize_eq_bands")]
    #[serde(default = "default_eq_bands")]
    pub bands: [f32; 10],
}

impl Default for AudioEqualizer {
    fn default() -> Self {
        Self {
            enabled: false,
            preset: AudioEqPreset::Flat,
            bands: default_eq_bands(),
        }
    }
}

impl AudioEqualizer {
    pub fn clamped(mut self) -> Self {
        for gain in &mut self.bands {
            *gain = clamp_eq_gain(*gain);
        }
        self
    }

    pub fn is_flat(&self) -> bool {
        self.bands.iter().all(|gain| gain.abs() < 1e-4)
    }

    /// Apply a preset's band gains while keeping the enabled flag unless the
    /// caller changes it explicitly.
    pub fn with_preset(mut self, preset: AudioEqPreset) -> Self {
        self.preset = preset;
        if let Some(bands) = preset.bands() {
            self.bands = bands;
        }
        self.clamped()
    }

    /// Update one band gain and switch the preset label to `Custom`.
    pub fn with_band(mut self, band: usize, gain: f32) -> Self {
        if let Some(slot) = self.bands.get_mut(band) {
            *slot = clamp_eq_gain(gain);
            self.preset = AudioEqPreset::Custom;
        }
        self
    }
}

/// Clamp an equalizer band gain into `-12.0..=12.0` dB.
pub fn clamp_eq_gain(gain: f32) -> f32 {
    if !gain.is_finite() {
        return 0.0;
    }
    gain.clamp(EQ_MIN_GAIN_DB, EQ_MAX_GAIN_DB)
}

// --- Audiophile Engine ---

/// ReplayGain loudness adjustment mode (`replaygain` in libmpv).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplayGainMode {
    #[default]
    Off,
    Track,
    Album,
}

impl ReplayGainMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Track, Self::Album];

    pub fn as_mpv_value(self) -> &'static str {
        match self {
            Self::Off => "no",
            Self::Track => "track",
            Self::Album => "album",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Track => "track",
            Self::Album => "album",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Track => "Track",
            Self::Album => "Album",
        }
    }
}

impl fmt::Display for ReplayGainMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Gapless playback preference (`gapless-audio` in libmpv).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GaplessAudioMode {
    Off,
    #[default]
    Weak,
    On,
}

impl GaplessAudioMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Weak, Self::On];

    pub fn as_mpv_value(self) -> &'static str {
        match self {
            Self::Off => "no",
            Self::Weak => "weak",
            Self::On => "yes",
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Weak => "weak",
            Self::On => "on",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Weak => "Weak",
            Self::On => "On",
        }
    }
}

impl fmt::Display for GaplessAudioMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Audio channel layout / downmix mode applied via `@lumina_mix`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioChannelMix {
    #[default]
    Auto,
    StereoDownmix,
    Mono,
    NightMode,
}

impl AudioChannelMix {
    pub const ALL: [Self; 4] = [Self::Auto, Self::StereoDownmix, Self::Mono, Self::NightMode];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::StereoDownmix => "stereo_downmix",
            Self::Mono => "mono",
            Self::NightMode => "night_mode",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::StereoDownmix => "Stereo Downmix",
            Self::Mono => "Mono",
            Self::NightMode => "Night Mode",
        }
    }
}

impl fmt::Display for AudioChannelMix {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// User-defined ten-band equalizer preset stored under `[[audio.eq_presets]]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CustomEqPreset {
    pub name: String,
    #[serde(deserialize_with = "deserialize_eq_bands")]
    #[serde(default = "default_eq_bands")]
    pub bands: [f32; 10],
}

impl Default for CustomEqPreset {
    fn default() -> Self {
        Self {
            name: String::new(),
            bands: default_eq_bands(),
        }
    }
}

impl CustomEqPreset {
    pub fn clamped(mut self) -> Self {
        self.name = self.name.trim().to_string();
        for gain in &mut self.bands {
            *gain = clamp_eq_gain(*gain);
        }
        self
    }
}

/// Clamp ReplayGain preamp into `-12.0..=12.0` dB.
pub fn clamp_replaygain_preamp_db(preamp_db: f32) -> f32 {
    if !preamp_db.is_finite() {
        return 0.0;
    }
    let clamped = preamp_db.clamp(MIN_REPLAYGAIN_PREAMP_DB, MAX_REPLAYGAIN_PREAMP_DB);
    (clamped * 10.0).round() / 10.0
}

/// Clamp crossfade duration into `0.0..=12.0` seconds.
pub fn clamp_crossfade_secs(secs: f32) -> f32 {
    if !secs.is_finite() {
        return 0.0;
    }
    let clamped = secs.clamp(0.0, MAX_CROSSFADE_SECS);
    (clamped * 10.0).round() / 10.0
}

/// Metadata reported once a media file has been loaded.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MediaMetadata {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub duration_secs: f64,
    pub has_video: bool,
    pub has_audio: bool,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub video_codec: Option<String>,
    pub audio_codec: Option<String>,
}

/// Diagnostics for the `I` stats overlay and the title bar hardware badge.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct MediaStats {
    pub video_codec: String,
    pub video_width: u32,
    pub video_height: u32,
    pub pixel_format: String,
    pub hwdec_current: String,
    pub fps: f64,
    pub container_fps: Option<f64>,
    pub dropped_frames: u64,
    pub audio_codec: String,
    pub audio_sample_rate: u32,
    pub audio_channels: u32,
    pub audio_bitrate: Option<u64>,
    pub video_bitrate: Option<u64>,
    pub renderer: String,
    #[serde(default)]
    pub color_primaries: String,
    #[serde(default)]
    pub color_transfer: String,
    #[serde(default)]
    pub audio_device: String,
    #[serde(default)]
    pub cache_duration_secs: Option<f64>,
    #[serde(default)]
    pub file_format: String,
    #[serde(default)]
    pub file_size: Option<u64>,
}

/// Commands sent from the core/UI thread to a [`PlaybackBackend`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PlaybackCommand {
    Load {
        source: MediaSource,
        start_position_secs: Option<f64>,
    },
    Play,
    Pause,
    TogglePause,
    Stop,
    SeekAbsolute(f64),
    SeekRelative(f64),
    /// Volume in percent, `0.0..=150.0`.
    SetVolume(f64),
    SetMute(bool),
    /// Speed in `0.25..=4.0`.
    SetSpeed(f64),
    SetAudioTrack(Option<i64>),
    SetSubtitleTrack(Option<i64>),
    /// Bilingual secondary subtitle (`secondary-sid` in libmpv).
    SetSecondarySubtitleTrack(Option<i64>),
    AddExternalSubtitle(PathBuf),
    SetSubtitleDelay(f64),
    UpdateSubtitleStyle(SubtitleConfig),
    SetHwDecMode(HwDecMode),
    ResizeViewport {
        width: u32,
        height: u32,
    },
    SeekChapter(usize),
    SetAbLoop {
        a: Option<f64>,
        b: Option<f64>,
    },
    TakeScreenshot {
        path: PathBuf,
        mode: ScreenshotMode,
    },
    FrameStepForward,
    FrameStepBackward,
    SetVideoTransform(VideoTransform),
    SetVideoAdjustments(VideoAdjustments),
    SetDeinterlace(DeinterlaceMode),
    SetToneMapping(ToneMappingMode),
    SetAudioDelay(f64),
    SetAudioEqualizer(AudioEqualizer),
    SetAudioDevice(String),
    RefreshAudioDevices,
    SetAudioNormalization(AudioNormalization),
    /// Live-apply streaming, proxy, header, yt-dlp and cache preferences.
    UpdateNetworkConfig(NetworkConfig),
    /// Toggle libmpv's debanding filter.
    SetDeband(bool),
    /// Toggle motion interpolation (`video-sync` + `tscale`).
    SetInterpolation(bool),
    /// Replace the active GLSL shader stack.
    SetGlslShaders(Vec<PathBuf>),
    /// Show or hide subtitles (`sub-visibility`).
    SetSubtitleVisibility(bool),
    /// Step to the previous (`-1`) or next (`1`) subtitle cue.
    SeekSubtitle(i32),
    /// Update preferred audio/subtitle language lists (`alang` / `slang`).
    SetPreferredLanguages {
        audio: String,
        subtitle: String,
    },
    // --- Audiophile Engine ---
    /// Configure ReplayGain mode (`replaygain`) and preamp (`replaygain-preamp`).
    SetReplayGain {
        mode: ReplayGainMode,
        preamp_db: f32,
    },
    /// Configure gapless audio handling (`gapless-audio`).
    SetGaplessAudio(GaplessAudioMode),
    /// Configure the channel mix / night mode filter (`@lumina_mix`).
    SetAudioChannelMix(AudioChannelMix),
    /// Internal crossfade gain multiplier (`0.0..=1.0`) applied by the backend
    /// to audio output gain.
    SetCrossfadeGain(f32),
    /// Enable or disable the auxiliary PCM decoder used by the audio
    /// visualizer. Disabled when the visualizer is off.
    SetVisualizerEnabled(bool),
    // --- Subtitle Study Tools ---
    /// Override the subtitle text codepage and reload external subtitles live.
    SetSubtitleCodepage(String),
    // --- Video Crop, Export & Danmaku ---
    /// Apply or clear the labeled `@lumina_crop` video filter.
    SetVideoCrop(VideoCropMode),
}

/// Events produced by a [`PlaybackBackend`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum PlaybackEvent {
    StateChanged(PlaybackStatus),
    PositionChanged {
        position: f64,
        duration: f64,
    },
    MediaLoaded(MediaMetadata),
    /// Live metadata changed mid-stream (for example ICY radio tags).
    ///
    /// `None` fields explicitly clear stale values; `title` only replaces the
    /// displayed title when it carries a non-empty value.
    MetadataUpdated {
        title: Option<String>,
        artist: Option<String>,
        album: Option<String>,
    },
    TracksUpdated {
        audio: Vec<TrackInfo>,
        subtitle: Vec<TrackInfo>,
    },
    StatsUpdated(MediaStats),
    VolumeChanged {
        volume: f64,
        muted: bool,
    },
    SpeedChanged(f64),
    BufferingChanged {
        buffering: bool,
        percent: Option<u8>,
    },
    EndOfFile {
        reason: EofReason,
    },
    ChaptersUpdated(Vec<ChapterInfo>),
    CurrentChapterChanged(Option<usize>),
    ScreenshotSaved(PathBuf),
    ScreenshotFailed(String),
    AudioDevicesUpdated {
        devices: Vec<AudioDeviceInfo>,
        active: String,
    },
    Warning(String),
    Error(String),
    /// A backend that sequences its event stream emits this after accepting a
    /// `Load` command; events published afterwards belong to the new load.
    LoadStarted {
        source: MediaSource,
    },
    /// Emitted after a `Stop` command has reset the backend; earlier queued
    /// events may still belong to the stopped media.
    StopApplied,
    /// Live subtitle cue reported for the currently active text subtitle.
    /// All fields are `None` when no subtitle cue is active.
    ActiveSubtitleCueChanged {
        text: Option<String>,
        start_secs: Option<f64>,
        end_secs: Option<f64>,
    },
    /// Runtime capability declaration changed (for example a backend refresh).
    CapabilitiesChanged(PlaybackCapabilities),
}

/// Abstract playback backend implemented by libmpv (desktop), AVPlayer
/// (HarmonyOS NEXT), or any other native engine.
pub trait PlaybackBackend: Send + 'static {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError>;
    fn subscribe_events(&self) -> Receiver<PlaybackEvent>;
    fn shutdown(&self);
    /// True when the backend frames `Load`/`Stop` transitions with
    /// [`PlaybackEvent::LoadStarted`] and [`PlaybackEvent::StopApplied`].
    fn sequences_events(&self) -> bool {
        false
    }
    /// Hardware decoding modes this backend currently supports.
    ///
    /// Backends without a runtime probe keep the conservative default; the
    /// planner and UI may use this to filter explicit decoder choices.
    fn hwdec_capabilities(&self) -> HwDecCapabilities {
        HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::Off],
        }
    }
    /// Feature, hwdec, volume and speed capabilities declared by this backend.
    ///
    /// Backends that do not override this get the full GPU-capable desktop
    /// libmpv capability set paired with their reported hardware-decoding
    /// modes. Software-rendered backends should override this and return
    /// [`PlaybackCapabilities::desktop_software`] or
    /// [`PlaybackCapabilities::desktop_full`]`.without_gpu_only()` so
    /// GPU-only features are not advertised.
    fn capabilities(&self) -> PlaybackCapabilities {
        PlaybackCapabilities::desktop_full(self.hwdec_capabilities())
    }
}

/// Errors surfaced by `lumina-core`.
#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("playback backend error: {0}")]
    Backend(String),
    #[error("storage error: {0}")]
    Storage(#[from] rusqlite::Error),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("config error: {0}")]
    Config(String),
    #[error("metadata error: {0}")]
    Metadata(String),
    #[error("invalid input: {0}")]
    InvalidInput(String),
    #[error("unsupported backend feature: {0}")]
    UnsupportedFeature(BackendFeature),
}

/// Clamp a speed into the supported range, rounding to two decimals.
pub fn clamp_speed(speed: f64) -> f64 {
    if !speed.is_finite() {
        return 1.0;
    }
    let clamped = speed.clamp(MIN_SPEED, MAX_SPEED);
    (clamped * 100.0).round() / 100.0
}

/// Clamp a volume percentage into `0.0..=150.0`.
pub fn clamp_volume(volume: f64) -> f64 {
    if !volume.is_finite() {
        return 100.0;
    }
    volume.clamp(MIN_VOLUME, MAX_VOLUME)
}

/// Convert a duration in seconds into `M:SS` or `H:MM:SS`.
pub fn format_duration(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "0:00".to_string();
    }
    let total = secs.floor() as u64;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}")
    } else {
        format!("{minutes}:{seconds:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(unix)]
    #[test]
    fn local_file_uri_escapes_reserved_and_non_utf8_bytes() {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::OsStr::from_bytes(b"/tmp/A #1%20?\xff.mkv");
        assert_eq!(
            MediaSource::LocalPath(path.into()).file_uri().as_deref(),
            Some("file:///tmp/A%20%231%2520%3F%FF.mkv")
        );
    }

    #[test]
    fn media_source_storage_round_trip() {
        let path = MediaSource::LocalPath(PathBuf::from("/tmp/movie.mkv"));
        let key = path.storage_uri();
        assert!(key.ends_with("/tmp/movie.mkv"));
        let restored = MediaSource::from_storage_uri(&key);
        assert!(matches!(restored, MediaSource::LocalPath(_)));

        let uri = MediaSource::Uri("https://example.com/live.m3u8".into());
        assert_eq!(uri.storage_uri(), "https://example.com/live.m3u8");
        assert_eq!(
            MediaSource::from_storage_uri(&uri.storage_uri()),
            MediaSource::Uri("https://example.com/live.m3u8".into())
        );
        assert_eq!(
            MediaSource::FileDescriptor {
                fd: 7,
                display_name: "clip.mp4".into()
            }
            .storage_uri(),
            "fd://clip.mp4"
        );
    }

    #[test]
    fn from_storage_uri_requires_a_valid_scheme_prefix() {
        for local in [
            "/tmp/a://b.mp3",
            "/media/foo/bar://baz.mkv",
            "relative/a://b.mp3",
            "1abc://not-a-scheme",
            "abc_def://not-a-scheme",
            "://missing-scheme",
            "file:/single-slash",
        ] {
            assert_eq!(
                MediaSource::from_storage_uri(local),
                MediaSource::LocalPath(PathBuf::from(local)),
                "{local} should restore as a local path"
            );
        }
        for uri in [
            "https://example.com/live.m3u8",
            "http://127.0.0.1:8080/stream",
            "file:///tmp/movie.mkv",
            "fd://clip.mp4",
            "a+b-c.d://host/path",
        ] {
            assert_eq!(
                MediaSource::from_storage_uri(uri),
                MediaSource::Uri(uri.to_string()),
                "{uri} should restore as a URI"
            );
        }
    }

    #[test]
    fn media_source_display_names() {
        assert_eq!(
            MediaSource::LocalPath(PathBuf::from("/home/u/Videos/demo.mp4")).display_name(),
            "demo.mp4"
        );
        assert_eq!(
            MediaSource::Uri("https://example.com/a/b/stream.m3u8?x=1".into()).display_name(),
            "stream.m3u8?x=1"
        );
        assert_eq!(
            MediaSource::FileDescriptor {
                fd: 3,
                display_name: "ohos-video".into()
            }
            .display_name(),
            "ohos-video"
        );
    }

    #[test]
    fn hwdec_mode_maps_to_mpv_values() {
        assert_eq!(HwDecMode::AutoSafe.as_mpv_value(), "auto-safe");
        assert_eq!(HwDecMode::VaApi.as_mpv_value(), "vaapi-copy");
        assert_eq!(HwDecMode::NvDec.as_mpv_value(), "nvdec-copy");
        assert_eq!(HwDecMode::Vulkan.as_mpv_value(), "vulkan-copy");
        assert_eq!(HwDecMode::VideoToolbox.as_mpv_value(), "videotoolbox-copy");
        assert_eq!(HwDecMode::D3d11va.as_mpv_value(), "d3d11va-copy");
        assert_eq!(HwDecMode::Off.as_mpv_value(), "no");
        assert_eq!(HwDecMode::VideoToolbox.as_str(), "videotoolbox");
        assert_eq!(HwDecMode::VideoToolbox.badge_label(), "VT");
        assert_eq!(HwDecMode::D3d11va.as_str(), "d3d11va");
        assert_eq!(HwDecMode::D3d11va.badge_label(), "D3D11");
        assert!(HwDecMode::ALL.contains(&HwDecMode::VideoToolbox));
        assert!(HwDecMode::ALL.contains(&HwDecMode::D3d11va));
        assert_eq!(HwDecMode::ALL.len(), 7);
        assert_eq!(
            HwDecMode::ALL[HwDecMode::ALL.len() - 2],
            HwDecMode::D3d11va,
            "D3d11va sorts before Off in canonical menu order"
        );
        for mode in HwDecMode::ALL {
            assert_eq!(mode.to_string().parse::<HwDecMode>().unwrap(), mode);
            let json = serde_json::to_string(&mode).unwrap();
            assert_eq!(serde_json::from_str::<HwDecMode>(&json).unwrap(), mode);
        }
        assert_eq!("va-api".parse::<HwDecMode>().unwrap(), HwDecMode::VaApi);
        assert_eq!("NVDEC".parse::<HwDecMode>().unwrap(), HwDecMode::NvDec);
        assert_eq!("software".parse::<HwDecMode>().unwrap(), HwDecMode::Off);
        for alias in [
            "videotoolbox",
            "videotoolbox-copy",
            "vt",
            "vtb",
            "h264_videotoolbox",
            "VideoToolbox",
            "H264_VIDEOTOOLBOX",
        ] {
            assert_eq!(alias.parse::<HwDecMode>().unwrap(), HwDecMode::VideoToolbox);
        }
        for alias in [
            "d3d11va",
            "d3d11va-copy",
            "d3d11va_copy",
            "d3d11",
            "d3d11-va",
            "D3D11VA",
            "D3D11_VA",
        ] {
            assert_eq!(alias.parse::<HwDecMode>().unwrap(), HwDecMode::D3d11va);
        }
        assert!("bogus".parse::<HwDecMode>().is_err());
    }

    #[test]
    fn default_hwdec_capabilities_are_auto_safe_and_off() {
        struct MinimalBackend;

        impl PlaybackBackend for MinimalBackend {
            fn send_command(&self, _cmd: PlaybackCommand) -> Result<(), CoreError> {
                Ok(())
            }

            fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
                let (_tx, rx) = crossbeam_channel::unbounded();
                rx
            }

            fn shutdown(&self) {}
        }

        let capabilities = MinimalBackend.hwdec_capabilities();
        assert_eq!(
            capabilities.modes,
            vec![HwDecMode::AutoSafe, HwDecMode::Off]
        );
        assert_eq!(HwDecCapabilities::default().modes, Vec::<HwDecMode>::new());
        assert_eq!(
            MinimalBackend.capabilities(),
            PlaybackCapabilities::desktop_full(capabilities)
        );
    }

    #[test]
    fn desktop_full_capabilities_are_default_and_cover_all_features() {
        let capabilities = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
        assert_eq!(capabilities, PlaybackCapabilities::default());
        assert_eq!(capabilities.features, BackendFeature::ALL.to_vec());
        assert_eq!(capabilities.volume_min, MIN_VOLUME);
        assert_eq!(capabilities.volume_max, MAX_VOLUME);
        assert_eq!(
            capabilities.speed_range,
            SpeedRange {
                min: MIN_SPEED,
                max: MAX_SPEED,
            }
        );
        assert_eq!(capabilities.revision, 0);
        let unique: std::collections::HashSet<_> = BackendFeature::ALL.into_iter().collect();
        assert_eq!(unique.len(), BackendFeature::ALL.len());
        for feature in BackendFeature::ALL {
            assert!(capabilities.supports(feature));
            assert_eq!(feature.to_string(), feature.as_str());
            assert_eq!(
                serde_json::to_value(feature).unwrap(),
                serde_json::Value::String(feature.as_str().to_string())
            );
        }
    }

    #[test]
    fn gpu_only_features_are_classified_and_cover_the_software_renderer_gap() {
        use std::collections::HashSet;
        let classified = BackendFeature::GPU_ONLY;
        let unique: HashSet<_> = classified.into_iter().collect();
        assert_eq!(unique.len(), classified.len());
        for feature in classified {
            assert!(feature.is_gpu_only(), "{feature} must be GPU-only");
            assert!(BackendFeature::ALL.contains(&feature));
        }
        let from_all: Vec<_> = BackendFeature::ALL
            .into_iter()
            .filter(|feature| feature.is_gpu_only())
            .collect();
        assert_eq!(from_all, classified.to_vec());
        assert_eq!(
            classified.to_vec(),
            vec![
                BackendFeature::ToneMapping,
                BackendFeature::Deband,
                BackendFeature::Interpolation,
                BackendFeature::GlslShaders,
                BackendFeature::Visualizer,
            ]
        );
        for feature in [
            BackendFeature::VideoTransform,
            BackendFeature::VideoCrop,
            BackendFeature::VideoAdjustments,
            BackendFeature::Deinterlace,
            BackendFeature::SubtitleStyle,
            BackendFeature::AudioEqualizer,
            BackendFeature::LocalPathSource,
            BackendFeature::Screenshot,
        ] {
            assert!(!feature.is_gpu_only(), "{feature} is software-renderable");
        }
    }

    #[test]
    fn desktop_software_omits_gpu_only_features_and_preserves_desktop_full() {
        let hwdec = HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::D3d11va, HwDecMode::Off],
        };
        let full = PlaybackCapabilities::desktop_full(hwdec.clone());
        let software = PlaybackCapabilities::desktop_software(hwdec.clone());
        assert_eq!(full.features, BackendFeature::ALL.to_vec());
        for feature in BackendFeature::ALL {
            assert!(full.supports(feature), "desktop_full keeps {feature}");
            assert_eq!(
                software.supports(feature),
                !feature.is_gpu_only(),
                "desktop_full vs software mismatch for {feature}"
            );
        }
        for feature in BackendFeature::GPU_ONLY {
            assert!(!software.supports(feature), "{feature} omitted on software");
        }
        assert_eq!(software.hwdec, hwdec);
        assert_eq!(software.volume_min, full.volume_min);
        assert_eq!(software.volume_max, full.volume_max);
        assert_eq!(software.speed_range, full.speed_range);
        assert_eq!(software.revision, full.revision);
        assert_eq!(software, full.without_gpu_only());

        // Backward-compatible JSON round-trip for the reduced capability set.
        let json = serde_json::to_string(&software).unwrap();
        assert_eq!(
            serde_json::from_str::<PlaybackCapabilities>(&json).unwrap(),
            software
        );
        // Default stays the full GPU-capable desktop baseline.
        assert_eq!(
            PlaybackCapabilities::default(),
            PlaybackCapabilities::desktop_full(HwDecCapabilities::default())
        );
    }

    #[test]
    fn without_gpu_only_strips_only_gpu_features_from_partial_sets() {
        let partial = PlaybackCapabilities {
            features: vec![
                BackendFeature::LocalPathSource,
                BackendFeature::ToneMapping,
                BackendFeature::Deband,
                BackendFeature::Screenshot,
                BackendFeature::Visualizer,
            ],
            ..PlaybackCapabilities::default()
        };
        let stripped = partial.without_gpu_only();
        assert_eq!(
            stripped.features,
            vec![BackendFeature::LocalPathSource, BackendFeature::Screenshot,]
        );
    }

    #[test]
    fn source_capability_helpers_match_declared_features() {
        let local_only = PlaybackCapabilities {
            features: vec![BackendFeature::LocalPathSource],
            ..PlaybackCapabilities::default()
        };
        assert_eq!(
            PlaybackCapabilities::source_feature(&MediaSource::LocalPath(PathBuf::from(
                "/tmp/a.mkv"
            ))),
            BackendFeature::LocalPathSource
        );
        assert_eq!(
            PlaybackCapabilities::source_feature(&MediaSource::Uri("file:///tmp/a.mkv".into())),
            BackendFeature::LocalPathSource
        );
        assert_eq!(
            PlaybackCapabilities::source_feature(&MediaSource::Uri(
                "https://example.com/a.m3u8".into()
            )),
            BackendFeature::NetworkUriSource
        );
        assert_eq!(
            PlaybackCapabilities::source_feature(&MediaSource::FileDescriptor {
                fd: 1,
                display_name: "a.mkv".into(),
            }),
            BackendFeature::FileDescriptorSource
        );
        assert!(local_only.supports_source(&MediaSource::LocalPath(PathBuf::from("/tmp/a.mkv"))));
        assert!(local_only.supports_source(&MediaSource::Uri("file:///tmp/a.mkv".into())));
        assert!(
            !local_only.supports_source(&MediaSource::Uri("https://example.com/a.m3u8".into()))
        );
        assert!(!local_only.supports_source(&MediaSource::FileDescriptor {
            fd: 1,
            display_name: "a.mkv".into(),
        }));
    }

    #[test]
    fn command_required_features_and_full_support() {
        let full = PlaybackCapabilities::default();
        let cases = [
            (
                PlaybackCommand::Load {
                    source: MediaSource::LocalPath(PathBuf::from("/tmp/a.mkv")),
                    start_position_secs: None,
                },
                Some(BackendFeature::LocalPathSource),
            ),
            (
                PlaybackCommand::Load {
                    source: MediaSource::Uri("https://example.com/a.m3u8".into()),
                    start_position_secs: None,
                },
                Some(BackendFeature::NetworkUriSource),
            ),
            (
                PlaybackCommand::Load {
                    source: MediaSource::FileDescriptor {
                        fd: 4,
                        display_name: "a.mkv".into(),
                    },
                    start_position_secs: None,
                },
                Some(BackendFeature::FileDescriptorSource),
            ),
            (PlaybackCommand::Play, None),
            (PlaybackCommand::Pause, None),
            (PlaybackCommand::TogglePause, None),
            (PlaybackCommand::Stop, None),
            (PlaybackCommand::SeekAbsolute(1.0), None),
            (PlaybackCommand::SeekRelative(1.0), None),
            (
                PlaybackCommand::SetVolume(120.0),
                Some(BackendFeature::VolumeBoost),
            ),
            (PlaybackCommand::SetVolume(100.0), None),
            (PlaybackCommand::SetMute(true), None),
            (PlaybackCommand::SetSpeed(1.25), None),
            (
                PlaybackCommand::SetAudioTrack(Some(1)),
                Some(BackendFeature::AudioTrackSelection),
            ),
            (
                PlaybackCommand::SetSubtitleTrack(Some(1)),
                Some(BackendFeature::SubtitleTrackSelection),
            ),
            (
                PlaybackCommand::SetSecondarySubtitleTrack(Some(1)),
                Some(BackendFeature::SecondarySubtitle),
            ),
            (
                PlaybackCommand::AddExternalSubtitle(PathBuf::from("/tmp/a.srt")),
                Some(BackendFeature::ExternalSubtitles),
            ),
            (
                PlaybackCommand::SetSubtitleDelay(0.5),
                Some(BackendFeature::SubtitleDelay),
            ),
            (
                PlaybackCommand::UpdateSubtitleStyle(SubtitleConfig::default()),
                Some(BackendFeature::SubtitleStyle),
            ),
            (PlaybackCommand::SetHwDecMode(HwDecMode::Off), None),
            (
                PlaybackCommand::ResizeViewport {
                    width: 640,
                    height: 360,
                },
                None,
            ),
            (
                PlaybackCommand::SeekChapter(0),
                Some(BackendFeature::Chapters),
            ),
            (
                PlaybackCommand::SetAbLoop { a: None, b: None },
                Some(BackendFeature::AbLoop),
            ),
            (
                PlaybackCommand::TakeScreenshot {
                    path: PathBuf::from("/tmp/a.png"),
                    mode: ScreenshotMode::default(),
                },
                Some(BackendFeature::Screenshot),
            ),
            (
                PlaybackCommand::FrameStepForward,
                Some(BackendFeature::FrameStep),
            ),
            (
                PlaybackCommand::FrameStepBackward,
                Some(BackendFeature::FrameStep),
            ),
            (
                PlaybackCommand::SetVideoTransform(VideoTransform::default()),
                Some(BackendFeature::VideoTransform),
            ),
            (
                PlaybackCommand::SetVideoAdjustments(VideoAdjustments::default()),
                Some(BackendFeature::VideoAdjustments),
            ),
            (
                PlaybackCommand::SetDeinterlace(DeinterlaceMode::default()),
                Some(BackendFeature::Deinterlace),
            ),
            (
                PlaybackCommand::SetToneMapping(ToneMappingMode::default()),
                Some(BackendFeature::ToneMapping),
            ),
            (
                PlaybackCommand::SetAudioDelay(0.1),
                Some(BackendFeature::AudioDelay),
            ),
            (
                PlaybackCommand::SetAudioEqualizer(AudioEqualizer::default()),
                Some(BackendFeature::AudioEqualizer),
            ),
            (
                PlaybackCommand::SetAudioDevice("default".into()),
                Some(BackendFeature::AudioDevices),
            ),
            (
                PlaybackCommand::RefreshAudioDevices,
                Some(BackendFeature::AudioDevices),
            ),
            (
                PlaybackCommand::SetAudioNormalization(AudioNormalization::default()),
                Some(BackendFeature::AudioNormalization),
            ),
            (
                PlaybackCommand::UpdateNetworkConfig(NetworkConfig::default()),
                Some(BackendFeature::NetworkConfig),
            ),
            (
                PlaybackCommand::SetDeband(true),
                Some(BackendFeature::Deband),
            ),
            (
                PlaybackCommand::SetInterpolation(true),
                Some(BackendFeature::Interpolation),
            ),
            (
                PlaybackCommand::SetGlslShaders(Vec::new()),
                Some(BackendFeature::GlslShaders),
            ),
            (
                PlaybackCommand::SetSubtitleVisibility(true),
                Some(BackendFeature::SubtitleVisibility),
            ),
            (
                PlaybackCommand::SeekSubtitle(1),
                Some(BackendFeature::SubtitleCueSeek),
            ),
            (
                PlaybackCommand::SetPreferredLanguages {
                    audio: "eng".into(),
                    subtitle: "eng".into(),
                },
                Some(BackendFeature::PreferredLanguages),
            ),
            (
                PlaybackCommand::SetReplayGain {
                    mode: ReplayGainMode::default(),
                    preamp_db: 0.0,
                },
                Some(BackendFeature::ReplayGain),
            ),
            (
                PlaybackCommand::SetGaplessAudio(GaplessAudioMode::default()),
                Some(BackendFeature::GaplessAudio),
            ),
            (
                PlaybackCommand::SetAudioChannelMix(AudioChannelMix::default()),
                Some(BackendFeature::AudioChannelMix),
            ),
            (
                PlaybackCommand::SetCrossfadeGain(0.5),
                Some(BackendFeature::CrossfadeGain),
            ),
            (
                PlaybackCommand::SetVisualizerEnabled(true),
                Some(BackendFeature::Visualizer),
            ),
            (
                PlaybackCommand::SetSubtitleCodepage("auto".into()),
                Some(BackendFeature::SubtitleCodepage),
            ),
            (
                PlaybackCommand::SetVideoCrop(VideoCropMode::default()),
                Some(BackendFeature::VideoCrop),
            ),
        ];
        for (command, expected) in cases {
            assert_eq!(
                command.required_feature(),
                expected,
                "unexpected feature mapping for {command:?}"
            );
            assert!(
                full.supports_command(&command),
                "desktop_full should support {command:?}"
            );
        }
    }

    #[test]
    fn restricted_capabilities_gate_commands_and_ranges() {
        let capabilities = PlaybackCapabilities {
            features: vec![
                BackendFeature::LocalPathSource,
                BackendFeature::NetworkUriSource,
                BackendFeature::Screenshot,
            ],
            hwdec: HwDecCapabilities {
                modes: vec![HwDecMode::AutoSafe, HwDecMode::Off],
            },
            volume_min: 0.0,
            volume_max: 100.0,
            speed_range: SpeedRange { min: 0.5, max: 2.0 },
            revision: 3,
        };
        assert!(capabilities.supports_command(&PlaybackCommand::SetVolume(100.0)));
        assert!(!capabilities.supports_command(&PlaybackCommand::SetVolume(100.1)));
        assert!(!capabilities.supports_command(&PlaybackCommand::SetVolume(-1.0)));
        assert!(capabilities.supports_command(&PlaybackCommand::SetSpeed(0.5)));
        assert!(!capabilities.supports_command(&PlaybackCommand::SetSpeed(0.49)));
        assert!(!capabilities.supports_command(&PlaybackCommand::SetSpeed(2.01)));
        assert!(capabilities.supports_command(&PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe)));
        assert!(!capabilities.supports_command(&PlaybackCommand::SetHwDecMode(HwDecMode::VaApi)));
        assert!(capabilities.supports_command(&PlaybackCommand::Load {
            source: MediaSource::LocalPath(PathBuf::from("/tmp/a.mkv")),
            start_position_secs: None,
        }));
        assert!(capabilities.supports_command(&PlaybackCommand::Load {
            source: MediaSource::Uri("https://example.com/a.m3u8".into()),
            start_position_secs: None,
        }));
        assert!(!capabilities.supports_command(&PlaybackCommand::Load {
            source: MediaSource::FileDescriptor {
                fd: 1,
                display_name: "a".into(),
            },
            start_position_secs: None,
        }));
        assert!(!capabilities.supports_command(&PlaybackCommand::SetGlslShaders(Vec::new())));
        assert!(!capabilities.supports_command(&PlaybackCommand::SetAudioTrack(Some(1))));
        assert!(capabilities.supports_command(&PlaybackCommand::Play));
        assert_eq!(capabilities.clamp_volume(140.0), 100.0);
        assert_eq!(capabilities.clamp_volume(f64::NAN), 100.0);
        assert_eq!(capabilities.clamp_speed(3.0), 2.0);
        assert_eq!(capabilities.clamp_speed(0.1), 0.5);

        let no_boost = PlaybackCapabilities {
            features: BackendFeature::ALL
                .into_iter()
                .filter(|feature| *feature != BackendFeature::VolumeBoost)
                .collect(),
            ..PlaybackCapabilities::desktop_full(HwDecCapabilities::default())
        };
        assert!(!no_boost.supports_command(&PlaybackCommand::SetVolume(120.0)));
        assert!(no_boost.supports_command(&PlaybackCommand::SetVolume(100.0)));
    }

    #[test]
    fn playback_capabilities_and_event_serde_round_trip() {
        let capabilities = PlaybackCapabilities {
            features: vec![
                BackendFeature::LocalPathSource,
                BackendFeature::VolumeBoost,
                BackendFeature::Screenshot,
            ],
            hwdec: HwDecCapabilities {
                modes: vec![HwDecMode::AutoSafe, HwDecMode::Off],
            },
            volume_min: 0.0,
            volume_max: 150.0,
            speed_range: SpeedRange {
                min: 0.25,
                max: 4.0,
            },
            revision: 7,
        };
        let json = serde_json::to_string(&capabilities).unwrap();
        assert_eq!(
            serde_json::from_str::<PlaybackCapabilities>(&json).unwrap(),
            capabilities
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["features"][0], "local_path_source");
        assert_eq!(value["hwdec"]["modes"][0], "auto-safe");
        assert_eq!(value["revision"], 7);

        let minimal: PlaybackCapabilities = serde_json::from_str(
            r#"{"features":["screenshot"],"volume_min":0.0,"volume_max":100.0,"speed_range":{"min":0.5,"max":2.0}}"#,
        )
        .unwrap();
        assert_eq!(minimal.revision, 0);
        assert!(minimal.hwdec.is_empty());

        let event = PlaybackEvent::CapabilitiesChanged(capabilities);
        let json = serde_json::to_string(&event).unwrap();
        assert_eq!(serde_json::from_str::<PlaybackEvent>(&json).unwrap(), event);

        let err = CoreError::UnsupportedFeature(BackendFeature::GlslShaders);
        assert_eq!(err.to_string(), "unsupported backend feature: glsl_shaders");
    }

    #[test]
    fn hwdec_capabilities_filter_order_and_resolve_unsupported_modes() {
        let macos = HwDecCapabilities {
            modes: vec![HwDecMode::Off, HwDecMode::VideoToolbox, HwDecMode::AutoSafe],
        };
        // Menu order follows HwDecMode::ALL, not backend report order.
        assert_eq!(
            macos.effective_modes(),
            vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off]
        );
        assert!(macos.supports(HwDecMode::VideoToolbox));
        assert!(!macos.supports(HwDecMode::VaApi));
        assert_eq!(macos.resolve(HwDecMode::VaApi), HwDecMode::AutoSafe);
        assert_eq!(macos.resolve(HwDecMode::NvDec), HwDecMode::AutoSafe);
        assert_eq!(macos.resolve(HwDecMode::Vulkan), HwDecMode::AutoSafe);
        assert_eq!(macos.resolve(HwDecMode::Off), HwDecMode::Off);

        let empty = HwDecCapabilities::default();
        assert!(empty.is_empty());
        assert_eq!(empty.effective_modes(), HwDecMode::ALL.to_vec());
        assert_eq!(empty.resolve(HwDecMode::NvDec), HwDecMode::NvDec);

        let without_auto_safe = HwDecCapabilities {
            modes: vec![HwDecMode::Off, HwDecMode::VideoToolbox],
        };
        assert_eq!(
            without_auto_safe.effective_modes(),
            vec![HwDecMode::VideoToolbox, HwDecMode::Off]
        );
        assert_eq!(
            without_auto_safe.resolve(HwDecMode::VaApi),
            HwDecMode::VideoToolbox
        );
    }

    #[test]
    fn speed_and_volume_clamping() {
        assert_eq!(clamp_speed(0.01), MIN_SPEED);
        assert_eq!(clamp_speed(10.0), MAX_SPEED);
        assert_eq!(clamp_speed(1.333), 1.33);
        assert_eq!(clamp_speed(f64::NAN), 1.0);
        assert_eq!(clamp_volume(-20.0), 0.0);
        assert_eq!(clamp_volume(300.0), 150.0);
        assert_eq!(clamp_volume(42.0), 42.0);
        assert_eq!(clamp_volume(f64::INFINITY), 100.0);
    }

    #[test]
    fn duration_formatting() {
        assert_eq!(format_duration(0.0), "0:00");
        assert_eq!(format_duration(65.2), "1:05");
        assert_eq!(format_duration(3661.0), "1:01:01");
        assert_eq!(format_duration(-3.0), "0:00");
        assert_eq!(format_duration(f64::NAN), "0:00");
    }

    #[test]
    fn track_labels() {
        let track = TrackInfo {
            id: 1,
            track_type: TrackType::Subtitle,
            title: Some("English".into()),
            lang: Some("eng".into()),
            codec: Some("subrip".into()),
            selected: false,
            external: true,
            external_filename: None,
            default: false,
        };
        let info = track.label_info();
        assert_eq!(info.parts, vec!["English", "eng"]);
        assert_eq!(info.id, 1);
        assert!(info.external);
        let plain = TrackInfo {
            id: 2,
            track_type: TrackType::Audio,
            title: None,
            lang: None,
            codec: None,
            selected: false,
            external: false,
            external_filename: None,
            default: false,
        };
        assert!(plain.label_parts().is_empty());
        assert_eq!(
            plain.label_info(),
            TrackLabel {
                parts: Vec::new(),
                id: 2,
                external: false,
            }
        );
        let structured = ChapterInfo {
            index: 0,
            title: "  Intro  ".into(),
            start_secs: 0.0,
        };
        assert_eq!(structured.title_text(), Some("Intro"));
        let untitled = ChapterInfo {
            index: 1,
            title: "   ".into(),
            start_secs: 10.0,
        };
        assert_eq!(untitled.title_text(), None);
    }

    #[test]
    fn media_source_serde_round_trip() {
        let sources = [
            MediaSource::LocalPath(PathBuf::from("/a/b.mp4")),
            MediaSource::Uri("file:///a/b.mp4".into()),
            MediaSource::FileDescriptor {
                fd: 9,
                display_name: "x.mkv".into(),
            },
        ];
        for source in sources {
            let json = serde_json::to_string(&source).unwrap();
            let back: MediaSource = serde_json::from_str(&json).unwrap();
            assert_eq!(source, back);
        }
    }

    #[test]
    fn video_transform_zoom_pan_clamping_and_percent() {
        let default = VideoTransform::default();
        assert!(default.is_default());
        assert_eq!(default.zoom_percent(), 100);

        assert_eq!(clamp_video_zoom(-10.0), MIN_VIDEO_ZOOM);
        assert_eq!(clamp_video_zoom(10.0), MAX_VIDEO_ZOOM);
        assert_eq!(clamp_video_zoom(f64::NAN), 0.0);
        assert_eq!(clamp_video_pan(-5.0), MIN_VIDEO_PAN);
        assert_eq!(clamp_video_pan(5.0), MAX_VIDEO_PAN);
        assert_eq!(clamp_video_pan(f64::INFINITY), 0.0);

        let zoomed = VideoTransform {
            zoom: 1.0,
            pan_x: 0.25,
            pan_y: -0.5,
            ..VideoTransform::default()
        };
        assert!(!zoomed.is_default());
        assert_eq!(zoomed.zoom_percent(), 200);

        let shrunk = VideoTransform {
            zoom: -1.0,
            ..VideoTransform::default()
        };
        assert_eq!(shrunk.zoom_percent(), 50);

        let clamped = VideoTransform {
            zoom: 9.0,
            pan_x: -4.0,
            pan_y: f64::NAN,
            ..VideoTransform::default()
        }
        .clamped();
        assert_eq!(clamped.zoom, MAX_VIDEO_ZOOM);
        assert_eq!(clamped.pan_x, MIN_VIDEO_PAN);
        assert_eq!(clamped.pan_y, 0.0);
        assert_eq!(clamped.zoom_percent(), 800);
    }

    #[test]
    fn deinterlace_tone_mapping_and_audio_norm_round_trips() {
        assert_eq!(DeinterlaceMode::Off.as_mpv_value(), "no");
        assert_eq!(DeinterlaceMode::Auto.as_mpv_value(), "auto");
        assert_eq!(DeinterlaceMode::On.as_mpv_value(), "yes");
        assert_eq!(DeinterlaceMode::Off.next(), DeinterlaceMode::Auto);
        assert_eq!(DeinterlaceMode::Auto.next(), DeinterlaceMode::On);
        assert_eq!(DeinterlaceMode::On.next(), DeinterlaceMode::Off);
        for mode in DeinterlaceMode::ALL {
            let json = serde_json::to_string(&mode).unwrap();
            let back: DeinterlaceMode = serde_json::from_str(&json).unwrap();
            assert_eq!(back, mode);
        }

        assert_eq!(ToneMappingMode::Auto.as_mpv_value(), "auto");
        assert_eq!(ToneMappingMode::Clip.as_mpv_value(), "clip");
        assert_eq!(ToneMappingMode::Hable.as_mpv_value(), "hable");
        assert_eq!(ToneMappingMode::Reinhard.as_mpv_value(), "reinhard");
        assert_eq!(ToneMappingMode::Bt2390.as_mpv_value(), "bt.2390");
        assert_eq!(ToneMappingMode::Spline.as_mpv_value(), "spline");
        for mode in ToneMappingMode::ALL {
            let json = serde_json::to_string(&mode).unwrap();
            let back: ToneMappingMode = serde_json::from_str(&json).unwrap();
            assert_eq!(back, mode);
        }

        assert_eq!(AudioNormalization::Off.as_str(), "off");
        assert_eq!(AudioNormalization::Dynamic.as_str(), "dynamic");
        assert_eq!(AudioNormalization::EbuR128.as_str(), "ebu_r128");
        for mode in AudioNormalization::ALL {
            let json = serde_json::to_string(&mode).unwrap();
            let back: AudioNormalization = serde_json::from_str(&json).unwrap();
            assert_eq!(back, mode);
        }
    }

    // --- Video Crop, Export & Danmaku ---
    #[test]
    fn video_crop_mode_cycle_sanitizes_and_round_trips() {
        assert_eq!(VideoCropMode::Off.next(), VideoCropMode::AutoDetect);
        assert_eq!(VideoCropMode::AutoDetect.next(), VideoCropMode::Ratio235);
        assert_eq!(VideoCropMode::Ratio235.next(), VideoCropMode::Ratio169);
        assert_eq!(VideoCropMode::Ratio169.next(), VideoCropMode::Ratio43);
        assert_eq!(VideoCropMode::Ratio43.next(), VideoCropMode::Off);
        assert_eq!(
            VideoCropMode::Custom {
                w: 160,
                h: 90,
                x: 0,
                y: 0
            }
            .next(),
            VideoCropMode::Off
        );
        assert_eq!(
            VideoCropMode::Custom {
                w: 0,
                h: 99_999,
                x: 99_999,
                y: 0
            }
            .sanitized(),
            VideoCropMode::Custom {
                w: 1,
                h: 16_384,
                x: 16_384,
                y: 0
            }
        );
        for mode in VideoCropMode::ALL {
            let json = serde_json::to_string(&mode).unwrap();
            let back: VideoCropMode = serde_json::from_str(&json).unwrap();
            assert_eq!(back, mode);
        }
        let custom = VideoCropMode::Custom {
            w: 640,
            h: 360,
            x: 0,
            y: 0,
        };
        let json = serde_json::to_string(&custom).unwrap();
        assert_eq!(
            serde_json::from_str::<VideoCropMode>(&json).unwrap(),
            custom
        );
        let command = PlaybackCommand::SetVideoCrop(VideoCropMode::Ratio43);
        let json = serde_json::to_string(&command).unwrap();
        assert_eq!(
            serde_json::from_str::<PlaybackCommand>(&json).unwrap(),
            command
        );
    }
}
