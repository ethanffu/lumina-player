//! Pure logic for the Windows named-pipe IPC transport.
//!
//! This module intentionally has no Win32 or crate-local dependencies so it
//! can be compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_named_pipe_ipc.rs` with
//! `#[path = "../src/windows/ipc_logic.rs"] mod ipc_logic;`.

use std::ffi::OsStr;

use serde::Serialize;
use serde::de::DeserializeOwned;

/// Prefix shared by the default per-user pipe names.
pub const PIPE_PREFIX: &str = r"\\.\pipe\lumina-player-";
/// Windows named-pipe namespace prefix.
pub const PIPE_PATH_PREFIX: &str = r"\\.\pipe\";
/// Environment override for the named pipe (analogous to `LUMINA_SOCKET`).
pub const ENV_PIPE: &str = "LUMINA_PIPE";
/// Disables the single-instance bind/forward path when set to a non-empty
/// value other than `0` (same semantics as the shared Unix transport).
pub const ENV_NO_IPC: &str = "LUMINA_NO_IPC";
/// Maximum accepted pipe path length in characters (Windows limit).
pub const MAX_PIPE_NAME_LEN: usize = 256;
/// Maximum accepted request line size in bytes.
pub const MAX_IPC_LINE_BYTES: usize = 64 * 1024;
/// Upper bound on concurrently handled client connections.
pub const MAX_CONCURRENT_CLIENTS: usize = 64;
/// Per-client read/write timeout in milliseconds.
pub const CLIENT_IO_TIMEOUT_MS: u32 = 1500;
/// Client connect/forward timeout in milliseconds.
pub const CONNECT_IO_TIMEOUT_MS: u32 = 3000;

const OK_REPLY: &[u8] = b"OK\n";

/// Returns whether `LUMINA_NO_IPC` disables the single-instance IPC path.
pub fn ipc_disabled(value: Option<&OsStr>) -> bool {
    value
        .map(|value| !value.is_empty() && value != OsStr::new("0"))
        .unwrap_or(false)
}

/// Derive the default pipe name from a stable per-user identity (normally the
/// string form of the current user SID).
pub fn pipe_name_for_identity(identity: &str) -> Result<String, String> {
    if identity.is_empty() {
        return Err("current Windows user identity is empty".into());
    }
    let encoded = encode_identity(identity);
    let full = format!("{PIPE_PREFIX}{encoded}");
    if full.len() <= MAX_PIPE_NAME_LEN {
        return Ok(full);
    }
    // The encoded identity can only exceed the limit for unusually long
    // fallback identities; use a deterministic hash so both processes still
    // derive the same (length-bounded) pipe name.
    let hash = fnv1a64(identity.as_bytes());
    let hashed = format!("{PIPE_PREFIX}{hash:016x}");
    if hashed.len() <= MAX_PIPE_NAME_LEN {
        Ok(hashed)
    } else {
        Err("named pipe name exceeds the Windows length limit".into())
    }
}

/// Resolve the effective pipe name from the optional `LUMINA_PIPE` override
/// and user identity.
pub fn resolve_pipe_name(
    pipe_override: Option<&OsStr>,
    identity: Option<&str>,
) -> Result<String, String> {
    if let Some(raw) = pipe_override.filter(|value| !value.is_empty()) {
        return normalize_pipe_override(raw);
    }
    let identity = identity
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| "unable to determine current Windows user identity".to_string())?;
    pipe_name_for_identity(identity)
}

/// Validate a full named-pipe path (`\\.\pipe\<name>`).
pub fn validate_pipe_path(pipe_name: &str) -> Result<(), String> {
    let suffix = pipe_name
        .strip_prefix(PIPE_PATH_PREFIX)
        .ok_or_else(|| "IPC pipe path must start with \\\\.\\pipe\\".to_string())?;
    if suffix.is_empty() {
        return Err("IPC pipe name must not be empty".into());
    }
    if pipe_name.len() > MAX_PIPE_NAME_LEN {
        return Err("IPC pipe name exceeds the Windows length limit".into());
    }
    if suffix
        .bytes()
        .any(|byte| !(0x20..=0x7e).contains(&byte) || byte == b'\\' || byte == b'/')
    {
        return Err("IPC pipe name contains unsupported characters".into());
    }
    Ok(())
}

fn normalize_pipe_override(raw: &OsStr) -> Result<String, String> {
    let raw = raw
        .to_str()
        .ok_or_else(|| "LUMINA_PIPE is not valid UTF-8".to_string())?;
    if raw.is_empty() {
        return Err("LUMINA_PIPE must not be empty".into());
    }
    let full = if raw.starts_with(PIPE_PATH_PREFIX) {
        raw.to_string()
    } else {
        if raw.contains('\\') || raw.contains('/') {
            return Err("LUMINA_PIPE must be a bare pipe name or start with \\\\.\\pipe\\".into());
        }
        format!("{PIPE_PATH_PREFIX}{raw}")
    };
    validate_pipe_path(&full)?;
    Ok(full)
}

fn encode_identity(identity: &str) -> String {
    let mut encoded = String::with_capacity(identity.len());
    for byte in identity.bytes() {
        if byte.is_ascii_alphanumeric() || byte == b'-' {
            encoded.push(char::from(byte));
        } else {
            encoded.push('_');
            encoded.push(hex_digit(byte >> 4));
            encoded.push(hex_digit(byte & 0x0f));
        }
    }
    encoded
}

fn hex_digit(nibble: u8) -> char {
    match nibble {
        0..=9 => char::from(b'0' + nibble),
        _ => char::from(b'A' + (nibble - 10)),
    }
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Startup-only CLI flags cannot be applied to an already running primary
/// instance; mirror the app-level rejection message for the Windows handler.
pub fn launch_flags_rejection(hwdec: Option<&str>, software_render: bool) -> Option<String> {
    if hwdec.is_none() && !software_render {
        return None;
    }
    let mut flags = Vec::new();
    if hwdec.is_some() {
        flags.push("--hwdec");
    }
    if software_render {
        flags.push("--software-render");
    }
    Some(format!(
        "cannot apply {} while another Lumina Player instance is running; quit it and start lumina-player with the flag again",
        flags.join(" and ")
    ))
}

/// Encode a request as one newline-terminated JSON line.
pub fn encode_request_line<T: Serialize>(request: &T) -> Result<Vec<u8>, String> {
    let mut line =
        serde_json::to_string(request).map_err(|err| format!("failed to encode request: {err}"))?;
    line.push('\n');
    Ok(line.into_bytes())
}

/// Format an `ERR <message>` reply with embedded line breaks sanitized.
pub fn format_error_reply(message: &str) -> Vec<u8> {
    let sanitized: String = message
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' => ' ',
            _ => ch,
        })
        .collect();
    format!("ERR {sanitized}\n").into_bytes()
}

/// Format a handler outcome as `OK\n` or `ERR ...\n`.
pub fn format_reply(result: Result<(), String>) -> Vec<u8> {
    match result {
        Ok(()) => OK_REPLY.to_vec(),
        Err(message) => format_error_reply(&message),
    }
}

/// Byte offset just past the first newline in `bytes`, if any.
pub fn find_line_end(bytes: &[u8]) -> Option<usize> {
    bytes
        .iter()
        .position(|&byte| byte == b'\n')
        .map(|index| index + 1)
}

/// Whether a bounded request read should be rejected as too long, matching
/// the Unix `take(MAX_IPC_LINE_BYTES)` behavior.
pub fn line_is_too_long(line_len: usize, ends_with_newline: bool) -> bool {
    line_len >= MAX_IPC_LINE_BYTES && !ends_with_newline
}

/// Decode one request line and dispatch it to `handler`, returning the wire
/// reply. Invalid UTF-8 and invalid JSON produce the same `ERR` replies as
/// the Unix transport.
pub fn process_request_line<T, F>(line: &str, handler: F) -> Vec<u8>
where
    T: DeserializeOwned,
    F: FnOnce(T) -> Result<(), String>,
{
    match serde_json::from_str::<T>(line) {
        Ok(request) => format_reply(handler(request)),
        Err(err) => format_error_reply(&format!("invalid request: {err}")),
    }
}

/// Byte-oriented variant of [`process_request_line`] used by the pipe
/// server.
pub fn process_request_bytes<T, F>(bytes: &[u8], handler: F) -> Vec<u8>
where
    T: DeserializeOwned,
    F: FnOnce(T) -> Result<(), String>,
{
    let line = match std::str::from_utf8(bytes) {
        Ok(line) => line,
        Err(_) => return format_error_reply("read failed: stream did not contain valid UTF-8"),
    };
    process_request_line(line, handler)
}

/// Parsed reply from the primary instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedReply {
    Accepted,
    Rejected(String),
    Protocol(String),
}

/// Parse an `OK` / `ERR <message>` reply line exactly like the Unix client.
pub fn parse_reply(reply: &str) -> ParsedReply {
    let reply = reply.trim();
    if reply == "OK" {
        ParsedReply::Accepted
    } else if let Some(message) = reply.strip_prefix("ERR ") {
        ParsedReply::Rejected(message.to_string())
    } else if reply.is_empty() {
        ParsedReply::Protocol("primary instance closed the connection".into())
    } else {
        ParsedReply::Protocol(format!("unexpected reply: {reply}"))
    }
}

/// How a failed client connect attempt should be classified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConnectDisposition {
    NotRunning,
    RetryBusy,
    Io,
}

/// Classify a Win32 connect error code (raw OS error).
pub fn classify_connect_error(raw_os_error: Option<i32>) -> ConnectDisposition {
    match raw_os_error {
        Some(2 | 3 | 109 | 232 | 233) => ConnectDisposition::NotRunning,
        Some(231) => ConnectDisposition::RetryBusy,
        _ => ConnectDisposition::Io,
    }
}

/// Whether a Win32 error code means the other pipe endpoint closed.
pub fn is_pipe_closed_error(raw_os_error: Option<i32>) -> bool {
    matches!(raw_os_error, Some(109 | 232 | 233))
}

/// Result of probing whether a pipe currently has a live instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeDisposition {
    Live,
    Gone,
    Io,
}

/// Classify the result of opening an existing pipe for probing (`None` means
/// the open succeeded).
pub fn classify_probe_result(raw_os_error: Option<i32>) -> ProbeDisposition {
    match raw_os_error {
        None => ProbeDisposition::Live,
        // Pipe exists but is protected or saturated: a live server owns it.
        Some(5 | 231) => ProbeDisposition::Live,
        Some(2 | 3 | 109 | 232 | 233) => ProbeDisposition::Gone,
        _ => ProbeDisposition::Io,
    }
}

/// How a failed named-pipe creation should be classified.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BindDisposition {
    AlreadyRunning,
    Io,
}

/// Classify a Win32 error from `CreateNamedPipeW` with
/// `FILE_FLAG_FIRST_PIPE_INSTANCE`.
pub fn classify_bind_error(raw_os_error: Option<i32>) -> BindDisposition {
    match raw_os_error {
        // ERROR_ACCESS_DENIED (existing first instance), ERROR_ALREADY_EXISTS,
        // ERROR_PIPE_BUSY.
        Some(5 | 183 | 231) => BindDisposition::AlreadyRunning,
        _ => BindDisposition::Io,
    }
}
