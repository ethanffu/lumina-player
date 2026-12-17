//! Online lyrics lookup via LRCLIB (`https://lrclib.net/api/get` with
//! `/api/search` fallback), using pure-Rust `ureq` + rustls with bounded
//! timeouts. Network fetching is blocking and intended to run on a background
//! thread/executor; response parsing and cache/sidecar saving are pure core
//! helpers with unit tests.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::backend::CoreError;
use crate::config::data_dir;
use crate::lyrics::{
    Lyrics, LyricsSource, decode_lyrics_bytes, discover_sidecar_lrc, parse_lrc, write_atomic,
    write_atomic_no_clobber,
};

/// Base URL for the LRCLIB API.
pub const LRCLIB_API_BASE: &str = "https://lrclib.net/api";
/// Overall bounded HTTP timeout for LRCLIB requests.
pub const LRCLIB_TIMEOUT_SECS: u64 = 8;
/// Bounded connection timeout for LRCLIB requests.
pub const LRCLIB_CONNECT_TIMEOUT_SECS: u64 = 4;
/// Maximum accepted LRCLIB response body size (bytes).
pub const LRCLIB_MAX_BODY_BYTES: u64 = 2 * 1024 * 1024;
/// User-Agent sent to LRCLIB as requested by their API guidelines.
pub const LRCLIB_USER_AGENT: &str = concat!(
    "Lumina Player/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/ethanffu/lumina-player)"
);

/// A track record returned by LRCLIB (`/api/get` or `/api/search`).
#[derive(Debug, Clone, PartialEq, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LrclibTrack {
    #[serde(default)]
    pub id: Option<i64>,
    #[serde(default, alias = "track_name")]
    pub track_name: String,
    #[serde(default, alias = "artist_name")]
    pub artist_name: String,
    #[serde(default, alias = "album_name")]
    pub album_name: Option<String>,
    #[serde(default)]
    pub duration: Option<f64>,
    #[serde(default)]
    pub instrumental: bool,
    #[serde(default, alias = "plain_lyrics")]
    pub plain_lyrics: Option<String>,
    #[serde(default, alias = "synced_lyrics")]
    pub synced_lyrics: Option<String>,
}

impl LrclibTrack {
    /// Prefer synchronized LRC, falling back to plain text lyrics.
    pub fn best_lyrics(&self) -> Option<&str> {
        self.best_synced_lyrics()
            .or_else(|| self.best_plain_lyrics())
    }

    /// Return synchronized (timestamped) LRC text only, if present.
    pub fn best_synced_lyrics(&self) -> Option<&str> {
        self.synced_lyrics
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }

    /// Return non-empty plain (unsynchronized) lyrics text, if present.
    pub fn best_plain_lyrics(&self) -> Option<&str> {
        self.plain_lyrics
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }

    /// True when the returned lyrics contain LRC timestamps.
    pub fn has_synced_lyrics(&self) -> bool {
        self.best_synced_lyrics().is_some()
    }
}

fn lyrics_for_fetch(
    track: &LrclibTrack,
    allow_plain_fallback: bool,
) -> Result<(&str, bool), String> {
    if let Some(synced) = track.best_synced_lyrics() {
        return Ok((synced, true));
    }
    if let Some(plain) = track.best_plain_lyrics() {
        if allow_plain_fallback {
            return Ok((plain, false));
        }
        return Err("LRCLIB returned only plain lyrics without timestamps".to_string());
    }
    Err("LRCLIB returned no lyrics for this track".to_string())
}

/// Result of a successful online lyrics lookup.
#[derive(Debug, Clone, PartialEq)]
pub struct FetchedLyrics {
    pub track: LrclibTrack,
    pub raw_lrc: String,
    pub from_search: bool,
    /// Whether [`Self::raw_lrc`] contains timestamped LRC lines. Plain-text
    /// fallback lyrics are never persisted as `.lrc` sidecars.
    pub is_synced: bool,
}

impl FetchedLyrics {
    /// Parse the fetched text into [`Lyrics`], preserving whether the result
    /// is synchronized or an unsynchronized plain-lyrics fallback.
    pub fn to_lyrics(&self) -> Option<Lyrics> {
        let mut lyrics = parse_lrc(&self.raw_lrc, LyricsSource::SidecarFile)?;
        lyrics.synced = self.is_synced && lyrics.synced;
        Some(lyrics)
    }
}

fn percent_encode(value: &str) -> String {
    let mut encoded = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        if byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.' | b'~') {
            encoded.push(*byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// Build the exact-match LRCLIB `/api/get` URL.
pub fn build_lrclib_get_url(
    track_name: &str,
    artist_name: &str,
    album_name: Option<&str>,
    duration_secs: Option<f64>,
) -> String {
    let mut url = format!(
        "{LRCLIB_API_BASE}/get?track_name={}&artist_name={}",
        percent_encode(track_name.trim()),
        percent_encode(artist_name.trim())
    );
    if let Some(album) = album_name.map(str::trim).filter(|value| !value.is_empty()) {
        url.push_str(&format!("&album_name={}", percent_encode(album)));
    }
    if let Some(duration) = duration_secs.filter(|value| value.is_finite() && *value > 0.0) {
        url.push_str(&format!("&duration={}", duration.round() as i64));
    }
    url
}

/// Build the fallback LRCLIB `/api/search` URL.
pub fn build_lrclib_search_url(
    track_name: &str,
    artist_name: &str,
    album_name: Option<&str>,
    duration_secs: Option<f64>,
) -> String {
    let mut url = format!("{LRCLIB_API_BASE}/search?");
    let mut params = Vec::new();
    if !track_name.trim().is_empty() {
        params.push(format!("track_name={}", percent_encode(track_name.trim())));
    }
    if !artist_name.trim().is_empty() {
        params.push(format!(
            "artist_name={}",
            percent_encode(artist_name.trim())
        ));
    }
    if let Some(album) = album_name.map(str::trim).filter(|value| !value.is_empty()) {
        params.push(format!("album_name={}", percent_encode(album)));
    }
    if let Some(duration) = duration_secs.filter(|value| value.is_finite() && *value > 0.0) {
        params.push(format!("duration={}", duration.round() as i64));
    }
    url.push_str(&params.join("&"));
    url
}

/// Parse a single `/api/get` JSON response.
pub fn parse_lrclib_track_response(body: &str) -> Option<LrclibTrack> {
    let track: LrclibTrack = serde_json::from_str(body).ok()?;
    track.best_lyrics()?;
    Some(track)
}

fn candidate_score(track: &LrclibTrack, expected_duration: Option<f64>) -> (u8, u64) {
    let synced_rank = if track.has_synced_lyrics() { 0 } else { 1 };
    let duration_diff = expected_duration
        .filter(|value| value.is_finite())
        .and_then(|expected| {
            track
                .duration
                .filter(|value| value.is_finite())
                .map(|actual| (actual - expected).abs().mul_add(1000.0, 0.0) as u64)
        })
        .unwrap_or(u64::MAX / 2);
    (synced_rank, duration_diff)
}

/// Parse a `/api/search` JSON array and pick the best matching entry (prefer
/// synchronized LRC and closest duration).
pub fn parse_lrclib_search_response(
    body: &str,
    expected_duration: Option<f64>,
) -> Option<LrclibTrack> {
    let tracks: Vec<LrclibTrack> = serde_json::from_str(body).ok()?;
    tracks
        .into_iter()
        .filter(|track| !track.instrumental && track.best_lyrics().is_some())
        .min_by_key(|track| {
            let (synced, diff) = candidate_score(track, expected_duration);
            (synced, diff, track.id.unwrap_or(i64::MAX))
        })
}

fn http_get(agent: &ureq::Agent, url: &str) -> Result<(u16, String), String> {
    let mut response = agent
        .get(url)
        .header("User-Agent", LRCLIB_USER_AGENT)
        .header("Accept", "application/json")
        .call()
        .map_err(|err| format!("LRCLIB request failed: {err}"))?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(LRCLIB_MAX_BODY_BYTES)
        .read_to_string()
        .map_err(|err| format!("failed to read LRCLIB response: {err}"))?;
    Ok((status, body))
}

fn build_lrclib_agent() -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(LRCLIB_TIMEOUT_SECS)))
        .timeout_connect(Some(Duration::from_secs(LRCLIB_CONNECT_TIMEOUT_SECS)))
        .http_status_as_error(false)
        .build();
    config.into()
}

/// Parse an LRCLIB single-track or search response (alias for
/// [`parse_lrclib_track_response`]).
pub fn parse_lrclib_response(body: &str) -> Option<LrclibTrack> {
    parse_lrclib_track_response(body)
}

fn fetch_lrclib_lyrics_with<F>(
    track_name: &str,
    artist_name: &str,
    album_name: Option<&str>,
    duration_secs: Option<f64>,
    allow_plain_fallback: bool,
    mut request: F,
) -> Result<FetchedLyrics, String>
where
    F: FnMut(&str) -> Result<(u16, String), String>,
{
    let track_name = track_name.trim();
    let artist_name = artist_name.trim();
    if track_name.is_empty() && artist_name.is_empty() {
        return Err("track title and artist are required for online lyrics".to_string());
    }
    let mut last_error = String::new();
    let mut plain_fallback: Option<FetchedLyrics> = None;
    if !track_name.is_empty() {
        let url = build_lrclib_get_url(track_name, artist_name, album_name, duration_secs);
        match request(&url) {
            Ok((200, body)) => {
                if let Some(track) = parse_lrclib_track_response(&body) {
                    match lyrics_for_fetch(&track, allow_plain_fallback) {
                        Ok((raw_lrc, is_synced)) => {
                            let fetched = FetchedLyrics {
                                raw_lrc: raw_lrc.to_string(),
                                track,
                                from_search: false,
                                is_synced,
                            };
                            if is_synced {
                                return Ok(fetched);
                            }
                            plain_fallback = Some(fetched);
                        }
                        Err(message) => last_error = message,
                    }
                } else {
                    last_error = "LRCLIB returned no lyrics for this track".to_string();
                }
            }
            Ok((status, _)) => {
                last_error = format!("LRCLIB /get returned HTTP {status}");
            }
            Err(err) => last_error = err,
        }
    }
    let url = build_lrclib_search_url(track_name, artist_name, album_name, duration_secs);
    match request(&url) {
        Ok((200, body)) => {
            if let Some(track) = parse_lrclib_search_response(&body, duration_secs) {
                match lyrics_for_fetch(&track, allow_plain_fallback) {
                    Ok((raw_lrc, is_synced)) => {
                        let fetched = FetchedLyrics {
                            raw_lrc: raw_lrc.to_string(),
                            track,
                            from_search: true,
                            is_synced,
                        };
                        if is_synced || plain_fallback.is_none() {
                            return Ok(fetched);
                        }
                    }
                    Err(message) => {
                        if last_error.is_empty() {
                            last_error = message;
                        } else {
                            last_error = format!("{last_error}; {message}");
                        }
                    }
                }
            } else if last_error.is_empty() {
                last_error = "LRCLIB search returned no matching lyrics".to_string();
            }
        }
        Ok((status, _)) => {
            last_error = format!("{last_error}; LRCLIB /search returned HTTP {status}");
        }
        Err(err) => last_error = format!("{last_error}; {err}"),
    }
    if let Some(fetched) = plain_fallback {
        return Ok(fetched);
    }
    Err(if last_error.is_empty() {
        "online lyrics not found".to_string()
    } else {
        last_error
    })
}

/// Look up lyrics on LRCLIB. Tries `/api/get` first and falls back to
/// `/api/search`; prefers synchronized LRC and falls back to plain lyrics when
/// only that is available. Intended to be called from a background executor.
pub fn fetch_lrclib_lyrics(
    track_name: &str,
    artist_name: &str,
    album_name: Option<&str>,
    duration_secs: Option<f64>,
) -> Result<FetchedLyrics, String> {
    let agent = build_lrclib_agent();
    fetch_lrclib_lyrics_with(
        track_name,
        artist_name,
        album_name,
        duration_secs,
        true,
        |url| http_get(&agent, url),
    )
}

/// Alias for [`fetch_lrclib_lyrics`].
pub fn fetch_online_lyrics(
    track_name: &str,
    artist_name: &str,
    album_name: Option<&str>,
    duration_secs: Option<f64>,
) -> Result<FetchedLyrics, String> {
    fetch_lrclib_lyrics(track_name, artist_name, album_name, duration_secs)
}

/// Directory holding cached fetched lyrics (`$XDG_DATA_HOME/lumina-player/lyrics-cache`).
pub fn lyrics_cache_dir() -> PathBuf {
    data_dir().join("lyrics-cache")
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn sanitize_cache_stem(value: &str) -> String {
    let mut out = String::new();
    for ch in value.trim().chars().take(48) {
        if ch.is_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else if ch == ' ' {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_');
    if trimmed.is_empty() {
        "lyrics".to_string()
    } else {
        trimmed.to_string()
    }
}

fn cache_file_name_for_audio(audio_path: &Path) -> String {
    let absolute = std::fs::canonicalize(audio_path).unwrap_or_else(|_| audio_path.to_path_buf());
    let key = absolute.to_string_lossy();
    let hash = fnv1a64(key.as_bytes());
    let stem = audio_path
        .file_stem()
        .map(|stem| sanitize_cache_stem(&stem.to_string_lossy()))
        .unwrap_or_else(|| "lyrics".to_string());
    format!("{stem}-{hash:016x}")
}

fn cache_file_name_for_query(title: &str, artist: &str) -> String {
    let key = format!(
        "{}\0{}",
        title.trim().to_lowercase(),
        artist.trim().to_lowercase()
    );
    let hash = fnv1a64(key.as_bytes());
    let stem = sanitize_cache_stem(title);
    format!("{stem}-{hash:016x}")
}

fn cache_path_for_audio_in(dir: &Path, audio_path: &Path) -> PathBuf {
    dir.join(format!("{}.lrc", cache_file_name_for_audio(audio_path)))
}

/// Deterministic synced-lyrics cache path for a query key under an explicit
/// cache directory.
pub fn lyrics_cache_path_for_query_in(dir: &Path, title: &str, artist: &str) -> PathBuf {
    dir.join(format!("{}.lrc", cache_file_name_for_query(title, artist)))
}

fn plain_cache_path_for_audio_in(dir: &Path, audio_path: &Path) -> PathBuf {
    dir.join(format!("{}.txt", cache_file_name_for_audio(audio_path)))
}

/// Deterministic plain-lyrics cache path for a query key under an explicit
/// cache directory.
pub fn plain_lyrics_cache_path_for_query_in(dir: &Path, title: &str, artist: &str) -> PathBuf {
    dir.join(format!("{}.txt", cache_file_name_for_query(title, artist)))
}

/// Deterministic cache path for a local audio file.
pub fn lyrics_cache_path_for_audio(audio_path: &Path) -> PathBuf {
    cache_path_for_audio_in(&lyrics_cache_dir(), audio_path)
}

/// Deterministic cache path for a non-local/stream track keyed by title and
/// artist.
pub fn lyrics_cache_path_for_query(title: &str, artist: &str) -> PathBuf {
    lyrics_cache_path_for_query_in(&lyrics_cache_dir(), title, artist)
}

/// Directory holding explicitly saved unsynced plain-text lyrics. Kept in a
/// separate subdirectory with `.txt` files so plain lyrics never share paths
/// with synchronized `.lrc` cache entries or local `.lrc` sidecars.
pub fn plain_lyrics_cache_dir() -> PathBuf {
    lyrics_cache_dir().join("plain")
}

/// Deterministic plain-text lyrics cache path for a local audio file.
pub fn plain_lyrics_cache_path_for_audio(audio_path: &Path) -> PathBuf {
    plain_cache_path_for_audio_in(&plain_lyrics_cache_dir(), audio_path)
}

/// Deterministic plain-text lyrics cache path for a non-local/stream/CUE track
/// keyed by title and artist.
pub fn plain_lyrics_cache_path_for_query(title: &str, artist: &str) -> PathBuf {
    plain_lyrics_cache_path_for_query_in(&plain_lyrics_cache_dir(), title, artist)
}

/// True when `path` is a `.txt` file directly inside the actual plain lyrics
/// cache directory (`<data>/lyrics-cache/plain`).
pub fn is_plain_lyrics_cache_path(path: &Path) -> bool {
    let is_txt = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("txt"));
    is_txt && path.parent() == Some(plain_lyrics_cache_dir().as_path())
}

fn validate_plain_lyrics(raw_plain: &str) -> Result<String, CoreError> {
    let trimmed = raw_plain.trim();
    match parse_lrc(trimmed, LyricsSource::SidecarFile) {
        Some(lyrics) if !lyrics.synced => Ok(trimmed.to_string()),
        Some(_) => Err(CoreError::InvalidInput(
            "lyrics contain timestamps and cannot be saved as plain text".to_string(),
        )),
        None => Err(CoreError::InvalidInput(
            "plain lyrics are empty".to_string(),
        )),
    }
}

fn save_plain_lyrics_in(
    plain_cache_dir: &Path,
    audio_path: Option<&Path>,
    title: &str,
    artist: &str,
    raw_plain: &str,
) -> Result<PathBuf, CoreError> {
    let text = validate_plain_lyrics(raw_plain)?;
    let cache_path = match audio_path {
        Some(path) => plain_cache_path_for_audio_in(plain_cache_dir, path),
        None => plain_lyrics_cache_path_for_query_in(plain_cache_dir, title, artist),
    };
    write_atomic(&cache_path, text.as_bytes())?;
    Ok(cache_path)
}

fn clear_plain_lyrics_in(
    plain_cache_dir: &Path,
    audio_path: Option<&Path>,
    title: &str,
    artist: &str,
) -> Result<bool, CoreError> {
    let cache_path = match audio_path {
        Some(path) => plain_cache_path_for_audio_in(plain_cache_dir, path),
        None => plain_lyrics_cache_path_for_query_in(plain_cache_dir, title, artist),
    };
    match std::fs::remove_file(cache_path) {
        Ok(()) => Ok(true),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err.into()),
    }
}

/// Read one plain-text cache file as unsynced [`Lyrics`]. Timestamped content
/// is rejected so a stray `.txt` cannot masquerade as synchronized lyrics.
pub(crate) fn load_plain_lyrics_cache_file(path: &Path) -> Option<Lyrics> {
    let bytes = std::fs::read(path).ok()?;
    let raw = decode_lyrics_bytes(&bytes);
    let mut lyrics = parse_lrc(&raw, LyricsSource::SidecarFile)?;
    if lyrics.synced {
        return None;
    }
    lyrics.source_path = Some(path.to_path_buf());
    Some(lyrics)
}

/// Load explicitly saved unsynced plain lyrics for a local audio file.
pub fn load_cached_plain_lyrics_for_audio(audio_path: &Path) -> Option<Lyrics> {
    load_plain_lyrics_cache_file(&plain_lyrics_cache_path_for_audio(audio_path))
}

/// Load explicitly saved unsynced plain lyrics for a query-keyed (stream/CUE)
/// track.
pub fn load_cached_plain_lyrics_for_query(title: &str, artist: &str) -> Option<Lyrics> {
    load_plain_lyrics_cache_file(&plain_lyrics_cache_path_for_query(title, artist))
}

fn load_synced_lyrics_cache_file(path: &Path) -> Option<Lyrics> {
    let bytes = std::fs::read(path).ok()?;
    let raw = decode_lyrics_bytes(&bytes);
    let mut lyrics = parse_lrc(&raw, LyricsSource::SidecarFile)?;
    if !lyrics.synced {
        return None;
    }
    lyrics.source_path = Some(path.to_path_buf());
    Some(lyrics)
}

/// Load cached synchronized lyrics for a query-keyed (stream/CUE) track from
/// explicit cache directories, falling back to explicitly saved unsynced plain
/// lyrics. Synchronized cache entries take precedence over plain-text entries.
pub fn load_cached_lyrics_for_query_in(
    cache_dir: &Path,
    plain_cache_dir: &Path,
    title: &str,
    artist: &str,
) -> Option<Lyrics> {
    load_synced_lyrics_cache_file(&lyrics_cache_path_for_query_in(cache_dir, title, artist))
        .or_else(|| {
            load_plain_lyrics_cache_file(&plain_lyrics_cache_path_for_query_in(
                plain_cache_dir,
                title,
                artist,
            ))
        })
}

/// Load cached synchronized or saved plain lyrics for a non-local/stream/CUE
/// track keyed by title and artist. Synchronized cache entries take precedence
/// over plain-text entries.
pub fn load_cached_lyrics_for_query(title: &str, artist: &str) -> Option<Lyrics> {
    load_cached_lyrics_for_query_in(
        &lyrics_cache_dir(),
        &plain_lyrics_cache_dir(),
        title,
        artist,
    )
}

/// Persist unsynced plain-text lyrics in
/// `$XDG_DATA_HOME/lumina-player/lyrics-cache/plain/` without touching `.lrc`
/// sidecars. Rejects empty or timestamped content.
pub fn save_plain_lyrics(
    audio_path: Option<&Path>,
    title: &str,
    artist: &str,
    raw_plain: &str,
) -> Result<PathBuf, CoreError> {
    save_plain_lyrics_in(
        &plain_lyrics_cache_dir(),
        audio_path,
        title,
        artist,
        raw_plain,
    )
}

/// Remove saved unsynced plain lyrics for a track. Returns `true` when a cache
/// file existed and was deleted.
pub fn clear_plain_lyrics(
    audio_path: Option<&Path>,
    title: &str,
    artist: &str,
) -> Result<bool, CoreError> {
    clear_plain_lyrics_in(&plain_lyrics_cache_dir(), audio_path, title, artist)
}

fn validate_savable_lrc(raw_lrc: &str) -> Result<(), CoreError> {
    match parse_lrc(raw_lrc, LyricsSource::SidecarFile) {
        Some(lyrics) if lyrics.synced => Ok(()),
        Some(_) => Err(CoreError::InvalidInput(
            "online lyrics have no timestamps and cannot be saved as LRC".to_string(),
        )),
        None => Err(CoreError::InvalidInput(
            "fetched lyrics could not be parsed as LRC".to_string(),
        )),
    }
}

fn save_fetched_lyrics_in(
    cache_dir: &Path,
    audio_path: Option<&Path>,
    title: &str,
    artist: &str,
    raw_lrc: &str,
) -> Result<PathBuf, CoreError> {
    validate_savable_lrc(raw_lrc)?;
    if let Some(audio_path) = audio_path {
        let parent = audio_path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty() && parent.is_dir());
        if let (Some(parent), Some(stem)) = (
            parent,
            audio_path.file_stem().filter(|stem| !stem.is_empty()),
        ) {
            // Never overwrite an existing local sidecar LRC (any case variant);
            // fall back to the cache so the user's local lyrics stay intact.
            // Publishing uses exclusive no-clobber semantics so a sidecar
            // created concurrently after discovery is never replaced.
            if discover_sidecar_lrc(audio_path).is_none() {
                let sidecar = parent.join(format!("{}.lrc", stem.to_string_lossy()));
                match write_atomic_no_clobber(&sidecar, raw_lrc.as_bytes()) {
                    Ok(true) => return Ok(sidecar),
                    Ok(false) => {}
                    Err(err) => tracing::debug!(
                        %err,
                        path = %sidecar.display(),
                        "failed to publish lyric sidecar; falling back to cache"
                    ),
                }
            }
        }
    }
    let cache_path = match audio_path {
        Some(path) => cache_path_for_audio_in(cache_dir, path),
        None => lyrics_cache_path_for_query_in(cache_dir, title, artist),
    };
    write_atomic(&cache_path, raw_lrc.as_bytes())?;
    Ok(cache_path)
}

/// Save fetched LRC text beside the audio file (`<stem>.lrc`) when no local
/// sidecar exists, otherwise falling back to
/// `$XDG_DATA_HOME/lumina-player/lyrics-cache/`.
pub fn save_fetched_lyrics(
    audio_path: Option<&Path>,
    title: &str,
    artist: &str,
    raw_lrc: &str,
) -> Result<PathBuf, CoreError> {
    save_fetched_lyrics_in(&lyrics_cache_dir(), audio_path, title, artist, raw_lrc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_encoded_get_and_search_urls() {
        let get = build_lrclib_get_url("My Song", "A & B", Some("Album"), Some(123.6));
        assert!(get.starts_with("https://lrclib.net/api/get?"));
        assert!(get.contains("track_name=My%20Song"));
        assert!(get.contains("artist_name=A%20%26%20B"));
        assert!(get.contains("album_name=Album"));
        assert!(get.contains("duration=124"));
        let search = build_lrclib_search_url("你好", "歌手", None, None);
        assert!(search.starts_with("https://lrclib.net/api/search?"));
        assert!(search.contains("track_name=%E4%BD%A0%E5%A5%BD"));
        assert!(search.contains("artist_name=%E6%AD%8C%E6%89%8B"));
    }

    const PLAIN_FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/lrclib_plain_only.json"
    ));
    const SEARCH_SYNCED_FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/lrclib_search_synced.json"
    ));
    const SYNCED_FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/lrclib_synced.json"
    ));

    #[test]
    fn user_agent_uses_crate_version() {
        assert_eq!(
            LRCLIB_USER_AGENT,
            format!(
                "Lumina Player/{} (https://github.com/ethanffu/lumina-player)",
                env!("CARGO_PKG_VERSION")
            )
        );
    }

    #[test]
    fn parses_lrclib_get_response_and_prefers_synced_lyrics() {
        let body = r#"{
            "id": 42,
            "trackName": "Example",
            "artistName": "Artist",
            "albumName": "Album",
            "duration": 215.0,
            "instrumental": false,
            "plainLyrics": "plain line",
            "syncedLyrics": "[00:01.00]synced line"
        }"#;
        let track = parse_lrclib_track_response(body).expect("parsed track");
        assert_eq!(track.id, Some(42));
        assert_eq!(track.track_name, "Example");
        assert_eq!(track.artist_name, "Artist");
        assert_eq!(track.album_name.as_deref(), Some("Album"));
        assert_eq!(track.best_lyrics(), Some("[00:01.00]synced line"));
        let fetched = FetchedLyrics {
            track,
            raw_lrc: "[00:01.00]synced line".into(),
            from_search: false,
            is_synced: true,
        };
        let lyrics = fetched.to_lyrics().unwrap();
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines[0].text, "synced line");
        assert!(parse_lrclib_track_response(r#"{"code":404}"#).is_none());
        assert!(parse_lrclib_track_response("not json").is_none());
    }

    #[test]
    fn parses_search_response_prefers_synced_and_closest_duration() {
        let body = r#"[
            {"id":1,"trackName":"Song","artistName":"Artist","duration":200.0,"syncedLyrics":null,"plainLyrics":"plain"},
            {"id":2,"trackName":"Song","artistName":"Artist","duration":121.0,"syncedLyrics":"[00:01.00]wrong","plainLyrics":null},
            {"id":3,"trackName":"Song","artistName":"Artist","duration":120.0,"syncedLyrics":"[00:01.00]right","plainLyrics":null},
            {"id":4,"trackName":"Song","artistName":"Artist","duration":120.0,"instrumental":true,"syncedLyrics":null,"plainLyrics":"♪"}
        ]"#;
        let track = parse_lrclib_search_response(body, Some(120.0)).unwrap();
        assert_eq!(track.id, Some(3));
        assert_eq!(track.best_lyrics(), Some("[00:01.00]right"));

        let plain = r#"[{"id":5,"trackName":"Song","artistName":"Artist","duration":120.0,"plainLyrics":"only plain","syncedLyrics":null}]"#;
        assert_eq!(
            parse_lrclib_search_response(plain, Some(120.0))
                .unwrap()
                .best_lyrics(),
            Some("only plain")
        );
        assert!(parse_lrclib_search_response("[]", None).is_none());
    }

    #[test]
    fn saves_fetched_lyrics_beside_audio_and_uses_cache_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("track.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let saved = save_fetched_lyrics(Some(&audio), "Track", "Artist", "[00:01.00]line").unwrap();
        assert_eq!(saved, dir.path().join("track.lrc"));
        assert_eq!(std::fs::read_to_string(&saved).unwrap(), "[00:01.00]line");

        // Missing/invalid audio path falls back to the lyrics cache dir.
        let cache_dir = dir.path().join("lyrics-cache");
        let missing = dir.path().join("missing").join("song.flac");
        let cached = save_fetched_lyrics_in(
            &cache_dir,
            Some(&missing),
            "Song",
            "Artist",
            "[00:02.00]cached",
        )
        .unwrap();
        assert!(cached.starts_with(&cache_dir));
        assert_eq!(
            std::fs::read_to_string(&cached).unwrap(),
            "[00:02.00]cached"
        );
        let query = save_fetched_lyrics_in(
            &cache_dir,
            None,
            "Stream Title",
            "Stream Artist",
            "[00:03.00]stream",
        )
        .unwrap();
        assert!(query.starts_with(&cache_dir));
        assert!(query.to_string_lossy().contains("Stream_Title"));
    }

    #[test]
    fn fetched_lyrics_never_overwrite_existing_local_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("track.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let local = dir.path().join("TRACK.LRC");
        let local_text = "[00:01.00]my local line\n";
        std::fs::write(&local, local_text).unwrap();
        let cache_dir = dir.path().join("lyrics-cache");

        let saved = save_fetched_lyrics_in(
            &cache_dir,
            Some(&audio),
            "Track",
            "Artist",
            "[00:02.00]fetched line",
        )
        .unwrap();
        assert_eq!(std::fs::read_to_string(&local).unwrap(), local_text);
        assert_ne!(saved, dir.path().join("track.lrc"));
        assert!(saved.starts_with(&cache_dir));
        assert_eq!(
            std::fs::read_to_string(&saved).unwrap(),
            "[00:02.00]fetched line"
        );
    }

    #[test]
    fn plain_only_lrclib_results_are_rejected_without_leaving_bad_lrc_files() {
        let plain_track: LrclibTrack = serde_json::from_str(
            r#"{"trackName":"Song","artistName":"Artist","plainLyrics":"just plain text","syncedLyrics":null}"#,
        )
        .unwrap();
        assert!(!plain_track.has_synced_lyrics());
        let err = lyrics_for_fetch(&plain_track, false).unwrap_err();
        assert!(
            err.contains("without timestamps"),
            "unexpected error: {err}"
        );
        assert_eq!(
            lyrics_for_fetch(&plain_track, true).unwrap(),
            ("just plain text", false)
        );

        let synced_track: LrclibTrack = serde_json::from_str(
            r#"{"trackName":"Song","artistName":"Artist","plainLyrics":"plain","syncedLyrics":"[00:01.00]line"}"#,
        )
        .unwrap();
        assert_eq!(
            lyrics_for_fetch(&synced_track, false).unwrap(),
            ("[00:01.00]line", true)
        );

        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("track.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let cache_dir = dir.path().join("lyrics-cache");
        let sidecar = dir.path().join("track.lrc");
        let result = save_fetched_lyrics_in(
            &cache_dir,
            Some(&audio),
            "Song",
            "Artist",
            "just plain text\nsecond line",
        );
        let err = result.expect_err("unsynced text must not be saved as LRC");
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert!(
            !sidecar.exists(),
            "plain lyrics must not create a sidecar .lrc"
        );
        assert!(
            !cache_dir.join("track.lrc").exists(),
            "plain lyrics must not fall back to a cache .lrc"
        );
        assert!(save_fetched_lyrics_in(&cache_dir, Some(&audio), "Song", "Artist", "").is_err());
        assert!(!sidecar.exists());
    }

    #[test]
    fn offline_plain_fixture_falls_back_to_unsynced_lyrics() {
        let mut requests = Vec::new();
        let fetched = fetch_lrclib_lyrics_with(
            "Offline Song",
            "Fixture Artist",
            Some("Fixture Album"),
            Some(180.0),
            true,
            |url| {
                requests.push(url.to_string());
                if url.contains("/get?") {
                    Ok((200, PLAIN_FIXTURE.to_string()))
                } else {
                    Ok((200, "[]".to_string()))
                }
            },
        )
        .expect("plain fallback");
        assert_eq!(requests.len(), 2);
        assert!(requests[0].contains("/get?"));
        assert!(requests[1].contains("/search?"));
        assert!(!fetched.is_synced);
        assert!(!fetched.from_search);
        assert_eq!(fetched.track.id, Some(9001));
        assert_eq!(
            fetched.raw_lrc,
            "First plain line\nSecond plain line\n[Chorus]"
        );

        let lyrics = fetched.to_lyrics().expect("parsed plain lyrics");
        assert!(!lyrics.synced);
        assert_eq!(lyrics.lines.len(), 3);
        assert_eq!(lyrics.lines[0].text, "First plain line");
        assert_eq!(lyrics.lines[2].text, "[Chorus]");
        assert_eq!(lyrics.active_index(30.0), None);
    }

    #[test]
    fn offline_plain_fallback_is_optional_and_synced_search_wins() {
        let err = fetch_lrclib_lyrics_with(
            "Offline Song",
            "Fixture Artist",
            None,
            Some(180.0),
            false,
            |url| {
                if url.contains("/get?") {
                    Ok((200, PLAIN_FIXTURE.to_string()))
                } else {
                    Ok((200, "[]".to_string()))
                }
            },
        )
        .unwrap_err();
        assert!(
            err.contains("without timestamps"),
            "unexpected error: {err}"
        );

        let fetched = fetch_lrclib_lyrics_with(
            "Offline Song",
            "Fixture Artist",
            None,
            Some(180.0),
            true,
            |url| {
                if url.contains("/get?") {
                    Ok((200, PLAIN_FIXTURE.to_string()))
                } else {
                    Ok((200, SEARCH_SYNCED_FIXTURE.to_string()))
                }
            },
        )
        .expect("synced search result");
        assert!(fetched.is_synced);
        assert!(fetched.from_search);
        let lyrics = fetched.to_lyrics().expect("parsed synced lyrics");
        assert!(lyrics.synced);
        assert_eq!(lyrics.active_index(10.0), Some(0));
        assert_eq!(lyrics.active_index(95.0), None);
        assert_eq!(lyrics.active_index(120.0), Some(2));
    }

    #[test]
    fn offline_synced_fixture_parses_without_search_fallback() {
        let mut requests = Vec::new();
        let fetched =
            fetch_lrclib_lyrics_with("Offline Song", "Fixture Artist", None, None, true, |url| {
                requests.push(url.to_string());
                Ok((200, SYNCED_FIXTURE.to_string()))
            })
            .expect("synced fixture");
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains("/get?"));
        assert!(fetched.is_synced);
        assert!(!fetched.from_search);
        let lyrics = fetched.to_lyrics().expect("parsed synced lyrics");
        assert!(lyrics.synced);
        assert_eq!(lyrics.lines.len(), 3);
        assert_eq!(lyrics.active_index(10.0), Some(0));
        assert_eq!(lyrics.active_index(95.0), None);
        assert_eq!(lyrics.active_index(120.0), Some(2));
    }

    #[test]
    fn offline_plain_fallback_preserves_existing_synced_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("track.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let sidecar = dir.path().join("track.lrc");
        let local_text = "[00:01.00]Local synced line\n";
        std::fs::write(&sidecar, local_text).unwrap();
        let existing = crate::lyrics::load_lyrics_for_audio(&audio, None).expect("local lyrics");
        assert!(existing.synced);
        assert_eq!(existing.lines[0].text, "Local synced line");

        let fetched = fetch_lrclib_lyrics_with(
            "Offline Song",
            "Fixture Artist",
            None,
            Some(180.0),
            true,
            |url| {
                if url.contains("/get?") {
                    Ok((200, PLAIN_FIXTURE.to_string()))
                } else {
                    Ok((200, "[]".to_string()))
                }
            },
        )
        .expect("plain fallback");
        assert!(!fetched.is_synced);
        let plain = fetched.to_lyrics().expect("parsed plain lyrics");
        assert!(!plain.synced);

        let cache_dir = dir.path().join("lyrics-cache");
        let result = save_fetched_lyrics_in(
            &cache_dir,
            Some(&audio),
            &fetched.track.track_name,
            &fetched.track.artist_name,
            &fetched.raw_lrc,
        );
        assert!(matches!(result, Err(CoreError::InvalidInput(_))));
        assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), local_text);
        let after =
            crate::lyrics::load_lyrics_for_audio(&audio, None).expect("sidecar still loads");
        assert!(after.synced);
        assert_eq!(after.lines[0].text, "Local synced line");
        assert_eq!(after.source_path, Some(sidecar));
    }

    #[test]
    fn plain_lyrics_cache_round_trip_and_isolation_from_lrc_sidecars() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("track.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let plain_dir = dir.path().join("lyrics-cache").join("plain");

        let saved = save_plain_lyrics_in(
            &plain_dir,
            Some(&audio),
            "Track",
            "Artist",
            "  First line\nSecond line\n",
        )
        .unwrap();
        assert!(saved.starts_with(&plain_dir));
        assert_eq!(saved.extension().and_then(|ext| ext.to_str()), Some("txt"));
        assert!(
            !is_plain_lyrics_cache_path(&saved),
            "arbitrary directories ending in lyrics-cache/plain are not the real cache"
        );
        assert!(
            !dir.path().join("track.lrc").exists(),
            "plain lyrics must never create a sidecar .lrc"
        );
        let lrc_files: Vec<_> = std::fs::read_dir(dir.path().join("lyrics-cache"))
            .unwrap()
            .flatten()
            .filter(|entry| entry.path().extension().is_some_and(|ext| ext == "lrc"))
            .collect();
        assert!(lrc_files.is_empty());
        assert_eq!(
            std::fs::read_to_string(&saved).unwrap(),
            "First line\nSecond line"
        );

        let loaded = load_plain_lyrics_cache_file(&saved).expect("saved plain lyrics load");
        assert!(!loaded.synced);
        assert_eq!(loaded.source_path.as_deref(), Some(saved.as_path()));
        let texts: Vec<&str> = loaded.lines.iter().map(|line| line.text.as_str()).collect();
        assert_eq!(texts, vec!["First line", "Second line"]);

        let sidecar = dir.path().join("track.lrc");
        let local_text = "[00:01.00]Local synced line\n";
        std::fs::write(&sidecar, local_text).unwrap();
        assert!(!is_plain_lyrics_cache_path(&sidecar));

        assert!(clear_plain_lyrics_in(&plain_dir, Some(&audio), "Track", "Artist").unwrap());
        assert!(!saved.exists());
        assert!(!clear_plain_lyrics_in(&plain_dir, Some(&audio), "Track", "Artist").unwrap());
        assert_eq!(std::fs::read_to_string(&sidecar).unwrap(), local_text);
    }

    #[test]
    fn plain_lyrics_cache_path_only_matches_actual_cache_dir() {
        let actual_dir = plain_lyrics_cache_dir();
        assert!(is_plain_lyrics_cache_path(
            &actual_dir.join("track-0123456789abcdef.txt")
        ));
        assert!(is_plain_lyrics_cache_path(
            &actual_dir.join("track-0123456789abcdef.TXT")
        ));
        assert!(!is_plain_lyrics_cache_path(
            &actual_dir.join("track-0123456789abcdef.lrc")
        ));
        assert!(!is_plain_lyrics_cache_path(
            &actual_dir.join("nested").join("track.txt")
        ));
        assert!(!is_plain_lyrics_cache_path(&actual_dir));

        let decoy = tempfile::tempdir().unwrap();
        let fake = decoy
            .path()
            .join("lyrics-cache")
            .join("plain")
            .join("track.txt");
        assert!(!is_plain_lyrics_cache_path(&fake));
    }

    #[test]
    fn concurrent_fetched_lyric_saves_never_clobber_sidecar() {
        let dir = tempfile::tempdir().unwrap();
        let audio = dir.path().join("track.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let cache_dir = dir.path().join("lyrics-cache");
        let sidecar = dir.path().join("track.lrc");
        let mut handles = Vec::new();
        for index in 0..8 {
            let cache_dir = cache_dir.clone();
            let audio = audio.clone();
            handles.push(std::thread::spawn(move || {
                let content = format!("[00:0{index}.00]line {index}\n");
                let saved =
                    save_fetched_lyrics_in(&cache_dir, Some(&audio), "Track", "Artist", &content)
                        .unwrap();
                (saved, content)
            }));
        }
        let results: Vec<(PathBuf, String)> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        let sidecar_winners: Vec<&(PathBuf, String)> = results
            .iter()
            .filter(|(saved, _)| saved == &sidecar)
            .collect();
        assert_eq!(
            sidecar_winners.len(),
            1,
            "exactly one saver may publish the sidecar"
        );
        assert_eq!(
            std::fs::read_to_string(&sidecar).unwrap(),
            sidecar_winners[0].1
        );
        for (saved, content) in results.iter().filter(|(saved, _)| saved != &sidecar) {
            assert_eq!(saved, &cache_dir.join(saved.file_name().unwrap()));
            assert!(saved.starts_with(&cache_dir));
            assert!(!content.is_empty());
        }
        let leftovers: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "{leftovers:?}");
    }

    #[test]
    fn plain_lyrics_cache_query_keys_and_invalid_content() {
        let dir = tempfile::tempdir().unwrap();
        let plain_dir = dir.path().join("lyrics-cache").join("plain");
        let first =
            save_plain_lyrics_in(&plain_dir, None, "cue:first", "", "First\nSecond").unwrap();
        let second = save_plain_lyrics_in(&plain_dir, None, "cue:second", "", "Other").unwrap();
        assert_ne!(first, second);
        assert!(!is_plain_lyrics_cache_path(&first));
        assert!(load_plain_lyrics_cache_file(&first).is_some());
        assert!(clear_plain_lyrics_in(&plain_dir, None, "cue:first", "").unwrap());
        assert!(!first.exists());
        assert!(second.exists());

        let audio = dir.path().join("song.flac");
        std::fs::write(&audio, b"audio").unwrap();
        let err = save_plain_lyrics_in(
            &plain_dir,
            Some(&audio),
            "Song",
            "Artist",
            "[00:01.00]Timestamped line",
        )
        .expect_err("timestamped text must not be saved as plain lyrics");
        assert!(matches!(err, CoreError::InvalidInput(_)));
        let err = save_plain_lyrics_in(&plain_dir, Some(&audio), "Song", "Artist", "   \n")
            .expect_err("empty plain lyrics must be rejected");
        assert!(matches!(err, CoreError::InvalidInput(_)));
        assert!(!dir.path().join("song.lrc").exists());
        assert!(!dir.path().join("lyrics-cache").join("song.lrc").exists());

        let corrupt = plain_dir.join("timestamped.txt");
        std::fs::write(&corrupt, "[00:01.00]Stray synced line").unwrap();
        assert!(load_plain_lyrics_cache_file(&corrupt).is_none());
    }

    #[test]
    fn query_cache_loader_prefers_synced_and_falls_back_to_plain() {
        let dir = tempfile::tempdir().unwrap();
        let cache_dir = dir.path().join("lyrics-cache");
        let plain_dir = cache_dir.join("plain");
        let title = "Stream Title";
        let artist = "Stream Artist";

        let plain_path =
            save_plain_lyrics_in(&plain_dir, None, title, artist, "Plain line").unwrap();
        let loaded = load_cached_lyrics_for_query_in(&cache_dir, &plain_dir, title, artist)
            .expect("plain query cache loads");
        assert!(!loaded.synced);
        assert_eq!(loaded.lines[0].text, "Plain line");
        assert_eq!(loaded.source_path.as_deref(), Some(plain_path.as_path()));

        let synced_path =
            save_fetched_lyrics_in(&cache_dir, None, title, artist, "[00:02.00]Synced line")
                .unwrap();
        let loaded = load_cached_lyrics_for_query_in(&cache_dir, &plain_dir, title, artist)
            .expect("synced query cache wins");
        assert!(loaded.synced);
        assert_eq!(loaded.lines[0].text, "Synced line");
        assert_eq!(loaded.source_path.as_deref(), Some(synced_path.as_path()));

        // A malformed/unsynced `.lrc` cache entry must not shadow the saved
        // plain lyrics fallback.
        std::fs::write(&synced_path, "Stray plain text").unwrap();
        let loaded = load_cached_lyrics_for_query_in(&cache_dir, &plain_dir, title, artist)
            .expect("plain fallback still loads");
        assert!(!loaded.synced);
        assert_eq!(loaded.lines[0].text, "Plain line");
    }
}
