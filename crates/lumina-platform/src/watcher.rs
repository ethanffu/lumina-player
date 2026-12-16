//! Debounced recursive library folder watching.
//!
//! Uses pure-Rust `notify` to observe media file changes inside configured
//! library folders and emits [`PlatformCommand::LibraryFolderChanged`] for
//! the owning library folder after a quiet debounce window (~1.5 s).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, unbounded};
use notify::event::{AccessKind, AccessMode, CreateKind, EventKind, Flag, ModifyKind, RemoveKind};
use notify::{Config, Event, EventKindMask, RecommendedWatcher, RecursiveMode, Watcher};
use parking_lot::Mutex;

use crate::PlatformCommand;

/// Default quiet period before a library change is reported.
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(1500);

/// Pure debounce state: records changed folder roots and releases each root
/// once `window` has elapsed without further changes.
#[derive(Debug, Clone)]
pub struct Debounce {
    window: Duration,
    pending: BTreeMap<PathBuf, Instant>,
}

impl Debounce {
    pub fn new(window: Duration) -> Self {
        Self {
            window,
            pending: BTreeMap::new(),
        }
    }

    /// Record a change at `now`, resetting the quiet deadline for `path`.
    pub fn record(&mut self, path: PathBuf, now: Instant) {
        self.pending.insert(path, now + self.window);
    }

    /// Remove and return all paths whose quiet window elapsed by `now`.
    pub fn take_due(&mut self, now: Instant) -> Vec<PathBuf> {
        let mut due: Vec<PathBuf> = self
            .pending
            .iter()
            .filter(|(_, deadline)| **deadline <= now)
            .map(|(path, _)| path.clone())
            .collect();
        for path in &due {
            self.pending.remove(path);
        }
        due.sort();
        due
    }

    /// Next deadline still pending, if any.
    pub fn next_deadline(&self) -> Option<Instant> {
        self.pending.values().min().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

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
            .name("lumina-library-watch".into())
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
        if let Some(thread) = self.thread.lock().take() {
            let _ = thread.join();
        }
    }
}

impl Drop for LibraryWatcher {
    fn drop(&mut self) {
        self.shutdown();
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
        let next_deadline = debounce.next_deadline();
        let tick_tx = next_deadline.map(|deadline| {
            let wait = deadline
                .saturating_duration_since(Instant::now())
                .max(Duration::from_millis(1));
            crossbeam_channel::after(wait)
        });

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
                let mut unique = BTreeSet::new();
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
                Ok(event) => record_event_changes(&event, &roots, &mut debounce, Instant::now()),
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

fn should_ignore_event_kind(kind: &EventKind) -> bool {
    matches!(
        kind,
        EventKind::Access(access) if !matches!(access, AccessKind::Close(AccessMode::Write))
    )
}

fn record_event_changes(event: &Event, roots: &[PathBuf], debounce: &mut Debounce, now: Instant) {
    if event.flag() == Some(Flag::Rescan) {
        for root in roots {
            debounce.record(root.clone(), now);
        }
        return;
    }
    if should_ignore_event_kind(&event.kind) {
        return;
    }
    let close_write = matches!(
        event.kind,
        EventKind::Access(AccessKind::Close(AccessMode::Write))
    );
    for path in &event.paths {
        for root in roots {
            if !(path.starts_with(root) || path == root) {
                continue;
            }
            let triggers = if close_write {
                lumina_core::is_media_path(path) && !is_hidden_watch_path(path, root)
            } else {
                path_triggers_watch_rescan(&event.kind, path, root)
            };
            if triggers {
                debounce.record(root.clone(), now);
            }
        }
    }
}

/// True when `path` is a visible media file whose changes should trigger a
/// rescan. Hidden media files (leading `.`) match the library scanner policy
/// and are ignored.
pub fn is_watched_media_change(path: &Path) -> bool {
    lumina_core::is_media_path(path)
        && !path
            .file_name()
            .is_some_and(|name| name.as_encoded_bytes().starts_with(b"."))
}

/// Hidden files/folders relative to the watched root (`.git`, `.stfolder`,
/// `.hidden.mp4`, …) are never meaningful library changes. Components of the
/// root path itself (for example a temp directory named `.tmpXYZ`) are allowed.
fn is_hidden_watch_path(path: &Path, root: &Path) -> bool {
    let relative = if root.as_os_str().is_empty() {
        path
    } else {
        path.strip_prefix(root).unwrap_or(path)
    };
    relative.components().any(|component| {
        matches!(component, std::path::Component::Normal(_))
            && component.as_os_str().as_encoded_bytes().starts_with(b".")
    })
}

fn path_triggers_watch_rescan(kind: &EventKind, path: &Path, root: &Path) -> bool {
    if kind.is_access() || is_hidden_watch_path(path, root) {
        return false;
    }
    if lumina_core::is_media_path(path) {
        return true;
    }
    matches!(
        kind,
        EventKind::Create(CreateKind::Folder)
            | EventKind::Remove(RemoveKind::Folder)
            | EventKind::Remove(RemoveKind::Any)
            | EventKind::Modify(ModifyKind::Name(_))
    ) || (path.is_dir()
        && matches!(
            kind,
            EventKind::Create(_) | EventKind::Modify(ModifyKind::Name(_)) | EventKind::Remove(_)
        ))
}

/// Pure predicate deciding whether a `notify` event should trigger a debounced
/// library rescan. Directory creates/renames/removals are included because
/// moving an album folder in or out emits no per-file media events. Access
/// events (including reads performed by the library scanner itself) are
/// ignored to avoid self-triggering rescan loops.
pub fn should_trigger_watch_rescan(event: &Event) -> bool {
    should_trigger_watch_rescan_in(event, Path::new(""))
}

fn should_trigger_watch_rescan_in(event: &Event, root: &Path) -> bool {
    if event.kind.is_access() {
        return false;
    }
    event
        .paths
        .iter()
        .any(|path| path_triggers_watch_rescan(&event.kind, path, root))
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::event::AccessKind;
    use notify::event::RenameMode;

    #[test]
    fn debounce_resets_window_and_flushes_once_after_quiet_period() {
        let base = Instant::now();
        let mut debounce = Debounce::new(Duration::from_millis(1500));
        let root = PathBuf::from("/library");
        debounce.record(root.clone(), base);
        debounce.record(root.clone(), base + Duration::from_millis(1000));

        // Original deadline would have elapsed, but the second event reset it.
        assert!(
            debounce
                .take_due(base + Duration::from_millis(1600))
                .is_empty()
        );
        assert_eq!(
            debounce.next_deadline(),
            Some(base + Duration::from_millis(2500))
        );
        assert_eq!(
            debounce.take_due(base + Duration::from_millis(2500)),
            vec![root.clone()]
        );
        assert!(debounce.is_empty());
        assert!(debounce.take_due(base + Duration::from_secs(10)).is_empty());
    }

    #[test]
    fn debounce_tracks_independent_folders() {
        let base = Instant::now();
        let mut debounce = Debounce::new(Duration::from_millis(1500));
        debounce.record(PathBuf::from("/b"), base + Duration::from_millis(500));
        debounce.record(PathBuf::from("/a"), base);
        assert_eq!(
            debounce.next_deadline(),
            Some(base + Duration::from_millis(1500))
        );
        assert_eq!(
            debounce.take_due(base + Duration::from_millis(1500)),
            vec![PathBuf::from("/a")]
        );
        assert_eq!(
            debounce.take_due(base + Duration::from_millis(2000)),
            vec![PathBuf::from("/b")]
        );
    }

    fn event(kind: EventKind, paths: &[&str]) -> Event {
        Event {
            kind,
            paths: paths.iter().map(PathBuf::from).collect(),
            attrs: Default::default(),
        }
    }

    #[test]
    fn watch_rescan_predicate_covers_media_and_directory_mutations() {
        assert!(should_trigger_watch_rescan(&event(
            EventKind::Create(CreateKind::File),
            &["/lib/song.flac"]
        )));
        assert!(should_trigger_watch_rescan(&event(
            EventKind::Create(CreateKind::Folder),
            &["/lib/New Album"]
        )));
        assert!(should_trigger_watch_rescan(&event(
            EventKind::Remove(RemoveKind::Folder),
            &["/lib/Old Album"]
        )));
        assert!(should_trigger_watch_rescan(&event(
            EventKind::Remove(RemoveKind::Any),
            &["/lib/Old Album"]
        )));
        assert!(should_trigger_watch_rescan(&event(
            EventKind::Modify(ModifyKind::Name(notify::event::RenameMode::Both)),
            &["/lib/old", "/lib/new"]
        )));
        assert!(should_trigger_watch_rescan(&event(
            EventKind::Modify(ModifyKind::Name(notify::event::RenameMode::From)),
            &["/lib/old"]
        )));
    }

    #[test]
    fn watch_rescan_predicate_ignores_access_and_hidden_paths() {
        for kind in [
            EventKind::Access(AccessKind::Open(notify::event::AccessMode::Any)),
            EventKind::Access(AccessKind::Close(notify::event::AccessMode::Read)),
            EventKind::Access(AccessKind::Any),
        ] {
            assert!(!should_trigger_watch_rescan(&event(
                kind,
                &["/lib/song.flac"]
            )));
            assert!(!should_trigger_watch_rescan(&event(
                kind,
                &["/lib/new-folder"]
            )));
        }
        assert!(!should_trigger_watch_rescan(&event(
            EventKind::Create(CreateKind::File),
            &["/lib/.git/objects/ab"]
        )));
        assert!(!should_trigger_watch_rescan(&event(
            EventKind::Modify(ModifyKind::Name(notify::event::RenameMode::Both)),
            &["/lib/.stfolder", "/lib/.stfolder2"]
        )));
        // A watched root whose own path contains a hidden component still
        // accepts normal media changes below it.
        let rooted = event(
            EventKind::Create(CreateKind::File),
            &["/tmp/.cache/lib/song.flac"],
        );
        assert!(should_trigger_watch_rescan_in(
            &rooted,
            Path::new("/tmp/.cache/lib")
        ));
        let hidden_child = event(
            EventKind::Create(CreateKind::File),
            &["/tmp/.cache/lib/.trash/song.flac"],
        );
        assert!(!should_trigger_watch_rescan_in(
            &hidden_child,
            Path::new("/tmp/.cache/lib")
        ));
    }

    #[test]
    fn record_event_ignores_read_access_and_accepts_close_write() {
        let now = Instant::now();
        let root = PathBuf::from("/library");
        let roots = vec![root.clone()];

        for ignored_kind in [
            EventKind::Access(AccessKind::Open(AccessMode::Any)),
            EventKind::Access(AccessKind::Close(AccessMode::Read)),
            EventKind::Access(AccessKind::Read),
        ] {
            let mut debounce = Debounce::new(Duration::from_millis(100));
            let event = Event::new(ignored_kind).add_path(root.join("movie.mp4"));
            record_event_changes(&event, &roots, &mut debounce, now);
            assert!(
                debounce.is_empty(),
                "event {ignored_kind:?} must be ignored"
            );
        }

        let mut debounce = Debounce::new(Duration::from_millis(100));
        let close_write = Event::new(EventKind::Access(AccessKind::Close(AccessMode::Write)))
            .add_path(root.join("movie.mp4"));
        record_event_changes(&close_write, &roots, &mut debounce, now);
        assert_eq!(
            debounce.take_due(now + Duration::from_millis(100)),
            vec![root]
        );
    }

    #[test]
    fn record_event_handles_rescan_directory_mutations_and_nested_roots() {
        let now = Instant::now();
        let outer = PathBuf::from("/media");
        let inner = PathBuf::from("/media/movies");
        let other = PathBuf::from("/music");
        let roots = vec![outer.clone(), inner.clone(), other.clone()];

        // Rescan flag schedules all roots even without paths.
        let mut debounce = Debounce::new(Duration::from_millis(100));
        let rescan = Event::new(EventKind::Other).set_flag(Flag::Rescan);
        record_event_changes(&rescan, &roots, &mut debounce, now);
        assert_eq!(
            debounce.take_due(now + Duration::from_millis(100)),
            vec![outer.clone(), inner.clone(), other.clone()]
        );

        // Nested media path triggers ALL matching roots.
        let mut debounce = Debounce::new(Duration::from_millis(100));
        let nested_media =
            Event::new(EventKind::Create(CreateKind::File)).add_path(inner.join("clip.mkv"));
        record_event_changes(&nested_media, &roots, &mut debounce, now);
        assert_eq!(
            debounce.take_due(now + Duration::from_millis(100)),
            vec![outer.clone(), inner.clone()]
        );

        // Directory mutations trigger even though folder paths have no media extension.
        for kind in [
            EventKind::Create(CreateKind::Folder),
            EventKind::Remove(RemoveKind::Folder),
            EventKind::Modify(ModifyKind::Name(RenameMode::Any)),
        ] {
            let mut debounce = Debounce::new(Duration::from_millis(100));
            let event = Event::new(kind).add_path(other.join("Album"));
            record_event_changes(&event, &roots, &mut debounce, now);
            assert_eq!(
                debounce.take_due(now + Duration::from_millis(100)),
                vec![other.clone()],
                "directory event {kind:?} should trigger rescan"
            );
        }
    }

    #[test]
    fn watcher_emits_debounced_folder_command_for_media_changes() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (tx, rx) = crossbeam_channel::unbounded();
        let mut watcher = LibraryWatcher::start_with_debounce(tx, Duration::from_millis(120));
        watcher.set_folders(vec![root.clone()]);
        // Give the worker a moment to install the inotify watch.
        thread::sleep(Duration::from_millis(80));
        std::fs::write(root.join("clip.mp4"), b"video").unwrap();
        std::fs::write(root.join("notes.txt"), b"ignored").unwrap();
        let command = rx.recv_timeout(Duration::from_secs(3)).ok();
        assert_eq!(
            command,
            Some(PlatformCommand::LibraryFolderChanged(root.clone()))
        );

        // Reading an existing media file must NOT retrigger a rescan loop.
        let _ = std::fs::read(root.join("clip.mp4")).unwrap();
        assert_eq!(rx.recv_timeout(Duration::from_millis(350)).ok(), None);
        watcher.shutdown();
    }

    #[test]
    fn hidden_media_files_are_ignored_by_watch_policy() {
        assert!(is_watched_media_change(Path::new("/library/visible.mp4")));
        assert!(!is_watched_media_change(Path::new("/library/.hidden.mp4")));
        let root = PathBuf::from("/library");
        let roots = vec![root.clone()];
        let now = Instant::now();
        let mut debounce = Debounce::new(Duration::from_millis(100));
        let hidden_write = Event::new(EventKind::Access(AccessKind::Close(AccessMode::Write)))
            .add_path(root.join(".hidden.mp4"));
        record_event_changes(&hidden_write, &roots, &mut debounce, now);
        assert!(debounce.is_empty());
        let hidden_create =
            Event::new(EventKind::Create(CreateKind::File)).add_path(root.join(".hidden.mp4"));
        record_event_changes(&hidden_create, &roots, &mut debounce, now);
        assert!(debounce.is_empty());
    }
}
