//! Online subtitle search and download via the OpenSubtitles REST API v1.
//!
//! Network calls use blocking `ureq` inside a bounded-timeout agent and are
//! intended to run on a background executor from the UI. API keys are sent
//! only in request headers and are never logged.

use std::io::{Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};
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
/// Maximum number of HTTP redirects followed while fetching a subtitle file.
const MAX_DOWNLOAD_REDIRECTS: usize = 5;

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
    if file_size < CHUNK_SIZE as u64 {
        return Err(CoreError::InvalidInput(
            "OpenSubtitles hash requires a file of at least 64 KiB".to_string(),
        ));
    }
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

fn parse_absolute_http_uri(raw: &str) -> Result<ureq::http::Uri, CoreError> {
    let trimmed = raw.trim();
    let uri: ureq::http::Uri = trimmed.parse().map_err(|_| {
        CoreError::InvalidInput("OpenSubtitles download URL is not a valid URI".to_string())
    })?;
    if uri.scheme_str().is_none() || uri.host().is_none() {
        return Err(CoreError::InvalidInput(
            "OpenSubtitles download URL must be an absolute URL".to_string(),
        ));
    }
    Ok(uri)
}

fn uri_scheme(uri: &ureq::http::Uri) -> String {
    uri.scheme_str().unwrap_or_default().to_ascii_lowercase()
}

fn uri_effective_port(uri: &ureq::http::Uri) -> u16 {
    uri.port_u16()
        .unwrap_or_else(|| if uri_scheme(uri) == "https" { 443 } else { 80 })
}

fn ipv4_is_blocked(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    ip.is_loopback()
        || ip.is_private()
        || ip.is_link_local()
        || ip.is_unspecified()
        || ip.is_broadcast()
        || ip.is_multicast()
        || a == 0
        || (a == 100 && (b & 0xc0) == 64)
        || (a == 192 && b == 0 && (c == 0 || c == 2))
        || (a == 198 && (b == 18 || b == 19 || (b == 51 && c == 100)))
        || (a == 203 && b == 0 && c == 113)
        || a >= 240
}

fn ipv6_is_blocked(ip: Ipv6Addr) -> bool {
    if let Some(mapped) = ip.to_ipv4_mapped() {
        return ipv4_is_blocked(mapped);
    }
    let segments = ip.segments();
    let unique_local = (segments[0] & 0xfe00) == 0xfc00;
    let link_local = (segments[0] & 0xffc0) == 0xfe80;
    let site_local = (segments[0] & 0xffc0) == 0xfec0;
    let documentation = segments[0] == 0x2001 && segments[1] == 0x0db8;
    let ipv4_compatible = segments[..6].iter().all(|&segment| segment == 0);
    let nat64 = segments[0] == 0x0064
        && segments[1] == 0xff9b
        && segments[2..6].iter().all(|&segment| segment == 0);
    let nat64_local = segments[0] == 0x0064 && segments[1] == 0xff9b && segments[2] == 0x0001;
    let six_to_four = segments[0] == 0x2002
        && ipv4_is_blocked(Ipv4Addr::from(
            (u32::from(segments[1]) << 16) | u32::from(segments[2]),
        ));
    let teredo = segments[0] == 0x2001 && segments[1] == 0x0000;
    let discard_only =
        segments[0] == 0x0100 && segments[1] == 0 && segments[2] == 0 && segments[3] == 0;
    ip.is_loopback()
        || ip.is_unspecified()
        || ip.is_multicast()
        || unique_local
        || link_local
        || site_local
        || documentation
        || ipv4_compatible
        || nat64
        || nat64_local
        || six_to_four
        || teredo
        || discard_only
}

fn ip_addr_is_blocked(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => ipv4_is_blocked(ip),
        IpAddr::V6(ip) => ipv6_is_blocked(ip),
    }
}

fn host_is_blocked(host: &str) -> bool {
    let lower = host
        .trim_start_matches('[')
        .trim_end_matches(']')
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if lower.is_empty() || lower == "localhost" || lower.ends_with(".localhost") {
        return true;
    }
    if let Ok(decimal) = lower.parse::<u32>() {
        return ipv4_is_blocked(Ipv4Addr::from(decimal));
    }
    match lower.parse::<IpAddr>() {
        Ok(ip) => ip_addr_is_blocked(ip),
        Err(_) => false,
    }
}

fn uri_host_trimmed(uri: &ureq::http::Uri) -> Option<&str> {
    uri.host()
        .map(|host| host.trim_start_matches('[').trim_end_matches(']'))
}

fn local_mock_base(uri: &ureq::http::Uri) -> bool {
    if uri_scheme(uri) != "http" {
        return false;
    }
    let Some(host) = uri.host() else {
        return false;
    };
    let host = host.trim_start_matches('[').trim_end_matches(']');
    host.eq_ignore_ascii_case("127.0.0.1") || host.eq_ignore_ascii_case("localhost")
}

/// Validate a `/download` response link against the configured API base URL.
///
/// HTTPS endpoints may only redirect downloads to public HTTPS hosts. Local
/// plain-HTTP endpoints (used by mock servers in tests) may only download from
/// the same local origin.
pub(crate) fn validate_download_link(base_url: &str, link: &str) -> Result<(), CoreError> {
    let base = parse_absolute_http_uri(base_url)?;
    let target = parse_absolute_http_uri(link)?;
    let target_scheme = uri_scheme(&target);
    let Some(target_host) = target.host() else {
        return Err(CoreError::InvalidInput(
            "OpenSubtitles download URL has no host".to_string(),
        ));
    };
    if local_mock_base(&base) {
        let Some(base_host) = base.host() else {
            return Err(CoreError::InvalidInput(
                "invalid OpenSubtitles base URL".to_string(),
            ));
        };
        let same_host = target_host.eq_ignore_ascii_case(base_host);
        let same_port = uri_effective_port(&target) == uri_effective_port(&base);
        if target_scheme == uri_scheme(&base) && same_host && same_port {
            return Ok(());
        }
        return Err(CoreError::InvalidInput(
            "OpenSubtitles download URL is not the configured local origin".to_string(),
        ));
    }
    if target_scheme != "https" {
        return Err(CoreError::InvalidInput(
            "OpenSubtitles download URL must use https".to_string(),
        ));
    }
    if host_is_blocked(target_host) {
        return Err(CoreError::InvalidInput(
            "OpenSubtitles download URL points to a private or local host".to_string(),
        ));
    }
    Ok(())
}

/// Reject subtitle file downloads whenever the metadata agent's effective proxy
/// policy would route the request through a proxy. The pinned resolver requires
/// a direct connection, so silently bypassing an applicable proxy is not safe.
fn ensure_direct_download_allowed(
    proxy: Option<&ureq::Proxy>,
    target_uri: &ureq::http::Uri,
) -> Result<(), CoreError> {
    if proxy.is_some_and(|proxy| !proxy.is_no_proxy(target_uri)) {
        return Err(CoreError::Config(
            "OpenSubtitles subtitle downloads require a direct connection to validate and pin DNS results, but an active proxy applies to the download host; add the download host to NO_PROXY or disable the proxy to allow subtitle downloads."
                .to_string(),
        ));
    }
    Ok(())
}

/// Validate a download target and its proxy policy before any DNS lookup or
/// direct connection is attempted for this hop.
fn validate_download_target(
    base_url: &str,
    target_url: &str,
    proxy: Option<&ureq::Proxy>,
) -> Result<ureq::http::Uri, CoreError> {
    validate_download_link(base_url, target_url)?;
    let target_uri = parse_absolute_http_uri(target_url)?;
    ensure_direct_download_allowed(proxy, &target_uri)?;
    Ok(target_uri)
}

/// Ensure every resolved socket address is acceptable for a subtitle download.
fn validate_resolved_addresses(addrs: &[SocketAddr], allow_local: bool) -> Result<(), CoreError> {
    if addrs.is_empty() {
        return Err(CoreError::Backend(
            "OpenSubtitles download host resolved to no addresses".to_string(),
        ));
    }
    for addr in addrs {
        let ip = addr.ip();
        let allowed = if allow_local {
            ip.is_loopback()
        } else {
            !ip_addr_is_blocked(ip)
        };
        if !allowed {
            return Err(CoreError::InvalidInput(
                "OpenSubtitles download host resolves to a private or local address".to_string(),
            ));
        }
    }
    Ok(())
}

/// Resolve a download target and validate every returned address before any
/// connection is attempted.
fn resolve_download_addresses(
    uri: &ureq::http::Uri,
    allow_local: bool,
) -> Result<Vec<SocketAddr>, CoreError> {
    let host = uri_host_trimmed(uri).ok_or_else(|| {
        CoreError::InvalidInput("OpenSubtitles download URL has no host".to_string())
    })?;
    let port = uri_effective_port(uri);
    let addrs = if let Ok(ip) = host.parse::<IpAddr>() {
        vec![SocketAddr::new(ip, port)]
    } else {
        use std::net::ToSocketAddrs;
        (host, port)
            .to_socket_addrs()
            .map_err(|err| {
                CoreError::Backend(format!(
                    "OpenSubtitles download host resolution failed: {err}"
                ))
            })?
            .collect::<Vec<_>>()
    };
    validate_resolved_addresses(&addrs, allow_local)?;
    Ok(addrs)
}

fn resolve_redirect_url(current: &str, location: &str) -> Result<String, CoreError> {
    let location = location.trim();
    if location.is_empty() {
        return Err(CoreError::Backend(
            "OpenSubtitles download redirect has an empty Location".to_string(),
        ));
    }
    if let Ok(uri) = location.parse::<ureq::http::Uri>()
        && uri.scheme_str().is_some()
    {
        return Ok(location.to_string());
    }
    let base = parse_absolute_http_uri(current)?;
    let scheme = base.scheme_str().unwrap_or_default();
    let authority = base
        .authority()
        .map(|authority| authority.as_str())
        .ok_or_else(|| CoreError::InvalidInput("OpenSubtitles URL has no authority".to_string()))?;
    if let Some(rest) = location.strip_prefix("//") {
        return Ok(format!("{scheme}://{rest}"));
    }
    if location.starts_with('/') {
        return Ok(format!("{scheme}://{authority}{location}"));
    }
    if location.starts_with('?') || location.starts_with('#') {
        return Ok(format!("{scheme}://{authority}{}{location}", base.path()));
    }
    let base_path = base.path();
    let directory = base_path
        .rfind('/')
        .map_or("/", |index| &base_path[..=index]);
    Ok(format!("{scheme}://{authority}{directory}{location}"))
}

/// Resolver that only returns already-validated socket addresses so the HTTP
/// client cannot perform a second, unchecked DNS lookup while connecting.
#[derive(Debug, Clone)]
struct PinnedResolver {
    host: String,
    port: u16,
    addrs: Vec<SocketAddr>,
}

impl PinnedResolver {
    fn new(uri: &ureq::http::Uri, addrs: Vec<SocketAddr>) -> Self {
        Self {
            host: uri_host_trimmed(uri)
                .unwrap_or_default()
                .to_ascii_lowercase(),
            port: uri_effective_port(uri),
            addrs,
        }
    }
}

impl ureq::unversioned::resolver::Resolver for PinnedResolver {
    fn resolve(
        &self,
        uri: &ureq::http::Uri,
        _config: &ureq::config::Config,
        _timeout: ureq::unversioned::transport::NextTimeout,
    ) -> Result<ureq::unversioned::resolver::ResolvedSocketAddrs, ureq::Error> {
        let host = uri_host_trimmed(uri)
            .unwrap_or_default()
            .to_ascii_lowercase();
        if host != self.host || uri_effective_port(uri) != self.port {
            return Err(ureq::Error::HostNotFound);
        }
        let mut resolved = self.empty();
        for addr in self.addrs.iter().take(16) {
            resolved.push(*addr);
        }
        if resolved.is_empty() {
            Err(ureq::Error::HostNotFound)
        } else {
            Ok(resolved)
        }
    }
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

fn save_download(dir: &Path, file_name: &str, bytes: &[u8]) -> Result<PathBuf, CoreError> {
    std::fs::create_dir_all(dir)?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(bytes)?;
    let path = Path::new(file_name);
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("subtitle");
    let extension = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("srt");
    for suffix in 0..=9999 {
        let candidate = if suffix == 0 {
            dir.join(file_name)
        } else {
            dir.join(format!("{stem}-{suffix}.{extension}"))
        };
        match file.persist_noclobber(&candidate) {
            Ok(_) => return Ok(candidate),
            Err(err) if err.error.kind() == std::io::ErrorKind::AlreadyExists => file = err.file,
            Err(err) => return Err(err.error.into()),
        }
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        "no available subtitle filename",
    )
    .into())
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
        Self::with_base_url_and_proxy(api_key, base_url, ureq::Proxy::try_from_env())
    }

    fn with_base_url_and_proxy(
        api_key: impl Into<String>,
        base_url: impl Into<String>,
        proxy: Option<ureq::Proxy>,
    ) -> Self {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(
                OPENSUBTITLES_REQUEST_TIMEOUT_SECS,
            )))
            .timeout_connect(Some(Duration::from_secs(
                OPENSUBTITLES_CONNECT_TIMEOUT_SECS,
            )))
            .proxy(proxy)
            .build();
        Self {
            api_key: api_key.into().trim().to_string(),
            base_url: base_url.into(),
            agent: config.into(),
        }
    }

    fn download_agent(resolver: PinnedResolver) -> ureq::Agent {
        let config = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(
                OPENSUBTITLES_REQUEST_TIMEOUT_SECS,
            )))
            .timeout_connect(Some(Duration::from_secs(
                OPENSUBTITLES_CONNECT_TIMEOUT_SECS,
            )))
            .max_redirects(0)
            // Direct pinned connection; download_to rejects applicable proxies first.
            .proxy(None)
            .build();
        ureq::Agent::with_parts(
            config,
            ureq::unversioned::transport::DefaultConnector::default(),
            resolver,
        )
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
            .unwrap_or_else(|| SubtitleSearchRequest {
                languages: languages.clone(),
                ..SubtitleSearchRequest::default()
            });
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
        let allow_local = local_mock_base(&parse_absolute_http_uri(&self.base_url)?);
        let proxy = self.agent.config().proxy();
        let mut current_url = download.link;
        let mut redirects = 0usize;
        let mut response = loop {
            let target_uri = validate_download_target(&self.base_url, &current_url, proxy)?;
            let addresses = resolve_download_addresses(&target_uri, allow_local)?;
            let agent = Self::download_agent(PinnedResolver::new(&target_uri, addresses));
            let response = agent
                .get(current_url.as_str())
                .header("User-Agent", OPENSUBTITLES_USER_AGENT)
                .call()
                .map_err(|err| {
                    CoreError::Backend(format!("OpenSubtitles file fetch failed: {err}"))
                })?;
            let status = response.status().as_u16();
            if !(300..400).contains(&status) {
                break response;
            }
            redirects += 1;
            if redirects > MAX_DOWNLOAD_REDIRECTS {
                return Err(CoreError::Backend(
                    "OpenSubtitles download exceeded the redirect limit".to_string(),
                ));
            }
            let location = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .ok_or_else(|| {
                    CoreError::Backend(
                        "OpenSubtitles download redirect is missing Location".to_string(),
                    )
                })?
                .to_string();
            current_url = resolve_redirect_url(&current_url, &location)?;
        };
        let status = response.status().as_u16();
        if !matches!(status, 200 | 206) {
            return Err(CoreError::Backend(format!(
                "OpenSubtitles download failed with HTTP status {status}"
            )));
        }
        let bytes = response
            .body_mut()
            .with_config()
            .limit(DOWNLOAD_BODY_LIMIT)
            .read_to_vec()
            .map_err(|err| CoreError::Backend(format!("OpenSubtitles read failed: {err}")))?;
        let body_is_blank = std::str::from_utf8(&bytes)
            .is_ok_and(|text| text.trim_start_matches('\u{feff}').trim().is_empty());
        if body_is_blank {
            return Err(CoreError::Backend(
                "OpenSubtitles download returned an empty subtitle".to_string(),
            ));
        }
        let preferred_name = if download.file_name.trim().is_empty() {
            result.file_name.as_str()
        } else {
            download.file_name.as_str()
        };
        let file_name = sanitize_download_name(preferred_name);
        save_download(directory, &file_name, &bytes)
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

    fn http_response(content_type: &str, body: &[u8]) -> String {
        http_status_response("200 OK", content_type, body)
    }

    fn http_status_response(status: &str, content_type: &str, body: &[u8]) -> String {
        let header = format!(
            "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        let mut response = header.into_bytes();
        response.extend_from_slice(body);
        String::from_utf8_lossy(&response).into_owned()
    }

    fn spawn_http_server(
        build_responses: impl FnOnce(u16) -> Vec<String>,
    ) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let responses = build_responses(port);
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            for response in responses {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 1024];
                let mut header_end = None;
                while header_end.is_none() {
                    match stream.read(&mut chunk) {
                        Ok(0) => break,
                        Ok(n) => {
                            buffer.extend_from_slice(&chunk[..n]);
                            if let Some(pos) =
                                buffer.windows(4).position(|window| window == b"\r\n\r\n")
                            {
                                header_end = Some(pos + 4);
                            }
                        }
                        Err(_) => break,
                    }
                }
                let header_end = header_end.unwrap_or(buffer.len());
                let header_text = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
                let content_length = header_text
                    .lines()
                    .find_map(|line| {
                        line.to_ascii_lowercase()
                            .strip_prefix("content-length:")
                            .and_then(|value| value.trim().parse::<usize>().ok())
                    })
                    .unwrap_or(0);
                let target_len = header_end + content_length;
                while buffer.len() < target_len {
                    match stream.read(&mut chunk) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buffer.extend_from_slice(&chunk[..n]),
                    }
                }
                requests.push(header_text);
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
            requests
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    fn spawn_connect_proxy(response: String) -> (String, std::thread::JoinHandle<Vec<String>>) {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        fn read_headers(stream: &mut std::net::TcpStream) -> (String, Vec<u8>) {
            let mut buffer = Vec::new();
            let mut chunk = [0u8; 1024];
            let mut header_end = None;
            while header_end.is_none() {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => {
                        buffer.extend_from_slice(&chunk[..n]);
                        if let Some(pos) =
                            buffer.windows(4).position(|window| window == b"\r\n\r\n")
                        {
                            header_end = Some(pos + 4);
                        }
                    }
                }
            }
            let header_end = header_end.unwrap_or(buffer.len());
            let header_text = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
            (header_text, buffer[header_end..].to_vec())
        }

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let handle = std::thread::spawn(move || {
            let mut requests = Vec::new();
            let Ok((mut stream, _)) = listener.accept() else {
                return requests;
            };
            let (connect_headers, _) = read_headers(&mut stream);
            if !connect_headers.starts_with("CONNECT ") {
                return requests;
            }
            if stream
                .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")
                .is_err()
            {
                return requests;
            }
            let (request_headers, mut body) = read_headers(&mut stream);
            let content_length = request_headers
                .lines()
                .find_map(|line| {
                    line.to_ascii_lowercase()
                        .strip_prefix("content-length:")
                        .and_then(|value| value.trim().parse::<usize>().ok())
                })
                .unwrap_or(0);
            let mut chunk = [0u8; 1024];
            while body.len() < content_length {
                match stream.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => body.extend_from_slice(&chunk[..n]),
                }
            }
            requests.push(request_headers);
            let _ = stream.write_all(response.as_bytes());
            let _ = stream.flush();
            requests
        });
        (format!("http://127.0.0.1:{port}"), handle)
    }

    #[test]
    fn opensubtitles_hash_rejects_files_under_64_kib() {
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty.mkv");
        std::fs::write(&empty, b"").unwrap();
        assert!(compute_opensubtitles_hash(&empty).is_err());
        let small = dir.path().join("small.mkv");
        std::fs::write(&small, vec![0u8; 65_535]).unwrap();
        assert!(compute_opensubtitles_hash(&small).is_err());
        let exact = dir.path().join("exact.mkv");
        std::fs::write(&exact, vec![0u8; 65_536]).unwrap();
        let hash = compute_opensubtitles_hash(&exact).unwrap();
        assert_eq!(hash.len(), 16);
    }

    #[test]
    fn download_link_validation_blocks_ssrf_and_allows_local_mock_origin() {
        assert!(
            validate_download_link(
                "https://api.opensubtitles.com/api/v1",
                "https://dl.example.com/subtitle.srt"
            )
            .is_ok()
        );
        for link in [
            "http://dl.example.com/subtitle.srt",
            "https://127.0.0.1/subtitle.srt",
            "https://localhost/subtitle.srt",
            "https://[::1]/subtitle.srt",
            "https://10.1.2.3/subtitle.srt",
            "https://172.16.0.1/subtitle.srt",
            "https://192.168.1.5/subtitle.srt",
            "https://169.254.169.254/latest/meta-data",
            "https://[fc00::1]/subtitle.srt",
            "https://[fe80::1]/subtitle.srt",
            "https://0.0.0.0/subtitle.srt",
            "https://[::ffff:127.0.0.1]/subtitle.srt",
            "/relative/path.srt",
        ] {
            assert!(
                validate_download_link("https://api.opensubtitles.com/api/v1", link).is_err(),
                "{link} should be rejected"
            );
        }
        assert!(
            validate_download_link(
                "http://127.0.0.1:8123/api",
                "http://127.0.0.1:8123/file.srt"
            )
            .is_ok()
        );
        assert!(
            validate_download_link(
                "http://localhost:8123/api",
                "http://localhost:8123/file.srt"
            )
            .is_ok()
        );
        for link in [
            "http://127.0.0.1:9999/file.srt",
            "http://localhost:8123/file.srt",
            "http://10.0.0.1/file.srt",
            "https://127.0.0.1:8123/file.srt",
        ] {
            assert!(
                validate_download_link("http://127.0.0.1:8123/api", link).is_err(),
                "{link} should not match the local origin"
            );
        }
        assert!(
            validate_download_link("https://api.example.com/api", "http://127.0.0.1/file").is_err()
        );
    }

    #[test]
    fn search_for_media_preserves_languages_without_media_path() {
        let (base_url, server) =
            spawn_http_server(|_| vec![http_response("application/json", br#"{"data":[]}"#)]);
        let client = SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, None);
        let results = client
            .search_for_media(None, "Inception", Some("zh-cn".into()))
            .unwrap();
        assert!(results.is_empty());
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        let request_line = requests[0].lines().next().unwrap_or_default();
        assert!(request_line.contains("query=Inception"), "{request_line}");
        assert!(request_line.contains("languages=zh-cn"), "{request_line}");
    }

    #[test]
    fn download_to_accepts_same_origin_local_mock_server() {
        let payload = b"1\n00:00:01,000 --> 00:00:02,000\nHello\n";
        let (base_url, server) = spawn_http_server(move |port| {
            let link = format!("http://127.0.0.1:{port}/sub.srt");
            vec![
                http_response(
                    "application/json",
                    format!(r#"{{"link":"{link}","file_name":"Movie.srt","remaining":4}}"#)
                        .as_bytes(),
                ),
                http_response("application/octet-stream", payload),
            ]
        });
        let client = SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, None);
        let result = OpenSubtitlesResult {
            id: "1".into(),
            file_id: 42,
            file_name: "Movie.srt".into(),
            language: "en".into(),
            rating: None,
            download_count: 0,
            release: None,
        };
        let dir = tempfile::tempdir().unwrap();
        let path = client.download_to(&result, dir.path()).unwrap();
        assert_eq!(path.file_name().unwrap(), "Movie.srt");
        assert_eq!(std::fs::read(&path).unwrap(), payload);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].starts_with("POST /download"));
        assert!(requests[1].starts_with("GET /sub.srt"));
    }

    #[test]
    fn download_to_accepts_partial_content_with_body() {
        let payload = b"1\n00:00:01,000 --> 00:00:02,000\nPartial\n";
        let (base_url, server) = spawn_http_server(move |port| {
            let link = format!("http://127.0.0.1:{port}/sub.srt");
            vec![
                http_response(
                    "application/json",
                    format!(r#"{{"link":"{link}","file_name":"Movie.srt"}}"#).as_bytes(),
                ),
                http_status_response("206 Partial Content", "application/octet-stream", payload),
            ]
        });
        let client = SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, None);
        let dir = tempfile::tempdir().unwrap();
        let path = client
            .download_to(&test_download_result(), dir.path())
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), payload);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[1].starts_with("GET /sub.srt"));
    }

    #[test]
    fn download_to_rejects_non_success_statuses_without_writing() {
        for (status, body) in [
            ("204 No Content", &b""[..]),
            ("201 Created", &b"not a subtitle"[..]),
            ("404 Not Found", &b"missing"[..]),
            ("500 Internal Server Error", &b"error"[..]),
        ] {
            let body = body.to_vec();
            let (base_url, server) = spawn_http_server(move |port| {
                let link = format!("http://127.0.0.1:{port}/sub.srt");
                vec![
                    http_response(
                        "application/json",
                        format!(r#"{{"link":"{link}","file_name":"Movie.srt"}}"#).as_bytes(),
                    ),
                    http_status_response(status, "application/octet-stream", &body),
                ]
            });
            let client = SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, None);
            let dir = tempfile::tempdir().unwrap();
            let err = client
                .download_to(&test_download_result(), dir.path())
                .unwrap_err();
            assert!(matches!(err, CoreError::Backend(_)), "{status}: {err:?}");
            assert_eq!(
                dir.path().read_dir().unwrap().count(),
                0,
                "{status} must not publish a subtitle"
            );
            let requests = server.join().unwrap();
            assert_eq!(requests.len(), 2);
        }
    }

    #[test]
    fn download_to_rejects_empty_and_blank_bodies_without_writing() {
        for body in [
            &b""[..],
            &b" \r\n\t "[..],
            &b"\xEF\xBB\xBF\r\n"[..],
            &b"\n\n"[..],
        ] {
            let body = body.to_vec();
            let (base_url, server) = spawn_http_server(move |port| {
                let link = format!("http://127.0.0.1:{port}/sub.srt");
                vec![
                    http_response(
                        "application/json",
                        format!(r#"{{"link":"{link}","file_name":"Movie.srt"}}"#).as_bytes(),
                    ),
                    http_response("application/octet-stream", &body),
                ]
            });
            let client = SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, None);
            let dir = tempfile::tempdir().unwrap();
            let err = client
                .download_to(&test_download_result(), dir.path())
                .unwrap_err();
            assert!(matches!(err, CoreError::Backend(_)), "{err:?}");
            assert_eq!(dir.path().read_dir().unwrap().count(), 0);
            let requests = server.join().unwrap();
            assert_eq!(requests.len(), 2);
        }
    }

    #[test]
    fn concurrent_downloads_keep_all_subtitles() {
        let dir = tempfile::tempdir().unwrap();
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(8));
        let mut handles = Vec::new();
        for index in 0..8 {
            let directory = dir.path().to_owned();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                save_download(&directory, "sub.srt", &[index]).unwrap()
            }));
        }
        let paths: Vec<_> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        for (index, path) in paths.iter().enumerate() {
            assert_eq!(std::fs::read(path).unwrap(), [index as u8]);
        }
        assert_eq!(dir.path().read_dir().unwrap().count(), 8);
    }

    fn http_redirect_response(status: u16, location: &str) -> String {
        format!(
            "HTTP/1.1 {status} Redirect\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
        )
    }

    fn test_download_result() -> OpenSubtitlesResult {
        OpenSubtitlesResult {
            id: "1".into(),
            file_id: 42,
            file_name: "Movie.srt".into(),
            language: "en".into(),
            rating: None,
            download_count: 0,
            release: None,
        }
    }

    fn explicit_proxy(no_proxy: Option<&str>) -> ureq::Proxy {
        let mut builder = ureq::Proxy::builder(ureq::ProxyProtocol::Http)
            .host("proxy.invalid")
            .port(8080)
            .username("proxy-user")
            .password("proxy-secret");
        if let Some(pattern) = no_proxy {
            builder = builder.no_proxy(pattern);
        }
        builder.build().unwrap()
    }

    #[test]
    fn download_ip_validation_blocks_private_and_mapped_ipv6_addresses() {
        for ip in [
            "127.0.0.1",
            "10.1.2.3",
            "172.16.0.1",
            "192.168.1.5",
            "169.254.169.254",
            "0.0.0.0",
            "::1",
            "::",
            "fc00::1",
            "fe80::1",
            "::ffff:127.0.0.1",
            "::ffff:10.0.0.1",
            "::ffff:192.168.1.5",
            "::ffff:169.254.169.254",
            "::ffff:0.0.0.0",
        ] {
            let ip = ip.parse::<IpAddr>().unwrap();
            assert!(ip_addr_is_blocked(ip), "{ip} should be blocked");
        }
        for ip in ["93.184.216.34", "1.1.1.1", "2606:4700:4700::1111"] {
            let ip = ip.parse::<IpAddr>().unwrap();
            assert!(!ip_addr_is_blocked(ip), "{ip} should be allowed");
        }
        for host in [
            "[::ffff:127.0.0.1]",
            "[::ffff:10.0.0.1]",
            "[::ffff:169.254.169.254]",
        ] {
            assert!(host_is_blocked(host), "{host} should be blocked");
        }

        let public = vec![
            SocketAddr::new("93.184.216.34".parse().unwrap(), 443),
            SocketAddr::new("2606:4700:4700::1111".parse().unwrap(), 443),
        ];
        assert!(validate_resolved_addresses(&public, false).is_ok());
        let mixed = vec![
            SocketAddr::new("93.184.216.34".parse().unwrap(), 443),
            SocketAddr::new("::ffff:127.0.0.1".parse().unwrap(), 443),
        ];
        assert!(validate_resolved_addresses(&mixed, false).is_err());
        let local = vec![
            SocketAddr::new("127.0.0.1".parse().unwrap(), 80),
            SocketAddr::new("::1".parse().unwrap(), 80),
        ];
        assert!(validate_resolved_addresses(&local, true).is_ok());
        assert!(validate_resolved_addresses(&local, false).is_err());
        assert!(validate_resolved_addresses(&[], false).is_err());

        let public_uri = parse_absolute_http_uri("https://93.184.216.34/sub.srt").unwrap();
        assert_eq!(
            resolve_download_addresses(&public_uri, false)
                .unwrap()
                .len(),
            1
        );
        for blocked_url in [
            "https://10.0.0.1/sub.srt",
            "https://[::ffff:127.0.0.1]/sub.srt",
            "https://[::ffff:10.0.0.1]/sub.srt",
            "https://[fe80::1]/sub.srt",
        ] {
            let uri = parse_absolute_http_uri(blocked_url).unwrap();
            assert!(
                resolve_download_addresses(&uri, false).is_err(),
                "{blocked_url} should be rejected"
            );
        }
    }

    #[test]
    fn download_ip_validation_blocks_reserved_and_transition_ranges() {
        for ip in [
            "0.1.2.3",
            "0.255.255.255",
            "100.64.0.0",
            "100.127.255.255",
            "192.0.0.0",
            "192.0.0.255",
            "192.0.2.0",
            "192.0.2.255",
            "198.18.0.0",
            "198.18.255.255",
            "198.19.0.0",
            "198.19.255.255",
            "198.51.100.0",
            "198.51.100.255",
            "203.0.113.0",
            "203.0.113.255",
            "240.0.0.0",
            "255.255.255.255",
            "2001:db8::",
            "2001:db8:ffff:ffff:ffff:ffff:ffff:ffff",
            "fec0::1",
            "feff:ffff:ffff:ffff:ffff:ffff:ffff:ffff",
            "::",
            "::1",
            "::c000:0201",
            "::0808:0808",
            "64:ff9b::",
            "64:ff9b::0808:0808",
            "64:ff9b::ffff:ffff",
            "64:ff9b:1::1",
            "64:ff9b:1:ffff:ffff:ffff:ffff:ffff",
            "2002:7f00:0001::1",
            "2002:0a00:0001::1",
            "2002:c0a8:0101::1",
            "2002:6440:0001::1",
            "2002:0000:0001::1",
            "2001::1",
            "2001:0:4136:e378:8000:63bf:3fff:fdd2",
            "100::1",
            "100::ffff:ffff:ffff:ffff",
        ] {
            let ip = ip.parse::<IpAddr>().unwrap();
            assert!(ip_addr_is_blocked(ip), "{ip} should be blocked");
        }
        for ip in [
            "1.0.0.0",
            "100.63.255.255",
            "100.128.0.0",
            "191.255.255.255",
            "192.0.1.0",
            "192.0.3.0",
            "198.17.255.255",
            "198.20.0.0",
            "198.51.101.0",
            "203.0.114.0",
            "2001:db7::1",
            "2001:db9::1",
            "2001:1::1",
            "2002:0808:0808::1",
            "64:ff9c::1",
            "64:ff9b:2::1",
            "100:0:0:1::1",
            "::ffff:8.8.8.8",
            "2001:4860:4860::8888",
        ] {
            let ip = ip.parse::<IpAddr>().unwrap();
            assert!(!ip_addr_is_blocked(ip), "{ip} should be allowed");
        }
        for link in [
            "https://100.64.0.1/sub.srt",
            "https://198.18.0.1/sub.srt",
            "https://[2001:db8::1]/sub.srt",
            "https://[64:ff9b::1]/sub.srt",
            "https://[2002:7f00:1::1]/sub.srt",
            "https://[2001::1]/sub.srt",
            "https://[100::1]/sub.srt",
        ] {
            assert!(
                validate_download_link("https://api.opensubtitles.com/api/v1", link).is_err(),
                "{link} should be rejected"
            );
        }
    }

    #[test]
    fn pinned_resolver_uses_only_prevalidated_addresses() {
        use ureq::unversioned::resolver::Resolver;
        let uri = parse_absolute_http_uri("https://download.invalid/sub.srt").unwrap();
        let addrs = vec![SocketAddr::new("93.184.216.34".parse().unwrap(), 443)];
        let resolver = PinnedResolver::new(&uri, addrs.clone());
        let config = ureq::config::Config::default();
        let timeout = ureq::unversioned::transport::NextTimeout::default();
        let resolved = resolver.resolve(&uri, &config, timeout).unwrap();
        assert_eq!(resolved.as_ref(), addrs.as_slice());

        let other = parse_absolute_http_uri("https://other.invalid/sub.srt").unwrap();
        assert!(matches!(
            resolver.resolve(&other, &config, timeout),
            Err(ureq::Error::HostNotFound)
        ));
    }

    #[test]
    fn redirect_locations_resolve_relative_to_the_current_url() {
        assert_eq!(
            resolve_redirect_url("http://127.0.0.1:8080/start", "/hop").unwrap(),
            "http://127.0.0.1:8080/hop"
        );
        assert_eq!(
            resolve_redirect_url("http://127.0.0.1:8080/a/start", "next").unwrap(),
            "http://127.0.0.1:8080/a/next"
        );
        assert_eq!(
            resolve_redirect_url("http://127.0.0.1:8080/a/start", "//evil.example/x").unwrap(),
            "http://evil.example/x"
        );
        assert_eq!(
            resolve_redirect_url("https://example.test/a/start?x=1", "https://cdn.test/f").unwrap(),
            "https://cdn.test/f"
        );
    }

    #[test]
    fn download_to_follows_validated_redirects() {
        let payload = b"1\n00:00:01,000 --> 00:00:02,000\nRedirected\n";
        let (base_url, server) = spawn_http_server(move |port| {
            let link = format!("http://127.0.0.1:{port}/start");
            vec![
                http_response(
                    "application/json",
                    format!(r#"{{"link":"{link}","file_name":"Movie.srt"}}"#).as_bytes(),
                ),
                http_redirect_response(302, "/hop"),
                http_redirect_response(301, &format!("http://127.0.0.1:{port}/final")),
                http_response("application/octet-stream", payload),
            ]
        });
        let client = SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, None);
        let dir = tempfile::tempdir().unwrap();
        let path = client
            .download_to(&test_download_result(), dir.path())
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), payload);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 4);
        assert!(requests[0].starts_with("POST /download"));
        assert!(requests[1].starts_with("GET /start"));
        assert!(requests[2].starts_with("GET /hop"));
        assert!(requests[3].starts_with("GET /final"));
    }

    #[test]
    fn download_to_rejects_forbidden_redirect_targets_without_fetching_them() {
        let (base_url, server) = spawn_http_server(move |port| {
            let link = format!("http://127.0.0.1:{port}/start");
            vec![
                http_response(
                    "application/json",
                    format!(r#"{{"link":"{link}","file_name":"Movie.srt"}}"#).as_bytes(),
                ),
                http_redirect_response(302, "http://169.254.169.254/latest/meta-data"),
            ]
        });
        let client = SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, None);
        let dir = tempfile::tempdir().unwrap();
        let err = client
            .download_to(&test_download_result(), dir.path())
            .unwrap_err();
        assert!(matches!(err, CoreError::InvalidInput(_)), "{err:?}");
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].starts_with("POST /download"));
        assert!(requests[1].starts_with("GET /start"));
    }

    #[test]
    fn download_to_enforces_redirect_limit() {
        let (base_url, server) = spawn_http_server(move |port| {
            let link = format!("http://127.0.0.1:{port}/r0");
            let mut responses = vec![http_response(
                "application/json",
                format!(r#"{{"link":"{link}","file_name":"Movie.srt"}}"#).as_bytes(),
            )];
            for index in 0..=MAX_DOWNLOAD_REDIRECTS {
                responses.push(http_redirect_response(302, &format!("/r{}", index + 1)));
            }
            responses
        });
        let client = SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, None);
        let dir = tempfile::tempdir().unwrap();
        let err = client
            .download_to(&test_download_result(), dir.path())
            .unwrap_err();
        assert!(matches!(err, CoreError::Backend(_)), "{err:?}");
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1 + MAX_DOWNLOAD_REDIRECTS + 1);
    }

    #[test]
    fn download_proxy_policy_allows_direct_only_when_no_proxy_applies() {
        let proxy = explicit_proxy(Some("exempt.example.test"));
        let proxied = parse_absolute_http_uri("https://cdn.example.test/sub.srt").unwrap();
        let exempt = parse_absolute_http_uri("https://exempt.example.test/sub.srt").unwrap();

        assert!(ensure_direct_download_allowed(None, &proxied).is_ok());
        assert!(ensure_direct_download_allowed(Some(&proxy), &exempt).is_ok());

        let err = ensure_direct_download_allowed(Some(&proxy), &proxied).unwrap_err();
        assert!(matches!(err, CoreError::Config(_)), "{err:?}");
        let message = err.to_string();
        assert!(message.contains("NO_PROXY"), "{message}");
        assert!(!message.contains("cdn.example.test"), "{message}");
        assert!(!message.contains("/sub.srt"), "{message}");
        assert!(!message.contains("proxy.invalid"), "{message}");
        assert!(!message.contains("proxy-user"), "{message}");
        assert!(!message.contains("proxy-secret"), "{message}");
    }

    #[test]
    fn download_to_fails_closed_before_dns_or_get_when_proxy_applies() {
        let response = http_response(
            "application/json",
            br#"{"link":"https://cdn.example.test/sub.srt","file_name":"Movie.srt"}"#,
        );
        let (proxy_url, server) = spawn_connect_proxy(response);
        let proxy = ureq::Proxy::new(&proxy_url).unwrap();
        let client = SubtitleSearchClient::with_base_url_and_proxy(
            "test-key",
            "http://api.example.test/api/v1",
            Some(proxy),
        );
        let dir = tempfile::tempdir().unwrap();
        let err = client
            .download_to(&test_download_result(), dir.path())
            .unwrap_err();
        assert!(matches!(err, CoreError::Config(_)), "{err:?}");
        let message = err.to_string();
        assert!(message.contains("NO_PROXY"), "{message}");
        assert!(!message.contains("api.example.test"), "{message}");
        assert!(!message.contains("cdn.example.test"), "{message}");
        assert!(!message.contains("sub.srt"), "{message}");
        assert!(!message.contains("127.0.0.1"), "{message}");
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].starts_with("POST /api/v1/download HTTP/1.1"));
    }

    #[test]
    fn local_mock_download_succeeds_with_explicit_exempt_proxy() {
        let payload = b"1\n00:00:01,000 --> 00:00:02,000\nExempt\n";
        let (base_url, server) = spawn_http_server(move |port| {
            let link = format!("http://127.0.0.1:{port}/sub.srt");
            vec![
                http_response(
                    "application/json",
                    format!(r#"{{"link":"{link}","file_name":"Movie.srt"}}"#).as_bytes(),
                ),
                http_response("application/octet-stream", payload),
            ]
        });
        let proxy = explicit_proxy(Some("127.0.0.1"));
        let client =
            SubtitleSearchClient::with_base_url_and_proxy("test-key", base_url, Some(proxy));
        let dir = tempfile::tempdir().unwrap();
        let path = client
            .download_to(&test_download_result(), dir.path())
            .unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), payload);
        let requests = server.join().unwrap();
        assert_eq!(requests.len(), 2);
        assert!(requests[0].starts_with("POST /download"));
        assert!(requests[1].starts_with("GET /sub.srt"));
    }

    #[test]
    fn download_proxy_policy_is_checked_after_redirect_resolution() {
        let proxy = explicit_proxy(Some("origin.example.test"));
        let base = "https://api.opensubtitles.com/api/v1";
        let start = "https://origin.example.test/start";

        assert!(validate_download_target(base, start, Some(&proxy)).is_ok());
        let same_origin_redirect = resolve_redirect_url(start, "/next").unwrap();
        assert!(validate_download_target(base, &same_origin_redirect, Some(&proxy)).is_ok());

        let proxied_redirect =
            resolve_redirect_url(start, "https://cdn.example.test/final").unwrap();
        let err = validate_download_target(base, &proxied_redirect, Some(&proxy)).unwrap_err();
        assert!(matches!(err, CoreError::Config(_)), "{err:?}");
        let message = err.to_string();
        assert!(message.contains("NO_PROXY"), "{message}");
        assert!(!message.contains("origin.example.test"), "{message}");
        assert!(!message.contains("cdn.example.test"), "{message}");
        assert!(!message.contains("/final"), "{message}");
        assert!(!message.contains("proxy.invalid"), "{message}");
    }
}
