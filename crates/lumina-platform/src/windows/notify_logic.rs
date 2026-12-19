//! Pure logic for Windows track-change balloon notifications.
//!
//! This module intentionally has no Win32 or crate-local dependencies so it
//! can be compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_tray_notify_logic.rs` with
//! `#[path = "../src/windows/notify_logic.rs"] mod notify_logic;`.
//!
//! The formatter mirrors `crate::notify_desktop` payload semantics (app name,
//! title/summary, artist/album body with a localized "Now playing" fallback).
//! `image_path` is preserved on [`TrackNotification`] for contract parity with
//! the Linux notifier, but `Shell_NotifyIconW` balloons (`NIF_INFO`) have no
//! arbitrary image-path field (only an `HICON` via `hBalloonIcon` +
//! `NIIF_USER`), so the Windows renderer intentionally omits artwork.

/// Application name passed to the notification presenter.
pub const APP_NAME: &str = "Lumina Player";
/// Desktop entry / icon identifier used for notifications.
pub const APP_ICON: &str = "lumina-player";
/// Preferred notification timeout (milliseconds), matching the Linux notifier.
/// Modern Windows balloon notifications ignore `uTimeout` (Vista+), but the
/// field is retained for payload parity.
pub const NOTIFICATION_TIMEOUT_MS: i32 = 3000;

/// `NOTIFYICONDATAW::szInfoTitle` buffer length in UTF-16 code units,
/// including the NUL terminator.
pub const BALLOON_TITLE_BUFFER_LEN: usize = 64;
/// Maximum UTF-16 code units usable for the balloon title (63 + NUL).
pub const BALLOON_TITLE_MAX_UTF16_UNITS: usize = BALLOON_TITLE_BUFFER_LEN - 1;
/// `NOTIFYICONDATAW::szInfo` buffer length in UTF-16 code units, including
/// the NUL terminator.
pub const BALLOON_BODY_BUFFER_LEN: usize = 256;
/// Maximum UTF-16 code units usable for the balloon body (255 + NUL).
pub const BALLOON_BODY_MAX_UTF16_UNITS: usize = BALLOON_BODY_BUFFER_LEN - 1;

/// Balloons cannot render arbitrary artwork paths; see module docs.
pub const ARTWORK_PATH_SUPPORTED: bool = false;

/// Formatted track-change notification payload (pure data, unit-testable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackNotification {
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub icon: String,
    pub timeout_ms: i32,
    /// Optional local path to cached cover artwork. Retained for parity with
    /// the Linux notifier; Win32 balloons do not display arbitrary image paths.
    pub image_path: Option<String>,
}

/// Build the notification payload for a track change using the English
/// "Now playing" fallback.
pub fn format_track_notification(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
) -> TrackNotification {
    format_track_notification_with_fallback(title, artist, album, "Now playing", None)
}

/// Build the notification payload with a localized fallback body and an
/// optional local artwork path (kept in the payload, omitted from balloons).
pub fn format_track_notification_with_fallback(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    now_playing_fallback: &str,
    image_path: Option<&str>,
) -> TrackNotification {
    let title = title.trim();
    let summary = if title.is_empty() {
        APP_NAME.to_string()
    } else {
        title.to_string()
    };
    let mut parts: Vec<&str> = Vec::new();
    if let Some(artist) = artist.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(artist);
    }
    if let Some(album) = album.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(album);
    }
    let fallback = now_playing_fallback.trim();
    let body = if parts.is_empty() {
        if fallback.is_empty() {
            "Now playing".to_string()
        } else {
            fallback.to_string()
        }
    } else {
        parts.join(" · ")
    };
    TrackNotification {
        app_name: APP_NAME.to_string(),
        summary,
        body,
        icon: APP_ICON.to_string(),
        timeout_ms: NOTIFICATION_TIMEOUT_MS,
        image_path: image_path
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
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

/// Encode the balloon title (`szInfoTitle`, 64-wide-char buffer) as a
/// NUL-terminated UTF-16 string.
pub fn balloon_title_wide(notification: &TrackNotification) -> Vec<u16> {
    wide_truncated(&notification.summary, BALLOON_TITLE_MAX_UTF16_UNITS)
}

/// Encode the balloon body (`szInfo`, 256-wide-char buffer) as a
/// NUL-terminated UTF-16 string.
pub fn balloon_body_wide(notification: &TrackNotification) -> Vec<u16> {
    wide_truncated(&notification.body, BALLOON_BODY_MAX_UTF16_UNITS)
}

/// `WM_LBUTTONUP` delivered as the `lparam` of the notification callback
/// message by legacy balloon notifications.
pub const WM_LBUTTONUP_CALLBACK_LPARAM: u32 = 0x0202;
/// `NIN_BALLOONUSERCLICK` (1029) delivered when the user clicks a balloon.
pub const NIN_BALLOONUSERCLICK_CALLBACK_LPARAM: u32 = 1029;

/// True when a notification icon callback `lparam` represents a user click on
/// the balloon/notification (Vista+ `NIN_BALLOONUSERCLICK` or legacy
/// `WM_LBUTTONUP`).
pub fn is_balloon_click_lparam(lparam: u32) -> bool {
    lparam == WM_LBUTTONUP_CALLBACK_LPARAM || lparam == NIN_BALLOONUSERCLICK_CALLBACK_LPARAM
}

/// Win32 `WM_CREATE` (`0x0001`) mirrored for pure dispatch helpers/tests.
pub const WM_CREATE_MESSAGE: u32 = 0x0001;
/// Win32 `WM_DESTROY` (`0x0002`) mirrored for pure dispatch helpers/tests.
pub const WM_DESTROY_MESSAGE: u32 = 0x0002;
/// Win32 `WM_CLOSE` (`0x0010`) mirrored for pure dispatch helpers/tests.
pub const WM_CLOSE_MESSAGE: u32 = 0x0010;
/// Internal message asking the notify worker to show the next queued balloon
/// (`WM_APP + 16`).
pub const WM_NOTIFY_SHOW: u32 = 0x8000 + 16;
/// Private callback message for the hidden balloon anchor icon (`WM_APP + 17`).
pub const WM_NOTIFY_CALLBACK: u32 = 0x8000 + 17;

/// Classification of messages delivered to the hidden top-level notifier window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyWindowDispatch {
    TaskbarCreated,
    Create,
    Show,
    Callback,
    Close,
    Destroy,
    Default,
}

/// Classify a window message for the notification worker window procedure.
///
/// `registered_taskbar_created` is the id returned by `RegisterWindowMessageW`
/// (zero when registration failed). The notifier worker window must be a
/// hidden top-level window (never shown, not `HWND_MESSAGE`) so Explorer's
/// broadcast `TaskbarCreated` message reaches it.
pub fn dispatch_notify_window_message(
    msg: u32,
    registered_taskbar_created: u32,
) -> NotifyWindowDispatch {
    if registered_taskbar_created != 0 && msg == registered_taskbar_created {
        return NotifyWindowDispatch::TaskbarCreated;
    }
    match msg {
        WM_CREATE_MESSAGE => NotifyWindowDispatch::Create,
        WM_NOTIFY_SHOW => NotifyWindowDispatch::Show,
        WM_NOTIFY_CALLBACK => NotifyWindowDispatch::Callback,
        WM_CLOSE_MESSAGE => NotifyWindowDispatch::Close,
        WM_DESTROY_MESSAGE => NotifyWindowDispatch::Destroy,
        _ => NotifyWindowDispatch::Default,
    }
}
