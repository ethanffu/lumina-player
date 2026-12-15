//! Single-instance IPC over a Unix domain socket at
//! `$XDG_RUNTIME_DIR/lumina-player.sock` (override with `LUMINA_SOCKET`).
//!
//! The primary instance binds the socket and hands every incoming
//! [`IpcRequest`] to a handler (the app injects `PlatformCommand::OpenPaths`
//! into the UI loop). Secondary invocations connect, forward their paths and
//! exit immediately, so opening a video from a file manager reuses the
//! existing window.

use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use crossbeam_channel::{Receiver, unbounded};
use serde::{Deserialize, Serialize};

/// Socket file name inside the runtime directory.
pub const SOCKET_NAME: &str = "lumina-player.sock";
/// Environment override for the socket path (tests, portable setups).
pub const ENV_SOCKET: &str = "LUMINA_SOCKET";
/// Environment override for the runtime directory.
const ENV_RUNTIME_DIR: &str = "XDG_RUNTIME_DIR";

/// Request forwarded from a secondary invocation to the primary instance.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcRequest {
    /// Media paths or URIs to open or enqueue.
    pub paths: Vec<String>,
    /// Append to the existing queue instead of replacing it.
    #[serde(default)]
    pub enqueue: bool,
}

impl IpcRequest {
    pub fn new(paths: Vec<String>, enqueue: bool) -> Self {
        Self { paths, enqueue }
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
pub fn socket_path() -> PathBuf {
    if let Some(path) = std::env::var_os(ENV_SOCKET).filter(|v| !v.is_empty()) {
        return PathBuf::from(path);
    }
    let runtime = std::env::var_os(ENV_RUNTIME_DIR)
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    runtime.join(SOCKET_NAME)
}

/// Send a request to the primary instance at the default socket path.
pub fn send_request(request: &IpcRequest) -> Result<(), IpcError> {
    send_request_to(&socket_path(), request)
}

/// Send a request to an explicit socket path, waiting for the acknowledgement.
pub fn send_request_to(path: &Path, request: &IpcRequest) -> Result<(), IpcError> {
    let mut stream = match UnixStream::connect(path) {
        Ok(stream) => stream,
        Err(err)
            if matches!(
                err.kind(),
                std::io::ErrorKind::NotFound
                    | std::io::ErrorKind::ConnectionRefused
                    | std::io::ErrorKind::PermissionDenied
            ) =>
        {
            return Err(IpcError::NotRunning);
        }
        Err(err) => return Err(IpcError::Io(err)),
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

type RequestHandler = Box<dyn Fn(IpcRequest) -> Result<(), String> + Send + 'static>;

/// Primary-instance socket listener.
///
/// Requests can be consumed either through [`IpcServer::requests`] or through
/// a handler closure passed to [`IpcServer::bind_with_handler`].
pub struct IpcServer {
    path: PathBuf,
    requests: Receiver<IpcRequest>,
    shutdown: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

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
            std::fs::create_dir_all(parent)?;
        }

        // Is a live instance already accepting connections?
        if UnixStream::connect(&path).is_ok() {
            return Err(IpcError::AlreadyRunning);
        }
        // Stale socket file from a crashed instance: remove it.
        if path.exists() {
            let _ = std::fs::remove_file(&path);
        }

        let listener = match UnixListener::bind(&path) {
            Ok(listener) => listener,
            Err(err) if err.kind() == std::io::ErrorKind::AddrInUse => {
                return Err(IpcError::AlreadyRunning);
            }
            Err(err) => return Err(IpcError::Io(err)),
        };
        listener.set_nonblocking(true)?;

        let (tx, rx) = unbounded();
        let shutdown = Arc::new(AtomicBool::new(false));
        let thread_shutdown = shutdown.clone();
        let thread = thread::Builder::new()
            .name("lumina-ipc".into())
            .spawn(move || {
                while !thread_shutdown.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            handle_client(stream, &tx, handler.as_ref());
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
            })
            .map_err(|err| IpcError::Spawn(err.to_string()))?;

        Ok(Self {
            path,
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

    /// Stop listening and remove the socket file.
    pub fn shutdown(&mut self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn handle_client(
    stream: UnixStream,
    queue: &crossbeam_channel::Sender<IpcRequest>,
    handler: Option<&RequestHandler>,
) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(1500)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(1500)));
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    let reply = match reader.read_line(&mut line) {
        Ok(_) => match serde_json::from_str::<IpcRequest>(&line) {
            Ok(request) => match handler {
                Some(handler) => match handler(request) {
                    Ok(()) => "OK\n".to_string(),
                    Err(message) => format!("ERR {message}\n"),
                },
                None => match queue.send(request) {
                    Ok(()) => "OK\n".to_string(),
                    Err(_) => "ERR UI loop is not running\n".to_string(),
                },
            },
            Err(err) => format!("ERR invalid request: {err}\n"),
        },
        Err(err) => format!("ERR read failed: {err}\n"),
    };
    let _ = reader.get_mut().write_all(reply.as_bytes());
    let _ = reader.get_mut().flush();
}

#[cfg(test)]
mod tests {
    use super::*;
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

        // A leftover file that nobody listens on is treated as stale.
        std::fs::write(&path, b"stale").unwrap();
        let server = IpcServer::bind_at(&path, None).unwrap();
        send_request_to(&path, &IpcRequest::new(vec!["/x.mp4".into()], false)).unwrap();
        assert!(
            server
                .requests()
                .recv_timeout(Duration::from_secs(2))
                .is_ok()
        );
    }

    #[test]
    fn sending_without_server_reports_not_running() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("missing.sock");
        let err = send_request_to(&path, &IpcRequest::new(vec![], false)).unwrap_err();
        assert!(matches!(err, IpcError::NotRunning));
    }

    #[test]
    fn request_json_is_stable() {
        let request = IpcRequest::new(vec!["/a b.mp4".into()], true);
        let json = serde_json::to_string(&request).unwrap();
        assert_eq!(json, r#"{"paths":["/a b.mp4"],"enqueue":true}"#);
        let decoded: IpcRequest = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, request);
        // `enqueue` is optional for forward compatibility.
        let decoded: IpcRequest = serde_json::from_str(r#"{"paths":["/a.mp4"]}"#).unwrap();
        assert!(!decoded.enqueue);
    }
}
