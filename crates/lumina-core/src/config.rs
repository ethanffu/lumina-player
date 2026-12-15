//! TOML configuration stored at `$XDG_CONFIG_HOME/lumina-player/config.toml`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use directories::{BaseDirs, UserDirs};
use serde::{Deserialize, Serialize};

use crate::backend::CoreError;
use crate::backend::{
    HwDecMode, MAX_SPEED, MAX_VOLUME, MIN_SPEED, MIN_VOLUME, ScreenshotFormat, clamp_speed,
    clamp_volume,
};
use crate::metadata::AudioArtwork;
use crate::playlist::RepeatMode;

/// Application directory name under the user's config/data directories.
pub const APP_DIR_NAME: &str = "lumina-player";
/// File name of the TOML configuration.
pub const CONFIG_FILE_NAME: &str = "config.toml";
/// File name of the bundled SQLite library database.
pub const DATABASE_FILE_NAME: &str = "library.db";

/// Override config directory (primarily for tests and portable installs).
pub const ENV_CONFIG_DIR: &str = "LUMINA_CONFIG_DIR";
/// Override data directory (primarily for tests and portable installs).
pub const ENV_DATA_DIR: &str = "LUMINA_DATA_DIR";

/// Directory holding `config.toml`.
pub fn config_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(ENV_CONFIG_DIR).filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    BaseDirs::new()
        .map(|dirs| dirs.config_dir().join(APP_DIR_NAME))
        .unwrap_or_else(|| PathBuf::from(".").join(APP_DIR_NAME))
}

/// Directory holding `library.db` and cached artwork.
pub fn data_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os(ENV_DATA_DIR).filter(|v| !v.is_empty()) {
        return PathBuf::from(dir);
    }
    BaseDirs::new()
        .map(|dirs| dirs.data_dir().join(APP_DIR_NAME))
        .unwrap_or_else(|| PathBuf::from(".").join(APP_DIR_NAME))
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
    data_dir().join("artwork-cache")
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

/// Subtitle preferences applied to the libmpv engine and the subtitle menus.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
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
        }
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

/// Build a sanitized, collision-free screenshot path
/// (`<title>-<timestamp>.<ext>`).
pub fn screenshot_file_path(
    directory: &Path,
    title: &str,
    format: ScreenshotFormat,
    time: SystemTime,
) -> PathBuf {
    let stem = format!(
        "{}-{}",
        sanitize_screenshot_title(title),
        screenshot_timestamp(time)
    );
    let extension = format.extension();
    let mut candidate = directory.join(format!("{stem}.{extension}"));
    let mut suffix = 1u32;
    while candidate.exists() {
        candidate = directory.join(format!("{stem}-{suffix}.{extension}"));
        suffix += 1;
    }
    candidate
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

fn default_true() -> bool {
    true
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
    /// Screenshot destination and image format.
    #[serde(default)]
    pub screenshots: ScreenshotConfig,
    /// Logical action name -> key chord (e.g. `play_pause = "space"`).
    pub keybindings: BTreeMap<String, String>,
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
            screenshots: ScreenshotConfig::default(),
            keybindings: default_keybindings(),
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
    ]
    .into_iter()
    .map(|(action, chord)| (action.to_string(), chord.to_string()))
    .collect()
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
    pub fn save_to(&self, path: impl AsRef<Path>) -> Result<(), CoreError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let text = self.to_toml_string()?;
        std::fs::write(path, text)?;
        Ok(())
    }

    /// Clamp all numeric fields into supported ranges.
    pub fn validate(&mut self) {
        self.volume = clamp_volume(self.volume);
        self.speed = clamp_speed(self.speed);
        if !self.subtitles.font_size.is_finite() {
            self.subtitles.font_size = SubtitleConfig::default().font_size;
        }
        self.subtitles.font_size = self.subtitles.font_size.clamp(12.0, 160.0);
        if !self.subtitles.secondary_font_size.is_finite() {
            self.subtitles.secondary_font_size = SubtitleConfig::default().secondary_font_size;
        }
        self.subtitles.secondary_font_size = self.subtitles.secondary_font_size.clamp(10.0, 160.0);
        if !self.subtitles.delay_step.is_finite() || self.subtitles.delay_step <= 0.0 {
            self.subtitles.delay_step = 0.1;
        }
        self.subtitles.delay_step = self.subtitles.delay_step.clamp(0.01, 5.0);
        if self.subtitles.codepage.trim().is_empty() {
            self.subtitles.codepage = "uchardet".to_string();
        }
        if self.subtitles.font.trim().is_empty() {
            self.subtitles.font = SubtitleConfig::default().font;
        }
        if self
            .screenshots
            .directory
            .as_ref()
            .is_some_and(|path| path.as_os_str().is_empty())
        {
            self.screenshots.directory = None;
        }
        debug_assert!((MIN_SPEED..=MAX_SPEED).contains(&self.speed));
        debug_assert!((MIN_VOLUME..=MAX_VOLUME).contains(&self.volume));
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
        assert_eq!(defaults.resolved_keybindings().len(), 41);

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
        assert_eq!(resolved.len(), 41);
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
}
