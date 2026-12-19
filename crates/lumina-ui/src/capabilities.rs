//! Capability-gating helpers shared by UI surfaces.
//!
//! Playback controls consult `PlayerSnapshot::capabilities` (populated by the
//! controller from the active backend), while external helper entry points
//! (`ffmpeg` / `yt-dlp`) consult `lumina_core::platform_capabilities()`.
//! Desktop defaults are full capabilities; the helpers here preserve that
//! behavior while keeping unsupported controls hidden or safely clamped.

use lumina_core::backend::{BackendFeature, PlaybackCapabilities, SPEED_PRESETS};
use lumina_core::{ParityCapabilities, ParityFeature, PlatformCapabilities, platform_capabilities};

use crate::i18n::Key;

/// Volume quick presets offered in Settings.
pub(crate) const VOLUME_PRESETS: [f64; 6] = [25.0, 50.0, 75.0, 100.0, 125.0, 150.0];
/// Fast-forward presets offered for Hold-Space / Hold Speed.
pub(crate) const HOLD_SPEED_PRESETS: [f64; 6] = [1.25, 1.5, 2.0, 2.5, 3.0, 4.0];

/// True when the active playback backend declares `feature`.
pub(crate) fn supports_feature(
    capabilities: &PlaybackCapabilities,
    feature: BackendFeature,
) -> bool {
    supports_feature_with_parity(capabilities, None, feature)
}

/// Map a backend feature bit to its shared parity flag, when one exists.
///
/// Composite/host-level groups (advanced subtitle tools, HDR, themes,
/// locale, shortcuts, library, ...) have no one-to-one backend mapping.
pub(crate) fn parity_feature_for_backend_feature(feature: BackendFeature) -> Option<ParityFeature> {
    match feature {
        BackendFeature::ExternalSubtitles => Some(ParityFeature::SubtitleDiscovery),
        BackendFeature::SubtitleStyle => Some(ParityFeature::SubtitleBasicStyling),
        BackendFeature::AudioEqualizer => Some(ParityFeature::AudioEqualizer),
        BackendFeature::CrossfadeGain => Some(ParityFeature::AudioCrossfade),
        BackendFeature::GaplessAudio => Some(ParityFeature::AudioGapless),
        BackendFeature::ReplayGain => Some(ParityFeature::AudioReplayGain),
        BackendFeature::AudioChannelMix => Some(ParityFeature::AudioChannelMix),
        BackendFeature::VideoTransform => Some(ParityFeature::VideoTransform),
        BackendFeature::VideoCrop => Some(ParityFeature::VideoCrop),
        BackendFeature::Deinterlace => Some(ParityFeature::VideoDeinterlace),
        BackendFeature::ToneMapping => Some(ParityFeature::ToneMapping),
        BackendFeature::VideoAdjustments => Some(ParityFeature::ColorManagement),
        _ => None,
    }
}

/// True when an explicit host parity declaration includes `feature`.
pub(crate) fn supports_parity_feature(parity: &ParityCapabilities, feature: ParityFeature) -> bool {
    parity.supports(feature)
}

/// True when `feature` is derived from backend capabilities rather than
/// declared by the host.
///
/// Host-level groups (HDR, themes, locale, shortcuts, library, ...) remain
/// host declarations. They must not be hidden merely because
/// `PlaybackCapabilities::parity_capabilities()` omits them from its derived
/// projection.
pub(crate) fn parity_feature_is_backend_derived(feature: ParityFeature) -> bool {
    matches!(
        feature,
        ParityFeature::SubtitleDiscovery
            | ParityFeature::SubtitleBasicStyling
            | ParityFeature::AdvancedSubtitleTools
            | ParityFeature::AudioEqualizer
            | ParityFeature::AudioCrossfade
            | ParityFeature::AudioGapless
            | ParityFeature::AudioReplayGain
            | ParityFeature::AudioChannelMix
            | ParityFeature::VideoTransform
            | ParityFeature::VideoCrop
            | ParityFeature::VideoRotate
            | ParityFeature::VideoDeinterlace
            | ParityFeature::ToneMapping
            | ParityFeature::ColorManagement
    )
}

/// Backend-aware parity check for the active playback capability set.
///
/// Backend-derived flags reflect the active capabilities; host-declared flags
/// return `true` so desktop defaults stay supported when only playback
/// capabilities are available. Use [`supports_parity_feature`] or
/// [`supports_parity_feature_with_playback`] when a host explicitly declares
/// its own [`ParityCapabilities`].
pub(crate) fn supports_backend_parity(
    capabilities: &PlaybackCapabilities,
    feature: ParityFeature,
) -> bool {
    if !parity_feature_is_backend_derived(feature) {
        return true;
    }
    capabilities.parity_capabilities().supports(feature)
}

/// Effective parity capability set for the active backend.
///
/// Backend-derived flags are projected from `capabilities`; host-declared
/// flags keep the desktop default so desktop hosts do not hide host-level
/// features (HDR, themes, locale, shortcuts, library, ...) when only playback
/// capabilities are available.
pub(crate) fn effective_parity_capabilities(
    capabilities: &PlaybackCapabilities,
) -> ParityCapabilities {
    let derived = capabilities.parity_capabilities();
    let features = ParityFeature::ALL.into_iter().filter(|feature| {
        !parity_feature_is_backend_derived(*feature) || derived.supports(*feature)
    });
    ParityCapabilities::from_features(features)
}

/// True when `feature` is supported by both the active playback capabilities
/// and an explicit host parity declaration.
///
/// Backend-derived flags require both the backend projection and the explicit
/// declaration; host-declared flags follow the explicit declaration.
pub(crate) fn supports_parity_feature_with_playback(
    capabilities: &PlaybackCapabilities,
    parity: &ParityCapabilities,
    feature: ParityFeature,
) -> bool {
    supports_parity_feature(parity, feature)
        && (!parity_feature_is_backend_derived(feature)
            || supports_backend_parity(capabilities, feature))
}

/// True when `feature` is supported by the active backend and, for features
/// with a shared parity flag, an optional explicit host parity declaration.
///
/// Features without a `ParityFeature` identifier (for example `Visualizer`,
/// `GlslShaders`, `Interpolation` and `Deband`) are gated by their
/// `BackendFeature` bit alone.
pub(crate) fn supports_feature_with_parity(
    capabilities: &PlaybackCapabilities,
    parity: Option<&ParityCapabilities>,
    feature: BackendFeature,
) -> bool {
    if !capabilities.supports(feature) {
        return false;
    }
    match (parity_feature_for_backend_feature(feature), parity) {
        (Some(parity_feature), Some(parity)) => {
            supports_parity_feature_with_playback(capabilities, parity, parity_feature)
        }
        (Some(parity_feature), None) => supports_backend_parity(capabilities, parity_feature),
        (None, _) => true,
    }
}

/// Localized degrade explanation key for an unsupported backend feature.
pub(crate) fn degrade_key_for_feature(feature: BackendFeature) -> Key {
    match feature {
        BackendFeature::Deband => Key::ExemptDebandUnavailable,
        BackendFeature::Interpolation => Key::ExemptInterpolationUnavailable,
        BackendFeature::GlslShaders => Key::ExemptShadersUnavailable,
        _ => Key::CapabilityBackendUnsupported,
    }
}

/// Degrade explanation keys for the missing features in `features`,
/// deduplicated in input order.
pub(crate) fn degrade_keys_for_missing_features(
    capabilities: &PlaybackCapabilities,
    features: &[BackendFeature],
) -> Vec<Key> {
    let mut keys = Vec::new();
    for feature in features {
        if supports_feature_with_parity(capabilities, None, *feature) {
            continue;
        }
        let key = degrade_key_for_feature(*feature);
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

/// True when the action id is allowed by `capabilities` (and optional explicit
/// host parity declaration).
pub(crate) fn supports_action(
    capabilities: &PlaybackCapabilities,
    parity: Option<&ParityCapabilities>,
    action: &str,
) -> bool {
    required_feature_for_action(action)
        .is_none_or(|feature| supports_feature_with_parity(capabilities, parity, feature))
}

/// Effective inclusive volume range, accounting for `VolumeBoost` support.
///
/// Backends that cap volume at 100% naturally return `volume_max <= 100`;
/// if a backend reports a higher `volume_max` without `VolumeBoost`, the UI
/// still avoids offering values that the command gate would reject.
pub(crate) fn effective_volume_range(capabilities: &PlaybackCapabilities) -> (f64, f64) {
    let min = capabilities.volume_min;
    let mut max = capabilities.volume_max;
    if !capabilities.supports(BackendFeature::VolumeBoost) {
        max = max.min(100.0);
    }
    (min, max.max(min))
}

/// True when `volume` can be sent to the active backend.
pub(crate) fn volume_within_capabilities(capabilities: &PlaybackCapabilities, volume: f64) -> bool {
    if !volume.is_finite() {
        return false;
    }
    let (min, max) = effective_volume_range(capabilities);
    volume >= min && volume <= max
}

/// Clamp a persisted or requested volume into the backend's supported range.
pub(crate) fn clamp_volume_for_capabilities(
    capabilities: &PlaybackCapabilities,
    volume: f64,
) -> f64 {
    let (min, max) = effective_volume_range(capabilities);
    if !volume.is_finite() {
        return 100.0_f64.clamp(min, max);
    }
    volume.clamp(min, max)
}

/// True when `speed` is inside the backend's inclusive speed range.
pub(crate) fn speed_within_capabilities(capabilities: &PlaybackCapabilities, speed: f64) -> bool {
    capabilities.speed_range.contains(speed)
}

/// Clamp a persisted or requested speed into the backend's supported range.
pub(crate) fn clamp_speed_for_capabilities(capabilities: &PlaybackCapabilities, speed: f64) -> f64 {
    capabilities.speed_range.clamp(speed)
}

/// Filter arbitrary volume presets down to values the backend accepts.
pub(crate) fn filter_volume_presets(
    capabilities: &PlaybackCapabilities,
    presets: &[f64],
) -> Vec<f64> {
    presets
        .iter()
        .copied()
        .filter(|preset| volume_within_capabilities(capabilities, *preset))
        .collect()
}

/// Filter arbitrary speed presets down to values inside the backend range.
pub(crate) fn filter_speed_presets(
    capabilities: &PlaybackCapabilities,
    presets: &[f64],
) -> Vec<f64> {
    presets
        .iter()
        .copied()
        .filter(|preset| speed_within_capabilities(capabilities, *preset))
        .collect()
}

/// Volume presets offered by the Settings playback tab.
pub(crate) fn volume_presets_for(capabilities: &PlaybackCapabilities) -> Vec<f64> {
    filter_volume_presets(capabilities, &VOLUME_PRESETS)
}

/// Speed presets offered by menus and Settings.
pub(crate) fn speed_presets_for(capabilities: &PlaybackCapabilities) -> Vec<f64> {
    filter_speed_presets(capabilities, &SPEED_PRESETS)
}

/// Hold-speed presets offered by the Settings playback tab.
pub(crate) fn hold_speed_presets_for(capabilities: &PlaybackCapabilities) -> Vec<f64> {
    filter_speed_presets(capabilities, &HOLD_SPEED_PRESETS)
}

/// Whether online subtitle search/download can attach results to playback.
///
/// Search requires network access (modeled by `NetworkUriSource`), and the
/// downloaded result is attached through `ExternalSubtitles`; without either
/// capability the entry points are hidden/guarded rather than failing after
/// spawning a background HTTP request.
pub(crate) fn online_subtitle_search_available_with(capabilities: &PlaybackCapabilities) -> bool {
    supports_feature(capabilities, BackendFeature::ExternalSubtitles)
        && supports_feature(capabilities, BackendFeature::NetworkUriSource)
}

/// Whether external `ffmpeg` may be discovered and spawned on this platform.
pub(crate) fn external_ffmpeg_available_with(capabilities: PlatformCapabilities) -> bool {
    capabilities.external_ffmpeg
}

/// Whether external `yt-dlp` may be discovered and spawned on this platform.
pub(crate) fn external_ytdlp_available_with(capabilities: PlatformCapabilities) -> bool {
    capabilities.external_ytdlp
}

/// Process-wide external `ffmpeg` availability.
pub(crate) fn external_ffmpeg_available() -> bool {
    external_ffmpeg_available_with(platform_capabilities())
}

/// Process-wide external `yt-dlp` availability.
pub(crate) fn external_ytdlp_available() -> bool {
    external_ytdlp_available_with(platform_capabilities())
}

/// Whether the background video metadata probe worker should run.
///
/// The UI currently has no native probe provider separate from the external
/// `ffmpeg`/libmpv desktop worker; when external tools are disabled we skip
/// starting and feeding it rather than spawning helper processes.
pub(crate) fn video_probe_available_with(capabilities: PlatformCapabilities) -> bool {
    capabilities.external_ffmpeg
}

/// Process-wide video metadata probe worker availability.
pub(crate) fn video_probe_available() -> bool {
    video_probe_available_with(platform_capabilities())
}

/// Playback feature required by a logical action id, when that action maps to
/// a backend command family. Actions without a capability gate return `None`.
pub(crate) fn required_feature_for_action(action: &str) -> Option<BackendFeature> {
    let feature = match action {
        "cycle_audio" => BackendFeature::AudioTrackSelection,
        "cycle_subtitle" => BackendFeature::SubtitleTrackSelection,
        "cycle_secondary_subtitle" => BackendFeature::SecondarySubtitle,
        "subtitle_delay_down" | "subtitle_delay_up" => BackendFeature::SubtitleDelay,
        "stats" => BackendFeature::Stats,
        "chapter_prev" | "chapter_next" | "skip_chapter" => BackendFeature::Chapters,
        "ab_loop" | "ab_loop_clear" => BackendFeature::AbLoop,
        "screenshot" | "screenshot_video" => BackendFeature::Screenshot,
        "frame_step_forward" | "frame_step_backward" => BackendFeature::FrameStep,
        "audio_delay_down" | "audio_delay_up" => BackendFeature::AudioDelay,
        "rotate_video" | "zoom_in" | "zoom_out" | "zoom_reset" => BackendFeature::VideoTransform,
        "cycle_deinterlace" => BackendFeature::Deinterlace,
        "subtitle_scale_up" | "subtitle_scale_down" => BackendFeature::SubtitleStyle,
        "toggle_sub_visibility" => BackendFeature::SubtitleVisibility,
        "sub_seek_prev" | "sub_seek_next" => BackendFeature::SubtitleCueSeek,
        "toggle_deband" => BackendFeature::Deband,
        "toggle_interpolation" | "cycle_interpolation" | "interpolation" => {
            BackendFeature::Interpolation
        }
        "toggle_visualizer" | "cycle_visualizer" | "visualizer_mode" => BackendFeature::Visualizer,
        "toggle_shaders"
        | "toggle_glsl_shaders"
        | "cycle_shaders"
        | "shader_presets"
        | "manage_shaders"
        | "clear_shaders" => BackendFeature::GlslShaders,
        "tone_mapping" | "cycle_tone_mapping" => BackendFeature::ToneMapping,
        "cycle_video_crop" => BackendFeature::VideoCrop,
        "toggle_sentence_repeat" => BackendFeature::ActiveSubtitleCue,
        _ => return None,
    };
    Some(feature)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn restricted_capabilities() -> PlaybackCapabilities {
        PlaybackCapabilities {
            features: vec![
                BackendFeature::LocalPathSource,
                BackendFeature::VolumeBoost,
                BackendFeature::Chapters,
            ],
            volume_min: 10.0,
            volume_max: 120.0,
            speed_range: lumina_core::backend::SpeedRange { min: 0.5, max: 2.0 },
            ..PlaybackCapabilities::default()
        }
    }

    #[test]
    fn default_capabilities_are_full_desktop_set() {
        let capabilities = PlaybackCapabilities::default();
        for feature in BackendFeature::ALL {
            assert!(supports_feature(&capabilities, feature));
        }
        assert_eq!(effective_volume_range(&capabilities), (0.0, 150.0));
        assert_eq!(volume_presets_for(&capabilities), VOLUME_PRESETS.to_vec());
        assert_eq!(speed_presets_for(&capabilities), SPEED_PRESETS.to_vec());
        assert_eq!(
            hold_speed_presets_for(&capabilities),
            HOLD_SPEED_PRESETS.to_vec()
        );
        assert_eq!(clamp_volume_for_capabilities(&capabilities, 140.0), 140.0);
        assert_eq!(clamp_speed_for_capabilities(&capabilities, 1.5), 1.5);
        assert_eq!(
            required_feature_for_action("cycle_deinterlace"),
            Some(BackendFeature::Deinterlace)
        );
        assert_eq!(required_feature_for_action("play_pause"), None);
    }

    #[test]
    fn missing_feature_is_not_supported() {
        let capabilities = restricted_capabilities();
        assert!(supports_feature(&capabilities, BackendFeature::Chapters));
        assert!(!supports_feature(&capabilities, BackendFeature::AbLoop));
        assert!(!supports_feature(
            &capabilities,
            BackendFeature::GlslShaders
        ));
    }

    #[test]
    fn volume_clamps_to_range_and_boost_feature() {
        let capabilities = restricted_capabilities();
        assert!(volume_within_capabilities(&capabilities, 10.1));
        assert!(!volume_within_capabilities(&capabilities, 5.0));
        assert!(volume_within_capabilities(&capabilities, 120.0));
        assert!(!volume_within_capabilities(&capabilities, 121.0));
        assert_eq!(clamp_volume_for_capabilities(&capabilities, 200.0), 120.0);
        assert_eq!(clamp_volume_for_capabilities(&capabilities, -5.0), 10.0);
        assert_eq!(
            filter_volume_presets(&capabilities, &VOLUME_PRESETS),
            vec![25.0, 50.0, 75.0, 100.0]
        );

        let mut no_boost = capabilities;
        no_boost.volume_max = 150.0;
        no_boost
            .features
            .retain(|feature| *feature != BackendFeature::VolumeBoost);
        assert!(!volume_within_capabilities(&no_boost, 110.0));
        assert_eq!(clamp_volume_for_capabilities(&no_boost, 140.0), 100.0);
        assert_eq!(
            filter_volume_presets(&no_boost, &VOLUME_PRESETS),
            vec![25.0, 50.0, 75.0, 100.0]
        );
    }

    #[test]
    fn speed_clamps_to_backend_range() {
        let capabilities = restricted_capabilities();
        assert!(speed_within_capabilities(&capabilities, 0.5));
        assert!(speed_within_capabilities(&capabilities, 2.0));
        assert!(!speed_within_capabilities(&capabilities, 0.49));
        assert!(!speed_within_capabilities(&capabilities, 2.01));
        assert_eq!(clamp_speed_for_capabilities(&capabilities, 4.0), 2.0);
        assert_eq!(clamp_speed_for_capabilities(&capabilities, 0.1), 0.5);
        assert_eq!(
            filter_speed_presets(&capabilities, &SPEED_PRESETS),
            vec![0.5, 0.75, 1.0, 1.25, 1.5, 2.0]
        );
        assert_eq!(hold_speed_presets_for(&capabilities), vec![1.25, 1.5, 2.0]);
    }

    #[test]
    fn online_subtitle_search_requires_external_subtitles_and_network() {
        let mut capabilities = PlaybackCapabilities::default();
        assert!(online_subtitle_search_available_with(&capabilities));

        capabilities
            .features
            .retain(|feature| *feature != BackendFeature::ExternalSubtitles);
        assert!(!online_subtitle_search_available_with(&capabilities));

        let mut local_only = PlaybackCapabilities::default();
        local_only
            .features
            .retain(|feature| *feature != BackendFeature::NetworkUriSource);
        assert!(!online_subtitle_search_available_with(&local_only));
    }

    #[test]
    fn external_tool_helpers_follow_platform_capabilities() {
        assert!(external_ffmpeg_available_with(
            PlatformCapabilities::all_available()
        ));
        assert!(external_ytdlp_available_with(
            PlatformCapabilities::all_available()
        ));
        assert!(video_probe_available_with(
            PlatformCapabilities::all_available()
        ));

        let mobile = PlatformCapabilities::mobile_disabled();
        assert!(!external_ffmpeg_available_with(mobile));
        assert!(!external_ytdlp_available_with(mobile));
        assert!(!video_probe_available_with(mobile));

        let ffmpeg_only = PlatformCapabilities::with_external_tools(true, false);
        assert!(external_ffmpeg_available_with(ffmpeg_only));
        assert!(video_probe_available_with(ffmpeg_only));
        assert!(!external_ytdlp_available_with(ffmpeg_only));

        assert_eq!(
            PlatformCapabilities::default(),
            PlatformCapabilities::platform_default()
        );
        #[cfg(all(
            not(target_os = "android"),
            not(target_os = "ios"),
            not(all(target_os = "linux", target_env = "ohos"))
        ))]
        {
            assert_eq!(
                PlatformCapabilities::default(),
                PlatformCapabilities::all_available()
            );
            assert!(external_ffmpeg_available());
            assert!(external_ytdlp_available());
            assert!(video_probe_available());
        }
    }

    /// Software-renderer-like capability set with GPU/analysis presentation
    /// features removed.
    fn sw_renderer_capabilities() -> PlaybackCapabilities {
        let mut capabilities = PlaybackCapabilities::default();
        capabilities.features.retain(|feature| {
            !matches!(
                feature,
                BackendFeature::Visualizer
                    | BackendFeature::GlslShaders
                    | BackendFeature::ToneMapping
                    | BackendFeature::Deband
                    | BackendFeature::Interpolation
            )
        });
        capabilities
    }

    #[test]
    fn parity_helpers_preserve_desktop_full_and_host_declared_flags() {
        let full = ParityCapabilities::desktop_full();
        let default = ParityCapabilities::default();
        assert_eq!(full, default);
        for feature in ParityFeature::ALL {
            assert!(supports_parity_feature(&full, feature), "{feature}");
            assert!(
                supports_parity_feature(&default, feature),
                "{feature} default"
            );
        }

        let removed = [
            ParityFeature::ToneMapping,
            ParityFeature::VideoDeinterlace,
            ParityFeature::VideoTransform,
            ParityFeature::VideoCrop,
            ParityFeature::ColorManagement,
            ParityFeature::AudioEqualizer,
            ParityFeature::SubtitleDiscovery,
        ];
        let subset = ParityCapabilities::from_features(
            ParityFeature::ALL
                .into_iter()
                .filter(|feature| !removed.contains(feature)),
        );
        for feature in removed {
            assert!(!supports_parity_feature(&subset, feature), "{feature}");
        }
        for feature in [
            ParityFeature::Hdr,
            ParityFeature::Themes,
            ParityFeature::Locale,
            ParityFeature::Shortcuts,
            ParityFeature::LibraryScan,
        ] {
            assert!(
                supports_parity_feature(&subset, feature),
                "{feature} should stay declared in the explicit subset"
            );
        }

        // The derived projection only includes backend-derived flags; host
        // flags remain host-declared and stay supported for desktop defaults.
        let desktop = PlaybackCapabilities::default();
        let derived = desktop.parity_capabilities();
        for feature in ParityFeature::ALL {
            assert_eq!(
                derived.supports(feature),
                parity_feature_is_backend_derived(feature),
                "{feature} derivation"
            );
            assert!(
                supports_backend_parity(&desktop, feature),
                "{feature} desktop backend parity"
            );
            assert!(effective_parity_capabilities(&desktop).supports(feature));
        }
        assert!(!derived.supports(ParityFeature::Hdr));
        assert!(!derived.supports(ParityFeature::Themes));
        assert!(!derived.supports(ParityFeature::Shortcuts));
        assert!(supports_backend_parity(&desktop, ParityFeature::Hdr));
        assert!(supports_backend_parity(&desktop, ParityFeature::Themes));

        // Explicit parity intersects backend-derived flags while host-level
        // declarations remain authoritative for host flags.
        assert!(!supports_parity_feature_with_playback(
            &desktop,
            &subset,
            ParityFeature::ToneMapping
        ));
        assert!(supports_parity_feature_with_playback(
            &desktop,
            &subset,
            ParityFeature::Hdr
        ));
        assert!(!supports_parity_feature_with_playback(
            &desktop,
            &ParityCapabilities::none(),
            ParityFeature::Themes
        ));
    }

    #[test]
    fn sw_renderer_capabilities_hide_only_backend_driven_features() {
        let desktop = PlaybackCapabilities::default();
        let sw = sw_renderer_capabilities();
        for feature in [
            BackendFeature::Visualizer,
            BackendFeature::GlslShaders,
            BackendFeature::ToneMapping,
            BackendFeature::Deband,
            BackendFeature::Interpolation,
        ] {
            assert!(supports_feature(&desktop, feature), "{feature} desktop");
            assert!(!supports_feature(&sw, feature), "{feature} sw");
        }
        for feature in [
            BackendFeature::Screenshot,
            BackendFeature::Stats,
            BackendFeature::VideoTransform,
            BackendFeature::Deinterlace,
            BackendFeature::AudioEqualizer,
        ] {
            assert!(supports_feature(&sw, feature), "{feature} stays supported");
        }

        assert!(!supports_backend_parity(&sw, ParityFeature::ToneMapping));
        assert!(!effective_parity_capabilities(&sw).supports(ParityFeature::ToneMapping));
        for host_feature in [
            ParityFeature::Hdr,
            ParityFeature::Themes,
            ParityFeature::Locale,
            ParityFeature::Shortcuts,
            ParityFeature::LibraryScan,
            ParityFeature::Danmaku,
            ParityFeature::WatchStats,
        ] {
            assert!(
                supports_backend_parity(&sw, host_feature),
                "{host_feature} stays host-declared"
            );
            assert!(
                effective_parity_capabilities(&sw).supports(host_feature),
                "{host_feature} effective desktop default"
            );
        }

        // Features with no parity flag follow the backend bit alone.
        assert!(supports_feature_with_parity(
            &sw,
            Some(&ParityCapabilities::desktop_full()),
            BackendFeature::VideoTransform
        ));
        assert!(supports_feature_with_parity(
            &desktop,
            Some(&ParityCapabilities::desktop_full()),
            BackendFeature::Visualizer
        ));
        assert!(!supports_feature_with_parity(
            &desktop,
            Some(&ParityCapabilities::from_features([
                ParityFeature::VideoTransform
            ])),
            BackendFeature::ToneMapping
        ));
    }

    #[test]
    fn degrade_keys_map_missing_features_and_deduplicate_notices() {
        assert_eq!(
            degrade_key_for_feature(BackendFeature::Deband),
            Key::ExemptDebandUnavailable
        );
        assert_eq!(
            degrade_key_for_feature(BackendFeature::Interpolation),
            Key::ExemptInterpolationUnavailable
        );
        assert_eq!(
            degrade_key_for_feature(BackendFeature::GlslShaders),
            Key::ExemptShadersUnavailable
        );
        assert_eq!(
            degrade_key_for_feature(BackendFeature::ToneMapping),
            Key::CapabilityBackendUnsupported
        );
        assert_eq!(
            degrade_key_for_feature(BackendFeature::Visualizer),
            Key::CapabilityBackendUnsupported
        );
        let desktop = PlaybackCapabilities::default();
        let features = [
            BackendFeature::Deinterlace,
            BackendFeature::ToneMapping,
            BackendFeature::Deband,
            BackendFeature::Interpolation,
            BackendFeature::GlslShaders,
        ];
        assert!(degrade_keys_for_missing_features(&desktop, &features).is_empty());
        assert_eq!(
            degrade_keys_for_missing_features(&sw_renderer_capabilities(), &features),
            vec![
                Key::CapabilityBackendUnsupported,
                Key::ExemptDebandUnavailable,
                Key::ExemptInterpolationUnavailable,
                Key::ExemptShadersUnavailable,
            ]
        );
    }

    #[test]
    fn action_gating_covers_visualizer_processing_and_shader_actions() {
        let desktop = PlaybackCapabilities::default();
        let sw = sw_renderer_capabilities();
        for (action, expected) in [
            ("toggle_deband", BackendFeature::Deband),
            ("cycle_deinterlace", BackendFeature::Deinterlace),
            ("toggle_interpolation", BackendFeature::Interpolation),
            ("toggle_visualizer", BackendFeature::Visualizer),
            ("shader_presets", BackendFeature::GlslShaders),
            ("cycle_tone_mapping", BackendFeature::ToneMapping),
        ] {
            assert_eq!(required_feature_for_action(action), Some(expected));
            assert!(supports_action(&desktop, None, action), "{action} desktop");
        }
        for action in [
            "toggle_deband",
            "toggle_interpolation",
            "toggle_visualizer",
            "shader_presets",
            "cycle_tone_mapping",
        ] {
            assert!(!supports_action(&sw, None, action), "{action} sw");
        }
        assert!(supports_action(&sw, None, "cycle_deinterlace"));
        assert!(supports_action(&sw, None, "play_pause"));
        assert!(!supports_action(
            &desktop,
            Some(&ParityCapabilities::from_features([ParityFeature::Hdr])),
            "cycle_tone_mapping"
        ));
    }

    #[test]
    fn feature_gating_helpers_do_not_hardcode_platform_names() {
        let production = include_str!("capabilities.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap_or_default();
        for needle in ["target_os", "target_env", "cfg(windows)", "cfg(unix)"] {
            assert!(
                !production.contains(needle),
                "feature gating must not contain platform gate {needle}"
            );
        }
    }
}
