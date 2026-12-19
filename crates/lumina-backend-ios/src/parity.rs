//! Additive mobile P2/P3 capability projection for the iOS/iPadOS bridge.
//!
//! The local serde structs mirror the wire shape documented in
//! `crates/lumina-mobile-core/docs/mobile-p2p3-ffi-schema.json` and
//! `docs/mobile-p2p3-ffi-contract.md`. All semantic values (35 canonical parity
//! feature ids, legacy `p2Capabilities` aliases, the fixed deny flags and the
//! `uiCapabilities` snapshot shape) are derived from the real
//! `lumina-mobile-core` types (`UiCapabilitySnapshot`, `UiParityCapabilities`,
//! `UiParityFeature`, `UiExemptFeature`, `UiP2P3CapabilityView` and
//! `UiMobileCapabilitiesWire`) so the iOS bridge consumes one shared contract
//! instead of maintaining an independent mirror.

use lumina_core::PlaybackCapabilities;
use lumina_mobile_core::{
    UiCapabilitySnapshot, UiExemptFeature, UiMobileCapabilitiesWire, UiP2P3CapabilityView,
    UiP2PlatformCapabilities, UiParityCapabilities, UiParityFeature, UiWireNaming,
};
use serde::{Deserialize, Serialize};

/// Existing T2 core capability snapshot emitted under `uiCapabilities`.
///
/// Keys stay fixed snake_case for every mobile bridge per the shared contract.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct IosUiCapabilities {
    pub features: Vec<String>,
    pub unknown_features: Vec<String>,
    pub hwdec_modes: Vec<String>,
    pub volume_min: f64,
    pub volume_max: f64,
    pub speed_min: f64,
    pub speed_max: f64,
    pub revision: u32,
}

impl Default for IosUiCapabilities {
    fn default() -> Self {
        Self {
            features: Vec::new(),
            unknown_features: Vec::new(),
            hwdec_modes: Vec::new(),
            volume_min: 0.0,
            volume_max: 150.0,
            speed_min: 0.25,
            speed_max: 4.0,
            revision: 0,
        }
    }
}

impl IosUiCapabilities {
    fn from_wire(wire: &UiMobileCapabilitiesWire) -> Self {
        Self {
            features: wire.features.clone(),
            unknown_features: wire.unknown_features.clone(),
            hwdec_modes: wire.hwdec_modes.clone(),
            volume_min: wire.volume_min,
            volume_max: wire.volume_max,
            speed_min: wire.speed_min,
            speed_max: wire.speed_max,
            revision: wire.revision,
        }
    }
}

/// Canonical 35-flag P2/P3 parity capability list (`parityCapabilities`).
///
/// The list is emitted in canonical [`UiParityFeature::ALL`] order; parsing
/// accepts unknown/future strings and preserves them through
/// [`UiParityCapabilities::from_feature_strings`].
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct IosParityCapabilities {
    #[serde(default)]
    pub features: Vec<String>,
}

impl IosParityCapabilities {
    /// Build from canonical mobile parity features.
    pub fn from_features<I>(features: I) -> Self
    where
        I: IntoIterator<Item = UiParityFeature>,
    {
        let capabilities = UiParityCapabilities::from_features(features);
        let wire = UiMobileCapabilitiesWire::from_view(&UiP2P3CapabilityView::new(
            UiCapabilitySnapshot::default(),
            capabilities,
        ));
        Self {
            features: wire.parity_features,
        }
    }

    /// Parse into the shared mobile parity model, preserving unknown strings.
    pub fn to_parity(&self) -> UiParityCapabilities {
        UiParityCapabilities::from_feature_strings(self.features.clone())
    }

    /// True when the canonical feature identifier is declared.
    pub fn supports_str(&self, feature: &str) -> bool {
        self.to_parity().supports_feature_str(feature)
    }
}

/// Legacy six P2 platform aliases derived from the 35 canonical parity flags.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct IosP2PlatformCapabilities {
    pub media_library: bool,
    pub history_playlists_favorites_search: bool,
    pub themes_locale: bool,
    pub background_audio_mini_player: bool,
    pub media_session: bool,
    pub keyboard_pointer_shortcuts: bool,
}

impl From<UiP2PlatformCapabilities> for IosP2PlatformCapabilities {
    fn from(platform: UiP2PlatformCapabilities) -> Self {
        Self {
            media_library: platform.media_library,
            history_playlists_favorites_search: platform.history_playlists_favorites_search,
            themes_locale: platform.themes_locale,
            background_audio_mini_player: platform.background_audio_mini_player,
            media_session: platform.media_session,
            keyboard_pointer_shortcuts: platform.keyboard_pointer_shortcuts,
        }
    }
}

/// Fixed owner-approved exemption entry. `supported` is always coerced to
/// `false` on construction and even when parsing hostile/crafted JSON.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IosExemptionStatus {
    #[serde(default, deserialize_with = "deserialize_false")]
    pub supported: bool,
    pub reason: String,
    pub reason_key: String,
}

impl IosExemptionStatus {
    fn for_feature(feature: UiExemptFeature) -> Self {
        let key = UiWireNaming::SnakeCase.key("reason_key");
        debug_assert_eq!(key, "reason_key");
        Self {
            supported: false,
            reason: feature.reason().to_string(),
            reason_key: feature.reason_key().to_string(),
        }
    }
}

/// Always `false` for deny flags; any attempted `supported: true` claim on
/// input is ignored so exemptions can never be enabled.
fn deserialize_false<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let _ = <serde::de::IgnoredAny as Deserialize>::deserialize(deserializer)?;
    Ok(false)
}

/// Fixed three owner-approved mobile exemptions (never part of the 35 parity
/// features and never supported).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IosExemptions {
    pub glsl_shaders_mpv_filters: IosExemptionStatus,
    pub ytdlp_stream_resolution: IosExemptionStatus,
    pub ffmpeg_cli_dependent_features: IosExemptionStatus,
}

impl Default for IosExemptions {
    fn default() -> Self {
        Self::fixed()
    }
}

impl IosExemptions {
    /// Fixed deny flags for the three approved exemptions.
    pub fn fixed() -> Self {
        Self {
            glsl_shaders_mpv_filters: IosExemptionStatus::for_feature(
                UiExemptFeature::GlslShadersMpvFilters,
            ),
            ytdlp_stream_resolution: IosExemptionStatus::for_feature(
                UiExemptFeature::YtdlpStreamResolution,
            ),
            ffmpeg_cli_dependent_features: IosExemptionStatus::for_feature(
                UiExemptFeature::FfmpegCliDependentFeatures,
            ),
        }
    }
}

/// Derived additive capability wire objects emitted alongside the legacy iOS
/// flags and `playbackCapabilities`.
#[derive(Debug, Clone, PartialEq)]
pub struct IosCapabilityWire {
    pub ui_capabilities: IosUiCapabilities,
    pub parity_capabilities: IosParityCapabilities,
    pub p2_capabilities: IosP2PlatformCapabilities,
    pub exemptions: IosExemptions,
}

/// Build `uiCapabilities`, `parityCapabilities`, `p2Capabilities` and
/// `exemptions` from the shared playback projection plus the host-declared
/// P2/P3 parity features.
///
/// `UiMobileCapabilitiesWire::from_view` is used as the reference projection so
/// the T2 snapshot keys, canonical parity order and unknown string handling
/// stay aligned with the shared mobile-core contract.
pub fn build_capability_wire(
    playback: &PlaybackCapabilities,
    hwdec_modes: &[String],
    volume_max_percent: u32,
    speed_min: f64,
    speed_max: f64,
    implemented_parity: impl IntoIterator<Item = UiParityFeature>,
) -> IosCapabilityWire {
    let core = UiCapabilitySnapshot::from_parts(
        playback.features.iter().map(|feature| feature.as_str()),
        hwdec_modes.iter().map(String::as_str),
        0.0,
        f64::from(volume_max_percent),
        speed_min,
        speed_max,
        0,
    );
    let parity = UiParityCapabilities::from_features(implemented_parity);
    let view = UiP2P3CapabilityView::new(core, parity);
    let wire = UiMobileCapabilitiesWire::from_view(&view);
    IosCapabilityWire {
        ui_capabilities: IosUiCapabilities::from_wire(&wire),
        parity_capabilities: IosParityCapabilities {
            features: wire.parity_features.clone(),
        },
        p2_capabilities: IosP2PlatformCapabilities::from(view.legacy_p2_platform()),
        exemptions: IosExemptions::fixed(),
    }
}

/// Content (library/history/playlists/favorites/search) parity feature ids
/// implemented by the iOS P2 content bridge (`p2.rs` + Swift P2 screens).
pub const IOS_CONTENT_PARITY_FEATURES: [UiParityFeature; 6] = [
    UiParityFeature::LibraryScan,
    UiParityFeature::LibraryResume,
    UiParityFeature::History,
    UiParityFeature::Playlists,
    UiParityFeature::Favorites,
    UiParityFeature::Search,
];

/// Canonical parity feature ids emitted by the iOS P2 implementation.
pub const IOS_IMPLEMENTED_PARITY_FEATURES: [UiParityFeature; 11] = [
    UiParityFeature::SubtitleDiscovery,
    UiParityFeature::SubtitleBasicStyling,
    UiParityFeature::LibraryScan,
    UiParityFeature::LibraryResume,
    UiParityFeature::History,
    UiParityFeature::Playlists,
    UiParityFeature::Favorites,
    UiParityFeature::Search,
    UiParityFeature::Themes,
    UiParityFeature::Locale,
    UiParityFeature::Shortcuts,
];

/// Bridge action names required by the implemented content parity features.
/// `capability_honesty` cross-checks every action against the Rust
/// `BridgeAction` enum, the Swift `BridgeAction` decoder and the Swift
/// `AppModel` host wiring so a capability is never advertised without a host
/// handler.
pub const IOS_CONTENT_BRIDGE_ACTIONS: &[&str] = &[
    "add_library_folder",
    "remove_library_folder",
    "list_library_folders",
    "scan_library",
    "cancel_library_scan",
    "query_library",
    "missing_video_metadata",
    "update_probed_video_metadata",
    "global_search",
    "list_history",
    "recent_in_progress",
    "delete_history",
    "clear_history",
    "list_saved_playlists",
    "saved_playlist_items",
    "create_saved_playlist",
    "rename_saved_playlist",
    "delete_saved_playlist",
    "append_current_to_playlist",
    "remove_saved_playlist_item",
    "play_saved_playlist_track",
    "enqueue_saved_playlist",
    "save_queue_as_playlist",
    "import_m3u",
    "export_queue_m3u",
    "query_smart_playlist",
    "play_smart_playlist",
    "enqueue_smart_playlist",
    "list_custom_smart_playlists",
    "query_custom_smart_playlist",
    "preview_custom_smart_playlist",
    "create_custom_smart_playlist",
    "update_custom_smart_playlist",
    "delete_custom_smart_playlist",
    "play_custom_smart_playlist",
    "enqueue_custom_smart_playlist",
    "sort_queue",
    "reverse_queue",
    "deduplicate_queue",
    "toggle_current_favorite",
    "toggle_favorite",
    "remove_favorite",
    "list_favorites",
    "play_all_favorites",
];

/// All 35 canonical parity feature ids in `UiParityFeature::ALL` order (used
/// by tests and Swift fixtures).
pub fn all_parity_feature_ids() -> Vec<&'static str> {
    UiParityFeature::ALL
        .into_iter()
        .map(UiParityFeature::as_str)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn implemented_parity_features_are_ordered_and_wire_stable() {
        let ids: Vec<&str> = all_parity_feature_ids();
        assert_eq!(ids.len(), 35);
        assert_eq!(ids[0], "subtitle_discovery");
        assert_eq!(ids[34], "continue_watching");

        let capabilities = IosParityCapabilities::from_features(IOS_IMPLEMENTED_PARITY_FEATURES);
        let expected: Vec<&str> = UiParityFeature::ALL
            .into_iter()
            .filter(|feature| IOS_IMPLEMENTED_PARITY_FEATURES.contains(feature))
            .map(UiParityFeature::as_str)
            .collect();
        assert_eq!(capabilities.features, expected);
        assert!(!capabilities.supports_str("glsl_shaders_mpv_filters"));
    }

    #[test]
    fn exemptions_are_fixed_false_and_ignore_crafted_true() {
        let exemptions = IosExemptions::fixed();
        assert!(!exemptions.glsl_shaders_mpv_filters.supported);
        assert!(!exemptions.ytdlp_stream_resolution.supported);
        assert!(!exemptions.ffmpeg_cli_dependent_features.supported);
        assert!(
            exemptions
                .glsl_shaders_mpv_filters
                .reason_key
                .starts_with("mobile.exempt.")
        );

        let parsed: IosExemptionStatus = serde_json::from_str(
            r#"{"supported":true,"reason":"claim","reason_key":"mobile.exempt.x"}"#,
        )
        .unwrap();
        assert!(!parsed.supported);
        let parsed_exemptions: IosExemptions = serde_json::from_str(
            r#"{
                "glsl_shaders_mpv_filters":{"supported":true,"reason":"x","reason_key":"k"},
                "ytdlp_stream_resolution":{"supported":true,"reason":"x","reason_key":"k"},
                "ffmpeg_cli_dependent_features":{"supported":true,"reason":"x","reason_key":"k"}
            }"#,
        )
        .unwrap();
        assert!(!parsed_exemptions.glsl_shaders_mpv_filters.supported);
        assert!(!parsed_exemptions.ytdlp_stream_resolution.supported);
        assert!(!parsed_exemptions.ffmpeg_cli_dependent_features.supported);
    }
}
