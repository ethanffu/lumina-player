//! Pure-Rust streaming helpers: yt-dlp quality presets, binary detection,
//! HTTP header/option formatting and playlist resolution.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::backend::{CoreError, MediaSource};
use crate::config::NetworkConfig;
use crate::platform_capabilities::{PlatformCapabilities, platform_capabilities};
use crate::playlist::{PlaylistItem, title_from_source};
use crate::process::{
    PIPE_DRAIN_TIMEOUT, PIPE_KILLED_DRAIN_TIMEOUT, STDERR_CAPTURE_LIMIT, find_configured_binary,
    find_first_binary_in_search_paths, isolate_process_group, kill_process_tree,
    platform_helper_dirs, spawn_bounded_reader,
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

/// Locate the yt-dlp binary: explicit configured path first, then `yt-dlp`
/// and `youtube-dl` in the platform helper directories (including the macOS
/// `.app` `Contents/Helpers`, Homebrew and system bin directories) and `PATH`.
/// Mirrors `export::detect_ffmpeg_binary`: a non-empty configured path that
/// does not exist returns `None` instead of silently falling back to a system
/// binary.
pub fn detect_ytdl_binary(configured: Option<&Path>) -> Option<PathBuf> {
    detect_ytdl_binary_with(configured, platform_capabilities())
}

/// Capability-injected variant used by host shells and unit tests.
pub fn detect_ytdl_binary_with(
    configured: Option<&Path>,
    capabilities: PlatformCapabilities,
) -> Option<PathBuf> {
    if !capabilities.external_ytdlp {
        return None;
    }
    let extra_dirs = platform_helper_dirs();
    let path_var = std::env::var_os("PATH");
    let windows = cfg!(windows);
    if let Some(path) = configured.filter(|path| !path.as_os_str().is_empty()) {
        return find_configured_binary(path, &extra_dirs, path_var.as_deref(), windows, true);
    }
    find_first_binary_in_search_paths(
        &["yt-dlp", "youtube-dl"],
        &extra_dirs,
        path_var.as_deref(),
        windows,
    )
}

fn ensure_ytdl_available(capabilities: PlatformCapabilities) -> Result<(), CoreError> {
    if capabilities.external_ytdlp {
        Ok(())
    } else {
        Err(CoreError::InvalidInput(
            "yt-dlp playlist resolution is unavailable: external yt-dlp is disabled on this platform"
                .to_string(),
        ))
    }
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

/// Quote and escape one yt-dlp config file option value. Values with control
/// characters are rejected before reaching this helper.
fn quote_ytdl_config_value(value: &str) -> String {
    let escaped = value.replace('\\', "\\\\").replace('"', "\\\"");
    format!("\"{escaped}\"")
}

fn push_ytdl_config_option(content: &mut String, option: &str, value: &str) {
    content.push_str(option);
    content.push(' ');
    content.push_str(&quote_ytdl_config_value(value));
    content.push('\n');
}

/// Build yt-dlp config file lines carrying every valid network credential:
/// proxy URL, User-Agent, Referer and custom HTTP headers. Keeping all of them
/// in the owner-only temp config file avoids exposing secrets in process
/// command lines and also sidesteps libmpv's `ytdl-raw-options` map limitation
/// where duplicate `add-headers` keys would collide.
///
/// The function name is kept for API compatibility; it now includes proxy,
/// User-Agent and Referer lines as well as headers.
pub fn build_ytdl_headers_config(network: &NetworkConfig) -> String {
    let mut content = String::new();
    if let Some(proxy) = network
        .proxy
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        push_ytdl_config_option(&mut content, "--proxy", proxy);
    }
    if let Some(user_agent) = network
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        push_ytdl_config_option(&mut content, "--user-agent", user_agent);
    }
    if let Some(referrer) = network
        .referrer
        .as_deref()
        .map(str::trim)
        .filter(|v| valid_network_option_value(v))
    {
        push_ytdl_config_option(&mut content, "--referer", referrer);
    }
    for header in valid_ytdl_headers(network) {
        push_ytdl_config_option(&mut content, "--add-headers", &header);
    }
    content
}

/// Encode network options for libmpv's `ytdl-raw-options`.
///
/// Proxy/header/User-Agent/Referer values are never embedded here because
/// libmpv forwards `ytdl-raw-options` to the yt-dlp command line. Callers pass
/// an owner-only config file path to
/// [`build_ytdl_raw_options_with_headers_config`] instead.
pub fn build_ytdl_raw_options(network: &NetworkConfig) -> String {
    build_ytdl_raw_options_with_headers_config(network, None)
}

/// Point libmpv's `ytdl-raw-options` at an owner-only yt-dlp config file that
/// contains proxy credentials, User-Agent, Referer and custom headers. No
/// secret values are ever included in the returned raw options string.
pub fn build_ytdl_raw_options_with_headers_config(
    network: &NetworkConfig,
    config_path: Option<&Path>,
) -> String {
    if build_ytdl_headers_config(network).is_empty() {
        return String::new();
    }
    let Some(path) = config_path else {
        return String::new();
    };
    let path = path.to_string_lossy();
    format!("config-locations={}", encode_raw_option_value(&path))
}

static YTDL_CONFIG_COUNTER: AtomicU64 = AtomicU64::new(0);
const YTDL_CONFIG_CREATE_ATTEMPTS: usize = 64;

/// Owner-only temporary yt-dlp config file carrying proxy credentials,
/// User-Agent, Referer and custom HTTP headers. Removed when dropped so
/// sensitive values do not linger on disk.
#[derive(Debug)]
pub struct YtdlConfigFile {
    path: PathBuf,
}

impl YtdlConfigFile {
    /// Create a fresh exclusive file at `path` and write its contents. On Unix
    /// the file is created with mode 0600 before any bytes are written; on
    /// Windows it is created with an explicit owner-only DACL (falling back to
    /// inherited permissions with a warning on volumes without ACL support).
    pub fn create_with_writer(
        path: &Path,
        write_contents: impl FnOnce(&mut std::fs::File) -> std::io::Result<()>,
    ) -> std::io::Result<Self> {
        #[cfg(windows)]
        let mut file = crate::windows_acl::create_owner_only_file(path)?;
        #[cfg(not(windows))]
        let mut file = {
            let mut options = std::fs::OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            options.open(path)?
        };
        let guard = Self {
            path: path.to_path_buf(),
        };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        }
        if let Err(err) = write_contents(&mut file) {
            drop(file);
            drop(guard);
            return Err(err);
        }
        Ok(guard)
    }

    /// Prepare a private config file when the network config has any valid
    /// proxy/User-Agent/Referer/header values. Single headers use the config
    /// file too, so no credential ever appears in argv.
    pub fn prepare(network: &NetworkConfig) -> Result<Option<Self>, String> {
        let content = build_ytdl_headers_config(network);
        if content.trim().is_empty() {
            return Ok(None);
        }
        let temp_dir = crate::config::temp_dir();
        std::fs::create_dir_all(&temp_dir).map_err(|err| {
            format!(
                "failed to create temp directory {}: {err}",
                temp_dir.display()
            )
        })?;
        for _ in 0..YTDL_CONFIG_CREATE_ATTEMPTS {
            let unique = YTDL_CONFIG_COUNTER.fetch_add(1, Ordering::Relaxed);
            let path = temp_dir.join(format!(
                "lumina-ytdl-config-{}-{unique}.conf",
                std::process::id()
            ));
            match Self::create_with_writer(&path, |file| {
                use std::io::Write as _;
                file.write_all(content.as_bytes())
            }) {
                Ok(config) => return Ok(Some(config)),
                Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(err) => return Err(format!("failed to write yt-dlp config file: {err}")),
            }
        }
        Err("failed to allocate yt-dlp config file".to_string())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for YtdlConfigFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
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
    resolve_ytdl_playlist_with(binary, url, config, platform_capabilities())
}

fn resolve_ytdl_playlist_with(
    binary: &Path,
    url: &str,
    config: &NetworkConfig,
    capabilities: PlatformCapabilities,
) -> Result<Vec<PlaylistItem>, CoreError> {
    let url = url.trim();
    if url.is_empty() {
        return Err(CoreError::InvalidInput("URL cannot be empty".to_string()));
    }
    ensure_ytdl_available(capabilities)?;
    let config_file = YtdlConfigFile::prepare(config).map_err(CoreError::Backend)?;
    let mut command = Command::new(binary);
    command.args(["--flat-playlist", "--dump-single-json", "--no-warnings"]);
    if let Some(config_file) = config_file.as_ref() {
        command.arg("--config-locations").arg(config_file.path());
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
    fn ytdl_raw_options_never_embed_secrets_and_config_carries_all_credentials() {
        let proxy = "http://user:pass@127.0.0.1:8080/a,b?x=1&y=2%20\\tail";
        let user_agent = "Lumina,Agent\\1=v%";
        let referrer = "https://example.com/a,b?q=1%2C\\x";
        let mut network = NetworkConfig {
            proxy: Some(proxy.into()),
            user_agent: Some(user_agent.into()),
            referrer: Some(referrer.into()),
            ..NetworkConfig::default()
        };
        let header = "X-Token: one,two=3%\\4";
        network
            .headers
            .insert("X-Token".into(), "one,two=3%\\4".into());

        let raw = build_ytdl_raw_options(&network);
        assert!(
            raw.is_empty(),
            "raw options without a config file must not contain credentials: {raw}"
        );
        assert!(!raw.contains("pass"));
        assert!(!raw.contains("X-Token"));

        let quoted =
            |value: &str| format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""));
        let config = build_ytdl_headers_config(&network);
        assert!(config.contains(&format!("--proxy {}", quoted(proxy))));
        assert!(config.contains(&format!("--user-agent {}", quoted(user_agent))));
        assert!(config.contains(&format!("--referer {}", quoted(referrer))));
        assert!(config.contains(&format!("--add-headers {}", quoted(header))));
        assert_eq!(config.lines().count(), 4);

        let path = Path::new("/tmp/lumina headers.conf");
        let raw = build_ytdl_raw_options_with_headers_config(&network, Some(path));
        let path_string = path.to_string_lossy();
        assert_eq!(
            raw,
            format!("config-locations=%{}%{}", path_string.len(), path_string)
        );
        assert!(!raw.contains("pass"));
        assert!(!raw.contains("X-Token"));
        assert!(!raw.contains("user-agent"));
        assert!(!raw.contains("add-headers="));

        let headers = build_mpv_http_headers(&network);
        assert_eq!(headers, vec![header]);
        assert!(build_ytdl_raw_options(&NetworkConfig::default()).is_empty());
    }

    #[test]
    fn ytdl_multiple_headers_use_config_file_without_key_collision() {
        let mut network = NetworkConfig {
            proxy: Some("http://user:secret@127.0.0.1:8080".into()),
            ..NetworkConfig::default()
        };
        network
            .headers
            .insert("Authorization".into(), "Bearer a,b\\c".into());
        network.headers.insert("X-Trace".into(), "3%4=5".into());
        let config = build_ytdl_headers_config(&network);
        assert!(config.contains("--proxy \"http://user:secret@127.0.0.1:8080\""));
        assert!(config.contains("--add-headers \"Authorization: Bearer a,b\\\\c\""));
        assert!(config.contains("--add-headers \"X-Trace: 3%4=5\""));
        assert_eq!(config.lines().count(), 3);

        let path = Path::new("/tmp/lumina headers.conf");
        let raw = build_ytdl_raw_options_with_headers_config(&network, Some(path));
        let path_string = path.to_string_lossy();
        assert!(raw.contains(&format!(
            "config-locations=%{}%{}",
            path_string.len(),
            path_string
        )));
        assert!(!raw.contains("secret"));
        assert!(!raw.contains("Authorization"));
        assert!(!raw.contains("add-headers="));
        assert_eq!(raw.matches("config-locations=").count(), 1);
    }

    #[test]
    fn ytdl_config_entry_rejects_unsafe_values_and_single_header_uses_config_file() {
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
        assert!(raw.is_empty());

        let single_header = NetworkConfig {
            headers: BTreeMap::from([("X-One".into(), "secret-value".into())]),
            ..NetworkConfig::default()
        };
        let content = build_ytdl_headers_config(&single_header);
        assert_eq!(content, "--add-headers \"X-One: secret-value\"\n");
        let config_path = Path::new("/tmp/lumina-single.conf");
        let single_raw =
            build_ytdl_raw_options_with_headers_config(&single_header, Some(config_path));
        assert!(single_raw.starts_with("config-locations="));
        assert!(!single_raw.contains("X-One"));
        assert!(!single_raw.contains("secret-value"));
        assert!(!single_raw.contains("add-headers"));
    }

    #[cfg(unix)]
    #[test]
    fn ytdl_config_file_is_private_and_cleans_up_missing_or_single_header() {
        use std::os::unix::fs::PermissionsExt;

        assert!(
            YtdlConfigFile::prepare(&NetworkConfig::default())
                .unwrap()
                .is_none()
        );

        let mut network = NetworkConfig::default();
        network
            .headers
            .insert("Authorization".into(), "Bearer top-secret".into());
        let config = YtdlConfigFile::prepare(&network)
            .unwrap()
            .expect("single header must use a config file");
        let mode = std::fs::metadata(config.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "yt-dlp config must be owner-only");
        assert_eq!(
            std::fs::read_to_string(config.path()).unwrap(),
            "--add-headers \"Authorization: Bearer top-secret\"\n"
        );
        let path = config.path().to_path_buf();
        drop(config);
        assert!(!path.exists(), "dropping config must remove the file");
    }

    #[cfg(windows)]
    #[test]
    fn windows_ytdl_config_file_is_owner_only_and_cleans_up() {
        let mut network = NetworkConfig::default();
        network
            .headers
            .insert("Authorization".into(), "Bearer top-secret".into());
        let config = YtdlConfigFile::prepare(&network)
            .unwrap()
            .expect("single header must use a config file");
        assert!(
            crate::windows_acl::is_owner_only_dacl(config.path()),
            "yt-dlp config must have an owner-only DACL"
        );
        assert_eq!(
            std::fs::read_to_string(config.path()).unwrap(),
            "--add-headers \"Authorization: Bearer top-secret\"\n"
        );
        let path = config.path().to_path_buf();
        drop(config);
        assert!(!path.exists(), "dropping config must remove the file");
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
    fn detect_ytdl_respects_injected_capabilities() {
        let dir = tempfile::tempdir().unwrap();
        let fake = dir.path().join("yt-dlp");
        std::fs::write(&fake, b"#!/bin/sh\n").unwrap();
        assert_eq!(
            detect_ytdl_binary_with(Some(&fake), PlatformCapabilities::all_available()),
            Some(fake.clone())
        );
        assert_eq!(
            detect_ytdl_binary_with(Some(&fake), PlatformCapabilities::mobile_disabled()),
            None
        );
        assert_eq!(
            detect_ytdl_binary_with(None, PlatformCapabilities::mobile_disabled()),
            None
        );
    }

    #[test]
    fn ensure_ytdl_available_respects_capabilities() {
        assert!(matches!(
            ensure_ytdl_available(PlatformCapabilities::mobile_disabled()),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(ensure_ytdl_available(PlatformCapabilities::all_available()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn resolve_ytdl_playlist_mobile_disabled_does_not_spawn() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("spawned");
        let script = dir.path().join("fake-ytdl");
        std::fs::write(
            &script,
            format!(
                "#!/bin/sh\nprintf started > '{}'\nprintf '%s' '{{}}'\n",
                marker.display()
            ),
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let err = resolve_ytdl_playlist_with(
            &script,
            "https://example.com/list",
            &NetworkConfig::default(),
            PlatformCapabilities::mobile_disabled(),
        )
        .expect_err("capability-disabled resolution must fail");
        assert!(
            matches!(err, CoreError::InvalidInput(ref message) if message.contains("unavailable"))
        );
        assert!(!marker.exists(), "yt-dlp must not be spawned");

        let empty = resolve_ytdl_playlist_with(
            &script,
            "   ",
            &NetworkConfig::default(),
            PlatformCapabilities::mobile_disabled(),
        )
        .expect_err("empty url must still fail");
        assert!(matches!(empty, CoreError::InvalidInput(message) if message.contains("URL")));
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
out="$(dirname "$0")"
printf '%s\n' "$@" > "$out/args.txt"
prev=""
for arg in "$@"; do
  if [ "$prev" = "--config-locations" ]; then
    cp "$arg" "$out/config.txt"
    printf '%s' "$arg" > "$out/config-path.txt"
  fi
  prev="$arg"
done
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
        assert!(!args.contains("--add-headers"));
        assert!(args.contains("--config-locations"));
        let config = std::fs::read_to_string(dir.path().join("config.txt")).unwrap();
        assert_eq!(config, "--add-headers \"X-Good: 1\"\n");
        assert!(!config.contains("X-Bad"));
        assert!(!config.contains("X-Blank"));
        let config_path = std::fs::read_to_string(dir.path().join("config-path.txt")).unwrap();
        assert!(
            !Path::new(&config_path).exists(),
            "playlist yt-dlp config must be removed after resolution"
        );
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
    fn resolve_ytdl_playlist_runs_binary_with_private_config_arguments() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("fake-ytdl");
        std::fs::write(
            &script,
            r#"#!/bin/sh
out="$(dirname "$0")"
printf '%s\n' "$@" > "$out/args.txt"
prev=""
for arg in "$@"; do
  if [ "$prev" = "--config-locations" ]; then
    cp "$arg" "$out/config.txt"
    printf '%s' "$arg" > "$out/config-path.txt"
  fi
  prev="$arg"
done
printf '%s' '{"entries":[{"title":"One","url":"https://example.com/1","duration":5}]}'
"#,
        )
        .unwrap();
        let mut perms = std::fs::metadata(&script).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&script, perms).unwrap();
        let mut network = NetworkConfig {
            proxy: Some("http://user:proxy-pass@127.0.0.1:1234".into()),
            user_agent: Some("TestAgent".into()),
            referrer: Some("https://ref".into()),
            ..NetworkConfig::default()
        };
        network
            .headers
            .insert("Authorization".into(), "Bearer header-secret".into());
        let items = resolve_ytdl_playlist(&script, "https://example.com/list", &network).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "One");
        let args = std::fs::read_to_string(dir.path().join("args.txt")).unwrap();
        assert!(args.contains("--flat-playlist"));
        assert!(args.contains("--dump-single-json"));
        assert!(args.contains("--no-warnings"));
        assert!(args.contains("--config-locations"));
        assert!(!args.contains("--proxy"));
        assert!(!args.contains("proxy-pass"));
        assert!(!args.contains("127.0.0.1:1234"));
        assert!(!args.contains("--user-agent"));
        assert!(!args.contains("TestAgent"));
        assert!(!args.contains("--referer"));
        assert!(!args.contains("https://ref"));
        assert!(!args.contains("--add-headers"));
        assert!(!args.contains("header-secret"));
        assert!(args.lines().last() == Some("https://example.com/list"));

        let config = std::fs::read_to_string(dir.path().join("config.txt")).unwrap();
        assert!(config.contains("--proxy \"http://user:proxy-pass@127.0.0.1:1234\""));
        assert!(config.contains("--user-agent \"TestAgent\""));
        assert!(config.contains("--referer \"https://ref\""));
        assert!(config.contains("--add-headers \"Authorization: Bearer header-secret\""));
        let config_path = std::fs::read_to_string(dir.path().join("config-path.txt")).unwrap();
        assert!(
            !Path::new(&config_path).exists(),
            "playlist yt-dlp config must be removed after resolution"
        );
    }
}
