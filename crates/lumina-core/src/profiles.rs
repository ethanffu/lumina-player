//! Playback profiles, deterministic auto-matching and starter templates.
//!
//! Profiles are pure, serializable data. A profile combines optional media
//! conditions with a set of runtime overrides that are layered on top of the
//! user's base [`crate::config::Config`] without mutating saved defaults.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::backend::{
    AudioEqPreset, AudioNormalization, DeinterlaceMode, HwDecMode, MediaSource, ToneMappingMode,
    clamp_speed,
};
use crate::chapters::SkipChapterMode;
use crate::config::{is_shader_path, normalize_language_codes, profile_names_equal};
use crate::library::MediaKind;

/// Criteria used to decide whether a profile automatically matches a file.
///
/// Every non-empty condition must match (logical AND). A profile with no
/// active conditions is manual-only and is never selected automatically.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileConditions {
    /// Restrict the profile to video or audio media.
    pub media_kind: Option<MediaKind>,
    /// Case-insensitive path substrings or simple `*` / `?` wildcard patterns.
    /// Any pattern in the list may match; an empty list disables the condition.
    pub path_patterns: Vec<String>,
    /// Minimum video height in pixels (for example `1080`).
    pub min_height: Option<u32>,
    /// Match only HDR transfers (`PQ` / `HLG`).
    pub hdr_only: bool,
    /// Match only network streams (`http`, `https`, `rtsp`, ...).
    pub network_only: bool,
}

impl ProfileConditions {
    /// Number of active (non-empty) conditions.
    pub fn condition_count(&self) -> usize {
        let mut count = 0;
        if self.media_kind.is_some() {
            count += 1;
        }
        if self
            .path_patterns
            .iter()
            .any(|pattern| !pattern.trim().is_empty())
        {
            count += 1;
        }
        if self.min_height.is_some() {
            count += 1;
        }
        if self.hdr_only {
            count += 1;
        }
        if self.network_only {
            count += 1;
        }
        count
    }

    /// True when no conditions are active; such profiles are manual-only.
    pub fn is_manual_only(&self) -> bool {
        self.condition_count() == 0
    }

    /// True when every active condition matches `context`.
    pub fn matches(&self, context: &ProfileMatchContext) -> bool {
        if self.is_manual_only() {
            return false;
        }
        if let Some(kind) = self.media_kind
            && context.media_kind != Some(kind)
        {
            return false;
        }
        let active_patterns: Vec<&str> = self
            .path_patterns
            .iter()
            .map(String::as_str)
            .map(str::trim)
            .filter(|pattern| !pattern.is_empty())
            .collect();
        if !active_patterns.is_empty()
            && !active_patterns
                .iter()
                .any(|pattern| path_pattern_matches(&context.path, pattern))
        {
            return false;
        }
        if let Some(min_height) = self.min_height
            && !context.height.is_some_and(|height| height >= min_height)
        {
            return false;
        }
        if self.hdr_only && !context.hdr {
            return false;
        }
        if self.network_only && !context.network {
            return false;
        }
        true
    }

    /// Trim/de-duplicate path patterns and normalize numeric constraints.
    pub fn validate(&mut self) {
        let mut seen = HashSet::new();
        let mut patterns = Vec::new();
        for raw in std::mem::take(&mut self.path_patterns) {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            if seen.insert(key) {
                patterns.push(trimmed.to_string());
            }
        }
        self.path_patterns = patterns;
        if let Some(min_height) = self.min_height {
            self.min_height = Some(min_height.max(1));
        }
    }
}

/// Runtime properties of the media used for profile matching.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileMatchContext {
    pub media_kind: Option<MediaKind>,
    pub path: String,
    pub height: Option<u32>,
    pub hdr: bool,
    pub network: bool,
}

/// Runtime overrides applied by a profile on top of the base configuration.
///
/// Every field is optional; `None` inherits the user's default setting.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileOverrides {
    pub hwdec: Option<HwDecMode>,
    pub deinterlace: Option<DeinterlaceMode>,
    pub tone_mapping: Option<ToneMappingMode>,
    pub deband: Option<bool>,
    pub interpolation: Option<bool>,
    pub shaders: Option<Vec<String>>,
    pub audio_normalization: Option<AudioNormalization>,
    pub eq_preset: Option<AudioEqPreset>,
    pub speed: Option<f64>,
    pub chapter_skip_mode: Option<SkipChapterMode>,
    pub subtitle_scale: Option<f32>,
    pub preferred_audio_langs: Option<String>,
    pub preferred_subtitle_langs: Option<String>,
}

impl ProfileOverrides {
    /// True when no override is specified.
    pub fn is_empty(&self) -> bool {
        self.hwdec.is_none()
            && self.deinterlace.is_none()
            && self.tone_mapping.is_none()
            && self.deband.is_none()
            && self.interpolation.is_none()
            && self.shaders.is_none()
            && self.audio_normalization.is_none()
            && self.eq_preset.is_none()
            && self.speed.is_none()
            && self.chapter_skip_mode.is_none()
            && self.subtitle_scale.is_none()
            && self.preferred_audio_langs.is_none()
            && self.preferred_subtitle_langs.is_none()
    }

    /// Clamp and sanitize all override values.
    pub fn validate(&mut self) {
        if let Some(speed) = self.speed {
            self.speed = Some(clamp_speed(speed));
        }
        if let Some(scale) = self.subtitle_scale {
            let scale = if scale.is_finite() {
                ((scale.clamp(0.5, 2.5)) * 100.0).round() / 100.0
            } else {
                1.0
            };
            self.subtitle_scale = Some(scale);
        }
        if let Some(shaders) = &mut self.shaders {
            let mut seen = HashSet::new();
            let mut out = Vec::new();
            for raw in std::mem::take(shaders) {
                let trimmed = raw.trim();
                if trimmed.is_empty() || !is_shader_path(std::path::Path::new(trimmed)) {
                    continue;
                }
                let owned = trimmed.to_string();
                if seen.insert(owned.clone()) {
                    out.push(owned);
                }
            }
            *shaders = out;
        }
        if let Some(audio) = &mut self.preferred_audio_langs {
            *audio = normalize_language_codes(audio);
        }
        if let Some(subtitle) = &mut self.preferred_subtitle_langs {
            *subtitle = normalize_language_codes(subtitle);
        }
    }
}

/// A named playback profile.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct PlaybackProfile {
    pub name: String,
    pub conditions: ProfileConditions,
    pub overrides: ProfileOverrides,
}

impl PlaybackProfile {
    /// Convenience constructor.
    pub fn new(
        name: impl Into<String>,
        conditions: ProfileConditions,
        overrides: ProfileOverrides,
    ) -> Self {
        Self {
            name: name.into(),
            conditions,
            overrides,
        }
    }

    /// Trim the name and validate conditions and overrides.
    pub fn validate(&mut self) {
        self.name = self.name.trim().to_string();
        self.conditions.validate();
        self.overrides.validate();
    }

    /// True when the profile has no auto-match conditions (manual-only).
    pub fn is_manual_only(&self) -> bool {
        self.conditions.is_manual_only()
    }

    /// Number of active conditions used for specificity scoring.
    pub fn specificity(&self) -> usize {
        self.conditions.condition_count()
    }

    /// True when this profile auto-matches `context`.
    pub fn matches(&self, context: &ProfileMatchContext) -> bool {
        self.conditions.matches(context)
    }

    /// One-click starter templates (Anime, HDR Cinema, Music). These are
    /// exposed to the UI and are never inserted into existing configurations
    /// automatically.
    pub fn starter_templates() -> Vec<PlaybackProfile> {
        starter_templates()
    }
}

/// Highest-specificity matching profile; ties are resolved by configuration
/// order (the earliest profile wins). Manual-only profiles never match.
pub fn best_matching_profile<'a>(
    profiles: &'a [PlaybackProfile],
    context: &ProfileMatchContext,
) -> Option<&'a PlaybackProfile> {
    best_matching_profile_index(profiles, context).map(|index| &profiles[index])
}

/// Index of the highest-specificity matching profile.
pub fn best_matching_profile_index(
    profiles: &[PlaybackProfile],
    context: &ProfileMatchContext,
) -> Option<usize> {
    let mut best: Option<(usize, usize)> = None;
    for (index, profile) in profiles.iter().enumerate() {
        if !profile.matches(context) {
            continue;
        }
        let score = profile.specificity();
        if best.is_none_or(|(_, best_score)| score > best_score) {
            best = Some((index, score));
        }
    }
    best.map(|(index, _)| index)
}

/// Case-insensitive path matching: plain patterns match as substrings, while
/// patterns containing `*` or `?` use simple wildcard matching.
pub fn path_pattern_matches(path: &str, pattern: &str) -> bool {
    let pattern = pattern.trim().to_lowercase();
    if pattern.is_empty() {
        return false;
    }
    let path = path.to_lowercase();
    if pattern.contains(['*', '?']) {
        wildcard_match(
            &pattern.chars().collect::<Vec<_>>(),
            &path.chars().collect::<Vec<_>>(),
        )
    } else {
        path.contains(&pattern)
    }
}

fn wildcard_match(pattern: &[char], text: &[char]) -> bool {
    let (mut p, mut t) = (0usize, 0usize);
    let mut star: Option<usize> = None;
    let mut star_match = 0usize;
    while t < text.len() {
        if p < pattern.len() && (pattern[p] == '?' || pattern[p] == text[t]) {
            p += 1;
            t += 1;
        } else if p < pattern.len() && pattern[p] == '*' {
            star = Some(p);
            p += 1;
            star_match = t;
        } else if let Some(star_pos) = star {
            p = star_pos + 1;
            star_match += 1;
            t = star_match;
        } else {
            return false;
        }
    }
    while p < pattern.len() && pattern[p] == '*' {
        p += 1;
    }
    p == pattern.len()
}

/// True when `source` is a network URL (non-`file://` URI).
pub fn media_source_is_network(source: &MediaSource) -> bool {
    match source {
        MediaSource::Uri(uri) => !uri.trim_start().to_ascii_lowercase().starts_with("file://"),
        _ => false,
    }
}

/// True when a libmpv `color-transfer` value describes HDR content.
pub fn color_transfer_is_hdr(transfer: &str) -> bool {
    let lower = transfer.trim().to_ascii_lowercase();
    matches!(lower.as_str(), "pq" | "hlg" | "smpte2084" | "arib-std-b67")
        || lower.contains("pq")
        || lower.contains("hlg")
}

/// Names of the built-in starter templates in display order.
pub const STARTER_TEMPLATE_NAMES: [&str; 3] = ["Anime", "HDR Cinema", "Music"];

/// One-click starter templates covering common playback setups. None of these
/// are forced into existing user configurations.
pub fn starter_templates() -> Vec<PlaybackProfile> {
    let mut templates = vec![
        PlaybackProfile {
            name: "Anime".to_string(),
            conditions: ProfileConditions {
                media_kind: Some(MediaKind::Video),
                path_patterns: vec![
                    "anime".to_string(),
                    "[subsplease]".to_string(),
                    "[erai-raws]".to_string(),
                    "vcb-studio".to_string(),
                    "bdmv".to_string(),
                ],
                min_height: None,
                hdr_only: false,
                network_only: false,
            },
            overrides: ProfileOverrides {
                deinterlace: Some(DeinterlaceMode::Off),
                deband: Some(true),
                interpolation: Some(false),
                preferred_audio_langs: Some("ja".to_string()),
                preferred_subtitle_langs: Some("zh,chs,en".to_string()),
                subtitle_scale: Some(1.0),
                ..ProfileOverrides::default()
            },
        },
        PlaybackProfile {
            name: "HDR Cinema".to_string(),
            conditions: ProfileConditions {
                media_kind: Some(MediaKind::Video),
                path_patterns: Vec::new(),
                min_height: Some(720),
                hdr_only: true,
                network_only: false,
            },
            overrides: ProfileOverrides {
                tone_mapping: Some(ToneMappingMode::Bt2390),
                deband: Some(true),
                interpolation: Some(false),
                preferred_audio_langs: Some("en".to_string()),
                preferred_subtitle_langs: Some("en".to_string()),
                ..ProfileOverrides::default()
            },
        },
        PlaybackProfile {
            name: "Music".to_string(),
            conditions: ProfileConditions {
                media_kind: Some(MediaKind::Audio),
                ..ProfileConditions::default()
            },
            overrides: ProfileOverrides {
                audio_normalization: Some(AudioNormalization::Dynamic),
                eq_preset: Some(AudioEqPreset::Vocal),
                deinterlace: Some(DeinterlaceMode::Off),
                shaders: Some(Vec::new()),
                preferred_subtitle_langs: Some(String::new()),
                ..ProfileOverrides::default()
            },
        },
    ];
    for profile in &mut templates {
        profile.validate();
    }
    templates
}

/// Look up a starter template by name (case-insensitive).
pub fn starter_template(name: &str) -> Option<PlaybackProfile> {
    let name = name.trim();
    starter_templates()
        .into_iter()
        .find(|profile| profile_names_equal(&profile.name, name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn context() -> ProfileMatchContext {
        ProfileMatchContext {
            media_kind: Some(MediaKind::Video),
            path: "/media/Anime/Show/S01E01.mkv".into(),
            height: Some(2160),
            hdr: true,
            network: false,
        }
    }

    #[test]
    fn empty_conditions_are_manual_only() {
        let profile = PlaybackProfile::new(
            "Manual",
            ProfileConditions::default(),
            ProfileOverrides {
                speed: Some(1.25),
                ..ProfileOverrides::default()
            },
        );
        assert!(profile.is_manual_only());
        assert!(!profile.matches(&context()));
        let profiles = vec![profile];
        assert!(best_matching_profile(&profiles, &context()).is_none());
    }

    #[test]
    fn all_non_empty_conditions_are_anded_together() {
        let conditions = ProfileConditions {
            media_kind: Some(MediaKind::Video),
            path_patterns: vec!["anime".into(), "not-present".into()],
            min_height: Some(1080),
            hdr_only: true,
            network_only: false,
        };
        assert_eq!(conditions.condition_count(), 4);
        assert!(conditions.matches(&context()));
        let mut failed = context();
        failed.height = Some(720);
        assert!(!conditions.matches(&failed));
        let mut audio = context();
        audio.media_kind = Some(MediaKind::Audio);
        assert!(!conditions.matches(&audio));
        let mut sdr = context();
        sdr.hdr = false;
        assert!(!conditions.matches(&sdr));
        let network_only = ProfileConditions {
            network_only: true,
            ..ProfileConditions::default()
        };
        assert!(!network_only.matches(&context()));
        let mut stream = context();
        stream.network = true;
        assert!(network_only.matches(&stream));
    }

    #[test]
    fn path_patterns_are_case_insensitive_and_support_wildcards() {
        let conditions = ProfileConditions {
            path_patterns: vec!["ANIME".into()],
            ..ProfileConditions::default()
        };
        assert!(conditions.matches(&context()));
        assert!(path_pattern_matches("/TV/Show[01].mkv", "show[01]"));
        assert!(path_pattern_matches("/TV/Show S01E02.mkv", "*s01e??.mkv"));
        assert!(!path_pattern_matches("/TV/Movie.mkv", "*.mkv?"));
    }

    #[test]
    fn specificity_and_config_order_break_ties() {
        let generic = PlaybackProfile::new(
            "Generic",
            ProfileConditions {
                media_kind: Some(MediaKind::Video),
                ..ProfileConditions::default()
            },
            ProfileOverrides::default(),
        );
        let specific = PlaybackProfile::new(
            "Specific",
            ProfileConditions {
                media_kind: Some(MediaKind::Video),
                hdr_only: true,
                min_height: Some(1080),
                ..ProfileConditions::default()
            },
            ProfileOverrides {
                tone_mapping: Some(ToneMappingMode::Bt2390),
                ..ProfileOverrides::default()
            },
        );
        let tie = PlaybackProfile::new(
            "Tie",
            ProfileConditions {
                media_kind: Some(MediaKind::Video),
                hdr_only: true,
                ..ProfileConditions::default()
            },
            ProfileOverrides::default(),
        );
        let profiles = vec![generic, tie, specific];
        let best = best_matching_profile(&profiles, &context()).unwrap();
        assert_eq!(best.name, "Specific");
        // Removing the 3-condition profile leaves the two 2-condition
        // profiles; the earlier config entry wins the tie.
        let tied = vec![
            PlaybackProfile::new(
                "First",
                ProfileConditions {
                    media_kind: Some(MediaKind::Video),
                    hdr_only: true,
                    ..ProfileConditions::default()
                },
                ProfileOverrides::default(),
            ),
            PlaybackProfile::new(
                "Second",
                ProfileConditions {
                    media_kind: Some(MediaKind::Video),
                    min_height: Some(1080),
                    ..ProfileConditions::default()
                },
                ProfileOverrides::default(),
            ),
        ];
        assert_eq!(
            best_matching_profile(&tied, &context()).unwrap().name,
            "First"
        );
    }

    #[test]
    fn starter_templates_cover_expected_use_cases_and_validate() {
        let templates = starter_templates();
        assert_eq!(templates.len(), STARTER_TEMPLATE_NAMES.len());
        let names: Vec<&str> = templates.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, STARTER_TEMPLATE_NAMES.to_vec());
        assert!(starter_template("hdr cinema").is_some());
        assert!(starter_template("missing").is_none());
        for template in templates {
            assert!(!template.name.trim().is_empty());
            assert!(!template.is_manual_only());
            assert!(!template.overrides.is_empty());
        }
        assert!(Config::default().profiles.is_empty());
    }

    #[test]
    fn overrides_validate_generic_eq_preset_and_clamp_values() {
        let preset = AudioEqPreset::Cinema;
        let mut overrides = ProfileOverrides {
            speed: Some(99.0),
            subtitle_scale: Some(9.0),
            eq_preset: Some(preset),
            shaders: Some(vec![
                " /a.glsl ".into(),
                "/a.glsl".into(),
                "/bad.txt".into(),
            ]),
            preferred_audio_langs: Some(" JA, zh,ja ".into()),
            preferred_subtitle_langs: Some(" ZH, chs,zh ".into()),
            ..ProfileOverrides::default()
        };
        overrides.validate();
        assert_eq!(overrides.speed, Some(4.0));
        assert_eq!(overrides.subtitle_scale, Some(2.5));
        assert_eq!(overrides.eq_preset, Some(AudioEqPreset::Cinema));
        assert_eq!(overrides.shaders, Some(vec!["/a.glsl".to_string()]));
        assert_eq!(overrides.preferred_audio_langs.as_deref(), Some("ja,zh"));
        assert_eq!(
            overrides.preferred_subtitle_langs.as_deref(),
            Some("zh,chs")
        );
    }

    #[test]
    fn media_source_and_hdr_helpers() {
        assert!(!media_source_is_network(&MediaSource::LocalPath(
            "/a.mkv".into()
        )));
        assert!(!media_source_is_network(&MediaSource::Uri(
            "file:///a.mkv".into()
        )));
        assert!(media_source_is_network(&MediaSource::Uri(
            "https://example.com/live.m3u8".into()
        )));
        assert!(color_transfer_is_hdr("PQ"));
        assert!(color_transfer_is_hdr("hlg"));
        assert!(color_transfer_is_hdr("smpte2084"));
        assert!(!color_transfer_is_hdr("bt709"));
        assert!(!color_transfer_is_hdr(""));
    }
}
