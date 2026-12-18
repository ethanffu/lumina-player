//! Danmaku configuration contract.

use std::fmt;
use std::str::FromStr;

use super::{ModelValidationError, require_finite_range, require_rgb_color};

/// Minimum accepted danmaku font scale percentage.
pub const MIN_DANMAKU_FONT_SCALE_PERCENT: f64 = 50.0;
/// Maximum accepted danmaku font scale percentage.
pub const MAX_DANMAKU_FONT_SCALE_PERCENT: f64 = 200.0;
/// Minimum accepted danmaku scroll speed percentage.
pub const MIN_DANMAKU_SPEED_PERCENT: f64 = 25.0;
/// Maximum accepted danmaku scroll speed percentage.
pub const MAX_DANMAKU_SPEED_PERCENT: f64 = 300.0;
/// Maximum accepted simultaneous on-screen danmaku count.
pub const MAX_DANMAKU_ON_SCREEN: u32 = 500;

/// Resting position of a danmaku comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum DanmakuPosition {
    /// Scrolling right-to-left comment.
    #[default]
    Scroll,
    /// Fixed top-screen comment.
    Top,
    /// Fixed bottom-screen comment.
    Bottom,
}

impl DanmakuPosition {
    /// All positions in canonical order.
    pub const ALL: [Self; 3] = [Self::Scroll, Self::Top, Self::Bottom];

    /// Stable snake_case wire identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Scroll => "scroll",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }
}

impl fmt::Display for DanmakuPosition {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for DanmakuPosition {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "scroll" | "rolling" | "right_to_left" => Ok(Self::Scroll),
            "top" => Ok(Self::Top),
            "bottom" => Ok(Self::Bottom),
            other => Err(format!("unknown danmaku position '{other}'")),
        }
    }
}

/// Danmaku configuration shared by mobile shells.
///
/// [`Default`] is conservative: danmaku stays disabled (`enabled: false`) and
/// the overlay is not shown until a shell both implements danmaku and sets
/// `enabled: true`. All numeric values are validated by [`Self::validate`].
#[derive(Debug, Clone, PartialEq)]
pub struct DanmakuConfig {
    /// Master danmaku toggle (default `false`).
    pub enabled: bool,
    /// Font scale percentage (`50..=200`, default `100`).
    pub font_scale_percent: f64,
    /// Overlay opacity percentage (`0..=100`, default `100`).
    pub opacity_percent: f64,
    /// Scroll speed percentage (`25..=300`, default `100`).
    pub speed_percent: f64,
    /// Vertical display area percentage from the top (`0..=100`, default
    /// `100`).
    pub display_area_percent: f64,
    /// Maximum simultaneous on-screen comments (`1..=500`, default `100`).
    pub max_on_screen: u32,
    /// Default comment color as 24-bit RGB (default white `0xFFFFFF`).
    pub default_color_rgb: u32,
    /// Show scrolling comments (default `true` when danmaku is enabled).
    pub allow_scroll: bool,
    /// Show fixed top comments (default `true` when danmaku is enabled).
    pub allow_top: bool,
    /// Show fixed bottom comments (default `true` when danmaku is enabled).
    pub allow_bottom: bool,
    /// Optional blocked-keyword list (trimmed, no empty entries).
    pub blocked_keywords: Vec<String>,
}

impl Default for DanmakuConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            font_scale_percent: 100.0,
            opacity_percent: 100.0,
            speed_percent: 100.0,
            display_area_percent: 100.0,
            max_on_screen: 100,
            default_color_rgb: 0x00FF_FFFF,
            allow_scroll: true,
            allow_top: true,
            allow_bottom: true,
            blocked_keywords: Vec::new(),
        }
    }
}

impl DanmakuConfig {
    /// Validate numeric ranges, color bounds and blocked-keyword entries.
    pub fn validate(&self) -> Result<(), ModelValidationError> {
        require_finite_range(
            "font_scale_percent",
            self.font_scale_percent,
            MIN_DANMAKU_FONT_SCALE_PERCENT,
            MAX_DANMAKU_FONT_SCALE_PERCENT,
        )?;
        require_finite_range("opacity_percent", self.opacity_percent, 0.0, 100.0)?;
        require_finite_range(
            "speed_percent",
            self.speed_percent,
            MIN_DANMAKU_SPEED_PERCENT,
            MAX_DANMAKU_SPEED_PERCENT,
        )?;
        require_finite_range(
            "display_area_percent",
            self.display_area_percent,
            0.0,
            100.0,
        )?;
        if self.max_on_screen == 0 || self.max_on_screen > MAX_DANMAKU_ON_SCREEN {
            return Err(ModelValidationError::new(
                "max_on_screen",
                format!("must be between 1 and {MAX_DANMAKU_ON_SCREEN}"),
            ));
        }
        require_rgb_color("default_color_rgb", self.default_color_rgb)?;
        for keyword in &self.blocked_keywords {
            if keyword.trim().is_empty() {
                return Err(ModelValidationError::new(
                    "blocked_keywords",
                    "must not contain empty entries",
                ));
            }
        }
        Ok(())
    }

    /// True when the configuration is enabled and at least one position type
    /// is visible with a non-empty display area and positive on-screen limit.
    pub fn is_effective(&self) -> bool {
        self.enabled
            && self.display_area_percent > 0.0
            && self.max_on_screen > 0
            && (self.allow_scroll || self.allow_top || self.allow_bottom)
    }

    /// True when `comment` should be shown under the configured position and
    /// keyword filters (does not consider `enabled`).
    pub fn allows_comment(&self, position: DanmakuPosition, text: &str) -> bool {
        let position_allowed = match position {
            DanmakuPosition::Scroll => self.allow_scroll,
            DanmakuPosition::Top => self.allow_top,
            DanmakuPosition::Bottom => self.allow_bottom,
        };
        if !position_allowed {
            return false;
        }
        let haystack = text.to_lowercase();
        !self.blocked_keywords.iter().any(|keyword| {
            let needle = keyword.trim().to_lowercase();
            !needle.is_empty() && haystack.contains(&needle)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn danmaku_position_roundtrips_and_defaults() {
        assert_eq!(DanmakuPosition::default(), DanmakuPosition::Scroll);
        for position in DanmakuPosition::ALL {
            assert_eq!(
                position.as_str().parse::<DanmakuPosition>().unwrap(),
                position
            );
            assert_eq!(position.to_string(), position.as_str());
        }
        assert_eq!(
            "TOP".parse::<DanmakuPosition>().unwrap(),
            DanmakuPosition::Top
        );
        assert!("middle".parse::<DanmakuPosition>().is_err());
    }

    #[test]
    fn danmaku_config_defaults_validation_and_filters() {
        let default = DanmakuConfig::default();
        assert!(!default.enabled);
        assert!(!default.is_effective());
        assert!(default.validate().is_ok());
        assert_eq!(default.font_scale_percent, 100.0);
        assert_eq!(default.max_on_screen, 100);
        assert!(default.allows_comment(DanmakuPosition::Scroll, "hello"));

        let mut config = DanmakuConfig {
            enabled: true,
            blocked_keywords: vec!["spoiler".to_string()],
            ..DanmakuConfig::default()
        };
        assert!(config.is_effective());
        assert!(config.allows_comment(DanmakuPosition::Scroll, "Nice scene"));
        assert!(!config.allows_comment(DanmakuPosition::Scroll, "Contains SPOILER"));
        config.allow_top = false;
        assert!(!config.allows_comment(DanmakuPosition::Top, "hello"));

        let invalid_font = DanmakuConfig {
            font_scale_percent: 49.0,
            ..DanmakuConfig::default()
        };
        assert_eq!(
            invalid_font.validate().unwrap_err().field,
            "font_scale_percent"
        );
        let invalid_opacity = DanmakuConfig {
            opacity_percent: f64::NAN,
            ..DanmakuConfig::default()
        };
        assert_eq!(
            invalid_opacity.validate().unwrap_err().field,
            "opacity_percent"
        );
        let invalid_speed = DanmakuConfig {
            speed_percent: 301.0,
            ..DanmakuConfig::default()
        };
        assert_eq!(invalid_speed.validate().unwrap_err().field, "speed_percent");
        let invalid_area = DanmakuConfig {
            display_area_percent: -1.0,
            ..DanmakuConfig::default()
        };
        assert_eq!(
            invalid_area.validate().unwrap_err().field,
            "display_area_percent"
        );
        let zero_on_screen = DanmakuConfig {
            max_on_screen: 0,
            ..DanmakuConfig::default()
        };
        assert_eq!(
            zero_on_screen.validate().unwrap_err().field,
            "max_on_screen"
        );
        let too_many_on_screen = DanmakuConfig {
            max_on_screen: MAX_DANMAKU_ON_SCREEN + 1,
            ..DanmakuConfig::default()
        };
        assert!(too_many_on_screen.validate().is_err());
        let invalid_color = DanmakuConfig {
            default_color_rgb: 0x0100_0000,
            ..DanmakuConfig::default()
        };
        assert_eq!(
            invalid_color.validate().unwrap_err().field,
            "default_color_rgb"
        );
        let invalid_keywords = DanmakuConfig {
            blocked_keywords: vec![" ".to_string()],
            ..DanmakuConfig::default()
        };
        assert_eq!(
            invalid_keywords.validate().unwrap_err().field,
            "blocked_keywords"
        );

        let empty_area = DanmakuConfig {
            enabled: true,
            display_area_percent: 0.0,
            ..DanmakuConfig::default()
        };
        assert!(empty_area.validate().is_ok());
        assert!(!empty_area.is_effective());
    }
}
