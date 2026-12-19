//! Pure logic for Windows track-change notifications.
//!
//! This module intentionally has no Win32 or crate-local dependencies so it
//! can be compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_tray_notify_logic.rs` with
//! `#[path = "../src/windows/notify_logic.rs"] mod notify_logic;`.
//!
//! The formatter mirrors `crate::notify_desktop` payload semantics (app name,
//! title/summary, artist/album body with a localized "Now playing" fallback).
//! `image_path` is preserved on [`TrackNotification`]. The WinRT toast
//! (`Windows.UI.Notifications`) builder can embed a valid artwork path as a
//! percent-encoded `file://` URI in ToastGeneric XML, but the Windows notifier
//! only attempts the toast path after COM initialization succeeds and a Start
//! Menu shortcut confirms the app's AppUserModelID registration; otherwise it
//! uses the classic `Shell_NotifyIconW` balloon (`NIF_INFO`) directly. The
//! notifier also schedules a balloon fallback when a toast fails
//! asynchronously (`ToastNotification::Failed`). Balloons have no arbitrary
//! image-path field (only an `HICON` via `hBalloonIcon` + `NIIF_USER`) and
//! therefore omit artwork. See [`ARTWORK_PATH_SUPPORTED`] and
//! [`TOAST_ARTWORK_XML_SUPPORTED`].

/// Application name passed to the notification presenter.
pub const APP_NAME: &str = "Lumina Player";
/// Desktop entry / icon identifier used for notifications.
pub const APP_ICON: &str = "lumina-player";
/// Application user model id passed to `CreateToastNotifierWithId` for the
/// unpackaged desktop build. Toast delivery on Windows requires a registered
/// AppUserModelID (typically a Start Menu shortcut carrying
/// `System.AppUserModel.ID`); until packaging registers this id, toast calls
/// can fail and the notifier falls back to balloon notifications.
pub const TOAST_APP_ID: &str = "io.github.ethanffu.luminaplayer";
/// Preferred notification timeout (milliseconds), matching the Linux notifier.
/// Modern Windows notifications ignore `uTimeout` (Vista+), but the field is
/// retained for payload parity.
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

/// Whether the delivered Windows notification path claims arbitrary artwork
/// path support. This stays `false` for capability honesty: the current
/// unpackaged/unsigned packaging does not register the toast AppUserModelID or
/// COM activator, so toast delivery is gated off and the balloon fallback is
/// used directly; balloons have no artwork field, and even a registered toast
/// can fail asynchronously and fall back to a balloon. The WinRT ToastGeneric
/// XML builder itself can embed artwork when the toast path is selected (see
/// [`TOAST_ARTWORK_XML_SUPPORTED`]), but actual toast/artwork display remains
/// device-UNVERIFIED on Windows 10/11.
pub const ARTWORK_PATH_SUPPORTED: bool = false;
/// The ToastGeneric XML builder emits an `appLogoOverride` artwork image when
/// given a valid path/URI; the Windows presenter only uses it on a registered
/// toast path and never claims guaranteed OS display.
pub const TOAST_ARTWORK_XML_SUPPORTED: bool = true;
/// Classic `NIF_INFO` balloons have no arbitrary image-path field.
pub const BALLOON_ARTWORK_PATH_SUPPORTED: bool = false;
/// Maximum accepted toast artwork URI length, matching SMTC sanitization.
pub const MAX_TOAST_ARTWORK_URI_LEN: usize = 4096;

/// Formatted track-change notification payload (pure data, unit-testable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackNotification {
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub icon: String,
    pub timeout_ms: i32,
    /// Optional local path to cached cover artwork. The WinRT toast XML
    /// builder can embed it as a local `file://` image URI; balloon fallbacks
    /// (including the default unregistered build) ignore it.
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
/// optional local artwork path (encoded by the toast XML builder when that
/// path is selected, omitted from balloon fallbacks).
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

/// Escape text for XML text nodes/attributes, dropping characters that are
/// illegal in XML 1.0 so generated toast XML cannot fail to parse.
fn xml_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        let legal = character == '\t'
            || character == '\n'
            || character == '\r'
            || (' '..='\u{D7FF}').contains(&character)
            || ('\u{E000}'..='\u{FFFD}').contains(&character)
            || ('\u{10000}'..='\u{10FFFF}').contains(&character);
        if !legal {
            continue;
        }
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Percent-encode a filesystem path for use in a `file://` URI while keeping
/// `/` separators and ASCII unreserved characters readable.
fn encode_toast_path_into(out: &mut String, path: &str) {
    for &byte in path.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/') {
            out.push(byte as char);
        } else {
            use std::fmt::Write as _;
            let _ = write!(out, "%{byte:02X}");
        }
    }
}

fn is_drive_path(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 3
        && bytes[0].is_ascii_alphabetic()
        && bytes[1] == b':'
        && matches!(bytes[2], b'\\' | b'/')
}

/// Sanitize an optional artwork path or URL for a WinRT toast image source.
///
/// Mirrors the SMTC artwork sanitizer: trims whitespace, rejects
/// empty/control-character/overlong values, accepts `file://`, `http://` and
/// `https://` URIs (without whitespace), converts Windows drive paths, UNC
/// paths and POSIX absolute paths to percent-encoded `file://` URIs, and
/// rejects relative paths and unsupported schemes.
pub fn toast_artwork_uri(raw: Option<&str>) -> Option<String> {
    let trimmed = raw?.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_TOAST_ARTWORK_URI_LEN {
        return None;
    }
    if trimmed.chars().any(char::is_control) {
        return None;
    }

    let lower = trimmed.to_ascii_lowercase();
    let is_uri_scheme = |prefix: &str| lower.starts_with(prefix);
    if is_uri_scheme("file://") || is_uri_scheme("http://") || is_uri_scheme("https://") {
        if trimmed.chars().any(char::is_whitespace) {
            return None;
        }
        return Some(trimmed.to_string());
    }
    if trimmed.contains("://") {
        return None;
    }
    if is_drive_path(trimmed) {
        let drive = &trimmed[..1];
        let rest = trimmed[2..].replace('\\', "/");
        let mut out = format!("file:///{drive}:");
        encode_toast_path_into(&mut out, &rest);
        return (out.len() <= MAX_TOAST_ARTWORK_URI_LEN).then_some(out);
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        let rest = trimmed[2..].replace('\\', "/");
        let (host, path) = rest.split_once('/').unwrap_or((rest.as_str(), ""));
        if host.is_empty() {
            return None;
        }
        let mut out = String::from("file://");
        encode_toast_path_into(&mut out, host);
        out.push('/');
        encode_toast_path_into(&mut out, path);
        return (out.len() <= MAX_TOAST_ARTWORK_URI_LEN).then_some(out);
    }
    if trimmed.starts_with('/') {
        let mut out = String::from("file://");
        encode_toast_path_into(&mut out, trimmed);
        return (out.len() <= MAX_TOAST_ARTWORK_URI_LEN).then_some(out);
    }
    None
}

/// Build the WinRT ToastGeneric XML payload for a track-change notification.
///
/// The title and body are XML-escaped and the optional artwork is embedded as
/// an `appLogoOverride` image when it normalizes to a supported URI. Returns a
/// deterministic string for pure tests; the WinRT presenter loads it with
/// `XmlDocument::LoadXml`.
pub fn toast_xml(notification: &TrackNotification) -> String {
    let mut xml = String::from(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\
         <toast><visual><binding template=\"ToastGeneric\">",
    );
    xml.push_str("<text>");
    xml.push_str(&xml_escape(&notification.summary));
    xml.push_str("</text><text>");
    xml.push_str(&xml_escape(&notification.body));
    xml.push_str("</text>");
    if let Some(uri) = toast_artwork_uri(notification.image_path.as_deref()) {
        xml.push_str("<image placement=\"appLogoOverride\" src=\"");
        xml.push_str(&xml_escape(&uri));
        xml.push_str("\"/>");
    }
    xml.push_str("</binding></visual></toast>");
    xml
}

/// Decide whether the notifier may attempt a WinRT toast. Toast delivery is
/// attempted only when the worker COM apartment initialized successfully and a
/// Start Menu shortcut confirms `System.AppUserModel.ID` registration for
/// [`TOAST_APP_ID`]; otherwise the balloon path is used directly so an
/// unregistered/unpackaged build cannot silently lose notifications to an
/// OS-suppressed toast.
pub fn should_attempt_toast(com_initialized: bool, app_id_registered: bool) -> bool {
    com_initialized && app_id_registered
}

/// Compare a Start Menu shortcut's `System.AppUserModel.ID` property value with
/// the expected toast AppUserModelID. Missing/blank values and non-matches do
/// not register toast delivery.
pub fn matches_app_user_model_id(registered: Option<&str>, expected: &str) -> bool {
    let expected = expected.trim();
    !expected.is_empty()
        && registered
            .map(str::trim)
            .is_some_and(|value| !value.is_empty() && value == expected)
}

/// True when an asynchronous `ToastNotification::Failed` event belongs to the
/// still-active toast generation. Failures from a replaced toast are ignored so
/// they cannot enqueue a stale balloon after a newer notification.
pub fn should_schedule_failed_fallback(failed_generation: u64, active_generation: u64) -> bool {
    failed_generation != 0 && failed_generation == active_generation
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
/// Internal message asking the notify worker to present a balloon fallback for
/// a toast whose asynchronous `Failed` event fired (`WM_APP + 18`).
pub const WM_NOTIFY_FALLBACK: u32 = 0x8000 + 18;

/// Classification of messages delivered to the hidden top-level notifier window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotifyWindowDispatch {
    TaskbarCreated,
    Create,
    Show,
    Callback,
    Fallback,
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
        WM_NOTIFY_FALLBACK => NotifyWindowDispatch::Fallback,
        WM_CLOSE_MESSAGE => NotifyWindowDispatch::Close,
        WM_DESTROY_MESSAGE => NotifyWindowDispatch::Destroy,
        _ => NotifyWindowDispatch::Default,
    }
}
