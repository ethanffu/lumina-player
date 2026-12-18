//! Pure open-file normalization and routing for macOS Apple Events/CLI.
//!
//! Self-contained Rust `std` only so the logic is unit-testable on Linux.
//! Finder/LaunchServices open events arrive as local paths or `file://` URLs
//! in the primary app delegate; CLI invocations may forward paths over the
//! existing Unix-socket IPC or open them locally on first launch.
//!
//! Compass's macOS adapter should:
//! 1. Collect raw path/URL strings in arrival order.
//! 2. Call [`route_open_inputs`] with [`InvocationRole::Primary`] for Apple
//!    Events/first launch or [`InvocationRole::Secondary`] for a CLI invocation
//!    that detected a running primary.
//! 3. Translate each [`OpenIntent`] into the shared platform command:
//!    `OpenIntent::OpenPaths { paths, enqueue }` ->
//!    `PlatformCommand::OpenPaths { paths, enqueue }`;
//!    `OpenIntent::Raise` -> `PlatformCommand::Raise`.
//! 4. On [`OpenRouteOutcome::Rejected`], surface the message to the user and
//!    do not forward startup-only flags (`--hwdec`, `--software-render`) to an
//!    existing instance. Those flags are only valid for a primary startup and
//!    are deliberately absent from the returned open intents.
//!
//! The normalized paths/URLs are strings; the adapter can pass them through
//! the shared `lumina_platform::source_from_arg` path/URI conversion before
//! loading them. Normalization is pure (no filesystem access): it trims
//! surrounding whitespace, rejects blank/NUL/invalid UTF-8 `file://` inputs,
//! decodes local `file://` URLs safely, preserves order and deduplicates
//! normalized entries.

use std::collections::HashSet;

const FILE_SCHEME_PREFIX: &str = "file://";

fn hex_value(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn decode_percent_escape(bytes: &[u8], index: usize) -> Option<u8> {
    if bytes.get(index) != Some(&b'%') {
        return None;
    }
    let high = hex_value(*bytes.get(index + 1)?)?;
    let low = hex_value(*bytes.get(index + 2)?)?;
    Some((high << 4) | low)
}

fn percent_decode_bytes(input: &str) -> Vec<u8> {
    let bytes = input.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if let Some(decoded_byte) = decode_percent_escape(bytes, index) {
            decoded.push(decoded_byte);
            index += 3;
            continue;
        }
        decoded.push(bytes[index]);
        index += 1;
    }
    decoded
}

fn strip_file_scheme(raw: &str) -> Option<&str> {
    let prefix_len = FILE_SCHEME_PREFIX.len();
    if raw.len() >= prefix_len && raw.as_bytes()[..prefix_len].eq_ignore_ascii_case(b"file://") {
        Some(&raw[prefix_len..])
    } else {
        None
    }
}

/// Extract the local path portion of a `file://` URI authority/path string.
/// Only empty (file:///path) or `localhost` authorities are accepted.
fn local_file_uri_path(rest: &str) -> Option<&str> {
    if rest.starts_with('/') {
        return Some(rest);
    }
    let host_prefix = b"localhost";
    if rest.len() >= host_prefix.len()
        && rest.as_bytes()[..host_prefix.len()].eq_ignore_ascii_case(host_prefix)
    {
        let after_host = &rest[host_prefix.len()..];
        if after_host.is_empty() {
            return Some("/");
        }
        if after_host.starts_with('/') {
            return Some(after_host);
        }
    }
    None
}

fn decode_local_file_uri(rest: &str) -> Option<String> {
    let encoded_path = local_file_uri_path(rest)?;
    let bytes = percent_decode_bytes(encoded_path);
    if bytes.contains(&0) {
        return None;
    }
    String::from_utf8(bytes).ok()
}

/// Normalize one incoming open input. Returns `None` for blank/unsafe input.
///
/// Local paths and non-`file://` URIs are trimmed and returned unchanged.
/// Local `file://` URLs (`file:///...` and `file://localhost/...`) are
/// percent-decoded to local paths; remote hosts, invalid UTF-8 bytes and NUL
/// bytes are rejected. Invalid percent escapes stay literal (matching the
/// shared `source_from_arg` behavior).
pub fn normalize_open_input(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.contains('\0') {
        return None;
    }
    if let Some(rest) = strip_file_scheme(trimmed) {
        return decode_local_file_uri(rest);
    }
    Some(trimmed.to_string())
}

/// Normalize an ordered stream of open inputs: trim/reject blanks and invalid
/// inputs, decode safe local `file://` URLs, preserve first-seen order and
/// deduplicate normalized entries.
pub fn normalize_open_inputs<I, S>(inputs: I) -> Vec<String>
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let mut normalized = Vec::new();
    let mut seen = HashSet::new();
    for input in inputs {
        let Some(path) = normalize_open_input(input.as_ref()) else {
            continue;
        };
        if seen.insert(path.clone()) {
            normalized.push(path);
        }
    }
    normalized
}

/// Startup-only CLI flags that cannot be forwarded to an existing instance.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LaunchFlags {
    /// `--hwdec <MODE>` requested on the command line.
    pub hwdec: Option<String>,
    /// `--software-render` requested on the command line.
    pub software_render: bool,
}

impl LaunchFlags {
    pub fn none() -> Self {
        Self::default()
    }

    pub fn with_hwdec(mode: impl Into<String>) -> Self {
        Self {
            hwdec: Some(mode.into()),
            software_render: false,
        }
    }

    /// True when a startup-only CLI flag is present.
    pub fn has_launch_flags(&self) -> bool {
        self.hwdec.is_some() || self.software_render
    }

    /// Requested flag names in the same order as the app's rejection message.
    pub fn requested_flag_names(&self) -> Vec<&'static str> {
        let mut flags = Vec::new();
        if self.hwdec.is_some() {
            flags.push("--hwdec");
        }
        if self.software_render {
            flags.push("--software-render");
        }
        flags
    }

    /// Message explaining why these flags cannot be forwarded to a running
    /// instance, or `None` when no launch flags were requested.
    pub fn rejection_reason(&self) -> Option<String> {
        let flags = self.requested_flag_names();
        if flags.is_empty() {
            return None;
        }
        Some(format!(
            "cannot apply {} while another Lumina Player instance is running; quit it and start lumina-player with the flag again",
            flags.join(" and ")
        ))
    }
}

/// Convenience wrapper mirroring the app's existing rejection helper.
pub fn launch_flags_rejection(flags: &LaunchFlags) -> Option<String> {
    flags.rejection_reason()
}

/// Which instance handles the open request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InvocationRole {
    /// Apple Event delivered to the running app, or a CLI invocation with no
    /// primary instance that becomes primary and applies launch flags itself.
    Primary,
    /// A CLI invocation (or forwarded open request) targeting an existing
    /// primary instance.
    Secondary,
}

/// App-level intent mirroring `PlatformCommand::OpenPaths` and `Raise`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenIntent {
    OpenPaths { paths: Vec<String>, enqueue: bool },
    Raise,
}

/// Result of routing an open request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OpenRouteOutcome {
    /// Commands to inject into the primary UI command channel (or forward to
    /// it). For an empty input this is just `[Raise]`.
    Commands(Vec<OpenIntent>),
    /// The request cannot be honored; surface the message and do not forward.
    Rejected(String),
}

/// Normalize inputs and route them for primary or secondary invocation.
///
/// Secondary invocations carrying `--hwdec`/`--software-render` are rejected
/// before any open intent is produced, even when no paths were supplied,
/// mirroring the existing app IPC behavior. Primary invocations may apply
/// those flags locally; the flags are never included in the returned open
/// intents. Non-empty paths become `OpenPaths { paths, enqueue }` followed by
/// `Raise`; empty inputs produce `[Raise]` only.
pub fn route_open_inputs<I, S>(
    role: InvocationRole,
    inputs: I,
    enqueue: bool,
    launch_flags: &LaunchFlags,
) -> OpenRouteOutcome
where
    I: IntoIterator<Item = S>,
    S: AsRef<str>,
{
    let rejection = match role {
        InvocationRole::Secondary => launch_flags.rejection_reason(),
        InvocationRole::Primary => None,
    };
    if let Some(message) = rejection {
        return OpenRouteOutcome::Rejected(message);
    }

    let paths = normalize_open_inputs(inputs);
    let mut intents = Vec::new();
    if !paths.is_empty() {
        intents.push(OpenIntent::OpenPaths { paths, enqueue });
    }
    intents.push(OpenIntent::Raise);
    OpenRouteOutcome::Commands(intents)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_trims_rejects_blanks_preserves_order_and_dedupes() {
        let paths = normalize_open_inputs([
            "  /Volumes/Media/episode 2.mkv  ",
            "",
            "   ",
            "/Volumes/Media/a.mp3",
            "/Volumes/Media/episode 2.mkv",
            "\t/Volumes/Media/a.mp3\n",
            "/Volumes/Media/next.flac",
        ]);
        assert_eq!(
            paths,
            vec![
                "/Volumes/Media/episode 2.mkv".to_string(),
                "/Volumes/Media/a.mp3".to_string(),
                "/Volumes/Media/next.flac".to_string(),
            ]
        );
    }

    #[test]
    fn empty_input_produces_no_paths() {
        let empty: Vec<String> = Vec::new();
        assert!(normalize_open_inputs(empty).is_empty());
        assert!(normalize_open_inputs(["", "   ", "\t"]).is_empty());
    }

    #[test]
    fn decodes_local_file_urls_safely() {
        assert_eq!(
            normalize_open_input("file:///tmp/My%20Movie.mp4"),
            Some("/tmp/My Movie.mp4".to_string())
        );
        assert_eq!(
            normalize_open_input("file://localhost/tmp/a%23b%25c.mp4"),
            Some("/tmp/a#b%c.mp4".to_string())
        );
        assert_eq!(
            normalize_open_input("FILE://LOCALHOST/tmp/Upper%20Case.mp4"),
            Some("/tmp/Upper Case.mp4".to_string())
        );
        assert_eq!(
            normalize_open_input("file:///tmp/%E7%94%B5%E5%BD%B1.mkv"),
            Some("/tmp/电影.mkv".to_string())
        );
        assert_eq!(
            normalize_open_input("file:///tmp/100%zz.mp4"),
            Some("/tmp/100%zz.mp4".to_string())
        );
        assert_eq!(
            normalize_open_input("  file://localhost  "),
            Some("/".to_string())
        );
    }

    #[test]
    fn rejects_remote_file_hosts_invalid_utf8_and_nul_inputs() {
        assert_eq!(
            normalize_open_input("file://remotehost/share/movie.mp4"),
            None
        );
        assert_eq!(normalize_open_input("file://"), None);
        assert_eq!(normalize_open_input("file:///tmp/%FFmovie.mkv"), None);
        assert_eq!(normalize_open_input("file:///tmp/a%00b.mp4"), None);
        assert_eq!(normalize_open_input("/tmp/a\0b.mp4"), None);
        assert_eq!(normalize_open_input("   "), None);
    }

    #[test]
    fn preserves_other_uris_and_paths_with_inner_spaces() {
        assert_eq!(
            normalize_open_input(" https://example.com/video.mp4 "),
            Some("https://example.com/video.mp4".to_string())
        );
        assert_eq!(
            normalize_open_input("/tmp/ leading and trailing .mp3 "),
            Some("/tmp/ leading and trailing .mp3".to_string())
        );
    }

    #[test]
    fn deduplicates_after_file_url_decoding() {
        let paths = normalize_open_inputs([
            " /tmp/a b.mp4 ",
            "file:///tmp/a%20b.mp4",
            "/tmp/a b.mp4",
            "https://example.com/a.mp4",
        ]);
        assert_eq!(
            paths,
            vec![
                "/tmp/a b.mp4".to_string(),
                "https://example.com/a.mp4".to_string(),
            ]
        );
    }

    #[test]
    fn primary_apple_event_routes_open_paths_then_raise() {
        let outcome = route_open_inputs(
            InvocationRole::Primary,
            ["/tmp/movie.mkv", "file:///tmp/Intro%20Song.flac"],
            false,
            &LaunchFlags::none(),
        );
        assert_eq!(
            outcome,
            OpenRouteOutcome::Commands(vec![
                OpenIntent::OpenPaths {
                    paths: vec!["/tmp/movie.mkv".into(), "/tmp/Intro Song.flac".into()],
                    enqueue: false,
                },
                OpenIntent::Raise,
            ])
        );
    }

    #[test]
    fn empty_input_routes_raise_only() {
        let outcome = route_open_inputs(
            InvocationRole::Primary,
            Vec::<String>::new(),
            false,
            &LaunchFlags::none(),
        );
        assert_eq!(outcome, OpenRouteOutcome::Commands(vec![OpenIntent::Raise]));

        let secondary = route_open_inputs(
            InvocationRole::Secondary,
            [" ", ""],
            true,
            &LaunchFlags::none(),
        );
        assert_eq!(
            secondary,
            OpenRouteOutcome::Commands(vec![OpenIntent::Raise])
        );
    }

    #[test]
    fn secondary_cli_forward_preserves_enqueue_and_order() {
        let outcome = route_open_inputs(
            InvocationRole::Secondary,
            ["/tmp/a.mp4", "/tmp/b.mp4"],
            true,
            &LaunchFlags::none(),
        );
        assert_eq!(
            outcome,
            OpenRouteOutcome::Commands(vec![
                OpenIntent::OpenPaths {
                    paths: vec!["/tmp/a.mp4".into(), "/tmp/b.mp4".into()],
                    enqueue: true,
                },
                OpenIntent::Raise,
            ])
        );
    }

    #[test]
    fn secondary_launch_flags_are_rejected_and_never_forwarded() {
        let hwdec = LaunchFlags::with_hwdec("videotoolbox");
        let outcome =
            route_open_inputs(InvocationRole::Secondary, ["/tmp/movie.mkv"], false, &hwdec);
        let OpenRouteOutcome::Rejected(message) = outcome else {
            panic!("expected launch-flag rejection");
        };
        assert!(message.contains("--hwdec"));
        assert!(!message.contains("--software-render"));
        assert!(message.contains("running"));
        assert!(message.contains("lumina-player"));

        let both = LaunchFlags {
            hwdec: Some("videotoolbox".into()),
            software_render: true,
        };
        let OpenRouteOutcome::Rejected(message) =
            route_open_inputs(InvocationRole::Secondary, ["/tmp/movie.mkv"], false, &both)
        else {
            panic!("expected launch-flag rejection");
        };
        assert!(message.contains("--hwdec and --software-render"));

        // Even an empty secondary request is rejected when launch flags exist.
        let OpenRouteOutcome::Rejected(message) = route_open_inputs(
            InvocationRole::Secondary,
            Vec::<String>::new(),
            false,
            &LaunchFlags {
                hwdec: None,
                software_render: true,
            },
        ) else {
            panic!("expected launch-flag rejection");
        };
        assert!(message.contains("--software-render"));
        assert!(!message.contains("--hwdec"));
    }

    #[test]
    fn primary_launch_flags_are_allowed_and_not_included_in_open_intents() {
        let flags = LaunchFlags {
            hwdec: Some("videotoolbox".into()),
            software_render: true,
        };
        assert!(flags.has_launch_flags());
        assert_eq!(
            flags.requested_flag_names(),
            vec!["--hwdec", "--software-render"]
        );
        assert_eq!(
            launch_flags_rejection(&flags),
            Some(
                "cannot apply --hwdec and --software-render while another Lumina Player instance is running; quit it and start lumina-player with the flag again"
                    .to_string()
            )
        );
        assert_eq!(launch_flags_rejection(&LaunchFlags::none()), None);

        let outcome = route_open_inputs(InvocationRole::Primary, ["/tmp/movie.mkv"], false, &flags);
        assert_eq!(
            outcome,
            OpenRouteOutcome::Commands(vec![
                OpenIntent::OpenPaths {
                    paths: vec!["/tmp/movie.mkv".into()],
                    enqueue: false,
                },
                OpenIntent::Raise,
            ])
        );
    }
}
