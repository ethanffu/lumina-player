//! Post-playback system power actions (suspend and lock screen).
//!
//! Linux talks to logind on the **system** bus
//! (`org.freedesktop.login1.Manager.Suspend(false)` and
//! `org.freedesktop.login1.Session.Lock`) and tries the desktop
//! `org.freedesktop.ScreenSaver.Lock` session-bus service first for lock
//! screen. Windows delegates to the native `SetSuspendState` /
//! `LockWorkStation` implementation in [`crate::windows::power`]. Remaining
//! targets return a clean, non-fatal error so the UI can surface an OSD
//! message.

use crate::PlatformError;

/// Post-playback power action selected by the sleep timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PowerAction {
    Suspend,
    LockScreen,
}

impl PowerAction {
    /// Stable identifier used in debug logs and tests.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Suspend => "suspend",
            Self::LockScreen => "lock_screen",
        }
    }
}

/// Logind interactive flag used for suspend: `false` means non-interactive.
pub const LOGIN1_SUSPEND_INTERACTIVE: bool = false;

/// Suspend the machine via logind. Returns a clean non-fatal error if D-Bus or
/// logind is unavailable.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub async fn suspend() -> Result<(), PlatformError> {
    let connection = zbus::Connection::system().await.map_err(|err| {
        PlatformError::Dbus(format!("no D-Bus system bus available for suspend: {err}"))
    })?;
    suspend_with_connection(&connection).await
}

/// Lock the current desktop session. Tries `org.freedesktop.ScreenSaver.Lock`
/// on the session bus first and only connects to the system bus to try
/// `org.freedesktop.login1.Session.Lock` if that fails or is unavailable.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub async fn lock_screen() -> Result<(), PlatformError> {
    linux::lock_screen_lazy().await
}

/// Suspend the machine via Windows `SetSuspendState`.
#[cfg(target_os = "windows")]
pub async fn suspend() -> Result<(), PlatformError> {
    crate::windows::power::suspend().await
}

/// Lock the current session via Windows `LockWorkStation`.
#[cfg(target_os = "windows")]
pub async fn lock_screen() -> Result<(), PlatformError> {
    crate::windows::power::lock_screen().await
}

#[cfg(target_os = "macos")]
pub async fn suspend() -> Result<(), PlatformError> {
    crate::macos::power_native::suspend().await
}

#[cfg(target_os = "macos")]
pub async fn lock_screen() -> Result<(), PlatformError> {
    crate::macos::power_native::lock_screen().await
}

/// Suspend the machine (non-Linux/Windows stub returns a clean non-fatal error).
#[cfg(all(
    not(all(target_os = "linux", not(target_env = "ohos"))),
    not(target_os = "macos"),
    not(target_os = "windows")
))]
pub async fn suspend() -> Result<(), PlatformError> {
    Err(PlatformError::Other(format!(
        "{} is not supported on this platform",
        PowerAction::Suspend.as_str()
    )))
}

/// Lock the current session (non-Linux/Windows stub returns a clean non-fatal error).
#[cfg(all(
    not(all(target_os = "linux", not(target_env = "ohos"))),
    not(target_os = "macos"),
    not(target_os = "windows")
))]
pub async fn lock_screen() -> Result<(), PlatformError> {
    Err(PlatformError::Other(format!(
        "{} is not supported on this platform",
        PowerAction::LockScreen.as_str()
    )))
}

/// Blocking convenience wrapper for suspend.
pub fn suspend_blocking() -> Result<(), PlatformError> {
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    {
        block_on(suspend())
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::power::suspend_blocking()
    }
    #[cfg(target_os = "macos")]
    {
        crate::macos::power_native::suspend_blocking()
    }
    #[cfg(all(
        not(all(target_os = "linux", not(target_env = "ohos"))),
        not(target_os = "macos"),
        not(target_os = "windows")
    ))]
    {
        Err(PlatformError::Other(format!(
            "{} is not supported on this platform",
            PowerAction::Suspend.as_str()
        )))
    }
}

/// Blocking convenience wrapper for lock screen.
pub fn lock_screen_blocking() -> Result<(), PlatformError> {
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    {
        block_on(lock_screen())
    }
    #[cfg(target_os = "windows")]
    {
        crate::windows::power::lock_screen_blocking()
    }
    #[cfg(target_os = "macos")]
    {
        crate::macos::power_native::lock_screen_blocking()
    }
    #[cfg(all(
        not(all(target_os = "linux", not(target_env = "ohos"))),
        not(target_os = "macos"),
        not(target_os = "windows")
    ))]
    {
        Err(PlatformError::Other(format!(
            "{} is not supported on this platform",
            PowerAction::LockScreen.as_str()
        )))
    }
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn block_on<F>(future: F) -> Result<(), PlatformError>
where
    F: std::future::Future<Output = Result<(), PlatformError>>,
{
    let runtime = single_thread_runtime()?;
    runtime.block_on(future)
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn single_thread_runtime() -> Result<tokio::runtime::Runtime, PlatformError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| PlatformError::Other(format!("failed to start async runtime: {err}")))
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
mod linux {
    use super::*;

    #[zbus::proxy(
        interface = "org.freedesktop.login1.Manager",
        default_service = "org.freedesktop.login1",
        default_path = "/org/freedesktop/login1"
    )]
    trait Login1Manager {
        fn suspend(&self, interactive: bool) -> zbus::Result<()>;
        #[zbus(name = "GetSessionByPID")]
        fn get_session_by_pid(&self, pid: u32) -> zbus::Result<zbus::OwnedObjectPath>;
    }

    #[zbus::proxy(
        interface = "org.freedesktop.login1.Session",
        default_service = "org.freedesktop.login1",
        default_path = "/org/freedesktop/login1/session/auto"
    )]
    trait Login1Session {
        fn lock(&self) -> zbus::Result<()>;
    }

    #[zbus::proxy(
        interface = "org.freedesktop.ScreenSaver",
        default_service = "org.freedesktop.ScreenSaver",
        default_path = "/org/freedesktop/ScreenSaver"
    )]
    trait ScreenSaver {
        fn lock(&self) -> zbus::Result<()>;
    }

    pub(super) async fn suspend_with_connection(
        connection: &zbus::Connection,
    ) -> Result<(), PlatformError> {
        let manager = Login1ManagerProxy::builder(connection)
            .build()
            .await
            .map_err(|err| {
                PlatformError::Dbus(format!("login1 manager unavailable for suspend: {err}"))
            })?;
        manager
            .suspend(LOGIN1_SUSPEND_INTERACTIVE)
            .await
            .map_err(|err| PlatformError::Dbus(format!("system suspend failed: {err}")))
    }

    async fn lock_screen_via_session_bus(connection: &zbus::Connection) -> Result<(), String> {
        match ScreenSaverProxy::builder(connection).build().await {
            Ok(saver) => saver
                .lock()
                .await
                .map_err(|err| format!("org.freedesktop.ScreenSaver.Lock: {err}")),
            Err(err) => Err(format!("org.freedesktop.ScreenSaver unavailable: {err}")),
        }
    }

    async fn lock_screen_via_system_bus(
        connection: &zbus::Connection,
        last_error: &str,
    ) -> Result<(), PlatformError> {
        let session_path = match Login1ManagerProxy::builder(connection).build().await {
            Ok(manager) => match manager.get_session_by_pid(std::process::id()).await {
                Ok(path) => Some(path),
                Err(err) => {
                    tracing::debug!(%err, "logind GetSessionByPID failed; trying session/auto");
                    None
                }
            },
            Err(err) => {
                tracing::debug!(%err, "logind manager unavailable for lock screen");
                None
            }
        };

        let mut builder = Login1SessionProxy::builder(connection);
        if let Some(path) = session_path {
            builder = builder.path(path);
        }
        let session = builder.build().await.map_err(|err| {
            PlatformError::Dbus(format!("lock screen failed ({last_error}): {err}"))
        })?;
        session.lock().await.map_err(|err| {
            PlatformError::Dbus(format!(
                "org.freedesktop.login1.Session.Lock failed: {err}; {last_error}"
            ))
        })
    }

    pub(super) async fn lock_screen_lazy() -> Result<(), PlatformError> {
        lock_screen_with_lazy_buses(
            || async {
                zbus::Connection::session().await.map_err(|err| {
                    tracing::debug!(%err, "no D-Bus session bus available for lock screen");
                    format!("no D-Bus session bus available: {err}")
                })
            },
            |connection| async move { lock_screen_via_session_bus(&connection).await },
            || async {
                zbus::Connection::system()
                    .await
                    .map_err(|err| err.to_string())
            },
            |connection, last_error| async move {
                lock_screen_via_system_bus(&connection, &last_error).await
            },
        )
        .await
    }

    /// Tries the session-bus lock first and invokes `connect_system` only
    /// after that fails, so a successful ScreenSaver lock never touches the
    /// system bus.
    pub(super) async fn lock_screen_with_lazy_buses<
        Session,
        System,
        ConnectSession,
        ConnectSessionFuture,
        LockSession,
        LockSessionFuture,
        ConnectSystem,
        ConnectSystemFuture,
        LockSystem,
        LockSystemFuture,
    >(
        connect_session: ConnectSession,
        lock_session: LockSession,
        connect_system: ConnectSystem,
        lock_system: LockSystem,
    ) -> Result<(), PlatformError>
    where
        ConnectSession: FnOnce() -> ConnectSessionFuture,
        ConnectSessionFuture: std::future::Future<Output = Result<Session, String>>,
        LockSession: FnOnce(Session) -> LockSessionFuture,
        LockSessionFuture: std::future::Future<Output = Result<(), String>>,
        ConnectSystem: FnOnce() -> ConnectSystemFuture,
        ConnectSystemFuture: std::future::Future<Output = Result<System, String>>,
        LockSystem: FnOnce(System, String) -> LockSystemFuture,
        LockSystemFuture: std::future::Future<Output = Result<(), PlatformError>>,
    {
        let last_error = match connect_session().await {
            Ok(session) => match lock_session(session).await {
                Ok(()) => return Ok(()),
                Err(err) => err,
            },
            Err(err) => err,
        };
        let system = connect_system().await.map_err(|err| {
            PlatformError::Dbus(format!(
                "{last_error}; no D-Bus system bus available for lock screen: {err}"
            ))
        })?;
        lock_system(system, last_error).await
    }

    #[cfg(test)]
    pub(super) async fn connect_bus_address(
        address: &str,
    ) -> Result<zbus::Connection, PlatformError> {
        zbus::connection::Builder::address(address)
            .build()
            .await
            .map_err(|err| PlatformError::Dbus(format!("failed to connect to bus: {err}")))
    }
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
use linux::suspend_with_connection;

#[cfg(test)]
mod tests {
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    use super::linux::{connect_bus_address, lock_screen_with_lazy_buses};
    use super::*;

    #[test]
    fn power_action_labels_and_suspend_flag() {
        assert_eq!(PowerAction::Suspend.as_str(), "suspend");
        assert_eq!(PowerAction::LockScreen.as_str(), "lock_screen");
        assert!(!std::hint::black_box(LOGIN1_SUSPEND_INTERACTIVE));
    }

    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    fn unreachable_bus_address(label: &str) -> String {
        let unique = format!(
            "/tmp/lumina-power-test-{label}-{}-{}.sock",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|duration| duration.as_nanos())
                .unwrap_or(0)
        );
        format!("unix:path={unique}")
    }

    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    #[test]
    fn unreachable_bus_returns_clean_non_fatal_error() {
        let runtime = single_thread_runtime().expect("tokio runtime");
        let result = runtime.block_on(connect_bus_address(&unreachable_bus_address("connect")));
        let err = result.expect_err("missing bus socket must fail cleanly");
        let message = err.to_string();
        assert!(matches!(err, PlatformError::Dbus(_)));
        assert!(!message.trim().is_empty());
    }

    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    #[test]
    fn lock_screen_success_does_not_connect_system_bus() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let runtime = single_thread_runtime().expect("tokio runtime");
        let system_connects = Arc::new(AtomicUsize::new(0));
        let system_locks = Arc::new(AtomicUsize::new(0));
        let connects = Arc::clone(&system_connects);
        let locks = Arc::clone(&system_locks);
        let result = runtime.block_on(lock_screen_with_lazy_buses(
            || async { Ok::<(), String>(()) },
            |()| async { Ok::<(), String>(()) },
            || {
                connects.fetch_add(1, Ordering::SeqCst);
                async { Ok::<(), String>(()) }
            },
            |(), _last_error| {
                locks.fetch_add(1, Ordering::SeqCst);
                async { Ok::<(), PlatformError>(()) }
            },
        ));
        assert!(result.is_ok());
        assert_eq!(system_connects.load(Ordering::SeqCst), 0);
        assert_eq!(system_locks.load(Ordering::SeqCst), 0);
    }

    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    #[test]
    fn lock_screen_falls_back_to_lazy_system_bus_after_session_failure() {
        use std::sync::{
            Arc,
            atomic::{AtomicUsize, Ordering},
        };

        let runtime = single_thread_runtime().expect("tokio runtime");
        let system_connects = Arc::new(AtomicUsize::new(0));
        let system_locks = Arc::new(AtomicUsize::new(0));
        let connects = Arc::clone(&system_connects);
        let locks = Arc::clone(&system_locks);
        let result = runtime.block_on(lock_screen_with_lazy_buses(
            || async { Ok::<&str, String>("session-bus") },
            |_| async { Err::<(), String>("ScreenSaver.Lock denied".into()) },
            || {
                connects.fetch_add(1, Ordering::SeqCst);
                async { Ok::<&str, String>("system-bus") }
            },
            |_, last_error| {
                locks.fetch_add(1, Ordering::SeqCst);
                async move {
                    assert!(last_error.contains("ScreenSaver.Lock denied"));
                    Ok::<(), PlatformError>(())
                }
            },
        ));
        assert!(result.is_ok());
        assert_eq!(system_connects.load(Ordering::SeqCst), 1);
        assert_eq!(system_locks.load(Ordering::SeqCst), 1);

        // An unavailable session bus also falls back lazily and reports both failures.
        let result = runtime.block_on(lock_screen_with_lazy_buses(
            || async { Err::<(), String>("no session bus".into()) },
            |()| async { Ok::<(), String>(()) },
            || async { Err::<(), String>("no system bus".into()) },
            |(), _| async { Err::<(), PlatformError>(PlatformError::Dbus("unexpected".into())) },
        ));
        let error = result.expect_err("both buses unavailable").to_string();
        assert!(error.contains("no session bus"));
        assert!(error.contains("no system bus"));
    }

    #[test]
    fn non_linux_stubs_or_errors_are_clean_strings() {
        // Only inspect error formatting; never invoke a real suspend/lock in tests.
        let err = PlatformError::Dbus("backend unavailable".into());
        assert!(err.to_string().contains("backend unavailable"));
    }
}
