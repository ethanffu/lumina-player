//! Pure-Rust synchronized (LRC) and unsynced lyrics parsing and discovery.
//!
//! Supports multi-timestamp lines, `[offset:]` tags, bilingual translations,
//! sidecar `.lrc` discovery and UTF-8 / UTF-16 / GB18030 decoding.

use std::fs::{File, OpenOptions};
use std::io::{ErrorKind, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::backend::CoreError;

/// A single lyric line. Synced lines carry a timestamp in seconds.
#[derive(Debug, Clone, PartialEq)]
pub struct LyricLine {
    pub time_secs: f64,
    pub text: String,
    pub translation: Option<String>,
}

/// Where the loaded lyrics came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LyricsSource {
    SidecarFile,
    EmbeddedTag,
    ManualFile,
}

/// Parsed lyrics ready for display and synchronized highlighting.
#[derive(Debug, Clone, PartialEq)]
pub struct Lyrics {
    pub lines: Vec<LyricLine>,
    pub offset_secs: f64,
    pub synced: bool,
    pub source: LyricsSource,
    /// Path of the backing `.lrc` file when loaded from disk or fetched.
    pub source_path: Option<PathBuf>,
}

impl Lyrics {
    /// Index of the active lyric line at `position_secs`.
    ///
    /// Accounts for the global `[offset:]` adjustment and returns `None`
    /// before the first line, for unsynced lyrics, or while an empty timed
    /// clear marker (instrumental break) is active.
    pub fn active_index(&self, position_secs: f64) -> Option<usize> {
        if !self.synced || self.lines.is_empty() || !position_secs.is_finite() {
            return None;
        }
        let target = position_secs - self.offset_secs;
        let count = self
            .lines
            .partition_point(|line| line.time_secs <= target + 1e-6);
        if count == 0 {
            return None;
        }
        let index = count - 1;
        if self.lines[index].text.trim().is_empty() {
            None
        } else {
            Some(index)
        }
    }

    /// Adjust the live lyric offset by `delta_secs` (positive delays lyrics).
    /// Unsynced lyrics have no timing and are left unchanged.
    pub fn adjust_offset(&mut self, delta_secs: f64) {
        if !self.synced || !delta_secs.is_finite() {
            return;
        }
        let next = self.offset_secs + delta_secs;
        if next.is_finite() {
            self.offset_secs = (next * 1000.0).round() / 1000.0;
        }
    }

    /// Reset the live lyric offset to zero.
    pub fn reset_offset(&mut self) {
        if self.synced {
            self.offset_secs = 0.0;
        }
    }

    /// Return LRC content with its `[offset:]` tag updated to match
    /// `self.offset_secs` (milliseconds, replacing any existing tag).
    pub fn update_lrc_offset_tag(&self, raw: &str) -> String {
        update_lrc_offset_tag(raw, self.offset_secs)
    }

    /// Atomically write the current offset back to `source_path`.
    pub fn save_lrc_offset(&self) -> Result<(), CoreError> {
        if !self.synced {
            return Err(CoreError::InvalidInput(
                "unsynced lyrics have no LRC offset to save".to_string(),
            ));
        }
        let path = self.source_path.as_ref().ok_or_else(|| {
            CoreError::InvalidInput("lyrics have no backing LRC file to save".to_string())
        })?;
        let bytes = std::fs::read(path)?;
        let (raw, encoding) = decode_lyrics_bytes_with_encoding(&bytes);
        let updated = self.update_lrc_offset_tag(&raw);
        let encoded = encode_lyrics_bytes(&updated, encoding)?;
        write_atomic(path, &encoded)
    }
}

fn rewrite_offset_tags_in_line(
    line: &str,
    replacement: &str,
    replaced: &mut bool,
) -> (String, bool) {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;
    let mut removed_duplicate = false;
    while let Some(open) = rest.find('[') {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 1..];
        if let Some(close) = after_open.find(']') {
            let tag_body = &after_open[..close];
            if let Some((key, _)) = tag_body.split_once(':')
                && key.trim().eq_ignore_ascii_case("offset")
            {
                if !*replaced {
                    out.push_str(replacement);
                    *replaced = true;
                } else {
                    removed_duplicate = true;
                }
                rest = &after_open[close + 1..];
                continue;
            }
            out.push('[');
            out.push_str(tag_body);
            out.push(']');
            rest = &after_open[close + 1..];
        } else {
            out.push('[');
            rest = after_open;
        }
    }
    out.push_str(rest);
    (out, removed_duplicate)
}

/// Rewrite or insert the LRC `[offset:ms]` metadata tag in `raw`, preserving
/// the source's line endings (`\n`, `\r\n`, `\r`) and trailing newline.
pub fn update_lrc_offset_tag(raw: &str, offset_secs: f64) -> String {
    let offset = if offset_secs.is_finite() {
        offset_secs
    } else {
        0.0
    };
    let millis = (offset * 1000.0).round() as i64;
    let tag = if millis == 0 {
        "[offset:0]".to_string()
    } else {
        format!("[offset:{millis:+}]")
    };
    if raw.is_empty() {
        return format!("{tag}\n");
    }

    let mut lines: Vec<(&str, &str)> = Vec::new();
    let bytes = raw.as_bytes();
    let mut line_start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'\r' || bytes[index] == b'\n' {
            let body = &raw[line_start..index];
            let ending = if bytes[index] == b'\r' && bytes.get(index + 1) == Some(&b'\n') {
                index += 2;
                "\r\n"
            } else if bytes[index] == b'\r' {
                index += 1;
                "\r"
            } else {
                index += 1;
                "\n"
            };
            lines.push((body, ending));
            line_start = index;
        } else {
            index += 1;
        }
    }
    if line_start < bytes.len() {
        lines.push((&raw[line_start..], ""));
    }

    let default_ending = lines
        .first()
        .map(|(_, ending)| *ending)
        .filter(|ending| !ending.is_empty())
        .unwrap_or("\n");
    let mut replaced = false;
    let mut rewritten_lines: Vec<(String, &str)> = Vec::with_capacity(lines.len() + 1);
    for (body, ending) in lines {
        let (rewritten, removed_duplicate) = rewrite_offset_tags_in_line(body, &tag, &mut replaced);
        if removed_duplicate && rewritten.trim().is_empty() {
            continue;
        }
        rewritten_lines.push((rewritten, ending));
    }
    if !replaced {
        rewritten_lines.insert(0, (tag, default_ending));
    }
    let mut out = String::with_capacity(raw.len() + 32);
    for (body, ending) in rewritten_lines {
        out.push_str(&body);
        out.push_str(ending);
    }
    out
}

const MAX_TEMP_FILE_ATTEMPTS: u64 = 64;
static TEMP_NONCE: AtomicU64 = AtomicU64::new(0);

struct OwnedTempFile {
    path: PathBuf,
    owned: bool,
}

impl OwnedTempFile {
    fn new(path: PathBuf) -> Self {
        Self { path, owned: true }
    }

    fn disarm(&mut self) {
        self.owned = false;
    }
}

impl Drop for OwnedTempFile {
    fn drop(&mut self) {
        if self.owned {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

fn temp_file_path(path: &Path, nonce: u64) -> PathBuf {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lyrics.lrc".to_string());
    path.with_file_name(format!(".{file_name}.{}.{nonce}.tmp", std::process::id()))
}

fn open_private_temp_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)
}

fn create_private_temp_with_retry(
    path: &Path,
    start_nonce: u64,
) -> Result<(PathBuf, File), CoreError> {
    let mut last_collision = None;
    for offset in 0..MAX_TEMP_FILE_ATTEMPTS {
        let temp_path = temp_file_path(path, start_nonce.wrapping_add(offset));
        match open_private_temp_file(&temp_path) {
            Ok(file) => return Ok((temp_path, file)),
            Err(err) if err.kind() == ErrorKind::AlreadyExists => last_collision = Some(err),
            Err(err) => return Err(err.into()),
        }
    }
    let detail = last_collision
        .map(|err| err.to_string())
        .unwrap_or_else(|| "temporary file already exists".to_string());
    Err(CoreError::InvalidInput(format!(
        "could not allocate a temporary lyrics file for {} after {MAX_TEMP_FILE_ATTEMPTS} attempts: {detail}",
        path.display()
    )))
}

fn validate_writable_regular_target(
    path: &Path,
) -> Result<Option<std::fs::Permissions>, CoreError> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(err.into()),
    };
    let file_type = metadata.file_type();
    if file_type.is_symlink() {
        return Err(CoreError::InvalidInput(format!(
            "refusing to write through symlink: {}",
            path.display()
        )));
    }
    if !file_type.is_file() {
        return Err(CoreError::InvalidInput(format!(
            "refusing to replace non-regular lyrics target: {}",
            path.display()
        )));
    }
    if metadata.permissions().readonly() {
        return Err(CoreError::InvalidInput(format!(
            "refusing to replace read-only lyrics target: {}",
            path.display()
        )));
    }
    let mut options = OpenOptions::new();
    options.write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    let file = options.open(path).map_err(|err| {
        CoreError::InvalidInput(format!(
            "lyrics target is not writable ({}): {err}",
            path.display()
        ))
    })?;
    let opened_metadata = file.metadata()?;
    if !opened_metadata.file_type().is_file() {
        return Err(CoreError::InvalidInput(format!(
            "refusing to replace non-regular lyrics target: {}",
            path.display()
        )));
    }
    if opened_metadata.permissions().readonly() {
        return Err(CoreError::InvalidInput(format!(
            "refusing to replace read-only lyrics target: {}",
            path.display()
        )));
    }
    Ok(Some(opened_metadata.permissions()))
}

fn next_temp_nonce() -> u64 {
    TEMP_NONCE.fetch_add(MAX_TEMP_FILE_ATTEMPTS, Ordering::Relaxed)
}

fn write_atomic_with_nonce(path: &Path, bytes: &[u8], start_nonce: u64) -> Result<(), CoreError> {
    let original_permissions = validate_writable_regular_target(path)?;
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let (temp_path, mut file) = create_private_temp_with_retry(path, start_nonce)?;
    let mut owned = OwnedTempFile::new(temp_path.clone());
    file.write_all(bytes)?;
    file.sync_all()?;
    let permissions_before_replace = validate_writable_regular_target(path)?;
    if original_permissions.is_some() && permissions_before_replace.is_none() {
        return Err(CoreError::InvalidInput(format!(
            "lyrics target disappeared before replacement: {}",
            path.display()
        )));
    }
    if let Some(permissions) = permissions_before_replace.or(original_permissions) {
        file.set_permissions(permissions)?;
    }
    drop(file);
    std::fs::rename(&temp_path, path)?;
    owned.disarm();
    Ok(())
}

/// Write bytes atomically via a private sibling temporary file + rename.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    write_atomic_with_nonce(path, bytes, next_temp_nonce())
}

/// Publish bytes at `path` atomically only when no directory entry already
/// exists there. Returns `Ok(true)` when the new file was published and
/// `Ok(false)` when `path` already exists (including symlinks), leaving any
/// existing entry untouched.
pub(crate) fn write_atomic_no_clobber(path: &Path, bytes: &[u8]) -> Result<bool, CoreError> {
    write_atomic_no_clobber_with_nonce(path, bytes, next_temp_nonce())
}

fn write_atomic_no_clobber_with_nonce(
    path: &Path,
    bytes: &[u8],
    start_nonce: u64,
) -> Result<bool, CoreError> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => return Ok(false),
        Err(err) if err.kind() == ErrorKind::NotFound => {}
        Err(err) => return Err(err.into()),
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let (temp_path, mut file) = create_private_temp_with_retry(path, start_nonce)?;
    let owned = OwnedTempFile::new(temp_path.clone());
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    let link_result = std::fs::hard_link(&temp_path, path);
    drop(owned);
    match link_result {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == ErrorKind::AlreadyExists => Ok(false),
        Err(err) => Err(err.into()),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum LyricsEncoding {
    Utf8 { bom: bool },
    Utf16Le,
    Utf16Be,
    Gb18030,
}

fn decode_lyrics_bytes_with_encoding(bytes: &[u8]) -> (String, LyricsEncoding) {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (
            String::from_utf8_lossy(rest).into_owned(),
            LyricsEncoding::Utf8 { bom: true },
        );
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return (
            encoding_rs::UTF_16LE
                .decode_without_bom_handling(rest)
                .0
                .into_owned(),
            LyricsEncoding::Utf16Le,
        );
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return (
            encoding_rs::UTF_16BE
                .decode_without_bom_handling(rest)
                .0
                .into_owned(),
            LyricsEncoding::Utf16Be,
        );
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => (text.to_string(), LyricsEncoding::Utf8 { bom: false }),
        Err(_) => (
            encoding_rs::GB18030
                .decode_without_bom_handling(bytes)
                .0
                .into_owned(),
            LyricsEncoding::Gb18030,
        ),
    }
}

fn encode_lyrics_bytes(text: &str, encoding: LyricsEncoding) -> Result<Vec<u8>, CoreError> {
    match encoding {
        LyricsEncoding::Utf8 { bom } => {
            let mut out = Vec::with_capacity(text.len() + if bom { 3 } else { 0 });
            if bom {
                out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
            }
            out.extend_from_slice(text.as_bytes());
            Ok(out)
        }
        LyricsEncoding::Utf16Le => {
            let mut out = Vec::with_capacity(2 + text.len() * 2);
            out.extend_from_slice(&[0xFF, 0xFE]);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_le_bytes());
            }
            Ok(out)
        }
        LyricsEncoding::Utf16Be => {
            let mut out = Vec::with_capacity(2 + text.len() * 2);
            out.extend_from_slice(&[0xFE, 0xFF]);
            for unit in text.encode_utf16() {
                out.extend_from_slice(&unit.to_be_bytes());
            }
            Ok(out)
        }
        LyricsEncoding::Gb18030 => {
            let (encoded, _, had_errors) = encoding_rs::GB18030.encode(text);
            if had_errors {
                return Err(CoreError::InvalidInput(
                    "updated lyrics contain characters that GB18030 cannot encode".to_string(),
                ));
            }
            Ok(encoded.into_owned())
        }
    }
}

/// Decode raw lyric bytes, handling UTF-8 BOM, UTF-16 LE/BE BOM, strict UTF-8
/// and a GB18030 (superset of GBK/GB2312) fallback for Chinese files.
pub fn decode_lyrics_bytes(bytes: &[u8]) -> String {
    decode_lyrics_bytes_with_encoding(bytes).0
}

fn parse_offset_tag(tag: &str) -> Option<f64> {
    let (key, value) = tag.split_once(':')?;
    if !key.trim().eq_ignore_ascii_case("offset") {
        return None;
    }
    let trimmed = value.trim().trim_start_matches('+');
    let ms = trimmed.parse::<f64>().ok().filter(|ms| ms.is_finite())?;
    Some(ms / 1000.0)
}

fn is_metadata_tag(tag: &str) -> bool {
    let Some((key, _)) = tag.split_once(':') else {
        return false;
    };
    matches!(
        key.trim().to_ascii_lowercase().as_str(),
        "ti" | "ar"
            | "al"
            | "au"
            | "by"
            | "re"
            | "ve"
            | "length"
            | "offset"
            | "tool"
            | "encoding"
            | "la"
            | "id"
    )
}

fn parse_timestamp_tag(tag: &str) -> Option<f64> {
    let (minutes_text, rest) = tag.trim().split_once(':')?;
    if minutes_text.is_empty() || !minutes_text.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let minutes: u64 = minutes_text.parse().ok()?;
    let (seconds_text, fraction_text) = match rest.split_once('.') {
        Some((seconds, fraction)) => (seconds, Some(fraction)),
        None => match rest.split_once(':') {
            Some((seconds, fraction)) => (seconds, Some(fraction)),
            None => (rest, None),
        },
    };
    if seconds_text.is_empty() || !seconds_text.chars().all(|ch| ch.is_ascii_digit()) {
        return None;
    }
    let seconds: u64 = seconds_text.parse().ok()?;
    let mut fraction = 0.0f64;
    if let Some(fraction_text) = fraction_text {
        if fraction_text.is_empty() || !fraction_text.chars().all(|ch| ch.is_ascii_digit()) {
            return None;
        }
        let mut scale = 1.0f64;
        for ch in fraction_text.chars().take(9) {
            let digit = ch.to_digit(10)? as f64;
            fraction = fraction * 10.0 + digit;
            scale *= 10.0;
        }
        fraction /= scale;
    }
    let total = minutes as f64 * 60.0 + seconds as f64 + fraction;
    total.is_finite().then_some(total)
}

fn is_only_metadata_tags(line: &str) -> bool {
    let mut rest = line.trim();
    let mut consumed = false;
    while let Some(after_open) = rest.strip_prefix('[') {
        let Some(end) = after_open.find(']') else {
            return consumed && rest.trim().is_empty();
        };
        let tag = &after_open[..end];
        if !is_metadata_tag(tag) && parse_offset_tag(tag).is_none() {
            return false;
        }
        consumed = true;
        rest = after_open[end + 1..].trim_start();
    }
    consumed && rest.trim().is_empty()
}

struct TimestampedLine {
    time: f64,
    order: usize,
    text: String,
}

/// Parse an LRC document (or plain unsynced text) into [`Lyrics`].
pub fn parse_lrc(raw: &str, source: LyricsSource) -> Option<Lyrics> {
    let raw = raw.strip_prefix('\u{feff}').unwrap_or(raw);
    let mut offset_secs = 0.0f64;
    let mut timestamped: Vec<TimestampedLine> = Vec::new();
    let mut plain: Vec<String> = Vec::new();
    let mut line_order = 0usize;

    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut rest = trimmed;
        let mut timestamps = Vec::new();
        while let Some(after_open) = rest.strip_prefix('[') {
            let Some(end) = after_open.find(']') else {
                break;
            };
            let tag = &after_open[..end];
            let after = after_open[end + 1..].trim_start();
            if let Some(offset) = parse_offset_tag(tag) {
                offset_secs = offset;
                rest = after;
                continue;
            }
            if is_metadata_tag(tag) {
                rest = after;
                continue;
            }
            if let Some(timestamp) = parse_timestamp_tag(tag) {
                timestamps.push(timestamp);
                rest = after;
                continue;
            }
            break;
        }

        if !timestamps.is_empty() {
            let text = rest.trim().to_string();
            for timestamp in timestamps {
                timestamped.push(TimestampedLine {
                    time: timestamp,
                    order: line_order,
                    text: text.clone(),
                });
            }
            line_order += 1;
        } else if !is_only_metadata_tags(trimmed) {
            plain.push(trimmed.to_string());
        }
    }

    if !timestamped.is_empty() {
        timestamped.sort_by(|a, b| {
            a.time
                .total_cmp(&b.time)
                .then_with(|| a.order.cmp(&b.order))
        });
        let mut lines: Vec<LyricLine> = Vec::with_capacity(timestamped.len());
        for entry in timestamped {
            if let Some(last) = lines.last_mut()
                && (last.time_secs - entry.time).abs() <= 1e-6
            {
                if entry.text.is_empty() {
                    // A lyric at the same timestamp already carries content;
                    // a redundant clear marker must not wipe it out.
                    continue;
                }
                if last.text.is_empty() {
                    last.text = entry.text;
                    continue;
                }
                match &mut last.translation {
                    None => last.translation = Some(entry.text),
                    Some(existing) => {
                        existing.push('\n');
                        existing.push_str(&entry.text);
                    }
                }
                continue;
            }
            lines.push(LyricLine {
                time_secs: entry.time,
                text: entry.text,
                translation: None,
            });
        }
        return Some(Lyrics {
            lines,
            offset_secs,
            synced: true,
            source,
            source_path: None,
        });
    }

    if plain.is_empty() {
        return None;
    }
    let lines = plain
        .into_iter()
        .map(|text| LyricLine {
            time_secs: 0.0,
            text,
            translation: None,
        })
        .collect();
    Some(Lyrics {
        lines,
        offset_secs,
        synced: false,
        source,
        source_path: None,
    })
}

/// Find a sidecar `<stem>.lrc` file next to `audio_path` (case-insensitive).
pub fn discover_sidecar_lrc(audio_path: &Path) -> Option<PathBuf> {
    let parent = audio_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let stem = audio_path.file_stem()?.to_string_lossy();
    let wanted = format!("{stem}.lrc");
    let entries = std::fs::read_dir(parent).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case(&wanted))
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

/// Load lyrics for an audio file. Precedence is: local sidecar `.lrc`,
/// cached online synchronized `.lrc`, synced embedded tag lyrics, explicitly
/// saved unsynced plain-text cache, then unsynced embedded tag lyrics.
/// Synchronized lyrics therefore always win over the plain-text cache.
pub fn load_lyrics_for_audio(path: &Path, embedded: Option<&str>) -> Option<Lyrics> {
    let synced_cache = crate::lyrics_online::lyrics_cache_path_for_audio(path);
    let plain_cache = crate::lyrics_online::plain_lyrics_cache_path_for_audio(path);
    load_lyrics_for_audio_from_caches(path, embedded, Some(&synced_cache), Some(&plain_cache))
}

fn load_lyrics_for_audio_from_caches(
    path: &Path,
    embedded: Option<&str>,
    synced_cache: Option<&Path>,
    plain_cache: Option<&Path>,
) -> Option<Lyrics> {
    if let Some(sidecar) = discover_sidecar_lrc(path)
        && let Ok(bytes) = std::fs::read(&sidecar)
    {
        let raw = decode_lyrics_bytes(&bytes);
        if let Some(mut lyrics) = parse_lrc(&raw, LyricsSource::SidecarFile) {
            lyrics.source_path = Some(sidecar);
            return Some(lyrics);
        }
    }
    // Check the online-lyrics cache (`$XDG_DATA_HOME/lumina-player/lyrics-cache`).
    if let Some(cached) = synced_cache
        && cached.is_file()
        && let Ok(bytes) = std::fs::read(cached)
    {
        let raw = decode_lyrics_bytes(&bytes);
        if let Some(mut lyrics) = parse_lrc(&raw, LyricsSource::SidecarFile) {
            lyrics.source_path = Some(cached.to_path_buf());
            return Some(lyrics);
        }
    }
    let embedded_lyrics = embedded.and_then(|raw| parse_lrc(raw, LyricsSource::EmbeddedTag));
    if let Some(lyrics) = embedded_lyrics.as_ref().filter(|lyrics| lyrics.synced) {
        return Some(lyrics.clone());
    }
    if let Some(plain_path) = plain_cache
        && let Some(lyrics) = crate::lyrics_online::load_plain_lyrics_cache_file(plain_path)
    {
        return Some(lyrics);
    }
    embedded_lyrics
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_timestamps_multi_stamps_offset_and_translations() {
        let raw = "\
[ti:Song]
[offset:+500]
[00:12.34]First line
[00:15.6]Second line
[00:20]Third line
[00:30.123][00:40.000]Repeated line
[00:50.00]Bilingual
[00:50.00]翻译";
        let lyrics = parse_lrc(raw, LyricsSource::SidecarFile).expect("parsed lyrics");
        assert!(lyrics.synced);
        assert_eq!(lyrics.source, LyricsSource::SidecarFile);
        assert!((lyrics.offset_secs - 0.5).abs() < 1e-9);
        let texts: Vec<&str> = lyrics.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(
            texts,
            vec![
                "First line",
                "Second line",
                "Third line",
                "Repeated line",
                "Repeated line",
                "Bilingual",
            ]
        );
        assert!((lyrics.lines[0].time_secs - 12.34).abs() < 1e-6);
        assert!((lyrics.lines[1].time_secs - 15.6).abs() < 1e-6);
        assert!((lyrics.lines[2].time_secs - 20.0).abs() < 1e-6);
        assert!((lyrics.lines[3].time_secs - 30.123).abs() < 1e-6);
        assert!((lyrics.lines[4].time_secs - 40.0).abs() < 1e-6);
        assert_eq!(
            lyrics.lines.last().unwrap().translation.as_deref(),
            Some("翻译")
        );
        assert_eq!(lyrics.lines[0].translation, None);
    }

    #[test]
    fn active_index_accounts_for_offset_and_boundaries() {
        let raw = "[offset:-1000]\n[00:10.00]A\n[00:20.00]B\n[00:30.00]C\n";
        let lyrics = parse_lrc(raw, LyricsSource::EmbeddedTag).unwrap();
        assert!((lyrics.offset_secs + 1.0).abs() < 1e-9);
        // Effective times are 9s, 19s, 29s.
        assert_eq!(lyrics.active_index(8.9), None);
        assert_eq!(lyrics.active_index(9.0), Some(0));
        assert_eq!(lyrics.active_index(19.0), Some(1));
        assert_eq!(lyrics.active_index(100.0), Some(2));
        assert_eq!(lyrics.active_index(f64::NAN), None);

        let positive = parse_lrc("[offset:+500]\n[00:10.00]A\n", LyricsSource::ManualFile).unwrap();
        assert_eq!(positive.active_index(10.4), None);
        assert_eq!(positive.active_index(10.5), Some(0));
    }

    #[test]
    fn empty_timed_lines_clear_active_highlight_during_instrumental_breaks() {
        let raw = "\
[00:10.00]First
[00:20.00]
[00:30.00]Again
[00:40.00][00:50.00]
[01:00.00]End";
        let lyrics = parse_lrc(raw, LyricsSource::SidecarFile).expect("parsed lyrics");
        assert!(lyrics.synced);
        let texts: Vec<&str> = lyrics.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, vec!["First", "", "Again", "", "", "End"]);
        assert!((lyrics.lines[1].time_secs - 20.0).abs() < 1e-9);

        assert_eq!(lyrics.active_index(9.9), None);
        assert_eq!(lyrics.active_index(10.0), Some(0));
        assert_eq!(lyrics.active_index(19.9), Some(0));
        assert_eq!(lyrics.active_index(20.0), None);
        assert_eq!(lyrics.active_index(29.0), None);
        assert_eq!(lyrics.active_index(30.0), Some(2));
        assert_eq!(lyrics.active_index(40.0), None);
        assert_eq!(lyrics.active_index(50.0), None);
        assert_eq!(lyrics.active_index(59.9), None);
        assert_eq!(lyrics.active_index(60.0), Some(5));
    }

    #[test]
    fn clear_markers_do_not_drop_same_timestamp_translations_or_lyrics() {
        let raw = "\
[00:10.00]Bilingual
[00:10.00]翻译
[00:20.00]
[00:20.00]After marker
[00:20.00]标记后";
        let lyrics = parse_lrc(raw, LyricsSource::ManualFile).expect("parsed lyrics");
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].text, "Bilingual");
        assert_eq!(lyrics.lines[0].translation.as_deref(), Some("翻译"));
        assert_eq!(lyrics.lines[1].text, "After marker");
        assert_eq!(lyrics.lines[1].translation.as_deref(), Some("标记后"));
        assert_eq!(lyrics.active_index(20.0), Some(1));
    }

    #[test]
    fn plain_text_and_empty_input_fallbacks() {
        let lyrics = parse_lrc(
            "Line one\n\nLine two\n[ar:Someone]\n",
            LyricsSource::ManualFile,
        )
        .expect("unsynced lyrics");
        assert!(!lyrics.synced);
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].text, "Line one");
        assert_eq!(lyrics.lines[1].text, "Line two");
        assert_eq!(lyrics.active_index(12.0), None);
        assert!(parse_lrc("  \n[ti:Only metadata]\n", LyricsSource::ManualFile).is_none());
        assert!(parse_lrc("", LyricsSource::ManualFile).is_none());
    }

    #[test]
    fn offset_tuning_updates_tag_and_saves_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let lrc = dir.path().join("song.lrc");
        let raw = "[ti:Song]\n[offset:+100]\n[00:01.00]Line\n";
        std::fs::write(&lrc, raw).unwrap();
        let mut lyrics = parse_lrc(raw, LyricsSource::SidecarFile).unwrap();
        lyrics.source_path = Some(lrc.clone());
        assert_eq!(lyrics.offset_secs, 0.1);

        lyrics.adjust_offset(0.5);
        assert!((lyrics.offset_secs - 0.6).abs() < 1e-9);
        let updated = lyrics.update_lrc_offset_tag(raw);
        assert!(updated.contains("[offset:+600]"));
        assert!(!updated.contains("[offset:+100]"));
        assert!(updated.contains("[00:01.00]Line"));

        lyrics.reset_offset();
        assert_eq!(lyrics.offset_secs, 0.0);
        assert_eq!(
            lyrics.update_lrc_offset_tag(&updated),
            "[ti:Song]\n[offset:0]\n[00:01.00]Line\n"
        );

        // Insert a tag when none exists, and format negative offsets.
        lyrics.adjust_offset(-0.25);
        let inserted = lyrics.update_lrc_offset_tag("[00:01.00]Line\n");
        assert_eq!(inserted, "[offset:-250]\n[00:01.00]Line\n");
        lyrics.save_lrc_offset().unwrap();
        let saved = std::fs::read_to_string(&lrc).unwrap();
        assert_eq!(saved, "[ti:Song]\n[offset:-250]\n[00:01.00]Line\n");
        let reparsed = parse_lrc(&saved, LyricsSource::SidecarFile).unwrap();
        assert!((reparsed.offset_secs + 0.25).abs() < 1e-9);
        // Atomic write leaves no temporary files behind.
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(
            leftovers.is_empty(),
            "temporary files left behind: {leftovers:?}"
        );

        let mut unsaved = parse_lrc("[00:01.00]x", LyricsSource::EmbeddedTag).unwrap();
        unsaved.source_path = None;
        assert!(unsaved.save_lrc_offset().is_err());
    }

    #[test]
    fn decode_handles_utf8_bom_utf16_and_gb18030() {
        let utf8 = b"hello";
        assert_eq!(decode_lyrics_bytes(utf8), "hello");
        assert_eq!(decode_lyrics_bytes(b"\xEF\xBB\xBFhello"), "hello");
        // UTF-16LE BOM + "你好" (U+4F60 U+597D).
        let le = [0xFF, 0xFE, 0x60, 0x4F, 0x7D, 0x59];
        assert_eq!(decode_lyrics_bytes(&le), "你好");
        // UTF-16BE BOM + "你好".
        let be = [0xFE, 0xFF, 0x4F, 0x60, 0x59, 0x7D];
        assert_eq!(decode_lyrics_bytes(&be), "你好");
        // GBK/GB18030 bytes for "你好" (C4 E3 BA C3).
        let gbk = [0xC4, 0xE3, 0xBA, 0xC3];
        assert_eq!(decode_lyrics_bytes(&gbk), "你好");
    }

    #[test]
    fn sidecar_discovery_prefers_file_and_is_case_insensitive() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("My Song.flac");
        std::fs::write(&audio, b"audio").unwrap();
        assert!(discover_sidecar_lrc(&audio).is_none());

        let lrc = dir.path().join("MY SONG.LRC");
        std::fs::write(&lrc, "[00:01.00]Sidecar line").unwrap();
        assert_eq!(discover_sidecar_lrc(&audio).unwrap(), lrc);

        let lyrics = load_lyrics_for_audio(&audio, Some("[00:01.00]Embedded line")).unwrap();
        assert_eq!(lyrics.source, LyricsSource::SidecarFile);
        assert_eq!(lyrics.source_path.as_deref(), Some(lrc.as_path()));
        assert_eq!(lyrics.lines[0].text, "Sidecar line");

        let dir2 = tempfile::tempdir().unwrap();
        let audio2 = dir2.path().join("other.mp3");
        std::fs::write(&audio2, b"audio").unwrap();
        let embedded = load_lyrics_for_audio(&audio2, Some("[00:02.00]Embedded line")).unwrap();
        assert_eq!(embedded.source, LyricsSource::EmbeddedTag);
        assert_eq!(embedded.lines[0].text, "Embedded line");
        assert!(load_lyrics_for_audio(&audio2, None).is_none());
    }
    #[test]
    fn parse_timestamp_caps_fraction_digits_and_rejects_non_finite() {
        let raw = format!("[00:01.1{}]text\n", "0".repeat(310));
        let lyrics = parse_lrc(&raw, LyricsSource::ManualFile).unwrap();
        assert_eq!(lyrics.lines.len(), 1);
        assert!(lyrics.lines[0].time_secs.is_finite());
        assert!((lyrics.lines[0].time_secs - 1.1).abs() < 1e-9);
        assert_eq!(parse_timestamp_tag("01:02.3"), Some(62.3));
        assert!(parse_timestamp_tag(&format!("00:01.{}", "9".repeat(400))).is_some());
    }

    #[test]
    fn parse_lrc_strips_utf8_bom() {
        let lyrics = parse_lrc(
            "\u{feff}[00:01.00]First\n[00:02.00]Second",
            LyricsSource::EmbeddedTag,
        )
        .unwrap();
        assert_eq!(lyrics.lines.len(), 2);
        assert_eq!(lyrics.lines[0].text, "First");
        assert_eq!(lyrics.lines[0].time_secs, 1.0);
        let offset = parse_lrc(
            "\u{feff}[offset:+500]\n[00:01.00]Hi",
            LyricsSource::ManualFile,
        )
        .unwrap();
        assert!((offset.offset_secs - 0.5).abs() < 1e-9);
    }

    #[test]
    fn lyrics_precedence_prefers_synced_sources_over_plain_cache() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("song.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let plain = dir.path().join("song-plain.txt");
        std::fs::write(&plain, "Cached plain line\nSecond plain line").unwrap();
        let synced_cache = dir.path().join("song-cache.lrc");
        std::fs::write(&synced_cache, "[00:01.00]Cached synced line").unwrap();
        let embedded_synced = "[00:02.00]Embedded synced line";
        let embedded_plain = "Embedded plain line";

        // Plain cache fills in when no synced source exists, even over
        // unsynced embedded lyrics.
        let cached_plain =
            load_lyrics_for_audio_from_caches(&audio, Some(embedded_plain), None, Some(&plain))
                .expect("plain cache loads");
        assert!(!cached_plain.synced);
        assert_eq!(cached_plain.lines[0].text, "Cached plain line");
        assert_eq!(cached_plain.source_path.as_deref(), Some(plain.as_path()));

        // Synced embedded lyrics win over cached plain lyrics.
        let embedded =
            load_lyrics_for_audio_from_caches(&audio, Some(embedded_synced), None, Some(&plain))
                .expect("embedded synced lyrics load");
        assert!(embedded.synced);
        assert_eq!(embedded.lines[0].text, "Embedded synced line");
        assert_eq!(embedded.source, LyricsSource::EmbeddedTag);

        // Cached online synced `.lrc` beats embedded synced and plain cache.
        let online = load_lyrics_for_audio_from_caches(
            &audio,
            Some(embedded_synced),
            Some(&synced_cache),
            Some(&plain),
        )
        .expect("cached synced lyrics load");
        assert!(online.synced);
        assert_eq!(online.lines[0].text, "Cached synced line");
        assert_eq!(online.source_path.as_deref(), Some(synced_cache.as_path()));

        // A local sidecar `.lrc` beats every cache and embedded source.
        let sidecar = dir.path().join("song.lrc");
        std::fs::write(&sidecar, "[00:03.00]Sidecar line").unwrap();
        let local = load_lyrics_for_audio_from_caches(
            &audio,
            Some(embedded_synced),
            Some(&synced_cache),
            Some(&plain),
        )
        .expect("sidecar lyrics load");
        assert!(local.synced);
        assert_eq!(local.lines[0].text, "Sidecar line");
        assert_eq!(local.source, LyricsSource::SidecarFile);
        assert_eq!(local.source_path.as_deref(), Some(sidecar.as_path()));

        // Without caches, unsynced embedded lyrics still work, while a
        // timestamped plain cache file is ignored.
        std::fs::remove_file(&sidecar).unwrap();
        let embedded_only =
            load_lyrics_for_audio_from_caches(&audio, Some(embedded_plain), None, None).unwrap();
        assert!(!embedded_only.synced);
        assert_eq!(embedded_only.source, LyricsSource::EmbeddedTag);
        let stray = dir.path().join("stray.txt");
        std::fs::write(&stray, "[00:05.00]Stray synced line").unwrap();
        let fallback =
            load_lyrics_for_audio_from_caches(&audio, Some(embedded_plain), None, Some(&stray))
                .unwrap();
        assert!(!fallback.synced);
        assert_eq!(fallback.lines[0].text, "Embedded plain line");
    }

    #[test]
    fn update_offset_replaces_inline_and_removes_duplicate_tags() {
        let raw = "[ti:Song][offset:+100]\n[offset:+200]\n[00:01.00]Hi\n";
        let updated = update_lrc_offset_tag(raw, 0.5);
        assert_eq!(updated.matches("[offset:").count(), 1, "{updated}");
        assert!(updated.contains("[offset:+500]"));
        assert!(!updated.contains("[offset:+100]"));
        assert!(!updated.contains("[offset:+200]"));
        let parsed = parse_lrc(&updated, LyricsSource::ManualFile).unwrap();
        assert!((parsed.offset_secs - 0.5).abs() < 1e-9);
        assert_eq!(parsed.lines.len(), 1);
        assert_eq!(parsed.lines[0].time_secs, 1.0);
    }

    #[test]
    fn update_offset_preserves_crlf_cr_and_trailing_newline() {
        assert_eq!(
            update_lrc_offset_tag("[offset:+100]\r\n[00:01.00]Line\r\n", 0.5),
            "[offset:+500]\r\n[00:01.00]Line\r\n"
        );
        assert_eq!(
            update_lrc_offset_tag("[00:01.00]Line\r[offset:+100]\r", -0.25),
            "[00:01.00]Line\r[offset:-250]\r"
        );
        // A missing trailing newline stays missing.
        assert_eq!(
            update_lrc_offset_tag("[00:01.00]Line", 0.5),
            "[offset:+500]\n[00:01.00]Line"
        );
        // Inserting into a CRLF document uses the detected CRLF ending.
        assert_eq!(
            update_lrc_offset_tag("[00:01.00]A\r\n[00:02.00]B\r\n", 0.0),
            "[offset:0]\r\n[00:01.00]A\r\n[00:02.00]B\r\n"
        );
    }

    #[test]
    fn save_lrc_offset_preserves_original_encoding_and_bom() {
        fn save_and_read(
            raw_text: &str,
            file_bytes: &[u8],
            delta: f64,
        ) -> (Vec<u8>, LyricsEncoding) {
            let dir = tempfile::tempdir().unwrap();
            let path = dir.path().join("song.lrc");
            std::fs::write(&path, file_bytes).unwrap();
            let mut lyrics = parse_lrc(raw_text, LyricsSource::SidecarFile).unwrap();
            lyrics.source_path = Some(path.clone());
            lyrics.adjust_offset(delta);
            lyrics.save_lrc_offset().unwrap();
            let bytes = std::fs::read(&path).unwrap();
            let (_, encoding) = decode_lyrics_bytes_with_encoding(&bytes);
            (bytes, encoding)
        }

        let raw = "[offset:+100]\n[00:01.00]Line\n";
        let expected = update_lrc_offset_tag(raw, 0.6);

        let mut utf8_bom = vec![0xEF, 0xBB, 0xBF];
        utf8_bom.extend_from_slice(raw.as_bytes());
        let (saved, encoding) = save_and_read(raw, &utf8_bom, 0.5);
        assert_eq!(encoding, LyricsEncoding::Utf8 { bom: true });
        assert!(saved.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(&saved[3..], expected.as_bytes());

        let (saved, encoding) = save_and_read(raw, raw.as_bytes(), 0.5);
        assert_eq!(encoding, LyricsEncoding::Utf8 { bom: false });
        assert_eq!(saved, expected.as_bytes());

        let mut utf16_le = vec![0xFF, 0xFE];
        for unit in raw.encode_utf16() {
            utf16_le.extend_from_slice(&unit.to_le_bytes());
        }
        let (saved, encoding) = save_and_read(raw, &utf16_le, 0.5);
        assert_eq!(encoding, LyricsEncoding::Utf16Le);
        assert!(saved.starts_with(&[0xFF, 0xFE]));
        assert_eq!(decode_lyrics_bytes(&saved), expected);

        let mut utf16_be = vec![0xFE, 0xFF];
        for unit in raw.encode_utf16() {
            utf16_be.extend_from_slice(&unit.to_be_bytes());
        }
        let (saved, encoding) = save_and_read(raw, &utf16_be, 0.5);
        assert_eq!(encoding, LyricsEncoding::Utf16Be);
        assert!(saved.starts_with(&[0xFE, 0xFF]));
        assert_eq!(decode_lyrics_bytes(&saved), expected);

        let raw_cjk = "[offset:+100]\n[00:01.00]你好\n";
        let expected_cjk = update_lrc_offset_tag(raw_cjk, 0.6);
        let (gbk_bytes, _, had_errors) = encoding_rs::GB18030.encode(raw_cjk);
        assert!(!had_errors);
        let (saved, encoding) = save_and_read(raw_cjk, &gbk_bytes, 0.5);
        assert_eq!(encoding, LyricsEncoding::Gb18030);
        assert!(std::str::from_utf8(&saved).is_err());
        assert_eq!(decode_lyrics_bytes(&saved), expected_cjk);
    }

    #[test]
    fn write_atomic_retries_collisions_and_preserves_foreign_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.lrc");
        std::fs::write(&path, b"original").unwrap();
        let start_nonce = 4242u64;
        let first = temp_file_path(&path, start_nonce);
        let second = temp_file_path(&path, start_nonce + 1);
        std::fs::write(&first, b"foreign-1").unwrap();
        std::fs::write(&second, b"foreign-2").unwrap();

        write_atomic_with_nonce(&path, b"updated", start_nonce).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"updated");
        assert_eq!(std::fs::read(&first).unwrap(), b"foreign-1");
        assert_eq!(std::fs::read(&second).unwrap(), b"foreign-2");
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .map(|entry| entry.path())
            .collect();
        assert_eq!(leftovers.len(), 2, "{leftovers:?}");
    }

    #[test]
    fn write_atomic_concurrent_same_target_leaves_no_temps() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.lrc");
        let handles: Vec<_> = (0..8)
            .map(|index| {
                let path = path.clone();
                std::thread::spawn(move || {
                    let content = format!("[00:0{index}.00]line {index}\n");
                    write_atomic(&path, content.as_bytes()).unwrap();
                    content
                })
            })
            .collect();
        let contents: Vec<String> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(
            contents.contains(&saved),
            "partial or corrupt write: {saved:?}"
        );
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn no_clobber_publish_is_exclusive_and_symlink_safe() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("track.lrc");
        assert!(write_atomic_no_clobber(&path, b"first").unwrap());
        assert!(!write_atomic_no_clobber(&path, b"second").unwrap());
        assert_eq!(std::fs::read(&path).unwrap(), b"first");

        let race_path = dir.path().join("race.lrc");
        let handles: Vec<_> = (0..8)
            .map(|index| {
                let race_path = race_path.clone();
                std::thread::spawn(move || {
                    write_atomic_no_clobber(&race_path, format!("winner-{index}").as_bytes())
                        .unwrap()
                })
            })
            .collect();
        let winners: Vec<bool> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(winners.iter().filter(|won| **won).count(), 1);
        let published = std::fs::read_to_string(&race_path).unwrap();
        assert!(published.starts_with("winner-"));

        #[cfg(unix)]
        {
            use std::os::unix::fs::symlink;
            let real = dir.path().join("real.lrc");
            std::fs::write(&real, b"real").unwrap();
            let link = dir.path().join("link.lrc");
            symlink(&real, &link).unwrap();
            assert!(!write_atomic_no_clobber(&link, b"hostile").unwrap());
            assert_eq!(std::fs::read(&real).unwrap(), b"real");
            assert!(
                std::fs::symlink_metadata(&link)
                    .unwrap()
                    .file_type()
                    .is_symlink()
            );
        }

        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    #[cfg(unix)]
    fn write_atomic_refuses_symlink_readonly_and_nonregular_targets() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("real.lrc");
        std::fs::write(&real, b"real").unwrap();
        let link = dir.path().join("link.lrc");
        symlink(&real, &link).unwrap();
        let err = write_atomic(&link, b"hostile").unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert_eq!(std::fs::read(&real).unwrap(), b"real");
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );

        let missing = dir.path().join("missing.lrc");
        let dangling = dir.path().join("dangling.lrc");
        symlink(&missing, &dangling).unwrap();
        let err = write_atomic(&dangling, b"hostile").unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert!(!missing.exists());
        assert!(
            std::fs::symlink_metadata(&dangling)
                .unwrap()
                .file_type()
                .is_symlink()
        );

        let readonly = dir.path().join("readonly.lrc");
        std::fs::write(&readonly, b"keep").unwrap();
        std::fs::set_permissions(&readonly, std::fs::Permissions::from_mode(0o444)).unwrap();
        let err = write_atomic(&readonly, b"hostile").unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert_eq!(std::fs::read(&readonly).unwrap(), b"keep");

        let directory = dir.path().join("directory.lrc");
        std::fs::create_dir(&directory).unwrap();
        let err = write_atomic(&directory, b"hostile").unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert!(directory.is_dir());

        let fresh = dir.path().join("fresh.lrc");
        write_atomic(&fresh, b"fresh").unwrap();
        let mode = std::fs::metadata(&fresh).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);

        let existing = dir.path().join("existing.lrc");
        std::fs::write(&existing, b"old").unwrap();
        std::fs::set_permissions(&existing, std::fs::Permissions::from_mode(0o640)).unwrap();
        write_atomic(&existing, b"new").unwrap();
        assert_eq!(std::fs::read(&existing).unwrap(), b"new");
        let mode = std::fs::metadata(&existing).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);

        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }
}
