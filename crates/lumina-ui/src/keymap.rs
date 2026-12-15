//! Keyboard shortcuts registered as GPUI actions.
//!
//! Defaults follow the desktop player conventions documented in the README
//! and can be overridden through `[keybindings]` in `config.toml`.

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
        NextTrack,
        PreviousTrack,
        Quit,
    ]
);

/// Resolve the chord configured for `action`, falling back to `default`
/// when missing or syntactically invalid. GPUI keybindings require
/// `'static` chords, so custom chords are interned once at startup.
pub fn chord_for(config: &Config, action: &str, default: &'static str) -> &'static str {
    if let Some(chord) = config.keybinding(action) {
        let chord = chord.trim();
        if !chord.is_empty() && chord != default {
            let leaked: &'static str = Box::leak(chord.to_string().into_boxed_str());
            if Keystroke::parse(leaked).is_ok() {
                return leaked;
            }
        }
    }
    default
}

/// Build the full keymap from the user configuration.
pub fn bindings(config: &Config) -> Vec<KeyBinding> {
    let key = |action: &str, default: &'static str| chord_for(config, action, default);
    vec![
        KeyBinding::new(key("play_pause", "space"), TogglePlayback, None),
        KeyBinding::new(key("seek_backward", "left"), SeekBackward, None),
        KeyBinding::new(key("seek_forward", "right"), SeekForward, None),
        KeyBinding::new(
            key("seek_backward_large", "shift-left"),
            SeekBackwardLarge,
            None,
        ),
        KeyBinding::new(
            key("seek_forward_large", "shift-right"),
            SeekForwardLarge,
            None,
        ),
        KeyBinding::new(key("volume_up", "up"), VolumeUp, None),
        KeyBinding::new(key("volume_down", "down"), VolumeDown, None),
        KeyBinding::new(key("mute", "m"), ToggleMute, None),
        KeyBinding::new(key("fullscreen", "f"), ToggleFullscreen, None),
        KeyBinding::new(key("exit_fullscreen", "escape"), ExitFullscreen, None),
        KeyBinding::new(key("speed_down", "["), SpeedDown, None),
        KeyBinding::new(key("speed_up", "]"), SpeedUp, None),
        KeyBinding::new(key("speed_reset", "backspace"), SpeedReset, None),
        KeyBinding::new(key("cycle_subtitle", "v"), CycleSubtitle, None),
        KeyBinding::new(
            key("cycle_secondary_subtitle", "shift-v"),
            CycleSecondarySubtitle,
            None,
        ),
        KeyBinding::new(key("cycle_audio", "a"), CycleAudio, None),
        KeyBinding::new(key("subtitle_delay_down", "z"), SubtitleDelayDown, None),
        KeyBinding::new(key("subtitle_delay_up", "x"), SubtitleDelayUp, None),
        KeyBinding::new(key("stats", "i"), ToggleStats, None),
        KeyBinding::new(key("toggle_sidebar", "l"), ToggleSidebar, None),
        KeyBinding::new(key("open_file", "ctrl-o"), OpenFile, None),
        KeyBinding::new(key("next", "n"), NextTrack, None),
        KeyBinding::new(key("previous", "p"), PreviousTrack, None),
        KeyBinding::new(key("quit", "ctrl-q"), Quit, None),
    ]
}

/// Register the keymap on the application.
pub fn register(cx: &mut App, config: &Config) {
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
        let bindings = bindings(&Config::default());
        assert_eq!(bindings.len(), 24);
    }
}
