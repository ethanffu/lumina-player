//! Online subtitle search and download via the OpenSubtitles REST API v1.
//!
//! Network calls use blocking `ureq` inside a bounded-timeout agent and are
//! intended to run on a background executor from the UI. API keys are sent
//! only in request headers and are never logged.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde_json::Value;

use crate::backend::CoreError;

/// Base URL for the OpenSubtitles REST API v1.
pub const OPENSUBTITLES_API_BASE: &str = "https://api.opensubtitles.com/api/v1";
/// User-Agent sent with every OpenSubtitles request.
pub const OPENSUBTITLES_USER_AGENT: &str = concat!("Lumina Player/", env!("CARGO_PKG_VERSION"));
/// Timeout for connecting / TLS handshakes.
pub const OPENSUBTITLES_CONNECT_TIMEOUT_SECS: u64 = 10;
/// Total timeout for one HTTP request (including reading the response body).
pub const OPENSUBTITLES_REQUEST_TIMEOUT_SECS: u64 = 30;
/// Maximum accepted JSON response size.
const JSON_BODY_LIMIT: u64 = 4 * 1024 * 1024;
/// Maximum accepted subtitle download size.
const DOWNLOAD_BODY_LIMIT: u64 = 32 * 1024 * 1024;

/// Search query parameters for OpenSubtitles `/subtitles`.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SubtitleSearchRequest {
    pub query: Option<String>,
    pub languages: Option<String>,
    pub movie_hash: Option<String>,
    pub movie_size: Option<u64>,
    pub year: Option<u16>,
}

impl SubtitleSearchRequest {
    /// Build a filename search request.
    pub fn from_query(query: impl Into<String>) -> Self {
        let query = query.into().trim().to_string();
        Self {
            query: (!query.is_empty()).then_some(query),
            ..Self::default()
        }
    }

    /// Build a request preferring the standard OpenSubtitles movie hash for a
    /// local file, falling back to the filename stem when hashing is not
    /// possible.
    pub fn for_media_path(path: &Path, languages: Option<String>) -> Self {
        let mut request = Self {
            languages,
            ..Self::default()
        };
        if path.is_file()
            && let Ok(hash) = compute_opensubtitles_hash(path)
        {
            request.movie_hash = Some(hash);
            request.movie_size = std::fs::metadata(path).ok().map(|meta| meta.len());
        }
        if request.movie_hash.is_none() {
            let fallback = filename_search_query(path);
            if !fallback.is_empty() {
                request.query = Some(fallback);
            }
        }
        request
    }
}

/// One search result row returned by OpenSubtitles.
#[derive(Debug, Clone, PartialEq)]
pub struct OpenSubtitlesResult {
    pub id: String,
    pub file_id: i64,
    pub file_name: String,
    pub language: String,
    pub rating: Option<f64>,
    pub download_count: u64,
    pub release: Option<String>,
}

/// Parsed `/download` response containing the temporary subtitle link.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenSubtitlesDownload {
    pub link: String,
    pub file_name: String,
    pub remaining: Option<u64>,
}

/// Standard OpenSubtitles 64-bit movie hash.
///
/// Sums the file size and the little-endian 64-bit words of the first and last
/// 64 KiB of the file, modulo 2^64, formatted as 16 lowercase hex digits.
pub fn compute_opensubtitles_hash(path: &Path) -> Result<String, CoreError> {
    const CHUNK_SIZE: usize = 65_536;
    let mut file = std::fs::File::open(path)?;
    let file_size = file.metadata()?.len();
    let mut hash = file_size;

    let mut hash_region = |offset: u64, length: usize| -> Result<(), CoreError> {
        if length == 0 {
            return Ok(());
        }
        file.seek(SeekFrom::Start(offset))?;
        let mut buffer = vec![0u8; length];
        file.read_exact(&mut buffer)?;
        for chunk in buffer.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            hash = hash.wrapping_add(u64::from_le_bytes(word));
        }
        Ok(())
    };

    let first_len = file_size.min(CHUNK_SIZE as u64) as usize;
    hash_region(0, first_len)?;
    let last_len = file_size.min(CHUNK_SIZE as u64) as usize;
    hash_region(file_size.saturating_sub(CHUNK_SIZE as u64), last_len)?;
    Ok(format!("{hash:016x}"))
}

/// Convert a media filename into a filename search fallback query.
pub fn filename_search_query(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let cleaned = stem.replace(['.', '_'], " ");
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn json_string(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => {
            let trimmed = text.trim();
            (!trimmed.is_empty()).then(|| trimmed.to_string())
        }
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    }
}

fn json_u64(value: Option<&Value>) -> Option<u64> {
    match value? {
        Value::Number(number) => number
            .as_u64()
            .or_else(|| number.as_f64().filter(|v| *v >= 0.0).map(|v| v as u64)),
        Value::String(text) => text.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn json_i64(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|v| v as i64)),
        Value::String(text) => text.trim().parse::<i64>().ok(),
        _ => None,
    }
}

fn json_f64(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse::<f64>().ok(),
        _ => None,
    }
}

/// Parse an OpenSubtitles `/subtitles` JSON response.
pub fn parse_subtitle_search_response(body: &str) -> Result<Vec<OpenSubtitlesResult>, CoreError> {
    let value: Value = serde_json::from_str(body)
        .map_err(|err| CoreError::Backend(format!("invalid OpenSubtitles response: {err}")))?;
    let data = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| CoreError::Backend("OpenSubtitles response has no data array".into()))?;
    let mut results = Vec::new();
    for item in data {
        let Some(attributes) = item.get("attributes") else {
            continue;
        };
        let files = attributes.get("files").and_then(Value::as_array);
        let first_file = files.and_then(|files| files.first());
        let Some(file_id) = json_i64(first_file.and_then(|file| file.get("file_id"))) else {
            continue;
        };
        if file_id <= 0 {
            continue;
        }
        let id = json_string(item.get("id")).unwrap_or_default();
        let release = json_string(attributes.get("release"));
        let file_name = json_string(first_file.and_then(|file| file.get("file_name")))
            .or_else(|| release.clone())
            .or_else(|| {
                json_string(
                    attributes
                        .get("feature_details")
                        .and_then(|details| details.get("title")),
                )
            })
            .unwrap_or_else(|| format!("subtitle-{file_id}.srt"));
        let language = json_string(attributes.get("language"))
            .unwrap_or_else(|| "unknown".to_string())
            .to_ascii_lowercase();
        let rating = json_f64(
            attributes
                .get("ratings")
                .or_else(|| attributes.get("rating")),
        );
        let download_count = json_u64(attributes.get("download_count")).unwrap_or_default();
        results.push(OpenSubtitlesResult {
            id,
            file_id,
            file_name,
            language,
            rating,
            download_count,
            release,
        });
    }
    Ok(results)
}

/// Parse an OpenSubtitles `/download` JSON response.
pub fn parse_download_response(body: &str) -> Result<OpenSubtitlesDownload, CoreError> {
    let value: Value = serde_json::from_str(body).map_err(|err| {
        CoreError::Backend(format!("invalid OpenSubtitles download response: {err}"))
    })?;
    let link = json_string(value.get("link"))
        .ok_or_else(|| CoreError::Backend("OpenSubtitles download response has no link".into()))?;
    let file_name =
        json_string(value.get("file_name")).unwrap_or_else(|| "subtitle.srt".to_string());
    let remaining = json_u64(value.get("remaining"));
    Ok(OpenSubtitlesDownload {
        link,
        file_name,
        remaining,
    })
}

/// Directory where downloaded subtitles are stored: the video's folder when
/// available, otherwise `$XDG_DATA_HOME/lumina-player/subtitles/`.
pub fn subtitle_download_dir(media_path: Option<&Path>) -> PathBuf {
    if let Some(path) = media_path {
        let candidate = if path.is_dir() {
            Some(path)
        } else {
            path.parent()
        };
        if let Some(dir) = candidate.filter(|dir| !dir.as_os_str().is_empty() && dir.is_dir()) {
            return dir.to_path_buf();
        }
    }
    crate::config::data_dir().join("subtitles")
}

fn sanitize_download_name(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("subtitle.srt")
        .trim();
    let mut cleaned = String::new();
    for ch in base.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            cleaned.push('_');
        } else {
            cleaned.push(ch);
        }
    }
    let cleaned = cleaned.trim_matches(['.', ' ']);
    if cleaned.is_empty() {
        return "subtitle.srt".to_string();
    }
    let has_subtitle_ext = Path::new(cleaned)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "srt" | "vtt" | "ass" | "ssa" | "sub"
            )
        });
    if has_subtitle_ext {
        cleaned.to_string()
    } else {
        format!("{cleaned}.srt")
    }
}

fn unique_destination(dir: &Path, file_name: &str) -> PathBuf {
    let initial = dir.join(file_name);
    if !initial.exists() {
        return initial;
    }
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("subtitle");
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("srt");
    for suffix in 1..=9999u32 {
        let candidate = dir.join(format!("{stem}-{suffix}.{extension}"));
        if !candidate.exists() {
            return candidate;
        }
    }
    dir.join(format!("{stem}-{}.{extension}", std::process::id()))
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), CoreError> {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent)?;
    }
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "subtitle.srt".to_string());
    let temp = path.with_file_name(format!(".{file_name}.{}.tmp", std::process::id()));
    if let Err(err) = std::fs::write(&temp, bytes) {
        let _ = std::fs::remove_file(&temp);
        return Err(err.into());
    }
    if let Err(err) = std::fs::rename(&temp, path) {
        let _ = std::fs::remove_file(&temp);
        return Err(err.into());
    }
    Ok(())
}

/// Blocking OpenSubtitles REST API v1 client with bounded timeouts.
pub struct SubtitleSearchClient {
    api_key: String,
    base_url: String,
    agent: ureq::Agent,
}

impl std::fmt::Debug for SubtitleSearchClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SubtitleSearchClient")
            .field("api_key", &"<redacted>")
            .field("base_url", &self.base_url)
            .finish()
    }
}

impl SubtitleSearchClient {
    /// Create a client using the public OpenSubtitles REST endpoint.
    pub fn new(api_key: impl Into<String>) -> Self {
        Self::with_base_url(api_key, OPENSUBTITLES_API_BASE)
    }

    /// Create a client with an explicit base URL (used by tests/proxies).
    pub fn with_base_url(api_key: impl Into<String>, base_url: impl Into<String>) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(
                OPENSUBTITLES_REQUEST_TIMEOUT_SECS,
            )))
            .timeout_connect(Some(Duration::from_secs(
                OPENSUBTITLES_CONNECT_TIMEOUT_SECS,
            )))
            .build();
        Self {
            api_key: api_key.into().trim().to_string(),
            base_url: base_url.into(),
            agent: config.into(),
        }
    }

    fn require_api_key(&self) -> Result<&str, CoreError> {
        if self.api_key.is_empty() {
            Err(CoreError::Config(
                "OpenSubtitles API key is not configured".to_string(),
            ))
        } else {
            Ok(self.api_key.as_str())
        }
    }

    /// Search OpenSubtitles using explicit query parameters.
    pub fn search(
        &self,
        request: &SubtitleSearchRequest,
    ) -> Result<Vec<OpenSubtitlesResult>, CoreError> {
        let api_key = self.require_api_key()?;
        let url = format!("{}/subtitles", self.base_url.trim_end_matches('/'));
        let mut builder = self
            .agent
            .get(url)
            .header("Api-Key", api_key)
            .header("Accept", "application/json")
            .header("User-Agent", OPENSUBTITLES_USER_AGENT);
        if let Some(query) = request
            .query
            .as_deref()
            .map(str::trim)
            .filter(|query| !query.is_empty())
        {
            builder = builder.query("query", query);
        }
        if let Some(languages) = request
            .languages
            .as_deref()
            .map(str::trim)
            .filter(|languages| !languages.is_empty())
        {
            builder = builder.query("languages", languages);
        }
        if let Some(hash) = request
            .movie_hash
            .as_deref()
            .map(str::trim)
            .filter(|hash| !hash.is_empty())
        {
            builder = builder.query("moviehash", hash);
        }
        if let Some(size) = request.movie_size {
            builder = builder.query("moviebytesize", size.to_string());
        }
        if let Some(year) = request.year {
            builder = builder.query("year", year.to_string());
        }
        let mut response = builder
            .call()
            .map_err(|err| CoreError::Backend(format!("OpenSubtitles search failed: {err}")))?;
        let body = response
            .body_mut()
            .with_config()
            .limit(JSON_BODY_LIMIT)
            .read_to_string()
            .map_err(|err| CoreError::Backend(format!("OpenSubtitles read failed: {err}")))?;
        parse_subtitle_search_response(&body)
    }

    /// Search for media using its OpenSubtitles hash when available, falling
    /// back to the filename query when hashing fails or returns no results.
    pub fn search_for_media(
        &self,
        media_path: Option<&Path>,
        query: &str,
        languages: Option<String>,
    ) -> Result<Vec<OpenSubtitlesResult>, CoreError> {
        let query = query.trim();
        let fallback_query = media_path
            .map(filename_search_query)
            .filter(|fallback| !fallback.is_empty());
        let mut primary = media_path
            .map(|path| SubtitleSearchRequest::for_media_path(path, languages.clone()))
            .unwrap_or_default();
        if !query.is_empty() && Some(query.to_string()) != fallback_query {
            primary.movie_hash = None;
            primary.movie_size = None;
            primary.query = Some(query.to_string());
        }
        if primary.query.is_none() && primary.movie_hash.is_none() && !query.is_empty() {
            primary.query = Some(query.to_string());
        }
        let results = self.search(&primary)?;
        if results.is_empty() && primary.movie_hash.is_some() {
            let fallback = query.to_string();
            let fallback = if fallback.is_empty() {
                fallback_query.unwrap_or_default()
            } else {
                fallback
            };
            if !fallback.trim().is_empty() {
                let fallback_request = SubtitleSearchRequest {
                    query: Some(fallback),
                    languages: primary.languages,
                    ..SubtitleSearchRequest::default()
                };
                return self.search(&fallback_request);
            }
        }
        Ok(results)
    }

    /// Request a download link, fetch the subtitle payload and write it
    /// atomically into `directory`. Returns the written path.
    pub fn download_to(
        &self,
        result: &OpenSubtitlesResult,
        directory: &Path,
    ) -> Result<PathBuf, CoreError> {
        if result.file_id <= 0 {
            return Err(CoreError::InvalidInput(
                "OpenSubtitles result has no file id".to_string(),
            ));
        }
        let api_key = self.require_api_key()?;
        let response = self
            .agent
            .post(format!("{}/download", self.base_url.trim_end_matches('/')))
            .header("Api-Key", api_key)
            .header("Accept", "application/json")
            .header("Content-Type", "application/json")
            .header("User-Agent", OPENSUBTITLES_USER_AGENT)
            .send(format!(r#"{{"file_id":{}}}"#, result.file_id))
            .map_err(|err| CoreError::Backend(format!("OpenSubtitles download failed: {err}")))?;
        let mut response = response;
        let body = response
            .body_mut()
            .with_config()
            .limit(JSON_BODY_LIMIT)
            .read_to_string()
            .map_err(|err| CoreError::Backend(format!("OpenSubtitles read failed: {err}")))?;
        let download = parse_download_response(&body)?;
        let mut response = self
            .agent
            .get(download.link.as_str())
            .header("User-Agent", OPENSUBTITLES_USER_AGENT)
            .call()
            .map_err(|err| CoreError::Backend(format!("OpenSubtitles file fetch failed: {err}")))?;
        let bytes = response
            .body_mut()
            .with_config()
            .limit(DOWNLOAD_BODY_LIMIT)
            .read_to_vec()
            .map_err(|err| CoreError::Backend(format!("OpenSubtitles read failed: {err}")))?;
        let preferred_name = if download.file_name.trim().is_empty() {
            result.file_name.as_str()
        } else {
            download.file_name.as_str()
        };
        let file_name = sanitize_download_name(preferred_name);
        std::fs::create_dir_all(directory)?;
        let destination = unique_destination(directory, &file_name);
        write_atomic(&destination, &bytes)?;
        Ok(destination)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_standard_opensubtitles_hash() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("zero.mkv");
        std::fs::write(&path, vec![0u8; 131_072]).unwrap();
        assert_eq!(
            compute_opensubtitles_hash(&path).unwrap(),
            "0000000000020000"
        );

        let pattern_path = dir.path().join("pattern.mkv");
        let mut bytes = vec![0u8; 131_072];
        bytes[0..8].copy_from_slice(&1u64.to_le_bytes());
        bytes[131_064..131_072].copy_from_slice(&2u64.to_le_bytes());
        std::fs::write(&pattern_path, &bytes).unwrap();
        let expected = format!("{:016x}", 131_072u64.wrapping_add(1).wrapping_add(2));
        assert_eq!(compute_opensubtitles_hash(&pattern_path).unwrap(), expected);
        assert!(compute_opensubtitles_hash(&dir.path().join("missing.mkv")).is_err());
    }

    #[test]
    fn parses_search_and_download_json() {
        let body = r#"{
            "total_pages": 1,
            "data": [
                {
                    "id": "101",
                    "type": "subtitle",
                    "attributes": {
                        "language": "EN",
                        "download_count": 4321,
                        "ratings": 8.2,
                        "release": "Movie.2020.1080p",
                        "files": [{ "file_id": 9001, "file_name": "Movie.2020.en.srt" }],
                        "feature_details": { "title": "Movie" }
                    }
                },
                {
                    "id": 102,
                    "attributes": {
                        "language": "zh-cn",
                        "download_count": "12",
                        "rating": "7.5",
                        "files": [{ "file_id": 9002, "file_name": "Movie.zh.ass" }]
                    }
                }
            ]
        }"#;
        let results = parse_subtitle_search_response(body).unwrap();
        assert_eq!(results.len(), 2);
        assert_eq!(results[0].file_id, 9001);
        assert_eq!(results[0].file_name, "Movie.2020.en.srt");
        assert_eq!(results[0].language, "en");
        assert_eq!(results[0].rating, Some(8.2));
        assert_eq!(results[0].download_count, 4321);
        assert_eq!(results[1].id, "102");
        assert_eq!(results[1].language, "zh-cn");
        assert_eq!(results[1].rating, Some(7.5));
        assert!(parse_subtitle_search_response("{}").is_err());
        assert!(parse_subtitle_search_response("not json").is_err());

        let download = parse_download_response(
            r#"{"link":"https://example.test/sub.srt","file_name":"Movie.srt","remaining":9}"#,
        )
        .unwrap();
        assert_eq!(download.link, "https://example.test/sub.srt");
        assert_eq!(download.file_name, "Movie.srt");
        assert_eq!(download.remaining, Some(9));
        assert!(parse_download_response("{}").is_err());
    }

    #[test]
    fn filename_fallback_and_download_dir_resolution() {
        assert_eq!(
            filename_search_query(Path::new("/media/My.Movie_2020.mkv")),
            "My Movie 2020"
        );
        let dir = tempfile::tempdir().unwrap();
        let movie = dir.path().join("movie.mkv");
        std::fs::write(&movie, b"dummy").unwrap();
        assert_eq!(subtitle_download_dir(Some(&movie)), dir.path());
        let fallback = subtitle_download_dir(Some(Path::new("/does/not/exist/movie.mkv")));
        assert!(fallback.ends_with("subtitles"));
        let sanitized = sanitize_download_name("../evil/name");
        assert_eq!(sanitized, "name.srt");
        assert!(!sanitized.contains('/'));
        assert_eq!(sanitize_download_name("movie.ass"), "movie.ass");
        assert_eq!(sanitize_download_name("movie"), "movie.srt");
    }

    #[test]
    fn search_request_prefers_hash_then_filename_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let movie = dir.path().join("Film.Name.2024.mkv");
        std::fs::write(&movie, vec![0u8; 131_072]).unwrap();
        let request = SubtitleSearchRequest::for_media_path(&movie, Some("en".into()));
        assert!(request.movie_hash.is_some());
        assert_eq!(request.movie_size, Some(131_072));
        assert_eq!(request.languages.as_deref(), Some("en"));

        let missing = SubtitleSearchRequest::for_media_path(
            &dir.path().join("Film.Name.2024.mkv.missing"),
            None,
        );
        assert!(missing.movie_hash.is_none());
        assert_eq!(missing.query.as_deref(), Some("Film Name 2024 mkv"));
    }

    #[test]
    fn client_requires_api_key_without_leaking_it() {
        let client = SubtitleSearchClient::new("");
        let err = client
            .search(&SubtitleSearchRequest::from_query("movie"))
            .unwrap_err();
        assert!(matches!(err, CoreError::Config(_)));
        let debug = format!("{:?}", SubtitleSearchClient::new("super-secret-key"));
        assert!(!debug.contains("super-secret-key"));
        assert!(debug.contains("redacted"));
    }
}
