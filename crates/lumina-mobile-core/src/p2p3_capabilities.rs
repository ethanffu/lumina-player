//! Additive mobile P2/P3 capability reporting, fixed owner-approved exemptions
//! and explicit per-shell degradation results.
//!
//! Per the Helm/Compass alignment decision, this module does not define an
//! independent mobile P2/P3 capability flag set. It mirrors the 35 shared
//! `lumina_core::parity_capabilities::ParityFeature` snake_case identifiers in
//! the same way [`crate::ui_capabilities::UiFeature`] mirrors the 39
//! `BackendFeature` identifiers:
//!
//! * [`UiParityFeature`] mirrors all 35 shared parity flags with exact
//!   snake_case names, canonical order, [`UiParityFeature::ALL`], `as_str` and
//!   `FromStr`.
//! * [`UiParityCapabilities`] is the single canonical mobile P2/P3 capability
//!   model shells implement against. It is std-only, defaults to no features
//!   (all off/false), deduplicates/orders known features canonically, and
//!   preserves unknown/future feature strings on parse instead of failing.
//! * The existing six [`UiP2PlatformCapabilities`] booleans stay as legacy
//!   additive convenience aliases derived from the 35 flags with the exact
//!   mapping documented on [`UiParityCapabilities::legacy_p2_platform`],
//!   preserving existing [`UiP2CapabilityView`] behavior.
//! * [`UiMobileFeatureGroup`] maps every P2 and P3 feature group in
//!   `docs/PARITY.md` to the subset of the 35 parity flags required for that
//!   group, with [`UiParityTier`] grouping.
//! * [`UiExemptFeature`] fixes the three owner-approved mobile exemptions
//!   (GLSL/mpv-only filters, yt-dlp, ffmpeg CLI-dependent features) as separate
//!   mobile-core-owned deny flags. They are never part of the 35 parity
//!   features and are structurally never supported; each exposes its
//!   owner-approved reason. No new exemptions exist.
//! * [`UiMobileShell`], [`UiDegradeAction`], [`UiDegradePolicy`],
//!   [`UiDegradeOutcome`] and [`UiDegradeDecision`] make the required graceful
//!   degradation explicit per shell (`disable`, `hide` or `explain`) with
//!   stable reason keys for shell localization.
//!
//! No `lumina-core` dependency is introduced; `lumina-core` remains the source
//! of truth for the shared 35 identifiers and this crate keeps the mirror and
//! tests in lockstep.

use std::fmt;
use std::str::FromStr;

use crate::ui_capabilities::{
    UiCapabilitySnapshot, UiP2CapabilityView, UiP2Group, UiP2PlatformCapabilities,
    UiP2SubtitleCapabilities,
};

/// Stable explanation attached to an unsupported non-exempt capability group.
pub const UNSUPPORTED_CAPABILITY_REASON: &str = "capability is not declared supported by this mobile shell (default off); disable, hide or explain it instead of crashing or silently failing";
/// Stable shell-localization key for [`UNSUPPORTED_CAPABILITY_REASON`].
pub const UNSUPPORTED_CAPABILITY_REASON_KEY: &str = "mobile.capability.unsupported";

/// Parity tier grouping for mobile P2/P3 feature groups.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiParityTier {
    /// P2 core experience.
    P2,
    /// P3 feature parity.
    P3,
}

impl UiParityTier {
    /// All tiers in canonical order.
    pub const ALL: [Self; 2] = [Self::P2, Self::P3];

    /// Stable lowercase identifier (`p2`/`p3`).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::P2 => "p2",
            Self::P3 => "p3",
        }
    }
}

impl fmt::Display for UiParityTier {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for UiParityTier {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "p2" | "tier_p2" | "p2_core" => Ok(Self::P2),
            "p3" | "tier_p3" | "p3_parity" => Ok(Self::P3),
            other => Err(format!("unknown parity tier '{other}'")),
        }
    }
}

/// Std-only mirror of the 35 shared `ParityFeature` snake_case identifiers.
///
/// The canonical order and exact names match
/// `lumina_core::parity_capabilities::ParityFeature::ALL` (Compass PR #116).
/// Unknown/future strings are rejected by [`FromStr`] and preserved in
/// [`UiParityCapabilities::unknown_features`] when parsing a feature list.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiParityFeature {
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

impl UiParityFeature {
    /// All 35 known parity flags in the shared canonical order.
    pub const ALL: [Self; 35] = [
        Self::SubtitleDiscovery,
        Self::SubtitleBasicStyling,
        Self::AdvancedSubtitleTools,
        Self::LibraryScan,
        Self::LibraryResume,
        Self::History,
        Self::Playlists,
        Self::Favorites,
        Self::Search,
        Self::Themes,
        Self::Locale,
        Self::Shortcuts,
        Self::BackgroundAudio,
        Self::MiniPlayer,
        Self::MediaSession,
        Self::AudioEqualizer,
        Self::AudioCrossfade,
        Self::AudioGapless,
        Self::AudioReplayGain,
        Self::AudioChannelMix,
        Self::VideoTransform,
        Self::VideoCrop,
        Self::VideoRotate,
        Self::VideoDeinterlace,
        Self::Hdr,
        Self::ToneMapping,
        Self::ColorManagement,
        Self::SeekThumbnails,
        Self::Danmaku,
        Self::PlaybackProfiles,
        Self::SmartChapterSkip,
        Self::Bookmarks,
        Self::SleepTimer,
        Self::WatchStats,
        Self::ContinueWatching,
    ];

    /// Stable snake_case identifier matching the shared `ParityFeature`.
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

impl fmt::Display for UiParityFeature {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for UiParityFeature {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let normalized = value.trim().to_ascii_lowercase();
        match normalized.as_str() {
            "subtitle_discovery" => Ok(Self::SubtitleDiscovery),
            "subtitle_basic_styling" => Ok(Self::SubtitleBasicStyling),
            "advanced_subtitle_tools" => Ok(Self::AdvancedSubtitleTools),
            "library_scan" => Ok(Self::LibraryScan),
            "library_resume" => Ok(Self::LibraryResume),
            "history" => Ok(Self::History),
            "playlists" => Ok(Self::Playlists),
            "favorites" => Ok(Self::Favorites),
            "search" => Ok(Self::Search),
            "themes" => Ok(Self::Themes),
            "locale" => Ok(Self::Locale),
            "shortcuts" => Ok(Self::Shortcuts),
            "background_audio" => Ok(Self::BackgroundAudio),
            "mini_player" => Ok(Self::MiniPlayer),
            "media_session" => Ok(Self::MediaSession),
            "audio_equalizer" => Ok(Self::AudioEqualizer),
            "audio_crossfade" => Ok(Self::AudioCrossfade),
            "audio_gapless" => Ok(Self::AudioGapless),
            "audio_replay_gain" => Ok(Self::AudioReplayGain),
            "audio_channel_mix" => Ok(Self::AudioChannelMix),
            "video_transform" => Ok(Self::VideoTransform),
            "video_crop" => Ok(Self::VideoCrop),
            "video_rotate" => Ok(Self::VideoRotate),
            "video_deinterlace" => Ok(Self::VideoDeinterlace),
            "hdr" => Ok(Self::Hdr),
            "tone_mapping" => Ok(Self::ToneMapping),
            "color_management" => Ok(Self::ColorManagement),
            "seek_thumbnails" => Ok(Self::SeekThumbnails),
            "danmaku" => Ok(Self::Danmaku),
            "playback_profiles" => Ok(Self::PlaybackProfiles),
            "smart_chapter_skip" => Ok(Self::SmartChapterSkip),
            "bookmarks" => Ok(Self::Bookmarks),
            "sleep_timer" => Ok(Self::SleepTimer),
            "watch_stats" => Ok(Self::WatchStats),
            "continue_watching" => Ok(Self::ContinueWatching),
            other => Err(format!("unknown parity feature '{other}'")),
        }
    }
}

/// Canonical mobile P2/P3 capability declaration over the 35 shared parity
/// feature identifiers.
///
/// [`Default`] declares no features (all off/false), deduplicates and orders
/// known features in [`UiParityFeature::ALL`] order, and preserves unknown/
/// future feature strings in [`Self::unknown_features`] so forward-compatible
/// payloads never fail parsing.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct UiParityCapabilities {
    /// Declared known features in canonical [`UiParityFeature::ALL`] order,
    /// deduplicated.
    pub features: Vec<UiParityFeature>,
    /// Unknown/future parity feature strings, trimmed, deduplicated and sorted.
    pub unknown_features: Vec<String>,
}

impl UiParityCapabilities {
    /// Build a canonical set from known features, deduplicating and ordering
    /// them in [`UiParityFeature::ALL`] order.
    pub fn from_features<I>(features: I) -> Self
    where
        I: IntoIterator<Item = UiParityFeature>,
    {
        let requested: Vec<UiParityFeature> = features.into_iter().collect();
        Self {
            features: UiParityFeature::ALL
                .into_iter()
                .filter(|feature| requested.contains(feature))
                .collect(),
            unknown_features: Vec::new(),
        }
    }

    /// Parse raw feature strings from an FFI/bridge payload.
    ///
    /// Known snake_case strings are matched case-insensitively after trimming;
    /// unknown/future strings are preserved in [`Self::unknown_features`] instead
    /// of failing. The result is sanitized and canonicalized.
    pub fn from_feature_strings<I, S>(features: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<str>,
    {
        let mut capabilities = Self::default();
        for raw in features {
            let value = raw.as_ref().trim();
            if value.is_empty() {
                continue;
            }
            match value.parse::<UiParityFeature>() {
                Ok(feature) => capabilities.features.push(feature),
                Err(_) => capabilities.unknown_features.push(value.to_string()),
            }
        }
        capabilities.sanitized()
    }

    /// Normalize known features into canonical order and deduplicate unknown
    /// strings (dropping empties and strings that now parse as known features).
    pub fn sanitized(mut self) -> Self {
        self.features = UiParityFeature::ALL
            .into_iter()
            .filter(|feature| self.features.contains(feature))
            .collect();
        let mut unknown = std::mem::take(&mut self.unknown_features)
            .into_iter()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty() && value.parse::<UiParityFeature>().is_err())
            .collect::<Vec<_>>();
        unknown.sort();
        unknown.dedup();
        self.unknown_features = unknown;
        self
    }

    /// True when `feature` is declared.
    pub fn supports(&self, feature: UiParityFeature) -> bool {
        self.features.contains(&feature)
    }

    /// True when all `features` are declared.
    pub fn supports_all(&self, features: &[UiParityFeature]) -> bool {
        features.iter().all(|feature| self.supports(*feature))
    }

    /// Parse a known feature string and check support; unknown strings return
    /// `false` (use [`Self::declares_feature`] to check preserved unknowns).
    pub fn supports_feature_str(&self, feature: &str) -> bool {
        feature
            .trim()
            .parse::<UiParityFeature>()
            .map(|feature| self.supports(feature))
            .unwrap_or(false)
    }

    /// True when `feature` is a declared known feature or a preserved unknown
    /// future feature string.
    pub fn declares_feature(&self, feature: &str) -> bool {
        let value = feature.trim();
        if value.is_empty() {
            return false;
        }
        match value.parse::<UiParityFeature>() {
            Ok(feature) => self.supports(feature),
            Err(_) => self
                .unknown_features
                .iter()
                .any(|unknown| unknown.eq_ignore_ascii_case(value)),
        }
    }

    /// True when any unknown/future feature string was preserved.
    pub fn has_unknown_features(&self) -> bool {
        !self.unknown_features.is_empty()
    }

    /// Derive the legacy six [`UiP2PlatformCapabilities`] aliases from the 35
    /// canonical parity flags using the exact mapping:
    ///
    /// * `media_library = library_scan && library_resume`
    /// * `history_playlists_favorites_search = history && playlists && favorites && search`
    /// * `themes_locale = themes && locale`
    /// * `background_audio_mini_player = background_audio && mini_player`
    /// * `media_session = media_session`
    /// * `keyboard_pointer_shortcuts = shortcuts`
    pub fn legacy_p2_platform(&self) -> UiP2PlatformCapabilities {
        UiP2PlatformCapabilities {
            media_library: self.supports(UiParityFeature::LibraryScan)
                && self.supports(UiParityFeature::LibraryResume),
            history_playlists_favorites_search: self.supports(UiParityFeature::History)
                && self.supports(UiParityFeature::Playlists)
                && self.supports(UiParityFeature::Favorites)
                && self.supports(UiParityFeature::Search),
            themes_locale: self.supports(UiParityFeature::Themes)
                && self.supports(UiParityFeature::Locale),
            background_audio_mini_player: self.supports(UiParityFeature::BackgroundAudio)
                && self.supports(UiParityFeature::MiniPlayer),
            media_session: self.supports(UiParityFeature::MediaSession),
            keyboard_pointer_shortcuts: self.supports(UiParityFeature::Shortcuts),
        }
    }

    /// Convert legacy `p2Capabilities` payload flags into canonical parity
    /// features for backward-compatible decoding.
    ///
    /// Each legacy boolean maps back by declaring every flag in its conjunction
    /// when true and none when false, so
    /// `from_legacy_p2_platform(p).legacy_p2_platform() == p` for every legacy
    /// payload. Canonical parity feature lists always take precedence over this
    /// compatibility conversion when both are present.
    pub fn from_legacy_p2_platform(platform: UiP2PlatformCapabilities) -> Self {
        let mut features = Vec::new();
        if platform.media_library {
            features.push(UiParityFeature::LibraryScan);
            features.push(UiParityFeature::LibraryResume);
        }
        if platform.history_playlists_favorites_search {
            features.push(UiParityFeature::History);
            features.push(UiParityFeature::Playlists);
            features.push(UiParityFeature::Favorites);
            features.push(UiParityFeature::Search);
        }
        if platform.themes_locale {
            features.push(UiParityFeature::Themes);
            features.push(UiParityFeature::Locale);
        }
        if platform.background_audio_mini_player {
            features.push(UiParityFeature::BackgroundAudio);
            features.push(UiParityFeature::MiniPlayer);
        }
        if platform.media_session {
            features.push(UiParityFeature::MediaSession);
        }
        if platform.keyboard_pointer_shortcuts {
            features.push(UiParityFeature::Shortcuts);
        }
        Self::from_features(features)
    }
}

impl UiP2PlatformCapabilities {
    /// Derive legacy P2 platform aliases from canonical parity capabilities.
    pub fn from_parity(parity: &UiParityCapabilities) -> Self {
        parity.legacy_p2_platform()
    }
}

/// Owner-approved mobile exemption identifiers.
///
/// This is the complete and only exemption list (owner-approved 2026-12-18 in
/// `docs/PARITY.md`). Each feature is permanently unsupported on mobile and
/// exposes its owner-approved reason; constructing any view cannot declare it
/// supported and wire parsers coerce attempted claims to `false`. Exemptions
/// are separate mobile-core-owned deny flags and are never part of the 35
/// shared parity features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiExemptFeature {
    /// GLSL shader stack / mpv-only filters (debanding, motion interpolation
    /// and libmpv filter graphs).
    GlslShadersMpvFilters,
    /// yt-dlp stream resolution.
    YtdlpStreamResolution,
    /// ffmpeg CLI-dependent features: clip/GIF/WebP export, contact sheets,
    /// subtitle burn-in and embedded transcript extraction.
    FfmpegCliDependentFeatures,
}

impl UiExemptFeature {
    /// The complete owner-approved exemption list in parity-matrix order.
    pub const ALL: [Self; 3] = [
        Self::GlslShadersMpvFilters,
        Self::YtdlpStreamResolution,
        Self::FfmpegCliDependentFeatures,
    ];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::GlslShadersMpvFilters => "glsl_shaders_mpv_filters",
            Self::YtdlpStreamResolution => "ytdlp_stream_resolution",
            Self::FfmpegCliDependentFeatures => "ffmpeg_cli_dependent_features",
        }
    }

    /// Stable locale key shells map to their translated explanation.
    pub const fn reason_key(self) -> &'static str {
        match self {
            Self::GlslShadersMpvFilters => "mobile.exempt.glsl_shaders_mpv_filters",
            Self::YtdlpStreamResolution => "mobile.exempt.ytdlp_stream_resolution",
            Self::FfmpegCliDependentFeatures => "mobile.exempt.ffmpeg_cli_dependent_features",
        }
    }

    /// Owner-approved exemption reason (English; shells localize via
    /// [`Self::reason_key`]).
    pub const fn reason(self) -> &'static str {
        match self {
            Self::GlslShadersMpvFilters => {
                "owner-approved mobile exemption: mpv/GLSL filter graph is not available on mobile backends (debanding, motion interpolation and libmpv filter graphs)"
            }
            Self::YtdlpStreamResolution => {
                "owner-approved mobile exemption: external yt-dlp CLI is unavailable in the mobile sandbox; direct HTTP/HTTPS/HLS playback must still work without yt-dlp"
            }
            Self::FfmpegCliDependentFeatures => {
                "owner-approved mobile exemption: external ffmpeg CLI is unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction)"
            }
        }
    }

    /// Always `false`: exempt features can never be declared supported.
    pub const fn is_supported(self) -> bool {
        false
    }

    /// Parity feature group covered by this exemption.
    pub const fn group(self) -> UiMobileFeatureGroup {
        match self {
            Self::GlslShadersMpvFilters => UiMobileFeatureGroup::GlslShadersMpvFilters,
            Self::YtdlpStreamResolution => UiMobileFeatureGroup::YtdlpStreamResolution,
            Self::FfmpegCliDependentFeatures => UiMobileFeatureGroup::FfmpegCliDependentFeatures,
        }
    }
}

impl fmt::Display for UiExemptFeature {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for UiExemptFeature {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "glsl_shaders_mpv_filters" | "glsl_shaders" | "mpv_filters" | "mpv_only_filters" => {
                Ok(Self::GlslShadersMpvFilters)
            }
            "ytdlp_stream_resolution" | "yt_dlp" | "ytdlp" => Ok(Self::YtdlpStreamResolution),
            "ffmpeg_cli_dependent_features"
            | "ffmpeg_cli"
            | "ffmpeg_export"
            | "ffmpeg_dependent_features" => Ok(Self::FfmpegCliDependentFeatures),
            other => Err(format!("unknown mobile exemption feature '{other}'")),
        }
    }
}

/// Every P2 and P3 feature group in `docs/PARITY.md`.
///
/// The first seven variants match [`UiP2Group::ALL`] in order (P2 core
/// experience); the remaining eleven match the P3 parity matrix in order. Each
/// non-exempt group maps to the subset of the 35 canonical parity features
/// required for that group; exempt groups have no parity features and are
/// always unsupported.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiMobileFeatureGroup {
    /// P2: Subtitle discovery + basic styling.
    SubtitleDiscoveryAndStyling,
    /// P2: Media library (scan/grid/resume).
    MediaLibrary,
    /// P2: History / playlists / favorites / search.
    HistoryPlaylistsFavoritesSearch,
    /// P2: Themes / locale.
    ThemesLocale,
    /// P2: Background audio / mini player.
    BackgroundAudioMiniPlayer,
    /// P2: System media session / integration.
    MediaSession,
    /// P2: Keyboard / pointer shortcuts.
    KeyboardPointerShortcuts,
    /// P3: Advanced subtitle tools.
    AdvancedSubtitleTools,
    /// P3: Audio engine (EQ/crossfade/gapless/ReplayGain/channel mix).
    AudioEngine,
    /// P3: Video transforms / crop / rotate / deinterlace.
    VideoTransforms,
    /// P3: HDR / tone mapping / color.
    HdrToneMappingColor,
    /// P3: GLSL shaders / mpv-only filters (owner-approved exemption).
    GlslShadersMpvFilters,
    /// P3: Seek thumbnails.
    SeekThumbnails,
    /// P3: Danmaku.
    Danmaku,
    /// P3: yt-dlp stream resolution (owner-approved exemption).
    YtdlpStreamResolution,
    /// P3: ffmpeg export / contact sheets / subtitle burn-in / embedded
    /// transcript extraction (owner-approved exemption).
    FfmpegCliDependentFeatures,
    /// P3: Playback profiles / smart chapter skip / bookmarks.
    PlaybackProfilesChapterSkipBookmarks,
    /// P3: Sleep timer / watch stats / continue watching.
    SleepTimerWatchStatsContinueWatching,
}

impl UiMobileFeatureGroup {
    /// All 18 groups in canonical parity order (7 P2 then 11 P3).
    pub const ALL: [Self; 18] = [
        Self::SubtitleDiscoveryAndStyling,
        Self::MediaLibrary,
        Self::HistoryPlaylistsFavoritesSearch,
        Self::ThemesLocale,
        Self::BackgroundAudioMiniPlayer,
        Self::MediaSession,
        Self::KeyboardPointerShortcuts,
        Self::AdvancedSubtitleTools,
        Self::AudioEngine,
        Self::VideoTransforms,
        Self::HdrToneMappingColor,
        Self::GlslShadersMpvFilters,
        Self::SeekThumbnails,
        Self::Danmaku,
        Self::YtdlpStreamResolution,
        Self::FfmpegCliDependentFeatures,
        Self::PlaybackProfilesChapterSkipBookmarks,
        Self::SleepTimerWatchStatsContinueWatching,
    ];

    /// The seven P2 groups in canonical order.
    pub const P2_GROUPS: [Self; 7] = [
        Self::SubtitleDiscoveryAndStyling,
        Self::MediaLibrary,
        Self::HistoryPlaylistsFavoritesSearch,
        Self::ThemesLocale,
        Self::BackgroundAudioMiniPlayer,
        Self::MediaSession,
        Self::KeyboardPointerShortcuts,
    ];

    /// The eleven P3 groups in canonical order.
    pub const P3_GROUPS: [Self; 11] = [
        Self::AdvancedSubtitleTools,
        Self::AudioEngine,
        Self::VideoTransforms,
        Self::HdrToneMappingColor,
        Self::GlslShadersMpvFilters,
        Self::SeekThumbnails,
        Self::Danmaku,
        Self::YtdlpStreamResolution,
        Self::FfmpegCliDependentFeatures,
        Self::PlaybackProfilesChapterSkipBookmarks,
        Self::SleepTimerWatchStatsContinueWatching,
    ];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::SubtitleDiscoveryAndStyling => "subtitle_discovery_and_styling",
            Self::MediaLibrary => "media_library",
            Self::HistoryPlaylistsFavoritesSearch => "history_playlists_favorites_search",
            Self::ThemesLocale => "themes_locale",
            Self::BackgroundAudioMiniPlayer => "background_audio_mini_player",
            Self::MediaSession => "media_session",
            Self::KeyboardPointerShortcuts => "keyboard_pointer_shortcuts",
            Self::AdvancedSubtitleTools => "advanced_subtitle_tools",
            Self::AudioEngine => "audio_engine",
            Self::VideoTransforms => "video_transforms",
            Self::HdrToneMappingColor => "hdr_tone_mapping_color",
            Self::GlslShadersMpvFilters => "glsl_shaders_mpv_filters",
            Self::SeekThumbnails => "seek_thumbnails",
            Self::Danmaku => "danmaku",
            Self::YtdlpStreamResolution => "ytdlp_stream_resolution",
            Self::FfmpegCliDependentFeatures => "ffmpeg_cli_dependent_features",
            Self::PlaybackProfilesChapterSkipBookmarks => {
                "playback_profiles_chapter_skip_bookmarks"
            }
            Self::SleepTimerWatchStatsContinueWatching => {
                "sleep_timer_watch_stats_continue_watching"
            }
        }
    }

    /// Parity tier (P2 or P3) of this group.
    pub const fn tier(self) -> UiParityTier {
        if matches!(
            self,
            Self::SubtitleDiscoveryAndStyling
                | Self::MediaLibrary
                | Self::HistoryPlaylistsFavoritesSearch
                | Self::ThemesLocale
                | Self::BackgroundAudioMiniPlayer
                | Self::MediaSession
                | Self::KeyboardPointerShortcuts
        ) {
            UiParityTier::P2
        } else {
            UiParityTier::P3
        }
    }

    /// Existing [`UiP2Group`] for P2 variants; `None` for P3 variants.
    pub const fn p2_group(self) -> Option<UiP2Group> {
        match self {
            Self::SubtitleDiscoveryAndStyling => Some(UiP2Group::SubtitleDiscoveryAndStyling),
            Self::MediaLibrary => Some(UiP2Group::MediaLibrary),
            Self::HistoryPlaylistsFavoritesSearch => {
                Some(UiP2Group::HistoryPlaylistsFavoritesSearch)
            }
            Self::ThemesLocale => Some(UiP2Group::ThemesLocale),
            Self::BackgroundAudioMiniPlayer => Some(UiP2Group::BackgroundAudioMiniPlayer),
            Self::MediaSession => Some(UiP2Group::MediaSession),
            Self::KeyboardPointerShortcuts => Some(UiP2Group::KeyboardPointerShortcuts),
            _ => None,
        }
    }

    /// Owner-approved exemption covering this group, if any.
    pub const fn exemption(self) -> Option<UiExemptFeature> {
        match self {
            Self::GlslShadersMpvFilters => Some(UiExemptFeature::GlslShadersMpvFilters),
            Self::YtdlpStreamResolution => Some(UiExemptFeature::YtdlpStreamResolution),
            Self::FfmpegCliDependentFeatures => Some(UiExemptFeature::FfmpegCliDependentFeatures),
            _ => None,
        }
    }

    /// True when this group is one of the owner-approved mobile exemptions.
    pub const fn is_exempt(self) -> bool {
        self.exemption().is_some()
    }

    /// Canonical parity features required for this group to be reported
    /// supported. Concatenated groups require every feature in the list.
    /// Exempt groups return an empty slice because they are never supported by
    /// parity flags.
    pub const fn required_parity_features(self) -> &'static [UiParityFeature] {
        match self {
            Self::SubtitleDiscoveryAndStyling => &[
                UiParityFeature::SubtitleDiscovery,
                UiParityFeature::SubtitleBasicStyling,
            ],
            Self::MediaLibrary => &[UiParityFeature::LibraryScan, UiParityFeature::LibraryResume],
            Self::HistoryPlaylistsFavoritesSearch => &[
                UiParityFeature::History,
                UiParityFeature::Playlists,
                UiParityFeature::Favorites,
                UiParityFeature::Search,
            ],
            Self::ThemesLocale => &[UiParityFeature::Themes, UiParityFeature::Locale],
            Self::BackgroundAudioMiniPlayer => &[
                UiParityFeature::BackgroundAudio,
                UiParityFeature::MiniPlayer,
            ],
            Self::MediaSession => &[UiParityFeature::MediaSession],
            Self::KeyboardPointerShortcuts => &[UiParityFeature::Shortcuts],
            Self::AdvancedSubtitleTools => &[UiParityFeature::AdvancedSubtitleTools],
            Self::AudioEngine => &[
                UiParityFeature::AudioEqualizer,
                UiParityFeature::AudioCrossfade,
                UiParityFeature::AudioGapless,
                UiParityFeature::AudioReplayGain,
                UiParityFeature::AudioChannelMix,
            ],
            Self::VideoTransforms => &[
                UiParityFeature::VideoTransform,
                UiParityFeature::VideoCrop,
                UiParityFeature::VideoRotate,
                UiParityFeature::VideoDeinterlace,
            ],
            Self::HdrToneMappingColor => &[
                UiParityFeature::Hdr,
                UiParityFeature::ToneMapping,
                UiParityFeature::ColorManagement,
            ],
            Self::GlslShadersMpvFilters
            | Self::YtdlpStreamResolution
            | Self::FfmpegCliDependentFeatures => &[],
            Self::SeekThumbnails => &[UiParityFeature::SeekThumbnails],
            Self::Danmaku => &[UiParityFeature::Danmaku],
            Self::PlaybackProfilesChapterSkipBookmarks => &[
                UiParityFeature::PlaybackProfiles,
                UiParityFeature::SmartChapterSkip,
                UiParityFeature::Bookmarks,
            ],
            Self::SleepTimerWatchStatsContinueWatching => &[
                UiParityFeature::SleepTimer,
                UiParityFeature::WatchStats,
                UiParityFeature::ContinueWatching,
            ],
        }
    }
}

impl fmt::Display for UiMobileFeatureGroup {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for UiMobileFeatureGroup {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "subtitle_discovery_and_styling" => Ok(Self::SubtitleDiscoveryAndStyling),
            "media_library" => Ok(Self::MediaLibrary),
            "history_playlists_favorites_search" => Ok(Self::HistoryPlaylistsFavoritesSearch),
            "themes_locale" => Ok(Self::ThemesLocale),
            "background_audio_mini_player" => Ok(Self::BackgroundAudioMiniPlayer),
            "media_session" => Ok(Self::MediaSession),
            "keyboard_pointer_shortcuts" => Ok(Self::KeyboardPointerShortcuts),
            "advanced_subtitle_tools" => Ok(Self::AdvancedSubtitleTools),
            "audio_engine" => Ok(Self::AudioEngine),
            "video_transforms" | "video_transforms_crop_rotate_deinterlace" => {
                Ok(Self::VideoTransforms)
            }
            "hdr_tone_mapping_color" | "hdr" => Ok(Self::HdrToneMappingColor),
            "glsl_shaders_mpv_filters" | "glsl_shaders" | "mpv_filters" => {
                Ok(Self::GlslShadersMpvFilters)
            }
            "seek_thumbnails" => Ok(Self::SeekThumbnails),
            "danmaku" => Ok(Self::Danmaku),
            "ytdlp_stream_resolution" | "yt_dlp" | "ytdlp" => Ok(Self::YtdlpStreamResolution),
            "ffmpeg_cli_dependent_features" | "ffmpeg_cli_export" | "ffmpeg_export" => {
                Ok(Self::FfmpegCliDependentFeatures)
            }
            "playback_profiles_chapter_skip_bookmarks"
            | "playback_profiles_smart_chapter_skip_bookmarks" => {
                Ok(Self::PlaybackProfilesChapterSkipBookmarks)
            }
            "sleep_timer_watch_stats_continue_watching" | "sleep_timer_continue_watching" => {
                Ok(Self::SleepTimerWatchStatsContinueWatching)
            }
            other => Err(format!("unknown mobile feature group '{other}'")),
        }
    }
}

/// Mobile shell/bridge targets sharing this contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiMobileShell {
    /// Android Kotlin shell over the JNI bridge.
    AndroidKotlin,
    /// iOS/iPadOS Swift shell over the C ABI bridge.
    IosSwift,
    /// HarmonyOS ArkTS shell over the NAPI bridge.
    OhosArkTs,
}

impl UiMobileShell {
    /// All three shell targets in canonical order.
    pub const ALL: [Self; 3] = [Self::AndroidKotlin, Self::IosSwift, Self::OhosArkTs];

    /// Stable snake_case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AndroidKotlin => "android_kotlin",
            Self::IosSwift => "ios_swift",
            Self::OhosArkTs => "ohos_arkts",
        }
    }

    /// Default graceful degradation action for this shell.
    ///
    /// Android/Kotlin defaults to disabling unsupported controls, iOS/Swift
    /// defaults to hiding unsupported surfaces, and HarmonyOS/ArkTS defaults
    /// to explaining them. Shells may still choose another action explicitly
    /// via [`UiDegradePolicy`]; all three choices are always non-supporting and
    /// must never crash or silently fail.
    pub const fn default_degrade_action(self) -> UiDegradeAction {
        match self {
            Self::AndroidKotlin => UiDegradeAction::Disable,
            Self::IosSwift => UiDegradeAction::Hide,
            Self::OhosArkTs => UiDegradeAction::Explain,
        }
    }
}

impl fmt::Display for UiMobileShell {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for UiMobileShell {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "android_kotlin" | "android" | "kotlin" | "jni" => Ok(Self::AndroidKotlin),
            "ios_swift" | "ios" | "ipados" | "swift" | "c_abi" => Ok(Self::IosSwift),
            "ohos_arkts" | "ohos" | "harmonyos" | "arkts" | "napi" => Ok(Self::OhosArkTs),
            other => Err(format!("unknown mobile shell '{other}'")),
        }
    }
}

/// Explicit non-supporting degradation action a shell applies to an
/// unsupported or exempt capability.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiDegradeAction {
    /// Disable the affected control while leaving it visible with its reason.
    Disable,
    /// Hide the affected control/surface.
    Hide,
    /// Keep an explanatory entry that tells the user why the capability is
    /// unavailable.
    Explain,
}

impl UiDegradeAction {
    /// All actions in canonical order.
    pub const ALL: [Self; 3] = [Self::Disable, Self::Hide, Self::Explain];

    /// Stable snake_case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Disable => "disable",
            Self::Hide => "hide",
            Self::Explain => "explain",
        }
    }
}

impl fmt::Display for UiDegradeAction {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for UiDegradeAction {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "disable" | "disabled" => Ok(Self::Disable),
            "hide" | "hidden" => Ok(Self::Hide),
            "explain" | "explained" => Ok(Self::Explain),
            other => Err(format!("unknown degradation action '{other}'")),
        }
    }
}

/// Per-shell degradation policy used by [`UiP2P3CapabilityView`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct UiDegradePolicy {
    /// Action for unsupported non-exempt groups.
    pub unsupported_group: UiDegradeAction,
    /// Action for the fixed owner-approved exemptions.
    pub exempt_feature: UiDegradeAction,
}

impl UiDegradePolicy {
    /// Construct a policy with separate actions for unsupported groups and
    /// exemptions.
    pub const fn new(unsupported_group: UiDegradeAction, exempt_feature: UiDegradeAction) -> Self {
        Self {
            unsupported_group,
            exempt_feature,
        }
    }

    /// Default policy for `shell` (both classes use the shell's default action;
    /// see [`UiMobileShell::default_degrade_action`]).
    pub const fn for_shell(shell: UiMobileShell) -> Self {
        let action = shell.default_degrade_action();
        Self {
            unsupported_group: action,
            exempt_feature: action,
        }
    }

    /// Uniform policy using the same action for both classes.
    pub const fn uniform(action: UiDegradeAction) -> Self {
        Self {
            unsupported_group: action,
            exempt_feature: action,
        }
    }
}

/// Explicit outcome returned by [`UiP2P3CapabilityView::degradation`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiDegradeOutcome {
    /// The capability is supported and the shell can present it normally.
    Supported,
    /// The capability is unavailable; the shell must apply `action` and can
    /// show/localize `reason` via `reason_key`.
    Degraded {
        /// Non-supporting action selected for this shell/policy.
        action: UiDegradeAction,
        /// English diagnostic/fallback reason.
        reason: &'static str,
        /// Stable locale key for the shell's i18n catalog.
        reason_key: &'static str,
        /// Owner-approved exemption covering this group, when applicable.
        exemption: Option<UiExemptFeature>,
    },
}

impl UiDegradeOutcome {
    /// True only for [`Self::Supported`].
    pub const fn is_supported(self) -> bool {
        matches!(self, Self::Supported)
    }

    /// Action for degraded outcomes; `None` when supported.
    pub const fn action(self) -> Option<UiDegradeAction> {
        match self {
            Self::Supported => None,
            Self::Degraded { action, .. } => Some(action),
        }
    }

    /// English reason for degraded outcomes; `None` when supported.
    pub const fn reason(self) -> Option<&'static str> {
        match self {
            Self::Supported => None,
            Self::Degraded { reason, .. } => Some(reason),
        }
    }

    /// Stable locale key for degraded outcomes; `None` when supported.
    pub const fn reason_key(self) -> Option<&'static str> {
        match self {
            Self::Supported => None,
            Self::Degraded { reason_key, .. } => Some(reason_key),
        }
    }

    /// Owner-approved exemption for degraded exempt groups.
    pub const fn exemption(self) -> Option<UiExemptFeature> {
        match self {
            Self::Supported => None,
            Self::Degraded { exemption, .. } => exemption,
        }
    }
}

/// Explicit degradation result for one shell and one parity group.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiDegradeDecision {
    /// Shell the decision applies to.
    pub shell: UiMobileShell,
    /// Parity group being reported.
    pub group: UiMobileFeatureGroup,
    /// Supported or degraded-with-action outcome.
    pub outcome: UiDegradeOutcome,
}

impl UiDegradeDecision {
    /// True when this group is supported for this shell.
    pub const fn is_supported(&self) -> bool {
        self.outcome.is_supported()
    }

    /// Non-supporting action for degraded groups; `None` when supported.
    pub const fn action(&self) -> Option<UiDegradeAction> {
        self.outcome.action()
    }

    /// English reason for degraded groups; `None` when supported.
    pub const fn reason(&self) -> Option<&'static str> {
        self.outcome.reason()
    }

    /// Stable locale key for degraded groups; `None` when supported.
    pub const fn reason_key(&self) -> Option<&'static str> {
        self.outcome.reason_key()
    }

    /// Owner-approved exemption when this group is exempt.
    pub const fn exemption(&self) -> Option<UiExemptFeature> {
        self.outcome.exemption()
    }
}

/// Additive combined P2/P3 mobile capability view.
///
/// Wraps the existing core [`UiCapabilitySnapshot`] plus the single canonical
/// [`UiParityCapabilities`] 35-flag mobile P2/P3 model. Legacy
/// [`UiP2PlatformCapabilities`] flags are derived from the 35 flags; the
/// existing [`UiP2CapabilityView`] behavior is preserved by [`Self::p2_view`].
/// Exempt groups are never supported regardless of parity features because they
/// have no parity flags and are fixed deny flags.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct UiP2P3CapabilityView {
    /// Existing T2 core capability snapshot (39 features, hwdec, bounds,
    /// unknown/future feature strings, revision).
    pub core: UiCapabilitySnapshot,
    /// Canonical mobile P2/P3 capabilities over the 35 shared parity features
    /// (default empty/all off) plus preserved unknown feature strings.
    pub parity: UiParityCapabilities,
}

impl UiP2P3CapabilityView {
    /// Build a view by cloning `core` and retaining canonical parity
    /// capabilities.
    pub fn from_snapshot(core: &UiCapabilitySnapshot, parity: UiParityCapabilities) -> Self {
        Self {
            core: core.clone(),
            parity,
        }
    }

    /// Build a view from an owned core snapshot and canonical parity
    /// capabilities.
    pub fn new(core: UiCapabilitySnapshot, parity: UiParityCapabilities) -> Self {
        Self { core, parity }
    }

    /// Legacy six P2 platform aliases derived from the 35 canonical parity
    /// flags with the exact mapping on
    /// [`UiParityCapabilities::legacy_p2_platform`].
    pub fn legacy_p2_platform(&self) -> UiP2PlatformCapabilities {
        self.parity.legacy_p2_platform()
    }

    /// Existing P2 combined view over the same core snapshot and the legacy P2
    /// aliases derived from the 35 parity flags. Existing
    /// [`UiP2CapabilityView`] behavior (including T2-derived subtitle bits) is
    /// unchanged.
    pub fn p2_view(&self) -> UiP2CapabilityView {
        UiP2CapabilityView::from_snapshot(&self.core, self.legacy_p2_platform())
    }

    /// Derived P2 subtitle capability group from the core snapshot (existing
    /// behavior).
    pub fn subtitle_capabilities(&self) -> UiP2SubtitleCapabilities {
        self.core.p2_subtitle_capabilities()
    }

    /// True when both audio and subtitle track switching are advertised by the
    /// core snapshot.
    pub fn supports_audio_subtitle_track_switching(&self) -> bool {
        self.core.supports_audio_subtitle_track_switching()
    }

    /// True when `group` is supported under this view.
    ///
    /// Non-exempt groups require every canonical parity feature returned by
    /// [`UiMobileFeatureGroup::required_parity_features`] to be declared; all
    /// flags default off. Exempt groups are always `false`.
    pub fn supports_group(&self, group: UiMobileFeatureGroup) -> bool {
        if group.is_exempt() {
            return false;
        }
        let required = group.required_parity_features();
        !required.is_empty() && self.parity.supports_all(required)
    }

    /// All supported groups in canonical parity order.
    pub fn supported_groups(&self) -> Vec<UiMobileFeatureGroup> {
        UiMobileFeatureGroup::ALL
            .into_iter()
            .filter(|group| self.supports_group(*group))
            .collect()
    }

    /// All unsupported/degraded groups in canonical parity order.
    pub fn unsupported_groups(&self) -> Vec<UiMobileFeatureGroup> {
        UiMobileFeatureGroup::ALL
            .into_iter()
            .filter(|group| !self.supports_group(*group))
            .collect()
    }

    /// Fixed flag for the GLSL shader/mpv-only filter exemption: always
    /// `false`.
    pub const fn glsl_shaders_supported(&self) -> bool {
        false
    }

    /// Fixed flag for the yt-dlp stream resolution exemption: always `false`.
    pub const fn ytdlp_stream_resolution_supported(&self) -> bool {
        false
    }

    /// Fixed flag for the ffmpeg CLI-dependent features exemption: always
    /// `false`.
    pub const fn ffmpeg_cli_dependent_features_supported(&self) -> bool {
        false
    }

    /// Fixed exemption flag lookup: always `false` for every
    /// [`UiExemptFeature`].
    pub const fn exemption_supported(&self, _feature: UiExemptFeature) -> bool {
        false
    }

    /// Explicit degradation decision for `shell` and `group` using the shell's
    /// default policy ([`UiDegradePolicy::for_shell`]).
    pub fn degradation(
        &self,
        shell: UiMobileShell,
        group: UiMobileFeatureGroup,
    ) -> UiDegradeDecision {
        self.degradation_with_policy(shell, UiDegradePolicy::for_shell(shell), group)
    }

    /// Explicit degradation decision for `shell`, custom `policy` and `group`.
    ///
    /// Supported groups return [`UiDegradeOutcome::Supported`]. Exempt groups
    /// always return a degraded outcome with the owner-approved reason and the
    /// policy's `exempt_feature` action, even if all parity features are set.
    /// Other unsupported groups return degradation with `unsupported_group`
    /// action and the generic unsupported reason key.
    pub fn degradation_with_policy(
        &self,
        shell: UiMobileShell,
        policy: UiDegradePolicy,
        group: UiMobileFeatureGroup,
    ) -> UiDegradeDecision {
        let outcome = if let Some(exemption) = group.exemption() {
            UiDegradeOutcome::Degraded {
                action: policy.exempt_feature,
                reason: exemption.reason(),
                reason_key: exemption.reason_key(),
                exemption: Some(exemption),
            }
        } else if self.supports_group(group) {
            UiDegradeOutcome::Supported
        } else {
            UiDegradeOutcome::Degraded {
                action: policy.unsupported_group,
                reason: UNSUPPORTED_CAPABILITY_REASON,
                reason_key: UNSUPPORTED_CAPABILITY_REASON_KEY,
                exemption: None,
            }
        };
        UiDegradeDecision {
            shell,
            group,
            outcome,
        }
    }

    /// One degradation decision per parity group using the shell's default
    /// policy, in canonical [`UiMobileFeatureGroup::ALL`] order.
    pub fn degradations(&self, shell: UiMobileShell) -> Vec<UiDegradeDecision> {
        self.degradations_with_policy(shell, UiDegradePolicy::for_shell(shell))
    }

    /// One degradation decision per parity group using a custom policy.
    pub fn degradations_with_policy(
        &self,
        shell: UiMobileShell,
        policy: UiDegradePolicy,
    ) -> Vec<UiDegradeDecision> {
        UiMobileFeatureGroup::ALL
            .into_iter()
            .map(|group| self.degradation_with_policy(shell, policy, group))
            .collect()
    }
}

impl UiCapabilitySnapshot {
    /// Additive convenience to pair this snapshot with canonical mobile P2/P3
    /// parity capabilities.
    pub fn p2p3_view(&self, parity: UiParityCapabilities) -> UiP2P3CapabilityView {
        UiP2P3CapabilityView::from_snapshot(self, parity)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EXPECTED_PARITY_FEATURE_STRINGS: [&str; 35] = [
        "subtitle_discovery",
        "subtitle_basic_styling",
        "advanced_subtitle_tools",
        "library_scan",
        "library_resume",
        "history",
        "playlists",
        "favorites",
        "search",
        "themes",
        "locale",
        "shortcuts",
        "background_audio",
        "mini_player",
        "media_session",
        "audio_equalizer",
        "audio_crossfade",
        "audio_gapless",
        "audio_replay_gain",
        "audio_channel_mix",
        "video_transform",
        "video_crop",
        "video_rotate",
        "video_deinterlace",
        "hdr",
        "tone_mapping",
        "color_management",
        "seek_thumbnails",
        "danmaku",
        "playback_profiles",
        "smart_chapter_skip",
        "bookmarks",
        "sleep_timer",
        "watch_stats",
        "continue_watching",
    ];

    fn all_core_features() -> UiCapabilitySnapshot {
        UiCapabilitySnapshot {
            features: crate::ui_capabilities::UiFeature::ALL.to_vec(),
            ..UiCapabilitySnapshot::default()
        }
        .sanitized()
    }

    #[test]
    fn parity_feature_mirror_matches_all_35_compass_identifiers_in_order() {
        assert_eq!(UiParityFeature::ALL.len(), 35);
        assert_eq!(EXPECTED_PARITY_FEATURE_STRINGS.len(), 35);
        for (feature, expected) in UiParityFeature::ALL
            .into_iter()
            .zip(EXPECTED_PARITY_FEATURE_STRINGS)
        {
            assert_eq!(feature.as_str(), expected);
            assert_eq!(feature.to_string(), expected);
            assert_eq!(
                feature.as_str().parse::<UiParityFeature>().unwrap(),
                feature
            );
            assert_eq!(
                format!("  {}  ", expected.to_ascii_uppercase())
                    .parse::<UiParityFeature>()
                    .unwrap(),
                feature
            );
        }
        let mut sorted = EXPECTED_PARITY_FEATURE_STRINGS.to_vec();
        sorted.sort_unstable();
        sorted.dedup();
        assert_eq!(sorted.len(), 35);
        assert!("future_parity_feature".parse::<UiParityFeature>().is_err());
        assert!(
            "glsl_shaders_mpv_filters"
                .parse::<UiParityFeature>()
                .is_err()
        );
        assert!(
            "ytdlp_stream_resolution"
                .parse::<UiParityFeature>()
                .is_err()
        );
        assert!(
            "ffmpeg_cli_dependent_features"
                .parse::<UiParityFeature>()
                .is_err()
        );
    }

    #[test]
    fn parity_capabilities_default_off_deduplicate_preserve_unknowns_and_query() {
        let default = UiParityCapabilities::default();
        assert!(default.features.is_empty());
        assert!(default.unknown_features.is_empty());
        assert!(!default.has_unknown_features());
        for feature in UiParityFeature::ALL {
            assert!(!default.supports(feature));
            assert!(!default.supports_feature_str(feature.as_str()));
            assert!(!default.declares_feature(feature.as_str()));
        }
        assert_eq!(
            default.legacy_p2_platform(),
            UiP2PlatformCapabilities::default()
        );

        let from_features = UiParityCapabilities::from_features([
            UiParityFeature::Danmaku,
            UiParityFeature::SubtitleDiscovery,
            UiParityFeature::Danmaku,
            UiParityFeature::AudioEqualizer,
        ]);
        assert_eq!(
            from_features.features,
            vec![
                UiParityFeature::SubtitleDiscovery,
                UiParityFeature::AudioEqualizer,
                UiParityFeature::Danmaku,
            ]
        );
        assert!(from_features.supports(UiParityFeature::Danmaku));
        assert!(from_features.supports_feature_str("DANMAKU"));
        assert!(!from_features.supports(UiParityFeature::Themes));
        assert!(
            from_features
                .supports_all(&[UiParityFeature::SubtitleDiscovery, UiParityFeature::Danmaku])
        );

        let parsed = UiParityCapabilities::from_feature_strings([
            "subtitle_discovery",
            "future_parity_feature",
            "  history  ",
            " ",
            "future_parity_feature",
            "HDR",
        ]);
        assert_eq!(
            parsed.features,
            vec![
                UiParityFeature::SubtitleDiscovery,
                UiParityFeature::History,
                UiParityFeature::Hdr,
            ]
        );
        assert_eq!(
            parsed.unknown_features,
            vec!["future_parity_feature".to_string()]
        );
        assert!(parsed.has_unknown_features());
        assert!(parsed.declares_feature("future_parity_feature"));
        assert!(parsed.declares_feature("FUTURE_PARITY_FEATURE"));
        assert!(!parsed.supports_feature_str("future_parity_feature"));
        assert!(parsed.supports(UiParityFeature::SubtitleDiscovery));
    }

    #[test]
    fn legacy_six_p2_aliases_derive_with_exact_and_mapping_and_roundtrip() {
        let all = UiParityCapabilities::from_features(UiParityFeature::ALL);
        let legacy_all = all.legacy_p2_platform();
        assert_eq!(legacy_all, UiP2PlatformCapabilities::all_supported());
        assert_eq!(UiP2PlatformCapabilities::from_parity(&all), legacy_all);

        // All conjunction members are required; missing any one leaves the
        // legacy alias false (and does not cross-talk to other aliases).
        type LegacyCheck = fn(UiP2PlatformCapabilities) -> bool;
        let groups: [(&[UiParityFeature], LegacyCheck); 6] = [
            (
                &[UiParityFeature::LibraryScan, UiParityFeature::LibraryResume],
                |p| p.media_library,
            ),
            (
                &[
                    UiParityFeature::History,
                    UiParityFeature::Playlists,
                    UiParityFeature::Favorites,
                    UiParityFeature::Search,
                ],
                |p| p.history_playlists_favorites_search,
            ),
            (&[UiParityFeature::Themes, UiParityFeature::Locale], |p| {
                p.themes_locale
            }),
            (
                &[
                    UiParityFeature::BackgroundAudio,
                    UiParityFeature::MiniPlayer,
                ],
                |p| p.background_audio_mini_player,
            ),
            (&[UiParityFeature::MediaSession], |p| p.media_session),
            (&[UiParityFeature::Shortcuts], |p| {
                p.keyboard_pointer_shortcuts
            }),
        ];
        for (members, check) in groups {
            let full = UiParityCapabilities::from_features(members.iter().copied());
            assert!(check(full.legacy_p2_platform()));
            for (index, _) in members.iter().enumerate() {
                let missing = members
                    .iter()
                    .enumerate()
                    .filter(|(inner, _)| *inner != index)
                    .map(|(_, feature)| *feature)
                    .collect::<Vec<_>>();
                let partial = UiParityCapabilities::from_features(missing);
                assert!(!check(partial.legacy_p2_platform()));
            }
        }

        // Old payload legacy booleans map back to the same derived booleans.
        for bits in 0u8..64 {
            let legacy = UiP2PlatformCapabilities {
                media_library: bits & 1 != 0,
                history_playlists_favorites_search: bits & 2 != 0,
                themes_locale: bits & 4 != 0,
                background_audio_mini_player: bits & 8 != 0,
                media_session: bits & 16 != 0,
                keyboard_pointer_shortcuts: bits & 32 != 0,
            };
            let parity = UiParityCapabilities::from_legacy_p2_platform(legacy);
            assert_eq!(parity.legacy_p2_platform(), legacy);
        }
    }

    #[test]
    fn parity_groups_map_every_p2_and_p3_group_to_canonical_features() {
        assert_eq!(UiMobileFeatureGroup::ALL.len(), 18);
        assert_eq!(UiMobileFeatureGroup::P2_GROUPS.len(), 7);
        assert_eq!(UiMobileFeatureGroup::P3_GROUPS.len(), 11);
        assert_eq!(
            UiMobileFeatureGroup::P2_GROUPS
                .into_iter()
                .chain(UiMobileFeatureGroup::P3_GROUPS)
                .collect::<Vec<_>>(),
            UiMobileFeatureGroup::ALL.to_vec()
        );

        let mut ids = UiMobileFeatureGroup::ALL
            .iter()
            .map(|group| group.as_str())
            .collect::<Vec<_>>();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 18);

        for group in UiMobileFeatureGroup::ALL {
            assert_eq!(
                group.as_str().parse::<UiMobileFeatureGroup>().unwrap(),
                group
            );
            assert_eq!(group.to_string(), group.as_str());
            assert_eq!(
                group.tier() == UiParityTier::P2,
                UiMobileFeatureGroup::P2_GROUPS.contains(&group)
            );
            assert_eq!(group.p2_group().is_some(), group.tier() == UiParityTier::P2);
            assert_eq!(group.is_exempt(), group.exemption().is_some());
            if let Some(p2) = group.p2_group() {
                assert_eq!(p2.as_str(), group.as_str());
            }
            let required = group.required_parity_features();
            if group.is_exempt() {
                assert!(required.is_empty());
            } else {
                assert!(!required.is_empty(), "{group} must map to parity features");
                for feature in required {
                    assert!(UiParityFeature::ALL.contains(feature));
                    assert!(
                        !feature.as_str().contains("glsl")
                            && !feature.as_str().contains("ytdlp")
                            && !feature.as_str().contains("ffmpeg"),
                        "exempt features must not be part of the 35 parity flags"
                    );
                }
            }
        }
        assert_eq!(UiParityTier::P2.as_str(), "p2");
        assert_eq!("P3".parse::<UiParityTier>().unwrap(), UiParityTier::P3);
        assert!("p4".parse::<UiParityTier>().is_err());
        assert!("mystery".parse::<UiMobileFeatureGroup>().is_err());

        // Every one of the 35 canonical parity flags belongs to at least one
        // parity group (no unused/independent flag set).
        let mut mapped = Vec::new();
        for group in UiMobileFeatureGroup::ALL {
            mapped.extend_from_slice(group.required_parity_features());
        }
        for feature in UiParityFeature::ALL {
            assert!(
                mapped.contains(&feature),
                "{feature} must map to a P2/P3 parity group"
            );
        }
    }

    #[test]
    fn exemptions_are_exactly_the_owner_approved_three_and_never_supported() {
        assert_eq!(UiExemptFeature::ALL.len(), 3);
        let exempt_groups = UiMobileFeatureGroup::ALL
            .into_iter()
            .filter(|group| group.is_exempt())
            .collect::<Vec<_>>();
        assert_eq!(
            exempt_groups,
            UiExemptFeature::ALL
                .into_iter()
                .map(UiExemptFeature::group)
                .collect::<Vec<_>>()
        );

        let full = UiP2P3CapabilityView::new(
            all_core_features(),
            UiParityCapabilities::from_features(UiParityFeature::ALL),
        );
        // Every non-exempt group is supported by all 35 parity flags.
        assert_eq!(
            full.supported_groups().len(),
            UiMobileFeatureGroup::ALL.len() - UiExemptFeature::ALL.len()
        );
        for feature in UiExemptFeature::ALL {
            assert!(!feature.is_supported());
            assert_eq!(feature.group().exemption(), Some(feature));
            assert_eq!(
                feature.as_str().parse::<UiExemptFeature>().unwrap(),
                feature
            );
            assert_eq!(feature.to_string(), feature.as_str());
            assert!(!feature.reason().is_empty());
            assert!(!feature.reason_key().is_empty());
            assert!(!full.exemption_supported(feature));
            assert!(!full.supports_group(feature.group()));
            assert_eq!(feature.group().tier(), UiParityTier::P3);
            assert!(feature.group().required_parity_features().is_empty());
        }
        assert!(!full.glsl_shaders_supported());
        assert!(!full.ytdlp_stream_resolution_supported());
        assert!(!full.ffmpeg_cli_dependent_features_supported());

        for shell in UiMobileShell::ALL {
            for feature in UiExemptFeature::ALL {
                let decision = full.degradation(shell, feature.group());
                assert!(!decision.is_supported());
                assert_eq!(decision.exemption(), Some(feature));
                assert_eq!(decision.reason(), Some(feature.reason()));
                assert_eq!(decision.reason_key(), Some(feature.reason_key()));
                assert_eq!(decision.action(), Some(shell.default_degrade_action()));
            }
        }
    }

    #[test]
    fn combined_view_defaults_all_off_and_preserves_existing_p2_behavior() {
        let default = UiP2P3CapabilityView::default();
        assert_eq!(default.core, UiCapabilitySnapshot::default());
        assert_eq!(default.parity, UiParityCapabilities::default());
        assert_eq!(
            default.legacy_p2_platform(),
            UiP2PlatformCapabilities::default()
        );
        assert!(default.supported_groups().is_empty());
        assert_eq!(
            default.unsupported_groups(),
            UiMobileFeatureGroup::ALL.to_vec()
        );
        assert_eq!(
            default.p2_view(),
            UiCapabilitySnapshot::default().p2_view(UiP2PlatformCapabilities::default())
        );
        assert_eq!(
            default.subtitle_capabilities(),
            UiP2SubtitleCapabilities::default()
        );
        assert!(!default.supports_audio_subtitle_track_switching());

        // Canonical P2 groups mapped from partially-set parity flags degrade
        // until all required features are present.
        let p2_partial = UiParityCapabilities::from_feature_strings([
            "library_scan",
            "themes",
            "locale",
            "media_session",
            "shortcuts",
        ]);
        let partial_view =
            UiP2P3CapabilityView::from_snapshot(&UiCapabilitySnapshot::default(), p2_partial);
        assert!(!partial_view.supports_group(UiMobileFeatureGroup::MediaLibrary));
        assert!(partial_view.supports_group(UiMobileFeatureGroup::ThemesLocale));
        assert!(partial_view.supports_group(UiMobileFeatureGroup::MediaSession));
        assert!(partial_view.supports_group(UiMobileFeatureGroup::KeyboardPointerShortcuts));
        assert!(partial_view.legacy_p2_platform().themes_locale);
        assert!(!partial_view.legacy_p2_platform().media_library);
        assert_eq!(
            partial_view.supported_groups(),
            vec![
                UiMobileFeatureGroup::ThemesLocale,
                UiMobileFeatureGroup::MediaSession,
                UiMobileFeatureGroup::KeyboardPointerShortcuts,
            ]
        );

        // Existing P2 view behavior is unchanged: its subtitle group still
        // derives from T2 core bits, and its platform flags are the derived
        // aliases; platform aliases alone never enable T2 subtitle bits.
        let platform_only = UiP2P3CapabilityView::from_snapshot(
            &UiCapabilitySnapshot::default(),
            UiParityCapabilities::from_features(UiParityFeature::ALL),
        );
        assert!(
            !platform_only
                .p2_view()
                .supports_group(UiP2Group::SubtitleDiscoveryAndStyling)
        );
        assert!(
            platform_only
                .p2_view()
                .supports_group(UiP2Group::MediaLibrary)
        );
        assert!(
            platform_only
                .p2_view()
                .supports_group(UiP2Group::MediaSession)
        );
        let core_subtitles =
            UiCapabilitySnapshot::from_feature_strings(["external_subtitles", "subtitle_style"]);
        let core_only =
            UiP2P3CapabilityView::from_snapshot(&core_subtitles, UiParityCapabilities::default());
        assert!(
            core_only
                .p2_view()
                .supports_group(UiP2Group::SubtitleDiscoveryAndStyling)
        );
        assert!(!core_only.supports_group(UiMobileFeatureGroup::SubtitleDiscoveryAndStyling));
        assert!(!core_only.p2_view().supports_group(UiP2Group::MediaLibrary));

        // Canonical subtitle group follows the 35 parity flags.
        let parity_subtitles = UiP2P3CapabilityView::from_snapshot(
            &UiCapabilitySnapshot::default(),
            UiParityCapabilities::from_feature_strings([
                "subtitle_discovery",
                "subtitle_basic_styling",
            ]),
        );
        assert!(parity_subtitles.supports_group(UiMobileFeatureGroup::SubtitleDiscoveryAndStyling));
        assert_eq!(
            parity_subtitles.supported_groups(),
            vec![UiMobileFeatureGroup::SubtitleDiscoveryAndStyling]
        );

        // Unknown/future parity and T2 feature strings survive unchanged.
        let future =
            UiCapabilitySnapshot::from_feature_strings(["external_subtitles", "future_t2_feature"]);
        let view = future.p2p3_view(UiParityCapabilities::from_feature_strings([
            "danmaku",
            "future_parity_feature",
        ]));
        assert_eq!(
            view.core.unknown_features,
            vec!["future_t2_feature".to_string()]
        );
        assert_eq!(
            view.parity.unknown_features,
            vec!["future_parity_feature".to_string()]
        );
        assert!(view.core.declares_feature("future_t2_feature"));
        assert!(view.parity.declares_feature("future_parity_feature"));
        assert!(view.supports_group(UiMobileFeatureGroup::Danmaku));
    }

    #[test]
    fn degradation_outcomes_are_explicit_per_shell_and_policy() {
        assert_eq!(UiMobileShell::ALL.len(), 3);
        assert_eq!(UiDegradeAction::ALL.len(), 3);
        for shell in UiMobileShell::ALL {
            assert_eq!(shell.as_str().parse::<UiMobileShell>().unwrap(), shell);
            assert_eq!(shell.to_string(), shell.as_str());
            assert_eq!(
                shell
                    .default_degrade_action()
                    .as_str()
                    .parse::<UiDegradeAction>()
                    .unwrap(),
                shell.default_degrade_action()
            );
        }
        assert_eq!(
            UiMobileShell::AndroidKotlin.default_degrade_action(),
            UiDegradeAction::Disable
        );
        assert_eq!(
            UiMobileShell::IosSwift.default_degrade_action(),
            UiDegradeAction::Hide
        );
        assert_eq!(
            UiMobileShell::OhosArkTs.default_degrade_action(),
            UiDegradeAction::Explain
        );
        for action in UiDegradeAction::ALL {
            assert_eq!(action.as_str().parse::<UiDegradeAction>().unwrap(), action);
            assert_eq!(action.to_string(), action.as_str());
        }
        assert!("ignore".parse::<UiDegradeAction>().is_err());
        assert!("windows".parse::<UiMobileShell>().is_err());

        let default = UiP2P3CapabilityView::default();
        for shell in UiMobileShell::ALL {
            let decisions = default.degradations(shell);
            assert_eq!(decisions.len(), UiMobileFeatureGroup::ALL.len());
            for decision in &decisions {
                assert_eq!(decision.shell, shell);
                assert!(!decision.is_supported());
                assert_eq!(decision.action(), Some(shell.default_degrade_action()));
                if let Some(feature) = decision.exemption() {
                    assert_eq!(decision.reason(), Some(feature.reason()));
                    assert_eq!(decision.reason_key(), Some(feature.reason_key()));
                } else {
                    assert_eq!(decision.reason(), Some(UNSUPPORTED_CAPABILITY_REASON));
                    assert_eq!(
                        decision.reason_key(),
                        Some(UNSUPPORTED_CAPABILITY_REASON_KEY)
                    );
                }
            }
            assert_eq!(
                decisions
                    .iter()
                    .map(|decision| decision.group)
                    .collect::<Vec<_>>(),
                UiMobileFeatureGroup::ALL.to_vec()
            );
        }

        let full = UiP2P3CapabilityView::new(
            all_core_features(),
            UiParityCapabilities::from_features(UiParityFeature::ALL),
        );
        for group in UiMobileFeatureGroup::ALL {
            for shell in UiMobileShell::ALL {
                let decision = full.degradation(shell, group);
                assert_eq!(decision.shell, shell);
                assert_eq!(decision.group, group);
                if group.is_exempt() {
                    assert!(!decision.is_supported());
                } else {
                    assert!(decision.is_supported());
                    assert_eq!(decision.outcome, UiDegradeOutcome::Supported);
                    assert_eq!(decision.action(), None);
                    assert_eq!(decision.reason(), None);
                    assert_eq!(decision.reason_key(), None);
                    assert_eq!(decision.exemption(), None);
                }
            }
        }

        // Custom policy can choose distinct actions per class and shell.
        let policy = UiDegradePolicy::new(UiDegradeAction::Explain, UiDegradeAction::Hide);
        let exempt_decision = full.degradation_with_policy(
            UiMobileShell::AndroidKotlin,
            policy,
            UiMobileFeatureGroup::GlslShadersMpvFilters,
        );
        assert_eq!(exempt_decision.action(), Some(UiDegradeAction::Hide));
        let unsupported_decision = default.degradation_with_policy(
            UiMobileShell::IosSwift,
            policy,
            UiMobileFeatureGroup::MediaLibrary,
        );
        assert_eq!(
            unsupported_decision.action(),
            Some(UiDegradeAction::Explain)
        );
        let uniform = UiDegradePolicy::uniform(UiDegradeAction::Disable);
        assert_eq!(uniform.unsupported_group, UiDegradeAction::Disable);
        assert_eq!(uniform.exempt_feature, UiDegradeAction::Disable);
        assert_eq!(
            UiDegradePolicy::for_shell(UiMobileShell::OhosArkTs).unsupported_group,
            UiDegradeAction::Explain
        );
        assert_eq!(
            default
                .degradations_with_policy(UiMobileShell::OhosArkTs, uniform)
                .len(),
            UiMobileFeatureGroup::ALL.len()
        );
    }
}
