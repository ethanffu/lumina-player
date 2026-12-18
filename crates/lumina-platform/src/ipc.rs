//! Single-instance IPC protocol and Unix domain socket transport.
//!
//! The request/reply protocol ([`IpcRequest`], [`IpcError`]) is shared across
//! platforms. On Unix the transport uses a socket at
//! `$XDG_RUNTIME_DIR/lumina-player.sock` (override with `LUMINA_SOCKET`).
//! Without `XDG_RUNTIME_DIR`, the socket lives in an owner-only per-UID
//! directory under the temporary directory.
//!
//! The primary instance binds the socket and hands every incoming
//! [`IpcRequest`] to a handler (the app injects `PlatformCommand::OpenPaths`
//! into the UI loop). Secondary invocations connect, forward their paths and
//! exit immediately, so opening a video from a file manager reuses the
//! existing window. On Windows the transport is the named-pipe implementation
//! in `crate::windows::ipc`, re-exported here; Unix targets use the socket
//! transport below. HarmonyOS NEXT deliberately uses the no-integration stub
//! because Unix domain socket behavior in the HAP sandbox is unverified, and
//! remaining non-Unix targets compile with protocol types and stubs until
//! their native transport is wired in.

#[cfg(all(unix, not(target_env = "ohos")))]
use std::ffi::OsString;
#[cfg(all(unix, not(target_env = "ohos")))]
use std::fs::{File, OpenOptions};
#[cfg(all(unix, not(target_env = "ohos")))]
use std::io::{self, BufRead, BufReader, Read, Write};
#[cfg(all(unix, not(target_env = "ohos")))]
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, MetadataExt, OpenOptionsExt, PermissionsExt};
#[cfg(all(unix, not(target_env = "ohos")))]
use std::os::unix::io::AsRawFd;
#[cfg(all(unix, not(target_env = "ohos")))]
use std::os::unix::net::{UnixListener, UnixStream};
#[cfg(all(unix, not(target_env = "ohos")))]
use std::path::{Path, PathBuf};
#[cfg(all(unix, not(target_env = "ohos")))]
use std::sync::Arc;
#[cfg(all(unix, not(target_env = "ohos")))]
use std::sync::atomic::{AtomicBool, Ordering};
#[cfg(all(unix, not(target_env = "ohos")))]
use std::thread::{self, JoinHandle};
#[cfg(all(unix, not(target_env = "ohos")))]
use std::time::Duration;

#[cfg(all(unix, not(target_env = "ohos")))]
use crossbeam_channel::{Receiver, unbounded};
use serde::{Deserialize, Serialize};

/// Socket file name inside the runtime directory.
#[cfg(all(unix, not(target_env = "ohos")))]
pub const SOCKET_NAME: &str = "lumina-player.sock";
/// Environment override for the socket path (tests, portable setups).
#[cfg(all(unix, not(target_env = "ohos")))]
pub const ENV_SOCKET: &str = "LUMINA_SOCKET";
/// Environment override for the runtime directory.
#[cfg(all(unix, not(target_env = "ohos")))]
const ENV_RUNTIME_DIR: &str = "XDG_RUNTIME_DIR";
/// Maximum accepted request line size in bytes.
#[cfg(all(unix, not(target_env = "ohos")))]
const MAX_IPC_LINE_BYTES: usize = 64 * 1024;
/// Upper bound on concurrently handled client connections.
#[cfg(all(unix, not(target_env = "ohos")))]
const MAX_CONCURRENT_CLIENTS: usize = 64;
/// Per-client read/write timeout.
#[cfg(all(unix, not(target_env = "ohos")))]
const CLIENT_IO_TIMEOUT: Duration = Duration::from_millis(1500);

fn is_false(value: &bool) -> bool {
    !*value
}

/// Request forwarded from a secondary invocation to the primary instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcRequest {
    /// Media paths or URIs to open or enqueue.
    pub paths: Vec<String>,
    /// Append to the existing queue instead of replacing it.
    #[serde(default)]
    pub enqueue: bool,
    /// Optional `--hwdec` mode requested on the command line.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hwdec: Option<String>,
    /// Whether `--software-render` was requested on the command line.
    #[serde(default, skip_serializing_if = "is_false")]
    pub software_render: bool,
}

impl IpcRequest {
    pub fn new(paths: Vec<String>, enqueue: bool) -> Self {
        Self {
            paths,
            enqueue,
            hwdec: None,
            software_render: false,
        }
    }

    /// Attach command-line launch flags so a primary instance can inspect or
    /// reject requests it cannot honor instead of silently dropping them.
    pub fn with_launch_flags(mut self, hwdec: Option<String>, software_render: bool) -> Self {
        self.hwdec = hwdec;
        self.software_render = software_render;
        self
    }

    /// True when the secondary invocation requested startup-only CLI flags.
    pub fn has_launch_flags(&self) -> bool {
        self.hwdec.is_some() || self.software_render
    }
}

/// Errors returned by the IPC layer.
#[derive(Debug, thiserror::Error)]
pub enum IpcError {
    #[error("ipc i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("no running Lumina Player instance")]
    NotRunning,
    #[error("another Lumina Player instance already owns the socket")]
    AlreadyRunning,
    #[error("ipc protocol error: {0}")]
    Protocol(String),
    #[error("primary instance rejected the request: {0}")]
    Rejected(String),
    #[error("could not spawn IPC listener thread: {0}")]
    Spawn(String),
}

/// Default socket path: `$LUMINA_SOCKET` or `$XDG_RUNTIME_DIR/lumina-player.sock`.
/// Without `XDG_RUNTIME_DIR`, an owner-only per-UID directory under the
/// temporary directory is used.
#[cfg(all(unix, not(target_env = "ohos")))]
pub fn socket_path() -> PathBuf {
    socket_path_from_env(
        std::env::var_os(ENV_SOCKET),
        std::env::var_os(ENV_RUNTIME_DIR),
        current_uid(),
    )
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn current_uid() -> u32 {
    // SAFETY: getuid has no preconditions and never fails.
    unsafe { libc::getuid() }
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn socket_path_from_env(
    socket_override: Option<OsString>,
    runtime_dir: Option<OsString>,
    uid: u32,
) -> PathBuf {
    if let Some(path) = socket_override.filter(|v| !v.is_empty()) {
        return PathBuf::from(path);
    }
    match runtime_dir.filter(|v| !v.is_empty()) {
        Some(dir) => PathBuf::from(dir).join(SOCKET_NAME),
        None => fallback_runtime_dir(uid).join(SOCKET_NAME),
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn fallback_runtime_dir(uid: u32) -> PathBuf {
    std::env::temp_dir().join(format!("lumina-player-{uid}"))
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn ensure_parent_dir(parent: &Path) -> io::Result<()> {
    let uid = current_uid();
    if parent == fallback_runtime_dir(uid) {
        return ensure_private_runtime_dir(parent, uid);
    }
    std::fs::create_dir_all(parent)
}

/// Create (or verify) the fallback runtime directory with owner-only access.
/// A symlink or a directory owned by another user is rejected instead of
/// being followed or chmodded.
#[cfg(all(unix, not(target_env = "ohos")))]
fn ensure_private_runtime_dir(dir: &Path, uid: u32) -> io::Result<()> {
    if let Some(parent) = dir.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::DirBuilder::new().mode(0o700).create(dir) {
        Ok(()) => {}
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
        Err(err) => return Err(err),
    }
    let metadata = std::fs::symlink_metadata(dir)?;
    if !metadata.file_type().is_dir() || metadata.uid() != uid {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!(
                "IPC runtime directory {} must be an owner-owned directory",
                dir.display()
            ),
        ));
    }
    if metadata.permissions().mode() & 0o777 != 0o700 {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    let metadata = std::fs::symlink_metadata(dir)?;
    if !metadata.file_type().is_dir()
        || metadata.uid() != uid
        || metadata.permissions().mode() & 0o777 != 0o700
    {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("IPC runtime directory {} is not private", dir.display()),
        ));
    }
    Ok(())
}

/// Send a request to the primary instance at the default socket path.
#[cfg(all(unix, not(target_env = "ohos")))]
pub fn send_request(request: &IpcRequest) -> Result<(), IpcError> {
    send_request_to(&socket_path(), request)
}

/// Best-effort probe for a live primary instance at the default socket path.
/// Used before forwarding startup-only CLI flags that an existing instance
/// cannot apply.
#[cfg(all(unix, not(target_env = "ohos")))]
pub fn is_running() -> bool {
    is_running_at(&socket_path())
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn is_running_at(path: &Path) -> bool {
    UnixStream::connect(path).is_ok()
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn map_connect_error(err: io::Error) -> IpcError {
    if matches!(
        err.kind(),
        io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
    ) {
        IpcError::NotRunning
    } else {
        IpcError::Io(err)
    }
}

/// Send a request to an explicit socket path, waiting for the acknowledgement.
#[cfg(all(unix, not(target_env = "ohos")))]
pub fn send_request_to(path: &Path, request: &IpcRequest) -> Result<(), IpcError> {
    let mut stream = match UnixStream::connect(path) {
        Ok(stream) => stream,
        Err(err) => return Err(map_connect_error(err)),
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(3)));
    let line = serde_json::to_string(request)
        .map_err(|err| IpcError::Protocol(format!("failed to encode request: {err}")))?;
    stream.write_all(line.as_bytes())?;
    stream.write_all(b"\n")?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    reader.read_line(&mut reply)?;
    let reply = reply.trim();
    if reply == "OK" {
        Ok(())
    } else if let Some(message) = reply.strip_prefix("ERR ") {
        Err(IpcError::Rejected(message.to_string()))
    } else if reply.is_empty() {
        Err(IpcError::Protocol(
            "primary instance closed the connection".into(),
        ))
    } else {
        Err(IpcError::Protocol(format!("unexpected reply: {reply}")))
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
type RequestHandler = Box<dyn Fn(IpcRequest) -> Result<(), String> + Send + 'static>;

/// Primary-instance socket listener.
///
/// Requests can be consumed either through [`IpcServer::requests`] or through
/// a handler closure passed to [`IpcServer::bind_with_handler`].
#[cfg(all(unix, not(target_env = "ohos")))]
pub struct IpcServer {
    path: PathBuf,
    identity: SocketIdentity,
    requests: Receiver<IpcRequest>,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg(all(unix, not(target_env = "ohos")))]
struct SocketIdentity {
    dev: u64,
    ino: u64,
}

#[cfg(all(unix, not(target_env = "ohos")))]
impl SocketIdentity {
    fn from_path(path: &Path) -> Result<Self, IpcError> {
        let metadata = std::fs::symlink_metadata(path)?;
        Ok(Self {
            dev: metadata.dev(),
            ino: metadata.ino(),
        })
    }

    fn matches(self, path: &Path) -> bool {
        std::fs::symlink_metadata(path)
            .map(|metadata| metadata.dev() == self.dev && metadata.ino() == self.ino)
            .unwrap_or(false)
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
struct SocketLock {
    file: File,
}

#[cfg(all(unix, not(target_env = "ohos")))]
impl SocketLock {
    fn acquire(socket_path: &Path) -> Result<Self, IpcError> {
        let lock_path = lock_path_for(socket_path);
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW | libc::O_CLOEXEC)
            .open(&lock_path)?;
        let metadata = file.metadata()?;
        if !metadata.file_type().is_file() || metadata.uid() != current_uid() {
            return Err(IpcError::Io(io::Error::new(
                io::ErrorKind::PermissionDenied,
                format!(
                    "IPC lock path {} must be a regular file owned by the current user",
                    lock_path.display()
                ),
            )));
        }
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
        loop {
            // SAFETY: flock only operates on the valid open file descriptor.
            let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX) };
            if result == 0 {
                break;
            }
            let err = io::Error::last_os_error();
            if err.kind() == io::ErrorKind::Interrupted {
                continue;
            }
            return Err(IpcError::Io(err));
        }
        Ok(Self { file })
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
impl Drop for SocketLock {
    fn drop(&mut self) {
        // SAFETY: flock only operates on the valid open file descriptor.
        unsafe {
            libc::flock(self.file.as_raw_fd(), libc::LOCK_UN);
        }
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn lock_path_for(socket_path: &Path) -> PathBuf {
    let mut lock_path = socket_path.as_os_str().to_os_string();
    lock_path.push(".lock");
    PathBuf::from(lock_path)
}

#[cfg(all(unix, not(target_env = "ohos")))]
impl IpcServer {
    /// Bind the default socket; incoming requests are queued for
    /// [`IpcServer::requests`]. Removes a stale socket file if no process is
    /// listening.
    pub fn bind() -> Result<Self, IpcError> {
        Self::bind_at(socket_path(), None)
    }

    /// Bind the default socket and call `handler` for every incoming request
    /// on the listener thread. The reply to the secondary instance reflects
    /// the handler result.
    pub fn bind_with_handler(
        handler: impl Fn(IpcRequest) -> Result<(), String> + Send + 'static,
    ) -> Result<Self, IpcError> {
        Self::bind_at(socket_path(), Some(Box::new(handler)))
    }

    /// Bind an explicit socket path (tests / custom runtime directories).
    pub fn bind_at(
        path: impl AsRef<Path>,
        handler: Option<RequestHandler>,
    ) -> Result<Self, IpcError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            ensure_parent_dir(parent)?;
        }
        let _lock = SocketLock::acquire(&path)?;

        // Is a live instance already accepting connections?
        if UnixStream::connect(&path).is_ok() {
            return Err(IpcError::AlreadyRunning);
        }

        // Remove only stale sockets (or dangling symlinks at our socket path).
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) => {
                let file_type = metadata.file_type();
                let broken_symlink = file_type.is_symlink() && std::fs::metadata(&path).is_err();
                let symlink_to_socket = file_type.is_symlink()
                    && std::fs::metadata(&path)
                        .map(|target| target.file_type().is_socket())
                        .unwrap_or(false);
                if file_type.is_socket() || broken_symlink || symlink_to_socket {
                    std::fs::remove_file(&path)?;
                } else {
                    return Err(IpcError::Io(io::Error::new(
                        io::ErrorKind::AlreadyExists,
                        format!(
                            "IPC socket path {} is occupied by a non-socket file",
                            path.display()
                        ),
                    )));
                }
            }
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(err) => return Err(IpcError::Io(err)),
        }

        let listener = match UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                return Err(IpcError::AlreadyRunning);
            }
            Err(err) => return Err(IpcError::Io(err)),
        };
        listener.set_nonblocking(true)?;
        if let Err(err) = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)) {
            let _ = std::fs::remove_file(&path);
            return Err(IpcError::Io(err));
        }
        let identity = match SocketIdentity::from_path(&path) {
            Ok(identity) => identity,
            Err(err) => {
                let _ = std::fs::remove_file(&path);
                return Err(err);
            }
        };

        let (tx, rx) = unbounded();
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = shutdown.clone();
        let handler = Arc::new(std::sync::Mutex::new(handler));
        let spawn_result = thread::Builder::new()
            .name("lumina-ipc".into())
            .spawn(move || {
                let mut workers: Vec<JoinHandle<()>> = Vec::new();
                while !thread_shutdown.load(Ordering::Relaxed) {
                    reap_finished_workers(&mut workers);
                    match listener.accept() {
                        Ok((stream, _)) => {
                            if workers.len() >= MAX_CONCURRENT_CLIENTS {
                                reject_busy_client(stream);
                                continue;
                            }
                            let queue = tx.clone();
                            let client_handler = handler.clone();
                            match thread::Builder::new()
                                .name("lumina-ipc-client".into())
                                .spawn(move || {
                                    handle_client(stream, &queue, &client_handler);
                                }) {
                                Ok(worker) => workers.push(worker),
                                Err(err) => {
                                    tracing::debug!(%err, "failed to spawn IPC client worker");
                                }
                            }
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(20));
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::Interrupted => continue,
                        Err(err) => {
                            tracing::debug!(%err, "IPC listener stopped");
                            break;
                        }
                    }
                }
                drop(listener);
                for worker in workers {
                    let _ = worker.join();
                }
            });
        let thread = finish_listener_start(spawn_result, &path, identity)?;

        Ok(Self {
            path,
            identity,
            requests: rx,
            shutdown,
            thread: Some(thread),
        })
    }

    /// Queue of requests received when no handler was supplied.
    pub fn requests(&self) -> Receiver<IpcRequest> {
        self.requests.clone()
    }

    /// Path of the bound socket.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Stop listening and remove the socket file if it still belongs to this server.
    pub fn shutdown(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        cleanup_bound_socket(&self.path, self.identity);
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn reap_finished_workers(workers: &mut Vec<JoinHandle<()>>) {
    let mut index = 0;
    while index < workers.len() {
        if workers[index].is_finished() {
            let worker = workers.swap_remove(index);
            let _ = worker.join();
        } else {
            index += 1;
        }
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn finish_listener_start(
    result: io::Result<JoinHandle<()>>,
    path: &Path,
    identity: SocketIdentity,
) -> Result<JoinHandle<()>, IpcError> {
    match result {
        Ok(thread) => Ok(thread),
        Err(err) => {
            cleanup_bound_socket(path, identity);
            Err(IpcError::Spawn(err.to_string()))
        }
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn cleanup_bound_socket(path: &Path, identity: SocketIdentity) {
    if identity.matches(path) {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn reject_busy_client(stream: UnixStream) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT));
    let mut stream = stream;
    let _ = stream.write_all(error_reply("too many concurrent IPC clients").as_bytes());
    let _ = stream.flush();
}

#[cfg(all(unix, not(target_env = "ohos")))]
fn error_reply(message: &str) -> String {
    let sanitized: String = message
        .chars()
        .map(|ch| match ch {
            '\r' | '\n' => ' ',
            _ => ch,
        })
        .collect();
    format!("ERR {sanitized}\n")
}

#[cfg(all(unix, not(target_env = "ohos")))]
type SharedHandler = Arc<std::sync::Mutex<Option<RequestHandler>>>;

#[cfg(all(unix, not(target_env = "ohos")))]
fn handle_client(
    stream: UnixStream,
    queue: &crossbeam_channel::Sender<IpcRequest>,
    handler: &SharedHandler,
) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_read_timeout(Some(CLIENT_IO_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CLIENT_IO_TIMEOUT));
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let read_result = {
        let mut limited = reader.by_ref().take(MAX_IPC_LINE_BYTES as u64);
        limited.read_line(&mut line)
    };
    let reply = match read_result {
        Ok(_) if line.len() >= MAX_IPC_LINE_BYTES && !line.ends_with('\n') => {
            error_reply("request line too long")
        }
        Ok(_) => match serde_json::from_str::<IpcRequest>(&line) {
            Ok(request) => {
                let guard = handler
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                match guard.as_ref() {
                    Some(handler) => match handler(request) {
                        Ok(()) => "OK\n".to_string(),
                        Err(message) => error_reply(&message),
                    },
                    None => match queue.send(request) {
                        Ok(()) => "OK\n".to_string(),
                        Err(_) => error_reply("UI loop is not running"),
                    },
                }
            }
            Err(err) => error_reply(&format!("invalid request: {err}")),
        },
        Err(err) => error_reply(&format!("read failed: {err}")),
    };
    let _ = reader.get_mut().write_all(reply.as_bytes());
    let _ = reader.get_mut().flush();
}

#[cfg(test)]
mod protocol_tests {
    use super::*;

    #[test]
    fn request_json_is_stable() {
        let request = IpcRequest::new(vec!["/a b.mp4".into()], true);
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(json, r#"{"paths":["/a b.mp4"],"enqueue":true}"#);
        let decoded: IpcRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, request);
        // `enqueue` and launch flags are optional for forward compatibility.
        let decoded: IpcRequest = serde_json::from_str(r#"{"paths":["/a.mp4"]}"#).unwrap();
        assert!(!decoded.enqueue);
        assert_eq!(decoded.hwdec, None);
        assert!(!decoded.software_render);
        assert!(!decoded.has_launch_flags());
    }

    #[test]
    fn launch_flags_round_trip_and_default_for_legacy_peers() {
        let request = IpcRequest::new(vec!["/a.mp4".into()], false)
            .with_launch_flags(Some("vaapi".into()), true);
        assert!(request.has_launch_flags());
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(
            json,
            r#"{"paths":["/a.mp4"],"enqueue":false,"hwdec":"vaapi","software_render":true}"#
        );
        let decoded: IpcRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, request);

        let hwdec_only =
            IpcRequest::new(vec![], false).with_launch_flags(Some("off".into()), false);
        let json = serde_json::to_string(&hwdec_only).unwrap();
        assert_eq!(json, r#"{"paths":[],"enqueue":false,"hwdec":"off"}"#);
        let decoded: IpcRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, hwdec_only);
        assert!(!json.contains("software_render"));
    }
}

#[cfg(not(any(all(unix, not(target_env = "ohos")), target_os = "windows")))]
mod stub {
    use super::{IpcError, IpcRequest};

    /// Primary-instance IPC listener.
    ///
    /// Targets without a transport (including HarmonyOS NEXT) fail binding so
    /// the application continues without single-instance forwarding.
    #[allow(dead_code)]
    pub struct IpcServer {
        _private: (),
    }

    impl IpcServer {
        fn unavailable() -> IpcError {
            IpcError::Io(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "single-instance IPC is not implemented on this platform",
            ))
        }

        /// Binding is not implemented on this platform.
        pub fn bind() -> Result<Self, IpcError> {
            Err(Self::unavailable())
        }

        /// Binding is not implemented on this platform.
        pub fn bind_with_handler(
            _handler: impl Fn(IpcRequest) -> Result<(), String> + Send + 'static,
        ) -> Result<Self, IpcError> {
            Err(Self::unavailable())
        }
    }

    /// No primary instance can be reached without a transport.
    pub fn is_running() -> bool {
        false
    }

    /// Forwarding reports no primary instance so the caller becomes primary.
    pub fn send_request(_request: &IpcRequest) -> Result<(), IpcError> {
        Err(IpcError::NotRunning)
    }
}

#[cfg(not(any(all(unix, not(target_env = "ohos")), target_os = "windows")))]
pub use stub::{IpcServer, is_running, send_request};

#[cfg(target_os = "windows")]
pub use crate::windows::ipc::{IpcServer, is_running, send_request};

#[cfg(all(test, unix, not(target_env = "ohos")))]
mod tests {
    use super::*;
    use std::os::unix::fs::FileTypeExt;
    use std::sync::Mutex;

    #[test]
    fn request_forwarding_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("runtime").join("lumina-player.sock");
        let server = IpcServer::bind_at(&path, None).unwrap();
        assert!(path.exists());

        let request = IpcRequest::new(vec!["/tmp/movie.mkv".into(), "https://x/y".into()], true);
        send_request_to(&path, &request).unwrap();

        let received = server
            .requests()
            .recv_timeout(Duration::from_secs(2))
            .expect("request queued");
        assert_eq!(received, request);

        let flagged = IpcRequest::new(vec!["/tmp/movie.mkv".into()], false)
            .with_launch_flags(Some("vaapi".into()), true);
        send_request_to(&path, &flagged).unwrap();
        let received = server
            .requests()
            .recv_timeout(Duration::from_secs(2))
            .expect("flagged request queued");
        assert_eq!(received, flagged);
        assert_eq!(received.hwdec.as_deref(), Some("vaapi"));
        assert!(received.software_render);

        // Multiple sequential requests are fine.
        send_request_to(&path, &IpcRequest::new(vec!["/tmp/b.mp4".into()], false)).unwrap();
        let second = server
            .requests()
            .recv_timeout(Duration::from_secs(2))
            .unwrap();
        assert_eq!(second.paths, vec!["/tmp/b.mp4".to_string()]);
        assert!(!second.enqueue);
    }

    #[test]
    fn handler_result_is_reflected_in_reply() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let received = Arc::new(Mutex::new(Vec::<IpcRequest>::new()));
        let sink = received.clone();
        let server = IpcServer::bind_at(
            &path,
            Some(Box::new(move |request: IpcRequest| {
                if request.paths.is_empty() {
                    return Err("nothing to open".into());
                }
                sink.lock().unwrap().push(request);
                Ok(())
            })),
        )
        .unwrap();

        send_request_to(&path, &IpcRequest::new(vec!["/media/a.mp4".into()], false)).unwrap();
        let err = send_request_to(&path, &IpcRequest::new(vec![], false)).unwrap_err();
        assert!(matches!(err, IpcError::Rejected(message) if message == "nothing to open"));
        assert_eq!(received.lock().unwrap().len(), 1);
        drop(server);
    }

    #[test]
    fn second_instance_is_detected_and_stale_socket_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");

        let mut server = IpcServer::bind_at(&path, None).unwrap();
        let err = IpcServer::bind_at(&path, None).err().unwrap();
        assert!(matches!(err, IpcError::AlreadyRunning));
        server.shutdown();
        assert!(!path.exists());

        // A leftover stale socket that nobody listens on is replaced.
        let stale_listener = UnixListener::bind(&path).unwrap();
        drop(stale_listener);
        let server = IpcServer::bind_at(&path, None).unwrap();
        send_request_to(&path, &IpcRequest::new(vec!["/x.mp4".into()], false)).unwrap();
        assert!(
            server
                .requests()
                .recv_timeout(Duration::from_secs(2))
                .is_ok()
        );
        drop(server);

        // A non-socket file is never deleted; binding fails without claiming another
        // instance owns the socket.
        std::fs::write(&path, b"user data").unwrap();
        let err = IpcServer::bind_at(&path, None).err().unwrap();
        assert!(matches!(err, IpcError::Io(_)));
        assert_eq!(std::fs::read(&path).unwrap(), b"user data");
        std::fs::remove_file(&path).unwrap();

        // A dangling symlink at the socket path is replaced rather than treated as live.
        std::os::unix::fs::symlink(dir.path().join("missing-target"), &path).unwrap();
        let server = IpcServer::bind_at(&path, None).unwrap();
        assert!(
            std::fs::symlink_metadata(&path)
                .unwrap()
                .file_type()
                .is_socket()
        );
        drop(server);
    }

    #[test]
    fn sending_without_server_reports_not_running() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing.sock");
        let err = send_request_to(&path, &IpcRequest::new(vec![], false)).unwrap_err();
        assert!(matches!(err, IpcError::NotRunning));
    }

    #[test]
    fn is_running_probe_tracks_live_listener() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        assert!(!is_running_at(&path));
        let server = IpcServer::bind_at(&path, None).unwrap();
        assert!(is_running_at(&path));
        drop(server);
        assert!(!is_running_at(&path));
    }

    #[test]
    fn socket_path_fallback_is_uid_scoped() {
        assert_eq!(
            socket_path_from_env(None, None, 4242),
            std::env::temp_dir()
                .join("lumina-player-4242")
                .join(SOCKET_NAME)
        );
        assert_eq!(
            socket_path_from_env(None, Some(OsString::from("")), 7),
            std::env::temp_dir()
                .join("lumina-player-7")
                .join(SOCKET_NAME)
        );
        assert_eq!(
            socket_path_from_env(None, Some(OsString::from("/run/user/1000")), 1000),
            PathBuf::from("/run/user/1000").join(SOCKET_NAME)
        );
        assert_eq!(
            socket_path_from_env(Some(OsString::from("/tmp/custom.sock")), None, 1000),
            PathBuf::from("/tmp/custom.sock")
        );
        assert_eq!(
            socket_path_from_env(Some(OsString::from("")), Some("/run/user/1".into()), 1),
            PathBuf::from("/run/user/1").join(SOCKET_NAME)
        );
    }

    #[test]
    fn lock_symlink_is_rejected_without_touching_target() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let target = dir.path().join("victim");
        std::fs::write(&target, b"user data").unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o644)).unwrap();
        std::os::unix::fs::symlink(&target, lock_path_for(&path)).unwrap();

        let err = IpcServer::bind_at(&path, None).err().unwrap();
        assert!(matches!(err, IpcError::Io(_)), "unexpected error: {err:?}");
        assert_eq!(std::fs::read(&target).unwrap(), b"user data");
        let mode = std::fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o644);
        assert!(std::fs::symlink_metadata(&path).is_err());
    }

    #[test]
    fn fallback_runtime_directory_is_private_and_rejects_symlinks() {
        let dir = tempfile::tempdir().unwrap();
        let private = dir.path().join("lumina-player-4242");
        ensure_private_runtime_dir(&private, current_uid()).unwrap();
        let metadata = std::fs::symlink_metadata(&private).unwrap();
        assert!(metadata.file_type().is_dir());
        assert_eq!(metadata.uid(), current_uid());
        assert_eq!(metadata.permissions().mode() & 0o777, 0o700);

        let target = dir.path().join("target");
        std::fs::create_dir(&target).unwrap();
        std::fs::set_permissions(&target, std::fs::Permissions::from_mode(0o755)).unwrap();
        let link = dir.path().join("lumina-player-link");
        std::os::unix::fs::symlink(&target, &link).unwrap();
        let err = ensure_private_runtime_dir(&link, current_uid()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        let target_mode = std::fs::symlink_metadata(&target)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(target_mode, 0o755);

        let err = ensure_private_runtime_dir(&private, current_uid().wrapping_add(1)).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn listener_spawn_failure_removes_bound_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let listener = UnixListener::bind(&path).unwrap();
        let identity = SocketIdentity::from_path(&path).unwrap();
        drop(listener);
        assert!(std::fs::symlink_metadata(&path).is_ok());

        let result: io::Result<JoinHandle<()>> = Err(io::Error::other("spawn failed"));
        let err = finish_listener_start(result, &path, identity)
            .err()
            .unwrap();
        assert!(
            matches!(err, IpcError::Spawn(_)),
            "unexpected error: {err:?}"
        );
        assert!(std::fs::symlink_metadata(&path).is_err());
    }

    #[test]
    fn stalled_client_does_not_block_other_requests() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let server = IpcServer::bind_at(&path, None).unwrap();
        let mut stalled = UnixStream::connect(&path).unwrap();
        stalled.write_all(b"{\"paths\":[").unwrap();
        std::thread::sleep(Duration::from_millis(50));

        let started = std::time::Instant::now();
        let request = IpcRequest::new(vec!["/a.mp4".into()], false);
        send_request_to(&path, &request).unwrap();
        let received = server
            .requests()
            .recv_timeout(Duration::from_secs(1))
            .expect("request queued while another client is stalled");
        assert_eq!(received, request);
        assert!(
            started.elapsed() < Duration::from_millis(1000),
            "request waited on stalled client for {:?}",
            started.elapsed()
        );
        drop(stalled);
        drop(server);
    }

    #[test]
    fn bound_socket_is_owner_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let _server = IpcServer::bind_at(&path, None).unwrap();
        let mode = std::fs::symlink_metadata(&path)
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let lock_mode = std::fs::metadata(lock_path_for(&path))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(lock_mode, 0o600);
    }

    #[test]
    fn concurrent_bind_elects_exactly_one_primary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let barrier = Arc::new(std::sync::Barrier::new(4));
        let mut handles = Vec::new();
        for _ in 0..4 {
            let path = path.clone();
            let barrier = barrier.clone();
            handles.push(std::thread::spawn(move || {
                barrier.wait();
                IpcServer::bind_at(&path, None)
            }));
        }
        let results: Vec<_> = handles
            .into_iter()
            .map(|handle| handle.join().unwrap())
            .collect();
        assert_eq!(results.iter().filter(|result| result.is_ok()).count(), 1);
        assert_eq!(
            results
                .iter()
                .filter(|result| matches!(result, Err(IpcError::AlreadyRunning)))
                .count(),
            3
        );
    }

    #[test]
    fn shutdown_does_not_unlink_a_replaced_socket() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let mut server = IpcServer::bind_at(&path, None).unwrap();
        std::fs::remove_file(&path).unwrap();
        let replacement = UnixListener::bind(&path).unwrap();
        let replacement_ino = std::fs::symlink_metadata(&path).unwrap().ino();

        server.shutdown();
        let metadata = std::fs::symlink_metadata(&path).expect("replacement socket kept");
        assert_eq!(metadata.ino(), replacement_ino);
        assert!(metadata.file_type().is_socket());
        drop(replacement);
    }

    #[test]
    fn permission_denied_is_not_reported_as_not_running() {
        let err = map_connect_error(io::Error::from(io::ErrorKind::PermissionDenied));
        assert!(matches!(
            err,
            IpcError::Io(ref io_err) if io_err.kind() == io::ErrorKind::PermissionDenied
        ));
        let missing = map_connect_error(io::Error::from(io::ErrorKind::NotFound));
        assert!(matches!(missing, IpcError::NotRunning));
        let refused = map_connect_error(io::Error::from(io::ErrorKind::ConnectionRefused));
        assert!(matches!(refused, IpcError::NotRunning));
    }

    #[test]
    fn oversized_request_line_is_rejected_without_invoking_handler() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let called = Arc::new(AtomicBool::new(false));
        let called_flag = called.clone();
        let _server = IpcServer::bind_at(
            &path,
            Some(Box::new(move |_| {
                called_flag.store(true, Ordering::SeqCst);
                Ok(())
            })),
        )
        .unwrap();

        let mut stream = UnixStream::connect(&path).unwrap();
        let oversized = vec![b'a'; MAX_IPC_LINE_BYTES + 256];
        // The server stops reading at the 64 KiB bound, writes its rejection,
        // and closes while the client may still be writing the trailing bytes.
        // On macOS the smaller socket buffer can surface that expected close
        // before `write_all` finishes as EPIPE(32), ECONNRESET(54) or
        // ENOTCONN(57) (BrokenPipe/ConnectionReset/NotConnected); a close can
        // also surface as ConnectionAborted. Treat all of them as the expected
        // early close, since which one wins the race is timing-dependent.
        let closed_during_write = match stream.write_all(&oversized) {
            Ok(()) => false,
            Err(err)
                if matches!(
                    err.kind(),
                    io::ErrorKind::BrokenPipe
                        | io::ErrorKind::ConnectionReset
                        | io::ErrorKind::NotConnected
                        | io::ErrorKind::ConnectionAborted
                ) =>
            {
                true
            }
            Err(err) => panic!("unexpected write error: {err}"),
        };
        let mut reply = String::new();
        let read_result = BufReader::new(stream).read_line(&mut reply);
        match read_result {
            Ok(_) => {
                assert!(reply.starts_with("ERR "), "unexpected reply: {reply:?}");
                assert!(reply.contains("too long"), "unexpected reply: {reply:?}");
            }
            // If the close has already raced the write, the client may also
            // observe the connection reset/close instead of the queued reply.
            Err(err)
                if closed_during_write
                    && matches!(
                        err.kind(),
                        io::ErrorKind::BrokenPipe
                            | io::ErrorKind::ConnectionReset
                            | io::ErrorKind::NotConnected
                            | io::ErrorKind::ConnectionAborted
                    ) =>
            {
                // The server closed before the reply could be read; the
                // assertion below still verifies the handler was not invoked.
            }
            Err(err) => panic!("unexpected read error: {err}"),
        }
        assert!(!called.load(Ordering::SeqCst));
    }

    #[test]
    fn error_replies_escape_newlines() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("lumina.sock");
        let _server = IpcServer::bind_at(
            &path,
            Some(Box::new(|_| Err("first line\nsecond\rthird".into()))),
        )
        .unwrap();

        let err =
            send_request_to(&path, &IpcRequest::new(vec!["/a.mp4".into()], false)).unwrap_err();
        match err {
            IpcError::Rejected(message) => {
                assert_eq!(message, "first line second third");
                assert!(!message.contains('\n'));
                assert!(!message.contains('\r'));
            }
            other => panic!("unexpected error: {other:?}"),
        }
    }
}
