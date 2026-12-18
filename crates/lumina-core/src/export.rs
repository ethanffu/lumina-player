//! Clip / GIF / WebP export and contact-sheet generation helpers.
//!
//! All logic here is pure Rust; `ffmpeg` is invoked as an optional external
//! CLI. Command builders are deterministic and testable without spawning a
//! process.
//!
//! Output paths come in two pairings:
//! - Reserved exports pair [`reserve_export_file_path`] /
//!   [`reserve_contact_sheet_file_path`] with
//!   [`run_ffmpeg_export_reserved_with_progress`] or
//!   [`run_contact_sheet_export_reserved`]. The [`ExportReservation`] retains
//!   the open file handle from exclusive creation, rejects symlink or modified
//!   replacements, and verifies handle identity before publication or cleanup.
//! - Raw exports pair caller-selected output paths with
//!   [`run_ffmpeg_export`], [`run_ffmpeg_export_with_progress`],
//!   [`run_contact_sheet_export`], or [`compose_contact_sheet_png`]. These use
//!   noclobber publication and must not be given a reserved placeholder.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::OpenOptions;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::thread::JoinHandle;
use std::time::{Duration, Instant, SystemTime};

use image::{ImageFormat, Rgba, RgbaImage};
use same_file::Handle as FileHandle;
use serde::{Deserialize, Serialize};

use crate::backend::VideoRotation;
use crate::config::{
    SubtitleConfig, bg_opacity_to_mpv_color, normalize_hex_color, screenshot_timestamp,
};
use crate::contact_sheet_text::draw_text;
use crate::platform_capabilities::{PlatformCapabilities, platform_capabilities};
use crate::process::{
    PIPE_DRAIN_TIMEOUT, PIPE_KILLED_DRAIN_TIMEOUT, STDERR_CAPTURE_LIMIT, find_configured_binary,
    find_first_binary_in_search_paths, isolate_process_group, kill_process_tree,
    platform_helper_dirs, spawn_bounded_reader,
};
use crate::subtitles::{SUBTITLE_CODEPAGE_AUTO, normalize_codepage};

/// Maximum stdout bytes buffered from ffmpeg (frame extraction pipes PNG data).
const MAX_STDOUT_BYTES: usize = 32 * 1024 * 1024;
/// Maximum bytes retained for a single `-progress pipe:1` line.
const MAX_PROGRESS_LINE_BYTES: usize = 4096;

/// Default bounded timeout for an ffmpeg clip export.
pub const EXPORT_TIMEOUT_SECS: u64 = 300;
/// Default bounded timeout for a contact-sheet generation job.
pub const CONTACT_SHEET_TIMEOUT_SECS: u64 = 180;

/// Output formats offered by the clip exporter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExportFormat {
    /// Lossless stream copy (`-c copy`) of the selected A-B range.
    CopyVideo,
    /// Frame-accurate H.264/AAC MP4 re-encode (`libx264` + `aac`).
    EncodeMp4,
    /// Audio-only extraction.
    AudioOnly,
    /// Animated GIF with a split palettegen / paletteuse graph.
    Gif,
    /// Animated WebP via libwebp.
    WebP,
}

impl ExportFormat {
    pub const ALL: [Self; 5] = [
        Self::CopyVideo,
        Self::EncodeMp4,
        Self::AudioOnly,
        Self::Gif,
        Self::WebP,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CopyVideo => "copy_video",
            Self::EncodeMp4 => "encode_mp4",
            Self::AudioOnly => "audio_only",
            Self::Gif => "gif",
            Self::WebP => "webp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::CopyVideo => "mkv",
            Self::EncodeMp4 => "mp4",
            Self::AudioOnly => "mka",
            Self::Gif => "gif",
            Self::WebP => "webp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CopyVideo => "Video Clip (MKV)",
            Self::EncodeMp4 => "Video Clip (H.264 MP4)",
            Self::AudioOnly => "Audio Only (MKA)",
            Self::Gif => "Animated GIF",
            Self::WebP => "Animated WebP",
        }
    }

    /// True when the format re-encodes video and can therefore apply video
    /// filters such as crop, rotation and subtitle burn-in.
    pub fn reencodes_video(self) -> bool {
        !matches!(self, Self::CopyVideo | Self::AudioOnly)
    }
}

impl fmt::Display for ExportFormat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for ExportFormat {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "copy_video" | "copy" | "video" | "mkv" => Ok(Self::CopyVideo),
            "encode_mp4" | "mp4" | "h264" | "h264_mp4" => Ok(Self::EncodeMp4),
            "audio_only" | "audio" | "mka" | "m4a" | "mp3" => Ok(Self::AudioOnly),
            "gif" => Ok(Self::Gif),
            "webp" => Ok(Self::WebP),
            other => Err(format!(
                "unknown export format '{other}' (expected copy_video, encode_mp4, audio_only, gif or webp)"
            )),
        }
    }
}

/// Subtitle styling carried into ffmpeg/libass burn-in.
///
/// This is a deliberate subset of [`SubtitleConfig`] that ffmpeg's
/// `subtitles` filter can apply through `force_style`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSubtitleStyle {
    pub font: String,
    pub font_size: f32,
    pub scale: f32,
    pub pos: u8,
    pub color: String,
    pub border_size: f32,
    pub border_color: String,
    pub bg_opacity: f32,
    pub bold: bool,
    /// Apply the configured style to authored ASS/SSA styles through
    /// `force_style`; when false, ASS/SSA tracks keep their authored style.
    #[serde(default)]
    pub override_ass: bool,
}

impl ExportSubtitleStyle {
    /// Capture the active primary subtitle appearance from the user configuration.
    pub fn from_config(config: &SubtitleConfig) -> Self {
        Self {
            font: config.font.clone(),
            font_size: config.font_size,
            scale: config.scale,
            pos: config.pos,
            color: config.color.clone(),
            border_size: config.border_size,
            border_color: config.border_color.clone(),
            bg_opacity: config.bg_opacity,
            bold: config.bold,
            override_ass: config.override_ass,
        }
    }

    /// Capture the secondary (bilingual) subtitle appearance from the user
    /// configuration while keeping the shared border/background settings.
    pub fn secondary_from_config(config: &SubtitleConfig) -> Self {
        Self {
            font: config.font.clone(),
            font_size: config.secondary_font_size,
            scale: config.secondary_scale,
            pos: config.secondary_pos,
            color: config.secondary_color.clone(),
            border_size: config.border_size,
            border_color: config.border_color.clone(),
            bg_opacity: config.bg_opacity,
            bold: config.secondary_bold,
            override_ass: config.override_ass,
        }
    }
}

/// Subtitle burn-in settings for re-encoded exports.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportSubtitle {
    /// Subtitle file path (an external subtitle or an extracted embedded track).
    pub path: PathBuf,
    /// Active subtitle delay in seconds; positive values display cues later.
    pub delay_secs: f64,
    /// Optional styling mapped to libass `force_style`.
    pub style: Option<ExportSubtitleStyle>,
    /// Optional input encoding label (for example `gbk` or `utf-8`); auto
    /// detection/chardet omits ffmpeg's `charenc` option.
    pub encoding: Option<String>,
}

impl ExportSubtitle {
    /// Create subtitle burn-in settings for an ordinary external file with no
    /// delay, styling overrides or explicit encoding.
    pub fn external(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            delay_secs: 0.0,
            style: None,
            encoding: None,
        }
    }
}

/// Output format for extracting an embedded subtitle track for export burn-in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EmbeddedSubtitleFormat {
    /// Convert text tracks to SubRip (`.srt`) for libass burn-in.
    #[default]
    Srt,
    /// Keep ASS/SSA styles by converting the track to `.ass`.
    Ass,
}

impl EmbeddedSubtitleFormat {
    /// Temporary file extension used for extracted tracks.
    pub fn extension(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Ass => "ass",
        }
    }

    /// True when the extracted file carries ASS/SSA styling.
    pub fn preserves_authored_style(self) -> bool {
        matches!(self, Self::Ass)
    }
}

/// Temporary subtitle file extracted from an embedded track for an export.
/// Dropping it removes the owned temporary file.
#[derive(Debug)]
pub struct ExtractedExportSubtitle {
    path: tempfile::TempPath,
}

impl ExtractedExportSubtitle {
    /// Path of the extracted subtitle file while the guard is alive.
    pub fn path(&self) -> &Path {
        self.path.as_ref()
    }
}

/// A single clip export request.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ExportRequest {
    pub input: PathBuf,
    pub output: PathBuf,
    pub start_secs: f64,
    pub end_secs: f64,
    pub format: ExportFormat,
    /// Optional primary subtitle burn-in settings for re-encoded formats.
    pub burn_subtitle: Option<ExportSubtitle>,
    /// Optional secondary (bilingual) subtitle burn-in settings rendered
    /// alongside [`Self::burn_subtitle`] for re-encoded formats.
    #[serde(default)]
    pub burn_secondary_subtitle: Option<ExportSubtitle>,
    /// Optional active numeric crop geometry (`w:h:x:y`) for re-encoded formats.
    pub video_crop: Option<String>,
    /// Active playback rotation carried into re-encoded formats.
    pub rotation: VideoRotation,
}

impl ExportRequest {
    /// Validate timing fields and return `(start, duration)` in seconds.
    pub fn timing(&self) -> Result<(f64, f64), ExportError> {
        if !self.start_secs.is_finite() || !self.end_secs.is_finite() {
            return Err(ExportError::InvalidRequest(
                "start and end time must be finite numbers".to_string(),
            ));
        }
        let start = self.start_secs.max(0.0);
        if self.end_secs <= start + 1e-3 {
            return Err(ExportError::InvalidRequest(
                "end time must be after start time".to_string(),
            ));
        }
        if self.input.as_os_str().is_empty() {
            return Err(ExportError::InvalidRequest(
                "input media path is required".to_string(),
            ));
        }
        if self.output.as_os_str().is_empty() {
            return Err(ExportError::InvalidRequest(
                "output path is required".to_string(),
            ));
        }
        Ok((start, self.end_secs - start))
    }
}

/// Errors surfaced by clip export and contact-sheet helpers.
#[derive(Debug, thiserror::Error)]
pub enum ExportError {
    #[error("ffmpeg was not found; install ffmpeg to enable clip export")]
    FfmpegNotFound,
    #[error("invalid export request: {0}")]
    InvalidRequest(String),
    #[error("export timed out after {0} seconds")]
    Timeout(u64),
    #[error("export cancelled")]
    Cancelled,
    #[error("ffmpeg failed: {0}")]
    FfmpegFailed(String),
    #[error("image error: {0}")]
    Image(String),
    #[error("i/o error: {0}")]
    Io(#[from] std::io::Error),
}

/// Detect an `ffmpeg` binary: returns `None` immediately when the active
/// [`PlatformCapabilities`] disables external ffmpeg (mobile), before probing
/// configured paths, helper directories or `PATH`.
pub fn detect_ffmpeg_binary(configured: Option<&Path>) -> Option<PathBuf> {
    detect_ffmpeg_binary_with(configured, platform_capabilities())
}

/// Capability-injected variant used by host shells and unit tests.
pub fn detect_ffmpeg_binary_with(
    configured: Option<&Path>,
    capabilities: PlatformCapabilities,
) -> Option<PathBuf> {
    if !capabilities.external_ffmpeg {
        return None;
    }
    let extra_dirs = platform_helper_dirs();
    let path_var = std::env::var_os("PATH");
    let windows = cfg!(windows);
    if let Some(path) = configured.filter(|path| !path.as_os_str().is_empty()) {
        return find_configured_binary(path, &extra_dirs, path_var.as_deref(), windows, false);
    }
    #[cfg(windows)]
    let names: &[&str] = &["ffmpeg", "ffmpeg.exe"];
    #[cfg(not(windows))]
    let names: &[&str] = &["ffmpeg"];
    find_first_binary_in_search_paths(names, &extra_dirs, path_var.as_deref(), windows)
}

fn ensure_ffmpeg_available(capabilities: PlatformCapabilities) -> Result<(), ExportError> {
    if capabilities.external_ffmpeg {
        Ok(())
    } else {
        Err(ExportError::FfmpegNotFound)
    }
}

/// Sanitize a media title into a safe filename component for exports.
pub fn sanitize_export_title(title: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    let mut chars = 0usize;
    for ch in title.trim().chars() {
        if chars >= 64 {
            break;
        }
        if ch.is_alphanumeric() {
            out.push(ch);
            last_dash = false;
            chars += 1;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
            chars += 1;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "clip".to_string()
    } else {
        trimmed.to_string()
    }
}

fn unique_output_candidate(directory: &Path, stem: &str, extension: &str, suffix: u32) -> PathBuf {
    if suffix == 0 {
        directory.join(format!("{stem}.{extension}"))
    } else {
        directory.join(format!("{stem}-{suffix}.{extension}"))
    }
}

/// An atomically reserved output path whose empty placeholder is removed only
/// if it is still the same file that was created by the reservation.
///
/// The open handle from exclusive creation stays alive for the reservation's
/// lifetime. On Unix this prevents inode reuse after unlink, so a directly
/// recreated path is detectable even when it is also an empty regular file.
#[derive(Debug)]
pub struct ExportReservation {
    path: PathBuf,
    owner: FileHandle,
    armed: bool,
}

impl ExportReservation {
    fn new(path: PathBuf, owner: FileHandle) -> Self {
        Self {
            path,
            owner,
            armed: true,
        }
    }

    /// Path of the still-owned placeholder.
    ///
    /// Pass this path to the matching reserved runner, not to the raw
    /// noclobber runners.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn owns_current_placeholder(&self) -> bool {
        let Ok(metadata) = std::fs::symlink_metadata(&self.path) else {
            return false;
        };
        if !metadata.file_type().is_file() || metadata.len() != 0 {
            return false;
        }
        FileHandle::from_path(&self.path).is_ok_and(|current| current == self.owner)
    }
}

impl Drop for ExportReservation {
    fn drop(&mut self) {
        // Ownership verification and unlink are separate filesystem
        // operations; a replacement racing between them is not prevented.
        if self.armed && self.owns_current_placeholder() {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn reserve_unique_output_path(
    directory: &Path,
    stem: &str,
    extension: &str,
) -> Result<ExportReservation, ExportError> {
    std::fs::create_dir_all(directory)?;
    let mut suffix = 0u32;
    loop {
        let candidate = unique_output_candidate(directory, stem, extension, suffix);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => match FileHandle::from_file(file) {
                Ok(owner) => return Ok(ExportReservation::new(candidate, owner)),
                Err(err) => {
                    let _ = std::fs::remove_file(&candidate);
                    return Err(ExportError::Io(err));
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                suffix = suffix.checked_add(1).ok_or_else(|| {
                    ExportError::InvalidRequest(format!(
                        "exhausted export filename suffixes for {}",
                        candidate.display()
                    ))
                })?;
            }
            Err(err) => return Err(ExportError::Io(err)),
        }
    }
}

/// Atomically reserve a sanitized, collision-free clip output path.
///
/// The returned reservation owns its empty placeholder and cleans it up if
/// dropped without successful publication. Pair it with
/// [`run_ffmpeg_export_reserved_with_progress`].
pub fn reserve_export_file_path(
    directory: &Path,
    title: &str,
    format: ExportFormat,
    time: SystemTime,
) -> Result<ExportReservation, ExportError> {
    let stem = format!(
        "{}-{}",
        sanitize_export_title(title),
        screenshot_timestamp(time)
    );
    reserve_unique_output_path(directory, &stem, format.extension())
}

/// Atomically reserve a sanitized, collision-free contact-sheet output path.
///
/// The returned reservation owns its empty placeholder and cleans it up if
/// dropped without successful publication. Pair it with
/// [`run_contact_sheet_export_reserved`].
pub fn reserve_contact_sheet_file_path(
    directory: &Path,
    title: &str,
    time: SystemTime,
) -> Result<ExportReservation, ExportError> {
    let stem = format!(
        "{}-contact-{}",
        sanitize_export_title(title),
        screenshot_timestamp(time)
    );
    reserve_unique_output_path(directory, &stem, "png")
}

/// Prefix a local filesystem path with `file:` without losing non-UTF-8 bytes
/// on Unix. This prevents ffmpeg from interpreting relative paths starting
/// with `-` as options or paths containing `:` as protocol URLs.
fn local_file_arg(path: &Path) -> OsString {
    let mut arg = OsString::from("file:");
    arg.push(path.as_os_str());
    arg
}

fn rotation_filter(rotation: VideoRotation) -> Option<&'static str> {
    match rotation {
        VideoRotation::Deg0 => None,
        VideoRotation::Deg90 => Some("transpose=1"),
        VideoRotation::Deg180 => Some("transpose=1,transpose=1"),
        VideoRotation::Deg270 => Some("transpose=2"),
    }
}

fn normalize_crop_geometry(crop: &str) -> Result<String, ExportError> {
    let parts: Vec<&str> = crop.trim().split(':').collect();
    if parts.len() != 4 {
        return Err(ExportError::InvalidRequest(
            "video crop must be numeric w:h:x:y".to_string(),
        ));
    }
    let mut values = [0u32; 4];
    for (index, part) in parts.into_iter().enumerate() {
        if part.is_empty() || !part.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(ExportError::InvalidRequest(
                "video crop must be numeric w:h:x:y".to_string(),
            ));
        }
        values[index] = part.parse::<u32>().map_err(|_| {
            ExportError::InvalidRequest("video crop values are out of range".to_string())
        })?;
    }
    if values[0] == 0 || values[1] == 0 {
        return Err(ExportError::InvalidRequest(
            "video crop width and height must be greater than zero".to_string(),
        ));
    }
    Ok(format!(
        "{}:{}:{}:{}",
        values[0], values[1], values[2], values[3]
    ))
}

/// Escape a value for an ffmpeg filter option.
///
/// Filter options are parsed twice: first as a filtergraph token, then as a
/// filter option value. Escaping must therefore be applied at both levels,
/// with backslashes introduced by the option-level pass escaped again for the
/// filtergraph parser.
fn escape_filter_option_value(raw: &str) -> String {
    let mut option_escaped = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if matches!(ch, '\\' | '\'' | ':') {
            option_escaped.push('\\');
        }
        option_escaped.push(ch);
    }
    let mut graph_escaped = String::with_capacity(option_escaped.len());
    for ch in option_escaped.chars() {
        if matches!(ch, '\\' | '\'' | '[' | ']' | ',' | ';') {
            graph_escaped.push('\\');
        }
        graph_escaped.push(ch);
    }
    graph_escaped
}

/// Escape a subtitle path for the `subtitles=` ffmpeg filter option.
fn escape_subtitles_filter_path(path: &Path) -> String {
    escape_filter_option_value(&path.to_string_lossy())
}

fn format_style_number(value: f32) -> String {
    let rounded = (f64::from(value) * 10.0).round() / 10.0;
    if (rounded - rounded.round()).abs() < 1e-6 {
        format!("{:.0}", rounded.round())
    } else {
        format!("{rounded:.1}")
    }
}

/// Convert `#RRGGBB` / `#AARRGGBB` (alpha `00` transparent) into libass
/// `&HAABBGGRR` (alpha `00` opaque).
fn ass_color_from_hex(value: &str, fallback: &str) -> String {
    let normalized = normalize_hex_color(value, fallback);
    let hex = normalized.trim_start_matches('#');
    let (alpha, rgb) = if hex.len() == 8 {
        (u8::from_str_radix(&hex[..2], 16).unwrap_or(0xFF), &hex[2..])
    } else {
        (0xFF, hex)
    };
    let ass_alpha = u8::MAX - alpha;
    format!("&H{ass_alpha:02X}{}{}{}", &rgb[4..6], &rgb[2..4], &rgb[..2])
}

fn build_export_subtitle_force_style(style: &ExportSubtitleStyle) -> String {
    let mut parts = Vec::new();
    let font: String = style
        .font
        .trim()
        .chars()
        .filter(|ch| !ch.is_control())
        .collect();
    if !font.is_empty() {
        parts.push(format!("FontName={font}"));
    }
    let font_size = if style.font_size.is_finite() {
        style.font_size.clamp(12.0, 160.0)
    } else {
        42.0
    };
    let scale = if style.scale.is_finite() {
        style.scale.clamp(0.5, 2.5)
    } else {
        1.0
    };
    parts.push(format!(
        "FontSize={}",
        format_style_number((font_size * scale).clamp(12.0, 400.0))
    ));
    parts.push(format!(
        "PrimaryColour={}",
        ass_color_from_hex(&style.color, "#FFFFFF")
    ));
    parts.push(format!(
        "OutlineColour={}",
        ass_color_from_hex(&style.border_color, "#CC000000")
    ));
    let border_size = if style.border_size.is_finite() {
        style.border_size.clamp(0.0, 6.0)
    } else {
        2.5
    };
    parts.push(format!("Outline={}", format_style_number(border_size)));
    parts.push(format!("Bold={}", if style.bold { -1 } else { 0 }));
    let alignment = if style.pos >= 75 {
        2
    } else if style.pos <= 25 {
        8
    } else {
        5
    };
    parts.push(format!("Alignment={alignment}"));
    if style.bg_opacity.is_finite() && style.bg_opacity > 0.0 {
        parts.push("BorderStyle=3".to_string());
        parts.push(format!(
            "BackColour={}",
            ass_color_from_hex(&bg_opacity_to_mpv_color(style.bg_opacity), "#00000000")
        ));
    }
    parts.join(",")
}

fn ffmpeg_subtitle_charenc(codepage: &str) -> Option<String> {
    let normalized = normalize_codepage(codepage);
    match normalized.as_str() {
        SUBTITLE_CODEPAGE_AUTO => None,
        "utf-8" => Some("UTF-8".to_string()),
        "gb18030" => Some("GB18030".to_string()),
        "big5" => Some("BIG5".to_string()),
        "shift_jis" => Some("SHIFT_JIS".to_string()),
        "euc-kr" => Some("EUC-KR".to_string()),
        "windows-1252" => Some("CP1252".to_string()),
        "utf-16le" => Some("UTF-16LE".to_string()),
        "utf-16be" => Some("UTF-16BE".to_string()),
        "" => None,
        other => Some(other.to_string()),
    }
}

fn subtitle_delay_filters(delay_secs: f64) -> Result<Option<(String, String)>, ExportError> {
    if !delay_secs.is_finite() {
        return Err(ExportError::InvalidRequest(
            "subtitle delay must be finite".to_string(),
        ));
    }
    if delay_secs.abs() < 0.0005 {
        return Ok(None);
    }
    let magnitude = format!("{:.3}", delay_secs.abs());
    // Positive delays display subtitles later, so the subtitles filter must
    // see an earlier PTS while the output timeline is restored afterwards.
    let (enter, leave) = if delay_secs > 0.0 {
        (
            format!("setpts=PTS-{magnitude}/TB"),
            format!("setpts=PTS+{magnitude}/TB"),
        )
    } else {
        (
            format!("setpts=PTS+{magnitude}/TB"),
            format!("setpts=PTS-{magnitude}/TB"),
        )
    };
    Ok(Some((enter, leave)))
}

fn is_ass_subtitle_path(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            extension.eq_ignore_ascii_case("ass") || extension.eq_ignore_ascii_case("ssa")
        })
}

fn build_subtitle_filter(subtitle: &ExportSubtitle) -> Result<String, ExportError> {
    if subtitle.path.as_os_str().is_empty() {
        return Err(ExportError::InvalidRequest(
            "subtitle path is required for burn-in".to_string(),
        ));
    }
    let mut filter = format!("subtitles={}", escape_subtitles_filter_path(&subtitle.path));
    if let Some(encoding) = subtitle
        .encoding
        .as_deref()
        .and_then(ffmpeg_subtitle_charenc)
    {
        filter.push_str(":charenc=");
        filter.push_str(&escape_filter_option_value(&encoding));
    }
    if let Some(style) = subtitle.style.as_ref() {
        // Match the player's `sub-ass-override` behavior: by default authored
        // ASS/SSA styles are preserved, while SRT/VTT burn-in still receives
        // the configured libass style mapping. `override_ass` enables
        // `force_style` for ASS/SSA as well.
        let preserve_authored_ass = !style.override_ass && is_ass_subtitle_path(&subtitle.path);
        if !preserve_authored_ass {
            let force_style = build_export_subtitle_force_style(style);
            if !force_style.is_empty() {
                filter.push_str(":force_style=");
                filter.push_str(&escape_filter_option_value(&force_style));
            }
        }
    }
    Ok(filter)
}

fn build_effect_filters(request: &ExportRequest) -> Result<Vec<String>, ExportError> {
    let mut filters = Vec::new();
    // The player applies its vf chain (including @lumina_crop) before the
    // video-rotate property, so crop coordinates live in decoded source space
    // and rotation happens after cropping.
    if let Some(crop) = request.video_crop.as_deref() {
        filters.push(format!("crop={}", normalize_crop_geometry(crop)?));
    }
    if let Some(rotation) = rotation_filter(request.rotation) {
        filters.push(rotation.to_string());
    }
    let subtitles: Vec<&ExportSubtitle> = [
        request.burn_subtitle.as_ref(),
        request.burn_secondary_subtitle.as_ref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    if !subtitles.is_empty() {
        let mut prepared = Vec::with_capacity(subtitles.len());
        for subtitle in subtitles {
            let delay = subtitle_delay_filters(subtitle.delay_secs)?;
            let subtitle_filter = build_subtitle_filter(subtitle)?;
            prepared.push((delay, subtitle_filter));
        }
        let shared_delay = prepared.iter().all(|(delay, _)| delay == &prepared[0].0);
        if shared_delay {
            // Both tracks share one timeline shift so the subtitles filters
            // see the same delay and the original PTS is restored once.
            if let Some((enter, _)) = prepared[0].0.as_ref() {
                filters.push(enter.clone());
            }
            for (_, subtitle_filter) in &prepared {
                filters.push(subtitle_filter.clone());
            }
            if let Some((_, leave)) = prepared[0].0.as_ref() {
                filters.push(leave.clone());
            }
        } else {
            for (delay, subtitle_filter) in prepared {
                if let Some((enter, _)) = delay.as_ref() {
                    filters.push(enter.clone());
                }
                filters.push(subtitle_filter);
                if let Some((_, leave)) = delay {
                    filters.push(leave);
                }
            }
        }
    }
    Ok(filters)
}

/// Build the pure `ffmpeg` argv (excluding the binary itself) for a request.
pub fn build_ffmpeg_args(request: &ExportRequest) -> Result<Vec<OsString>, ExportError> {
    let (start, duration) = request.timing()?;
    let input = local_file_arg(&request.input);
    let output = local_file_arg(&request.output);
    let reencodes_video = request.format.reencodes_video();
    let mut args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-nostats".into(),
        "-progress".into(),
        "pipe:1".into(),
        "-y".into(),
    ];
    if reencodes_video {
        // Output-side seeking keeps the original timeline visible to the
        // subtitles filter so burn-in stays aligned after a nonzero start.
        args.extend([
            "-protocol_whitelist".into(),
            "file".into(),
            "-i".into(),
            input,
            "-ss".into(),
            format!("{start:.3}").into(),
            "-t".into(),
            format!("{duration:.3}").into(),
        ]);
    } else {
        // Stream-copy formats seek at the input and do not support filters.
        args.extend([
            "-ss".into(),
            format!("{start:.3}").into(),
            "-protocol_whitelist".into(),
            "file".into(),
            "-i".into(),
            input,
            "-t".into(),
            format!("{duration:.3}").into(),
        ]);
    }
    match request.format {
        ExportFormat::CopyVideo => {
            args.extend([
                "-map".into(),
                "0".into(),
                "-c".into(),
                "copy".into(),
                "-avoid_negative_ts".into(),
                "make_zero".into(),
            ]);
        }
        ExportFormat::AudioOnly => {
            args.extend([
                "-vn".into(),
                "-c:a".into(),
                "copy".into(),
                "-avoid_negative_ts".into(),
                "make_zero".into(),
            ]);
        }
        ExportFormat::EncodeMp4 => {
            let filters = build_effect_filters(request)?;
            args.extend([
                "-map".into(),
                "0:v:0?".into(),
                "-map".into(),
                "0:a:0?".into(),
                "-c:v".into(),
                "libx264".into(),
                "-pix_fmt".into(),
                "yuv420p".into(),
                "-c:a".into(),
                "aac".into(),
                "-movflags".into(),
                "+faststart".into(),
            ]);
            if !filters.is_empty() {
                args.extend(["-vf".into(), filters.join(",").into()]);
            }
        }
        ExportFormat::Gif => {
            let mut filters = build_effect_filters(request)?;
            filters.push("fps=15".into());
            filters.push("scale='min(480,iw)':-1:flags=lanczos".into());
            let graph = format!(
                "[0:v]{},split[s0][s1];[s0]palettegen=stats_mode=diff[p];\
                 [s1][p]paletteuse=dither=bayer:bayer_scale=3",
                filters.join(",")
            );
            args.extend([
                "-filter_complex".into(),
                graph.into(),
                "-an".into(),
                "-loop".into(),
                "0".into(),
            ]);
        }
        ExportFormat::WebP => {
            let mut filters = build_effect_filters(request)?;
            filters.push("fps=15".into());
            filters.push("scale='min(640,iw)':-1:flags=lanczos".into());
            args.extend([
                "-c:v".into(),
                "libwebp".into(),
                "-filter:v".into(),
                filters.join(",").into(),
                "-lossless".into(),
                "0".into(),
                "-compression_level".into(),
                "4".into(),
                "-q:v".into(),
                "75".into(),
                "-loop".into(),
                "0".into(),
                "-an".into(),
            ]);
        }
    }
    args.push(output);
    Ok(args)
}

/// Build the pure `ffmpeg` argv for extracting one embedded subtitle stream
/// to an `.srt` file. `stream_ordinal` is zero-based across embedded subtitle
/// streams only (ffmpeg's `0:s:<ordinal>` selector).
pub fn build_embedded_subtitle_extract_args(
    input: &Path,
    stream_ordinal: usize,
    output: &Path,
) -> Vec<OsString> {
    build_embedded_subtitle_extract_args_for_format(
        input,
        stream_ordinal,
        output,
        EmbeddedSubtitleFormat::Srt,
    )
}

/// Build the pure `ffmpeg` argv for extracting one embedded subtitle stream in
/// `format`. ASS/SSA tracks can be converted to `.ass` to preserve authored
/// styling when `override_ass` is disabled.
pub fn build_embedded_subtitle_extract_args_for_format(
    input: &Path,
    stream_ordinal: usize,
    output: &Path,
    format: EmbeddedSubtitleFormat,
) -> Vec<OsString> {
    let codec = match format {
        EmbeddedSubtitleFormat::Srt => "srt",
        EmbeddedSubtitleFormat::Ass => "ass",
    };
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-y".into(),
        "-protocol_whitelist".into(),
        "file".into(),
        "-i".into(),
        local_file_arg(input),
        "-map".into(),
        format!("0:s:{stream_ordinal}").into(),
        "-c:s".into(),
        codec.into(),
        local_file_arg(output),
    ]
}

/// Extract embedded subtitle stream `stream_ordinal` into a private temporary
/// `.srt` file for export burn-in.
///
/// The returned guard owns the temporary file and removes it on drop, so
/// success, failure, timeout and cancellation all clean up the extraction.
pub fn extract_embedded_subtitle_for_export(
    ffmpeg: &Path,
    input: &Path,
    stream_ordinal: usize,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<ExtractedExportSubtitle, ExportError> {
    extract_embedded_subtitle_for_export_with_format(
        ffmpeg,
        input,
        stream_ordinal,
        EmbeddedSubtitleFormat::Srt,
        timeout,
        cancel,
    )
}

/// Extract embedded subtitle stream `stream_ordinal` into a private temporary
/// file in `format` for export burn-in.
///
/// The returned guard owns the temporary file and removes it on drop, so
/// success, failure, timeout and cancellation all clean up the extraction.
pub fn extract_embedded_subtitle_for_export_with_format(
    ffmpeg: &Path,
    input: &Path,
    stream_ordinal: usize,
    format: EmbeddedSubtitleFormat,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<ExtractedExportSubtitle, ExportError> {
    ensure_ffmpeg_available(platform_capabilities())?;
    let temp_dir = crate::config::temp_dir();
    std::fs::create_dir_all(&temp_dir)?;
    extract_embedded_subtitle_for_export_in(
        ffmpeg,
        input,
        stream_ordinal,
        format,
        &temp_dir,
        timeout,
        cancel,
    )
}

fn extract_embedded_subtitle_for_export_in(
    ffmpeg: &Path,
    input: &Path,
    stream_ordinal: usize,
    format: EmbeddedSubtitleFormat,
    temp_dir: &Path,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<ExtractedExportSubtitle, ExportError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(ExportError::Cancelled);
    }
    let placeholder = tempfile::Builder::new()
        .prefix(".lumina-export-subtitle-")
        .suffix(&format!(".{}", format.extension()))
        .tempfile_in(temp_dir)?;
    let path = placeholder.into_temp_path();
    let args =
        build_embedded_subtitle_extract_args_for_format(input, stream_ordinal, &path, format);
    let output = run_command_with_control(ffmpeg, &args, timeout, Some(cancel), false)?;
    if cancel.load(Ordering::SeqCst) {
        return Err(ExportError::Cancelled);
    }
    if !output.status.success() {
        return Err(ExportError::FfmpegFailed(format!(
            "embedded subtitle extraction failed: {}",
            stderr_summary(&output.stderr, output.status)
        )));
    }
    let extracted_path: &Path = path.as_ref();
    if !extracted_path.is_file() {
        return Err(ExportError::FfmpegFailed(
            "ffmpeg did not produce an extracted subtitle file".to_string(),
        ));
    }
    Ok(ExtractedExportSubtitle { path })
}

type ProgressCallback = Box<dyn Fn(f32) + Send + Sync + 'static>;

struct CommandOutput {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

fn clamp_progress_fraction(fraction: f64) -> f32 {
    if !fraction.is_finite() {
        return 0.0;
    }
    fraction.clamp(0.0, 1.0) as f32
}

/// Parse a single `-progress pipe:1` line into a clamped completion fraction.
///
/// ffmpeg reports `out_time_us` and `out_time_ms` in microseconds (despite the
/// latter's name) and terminates each update block with `progress=end`.
fn parse_progress_line(line: &str, duration_secs: f64) -> Option<f32> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return None;
    }
    let line = line.trim();
    if line == "progress=end" {
        return Some(1.0);
    }
    let value = line
        .strip_prefix("out_time_us=")
        .or_else(|| line.strip_prefix("out_time_ms="))?;
    let micros = value.trim().parse::<i64>().ok()?;
    let seconds = micros.max(0) as f64 / 1_000_000.0;
    Some(clamp_progress_fraction(seconds / duration_secs))
}

struct ProgressPipe {
    receiver: Receiver<()>,
    handle: JoinHandle<()>,
}

impl ProgressPipe {
    fn finish(self, timeout: Duration) {
        match self.receiver.recv_timeout(timeout) {
            Ok(()) => {
                let _ = self.handle.join();
            }
            Err(_) => {
                // The reader is blocked on a pipe that will never close;
                // detach instead of hanging the caller forever.
                drop(self.handle);
            }
        }
    }
}

fn spawn_progress_reader<R>(
    mut pipe: R,
    duration_secs: f64,
    progress: ProgressCallback,
) -> ProgressPipe
where
    R: Read + Send + 'static,
{
    let (tx, rx) = mpsc::channel();
    let handle = std::thread::spawn(move || {
        let mut pending = Vec::new();
        let mut discarding = false;
        let mut chunk = [0u8; 8192];
        let process_line = |line: &[u8]| {
            if let Ok(text) = std::str::from_utf8(line)
                && let Some(fraction) = parse_progress_line(text, duration_secs)
            {
                progress(fraction);
            }
        };
        loop {
            match pipe.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    for &byte in &chunk[..n] {
                        if byte == b'\n' || byte == b'\r' {
                            if !discarding && !pending.is_empty() {
                                process_line(&pending);
                            }
                            pending.clear();
                            discarding = false;
                        } else if discarding {
                            continue;
                        } else if pending.len() < MAX_PROGRESS_LINE_BYTES {
                            pending.push(byte);
                        } else {
                            pending.clear();
                            discarding = true;
                        }
                    }
                }
                Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                Err(_) => break,
            }
        }
        if !discarding && !pending.is_empty() {
            process_line(&pending);
        }
        let _ = tx.send(());
    });
    ProgressPipe {
        receiver: rx,
        handle,
    }
}

enum StdoutPipe {
    Captured(crate::process::BoundedPipe),
    Progress(ProgressPipe),
}

impl StdoutPipe {
    fn finish(self, timeout: Duration) -> Vec<u8> {
        match self {
            Self::Captured(pipe) => pipe.finish(timeout),
            Self::Progress(pipe) => {
                pipe.finish(timeout);
                Vec::new()
            }
        }
    }
}

fn drain_pipes(
    stdout: Option<StdoutPipe>,
    stderr: Option<crate::process::BoundedPipe>,
    timeout: Duration,
) -> (Vec<u8>, Vec<u8>) {
    let stdout = stdout.map(|pipe| pipe.finish(timeout)).unwrap_or_default();
    let stderr = stderr.map(|pipe| pipe.finish(timeout)).unwrap_or_default();
    (stdout, stderr)
}

fn run_command_with_control(
    program: &Path,
    args: &[OsString],
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    capture_stdout: bool,
) -> Result<CommandOutput, ExportError> {
    run_command_with_control_progress(program, args, timeout, cancel, capture_stdout, None)
}

fn run_command_with_progress(
    program: &Path,
    args: &[OsString],
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    duration_secs: f64,
    progress: ProgressCallback,
) -> Result<CommandOutput, ExportError> {
    run_command_with_control_progress(
        program,
        args,
        timeout,
        cancel,
        false,
        Some((duration_secs, progress)),
    )
}

fn run_command_with_control_progress(
    program: &Path,
    args: &[OsString],
    timeout: Duration,
    cancel: Option<&AtomicBool>,
    capture_stdout: bool,
    progress: Option<(f64, ProgressCallback)>,
) -> Result<CommandOutput, ExportError> {
    if !platform_capabilities().external_ffmpeg {
        return Err(ExportError::FfmpegNotFound);
    }
    let pipe_stdout = capture_stdout || progress.is_some();
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(if pipe_stdout {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stderr(Stdio::piped());
    isolate_process_group(&mut command);
    let mut child = command.spawn().map_err(|err| {
        if err.kind() == std::io::ErrorKind::NotFound {
            ExportError::FfmpegNotFound
        } else {
            ExportError::Io(err)
        }
    })?;

    let stdout_pipe =
        if capture_stdout {
            child.stdout.take().map(|pipe| {
                StdoutPipe::Captured(spawn_bounded_reader(pipe, MAX_STDOUT_BYTES, false))
            })
        } else if let Some((duration_secs, progress)) = progress {
            child.stdout.take().map(|pipe| {
                StdoutPipe::Progress(spawn_progress_reader(pipe, duration_secs, progress))
            })
        } else {
            None
        };
    let stderr_pipe = child
        .stderr
        .take()
        .map(|pipe| spawn_bounded_reader(pipe, STDERR_CAPTURE_LIMIT, true));

    let deadline = Instant::now() + timeout;
    let status = loop {
        if cancel.is_some_and(|flag| flag.load(Ordering::SeqCst)) {
            kill_process_tree(&mut child);
            let _ = drain_pipes(stdout_pipe, stderr_pipe, PIPE_KILLED_DRAIN_TIMEOUT);
            return Err(ExportError::Cancelled);
        }
        if Instant::now() >= deadline {
            kill_process_tree(&mut child);
            let _ = drain_pipes(stdout_pipe, stderr_pipe, PIPE_KILLED_DRAIN_TIMEOUT);
            return Err(ExportError::Timeout(timeout.as_secs()));
        }
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(err) => {
                kill_process_tree(&mut child);
                let _ = drain_pipes(stdout_pipe, stderr_pipe, PIPE_KILLED_DRAIN_TIMEOUT);
                return Err(ExportError::Io(err));
            }
        }
    };

    let (stdout, stderr) = drain_pipes(stdout_pipe, stderr_pipe, PIPE_DRAIN_TIMEOUT);
    Ok(CommandOutput {
        status,
        stdout,
        stderr,
    })
}

fn stderr_summary(stderr: &[u8], status: ExitStatus) -> String {
    let text = String::from_utf8_lossy(stderr);
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return format!("ffmpeg exited with {status}");
    }
    let count = trimmed.chars().count();
    if count > 800 {
        trimmed.chars().skip(count - 800).collect()
    } else {
        trimmed.to_string()
    }
}

// Keep the extension for ffmpeg format detection and stage on the same
// filesystem so publication never overwrites a concurrent export.
fn temporary_output(output: &Path) -> std::io::Result<tempfile::NamedTempFile> {
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut suffix = OsString::new();
    if let Some(extension) = output.extension() {
        suffix.push(".");
        suffix.push(extension);
    }
    tempfile::Builder::new().suffix(&suffix).tempfile_in(parent)
}

fn publish_output(file: tempfile::NamedTempFile, output: &Path) -> Result<(), ExportError> {
    file.persist_noclobber(output).map_err(|err| err.error)?;
    Ok(())
}

fn publish_reserved_output(
    file: tempfile::NamedTempFile,
    reservation: &mut ExportReservation,
) -> Result<(), ExportError> {
    // Ownership verification and persist are separate filesystem operations;
    // a replacement racing between them is not prevented.
    if !reservation.armed || !reservation.owns_current_placeholder() {
        return Err(ExportError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!(
                "reserved export path was replaced before publication: {}",
                reservation.path.display()
            ),
        )));
    }
    file.persist(&reservation.path).map_err(|err| err.error)?;
    reservation.armed = false;
    Ok(())
}

fn run_ffmpeg_export_inner(
    ffmpeg: &Path,
    request: &ExportRequest,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: ProgressCallback,
    reservation: Option<&mut ExportReservation>,
) -> Result<(), ExportError> {
    let (_start, duration) = request.timing()?;
    if cancel.load(Ordering::SeqCst) {
        return Err(ExportError::Cancelled);
    }
    let file = temporary_output(&request.output)?;
    let args = build_ffmpeg_args(&ExportRequest {
        output: file.path().to_owned(),
        ..request.clone()
    })?;
    let output =
        run_command_with_progress(ffmpeg, &args, timeout, Some(cancel), duration, progress)?;
    if !output.status.success() {
        return Err(ExportError::FfmpegFailed(stderr_summary(
            &output.stderr,
            output.status,
        )));
    }
    if file.as_file().metadata()?.len() == 0 {
        return Err(ExportError::FfmpegFailed(
            "ffmpeg did not produce an output file".to_string(),
        ));
    }
    match reservation {
        Some(reservation) => publish_reserved_output(file, reservation),
        None => publish_output(file, &request.output),
    }
}

/// Execute a clip export with a hard timeout and cooperative cancellation.
///
/// This raw runner expects a caller-selected output path that is absent or
/// already owned by the caller; it publishes with noclobber semantics and
/// never overwrites existing targets. Do not pass it a path from
/// [`reserve_export_file_path`]; use
/// [`run_ffmpeg_export_reserved_with_progress`] for reservations.
pub fn run_ffmpeg_export(
    ffmpeg: &Path,
    request: &ExportRequest,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(), ExportError> {
    run_ffmpeg_export_with_progress(ffmpeg, request, timeout, cancel, |_| {})
}

/// Execute a raw clip export while streaming clamped progress fractions in
/// `0.0..=1.0` from ffmpeg's `-progress pipe:1` output.
///
/// Pairs with caller-selected paths, not [`ExportReservation`] placeholders.
pub fn run_ffmpeg_export_with_progress<F>(
    ffmpeg: &Path,
    request: &ExportRequest,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: F,
) -> Result<(), ExportError>
where
    F: Fn(f32) + Send + Sync + 'static,
{
    ensure_ffmpeg_available(platform_capabilities())?;
    run_ffmpeg_export_inner(ffmpeg, request, timeout, cancel, Box::new(progress), None)
}

/// Execute a clip export into a path owned by [`reserve_export_file_path`].
///
/// The reservation's placeholder identity is verified before publication; a
/// replaced or modified target fails without overwriting it. The placeholder
/// is removed only when it is still owned by the reservation on error,
/// timeout, or cancellation.
pub fn run_ffmpeg_export_reserved_with_progress<F>(
    ffmpeg: &Path,
    request: &ExportRequest,
    mut reservation: ExportReservation,
    timeout: Duration,
    cancel: &AtomicBool,
    progress: F,
) -> Result<(), ExportError>
where
    F: Fn(f32) + Send + Sync + 'static,
{
    ensure_ffmpeg_available(platform_capabilities())?;
    if request.output != reservation.path {
        return Err(ExportError::InvalidRequest(format!(
            "request output {} does not match reserved path {}",
            request.output.display(),
            reservation.path.display()
        )));
    }
    run_ffmpeg_export_inner(
        ffmpeg,
        request,
        timeout,
        cancel,
        Box::new(progress),
        Some(&mut reservation),
    )
}

/// Configurable grid layout for contact sheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ContactSheetGrid {
    #[default]
    ThreeByThree,
    FourByFour,
    FiveByFive,
}

impl ContactSheetGrid {
    pub const ALL: [Self; 3] = [Self::ThreeByThree, Self::FourByFour, Self::FiveByFive];

    pub fn columns(self) -> u32 {
        match self {
            Self::ThreeByThree => 3,
            Self::FourByFour => 4,
            Self::FiveByFive => 5,
        }
    }

    pub fn rows(self) -> u32 {
        self.columns()
    }

    pub fn tile_count(self) -> usize {
        (self.columns() * self.rows()) as usize
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::ThreeByThree => "3x3",
            Self::FourByFour => "4x4",
            Self::FiveByFive => "5x5",
        }
    }
}

impl fmt::Display for ContactSheetGrid {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

impl FromStr for ContactSheetGrid {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "3x3" | "3" => Ok(Self::ThreeByThree),
            "4x4" | "4" => Ok(Self::FourByFour),
            "5x5" | "5" => Ok(Self::FiveByFive),
            other => Err(format!(
                "unknown contact sheet grid '{other}' (expected 3x3, 4x4 or 5x5)"
            )),
        }
    }
}

impl Serialize for ContactSheetGrid {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        serializer.serialize_str(self.label())
    }
}

impl<'de> Deserialize<'de> for ContactSheetGrid {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct GridVisitor;
        impl serde::de::Visitor<'_> for GridVisitor {
            type Value = ContactSheetGrid;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("one of 3x3, 4x4, 5x5")
            }

            fn visit_str<E>(self, value: &str) -> Result<Self::Value, E>
            where
                E: serde::de::Error,
            {
                value.parse::<ContactSheetGrid>().map_err(E::custom)
            }
        }
        deserializer.deserialize_str(GridVisitor)
    }
}

pub const CONTACT_SHEET_TILE_WIDTH: u32 = 320;
pub const CONTACT_SHEET_TILE_HEIGHT: u32 = 180;
pub const CONTACT_SHEET_GAP: u32 = 8;
pub const CONTACT_SHEET_PADDING: u32 = 12;
pub const CONTACT_SHEET_HEADER_HEIGHT: u32 = 46;
pub const CONTACT_SHEET_LABEL_HEIGHT: u32 = 22;

/// Pixel dimensions of a contact sheet for `grid`.
pub fn contact_sheet_dimensions(grid: ContactSheetGrid) -> (u32, u32) {
    let cols = grid.columns();
    let rows = grid.rows();
    let width = CONTACT_SHEET_PADDING * 2
        + cols * CONTACT_SHEET_TILE_WIDTH
        + cols.saturating_sub(1) * CONTACT_SHEET_GAP;
    let height = CONTACT_SHEET_PADDING * 2
        + CONTACT_SHEET_HEADER_HEIGHT
        + rows * (CONTACT_SHEET_TILE_HEIGHT + CONTACT_SHEET_LABEL_HEIGHT)
        + rows.saturating_sub(1) * CONTACT_SHEET_GAP;
    (width, height)
}

/// Evenly spaced sample timestamps at the center of each grid cell.
pub fn contact_sheet_timestamps(duration_secs: f64, grid: ContactSheetGrid) -> Vec<f64> {
    if !duration_secs.is_finite() || duration_secs <= 0.0 {
        return Vec::new();
    }
    let count = grid.tile_count();
    (0..count)
        .map(|index| (index as f64 + 0.5) * duration_secs / count as f64)
        .collect()
}

/// Pure argv for extracting one frame as PNG bytes on stdout.
pub fn build_frame_extract_args(
    input: &Path,
    timestamp_secs: f64,
    width: u32,
    height: u32,
) -> Vec<OsString> {
    let scale = format!(
        "scale={width}:{height}:force_original_aspect_ratio=decrease,pad={width}:{height}:(ow-iw)/2:(oh-ih)/2:color=black"
    );
    vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-ss".into(),
        format!("{:.3}", timestamp_secs.max(0.0)).into(),
        "-protocol_whitelist".into(),
        "file".into(),
        "-i".into(),
        local_file_arg(input),
        "-frames:v".into(),
        "1".into(),
        "-an".into(),
        "-sn".into(),
        "-vf".into(),
        scale.into(),
        "-f".into(),
        "image2pipe".into(),
        "-vcodec".into(),
        "png".into(),
        "-".into(),
    ]
}

fn fit_tile(frame: &RgbaImage) -> RgbaImage {
    let (fw, fh) = frame.dimensions();
    if fw == CONTACT_SHEET_TILE_WIDTH && fh == CONTACT_SHEET_TILE_HEIGHT {
        return frame.clone();
    }
    let mut tile = RgbaImage::from_pixel(
        CONTACT_SHEET_TILE_WIDTH,
        CONTACT_SHEET_TILE_HEIGHT,
        Rgba([0, 0, 0, 255]),
    );
    if fw == 0 || fh == 0 {
        return tile;
    }
    let scale = (CONTACT_SHEET_TILE_WIDTH as f32 / fw as f32)
        .min(CONTACT_SHEET_TILE_HEIGHT as f32 / fh as f32);
    let nw = ((fw as f32 * scale).round() as u32).clamp(1, CONTACT_SHEET_TILE_WIDTH);
    let nh = ((fh as f32 * scale).round() as u32).clamp(1, CONTACT_SHEET_TILE_HEIGHT);
    let resized = image::imageops::resize(frame, nw, nh, image::imageops::FilterType::Triangle);
    let x = i64::from((CONTACT_SHEET_TILE_WIDTH - nw) / 2);
    let y = i64::from((CONTACT_SHEET_TILE_HEIGHT - nh) / 2);
    image::imageops::overlay(&mut tile, &resized, x, y);
    tile
}

fn draw_rect(image: &mut RgbaImage, x0: u32, y0: u32, width: u32, height: u32, color: Rgba<u8>) {
    let max_x = (x0 + width).min(image.width());
    let max_y = (y0 + height).min(image.height());
    for y in y0..max_y {
        for x in x0..max_x {
            image.put_pixel(x, y, color);
        }
    }
}

fn format_timestamp(secs: f64) -> String {
    let secs = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
    let total_hundredths = (secs * 100.0).round() as u64;
    let total = total_hundredths / 100;
    let hundredths = total_hundredths % 100;
    let hours = total / 3600;
    let minutes = (total % 3600) / 60;
    let seconds = total % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}.{hundredths:02}")
    } else {
        format!("{minutes:02}:{seconds:02}.{hundredths:02}")
    }
}

/// Composite decoded frames into a clean PNG contact sheet.
///
/// Raw publication uses noclobber semantics and preserves any existing target;
/// do not pass it a reserved placeholder path.
pub fn compose_contact_sheet_png(
    frames: &[RgbaImage],
    title: &str,
    timestamps: &[f64],
    grid: ContactSheetGrid,
    output: &Path,
) -> Result<(), ExportError> {
    compose_contact_sheet_png_inner(frames, title, timestamps, grid, output, None)
}

fn compose_contact_sheet_png_inner(
    frames: &[RgbaImage],
    title: &str,
    timestamps: &[f64],
    grid: ContactSheetGrid,
    output: &Path,
    reservation: Option<&mut ExportReservation>,
) -> Result<(), ExportError> {
    let (width, height) = contact_sheet_dimensions(grid);
    let background = Rgba([12, 15, 22, 255]);
    let mut canvas = RgbaImage::from_pixel(width, height, background);
    draw_rect(&mut canvas, 0, 0, 4, height, Rgba([79, 124, 255, 255]));
    let safe_title = if title.trim().is_empty() {
        "CONTACT SHEET".to_string()
    } else {
        title.trim().to_string()
    };
    draw_text(
        &mut canvas,
        i64::from(CONTACT_SHEET_PADDING),
        i64::from(CONTACT_SHEET_PADDING) + 4,
        &safe_title,
        2,
        Rgba([245, 247, 252, 255]),
    );
    let subtitle = format!(
        "{} GRID  {} FRAMES",
        grid.label().to_uppercase(),
        timestamps.len().min(frames.len())
    );
    draw_text(
        &mut canvas,
        i64::from(CONTACT_SHEET_PADDING),
        i64::from(CONTACT_SHEET_PADDING) + 26,
        &subtitle,
        1,
        Rgba([150, 164, 190, 255]),
    );

    let cols = grid.columns();
    let tile_y_base = CONTACT_SHEET_PADDING + CONTACT_SHEET_HEADER_HEIGHT;
    for index in 0..grid.tile_count() {
        let Some(frame) = frames.get(index) else {
            break;
        };
        let col = index as u32 % cols;
        let row = index as u32 / cols;
        let cell_x = CONTACT_SHEET_PADDING + col * (CONTACT_SHEET_TILE_WIDTH + CONTACT_SHEET_GAP);
        let cell_y = tile_y_base
            + row * (CONTACT_SHEET_TILE_HEIGHT + CONTACT_SHEET_LABEL_HEIGHT + CONTACT_SHEET_GAP);
        let tile = fit_tile(frame);
        image::imageops::overlay(&mut canvas, &tile, i64::from(cell_x), i64::from(cell_y));
        let label = timestamps
            .get(index)
            .copied()
            .map(format_timestamp)
            .unwrap_or_else(|| "--:--".to_string());
        draw_rect(
            &mut canvas,
            cell_x,
            cell_y + CONTACT_SHEET_TILE_HEIGHT,
            CONTACT_SHEET_TILE_WIDTH,
            CONTACT_SHEET_LABEL_HEIGHT,
            Rgba([18, 22, 32, 255]),
        );
        draw_text(
            &mut canvas,
            i64::from(cell_x) + 6,
            i64::from(cell_y + CONTACT_SHEET_TILE_HEIGHT) + 4,
            &label,
            2,
            Rgba([220, 228, 245, 255]),
        );
    }
    let mut file = temporary_output(output)?;
    canvas
        .write_to(file.as_file_mut(), ImageFormat::Png)
        .map_err(|err| ExportError::Image(err.to_string()))?;
    match reservation {
        Some(reservation) => publish_reserved_output(file, reservation),
        None => publish_output(file, output),
    }
}

/// Run the complete raw contact-sheet workflow: sample evenly spaced frames
/// with ffmpeg, decode them and composite the PNG sheet.
///
/// Pairs with caller-selected paths, not [`ExportReservation`] placeholders.
#[allow(clippy::too_many_arguments)]
pub fn run_contact_sheet_export(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    title: &str,
    duration_secs: f64,
    grid: ContactSheetGrid,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(), ExportError> {
    ensure_ffmpeg_available(platform_capabilities())?;
    run_contact_sheet_export_inner(
        ffmpeg,
        input,
        output,
        title,
        duration_secs,
        grid,
        timeout,
        cancel,
        None,
    )
}

/// Run the complete contact-sheet workflow into a path owned by
/// [`reserve_contact_sheet_file_path`].
///
/// The placeholder identity is verified before publication; a replaced or
/// modified target fails without overwriting it. The placeholder is removed
/// only when it is still owned by the reservation on error, timeout, or
/// cancellation.
#[allow(clippy::too_many_arguments)]
pub fn run_contact_sheet_export_reserved(
    ffmpeg: &Path,
    input: &Path,
    mut reservation: ExportReservation,
    title: &str,
    duration_secs: f64,
    grid: ContactSheetGrid,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(), ExportError> {
    ensure_ffmpeg_available(platform_capabilities())?;
    let output = reservation.path().to_owned();
    run_contact_sheet_export_inner(
        ffmpeg,
        input,
        &output,
        title,
        duration_secs,
        grid,
        timeout,
        cancel,
        Some(&mut reservation),
    )
}

#[allow(clippy::too_many_arguments)]
fn run_contact_sheet_export_inner(
    ffmpeg: &Path,
    input: &Path,
    output: &Path,
    title: &str,
    duration_secs: f64,
    grid: ContactSheetGrid,
    timeout: Duration,
    cancel: &AtomicBool,
    reservation: Option<&mut ExportReservation>,
) -> Result<(), ExportError> {
    if !input.is_file() {
        return Err(ExportError::InvalidRequest(format!(
            "input media not found: {}",
            input.display()
        )));
    }
    let timestamps = contact_sheet_timestamps(duration_secs, grid);
    if timestamps.is_empty() {
        return Err(ExportError::InvalidRequest(
            "media duration must be greater than zero".to_string(),
        ));
    }
    let deadline = Instant::now() + timeout;
    let mut frames = Vec::with_capacity(timestamps.len());
    for timestamp in &timestamps {
        if cancel.load(Ordering::SeqCst) {
            return Err(ExportError::Cancelled);
        }
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .ok_or(ExportError::Timeout(timeout.as_secs()))?;
        let args = build_frame_extract_args(
            input,
            *timestamp,
            CONTACT_SHEET_TILE_WIDTH,
            CONTACT_SHEET_TILE_HEIGHT,
        );
        let output = run_command_with_control(ffmpeg, &args, remaining, Some(cancel), true)?;
        if !output.status.success() {
            return Err(ExportError::FfmpegFailed(stderr_summary(
                &output.stderr,
                output.status,
            )));
        }
        let decoded = image::load_from_memory_with_format(&output.stdout, ImageFormat::Png)
            .map_err(|err| ExportError::Image(err.to_string()))?
            .to_rgba8();
        frames.push(decoded);
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(ExportError::Cancelled);
    }
    compose_contact_sheet_png_inner(&frames, title, &timestamps, grid, output, reservation)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(format: ExportFormat) -> ExportRequest {
        ExportRequest {
            input: PathBuf::from("/tmp/in put.mp4"),
            output: PathBuf::from("/tmp/out file.bin"),
            start_secs: 12.5,
            end_secs: 22.0,
            format,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        }
    }

    #[test]
    fn failed_export_preserves_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut req = request(ExportFormat::CopyVideo);
        req.output = dir.path().join("existing.mkv");
        std::fs::write(&req.output, b"original").unwrap();
        assert!(
            run_ffmpeg_export(
                &dir.path().join("missing"),
                &req,
                Duration::from_secs(1),
                &AtomicBool::new(false)
            )
            .is_err()
        );
        assert_eq!(std::fs::read(&req.output).unwrap(), b"original");
    }

    #[test]
    fn cancelled_export_skips_process_launch() {
        let dir = tempfile::tempdir().unwrap();
        let mut req = request(ExportFormat::CopyVideo);
        req.output = dir.path().join("clip.mkv");
        let result = run_ffmpeg_export(
            &dir.path().join("missing"),
            &req,
            Duration::from_secs(1),
            &AtomicBool::new(true),
        );
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert_eq!(dir.path().read_dir().unwrap().count(), 0);
    }

    #[test]
    fn contact_sheet_export_preserves_existing_file() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("sheet.png");
        std::fs::write(&output, b"original").unwrap();
        assert!(
            compose_contact_sheet_png(&[], "Sheet", &[], ContactSheetGrid::ThreeByThree, &output)
                .is_err()
        );
        assert_eq!(std::fs::read(output).unwrap(), b"original");
    }

    fn arg_strings(args: &[OsString]) -> Vec<String> {
        args.iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    fn ffmpeg_supports_encoder(ffmpeg: &Path, encoder: &str) -> bool {
        let Ok(output) = Command::new(ffmpeg)
            .args(["-hide_banner", "-encoders"])
            .output()
        else {
            return false;
        };
        output.status.success()
            && String::from_utf8_lossy(&output.stdout)
                .lines()
                .any(|line| line.split_whitespace().nth(1) == Some(encoder))
    }

    /// Real-ffmpeg tests generate H.264 fixtures, so they need both an
    /// `ffmpeg` binary and the `libx264` encoder (for example, Fedora's
    /// `ffmpeg-free` package ships ffmpeg without `libx264`).
    fn ffmpeg_with_libx264_or_skip() -> Option<PathBuf> {
        let Some(ffmpeg) = detect_ffmpeg_binary(None) else {
            eprintln!("skipping: ffmpeg is not installed");
            return None;
        };
        if !ffmpeg_supports_encoder(&ffmpeg, "libx264") {
            eprintln!(
                "skipping: ffmpeg at {} does not provide the libx264 encoder",
                ffmpeg.display()
            );
            return None;
        }
        Some(ffmpeg)
    }

    #[test]
    fn export_format_round_trips_and_extensions() {
        for format in ExportFormat::ALL {
            assert_eq!(format.to_string().parse::<ExportFormat>().unwrap(), format);
            let json = serde_json::to_string(&format).unwrap();
            let back: ExportFormat = serde_json::from_str(&json).unwrap();
            assert_eq!(back, format);
        }
        assert_eq!(ExportFormat::CopyVideo.extension(), "mkv");
        assert_eq!(ExportFormat::EncodeMp4.extension(), "mp4");
        assert_eq!(ExportFormat::AudioOnly.extension(), "mka");
        assert_eq!(ExportFormat::Gif.extension(), "gif");
        assert_eq!(ExportFormat::WebP.extension(), "webp");
        assert_eq!(
            "encode_mp4".parse::<ExportFormat>().unwrap(),
            ExportFormat::EncodeMp4
        );
        assert_eq!(
            "mp4".parse::<ExportFormat>().unwrap(),
            ExportFormat::EncodeMp4
        );
        assert_eq!(ExportFormat::EncodeMp4.label(), "Video Clip (H.264 MP4)");
        assert!(ExportFormat::EncodeMp4.reencodes_video());
        assert!(!ExportFormat::CopyVideo.reencodes_video());
        assert!(!ExportFormat::AudioOnly.reencodes_video());
        assert!(ExportFormat::Gif.reencodes_video());
        assert!(ExportFormat::WebP.reencodes_video());
        assert!("bogus".parse::<ExportFormat>().is_err());
    }

    #[test]
    fn encode_mp4_argv_uses_x264_aac_faststart_and_output_seek() {
        let args = arg_strings(&build_ffmpeg_args(&request(ExportFormat::EncodeMp4)).unwrap());
        assert!(args.windows(2).any(|w| w == ["-c:v", "libx264"]));
        assert!(args.windows(2).any(|w| w == ["-c:a", "aac"]));
        assert!(args.windows(2).any(|w| w == ["-movflags", "+faststart"]));
        assert!(args.windows(2).any(|w| w == ["-ss", "12.500"]));
        assert!(args.windows(2).any(|w| w == ["-t", "9.500"]));
        let input_index = args.iter().position(|arg| arg == "-i").unwrap();
        let seek_index = args.iter().position(|arg| arg == "-ss").unwrap();
        assert!(
            seek_index > input_index,
            "re-encoded cuts must seek after input for subtitle timing"
        );
        assert!(!args.contains(&"-vf".to_string()));
    }

    #[test]
    fn subtitle_burn_in_escapes_special_path_characters() {
        let path = Path::new("/tmp/burn: 'quote' [brackets], semi; space/sub.srt");
        assert_eq!(
            escape_subtitles_filter_path(path),
            r"/tmp/burn\\: \\\'quote\\\' \[brackets\]\, semi\; space/sub.srt"
        );
        let mut req = request(ExportFormat::EncodeMp4);
        req.burn_subtitle = Some(ExportSubtitle::external(path.to_path_buf()));
        let args = arg_strings(&build_ffmpeg_args(&req).unwrap());
        let vf = args
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .expect("-vf");
        assert_eq!(
            vf,
            r"subtitles=/tmp/burn\\: \\\'quote\\\' \[brackets\]\, semi\; space/sub.srt"
        );
    }

    #[test]
    fn subtitle_burn_in_escapes_backslashes_and_quotes() {
        assert_eq!(
            escape_subtitles_filter_path(Path::new(r"C:\a\b's.srt")),
            r"C\\:\\\\a\\\\b\\\'s.srt"
        );
        assert_eq!(
            escape_subtitles_filter_path(Path::new(r#"/tmp/a"b/su'b,c;[d].srt"#)),
            r#"/tmp/a"b/su\\\'b\,c\;\[d\].srt"#
        );
    }

    #[test]
    fn subtitle_burn_in_applies_delay_around_subtitles_filter() {
        let mut req = request(ExportFormat::EncodeMp4);
        req.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/subs.srt"),
            delay_secs: 0.5,
            style: None,
            encoding: None,
        });
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .expect("-vf");
        assert_eq!(
            vf,
            "setpts=PTS-0.500/TB,subtitles=/tmp/subs.srt,setpts=PTS+0.500/TB"
        );

        req.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/subs.srt"),
            delay_secs: -0.25,
            style: None,
            encoding: None,
        });
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert_eq!(
            vf,
            "setpts=PTS+0.250/TB,subtitles=/tmp/subs.srt,setpts=PTS-0.250/TB"
        );

        req.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/subs.srt"),
            delay_secs: 0.0,
            style: None,
            encoding: None,
        });
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert_eq!(vf, "subtitles=/tmp/subs.srt");

        req.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/subs.srt"),
            delay_secs: f64::NAN,
            style: None,
            encoding: None,
        });
        assert!(matches!(
            build_ffmpeg_args(&req),
            Err(ExportError::InvalidRequest(_))
        ));
    }

    #[test]
    fn subtitle_burn_in_maps_style_and_encoding_to_filter_options() {
        let mut style = ExportSubtitleStyle::from_config(&SubtitleConfig::default());
        style.color = "#FFFF0000".to_string();
        style.bold = true;
        style.bg_opacity = 0.85;
        let mut req = request(ExportFormat::EncodeMp4);
        req.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/subs.srt"),
            delay_secs: 0.0,
            style: Some(style),
            encoding: Some("GBK".to_string()),
        });
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(
            vf.starts_with("subtitles=/tmp/subs.srt:charenc=GB18030:force_style="),
            "{vf}"
        );
        assert!(
            vf.contains(
                r"FontName=Noto Sans CJK SC\,FontSize=42\,PrimaryColour=&H000000FF\,OutlineColour=&H33000000\,Outline=2.5\,Bold=-1\,Alignment=2\,BorderStyle=3\,BackColour=&H26000000"
            ),
            "{vf}"
        );

        let mut req_auto = request(ExportFormat::EncodeMp4);
        let mut default_style = ExportSubtitleStyle::from_config(&SubtitleConfig::default());
        default_style.pos = 10;
        req_auto.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/subs.srt"),
            delay_secs: 0.0,
            style: Some(default_style),
            encoding: Some("uchardet".to_string()),
        });
        let vf_auto = arg_strings(&build_ffmpeg_args(&req_auto).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(!vf_auto.contains("charenc="), "{vf_auto}");
        assert!(vf_auto.contains("Alignment=8"), "{vf_auto}");
        assert!(vf_auto.contains("PrimaryColour=&H00FFFFFF"), "{vf_auto}");
        assert!(!vf_auto.contains("BorderStyle=3"), "{vf_auto}");
    }

    #[test]
    fn subtitle_style_values_are_escaped_for_the_filtergraph() {
        assert_eq!(ass_color_from_hex("#FFFFFF", "#000000"), "&H00FFFFFF");
        assert_eq!(ass_color_from_hex("#CC000000", "#FFFFFF"), "&H33000000");
        assert_eq!(ass_color_from_hex("#80FF8040", "#FFFFFF"), "&H7F4080FF");
        assert_eq!(ass_color_from_hex("bogus", "#FFFFFF"), "&H00FFFFFF");

        let mut style = ExportSubtitleStyle::from_config(&SubtitleConfig::default());
        style.font = "Bad,Font: 'X'".to_string();
        let mut req = request(ExportFormat::EncodeMp4);
        req.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/subs.srt"),
            delay_secs: 0.0,
            style: Some(style),
            encoding: None,
        });
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(
            vf.contains(r"FontName=Bad\,Font\\: \\\'X\\\'\,FontSize=42"),
            "{vf}"
        );
    }

    #[test]
    fn override_ass_controls_force_style_for_ass_ssa_and_plain_subtitles() {
        let mut style = ExportSubtitleStyle::from_config(&SubtitleConfig::default());
        assert!(!style.override_ass);

        for path in ["/tmp/subs.ass", "/tmp/subs.SSA"] {
            let mut req = request(ExportFormat::EncodeMp4);
            req.burn_subtitle = Some(ExportSubtitle {
                path: PathBuf::from(path),
                delay_secs: 0.0,
                style: Some(style.clone()),
                encoding: None,
            });
            let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
                .windows(2)
                .find(|w| w[0] == "-vf")
                .map(|w| w[1].clone())
                .unwrap();
            assert!(
                !vf.contains("force_style="),
                "ASS/SSA authored style should be preserved: {vf}"
            );
            assert!(vf.starts_with(&format!("subtitles={path}")), "{vf}");
        }

        for path in ["/tmp/subs.srt", "/tmp/subs.vtt"] {
            let mut req = request(ExportFormat::EncodeMp4);
            req.burn_subtitle = Some(ExportSubtitle {
                path: PathBuf::from(path),
                delay_secs: 0.0,
                style: Some(style.clone()),
                encoding: None,
            });
            let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
                .windows(2)
                .find(|w| w[0] == "-vf")
                .map(|w| w[1].clone())
                .unwrap();
            assert!(
                vf.contains(":force_style="),
                "plain subtitles should still receive style mapping: {vf}"
            );
        }

        style.override_ass = true;
        let mut req = request(ExportFormat::EncodeMp4);
        req.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/subs.ass"),
            delay_secs: 0.0,
            style: Some(style),
            encoding: None,
        });
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(
            vf.starts_with("subtitles=/tmp/subs.ass:force_style="),
            "override_ass should force configured style onto ASS: {vf}"
        );

        let config = SubtitleConfig {
            override_ass: true,
            secondary_color: "#7DD3FC".to_string(),
            secondary_pos: 12,
            secondary_font_size: 28.0,
            secondary_scale: 1.25,
            secondary_bold: true,
            ..SubtitleConfig::default()
        };
        let primary = ExportSubtitleStyle::from_config(&config);
        assert!(primary.override_ass);
        let secondary = ExportSubtitleStyle::secondary_from_config(&config);
        assert!(secondary.override_ass);
        assert_eq!(secondary.font_size, 28.0);
        assert_eq!(secondary.scale, 1.25);
        assert_eq!(secondary.pos, 12);
        assert_eq!(secondary.color, "#7DD3FC");
        assert!(secondary.bold);
    }

    #[test]
    fn export_request_and_subtitle_style_deserialize_backwards_compatibly() {
        let json = serde_json::json!({
            "input": "/tmp/in.mp4",
            "output": "/tmp/out.mp4",
            "start_secs": 0.0,
            "end_secs": 1.0,
            "format": "encode_mp4",
            "burn_subtitle": {
                "path": "/tmp/subs.srt",
                "delay_secs": 0.25,
                "style": {
                    "font": "Noto Sans CJK SC",
                    "font_size": 42.0,
                    "scale": 1.0,
                    "pos": 100,
                    "color": "#FFFFFF",
                    "border_size": 2.5,
                    "border_color": "#CC000000",
                    "bg_opacity": 0.0,
                    "bold": false
                },
                "encoding": "UTF-8"
            },
            "video_crop": null,
            "rotation": "deg0"
        });
        let request: ExportRequest = serde_json::from_value(json).unwrap();
        assert!(request.burn_secondary_subtitle.is_none());
        let style = request
            .burn_subtitle
            .as_ref()
            .and_then(|subtitle| subtitle.style.as_ref())
            .unwrap();
        assert!(!style.override_ass);

        let serialized = serde_json::to_value(&request).unwrap();
        assert!(
            serialized
                .get("burn_secondary_subtitle")
                .is_some_and(serde_json::Value::is_null)
        );
        let round_trip: ExportRequest = serde_json::from_value(serialized).unwrap();
        assert_eq!(round_trip, request);
    }

    #[test]
    fn bilingual_burn_in_builds_two_subtitle_filters_with_per_track_style_and_shared_delay() {
        let mut primary_style = ExportSubtitleStyle::from_config(&SubtitleConfig::default());
        primary_style.color = "#FF0000".to_string();
        let mut secondary_style =
            ExportSubtitleStyle::secondary_from_config(&SubtitleConfig::default());
        secondary_style.color = "#0000FF".to_string();
        secondary_style.override_ass = false;

        let mut req = request(ExportFormat::EncodeMp4);
        req.burn_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/primary.srt"),
            delay_secs: 0.5,
            style: Some(primary_style),
            encoding: None,
        });
        req.burn_secondary_subtitle = Some(ExportSubtitle {
            path: PathBuf::from("/tmp/secondary.ass"),
            delay_secs: 0.5,
            style: Some(secondary_style),
            encoding: None,
        });
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert_eq!(vf.matches("setpts=PTS-0.500/TB").count(), 1, "{vf}");
        assert_eq!(vf.matches("setpts=PTS+0.500/TB").count(), 1, "{vf}");
        let primary_index = vf.find("subtitles=/tmp/primary.srt:force_style=").unwrap();
        let secondary_index = vf.find("subtitles=/tmp/secondary.ass").unwrap();
        assert!(primary_index < secondary_index, "{vf}");
        assert_eq!(
            vf.matches("force_style=").count(),
            1,
            "ASS secondary track should preserve authored style: {vf}"
        );
        assert!(
            vf.starts_with("setpts=PTS-0.500/TB,") && vf.ends_with(",setpts=PTS+0.500/TB"),
            "{vf}"
        );

        // Different per-track delays stay isolated around each subtitles filter.
        req.burn_subtitle.as_mut().unwrap().delay_secs = 0.5;
        req.burn_subtitle.as_mut().unwrap().style = None;
        req.burn_secondary_subtitle.as_mut().unwrap().delay_secs = -0.25;
        req.burn_secondary_subtitle.as_mut().unwrap().style = None;
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert_eq!(
            vf,
            "setpts=PTS-0.500/TB,subtitles=/tmp/primary.srt,setpts=PTS+0.500/TB,\
             setpts=PTS+0.250/TB,subtitles=/tmp/secondary.ass,setpts=PTS-0.250/TB"
        );

        req.burn_secondary_subtitle.as_mut().unwrap().delay_secs = f64::NAN;
        assert!(matches!(
            build_ffmpeg_args(&req),
            Err(ExportError::InvalidRequest(_))
        ));
        req.burn_secondary_subtitle.as_mut().unwrap().delay_secs = 0.0;
        req.burn_secondary_subtitle.as_mut().unwrap().path = PathBuf::new();
        assert!(matches!(
            build_ffmpeg_args(&req),
            Err(ExportError::InvalidRequest(_))
        ));
    }

    #[test]
    fn bilingual_burn_in_composes_with_gif_and_webp_filters() {
        let mut req = request(ExportFormat::Gif);
        req.burn_subtitle = Some(ExportSubtitle::external("/tmp/primary.srt"));
        req.burn_secondary_subtitle = Some(ExportSubtitle::external("/tmp/secondary.srt"));
        let gif = arg_strings(&build_ffmpeg_args(&req).unwrap());
        let graph = gif
            .windows(2)
            .find(|w| w[0] == "-filter_complex")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(
            graph.starts_with(
                "[0:v]subtitles=/tmp/primary.srt,subtitles=/tmp/secondary.srt,fps=15,"
            ),
            "{graph}"
        );

        req.format = ExportFormat::WebP;
        let webp = arg_strings(&build_ffmpeg_args(&req).unwrap());
        let vf = webp
            .windows(2)
            .find(|w| w[0] == "-filter:v")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(
            vf.starts_with("subtitles=/tmp/primary.srt,subtitles=/tmp/secondary.srt,fps=15,"),
            "{vf}"
        );
    }

    #[test]
    fn embedded_subtitle_extract_args_map_stream_ordinal_and_escape_paths() {
        let args = arg_strings(&build_embedded_subtitle_extract_args(
            Path::new("/tmp/in put: 'a'.mkv"),
            2,
            Path::new("/tmp/out.srt"),
        ));
        assert!(
            args.windows(2)
                .any(|w| w == ["-protocol_whitelist", "file"])
        );
        assert!(
            args.windows(2)
                .any(|w| w == ["-i", "file:/tmp/in put: 'a'.mkv"])
        );
        assert!(args.windows(2).any(|w| w == ["-map", "0:s:2"]));
        assert!(args.windows(2).any(|w| w == ["-c:s", "srt"]));
        assert_eq!(args.last().map(String::as_str), Some("file:/tmp/out.srt"));

        let first = arg_strings(&build_embedded_subtitle_extract_args(
            Path::new("input.mkv"),
            0,
            Path::new("extracted.srt"),
        ));
        assert!(first.windows(2).any(|w| w == ["-map", "0:s:0"]));

        let ass = arg_strings(&build_embedded_subtitle_extract_args_for_format(
            Path::new("input.mkv"),
            1,
            Path::new("extracted.ass"),
            EmbeddedSubtitleFormat::Ass,
        ));
        assert!(ass.windows(2).any(|w| w == ["-map", "0:s:1"]));
        assert!(ass.windows(2).any(|w| w == ["-c:s", "ass"]));
        assert_eq!(ass.last().map(String::as_str), Some("file:extracted.ass"));
        assert_eq!(EmbeddedSubtitleFormat::Ass.extension(), "ass");
        assert!(EmbeddedSubtitleFormat::Ass.preserves_authored_style());
        assert_eq!(EmbeddedSubtitleFormat::Srt.extension(), "srt");
        assert!(!EmbeddedSubtitleFormat::Srt.preserves_authored_style());
    }

    #[cfg(unix)]
    #[test]
    fn embedded_subtitle_export_extraction_cancellation_removes_owned_temp_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let scratch = tempfile::tempdir().unwrap();
        let script = dir.path().join("hang-extract.sh");
        std::fs::write(&script, "#!/bin/sh\nwhile true; do sleep 1; done\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let cancel_worker = cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            cancel_worker.store(true, Ordering::SeqCst);
        });
        let started = Instant::now();
        let result = extract_embedded_subtitle_for_export_in(
            &script,
            &dir.path().join("muxed.mkv"),
            0,
            EmbeddedSubtitleFormat::Srt,
            scratch.path(),
            Duration::from_secs(10),
            &cancel,
        );
        canceller.join().unwrap();
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_eq!(std::fs::read_dir(scratch.path()).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn embedded_subtitle_export_extraction_owns_and_cleans_temporary_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-extract.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nprev=''\nmap=''\nout=''\nfor arg in \"$@\"; do\n\
             if [ \"$prev\" = \"-map\" ]; then map=\"$arg\"; fi\n\
             prev=\"$arg\"\nout=\"$arg\"\ndone\n\
             if [ \"$map\" != \"0:s:1\" ]; then echo \"bad map $map\" >&2; exit 9; fi\n\
             printf '1\\n00:00:00,000 --> 00:00:01,000\\nExtracted\\n' > \"${out#file:}\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let extracted = extract_embedded_subtitle_for_export(
            &script,
            &dir.path().join("muxed.mkv"),
            1,
            Duration::from_secs(5),
            &AtomicBool::new(false),
        )
        .unwrap();
        let path = extracted.path().to_path_buf();
        assert!(path.is_file());
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("Extracted")
        );
        drop(extracted);
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn embedded_subtitle_export_extraction_reports_failure_and_cleans_up() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fail-extract.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho 'no subtitle stream' >&2\nexit 7\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let result = extract_embedded_subtitle_for_export(
            &script,
            &dir.path().join("muxed.mkv"),
            0,
            Duration::from_secs(5),
            &AtomicBool::new(false),
        );
        match result {
            Err(ExportError::FfmpegFailed(message)) => {
                assert!(message.contains("no subtitle stream"), "{message}");
            }
            other => panic!("expected FfmpegFailed, got {other:?}"),
        }
        let result = extract_embedded_subtitle_for_export(
            &script,
            &dir.path().join("muxed.mkv"),
            0,
            Duration::from_secs(5),
            &AtomicBool::new(true),
        );
        assert!(matches!(result, Err(ExportError::Cancelled)));
    }

    #[test]
    fn configured_filters_compose_crop_rotation_subtitle_and_scaling() {
        let mut req = request(ExportFormat::EncodeMp4);
        req.video_crop = Some("640:360:0:40".to_string());
        req.rotation = VideoRotation::Deg90;
        req.burn_subtitle = Some(ExportSubtitle::external("/tmp/a:b/subs.srt"));
        let args = arg_strings(&build_ffmpeg_args(&req).unwrap());
        let vf = args
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .expect("-vf");
        assert_eq!(
            vf,
            r"crop=640:360:0:40,transpose=1,subtitles=/tmp/a\\:b/subs.srt"
        );

        req.rotation = VideoRotation::Deg180;
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(vf.starts_with("crop=640:360:0:40,transpose=1,transpose=1,"));

        req.rotation = VideoRotation::Deg270;
        let vf = arg_strings(&build_ffmpeg_args(&req).unwrap())
            .windows(2)
            .find(|w| w[0] == "-vf")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(vf.starts_with("crop=640:360:0:40,transpose=2,"));

        let gif = arg_strings(
            &build_ffmpeg_args(&ExportRequest {
                format: ExportFormat::Gif,
                ..req.clone()
            })
            .unwrap(),
        );
        let graph = gif
            .windows(2)
            .find(|w| w[0] == "-filter_complex")
            .map(|w| w[1].clone())
            .unwrap();
        assert!(graph.starts_with(
            r"[0:v]crop=640:360:0:40,transpose=2,subtitles=/tmp/a\\:b/subs.srt,fps=15,scale='min(480,iw)':-1:flags=lanczos,split[s0][s1]"
        ));
        assert!(graph.contains("palettegen"));
        assert!(graph.contains("[s1][p]paletteuse"));

        let webp = arg_strings(
            &build_ffmpeg_args(&ExportRequest {
                format: ExportFormat::WebP,
                ..req
            })
            .unwrap(),
        );
        let vf = webp
            .windows(2)
            .find(|w| w[0] == "-filter:v")
            .map(|w| w[1].clone())
            .unwrap();
        assert_eq!(
            vf,
            r"crop=640:360:0:40,transpose=2,subtitles=/tmp/a\\:b/subs.srt,fps=15,scale='min(640,iw)':-1:flags=lanczos"
        );
    }

    #[test]
    fn copy_formats_ignore_reencode_filters_and_reject_bad_crop_geometry() {
        let mut req = request(ExportFormat::CopyVideo);
        req.video_crop = Some("320:180:0:0".to_string());
        req.rotation = VideoRotation::Deg90;
        req.burn_subtitle = Some(ExportSubtitle::external("/tmp/subs.srt"));
        let args = arg_strings(&build_ffmpeg_args(&req).unwrap());
        assert!(args.windows(2).any(|w| w == ["-c", "copy"]));
        assert!(!args.contains(&"-vf".to_string()));
        assert!(!args.contains(&"-filter_complex".to_string()));
        assert!(!args.contains(&"libx264".to_string()));
        assert!(!args.iter().any(|arg| arg.contains("subtitles=")));
        let input_index = args.iter().position(|arg| arg == "-i").unwrap();
        let seek_index = args.iter().position(|arg| arg == "-ss").unwrap();
        assert!(seek_index < input_index, "stream copy keeps input seeking");

        let audio = arg_strings(
            &build_ffmpeg_args(&ExportRequest {
                format: ExportFormat::AudioOnly,
                ..req.clone()
            })
            .unwrap(),
        );
        assert!(audio.contains(&"-vn".to_string()));
        assert!(!audio.iter().any(|arg| arg.contains("subtitles=")));
        assert!(!audio.contains(&"-vf".to_string()));

        for bad in ["", "320:180", "320:0:0:0", "320:180:0:x", "-1:180:0:0"] {
            let mut req = request(ExportFormat::EncodeMp4);
            req.video_crop = Some(bad.to_string());
            assert!(
                matches!(build_ffmpeg_args(&req), Err(ExportError::InvalidRequest(_))),
                "crop {bad:?} should be rejected"
            );
        }
    }

    #[test]
    fn copy_video_argv_is_lossless_stream_copy() {
        let args = build_ffmpeg_args(&request(ExportFormat::CopyVideo)).unwrap();
        let args = arg_strings(&args);
        assert!(args.windows(2).any(|w| w == ["-ss", "12.500"]));
        assert!(args.contains(&"file:/tmp/in put.mp4".to_string()));
        assert!(
            args.windows(2)
                .any(|w| w == ["-protocol_whitelist", "file"])
        );
        assert!(args.windows(2).any(|w| w == ["-t", "9.500"]));
        assert!(args.windows(2).any(|w| w == ["-c", "copy"]));
        assert!(args.windows(2).any(|w| w == ["-map", "0"]));
        assert!(
            args.windows(2)
                .any(|w| w == ["-avoid_negative_ts", "make_zero"])
        );
        assert_eq!(
            args.last().map(String::as_str),
            Some("file:/tmp/out file.bin")
        );
        assert!(!args.iter().any(|arg| arg == "libx264"));
    }

    #[test]
    fn gif_argv_uses_split_palettegen_and_paletteuse() {
        let args = arg_strings(&build_ffmpeg_args(&request(ExportFormat::Gif)).unwrap());
        let graph = args
            .windows(2)
            .find(|w| w[0] == "-filter_complex")
            .map(|w| w[1].as_str())
            .expect("filter_complex");
        assert!(graph.contains("split[s0][s1]"));
        assert!(graph.contains("palettegen"));
        assert!(graph.contains("[s1][p]paletteuse"));
        assert!(args.windows(2).any(|w| w == ["-loop", "0"]));
        assert!(args.contains(&"-an".to_string()));
    }

    #[test]
    fn webp_and_audio_argv_cover_expected_codecs() {
        let webp = arg_strings(&build_ffmpeg_args(&request(ExportFormat::WebP)).unwrap());
        assert!(webp.windows(2).any(|w| w == ["-c:v", "libwebp"]));
        assert!(webp.windows(2).any(|w| w == ["-loop", "0"]));
        assert!(webp.contains(&"-an".to_string()));

        let audio = arg_strings(&build_ffmpeg_args(&request(ExportFormat::AudioOnly)).unwrap());
        assert!(audio.contains(&"-vn".to_string()));
        assert!(audio.windows(2).any(|w| w == ["-c:a", "copy"]));
    }

    #[test]
    fn export_request_validation_rejects_bad_ranges() {
        let mut req = request(ExportFormat::CopyVideo);
        assert_eq!(req.timing().unwrap(), (12.5, 9.5));
        req.end_secs = 12.5;
        assert!(matches!(
            build_ffmpeg_args(&req),
            Err(ExportError::InvalidRequest(_))
        ));
        req.end_secs = f64::NAN;
        assert!(matches!(
            build_ffmpeg_args(&req),
            Err(ExportError::InvalidRequest(_))
        ));
    }

    #[test]
    fn export_filenames_are_sanitized_and_collision_free() {
        assert_eq!(
            sanitize_export_title("  My/Movie: Part 1?.mkv  "),
            "My-Movie-Part-1-mkv"
        );
        assert_eq!(sanitize_export_title("...."), "clip");
        assert_eq!(sanitize_export_title(""), "clip");
        assert!(!sanitize_export_title("../../etc/passwd").contains('/'));

        let dir = tempfile::tempdir().unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let stamp = screenshot_timestamp(time);
        let first =
            reserve_export_file_path(dir.path(), "Movie: Title", ExportFormat::Gif, time).unwrap();
        let first_path = first.path();
        let first_name = first_path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert_eq!(first_name, format!("Movie-Title-{stamp}.gif"));
        assert_eq!(std::fs::metadata(first_path).unwrap().len(), 0);
        let second =
            reserve_export_file_path(dir.path(), "Movie: Title", ExportFormat::Gif, time).unwrap();
        assert_eq!(
            second.path().file_name().unwrap().to_string_lossy(),
            format!("Movie-Title-{stamp}-1.gif")
        );
        assert_eq!(std::fs::metadata(second.path()).unwrap().len(), 0);
        let sheet = reserve_contact_sheet_file_path(dir.path(), "Movie: Title", time).unwrap();
        assert_eq!(
            sheet.path().file_name().unwrap().to_string_lossy(),
            format!("Movie-Title-contact-{stamp}.png")
        );
        assert_eq!(std::fs::metadata(sheet.path()).unwrap().len(), 0);
    }

    #[test]
    fn concurrent_export_path_reservations_never_collide() {
        let dir = tempfile::tempdir().unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let dir = dir.path().to_path_buf();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    reserve_export_file_path(&dir, "Same Second", ExportFormat::CopyVideo, time)
                        .unwrap()
                })
            })
            .collect();
        let reservations: Vec<ExportReservation> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        let paths: std::collections::HashSet<PathBuf> = reservations
            .iter()
            .map(|reservation| reservation.path().to_path_buf())
            .collect();
        assert_eq!(paths.len(), 8);
        for reservation in &reservations {
            let path = reservation.path();
            assert!(path.is_file());
            assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        }
    }

    #[test]
    fn export_argv_requests_machine_readable_progress() {
        for format in ExportFormat::ALL {
            let args = arg_strings(&build_ffmpeg_args(&request(format)).unwrap());
            assert!(
                args.windows(2).any(|w| w == ["-progress", "pipe:1"]),
                "missing -progress pipe:1 for {format}"
            );
            assert!(
                args.contains(&"-nostats".to_string()),
                "missing -nostats for {format}"
            );
        }
    }

    #[test]
    fn ffmpeg_progress_lines_parse_and_clamp() {
        assert_eq!(parse_progress_line("out_time_us=2500000", 10.0), Some(0.25));
        assert_eq!(parse_progress_line("out_time_ms=2500000", 10.0), Some(0.25));
        assert_eq!(parse_progress_line("out_time_us=0", 10.0), Some(0.0));
        assert_eq!(parse_progress_line("out_time_us=-500000", 10.0), Some(0.0));
        assert_eq!(
            parse_progress_line("out_time_us=999999999", 10.0),
            Some(1.0)
        );
        assert_eq!(
            parse_progress_line("out_time_ms=999999999", 10.0),
            Some(1.0)
        );
        assert_eq!(parse_progress_line("progress=end", 10.0), Some(1.0));
        assert_eq!(parse_progress_line("progress=continue", 10.0), None);
        assert_eq!(parse_progress_line("out_time_us=abc", 10.0), None);
        assert_eq!(parse_progress_line("out_time_us=1000", 0.0), None);
    }

    #[test]
    fn reserved_export_cleans_placeholder_on_error_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let existing = dir.path().join("existing.mkv");
        std::fs::write(&existing, b"original").unwrap();
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: existing.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let raw_result = run_ffmpeg_export(
            &dir.path().join("missing"),
            &request,
            Duration::from_secs(1),
            &AtomicBool::new(false),
        );
        assert!(raw_result.is_err());
        assert_eq!(std::fs::read(&existing).unwrap(), b"original");

        let existing_empty = dir.path().join("existing-empty.mkv");
        std::fs::write(&existing_empty, b"").unwrap();
        let request = ExportRequest {
            output: existing_empty.clone(),
            ..request
        };
        let raw_result = run_ffmpeg_export(
            &dir.path().join("missing"),
            &request,
            Duration::from_secs(1),
            &AtomicBool::new(false),
        );
        assert!(raw_result.is_err());
        assert!(existing_empty.exists());
        assert_eq!(std::fs::metadata(&existing_empty).unwrap().len(), 0);

        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let reserved_path = reservation.path().to_path_buf();
        assert_eq!(std::fs::metadata(&reserved_path).unwrap().len(), 0);
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: reserved_path.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let result = run_ffmpeg_export_reserved_with_progress(
            &dir.path().join("missing"),
            &request,
            reservation,
            Duration::from_secs(1),
            &AtomicBool::new(false),
            |_| {},
        );
        assert!(result.is_err());
        assert!(!reserved_path.exists());

        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let reserved_path = reservation.path().to_path_buf();
        let request = ExportRequest {
            output: reserved_path.clone(),
            ..request
        };
        let result = run_ffmpeg_export_reserved_with_progress(
            &dir.path().join("missing"),
            &request,
            reservation,
            Duration::from_secs(1),
            &AtomicBool::new(true),
            |_| {},
        );
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert!(!reserved_path.exists());
        assert_eq!(std::fs::read(&existing).unwrap(), b"original");
        assert!(existing_empty.exists());
    }

    fn replace_with_empty_file(path: &Path) {
        let replacement = path.with_extension("replacement");
        std::fs::write(&replacement, b"").unwrap();
        std::fs::remove_file(path).unwrap();
        std::fs::rename(&replacement, path).unwrap();
    }

    #[test]
    fn reservation_cleanup_preserves_replacement_empty_file_on_error_and_cancel() {
        let dir = tempfile::tempdir().unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        replace_with_empty_file(&output);
        drop(reservation);
        assert!(output.is_file());
        assert_eq!(std::fs::metadata(&output).unwrap().len(), 0);

        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        replace_with_empty_file(&output);
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: output.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let result = run_ffmpeg_export_reserved_with_progress(
            &dir.path().join("missing"),
            &request,
            reservation,
            Duration::from_secs(1),
            &AtomicBool::new(true),
            |_| {},
        );
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert!(output.is_file());
        assert_eq!(std::fs::metadata(&output).unwrap().len(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn publication_rejects_replacement_empty_file_without_overwriting_it() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ffmpeg.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nout=\"\"\nfor last do out=\"$last\"; done\n\
             printf 'encoded' > \"${out#file:}\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        replace_with_empty_file(&output);
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: output.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let result = run_ffmpeg_export_reserved_with_progress(
            &script,
            &request,
            reservation,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            |_| {},
        );
        assert!(matches!(result, Err(ExportError::Io(_))));
        assert!(output.is_file());
        assert_eq!(std::fs::metadata(&output).unwrap().len(), 0);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    fn unlink_and_recreate_empty_file(path: &Path) {
        std::fs::remove_file(path).unwrap();
        let file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .unwrap();
        drop(file);
    }

    #[cfg(unix)]
    #[test]
    fn cleanup_preserves_directly_unlinked_and_recreated_empty_file() {
        let dir = tempfile::tempdir().unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        unlink_and_recreate_empty_file(&output);
        drop(reservation);
        assert!(output.is_file());
        assert_eq!(std::fs::metadata(&output).unwrap().len(), 0);

        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        unlink_and_recreate_empty_file(&output);
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: output.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let result = run_ffmpeg_export_reserved_with_progress(
            &dir.path().join("missing"),
            &request,
            reservation,
            Duration::from_secs(1),
            &AtomicBool::new(true),
            |_| {},
        );
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert!(output.is_file());
        assert_eq!(std::fs::metadata(&output).unwrap().len(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn publication_rejects_directly_unlinked_and_recreated_empty_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ffmpeg.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nout=\"\"\nfor last do out=\"$last\"; done\n\
             printf 'encoded' > \"${out#file:}\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        unlink_and_recreate_empty_file(&output);
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: output.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let result = run_ffmpeg_export_reserved_with_progress(
            &script,
            &request,
            reservation,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            |_| {},
        );
        assert!(matches!(result, Err(ExportError::Io(_))));
        assert!(output.is_file());
        assert_eq!(std::fs::metadata(&output).unwrap().len(), 0);
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn ffmpeg_nonzero_exit_cleans_reserved_placeholder_and_reports_stderr() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("failing-ffmpeg.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nout=\"\"\nfor last do out=\"$last\"; done\n\
             printf 'out_time_us=500000\\nprogress=continue\\n' >&1\n\
             printf 'partial-output' > \"${out#file:}\"\n\
             printf 'decode exploded\\n' >&2\n\
             exit 23\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: output.clone(),
            start_secs: 0.0,
            end_secs: 2.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_callback = seen.clone();
        let result = run_ffmpeg_export_reserved_with_progress(
            &script,
            &request,
            reservation,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            move |fraction| {
                seen_callback
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .push(fraction);
            },
        );
        match result {
            Err(ExportError::FfmpegFailed(message)) => {
                assert!(message.contains("decode exploded"), "{message}");
            }
            other => panic!("expected FfmpegFailed, got {other:?}"),
        }
        assert!(!output.exists());
        let seen = seen.lock().unwrap_or_else(|err| err.into_inner());
        assert!(seen.iter().any(|p| (*p - 0.25).abs() < 1e-4), "{seen:?}");
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name != "failing-ffmpeg.sh")
            .collect();
        assert!(leftovers.is_empty(), "leftover files: {leftovers:?}");
    }

    #[cfg(unix)]
    #[test]
    fn successful_raw_export_does_not_clobber_existing_target() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ffmpeg.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nout=\"\"\nfor last do out=\"$last\"; done\n\
             printf 'replacement' > \"${out#file:}\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let existing = dir.path().join("existing.mkv");
        std::fs::write(&existing, b"original").unwrap();
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: existing.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let result = run_ffmpeg_export(
            &script,
            &request,
            Duration::from_secs(5),
            &AtomicBool::new(false),
        );
        match result {
            Err(ExportError::Io(err)) => {
                assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
            }
            other => panic!("expected Io AlreadyExists, got {other:?}"),
        }
        assert_eq!(std::fs::read(&existing).unwrap(), b"original");
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["existing.mkv", "fake-ffmpeg.sh"]);
    }

    #[test]
    fn reserved_contact_sheet_publication_preserves_replaced_target() {
        let dir = tempfile::tempdir().unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let mut reservation = reserve_contact_sheet_file_path(dir.path(), "Sheet", time).unwrap();
        let output = reservation.path().to_path_buf();
        std::fs::remove_file(&output).unwrap();
        std::fs::write(&output, b"precious").unwrap();
        let result = compose_contact_sheet_png_inner(
            &[],
            "Sheet",
            &[],
            ContactSheetGrid::ThreeByThree,
            &output,
            Some(&mut reservation),
        );
        assert!(matches!(result, Err(ExportError::Io(_))));
        drop(reservation);
        assert_eq!(std::fs::read(&output).unwrap(), b"precious");
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn progress_callback_reports_clamped_progress_and_publishes_reserved_output() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ffmpeg.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nout=\"\"\nfor last do out=\"$last\"; done\n\
             printf 'out_time_us=500000\\nout_time_ms=500000\\nprogress=continue\\n\
             out_time_us=999999999\\nout_time_us=abc\\nprogress=end\\n' >&1\n\
             printf 'encoded' > \"${out#file:}\"\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: output.clone(),
            start_secs: 0.0,
            end_secs: 2.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_callback = seen.clone();
        let result = run_ffmpeg_export_reserved_with_progress(
            &script,
            &request,
            reservation,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            move |fraction| {
                seen_callback
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .push(fraction);
            },
        );
        assert!(result.is_ok(), "{result:?}");
        assert_eq!(std::fs::read(&output).unwrap(), b"encoded");
        let seen = seen.lock().unwrap_or_else(|err| err.into_inner());
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|p| (0.0..=1.0).contains(p)));
        assert!(seen.iter().any(|p| (*p - 0.25).abs() < 1e-4));
        assert!(seen.contains(&1.0));
    }

    #[test]
    fn real_ffmpeg_export_reports_progress_into_reserved_path() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        let status = Command::new(&ffmpeg)
            .args([
                "-nostdin",
                "-y",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=2:size=160x90:rate=15",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&input)
            .status()
            .unwrap();
        assert!(status.success(), "failed to generate source video");
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation =
            reserve_export_file_path(dir.path(), "Progress", ExportFormat::CopyVideo, time)
                .unwrap();
        let output = reservation.path().to_path_buf();
        let request = ExportRequest {
            input,
            output: output.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let seen = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen_callback = seen.clone();
        let result = run_ffmpeg_export_reserved_with_progress(
            &ffmpeg,
            &request,
            reservation,
            Duration::from_secs(60),
            &AtomicBool::new(false),
            move |fraction| {
                seen_callback
                    .lock()
                    .unwrap_or_else(|err| err.into_inner())
                    .push(fraction);
            },
        );
        assert!(result.is_ok(), "{result:?}");
        assert!(std::fs::read(&output).unwrap().len() > 100);
        let seen = seen.lock().unwrap_or_else(|err| err.into_inner());
        assert!(!seen.is_empty());
        assert!(seen.iter().all(|p| (0.0..=1.0).contains(p)));
        assert!(seen.iter().any(|p| (*p - 1.0).abs() < 1e-6));
    }

    fn generate_real_export_source(ffmpeg: &Path, output: &Path) {
        let status = Command::new(ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=320x180:r=15:d=3",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=3",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(output)
            .status()
            .unwrap();
        assert!(status.success(), "failed to generate source video");
    }

    fn extract_gray_frame(ffmpeg: &Path, video: &Path) -> Vec<u8> {
        let output = Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
            .arg(video)
            .args([
                "-frames:v",
                "1",
                "-an",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "gray",
                "-",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "failed to decode {}: {}",
            video.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }

    fn extract_rgb_frame(ffmpeg: &Path, video: &Path) -> Vec<u8> {
        let output = Command::new(ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
            .arg(video)
            .args([
                "-frames:v",
                "1",
                "-an",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "-",
            ])
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "failed to decode {}: {}",
            video.display(),
            String::from_utf8_lossy(&output.stderr)
        );
        output.stdout
    }

    fn count_red_and_blue(frame: &[u8], width: u32, y_start: u32, y_end: u32) -> (usize, usize) {
        let mut red = 0;
        let mut blue = 0;
        for y in y_start..y_end {
            for x in 0..width {
                let offset = ((y * width + x) * 3) as usize;
                let (r, g, b) = (frame[offset], frame[offset + 1], frame[offset + 2]);
                if r > 120 && r > g.saturating_add(50) && r > b.saturating_add(50) {
                    red += 1;
                }
                if b > 120 && b > r.saturating_add(50) && b > g.saturating_add(50) {
                    blue += 1;
                }
            }
        }
        (red, blue)
    }

    fn generate_real_quadrant_source(ffmpeg: &Path, output: &Path) {
        let status = Command::new(ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-nostdin",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=320x180:r=15:d=2",
                "-vf",
                "drawbox=x=0:y=0:w=160:h=90:color=red:t=fill,\
                 drawbox=x=160:y=0:w=160:h=90:color=green:t=fill,\
                 drawbox=x=0:y=90:w=160:h=90:color=blue:t=fill,\
                 drawbox=x=160:y=90:w=160:h=90:color=yellow:t=fill",
                "-c:v",
                "libx264",
                "-preset",
                "ultrafast",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(output)
            .status()
            .unwrap();
        assert!(status.success(), "failed to generate quadrant source");
    }

    #[test]
    fn real_ffmpeg_encode_mp4_burns_special_subtitle_paths_with_correct_timing() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let subtitle_dir = dir.path().join("burn: 'quote' [brackets], semi; space");
        std::fs::create_dir_all(&subtitle_dir).unwrap();
        let subtitle = subtitle_dir.join("sub: 'cap' [v],1;.srt");
        std::fs::write(
            &subtitle,
            "1\n00:00:00,000 --> 00:00:00,500\nEARLY\n\n\
             2\n00:00:01,500 --> 00:00:02,500\nLATE\n",
        )
        .unwrap();

        let burned = dir.path().join("burned.mp4");
        let request = ExportRequest {
            input: input.clone(),
            output: burned.clone(),
            start_secs: 1.5,
            end_secs: 2.5,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: Some(ExportSubtitle::external(subtitle.clone())),
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_gray_frame(&ffmpeg, &burned);
        assert_eq!(frame.len(), 320 * 180);
        let bright = frame.iter().filter(|&&pixel| pixel > 100).count();
        assert!(
            bright > 20,
            "expected LATE subtitle after nonzero start, got {bright} bright pixels"
        );

        let gap = dir.path().join("gap.mp4");
        let request = ExportRequest {
            output: gap.clone(),
            start_secs: 0.7,
            end_secs: 1.2,
            ..request
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_gray_frame(&ffmpeg, &gap);
        assert!(
            frame.iter().all(|&pixel| pixel <= 60),
            "subtitle should not be burned into the cue gap after seeking"
        );
    }

    #[test]
    fn real_ffmpeg_delayed_and_styled_subtitle_burn_in_shifts_cue_timing() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let subtitle = dir.path().join("delayed.srt");
        std::fs::write(&subtitle, "1\n00:00:00,500 --> 00:00:01,000\nDELAYED\n").unwrap();
        let style = ExportSubtitleStyle::from_config(&SubtitleConfig::default());
        let build_request = |output: PathBuf, delay_secs: f64| ExportRequest {
            input: input.clone(),
            output,
            start_secs: 1.3,
            end_secs: 1.8,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: Some(ExportSubtitle {
                path: subtitle.clone(),
                delay_secs,
                style: Some(style.clone()),
                encoding: Some("UTF-8".to_string()),
            }),
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };

        let delayed = dir.path().join("delayed.mp4");
        run_ffmpeg_export(
            &ffmpeg,
            &build_request(delayed.clone(), 0.6),
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_gray_frame(&ffmpeg, &delayed);
        let bright = frame.iter().filter(|&&pixel| pixel > 100).count();
        assert!(
            bright > 20,
            "expected delayed cue at +0.6s in 1.3..1.8s window, got {bright} bright pixels"
        );

        let undelayed = dir.path().join("undelayed.mp4");
        run_ffmpeg_export(
            &ffmpeg,
            &build_request(undelayed.clone(), 0.0),
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_gray_frame(&ffmpeg, &undelayed);
        assert!(
            frame.iter().all(|&pixel| pixel <= 60),
            "cue should be absent without the delay shift"
        );
    }

    #[test]
    fn real_ffmpeg_bilingual_external_burn_in_renders_styled_top_and_bottom_tracks() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let primary = dir.path().join("primary.srt");
        std::fs::write(&primary, "1\n00:00:00,200 --> 00:00:00,700\nBOTTOM\n").unwrap();
        let secondary = dir.path().join("secondary.srt");
        std::fs::write(&secondary, "1\n00:00:00,200 --> 00:00:00,700\nTOP\n").unwrap();
        let config = SubtitleConfig {
            color: "#FF0000".to_string(),
            pos: 100,
            secondary_color: "#0000FF".to_string(),
            secondary_pos: 10,
            ..SubtitleConfig::default()
        };
        let primary_style = ExportSubtitleStyle::from_config(&config);
        let secondary_style = ExportSubtitleStyle::secondary_from_config(&config);
        let output = dir.path().join("bilingual.mp4");
        let request = ExportRequest {
            input,
            output: output.clone(),
            // The shared +0.3 s delay moves the 0.2..0.7 cues to 0.5..1.0.
            start_secs: 0.6,
            end_secs: 0.9,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: Some(ExportSubtitle {
                path: primary,
                delay_secs: 0.3,
                style: Some(primary_style),
                encoding: None,
            }),
            burn_secondary_subtitle: Some(ExportSubtitle {
                path: secondary,
                delay_secs: 0.3,
                style: Some(secondary_style),
                encoding: None,
            }),
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_rgb_frame(&ffmpeg, &output);
        assert_eq!(frame.len(), 320 * 180 * 3);
        let (top_red, top_blue) = count_red_and_blue(&frame, 320, 0, 90);
        let (bottom_red, bottom_blue) = count_red_and_blue(&frame, 320, 90, 180);
        assert!(
            bottom_red > 20 && bottom_red > bottom_blue,
            "expected red primary subtitle at the bottom, got red={bottom_red} blue={bottom_blue}"
        );
        assert!(
            top_blue > 20 && top_blue > top_red,
            "expected blue secondary subtitle at the top, got red={top_red} blue={top_blue}"
        );
    }

    #[test]
    fn real_ffmpeg_mixed_embedded_and_external_bilingual_burn_in_cleans_temp_files() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let embedded_source = dir.path().join("embedded.srt");
        std::fs::write(
            &embedded_source,
            "1\n00:00:00,000 --> 00:00:03,000\nEMBEDDED\n",
        )
        .unwrap();
        let external_source = dir.path().join("external.srt");
        std::fs::write(
            &external_source,
            "1\n00:00:00,000 --> 00:00:03,000\nEXTERNAL\n",
        )
        .unwrap();
        let muxed = dir.path().join("muxed.mkv");
        let status = Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
            .arg(&input)
            .arg("-i")
            .arg(&embedded_source)
            .args(["-map", "0", "-map", "1", "-c", "copy", "-c:s", "srt"])
            .arg(&muxed)
            .status()
            .unwrap();
        assert!(status.success(), "failed to mux embedded subtitle fixture");

        let extracted = extract_embedded_subtitle_for_export(
            &ffmpeg,
            &muxed,
            0,
            Duration::from_secs(30),
            &AtomicBool::new(false),
        )
        .unwrap();
        let extracted_path = extracted.path().to_path_buf();
        let config = SubtitleConfig {
            color: "#FF0000".to_string(),
            pos: 100,
            secondary_color: "#0000FF".to_string(),
            secondary_pos: 10,
            ..SubtitleConfig::default()
        };
        let primary_style = ExportSubtitleStyle::from_config(&config);
        let secondary_style = ExportSubtitleStyle::secondary_from_config(&config);

        // Embedded primary + external secondary.
        let output = dir.path().join("embedded-primary.mp4");
        let request = ExportRequest {
            input: muxed.clone(),
            output: output.clone(),
            start_secs: 0.2,
            end_secs: 0.8,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: Some(ExportSubtitle {
                path: extracted_path.clone(),
                delay_secs: 0.0,
                style: Some(primary_style.clone()),
                encoding: None,
            }),
            burn_secondary_subtitle: Some(ExportSubtitle {
                path: external_source.clone(),
                delay_secs: 0.0,
                style: Some(secondary_style.clone()),
                encoding: None,
            }),
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_rgb_frame(&ffmpeg, &output);
        let (bottom_red, _) = count_red_and_blue(&frame, 320, 90, 180);
        let (_, top_blue) = count_red_and_blue(&frame, 320, 0, 90);
        assert!(bottom_red > 20, "embedded primary should render red");
        assert!(top_blue > 20, "external secondary should render blue");

        // External primary + embedded secondary.
        let output = dir.path().join("embedded-secondary.mp4");
        let request = ExportRequest {
            output: output.clone(),
            burn_subtitle: Some(ExportSubtitle {
                path: external_source,
                delay_secs: 0.0,
                style: Some(primary_style),
                encoding: None,
            }),
            burn_secondary_subtitle: Some(ExportSubtitle {
                path: extracted_path.clone(),
                delay_secs: 0.0,
                style: Some(secondary_style),
                encoding: None,
            }),
            ..request
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_rgb_frame(&ffmpeg, &output);
        let (bottom_red, _) = count_red_and_blue(&frame, 320, 90, 180);
        let (_, top_blue) = count_red_and_blue(&frame, 320, 0, 90);
        assert!(bottom_red > 20, "external primary should render red");
        assert!(top_blue > 20, "embedded secondary should render blue");

        drop(extracted);
        assert!(!extracted_path.exists());
    }

    #[test]
    fn real_ffmpeg_embedded_primary_and_secondary_extraction_cleans_up_on_cancel() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let primary_source = dir.path().join("primary.srt");
        std::fs::write(
            &primary_source,
            "1\n00:00:00,000 --> 00:00:03,000\nPRIMARY\n",
        )
        .unwrap();
        let secondary_source = dir.path().join("secondary.srt");
        std::fs::write(
            &secondary_source,
            "1\n00:00:00,000 --> 00:00:03,000\nSECONDARY\n",
        )
        .unwrap();
        let muxed = dir.path().join("muxed-two-subs.mkv");
        let status = Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
            .arg(&input)
            .arg("-i")
            .arg(&primary_source)
            .arg("-i")
            .arg(&secondary_source)
            .args([
                "-map", "0", "-map", "1", "-map", "2", "-c", "copy", "-c:s", "srt",
            ])
            .arg(&muxed)
            .status()
            .unwrap();
        assert!(status.success(), "failed to mux two embedded subtitles");

        let extracted_primary = extract_embedded_subtitle_for_export(
            &ffmpeg,
            &muxed,
            0,
            Duration::from_secs(30),
            &AtomicBool::new(false),
        )
        .unwrap();
        let extracted_secondary = extract_embedded_subtitle_for_export(
            &ffmpeg,
            &muxed,
            1,
            Duration::from_secs(30),
            &AtomicBool::new(false),
        )
        .unwrap();
        let primary_path = extracted_primary.path().to_path_buf();
        let secondary_path = extracted_secondary.path().to_path_buf();
        assert!(
            std::fs::read_to_string(&primary_path)
                .unwrap()
                .contains("PRIMARY")
        );
        assert!(
            std::fs::read_to_string(&secondary_path)
                .unwrap()
                .contains("SECONDARY")
        );

        let config = SubtitleConfig {
            color: "#FF0000".to_string(),
            pos: 100,
            secondary_color: "#0000FF".to_string(),
            secondary_pos: 10,
            ..SubtitleConfig::default()
        };
        let output = dir.path().join("both-embedded.mp4");
        let request = ExportRequest {
            input: muxed,
            output: output.clone(),
            start_secs: 0.2,
            end_secs: 0.8,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: Some(ExportSubtitle {
                path: primary_path.clone(),
                delay_secs: 0.0,
                style: Some(ExportSubtitleStyle::from_config(&config)),
                encoding: None,
            }),
            burn_secondary_subtitle: Some(ExportSubtitle {
                path: secondary_path.clone(),
                delay_secs: 0.0,
                style: Some(ExportSubtitleStyle::secondary_from_config(&config)),
                encoding: None,
            }),
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_rgb_frame(&ffmpeg, &output);
        let (bottom_red, _) = count_red_and_blue(&frame, 320, 90, 180);
        let (_, top_blue) = count_red_and_blue(&frame, 320, 0, 90);
        assert!(bottom_red > 20, "embedded primary should render red");
        assert!(top_blue > 20, "embedded secondary should render blue");

        // A cancelled export returns immediately and dropping the guards owns
        // cleanup of both extracted temporary files.
        let cancelled = dir.path().join("cancelled-bilingual.mp4");
        let cancelled_request = ExportRequest {
            output: cancelled.clone(),
            ..request
        };
        let result = run_ffmpeg_export(
            &ffmpeg,
            &cancelled_request,
            Duration::from_secs(10),
            &AtomicBool::new(true),
        );
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert!(!cancelled.exists());
        drop(extracted_primary);
        drop(extracted_secondary);
        assert!(!primary_path.exists());
        assert!(!secondary_path.exists());
    }

    fn write_ass_fixture(path: &Path) {
        std::fs::write(
            path,
            "[Script Info]\n\
             ScriptType: v4.00+\n\
             PlayResX: 320\n\
             PlayResY: 180\n\
             ScaledBorderAndShadow: yes\n\n\
             [V4+ Styles]\n\
             Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n\
             Style: Default,Noto Sans CJK SC,42,&H000000FF,&H000000FF,&H00000000,&H00000000,0,0,0,0,100,100,0,0,1,2,0,2,10,10,10,1\n\n\
             [Events]\n\
             Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n\
             Dialogue: 0,0:00:00.00,0:00:03.00,Default,,0,0,0,,ASS\n",
        )
        .unwrap();
    }

    #[test]
    fn real_ffmpeg_ass_burn_in_respects_override_ass_and_preserves_embedded_ass() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let ass = dir.path().join("authored.ass");
        write_ass_fixture(&ass);
        let config = SubtitleConfig {
            color: "#0000FF".to_string(),
            pos: 100,
            ..SubtitleConfig::default()
        };
        let style = ExportSubtitleStyle::from_config(&config);
        assert!(!style.override_ass);

        let preserved = dir.path().join("preserved-ass.mp4");
        let request = ExportRequest {
            input: input.clone(),
            output: preserved.clone(),
            start_secs: 0.2,
            end_secs: 0.8,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: Some(ExportSubtitle {
                path: ass.clone(),
                delay_secs: 0.0,
                style: Some(style.clone()),
                encoding: None,
            }),
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_rgb_frame(&ffmpeg, &preserved);
        let (red, blue) = count_red_and_blue(&frame, 320, 0, 180);
        assert!(
            red > 20 && red > blue,
            "authored red ASS style should be preserved, got red={red} blue={blue}"
        );

        let mut override_style = style;
        override_style.override_ass = true;
        let overridden = dir.path().join("overridden-ass.mp4");
        let request = ExportRequest {
            output: overridden.clone(),
            burn_subtitle: Some(ExportSubtitle {
                path: ass.clone(),
                delay_secs: 0.0,
                style: Some(override_style),
                encoding: None,
            }),
            ..request
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_rgb_frame(&ffmpeg, &overridden);
        let (red, blue) = count_red_and_blue(&frame, 320, 0, 180);
        assert!(
            blue > 20 && blue > red,
            "override_ass should apply the blue configured style, got red={red} blue={blue}"
        );

        // Embedded ASS tracks extracted as .ass keep their authored style.
        let muxed = dir.path().join("muxed-ass.mkv");
        let status = Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
            .arg(&input)
            .arg("-i")
            .arg(&ass)
            .args([
                "-map", "0", "-map", "1", "-c:v", "copy", "-c:a", "copy", "-c:s", "ass",
            ])
            .arg(&muxed)
            .status()
            .unwrap();
        assert!(status.success(), "failed to mux ASS subtitle fixture");
        let extracted = extract_embedded_subtitle_for_export_with_format(
            &ffmpeg,
            &muxed,
            0,
            EmbeddedSubtitleFormat::Ass,
            Duration::from_secs(30),
            &AtomicBool::new(false),
        )
        .unwrap();
        let extracted_path = extracted.path().to_path_buf();
        assert_eq!(
            extracted_path.extension().and_then(OsStr::to_str),
            Some("ass")
        );
        let content = std::fs::read_to_string(&extracted_path).unwrap();
        assert!(
            content.contains("[V4+ Styles]") && content.contains("Style: Default"),
            "extracted ASS should preserve styles: {content}"
        );
        drop(extracted);
        assert!(!extracted_path.exists());
    }

    #[test]
    fn real_ffmpeg_extracts_and_burns_embedded_subtitle_track() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let subtitle = dir.path().join("embedded.srt");
        std::fs::write(&subtitle, "1\n00:00:01,500 --> 00:00:02,500\nEMBEDDED\n").unwrap();
        let muxed = dir.path().join("muxed.mkv");
        let status = Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y", "-i"])
            .arg(&input)
            .arg("-i")
            .arg(&subtitle)
            .args(["-map", "0", "-map", "1", "-c", "copy", "-c:s", "srt"])
            .arg(&muxed)
            .status()
            .unwrap();
        assert!(status.success(), "failed to mux embedded subtitle fixture");

        let extracted = extract_embedded_subtitle_for_export(
            &ffmpeg,
            &muxed,
            0,
            Duration::from_secs(30),
            &AtomicBool::new(false),
        )
        .unwrap();
        let extracted_path = extracted.path().to_path_buf();
        assert!(
            std::fs::read_to_string(&extracted_path)
                .unwrap()
                .contains("EMBEDDED")
        );
        let output = dir.path().join("embedded.mp4");
        let request = ExportRequest {
            input: muxed,
            output: output.clone(),
            start_secs: 1.5,
            end_secs: 2.5,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: Some(ExportSubtitle::external(extracted_path.clone())),
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_gray_frame(&ffmpeg, &output);
        let bright = frame.iter().filter(|&&pixel| pixel > 100).count();
        assert!(
            bright > 20,
            "expected extracted embedded cue burn-in, got {bright} bright pixels"
        );
        drop(extracted);
        assert!(!extracted_path.exists());
    }

    #[test]
    fn real_ffmpeg_nonzero_start_cut_encodes_expected_duration() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let output = dir.path().join("cut.mp4");
        let request = ExportRequest {
            input,
            output: output.clone(),
            start_secs: 1.0,
            end_secs: 2.0,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let bytes = std::fs::read(&output).unwrap();
        assert_eq!(&bytes[4..8], b"ftyp");
        let decoded = Command::new(&ffmpeg)
            .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-i"])
            .arg(&output)
            .args([
                "-map", "0:v:0", "-an", "-f", "rawvideo", "-pix_fmt", "gray", "-",
            ])
            .output()
            .unwrap();
        assert!(
            decoded.status.success(),
            "failed to decode cut: {}",
            String::from_utf8_lossy(&decoded.stderr)
        );
        let frames = decoded.stdout.len() / (320 * 180);
        assert!(
            (12..=18).contains(&frames),
            "expected about 15 frames for a 1s nonzero-start cut, got {frames}"
        );
    }

    #[test]
    fn real_ffmpeg_encode_mp4_composes_rotation_crop_and_subtitle_filters() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let subtitle = dir.path().join("composed.srt");
        std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:03,000\nOK\n").unwrap();
        let output = dir.path().join("composed.mp4");
        let request = ExportRequest {
            input,
            output: output.clone(),
            start_secs: 0.5,
            end_secs: 1.5,
            format: ExportFormat::EncodeMp4,
            burn_subtitle: Some(ExportSubtitle::external(subtitle)),
            burn_secondary_subtitle: None,
            video_crop: Some("160:120:80:30".to_string()),
            rotation: VideoRotation::Deg90,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let frame = extract_gray_frame(&ffmpeg, &output);
        assert_eq!(frame.len(), 120 * 160);
        let bright = frame.iter().filter(|&&pixel| pixel > 100).count();
        assert!(bright > 10, "expected composed subtitle burn-in");
    }

    #[test]
    fn real_ffmpeg_asymmetric_rotation_crops_in_source_coordinate_space() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("quadrants.mp4");
        generate_real_quadrant_source(&ffmpeg, &input);
        let sample = |frame: &[u8], width: u32, x: u32, y: u32| -> (u8, u8, u8) {
            let offset = ((y * width + x) * 3) as usize;
            (frame[offset], frame[offset + 1], frame[offset + 2])
        };
        let is_red = |(r, g, b): (u8, u8, u8)| r > 150 && g < 90 && b < 90;
        let is_blue = |(r, g, b): (u8, u8, u8)| b > 150 && r < 90 && g < 90;

        // Source crop x=40..160, y=60..160 covers red rows above blue rows.
        // Cropping before rotation matches the player's vf-before-video-rotate
        // order; after 90/270 rotation the red and blue bands swap sides.
        for (rotation, left_is_red) in
            [(VideoRotation::Deg90, false), (VideoRotation::Deg270, true)]
        {
            let output = dir.path().join(format!("crop-{}.mp4", rotation.degrees()));
            let request = ExportRequest {
                input: input.clone(),
                output: output.clone(),
                start_secs: 0.2,
                end_secs: 1.2,
                format: ExportFormat::EncodeMp4,
                burn_subtitle: None,
                burn_secondary_subtitle: None,
                video_crop: Some("120:100:40:60".to_string()),
                rotation,
            };
            run_ffmpeg_export(
                &ffmpeg,
                &request,
                Duration::from_secs(60),
                &AtomicBool::new(false),
            )
            .unwrap();
            let frame = extract_rgb_frame(&ffmpeg, &output);
            assert_eq!(frame.len(), 100 * 120 * 3, "rotated crop dimensions");
            let left = sample(&frame, 100, 15, 60);
            let right = sample(&frame, 100, 85, 60);
            assert!(
                left_is_red && is_red(left) && is_blue(right)
                    || !left_is_red && is_blue(left) && is_red(right),
                "unexpected crop/rotation bands for {rotation:?}: left={left:?} right={right:?}"
            );
        }
    }

    #[test]
    fn real_ffmpeg_copy_formats_ignore_reencode_filters() {
        let Some(ffmpeg) = ffmpeg_with_libx264_or_skip() else {
            return;
        };
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("source.mp4");
        generate_real_export_source(&ffmpeg, &input);
        let subtitle = dir.path().join("ignored.srt");
        std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:03,000\nIGNORED\n").unwrap();

        let video = dir.path().join("copy.mkv");
        let request = ExportRequest {
            input: input.clone(),
            output: video.clone(),
            start_secs: 0.5,
            end_secs: 1.5,
            format: ExportFormat::CopyVideo,
            burn_subtitle: Some(ExportSubtitle::external(subtitle.clone())),
            burn_secondary_subtitle: None,
            video_crop: Some("150:200:0:0".to_string()),
            rotation: VideoRotation::Deg90,
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let bytes = std::fs::read(&video).unwrap();
        assert_eq!(&bytes[..4], &[0x1A, 0x45, 0xDF, 0xA3]);
        let frame = extract_gray_frame(&ffmpeg, &video);
        assert_eq!(frame.len(), 320 * 180);
        assert!(frame.iter().all(|&pixel| pixel <= 60));

        let audio = dir.path().join("copy.mka");
        let request = ExportRequest {
            output: audio.clone(),
            format: ExportFormat::AudioOnly,
            ..request
        };
        run_ffmpeg_export(
            &ffmpeg,
            &request,
            Duration::from_secs(60),
            &AtomicBool::new(false),
        )
        .unwrap();
        let bytes = std::fs::read(&audio).unwrap();
        assert_eq!(&bytes[..4], &[0x1A, 0x45, 0xDF, 0xA3]);
        assert!(bytes.len() > 100);
    }

    #[cfg(unix)]
    #[test]
    fn in_flight_cancellation_cleans_reserved_placeholder_and_temp_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("hang.sh");
        std::fs::write(&script, "#!/bin/sh\nwhile true; do sleep 1; done\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation =
            reserve_export_file_path(dir.path(), "Clip", ExportFormat::CopyVideo, time).unwrap();
        let output = reservation.path().to_path_buf();
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: output.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let cancel_worker = cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            cancel_worker.store(true, Ordering::SeqCst);
        });
        let start = Instant::now();
        let result = run_ffmpeg_export_reserved_with_progress(
            &script,
            &request,
            reservation,
            Duration::from_secs(10),
            &cancel,
            |_| {},
        );
        canceller.join().unwrap();
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert!(start.elapsed() < Duration::from_secs(3));
        assert!(!output.exists());
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .filter(|name| name != "hang.sh")
            .collect();
        assert!(leftovers.is_empty(), "leftover files: {leftovers:?}");
    }

    #[cfg(unix)]
    #[test]
    fn raw_in_flight_cancellation_preserves_existing_target_and_cleans_temp_files() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("hang.sh");
        std::fs::write(&script, "#!/bin/sh\nwhile true; do sleep 1; done\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let existing = dir.path().join("existing.mkv");
        std::fs::write(&existing, b"original").unwrap();
        let request = ExportRequest {
            input: dir.path().join("input.mkv"),
            output: existing.clone(),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let cancel_worker = cancel.clone();
        let canceller = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            cancel_worker.store(true, Ordering::SeqCst);
        });
        let start = Instant::now();
        let result = run_ffmpeg_export(&script, &request, Duration::from_secs(10), &cancel);
        canceller.join().unwrap();
        assert!(matches!(result, Err(ExportError::Cancelled)));
        assert!(start.elapsed() < Duration::from_secs(3));
        assert_eq!(std::fs::read(&existing).unwrap(), b"original");
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        names.sort();
        assert_eq!(names, ["existing.mkv", "hang.sh"]);
    }

    #[test]
    fn reserved_contact_sheet_path_cleans_placeholder_on_error() {
        let dir = tempfile::tempdir().unwrap();
        let time = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        let reservation = reserve_contact_sheet_file_path(dir.path(), "Sheet", time).unwrap();
        let output = reservation.path().to_path_buf();
        assert!(output.exists());
        let result = run_contact_sheet_export_reserved(
            &dir.path().join("missing"),
            &dir.path().join("missing.mp4"),
            reservation,
            "Sheet",
            10.0,
            ContactSheetGrid::ThreeByThree,
            Duration::from_secs(1),
            &AtomicBool::new(false),
        );
        assert!(result.is_err());
        assert!(!output.exists());
    }

    #[cfg(unix)]
    #[test]
    fn progress_command_timeout_kills_process_group_and_reaps_child() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("hang.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\nprintf 'out_time_us=1\\n'\nsleep 10 &\nwait\n",
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let start = Instant::now();
        let result = run_command_with_progress(
            &script,
            &[],
            Duration::from_millis(100),
            None,
            1.0,
            Box::new(|_| {}),
        );
        assert!(matches!(result, Err(ExportError::Timeout(0))));
        assert!(start.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn ffmpeg_detection_prefers_configured_path() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("ffmpeg");
        std::fs::write(&fake, b"#!/bin/sh\n").unwrap();
        assert_eq!(detect_ffmpeg_binary(Some(&fake)), Some(fake));
        let missing = dir.path().join("missing-ffmpeg");
        assert_eq!(detect_ffmpeg_binary(Some(&missing)), None);
    }

    #[test]
    fn ffmpeg_detection_respects_injected_capabilities() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("ffmpeg");
        std::fs::write(&fake, b"#!/bin/sh\n").unwrap();
        assert_eq!(
            detect_ffmpeg_binary_with(Some(&fake), PlatformCapabilities::all_available()),
            Some(fake.clone())
        );
        assert_eq!(
            detect_ffmpeg_binary_with(Some(&fake), PlatformCapabilities::mobile_disabled()),
            None
        );
        assert_eq!(
            detect_ffmpeg_binary_with(None, PlatformCapabilities::mobile_disabled()),
            None
        );
    }

    #[test]
    fn ensure_ffmpeg_available_respects_capabilities() {
        assert!(matches!(
            ensure_ffmpeg_available(PlatformCapabilities::mobile_disabled()),
            Err(ExportError::FfmpegNotFound)
        ));
        assert!(ensure_ffmpeg_available(PlatformCapabilities::all_available()).is_ok());
    }

    #[test]
    fn contact_sheet_grid_and_timestamp_math() {
        for (grid, cols, count) in [
            (ContactSheetGrid::ThreeByThree, 3, 9usize),
            (ContactSheetGrid::FourByFour, 4, 16),
            (ContactSheetGrid::FiveByFive, 5, 25),
        ] {
            assert_eq!(grid.columns(), cols);
            assert_eq!(grid.rows(), cols);
            assert_eq!(grid.tile_count(), count);
            assert_eq!(grid.to_string(), grid.label());
            assert_eq!(grid.label().parse::<ContactSheetGrid>().unwrap(), grid);
            let (width, height) = contact_sheet_dimensions(grid);
            let expected_width = CONTACT_SHEET_PADDING * 2
                + cols * CONTACT_SHEET_TILE_WIDTH
                + (cols - 1) * CONTACT_SHEET_GAP;
            let expected_height = CONTACT_SHEET_PADDING * 2
                + CONTACT_SHEET_HEADER_HEIGHT
                + cols * (CONTACT_SHEET_TILE_HEIGHT + CONTACT_SHEET_LABEL_HEIGHT)
                + (cols - 1) * CONTACT_SHEET_GAP;
            assert_eq!((width, height), (expected_width, expected_height));

            let timestamps = contact_sheet_timestamps(90.0, grid);
            assert_eq!(timestamps.len(), count);
            assert!(timestamps.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(timestamps[0] > 0.0);
            assert!(*timestamps.last().unwrap() < 90.0);
            assert!(((timestamps[0] + timestamps[count - 1]) - 90.0).abs() < 1e-9);
        }
        assert!(contact_sheet_timestamps(0.0, ContactSheetGrid::ThreeByThree).is_empty());
        assert_eq!(
            "4x4".parse::<ContactSheetGrid>().unwrap(),
            ContactSheetGrid::FourByFour
        );
        assert!("7x7".parse::<ContactSheetGrid>().is_err());
    }

    #[test]
    fn contact_sheet_composition_writes_scaled_png() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("sheet.png");
        let frames: Vec<RgbaImage> = (0..9)
            .map(|index| RgbaImage::from_pixel(64, 36, Rgba([(index * 20) as u8, 80, 180, 255])))
            .collect();
        let timestamps = contact_sheet_timestamps(9.0, ContactSheetGrid::ThreeByThree);
        compose_contact_sheet_png(
            &frames,
            "Unit Test Sheet",
            &timestamps,
            ContactSheetGrid::ThreeByThree,
            &output,
        )
        .unwrap();
        let bytes = std::fs::read(&output).unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = image::open(&output).unwrap().to_rgba8();
        let (width, height) = contact_sheet_dimensions(ContactSheetGrid::ThreeByThree);
        assert_eq!(decoded.dimensions(), (width, height));
        let expected_tile0 = Rgba([0, 80, 180, 255]);
        assert_eq!(
            *decoded.get_pixel(
                CONTACT_SHEET_PADDING + CONTACT_SHEET_TILE_WIDTH / 2,
                CONTACT_SHEET_PADDING + CONTACT_SHEET_HEADER_HEIGHT + CONTACT_SHEET_TILE_HEIGHT / 2
            ),
            expected_tile0
        );
    }

    #[test]
    fn contact_sheet_composition_accepts_cjk_title() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("cjk-sheet.png");
        compose_contact_sheet_png(
            &[],
            "中文标题 测试",
            &[],
            ContactSheetGrid::ThreeByThree,
            &output,
        )
        .unwrap();
        let decoded = image::open(&output).unwrap().to_rgba8();
        let background = Rgba([12, 15, 22, 255]);
        let header_pixels = CONTACT_SHEET_PADDING..(decoded.width() - CONTACT_SHEET_PADDING);
        let header_rows =
            CONTACT_SHEET_PADDING..(CONTACT_SHEET_PADDING + CONTACT_SHEET_HEADER_HEIGHT);
        let drawn = header_rows
            .flat_map(|y| header_pixels.clone().map(move |x| (x, y)))
            .filter(|&(x, y)| *decoded.get_pixel(x, y) != background)
            .count();
        assert!(drawn > 0);
    }

    #[test]
    fn frame_extract_args_include_seek_scale_and_pipe() {
        let args = arg_strings(&build_frame_extract_args(
            Path::new("/v/a b.mp4"),
            12.3456,
            320,
            180,
        ));
        assert!(args.windows(2).any(|w| w == ["-ss", "12.346"]));
        assert!(
            args.windows(2)
                .any(|w| w == ["-protocol_whitelist", "file"])
        );
        assert!(args.windows(2).any(|w| w == ["-i", "file:/v/a b.mp4"]));
        assert!(args.windows(2).any(|w| w == ["-frames:v", "1"]));
        assert!(args.windows(2).any(|w| w[1].contains("scale=320:180")));
        assert!(args.contains(&"image2pipe".to_string()));
        assert_eq!(args.last().map(String::as_str), Some("-"));
    }

    #[test]
    fn local_paths_are_prefixed_and_protected_from_option_injection() {
        let request = ExportRequest {
            input: PathBuf::from("Episode 1: Intro.mp4"),
            output: PathBuf::from("-clip.mkv"),
            start_secs: 0.0,
            end_secs: 1.0,
            format: ExportFormat::CopyVideo,
            burn_subtitle: None,
            burn_secondary_subtitle: None,
            video_crop: None,
            rotation: VideoRotation::Deg0,
        };
        let args = arg_strings(&build_ffmpeg_args(&request).unwrap());
        assert!(
            args.windows(2)
                .any(|w| w == ["-i", "file:Episode 1: Intro.mp4"])
        );
        assert!(
            args.windows(2)
                .any(|w| w == ["-protocol_whitelist", "file"])
        );
        assert_eq!(args.last().map(String::as_str), Some("file:-clip.mkv"));
        assert!(!args.iter().any(|arg| arg == "-clip.mkv"));
    }

    #[cfg(unix)]
    #[test]
    fn local_paths_preserve_non_utf8_bytes() {
        use std::os::unix::ffi::{OsStrExt, OsStringExt};
        let raw = b"/tmp/\xffbad.mp4";
        let input = PathBuf::from(OsString::from_vec(raw.to_vec()));
        let args = build_frame_extract_args(&input, 1.0, 320, 180);
        let index = args.iter().position(|arg| arg == "-i").unwrap();
        let mut expected = b"file:".to_vec();
        expected.extend_from_slice(raw);
        assert_eq!(args[index + 1].as_bytes(), expected.as_slice());
    }

    #[test]
    fn contact_sheet_glyph_and_timestamp_rounding() {
        use crate::contact_sheet_text::glyph;
        assert_eq!(glyph(' '), [0x00; 7]);
        assert_ne!(glyph(' '), glyph('?'));
        assert_eq!(format_timestamp(59.996), "01:00.00");
        assert_eq!(format_timestamp(3599.996), "1:00:00.00");
        assert_eq!(format_timestamp(12.344), "00:12.34");
    }

    #[cfg(unix)]
    #[test]
    fn command_timeout_kills_process_group_and_returns_promptly() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("hang.sh");
        std::fs::write(&script, "#!/bin/sh\nsleep 10 &\nwait\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let start = Instant::now();
        let result =
            run_command_with_control(&script, &[], Duration::from_millis(100), None, false);
        assert!(matches!(result, Err(ExportError::Timeout(0))));
        assert!(start.elapsed() < Duration::from_secs(2));
    }
}
