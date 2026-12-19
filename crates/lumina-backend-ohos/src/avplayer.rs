//! JSON wire contract between the Rust AVPlayer adapter and the ArkTS host.
//!
//! Every command op is tagged by `op` and carries an envelope with `seq` and
//! `generation`. Every host event is tagged by `type` and carries `generation`
//! plus an optional `seq` (required for `command_result`).

use lumina_core::backend::{MAX_SPEED, MIN_SPEED};
use lumina_core::{
    BackendFeature, HwDecCapabilities, MediaSource, ParityCapabilities, ParityFeature,
    PlaybackCapabilities, TrackInfo,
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
    SetAudioTrack,
    SetSubtitleTrack,
}

/// Classify a URI accepted by the OHOS AVPlayer host.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UriKind {
    File,
    Network,
}

fn classify_uri(uri: &str) -> Result<UriKind, String> {
    let trimmed = uri.trim();
    if trimmed.is_empty() || trimmed != uri {
        return Err(
            "ohos: URI source must be non-empty and contain no surrounding whitespace".to_string(),
        );
    }
    let Some((scheme, rest)) = trimmed.split_once("://") else {
        return Err(format!(
            "ohos: unsupported URI source '{trimmed}' (expected scheme://...)"
        ));
    };
    if scheme.is_empty()
        || rest.is_empty()
        || !scheme.starts_with(|ch: char| ch.is_ascii_alphabetic())
        || !scheme
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
    {
        return Err(format!("ohos: invalid URI source '{trimmed}'"));
    }
    let scheme_lower = scheme.to_ascii_lowercase();
    match scheme_lower.as_str() {
        // Local sandbox paths may be forwarded with unescaped spaces by older
        // callers; the ArkTS host percent-encodes local_path and passes
        // file:// URLs through to AVPlayer verbatim.
        "file" => Ok(UriKind::File),
        "http" | "https" => {
            if trimmed
                .chars()
                .any(|ch| ch.is_whitespace() || ch.is_control())
            {
                return Err(
                    "ohos: network URL must not contain whitespace or control characters"
                        .to_string(),
                );
            }
            Ok(UriKind::Network)
        }
        other => Err(format!(
            "ohos: unsupported URI scheme '{other}' for OHOS AVPlayer (supported: file, http, https)"
        )),
    }
}

/// Validate that a URI string is playable given the network capability.
///
/// Error strings are human-readable and always start with `ohos: `.
pub fn validate_uri_source(uri: &str, supports_network: bool) -> Result<(), String> {
    match classify_uri(uri)? {
        UriKind::File => Ok(()),
        UriKind::Network => {
            if supports_network {
                Ok(())
            } else {
                Err(
                    "ohos: network URI playback requires the network capability and ohos.permission.INTERNET"
                        .to_string(),
                )
            }
        }
    }
}

/// Validate a raw URL string supplied to the `open_url` bridge action.
pub fn validate_url(url: &str, supports_network: bool) -> Result<(), String> {
    if url.trim().is_empty() {
        return Err("ohos: media URL must not be empty".to_string());
    }
    validate_uri_source(url.trim(), supports_network)
}

/// Validate a [`MediaSource`] given the network capability.
///
/// Local paths and file descriptors are accepted (the ArkTS host maps them to
/// sandbox files / `fdSrc`); URI sources are restricted to `file://`,
/// `http://` and `https://` with network URIs gated on `supports_network`.
pub fn validate_media_source(source: &MediaSource, supports_network: bool) -> Result<(), String> {
    match source {
        MediaSource::LocalPath(_) | MediaSource::FileDescriptor { .. } => Ok(()),
        MediaSource::Uri(uri) => validate_uri_source(uri, supports_network),
    }
}

/// True when the source is a network URI (`http://` or `https://`).
pub fn source_requires_network(source: &MediaSource) -> bool {
    match source {
        MediaSource::Uri(uri) => classify_uri(uri).ok() == Some(UriKind::Network),
        _ => false,
    }
}

/// True when the raw URL is a network URL (`http://` or `https://`).
pub fn url_requires_network(url: &str) -> bool {
    classify_uri(url.trim()).ok() == Some(UriKind::Network)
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
                CommandKind::SetAudioTrack,
                CommandKind::SetSubtitleTrack,
            ],
            hwdec_modes: vec!["auto-safe".to_string(), "off".to_string()],
            speed_range: SpeedRange {
                min: MIN_SPEED,
                max: MAX_SPEED,
            },
            volume_max_percent: AVPLAYER_VOLUME_MAX_PERCENT,
            // Network URL playback is wired end-to-end (bridge URL action, host
            // HTTP(S) URL loading and the INTERNET permission); runtime playback
            // remains device-unverified.
            supports_network: true,
            // fdSrc mapping is implemented by ArkTS but remains unverified on device.
            supports_fd: true,
            supports_surface: true,
            // Track discovery/selection is wired through `tracks` host events and
            // `select_audio_track`/`select_subtitle_track` ops (AVPlayer
            // getTrackDescription/selectTrack/deselectTrack); device runtime is
            // still unverified.
            supports_track_select: true,
            supports_external_subtitle: true,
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
            // OHOS external subtitles are imported/discovered into the sandbox
            // and rendered by the ArkTS overlay from the shared parsed document;
            // basic styling, visibility, delay and codepage are wired through
            // the bridge actions and persisted shared config fields.
            features.push(BackendFeature::ExternalSubtitles);
            features.push(BackendFeature::SubtitleStyle);
            features.push(BackendFeature::SubtitleVisibility);
            features.push(BackendFeature::SubtitleDelay);
            features.push(BackendFeature::SubtitleCodepage);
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

    /// Project the shared P2/P3 parity capability contract.
    ///
    /// Subtitle discovery/styling flags are derived from the shared
    /// `PlaybackCapabilities` projection via `lumina-core`; the platform-level
    /// theme/locale and keyboard/pointer shortcut groups are declared by this
    /// shell because they have no `BackendFeature` mapping. The W-A2 P2 media
    /// library (scan/resume) and history/playlists/favorites/search groups are
    /// declared only because the bridge actions, shared `LibraryDb`
    /// persistence and host contract tests implement them. Unimplemented
    /// groups (background audio, mini player, media session, P3 features and
    /// exemptions) stay absent so consumers degrade/hide them instead of
    /// assuming support.
    pub fn parity_capabilities(&self) -> ParityCapabilities {
        let mut features = self
            .shared_playback_capabilities()
            .parity_capabilities()
            .features;
        features.extend([
            ParityFeature::LibraryScan,
            ParityFeature::LibraryResume,
            ParityFeature::History,
            ParityFeature::Playlists,
            ParityFeature::Favorites,
            ParityFeature::Search,
            ParityFeature::Themes,
            ParityFeature::Locale,
            ParityFeature::Shortcuts,
        ]);
        ParityCapabilities::from_features(features)
    }

    /// Project the shared capability contract onto the additive UI capability
    /// snapshot shape consumed by mobile hosts.
    pub fn ui_capability_projection(&self) -> UiCapabilityProjection {
        let shared = self.shared_playback_capabilities();
        UiCapabilityProjection {
            features: shared
                .features
                .iter()
                .map(|feature| feature.as_str().to_string())
                .collect(),
            unknown_features: Vec::new(),
            hwdec_modes: shared
                .hwdec
                .modes
                .iter()
                .map(|mode| mode.as_str().to_string())
                .collect(),
            volume_min: shared.volume_min,
            volume_max: shared.volume_max,
            speed_min: shared.speed_range.min,
            speed_max: shared.speed_range.max,
            revision: shared.revision,
        }
    }
}

/// Additive UI capability projection aligned with the shared mobile
/// `UiCapabilitySnapshot::from_parts` inputs (39 feature identifiers, hwdec
/// modes, normalized bounds and revision).
///
/// Kept as a plain serde DTO in this crate so the NAPI bridge can expose it
/// without depending on `lumina-mobile-core` internals and host tests can pin
/// the wire shape.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UiCapabilityProjection {
    /// Known `BackendFeature` snake_case identifiers in canonical order.
    pub features: Vec<String>,
    /// Unknown/future feature identifiers forwarded by a backend (empty for
    /// the static OHOS AVPlayer capability set).
    #[serde(default)]
    pub unknown_features: Vec<String>,
    /// Hardware-decoding modes in canonical menu order.
    pub hwdec_modes: Vec<String>,
    pub volume_min: f64,
    pub volume_max: f64,
    pub speed_min: f64,
    pub speed_max: f64,
    pub revision: u32,
}

impl Default for UiCapabilityProjection {
    fn default() -> Self {
        Self {
            features: Vec::new(),
            unknown_features: Vec::new(),
            hwdec_modes: Vec::new(),
            volume_min: 0.0,
            volume_max: 150.0,
            speed_min: MIN_SPEED,
            speed_max: MAX_SPEED,
            revision: 0,
        }
    }
}

impl UiCapabilityProjection {
    /// Normalize feature strings: known `BackendFeature` identifiers stay in
    /// canonical order and unknown/future strings are preserved in
    /// `unknown_features` instead of being dropped.
    pub fn normalized(mut self) -> Self {
        let mut known = Vec::new();
        let mut unknown = self.unknown_features;
        for raw in self.features.drain(..) {
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() {
                continue;
            }
            if BackendFeature::ALL
                .iter()
                .any(|feature| feature.as_str() == trimmed)
            {
                if !known.contains(&trimmed) {
                    known.push(trimmed);
                }
            } else if !unknown.contains(&trimmed) {
                unknown.push(trimmed);
            }
        }
        unknown.sort();
        unknown.dedup();
        self.features = known;
        self.unknown_features = unknown;
        self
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
    SelectAudioTrack {
        track_id: Option<i64>,
    },
    SelectSubtitleTrack {
        track_id: Option<i64>,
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
