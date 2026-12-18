//! Linux-runnable tests for the pure logic of the Windows named-pipe IPC
//! transport (`crates/lumina-platform/src/windows/ipc_logic.rs`).

#[path = "../src/windows/ipc_logic.rs"]
mod ipc_logic;

use std::ffi::OsStr;

use lumina_platform::ipc::IpcRequest;

fn request_with_paths(paths: &[&str], enqueue: bool) -> IpcRequest {
    IpcRequest::new(
        paths.iter().map(|path| (*path).to_string()).collect(),
        enqueue,
    )
}

#[test]
fn wire_request_encoding_matches_shared_protocol() {
    let request = request_with_paths(&[r"C:\Users\me\clip 1.mp4"], true);
    let encoded = ipc_logic::encode_request_line(&request).unwrap();
    assert_eq!(
        String::from_utf8(encoded.clone()).unwrap(),
        "{\"paths\":[\"C:\\\\Users\\\\me\\\\clip 1.mp4\"],\"enqueue\":true}\n"
    );
    let expected = request.clone();
    let reply = ipc_logic::process_request_bytes::<IpcRequest, _>(&encoded, |decoded| {
        assert_eq!(decoded, expected);
        assert_eq!(decoded.paths, vec![r"C:\Users\me\clip 1.mp4".to_string()]);
        assert!(decoded.enqueue);
        assert!(!decoded.has_launch_flags());
        Ok(())
    });
    assert_eq!(reply, b"OK\n");

    // `enqueue` and launch flags remain optional for legacy peers.
    let legacy: IpcRequest = serde_json::from_str("{\"paths\":[\"C:\\\\a.mp4\"]}").unwrap();
    assert!(!legacy.enqueue);
    assert_eq!(legacy.hwdec, None);
    assert!(!legacy.software_render);
    assert!(!legacy.has_launch_flags());
}

#[test]
fn launch_flags_round_trip_and_rejection_matches_app_message() {
    let flagged = request_with_paths(&[r"C:\media\a.mp4"], false)
        .with_launch_flags(Some("d3d11va".into()), true);
    let encoded = ipc_logic::encode_request_line(&flagged).unwrap();
    let text = String::from_utf8(encoded.clone()).unwrap();
    assert_eq!(
        text,
        "{\"paths\":[\"C:\\\\media\\\\a.mp4\"],\"enqueue\":false,\"hwdec\":\"d3d11va\",\"software_render\":true}\n"
    );

    let reply = ipc_logic::process_request_bytes::<IpcRequest, _>(&encoded, |request| {
        if let Some(rejection) =
            ipc_logic::launch_flags_rejection(request.hwdec.as_deref(), request.software_render)
        {
            return Err(rejection);
        }
        Ok(())
    });
    assert_eq!(
        String::from_utf8(reply).unwrap(),
        "ERR cannot apply --hwdec and --software-render while another Lumina Player instance is running; quit it and start lumina-player with the flag again\n"
    );

    assert_eq!(ipc_logic::launch_flags_rejection(None, false), None);
    assert!(
        ipc_logic::launch_flags_rejection(Some("off"), false)
            .unwrap()
            .contains("--hwdec")
    );
    assert!(
        ipc_logic::launch_flags_rejection(None, true)
            .unwrap()
            .contains("--software-render")
    );
}

#[test]
fn process_request_line_handles_ok_err_and_invalid_input() {
    let line = "{\"paths\":[\"/a.mp4\"],\"enqueue\":false}\n";
    let ok = ipc_logic::process_request_line::<IpcRequest, _>(line, |_| Ok(()));
    assert_eq!(ok, b"OK\n");

    let rejected = ipc_logic::process_request_line::<IpcRequest, _>(line, |_| {
        Err("first line\nsecond\rthird".into())
    });
    assert_eq!(rejected, b"ERR first line second third\n");

    let queued_error = ipc_logic::process_request_line::<IpcRequest, _>(line, |_| {
        Err("UI loop is not running".into())
    });
    assert_eq!(queued_error, b"ERR UI loop is not running\n");

    let invalid = ipc_logic::process_request_bytes::<IpcRequest, _>(b"{not json\n", |_| Ok(()));
    let invalid = String::from_utf8(invalid).unwrap();
    assert!(invalid.starts_with("ERR invalid request: "), "{invalid:?}");
    assert!(invalid.ends_with('\n'));

    let invalid_utf8 = ipc_logic::process_request_bytes::<IpcRequest, _>(&[0xff, 0xfe], |_| Ok(()));
    assert_eq!(
        invalid_utf8,
        b"ERR read failed: stream did not contain valid UTF-8\n"
    );
}

#[test]
fn reply_parsing_matches_unix_semantics() {
    assert_eq!(
        ipc_logic::parse_reply("OK\n"),
        ipc_logic::ParsedReply::Accepted
    );
    assert_eq!(
        ipc_logic::parse_reply("  OK \r\n"),
        ipc_logic::ParsedReply::Accepted
    );
    assert_eq!(
        ipc_logic::parse_reply("ERR nothing to open\n"),
        ipc_logic::ParsedReply::Rejected("nothing to open".into())
    );
    assert_eq!(
        ipc_logic::parse_reply("ERR first line second\n"),
        ipc_logic::ParsedReply::Rejected("first line second".into())
    );
    assert_eq!(
        ipc_logic::parse_reply(""),
        ipc_logic::ParsedReply::Protocol("primary instance closed the connection".into())
    );
    assert_eq!(
        ipc_logic::parse_reply("ERR\n"),
        ipc_logic::ParsedReply::Protocol("unexpected reply: ERR".into())
    );
    assert_eq!(
        ipc_logic::parse_reply("garbage"),
        ipc_logic::ParsedReply::Protocol("unexpected reply: garbage".into())
    );
}

#[test]
fn error_replies_sanitize_newlines() {
    assert_eq!(
        ipc_logic::format_error_reply("first\nsecond\rthird"),
        b"ERR first second third\n"
    );
    assert_eq!(
        ipc_logic::format_reply(Err("bad\nreply".into())),
        b"ERR bad reply\n"
    );
    assert_eq!(ipc_logic::format_reply(Ok(())), b"OK\n");
}

#[test]
fn line_framing_helpers_match_bounded_reads() {
    assert_eq!(ipc_logic::find_line_end(b"{\"paths\":[]}\nrest"), Some(13));
    assert_eq!(ipc_logic::find_line_end(b"no newline"), None);
    assert!(!ipc_logic::line_is_too_long(10, false));
    assert!(!ipc_logic::line_is_too_long(
        ipc_logic::MAX_IPC_LINE_BYTES - 1,
        false
    ));
    assert!(!ipc_logic::line_is_too_long(
        ipc_logic::MAX_IPC_LINE_BYTES,
        true
    ));
    assert!(ipc_logic::line_is_too_long(
        ipc_logic::MAX_IPC_LINE_BYTES,
        false
    ));
    assert!(ipc_logic::line_is_too_long(
        ipc_logic::MAX_IPC_LINE_BYTES + 1,
        false
    ));
}

#[test]
fn pipe_names_derive_from_sid_and_fallback_identity() {
    let sid = "S-1-5-21-1111111111-2222222222-3333333333-1001";
    assert_eq!(
        ipc_logic::pipe_name_for_identity(sid).unwrap(),
        r"\\.\pipe\lumina-player-S-1-5-21-1111111111-2222222222-3333333333-1001"
    );
    assert_eq!(
        ipc_logic::resolve_pipe_name(None, Some(sid)).unwrap(),
        format!(r"\\.\pipe\lumina-player-{sid}")
    );
    assert!(
        ipc_logic::resolve_pipe_name(None, None)
            .unwrap_err()
            .contains("identity")
    );
    assert!(ipc_logic::pipe_name_for_identity("").is_err());

    let fallback = ipc_logic::pipe_name_for_identity(r"CONTOSO\Alice Smith").unwrap();
    assert_eq!(fallback, r"\\.\pipe\lumina-player-CONTOSO_5CAlice_20Smith");
    assert_ne!(
        ipc_logic::pipe_name_for_identity(r"CONTOSO\Alice").unwrap(),
        ipc_logic::pipe_name_for_identity("CONTOSO_5CAlice").unwrap()
    );

    let long_identity = "S-".to_string() + &"1-".repeat(200);
    let first = ipc_logic::pipe_name_for_identity(&long_identity).unwrap();
    let second = ipc_logic::pipe_name_for_identity(&long_identity).unwrap();
    assert_eq!(first, second);
    assert!(first.len() <= ipc_logic::MAX_PIPE_NAME_LEN);
    assert!(first.starts_with(ipc_logic::PIPE_PREFIX));
    let other = ipc_logic::pipe_name_for_identity(&(long_identity + "-other")).unwrap();
    assert_ne!(first, other);
}

#[test]
fn pipe_override_validation() {
    assert_eq!(
        ipc_logic::resolve_pipe_name(Some(OsStr::new(r"\\.\pipe\lumina-player-test-123")), None)
            .unwrap(),
        r"\\.\pipe\lumina-player-test-123"
    );
    assert_eq!(
        ipc_logic::resolve_pipe_name(Some(OsStr::new("custom-test")), None).unwrap(),
        r"\\.\pipe\custom-test"
    );
    assert_eq!(
        ipc_logic::resolve_pipe_name(Some(OsStr::new("")), Some("S-1-5-21-1")).unwrap(),
        r"\\.\pipe\lumina-player-S-1-5-21-1"
    );
    assert!(ipc_logic::resolve_pipe_name(Some(OsStr::new("")), None).is_err());
    assert!(
        ipc_logic::resolve_pipe_name(Some(OsStr::new(r"bad\name")), None)
            .unwrap_err()
            .contains("bare pipe name")
    );
    assert!(ipc_logic::resolve_pipe_name(Some(OsStr::new(r"\\.\pipe\bad\name")), None).is_err());
    assert!(ipc_logic::resolve_pipe_name(Some(OsStr::new(r"\\.\pipe\")), None).is_err());
    assert!(ipc_logic::resolve_pipe_name(Some(OsStr::new("bad/name")), None).is_err());
    let too_long = "a".repeat(ipc_logic::MAX_PIPE_NAME_LEN);
    assert!(ipc_logic::resolve_pipe_name(Some(OsStr::new(&too_long)), None).is_err());
    assert!(ipc_logic::validate_pipe_path(r"not-a-pipe").is_err());
    assert!(ipc_logic::validate_pipe_path(r"\\.\pipe\valid-name").is_ok());
}

#[test]
fn no_ipc_environment_parser_matches_app_escape_hatch() {
    assert_eq!(ipc_logic::ENV_NO_IPC, "LUMINA_NO_IPC");
    assert_eq!(ipc_logic::ENV_PIPE, "LUMINA_PIPE");
    let max_clients = std::hint::black_box(ipc_logic::MAX_CONCURRENT_CLIENTS);
    let client_timeout = std::hint::black_box(ipc_logic::CLIENT_IO_TIMEOUT_MS);
    let connect_timeout = std::hint::black_box(ipc_logic::CONNECT_IO_TIMEOUT_MS);
    assert!(max_clients >= 2);
    assert!(client_timeout > 0);
    assert!(connect_timeout >= client_timeout);
    assert!(!ipc_logic::ipc_disabled(None));
    assert!(!ipc_logic::ipc_disabled(Some(OsStr::new(""))));
    assert!(!ipc_logic::ipc_disabled(Some(OsStr::new("0"))));
    assert!(ipc_logic::ipc_disabled(Some(OsStr::new("1"))));
    assert!(ipc_logic::ipc_disabled(Some(OsStr::new("off"))));
    assert!(ipc_logic::ipc_disabled(Some(OsStr::new("00"))));
}

#[test]
fn connect_probe_and_bind_error_classification() {
    use ipc_logic::BindDisposition;
    use ipc_logic::ConnectDisposition;
    use ipc_logic::ProbeDisposition;

    for code in [2, 3, 109, 232, 233] {
        assert_eq!(
            ipc_logic::classify_connect_error(Some(code)),
            ConnectDisposition::NotRunning,
            "code {code}"
        );
        assert_eq!(
            ipc_logic::classify_probe_result(Some(code)),
            ProbeDisposition::Gone,
            "code {code}"
        );
    }
    for code in [109, 232, 233] {
        assert!(ipc_logic::is_pipe_closed_error(Some(code)), "code {code}");
    }
    for code in [2, 3, 5, 231] {
        assert!(!ipc_logic::is_pipe_closed_error(Some(code)), "code {code}");
    }
    assert_eq!(
        ipc_logic::classify_connect_error(Some(231)),
        ConnectDisposition::RetryBusy
    );
    assert_eq!(
        ipc_logic::classify_connect_error(Some(5)),
        ConnectDisposition::Io
    );
    assert_eq!(
        ipc_logic::classify_connect_error(Some(121)),
        ConnectDisposition::Io
    );
    assert_eq!(
        ipc_logic::classify_connect_error(None),
        ConnectDisposition::Io
    );

    assert_eq!(
        ipc_logic::classify_probe_result(None),
        ProbeDisposition::Live
    );
    assert_eq!(
        ipc_logic::classify_probe_result(Some(5)),
        ProbeDisposition::Live
    );
    assert_eq!(
        ipc_logic::classify_probe_result(Some(231)),
        ProbeDisposition::Live
    );
    assert_eq!(
        ipc_logic::classify_probe_result(Some(13)),
        ProbeDisposition::Io
    );

    for code in [5, 183, 231] {
        assert_eq!(
            ipc_logic::classify_bind_error(Some(code)),
            BindDisposition::AlreadyRunning,
            "code {code}"
        );
    }
    for code in [2, 3, 13, 121] {
        assert_eq!(
            ipc_logic::classify_bind_error(Some(code)),
            BindDisposition::Io,
            "code {code}"
        );
    }
    assert_eq!(ipc_logic::classify_bind_error(None), BindDisposition::Io);
}

#[test]
fn p1_forward_requests_cover_local_unicode_url_and_enqueue_paths() {
    // Single-instance forwarding carries local Windows paths (spaces, non-ASCII,
    // UNC), URLs and the Enqueue vs Play Now choice over one JSON line.
    let sources = [
        r"C:\Users\Alice\视频 Library\clip 1.mkv",
        r"\\server\share\music\song.flac",
        "https://example.com/watch?v=abc123",
    ];
    let request = request_with_paths(&sources, true);
    let encoded = ipc_logic::encode_request_line(&request).unwrap();
    assert!(encoded.ends_with(b"\n"));
    assert_eq!(encoded.iter().filter(|byte| **byte == b'\n').count(), 1);

    let reply = ipc_logic::process_request_bytes::<IpcRequest, _>(&encoded, |decoded| {
        assert_eq!(
            decoded.paths,
            sources
                .iter()
                .map(|path| (*path).to_string())
                .collect::<Vec<_>>()
        );
        assert!(decoded.enqueue);
        assert!(!decoded.has_launch_flags());
        Ok(())
    });
    assert_eq!(reply, b"OK\n");

    let url_only = request_with_paths(&["rtsp://camera.local/stream"], false);
    assert_eq!(
        String::from_utf8(ipc_logic::encode_request_line(&url_only).unwrap()).unwrap(),
        "{\"paths\":[\"rtsp://camera.local/stream\"],\"enqueue\":false}\n"
    );

    // Startup-only CLI flags cannot be forwarded to an existing primary.
    let both = ipc_logic::launch_flags_rejection(Some("d3d11va"), true).unwrap();
    assert_eq!(
        both,
        "cannot apply --hwdec and --software-render while another Lumina Player instance is running; quit it and start lumina-player with the flag again"
    );
    assert_eq!(ipc_logic::launch_flags_rejection(None, false), None);
    assert!(ipc_logic::launch_flags_rejection(Some("auto-safe"), false).is_some());
    assert!(ipc_logic::launch_flags_rejection(None, true).is_some());
}

#[test]
fn p1_pipe_resolution_precedence_boundaries_and_validation() {
    let sid = "S-1-5-21-1-2-3-1001";
    // LUMINA_PIPE override wins; an empty override falls back to the per-user SID.
    assert_eq!(
        ipc_logic::resolve_pipe_name(Some(OsStr::new(r"\\.\pipe\p1-test")), Some(sid)).unwrap(),
        r"\\.\pipe\p1-test"
    );
    assert_eq!(
        ipc_logic::resolve_pipe_name(Some(OsStr::new("")), Some(sid)).unwrap(),
        format!(r"\\.\pipe\lumina-player-{sid}")
    );
    assert!(ipc_logic::resolve_pipe_name(Some(OsStr::new("")), None).is_err());
    assert!(ipc_logic::resolve_pipe_name(None, Some("   ")).is_err());

    // Non-ASCII/fallback identities are hex-escaped deterministically and stay
    // printable ASCII within the Windows pipe-name limit.
    let unicode = ipc_logic::pipe_name_for_identity("用户\\Alice").unwrap();
    assert!(unicode.starts_with(ipc_logic::PIPE_PREFIX));
    assert!(unicode.bytes().all(|b| b.is_ascii_graphic() || b == b' '));
    assert_eq!(
        unicode,
        ipc_logic::pipe_name_for_identity("用户\\Alice").unwrap()
    );
    assert_ne!(
        unicode,
        ipc_logic::pipe_name_for_identity("用户\\Bob").unwrap()
    );

    // Exact length boundary: an identity fitting the limit is kept verbatim;
    // longer identities hash deterministically under the limit.
    let prefix_len = ipc_logic::PIPE_PREFIX.len();
    let fits_len = ipc_logic::MAX_PIPE_NAME_LEN - prefix_len;
    let fits_identity = "a".repeat(fits_len);
    let fits = ipc_logic::pipe_name_for_identity(&fits_identity).unwrap();
    assert_eq!(fits.len(), ipc_logic::MAX_PIPE_NAME_LEN);
    assert!(fits.ends_with(&fits_identity));
    let too_long = "a".repeat(fits_len + 1);
    let hashed = ipc_logic::pipe_name_for_identity(&too_long).unwrap();
    assert!(hashed.len() <= ipc_logic::MAX_PIPE_NAME_LEN);
    assert_eq!(
        hashed,
        ipc_logic::pipe_name_for_identity(&too_long).unwrap()
    );
    assert_ne!(hashed, fits);

    // Pipe paths accept the exact length limit and reject control/non-ASCII
    // characters or embedded path separators.
    let max_suffix_len = ipc_logic::MAX_PIPE_NAME_LEN - ipc_logic::PIPE_PATH_PREFIX.len();
    assert!(
        ipc_logic::validate_pipe_path(&format!(
            "{}{}",
            ipc_logic::PIPE_PATH_PREFIX,
            "a".repeat(max_suffix_len)
        ))
        .is_ok()
    );
    assert!(
        ipc_logic::validate_pipe_path(&format!(
            "{}{}",
            ipc_logic::PIPE_PATH_PREFIX,
            "a".repeat(max_suffix_len + 1)
        ))
        .is_err()
    );
    for bad in [
        r"\\.\pipe\bad\name",
        r"\\.\pipe\bad/name",
        "\\\\.\\pipe\\é",
        "\\\\.\\pipe\\a\u{0}b",
        "\\\\.\\pipe\\a\u{1}b",
        "\\\\.\\pipe\\a\u{7f}b",
    ] {
        assert!(ipc_logic::validate_pipe_path(bad).is_err(), "pipe {bad:?}");
    }
}

#[test]
fn p2_playlist_subtitle_and_enqueue_forwarding_preserve_order_and_mode() {
    // P2 forwarding carries media, sidecar subtitles, M3U playlists, UNC and
    // URL entries over one JSON line without reordering or dropping any path.
    let paths = [
        r"C:\Media\视频\Episode 01.mkv",
        r"C:\Media\视频\Episode 01.ass",
        r"C:\Media\视频\Series.m3u8",
        r"\\nas\share\Music\Album\01.flac",
        "https://example.com/live/index.m3u8",
    ];
    let request = request_with_paths(&paths, true);
    let line = ipc_logic::encode_request_line(&request).unwrap();
    assert_eq!(line.iter().filter(|byte| **byte == b'\n').count(), 1);

    let called = std::cell::Cell::new(false);
    let reply = ipc_logic::process_request_bytes::<IpcRequest, _>(&line, |decoded| {
        called.set(true);
        assert!(!decoded.has_launch_flags());
        assert!(decoded.enqueue);
        assert_eq!(
            decoded.paths,
            paths
                .iter()
                .map(|path| (*path).to_string())
                .collect::<Vec<_>>()
        );
        Ok(())
    });
    assert!(called.get());
    assert_eq!(reply, b"OK\n");

    // Play Now keeps the same order with enqueue=false.
    let play_now = request_with_paths(&paths[..3], false);
    let line = ipc_logic::encode_request_line(&play_now).unwrap();
    let reply = ipc_logic::process_request_bytes::<IpcRequest, _>(&line, |decoded| {
        assert!(!decoded.enqueue);
        assert_eq!(decoded.paths.len(), 3);
        assert_eq!(decoded.paths[1], r"C:\Media\视频\Episode 01.ass");
        assert_eq!(decoded.paths[2], r"C:\Media\视频\Series.m3u8");
        Ok(())
    });
    assert_eq!(reply, b"OK\n");

    // A primary whose UI loop is shutting down rejects cleanly, and malformed
    // requests never reach the handler.
    let rejected = ipc_logic::process_request_bytes::<IpcRequest, _>(&line, |_| {
        Err("Lumina Player UI is shutting down".into())
    });
    assert_eq!(rejected, b"ERR Lumina Player UI is shutting down\n");

    let handled_invalid = std::cell::Cell::new(false);
    let invalid = ipc_logic::process_request_line::<IpcRequest, _>("[]", |_| {
        handled_invalid.set(true);
        Ok(())
    });
    assert!(!handled_invalid.get());
    let invalid = String::from_utf8(invalid).unwrap();
    assert!(invalid.starts_with("ERR invalid request: "), "{invalid:?}");
    assert!(invalid.ends_with('\n'));
}
