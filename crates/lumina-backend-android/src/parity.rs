//! Android projection of the shared W0 mobile P2/P3 capability contract.
//!
//! Mirrors the 35 canonical `ParityFeature` snake_case identifiers from
//! `lumina_core::parity_capabilities` and the three fixed owner-approved mobile
//! exemptions from `lumina_mobile_core::p2p3_capabilities`, without adding a
//! dependency on `lumina-mobile-core` (keeps `Cargo.lock` unchanged). The
//! Android nested compound keys are camelCase as required by the W0 schema for
//! the Kotlin/JNI bridge; `uiCapabilities` keeps its existing snake_case shape
//! in [`crate::bridge::UiCapabilitiesJson`].

use serde::{Deserialize, Serialize};

use crate::exoplayer::ExoPlayerCapabilities;

/// All 35 canonical shared parity feature identifiers in canonical order.
pub const PARITY_FEATURE_KEYS: [&str; 35] = [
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

/// Parity features honestly declared by the current Android shell.
///
/// This is a subset of [`PARITY_FEATURE_KEYS`] in canonical order. Flags for
/// unimplemented P2/P3 groups stay off; the three owner-approved exemptions
/// are never part of this list. W-A2 adds the Android shell's persisted media
/// library scan/resume and history/playlists/favorites/search implementation
/// (SAF tree + local folder scan and JSON-backed app storage); the follow-up
/// quick-fix slice completes en/zh-CN coverage for P1/P2 UI strings and enables
/// `locale` honestly. Partial groups (subtitle sidecar discovery, pointer
/// shortcuts, background audio/mini player, media session and P3 features)
/// remain off.
pub const ANDROID_PARITY_FEATURES: [&str; 9] = [
    "subtitle_basic_styling",
    "library_scan",
    "library_resume",
    "history",
    "playlists",
    "favorites",
    "search",
    "themes",
    "locale",
];

pub const UNSUPPORTED_CAPABILITY_REASON: &str = "capability is not declared supported by this mobile shell (default off); disable, hide or explain it instead of crashing or silently failing";
pub const UNSUPPORTED_CAPABILITY_REASON_KEY: &str = "mobile.capability.unsupported";

pub const GLSL_SHADERS_MPV_FILTERS_KEY: &str = "glsl_shaders_mpv_filters";
pub const YTDLP_STREAM_RESOLUTION_KEY: &str = "ytdlp_stream_resolution";
pub const FFMPEG_CLI_DEPENDENT_FEATURES_KEY: &str = "ffmpeg_cli_dependent_features";

/// Wire shape of `parityCapabilities`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParityCapabilitiesJson {
    pub features: Vec<String>,
}

/// Wire shape of legacy `p2Capabilities` (camelCase nested keys on Android).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct P2PlatformCapabilitiesJson {
    pub media_library: bool,
    pub history_playlists_favorites_search: bool,
    pub themes_locale: bool,
    pub background_audio_mini_player: bool,
    pub media_session: bool,
    pub keyboard_pointer_shortcuts: bool,
}

/// One fixed owner-approved mobile exemption deny flag.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExemptionJson {
    pub supported: bool,
    pub reason: String,
    pub reason_key: String,
}

/// Wire shape of `exemptions` (camelCase nested keys on Android).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExemptionsJson {
    pub glsl_shaders_mpv_filters: ExemptionJson,
    pub ytdlp_stream_resolution: ExemptionJson,
    pub ffmpeg_cli_dependent_features: ExemptionJson,
}

/// One per-group explicit degradation decision in camelCase Android wire shape.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DegradeDecisionJson {
    pub shell: String,
    pub group: String,
    pub supported: bool,
    pub action: Option<String>,
    pub reason: Option<String>,
    pub reason_key: Option<String>,
    pub exemption: Option<String>,
}

/// Additive parity/exemption fields embedded in capabilities/init/health and
/// snapshot payloads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AndroidParitySnapshot {
    pub parity_capabilities: ParityCapabilitiesJson,
    pub p2_capabilities: P2PlatformCapabilitiesJson,
    pub exemptions: ExemptionsJson,
    pub degrade_decisions: Vec<DegradeDecisionJson>,
}

impl AndroidParitySnapshot {
    /// Build the Android parity projection from the platform capabilities.
    pub fn android_current(capabilities: &ExoPlayerCapabilities) -> Self {
        // Basic subtitle styling, media library scan/resume, history,
        // playlists, favorites, search, themes and complete P1/P2 en/zh-CN
        // locale coverage are implemented in the Android shell. Subtitle
        // sidecar discovery (SAF single-document limitation) and the broader
        // shortcut/editor/command palette surface remain partial, so their
        // flags/groups stay degraded (disable/explain) instead of overclaiming.
        let mut features = Vec::new();
        if capabilities.supports_subtitle_style {
            features.push("subtitle_basic_styling".to_string());
        }
        features.extend(
            [
                "library_scan",
                "library_resume",
                "history",
                "playlists",
                "favorites",
                "search",
                "themes",
                "locale",
            ]
            .into_iter()
            .map(str::to_string),
        );
        // Keep canonical order and deduplicate.
        let features: Vec<String> = PARITY_FEATURE_KEYS
            .iter()
            .filter(|key| features.iter().any(|item| item == *key))
            .map(|key| (*key).to_string())
            .collect();
        let parity_capabilities = ParityCapabilitiesJson {
            features: features.clone(),
        };
        let p2_capabilities = P2PlatformCapabilitiesJson {
            media_library: features.iter().any(|f| f == "library_scan")
                && features.iter().any(|f| f == "library_resume"),
            history_playlists_favorites_search: features.iter().any(|f| f == "history")
                && features.iter().any(|f| f == "playlists")
                && features.iter().any(|f| f == "favorites")
                && features.iter().any(|f| f == "search"),
            themes_locale: features.iter().any(|f| f == "themes")
                && features.iter().any(|f| f == "locale"),
            background_audio_mini_player: false,
            media_session: false,
            keyboard_pointer_shortcuts: features.iter().any(|f| f == "shortcuts"),
        };
        let exemptions = ExemptionsJson {
            glsl_shaders_mpv_filters: exemption(
                "owner-approved mobile exemption: mpv/GLSL filter graph is not available on mobile backends (debanding, motion interpolation and libmpv filter graphs)",
                "mobile.exempt.glsl_shaders_mpv_filters",
            ),
            ytdlp_stream_resolution: exemption(
                "owner-approved mobile exemption: external yt-dlp CLI is unavailable in the mobile sandbox; direct HTTP/HTTPS/HLS playback must still work without yt-dlp",
                "mobile.exempt.ytdlp_stream_resolution",
            ),
            ffmpeg_cli_dependent_features: exemption(
                "owner-approved mobile exemption: external ffmpeg CLI is unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction)",
                "mobile.exempt.ffmpeg_cli_dependent_features",
            ),
        };
        let degrade_decisions = degrade_decisions(&features);
        Self {
            parity_capabilities,
            p2_capabilities,
            exemptions,
            degrade_decisions,
        }
    }

    /// Build the Android projection from the static platform capabilities.
    pub fn from_exoplayer_base() -> Self {
        Self::android_current(&ExoPlayerCapabilities::android_v1())
    }
}

fn exemption(reason: &str, reason_key: &str) -> ExemptionJson {
    ExemptionJson {
        supported: false,
        reason: reason.to_string(),
        reason_key: reason_key.to_string(),
    }
}

#[derive(Clone, Copy)]
struct GroupSpec {
    name: &'static str,
    required: &'static [&'static str],
    exemption: Option<(&'static str, &'static str, &'static str)>,
}

const GROUPS: [GroupSpec; 18] = [
    GroupSpec {
        name: "subtitle_discovery_and_styling",
        required: &["subtitle_discovery", "subtitle_basic_styling"],
        exemption: None,
    },
    GroupSpec {
        name: "media_library",
        required: &["library_scan", "library_resume"],
        exemption: None,
    },
    GroupSpec {
        name: "history_playlists_favorites_search",
        required: &["history", "playlists", "favorites", "search"],
        exemption: None,
    },
    GroupSpec {
        name: "themes_locale",
        required: &["themes", "locale"],
        exemption: None,
    },
    GroupSpec {
        name: "background_audio_mini_player",
        required: &["background_audio", "mini_player"],
        exemption: None,
    },
    GroupSpec {
        name: "media_session",
        required: &["media_session"],
        exemption: None,
    },
    GroupSpec {
        name: "keyboard_pointer_shortcuts",
        required: &["shortcuts"],
        exemption: None,
    },
    GroupSpec {
        name: "advanced_subtitle_tools",
        required: &["advanced_subtitle_tools"],
        exemption: None,
    },
    GroupSpec {
        name: "audio_engine",
        required: &[
            "audio_equalizer",
            "audio_crossfade",
            "audio_gapless",
            "audio_replay_gain",
            "audio_channel_mix",
        ],
        exemption: None,
    },
    GroupSpec {
        name: "video_transforms",
        required: &[
            "video_transform",
            "video_crop",
            "video_rotate",
            "video_deinterlace",
        ],
        exemption: None,
    },
    GroupSpec {
        name: "hdr_tone_mapping_color",
        required: &["hdr", "tone_mapping", "color_management"],
        exemption: None,
    },
    GroupSpec {
        name: "glsl_shaders_mpv_filters",
        required: &[],
        exemption: Some((
            GLSL_SHADERS_MPV_FILTERS_KEY,
            "owner-approved mobile exemption: mpv/GLSL filter graph is not available on mobile backends (debanding, motion interpolation and libmpv filter graphs)",
            "mobile.exempt.glsl_shaders_mpv_filters",
        )),
    },
    GroupSpec {
        name: "seek_thumbnails",
        required: &["seek_thumbnails"],
        exemption: None,
    },
    GroupSpec {
        name: "danmaku",
        required: &["danmaku"],
        exemption: None,
    },
    GroupSpec {
        name: "ytdlp_stream_resolution",
        required: &[],
        exemption: Some((
            YTDLP_STREAM_RESOLUTION_KEY,
            "owner-approved mobile exemption: external yt-dlp CLI is unavailable in the mobile sandbox; direct HTTP/HTTPS/HLS playback must still work without yt-dlp",
            "mobile.exempt.ytdlp_stream_resolution",
        )),
    },
    GroupSpec {
        name: "ffmpeg_cli_dependent_features",
        required: &[],
        exemption: Some((
            FFMPEG_CLI_DEPENDENT_FEATURES_KEY,
            "owner-approved mobile exemption: external ffmpeg CLI is unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction)",
            "mobile.exempt.ffmpeg_cli_dependent_features",
        )),
    },
    GroupSpec {
        name: "playback_profiles_chapter_skip_bookmarks",
        required: &["playback_profiles", "smart_chapter_skip", "bookmarks"],
        exemption: None,
    },
    GroupSpec {
        name: "sleep_timer_watch_stats_continue_watching",
        required: &["sleep_timer", "watch_stats", "continue_watching"],
        exemption: None,
    },
];

fn degrade_decisions(features: &[String]) -> Vec<DegradeDecisionJson> {
    GROUPS
        .iter()
        .map(|group| {
            if let Some((exemption_id, reason, reason_key)) = group.exemption {
                return DegradeDecisionJson {
                    shell: "android_kotlin".to_string(),
                    group: group.name.to_string(),
                    supported: false,
                    action: Some("disable".to_string()),
                    reason: Some(reason.to_string()),
                    reason_key: Some(reason_key.to_string()),
                    exemption: Some(exemption_id.to_string()),
                };
            }
            let supported = !group.required.is_empty()
                && group
                    .required
                    .iter()
                    .all(|required| features.iter().any(|feature| feature == required));
            if supported {
                DegradeDecisionJson {
                    shell: "android_kotlin".to_string(),
                    group: group.name.to_string(),
                    supported: true,
                    action: None,
                    reason: None,
                    reason_key: None,
                    exemption: None,
                }
            } else {
                DegradeDecisionJson {
                    shell: "android_kotlin".to_string(),
                    group: group.name.to_string(),
                    supported: false,
                    action: Some("disable".to_string()),
                    reason: Some(UNSUPPORTED_CAPABILITY_REASON.to_string()),
                    reason_key: Some(UNSUPPORTED_CAPABILITY_REASON_KEY.to_string()),
                    exemption: None,
                }
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shared_parity_keys_from_prism() -> Vec<String> {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../crates/lumina-ui/assets/parity_feature_keys.tsv");
        let content = std::fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()));
        content
            .lines()
            .filter(|line| {
                let trimmed = line.trim();
                !trimmed.is_empty() && !trimmed.starts_with('#')
            })
            .filter_map(|line| line.split('\t').next().map(|key| key.trim().to_string()))
            .filter(|key| !key.is_empty())
            .collect()
    }

    #[test]
    fn parity_feature_table_matches_shared_canonical_order() {
        let shared = shared_parity_keys_from_prism();
        assert_eq!(shared.len(), 35);
        assert_eq!(
            PARITY_FEATURE_KEYS
                .iter()
                .map(|key| key.to_string())
                .collect::<Vec<_>>(),
            shared
        );
        assert_eq!(PARITY_FEATURE_KEYS.len(), 35);
        assert!(
            ANDROID_PARITY_FEATURES
                .iter()
                .all(|feature| PARITY_FEATURE_KEYS.contains(feature))
        );
        assert!(!ANDROID_PARITY_FEATURES.contains(&GLSL_SHADERS_MPV_FILTERS_KEY));
        assert!(!ANDROID_PARITY_FEATURES.contains(&YTDLP_STREAM_RESOLUTION_KEY));
        assert!(!ANDROID_PARITY_FEATURES.contains(&FFMPEG_CLI_DEPENDENT_FEATURES_KEY));
    }

    #[test]
    fn android_projection_is_conservative_and_exemptions_never_supported() {
        let snapshot = AndroidParitySnapshot::from_exoplayer_base();
        assert_eq!(
            snapshot.parity_capabilities.features,
            vec![
                "subtitle_basic_styling",
                "library_scan",
                "library_resume",
                "history",
                "playlists",
                "favorites",
                "search",
                "themes",
                "locale",
            ]
        );
        // Partial/unimplemented groups stay off; no overclaiming for sidecar
        // discovery, background/session or P3 yet.
        for off in [
            "subtitle_discovery",
            "shortcuts",
            "background_audio",
            "mini_player",
            "advanced_subtitle_tools",
            "audio_equalizer",
            "video_transform",
            "seek_thumbnails",
            "danmaku",
            "playback_profiles",
            "sleep_timer",
            "media_session",
        ] {
            assert!(
                !snapshot
                    .parity_capabilities
                    .features
                    .iter()
                    .any(|f| f == off)
            );
        }
        assert!(!snapshot.exemptions.glsl_shaders_mpv_filters.supported);
        assert!(!snapshot.exemptions.ytdlp_stream_resolution.supported);
        assert!(!snapshot.exemptions.ffmpeg_cli_dependent_features.supported);
        assert_eq!(
            snapshot.exemptions.glsl_shaders_mpv_filters.reason,
            "owner-approved mobile exemption: mpv/GLSL filter graph is not available on mobile backends (debanding, motion interpolation and libmpv filter graphs)"
        );
        assert_eq!(
            snapshot.exemptions.ytdlp_stream_resolution.reason,
            "owner-approved mobile exemption: external yt-dlp CLI is unavailable in the mobile sandbox; direct HTTP/HTTPS/HLS playback must still work without yt-dlp"
        );
        assert_eq!(
            snapshot.exemptions.ffmpeg_cli_dependent_features.reason,
            "owner-approved mobile exemption: external ffmpeg CLI is unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction)"
        );
        assert_eq!(
            snapshot.exemptions.glsl_shaders_mpv_filters.reason_key,
            "mobile.exempt.glsl_shaders_mpv_filters"
        );
        assert_eq!(
            snapshot.exemptions.ytdlp_stream_resolution.reason_key,
            "mobile.exempt.ytdlp_stream_resolution"
        );
        assert_eq!(
            snapshot.exemptions.ffmpeg_cli_dependent_features.reason_key,
            "mobile.exempt.ffmpeg_cli_dependent_features"
        );
        assert!(snapshot.p2_capabilities.themes_locale);
        assert!(snapshot.p2_capabilities.media_library);
        assert!(snapshot.p2_capabilities.history_playlists_favorites_search);
        assert!(!snapshot.p2_capabilities.media_session);
        assert!(!snapshot.p2_capabilities.keyboard_pointer_shortcuts);
        assert_eq!(snapshot.degrade_decisions.len(), 18);
        let supported: Vec<&str> = snapshot
            .degrade_decisions
            .iter()
            .filter(|decision| decision.supported)
            .map(|decision| decision.group.as_str())
            .collect();
        assert_eq!(
            supported,
            vec![
                "media_library",
                "history_playlists_favorites_search",
                "themes_locale"
            ]
        );
        assert!(
            snapshot
                .degrade_decisions
                .iter()
                .filter(|decision| !decision.supported)
                .all(|decision| decision.action.as_deref() == Some("disable"))
        );
        let shaders = snapshot
            .degrade_decisions
            .iter()
            .find(|d| d.group == "glsl_shaders_mpv_filters")
            .unwrap();
        assert_eq!(shaders.action.as_deref(), Some("disable"));
        assert_eq!(
            shaders.exemption.as_deref(),
            Some(GLSL_SHADERS_MPV_FILTERS_KEY)
        );
        assert_eq!(
            shaders.reason.as_deref(),
            Some(
                "owner-approved mobile exemption: mpv/GLSL filter graph is not available on mobile backends (debanding, motion interpolation and libmpv filter graphs)"
            )
        );
        let subtitle = snapshot
            .degrade_decisions
            .iter()
            .find(|d| d.group == "subtitle_discovery_and_styling")
            .unwrap();
        assert!(!subtitle.supported);
        assert_eq!(
            subtitle.reason_key.as_deref(),
            Some(UNSUPPORTED_CAPABILITY_REASON_KEY)
        );
        assert_eq!(
            subtitle.reason.as_deref(),
            Some(UNSUPPORTED_CAPABILITY_REASON)
        );
        assert!(subtitle.action.is_some());
        assert!(subtitle.exemption.is_none());
    }
}
