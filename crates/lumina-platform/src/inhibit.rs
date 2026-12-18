//! D-Bus screen-saver / idle inhibition while video or audio is playing.
//!
//! Backends are tried in order until one succeeds:
//! 1. `org.freedesktop.ScreenSaver` (KDE Plasma, XFCE, Cinnamon, …) and the
//!    GNOME screen saver service (`org.gnome.ScreenSaver`);
//! 2. `org.gnome.SessionManager.Inhibit` (GNOME Shell);
//! 3. `org.freedesktop.portal.Inhibit` (xdg-desktop-portal, works on
//!    Wayland compositors with portal backends).
//!
//! The returned cookie / portal request handle is kept until playback pauses
//! or stops, at which point it is released automatically.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const APP_NAME: &str = "Lumina Player";
const INHIBIT_REASON: &str = "Playing media";
const DBUS_METHOD_TIMEOUT: Duration = Duration::from_millis(500);
const DBUS_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const SHUTDOWN_WAIT_TIMEOUT: Duration = Duration::from_millis(500);

#[zbus::proxy(
    interface = "org.freedesktop.ScreenSaver",
    default_service = "org.freedesktop.ScreenSaver",
    default_path = "/org/freedesktop/ScreenSaver"
)]
trait ScreenSaver {
    fn inhibit(&self, application_name: &str, reason: &str) -> zbus::Result<u32>;
    // NOTE: maps to D-Bus method `UnInhibit` (capital I) via PascalCase conversion.
    fn un_inhibit(&self, cookie: u32) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.gnome.SessionManager",
    default_service = "org.gnome.SessionManager",
    default_path = "/org/gnome/SessionManager"
)]
trait GnomeSessionManager {
    fn inhibit(
        &self,
        app_id: &str,
        toplevel_xid: u32,
        reason: &str,
        flags: u32,
    ) -> zbus::Result<u32>;
    // NOTE: maps to D-Bus method `UnInhibit` (capital I) via PascalCase conversion.
    fn un_inhibit(&self, cookie: u32) -> zbus::Result<()>;
}

#[zbus::proxy(
    interface = "org.freedesktop.portal.Inhibit",
    default_service = "org.freedesktop.portal.Desktop",
    default_path = "/org/freedesktop/portal/desktop"
)]
trait PortalInhibit {
    fn inhibit(
        &self,
        parent_window: &str,
        flags: u32,
        options: HashMap<String, zbus::Variant<'static>>,
    ) -> zbus::Result<zbus::OwnedObjectPath>;
}

#[zbus::proxy(
    interface = "org.freedesktop.portal.Request",
    default_service = "org.freedesktop.portal.Desktop"
)]
trait PortalRequest {
    fn close(&self) -> zbus::Result<()>;
}

/// Flags for portal/session inhibitors.
const PORTAL_INHIBIT_IDLE: u32 = 8;
const GNOME_INHIBIT_IDLE: u32 = 8;

#[derive(Debug, Clone)]
enum ActiveInhibit {
    ScreenSaver {
        service: &'static str,
        path: &'static str,
        cookie: u32,
    },
    Gnome {
        cookie: u32,
    },
    Portal {
        handle: String,
    },
}

async fn acquire(conn: &zbus::Connection) -> Result<ActiveInhibit, String> {
    // 1. freedesktop / KDE / GNOME screen saver services (cookie based).
    for (service, path) in [
        (
            "org.freedesktop.ScreenSaver",
            "/org/freedesktop/ScreenSaver",
        ),
        ("org.freedesktop.ScreenSaver", "/ScreenSaver"),
        ("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver"),
    ] {
        let result = async {
            let proxy = ScreenSaverProxy::builder(conn)
                .destination(service)
                .interface(service)
                .path(path)
                .build()
                .await?;
            proxy.inhibit(APP_NAME, INHIBIT_REASON).await
        }
        .await;
        match result {
            Ok(cookie) => {
                return Ok(ActiveInhibit::ScreenSaver {
                    service,
                    path,
                    cookie,
                });
            }
            Err(err) => {
                tracing::trace!(%err, service, path, "ScreenSaver inhibit unavailable");
            }
        }
    }

    // 2. GNOME SessionManager.
    let gnome = async {
        let proxy = GnomeSessionManagerProxy::builder(conn).build().await?;
        proxy
            .inhibit(
                "io.github.ethanffu.LuminaPlayer",
                0,
                INHIBIT_REASON,
                GNOME_INHIBIT_IDLE,
            )
            .await
    }
    .await;
    match gnome {
        Ok(cookie) => return Ok(ActiveInhibit::Gnome { cookie }),
        Err(err) => tracing::trace!(%err, "GNOME SessionManager inhibit unavailable"),
    }

    // 3. xdg-desktop-portal Inhibit (session-bus portal on Wayland desktops).
    let portal = async {
        let proxy = PortalInhibitProxy::builder(conn).build().await?;
        let mut options: HashMap<String, zbus::Variant<'static>> = HashMap::new();
        options.insert(
            "reason".to_string(),
            zbus::Variant::from(format!("{APP_NAME}: {INHIBIT_REASON}")),
        );
        proxy.inhibit("", PORTAL_INHIBIT_IDLE, options).await
    }
    .await;
    match portal {
        Ok(handle) => Ok(ActiveInhibit::Portal {
            handle: handle.as_str().to_string(),
        }),
        Err(err) => Err(format!("no idle inhibit backend available: {err}")),
    }
}

async fn release(conn: &zbus::Connection, inhibit: ActiveInhibit) -> Result<(), String> {
    match inhibit {
        ActiveInhibit::ScreenSaver {
            service,
            path,
            cookie,
        } => {
            let proxy = ScreenSaverProxy::builder(conn)
                .destination(service)
                .interface(service)
                .path(path)
                .build()
                .await
                .map_err(|err| err.to_string())?;
            proxy
                .un_inhibit(cookie)
                .await
                .map_err(|err| err.to_string())
        }
        ActiveInhibit::Gnome { cookie } => {
            let proxy = GnomeSessionManagerProxy::builder(conn)
                .build()
                .await
                .map_err(|err| err.to_string())?;
            proxy
                .un_inhibit(cookie)
                .await
                .map_err(|err| err.to_string())
        }
        ActiveInhibit::Portal { handle } => {
            let proxy = PortalRequestProxy::builder(conn)
                .path(handle)
                .build()
                .await
                .map_err(|err| err.to_string())?;
            proxy.close().await.map_err(|err| err.to_string())
        }
    }
}

/// Handle to the background idle-inhibit worker.
pub struct Inhibitor {
    tx: Option<UnboundedSender<bool>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    done_rx: Mutex<Option<Receiver<()>>>,
}

impl Inhibitor {
    /// Spawn the idle-inhibit worker thread. Never fails; if D-Bus is not
    /// available the worker simply becomes a no-op.
    pub fn start() -> Self {
        let (tx, rx) = unbounded_channel::<bool>();
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let thread = thread::Builder::new()
            .name("lumina-inhibit".into())
            .spawn(move || {
                worker(rx);
                let _ = done_tx.send(());
            })
            .ok();
        Self {
            tx: Some(tx),
            thread: Mutex::new(thread),
            done_rx: Mutex::new(Some(done_rx)),
        }
    }

    /// Request or release the idle inhibitor (non-blocking; the worker does
    /// the D-Bus round trips off the UI thread).
    pub fn set_active(&self, active: bool) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(active);
        }
    }

    /// Stop the worker, releasing any active inhibitor. Waits only briefly
    /// for the worker and detaches it if a stuck D-Bus operation outlives the
    /// deadline so UI shutdown never hangs.
    pub fn shutdown(&mut self) {
        self.tx.take();
        let thread = self.thread.lock().take();
        let done_rx = self.done_rx.lock().take();
        if let Some(thread) = thread {
            let finished = match done_rx {
                Some(rx) => !matches!(
                    rx.recv_timeout(SHUTDOWN_WAIT_TIMEOUT),
                    Err(RecvTimeoutError::Timeout)
                ),
                None => false,
            };
            if finished {
                let _ = thread.join();
            } else {
                tracing::warn!(
                    timeout_ms = SHUTDOWN_WAIT_TIMEOUT.as_millis(),
                    "idle inhibit worker did not stop before timeout; detaching"
                );
            }
        }
    }
}

impl Drop for Inhibitor {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker(mut rx: UnboundedReceiver<bool>) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            tracing::debug!(%err, "idle inhibit runtime unavailable");
            return;
        }
    };
    runtime.block_on(async move {
        let connection = match tokio::time::timeout(
            DBUS_CONNECT_TIMEOUT,
            zbus::connection::Builder::session()
                .method_timeout(DBUS_METHOD_TIMEOUT)
                .build(),
        )
        .await
        {
            Ok(Ok(connection)) => connection,
            Ok(Err(err)) => {
                tracing::debug!(%err, "idle inhibit disabled: no D-Bus session bus");
                // Drain requests so senders never block; nothing to do.
                while rx.recv().await.is_some() {}
                return;
            }
            Err(_) => {
                tracing::debug!("idle inhibit disabled: D-Bus connection timed out");
                while rx.recv().await.is_some() {}
                return;
            }
        };

        let mut active: Option<ActiveInhibit> = None;
        let mut backend_unavailable = false;

        while let Some(want_active) = rx.recv().await {
            if want_active {
                if active.is_none() && !backend_unavailable {
                    match acquire(&connection).await {
                        Ok(inhibit) => {
                            tracing::debug!(backend = ?inhibit, "idle inhibitor acquired");
                            active = Some(inhibit);
                        }
                        Err(err) => {
                            tracing::debug!(%err, "idle inhibitor unavailable");
                            backend_unavailable = true;
                        }
                    }
                }
            } else {
                backend_unavailable = false;
                if let Some(inhibit) = active.take() {
                    if let Err(err) = release(&connection, inhibit).await {
                        tracing::debug!(%err, "failed to release idle inhibitor");
                    } else {
                        tracing::debug!("idle inhibitor released");
                    }
                }
            }
        }

        // Channel closed: release before exiting.
        if let Some(inhibit) = active.take() {
            let _ = release(&connection, inhibit).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inhibitor_worker_lifecycle_never_panics_without_backend() {
        let mut inhibitor = Inhibitor::start();
        inhibitor.set_active(true);
        inhibitor.set_active(false);
        inhibitor.set_active(true);
        // Give the worker a moment to process the messages.
        thread::sleep(Duration::from_millis(80));
        let started = std::time::Instant::now();
        inhibitor.shutdown();
        assert!(started.elapsed() < Duration::from_secs(5));
        // Second shutdown is a no-op.
        inhibitor.shutdown();
    }
}
