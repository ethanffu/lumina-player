//! CUE sheet parsing and multi-track lossless queue expansion.
//!
//! Supports UTF-8 (with or without BOM), UTF-16 LE/BE (BOM or detected
//! heuristically) and GB18030/GBK via `encoding_rs`. Tracks reference sibling
//! audio files resolved safely next to the `.cue` sheet, with `INDEX 01`
//! timestamps converted from `MM:SS:FF` (75 frames per second) to seconds.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use crate::backend::{CoreError, MediaSource};
use crate::playlist::PlaylistItem;

/// Audio extensions probed when a CUE sheet omits an explicit `FILE` line.
const CUE_AUDIO_EXTENSIONS: &[&str] = &[
    "flac", "wav", "wave", "ape", "wv", "tta", "aiff", "aif", "alac", "m4a", "mp3", "ogg", "opus",
    "mpc",
];

/// One parsed audio track from a CUE sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct CueTrack {
    /// Track number from `TRACK NN AUDIO`.
    pub number: u32,
    pub title: Option<String>,
    pub performer: Option<String>,
    /// Resolved sibling audio file path.
    pub file: PathBuf,
    /// Start offset in seconds computed from `INDEX 01 MM:SS:FF`.
    pub start_secs: f64,
    /// End offset in seconds (next track start on the same file), if known.
    pub end_secs: Option<f64>,
}

impl CueTrack {
    /// Track duration when the following track boundary is known.
    pub fn duration_secs(&self) -> Option<f64> {
        self.end_secs.map(|end| (end - self.start_secs).max(0.0))
    }
}

/// Parsed album-level metadata and audio tracks from a CUE sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct CueSheet {
    pub title: Option<String>,
    pub performer: Option<String>,
    pub tracks: Vec<CueTrack>,
}

impl CueSheet {
    /// Total album duration across every track, including multi-file sheets.
    ///
    /// Tracks followed by another track in the same file use the explicit
    /// `end_secs` boundary. The final track of each referenced file is
    /// measured against that file's probed duration (subtracting its start
    /// offset), so multi-file CUE albums sum every backing file once.
    pub fn total_duration_secs(&self) -> Option<f64> {
        cue_sheet_total_duration(self)
    }
}

/// Compute total album duration across every track of `sheet`.
pub fn cue_sheet_total_duration(sheet: &CueSheet) -> Option<f64> {
    if sheet.tracks.is_empty() {
        return None;
    }
    let mut file_durations: HashMap<PathBuf, Option<f64>> = HashMap::new();
    let mut total = 0.0;
    let mut any_duration = false;
    for track in &sheet.tracks {
        let duration = if let Some(end_secs) = track.end_secs {
            Some((end_secs - track.start_secs).max(0.0))
        } else {
            let file_duration = *file_durations.entry(track.file.clone()).or_insert_with(|| {
                crate::metadata::extract_audio_metadata(&track.file)
                    .ok()
                    .map(|metadata| metadata.duration_secs)
                    .filter(|secs| secs.is_finite() && *secs > 0.0)
            });
            file_duration.map(|duration| (duration - track.start_secs).max(0.0))
        };
        if let Some(duration) = duration.filter(|secs| secs.is_finite() && *secs > 0.0) {
            total += duration;
            any_duration = true;
        }
    }
    (any_duration && total > 0.0).then_some(total)
}

/// True when `path` has a `.cue` extension (case-insensitive).
pub fn is_cue_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("cue"))
}

/// Decode raw CUE bytes, handling UTF-8 BOM, UTF-16 LE/BE and GB18030/GBK.
pub fn decode_cue_bytes(bytes: &[u8]) -> String {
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
    // Heuristic BOM-less UTF-16 detection for sheets exported by older tools.
    if bytes.len() >= 4 && bytes.len().is_multiple_of(2) {
        let pairs = bytes.len() / 2;
        let even_zeroes = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pair| pair[0] == 0)
            .count();
        let odd_zeroes = bytes
            .as_chunks::<2>()
            .0
            .iter()
            .filter(|pair| pair[1] == 0)
            .count();
        if odd_zeroes > pairs / 4 && even_zeroes < pairs / 16 {
            return encoding_rs::UTF_16LE
                .decode_without_bom_handling(bytes)
                .0
                .into_owned();
        }
        if even_zeroes > pairs / 4 && odd_zeroes < pairs / 16 {
            return encoding_rs::UTF_16BE
                .decode_without_bom_handling(bytes)
                .0
                .into_owned();
        }
    }
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => encoding_rs::GB18030
            .decode_without_bom_handling(bytes)
            .0
            .into_owned(),
    }
}

/// Parse a CUE `MM:SS:FF` timestamp (75 frames per second) into seconds.
pub fn parse_cue_index_time(value: &str) -> Option<f64> {
    let mut parts = value.trim().split(':');
    let minutes_text = parts.next()?;
    let seconds_text = parts.next()?;
    let frames_text = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    if minutes_text.is_empty()
        || seconds_text.is_empty()
        || frames_text.is_empty()
        || !minutes_text.chars().all(|ch| ch.is_ascii_digit())
        || !seconds_text.chars().all(|ch| ch.is_ascii_digit())
        || !frames_text.chars().all(|ch| ch.is_ascii_digit())
    {
        return None;
    }
    let minutes: u64 = minutes_text.parse().ok()?;
    let seconds: u64 = seconds_text.parse().ok()?;
    let frames: u64 = frames_text.parse().ok()?;
    if seconds >= 60 || frames >= 75 {
        return None;
    }
    Some(minutes as f64 * 60.0 + seconds as f64 + frames as f64 / 75.0)
}

fn parse_quoted_value(rest: &str) -> String {
    let trimmed = rest.trim();
    if let Some(after_open) = trimmed.strip_prefix('"') {
        // CUE sheets do not use C-style backslash escapes; keep backslashes
        // verbatim (important for Windows paths and titles such as `AC\DC`).
        let value = after_open
            .split_once('"')
            .map(|(value, _)| value)
            .unwrap_or(after_open);
        return value.trim().to_string();
    }
    // Unquoted value: keep everything before a trailing file-type token only
    // for FILE directives handled separately; otherwise use the full text.
    trimmed.to_string()
}

fn parse_file_name(rest: &str) -> Option<String> {
    let trimmed = rest.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('"') {
        let value = parse_quoted_value(trimmed);
        return (!value.is_empty()).then_some(value);
    }
    // Unquoted file names: everything before the trailing WAVE/MP3/FLAC token.
    let mut tokens: Vec<&str> = trimmed.split_whitespace().collect();
    if tokens.len() > 1 {
        tokens.pop();
    }
    let value = tokens.join(" ");
    (!value.is_empty()).then_some(value)
}

fn find_case_insensitive_entry(parent: &Path, wanted: &str) -> Option<PathBuf> {
    let entries = std::fs::read_dir(parent).ok()?;
    let mut matches: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.eq_ignore_ascii_case(wanted))
        })
        .collect();
    matches.sort();
    matches.into_iter().next()
}

/// Resolve a `FILE` directive safely as a sibling of the CUE sheet. Path
/// components are stripped so a sheet can never escape its directory.
pub fn resolve_cue_audio_file(cue_path: &Path, raw_file: &str) -> Option<PathBuf> {
    let parent = cue_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let raw = raw_file.trim();
    if !raw.is_empty() {
        if raw.contains('\0') {
            return None;
        }
        let name = raw.rsplit(['/', '\\']).next().unwrap_or("");
        if name.is_empty()
            || name == "."
            || name == ".."
            || name.contains('/')
            || name.contains('\\')
            || name.contains('\0')
        {
            return None;
        }
        let direct = parent.join(name);
        if direct.is_file() {
            return Some(direct);
        }
        if let Some(matched) = find_case_insensitive_entry(parent, name) {
            return Some(matched);
        }
        return Some(direct);
    }
    // No FILE directive: probe for a sibling audio file named after the cue.
    let stem = cue_path.file_stem()?.to_string_lossy();
    for ext in CUE_AUDIO_EXTENSIONS {
        let wanted = format!("{stem}.{ext}");
        if let Some(found) = find_case_insensitive_entry(parent, &wanted) {
            return Some(found);
        }
    }
    None
}

/// Parse CUE sheet text, resolving referenced audio files relative to
/// `cue_path`.
pub fn parse_cue(content: &str, cue_path: &Path) -> Result<CueSheet, CoreError> {
    let content = content.strip_prefix('\u{feff}').unwrap_or(content);
    let mut sheet = CueSheet {
        title: None,
        performer: None,
        tracks: Vec::new(),
    };
    struct PendingTrack {
        number: u32,
        title: Option<String>,
        performer: Option<String>,
        file_raw: Option<String>,
        start_secs: Option<f64>,
    }
    let mut pending: Vec<PendingTrack> = Vec::new();
    let mut current: Option<PendingTrack> = None;
    let mut skipping_track = false;
    let mut current_file: Option<String> = None;

    let flush_current = |current: &mut Option<PendingTrack>, pending: &mut Vec<PendingTrack>| {
        if let Some(track) = current.take() {
            pending.push(track);
        }
    };

    for (line_number, raw_line) in content.lines().enumerate() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with("REM ") || line.eq_ignore_ascii_case("REM") {
            continue;
        }
        let Some(split_at) = line.find(char::is_whitespace) else {
            continue;
        };
        let keyword = line[..split_at].to_ascii_uppercase();
        let rest = line[split_at..].trim();
        match keyword.as_str() {
            "FILE" => {
                if let Some(file) = parse_file_name(rest) {
                    if let Some(track) = current.as_mut()
                        && track.start_secs.is_none()
                    {
                        track.file_raw = Some(file.clone());
                    }
                    current_file = Some(file);
                }
            }
            "TRACK" => {
                flush_current(&mut current, &mut pending);
                let mut tokens = rest.split_whitespace();
                let number = tokens
                    .next()
                    .and_then(|value| value.parse::<u32>().ok())
                    .ok_or_else(|| {
                        CoreError::InvalidInput(format!(
                            "invalid TRACK directive on line {}",
                            line_number + 1
                        ))
                    })?;
                let kind = tokens.next().unwrap_or("AUDIO");
                if kind.eq_ignore_ascii_case("AUDIO") {
                    skipping_track = false;
                    current = Some(PendingTrack {
                        number,
                        title: None,
                        performer: None,
                        file_raw: current_file.clone(),
                        start_secs: None,
                    });
                } else {
                    skipping_track = true;
                    current = None;
                }
            }
            "TITLE" => {
                let value = parse_quoted_value(rest);
                if value.is_empty() {
                    continue;
                }
                if let Some(track) = current.as_mut() {
                    track.title = Some(value);
                } else if !skipping_track {
                    sheet.title = Some(value);
                }
            }
            "PERFORMER" => {
                let value = parse_quoted_value(rest);
                if value.is_empty() {
                    continue;
                }
                if let Some(track) = current.as_mut() {
                    track.performer = Some(value);
                } else if !skipping_track {
                    sheet.performer = Some(value);
                }
            }
            "INDEX" => {
                let mut tokens = rest.split_whitespace();
                let Some(index) = tokens.next().and_then(|v| v.parse::<u32>().ok()) else {
                    continue;
                };
                let Some(time) = tokens.next().and_then(parse_cue_index_time) else {
                    continue;
                };
                if index == 1
                    && let Some(track) = current.as_mut()
                {
                    track.start_secs = Some(time);
                }
            }
            _ => {}
        }
    }
    flush_current(&mut current, &mut pending);

    let default_file = if current_file.is_none() {
        resolve_cue_audio_file(cue_path, "")
    } else {
        None
    };

    for track in pending {
        let Some(start_secs) = track.start_secs else {
            continue;
        };
        let file = match track.file_raw.as_deref() {
            Some(raw) => resolve_cue_audio_file(cue_path, raw).ok_or_else(|| {
                CoreError::InvalidInput(format!(
                    "invalid FILE directive for track {}",
                    track.number
                ))
            })?,
            None => default_file.clone().ok_or_else(|| {
                CoreError::InvalidInput(format!(
                    "no audio FILE found for CUE track {}",
                    track.number
                ))
            })?,
        };
        sheet.tracks.push(CueTrack {
            number: track.number,
            title: track.title.filter(|value| !value.trim().is_empty()),
            performer: track
                .performer
                .filter(|value| !value.trim().is_empty())
                .or_else(|| sheet.performer.clone()),
            file,
            start_secs,
            end_secs: None,
        });
    }

    if sheet.tracks.is_empty() {
        return Err(CoreError::InvalidInput(
            "CUE sheet contains no audio tracks with INDEX 01".to_string(),
        ));
    }

    // Compute each track's end boundary from the next track on the same file.
    for index in 0..sheet.tracks.len() {
        if let Some(next) = sheet.tracks.get(index + 1)
            && next.file == sheet.tracks[index].file
            && next.start_secs > sheet.tracks[index].start_secs
        {
            sheet.tracks[index].end_secs = Some(next.start_secs);
        }
    }

    Ok(sheet)
}

/// Parse raw CUE bytes, decoding UTF-8 / UTF-16 / GB18030 first.
pub fn parse_cue_bytes(bytes: &[u8], cue_path: &Path) -> Result<CueSheet, CoreError> {
    let text = decode_cue_bytes(bytes);
    parse_cue(&text, cue_path)
}

/// Load and parse a `.cue` file from disk.
pub fn load_cue_sheet(cue_path: &Path) -> Result<CueSheet, CoreError> {
    let bytes = std::fs::read(cue_path)?;
    parse_cue_bytes(&bytes, cue_path)
}

/// Alias for [`load_cue_sheet`] naming the input as a CUE file.
pub fn parse_cue_file(cue_path: &Path) -> Result<CueSheet, CoreError> {
    load_cue_sheet(cue_path)
}

/// Convert a parsed CUE sheet into queue entries with `start_secs`/`end_secs`
/// boundaries pointing at the referenced audio file(s).
pub fn cue_sheet_to_playlist_items(sheet: &CueSheet) -> Vec<PlaylistItem> {
    sheet
        .tracks
        .iter()
        .map(|track| {
            // Fallback titles stay locale-neutral (number + file stem) so core
            // never injects English words into the queue.
            let fallback = track
                .file
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .filter(|stem| !stem.trim().is_empty());
            let title = track
                .title
                .clone()
                .filter(|title| !title.trim().is_empty())
                .or_else(|| {
                    track
                        .performer
                        .clone()
                        .filter(|performer| !performer.trim().is_empty())
                        .map(|performer| match &fallback {
                            Some(stem) => format!("{performer} - {stem}"),
                            None => performer,
                        })
                })
                .unwrap_or_else(|| match &fallback {
                    Some(stem) => format!("{:02} - {stem}", track.number),
                    None => format!("{:02}", track.number),
                });
            PlaylistItem {
                source: MediaSource::LocalPath(track.file.clone()),
                title,
                duration_secs: track.duration_secs(),
                start_secs: Some(track.start_secs),
                end_secs: track.end_secs,
            }
        })
        .collect()
}

/// Parse and expand a `.cue` file into queue entries.
pub fn cue_to_playlist_items(cue_path: &Path) -> Result<Vec<PlaylistItem>, CoreError> {
    let sheet = load_cue_sheet(cue_path)?;
    Ok(cue_sheet_to_playlist_items(&sheet))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_index_times_with_75_fps_frames() {
        assert_eq!(parse_cue_index_time("00:00:00"), Some(0.0));
        assert_eq!(parse_cue_index_time("01:02:37"), Some(62.0 + 37.0 / 75.0));
        assert_eq!(parse_cue_index_time("03:20:74"), Some(200.0 + 74.0 / 75.0));
        // Frames above 74 and seconds above 59 are rejected.
        assert_eq!(parse_cue_index_time("00:60:00"), None);
        assert_eq!(parse_cue_index_time("00:00:75"), None);
        assert_eq!(parse_cue_index_time("bad"), None);
        assert_eq!(parse_cue_index_time("1:2"), None);
    }

    #[test]
    fn parses_utf8_cue_with_performer_title_and_track_boundaries() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("Album.flac");
        std::fs::write(&audio, b"fake").unwrap();
        let cue_path = dir.path().join("album.cue");
        let content = r#"
REM GENRE Jazz
PERFORMER "Album Artist"
TITLE "My Album"
FILE "Album.flac" WAVE
  TRACK 01 AUDIO
    TITLE "Opening"
    PERFORMER "Track Artist"
    INDEX 01 00:00:00
  TRACK 02 AUDIO
    TITLE "Second Song"
    INDEX 01 01:02:37
  TRACK 03 AUDIO
    TITLE "Finale"
    INDEX 01 03:20:00
"#;
        let sheet = parse_cue(content, &cue_path).unwrap();
        assert_eq!(sheet.title.as_deref(), Some("My Album"));
        assert_eq!(sheet.performer.as_deref(), Some("Album Artist"));
        assert_eq!(sheet.tracks.len(), 3);
        assert_eq!(sheet.tracks[0].number, 1);
        assert_eq!(sheet.tracks[0].title.as_deref(), Some("Opening"));
        assert_eq!(sheet.tracks[0].performer.as_deref(), Some("Track Artist"));
        assert_eq!(sheet.tracks[0].file, audio);
        assert_eq!(sheet.tracks[0].start_secs, 0.0);
        assert_eq!(sheet.tracks[1].start_secs, 62.0 + 37.0 / 75.0);
        assert_eq!(sheet.tracks[1].end_secs, Some(200.0));
        assert_eq!(sheet.tracks[1].performer.as_deref(), Some("Album Artist"));
        assert_eq!(sheet.tracks[2].end_secs, None);
        assert_eq!(sheet.tracks[2].start_secs, 200.0);

        let items = cue_sheet_to_playlist_items(&sheet);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "Opening");
        assert_eq!(items[0].start_secs, Some(0.0));
        assert_eq!(items[0].end_secs, Some(62.0 + 37.0 / 75.0));
        assert_eq!(items[1].source, MediaSource::LocalPath(audio.clone()));
        assert!(items[1].duration_secs.unwrap() > 0.0);
    }

    #[test]
    fn decodes_utf16_and_gb18030_cues() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("song.flac");
        std::fs::write(&audio, b"fake").unwrap();
        let cue_path = dir.path().join("song.cue");
        let text = "PERFORMER \"歌手\"\nTITLE \"专辑\"\nFILE \"song.flac\" WAVE\nTRACK 01 AUDIO\nTITLE \"歌曲\"\nINDEX 01 00:00:00\n";

        let gb = encoding_rs::GB18030.encode(text).0.into_owned();
        let decoded = decode_cue_bytes(&gb);
        let sheet = parse_cue(&decoded, &cue_path).unwrap();
        assert_eq!(sheet.performer.as_deref(), Some("歌手"));
        assert_eq!(sheet.tracks[0].title.as_deref(), Some("歌曲"));

        let mut utf16_le = vec![0xFF, 0xFE];
        for unit in text.encode_utf16() {
            utf16_le.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_cue_bytes(&utf16_le), text);

        let mut utf16_be = vec![0xFE, 0xFF];
        for unit in text.encode_utf16() {
            utf16_be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(decode_cue_bytes(&utf16_be), text);
    }

    #[test]
    fn resolves_sibling_audio_case_insensitively_and_blocks_traversal() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("Album.FLAC");
        std::fs::write(&audio, b"fake").unwrap();
        let cue_path = dir.path().join("album.cue");
        let content = "FILE \"../../album.flac\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\n";
        let sheet = parse_cue(content, &cue_path).unwrap();
        assert_eq!(sheet.tracks[0].file, audio);
        assert!(sheet.tracks[0].file.starts_with(dir.path()));

        // Missing explicit FILE falls back to a sibling named after the cue.
        let fallback_dir = tempfile::tempdir().unwrap();
        let flac = fallback_dir.path().join("Album.flac");
        std::fs::write(&flac, b"fake").unwrap();
        let fallback_cue = fallback_dir.path().join("Album.cue");
        let sheet = parse_cue("TRACK 01 AUDIO\nINDEX 01 00:00:00\n", &fallback_cue).unwrap();
        assert_eq!(sheet.tracks[0].file, flac);
    }

    #[test]
    fn untitled_cue_track_fallbacks_are_locale_neutral() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("Album.flac");
        std::fs::write(&audio, b"fake").unwrap();
        let cue_path = dir.path().join("album.cue");
        let content = "FILE \"Album.flac\" WAVE\nTRACK 01 AUDIO\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nPERFORMER \"Artist\"\nINDEX 01 00:01:00\n";
        let sheet = parse_cue(content, &cue_path).unwrap();
        let items = cue_sheet_to_playlist_items(&sheet);
        assert_eq!(items[0].title, "01 - Album");
        assert_eq!(items[1].title, "Artist - Album");
        assert!(!items.iter().any(|item| item.title.contains("Track ")));
    }

    #[test]
    fn load_cue_file_expands_tracks() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("album.flac");
        std::fs::write(&audio, b"fake").unwrap();
        let cue_path = dir.path().join("album.cue");
        std::fs::write(
            &cue_path,
            "TITLE \"Album\"\nFILE \"album.flac\" WAVE\nTRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:01:30\n",
        )
        .unwrap();
        let items = cue_to_playlist_items(&cue_path).unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].end_secs, Some(1.4));
        assert_eq!(items[1].start_secs, Some(1.4));
        assert!(is_cue_path(&cue_path));
        assert!(!is_cue_path(&audio));
    }
    #[test]
    fn rejects_unsafe_cue_file_paths_and_handles_windows_separators() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("Album.flac");
        std::fs::write(&audio, b"fake").unwrap();
        let cue = dir.path().join("album.cue");

        for unsafe_file in ["../../..", "/etc/..", "/", "foo/..", "..\\..", "bad\0name"] {
            assert_eq!(
                resolve_cue_audio_file(&cue, unsafe_file),
                None,
                "expected {unsafe_file:?} to be rejected"
            );
        }
        assert_eq!(
            resolve_cue_audio_file(&cue, "C:\\Music\\Album.flac"),
            Some(audio.clone())
        );
        let sheet = parse_cue(
            "TITLE \"AC\\DC\"\nFILE \"C:\\Music\\Album.flac\" WAVE\nTRACK 01 AUDIO\nTITLE \"Back in Black\"\nINDEX 01 00:00:00\n",
            &cue,
        )
        .unwrap();
        assert_eq!(sheet.title.as_deref(), Some("AC\\DC"));
        assert_eq!(sheet.tracks[0].title.as_deref(), Some("Back in Black"));
        assert_eq!(sheet.tracks[0].file, audio);

        let quoted = parse_quoted_value("\"AC\\DC\"");
        assert_eq!(quoted, "AC\\DC");
    }

    #[test]
    fn parses_multifile_eac_cue_with_late_file_directive() {
        let dir = tempfile::tempdir().unwrap();
        let pf1 = dir.path().join("01.flac");
        let pf2 = dir.path().join("02.flac");
        let cue = dir.path().join("album.cue");
        let content = "FILE \"01.flac\" WAVE\nTRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\nTRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 00 00:00:00\nFILE \"02.flac\" WAVE\nINDEX 01 00:00:00\n";
        let sheet = parse_cue(content, &cue).unwrap();
        assert_eq!(sheet.tracks.len(), 2);
        assert_eq!(sheet.tracks[0].file, pf1);
        assert_eq!(sheet.tracks[1].file, pf2);
        assert_eq!(sheet.tracks[1].start_secs, 0.0);
        assert_eq!(sheet.tracks[1].end_secs, None);
    }
}
