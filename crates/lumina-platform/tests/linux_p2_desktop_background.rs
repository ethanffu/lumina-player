//! Isolated-bus integration coverage for Linux background idle inhibition.
//!
//! Starts a private `dbus-daemon --session` and a fake
//! `org.freedesktop.ScreenSaver` service, then verifies that the inhibitor
//! acquires, releases, re-acquires and releases on shutdown with the expected
//! application name/reason and cookie.

#![cfg(all(target_os = "linux", not(target_env = "ohos")))]

use std::io::{BufRead, BufReader};
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::Duration;

use lumina_platform::inhibit::Inhibitor;

struct PrivateBus {
    child: Child,
    previous_address: Option<String>,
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
                eprintln!("skipping Linux background inhibitor test: dbus-daemon is not installed");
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
        let previous_address = std::env::var("DBUS_SESSION_BUS_ADDRESS").ok();
        // SAFETY: this integration-test binary contains this single test and
        // no other threads read the environment before the inhibitor starts.
        unsafe {
            std::env::set_var("DBUS_SESSION_BUS_ADDRESS", &address);
        }
        Some(Self {
            child,
            previous_address,
        })
    }
}

impl Drop for PrivateBus {
    fn drop(&mut self) {
        // SAFETY: see `PrivateBus::start`; the test restores the environment
        // before the process exits.
        unsafe {
            match &self.previous_address {
                Some(address) => std::env::set_var("DBUS_SESSION_BUS_ADDRESS", address),
                None => std::env::remove_var("DBUS_SESSION_BUS_ADDRESS"),
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct RecordingScreenSaver {
    events: crossbeam_channel::Sender<String>,
}

#[zbus::interface(name = "org.freedesktop.ScreenSaver")]
impl RecordingScreenSaver {
    async fn inhibit(&self, application_name: String, reason: String) -> zbus::fdo::Result<u32> {
        let _ = self
            .events
            .send(format!("inhibit|{application_name}|{reason}"));
        Ok(42)
    }

    async fn un_inhibit(&self, cookie: u32) -> zbus::fdo::Result<()> {
        let _ = self.events.send(format!("uninhibit|{cookie}"));
        Ok(())
    }
}

struct FakeScreenSaver {
    stop_tx: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<thread::JoinHandle<()>>,
}

impl FakeScreenSaver {
    fn start(events: crossbeam_channel::Sender<String>) -> Self {
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let (stop_tx, stop_rx) = tokio::sync::oneshot::channel::<()>();
        let thread = thread::Builder::new()
            .name("fake-screensaver".into())
            .spawn(move || {
                let runtime = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("build fake screensaver runtime");
                runtime.block_on(async move {
                    let connection = zbus::connection::Builder::session()
                        .name("org.freedesktop.ScreenSaver")
                        .serve_at(
                            "/org/freedesktop/ScreenSaver",
                            RecordingScreenSaver { events },
                        )
                        .build()
                        .await
                        .expect("build fake screensaver connection");
                    let _keep_alive = connection;
                    let _ = ready_tx.send(());
                    let _ = stop_rx.await;
                });
            })
            .expect("spawn fake screensaver service");
        ready_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("fake screensaver ready");
        Self {
            stop_tx: Some(stop_tx),
            thread: Some(thread),
        }
    }
}

impl Drop for FakeScreenSaver {
    fn drop(&mut self) {
        if let Some(stop_tx) = self.stop_tx.take() {
            let _ = stop_tx.send(());
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[test]
fn linux_p2_idle_inhibitor_acquires_releases_and_cleans_up_on_shutdown() {
    let Some(_bus) = PrivateBus::start() else {
        return;
    };
    let (events_tx, events_rx) = crossbeam_channel::unbounded();
    let _fake = FakeScreenSaver::start(events_tx);

    let mut inhibitor = Inhibitor::start();
    inhibitor.set_active(true);
    assert_eq!(
        events_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("inhibit call on private bus"),
        "inhibit|Lumina Player|Playing media"
    );
    // Repeated active requests must not acquire a second inhibitor.
    inhibitor.set_active(true);
    assert!(
        events_rx.recv_timeout(Duration::from_millis(120)).is_err(),
        "duplicate active request must not re-inhibit"
    );

    inhibitor.set_active(false);
    assert_eq!(
        events_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("uninhibit call on pause/stop"),
        "uninhibit|42"
    );

    inhibitor.set_active(true);
    assert_eq!(
        events_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("re-inhibit call"),
        "inhibit|Lumina Player|Playing media"
    );

    inhibitor.shutdown();
    assert_eq!(
        events_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("shutdown releases the active inhibitor"),
        "uninhibit|42"
    );
}
