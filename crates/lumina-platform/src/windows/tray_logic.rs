//! Pure logic for the Windows system tray service.
//!
//! This module intentionally has no Win32 or crate-local dependencies so it
//! can be compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_tray_notify_logic.rs` with
//! `#[path = "../src/windows/tray_logic.rs"] mod tray_logic;`.

/// Win32 `NOTIFYICONDATAW::szTip` buffer length in UTF-16 code units,
/// including the NUL terminator.
pub const TOOLTIP_BUFFER_LEN: usize = 128;
/// Maximum number of UTF-16 code units usable for tooltip text (the buffer
/// must keep room for the terminating NUL).
pub const TOOLTIP_MAX_UTF16_UNITS: usize = TOOLTIP_BUFFER_LEN - 1;

/// Stable tray icon identifier (`NOTIFYICONDATAW::uID`).
pub const TRAY_ICON_ID: u32 = 1;
/// Callback message posted by the shell for tray mouse events (`WM_APP + 1`).
pub const WM_TRAY_CALLBACK: u32 = 0x8000 + 1;
/// Internal message posted to the tray window when new state is available
/// (`WM_APP + 2`).
pub const WM_TRAY_UPDATE: u32 = 0x8000 + 2;
/// Internal message posted to the tray window to stop its message loop
/// (`WM_APP + 3`).
pub const WM_TRAY_SHUTDOWN: u32 = 0x8000 + 3;

/// Menu action identifiers (mirroring the Linux tray menu ids).
pub const MENU_ID_SHOW_HIDE: u32 = 1;
pub const MENU_ID_PLAY_PAUSE: u32 = 2;
pub const MENU_ID_NEXT: u32 = 3;
pub const MENU_ID_PREVIOUS: u32 = 4;
pub const MENU_ID_QUIT: u32 = 5;

/// Localized labels for the tray menu, dynamic actions and tooltip.
///
/// Mirrors the shared `crate::TrayLabels` defaults while remaining std-only so
/// this module can be tested on Linux.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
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

impl Default for TrayLabels {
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

/// Dynamic Windows tray state pushed from the UI.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    /// Whether the main window is currently visible.
    pub visible: bool,
    /// Whether playback is currently playing.
    pub playing: bool,
    pub tooltip_title: String,
    pub tooltip_description: String,
    pub labels: TrayLabels,
}

impl Default for TrayState {
    fn default() -> Self {
        let labels = TrayLabels::default();
        Self {
            visible: true,
            playing: false,
            tooltip_title: labels.tooltip_title.clone(),
            tooltip_description: labels.tooltip_description.clone(),
            labels,
        }
    }
}

/// Actions offered by the tray context menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayAction {
    ShowHide,
    PlayPause,
    Next,
    Previous,
    Quit,
}

/// Platform-neutral command emitted by a tray menu action.
///
/// `tray.rs` maps these onto the shared `PlatformCommand` variants.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TrayMenuCommand {
    ToggleWindow,
    TogglePlayPause,
    Next,
    Previous,
    Quit,
}

impl TrayAction {
    /// Default English label shown in the tray menu.
    pub fn label(self) -> &'static str {
        match self {
            Self::ShowHide => "Show / Hide",
            Self::PlayPause => "Play / Pause",
            Self::Next => "Next",
            Self::Previous => "Previous",
            Self::Quit => "Quit",
        }
    }

    /// Menu command identifier for this action.
    pub fn menu_id(self) -> u32 {
        match self {
            Self::ShowHide => MENU_ID_SHOW_HIDE,
            Self::PlayPause => MENU_ID_PLAY_PAUSE,
            Self::Next => MENU_ID_NEXT,
            Self::Previous => MENU_ID_PREVIOUS,
            Self::Quit => MENU_ID_QUIT,
        }
    }

    /// Platform-neutral command routed to the UI when this action is
    /// activated.
    pub fn menu_command(self) -> TrayMenuCommand {
        match self {
            Self::ShowHide => TrayMenuCommand::ToggleWindow,
            Self::PlayPause => TrayMenuCommand::TogglePlayPause,
            Self::Next => TrayMenuCommand::Next,
            Self::Previous => TrayMenuCommand::Previous,
            Self::Quit => TrayMenuCommand::Quit,
        }
    }
}

/// Ordered tray menu entries `(menu_id, action)`.
pub fn tray_menu_entries() -> [(u32, TrayAction); 5] {
    [
        (MENU_ID_SHOW_HIDE, TrayAction::ShowHide),
        (MENU_ID_PLAY_PAUSE, TrayAction::PlayPause),
        (MENU_ID_NEXT, TrayAction::Next),
        (MENU_ID_PREVIOUS, TrayAction::Previous),
        (MENU_ID_QUIT, TrayAction::Quit),
    ]
}

/// Map a Win32 menu item id back to its tray action.
pub fn tray_action_for_menu_id(id: u32) -> Option<TrayAction> {
    tray_menu_entries()
        .into_iter()
        .find(|(menu_id, _)| *menu_id == id)
        .map(|(_, action)| action)
}

impl TrayState {
    /// Resolve the label for a tray action given playback/visibility state.
    pub fn action_label(&self, action: TrayAction) -> &str {
        match action {
            TrayAction::ShowHide => {
                if self.visible {
                    &self.labels.hide
                } else {
                    &self.labels.show
                }
            }
            TrayAction::PlayPause => {
                if self.playing {
                    &self.labels.pause
                } else {
                    &self.labels.play
                }
            }
            TrayAction::Next => &self.labels.next,
            TrayAction::Previous => &self.labels.previous,
            TrayAction::Quit => &self.labels.quit,
        }
    }
}

/// Resolve the tray tooltip title/description from track metadata using the
/// localized fallback labels when the track has no title or tags.
///
/// Mirrors the Linux `TrayDisplayMetadata::tooltip_fields` semantics.
pub fn tooltip_fields(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    labels: &TrayLabels,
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

/// Compose the single-string Win32 tooltip from the resolved title and
/// description fields.
pub fn format_tooltip(state: &TrayState) -> String {
    let title = state.tooltip_title.trim();
    let description = state.tooltip_description.trim();
    match (title.is_empty(), description.is_empty()) {
        (true, true) => String::new(),
        (false, true) => title.to_string(),
        (true, false) => description.to_string(),
        (false, false) => format!("{title}\n{description}"),
    }
}

fn wide_truncated(text: &str, max_units: usize) -> Vec<u16> {
    let mut wide = Vec::with_capacity(max_units.min(text.len()) + 1);
    for character in text.chars() {
        if character == '\0' {
            continue;
        }
        let mut encoded = [0u16; 2];
        let units = character.encode_utf16(&mut encoded);
        if wide.len() + units.len() > max_units {
            break;
        }
        wide.extend_from_slice(units);
    }
    wide.push(0);
    wide
}

/// Encode tooltip text as a NUL-terminated UTF-16 buffer bounded to the Win32
/// `szTip` 128-code-unit limit (127 characters + NUL).
pub fn truncate_tooltip_wide(text: &str) -> Vec<u16> {
    wide_truncated(text, TOOLTIP_MAX_UTF16_UNITS)
}

/// Encode a tray state's tooltip as a NUL-terminated UTF-16 `szTip` buffer.
pub fn tooltip_wide(state: &TrayState) -> Vec<u16> {
    truncate_tooltip_wide(&format_tooltip(state))
}

/// Icon operation selected from a tray state transition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayIconOperation {
    Add,
    Modify,
    Delete,
    None,
}

/// Decide the `Shell_NotifyIconW` operation for a state transition.
///
/// Visibility/playback/label changes only affect the context menu, which is
/// rebuilt when opened, so they produce `None` unless the tooltip text or
/// description changed and the icon is already present.
pub fn decide_icon_operation(
    previous: Option<&TrayState>,
    next: Option<&TrayState>,
) -> TrayIconOperation {
    match (previous, next) {
        (None, Some(_)) => TrayIconOperation::Add,
        (Some(_), None) => TrayIconOperation::Delete,
        (None, None) => TrayIconOperation::None,
        (Some(previous), Some(next)) => {
            if previous.tooltip_title != next.tooltip_title
                || previous.tooltip_description != next.tooltip_description
            {
                TrayIconOperation::Modify
            } else {
                TrayIconOperation::None
            }
        }
    }
}

/// Encode Explorer's broadcast message name `TaskbarCreated` as a
/// NUL-terminated UTF-16 string for `RegisterWindowMessageW`.
pub fn taskbar_created_message_wide() -> Vec<u16> {
    "TaskbarCreated"
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect()
}

/// True when `msg` equals the message id returned by `RegisterWindowMessageW`
/// for `TaskbarCreated` (`registered` is zero when registration failed).
pub fn is_taskbar_created_message(msg: u32, registered: u32) -> bool {
    registered != 0 && msg == registered
}

/// Win32 `WM_CREATE` (`0x0001`) mirrored for pure dispatch helpers/tests.
pub const WM_CREATE_MESSAGE: u32 = 0x0001;
/// Win32 `WM_DESTROY` (`0x0002`) mirrored for pure dispatch helpers/tests.
pub const WM_DESTROY_MESSAGE: u32 = 0x0002;
/// Win32 `WM_CLOSE` (`0x0010`) mirrored for pure dispatch helpers/tests.
pub const WM_CLOSE_MESSAGE: u32 = 0x0010;

/// Classification of messages delivered to the hidden top-level tray window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayWindowDispatch {
    TaskbarCreated,
    Create,
    Update,
    Callback,
    Shutdown,
    Destroy,
    Default,
}

/// Classify a window message for the tray worker window procedure.
///
/// `registered_taskbar_created` is the id returned by `RegisterWindowMessageW`
/// (zero when registration failed) and is checked before fixed message ids.
/// The tray worker window must be a hidden top-level window (never shown, not
/// `HWND_MESSAGE`) so Explorer's broadcast `TaskbarCreated` message reaches it.
pub fn dispatch_tray_window_message(
    msg: u32,
    registered_taskbar_created: u32,
) -> TrayWindowDispatch {
    if is_taskbar_created_message(msg, registered_taskbar_created) {
        return TrayWindowDispatch::TaskbarCreated;
    }
    match msg {
        WM_CREATE_MESSAGE => TrayWindowDispatch::Create,
        WM_TRAY_UPDATE => TrayWindowDispatch::Update,
        WM_TRAY_CALLBACK => TrayWindowDispatch::Callback,
        WM_TRAY_SHUTDOWN | WM_CLOSE_MESSAGE => TrayWindowDispatch::Shutdown,
        WM_DESTROY_MESSAGE => TrayWindowDispatch::Destroy,
        _ => TrayWindowDispatch::Default,
    }
}
