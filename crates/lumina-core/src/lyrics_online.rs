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
use crate::lyrics::{Lyrics, LyricsSource, discover_sidecar_lrc, parse_lrc, write_atomic};

/// Base URL for the LRCLIB API.
pub const LRCLIB_API_BASE: &str = "https://lrclib.net/api";
/// Overall bounded HTTP timeout for LRCLIB requests.
pub const LRCLIB_TIMEOUT_SECS: u64 = 8;
/// Bounded connection timeout for LRCLIB requests.
pub const LRCLIB_CONNECT_TIMEOUT_SECS: u64 = 4;
/// Maximum accepted LRCLIB response body size (bytes).
pub const LRCLIB_MAX_BODY_BYTES: u64 = 2 * 1024 * 1024;
/// User-Agent sent to LRCLIB as requested by their API guidelines.
pub const LRCLIB_USER_AGENT: &str =
    "Lumina Player/0.1.0 (https://github.com/lumina-player/lumina-player)";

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
        self.synced_lyrics
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .or_else(|| {
                self.plain_lyrics
                    .as_deref()
                    .map(str::trim)
                    .filter(|text| !text.is_empty())
            })
    }

    /// Return synchronized (timestamped) LRC text only, if present.
    pub fn best_synced_lyrics(&self) -> Option<&str> {
        self.synced_lyrics
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
    }

    /// True when the returned lyrics contain LRC timestamps.
    pub fn has_synced_lyrics(&self) -> bool {
        self.best_synced_lyrics().is_some()
    }
}

fn synced_lyrics_for_fetch(track: &LrclibTrack) -> Result<&str, String> {
    track
        .best_synced_lyrics()
        .ok_or_else(|| "LRCLIB returned only plain lyrics without timestamps".to_string())
}

/// Result of a successful online lyrics lookup.
#[derive(Debug, Clone, PartialEq)]
pub struct FetchedLyrics {
    pub track: LrclibTrack,
    pub raw_lrc: String,
    pub from_search: bool,
}

impl FetchedLyrics {
    /// Parse the fetched text into [`Lyrics`].
    pub fn to_lyrics(&self) -> Option<Lyrics> {
        parse_lrc(&self.raw_lrc, LyricsSource::SidecarFile)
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

/// Look up lyrics on LRCLIB. Tries `/api/get` first and falls back to
/// `/api/search`. Intended to be called from a background executor.
pub fn fetch_lrclib_lyrics(
    track_name: &str,
    artist_name: &str,
    album_name: Option<&str>,
    duration_secs: Option<f64>,
) -> Result<FetchedLyrics, String> {
    let track_name = track_name.trim();
    let artist_name = artist_name.trim();
    if track_name.is_empty() && artist_name.is_empty() {
        return Err("track title and artist are required for online lyrics".to_string());
    }
    let agent = build_lrclib_agent();
    let mut last_error = String::new();
    if !track_name.is_empty() {
        let url = build_lrclib_get_url(track_name, artist_name, album_name, duration_secs);
        match http_get(&agent, &url) {
            Ok((200, body)) => {
                if let Some(track) = parse_lrclib_track_response(&body) {
                    match synced_lyrics_for_fetch(&track) {
                        Ok(raw_lrc) => {
                            return Ok(FetchedLyrics {
                                raw_lrc: raw_lrc.to_string(),
                                track,
                                from_search: false,
                            });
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
    match http_get(&agent, &url) {
        Ok((200, body)) => {
            if let Some(track) = parse_lrclib_search_response(&body, duration_secs) {
                match synced_lyrics_for_fetch(&track) {
                    Ok(raw_lrc) => {
                        return Ok(FetchedLyrics {
                            raw_lrc: raw_lrc.to_string(),
                            track,
                            from_search: true,
                        });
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
    Err(if last_error.is_empty() {
        "online lyrics not found".to_string()
    } else {
        last_error
    })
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

fn cache_path_for_audio_in(dir: &Path, audio_path: &Path) -> PathBuf {
    let absolute = std::fs::canonicalize(audio_path).unwrap_or_else(|_| audio_path.to_path_buf());
    let key = absolute.to_string_lossy();
    let hash = fnv1a64(key.as_bytes());
    let stem = audio_path
        .file_stem()
        .map(|stem| sanitize_cache_stem(&stem.to_string_lossy()))
        .unwrap_or_else(|| "lyrics".to_string());
    dir.join(format!("{stem}-{hash:016x}.lrc"))
}

fn cache_path_for_query_in(dir: &Path, title: &str, artist: &str) -> PathBuf {
    let key = format!(
        "{}\0{}",
        title.trim().to_lowercase(),
        artist.trim().to_lowercase()
    );
    let hash = fnv1a64(key.as_bytes());
    let stem = sanitize_cache_stem(title);
    dir.join(format!("{stem}-{hash:016x}.lrc"))
}

/// Deterministic cache path for a local audio file.
pub fn lyrics_cache_path_for_audio(audio_path: &Path) -> PathBuf {
    cache_path_for_audio_in(&lyrics_cache_dir(), audio_path)
}

/// Deterministic cache path for a non-local/stream track keyed by title and
/// artist.
pub fn lyrics_cache_path_for_query(title: &str, artist: &str) -> PathBuf {
    cache_path_for_query_in(&lyrics_cache_dir(), title, artist)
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
            let has_local_sidecar = discover_sidecar_lrc(audio_path).is_some();
            if !has_local_sidecar {
                let sidecar = parent.join(format!("{}.lrc", stem.to_string_lossy()));
                if write_atomic(&sidecar, raw_lrc.as_bytes()).is_ok() {
                    return Ok(sidecar);
                }
            }
        }
    }
    let cache_path = match audio_path {
        Some(path) => cache_path_for_audio_in(cache_dir, path),
        None => cache_path_for_query_in(cache_dir, title, artist),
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
        };
        assert_eq!(fetched.to_lyrics().unwrap().lines[0].text, "synced line");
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
        let err = synced_lyrics_for_fetch(&plain_track).unwrap_err();
        assert!(
            err.contains("without timestamps"),
            "unexpected error: {err}"
        );

        let synced_track: LrclibTrack = serde_json::from_str(
            r#"{"trackName":"Song","artistName":"Artist","plainLyrics":"plain","syncedLyrics":"[00:01.00]line"}"#,
        )
        .unwrap();
        assert_eq!(
            synced_lyrics_for_fetch(&synced_track).unwrap(),
            "[00:01.00]line"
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
}
