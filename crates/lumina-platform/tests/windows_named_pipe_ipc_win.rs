//! Windows-only integration tests for the named-pipe single-instance IPC
//! transport (`crates/lumina-platform/src/windows/ipc.rs`).
//!
//! Every transport test uses an explicit per-test pipe name through
//! `IpcServer::bind_at` / `send_request_to` / `is_running_at`, so the suite is
//! isolated and safe to run in parallel. Only the environment-dependent default
//! entry points are serialized behind `ENV_LOCK` and restore the environment
//! before returning. Nothing here depends on cross-user DACL isolation, which
//! requires a human on a multi-user Windows host.

#![cfg(windows)]

use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Barrier, Mutex, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use lumina_platform::ipc::{IpcError, IpcRequest, IpcServer, is_running, send_request};
use lumina_platform::windows::ipc::{is_running_at, pipe_name, send_request_to};
use lumina_platform::windows::ipc_logic;

const LUMINA_NO_IPC: &str = "LUMINA_NO_IPC";
const LUMINA_PIPE: &str = "LUMINA_PIPE";

static PIPE_COUNTER: AtomicUsize = AtomicUsize::new(0);
static ENV_LOCK: Mutex<()> = Mutex::new(());

fn unique_pipe_name(label: &str) -> String {
    let id = PIPE_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!(
        r"\\.\pipe\lumina-player-test-{}-{label}-{id}",
        std::process::id()
    )
}

fn request_with_paths(paths: &[&str], enqueue: bool) -> IpcRequest {
    IpcRequest::new(
        paths.iter().map(|path| (*path).to_string()).collect(),
        enqueue,
    )
}

fn ok_handler(_request: IpcRequest) -> Result<(), String> {
    Ok(())
}

fn connect_raw(pipe_name: &str) -> File {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(pipe_name)
        {
            Ok(file) => return file,
            Err(_) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("failed to connect raw IPC client to {pipe_name}: {err}"),
        }
    }
}

fn write_raw_request(pipe_name: &str, bytes: &[u8]) -> Vec<u8> {
    let mut client = connect_raw(pipe_name);
    let _ = client.write_all(bytes);
    read_reply_line(&mut client)
}

fn read_reply_line(client: &mut File) -> Vec<u8> {
    let mut reply = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        match client.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => {
                reply.push(byte[0]);
                if byte[0] == b'\n' {
                    break;
                }
            }
            Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
            Err(err) => panic!("failed to read IPC reply: {err}"),
        }
    }
    reply
}

fn wait_until(mut condition: impl FnMut() -> bool, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if condition() {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn bind_at_eventually(pipe_name: &str) -> IpcServer {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match IpcServer::bind_at(pipe_name, None) {
            Ok(server) => return server,
            Err(IpcError::AlreadyRunning) if Instant::now() < deadline => {
                // A just-disconnected client worker may still be closing its
                // pipe instance after the listener thread has already joined.
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("failed to bind {pipe_name}: {err:?}"),
        }
    }
}

fn bind_default_eventually() -> IpcServer {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match IpcServer::bind() {
            Ok(server) => return server,
            Err(IpcError::AlreadyRunning) if Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("failed to bind default IPC pipe: {err:?}"),
        }
    }
}

struct EnvVarGuard {
    key: &'static str,
    previous: Option<OsString>,
}

impl EnvVarGuard {
    fn set(key: &'static str, value: Option<&str>) -> Self {
        let previous = std::env::var_os(key);
        // SAFETY: every test in this binary that reads the IPC environment
        // holds `ENV_LOCK` for the whole mutation window, and no other test
        // thread reads `LUMINA_NO_IPC` or `LUMINA_PIPE`.
        unsafe {
            match value {
                Some(value) => std::env::set_var(key, value),
                None => std::env::remove_var(key),
            }
        }
        Self { key, previous }
    }
}

impl Drop for EnvVarGuard {
    fn drop(&mut self) {
        // SAFETY: see `EnvVarGuard::set`; the guard drops before `ENV_LOCK`.
        unsafe {
            match &self.previous {
                Some(value) => std::env::set_var(self.key, value),
                None => std::env::remove_var(self.key),
            }
        }
    }
}

#[test]
fn bind_forward_round_trip_and_live_probe() {
    let pipe = unique_pipe_name("roundtrip");
    let (seen_tx, seen_rx) = mpsc::channel();
    let server = IpcServer::bind_at(
        &pipe,
        Some(Box::new(move |request: IpcRequest| {
            seen_tx.send(request).expect("test receiver is alive");
            Ok(())
        })),
    )
    .expect("bind explicit pipe");
    assert_eq!(server.pipe_name(), pipe.as_str());
    assert!(is_running_at(&pipe));

    let request = request_with_paths(
        &[
            r"C:\Users\me\video one.mp4",
            "https://example.com/stream.m3u8",
        ],
        true,
    );
    send_request_to(&pipe, &request).expect("forward request");
    let received = seen_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("handler received request");
    assert_eq!(received, request);
    assert_eq!(
        received.paths,
        vec![
            r"C:\Users\me\video one.mp4".to_string(),
            "https://example.com/stream.m3u8".to_string(),
        ]
    );
    assert!(received.enqueue);
    assert!(!received.has_launch_flags());

    let second = request_with_paths(&[r"D:\media\episode.mkv"], false);
    send_request_to(&pipe, &second).expect("forward second request");
    let received = seen_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("handler received second request");
    assert_eq!(received, second);
    assert!(!received.enqueue);

    assert!(is_running_at(&pipe));
    drop(server);
    assert!(
        wait_until(|| !is_running_at(&pipe), Duration::from_secs(2)),
        "pipe still reported live after server drop"
    );
}

#[test]
fn handler_error_is_returned_as_rejected() {
    let pipe = unique_pipe_name("handler-error");
    let _server = IpcServer::bind_at(
        &pipe,
        Some(Box::new(|request: IpcRequest| {
            if request.paths.len() < 2 {
                return Err("msg".into());
            }
            Ok(())
        })),
    )
    .expect("bind explicit pipe");

    let err = send_request_to(&pipe, &request_with_paths(&[r"C:\a.mp4"], false))
        .expect_err("handler rejection must fail the request");
    match err {
        IpcError::Rejected(message) => assert_eq!(message, "msg"),
        other => panic!("unexpected error: {other:?}"),
    }

    send_request_to(
        &pipe,
        &request_with_paths(&[r"C:\a.mp4", r"C:\b.mp4"], false),
    )
    .expect("accepted request succeeds");
}

#[test]
fn handler_wrapper_rejects_launch_flags() {
    let pipe = unique_pipe_name("launch-flags");
    let called = Arc::new(AtomicUsize::new(0));
    let handler_calls = called.clone();
    let _server = IpcServer::bind_at(
        &pipe,
        Some(Box::new(move |request: IpcRequest| {
            handler_calls.fetch_add(1, Ordering::SeqCst);
            assert_eq!(request.paths, vec![r"C:\normal.mp4".to_string()]);
            Ok(())
        })),
    )
    .expect("bind explicit pipe");

    let hwdec = request_with_paths(&[r"C:\media\a.mp4"], false)
        .with_launch_flags(Some("d3d11va".into()), false);
    let software = request_with_paths(&[r"C:\media\b.mp4"], false).with_launch_flags(None, true);
    let both = request_with_paths(&[r"C:\media\c.mp4"], false)
        .with_launch_flags(Some("d3d11va".into()), true);

    assert_eq!(
        ipc_logic::launch_flags_rejection(both.hwdec.as_deref(), both.software_render).as_deref(),
        Some(
            "cannot apply --hwdec and --software-render while another Lumina Player instance is running; quit it and start lumina-player with the flag again"
        )
    );

    let cases = [
        (
            &hwdec,
            "cannot apply --hwdec while another Lumina Player instance is running; quit it and start lumina-player with the flag again",
        ),
        (
            &software,
            "cannot apply --software-render while another Lumina Player instance is running; quit it and start lumina-player with the flag again",
        ),
        (
            &both,
            "cannot apply --hwdec and --software-render while another Lumina Player instance is running; quit it and start lumina-player with the flag again",
        ),
    ];
    for (request, expected) in cases {
        let err = send_request_to(&pipe, request).expect_err("launch flags must be rejected");
        match err {
            IpcError::Rejected(message) => assert_eq!(message, expected),
            other => panic!("unexpected error: {other:?}"),
        }
    }
    assert_eq!(
        called.load(Ordering::SeqCst),
        0,
        "app handler must not run for rejected launch flags"
    );

    send_request_to(&pipe, &request_with_paths(&[r"C:\normal.mp4"], false))
        .expect("normal request is accepted");
    assert_eq!(called.load(Ordering::SeqCst), 1);
}

#[test]
fn single_instance_and_missing_pipe_semantics() {
    let pipe = unique_pipe_name("single-instance");

    let mut server = IpcServer::bind_at(&pipe, None).expect("bind explicit pipe");
    assert!(is_running_at(&pipe));
    let err = IpcServer::bind_at(&pipe, None)
        .err()
        .expect("second bind must fail while live");
    assert!(
        matches!(err, IpcError::AlreadyRunning),
        "unexpected second bind error: {err:?}"
    );
    assert!(is_running_at(&pipe));

    server.shutdown();
    assert!(
        wait_until(|| !is_running_at(&pipe), Duration::from_secs(2)),
        "pipe still live after shutdown"
    );
    // A fresh primary can bind the same name once the old listener is gone.
    let mut rebound = bind_at_eventually(&pipe);
    let request = request_with_paths(&[r"C:\rebound.mp4"], false);
    send_request_to(&pipe, &request).expect("forward to rebound server");
    let received = rebound
        .requests()
        .recv_timeout(Duration::from_secs(2))
        .expect("rebound server queued request");
    assert_eq!(received, request);

    drop(rebound);
    assert!(
        wait_until(|| !is_running_at(&pipe), Duration::from_secs(2)),
        "pipe still live after server drop"
    );
    let fresh = bind_at_eventually(&pipe);
    drop(fresh);
    assert!(
        wait_until(|| !is_running_at(&pipe), Duration::from_secs(2)),
        "pipe still live after fresh server drop"
    );

    let missing = unique_pipe_name("missing");
    assert!(!is_running_at(&missing));
    let err = send_request_to(&missing, &request_with_paths(&[r"C:\x.mp4"], false))
        .expect_err("missing pipe must fail");
    assert!(
        matches!(err, IpcError::NotRunning),
        "unexpected missing-pipe error: {err:?}"
    );
}

#[test]
fn no_ipc_disables_default_entry_points_and_restores_environment() {
    let _lock = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let pipe = unique_pipe_name("no-ipc");
    let _pipe_guard = EnvVarGuard::set(LUMINA_PIPE, Some(&pipe));

    for disabled_value in ["1", "off", "yes"] {
        let _no_ipc_guard = EnvVarGuard::set(LUMINA_NO_IPC, Some(disabled_value));

        assert!(
            !is_running(),
            "LUMINA_NO_IPC={disabled_value} must disable probe"
        );
        let err = send_request(&request_with_paths(&[r"C:\env.mp4"], false))
            .expect_err("disabled send_request must fail");
        assert!(
            matches!(err, IpcError::NotRunning),
            "unexpected disabled send error for {disabled_value}: {err:?}"
        );

        let bind_err = IpcServer::bind().err().expect("disabled bind must fail");
        match bind_err {
            IpcError::Io(err) => {
                assert_eq!(err.kind(), io::ErrorKind::Unsupported);
                assert!(err.to_string().contains("LUMINA_NO_IPC"));
            }
            other => panic!("unexpected disabled bind error: {other:?}"),
        }

        let handler_bind_err =
            IpcServer::bind_with_handler(|_: IpcRequest| -> Result<(), String> { Ok(()) })
                .err()
                .expect("disabled bind_with_handler must fail");
        match handler_bind_err {
            IpcError::Io(err) => {
                assert_eq!(err.kind(), io::ErrorKind::Unsupported);
                assert!(err.to_string().contains("LUMINA_NO_IPC"));
            }
            other => panic!("unexpected disabled bind_with_handler error: {other:?}"),
        }
    }

    // Explicit `*_at` helpers bypass LUMINA_NO_IPC.
    let _disabled_guard = EnvVarGuard::set(LUMINA_NO_IPC, Some("1"));
    let (seen_tx, seen_rx) = mpsc::channel();
    let server = IpcServer::bind_at(
        &pipe,
        Some(Box::new(move |request: IpcRequest| {
            let _ = seen_tx.send(request);
            Ok(())
        })),
    )
    .expect("explicit bind_at bypasses LUMINA_NO_IPC");
    assert!(is_running_at(&pipe));
    assert!(!is_running(), "default probe remains disabled");
    let request = request_with_paths(&[r"C:\explicit.mp4"], false);
    send_request_to(&pipe, &request).expect("explicit send_request_to bypasses LUMINA_NO_IPC");
    assert_eq!(
        seen_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("explicit request delivered"),
        request
    );
    let err = send_request(&request).expect_err("default send remains disabled");
    assert!(matches!(err, IpcError::NotRunning));
    drop(server);
    assert!(
        wait_until(|| !is_running_at(&pipe), Duration::from_secs(2)),
        "explicit pipe still live after drop"
    );

    // `LUMINA_NO_IPC=0` and empty both leave the default entry points enabled.
    for enabled_value in ["0", ""] {
        let _enabled_guard = EnvVarGuard::set(LUMINA_NO_IPC, Some(enabled_value));
        let mut server = bind_default_eventually();
        assert_eq!(server.pipe_name(), pipe.as_str());
        assert!(
            is_running(),
            "LUMINA_NO_IPC={enabled_value:?} must not disable"
        );
        let request = request_with_paths(&[r"C:\default.mp4"], false);
        send_request(&request).expect("default send while enabled");
        let received = server
            .requests()
            .recv_timeout(Duration::from_secs(2))
            .expect("default bind queued request");
        assert_eq!(received, request);
        server.shutdown();
        assert!(
            wait_until(|| !is_running(), Duration::from_secs(2)),
            "default pipe still live after shutdown"
        );
    }
}

#[test]
fn concurrent_clients_all_succeed() {
    const CLIENTS: usize = 12;
    let pipe = unique_pipe_name("concurrent");
    let seen = Arc::new(Mutex::new(Vec::new()));
    let handler_seen = seen.clone();
    let _server = IpcServer::bind_at(
        &pipe,
        Some(Box::new(move |request: IpcRequest| {
            handler_seen
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .push(request);
            Ok(())
        })),
    )
    .expect("bind explicit pipe");

    let barrier = Arc::new(Barrier::new(CLIENTS));
    let mut workers = Vec::with_capacity(CLIENTS);
    for index in 0..CLIENTS {
        let pipe = pipe.clone();
        let barrier = barrier.clone();
        workers.push(thread::spawn(move || -> Result<IpcRequest, IpcError> {
            barrier.wait();
            let request =
                IpcRequest::new(vec![format!(r"C:\media\clip-{index}.mp4")], index % 2 == 0);
            send_request_to(&pipe, &request)?;
            Ok(request)
        }));
    }

    let mut expected = Vec::with_capacity(CLIENTS);
    for worker in workers {
        expected.push(
            worker
                .join()
                .expect("client thread panicked")
                .expect("concurrent client failed"),
        );
    }
    expected.sort_by(|left, right| left.paths.cmp(&right.paths));

    let mut actual = seen
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone();
    assert_eq!(actual.len(), CLIENTS);
    actual.sort_by(|left, right| left.paths.cmp(&right.paths));
    assert_eq!(actual, expected);
}

#[test]
fn stalled_client_times_out_without_blocking_others() {
    let pipe = unique_pipe_name("stalled");
    let _server =
        IpcServer::bind_at(&pipe, Some(Box::new(ok_handler))).expect("bind explicit pipe");

    let mut stalled = connect_raw(&pipe);
    let stalled_at = Instant::now();
    stalled
        .write_all(b"{\"paths\":[\"C:\\\\partial")
        .expect("write partial request");
    thread::sleep(Duration::from_millis(50));

    let started = Instant::now();
    send_request_to(&pipe, &request_with_paths(&[r"C:\media\ok.mp4"], false))
        .expect("other client succeeds while one is stalled");
    assert!(
        started.elapsed() < Duration::from_millis(1000),
        "request waited on stalled client for {:?}",
        started.elapsed()
    );

    let reply = read_reply_line(&mut stalled);
    let elapsed = stalled_at.elapsed();
    let reply = String::from_utf8(reply).expect("error reply is UTF-8");
    assert!(
        reply.starts_with("ERR read failed: ") && reply.contains("timed out"),
        "unexpected stalled-client reply: {reply:?}"
    );
    assert!(
        elapsed >= Duration::from_millis(1200),
        "stalled client timed out too early: {elapsed:?}"
    );
    assert!(
        elapsed < Duration::from_secs(6),
        "stalled client timed out too late: {elapsed:?}"
    );
    drop(stalled);
}

#[test]
fn protocol_edge_cases_return_expected_replies() {
    let pipe = unique_pipe_name("protocol");
    let calls = Arc::new(AtomicUsize::new(0));
    let handler_calls = calls.clone();
    let _server = IpcServer::bind_at(
        &pipe,
        Some(Box::new(move |request: IpcRequest| {
            handler_calls.fetch_add(1, Ordering::SeqCst);
            if request.paths.iter().any(|path| path == "reject-newlines") {
                return Err("first line\nsecond\rthird".into());
            }
            Ok(())
        })),
    )
    .expect("bind explicit pipe");

    {
        let reply = write_raw_request(&pipe, b"{not json\n");
        let reply = String::from_utf8(reply).expect("error reply is UTF-8");
        assert!(
            reply.starts_with("ERR invalid request: "),
            "unexpected invalid-JSON reply: {reply:?}"
        );
        assert!(reply.ends_with('\n'));
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    {
        let reply = write_raw_request(&pipe, &[0xff, 0xfe, b'\n']);
        assert_eq!(
            reply,
            b"ERR read failed: stream did not contain valid UTF-8\n"
        );
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    {
        let mut client = connect_raw(&pipe);
        let oversized = vec![b'a'; ipc_logic::MAX_IPC_LINE_BYTES + 256];
        // The server stops reading at the 64 KiB bound and replies before
        // disconnecting, so tolerate a write error on the trailing bytes.
        let _ = client.write_all(&oversized);
        let reply = read_reply_line(&mut client);
        assert_eq!(reply, b"ERR request line too long\n");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 0);

    {
        let reply = write_raw_request(
            &pipe,
            b"{\"paths\":[\"reject-newlines\"],\"enqueue\":false}\n",
        );
        assert_eq!(reply, b"ERR first line second third\n");
    }
    assert_eq!(calls.load(Ordering::SeqCst), 1);

    let err = send_request_to(&pipe, &request_with_paths(&["reject-newlines"], false))
        .expect_err("handler rejection must be returned");
    match err {
        IpcError::Rejected(message) => {
            assert_eq!(message, "first line second third");
            assert!(!message.contains('\n'));
            assert!(!message.contains('\r'));
        }
        other => panic!("unexpected error: {other:?}"),
    }
}

#[test]
fn shutdown_is_prompt_and_releases_listener() {
    let pipe = unique_pipe_name("shutdown");
    let mut server = IpcServer::bind_at(&pipe, None).expect("bind explicit pipe");
    assert_eq!(server.pipe_name(), pipe.as_str());

    let started = Instant::now();
    server.shutdown();
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "shutdown took too long: {elapsed:?}"
    );

    assert!(
        wait_until(|| !is_running_at(&pipe), Duration::from_secs(1)),
        "pipe still live after shutdown"
    );
    let err = send_request_to(&pipe, &request_with_paths(&[r"C:\after.mp4"], false))
        .expect_err("send after shutdown must fail");
    assert!(
        matches!(err, IpcError::NotRunning),
        "unexpected post-shutdown error: {err:?}"
    );

    let again = Instant::now();
    server.shutdown();
    assert!(
        again.elapsed() < Duration::from_secs(1),
        "repeated shutdown took too long"
    );
    drop(server);
}

#[test]
fn default_pipe_name_and_same_user_connect() {
    let _lock = ENV_LOCK
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let _pipe_guard = EnvVarGuard::set(LUMINA_PIPE, None);

    let name = pipe_name().expect("resolve default per-user pipe name");
    assert!(
        name.starts_with(r"\\.\pipe\lumina-player-"),
        "unexpected default pipe name: {name:?}"
    );
    assert!(name.len() <= ipc_logic::MAX_PIPE_NAME_LEN);
    assert!(ipc_logic::validate_pipe_path(&name).is_ok());

    // The owner-only DACL used by `bind_at` must still allow same-user clients.
    let explicit = unique_pipe_name("same-user");
    let _server =
        IpcServer::bind_at(&explicit, Some(Box::new(ok_handler))).expect("bind explicit pipe");
    assert!(is_running_at(&explicit));
    send_request_to(
        &explicit,
        &request_with_paths(&[r"C:\Users\me\same-user.mp4"], false),
    )
    .expect("same-user explicit pipe accepts request");
}
