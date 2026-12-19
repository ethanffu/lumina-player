//! Shared P2/P3 playback-engine capability and degrade contract.
//!
//! This module is the shared-core half of the cross-platform parity contract
//! for the P2/P3 feature groups. It does not inspect the build target or any
//! platform name: a backend reports a [`CapabilityReport`] containing one
//! explicit declaration for every feature in [`FEATURE_CONTRACTS`], and
//! consumers use that report (plus [`PlaybackCapabilities`] for the existing
//! shared flags) to disable, hide or explain controls.
//!
//! # Reporting rules
//!
//! The rules apply to every backend target, including the Android Media3,
//! iOS AVPlayer and HarmonyOS AVPlayer backends, without keying behavior on a
//! platform identifier:
//!
//! 1. Every P2/P3 contract feature in [`FEATURE_CONTRACTS`] must be declared
//!    explicitly, exactly once (canonical order recommended). Omitting a
//!    feature is a [`CapabilityContractError::MissingFeature`]; it is never an
//!    implicit unsupported signal.
//! 2. Non-exempt features are reportable as [`CapabilityStatus::Supported`]
//!    and must become supported to reach parity with the Linux reference.
//!    During staged rollout they may be declared as
//!    [`UnavailabilityReason::StagedRollout`]; that is a temporary progress
//!    marker, never a permanent platform-shaped exemption.
//! 3. [`UnavailabilityReason::OwnerApprovedExemption`] is valid only for the
//!    features tagged with the matching [`OwnerExemption`] in
//!    [`FEATURE_CONTRACTS`] (the owner-approved mobile exemption list in
//!    `docs/PARITY.md`: the GLSL/mpv-only filter stack, yt-dlp stream
//!    resolution, and ffmpeg CLI-dependent export/contact sheets/subtitle
//!    burn-in/embedded transcript extraction). Exempt features remain
//!    capability-gated and must report their unsupported state explicitly on
//!    targets where the external tool or filter graph is unavailable.
//! 4. Capability negotiation exists for staged rollout and real platform
//!    differences; it is never an excuse to omit a non-exempt feature
//!    permanently. Because the contract carries no platform-name exclusions,
//!    a backend cannot declare a non-exempt feature unusable by platform
//!    identity.
//! 5. When a feature is unavailable, [`FeatureContract::degrade`] defines the
//!    engine behavior. Consumers must disable or hide the affected control or
//!    explain it through capability negotiation and must never crash or fail
//!    silently.
//!    - [`DegradePolicy::CapabilityGatedDisable`]: surface the unavailable
//!      declaration to the UI/controller so it disables or hides the control;
//!      the engine rejects direct unsupported operations without mutating
//!      state.
//!    - [`DegradePolicy::NoOpWarnOnce`]: safe cosmetic/configuration commands
//!      are accepted as no-ops, leave session state unchanged, and emit
//!      exactly one `PlaybackEvent::Warning` per command kind (keyed by
//!      [`command_warn_key`]).
//!    - [`DegradePolicy::HardReject`]: structural or output-producing
//!      operations return an immediate error (for example
//!      `CoreError::UnsupportedFeature` or a backend error) without mutating
//!      state.
//!
//! [`degrade_for_command`] applies the same contract to the existing
//! [`PlaybackCapabilities::supports_command`] gate: supported commands
//! forward, unsupported cosmetic commands degrade to a warning-once no-op,
//! and unsupported structural or out-of-range commands are rejected.
//!
//! # Forward compatibility with `lumina_core`
//!
//! Features already representable by `lumina_core::BackendFeature` use
//! [`ContractFeature::Core`] directly (subtitle, audio-engine, video-transform
//! and HDR/color command families). Host-facing P2/P3 identifiers that
//! `lumina_core` now exposes use [`ContractFeature::Parity`] with the
//! canonical `lumina_core::ParityFeature` flags, and
//! [`CapabilityReport::parity_capabilities`] composes them with
//! `lumina_core::ParityCapabilities::from_playback_capabilities` rather than
//! carrying a duplicate identifier namespace. Confirmed `lumina-core` naming
//! decisions are consumed unchanged: rotation maps through
//! `BackendFeature::VideoTransform` to `ParityFeature::VideoRotate`, color
//! mapping through `BackendFeature::VideoAdjustments` to
//! `ParityFeature::ColorManagement`, and `ParityFeature::Hdr` stays
//! host-declared and is never derived from `ToneMapping`.
//!
//! The only additive identifiers local to this module are
//! [`ContractFeature::Extension`] values from [`EngineCapability`] for
//! owner-approved CLI exemptions (yt-dlp and ffmpeg) that have no
//! `BackendFeature` or `ParityFeature` flag yet; each uses a stable snake_case
//! identifier that is forward-compatible with a future shared flag.

use std::fmt;

use lumina_core::{
    BackendFeature, HwDecCapabilities, ParityCapabilities, ParityFeature, PlaybackCapabilities,
    PlaybackCommand,
};

use super::RendererKind;
use super::hooks::pcm_analysis_backend_available;

/// Canonical P2/P3 parity tier for a contract feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ParityTier {
    /// P2 core experience.
    P2,
    /// P3 advanced feature parity.
    P3,
}

impl ParityTier {
    /// Stable snake_case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::P2 => "p2",
            Self::P3 => "p3",
        }
    }
}

impl fmt::Display for ParityTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Owner-approved mobile exemption categories from `docs/PARITY.md`.
///
/// These are the only exemptions a backend may cite when declaring a contract
/// feature permanently unavailable. The contract never hardcodes platform
/// names: any backend maps its actual capabilities to these categories.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OwnerExemption {
    /// GLSL shader stack / mpv-only filters (debanding, motion interpolation,
    /// libmpv filter graphs such as `@lumina_*` filters and shader stacks).
    MpvGlslFilterGraph,
    /// yt-dlp CLI stream/playlist resolution (direct HTTP/HTTPS/HLS remains
    /// required without yt-dlp).
    YtdlpCli,
    /// ffmpeg CLI-dependent export, contact sheets, subtitle burn-in and
    /// embedded transcript extraction.
    FfmpegCli,
}

impl OwnerExemption {
    /// Stable snake_case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MpvGlslFilterGraph => "mpv_glsl_filter_graph",
            Self::YtdlpCli => "ytdlp_cli",
            Self::FfmpegCli => "ffmpeg_cli",
        }
    }
}

impl fmt::Display for OwnerExemption {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Feature-group identifier inside the P2/P3 parity contract.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityGroup {
    /// P2 subtitle discovery and basic styling hooks.
    P2SubtitleDiscoveryStyling,
    /// P2 library/resume hooks.
    P2LibraryResume,
    /// P2 background audio / mini-player pause and duck hooks.
    P2BackgroundMiniPlayer,
    /// P2 media session metadata hooks.
    P2MediaSessionMetadata,
    /// P3 advanced subtitle tools.
    P3AdvancedSubtitles,
    /// P3 audio engine (EQ, crossfade, gapless, ReplayGain, channel mix).
    P3AudioEngine,
    /// P3 video transforms, crop, rotate and deinterlace.
    P3VideoTransforms,
    /// P3 HDR, tone mapping and color controls.
    P3HdrColor,
    /// P3 seek thumbnails.
    P3SeekThumbnails,
    /// P3 danmaku-capable overlay/OSD hooks.
    P3DanmakuOverlay,
    /// P3 playback profiles, smart chapter skip and bookmarks.
    P3ProfilesChaptersBookmarks,
    /// P3 sleep timer, watch stats and continue watching.
    P3TimersStatsContinueWatching,
    /// Owner-approved exemption: GLSL shader stack / mpv-only filters.
    ExemptGlslFilters,
    /// Owner-approved exemption: yt-dlp stream resolution.
    ExemptYtdlp,
    /// Owner-approved exemption: ffmpeg CLI-dependent operations.
    ExemptFfmpegCli,
}

impl CapabilityGroup {
    /// All contract groups in canonical order.
    pub const ALL: [Self; 15] = [
        Self::P2SubtitleDiscoveryStyling,
        Self::P2LibraryResume,
        Self::P2BackgroundMiniPlayer,
        Self::P2MediaSessionMetadata,
        Self::P3AdvancedSubtitles,
        Self::P3AudioEngine,
        Self::P3VideoTransforms,
        Self::P3HdrColor,
        Self::P3SeekThumbnails,
        Self::P3DanmakuOverlay,
        Self::P3ProfilesChaptersBookmarks,
        Self::P3TimersStatsContinueWatching,
        Self::ExemptGlslFilters,
        Self::ExemptYtdlp,
        Self::ExemptFfmpegCli,
    ];

    /// Stable snake_case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::P2SubtitleDiscoveryStyling => "p2_subtitle_discovery_styling",
            Self::P2LibraryResume => "p2_library_resume",
            Self::P2BackgroundMiniPlayer => "p2_background_mini_player",
            Self::P2MediaSessionMetadata => "p2_media_session_metadata",
            Self::P3AdvancedSubtitles => "p3_advanced_subtitles",
            Self::P3AudioEngine => "p3_audio_engine",
            Self::P3VideoTransforms => "p3_video_transforms",
            Self::P3HdrColor => "p3_hdr_color",
            Self::P3SeekThumbnails => "p3_seek_thumbnails",
            Self::P3DanmakuOverlay => "p3_danmaku_overlay",
            Self::P3ProfilesChaptersBookmarks => "p3_profiles_chapters_bookmarks",
            Self::P3TimersStatsContinueWatching => "p3_timers_stats_continue_watching",
            Self::ExemptGlslFilters => "exempt_glsl_filters",
            Self::ExemptYtdlp => "exempt_ytdlp",
            Self::ExemptFfmpegCli => "exempt_ffmpeg_cli",
        }
    }
}

impl fmt::Display for CapabilityGroup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Additive engine capability identifiers with no shared
/// `lumina_core::BackendFeature` or `lumina_core::ParityFeature` flag.
///
/// These cover only the owner-approved CLI exemptions (yt-dlp stream
/// resolution and ffmpeg CLI-dependent operations), which have no shared
/// parity flags on `main`. Each identifier is stable snake_case and
/// forward-compatible with a future shared flag of the same spelling.
/// Backends declare the ones they support in a [`CapabilityReport`] list and
/// report unsupported exemptions explicitly with
/// [`UnavailabilityReason::OwnerApprovedExemption`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EngineCapability {
    /// Resolve yt-dlp-only stream/playlist URLs through the external yt-dlp
    /// CLI (owner-approved mobile exemption).
    YtdlStreamResolution,
    /// Clip/GIF/WebP export through the external ffmpeg CLI (owner-approved
    /// mobile exemption).
    ClipExport,
    /// Contact-sheet generation through the external ffmpeg CLI
    /// (owner-approved mobile exemption).
    ContactSheets,
    /// Subtitle burn-in through the external ffmpeg CLI (owner-approved
    /// mobile exemption).
    SubtitleBurnIn,
    /// Embedded transcript extraction through the external ffmpeg CLI
    /// (owner-approved mobile exemption).
    EmbeddedTranscriptExtraction,
}

impl EngineCapability {
    /// All additive CLI-exemption capabilities in canonical order.
    pub const ALL: [Self; 5] = [
        Self::YtdlStreamResolution,
        Self::ClipExport,
        Self::ContactSheets,
        Self::SubtitleBurnIn,
        Self::EmbeddedTranscriptExtraction,
    ];

    /// Stable snake_case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::YtdlStreamResolution => "ytdl_stream_resolution",
            Self::ClipExport => "clip_export",
            Self::ContactSheets => "contact_sheets",
            Self::SubtitleBurnIn => "subtitle_burn_in",
            Self::EmbeddedTranscriptExtraction => "embedded_transcript_extraction",
        }
    }

    /// Identifier a future shared capability flag should use when added; equal
    /// to [`Self::as_str`] so the mapping is lossless.
    pub const fn proposed_backend_feature_id(self) -> &'static str {
        self.as_str()
    }
}

impl fmt::Display for EngineCapability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A capability represented by `lumina_core::BackendFeature`,
/// `lumina_core::ParityFeature`, or a local additive CLI-exemption
/// extension.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContractFeature {
    /// Existing shared `lumina_core::BackendFeature` playback command flag.
    Core(BackendFeature),
    /// Canonical shared `lumina_core::ParityFeature` host-facing flag.
    Parity(ParityFeature),
    /// Additive CLI-exemption capability awaiting a shared flag.
    Extension(EngineCapability),
}

impl ContractFeature {
    /// Stable snake_case identifier.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Core(feature) => feature.as_str(),
            Self::Parity(feature) => feature.as_str(),
            Self::Extension(feature) => feature.as_str(),
        }
    }

    /// Underlying shared playback command flag, when one exists.
    pub const fn core_feature(self) -> Option<BackendFeature> {
        match self {
            Self::Core(feature) => Some(feature),
            Self::Parity(_) | Self::Extension(_) => None,
        }
    }

    /// Underlying shared host-facing parity flag, when one exists.
    pub const fn parity_feature(self) -> Option<ParityFeature> {
        match self {
            Self::Parity(feature) => Some(feature),
            Self::Core(_) | Self::Extension(_) => None,
        }
    }

    /// Underlying additive CLI-exemption capability, when this is an
    /// extension.
    pub const fn extension_capability(self) -> Option<EngineCapability> {
        match self {
            Self::Core(_) | Self::Parity(_) => None,
            Self::Extension(capability) => Some(capability),
        }
    }
}

impl fmt::Display for ContractFeature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Engine behavior when a contract feature is unavailable on a backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DegradePolicy {
    /// Surface the unavailable declaration to UI/controller so the control is
    /// disabled or hidden (or explained through capability negotiation); the
    /// engine rejects unsupported direct operations without mutating state.
    CapabilityGatedDisable,
    /// Accept a safe cosmetic/configuration command as a no-op that leaves
    /// session state unchanged and emits one `PlaybackEvent::Warning` per
    /// command kind (stable key from [`command_warn_key`]).
    NoOpWarnOnce,
    /// Reject structural or output-producing operations with an immediate
    /// error and no state mutation.
    HardReject,
}

impl DegradePolicy {
    /// Stable snake_case identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::CapabilityGatedDisable => "capability_gated_disable",
            Self::NoOpWarnOnce => "no_op_warn_once",
            Self::HardReject => "hard_reject",
        }
    }
}

impl fmt::Display for DegradePolicy {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Complete contract metadata for one P2/P3 feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FeatureContract {
    /// Feature identifier (shared playback flag, shared parity flag or
    /// CLI-exemption extension).
    pub feature: ContractFeature,
    /// P2/P3 parity tier.
    pub tier: ParityTier,
    /// Feature group used by parity tracking and reporting tests.
    pub group: CapabilityGroup,
    /// Owner-approved exemption category, if any. `None` means the feature is
    /// non-exempt and must not be permanently marked unsupported.
    pub exemption: Option<OwnerExemption>,
    /// Engine behavior when the feature is unsupported or unavailable.
    pub degrade: DegradePolicy,
}

const fn core_entry(
    feature: BackendFeature,
    tier: ParityTier,
    group: CapabilityGroup,
    degrade: DegradePolicy,
) -> FeatureContract {
    FeatureContract {
        feature: ContractFeature::Core(feature),
        tier,
        group,
        exemption: None,
        degrade,
    }
}

const fn exempt_core_entry(
    feature: BackendFeature,
    group: CapabilityGroup,
    exemption: OwnerExemption,
    degrade: DegradePolicy,
) -> FeatureContract {
    FeatureContract {
        feature: ContractFeature::Core(feature),
        tier: ParityTier::P3,
        group,
        exemption: Some(exemption),
        degrade,
    }
}

const fn parity_entry(
    feature: ParityFeature,
    tier: ParityTier,
    group: CapabilityGroup,
    degrade: DegradePolicy,
) -> FeatureContract {
    FeatureContract {
        feature: ContractFeature::Parity(feature),
        tier,
        group,
        exemption: None,
        degrade,
    }
}

const fn exempt_extension_entry(
    feature: EngineCapability,
    group: CapabilityGroup,
    exemption: OwnerExemption,
    degrade: DegradePolicy,
) -> FeatureContract {
    FeatureContract {
        feature: ContractFeature::Extension(feature),
        tier: ParityTier::P3,
        group,
        exemption: Some(exemption),
        degrade,
    }
}

/// Canonical P2/P3 feature contract: one entry per feature, ordered by tier
/// and group.
///
/// The list is the single source of truth for what backends must declare and
/// for which features may cite the owner-approved mobile exemptions.
pub const FEATURE_CONTRACTS: &[FeatureContract] = &[
    // P2 - subtitle discovery and basic styling hooks.
    core_entry(
        BackendFeature::SubtitleTrackSelection,
        ParityTier::P2,
        CapabilityGroup::P2SubtitleDiscoveryStyling,
        DegradePolicy::HardReject,
    ),
    core_entry(
        BackendFeature::ExternalSubtitles,
        ParityTier::P2,
        CapabilityGroup::P2SubtitleDiscoveryStyling,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::SubtitleStyle,
        ParityTier::P2,
        CapabilityGroup::P2SubtitleDiscoveryStyling,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::SubtitleVisibility,
        ParityTier::P2,
        CapabilityGroup::P2SubtitleDiscoveryStyling,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::PreferredLanguages,
        ParityTier::P2,
        CapabilityGroup::P2SubtitleDiscoveryStyling,
        DegradePolicy::NoOpWarnOnce,
    ),
    parity_entry(
        ParityFeature::SubtitleDiscovery,
        ParityTier::P2,
        CapabilityGroup::P2SubtitleDiscoveryStyling,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // P2 - library/resume hooks.
    parity_entry(
        ParityFeature::LibraryResume,
        ParityTier::P2,
        CapabilityGroup::P2LibraryResume,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // P2 - background audio / mini-player pause and duck hooks.
    parity_entry(
        ParityFeature::BackgroundAudio,
        ParityTier::P2,
        CapabilityGroup::P2BackgroundMiniPlayer,
        DegradePolicy::CapabilityGatedDisable,
    ),
    parity_entry(
        ParityFeature::MiniPlayer,
        ParityTier::P2,
        CapabilityGroup::P2BackgroundMiniPlayer,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // P2 - media session metadata hooks.
    parity_entry(
        ParityFeature::MediaSession,
        ParityTier::P2,
        CapabilityGroup::P2MediaSessionMetadata,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // P3 - advanced subtitle tools.
    core_entry(
        BackendFeature::SubtitleCueSeek,
        ParityTier::P3,
        CapabilityGroup::P3AdvancedSubtitles,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::SecondarySubtitle,
        ParityTier::P3,
        CapabilityGroup::P3AdvancedSubtitles,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::SubtitleCodepage,
        ParityTier::P3,
        CapabilityGroup::P3AdvancedSubtitles,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::SubtitleDelay,
        ParityTier::P3,
        CapabilityGroup::P3AdvancedSubtitles,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::ActiveSubtitleCue,
        ParityTier::P3,
        CapabilityGroup::P3AdvancedSubtitles,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // P3 - audio engine.
    core_entry(
        BackendFeature::AudioEqualizer,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::CrossfadeGain,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::GaplessAudio,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::ReplayGain,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::AudioChannelMix,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::AudioNormalization,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::AudioDelay,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::AudioDevices,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::Visualizer,
        ParityTier::P3,
        CapabilityGroup::P3AudioEngine,
        DegradePolicy::NoOpWarnOnce,
    ),
    // P3 - video transforms / crop / rotate / deinterlace.
    core_entry(
        BackendFeature::VideoTransform,
        ParityTier::P3,
        CapabilityGroup::P3VideoTransforms,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::VideoCrop,
        ParityTier::P3,
        CapabilityGroup::P3VideoTransforms,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::Deinterlace,
        ParityTier::P3,
        CapabilityGroup::P3VideoTransforms,
        DegradePolicy::NoOpWarnOnce,
    ),
    // P3 - HDR / tone mapping / color.
    core_entry(
        BackendFeature::ToneMapping,
        ParityTier::P3,
        CapabilityGroup::P3HdrColor,
        DegradePolicy::NoOpWarnOnce,
    ),
    core_entry(
        BackendFeature::VideoAdjustments,
        ParityTier::P3,
        CapabilityGroup::P3HdrColor,
        DegradePolicy::NoOpWarnOnce,
    ),
    // P3 - seek thumbnails.
    parity_entry(
        ParityFeature::SeekThumbnails,
        ParityTier::P3,
        CapabilityGroup::P3SeekThumbnails,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // P3 - danmaku overlay/OSD hooks.
    parity_entry(
        ParityFeature::Danmaku,
        ParityTier::P3,
        CapabilityGroup::P3DanmakuOverlay,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // P3 - playback profiles / smart chapter skip / bookmarks.
    core_entry(
        BackendFeature::Chapters,
        ParityTier::P3,
        CapabilityGroup::P3ProfilesChaptersBookmarks,
        DegradePolicy::HardReject,
    ),
    parity_entry(
        ParityFeature::PlaybackProfiles,
        ParityTier::P3,
        CapabilityGroup::P3ProfilesChaptersBookmarks,
        DegradePolicy::CapabilityGatedDisable,
    ),
    parity_entry(
        ParityFeature::SmartChapterSkip,
        ParityTier::P3,
        CapabilityGroup::P3ProfilesChaptersBookmarks,
        DegradePolicy::CapabilityGatedDisable,
    ),
    parity_entry(
        ParityFeature::Bookmarks,
        ParityTier::P3,
        CapabilityGroup::P3ProfilesChaptersBookmarks,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // P3 - sleep timer / watch stats / continue watching.
    parity_entry(
        ParityFeature::SleepTimer,
        ParityTier::P3,
        CapabilityGroup::P3TimersStatsContinueWatching,
        DegradePolicy::CapabilityGatedDisable,
    ),
    parity_entry(
        ParityFeature::WatchStats,
        ParityTier::P3,
        CapabilityGroup::P3TimersStatsContinueWatching,
        DegradePolicy::CapabilityGatedDisable,
    ),
    parity_entry(
        ParityFeature::ContinueWatching,
        ParityTier::P3,
        CapabilityGroup::P3TimersStatsContinueWatching,
        DegradePolicy::CapabilityGatedDisable,
    ),
    // Owner-approved exemption: GLSL shader stack / mpv-only filters.
    exempt_core_entry(
        BackendFeature::GlslShaders,
        CapabilityGroup::ExemptGlslFilters,
        OwnerExemption::MpvGlslFilterGraph,
        DegradePolicy::NoOpWarnOnce,
    ),
    exempt_core_entry(
        BackendFeature::Deband,
        CapabilityGroup::ExemptGlslFilters,
        OwnerExemption::MpvGlslFilterGraph,
        DegradePolicy::NoOpWarnOnce,
    ),
    exempt_core_entry(
        BackendFeature::Interpolation,
        CapabilityGroup::ExemptGlslFilters,
        OwnerExemption::MpvGlslFilterGraph,
        DegradePolicy::NoOpWarnOnce,
    ),
    // Owner-approved exemption: yt-dlp stream resolution.
    exempt_extension_entry(
        EngineCapability::YtdlStreamResolution,
        CapabilityGroup::ExemptYtdlp,
        OwnerExemption::YtdlpCli,
        DegradePolicy::HardReject,
    ),
    // Owner-approved exemption: ffmpeg CLI-dependent operations.
    exempt_extension_entry(
        EngineCapability::ClipExport,
        CapabilityGroup::ExemptFfmpegCli,
        OwnerExemption::FfmpegCli,
        DegradePolicy::HardReject,
    ),
    exempt_extension_entry(
        EngineCapability::ContactSheets,
        CapabilityGroup::ExemptFfmpegCli,
        OwnerExemption::FfmpegCli,
        DegradePolicy::HardReject,
    ),
    exempt_extension_entry(
        EngineCapability::SubtitleBurnIn,
        CapabilityGroup::ExemptFfmpegCli,
        OwnerExemption::FfmpegCli,
        DegradePolicy::HardReject,
    ),
    exempt_extension_entry(
        EngineCapability::EmbeddedTranscriptExtraction,
        CapabilityGroup::ExemptFfmpegCli,
        OwnerExemption::FfmpegCli,
        DegradePolicy::HardReject,
    ),
];

/// Look up the contract metadata for a feature.
pub fn contract_entry(feature: ContractFeature) -> Option<&'static FeatureContract> {
    FEATURE_CONTRACTS
        .iter()
        .find(|entry| entry.feature == feature)
}

/// Degrade policy for a contract feature; unknown/out-of-contract features
/// default to [`DegradePolicy::HardReject`].
pub fn degrade_policy_for_feature(feature: ContractFeature) -> DegradePolicy {
    contract_entry(feature)
        .map(|entry| entry.degrade)
        .unwrap_or(DegradePolicy::HardReject)
}

/// Owner-approved exemption for a contract feature, if it is exempt.
pub fn exemption_for_feature(feature: ContractFeature) -> Option<OwnerExemption> {
    contract_entry(feature).and_then(|entry| entry.exemption)
}

/// Status of one feature declaration in a [`CapabilityReport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityStatus {
    /// The backend implements the feature to the Linux parity baseline.
    Supported,
    /// The feature is not currently available on this backend; the reason
    /// distinguishes temporary staged rollout from an owner-approved
    /// exemption.
    Unavailable {
        /// Why the feature is unavailable.
        reason: UnavailabilityReason,
    },
}

/// Reason a contract feature is declared unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UnavailabilityReason {
    /// Temporary staged-rollout gap. Must become [`CapabilityStatus::Supported`]
    /// when the feature reaches parity; never a permanent platform excuse.
    StagedRollout,
    /// Only valid when the feature carries the same [`OwnerExemption`] in
    /// [`FEATURE_CONTRACTS`].
    OwnerApprovedExemption(OwnerExemption),
    /// The active renderer/engine configuration does not provide the feature.
    /// For example, the shared software renderer omits GPU shader,
    /// tone-mapping, deband and interpolation features, and a target without a
    /// functional PCM analysis worker cannot advertise the live visualizer.
    /// This is a runtime capability limitation, never a platform-shaped
    /// exemption, and becomes supported automatically when an active GPU
    /// renderer or PCM analysis backend provides the feature.
    RendererLimitation,
}

/// Explicit report entry for one contract feature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityDeclaration {
    /// Contract feature being declared.
    pub feature: ContractFeature,
    /// Support status on the reporting backend.
    pub status: CapabilityStatus,
}

impl CapabilityDeclaration {
    /// Declare a feature as fully supported.
    pub const fn supported(feature: ContractFeature) -> Self {
        Self {
            feature,
            status: CapabilityStatus::Supported,
        }
    }

    /// Declare a feature unavailable for `reason`.
    pub const fn unavailable(feature: ContractFeature, reason: UnavailabilityReason) -> Self {
        Self {
            feature,
            status: CapabilityStatus::Unavailable { reason },
        }
    }

    /// True when the feature is declared [`CapabilityStatus::Supported`].
    pub const fn is_supported(self) -> bool {
        matches!(self.status, CapabilityStatus::Supported)
    }
}

/// Validation failure for a [`CapabilityReport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapabilityContractError {
    /// A contract feature has no declaration.
    MissingFeature(ContractFeature),
    /// A contract feature is declared more than once.
    DuplicateFeature(ContractFeature),
    /// A declaration names a shared feature outside the P2/P3 contract.
    FeatureOutsideContract(ContractFeature),
    /// A non-exempt feature cited an owner-approved exemption.
    ExemptionNotAllowed {
        /// Feature whose declaration is invalid.
        feature: ContractFeature,
        /// Exemption the backend attempted to cite.
        reason: OwnerExemption,
    },
    /// An exempt feature cited a different exemption than its contract entry.
    ExemptionMismatch {
        /// Feature whose declaration is invalid.
        feature: ContractFeature,
        /// Exemption recorded in the contract entry.
        expected: OwnerExemption,
        /// Exemption the backend declared.
        actual: OwnerExemption,
    },
}

impl fmt::Display for CapabilityContractError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingFeature(feature) => {
                write!(f, "missing capability declaration for {feature}")
            }
            Self::DuplicateFeature(feature) => {
                write!(f, "duplicate capability declaration for {feature}")
            }
            Self::FeatureOutsideContract(feature) => {
                write!(f, "feature {feature} is outside the P2/P3 contract")
            }
            Self::ExemptionNotAllowed { feature, reason } => write!(
                f,
                "feature {feature} is not covered by the owner-approved exemption {reason}"
            ),
            Self::ExemptionMismatch {
                feature,
                expected,
                actual,
            } => write!(
                f,
                "feature {feature} is exempt under {expected}, not {actual}"
            ),
        }
    }
}

impl std::error::Error for CapabilityContractError {}

/// Runtime feature availability derived from the active renderer and compiled
/// auxiliary backends.
///
/// Capability reporting consumes this profile instead of inspecting platform
/// names: renderers that cannot provide a feature (for example the shared
/// [`RendererKind::Software`] renderer for GPU shader/tone-mapping features)
/// omit it from [`PlaybackCapabilities`] and mark the corresponding contract
/// entries unavailable with [`UnavailabilityReason::RendererLimitation`]. Any
/// platform GPU renderer (Linux EGL/PBO, Windows WGL/PBO, macOS Metal) only
/// needs to report `is_gpu() == true`; the feature set then expands without
/// touching shared capability logic.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EngineFeatureAvailability {
    /// True when frames are GPU-composited (Linux EGL/PBO, Windows WGL/PBO or
    /// macOS Metal) rather than produced by the shared software renderer.
    pub gpu_compositing: bool,
    /// True when the compiled auxiliary PCM analysis worker is functional on
    /// this target.
    pub pcm_analysis: bool,
}

impl EngineFeatureAvailability {
    /// Build a profile from explicit renderer/analysis availability.
    pub const fn new(gpu_compositing: bool, pcm_analysis: bool) -> Self {
        Self {
            gpu_compositing,
            pcm_analysis,
        }
    }

    /// Profile for `renderer` plus the compiled PCM analysis backend.
    pub fn for_renderer(renderer: RendererKind) -> Self {
        Self {
            gpu_compositing: renderer.is_gpu(),
            pcm_analysis: pcm_analysis_backend_available(),
        }
    }

    /// True when shared playback `feature` is available on this profile.
    ///
    /// GPU shader/tone-mapping features require GPU compositing; the live
    /// visualizer additionally requires the compiled PCM analysis worker (the
    /// shared software renderer never advertises it).
    pub fn supports_backend_feature(self, feature: BackendFeature) -> bool {
        match feature {
            BackendFeature::GlslShaders
            | BackendFeature::Deband
            | BackendFeature::Interpolation
            | BackendFeature::ToneMapping => self.gpu_compositing,
            BackendFeature::Visualizer => self.gpu_compositing && self.pcm_analysis,
            _ => true,
        }
    }

    /// True when contract `feature` is available on this profile.
    pub fn supports_contract_feature(self, feature: ContractFeature) -> bool {
        match feature {
            ContractFeature::Core(core) => self.supports_backend_feature(core),
            ContractFeature::Parity(_) | ContractFeature::Extension(_) => true,
        }
    }

    /// Unavailability reason for contract `feature`, when unsupported.
    pub fn unavailable_reason(self, feature: ContractFeature) -> Option<UnavailabilityReason> {
        (!self.supports_contract_feature(feature))
            .then_some(UnavailabilityReason::RendererLimitation)
    }

    /// Shared playback capabilities for this profile, omitting unsupported
    /// backend features while preserving the supplied hwdec modes and ranges.
    pub fn playback_capabilities(self, hwdec: HwDecCapabilities) -> PlaybackCapabilities {
        let mut capabilities = PlaybackCapabilities::desktop_full(hwdec);
        capabilities
            .features
            .retain(|feature| self.supports_backend_feature(*feature));
        capabilities
    }

    /// Contract report for this profile; unsupported features are declared
    /// unavailable with [`UnavailabilityReason::RendererLimitation`].
    pub fn capability_report(self) -> CapabilityReport {
        CapabilityReport::for_availability(self)
    }
}

/// Explicit P2/P3 capability report constructed by a backend.
///
/// A conforming report declares every feature in [`FEATURE_CONTRACTS`] exactly
/// once and passes [`CapabilityReport::validate`]. Backends report their real
/// feature support without consulting platform names: non-exempt features are
/// declared [`CapabilityStatus::Supported`] (or temporarily
/// [`UnavailabilityReason::StagedRollout`]), while features unavailable
/// because of an owner-approved exemption cite
/// [`UnavailabilityReason::OwnerApprovedExemption`]. `ParityFeature` entries
/// use the canonical shared host-facing identifiers and project onto
/// [`ParityCapabilities`] through [`CapabilityReport::parity_capabilities`].
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CapabilityReport {
    /// Feature declarations in any order (canonical contract order is
    /// recommended).
    pub declarations: Vec<CapabilityDeclaration>,
}

impl CapabilityReport {
    /// Build a report from an iterator of declarations.
    pub fn from_declarations(
        declarations: impl IntoIterator<Item = CapabilityDeclaration>,
    ) -> Self {
        Self {
            declarations: declarations.into_iter().collect(),
        }
    }

    /// Complete desktop GPU-reference report where every contract feature is
    /// supported, matching the libmpv backend with a GPU renderer and an
    /// available PCM analysis backend. Equivalent to
    /// `EngineFeatureAvailability::new(true, true).capability_report()`.
    pub fn full_supported() -> Self {
        Self::for_availability(EngineFeatureAvailability::new(true, true))
    }

    /// Contract report for a runtime feature availability profile.
    ///
    /// Features unavailable on the active renderer/backend are declared with
    /// [`UnavailabilityReason::RendererLimitation`] instead of being dropped
    /// from the report, so consumers can disable, hide or explain them through
    /// capability negotiation.
    pub fn for_availability(availability: EngineFeatureAvailability) -> Self {
        Self {
            declarations: FEATURE_CONTRACTS
                .iter()
                .map(
                    |entry| match availability.unavailable_reason(entry.feature) {
                        Some(reason) => CapabilityDeclaration::unavailable(entry.feature, reason),
                        None => CapabilityDeclaration::supported(entry.feature),
                    },
                )
                .collect(),
        }
    }

    /// Validate completeness and exemption rules.
    pub fn validate(&self) -> Result<(), CapabilityContractError> {
        let mut seen: Vec<ContractFeature> = Vec::with_capacity(FEATURE_CONTRACTS.len());
        for declaration in &self.declarations {
            let Some(entry) = contract_entry(declaration.feature) else {
                return Err(CapabilityContractError::FeatureOutsideContract(
                    declaration.feature,
                ));
            };
            if seen.contains(&declaration.feature) {
                return Err(CapabilityContractError::DuplicateFeature(
                    declaration.feature,
                ));
            }
            seen.push(declaration.feature);
            if let CapabilityStatus::Unavailable {
                reason: UnavailabilityReason::OwnerApprovedExemption(reason),
            } = declaration.status
            {
                match entry.exemption {
                    None => {
                        return Err(CapabilityContractError::ExemptionNotAllowed {
                            feature: declaration.feature,
                            reason,
                        });
                    }
                    Some(expected) if expected != reason => {
                        return Err(CapabilityContractError::ExemptionMismatch {
                            feature: declaration.feature,
                            expected,
                            actual: reason,
                        });
                    }
                    Some(_) => {}
                }
            }
        }
        for entry in FEATURE_CONTRACTS {
            if !seen.contains(&entry.feature) {
                return Err(CapabilityContractError::MissingFeature(entry.feature));
            }
        }
        Ok(())
    }

    /// Declaration status for `feature`, if present.
    pub fn status(&self, feature: ContractFeature) -> Option<CapabilityStatus> {
        self.declarations
            .iter()
            .find(|declaration| declaration.feature == feature)
            .map(|declaration| declaration.status)
    }

    /// True when `feature` is declared supported by this report.
    pub fn supports(&self, feature: ContractFeature) -> bool {
        matches!(self.status(feature), Some(CapabilityStatus::Supported))
    }

    /// Unavailability reason for `feature`, if it is declared unavailable.
    pub fn unavailable_reason(&self, feature: ContractFeature) -> Option<UnavailabilityReason> {
        match self.status(feature) {
            Some(CapabilityStatus::Unavailable { reason }) => Some(reason),
            _ => None,
        }
    }

    /// Project canonical host-facing P2/P3 parity flags for this report and
    /// the backend's shared playback capabilities.
    ///
    /// Starts from [`PlaybackCapabilities::parity_capabilities`] (which derives
    /// the subtitle/audio/video/tone-mapping/color `ParityFeature`s from
    /// `BackendFeature`s, including `video_rotate` from
    /// `BackendFeature::VideoTransform` and `color_management` from
    /// `BackendFeature::VideoAdjustments`, while leaving `hdr` absent because
    /// it is host-declared and never derived from `ToneMapping`) and adds every
    /// supported [`ContractFeature::Parity`] declaration from this report.
    /// CLI-exemption extensions have no shared parity flag and do not project.
    pub fn parity_capabilities(&self, playback: &PlaybackCapabilities) -> ParityCapabilities {
        let mut features = playback.parity_capabilities().features;
        for declaration in &self.declarations {
            if !declaration.is_supported() {
                continue;
            }
            if let ContractFeature::Parity(feature) = declaration.feature {
                features.push(feature);
            }
        }
        ParityCapabilities::from_features(features)
    }
}

/// Engine degrade decision for one playback command after consulting the
/// backend's shared capability gate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommandDegrade {
    /// The command is supported and should be forwarded unchanged.
    Forward,
    /// The command is unsupported but safe/cosmetic: accept it as a no-op,
    /// leave session state unchanged, and emit one `PlaybackEvent::Warning`
    /// per `warning_key`.
    DegradedNoOp {
        /// Stable per-command-kind key used to warn only once.
        warning_key: &'static str,
    },
    /// The command is structural, output-producing, or outside the declared
    /// ranges: reject it with an error without mutating state.
    Reject,
}

/// Stable snake_case identifier for a playback command kind.
///
/// Also serves as the warn-once key for commands that degrade to a no-op.
pub fn command_warn_key(command: &PlaybackCommand) -> &'static str {
    match command {
        PlaybackCommand::Load { .. } => "load",
        PlaybackCommand::Play => "play",
        PlaybackCommand::Pause => "pause",
        PlaybackCommand::TogglePause => "toggle_pause",
        PlaybackCommand::Stop => "stop",
        PlaybackCommand::SeekAbsolute(_) => "seek_absolute",
        PlaybackCommand::SeekRelative(_) => "seek_relative",
        PlaybackCommand::SetVolume(_) => "set_volume",
        PlaybackCommand::SetMute(_) => "set_mute",
        PlaybackCommand::SetSpeed(_) => "set_speed",
        PlaybackCommand::SetAudioTrack(_) => "set_audio_track",
        PlaybackCommand::SetSubtitleTrack(_) => "set_subtitle_track",
        PlaybackCommand::SetSecondarySubtitleTrack(_) => "set_secondary_subtitle_track",
        PlaybackCommand::AddExternalSubtitle(_) => "add_external_subtitle",
        PlaybackCommand::SetSubtitleDelay(_) => "set_subtitle_delay",
        PlaybackCommand::UpdateSubtitleStyle(_) => "update_subtitle_style",
        PlaybackCommand::SetHwDecMode(_) => "set_hw_dec_mode",
        PlaybackCommand::ResizeViewport { .. } => "resize_viewport",
        PlaybackCommand::SeekChapter(_) => "seek_chapter",
        PlaybackCommand::SetAbLoop { .. } => "set_ab_loop",
        PlaybackCommand::TakeScreenshot { .. } => "take_screenshot",
        PlaybackCommand::FrameStepForward => "frame_step_forward",
        PlaybackCommand::FrameStepBackward => "frame_step_backward",
        PlaybackCommand::SetVideoTransform(_) => "set_video_transform",
        PlaybackCommand::SetVideoAdjustments(_) => "set_video_adjustments",
        PlaybackCommand::SetDeinterlace(_) => "set_deinterlace",
        PlaybackCommand::SetToneMapping(_) => "set_tone_mapping",
        PlaybackCommand::SetAudioDelay(_) => "set_audio_delay",
        PlaybackCommand::SetAudioEqualizer(_) => "set_audio_equalizer",
        PlaybackCommand::SetAudioDevice(_) => "set_audio_device",
        PlaybackCommand::RefreshAudioDevices => "refresh_audio_devices",
        PlaybackCommand::SetAudioNormalization(_) => "set_audio_normalization",
        PlaybackCommand::UpdateNetworkConfig(_) => "update_network_config",
        PlaybackCommand::SetDeband(_) => "set_deband",
        PlaybackCommand::SetInterpolation(_) => "set_interpolation",
        PlaybackCommand::SetGlslShaders(_) => "set_glsl_shaders",
        PlaybackCommand::SetSubtitleVisibility(_) => "set_subtitle_visibility",
        PlaybackCommand::SeekSubtitle(_) => "seek_subtitle",
        PlaybackCommand::SetPreferredLanguages { .. } => "set_preferred_languages",
        PlaybackCommand::SetReplayGain { .. } => "set_replay_gain",
        PlaybackCommand::SetGaplessAudio(_) => "set_gapless_audio",
        PlaybackCommand::SetAudioChannelMix(_) => "set_audio_channel_mix",
        PlaybackCommand::SetCrossfadeGain(_) => "set_crossfade_gain",
        PlaybackCommand::SetVisualizerEnabled(_) => "set_visualizer_enabled",
        PlaybackCommand::SetSubtitleCodepage(_) => "set_subtitle_codepage",
        PlaybackCommand::SetVideoCrop(_) => "set_video_crop",
    }
}

/// Resolve how an engine should handle `command` when `capabilities` does not
/// support it.
///
/// Supported commands always [`CommandDegrade::Forward`]. Unsupported
/// commands whose required feature has [`DegradePolicy::NoOpWarnOnce`] become
/// [`CommandDegrade::DegradedNoOp`] with a stable [`command_warn_key`];
/// unsupported structural/output commands, out-of-range volume/speed/hwdec
/// requests and features without a no-op contract degrade to
/// [`CommandDegrade::Reject`].
pub fn degrade_for_command(
    capabilities: &PlaybackCapabilities,
    command: &PlaybackCommand,
) -> CommandDegrade {
    if capabilities.supports_command(command) {
        return CommandDegrade::Forward;
    }
    let Some(feature) = command.required_feature() else {
        return CommandDegrade::Reject;
    };
    match degrade_policy_for_feature(ContractFeature::Core(feature)) {
        DegradePolicy::NoOpWarnOnce => CommandDegrade::DegradedNoOp {
            warning_key: command_warn_key(command),
        },
        DegradePolicy::CapabilityGatedDisable | DegradePolicy::HardReject => CommandDegrade::Reject,
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use lumina_core::{
        AudioChannelMix, AudioEqualizer, AudioNormalization, BackendFeature, DeinterlaceMode,
        GaplessAudioMode, HwDecCapabilities, HwDecMode, MediaSource, NetworkConfig,
        ParityCapabilities, ParityFeature, PlaybackCapabilities, PlaybackCommand, ReplayGainMode,
        ScreenshotMode, SubtitleConfig, ToneMappingMode, VideoAdjustments, VideoCropMode,
        VideoTransform,
    };

    use super::*;

    fn review_report() -> PlaybackReportBuilder {
        PlaybackReportBuilder::exemptions_unsupported()
    }

    struct PlaybackReportBuilder {
        declarations: Vec<CapabilityDeclaration>,
    }

    impl PlaybackReportBuilder {
        /// Model a target where every non-exempt feature is supported and only
        /// owner-approved exemptions remain unsupported. No platform name is
        /// stored or consulted.
        fn exemptions_unsupported() -> Self {
            Self {
                declarations: FEATURE_CONTRACTS
                    .iter()
                    .map(|entry| match entry.exemption {
                        Some(exemption) => CapabilityDeclaration::unavailable(
                            entry.feature,
                            UnavailabilityReason::OwnerApprovedExemption(exemption),
                        ),
                        None => CapabilityDeclaration::supported(entry.feature),
                    })
                    .collect(),
            }
        }

        fn set(mut self, feature: ContractFeature, status: CapabilityStatus) -> Self {
            for declaration in &mut self.declarations {
                if declaration.feature == feature {
                    declaration.status = status;
                }
            }
            self
        }

        fn remove(mut self, feature: ContractFeature) -> Self {
            self.declarations
                .retain(|declaration| declaration.feature != feature);
            self
        }

        fn duplicate(mut self, feature: ContractFeature) -> Self {
            let copy = *self
                .declarations
                .iter()
                .find(|declaration| declaration.feature == feature)
                .expect("feature present");
            self.declarations.push(copy);
            self
        }

        fn report(self) -> CapabilityReport {
            CapabilityReport::from_declarations(self.declarations)
        }
    }

    #[test]
    fn contract_ids_are_unique_and_cover_every_group() {
        let mut feature_ids = Vec::new();
        for entry in FEATURE_CONTRACTS {
            let id = entry.feature.as_str();
            assert!(
                id.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'),
                "feature id must be snake_case: {id}"
            );
            assert!(!feature_ids.contains(&id), "duplicate feature id: {id}");
            feature_ids.push(id);
        }
        let group_ids: Vec<&str> = CapabilityGroup::ALL
            .iter()
            .map(|group| group.as_str())
            .collect();
        for entry in FEATURE_CONTRACTS {
            assert!(
                group_ids.contains(&entry.group.as_str()),
                "entry {} group not in ALL",
                entry.feature
            );
        }
        for group in CapabilityGroup::ALL {
            assert!(
                FEATURE_CONTRACTS.iter().any(|entry| entry.group == group),
                "group {} has no contract features",
                group
            );
        }
        for capability in EngineCapability::ALL {
            assert!(
                FEATURE_CONTRACTS
                    .iter()
                    .any(|entry| { entry.feature == ContractFeature::Extension(capability) }),
                "extension {} missing from FEATURE_CONTRACTS",
                capability
            );
            assert_eq!(
                capability.proposed_backend_feature_id(),
                capability.as_str()
            );
        }
        assert_eq!(
            FEATURE_CONTRACTS
                .iter()
                .filter(|entry| matches!(entry.feature, ContractFeature::Extension(_)))
                .count(),
            EngineCapability::ALL.len()
        );
        assert_eq!(
            FEATURE_CONTRACTS
                .iter()
                .filter(|entry| matches!(entry.feature, ContractFeature::Parity(_)))
                .count(),
            13
        );
    }

    #[test]
    fn core_mapping_matches_lumina_core_backend_feature_ids() {
        for entry in FEATURE_CONTRACTS {
            if let Some(core) = entry.feature.core_feature() {
                assert_eq!(entry.feature.as_str(), core.as_str());
                assert!(core != BackendFeature::GlslShaders || entry.exemption.is_some());
            }
        }
        assert_eq!(
            ContractFeature::Core(BackendFeature::SubtitleStyle).core_feature(),
            Some(BackendFeature::SubtitleStyle)
        );
        assert_eq!(
            ContractFeature::Parity(ParityFeature::SeekThumbnails).core_feature(),
            None
        );
        assert_eq!(
            ContractFeature::Parity(ParityFeature::SeekThumbnails).extension_capability(),
            None
        );
        assert_eq!(
            ContractFeature::Extension(EngineCapability::ClipExport).core_feature(),
            None
        );
        assert_eq!(
            ContractFeature::Extension(EngineCapability::ClipExport).extension_capability(),
            Some(EngineCapability::ClipExport)
        );
    }

    #[test]
    fn parity_mapping_uses_canonical_lumina_core_parity_features() {
        let parity_contract: Vec<ParityFeature> = FEATURE_CONTRACTS
            .iter()
            .filter_map(|entry| entry.feature.parity_feature())
            .collect();
        assert_eq!(
            parity_contract,
            vec![
                ParityFeature::SubtitleDiscovery,
                ParityFeature::LibraryResume,
                ParityFeature::BackgroundAudio,
                ParityFeature::MiniPlayer,
                ParityFeature::MediaSession,
                ParityFeature::SeekThumbnails,
                ParityFeature::Danmaku,
                ParityFeature::PlaybackProfiles,
                ParityFeature::SmartChapterSkip,
                ParityFeature::Bookmarks,
                ParityFeature::SleepTimer,
                ParityFeature::WatchStats,
                ParityFeature::ContinueWatching,
            ]
        );
        for feature in &parity_contract {
            let feature = *feature;
            assert_eq!(ContractFeature::Parity(feature).as_str(), feature.as_str());
            assert_eq!(
                ContractFeature::Parity(feature).parity_feature(),
                Some(feature)
            );
        }
        assert!(!parity_contract.contains(&ParityFeature::Hdr));
    }

    #[test]
    fn exemptions_are_limited_to_owner_approved_features() {
        let exempt: Vec<ContractFeature> = FEATURE_CONTRACTS
            .iter()
            .filter(|entry| entry.exemption.is_some())
            .map(|entry| entry.feature)
            .collect();
        let expected = vec![
            ContractFeature::Core(BackendFeature::GlslShaders),
            ContractFeature::Core(BackendFeature::Deband),
            ContractFeature::Core(BackendFeature::Interpolation),
            ContractFeature::Extension(EngineCapability::YtdlStreamResolution),
            ContractFeature::Extension(EngineCapability::ClipExport),
            ContractFeature::Extension(EngineCapability::ContactSheets),
            ContractFeature::Extension(EngineCapability::SubtitleBurnIn),
            ContractFeature::Extension(EngineCapability::EmbeddedTranscriptExtraction),
        ];
        assert_eq!(exempt, expected);
        assert_eq!(
            exemption_for_feature(ContractFeature::Core(BackendFeature::Deband)),
            Some(OwnerExemption::MpvGlslFilterGraph)
        );
        assert_eq!(
            exemption_for_feature(ContractFeature::Extension(
                EngineCapability::YtdlStreamResolution
            )),
            Some(OwnerExemption::YtdlpCli)
        );
        assert_eq!(
            exemption_for_feature(ContractFeature::Extension(EngineCapability::ClipExport)),
            Some(OwnerExemption::FfmpegCli)
        );
        assert_eq!(
            exemption_for_feature(ContractFeature::Parity(ParityFeature::SeekThumbnails)),
            None
        );
    }

    #[test]
    fn full_supported_desktop_reference_report_validates() {
        let report = CapabilityReport::full_supported();
        assert_eq!(report.validate(), Ok(()));
        assert_eq!(report.declarations.len(), FEATURE_CONTRACTS.len());
        for entry in FEATURE_CONTRACTS {
            assert!(report.supports(entry.feature), "{}", entry.feature);
            assert!(report.unavailable_reason(entry.feature).is_none());
        }
    }

    #[test]
    fn mpv_backend_reports_full_contract_capabilities() {
        let report = crate::engine::MpvBackend::contract_capability_report();
        assert_eq!(report, CapabilityReport::full_supported());
        assert_eq!(report.validate(), Ok(()));
    }

    #[test]
    fn full_supported_matches_gpu_profile_with_analysis() {
        let profile = EngineFeatureAvailability::new(true, true);
        assert_eq!(
            profile.capability_report(),
            CapabilityReport::full_supported()
        );
        assert_eq!(
            CapabilityReport::for_availability(profile),
            CapabilityReport::full_supported()
        );
    }

    #[test]
    fn software_renderer_capabilities_omit_gpu_and_visualizer_features() {
        let hwdec = HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::Off],
        };
        let availability = EngineFeatureAvailability::new(false, true);
        let playback = availability.playback_capabilities(hwdec.clone());
        for feature in [
            BackendFeature::Visualizer,
            BackendFeature::GlslShaders,
            BackendFeature::ToneMapping,
            BackendFeature::Deband,
            BackendFeature::Interpolation,
        ] {
            assert!(
                !playback.supports(feature),
                "{feature} must be omitted on the software renderer"
            );
        }
        for feature in [
            BackendFeature::SubtitleStyle,
            BackendFeature::AudioEqualizer,
            BackendFeature::VideoTransform,
            BackendFeature::VideoCrop,
            BackendFeature::Deinterlace,
            BackendFeature::VideoAdjustments,
        ] {
            assert!(
                playback.supports(feature),
                "{feature} should remain available on the software renderer"
            );
        }
        assert_eq!(playback.hwdec, hwdec);

        let report = availability.capability_report();
        assert_eq!(report.validate(), Ok(()));
        for feature in [
            ContractFeature::Core(BackendFeature::Visualizer),
            ContractFeature::Core(BackendFeature::GlslShaders),
            ContractFeature::Core(BackendFeature::ToneMapping),
            ContractFeature::Core(BackendFeature::Deband),
            ContractFeature::Core(BackendFeature::Interpolation),
        ] {
            assert!(!report.supports(feature), "{feature}");
            assert_eq!(
                report.unavailable_reason(feature),
                Some(UnavailabilityReason::RendererLimitation),
                "{feature}"
            );
        }
        for feature in [
            ContractFeature::Core(BackendFeature::VideoTransform),
            ContractFeature::Core(BackendFeature::SubtitleStyle),
            ContractFeature::Core(BackendFeature::AudioEqualizer),
            ContractFeature::Parity(ParityFeature::SeekThumbnails),
        ] {
            assert!(report.supports(feature), "{feature}");
        }

        // Consuming the lumina_core parity projection drops tone mapping and
        // stays consistent with the contract report projection.
        let parity = playback.parity_capabilities();
        assert!(!parity.supports(ParityFeature::ToneMapping));
        assert!(!parity.supports(ParityFeature::Hdr));
        assert!(parity.supports(ParityFeature::ColorManagement));
        assert!(parity.supports(ParityFeature::VideoTransform));
        let report_parity = report.parity_capabilities(&playback);
        assert!(!report_parity.supports(ParityFeature::ToneMapping));
        assert!(!report_parity.supports(ParityFeature::Hdr));
    }

    #[test]
    fn software_renderer_gating_is_independent_of_pcm_analysis_and_target() {
        let without_analysis = EngineFeatureAvailability::new(false, false);
        let with_analysis = EngineFeatureAvailability::new(false, true);
        assert_eq!(
            without_analysis.capability_report(),
            with_analysis.capability_report(),
            "software renderer omits Visualizer regardless of analysis availability"
        );
        let playback = with_analysis.playback_capabilities(HwDecCapabilities::default());
        assert!(!playback.supports(BackendFeature::Visualizer));

        let report = crate::engine::MpvBackend::contract_capability_report_for_renderer(
            RendererKind::Software,
        );
        assert_eq!(report.validate(), Ok(()));
        assert_eq!(report, with_analysis.capability_report());
        assert_eq!(
            report.unavailable_reason(ContractFeature::Core(BackendFeature::ToneMapping)),
            Some(UnavailabilityReason::RendererLimitation)
        );

        let gpu = EngineFeatureAvailability::for_renderer(RendererKind::EglPbo);
        assert!(gpu.gpu_compositing);
        assert_eq!(gpu.pcm_analysis, pcm_analysis_backend_available());
        assert_eq!(
            crate::engine::MpvBackend::contract_capability_report_for_renderer(
                RendererKind::EglPbo
            ),
            gpu.capability_report()
        );
    }

    #[test]
    fn gpu_renderer_without_pcm_analysis_omits_only_visualizer() {
        let availability = EngineFeatureAvailability::new(true, false);
        let playback = availability.playback_capabilities(HwDecCapabilities::default());
        assert!(!playback.supports(BackendFeature::Visualizer));
        for feature in [
            BackendFeature::GlslShaders,
            BackendFeature::ToneMapping,
            BackendFeature::Deband,
            BackendFeature::Interpolation,
        ] {
            assert!(playback.supports(feature), "{feature}");
        }
        let report = availability.capability_report();
        assert_eq!(report.validate(), Ok(()));
        assert_eq!(
            report.unavailable_reason(ContractFeature::Core(BackendFeature::Visualizer)),
            Some(UnavailabilityReason::RendererLimitation)
        );
        assert!(report.supports(ContractFeature::Core(BackendFeature::ToneMapping)));
    }

    #[test]
    fn mobile_conforming_report_supports_all_non_exempt_features() {
        let report = review_report().report();
        assert_eq!(report.validate(), Ok(()));
        for entry in FEATURE_CONTRACTS {
            match entry.exemption {
                None => {
                    assert!(
                        report.supports(entry.feature),
                        "non-exempt feature {} must be reportable as supported",
                        entry.feature
                    );
                }
                Some(exemption) => {
                    assert!(!report.supports(entry.feature));
                    assert_eq!(
                        report.unavailable_reason(entry.feature),
                        Some(UnavailabilityReason::OwnerApprovedExemption(exemption))
                    );
                }
            }
        }
    }

    #[test]
    fn parity_capabilities_projection_combines_core_and_parity_flags() {
        let playback = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
        let report = CapabilityReport::full_supported();
        let parity: ParityCapabilities = report.parity_capabilities(&playback);
        assert!(parity.supports_all(&[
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
            ParityFeature::SubtitleDiscovery,
            ParityFeature::LibraryResume,
            ParityFeature::BackgroundAudio,
            ParityFeature::MiniPlayer,
            ParityFeature::MediaSession,
            ParityFeature::SeekThumbnails,
            ParityFeature::Danmaku,
            ParityFeature::PlaybackProfiles,
            ParityFeature::SmartChapterSkip,
            ParityFeature::Bookmarks,
            ParityFeature::SleepTimer,
            ParityFeature::WatchStats,
            ParityFeature::ContinueWatching,
        ]));
        // HDR stays host-declared and is never derived from ToneMapping. Other
        // host/UI groups absent from this playback contract are not invented.
        for feature in [
            ParityFeature::Hdr,
            ParityFeature::LibraryScan,
            ParityFeature::History,
            ParityFeature::Themes,
        ] {
            assert!(
                !parity.supports(feature),
                "{feature} must stay host-declared"
            );
        }
    }

    #[test]
    fn parity_projection_consumes_confirmed_core_naming_and_keeps_hdr_host_declared() {
        let playback = PlaybackCapabilities {
            features: vec![
                BackendFeature::ToneMapping,
                BackendFeature::VideoTransform,
                BackendFeature::VideoAdjustments,
            ],
            ..PlaybackCapabilities::default()
        };
        let report = review_report().report();
        let parity = report.parity_capabilities(&playback);
        assert!(parity.supports(ParityFeature::ToneMapping));
        assert!(parity.supports(ParityFeature::VideoTransform));
        assert!(parity.supports(ParityFeature::VideoRotate));
        assert!(parity.supports(ParityFeature::ColorManagement));
        assert!(
            !parity.supports(ParityFeature::Hdr),
            "Hdr must not be derived from ToneMapping"
        );

        // The engine contract retains the existing BackendFeature flags as
        // canonical for audio/video/HDR groups.
        for feature in [
            BackendFeature::ToneMapping,
            BackendFeature::VideoTransform,
            BackendFeature::VideoAdjustments,
            BackendFeature::AudioEqualizer,
            BackendFeature::CrossfadeGain,
            BackendFeature::GaplessAudio,
            BackendFeature::ReplayGain,
            BackendFeature::AudioChannelMix,
        ] {
            assert!(report.supports(ContractFeature::Core(feature)), "{feature}");
        }

        // Without playback flags or host declarations, only explicit parity
        // contract entries remain in the projection (still no HDR).
        let no_playback = PlaybackCapabilities {
            features: Vec::new(),
            ..PlaybackCapabilities::default()
        };
        let narrow = report.parity_capabilities(&no_playback);
        assert!(narrow.supports(ParityFeature::SeekThumbnails));
        assert!(narrow.supports(ParityFeature::ContinueWatching));
        assert!(!narrow.supports(ParityFeature::ToneMapping));
        assert!(!narrow.supports(ParityFeature::Hdr));
    }

    #[test]
    fn staged_rollout_is_temporary_not_an_exemption() {
        let report = review_report()
            .set(
                ContractFeature::Parity(ParityFeature::SeekThumbnails),
                CapabilityStatus::Unavailable {
                    reason: UnavailabilityReason::StagedRollout,
                },
            )
            .report();
        assert_eq!(report.validate(), Ok(()));
        assert!(!report.supports(ContractFeature::Parity(ParityFeature::SeekThumbnails)));
        assert_eq!(
            report.unavailable_reason(ContractFeature::Parity(ParityFeature::SeekThumbnails)),
            Some(UnavailabilityReason::StagedRollout)
        );
    }

    #[test]
    fn non_exempt_features_cannot_cite_an_owner_exemption() {
        let report = review_report()
            .set(
                ContractFeature::Parity(ParityFeature::Danmaku),
                CapabilityStatus::Unavailable {
                    reason: UnavailabilityReason::OwnerApprovedExemption(
                        OwnerExemption::MpvGlslFilterGraph,
                    ),
                },
            )
            .report();
        assert_eq!(
            report.validate(),
            Err(CapabilityContractError::ExemptionNotAllowed {
                feature: ContractFeature::Parity(ParityFeature::Danmaku),
                reason: OwnerExemption::MpvGlslFilterGraph,
            })
        );

        // A non-exempt core feature is rejected the same way even when the
        // exemption name is a real mobile exemption.
        let report = review_report()
            .set(
                ContractFeature::Core(BackendFeature::AudioEqualizer),
                CapabilityStatus::Unavailable {
                    reason: UnavailabilityReason::OwnerApprovedExemption(
                        OwnerExemption::MpvGlslFilterGraph,
                    ),
                },
            )
            .report();
        assert_eq!(
            report.validate(),
            Err(CapabilityContractError::ExemptionNotAllowed {
                feature: ContractFeature::Core(BackendFeature::AudioEqualizer),
                reason: OwnerExemption::MpvGlslFilterGraph,
            })
        );
    }

    #[test]
    fn exempt_features_must_cite_the_matching_exemption() {
        let report = review_report()
            .set(
                ContractFeature::Core(BackendFeature::Deband),
                CapabilityStatus::Unavailable {
                    reason: UnavailabilityReason::OwnerApprovedExemption(OwnerExemption::FfmpegCli),
                },
            )
            .report();
        assert_eq!(
            report.validate(),
            Err(CapabilityContractError::ExemptionMismatch {
                feature: ContractFeature::Core(BackendFeature::Deband),
                expected: OwnerExemption::MpvGlslFilterGraph,
                actual: OwnerExemption::FfmpegCli,
            })
        );
    }

    #[test]
    fn missing_duplicate_and_out_of_contract_declarations_are_rejected() {
        let report = review_report()
            .remove(ContractFeature::Core(BackendFeature::ToneMapping))
            .report();
        assert_eq!(
            report.validate(),
            Err(CapabilityContractError::MissingFeature(
                ContractFeature::Core(BackendFeature::ToneMapping)
            ))
        );

        let report = review_report()
            .duplicate(ContractFeature::Core(BackendFeature::SubtitleStyle))
            .report();
        assert_eq!(
            report.validate(),
            Err(CapabilityContractError::DuplicateFeature(
                ContractFeature::Core(BackendFeature::SubtitleStyle)
            ))
        );

        let mut declarations = CapabilityReport::full_supported().declarations;
        declarations.push(CapabilityDeclaration::supported(ContractFeature::Core(
            BackendFeature::FileDescriptorSource,
        )));
        let report = CapabilityReport::from_declarations(declarations);
        assert_eq!(
            report.validate(),
            Err(CapabilityContractError::FeatureOutsideContract(
                ContractFeature::Core(BackendFeature::FileDescriptorSource)
            ))
        );
    }

    #[test]
    fn degrade_policies_cover_the_contract_classes() {
        assert_eq!(
            degrade_policy_for_feature(ContractFeature::Core(BackendFeature::SubtitleStyle)),
            DegradePolicy::NoOpWarnOnce
        );
        assert_eq!(
            degrade_policy_for_feature(ContractFeature::Core(BackendFeature::GlslShaders)),
            DegradePolicy::NoOpWarnOnce
        );
        assert_eq!(
            degrade_policy_for_feature(ContractFeature::Parity(ParityFeature::SeekThumbnails)),
            DegradePolicy::CapabilityGatedDisable
        );
        assert_eq!(
            degrade_policy_for_feature(ContractFeature::Parity(ParityFeature::Bookmarks)),
            DegradePolicy::CapabilityGatedDisable
        );
        assert_eq!(
            degrade_policy_for_feature(ContractFeature::Extension(
                EngineCapability::YtdlStreamResolution
            )),
            DegradePolicy::HardReject
        );
        assert_eq!(
            degrade_policy_for_feature(ContractFeature::Extension(EngineCapability::ClipExport)),
            DegradePolicy::HardReject
        );
        assert_eq!(
            degrade_policy_for_feature(ContractFeature::Core(BackendFeature::Chapters)),
            DegradePolicy::HardReject
        );
        // Features outside the P2/P3 contract still default to a safe reject.
        assert_eq!(
            degrade_policy_for_feature(ContractFeature::Core(BackendFeature::LocalPathSource)),
            DegradePolicy::HardReject
        );
    }

    #[test]
    fn degrade_for_command_forwards_supported_commands() {
        let capabilities = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
        for command in [
            PlaybackCommand::UpdateSubtitleStyle(SubtitleConfig::default()),
            PlaybackCommand::SetAudioEqualizer(AudioEqualizer::default()),
            PlaybackCommand::SetVideoTransform(VideoTransform::default()),
            PlaybackCommand::SetVideoCrop(VideoCropMode::Off),
            PlaybackCommand::SetGlslShaders(vec![PathBuf::from("shader.glsl")]),
            PlaybackCommand::SetToneMapping(ToneMappingMode::Auto),
            PlaybackCommand::SetAudioTrack(Some(1)),
            PlaybackCommand::SeekChapter(0),
        ] {
            assert_eq!(
                degrade_for_command(&capabilities, &command),
                CommandDegrade::Forward,
                "{command:?}"
            );
        }
    }

    #[test]
    fn degrade_for_command_degrades_only_cosmetic_features_to_warn_once_noop() {
        let mut capabilities = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
        capabilities
            .features
            .retain(|feature| *feature != BackendFeature::SubtitleStyle);
        assert_eq!(
            degrade_for_command(
                &capabilities,
                &PlaybackCommand::UpdateSubtitleStyle(SubtitleConfig::default())
            ),
            CommandDegrade::DegradedNoOp {
                warning_key: "update_subtitle_style"
            }
        );

        for (feature, command, key) in [
            (
                BackendFeature::AudioEqualizer,
                PlaybackCommand::SetAudioEqualizer(AudioEqualizer::default()),
                "set_audio_equalizer",
            ),
            (
                BackendFeature::CrossfadeGain,
                PlaybackCommand::SetCrossfadeGain(0.5),
                "set_crossfade_gain",
            ),
            (
                BackendFeature::GaplessAudio,
                PlaybackCommand::SetGaplessAudio(GaplessAudioMode::On),
                "set_gapless_audio",
            ),
            (
                BackendFeature::ReplayGain,
                PlaybackCommand::SetReplayGain {
                    mode: ReplayGainMode::Track,
                    preamp_db: 0.0,
                },
                "set_replay_gain",
            ),
            (
                BackendFeature::AudioChannelMix,
                PlaybackCommand::SetAudioChannelMix(AudioChannelMix::Auto),
                "set_audio_channel_mix",
            ),
            (
                BackendFeature::AudioNormalization,
                PlaybackCommand::SetAudioNormalization(AudioNormalization::Off),
                "set_audio_normalization",
            ),
            (
                BackendFeature::VideoCrop,
                PlaybackCommand::SetVideoCrop(VideoCropMode::Off),
                "set_video_crop",
            ),
            (
                BackendFeature::Deinterlace,
                PlaybackCommand::SetDeinterlace(DeinterlaceMode::Off),
                "set_deinterlace",
            ),
            (
                BackendFeature::VideoAdjustments,
                PlaybackCommand::SetVideoAdjustments(VideoAdjustments::default()),
                "set_video_adjustments",
            ),
            (
                BackendFeature::GlslShaders,
                PlaybackCommand::SetGlslShaders(vec![PathBuf::from("shader.glsl")]),
                "set_glsl_shaders",
            ),
            (
                BackendFeature::Deband,
                PlaybackCommand::SetDeband(true),
                "set_deband",
            ),
            (
                BackendFeature::Interpolation,
                PlaybackCommand::SetInterpolation(true),
                "set_interpolation",
            ),
        ] {
            let mut capabilities = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
            capabilities.features.retain(|item| *item != feature);
            assert_eq!(
                degrade_for_command(&capabilities, &command),
                CommandDegrade::DegradedNoOp { warning_key: key },
                "{feature}"
            );
        }
    }

    #[test]
    fn degrade_for_command_rejects_structural_and_out_of_range_commands() {
        let mut capabilities = PlaybackCapabilities::desktop_full(HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::Off],
        });
        capabilities
            .features
            .retain(|feature| *feature != BackendFeature::SubtitleTrackSelection);
        assert_eq!(
            degrade_for_command(&capabilities, &PlaybackCommand::SetSubtitleTrack(Some(1))),
            CommandDegrade::Reject
        );

        let mut chapters = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
        chapters
            .features
            .retain(|feature| *feature != BackendFeature::Chapters);
        assert_eq!(
            degrade_for_command(&chapters, &PlaybackCommand::SeekChapter(0)),
            CommandDegrade::Reject
        );

        let mut no_path = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
        no_path
            .features
            .retain(|feature| *feature != BackendFeature::LocalPathSource);
        assert_eq!(
            degrade_for_command(
                &no_path,
                &PlaybackCommand::Load {
                    source: MediaSource::LocalPath(PathBuf::from("/tmp/movie.mkv")),
                    start_position_secs: None,
                }
            ),
            CommandDegrade::Reject
        );

        // Out-of-range volume/speed and unsupported hwdec modes have no
        // cosmetic fallback.
        assert_eq!(
            degrade_for_command(&capabilities, &PlaybackCommand::SetVolume(f64::NAN)),
            CommandDegrade::Reject
        );
        assert_eq!(
            degrade_for_command(&capabilities, &PlaybackCommand::SetSpeed(99.0)),
            CommandDegrade::Reject
        );
        assert_eq!(
            degrade_for_command(
                &capabilities,
                &PlaybackCommand::SetHwDecMode(HwDecMode::NvDec)
            ),
            CommandDegrade::Reject
        );
    }

    #[test]
    fn command_warn_keys_are_stable_snake_case_for_contract_commands() {
        let cases = [
            (PlaybackCommand::Play, "play"),
            (
                PlaybackCommand::UpdateSubtitleStyle(SubtitleConfig::default()),
                "update_subtitle_style",
            ),
            (
                PlaybackCommand::SetGlslShaders(Vec::new()),
                "set_glsl_shaders",
            ),
            (
                PlaybackCommand::SetVideoCrop(VideoCropMode::Off),
                "set_video_crop",
            ),
            (
                PlaybackCommand::TakeScreenshot {
                    path: PathBuf::from("shot.png"),
                    mode: ScreenshotMode::Subtitles,
                },
                "take_screenshot",
            ),
            (
                PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe),
                "set_hw_dec_mode",
            ),
            (
                PlaybackCommand::UpdateNetworkConfig(NetworkConfig::default()),
                "update_network_config",
            ),
            (
                PlaybackCommand::RefreshAudioDevices,
                "refresh_audio_devices",
            ),
            (
                PlaybackCommand::SetVideoTransform(VideoTransform::default()),
                "set_video_transform",
            ),
            (
                PlaybackCommand::SetToneMapping(ToneMappingMode::Auto),
                "set_tone_mapping",
            ),
        ];
        for (command, expected) in cases {
            let key = command_warn_key(&command);
            assert_eq!(key, expected);
            assert!(
                key.chars().all(|ch| ch.is_ascii_lowercase() || ch == '_'),
                "warning key must be snake_case: {key}"
            );
        }
    }

    #[test]
    fn contract_errors_describe_the_failure() {
        let error = CapabilityContractError::ExemptionNotAllowed {
            feature: ContractFeature::Parity(ParityFeature::Bookmarks),
            reason: OwnerExemption::YtdlpCli,
        };
        assert!(error.to_string().contains("bookmarks"));
        assert!(error.to_string().contains("ytdlp_cli"));
        assert_eq!(ParityTier::P2.as_str(), "p2");
        assert_eq!(
            DegradePolicy::CapabilityGatedDisable.as_str(),
            "capability_gated_disable"
        );
    }
}
