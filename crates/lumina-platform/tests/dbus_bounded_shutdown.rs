//! Isolated-bus integration coverage for bounded Linux D-Bus worker
//! shutdown/startup.
//!
//! The test starts a private `dbus-daemon --session` instance and a fake
//! service that accepts calls and never replies, then verifies that worker
//! shutdowns and MPRIS startup degrade within a short deadline instead of
//! hanging the caller. It also points the MPRIS startup at an unresponsive
//! session-bus socket to exercise the readiness timeout path directly.

#![cfg(all(target_os = "linux", not(target_env = "ohos")))]

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixListener;
use std::process::{Child, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use lumina_platform::inhibit::Inhibitor;
use lumina_platform::mpris::MprisService;
use lumina_platform::notify_desktop::{DesktopNotifier, format_track_notification};
use lumina_platform::tray::TrayService;
use zbus::zvariant::OwnedVariant;

const SCREEN_SAVER_SERVICE: &str = "org.freedesktop.ScreenSaver";
const WATCHER_SERVICE: &str = "org.kde.StatusNotifierWatcher";
const NOTIFICATIONS_SERVICE: &str = "org.freedesktop.Notifications";

struct SessionBusEnv {
    previous: Option<String>,
}

impl SessionBusEnv {
    fn set(address: &str) -> Self {
        let previous = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
        // SAFETY: this integration-test binary contains a single test, and all
        // workers that read the environment are started and stopped inside it.
        unsafe {
            std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address);
        }
        Self { previous }
    }
}

impl Drop for SessionBusEnv {
    fn drop(&mut self) {
        // SAFETY: see `SessionBusEnv::set`.
        unsafe {
            match &self.previous {
                Some(address) => std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address),
                None => std::env::remove_var("DBUS_SESSION_BUS_ADDRESS"),
            }
        }
    }
}

struct PrivateBus {
    child: Child,
    _env: SessionBusEnv,
}

impl PrivateBus {
    fn start() -> Option<Self> {
        let mut child = match Command::new("dbus-daemon")
            .args(["--session", "--nofork", "--nopidfile", "--print-address=1"])
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
        {
            Ok(child) => child,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                eprintln!("skipping D-Bus bounded shutdown test: dbus-daemon is not installed");
                return None;
            }
            Err(err) => panic!("spawn private dbus-daemon: {err}"),
        };
        let stdout = child.stdout.take().expect("dbus-daemon stdout");
        let mut reader = BufReader::new(stdout);
        let mut address = String::new();
        reader
            .read_line(&mut address)
            .expect("read private bus address");
        let address = address.trim().to_string();
        assert!(
            address.starts_with("unix:"),
            "unexpected private bus address: {address:?}"
        );
        let env = SessionBusEnv::set(&address);
        Some(Self { child, _env: env })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        // `_env` restores the previous address after the bus is gone.
    }
}

struct HangingScreenSaver;

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl HangingScreenSaver {
    async fn inhibit(&self, application_name: String, reason: String) -> zbus::fdo::Result<u32> {
        let _ = (application_name, reason);
        std::future::pending().await
    }

    async fn un_inhibit(&self, cookie: u32) -> zbus::fdo::Result<()> {
        let _ = cookie;
        std::future::pending().await
    }
}

struct HangingWatcher;

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl HangingWatcher {
    async fn register_status_notifier_item(&self, service: String) -> zbus::fdo::Result<()> {
        let _ = service;
        std::future::pending().await
    }
}

struct HangingNotifications;

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl HangingNotifications {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedVariant>,
        expire_timeout: i32,
    ) -> zbus::fdo::Result<u32> {
        let _ = (
            app_name,
            replaces_id,
            app_icon,
            summary,
            body,
            actions,
            hints,
            expire_timeout,
        );
        std::future::pending().await
    }
}

/// Fake service that owns the desktop service names and accepts every method
/// call without ever sending a reply.
struct HangingFakeService {
    stop_tx: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl HangingFakeService {
    fn start() -> Self {
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let thread = thread::Builder::new()
            .name("fake-hanging-dbus-service".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("build fake service runtime");
                runtime.block_on(async move {
                    let connection = zbus::connection::Builder::session()
                        .name(SCREEN_SAVER_SERVICE)
                        .name(WATCHER_SERVICE)
                        .name(NOTIFICATIONS_SERVICE)
                        .serve_at("/org/freedesktop/ScreenSaver", HangingScreenSaver)
                        .serve_at("/ScreenSaver", HangingScreenSaver)
                        .serve_at("/StatusNotifierWatcher", HangingWatcher)
                        .serve_at("/org/freedesktop/Notifications", HangingNotifications)
                        .build()
                        .await
                        .expect("build fake D-Bus service connection");
                    let _keep_alive = connection;
                    let _ = ready_tx.send(());
                    let _ = stop_rx.await;
                });
            })
            .expect("spawn fake D-Bus service");
        ready_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("fake D-Bus service ready");
        Self {
            stop_tx: Some(stop_tx),
            thread: Some(thread),
        }
    }
}

impl Drop for HangingFakeService {
    fn drop(&mut self) {
        if let Some(stop_tx) = self.stop_tx.take() {
            let _ = stop_tx.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// A session-bus socket that accepts the connection and never answers the
/// D-Bus authentication/Hello exchange.
struct HangingBusSocket {
    dir: tempfile::TempDir,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl HangingBusSocket {
    fn start() -> Self {
        let dir = tempfile::tempdir().expect("temp dir for hanging bus socket");
        let path = dir.path().join("bus.sock");
        let listener = UnixListener::bind(&path).expect("bind hanging bus socket");
        listener
            .set_nonblocking(true)
            .expect("set hanging bus listener nonblocking");
        let stop = Arc::new(AtomicBool::new(false));
        let stop_thread = Arc::clone(&stop);
        let thread = thread::Builder::new()
            .name("hanging-bus-socket".into())
            .spawn(move || {
                let mut held = Vec::new();
                while !stop_thread.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _)) => held.push(stream),
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(5));
                        }
                        Err(_) => break,
                    }
                }
            })
            .expect("spawn hanging bus socket thread");
        Self {
            dir,
            stop,
            thread: Some(thread),
        }
    }

    fn address(&self) -> String {
        format!("unix:path={}", self.dir.path().join("bus.sock").display())
    }
}

impl Drop for HangingBusSocket {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn assert_shutdown_within<T>(name: &str, mut service: T, shutdown: impl FnOnce(&mut T)) {
    let started = Instant::now();
    shutdown(&mut service);
    let elapsed = started.elapsed();
    assert!(
        elapsed < Duration::from_secs(2),
        "{name} exceeded bounded shutdown: {elapsed:?}"
    );
}

#[test]
fn dbus_workers_shutdown_and_mpris_start_are_bounded() {
    let Some(_bus) = PrivateBus::start() else {
        return;
    };
    let _fake_service = HangingFakeService::start();

    let inhibitor = Inhibitor::start();
    inhibitor.set_active(true);
    thread::sleep(Duration::from_millis(100));
    assert_shutdown_within("Inhibitor::shutdown", inhibitor, |service| {
        service.shutdown();
    });

    let (tray_tx, _tray_rx) = crossbeam_channel::unbounded();
    let tray = TrayService::start(tray_tx);
    thread::sleep(Duration::from_millis(100));
    assert_shutdown_within("TrayService::shutdown", tray, |service| {
        service.shutdown();
    });

    let notifier = DesktopNotifier::start();
    notifier.notify(format_track_notification("Song", None, None));
    thread::sleep(Duration::from_millis(100));
    assert_shutdown_within("DesktopNotifier::shutdown", notifier, |service| {
        service.shutdown();
    });

    drop(_fake_service);
    drop(_bus);

    let hanging_bus = HangingBusSocket::start();
    let _env = SessionBusEnv::set(&hanging_bus.address());
    let (commands_tx, _commands_rx) = crossbeam_channel::unbounded();
    let started = Instant::now();
    let mpris = MprisService::start(commands_tx);
    let elapsed = started.elapsed();
    assert!(
        mpris.is_err(),
        "MPRIS start should degrade when the session bus never responds"
    );
    assert!(
        elapsed < Duration::from_secs(2),
        "MprisService::start exceeded bounded startup: {elapsed:?}"
    );
}
