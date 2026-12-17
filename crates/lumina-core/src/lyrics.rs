//! Pure-Rust synchronized (LRC) and unsynced lyrics parsing and discovery.
//!
//! Supports multi-timestamp lines, `[offset:]` tags, bilingual translations,
//! sidecar `.lrc` discovery and UTF-8 / UTF-16 / GB18030 decoding.

use std::path::{Path, PathBuf};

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
        let raw = decode_lyrics_bytes(&bytes);
        let updated = self.update_lrc_offset_tag(&raw);
        write_atomic(path, updated.as_bytes())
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

/// Rewrite or insert the LRC `[offset:ms]` metadata tag in `raw`.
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
    let mut lines = Vec::new();
    let mut replaced = false;
    for line in raw.lines() {
        let (rewritten, removed_duplicate) = rewrite_offset_tags_in_line(line, &tag, &mut replaced);
        if removed_duplicate && rewritten.trim().is_empty() {
            continue;
        }
        lines.push(rewritten);
    }
    if !replaced {
        lines.insert(0, tag);
    }
    let mut out = lines.join("\n");
    if raw.ends_with('\n') {
        out.push('\n');
    }
    out
}

/// Write bytes atomically via a sibling temporary file + rename.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    use std::io::Write as _;
    let parent = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    std::fs::create_dir_all(parent)?;
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "lyrics.lrc".to_string());
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let temp = parent.join(format!(".{file_name}.{}.{}.tmp", std::process::id(), nonce));
    let write_result = (|| -> std::io::Result<()> {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_result {
        let _ = std::fs::remove_file(&temp);
        return Err(err.into());
    }
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        // Fallback for filesystems where rename over an existing file fails.
        if let Err(write_err) = std::fs::write(path, bytes) {
            return Err(CoreError::Io(write_err));
        }
        tracing::debug!(%err, path = %path.display(), "atomic rename failed; wrote in place");
    }
    Ok(())
}

/// Decode raw lyric bytes, handling UTF-8 BOM, UTF-16 LE/BE BOM, strict UTF-8
/// and a GB18030 (superset of GBK/GB2312) fallback for Chinese files.
pub fn decode_lyrics_bytes(bytes: &[u8]) -> String {
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8_lossy(rest).into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return encoding_rs::UTF_16LE
            .decode_without_bom_handling(rest)
            .0
            .into_owned();
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return encoding_rs::UTF_16BE
            .decode_without_bom_handling(rest)
            .0
            .into_owned();
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::GB18030
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
    }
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
}
