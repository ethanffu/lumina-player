//! Local danmaku (bullet comment) parsing, configuration and deterministic
//! lane scheduling.
//!
//! Supports Bilibili XML (`<d p="time,mode,size,color,...">text</d>`) and
//! simple JSON arrays/objects, UTF-8 / GB18030 decoding and sidecar
//! `<video-stem>.xml` discovery.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::lyrics::decode_lyrics_bytes;

/// Duration a top/bottom fixed comment remains visible.
pub const DANMAKU_FIXED_DURATION_SECS: f64 = 4.0;
/// Base font size in logical pixels before `font_scale` and per-comment size.
pub const DANMAKU_BASE_FONT_SIZE: f32 = 24.0;
/// Default vertical padding inside the danmaku region.
pub const DANMAKU_PADDING: f32 = 8.0;
/// Vertical gap between lanes.
pub const DANMAKU_LANE_GAP: f32 = 4.0;

/// Screen region used by the danmaku overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DanmakuRegion {
    TopThird,
    #[default]
    Half,
    Full,
}

impl DanmakuRegion {
    pub const ALL: [Self; 3] = [Self::TopThird, Self::Half, Self::Full];

    pub fn fraction(self) -> f32 {
        match self {
            Self::TopThird => 1.0 / 3.0,
            Self::Half => 0.5,
            Self::Full => 1.0,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::TopThird => "top_third",
            Self::Half => "half",
            Self::Full => "full",
        }
    }
}

/// Perspective / placement mode of a danmaku comment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DanmakuMode {
    /// Right-to-left scrolling comment (Bilibili modes 1-3/6).
    #[default]
    Scroll,
    /// Fixed near the top of the danmaku region (Bilibili mode 5).
    Top,
    /// Fixed near the bottom of the danmaku region (Bilibili mode 4).
    Bottom,
}

impl DanmakuMode {
    pub fn from_bilibili_mode(value: i64) -> Self {
        match value {
            4 => Self::Bottom,
            5 => Self::Top,
            _ => Self::Scroll,
        }
    }

    pub fn from_str_loose(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "top" | "fixed_top" | "5" => Self::Top,
            "bottom" | "fixed_bottom" | "4" => Self::Bottom,
            "scroll" | "right" | "rtl" | "1" | "2" | "3" | "6" => Self::Scroll,
            _ => Self::Scroll,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scroll => "scroll",
            Self::Top => "top",
            Self::Bottom => "bottom",
        }
    }

    pub fn is_fixed(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }
}

/// One parsed danmaku comment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DanmakuComment {
    pub time_secs: f64,
    #[serde(default)]
    pub mode: DanmakuMode,
    #[serde(default = "default_danmaku_size")]
    pub font_size: f32,
    #[serde(default = "default_danmaku_color")]
    pub color: u32,
    pub text: String,
}

fn default_danmaku_size() -> f32 {
    25.0
}

fn default_danmaku_color() -> u32 {
    0xFF_FFFF
}

/// Danmaku overlay preferences stored under `[danmaku]` in `config.toml`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DanmakuConfig {
    pub enabled: bool,
    /// Automatically load a sibling `<video-stem>.xml` sidecar.
    pub auto_discover: bool,
    /// Overlay opacity, clamped to `0.2..=1.0`.
    pub opacity: f32,
    /// Global font scale multiplier, clamped to `0.5..=2.5`.
    pub font_scale: f32,
    pub region: DanmakuRegion,
    /// Seconds it takes a scrolling comment to cross the viewport.
    pub scroll_duration_secs: f64,
    /// Case-insensitive keyword blocklist.
    pub blocked_keywords: Vec<String>,
}

impl Default for DanmakuConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_discover: true,
            opacity: 0.85,
            font_scale: 1.0,
            region: DanmakuRegion::Half,
            scroll_duration_secs: 8.0,
            blocked_keywords: Vec::new(),
        }
    }
}

impl DanmakuConfig {
    /// Clamp numeric fields and normalize the blocklist.
    pub fn validate(&mut self) {
        let defaults = Self::default();
        if !self.opacity.is_finite() {
            self.opacity = defaults.opacity;
        }
        self.opacity = ((self.opacity.clamp(0.2, 1.0)) * 100.0).round() / 100.0;
        if !self.font_scale.is_finite() {
            self.font_scale = defaults.font_scale;
        }
        self.font_scale = ((self.font_scale.clamp(0.5, 2.5)) * 100.0).round() / 100.0;
        if !self.scroll_duration_secs.is_finite() {
            self.scroll_duration_secs = defaults.scroll_duration_secs;
        }
        self.scroll_duration_secs =
            ((self.scroll_duration_secs.clamp(2.0, 20.0)) * 10.0).round() / 10.0;
        let mut seen = std::collections::HashSet::new();
        let mut keywords = Vec::new();
        for raw in std::mem::take(&mut self.blocked_keywords) {
            let trimmed = raw.trim();
            if trimmed.is_empty() {
                continue;
            }
            let key = trimmed.to_lowercase();
            if seen.insert(key) {
                keywords.push(trimmed.to_string());
            }
        }
        self.blocked_keywords = keywords;
    }

    /// True when `text` matches any blocked keyword (case-insensitive).
    pub fn is_blocked(&self, text: &str) -> bool {
        if self.blocked_keywords.is_empty() {
            return false;
        }
        let lower = text.to_lowercase();
        self.blocked_keywords
            .iter()
            .any(|keyword| !keyword.trim().is_empty() && lower.contains(&keyword.to_lowercase()))
    }
}

/// Decode raw danmaku bytes (UTF-8 / UTF-16 BOM / GB18030 fallback).
pub fn decode_danmaku_bytes(bytes: &[u8]) -> String {
    decode_lyrics_bytes(bytes)
}

/// Unescape common XML named and numeric entities.
pub fn unescape_xml_entities(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(index) = rest.find('&') {
        out.push_str(&rest[..index]);
        rest = &rest[index..];
        if let Some(end) = rest.find(';') {
            let entity = &rest[1..end];
            let decoded = match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                other if other.starts_with("#x") || other.starts_with("#X") => {
                    u32::from_str_radix(&other[2..], 16)
                        .ok()
                        .and_then(char::from_u32)
                }
                other if other.starts_with('#') => {
                    other[1..].parse::<u32>().ok().and_then(char::from_u32)
                }
                _ => None,
            };
            if let Some(ch) = decoded {
                out.push(ch);
                rest = &rest[end + 1..];
                continue;
            }
        }
        out.push('&');
        rest = &rest[1..];
    }
    out.push_str(rest);
    out
}

fn sanitize_color(value: u32) -> u32 {
    value & 0xFF_FFFF
}

fn extract_xml_attr(tag: &str, name: &str) -> Option<String> {
    let bytes = tag.as_bytes();
    let needle = name.as_bytes();
    let mut index = 0usize;
    while index < bytes.len() {
        while index < bytes.len() && (bytes[index].is_ascii_whitespace() || bytes[index] == b'/') {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        let name_start = index;
        while index < bytes.len()
            && !bytes[index].is_ascii_whitespace()
            && bytes[index] != b'='
            && bytes[index] != b'/'
        {
            index += 1;
        }
        let attr_name = &bytes[name_start..index];
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() || bytes[index] != b'=' {
            continue;
        }
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_whitespace() {
            index += 1;
        }
        if index >= bytes.len() {
            break;
        }
        if bytes[index] == b'"' || bytes[index] == b'\'' {
            let quote = bytes[index];
            index += 1;
            let val_start = index;
            while index < bytes.len() && bytes[index] != quote {
                index += 1;
            }
            if index >= bytes.len() {
                return None;
            }
            let val_end = index;
            index += 1;
            if attr_name == needle {
                return Some(String::from_utf8_lossy(&bytes[val_start..val_end]).into_owned());
            }
        } else {
            while index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                index += 1;
            }
        }
    }
    None
}

fn parse_p_attribute(p: &str) -> Option<DanmakuCommentFields> {
    let parts: Vec<&str> = p.split(',').map(str::trim).collect();
    if parts.len() < 4 {
        return None;
    }
    let time_secs = parts[0]
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())?;
    let mode_value = parts[1].parse::<i64>().unwrap_or(1);
    let font_size = parts[2].parse::<f32>().unwrap_or(25.0);
    let color = parts[3].parse::<u32>().unwrap_or(0xFF_FFFF);
    Some(DanmakuCommentFields {
        time_secs,
        mode: DanmakuMode::from_bilibili_mode(mode_value),
        font_size,
        color: sanitize_color(color),
    })
}

struct DanmakuCommentFields {
    time_secs: f64,
    mode: DanmakuMode,
    font_size: f32,
    color: u32,
}

fn sort_comments(mut comments: Vec<(usize, DanmakuComment)>) -> Vec<DanmakuComment> {
    comments.sort_by(|a, b| {
        a.1.time_secs
            .partial_cmp(&b.1.time_secs)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.0.cmp(&b.0))
    });
    comments.into_iter().map(|(_, comment)| comment).collect()
}

/// Parse a Bilibili XML danmaku document.
pub fn parse_bilibili_xml(xml: &str) -> Vec<DanmakuComment> {
    let mut comments = Vec::new();
    let mut cursor = 0usize;
    let bytes = xml.as_bytes();
    while cursor < bytes.len() {
        let Some(rel_start) = xml[cursor..].find("<d") else {
            break;
        };
        let start = cursor + rel_start;
        let after_name = start + 2;
        let Some(next_byte) = bytes.get(after_name).copied() else {
            break;
        };
        if !(next_byte.is_ascii_whitespace() || next_byte == b'>') {
            cursor = after_name;
            continue;
        }
        let Some(rel_tag_end) = xml[after_name..].find('>') else {
            break;
        };
        let tag_end = after_name + rel_tag_end;
        let tag = &xml[after_name..tag_end];
        if !tag.trim_end().ends_with('/') {
            let content_start = tag_end + 1;
            if let Some(rel_close) = xml[content_start..].find("</d>") {
                let content_end = content_start + rel_close;
                if let Some(p) = extract_xml_attr(tag, "p").and_then(|p| parse_p_attribute(&p)) {
                    let raw = xml[content_start..content_end].trim();
                    let text = if let Some(cdata) = raw
                        .strip_prefix("<![CDATA[")
                        .and_then(|value| value.strip_suffix("]]>"))
                    {
                        cdata.trim().to_string()
                    } else {
                        unescape_xml_entities(raw)
                    };
                    if !text.is_empty() {
                        comments.push((
                            comments.len(),
                            DanmakuComment {
                                time_secs: p.time_secs,
                                mode: p.mode,
                                font_size: p.font_size,
                                color: p.color,
                                text,
                            },
                        ));
                    }
                }
                cursor = content_end + 4;
                continue;
            }
        }
        cursor = tag_end + 1;
    }
    sort_comments(comments)
}

fn json_f64(value: &serde_json::Value) -> Option<f64> {
    match value {
        serde_json::Value::Number(number) => number.as_f64().filter(|v| v.is_finite()),
        serde_json::Value::String(text) => {
            text.trim().parse::<f64>().ok().filter(|v| v.is_finite())
        }
        _ => None,
    }
}

fn json_u32(value: &serde_json::Value) -> Option<u32> {
    match value {
        serde_json::Value::Number(number) => number
            .as_u64()
            .and_then(|v| u32::try_from(v).ok())
            .or_else(|| number.as_f64().filter(|v| v.is_finite()).map(|v| v as u32)),
        serde_json::Value::String(text) => {
            let trimmed = text.trim();
            if let Some(hex) = trimmed.strip_prefix('#') {
                u32::from_str_radix(hex, 16).ok()
            } else {
                trimmed.parse::<u32>().ok()
            }
        }
        _ => None,
    }
}

fn json_str(value: &serde_json::Value) -> Option<&str> {
    value.as_str()
}

fn parse_json_danmaku_value(value: &serde_json::Value) -> Option<DanmakuComment> {
    match value {
        serde_json::Value::Object(map) => {
            let time = ["time", "time_secs", "t", "start"]
                .iter()
                .find_map(|key| map.get(*key).and_then(json_f64))?;
            let text = ["text", "content", "msg", "m"]
                .iter()
                .find_map(|key| map.get(*key).and_then(json_str))?
                .trim()
                .to_string();
            if text.is_empty() {
                return None;
            }
            let mode = match map.get("mode").or_else(|| map.get("type")) {
                Some(serde_json::Value::Number(number)) => {
                    DanmakuMode::from_bilibili_mode(number.as_i64().unwrap_or(1))
                }
                Some(serde_json::Value::String(text)) => DanmakuMode::from_str_loose(text),
                _ => DanmakuMode::Scroll,
            };
            let font_size = ["size", "font_size", "fontsize"]
                .iter()
                .find_map(|key| map.get(*key).and_then(json_f64))
                .map(|v| v as f32)
                .unwrap_or(25.0);
            let color = ["color", "colour"]
                .iter()
                .find_map(|key| map.get(*key).and_then(json_u32))
                .map(sanitize_color)
                .unwrap_or(0xFF_FFFF);
            Some(DanmakuComment {
                time_secs: time,
                mode,
                font_size,
                color,
                text,
            })
        }
        serde_json::Value::Array(entries) => {
            if entries.len() < 2 {
                return None;
            }
            let time = json_f64(&entries[0])?;
            let (mode, font_size, color, text) = if entries.len() >= 5 {
                let mode = match &entries[1] {
                    serde_json::Value::Number(number) => {
                        DanmakuMode::from_bilibili_mode(number.as_i64().unwrap_or(1))
                    }
                    serde_json::Value::String(value) => DanmakuMode::from_str_loose(value),
                    _ => DanmakuMode::Scroll,
                };
                let font_size = json_f64(&entries[2]).map(|v| v as f32).unwrap_or(25.0);
                let color = json_u32(&entries[3])
                    .map(sanitize_color)
                    .unwrap_or(0xFF_FFFF);
                let text = json_str(&entries[4])?.trim().to_string();
                (mode, font_size, color, text)
            } else {
                let text = json_str(&entries[1])?.trim().to_string();
                (DanmakuMode::Scroll, 25.0, 0xFF_FFFF, text)
            };
            if text.is_empty() {
                return None;
            }
            Some(DanmakuComment {
                time_secs: time,
                mode,
                font_size,
                color,
                text,
            })
        }
        _ => None,
    }
}

/// Parse a simple JSON danmaku payload: an array of objects / tuples, or an
/// object containing a `danmaku` / `comments` / `data` array.
pub fn parse_danmaku_json(raw: &str) -> Result<Vec<DanmakuComment>, String> {
    let value: serde_json::Value =
        serde_json::from_str(raw).map_err(|err| format!("invalid danmaku JSON: {err}"))?;
    let entries = match &value {
        serde_json::Value::Array(entries) => entries.as_slice(),
        serde_json::Value::Object(map) => map
            .get("danmaku")
            .or_else(|| map.get("comments"))
            .or_else(|| map.get("data"))
            .and_then(|value| value.as_array())
            .map(Vec::as_slice)
            .ok_or_else(|| {
                "JSON danmaku object must contain a danmaku/comments/data array".to_string()
            })?,
        _ => return Err("danmaku JSON must be an array or object".to_string()),
    };
    let comments = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| {
            parse_json_danmaku_value(entry).map(|comment| (index, comment))
        })
        .collect::<Vec<_>>();
    Ok(sort_comments(comments))
}

/// Parse either Bilibili XML or simple JSON danmaku text.
pub fn parse_danmaku_str(raw: &str) -> Result<Vec<DanmakuComment>, String> {
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    if trimmed.starts_with('<') {
        Ok(parse_bilibili_xml(trimmed))
    } else {
        parse_danmaku_json(trimmed)
    }
}

/// Load and parse a local danmaku file (`.xml` or `.json`).
pub fn load_danmaku_file(path: &Path) -> Result<Vec<DanmakuComment>, String> {
    let bytes = std::fs::read(path).map_err(|err| format!("failed to read danmaku file: {err}"))?;
    let text = decode_danmaku_bytes(&bytes);
    parse_danmaku_str(&text)
}

/// True when the path looks like a danmaku file.
pub fn is_danmaku_path(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            let lower = ext.to_ascii_lowercase();
            lower == "xml" || lower == "json"
        })
}

/// Discover a sibling `<video-stem>.xml` file next to `video_path`.
pub fn discover_sidecar_danmaku(video_path: &Path) -> Option<PathBuf> {
    let candidate = video_path.with_extension("xml");
    if candidate != video_path && candidate.is_file() {
        Some(candidate)
    } else {
        None
    }
}

fn effective_font_size(comment: &DanmakuComment, font_scale: f32) -> f32 {
    let relative = if comment.font_size.is_finite() && comment.font_size > 0.0 {
        (comment.font_size / 25.0).clamp(0.6, 2.0)
    } else {
        1.0
    };
    (DANMAKU_BASE_FONT_SIZE * font_scale * relative).max(10.0)
}

/// Deterministic text width estimate in logical pixels.
pub fn estimate_danmaku_width(text: &str, font_size: f32) -> f32 {
    let units: f32 = text
        .chars()
        .map(|ch| {
            if ch.is_whitespace() {
                0.35
            } else if ch.is_ascii() {
                0.58
            } else {
                1.0
            }
        })
        .sum();
    (units * font_size + 4.0).max(font_size)
}

/// One comment with a pre-assigned lane and geometry.
#[derive(Debug, Clone, PartialEq)]
pub struct ScheduledDanmaku {
    pub comment: DanmakuComment,
    pub original_index: usize,
    pub lane: usize,
    pub y: f32,
    pub width: f32,
    pub font_size: f32,
}

/// One currently visible comment with its horizontal position.
#[derive(Debug, Clone, PartialEq)]
pub struct DanmakuVisual {
    pub text: String,
    pub mode: DanmakuMode,
    pub color: u32,
    pub lane: usize,
    pub x: f32,
    pub y: f32,
    pub font_size: f32,
    pub opacity: f32,
}

/// Deterministic anti-overlap lane scheduler and visibility calculator.
#[derive(Debug, Clone, PartialEq)]
pub struct DanmakuLayout {
    width: f32,
    height: f32,
    opacity: f32,
    font_scale: f32,
    region: DanmakuRegion,
    scroll_duration_secs: f64,
    max_lanes: usize,
    /// Longest lifetime of any scheduled item, used to bound the binary-search
    /// window in [`Self::visible_at`].
    max_duration_secs: f64,
    items: Vec<ScheduledDanmaku>,
}

fn scroll_lane_available(
    history: &[(f64, f32)],
    start: f64,
    width: f32,
    viewport_width: f32,
    scroll_duration: f64,
    gap: f32,
) -> bool {
    for &(prev_start, prev_width) in history.iter().rev() {
        let prev_end = prev_start + scroll_duration;
        if prev_end <= start + 1e-6 {
            break;
        }
        if prev_start >= start - 1e-6 {
            return false;
        }
        let vw = f64::from(viewport_width);
        let gap_f64 = f64::from(gap);
        let progress = (start - prev_start) / scroll_duration;
        let prev_right = vw - progress * (vw + f64::from(prev_width)) + f64::from(prev_width);
        if prev_right + gap_f64 > vw + 1e-3 {
            return false;
        }
        if width >= prev_width {
            let progress_new = (prev_end - start) / scroll_duration;
            let new_x = vw - progress_new * (vw + f64::from(width));
            if new_x < gap_f64 {
                return false;
            }
        }
    }
    true
}

impl DanmakuLayout {
    /// Build a deterministic layout from filtered, time-sorted comments.
    pub fn build(
        comments: &[DanmakuComment],
        config: &DanmakuConfig,
        width: f32,
        height: f32,
    ) -> Self {
        let mut validated = config.clone();
        validated.validate();
        let opacity = validated.opacity;
        let font_scale = validated.font_scale;
        let region = validated.region;
        let scroll_duration = validated.scroll_duration_secs;
        if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
            return Self {
                width: width.max(0.0),
                height: height.max(0.0),
                opacity,
                font_scale,
                region,
                scroll_duration_secs: scroll_duration,
                max_lanes: 0,
                max_duration_secs: 0.0,
                items: Vec::new(),
            };
        }

        let mut filtered: Vec<(usize, DanmakuComment)> = comments
            .iter()
            .enumerate()
            .filter(|(_, comment)| {
                !comment.text.trim().is_empty()
                    && comment.time_secs.is_finite()
                    && comment.time_secs >= 0.0
                    && !validated.is_blocked(&comment.text)
            })
            .map(|(index, comment)| (index, comment.clone()))
            .collect();
        filtered.sort_by(|a, b| {
            a.1.time_secs
                .partial_cmp(&b.1.time_secs)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.0.cmp(&b.0))
        });

        if filtered.is_empty() {
            return Self {
                width,
                height,
                opacity,
                font_scale,
                region,
                scroll_duration_secs: scroll_duration,
                max_lanes: 0,
                max_duration_secs: 0.0,
                items: Vec::new(),
            };
        }

        let max_font_size = filtered
            .iter()
            .map(|(_, comment)| effective_font_size(comment, font_scale))
            .fold(DANMAKU_BASE_FONT_SIZE * font_scale, f32::max);
        let lane_height = (max_font_size * 1.3).ceil();
        let region_height = (height * region.fraction()).max(lane_height);
        let available = (region_height - DANMAKU_PADDING * 2.0).max(lane_height);
        let max_lanes =
            (((available + DANMAKU_LANE_GAP) / (lane_height + DANMAKU_LANE_GAP)).floor() as usize)
                .max(1);

        let mut scroll_history: Vec<Vec<(f64, f32)>> = vec![Vec::new(); max_lanes];
        let mut top_history: Vec<Option<f64>> = vec![None; max_lanes];
        let mut bottom_history: Vec<Option<f64>> = vec![None; max_lanes];
        let mut items = Vec::with_capacity(filtered.len());
        let mut max_duration_secs: f64 = 0.0;

        for (original_index, comment) in filtered {
            let font_size = effective_font_size(&comment, font_scale);
            let text_width = estimate_danmaku_width(&comment.text, font_size);
            let start = comment.time_secs;
            let duration_secs = match comment.mode {
                DanmakuMode::Scroll => scroll_duration,
                DanmakuMode::Top | DanmakuMode::Bottom => DANMAKU_FIXED_DURATION_SECS,
            };
            max_duration_secs = max_duration_secs.max(duration_secs);
            let (lane, y) = match comment.mode {
                DanmakuMode::Scroll => {
                    let preferred = scroll_history.iter().position(|history| {
                        scroll_lane_available(
                            history,
                            start,
                            text_width,
                            width,
                            scroll_duration,
                            DANMAKU_LANE_GAP,
                        )
                    });
                    let lane = preferred.unwrap_or_else(|| {
                        scroll_history
                            .iter()
                            .enumerate()
                            .min_by(|(index_a, history_a), (index_b, history_b)| {
                                let a = history_a
                                    .last()
                                    .map(|(start, _)| *start)
                                    .unwrap_or(f64::NEG_INFINITY);
                                let b = history_b
                                    .last()
                                    .map(|(start, _)| *start)
                                    .unwrap_or(f64::NEG_INFINITY);
                                a.partial_cmp(&b)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                                    .then_with(|| index_a.cmp(index_b))
                            })
                            .map(|(index, _)| index)
                            .unwrap_or(0)
                    });
                    scroll_history[lane].push((start, text_width));
                    let y = DANMAKU_PADDING + lane as f32 * (lane_height + DANMAKU_LANE_GAP);
                    (lane, y)
                }
                DanmakuMode::Top | DanmakuMode::Bottom => {
                    let history = if comment.mode == DanmakuMode::Top {
                        &mut top_history
                    } else {
                        &mut bottom_history
                    };
                    let preferred = history
                        .iter()
                        .position(|last_end| last_end.is_none_or(|end| end <= start + 1e-6));
                    let lane = preferred.unwrap_or_else(|| {
                        history
                            .iter()
                            .enumerate()
                            .min_by(|(index_a, a), (index_b, b)| {
                                let a = a.unwrap_or(f64::NEG_INFINITY);
                                let b = b.unwrap_or(f64::NEG_INFINITY);
                                a.partial_cmp(&b)
                                    .unwrap_or(std::cmp::Ordering::Equal)
                                    .then_with(|| index_a.cmp(index_b))
                            })
                            .map(|(index, _)| index)
                            .unwrap_or(0)
                    });
                    history[lane] = Some(start + DANMAKU_FIXED_DURATION_SECS);
                    let y = if comment.mode == DanmakuMode::Top {
                        DANMAKU_PADDING + lane as f32 * (lane_height + DANMAKU_LANE_GAP)
                    } else {
                        let from_bottom = DANMAKU_PADDING
                            + (lane as f32 + 1.0) * lane_height
                            + lane as f32 * DANMAKU_LANE_GAP;
                        (region_height - from_bottom).max(DANMAKU_PADDING)
                    };
                    (lane, y)
                }
            };
            items.push(ScheduledDanmaku {
                comment,
                original_index,
                lane,
                y,
                width: text_width,
                font_size,
            });
        }

        Self {
            width,
            height,
            opacity,
            font_scale,
            region,
            scroll_duration_secs: scroll_duration,
            max_lanes,
            max_duration_secs,
            items,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn max_lanes(&self) -> usize {
        self.max_lanes
    }

    pub fn width(&self) -> f32 {
        self.width
    }

    pub fn height(&self) -> f32 {
        self.height
    }

    pub fn opacity(&self) -> f32 {
        self.opacity
    }

    pub fn font_scale(&self) -> f32 {
        self.font_scale
    }

    pub fn region(&self) -> DanmakuRegion {
        self.region
    }

    pub fn scroll_duration_secs(&self) -> f64 {
        self.scroll_duration_secs
    }

    pub fn items(&self) -> &[ScheduledDanmaku] {
        &self.items
    }

    /// Compute all comments visible at `position_secs`.
    pub fn visible_at(&self, position_secs: f64) -> Vec<DanmakuVisual> {
        if !position_secs.is_finite() || self.items.is_empty() {
            return Vec::new();
        }
        // `items` is sorted by comment start time. Skip the prefix that can no
        // longer be active even with the longest lifetime, and stop once the
        // start time passes the current position. This preserves the exact
        // per-item visible checks below while avoiding a full linear scan.
        let first_candidate = self.items.partition_point(|item| {
            item.comment.time_secs + self.max_duration_secs < position_secs
        });
        let mut visible = Vec::new();
        for item in &self.items[first_candidate..] {
            if item.comment.time_secs > position_secs {
                break;
            }
            let mode = item.comment.mode;
            if mode == DanmakuMode::Scroll {
                let start = item.comment.time_secs;
                let end = start + self.scroll_duration_secs;
                if position_secs < start || position_secs > end {
                    continue;
                }
                let progress = ((position_secs - start) / self.scroll_duration_secs) as f32;
                let x = self.width - progress * (self.width + item.width);
                visible.push(DanmakuVisual {
                    text: item.comment.text.clone(),
                    mode,
                    color: item.comment.color,
                    lane: item.lane,
                    x,
                    y: item.y,
                    font_size: item.font_size,
                    opacity: self.opacity,
                });
            } else {
                let start = item.comment.time_secs;
                let end = start + DANMAKU_FIXED_DURATION_SECS;
                if position_secs < start || position_secs > end {
                    continue;
                }
                let x = ((self.width - item.width) / 2.0).max(0.0);
                visible.push(DanmakuVisual {
                    text: item.comment.text.clone(),
                    mode,
                    color: item.comment.color,
                    lane: item.lane,
                    x,
                    y: item.y,
                    font_size: item.font_size,
                    opacity: self.opacity,
                });
            }
        }
        visible
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn xml_parsing_and_entity_unescaping() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
        <i>
          <chatserver>chat.bilibili.com</chatserver>
          <d p="12.5,1,25,16777215,1700000000,0,abc,123">Hello &amp; &lt;world&gt; &#x4F60;&#22909;</d>
          <d p="3.0,5,36,16711680,1700000000,0,def,456">Top comment</d>
          <d p="1.25,4,25,65280,1700000000,0,ghi,789">Bottom comment</d>
          <d p="bad,1,25,16777215,0,0,0,0">ignored</d>
        </i>"#;
        let comments = parse_bilibili_xml(xml);
        assert_eq!(comments.len(), 3);
        assert_eq!(comments[0].time_secs, 1.25);
        assert_eq!(comments[0].mode, DanmakuMode::Bottom);
        assert_eq!(comments[0].color, 0x00FF00);
        assert_eq!(comments[1].time_secs, 3.0);
        assert_eq!(comments[1].mode, DanmakuMode::Top);
        assert_eq!(comments[1].font_size, 36.0);
        assert_eq!(comments[1].color, 0xFF0000);
        assert_eq!(comments[2].time_secs, 12.5);
        assert_eq!(comments[2].mode, DanmakuMode::Scroll);
        assert_eq!(comments[2].text, "Hello & <world> 你好");
        assert_eq!(
            unescape_xml_entities("a&b &quot;x&quot; &apos;y&apos; &#65; &#x42; &unknown;"),
            "a&b \"x\" 'y' A B &unknown;"
        );
    }

    #[test]
    fn gb18030_dananmaku_file_decodes() {
        // GBK/GB18030 bytes for 测试 (ce shi).
        let prefix = b"<i><d p=\"1,1,25,16777215,0,0,0,0\">";
        let text = [0xB2u8, 0xE2, 0xCA, 0xD4];
        let suffix = b"</d></i>";
        let mut bytes = Vec::new();
        bytes.extend_from_slice(prefix);
        bytes.extend_from_slice(&text);
        bytes.extend_from_slice(suffix);
        let decoded = decode_danmaku_bytes(&bytes);
        let comments = parse_danmaku_str(&decoded).unwrap();
        assert_eq!(comments.len(), 1);
        assert_eq!(comments[0].text, "测试");
    }

    #[test]
    fn json_danmaku_parsing_supports_objects_and_tuples() {
        let raw = r##"{
            "danmaku": [
                {"time": 2.5, "mode": "top", "size": 30, "color": "#FF0000", "text": "Hello &amp;"},
                {"time_secs": 0.5, "content": "First", "type": 1, "color": 16777215},
                [1.0, 4, 25, 65280, "Tuple bottom"]
            ]
        }"##;
        let comments = parse_danmaku_json(raw).unwrap();
        assert_eq!(comments.len(), 3);
        assert_eq!(comments[0].text, "First");
        assert_eq!(comments[0].time_secs, 0.5);
        assert_eq!(comments[1].text, "Tuple bottom");
        assert_eq!(comments[1].time_secs, 1.0);
        assert_eq!(comments[1].mode, DanmakuMode::Bottom);
        assert_eq!(comments[1].color, 0x00FF00);
        assert_eq!(comments[2].text, "Hello &amp;");
        assert_eq!(comments[2].mode, DanmakuMode::Top);
        assert_eq!(comments[2].color, 0xFF0000);
        assert_eq!(comments[2].font_size, 30.0);
        assert!(parse_danmaku_json("{bad").is_err());
        assert!(parse_danmaku_json("42").is_err());
    }

    #[test]
    fn sidecar_discovery_finds_video_stem_xml() {
        let dir = tempfile::tempdir().unwrap();
        let video = dir.path().join("Episode 01.mkv");
        std::fs::write(&video, b"x").unwrap();
        assert_eq!(discover_sidecar_danmaku(&video), None);
        let sidecar = dir.path().join("Episode 01.xml");
        std::fs::write(&sidecar, b"<i></i>").unwrap();
        assert_eq!(discover_sidecar_danmaku(&video), Some(sidecar));
        assert!(is_danmaku_path(Path::new("a/b.xml")));
        assert!(is_danmaku_path(Path::new("a/b.JSON")));
        assert!(!is_danmaku_path(&video));
    }

    #[test]
    fn blocklist_opacity_and_clamping() {
        let mut config = DanmakuConfig {
            opacity: 0.01,
            font_scale: 99.0,
            scroll_duration_secs: 0.1,
            blocked_keywords: vec![
                " Spoiler ".into(),
                "spoiler".into(),
                "".into(),
                "剧透".into(),
            ],
            ..DanmakuConfig::default()
        };
        config.validate();
        assert_eq!(config.opacity, 0.2);
        assert_eq!(config.font_scale, 2.5);
        assert_eq!(config.scroll_duration_secs, 2.0);
        assert_eq!(config.blocked_keywords, vec!["Spoiler", "剧透"]);
        assert!(config.is_blocked("BIG SPOILER here"));
        assert!(config.is_blocked("这里有剧透"));
        assert!(!config.is_blocked("harmless"));

        let comments = vec![
            DanmakuComment {
                time_secs: 0.0,
                mode: DanmakuMode::Scroll,
                font_size: 25.0,
                color: 0xFFFFFF,
                text: "spoiler no".into(),
            },
            DanmakuComment {
                time_secs: 0.0,
                mode: DanmakuMode::Scroll,
                font_size: 25.0,
                color: 0xFFFFFF,
                text: "visible".into(),
            },
        ];
        let layout = DanmakuLayout::build(&comments, &config, 640.0, 360.0);
        assert_eq!(layout.len(), 1);
        assert_eq!(layout.items()[0].comment.text, "visible");
        assert_eq!(layout.opacity(), 0.2);
        assert_eq!(layout.font_scale(), 2.5);
    }

    #[test]
    fn scrolling_lane_assignment_avoids_collisions_and_reuses_lanes() {
        let config = DanmakuConfig {
            opacity: 0.8,
            scroll_duration_secs: 8.0,
            region: DanmakuRegion::Full,
            ..DanmakuConfig::default()
        };
        let make = |time: f64, text: &str| DanmakuComment {
            time_secs: time,
            mode: DanmakuMode::Scroll,
            font_size: 25.0,
            color: 0xFFFFFF,
            text: text.into(),
        };
        // Two comments at the same time must land in different lanes.
        let comments = vec![
            make(0.0, "first"),
            make(0.0, "second"),
            make(0.1, "third"),
            // After the first comment has long exited, lane 0 must be reusable.
            make(30.0, "later"),
        ];
        let layout = DanmakuLayout::build(&comments, &config, 640.0, 360.0);
        assert_eq!(layout.len(), 4);
        assert!(layout.max_lanes() >= 3);
        assert_ne!(layout.items()[0].lane, layout.items()[1].lane);
        assert_ne!(layout.items()[1].lane, layout.items()[2].lane);
        assert_ne!(layout.items()[0].lane, layout.items()[2].lane);
        assert_eq!(layout.items()[3].lane, 0);
        assert_eq!(layout.items()[0].y, DANMAKU_PADDING);

        // Visible position moves right-to-left.
        let early = layout.visible_at(0.0);
        assert_eq!(early.len(), 2);
        let mid = layout.visible_at(2.0);
        let first_early = early.iter().find(|item| item.text == "first").unwrap().x;
        let first_mid = mid.iter().find(|item| item.text == "first").unwrap().x;
        assert!(first_mid < first_early);
        assert!((early[0].opacity - 0.8).abs() < 1e-6);
        // Original order is deterministic across repeated builds.
        let again = DanmakuLayout::build(&comments, &config, 640.0, 360.0);
        assert_eq!(layout.items(), again.items());
    }

    #[test]
    fn top_and_bottom_fixed_comments_use_lanes_and_region() {
        let config = DanmakuConfig {
            region: DanmakuRegion::TopThird,
            scroll_duration_secs: 6.0,
            ..DanmakuConfig::default()
        };
        let make = |time: f64, mode: DanmakuMode, text: &str| DanmakuComment {
            time_secs: time,
            mode,
            font_size: 25.0,
            color: 0xFF00FF,
            text: text.into(),
        };
        let comments = vec![
            make(0.0, DanmakuMode::Top, "top one"),
            make(0.0, DanmakuMode::Top, "top two"),
            make(0.0, DanmakuMode::Bottom, "bottom one"),
            make(5.0, DanmakuMode::Top, "top later"),
        ];
        let layout = DanmakuLayout::build(&comments, &config, 800.0, 600.0);
        assert_eq!(layout.len(), 4);
        assert_ne!(layout.items()[0].lane, layout.items()[1].lane);
        assert!(layout.items()[0].y < 600.0 / 3.0);
        assert!(layout.items()[2].y < 600.0 / 3.0);
        assert_eq!(layout.items()[3].lane, 0);

        let visible = layout.visible_at(1.0);
        assert_eq!(visible.len(), 3);
        // Fixed comments are horizontally centered.
        let top = visible.iter().find(|item| item.text == "top one").unwrap();
        let expected_x = (800.0 - layout.items()[0].width) / 2.0;
        assert!((top.x - expected_x).abs() < 1e-4);
        // Fixed comments disappear after DANMAKU_FIXED_DURATION_SECS.
        let late = layout.visible_at(4.5);
        assert!(
            late.iter()
                .all(|item| item.mode == DanmakuMode::Scroll || item.text == "top later")
        );
        assert!(
            layout
                .visible_at(1.0)
                .iter()
                .all(|item| item.mode != DanmakuMode::Scroll)
        );
    }

    #[test]
    fn visible_at_binary_search_matches_linear_scan_across_boundaries() {
        let make = |time: f64, mode: DanmakuMode, text: &str| DanmakuComment {
            time_secs: time,
            mode,
            font_size: 25.0,
            color: 0xFFFFFF,
            text: text.to_string(),
        };
        let config = DanmakuConfig {
            scroll_duration_secs: 2.0,
            region: DanmakuRegion::Full,
            ..DanmakuConfig::default()
        };
        let comments = vec![
            make(0.0, DanmakuMode::Scroll, "s0"),
            make(0.0, DanmakuMode::Top, "t0"),
            make(1.0, DanmakuMode::Bottom, "b1"),
            make(2.0, DanmakuMode::Scroll, "s2"),
            make(2.0, DanmakuMode::Top, "t2"),
            make(5.0, DanmakuMode::Scroll, "s5"),
            make(100.0, DanmakuMode::Top, "t100"),
            make(100.0, DanmakuMode::Scroll, "s100a"),
            make(100.0, DanmakuMode::Scroll, "s100b"),
        ];
        let layout = DanmakuLayout::build(&comments, &config, 800.0, 600.0);
        assert_eq!(layout.max_duration_secs, DANMAKU_FIXED_DURATION_SECS);

        let linear_visible = |position_secs: f64| -> Vec<DanmakuVisual> {
            if !position_secs.is_finite() || layout.items.is_empty() {
                return Vec::new();
            }
            let mut visible = Vec::new();
            for item in &layout.items {
                let mode = item.comment.mode;
                let duration = match mode {
                    DanmakuMode::Scroll => layout.scroll_duration_secs,
                    DanmakuMode::Top | DanmakuMode::Bottom => DANMAKU_FIXED_DURATION_SECS,
                };
                let start = item.comment.time_secs;
                let end = start + duration;
                if position_secs < start || position_secs > end {
                    continue;
                }
                let x = if mode == DanmakuMode::Scroll {
                    let progress = ((position_secs - start) / layout.scroll_duration_secs) as f32;
                    layout.width - progress * (layout.width + item.width)
                } else {
                    ((layout.width - item.width) / 2.0).max(0.0)
                };
                visible.push(DanmakuVisual {
                    text: item.comment.text.clone(),
                    mode,
                    color: item.comment.color,
                    lane: item.lane,
                    x,
                    y: item.y,
                    font_size: item.font_size,
                    opacity: layout.opacity,
                });
            }
            visible
        };

        let mut positions = vec![
            -1.0,
            0.0,
            0.5,
            1.0,
            1.5,
            2.0,
            3.0,
            4.0,
            4.001,
            5.0,
            6.5,
            8.001,
            9.0,
            9.001,
            99.999,
            100.0,
            101.0,
            103.999,
            104.0,
            104.001,
            f64::NAN,
            f64::INFINITY,
        ];
        for item in layout.items() {
            let duration = match item.comment.mode {
                DanmakuMode::Scroll => layout.scroll_duration_secs,
                DanmakuMode::Top | DanmakuMode::Bottom => DANMAKU_FIXED_DURATION_SECS,
            };
            let start = item.comment.time_secs;
            let end = start + duration;
            positions.extend([
                start,
                start.next_down(),
                start.next_up(),
                end,
                end.next_down(),
                end.next_up(),
            ]);
        }
        for position in positions {
            assert_eq!(
                layout.visible_at(position),
                linear_visible(position),
                "position {position}"
            );
        }

        let fixed_only = DanmakuLayout::build(
            &[make(1.4, DanmakuMode::Top, "fixed")],
            &config,
            800.0,
            600.0,
        );
        assert_eq!(fixed_only.max_duration_secs, DANMAKU_FIXED_DURATION_SECS);
        let scroll_only = DanmakuLayout::build(
            &[make(1.4, DanmakuMode::Scroll, "scroll")],
            &config,
            800.0,
            600.0,
        );
        assert_eq!(scroll_only.max_duration_secs, 2.0);
    }

    #[test]
    fn empty_layout_has_zero_overhead_output() {
        let layout = DanmakuLayout::build(&[], &DanmakuConfig::default(), 640.0, 360.0);
        assert!(layout.is_empty());
        assert!(layout.visible_at(1.0).is_empty());
        let invalid = DanmakuLayout::build(
            &[DanmakuComment {
                time_secs: 1.0,
                mode: DanmakuMode::Scroll,
                font_size: 25.0,
                color: 0xFFFFFF,
                text: "x".into(),
            }],
            &DanmakuConfig::default(),
            0.0,
            0.0,
        );
        assert!(invalid.is_empty());
    }
    #[test]
    fn cdata_preserves_entities_while_plain_text_unescapes() {
        let xml = "<i><d p=\"1,1,25,16777215\"><![CDATA[&lt;tag&gt; &amp;]]></d><d p=\"2,1,25,16777215\">&lt;b&gt;</d></i>";
        let comments = parse_bilibili_xml(xml);
        assert_eq!(comments.len(), 2);
        assert_eq!(comments[0].text, "&lt;tag&gt; &amp;");
        assert_eq!(comments[1].text, "<b>");
    }

    #[test]
    fn xml_attr_parser_skips_quoted_values_and_rejects_unclosed_quotes() {
        let xml = "<d x=\"a p='99,1,25,0'\" p=\"1,1,25,16777215\">hi</d>";
        let comments = parse_bilibili_xml(xml);
        assert_eq!(comments.len(), 1);
        assert_eq!(comments[0].time_secs, 1.0);
        assert_eq!(comments[0].text, "hi");
        let broken = "<d p=\"1,1,25,16777215\">hi</d><d x=\"unterminated p='5,1,25,0'>bad</d>";
        let comments = parse_bilibili_xml(broken);
        assert_eq!(comments.len(), 1);
        assert_eq!(comments[0].time_secs, 1.0);
    }

    #[test]
    fn dense_layout_builds_all_comments_deterministically() {
        let comments: Vec<DanmakuComment> = (0..4000)
            .map(|index| DanmakuComment {
                time_secs: index as f64 * 0.01,
                mode: DanmakuMode::Scroll,
                font_size: 25.0,
                color: 0xFF_FFFF,
                text: format!("comment {index}"),
            })
            .collect();
        let config = DanmakuConfig::default();
        let layout = DanmakuLayout::build(&comments, &config, 1280.0, 720.0);
        assert_eq!(layout.items.len(), comments.len());
        let layout_again = DanmakuLayout::build(&comments, &config, 1280.0, 720.0);
        assert_eq!(layout, layout_again);
    }
}
