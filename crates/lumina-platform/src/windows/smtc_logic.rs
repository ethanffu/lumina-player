//! Pure logic for Windows System Media Transport Controls (SMTC).
//!
//! This module has no `windows` / WinRT imports so it can be compiled and
//! tested on Linux from `crates/lumina-platform/tests/windows_smtc_logic.rs`
//! with `#[path = "../src/windows/smtc_logic.rs"] mod smtc_logic;`. It maps
//! shared playback statuses and buttons, normalizes metadata/timeline/artwork
//! values, and classifies WinRT/COM errors; [`super::smtc`] performs the
//! actual WinRT calls.
//!
//! Note for the `#[path]` test harness: the module refers to
//! `crate::PlatformCommand`; within the library crate that is the crate-root
//! enum, and the integration test re-exports `lumina_platform::PlatformCommand`
//! at its crate root so the module resolves identically there.

use lumina_core::PlaybackStatus;

use crate::{LoopStatus, PlatformCommand};

/// Fallback title when no non-empty track title is available.
pub const DEFAULT_TITLE: &str = "Lumina Player";

/// Refresh `TimelineProperties` once playback drifts by more than this many
/// seconds from the last pushed timeline. Smaller updates are redundant because
/// the OS extrapolates elapsed time from the last timeline/playback status.
pub const POSITION_REFRESH_SECS: f64 = 1.0;

/// Tolerance for treating two track durations as equal.
pub const DURATION_EPSILON_SECS: f64 = 0.001;

/// Tolerance for treating two playback rates as equal.
pub const RATE_EPSILON: f64 = 0.001;

/// Maximum accepted artwork path/URL length. SMTC thumbnails only need a
/// short local or remote URI; overlong values are rejected before they reach
/// `Windows.Foundation.Uri`.
pub const MAX_ARTWORK_URL_LEN: usize = 4096;

/// Minimum accepted playback rate (aligned with `lumina_core::backend::MIN_SPEED`).
pub const MIN_PLAYBACK_RATE: f64 = 0.25;

/// Maximum accepted playback rate (aligned with `lumina_core::backend::MAX_SPEED`).
pub const MAX_PLAYBACK_RATE: f64 = 4.0;

/// Windows `TimeSpan` ticks per second (100 ns units).
pub const TIMESPAN_TICKS_PER_SECOND: i64 = 10_000_000;

/// Raw ids of `Windows.Media.SystemMediaTransportControlsButton`.
pub const BUTTON_ID_PLAY: i32 = 0;
pub const BUTTON_ID_PAUSE: i32 = 1;
pub const BUTTON_ID_STOP: i32 = 2;
pub const BUTTON_ID_NEXT: i32 = 6;
pub const BUTTON_ID_PREVIOUS: i32 = 7;

/// Raw values of `Windows.Media.MediaPlaybackAutoRepeatMode`.
pub const AUTO_REPEAT_MODE_NONE: i32 = 0;
pub const AUTO_REPEAT_MODE_TRACK: i32 = 1;
pub const AUTO_REPEAT_MODE_LIST: i32 = 2;

/// Media type reported through `SystemMediaTransportControlsDisplayUpdater`.
///
/// The shared `PlatformBridge::update` / [`SmtcState`] contract currently has
/// no media-kind field, so [`super::smtc::SmtcService::update`] defaults to
/// `Music`; [`super::smtc::SmtcService::update_with_media_type`] accepts an
/// explicit type once the shared contract forwards video/audio kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SmtcMediaType {
    #[default]
    Music,
    Video,
}

impl SmtcMediaType {
    /// Stable lowercase label used in logs/tests.
    pub const fn as_label(self) -> &'static str {
        match self {
            Self::Music => "music",
            Self::Video => "video",
        }
    }
}

/// SMTC playback status (the shared `PlaybackStatus` collapses to these three
/// values; idle/loading map to stopped).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SmtcPlaybackStatus {
    Playing,
    Paused,
    #[default]
    Stopped,
}

impl SmtcPlaybackStatus {
    /// Stable lowercase label used in logs/tests.
    pub const fn as_label(self) -> &'static str {
        match self {
            Self::Playing => "playing",
            Self::Paused => "paused",
            Self::Stopped => "stopped",
        }
    }

    /// Parse an MPRIS-style/shared playback status string. Unknown or empty
    /// values degrade to [`SmtcPlaybackStatus::Stopped`].
    pub fn from_label(label: &str) -> Self {
        let label = label.trim();
        if label.eq_ignore_ascii_case("playing") {
            Self::Playing
        } else if label.eq_ignore_ascii_case("paused") {
            Self::Paused
        } else {
            Self::Stopped
        }
    }
}

impl From<&str> for SmtcPlaybackStatus {
    fn from(label: &str) -> Self {
        Self::from_label(label)
    }
}

impl From<PlaybackStatus> for SmtcPlaybackStatus {
    fn from(status: PlaybackStatus) -> Self {
        match status {
            PlaybackStatus::Playing => Self::Playing,
            PlaybackStatus::Paused => Self::Paused,
            PlaybackStatus::Stopped | PlaybackStatus::Idle | PlaybackStatus::Loading => {
                Self::Stopped
            }
        }
    }
}

/// Sanitized metadata ready for `SystemMediaTransportControlsDisplayUpdater`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SmtcMetadata {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
}

/// Trim text, replace control characters with spaces, and return `None` when
/// nothing visible remains.
pub fn sanitize_text(raw: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control() {
            cleaned.push(' ');
        } else {
            cleaned.push(ch);
        }
    }
    let trimmed = cleaned.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

/// Sanitize metadata, falling back to [`DEFAULT_TITLE`] for an empty title and
/// clearing empty optional fields.
pub fn sanitize_metadata(title: &str, artist: Option<&str>, album: Option<&str>) -> SmtcMetadata {
    SmtcMetadata {
        title: sanitize_text(title).unwrap_or_else(|| DEFAULT_TITLE.to_string()),
        artist: artist.and_then(sanitize_text),
        album: album.and_then(sanitize_text),
    }
}

/// Percent-encode a filesystem path for use in a `file://` URI while keeping
/// `/` separators and ASCII unreserved characters readable.
fn encode_path_into(out: &mut String, path: &str) {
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

/// Sanitize an artwork path or URL for the SMTC display updater thumbnail.
///
/// Trims surrounding whitespace, rejects empty/control-character values and
/// normalizes local absolute paths into percent-encoded `file://` URIs:
///
/// * `file://`, `http://` and `https://` URIs are trimmed and returned
///   unchanged (internal whitespace/control characters are rejected);
/// * Windows drive paths (`C:\...`, `C:/...`) become
///   `file:///C:/...` with `/` separators and percent-encoding;
/// * UNC paths (`\\server\share\...` or `//server/share/...`) become
///   `file://server/share/...` with percent-encoding;
/// * POSIX absolute paths (`/...`) become `file:///...` (useful for tests);
/// * relative paths and unsupported schemes return `None` instead of passing
///   an invalid URI to `Windows.Foundation.Uri`.
///
/// The function is idempotent for accepted URIs/outputs.
pub fn sanitize_artwork_url(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.len() > MAX_ARTWORK_URL_LEN {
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
        // Unsupported URI scheme (for example javascript: or custom handlers).
        return None;
    }
    if is_drive_path(trimmed) {
        let drive = &trimmed[..1];
        let rest = trimmed[2..].replace('\\', "/");
        let mut out = format!("file:///{drive}:");
        encode_path_into(&mut out, &rest);
        return (out.len() <= MAX_ARTWORK_URL_LEN).then_some(out);
    }
    if trimmed.starts_with("\\\\") || trimmed.starts_with("//") {
        let rest = trimmed[2..].replace('\\', "/");
        let (host, path) = rest.split_once('/').unwrap_or((rest.as_str(), ""));
        if host.is_empty() {
            return None;
        }
        let mut out = String::from("file://");
        encode_path_into(&mut out, host);
        out.push('/');
        encode_path_into(&mut out, path);
        return (out.len() <= MAX_ARTWORK_URL_LEN).then_some(out);
    }
    if trimmed.starts_with('/') {
        let mut out = String::from("file://");
        encode_path_into(&mut out, trimmed);
        return (out.len() <= MAX_ARTWORK_URL_LEN).then_some(out);
    }
    None
}

/// Text mapped to `VideoDisplayProperties::SetSubtitle`.
///
/// Video display properties have no artist/album fields, so the artist (or
/// album when no artist exists) becomes the subtitle line. An absent value
/// yields an empty string so callers can always write the property and clear
/// stale subtitle text across metadata updates.
pub fn video_subtitle_text<'a>(artist: Option<&'a str>, album: Option<&'a str>) -> &'a str {
    artist.or(album).unwrap_or("")
}

/// Timeline values converted to Windows `TimeSpan` ticks (100 ns units).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SmtcTimeline {
    pub start_ticks: i64,
    pub end_ticks: i64,
    pub min_seek_ticks: i64,
    pub max_seek_ticks: i64,
    pub position_ticks: i64,
}

/// Convert seconds to non-negative Windows `TimeSpan` ticks, saturating at
/// `i64::MAX`. Negative, NaN and infinite values become zero.
pub fn secs_to_ticks(secs: f64) -> i64 {
    if !secs.is_finite() || secs <= 0.0 {
        return 0;
    }
    let ticks = secs * TIMESPAN_TICKS_PER_SECOND as f64;
    if ticks >= i64::MAX as f64 {
        i64::MAX
    } else {
        ticks.floor() as i64
    }
}

/// Clamp a duration to a finite positive value, returning `0.0` for unknown
/// durations (`0`, negative, NaN, infinity).
pub fn sanitize_duration_secs(duration_secs: f64) -> f64 {
    if duration_secs.is_finite() && duration_secs > 0.0 {
        duration_secs
    } else {
        0.0
    }
}

/// Clamp a playback position to `[0, duration]`; an unknown duration yields
/// `0.0` because the SMTC timeline cannot represent elapsed time without end.
pub fn sanitize_position_secs(position_secs: f64, duration_secs: f64) -> f64 {
    let duration = sanitize_duration_secs(duration_secs);
    if duration <= 0.0 || !position_secs.is_finite() || position_secs < 0.0 {
        0.0
    } else {
        position_secs.min(duration)
    }
}

/// Convert playback position/duration in seconds into a seekable SMTC
/// timeline. Unknown duration produces an all-zero timeline.
pub fn timeline_from(position_secs: f64, duration_secs: f64) -> SmtcTimeline {
    let duration = sanitize_duration_secs(duration_secs);
    let end_ticks = secs_to_ticks(duration);
    let position_ticks = if end_ticks > 0 {
        secs_to_ticks(sanitize_position_secs(position_secs, duration)).min(end_ticks)
    } else {
        0
    };
    SmtcTimeline {
        start_ticks: 0,
        end_ticks,
        min_seek_ticks: 0,
        max_seek_ticks: end_ticks,
        position_ticks,
    }
}

/// Clamp the playback rate to the supported positive range; non-finite or
/// non-positive values fall back to `1.0`.
pub fn sanitize_rate(rate: f64) -> f64 {
    if !rate.is_finite() || rate <= 0.0 {
        1.0
    } else {
        rate.clamp(MIN_PLAYBACK_RATE, MAX_PLAYBACK_RATE)
    }
}

/// SMTC projection of the player state.
#[derive(Debug, Clone, PartialEq)]
pub struct SmtcState {
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    /// Optional artwork path or URI (for example the shared `art_url` cover
    /// art `file://` URL). Sanitized through [`sanitize_artwork_url`] and
    /// included in metadata change detection so artwork changes trigger an
    /// SMTC metadata update.
    pub artwork: Option<String>,
    pub playback_status: SmtcPlaybackStatus,
    pub position_secs: f64,
    pub duration_secs: f64,
    pub rate: f64,
}

impl Default for SmtcState {
    fn default() -> Self {
        Self {
            title: String::new(),
            artist: None,
            album: None,
            artwork: None,
            playback_status: SmtcPlaybackStatus::Stopped,
            position_secs: 0.0,
            duration_secs: 0.0,
            rate: 1.0,
        }
    }
}

impl SmtcState {
    /// Return a copy with sanitized metadata/artwork, clamped timeline values
    /// and a clamped rate.
    pub fn normalized(&self) -> Self {
        let metadata =
            sanitize_metadata(&self.title, self.artist.as_deref(), self.album.as_deref());
        let duration_secs = sanitize_duration_secs(self.duration_secs);
        let position_secs = sanitize_position_secs(self.position_secs, duration_secs);
        Self {
            title: metadata.title,
            artist: metadata.artist,
            album: metadata.album,
            artwork: self.sanitized_artwork(),
            playback_status: self.playback_status,
            position_secs,
            duration_secs,
            rate: sanitize_rate(self.rate),
        }
    }

    /// Sanitized metadata for `DisplayUpdater`.
    pub fn metadata(&self) -> SmtcMetadata {
        sanitize_metadata(&self.title, self.artist.as_deref(), self.album.as_deref())
    }

    /// Sanitized artwork URI/path ready for thumbnail handling.
    pub fn sanitized_artwork(&self) -> Option<String> {
        self.artwork.as_deref().and_then(sanitize_artwork_url)
    }

    /// Clamped timeline for `TimelineProperties`.
    pub fn timeline(&self) -> SmtcTimeline {
        timeline_from(self.position_secs, self.duration_secs)
    }

    /// True when sanitized metadata (including artwork) matches.
    pub fn same_metadata(&self, other: &Self) -> bool {
        self.metadata() == other.metadata() && self.sanitized_artwork() == other.sanitized_artwork()
    }

    /// True when the timeline does not need a refresh (duration unchanged and
    /// position drift within [`POSITION_REFRESH_SECS`]).
    pub fn same_timeline(&self, other: &Self) -> bool {
        let a = self.normalized();
        let b = other.normalized();
        same_timeline_normalized(&a, &b)
    }

    /// True when nothing that requires an SMTC update changed: metadata,
    /// playback status, duration, rate, and position drift within
    /// [`POSITION_REFRESH_SECS`].
    pub fn same_significant(&self, other: &Self) -> bool {
        let a = self.normalized();
        let b = other.normalized();
        same_significant_normalized(&a, &b)
    }
}

/// Metadata equality for already-normalized states (including artwork, which
/// must trigger a metadata refresh when it changes).
pub fn same_metadata_normalized(previous: &SmtcState, next: &SmtcState) -> bool {
    previous.title == next.title
        && previous.artist == next.artist
        && previous.album == next.album
        && previous.artwork == next.artwork
}

/// Timeline refresh equality for already-normalized states.
pub fn same_timeline_normalized(previous: &SmtcState, next: &SmtcState) -> bool {
    (previous.duration_secs - next.duration_secs).abs() < DURATION_EPSILON_SECS
        && (previous.position_secs - next.position_secs).abs() <= POSITION_REFRESH_SECS
}

/// Rate equality for already-normalized states.
pub fn same_rate_normalized(previous: &SmtcState, next: &SmtcState) -> bool {
    (previous.rate - next.rate).abs() < RATE_EPSILON
}

/// Whether an SMTC update is redundant for already-normalized states. When
/// true, callers should skip all WinRT calls.
pub fn same_significant_normalized(previous: &SmtcState, next: &SmtcState) -> bool {
    same_metadata_normalized(previous, next)
        && previous.playback_status == next.playback_status
        && same_timeline_normalized(previous, next)
        && same_rate_normalized(previous, next)
}

/// Logical media button mapped to a [`PlatformCommand`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SmtcButton {
    Play,
    Pause,
    TogglePlayPause,
    Stop,
    Next,
    Previous,
}

impl SmtcButton {
    /// Map a raw `SystemMediaTransportControlsButton` id. Unsupported buttons
    /// (record, fast-forward, rewind, channel up/down, unknown ids) return
    /// `None`.
    pub fn from_raw_id(button_id: i32) -> Option<Self> {
        match button_id {
            BUTTON_ID_PLAY => Some(Self::Play),
            BUTTON_ID_PAUSE => Some(Self::Pause),
            BUTTON_ID_STOP => Some(Self::Stop),
            BUTTON_ID_NEXT => Some(Self::Next),
            BUTTON_ID_PREVIOUS => Some(Self::Previous),
            _ => None,
        }
    }
}

/// Map a logical SMTC button to the shared UI command.
pub fn command_for_button(button: SmtcButton) -> PlatformCommand {
    match button {
        SmtcButton::Play => PlatformCommand::Play,
        SmtcButton::Pause => PlatformCommand::Pause,
        SmtcButton::TogglePlayPause => PlatformCommand::TogglePlayPause,
        SmtcButton::Stop => PlatformCommand::Stop,
        SmtcButton::Next => PlatformCommand::Next,
        SmtcButton::Previous => PlatformCommand::Previous,
    }
}

/// Map a raw `SystemMediaTransportControlsButton` id to [`PlatformCommand`].
pub fn command_for_button_id(button_id: i32) -> Option<PlatformCommand> {
    SmtcButton::from_raw_id(button_id).map(command_for_button)
}

/// Convert a requested SMTC position in 100 ns `TimeSpan` ticks to whole
/// microseconds, clamping negative values to zero.
pub fn micros_from_ticks(ticks: i64) -> i64 {
    if ticks <= 0 { 0 } else { ticks / 10 }
}

/// Map a `PlaybackPositionChangeRequested` position (100 ns ticks) to the
/// shared track-relative seek command (microseconds).
pub fn command_for_position_ticks(ticks: i64) -> PlatformCommand {
    PlatformCommand::SetPositionMicros(micros_from_ticks(ticks))
}

/// Map a `PlaybackRateChangeRequested` rate to the shared speed command,
/// clamped to the supported playback-rate range.
pub fn command_for_rate_change(rate: f64) -> PlatformCommand {
    PlatformCommand::SetRate(sanitize_rate(rate))
}

/// Map a `ShuffleEnabledChangeRequested` value to the shared shuffle command.
pub fn command_for_shuffle_enabled(enabled: bool) -> PlatformCommand {
    PlatformCommand::SetShuffle(enabled)
}

/// Map a raw `MediaPlaybackAutoRepeatMode` value to the shared loop-status
/// command. Unknown values return `None`.
pub fn command_for_auto_repeat_mode(mode: i32) -> Option<PlatformCommand> {
    match mode {
        AUTO_REPEAT_MODE_NONE => Some(PlatformCommand::SetLoopStatus(LoopStatus::None)),
        AUTO_REPEAT_MODE_TRACK => Some(PlatformCommand::SetLoopStatus(LoopStatus::Track)),
        AUTO_REPEAT_MODE_LIST => Some(PlatformCommand::SetLoopStatus(LoopStatus::Playlist)),
        _ => None,
    }
}

/// Classification of SMTC/COM/WinRT failures. All SMTC failures are non-fatal
/// to playback; this label is for diagnostics and logging.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SmtcErrorKind {
    ClassNotRegistered,
    AccessDenied,
    ComNotInitialized,
    ComApartmentMismatch,
    WrongThread,
    NoInterface,
    InvalidArgument,
    InvalidWindow,
    OutOfMemory,
    NotImplemented,
    Unexpected,
    Closed,
    Other,
}

impl SmtcErrorKind {
    /// Stable lowercase label used in error messages.
    pub const fn label(self) -> &'static str {
        match self {
            Self::ClassNotRegistered => "class-not-registered",
            Self::AccessDenied => "access-denied",
            Self::ComNotInitialized => "com-not-initialized",
            Self::ComApartmentMismatch => "com-apartment-mismatch",
            Self::WrongThread => "wrong-thread",
            Self::NoInterface => "no-interface",
            Self::InvalidArgument => "invalid-argument",
            Self::InvalidWindow => "invalid-window",
            Self::OutOfMemory => "out-of-memory",
            Self::NotImplemented => "not-implemented",
            Self::Unexpected => "unexpected",
            Self::Closed => "closed",
            Self::Other => "other",
        }
    }

    /// True for HRESULTs that indicate the calling thread's COM apartment is
    /// missing or mismatched.
    pub const fn is_com_apartment_error(self) -> bool {
        matches!(
            self,
            Self::ComNotInitialized | Self::ComApartmentMismatch | Self::WrongThread
        )
    }
}

/// Classify an HRESULT (as `i32`, matching `windows::core::Error::code().0`).
pub fn classify_hresult(hresult: i32) -> SmtcErrorKind {
    match hresult as u32 {
        0x8004_0154 => SmtcErrorKind::ClassNotRegistered,
        0x8007_0005 => SmtcErrorKind::AccessDenied,
        0x8004_01F0 => SmtcErrorKind::ComNotInitialized,
        0x8001_0106 => SmtcErrorKind::ComApartmentMismatch,
        0x8001_010E => SmtcErrorKind::WrongThread,
        0x8000_4002 => SmtcErrorKind::NoInterface,
        0x8007_0057 => SmtcErrorKind::InvalidArgument,
        0x8007_0578 => SmtcErrorKind::InvalidWindow,
        0x8007_000E => SmtcErrorKind::OutOfMemory,
        0x8000_4001 => SmtcErrorKind::NotImplemented,
        0x8000_FFFF => SmtcErrorKind::Unexpected,
        0x8000_0013 => SmtcErrorKind::Closed,
        _ => SmtcErrorKind::Other,
    }
}

/// Format a clean, classified, non-fatal SMTC error message for
/// [`crate::PlatformError::Other`] and logs.
pub fn format_error_message(context: &str, hresult: i32, detail: &str) -> String {
    let kind = classify_hresult(hresult);
    let context = context.trim();
    let detail = detail.trim();
    let prefix = if context.is_empty() {
        "SMTC failure".to_string()
    } else {
        format!("SMTC {context} failed")
    };
    if detail.is_empty() {
        format!(
            "{prefix} ({}: HRESULT 0x{:08X})",
            kind.label(),
            hresult as u32
        )
    } else {
        format!(
            "{prefix} ({}: HRESULT 0x{:08X}): {detail}",
            kind.label(),
            hresult as u32
        )
    }
}

/// Whether an HWND value is non-null.
pub const fn is_valid_hwnd(hwnd: isize) -> bool {
    hwnd != 0
}
