//! Post-playback system power actions (suspend and lock screen).
//!
//! Linux talks to logind on the **system** bus
//! (`org.freedesktop.login1.Manager.Suspend(false)` and
//! `org.freedesktop.login1.Session.Lock`) and tries the desktop
//! `org.freedesktop.ScreenSaver.Lock` session-bus service first for lock
//! screen. Non-Linux targets return a clean, non-fatal error so the UI can
//! surface an OSD message.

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
#[cfg(target_os = "linux")]
pub async fn suspend() -> Result<(), PlatformError> {
    let connection = zbus::Connection::system().await.map_err(|err| {
        PlatformError::Dbus(format!("no D-Bus system bus available for suspend: {err}"))
    })?;
    suspend_with_connection(&connection).await
}

/// Lock the current desktop session. Tries `org.freedesktop.ScreenSaver.Lock`
/// on the session bus first and then `org.freedesktop.login1.Session.Lock` on
/// the system bus.
#[cfg(target_os = "linux")]
pub async fn lock_screen() -> Result<(), PlatformError> {
    let (session_connection, session_error) = match zbus::Connection::session().await {
        Ok(connection) => (Some(connection), None),
        Err(err) => {
            tracing::debug!(%err, "no D-Bus session bus available for lock screen");
            (None, Some(format!("no D-Bus session bus available: {err}")))
        }
    };
    let system_connection = zbus::Connection::system().await.map_err(|err| {
        let session_note = session_error
            .as_deref()
            .map(|note| format!("{note}; "))
            .unwrap_or_default();
        PlatformError::Dbus(format!(
            "{session_note}no D-Bus system bus available for lock screen: {err}"
        ))
    })?;
    lock_screen_with_connections(session_connection.as_ref(), &system_connection).await
}

/// Suspend the machine (non-Linux stub returns a clean non-fatal error).
#[cfg(not(target_os = "linux"))]
pub async fn suspend() -> Result<(), PlatformError> {
    Err(PlatformError::Other(format!(
        "{} is not supported on this platform",
        PowerAction::Suspend.as_str()
    )))
}

/// Lock the current session (non-Linux stub returns a clean non-fatal error).
#[cfg(not(target_os = "linux"))]
pub async fn lock_screen() -> Result<(), PlatformError> {
    Err(PlatformError::Other(format!(
        "{} is not supported on this platform",
        PowerAction::LockScreen.as_str()
    )))
}

/// Blocking convenience wrapper for suspend.
pub fn suspend_blocking() -> Result<(), PlatformError> {
    #[cfg(target_os = "linux")]
    {
        block_on(suspend())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(PlatformError::Other(format!(
            "{} is not supported on this platform",
            PowerAction::Suspend.as_str()
        )))
    }
}

/// Blocking convenience wrapper for lock screen.
pub fn lock_screen_blocking() -> Result<(), PlatformError> {
    #[cfg(target_os = "linux")]
    {
        block_on(lock_screen())
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err(PlatformError::Other(format!(
            "{} is not supported on this platform",
            PowerAction::LockScreen.as_str()
        )))
    }
}

#[cfg(target_os = "linux")]
fn block_on<F>(future: F) -> Result<(), PlatformError>
where
    F: std::future::Future<Output = Result<(), PlatformError>>,
{
    let runtime = single_thread_runtime()?;
    runtime.block_on(future)
}

#[cfg(target_os = "linux")]
fn single_thread_runtime() -> Result<tokio::runtime::Runtime, PlatformError> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|err| PlatformError::Other(format!("failed to start async runtime: {err}")))
}

#[cfg(target_os = "linux")]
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

    /// Lock using separate session/system bus connections. `session` is only
    /// used for the desktop ScreenSaver service; logind always runs over the
    /// system bus.
    pub(super) async fn lock_screen_with_connections(
        session: Option<&zbus::Connection>,
        system: &zbus::Connection,
    ) -> Result<(), PlatformError> {
        let last_error = match session {
            Some(connection) => match lock_screen_via_session_bus(connection).await {
                Ok(()) => return Ok(()),
                Err(err) => err,
            },
            None => "no D-Bus session bus available".to_string(),
        };
        lock_screen_via_system_bus(system, &last_error).await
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

#[cfg(target_os = "linux")]
use linux::{lock_screen_with_connections, suspend_with_connection};

#[cfg(test)]
mod tests {
    #[cfg(target_os = "linux")]
    use super::linux::connect_bus_address;
    use super::*;

    #[test]
    fn power_action_labels_and_suspend_flag() {
        assert_eq!(PowerAction::Suspend.as_str(), "suspend");
        assert_eq!(PowerAction::LockScreen.as_str(), "lock_screen");
        assert!(!std::hint::black_box(LOGIN1_SUSPEND_INTERACTIVE));
    }

    #[cfg(target_os = "linux")]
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

    #[cfg(target_os = "linux")]
    #[test]
    fn unreachable_bus_returns_clean_non_fatal_error() {
        let runtime = single_thread_runtime().expect("tokio runtime");
        let result = runtime.block_on(connect_bus_address(&unreachable_bus_address("connect")));
        let err = result.expect_err("missing bus socket must fail cleanly");
        let message = err.to_string();
        assert!(matches!(err, PlatformError::Dbus(_)));
        assert!(!message.trim().is_empty());
    }

    #[test]
    fn non_linux_stubs_or_errors_are_clean_strings() {
        // Only inspect error formatting; never invoke a real suspend/lock in tests.
        let err = PlatformError::Dbus("backend unavailable".into());
        assert!(err.to_string().contains("backend unavailable"));
    }
}
