//! Additive P2/P3 shared capability flags for cross-platform parity planning.
//!
//! [`BackendFeature`] (39 T2 bits) covers command/event families that a
//! [`crate::PlaybackBackend`] can honour. P2/P3 parity also includes
//! platform- and host-level features that are not playback-backend commands:
//! subtitle discovery, library scan/resume, history/playlists/favorites/search,
//! themes/locale, shortcuts, background audio/mini player, media session,
//! seek thumbnails, danmaku, playback profiles, smart chapter skip, bookmarks,
//! sleep timers, watch stats and continue watching.
//!
//! [`ParityFeature`] and [`ParityCapabilities`] are additive shared contracts
//! for those P2/P3 flags so Android, iOS and HarmonyOS shells (and desktop
//! hosts) can negotiate one source of truth without changing the existing
//! [`BackendFeature`] identifiers, [`crate::PlaybackCapabilities`] field layout
//! or the 39-bit command-mapping contract. [`ParityCapabilities`] serializes
//! as `{"features": [...]}` with snake_case feature names, deduplicates and
//! orders features canonically, and uses `#[serde(default)]` so older payloads
//! without the field keep the full desktop default.
//!
//! [`BackendFeature`]: crate::backend::BackendFeature
//! [`PlaybackCapabilities`]: crate::backend::PlaybackCapabilities

use serde::{Deserialize, Serialize};

use crate::backend::{BackendFeature, PlaybackCapabilities};

/// Shared P2/P3 parity capability flag.
///
/// Identifiers are stable snake_case strings used in JSON and FFI payloads.
/// Feature flags are intentionally conservative for platforms: a host must
/// declare a flag only when the corresponding P2/P3 group is actually
/// implemented, and unsupported groups degrade through capability negotiation
/// instead of hardcoding platform names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ParityFeature {
    // Subtitle discovery, styling and advanced tools (P2/P3)
    SubtitleDiscovery,
    SubtitleBasicStyling,
    AdvancedSubtitleTools,
    // Library, history and content browsing (P2)
    LibraryScan,
    LibraryResume,
    History,
    Playlists,
    Favorites,
    Search,
    // Appearance and input (P2)
    Themes,
    Locale,
    Shortcuts,
    // Background audio and system integration (P2)
    BackgroundAudio,
    MiniPlayer,
    MediaSession,
    // Audio engine (P3)
    AudioEqualizer,
    AudioCrossfade,
    AudioGapless,
    AudioReplayGain,
    AudioChannelMix,
    // Video processing and color (P3)
    VideoTransform,
    VideoCrop,
    VideoRotate,
    VideoDeinterlace,
    Hdr,
    ToneMapping,
    ColorManagement,
    // Discovery and overlays (P3)
    SeekThumbnails,
    Danmaku,
    // Profiles and workflow (P3)
    PlaybackProfiles,
    SmartChapterSkip,
    Bookmarks,
    SleepTimer,
    WatchStats,
    ContinueWatching,
}

impl ParityFeature {
    /// All known parity flags in canonical serialization/menu order.
    pub const ALL: [ParityFeature; 35] = [
        ParityFeature::SubtitleDiscovery,
        ParityFeature::SubtitleBasicStyling,
        ParityFeature::AdvancedSubtitleTools,
        ParityFeature::LibraryScan,
        ParityFeature::LibraryResume,
        ParityFeature::History,
        ParityFeature::Playlists,
        ParityFeature::Favorites,
        ParityFeature::Search,
        ParityFeature::Themes,
        ParityFeature::Locale,
        ParityFeature::Shortcuts,
        ParityFeature::BackgroundAudio,
        ParityFeature::MiniPlayer,
        ParityFeature::MediaSession,
        ParityFeature::AudioEqualizer,
        ParityFeature::AudioCrossfade,
        ParityFeature::AudioGapless,
        ParityFeature::AudioReplayGain,
        ParityFeature::AudioChannelMix,
        ParityFeature::VideoTransform,
        ParityFeature::VideoCrop,
        ParityFeature::VideoRotate,
        ParityFeature::VideoDeinterlace,
        ParityFeature::Hdr,
        ParityFeature::ToneMapping,
        ParityFeature::ColorManagement,
        ParityFeature::SeekThumbnails,
        ParityFeature::Danmaku,
        ParityFeature::PlaybackProfiles,
        ParityFeature::SmartChapterSkip,
        ParityFeature::Bookmarks,
        ParityFeature::SleepTimer,
        ParityFeature::WatchStats,
        ParityFeature::ContinueWatching,
    ];

    /// Parity flags whose host implementation requires a GPU compositing
    /// renderer or GPU-backed HDR/color pipeline.
    pub const GPU_ONLY: [ParityFeature; 2] = [ParityFeature::Hdr, ParityFeature::ToneMapping];

    /// True when this parity flag depends on GPU compositing or GPU-backed HDR
    /// output.
    ///
    /// `Hdr` remains host-declared only and is never derived from
    /// `BackendFeature::ToneMapping`; marking it GPU-only keeps software host
    /// defaults from claiming HDR output.
    pub const fn is_gpu_only(self) -> bool {
        matches!(self, Self::Hdr | Self::ToneMapping)
    }

    /// Stable snake_case identifier used in JSON, logs and FFI payloads.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SubtitleDiscovery => "subtitle_discovery",
            Self::SubtitleBasicStyling => "subtitle_basic_styling",
            Self::AdvancedSubtitleTools => "advanced_subtitle_tools",
            Self::LibraryScan => "library_scan",
            Self::LibraryResume => "library_resume",
            Self::History => "history",
            Self::Playlists => "playlists",
            Self::Favorites => "favorites",
            Self::Search => "search",
            Self::Themes => "themes",
            Self::Locale => "locale",
            Self::Shortcuts => "shortcuts",
            Self::BackgroundAudio => "background_audio",
            Self::MiniPlayer => "mini_player",
            Self::MediaSession => "media_session",
            Self::AudioEqualizer => "audio_equalizer",
            Self::AudioCrossfade => "audio_crossfade",
            Self::AudioGapless => "audio_gapless",
            Self::AudioReplayGain => "audio_replay_gain",
            Self::AudioChannelMix => "audio_channel_mix",
            Self::VideoTransform => "video_transform",
            Self::VideoCrop => "video_crop",
            Self::VideoRotate => "video_rotate",
            Self::VideoDeinterlace => "video_deinterlace",
            Self::Hdr => "hdr",
            Self::ToneMapping => "tone_mapping",
            Self::ColorManagement => "color_management",
            Self::SeekThumbnails => "seek_thumbnails",
            Self::Danmaku => "danmaku",
            Self::PlaybackProfiles => "playback_profiles",
            Self::SmartChapterSkip => "smart_chapter_skip",
            Self::Bookmarks => "bookmarks",
            Self::SleepTimer => "sleep_timer",
            Self::WatchStats => "watch_stats",
            Self::ContinueWatching => "continue_watching",
        }
    }
}

impl std::fmt::Display for ParityFeature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

fn default_parity_features() -> Vec<ParityFeature> {
    ParityFeature::ALL.to_vec()
}

/// Serializable P2/P3 parity capability declaration.
///
/// Missing `features` fields in pre-existing payloads deserialize to the full
/// desktop set, matching [`PlaybackCapabilities::default`] and preserving
/// existing desktop behaviour. Hosts that implement only a subset should use
/// [`Self::from_features`] or [`Self::none`] and enable flags explicitly.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParityCapabilities {
    /// Declared parity flags, deduplicated and ordered canonically.
    #[serde(default = "default_parity_features")]
    pub features: Vec<ParityFeature>,
}

impl Default for ParityCapabilities {
    fn default() -> Self {
        Self::desktop_full()
    }
}

impl ParityCapabilities {
    /// Full desktop parity capability set (all flags declared).
    ///
    /// This is the GPU-capable desktop baseline and keeps every P2/P3 flag,
    /// including [`ParityFeature::GPU_ONLY`] flags, for backward compatibility.
    pub fn desktop_full() -> Self {
        Self {
            features: default_parity_features(),
        }
    }

    /// Desktop software baseline omitting [`ParityFeature::GPU_ONLY`] flags.
    ///
    /// Hosts that honestly report a software-rendered surface should use this
    /// instead of [`Self::desktop_full`] so GPU-only parity flags such as HDR
    /// and tone mapping are not claimed by default.
    pub fn desktop_software() -> Self {
        Self::desktop_full().without_gpu_only()
    }

    /// Copy of these parity flags without [`ParityFeature::GPU_ONLY`] flags.
    pub fn without_gpu_only(&self) -> Self {
        Self::from_features(
            self.features
                .iter()
                .copied()
                .filter(|feature| !feature.is_gpu_only()),
        )
    }

    /// Conservative set declaring no P2/P3 flags.
    pub fn none() -> Self {
        Self {
            features: Vec::new(),
        }
    }

    /// Build a capability set from a feature iterable, deduplicating and
    /// ordering the flags in canonical [`ParityFeature::ALL`] order.
    pub fn from_features(features: impl IntoIterator<Item = ParityFeature>) -> Self {
        let requested: Vec<ParityFeature> = features.into_iter().collect();
        Self {
            features: ParityFeature::ALL
                .into_iter()
                .filter(|feature| requested.contains(feature))
                .collect(),
        }
    }

    /// True when `feature` is declared by this contract.
    pub fn supports(&self, feature: ParityFeature) -> bool {
        self.features.contains(&feature)
    }

    /// True when every flag in `features` is declared.
    pub fn supports_all(&self, features: &[ParityFeature]) -> bool {
        features.iter().all(|feature| self.supports(*feature))
    }

    /// Project the backend-derived P2/P3 flags from `capabilities`.
    ///
    /// Platform/app-level groups with no [`BackendFeature`] mapping (library,
    /// history, themes, background audio, media session, shortcuts, seek
    /// thumbnails, danmaku, profiles, chapter skip, bookmarks, sleep timer,
    /// watch stats, continue watching) are not derived and stay absent; the
    /// host declares them explicitly. `hdr` also stays absent because the
    /// existing T2 contract has no HDR-specific bit; it is host-declared only
    /// and is never inferred from [`BackendFeature::ToneMapping`]. `tone_mapping`
    /// is derived only when the backend declares that feature, so a software
    /// capability set (for example [`PlaybackCapabilities::desktop_software`])
    /// projects neither `tone_mapping` nor `hdr`.
    pub fn from_playback_capabilities(capabilities: &PlaybackCapabilities) -> Self {
        let has = |feature: BackendFeature| capabilities.supports(feature);
        let mut features = Vec::new();
        if has(BackendFeature::ExternalSubtitles) {
            features.push(ParityFeature::SubtitleDiscovery);
        }
        if has(BackendFeature::SubtitleStyle) {
            features.push(ParityFeature::SubtitleBasicStyling);
        }
        if has(BackendFeature::SubtitleDelay)
            && has(BackendFeature::SubtitleVisibility)
            && has(BackendFeature::SubtitleCodepage)
            && has(BackendFeature::SecondarySubtitle)
            && has(BackendFeature::SubtitleCueSeek)
            && has(BackendFeature::PreferredLanguages)
        {
            features.push(ParityFeature::AdvancedSubtitleTools);
        }
        if has(BackendFeature::AudioEqualizer) {
            features.push(ParityFeature::AudioEqualizer);
        }
        if has(BackendFeature::CrossfadeGain) {
            features.push(ParityFeature::AudioCrossfade);
        }
        if has(BackendFeature::GaplessAudio) {
            features.push(ParityFeature::AudioGapless);
        }
        if has(BackendFeature::ReplayGain) {
            features.push(ParityFeature::AudioReplayGain);
        }
        if has(BackendFeature::AudioChannelMix) {
            features.push(ParityFeature::AudioChannelMix);
        }
        if has(BackendFeature::VideoTransform) {
            features.push(ParityFeature::VideoTransform);
            features.push(ParityFeature::VideoRotate);
        }
        if has(BackendFeature::VideoCrop) {
            features.push(ParityFeature::VideoCrop);
        }
        if has(BackendFeature::Deinterlace) {
            features.push(ParityFeature::VideoDeinterlace);
        }
        if has(BackendFeature::ToneMapping) {
            features.push(ParityFeature::ToneMapping);
        }
        if has(BackendFeature::VideoAdjustments) {
            features.push(ParityFeature::ColorManagement);
        }
        Self::from_features(features)
    }
}

impl PlaybackCapabilities {
    /// Backend-derived P2/P3 parity flags for this capability declaration.
    ///
    /// See [`ParityCapabilities::from_playback_capabilities`] for which flags
    /// are derived from T2 [`BackendFeature`] bits and which platform/app-level
    /// groups remain host-declared.
    pub fn parity_capabilities(&self) -> ParityCapabilities {
        ParityCapabilities::from_playback_capabilities(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::HwDecCapabilities;

    #[test]
    fn all_flags_are_unique_and_strings_match_serde() {
        use std::collections::HashSet;
        let unique: HashSet<ParityFeature> = ParityFeature::ALL.into_iter().collect();
        assert_eq!(unique.len(), ParityFeature::ALL.len());
        assert_eq!(ParityFeature::ALL.len(), 35);
        for feature in ParityFeature::ALL {
            assert_eq!(feature.to_string(), feature.as_str());
            assert_eq!(
                serde_json::to_value(feature).unwrap(),
                serde_json::Value::String(feature.as_str().to_string())
            );
            let parsed: ParityFeature =
                serde_json::from_value(serde_json::Value::String(feature.as_str().to_string()))
                    .unwrap();
            assert_eq!(parsed, feature);
        }
    }

    #[test]
    fn desktop_default_covers_all_flags() {
        let capabilities = ParityCapabilities::default();
        assert_eq!(capabilities, ParityCapabilities::desktop_full());
        for feature in ParityFeature::ALL {
            assert!(
                capabilities.supports(feature),
                "{feature} must be supported"
            );
        }
        assert!(capabilities.supports_all(&ParityFeature::ALL));
        assert!(!ParityCapabilities::none().supports(ParityFeature::Themes));
    }

    #[test]
    fn from_features_deduplicates_and_orders_canonically() {
        let capabilities = ParityCapabilities::from_features([
            ParityFeature::Danmaku,
            ParityFeature::SubtitleDiscovery,
            ParityFeature::Danmaku,
            ParityFeature::AudioEqualizer,
        ]);
        assert_eq!(
            capabilities.features,
            vec![
                ParityFeature::SubtitleDiscovery,
                ParityFeature::AudioEqualizer,
                ParityFeature::Danmaku,
            ]
        );
    }

    #[test]
    fn serde_round_trip_and_backward_compatible_defaults() {
        let partial = ParityCapabilities::from_features([
            ParityFeature::LibraryScan,
            ParityFeature::Themes,
            ParityFeature::SeekThumbnails,
        ]);
        let json = serde_json::to_string(&partial).unwrap();
        assert_eq!(
            serde_json::from_str::<ParityCapabilities>(&json).unwrap(),
            partial
        );
        let value: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert_eq!(value["features"][0], "library_scan");
        assert_eq!(value["features"][1], "themes");

        // Legacy/empty payload without the new field keeps the desktop default.
        let legacy: ParityCapabilities = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy, ParityCapabilities::desktop_full());

        let empty: ParityCapabilities = serde_json::from_str(r#"{"features":[]}"#).unwrap();
        assert!(empty.features.is_empty());
    }

    #[test]
    fn gpu_only_parity_flags_are_classified_and_software_default_omits_them() {
        use std::collections::HashSet;
        let unique: HashSet<_> = ParityFeature::GPU_ONLY.into_iter().collect();
        assert_eq!(unique.len(), ParityFeature::GPU_ONLY.len());
        assert_eq!(
            ParityFeature::GPU_ONLY.to_vec(),
            vec![ParityFeature::Hdr, ParityFeature::ToneMapping]
        );
        for feature in ParityFeature::ALL {
            assert_eq!(
                feature.is_gpu_only(),
                ParityFeature::GPU_ONLY.contains(&feature),
                "classification mismatch for {feature}"
            );
        }

        let desktop = ParityCapabilities::desktop_full();
        assert!(desktop.supports(ParityFeature::Hdr));
        assert!(desktop.supports(ParityFeature::ToneMapping));
        let software = ParityCapabilities::desktop_software();
        assert_eq!(software, desktop.without_gpu_only());
        assert!(!software.supports(ParityFeature::Hdr));
        assert!(!software.supports(ParityFeature::ToneMapping));
        for feature in [
            ParityFeature::VideoTransform,
            ParityFeature::VideoCrop,
            ParityFeature::ColorManagement,
            ParityFeature::AudioEqualizer,
            ParityFeature::Themes,
        ] {
            assert!(software.supports(feature), "{feature} stays in software");
        }
        let json = serde_json::to_string(&software).unwrap();
        assert_eq!(
            serde_json::from_str::<ParityCapabilities>(&json).unwrap(),
            software
        );
    }

    #[test]
    fn software_playback_projection_omits_hdr_and_tone_mapping() {
        let software = PlaybackCapabilities::desktop_software(HwDecCapabilities::default());
        let projected = software.parity_capabilities();
        assert!(!projected.supports(ParityFeature::ToneMapping));
        assert!(!projected.supports(ParityFeature::Hdr));
        assert!(projected.supports(ParityFeature::ColorManagement));
        assert!(projected.supports(ParityFeature::VideoTransform));

        // Even when tone mapping is declared, HDR stays host-declared only.
        let tone_mapping_only = PlaybackCapabilities {
            features: vec![BackendFeature::ToneMapping],
            ..PlaybackCapabilities::default()
        };
        let projected = tone_mapping_only.parity_capabilities();
        assert!(projected.supports(ParityFeature::ToneMapping));
        assert!(
            !projected.supports(ParityFeature::Hdr),
            "Hdr must never be derived from ToneMapping"
        );
    }

    #[test]
    fn playback_capability_projection_maps_backend_features_only() {
        let desktop = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
        let projected = desktop.parity_capabilities();
        // Backend-derived flags are present on desktop full.
        for feature in [
            ParityFeature::SubtitleDiscovery,
            ParityFeature::SubtitleBasicStyling,
            ParityFeature::AdvancedSubtitleTools,
            ParityFeature::AudioEqualizer,
            ParityFeature::AudioCrossfade,
            ParityFeature::AudioGapless,
            ParityFeature::AudioReplayGain,
            ParityFeature::AudioChannelMix,
            ParityFeature::VideoTransform,
            ParityFeature::VideoRotate,
            ParityFeature::VideoCrop,
            ParityFeature::VideoDeinterlace,
            ParityFeature::ToneMapping,
            ParityFeature::ColorManagement,
        ] {
            assert!(projected.supports(feature), "{feature} must project");
        }
        // Platform/app-level flags and HDR stay host-declared.
        for feature in [
            ParityFeature::LibraryScan,
            ParityFeature::History,
            ParityFeature::Themes,
            ParityFeature::BackgroundAudio,
            ParityFeature::MediaSession,
            ParityFeature::Shortcuts,
            ParityFeature::SeekThumbnails,
            ParityFeature::Danmaku,
            ParityFeature::PlaybackProfiles,
            ParityFeature::SleepTimer,
            ParityFeature::WatchStats,
            ParityFeature::ContinueWatching,
            ParityFeature::Hdr,
        ] {
            assert!(
                !projected.supports(feature),
                "{feature} must stay host-declared"
            );
        }

        let narrow = PlaybackCapabilities {
            features: vec![
                BackendFeature::ExternalSubtitles,
                BackendFeature::SubtitleStyle,
            ],
            ..PlaybackCapabilities::default()
        };
        let projected = narrow.parity_capabilities();
        assert_eq!(
            projected.features,
            vec![
                ParityFeature::SubtitleDiscovery,
                ParityFeature::SubtitleBasicStyling
            ]
        );
    }
}
