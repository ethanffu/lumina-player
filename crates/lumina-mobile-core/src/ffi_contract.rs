//! Typed FFI wire DTOs/helpers for the Kotlin/Swift/ArkTS shell boundary.
//!
//! The existing Android JNI, iOS C ABI and HarmonyOS NAPI bridges remain owned
//! by Skiff, Sextant and Lantern. This module defines the shared additive wire
//! contract they project: a serde-free JSON DTO for capabilities
//! ([`UiMobileCapabilitiesWire`]), naming helpers ([`UiWireNaming`]) and a
//! deterministic encoder for explicit degradation decisions
//! ([`encode_degrade_decisions`]). The machine-readable schema lives in
//! `docs/mobile-p2p3-ffi-schema.json` and the prose contract in
//! `docs/mobile-p2p3-ffi-contract.md`.
//!
//! Canonical P2/P3 capability model:
//!
//! * `parityCapabilities: { "features": [...] }` carries the 35 snake_case
//!   [`crate::p2p3_capabilities::UiParityFeature`] identifiers mirrored from
//!   Compass's shared `ParityFeature` contract. This is the single canonical
//!   mobile P2/P3 flag set; unknown/future strings are preserved on parse.
//! * `p2Capabilities` is kept as a legacy additive convenience alias object
//!   derived from the 35 flags with the exact mapping on
//!   [`UiParityCapabilities::legacy_p2_platform`]. It is still accepted on
//!   input when `parityCapabilities` is absent so old payloads stay safe, and
//!   is emitted on output as derived aliases for old readers.
//! * `exemptions` carries the three separate owner-approved mobile deny flags
//!   (never part of the 35 parity features). Any `supported: true` claim on
//!   input is ignored and serialization always emits `supported: false` with
//!   the fixed owner-approved reason.
//!
//! Backward compatibility rules:
//!
//! * Missing optional fields (`parityCapabilities`, `p2Capabilities`,
//!   `exemptions`, `uiCapabilities`) parse to conservative defaults: empty
//!   snapshot features, default volume/speed bounds, revision `0`, and no
//!   parity features (all P2/P3 flags off/false).
//! * Known T2 feature strings are canonicalized; unknown/future T2 feature
//!   strings (from `uiCapabilities.features` or legacy `unknown_features`) are
//!   preserved in `UiCapabilitySnapshot::unknown_features`, and unknown/future
//!   parity feature strings are preserved in `UiParityCapabilities::unknown_features`
//!   instead of failing parsing.
//! * The existing `uiCapabilities` snapshot object is always serialized with
//!   fixed snake_case inner keys (`features`, `unknown_features`,
//!   `hwdec_modes`, `volume_min/max`, `speed_min/max`, `revision`) for every
//!   bridge, matching existing Android/OHOS payloads and the ArkTS `.d.ts`;
//!   input keys accept both canonical snake_case and camelCase aliases.
//! * [`UiWireNaming`] applies only to new additive objects (`p2Capabilities`,
//!   `exemptions`, degradation `reasonKey`); root object names stay fixed as
//!   `uiCapabilities`/`parityCapabilities`/`p2Capabilities`/`exemptions`.
//! * Canonical `parityCapabilities.features` always takes precedence when both
//!   it and legacy `p2Capabilities` are present.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::p2p3_capabilities::{
    UiDegradeDecision, UiExemptFeature, UiMobileShell, UiP2P3CapabilityView, UiParityCapabilities,
};
use crate::ui_capabilities::{
    MAX_SPEED, MAX_VOLUME, MIN_SPEED, MIN_VOLUME, UiCapabilitySnapshot, UiP2PlatformCapabilities,
};
use crate::wire_json::{JsonParseError, JsonValue};

/// Canonical snake_case wire keys for the legacy
/// `UiP2PlatformCapabilities` alias fields.
pub const P2_PLATFORM_WIRE_KEYS: [&str; 6] = [
    "media_library",
    "history_playlists_favorites_search",
    "themes_locale",
    "background_audio_mini_player",
    "media_session",
    "keyboard_pointer_shortcuts",
];

/// Canonical snake_case wire keys for the three fixed owner-approved
/// exemptions (separate from the 35 parity features).
pub const EXEMPTION_WIRE_KEYS: [&str; 3] = [
    "glsl_shaders_mpv_filters",
    "ytdlp_stream_resolution",
    "ffmpeg_cli_dependent_features",
];

/// Exact canonical snake_case wire keys for all 35 parity features, matching
/// `UiParityFeature::ALL` and Compass's shared `ParityFeature` identifiers.
pub const PARITY_FEATURE_WIRE_KEYS: [&str; 35] = [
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

/// Field-naming convention selected by a platform bridge for JSON keys.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum UiWireNaming {
    /// Canonical snake_case keys (for example `volume_min`), matching the Rust
    /// field names and the schema document.
    SnakeCase,
    /// camelCase keys (for example `volumeMin`), used by the Kotlin/JNI and
    /// ArkTS/NAPI bridges.
    CamelCase,
}

impl UiWireNaming {
    /// Convert a canonical snake_case key to this naming convention.
    pub fn key(self, canonical_snake: &str) -> String {
        match self {
            Self::SnakeCase => canonical_snake.to_string(),
            Self::CamelCase => to_camel_case(canonical_snake),
        }
    }
}

impl fmt::Display for UiWireNaming {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SnakeCase => formatter.write_str("snake_case"),
            Self::CamelCase => formatter.write_str("camel_case"),
        }
    }
}

impl FromStr for UiWireNaming {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "snake" | "snake_case" | "snakecase" => Ok(Self::SnakeCase),
            "camel" | "camel_case" | "camelcase" => Ok(Self::CamelCase),
            other => Err(format!("unknown wire naming '{other}'")),
        }
    }
}

/// Convert a canonical snake_case identifier to camelCase.
pub fn to_camel_case(canonical_snake: &str) -> String {
    let mut output = String::with_capacity(canonical_snake.len());
    let mut capitalize_next = false;
    for ch in canonical_snake.chars() {
        if ch == '_' {
            capitalize_next = true;
        } else if capitalize_next {
            output.push(ch.to_ascii_uppercase());
            capitalize_next = false;
        } else {
            output.push(ch);
        }
    }
    output
}

impl UiMobileShell {
    /// Preferred wire key naming for new additive objects emitted for this
    /// shell's bridge.
    ///
    /// Kotlin/JNI and ArkTS/NAPI use camelCase for new additive compound keys
    /// (`p2Capabilities`, `exemptions`, degradation `reasonKey`); Swift/C ABI
    /// uses canonical snake_case for those objects. The existing
    /// `uiCapabilities` snapshot object keeps fixed snake_case inner fields
    /// (`unknown_features`, `hwdec_modes`, `volume_min`, ...) for all bridges
    /// to match the existing Android/OHOS `UiCapabilitiesJson`/
    /// `UiCapabilityProjection` and ArkTS `.d.ts` shape; parsers still accept
    /// camelCase input aliases for tolerant decoding.
    pub const fn wire_naming(self) -> UiWireNaming {
        match self {
            Self::AndroidKotlin | Self::OhosArkTs => UiWireNaming::CamelCase,
            Self::IosSwift => UiWireNaming::SnakeCase,
        }
    }

    /// Stable bridge identifier for diagnostics/schema mapping.
    pub const fn bridge_id(self) -> &'static str {
        match self {
            Self::AndroidKotlin => "android_jni_kotlin",
            Self::IosSwift => "ios_c_abi_swift",
            Self::OhosArkTs => "ohos_napi_arkts",
        }
    }
}

/// Wire contract parse/validation error.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MobileWireError {
    /// English developer-facing explanation.
    pub message: String,
}

impl MobileWireError {
    /// Construct a wire error.
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for MobileWireError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for MobileWireError {}

impl From<JsonParseError> for MobileWireError {
    fn from(error: JsonParseError) -> Self {
        Self::new(error.to_string())
    }
}

/// Serde-free typed DTO for the additive mobile capability payload.
///
/// Represents the capability response fragment embedded additively in existing
/// bridge `capabilities`/`init`/`health` responses:
///
/// ```json
/// {
///   "uiCapabilities": {
///     "features": ["external_subtitles"],
///     "unknown_features": ["future_feature"],
///     "hwdec_modes": ["auto-safe", "off"],
///     "volume_min": 0.0,
///     "volume_max": 150.0,
///     "speed_min": 0.25,
///     "speed_max": 4.0,
///     "revision": 0
///   },
///   "parityCapabilities": {
///     "features": ["subtitle_discovery", "danmaku", "future_parity_feature"]
///   },
///   "p2Capabilities": {"media_library": false},
///   "exemptions": {
///     "glsl_shaders_mpv_filters": {"supported": false, "reason": "..."}
///   }
/// }
/// ```
///
/// `parityCapabilities.features` is the canonical 35-flag model (unknown/future
/// strings preserved). `p2Capabilities` is an emitted legacy alias derived from
/// those 35 flags, and is accepted as a fallback input only when
/// `parityCapabilities` is absent. Any missing object/field parses to
/// conservative defaults.
#[derive(Debug, Clone, PartialEq)]
pub struct UiMobileCapabilitiesWire {
    /// Raw T2 core feature identifiers from the `features` field (known
    /// snake_case strings plus any unknown/future strings supplied there).
    pub features: Vec<String>,
    /// Raw legacy/separate unknown T2 feature identifiers from
    /// `uiCapabilities.unknown_features`; merged into
    /// `UiCapabilitySnapshot::unknown_features` on decode and re-emitted
    /// separately to match existing Android/OHOS payloads.
    pub unknown_features: Vec<String>,
    /// Raw hardware-decoding mode identifiers parsed from the wire payload.
    /// Accepted canonical ids match [`crate::UiHwDecMode::as_str`] (`auto-safe`,
    /// `vaapi`, `nvdec`, `vulkan`, `videotoolbox`, `d3d11va`, `off`) plus core
    /// aliases; canonicalization happens in [`Self::to_view`] and encoding.
    pub hwdec_modes: Vec<String>,
    /// Minimum volume percentage.
    pub volume_min: f64,
    /// Maximum volume percentage.
    pub volume_max: f64,
    /// Minimum playback speed.
    pub speed_min: f64,
    /// Maximum playback speed.
    pub speed_max: f64,
    /// Backend capability revision.
    pub revision: u32,
    /// Raw canonical parity feature identifiers (known 35 snake_case plus
    /// preserved unknown/future strings).
    pub parity_features: Vec<String>,
}

impl Default for UiMobileCapabilitiesWire {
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
            parity_features: Vec::new(),
        }
    }
}

impl UiMobileCapabilitiesWire {
    /// Project a combined capability view into its canonical wire DTO.
    ///
    /// Known T2 features are emitted in `features`, preserved unknown/future
    /// T2 strings in `unknown_features`, and known/unknown parity features in
    /// `parity_features`; identifiers are always canonical snake_case.
    pub fn from_view(view: &UiP2P3CapabilityView) -> Self {
        let features = view
            .core
            .features
            .iter()
            .map(|feature| feature.as_str().to_string())
            .collect::<Vec<_>>();
        let unknown_features = view.core.unknown_features.clone();
        let mut parity_features = view
            .parity
            .features
            .iter()
            .map(|feature| feature.as_str().to_string())
            .collect::<Vec<_>>();
        parity_features.extend(view.parity.unknown_features.iter().cloned());
        Self {
            features,
            unknown_features,
            hwdec_modes: view
                .core
                .hwdec_modes
                .iter()
                .map(|mode| mode.as_str().to_string())
                .collect(),
            volume_min: view.core.volume_min,
            volume_max: view.core.volume_max,
            speed_min: view.core.speed_min,
            speed_max: view.core.speed_max,
            revision: view.core.revision,
            parity_features,
        }
    }

    /// Parse the canonical 35-filter parity capability model (known features
    /// canonicalized, unknown/future strings preserved).
    pub fn parity_capabilities(&self) -> UiParityCapabilities {
        UiParityCapabilities::from_feature_strings(self.parity_features.clone())
    }

    /// Legacy six P2 platform aliases derived from the canonical 35 parity
    /// flags.
    pub fn legacy_p2_platform(&self) -> UiP2PlatformCapabilities {
        self.parity_capabilities().legacy_p2_platform()
    }

    /// Parse into a sanitized combined capability view.
    ///
    /// T2/parity feature strings are parsed forward-compatibly (unknown strings
    /// are preserved), hwdec aliases (including the `d3d11va` family) are
    /// parsed while unknown mode strings are safely ignored, invalid numeric
    /// bounds are clamped/defaulted by [`UiCapabilitySnapshot::from_parts`], and all
    /// parity/P2/P3 flags default to off/false.
    pub fn to_view(&self) -> UiP2P3CapabilityView {
        let base = UiCapabilitySnapshot::from_parts(
            self.features.clone(),
            self.hwdec_modes.clone(),
            self.volume_min,
            self.volume_max,
            self.speed_min,
            self.speed_max,
            self.revision,
        );
        // Merge legacy/separate `unknown_features` entries into the snapshot's
        // preserved unknown list. `sanitized()` trims/deduplicates and drops
        // empty or now-known strings without promoting them to support.
        let mut unknown_features = base.unknown_features.clone();
        unknown_features.extend(self.unknown_features.iter().cloned());
        let core = UiCapabilitySnapshot {
            unknown_features,
            ..base
        }
        .sanitized();
        let parity = self.parity_capabilities();
        UiP2P3CapabilityView::from_snapshot(&core, parity)
    }

    /// Parse a JSON capability payload string.
    pub fn from_json_str(input: &str) -> Result<Self, MobileWireError> {
        let value = JsonValue::parse(input)?;
        Self::from_json_value(&value)
    }

    /// Parse a JSON capability payload value.
    fn from_json_value(value: &JsonValue) -> Result<Self, MobileWireError> {
        let root = value
            .as_object()
            .ok_or_else(|| MobileWireError::new("capability payload must be a JSON object"))?;

        // Existing `uiCapabilities` object when present; otherwise accept
        // snapshot fields at the root for tolerant legacy parsing.
        let ui_object = match get_first(root, &["uiCapabilities", "ui_capabilities"]) {
            Some(JsonValue::Object(map)) => map,
            Some(JsonValue::Null) => root,
            Some(_) => {
                return Err(MobileWireError::new(
                    "uiCapabilities must be a JSON object when present",
                ));
            }
            None => root,
        };

        let features = parse_string_array(ui_object, "features", "uiCapabilities.features")?;
        let unknown_features = parse_string_array(
            ui_object,
            "unknown_features",
            "uiCapabilities.unknown_features",
        )?;
        let hwdec_modes = parse_hwdec_modes(ui_object)?;
        let volume_min = parse_f64_field(ui_object, "volume_min", MIN_VOLUME, "uiCapabilities")?;
        let volume_max = parse_f64_field(ui_object, "volume_max", MAX_VOLUME, "uiCapabilities")?;
        let speed_min = parse_f64_field(ui_object, "speed_min", MIN_SPEED, "uiCapabilities")?;
        let speed_max = parse_f64_field(ui_object, "speed_max", MAX_SPEED, "uiCapabilities")?;
        let revision = parse_u32_field(ui_object, "revision", 0, "uiCapabilities")?;

        let parity_features = parse_parity_features(root, ui_object)?;

        // `exemptions` (when present) is intentionally not read into any
        // settable state: exemptions are fixed unsupported in the view and
        // serialization always re-emits `supported: false`.
        Ok(Self {
            features,
            unknown_features,
            hwdec_modes,
            volume_min,
            volume_max,
            speed_min,
            speed_max,
            revision,
            parity_features,
        })
    }

    /// Serialize to a JSON value using the selected field naming convention.
    fn to_json_value(&self, naming: UiWireNaming) -> JsonValue {
        let normalized_view = self.to_view();
        let normalized = Self::from_view(&normalized_view);

        // Keep the existing bridge `uiCapabilities` snapshot shape fixed as
        // snake_case for every bridge (`features`, `unknown_features`,
        // `hwdec_modes`, `volume_min/max`, `speed_min/max`, `revision`).
        let ui_object = JsonValue::object([
            (
                "features".to_string(),
                JsonValue::array(
                    normalized
                        .features
                        .into_iter()
                        .map(JsonValue::string)
                        .collect(),
                ),
            ),
            (
                "unknown_features".to_string(),
                JsonValue::array(
                    normalized
                        .unknown_features
                        .into_iter()
                        .map(JsonValue::string)
                        .collect(),
                ),
            ),
            (
                "hwdec_modes".to_string(),
                JsonValue::array(
                    normalized
                        .hwdec_modes
                        .into_iter()
                        .map(JsonValue::string)
                        .collect(),
                ),
            ),
            (
                "volume_min".to_string(),
                JsonValue::number(normalized.volume_min),
            ),
            (
                "volume_max".to_string(),
                JsonValue::number(normalized.volume_max),
            ),
            (
                "speed_min".to_string(),
                JsonValue::number(normalized.speed_min),
            ),
            (
                "speed_max".to_string(),
                JsonValue::number(normalized.speed_max),
            ),
            (
                "revision".to_string(),
                JsonValue::number(normalized.revision),
            ),
        ]);

        let parity_object = JsonValue::object([(
            "features".to_string(),
            JsonValue::array(
                normalized
                    .parity_features
                    .into_iter()
                    .map(JsonValue::string)
                    .collect(),
            ),
        )]);

        let p2_platform = normalized_view.legacy_p2_platform();
        let p2_object = JsonValue::object([
            (
                naming.key("media_library"),
                JsonValue::boolean(p2_platform.media_library),
            ),
            (
                naming.key("history_playlists_favorites_search"),
                JsonValue::boolean(p2_platform.history_playlists_favorites_search),
            ),
            (
                naming.key("themes_locale"),
                JsonValue::boolean(p2_platform.themes_locale),
            ),
            (
                naming.key("background_audio_mini_player"),
                JsonValue::boolean(p2_platform.background_audio_mini_player),
            ),
            (
                naming.key("media_session"),
                JsonValue::boolean(p2_platform.media_session),
            ),
            (
                naming.key("keyboard_pointer_shortcuts"),
                JsonValue::boolean(p2_platform.keyboard_pointer_shortcuts),
            ),
        ]);

        let exemptions = JsonValue::object(UiExemptFeature::ALL.into_iter().map(|feature| {
            (
                naming.key(feature.as_str()),
                JsonValue::object([
                    ("supported".to_string(), JsonValue::boolean(false)),
                    ("reason".to_string(), JsonValue::string(feature.reason())),
                    (
                        naming.key("reason_key"),
                        JsonValue::string(feature.reason_key()),
                    ),
                ]),
            )
        }));

        JsonValue::object([
            ("uiCapabilities".to_string(), ui_object),
            ("parityCapabilities".to_string(), parity_object),
            ("p2Capabilities".to_string(), p2_object),
            ("exemptions".to_string(), exemptions),
        ])
    }

    /// Serialize a compact JSON capability payload string.
    pub fn to_json_string(&self, naming: UiWireNaming) -> String {
        self.to_json_value(naming).to_compact_string()
    }
}

/// Encode explicit per-group degradation decisions as a JSON array string.
///
/// Shape per element: `{shell, group, supported, action?, reason?,
/// reasonKey?, exemption?}` with both snake_case and camelCase key naming
/// selected by `naming`. Degraded entries always carry a non-null `action`
/// (`disable`/`hide`/`explain`), `reason`, `reasonKey` and — for owner-approved
/// exemptions — `exemption`.
pub fn encode_degrade_decisions(decisions: &[UiDegradeDecision], naming: UiWireNaming) -> String {
    let values = decisions
        .iter()
        .map(|decision| {
            let mut entries = vec![
                (
                    "shell".to_string(),
                    JsonValue::string(decision.shell.as_str()),
                ),
                (
                    "group".to_string(),
                    JsonValue::string(decision.group.as_str()),
                ),
                (
                    "supported".to_string(),
                    JsonValue::boolean(decision.is_supported()),
                ),
            ];
            let action = decision
                .action()
                .map(|action| JsonValue::string(action.as_str()))
                .unwrap_or(JsonValue::Null);
            entries.push((naming.key("action"), action));
            let reason = decision
                .reason()
                .map(JsonValue::string)
                .unwrap_or(JsonValue::Null);
            entries.push((naming.key("reason"), reason));
            let reason_key = decision
                .reason_key()
                .map(JsonValue::string)
                .unwrap_or(JsonValue::Null);
            entries.push((naming.key("reason_key"), reason_key));
            let exemption = decision
                .exemption()
                .map(|feature| JsonValue::string(feature.as_str()))
                .unwrap_or(JsonValue::Null);
            entries.push((naming.key("exemption"), exemption));
            JsonValue::object(entries)
        })
        .collect();
    JsonValue::array(values).to_compact_string()
}

/// Decode a JSON capability payload directly into a sanitized combined view.
pub fn decode_capability_payload(input: &str) -> Result<UiP2P3CapabilityView, MobileWireError> {
    UiMobileCapabilitiesWire::from_json_str(input).map(|wire| wire.to_view())
}

fn get_first<'a>(map: &'a BTreeMap<String, JsonValue>, keys: &[&str]) -> Option<&'a JsonValue> {
    keys.iter().find_map(|key| map.get(*key))
}

fn get_canonical<'a>(
    map: &'a BTreeMap<String, JsonValue>,
    canonical_snake: &str,
) -> Option<&'a JsonValue> {
    if let Some(value) = map.get(canonical_snake) {
        return Some(value);
    }
    let camel = to_camel_case(canonical_snake);
    map.get(&camel)
}

fn find_object<'a>(
    root: &'a BTreeMap<String, JsonValue>,
    ui_object: &'a BTreeMap<String, JsonValue>,
    keys: &[&str],
) -> Result<Option<&'a BTreeMap<String, JsonValue>>, MobileWireError> {
    for map in [root, ui_object] {
        match get_first(map, keys) {
            Some(JsonValue::Object(section)) => return Ok(Some(section)),
            Some(JsonValue::Null) => return Ok(None),
            Some(_) => {
                return Err(MobileWireError::new(format!(
                    "{} must be a JSON object when present",
                    keys[0]
                )));
            }
            None => {}
        }
    }
    Ok(None)
}

fn parse_parity_features(
    root: &BTreeMap<String, JsonValue>,
    ui_object: &BTreeMap<String, JsonValue>,
) -> Result<Vec<String>, MobileWireError> {
    if let Some(section) = find_object(
        root,
        ui_object,
        &["parityCapabilities", "parity_capabilities"],
    )? {
        return match get_canonical(section, "features") {
            None | Some(JsonValue::Null) => Ok(Vec::new()),
            Some(JsonValue::Array(_)) => parse_array_of_strings(
                get_canonical(section, "features").expect("checked above"),
                "parityCapabilities.features",
            ),
            Some(_) => Err(MobileWireError::new(
                "parityCapabilities.features must be an array of strings",
            )),
        };
    }

    // Tolerant direct-array alias for bridges that emit parity features at the
    // top level without wrapping them in a `parityCapabilities` object.
    for map in [root, ui_object] {
        if let Some(value) = get_first(map, &["parityFeatures", "parity_features"]) {
            return match value {
                JsonValue::Null => Ok(Vec::new()),
                JsonValue::Array(_) => parse_array_of_strings(value, "parityFeatures"),
                _ => Err(MobileWireError::new(
                    "parityFeatures must be an array of strings",
                )),
            };
        }
    }

    // Legacy P2 payload fallback: map the six `p2Capabilities` booleans back to
    // canonical parity features so old hosts remain safe. Canonical
    // `parityCapabilities` above always takes precedence when present.
    if let Some(legacy) = find_object(root, ui_object, &["p2Capabilities", "p2_capabilities"])? {
        let p2_platform = parse_p2_platform(legacy)?;
        let parity = UiParityCapabilities::from_legacy_p2_platform(p2_platform);
        return Ok(parity
            .features
            .into_iter()
            .map(|feature| feature.as_str().to_string())
            .collect());
    }

    Ok(Vec::new())
}

fn parse_hwdec_modes(map: &BTreeMap<String, JsonValue>) -> Result<Vec<String>, MobileWireError> {
    if let Some(value) = get_canonical(map, "hwdec") {
        return match value {
            JsonValue::Null => Ok(Vec::new()),
            JsonValue::Array(_) => parse_array_of_strings(value, "uiCapabilities.hwdec"),
            JsonValue::Object(inner) => match get_canonical(inner, "modes") {
                None | Some(JsonValue::Null) => Ok(Vec::new()),
                Some(JsonValue::Array(_)) => parse_array_of_strings(
                    get_canonical(inner, "modes").expect("checked above"),
                    "uiCapabilities.hwdec.modes",
                ),
                Some(_) => Err(MobileWireError::new(
                    "uiCapabilities.hwdec.modes must be an array of strings",
                )),
            },
            _ => Err(MobileWireError::new(
                "uiCapabilities.hwdec must be an object or array when present",
            )),
        };
    }
    if let Some(value) = get_canonical(map, "hwdec_modes") {
        return match value {
            JsonValue::Null => Ok(Vec::new()),
            JsonValue::Array(_) => parse_array_of_strings(value, "uiCapabilities.hwdec_modes"),
            _ => Err(MobileWireError::new(
                "uiCapabilities.hwdecModes must be an array of strings",
            )),
        };
    }
    Ok(Vec::new())
}

fn parse_string_array(
    map: &BTreeMap<String, JsonValue>,
    canonical_key: &str,
    context: &str,
) -> Result<Vec<String>, MobileWireError> {
    match get_canonical(map, canonical_key) {
        None | Some(JsonValue::Null) => Ok(Vec::new()),
        Some(JsonValue::Array(_)) => parse_array_of_strings(
            get_canonical(map, canonical_key).expect("checked above"),
            context,
        ),
        Some(_) => Err(MobileWireError::new(format!(
            "{context} must be an array of strings"
        ))),
    }
}

fn parse_array_of_strings(
    value: &JsonValue,
    context: &str,
) -> Result<Vec<String>, MobileWireError> {
    let array = value
        .as_array()
        .ok_or_else(|| MobileWireError::new(format!("{context} must be an array of strings")))?;
    let mut output = Vec::with_capacity(array.len());
    for item in array {
        let string = item
            .as_str()
            .ok_or_else(|| MobileWireError::new(format!("{context} must contain only strings")))?;
        output.push(string.to_string());
    }
    Ok(output)
}

fn parse_f64_field(
    map: &BTreeMap<String, JsonValue>,
    canonical_key: &str,
    default: f64,
    context: &str,
) -> Result<f64, MobileWireError> {
    match get_canonical(map, canonical_key) {
        None | Some(JsonValue::Null) => Ok(default),
        Some(JsonValue::Number(_)) => get_canonical(map, canonical_key)
            .and_then(JsonValue::as_f64)
            .ok_or_else(|| {
                MobileWireError::new(format!(
                    "{context}.{} must be a JSON number",
                    to_camel_case(canonical_key)
                ))
            }),
        Some(_) => Err(MobileWireError::new(format!(
            "{context}.{} must be a JSON number",
            to_camel_case(canonical_key)
        ))),
    }
}

fn parse_u32_field(
    map: &BTreeMap<String, JsonValue>,
    canonical_key: &str,
    default: u32,
    context: &str,
) -> Result<u32, MobileWireError> {
    match get_canonical(map, canonical_key) {
        None | Some(JsonValue::Null) => Ok(default),
        Some(JsonValue::Number(_)) => get_canonical(map, canonical_key)
            .and_then(JsonValue::as_u32)
            .ok_or_else(|| {
                MobileWireError::new(format!(
                    "{context}.{} must be a non-negative 32-bit integer",
                    to_camel_case(canonical_key)
                ))
            }),
        Some(_) => Err(MobileWireError::new(format!(
            "{context}.{} must be a non-negative 32-bit integer",
            to_camel_case(canonical_key)
        ))),
    }
}

fn parse_bool_field(
    map: &BTreeMap<String, JsonValue>,
    canonical_key: &str,
    context: &str,
) -> Result<bool, MobileWireError> {
    match get_canonical(map, canonical_key) {
        None | Some(JsonValue::Null) => Ok(false),
        Some(JsonValue::Bool(value)) => Ok(*value),
        Some(_) => Err(MobileWireError::new(format!(
            "{context}.{} must be a JSON boolean",
            to_camel_case(canonical_key)
        ))),
    }
}

fn parse_p2_platform(
    map: &BTreeMap<String, JsonValue>,
) -> Result<UiP2PlatformCapabilities, MobileWireError> {
    let context = "p2Capabilities";
    Ok(UiP2PlatformCapabilities {
        media_library: parse_bool_field(map, P2_PLATFORM_WIRE_KEYS[0], context)?,
        history_playlists_favorites_search: parse_bool_field(
            map,
            P2_PLATFORM_WIRE_KEYS[1],
            context,
        )?,
        themes_locale: parse_bool_field(map, P2_PLATFORM_WIRE_KEYS[2], context)?,
        background_audio_mini_player: parse_bool_field(map, P2_PLATFORM_WIRE_KEYS[3], context)?,
        media_session: parse_bool_field(map, P2_PLATFORM_WIRE_KEYS[4], context)?,
        keyboard_pointer_shortcuts: parse_bool_field(map, P2_PLATFORM_WIRE_KEYS[5], context)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::p2p3_capabilities::{
        UiDegradeAction, UiDegradePolicy, UiMobileFeatureGroup, UiParityFeature,
    };
    use crate::ui_capabilities::{UiFeature, UiHwDecMode};

    #[test]
    fn wire_naming_and_parity_feature_key_table_match_mirror() {
        assert_eq!(to_camel_case("media_library"), "mediaLibrary");
        assert_eq!(to_camel_case("p2_capabilities"), "p2Capabilities");
        assert_eq!(to_camel_case("reason_key"), "reasonKey");
        assert_eq!(to_camel_case("plain"), "plain");
        assert_eq!(
            UiWireNaming::SnakeCase.key("volume_min"),
            "volume_min".to_string()
        );
        assert_eq!(
            UiWireNaming::CamelCase.key("volume_min"),
            "volumeMin".to_string()
        );
        assert_eq!(
            "snake_case".parse::<UiWireNaming>().unwrap(),
            UiWireNaming::SnakeCase
        );
        assert_eq!(
            "CAMEL".parse::<UiWireNaming>().unwrap(),
            UiWireNaming::CamelCase
        );
        assert_eq!(UiWireNaming::CamelCase.to_string(), "camel_case");
        assert!("kebab".parse::<UiWireNaming>().is_err());

        assert_eq!(
            UiMobileShell::AndroidKotlin.wire_naming(),
            UiWireNaming::CamelCase
        );
        assert_eq!(
            UiMobileShell::OhosArkTs.wire_naming(),
            UiWireNaming::CamelCase
        );
        assert_eq!(
            UiMobileShell::IosSwift.wire_naming(),
            UiWireNaming::SnakeCase
        );
        assert_eq!(
            UiMobileShell::AndroidKotlin.bridge_id(),
            "android_jni_kotlin"
        );
        assert_eq!(UiMobileShell::IosSwift.bridge_id(), "ios_c_abi_swift");
        assert_eq!(UiMobileShell::OhosArkTs.bridge_id(), "ohos_napi_arkts");

        let actual = UiParityFeature::ALL
            .iter()
            .map(|feature| feature.as_str())
            .collect::<Vec<_>>();
        assert_eq!(PARITY_FEATURE_WIRE_KEYS.as_slice(), actual.as_slice());
        // Exemptions are separate deny flags and never part of the 35.
        for key in EXEMPTION_WIRE_KEYS {
            assert!(!PARITY_FEATURE_WIRE_KEYS.contains(&key));
        }
    }

    #[test]
    fn old_payload_without_new_fields_parses_to_conservative_defaults() {
        let empty = UiMobileCapabilitiesWire::from_json_str("{}").unwrap();
        assert_eq!(empty, UiMobileCapabilitiesWire::default());
        assert_eq!(empty.volume_min, MIN_VOLUME);
        assert_eq!(empty.volume_max, MAX_VOLUME);
        assert_eq!(empty.speed_min, MIN_SPEED);
        assert_eq!(empty.speed_max, MAX_SPEED);
        assert_eq!(empty.revision, 0);
        assert!(empty.parity_features.is_empty());
        assert_eq!(
            empty.legacy_p2_platform(),
            UiP2PlatformCapabilities::default()
        );

        let empty_view = empty.to_view();
        assert_eq!(empty_view, UiP2P3CapabilityView::default());
        assert!(empty_view.supported_groups().is_empty());
        assert!(empty_view.parity.features.is_empty());

        // Old P2-era payload with only p2Capabilities remains readable and maps
        // back to the same six derived legacy aliases; no new P3 flags turn on.
        let legacy_p2 = r#"{
            "p2Capabilities": {
                "mediaLibrary": true,
                "themesLocale": true
            }
        }"#;
        let parsed = UiMobileCapabilitiesWire::from_json_str(legacy_p2).unwrap();
        let expected_legacy = UiP2PlatformCapabilities {
            media_library: true,
            themes_locale: true,
            ..UiP2PlatformCapabilities::default()
        };
        assert_eq!(parsed.legacy_p2_platform(), expected_legacy);
        assert_eq!(
            parsed.parity_capabilities().features,
            vec![
                UiParityFeature::LibraryScan,
                UiParityFeature::LibraryResume,
                UiParityFeature::Themes,
                UiParityFeature::Locale,
            ]
        );
        let view = parsed.to_view();
        assert_eq!(view.legacy_p2_platform(), expected_legacy);
        assert!(view.supports_group(UiMobileFeatureGroup::MediaLibrary));
        assert!(view.supports_group(UiMobileFeatureGroup::ThemesLocale));
        assert_eq!(
            view.supported_groups(),
            vec![
                UiMobileFeatureGroup::MediaLibrary,
                UiMobileFeatureGroup::ThemesLocale,
            ]
        );
        assert_eq!(
            view.p2_view(),
            UiCapabilitySnapshot::default().p2_view(expected_legacy)
        );

        // Old snapshot payload with features at root (tolerant legacy shape)
        // also parses.
        let legacy_root = r#"{
            "features": ["external_subtitles", "future_old_feature"],
            "revision": 7
        }"#;
        let parsed_root = UiMobileCapabilitiesWire::from_json_str(legacy_root).unwrap();
        assert_eq!(parsed_root.revision, 7);
        assert!(
            parsed_root
                .features
                .iter()
                .any(|feature| feature == "future_old_feature")
        );
        let view = parsed_root.to_view();
        assert!(view.core.declares_feature("future_old_feature"));
        assert!(view.core.supports_feature(UiFeature::ExternalSubtitles));
    }

    #[test]
    fn canonical_parity_features_take_precedence_over_legacy_p2_aliases() {
        let payload = r#"{
            "parityCapabilities": {"features": ["danmaku"]},
            "p2Capabilities": {"mediaLibrary": true}
        }"#;
        let wire = UiMobileCapabilitiesWire::from_json_str(payload).unwrap();
        assert_eq!(
            wire.parity_capabilities().features,
            vec![UiParityFeature::Danmaku]
        );
        let view = wire.to_view();
        assert!(view.supports_group(UiMobileFeatureGroup::Danmaku));
        assert!(!view.supports_group(UiMobileFeatureGroup::MediaLibrary));
        assert_eq!(
            view.legacy_p2_platform(),
            UiP2PlatformCapabilities::default()
        );
        let serialized = wire.to_json_string(UiWireNaming::CamelCase);
        assert!(serialized.contains("\"parityCapabilities\""));
        assert!(serialized.contains("\"danmaku\""));
        // Derived legacy alias emitted from the canonical parity list.
        assert!(serialized.contains("\"mediaLibrary\":false"));
    }

    #[test]
    fn unknown_feature_strings_are_preserved_on_both_feature_lists_and_roundtrip() {
        let payload = r#"{
            "uiCapabilities": {
                "features": ["subtitle_style", "external_subtitles", "future_p3_feature", "  "],
                "hwdec": {"modes": ["videotoolbox-copy", "unknown-mode", "off"]},
                "volume_min": 10,
                "volume_max": 100,
                "speed_min": 0.5,
                "speed_max": 2.0,
                "revision": 3
            },
            "parityCapabilities": {
                "features": ["danmaku", "future_parity_feature", "future_parity_feature"]
            }
        }"#;
        let wire = UiMobileCapabilitiesWire::from_json_str(payload).unwrap();
        assert_eq!(
            wire.hwdec_modes,
            vec![
                "videotoolbox-copy".to_string(),
                "unknown-mode".to_string(),
                "off".to_string()
            ]
        );
        let view = wire.to_view();
        assert_eq!(
            view.core.unknown_features,
            vec!["future_p3_feature".to_string()]
        );
        assert!(view.core.has_unknown_features());
        assert!(view.core.declares_feature("future_p3_feature"));
        assert!(view.core.supports_feature(UiFeature::SubtitleStyle));
        assert!(
            !view
                .core
                .supports_feature(UiFeature::SubtitleTrackSelection)
        );
        assert!(view.core.supports_hwdec_mode(UiHwDecMode::VideoToolbox));
        assert!(view.core.supports_hwdec_mode(UiHwDecMode::Off));
        assert!(!view.core.supports_hwdec_mode(UiHwDecMode::VaApi));
        assert_eq!(view.core.revision, 3);
        assert_eq!(view.core.volume_min, 10.0);
        assert_eq!(view.core.volume_max, 100.0);
        assert_eq!(view.core.speed_min, 0.5);
        assert_eq!(view.core.speed_max, 2.0);
        assert_eq!(
            view.parity.unknown_features,
            vec!["future_parity_feature".to_string()]
        );
        assert!(view.parity.declares_feature("future_parity_feature"));
        assert!(view.supports_group(UiMobileFeatureGroup::Danmaku));

        let roundtrip_json =
            UiMobileCapabilitiesWire::from_view(&view).to_json_string(UiWireNaming::SnakeCase);
        let reparsed = UiMobileCapabilitiesWire::from_json_str(&roundtrip_json).unwrap();
        let reparsed_view = reparsed.to_view();
        assert_eq!(reparsed_view, view);
        assert_eq!(
            reparsed_view.core.unknown_features,
            vec!["future_p3_feature".to_string()]
        );
        assert_eq!(
            reparsed_view.parity.unknown_features,
            vec!["future_parity_feature".to_string()]
        );
        assert!(roundtrip_json.contains("future_p3_feature"));
        assert!(roundtrip_json.contains("future_parity_feature"));
        assert!(roundtrip_json.contains("volume_min"));
        assert!(roundtrip_json.contains("videotoolbox"));
    }

    #[test]
    fn wire_hwdec_modes_include_d3d11va_aliases_and_stay_backward_compatible() {
        let schema_text = include_str!("../docs/mobile-p2p3-ffi-schema.json");
        let schema = JsonValue::parse(schema_text).expect("schema must be valid JSON");
        let defs = schema
            .as_object()
            .unwrap()
            .get("$defs")
            .unwrap()
            .as_object()
            .unwrap();
        let mut canonical_modes_it = UiHwDecMode::ALL.iter().map(|mode| mode.as_str());
        assert_eq!(
            canonical_modes_it.by_ref().collect::<Vec<_>>(),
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
        let modes_items = defs
            .get("UiCapabilitySnapshot")
            .unwrap()
            .as_object()
            .unwrap()
            .get("properties")
            .unwrap()
            .as_object()
            .unwrap()
            .get("hwdec_modes")
            .unwrap()
            .as_object()
            .unwrap()
            .get("items")
            .unwrap()
            .as_object()
            .unwrap();
        let schema_examples = modes_items
            .get("examples")
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|value| value.as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            schema_examples,
            UiHwDecMode::ALL.map(|mode| mode.as_str()).to_vec()
        );
        assert!(schema_text.contains("d3d11va"));

        let payload = r#"{
            "uiCapabilities": {
                "features": ["external_subtitles"],
                "hwdec_modes": [
                    "off",
                    "D3D11VA_COPY",
                    "d3d11",
                    "auto-safe",
                    "unknown-mode"
                ],
                "volume_min": 0,
                "volume_max": 150,
                "speed_min": 0.25,
                "speed_max": 4.0,
                "revision": 1
            }
        }"#;
        let wire = UiMobileCapabilitiesWire::from_json_str(payload).unwrap();
        assert!(wire.hwdec_modes.iter().any(|mode| mode == "D3D11VA_COPY"));
        let view = wire.to_view();
        assert_eq!(
            view.core.hwdec_modes,
            vec![
                UiHwDecMode::AutoSafe,
                UiHwDecMode::D3d11va,
                UiHwDecMode::Off,
            ]
        );
        assert!(view.core.supports_hwdec_mode(UiHwDecMode::D3d11va));
        assert!(!view.core.supports_hwdec_mode(UiHwDecMode::VaApi));
        assert_eq!(
            view.core.resolve_hwdec_mode(UiHwDecMode::VaApi),
            UiHwDecMode::AutoSafe
        );

        let normalized = UiMobileCapabilitiesWire::from_view(&view);
        assert_eq!(
            normalized.hwdec_modes,
            vec![
                "auto-safe".to_string(),
                "d3d11va".to_string(),
                "off".to_string()
            ]
        );
        for naming in [UiWireNaming::SnakeCase, UiWireNaming::CamelCase] {
            let json_text = wire.to_json_string(naming);
            // Existing `uiCapabilities` keys stay snake_case for every bridge.
            assert!(json_text.contains("\"hwdec_modes\":[\"auto-safe\",\"d3d11va\",\"off\"]"));
            assert!(!json_text.contains("unknown-mode"));
            let reparsed = UiMobileCapabilitiesWire::from_json_str(&json_text).unwrap();
            assert_eq!(reparsed.to_view(), view);
        }

        // Old six-mode payload without D3d11va keeps parsing to the same modes
        // and remains compatible with existing readers/encoders.
        let legacy_payload = r#"{
            "uiCapabilities": {
                "hwdec_modes": ["auto-safe", "videotoolbox", "off"]
            }
        }"#;
        let legacy_wire = UiMobileCapabilitiesWire::from_json_str(legacy_payload).unwrap();
        let legacy_view = legacy_wire.to_view();
        assert_eq!(
            legacy_view.core.hwdec_modes,
            vec![
                UiHwDecMode::AutoSafe,
                UiHwDecMode::VideoToolbox,
                UiHwDecMode::Off,
            ]
        );
        assert!(!legacy_view.core.supports_hwdec_mode(UiHwDecMode::D3d11va));
        let legacy_json = legacy_wire.to_json_string(UiWireNaming::SnakeCase);
        assert!(legacy_json.contains("\"hwdec_modes\":[\"auto-safe\",\"videotoolbox\",\"off\"]"));
        assert!(!legacy_json.contains("d3d11va"));

        // Malformed hwdec wire values still return structured errors safely.
        assert!(
            UiMobileCapabilitiesWire::from_json_str(
                r#"{"uiCapabilities": {"hwdec_modes": "d3d11va"}}"#
            )
            .is_err()
        );
        assert!(
            UiMobileCapabilitiesWire::from_json_str(
                r#"{"uiCapabilities": {"hwdec_modes": [123]}}"#
            )
            .is_err()
        );
    }

    #[test]
    fn legacy_unknown_features_and_camel_aliases_are_merged_and_preserved() {
        let payload = r#"{
            "uiCapabilities": {
                "features": ["local_path_source", "future_inline"],
                "unknown_features": [
                    "future_legacy",
                    "  ",
                    "future_inline",
                    "local_path_source"
                ],
                "hwdec_modes": ["auto-safe", "off"],
                "volume_min": 0,
                "volume_max": 100,
                "speed_min": 0.5,
                "speed_max": 2.0,
                "revision": 5
            }
        }"#;
        let wire = UiMobileCapabilitiesWire::from_json_str(payload).unwrap();
        assert_eq!(
            wire.unknown_features,
            vec![
                "future_legacy".to_string(),
                "  ".to_string(),
                "future_inline".to_string(),
                "local_path_source".to_string()
            ]
        );
        let view = wire.to_view();
        assert!(view.core.supports_feature(UiFeature::LocalPathSource));
        assert_eq!(
            view.core.unknown_features,
            vec!["future_inline".to_string(), "future_legacy".to_string()]
        );
        assert!(view.core.declares_feature("future_inline"));
        assert!(view.core.declares_feature("future_legacy"));
        assert_eq!(view.core.revision, 5);

        // Known-looking strings placed only in legacy `unknown_features` are
        // dropped by sanitization instead of being promoted to support.
        let not_promoted = UiMobileCapabilitiesWire::from_json_str(
            r#"{
                "uiCapabilities": {
                    "features": [],
                    "unknown_features": ["local_path_source", "future_unknown"]
                }
            }"#,
        )
        .unwrap();
        let not_promoted_view = not_promoted.to_view();
        assert!(
            !not_promoted_view
                .core
                .supports_feature(UiFeature::LocalPathSource)
        );
        assert_eq!(
            not_promoted_view.core.unknown_features,
            vec!["future_unknown".to_string()]
        );

        // camelCase legacy input aliases are accepted and normalized to the
        // fixed snake_case `uiCapabilities` output shape.
        let camel_input = r#"{
            "uiCapabilities": {
                "features": [],
                "unknownFeatures": ["camel_future"],
                "hwdecModes": ["off"],
                "volumeMin": 1,
                "volumeMax": 2,
                "speedMin": 0.5,
                "speedMax": 2,
                "revision": 4
            }
        }"#;
        let camel_wire = UiMobileCapabilitiesWire::from_json_str(camel_input).unwrap();
        let camel_view = camel_wire.to_view();
        assert_eq!(
            camel_view.core.unknown_features,
            vec!["camel_future".to_string()]
        );
        assert!(camel_view.core.supports_hwdec_mode(UiHwDecMode::Off));
        assert_eq!(camel_view.core.volume_min, 1.0);
        assert_eq!(camel_view.core.volume_max, 2.0);
        assert_eq!(camel_view.core.revision, 4);
        let serialized = camel_wire.to_json_string(UiWireNaming::CamelCase);
        assert!(serialized.contains("\"unknown_features\":[\"camel_future\"]"));
        assert!(serialized.contains("\"hwdec_modes\":[\"off\"]"));
        assert!(!serialized.contains("unknownFeatures"));
        assert!(!serialized.contains("hwdecModes"));
    }

    #[test]
    fn malformed_unicode_escapes_return_errors_without_panicking() {
        // Regression: `\u` followed by multi-byte UTF-8 used to slice `str` by
        // byte offset and panic inside parse_hex_quad.
        let trigger = "\"\\u你你好\"";
        assert!(UiMobileCapabilitiesWire::from_json_str(trigger).is_err());
        assert!(decode_capability_payload(trigger).is_err());
        for bad in [
            "\"\\u12你\"",
            "\"\\u12g4\"",
            "\"\\u12\"",
            "\"\\ud800你\"",
            "\"\\ud800\\u你你好\"",
            "\"\\u你\\u你\"",
        ] {
            assert!(
                UiMobileCapabilitiesWire::from_json_str(bad).is_err(),
                "expected wire error for malformed escape {bad:?}"
            );
        }
    }

    #[test]
    fn parity_p2_and_core_fields_parse_camel_and_snake_and_roundtrip() {
        let payload = r#"{
            "uiCapabilities": {
                "features": ["external_subtitles", "subtitle_style"],
                "hwdecModes": ["auto-safe", "off"],
                "volumeMin": 0,
                "volumeMax": 120,
                "speedMin": 0.25,
                "speedMax": 4,
                "revision": 2
            },
            "parityCapabilities": {
                "features": [
                    "subtitle_discovery",
                    "subtitle_basic_styling",
                    "library_scan",
                    "library_resume",
                    "history",
                    "playlists",
                    "favorites",
                    "search",
                    "background_audio",
                    "mini_player",
                    "shortcuts",
                    "advanced_subtitle_tools",
                    "audio_equalizer",
                    "audio_crossfade",
                    "audio_gapless",
                    "audio_replay_gain",
                    "audio_channel_mix",
                    "hdr",
                    "tone_mapping",
                    "color_management",
                    "danmaku",
                    "sleep_timer",
                    "watch_stats",
                    "continue_watching"
                ]
            }
        }"#;
        let wire = UiMobileCapabilitiesWire::from_json_str(payload).unwrap();
        let view = wire.to_view();
        let legacy = view.legacy_p2_platform();
        assert!(legacy.media_library);
        assert!(legacy.history_playlists_favorites_search);
        assert!(!legacy.themes_locale);
        assert!(legacy.background_audio_mini_player);
        assert!(!legacy.media_session);
        assert!(legacy.keyboard_pointer_shortcuts);
        assert_eq!(
            view.supported_groups(),
            vec![
                UiMobileFeatureGroup::SubtitleDiscoveryAndStyling,
                UiMobileFeatureGroup::MediaLibrary,
                UiMobileFeatureGroup::HistoryPlaylistsFavoritesSearch,
                UiMobileFeatureGroup::BackgroundAudioMiniPlayer,
                UiMobileFeatureGroup::KeyboardPointerShortcuts,
                UiMobileFeatureGroup::AdvancedSubtitleTools,
                UiMobileFeatureGroup::AudioEngine,
                UiMobileFeatureGroup::HdrToneMappingColor,
                UiMobileFeatureGroup::Danmaku,
                UiMobileFeatureGroup::SleepTimerWatchStatsContinueWatching,
            ]
        );

        let camel = wire.to_json_string(UiWireNaming::CamelCase);
        // Existing `uiCapabilities` inner keys stay snake_case for every bridge
        // naming convention to match Android/OHOS payloads and the ArkTS .d.ts.
        assert!(camel.contains("\"volume_min\":0"));
        assert!(camel.contains("\"volume_max\":120"));
        assert!(camel.contains("\"hwdec_modes\""));
        assert!(!camel.contains("\"volumeMin\""));
        assert!(!camel.contains("\"hwdec\":"));
        // New additive objects use the selected naming.
        assert!(camel.contains("\"mediaLibrary\":true"));
        assert!(camel.contains("\"parityCapabilities\""));
        assert!(camel.contains("\"subtitle_discovery\""));
        assert!(camel.contains("\"uiCapabilities\""));
        assert!(camel.contains("\"p2Capabilities\""));
        let snake = wire.to_json_string(UiWireNaming::SnakeCase);
        assert!(snake.contains("\"volume_min\":0"));
        assert!(snake.contains("\"media_library\":true"));
        assert!(snake.contains("\"parityCapabilities\""));
        let reparsed_camel = UiMobileCapabilitiesWire::from_json_str(&camel).unwrap();
        let reparsed_snake = UiMobileCapabilitiesWire::from_json_str(&snake).unwrap();
        assert_eq!(reparsed_camel.to_view(), view);
        assert_eq!(reparsed_snake.to_view(), view);
        assert_eq!(reparsed_camel.to_view(), reparsed_snake.to_view());

        // Direct top-level parityFeatures array alias (without the object
        // wrapper) is accepted for tolerant decoding.
        let direct = r#"{"parityFeatures": ["danmaku"]}"#;
        let parsed_direct = UiMobileCapabilitiesWire::from_json_str(direct).unwrap();
        assert_eq!(
            parsed_direct.parity_capabilities().features,
            vec![UiParityFeature::Danmaku]
        );
    }

    #[test]
    fn exemptions_are_always_false_even_when_payload_claims_true() {
        let payload = r#"{
            "parityCapabilities": {"features": ["danmaku"]},
            "exemptions": {
                "glslShadersMpvFilters": {"supported": true, "reason": "custom"},
                "ytdlp_stream_resolution": {"supported": true},
                "ffmpegCliDependentFeatures": true
            }
        }"#;
        let wire = UiMobileCapabilitiesWire::from_json_str(payload).unwrap();
        let view = wire.to_view();
        assert!(view.supports_group(UiMobileFeatureGroup::Danmaku));
        for feature in UiExemptFeature::ALL {
            assert!(!view.exemption_supported(feature));
            assert!(!view.supports_group(feature.group()));
            assert!(!UiP2P3CapabilityView::default().exemption_supported(feature));
        }
        let serialized = wire.to_json_string(UiWireNaming::CamelCase);
        assert!(serialized.contains("\"supported\":false"));
        assert!(!serialized.contains("\"supported\":true"));
        assert!(serialized.contains("glslShadersMpvFilters"));
        assert!(serialized.contains(UiExemptFeature::GlslShadersMpvFilters.reason()));

        // A payload that declares all 35 parity flags and all 39 core features
        // still leaves all three owner-approved exemptions unsupported.
        let full = UiMobileCapabilitiesWire::from_view(&UiP2P3CapabilityView::new(
            UiCapabilitySnapshot {
                features: UiFeature::ALL.to_vec(),
                ..UiCapabilitySnapshot::default()
            }
            .sanitized(),
            UiParityCapabilities::from_features(UiParityFeature::ALL),
        ));
        let full_view = full.to_view();
        assert_eq!(
            full_view.supported_groups().len(),
            UiMobileFeatureGroup::ALL.len() - UiExemptFeature::ALL.len()
        );
        for feature in UiExemptFeature::ALL {
            assert!(!full_view.supports_group(feature.group()));
            assert!(!full_view.exemption_supported(feature));
        }
    }

    #[test]
    fn invalid_payload_shapes_and_bounds_are_handled_predictably() {
        assert!(UiMobileCapabilitiesWire::from_json_str("not json").is_err());
        assert!(UiMobileCapabilitiesWire::from_json_str("[]").is_err());
        assert!(UiMobileCapabilitiesWire::from_json_str(r#"{"uiCapabilities": []}"#).is_err());
        assert!(
            UiMobileCapabilitiesWire::from_json_str(
                r#"{"p2Capabilities": {"mediaLibrary": "yes"}}"#
            )
            .is_err()
        );
        assert!(
            UiMobileCapabilitiesWire::from_json_str(r#"{"parityCapabilities": {"features": [1]}}"#)
                .is_err()
        );
        assert!(
            UiMobileCapabilitiesWire::from_json_str(
                r#"{"parityCapabilities": {"features": "danmaku"}}"#
            )
            .is_err()
        );
        assert!(
            UiMobileCapabilitiesWire::from_json_str(r#"{"uiCapabilities": {"features": [1]}}"#)
                .is_err()
        );
        assert!(
            UiMobileCapabilitiesWire::from_json_str(r#"{"uiCapabilities": {"revision": -1}}"#)
                .is_err()
        );

        // Out-of-range/non-finite numeric bounds are clamped/defaulted by the
        // snapshot sanitizer instead of reaching UI controls raw.
        let payload = r#"{
            "uiCapabilities": {
                "features": null,
                "volume_min": -50,
                "volume_max": 999,
                "speed_min": 0,
                "speed_max": -1,
                "revision": null
            },
            "parityCapabilities": null,
            "p2Capabilities": null
        }"#;
        let wire = UiMobileCapabilitiesWire::from_json_str(payload).unwrap();
        let view = wire.to_view();
        assert_eq!(view.core.volume_min, MIN_VOLUME);
        assert_eq!(view.core.volume_max, MAX_VOLUME);
        assert_eq!(view.core.speed_min, MIN_SPEED);
        assert_eq!(view.core.speed_max, MAX_SPEED);
        assert_eq!(view.core.revision, 0);
        assert_eq!(
            view.legacy_p2_platform(),
            UiP2PlatformCapabilities::default()
        );
        assert_eq!(view.parity, UiParityCapabilities::default());

        // Invalid-integer revision and huge exponent bounds never panic.
        assert!(
            UiMobileCapabilitiesWire::from_json_str(r#"{"uiCapabilities": {"revision": 1.5}}"#)
                .is_err()
        );
        let non_finite = UiMobileCapabilitiesWire::from_json_str(
            r#"{"uiCapabilities": {"volume_min": 1e999, "volume_max": 1e999}}"#,
        )
        .unwrap();
        let view = non_finite.to_view();
        assert!(view.core.volume_min.is_finite());
        assert!(view.core.volume_max.is_finite());
        assert_eq!(view.core.volume_min, MIN_VOLUME);
        assert_eq!(view.core.volume_max, MAX_VOLUME);
    }

    #[test]
    fn degrade_decision_encoding_reports_supported_degraded_and_exempt() {
        let view = UiP2P3CapabilityView::new(
            UiCapabilitySnapshot::from_feature_strings(["external_subtitles", "subtitle_style"]),
            UiParityCapabilities::from_feature_strings([
                "subtitle_discovery",
                "subtitle_basic_styling",
                "library_scan",
                "library_resume",
                "danmaku",
            ]),
        );
        let decisions = view.degradations_with_policy(
            UiMobileShell::AndroidKotlin,
            UiDegradePolicy::new(UiDegradeAction::Disable, UiDegradeAction::Explain),
        );
        let encoded = encode_degrade_decisions(&decisions, UiWireNaming::CamelCase);
        let parsed = JsonValue::parse(&encoded).unwrap();
        let array = parsed.as_array().unwrap();
        assert_eq!(array.len(), UiMobileFeatureGroup::ALL.len());
        let mut supported_count = 0;
        let mut degraded_count = 0;
        let mut exempt_count = 0;
        for item in array {
            let map = item.as_object().unwrap();
            let group_id = map.get("group").unwrap().as_str().unwrap();
            let group = group_id.parse::<UiMobileFeatureGroup>().unwrap();
            let supported = map.get("supported").unwrap().as_bool().unwrap();
            let action = map.get("action").unwrap();
            if view.supports_group(group) {
                supported_count += 1;
                assert!(supported);
                assert_eq!(action, &JsonValue::Null);
                assert_eq!(map.get("reasonKey").unwrap(), &JsonValue::Null);
            } else {
                degraded_count += 1;
                assert!(!supported);
                assert!(action.as_str().is_some());
                assert!(map.get("reason").unwrap().as_str().is_some());
                assert!(map.get("reasonKey").unwrap().as_str().is_some());
                if let Some(feature) = group.exemption() {
                    exempt_count += 1;
                    assert_eq!(
                        map.get("exemption").unwrap().as_str(),
                        Some(feature.as_str())
                    );
                    assert_eq!(
                        action.as_str(),
                        Some("explain"),
                        "exempt policy action should apply"
                    );
                }
            }
        }
        assert_eq!(exempt_count, UiExemptFeature::ALL.len());
        assert_eq!(supported_count, 3); // subtitle group + media library + danmaku
        assert_eq!(degraded_count, array.len() - supported_count);

        let snake = encode_degrade_decisions(&decisions, UiWireNaming::SnakeCase);
        assert!(snake.contains("\"reason_key\""));
        assert!(!snake.contains("\"reasonKey\""));
    }

    #[test]
    fn camel_case_wire_outputs_and_unknown_parity_features_match_schema_definitions() {
        let schema_text = include_str!("../docs/mobile-p2p3-ffi-schema.json");
        let schema = JsonValue::parse(schema_text).expect("schema must be valid JSON");
        let defs = schema
            .as_object()
            .unwrap()
            .get("$defs")
            .unwrap()
            .as_object()
            .unwrap();

        // Unknown/future parity strings are legal schema items.
        let parity_features_items = defs
            .get("UiParityCapabilities")
            .unwrap()
            .as_object()
            .unwrap()
            .get("properties")
            .unwrap()
            .as_object()
            .unwrap()
            .get("features")
            .unwrap()
            .as_object()
            .unwrap()
            .get("items")
            .unwrap()
            .as_object()
            .unwrap();
        assert_eq!(
            parity_features_items.get("type").unwrap().as_str(),
            Some("string")
        );
        assert!(!parity_features_items.contains_key("$ref"));

        let view = UiP2P3CapabilityView::new(
            UiCapabilitySnapshot::from_feature_strings(["external_subtitles", "future_t2_feature"]),
            UiParityCapabilities::from_feature_strings([
                "subtitle_discovery",
                "subtitle_basic_styling",
                "danmaku",
                "future_parity_feature",
            ]),
        );
        let wire = UiMobileCapabilitiesWire::from_view(&view);
        for naming in [UiWireNaming::SnakeCase, UiWireNaming::CamelCase] {
            let json_text = wire.to_json_string(naming);
            let payload = JsonValue::parse(&json_text).unwrap();
            let root = payload.as_object().unwrap();

            // Existing `uiCapabilities` snapshot output is fixed snake_case and
            // includes/merges unknown features.
            let ui_capabilities = root.get("uiCapabilities").unwrap().as_object().unwrap();
            let expected_ui_keys = [
                "features",
                "unknown_features",
                "hwdec_modes",
                "volume_min",
                "volume_max",
                "speed_min",
                "speed_max",
                "revision",
            ];
            assert_eq!(ui_capabilities.len(), expected_ui_keys.len());
            for key in expected_ui_keys {
                assert!(
                    ui_capabilities.contains_key(key),
                    "missing uiCapabilities key {key}"
                );
            }
            assert_eq!(
                ui_capabilities.get("features").unwrap().as_array().unwrap(),
                &[JsonValue::string("external_subtitles")]
            );
            assert_eq!(
                ui_capabilities
                    .get("unknown_features")
                    .unwrap()
                    .as_array()
                    .unwrap(),
                &[JsonValue::string("future_t2_feature")]
            );
            assert!(
                ui_capabilities
                    .get("unknown_features")
                    .unwrap()
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|value| value.as_str() == Some("future_t2_feature"))
            );

            // Unknown parity features are emitted and survive both naming
            // round-trips.
            let parity_values = root
                .get("parityCapabilities")
                .unwrap()
                .as_object()
                .unwrap()
                .get("features")
                .unwrap()
                .as_array()
                .unwrap();
            assert!(
                parity_values
                    .iter()
                    .any(|value| value.as_str() == Some("future_parity_feature"))
            );
            let reparsed = UiMobileCapabilitiesWire::from_json_str(&json_text).unwrap();
            assert_eq!(reparsed.to_view(), view);

            // New additive objects use naming-specific keys that are all
            // declared in schema definitions (for objects with
            // additionalProperties=false).
            let exemptions = root.get("exemptions").unwrap().as_object().unwrap();
            let exemption_props = defs
                .get("UiExemptions")
                .unwrap()
                .as_object()
                .unwrap()
                .get("properties")
                .unwrap()
                .as_object()
                .unwrap();
            assert_eq!(exemptions.len(), UiExemptFeature::ALL.len());
            for (key, status) in exemptions {
                assert!(
                    exemption_props.contains_key(key),
                    "UiExemptions schema missing key {key}"
                );
                let status_map = status.as_object().unwrap();
                let status_props = defs
                    .get("UiExemptionStatus")
                    .unwrap()
                    .as_object()
                    .unwrap()
                    .get("properties")
                    .unwrap()
                    .as_object()
                    .unwrap();
                for status_key in status_map.keys() {
                    assert!(
                        status_props.contains_key(status_key),
                        "UiExemptionStatus schema missing key {status_key}"
                    );
                }
                assert_eq!(status_map.get("supported"), Some(&JsonValue::Bool(false)));
            }
            if naming == UiWireNaming::CamelCase {
                assert!(exemptions.contains_key("glslShadersMpvFilters"));
                assert!(!exemptions.contains_key("glsl_shaders_mpv_filters"));
            } else {
                assert!(exemptions.contains_key("glsl_shaders_mpv_filters"));
                assert!(!exemptions.contains_key("glslShadersMpvFilters"));
            }

            let decisions = view.degradations_with_policy(
                UiMobileShell::AndroidKotlin,
                UiDegradePolicy::new(UiDegradeAction::Disable, UiDegradeAction::Explain),
            );
            let decision_json =
                JsonValue::parse(&encode_degrade_decisions(&decisions, naming)).unwrap();
            let decision_props = defs
                .get("UiDegradeDecision")
                .unwrap()
                .as_object()
                .unwrap()
                .get("properties")
                .unwrap()
                .as_object()
                .unwrap();
            let reason_key_name = naming.key("reason_key");
            for decision in decision_json.as_array().unwrap() {
                for key in decision.as_object().unwrap().keys() {
                    assert!(
                        decision_props.contains_key(key),
                        "UiDegradeDecision schema missing key {key}"
                    );
                }
                assert!(decision.as_object().unwrap().contains_key(&reason_key_name));
            }
            let p2_props = defs
                .get("UiP2PlatformCapabilities")
                .unwrap()
                .as_object()
                .unwrap()
                .get("properties")
                .unwrap()
                .as_object()
                .unwrap();
            let p2_keys = root
                .get("p2Capabilities")
                .unwrap()
                .as_object()
                .unwrap()
                .keys();
            for key in p2_keys {
                assert!(
                    p2_props.contains_key(key),
                    "UiP2PlatformCapabilities schema missing key {key}"
                );
            }
        }
    }

    #[test]
    fn schema_document_is_valid_json_and_covers_models_capabilities_and_exemptions() {
        let schema_text = include_str!("../docs/mobile-p2p3-ffi-schema.json");
        let schema = JsonValue::parse(schema_text).expect("schema must be valid JSON");
        let root = schema.as_object().unwrap();
        assert_eq!(
            root.get("$schema").unwrap().as_str(),
            Some("https://json-schema.org/draft/2020-12/schema")
        );
        let defs = root
            .get("$defs")
            .unwrap()
            .as_object()
            .expect("schema must define $defs");
        for expected in [
            "UiMobileCapabilityPayload",
            "UiCapabilitySnapshot",
            "UiParityCapabilities",
            "UiParityFeature",
            "UiP2PlatformCapabilities",
            "UiExemptions",
            "UiDegradeDecision",
            "LibraryEntry",
            "LibraryResumePoint",
            "LibraryScanRequest",
            "LibraryScanProgress",
            "HistoryEntry",
            "Playlist",
            "FavoriteEntry",
            "SearchQuery",
            "SearchResultSet",
            "ExternalSubtitleCandidate",
            "SubtitleDiscoveryRequest",
            "SubtitleStyle",
            "PlaybackProfile",
            "Bookmark",
            "WatchStats",
            "SleepTimer",
            "ContinueWatchingEntry",
            "DanmakuConfig",
        ] {
            assert!(
                defs.contains_key(expected),
                "schema $defs missing {expected}"
            );
        }
        let schema_lower = schema_text.to_ascii_lowercase();
        for key in P2_PLATFORM_WIRE_KEYS
            .into_iter()
            .chain(PARITY_FEATURE_WIRE_KEYS)
            .chain(EXEMPTION_WIRE_KEYS)
        {
            assert!(
                schema_lower.contains(key),
                "schema document missing wire key {key}"
            );
        }
        assert!(schema_text.contains("\"const\": false"));
        assert!(schema_text.contains("supported"));
        assert!(!schema_text.contains("p3Capabilities"));
        assert!(schema_text.contains("parityCapabilities"));

        let contract_text = include_str!("../docs/mobile-p2p3-ffi-contract.md");
        for needle in [
            "UiMobileCapabilitiesWire",
            "UiP2P3CapabilityView",
            "UiParityFeature",
            "UiParityCapabilities",
            "UiExemptFeature",
            "UiDegradeAction",
            "camelCase",
            "snake_case",
            "owner-approved",
            "legacy",
            "parityCapabilities",
        ] {
            assert!(
                contract_text.contains(needle),
                "contract doc missing {needle}"
            );
        }
    }
}
