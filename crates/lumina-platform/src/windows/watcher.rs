//! Debounced recursive library folder watching for Windows.
//!
//! Uses the cross-platform pure-Rust `notify` crate (Windows
//! `ReadDirectoryChangesW` backend) to observe media file changes inside
//! configured library folders and emits
//! [`PlatformCommand::LibraryFolderChanged`] for the owning library folder
//! after a quiet debounce window (~1.5 s). This mirrors the shared Linux
//! [`crate::watcher`] contract while keeping all pure decision logic in
//! [`super::watcher_logic`] and avoiding the Linux-only `parking_lot`
//! dependency.

use std::os::windows::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use notify::event::{AccessKind, AccessMode, CreateKind, EventKind, Flag, ModifyKind, RemoveKind};
use notify::{Config, Event, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};

use super::watcher_logic::{
    DEFAULT_DEBOUNCE, Debounce, WatchEventKind, WatchPathInfo, path_is_under_root,
    record_event_changes_with_attributes,
};
use crate::PlatformCommand;

enum WatchCommand {
    SetFolders(Vec<PathBuf>),
    Stop,
}

/// Background recursive library watcher. Never fails at startup; watch errors
/// are logged and ignored so directory-watching support is best-effort.
pub struct LibraryWatcher {
    commands: Sender<WatchCommand>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl LibraryWatcher {
    /// Start the watcher worker with the default 1.5 s debounce window.
    pub fn start(commands: Sender<PlatformCommand>) -> Self {
        Self::start_with_debounce(commands, DEFAULT_DEBOUNCE)
    }

    /// Start the watcher worker with an explicit debounce window (tests).
    pub fn start_with_debounce(commands: Sender<PlatformCommand>, debounce: Duration) -> Self {
        let (command_tx, command_rx) = unbounded();
        let thread = thread::Builder::new()
            .name("lumina-library-watch-win".into())
            .spawn(move || worker(command_rx, commands, debounce))
            .ok();
        Self {
            commands: command_tx,
            thread: Mutex::new(thread),
        }
    }

    /// Replace the set of recursively watched library folders.
    pub fn set_folders(&self, folders: Vec<PathBuf>) {
        let _ = self.commands.send(WatchCommand::SetFolders(folders));
    }

    /// Stop the worker and release OS watchers.
    pub fn shutdown(&mut self) {
        let _ = self.commands.send(WatchCommand::Stop);
        let thread = self
            .thread
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .take();
        if let Some(thread) = thread {
            let _ = thread.join();
        }
    }
}

impl Drop for LibraryWatcher {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn file_attributes(path: &Path) -> u32 {
    std::fs::symlink_metadata(path)
        .map(|metadata| metadata.file_attributes())
        .unwrap_or(0)
}

/// Raw file attributes for `path` and its ancestors below `root`.
///
/// A hidden/system directory marks its descendants as hidden for library
/// watching even though NTFS does not inherit the hidden bit onto child
/// files. The watched root itself is excluded, matching the dot-name rule
/// that allows root components containing dots.
fn attributes_below_root(path: &Path, root: &Path) -> u32 {
    let mut combined = 0u32;
    for ancestor in path.ancestors() {
        if !path_is_under_root(ancestor, root) {
            break;
        }
        if path_is_under_root(root, ancestor) {
            // `ancestor` is the watched root (or above it).
            break;
        }
        combined |= file_attributes(ancestor);
    }
    combined
}

fn normalize_event_kind(event: &Event) -> WatchEventKind {
    if event.flag() == Some(Flag::Rescan) {
        return WatchEventKind::RESCAN;
    }
    match event.kind {
        EventKind::Access(AccessKind::Close(AccessMode::Write)) => WatchEventKind::CLOSE_WRITE,
        EventKind::Access(_) => WatchEventKind::ACCESS,
        EventKind::Create(CreateKind::Folder)
        | EventKind::Remove(RemoveKind::Folder)
        | EventKind::Remove(RemoveKind::Any)
        | EventKind::Modify(ModifyKind::Name(_)) => WatchEventKind::STRUCTURAL,
        EventKind::Create(_) | EventKind::Modify(_) | EventKind::Remove(_) => {
            WatchEventKind::DIR_OR_MEDIA
        }
        _ => WatchEventKind::NONE,
    }
}

fn worker(
    command_rx: Receiver<WatchCommand>,
    platform_tx: Sender<PlatformCommand>,
    debounce_window: Duration,
) {
    let (event_tx, event_rx) = unbounded::<notify::Result<Event>>();
    let config =
        Config::default().with_event_kinds(EventKindMask::CORE | EventKindMask::ACCESS_CLOSE);
    let mut watcher = match RecommendedWatcher::new(
        move |event| {
            let _ = event_tx.send(event);
        },
        config,
    ) {
        Ok(watcher) => watcher,
        Err(err) => {
            tracing::debug!(%err, "library watcher unavailable");
            while let Ok(command) = command_rx.recv() {
                if matches!(command, WatchCommand::Stop) {
                    break;
                }
            }
            return;
        }
    };

    let mut roots: Vec<PathBuf> = Vec::new();
    let mut debounce = Debounce::new(debounce_window);

    loop {
        let tick_tx = debounce
            .next_wait(Instant::now())
            .map(crossbeam_channel::after);

        let command_or_event = if let Some(tick_rx) = tick_tx {
            crossbeam_channel::select! {
                recv(command_rx) -> message => Some(command_rx_result(message)),
                recv(event_rx) -> event => Some(event_rx_result(event)),
                recv(tick_rx) -> _ => None,
            }
        } else {
            crossbeam_channel::select! {
                recv(command_rx) -> message => Some(command_rx_result(message)),
                recv(event_rx) -> event => Some(event_rx_result(event)),
            }
        };

        if let Some(Outcome::Stop) = command_or_event {
            break;
        }
        match command_or_event {
            Some(Outcome::SetFolders(folders)) => {
                for root in roots.drain(..) {
                    let _ = watcher.unwatch(&root);
                }
                let mut unique = std::collections::BTreeSet::new();
                for folder in folders {
                    let canonical = std::fs::canonicalize(&folder).unwrap_or(folder);
                    if !canonical.is_dir() || !unique.insert(canonical.clone()) {
                        continue;
                    }
                    if let Err(err) = watcher.watch(&canonical, RecursiveMode::Recursive) {
                        tracing::debug!(
                            %err,
                            path = %canonical.display(),
                            "failed to watch library folder"
                        );
                        continue;
                    }
                    roots.push(canonical);
                }
                debounce = Debounce::new(debounce_window);
            }
            Some(Outcome::Event(event)) => match event {
                Ok(event) => {
                    let kind = normalize_event_kind(&event);
                    record_event_changes_with_attributes(
                        kind,
                        &event.paths,
                        &roots,
                        &mut debounce,
                        Instant::now(),
                        |path, root| WatchPathInfo {
                            attributes: attributes_below_root(path, root),
                            is_media: lumina_core::is_media_path(path),
                            is_dir: path.is_dir(),
                        },
                    );
                }
                Err(err) => tracing::debug!(%err, "library watch event error"),
            },
            Some(Outcome::Stop) => break,
            Some(Outcome::Disconnected) => break,
            None => {}
        }

        let due = debounce.take_due(Instant::now());
        for root in due {
            let _ = platform_tx.send(PlatformCommand::LibraryFolderChanged(root));
        }
    }
}

enum Outcome {
    SetFolders(Vec<PathBuf>),
    Event(notify::Result<Event>),
    Stop,
    Disconnected,
}

fn command_rx_result(message: Result<WatchCommand, crossbeam_channel::RecvError>) -> Outcome {
    match message {
        Ok(WatchCommand::SetFolders(folders)) => Outcome::SetFolders(folders),
        Ok(WatchCommand::Stop) | Err(_) => Outcome::Stop,
    }
}

fn event_rx_result(
    message: Result<notify::Result<Event>, crossbeam_channel::RecvError>,
) -> Outcome {
    match message {
        Ok(event) => Outcome::Event(event),
        Err(_) => Outcome::Disconnected,
    }
}
