//! Optional track-change desktop notifications via
//! `org.freedesktop.Notifications` over existing `zbus`.
//!
//! No `notify-rust` or GTK dependency is used. When no session bus or
//! notification daemon is available the worker silently drains requests and
//! the player continues unaffected.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const DBUS_METHOD_TIMEOUT: Duration = Duration::from_millis(500);
const DBUS_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
const SHUTDOWN_WAIT_TIMEOUT: Duration = Duration::from_millis(500);

/// Application name passed to the notification daemon.
pub const APP_NAME: &str = "Lumina Player";
/// Desktop entry / icon identifier used for notifications.
pub const APP_ICON: &str = "lumina-player";
/// How long notifications stay visible (milliseconds).
pub const NOTIFICATION_TIMEOUT_MS: i32 = 3000;

/// Formatted desktop notification payload (pure data, unit-testable).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrackNotification {
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub icon: String,
    pub timeout_ms: i32,
    /// Optional local path to cached cover artwork (`image-path` hint).
    pub image_path: Option<String>,
}

/// Build the notification payload for a track change using the English
/// "Now playing" fallback.
pub fn format_track_notification(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
) -> TrackNotification {
    format_track_notification_with_fallback(title, artist, album, "Now playing", None)
}

/// Build the notification payload with a localized fallback body and an
/// optional local artwork path exposed through the `image-path` hint.
pub fn format_track_notification_with_fallback(
    title: &str,
    artist: Option<&str>,
    album: Option<&str>,
    now_playing_fallback: &str,
    image_path: Option<&str>,
) -> TrackNotification {
    let title = title.trim();
    let summary = if title.is_empty() {
        APP_NAME.to_string()
    } else {
        title.to_string()
    };
    let mut parts: Vec<&str> = Vec::new();
    if let Some(artist) = artist.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(artist);
    }
    if let Some(album) = album.map(str::trim).filter(|value| !value.is_empty()) {
        parts.push(album);
    }
    let fallback = now_playing_fallback.trim();
    let body = if parts.is_empty() {
        if fallback.is_empty() {
            "Now playing".to_string()
        } else {
            fallback.to_string()
        }
    } else {
        parts.join(" · ")
    };
    TrackNotification {
        app_name: APP_NAME.to_string(),
        summary,
        body,
        icon: APP_ICON.to_string(),
        timeout_ms: NOTIFICATION_TIMEOUT_MS,
        image_path: image_path
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
    }
}

/// D-Bus notification hints for a payload, including cached cover artwork.
pub fn notification_hints(
    notification: &TrackNotification,
) -> HashMap<String, zbus::Variant<'static>> {
    let mut hints = HashMap::new();
    if let Some(image_path) = &notification.image_path {
        hints.insert(
            "image-path".to_string(),
            zbus::Variant::from(image_path.clone()),
        );
    }
    hints
}

#[zbus::proxy(
    interface = "org.freedesktop.Notifications",
    default_service = "org.freedesktop.Notifications",
    default_path = "/org/freedesktop/Notifications"
)]
trait Notifications {
    #[allow(clippy::too_many_arguments)]
    fn notify(
        &self,
        app_name: &str,
        replaces_id: u32,
        app_icon: &str,
        summary: &str,
        body: &str,
        actions: &[&str],
        hints: HashMap<String, zbus::Variant<'static>>,
        expire_timeout: i32,
    ) -> zbus::Result<u32>;
}

/// Tracks the daemon's notification ID so subsequent track changes replace the
/// previous bubble instead of stacking.
#[derive(Debug, Default)]
struct ReplacementId(u32);

impl ReplacementId {
    fn current(&self) -> u32 {
        self.0
    }

    fn record_sent(&mut self, id: u32) {
        self.0 = id;
    }

    fn record_failed(&mut self) {
        self.0 = 0;
    }
}

/// Background desktop notification worker. Never fails at startup.
pub struct DesktopNotifier {
    tx: Option<UnboundedSender<TrackNotification>>,
    thread: Mutex<Option<JoinHandle<()>>>,
    done_rx: Mutex<Option<Receiver<()>>>,
}

impl DesktopNotifier {
    /// Spawn the notification worker thread.
    pub fn start() -> Self {
        let (tx, rx) = unbounded_channel::<TrackNotification>();
        let (done_tx, done_rx) = std::sync::mpsc::sync_channel::<()>(1);
        let thread = thread::Builder::new()
            .name("lumina-notify".into())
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

    /// Queue a notification (non-blocking; D-Bus happens off the UI thread).
    pub fn notify(&self, notification: TrackNotification) {
        if let Some(tx) = &self.tx {
            let _ = tx.send(notification);
        }
    }

    /// Stop the worker and wait briefly for it to exit, detaching it if a
    /// stuck D-Bus call outlives the shutdown deadline.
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
                    "desktop notification worker did not stop before timeout; detaching"
                );
            }
        }
    }
}

impl Drop for DesktopNotifier {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker(mut rx: UnboundedReceiver<TrackNotification>) {
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(runtime) => runtime,
        Err(err) => {
            tracing::debug!(%err, "desktop notification runtime unavailable");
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
                tracing::debug!(%err, "desktop notifications disabled: no D-Bus session bus");
                while rx.recv().await.is_some() {}
                return;
            }
            Err(_) => {
                tracing::debug!("desktop notifications disabled: D-Bus connection timed out");
                while rx.recv().await.is_some() {}
                return;
            }
        };
        let proxy = match NotificationsProxy::builder(&connection).build().await {
            Ok(proxy) => proxy,
            Err(err) => {
                tracing::debug!(%err, "desktop notifications proxy unavailable");
                while rx.recv().await.is_some() {}
                return;
            }
        };
        let mut replaces_id = ReplacementId::default();
        while let Some(notification) = rx.recv().await {
            let result = proxy
                .notify(
                    &notification.app_name,
                    replaces_id.current(),
                    &notification.icon,
                    &notification.summary,
                    &notification.body,
                    &[],
                    notification_hints(&notification),
                    notification.timeout_ms,
                )
                .await;
            match result {
                Ok(id) => {
                    replaces_id.record_sent(id);
                    tracing::debug!(id, summary = %notification.summary, "desktop notification sent");
                }
                Err(err) => {
                    replaces_id.record_failed();
                    tracing::debug!(%err, "desktop notification unavailable");
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn track_notification_payload_formats_title_and_metadata() {
        let payload = format_track_notification("  Movie  ", Some("Artist"), Some("Album"));
        assert_eq!(payload.app_name, "Lumina Player");
        assert_eq!(payload.summary, "Movie");
        assert_eq!(payload.body, "Artist · Album");
        assert_eq!(payload.icon, "lumina-player");
        assert_eq!(payload.timeout_ms, 3000);

        let only_artist = format_track_notification("Song", Some("Artist"), Some("  "));
        assert_eq!(only_artist.body, "Artist");

        let fallback = format_track_notification("   ", None, None);
        assert_eq!(fallback.summary, "Lumina Player");
        assert_eq!(fallback.body, "Now playing");
        assert_eq!(fallback.image_path, None);
    }

    #[test]
    fn localized_fallback_and_artwork_hint_are_preserved() {
        let payload = format_track_notification_with_fallback(
            "Song",
            None,
            None,
            "正在播放",
            Some("/tmp/cover.png"),
        );
        assert_eq!(payload.body, "正在播放");
        assert_eq!(payload.image_path.as_deref(), Some("/tmp/cover.png"));
        let hints = notification_hints(&payload);
        assert_eq!(hints.len(), 1);
        assert!(hints.contains_key("image-path"));
        let without_art =
            format_track_notification_with_fallback("Song", Some("Artist"), None, "正在播放", None);
        assert!(notification_hints(&without_art).is_empty());
    }

    #[test]
    fn replacement_id_tracks_daemon_ids_and_resets_after_failure() {
        let mut state = ReplacementId::default();
        assert_eq!(state.current(), 0);
        state.record_sent(42);
        assert_eq!(state.current(), 42);
        state.record_sent(7);
        assert_eq!(state.current(), 7);
        state.record_failed();
        assert_eq!(state.current(), 0);
    }

    #[test]
    fn notifier_lifecycle_is_graceful_without_desktop_daemon() {
        let mut notifier = DesktopNotifier::start();
        notifier.notify(format_track_notification("Song", None, None));
        thread::sleep(Duration::from_millis(50));
        notifier.shutdown();
        notifier.shutdown();
    }
}
