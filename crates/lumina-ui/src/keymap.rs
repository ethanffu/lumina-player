//! Keyboard shortcuts registered as GPUI actions.
//!
//! Defaults follow the desktop player conventions documented in the README
//! and can be overridden through `[keybindings]` in `config.toml`.

use std::collections::HashSet;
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
        Quit,
    ]
);

/// Key context that contains every playback-scoped binding.
pub const PLAYER_KEY_CONTEXT: &str = "LuminaPlayer";

fn intern_chord(chord: &str) -> &'static str {
    static INTERNED: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let cache = INTERNED.get_or_init(|| Mutex::new(HashSet::new()));
    let mut cache = cache
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(existing) = cache.get(chord) {
        return existing;
    }
    let leaked: &'static str = Box::leak(chord.to_string().into_boxed_str());
    cache.insert(leaked);
    leaked
}

/// Validate a key chord with [`gpui::Keystroke::parse`]. Used by the Settings
/// panel for live validation of editable shortcuts.
pub fn validate_chord(chord: &str) -> bool {
    let chord = chord.trim();
    !chord.is_empty() && Keystroke::parse(intern_chord(chord)).is_ok()
}

/// Resolve the chord configured for `action`, falling back to `default`
/// when missing or syntactically invalid. GPUI keybindings require
/// `'static` chords, so custom chords are interned once at startup.
pub fn chord_for(config: &Config, action: &str, default: &'static str) -> &'static str {
    if let Some(chord) = config.keybinding(action) {
        let chord = chord.trim();
        if !chord.is_empty() && chord != default && validate_chord(chord) {
            return intern_chord(chord);
        }
    }
    default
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
        KeyBinding::new(key("quit", "ctrl-q"), Quit, None),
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
        assert_eq!(bindings.len(), 26);
        assert_eq!(config.resolved_keybindings().len(), 26);
        assert_eq!(chord_for(&config, "open_url", "ctrl-u"), "ctrl-u");
        assert_eq!(chord_for(&config, "open_settings", "ctrl-,"), "ctrl-,");
        assert!(Keystroke::parse("ctrl-,").is_ok());
        assert!(validate_chord("ctrl-u"));
        assert!(!validate_chord("secondary-not-bound"));
        assert!(!validate_chord("   "));
    }

    #[test]
    fn playback_actions_are_scoped_to_player_context() {
        let bindings = bindings(&Config::default());
        assert_eq!(bindings.len(), 26);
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
        assert_eq!(default_actions.len(), 26);
        assert!(default_actions.contains_key("open_url"));
        assert!(default_actions.contains_key("open_settings"));
    }
}
