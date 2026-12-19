//! Pure-data UI-facing capability snapshot and command normalization helper.
//!
//! Mobile shells receive capability data over JSON/FFI (OHOS NAPI, Android JNI,
//! iOS C ABI) where unknown or future feature strings must not break parsing and
//! invalid numeric bounds must be clamped safely before they reach UI controls.
//! This module provides a dependency-free mirror of the merged T2 capability
//! contract in `lumina-core`:
//!
//! * [`UiFeature`] mirrors all 39 [`BackendFeature`] snake_case identifiers.
//! * [`UiHwDecMode`] mirrors the core hardware-decoding mode identifiers and
//!   accepted aliases.
//! * [`UiCapabilitySnapshot`] combines a canonical, deduplicated feature set,
//!   preserved unknown/future feature strings, hardware-decoding modes, volume
//!   and speed bounds, and a runtime capability revision.
//! * [`UiCommandName`]/[`UiCommand`] mirror all 46 `PlaybackCommand` variants
//!   together with [`UiCommand::required_feature`] and
//!   [`UiCapabilitySnapshot::supports_command`], matching the merged
//!   `lumina-core` mapping table.
//! * [`UiCapabilitySnapshot::normalize_volume`],
//!   [`UiCapabilitySnapshot::normalize_speed`] and
//!   [`UiCapabilitySnapshot::normalize_command`] produce effective values or a
//!   structured supported/unsupported result for bridge and UI logic.
//! * [`UiP2SubtitleCapabilities`], [`UiP2PlatformCapabilities`], [`UiP2Group`]
//!   and [`UiP2CapabilityView`] provide additive P2 core-experience views:
//!   subtitle/audio-track helpers derive only from the T2 feature bits while
//!   media library, history/playlists/favorites/search, themes/locale,
//!   background audio/mini player, system media session and
//!   keyboard/pointer shortcuts use conservative platform-level flags because
//!   they have no T2 feature identifiers.
//!
//! `lumina-core` remains the source of truth for the capability contract and
//! the command-to-feature mapping. The crate intentionally does not depend on
//! `lumina-core`, `serde` or any FFI crate; these pure types are meant to be
//! wrapped by the platform bridges or projected from serde wire DTOs. When the
//! shared core mapping changes, update this table and its tests in lockstep.
//!
//! [`BackendFeature`]: https://docs.rs/lumina-core/latest/lumina_core/backend/enum.BackendFeature.html

use std::fmt;
use std::str::FromStr;

/// Minimum supported volume percentage, matching `lumina_core::MIN_VOLUME`.
pub const MIN_VOLUME: f64 = 0.0;
/// Maximum supported volume percentage, matching `lumina_core::MAX_VOLUME`.
pub const MAX_VOLUME: f64 = 150.0;
/// Minimum supported playback speed, matching `lumina_core::MIN_SPEED`.
pub const MIN_SPEED: f64 = 0.25;
/// Maximum supported playback speed, matching `lumina_core::MAX_SPEED`.
pub const MAX_SPEED: f64 = 4.0;
/// Default volume percentage used when a non-finite value is normalized.
pub const DEFAULT_VOLUME: f64 = 100.0;
/// Default playback speed used when a non-finite value is normalized.
pub const DEFAULT_SPEED: f64 = 1.0;

/// Typed view of the 39 `lumina_core::BackendFeature` snake_case identifiers.
///
/// The canonical order matches `BackendFeature::ALL` in the merged T2 core
/// contract. Parsing is forward compatible: unknown/future strings are
/// rejected individually by [`FromStr`] and preserved in
/// [`UiCapabilitySnapshot::unknown_features`] when a list is parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiFeature {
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

impl UiFeature {
    /// All known features in canonical T2 order.
    pub const ALL: [Self; 39] = [
        Self::FileDescriptorSource,
        Self::NetworkUriSource,
        Self::LocalPathSource,
        Self::VolumeBoost,
        Self::AudioTrackSelection,
        Self::SubtitleTrackSelection,
        Self::SecondarySubtitle,
        Self::ExternalSubtitles,
        Self::SubtitleDelay,
        Self::SubtitleStyle,
        Self::SubtitleVisibility,
        Self::SubtitleCodepage,
        Self::SubtitleCueSeek,
        Self::PreferredLanguages,
        Self::Chapters,
        Self::AbLoop,
        Self::Screenshot,
        Self::FrameStep,
        Self::VideoTransform,
        Self::VideoCrop,
        Self::VideoAdjustments,
        Self::Deinterlace,
        Self::ToneMapping,
        Self::Deband,
        Self::Interpolation,
        Self::GlslShaders,
        Self::AudioDelay,
        Self::AudioEqualizer,
        Self::AudioDevices,
        Self::AudioNormalization,
        Self::ReplayGain,
        Self::GaplessAudio,
        Self::AudioChannelMix,
        Self::CrossfadeGain,
        Self::Visualizer,
        Self::NetworkConfig,
        Self::LiveMetadata,
        Self::Stats,
        Self::ActiveSubtitleCue,
    ];

    /// Stable snake_case identifier matching `BackendFeature::as_str`.
    pub const fn as_str(self) -> &'static str {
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

impl fmt::Display for UiFeature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for UiFeature {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "file_descriptor_source" => Ok(Self::FileDescriptorSource),
            "network_uri_source" => Ok(Self::NetworkUriSource),
            "local_path_source" => Ok(Self::LocalPathSource),
            "volume_boost" => Ok(Self::VolumeBoost),
            "audio_track_selection" => Ok(Self::AudioTrackSelection),
            "subtitle_track_selection" => Ok(Self::SubtitleTrackSelection),
            "secondary_subtitle" => Ok(Self::SecondarySubtitle),
            "external_subtitles" => Ok(Self::ExternalSubtitles),
            "subtitle_delay" => Ok(Self::SubtitleDelay),
            "subtitle_style" => Ok(Self::SubtitleStyle),
            "subtitle_visibility" => Ok(Self::SubtitleVisibility),
            "subtitle_codepage" => Ok(Self::SubtitleCodepage),
            "subtitle_cue_seek" => Ok(Self::SubtitleCueSeek),
            "preferred_languages" => Ok(Self::PreferredLanguages),
            "chapters" => Ok(Self::Chapters),
            "ab_loop" => Ok(Self::AbLoop),
            "screenshot" => Ok(Self::Screenshot),
            "frame_step" => Ok(Self::FrameStep),
            "video_transform" => Ok(Self::VideoTransform),
            "video_crop" => Ok(Self::VideoCrop),
            "video_adjustments" => Ok(Self::VideoAdjustments),
            "deinterlace" => Ok(Self::Deinterlace),
            "tone_mapping" => Ok(Self::ToneMapping),
            "deband" => Ok(Self::Deband),
            "interpolation" => Ok(Self::Interpolation),
            "glsl_shaders" => Ok(Self::GlslShaders),
            "audio_delay" => Ok(Self::AudioDelay),
            "audio_equalizer" => Ok(Self::AudioEqualizer),
            "audio_devices" => Ok(Self::AudioDevices),
            "audio_normalization" => Ok(Self::AudioNormalization),
            "replay_gain" => Ok(Self::ReplayGain),
            "gapless_audio" => Ok(Self::GaplessAudio),
            "audio_channel_mix" => Ok(Self::AudioChannelMix),
            "crossfade_gain" => Ok(Self::CrossfadeGain),
            "visualizer" => Ok(Self::Visualizer),
            "network_config" => Ok(Self::NetworkConfig),
            "live_metadata" => Ok(Self::LiveMetadata),
            "stats" => Ok(Self::Stats),
            "active_subtitle_cue" => Ok(Self::ActiveSubtitleCue),
            other => Err(format!("unknown mobile backend feature '{other}'")),
        }
    }
}

/// Typed hardware-decoding mode mirroring `lumina_core::HwDecMode`.
///
/// Canonical identifiers match `HwDecMode::as_str` (`auto-safe`, `vaapi`,
/// `nvdec`, `vulkan`, `videotoolbox`, `d3d11va`, `off`). Parsing also accepts
/// the same aliases as the core mirror, trimmed, case-insensitive and with
/// underscores normalized to hyphens; old six-mode payloads keep parsing
/// unchanged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum UiHwDecMode {
    /// Let the platform pick a safe hardware path with software fallback.
    #[default]
    AutoSafe,
    /// VA-API copy-back mode.
    VaApi,
    /// NVIDIA NVDEC copy-back mode.
    NvDec,
    /// Vulkan Video copy-back mode.
    Vulkan,
    /// Apple VideoToolbox copy-back mode.
    VideoToolbox,
    /// Microsoft Direct3D 11 Video Acceleration copy-back mode (mirrors
    /// `lumina_core::HwDecMode::D3d11va`).
    D3d11va,
    /// Software decoding only.
    Off,
}

impl UiHwDecMode {
    /// All modes in canonical T2 menu order.
    pub const ALL: [Self; 7] = [
        Self::AutoSafe,
        Self::VaApi,
        Self::NvDec,
        Self::Vulkan,
        Self::VideoToolbox,
        Self::D3d11va,
        Self::Off,
    ];

    /// Stable identifier matching `HwDecMode::as_str`.
    pub const fn as_str(self) -> &'static str {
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
}

impl fmt::Display for UiHwDecMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for UiHwDecMode {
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

/// Platform-neutral source kind used by UI source gating.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiSourceKind {
    /// Local filesystem path.
    LocalPath,
    /// Network URI (or any non-`file://` URI).
    NetworkUri,
    /// Already-opened file descriptor handed over by the host shell.
    FileDescriptor,
}

impl UiSourceKind {
    /// All source kinds in canonical feature order.
    pub const ALL: [Self; 3] = [Self::LocalPath, Self::NetworkUri, Self::FileDescriptor];

    /// Stable snake_case source kind identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::LocalPath => "local_path",
            Self::NetworkUri => "network_uri",
            Self::FileDescriptor => "file_descriptor",
        }
    }

    /// Feature bit required to load this source kind.
    pub const fn required_feature(self) -> UiFeature {
        match self {
            Self::LocalPath => UiFeature::LocalPathSource,
            Self::NetworkUri => UiFeature::NetworkUriSource,
            Self::FileDescriptor => UiFeature::FileDescriptorSource,
        }
    }

    /// Classify a media URI using the same rule as merged `lumina-core`:
    /// leading whitespace is ignored, a case-insensitive `file://` prefix is a
    /// local path, and every other URI requires the network-source feature.
    pub fn from_uri(uri: &str) -> Self {
        let normalized = uri.trim_start().to_ascii_lowercase();
        if normalized.starts_with("file://") {
            Self::LocalPath
        } else {
            Self::NetworkUri
        }
    }
}

impl fmt::Display for UiSourceKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for UiSourceKind {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let key = value
            .chars()
            .filter(|ch| ch.is_ascii_alphanumeric())
            .map(|ch| ch.to_ascii_lowercase())
            .collect::<String>();
        match key.as_str() {
            "localpath" | "local" | "path" | "file" => Ok(Self::LocalPath),
            "networkuri" | "network" | "uri" | "remote" | "http" => Ok(Self::NetworkUri),
            "filedescriptor" | "fd" | "descriptor" => Ok(Self::FileDescriptor),
            other => Err(format!(
                "unknown source kind '{other}' (expected local_path, network_uri or file_descriptor)"
            )),
        }
    }
}

/// Pure-data UI-facing playback capability snapshot.
///
/// The default snapshot mirrors deserializing an empty capability payload in
/// the T2 core contract: no feature bits beyond baseline commands, empty hwdec
/// modes (legacy "unspecified/all modes" semantics), desktop fallback volume
/// and speed bounds, revision `0` and no unknown feature strings.
#[derive(Debug, Clone, PartialEq)]
pub struct UiCapabilitySnapshot {
    /// Supported features in canonical [`UiFeature::ALL`] order, deduplicated.
    pub features: Vec<UiFeature>,
    /// Unknown/future capability strings advertised by the backend, trimmed,
    /// deduplicated and sorted so forward-compatible payloads stay
    /// deterministic instead of failing parsing.
    pub unknown_features: Vec<String>,
    /// Supported hwdec modes in canonical [`UiHwDecMode::ALL`] order,
    /// deduplicated. Empty means "unspecified" and allows every mode, matching
    /// the core `HwDecCapabilities` semantics.
    pub hwdec_modes: Vec<UiHwDecMode>,
    /// Minimum volume percentage, clamped to `0..=150` by [`Self::sanitized`].
    pub volume_min: f64,
    /// Maximum volume percentage, clamped to `0..=150` by [`Self::sanitized`].
    pub volume_max: f64,
    /// Minimum playback speed, clamped to `0.25..=4.0` by [`Self::sanitized`].
    pub speed_min: f64,
    /// Maximum playback speed, clamped to `0.25..=4.0` by [`Self::sanitized`].
    pub speed_max: f64,
    /// Runtime capability revision from the backend (`0` for static backends).
    pub revision: u32,
}

impl Default for UiCapabilitySnapshot {
    fn default() -> Self {
        Self {
            features: Vec::new(),
            unknown_features: Vec::new(),
            hwdec_modes: Vec::new(),
            volume_min: MIN_VOLUME,
            volume_max: MAX_VOLUME,
            speed_min: MIN_SPEED,
            speed_max: MAX_SPEED,
            revision: 0,
        }
    }
}

impl UiCapabilitySnapshot {
    /// Parse a list of capability strings from an FFI/bridge payload.
    ///
    /// Known snake_case feature strings are recognized (trimmed and
    /// case-insensitive); unknown/future strings are preserved in
    /// [`Self::unknown_features`] instead of failing. The result is sanitized
    /// and canonicalized.
    pub fn from_feature_strings<I, S>(features: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut snapshot = Self::default();
        for raw in features {
            let value = raw.as_ref().trim();
            if value.is_empty() {
                continue;
            }
            match value.parse::<UiFeature>() {
                Ok(feature) => snapshot.features.push(feature),
                Err(_) => snapshot.unknown_features.push(value.to_string()),
            }
        }
        snapshot.sanitized()
    }

    /// Construct a sanitized snapshot from raw bridge/wire parts.
    ///
    /// Feature strings and hwdec mode strings are parsed with forward
    /// compatibility; unknown hwdec strings are ignored while unknown feature
    /// strings are preserved. Bounds are validated and clamped by
    /// [`Self::sanitized`].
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
        let mut snapshot = Self::from_feature_strings(feature_strings);
        snapshot.hwdec_modes = hwdec_mode_strings
            .into_iter()
            .filter_map(|raw| raw.as_ref().trim().parse::<UiHwDecMode>().ok())
            .collect();
        snapshot.volume_min = volume_min;
        snapshot.volume_max = volume_max;
        snapshot.speed_min = speed_min;
        snapshot.speed_max = speed_max;
        snapshot.revision = revision;
        snapshot.sanitized()
    }

    /// Normalize external/FFI-provided snapshot data.
    ///
    /// * Features are deduplicated and reordered into [`UiFeature::ALL`]
    ///   canonical order.
    /// * Unknown feature strings are trimmed, empties and strings that now
    ///   parse as known features are dropped, then sorted and deduplicated.
    /// * Hwdec modes are deduplicated into [`UiHwDecMode::ALL`] order; an
    ///   empty list stays empty ("unspecified/all modes").
    /// * Volume bounds are clamped to `0..=150`, with non-finite minimums
    ///   falling back to `0` and non-finite maximums to `150`, and `min <= max`
    ///   enforced (matching merged T2 `PlaybackCapabilities::sanitized`).
    /// * Speed bounds that are non-finite, non-positive or reversed fall back
    ///   to the desktop `0.25..=4.0` range; otherwise they are clamped to
    ///   `0.25..=4.0` with `min <= max`.
    /// * `revision` is preserved as reported.
    pub fn sanitized(mut self) -> Self {
        self.features = UiFeature::ALL
            .into_iter()
            .filter(|feature| self.features.contains(feature))
            .collect();

        let mut unknown = std::mem::take(&mut self.unknown_features)
            .into_iter()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty() && value.parse::<UiFeature>().is_err())
            .collect::<Vec<_>>();
        unknown.sort();
        unknown.dedup();
        self.unknown_features = unknown;

        self.hwdec_modes = UiHwDecMode::ALL
            .into_iter()
            .filter(|mode| self.hwdec_modes.contains(mode))
            .collect();

        let (volume_min, volume_max) = self.normalized_volume_bounds();
        self.volume_min = volume_min;
        self.volume_max = volume_max;
        let (speed_min, speed_max) = self.normalized_speed_bounds();
        self.speed_min = speed_min;
        self.speed_max = speed_max;
        self
    }

    fn normalized_volume_bounds(&self) -> (f64, f64) {
        let min = if self.volume_min.is_finite() {
            self.volume_min.clamp(MIN_VOLUME, MAX_VOLUME)
        } else {
            MIN_VOLUME
        };
        let max = if self.volume_max.is_finite() {
            self.volume_max.clamp(min, MAX_VOLUME)
        } else {
            MAX_VOLUME
        };
        (min, max)
    }

    fn normalized_speed_bounds(&self) -> (f64, f64) {
        let valid = self.speed_min.is_finite()
            && self.speed_max.is_finite()
            && self.speed_min > 0.0
            && self.speed_min <= self.speed_max;
        if !valid {
            return (MIN_SPEED, MAX_SPEED);
        }
        let min = self.speed_min.clamp(MIN_SPEED, MAX_SPEED);
        let max = self.speed_max.clamp(min, MAX_SPEED);
        (min, max)
    }

    /// True when `feature` is advertised by this snapshot. An empty feature
    /// list means baseline transport/seek/mute/viewport commands only.
    pub fn supports_feature(&self, feature: UiFeature) -> bool {
        self.features.contains(&feature)
    }

    /// Parse a known feature string and check whether it is supported.
    /// Unknown strings return `false`; use [`Self::declares_feature`] to check
    /// preserved future strings.
    pub fn supports_feature_str(&self, feature: &str) -> bool {
        feature
            .trim()
            .parse::<UiFeature>()
            .map(|feature| self.supports_feature(feature))
            .unwrap_or(false)
    }

    /// True when `feature` is either a supported known feature or an unknown
    /// future feature string advertised by the backend.
    pub fn declares_feature(&self, feature: &str) -> bool {
        let value = feature.trim();
        if value.is_empty() {
            return false;
        }
        match value.parse::<UiFeature>() {
            Ok(feature) => self.supports_feature(feature),
            Err(_) => self
                .unknown_features
                .iter()
                .any(|unknown| unknown.eq_ignore_ascii_case(value)),
        }
    }

    /// True when the snapshot contains any unknown/future feature strings.
    pub fn has_unknown_features(&self) -> bool {
        !self.unknown_features.is_empty()
    }

    /// True when this source kind is supported.
    pub fn supports_source_kind(&self, source: UiSourceKind) -> bool {
        self.supports_feature(source.required_feature())
    }

    /// Parse a source kind string and check support. Unknown strings return
    /// `false`.
    pub fn supports_source_str(&self, source: &str) -> bool {
        source
            .parse::<UiSourceKind>()
            .map(|source| self.supports_source_kind(source))
            .unwrap_or(false)
    }

    /// Classify a media URI like merged `lumina-core` (`file://` is local,
    /// every other URI is network) and check support.
    pub fn supports_uri(&self, uri: &str) -> bool {
        self.supports_source_kind(UiSourceKind::from_uri(uri))
    }

    /// True when local filesystem paths (`local_path_source`) are supported.
    pub fn supports_local_path_source(&self) -> bool {
        self.supports_feature(UiFeature::LocalPathSource)
    }

    /// True when network URIs (`network_uri_source`) are supported.
    pub fn supports_network_uri_source(&self) -> bool {
        self.supports_feature(UiFeature::NetworkUriSource)
    }

    /// True when host-provided file descriptors (`file_descriptor_source`)
    /// are supported.
    pub fn supports_file_descriptor_source(&self) -> bool {
        self.supports_feature(UiFeature::FileDescriptorSource)
    }

    /// True when the backend declares the `volume_boost` feature bit.
    pub fn supports_volume_boost(&self) -> bool {
        self.supports_feature(UiFeature::VolumeBoost)
    }

    /// True when volume above `100%` is both permitted by the `volume_boost`
    /// feature and inside the sanitized maximum volume bound.
    pub fn supports_volume_above_100(&self) -> bool {
        let (_, max) = self.effective_volume_range();
        self.supports_volume_boost() && max > 100.0
    }

    /// Effective inclusive volume range for UI controls and normalization.
    ///
    /// Starts from the sanitized `volume_min..=volume_max` bounds and caps the
    /// maximum at `100%` when `volume_boost` is not advertised, matching the
    /// T2 rule that values above `100%` require the boost feature.
    pub fn effective_volume_range(&self) -> (f64, f64) {
        let (min, max) = self.normalized_volume_bounds();
        let max = if self.supports_volume_boost() {
            max
        } else {
            max.min(DEFAULT_VOLUME)
        };
        (min.min(max), max)
    }

    /// True when a raw volume value is accepted by the core
    /// `supports_command` semantics: finite, inside the advertised bounds, and
    /// either `<= 100%` or paired with `volume_boost`.
    pub fn supports_volume(&self, volume: f64) -> bool {
        let (min, max) = self.normalized_volume_bounds();
        volume.is_finite()
            && volume >= min
            && volume <= max
            && (volume <= DEFAULT_VOLUME || self.supports_volume_boost())
    }

    /// Clamp a volume percentage into the effective volume range.
    ///
    /// Non-finite inputs fall back to `100` clamped into range; values outside
    /// the range (including above `100%` without `volume_boost`) are clamped.
    pub fn normalize_volume(&self, volume: f64) -> f64 {
        let (min, max) = self.effective_volume_range();
        if volume.is_finite() {
            volume.clamp(min, max)
        } else {
            DEFAULT_VOLUME.clamp(min, max)
        }
    }

    /// Effective inclusive speed range from the sanitized snapshot bounds.
    pub fn effective_speed_range(&self) -> (f64, f64) {
        self.normalized_speed_bounds()
    }

    /// True when a raw speed is finite and inside the advertised speed range.
    pub fn supports_speed(&self, speed: f64) -> bool {
        let (min, max) = self.normalized_speed_bounds();
        speed.is_finite() && speed >= min && speed <= max
    }

    /// Clamp a playback speed into the speed range and round to two decimals
    /// like `lumina_core::clamp_speed` / `SpeedRange::clamp`.
    ///
    /// Non-finite inputs fall back to `1.0` clamped into range.
    pub fn normalize_speed(&self, speed: f64) -> f64 {
        let (min, max) = self.normalized_speed_bounds();
        let value = if speed.is_finite() {
            speed
        } else {
            DEFAULT_SPEED
        };
        let clamped = value.clamp(min, max);
        (clamped * 100.0).round() / 100.0
    }

    /// True when `mode` is supported. Empty hwdec modes mean "unspecified"
    /// and allow every mode for backward compatibility, matching
    /// `HwDecCapabilities::supports`.
    pub fn supports_hwdec_mode(&self, mode: UiHwDecMode) -> bool {
        self.hwdec_modes.is_empty() || self.hwdec_modes.contains(&mode)
    }

    /// Supported hwdec modes in canonical [`UiHwDecMode::ALL`] order. Empty
    /// capabilities fall back to all modes.
    pub fn effective_hwdec_modes(&self) -> Vec<UiHwDecMode> {
        if self.hwdec_modes.is_empty() {
            return UiHwDecMode::ALL.to_vec();
        }
        UiHwDecMode::ALL
            .into_iter()
            .filter(|mode| self.hwdec_modes.contains(mode))
            .collect()
    }

    /// Resolve a requested hwdec mode to one this snapshot supports.
    ///
    /// Unsupported modes map to [`UiHwDecMode::AutoSafe`] when available, or
    /// otherwise to the first supported mode in canonical menu order. Empty
    /// capabilities leave the requested mode unchanged.
    pub fn resolve_hwdec_mode(&self, requested: UiHwDecMode) -> UiHwDecMode {
        if self.supports_hwdec_mode(requested) {
            return requested;
        }
        let available = self.effective_hwdec_modes();
        if available.contains(&UiHwDecMode::AutoSafe) {
            UiHwDecMode::AutoSafe
        } else {
            available.first().copied().unwrap_or(requested)
        }
    }

    /// True when `command` is supported under raw-value semantics matching
    /// merged `lumina_core::PlaybackCapabilities::supports_command`.
    pub fn supports_command(&self, command: &UiCommand) -> bool {
        if let Some(feature) = command.required_feature()
            && !self.supports_feature(feature)
        {
            return false;
        }
        match command {
            UiCommand::Load { source } => self.supports_source_kind(*source),
            UiCommand::SetVolume(volume) => self.supports_volume(*volume),
            UiCommand::SetSpeed(speed) => self.supports_speed(*speed),
            UiCommand::SetHwDecMode(mode) => self.supports_hwdec_mode(*mode),
            _ => true,
        }
    }

    /// Normalize one command against this snapshot.
    ///
    /// * Static feature-gated commands return
    ///   [`UiCommandResolution::Unsupported`] with
    ///   [`UiCommandRejection::MissingFeature`] when their feature bit is
    ///   absent, otherwise supported.
    /// * `Load` checks the source feature and returns
    ///   [`UiCommandRejection::UnsupportedSource`] when absent.
    /// * `SetVolume` and `SetSpeed` always clamp into effective values and
    ///   report `clamped: true` when the effective value differs from the raw
    ///   request (including non-finite fallbacks).
    /// * `SetHwDecMode` rejects unsupported modes with
    ///   [`UiCommandRejection::UnsupportedHwDecMode`]; callers that want a
    ///   fallback can use [`Self::resolve_hwdec_mode`] instead.
    pub fn normalize_command(&self, command: &UiCommand) -> UiCommandResolution {
        let name = command.name();
        match command {
            UiCommand::Load { source } => {
                if self.supports_source_kind(*source) {
                    UiCommandResolution::Supported(UiNormalizedCommand {
                        name,
                        source: Some(*source),
                        volume: None,
                        speed: None,
                        hwdec_mode: None,
                        clamped: false,
                    })
                } else {
                    UiCommandResolution::Unsupported(UiCommandRejection::UnsupportedSource(*source))
                }
            }
            UiCommand::SetVolume(requested) => {
                let effective = self.normalize_volume(*requested);
                let clamped = !requested.is_finite() || *requested != effective;
                UiCommandResolution::Supported(UiNormalizedCommand {
                    name,
                    source: None,
                    volume: Some(effective),
                    speed: None,
                    hwdec_mode: None,
                    clamped,
                })
            }
            UiCommand::SetSpeed(requested) => {
                let effective = self.normalize_speed(*requested);
                let clamped = !requested.is_finite() || *requested != effective;
                UiCommandResolution::Supported(UiNormalizedCommand {
                    name,
                    source: None,
                    volume: None,
                    speed: Some(effective),
                    hwdec_mode: None,
                    clamped,
                })
            }
            UiCommand::SetHwDecMode(mode) => {
                if self.supports_hwdec_mode(*mode) {
                    UiCommandResolution::Supported(UiNormalizedCommand {
                        name,
                        source: None,
                        volume: None,
                        speed: None,
                        hwdec_mode: Some(*mode),
                        clamped: false,
                    })
                } else {
                    UiCommandResolution::Unsupported(UiCommandRejection::UnsupportedHwDecMode(
                        *mode,
                    ))
                }
            }
            _ => {
                if let Some(feature) = command.required_feature()
                    && !self.supports_feature(feature)
                {
                    return UiCommandResolution::Unsupported(UiCommandRejection::MissingFeature(
                        feature,
                    ));
                }
                UiCommandResolution::Supported(UiNormalizedCommand {
                    name,
                    source: None,
                    volume: None,
                    speed: None,
                    hwdec_mode: None,
                    clamped: false,
                })
            }
        }
    }

    // --- P2 core-experience helpers derived from merged T2 feature bits ---
    //
    // These predicates are pure projections of the core `BackendFeature` bits
    // carried by this snapshot. `lumina-core` remains the source of truth for
    // the feature contract; shells use these helpers for P2 UI gating without
    // inventing new feature identifiers.

    /// True when audio track switching (`audio_track_selection`) is advertised.
    pub fn supports_audio_track_selection(&self) -> bool {
        self.supports_feature(UiFeature::AudioTrackSelection)
    }

    /// True when subtitle track selection (`subtitle_track_selection`) is
    /// advertised.
    pub fn supports_subtitle_track_selection(&self) -> bool {
        self.supports_feature(UiFeature::SubtitleTrackSelection)
    }

    /// True when both audio and subtitle track switching are advertised.
    pub fn supports_audio_subtitle_track_switching(&self) -> bool {
        self.supports_audio_track_selection() && self.supports_subtitle_track_selection()
    }

    /// True when external subtitle discovery/loading (`external_subtitles`) is
    /// advertised.
    pub fn supports_external_subtitles(&self) -> bool {
        self.supports_feature(UiFeature::ExternalSubtitles)
    }

    /// True when basic subtitle styling (`subtitle_style`) is advertised.
    pub fn supports_subtitle_style(&self) -> bool {
        self.supports_feature(UiFeature::SubtitleStyle)
    }

    /// True when subtitle visibility toggling (`subtitle_visibility`) is
    /// advertised.
    pub fn supports_subtitle_visibility(&self) -> bool {
        self.supports_feature(UiFeature::SubtitleVisibility)
    }

    /// True when subtitle delay adjustment (`subtitle_delay`) is advertised.
    pub fn supports_subtitle_delay(&self) -> bool {
        self.supports_feature(UiFeature::SubtitleDelay)
    }

    /// True when subtitle codepage override (`subtitle_codepage`) is
    /// advertised.
    pub fn supports_subtitle_codepage(&self) -> bool {
        self.supports_feature(UiFeature::SubtitleCodepage)
    }

    /// True when secondary/bilingual subtitles (`secondary_subtitle`) are
    /// advertised.
    pub fn supports_secondary_subtitle(&self) -> bool {
        self.supports_feature(UiFeature::SecondarySubtitle)
    }

    /// True when subtitle cue seeking (`subtitle_cue_seek`) is advertised.
    pub fn supports_subtitle_cue_seek(&self) -> bool {
        self.supports_feature(UiFeature::SubtitleCueSeek)
    }

    /// True when preferred audio/subtitle languages (`preferred_languages`)
    /// are advertised.
    pub fn supports_preferred_languages(&self) -> bool {
        self.supports_feature(UiFeature::PreferredLanguages)
    }

    /// Derived P2 subtitle-discovery and basic-styling capability group.
    ///
    /// Every field is projected from a core T2 [`UiFeature`] bit on this
    /// snapshot; no extra capability flags are implied. Unknown/future feature
    /// strings remain preserved separately in [`Self::unknown_features`].
    pub fn p2_subtitle_capabilities(&self) -> UiP2SubtitleCapabilities {
        UiP2SubtitleCapabilities::from_snapshot(self)
    }

    /// Combine this T2 capability snapshot with platform-level P2 flags that do
    /// not have T2 feature identifiers.
    ///
    /// The snapshot is cloned so the resulting [`UiP2CapabilityView`] is a
    /// self-contained, comparable value; unknown feature strings are preserved
    /// unchanged.
    pub fn p2_view(&self, platform: UiP2PlatformCapabilities) -> UiP2CapabilityView {
        UiP2CapabilityView::from_snapshot(self, platform)
    }
}

/// Derived P2 subtitle discovery and basic styling capability view.
///
/// All fields are derived from merged T2 [`UiFeature`] bits in a
/// [`UiCapabilitySnapshot`]; `lumina-core` remains the source of truth. A
/// missing bit means the shell should hide or disable the corresponding
/// control (graceful degradation) rather than assuming support.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct UiP2SubtitleCapabilities {
    /// `audio_track_selection` is advertised.
    pub audio_track_selection: bool,
    /// `subtitle_track_selection` is advertised.
    pub subtitle_track_selection: bool,
    /// `external_subtitles` is advertised.
    pub external_subtitles: bool,
    /// `subtitle_style` is advertised.
    pub subtitle_style: bool,
    /// `subtitle_visibility` is advertised.
    pub subtitle_visibility: bool,
    /// `subtitle_delay` is advertised.
    pub subtitle_delay: bool,
    /// `subtitle_codepage` is advertised.
    pub subtitle_codepage: bool,
    /// `secondary_subtitle` is advertised.
    pub secondary_subtitle: bool,
    /// `subtitle_cue_seek` is advertised.
    pub subtitle_cue_seek: bool,
    /// `preferred_languages` is advertised.
    pub preferred_languages: bool,
}

impl UiP2SubtitleCapabilities {
    /// Derive the subtitle/audio-track capability group from `snapshot`.
    pub fn from_snapshot(snapshot: &UiCapabilitySnapshot) -> Self {
        Self {
            audio_track_selection: snapshot.supports_audio_track_selection(),
            subtitle_track_selection: snapshot.supports_subtitle_track_selection(),
            external_subtitles: snapshot.supports_external_subtitles(),
            subtitle_style: snapshot.supports_subtitle_style(),
            subtitle_visibility: snapshot.supports_subtitle_visibility(),
            subtitle_delay: snapshot.supports_subtitle_delay(),
            subtitle_codepage: snapshot.supports_subtitle_codepage(),
            secondary_subtitle: snapshot.supports_secondary_subtitle(),
            subtitle_cue_seek: snapshot.supports_subtitle_cue_seek(),
            preferred_languages: snapshot.supports_preferred_languages(),
        }
    }

    /// True when both audio and subtitle track switching are available.
    pub const fn supports_track_switching(&self) -> bool {
        self.audio_track_selection && self.subtitle_track_selection
    }

    /// True when the P2 baseline (external subtitle discovery and basic
    /// styling) is available.
    ///
    /// The other fields remain independently queryable so UIs can degrade
    /// granularly when only a subset of subtitle features is advertised.
    pub const fn supports_discovery_and_styling(&self) -> bool {
        self.external_subtitles && self.subtitle_style
    }

    /// True when any subtitle/audio-track capability bit is advertised.
    pub const fn supports_any(&self) -> bool {
        self.audio_track_selection
            || self.subtitle_track_selection
            || self.external_subtitles
            || self.subtitle_style
            || self.subtitle_visibility
            || self.subtitle_delay
            || self.subtitle_codepage
            || self.secondary_subtitle
            || self.subtitle_cue_seek
            || self.preferred_languages
    }
}

/// Canonical P2 core-experience feature groups from `docs/PARITY.md`.
///
/// [`Self::SubtitleDiscoveryAndStyling`] is derived from existing T2
/// [`UiFeature`] bits via [`UiCapabilitySnapshot`]. The remaining variants are
/// platform-shell surfaces without T2 feature identifiers and are reported by
/// [`UiP2PlatformCapabilities`] instead of fake playback-feature mappings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiP2Group {
    /// Subtitle discovery + basic styling (T2-derived).
    SubtitleDiscoveryAndStyling,
    /// Media library (scan/grid/resume) — platform-level.
    MediaLibrary,
    /// History / playlists / favorites / search — platform-level.
    HistoryPlaylistsFavoritesSearch,
    /// Themes / locale — platform-level.
    ThemesLocale,
    /// Background audio / mini player — platform-level.
    BackgroundAudioMiniPlayer,
    /// System media session / integration — platform-level.
    MediaSession,
    /// Keyboard / pointer shortcuts — platform-level.
    KeyboardPointerShortcuts,
}

impl UiP2Group {
    /// All seven P2 core-experience groups in parity-matrix order.
    pub const ALL: [Self; 7] = [
        Self::SubtitleDiscoveryAndStyling,
        Self::MediaLibrary,
        Self::HistoryPlaylistsFavoritesSearch,
        Self::ThemesLocale,
        Self::BackgroundAudioMiniPlayer,
        Self::MediaSession,
        Self::KeyboardPointerShortcuts,
    ];

    /// Stable snake_case group identifier for diagnostics and wire payloads.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SubtitleDiscoveryAndStyling => "subtitle_discovery_and_styling",
            Self::MediaLibrary => "media_library",
            Self::HistoryPlaylistsFavoritesSearch => "history_playlists_favorites_search",
            Self::ThemesLocale => "themes_locale",
            Self::BackgroundAudioMiniPlayer => "background_audio_mini_player",
            Self::MediaSession => "media_session",
            Self::KeyboardPointerShortcuts => "keyboard_pointer_shortcuts",
        }
    }

    /// True when this group has a T2 `BackendFeature` mapping (currently only
    /// subtitle discovery/styling); false means it comes from
    /// [`UiP2PlatformCapabilities`].
    pub const fn is_t2_derived(self) -> bool {
        matches!(self, Self::SubtitleDiscoveryAndStyling)
    }
}

impl fmt::Display for UiP2Group {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Platform-level P2 capability flags not represented by T2 `BackendFeature`s.
///
/// These cover media library, history/playlists/favorites/search, themes/locale,
/// background audio/mini player, system media session/integration and
/// keyboard/pointer shortcuts. They are provided by each mobile shell/bridge
/// because `lumina-core` has no playback feature bits for them.
///
/// # Graceful degradation and unknown defaults
///
/// The [`Default`] value is all `false`: an older host, bridge or payload that
/// omits these flags is treated as not advertising them, so the UI hides or
/// disables the platform-only surface instead of assuming support. These flags
/// never enable or disable core playback/T2 features; those remain controlled
/// by [`UiCapabilitySnapshot`]. Unknown/future strings in the snapshot are
/// preserved separately and do not alter these defaults.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct UiP2PlatformCapabilities {
    /// Media library scan/grid/resume (e.g. Android MediaStore/SAF, iOS
    /// document picker, OHOS file picker/ArkUI library UI).
    pub media_library: bool,
    /// History, playlists, favorites and search backed by shared persistence.
    pub history_playlists_favorites_search: bool,
    /// Theme switching and locale/i18n resources.
    pub themes_locale: bool,
    /// Background audio playback and mini/compact player surface.
    pub background_audio_mini_player: bool,
    /// System media session/integration (MediaSession/AVAudioSession + Now
    /// Playing, OHOS AVSession).
    pub media_session: bool,
    /// Keyboard/pointer/touch shortcut handling and discoverability.
    pub keyboard_pointer_shortcuts: bool,
}

impl UiP2PlatformCapabilities {
    /// Convenience constructor with every platform-level flag advertised.
    pub const fn all_supported() -> Self {
        Self {
            media_library: true,
            history_playlists_favorites_search: true,
            themes_locale: true,
            background_audio_mini_player: true,
            media_session: true,
            keyboard_pointer_shortcuts: true,
        }
    }
}

/// Combined P2 capability view pairing a T2 snapshot with platform flags.
///
/// `supports_group` reports one boolean per [`UiP2Group`]; the subtitle group
/// is derived from the snapshot's T2 feature bits (requiring external subtitle
/// discovery and basic styling for group-level support), while the other six
/// groups use [`UiP2PlatformCapabilities`] directly. Granular subtitle and
/// track-switch helpers remain available on [`Self::snapshot`] and
/// [`Self::subtitle_capabilities`] for partial degradation. Missing bits/flags
/// default to unsupported and should hide/disable the related UI rather than
/// crash or silently fail.
#[derive(Debug, Clone, PartialEq)]
pub struct UiP2CapabilityView {
    /// Core T2 capability snapshot, including preserved unknown feature strings.
    pub snapshot: UiCapabilitySnapshot,
    /// Platform-level P2 flags not represented by T2 feature bits.
    pub platform: UiP2PlatformCapabilities,
}

impl UiP2CapabilityView {
    /// Build a combined view by cloning `snapshot` and retaining `platform`.
    pub fn from_snapshot(
        snapshot: &UiCapabilitySnapshot,
        platform: UiP2PlatformCapabilities,
    ) -> Self {
        Self {
            snapshot: snapshot.clone(),
            platform,
        }
    }

    /// Build a combined view from an owned snapshot and platform flags.
    pub fn new(snapshot: UiCapabilitySnapshot, platform: UiP2PlatformCapabilities) -> Self {
        Self { snapshot, platform }
    }

    /// Derived T2-based subtitle/audio-track capability group for this view.
    pub fn subtitle_capabilities(&self) -> UiP2SubtitleCapabilities {
        self.snapshot.p2_subtitle_capabilities()
    }

    /// True when both audio and subtitle track switching are supported by the
    /// core snapshot.
    pub fn supports_audio_subtitle_track_switching(&self) -> bool {
        self.snapshot.supports_audio_subtitle_track_switching()
    }

    /// Report whether one P2 group is supported by this combined view.
    ///
    /// * [`UiP2Group::SubtitleDiscoveryAndStyling`] requires external subtitle
    ///   discovery and basic styling T2 feature bits.
    /// * All other groups read their corresponding
    ///   [`UiP2PlatformCapabilities`] flag (default `false` when unknown).
    pub fn supports_group(&self, group: UiP2Group) -> bool {
        match group {
            UiP2Group::SubtitleDiscoveryAndStyling => self
                .subtitle_capabilities()
                .supports_discovery_and_styling(),
            UiP2Group::MediaLibrary => self.platform.media_library,
            UiP2Group::HistoryPlaylistsFavoritesSearch => {
                self.platform.history_playlists_favorites_search
            }
            UiP2Group::ThemesLocale => self.platform.themes_locale,
            UiP2Group::BackgroundAudioMiniPlayer => self.platform.background_audio_mini_player,
            UiP2Group::MediaSession => self.platform.media_session,
            UiP2Group::KeyboardPointerShortcuts => self.platform.keyboard_pointer_shortcuts,
        }
    }

    /// All supported P2 groups in canonical [`UiP2Group::ALL`] order.
    pub fn supported_groups(&self) -> Vec<UiP2Group> {
        UiP2Group::ALL
            .into_iter()
            .filter(|group| self.supports_group(*group))
            .collect()
    }

    /// All unsupported/degraded P2 groups in canonical [`UiP2Group::ALL`] order.
    pub fn unsupported_groups(&self) -> Vec<UiP2Group> {
        UiP2Group::ALL
            .into_iter()
            .filter(|group| !self.supports_group(*group))
            .collect()
    }
}

/// Canonical name of one of the 46 `lumina_core::PlaybackCommand` variants.
///
/// `as_str` uses snake_case names suitable for FFI/JSON command descriptors.
/// `from_str` additionally accepts equivalent camelCase/PascalCase spellings
/// (for example `setVolume` or `SetVolume`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiCommandName {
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
    SetSecondarySubtitleTrack,
    AddExternalSubtitle,
    SetSubtitleDelay,
    UpdateSubtitleStyle,
    SetHwDecMode,
    ResizeViewport,
    SeekChapter,
    SetAbLoop,
    TakeScreenshot,
    FrameStepForward,
    FrameStepBackward,
    SetVideoTransform,
    SetVideoAdjustments,
    SetDeinterlace,
    SetToneMapping,
    SetAudioDelay,
    SetAudioEqualizer,
    SetAudioDevice,
    RefreshAudioDevices,
    SetAudioNormalization,
    UpdateNetworkConfig,
    SetDeband,
    SetInterpolation,
    SetGlslShaders,
    SetSubtitleVisibility,
    SeekSubtitle,
    SetPreferredLanguages,
    SetReplayGain,
    SetGaplessAudio,
    SetAudioChannelMix,
    SetCrossfadeGain,
    SetVisualizerEnabled,
    SetSubtitleCodepage,
    SetVideoCrop,
}

impl UiCommandName {
    /// All 46 command names in the same order as `PlaybackCommand`.
    pub const ALL: [Self; 46] = [
        Self::Load,
        Self::Play,
        Self::Pause,
        Self::TogglePause,
        Self::Stop,
        Self::SeekAbsolute,
        Self::SeekRelative,
        Self::SetVolume,
        Self::SetMute,
        Self::SetSpeed,
        Self::SetAudioTrack,
        Self::SetSubtitleTrack,
        Self::SetSecondarySubtitleTrack,
        Self::AddExternalSubtitle,
        Self::SetSubtitleDelay,
        Self::UpdateSubtitleStyle,
        Self::SetHwDecMode,
        Self::ResizeViewport,
        Self::SeekChapter,
        Self::SetAbLoop,
        Self::TakeScreenshot,
        Self::FrameStepForward,
        Self::FrameStepBackward,
        Self::SetVideoTransform,
        Self::SetVideoAdjustments,
        Self::SetDeinterlace,
        Self::SetToneMapping,
        Self::SetAudioDelay,
        Self::SetAudioEqualizer,
        Self::SetAudioDevice,
        Self::RefreshAudioDevices,
        Self::SetAudioNormalization,
        Self::UpdateNetworkConfig,
        Self::SetDeband,
        Self::SetInterpolation,
        Self::SetGlslShaders,
        Self::SetSubtitleVisibility,
        Self::SeekSubtitle,
        Self::SetPreferredLanguages,
        Self::SetReplayGain,
        Self::SetGaplessAudio,
        Self::SetAudioChannelMix,
        Self::SetCrossfadeGain,
        Self::SetVisualizerEnabled,
        Self::SetSubtitleCodepage,
        Self::SetVideoCrop,
    ];

    /// Stable snake_case command descriptor name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Load => "load",
            Self::Play => "play",
            Self::Pause => "pause",
            Self::TogglePause => "toggle_pause",
            Self::Stop => "stop",
            Self::SeekAbsolute => "seek_absolute",
            Self::SeekRelative => "seek_relative",
            Self::SetVolume => "set_volume",
            Self::SetMute => "set_mute",
            Self::SetSpeed => "set_speed",
            Self::SetAudioTrack => "set_audio_track",
            Self::SetSubtitleTrack => "set_subtitle_track",
            Self::SetSecondarySubtitleTrack => "set_secondary_subtitle_track",
            Self::AddExternalSubtitle => "add_external_subtitle",
            Self::SetSubtitleDelay => "set_subtitle_delay",
            Self::UpdateSubtitleStyle => "update_subtitle_style",
            Self::SetHwDecMode => "set_hwdec_mode",
            Self::ResizeViewport => "resize_viewport",
            Self::SeekChapter => "seek_chapter",
            Self::SetAbLoop => "set_ab_loop",
            Self::TakeScreenshot => "take_screenshot",
            Self::FrameStepForward => "frame_step_forward",
            Self::FrameStepBackward => "frame_step_backward",
            Self::SetVideoTransform => "set_video_transform",
            Self::SetVideoAdjustments => "set_video_adjustments",
            Self::SetDeinterlace => "set_deinterlace",
            Self::SetToneMapping => "set_tone_mapping",
            Self::SetAudioDelay => "set_audio_delay",
            Self::SetAudioEqualizer => "set_audio_equalizer",
            Self::SetAudioDevice => "set_audio_device",
            Self::RefreshAudioDevices => "refresh_audio_devices",
            Self::SetAudioNormalization => "set_audio_normalization",
            Self::UpdateNetworkConfig => "update_network_config",
            Self::SetDeband => "set_deband",
            Self::SetInterpolation => "set_interpolation",
            Self::SetGlslShaders => "set_glsl_shaders",
            Self::SetSubtitleVisibility => "set_subtitle_visibility",
            Self::SeekSubtitle => "seek_subtitle",
            Self::SetPreferredLanguages => "set_preferred_languages",
            Self::SetReplayGain => "set_replay_gain",
            Self::SetGaplessAudio => "set_gapless_audio",
            Self::SetAudioChannelMix => "set_audio_channel_mix",
            Self::SetCrossfadeGain => "set_crossfade_gain",
            Self::SetVisualizerEnabled => "set_visualizer_enabled",
            Self::SetSubtitleCodepage => "set_subtitle_codepage",
            Self::SetVideoCrop => "set_video_crop",
        }
    }

    /// True for commands whose support depends on a dynamic parameter
    /// (`Load` source, `SetVolume` boost threshold, `SetSpeed` range or
    /// `SetHwDecMode` mode) rather than only the static feature table.
    pub const fn is_parameter_dependent(self) -> bool {
        matches!(
            self,
            Self::Load | Self::SetVolume | Self::SetSpeed | Self::SetHwDecMode
        )
    }

    /// Static feature bit required by this command, mirroring
    /// `PlaybackCommand::required_feature()` for statically gated commands.
    ///
    /// Baseline transport/seek/mute/viewport commands and parameter-dependent
    /// commands (`Load`, `SetVolume`, `SetSpeed`, `SetHwDecMode`) return
    /// `None` at the name level; [`UiCommand::required_feature`] performs the
    /// parameter-dependent mapping.
    pub const fn required_feature(self) -> Option<UiFeature> {
        match self {
            Self::SetAudioTrack => Some(UiFeature::AudioTrackSelection),
            Self::SetSubtitleTrack => Some(UiFeature::SubtitleTrackSelection),
            Self::SetSecondarySubtitleTrack => Some(UiFeature::SecondarySubtitle),
            Self::AddExternalSubtitle => Some(UiFeature::ExternalSubtitles),
            Self::SetSubtitleDelay => Some(UiFeature::SubtitleDelay),
            Self::UpdateSubtitleStyle => Some(UiFeature::SubtitleStyle),
            Self::SeekChapter => Some(UiFeature::Chapters),
            Self::SetAbLoop => Some(UiFeature::AbLoop),
            Self::TakeScreenshot => Some(UiFeature::Screenshot),
            Self::FrameStepForward | Self::FrameStepBackward => Some(UiFeature::FrameStep),
            Self::SetVideoTransform => Some(UiFeature::VideoTransform),
            Self::SetVideoAdjustments => Some(UiFeature::VideoAdjustments),
            Self::SetDeinterlace => Some(UiFeature::Deinterlace),
            Self::SetToneMapping => Some(UiFeature::ToneMapping),
            Self::SetAudioDelay => Some(UiFeature::AudioDelay),
            Self::SetAudioEqualizer => Some(UiFeature::AudioEqualizer),
            Self::SetAudioDevice | Self::RefreshAudioDevices => Some(UiFeature::AudioDevices),
            Self::SetAudioNormalization => Some(UiFeature::AudioNormalization),
            Self::UpdateNetworkConfig => Some(UiFeature::NetworkConfig),
            Self::SetDeband => Some(UiFeature::Deband),
            Self::SetInterpolation => Some(UiFeature::Interpolation),
            Self::SetGlslShaders => Some(UiFeature::GlslShaders),
            Self::SetSubtitleVisibility => Some(UiFeature::SubtitleVisibility),
            Self::SeekSubtitle => Some(UiFeature::SubtitleCueSeek),
            Self::SetPreferredLanguages => Some(UiFeature::PreferredLanguages),
            Self::SetReplayGain => Some(UiFeature::ReplayGain),
            Self::SetGaplessAudio => Some(UiFeature::GaplessAudio),
            Self::SetAudioChannelMix => Some(UiFeature::AudioChannelMix),
            Self::SetCrossfadeGain => Some(UiFeature::CrossfadeGain),
            Self::SetVisualizerEnabled => Some(UiFeature::Visualizer),
            Self::SetSubtitleCodepage => Some(UiFeature::SubtitleCodepage),
            Self::SetVideoCrop => Some(UiFeature::VideoCrop),
            Self::Load
            | Self::Play
            | Self::Pause
            | Self::TogglePause
            | Self::Stop
            | Self::SeekAbsolute
            | Self::SeekRelative
            | Self::SetVolume
            | Self::SetMute
            | Self::SetSpeed
            | Self::SetHwDecMode
            | Self::ResizeViewport => None,
        }
    }
}

impl fmt::Display for UiCommandName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for UiCommandName {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let key = command_key(value);
        if key.is_empty() {
            return Err(format!("unknown command name '{value}'"));
        }
        Self::ALL
            .into_iter()
            .find(|name| command_key(name.as_str()) == key)
            .ok_or_else(|| format!("unknown command name '{value}'"))
    }
}

fn command_key(value: &str) -> String {
    value
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .map(|ch| ch.to_ascii_lowercase())
        .collect()
}

/// Capability-relevant descriptor covering all 46 `PlaybackCommand` variants.
///
/// Non-capability payloads (seek targets, paths, style structs, etc.) are
/// intentionally omitted; only `Load` source kind, `SetVolume` percentage,
/// `SetSpeed` multiplier and `SetHwDecMode` mode influence capability checks.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum UiCommand {
    Load { source: UiSourceKind },
    Play,
    Pause,
    TogglePause,
    Stop,
    SeekAbsolute,
    SeekRelative,
    SetVolume(f64),
    SetMute,
    SetSpeed(f64),
    SetAudioTrack,
    SetSubtitleTrack,
    SetSecondarySubtitleTrack,
    AddExternalSubtitle,
    SetSubtitleDelay,
    UpdateSubtitleStyle,
    SetHwDecMode(UiHwDecMode),
    ResizeViewport,
    SeekChapter,
    SetAbLoop,
    TakeScreenshot,
    FrameStepForward,
    FrameStepBackward,
    SetVideoTransform,
    SetVideoAdjustments,
    SetDeinterlace,
    SetToneMapping,
    SetAudioDelay,
    SetAudioEqualizer,
    SetAudioDevice,
    RefreshAudioDevices,
    SetAudioNormalization,
    UpdateNetworkConfig,
    SetDeband,
    SetInterpolation,
    SetGlslShaders,
    SetSubtitleVisibility,
    SeekSubtitle,
    SetPreferredLanguages,
    SetReplayGain,
    SetGaplessAudio,
    SetAudioChannelMix,
    SetCrossfadeGain,
    SetVisualizerEnabled,
    SetSubtitleCodepage,
    SetVideoCrop,
}

impl UiCommand {
    /// Canonical name of this command descriptor.
    pub const fn name(self) -> UiCommandName {
        match self {
            Self::Load { .. } => UiCommandName::Load,
            Self::Play => UiCommandName::Play,
            Self::Pause => UiCommandName::Pause,
            Self::TogglePause => UiCommandName::TogglePause,
            Self::Stop => UiCommandName::Stop,
            Self::SeekAbsolute => UiCommandName::SeekAbsolute,
            Self::SeekRelative => UiCommandName::SeekRelative,
            Self::SetVolume(_) => UiCommandName::SetVolume,
            Self::SetMute => UiCommandName::SetMute,
            Self::SetSpeed(_) => UiCommandName::SetSpeed,
            Self::SetAudioTrack => UiCommandName::SetAudioTrack,
            Self::SetSubtitleTrack => UiCommandName::SetSubtitleTrack,
            Self::SetSecondarySubtitleTrack => UiCommandName::SetSecondarySubtitleTrack,
            Self::AddExternalSubtitle => UiCommandName::AddExternalSubtitle,
            Self::SetSubtitleDelay => UiCommandName::SetSubtitleDelay,
            Self::UpdateSubtitleStyle => UiCommandName::UpdateSubtitleStyle,
            Self::SetHwDecMode(_) => UiCommandName::SetHwDecMode,
            Self::ResizeViewport => UiCommandName::ResizeViewport,
            Self::SeekChapter => UiCommandName::SeekChapter,
            Self::SetAbLoop => UiCommandName::SetAbLoop,
            Self::TakeScreenshot => UiCommandName::TakeScreenshot,
            Self::FrameStepForward => UiCommandName::FrameStepForward,
            Self::FrameStepBackward => UiCommandName::FrameStepBackward,
            Self::SetVideoTransform => UiCommandName::SetVideoTransform,
            Self::SetVideoAdjustments => UiCommandName::SetVideoAdjustments,
            Self::SetDeinterlace => UiCommandName::SetDeinterlace,
            Self::SetToneMapping => UiCommandName::SetToneMapping,
            Self::SetAudioDelay => UiCommandName::SetAudioDelay,
            Self::SetAudioEqualizer => UiCommandName::SetAudioEqualizer,
            Self::SetAudioDevice => UiCommandName::SetAudioDevice,
            Self::RefreshAudioDevices => UiCommandName::RefreshAudioDevices,
            Self::SetAudioNormalization => UiCommandName::SetAudioNormalization,
            Self::UpdateNetworkConfig => UiCommandName::UpdateNetworkConfig,
            Self::SetDeband => UiCommandName::SetDeband,
            Self::SetInterpolation => UiCommandName::SetInterpolation,
            Self::SetGlslShaders => UiCommandName::SetGlslShaders,
            Self::SetSubtitleVisibility => UiCommandName::SetSubtitleVisibility,
            Self::SeekSubtitle => UiCommandName::SeekSubtitle,
            Self::SetPreferredLanguages => UiCommandName::SetPreferredLanguages,
            Self::SetReplayGain => UiCommandName::SetReplayGain,
            Self::SetGaplessAudio => UiCommandName::SetGaplessAudio,
            Self::SetAudioChannelMix => UiCommandName::SetAudioChannelMix,
            Self::SetCrossfadeGain => UiCommandName::SetCrossfadeGain,
            Self::SetVisualizerEnabled => UiCommandName::SetVisualizerEnabled,
            Self::SetSubtitleCodepage => UiCommandName::SetSubtitleCodepage,
            Self::SetVideoCrop => UiCommandName::SetVideoCrop,
        }
    }

    /// Feature bit required by this command descriptor under merged
    /// `PlaybackCommand::required_feature()` semantics.
    ///
    /// `Load` maps its source kind; `SetVolume` requires `volume_boost` only
    /// above `100%`; baseline and `SetSpeed`/`SetHwDecMode` commands return
    /// `None`.
    pub fn required_feature(&self) -> Option<UiFeature> {
        match self {
            Self::Load { source } => Some(source.required_feature()),
            Self::SetVolume(volume) => (*volume > DEFAULT_VOLUME).then_some(UiFeature::VolumeBoost),
            Self::Play
            | Self::Pause
            | Self::TogglePause
            | Self::Stop
            | Self::SeekAbsolute
            | Self::SeekRelative
            | Self::SetMute
            | Self::SetSpeed(_)
            | Self::SetHwDecMode(_)
            | Self::ResizeViewport => None,
            _ => self.name().required_feature(),
        }
    }
}

/// Normalized effective command returned when [`UiCapabilitySnapshot::normalize_command`]
/// succeeds.
#[derive(Debug, Clone, PartialEq)]
pub struct UiNormalizedCommand {
    /// Canonical command name.
    pub name: UiCommandName,
    /// Source kind for `Load`.
    pub source: Option<UiSourceKind>,
    /// Effective clamped volume percentage for `SetVolume`.
    pub volume: Option<f64>,
    /// Effective clamped/rounded speed for `SetSpeed`.
    pub speed: Option<f64>,
    /// Effective hwdec mode for `SetHwDecMode`.
    pub hwdec_mode: Option<UiHwDecMode>,
    /// True when the effective value differs from the requested value (for
    /// example an out-of-range volume/speed or non-finite fallback).
    pub clamped: bool,
}

/// Reason a command descriptor was rejected by a capability snapshot.
#[derive(Debug, Clone, PartialEq)]
pub enum UiCommandRejection {
    /// A statically feature-gated command is missing its feature bit.
    MissingFeature(UiFeature),
    /// `Load` requested an unsupported source kind.
    UnsupportedSource(UiSourceKind),
    /// `SetHwDecMode` requested a mode not advertised by the snapshot.
    UnsupportedHwDecMode(UiHwDecMode),
}

impl UiCommandRejection {
    /// Feature bit associated with the rejection, when one exists.
    pub const fn feature(&self) -> Option<UiFeature> {
        match self {
            Self::MissingFeature(feature) => Some(*feature),
            Self::UnsupportedSource(source) => Some(source.required_feature()),
            Self::UnsupportedHwDecMode(_) => None,
        }
    }
}

/// Result of normalizing one command against a [`UiCapabilitySnapshot`].
#[derive(Debug, Clone, PartialEq)]
pub enum UiCommandResolution {
    /// Command is supported; carries the effective normalized request.
    Supported(UiNormalizedCommand),
    /// Command is not supported by this snapshot.
    Unsupported(UiCommandRejection),
}

impl UiCommandResolution {
    /// True when the command is supported (possibly after clamping).
    pub const fn is_supported(&self) -> bool {
        matches!(self, Self::Supported(_))
    }

    /// Borrow the normalized command when supported.
    pub const fn normalized(&self) -> Option<&UiNormalizedCommand> {
        match self {
            Self::Supported(command) => Some(command),
            Self::Unsupported(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_FEATURE_STRINGS: [&str; 39] = [
        "file_descriptor_source",
        "network_uri_source",
        "local_path_source",
        "volume_boost",
        "audio_track_selection",
        "subtitle_track_selection",
        "secondary_subtitle",
        "external_subtitles",
        "subtitle_delay",
        "subtitle_style",
        "subtitle_visibility",
        "subtitle_codepage",
        "subtitle_cue_seek",
        "preferred_languages",
        "chapters",
        "ab_loop",
        "screenshot",
        "frame_step",
        "video_transform",
        "video_crop",
        "video_adjustments",
        "deinterlace",
        "tone_mapping",
        "deband",
        "interpolation",
        "glsl_shaders",
        "audio_delay",
        "audio_equalizer",
        "audio_devices",
        "audio_normalization",
        "replay_gain",
        "gapless_audio",
        "audio_channel_mix",
        "crossfade_gain",
        "visualizer",
        "network_config",
        "live_metadata",
        "stats",
        "active_subtitle_cue",
    ];

    fn snapshot_with(features: &[UiFeature]) -> UiCapabilitySnapshot {
        UiCapabilitySnapshot {
            features: features.to_vec(),
            ..UiCapabilitySnapshot::default()
        }
        .sanitized()
    }

    fn sample_command(name: UiCommandName) -> UiCommand {
        match name {
            UiCommandName::Load => UiCommand::Load {
                source: UiSourceKind::LocalPath,
            },
            UiCommandName::Play => UiCommand::Play,
            UiCommandName::Pause => UiCommand::Pause,
            UiCommandName::TogglePause => UiCommand::TogglePause,
            UiCommandName::Stop => UiCommand::Stop,
            UiCommandName::SeekAbsolute => UiCommand::SeekAbsolute,
            UiCommandName::SeekRelative => UiCommand::SeekRelative,
            UiCommandName::SetVolume => UiCommand::SetVolume(50.0),
            UiCommandName::SetMute => UiCommand::SetMute,
            UiCommandName::SetSpeed => UiCommand::SetSpeed(1.0),
            UiCommandName::SetAudioTrack => UiCommand::SetAudioTrack,
            UiCommandName::SetSubtitleTrack => UiCommand::SetSubtitleTrack,
            UiCommandName::SetSecondarySubtitleTrack => UiCommand::SetSecondarySubtitleTrack,
            UiCommandName::AddExternalSubtitle => UiCommand::AddExternalSubtitle,
            UiCommandName::SetSubtitleDelay => UiCommand::SetSubtitleDelay,
            UiCommandName::UpdateSubtitleStyle => UiCommand::UpdateSubtitleStyle,
            UiCommandName::SetHwDecMode => UiCommand::SetHwDecMode(UiHwDecMode::AutoSafe),
            UiCommandName::ResizeViewport => UiCommand::ResizeViewport,
            UiCommandName::SeekChapter => UiCommand::SeekChapter,
            UiCommandName::SetAbLoop => UiCommand::SetAbLoop,
            UiCommandName::TakeScreenshot => UiCommand::TakeScreenshot,
            UiCommandName::FrameStepForward => UiCommand::FrameStepForward,
            UiCommandName::FrameStepBackward => UiCommand::FrameStepBackward,
            UiCommandName::SetVideoTransform => UiCommand::SetVideoTransform,
            UiCommandName::SetVideoAdjustments => UiCommand::SetVideoAdjustments,
            UiCommandName::SetDeinterlace => UiCommand::SetDeinterlace,
            UiCommandName::SetToneMapping => UiCommand::SetToneMapping,
            UiCommandName::SetAudioDelay => UiCommand::SetAudioDelay,
            UiCommandName::SetAudioEqualizer => UiCommand::SetAudioEqualizer,
            UiCommandName::SetAudioDevice => UiCommand::SetAudioDevice,
            UiCommandName::RefreshAudioDevices => UiCommand::RefreshAudioDevices,
            UiCommandName::SetAudioNormalization => UiCommand::SetAudioNormalization,
            UiCommandName::UpdateNetworkConfig => UiCommand::UpdateNetworkConfig,
            UiCommandName::SetDeband => UiCommand::SetDeband,
            UiCommandName::SetInterpolation => UiCommand::SetInterpolation,
            UiCommandName::SetGlslShaders => UiCommand::SetGlslShaders,
            UiCommandName::SetSubtitleVisibility => UiCommand::SetSubtitleVisibility,
            UiCommandName::SeekSubtitle => UiCommand::SeekSubtitle,
            UiCommandName::SetPreferredLanguages => UiCommand::SetPreferredLanguages,
            UiCommandName::SetReplayGain => UiCommand::SetReplayGain,
            UiCommandName::SetGaplessAudio => UiCommand::SetGaplessAudio,
            UiCommandName::SetAudioChannelMix => UiCommand::SetAudioChannelMix,
            UiCommandName::SetCrossfadeGain => UiCommand::SetCrossfadeGain,
            UiCommandName::SetVisualizerEnabled => UiCommand::SetVisualizerEnabled,
            UiCommandName::SetSubtitleCodepage => UiCommand::SetSubtitleCodepage,
            UiCommandName::SetVideoCrop => UiCommand::SetVideoCrop,
        }
    }

    #[test]
    fn all_39_features_roundtrip_and_match_expected_identifiers() {
        assert_eq!(UiFeature::ALL.len(), 39);
        assert_eq!(EXPECTED_FEATURE_STRINGS.len(), 39);
        for (feature, expected) in UiFeature::ALL.into_iter().zip(EXPECTED_FEATURE_STRINGS) {
            assert_eq!(feature.as_str(), expected);
            assert_eq!(feature.to_string(), expected);
            assert_eq!(feature.as_str().parse::<UiFeature>().unwrap(), feature);
            assert_eq!(
                format!("  {}  ", expected.to_ascii_uppercase())
                    .parse::<UiFeature>()
                    .unwrap(),
                feature
            );
        }
        // Unique canonical strings.
        let mut strings = EXPECTED_FEATURE_STRINGS.to_vec();
        strings.sort_unstable();
        strings.dedup();
        assert_eq!(strings.len(), 39);
    }

    #[test]
    fn unknown_feature_strings_are_rejected_individually_and_ignored_in_lists() {
        assert!("future_feature".parse::<UiFeature>().is_err());
        assert!("".parse::<UiFeature>().is_err());

        let snapshot = UiCapabilitySnapshot::from_feature_strings([
            " screenshot ",
            "future_feature",
            "SCREENSHOT",
            "  ",
            "future_feature",
            "another_future",
            "stats",
        ]);
        assert_eq!(
            snapshot.features,
            vec![UiFeature::Screenshot, UiFeature::Stats]
        );
        assert_eq!(
            snapshot.unknown_features,
            vec!["another_future".to_string(), "future_feature".to_string()]
        );
        assert!(snapshot.has_unknown_features());
        assert!(snapshot.supports_feature_str("screenshot"));
        assert!(!snapshot.supports_feature_str("future_feature"));
        assert!(snapshot.declares_feature("future_feature"));
        assert!(!snapshot.declares_feature("unknown_elsewhere"));
    }

    #[test]
    fn default_snapshot_is_baseline_only_and_legacy_hwdec_permissive() {
        let snapshot = UiCapabilitySnapshot::default();
        assert!(snapshot.features.is_empty());
        assert!(snapshot.unknown_features.is_empty());
        assert!(snapshot.hwdec_modes.is_empty());
        assert_eq!(snapshot.volume_min, 0.0);
        assert_eq!(snapshot.volume_max, 150.0);
        assert_eq!(snapshot.speed_min, 0.25);
        assert_eq!(snapshot.speed_max, 4.0);
        assert_eq!(snapshot.revision, 0);
        assert_eq!(snapshot, snapshot.clone().sanitized());

        for feature in UiFeature::ALL {
            assert!(!snapshot.supports_feature(feature));
        }
        for mode in UiHwDecMode::ALL {
            assert!(snapshot.supports_hwdec_mode(mode));
            assert_eq!(snapshot.resolve_hwdec_mode(mode), mode);
        }
        assert_eq!(snapshot.effective_hwdec_modes(), UiHwDecMode::ALL.to_vec());
        assert_eq!(snapshot.volume_min, 0.0);
        assert_eq!(snapshot.effective_volume_range(), (0.0, 100.0));
        assert_eq!(snapshot.effective_speed_range(), (0.25, 4.0));
        assert_eq!(snapshot.volume_min, 0.0);
    }

    #[test]
    fn sanitized_canonicalizes_features_hwdec_and_clamps_invalid_bounds() {
        let snapshot = UiCapabilitySnapshot {
            features: vec![
                UiFeature::Stats,
                UiFeature::Screenshot,
                UiFeature::Stats,
                UiFeature::LocalPathSource,
            ],
            unknown_features: vec![
                " zeta ".to_string(),
                "".to_string(),
                "screenshot".to_string(),
                "alpha".to_string(),
                "alpha".to_string(),
            ],
            hwdec_modes: vec![UiHwDecMode::Off, UiHwDecMode::AutoSafe, UiHwDecMode::Off],
            volume_min: -50.0,
            volume_max: 999.0,
            speed_min: f64::NAN,
            speed_max: 3.0,
            revision: 7,
        }
        .sanitized();
        assert_eq!(
            snapshot.features,
            vec![
                UiFeature::LocalPathSource,
                UiFeature::Screenshot,
                UiFeature::Stats
            ]
        );
        assert_eq!(
            snapshot.unknown_features,
            vec!["alpha".to_string(), "zeta".to_string()]
        );
        assert_eq!(
            snapshot.hwdec_modes,
            vec![UiHwDecMode::AutoSafe, UiHwDecMode::Off]
        );
        assert_eq!((snapshot.volume_min, snapshot.volume_max), (0.0, 150.0));
        assert_eq!((snapshot.speed_min, snapshot.speed_max), (0.25, 4.0));
        assert_eq!(snapshot.revision, 7);
    }

    #[test]
    fn invalid_volume_and_speed_bounds_fall_back_safely() {
        let snapshot = UiCapabilitySnapshot {
            volume_min: 120.0,
            volume_max: 80.0,
            speed_min: 0.0,
            speed_max: -1.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        // min wins, max clamps up to min.
        assert_eq!((snapshot.volume_min, snapshot.volume_max), (120.0, 120.0));
        assert_eq!((snapshot.speed_min, snapshot.speed_max), (0.25, 4.0));

        let nan_snapshot = UiCapabilitySnapshot {
            volume_min: f64::NEG_INFINITY,
            volume_max: f64::INFINITY,
            speed_min: 10.0,
            speed_max: 20.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert_eq!(
            (nan_snapshot.volume_min, nan_snapshot.volume_max),
            (0.0, 150.0)
        );
        assert_eq!((nan_snapshot.speed_min, nan_snapshot.speed_max), (4.0, 4.0));

        let reversed_speed = UiCapabilitySnapshot {
            speed_min: 2.0,
            speed_max: 1.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert_eq!(
            (reversed_speed.speed_min, reversed_speed.speed_max),
            (0.25, 4.0)
        );

        let narrow = UiCapabilitySnapshot {
            speed_min: 0.5,
            speed_max: 2.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert_eq!((narrow.speed_min, narrow.speed_max), (0.5, 2.0));
    }

    #[test]
    fn from_parts_parses_hwdec_strings_and_preserves_revision_and_unknowns() {
        let snapshot = UiCapabilitySnapshot::from_parts(
            ["local_path_source", "volume_boost", "future_capability"],
            ["off", "not-a-mode", "AUTO", "off"],
            f64::NAN,
            100.0,
            0.5,
            2.0,
            3,
        );
        assert_eq!(
            snapshot.features,
            vec![UiFeature::LocalPathSource, UiFeature::VolumeBoost]
        );
        assert_eq!(
            snapshot.unknown_features,
            vec!["future_capability".to_string()]
        );
        assert_eq!(
            snapshot.hwdec_modes,
            vec![UiHwDecMode::AutoSafe, UiHwDecMode::Off]
        );
        assert_eq!((snapshot.volume_min, snapshot.volume_max), (0.0, 100.0));
        assert_eq!((snapshot.speed_min, snapshot.speed_max), (0.5, 2.0));
        assert_eq!(snapshot.revision, 3);
    }

    #[test]
    fn hwdec_modes_canonical_order_strings_and_aliases_match_core() {
        assert_eq!(
            UiHwDecMode::ALL
                .iter()
                .map(|mode| mode.as_str())
                .collect::<Vec<_>>(),
            vec![
                "auto-safe",
                "vaapi",
                "nvdec",
                "vulkan",
                "videotoolbox",
                "d3d11va",
                "off",
            ]
        );
        let d3d11va_index = UiHwDecMode::ALL
            .iter()
            .position(|mode| *mode == UiHwDecMode::D3d11va)
            .expect("D3d11va must be in ALL");
        let off_index = UiHwDecMode::ALL
            .iter()
            .position(|mode| *mode == UiHwDecMode::Off)
            .expect("Off must be in ALL");
        assert_eq!(d3d11va_index + 1, off_index);
        assert_eq!(UiHwDecMode::D3d11va.as_str(), "d3d11va");
        assert_eq!(UiHwDecMode::D3d11va.to_string(), "d3d11va");

        for mode in UiHwDecMode::ALL {
            assert_eq!(mode.as_str().parse::<UiHwDecMode>().unwrap(), mode);
            assert_eq!(format!("{mode}").parse::<UiHwDecMode>().unwrap(), mode);
        }
        for (raw, mode) in [
            ("auto", UiHwDecMode::AutoSafe),
            ("auto_safe", UiHwDecMode::AutoSafe),
            ("va-api", UiHwDecMode::VaApi),
            ("vaapi-copy", UiHwDecMode::VaApi),
            ("cuda", UiHwDecMode::NvDec),
            ("vulkan-video", UiHwDecMode::Vulkan),
            ("vt", UiHwDecMode::VideoToolbox),
            ("h264-videotoolbox", UiHwDecMode::VideoToolbox),
            ("d3d11va", UiHwDecMode::D3d11va),
            ("d3d11va-copy", UiHwDecMode::D3d11va),
            ("d3d11va_copy", UiHwDecMode::D3d11va),
            ("D3D11VA", UiHwDecMode::D3d11va),
            ("D3D11VA-COPY", UiHwDecMode::D3d11va),
            ("d3d11", UiHwDecMode::D3d11va),
            ("d3d11_va", UiHwDecMode::D3d11va),
            (" D3d11-Va ", UiHwDecMode::D3d11va),
            ("no", UiHwDecMode::Off),
            ("software", UiHwDecMode::Off),
        ] {
            assert_eq!(raw.parse::<UiHwDecMode>().unwrap(), mode, "alias {raw:?}");
        }
        let unknown = "metal".parse::<UiHwDecMode>().unwrap_err();
        assert_eq!(
            unknown,
            "unknown hwdec mode 'metal' (expected auto-safe, vaapi, nvdec, vulkan, videotoolbox, d3d11va or off)"
        );
        assert!("metal".parse::<UiHwDecMode>().is_err());
        assert!("".parse::<UiHwDecMode>().is_err());
    }

    #[test]
    fn old_six_mode_payloads_stay_compatible_and_d3d11va_capabilities_work() {
        // Payloads produced before D3d11va existed parse with the same modes
        // and never gain D3d11va support implicitly.
        let legacy = UiCapabilitySnapshot::from_parts(
            ["local_path_source"],
            ["auto-safe", "videotoolbox", "off"],
            0.0,
            150.0,
            0.25,
            4.0,
            2,
        );
        assert_eq!(
            legacy.hwdec_modes,
            vec![
                UiHwDecMode::AutoSafe,
                UiHwDecMode::VideoToolbox,
                UiHwDecMode::Off,
            ]
        );
        assert!(legacy.supports_hwdec_mode(UiHwDecMode::AutoSafe));
        assert!(legacy.supports_hwdec_mode(UiHwDecMode::VideoToolbox));
        assert!(legacy.supports_hwdec_mode(UiHwDecMode::Off));
        assert!(!legacy.supports_hwdec_mode(UiHwDecMode::D3d11va));
        assert_eq!(
            legacy.resolve_hwdec_mode(UiHwDecMode::D3d11va),
            UiHwDecMode::AutoSafe
        );

        // Alias strings parse and deduplicate in canonical ALL order with
        // D3d11va immediately before Off.
        let with_d3d = UiCapabilitySnapshot::from_parts(
            std::iter::empty::<&str>(),
            ["off", "D3D11VA_COPY", "d3d11", "auto-safe", "off"],
            0.0,
            150.0,
            0.25,
            4.0,
            0,
        );
        assert_eq!(
            with_d3d.hwdec_modes,
            vec![
                UiHwDecMode::AutoSafe,
                UiHwDecMode::D3d11va,
                UiHwDecMode::Off,
            ]
        );
        assert!(with_d3d.supports_hwdec_mode(UiHwDecMode::D3d11va));
        assert!(!with_d3d.supports_hwdec_mode(UiHwDecMode::VaApi));
        assert_eq!(
            with_d3d.effective_hwdec_modes(),
            vec![
                UiHwDecMode::AutoSafe,
                UiHwDecMode::D3d11va,
                UiHwDecMode::Off,
            ]
        );
        assert_eq!(
            with_d3d.resolve_hwdec_mode(UiHwDecMode::D3d11va),
            UiHwDecMode::D3d11va
        );
        assert_eq!(
            with_d3d.resolve_hwdec_mode(UiHwDecMode::VaApi),
            UiHwDecMode::AutoSafe
        );
        assert!(with_d3d.supports_command(&UiCommand::SetHwDecMode(UiHwDecMode::D3d11va)));
        let normalized = with_d3d.normalize_command(&UiCommand::SetHwDecMode(UiHwDecMode::D3d11va));
        assert_eq!(
            normalized.normalized().unwrap().hwdec_mode,
            Some(UiHwDecMode::D3d11va)
        );
        let rejected = legacy.normalize_command(&UiCommand::SetHwDecMode(UiHwDecMode::D3d11va));
        assert!(matches!(
            rejected,
            UiCommandResolution::Unsupported(UiCommandRejection::UnsupportedHwDecMode(
                UiHwDecMode::D3d11va
            ))
        ));

        // Unknown strings remain safely ignored by from_parts and forward
        // compatible without panicking.
        let with_unknown = UiCapabilitySnapshot::from_parts(
            std::iter::empty::<&str>(),
            ["d3d11va", "future-hwdec-mode", "off"],
            0.0,
            150.0,
            0.25,
            4.0,
            0,
        );
        assert_eq!(
            with_unknown.hwdec_modes,
            vec![UiHwDecMode::D3d11va, UiHwDecMode::Off]
        );

        // Sanitizing manual hwdec lists keeps canonical order with D3d11va
        // before Off.
        let sanitized = UiCapabilitySnapshot {
            hwdec_modes: vec![
                UiHwDecMode::Off,
                UiHwDecMode::D3d11va,
                UiHwDecMode::AutoSafe,
                UiHwDecMode::D3d11va,
            ],
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert_eq!(
            sanitized.hwdec_modes,
            vec![
                UiHwDecMode::AutoSafe,
                UiHwDecMode::D3d11va,
                UiHwDecMode::Off,
            ]
        );
        assert_eq!(UiHwDecMode::ALL.len(), 7);
    }

    #[test]
    fn hwdec_modes_roundtrip_aliases_and_resolve_unsupported() {
        for mode in UiHwDecMode::ALL {
            assert_eq!(mode.as_str().parse::<UiHwDecMode>().unwrap(), mode);
            assert_eq!(format!("{mode}").parse::<UiHwDecMode>().unwrap(), mode);
        }
        for (raw, mode) in [
            ("auto", UiHwDecMode::AutoSafe),
            ("auto_safe", UiHwDecMode::AutoSafe),
            ("va-api", UiHwDecMode::VaApi),
            ("vaapi-copy", UiHwDecMode::VaApi),
            ("cuda", UiHwDecMode::NvDec),
            ("vulkan-video", UiHwDecMode::Vulkan),
            ("vt", UiHwDecMode::VideoToolbox),
            ("h264-videotoolbox", UiHwDecMode::VideoToolbox),
            ("no", UiHwDecMode::Off),
            ("software", UiHwDecMode::Off),
        ] {
            assert_eq!(raw.parse::<UiHwDecMode>().unwrap(), mode);
        }
        assert!("metal".parse::<UiHwDecMode>().is_err());

        let snapshot = snapshot_with(&[]);
        let limited = UiCapabilitySnapshot {
            hwdec_modes: vec![UiHwDecMode::Off],
            ..snapshot
        }
        .sanitized();
        assert!(!limited.supports_hwdec_mode(UiHwDecMode::AutoSafe));
        assert!(limited.supports_hwdec_mode(UiHwDecMode::Off));
        assert_eq!(limited.effective_hwdec_modes(), vec![UiHwDecMode::Off]);
        assert_eq!(
            limited.resolve_hwdec_mode(UiHwDecMode::NvDec),
            UiHwDecMode::Off
        );
        // AutoSafe is preferred when resolving unsupported modes.
        let both = UiCapabilitySnapshot {
            hwdec_modes: vec![UiHwDecMode::Off, UiHwDecMode::AutoSafe],
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert_eq!(
            both.resolve_hwdec_mode(UiHwDecMode::VaApi),
            UiHwDecMode::AutoSafe
        );
    }

    #[test]
    fn source_gating_handles_kinds_strings_and_file_uris() {
        let snapshot = snapshot_with(&[UiFeature::LocalPathSource]);
        assert!(snapshot.supports_local_path_source());
        assert!(!snapshot.supports_network_uri_source());
        assert!(!snapshot.supports_file_descriptor_source());
        assert!(snapshot.supports_source_kind(UiSourceKind::LocalPath));
        assert!(!snapshot.supports_source_kind(UiSourceKind::NetworkUri));
        assert!(snapshot.supports_source_str("local_path"));
        assert!(snapshot.supports_source_str("localPath"));
        assert!(!snapshot.supports_source_str("network_uri"));
        assert!(!snapshot.supports_source_str("unknown"));
        assert!(snapshot.supports_uri("file:///tmp/movie.mkv"));
        assert!(snapshot.supports_uri("  FILE:///tmp/movie.mkv"));
        assert!(!snapshot.supports_uri("https://example.com/movie.mkv"));

        let all_sources = snapshot_with(&[
            UiFeature::LocalPathSource,
            UiFeature::NetworkUriSource,
            UiFeature::FileDescriptorSource,
        ]);
        for kind in UiSourceKind::ALL {
            assert!(all_sources.supports_source_kind(kind));
            assert_eq!(kind.as_str().parse::<UiSourceKind>().unwrap(), kind);
        }
        assert!(all_sources.supports_network_uri_source());
        assert!(all_sources.supports_file_descriptor_source());
        assert_eq!(
            UiSourceKind::from_uri("rtsp://example/live"),
            UiSourceKind::NetworkUri
        );
    }

    #[test]
    fn volume_boost_gating_and_normalization_cover_edge_cases() {
        // No boost: effective max is capped at 100 even if bounds claim 150.
        let no_boost = snapshot_with(&[UiFeature::LocalPathSource]);
        assert!(!no_boost.supports_volume_boost());
        assert!(!no_boost.supports_volume_above_100());
        assert_eq!(no_boost.effective_volume_range(), (0.0, 100.0));
        assert!(no_boost.supports_volume(50.0));
        assert!(no_boost.supports_volume(100.0));
        assert!(!no_boost.supports_volume(120.0));
        assert!(!no_boost.supports_volume(f64::NAN));
        assert_eq!(no_boost.normalize_volume(120.0), 100.0);
        assert_eq!(no_boost.normalize_volume(-10.0), 0.0);
        assert_eq!(no_boost.normalize_volume(f64::NAN), 100.0);
        assert_eq!(no_boost.normalize_volume(f64::INFINITY), 100.0);

        let boost = snapshot_with(&[UiFeature::VolumeBoost]);
        assert!(boost.supports_volume_boost());
        assert!(boost.supports_volume_above_100());
        assert_eq!(boost.effective_volume_range(), (0.0, 150.0));
        assert!(boost.supports_volume(150.0));
        assert!(!boost.supports_volume(150.01));
        assert_eq!(boost.normalize_volume(200.0), 150.0);
        assert_eq!(boost.normalize_volume(f64::NAN), 100.0);

        // Boost declared but max bounded to 100 cannot exceed 100.
        let limited_boost = UiCapabilitySnapshot {
            features: vec![UiFeature::VolumeBoost],
            volume_max: 100.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert!(limited_boost.supports_volume_boost());
        assert!(!limited_boost.supports_volume_above_100());
        assert_eq!(limited_boost.effective_volume_range(), (0.0, 100.0));
        assert_eq!(limited_boost.normalize_volume(130.0), 100.0);

        // Narrow non-zero range clamps both sides and non-finite fallback.
        let narrow = UiCapabilitySnapshot {
            volume_min: 20.0,
            volume_max: 60.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert_eq!(narrow.normalize_volume(0.0), 20.0);
        assert_eq!(narrow.normalize_volume(100.0), 60.0);
        assert_eq!(narrow.normalize_volume(f64::NAN), 60.0);
        assert!(narrow.supports_volume(30.0));
        assert!(!narrow.supports_volume(10.0));
    }

    #[test]
    fn speed_normalization_rounds_and_clamps_edge_cases() {
        let snapshot = UiCapabilitySnapshot {
            speed_min: 0.5,
            speed_max: 2.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert_eq!(snapshot.effective_speed_range(), (0.5, 2.0));
        assert!(snapshot.supports_speed(1.5));
        assert!(!snapshot.supports_speed(0.25));
        assert!(!snapshot.supports_speed(f64::NAN));
        assert_eq!(snapshot.normalize_speed(0.1), 0.5);
        assert_eq!(snapshot.normalize_speed(3.0), 2.0);
        assert_eq!(snapshot.normalize_speed(1.234), 1.23);
        assert_eq!(snapshot.normalize_speed(1.236), 1.24);
        assert_eq!(snapshot.normalize_speed(f64::NAN), 1.0);
        assert_eq!(snapshot.normalize_speed(f64::INFINITY), 1.0);

        let tiny = UiCapabilitySnapshot {
            speed_min: 0.5,
            speed_max: 0.5,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert_eq!(tiny.normalize_speed(f64::NAN), 0.5);
        assert_eq!(tiny.normalize_speed(4.0), 0.5);
    }

    #[test]
    fn all_46_command_names_roundtrip_and_parse_variants() {
        assert_eq!(UiCommandName::ALL.len(), 46);
        let mut names = UiCommandName::ALL
            .iter()
            .map(|name| name.as_str())
            .collect::<Vec<_>>();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 46);

        for name in UiCommandName::ALL {
            assert_eq!(name.as_str().parse::<UiCommandName>().unwrap(), name);
            assert_eq!(format!("{name}").parse::<UiCommandName>().unwrap(), name);
            let descriptor = sample_command(name);
            assert_eq!(descriptor.name(), name);
        }
        assert_eq!(
            "SetVolume".parse::<UiCommandName>().unwrap(),
            UiCommandName::SetVolume
        );
        assert_eq!(
            "setVolume".parse::<UiCommandName>().unwrap(),
            UiCommandName::SetVolume
        );
        assert_eq!(
            "set-volume".parse::<UiCommandName>().unwrap(),
            UiCommandName::SetVolume
        );
        assert_eq!(
            "SetHwDecMode".parse::<UiCommandName>().unwrap(),
            UiCommandName::SetHwDecMode
        );
        assert!("".parse::<UiCommandName>().is_err());
        assert!("not_a_command".parse::<UiCommandName>().is_err());
    }

    #[test]
    fn command_required_feature_matches_core_mapping() {
        let expected: [(UiCommandName, Option<UiFeature>); 46] = [
            (UiCommandName::Load, None),
            (UiCommandName::Play, None),
            (UiCommandName::Pause, None),
            (UiCommandName::TogglePause, None),
            (UiCommandName::Stop, None),
            (UiCommandName::SeekAbsolute, None),
            (UiCommandName::SeekRelative, None),
            (UiCommandName::SetVolume, None),
            (UiCommandName::SetMute, None),
            (UiCommandName::SetSpeed, None),
            (
                UiCommandName::SetAudioTrack,
                Some(UiFeature::AudioTrackSelection),
            ),
            (
                UiCommandName::SetSubtitleTrack,
                Some(UiFeature::SubtitleTrackSelection),
            ),
            (
                UiCommandName::SetSecondarySubtitleTrack,
                Some(UiFeature::SecondarySubtitle),
            ),
            (
                UiCommandName::AddExternalSubtitle,
                Some(UiFeature::ExternalSubtitles),
            ),
            (
                UiCommandName::SetSubtitleDelay,
                Some(UiFeature::SubtitleDelay),
            ),
            (
                UiCommandName::UpdateSubtitleStyle,
                Some(UiFeature::SubtitleStyle),
            ),
            (UiCommandName::SetHwDecMode, None),
            (UiCommandName::ResizeViewport, None),
            (UiCommandName::SeekChapter, Some(UiFeature::Chapters)),
            (UiCommandName::SetAbLoop, Some(UiFeature::AbLoop)),
            (UiCommandName::TakeScreenshot, Some(UiFeature::Screenshot)),
            (UiCommandName::FrameStepForward, Some(UiFeature::FrameStep)),
            (UiCommandName::FrameStepBackward, Some(UiFeature::FrameStep)),
            (
                UiCommandName::SetVideoTransform,
                Some(UiFeature::VideoTransform),
            ),
            (
                UiCommandName::SetVideoAdjustments,
                Some(UiFeature::VideoAdjustments),
            ),
            (UiCommandName::SetDeinterlace, Some(UiFeature::Deinterlace)),
            (UiCommandName::SetToneMapping, Some(UiFeature::ToneMapping)),
            (UiCommandName::SetAudioDelay, Some(UiFeature::AudioDelay)),
            (
                UiCommandName::SetAudioEqualizer,
                Some(UiFeature::AudioEqualizer),
            ),
            (UiCommandName::SetAudioDevice, Some(UiFeature::AudioDevices)),
            (
                UiCommandName::RefreshAudioDevices,
                Some(UiFeature::AudioDevices),
            ),
            (
                UiCommandName::SetAudioNormalization,
                Some(UiFeature::AudioNormalization),
            ),
            (
                UiCommandName::UpdateNetworkConfig,
                Some(UiFeature::NetworkConfig),
            ),
            (UiCommandName::SetDeband, Some(UiFeature::Deband)),
            (
                UiCommandName::SetInterpolation,
                Some(UiFeature::Interpolation),
            ),
            (UiCommandName::SetGlslShaders, Some(UiFeature::GlslShaders)),
            (
                UiCommandName::SetSubtitleVisibility,
                Some(UiFeature::SubtitleVisibility),
            ),
            (
                UiCommandName::SeekSubtitle,
                Some(UiFeature::SubtitleCueSeek),
            ),
            (
                UiCommandName::SetPreferredLanguages,
                Some(UiFeature::PreferredLanguages),
            ),
            (UiCommandName::SetReplayGain, Some(UiFeature::ReplayGain)),
            (
                UiCommandName::SetGaplessAudio,
                Some(UiFeature::GaplessAudio),
            ),
            (
                UiCommandName::SetAudioChannelMix,
                Some(UiFeature::AudioChannelMix),
            ),
            (
                UiCommandName::SetCrossfadeGain,
                Some(UiFeature::CrossfadeGain),
            ),
            (
                UiCommandName::SetVisualizerEnabled,
                Some(UiFeature::Visualizer),
            ),
            (
                UiCommandName::SetSubtitleCodepage,
                Some(UiFeature::SubtitleCodepage),
            ),
            (UiCommandName::SetVideoCrop, Some(UiFeature::VideoCrop)),
        ];
        assert_eq!(expected.len(), UiCommandName::ALL.len());
        for (name, feature) in expected {
            assert_eq!(
                name.required_feature(),
                feature,
                "mapping mismatch for {name}"
            );
            let command = sample_command(name);
            let descriptor_feature = if name == UiCommandName::Load {
                Some(UiFeature::LocalPathSource)
            } else {
                feature
            };
            assert_eq!(
                command.required_feature(),
                descriptor_feature,
                "descriptor mismatch for {name}"
            );
            assert_eq!(
                name.is_parameter_dependent(),
                matches!(
                    name,
                    UiCommandName::Load
                        | UiCommandName::SetVolume
                        | UiCommandName::SetSpeed
                        | UiCommandName::SetHwDecMode
                )
            );
        }

        // Dynamic mappings for Load, SetVolume, SetSpeed and SetHwDecMode.
        assert_eq!(
            UiCommand::Load {
                source: UiSourceKind::NetworkUri
            }
            .required_feature(),
            Some(UiFeature::NetworkUriSource)
        );
        assert_eq!(
            UiCommand::Load {
                source: UiSourceKind::FileDescriptor
            }
            .required_feature(),
            Some(UiFeature::FileDescriptorSource)
        );
        assert_eq!(UiCommand::SetVolume(100.0).required_feature(), None);
        assert_eq!(
            UiCommand::SetVolume(100.1).required_feature(),
            Some(UiFeature::VolumeBoost)
        );
        assert_eq!(UiCommand::SetSpeed(1.0).required_feature(), None);
        assert_eq!(
            UiCommand::SetHwDecMode(UiHwDecMode::Off).required_feature(),
            None
        );
    }

    #[test]
    fn every_feature_gated_command_is_gated_by_its_feature() {
        let full = snapshot_with(&UiFeature::ALL);
        let empty = UiCapabilitySnapshot::default();
        for name in UiCommandName::ALL {
            let command = sample_command(name);
            let required = command.required_feature();
            if let Some(feature) = required {
                let only = snapshot_with(&[feature]);
                assert!(
                    only.supports_command(&command),
                    "{name} should be supported by {feature}"
                );
                assert!(
                    !empty.supports_command(&command),
                    "{name} should be unsupported by empty snapshot"
                );
                assert!(
                    full.supports_command(&command),
                    "{name} should be supported by full snapshot"
                );
                if !matches!(name, UiCommandName::Load | UiCommandName::SetVolume) {
                    let other = if name.required_feature() == Some(UiFeature::Screenshot) {
                        UiFeature::Stats
                    } else {
                        UiFeature::Screenshot
                    };
                    let wrong = snapshot_with(&[other]);
                    assert!(
                        !wrong.supports_command(&command),
                        "{name} should not be supported by unrelated feature"
                    );
                }
            } else {
                assert!(
                    empty.supports_command(&command),
                    "{name} should be baseline or dynamic"
                );
                assert!(full.supports_command(&command));
            }
        }
        // Specific feature-gate spot checks.
        assert!(
            snapshot_with(&[UiFeature::SubtitleStyle])
                .supports_command(&UiCommand::UpdateSubtitleStyle)
        );
        assert!(
            !snapshot_with(&[UiFeature::SubtitleDelay])
                .supports_command(&UiCommand::UpdateSubtitleStyle)
        );
        assert!(
            snapshot_with(&[UiFeature::AudioDevices])
                .supports_command(&UiCommand::RefreshAudioDevices)
        );
        assert!(
            snapshot_with(&[UiFeature::AudioDevices]).supports_command(&UiCommand::SetAudioDevice)
        );
        assert!(
            snapshot_with(&[UiFeature::FrameStep]).supports_command(&UiCommand::FrameStepBackward)
        );
    }

    #[test]
    fn dynamic_command_support_matches_core_semantics() {
        let no_boost = snapshot_with(&[UiFeature::LocalPathSource]);
        assert!(no_boost.supports_command(&UiCommand::Load {
            source: UiSourceKind::LocalPath
        }));
        assert!(!no_boost.supports_command(&UiCommand::Load {
            source: UiSourceKind::NetworkUri
        }));
        assert!(!no_boost.supports_command(&UiCommand::Load {
            source: UiSourceKind::FileDescriptor
        }));
        assert!(no_boost.supports_command(&UiCommand::SetVolume(80.0)));
        assert!(!no_boost.supports_command(&UiCommand::SetVolume(120.0)));
        assert!(!no_boost.supports_command(&UiCommand::SetVolume(f64::NAN)));

        let boost = snapshot_with(&[UiFeature::VolumeBoost]);
        assert!(boost.supports_command(&UiCommand::SetVolume(120.0)));
        assert!(boost.supports_command(&UiCommand::SetVolume(150.0)));
        assert!(!boost.supports_command(&UiCommand::SetVolume(151.0)));

        let speed = UiCapabilitySnapshot {
            speed_min: 0.5,
            speed_max: 2.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert!(speed.supports_command(&UiCommand::SetSpeed(1.5)));
        assert!(!speed.supports_command(&UiCommand::SetSpeed(3.0)));
        assert!(!speed.supports_command(&UiCommand::SetSpeed(f64::NAN)));

        let hwdec = UiCapabilitySnapshot {
            hwdec_modes: vec![UiHwDecMode::AutoSafe, UiHwDecMode::Off],
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();
        assert!(hwdec.supports_command(&UiCommand::SetHwDecMode(UiHwDecMode::AutoSafe)));
        assert!(!hwdec.supports_command(&UiCommand::SetHwDecMode(UiHwDecMode::NvDec)));
    }

    #[test]
    fn normalize_command_returns_effective_values_and_rejections() {
        let snapshot = UiCapabilitySnapshot {
            features: vec![UiFeature::LocalPathSource],
            hwdec_modes: vec![UiHwDecMode::AutoSafe, UiHwDecMode::Off],
            speed_min: 0.5,
            speed_max: 2.0,
            ..UiCapabilitySnapshot::default()
        }
        .sanitized();

        // Baseline command supported unchanged.
        let play = snapshot.normalize_command(&UiCommand::Play);
        assert!(play.is_supported());
        let normalized = play.normalized().unwrap();
        assert_eq!(normalized.name, UiCommandName::Play);
        assert!(!normalized.clamped);
        assert_eq!(normalized.volume, None);
        assert_eq!(normalized.speed, None);
        assert_eq!(normalized.hwdec_mode, None);
        assert_eq!(normalized.source, None);

        // Static feature-gated command rejection carries the feature.
        let rejected = snapshot.normalize_command(&UiCommand::TakeScreenshot);
        assert!(!rejected.is_supported());
        assert!(matches!(
            rejected,
            UiCommandResolution::Unsupported(UiCommandRejection::MissingFeature(
                UiFeature::Screenshot
            ))
        ));
        assert_eq!(
            UiCommandRejection::MissingFeature(UiFeature::Screenshot).feature(),
            Some(UiFeature::Screenshot)
        );

        // Load source rejection and success.
        let load_bad = snapshot.normalize_command(&UiCommand::Load {
            source: UiSourceKind::NetworkUri,
        });
        assert!(matches!(
            load_bad,
            UiCommandResolution::Unsupported(UiCommandRejection::UnsupportedSource(
                UiSourceKind::NetworkUri
            ))
        ));
        let load_ok = snapshot.normalize_command(&UiCommand::Load {
            source: UiSourceKind::LocalPath,
        });
        assert_eq!(
            load_ok.normalized().unwrap().source,
            Some(UiSourceKind::LocalPath)
        );

        // Volume clamps and reports clamped when effective differs.
        let volume_clamped = snapshot.normalize_command(&UiCommand::SetVolume(150.0));
        let normalized = volume_clamped.normalized().unwrap();
        assert_eq!(normalized.volume, Some(100.0));
        assert!(normalized.clamped);
        let volume_nan = snapshot.normalize_command(&UiCommand::SetVolume(f64::NAN));
        assert_eq!(volume_nan.normalized().unwrap().volume, Some(100.0));
        assert!(volume_nan.normalized().unwrap().clamped);
        let volume_ok = snapshot.normalize_command(&UiCommand::SetVolume(50.0));
        assert_eq!(volume_ok.normalized().unwrap().volume, Some(50.0));
        assert!(!volume_ok.normalized().unwrap().clamped);

        // Speed clamps and rounds to 2 decimals.
        let speed_rounded = snapshot.normalize_command(&UiCommand::SetSpeed(1.234));
        let normalized = speed_rounded.normalized().unwrap();
        assert_eq!(normalized.speed, Some(1.23));
        assert!(normalized.clamped);
        let speed_clamped = snapshot.normalize_command(&UiCommand::SetSpeed(4.0));
        assert_eq!(speed_clamped.normalized().unwrap().speed, Some(2.0));
        assert!(speed_clamped.normalized().unwrap().clamped);
        let speed_nan = snapshot.normalize_command(&UiCommand::SetSpeed(f64::NAN));
        assert_eq!(speed_nan.normalized().unwrap().speed, Some(1.0));
        assert!(speed_nan.normalized().unwrap().clamped);
        let speed_ok = snapshot.normalize_command(&UiCommand::SetSpeed(1.5));
        assert_eq!(speed_ok.normalized().unwrap().speed, Some(1.5));
        assert!(!speed_ok.normalized().unwrap().clamped);

        // Hwdec unsupported is rejected; supported carries the mode.
        let hwdec_bad =
            snapshot.normalize_command(&UiCommand::SetHwDecMode(UiHwDecMode::VideoToolbox));
        assert!(matches!(
            hwdec_bad,
            UiCommandResolution::Unsupported(UiCommandRejection::UnsupportedHwDecMode(
                UiHwDecMode::VideoToolbox
            ))
        ));
        let hwdec_ok = snapshot.normalize_command(&UiCommand::SetHwDecMode(UiHwDecMode::Off));
        assert_eq!(
            hwdec_ok.normalized().unwrap().hwdec_mode,
            Some(UiHwDecMode::Off)
        );
        assert!(!hwdec_ok.normalized().unwrap().clamped);
    }

    #[test]
    fn rejection_feature_mapping_covers_all_variants() {
        assert_eq!(
            UiCommandRejection::MissingFeature(UiFeature::Chapters).feature(),
            Some(UiFeature::Chapters)
        );
        assert_eq!(
            UiCommandRejection::UnsupportedSource(UiSourceKind::FileDescriptor).feature(),
            Some(UiFeature::FileDescriptorSource)
        );
        assert_eq!(
            UiCommandRejection::UnsupportedHwDecMode(UiHwDecMode::NvDec).feature(),
            None
        );
    }

    #[test]
    fn all_features_allow_every_statically_gated_command() {
        let full = snapshot_with(&UiFeature::ALL);
        for name in UiCommandName::ALL {
            let command = sample_command(name);
            assert!(
                full.supports_command(&command),
                "full snapshot rejected {name}"
            );
            assert!(
                full.normalize_command(&command).is_supported(),
                "full snapshot failed to normalize {name}"
            );
        }
        let volume = full.normalize_command(&UiCommand::SetVolume(150.0));
        assert_eq!(volume.normalized().unwrap().volume, Some(150.0));
        assert!(!volume.normalized().unwrap().clamped);
        let hwdec = full.normalize_command(&UiCommand::SetHwDecMode(UiHwDecMode::VideoToolbox));
        assert_eq!(
            hwdec.normalized().unwrap().hwdec_mode,
            Some(UiHwDecMode::VideoToolbox)
        );
    }

    const P2_SUBTITLE_FEATURES: [UiFeature; 10] = [
        UiFeature::AudioTrackSelection,
        UiFeature::SubtitleTrackSelection,
        UiFeature::ExternalSubtitles,
        UiFeature::SubtitleStyle,
        UiFeature::SubtitleVisibility,
        UiFeature::SubtitleDelay,
        UiFeature::SubtitleCodepage,
        UiFeature::SecondarySubtitle,
        UiFeature::SubtitleCueSeek,
        UiFeature::PreferredLanguages,
    ];

    #[test]
    fn p2_subtitle_helpers_are_false_by_default_and_follow_core_bits() {
        let empty = UiCapabilitySnapshot::default();
        assert!(!empty.supports_audio_track_selection());
        assert!(!empty.supports_subtitle_track_selection());
        assert!(!empty.supports_audio_subtitle_track_switching());
        assert!(!empty.supports_external_subtitles());
        assert!(!empty.supports_subtitle_style());
        assert!(!empty.supports_subtitle_visibility());
        assert!(!empty.supports_subtitle_delay());
        assert!(!empty.supports_subtitle_codepage());
        assert!(!empty.supports_secondary_subtitle());
        assert!(!empty.supports_subtitle_cue_seek());
        assert!(!empty.supports_preferred_languages());
        assert_eq!(
            empty.p2_subtitle_capabilities(),
            UiP2SubtitleCapabilities::default()
        );
        assert!(!empty.p2_subtitle_capabilities().supports_any());

        // Each predicate is true only for its matching T2 feature bit.
        for (feature, check) in [
            (
                UiFeature::AudioTrackSelection,
                (|s: &UiCapabilitySnapshot| s.supports_audio_track_selection())
                    as fn(&UiCapabilitySnapshot) -> bool,
            ),
            (UiFeature::SubtitleTrackSelection, |s| {
                s.supports_subtitle_track_selection()
            }),
            (UiFeature::ExternalSubtitles, |s| {
                s.supports_external_subtitles()
            }),
            (UiFeature::SubtitleStyle, |s| s.supports_subtitle_style()),
            (UiFeature::SubtitleVisibility, |s| {
                s.supports_subtitle_visibility()
            }),
            (UiFeature::SubtitleDelay, |s| s.supports_subtitle_delay()),
            (UiFeature::SubtitleCodepage, |s| {
                s.supports_subtitle_codepage()
            }),
            (UiFeature::SecondarySubtitle, |s| {
                s.supports_secondary_subtitle()
            }),
            (UiFeature::SubtitleCueSeek, |s| {
                s.supports_subtitle_cue_seek()
            }),
            (UiFeature::PreferredLanguages, |s| {
                s.supports_preferred_languages()
            }),
        ] {
            let only = snapshot_with(&[feature]);
            assert!(check(&only), "{feature} predicate should be true");
            let other = snapshot_with(&[UiFeature::Screenshot]);
            assert!(!check(&other), "{feature} predicate should be false");
        }

        let full = snapshot_with(&P2_SUBTITLE_FEATURES);
        assert!(full.supports_audio_track_selection());
        assert!(full.supports_subtitle_track_selection());
        assert!(full.supports_audio_subtitle_track_switching());
        assert!(full.supports_external_subtitles());
        assert!(full.supports_subtitle_style());
        assert!(full.supports_subtitle_visibility());
        assert!(full.supports_subtitle_delay());
        assert!(full.supports_subtitle_codepage());
        assert!(full.supports_secondary_subtitle());
        assert!(full.supports_subtitle_cue_seek());
        assert!(full.supports_preferred_languages());
        let group = full.p2_subtitle_capabilities();
        assert_eq!(
            group,
            UiP2SubtitleCapabilities {
                audio_track_selection: true,
                subtitle_track_selection: true,
                external_subtitles: true,
                subtitle_style: true,
                subtitle_visibility: true,
                subtitle_delay: true,
                subtitle_codepage: true,
                secondary_subtitle: true,
                subtitle_cue_seek: true,
                preferred_languages: true,
            }
        );
        assert!(group.supports_track_switching());
        assert!(group.supports_discovery_and_styling());
        assert!(group.supports_any());
    }

    #[test]
    fn p2_subtitle_group_track_switching_and_baseline_degrade_granularly() {
        // Audio-only track selection does not claim full A/V track switching.
        let audio_only = snapshot_with(&[UiFeature::AudioTrackSelection]);
        assert!(audio_only.supports_audio_track_selection());
        assert!(!audio_only.supports_audio_subtitle_track_switching());
        let group = audio_only.p2_subtitle_capabilities();
        assert!(group.supports_any());
        assert!(!group.supports_track_switching());
        assert!(!group.supports_discovery_and_styling());

        // External subtitles alone are not the full P2 baseline without style.
        let discovery_only = snapshot_with(&[UiFeature::ExternalSubtitles]);
        assert!(discovery_only.supports_external_subtitles());
        assert!(!discovery_only.supports_subtitle_style());
        assert!(
            !discovery_only
                .p2_subtitle_capabilities()
                .supports_discovery_and_styling()
        );

        // Basic style alone is not the full P2 baseline without discovery.
        let style_only = snapshot_with(&[UiFeature::SubtitleStyle]);
        assert!(
            !style_only
                .p2_subtitle_capabilities()
                .supports_discovery_and_styling()
        );

        let baseline = snapshot_with(&[
            UiFeature::ExternalSubtitles,
            UiFeature::SubtitleStyle,
            UiFeature::SubtitleDelay,
        ]);
        let group = baseline.p2_subtitle_capabilities();
        assert!(group.supports_discovery_and_styling());
        assert!(group.subtitle_delay);
        assert!(!group.subtitle_visibility);
        assert!(!group.supports_track_switching());

        let switching = snapshot_with(&[
            UiFeature::AudioTrackSelection,
            UiFeature::SubtitleTrackSelection,
        ]);
        assert!(switching.supports_audio_subtitle_track_switching());
        assert!(
            switching
                .p2_subtitle_capabilities()
                .supports_track_switching()
        );
    }

    #[test]
    fn p2_platform_capabilities_default_to_unsupported_and_can_be_overridden() {
        let default = UiP2PlatformCapabilities::default();
        assert!(!default.media_library);
        assert!(!default.history_playlists_favorites_search);
        assert!(!default.themes_locale);
        assert!(!default.background_audio_mini_player);
        assert!(!default.media_session);
        assert!(!default.keyboard_pointer_shortcuts);

        let all = UiP2PlatformCapabilities::all_supported();
        assert!(all.media_library);
        assert!(all.history_playlists_favorites_search);
        assert!(all.themes_locale);
        assert!(all.background_audio_mini_player);
        assert!(all.media_session);
        assert!(all.keyboard_pointer_shortcuts);

        let partial = UiP2PlatformCapabilities {
            media_library: true,
            media_session: true,
            ..UiP2PlatformCapabilities::default()
        };
        assert!(partial.media_library);
        assert!(partial.media_session);
        assert!(!partial.themes_locale);
        assert!(!partial.background_audio_mini_player);
        assert!(!partial.keyboard_pointer_shortcuts);
    }

    #[test]
    fn p2_group_enum_has_seven_unique_groups_with_t2_mapping_only_for_subtitles() {
        assert_eq!(UiP2Group::ALL.len(), 7);
        let mut names = UiP2Group::ALL
            .iter()
            .map(|group| group.as_str())
            .collect::<Vec<_>>();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), 7);
        for group in UiP2Group::ALL {
            assert_eq!(group.to_string(), group.as_str());
            assert_eq!(
                group.is_t2_derived(),
                group == UiP2Group::SubtitleDiscoveryAndStyling
            );
        }
        assert_eq!(UiP2Group::MediaLibrary.as_str(), "media_library");
        assert_eq!(UiP2Group::MediaSession.as_str(), "media_session");
    }

    #[test]
    fn p2_combined_view_reports_groups_degrades_unknowns_and_preserves_snapshot() {
        let empty = UiCapabilitySnapshot::default();
        let nothing = empty.p2_view(UiP2PlatformCapabilities::default());
        assert!(nothing.supported_groups().is_empty());
        assert_eq!(nothing.unsupported_groups(), UiP2Group::ALL.to_vec());
        for group in UiP2Group::ALL {
            assert!(!nothing.supports_group(group));
        }
        assert!(!nothing.supports_audio_subtitle_track_switching());
        assert_eq!(
            nothing.subtitle_capabilities(),
            UiP2SubtitleCapabilities::default()
        );

        // All core features plus all platform flags enable every P2 group.
        let full_snapshot = snapshot_with(&UiFeature::ALL);
        let full = full_snapshot.p2_view(UiP2PlatformCapabilities::all_supported());
        assert_eq!(full.supported_groups(), UiP2Group::ALL.to_vec());
        assert!(full.unsupported_groups().is_empty());
        for group in UiP2Group::ALL {
            assert!(full.supports_group(group), "{group} should be supported");
        }
        assert!(full.supports_audio_subtitle_track_switching());
        assert_eq!(full.snapshot, full_snapshot);
        assert_eq!(
            full,
            UiP2CapabilityView::new(
                full_snapshot.clone(),
                UiP2PlatformCapabilities::all_supported()
            )
        );

        // Platform flags alone never enable T2-derived subtitle support, and
        // T2 subtitle bits never enable platform-only groups.
        let platform_only = empty.p2_view(UiP2PlatformCapabilities::all_supported());
        assert_eq!(
            platform_only.supported_groups(),
            vec![
                UiP2Group::MediaLibrary,
                UiP2Group::HistoryPlaylistsFavoritesSearch,
                UiP2Group::ThemesLocale,
                UiP2Group::BackgroundAudioMiniPlayer,
                UiP2Group::MediaSession,
                UiP2Group::KeyboardPointerShortcuts,
            ]
        );
        assert!(!platform_only.supports_group(UiP2Group::SubtitleDiscoveryAndStyling));
        let core_only =
            snapshot_with(&P2_SUBTITLE_FEATURES).p2_view(UiP2PlatformCapabilities::default());
        assert_eq!(
            core_only.supported_groups(),
            vec![UiP2Group::SubtitleDiscoveryAndStyling]
        );
        assert_eq!(
            core_only.unsupported_groups(),
            vec![
                UiP2Group::MediaLibrary,
                UiP2Group::HistoryPlaylistsFavoritesSearch,
                UiP2Group::ThemesLocale,
                UiP2Group::BackgroundAudioMiniPlayer,
                UiP2Group::MediaSession,
                UiP2Group::KeyboardPointerShortcuts,
            ]
        );

        // Partial flags and partial core bits degrade without cross-talk.
        let mixed =
            snapshot_with(&[UiFeature::ExternalSubtitles]).p2_view(UiP2PlatformCapabilities {
                themes_locale: true,
                media_session: true,
                ..UiP2PlatformCapabilities::default()
            });
        assert!(!mixed.supports_group(UiP2Group::SubtitleDiscoveryAndStyling));
        assert!(mixed.supports_group(UiP2Group::ThemesLocale));
        assert!(mixed.supports_group(UiP2Group::MediaSession));
        assert!(!mixed.supports_group(UiP2Group::MediaLibrary));
        assert!(!mixed.supports_group(UiP2Group::KeyboardPointerShortcuts));
        assert_eq!(
            mixed.supported_groups(),
            vec![UiP2Group::ThemesLocale, UiP2Group::MediaSession]
        );

        // Unknown/future feature strings survive view construction unchanged.
        let future = UiCapabilitySnapshot::from_feature_strings([
            "subtitle_style",
            "external_subtitles",
            "future_p2_feature",
        ]);
        let future_view = future.p2_view(UiP2PlatformCapabilities::default());
        assert_eq!(
            future_view.snapshot.unknown_features,
            vec!["future_p2_feature".to_string()]
        );
        assert!(future_view.snapshot.has_unknown_features());
        assert!(future_view.snapshot.declares_feature("future_p2_feature"));
        assert!(future_view.supports_group(UiP2Group::SubtitleDiscoveryAndStyling));
        assert!(!future_view.platform.media_library);
    }
}
