//! TOML configuration stored at `$XDG_CONFIG_HOME/lumina-player/config.toml`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use directories::BaseDirs;
use serde::{Deserialize, Serialize};

use crate::backend::CoreError;
use crate::backend::{
    HwDecMode, MAX_SPEED, MAX_VOLUME, MIN_SPEED, MIN_VOLUME, clamp_speed, clamp_volume,
};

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
    pub subtitles: SubtitleConfig,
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
            subtitles: SubtitleConfig::default(),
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
        ("quit", "ctrl-q"),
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
        debug_assert!((MIN_SPEED..=MAX_SPEED).contains(&self.speed));
        debug_assert!((MIN_VOLUME..=MAX_VOLUME).contains(&self.volume));
    }

    /// Look up the configured chord for a logical action.
    pub fn keybinding(&self, action: &str) -> Option<&str> {
        self.keybindings.get(action).map(String::as_str)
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
        assert_eq!(config.subtitles.codepage, "uchardet");
        assert_eq!(config.subtitles.font, "Noto Sans CJK SC");
        assert_eq!(config.keybinding("play_pause"), Some("space"));
        assert_eq!(
            config.keybinding("cycle_secondary_subtitle"),
            Some("shift-v")
        );
        assert_eq!(config.keybinding("toggle_sidebar"), Some("l"));
        assert_eq!(config.keybinding("open_file"), Some("ctrl-o"));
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
}
