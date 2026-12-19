//! External subtitle discovery and basic subtitle styling contracts.
//!
//! Shells discover sidecar subtitle files through their platform document
//! picker/sandbox rules and map the results into these models. Basic styling
//! sets are platform-neutral percentages/colors so Android/ExoPlayer, iOS/
//! AVFoundation and HarmonyOS/ArkUI renderers can approximate them consistently.

use std::fmt;
use std::str::FromStr;

use super::{ModelValidationError, require_finite_range, require_non_empty, require_rgb_color};

/// Frequently encountered subtitle container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SubtitleFormat {
    /// SubRip (`.srt`).
    Srt,
    /// Advanced SubStation Alpha (`.ass`).
    Ass,
    /// SubStation Alpha (`.ssa`).
    Ssa,
    /// WebVTT (`.vtt`).
    WebVtt,
    /// MicroDVD (`.sub`).
    Sub,
    /// Unknown/other format (default for legacy payloads).
    #[default]
    Other,
}

impl SubtitleFormat {
    /// All formats in canonical order.
    pub const ALL: [Self; 6] = [
        Self::Srt,
        Self::Ass,
        Self::Ssa,
        Self::WebVtt,
        Self::Sub,
        Self::Other,
    ];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Ass => "ass",
            Self::Ssa => "ssa",
            Self::WebVtt => "web_vtt",
            Self::Sub => "sub",
            Self::Other => "other",
        }
    }
}

impl fmt::Display for SubtitleFormat {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SubtitleFormat {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "srt" | "subrip" => Ok(Self::Srt),
            "ass" => Ok(Self::Ass),
            "ssa" => Ok(Self::Ssa),
            "web_vtt" | "webvtt" | "vtt" => Ok(Self::WebVtt),
            "sub" | "microdvd" => Ok(Self::Sub),
            "other" | "unknown" | "" => Ok(Self::Other),
            other => Err(format!("unknown subtitle format '{other}'")),
        }
    }
}

/// Preferred vertical subtitle alignment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SubtitleAlignment {
    /// Anchored near the bottom of the viewport.
    #[default]
    Bottom,
    /// Centered vertically (top/bottom dual subtitle layouts).
    Middle,
    /// Anchored near the top of the viewport (commentary/top screen).
    Top,
}

impl SubtitleAlignment {
    /// All alignments in canonical order.
    pub const ALL: [Self; 3] = [Self::Bottom, Self::Middle, Self::Top];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Middle => "middle",
            Self::Top => "top",
        }
    }
}

impl fmt::Display for SubtitleAlignment {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SubtitleAlignment {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "bottom" | "lower" => Ok(Self::Bottom),
            "middle" | "center" | "centre" => Ok(Self::Middle),
            "top" | "upper" => Ok(Self::Top),
            other => Err(format!("unknown subtitle alignment '{other}'")),
        }
    }
}

/// One discovered external subtitle candidate.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ExternalSubtitleCandidate {
    /// Sandbox path, file URI or content URI; must be non-empty.
    pub uri: String,
    /// File name or shell-visible label.
    pub display_name: String,
    /// BCP-47 language tag/name when known; empty means unknown.
    pub language: String,
    /// Container format.
    pub format: SubtitleFormat,
    /// File size in bytes (`0` = unknown).
    pub size_bytes: u64,
    /// Match confidence from the discovery strategy (`0..=100`).
    pub match_score: u8,
}

impl ExternalSubtitleCandidate {
    /// Validate required fields and match score range.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("uri", &self.uri)?;
        require_non_empty("display_name", &self.display_name)?;
        if self.match_score > 100 {
            return Err(ModelValidationError::new(
                "match_score",
                "must be between 0 and 100",
            ));
        }
        Ok(())
    }
}

/// Request to discover external subtitles for a media URI.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubtitleDiscoveryRequest {
    /// Media URI whose sibling directories sandbox rules allow scanning.
    pub media_uri: String,
    /// Optional additional host-approved search directories/scopes.
    pub extra_search_paths: Vec<String>,
    /// Preferred language tags in priority order (optional).
    pub preferred_languages: Vec<String>,
}

impl SubtitleDiscoveryRequest {
    /// Validate the media URI and non-empty list entries.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("media_uri", &self.media_uri)?;
        for path in &self.extra_search_paths {
            require_non_empty("extra_search_paths", path)?;
        }
        for language in &self.preferred_languages {
            require_non_empty("preferred_languages", language)?;
        }
        Ok(())
    }
}

/// Result of external subtitle discovery.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubtitleDiscoveryResult {
    /// Discovered candidates; each `uri` must be unique.
    pub candidates: Vec<ExternalSubtitleCandidate>,
    /// Number of directories/scopes inspected.
    pub scanned_directories: u32,
}

impl SubtitleDiscoveryResult {
    /// Validate each candidate and uniqueness of `uri`.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        let mut seen = Vec::new();
        for candidate in &self.candidates {
            candidate.validate()?;
            if seen.iter().any(|uri: &String| uri == &candidate.uri) {
                return Err(ModelValidationError::new(
                    "candidates.uri",
                    "must be unique within a discovery result",
                ));
            }
            seen.push(candidate.uri.clone());
        }
        Ok(())
    }
}

/// Basic platform-neutral subtitle style set.
///
/// Font sizes are percentages relative to the platform default (50..=300),
/// opacity is `0..=100`, colors are 24-bit RGB (`0x000000..=0xFFFFFF`) and the
/// vertical margin is a percentage of viewport height (`0..=50`). An empty
/// `font_family` means the platform default font.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleStyle {
    /// Optional font family name; empty = platform default.
    pub font_family: String,
    /// Font scale percentage relative to platform default (`50..=300`).
    pub font_scale_percent: f64,
    /// Primary text color as 24-bit RGB.
    pub text_color_rgb: u32,
    /// Background box color as 24-bit RGB.
    pub background_color_rgb: u32,
    /// Background box opacity percentage (`0..=100`).
    pub background_opacity_percent: f64,
    /// Outline color as 24-bit RGB.
    pub outline_color_rgb: u32,
    /// Whether an outline/shadow is requested.
    pub outline_enabled: bool,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// Preferred vertical alignment.
    pub alignment: SubtitleAlignment,
    /// Vertical viewport margin percentage (`0..=50`).
    pub vertical_margin_percent: f64,
}

impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            font_family: String::new(),
            font_scale_percent: 100.0,
            text_color_rgb: 0x00FF_FFFF,
            background_color_rgb: 0x0000_0000,
            background_opacity_percent: 50.0,
            outline_color_rgb: 0x0000_0000,
            outline_enabled: false,
            bold: false,
            italic: false,
            alignment: SubtitleAlignment::Bottom,
            vertical_margin_percent: 5.0,
        }
    }
}

impl SubtitleStyle {
    /// Validate finite style ranges and RGB bounds.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_finite_range("font_scale_percent", self.font_scale_percent, 50.0, 300.0)?;
        require_finite_range(
            "background_opacity_percent",
            self.background_opacity_percent,
            0.0,
            100.0,
        )?;
        require_finite_range(
            "vertical_margin_percent",
            self.vertical_margin_percent,
            0.0,
            50.0,
        )?;
        require_rgb_color("text_color_rgb", self.text_color_rgb)?;
        require_rgb_color("background_color_rgb", self.background_color_rgb)?;
        require_rgb_color("outline_color_rgb", self.outline_color_rgb)?;
        Ok(())
    }

    /// Build the style set for one of the canonical basic presets.
    pub fn from_preset(preset: SubtitleStylePreset) -> Self {
        preset.style()
    }
}

/// Canonical basic subtitle styling presets shared across mobile shells.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SubtitleStylePreset {
    /// Platform default look (white text, subtle dark box, bottom aligned).
    #[default]
    Default,
    /// Larger text with a wider vertical margin for small screens/casting.
    Large,
    /// High-contrast opaque black background with yellow bold text.
    HighContrast,
}

impl SubtitleStylePreset {
    /// All basic presets in canonical wire order.
    pub const ALL: [Self; 3] = [Self::Default, Self::Large, Self::HighContrast];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Large => "large",
            Self::HighContrast => "high_contrast",
        }
    }

    /// Return the concrete styling set for this preset.
    pub fn style(self) -> SubtitleStyle {
        match self {
            Self::Default => SubtitleStyle::default(),
            Self::Large => SubtitleStyle {
                font_scale_percent: 150.0,
                vertical_margin_percent: 8.0,
                ..SubtitleStyle::default()
            },
            Self::HighContrast => SubtitleStyle {
                font_scale_percent: 110.0,
                text_color_rgb: 0x00FF_FF00,
                background_color_rgb: 0x0000_0000,
                background_opacity_percent: 100.0,
                outline_enabled: true,
                bold: true,
                ..SubtitleStyle::default()
            },
        }
    }
}

impl fmt::Display for SubtitleStylePreset {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SubtitleStylePreset {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "default" => Ok(Self::Default),
            "large" | "big" => Ok(Self::Large),
            "high_contrast" | "high-contrast" | "contrast" => Ok(Self::HighContrast),
            other => Err(format!("unknown subtitle style preset '{other}'")),
        }
    }
}

/// All canonical basic subtitle style presets in wire order.
pub const BASIC_SUBTITLE_STYLE_PRESETS: [SubtitleStylePreset; 3] = SubtitleStylePreset::ALL;

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_candidate() -> ExternalSubtitleCandidate {
        ExternalSubtitleCandidate {
            uri: "file:///sandbox/movie.en.srt".to_string(),
            display_name: "movie.en.srt".to_string(),
            language: "en".to_string(),
            format: SubtitleFormat::Srt,
            size_bytes: 12_345,
            match_score: 95,
        }
    }

    #[test]
    fn subtitle_enums_roundtrip_and_default() {
        assert_eq!(SubtitleFormat::default(), SubtitleFormat::Other);
        for format in SubtitleFormat::ALL {
            assert_eq!(format.as_str().parse::<SubtitleFormat>().unwrap(), format);
            assert_eq!(format.to_string(), format.as_str());
        }
        assert_eq!(
            "vtt".parse::<SubtitleFormat>().unwrap(),
            SubtitleFormat::WebVtt
        );
        assert_eq!(
            "subrip".parse::<SubtitleFormat>().unwrap(),
            SubtitleFormat::Srt
        );
        assert!("txt".parse::<SubtitleFormat>().is_err());

        assert_eq!(SubtitleAlignment::default(), SubtitleAlignment::Bottom);
        for alignment in SubtitleAlignment::ALL {
            assert_eq!(
                alignment.as_str().parse::<SubtitleAlignment>().unwrap(),
                alignment
            );
        }
        assert_eq!(
            "center".parse::<SubtitleAlignment>().unwrap(),
            SubtitleAlignment::Middle
        );
        assert!("left".parse::<SubtitleAlignment>().is_err());

        assert_eq!(SubtitleStylePreset::default(), SubtitleStylePreset::Default);
        for preset in SubtitleStylePreset::ALL {
            assert_eq!(
                preset.as_str().parse::<SubtitleStylePreset>().unwrap(),
                preset
            );
            assert_eq!(preset.to_string(), preset.as_str());
            let style = preset.style();
            assert!(style.validate().is_ok(), "{preset} preset must validate");
            assert_eq!(style, SubtitleStyle::from_preset(preset));
        }
        assert_eq!(BASIC_SUBTITLE_STYLE_PRESETS, SubtitleStylePreset::ALL);
        assert!("huge".parse::<SubtitleStylePreset>().is_err());
    }

    #[test]
    fn external_candidate_and_discovery_models_validate() {
        let candidate = sample_candidate();
        assert!(candidate.validate().is_ok());
        assert!(ExternalSubtitleCandidate::default().validate().is_err());

        let mut bad_score = candidate.clone();
        bad_score.match_score = 101;
        assert_eq!(bad_score.validate().unwrap_err().field, "match_score");
        bad_score.match_score = 0;
        assert!(bad_score.validate().is_ok());
        bad_score.uri.clear();
        assert_eq!(bad_score.validate().unwrap_err().field, "uri");
        bad_score = candidate.clone();
        bad_score.display_name = " ".to_string();
        assert_eq!(bad_score.validate().unwrap_err().field, "display_name");

        let request = SubtitleDiscoveryRequest {
            media_uri: "file:///sandbox/movie.mp4".to_string(),
            extra_search_paths: vec!["/sandbox/subtitles".to_string()],
            preferred_languages: vec!["en".to_string(), "zh-CN".to_string()],
        };
        assert!(request.validate().is_ok());
        assert!(SubtitleDiscoveryRequest::default().validate().is_err());
        let bad_request = SubtitleDiscoveryRequest {
            media_uri: " ".to_string(),
            ..request
        };
        assert_eq!(bad_request.validate().unwrap_err().field, "media_uri");

        let result = SubtitleDiscoveryResult {
            candidates: vec![candidate.clone()],
            scanned_directories: 2,
        };
        assert!(result.validate().is_ok());
        assert!(SubtitleDiscoveryResult::default().validate().is_ok());
        let duplicate = SubtitleDiscoveryResult {
            candidates: vec![candidate.clone(), candidate],
            scanned_directories: 1,
        };
        assert_eq!(duplicate.validate().unwrap_err().field, "candidates.uri");
    }

    #[test]
    fn subtitle_style_defaults_and_validation_cover_ranges() {
        let style = SubtitleStyle::default();
        assert!(style.validate().is_ok());
        assert_eq!(style.font_scale_percent, 100.0);
        assert_eq!(style.alignment, SubtitleAlignment::Bottom);
        assert!(!style.outline_enabled);

        let mut invalid = style.clone();
        invalid.font_scale_percent = 49.9;
        assert_eq!(invalid.validate().unwrap_err().field, "font_scale_percent");
        invalid.font_scale_percent = f64::NAN;
        assert!(invalid.validate().is_err());
        invalid.font_scale_percent = 100.0;
        invalid.background_opacity_percent = 101.0;
        assert_eq!(
            invalid.validate().unwrap_err().field,
            "background_opacity_percent"
        );
        invalid.background_opacity_percent = 50.0;
        invalid.vertical_margin_percent = -1.0;
        assert_eq!(
            invalid.validate().unwrap_err().field,
            "vertical_margin_percent"
        );
        invalid.vertical_margin_percent = 5.0;
        invalid.text_color_rgb = 0x0100_0000;
        assert_eq!(invalid.validate().unwrap_err().field, "text_color_rgb");
        invalid.text_color_rgb = 0x00FF_FFFF;
        invalid.background_color_rgb = 0x0100_0000;
        assert_eq!(
            invalid.validate().unwrap_err().field,
            "background_color_rgb"
        );
        invalid.background_color_rgb = 0;
        invalid.outline_color_rgb = 0x0100_0000;
        assert_eq!(invalid.validate().unwrap_err().field, "outline_color_rgb");
    }
}
