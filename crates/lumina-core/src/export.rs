//! Clip / GIF / WebP export and contact-sheet generation helpers.
//!
//! All logic here is pure Rust; `ffmpeg` is invoked as an optional external
//! CLI. Command builders are deterministic and testable without spawning a
//! process.

use std::ffi::{OsStr, OsString};
use std::fmt;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::str::FromStr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime};

use image::{ImageFormat, Rgba, RgbaImage};
use serde::{Deserialize, Serialize};

use crate::config::screenshot_timestamp;
use crate::process::{
    PIPE_DRAIN_TIMEOUT, PIPE_KILLED_DRAIN_TIMEOUT, STDERR_CAPTURE_LIMIT, isolate_process_group,
    kill_process_tree, spawn_bounded_reader,
};

/// Maximum stdout bytes buffered from ffmpeg (frame extraction pipes PNG data).
const MAX_STDOUT_BYTES: usize = 32 * 1024 * 1024;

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
    /// Audio-only extraction.
    AudioOnly,
    /// Animated GIF with a split palettegen / paletteuse graph.
    Gif,
    /// Animated WebP via libwebp.
    WebP,
}

impl ExportFormat {
    pub const ALL: [Self; 4] = [Self::CopyVideo, Self::AudioOnly, Self::Gif, Self::WebP];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::CopyVideo => "copy_video",
            Self::AudioOnly => "audio_only",
            Self::Gif => "gif",
            Self::WebP => "webp",
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::CopyVideo => "mkv",
            Self::AudioOnly => "mka",
            Self::Gif => "gif",
            Self::WebP => "webp",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CopyVideo => "Video Clip (MKV)",
            Self::AudioOnly => "Audio Only (MKA)",
            Self::Gif => "Animated GIF",
            Self::WebP => "Animated WebP",
        }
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
            "copy_video" | "copy" | "video" | "mkv" | "mp4" => Ok(Self::CopyVideo),
            "audio_only" | "audio" | "mka" | "m4a" | "mp3" => Ok(Self::AudioOnly),
            "gif" => Ok(Self::Gif),
            "webp" => Ok(Self::WebP),
            other => Err(format!(
                "unknown export format '{other}' (expected copy_video, audio_only, gif or webp)"
            )),
        }
    }
}

/// A single clip export request.
#[derive(Debug, Clone, PartialEq)]
pub struct ExportRequest {
    pub input: PathBuf,
    pub output: PathBuf,
    pub start_secs: f64,
    pub end_secs: f64,
    pub format: ExportFormat,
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

/// Search for an executable in `PATH`.
fn find_in_path(name: &OsStr) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let mut exe = candidate.clone().into_os_string();
            exe.push(".exe");
            let exe = PathBuf::from(exe);
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

/// Detect an `ffmpeg` binary: prefer an explicit configured path, otherwise
/// search `PATH`. Returns `None` when ffmpeg is unavailable.
pub fn detect_ffmpeg_binary(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = configured.filter(|path| !path.as_os_str().is_empty()) {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
        if path.components().count() == 1 {
            return find_in_path(path.as_os_str());
        }
        return None;
    }
    #[cfg(windows)]
    {
        find_in_path(OsStr::new("ffmpeg")).or_else(|| find_in_path(OsStr::new("ffmpeg.exe")))
    }
    #[cfg(not(windows))]
    {
        find_in_path(OsStr::new("ffmpeg"))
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

fn unique_output_path(directory: &Path, stem: &str, extension: &str) -> PathBuf {
    let mut candidate = directory.join(format!("{stem}.{extension}"));
    let mut suffix = 1u32;
    while candidate.exists() {
        candidate = directory.join(format!("{stem}-{suffix}.{extension}"));
        suffix += 1;
    }
    candidate
}

/// Build a sanitized, collision-free clip output path.
pub fn export_file_path(
    directory: &Path,
    title: &str,
    format: ExportFormat,
    time: SystemTime,
) -> PathBuf {
    let stem = format!(
        "{}-{}",
        sanitize_export_title(title),
        screenshot_timestamp(time)
    );
    unique_output_path(directory, &stem, format.extension())
}

/// Build a sanitized, collision-free contact-sheet output path.
pub fn contact_sheet_file_path(directory: &Path, title: &str, time: SystemTime) -> PathBuf {
    let stem = format!(
        "{}-contact-{}",
        sanitize_export_title(title),
        screenshot_timestamp(time)
    );
    unique_output_path(directory, &stem, "png")
}

/// Prefix a local filesystem path with `file:` without losing non-UTF-8 bytes
/// on Unix. This prevents ffmpeg from interpreting relative paths starting
/// with `-` as options or paths containing `:` as protocol URLs.
fn local_file_arg(path: &Path) -> OsString {
    let mut arg = OsString::from("file:");
    arg.push(path.as_os_str());
    arg
}

/// Build the pure `ffmpeg` argv (excluding the binary itself) for a request.
pub fn build_ffmpeg_args(request: &ExportRequest) -> Result<Vec<OsString>, ExportError> {
    let (start, duration) = request.timing()?;
    let input = local_file_arg(&request.input);
    let output = local_file_arg(&request.output);
    let mut args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-y".into(),
        "-ss".into(),
        format!("{start:.3}").into(),
        "-protocol_whitelist".into(),
        "file".into(),
        "-i".into(),
        input,
        "-t".into(),
        format!("{duration:.3}").into(),
    ];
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
        ExportFormat::Gif => {
            let graph = "[0:v]fps=15,scale='min(480,iw)':-1:flags=lanczos,split[s0][s1];\
                         [s0]palettegen=stats_mode=diff[p];\
                         [s1][p]paletteuse=dither=bayer:bayer_scale=3";
            args.extend([
                "-filter_complex".into(),
                graph.replace('\n', "").into(),
                "-an".into(),
                "-loop".into(),
                "0".into(),
            ]);
        }
        ExportFormat::WebP => {
            args.extend([
                "-c:v".into(),
                "libwebp".into(),
                "-filter:v".into(),
                "fps=15,scale='min(640,iw)':-1:flags=lanczos".into(),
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

struct CommandOutput {
    status: ExitStatus,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
}

fn drain_pipes(
    stdout: Option<crate::process::BoundedPipe>,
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
    let mut command = Command::new(program);
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(if capture_stdout {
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

    let stdout_pipe = if capture_stdout {
        child
            .stdout
            .take()
            .map(|pipe| spawn_bounded_reader(pipe, MAX_STDOUT_BYTES, false))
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

/// Execute a clip export with a hard timeout and cooperative cancellation.
/// Partial output is removed on error, timeout or cancellation.
pub fn run_ffmpeg_export(
    ffmpeg: &Path,
    request: &ExportRequest,
    timeout: Duration,
    cancel: &AtomicBool,
) -> Result<(), ExportError> {
    request.timing()?;
    if cancel.load(Ordering::SeqCst) {
        return Err(ExportError::Cancelled);
    }
    let file = temporary_output(&request.output)?;
    let args = build_ffmpeg_args(&ExportRequest {
        output: file.path().to_owned(),
        ..request.clone()
    })?;
    let output = run_command_with_control(ffmpeg, &args, timeout, Some(cancel), false)?;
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
    publish_output(file, &request.output)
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

fn glyph(ch: char) -> [u8; 7] {
    match ch.to_ascii_uppercase() {
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
        '3' => [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '/' => [0x01, 0x01, 0x02, 0x04, 0x08, 0x10, 0x10],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '|' => [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        '[' => [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
        ']' => [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
        ' ' => [0x00; 7],
        '=' => [0x00, 0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x06, 0x04, 0x08],
        _ => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x00, 0x04],
    }
}

fn draw_text(
    image: &mut RgbaImage,
    start_x: i64,
    start_y: i64,
    text: &str,
    scale: u32,
    color: Rgba<u8>,
) {
    let mut cursor_x = start_x;
    for ch in text.chars() {
        let rows = glyph(ch);
        for (row_index, bits) in rows.iter().enumerate() {
            for col in 0..5u32 {
                if bits & (1 << (4 - col)) == 0 {
                    continue;
                }
                let px_x = cursor_x + i64::from(col * scale);
                let px_y = start_y + row_index as i64 * i64::from(scale);
                for dy in 0..i64::from(scale) {
                    for dx in 0..i64::from(scale) {
                        let x = px_x + dx;
                        let y = px_y + dy;
                        if x >= 0
                            && y >= 0
                            && (x as u32) < image.width()
                            && (y as u32) < image.height()
                        {
                            image.put_pixel(x as u32, y as u32, color);
                        }
                    }
                }
            }
        }
        cursor_x += i64::from((5 + 1) * scale);
    }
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
pub fn compose_contact_sheet_png(
    frames: &[RgbaImage],
    title: &str,
    timestamps: &[f64],
    grid: ContactSheetGrid,
    output: &Path,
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
    publish_output(file, output)
}

/// Run the complete contact-sheet workflow: sample evenly spaced frames with
/// ffmpeg, decode them and composite the PNG sheet.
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
    compose_contact_sheet_png(&frames, title, &timestamps, grid, output)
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

    #[test]
    fn export_format_round_trips_and_extensions() {
        for format in ExportFormat::ALL {
            assert_eq!(format.to_string().parse::<ExportFormat>().unwrap(), format);
            let json = serde_json::to_string(&format).unwrap();
            let back: ExportFormat = serde_json::from_str(&json).unwrap();
            assert_eq!(back, format);
        }
        assert_eq!(ExportFormat::CopyVideo.extension(), "mkv");
        assert_eq!(ExportFormat::AudioOnly.extension(), "mka");
        assert_eq!(ExportFormat::Gif.extension(), "gif");
        assert_eq!(ExportFormat::WebP.extension(), "webp");
        assert!("bogus".parse::<ExportFormat>().is_err());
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
        let first = export_file_path(dir.path(), "Movie: Title", ExportFormat::Gif, time);
        let first_name = first.file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(first_name, format!("Movie-Title-{stamp}.gif"));
        std::fs::write(&first, b"x").unwrap();
        let second = export_file_path(dir.path(), "Movie: Title", ExportFormat::Gif, time);
        assert_eq!(
            second.file_name().unwrap().to_string_lossy(),
            format!("Movie-Title-{stamp}-1.gif")
        );
        let sheet = contact_sheet_file_path(dir.path(), "Movie: Title", time);
        assert_eq!(
            sheet.file_name().unwrap().to_string_lossy(),
            format!("Movie-Title-contact-{stamp}.png")
        );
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
