//! External subtitle discovery, parsing, basic styling and active-cue state for
//! the iOS/iPadOS bridge.
//!
//! This module is pure Rust and host-testable: discovery uses
//! [`lumina_core::playlist::discover_external_subtitles`] for sidecar files
//! next to the media path plus optional host-approved extra search paths,
//! parsing goes through [`lumina_core::SubtitleDocument`] (SRT, WebVTT, ASS/SSA
//! with ASS override tags stripped by the core parser), and style/DTO values
//! are converted to/from the shared `lumina-mobile-core` subtitle models.
//!
//! The active cue is computed by Rust from the playback position carried in
//! `PlayerSnapshot`/position host events so the Swift host only renders the
//! current cue from the additive snapshot fields (no cue math duplicated in
//! Swift).

use std::collections::HashSet;
use std::fmt;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use lumina_core::config::SubtitleConfig;
use lumina_core::playlist::discover_external_subtitles;
use lumina_core::subtitles::{SubtitleDocument, SubtitleFormat as CoreSubtitleFormat};
use lumina_mobile_core::models::{
    ExternalSubtitleCandidate, SubtitleAlignment, SubtitleDiscoveryResult,
    SubtitleFormat as MobileSubtitleFormat, SubtitleStyle,
};
use serde::{Deserialize, Serialize};

/// Preferred vertical subtitle alignment on the wire (snake_case).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubtitleAlignmentDto {
    /// Anchored near the bottom of the viewport.
    #[default]
    Bottom,
    /// Centered vertically.
    Middle,
    /// Anchored near the top of the viewport.
    Top,
}

impl SubtitleAlignmentDto {
    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bottom => "bottom",
            Self::Middle => "middle",
            Self::Top => "top",
        }
    }

    fn from_model(alignment: SubtitleAlignment) -> Self {
        match alignment {
            SubtitleAlignment::Bottom => Self::Bottom,
            SubtitleAlignment::Middle => Self::Middle,
            SubtitleAlignment::Top => Self::Top,
        }
    }

    fn to_model(self) -> SubtitleAlignment {
        match self {
            Self::Bottom => SubtitleAlignment::Bottom,
            Self::Middle => SubtitleAlignment::Middle,
            Self::Top => SubtitleAlignment::Top,
        }
    }

    fn from_margin(margin_percent: f64) -> Self {
        if margin_percent >= 30.0 {
            Self::Top
        } else if margin_percent >= 10.0 {
            Self::Middle
        } else {
            Self::Bottom
        }
    }
}

impl fmt::Display for SubtitleAlignmentDto {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for SubtitleAlignmentDto {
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

/// Maximum iOS font scale percentage persisted through core `SubtitleConfig`
/// (`scale` is clamped to `0.5..=2.5`).
pub const IOS_SUBTITLE_MAX_FONT_SCALE_PERCENT: f64 = 250.0;

/// Maximum iOS background box opacity percentage persisted through core
/// `SubtitleConfig` (`bg_opacity` is clamped to `0.0..=0.85`).
pub const IOS_SUBTITLE_MAX_BG_OPACITY_PERCENT: f64 = 85.0;

/// Basic platform-neutral subtitle style set serialized with the shared
/// `lumina-mobile-core` schema keys (`font_scale_percent`,
/// `text_color_rgb`, `background_opacity_percent`, `outline_enabled`, ...).
///
/// iOS clamps the advertised DTO/UI ranges to the core `SubtitleConfig`
/// persistence caps (scale `50..=250`, background opacity `0..=85`) so values
/// survive config.toml round-trips without reverting on relaunch.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyleDto {
    /// Optional font family name; empty = platform default.
    pub font_family: String,
    /// Font scale percentage relative to platform default (`50..=250` on iOS,
    /// matching the persisted core `SubtitleConfig.scale` cap).
    pub font_scale_percent: f64,
    /// Primary text color as 24-bit RGB.
    pub text_color_rgb: u32,
    /// Background box color as 24-bit RGB.
    pub background_color_rgb: u32,
    /// Background box opacity percentage (`0..=85` on iOS, matching the
    /// persisted core `SubtitleConfig.bg_opacity` cap).
    pub background_opacity_percent: f64,
    /// Outline color as 24-bit RGB.
    pub outline_color_rgb: u32,
    /// Whether an outline/shadow is requested.
    pub outline_enabled: bool,
    /// Bold text.
    pub bold: bool,
    /// Italic text.
    pub italic: bool,
    /// Derived vertical alignment from `vertical_margin_percent`.
    pub alignment: SubtitleAlignmentDto,
    /// Vertical viewport margin percentage (`0..=50`).
    pub vertical_margin_percent: f64,
}

impl Default for SubtitleStyleDto {
    fn default() -> Self {
        Self::from_model(&SubtitleStyle::default())
    }
}

impl SubtitleStyleDto {
    /// Convert from the shared mobile-core subtitle style model.
    pub fn from_model(style: &SubtitleStyle) -> Self {
        Self {
            font_family: style.font_family.clone(),
            font_scale_percent: style.font_scale_percent,
            text_color_rgb: style.text_color_rgb & 0x00FF_FFFF,
            background_color_rgb: style.background_color_rgb & 0x00FF_FFFF,
            background_opacity_percent: style.background_opacity_percent,
            outline_color_rgb: style.outline_color_rgb & 0x00FF_FFFF,
            outline_enabled: style.outline_enabled,
            bold: style.bold,
            italic: style.italic,
            alignment: SubtitleAlignmentDto::from_model(style.alignment),
            vertical_margin_percent: style.vertical_margin_percent,
        }
        .clamped()
    }

    /// Convert to the shared mobile-core subtitle style model.
    pub fn to_model(&self) -> SubtitleStyle {
        let clamped = self.clone().clamped();
        SubtitleStyle {
            font_family: clamped.font_family,
            font_scale_percent: clamped.font_scale_percent,
            text_color_rgb: clamped.text_color_rgb,
            background_color_rgb: clamped.background_color_rgb,
            background_opacity_percent: clamped.background_opacity_percent,
            outline_color_rgb: clamped.outline_color_rgb,
            outline_enabled: clamped.outline_enabled,
            bold: clamped.bold,
            italic: clamped.italic,
            alignment: clamped.alignment.to_model(),
            vertical_margin_percent: clamped.vertical_margin_percent,
        }
    }

    /// Clamp finite ranges/colors into the shared mobile contract ranges and
    /// derive `alignment` from the vertical margin.
    pub fn clamped(mut self) -> Self {
        let defaults = SubtitleStyle::default();
        if !self.font_scale_percent.is_finite() {
            self.font_scale_percent = defaults.font_scale_percent;
        }
        self.font_scale_percent = round2(
            self.font_scale_percent
                .clamp(50.0, IOS_SUBTITLE_MAX_FONT_SCALE_PERCENT),
        );
        if !self.background_opacity_percent.is_finite() {
            self.background_opacity_percent = defaults.background_opacity_percent;
        }
        self.background_opacity_percent = round2(
            self.background_opacity_percent
                .clamp(0.0, IOS_SUBTITLE_MAX_BG_OPACITY_PERCENT),
        );
        if !self.vertical_margin_percent.is_finite() {
            self.vertical_margin_percent = defaults.vertical_margin_percent;
        }
        self.vertical_margin_percent = round2(self.vertical_margin_percent.clamp(0.0, 50.0));
        self.alignment = SubtitleAlignmentDto::from_margin(self.vertical_margin_percent);
        self.text_color_rgb &= 0x00FF_FFFF;
        self.background_color_rgb &= 0x00FF_FFFF;
        self.outline_color_rgb &= 0x00FF_FFFF;
        self.font_family = self.font_family.trim().to_string();
        self
    }

    /// Build a style DTO from the shared core `[subtitles]` config.
    pub fn from_core_config(config: &SubtitleConfig) -> Self {
        let margin = round2(((100.0 - f64::from(config.pos.min(100))) / 2.0).clamp(0.0, 50.0));
        Self {
            font_family: config.font.trim().to_string(),
            font_scale_percent: round2(
                (f64::from(config.scale) * 100.0).clamp(50.0, IOS_SUBTITLE_MAX_FONT_SCALE_PERCENT),
            ),
            text_color_rgb: parse_hex_rgb(&config.color).unwrap_or(0x00FF_FFFF),
            // The shared core SubtitleConfig has no background RGB field; the
            // iOS overlay keeps the mobile contract default black box color.
            background_color_rgb: 0x0000_0000,
            background_opacity_percent: round2(
                (f64::from(config.bg_opacity) * 100.0)
                    .clamp(0.0, IOS_SUBTITLE_MAX_BG_OPACITY_PERCENT),
            ),
            outline_color_rgb: parse_hex_rgb(&config.border_color).unwrap_or(0x0000_0000),
            outline_enabled: config.border_size > 0.0,
            bold: config.bold,
            italic: false,
            alignment: SubtitleAlignmentDto::from_margin(margin),
            vertical_margin_percent: margin,
        }
        .clamped()
    }

    /// Apply this style onto the shared core `[subtitles]` config fields that
    /// the core contract persists (`scale`, `pos`, `color`, `border_size`,
    /// `border_color`, `bg_opacity`, `bold`, `font`). Callers should run
    /// `Config::validate()` after applying.
    pub fn apply_to_core_config(&self, config: &mut SubtitleConfig) {
        let style = self.clone().clamped();
        if !style.font_family.is_empty() {
            config.font = style.font_family;
        }
        config.scale = ((style.font_scale_percent / 100.0) as f32).clamp(0.5, 2.5);
        let pos = (100.0 - 2.0 * style.vertical_margin_percent)
            .round()
            .clamp(0.0, 100.0);
        config.pos = pos as u8;
        config.color = rgb_to_hex(style.text_color_rgb);
        config.border_size = if style.outline_enabled {
            if config.border_size > 0.0 {
                config.border_size.clamp(0.1, 6.0)
            } else {
                2.5
            }
        } else {
            0.0
        };
        config.border_color = format!("#CC{:06X}", style.outline_color_rgb & 0x00FF_FFFF);
        config.bg_opacity = ((style.background_opacity_percent / 100.0) as f32).clamp(0.0, 0.85);
        config.bold = style.bold;
    }
}

/// One discovered external subtitle candidate serialized per the mobile
/// contract (`uri`, `display_name`, `language`, `format`, `size_bytes`,
/// `match_score`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ExternalSubtitleCandidateDto {
    pub uri: String,
    pub display_name: String,
    #[serde(default)]
    pub language: String,
    pub format: String,
    #[serde(default)]
    pub size_bytes: u64,
    #[serde(default)]
    pub match_score: u8,
}

impl ExternalSubtitleCandidateDto {
    fn from_model(candidate: ExternalSubtitleCandidate) -> Self {
        Self {
            uri: candidate.uri,
            display_name: candidate.display_name,
            language: candidate.language,
            format: candidate.format.as_str().to_string(),
            size_bytes: candidate.size_bytes,
            match_score: candidate.match_score,
        }
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Result of external subtitle discovery.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SubtitleDiscoveryResultDto {
    #[serde(default)]
    pub candidates: Vec<ExternalSubtitleCandidateDto>,
    #[serde(default)]
    pub scanned_directories: u32,
    /// True when at least one media/extra search directory existed but could
    /// not be enumerated due to denied filesystem access (for example a
    /// document-picker file-only security scope on iOS). Swift surfaces a
    /// localized warning directing users to explicit file/folder import.
    #[serde(default, skip_serializing_if = "is_false")]
    pub directory_access_denied: bool,
}

impl SubtitleDiscoveryResultDto {
    fn from_model(result: SubtitleDiscoveryResult) -> Self {
        Self {
            candidates: result
                .candidates
                .into_iter()
                .map(ExternalSubtitleCandidateDto::from_model)
                .collect(),
            scanned_directories: result.scanned_directories,
            directory_access_denied: false,
        }
    }
}

/// Active subtitle cue computed by Rust from the playback position.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveSubtitleCueDto {
    pub index: usize,
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

/// Additive snapshot projection of the active external subtitle document.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SubtitleOverlaySnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_path: Option<String>,
    pub format: String,
    pub cue_count: usize,
    pub revision: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_cue: Option<ActiveSubtitleCueDto>,
}

/// Summary returned when an external subtitle file is loaded and parsed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleLoadSummary {
    pub path: PathBuf,
    pub format: String,
    pub cue_count: usize,
    pub revision: u64,
}

/// Projection consumed by the bridge snapshot builder.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleProjection {
    pub style: SubtitleStyleDto,
    pub overlay: Option<SubtitleOverlaySnapshot>,
    pub candidates: Vec<ExternalSubtitleCandidateDto>,
}

/// Subtitle overlay failure surfaced as a warning OSD instead of a success
/// message.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubtitleOverlayError {
    /// The subtitle file does not exist or cannot be read.
    NotFound(String),
    /// The file extension/content is not a supported subtitle format.
    UnsupportedFormat(String),
    /// The file could not be parsed.
    ParseFailed(String),
}

impl fmt::Display for SubtitleOverlayError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotFound(detail) => write!(formatter, "subtitle file not found: {detail}"),
            Self::UnsupportedFormat(detail) => {
                write!(formatter, "unsupported subtitle format: {detail}")
            }
            Self::ParseFailed(detail) => write!(formatter, "failed to parse subtitle: {detail}"),
        }
    }
}

impl std::error::Error for SubtitleOverlayError {}

#[derive(Debug, Clone)]
struct LoadedSubtitleOverlay {
    path: PathBuf,
    format: MobileSubtitleFormat,
    document: SubtitleDocument,
    revision: u64,
}

/// Mutable subtitle overlay state owned by [`crate::IosBackend`].
#[derive(Debug, Clone)]
pub struct SubtitleOverlayState {
    style: SubtitleStyleDto,
    document: Option<LoadedSubtitleOverlay>,
    candidates: Vec<ExternalSubtitleCandidateDto>,
    revision: u64,
}

impl Default for SubtitleOverlayState {
    fn default() -> Self {
        Self::new()
    }
}

impl SubtitleOverlayState {
    /// Empty state with the shared default subtitle style.
    pub fn new() -> Self {
        Self {
            style: SubtitleStyleDto::default(),
            document: None,
            candidates: Vec::new(),
            revision: 0,
        }
    }

    /// Current style DTO.
    pub fn style(&self) -> SubtitleStyleDto {
        self.style.clone()
    }

    /// Replace the style with a clamped DTO.
    pub fn set_style(&mut self, style: SubtitleStyleDto) -> SubtitleStyleDto {
        let clamped = style.clamped();
        self.style = clamped.clone();
        clamped
    }

    /// Initialize the style from the persisted core `[subtitles]` config.
    pub fn set_initial_config(&mut self, config: &SubtitleConfig) {
        self.style = SubtitleStyleDto::from_core_config(config);
    }

    /// Update the style from the shared core `[subtitles]` config (used when
    /// the core controller sends `UpdateSubtitleStyle`).
    pub fn apply_core_config(&mut self, config: &SubtitleConfig) {
        self.style = SubtitleStyleDto::from_core_config(config);
    }

    /// Monotonic subtitle document revision (changes on load/clear).
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Currently loaded external subtitle path, if any.
    pub fn loaded_path(&self) -> Option<&Path> {
        self.document.as_ref().map(|loaded| loaded.path.as_path())
    }

    /// Discover sidecar subtitles for a media path plus optional extra search
    /// paths/scopes. Uses `lumina_core::playlist::discover_external_subtitles`
    /// for the media's own directory and filters extra paths to supported
    /// subtitle extensions.
    pub fn discover(
        &mut self,
        media_uri: &str,
        extra_search_paths: &[String],
        preferred_languages: &[String],
    ) -> SubtitleDiscoveryResultDto {
        let media_path = path_from_uri(media_uri);
        let media_stem = media_path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let preferred: Vec<String> = preferred_languages
            .iter()
            .map(|language| language.trim().to_ascii_lowercase())
            .filter(|language| !language.is_empty())
            .collect();

        let mut scanned_directories = 0u32;
        let mut directory_access_denied = false;
        let mut seen: HashSet<String> = HashSet::new();
        let mut models: Vec<ExternalSubtitleCandidate> = Vec::new();

        if !media_uri.trim().is_empty() {
            if let Some(parent) = media_path.parent() {
                let dir = if parent.as_os_str().is_empty() {
                    Path::new(".")
                } else {
                    parent
                };
                if dir.is_dir() {
                    scanned_directories += 1;
                    if std::fs::read_dir(dir)
                        .err()
                        .is_some_and(|err| err.kind() == std::io::ErrorKind::PermissionDenied)
                    {
                        directory_access_denied = true;
                    }
                }
            }
            for path in discover_external_subtitles(&media_path) {
                if let Some(candidate) =
                    candidate_for_path(&path, &media_path, &media_stem, &preferred, false)
                    && seen.insert(candidate.uri.clone())
                {
                    models.push(candidate);
                }
            }
        }

        for raw_extra in extra_search_paths {
            if raw_extra.trim().is_empty() {
                continue;
            }
            let extra_path = path_from_uri(raw_extra);
            if extra_path.is_dir() {
                scanned_directories += 1;
                let mut paths: Vec<PathBuf> = match std::fs::read_dir(&extra_path) {
                    Ok(entries) => entries
                        .flatten()
                        .map(|entry| entry.path())
                        .filter(|path| {
                            path.is_file() && CoreSubtitleFormat::from_path(path).is_some()
                        })
                        .collect(),
                    Err(err) => {
                        if err.kind() == std::io::ErrorKind::PermissionDenied {
                            directory_access_denied = true;
                        }
                        Vec::new()
                    }
                };
                paths.sort_by(|a, b| a.to_string_lossy().cmp(&b.to_string_lossy()));
                for path in paths {
                    if let Some(candidate) =
                        candidate_for_path(&path, &media_path, &media_stem, &preferred, true)
                        && seen.insert(candidate.uri.clone())
                    {
                        models.push(candidate);
                    }
                }
            } else if extra_path.is_file()
                && CoreSubtitleFormat::from_path(&extra_path).is_some()
                && let Some(candidate) =
                    candidate_for_path(&extra_path, &media_path, &media_stem, &preferred, true)
                && seen.insert(candidate.uri.clone())
            {
                models.push(candidate);
            }
        }

        let result = SubtitleDiscoveryResult {
            candidates: models,
            scanned_directories,
        };
        let mut dto = SubtitleDiscoveryResultDto::from_model(result);
        dto.directory_access_denied = directory_access_denied;
        self.candidates = dto.candidates.clone();
        dto
    }

    /// Parse and activate an external subtitle file through
    /// `lumina_core::SubtitleDocument`. ASS/SSA override tags are stripped by
    /// the core parser.
    pub fn load_path(&mut self, path: &Path) -> Result<SubtitleLoadSummary, SubtitleOverlayError> {
        if !path.is_file() {
            return Err(SubtitleOverlayError::NotFound(path.display().to_string()));
        }
        let format = CoreSubtitleFormat::from_path(path)
            .ok_or_else(|| SubtitleOverlayError::UnsupportedFormat(path.display().to_string()))?;
        let document = SubtitleDocument::from_path(path, None).map_err(|err| {
            SubtitleOverlayError::ParseFailed(format!("{}: {err}", path.display()))
        })?;
        let cue_count = document.len();
        let mobile_format = mobile_format_from_core(format);
        self.revision = self.revision.wrapping_add(1);
        let revision = self.revision;
        self.document = Some(LoadedSubtitleOverlay {
            path: path.to_path_buf(),
            format: mobile_format,
            document,
            revision,
        });
        Ok(SubtitleLoadSummary {
            path: path.to_path_buf(),
            format: mobile_format.as_str().to_string(),
            cue_count,
            revision,
        })
    }

    /// Clear the active external subtitle document (keeping candidates and
    /// style). Returns true when a document was cleared.
    pub fn clear_document(&mut self) -> bool {
        if self.document.take().is_some() {
            self.revision = self.revision.wrapping_add(1);
            true
        } else {
            false
        }
    }

    /// Clear the active external subtitle document and cached candidates when
    /// media changes. Style is preserved and the document revision is bumped
    /// when a subtitle was active.
    pub fn reset_for_media_change(&mut self) {
        if self.document.take().is_some() {
            self.revision = self.revision.wrapping_add(1);
        }
        self.candidates.clear();
    }

    /// Snapshot projection at `position_secs` (playback position from the core
    /// controller).
    pub fn projection_at(&self, position_secs: f64) -> SubtitleProjection {
        let overlay = self.document.as_ref().map(|loaded| {
            let active_cue = if position_secs.is_finite() {
                loaded
                    .document
                    .active_cue(position_secs)
                    .map(|(index, cue)| ActiveSubtitleCueDto {
                        index,
                        start_secs: cue.start_secs,
                        end_secs: cue.end_secs,
                        text: cue.text.clone(),
                    })
            } else {
                None
            };
            SubtitleOverlaySnapshot {
                active_path: Some(loaded.path.to_string_lossy().into_owned()),
                format: loaded.format.as_str().to_string(),
                cue_count: loaded.document.len(),
                revision: loaded.revision,
                active_cue,
            }
        });
        SubtitleProjection {
            style: self.style.clone(),
            overlay,
            candidates: self.candidates.clone(),
        }
    }
}

fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

fn rgb_to_hex(rgb: u32) -> String {
    format!("#{:06X}", rgb & 0x00FF_FFFF)
}

fn parse_hex_rgb(value: &str) -> Option<u32> {
    let hex = value.trim().trim_start_matches('#');
    let rgb = if hex.len() == 8 {
        &hex[2..]
    } else if hex.len() == 6 {
        hex
    } else {
        return None;
    };
    u32::from_str_radix(rgb, 16)
        .ok()
        .map(|value| value & 0x00FF_FFFF)
}

fn mobile_format_from_core(format: CoreSubtitleFormat) -> MobileSubtitleFormat {
    match format {
        CoreSubtitleFormat::Srt => MobileSubtitleFormat::Srt,
        CoreSubtitleFormat::Vtt => MobileSubtitleFormat::WebVtt,
        CoreSubtitleFormat::Ass => MobileSubtitleFormat::Ass,
        CoreSubtitleFormat::Ssa => MobileSubtitleFormat::Ssa,
    }
}

/// Convert a `file://` URI or plain path into a filesystem path.
pub fn path_from_uri(value: &str) -> PathBuf {
    let trimmed = value.trim();
    if let Some(rest) = trimmed.strip_prefix("file://") {
        let rest = rest.strip_prefix("localhost").unwrap_or(rest);
        PathBuf::from(percent_decode(rest))
    } else {
        PathBuf::from(trimmed)
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_nibble(bytes[index + 1]), hex_nibble(bytes[index + 2]))
        {
            output.push((high << 4) | low);
            index += 3;
            continue;
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn candidate_for_path(
    path: &Path,
    media_path: &Path,
    media_stem: &str,
    preferred_languages: &[String],
    is_extra: bool,
) -> Option<ExternalSubtitleCandidate> {
    let format = CoreSubtitleFormat::from_path(path).map(mobile_format_from_core)?;
    let display_name = path.file_name()?.to_string_lossy().into_owned();
    if display_name.trim().is_empty() {
        return None;
    }
    let uri = path.to_string_lossy().into_owned();
    let language = detect_language(path, media_stem);
    let size_bytes = std::fs::metadata(path).map(|meta| meta.len()).unwrap_or(0);
    let mut score = if is_extra { 50u8 } else { 70u8 };
    if !media_stem.is_empty() {
        let candidate_stem = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        if candidate_stem == media_stem {
            score = 100;
        } else if candidate_stem.starts_with(&format!("{media_stem}."))
            || candidate_stem.starts_with(&format!("{media_stem}_"))
            || candidate_stem.starts_with(&format!("{media_stem}-"))
        {
            score = if is_extra { 80 } else { 90 };
        } else if is_extra {
            let _ = media_path;
        }
    }
    if !language.is_empty()
        && preferred_languages
            .iter()
            .any(|preferred| preferred == &language.to_ascii_lowercase())
    {
        score = score.saturating_add(10).min(100);
    }
    Some(ExternalSubtitleCandidate {
        uri,
        display_name,
        language,
        format,
        size_bytes,
        match_score: score,
    })
}

fn detect_language(path: &Path, media_stem: &str) -> String {
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    let remainder = if !media_stem.is_empty() && stem.starts_with(media_stem) {
        &stem[media_stem.len()..]
    } else {
        stem.as_str()
    };
    for token in remainder.split(['.', '_', '-', ' ']) {
        let token = token.trim();
        if token.is_empty() {
            continue;
        }
        let language = match token {
            "en" | "eng" | "english" => "en",
            "zh" | "zho" | "chi" | "chs" | "cht" | "zhhans" | "zhhant" | "chinese" => "zh",
            "ja" | "jpn" | "jp" | "japanese" => "ja",
            "ko" | "kor" | "korean" => "ko",
            "es" | "spa" | "spanish" => "es",
            "fr" | "fra" | "fre" | "french" => "fr",
            "de" | "deu" | "ger" | "german" => "de",
            "ru" | "rus" | "russian" => "ru",
            "pt" | "por" | "portuguese" => "pt",
            "it" | "ita" | "italian" => "it",
            "ar" | "ara" | "arabic" => "ar",
            _ => continue,
        };
        return language.to_string();
    }
    String::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn style_dto_round_trips_supported_core_config_fields() {
        let style = SubtitleStyleDto {
            font_family: "Helvetica".to_string(),
            font_scale_percent: 150.0,
            text_color_rgb: 0x00FF_EE00,
            background_color_rgb: 0x0000_0000,
            background_opacity_percent: 60.0,
            outline_color_rgb: 0x0012_3456,
            outline_enabled: true,
            bold: true,
            italic: false,
            alignment: SubtitleAlignmentDto::Bottom,
            vertical_margin_percent: 12.0,
        }
        .clamped();
        let mut config = SubtitleConfig::default();
        style.apply_to_core_config(&mut config);
        config.validate();
        let round_tripped = SubtitleStyleDto::from_core_config(&config);
        assert_eq!(round_tripped.font_family, "Helvetica");
        assert_eq!(round_tripped.font_scale_percent, 150.0);
        assert_eq!(round_tripped.text_color_rgb, 0x00FF_EE00);
        assert_eq!(round_tripped.background_opacity_percent, 60.0);
        assert_eq!(round_tripped.outline_color_rgb, 0x0012_3456);
        assert!(round_tripped.outline_enabled);
        assert!(round_tripped.bold);
        assert_eq!(round_tripped.vertical_margin_percent, 12.0);
        assert_eq!(round_tripped.alignment, SubtitleAlignmentDto::Middle);
        assert!(round_tripped.to_model().validate().is_ok());
        // Mobile-core model conversion round-trip preserves RGB/boolean fields.
        let model = style.to_model();
        let back = SubtitleStyleDto::from_model(&model);
        assert_eq!(back.text_color_rgb, style.text_color_rgb);
        assert_eq!(back.background_color_rgb, style.background_color_rgb);
        assert_eq!(back.vertical_margin_percent, style.vertical_margin_percent);
    }

    #[test]
    fn style_dto_clamps_invalid_values_and_derives_alignment() {
        let style = SubtitleStyleDto {
            font_scale_percent: f64::NAN,
            text_color_rgb: 0xFFFF_FFFF,
            background_opacity_percent: 200.0,
            outline_color_rgb: 0xFFFF_FFFF,
            vertical_margin_percent: 99.0,
            ..SubtitleStyleDto::default()
        }
        .clamped();
        assert_eq!(style.font_scale_percent, 100.0);
        assert_eq!(style.text_color_rgb, 0x00FF_FFFF);
        assert_eq!(style.background_opacity_percent, 85.0);
        assert_eq!(style.outline_color_rgb, 0x00FF_FFFF);
        assert_eq!(style.vertical_margin_percent, 50.0);
        assert_eq!(style.alignment, SubtitleAlignmentDto::Top);
    }

    #[test]
    fn style_dto_clamps_to_ios_persisted_config_caps() {
        let style = SubtitleStyleDto {
            font_scale_percent: 300.0,
            background_opacity_percent: 100.0,
            ..SubtitleStyleDto::default()
        }
        .clamped();
        assert_eq!(
            style.font_scale_percent,
            IOS_SUBTITLE_MAX_FONT_SCALE_PERCENT
        );
        assert_eq!(
            style.background_opacity_percent,
            IOS_SUBTITLE_MAX_BG_OPACITY_PERCENT
        );
        let mut config = SubtitleConfig::default();
        style.apply_to_core_config(&mut config);
        config.validate();
        assert_eq!(config.scale, 2.5);
        assert_eq!(config.bg_opacity, 0.85);
        let round_tripped = SubtitleStyleDto::from_core_config(&config);
        assert_eq!(round_tripped.font_scale_percent, 250.0);
        assert_eq!(round_tripped.background_opacity_percent, 85.0);
    }

    #[test]
    fn path_from_uri_handles_file_uris_and_plain_paths() {
        assert_eq!(
            path_from_uri("file:///sandbox/my%20movie.srt"),
            PathBuf::from("/sandbox/my movie.srt")
        );
        assert_eq!(
            path_from_uri("/sandbox/movie.srt"),
            PathBuf::from("/sandbox/movie.srt")
        );
    }
}
