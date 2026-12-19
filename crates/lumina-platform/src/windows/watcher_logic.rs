//! Pure logic for the Windows library folder watcher.
//!
//! This module intentionally has no crate-local, `notify` or Win32 imports so
//! it can be compiled and tested on Linux from
//! `crates/lumina-platform/tests/windows_watcher_logic.rs` with
//! `#[path = "../src/windows/watcher_logic.rs"] mod watcher_logic;`.
//!
//! The Windows watcher passes normalized [`WatchEventKind`] flags,
//! `GetFileAttributes`/`MetadataExt::file_attributes` results and
//! `lumina_core::is_media_path` / `Path::is_dir` results into these helpers.
//! Path containment, hidden-component checks and attribute checks compare
//! Windows paths case-insensitively and accept either `\` or `/` separators so
//! the same logic can be exercised on a non-Windows host.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Default quiet period before a library change is reported.
pub const DEFAULT_DEBOUNCE: Duration = Duration::from_millis(1500);
/// Minimum wait handed to the worker timer so a due entry is always polled.
pub const MIN_TICK_WAIT: Duration = Duration::from_millis(1);

/// Win32 `FILE_ATTRIBUTE_HIDDEN` (`GetFileAttributes`/`MetadataExt`).
pub const FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
/// Win32 `FILE_ATTRIBUTE_SYSTEM` (`GetFileAttributes`/`MetadataExt`).
pub const FILE_ATTRIBUTE_SYSTEM: u32 = 0x0000_0004;

/// True when raw Windows file attributes mark an entry as hidden or system.
pub fn is_hidden_or_system_attributes(attributes: u32) -> bool {
    attributes & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM) != 0
}

/// Resolved per-path facts supplied by the platform watcher.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WatchPathInfo {
    /// Raw Windows file attributes (`MetadataExt::file_attributes`), or zero.
    pub attributes: u32,
    /// `lumina_core::is_media_path` result.
    pub is_media: bool,
    /// `Path::is_dir` result.
    pub is_dir: bool,
}

/// Normalized `notify` event kind for the Windows watcher.
///
/// `notify`'s Windows backend reports create/modify/remove/rename events; the
/// flags mirror the shared Linux watcher policy without importing `notify`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct WatchEventKind {
    /// `Flag::Rescan`: every watched root is scheduled regardless of paths.
    pub rescan: bool,
    /// Any access event; ignored unless `close_write` is also set.
    pub access: bool,
    /// `Access(Close(Write))`: triggers only for visible media files.
    pub close_write: bool,
    /// Folder creation/removal, generic removal or rename: always triggers.
    pub structural: bool,
    /// Create/modify/remove-file events that also trigger for directories.
    pub directory_fallback: bool,
}

impl WatchEventKind {
    /// A non-access event that only triggers for media files.
    pub const NONE: Self = Self {
        rescan: false,
        access: false,
        close_write: false,
        structural: false,
        directory_fallback: false,
    };
    /// `Flag::Rescan`: schedule every watched root.
    pub const RESCAN: Self = Self {
        rescan: true,
        access: false,
        close_write: false,
        structural: false,
        directory_fallback: false,
    };
    /// Access events other than close-for-write: never trigger.
    pub const ACCESS: Self = Self {
        rescan: false,
        access: true,
        close_write: false,
        structural: false,
        directory_fallback: false,
    };
    /// `Access(Close(Write))`: media file writes only.
    pub const CLOSE_WRITE: Self = Self {
        rescan: false,
        access: true,
        close_write: true,
        structural: false,
        directory_fallback: false,
    };
    /// Folder create/remove, generic remove or rename: always trigger.
    pub const STRUCTURAL: Self = Self {
        rescan: false,
        access: false,
        close_write: false,
        structural: true,
        directory_fallback: true,
    };
    /// Create/modify/remove-file events: media files or directories trigger.
    pub const DIR_OR_MEDIA: Self = Self {
        rescan: false,
        access: false,
        close_write: false,
        structural: false,
        directory_fallback: true,
    };

    /// True when the event is an access notification.
    pub fn is_access(self) -> bool {
        self.access
    }

    /// True when the event is an access-close-for-write notification.
    pub fn is_close_write(self) -> bool {
        self.close_write
    }
}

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

    /// Time until the next pending deadline, floored at [`MIN_TICK_WAIT`].
    pub fn next_wait(&self, now: Instant) -> Option<Duration> {
        self.next_deadline()
            .map(|deadline| deadline.saturating_duration_since(now).max(MIN_TICK_WAIT))
    }

    pub fn is_empty(&self) -> bool {
        self.pending.is_empty()
    }
}

/// Normalize a path for case-insensitive Windows comparison: lowercase,
/// map `\` to `/`, collapse repeated separators and drop trailing slashes
/// (except for a bare root).
fn normalized_path(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        let mapped = if ch == '\\' { '/' } else { ch };
        for lower in mapped.to_lowercase() {
            if lower == '/' {
                if !out.ends_with('/') {
                    out.push('/');
                }
            } else {
                out.push(lower);
            }
        }
    }
    while out.ends_with('/') && out.len() > 1 {
        out.pop();
    }
    out
}

fn relative_key<'a>(path_key: &'a str, root_key: &str) -> &'a str {
    if root_key.is_empty() {
        return path_key;
    }
    if path_key == root_key {
        return "";
    }
    path_key
        .strip_prefix(root_key)
        .filter(|rest| rest.starts_with('/'))
        .map(|rest| &rest[1..])
        .unwrap_or(path_key)
}

/// True when `path` equals or is nested under `root`, comparing Windows paths
/// case-insensitively and independently of separator style.
pub fn path_is_under_root(path: &Path, root: &Path) -> bool {
    let path_key = normalized_path(path);
    let root_key = normalized_path(root);
    if root_key.is_empty() {
        return true;
    }
    if path_key == root_key {
        return true;
    }
    if root_key == "/" {
        return path_key.starts_with('/');
    }
    path_key
        .strip_prefix(&root_key)
        .is_some_and(|rest| rest.starts_with('/'))
}

/// Return every watched root that owns `path`, preserving root order.
///
/// Nested roots are all returned so a change inside a nested library folder
/// schedules the parent and child roots together, matching the shared watcher.
pub fn roots_for_path(path: &Path, roots: &[PathBuf]) -> Vec<PathBuf> {
    roots
        .iter()
        .filter(|root| path_is_under_root(path, root))
        .cloned()
        .collect()
}

/// Hidden files/folders relative to the watched root (`.git`, `.stfolder`,
/// `.hidden.mp4`, ...) are never meaningful library changes. Components of
/// the root path itself (for example a directory named `.cache`) are allowed.
pub fn is_hidden_watch_path(path: &Path, root: &Path) -> bool {
    let path_key = normalized_path(path);
    let root_key = normalized_path(root);
    relative_key(&path_key, &root_key)
        .split('/')
        .any(|component| {
            !component.is_empty()
                && component != "."
                && component != ".."
                && component.starts_with('.')
        })
}

/// Decide whether one changed path should trigger a rescan for `root` without
/// consulting Windows file attributes (the legacy/pure-path policy).
pub fn path_triggers_watch_rescan(
    kind: WatchEventKind,
    path: &Path,
    root: &Path,
    is_media: bool,
    is_dir: bool,
) -> bool {
    path_triggers_watch_rescan_with_attributes(kind, path, root, 0, is_media, is_dir)
}

/// Decide whether one changed path should trigger a rescan for `root`.
///
/// Mirrors the shared Linux watcher policy: access events other than
/// close-for-write are ignored, hidden paths (dot-prefixed components or
/// Windows `FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM` attributes supplied
/// by the caller) are ignored, media files and structural folder/rename/
/// removal events trigger, and directory paths can trigger
/// create/modify/remove events without a media extension.
pub fn path_triggers_watch_rescan_with_attributes(
    kind: WatchEventKind,
    path: &Path,
    root: &Path,
    attributes: u32,
    is_media: bool,
    is_dir: bool,
) -> bool {
    if kind.rescan {
        return true;
    }
    if kind.is_access() && !kind.is_close_write() {
        return false;
    }
    if is_hidden_watch_path(path, root) || is_hidden_or_system_attributes(attributes) {
        return false;
    }
    if kind.is_close_write() {
        return is_media;
    }
    if is_media {
        return true;
    }
    kind.structural || (kind.directory_fallback && is_dir)
}

/// Record every root affected by a normalized event into `debounce` without
/// Windows attribute filtering (the legacy/pure-path policy).
pub fn record_event_changes(
    kind: WatchEventKind,
    paths: &[PathBuf],
    roots: &[PathBuf],
    debounce: &mut Debounce,
    now: Instant,
    is_media: impl Fn(&Path) -> bool,
    is_dir: impl Fn(&Path) -> bool,
) {
    record_event_changes_with_attributes(kind, paths, roots, debounce, now, |path, _root| {
        WatchPathInfo {
            attributes: 0,
            is_media: is_media(path),
            is_dir: is_dir(path),
        }
    })
}

/// Record every root affected by a normalized event into `debounce`.
///
/// `info` resolves the raw Windows attributes and media/directory facts for
/// `(path, root)`; the Windows watcher ORs the attributes of the event path
/// and its ancestors below the watched root, so changes inside hidden/system
/// directories are ignored too. Non-Windows tests inject a deterministic
/// closure.
pub fn record_event_changes_with_attributes(
    kind: WatchEventKind,
    paths: &[PathBuf],
    roots: &[PathBuf],
    debounce: &mut Debounce,
    now: Instant,
    info: impl Fn(&Path, &Path) -> WatchPathInfo,
) {
    if kind.rescan {
        for root in roots {
            debounce.record(root.clone(), now);
        }
        return;
    }
    for path in paths {
        for root in roots_for_path(path, roots) {
            let facts = info(path, &root);
            if path_triggers_watch_rescan_with_attributes(
                kind,
                path,
                &root,
                facts.attributes,
                facts.is_media,
                facts.is_dir,
            ) {
                debounce.record(root, now);
            }
        }
    }
}
