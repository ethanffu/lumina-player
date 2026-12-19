//! External subtitle discovery and basic-styling DTOs for the HarmonyOS
//! bridge.
//!
//! Sidecar discovery reuses `lumina_core::playlist::discover_external_subtitles`
//! and subtitle parsing/loading stays in the shared `PlaybackController`
//! (`lumina_core::subtitles`). This module only defines the platform-neutral
//! P2 models mirrored from the merged mobile contract, plus safe sandbox path
//! resolution and the mapping between the shared `SubtitleConfig` and the
//! platform-neutral `SubtitleStyle` consumed by the ArkTS overlay.

use std::fmt;
use std::path::{Component, Path, PathBuf};
use std::str::FromStr;

use lumina_core::SubtitleConfig;
use lumina_core::playlist::{
    discover_external_subtitles, local_file_uri_path, percent_decode_path, strip_file_scheme,
};
use serde::{Deserialize, Serialize};

/// Supported external subtitle container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleFormat {
    Srt,
    Ass,
    Ssa,
    WebVtt,
    Sub,
    #[default]
    Other,
}

impl SubtitleFormat {
    pub const ALL: [Self; 6] = [
        Self::Srt,
        Self::Ass,
        Self::Ssa,
        Self::WebVtt,
        Self::Sub,
        Self::Other,
    ];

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

    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "srt" => Some(Self::Srt),
            "ass" => Some(Self::Ass),
            "ssa" => Some(Self::Ssa),
            "vtt" => Some(Self::WebVtt),
            "sub" => Some(Self::Sub),
            _ => None,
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleAlignment {
    #[default]
    Bottom,
    Middle,
    Top,
}

impl SubtitleAlignment {
    pub const ALL: [Self; 3] = [Self::Bottom, Self::Middle, Self::Top];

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
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct ExternalSubtitleCandidate {
    /// Sandbox path (or file URI) of the candidate.
    pub uri: String,
    pub display_name: String,
    #[serde(default)]
    pub language: String,
    #[serde(default)]
    pub format: SubtitleFormat,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub match_score: u8,
}

/// Result of sidecar subtitle discovery for one media item.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SubtitleDiscoveryResult {
    #[serde(default)]
    pub candidates: Vec<ExternalSubtitleCandidate>,
    #[serde(default)]
    pub scanned_directories: u32,
}

/// One parsed subtitle cue projected to the shell overlay.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleCue {
    pub text: String,
    #[serde(default)]
    pub start_secs: Option<f64>,
    #[serde(default)]
    pub end_secs: Option<f64>,
}

/// Platform-neutral basic subtitle style mirrored from the merged mobile
/// contract (`crates/lumina-mobile-core/src/models/subtitles.rs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyle {
    pub font_family: String,
    pub font_scale_percent: f64,
    pub text_color_rgb: u32,
    pub background_color_rgb: u32,
    pub background_opacity_percent: f64,
    pub outline_color_rgb: u32,
    pub outline_enabled: bool,
    /// Additive outline thickness in configuration units (`0.0..=6.0`) so the
    /// OHOS overlay can match the Linux subtitle border size. The shared
    /// mobile model represents outline presence as `outline_enabled`; this
    /// additive field is optional for older payloads and defaults to `2.5`.
    #[serde(default = "default_outline_size")]
    pub outline_size: f32,
    pub bold: bool,
    pub italic: bool,
    pub alignment: SubtitleAlignment,
    pub vertical_margin_percent: f64,
}

fn default_outline_size() -> f32 {
    2.5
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
            outline_size: default_outline_size(),
            bold: false,
            italic: false,
            alignment: SubtitleAlignment::Bottom,
            vertical_margin_percent: 5.0,
        }
    }
}

fn parse_hex_rgb(value: &str, fallback: u32) -> u32 {
    let trimmed = value.trim().trim_start_matches('#');
    let hex = if trimmed.len() == 8 {
        &trimmed[2..]
    } else if trimmed.len() == 6 {
        trimmed
    } else {
        return fallback;
    };
    u32::from_str_radix(hex, 16).unwrap_or(fallback) & 0x00FF_FFFF
}

fn format_hex_rgb(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0x00FF_FFFF)
}

fn rgb_in_range(value: u32) -> bool {
    value <= 0x00FF_FFFF
}

impl SubtitleStyle {
    /// Project the persisted shared subtitle config into the platform-neutral
    /// basic style consumed by ArkTS.
    pub fn from_config(config: &SubtitleConfig) -> Self {
        let pos = config.pos;
        let (alignment, vertical_margin_percent) = if pos == 50 {
            (SubtitleAlignment::Middle, 0.0)
        } else if pos > 50 {
            (SubtitleAlignment::Bottom, f64::from(100 - pos) * 0.5)
        } else {
            (SubtitleAlignment::Top, f64::from(pos) * 0.5)
        };
        Self {
            font_family: config.font.clone(),
            font_scale_percent: (f64::from(config.scale) * 100.0).clamp(50.0, 250.0),
            text_color_rgb: parse_hex_rgb(&config.color, 0x00FF_FFFF),
            background_color_rgb: 0x0000_0000,
            background_opacity_percent: (f64::from(config.bg_opacity) * 100.0).clamp(0.0, 100.0),
            outline_color_rgb: parse_hex_rgb(&config.border_color, 0x0000_0000),
            outline_enabled: config.border_size > 0.0,
            outline_size: config.border_size.clamp(0.0, 6.0),
            bold: config.bold,
            italic: false,
            alignment,
            vertical_margin_percent,
        }
    }

    /// Apply this platform-neutral style onto a shared subtitle config before
    /// `PlaybackController::update_config` validates and persists it.
    pub fn apply_to_config(&self, config: &mut SubtitleConfig) {
        config.font = self.font_family.clone();
        config.scale =
            ((self.font_scale_percent / 100.0).clamp(0.5, 2.5) * 100.0).round() as f32 / 100.0;
        config.color = format_hex_rgb(self.text_color_rgb);
        config.border_color = format_hex_rgb(self.outline_color_rgb);
        config.border_size = if self.outline_enabled {
            self.outline_size.clamp(0.0, 6.0)
        } else {
            0.0
        };
        config.bg_opacity = ((self.background_opacity_percent / 100.0).clamp(0.0, 0.85) * 100.0)
            .round() as f32
            / 100.0;
        config.bold = self.bold;
        let margin = self.vertical_margin_percent.clamp(0.0, 50.0);
        config.pos = match self.alignment {
            SubtitleAlignment::Middle => 50,
            SubtitleAlignment::Bottom => ((100.0 - margin * 2.0).round()).clamp(0.0, 100.0) as u8,
            SubtitleAlignment::Top => ((margin * 2.0).round()).clamp(0.0, 100.0) as u8,
        };
    }

    /// Validate ranges and 24-bit RGB bounds.
    pub fn validate(&self) -> Result<(), String> {
        // Shared `SubtitleConfig` clamps scale to 0.5..=2.5 (50%..=250%), so
        // reject higher values instead of silently clamping after validation.
        if !self.font_scale_percent.is_finite()
            || !(50.0..=250.0).contains(&self.font_scale_percent)
        {
            return Err("ohos: subtitle font_scale_percent must be between 50 and 250".to_string());
        }
        if !self.background_opacity_percent.is_finite()
            || !(0.0..=100.0).contains(&self.background_opacity_percent)
        {
            return Err(
                "ohos: subtitle background_opacity_percent must be between 0 and 100".to_string(),
            );
        }
        if !self.vertical_margin_percent.is_finite()
            || !(0.0..=50.0).contains(&self.vertical_margin_percent)
        {
            return Err(
                "ohos: subtitle vertical_margin_percent must be between 0 and 50".to_string(),
            );
        }
        if !rgb_in_range(self.text_color_rgb) {
            return Err("ohos: subtitle text_color_rgb must be a 24-bit RGB value".to_string());
        }
        if !rgb_in_range(self.background_color_rgb) {
            return Err(
                "ohos: subtitle background_color_rgb must be a 24-bit RGB value".to_string(),
            );
        }
        if !rgb_in_range(self.outline_color_rgb) {
            return Err("ohos: subtitle outline_color_rgb must be a 24-bit RGB value".to_string());
        }
        if !self.outline_size.is_finite() || !(0.0..=6.0).contains(&self.outline_size) {
            return Err("ohos: subtitle outline_size must be between 0 and 6".to_string());
        }
        Ok(())
    }
}

/// Canonical basic subtitle style presets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleStylePreset {
    #[default]
    Default,
    Large,
    HighContrast,
}

impl SubtitleStylePreset {
    pub const ALL: [Self; 3] = [Self::Default, Self::Large, Self::HighContrast];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Large => "large",
            Self::HighContrast => "high_contrast",
        }
    }

    /// Concrete styling for this preset matching the mobile shared model.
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
                outline_size: 3.0,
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

/// True when the path has an external subtitle extension accepted by the
/// shared `lumina-core` parser (`.srt`, `.vtt`, `.ass`, `.ssa`).
///
/// The mobile model also enumerates MicroDVD `.sub` for wire compatibility,
/// but `lumina-core` does not parse it, so OHOS rejects it consistently in
/// validation, backend registration and the document-picker UI.
pub fn is_supported_subtitle_path(path: &Path) -> bool {
    SubtitleFormat::from_path(path).is_some_and(|format| {
        matches!(
            format,
            SubtitleFormat::Srt
                | SubtitleFormat::WebVtt
                | SubtitleFormat::Ass
                | SubtitleFormat::Ssa
        )
    })
}

/// Resolve and validate a sandbox path or local `file://` URI supplied by the
/// ArkTS shell. Relative paths and `..` traversal are rejected.
pub fn resolve_sandbox_path(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("ohos: path must not be empty".to_string());
    }
    let path = if trimmed.to_ascii_lowercase().starts_with("file://") {
        let rest = strip_file_scheme(trimmed)
            .ok_or_else(|| format!("ohos: invalid file URI '{trimmed}'"))?;
        let decoded = local_file_uri_path(rest)
            .ok_or_else(|| format!("ohos: unsupported file URI '{trimmed}'"))?;
        PathBuf::from(percent_decode_path(decoded))
    } else if trimmed.contains("://") {
        return Err(format!(
            "ohos: only local sandbox paths and file:// URIs are supported (got '{trimmed}')"
        ));
    } else {
        PathBuf::from(trimmed)
    };
    if !path.is_absolute() && !path.to_string_lossy().starts_with('/') {
        return Err(format!(
            "ohos: path '{trimmed}' must be an absolute sandbox path"
        ));
    }
    if path
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(format!(
            "ohos: path '{trimmed}' must not contain parent directory traversal"
        ));
    }
    Ok(path)
}

fn looks_like_language(tag: &str) -> bool {
    if tag.is_empty() || tag.len() > 16 {
        return false;
    }
    if matches!(
        tag,
        "forced" | "default" | "sdh" | "sub" | "subs" | "track" | "full" | "hi"
    ) {
        return false;
    }
    tag.chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

/// Best-effort language tag extraction from a subtitle filename stem.
pub fn language_from_filename(path: &Path) -> String {
    let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
        return String::new();
    };
    let parts: Vec<&str> = stem.split(['.', '_']).collect();
    if parts.len() < 2 {
        return String::new();
    }
    let mut idx = parts.len() - 1;
    if !looks_like_language(parts[idx]) {
        if idx == 0 {
            return String::new();
        }
        idx -= 1;
        if !looks_like_language(parts[idx]) {
            return String::new();
        }
    }
    let tag = parts[idx].to_ascii_lowercase();
    if tag.len() <= 3 && tag.chars().all(|ch| ch.is_ascii_alphabetic()) {
        return tag;
    }
    if tag.contains('-') || tag.contains('_') {
        return tag.replace('_', "-");
    }
    String::new()
}

fn language_from_media_stem(media_stem: &str, candidate_stem: &str) -> String {
    let media_lower = media_stem.to_ascii_lowercase();
    let candidate_lower = candidate_stem.to_ascii_lowercase();
    let rest = if candidate_lower == media_lower {
        return String::new();
    } else if let Some(rest) = candidate_lower.strip_prefix(&media_lower) {
        rest.trim_start_matches(['.', '_', '-'])
    } else {
        return language_from_filename(Path::new(candidate_stem));
    };
    let first = rest.split(['.', '_']).next().unwrap_or("");
    if looks_like_language(first) {
        first.to_string()
    } else {
        let second = rest.split(['.', '_']).nth(1).unwrap_or("");
        if looks_like_language(second) {
            second.to_string()
        } else {
            String::new()
        }
    }
}

/// Discover sidecar subtitles for a local sandbox media path, including
/// optional extra search directories and preferred-language scoring.
pub fn discover_for_media(
    media_path: &Path,
    extra_search_paths: &[PathBuf],
    preferred_languages: &[String],
) -> SubtitleDiscoveryResult {
    let media_stem = media_path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("");
    let media_lower = media_stem.to_ascii_lowercase();
    let preferred: Vec<String> = preferred_languages
        .iter()
        .map(|lang| lang.trim().to_ascii_lowercase())
        .filter(|lang| !lang.is_empty())
        .collect();
    let mut paths: Vec<PathBuf> = discover_external_subtitles(media_path)
        .into_iter()
        .filter(|path| is_supported_subtitle_path(path))
        .collect();
    let mut scanned_directories = u32::from(media_path.parent().is_some_and(Path::is_dir));
    for extra in extra_search_paths {
        if !extra.is_dir() {
            continue;
        }
        scanned_directories = scanned_directories.saturating_add(1);
        if let Ok(entries) = std::fs::read_dir(extra) {
            let mut extra_paths: Vec<PathBuf> = entries
                .flatten()
                .map(|entry| entry.path())
                .filter(|path| {
                    if !path.is_file() || !is_supported_subtitle_path(path) {
                        return false;
                    }
                    let Some(stem) = path.file_stem().and_then(|value| value.to_str()) else {
                        return false;
                    };
                    let lower = stem.to_ascii_lowercase();
                    lower == media_lower
                        || lower.starts_with(&format!("{media_lower}."))
                        || lower.starts_with(&format!("{media_lower}_"))
                        || lower.starts_with(&format!("{media_lower}-"))
                })
                .collect();
            extra_paths.sort();
            for path in extra_paths {
                if !paths.contains(&path) {
                    paths.push(path);
                }
            }
        }
    }
    let candidates = paths
        .into_iter()
        .map(|path| {
            let display_name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.to_string_lossy().into_owned());
            let candidate_stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .unwrap_or("");
            let language = language_from_media_stem(media_stem, candidate_stem);
            let format = SubtitleFormat::from_path(&path).unwrap_or(SubtitleFormat::Other);
            let size_bytes = std::fs::metadata(&path).map(|meta| meta.len()).unwrap_or(0);
            let candidate_lower = candidate_stem.to_ascii_lowercase();
            let mut match_score = if candidate_lower == media_lower {
                100
            } else if candidate_lower.starts_with(&media_lower) {
                90
            } else {
                80
            };
            if !language.is_empty()
                && preferred.iter().any(|pref| {
                    pref == &language
                        || language.starts_with(&format!("{pref}-"))
                        || pref.starts_with(&format!("{language}-"))
                })
            {
                match_score = (match_score + 5).min(100);
            }
            ExternalSubtitleCandidate {
                uri: path.to_string_lossy().into_owned(),
                display_name,
                language,
                format,
                size_bytes,
                match_score,
            }
        })
        .collect();
    SubtitleDiscoveryResult {
        candidates,
        scanned_directories,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subtitle_enums_roundtrip() {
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
            SubtitleFormat::from_path(Path::new("a.SRT")),
            Some(SubtitleFormat::Srt)
        );
        assert_eq!(SubtitleAlignment::default(), SubtitleAlignment::Bottom);
        for alignment in SubtitleAlignment::ALL {
            assert_eq!(
                alignment.as_str().parse::<SubtitleAlignment>().unwrap(),
                alignment
            );
        }
        for preset in SubtitleStylePreset::ALL {
            assert_eq!(
                preset.as_str().parse::<SubtitleStylePreset>().unwrap(),
                preset
            );
            assert!(preset.style().validate().is_ok());
        }
        assert_eq!(SubtitleStylePreset::default(), SubtitleStylePreset::Default);

        // Enum identifiers and preset style values mirror the merged
        // mobile-core subtitle models.
        assert_eq!(
            SubtitleFormat::ALL.len(),
            lumina_mobile_core::SubtitleFormat::ALL.len()
        );
        for (ours, theirs) in SubtitleFormat::ALL
            .into_iter()
            .zip(lumina_mobile_core::SubtitleFormat::ALL)
        {
            assert_eq!(ours.as_str(), theirs.as_str());
        }
        for (ours, theirs) in SubtitleAlignment::ALL
            .into_iter()
            .zip(lumina_mobile_core::SubtitleAlignment::ALL)
        {
            assert_eq!(ours.as_str(), theirs.as_str());
        }
        for (ours, theirs) in SubtitleStylePreset::ALL
            .into_iter()
            .zip(lumina_mobile_core::BASIC_SUBTITLE_STYLE_PRESETS)
        {
            assert_eq!(ours.as_str(), theirs.as_str());
            let ours_style = ours.style();
            let theirs_style = theirs.style();
            assert_eq!(ours_style.font_family, theirs_style.font_family);
            assert_eq!(
                ours_style.font_scale_percent,
                theirs_style.font_scale_percent
            );
            assert_eq!(ours_style.text_color_rgb, theirs_style.text_color_rgb);
            assert_eq!(
                ours_style.background_color_rgb,
                theirs_style.background_color_rgb
            );
            assert_eq!(
                ours_style.background_opacity_percent,
                theirs_style.background_opacity_percent
            );
            assert_eq!(ours_style.outline_color_rgb, theirs_style.outline_color_rgb);
            assert_eq!(ours_style.outline_enabled, theirs_style.outline_enabled);
            assert_eq!(ours_style.bold, theirs_style.bold);
            assert_eq!(ours_style.italic, theirs_style.italic);
            assert_eq!(
                ours_style.alignment.as_str(),
                theirs_style.alignment.as_str()
            );
            assert_eq!(
                ours_style.vertical_margin_percent,
                theirs_style.vertical_margin_percent
            );
            assert!(ours_style.validate().is_ok());
        }
    }

    #[test]
    fn style_config_roundtrip_and_validation() {
        let config = SubtitleConfig {
            scale: 1.5,
            pos: 80,
            color: "#FFEE00".to_string(),
            border_size: 3.0,
            border_color: "#CC000000".to_string(),
            bg_opacity: 0.25,
            bold: true,
            ..SubtitleConfig::default()
        };
        let style = SubtitleStyle::from_config(&config);
        assert_eq!(style.font_scale_percent, 150.0);
        assert_eq!(style.text_color_rgb, 0x00FF_EE00);
        assert_eq!(style.outline_color_rgb, 0x0000_0000);
        assert!(style.outline_enabled);
        assert_eq!(style.background_opacity_percent, 25.0);
        assert!(style.bold);
        assert_eq!(style.alignment, SubtitleAlignment::Bottom);
        assert_eq!(style.vertical_margin_percent, 10.0);
        let mut applied = SubtitleConfig::default();
        style.apply_to_config(&mut applied);
        assert_eq!(applied.scale, 1.5);
        assert_eq!(applied.pos, 80);
        assert_eq!(applied.color, "#FFEE00");
        assert_eq!(applied.border_size, 3.0);
        assert_eq!(applied.bg_opacity, 0.25);
        assert!(applied.bold);

        let mut invalid = style.clone();
        invalid.font_scale_percent = 301.0;
        assert!(invalid.validate().is_err());
        invalid = style.clone();
        invalid.text_color_rgb = 0x0100_0000;
        assert!(invalid.validate().is_err());

        // Boundary: shared SubtitleConfig clamps scale to 250%, so 250 passes
        // and 251/300 are rejected instead of silently clamped after save.
        let mut boundary = style.clone();
        boundary.font_scale_percent = 250.0;
        assert!(boundary.validate().is_ok());
        boundary.font_scale_percent = 251.0;
        assert!(boundary.validate().is_err());
        boundary.font_scale_percent = 300.0;
        assert!(boundary.validate().is_err());

        assert!(is_supported_subtitle_path(Path::new("a.srt")));
        assert!(is_supported_subtitle_path(Path::new("a.VTT")));
        assert!(is_supported_subtitle_path(Path::new("a.ass")));
        assert!(is_supported_subtitle_path(Path::new("a.ssa")));
        assert!(!is_supported_subtitle_path(Path::new("a.sub")));
        assert!(!is_supported_subtitle_path(Path::new("a.txt")));
    }

    #[test]
    fn sandbox_path_and_language_helpers() {
        assert!(resolve_sandbox_path(" ").is_err());
        assert!(resolve_sandbox_path("relative/a.srt").is_err());
        assert!(resolve_sandbox_path("/data/a/../b.srt").is_err());
        assert!(resolve_sandbox_path("https://example.com/a.srt").is_err());
        let path = resolve_sandbox_path("file:///data/dir/movie%20en.srt").unwrap();
        assert_eq!(path, PathBuf::from("/data/dir/movie en.srt"));
        assert_eq!(language_from_filename(Path::new("/a/movie.en.srt")), "en");
        assert_eq!(
            language_from_filename(Path::new("/a/movie.zh-hans.ass")),
            "zh-hans"
        );
        assert_eq!(
            language_from_filename(Path::new("/a/movie.en.forced.vtt")),
            "en"
        );
        assert_eq!(language_from_filename(Path::new("/a/movie.srt")), "");
    }
}
