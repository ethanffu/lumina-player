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
//! Windows (SMTC + `SetThreadExecutionState` + named pipe IPC, tray,
//! notifications, library watching, power actions and always-on-top) and macOS
//! (`MPNowPlayingInfoCenter` + `IOPMAssertion` + NSDistributedNotification)
//! implement the same [`PlatformBridge`] surface behind `#[cfg(target_os = ...)]`
//! without touching `lumina-core`, `lumina-backend-mpv` or `lumina-ui`.

pub mod dialog;
pub use dialog::DialogLabels;
// --- Profiles & Workflow ---
pub mod power;

pub use dialog::pick_shader_files;
// --- Video Crop, Export & Danmaku ---
pub use dialog::pick_danmaku_file;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod inhibit;
pub mod ipc;
#[cfg(any(target_os = "macos", test))]
pub mod macos;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod mpris;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod niri;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod window;
#[cfg(target_os = "windows")]
pub mod windows;

/// Shared always-on-top facade used by the UI.
///
/// Linux desktop delegates to the EWMH/X11 implementation in [`window`];
/// Wayland windows are reported as compositor-managed. Windows and macOS use
/// their native window handles; remaining targets compile with an
/// [`AlwaysOnTopOutcome::Unsupported`] stub.
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub use window::{AlwaysOnTopOutcome, set_always_on_top};

/// Result of attempting to toggle always-on-top for a window.
#[cfg(not(all(target_os = "linux", not(target_env = "ohos"))))]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlwaysOnTopOutcome {
    /// The windowing system accepted the state change (`true` = pinned on top).
    Applied(bool),
    /// Wayland windows are managed by the compositor; use `show_window_menu`.
    WaylandCompositorManaged,
    /// The windowing system or connection could not apply the request.
    Unsupported(String),
}

/// Request always-on-top (`enabled = true`) or normal stacking for `window`.
///
/// Targets without a native implementation report [`AlwaysOnTopOutcome::Unsupported`].
#[cfg(all(
    not(all(target_os = "linux", not(target_env = "ohos"))),
    not(target_os = "macos"),
    not(target_os = "windows")
))]
pub fn set_always_on_top<W>(_window: &W, _enabled: bool) -> AlwaysOnTopOutcome {
    AlwaysOnTopOutcome::Unsupported("always-on-top is not supported on this platform".to_string())
}

/// Request always-on-top (`enabled = true`) or normal stacking for `window`.
///
/// Windows toggles `WS_EX_TOPMOST` through the native adapter using the
/// window's raw `HWND`.
#[cfg(target_os = "windows")]
pub fn set_always_on_top<
    W: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle,
>(
    window: &W,
    enabled: bool,
) -> AlwaysOnTopOutcome {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};

    let handle = match window.window_handle() {
        Ok(handle) => handle,
        Err(err) => {
            return AlwaysOnTopOutcome::Unsupported(format!("window handle unavailable: {err}"));
        }
    };
    match handle.as_raw() {
        RawWindowHandle::Win32(handle) => {
            windows::always_on_top::set_always_on_top_hwnd(handle.hwnd.get(), enabled)
        }
        other => AlwaysOnTopOutcome::Unsupported(format!(
            "always-on-top is not supported on this windowing system ({other:?})"
        )),
    }
}

/// Request always-on-top (`enabled = true`) or normal stacking for `window`.
///
/// macOS applies `NSWindow.level` through the native adapter.
#[cfg(target_os = "macos")]
pub fn set_always_on_top<
    W: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle,
>(
    window: &W,
    enabled: bool,
) -> AlwaysOnTopOutcome {
    macos::always_on_top_native::set_always_on_top(window, enabled)
}

// --- Library Watch, Grid, Gestures & Tray ---
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod notify_desktop;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod tray;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod watcher;

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
use std::time::Duration;
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
use std::time::Instant;

use crossbeam_channel::{Receiver, Sender};
#[cfg(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "macos"
))]
use lumina_core::PlaybackStatus;
use lumina_core::{MediaSource, PlayerSnapshot, Playlist, RepeatMode};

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
    /// Legacy untracked track-relative seek in microseconds.
    SetPositionMicros(i64),
    /// Track-relative seek in microseconds that only applies while `track_id`
    /// still matches the active snapshot's track identity.
    SetPositionForTrackMicros {
        track_id: u64,
        position_micros: i64,
    },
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

use lumina_core::playlist::{
    has_uri_scheme, local_file_uri_path, percent_decode_path, strip_file_scheme,
};

/// Converts a CLI/IPC path or URI string into a [`MediaSource`].
///
/// Local paths preserve their exact bytes, including leading/trailing spaces.
/// Only strings with a valid `scheme://` prefix are treated as URIs. Local
/// `file:///...` and `file://localhost/...` URIs decode to local paths; on
/// Windows `file:///C:/...` and `file://localhost/C:/...` map to drive-letter
/// paths and `file:////server/share/...` maps to a UNC path. Remote
/// `file://host/...` URIs are reported as unsupported and kept as URIs instead
/// of being misread as relative local paths.
pub fn source_from_arg(raw: &str) -> MediaSource {
    // `file://` URIs (MPRIS OpenUri, file managers) map back to local paths
    // so sibling scanning, resume history and audio metadata work identically.
    if let Some(rest) = strip_file_scheme(raw) {
        if let Some(local_path) = local_file_uri_path(rest) {
            let path = std::path::PathBuf::from(percent_decode_path(local_path));
            let normalized = std::fs::canonicalize(&path).unwrap_or(path);
            return MediaSource::LocalPath(normalized);
        }
        tracing::warn!(uri = raw, "unsupported non-local file URI");
        return MediaSource::Uri(raw.to_string());
    }
    if has_uri_scheme(raw) {
        MediaSource::Uri(raw.to_string())
    } else {
        let path = std::path::PathBuf::from(raw);
        let normalized = std::fs::canonicalize(&path).unwrap_or(path);
        MediaSource::LocalPath(normalized)
    }
}

/// Stable identity for a track, including its CUE playback range.
///
/// Shared by MPRIS track IDs and UI command consumption so a queued seek
/// cannot apply to a different track with the same source and title.
pub fn track_identity(
    source: Option<&MediaSource>,
    title: &str,
    track_range_start: Option<f64>,
    track_range_end: Option<f64>,
) -> u64 {
    let mut hasher = DefaultHasher::new();
    source
        .map(MediaSource::storage_uri)
        .unwrap_or_default()
        .hash(&mut hasher);
    title.hash(&mut hasher);
    track_range_start.map(f64::to_bits).hash(&mut hasher);
    track_range_end.map(f64::to_bits).hash(&mut hasher);
    hasher.finish()
}

/// Track identity token for a player snapshot.
pub fn snapshot_track_identity(snapshot: &PlayerSnapshot) -> u64 {
    track_identity(
        snapshot.source.as_ref(),
        &snapshot.title,
        snapshot.track_range_start,
        snapshot.track_range_end,
    )
}

/// Resolve a track-scoped relative seek in microseconds against the current
/// snapshot, returning `None` when playback has moved to another track.
pub fn track_position_relative_secs(
    snapshot: &PlayerSnapshot,
    track_id: u64,
    position_micros: i64,
) -> Option<f64> {
    (snapshot_track_identity(snapshot) == track_id).then_some(position_micros as f64 / 1_000_000.0)
}

/// Localized labels for the system tray menu, dynamic actions and tooltip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLabels {
    pub show: String,
    pub hide: String,
    pub play: String,
    pub pause: String,
    pub next: String,
    pub previous: String,
    pub quit: String,
    pub tooltip_title: String,
    pub tooltip_description: String,
}

impl Default for TrayLabels {
    fn default() -> Self {
        Self {
            show: "Show".to_string(),
            hide: "Hide".to_string(),
            play: "Play".to_string(),
            pause: "Pause".to_string(),
            next: "Next".to_string(),
            previous: "Previous".to_string(),
            quit: "Quit".to_string(),
            tooltip_title: "Lumina Player".to_string(),
            tooltip_description: "Media player".to_string(),
        }
    }
}

/// Per-update tray presentation pushed from the UI: window visibility and the
/// active locale's dynamic labels.
#[derive(Debug, Clone, Copy)]
pub struct TrayUpdate<'a> {
    pub window_visible: bool,
    pub labels: &'a TrayLabels,
}

fn uri_without_query_or_fragment(uri: &str) -> &str {
    let end = uri.find(['?', '#']).unwrap_or(uri.len());
    &uri[..end]
}

/// Whether the active snapshot (or current playlist entry) represents video
/// media. Used to select the Windows SMTC display media type without touching
/// the platform-agnostic snapshot contract.
pub fn is_video_media(snapshot: &PlayerSnapshot, playlist: &Playlist) -> bool {
    if let Some(metadata) = snapshot.metadata.as_ref() {
        return metadata.has_video;
    }
    if snapshot.has_video {
        return true;
    }
    let source = snapshot
        .source
        .as_ref()
        .or_else(|| playlist.current().map(|item| &item.source));
    source.is_some_and(|source| match source {
        MediaSource::LocalPath(path) => {
            lumina_core::classify_media_path(path) == Some(lumina_core::MediaKind::Video)
        }
        MediaSource::Uri(uri) => {
            lumina_core::classify_media_path(std::path::Path::new(uri_without_query_or_fragment(
                uri,
            ))) == Some(lumina_core::MediaKind::Video)
        }
        MediaSource::FileDescriptor { .. } => false,
    })
}

/// Combined Linux desktop integration handle used by the UI.
///
/// Owns the command channel feeding the UI, the optional MPRIS2 service and
/// the idle inhibitor. `update` is cheap to call on every UI pump: it only
/// touches D-Bus when the playback state actually changes.
pub struct PlatformBridge {
    commands: Receiver<PlatformCommand>,
    sender: Sender<PlatformCommand>,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    mpris: Option<mpris::MprisService>,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    inhibitor: Option<inhibit::Inhibitor>,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    last_mpris: Option<mpris::MprisState>,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    last_mpris_push: Option<Instant>,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    inhibit_active: bool,
    // --- Library Watch, Grid, Gestures & Tray ---
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    library_watcher: Option<watcher::LibraryWatcher>,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    tray: Option<tray::TrayService>,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    last_tray: Option<tray::TrayState>,
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    notifier: Option<notify_desktop::DesktopNotifier>,
    #[cfg(target_os = "windows")]
    inhibitor: Option<windows::inhibit::Inhibitor>,
    #[cfg(target_os = "windows")]
    inhibit_active: bool,
    #[cfg(target_os = "windows")]
    library_watcher: Option<windows::watcher::LibraryWatcher>,
    #[cfg(target_os = "windows")]
    tray: Option<windows::tray::TrayService>,
    #[cfg(target_os = "windows")]
    last_tray: Option<windows::tray::TrayState>,
    #[cfg(target_os = "windows")]
    notifier: Option<windows::notify::DesktopNotifier>,
    #[cfg(target_os = "windows")]
    smtc: Option<windows::smtc::SmtcService>,
    #[cfg(target_os = "macos")]
    macos_native: macos::now_playing_native::NowPlayingBridge,
    #[cfg(target_os = "macos")]
    macos_idle: macos::idle_inhibit_native::IdleInhibitAdapter,
    #[cfg(target_os = "macos")]
    macos_epoch: Instant,
}

impl PlatformBridge {
    /// Start the platform integrations available on this OS. Never fails:
    /// missing D-Bus sessions simply disable MPRIS2 / idle inhibit with a
    /// debug log entry.
    pub fn start() -> Self {
        let (sender, commands) = crossbeam_channel::unbounded();
        Self::start_with_channel(sender, commands)
    }

    /// Start the platform integrations on an existing command channel. This
    /// lets callers bind IPC handlers before initialization and buffer any
    /// commands until the UI starts consuming them.
    pub fn start_with_channel(
        sender: Sender<PlatformCommand>,
        commands: Receiver<PlatformCommand>,
    ) -> Self {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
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
                last_tray: None,
                notifier,
            }
        }
        #[cfg(target_os = "macos")]
        {
            let macos_native = macos::now_playing_native::NowPlayingBridge::start(sender.clone());
            let macos_idle = macos::idle_inhibit_native::IdleInhibitAdapter::new();
            Self {
                commands,
                sender,
                macos_native,
                macos_idle,
                macos_epoch: Instant::now(),
            }
        }
        #[cfg(target_os = "windows")]
        {
            let inhibitor = Some(windows::inhibit::Inhibitor::start());
            let library_watcher = Some(windows::watcher::LibraryWatcher::start(sender.clone()));
            let tray = Some(windows::tray::TrayService::start(sender.clone()));
            let notifier = Some(windows::notify::DesktopNotifier::start_with_commands(
                sender.clone(),
            ));
            Self {
                commands,
                sender,
                inhibitor,
                inhibit_active: false,
                library_watcher,
                tray,
                last_tray: None,
                notifier,
                smtc: None,
            }
        }
        #[cfg(all(
            not(all(target_os = "linux", not(target_env = "ohos"))),
            not(target_os = "macos"),
            not(target_os = "windows")
        ))]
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

    /// Attach the window-backed SMTC session once the UI window exists.
    ///
    /// Windows creates the session on the first call; subsequent calls are
    /// no-ops. Must be called on the UI thread so COM/WinRT calls share the
    /// same apartment as [`Self::update`] and [`Self::shutdown`].
    #[cfg(target_os = "windows")]
    pub fn attach_window<W: raw_window_handle::HasWindowHandle>(&mut self, window: &W) {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};

        if self.smtc.is_some() {
            return;
        }
        let hwnd = match window.window_handle() {
            Ok(handle) => match handle.as_raw() {
                RawWindowHandle::Win32(handle) => handle.hwnd.get(),
                other => {
                    tracing::debug!(
                        handle = ?other,
                        "SMTC requires a Win32 window handle"
                    );
                    return;
                }
            },
            Err(err) => {
                tracing::debug!(%err, "SMTC window handle unavailable");
                return;
            }
        };
        match windows::smtc::SmtcService::start(hwnd, self.sender.clone()) {
            Ok(service) => self.smtc = Some(service),
            Err(err) => tracing::debug!(%err, "SMTC service unavailable"),
        }
    }

    /// Push the current playback snapshot to OS integrations.
    pub fn update(
        &mut self,
        snapshot: &PlayerSnapshot,
        playlist: &Playlist,
        artist: Option<&str>,
        album: Option<&str>,
        art_url: Option<&str>,
        tray: &TrayUpdate<'_>,
    ) {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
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
                let elapsed_secs = self
                    .last_mpris_push
                    .map(|at| now.duration_since(at).as_secs_f64())
                    .unwrap_or(0.0);
                let seeked = self
                    .last_mpris
                    .as_ref()
                    .is_some_and(|last| mpris::is_seek_jump(last, &state, elapsed_secs));
                let periodic = self
                    .last_mpris_push
                    .map(|at| now.duration_since(at) >= Duration::from_millis(1000))
                    .unwrap_or(true);
                if significant || periodic {
                    mpris.update_with_seek(state.clone(), seeked);
                    self.last_mpris = Some(state);
                    self.last_mpris_push = Some(now);
                }
            }

            if let Some(tray_service) = &self.tray {
                let metadata =
                    tray::TrayDisplayMetadata::from_parts(&snapshot.title, artist, album);
                let (tooltip_title, tooltip_description) = metadata.tooltip_fields(tray.labels);
                let next_tray = tray::TrayState {
                    visible: tray.window_visible,
                    playing: snapshot.status == PlaybackStatus::Playing,
                    tooltip_title,
                    tooltip_description,
                    labels: tray.labels.clone(),
                };
                if self.last_tray.as_ref() != Some(&next_tray) {
                    tray_service.update(next_tray.clone());
                    self.last_tray = Some(next_tray);
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            use crate::macos::now_playing::NowPlayingState;
            use crate::macos::now_playing::PlaybackState;
            let _ = playlist;
            let playback_state = match snapshot.status {
                PlaybackStatus::Playing => PlaybackState::Playing,
                PlaybackStatus::Paused => PlaybackState::Paused,
                PlaybackStatus::Loading => PlaybackState::Loading,
                PlaybackStatus::Stopped => PlaybackState::Stopped,
                PlaybackStatus::Idle => PlaybackState::Idle,
            };
            let metadata = snapshot.metadata.as_ref();
            let state = NowPlayingState::normalized(
                playback_state,
                snapshot_track_identity(snapshot),
                &snapshot.title,
                metadata.and_then(|meta| meta.artist.as_deref()).or(artist),
                metadata.and_then(|meta| meta.album.as_deref()).or(album),
                snapshot.display_duration(),
                snapshot.display_position(),
                snapshot.speed,
            );
            let now_ms = self
                .macos_epoch
                .elapsed()
                .as_millis()
                .min(u128::from(u64::MAX)) as u64;
            let artwork_path = macos::now_playing_native::artwork_path_for_url(art_url);
            self.macos_native
                .update(&state, artwork_path.as_deref(), now_ms);
            let idle_input = macos::idle_inhibit_native::input_for_snapshot(
                snapshot.status,
                snapshot.source.is_some(),
                true,
            );
            self.macos_idle.apply(idle_input);
            macos::menu_bar_native::update_from_shared(
                tray.window_visible,
                snapshot.status == PlaybackStatus::Playing,
                &snapshot.title,
                metadata.and_then(|meta| meta.artist.as_deref()).or(artist),
                metadata.and_then(|meta| meta.album.as_deref()).or(album),
                tray.labels,
            );
        }
        #[cfg(target_os = "windows")]
        {
            let should_inhibit = snapshot.status == lumina_core::PlaybackStatus::Playing
                && snapshot.source.is_some();
            if should_inhibit != self.inhibit_active {
                self.inhibit_active = should_inhibit;
                if let Some(inhibitor) = &self.inhibitor {
                    inhibitor.set_active(should_inhibit);
                }
            }

            // Forward media kind so video drives the Video display properties,
            // and the shared cover-art `art_url` so SMTC updates the thumbnail.
            let media_type = if is_video_media(snapshot, playlist) {
                windows::smtc::SmtcMediaType::Video
            } else {
                windows::smtc::SmtcMediaType::Music
            };
            if let Some(tray_service) = &self.tray {
                let next_tray = windows::tray::TrayState::from_shared(
                    tray.window_visible,
                    snapshot.status == lumina_core::PlaybackStatus::Playing,
                    &snapshot.title,
                    artist,
                    album,
                    tray.labels,
                );
                if self.last_tray.as_ref() != Some(&next_tray) {
                    tray_service.update(next_tray.clone());
                    self.last_tray = Some(next_tray);
                }
            }

            if let Some(smtc) = &self.smtc {
                let metadata = snapshot.metadata.as_ref();
                let artist = metadata.and_then(|meta| meta.artist.as_deref()).or(artist);
                let album = metadata.and_then(|meta| meta.album.as_deref()).or(album);
                smtc.update_with_media_type_and_artwork(
                    &windows::smtc::SmtcState {
                        title: snapshot.title.clone(),
                        artist: artist.map(str::to_string),
                        album: album.map(str::to_string),
                        playback_status: windows::smtc::SmtcPlaybackStatus::from(snapshot.status),
                        position_secs: snapshot.display_position(),
                        duration_secs: snapshot.display_duration(),
                        rate: snapshot.speed,
                    },
                    media_type,
                    art_url,
                );
            }
        }
        #[cfg(all(
            not(all(target_os = "linux", not(target_env = "ohos"))),
            not(target_os = "macos"),
            not(target_os = "windows")
        ))]
        {
            let _ = (snapshot, playlist, artist, album, art_url, tray);
        }
    }

    // --- Library Watch, Grid, Gestures & Tray ---
    /// Update the recursively watched library folders.
    pub fn watch_library_folders(&self, folders: Vec<std::path::PathBuf>) {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if let Some(watcher) = &self.library_watcher {
            watcher.set_folders(folders);
        }
        #[cfg(target_os = "windows")]
        if let Some(watcher) = &self.library_watcher {
            watcher.set_folders(folders);
        }
        #[cfg(all(
            not(all(target_os = "linux", not(target_env = "ohos"))),
            not(target_os = "windows")
        ))]
        let _ = folders;
    }

    /// Send a track-change desktop notification (no-op without a session bus).
    /// `art_url` is an optional local cover-art `file://` URL cached for the
    /// active track; it becomes the notification `image-path` hint.
    pub fn notify_track_change(
        &self,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
        now_playing_fallback: &str,
        art_url: Option<&str>,
    ) {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        if let Some(notifier) = &self.notifier {
            let art_path = art_url
                .map(source_from_arg)
                .and_then(|source| match source {
                    MediaSource::LocalPath(path) => Some(path.to_string_lossy().into_owned()),
                    _ => None,
                });
            notifier.notify(notify_desktop::format_track_notification_with_fallback(
                title,
                artist,
                album,
                now_playing_fallback,
                art_path.as_deref(),
            ));
        }
        #[cfg(target_os = "windows")]
        if let Some(notifier) = &self.notifier {
            let art_path = art_url
                .map(source_from_arg)
                .and_then(|source| match source {
                    MediaSource::LocalPath(path) => Some(path.to_string_lossy().into_owned()),
                    _ => None,
                });
            notifier.notify(windows::notify::format_track_notification_with_fallback(
                title,
                artist,
                album,
                now_playing_fallback,
                art_path.as_deref(),
            ));
        }
        #[cfg(target_os = "macos")]
        {
            macos::notifications_native::notify_track_change(
                title,
                artist,
                album,
                now_playing_fallback,
                art_url,
            );
        }
        #[cfg(all(
            not(all(target_os = "linux", not(target_env = "ohos"))),
            not(target_os = "macos"),
            not(target_os = "windows")
        ))]
        let _ = (title, artist, album, now_playing_fallback, art_url);
    }

    /// True when a tray/menu bar host is currently available: a
    /// StatusNotifierWatcher on Linux, the notification-area tray on Windows,
    /// or the installed `NSStatusItem` menu bar on macOS. Linux reads a cached
    /// atomic flag updated off the UI thread so window-close handling never
    /// blocks on D-Bus.
    pub fn tray_watcher_active(&self) -> bool {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
        {
            self.tray
                .as_ref()
                .is_some_and(tray::TrayService::is_watcher_active)
        }
        #[cfg(target_os = "windows")]
        {
            self.tray
                .as_ref()
                .is_some_and(windows::tray::TrayService::is_watcher_active)
        }
        #[cfg(target_os = "macos")]
        {
            macos::menu_bar_native::is_installed()
        }
        #[cfg(all(
            not(all(target_os = "linux", not(target_env = "ohos"))),
            not(target_os = "macos"),
            not(target_os = "windows")
        ))]
        {
            false
        }
    }

    /// Stop background integration threads and release D-Bus resources.
    pub fn shutdown(&mut self) {
        #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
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
        #[cfg(target_os = "windows")]
        {
            if let Some(mut smtc) = self.smtc.take() {
                smtc.shutdown();
            }
            if let Some(inhibitor) = &mut self.inhibitor {
                inhibitor.shutdown();
            }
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
        #[cfg(target_os = "macos")]
        {
            self.macos_native.shutdown();
            self.macos_idle.shutdown();
            macos::menu_bar_native::shutdown();
            macos::notifications_native::shutdown();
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
    fn source_from_arg_preserves_local_spaces_scheme_like_paths_and_remote_file_uris() {
        let spaced = source_from_arg("/tmp/ leading and trailing .mp3 ");
        assert_eq!(
            spaced,
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/ leading and trailing .mp3 "))
        );
        let scheme_like = source_from_arg("/tmp/a://b.mp3");
        assert_eq!(
            scheme_like,
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/a://b.mp3"))
        );
        let invalid_scheme = source_from_arg("1http://not-a-uri");
        assert_eq!(
            invalid_scheme,
            MediaSource::LocalPath(std::path::PathBuf::from("1http://not-a-uri"))
        );
        assert_eq!(
            source_from_arg("file://remotehost/path"),
            MediaSource::Uri("file://remotehost/path".into())
        );
        assert_eq!(
            source_from_arg("file:///tmp/local.mp3"),
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/local.mp3"))
        );
    }

    #[test]
    fn source_from_arg_decodes_file_uris_and_localhost() {
        assert_eq!(
            source_from_arg("file:///tmp/My%20Movie.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/My Movie.mp4"))
        );
        assert_eq!(
            source_from_arg("file://localhost/tmp/a%23b%25c.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/a#b%c.mp4"))
        );
        assert_eq!(
            source_from_arg("file:///tmp/%E7%94%B5%E5%BD%B1.mkv"),
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/电影.mkv"))
        );
        assert_eq!(
            source_from_arg("FILE://LOCALHOST/tmp/Upper%20Case.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/Upper Case.mp4"))
        );
        // Invalid percent sequences stay literal.
        assert_eq!(
            source_from_arg("file:///tmp/100%zz.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/100%zz.mp4"))
        );
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            match source_from_arg("file:///tmp/%FFmovie.mkv") {
                MediaSource::LocalPath(path) => {
                    assert_eq!(path.as_os_str().as_bytes(), b"/tmp/\xffmovie.mkv");
                }
                other => panic!("unexpected source: {other:?}"),
            }
        }
    }

    #[cfg(windows)]
    #[test]
    fn source_from_arg_normalizes_windows_drive_and_unc_paths() {
        assert_eq!(
            source_from_arg("file:///C:/Users/me/My%20Movie.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from(r"C:\Users\me\My Movie.mp4"))
        );
        assert_eq!(
            source_from_arg("file://localhost/C:/Users/me/%E7%94%B5%E5%BD%B1.mkv"),
            MediaSource::LocalPath(std::path::PathBuf::from(r"C:\Users\me\电影.mkv"))
        );
        assert_eq!(
            source_from_arg("file:////server/share/clip%201.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from(r"\\server\share\clip 1.mp4"))
        );
        assert_eq!(
            source_from_arg(r"C:\Users\me\clip.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from(r"C:\Users\me\clip.mp4"))
        );
        assert_eq!(
            source_from_arg("C:/Users/me/clip.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from("C:/Users/me/clip.mp4"))
        );
        assert_eq!(
            source_from_arg(r"\\server\share\clip.mp4"),
            MediaSource::LocalPath(std::path::PathBuf::from(r"\\server\share\clip.mp4"))
        );
        assert_eq!(
            source_from_arg("file://remotehost/C:/clip.mp4"),
            MediaSource::Uri("file://remotehost/C:/clip.mp4".into())
        );
    }

    #[test]
    fn windows_smtc_media_type_prefers_video_metadata_and_source_extensions() {
        use lumina_core::{MediaMetadata, MediaSource, PlayerSnapshot};

        let playlist = Playlist::new();
        let video_metadata = PlayerSnapshot {
            metadata: Some(MediaMetadata {
                has_video: true,
                ..Default::default()
            }),
            ..PlayerSnapshot::default()
        };
        assert!(is_video_media(&video_metadata, &playlist));

        let audio_metadata = PlayerSnapshot {
            metadata: Some(MediaMetadata {
                has_video: false,
                ..Default::default()
            }),
            ..PlayerSnapshot::default()
        };
        assert!(!is_video_media(&audio_metadata, &playlist));

        let local_video = PlayerSnapshot {
            source: Some(MediaSource::LocalPath(std::path::PathBuf::from(
                "/tmp/clip.mkv",
            ))),
            ..PlayerSnapshot::default()
        };
        assert!(is_video_media(&local_video, &playlist));

        let local_audio = PlayerSnapshot {
            source: Some(MediaSource::LocalPath(std::path::PathBuf::from(
                "/tmp/song.flac",
            ))),
            ..PlayerSnapshot::default()
        };
        assert!(!is_video_media(&local_audio, &playlist));

        let has_video_flag = PlayerSnapshot {
            has_video: true,
            ..PlayerSnapshot::default()
        };
        assert!(is_video_media(&has_video_flag, &playlist));

        let uri_video = PlayerSnapshot {
            source: Some(MediaSource::Uri(
                "https://example.com/stream/video.mp4".into(),
            )),
            ..PlayerSnapshot::default()
        };
        assert!(is_video_media(&uri_video, &playlist));

        let uri_video_query = PlayerSnapshot {
            source: Some(MediaSource::Uri(
                "https://example.com/stream/video.mp4?token=abc&expires=1".into(),
            )),
            ..PlayerSnapshot::default()
        };
        assert!(is_video_media(&uri_video_query, &playlist));

        let uri_video_fragment = PlayerSnapshot {
            source: Some(MediaSource::Uri(
                "https://example.com/stream/video.mkv#t=30".into(),
            )),
            ..PlayerSnapshot::default()
        };
        assert!(is_video_media(&uri_video_fragment, &playlist));

        let uri_audio_query = PlayerSnapshot {
            source: Some(MediaSource::Uri(
                "https://example.com/stream/song.flac?download=1".into(),
            )),
            ..PlayerSnapshot::default()
        };
        assert!(!is_video_media(&uri_audio_query, &playlist));

        let mut playlist_video = Playlist::new();
        playlist_video.push(lumina_core::playlist::PlaylistItem::new(
            MediaSource::LocalPath(std::path::PathBuf::from("/tmp/queued.webm")),
        ));
        assert_eq!(playlist_video.select(0), Some(0));
        assert!(is_video_media(&PlayerSnapshot::default(), &playlist_video));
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

    fn queued_cue_snapshot(start: f64, end: f64, position: f64) -> PlayerSnapshot {
        PlayerSnapshot {
            source: Some(MediaSource::Uri("file:///music/album.flac".into())),
            title: "Same Title".into(),
            position,
            duration: 300.0,
            track_range_start: Some(start),
            track_range_end: Some(end),
            ..PlayerSnapshot::default()
        }
    }

    #[test]
    fn track_scoped_set_position_is_ignored_after_same_file_track_advance() {
        let track_a = queued_cue_snapshot(60.0, 120.0, 75.0);
        let track_b = queued_cue_snapshot(120.0, 180.0, 125.0);
        let track_a_id = snapshot_track_identity(&track_a);
        let track_b_id = snapshot_track_identity(&track_b);
        assert_ne!(track_a_id, track_b_id);

        // Command queued while A was current, consumed after playback reached B.
        let command = PlatformCommand::SetPositionForTrackMicros {
            track_id: track_a_id,
            position_micros: 12_500_000,
        };
        let PlatformCommand::SetPositionForTrackMicros {
            track_id,
            position_micros,
        } = command
        else {
            unreachable!();
        };
        assert_eq!(
            track_position_relative_secs(&track_b, track_id, position_micros),
            None
        );
        assert_eq!(
            track_position_relative_secs(&track_a, track_id, position_micros),
            Some(12.5)
        );
    }

    #[test]
    fn track_scoped_set_position_applies_to_matching_and_ordinary_tracks() {
        let ordinary = PlayerSnapshot {
            source: Some(MediaSource::Uri("https://example.com/song.flac".into())),
            title: "Ordinary Song".into(),
            position: 10.0,
            duration: 200.0,
            ..PlayerSnapshot::default()
        };
        let ordinary_id = snapshot_track_identity(&ordinary);
        assert_eq!(
            track_position_relative_secs(&ordinary, ordinary_id, 42_000_000),
            Some(42.0)
        );

        let cue = queued_cue_snapshot(60.0, 120.0, 75.0);
        let cue_id = snapshot_track_identity(&cue);
        assert_eq!(
            track_position_relative_secs(&cue, cue_id, 7_500_000),
            Some(7.5)
        );

        let mut changed_title = cue.clone();
        changed_title.title = "Other Title".into();
        assert_eq!(
            track_position_relative_secs(&changed_title, cue_id, 7_500_000),
            None
        );
    }
}
