//! Keyboard shortcuts registered as GPUI actions.
//!
//! Defaults follow the desktop player conventions documented in the README
//! and can be overridden through `[keybindings]` in `config.toml`.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Mutex, OnceLock};

use gpui::{App, KeyBinding, Keystroke, actions};
use lumina_core::Config;

actions!(
    lumina,
    [
        TogglePlayback,
        SeekBackward,
        SeekForward,
        SeekBackwardLarge,
        SeekForwardLarge,
        VolumeUp,
        VolumeDown,
        ToggleMute,
        ToggleFullscreen,
        ExitFullscreen,
        SpeedDown,
        SpeedUp,
        SpeedReset,
        CycleSubtitle,
        CycleSecondarySubtitle,
        CycleAudio,
        SubtitleDelayDown,
        SubtitleDelayUp,
        ToggleStats,
        ToggleSidebar,
        OpenFile,
        OpenUrl,
        OpenSettings,
        NextTrack,
        PreviousTrack,
        ChapterPrev,
        ChapterNext,
        AbLoop,
        AbLoopClear,
        Screenshot,
        ScreenshotVideo,
        FrameStepForward,
        FrameStepBackward,
        AudioDelayDown,
        AudioDelayUp,
        RotateVideo,
        ToggleAlwaysOnTop,
        AddBookmark,
        ToggleBookmarks,
        ToggleLyrics,
        ToggleMiniPlayer,
        GlobalSearch,
        ToggleFavorite,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        CycleDeinterlace,
        SubtitleScaleUp,
        SubtitleScaleDown,
        ToggleSleepTimer,
        ToggleSubVisibility,
        SubSeekPrev,
        SubSeekNext,
        ToggleDeband,
        OpenMediaInfo,
        SkipChapter,
        // --- Subtitle Study Tools ---
        ToggleSentenceRepeat,
        // --- Video Crop, Export & Danmaku ---
        CycleVideoCrop,
        ToggleDanmaku,
        Quit,
        // --- Audiophile Engine ---
        LyricsOffsetDown,
        LyricsOffsetUp,
        // --- Profiles & Workflow ---
        CycleProfile,
        OpenCommandPalette,
    ]
);

/// Key context that contains every playback-scoped binding.
pub const PLAYER_KEY_CONTEXT: &str = "LuminaPlayer";

/// Maximum accepted user-entered chord length (printable ASCII characters).
pub const MAX_CHORD_LEN: usize = 64;
/// Upper bound for interned chord strings so typing invalid/partial chords in
/// Settings cannot leak unbounded memory.
pub const MAX_INTERNED_CHORDS: usize = 512;

fn is_valid_chord_format(chord: &str) -> bool {
    !chord.is_empty()
        && chord.chars().count() <= MAX_CHORD_LEN
        && chord
            .chars()
            .all(|ch| ch.is_ascii() && ch.is_ascii_graphic() && !ch.is_ascii_whitespace())
}

fn intern_chord(chord: &str) -> Option<&'static str> {
    let chord = chord.trim();
    if !is_valid_chord_format(chord) {
        return None;
    }
    static INTERNED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let cache = INTERNED.get_or_init(|| Mutex::new(HashSet::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = cache.get(chord) {
        return Some(existing);
    }
    if cache.len() >= MAX_INTERNED_CHORDS {
        return None;
    }
    let leaked: &'static str = Box::leak(chord.to_string().into_boxed_str());
    cache.insert(leaked);
    Some(leaked)
}

/// Validate a key chord with GPUI's keystroke parser. Used by the Settings
/// panel for live validation of editable shortcuts.
///
/// Validation must not intern user input: every intermediate keystroke typed
/// into the shortcut editor would otherwise permanently consume an entry in
/// the bounded static intern pool.
pub fn validate_chord(chord: &str) -> bool {
    let chord = chord.trim();
    if !is_valid_chord_format(chord) {
        return false;
    }
    // `Keystroke::parse` requires a `&'static str` in gpui 0.3, so use the
    // dynamic parser. Reject the platform-specific `secondary-` alias to keep
    // validation platform-independent, matching `Keystroke::parse`.
    if chord
        .split('-')
        .any(|part| part.eq_ignore_ascii_case("secondary"))
    {
        return false;
    }
    Keystroke::parse_with_os(chord, gpui::OperatingSystem::Linux).is_ok()
}

/// Rewrite modifier aliases accepted by the UI into GPUI's canonical spelling
/// before parsing a chord for duplicate detection.
fn rewrite_modifier_aliases(chord: &str) -> String {
    let mut out = String::with_capacity(chord.len());
    let mut rest = chord;
    while let Some(index) = rest.find('-') {
        let token = &rest[..index];
        let canonical = match token.to_ascii_lowercase().as_str() {
            "control" => "ctrl",
            "option" => "alt",
            "meta" => "super",
            _ => token,
        };
        out.push_str(canonical);
        out.push('-');
        rest = &rest[index + 1..];
    }
    out.push_str(rest);
    out
}

fn canonical_key_name(key: &str) -> &str {
    match key {
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        "pgup" => "pageup",
        "pgdn" => "pagedown",
        _ => key,
    }
}

/// Canonicalize a chord for duplicate detection using GPUI's parsed keystroke
/// representation, including common modifier and named-key aliases.
fn normalize_chord_for_duplicates(chord: &str) -> Option<String> {
    let trimmed = chord.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Preserve the existing case-insensitive grouping while still letting the
    // parser canonicalize modifier order, aliases and named keys.
    let rewritten = rewrite_modifier_aliases(&trimmed.to_ascii_lowercase());
    match Keystroke::parse_with_os(&rewritten, gpui::OperatingSystem::Linux) {
        Ok(mut parsed) => {
            parsed.key = canonical_key_name(&parsed.key).to_string();
            Some(parsed.unparse(gpui::OperatingSystem::Linux))
        }
        Err(_) => Some(rewritten),
    }
}

/// Find logical actions that share the same key chord (case-insensitive after
/// trimming and alias normalization). Returns a map from normalized chord to
/// conflicting action names.
pub fn find_duplicate_chords(bindings: &BTreeMap<String, String>) -> HashMap<String, Vec<String>> {
    let mut groups: HashMap<String, Vec<String>> = HashMap::new();
    for (action, chord) in bindings {
        let Some(normalized) = normalize_chord_for_duplicates(chord) else {
            continue;
        };
        groups.entry(normalized).or_default().push(action.clone());
    }
    groups.retain(|_, actions| actions.len() > 1);
    groups
}

/// Resolve the chord configured for `action`, falling back to `default`
/// when missing or syntactically invalid. GPUI keybindings require
/// `'static` chords, so custom chords are interned once at startup.
pub fn chord_for(config: &Config, action: &str, default: &'static str) -> &'static str {
    if let Some(chord) = config.keybinding(action) {
        let chord = chord.trim();
        if !chord.is_empty()
            && chord != default
            && validate_chord(chord)
            && let Some(interned) = intern_chord(chord)
        {
            return interned;
        }
    }
    default
}

/// Built-in default chord for a logical action, shared with the registered
/// keymap so UI hints resolve exactly like `bindings()`.
fn default_chord_for_action(action: &str) -> Option<&'static str> {
    static DEFAULTS: OnceLock<BTreeMap<String, String>> = OnceLock::new();
    DEFAULTS
        .get_or_init(lumina_core::config::default_keybindings)
        .get(action)
        .map(String::as_str)
}

/// Resolve a validated chord from an already-built keybinding map, falling
/// back to the active default for known actions when the entry is missing or
/// invalid.
pub fn resolved_chord_from_bindings(
    bindings: &BTreeMap<String, String>,
    action: &str,
) -> Option<String> {
    if let Some(chord) = bindings
        .get(action)
        .map(|chord| chord.trim())
        .filter(|chord| !chord.is_empty() && validate_chord(chord))
    {
        return Some(chord.to_string());
    }
    default_chord_for_action(action).map(str::to_string)
}

/// Resolve the validated chord currently bound to `action` for display in
/// tooltips (includes built-in defaults and user overrides).
pub fn resolved_chord_for(config: &Config, action: &str) -> Option<String> {
    if let Some(default) = default_chord_for_action(action) {
        return Some(chord_for(config, action, default).to_string());
    }
    let chord = config.keybinding(action)?.trim();
    validate_chord(chord).then(|| chord.to_string())
}

/// Resolve and format the active shortcut hint for `action`.
pub fn display_chord_for(config: &Config, action: &str) -> Option<String> {
    resolved_chord_for(config, action).map(|chord| display_chord(&chord))
}

/// Human-readable chord formatting for tooltips, e.g. `f` -> `F`,
/// `ctrl-shift-p` -> `Ctrl+Shift+P`, `ctrl--` -> `Ctrl+-`.
pub fn display_chord(chord: &str) -> String {
    let mut rest = chord.trim();
    let mut parts: Vec<String> = Vec::new();
    let modifiers = [
        ("ctrl-", "Ctrl"),
        ("control-", "Ctrl"),
        ("alt-", "Alt"),
        ("shift-", "Shift"),
        ("cmd-", "Cmd"),
        ("super-", "Super"),
        ("meta-", "Meta"),
        ("secondary-", "Ctrl"),
    ];
    loop {
        let lower = rest.to_ascii_lowercase();
        let mut matched = false;
        for (prefix, label) in modifiers {
            if lower.starts_with(prefix) {
                parts.push(label.to_string());
                rest = &rest[prefix.len()..];
                matched = true;
                break;
            }
        }
        if !matched {
            break;
        }
    }
    let lower = rest.to_ascii_lowercase();
    let key = match lower.as_str() {
        "space" => "Space".to_string(),
        "escape" | "esc" => "Esc".to_string(),
        "backspace" => "Backspace".to_string(),
        "delete" => "Delete".to_string(),
        "return" | "enter" => "Enter".to_string(),
        "tab" => "Tab".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        "pageup" => "PageUp".to_string(),
        "pagedown" => "PageDown".to_string(),
        "home" => "Home".to_string(),
        "end" => "End".to_string(),
        "insert" => "Insert".to_string(),
        other if other.chars().count() == 1 => other.to_ascii_uppercase(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                None => String::new(),
            }
        }
    };
    parts.push(key);
    parts.join("+")
}

/// Format a localized label plus its active keybinding from a pre-resolved
/// keybinding map: `"Fullscreen (F)"` / `"全屏 (F)"`.
pub fn tooltip_with_shortcut_from_bindings(
    label: &str,
    bindings: &BTreeMap<String, String>,
    action: Option<&str>,
) -> String {
    match action.and_then(|action| resolved_chord_from_bindings(bindings, action)) {
        Some(chord) => format!("{label} ({})", display_chord(&chord)),
        None => label.to_string(),
    }
}

/// Format a localized label plus its active keybinding for a hover tooltip:
/// `"Fullscreen (F)"` / `"全屏 (F)"`.
pub fn tooltip_with_shortcut(label: &str, config: &Config, action: Option<&str>) -> String {
    let resolved = config.resolved_keybindings();
    tooltip_with_shortcut_from_bindings(label, &resolved, action)
}

/// Build the full keymap from the user configuration.
pub fn bindings(config: &Config) -> Vec<KeyBinding> {
    let key = |action: &str, default: &'static str| chord_for(config, action, default);
    let player = Some(PLAYER_KEY_CONTEXT);
    vec![
        KeyBinding::new(key("play_pause", "space"), TogglePlayback, player),
        KeyBinding::new(key("seek_backward", "left"), SeekBackward, player),
        KeyBinding::new(key("seek_forward", "right"), SeekForward, player),
        KeyBinding::new(
            key("seek_backward_large", "shift-left"),
            SeekBackwardLarge,
            player,
        ),
        KeyBinding::new(
            key("seek_forward_large", "shift-right"),
            SeekForwardLarge,
            player,
        ),
        KeyBinding::new(key("volume_up", "up"), VolumeUp, player),
        KeyBinding::new(key("volume_down", "down"), VolumeDown, player),
        KeyBinding::new(key("mute", "m"), ToggleMute, player),
        KeyBinding::new(key("fullscreen", "f"), ToggleFullscreen, player),
        KeyBinding::new(key("exit_fullscreen", "escape"), ExitFullscreen, player),
        KeyBinding::new(key("speed_down", "["), SpeedDown, player),
        KeyBinding::new(key("speed_up", "]"), SpeedUp, player),
        KeyBinding::new(key("speed_reset", "backspace"), SpeedReset, player),
        KeyBinding::new(key("cycle_subtitle", "v"), CycleSubtitle, player),
        KeyBinding::new(
            key("cycle_secondary_subtitle", "shift-v"),
            CycleSecondarySubtitle,
            player,
        ),
        KeyBinding::new(key("cycle_audio", "a"), CycleAudio, player),
        KeyBinding::new(key("subtitle_delay_down", "z"), SubtitleDelayDown, player),
        KeyBinding::new(key("subtitle_delay_up", "x"), SubtitleDelayUp, player),
        KeyBinding::new(key("stats", "i"), ToggleStats, player),
        KeyBinding::new(key("toggle_sidebar", "l"), ToggleSidebar, player),
        KeyBinding::new(key("open_file", "ctrl-o"), OpenFile, player),
        KeyBinding::new(key("open_url", "ctrl-u"), OpenUrl, player),
        KeyBinding::new(key("open_settings", "ctrl-,"), OpenSettings, player),
        KeyBinding::new(key("next", "n"), NextTrack, player),
        KeyBinding::new(key("previous", "p"), PreviousTrack, player),
        KeyBinding::new(key("chapter_prev", "pageup"), ChapterPrev, player),
        KeyBinding::new(key("chapter_next", "pagedown"), ChapterNext, player),
        KeyBinding::new(key("ab_loop", "b"), AbLoop, player),
        KeyBinding::new(key("ab_loop_clear", "shift-b"), AbLoopClear, player),
        KeyBinding::new(key("screenshot", "s"), Screenshot, player),
        KeyBinding::new(key("screenshot_video", "shift-s"), ScreenshotVideo, player),
        KeyBinding::new(key("frame_step_forward", "."), FrameStepForward, player),
        KeyBinding::new(key("frame_step_backward", ","), FrameStepBackward, player),
        KeyBinding::new(key("audio_delay_down", "shift-z"), AudioDelayDown, player),
        KeyBinding::new(key("audio_delay_up", "shift-x"), AudioDelayUp, player),
        KeyBinding::new(key("rotate_video", "r"), RotateVideo, player),
        KeyBinding::new(key("toggle_always_on_top", "t"), ToggleAlwaysOnTop, player),
        KeyBinding::new(key("add_bookmark", "ctrl-d"), AddBookmark, player),
        KeyBinding::new(key("toggle_bookmarks", "k"), ToggleBookmarks, player),
        KeyBinding::new(key("toggle_lyrics", "y"), ToggleLyrics, player),
        KeyBinding::new(
            key("toggle_mini_player", "ctrl-m"),
            ToggleMiniPlayer,
            player,
        ),
        KeyBinding::new(key("global_search", "ctrl-f"), GlobalSearch, player),
        KeyBinding::new(key("toggle_favorite", "h"), ToggleFavorite, player),
        KeyBinding::new(key("zoom_in", "ctrl-="), ZoomIn, player),
        KeyBinding::new(key("zoom_out", "ctrl--"), ZoomOut, player),
        KeyBinding::new(key("zoom_reset", "ctrl-0"), ZoomReset, player),
        KeyBinding::new(key("cycle_deinterlace", "d"), CycleDeinterlace, player),
        KeyBinding::new(key("subtitle_scale_up", "shift-g"), SubtitleScaleUp, player),
        KeyBinding::new(
            key("subtitle_scale_down", "shift-f"),
            SubtitleScaleDown,
            player,
        ),
        KeyBinding::new(
            key("toggle_sleep_timer", "ctrl-t"),
            ToggleSleepTimer,
            player,
        ),
        KeyBinding::new(
            key("toggle_sub_visibility", "u"),
            ToggleSubVisibility,
            player,
        ),
        KeyBinding::new(key("sub_seek_prev", "ctrl-left"), SubSeekPrev, player),
        KeyBinding::new(key("sub_seek_next", "ctrl-right"), SubSeekNext, player),
        KeyBinding::new(key("toggle_deband", "shift-d"), ToggleDeband, player),
        KeyBinding::new(key("open_media_info", "ctrl-i"), OpenMediaInfo, player),
        KeyBinding::new(key("skip_chapter", "g"), SkipChapter, player),
        // --- Audiophile Engine ---
        KeyBinding::new(key("lyrics_offset_down", "alt-["), LyricsOffsetDown, player),
        KeyBinding::new(key("lyrics_offset_up", "alt-]"), LyricsOffsetUp, player),
        // --- Subtitle Study Tools ---
        KeyBinding::new(
            key("toggle_sentence_repeat", "alt-r"),
            ToggleSentenceRepeat,
            player,
        ),
        // --- Video Crop, Export & Danmaku ---
        KeyBinding::new(key("cycle_video_crop", "shift-c"), CycleVideoCrop, player),
        KeyBinding::new(key("toggle_danmaku", "shift-n"), ToggleDanmaku, player),
        KeyBinding::new(key("quit", "ctrl-q"), Quit, None),
        // --- Profiles & Workflow ---
        KeyBinding::new(key("cycle_profile", "ctrl-p"), CycleProfile, player),
        KeyBinding::new(
            key("open_command_palette", "ctrl-shift-p"),
            OpenCommandPalette,
            player,
        ),
    ]
}

fn is_lumina_binding(binding: &KeyBinding) -> bool {
    binding.action().name().starts_with("lumina::")
        || binding
            .predicate()
            .is_some_and(|predicate| predicate.to_string() == PLAYER_KEY_CONTEXT)
}

/// Register (or hot-reload) the keymap on the application while preserving
/// bindings owned by GPUI and gpui-component (such as text Input actions).
pub fn register(cx: &mut App, config: &Config) {
    let preserved: Vec<KeyBinding> = {
        let keymap = cx.key_bindings();
        let keymap = keymap.borrow();
        keymap
            .bindings()
            .filter(|binding| !is_lumina_binding(binding))
            .cloned()
            .collect()
    };
    cx.clear_key_bindings();
    cx.bind_keys(preserved);
    cx.bind_keys(bindings(config));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_overrides_resolve() {
        let mut config = Config::default();
        assert_eq!(chord_for(&config, "play_pause", "space"), "space");
        assert_eq!(chord_for(&config, "missing", "left"), "left");
        config.keybindings.insert("play_pause".into(), "k".into());
        assert_eq!(chord_for(&config, "play_pause", "space"), "k");
        // Invalid chords fall back to the default instead of panicking.
        // "secondary-" needs an OS to resolve and is rejected by
        // `Keystroke::parse`.
        config
            .keybindings
            .insert("play_pause".into(), "secondary-not-bound".into());
        assert_eq!(chord_for(&config, "play_pause", "space"), "space");
        config.keybindings.insert("play_pause".into(), "   ".into());
        assert_eq!(chord_for(&config, "play_pause", "space"), "space");
    }

    #[test]
    fn all_default_actions_have_bindings() {
        let config = Config::default();
        let bindings = bindings(&config);
        assert_eq!(bindings.len(), 64);
        assert_eq!(config.resolved_keybindings().len(), 64);
        assert_eq!(config.keybinding("lyrics_offset_down"), Some("alt-["));
        assert_eq!(config.keybinding("lyrics_offset_up"), Some("alt-]"));
        assert_eq!(chord_for(&config, "open_url", "ctrl-u"), "ctrl-u");
        assert_eq!(chord_for(&config, "open_settings", "ctrl-,"), "ctrl-,");
        assert_eq!(chord_for(&config, "add_bookmark", "ctrl-d"), "ctrl-d");
        assert_eq!(chord_for(&config, "toggle_bookmarks", "k"), "k");
        assert_eq!(chord_for(&config, "toggle_lyrics", "y"), "y");
        assert_eq!(chord_for(&config, "zoom_in", "ctrl-="), "ctrl-=");
        assert_eq!(chord_for(&config, "zoom_out", "ctrl--"), "ctrl--");
        assert_eq!(chord_for(&config, "zoom_reset", "ctrl-0"), "ctrl-0");
        assert_eq!(chord_for(&config, "cycle_deinterlace", "d"), "d");
        assert_eq!(
            chord_for(&config, "subtitle_scale_up", "shift-g"),
            "shift-g"
        );
        assert_eq!(
            chord_for(&config, "subtitle_scale_down", "shift-f"),
            "shift-f"
        );
        assert_eq!(chord_for(&config, "toggle_sleep_timer", "ctrl-t"), "ctrl-t");
        assert!(Keystroke::parse("ctrl-,").is_ok());
        assert!(validate_chord("ctrl-u"));
        assert!(!validate_chord("secondary-not-bound"));
        assert!(!validate_chord("   "));
    }

    fn action_short_name(action: &str) -> &'static str {
        match action {
            "play_pause" => "TogglePlayback",
            "seek_backward" => "SeekBackward",
            "seek_forward" => "SeekForward",
            "seek_backward_large" => "SeekBackwardLarge",
            "seek_forward_large" => "SeekForwardLarge",
            "volume_up" => "VolumeUp",
            "volume_down" => "VolumeDown",
            "mute" => "ToggleMute",
            "fullscreen" => "ToggleFullscreen",
            "exit_fullscreen" => "ExitFullscreen",
            "speed_down" => "SpeedDown",
            "speed_up" => "SpeedUp",
            "speed_reset" => "SpeedReset",
            "cycle_subtitle" => "CycleSubtitle",
            "cycle_secondary_subtitle" => "CycleSecondarySubtitle",
            "cycle_audio" => "CycleAudio",
            "subtitle_delay_down" => "SubtitleDelayDown",
            "subtitle_delay_up" => "SubtitleDelayUp",
            "stats" => "ToggleStats",
            "toggle_sidebar" => "ToggleSidebar",
            "open_file" => "OpenFile",
            "open_url" => "OpenUrl",
            "open_settings" => "OpenSettings",
            "next" => "NextTrack",
            "previous" => "PreviousTrack",
            "chapter_prev" => "ChapterPrev",
            "chapter_next" => "ChapterNext",
            "ab_loop" => "AbLoop",
            "ab_loop_clear" => "AbLoopClear",
            "screenshot" => "Screenshot",
            "screenshot_video" => "ScreenshotVideo",
            "frame_step_forward" => "FrameStepForward",
            "frame_step_backward" => "FrameStepBackward",
            "audio_delay_down" => "AudioDelayDown",
            "audio_delay_up" => "AudioDelayUp",
            "rotate_video" => "RotateVideo",
            "toggle_always_on_top" => "ToggleAlwaysOnTop",
            "add_bookmark" => "AddBookmark",
            "toggle_bookmarks" => "ToggleBookmarks",
            "toggle_lyrics" => "ToggleLyrics",
            "toggle_mini_player" => "ToggleMiniPlayer",
            "global_search" => "GlobalSearch",
            "toggle_favorite" => "ToggleFavorite",
            "zoom_in" => "ZoomIn",
            "zoom_out" => "ZoomOut",
            "zoom_reset" => "ZoomReset",
            "cycle_deinterlace" => "CycleDeinterlace",
            "subtitle_scale_up" => "SubtitleScaleUp",
            "subtitle_scale_down" => "SubtitleScaleDown",
            "toggle_sleep_timer" => "ToggleSleepTimer",
            "toggle_sub_visibility" => "ToggleSubVisibility",
            "sub_seek_prev" => "SubSeekPrev",
            "sub_seek_next" => "SubSeekNext",
            "toggle_deband" => "ToggleDeband",
            "open_media_info" => "OpenMediaInfo",
            "skip_chapter" => "SkipChapter",
            "lyrics_offset_down" => "LyricsOffsetDown",
            "lyrics_offset_up" => "LyricsOffsetUp",
            // --- Subtitle Study Tools ---
            "toggle_sentence_repeat" => "ToggleSentenceRepeat",
            // --- Video Crop, Export & Danmaku ---
            "cycle_video_crop" => "CycleVideoCrop",
            "toggle_danmaku" => "ToggleDanmaku",
            "quit" => "Quit",
            // --- Profiles & Workflow ---
            "cycle_profile" => "CycleProfile",
            "open_command_palette" => "OpenCommandPalette",
            other => panic!("missing action short-name mapping for {other}"),
        }
    }

    #[test]
    fn all_default_chords_parse_and_match_config_and_action_labels() {
        let config = Config::default();
        let resolved = config.resolved_keybindings();
        let bindings = bindings(&config);
        assert_eq!(bindings.len(), 64);
        assert_eq!(resolved.len(), 64);

        let labels = crate::modals::ACTION_LABELS
            .iter()
            .map(|(action, _)| *action)
            .collect::<std::collections::BTreeSet<_>>();
        let config_actions = resolved
            .keys()
            .map(String::as_str)
            .collect::<std::collections::BTreeSet<_>>();
        assert_eq!(labels, config_actions);

        let mut seen_bindings = std::collections::BTreeSet::new();
        for (action, chord) in &resolved {
            assert!(
                Keystroke::parse(intern_chord(chord).unwrap()).is_ok(),
                "config chord for {action} should parse: {chord}"
            );
            let expected_chord = Keystroke::parse(intern_chord(chord).unwrap()).unwrap();
            let short_name = action_short_name(action);
            let binding = bindings
                .iter()
                .find(|binding| binding.action().name().rsplit("::").next() == Some(short_name))
                .unwrap_or_else(|| panic!("missing binding for {action} ({short_name})"));
            assert_eq!(binding.keystrokes().len(), 1, "{action}");
            assert_eq!(binding.keystrokes()[0].inner(), &expected_chord, "{action}");
            assert_eq!(
                chord_for(&config, action, intern_chord(chord).unwrap()),
                intern_chord(chord).unwrap(),
                "{action}"
            );
            seen_bindings.insert(short_name);
        }
        assert_eq!(seen_bindings.len(), 64);
    }

    #[test]
    fn playback_actions_are_scoped_to_player_context() {
        let bindings = bindings(&Config::default());
        assert_eq!(bindings.len(), 64);
        let mut names = Vec::new();
        for binding in &bindings {
            let name = binding.action().name();
            let short_name = name.rsplit("::").next().unwrap_or(name);
            names.push(short_name);
            match binding.predicate() {
                Some(predicate) => {
                    assert_eq!(predicate.to_string(), "LuminaPlayer", "{name}");
                }
                None => {
                    assert_eq!(short_name, "Quit", "only Quit is global, got {name}");
                }
            }
        }
        assert_eq!(names.iter().filter(|name| **name == "Quit").count(), 1);
        assert!(names.contains(&"OpenUrl"));
        assert!(names.contains(&"OpenSettings"));
        let default_actions = Config::default().resolved_keybindings();
        assert_eq!(default_actions.len(), 64);
        assert!(default_actions.contains_key("open_url"));
        assert!(default_actions.contains_key("open_settings"));
        assert!(default_actions.contains_key("add_bookmark"));
        assert!(default_actions.contains_key("toggle_bookmarks"));
        assert!(default_actions.contains_key("toggle_lyrics"));
        assert!(default_actions.contains_key("toggle_mini_player"));
        assert!(default_actions.contains_key("global_search"));
        assert!(default_actions.contains_key("toggle_favorite"));
        assert!(default_actions.contains_key("zoom_in"));
        assert!(default_actions.contains_key("zoom_out"));
        assert!(default_actions.contains_key("zoom_reset"));
        assert!(default_actions.contains_key("cycle_deinterlace"));
        assert!(default_actions.contains_key("subtitle_scale_up"));
        assert!(default_actions.contains_key("subtitle_scale_down"));
        assert!(default_actions.contains_key("toggle_sleep_timer"));
        assert!(names.contains(&"ToggleMiniPlayer"));
        assert!(names.contains(&"GlobalSearch"));
        assert!(names.contains(&"ToggleFavorite"));
        assert!(names.contains(&"ZoomIn"));
        assert!(names.contains(&"ZoomOut"));
        assert!(names.contains(&"ZoomReset"));
        assert!(names.contains(&"CycleDeinterlace"));
        assert!(names.contains(&"SubtitleScaleUp"));
        assert!(names.contains(&"SubtitleScaleDown"));
        assert!(names.contains(&"ToggleSleepTimer"));
        // --- Video Crop, Export & Danmaku ---
        assert!(names.contains(&"CycleVideoCrop"));
        assert!(names.contains(&"ToggleDanmaku"));
    }
    #[test]
    fn chord_validation_rejects_garbage_and_bounds_length() {
        assert!(validate_chord("ctrl-u"));
        assert!(validate_chord("shift-d"));
        assert!(validate_chord("ctrl-left"));
        assert!(validate_chord("space"));
        assert!(!validate_chord(""));
        assert!(!validate_chord("   "));
        assert!(!validate_chord("ctrl u"));
        assert!(!validate_chord("ctrl-é"));
        assert!(!validate_chord("bad\u{0007}"));
        assert!(!validate_chord(&"a".repeat(MAX_CHORD_LEN + 1)));
        assert!(!validate_chord(&"ctrl-".repeat(20)));
        assert!(validate_chord(&"a".repeat(MAX_CHORD_LEN)));
        let cap = MAX_INTERNED_CHORDS;
        assert!((64..=1024).contains(&cap));
    }

    #[test]
    fn repeated_invalid_validation_does_not_exhaust_intern_pool() {
        for index in 0..600 {
            let invalid = format!("ctrl-x-{index}");
            assert!(!validate_chord(&invalid), "{invalid} should be rejected");
        }
        let mut config = Config::default();
        config
            .keybindings
            .insert("play_pause".into(), "ctrl-alt-k".into());
        assert_eq!(chord_for(&config, "play_pause", "space"), "ctrl-alt-k");
        assert!(validate_chord("ctrl-alt-k"));
    }

    #[test]
    fn duplicate_chords_are_reported_case_insensitively() {
        let mut bindings = BTreeMap::new();
        bindings.insert("play_pause".to_string(), "i".to_string());
        bindings.insert("stats".to_string(), " I ".to_string());
        bindings.insert("mute".to_string(), "m".to_string());
        bindings.insert("empty".to_string(), "  ".to_string());
        let duplicates = find_duplicate_chords(&bindings);
        assert_eq!(duplicates.len(), 1);
        assert_eq!(
            duplicates.get("i").unwrap(),
            &vec!["play_pause".to_string(), "stats".to_string()]
        );
        assert!(find_duplicate_chords(&Config::default().resolved_keybindings()).is_empty());
    }

    #[test]
    fn duplicate_chords_resolve_modifier_and_key_aliases() {
        let mut bindings = BTreeMap::new();
        bindings.insert("play_pause".to_string(), "ctrl-k".to_string());
        bindings.insert("stats".to_string(), "control-k".to_string());
        bindings.insert("mute".to_string(), "esc".to_string());
        bindings.insert("fullscreen".to_string(), "escape".to_string());
        bindings.insert("open_file".to_string(), "return".to_string());
        bindings.insert("open_url".to_string(), "enter".to_string());
        bindings.insert("next".to_string(), "n".to_string());
        bindings.insert("previous".to_string(), "p".to_string());
        let duplicates = find_duplicate_chords(&bindings);
        assert_eq!(duplicates.len(), 3);
        assert_eq!(
            duplicates.get("ctrl-k").unwrap(),
            &vec!["play_pause".to_string(), "stats".to_string()]
        );
        assert_eq!(
            duplicates.get("escape").unwrap(),
            &vec!["fullscreen".to_string(), "mute".to_string()]
        );
        assert_eq!(
            duplicates.get("enter").unwrap(),
            &vec!["open_file".to_string(), "open_url".to_string()]
        );
    }

    // --- Profiles & Workflow ---
    #[test]
    fn tooltip_chords_format_and_follow_config_overrides() {
        let mut config = Config::default();
        assert_eq!(display_chord("f"), "F");
        assert_eq!(display_chord("ctrl-shift-p"), "Ctrl+Shift+P");
        assert_eq!(display_chord("ctrl--"), "Ctrl+-");
        assert_eq!(display_chord("ctrl-,"), "Ctrl+,");
        assert_eq!(display_chord("shift-v"), "Shift+V");
        assert_eq!(display_chord("pageup"), "PageUp");
        assert_eq!(
            resolved_chord_for(&config, "fullscreen").as_deref(),
            Some("f")
        );
        assert_eq!(
            tooltip_with_shortcut("Fullscreen", &config, Some("fullscreen")),
            "Fullscreen (F)"
        );
        assert_eq!(
            tooltip_with_shortcut("全屏", &config, Some("fullscreen")),
            "全屏 (F)"
        );
        config.keybindings.insert("fullscreen".into(), "k".into());
        assert_eq!(
            tooltip_with_shortcut("Fullscreen", &config, Some("fullscreen")),
            "Fullscreen (K)"
        );
        config
            .keybindings
            .insert("fullscreen".into(), "bad chord".into());
        assert_eq!(
            resolved_chord_for(&config, "fullscreen").as_deref(),
            Some("f")
        );
        assert_eq!(
            tooltip_with_shortcut("Fullscreen", &config, Some("fullscreen")),
            "Fullscreen (F)"
        );
        config.keybindings.insert("fullscreen".into(), "  ".into());
        assert_eq!(
            tooltip_with_shortcut("Fullscreen", &config, Some("fullscreen")),
            "Fullscreen (F)"
        );
        assert_eq!(tooltip_with_shortcut("Minimize", &config, None), "Minimize");
    }

    #[test]
    fn shortcut_hints_follow_validated_config_chords_and_formatting() {
        let mut config = Config::default();
        assert_eq!(
            display_chord_for(&config, "open_command_palette").as_deref(),
            Some("Ctrl+Shift+P")
        );
        assert_eq!(
            display_chord_for(&config, "skip_chapter").as_deref(),
            Some("G")
        );
        assert_eq!(
            display_chord_for(&config, "add_bookmark").as_deref(),
            Some("Ctrl+D")
        );
        assert_eq!(
            display_chord_for(&config, "cycle_profile").as_deref(),
            Some("Ctrl+P")
        );

        config
            .keybindings
            .insert("open_command_palette".into(), "ctrl-alt-k".into());
        config
            .keybindings
            .insert("skip_chapter".into(), "ctrl-g".into());
        assert_eq!(
            display_chord_for(&config, "open_command_palette").as_deref(),
            Some("Ctrl+Alt+K")
        );
        assert_eq!(
            display_chord_for(&config, "skip_chapter").as_deref(),
            Some("Ctrl+G")
        );
        // Hints must match the keymap binding resolved by `bindings()`.
        let binding_chord = chord_for(&config, "open_command_palette", "ctrl-shift-p");
        assert_eq!(
            display_chord_for(&config, "open_command_palette").as_deref(),
            Some(display_chord(binding_chord).as_str())
        );

        config
            .keybindings
            .insert("open_command_palette".into(), "bad chord".into());
        config
            .keybindings
            .insert("skip_chapter".into(), "   ".into());
        config
            .keybindings
            .insert("add_bookmark".into(), "ctrl-a-b".into());
        assert_eq!(
            display_chord_for(&config, "open_command_palette").as_deref(),
            Some("Ctrl+Shift+P")
        );
        assert_eq!(
            display_chord_for(&config, "skip_chapter").as_deref(),
            Some("G")
        );
        assert_eq!(
            display_chord_for(&config, "add_bookmark").as_deref(),
            Some("Ctrl+D")
        );
    }

    #[test]
    fn tooltip_bindings_lookup_uses_prebuilt_map() {
        let config = Config::default();
        let bindings = config.resolved_keybindings();
        assert_eq!(
            resolved_chord_from_bindings(&bindings, "fullscreen").as_deref(),
            Some("f")
        );
        assert_eq!(
            tooltip_with_shortcut_from_bindings("Fullscreen", &bindings, Some("fullscreen")),
            "Fullscreen (F)"
        );
        assert_eq!(
            tooltip_with_shortcut_from_bindings("全屏", &bindings, Some("fullscreen")),
            "全屏 (F)"
        );
        assert_eq!(
            tooltip_with_shortcut_from_bindings("Minimize", &bindings, None),
            "Minimize"
        );
    }

    #[test]
    fn profiles_and_command_palette_shortcuts_are_registered() {
        let config = Config::default();
        let bindings = bindings(&config);
        let cycle = bindings
            .iter()
            .find(|binding| binding.action().name().ends_with("::CycleProfile"))
            .expect("cycle_profile binding");
        assert_eq!(
            cycle.keystrokes()[0].inner(),
            &Keystroke::parse("ctrl-p").unwrap()
        );
        assert_eq!(cycle.predicate().unwrap().to_string(), PLAYER_KEY_CONTEXT);
        let palette = bindings
            .iter()
            .find(|binding| binding.action().name().ends_with("::OpenCommandPalette"))
            .expect("open_command_palette binding");
        assert_eq!(
            palette.keystrokes()[0].inner(),
            &Keystroke::parse("ctrl-shift-p").unwrap()
        );
        assert_eq!(palette.predicate().unwrap().to_string(), PLAYER_KEY_CONTEXT);
        assert_eq!(config.keybinding("cycle_profile"), Some("ctrl-p"));
        assert_eq!(
            config.keybinding("open_command_palette"),
            Some("ctrl-shift-p")
        );
    }
}
