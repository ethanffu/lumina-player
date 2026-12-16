//! # lumina-platform
//!
//! OS integration layer for **Lumina Player**.
//!
//! Linux (implemented):
//! * MPRIS2 D-Bus media controls (`mpris`)
//! * Screen saver / idle inhibition while playing (`inhibit`)
//! * Single-instance Unix socket IPC (`ipc`)
//! * xdg-desktop-portal file dialogs (`dialog`)
//!
//! Windows (SMTC + `SetThreadExecutionState` + named pipe IPC) and macOS
//! (`MPNowPlayingInfoCenter` + `IOPMAssertion` + NSDistributedNotification)
//! implement the same [`PlatformBridge`] surface behind `#[cfg(target_os = ...)]`
//! without touching `lumina-core`, `lumina-backend-mpv` or `lumina-ui`.

pub mod dialog;
// --- Profiles & Workflow ---
pub mod power;

pub use dialog::pick_shader_files;
// --- Video Crop, Export & Danmaku ---
pub use dialog::pick_danmaku_file;
#[cfg(target_os = "linux")]
pub mod inhibit;
#[cfg(unix)]
pub mod ipc;
#[cfg(target_os = "linux")]
pub mod mpris;
#[cfg(target_os = "linux")]
pub mod window;

// --- Library Watch, Grid, Gestures & Tray ---
#[cfg(target_os = "linux")]
pub mod notify_desktop;
#[cfg(target_os = "linux")]
pub mod tray;
#[cfg(target_os = "linux")]
pub mod watcher;

use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender};
use lumina_core::{MediaSource, PlaybackStatus, PlayerSnapshot, Playlist, RepeatMode};

/// Commands delivered to the UI from desktop integrations (MPRIS2 media keys,
/// single-instance IPC, desktop actions).
#[derive(Debug, Clone, PartialEq)]
pub enum PlatformCommand {
    Play,
    Pause,
    TogglePlayPause,
    Stop,
    Next,
    Previous,
    SeekRelativeMicros(i64),
    SetPositionMicros(i64),
    /// Volume percentage `0.0..=150.0`.
    SetVolumePercent(f64),
    SetRate(f64),
    SetLoopStatus(LoopStatus),
    SetShuffle(bool),
    OpenUri(String),
    OpenPaths {
        paths: Vec<String>,
        enqueue: bool,
    },
    Raise,
    Quit,
    // --- Library Watch, Grid, Gestures & Tray ---
    /// A watched library folder changed on disk (debounced).
    LibraryFolderChanged(std::path::PathBuf),
    /// Toggle window visibility from the system tray (Show / Hide).
    ToggleWindow,
}

/// MPRIS-style loop status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoopStatus {
    None,
    Track,
    Playlist,
}

/// Errors surfaced by platform integrations.
#[derive(Debug, thiserror::Error)]
pub enum PlatformError {
    #[error("MPRIS2 error: {0}")]
    Mpris(String),
    #[error("D-Bus error: {0}")]
    Dbus(String),
    #[error("IPC error: {0}")]
    Ipc(String),
    #[error("{0}")]
    Other(String),
}

/// Converts a CLI/IPC path or URI string into a [`MediaSource`].
pub fn source_from_arg(raw: &str) -> MediaSource {
    let trimmed = raw.trim();
    // `file://` URIs (MPRIS OpenUri, file managers) map back to local paths
    // so sibling scanning, resume history and audio metadata work identically.
    if let Some(path) = trimmed.strip_prefix("file://") {
        let path = std::path::PathBuf::from(path);
        let normalized = std::fs::canonicalize(&path).unwrap_or(path);
        return MediaSource::LocalPath(normalized);
    }
    if trimmed.contains("://") {
        MediaSource::Uri(trimmed.to_string())
    } else {
        let path = std::path::PathBuf::from(trimmed);
        let normalized = std::fs::canonicalize(&path).unwrap_or(path);
        MediaSource::LocalPath(normalized)
    }
}

/// Combined Linux desktop integration handle used by the UI.
///
/// Owns the command channel feeding the UI, the optional MPRIS2 service and
/// the idle inhibitor. `update` is cheap to call on every UI pump: it only
/// touches D-Bus when the playback state actually changes.
pub struct PlatformBridge {
    commands: Receiver<PlatformCommand>,
    sender: Sender<PlatformCommand>,
    #[cfg(target_os = "linux")]
    mpris: Option<mpris::MprisService>,
    #[cfg(target_os = "linux")]
    inhibitor: Option<inhibit::Inhibitor>,
    #[cfg(target_os = "linux")]
    last_mpris: Option<mpris::MprisState>,
    #[cfg(target_os = "linux")]
    last_mpris_push: Option<Instant>,
    #[cfg(target_os = "linux")]
    inhibit_active: bool,
    // --- Library Watch, Grid, Gestures & Tray ---
    #[cfg(target_os = "linux")]
    library_watcher: Option<watcher::LibraryWatcher>,
    #[cfg(target_os = "linux")]
    tray: Option<tray::TrayService>,
    #[cfg(target_os = "linux")]
    notifier: Option<notify_desktop::DesktopNotifier>,
}

impl PlatformBridge {
    /// Start the platform integrations available on this OS. Never fails:
    /// missing D-Bus sessions simply disable MPRIS2 / idle inhibit with a
    /// debug log entry.
    pub fn start() -> Self {
        let (sender, commands) = crossbeam_channel::unbounded();
        #[cfg(target_os = "linux")]
        {
            let mpris = match mpris::MprisService::start(sender.clone()) {
                Ok(service) => Some(service),
                Err(err) => {
                    tracing::debug!(%err, "MPRIS2 service unavailable");
                    None
                }
            };
            let inhibitor = Some(inhibit::Inhibitor::start());
            let library_watcher = Some(watcher::LibraryWatcher::start(sender.clone()));
            let tray = Some(tray::TrayService::start(sender.clone()));
            let notifier = Some(notify_desktop::DesktopNotifier::start());
            Self {
                commands,
                sender,
                mpris,
                inhibitor,
                last_mpris: None,
                last_mpris_push: None,
                inhibit_active: false,
                library_watcher,
                tray,
                notifier,
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            Self { commands, sender }
        }
    }

    /// Receiver for platform-originated commands (MPRIS2, IPC injector).
    pub fn commands(&self) -> Receiver<PlatformCommand> {
        self.commands.clone()
    }

    /// Cloneable sender so other threads (e.g. the IPC listener) can inject
    /// commands such as [`PlatformCommand::OpenPaths`] into the UI loop.
    pub fn sender(&self) -> Sender<PlatformCommand> {
        self.sender.clone()
    }

    /// Push the current playback snapshot to OS integrations.
    pub fn update(
        &mut self,
        snapshot: &PlayerSnapshot,
        playlist: &Playlist,
        artist: Option<&str>,
        album: Option<&str>,
        art_url: Option<&str>,
    ) {
        #[cfg(target_os = "linux")]
        {
            let should_inhibit =
                snapshot.status == PlaybackStatus::Playing && snapshot.source.is_some();
            if should_inhibit != self.inhibit_active {
                self.inhibit_active = should_inhibit;
                if let Some(inhibitor) = &self.inhibitor {
                    inhibitor.set_active(should_inhibit);
                }
            }

            if let Some(mpris) = &self.mpris {
                let state = mpris::MprisState::from_snapshot_with_tags(
                    snapshot, playlist, artist, album, art_url,
                );
                let now = Instant::now();
                let significant = match &self.last_mpris {
                    Some(last) => !last.same_significant(&state),
                    None => true,
                };
                let periodic = self
                    .last_mpris_push
                    .map(|at| now.duration_since(at) >= Duration::from_millis(1000))
                    .unwrap_or(true);
                if significant || periodic {
                    mpris.update(state.clone());
                    self.last_mpris = Some(state);
                    self.last_mpris_push = Some(now);
                }
            }
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = (snapshot, playlist, artist, album, art_url);
        }
    }

    // --- Library Watch, Grid, Gestures & Tray ---
    /// Update the recursively watched library folders.
    pub fn watch_library_folders(&self, folders: Vec<std::path::PathBuf>) {
        #[cfg(target_os = "linux")]
        if let Some(watcher) = &self.library_watcher {
            watcher.set_folders(folders);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = folders;
    }

    /// Send a track-change desktop notification (no-op without a session bus).
    pub fn notify_track_change(&self, title: &str, artist: Option<&str>, album: Option<&str>) {
        #[cfg(target_os = "linux")]
        if let Some(notifier) = &self.notifier {
            notifier.notify(notify_desktop::format_track_notification(
                title, artist, album,
            ));
        }
        #[cfg(not(target_os = "linux"))]
        let _ = (title, artist, album);
    }

    /// Stop background integration threads and release D-Bus resources.
    pub fn shutdown(&mut self) {
        #[cfg(target_os = "linux")]
        {
            if let Some(inhibitor) = &mut self.inhibitor {
                inhibitor.shutdown();
            }
            if let Some(mpris) = &mut self.mpris {
                mpris.shutdown();
            }
            // --- Library Watch, Grid, Gestures & Tray ---
            if let Some(watcher) = &mut self.library_watcher {
                watcher.shutdown();
            }
            if let Some(tray) = &mut self.tray {
                tray.shutdown();
            }
            if let Some(notifier) = &mut self.notifier {
                notifier.shutdown();
            }
            self.inhibit_active = false;
        }
    }
}

impl Drop for PlatformBridge {
    fn drop(&mut self) {
        self.shutdown();
    }
}

/// Maps a `lumina-core` repeat mode to MPRIS loop status helpers used by
/// tests and the app-side command handler.
pub fn repeat_mode_for_loop_status(status: LoopStatus) -> RepeatMode {
    match status {
        LoopStatus::None => RepeatMode::Off,
        LoopStatus::Track => RepeatMode::RepeatOne,
        LoopStatus::Playlist => RepeatMode::RepeatAll,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn source_from_arg_handles_paths_and_uris() {
        let uri = source_from_arg("https://example.com/live.m3u8");
        assert_eq!(
            uri,
            MediaSource::Uri("https://example.com/live.m3u8".into())
        );
        let file_uri = source_from_arg("file:///tmp/some-nonexistent-file.mp4");
        assert_eq!(
            file_uri,
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/some-nonexistent-file.mp4"))
        );
        let local = source_from_arg("/tmp/some-nonexistent-file.mp4");
        assert_eq!(
            local,
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/some-nonexistent-file.mp4"))
        );
    }

    #[test]
    fn loop_status_mapping() {
        assert_eq!(
            repeat_mode_for_loop_status(LoopStatus::None),
            RepeatMode::Off
        );
        assert_eq!(
            repeat_mode_for_loop_status(LoopStatus::Track),
            RepeatMode::RepeatOne
        );
        assert_eq!(
            repeat_mode_for_loop_status(LoopStatus::Playlist),
            RepeatMode::RepeatAll
        );
    }
}
