//! Pure-Rust external subtitle parsing, encoding decoding, cue lookup, text
//! search and `.srt` / `.vtt` / `.ass` / `.ssa` timestamp shifting / atomic
//! write-back.
//!
//! Supports SubRip (`.srt`), WebVTT (`.vtt`) and Advanced SubStation Alpha
//! (`.ass` / `.ssa`) files. The parser has no native dependency and relies on
//! `encoding_rs` for UTF-8, UTF-16, GB18030, Big5, Shift-JIS, EUC-KR and
//! Windows-1252 decoding.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use encoding_rs::{
    BIG5, EUC_KR, Encoding, GB18030, SHIFT_JIS, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252,
};

use crate::backend::CoreError;

mod extraction;
pub use extraction::{
    EMBEDDED_SUBTITLE_EXTRACTION_TIMEOUT_SECS, extract_embedded_subtitle_to_cache,
    is_extractable_text_subtitle_codec,
};

/// Codepage value selecting automatic encoding detection.
pub const SUBTITLE_CODEPAGE_AUTO: &str = "auto";

/// Quick subtitle encoding override options offered in the Subtitles menu.
pub const SUBTITLE_CODEPAGE_OPTIONS: [(&str, &str); 7] = [
    ("Auto", SUBTITLE_CODEPAGE_AUTO),
    ("UTF-8", "utf-8"),
    ("GB18030", "gb18030"),
    ("Big5", "big5"),
    ("Shift-JIS", "shift_jis"),
    ("EUC-KR", "euc-kr"),
    ("Windows-1252", "windows-1252"),
];

/// Supported external subtitle container formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SubtitleFormat {
    Srt,
    Vtt,
    Ass,
    Ssa,
}

impl SubtitleFormat {
    /// Detect the format from a file extension (case-insensitive).
    pub fn from_path(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        match extension.as_str() {
            "srt" => Some(Self::Srt),
            "vtt" => Some(Self::Vtt),
            "ass" => Some(Self::Ass),
            "ssa" => Some(Self::Ssa),
            _ => None,
        }
    }

    /// Stable format name used in diagnostics and tests.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Srt => "srt",
            Self::Vtt => "vtt",
            Self::Ass => "ass",
            Self::Ssa => "ssa",
        }
    }
}

/// One timed subtitle cue with plain display text.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleCue {
    pub start_secs: f64,
    pub end_secs: f64,
    pub text: String,
}

/// Parsed subtitle document with cue lookup and text search helpers.
#[derive(Debug, Clone, PartialEq)]
pub struct SubtitleDocument {
    pub format: SubtitleFormat,
    pub cues: Vec<SubtitleCue>,
}

impl SubtitleDocument {
    /// Parse `content` using an explicit subtitle format.
    pub fn parse(format: SubtitleFormat, content: &str) -> Self {
        let cues = match format {
            SubtitleFormat::Srt => parse_srt(content),
            SubtitleFormat::Vtt => parse_vtt(content),
            SubtitleFormat::Ass | SubtitleFormat::Ssa => parse_ass(content),
        };
        Self { format, cues }
    }

    /// Detect the format from the extension (falling back to content sniffing)
    /// and parse a subtitle file using an optional encoding override.
    pub fn from_path(path: &Path, encoding_override: Option<&str>) -> Result<Self, CoreError> {
        validate_encoding_override_label(encoding_override)?;
        let bytes = std::fs::read(path)?;
        let content = decode_subtitle_bytes(&bytes, encoding_override);
        let format = SubtitleFormat::from_path(path)
            .or_else(|| detect_subtitle_format(&content))
            .ok_or_else(|| {
                CoreError::InvalidInput(format!("unsupported subtitle format: {}", path.display()))
            })?;
        Ok(Self::parse(format, &content))
    }

    /// Number of parsed cues.
    pub fn len(&self) -> usize {
        self.cues.len()
    }

    /// True when no cues were parsed.
    pub fn is_empty(&self) -> bool {
        self.cues.is_empty()
    }

    /// Index of the cue active at `position_secs`, if any.
    pub fn active_cue_index(&self, position_secs: f64) -> Option<usize> {
        active_cue_index(&self.cues, position_secs)
    }

    /// Active cue and its index at `position_secs`.
    pub fn active_cue(&self, position_secs: f64) -> Option<(usize, &SubtitleCue)> {
        let index = self.active_cue_index(position_secs)?;
        self.cues.get(index).map(|cue| (index, cue))
    }

    /// Indices of cues whose text contains `query` (case-insensitive).
    /// An empty query matches every cue.
    pub fn search(&self, query: &str) -> Vec<usize> {
        search_cues(&self.cues, query)
    }
}

/// Index of the cue active at `position_secs` (`start <= position < end`).
pub fn active_cue_index(cues: &[SubtitleCue], position_secs: f64) -> Option<usize> {
    if !position_secs.is_finite() || position_secs < 0.0 {
        return None;
    }
    cues.iter()
        .position(|cue| position_secs >= cue.start_secs && position_secs < cue.end_secs)
        .or_else(|| {
            cues.iter()
                .rposition(|cue| (position_secs - cue.end_secs).abs() < 1e-6)
        })
}

/// Indices of cues whose text contains `query` (case-insensitive).
pub fn search_cues(cues: &[SubtitleCue], query: &str) -> Vec<usize> {
    let needle = query.trim().to_lowercase();
    if needle.is_empty() {
        return (0..cues.len()).collect();
    }
    cues.iter()
        .enumerate()
        .filter(|(_, cue)| cue.text.to_lowercase().contains(&needle))
        .map(|(index, _)| index)
        .collect()
}

/// Normalize user-facing encoding labels into canonical values used by the
/// quick override menu and the decoder.
pub fn normalize_codepage(value: &str) -> String {
    let trimmed = value.trim().to_ascii_lowercase().replace('_', "-");
    match trimmed.as_str() {
        "" | "auto" | "uchardet" => SUBTITLE_CODEPAGE_AUTO.to_string(),
        "utf-8" | "utf8" => "utf-8".to_string(),
        "gb18030" | "gb-18030" | "gbk" | "gb2312" => "gb18030".to_string(),
        "big5" | "big-5" | "big5-hkscs" => "big5".to_string(),
        "shift-jis" | "sjis" | "cp932" => "shift_jis".to_string(),
        "euc-kr" | "euckr" | "ks-c-5601" => "euc-kr".to_string(),
        "windows-1252" | "cp1252" | "latin1" => "windows-1252".to_string(),
        "utf-16" | "utf-16le" | "utf16le" => "utf-16le".to_string(),
        "utf-16be" | "utf16be" => "utf-16be".to_string(),
        other => other.to_string(),
    }
}

/// Map an encoding label to an `encoding_rs::Encoding`.
pub fn encoding_for_label(label: &str) -> Option<&'static Encoding> {
    match normalize_codepage(label).as_str() {
        "utf-8" => Some(UTF_8),
        "utf-16le" => Some(UTF_16LE),
        "utf-16be" => Some(UTF_16BE),
        "gb18030" => Some(GB18030),
        "big5" => Some(BIG5),
        "shift_jis" => Some(SHIFT_JIS),
        "euc-kr" => Some(EUC_KR),
        "windows-1252" => Some(WINDOWS_1252),
        _ => None,
    }
}

fn strip_bom_char(text: &str) -> &str {
    text.strip_prefix('\u{feff}').unwrap_or(text)
}

fn decode_with(bytes: &[u8], encoding: &'static Encoding) -> String {
    let (decoded, _) = encoding.decode_without_bom_handling(bytes);
    strip_bom_char(&decoded).to_string()
}

/// Decode raw subtitle bytes using an optional manual encoding override.
///
/// `None`, `Some("auto")` and `Some("uchardet")` perform BOM/UTF-8/UTF-16
/// detection followed by a conservative CJK/Windows-1252 heuristic. Explicit
/// labels force the requested encoding.
pub fn decode_subtitle_bytes(bytes: &[u8], encoding_override: Option<&str>) -> String {
    decode_subtitle_bytes_with_encoding(bytes, encoding_override).1
}

fn decode_subtitle_bytes_with_encoding(
    bytes: &[u8],
    encoding_override: Option<&str>,
) -> (&'static Encoding, String) {
    let label = encoding_override
        .map(normalize_codepage)
        .unwrap_or_else(|| SUBTITLE_CODEPAGE_AUTO.to_string());
    if label != SUBTITLE_CODEPAGE_AUTO
        && let Some(encoding) = encoding_for_label(&label)
    {
        return (encoding, decode_with(bytes, encoding));
    }

    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return (UTF_8, decode_with(rest, UTF_8));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return (UTF_16LE, decode_with(rest, UTF_16LE));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return (UTF_16BE, decode_with(rest, UTF_16BE));
    }
    if let Some(encoding) = detect_utf16_without_bom(bytes) {
        return (encoding, decode_with(bytes, encoding));
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return (UTF_8, strip_bom_char(text).to_string());
    }

    let candidates: [&'static Encoding; 5] = [GB18030, BIG5, SHIFT_JIS, EUC_KR, WINDOWS_1252];
    let mut best: Option<(i64, &'static Encoding, String)> = None;
    for encoding in candidates {
        let (decoded, had_errors) = encoding.decode_without_bom_handling(bytes);
        let text = strip_bom_char(&decoded).to_string();
        let score = decode_quality_score(&text, had_errors);
        if best
            .as_ref()
            .is_none_or(|(best_score, _, _)| score > *best_score)
        {
            best = Some((score, encoding, text));
        }
    }
    best.map(|(_, encoding, text)| (encoding, text))
        .unwrap_or((UTF_8, String::new()))
}

fn validate_encoding_override_label(encoding_override: Option<&str>) -> Result<(), CoreError> {
    let Some(raw) = encoding_override else {
        return Ok(());
    };
    let label = normalize_codepage(raw);
    if label == SUBTITLE_CODEPAGE_AUTO || encoding_for_label(&label).is_some() {
        Ok(())
    } else {
        Err(CoreError::InvalidInput(format!(
            "unsupported subtitle encoding label: {raw}"
        )))
    }
}

fn decode_subtitle_bytes_checked(
    bytes: &[u8],
    encoding_override: Option<&str>,
) -> Result<(&'static Encoding, String), CoreError> {
    validate_encoding_override_label(encoding_override)?;
    let label = encoding_override
        .map(normalize_codepage)
        .unwrap_or_else(|| SUBTITLE_CODEPAGE_AUTO.to_string());
    if label != SUBTITLE_CODEPAGE_AUTO
        && let Some(encoding) = encoding_for_label(&label)
    {
        let (decoded, had_errors) = encoding.decode_without_bom_handling(bytes);
        if had_errors {
            return Err(CoreError::InvalidInput(format!(
                "subtitle is not valid {label} text"
            )));
        }
        return Ok((encoding, strip_bom_char(&decoded).to_string()));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        let (decoded, had_errors) = UTF_8.decode_without_bom_handling(rest);
        if had_errors {
            return Err(CoreError::InvalidInput(
                "subtitle is not valid UTF-8 text".to_string(),
            ));
        }
        return Ok((UTF_8, strip_bom_char(&decoded).to_string()));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        let (decoded, had_errors) = UTF_16LE.decode_without_bom_handling(rest);
        if had_errors {
            return Err(CoreError::InvalidInput(
                "subtitle is not valid UTF-16LE text".to_string(),
            ));
        }
        return Ok((UTF_16LE, strip_bom_char(&decoded).to_string()));
    }
    if let Some(rest) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        let (decoded, had_errors) = UTF_16BE.decode_without_bom_handling(rest);
        if had_errors {
            return Err(CoreError::InvalidInput(
                "subtitle is not valid UTF-16BE text".to_string(),
            ));
        }
        return Ok((UTF_16BE, strip_bom_char(&decoded).to_string()));
    }
    if let Some(encoding) = detect_utf16_without_bom(bytes) {
        let (decoded, had_errors) = encoding.decode_without_bom_handling(bytes);
        if had_errors {
            return Err(CoreError::InvalidInput(format!(
                "subtitle is not valid {} text",
                encoding.name()
            )));
        }
        return Ok((encoding, strip_bom_char(&decoded).to_string()));
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return Ok((UTF_8, strip_bom_char(text).to_string()));
    }
    let candidates: [&'static Encoding; 5] = [GB18030, BIG5, SHIFT_JIS, EUC_KR, WINDOWS_1252];
    let mut best: Option<(i64, &'static Encoding, String, bool)> = None;
    for encoding in candidates {
        let (decoded, had_errors) = encoding.decode_without_bom_handling(bytes);
        let text = strip_bom_char(&decoded).to_string();
        let score = decode_quality_score(&text, had_errors);
        if best
            .as_ref()
            .is_none_or(|(best_score, _, _, _)| score > *best_score)
        {
            best = Some((score, encoding, text, had_errors));
        }
    }
    match best {
        Some((_, encoding, text, false)) => Ok((encoding, text)),
        _ => Err(CoreError::InvalidInput(
            "subtitle encoding could not be decoded without loss".to_string(),
        )),
    }
}

fn detect_utf16_without_bom(bytes: &[u8]) -> Option<&'static Encoding> {
    if bytes.len() < 4 {
        return None;
    }
    let sample = &bytes[..bytes.len().min(8192)];
    let pairs = sample.len() / 2;
    if pairs == 0 {
        return None;
    }
    let even_zeros = sample.iter().step_by(2).filter(|&&b| b == 0).count();
    let odd_zeros = sample
        .iter()
        .skip(1)
        .step_by(2)
        .filter(|&&b| b == 0)
        .count();
    if odd_zeros * 8 > pairs && odd_zeros > even_zeros * 4 {
        Some(UTF_16LE)
    } else if even_zeros * 8 > pairs && even_zeros > odd_zeros * 4 {
        Some(UTF_16BE)
    } else {
        None
    }
}

fn decode_quality_score(text: &str, had_errors: bool) -> i64 {
    let mut score = if had_errors { -10_000 } else { 0 };
    for ch in text.chars() {
        score += match ch {
            '\u{fffd}' => -500,
            '\u{0000}'..='\u{0008}' | '\u{000b}' | '\u{000c}' | '\u{000e}'..='\u{001f}' => -100,
            ' ' | '\n' | '\r' | '\t' => 0,
            c if c.is_ascii_graphic() => 1,
            c if is_cjk_ideograph(c) || is_kana(c) || is_hangul(c) => 6,
            c if c.is_alphanumeric() || c.is_ascii_punctuation() => 2,
            _ => 0,
        };
    }
    score
}

fn is_cjk_ideograph(ch: char) -> bool {
    matches!(ch as u32, 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF)
}

fn is_kana(ch: char) -> bool {
    matches!(ch as u32, 0x3040..=0x30FF | 0x31F0..=0x31FF)
}

fn is_hangul(ch: char) -> bool {
    matches!(ch as u32, 0xAC00..=0xD7AF | 0x1100..=0x11FF | 0x3130..=0x318F)
}

/// Infer a subtitle format from file content.
pub fn detect_subtitle_format(content: &str) -> Option<SubtitleFormat> {
    let trimmed = strip_bom_char(content).trim_start();
    if trimmed.starts_with("WEBVTT") {
        return Some(SubtitleFormat::Vtt);
    }
    if trimmed.contains("[Script Info]") || trimmed.contains("[Events]") {
        return Some(SubtitleFormat::Ass);
    }
    if content.lines().any(|line| line.contains("-->")) {
        return Some(SubtitleFormat::Srt);
    }
    None
}

fn normalize_newlines(content: &str) -> String {
    content
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .trim_start_matches('\u{feff}')
        .to_string()
}

/// Parse a timestamp (`HH:MM:SS,mmm`, `HH:MM:SS.mmm`, `MM:SS.mmm` or
/// ASS `H:MM:SS.cc`) into seconds.
pub fn parse_subtitle_timestamp(raw: &str) -> Option<f64> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let parts: Vec<&str> = trimmed.split(':').collect();
    let (hours, minutes, seconds) = match parts.as_slice() {
        [minutes, seconds] => (0u64, minutes.parse::<u64>().ok()?, *seconds),
        [hours, minutes, seconds] => (
            hours.parse::<u64>().ok()?,
            minutes.parse::<u64>().ok()?,
            *seconds,
        ),
        _ => return None,
    };
    let (whole, fraction) = match seconds.split_once([',', '.']) {
        Some((whole, fraction)) => (whole, Some(fraction)),
        None => (seconds, None),
    };
    let whole = whole.trim().parse::<u64>().ok()?;
    let millis = match fraction {
        Some(fraction) => {
            let digits: String = fraction
                .trim()
                .chars()
                .take_while(|ch| ch.is_ascii_digit())
                .collect();
            if digits.is_empty() {
                0u64
            } else {
                let mut value = digits.clone();
                while value.len() < 3 {
                    value.push('0');
                }
                value[..3].parse::<u64>().ok()?
            }
        }
        None => 0,
    };
    Some(hours as f64 * 3600.0 + minutes as f64 * 60.0 + whole as f64 + millis as f64 / 1000.0)
}

fn parse_timing_line(line: &str, vtt: bool) -> Option<(f64, f64)> {
    let (left, right) = line.split_once("-->")?;
    let start = parse_subtitle_timestamp(left)?;
    let end_token = right.split_whitespace().next()?;
    if vtt && !end_token.contains(':') {
        return None;
    }
    let end = parse_subtitle_timestamp(end_token)?;
    Some((start, end))
}

fn clean_cue_text(lines: &[&str]) -> String {
    lines
        .iter()
        .map(|line| line.trim_end())
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

/// Parse a SubRip (`.srt`) document.
pub fn parse_srt(content: &str) -> Vec<SubtitleCue> {
    let normalized = normalize_newlines(content);
    let mut cues = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let flush = |block: &mut Vec<&str>, cues: &mut Vec<SubtitleCue>| {
        if let Some(timing_index) = block.iter().position(|line| line.contains("-->"))
            && let Some((start_secs, end_secs)) = parse_timing_line(block[timing_index], false)
        {
            let text = clean_cue_text(&block[timing_index + 1..]);
            if !text.is_empty() {
                cues.push(SubtitleCue {
                    start_secs,
                    end_secs,
                    text,
                });
            }
        }
        block.clear();
    };
    for line in normalized.split('\n') {
        if line.trim().is_empty() {
            flush(&mut block, &mut cues);
        } else {
            block.push(line);
        }
    }
    flush(&mut block, &mut cues);
    cues
}

fn strip_vtt_markup(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut in_tag = false;
    for ch in line.chars() {
        match ch {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(ch),
            _ => {}
        }
    }
    out.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&nbsp;", " ")
        .replace("&lrm;", "")
        .replace("&rlm;", "")
        .replace("&amp;", "&")
}

fn is_vtt_keyword_line(line: &str, keyword: &str) -> bool {
    let trimmed = line.trim_start_matches('\u{feff}').trim_start();
    trimmed
        .strip_prefix(keyword)
        .is_some_and(|rest| rest.is_empty() || rest.chars().next().is_some_and(char::is_whitespace))
}

fn is_vtt_metadata_block_header(line: &str) -> bool {
    is_vtt_keyword_line(line, "NOTE")
        || is_vtt_keyword_line(line, "STYLE")
        || is_vtt_keyword_line(line, "REGION")
}

/// Parse a WebVTT (`.vtt`) document.
pub fn parse_vtt(content: &str) -> Vec<SubtitleCue> {
    let normalized = normalize_newlines(content);
    let lines: Vec<&str> = normalized.split('\n').collect();
    let mut cues = Vec::new();
    let mut index = 0usize;
    if let Some(first) = lines.first()
        && is_vtt_keyword_line(first, "WEBVTT")
    {
        index = 1;
    }
    while index < lines.len() {
        while index < lines.len() && lines[index].trim().is_empty() {
            index += 1;
        }
        if index >= lines.len() {
            break;
        }
        let trimmed = lines[index].trim();
        if is_vtt_metadata_block_header(trimmed) {
            while index < lines.len() && !lines[index].trim().is_empty() {
                index += 1;
            }
            continue;
        }
        let start_block = index;
        while index < lines.len() && !lines[index].trim().is_empty() {
            index += 1;
        }
        let block = &lines[start_block..index];
        let Some(timing_index) = block.iter().position(|line| line.contains("-->")) else {
            continue;
        };
        let Some((start_secs, end_secs)) = parse_timing_line(block[timing_index], true) else {
            continue;
        };
        let text = block[timing_index + 1..]
            .iter()
            .map(|line| strip_vtt_markup(line).trim_end().to_string())
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string();
        if !text.is_empty() {
            cues.push(SubtitleCue {
                start_secs,
                end_secs,
                text,
            });
        }
    }
    cues
}

fn update_ass_drawing_mode(tag: &str, drawing_mode: &mut bool) {
    for command in tag.split('\\').skip(1) {
        let command = command.trim_start();
        let Some(scale) = command.strip_prefix(['p', 'P']) else {
            continue;
        };
        let digits: String = scale.chars().take_while(char::is_ascii_digit).collect();
        if digits.is_empty() {
            continue;
        }
        if let Ok(scale) = digits.parse::<u8>() {
            *drawing_mode = scale > 0;
        }
    }
}

/// Strip ASS/SSA override tags (`{\...}`), discard vector drawing commands
/// (`\p1`..`\p9` until `\p0`), and resolve `\N`, `\n`, `\h`.
pub fn strip_ass_tags(text: &str) -> String {
    let mut without_tags = String::with_capacity(text.len());
    let mut tag_content = String::new();
    let mut in_tag = false;
    let mut drawing_mode = false;
    for ch in text.chars() {
        if in_tag {
            if ch == '}' {
                in_tag = false;
                update_ass_drawing_mode(&tag_content, &mut drawing_mode);
                tag_content.clear();
            } else {
                tag_content.push(ch);
            }
            continue;
        }
        if ch == '{' {
            in_tag = true;
            tag_content.clear();
            continue;
        }
        if !drawing_mode {
            without_tags.push(ch);
        }
    }
    let mut unescaped = String::with_capacity(without_tags.len());
    let mut chars = without_tags.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.peek().copied() {
                Some('N') | Some('n') => {
                    chars.next();
                    unescaped.push('\n');
                }
                Some('h') => {
                    chars.next();
                    unescaped.push(' ');
                }
                _ => unescaped.push(ch),
            }
        } else {
            unescaped.push(ch);
        }
    }
    unescaped
        .lines()
        .map(str::trim)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_string()
}

fn strip_prefix_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    if value.len() >= prefix.len()
        && value.is_char_boundary(prefix.len())
        && value[..prefix.len()].eq_ignore_ascii_case(prefix)
    {
        Some(&value[prefix.len()..])
    } else {
        None
    }
}

/// Parse an Advanced SubStation Alpha (`.ass` / `.ssa`) document.
pub fn parse_ass(content: &str) -> Vec<SubtitleCue> {
    let normalized = normalize_newlines(content);
    let mut cues = Vec::new();
    let mut in_events = false;
    let mut fields: Vec<String> = Vec::new();
    for line in normalized.split('\n') {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_events = trimmed.eq_ignore_ascii_case("[events]");
            continue;
        }
        if !in_events {
            continue;
        }
        if let Some(rest) = strip_prefix_ascii_case(trimmed, "format:") {
            fields = rest
                .split(',')
                .map(|field| field.trim().to_ascii_lowercase())
                .collect();
            continue;
        }
        let Some(rest) = strip_prefix_ascii_case(trimmed, "dialogue:") else {
            continue;
        };
        let field_count = if fields.len() >= 3 { fields.len() } else { 10 };
        let parts: Vec<&str> = rest.splitn(field_count, ',').collect();
        let start_index = fields
            .iter()
            .position(|field| field == "start")
            .unwrap_or(1);
        let end_index = fields.iter().position(|field| field == "end").unwrap_or(2);
        let text_index = fields.iter().position(|field| field == "text").unwrap_or(9);
        if parts.len() <= start_index || parts.len() <= end_index || parts.len() <= text_index {
            continue;
        }
        let Some(start_secs) = parse_subtitle_timestamp(parts[start_index]) else {
            continue;
        };
        let Some(end_secs) = parse_subtitle_timestamp(parts[end_index]) else {
            continue;
        };
        let raw_text = parts[text_index..].join(",");
        let text = strip_ass_tags(&raw_text);
        if !text.is_empty() {
            cues.push(SubtitleCue {
                start_secs,
                end_secs,
                text,
            });
        }
    }
    cues.sort_by(|left, right| left.start_secs.total_cmp(&right.start_secs));
    cues
}

/// Parse a subtitle file from disk, auto-detecting format and encoding.
pub fn load_subtitle_file(
    path: &Path,
    encoding_override: Option<&str>,
) -> Result<SubtitleDocument, CoreError> {
    SubtitleDocument::from_path(path, encoding_override)
}

/// Format seconds as an `.srt` timestamp (`HH:MM:SS,mmm`).
pub fn format_srt_timestamp(seconds: f64) -> String {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let total_millis = (seconds * 1000.0).round() as u64;
    let millis = total_millis % 1000;
    let total_secs = total_millis / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{hours:02}:{minutes:02}:{secs:02},{millis:03}")
}

fn shift_srt_timing_line(line: &str, delta_secs: f64) -> Option<String> {
    let arrow = line.find("-->")?;
    let start = parse_subtitle_timestamp(&line[..arrow])?;
    let right = &line[arrow + 3..];
    let right_trimmed = right.trim_start();
    let split_at = right_trimmed
        .find(char::is_whitespace)
        .unwrap_or(right_trimmed.len());
    let end = parse_subtitle_timestamp(&right_trimmed[..split_at])?;
    let suffix = &right_trimmed[split_at..];
    let shifted_start = (start + delta_secs).max(0.0);
    let shifted_end = (end + delta_secs).max(0.0);
    let suffix = if suffix.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", suffix.trim())
    };
    Some(format!(
        "{} --> {}{}",
        format_srt_timestamp(shifted_start),
        format_srt_timestamp(shifted_end),
        suffix
    ))
}

fn is_srt_cue_index_line(line: &str) -> bool {
    let trimmed = line.trim().trim_start_matches('\u{feff}');
    !trimmed.is_empty() && trimmed.chars().all(|ch| ch.is_ascii_digit())
}

fn shift_srt_line_if_timing(
    body: &str,
    delta_secs: f64,
    block_line: &mut usize,
    cue_index_line: &mut bool,
    shifted_lines: &mut usize,
) -> String {
    if body.trim().is_empty() {
        *block_line = 0;
        *cue_index_line = false;
        return body.to_string();
    }
    let (bom, content) = match body.strip_prefix('\u{feff}') {
        Some(rest) => ("\u{feff}", rest),
        None => ("", body),
    };
    let is_timing = parse_timing_line(content, false).is_some();
    let should_shift = if *block_line == 0 {
        *cue_index_line = !is_timing && is_srt_cue_index_line(content);
        is_timing
    } else {
        *block_line == 1 && *cue_index_line && is_timing
    };
    *block_line += 1;
    if should_shift && let Some(shifted) = shift_srt_timing_line(content, delta_secs) {
        *shifted_lines += 1;
        if bom.is_empty() {
            shifted
        } else {
            format!("{bom}{shifted}")
        }
    } else {
        body.to_string()
    }
}

fn shift_srt_timestamps_counted(content: &str, delta_secs: f64) -> (String, usize) {
    let delta = if delta_secs.is_finite() {
        delta_secs
    } else {
        0.0
    };
    let mut out = String::with_capacity(content.len());
    let bytes = content.as_bytes();
    let mut line_start = 0usize;
    let mut index = 0usize;
    let mut block_line = 0usize;
    let mut cue_index_line = false;
    let mut shifted_lines = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'\r' || bytes[index] == b'\n' {
            let body = &content[line_start..index];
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
            let shifted = shift_srt_line_if_timing(
                body,
                delta,
                &mut block_line,
                &mut cue_index_line,
                &mut shifted_lines,
            );
            out.push_str(&shifted);
            out.push_str(ending);
            line_start = index;
        } else {
            index += 1;
        }
    }
    if line_start < bytes.len() {
        let body = &content[line_start..];
        let shifted = shift_srt_line_if_timing(
            body,
            delta,
            &mut block_line,
            &mut cue_index_line,
            &mut shifted_lines,
        );
        out.push_str(&shifted);
    }
    (out, shifted_lines)
}

/// Shift every `.srt` timing line in `content` by `delta_secs`, clamping
/// negative resulting timestamps to zero while preserving line endings.
/// Time-like cue body text is never rewritten.
pub fn shift_srt_timestamps(content: &str, delta_secs: f64) -> String {
    shift_srt_timestamps_counted(content, delta_secs).0
}

fn map_lines_preserving_endings(content: &str, mut map: impl FnMut(&str) -> String) -> String {
    let mut out = String::with_capacity(content.len());
    let bytes = content.as_bytes();
    let mut line_start = 0usize;
    let mut index = 0usize;
    while index < bytes.len() {
        if bytes[index] == b'\r' || bytes[index] == b'\n' {
            let body = &content[line_start..index];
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
            let mapped = map(body);
            out.push_str(&mapped);
            out.push_str(ending);
            line_start = index;
        } else {
            index += 1;
        }
    }
    if line_start < bytes.len() {
        out.push_str(&map(&content[line_start..]));
    }
    out
}

/// Format seconds as a WebVTT timestamp (`MM:SS.mmm`, or `HH:MM:SS.mmm` when
/// the result is at least one hour). Negative or non-finite values clamp to
/// `00:00.000`.
pub fn format_vtt_timestamp(seconds: f64) -> String {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let total_millis = (seconds * 1000.0).round() as u64;
    let millis = total_millis % 1000;
    let total_secs = total_millis / 1000;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    if hours > 0 {
        format!("{hours:02}:{minutes:02}:{secs:02}.{millis:03}")
    } else {
        format!("{minutes:02}:{secs:02}.{millis:03}")
    }
}

/// Format seconds as an ASS/SSA timestamp (`H:MM:SS.cc`, centisecond
/// precision), clamping negative or non-finite values to `0:00:00.00`.
pub fn format_ass_timestamp(seconds: f64) -> String {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    let total_centis = (seconds * 100.0).round() as u64;
    let centis = total_centis % 100;
    let total_secs = total_centis / 100;
    let hours = total_secs / 3600;
    let minutes = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{hours}:{minutes:02}:{secs:02}.{centis:02}")
}

fn shift_vtt_timing_line(line: &str, delta_secs: f64) -> Option<String> {
    let arrow = line.find("-->")?;
    let left_raw = &line[..arrow];
    let start_token = left_raw.trim();
    if start_token.is_empty() {
        return None;
    }
    let start = parse_subtitle_timestamp(start_token)?;
    let leading_len = left_raw.len() - left_raw.trim_start().len();
    let leading = &left_raw[..leading_len];
    let right_raw = &line[arrow + 3..];
    let right_trimmed = right_raw.trim_start();
    let split_at = right_trimmed
        .find(char::is_whitespace)
        .unwrap_or(right_trimmed.len());
    let end_token = &right_trimmed[..split_at];
    if end_token.is_empty() {
        return None;
    }
    let end = parse_subtitle_timestamp(end_token)?;
    let suffix = &right_trimmed[split_at..];
    let shifted_start = (start + delta_secs).max(0.0);
    let shifted_end = (end + delta_secs).max(0.0);
    Some(format!(
        "{}{} --> {}{}",
        leading,
        format_vtt_timestamp(shifted_start),
        format_vtt_timestamp(shifted_end),
        suffix
    ))
}

fn shift_vtt_timestamps_counted(content: &str, delta_secs: f64) -> (String, usize) {
    let delta = if delta_secs.is_finite() {
        delta_secs
    } else {
        0.0
    };
    let mut block_line = 0usize;
    let mut skip_block = false;
    let mut timing_shifted = false;
    let mut shifted_lines = 0usize;
    let shifted = map_lines_preserving_endings(content, |body| {
        if body.trim().is_empty() {
            block_line = 0;
            skip_block = false;
            timing_shifted = false;
            return body.to_string();
        }
        let line_index = block_line;
        block_line += 1;
        if line_index == 0 {
            timing_shifted = false;
            if is_vtt_keyword_line(body, "WEBVTT") || is_vtt_metadata_block_header(body) {
                skip_block = true;
                return body.to_string();
            }
            skip_block = false;
        }
        if !skip_block
            && !timing_shifted
            && line_index <= 1
            && body.contains("-->")
            && let Some(shifted_line) = shift_vtt_timing_line(body, delta)
        {
            timing_shifted = true;
            shifted_lines += 1;
            return shifted_line;
        }
        body.to_string()
    });
    (shifted, shifted_lines)
}

/// Shift every WebVTT cue timing line in `content` by `delta_secs`. The
/// `WEBVTT` header, `NOTE`/`STYLE`/`REGION` blocks, cue identifiers, cue
/// settings, cue payloads and line endings are preserved; both `MM:SS.mmm`
/// and `HH:MM:SS.mmm` cue timestamps are supported and negative results clamp
/// to `00:00.000`.
pub fn shift_vtt_timestamps(content: &str, delta_secs: f64) -> String {
    shift_vtt_timestamps_counted(content, delta_secs).0
}

fn shift_ass_timing_field(raw: &str, delta_secs: f64) -> Option<String> {
    let value = raw.trim();
    if value.is_empty() {
        return None;
    }
    let seconds = parse_subtitle_timestamp(value)?;
    let leading_len = raw.len() - raw.trim_start().len();
    let trailing_len = raw.len() - raw.trim_end().len();
    if leading_len + trailing_len > raw.len() {
        return None;
    }
    let shifted = (seconds + delta_secs).max(0.0);
    Some(format!(
        "{}{}{}",
        &raw[..leading_len],
        format_ass_timestamp(shifted),
        &raw[raw.len() - trailing_len..]
    ))
}

fn shift_ass_dialogue_line(
    body: &str,
    delta_secs: f64,
    start_index: usize,
    end_index: usize,
    field_count: usize,
) -> Option<String> {
    let leading_len = body.len() - body.trim_start().len();
    let after_indent = &body[leading_len..];
    let after_colon = strip_prefix_ascii_case(after_indent, "dialogue:")?;
    let prefix_len = body.len() - after_colon.len();
    let prefix = &body[..prefix_len];
    let parts: Vec<&str> = after_colon.splitn(field_count, ',').collect();
    if parts.len() <= start_index || parts.len() <= end_index {
        return None;
    }
    let shifted_start = shift_ass_timing_field(parts[start_index], delta_secs)?;
    let shifted_end = shift_ass_timing_field(parts[end_index], delta_secs)?;
    let mut fields: Vec<String> = parts.into_iter().map(str::to_string).collect();
    fields[start_index] = shifted_start;
    fields[end_index] = shifted_end;
    Some(format!("{prefix}{}", fields.join(",")))
}

fn shift_ass_timestamps_counted(content: &str, delta_secs: f64) -> (String, usize) {
    let delta = if delta_secs.is_finite() {
        delta_secs
    } else {
        0.0
    };
    let mut in_events = false;
    let mut start_index = 1usize;
    let mut end_index = 2usize;
    let mut field_count = 10usize;
    let mut shifted_lines = 0usize;
    let shifted = map_lines_preserving_endings(content, |body| {
        let trimmed = body.trim().trim_start_matches('\u{feff}').trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            in_events = trimmed.eq_ignore_ascii_case("[events]");
            return body.to_string();
        }
        if !in_events {
            return body.to_string();
        }
        if let Some(rest) = strip_prefix_ascii_case(trimmed, "format:") {
            let fields: Vec<String> = rest
                .split(',')
                .map(|field| field.trim().to_ascii_lowercase())
                .collect();
            start_index = fields
                .iter()
                .position(|field| field == "start")
                .unwrap_or(1);
            end_index = fields.iter().position(|field| field == "end").unwrap_or(2);
            field_count = if fields.len() >= 3 { fields.len() } else { 10 };
            return body.to_string();
        }
        if let Some(shifted_line) =
            shift_ass_dialogue_line(body, delta, start_index, end_index, field_count)
        {
            shifted_lines += 1;
            return shifted_line;
        }
        body.to_string()
    });
    (shifted, shifted_lines)
}

/// Shift `Start` and `End` fields on ASS/SSA `Dialogue:` lines in `content`
/// by `delta_secs`, respecting the active `Format:` column order and
/// centisecond `H:MM:SS.cc` precision. Headers, styles, comments, override
/// tags, non-dialogue lines and line endings are preserved; negative results
/// clamp to `0:00:00.00`.
pub fn shift_ass_timestamps(content: &str, delta_secs: f64) -> String {
    shift_ass_timestamps_counted(content, delta_secs).0
}

const MAX_TEMP_FILE_ATTEMPTS: u64 = 64;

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
        .unwrap_or_else(|| "subtitle.srt".to_string());
    path.with_file_name(format!(".{file_name}.{}.{nonce}.tmp", std::process::id()))
}

fn open_private_temp_file(path: &Path) -> io::Result<File> {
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
        "could not allocate a temporary subtitle file for {} after {MAX_TEMP_FILE_ATTEMPTS} attempts: {detail}",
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
            "refusing to replace non-regular subtitle target: {}",
            path.display()
        )));
    }
    if metadata.permissions().readonly() {
        return Err(CoreError::InvalidInput(format!(
            "refusing to replace read-only subtitle target: {}",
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
            "subtitle target is not writable ({}): {err}",
            path.display()
        ))
    })?;
    let opened_metadata = file.metadata()?;
    if !opened_metadata.file_type().is_file() {
        return Err(CoreError::InvalidInput(format!(
            "refusing to replace non-regular subtitle target: {}",
            path.display()
        )));
    }
    if opened_metadata.permissions().readonly() {
        return Err(CoreError::InvalidInput(format!(
            "refusing to replace read-only subtitle target: {}",
            path.display()
        )));
    }
    Ok(Some(opened_metadata.permissions()))
}

fn atomic_write(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    static TEMP_NONCE: AtomicU64 = AtomicU64::new(0);
    let start_nonce = TEMP_NONCE.fetch_add(MAX_TEMP_FILE_ATTEMPTS, Ordering::Relaxed);
    atomic_write_with_nonce(path, bytes, start_nonce)
}

fn atomic_write_with_nonce(path: &Path, bytes: &[u8], start_nonce: u64) -> Result<(), CoreError> {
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
            "subtitle target disappeared before replacement: {}",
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

fn encode_shifted_subtitle(
    shifted: &str,
    encoding: &'static Encoding,
    original_bytes: &[u8],
) -> Result<Vec<u8>, CoreError> {
    let output: Vec<u8> = if encoding == UTF_16LE {
        let mut out = vec![0xFF, 0xFE];
        for unit in shifted.encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        out
    } else if encoding == UTF_16BE {
        let mut out = vec![0xFE, 0xFF];
        for unit in shifted.encode_utf16() {
            out.extend_from_slice(&unit.to_be_bytes());
        }
        out
    } else if encoding == UTF_8 {
        let mut out = Vec::with_capacity(shifted.len() + 3);
        if original_bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
            out.extend_from_slice(&[0xEF, 0xBB, 0xBF]);
        }
        out.extend_from_slice(shifted.as_bytes());
        out
    } else {
        let (encoded, _, had_errors) = encoding.encode(shifted);
        if had_errors {
            return Err(CoreError::InvalidInput(format!(
                "subtitle contains characters that {} cannot encode",
                encoding.name()
            )));
        }
        encoded.into_owned()
    };
    Ok(output)
}

fn shift_subtitle_file_as(
    path: &Path,
    format: SubtitleFormat,
    delay_secs: f64,
    encoding_override: Option<&str>,
) -> Result<usize, CoreError> {
    let bytes = std::fs::read(path)?;
    let (encoding, content) = decode_subtitle_bytes_checked(&bytes, encoding_override)?;
    let (shifted, shifted_count) = match format {
        SubtitleFormat::Srt => shift_srt_timestamps_counted(&content, delay_secs),
        SubtitleFormat::Vtt => shift_vtt_timestamps_counted(&content, delay_secs),
        SubtitleFormat::Ass | SubtitleFormat::Ssa => {
            shift_ass_timestamps_counted(&content, delay_secs)
        }
    };
    if shifted_count == 0 {
        return Ok(0);
    }
    let output = encode_shifted_subtitle(&shifted, encoding, &bytes)?;
    atomic_write(path, &output)?;
    Ok(shifted_count)
}

/// Read a `.srt`, `.vtt`, `.ass` or `.ssa` file, shift its cue timestamps by
/// `delay_secs`, and atomically replace it via a same-directory temp file +
/// rename while preserving the original encoding and line endings. Returns
/// the number of shifted cue timing entries; when no cue timing entries are
/// present the file is left untouched and `0` is returned.
pub fn shift_subtitle_file(
    path: &Path,
    delay_secs: f64,
    encoding_override: Option<&str>,
) -> Result<usize, CoreError> {
    let format = SubtitleFormat::from_path(path).ok_or_else(|| {
        CoreError::InvalidInput(format!("unsupported subtitle format: {}", path.display()))
    })?;
    shift_subtitle_file_as(path, format, delay_secs, encoding_override)
}

/// Read an `.srt` file, shift its cue timestamps by `delta_secs` and atomically
/// replace the file via a same-directory temp file + rename, auto-detecting
/// the original text encoding.
pub fn save_shifted_srt(path: &Path, delta_secs: f64) -> Result<(), CoreError> {
    save_shifted_srt_with_encoding(path, delta_secs, None)
}

/// Like [`save_shifted_srt`], but respects an optional configured encoding
/// override (for example `gb18030` or `utf-8`). Decoding/encoding failures
/// abort before touching the file so lossy corruption is impossible.
pub fn save_shifted_srt_with_encoding(
    path: &Path,
    delta_secs: f64,
    encoding_override: Option<&str>,
) -> Result<(), CoreError> {
    shift_subtitle_file_as(path, SubtitleFormat::Srt, delta_secs, encoding_override).map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE_SRT: &str = "1\r\n00:00:01,000 --> 00:00:03,500\r\nHello world\r\n\r\n2\r\n00:00:04,000 --> 00:00:06,250\r\nSecond line\r\nTwo lines\r\n";

    #[test]
    fn parses_srt_cues_and_active_lookup() {
        let cues = parse_srt(SAMPLE_SRT);
        assert_eq!(cues.len(), 2);
        assert!((cues[0].start_secs - 1.0).abs() < 1e-6);
        assert!((cues[0].end_secs - 3.5).abs() < 1e-6);
        assert_eq!(cues[0].text, "Hello world");
        assert_eq!(cues[1].text, "Second line\nTwo lines");
        let document = SubtitleDocument::parse(SubtitleFormat::Srt, SAMPLE_SRT);
        assert_eq!(document.active_cue_index(0.5), None);
        assert_eq!(document.active_cue_index(1.0), Some(0));
        assert_eq!(document.active_cue_index(3.0), Some(0));
        assert_eq!(document.active_cue_index(3.5), Some(0));
        assert_eq!(document.active_cue_index(3.6), None);
        assert_eq!(document.active_cue_index(4.5), Some(1));
        assert_eq!(document.search("SECOND"), vec![1]);
        assert_eq!(document.search(""), vec![0, 1]);
    }

    #[test]
    fn parses_vtt_with_header_notes_and_markup() {
        let vtt = "WEBVTT\n\nNOTE comment\nignored --> line\n\ncue-id\n00:01.000 --> 00:02.500 align:start\n<v Speaker>Hello &amp; welcome</v>\n\n00:00:03.000 --> 00:00:04.000\nLine A\nLine B\n";
        let cues = parse_vtt(vtt);
        assert_eq!(cues.len(), 2);
        assert!((cues[0].start_secs - 1.0).abs() < 1e-6);
        assert!((cues[0].end_secs - 2.5).abs() < 1e-6);
        assert_eq!(cues[0].text, "Hello & welcome");
        assert_eq!(cues[1].text, "Line A\nLine B");
    }

    #[test]
    fn parses_ass_and_strips_override_tags() {
        let ass = "[Script Info]\nTitle: Test\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.50,Default,,0,0,0,,{\\an8\\i1}Hello{\\i0}\\NWorld\nDialogue: 0,0:00:04.00,0:00:05.00,Default,,0,0,0,,Plain, with comma\n";
        let cues = parse_ass(ass);
        assert_eq!(cues.len(), 2);
        assert!((cues[0].start_secs - 1.0).abs() < 1e-6);
        assert!((cues[0].end_secs - 3.5).abs() < 1e-6);
        assert_eq!(cues[0].text, "Hello\nWorld");
        assert_eq!(cues[1].text, "Plain, with comma");
        assert_eq!(strip_ass_tags("{\\b1}Bold{\\b0}\\hSpace"), "Bold Space");
    }

    #[test]
    fn decodes_supported_encodings_and_auto_detection() {
        let utf8 = "你好，世界";
        assert_eq!(decode_subtitle_bytes(utf8.as_bytes(), None), utf8);

        let (gbk_bytes, _, had_errors) = GB18030.encode(utf8);
        assert!(!had_errors);
        assert_eq!(decode_subtitle_bytes(&gbk_bytes, Some("gb18030")), utf8);

        let (big5_bytes, _, had_errors) = BIG5.encode("繁體中文");
        assert!(!had_errors);
        assert_eq!(decode_subtitle_bytes(&big5_bytes, Some("Big5")), "繁體中文");

        let (sjis_bytes, _, had_errors) = SHIFT_JIS.encode("こんにちは");
        assert!(!had_errors);
        assert_eq!(
            decode_subtitle_bytes(&sjis_bytes, Some("Shift-JIS")),
            "こんにちは"
        );

        let (kr_bytes, _, had_errors) = EUC_KR.encode("안녕하세요");
        assert!(!had_errors);
        assert_eq!(
            decode_subtitle_bytes(&kr_bytes, Some("EUC-KR")),
            "안녕하세요"
        );

        let (win_bytes, _, had_errors) = WINDOWS_1252.encode("café");
        assert!(!had_errors);
        assert_eq!(
            decode_subtitle_bytes(&win_bytes, Some("Windows-1252")),
            "café"
        );

        let mut utf16le = vec![0xFF, 0xFE];
        for unit in "Hi".encode_utf16() {
            utf16le.extend_from_slice(&unit.to_le_bytes());
        }
        assert_eq!(decode_subtitle_bytes(&utf16le, None), "Hi");
        let mut utf16be = vec![0xFE, 0xFF];
        for unit in "你好".encode_utf16() {
            utf16be.extend_from_slice(&unit.to_be_bytes());
        }
        assert_eq!(decode_subtitle_bytes(&utf16be, None), "你好");
    }

    #[test]
    fn formats_and_shifts_srt_timestamps_clamping_negative() {
        assert_eq!(format_srt_timestamp(3661.234), "01:01:01,234");
        let shifted = shift_srt_timestamps(SAMPLE_SRT, 1.5);
        assert!(shifted.contains("00:00:02,500 --> 00:00:05,000"));
        assert!(shifted.contains("00:00:05,500 --> 00:00:07,750"));
        let clamped = shift_srt_timestamps(SAMPLE_SRT, -10.0);
        assert!(clamped.contains("00:00:00,000 --> 00:00:00,000"));
        assert!(!clamped.contains("\r\n00:00:01"));
    }

    #[test]
    fn shift_srt_rewrites_only_timing_lines_and_preserves_time_like_body_text() {
        let content = "1\n00:00:01,000 --> 00:00:02,000\n00:00:05,000 --> 00:00:06,000\nAt 00:00:07,000 --> 00:00:08,000 stay\n\n2\n00:00:03,000 --> 00:00:04,000 align:start\nBody line\n";
        let shifted = shift_srt_timestamps(content, 1.0);
        assert_eq!(
            shifted,
            "1\n00:00:02,000 --> 00:00:03,000\n00:00:05,000 --> 00:00:06,000\nAt 00:00:07,000 --> 00:00:08,000 stay\n\n2\n00:00:04,000 --> 00:00:05,000 align:start\nBody line\n"
        );
        // Timing lines without a numeric cue index are still shifted.
        let unindexed = "00:00:01,000 --> 00:00:02,000\n00:00:09,000 --> 00:00:10,000\n";
        assert_eq!(
            shift_srt_timestamps(unindexed, 0.5),
            "00:00:01,500 --> 00:00:02,500\n00:00:09,000 --> 00:00:10,000\n"
        );
    }

    #[test]
    fn save_shifted_srt_respects_configured_encoding_and_never_writes_lossy_output() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gbk.srt");
        let original = "1\n00:00:01,000 --> 00:00:02,000\n你好\n";
        let (gbk_bytes, _, had_errors) = GB18030.encode(original);
        assert!(!had_errors);
        std::fs::write(&path, gbk_bytes.as_ref()).unwrap();

        save_shifted_srt_with_encoding(&path, 1.0, Some("GBK")).unwrap();
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(
            decode_subtitle_bytes(&saved, Some("gb18030")),
            "1\n00:00:02,000 --> 00:00:03,000\n你好\n"
        );
        assert!(std::str::from_utf8(&saved).is_err(), "saved file stays GBK");

        // A mismatched configured encoding aborts without corrupting the file.
        let before = saved.clone();
        let err = save_shifted_srt_with_encoding(&path, 1.0, Some("utf-8")).unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert_eq!(std::fs::read(&path).unwrap(), before);
    }

    #[test]
    fn saves_shifted_srt_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("movie.srt");
        std::fs::write(&path, SAMPLE_SRT).unwrap();
        save_shifted_srt(&path, 0.5).unwrap();
        let saved = std::fs::read_to_string(&path).unwrap();
        assert!(saved.contains("00:00:01,500 --> 00:00:04,000"));
        assert!(saved.contains("00:00:04,500 --> 00:00:06,750"));
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty());
    }

    #[test]
    fn loads_file_and_normalizes_codepage_labels() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub.vtt");
        std::fs::write(&path, "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nHi\n").unwrap();
        let doc = load_subtitle_file(&path, Some("auto")).unwrap();
        assert_eq!(doc.format, SubtitleFormat::Vtt);
        assert_eq!(doc.cues.len(), 1);
        assert_eq!(normalize_codepage("uchardet"), "auto");
        assert_eq!(normalize_codepage("GBK"), "gb18030");
        assert_eq!(normalize_codepage("Shift_JIS"), "shift_jis");
    }

    #[test]
    fn auto_detection_and_encoding_preserving_writeback() {
        let (gbk_bytes, _, _) = GB18030.encode("1\n00:00:01,000 --> 00:00:02,000\n你好\n");
        assert_eq!(
            decode_subtitle_bytes(&gbk_bytes, None),
            "1\n00:00:01,000 --> 00:00:02,000\n你好\n"
        );

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("gbk.srt");
        std::fs::write(&path, gbk_bytes.as_ref()).unwrap();
        save_shifted_srt(&path, 1.0).unwrap();
        let saved = std::fs::read(&path).unwrap();
        assert_eq!(
            decode_subtitle_bytes(&saved, Some("gb18030")),
            "1\n00:00:02,000 --> 00:00:03,000\n你好\n"
        );
        assert_eq!(
            decode_subtitle_bytes(&saved, Some("gb18030")),
            decode_subtitle_bytes(&saved, None)
        );
    }
    #[test]
    fn strip_ass_drawing_mode_transitions_and_sorts_cues_stably() {
        assert_eq!(
            strip_ass_tags("{\\p1}m 0 0 l 100 0 100 100{\\p0}Caption"),
            "Caption"
        );
        assert_eq!(
            strip_ass_tags("Before{\\p2}m 0 0 l 10 10{\\p0} after{\\pos(4,5)}!"),
            "Before after!"
        );
        assert_eq!(strip_ass_tags("{\\p1}m 0 0 l 10 10"), "");
        assert_eq!(
            strip_ass_tags("{\\p1\\b1}m 0 0{\\b0\\p0}Shown\\NNext"),
            "Shown\nNext"
        );

        let ass = "[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
Dialogue: 0,0:00:05.00,0:00:06.00,Default,,0,0,0,,Second
Dialogue: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,First A
Dialogue: 0,0:00:02.00,0:00:03.50,Default,,0,0,0,,First B
Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\p1}m 0 0 l 5 5{\\p0}Drawn then text
";
        let cues = parse_ass(ass);
        assert_eq!(
            cues.iter().map(|cue| cue.text.as_str()).collect::<Vec<_>>(),
            vec!["Drawn then text", "First A", "First B", "Second"]
        );
        assert!((cues[0].start_secs - 1.0).abs() < 1e-6);
        assert!((cues[1].start_secs - 2.0).abs() < 1e-6);
        assert!((cues[2].start_secs - 2.0).abs() < 1e-6);
        assert!((cues[3].start_secs - 5.0).abs() < 1e-6);

        let drawing_only = "[Events]
Dialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,{\\p1}m 0 0 l 10 10
";
        assert!(parse_ass(drawing_only).is_empty());
    }

    #[test]
    fn parse_ass_truncated_dialogue_does_not_emit_metadata_as_text() {
        let cues = parse_ass("[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default\n");
        assert!(cues.is_empty(), "{cues:?}");
        let full = parse_ass(
            "[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hello, world\n",
        );
        assert_eq!(full.len(), 1);
        assert_eq!(full[0].text, "Hello, world");
    }

    #[test]
    fn strip_vtt_markup_unescapes_amp_last() {
        assert_eq!(strip_vtt_markup("&amp;lt;b&amp;gt;"), "&lt;b&gt;");
        assert_eq!(strip_vtt_markup("Tom &amp; Jerry"), "Tom & Jerry");
    }

    #[test]
    fn shift_srt_handles_cr_only_and_preserves_endings() {
        let content = "1\r00:00:01,000 --> 00:00:02,000\rHi\r";
        let shifted = shift_srt_timestamps(content, 1.0);
        assert_eq!(shifted, "1\r00:00:02,000 --> 00:00:03,000\rHi\r");
        let mixed = "1\r\n00:00:01,000 --> 00:00:02,000\r\nHi\r\n";
        assert_eq!(
            shift_srt_timestamps(mixed, -0.5),
            "1\r\n00:00:00,500 --> 00:00:01,500\r\nHi\r\n"
        );
    }

    #[test]
    fn shift_vtt_preserves_header_notes_styles_settings_and_clamps_negative() {
        let content = "WEBVTT - Demo\r\nKind: captions\r\n\r\nNOTE comment --> 00:01.000\r\nstill note\r\n\r\nSTYLE\r\n::cue { color: red; }\r\n\r\nREGION\r\nid:fred width:40%\r\n\r\nintro\r\n00:01.000 --> 00:02.500 align:start position:10%\r\nAt 00:09.000 --> 00:10.000 stay\r\n\r\n00:00:03.000 --> 00:00:04.000 line:90%\r\nSecond\r\n";
        let (shifted, count) = shift_vtt_timestamps_counted(content, 1.0);
        assert_eq!(count, 2);
        assert!(shifted.contains("WEBVTT - Demo\r\nKind: captions\r\n"));
        assert!(shifted.contains("NOTE comment --> 00:01.000\r\nstill note\r\n"));
        assert!(shifted.contains("STYLE\r\n::cue { color: red; }\r\n"));
        assert!(shifted.contains("REGION\r\nid:fred width:40%\r\n"));
        assert!(shifted.contains(
            "intro\r\n00:02.000 --> 00:03.500 align:start position:10%\r\nAt 00:09.000 --> 00:10.000 stay\r\n"
        ));
        assert!(shifted.contains("00:04.000 --> 00:05.000 line:90%\r\nSecond\r\n"));
        assert!(!shifted.replace("\r\n", "").contains('\n'));

        let clamped = shift_vtt_timestamps("WEBVTT\n\n00:01.000 --> 00:02.000\nHi\n", -5.0);
        assert_eq!(clamped, "WEBVTT\n\n00:00.000 --> 00:00.000\nHi\n");

        let long = shift_vtt_timestamps(
            "WEBVTT\n\n00:00:00.500 --> 00:59:59.500
Hi\n",
            1.0,
        );
        assert_eq!(long, "WEBVTT\n\n00:01.500 --> 01:00:00.500\nHi\n");
    }

    #[test]
    fn shift_vtt_only_shifts_first_valid_timing_line_per_cue() {
        let content = "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n00:00:05.000 --> 00:00:06.000\n\nid-1\n00:00:03.000 --> 00:00:04.000\n00:00:07.000 --> 00:00:08.000\ntail\n";
        let (shifted, count) = shift_vtt_timestamps_counted(content, 1.0);
        assert_eq!(count, 2);
        assert_eq!(
            shifted,
            "WEBVTT\n\n00:02.000 --> 00:03.000\n00:00:05.000 --> 00:00:06.000\n\nid-1\n00:04.000 --> 00:05.000\n00:00:07.000 --> 00:00:08.000\ntail\n"
        );
    }

    #[test]
    fn vtt_keyword_blocks_require_boundaries_and_identifier_cues_are_shifted() {
        let content = "WEBVTT\n\nNOTEWORTHY\n00:00:01.000 --> 00:00:02.000\nCue A\n\nSTYLE1\n00:00:03.000 --> 00:00:04.000\nCue B\n";
        let cues = parse_vtt(content);
        assert_eq!(cues.len(), 2);
        assert_eq!(cues[0].text, "Cue A");
        assert_eq!(cues[1].text, "Cue B");

        let (shifted, count) = shift_vtt_timestamps_counted(content, 1.0);
        assert_eq!(count, 2);
        assert_eq!(
            shifted,
            "WEBVTT\n\nNOTEWORTHY\n00:02.000 --> 00:03.000\nCue A\n\nSTYLE1\n00:04.000 --> 00:05.000\nCue B\n"
        );

        // A cue identifier starting with WEBVTT is not the WEBVTT header.
        let (header_boundary, count) =
            shift_vtt_timestamps_counted("WEBVTTX\n00:00:01.000 --> 00:00:02.000\nHi\n", 1.0);
        assert_eq!(count, 1);
        assert_eq!(header_boundary, "WEBVTTX\n00:02.000 --> 00:03.000\nHi\n");
    }

    #[test]
    fn shift_srt_handles_utf8_bom_without_cue_index_and_preserves_bom() {
        let content = "\u{feff}00:00:01,000 --> 00:00:02,000\nLine\n";
        let (shifted, count) = shift_srt_timestamps_counted(content, 1.0);
        assert_eq!(count, 1);
        assert_eq!(shifted, "\u{feff}00:00:02,000 --> 00:00:03,000\nLine\n");

        let crlf = "\u{feff}00:00:01,000 --> 00:00:02,000\r\nLine\r\n";
        assert_eq!(
            shift_srt_timestamps(crlf, 0.5),
            "\u{feff}00:00:01,500 --> 00:00:02,500\r\nLine\r\n"
        );
    }

    #[test]
    fn explicit_unknown_codepage_label_is_rejected_in_parse_and_writeback() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub.srt");
        std::fs::write(&path, SAMPLE_SRT).unwrap();
        let parse_err = load_subtitle_file(&path, Some("not-a-codepage")).unwrap_err();
        assert!(matches!(parse_err, CoreError::InvalidInput(_)));
        let write_err =
            save_shifted_srt_with_encoding(&path, 1.0, Some("not-a-codepage")).unwrap_err();
        assert!(matches!(write_err, CoreError::InvalidInput(_)));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), SAMPLE_SRT);
    }

    #[test]
    fn shift_ass_preserves_metadata_styles_comments_and_custom_format() {
        let content = "[Script Info]\r\nTitle: Demo\r\n; comment\r\n\r\n[V4+ Styles]\r\nFormat: Name, Fontname, Fontsize\r\nStyle: Default,Arial,20\r\n\r\n[Events]\r\nFormat: Start, End, Layer, Style, Name, MarginL, MarginR, MarginV, Effect, Text\r\nComment: 0:00:01.00,0:00:02.00,0,Default,,0,0,0,,{\\an8}Keep\r\nDialogue: 0:00:01.23,0:00:02.50,0,Default,,0,0,0,,{\\b1}Hello{\\b0}\\NWorld\r\n";
        let (shifted, count) = shift_ass_timestamps_counted(content, 0.5);
        assert_eq!(count, 1);
        assert!(shifted.contains("[Script Info]\r\nTitle: Demo\r\n; comment\r\n"));
        assert!(shifted.contains(
            "[V4+ Styles]\r\nFormat: Name, Fontname, Fontsize\r\nStyle: Default,Arial,20\r\n"
        ));
        assert!(shifted.contains(
            "Format: Start, End, Layer, Style, Name, MarginL, MarginR, MarginV, Effect, Text\r\nComment: 0:00:01.00,0:00:02.00,0,Default,,0,0,0,,{\\an8}Keep\r\nDialogue: 0:00:01.73,0:00:03.00,0,Default,,0,0,0,,{\\b1}Hello{\\b0}\\NWorld\r\n"
        ));
        assert!(!shifted.replace("\r\n", "").contains('\n'));

        let clamped = shift_ass_timestamps(
            "[Events]\nFormat: Start, End, Text\nDialogue: 0:00:01.00,0:00:02.00,Hi\n",
            -10.0,
        );
        assert_eq!(
            clamped,
            "[Events]\nFormat: Start, End, Text\nDialogue: 0:00:00.00,0:00:00.00,Hi\n"
        );

        let default_format = "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hi\n";
        assert_eq!(
            shift_ass_timestamps(default_format, 1.0),
            "[Events]\nDialogue: 0,0:00:02.00,0:00:03.00,Default,,0,0,0,,Hi\n"
        );
    }

    #[test]
    fn shift_subtitle_file_handles_vtt_ass_ssa_and_preserves_encoding() {
        let dir = tempfile::tempdir().unwrap();

        let srt = dir.path().join("movie.srt");
        std::fs::write(&srt, SAMPLE_SRT).unwrap();
        assert_eq!(shift_subtitle_file(&srt, 0.5, None).unwrap(), 2);

        let vtt = dir.path().join("sub.vtt");
        let vtt_content = "\u{feff}WEBVTT\r\n\r\n00:01.000 --> 00:02.000 align:start\r\nHi\r\n";
        std::fs::write(&vtt, vtt_content.as_bytes()).unwrap();
        assert_eq!(shift_subtitle_file(&vtt, 1.0, None).unwrap(), 1);
        let saved_bytes = std::fs::read(&vtt).unwrap();
        assert!(saved_bytes.starts_with(&[0xEF, 0xBB, 0xBF]));
        assert_eq!(
            String::from_utf8(saved_bytes[3..].to_vec()).unwrap(),
            "WEBVTT\r\n\r\n00:02.000 --> 00:03.000 align:start\r\nHi\r\n"
        );

        let ass = dir.path().join("gbk.ass");
        let original = "[Script Info]\r\nTitle: 你好\r\n[Events]\r\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\r\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,你好\r\n";
        let (gbk_bytes, _, had_errors) = GB18030.encode(original);
        assert!(!had_errors);
        std::fs::write(&ass, gbk_bytes.as_ref()).unwrap();
        assert_eq!(shift_subtitle_file(&ass, 1.0, Some("gb18030")).unwrap(), 1);
        let saved = std::fs::read(&ass).unwrap();
        assert!(std::str::from_utf8(&saved).is_err());
        assert_eq!(
            decode_subtitle_bytes(&saved, Some("gb18030")),
            original.replace("0:00:01.00,0:00:02.00", "0:00:02.00,0:00:03.00")
        );

        let ssa = dir.path().join("custom.ssa");
        let ssa_content = "[Events]\nFormat: Layer, End, Start, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:02.00,0:00:01.00,Default,,0,0,0,,Hi, there\n";
        std::fs::write(&ssa, ssa_content).unwrap();
        assert_eq!(shift_subtitle_file(&ssa, 0.25, None).unwrap(), 1);
        assert_eq!(
            std::fs::read_to_string(&ssa).unwrap(),
            "[Events]\nFormat: Layer, End, Start, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:02.25,0:00:01.25,Default,,0,0,0,,Hi, there\n"
        );

        let txt = dir.path().join("sub.txt");
        std::fs::write(&txt, "x").unwrap();
        let err = shift_subtitle_file(&txt, 1.0, None).unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert_eq!(std::fs::read_to_string(&txt).unwrap(), "x");
    }

    #[test]
    fn atomic_write_retries_bounded_collisions_and_cleans_only_owned_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub.srt");
        std::fs::write(&path, "original").unwrap();

        let start_nonce = 77u64;
        let first_collision = temp_file_path(&path, start_nonce);
        let second_collision = temp_file_path(&path, start_nonce + 1);
        std::fs::write(&first_collision, "foreign-1").unwrap();
        std::fs::write(&second_collision, "foreign-2").unwrap();

        atomic_write_with_nonce(&path, b"updated", start_nonce).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"updated");
        assert_eq!(std::fs::read(&first_collision).unwrap(), b"foreign-1");
        assert_eq!(std::fs::read(&second_collision).unwrap(), b"foreign-2");

        let leftover_temps: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .map(|entry| entry.path())
            .collect();
        assert_eq!(leftover_temps.len(), 2, "{leftover_temps:?}");

        let exhaustion_nonce = 10_000u64;
        for offset in 0..MAX_TEMP_FILE_ATTEMPTS {
            let collision = temp_file_path(&path, exhaustion_nonce + offset);
            std::fs::write(&collision, format!("foreign-{offset}")).unwrap();
        }
        let err = atomic_write_with_nonce(&path, b"never-written", exhaustion_nonce).unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert_eq!(std::fs::read(&path).unwrap(), b"updated");
        for offset in 0..MAX_TEMP_FILE_ATTEMPTS {
            let collision = temp_file_path(&path, exhaustion_nonce + offset);
            assert_eq!(
                std::fs::read_to_string(&collision).unwrap(),
                format!("foreign-{offset}")
            );
        }

        let owned_temp = dir.path().join("owned.tmp");
        std::fs::write(&owned_temp, "owned").unwrap();
        {
            let _guard = OwnedTempFile::new(owned_temp.clone());
        }
        assert!(!owned_temp.exists());
    }

    #[test]
    #[cfg(unix)]
    fn atomic_write_uses_private_temp_and_preserves_regular_permissions() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let probe = dir.path().join("probe.tmp");
        let probe_file = open_private_temp_file(&probe).unwrap();
        let probe_mode = probe_file.metadata().unwrap().permissions().mode() & 0o777;
        assert_eq!(probe_mode, 0o600);
        drop(probe_file);
        std::fs::remove_file(&probe).unwrap();

        std::fs::write(&probe, "sentinel").unwrap();
        let err = open_private_temp_file(&probe).unwrap_err();
        assert_eq!(err.kind(), ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(&probe).unwrap(), "sentinel");

        let path = dir.path().join("sub.srt");
        std::fs::write(&path, SAMPLE_SRT).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
        assert_eq!(shift_subtitle_file(&path, 0.5, None).unwrap(), 2);
        let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o640);
        assert!(
            std::fs::read_to_string(&path)
                .unwrap()
                .contains("00:00:01,500 --> 00:00:04,000")
        );
    }

    #[test]
    #[cfg(unix)]
    fn writeback_refuses_readonly_symlink_and_nonregular_targets_safely() {
        use std::os::unix::fs::{PermissionsExt, symlink};

        let dir = tempfile::tempdir().unwrap();

        let readonly = dir.path().join("readonly.srt");
        std::fs::write(&readonly, SAMPLE_SRT).unwrap();
        std::fs::set_permissions(&readonly, std::fs::Permissions::from_mode(0o444)).unwrap();
        let readonly_before = std::fs::read(&readonly).unwrap();
        let err = shift_subtitle_file(&readonly, 1.0, None).unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert_eq!(std::fs::read(&readonly).unwrap(), readonly_before);
        assert_eq!(
            std::fs::metadata(&readonly).unwrap().permissions().mode() & 0o777,
            0o444
        );

        let real = dir.path().join("real.srt");
        std::fs::write(&real, SAMPLE_SRT).unwrap();
        let real_before = std::fs::read(&real).unwrap();
        let link = dir.path().join("link.srt");
        symlink(&real, &link).unwrap();
        let err = shift_subtitle_file(&link, 1.0, None).unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert_eq!(std::fs::read(&real).unwrap(), real_before);
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );

        let dangling = dir.path().join("dangling.srt");
        let missing = dir.path().join("missing.srt");
        symlink(&missing, &dangling).unwrap();
        let err = atomic_write(&dangling, b"x").unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert!(
            std::fs::symlink_metadata(&dangling)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        assert!(!missing.exists());

        let directory = dir.path().join("directory.srt");
        std::fs::create_dir(&directory).unwrap();
        let err = atomic_write(&directory, b"x").unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert!(directory.is_dir());

        let temp_files: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(temp_files.is_empty(), "{temp_files:?}");
    }

    #[test]
    fn shift_subtitle_file_rejects_zero_cues_without_modifying_file() {
        let dir = tempfile::tempdir().unwrap();
        let vtt = dir.path().join("notes.vtt");
        let content = "WEBVTT\n\nNOTE only a note --> 00:01.000\n";
        std::fs::write(&vtt, content).unwrap();
        #[cfg(unix)]
        let inode_before = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(&vtt).unwrap().ino()
        };
        assert_eq!(shift_subtitle_file(&vtt, 1.0, None).unwrap(), 0);
        assert_eq!(std::fs::read_to_string(&vtt).unwrap(), content);
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            assert_eq!(std::fs::metadata(&vtt).unwrap().ino(), inode_before);
        }

        let empty_srt = dir.path().join("empty.srt");
        std::fs::write(&empty_srt, "").unwrap();
        assert_eq!(shift_subtitle_file(&empty_srt, 1.0, None).unwrap(), 0);
        assert_eq!(std::fs::read(&empty_srt).unwrap(), b"");
    }

    #[test]
    fn atomic_write_concurrent_targets_use_distinct_temp_files() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sub.srt");
        let mut handles = Vec::new();
        for index in 0..8 {
            let path = path.clone();
            let content = format!("content {index}");
            handles.push(std::thread::spawn(move || {
                atomic_write(&path, content.as_bytes()).unwrap();
            }));
        }
        for handle in handles {
            handle.join().unwrap();
        }
        assert!(path.is_file());
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }
}
