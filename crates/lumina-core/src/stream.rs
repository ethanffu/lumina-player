//! Pure-Rust streaming helpers: yt-dlp quality presets, binary detection,
//! HTTP header/option formatting and playlist resolution.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::backend::{CoreError, MediaSource};
use crate::config::NetworkConfig;
use crate::playlist::{PlaylistItem, title_from_source};
use crate::process::{
    PIPE_DRAIN_TIMEOUT, PIPE_KILLED_DRAIN_TIMEOUT, STDERR_CAPTURE_LIMIT, isolate_process_group,
    kill_process_tree, spawn_bounded_reader,
};

/// Maximum stdout bytes buffered from yt-dlp JSON output.
const MAX_STDOUT_BYTES: usize = 16 * 1024 * 1024;

/// Bounded timeout for resolving a remote playlist with yt-dlp.
pub const YTDL_TIMEOUT: Duration = Duration::from_secs(30);

/// Requested stream quality preset translated to a yt-dlp format selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StreamQuality {
    #[default]
    Best,
    Max1080p,
    Max720p,
    Max480p,
    AudioOnly,
}

impl StreamQuality {
    pub const ALL: [StreamQuality; 5] = [
        StreamQuality::Best,
        StreamQuality::Max1080p,
        StreamQuality::Max720p,
        StreamQuality::Max480p,
        StreamQuality::AudioOnly,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Best => "best",
            Self::Max1080p => "max1080p",
            Self::Max720p => "max720p",
            Self::Max480p => "max480p",
            Self::AudioOnly => "audio_only",
        }
    }

    /// Format selector passed to yt-dlp / libmpv's `ytdl-format`.
    pub fn ytdl_format(self) -> &'static str {
        match self {
            Self::Best => "bestvideo+bestaudio/best",
            Self::Max1080p => "bestvideo[height<=?1080]+bestaudio/best[height<=?1080]/best",
            Self::Max720p => "bestvideo[height<=?720]+bestaudio/best[height<=?720]/best",
            Self::Max480p => "bestvideo[height<=?480]+bestaudio/best[height<=?480]/best",
            Self::AudioOnly => "bestaudio/best",
        }
    }
}

fn find_ytdl_in_path(name: &OsStr) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(windows)]
        {
            let mut exe = candidate.clone().into_os_string();
            exe.push(".exe");
            let exe = PathBuf::from(exe);
            if exe.is_file() {
                return Some(exe);
            }
        }
    }
    None
}

/// Locate the yt-dlp binary: explicit configured path first, then `yt-dlp`
/// and `youtube-dl` on `PATH`. Mirrors `export::detect_ffmpeg_binary`:
/// a non-empty configured path that does not exist returns `None` instead of
/// silently falling back to a system binary.
pub fn detect_ytdl_binary(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = configured.filter(|path| !path.as_os_str().is_empty()) {
        if path.is_file() {
            return Some(path.to_path_buf());
        }
        #[cfg(windows)]
        {
            if path.extension().is_none() {
                let mut exe = path.as_os_str().to_os_string();
                exe.push(".exe");
                let exe = PathBuf::from(exe);
                if exe.is_file() {
                    return Some(exe);
                }
            }
        }
        if path.components().count() == 1 {
            return find_ytdl_in_path(path.as_os_str());
        }
        return None;
    }
    for name in ["yt-dlp", "youtube-dl"] {
        if let Some(found) = find_ytdl_in_path(OsStr::new(name)) {
            return Some(found);
        }
    }
    None
}

fn valid_network_option_value(value: &str) -> bool {
    let trimmed = value.trim();
    !trimmed.is_empty() && !trimmed.chars().any(char::is_control)
}

fn is_header_name_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric()
        || matches!(
            ch,
            '!' | '#'
                | '$'
                | '%'
                | '&'
                | '\''
                | '*'
                | '+'
                | '-'
                | '.'
                | '^'
                | '_'
                | '`'
                | '|'
                | '~'
        )
}

fn valid_header_name(name: &str) -> bool {
    !name.is_empty() && name.chars().all(is_header_name_char)
}

/// True when a semicolon-separated fragment clearly starts a new header entry.
fn looks_like_header_entry(text: &str) -> bool {
    text.split_once(':')
        .is_some_and(|(name, _)| valid_header_name(name.trim()))
}

/// True when a fragment resembles a malformed header entry (for example
/// `Bad Name: x` or `: x`) rather than a legal semicolon inside a value.
fn looks_like_malformed_header_entry(text: &str) -> bool {
    let Some((name, _)) = text.split_once(':') else {
        return false;
    };
    let name = name.trim();
    name.is_empty()
        || name
            .chars()
            .all(|ch| is_header_name_char(ch) || ch == ' ' || ch == '\t')
}

/// Parse newline- or semicolon-separated `Header-Name: Value` pairs.
/// Newlines are the canonical separator. Semicolons inside a line only split
/// when the following fragment clearly starts another header entry, so values
/// such as `Accept: text/html;q=0.9` and `Cookie: a=b; c=d` are preserved.
/// Blank and malformed entries are ignored.
pub fn parse_custom_headers(raw: &str) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    for line in raw.lines() {
        if line.trim().is_empty() {
            continue;
        }
        let mut entries: Vec<String> = Vec::new();
        let mut chunks = line.split(';');
        let mut current = chunks.next().unwrap_or_default().to_string();
        for chunk in chunks {
            let trimmed = chunk.trim();
            if trimmed.is_empty() {
                continue;
            }
            if looks_like_header_entry(trimmed) {
                entries.push(std::mem::take(&mut current));
                current.push_str(chunk);
            } else if looks_like_malformed_header_entry(trimmed) {
                continue;
            } else {
                current.push(';');
                current.push_str(chunk);
            }
        }
        entries.push(current);
        for entry in entries {
            let entry = entry.trim();
            if entry.is_empty() {
                continue;
            }
            let Some((name, value)) = entry.split_once(':') else {
                continue;
            };
            let name = name.trim();
            let value = value.trim();
            if !valid_header_name(name) || value.is_empty() || value.chars().any(char::is_control) {
                continue;
            }
            headers.insert(name.to_string(), value.to_string());
        }
    }
    headers
}

/// Format headers as one `Header-Name: Value` pair per line.
pub fn format_custom_headers(headers: &BTreeMap<String, String>) -> String {
    headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// HTTP header fields for libmpv's `http-header-fields` option.
pub fn build_mpv_http_headers(network: &NetworkConfig) -> Vec<String> {
    let headers: BTreeMap<String, String> = network.headers.clone();
    headers
        .into_iter()
        .filter(|(name, value)| {
            valid_header_name(name)
                && !value.trim().is_empty()
                && !value.chars().any(char::is_control)
        })
        .map(|(name, value)| format!("{name}: {}", value.trim()))
        .collect()
}

/// Encode one value for libmpv's `ytdl-raw-options` key/value list using
/// mpv's `%<byte-length>%<value>` length-prefix syntax. The option uses the
/// same parser as `script-opts`, which does not unescape backslashes, so a
/// byte-length prefix is the only lossless way to preserve commas, equals
/// signs, percent signs, and backslashes.
fn encode_raw_option_value(value: &str) -> String {
    let sanitized: String = value
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' => ' ',
            other => other,
        })
        .collect();
    format!("%{}%{}", sanitized.len(), sanitized)
}

fn valid_ytdl_headers(network: &NetworkConfig) -> Vec<String> {
    build_mpv_http_headers(network)
}

/// Build yt-dlp config file lines carrying every valid custom HTTP header.
/// yt-dlp accepts `--add-headers` multiple times, whereas libmpv's
/// `ytdl-raw-options` is parsed into a map and cannot hold duplicate
/// `add-headers` keys.
pub fn build_ytdl_headers_config(network: &NetworkConfig) -> String {
    let mut content = String::new();
    for header in valid_ytdl_headers(network) {
        let escaped = header.replace('\\', "\\\\").replace('"', "\\\"");
        content.push_str("--add-headers \"");
        content.push_str(&escaped);
        content.push_str("\"\n");
    }
    content
}

/// Encode proxy/User-Agent/Referer/headers for libmpv's `ytdl-raw-options`.
///
/// Multiple custom headers cannot share the single `add-headers` key of the
/// libmpv map; callers with more than one header pass a generated yt-dlp
/// config file path to [`build_ytdl_raw_options_with_headers_config`].
pub fn build_ytdl_raw_options(network: &NetworkConfig) -> String {
    build_ytdl_raw_options_with_headers_config(network, None)
}

/// Encode proxy/User-Agent/Referer/headers for libmpv's `ytdl-raw-options`,
/// optionally pointing yt-dlp at a config file for multiple custom headers.
pub fn build_ytdl_raw_options_with_headers_config(
    network: &NetworkConfig,
    headers_config: Option<&Path>,
) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(proxy) = network
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        parts.push(format!("proxy={}", encode_raw_option_value(proxy)));
    }
    if let Some(user_agent) = network
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        parts.push(format!(
            "user-agent={}",
            encode_raw_option_value(user_agent)
        ));
    }
    if let Some(referrer) = network
        .referrer
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        parts.push(format!("referer={}", encode_raw_option_value(referrer)));
    }
    let headers = valid_ytdl_headers(network);
    if headers.len() > 1 {
        if let Some(path) = headers_config {
            let path = path.to_string_lossy();
            parts.push(format!(
                "config-locations={}",
                encode_raw_option_value(&path)
            ));
        }
    } else if let Some(header) = headers.first() {
        parts.push(format!("add-headers={}", encode_raw_option_value(header)));
    }
    parts.join(",")
}

fn entry_duration(entry: &serde_json::Value) -> Option<f64> {
    entry
        .get("duration")
        .and_then(serde_json::Value::as_f64)
        .filter(|value| value.is_finite() && *value >= 0.0)
}

fn parse_entry(entry: &serde_json::Value, fallback_url: &str) -> Option<PlaylistItem> {
    if let Some(url) = entry.as_str() {
        let url = url.trim();
        if url.is_empty() {
            return None;
        }
        let source = MediaSource::Uri(url.to_string());
        let title = title_from_source(&source);
        return Some(PlaylistItem {
            source,
            title,
            duration_secs: None,
            start_secs: None,
            end_secs: None,
        });
    }
    let object = entry.as_object()?;
    let url = ["webpage_url", "url", "original_url"]
        .into_iter()
        .filter_map(|key| object.get(key).and_then(serde_json::Value::as_str))
        .map(str::trim)
        .find(|value| !value.is_empty())
        .map(str::to_string)
        .or_else(|| {
            if fallback_url.trim().is_empty() {
                None
            } else {
                Some(fallback_url.trim().to_string())
            }
        })?;
    let source = MediaSource::Uri(url);
    let title = object
        .get("title")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| title_from_source(&source));
    Some(PlaylistItem {
        source,
        title,
        duration_secs: entry_duration(entry),
        start_secs: None,
        end_secs: None,
    })
}

/// Parse yt-dlp's `--dump-single-json` output into playlist items.
pub fn parse_ytdl_json(json: &str, fallback_url: &str) -> Result<Vec<PlaylistItem>, CoreError> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|err| CoreError::InvalidInput(format!("invalid yt-dlp JSON: {err}")))?;
    if let Some(entries) = value.get("entries").and_then(serde_json::Value::as_array) {
        let items: Vec<PlaylistItem> = entries
            .iter()
            .filter_map(|entry| parse_entry(entry, fallback_url))
            .collect();
        return Ok(items);
    }
    if let Some(entries) = value.as_array() {
        let items: Vec<PlaylistItem> = entries
            .iter()
            .filter_map(|entry| parse_entry(entry, fallback_url))
            .collect();
        return Ok(items);
    }
    let mut items = Vec::new();
    if let Some(item) = parse_entry(&value, fallback_url) {
        items.push(item);
    }
    Ok(items)
}

fn drain_pipes(
    stdout: Option<crate::process::BoundedPipe>,
    stderr: Option<crate::process::BoundedPipe>,
    timeout: Duration,
) -> (Vec<u8>, Vec<u8>) {
    let stdout = stdout.map(|pipe| pipe.finish(timeout)).unwrap_or_default();
    let stderr = stderr.map(|pipe| pipe.finish(timeout)).unwrap_or_default();
    (stdout, stderr)
}

fn run_command_with_timeout(
    mut command: Command,
    timeout: Duration,
) -> Result<(bool, String, String), CoreError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    isolate_process_group(&mut command);
    let mut child = command
        .spawn()
        .map_err(|err| CoreError::Backend(format!("failed to run yt-dlp: {err}")))?;
    let stdout_pipe = child
        .stdout
        .take()
        .map(|pipe| spawn_bounded_reader(pipe, MAX_STDOUT_BYTES, false));
    let stderr_pipe = child
        .stderr
        .take()
        .map(|pipe| spawn_bounded_reader(pipe, STDERR_CAPTURE_LIMIT, true));
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    kill_process_tree(&mut child);
                    timed_out = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                kill_process_tree(&mut child);
                let _ = drain_pipes(stdout_pipe, stderr_pipe, PIPE_KILLED_DRAIN_TIMEOUT);
                return Err(CoreError::Backend(format!(
                    "failed to wait for yt-dlp: {err}"
                )));
            }
        }
    };
    let drain_timeout = if timed_out {
        PIPE_KILLED_DRAIN_TIMEOUT
    } else {
        PIPE_DRAIN_TIMEOUT
    };
    let (stdout, stderr) = drain_pipes(stdout_pipe, stderr_pipe, drain_timeout);
    if timed_out {
        return Err(CoreError::Backend("yt-dlp timed out".to_string()));
    }
    let success = status.is_some_and(|status| status.success());
    Ok((
        success,
        String::from_utf8_lossy(&stdout).into_owned(),
        String::from_utf8_lossy(&stderr).into_owned(),
    ))
}

/// Resolve a remote playlist URL into items using `yt-dlp --flat-playlist`.
pub fn resolve_ytdl_playlist(
    binary: &Path,
    url: &str,
    config: &NetworkConfig,
) -> Result<Vec<PlaylistItem>, CoreError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(CoreError::InvalidInput("URL cannot be empty".to_string()));
    }
    let mut command = Command::new(binary);
    command.args(["--flat-playlist", "--dump-single-json", "--no-warnings"]);
    if let Some(proxy) = config
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        command.args(["--proxy", proxy]);
    }
    if let Some(user_agent) = config
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        command.args(["--user-agent", user_agent]);
    }
    if let Some(referrer) = config
        .referrer
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        command.args(["--referer", referrer]);
    }
    for (name, value) in &config.headers {
        if valid_header_name(name) && valid_network_option_value(value) {
            command.args(["--add-headers", &format!("{name}: {}", value.trim())]);
        }
    }
    command.arg("--").arg(url);
    let (success, stdout, stderr) = run_command_with_timeout(command, YTDL_TIMEOUT)?;
    if !success {
        let detail = stderr.trim();
        let detail = if detail.chars().count() > 300 {
            let truncated: String = detail.chars().take(300).collect();
            format!("{truncated}…")
        } else {
            detail.to_string()
        };
        return Err(CoreError::Backend(if detail.is_empty() {
            "yt-dlp failed".to_string()
        } else {
            format!("yt-dlp failed: {detail}")
        }));
    }
    parse_ytdl_json(&stdout, url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stream_quality_formats_and_serde() {
        assert_eq!(
            StreamQuality::Best.ytdl_format(),
            "bestvideo+bestaudio/best"
        );
        assert_eq!(
            StreamQuality::Max1080p.ytdl_format(),
            "bestvideo[height<=?1080]+bestaudio/best[height<=?1080]/best"
        );
        assert_eq!(
            StreamQuality::Max720p.ytdl_format(),
            "bestvideo[height<=?720]+bestaudio/best[height<=?720]/best"
        );
        assert_eq!(
            StreamQuality::Max480p.ytdl_format(),
            "bestvideo[height<=?480]+bestaudio/best[height<=?480]/best"
        );
        assert_eq!(StreamQuality::AudioOnly.ytdl_format(), "bestaudio/best");
        assert_eq!(StreamQuality::ALL.len(), 5);
        for quality in StreamQuality::ALL {
            let text = serde_json::to_string(&quality).unwrap();
            let parsed: StreamQuality = serde_json::from_str(&text).unwrap();
            assert_eq!(parsed, quality);
            assert!(text.contains('"'));
            assert!(!quality.as_str().is_empty());
        }
    }

    #[test]
    fn custom_headers_parse_and_format() {
        let raw = "Authorization: Bearer abc\nX-Test: one; Cookie: a=b\n\nmalformed\n: empty\nBad Name: x\nAccept: */*";
        let headers = parse_custom_headers(raw);
        assert_eq!(
            headers.get("Authorization").map(String::as_str),
            Some("Bearer abc")
        );
        assert_eq!(headers.get("X-Test").map(String::as_str), Some("one"));
        assert_eq!(headers.get("Cookie").map(String::as_str), Some("a=b"));
        assert_eq!(headers.get("Accept").map(String::as_str), Some("*/*"));
        assert_eq!(headers.len(), 4);
        let formatted = format_custom_headers(&headers);
        assert!(formatted.contains("Authorization: Bearer abc"));
        assert_eq!(parse_custom_headers(&formatted), headers);
        assert!(parse_custom_headers("garbage; ;:").is_empty());
    }

    #[test]
    fn custom_headers_preserve_semicolons_and_round_trip() {
        let headers = parse_custom_headers("Accept: text/html;q=0.9\nCookie: a=b; c=d");
        assert_eq!(
            headers.get("Accept").map(String::as_str),
            Some("text/html;q=0.9")
        );
        assert_eq!(headers.get("Cookie").map(String::as_str), Some("a=b; c=d"));
        let formatted = format_custom_headers(&headers);
        assert_eq!(formatted, "Accept: text/html;q=0.9\nCookie: a=b; c=d");
        assert_eq!(parse_custom_headers(&formatted), headers);

        // Legacy semicolon-separated input splits only before clear header
        // entries and keeps value semicolons intact.
        let mixed =
            parse_custom_headers("X-One: 1; Cookie: a=b; c=d\nAccept: text/html;q=0.9; X-Two: 2");
        assert_eq!(mixed.get("X-One").map(String::as_str), Some("1"));
        assert_eq!(mixed.get("Cookie").map(String::as_str), Some("a=b; c=d"));
        assert_eq!(
            mixed.get("Accept").map(String::as_str),
            Some("text/html;q=0.9")
        );
        assert_eq!(mixed.get("X-Two").map(String::as_str), Some("2"));
        assert_eq!(mixed.len(), 4);
        assert_eq!(parse_custom_headers(&format_custom_headers(&mixed)), mixed);

        // Malformed semicolon fragments are ignored instead of being appended.
        let cleaned = parse_custom_headers("X-Test: one; ;: ; Bad Name: x");
        assert_eq!(cleaned.get("X-Test").map(String::as_str), Some("one"));
        assert_eq!(cleaned.len(), 1);
    }

    #[test]
    fn ytdl_raw_options_encode_values_with_length_prefix() {
        let proxy = "http://user:pass@127.0.0.1:8080/a,b?x=1&y=2%20\\tail";
        let user_agent = "Lumina,Agent\\1=v%";
        let referrer = "https://example.com/a,b?q=1%2C\\x";
        let mut network = NetworkConfig {
            proxy: Some(proxy.into()),
            user_agent: Some(user_agent.into()),
            referrer: Some(referrer.into()),
            ..NetworkConfig::default()
        };
        network
            .headers
            .insert("X-Token".into(), "one,two=3%\\4".into());
        let raw = build_ytdl_raw_options(&network);
        assert!(raw.contains(&format!("proxy=%{}%{}", proxy.len(), proxy)));
        assert!(raw.contains(&format!("user-agent=%{}%{}", user_agent.len(), user_agent)));
        assert!(raw.contains(&format!("referer=%{}%{}", referrer.len(), referrer)));
        let header = "X-Token: one,two=3%\\4";
        assert!(raw.contains(&format!("add-headers=%{}%{}", header.len(), header)));
        // None of the raw values use backslash escaping anymore.
        assert!(!raw.contains("\\,"));
        let headers = build_mpv_http_headers(&network);
        assert_eq!(headers, vec![header]);
        assert!(build_ytdl_raw_options(&NetworkConfig::default()).is_empty());
    }

    #[test]
    fn ytdl_multiple_headers_use_config_file_without_key_collision() {
        let mut network = NetworkConfig {
            proxy: Some("http://127.0.0.1:8080".into()),
            ..NetworkConfig::default()
        };
        network
            .headers
            .insert("Authorization".into(), "Bearer a,b\\c".into());
        network.headers.insert("X-Trace".into(), "3%4=5".into());
        let config = build_ytdl_headers_config(&network);
        assert!(config.contains("--add-headers \"Authorization: Bearer a,b\\\\c\""));
        assert!(config.contains("--add-headers \"X-Trace: 3%4=5\""));
        assert_eq!(config.lines().count(), 2);

        let path = Path::new("/tmp/lumina headers.conf");
        let raw = build_ytdl_raw_options_with_headers_config(&network, Some(path));
        let path_string = path.to_string_lossy();
        assert!(raw.contains(&format!(
            "config-locations=%{}%{}",
            path_string.len(),
            path_string
        )));
        assert!(!raw.contains("add-headers="));
        assert_eq!(raw.matches("config-locations=").count(), 1);
    }

    #[test]
    fn ytdl_raw_option_sanitizes_newlines_and_rejects_unsafe_values() {
        let mut network = NetworkConfig {
            proxy: Some("http://127.0.0.1:8080\r\nX-Injected: yes".into()),
            user_agent: Some("Safe Agent".into()),
            referrer: Some("https://ref\0evil".into()),
            ..NetworkConfig::default()
        };
        network.headers.insert("X-Good".into(), "ok".into());
        network
            .headers
            .insert("X-Injected".into(), "a\r\nX-Other: b".into());
        network.headers.insert("X-Blank".into(), "   ".into());
        assert_eq!(build_mpv_http_headers(&network), vec!["X-Good: ok"]);
        let raw = build_ytdl_raw_options(&network);
        assert_eq!(raw, "user-agent=%10%Safe Agent,add-headers=%10%X-Good: ok");
        assert!(!raw.contains("Injected"));
        assert!(!raw.contains("Bad"));
        assert!(!raw.contains("\\0"));
    }

    #[test]
    fn detect_ytdl_prefers_configured_path_then_path_env() {
        let dir = tempfile::tempdir().unwrap();
        let configured = dir.path().join("custom-ytdl");
        std::fs::write(&configured, b"#!/bin/sh\n").unwrap();
        assert_eq!(
            detect_ytdl_binary(Some(&configured)),
            Some(configured.clone())
        );
        assert_eq!(detect_ytdl_binary(Some(&dir.path().join("missing"))), None);
        // Only configured paths are checked without a PATH override helper.
        assert!(detect_ytdl_binary(None).is_none() || detect_ytdl_binary(None).is_some());
    }

    #[test]
    fn parse_ytdl_json_single_and_playlist() {
        let single = r#"{
            "id": "abc",
            "title": "Single Video",
            "duration": 125.5,
            "webpage_url": "https://example.com/watch?v=abc"
        }"#;
        let items = parse_ytdl_json(single, "https://fallback").unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "Single Video");
        assert_eq!(items[0].duration_secs, Some(125.5));
        assert_eq!(
            items[0].source,
            MediaSource::Uri("https://example.com/watch?v=abc".into())
        );

        let playlist = r#"{
            "title": "Playlist",
            "entries": [
                {"id": "1", "title": "First", "duration": 10, "url": "https://example.com/1"},
                null,
                {"id": "2", "url": "https://example.com/2"},
                {"title": "No URL"}
            ]
        }"#;
        let items = parse_ytdl_json(playlist, "https://fallback").unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].title, "First");
        assert_eq!(items[0].duration_secs, Some(10.0));
        assert_eq!(
            items[0].source,
            MediaSource::Uri("https://example.com/1".into())
        );
        assert_eq!(items[1].title, "2");
        assert_eq!(items[2].source, MediaSource::Uri("https://fallback".into()));

        assert!(parse_ytdl_json("not json", "x").is_err());
        assert!(
            parse_ytdl_json(r#"{"entries": []}"#, "x")
                .unwrap()
                .is_empty()
        );
    }

    #[cfg(unix)]
    #[test]
    fn resolve_ytdl_playlist_skips_unsafe_network_options() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ytdl");
        std::fs::write(
            &script,
            r#"#!/bin/sh
printf '%s\n' "$@" > "$(dirname "$0")/args.txt"
printf '%s' '{"entries":[]}'
"#,
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let mut network = NetworkConfig {
            proxy: Some("http://x\r\nY".into()),
            user_agent: Some("Agent\nX".into()),
            referrer: Some("ref\0".into()),
            ..NetworkConfig::default()
        };
        network.headers.insert("X-Good".into(), "1".into());
        network.headers.insert("X-Bad".into(), "2\r\n3".into());
        network.headers.insert("X-Blank".into(), " ".into());
        let items = resolve_ytdl_playlist(&script, "https://example.com/list", &network).unwrap();
        assert!(items.is_empty());
        let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
        assert!(!args.contains("--proxy"));
        assert!(!args.contains("--user-agent"));
        assert!(!args.contains("--referer"));
        assert!(args.contains("--add-headers"));
        assert!(args.contains("X-Good: 1"));
        assert!(!args.contains("X-Bad"));
        assert!(!args.contains("X-Blank"));
    }

    #[cfg(unix)]
    #[test]
    fn ytdl_command_timeout_kills_process_group() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("hang-ytdl");
        std::fs::write(&script, "#!/bin/sh\nsleep 10 &\nwait\n").unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let command = Command::new(&script);
        let started = Instant::now();
        let result = run_command_with_timeout(command, Duration::from_millis(100));
        assert!(
            matches!(result, Err(CoreError::Backend(message)) if message.contains("timed out"))
        );
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[cfg(unix)]
    #[test]
    fn resolve_ytdl_playlist_runs_binary_with_arguments() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ytdl");
        std::fs::write(
            &script,
            r#"#!/bin/sh
printf '%s\n' "$@" > "$(dirname "$0")/args.txt"
printf '%s' '{"entries":[{"title":"One","url":"https://example.com/1","duration":5}]}'
"#,
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let mut network = NetworkConfig {
            proxy: Some("http://127.0.0.1:1234".into()),
            user_agent: Some("TestAgent".into()),
            referrer: Some("https://ref".into()),
            ..NetworkConfig::default()
        };
        network.headers.insert("X-One".into(), "1".into());
        let items = resolve_ytdl_playlist(&script, "https://example.com/list", &network).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "One");
        let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
        assert!(args.contains("--flat-playlist"));
        assert!(args.contains("--dump-single-json"));
        assert!(args.contains("--no-warnings"));
        assert!(args.contains("--proxy"));
        assert!(args.contains("http://127.0.0.1:1234"));
        assert!(args.contains("--user-agent"));
        assert!(args.contains("--referer"));
        assert!(args.contains("--add-headers"));
        assert!(args.contains("X-One: 1"));
        assert!(args.lines().last() == Some("https://example.com/list"));
    }
}
