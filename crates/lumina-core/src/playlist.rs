//! Playback queue management, repeat/shuffle modes and sibling discovery.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::backend::MediaSource;

/// Video container extensions recognized when scanning folders.
pub const VIDEO_EXTENSIONS: &[&str] = &["mp4", "mkv", "webm", "mov", "avi", "flv", "ts", "m4v"];

/// Audio container extensions recognized when scanning folders.
pub const AUDIO_EXTENSIONS: &[&str] = &["mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "cue"];

/// Media container extensions recognized when scanning folders.
pub const MEDIA_EXTENSIONS: &[&str] = &[
    "mp4", "mkv", "webm", "mov", "avi", "flv", "ts", "m4v", "mp3", "flac", "wav", "ogg", "opus",
    "m4a", "aac", "cue",
];

/// Subtitle extensions recognized for external subtitle discovery.
pub const SUBTITLE_EXTENSIONS: &[&str] = &["srt", "ass", "ssa", "vtt", "sub"];

/// Playlist file extensions supported for import and export.
pub const PLAYLIST_EXTENSIONS: &[&str] = &["m3u", "m3u8"];

/// Repeat / shuffle strategy for the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RepeatMode {
    #[default]
    Off,
    RepeatOne,
    RepeatAll,
    Shuffle,
}

impl RepeatMode {
    /// All modes in menu / cycle order.
    pub const ALL: [RepeatMode; 4] = [
        RepeatMode::Off,
        RepeatMode::RepeatAll,
        RepeatMode::RepeatOne,
        RepeatMode::Shuffle,
    ];

    /// Next mode when the user clicks the repeat button.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::RepeatAll,
            Self::RepeatAll => Self::RepeatOne,
            Self::RepeatOne => Self::Shuffle,
            Self::Shuffle => Self::Off,
        }
    }

    /// Human readable label.
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Repeat Off",
            Self::RepeatAll => "Repeat All",
            Self::RepeatOne => "Repeat One",
            Self::Shuffle => "Shuffle",
        }
    }
}

impl std::fmt::Display for RepeatMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label())
    }
}

/// Sort strategy for the playback queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum QueueSortBy {
    #[default]
    TitleAsc,
    TitleDesc,
    DurationAsc,
    DurationDesc,
}

/// A single queue entry.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PlaylistItem {
    pub source: MediaSource,
    pub title: String,
    pub duration_secs: Option<f64>,
    /// Optional track start offset inside the referenced media file (CUE
    /// sheets).
    #[serde(default)]
    pub start_secs: Option<f64>,
    /// Optional track end boundary inside the referenced media file (CUE
    /// sheets). Playback advances when this position is reached.
    #[serde(default)]
    pub end_secs: Option<f64>,
}

impl PlaylistItem {
    /// Build an item with a title derived from the source.
    pub fn new(source: MediaSource) -> Self {
        let title = title_from_source(&source);
        Self {
            source,
            title,
            duration_secs: None,
            start_secs: None,
            end_secs: None,
        }
    }

    /// Build an item with an explicit title.
    pub fn with_title(source: MediaSource, title: impl Into<String>) -> Self {
        Self {
            source,
            title: title.into(),
            duration_secs: None,
            start_secs: None,
            end_secs: None,
        }
    }

    /// True when this queue entry represents a CUE track range.
    pub fn has_playback_range(&self) -> bool {
        self.start_secs.is_some() || self.end_secs.is_some()
    }
}

/// Derive a display title from a media source.
pub fn title_from_source(source: &MediaSource) -> String {
    source.display_name()
}

/// True if the path has a supported media extension (case-insensitive).
pub fn is_media_path(path: &Path) -> bool {
    has_extension_in(path, MEDIA_EXTENSIONS)
}

/// True if the path has a supported subtitle extension (case-insensitive).
pub fn is_subtitle_path(path: &Path) -> bool {
    has_extension_in(path, SUBTITLE_EXTENSIONS)
}

/// True if the path has a supported playlist extension (case-insensitive).
pub fn is_playlist_path(path: &Path) -> bool {
    has_extension_in(path, PLAYLIST_EXTENSIONS)
}

/// Parse an M3U/M3U8 playlist. Supports `#EXTINF` metadata, UTF-8 BOM,
/// comments, network URIs and relative paths resolved against `base_dir`.
pub fn parse_m3u(content: &str, base_dir: Option<&Path>) -> Vec<PlaylistItem> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut items = Vec::new();
    let mut pending_duration: Option<f64> = None;
    let mut pending_title: Option<String> = None;
    let mut pending_start_secs: Option<f64> = None;
    let mut pending_end_secs: Option<f64> = None;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTINF:") {
            let (duration_part, title_part) = match rest.split_once(',') {
                Some((duration, title)) => (duration.trim(), Some(title.trim())),
                None => (rest.trim(), None),
            };
            pending_duration = duration_part
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite() && *value >= 0.0);
            pending_title = title_part
                .map(str::to_string)
                .filter(|title| !title.is_empty());
            continue;
        }
        if let Some(rest) = line.strip_prefix("#EXTVLCOPT:") {
            if let Some((key, value)) = rest.trim().split_once('=')
                && let Ok(seconds) = value.trim().parse::<f64>()
                && seconds.is_finite()
                && seconds >= 0.0
            {
                match key.trim().to_ascii_lowercase().as_str() {
                    "start-time" => pending_start_secs = Some(seconds),
                    "stop-time" => pending_end_secs = Some(seconds),
                    _ => {}
                }
            }
            continue;
        }
        if line.starts_with('#') {
            continue;
        }

        let source = if has_uri_scheme(line) {
            if let Some(rest) = strip_file_scheme(line)
                && let Some(file_path) = local_file_uri_path(rest)
            {
                MediaSource::LocalPath(PathBuf::from(percent_decode_path(file_path)))
            } else {
                MediaSource::Uri(line.to_string())
            }
        } else {
            let mut path = PathBuf::from(line);
            if path.is_relative()
                && let Some(base) = base_dir
            {
                path = base.join(path);
            }
            MediaSource::LocalPath(path)
        };

        let title = pending_title
            .take()
            .unwrap_or_else(|| title_from_source(&source));
        items.push(PlaylistItem {
            source,
            title,
            duration_secs: pending_duration.take(),
            start_secs: pending_start_secs.take(),
            end_secs: pending_end_secs.take(),
        });
    }
    items
}

// Shared file-URI helpers. `lumina-platform` depends on `lumina-core` and
// reuses these parsers so CLI/IPC and M3U imports cannot drift apart.

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let (Some(high), Some(low)) =
                (hex_value(bytes[index + 1]), hex_value(bytes[index + 2]))
        {
            decoded.push((high << 4) | low);
            index += 3;
            continue;
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    decoded
}

/// Decode percent-encoded bytes from a `file://` URI into an `OsString`.
///
/// Unix preserves arbitrary non-UTF-8 bytes. Windows decodes UTF-8 (lossily
/// replacing invalid sequences) and normalizes drive-letter/UNC paths to
/// backslash separators.
pub fn percent_decode_path(input: &str) -> std::ffi::OsString {
    let bytes = percent_decode_bytes(input);
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        std::ffi::OsString::from_vec(bytes)
    }
    #[cfg(not(unix))]
    {
        let decoded = String::from_utf8_lossy(&bytes).into_owned();
        #[cfg(windows)]
        let decoded = normalize_windows_local_path(&decoded);
        decoded.into()
    }
}

/// True when `text` starts with a Windows drive-letter prefix such as `C:`.
///
/// This is a pure string check so platform-independent tests can exercise the
/// Windows drive/URI rules on any host.
pub fn has_windows_drive_prefix(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Normalize a decoded local Windows path to backslash separators when it is a
/// drive-letter path (`C:/...`) or a UNC path (`//server/share/...`).
pub fn normalize_windows_local_path(path: &str) -> String {
    if has_windows_drive_prefix(path) || path.starts_with("//") || path.starts_with("\\\\") {
        path.replace('/', "\\")
    } else {
        path.to_string()
    }
}

/// Resolve the path component of a `file://` URI for the requested platform
/// semantics, rejecting remote hosts.
///
/// `rest` is the substring after `file://`. Both `file:///...` and
/// `file://localhost/...` map to local paths. With `windows_semantics = true`
/// a leading `/` immediately before a drive-letter prefix is stripped, so
/// `file:///C:/...` and `file://localhost/C:/...` resolve to `C:/...`; on Unix
/// the leading slash is preserved. Remote hosts such as `file://host/path`
/// are rejected (`None`). A Windows UNC URI in the canonical local form
/// `file:////server/share/...` has `rest = "//server/share/..."` and is
/// accepted as a local path.
pub fn local_file_uri_path_for(rest: &str, windows_semantics: bool) -> Option<&str> {
    let path = if rest.starts_with('/') {
        Some(rest)
    } else {
        let host_prefix = b"localhost";
        if rest.len() >= host_prefix.len()
            && rest.as_bytes()[..host_prefix.len()].eq_ignore_ascii_case(host_prefix)
        {
            let after_host = &rest[host_prefix.len()..];
            if after_host.is_empty() {
                Some("/")
            } else if after_host.starts_with('/') {
                Some(after_host)
            } else {
                None
            }
        } else {
            None
        }
    }?;
    if windows_semantics
        && let Some(stripped) = path.strip_prefix('/')
        && has_windows_drive_prefix(stripped)
    {
        return Some(stripped);
    }
    Some(path)
}

/// Resolve the path component of a `file://` URI using the current platform's
/// drive-letter semantics.
pub fn local_file_uri_path(rest: &str) -> Option<&str> {
    local_file_uri_path_for(rest, cfg!(windows))
}

/// True when `raw` begins with a valid RFC 3986 scheme followed by `://`.
/// Paths such as `/tmp/a://b.mp3` do not start with an ASCII alpha scheme and
/// therefore remain local paths instead of being mistaken for URIs.
pub fn has_uri_scheme(raw: &str) -> bool {
    let Some((scheme, _)) = raw.split_once("://") else {
        return false;
    };
    let mut bytes = scheme.bytes();
    let Some(first) = bytes.next() else {
        return false;
    };
    first.is_ascii_alphabetic()
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'+' | b'-' | b'.'))
}

/// Strip a case-insensitive `file://` prefix, returning the remainder.
pub fn strip_file_scheme(raw: &str) -> Option<&str> {
    let prefix = b"file://";
    if raw.len() >= prefix.len() && raw.as_bytes()[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&raw[prefix.len()..])
    } else {
        None
    }
}

pub(crate) fn absolute_path(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|dir| dir.join(path))
                .unwrap_or_else(|_| path.to_path_buf())
        }
    })
}

const URI_HEX: &[u8; 16] = b"0123456789ABCDEF";

fn push_percent_encoded(uri: &mut String, bytes: &[u8], preserve_drive_colon: bool) {
    let has_drive_prefix = preserve_drive_colon && has_windows_drive_prefix_bytes(bytes);
    for (index, &byte) in bytes.iter().enumerate() {
        let keep = byte.is_ascii_alphanumeric()
            || matches!(byte, b'-' | b'.' | b'_' | b'~' | b'/')
            || (has_drive_prefix && index == 1 && byte == b':');
        if keep {
            uri.push(byte as char);
        } else {
            uri.push('%');
            uri.push(URI_HEX[(byte >> 4) as usize] as char);
            uri.push(URI_HEX[(byte & 0x0f) as usize] as char);
        }
    }
}

fn has_windows_drive_prefix_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Encode a Windows local path as a `file://` URI.
///
/// Drive-letter paths become `file:///C:/...` with the drive colon preserved
/// and backslash separators rewritten to `/`. UNC paths use the canonical
/// local form `file:////server/share/...` (which `local_file_uri_path`
/// accepts because remote authority hosts are rejected). Non-ASCII and
/// reserved bytes are percent-encoded from UTF-8 bytes.
pub fn encode_windows_file_uri(path: &str) -> String {
    let forward = path.replace('\\', "/");
    if forward.starts_with("//") {
        let mut uri = String::from("file://");
        push_percent_encoded(&mut uri, forward.as_bytes(), false);
        return uri;
    }
    let trimmed = forward.trim_start_matches('/');
    let mut uri = String::from("file:///");
    push_percent_encoded(
        &mut uri,
        trimmed.as_bytes(),
        has_windows_drive_prefix_bytes(trimmed.as_bytes()),
    );
    uri
}

pub(crate) fn encode_file_uri(path: &Path) -> String {
    #[cfg(windows)]
    {
        encode_windows_file_uri(&path.as_os_str().to_string_lossy())
    }
    #[cfg(not(windows))]
    {
        let mut uri = String::from("file://");
        push_percent_encoded(&mut uri, path.as_os_str().as_encoded_bytes(), false);
        uri
    }
}

fn format_local_path(path: &Path) -> String {
    let absolute = absolute_path(path);
    let bytes = absolute.as_os_str().as_encoded_bytes();
    let needs_uri = bytes.iter().any(|&byte| byte == b'\r' || byte == b'\n')
        || match absolute.to_str() {
            Some(text) => text.trim() != text || text.contains("://"),
            None => true,
        };
    if needs_uri {
        encode_file_uri(&absolute)
    } else {
        absolute.to_string_lossy().into_owned()
    }
}

fn format_m3u_time(seconds: f64) -> String {
    if seconds == 0.0 {
        "0".to_string()
    } else {
        format!("{seconds}")
    }
}

/// Serialize queue entries as an extended M3U playlist.
pub fn format_m3u(items: &[PlaylistItem]) -> String {
    let mut output = String::from("#EXTM3U\n");
    for item in items {
        let duration = match item.duration_secs {
            Some(secs) if secs.is_finite() && secs >= 0.0 => secs.round() as i64,
            _ => -1,
        };
        let title = item.title.replace(['\r', '\n'], " ");
        output.push_str(&format!("#EXTINF:{duration},{title}\n"));
        // VLC-compatible input options preserve CUE playback ranges without
        // breaking standard M3U readers, which ignore unknown comments.
        if let Some(start) = item
            .start_secs
            .filter(|value| value.is_finite() && *value >= 0.0)
        {
            output.push_str(&format!(
                "#EXTVLCOPT:start-time={}\n",
                format_m3u_time(start)
            ));
        }
        if let Some(end) = item
            .end_secs
            .filter(|value| value.is_finite() && *value >= 0.0)
        {
            output.push_str(&format!("#EXTVLCOPT:stop-time={}\n", format_m3u_time(end)));
        }
        match &item.source {
            MediaSource::LocalPath(path) => {
                output.push_str(&format_local_path(path));
            }
            MediaSource::Uri(uri) => output.push_str(uri),
            MediaSource::FileDescriptor { display_name, .. } => {
                output.push_str(&format!("fd://{display_name}"));
            }
        }
        output.push('\n');
    }
    output
}

fn has_extension_in(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            extensions.iter().any(|candidate| *candidate == lower)
        })
        .unwrap_or(false)
}

/// Scan `dir` (non-recursively) for supported media files, sorted naturally
/// by lowercase file name.
pub fn find_media_in_dir(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && is_media_path(path))
        .collect();
    sort_paths(&mut files);
    files
}

/// Return every supported media file in the same directory as `media`,
/// including `media` itself when it still exists on disk.
pub fn discover_siblings(media: &Path) -> Vec<PathBuf> {
    let Some(parent) = media.parent() else {
        return Vec::new();
    };
    let dir = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let mut files = find_media_in_dir(dir);
    if files.is_empty() && is_media_path(media) && media.is_file() {
        files.push(media.to_path_buf());
    } else if media.is_file() && is_media_path(media) {
        let canonical = std::fs::canonicalize(media).ok();
        let present = files.iter().any(|candidate| {
            candidate == media
                || (canonical.is_some() && std::fs::canonicalize(candidate).ok() == canonical)
        });
        if !present {
            files.push(media.to_path_buf());
            sort_paths(&mut files);
        }
    }
    files
}

/// Discover external subtitle files next to `media`.
///
/// Matches both exact sidecars (`movie.srt`) and language/fuzzy sidecars
/// (`movie.en.srt`, `movie.zh-hans.ass`, `movie.forced.ass`).
pub fn discover_external_subtitles(media: &Path) -> Vec<PathBuf> {
    let Some(file_name) = media.file_name().and_then(|n| n.to_str()) else {
        return Vec::new();
    };
    let Some(parent) = media.parent() else {
        return Vec::new();
    };
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let Some(stem) = media.file_stem().and_then(|s| s.to_str()) else {
        return Vec::new();
    };
    let stem_lower = stem.to_ascii_lowercase();
    let self_lower = file_name.to_ascii_lowercase();
    let _ = self_lower;
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let mut subtitles: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            if !path.is_file() || !is_subtitle_path(path) {
                return false;
            }
            let Some(candidate_stem) = path.file_stem().and_then(|s| s.to_str()) else {
                return false;
            };
            let candidate_lower = candidate_stem.to_ascii_lowercase();
            candidate_lower == stem_lower
                || candidate_lower.starts_with(&format!("{stem_lower}."))
                || candidate_lower.starts_with(&format!("{stem_lower}_"))
                || candidate_lower.starts_with(&format!("{stem_lower}-"))
        })
        .collect();
    sort_paths(&mut subtitles);
    subtitles
}

fn sort_paths(paths: &mut [PathBuf]) {
    paths.sort_by(|a, b| {
        let a_name = a
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        let b_name = b
            .file_name()
            .map(|n| n.to_string_lossy().to_ascii_lowercase())
            .unwrap_or_default();
        a_name.cmp(&b_name).then_with(|| a.cmp(b))
    });
}

fn compare_duration_asc(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.partial_cmp(&b).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

fn compare_duration_desc(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => b.partial_cmp(&a).unwrap_or(Ordering::Equal),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// Small deterministic xorshift RNG so shuffle ordering is testable and
/// dependency-free across platforms.
#[derive(Debug, Clone)]
struct XorShift64(u64);

impl XorShift64 {
    fn new(seed: u64) -> Self {
        Self(if seed == 0 {
            0x9E37_79B9_7F4A_7C15
        } else {
            seed
        })
    }

    fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    fn below(&mut self, bound: usize) -> usize {
        debug_assert!(bound > 0);
        (self.next_u64() % bound as u64) as usize
    }
}

fn seed_from_clock() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0xA5A5_5A5A_1234_5678)
}

/// Upper bound for shuffle history so normal playback cannot grow memory
/// without limit. Older entries are dropped first.
const MAX_SHUFFLE_HISTORY: usize = 100;

/// Stack-allocated snapshot of queue navigation state used to roll back a
/// failed same-source CUE seek without cloning playlist items or allocating.
pub(crate) struct PlaylistNavigationCheckpoint {
    current_index: Option<usize>,
    rng_state: u64,
    history_len: usize,
    history: [usize; MAX_SHUFFLE_HISTORY],
}

/// Ordered playback queue with cursor, repeat/shuffle behavior and shuffle
/// history for "previous".
#[derive(Debug, Clone)]
pub struct Playlist {
    items: Vec<PlaylistItem>,
    current_index: Option<usize>,
    repeat: RepeatMode,
    rng: XorShift64,
    /// Previously played indices (most recent last) used by Shuffle "previous".
    history: Vec<usize>,
}

impl Default for Playlist {
    fn default() -> Self {
        Self::new()
    }
}

impl Playlist {
    pub fn new() -> Self {
        Self::with_seed(seed_from_clock())
    }

    /// Construct a playlist with a deterministic RNG seed (tests).
    pub fn with_seed(seed: u64) -> Self {
        Self {
            items: Vec::new(),
            current_index: None,
            repeat: RepeatMode::Off,
            rng: XorShift64::new(seed),
            history: Vec::new(),
        }
    }

    pub fn items(&self) -> &[PlaylistItem] {
        &self.items
    }

    pub fn items_mut(&mut self) -> &mut [PlaylistItem] {
        &mut self.items
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn current_index(&self) -> Option<usize> {
        self.current_index
    }

    pub fn current(&self) -> Option<&PlaylistItem> {
        self.current_index.and_then(|index| self.items.get(index))
    }

    pub fn get(&self, index: usize) -> Option<&PlaylistItem> {
        self.items.get(index)
    }

    pub fn repeat_mode(&self) -> RepeatMode {
        self.repeat
    }

    pub fn set_repeat_mode(&mut self, mode: RepeatMode) {
        self.repeat = mode;
    }

    pub fn cycle_repeat_mode(&mut self) -> RepeatMode {
        self.repeat = self.repeat.next();
        self.repeat
    }

    /// Replace the whole queue. The cursor is reset.
    pub fn set_items(&mut self, items: Vec<PlaylistItem>) {
        self.items = items;
        self.current_index = None;
        self.history.clear();
    }

    pub fn push(&mut self, item: PlaylistItem) -> usize {
        self.items.push(item);
        self.items.len() - 1
    }

    pub fn extend(&mut self, items: impl IntoIterator<Item = PlaylistItem>) {
        self.items.extend(items);
    }

    pub fn clear(&mut self) {
        self.items.clear();
        self.current_index = None;
        self.history.clear();
    }

    fn record_history(&mut self, index: usize) {
        if self.history.len() >= MAX_SHUFFLE_HISTORY {
            self.history
                .drain(..=self.history.len() - MAX_SHUFFLE_HISTORY);
        }
        self.history.push(index);
    }

    /// Capture cursor, shuffle history and RNG state for rollback after a
    /// failed same-source seek dispatch.
    pub(crate) fn navigation_checkpoint(&self) -> PlaylistNavigationCheckpoint {
        let history_len = self.history.len().min(MAX_SHUFFLE_HISTORY);
        let mut history = [0usize; MAX_SHUFFLE_HISTORY];
        history[..history_len].copy_from_slice(&self.history[..history_len]);
        PlaylistNavigationCheckpoint {
            current_index: self.current_index,
            rng_state: self.rng.0,
            history_len,
            history,
        }
    }

    /// Restore navigation state captured before a failed same-source seek.
    pub(crate) fn restore_navigation(&mut self, checkpoint: &PlaylistNavigationCheckpoint) {
        self.current_index = checkpoint.current_index;
        self.rng.0 = checkpoint.rng_state;
        self.history.clear();
        self.history
            .extend_from_slice(&checkpoint.history[..checkpoint.history_len]);
    }

    /// Select an index as the current entry, recording shuffle history.
    pub fn select(&mut self, index: usize) -> Option<usize> {
        if index >= self.items.len() {
            return None;
        }
        if self.current_index != Some(index)
            && let Some(previous) = self.current_index
        {
            self.record_history(previous);
        }
        self.current_index = Some(index);
        Some(index)
    }

    /// Remove an entry and keep the cursor pointing at the same media when
    /// possible. Returns the removed item.
    pub fn remove(&mut self, index: usize) -> Option<PlaylistItem> {
        if index >= self.items.len() {
            return None;
        }
        let removed = self.items.remove(index);
        self.current_index = match self.current_index {
            Some(current) if current == index => {
                if self.items.is_empty() {
                    None
                } else if index >= self.items.len() {
                    Some(self.items.len() - 1)
                } else {
                    Some(index)
                }
            }
            Some(current) if current > index => Some(current - 1),
            other => other,
        };
        self.history.retain(|&h| h != index);
        for h in &mut self.history {
            if *h > index {
                *h -= 1;
            }
        }
        Some(removed)
    }

    /// Reorder an entry (drag-and-drop in the playlist sidebar), keeping the
    /// cursor on the same media item.
    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        let len = self.items.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        let remap = |index: usize| -> usize {
            if index == from {
                to
            } else if from < to && index > from && index <= to {
                index - 1
            } else if from > to && index >= to && index < from {
                index + 1
            } else {
                index
            }
        };
        self.current_index = self.current_index.map(remap);
        for h in &mut self.history {
            *h = remap(*h);
        }
        true
    }

    /// Called when the current media reached EOF. Applies repeat/shuffle rules
    /// and moves the cursor to the entry that should play next.
    pub fn next_after_end(&mut self) -> Option<usize> {
        if self.items.is_empty() {
            return None;
        }
        let len = self.items.len();
        match self.repeat {
            RepeatMode::RepeatOne => {
                let index = self.current_index.unwrap_or(0).min(len - 1);
                self.current_index = Some(index);
                Some(index)
            }
            RepeatMode::RepeatAll => {
                let index = match self.current_index {
                    Some(current) => (current + 1) % len,
                    None => 0,
                };
                self.select(index)
            }
            RepeatMode::Shuffle => self.pick_shuffle(None),
            RepeatMode::Off => {
                let index = match self.current_index {
                    Some(current) if current + 1 < len => current + 1,
                    Some(_) => return None,
                    None => 0,
                };
                self.select(index)
            }
        }
    }

    /// Manual "next" action. Unlike auto-advance, RepeatOne moves on to the
    /// following item.
    pub fn next_manual(&mut self) -> Option<usize> {
        if self.items.is_empty() {
            return None;
        }
        let len = self.items.len();
        match self.repeat {
            RepeatMode::Shuffle => self.pick_shuffle(None),
            RepeatMode::RepeatAll | RepeatMode::RepeatOne => {
                let index = match self.current_index {
                    Some(current) => (current + 1) % len,
                    None => 0,
                };
                self.select(index)
            }
            RepeatMode::Off => {
                let index = match self.current_index {
                    Some(current) if current + 1 < len => current + 1,
                    Some(_) => return None,
                    None => 0,
                };
                self.select(index)
            }
        }
    }

    /// Manual "previous" action. In shuffle mode this walks back through the
    /// shuffle history.
    pub fn previous_manual(&mut self) -> Option<usize> {
        if self.items.is_empty() {
            return None;
        }
        let len = self.items.len();
        if self.repeat == RepeatMode::Shuffle {
            while let Some(previous) = self.history.pop() {
                if previous < len && self.current_index != Some(previous) {
                    self.current_index = Some(previous);
                    return Some(previous);
                }
            }
            return self.pick_shuffle(None);
        }
        let current = self.current_index.unwrap_or(0).min(len - 1);
        if current > 0 {
            self.select(current - 1)
        } else if self.repeat == RepeatMode::RepeatAll {
            self.select(len - 1)
        } else {
            None
        }
    }

    /// Pick a random index different from `avoid` (and from the current entry
    /// when there is more than one item).
    fn pick_shuffle(&mut self, avoid: Option<usize>) -> Option<usize> {
        let len = self.items.len();
        if len == 0 {
            return None;
        }
        if len == 1 {
            self.current_index = Some(0);
            return Some(0);
        }
        let current = self.current_index;
        let mut chosen = self.rng.below(len);
        for _ in 0..8 {
            let conflicts_current = Some(chosen) == current && current != avoid;
            let conflicts_avoid = Some(chosen) == avoid && avoid != current;
            if !conflicts_current && !conflicts_avoid {
                break;
            }
            chosen = (chosen + 1 + self.rng.below(len - 1)) % len;
        }
        if Some(chosen) == current && avoid != current {
            chosen = (chosen + 1) % len;
        }
        if let Some(previous) = current
            && previous != chosen
        {
            self.record_history(previous);
        }
        self.current_index = Some(chosen);
        Some(chosen)
    }

    /// Sort the queue while keeping `current_index` pointing at the same
    /// entry (even when duplicate titles/durations exist).
    pub fn sort_by(&mut self, sort_by: QueueSortBy) {
        let len = self.items.len();
        if len == 0 {
            return;
        }
        let old_current = self.current_index;
        let mut indexed: Vec<(usize, PlaylistItem)> = std::mem::take(&mut self.items)
            .into_iter()
            .enumerate()
            .collect();
        indexed.sort_by(|(_, a), (_, b)| match sort_by {
            QueueSortBy::TitleAsc => a
                .title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.title.cmp(&b.title)),
            QueueSortBy::TitleDesc => b
                .title
                .to_lowercase()
                .cmp(&a.title.to_lowercase())
                .then_with(|| b.title.cmp(&a.title)),
            QueueSortBy::DurationAsc => compare_duration_asc(a.duration_secs, b.duration_secs)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
            QueueSortBy::DurationDesc => compare_duration_desc(a.duration_secs, b.duration_secs)
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase())),
        });
        self.current_index = old_current.and_then(|current| {
            indexed
                .iter()
                .position(|(original, _)| *original == current)
        });
        self.items = indexed.into_iter().map(|(_, item)| item).collect();
        self.history.clear();
    }

    /// Reverse the queue order, remapping the cursor to the same item.
    pub fn reverse(&mut self) {
        if self.items.is_empty() {
            self.history.clear();
            return;
        }
        let len = self.items.len();
        self.items.reverse();
        self.current_index = self.current_index.map(|index| len - 1 - index);
        self.history.clear();
    }

    /// Remove duplicate entries (same media source), keeping the first
    /// occurrence and preserving the cursor on the kept copy. Returns the
    /// number of removed entries.
    pub fn deduplicate(&mut self) -> usize {
        let old_len = self.items.len();
        if old_len <= 1 {
            return 0;
        }
        let old_current = self.current_index;
        type DedupKey = (MediaSource, Option<u64>, Option<u64>);
        let dedup_key = |item: &PlaylistItem| -> DedupKey {
            (
                item.source.clone(),
                item.start_secs.map(f64::to_bits),
                item.end_secs.map(f64::to_bits),
            )
        };
        let mut seen: HashSet<DedupKey> = HashSet::new();
        let mut key_to_new: HashMap<DedupKey, usize> = HashMap::new();
        let mut old_to_new: HashMap<usize, usize> = HashMap::new();
        let mut kept = Vec::with_capacity(old_len);
        for (old_index, item) in std::mem::take(&mut self.items).into_iter().enumerate() {
            let key = dedup_key(&item);
            if seen.insert(key.clone()) {
                let new_index = kept.len();
                key_to_new.insert(key, new_index);
                old_to_new.insert(old_index, new_index);
                kept.push(item);
            } else if let Some(&new_index) = key_to_new.get(&key) {
                old_to_new.insert(old_index, new_index);
            }
        }
        let removed = old_len - kept.len();
        self.items = kept;
        self.current_index = old_current.and_then(|index| old_to_new.get(&index).copied());
        self.history.clear();
        removed
    }

    /// Index of `source` in the queue, if present.
    pub fn index_of(&self, source: &MediaSource) -> Option<usize> {
        self.items.iter().position(|item| &item.source == source)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str) -> PlaylistItem {
        PlaylistItem::new(MediaSource::LocalPath(PathBuf::from(format!(
            "/media/{name}"
        ))))
    }

    fn playlist(names: &[&str], repeat: RepeatMode) -> Playlist {
        let mut playlist = Playlist::with_seed(42);
        playlist.set_items(names.iter().map(|name| item(name)).collect());
        playlist.set_repeat_mode(repeat);
        playlist
    }

    #[test]
    fn extension_filtering() {
        assert!(is_media_path(Path::new("/a/b.MKV")));
        assert!(is_media_path(Path::new("song.flac")));
        assert!(!is_media_path(Path::new("notes.txt")));
        assert!(!is_media_path(Path::new("noext")));
        assert!(is_subtitle_path(Path::new("movie.zh.srt")));
        assert!(is_subtitle_path(Path::new("movie.ASS")));
        assert!(!is_subtitle_path(Path::new("movie.mp4")));
    }

    #[test]
    fn queue_operations_keep_cursor_consistent() {
        let mut playlist = playlist(&["a.mp4", "b.mp4", "c.mp4", "d.mp4"], RepeatMode::Off);
        assert_eq!(playlist.select(2), Some(2));
        assert_eq!(playlist.current().unwrap().title, "c.mp4");
        assert_eq!(playlist.select(9), None);

        // Remove before current -> cursor shifts down but still points at c.mp4.
        let removed = playlist.remove(0).unwrap();
        assert_eq!(removed.title, "a.mp4");
        assert_eq!(playlist.current_index(), Some(1));
        assert_eq!(playlist.current().unwrap().title, "c.mp4");

        // Move current to the front.
        assert!(playlist.move_item(1, 0));
        assert_eq!(playlist.current_index(), Some(0));
        assert_eq!(playlist.current().unwrap().title, "c.mp4");
        assert_eq!(
            playlist
                .items()
                .iter()
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            vec!["c.mp4", "b.mp4", "d.mp4"]
        );

        // Move another item in front of the current one.
        assert!(playlist.move_item(2, 0));
        assert_eq!(playlist.current_index(), Some(1));
        assert_eq!(playlist.current().unwrap().title, "c.mp4");
        assert!(!playlist.move_item(0, 99));

        // Removing the current entry advances to the next one.
        playlist.remove(1);
        assert_eq!(playlist.current().unwrap().title, "b.mp4");
        playlist.remove(0);
        playlist.remove(0);
        assert!(playlist.is_empty());
        assert_eq!(playlist.current_index(), None);
    }

    #[test]
    fn repeat_off_advances_then_stops() {
        let mut playlist = playlist(&["a", "b", "c"], RepeatMode::Off);
        assert_eq!(playlist.next_after_end(), Some(0));
        assert_eq!(playlist.next_after_end(), Some(1));
        assert_eq!(playlist.next_after_end(), Some(2));
        assert_eq!(playlist.next_after_end(), None);
        // Cursor stays on the last item.
        assert_eq!(playlist.current_index(), Some(2));
        assert_eq!(playlist.next_manual(), None);
    }

    #[test]
    fn repeat_one_repeats_on_eof_but_manual_next_advances() {
        let mut playlist = playlist(&["a", "b", "c"], RepeatMode::RepeatOne);
        playlist.select(1);
        assert_eq!(playlist.next_after_end(), Some(1));
        assert_eq!(playlist.next_after_end(), Some(1));
        assert_eq!(playlist.next_manual(), Some(2));
        assert_eq!(playlist.next_after_end(), Some(2));
    }

    #[test]
    fn repeat_all_wraps_both_directions() {
        let mut playlist = playlist(&["a", "b", "c"], RepeatMode::RepeatAll);
        playlist.select(2);
        assert_eq!(playlist.next_after_end(), Some(0));
        assert_eq!(playlist.next_manual(), Some(1));
        assert_eq!(playlist.previous_manual(), Some(0));
        assert_eq!(playlist.previous_manual(), Some(2));
    }

    #[test]
    fn mode_cycles_through_all_variants() {
        assert_eq!(RepeatMode::Off.next(), RepeatMode::RepeatAll);
        assert_eq!(RepeatMode::RepeatAll.next(), RepeatMode::RepeatOne);
        assert_eq!(RepeatMode::RepeatOne.next(), RepeatMode::Shuffle);
        assert_eq!(RepeatMode::Shuffle.next(), RepeatMode::Off);
    }

    #[test]
    fn shuffle_never_repeats_current_until_exhausted() {
        let mut playlist = playlist(&["a", "b", "c", "d", "e", "f"], RepeatMode::Shuffle);
        playlist.select(0);
        let mut current = 0usize;
        let mut visited = std::collections::BTreeSet::new();
        visited.insert(current);
        for _ in 0..200 {
            let next = playlist.next_after_end().unwrap();
            assert_ne!(next, current, "shuffle must change the track");
            assert_eq!(playlist.current_index(), Some(next));
            current = next;
            visited.insert(current);
        }
        // Over 200 steps every track must have been visited.
        assert_eq!(
            visited.into_iter().collect::<Vec<_>>(),
            vec![0, 1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn shuffle_previous_walks_history() {
        let mut playlist = playlist(&["a", "b", "c", "d", "e"], RepeatMode::Shuffle);
        playlist.select(0);
        let first = playlist.next_after_end().unwrap();
        assert_ne!(first, 0);
        let second = playlist.next_after_end().unwrap();
        assert_ne!(second, first);
        assert_eq!(playlist.previous_manual(), Some(first));
        assert_eq!(playlist.current_index(), Some(first));
        assert_eq!(playlist.previous_manual(), Some(0));
        assert_eq!(playlist.current_index(), Some(0));
        // Moving forward again should not immediately return to the same item.
        let next_again = playlist.next_after_end().unwrap();
        assert_ne!(next_again, 0);
    }

    #[test]
    fn shuffle_single_item_stays_put() {
        let mut playlist = playlist(&["only"], RepeatMode::Shuffle);
        playlist.select(0);
        assert_eq!(playlist.next_after_end(), Some(0));
        assert_eq!(playlist.next_after_end(), Some(0));
        assert_eq!(playlist.previous_manual(), Some(0));
    }

    #[test]
    fn sibling_media_and_subtitle_discovery() {
        let dir = tempfile::tempdir().unwrap();
        for name in [
            "Movie.2024.mkv",
            "movie.2024.srt",
            "movie.2024.zh-hans.ass",
            "movie.2024.en.vtt",
            "movie.2024.forced.ssa",
            "song.flac",
            "Soundtrack.MP3",
            "clip.mp4",
            "movie.2024.txt",
            "movie.2024.png",
            "unrelated.srt",
        ] {
            std::fs::write(dir.path().join(name), b"x").unwrap();
        }
        let media = dir.path().join("Movie.2024.mkv");
        let media_canon = std::fs::canonicalize(&media).unwrap();

        let siblings: Vec<String> = discover_siblings(&media)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            siblings,
            vec!["clip.mp4", "Movie.2024.mkv", "song.flac", "Soundtrack.MP3"]
        );
        let sibling_canon: Vec<PathBuf> = discover_siblings(&media)
            .into_iter()
            .map(|p| std::fs::canonicalize(&p).unwrap())
            .collect();
        assert!(sibling_canon.contains(&media_canon));

        let subs: Vec<String> = discover_external_subtitles(&media)
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            subs,
            vec![
                "movie.2024.en.vtt",
                "movie.2024.forced.ssa",
                "movie.2024.srt",
                "movie.2024.zh-hans.ass",
            ]
        );

        // A different stem does not pick up unrelated subtitles.
        let other = dir.path().join("clip.mp4");
        assert!(discover_external_subtitles(&other).is_empty());
        // Missing directories/files degrade gracefully.
        assert!(discover_siblings(Path::new("/nonexistent/dir/a.mp4")).is_empty());
        assert!(discover_external_subtitles(Path::new("/nonexistent/dir/a.mp4")).is_empty());
    }

    #[test]
    fn find_media_in_directory() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("b.webm"), b"x").unwrap();
        std::fs::write(dir.path().join("A.mp4"), b"x").unwrap();
        std::fs::write(dir.path().join("readme.md"), b"x").unwrap();
        std::fs::create_dir(dir.path().join("nested.mp4")).unwrap();
        let names: Vec<String> = find_media_in_dir(dir.path())
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["A.mp4", "b.webm"]);
    }

    #[test]
    fn playlist_item_titles() {
        let from_path =
            PlaylistItem::new(MediaSource::LocalPath(PathBuf::from("/videos/My Film.mkv")));
        assert_eq!(from_path.title, "My Film.mkv");
        let explicit = PlaylistItem::with_title(
            MediaSource::Uri("https://radio.example/stream".into()),
            "Radio",
        );
        assert_eq!(explicit.title, "Radio");
    }

    #[test]
    fn playlist_extension_detection() {
        assert!(is_playlist_path(Path::new("mix.M3U")));
        assert!(is_playlist_path(Path::new("stream.m3u8")));
        assert!(!is_playlist_path(Path::new("movie.mp4")));
        assert_eq!(PLAYLIST_EXTENSIONS, &["m3u", "m3u8"]);
    }

    #[test]
    fn windows_uri_helpers_handle_drive_unc_and_percent_encoding() {
        assert!(has_windows_drive_prefix(r"C:\Users\me"));
        assert!(has_windows_drive_prefix("c:/Users/me"));
        assert!(!has_windows_drive_prefix("/C:/Users/me"));
        assert!(!has_windows_drive_prefix("\\\\server\\share"));

        assert_eq!(
            encode_windows_file_uri(r"C:\Users\me\clip 1.mp4"),
            "file:///C:/Users/me/clip%201.mp4"
        );
        assert_eq!(
            encode_windows_file_uri("C:/Users/me/电影 1.mp4"),
            "file:///C:/Users/me/%E7%94%B5%E5%BD%B1%201.mp4"
        );
        assert_eq!(
            encode_windows_file_uri(r"\\server\share\clip 1.mp4"),
            "file:////server/share/clip%201.mp4"
        );

        assert_eq!(
            local_file_uri_path_for("/C:/Users/me/My%20Movie.mp4", true),
            Some("C:/Users/me/My%20Movie.mp4")
        );
        assert_eq!(
            local_file_uri_path_for("/C:/Users/me/My%20Movie.mp4", false),
            Some("/C:/Users/me/My%20Movie.mp4")
        );
        assert_eq!(
            local_file_uri_path_for("localhost/C:/Users/me/a.mp4", true),
            Some("C:/Users/me/a.mp4")
        );
        assert_eq!(
            local_file_uri_path_for("localhost/tmp/a.mp4", true),
            Some("/tmp/a.mp4")
        );
        assert_eq!(
            local_file_uri_path_for("//server/share/a.mp4", true),
            Some("//server/share/a.mp4")
        );
        assert_eq!(local_file_uri_path_for("remotehost/C:/a.mp4", true), None);
        assert_eq!(
            local_file_uri_path_for("localhost.example/a.mp4", true),
            None
        );

        assert_eq!(
            normalize_windows_local_path("C:/Users/me/My Movie.mp4"),
            r"C:\Users\me\My Movie.mp4"
        );
        assert_eq!(
            normalize_windows_local_path("//server/share/a.mp4"),
            r"\\server\share\a.mp4"
        );
        assert_eq!(normalize_windows_local_path("/tmp/a.mp4"), "/tmp/a.mp4");
    }

    #[cfg(windows)]
    #[test]
    fn encode_file_uri_emits_windows_drive_uri() {
        assert_eq!(
            encode_file_uri(Path::new(r"C:\Users\me\clip 1.mp4")),
            "file:///C:/Users/me/clip%201.mp4"
        );
    }

    #[test]
    fn parse_m3u_handles_bom_comments_extinf_relative_paths_and_uris() {
        let content = "\u{feff}#EXTM3U\r\n# a comment\r\n\r\n#EXTINF:125.4,First Song\r\nrelative/a.flac\r\n#EXTINF:-1,Live Stream\r\nhttps://example.com/live.m3u8\r\n#EXTINF:bad,Local File\r\nfile:///tmp/movie.mkv\r\n/abs/path.mp3\r\n#EXTINF:0,Zero\r\n#EXTINF:30.6,Second Song\r\nsub/b.mp4\r\n";
        let base = Path::new("/library");
        let items = parse_m3u(content, Some(base));
        assert_eq!(items.len(), 5);

        assert_eq!(
            items[0].source,
            MediaSource::LocalPath(PathBuf::from("/library/relative/a.flac"))
        );
        assert_eq!(items[0].title, "First Song");
        assert_eq!(items[0].duration_secs, Some(125.4));

        assert_eq!(
            items[1].source,
            MediaSource::Uri("https://example.com/live.m3u8".into())
        );
        assert_eq!(items[1].title, "Live Stream");
        assert_eq!(items[1].duration_secs, None);

        assert_eq!(
            items[2].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/movie.mkv"))
        );
        assert_eq!(items[2].title, "Local File");
        assert_eq!(items[2].duration_secs, None);

        assert_eq!(
            items[3].source,
            MediaSource::LocalPath(PathBuf::from("/abs/path.mp3"))
        );
        assert_eq!(items[3].title, "path.mp3");
        assert_eq!(items[3].duration_secs, None);

        assert_eq!(
            items[4].source,
            MediaSource::LocalPath(PathBuf::from("/library/sub/b.mp4"))
        );
        assert_eq!(items[4].title, "Second Song");
        assert_eq!(items[4].duration_secs, Some(30.6));
    }

    #[test]
    fn parse_m3u_decodes_local_file_uris() {
        let content = "#EXTM3U\n\
file:///tmp/My%20Song.mp3\n\
file://localhost/tmp/a%23b%25c.mp3\n\
FILE://LOCALHOST/tmp/Upper%20Case.mp3\n\
file:///tmp/%E7%94%B5%E5%BD%B1.mkv\n\
file:///tmp/a+b%2Bc.mp3\n\
file:///tmp/100%zz%2.mp3\n";
        let items = parse_m3u(content, None);
        assert_eq!(items.len(), 6);
        assert_eq!(
            items[0].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/My Song.mp3"))
        );
        assert_eq!(items[0].title, "My Song.mp3");
        assert_eq!(
            items[1].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/a#b%c.mp3"))
        );
        assert_eq!(
            items[2].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/Upper Case.mp3"))
        );
        assert_eq!(
            items[3].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/电影.mkv"))
        );
        assert_eq!(
            items[4].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/a+b+c.mp3"))
        );
        assert_eq!(
            items[5].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/100%zz%2.mp3"))
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            let decoded = parse_m3u("file:///tmp/%FFmovie.mkv\n", None);
            match &decoded[0].source {
                MediaSource::LocalPath(path) => {
                    assert_eq!(path.as_os_str().as_bytes(), b"/tmp/\xffmovie.mkv");
                }
                other => panic!("unexpected source: {other:?}"),
            }
        }
    }

    #[test]
    fn parse_m3u_preserves_plain_paths_network_urls_and_remote_file_uris() {
        let content = "#EXTM3U\n\
/abs/My Song.mp3\n\
relative/a%20b.flac\n\
https://example.com/live%20stream.m3u8?x=a+b\n\
file://media.example.com/share/song.mp3\n\
file://localhost.example/tmp/song.mp3\n\
file://localhost\n";
        let base = Path::new("/library");
        let items = parse_m3u(content, Some(base));
        assert_eq!(items.len(), 6);
        assert_eq!(
            items[0].source,
            MediaSource::LocalPath(PathBuf::from("/abs/My Song.mp3"))
        );
        assert_eq!(
            items[1].source,
            MediaSource::LocalPath(PathBuf::from("/library/relative/a%20b.flac"))
        );
        assert_eq!(
            items[2].source,
            MediaSource::Uri("https://example.com/live%20stream.m3u8?x=a+b".into())
        );
        assert_eq!(
            items[3].source,
            MediaSource::Uri("file://media.example.com/share/song.mp3".into())
        );
        assert_eq!(
            items[4].source,
            MediaSource::Uri("file://localhost.example/tmp/song.mp3".into())
        );
        assert_eq!(items[5].source, MediaSource::LocalPath(PathBuf::from("/")));
    }

    #[test]
    fn format_m3u_emits_extm3u_absolute_paths_uris_and_round_trips() {
        let dir = tempfile::tempdir().unwrap();
        let local = dir.path().join("movie.mkv");
        std::fs::write(&local, b"x").unwrap();
        let canonical = std::fs::canonicalize(&local).unwrap();
        let items = vec![
            PlaylistItem {
                source: MediaSource::LocalPath(local.clone()),
                title: "Movie".into(),
                duration_secs: Some(90.6),
                start_secs: None,
                end_secs: None,
            },
            PlaylistItem {
                source: MediaSource::Uri("https://example.com/stream.m3u8?token=abc".into()),
                title: "Radio".into(),
                duration_secs: None,
                start_secs: None,
                end_secs: None,
            },
        ];
        let text = format_m3u(&items);
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines[0], "#EXTM3U");
        assert_eq!(lines[1], "#EXTINF:91,Movie");
        assert_eq!(lines[2], canonical.to_string_lossy());
        assert_eq!(lines[3], "#EXTINF:-1,Radio");
        assert_eq!(lines[4], "https://example.com/stream.m3u8?token=abc");
        assert!(text.ends_with('\n'));

        let parsed = parse_m3u(&text, None);
        assert_eq!(parsed.len(), 2);
        assert_eq!(parsed[0].source, MediaSource::LocalPath(canonical));
        assert_eq!(parsed[0].title, "Movie");
        assert_eq!(parsed[0].duration_secs, Some(91.0));
        assert_eq!(
            parsed[1].source,
            MediaSource::Uri("https://example.com/stream.m3u8?token=abc".into())
        );
        assert_eq!(parsed[1].title, "Radio");
        assert_eq!(parsed[1].duration_secs, None);
    }
    #[test]
    fn local_paths_containing_scheme_separator_round_trip_as_file_uris() {
        let raw = parse_m3u("/tmp/a://b.mp3\n", None);
        assert_eq!(raw.len(), 1);
        assert_eq!(
            raw[0].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/a://b.mp3"))
        );

        let temp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(temp.path()).unwrap();
        let path = root.join("a://b.mp3");
        let item = PlaylistItem::with_title(MediaSource::LocalPath(path.clone()), "Nested");
        let text = format_m3u(&[item]);
        let location = text.lines().nth(2).unwrap();
        assert!(location.starts_with("file://"), "{location:?}");
        assert!(location.contains("a%3A//b.mp3"), "{location:?}");
        let parsed = parse_m3u(&text, None);
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].source, MediaSource::LocalPath(path));

        let remote = parse_m3u(
            "file://media.example.com/share/song.mp3\nfile:///tmp/a%3A//b.mp3\n",
            None,
        );
        assert_eq!(
            remote[0].source,
            MediaSource::Uri("file://media.example.com/share/song.mp3".into())
        );
        assert_eq!(
            remote[1].source,
            MediaSource::LocalPath(PathBuf::from("/tmp/a://b.mp3"))
        );
    }

    #[test]
    fn format_m3u_round_trips_local_paths_with_line_breaks_as_file_uris() {
        let temp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(temp.path()).unwrap();
        let cases = [
            ("lf", "a\nb.mp3", "a%0Ab.mp3"),
            ("cr", "c\rd.mp3", "c%0Dd.mp3"),
            ("crlf", "e\r\nf.mp3", "e%0D%0Af.mp3"),
            (
                "mixed",
                "100% 电影\r\n%0A.mp3",
                "100%25%20%E7%94%B5%E5%BD%B1%0D%0A%250A.mp3",
            ),
        ];
        let mut sources = Vec::new();
        let mut expected_fragments = Vec::new();
        for (_, name, fragment) in cases {
            sources.push(MediaSource::LocalPath(root.join(name)));
            expected_fragments.push(fragment);
        }
        let plain_path = root.join("plain.mp3");
        sources.push(MediaSource::LocalPath(plain_path.clone()));
        let network_url = "https://example.com/live%20stream.m3u8?token=a%2Bb+c";
        sources.push(MediaSource::Uri(network_url.into()));

        let items: Vec<PlaylistItem> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                PlaylistItem::with_title(source.clone(), format!("Track {index}"))
            })
            .collect();
        let text = format_m3u(&items);
        assert_eq!(text.lines().count(), 1 + items.len() * 2);
        assert_eq!(text.matches("#EXTINF:").count(), items.len());

        let lines: Vec<&str> = text.lines().collect();
        for (index, fragment) in expected_fragments.iter().enumerate() {
            let location = lines[2 + index * 2];
            assert!(
                location.starts_with("file://"),
                "expected file URI at {index}: {location:?}"
            );
            assert!(
                location.ends_with(fragment),
                "expected fragment {fragment:?} at {index}: {location:?}"
            );
        }
        assert_eq!(lines[2 + cases.len() * 2], plain_path.to_string_lossy());
        assert_eq!(lines[2 + (cases.len() + 1) * 2], network_url);

        let parsed = parse_m3u(&text, None);
        assert_eq!(parsed.len(), items.len());
        for (parsed_item, source) in parsed.iter().zip(&sources) {
            assert_eq!(&parsed_item.source, source);
        }

        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt;
            let path = PathBuf::from(std::ffi::OsString::from_vec(
                b"/tmp/bad\xff\r\nname%20.mp3".to_vec(),
            ));
            let items = vec![PlaylistItem::with_title(
                MediaSource::LocalPath(path.clone()),
                "Bad",
            )];
            let text = format_m3u(&items);
            assert_eq!(text.lines().count(), 3);
            let parsed = parse_m3u(&text, None);
            assert_eq!(parsed.len(), 1);
            assert_eq!(parsed[0].source, MediaSource::LocalPath(path));
        }
    }

    #[cfg(unix)]
    #[test]
    fn format_m3u_round_trips_non_utf8_and_trailing_whitespace_file_uris() {
        use std::os::unix::ffi::OsStrExt;
        let imported = parse_m3u(
            "#EXTM3U\n\
file:///tmp/a%20\n\
file:///tmp/xyz%09\n\
file:///tmp/%FFmovie.mp3\n\
file:///tmp/tail%E3%80%80\n\
/tmp/plain.mp3\n\
https://example.com/live%20stream.m3u8?x=a+b\n",
            None,
        );
        assert_eq!(imported.len(), 6);
        let expected_uris = [
            "file:///tmp/a%20",
            "file:///tmp/xyz%09",
            "file:///tmp/%FFmovie.mp3",
            "file:///tmp/tail%E3%80%80",
        ];
        let sources: Vec<MediaSource> = imported.iter().map(|item| item.source.clone()).collect();
        let items: Vec<PlaylistItem> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                PlaylistItem::with_title(source.clone(), format!("Track {index}"))
            })
            .collect();
        let text = format_m3u(&items);
        assert_eq!(text.lines().count(), 1 + items.len() * 2);
        let lines: Vec<&str> = text.lines().collect();
        for (index, expected) in expected_uris.iter().enumerate() {
            assert_eq!(lines[2 + index * 2], *expected, "item {index}");
        }
        assert_eq!(lines[2 + 4 * 2], "/tmp/plain.mp3");
        assert_eq!(
            lines[2 + 5 * 2],
            "https://example.com/live%20stream.m3u8?x=a+b"
        );
        let parsed = parse_m3u(&text, None);
        assert_eq!(parsed.len(), items.len());
        for (parsed_item, source) in parsed.iter().zip(&sources) {
            assert_eq!(&parsed_item.source, source);
        }
        match &parsed[2].source {
            MediaSource::LocalPath(path) => {
                assert_eq!(path.as_os_str().as_bytes(), b"/tmp/\xffmovie.mp3");
            }
            other => panic!("unexpected source: {other:?}"),
        }
    }

    #[test]
    fn format_m3u_round_trips_all_trailing_whitespace_paths_as_file_uris() {
        let temp = tempfile::tempdir().unwrap();
        let root = std::fs::canonicalize(temp.path()).unwrap();
        let whitespace_chars: Vec<char> = (0..=0x10_FFFF)
            .filter_map(char::from_u32)
            .filter(|ch| ch.is_whitespace())
            .collect();
        for expected in [' ', '\t', '\r', '\n', '\u{00a0}', '\u{2028}', '\u{3000}'] {
            assert!(
                whitespace_chars.contains(&expected),
                "missing whitespace U+{:04X}",
                expected as u32
            );
        }
        let sources: Vec<MediaSource> = whitespace_chars
            .iter()
            .map(|ch| MediaSource::LocalPath(root.join(format!("tail{ch}"))))
            .collect();
        let items: Vec<PlaylistItem> = sources
            .iter()
            .enumerate()
            .map(|(index, source)| {
                PlaylistItem::with_title(source.clone(), format!("Track {index}"))
            })
            .collect();
        let text = format_m3u(&items);
        assert_eq!(text.lines().count(), 1 + items.len() * 2);
        let lines: Vec<&str> = text.lines().collect();
        for (index, ch) in whitespace_chars.iter().enumerate() {
            let location = lines[2 + index * 2];
            assert!(
                location.starts_with("file://"),
                "expected file URI for U+{:04X}: {location:?}",
                *ch as u32
            );
        }
        let parsed = parse_m3u(&text, None);
        assert_eq!(parsed.len(), items.len());
        for (parsed_item, source) in parsed.iter().zip(&sources) {
            assert_eq!(&parsed_item.source, source);
        }
    }

    #[test]
    fn sort_reverse_and_deduplicate_preserve_current_index() {
        let mut queue = Playlist::with_seed(7);
        let mut a = item("c.mp4");
        a.title = "charlie".into();
        a.duration_secs = Some(30.0);
        let mut b = item("a.mp4");
        b.title = "Alpha".into();
        b.duration_secs = Some(10.0);
        let mut c = item("b.mp4");
        c.title = "bravo".into();
        c.duration_secs = None;
        queue.set_items(vec![a, b, c]);
        queue.select(1);
        assert_eq!(queue.current().unwrap().title, "Alpha");

        queue.sort_by(QueueSortBy::TitleAsc);
        assert_eq!(
            queue
                .items()
                .iter()
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Alpha", "bravo", "charlie"]
        );
        assert_eq!(queue.current_index(), Some(0));
        assert_eq!(queue.current().unwrap().title, "Alpha");

        queue.sort_by(QueueSortBy::TitleDesc);
        assert_eq!(
            queue
                .items()
                .iter()
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            vec!["charlie", "bravo", "Alpha"]
        );
        assert_eq!(queue.current_index(), Some(2));
        assert_eq!(queue.current().unwrap().title, "Alpha");

        queue.sort_by(QueueSortBy::DurationAsc);
        assert_eq!(
            queue
                .items()
                .iter()
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            vec!["Alpha", "charlie", "bravo"]
        );
        assert_eq!(queue.current().unwrap().title, "Alpha");

        queue.sort_by(QueueSortBy::DurationDesc);
        assert_eq!(
            queue
                .items()
                .iter()
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            vec!["charlie", "Alpha", "bravo"]
        );
        assert_eq!(queue.current_index(), Some(1));
        assert_eq!(queue.current().unwrap().title, "Alpha");

        queue.reverse();
        assert_eq!(
            queue
                .items()
                .iter()
                .map(|i| i.title.as_str())
                .collect::<Vec<_>>(),
            vec!["bravo", "Alpha", "charlie"]
        );
        assert_eq!(queue.current_index(), Some(1));
        assert_eq!(queue.current().unwrap().title, "Alpha");

        // Duplicate entries collapse to the first kept copy while keeping the
        // cursor on the same media.
        let mut dup = queue.items()[1].clone();
        dup.title = "Alpha duplicate".into();
        let original = queue.items().to_vec();
        let mut with_dupes = Playlist::with_seed(9);
        with_dupes.set_items(vec![original[0].clone(), original[1].clone(), dup]);
        with_dupes.select(2);
        assert_eq!(with_dupes.deduplicate(), 1);
        assert_eq!(with_dupes.len(), 2);
        assert_eq!(with_dupes.current_index(), Some(1));
        assert_eq!(with_dupes.current().unwrap().title, "Alpha");
        assert_eq!(with_dupes.deduplicate(), 0);
    }
    #[test]
    fn discovery_supports_bare_relative_filenames() {
        let suffix = std::process::id();
        let media_name = format!(".lumina-relative-{suffix}.mp4");
        let other_name = format!(".lumina-relative-{suffix}-second.mkv");
        let sub_name = format!(".lumina-relative-{suffix}.srt");
        let media = Path::new(&media_name);
        let other = Path::new(&other_name);
        let sub = Path::new(&sub_name);
        std::fs::write(media, b"x").unwrap();
        std::fs::write(other, b"x").unwrap();
        std::fs::write(sub, b"1").unwrap();
        let siblings = discover_siblings(media);
        assert!(
            siblings.iter().any(|p| p.file_name() == media.file_name()),
            "{siblings:?}"
        );
        assert!(
            siblings.iter().any(|p| p.file_name() == other.file_name()),
            "{siblings:?}"
        );
        let subtitles = discover_external_subtitles(media);
        assert!(
            subtitles.iter().any(|p| p.file_name() == sub.file_name()),
            "{subtitles:?}"
        );
        let _ = std::fs::remove_file(media);
        let _ = std::fs::remove_file(other);
        let _ = std::fs::remove_file(sub);
    }

    #[test]
    fn format_m3u_round_trips_cue_ranges_compatibly() {
        let items = vec![
            PlaylistItem {
                source: MediaSource::LocalPath(PathBuf::from("/music/album.flac")),
                title: "Track One".into(),
                duration_secs: Some(60.0),
                start_secs: Some(0.0),
                end_secs: Some(60.0),
            },
            PlaylistItem {
                source: MediaSource::LocalPath(PathBuf::from("/music/album.flac")),
                title: "Track Two".into(),
                duration_secs: Some(60.5),
                start_secs: Some(60.0),
                end_secs: Some(120.5),
            },
            PlaylistItem {
                source: MediaSource::Uri("https://example.com/live.m3u8".into()),
                title: "Live".into(),
                duration_secs: None,
                start_secs: None,
                end_secs: None,
            },
        ];
        let text = format_m3u(&items);
        assert!(text.starts_with("#EXTM3U\n"));
        assert!(text.contains("#EXTVLCOPT:start-time=0\n"));
        assert!(text.contains("#EXTVLCOPT:stop-time=60\n"));
        assert!(text.contains("#EXTVLCOPT:start-time=60\n"));
        assert!(text.contains("#EXTVLCOPT:stop-time=120.5\n"));
        let parsed = parse_m3u(&text, None);
        assert_eq!(parsed.len(), items.len());
        for (parsed_item, original) in parsed.iter().zip(&items) {
            assert_eq!(parsed_item.source, original.source);
            assert_eq!(parsed_item.title, original.title);
            assert_eq!(parsed_item.start_secs, original.start_secs);
            assert_eq!(parsed_item.end_secs, original.end_secs);
        }
        // Entries without ranges keep the plain EXTINF + location layout.
        assert_eq!(text.lines().last(), Some("https://example.com/live.m3u8"));
        assert_eq!(text.matches("#EXTVLCOPT:").count(), 4);
    }

    #[test]
    fn shuffle_history_is_bounded_for_long_sessions() {
        let mut playlist = playlist(&["a", "b", "c", "d"], RepeatMode::Shuffle);
        playlist.select(0);
        for _ in 0..(MAX_SHUFFLE_HISTORY * 5) {
            assert!(playlist.next_after_end().is_some());
            assert!(playlist.history.len() <= MAX_SHUFFLE_HISTORY);
        }
        assert_eq!(playlist.history.len(), MAX_SHUFFLE_HISTORY);
        assert!(playlist.previous_manual().is_some());
        assert!(playlist.history.len() < MAX_SHUFFLE_HISTORY);
    }
}
