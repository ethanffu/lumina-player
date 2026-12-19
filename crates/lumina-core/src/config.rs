//! TOML configuration stored at `$XDG_CONFIG_HOME/lumina-player/config.toml`.

use std::collections::BTreeMap;
use std::fs::OpenOptions;
use std::io::Write as _;
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering as AtomicOrdering};
use std::time::SystemTime;

use directories::{BaseDirs, UserDirs};
use serde::{Deserialize, Serialize};

use crate::backend::CoreError;
use crate::backend::{
    AudioChannelMix, AudioNormalization, BackendFeature, CustomEqPreset, DeinterlaceMode,
    GaplessAudioMode, HwDecCapabilities, HwDecMode, MAX_SPEED, MAX_VOLUME, MIN_SPEED, MIN_VOLUME,
    PlaybackCapabilities, ReplayGainMode, ScreenshotFormat, ToneMappingMode, clamp_crossfade_secs,
    clamp_replaygain_preamp_db, clamp_speed, clamp_volume,
};
use crate::chapters::ChapterSkipConfig;
use crate::danmaku::DanmakuConfig;
use crate::export::ContactSheetGrid;
use crate::metadata::AudioArtwork;
use crate::playlist::RepeatMode;
use crate::stream::StreamQuality;
// --- Audio Visuals, Tags & Groups ---
use crate::visualizer::VisualizerMode;
// --- Profiles & Workflow ---
use crate::profiles::PlaybackProfile;

/// Application directory name under the user's config/data directories.
pub const APP_DIR_NAME: &str = "lumina-player";
/// File name of the TOML configuration.
pub const CONFIG_FILE_NAME: &str = "config.toml";
/// File name of the bundled SQLite library database.
pub const DATABASE_FILE_NAME: &str = "library.db";

/// Normalize a profile name for case-insensitive duplicate comparison.
/// Shared by config validation and the Settings profile editor so both use the
/// same Unicode-aware lowercase mapping.
pub fn profile_name_key(name: &str) -> String {
    name.trim().to_lowercase()
}

/// True when two profile names are duplicates under [`profile_name_key`].
pub fn profile_names_equal(a: &str, b: &str) -> bool {
    profile_name_key(a) == profile_name_key(b)
}

/// Override config directory (primarily for tests and portable installs).
pub const ENV_CONFIG_DIR: &str = "LUMINA_CONFIG_DIR";
/// Override data directory (primarily for tests and portable installs).
pub const ENV_DATA_DIR: &str = "LUMINA_DATA_DIR";

/// Explicit application directories injected by a mobile host shell (FFI).
///
/// All four paths must be non-empty absolute paths. Directories are not
/// created by [`init_app_paths`]; consumers create them lazily when writing
/// config/database/cache/temp files. Injected paths take precedence over the
/// `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR` environment variables and platform
/// `directories` resolution.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    pub config_dir: PathBuf,
    pub data_dir: PathBuf,
    pub cache_dir: PathBuf,
    pub temp_dir: PathBuf,
}

impl AppPaths {
    pub fn new(
        config_dir: impl Into<PathBuf>,
        data_dir: impl Into<PathBuf>,
        cache_dir: impl Into<PathBuf>,
        temp_dir: impl Into<PathBuf>,
    ) -> Self {
        Self {
            config_dir: config_dir.into(),
            data_dir: data_dir.into(),
            cache_dir: cache_dir.into(),
            temp_dir: temp_dir.into(),
        }
    }

    /// Validate non-empty absolute directories. Does not touch the filesystem.
    pub fn validate(&self) -> Result<(), CoreError> {
        for (label, path) in [
            ("config_dir", &self.config_dir),
            ("data_dir", &self.data_dir),
            ("cache_dir", &self.cache_dir),
            ("temp_dir", &self.temp_dir),
        ] {
            if path.as_os_str().is_empty() {
                return Err(CoreError::InvalidInput(format!(
                    "app paths: {label} must not be empty"
                )));
            }
            if !path.is_absolute() {
                return Err(CoreError::InvalidInput(format!(
                    "app paths: {label} must be absolute: {}",
                    path.display()
                )));
            }
        }
        Ok(())
    }
}

static APP_PATHS: OnceLock<AppPaths> = OnceLock::new();

/// Install process-wide explicit application paths.
///
/// Thread-safe via `OnceLock`: the first successful call wins. Repeating the
/// call with identical paths is idempotent (`Ok(())`); a conflicting call
/// returns `CoreError::Config` (FFI can map this to
/// `MobileError::AlreadyInitialized`). Invalid empty/relative paths return
/// `CoreError::InvalidInput` without installing anything.
pub fn init_app_paths(paths: AppPaths) -> Result<(), CoreError> {
    paths.validate()?;
    if let Some(existing) = APP_PATHS.get() {
        return if *existing == paths {
            Ok(())
        } else {
            Err(CoreError::Config(
                "app paths are already initialized with different directories".to_string(),
            ))
        };
    }
    match APP_PATHS.set(paths) {
        Ok(()) => Ok(()),
        Err(paths) => {
            if APP_PATHS.get() == Some(&paths) {
                Ok(())
            } else {
                Err(CoreError::Config(
                    "app paths are already initialized with different directories".to_string(),
                ))
            }
        }
    }
}

/// Injected application paths, if [`init_app_paths`] succeeded in this process.
pub fn app_paths() -> Option<&'static AppPaths> {
    APP_PATHS.get()
}

fn resolve_dir(
    injected: Option<&Path>,
    env_value: Option<std::ffi::OsString>,
    platform_dir: Option<PathBuf>,
) -> Option<PathBuf> {
    if let Some(path) = injected {
        return Some(path.to_path_buf());
    }
    if let Some(dir) = env_value.filter(|value| !value.is_empty()) {
        return Some(PathBuf::from(dir));
    }
    platform_dir
}

fn missing_dir_error(kind: &str, env_name: &str) -> CoreError {
    CoreError::Config(format!(
        "failed to resolve {kind} directory: no AppPaths injected, {env_name} is unset/empty and platform base directories are unavailable"
    ))
}

/// Directory holding `config.toml`; returns an explicit error when no
/// injected path, environment override or platform base directory exists.
pub fn try_config_dir() -> Result<PathBuf, CoreError> {
    resolve_dir(
        APP_PATHS.get().map(|paths| paths.config_dir.as_path()),
        std::env::var_os(ENV_CONFIG_DIR),
        BaseDirs::new().map(|dirs| dirs.config_dir().join(APP_DIR_NAME)),
    )
    .ok_or_else(|| missing_dir_error("config", ENV_CONFIG_DIR))
}

/// Directory holding `library.db`; explicit-error variant of [`data_dir`].
pub fn try_data_dir() -> Result<PathBuf, CoreError> {
    resolve_dir(
        APP_PATHS.get().map(|paths| paths.data_dir.as_path()),
        std::env::var_os(ENV_DATA_DIR),
        BaseDirs::new().map(|dirs| dirs.data_dir().join(APP_DIR_NAME)),
    )
    .ok_or_else(|| missing_dir_error("data", ENV_DATA_DIR))
}

/// Directory holding `config.toml`.
///
/// Precedence: injected [`AppPaths`] > `LUMINA_CONFIG_DIR` > platform config
/// directory. On resolution failure logs a warning and returns an absolute
/// fallback under the OS temp directory instead of the old relative
/// `./lumina-player` path.
pub fn config_dir() -> PathBuf {
    try_config_dir().unwrap_or_else(|err| {
        tracing::warn!(%err, "falling back to absolute temporary app directory for config");
        std::env::temp_dir().join(APP_DIR_NAME)
    })
}

/// Directory holding `library.db` and non-cache application data.
pub fn data_dir() -> PathBuf {
    try_data_dir().unwrap_or_else(|err| {
        tracing::warn!(%err, "falling back to absolute temporary app directory for data");
        std::env::temp_dir().join(APP_DIR_NAME)
    })
}

/// Directory holding derived caches (artwork, thumbnails, extracted
/// subtitles, fetched lyrics).
///
/// Injected `AppPaths::cache_dir` wins (for example iOS `Library/Caches`);
/// without injection this stays [`data_dir`] so existing desktop cache
/// locations are unchanged.
pub fn cache_dir() -> PathBuf {
    match APP_PATHS.get() {
        Some(paths) => paths.cache_dir.clone(),
        None => data_dir(),
    }
}

/// Explicit-error variant of [`cache_dir`].
pub fn try_cache_dir() -> Result<PathBuf, CoreError> {
    match APP_PATHS.get() {
        Some(paths) => Ok(paths.cache_dir.clone()),
        None => try_data_dir(),
    }
}

/// Directory for temporary scratch files (injected `AppPaths::temp_dir` wins,
/// otherwise `std::env::temp_dir()` preserving desktop behavior).
pub fn temp_dir() -> PathBuf {
    APP_PATHS
        .get()
        .map(|paths| paths.temp_dir.clone())
        .unwrap_or_else(std::env::temp_dir)
}

/// Full path to the TOML configuration file.
pub fn config_file_path() -> PathBuf {
    config_dir().join(CONFIG_FILE_NAME)
}

/// Full path to the SQLite library database.
pub fn database_file_path() -> PathBuf {
    data_dir().join(DATABASE_FILE_NAME)
}

/// Directory holding cached embedded album artwork for MPRIS2.
pub fn artwork_cache_dir() -> PathBuf {
    cache_dir().join("artwork-cache")
}

// --- Library Watch, Grid, Gestures & Tray ---
/// Directory holding cached library poster / cover thumbnails.
pub fn thumb_cache_dir() -> PathBuf {
    cache_dir().join("thumb-cache")
}

/// Directory holding extracted embedded subtitle `.srt` cache files.
pub fn extracted_subtitle_cache_dir() -> PathBuf {
    cache_dir().join("subtitles").join("extracted")
}

/// Directory holding user GLSL shaders and shader hooks.
pub fn shaders_dir() -> PathBuf {
    config_dir().join("shaders")
}

/// True when the path uses a supported libmpv user shader extension
/// (`.glsl` or `.hook`, case-insensitive).
pub fn is_shader_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            let lower = ext.to_ascii_lowercase();
            lower == "glsl" || lower == "hook"
        })
}

/// Discover `.glsl` / `.hook` shader files in `dir`, sorted deterministically
/// by lowercase file name (then full path).
pub fn discover_shader_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_shader_path(path))
        .collect();
    files.sort_by(|a, b| {
        let a_name = a
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let b_name = b
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        a_name.cmp(&b_name).then_with(|| a.cmp(b))
    });
    files
}

/// Normalize a comma-separated language preference list (`alang` / `slang`):
/// trim entries, lowercase ISO codes, drop empty tokens and deduplicate.
pub fn normalize_language_codes(value: &str) -> String {
    let mut seen = std::collections::HashSet::new();
    let mut codes = Vec::new();
    for raw in value.split(',') {
        let code = raw.trim().to_lowercase();
        if !code.is_empty() && seen.insert(code.clone()) {
            codes.push(code);
        }
    }
    codes.join(",")
}

/// Maximum number of cached artwork files retained on disk.
pub const ARTWORK_CACHE_LIMIT: usize = 64;

fn artwork_extension(artwork: &AudioArtwork) -> &'static str {
    if let Some(mime) = artwork.mime.as_deref() {
        let lower = mime.trim().to_ascii_lowercase();
        if lower.starts_with("image/png") {
            return "png";
        }
        if lower.starts_with("image/jpeg") || lower.starts_with("image/jpg") {
            return "jpg";
        }
        if lower.starts_with("image/webp") {
            return "webp";
        }
        if lower.starts_with("image/gif") {
            return "gif";
        }
    }
    let data = artwork.data.as_slice();
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        "png"
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        "jpg"
    } else if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        "webp"
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        "gif"
    } else {
        "img"
    }
}

fn fnv1a64(parts: &[&[u8]]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for part in parts {
        for &byte in *part {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    hash
}

fn prune_artwork_cache(dir: &Path, keep: &Path, max_files: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            if !path.is_file() {
                return None;
            }
            let name = path.file_name().and_then(|name| name.to_str());
            if name.is_some_and(|name| name.starts_with('.') || name.ends_with(".tmp")) {
                return None;
            }
            let modified = entry
                .metadata()
                .ok()
                .and_then(|meta| meta.modified().ok())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            Some((modified, path))
        })
        .collect();
    if files.len() <= max_files {
        return;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    // Never prune the entry that was just written, even if filesystem
    // timestamps have coarse resolution.
    if let Some(index) = files.iter().position(|(_, path)| path == keep) {
        let entry = files.remove(index);
        files.push(entry);
    }
    let excess = files.len().saturating_sub(max_files);
    for (_, path) in files.into_iter().take(excess) {
        let _ = std::fs::remove_file(path);
    }
}

pub(crate) fn cache_audio_artwork_in(
    dir: &Path,
    uri: &str,
    artwork: &AudioArtwork,
) -> Result<PathBuf, CoreError> {
    std::fs::create_dir_all(dir)?;
    let extension = artwork_extension(artwork);
    let hash = fnv1a64(&[uri.as_bytes(), b"\0", artwork.data.as_slice()]);
    let file_name = format!("{hash:016x}.{extension}");
    let target = dir.join(&file_name);
    let temp = dir.join(format!(".{file_name}.{}.tmp", std::process::id()));
    std::fs::write(&temp, &artwork.data)?;
    if std::fs::rename(&temp, &target).is_err() {
        let _ = std::fs::remove_file(&temp);
        std::fs::write(&target, &artwork.data)?;
    }
    prune_artwork_cache(dir, &target, ARTWORK_CACHE_LIMIT);
    Ok(target)
}

/// Write embedded audio artwork into `$XDG_DATA_HOME/lumina-player/artwork-cache/`
/// using a content-addressed file name, pruning the cache to the 64 most recent
/// files so MPRIS `mpris:artUrl` can point at a real `file://` URL.
pub fn cache_audio_artwork(uri: &str, artwork: &AudioArtwork) -> Result<PathBuf, CoreError> {
    cache_audio_artwork_in(&artwork_cache_dir(), uri, artwork)
}

/// Validate and normalize a `#RRGGBB` or `#AARRGGBB` hex color string,
/// returning `fallback` when the input is malformed.
pub fn normalize_hex_color(value: &str, fallback: &str) -> String {
    let trimmed = value.trim();
    if let Some(hex) = trimmed.strip_prefix('#')
        && (hex.len() == 6 || hex.len() == 8)
        && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return format!("#{}", hex.to_ascii_uppercase());
    }
    fallback.to_string()
}

/// Convert a subtitle background box opacity (`0.0..=0.85`) into a libmpv
/// `#AARRGGBB` `sub-back-color` value (transparent `#00000000` when `0.0`).
pub fn bg_opacity_to_mpv_color(opacity: f32) -> String {
    if !opacity.is_finite() || opacity <= 0.0 {
        return "#00000000".to_string();
    }
    let clamped = opacity.clamp(0.0, 0.85);
    let alpha = (clamped * 255.0).round().clamp(0.0, 255.0) as u8;
    format!("#{alpha:02X}000000")
}

/// Subtitle preferences applied to the libmpv engine and the subtitle menus.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleConfig {
    /// Primary subtitle font; falls back to a detected CJK font when missing.
    pub font: String,
    /// Primary subtitle font size.
    pub font_size: f32,
    /// Secondary (bilingual) subtitle font size.
    pub secondary_font_size: f32,
    /// Codepage detection mode (`uchardet` auto-detects UTF-8/GB18030/Big5/Shift-JIS).
    pub codepage: String,
    /// Step used by the `Z` / `X` subtitle delay shortcuts, in seconds.
    pub delay_step: f64,
    /// Automatically discover sibling subtitle files.
    pub auto_load: bool,
    /// Subtitle scale multiplier (`0.5..=2.5`, default `1.0`).
    pub scale: f32,
    /// Vertical subtitle position percentage (`0..=100`, default `100`).
    pub pos: u8,
    /// Primary subtitle text color (`#RRGGBB` or `#AARRGGBB`, default `#FFFFFF`).
    pub color: String,
    /// Outline border thickness (`0.0..=6.0`, default `2.5`).
    pub border_size: f32,
    /// Outline border color (`#RRGGBB` or `#AARRGGBB`, default `#CC000000`).
    pub border_color: String,
    /// Background box opacity (`0.0..=0.85`, default `0.0`).
    pub bg_opacity: f32,
    /// Render subtitles in bold weight.
    pub bold: bool,
    /// Override embedded ASS/SSA styles with the configured styling.
    pub override_ass: bool,
    /// Preferred subtitle language list passed to libmpv `slang`
    /// (comma-separated, e.g. `zh,chs,chi,sc,en`).
    pub preferred_languages: String,
    // --- Subtitle Study Tools ---
    /// Secondary subtitle text color (`#RRGGBB` or `#AARRGGBB`).
    pub secondary_color: String,
    /// Secondary subtitle vertical position percentage (`0..=100`, default `10`).
    pub secondary_pos: u8,
    /// Secondary subtitle scale multiplier (`0.5..=2.5`, default `1.0`).
    pub secondary_scale: f32,
    /// Render secondary subtitles in bold weight.
    pub secondary_bold: bool,
    /// Optional OpenSubtitles REST API key stored under `[subtitles]`; never logged.
    pub opensubtitles_api_key: Option<String>,
}

impl Default for SubtitleConfig {
    fn default() -> Self {
        Self {
            font: "Noto Sans CJK SC".to_string(),
            font_size: 42.0,
            secondary_font_size: 32.0,
            codepage: "uchardet".to_string(),
            delay_step: 0.1,
            auto_load: true,
            scale: 1.0,
            pos: 100,
            color: "#FFFFFF".to_string(),
            border_size: 2.5,
            border_color: "#CC000000".to_string(),
            bg_opacity: 0.0,
            bold: false,
            override_ass: false,
            preferred_languages: String::new(),
            // --- Subtitle Study Tools ---
            secondary_color: "#FFFFFF".to_string(),
            secondary_pos: 10,
            secondary_scale: 1.0,
            secondary_bold: false,
            opensubtitles_api_key: None,
        }
    }
}

// --- Subtitle Study Tools ---
impl std::fmt::Debug for SubtitleConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubtitleConfig")
            .field("font", &self.font)
            .field("font_size", &self.font_size)
            .field("secondary_font_size", &self.secondary_font_size)
            .field("codepage", &self.codepage)
            .field("delay_step", &self.delay_step)
            .field("auto_load", &self.auto_load)
            .field("scale", &self.scale)
            .field("pos", &self.pos)
            .field("color", &self.color)
            .field("border_size", &self.border_size)
            .field("border_color", &self.border_color)
            .field("bg_opacity", &self.bg_opacity)
            .field("bold", &self.bold)
            .field("override_ass", &self.override_ass)
            .field("preferred_languages", &self.preferred_languages)
            .field("secondary_color", &self.secondary_color)
            .field("secondary_pos", &self.secondary_pos)
            .field("secondary_scale", &self.secondary_scale)
            .field("secondary_bold", &self.secondary_bold)
            .field(
                "opensubtitles_api_key",
                &self.opensubtitles_api_key.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

impl SubtitleConfig {
    /// Clamp numeric fields and normalize colors into supported ranges.
    pub fn validate(&mut self) {
        let defaults = Self::default();
        if !self.font_size.is_finite() {
            self.font_size = defaults.font_size;
        }
        self.font_size = self.font_size.clamp(12.0, 160.0);
        if !self.secondary_font_size.is_finite() {
            self.secondary_font_size = defaults.secondary_font_size;
        }
        self.secondary_font_size = self.secondary_font_size.clamp(10.0, 160.0);
        if !self.delay_step.is_finite() || self.delay_step <= 0.0 {
            self.delay_step = defaults.delay_step;
        }
        self.delay_step = self.delay_step.clamp(0.01, 5.0);
        if self.codepage.trim().is_empty() {
            self.codepage = defaults.codepage;
        }
        if self.font.trim().is_empty() {
            self.font = defaults.font;
        }
        if !self.scale.is_finite() {
            self.scale = defaults.scale;
        }
        self.scale = ((self.scale.clamp(0.5, 2.5)) * 100.0).round() / 100.0;
        self.pos = self.pos.min(100);
        self.color = normalize_hex_color(&self.color, &defaults.color);
        if !self.border_size.is_finite() {
            self.border_size = defaults.border_size;
        }
        self.border_size = ((self.border_size.clamp(0.0, 6.0)) * 10.0).round() / 10.0;
        self.border_color = normalize_hex_color(&self.border_color, &defaults.border_color);
        if !self.bg_opacity.is_finite() {
            self.bg_opacity = defaults.bg_opacity;
        }
        self.bg_opacity = ((self.bg_opacity.clamp(0.0, 0.85)) * 100.0).round() / 100.0;
        self.preferred_languages = normalize_language_codes(&self.preferred_languages);
        // --- Subtitle Study Tools ---
        self.secondary_color =
            normalize_hex_color(&self.secondary_color, &defaults.secondary_color);
        self.secondary_pos = self.secondary_pos.min(100);
        if !self.secondary_scale.is_finite() {
            self.secondary_scale = defaults.secondary_scale;
        }
        self.secondary_scale = ((self.secondary_scale.clamp(0.5, 2.5)) * 100.0).round() / 100.0;
        if let Some(key) = &self.opensubtitles_api_key {
            let trimmed = key.trim();
            if trimmed.is_empty() {
                self.opensubtitles_api_key = None;
            } else if trimmed.len() != key.len() {
                self.opensubtitles_api_key = Some(trimmed.to_string());
            }
        }
    }

    /// Libmpv `#AARRGGBB` `sub-back-color` derived from `bg_opacity`.
    pub fn mpv_back_color(&self) -> String {
        bg_opacity_to_mpv_color(self.bg_opacity)
    }
}

/// A named, ordered stack of GLSL shader paths.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ShaderPreset {
    pub name: String,
    pub shaders: Vec<String>,
}

/// Video processing preferences stored under `[video]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct VideoConfig {
    pub deinterlace: DeinterlaceMode,
    pub tone_mapping: ToneMappingMode,
    /// Enable libmpv's debanding filter.
    pub deband: bool,
    /// Enable motion interpolation (`video-sync=display-resample` + tscale).
    pub interpolation: bool,
    /// Ordered list of active `.glsl` / `.hook` shader paths.
    pub active_shaders: Vec<String>,
    /// Named shader stacks for quick switching in the UI.
    pub shader_presets: Vec<ShaderPreset>,
}

impl VideoConfig {
    /// Validate/deduplicate active shader paths and sanitize presets.
    pub fn validate(&mut self) {
        self.active_shaders = sanitize_shader_paths(std::mem::take(&mut self.active_shaders));
        let mut seen_names = std::collections::HashSet::new();
        let mut presets = Vec::new();
        for mut preset in std::mem::take(&mut self.shader_presets) {
            preset.name = preset.name.trim().to_string();
            preset.shaders = sanitize_shader_paths(std::mem::take(&mut preset.shaders));
            if preset.name.is_empty() || preset.shaders.is_empty() {
                continue;
            }
            if seen_names.insert(preset.name.to_lowercase()) {
                presets.push(preset);
            }
        }
        self.shader_presets = presets;
    }
}

fn sanitize_shader_paths(paths: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for raw in paths {
        let trimmed = raw.trim();
        if trimmed.is_empty() || !is_shader_path(Path::new(trimmed)) {
            continue;
        }
        let owned = trimmed.to_string();
        if seen.insert(owned.clone()) {
            out.push(owned);
        }
    }
    out
}

/// Audio output & loudness preferences stored under `[audio]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioConfig {
    /// Preferred output device identifier (e.g. `pulse/...`, `pipewire/...`);
    /// `None` uses `auto`.
    pub output_device: Option<String>,
    pub normalization: AudioNormalization,
    /// Preferred audio language list passed to libmpv `alang`
    /// (comma-separated, e.g. `ja,zh,en`).
    pub preferred_languages: String,
    // --- Audiophile Engine ---
    /// ReplayGain mode (`off`, `track`, `album`).
    pub replaygain_mode: ReplayGainMode,
    /// ReplayGain preamp in dB (`-12.0..=12.0`).
    pub replaygain_preamp_db: f32,
    /// Gapless audio handling (`off`, `weak`, `on`; default `weak`).
    pub gapless_audio_mode: GaplessAudioMode,
    /// Channel layout / night mode audio mix.
    pub channel_mix: AudioChannelMix,
    /// Equalizer crossfade duration in seconds (`0.0..=12.0`, default `0.0`).
    pub crossfade_secs: f32,
    /// Named custom ten-band equalizer presets (`[[audio.eq_presets]]`).
    pub eq_presets: Vec<CustomEqPreset>,
}

impl Default for AudioConfig {
    fn default() -> Self {
        Self {
            output_device: None,
            normalization: AudioNormalization::Off,
            preferred_languages: String::new(),
            replaygain_mode: ReplayGainMode::Off,
            replaygain_preamp_db: 0.0,
            gapless_audio_mode: GaplessAudioMode::Weak,
            channel_mix: AudioChannelMix::Auto,
            crossfade_secs: 0.0,
            eq_presets: Vec::new(),
        }
    }
}

impl AudioConfig {
    /// Normalize empty or `"auto"` device strings to `None`.
    pub fn validate(&mut self) {
        if let Some(device) = &mut self.output_device {
            let trimmed = device.trim();
            if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("auto") {
                self.output_device = None;
            } else if trimmed.len() != device.len() {
                *device = trimmed.to_string();
            }
        }
        self.preferred_languages = normalize_language_codes(&self.preferred_languages);
        // --- Audiophile Engine ---
        self.replaygain_preamp_db = clamp_replaygain_preamp_db(self.replaygain_preamp_db);
        self.crossfade_secs = clamp_crossfade_secs(self.crossfade_secs);
        let mut seen_names = std::collections::HashSet::new();
        let mut presets = Vec::new();
        for preset in std::mem::take(&mut self.eq_presets) {
            let preset = preset.clamped();
            if preset.name.is_empty() {
                continue;
            }
            if seen_names.insert(preset.name.to_lowercase()) {
                presets.push(preset);
            }
        }
        self.eq_presets = presets;
    }
}

/// User interface language.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// Follow the Windows user UI language, macOS preferred languages or
    /// desktop locale environment variables.
    #[default]
    System,
    En,
    ZhCn,
}

impl Language {
    pub const ALL: [Language; 3] = [Language::System, Language::En, Language::ZhCn];

    /// Resolve `System` from the Windows user UI language, the macOS
    /// preferred languages (`AppleLanguages`/`AppleLocale`), or the process
    /// POSIX locale environment variables on other platforms, otherwise return
    /// `self`. Non-empty POSIX locale environment variables remain an explicit
    /// override on Windows and macOS.
    pub fn resolve_locale(self) -> Language {
        match self {
            Self::System => Self::resolve_system_locale(),
            other => other,
        }
    }

    fn resolve_system_locale() -> Language {
        let lc_all = std::env::var("LC_ALL").ok();
        let lc_messages = std::env::var("LC_MESSAGES").ok();
        let lang = std::env::var("LANG").ok();

        #[cfg(target_os = "macos")]
        {
            // Keep POSIX-style env vars as an explicit override when set, and
            // otherwise resolve the ordered AppleLanguages preference list
            // with AppleLocale as the fallback.
            let preferred_languages = macos_locale::copy_preferred_languages();
            let apple_locale = macos_locale::copy_apple_locale();
            return Self::resolve_from_env_or_preferred_locales(
                lc_all.as_deref(),
                lc_messages.as_deref(),
                lang.as_deref(),
                &preferred_languages,
                apple_locale.as_deref(),
            );
        }

        #[cfg(not(target_os = "macos"))]
        {
            #[cfg(windows)]
            {
                // Keep POSIX-style env vars as an explicit override when set, and
                // otherwise ask Windows for the real user UI language.
                let env_override = [lc_all.as_deref(), lc_messages.as_deref(), lang.as_deref()]
                    .into_iter()
                    .flatten()
                    .map(str::trim)
                    .any(|value| !value.is_empty());
                if !env_override {
                    return Self::resolve_windows_ui_locale();
                }
            }
            Self::resolve_from_env(lc_all.as_deref(), lc_messages.as_deref(), lang.as_deref())
        }
    }

    /// Probe the Windows user UI language via `GetUserDefaultUILanguage`.
    /// `GetUserDefaultLocaleName` reports the regional-format locale (for
    /// example `zh-CN` on an English-UI system), so it is only a fallback when
    /// the UI language id is unavailable.
    #[cfg(windows)]
    fn resolve_windows_ui_locale() -> Language {
        use windows_sys::Win32::Globalization::{
            GetUserDefaultLocaleName, GetUserDefaultUILanguage,
        };

        // SAFETY: `GetUserDefaultUILanguage` has no preconditions.
        let lang_id = unsafe { GetUserDefaultUILanguage() };
        if lang_id != 0 {
            return Self::resolve_from_ui_language_id(lang_id);
        }

        // Fallback only: `LOCALE_NAME_MAX_LENGTH` is 85 (including NUL); a
        // slightly larger fixed buffer avoids requesting an extra windows-sys
        // feature for the constant.
        let mut buffer = [0u16; 128];
        // SAFETY: `buffer` is valid for `buffer.len()` UTF-16 code units.
        let len = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
        if len > 0 {
            let len = (len as usize).saturating_sub(1).min(buffer.len());
            let name = String::from_utf16_lossy(&buffer[..len]);
            if !name.trim().is_empty() {
                return Self::resolve_from_locale_name(Some(&name));
            }
        }
        Language::En
    }

    /// Testable POSIX-style locale resolution (`LC_ALL` > `LC_MESSAGES` > `LANG`).
    pub fn resolve_from_env(
        lc_all: Option<&str>,
        lc_messages: Option<&str>,
        lang: Option<&str>,
    ) -> Language {
        let value = [lc_all, lc_messages, lang]
            .into_iter()
            .flatten()
            .map(str::trim)
            .find(|value| !value.is_empty());
        Self::resolve_from_locale_name(value)
    }

    /// Resolve from POSIX locale environment overrides when any is non-empty,
    /// otherwise from an ordered preferred-locale list (such as macOS
    /// `AppleLanguages`) with an `AppleLocale` fallback.
    pub fn resolve_from_env_or_preferred_locales<S: AsRef<str>>(
        lc_all: Option<&str>,
        lc_messages: Option<&str>,
        lang: Option<&str>,
        preferred_locales: &[S],
        apple_locale: Option<&str>,
    ) -> Language {
        let env_override = [lc_all, lc_messages, lang]
            .into_iter()
            .flatten()
            .map(str::trim)
            .any(|value| !value.is_empty());
        if env_override {
            Self::resolve_from_env(lc_all, lc_messages, lang)
        } else {
            Self::resolve_from_preferred_locales(preferred_locales, apple_locale)
        }
    }

    /// Map an ordered preferred-locale list (such as macOS `AppleLanguages`)
    /// to a supported UI language, falling back to `apple_locale` and then
    /// [`Language::En`]. Recognized entries are considered in order so the
    /// most-preferred supported language wins; blank and unsupported entries
    /// are skipped.
    pub fn resolve_from_preferred_locales<S: AsRef<str>>(
        preferred_locales: &[S],
        apple_locale: Option<&str>,
    ) -> Language {
        preferred_locales
            .iter()
            .map(|locale| locale.as_ref().trim())
            .filter(|locale| !locale.is_empty())
            .find_map(Self::supported_locale_name)
            .or_else(|| apple_locale.and_then(Self::supported_locale_name))
            .unwrap_or(Language::En)
    }

    /// Map a BCP-47/POSIX locale name (such as `zh-CN` or `zh_CN.UTF-8`) to a
    /// supported UI language; Chinese locales map to [`Language::ZhCn`], all
    /// other or missing values map to [`Language::En`].
    pub fn resolve_from_locale_name(locale_name: Option<&str>) -> Language {
        locale_name
            .and_then(Self::supported_locale_name)
            .unwrap_or(Language::En)
    }

    /// Map a locale name that explicitly names a supported UI language
    /// (`zh*` or `en*`) to that language, returning `None` for blank or
    /// unsupported locales.
    fn supported_locale_name(locale_name: &str) -> Option<Language> {
        let value = locale_name.trim().to_ascii_lowercase();
        if value.is_empty() {
            None
        } else if value.starts_with("zh") {
            Some(Language::ZhCn)
        } else if value.starts_with("en") {
            Some(Language::En)
        } else {
            None
        }
    }

    /// Map a Windows `LANGID` (`GetUserDefaultUILanguage`) to a supported UI
    /// language. The low 10 bits hold the primary language id; `0x04` is
    /// Chinese (`LANG_CHINESE`) across all Chinese sub-languages.
    pub fn resolve_from_ui_language_id(lang_id: u16) -> Language {
        const PRIMARY_LANGUAGE_MASK: u16 = 0x03ff;
        const LANG_CHINESE: u16 = 0x04;
        if lang_id & PRIMARY_LANGUAGE_MASK == LANG_CHINESE {
            Language::ZhCn
        } else {
            Language::En
        }
    }
}

/// macOS system preferred-language probe via CoreFoundation preferences.
///
/// `lumina-core` stays dependency-free by declaring the few CoreFoundation
/// functions directly; the module is compiled and linked only on macOS.
#[cfg(target_os = "macos")]
mod macos_locale {
    use std::ffi::{CStr, CString, c_char, c_void};

    type CFStringRef = *const c_void;
    type CFArrayRef = *const c_void;
    type CFPropertyListRef = *const c_void;
    type CFTypeID = usize;
    type CFIndex = isize;
    type Boolean = u8;

    const CF_STRING_ENCODING_UTF8: u32 = 0x0800_0100;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFPreferencesCurrentApplication: CFStringRef;

        fn CFPreferencesCopyAppValue(
            key: CFStringRef,
            application_id: CFStringRef,
        ) -> CFPropertyListRef;
        fn CFStringCreateWithCString(
            alloc: *const c_void,
            c_str: *const c_char,
            encoding: u32,
        ) -> CFStringRef;
        fn CFStringGetLength(the_string: CFStringRef) -> CFIndex;
        fn CFStringGetMaximumSizeForEncoding(length: CFIndex, encoding: u32) -> CFIndex;
        fn CFStringGetCString(
            the_string: CFStringRef,
            buffer: *mut c_char,
            buffer_size: CFIndex,
            encoding: u32,
        ) -> Boolean;
        fn CFArrayGetCount(the_array: CFArrayRef) -> CFIndex;
        fn CFArrayGetValueAtIndex(the_array: CFArrayRef, idx: CFIndex) -> *const c_void;
        fn CFGetTypeID(cf: *const c_void) -> CFTypeID;
        fn CFArrayGetTypeID() -> CFTypeID;
        fn CFStringGetTypeID() -> CFTypeID;
        fn CFRelease(cf: *const c_void);
    }

    /// Copy an app/global preference value; the caller owns the returned
    /// reference and must pass it to `CFRelease`.
    fn copy_app_preference(key: &str) -> CFPropertyListRef {
        let Ok(key) = CString::new(key) else {
            return std::ptr::null();
        };
        // SAFETY: `key` is a valid NUL-terminated C string for the duration of
        // the call and a null allocator selects the default allocator.
        let cf_key = unsafe {
            CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), CF_STRING_ENCODING_UTF8)
        };
        if cf_key.is_null() {
            return std::ptr::null();
        }
        // SAFETY: `cf_key` is a valid CFStringRef and the static is a valid
        // application identifier; the returned value is independently owned.
        let value = unsafe { CFPreferencesCopyAppValue(cf_key, kCFPreferencesCurrentApplication) };
        // SAFETY: `cf_key` is an owned CFStringRef returned by Create.
        unsafe { CFRelease(cf_key) };
        value
    }

    /// Convert a CFStringRef to a Rust string.
    ///
    /// # Safety
    /// `value` must be a valid `CFStringRef`.
    unsafe fn string_from_cf_string(value: CFStringRef) -> Option<String> {
        if value.is_null() {
            return None;
        }
        // SAFETY: `value` is a valid CFStringRef.
        let length = unsafe { CFStringGetLength(value) };
        if length < 0 {
            return None;
        }
        // SAFETY: `value` is a valid CFStringRef.
        let max_len = unsafe { CFStringGetMaximumSizeForEncoding(length, CF_STRING_ENCODING_UTF8) };
        if max_len < 0 {
            return None;
        }
        let capacity = usize::try_from(max_len).ok()?.checked_add(1)?;
        let mut buffer = vec![0; capacity];
        let buffer_size = CFIndex::try_from(buffer.len()).ok()?;
        // SAFETY: `buffer` is writable for `buffer_size` bytes and `value` is
        // a valid CFStringRef.
        let ok = unsafe {
            CFStringGetCString(
                value,
                buffer.as_mut_ptr(),
                buffer_size,
                CF_STRING_ENCODING_UTF8,
            )
        };
        if ok == 0 {
            return None;
        }
        // SAFETY: `CFStringGetCString` wrote a NUL-terminated UTF-8 string.
        let text = unsafe { CStr::from_ptr(buffer.as_ptr()) };
        text.to_str().ok().map(str::to_owned)
    }

    /// Read the ordered `AppleLanguages` preference list.
    pub(super) fn copy_preferred_languages() -> Vec<String> {
        let value = copy_app_preference("AppleLanguages");
        if value.is_null() {
            return Vec::new();
        }
        // SAFETY: `value` is a non-null property list returned by CopyAppValue
        // and remains alive until released below.
        let languages = unsafe {
            if CFGetTypeID(value) != CFArrayGetTypeID() {
                Vec::new()
            } else {
                let count = CFArrayGetCount(value);
                let string_type_id = CFStringGetTypeID();
                let mut languages = Vec::new();
                for index in 0..count.max(0) {
                    let item = CFArrayGetValueAtIndex(value, index);
                    if item.is_null() || CFGetTypeID(item) != string_type_id {
                        continue;
                    }
                    if let Some(language) = string_from_cf_string(item) {
                        languages.push(language);
                    }
                }
                languages
            }
        };
        // SAFETY: `value` is an owned reference returned by CopyAppValue.
        unsafe { CFRelease(value) };
        languages
    }

    /// Read the `AppleLocale` preference string when present.
    pub(super) fn copy_apple_locale() -> Option<String> {
        let value = copy_app_preference("AppleLocale");
        if value.is_null() {
            return None;
        }
        // SAFETY: `value` is a non-null property list returned by CopyAppValue
        // and remains alive until released below.
        let locale = unsafe {
            if CFGetTypeID(value) == CFStringGetTypeID() {
                string_from_cf_string(value)
            } else {
                None
            }
        };
        // SAFETY: `value` is an owned reference returned by CopyAppValue.
        unsafe { CFRelease(value) };
        locale
    }
}

/// Application colour theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AppThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

impl AppThemeMode {
    pub const ALL: [AppThemeMode; 3] = [
        AppThemeMode::System,
        AppThemeMode::Dark,
        AppThemeMode::Light,
    ];
}

/// Accent colour used across the HUD, modals and mini player.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccentColor {
    #[default]
    Sky,
    Violet,
    Emerald,
    Amber,
    Rose,
    Coral,
}

impl AccentColor {
    pub const ALL: [AccentColor; 6] = [
        AccentColor::Sky,
        AccentColor::Violet,
        AccentColor::Emerald,
        AccentColor::Amber,
        AccentColor::Rose,
        AccentColor::Coral,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sky => "sky",
            Self::Violet => "violet",
            Self::Emerald => "emerald",
            Self::Amber => "amber",
            Self::Rose => "rose",
            Self::Coral => "coral",
        }
    }
}

/// Appearance preferences stored under `[appearance]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub language: Language,
    pub theme_mode: AppThemeMode,
    pub accent_color: AccentColor,
    /// HUD / panel opacity (clamped to `0.45..=0.98`).
    pub hud_opacity: f32,
    /// Seconds of pointer inactivity before the HUD hides (clamped `1.0..=10.0`).
    pub hud_auto_hide_secs: f32,
    /// Automatically pin the Mini Player on top when entering (supported on X11, Windows and macOS; Wayland has no client-side request).
    pub mini_player_always_on_top: bool,
    // --- Audio Visuals, Tags & Groups ---
    /// Audio-only real-time visualizer mode.
    #[serde(default)]
    pub visualizer_mode: VisualizerMode,
    /// Derive the audio-view backdrop gradient from cover artwork colors.
    #[serde(default = "default_true")]
    pub dynamic_audio_backdrop: bool,
    // --- Library Watch, Grid, Gestures & Tray ---
    /// Hide the window to the system tray instead of quitting on close.
    #[serde(default)]
    pub close_to_tray: bool,
    /// Show remaining time instead of total duration in the HUD seek bar.
    #[serde(default)]
    pub show_remaining_time: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            language: Language::System,
            theme_mode: AppThemeMode::System,
            accent_color: AccentColor::Sky,
            hud_opacity: 0.85,
            hud_auto_hide_secs: 2.5,
            mini_player_always_on_top: true,
            // --- Audio Visuals, Tags & Groups ---
            visualizer_mode: VisualizerMode::SpectrumBars,
            dynamic_audio_backdrop: true,
            // --- Library Watch, Grid, Gestures & Tray ---
            close_to_tray: false,
            show_remaining_time: false,
        }
    }
}

impl AppearanceConfig {
    /// Clamp all numeric fields into supported ranges.
    pub fn validate(&mut self) {
        if !self.hud_opacity.is_finite() {
            self.hud_opacity = AppearanceConfig::default().hud_opacity;
        }
        self.hud_opacity = self.hud_opacity.clamp(0.45, 0.98);
        if !self.hud_auto_hide_secs.is_finite() {
            self.hud_auto_hide_secs = AppearanceConfig::default().hud_auto_hide_secs;
        }
        self.hud_auto_hide_secs = self.hud_auto_hide_secs.clamp(1.0, 10.0);
    }
}

/// Network / streaming preferences stored under `[network]` in `config.toml`.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NetworkConfig {
    /// Enable yt-dlp resolution for supported streaming sites.
    pub ytdl_enabled: bool,
    /// Optional explicit path to the `yt-dlp` / `youtube-dl` binary.
    pub ytdl_path: Option<PathBuf>,
    /// Default stream quality preset.
    pub ytdl_quality: StreamQuality,
    /// HTTP(S) proxy URL.
    pub proxy: Option<String>,
    /// Custom HTTP User-Agent string.
    pub user_agent: Option<String>,
    /// Custom HTTP Referer header value.
    pub referrer: Option<String>,
    /// Additional HTTP headers.
    pub headers: BTreeMap<String, String>,
    /// Demuxer cache limit in MiB (clamped `16..=1024`).
    pub cache_max_mib: u32,
    /// Demuxer readahead in seconds (clamped `5..=600`).
    pub readahead_secs: u32,
}

fn redact_proxy_credentials(proxy: &str) -> String {
    let (prefix, rest) = match proxy.split_once("://") {
        Some((scheme, rest)) => (format!("{scheme}://"), rest),
        None => (String::new(), proxy),
    };
    let authority_end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let authority = &rest[..authority_end];
    let Some(at) = authority.rfind('@') else {
        return proxy.to_string();
    };
    format!("{prefix}[REDACTED]{}", &rest[at..])
}

impl std::fmt::Debug for NetworkConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted_headers: BTreeMap<&str, &str> = self
            .headers
            .keys()
            .map(|name| (name.as_str(), "[REDACTED]"))
            .collect();
        f.debug_struct("NetworkConfig")
            .field("ytdl_enabled", &self.ytdl_enabled)
            .field("ytdl_path", &self.ytdl_path)
            .field("ytdl_quality", &self.ytdl_quality)
            .field(
                "proxy",
                &self.proxy.as_deref().map(redact_proxy_credentials),
            )
            .field(
                "user_agent",
                &self.user_agent.as_ref().map(|_| "[REDACTED]"),
            )
            .field("referrer", &self.referrer.as_ref().map(|_| "[REDACTED]"))
            .field("headers", &redacted_headers)
            .field("cache_max_mib", &self.cache_max_mib)
            .field("readahead_secs", &self.readahead_secs)
            .finish()
    }
}

impl Default for NetworkConfig {
    fn default() -> Self {
        Self {
            ytdl_enabled: true,
            ytdl_path: None,
            ytdl_quality: StreamQuality::Best,
            proxy: None,
            user_agent: None,
            referrer: None,
            headers: BTreeMap::new(),
            cache_max_mib: 64,
            readahead_secs: 30,
        }
    }
}

impl NetworkConfig {
    /// Clamp numeric fields and normalize empty optional strings.
    pub fn validate(&mut self) {
        self.cache_max_mib = self.cache_max_mib.clamp(16, 1024);
        self.readahead_secs = self.readahead_secs.clamp(5, 600);
        let normalize = |value: &mut Option<String>| {
            if let Some(text) = value {
                let trimmed = text.trim();
                if trimmed.is_empty() {
                    *value = None;
                } else if trimmed.len() != text.len() {
                    *value = Some(trimmed.to_string());
                }
            }
        };
        normalize(&mut self.proxy);
        normalize(&mut self.user_agent);
        normalize(&mut self.referrer);
        if self
            .ytdl_path
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            self.ytdl_path = None;
        }
        self.headers = self
            .headers
            .iter()
            .filter_map(|(name, value)| {
                let name = name.trim();
                let value = value.trim();
                if name.is_empty() || value.is_empty() {
                    None
                } else {
                    Some((name.to_string(), value.to_string()))
                }
            })
            .collect();
    }
}

/// Screenshot preferences stored under `[screenshots]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScreenshotConfig {
    /// Destination directory; `None` uses the platform Pictures directory.
    pub directory: Option<PathBuf>,
    /// Image format (`png` or `jpeg`).
    pub format: ScreenshotFormat,
}

/// Default directory for screenshots: `~/Pictures/Lumina Player`, falling
/// back to `$XDG_DATA_HOME/lumina-player/screenshots`.
pub fn default_screenshot_dir() -> PathBuf {
    if let Some(paths) = app_paths() {
        return paths.data_dir.join("screenshots");
    }
    UserDirs::new()
        .and_then(|dirs| {
            dirs.picture_dir()
                .map(|pictures| pictures.join("Lumina Player"))
        })
        .unwrap_or_else(|| data_dir().join("screenshots"))
}

/// Resolve the configured screenshot directory.
pub fn screenshot_dir(config: &ScreenshotConfig) -> PathBuf {
    config
        .directory
        .as_ref()
        .filter(|path| !path.as_os_str().is_empty())
        .cloned()
        .unwrap_or_else(default_screenshot_dir)
}

/// Sanitize a media title into a safe filename component.
pub fn sanitize_screenshot_title(title: &str) -> String {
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
        } else if ch == ' ' || ch == '-' || ch == '_' || ch == '.' {
            if !last_dash && !out.is_empty() {
                out.push('-');
                last_dash = true;
                chars += 1;
            }
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
            chars += 1;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "screenshot".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Format a `SystemTime` as a filesystem-safe UTC timestamp
/// (`YYYYMMDD-HHMMSS`).
pub fn screenshot_timestamp(time: SystemTime) -> String {
    let secs = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0);
    let days = (secs / 86_400) as i64;
    let sec_of_day = secs % 86_400;
    let (year, month, day) = civil_from_days(days);
    let hour = sec_of_day / 3600;
    let minute = (sec_of_day % 3600) / 60;
    let second = sec_of_day % 60;
    format!("{year:04}{month:02}{day:02}-{hour:02}{minute:02}{second:02}")
}

fn civil_from_days(days_since_epoch: i64) -> (i64, u32, u32) {
    let z = days_since_epoch + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let year = year + i64::from(month <= 2);
    (year, month, day)
}

fn screenshot_stem(title: &str, time: SystemTime) -> String {
    format!(
        "{}-{}",
        sanitize_screenshot_title(title),
        screenshot_timestamp(time)
    )
}

fn screenshot_candidate(directory: &Path, stem: &str, suffix: u32, extension: &str) -> PathBuf {
    if suffix == 0 {
        directory.join(format!("{stem}.{extension}"))
    } else {
        directory.join(format!("{stem}-{suffix}.{extension}"))
    }
}

/// Build a sanitized, collision-free screenshot path
/// (`<title>-<timestamp>.<ext>`).
pub fn screenshot_file_path(
    directory: &Path,
    title: &str,
    format: ScreenshotFormat,
    time: SystemTime,
) -> PathBuf {
    let stem = screenshot_stem(title, time);
    let extension = format.extension();
    let mut suffix = 0u32;
    loop {
        let candidate = screenshot_candidate(directory, &stem, suffix, extension);
        if !candidate.exists() {
            return candidate;
        }
        suffix = suffix.saturating_add(1);
    }
}

/// Atomically claim a collision-free screenshot path for `title` and `time`.
///
/// The returned file is created empty with `O_CREAT | O_EXCL`, so concurrent
/// same-second requests (including from separate processes) cannot pick the
/// same path or overwrite one another. The screenshot writer replaces the
/// empty placeholder with the encoded image and removes it if capture fails.
pub fn reserve_screenshot_path(
    directory: &Path,
    title: &str,
    format: ScreenshotFormat,
    time: SystemTime,
) -> Result<PathBuf, CoreError> {
    std::fs::create_dir_all(directory)?;
    let stem = screenshot_stem(title, time);
    let extension = format.extension();
    let mut suffix = 0u32;
    loop {
        let candidate = screenshot_candidate(directory, &stem, suffix, extension);
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(_) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {
                suffix = suffix.checked_add(1).ok_or_else(|| {
                    CoreError::Config(format!(
                        "exhausted screenshot filename suffixes for {}",
                        candidate.display()
                    ))
                })?;
            }
            Err(err) => return Err(err.into()),
        }
    }
}

/// Resolve the next screenshot path using the current configuration and time.
pub fn next_screenshot_path(config: &ScreenshotConfig, title: &str) -> PathBuf {
    screenshot_file_path(
        &screenshot_dir(config),
        title,
        config.format,
        SystemTime::now(),
    )
}

/// Atomically reserve the next screenshot path using the current configuration.
pub fn reserve_next_screenshot_path(
    config: &ScreenshotConfig,
    title: &str,
) -> Result<PathBuf, CoreError> {
    reserve_screenshot_path(
        &screenshot_dir(config),
        title,
        config.format,
        SystemTime::now(),
    )
}

fn default_true() -> bool {
    true
}

// --- Video Crop, Export & Danmaku ---

/// Clip export / contact-sheet preferences stored under `[export]`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ExportConfig {
    /// Destination directory; `None` uses the platform Videos directory.
    pub directory: Option<PathBuf>,
    /// Optional explicit `ffmpeg` binary path; `None` searches `PATH`.
    pub ffmpeg_path: Option<PathBuf>,
    /// Default contact-sheet grid (`3x3`, `4x4`, `5x5`).
    pub contact_sheet_grid: ContactSheetGrid,
}

impl Default for ExportConfig {
    fn default() -> Self {
        Self {
            directory: None,
            ffmpeg_path: None,
            contact_sheet_grid: ContactSheetGrid::ThreeByThree,
        }
    }
}

impl ExportConfig {
    pub fn validate(&mut self) {
        if self
            .directory
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            self.directory = None;
        }
        if self
            .ffmpeg_path
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            self.ffmpeg_path = None;
        }
    }
}

/// Default export directory: `~/Videos/Lumina Player`, falling back to
/// `$XDG_DATA_HOME/lumina-player/exports`.
pub fn default_export_dir() -> PathBuf {
    if let Some(paths) = app_paths() {
        return paths.data_dir.join("exports");
    }
    UserDirs::new()
        .and_then(|dirs| dirs.video_dir().map(|videos| videos.join("Lumina Player")))
        .unwrap_or_else(|| data_dir().join("exports"))
}

/// Resolve the configured clip/contact-sheet output directory.
pub fn export_dir(config: &ExportConfig) -> PathBuf {
    config
        .directory
        .as_ref()
        .filter(|path| !path.as_os_str().is_empty())
        .cloned()
        .unwrap_or_else(default_export_dir)
}

// --- Profiles & Workflow ---
/// Minimum allowed temporary hold-to-fast-forward speed.
pub const MIN_HOLD_SPEED: f64 = 1.25;
/// Maximum allowed temporary hold-to-fast-forward speed.
pub const MAX_HOLD_SPEED: f64 = 4.0;
/// Default temporary hold-to-fast-forward speed.
pub const DEFAULT_HOLD_SPEED: f64 = 2.0;

fn default_hold_speed() -> f64 {
    DEFAULT_HOLD_SPEED
}

/// Clamp and sanitize the temporary hold speed into `1.25..=4.0`.
pub fn clamp_hold_speed(speed: f64) -> f64 {
    if !speed.is_finite() {
        return DEFAULT_HOLD_SPEED;
    }
    let clamped = speed.clamp(MIN_HOLD_SPEED, MAX_HOLD_SPEED);
    (clamped * 100.0).round() / 100.0
}

// --- Library Watch, Grid, Gestures & Tray ---
/// Stage gesture preference toggles stored under `[input]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct InputConfig {
    /// Horizontal scroll / two-finger swipe seeking on the stage.
    pub swipe_seek: bool,
    /// Ctrl+scroll and pinch-to-zoom video zoom.
    pub pinch_zoom: bool,
    /// Right-button drag gestures (left-half brightness, right-half volume,
    /// horizontal seek) with a drag threshold that preserves right-click.
    pub right_drag_gestures: bool,
}

impl Default for InputConfig {
    fn default() -> Self {
        Self {
            swipe_seek: true,
            pinch_zoom: true,
            right_drag_gestures: true,
        }
    }
}

/// Core libmpv options managed by Lumina Player that user `[advanced]`
/// overrides must not replace.
pub const BLOCKED_MPV_OPTIONS: [&str; 6] = [
    "vo",
    "vid",
    "idle",
    "keep-open",
    "osc",
    "input-default-bindings",
];

/// True when `name` is a managed option protected by the safety blocklist.
pub fn is_blocked_mpv_option(name: &str) -> bool {
    let normalized = name.trim().trim_start_matches("--").to_ascii_lowercase();
    BLOCKED_MPV_OPTIONS
        .iter()
        .any(|blocked| *blocked == normalized)
}

/// Split configured extra mpv options into accepted entries and warning
/// messages for blocked/empty keys. The original map is left intact so the
/// engine can emit non-fatal warnings for rejected startup options.
pub fn sanitize_extra_mpv_options(
    options: &BTreeMap<String, String>,
) -> (BTreeMap<String, String>, Vec<String>) {
    let mut accepted = BTreeMap::new();
    let mut warnings = Vec::new();
    for (raw_name, raw_value) in options {
        let name = raw_name.trim().trim_start_matches("--").trim();
        if name.is_empty() {
            warnings.push("ignoring empty extra mpv option name".to_string());
            continue;
        }
        if is_blocked_mpv_option(name) {
            warnings.push(format!("blocked managed mpv option '{name}' ignored"));
            continue;
        }
        accepted.insert(name.to_string(), raw_value.trim().to_string());
    }
    (accepted, warnings)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MpvOptionChunk {
    Entry,
    Malformed,
    Continuation,
}

fn split_mpv_option_chunks(line: &str) -> Vec<&str> {
    let mut chunks = Vec::new();
    let mut start = 0;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (index, ch) in line.char_indices() {
        if let Some(active) = quote {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == active {
                quote = None;
            }
            continue;
        }
        match ch {
            '"' | '\'' => quote = Some(ch),
            ';' => {
                chunks.push(&line[start..index]);
                start = index + ch.len_utf8();
            }
            _ => {}
        }
    }
    chunks.push(&line[start..]);
    chunks
}

fn classify_mpv_option_chunk(chunk: &str) -> MpvOptionChunk {
    let Some((raw_name, _)) = chunk.split_once('=') else {
        return MpvOptionChunk::Continuation;
    };
    let name = raw_name.trim();
    if name.is_empty() {
        return MpvOptionChunk::Malformed;
    }
    if name
        .chars()
        .all(|ch| !ch.is_whitespace() && !ch.is_control() && ch != '"' && ch != '\'')
    {
        MpvOptionChunk::Entry
    } else {
        MpvOptionChunk::Malformed
    }
}

/// Parse newline- or semicolon-separated `key = value` extra mpv options for
/// the Settings editor. Newlines are the canonical separator. A semicolon
/// outside quotes only splits when the following fragment clearly starts a new
/// `name = value` entry; quoted semicolons and unquoted values containing
/// semicolons are preserved.
pub fn parse_extra_mpv_options(raw: &str) -> BTreeMap<String, String> {
    let mut options = BTreeMap::new();
    for line in raw.lines() {
        if line.trim().is_empty() || line.trim_start().starts_with('#') {
            continue;
        }
        let mut entries: Vec<String> = Vec::new();
        let mut chunks = split_mpv_option_chunks(line).into_iter();
        let mut current = chunks.next().unwrap_or_default().to_string();
        for chunk in chunks {
            let trimmed = chunk.trim();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                continue;
            }
            match classify_mpv_option_chunk(trimmed) {
                MpvOptionChunk::Entry => {
                    entries.push(std::mem::take(&mut current));
                    current.push_str(chunk);
                }
                MpvOptionChunk::Malformed => {}
                MpvOptionChunk::Continuation => {
                    current.push(';');
                    current.push_str(chunk);
                }
            }
        }
        entries.push(current);
        for entry in entries {
            let line = entry.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            if let Some((name, value)) = line.split_once('=') {
                let name = name.trim();
                let value = value.trim();
                if !name.is_empty() {
                    options.insert(name.to_string(), value.to_string());
                }
            }
        }
    }
    options
}

/// Format extra mpv options for editing in Settings → Playback, one entry per
/// line.
pub fn format_extra_mpv_options(options: &BTreeMap<String, String>) -> String {
    options
        .iter()
        .map(|(name, value)| format!("{name} = {value}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Advanced playback overrides stored under `[advanced]` in `config.toml`.
#[derive(Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AdvancedConfig {
    /// Extra libmpv options applied at startup (blocklisted options rejected).
    pub extra_mpv_options: BTreeMap<String, String>,
}

impl std::fmt::Debug for AdvancedConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let redacted_options: BTreeMap<&str, &str> = self
            .extra_mpv_options
            .keys()
            .map(|name| (name.as_str(), "[REDACTED]"))
            .collect();
        f.debug_struct("AdvancedConfig")
            .field("extra_mpv_options", &redacted_options)
            .finish()
    }
}

impl AdvancedConfig {
    /// Trim option names/values; blocked entries are retained so startup can
    /// report a non-fatal rejection warning.
    pub fn validate(&mut self) {
        self.extra_mpv_options = self
            .extra_mpv_options
            .iter()
            .filter_map(|(name, value)| {
                let name = name.trim().trim_start_matches("--").trim();
                if name.is_empty() {
                    None
                } else {
                    Some((name.to_string(), value.trim().to_string()))
                }
            })
            .collect();
    }
}

/// User configuration loaded from `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hwdec: HwDecMode,
    /// Default volume percentage, clamped to `0..=150`.
    pub volume: f64,
    /// Default playback speed, clamped to `0.25..=4.0`.
    pub speed: f64,
    /// Persist and restore playback positions across sessions.
    pub resume_playback: bool,
    /// Decode live preview thumbnails when hovering the seek bar.
    #[serde(default = "default_true")]
    pub seek_thumbnails: bool,
    /// Repeat / shuffle mode used when the queue is initialized.
    #[serde(default)]
    pub default_repeat_mode: RepeatMode,
    /// Last non-fullscreen logical window size.
    #[serde(default)]
    pub window_width: Option<u32>,
    #[serde(default)]
    pub window_height: Option<u32>,
    pub subtitles: SubtitleConfig,
    /// Video processing defaults (deinterlace, HDR tone mapping).
    #[serde(default)]
    pub video: VideoConfig,
    /// Audio output device and loudness normalization preferences.
    #[serde(default)]
    pub audio: AudioConfig,
    /// Screenshot destination and image format.
    #[serde(default)]
    pub screenshots: ScreenshotConfig,
    /// Interface language, theme mode, accent colour and HUD behaviour.
    #[serde(default)]
    pub appearance: AppearanceConfig,
    /// Streaming, yt-dlp, proxy, headers and cache preferences.
    #[serde(default)]
    pub network: NetworkConfig,
    /// Smart intro/outro chapter skipping preferences.
    #[serde(default)]
    pub chapter_skip: ChapterSkipConfig,
    /// Logical action name -> key chord (e.g. `play_pause = "space"`).
    pub keybindings: BTreeMap<String, String>,
    // --- Video Crop, Export & Danmaku ---
    /// Clip export paths and contact-sheet defaults.
    #[serde(default)]
    pub export: ExportConfig,
    /// Local danmaku overlay preferences.
    #[serde(default)]
    pub danmaku: DanmakuConfig,
    // --- Profiles & Workflow ---
    /// Automatically match playback profiles when media loads/stats arrive.
    #[serde(default = "default_true")]
    pub auto_profiles_enabled: bool,
    /// Named playback profiles (empty by default; starter templates are opt-in).
    #[serde(default)]
    pub profiles: Vec<PlaybackProfile>,
    /// Hold Space during playback to temporarily boost speed.
    #[serde(default = "default_true")]
    pub hold_space_2x: bool,
    /// Temporary speed applied while Space is held (`1.25..=4.0`).
    #[serde(default = "default_hold_speed")]
    pub hold_speed: f64,
    // --- Library Watch, Grid, Gestures & Tray ---
    /// Automatically rescan watched library folders when media files change.
    #[serde(default = "default_true")]
    pub library_auto_watch: bool,
    /// Send a desktop notification when the track changes.
    #[serde(default)]
    pub desktop_notifications: bool,
    /// Trackpad / mouse gesture toggles.
    #[serde(default)]
    pub input: InputConfig,
    /// Advanced libmpv option overrides.
    #[serde(default)]
    pub advanced: AdvancedConfig,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            hwdec: HwDecMode::AutoSafe,
            volume: 100.0,
            speed: 1.0,
            resume_playback: true,
            seek_thumbnails: true,
            default_repeat_mode: RepeatMode::Off,
            window_width: None,
            window_height: None,
            subtitles: SubtitleConfig::default(),
            video: VideoConfig::default(),
            audio: AudioConfig::default(),
            screenshots: ScreenshotConfig::default(),
            appearance: AppearanceConfig::default(),
            network: NetworkConfig::default(),
            chapter_skip: ChapterSkipConfig::default(),
            keybindings: default_keybindings(),
            // --- Video Crop, Export & Danmaku ---
            export: ExportConfig::default(),
            danmaku: DanmakuConfig::default(),
            // --- Profiles & Workflow ---
            auto_profiles_enabled: true,
            profiles: Vec::new(),
            hold_space_2x: true,
            hold_speed: DEFAULT_HOLD_SPEED,
            // --- Library Watch, Grid, Gestures & Tray ---
            library_auto_watch: true,
            desktop_notifications: false,
            input: InputConfig::default(),
            advanced: AdvancedConfig::default(),
        }
    }
}

/// Default desktop keymap shared with the GPUI keybinding registrar.
pub fn default_keybindings() -> BTreeMap<String, String> {
    [
        ("play_pause", "space"),
        ("seek_backward", "left"),
        ("seek_forward", "right"),
        ("seek_backward_large", "shift-left"),
        ("seek_forward_large", "shift-right"),
        ("volume_up", "up"),
        ("volume_down", "down"),
        ("mute", "m"),
        ("fullscreen", "f"),
        ("exit_fullscreen", "escape"),
        ("speed_down", "["),
        ("speed_up", "]"),
        ("speed_reset", "backspace"),
        ("cycle_subtitle", "v"),
        ("cycle_secondary_subtitle", "shift-v"),
        ("cycle_audio", "a"),
        ("subtitle_delay_down", "z"),
        ("subtitle_delay_up", "x"),
        ("stats", "i"),
        ("toggle_sidebar", "l"),
        ("open_file", "ctrl-o"),
        ("next", "n"),
        ("previous", "p"),
        ("open_url", "ctrl-u"),
        ("open_settings", "ctrl-,"),
        ("quit", "ctrl-q"),
        ("chapter_prev", "pageup"),
        ("chapter_next", "pagedown"),
        ("ab_loop", "b"),
        ("ab_loop_clear", "shift-b"),
        ("screenshot", "s"),
        ("screenshot_video", "shift-s"),
        ("frame_step_forward", "."),
        ("frame_step_backward", ","),
        ("audio_delay_down", "shift-z"),
        ("audio_delay_up", "shift-x"),
        ("rotate_video", "r"),
        ("toggle_always_on_top", "t"),
        ("add_bookmark", "ctrl-d"),
        ("toggle_bookmarks", "k"),
        ("toggle_lyrics", "y"),
        ("toggle_mini_player", "ctrl-m"),
        ("global_search", "ctrl-f"),
        ("toggle_favorite", "h"),
        ("zoom_in", "ctrl-="),
        ("zoom_out", "ctrl--"),
        ("zoom_reset", "ctrl-0"),
        ("cycle_deinterlace", "d"),
        ("subtitle_scale_up", "shift-g"),
        ("subtitle_scale_down", "shift-f"),
        ("toggle_sleep_timer", "ctrl-t"),
        ("toggle_sub_visibility", "u"),
        ("sub_seek_prev", "ctrl-left"),
        ("sub_seek_next", "ctrl-right"),
        ("toggle_deband", "shift-d"),
        ("open_media_info", "ctrl-i"),
        ("skip_chapter", "g"),
        // --- Audiophile Engine ---
        ("lyrics_offset_down", "alt-["),
        ("lyrics_offset_up", "alt-]"),
        // --- Subtitle Study Tools ---
        ("toggle_sentence_repeat", "alt-r"),
        // --- Video Crop, Export & Danmaku ---
        ("cycle_video_crop", "shift-c"),
        ("toggle_danmaku", "shift-n"),
        // --- Profiles & Workflow ---
        ("cycle_profile", "ctrl-p"),
        ("open_command_palette", "ctrl-shift-p"),
    ]
    .into_iter()
    .map(|(action, chord)| (action.to_string(), chord.to_string()))
    .collect()
}

static CONFIG_TEMP_NONCE: AtomicU64 = AtomicU64::new(0);

fn resolve_config_write_target(path: &Path) -> Result<PathBuf, CoreError> {
    let mut target = path.to_path_buf();
    for _ in 0..40 {
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                let link = std::fs::read_link(&target)?;
                target = if link.is_absolute() {
                    link
                } else {
                    target
                        .parent()
                        .filter(|parent| !parent.as_os_str().is_empty())
                        .map(|parent| parent.join(&link))
                        .unwrap_or(link)
                };
            }
            Ok(_) => return Ok(target),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(target),
            Err(err) => return Err(err.into()),
        }
    }
    Err(CoreError::Config(format!(
        "refusing to save config through symlink loop at {}",
        path.display()
    )))
}

fn open_config_temp_file(candidate: &Path) -> std::io::Result<std::fs::File> {
    #[cfg(windows)]
    {
        // Create the temp file with an explicit owner-only DACL before any
        // bytes (including API keys, proxy credentials and Authorization
        // headers) are written to it. Volumes without ACL support fall back to
        // inherited permissions with a warning (see `windows_acl`).
        crate::windows_acl::create_owner_only_file(candidate)
    }
    #[cfg(not(windows))]
    {
        let mut options = OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            // Create the temp file owner-only before any bytes (including API
            // keys, proxy credentials and Authorization headers) are written
            // to it.
            options.mode(0o600);
        }
        let file = options.open(candidate)?;
        #[cfg(unix)]
        if let Err(err) = file.set_permissions(std::fs::Permissions::from_mode(0o600)) {
            drop(file);
            let _ = std::fs::remove_file(candidate);
            return Err(err);
        }
        Ok(file)
    }
}

fn write_config_atomic(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    let target = resolve_config_write_target(path)?;
    let parent = target
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    #[cfg(not(unix))]
    let existing_permissions = match std::fs::metadata(&target) {
        Ok(metadata) => Some(metadata.permissions()),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => None,
        Err(err) => return Err(err.into()),
    };
    let file_name = target
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| CONFIG_FILE_NAME.to_string());
    let (temp_path, mut file) = loop {
        let nonce = CONFIG_TEMP_NONCE.fetch_add(1, AtomicOrdering::Relaxed);
        let candidate = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), nonce));
        match open_config_temp_file(&candidate) {
            Ok(file) => break (candidate, file),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(err.into()),
        }
    };
    let write_result = (|| -> Result<(), CoreError> {
        file.write_all(bytes)?;
        #[cfg(not(unix))]
        if let Some(permissions) = existing_permissions {
            file.set_permissions(permissions)?;
        }
        file.sync_all()?;
        Ok(())
    })();
    drop(file);
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&temp_path, &target) {
        let _ = std::fs::remove_file(&temp_path);
        return Err(err.into());
    }
    if let Ok(directory) = std::fs::File::open(parent) {
        let _ = directory.sync_all();
    }
    Ok(())
}

impl Config {
    /// Load the configuration from the default location, returning defaults
    /// when the file does not exist yet.
    pub fn load() -> Result<Self, CoreError> {
        Self::load_from(config_file_path())
    }

    /// Load a configuration from an explicit path.
    pub fn load_from(path: impl AsRef<Path>) -> Result<Self, CoreError> {
        let path = path.as_ref();
        match std::fs::read_to_string(path) {
            Ok(text) => Self::from_toml_str(&text),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(Self::default()),
            Err(err) => Err(CoreError::Config(format!(
                "failed to read {}: {err}",
                path.display()
            ))),
        }
    }

    /// Parse TOML text into a validated configuration.
    pub fn from_toml_str(text: &str) -> Result<Self, CoreError> {
        let mut config: Self = toml::from_str(text)
            .map_err(|err| CoreError::Config(format!("invalid config.toml: {err}")))?;
        // A user file that omits keybindings gets the defaults rather than an empty map.
        if config.keybindings.is_empty() {
            config.keybindings = default_keybindings();
        }
        config.validate();
        config.migrate_legacy_profile_names();
        config.validate_profile_names()?;
        Ok(config)
    }

    /// Serialize the configuration as pretty TOML.
    pub fn to_toml_string(&self) -> Result<String, CoreError> {
        toml::to_string_pretty(self)
            .map_err(|err| CoreError::Config(format!("failed to serialize config: {err}")))
    }

    /// Persist to the default config path, creating parent directories.
    pub fn save(&self) -> Result<(), CoreError> {
        self.save_to(config_file_path())
    }

    /// Persist to an explicit path, creating parent directories.
    ///
    /// Writes go through a same-directory temporary file opened owner-only
    /// (`0600` on Unix) before any bytes are written, followed by an atomic
    /// rename. On Unix the saved config is always `0600` (owner read/write),
    /// including when hardening an older group/world-readable file, and a
    /// symlink at `path` stays a symlink while its target is replaced
    /// atomically.
    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), CoreError> {
        self.validate_profile_names()?;
        let text = self.to_toml_string()?;
        write_config_atomic(path.as_ref(), text.as_bytes())
    }

    /// Normalize persisted hardware-decoding choices for backend capabilities.
    ///
    /// The base `hwdec` and every profile `hwdec` override are mapped through
    /// [`HwDecCapabilities::resolve`]: unsupported modes clamp to `AutoSafe`
    /// (or the first supported mode when `AutoSafe` is unavailable). Empty
    /// capabilities are unspecified and leave the configuration unchanged, so
    /// configs remain backward compatible on backends without a capability
    /// probe.
    pub fn normalize_hwdec_for_capabilities(&mut self, capabilities: &HwDecCapabilities) {
        if capabilities.is_empty() {
            return;
        }
        self.hwdec = capabilities.resolve(self.hwdec);
        for profile in &mut self.profiles {
            if let Some(mode) = profile.overrides.hwdec {
                profile.overrides.hwdec = Some(capabilities.resolve(mode));
            }
        }
    }

    /// Normalize persisted playback choices for a backend capability set.
    ///
    /// Hardware decoding resolves through [`Self::normalize_hwdec_for_capabilities`], while
    /// the base volume/speed and per-profile speed overrides clamp into the backend's declared
    /// ranges. GPU-only settings are disabled when the capability set does not declare the
    /// matching [`BackendFeature`]: tone mapping resets to its default, deband and interpolation
    /// turn off, active GLSL shaders clear, the live visualizer switches off, and matching
    /// profile overrides are dropped. Inactive shader presets are preserved so a later GPU
    /// renderer can restore them. Desktop full capabilities leave existing values unchanged.
    pub fn normalize_for_capabilities(&mut self, capabilities: &PlaybackCapabilities) {
        self.normalize_hwdec_for_capabilities(&capabilities.hwdec);
        self.volume = capabilities.clamp_volume(self.volume);
        self.speed = capabilities.clamp_speed(self.speed);
        self.normalize_gpu_features_for_capabilities(capabilities);
        for profile in &mut self.profiles {
            if let Some(speed) = profile.overrides.speed {
                profile.overrides.speed = Some(capabilities.clamp_speed(speed));
            }
        }
    }

    fn normalize_gpu_features_for_capabilities(&mut self, capabilities: &PlaybackCapabilities) {
        let supports = |feature: BackendFeature| capabilities.supports(feature);
        if !supports(BackendFeature::ToneMapping) {
            self.video.tone_mapping = ToneMappingMode::default();
        }
        if !supports(BackendFeature::Deband) {
            self.video.deband = false;
        }
        if !supports(BackendFeature::Interpolation) {
            self.video.interpolation = false;
        }
        if !supports(BackendFeature::GlslShaders) {
            self.video.active_shaders.clear();
        }
        if !supports(BackendFeature::Visualizer) {
            self.appearance.visualizer_mode = VisualizerMode::Off;
        }
        for profile in &mut self.profiles {
            if !supports(BackendFeature::ToneMapping) {
                profile.overrides.tone_mapping = None;
            }
            if !supports(BackendFeature::Deband) {
                profile.overrides.deband = None;
            }
            if !supports(BackendFeature::Interpolation) {
                profile.overrides.interpolation = None;
            }
            if !supports(BackendFeature::GlslShaders) {
                profile.overrides.shaders = None;
            }
        }
    }

    /// Clamp all numeric fields into supported ranges.
    pub fn validate(&mut self) {
        self.volume = clamp_volume(self.volume);
        self.speed = clamp_speed(self.speed);
        self.subtitles.validate();
        self.video.validate();
        self.audio.validate();
        self.chapter_skip.validate();
        if self
            .screenshots
            .directory
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            self.screenshots.directory = None;
        }
        self.appearance.validate();
        self.network.validate();
        // --- Video Crop, Export & Danmaku ---
        self.export.validate();
        self.danmaku.validate();
        // --- Profiles & Workflow ---
        self.hold_speed = clamp_hold_speed(self.hold_speed);
        for profile in &mut self.profiles {
            profile.validate();
        }
        // --- Library Watch, Grid, Gestures & Tray ---
        self.advanced.validate();
        debug_assert!((MIN_SPEED..=MAX_SPEED).contains(&self.speed));
        debug_assert!((MIN_VOLUME..=MAX_VOLUME).contains(&self.volume));
        debug_assert!((MIN_HOLD_SPEED..=MAX_HOLD_SPEED).contains(&self.hold_speed));
    }

    /// Normalize legacy profile lists loaded from `config.toml`: blank names
    /// are dropped and duplicate names (Unicode-aware, case-insensitive) keep
    /// the first profile in config order. This preserves backward compatibility
    /// with files written before profile-name validation was added; new edits
    /// and saves are still checked by [`Self::validate_profile_names`].
    fn migrate_legacy_profile_names(&mut self) {
        let mut seen = std::collections::HashSet::new();
        let mut kept = Vec::with_capacity(self.profiles.len());
        for profile in std::mem::take(&mut self.profiles) {
            let name = profile.name.trim();
            if name.is_empty() {
                tracing::warn!("dropping playback profile with empty name from config");
                continue;
            }
            let key = profile_name_key(name);
            if !seen.insert(key) {
                tracing::warn!(
                    name,
                    "dropping duplicate playback profile from legacy config"
                );
                continue;
            }
            kept.push(profile);
        }
        self.profiles = kept;
    }

    /// Reject empty or duplicate profile names on new edits/saves. Comparison
    /// matches the Settings editor and is Unicode-aware (`to_lowercase`) after
    /// trimming surrounding whitespace.
    pub fn validate_profile_names(&self) -> Result<(), CoreError> {
        let mut seen = std::collections::HashSet::new();
        for profile in &self.profiles {
            if profile.name.trim().is_empty() {
                return Err(CoreError::Config(
                    "profile name cannot be empty".to_string(),
                ));
            }
            let key = profile_name_key(&profile.name);
            if !seen.insert(key) {
                return Err(CoreError::Config(format!(
                    "duplicate profile name: {}",
                    profile.name.trim()
                )));
            }
        }
        Ok(())
    }

    /// Look up the configured chord for a logical action.
    pub fn keybinding(&self, action: &str) -> Option<&str> {
        self.keybindings.get(action).map(String::as_str)
    }

    /// Merge built-in default keybindings with user overrides.
    pub fn resolved_keybindings(&self) -> BTreeMap<String, String> {
        let mut resolved = default_keybindings();
        for (action, chord) in &self.keybindings {
            resolved.insert(action.clone(), chord.clone());
        }
        resolved
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::{
        AudioChannelMix, AudioEqPreset, AudioEqualizer, BackendFeature, GaplessAudioMode,
        ReplayGainMode, SpeedRange, migrate_legacy_eq_bands,
    };
    use crate::chapters::SkipChapterMode;

    #[test]
    fn app_paths_validation_rejects_empty_and_relative_paths() {
        let valid = AppPaths::new("/a/config", "/a/data", "/a/cache", "/a/tmp");
        assert!(valid.validate().is_ok());

        for bad in [
            AppPaths::new("", "/a/data", "/a/cache", "/a/tmp"),
            AppPaths::new("/a/config", "data", "/a/cache", "/a/tmp"),
            AppPaths::new("/a/config", "/a/data", "", "/a/tmp"),
            AppPaths::new("/a/config", "/a/data", "/a/cache", "tmp"),
            AppPaths::new("relative/config", "/a/data", "/a/cache", "/a/tmp"),
        ] {
            assert!(matches!(bad.validate(), Err(CoreError::InvalidInput(_))));
        }
    }

    #[test]
    fn path_precedence_is_injected_then_env_then_platform() {
        use std::ffi::OsString;

        let injected = Path::new("/injected");
        let env = Some(OsString::from("/env"));
        let platform = Some(PathBuf::from("/platform"));
        assert_eq!(
            resolve_dir(Some(injected), env.clone(), platform.clone()),
            Some(PathBuf::from("/injected"))
        );
        assert_eq!(
            resolve_dir(None, env.clone(), platform.clone()),
            Some(PathBuf::from("/env"))
        );
        // Empty env override is ignored, matching existing `.filter(|v| !v.is_empty())`.
        assert_eq!(
            resolve_dir(None, Some(OsString::new()), platform.clone()),
            Some(PathBuf::from("/platform"))
        );
        assert_eq!(
            resolve_dir(None, None, platform),
            Some(PathBuf::from("/platform"))
        );
        assert_eq!(resolve_dir(None, None, None), None);
    }

    #[test]
    fn missing_platform_dirs_produce_explicit_config_error() {
        let err = missing_dir_error("config", ENV_CONFIG_DIR);
        assert!(matches!(err, CoreError::Config(_)));
        assert!(err.to_string().contains(ENV_CONFIG_DIR));
    }

    #[test]
    fn temp_dir_fallback_is_never_the_old_relative_path() {
        let dir = temp_dir();
        assert!(dir.is_absolute());
        assert_eq!(dir, std::env::temp_dir());
    }

    #[test]
    fn cache_dir_without_injection_preserves_data_dir_layout() {
        let data = data_dir();
        assert_eq!(cache_dir(), data);
        assert_eq!(artwork_cache_dir(), data.join("artwork-cache"));
        assert_eq!(thumb_cache_dir(), data.join("thumb-cache"));
        assert_eq!(
            extracted_subtitle_cache_dir(),
            data.join("subtitles").join("extracted")
        );
    }

    #[test]
    fn defaults_are_valid_and_include_keybindings() {
        let config = Config::default();
        assert_eq!(config.hwdec, HwDecMode::AutoSafe);
        assert_eq!(config.volume, 100.0);
        assert_eq!(config.speed, 1.0);
        assert!(config.resume_playback);
        assert!(config.seek_thumbnails);
        assert_eq!(config.subtitles.codepage, "uchardet");
        assert_eq!(config.subtitles.font, "Noto Sans CJK SC");
        assert_eq!(config.keybinding("play_pause"), Some("space"));
        assert_eq!(
            config.keybinding("cycle_secondary_subtitle"),
            Some("shift-v")
        );
        assert_eq!(config.keybinding("toggle_sidebar"), Some("l"));
        assert_eq!(config.keybinding("open_file"), Some("ctrl-o"));
        assert_eq!(config.keybinding("add_bookmark"), Some("ctrl-d"));
        assert_eq!(config.keybinding("toggle_bookmarks"), Some("k"));
        assert_eq!(config.keybinding("toggle_lyrics"), Some("y"));
    }

    #[test]
    fn partial_toml_uses_defaults_and_clamps_values() {
        let text = r#"
            hwdec = "nvdec"
            volume = 400.0
            speed = 12.0
            resume_playback = false

            [subtitles]
            font = "Maple Mono NF CN"
            font_size = 2.0
            codepage = ""
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert_eq!(config.hwdec, HwDecMode::NvDec);
        assert_eq!(config.volume, 150.0);
        assert_eq!(config.speed, 4.0);
        assert!(!config.resume_playback);
        assert_eq!(config.subtitles.font, "Maple Mono NF CN");
        assert_eq!(config.subtitles.font_size, 12.0);
        assert_eq!(config.subtitles.codepage, "uchardet");
        assert_eq!(config.subtitles.delay_step, 0.1);
        assert_eq!(config.keybinding("stats"), Some("i"));
    }

    #[test]
    fn toml_round_trip_and_custom_keybindings() {
        let text = r#"
            hwdec = "vaapi"
            volume = 80
            speed = 1.5

            [subtitles]
            font = "Noto Sans CJK JP"
            font_size = 36.0
            secondary_font_size = 28.0
            codepage = "utf-8"
            delay_step = 0.25
            auto_load = false

            [keybindings]
            play_pause = "k"
            stats = "f12"
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert_eq!(config.hwdec, HwDecMode::VaApi);
        assert_eq!(config.volume, 80.0);
        assert_eq!(config.speed, 1.5);
        assert_eq!(config.subtitles.font, "Noto Sans CJK JP");
        assert_eq!(config.subtitles.secondary_font_size, 28.0);
        assert_eq!(config.subtitles.codepage, "utf-8");
        assert_eq!(config.subtitles.delay_step, 0.25);
        assert!(!config.subtitles.auto_load);
        assert_eq!(config.keybinding("play_pause"), Some("k"));
        assert_eq!(config.keybinding("stats"), Some("f12"));

        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config, reparsed);
    }

    #[test]
    fn videotoolbox_hwdec_config_round_trips() {
        for raw in [
            "videotoolbox",
            "videotoolbox-copy",
            "vt",
            "vtb",
            "h264_videotoolbox",
        ] {
            let config = Config::from_toml_str(&format!("hwdec = \"{raw}\"")).unwrap();
            assert_eq!(config.hwdec, HwDecMode::VideoToolbox, "{raw}");
        }
        let config = Config {
            hwdec: HwDecMode::VideoToolbox,
            ..Config::default()
        };
        let serialized = config.to_toml_string().unwrap();
        assert!(serialized.contains("hwdec = \"videotoolbox\""));
        assert_eq!(
            Config::from_toml_str(&serialized).unwrap().hwdec,
            HwDecMode::VideoToolbox
        );
    }

    #[test]
    fn d3d11va_hwdec_config_round_trips() {
        for raw in ["d3d11va", "d3d11va-copy", "d3d11", "D3D11VA", "d3d11_va"] {
            let config = Config::from_toml_str(&format!("hwdec = \"{raw}\"")).unwrap();
            assert_eq!(config.hwdec, HwDecMode::D3d11va, "{raw}");
        }
        let config = Config {
            hwdec: HwDecMode::D3d11va,
            ..Config::default()
        };
        let serialized = config.to_toml_string().unwrap();
        assert!(serialized.contains("hwdec = \"d3d11va\""));
        assert_eq!(
            Config::from_toml_str(&serialized).unwrap().hwdec,
            HwDecMode::D3d11va
        );
        let json = serde_json::to_string(&HwDecMode::D3d11va).unwrap();
        assert_eq!(json, "\"d3d11va\"");
        assert_eq!(
            serde_json::from_str::<HwDecMode>(&json).unwrap(),
            HwDecMode::D3d11va
        );
        assert_eq!(
            HwDecMode::D3d11va.as_mpv_value(),
            "d3d11va-copy",
            "Windows D3D11VA must map to copy-back for software-renderer readback"
        );
        let windows = HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::D3d11va, HwDecMode::Off],
        };
        let mut config = Config {
            hwdec: HwDecMode::VaApi,
            ..Config::default()
        };
        config.normalize_hwdec_for_capabilities(&windows);
        assert_eq!(config.hwdec, HwDecMode::AutoSafe);
        let mut explicit = Config {
            hwdec: HwDecMode::D3d11va,
            ..Config::default()
        };
        explicit.normalize_hwdec_for_capabilities(&windows);
        assert_eq!(explicit.hwdec, HwDecMode::D3d11va);
    }

    #[test]
    fn normalize_for_capabilities_disables_gpu_only_settings_and_overrides() {
        let mut config = Config {
            video: VideoConfig {
                tone_mapping: ToneMappingMode::Spline,
                deband: true,
                interpolation: true,
                active_shaders: vec!["/tmp/a.glsl".into()],
                shader_presets: vec![ShaderPreset {
                    name: "Anime".into(),
                    shaders: vec!["/tmp/anime.glsl".into()],
                }],
                ..VideoConfig::default()
            },
            appearance: AppearanceConfig {
                visualizer_mode: VisualizerMode::Waveform,
                ..AppearanceConfig::default()
            },
            ..Config::default()
        };
        config.profiles.push(PlaybackProfile::new(
            "Gpu",
            crate::profiles::ProfileConditions::default(),
            crate::profiles::ProfileOverrides {
                tone_mapping: Some(ToneMappingMode::Bt2390),
                deband: Some(true),
                interpolation: Some(true),
                shaders: Some(vec!["/tmp/b.glsl".into()]),
                deinterlace: Some(DeinterlaceMode::Auto),
                speed: Some(1.25),
                ..crate::profiles::ProfileOverrides::default()
            },
        ));
        let software = PlaybackCapabilities::desktop_software(HwDecCapabilities::default());
        config.normalize_for_capabilities(&software);
        assert_eq!(config.video.tone_mapping, ToneMappingMode::default());
        assert!(!config.video.deband);
        assert!(!config.video.interpolation);
        assert!(config.video.active_shaders.is_empty());
        assert_eq!(
            config.video.shader_presets,
            vec![ShaderPreset {
                name: "Anime".into(),
                shaders: vec!["/tmp/anime.glsl".into()],
            }],
            "inactive presets are preserved"
        );
        assert_eq!(config.appearance.visualizer_mode, VisualizerMode::Off);
        let overrides = &config.profiles[0].overrides;
        assert_eq!(overrides.tone_mapping, None);
        assert_eq!(overrides.deband, None);
        assert_eq!(overrides.interpolation, None);
        assert_eq!(overrides.shaders, None);
        assert_eq!(overrides.deinterlace, Some(DeinterlaceMode::Auto));
        assert_eq!(overrides.speed, Some(1.25));

        // The full GPU-capable desktop baseline leaves every GPU setting intact.
        let mut desktop = Config {
            video: VideoConfig {
                tone_mapping: ToneMappingMode::Spline,
                deband: true,
                interpolation: true,
                active_shaders: vec!["/tmp/a.glsl".into()],
                ..VideoConfig::default()
            },
            appearance: AppearanceConfig {
                visualizer_mode: VisualizerMode::Waveform,
                ..AppearanceConfig::default()
            },
            ..Config::default()
        };
        desktop.profiles.push(PlaybackProfile::new(
            "Gpu",
            crate::profiles::ProfileConditions::default(),
            crate::profiles::ProfileOverrides {
                tone_mapping: Some(ToneMappingMode::Bt2390),
                deband: Some(true),
                interpolation: Some(true),
                shaders: Some(vec!["/tmp/b.glsl".into()]),
                ..crate::profiles::ProfileOverrides::default()
            },
        ));
        desktop.normalize_for_capabilities(&PlaybackCapabilities::default());
        assert_eq!(desktop.video.tone_mapping, ToneMappingMode::Spline);
        assert!(desktop.video.deband);
        assert!(desktop.video.interpolation);
        assert_eq!(desktop.video.active_shaders, vec!["/tmp/a.glsl"]);
        assert_eq!(desktop.appearance.visualizer_mode, VisualizerMode::Waveform);
        assert_eq!(
            desktop.profiles[0].overrides.tone_mapping,
            Some(ToneMappingMode::Bt2390)
        );
        assert_eq!(desktop.profiles[0].overrides.deband, Some(true));
        assert_eq!(desktop.profiles[0].overrides.interpolation, Some(true));
        assert_eq!(
            desktop.profiles[0].overrides.shaders,
            Some(vec!["/tmp/b.glsl".into()])
        );
    }

    #[test]
    fn normalize_hwdec_for_capabilities_clamps_base_and_profiles() {
        let macos = HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off],
        };
        let mut config = Config {
            hwdec: HwDecMode::VaApi,
            ..Config::default()
        };
        config.profiles.push(PlaybackProfile::new(
            "Nvidia",
            crate::profiles::ProfileConditions::default(),
            crate::profiles::ProfileOverrides {
                hwdec: Some(HwDecMode::NvDec),
                ..crate::profiles::ProfileOverrides::default()
            },
        ));
        config.profiles.push(PlaybackProfile::new(
            "Apple",
            crate::profiles::ProfileConditions::default(),
            crate::profiles::ProfileOverrides {
                hwdec: Some(HwDecMode::VideoToolbox),
                ..crate::profiles::ProfileOverrides::default()
            },
        ));

        config.normalize_hwdec_for_capabilities(&macos);
        assert_eq!(config.hwdec, HwDecMode::AutoSafe);
        assert_eq!(
            config.profiles[0].overrides.hwdec,
            Some(HwDecMode::AutoSafe)
        );
        assert_eq!(
            config.profiles[1].overrides.hwdec,
            Some(HwDecMode::VideoToolbox)
        );

        let mut unchanged = Config {
            hwdec: HwDecMode::NvDec,
            ..Config::default()
        };
        unchanged.normalize_hwdec_for_capabilities(&HwDecCapabilities::default());
        assert_eq!(unchanged.hwdec, HwDecMode::NvDec);
    }

    #[test]
    fn normalize_for_capabilities_clamps_profile_speed_and_preserves_desktop_defaults() {
        let mut config = Config {
            volume: 140.0,
            speed: 3.0,
            hwdec: HwDecMode::VaApi,
            ..Config::default()
        };
        config.profiles.push(PlaybackProfile::new(
            "Mobile",
            crate::profiles::ProfileConditions::default(),
            crate::profiles::ProfileOverrides {
                hwdec: Some(HwDecMode::NvDec),
                speed: Some(3.5),
                ..crate::profiles::ProfileOverrides::default()
            },
        ));
        let capabilities = PlaybackCapabilities {
            features: vec![BackendFeature::LocalPathSource],
            hwdec: HwDecCapabilities {
                modes: vec![HwDecMode::AutoSafe, HwDecMode::Off],
            },
            volume_min: 0.0,
            volume_max: 100.0,
            speed_range: SpeedRange { min: 0.5, max: 2.0 },
            revision: 0,
        };
        config.normalize_for_capabilities(&capabilities);
        assert_eq!(config.volume, 100.0);
        assert_eq!(config.speed, 2.0);
        assert_eq!(config.hwdec, HwDecMode::AutoSafe);
        assert_eq!(config.profiles[0].overrides.speed, Some(2.0));
        assert_eq!(
            config.profiles[0].overrides.hwdec,
            Some(HwDecMode::AutoSafe)
        );

        let mut desktop = Config {
            volume: 140.0,
            speed: 3.0,
            ..Config::default()
        };
        desktop.profiles.push(PlaybackProfile::new(
            "Fast",
            crate::profiles::ProfileConditions::default(),
            crate::profiles::ProfileOverrides {
                speed: Some(3.5),
                ..crate::profiles::ProfileOverrides::default()
            },
        ));
        desktop.normalize_for_capabilities(&PlaybackCapabilities::default());
        assert_eq!(desktop.volume, 140.0);
        assert_eq!(desktop.speed, 3.0);
        assert_eq!(desktop.profiles[0].overrides.speed, Some(3.5));
    }

    #[test]
    fn invalid_toml_is_reported() {
        let err = Config::from_toml_str("hwdec = [").unwrap_err();
        assert!(matches!(err, CoreError::Config(_)));
        let err = Config::from_toml_str("hwdec = \"quantum\"").unwrap_err();
        assert!(matches!(err, CoreError::Config(_)));
    }

    #[test]
    fn save_and_load_from_explicit_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("nested").join("config.toml");
        let config = Config {
            hwdec: HwDecMode::Vulkan,
            volume: 55.0,
            ..Config::default()
        };
        config.save_to(&path).unwrap();

        let loaded = Config::load_from(&path).unwrap();
        assert_eq!(loaded, config);

        let missing = Config::load_from(dir.path().join("missing.toml")).unwrap();
        assert_eq!(missing, Config::default());
    }

    #[test]
    fn legacy_config_defaults_new_phase_1_5_fields() {
        let legacy = r#"
            hwdec = "off"
            volume = 70.0
            speed = 1.5
            resume_playback = false

            [subtitles]
            font = "Noto Sans CJK SC"
            font_size = 40.0

            [keybindings]
            play_pause = "k"
        "#;
        let config = Config::from_toml_str(legacy).unwrap();
        assert_eq!(config.hwdec, HwDecMode::Off);
        assert_eq!(config.default_repeat_mode, RepeatMode::Off);
        assert_eq!(config.window_width, None);
        assert_eq!(config.window_height, None);
        assert!(config.seek_thumbnails);
        assert_eq!(config.keybinding("play_pause"), Some("k"));
        let resolved = config.resolved_keybindings();
        assert_eq!(
            resolved.get("add_bookmark").map(String::as_str),
            Some("ctrl-d")
        );
        assert_eq!(
            resolved.get("toggle_bookmarks").map(String::as_str),
            Some("k")
        );
        assert_eq!(resolved.get("toggle_lyrics").map(String::as_str), Some("y"));

        let modern = Config::from_toml_str(
            r#"
            default_repeat_mode = "repeat_all"
            window_width = 1600
            window_height = 900
            seek_thumbnails = false
            "#,
        )
        .unwrap();
        assert_eq!(modern.default_repeat_mode, RepeatMode::RepeatAll);
        assert_eq!(modern.window_width, Some(1600));
        assert_eq!(modern.window_height, Some(900));
        assert!(!modern.seek_thumbnails);
    }

    #[test]
    fn resolved_keybindings_merge_defaults_and_overrides() {
        let defaults = Config::default();
        assert_eq!(defaults.keybinding("open_url"), Some("ctrl-u"));
        assert_eq!(defaults.keybinding("open_settings"), Some("ctrl-,"));
        assert_eq!(defaults.keybinding("chapter_prev"), Some("pageup"));
        assert_eq!(defaults.keybinding("chapter_next"), Some("pagedown"));
        assert_eq!(defaults.keybinding("ab_loop"), Some("b"));
        assert_eq!(defaults.keybinding("ab_loop_clear"), Some("shift-b"));
        assert_eq!(defaults.keybinding("screenshot"), Some("s"));
        assert_eq!(defaults.keybinding("screenshot_video"), Some("shift-s"));
        assert_eq!(defaults.keybinding("frame_step_forward"), Some("."));
        assert_eq!(defaults.keybinding("frame_step_backward"), Some(","));
        assert_eq!(defaults.keybinding("audio_delay_down"), Some("shift-z"));
        assert_eq!(defaults.keybinding("audio_delay_up"), Some("shift-x"));
        assert_eq!(defaults.keybinding("rotate_video"), Some("r"));
        assert_eq!(defaults.keybinding("toggle_always_on_top"), Some("t"));
        assert_eq!(defaults.keybinding("add_bookmark"), Some("ctrl-d"));
        assert_eq!(defaults.keybinding("toggle_bookmarks"), Some("k"));
        assert_eq!(defaults.keybinding("toggle_lyrics"), Some("y"));
        assert_eq!(defaults.keybinding("zoom_in"), Some("ctrl-="));
        assert_eq!(defaults.keybinding("zoom_out"), Some("ctrl--"));
        assert_eq!(defaults.keybinding("zoom_reset"), Some("ctrl-0"));
        assert_eq!(defaults.keybinding("cycle_deinterlace"), Some("d"));
        assert_eq!(defaults.keybinding("subtitle_scale_up"), Some("shift-g"));
        assert_eq!(defaults.keybinding("subtitle_scale_down"), Some("shift-f"));
        assert_eq!(defaults.keybinding("toggle_sleep_timer"), Some("ctrl-t"));
        assert_eq!(defaults.resolved_keybindings().len(), 64);

        let mut config = Config::default();
        config.keybindings.clear();
        config.keybindings.insert("play_pause".into(), "k".into());
        let resolved = config.resolved_keybindings();
        assert_eq!(resolved.get("play_pause").map(String::as_str), Some("k"));
        assert_eq!(resolved.get("open_url").map(String::as_str), Some("ctrl-u"));
        assert_eq!(
            resolved.get("open_settings").map(String::as_str),
            Some("ctrl-,")
        );
        assert_eq!(resolved.get("stats").map(String::as_str), Some("i"));
        assert_eq!(
            resolved.get("add_bookmark").map(String::as_str),
            Some("ctrl-d")
        );
        assert_eq!(resolved.len(), 64);
    }

    #[test]
    fn screenshot_config_round_trips_and_legacy_defaults() {
        let legacy = Config::from_toml_str("volume = 80.0\n").unwrap();
        assert_eq!(legacy.screenshots.directory, None);
        assert_eq!(legacy.screenshots.format, ScreenshotFormat::Png);

        let text = r#"
            [screenshots]
            directory = "/tmp/lumina-shots"
            format = "jpeg"
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert_eq!(
            config.screenshots.directory,
            Some(PathBuf::from("/tmp/lumina-shots"))
        );
        assert_eq!(config.screenshots.format, ScreenshotFormat::Jpeg);
        assert_eq!(config.screenshots.format.as_str(), "jpeg");
        assert_eq!(config.screenshots.format.extension(), "jpg");

        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config.screenshots, reparsed.screenshots);
        assert_eq!(config, reparsed);

        let explicit = ScreenshotConfig {
            directory: Some(PathBuf::from("/tmp/explicit")),
            format: ScreenshotFormat::Png,
        };
        assert_eq!(screenshot_dir(&explicit), PathBuf::from("/tmp/explicit"));
        let fallback = screenshot_dir(&ScreenshotConfig::default());
        assert!(!fallback.as_os_str().is_empty());
    }

    #[test]
    fn screenshot_filenames_are_sanitized_and_collision_free() {
        assert_eq!(
            sanitize_screenshot_title("  My/Movie: Part 1?.mkv  "),
            "My-Movie-Part-1-mkv"
        );
        assert_eq!(sanitize_screenshot_title("...."), "screenshot");
        assert_eq!(sanitize_screenshot_title(""), "screenshot");
        assert!(!sanitize_screenshot_title("../../etc/passwd").contains('/'));

        let timestamp = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let stamp = screenshot_timestamp(timestamp);
        assert_eq!(stamp.len(), 15);
        assert!(stamp.contains('-'));

        let dir = tempfile::tempdir().unwrap();
        let first =
            screenshot_file_path(dir.path(), "Movie: Title", ScreenshotFormat::Png, timestamp);
        assert_eq!(
            first.file_name().unwrap().to_string_lossy(),
            format!("Movie-Title-{stamp}.png")
        );
        std::fs::write(&first, b"x").unwrap();
        let second =
            screenshot_file_path(dir.path(), "Movie: Title", ScreenshotFormat::Png, timestamp);
        assert_eq!(
            second.file_name().unwrap().to_string_lossy(),
            format!("Movie-Title-{stamp}-1.png")
        );
        std::fs::write(&second, b"x").unwrap();
        let third = screenshot_file_path(
            dir.path(),
            "Movie: Title",
            ScreenshotFormat::Jpeg,
            timestamp,
        );
        assert_eq!(
            third.file_name().unwrap().to_string_lossy(),
            format!("Movie-Title-{stamp}.jpg")
        );
    }

    #[test]
    fn artwork_cache_writes_deduplicates_and_prunes_to_64() {
        let dir = tempfile::tempdir().unwrap();
        let png = AudioArtwork {
            data: b"\x89PNG\r\n\x1a\nfake-image".to_vec(),
            mime: Some("image/png".into()),
        };
        let path = cache_audio_artwork_in(dir.path(), "/music/a.flac", &png).unwrap();
        assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("png"));
        assert_eq!(std::fs::read(&path).unwrap(), png.data);
        assert!(
            path.file_name()
                .unwrap()
                .to_string_lossy()
                .ends_with(".png")
        );

        // Same URI/content maps to the same file; magic bytes determine the
        // extension when the MIME type is missing.
        let jpeg = AudioArtwork {
            data: vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10],
            mime: None,
        };
        let jpeg_path = cache_audio_artwork_in(dir.path(), "/music/b.flac", &jpeg).unwrap();
        assert_eq!(
            jpeg_path.extension().and_then(|ext| ext.to_str()),
            Some("jpg")
        );
        let again = cache_audio_artwork_in(dir.path(), "/music/a.flac", &png).unwrap();
        assert_eq!(path, again);

        let mut paths = Vec::new();
        for index in 0..70u32 {
            std::thread::sleep(std::time::Duration::from_millis(2));
            let mut data = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
            data.extend_from_slice(format!("cover-{index}").as_bytes());
            let artwork = AudioArtwork {
                data,
                mime: Some("image/png".into()),
            };
            paths.push(
                cache_audio_artwork_in(dir.path(), &format!("/music/{index}.flac"), &artwork)
                    .unwrap(),
            );
        }
        let count = std::fs::read_dir(dir.path()).unwrap().flatten().count();
        assert_eq!(count, ARTWORK_CACHE_LIMIT);
        assert!(!paths[0].exists(), "oldest cached artwork should be pruned");
        assert!(paths.last().unwrap().exists(), "newest artwork is kept");
        assert!(cache_audio_artwork_in(dir.path(), "/music/final.flac", &png).is_ok());
        let count = std::fs::read_dir(dir.path()).unwrap().flatten().count();
        assert_eq!(count, ARTWORK_CACHE_LIMIT);
    }
    // --- Audio Visuals, Tags & Groups ---
    #[test]
    fn audio_visuals_and_dynamic_backdrop_defaults_and_legacy_load() {
        let config = Config::default();
        assert_eq!(
            config.appearance.visualizer_mode,
            VisualizerMode::SpectrumBars
        );
        assert!(config.appearance.dynamic_audio_backdrop);
        let legacy = Config::from_toml_str("[appearance]\naccent_color = \"rose\"\n").unwrap();
        assert_eq!(legacy.appearance.accent_color, AccentColor::Rose);
        assert_eq!(
            legacy.appearance.visualizer_mode,
            VisualizerMode::SpectrumBars
        );
        assert!(legacy.appearance.dynamic_audio_backdrop);
        let custom = Config::from_toml_str(
            "[appearance]\nvisualizer_mode = \"waveform\"\ndynamic_audio_backdrop = false\n",
        )
        .unwrap();
        assert_eq!(custom.appearance.visualizer_mode, VisualizerMode::Waveform);
        assert!(!custom.appearance.dynamic_audio_backdrop);
        let serialized = custom.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(reparsed, custom);
    }

    #[test]
    fn phase_4_defaults_and_keybindings() {
        let config = Config::default();
        assert_eq!(config.appearance.language, Language::System);
        assert_eq!(config.appearance.theme_mode, AppThemeMode::System);
        assert_eq!(config.appearance.accent_color, AccentColor::Sky);
        assert_eq!(config.appearance.hud_opacity, 0.85);
        assert_eq!(config.appearance.hud_auto_hide_secs, 2.5);
        assert!(config.appearance.mini_player_always_on_top);

        assert!(config.network.ytdl_enabled);
        assert_eq!(config.network.ytdl_path, None);
        assert_eq!(config.network.ytdl_quality, StreamQuality::Best);
        assert_eq!(config.network.proxy, None);
        assert_eq!(config.network.user_agent, None);
        assert_eq!(config.network.referrer, None);
        assert!(config.network.headers.is_empty());
        assert_eq!(config.network.cache_max_mib, 64);
        assert_eq!(config.network.readahead_secs, 30);

        assert_eq!(config.keybinding("toggle_mini_player"), Some("ctrl-m"));
        assert_eq!(config.keybinding("global_search"), Some("ctrl-f"));
        assert_eq!(config.keybinding("toggle_favorite"), Some("h"));
        assert_eq!(config.resolved_keybindings().len(), 64);
    }

    #[test]
    fn phase_4_legacy_configs_default_and_clamp_new_sections() {
        let legacy = Config::from_toml_str("volume = 70.0\n").unwrap();
        assert_eq!(legacy.appearance, AppearanceConfig::default());
        assert_eq!(legacy.network, NetworkConfig::default());

        let text = r#"
            [appearance]
            language = "zh_cn"
            theme_mode = "dark"
            accent_color = "emerald"
            hud_opacity = 9.0
            hud_auto_hide_secs = 0.1
            mini_player_always_on_top = false

            [network]
            ytdl_enabled = false
            ytdl_path = "/opt/yt-dlp"
            ytdl_quality = "max720p"
            proxy = "http://127.0.0.1:8080"
            user_agent = "Lumina"
            referrer = "https://example.com"
            cache_max_mib = 1
            readahead_secs = 9999

            [network.headers]
            Authorization = "Bearer token"
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert_eq!(config.appearance.language, Language::ZhCn);
        assert_eq!(config.appearance.theme_mode, AppThemeMode::Dark);
        assert_eq!(config.appearance.accent_color, AccentColor::Emerald);
        assert_eq!(config.appearance.hud_opacity, 0.98);
        assert_eq!(config.appearance.hud_auto_hide_secs, 1.0);
        assert!(!config.appearance.mini_player_always_on_top);
        assert!(!config.network.ytdl_enabled);
        assert_eq!(config.network.ytdl_path, Some(PathBuf::from("/opt/yt-dlp")));
        assert_eq!(config.network.ytdl_quality, StreamQuality::Max720p);
        assert_eq!(
            config.network.proxy.as_deref(),
            Some("http://127.0.0.1:8080")
        );
        assert_eq!(config.network.user_agent.as_deref(), Some("Lumina"));
        assert_eq!(
            config.network.referrer.as_deref(),
            Some("https://example.com")
        );
        assert_eq!(config.network.cache_max_mib, 16);
        assert_eq!(config.network.readahead_secs, 600);
        assert_eq!(
            config
                .network
                .headers
                .get("Authorization")
                .map(String::as_str),
            Some("Bearer token")
        );

        let mut low = Config::default();
        low.appearance.hud_opacity = -1.0;
        low.appearance.hud_auto_hide_secs = 99.0;
        low.network.cache_max_mib = 99999;
        low.network.readahead_secs = 1;
        low.validate();
        assert_eq!(low.appearance.hud_opacity, 0.45);
        assert_eq!(low.appearance.hud_auto_hide_secs, 10.0);
        assert_eq!(low.network.cache_max_mib, 1024);
        assert_eq!(low.network.readahead_secs, 5);

        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config, reparsed);
    }

    #[test]
    fn language_resolution_checks_environment_precedence() {
        assert_eq!(
            Language::resolve_from_env(Some("zh_CN.UTF-8"), None, Some("en_US.UTF-8")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_env(Some(""), Some("zh_TW.UTF-8"), Some("en_US")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_env(None, None, Some("zh-Hans")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_env(None, None, Some("en_US.UTF-8")),
            Language::En
        );
        assert_eq!(
            Language::resolve_from_env(Some("C"), Some("POSIX"), None),
            Language::En
        );
        assert_eq!(Language::resolve_from_env(None, None, None), Language::En);
        assert_eq!(Language::En.resolve_locale(), Language::En);
        assert_eq!(Language::ZhCn.resolve_locale(), Language::ZhCn);
    }

    #[test]
    fn macos_preferred_locale_resolution_checks_ordering_and_fallback() {
        let no_preferred: [&str; 0] = [];
        assert_eq!(
            Language::resolve_from_preferred_locales(&["zh-Hans-CN", "en-US"], None),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_preferred_locales(&["en-US", "zh-Hans-CN"], None),
            Language::En
        );
        assert_eq!(
            Language::resolve_from_preferred_locales(&["fr-FR", "zh-Hans-CN"], Some("fr_FR")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_preferred_locales(&no_preferred, Some("zh_CN")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_preferred_locales(&["fr-FR"], Some("zh_CN")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_preferred_locales(&["zh_CN"], Some("en_US")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_preferred_locales(&["ja-JP"], Some("ja_JP")),
            Language::En
        );
        assert_eq!(
            Language::resolve_from_preferred_locales(&no_preferred, None),
            Language::En
        );
        assert_eq!(
            Language::resolve_from_preferred_locales(&["  ", " zh_TW "], None),
            Language::ZhCn
        );

        // Non-empty POSIX env vars override AppleLanguages/AppleLocale.
        assert_eq!(
            Language::resolve_from_env_or_preferred_locales(
                None,
                Some("en_US.UTF-8"),
                Some("zh_CN.UTF-8"),
                &["zh-Hans-CN"],
                Some("zh_CN"),
            ),
            Language::En
        );
        assert_eq!(
            Language::resolve_from_env_or_preferred_locales(
                Some("zh_CN.UTF-8"),
                Some("en_US.UTF-8"),
                None,
                &["en-US"],
                Some("en_US"),
            ),
            Language::ZhCn
        );
        // Blank env overrides fall through to the macOS preferred locales.
        assert_eq!(
            Language::resolve_from_env_or_preferred_locales(
                Some("  "),
                Some(""),
                None,
                &["zh-Hans-CN"],
                Some("en_US"),
            ),
            Language::ZhCn
        );
    }

    #[test]
    fn windows_locale_probe_helpers_map_locale_names_and_langids() {
        assert_eq!(
            Language::resolve_from_locale_name(Some("zh-CN")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_locale_name(Some("zh-Hans-CN")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_locale_name(Some("ZH_TW")),
            Language::ZhCn
        );
        assert_eq!(
            Language::resolve_from_locale_name(Some("en-US")),
            Language::En
        );
        assert_eq!(
            Language::resolve_from_locale_name(Some("ja-JP")),
            Language::En
        );
        assert_eq!(Language::resolve_from_locale_name(Some("  ")), Language::En);
        assert_eq!(Language::resolve_from_locale_name(None), Language::En);

        // zh-CN, zh-TW, zh-HK and zh-SG all share primary language id 0x04.
        for lang_id in [0x0804, 0x0404, 0x0c04, 0x1004] {
            assert_eq!(
                Language::resolve_from_ui_language_id(lang_id),
                Language::ZhCn,
                "LANGID 0x{lang_id:04x}"
            );
        }
        for lang_id in [0x0409, 0x0411, 0x0407, 0x0000] {
            assert_eq!(
                Language::resolve_from_ui_language_id(lang_id),
                Language::En,
                "LANGID 0x{lang_id:04x}"
            );
        }
    }

    #[test]
    fn phase_5_legacy_defaults_validation_and_color_helpers() {
        let legacy = Config::from_toml_str(
            r#"
            volume = 85.0

            [subtitles]
            font = "Noto Sans CJK SC"
            font_size = 42.0
            "#,
        )
        .unwrap();
        assert_eq!(legacy.video, VideoConfig::default());
        assert_eq!(legacy.audio, AudioConfig::default());
        assert_eq!(legacy.subtitles.scale, 1.0);
        assert_eq!(legacy.subtitles.pos, 100);
        assert_eq!(legacy.subtitles.color, "#FFFFFF");
        assert_eq!(legacy.subtitles.border_size, 2.5);
        assert_eq!(legacy.subtitles.border_color, "#CC000000");
        assert_eq!(legacy.subtitles.bg_opacity, 0.0);
        assert!(!legacy.subtitles.bold);
        assert!(!legacy.subtitles.override_ass);
        assert_eq!(legacy.subtitles.mpv_back_color(), "#00000000");

        let parsed = Config::from_toml_str(
            r##"
            [video]
            deinterlace = "auto"
            tone_mapping = "bt2390"

            [audio]
            output_device = "  pipewire/alsa_output  "
            normalization = "ebu_r128"

            [subtitles]
            scale = 9.0
            pos = 250
            color = "  #ffe066 "
            border_size = 99.0
            border_color = "not-a-hex"
            bg_opacity = 0.99
            bold = true
            override_ass = true
            "##,
        )
        .unwrap();
        assert_eq!(parsed.video.deinterlace, DeinterlaceMode::Auto);
        assert_eq!(parsed.video.tone_mapping, ToneMappingMode::Bt2390);
        assert_eq!(
            parsed.audio.output_device.as_deref(),
            Some("pipewire/alsa_output")
        );
        assert_eq!(parsed.audio.normalization, AudioNormalization::EbuR128);
        assert_eq!(parsed.subtitles.scale, 2.5);
        assert_eq!(parsed.subtitles.pos, 100);
        assert_eq!(parsed.subtitles.color, "#FFE066");
        assert_eq!(parsed.subtitles.border_size, 6.0);
        assert_eq!(parsed.subtitles.border_color, "#CC000000");
        assert_eq!(parsed.subtitles.bg_opacity, 0.85);
        assert!(parsed.subtitles.bold);
        assert!(parsed.subtitles.override_ass);
        assert_eq!(parsed.subtitles.mpv_back_color(), "#D9000000");

        assert_eq!(bg_opacity_to_mpv_color(0.0), "#00000000");
        assert_eq!(bg_opacity_to_mpv_color(-1.0), "#00000000");
        assert_eq!(bg_opacity_to_mpv_color(f32::NAN), "#00000000");
        assert_eq!(bg_opacity_to_mpv_color(0.5), "#80000000");
        assert_eq!(normalize_hex_color(" #abc123 ", "#FFFFFF"), "#ABC123");
        assert_eq!(normalize_hex_color("xyz", "#FFFFFF"), "#FFFFFF");

        let mut auto_dev = Config::default();
        auto_dev.audio.output_device = Some("  auto ".into());
        auto_dev.validate();
        assert_eq!(auto_dev.audio.output_device, None);

        let serialized = parsed.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(parsed, reparsed);
    }
    #[test]
    fn phase_6_legacy_defaults_and_keybindings() {
        let legacy = Config::from_toml_str("volume = 75.0\n").unwrap();
        assert!(!legacy.video.deband);
        assert!(!legacy.video.interpolation);
        assert!(legacy.video.active_shaders.is_empty());
        assert!(legacy.video.shader_presets.is_empty());
        assert_eq!(legacy.audio.preferred_languages, "");
        assert_eq!(legacy.subtitles.preferred_languages, "");
        assert_eq!(legacy.chapter_skip, ChapterSkipConfig::default());
        assert_eq!(legacy.chapter_skip.mode, SkipChapterMode::Prompt);
        let resolved = legacy.resolved_keybindings();
        assert_eq!(resolved.len(), 64);
        assert_eq!(
            resolved.get("toggle_sub_visibility").map(String::as_str),
            Some("u")
        );
        assert_eq!(
            resolved.get("sub_seek_prev").map(String::as_str),
            Some("ctrl-left")
        );
        assert_eq!(
            resolved.get("sub_seek_next").map(String::as_str),
            Some("ctrl-right")
        );
        assert_eq!(
            resolved.get("toggle_deband").map(String::as_str),
            Some("shift-d")
        );
        assert_eq!(
            resolved.get("open_media_info").map(String::as_str),
            Some("ctrl-i")
        );
        assert_eq!(resolved.get("skip_chapter").map(String::as_str), Some("g"));
    }

    #[test]
    fn phase_6_video_shader_chapter_and_language_config_round_trip() {
        let text = r#"
            [video]
            deband = true
            interpolation = true
            active_shaders = [" /a.glsl ", "/a.glsl", "/b.hook", "ignored.txt"]

            [[video.shader_presets]]
            name = "  Anime  "
            shaders = ["/a.glsl", "/a.glsl", "/b.hook", "/bad.txt"]

            [[video.shader_presets]]
            name = "anime"
            shaders = ["/other.glsl"]

            [[video.shader_presets]]
            name = "broken"
            shaders = []

            [audio]
            preferred_languages = " JA, zh, ja , en "

            [subtitles]
            preferred_languages = "zh, CHS, zh, sc,en"

            [chapter_skip]
            mode = "auto_skip"
            intro_patterns = [" op ", "op", "", "Opening"]
            outro_patterns = ["ED", "ed", "Ending"]
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert!(config.video.deband);
        assert!(config.video.interpolation);
        assert_eq!(config.video.active_shaders, vec!["/a.glsl", "/b.hook"]);
        assert_eq!(config.video.shader_presets.len(), 1);
        assert_eq!(config.video.shader_presets[0].name, "Anime");
        assert_eq!(
            config.video.shader_presets[0].shaders,
            vec!["/a.glsl", "/b.hook"]
        );
        assert_eq!(config.audio.preferred_languages, "ja,zh,en");
        assert_eq!(config.subtitles.preferred_languages, "zh,chs,sc,en");
        assert_eq!(config.chapter_skip.mode, SkipChapterMode::AutoSkip);
        assert_eq!(config.chapter_skip.intro_patterns, vec!["op", "Opening"]);
        assert_eq!(config.chapter_skip.outro_patterns, vec!["ED", "Ending"]);

        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config, reparsed);
    }

    #[test]
    fn shader_path_helpers_and_discovery_are_deterministic() {
        assert!(is_shader_path(Path::new("/x/a.glsl")));
        assert!(is_shader_path(Path::new("b.HOOK")));
        assert!(!is_shader_path(Path::new("c.txt")));
        assert!(!is_shader_path(Path::new("noext")));
        assert!(shaders_dir().ends_with("shaders"));

        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("b.glsl"), b"x").unwrap();
        std::fs::write(dir.path().join("A.hook"), b"x").unwrap();
        std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();
        std::fs::create_dir(dir.path().join("nested.glsl")).unwrap();
        let discovered = discover_shader_files(dir.path());
        let names: Vec<String> = discovered
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["A.hook", "b.glsl"]);
        assert!(discover_shader_files(&dir.path().join("missing")).is_empty());
    }

    #[test]
    fn audiophile_audio_defaults_validation_and_custom_eq_presets() {
        let defaults = AudioConfig::default();
        assert_eq!(defaults.replaygain_mode, ReplayGainMode::Off);
        assert_eq!(defaults.replaygain_preamp_db, 0.0);
        assert_eq!(defaults.gapless_audio_mode, GaplessAudioMode::Weak);
        assert_eq!(defaults.channel_mix, AudioChannelMix::Auto);
        assert_eq!(defaults.crossfade_secs, 0.0);
        assert!(defaults.eq_presets.is_empty());

        let legacy = Config::from_toml_str("volume = 75.0\n").unwrap();
        assert_eq!(legacy.audio.replaygain_mode, ReplayGainMode::Off);
        assert_eq!(legacy.audio.gapless_audio_mode, GaplessAudioMode::Weak);
        assert_eq!(legacy.audio.channel_mix, AudioChannelMix::Auto);
        assert_eq!(legacy.audio.crossfade_secs, 0.0);

        let text = r#"
            [audio]
            replaygain_mode = "album"
            replaygain_preamp_db = 99.0
            gapless_audio_mode = "on"
            channel_mix = "night_mode"
            crossfade_secs = 99.0

            [[audio.eq_presets]]
            name = "  Warm  "
            bands = [-99.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 99.0]

            [[audio.eq_presets]]
            name = "warm"
            bands = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]

            [[audio.eq_presets]]
            name = "Legacy 5 Band"
            bands = [6.0, 4.0, 0.0, -1.0, -2.0]

            [[audio.eq_presets]]
            name = "   "
            bands = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert_eq!(config.audio.replaygain_mode, ReplayGainMode::Album);
        assert_eq!(config.audio.replaygain_preamp_db, 12.0);
        assert_eq!(config.audio.gapless_audio_mode, GaplessAudioMode::On);
        assert_eq!(config.audio.channel_mix, AudioChannelMix::NightMode);
        assert_eq!(config.audio.crossfade_secs, 12.0);
        assert_eq!(config.audio.eq_presets.len(), 2);
        assert_eq!(config.audio.eq_presets[0].name, "Warm");
        assert_eq!(config.audio.eq_presets[0].bands[0], -12.0);
        assert_eq!(config.audio.eq_presets[0].bands[9], 12.0);
        assert_eq!(
            config.audio.eq_presets[1].bands,
            migrate_legacy_eq_bands(&[6.0, 4.0, 0.0, -1.0, -2.0])
        );

        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config, reparsed);

        // Legacy five-element equalizer arrays deserialize cleanly.
        let legacy_eq: AudioEqualizer = serde_json::from_str(
            r#"{"enabled":true,"preset":"bass_boost","bands":[6.0,4.0,0.0,-1.0,-2.0]}"#,
        )
        .unwrap();
        assert!(legacy_eq.enabled);
        assert_eq!(legacy_eq.preset, AudioEqPreset::BassBoost);
        assert_eq!(
            legacy_eq.bands,
            migrate_legacy_eq_bands(&[6.0, 4.0, 0.0, -1.0, -2.0])
        );
        let round_trip: AudioEqualizer =
            serde_json::from_str(&serde_json::to_string(&legacy_eq).unwrap()).unwrap();
        assert_eq!(round_trip, legacy_eq);

        let mut bad = config.clone();
        bad.audio.replaygain_preamp_db = f32::NAN;
        bad.audio.crossfade_secs = f32::INFINITY;
        bad.validate();
        assert_eq!(bad.audio.replaygain_preamp_db, 0.0);
        assert_eq!(bad.audio.crossfade_secs, 0.0);
    }

    #[test]
    fn subtitle_study_config_validates_secondary_fields_and_redacts_api_key() {
        let parsed = Config::from_toml_str(
            r#"
            [subtitles]
            secondary_color = "not-a-color"
            secondary_pos = 255
            secondary_scale = 99.0
            secondary_bold = true
            opensubtitles_api_key = "  secret-key-value  "
            "#,
        )
        .unwrap();
        let defaults = SubtitleConfig::default();
        assert_eq!(defaults.secondary_color, "#FFFFFF");
        assert_eq!(defaults.secondary_pos, 10);
        assert_eq!(defaults.secondary_scale, 1.0);
        assert!(!defaults.secondary_bold);
        assert_eq!(defaults.opensubtitles_api_key, None);
        assert_eq!(parsed.subtitles.secondary_color, "#FFFFFF");
        assert_eq!(parsed.subtitles.secondary_pos, 100);
        assert_eq!(parsed.subtitles.secondary_scale, 2.5);
        assert!(parsed.subtitles.secondary_bold);
        assert_eq!(
            parsed.subtitles.opensubtitles_api_key.as_deref(),
            Some("secret-key-value")
        );
        let debug = format!("{parsed:?}");
        assert!(!debug.contains("secret-key-value"));
        assert!(debug.contains("redacted"));
        assert_eq!(
            Config::default().keybinding("toggle_sentence_repeat"),
            Some("alt-r")
        );

        let mut clamped = Config::default();
        clamped.subtitles.secondary_color = "#7dd3fc".into();
        clamped.subtitles.secondary_pos = 5;
        clamped.subtitles.secondary_scale = 0.1;
        clamped.validate();
        assert_eq!(clamped.subtitles.secondary_color, "#7DD3FC");
        assert_eq!(clamped.subtitles.secondary_pos, 5);
        assert_eq!(clamped.subtitles.secondary_scale, 0.5);
        let serialized = clamped.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(clamped, reparsed);

        let empty_key =
            Config::from_toml_str("[subtitles]\nopensubtitles_api_key = \"   \"\n").unwrap();
        assert_eq!(empty_key.subtitles.opensubtitles_api_key, None);
    }

    #[test]
    fn network_config_debug_redacts_proxy_credentials_and_header_values() {
        let mut headers = BTreeMap::new();
        headers.insert("Authorization".to_string(), "Bearer top-secret".to_string());
        headers.insert("X-Api-Key".to_string(), "another-secret".to_string());
        let network = NetworkConfig {
            proxy: Some("http://alice:hunter2@proxy.example:8080".to_string()),
            user_agent: Some("SecretAgent/1.0 token=ua-token".to_string()),
            referrer: Some("https://referrer.example/watch?key=ref-secret".to_string()),
            headers,
            ..NetworkConfig::default()
        };
        let debug = format!("{network:?}");
        assert!(!debug.contains("alice"));
        assert!(!debug.contains("hunter2"));
        assert!(!debug.contains("Bearer top-secret"));
        assert!(!debug.contains("another-secret"));
        assert!(!debug.contains("SecretAgent/1.0"));
        assert!(!debug.contains("ua-token"));
        assert!(!debug.contains("referrer.example"));
        assert!(!debug.contains("ref-secret"));
        assert!(debug.contains("http://[REDACTED]@proxy.example:8080"));
        assert!(debug.contains("Authorization"));
        assert!(debug.contains("X-Api-Key"));
        assert!(debug.contains("[REDACTED]"));

        let no_userinfo = NetworkConfig {
            proxy: Some("socks5://proxy.example:1080".to_string()),
            ..NetworkConfig::default()
        };
        assert!(format!("{no_userinfo:?}").contains("socks5://proxy.example:1080"));

        let schemeless = NetworkConfig {
            proxy: Some("alice:hunter2@proxy.example:8080".to_string()),
            ..NetworkConfig::default()
        };
        let debug = format!("{schemeless:?}");
        assert!(!debug.contains("hunter2"));
        assert!(debug.contains("[REDACTED]@proxy.example:8080"));

        let serialized = Config {
            network: network.clone(),
            ..Config::default()
        }
        .to_toml_string()
        .unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(reparsed.network, network);
    }

    #[test]
    fn advanced_config_and_composed_config_debug_redact_secret_values() {
        let mut extra_mpv_options = BTreeMap::new();
        extra_mpv_options.insert(
            "http-header-fields".to_string(),
            "Authorization: Bearer mpv-secret-header".to_string(),
        );
        extra_mpv_options.insert(
            "stream-lavf-o".to_string(),
            "api_key=mpv-secret-option".to_string(),
        );
        let advanced = AdvancedConfig {
            extra_mpv_options: extra_mpv_options.clone(),
        };
        let debug = format!("{advanced:?}");
        assert!(!debug.contains("mpv-secret-header"));
        assert!(!debug.contains("mpv-secret-option"));
        assert!(debug.contains("http-header-fields"));
        assert!(debug.contains("stream-lavf-o"));
        assert!(debug.contains("[REDACTED]"));
        assert_eq!(advanced, AdvancedConfig { extra_mpv_options });

        let config = Config {
            subtitles: SubtitleConfig {
                opensubtitles_api_key: Some("config-secret-api-key".to_string()),
                ..SubtitleConfig::default()
            },
            network: NetworkConfig {
                proxy: Some("http://user:proxy-secret@proxy.example:8080".to_string()),
                user_agent: Some("Config-secret-agent".to_string()),
                referrer: Some("https://secret-referrer.example/path".to_string()),
                headers: BTreeMap::from([(
                    "Authorization".to_string(),
                    "Bearer config-secret-header".to_string(),
                )]),
                ..NetworkConfig::default()
            },
            advanced,
            ..Config::default()
        };
        let debug = format!("{config:?}");
        for secret in [
            "config-secret-api-key",
            "proxy-secret",
            "Config-secret-agent",
            "secret-referrer.example",
            "config-secret-header",
            "mpv-secret-header",
            "mpv-secret-option",
        ] {
            assert!(
                !debug.contains(secret),
                "Config Debug leaked {secret}: {debug}"
            );
        }
        assert!(debug.contains("[REDACTED]"));
        assert!(debug.contains("extra_mpv_options"));
    }

    // --- Video Crop, Export & Danmaku ---
    #[test]
    fn phase_7_export_and_danmaku_config_defaults_and_round_trip() {
        let legacy = Config::from_toml_str("volume = 80.0\n").unwrap();
        assert_eq!(legacy.export, ExportConfig::default());
        assert_eq!(legacy.danmaku, DanmakuConfig::default());
        assert_eq!(
            legacy
                .resolved_keybindings()
                .get("cycle_video_crop")
                .map(String::as_str),
            Some("shift-c")
        );
        assert_eq!(
            legacy
                .resolved_keybindings()
                .get("toggle_danmaku")
                .map(String::as_str),
            Some("shift-n")
        );

        let text = r#"
            [export]
            directory = "/tmp/lumina-exports"
            ffmpeg_path = "/opt/ffmpeg"
            contact_sheet_grid = "4x4"

            [danmaku]
            enabled = true
            auto_discover = false
            opacity = 5.0
            font_scale = 0.1
            region = "top_third"
            scroll_duration_secs = 100.0
            blocked_keywords = [" spoiler ", "spoiler", "", "剧透"]
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert_eq!(
            config.export.directory,
            Some(PathBuf::from("/tmp/lumina-exports"))
        );
        assert_eq!(
            config.export.ffmpeg_path,
            Some(PathBuf::from("/opt/ffmpeg"))
        );
        assert_eq!(
            config.export.contact_sheet_grid,
            ContactSheetGrid::FourByFour
        );
        assert!(config.danmaku.enabled);
        assert!(!config.danmaku.auto_discover);
        assert_eq!(config.danmaku.opacity, 1.0);
        assert_eq!(config.danmaku.font_scale, 0.5);
        assert_eq!(
            config.danmaku.region,
            crate::danmaku::DanmakuRegion::TopThird
        );
        assert_eq!(config.danmaku.scroll_duration_secs, 20.0);
        assert_eq!(config.danmaku.blocked_keywords, vec!["spoiler", "剧透"]);

        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config, reparsed);

        let explicit = ExportConfig {
            directory: Some(PathBuf::from("/tmp/explicit")),
            ..ExportConfig::default()
        };
        assert_eq!(export_dir(&explicit), PathBuf::from("/tmp/explicit"));
        let fallback = export_dir(&ExportConfig::default());
        assert!(!fallback.as_os_str().is_empty());
    }

    // --- Profiles & Workflow ---
    #[test]
    fn profiles_workflow_defaults_legacy_compat_and_clamping() {
        let legacy = Config::from_toml_str("volume = 75.0\n").unwrap();
        assert!(legacy.auto_profiles_enabled);
        assert!(legacy.profiles.is_empty());
        assert!(legacy.hold_space_2x);
        assert_eq!(legacy.hold_speed, 2.0);
        assert_eq!(legacy.keybinding("cycle_profile"), Some("ctrl-p"));
        assert_eq!(
            legacy.keybinding("open_command_palette"),
            Some("ctrl-shift-p")
        );
        assert!(legacy.profiles.is_empty(), "templates must be opt-in");

        let mut low_hold = Config {
            hold_speed: 0.1,
            ..Config::default()
        };
        low_hold.validate();
        assert_eq!(low_hold.hold_speed, MIN_HOLD_SPEED);
        let mut high_hold = Config {
            hold_speed: 99.0,
            ..Config::default()
        };
        high_hold.validate();
        assert_eq!(high_hold.hold_speed, MAX_HOLD_SPEED);
        let mut nan_hold = Config {
            hold_speed: f64::NAN,
            ..Config::default()
        };
        nan_hold.validate();
        assert_eq!(nan_hold.hold_speed, DEFAULT_HOLD_SPEED);
        assert_eq!(clamp_hold_speed(1.5), 1.5);
        assert_eq!(clamp_hold_speed(1.25), 1.25);
    }

    #[test]
    fn profiles_round_trip_through_toml_and_validate() {
        let mut config = Config {
            auto_profiles_enabled: false,
            hold_speed: 2.5,
            profiles: crate::profiles::starter_templates(),
            ..Config::default()
        };
        config.validate();
        assert_eq!(config.profiles.len(), 3);
        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config, reparsed);
        assert!(!reparsed.auto_profiles_enabled);
        assert_eq!(reparsed.hold_speed, 2.5);
        assert_eq!(reparsed.profiles.len(), 3);
    }

    #[test]
    fn legacy_duplicate_and_blank_profiles_migrate_on_load() {
        let legacy_toml = r#"
            [[profiles]]
            name = "Ä"
            [profiles.overrides]
            speed = 1.25

            [[profiles]]
            name = " ä "

            [[profiles]]
            name = "   "

            [[profiles]]
            name = "Music"
        "#;
        let config = Config::from_toml_str(legacy_toml).unwrap();
        let names: Vec<&str> = config
            .profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect();
        assert_eq!(names, vec!["Ä", "Music"]);
        assert_eq!(config.profiles[0].overrides.speed, Some(1.25));
        config.validate_profile_names().unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        config.save_to(&path).unwrap();
        let reloaded = Config::load_from(&path).unwrap();
        assert_eq!(reloaded, config);

        let blank_only = Config::from_toml_str(
            r#"
                [[profiles]]
                name = "  "
            "#,
        )
        .unwrap();
        assert!(blank_only.profiles.is_empty());
        assert_eq!(config.volume, Config::default().volume);
    }

    #[test]
    fn invalid_profile_names_are_rejected_on_save_without_silent_loss() {
        let make = |name: &str| {
            crate::profiles::PlaybackProfile::new(
                name,
                crate::profiles::ProfileConditions::default(),
                crate::profiles::ProfileOverrides::default(),
            )
        };
        let mut config = Config {
            profiles: vec![make("Ä")],
            ..Config::default()
        };
        assert!(profile_names_equal("Ä", " ä "));
        config.profiles.push(make("ä"));
        config.validate();
        assert_eq!(
            config.profiles.len(),
            2,
            "validate must not silently drop duplicate profiles"
        );
        let err = config.validate_profile_names().unwrap_err();
        assert!(err.to_string().contains("duplicate profile name"));
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let err = config.save_to(&path).unwrap_err();
        assert!(err.to_string().contains("duplicate profile name"));
        assert!(!path.exists());

        let mut blank = Config {
            profiles: vec![make("  ")],
            ..Config::default()
        };
        blank.validate();
        assert_eq!(blank.profiles.len(), 1);
        let err = blank.validate_profile_names().unwrap_err();
        assert!(err.to_string().contains("cannot be empty"));
    }

    #[test]
    fn profile_name_dedup_is_unicode_aware_and_preserves_config_order() {
        let make = |name: &str| {
            crate::profiles::PlaybackProfile::new(
                name,
                crate::profiles::ProfileConditions::default(),
                crate::profiles::ProfileOverrides::default(),
            )
        };
        let mut config = Config {
            profiles: vec![
                make(" Änime "),
                make("änime"),
                make("Anime"),
                make("anime"),
                make("Music"),
            ],
            ..Config::default()
        };
        config.validate();
        assert_eq!(
            config.profiles.len(),
            5,
            "validate must not silently drop duplicate profiles"
        );
        let err = config.validate_profile_names().unwrap_err();
        assert!(
            err.to_string().contains("duplicate profile name"),
            "unexpected error: {err}"
        );
        assert_eq!(profile_name_key(" Änime "), "änime");
        assert_eq!(profile_name_key("Änime"), profile_name_key("änime"));

        // Unique profiles preserve configured order (earliest wins ties).
        let mut unique = Config {
            profiles: vec![make("Anime"), make("Music")],
            ..Config::default()
        };
        unique.validate();
        unique.validate_profile_names().unwrap();
        let names: Vec<&str> = unique
            .profiles
            .iter()
            .map(|profile| profile.name.as_str())
            .collect();
        assert_eq!(names, vec!["Anime", "Music"]);
    }

    #[test]
    fn profile_overrides_round_trip_clamps_and_defaults_missing_fields() {
        let legacy = Config::from_toml_str(
            r#"
                [[profiles]]
                name = "Legacy"

                [profiles.conditions]
                path_patterns = ["anime"]
            "#,
        )
        .unwrap();
        assert_eq!(legacy.profiles.len(), 1);
        assert_eq!(legacy.profiles[0].name, "Legacy");
        assert!(legacy.profiles[0].overrides.is_empty());

        let parsed = Config::from_toml_str(
            r#"
                [[profiles]]
                name = "Overrides"

                [profiles.overrides]
                speed = 99.0
                subtitle_scale = 9.0
                eq_preset = "cinema"
                shaders = [" /tmp/a.glsl ", "/tmp/a.glsl", "/tmp/bad.txt"]
                preferred_audio_langs = " JA, zh,ja "
                preferred_subtitle_langs = " ZH, chs,zh "
            "#,
        )
        .unwrap();
        let overrides = &parsed.profiles[0].overrides;
        assert_eq!(overrides.speed, Some(4.0));
        assert_eq!(overrides.subtitle_scale, Some(2.5));
        assert_eq!(
            overrides.eq_preset,
            Some(crate::backend::AudioEqPreset::Cinema)
        );
        assert_eq!(overrides.shaders, Some(vec!["/tmp/a.glsl".to_string()]));
        assert_eq!(overrides.preferred_audio_langs.as_deref(), Some("ja,zh"));
        assert_eq!(
            overrides.preferred_subtitle_langs.as_deref(),
            Some("zh,chs")
        );
        let serialized = parsed.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(parsed, reparsed);
    }

    #[test]
    fn library_watch_input_tray_and_advanced_config_defaults_and_round_trip() {
        let defaults = Config::default();
        assert!(defaults.library_auto_watch);
        assert!(!defaults.desktop_notifications);
        assert!(!defaults.appearance.close_to_tray);
        assert!(defaults.input.swipe_seek);
        assert!(defaults.input.pinch_zoom);
        assert!(defaults.input.right_drag_gestures);
        assert!(defaults.advanced.extra_mpv_options.is_empty());

        let text = r#"
            library_auto_watch = false
            desktop_notifications = true

            [appearance]
            close_to_tray = true

            [input]
            swipe_seek = false
            pinch_zoom = false
            right_drag_gestures = false

            [advanced.extra_mpv_options]
            "volume-max" = "200"
            "vo" = "gpu"
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert!(!config.library_auto_watch);
        assert!(config.desktop_notifications);
        assert!(config.appearance.close_to_tray);
        assert!(!config.input.swipe_seek);
        assert!(!config.input.pinch_zoom);
        assert!(!config.input.right_drag_gestures);
        assert_eq!(
            config
                .advanced
                .extra_mpv_options
                .get("volume-max")
                .map(String::as_str),
            Some("200")
        );
        // Maybe + other core-managed options remain blocked; blocked entries are
        // preserved in config for a non-fatal startup warning.
        assert!(config.advanced.extra_mpv_options.contains_key("vo"));
        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config, reparsed);

        // Legacy configs without the new blocks load with defaults.
        let legacy = Config::from_toml_str("volume = 50.0").unwrap();
        assert!(legacy.library_auto_watch);
        assert!(!legacy.desktop_notifications);
        assert!(!legacy.appearance.close_to_tray);
        assert!(!legacy.appearance.show_remaining_time);
        assert_eq!(legacy.input, InputConfig::default());
        assert!(legacy.advanced.extra_mpv_options.is_empty());
    }

    #[test]
    fn show_remaining_time_defaults_false_and_round_trips() {
        let defaults = Config::default();
        assert!(!defaults.appearance.show_remaining_time);
        let legacy = Config::from_toml_str("[appearance]\naccent_color = \"rose\"\n").unwrap();
        assert!(!legacy.appearance.show_remaining_time);
        let custom = Config::from_toml_str("[appearance]\nshow_remaining_time = true\n").unwrap();
        assert!(custom.appearance.show_remaining_time);
        let serialized = custom.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert!(reparsed.appearance.show_remaining_time);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        custom.save_to(&path).unwrap();
        let saved = Config::load_from(&path).unwrap();
        assert!(saved.appearance.show_remaining_time);
    }

    #[test]
    fn extra_mpv_option_blocklist_and_editor_helpers() {
        for blocked in [
            "vo",
            "VID",
            " idle ",
            "keep-open",
            "--osc",
            "input-default-bindings",
        ] {
            assert!(
                is_blocked_mpv_option(blocked),
                "{blocked} should be blocked"
            );
        }
        assert!(!is_blocked_mpv_option("volume-max"));
        assert!(!is_blocked_mpv_option("hwdec"));

        let mut options = BTreeMap::new();
        options.insert("volume-max".to_string(), " 180 ".to_string());
        options.insert("vo".to_string(), "gpu".to_string());
        options.insert("--osc".to_string(), "yes".to_string());
        options.insert("".to_string(), "x".to_string());
        options.insert("keep-open".to_string(), "no".to_string());
        let (accepted, warnings) = sanitize_extra_mpv_options(&options);
        assert_eq!(accepted.len(), 1);
        assert_eq!(accepted.get("volume-max").map(String::as_str), Some("180"));
        assert_eq!(warnings.len(), 4);
        assert!(warnings.iter().any(|warning| warning.contains("vo")));
        assert!(warnings.iter().any(|warning| warning.contains("keep-open")));

        let parsed =
            parse_extra_mpv_options("volume-max = 170\n# comment\nhwdec=auto-safe\nbad line");
        assert_eq!(parsed.get("volume-max").map(String::as_str), Some("170"));
        assert_eq!(parsed.get("hwdec").map(String::as_str), Some("auto-safe"));
        assert_eq!(parsed.len(), 2);
        let formatted = format_extra_mpv_options(&parsed);
        assert_eq!(formatted, "hwdec = auto-safe\nvolume-max = 170");
        assert!(formatted.contains("volume-max = 170"));
        assert_eq!(parse_extra_mpv_options(&formatted), parsed);
    }

    #[test]
    fn extra_mpv_options_preserve_semicolons_and_round_trip() {
        let parsed =
            parse_extra_mpv_options("glsl-shader-opts = \"foo=1;bar=2\"\nsub-font = Arial;Sans");
        assert_eq!(
            parsed.get("glsl-shader-opts").map(String::as_str),
            Some("\"foo=1;bar=2\"")
        );
        assert_eq!(
            parsed.get("sub-font").map(String::as_str),
            Some("Arial;Sans")
        );
        let formatted = format_extra_mpv_options(&parsed);
        assert_eq!(
            formatted,
            "glsl-shader-opts = \"foo=1;bar=2\"\nsub-font = Arial;Sans"
        );
        assert_eq!(parse_extra_mpv_options(&formatted), parsed);

        // Legacy semicolon-separated entries split only before clear
        // `name = value` items outside quotes; quoted semicolons stay intact.
        let legacy = parse_extra_mpv_options(
            "volume-max = 170; glsl-shader-opts = \"foo=1;bar=2\"; hwdec = auto-safe",
        );
        assert_eq!(legacy.get("volume-max").map(String::as_str), Some("170"));
        assert_eq!(
            legacy.get("glsl-shader-opts").map(String::as_str),
            Some("\"foo=1;bar=2\"")
        );
        assert_eq!(legacy.get("hwdec").map(String::as_str), Some("auto-safe"));
        assert_eq!(legacy.len(), 3);
        assert_eq!(
            parse_extra_mpv_options(&format_extra_mpv_options(&legacy)),
            legacy
        );

        let quoted = parse_extra_mpv_options("glsl-shader-opts = 'foo=1;bar=2'");
        assert_eq!(
            quoted.get("glsl-shader-opts").map(String::as_str),
            Some("'foo=1;bar=2'")
        );
        // Unquoted values keep semicolons that are not followed by a new entry.
        let unquoted = parse_extra_mpv_options("hwdec = auto-safe;bad line");
        assert_eq!(
            unquoted.get("hwdec").map(String::as_str),
            Some("auto-safe;bad line")
        );
        // Malformed option-like fragments are ignored instead of appended.
        let cleaned = parse_extra_mpv_options("volume-max = 170; =broken");
        assert_eq!(cleaned.get("volume-max").map(String::as_str), Some("170"));
        assert_eq!(cleaned.len(), 1);
    }

    #[test]
    fn semicolon_header_and_mpv_values_survive_toml_and_settings_round_trip() {
        let text = r#"
            [network.headers]
            Accept = "text/html;q=0.9"
            Cookie = "a=b; c=d"

            [advanced.extra_mpv_options]
            "glsl-shader-opts" = "\"foo=1;bar=2\""
            "sub-font" = "Arial;Sans"
        "#;
        let config = Config::from_toml_str(text).unwrap();
        assert_eq!(
            config.network.headers.get("Accept").map(String::as_str),
            Some("text/html;q=0.9")
        );
        assert_eq!(
            config.network.headers.get("Cookie").map(String::as_str),
            Some("a=b; c=d")
        );
        assert_eq!(
            config
                .advanced
                .extra_mpv_options
                .get("glsl-shader-opts")
                .map(String::as_str),
            Some("\"foo=1;bar=2\"")
        );

        let serialized = config.to_toml_string().unwrap();
        let reparsed = Config::from_toml_str(&serialized).unwrap();
        assert_eq!(config, reparsed);
        assert_eq!(
            reparsed.network.headers.get("Accept").map(String::as_str),
            Some("text/html;q=0.9")
        );
        assert_eq!(
            reparsed
                .advanced
                .extra_mpv_options
                .get("glsl-shader-opts")
                .map(String::as_str),
            Some("\"foo=1;bar=2\"")
        );

        let headers_text = crate::stream::format_custom_headers(&config.network.headers);
        assert_eq!(
            crate::stream::parse_custom_headers(&headers_text),
            config.network.headers
        );
        let mpv_text = format_extra_mpv_options(&config.advanced.extra_mpv_options);
        assert_eq!(
            parse_extra_mpv_options(&mpv_text),
            config.advanced.extra_mpv_options
        );
    }

    #[test]
    fn save_to_bare_relative_filename_succeeds() {
        let file_name = format!(".lumina-config-save-test-{}.toml", std::process::id());
        let path = PathBuf::from(&file_name);
        let _ = std::fs::remove_file(&path);
        let config = Config {
            volume: 77.0,
            ..Config::default()
        };
        config.save_to(&path).unwrap();
        assert!(path.is_file());
        let loaded = Config::load_from(&path).unwrap();
        assert_eq!(loaded.volume, 77.0);
        let _ = std::fs::remove_file(&path);
    }

    #[cfg(unix)]
    #[test]
    fn config_saves_preserve_permissions_and_symlink_targets() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.toml");
        let link = dir.path().join("config.toml");
        std::fs::write(&real, "volume = 10.0\n").unwrap();
        std::fs::set_permissions(&real, std::fs::Permissions::from_mode(0o600)).unwrap();
        symlink("real.toml", &link).unwrap();

        let config = Config {
            volume: 63.0,
            ..Config::default()
        };
        config.save_to(&link).unwrap();
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            std::fs::read_link(&link).unwrap(),
            PathBuf::from("real.toml")
        );
        assert_eq!(Config::load_from(&real).unwrap().volume, 63.0);
        assert_eq!(
            std::fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o600
        );

        // A dangling symlink still gets its target created while the link stays.
        let dangling = dir.path().join("dangling.toml");
        symlink("created.toml", &dangling).unwrap();
        config.save_to(&dangling).unwrap();
        assert!(
            std::fs::symlink_metadata(&dangling)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert_eq!(
            Config::load_from(dir.path().join("created.toml"))
                .unwrap()
                .volume,
            63.0
        );

        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with(".tmp")
            })
            .collect();
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
    }

    #[cfg(unix)]
    #[test]
    fn config_files_and_temp_files_are_owner_only_and_existing_modes_are_hardened() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let config = Config {
            volume: 55.0,
            ..Config::default()
        };
        config.save_to(&path).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600,
            "new config file must be owner-only"
        );

        // An older group/world-readable config is hardened on the next save.
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        config.save_to(&path).unwrap();
        assert_eq!(
            std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
            0o600,
            "existing config permissions must be hardened"
        );

        // The temp file is created owner-only before bytes are written.
        let temp = dir.path().join(".config.tmp");
        let file = open_config_temp_file(&temp).unwrap();
        assert_eq!(
            std::fs::metadata(&temp).unwrap().permissions().mode() & 0o777,
            0o600,
            "temp config file must be owner-only"
        );
        drop(file);
        std::fs::remove_file(&temp).unwrap();
    }

    #[cfg(windows)]
    #[test]
    fn windows_config_files_and_temp_files_have_owner_only_dacl() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let config = Config {
            volume: 42.0,
            ..Config::default()
        };
        config.save_to(&path).unwrap();
        assert!(
            crate::windows_acl::is_owner_only_dacl(&path),
            "new config file must have an owner-only DACL"
        );

        let temp = dir.path().join(".config.tmp");
        let file = open_config_temp_file(&temp).unwrap();
        assert!(
            crate::windows_acl::is_owner_only_dacl(&temp),
            "temp config file must have an owner-only DACL before writing"
        );
        drop(file);
        std::fs::remove_file(&temp).unwrap();

        // Replacing an existing config keeps the owner-only DACL.
        config.save_to(&path).unwrap();
        assert!(crate::windows_acl::is_owner_only_dacl(&path));
        assert_eq!(Config::load_from(&path).unwrap().volume, 42.0);
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_atomic_config_saves_leave_only_complete_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.toml");
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
        let handles: Vec<_> = (0..4)
            .map(|index| {
                let path = path.clone();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    let config = Config {
                        volume: 20.0 + index as f64 * 10.0,
                        ..Config::default()
                    };
                    barrier.wait();
                    for _ in 0..8 {
                        config.save_to(&path).unwrap();
                    }
                })
            })
            .collect();
        for handle in handles {
            handle.join().unwrap();
        }
        let loaded = Config::load_from(&path).unwrap();
        assert!((20.0..=50.0).contains(&loaded.volume));
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .ends_with(".tmp")
            })
            .collect();
        assert!(leftovers.is_empty(), "unexpected temp files: {leftovers:?}");
    }

    #[test]
    fn concurrent_screenshot_reservations_are_unique() {
        let dir = tempfile::tempdir().unwrap();
        let time = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let dir = dir.path().to_path_buf();
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    reserve_screenshot_path(&dir, "Movie: Title", ScreenshotFormat::Png, time)
                        .unwrap()
                })
            })
            .collect();
        let paths: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        let unique: std::collections::HashSet<_> = paths.iter().cloned().collect();
        assert_eq!(unique.len(), paths.len());
        for path in &paths {
            assert!(path.is_file());
            assert_eq!(std::fs::metadata(path).unwrap().len(), 0);
        }
    }

    #[test]
    fn documentation_keybinding_table_matches_default_actions() {
        let doc = include_str!("../../../docs/KEYBINDINGS.md");
        let mut header: Option<Vec<&str>> = None;
        let mut documented = std::collections::BTreeSet::new();
        for line in doc.lines().map(str::trim) {
            if !line.starts_with('|') {
                if header.is_some() {
                    break;
                }
                continue;
            }
            let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
            let is_separator = cells.iter().all(|cell| {
                !cell.is_empty() && cell.chars().all(|ch| ch == ':' || ch == '-' || ch == ' ')
            });
            if is_separator {
                continue;
            }
            if header.is_none() {
                if cells.contains(&"Config Action") {
                    header = Some(cells);
                }
                continue;
            }
            let header = header.as_ref().expect("keybinding table header");
            let config_column = header
                .iter()
                .position(|cell| *cell == "Config Action")
                .expect("Config Action column");
            let config_cell = cells
                .get(config_column)
                .unwrap_or_else(|| panic!("missing Config Action cell in row: {line}"));
            let actions: Vec<&str> = config_cell.split('`').skip(1).step_by(2).collect();
            assert!(
                !actions.is_empty(),
                "keybinding row has no Config Action key: {line}"
            );
            for action in actions {
                assert!(
                    documented.insert(action.to_string()),
                    "duplicate Config Action `{action}` in docs/KEYBINDINGS.md"
                );
            }
        }

        let defaults = default_keybindings();
        for action in defaults.keys() {
            assert!(
                documented.contains(action),
                "action `{action}` from default_keybindings() is missing from the Config Action column in docs/KEYBINDINGS.md"
            );
        }
        for action in &documented {
            assert!(
                defaults.contains_key(action),
                "docs/KEYBINDINGS.md lists unknown Config Action `{action}`"
            );
        }
    }

    fn flatten_config_keys(
        prefix: &str,
        value: &toml::Value,
        out: &mut std::collections::BTreeSet<String>,
    ) {
        const DYNAMIC_MAPS: [&str; 3] = [
            "keybindings",
            "network.headers",
            "advanced.extra_mpv_options",
        ];
        match value {
            toml::Value::Table(table) => {
                for (key, child) in table {
                    let path = if prefix.is_empty() {
                        key.clone()
                    } else {
                        format!("{prefix}.{key}")
                    };
                    out.insert(path.clone());
                    if DYNAMIC_MAPS.contains(&path.as_str()) {
                        continue;
                    }
                    flatten_config_keys(&path, child, out);
                }
            }
            toml::Value::Array(items) => {
                for item in items {
                    if item.is_table() {
                        flatten_config_keys(prefix, item, out);
                    }
                }
            }
            _ => {}
        }
    }

    fn serialized_config_keys(value: &Config) -> std::collections::BTreeSet<String> {
        let serialized = value.to_toml_string().unwrap();
        let parsed: toml::Value = toml::from_str(&serialized).unwrap();
        let mut keys = std::collections::BTreeSet::new();
        flatten_config_keys("", &parsed, &mut keys);
        keys
    }

    fn documented_config_keys(doc: &str) -> std::collections::BTreeSet<String> {
        let mut keys = std::collections::BTreeSet::new();
        let mut in_toml = false;
        let mut section = String::new();
        for raw in doc.lines() {
            let line = raw.trim();
            if line.starts_with("```") {
                if in_toml {
                    in_toml = false;
                } else if line == "```toml" {
                    in_toml = true;
                }
                continue;
            }
            if !in_toml {
                continue;
            }
            let mut content = line;
            while let Some(rest) = content.strip_prefix('#') {
                content = rest.trim_start();
            }
            if content.is_empty() {
                continue;
            }
            if content.starts_with('[') {
                if let Some(end) = content.find(']') {
                    let mut header = &content[1..end];
                    if let Some(stripped) = header.strip_prefix('[') {
                        header = stripped;
                    }
                    section = header.trim().to_string();
                    let mut current = String::new();
                    for part in section.split('.') {
                        if !current.is_empty() {
                            current.push('.');
                        }
                        current.push_str(part);
                        keys.insert(current.clone());
                    }
                }
                continue;
            }
            if let Some((left, _)) = content.split_once('=') {
                let key = left.trim();
                if !key.is_empty()
                    && key
                        .chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '_' || ch == '-')
                {
                    let path = if section.is_empty() {
                        key.to_string()
                    } else {
                        format!("{section}.{key}")
                    };
                    keys.insert(path);
                }
            }
        }
        keys
    }

    #[test]
    fn documentation_config_reference_covers_active_config_keys() {
        let doc = include_str!("../../../docs/CONFIGURATION.md");
        let documented = documented_config_keys(doc);
        let mut expected = serialized_config_keys(&Config::default());

        let mut populated = Config {
            window_width: Some(1280),
            window_height: Some(760),
            ..Config::default()
        };
        populated.subtitles.opensubtitles_api_key = Some("test-key".into());
        populated.video.active_shaders = vec!["/tmp/a.glsl".into()];
        populated.video.shader_presets = vec![ShaderPreset {
            name: "Anime".into(),
            shaders: vec!["/tmp/a.glsl".into()],
        }];
        populated.audio.output_device = Some("pipewire/test".into());
        populated.audio.eq_presets = vec![crate::backend::CustomEqPreset {
            name: "Warm".into(),
            bands: [0.0; 10],
        }];
        populated.screenshots.directory = Some(PathBuf::from("/tmp/screenshots"));
        populated.network.ytdl_path = Some(PathBuf::from("/usr/bin/yt-dlp"));
        populated.network.proxy = Some("http://127.0.0.1:8080".into());
        populated.network.user_agent = Some("Lumina Player".into());
        populated.network.referrer = Some("https://example.com".into());
        populated
            .network
            .headers
            .insert("Authorization".into(), "Bearer test".into());
        populated.export.directory = Some(PathBuf::from("/tmp/exports"));
        populated.export.ffmpeg_path = Some(PathBuf::from("/usr/bin/ffmpeg"));
        populated
            .advanced
            .extra_mpv_options
            .insert("volume-max".into(), "180".into());
        populated.profiles = vec![crate::profiles::PlaybackProfile {
            name: "Anime".into(),
            conditions: crate::profiles::ProfileConditions {
                media_kind: Some(crate::library::MediaKind::Video),
                path_patterns: vec!["*/Anime/*".into()],
                min_height: Some(720),
                hdr_only: true,
                network_only: true,
            },
            overrides: crate::profiles::ProfileOverrides {
                hwdec: Some(crate::backend::HwDecMode::NvDec),
                deinterlace: Some(crate::backend::DeinterlaceMode::Auto),
                tone_mapping: Some(crate::backend::ToneMappingMode::Spline),
                deband: Some(true),
                interpolation: Some(true),
                shaders: Some(vec!["/tmp/a.glsl".into()]),
                audio_normalization: Some(crate::backend::AudioNormalization::EbuR128),
                eq_preset: Some(crate::backend::AudioEqPreset::Vocal),
                speed: Some(1.25),
                chapter_skip_mode: Some(SkipChapterMode::AutoSkip),
                subtitle_scale: Some(1.2),
                preferred_audio_langs: Some("ja,zh".into()),
                preferred_subtitle_langs: Some("zh,en".into()),
            },
        }];
        expected.extend(serialized_config_keys(&populated));

        let missing: Vec<_> = expected.difference(&documented).cloned().collect();
        assert!(
            missing.is_empty(),
            "docs/CONFIGURATION.md is missing config keys: {missing:?}"
        );
    }
}
