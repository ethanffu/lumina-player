//! Playback profiles and smart chapter-skip contracts.
//!
//! Profiles bundle playback preferences (speed, volume, preferred languages,
//! subtitle style, audio preset, ReplayGain and smart chapter skip) so mobile
//! shells can persist and apply them through the shared data layer.

use super::subtitles::SubtitleStyle;
use super::{ModelValidationError, require_finite_range, require_non_empty};

/// Smart chapter-skip preferences bundled into a playback profile.
///
/// The shell/backend owns chapter detection; these booleans only express
/// whether automatic skipping is requested. All flags default to `false`
/// (disabled).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SmartChapterSkipConfig {
    /// Master switch for smart chapter skipping.
    pub enabled: bool,
    /// Skip detected intro chapters.
    pub skip_intro: bool,
    /// Skip detected recap chapters.
    pub skip_recap: bool,
    /// Skip detected outro/credits chapters.
    pub skip_outro: bool,
}

impl SmartChapterSkipConfig {
    /// Validate this configuration.
    ///
    /// All fields are booleans with no invalid combinations, so this always
    /// succeeds; it exists so every domain model exposes the same `validate()`
    /// contract.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        Ok(())
    }

    /// True when the master switch is enabled and at least one chapter kind is
    /// selected.
    pub const fn is_active(&self) -> bool {
        self.enabled && (self.skip_intro || self.skip_recap || self.skip_outro)
    }
}

/// Persisted playback profile.
///
/// `speed` is a multiplier in `0.25..=4.0`, `volume` is a percentage in
/// `0..=150`, language tags are BCP-47 strings (empty = no preference) and
/// `audio_equalizer_preset` is an optional backend-defined preset name
/// (empty = disabled/platform default).
#[derive(Debug, Clone, PartialEq)]
pub struct PlaybackProfile {
    /// Stable profile identifier.
    pub id: String,
    /// User-visible profile name.
    pub name: String,
    /// Playback speed multiplier (`0.25..=4.0`).
    pub speed: f64,
    /// Volume percentage (`0..=150`).
    pub volume: f64,
    /// Preferred audio language tag; empty = no preference.
    pub audio_language: String,
    /// Preferred subtitle language tag; empty = no preference.
    pub subtitle_language: String,
    /// Basic subtitle style set.
    pub subtitle_style: SubtitleStyle,
    /// Backend-defined audio equalizer preset name; empty = off/default.
    pub audio_equalizer_preset: String,
    /// Request ReplayGain normalization when supported.
    pub replay_gain: bool,
    /// Smart chapter-skip preferences.
    pub smart_chapter_skip: SmartChapterSkipConfig,
}

impl Default for PlaybackProfile {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            speed: 1.0,
            volume: 100.0,
            audio_language: String::new(),
            subtitle_language: String::new(),
            subtitle_style: SubtitleStyle::default(),
            audio_equalizer_preset: String::new(),
            replay_gain: false,
            smart_chapter_skip: SmartChapterSkipConfig::default(),
        }
    }
}

impl PlaybackProfile {
    /// Validate identifiers, numeric ranges and the nested subtitle style.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_non_empty("id", &self.id)?;
        require_non_empty("name", &self.name)?;
        require_finite_range("speed", self.speed, 0.25, 4.0)?;
        require_finite_range("volume", self.volume, 0.0, 150.0)?;
        self.subtitle_style.validate()?;
        self.smart_chapter_skip.validate()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::super::subtitles::SubtitleStylePreset;
    use super::*;

    fn sample_profile() -> PlaybackProfile {
        PlaybackProfile {
            id: "profile-1".to_string(),
            name: "Night".to_string(),
            speed: 1.25,
            volume: 80.0,
            audio_language: "en".to_string(),
            subtitle_language: "zh-CN".to_string(),
            subtitle_style: SubtitleStyle::from_preset(SubtitleStylePreset::Large),
            audio_equalizer_preset: "night".to_string(),
            replay_gain: true,
            smart_chapter_skip: SmartChapterSkipConfig {
                enabled: true,
                skip_intro: true,
                skip_recap: false,
                skip_outro: true,
            },
        }
    }

    #[test]
    fn smart_chapter_skip_defaults_disabled_and_requires_selection() {
        let default = SmartChapterSkipConfig::default();
        assert!(!default.enabled);
        assert!(!default.skip_intro);
        assert!(!default.skip_recap);
        assert!(!default.skip_outro);
        assert!(!default.is_active());
        assert!(default.validate().is_ok());
        assert!(sample_profile().smart_chapter_skip.validate().is_ok());

        let enabled_without_selection = SmartChapterSkipConfig {
            enabled: true,
            ..SmartChapterSkipConfig::default()
        };
        assert!(!enabled_without_selection.is_active());
        let selected_but_disabled = SmartChapterSkipConfig {
            skip_intro: true,
            ..SmartChapterSkipConfig::default()
        };
        assert!(!selected_but_disabled.is_active());
        assert!(sample_profile().smart_chapter_skip.is_active());
    }

    #[test]
    fn playback_profile_defaults_and_validation() {
        let default = PlaybackProfile::default();
        assert_eq!(default.speed, 1.0);
        assert_eq!(default.volume, 100.0);
        assert!(!default.replay_gain);
        assert!(!default.smart_chapter_skip.enabled);
        assert!(default.subtitle_style.validate().is_ok());
        assert!(default.validate().is_err());

        let profile = sample_profile();
        assert!(profile.validate().is_ok());

        let mut invalid = profile.clone();
        invalid.speed = 4.01;
        assert_eq!(invalid.validate().unwrap_err().field, "speed");
        invalid.speed = f64::INFINITY;
        assert!(invalid.validate().is_err());
        invalid.speed = 1.0;
        invalid.volume = -0.1;
        assert_eq!(invalid.validate().unwrap_err().field, "volume");
        invalid.volume = 150.1;
        assert_eq!(invalid.validate().unwrap_err().field, "volume");
        invalid.volume = 100.0;
        invalid.subtitle_style.font_scale_percent = 0.0;
        assert_eq!(invalid.validate().unwrap_err().field, "font_scale_percent");
        invalid.subtitle_style = SubtitleStyle::default();
        invalid.id.clear();
        assert_eq!(invalid.validate().unwrap_err().field, "id");
        invalid.id = "profile-1".to_string();
        invalid.name = " ".to_string();
        assert_eq!(invalid.validate().unwrap_err().field, "name");
    }
}
