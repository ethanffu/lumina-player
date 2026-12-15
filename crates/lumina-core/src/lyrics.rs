//! Pure-Rust synchronized (LRC) and unsynced lyrics parsing and discovery.
//!
//! Supports multi-timestamp lines, `[offset:]` tags, bilingual translations,
//! sidecar `.lrc` discovery and UTF-8 / UTF-16 / GB18030 decoding.

use std::path::{Path, PathBuf};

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
}

impl Lyrics {
    /// Index of the active lyric line at `position_secs`.
    ///
    /// Accounts for the global `[offset:]` adjustment and returns `None`
    /// before the first line or for unsynced lyrics.
    pub fn active_index(&self, position_secs: f64) -> Option<usize> {
        if !self.synced || self.lines.is_empty() || !position_secs.is_finite() {
            return None;
        }
        let target = position_secs - self.offset_secs;
        let count = self
            .lines
            .partition_point(|line| line.time_secs <= target + 1e-6);
        if count == 0 { None } else { Some(count - 1) }
    }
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
        for ch in fraction_text.chars() {
            let digit = ch.to_digit(10)? as f64;
            fraction = fraction * 10.0 + digit;
            scale *= 10.0;
        }
        fraction /= scale;
    }
    Some(minutes as f64 * 60.0 + seconds as f64 + fraction)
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
            if !text.is_empty() {
                for timestamp in timestamps {
                    timestamped.push(TimestampedLine {
                        time: timestamp,
                        order: line_order,
                        text: text.clone(),
                    });
                }
                line_order += 1;
            }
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

/// Load lyrics for an audio file, preferring a sidecar `.lrc` over embedded
/// tag lyrics.
pub fn load_lyrics_for_audio(path: &Path, embedded: Option<&str>) -> Option<Lyrics> {
    if let Some(sidecar) = discover_sidecar_lrc(path)
        && let Ok(bytes) = std::fs::read(&sidecar)
    {
        let raw = decode_lyrics_bytes(&bytes);
        if let Some(lyrics) = parse_lrc(&raw, LyricsSource::SidecarFile) {
            return Some(lyrics);
        }
    }
    let embedded = embedded?;
    parse_lrc(embedded, LyricsSource::EmbeddedTag)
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
        assert_eq!(lyrics.lines[0].text, "Sidecar line");

        let dir2 = tempfile::tempdir().unwrap();
        let audio2 = dir2.path().join("other.mp3");
        std::fs::write(&audio2, b"audio").unwrap();
        let embedded = load_lyrics_for_audio(&audio2, Some("[00:02.00]Embedded line")).unwrap();
        assert_eq!(embedded.source, LyricsSource::EmbeddedTag);
        assert_eq!(embedded.lines[0].text, "Embedded line");
        assert!(load_lyrics_for_audio(&audio2, None).is_none());
    }
}
