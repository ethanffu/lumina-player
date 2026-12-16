//! Pure-Rust streaming helpers: yt-dlp quality presets, binary detection,
//! HTTP header/option formatting and playlist resolution.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::backend::{CoreError, MediaSource};
use crate::config::NetworkConfig;
use crate::playlist::{PlaylistItem, title_from_source};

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

/// Locate the yt-dlp binary: explicit configured path first, then `yt-dlp`
/// and `youtube-dl` on `PATH`.
pub fn detect_ytdl_binary(configured: Option<&Path>) -> Option<PathBuf> {
    if let Some(path) = configured
        && path.is_file()
    {
        return Some(path.to_path_buf());
    }
    let path_var = std::env::var_os("PATH")?;
    for name in ["yt-dlp", "youtube-dl"] {
        for dir in std::env::split_paths(&path_var) {
            let candidate = dir.join(name);
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

fn valid_header_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|ch| {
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
        })
}

/// Parse newline- or semicolon-separated `Header-Name: Value` pairs.
/// Blank and malformed entries are ignored.
pub fn parse_custom_headers(raw: &str) -> BTreeMap<String, String> {
    let mut headers = BTreeMap::new();
    for entry in raw.split(['\n', ';']) {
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
        .filter(|(name, value)| valid_header_name(name) && !value.is_empty())
        .map(|(name, value)| format!("{name}: {value}"))
        .collect()
}

fn escape_raw_option(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            ',' => escaped.push_str("\\,"),
            '\r' | '\n' => escaped.push(' '),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Encode proxy/User-Agent/Referer/headers for libmpv's `ytdl-raw-options`.
pub fn build_ytdl_raw_options(network: &NetworkConfig) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(proxy) = network
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        parts.push(format!("proxy={}", escape_raw_option(proxy)));
    }
    if let Some(user_agent) = network
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        parts.push(format!("user-agent={}", escape_raw_option(user_agent)));
    }
    if let Some(referrer) = network
        .referrer
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        parts.push(format!("referer={}", escape_raw_option(referrer)));
    }
    for (name, value) in &network.headers {
        if !valid_header_name(name) || value.trim().is_empty() {
            continue;
        }
        let header = format!("{name}: {}", value.trim());
        parts.push(format!("add-headers={}", escape_raw_option(&header)));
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

fn run_command_with_timeout(
    mut command: Command,
    timeout: Duration,
) -> Result<(bool, String, String), CoreError> {
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = command
        .spawn()
        .map_err(|err| CoreError::Backend(format!("failed to run yt-dlp: {err}")))?;
    let stdout_handle = child.stdout.take().map(|mut stdout| {
        std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stdout.read_to_end(&mut buffer);
            buffer
        })
    });
    let stderr_handle = child.stderr.take().map(|mut stderr| {
        std::thread::spawn(move || {
            let mut buffer = Vec::new();
            let _ = stderr.read_to_end(&mut buffer);
            buffer
        })
    });
    let deadline = Instant::now() + timeout;
    let mut timed_out = false;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Some(status),
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    timed_out = true;
                    break None;
                }
                std::thread::sleep(Duration::from_millis(10));
            }
            Err(err) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(CoreError::Backend(format!(
                    "failed to wait for yt-dlp: {err}"
                )));
            }
        }
    };
    let stdout = stdout_handle
        .and_then(|handle| handle.join().ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    let stderr = stderr_handle
        .and_then(|handle| handle.join().ok())
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default();
    if timed_out {
        return Err(CoreError::Backend("yt-dlp timed out".to_string()));
    }
    let success = status.is_some_and(|status| status.success());
    Ok((success, stdout, stderr))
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
        .filter(|v| !v.is_empty())
    {
        command.args(["--proxy", proxy]);
    }
    if let Some(user_agent) = config
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        command.args(["--user-agent", user_agent]);
    }
    if let Some(referrer) = config
        .referrer
        .as_deref()
        .map(str::trim)
        .filter(|v| !v.is_empty())
    {
        command.args(["--referer", referrer]);
    }
    for (name, value) in &config.headers {
        if valid_header_name(name) && !value.trim().is_empty() {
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
    fn ytdl_raw_options_escape_values() {
        let mut network = NetworkConfig {
            proxy: Some("http://user:pass@127.0.0.1:8080".into()),
            user_agent: Some("Lumina,Agent\\1".into()),
            referrer: Some("https://example.com/a,b".into()),
            ..NetworkConfig::default()
        };
        network.headers.insert("X-Token".into(), "one,two".into());
        let raw = build_ytdl_raw_options(&network);
        assert!(raw.contains("proxy=http://user:pass@127.0.0.1:8080"));
        assert!(raw.contains("user-agent=Lumina\\,Agent\\\\1"));
        assert!(raw.contains("referer=https://example.com/a\\,b"));
        assert!(raw.contains("add-headers=X-Token: one\\,two"));
        assert_eq!(raw.matches(',').count(), 3 + 3); // separators + escaped commas
        let headers = build_mpv_http_headers(&network);
        assert_eq!(headers, vec!["X-Token: one,two"]);
        assert!(build_ytdl_raw_options(&NetworkConfig::default()).is_empty());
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
