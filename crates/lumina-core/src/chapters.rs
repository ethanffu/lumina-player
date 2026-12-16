//! Smart chapter skipping: intro/outro classification and configuration.
//!
//! Pure Rust helpers shared by the state machine, controller and UI. The
//! classifier recognizes common intro/outro chapter titles in English and
//! Chinese while avoiding false positives for short ASCII markers such as
//! `op` and `ed` inside ordinary words (`Stop`, `Red`, `Opened`).

use serde::{Deserialize, Serialize};

/// Default chapter title patterns treated as an intro.
pub const DEFAULT_INTRO_PATTERNS: &[&str] = &[
    "op",
    "opening",
    "intro",
    "prologue",
    "片头",
    "片头曲",
    "主题曲",
];

/// Default chapter title patterns treated as an outro.
pub const DEFAULT_OUTRO_PATTERNS: &[&str] = &[
    "ed",
    "ending",
    "outro",
    "credits",
    "preview",
    "next episode",
    "片尾",
    "片尾曲",
    "下集预告",
];

/// Behavior when a matching intro/outro chapter is entered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipChapterMode {
    /// Never classify or skip chapters.
    Off,
    /// Show a non-intrusive skip prompt without seeking automatically.
    #[default]
    Prompt,
    /// Automatically skip matching chapters once per loaded file.
    AutoSkip,
}

impl SkipChapterMode {
    pub const ALL: [Self; 3] = [Self::Off, Self::Prompt, Self::AutoSkip];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Prompt => "prompt",
            Self::AutoSkip => "auto_skip",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Prompt => "Prompt",
            Self::AutoSkip => "Auto-Skip",
        }
    }
}

impl std::fmt::Display for SkipChapterMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Which kind of skippable chapter was matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ChapterSkipKind {
    Intro,
    Outro,
}

impl ChapterSkipKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Intro => "Intro",
            Self::Outro => "Outro",
        }
    }
}

/// Chapter skipping configuration stored under `[chapter_skip]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ChapterSkipConfig {
    pub mode: SkipChapterMode,
    pub intro_patterns: Vec<String>,
    pub outro_patterns: Vec<String>,
}

impl Default for ChapterSkipConfig {
    fn default() -> Self {
        Self {
            mode: SkipChapterMode::Prompt,
            intro_patterns: DEFAULT_INTRO_PATTERNS
                .iter()
                .map(|pattern| (*pattern).to_string())
                .collect(),
            outro_patterns: DEFAULT_OUTRO_PATTERNS
                .iter()
                .map(|pattern| (*pattern).to_string())
                .collect(),
        }
    }
}

impl ChapterSkipConfig {
    /// Trim, drop empty entries and deduplicate patterns (case-insensitive).
    pub fn validate(&mut self) {
        self.intro_patterns = sanitize_patterns(std::mem::take(&mut self.intro_patterns));
        self.outro_patterns = sanitize_patterns(std::mem::take(&mut self.outro_patterns));
    }
}

fn sanitize_patterns(patterns: Vec<String>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for raw in patterns {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.to_lowercase();
        if seen.insert(key) {
            out.push(trimmed.to_string());
        }
    }
    out
}

/// Currently presented skip prompt for the active chapter.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ActiveSkipPrompt {
    pub chapter_index: usize,
    pub kind: ChapterSkipKind,
    pub chapter_title: String,
    /// Start of the next chapter, or `None` when this is the final chapter.
    pub target_secs: Option<f64>,
}

fn is_word_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || ch == '_'
}

fn matches_short_ascii_pattern(title_lower: &str, pattern: &str) -> bool {
    let mut search_from = 0usize;
    while let Some(offset) = title_lower[search_from..].find(pattern) {
        let start = search_from + offset;
        let end = start + pattern.len();
        let before_ok = title_lower[..start]
            .chars()
            .next_back()
            .is_none_or(|ch| !is_word_char(ch));
        if before_ok && short_suffix_boundary(&title_lower[end..]) {
            return true;
        }
        let next = start + pattern.len().max(1);
        if next <= search_from {
            break;
        }
        search_from = next;
    }
    false
}

fn short_suffix_boundary(rest: &str) -> bool {
    let mut chars = rest.chars().peekable();
    match chars.peek().copied() {
        None => true,
        Some(ch) if ch.is_ascii_digit() => {
            for ch in chars.by_ref() {
                if !ch.is_ascii_digit() {
                    return !is_word_char(ch);
                }
            }
            true
        }
        Some(ch) => !is_word_char(ch),
    }
}

/// Classify a chapter title as an intro or outro according to `config`.
///
/// Matching is case-insensitive. Short ASCII patterns (`len <= 3`, such as
/// `op` and `ed`) enforce word boundaries and permit an optional trailing
/// number (`OP1`, `ED 2`), so `Stop`, `Red`, `Opened` and `Credit` do not
/// match. Multi-character phrases and CJK patterns match as substrings.
pub fn classify_chapter(title: &str, config: &ChapterSkipConfig) -> Option<ChapterSkipKind> {
    let title_lower = title.trim().to_lowercase();
    if title_lower.is_empty() {
        return None;
    }
    for (kind, patterns) in [
        (ChapterSkipKind::Intro, &config.intro_patterns),
        (ChapterSkipKind::Outro, &config.outro_patterns),
    ] {
        for raw_pattern in patterns {
            let pattern = raw_pattern.trim().to_lowercase();
            if pattern.is_empty() {
                continue;
            }
            let matched = if pattern.is_ascii() && pattern.chars().count() <= 3 {
                matches_short_ascii_pattern(&title_lower, &pattern)
            } else {
                title_lower.contains(&pattern)
            };
            if matched {
                return Some(kind);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> ChapterSkipConfig {
        ChapterSkipConfig::default()
    }

    #[test]
    fn defaults_match_expected_patterns() {
        let config = ChapterSkipConfig::default();
        assert_eq!(config.mode, SkipChapterMode::Prompt);
        assert_eq!(
            config.intro_patterns,
            DEFAULT_INTRO_PATTERNS
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
        );
        assert_eq!(
            config.outro_patterns,
            DEFAULT_OUTRO_PATTERNS
                .iter()
                .map(|p| p.to_string())
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn english_intro_and_outro_titles_match() {
        let cfg = config();
        for title in [
            "OP",
            "OP1",
            "Opening",
            "Opening Credits",
            "INTRO",
            "Prologue",
        ] {
            assert_eq!(
                classify_chapter(title, &cfg),
                Some(ChapterSkipKind::Intro),
                "{title}"
            );
        }
        for title in [
            "ED",
            "ED 2",
            "ED2",
            "Ending",
            "Outro",
            "End Credits",
            "Next Episode Preview",
        ] {
            assert_eq!(
                classify_chapter(title, &cfg),
                Some(ChapterSkipKind::Outro),
                "{title}"
            );
        }
    }

    #[test]
    fn cjk_titles_match_as_substrings() {
        let cfg = config();
        assert_eq!(
            classify_chapter("片头曲", &cfg),
            Some(ChapterSkipKind::Intro)
        );
        assert_eq!(
            classify_chapter("第1话 主题曲 - 某歌", &cfg),
            Some(ChapterSkipKind::Intro)
        );
        assert_eq!(
            classify_chapter("片尾曲", &cfg),
            Some(ChapterSkipKind::Outro)
        );
        assert_eq!(
            classify_chapter("下集预告", &cfg),
            Some(ChapterSkipKind::Outro)
        );
    }

    #[test]
    fn short_ascii_patterns_respect_word_boundaries() {
        let cfg = config();
        for title in [
            "Stop",
            "Red",
            "Opened",
            "Credit",
            "Editor",
            "Operation",
            "Open House",
        ] {
            assert_eq!(classify_chapter(title, &cfg), None, "{title}");
        }
        assert_eq!(classify_chapter("OP", &cfg), Some(ChapterSkipKind::Intro));
        assert_eq!(
            classify_chapter("episode OP1", &cfg),
            Some(ChapterSkipKind::Intro)
        );
        assert_eq!(classify_chapter("ED 2", &cfg), Some(ChapterSkipKind::Outro));
        assert_eq!(
            classify_chapter("Episode ED2", &cfg),
            Some(ChapterSkipKind::Outro)
        );
    }

    #[test]
    fn case_insensitive_and_custom_patterns() {
        let mut cfg = config();
        cfg.intro_patterns = vec!["  Cold Open  ".into(), "cold open".into(), "".into()];
        cfg.outro_patterns = vec!["ROLL CREDITS".into()];
        cfg.validate();
        assert_eq!(cfg.intro_patterns, vec!["Cold Open".to_string()]);
        assert_eq!(
            classify_chapter("The COLD OPEN", &cfg),
            Some(ChapterSkipKind::Intro)
        );
        assert_eq!(
            classify_chapter("final roll credits", &cfg),
            Some(ChapterSkipKind::Outro)
        );
    }

    #[test]
    fn empty_title_or_disabled_patterns_do_not_match() {
        let mut cfg = config();
        cfg.intro_patterns.clear();
        cfg.outro_patterns.clear();
        assert_eq!(classify_chapter("", &cfg), None);
        assert_eq!(classify_chapter("Opening", &cfg), None);
    }
    #[test]
    fn cjk_adjacent_short_ascii_patterns_match() {
        let cfg = config();
        for title in ["第1话OP", "OP曲", "第1话 OP", "op1"] {
            assert_eq!(
                classify_chapter(title, &cfg),
                Some(ChapterSkipKind::Intro),
                "{title}"
            );
        }
        for title in ["第1话ED", "ED曲", "ed 2"] {
            assert_eq!(
                classify_chapter(title, &cfg),
                Some(ChapterSkipKind::Outro),
                "{title}"
            );
        }
        for title in ["Stop", "Red", "Opened", "Editor"] {
            assert_eq!(classify_chapter(title, &cfg), None, "{title}");
        }
    }
}
