//! Pure menu bar (`NSStatusItem`) model and command mapping for macOS.
//!
//! This module is self-contained (Rust `std` only, no platform FFI) so it can
//! be unit-tested on Linux/Windows. The macOS-only adapter in
//! `super::menu_bar_native` builds an `NSStatusItem` + `NSMenu` from
//! [`MenuBarState`] and delivers the mapped [`MenuCommand`] values as shared
//! `PlatformCommand` variants.
//!
//! The state mirrors the shared `TrayUpdate`/`TrayLabels` contract used by the
//! Linux and Windows tray implementations: window visibility selects Show/Hide,
//! playback state selects Play/Pause, and tooltip fields are derived from the
//! active track metadata with localized fallback labels.

/// Stable menu item tags (mirroring the Linux/Windows tray menu ids).
pub const MENU_ID_SHOW_HIDE: isize = 1;
pub const MENU_ID_PLAY_PAUSE: isize = 2;
pub const MENU_ID_NEXT: isize = 3;
pub const MENU_ID_PREVIOUS: isize = 4;
pub const MENU_ID_QUIT: isize = 5;

/// System symbol used while playing; rendered as a template menu bar image.
pub const STATUS_SYMBOL_PLAYING: &str = "play.circle.fill";
/// System symbol used while paused/stopped; rendered as a template menu bar image.
pub const STATUS_SYMBOL_IDLE: &str = "music.note";

/// Localized labels for the menu bar menu, dynamic actions and tooltip.
///
/// Mirrors the shared `crate::TrayLabels` defaults while remaining std-only so
/// this module can be tested on every host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuLabels {
    pub show: String,
    pub hide: String,
    pub play: String,
    pub pause: String,
    pub next: String,
    pub previous: String,
    pub quit: String,
    pub tooltip_title: String,
    pub tooltip_description: String,
}

impl Default for MenuLabels {
    fn default() -> Self {
        Self {
            show: "Show".to_string(),
            hide: "Hide".to_string(),
            play: "Play".to_string(),
            pause: "Pause".to_string(),
            next: "Next".to_string(),
            previous: "Previous".to_string(),
            quit: "Quit".to_string(),
            tooltip_title: "Lumina Player".to_string(),
            tooltip_description: "Media player".to_string(),
        }
    }
}

/// Dynamic menu bar state pushed from the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuBarState {
    /// Whether the main window is currently visible.
    pub visible: bool,
    /// Whether playback is currently playing.
    pub playing: bool,
    pub tooltip_title: String,
    pub tooltip_description: String,
    pub labels: MenuLabels,
}

impl Default for MenuBarState {
    fn default() -> Self {
        let labels = MenuLabels::default();
        Self {
            visible: true,
            playing: false,
            tooltip_title: labels.tooltip_title.clone(),
            tooltip_description: labels.tooltip_description.clone(),
            labels,
        }
    }
}

/// Actions offered by the menu bar status item menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuBarAction {
    ShowHide,
    PlayPause,
    Next,
    Previous,
    Quit,
}

impl MenuBarAction {
    /// Menu item tag for this action.
    pub const fn menu_id(self) -> isize {
        match self {
            Self::ShowHide => MENU_ID_SHOW_HIDE,
            Self::PlayPause => MENU_ID_PLAY_PAUSE,
            Self::Next => MENU_ID_NEXT,
            Self::Previous => MENU_ID_PREVIOUS,
            Self::Quit => MENU_ID_QUIT,
        }
    }

    /// Platform-neutral command routed to the UI when this action is chosen.
    pub const fn menu_command(self) -> MenuCommand {
        match self {
            Self::ShowHide => MenuCommand::ToggleWindow,
            Self::PlayPause => MenuCommand::TogglePlayPause,
            Self::Next => MenuCommand::Next,
            Self::Previous => MenuCommand::Previous,
            Self::Quit => MenuCommand::Quit,
        }
    }
}

/// Platform-neutral command emitted by a menu bar action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MenuCommand {
    ToggleWindow,
    TogglePlayPause,
    Next,
    Previous,
    Quit,
}

/// Map an `NSMenuItem` tag back to its menu bar action.
pub const fn action_for_menu_id(id: isize) -> Option<MenuBarAction> {
    match id {
        MENU_ID_SHOW_HIDE => Some(MenuBarAction::ShowHide),
        MENU_ID_PLAY_PAUSE => Some(MenuBarAction::PlayPause),
        MENU_ID_NEXT => Some(MenuBarAction::Next),
        MENU_ID_PREVIOUS => Some(MenuBarAction::Previous),
        MENU_ID_QUIT => Some(MenuBarAction::Quit),
        _ => None,
    }
}

/// One entry in the ordered status item menu model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuBarEntry {
    Action {
        action: MenuBarAction,
        label: String,
    },
    Separator,
}

/// Build the ordered menu model for a menu bar state.
///
/// The menu contains Show/Hide, Play/Pause, Next, Previous, a separator, then
/// Quit. Dynamic labels (Show vs Hide, Play vs Pause) reflect the current
/// state.
pub fn build_menu_entries(state: &MenuBarState) -> Vec<MenuBarEntry> {
    let actions = [
        MenuBarAction::ShowHide,
        MenuBarAction::PlayPause,
        MenuBarAction::Next,
        MenuBarAction::Previous,
        MenuBarAction::Quit,
    ];
    let mut entries = Vec::with_capacity(actions.len() + 1);
    for action in actions {
        if action == MenuBarAction::Quit {
            entries.push(MenuBarEntry::Separator);
        }
        entries.push(MenuBarEntry::Action {
            action,
            label: state.action_label(action).to_string(),
        });
    }
    entries
}

impl MenuBarState {
    /// Resolve the localized label for an action given playback/visibility
    /// state.
    pub fn action_label(&self, action: MenuBarAction) -> &str {
        match action {
            MenuBarAction::ShowHide => {
                if self.visible {
                    &self.labels.hide
                } else {
                    &self.labels.show
                }
            }
            MenuBarAction::PlayPause => {
                if self.playing {
                    &self.labels.pause
                } else {
                    &self.labels.play
                }
            }
            MenuBarAction::Next => &self.labels.next,
            MenuBarAction::Previous => &self.labels.previous,
            MenuBarAction::Quit => &self.labels.quit,
        }
    }
}

/// Resolve the status item tooltip title/description from track metadata using
/// the localized fallback labels when metadata is absent.
pub fn tooltip_fields(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    labels: &MenuLabels,
) -> (String, String) {
    let clean = |value: Option<&str>| {
        value
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string)
    };
    let title = title.trim();
    let resolved_title = if title.is_empty() {
        labels.tooltip_title.clone()
    } else {
        title.to_string()
    };
    let artist = clean(artist);
    let album = clean(album);
    let resolved_description = match (artist, album) {
        (Some(artist), Some(album)) => format!("{artist} · {album}"),
        (Some(artist), None) => artist,
        (None, Some(album)) => album,
        (None, None) => labels.tooltip_description.clone(),
    };
    (resolved_title, resolved_description)
}

/// Compose the single-string tooltip shown on the status item button.
pub fn format_tooltip(state: &MenuBarState) -> String {
    let title = state.tooltip_title.trim();
    let description = state.tooltip_description.trim();
    match (title.is_empty(), description.is_empty()) {
        (true, true) => String::new(),
        (false, true) => title.to_string(),
        (true, false) => description.to_string(),
        (false, false) => format!("{title}\n{description}"),
    }
}

/// Choose the template system symbol name for the status item icon.
pub const fn status_image_symbol(playing: bool) -> &'static str {
    if playing {
        STATUS_SYMBOL_PLAYING
    } else {
        STATUS_SYMBOL_IDLE
    }
}

/// Compose a [`MenuBarState`] from the shared `TrayUpdate`-style inputs.
pub fn state_from_shared(
    window_visible: bool,
    playing: bool,
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    labels: MenuLabels,
) -> MenuBarState {
    let (tooltip_title, tooltip_description) = tooltip_fields(title, artist, album, &labels);
    MenuBarState {
        visible: window_visible,
        playing,
        tooltip_title,
        tooltip_description,
        labels,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_state_exposes_window_and_playback_labels() {
        let state = MenuBarState::default();
        assert!(state.visible);
        assert!(!state.playing);
        assert_eq!(state.action_label(MenuBarAction::ShowHide), "Hide");
        assert_eq!(state.action_label(MenuBarAction::PlayPause), "Play");
        assert_eq!(state.action_label(MenuBarAction::Next), "Next");
        assert_eq!(state.action_label(MenuBarAction::Previous), "Previous");
        assert_eq!(state.action_label(MenuBarAction::Quit), "Quit");

        let hidden = MenuBarState {
            visible: false,
            playing: true,
            ..MenuBarState::default()
        };
        assert_eq!(hidden.action_label(MenuBarAction::ShowHide), "Show");
        assert_eq!(hidden.action_label(MenuBarAction::PlayPause), "Pause");
    }

    #[test]
    fn menu_model_is_ordered_with_separator_before_quit() {
        let state = MenuBarState {
            visible: false,
            playing: true,
            ..MenuBarState::default()
        };
        let entries = build_menu_entries(&state);
        assert_eq!(entries.len(), 6);
        assert_eq!(
            entries[0],
            MenuBarEntry::Action {
                action: MenuBarAction::ShowHide,
                label: "Show".to_string(),
            }
        );
        assert_eq!(
            entries[1],
            MenuBarEntry::Action {
                action: MenuBarAction::PlayPause,
                label: "Pause".to_string(),
            }
        );
        assert_eq!(
            entries[2],
            MenuBarEntry::Action {
                action: MenuBarAction::Next,
                label: "Next".to_string(),
            }
        );
        assert_eq!(
            entries[3],
            MenuBarEntry::Action {
                action: MenuBarAction::Previous,
                label: "Previous".to_string(),
            }
        );
        assert_eq!(entries[4], MenuBarEntry::Separator);
        assert_eq!(
            entries[5],
            MenuBarEntry::Action {
                action: MenuBarAction::Quit,
                label: "Quit".to_string(),
            }
        );
    }

    #[test]
    fn localized_labels_flow_into_menu_entries_and_tooltips() {
        let labels = MenuLabels {
            show: "显示".to_string(),
            hide: "隐藏".to_string(),
            play: "播放".to_string(),
            pause: "暂停".to_string(),
            next: "下一首".to_string(),
            previous: "上一首".to_string(),
            quit: "退出".to_string(),
            tooltip_title: "Lumina 播放器".to_string(),
            tooltip_description: "媒体播放器".to_string(),
        };
        let state = state_from_shared(false, true, "歌曲", Some("歌手"), Some("专辑"), labels);
        assert_eq!(state.tooltip_title, "歌曲");
        assert_eq!(state.tooltip_description, "歌手 · 专辑");
        assert_eq!(format_tooltip(&state), "歌曲\n歌手 · 专辑");
        assert_eq!(state.action_label(MenuBarAction::ShowHide), "显示");
        assert_eq!(state.action_label(MenuBarAction::PlayPause), "暂停");
        assert_eq!(state.action_label(MenuBarAction::Next), "下一首");
        assert_eq!(state.action_label(MenuBarAction::Previous), "上一首");
        assert_eq!(state.action_label(MenuBarAction::Quit), "退出");
    }

    #[test]
    fn tooltip_fields_fall_back_to_labels_and_trim_metadata() {
        let labels = MenuLabels::default();
        assert_eq!(
            tooltip_fields("   ", None, None, &labels),
            ("Lumina Player".to_string(), "Media player".to_string())
        );
        assert_eq!(
            tooltip_fields("  Song  ", Some(" Artist "), Some("  "), &labels),
            ("Song".to_string(), "Artist".to_string())
        );
        assert_eq!(
            tooltip_fields("Song", None, Some("Album"), &labels),
            ("Song".to_string(), "Album".to_string())
        );

        let empty = MenuBarState {
            tooltip_title: " ".to_string(),
            tooltip_description: " ".to_string(),
            ..MenuBarState::default()
        };
        assert_eq!(format_tooltip(&empty), "");
    }

    #[test]
    fn menu_ids_round_trip_and_map_to_commands() {
        let actions = [
            MenuBarAction::ShowHide,
            MenuBarAction::PlayPause,
            MenuBarAction::Next,
            MenuBarAction::Previous,
            MenuBarAction::Quit,
        ];
        for action in actions {
            assert_eq!(action_for_menu_id(action.menu_id()), Some(action));
        }
        assert_eq!(action_for_menu_id(0), None);
        assert_eq!(action_for_menu_id(99), None);
        assert_eq!(
            MenuBarAction::ShowHide.menu_command(),
            MenuCommand::ToggleWindow
        );
        assert_eq!(
            MenuBarAction::PlayPause.menu_command(),
            MenuCommand::TogglePlayPause
        );
        assert_eq!(MenuBarAction::Next.menu_command(), MenuCommand::Next);
        assert_eq!(
            MenuBarAction::Previous.menu_command(),
            MenuCommand::Previous
        );
        assert_eq!(MenuBarAction::Quit.menu_command(), MenuCommand::Quit);
    }

    #[test]
    fn status_symbol_reflects_playback_state() {
        assert_eq!(status_image_symbol(true), STATUS_SYMBOL_PLAYING);
        assert_eq!(status_image_symbol(false), STATUS_SYMBOL_IDLE);
        assert_ne!(status_image_symbol(true), status_image_symbol(false));
    }
}
