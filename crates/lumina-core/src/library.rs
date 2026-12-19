//! Local media library classification and incremental directory scanning.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use serde::{Deserialize, Serialize};

use crate::backend::{CoreError, MediaSource};
use crate::metadata::extract_audio_metadata;
use crate::playlist::{AUDIO_EXTENSIONS, VIDEO_EXTENSIONS};

/// Maximum recursion depth when scanning a library folder.
pub const MAX_SCAN_DEPTH: usize = 16;

/// Windows `FILE_ATTRIBUTE_HIDDEN` bit mirrored for host-agnostic scan tests.
pub const SCAN_FILE_ATTRIBUTE_HIDDEN: u32 = 0x0000_0002;
/// Windows `FILE_ATTRIBUTE_SYSTEM` bit mirrored for host-agnostic scan tests.
pub const SCAN_FILE_ATTRIBUTE_SYSTEM: u32 = 0x0000_0004;
/// Windows `FILE_ATTRIBUTE_REPARSE_POINT` bit mirrored for host-agnostic scan tests.
pub const SCAN_FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0000_0400;

/// True when a library entry should be skipped based on its name or Windows
/// file attributes. Non-Windows callers pass `file_attributes = 0`, so only
/// the dotfile rule applies there.
pub fn should_skip_library_entry(name: &str, file_attributes: u32) -> bool {
    name.starts_with('.')
        || file_attributes
            & (SCAN_FILE_ATTRIBUTE_HIDDEN
                | SCAN_FILE_ATTRIBUTE_SYSTEM
                | SCAN_FILE_ATTRIBUTE_REPARSE_POINT)
            != 0
}

/// Whether an I/O error during a library scan should be tolerated (skipped)
/// instead of aborting the scan. Windows skips inaccessible entries and
/// system directories (`System Volume Information`, `$Recycle.Bin`, ...);
/// other platforms keep the strict fail-the-scan policy so callers never
/// synchronize a partial scan into the database (which would prune
/// still-present items).
pub fn should_tolerate_scan_error(windows: bool, kind: std::io::ErrorKind) -> bool {
    windows && kind == std::io::ErrorKind::PermissionDenied
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ScanErrorScope {
    /// Opening/canonicalizing a directory itself (`canonicalize`/`read_dir`).
    Directory,
    /// One entry inside a directory (iteration, attributes, metadata, type).
    Entry,
}

/// Whether a scan I/O failure with `kind` should be skipped. Directory-level
/// errors at the scan root (`is_scan_root == true`) are always fatal; entry
/// errors are tolerated on Windows at every depth, including direct children
/// of the scan root (`System Volume Information` when scanning `D:\`).
fn should_tolerate_scan_failure(
    windows: bool,
    is_scan_root: bool,
    scope: ScanErrorScope,
    kind: std::io::ErrorKind,
) -> bool {
    should_tolerate_scan_error(windows, kind) && (scope == ScanErrorScope::Entry || !is_scan_root)
}

fn directory_scan_error_is_tolerated(depth: usize, error: &std::io::Error) -> bool {
    should_tolerate_scan_failure(
        cfg!(windows),
        depth == 0,
        ScanErrorScope::Directory,
        error.kind(),
    )
}

fn entry_scan_error_is_tolerated(error: &std::io::Error) -> bool {
    should_tolerate_scan_failure(cfg!(windows), true, ScanErrorScope::Entry, error.kind())
}

/// Broad media type stored in the library database.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    #[default]
    Video,
    Audio,
}

impl MediaKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
        }
    }

    pub fn from_db_str(value: &str) -> Self {
        if value.eq_ignore_ascii_case("audio") {
            Self::Audio
        } else {
            Self::Video
        }
    }
}

fn has_extension_in(path: &Path, extensions: &[&str]) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| {
            let lower = ext.to_ascii_lowercase();
            extensions.iter().any(|candidate| *candidate == lower)
        })
        .unwrap_or(false)
}

/// Classify a local path as video or audio based on its extension.
pub fn classify_media_path(path: &Path) -> Option<MediaKind> {
    if has_extension_in(path, VIDEO_EXTENSIONS) {
        Some(MediaKind::Video)
    } else if has_extension_in(path, AUDIO_EXTENSIONS) {
        Some(MediaKind::Audio)
    } else {
        None
    }
}

/// Fingerprint of an already-indexed file used to skip re-parsing unchanged audio.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ExistingMediaFingerprint {
    pub file_size: Option<u64>,
    pub modified_at: Option<i64>,
}

/// One media file discovered by [`scan_library_folder`].
///
/// For an unchanged audio file whose fingerprint matches `existing`, tag
/// metadata parsing is skipped and `title` is left empty (with `artist`,
/// `album` and `duration_secs` set to `None`) so database synchronization can
/// preserve the previously stored metadata.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ScannedMediaItem {
    pub uri: String,
    pub title: String,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub media_kind: MediaKind,
    pub duration_secs: Option<f64>,
    pub file_size: Option<u64>,
    pub modified_at: Option<i64>,
}

fn modified_at_millis(metadata: &std::fs::Metadata) -> Option<i64> {
    let modified = metadata.modified().ok()?;
    let duration = modified.duration_since(UNIX_EPOCH).ok()?;
    Some(duration.as_millis() as i64)
}

fn clean_tag(value: Option<String>) -> Option<String> {
    value
        .map(|text| text.trim().to_string())
        .filter(|text| !text.is_empty())
}

fn fallback_title(path: &Path) -> String {
    path.file_stem()
        .or_else(|| path.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "Unknown".to_string())
}

fn scan_audio_item(
    path: &Path,
    uri: String,
    file_size: Option<u64>,
    modified_at: Option<i64>,
    skip_parse: bool,
) -> ScannedMediaItem {
    if skip_parse {
        return ScannedMediaItem {
            uri,
            title: String::new(),
            artist: None,
            album: None,
            media_kind: MediaKind::Audio,
            duration_secs: None,
            file_size,
            modified_at,
        };
    }
    // --- Audiophile Engine: CUE sheets index as audio albums ---
    if crate::cue::is_cue_path(path)
        && let Ok(sheet) = crate::cue::load_cue_sheet(path)
    {
        let title = sheet
            .title
            .clone()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or_else(|| fallback_title(path));
        let artist = clean_tag(sheet.performer.clone());
        let duration_secs = sheet.total_duration_secs();
        return ScannedMediaItem {
            uri,
            title,
            artist,
            album: None,
            media_kind: MediaKind::Audio,
            duration_secs,
            file_size,
            modified_at,
        };
    }
    let metadata = extract_audio_metadata(path).ok();
    let title = metadata
        .as_ref()
        .and_then(|meta| clean_tag(meta.title.clone()))
        .unwrap_or_else(|| fallback_title(path));
    let artist = metadata
        .as_ref()
        .and_then(|meta| clean_tag(meta.artist.clone()));
    let album = metadata
        .as_ref()
        .and_then(|meta| clean_tag(meta.album.clone()));
    let duration_secs = metadata
        .as_ref()
        .map(|meta| meta.duration_secs)
        .filter(|secs| secs.is_finite() && *secs > 0.0);
    ScannedMediaItem {
        uri,
        title,
        artist,
        album,
        media_kind: MediaKind::Audio,
        duration_secs,
        file_size,
        modified_at,
    }
}

fn entry_file_attributes(entry: &std::fs::DirEntry) -> std::io::Result<u32> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        Ok(std::fs::symlink_metadata(entry.path())?.file_attributes())
    }
    #[cfg(not(windows))]
    {
        let _ = entry;
        Ok(0)
    }
}

fn is_dangling_symlink_error(error: &std::io::Error) -> bool {
    if error.kind() == std::io::ErrorKind::NotFound {
        return true;
    }
    #[cfg(unix)]
    {
        matches!(error.raw_os_error(), Some(code) if code == libc::ELOOP || code == libc::ENOTDIR)
    }
    #[cfg(windows)]
    {
        // ERROR_CANT_RESOLVE_FILENAME: the reparse point target cannot be resolved.
        error.raw_os_error() == Some(1921)
    }
    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// Recursively scan `root` for media files (max depth 16, hidden files and
/// directories skipped, Windows hidden/system/reparse-point entries skipped
/// via file attributes, symlink cycles guarded via canonical visited
/// directories).
///
/// Dangling or unresolvable symbolic links are logged and skipped so one
/// broken link cannot block a scan. On Windows, per-entry/per-directory
/// `PermissionDenied` errors are logged and skipped so protected system
/// directories (such as `System Volume Information`) do not abort the scan.
/// On other platforms real directory read, traversal or metadata errors are
/// returned to the caller instead of yielding a partial result, so callers
/// must not synchronize a partial scan into the library database (which would
/// prune still-present items).
pub fn scan_library_folder(
    root: &Path,
    existing: &HashMap<String, ExistingMediaFingerprint>,
) -> Result<Vec<ScannedMediaItem>, CoreError> {
    if !root.is_dir() {
        return Err(CoreError::InvalidInput(format!(
            "library folder is not a directory: {}",
            root.display()
        )));
    }
    let mut visited: HashSet<PathBuf> = HashSet::new();
    let mut stack: Vec<(PathBuf, usize)> = vec![(root.to_path_buf(), 0)];
    let mut items: Vec<ScannedMediaItem> = Vec::new();

    while let Some((dir, depth)) = stack.pop() {
        let canonical_dir = match std::fs::canonicalize(&dir) {
            Ok(canonical_dir) => canonical_dir,
            Err(error) if directory_scan_error_is_tolerated(depth, &error) => {
                tracing::debug!(
                    %error,
                    path = %dir.display(),
                    "skipping inaccessible library directory during scan"
                );
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        if !visited.insert(canonical_dir) {
            continue;
        }
        let entries = match std::fs::read_dir(&dir) {
            Ok(entries) => entries,
            Err(error) if directory_scan_error_is_tolerated(depth, &error) => {
                tracing::debug!(
                    %error,
                    path = %dir.display(),
                    "skipping inaccessible library directory during scan"
                );
                continue;
            }
            Err(error) => return Err(error.into()),
        };
        let mut paths: Vec<(PathBuf, bool, bool)> = Vec::new();
        for entry in entries {
            let entry = match entry {
                Ok(entry) => entry,
                Err(error) if entry_scan_error_is_tolerated(&error) => {
                    tracing::debug!(
                        %error,
                        path = %dir.display(),
                        "skipping unreadable library entry during scan"
                    );
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            let path = entry.path();
            let name = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            let file_attributes = match entry_file_attributes(&entry) {
                Ok(file_attributes) => file_attributes,
                Err(error) if entry_scan_error_is_tolerated(&error) => {
                    tracing::debug!(
                        %error,
                        path = %path.display(),
                        "skipping inaccessible library entry during scan"
                    );
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            if should_skip_library_entry(&name, file_attributes) {
                continue;
            }
            let file_type = match entry.file_type() {
                Ok(file_type) => file_type,
                Err(error) if entry_scan_error_is_tolerated(&error) => {
                    tracing::debug!(
                        %error,
                        path = %path.display(),
                        "skipping unreadable library entry during scan"
                    );
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            paths.push((path, file_type.is_symlink(), file_type.is_dir()));
        }
        paths.sort_by(|a, b| a.0.cmp(&b.0));
        let mut child_dirs: Vec<PathBuf> = Vec::new();
        for (path, is_symlink, entry_is_dir) in paths {
            let metadata = if is_symlink {
                match std::fs::metadata(&path) {
                    Ok(metadata) => Some(metadata),
                    Err(error) if is_dangling_symlink_error(&error) => {
                        tracing::debug!(
                            %error,
                            path = %path.display(),
                            "skipping dangling symbolic link during library scan"
                        );
                        continue;
                    }
                    Err(error) if entry_scan_error_is_tolerated(&error) => {
                        tracing::debug!(
                            %error,
                            path = %path.display(),
                            "skipping inaccessible library entry during scan"
                        );
                        continue;
                    }
                    Err(error) => return Err(error.into()),
                }
            } else {
                None
            };
            let is_dir = metadata
                .as_ref()
                .map(std::fs::Metadata::is_dir)
                .unwrap_or(entry_is_dir);
            if is_dir {
                if depth + 1 > MAX_SCAN_DEPTH {
                    continue;
                }
                child_dirs.push(path);
                continue;
            }
            let Some(kind) = classify_media_path(&path) else {
                continue;
            };
            let metadata = match metadata {
                Some(metadata) => metadata,
                None => {
                    let metadata = match std::fs::metadata(&path) {
                        Ok(metadata) => metadata,
                        Err(error) if entry_scan_error_is_tolerated(&error) => {
                            tracing::debug!(
                                %error,
                                path = %path.display(),
                                "skipping inaccessible library entry during scan"
                            );
                            continue;
                        }
                        Err(error) => return Err(error.into()),
                    };
                    if !metadata.is_file() {
                        continue;
                    }
                    metadata
                }
            };
            if !metadata.is_file() {
                continue;
            }
            let file_size = Some(metadata.len());
            let modified_at = modified_at_millis(&metadata);
            let uri = MediaSource::LocalPath(path.clone()).storage_uri();
            match kind {
                MediaKind::Video => {
                    items.push(ScannedMediaItem {
                        uri,
                        title: fallback_title(&path),
                        artist: None,
                        album: None,
                        media_kind: MediaKind::Video,
                        duration_secs: None,
                        file_size,
                        modified_at,
                    });
                }
                MediaKind::Audio => {
                    let skip_parse = existing.get(&uri).is_some_and(|fingerprint| {
                        fingerprint.file_size == file_size && fingerprint.modified_at == modified_at
                    });
                    items.push(scan_audio_item(
                        &path,
                        uri,
                        file_size,
                        modified_at,
                        skip_parse,
                    ));
                }
            }
        }
        for child in child_dirs.into_iter().rev() {
            stack.push((child, depth + 1));
        }
    }
    items.sort_by(|a, b| a.uri.cmp(&b.uri));
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn silent_wav(path: &Path) {
        silent_wav_seconds(path, 0.1);
    }

    fn silent_wav_seconds(path: &Path, seconds: f32) {
        let sample_rate = 8_000u32;
        let frames = (sample_rate as f32 * seconds) as u32;
        let channels = 1u16;
        let bits = 16u16;
        let data_len = frames * channels as u32 * (bits as u32 / 8);
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_len).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&sample_rate.to_le_bytes());
        bytes.extend_from_slice(&(sample_rate * channels as u32 * 2).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_len.to_le_bytes());
        bytes.resize(44 + data_len as usize, 0);
        std::fs::write(path, bytes).unwrap();
    }

    #[test]
    fn scan_entry_policy_skips_hidden_system_and_reparse_entries() {
        assert!(should_skip_library_entry(".hidden", 0));
        assert!(should_skip_library_entry(
            "secret.mp4",
            SCAN_FILE_ATTRIBUTE_HIDDEN
        ));
        assert!(should_skip_library_entry(
            "System Volume Information",
            SCAN_FILE_ATTRIBUTE_SYSTEM | SCAN_FILE_ATTRIBUTE_HIDDEN
        ));
        assert!(should_skip_library_entry(
            "junction",
            SCAN_FILE_ATTRIBUTE_REPARSE_POINT
        ));
        assert!(!should_skip_library_entry("movie.mp4", 0));
        assert!(!should_skip_library_entry("sub", 0));
    }

    #[test]
    fn scan_error_policy_tolerates_windows_permission_denied_only() {
        use std::io::ErrorKind;
        assert!(should_tolerate_scan_error(
            true,
            ErrorKind::PermissionDenied
        ));
        assert!(!should_tolerate_scan_error(true, ErrorKind::NotFound));
        assert!(!should_tolerate_scan_error(true, ErrorKind::Other));
        assert!(!should_tolerate_scan_error(
            false,
            ErrorKind::PermissionDenied
        ));
        assert!(!should_tolerate_scan_error(false, ErrorKind::NotFound));
    }

    #[test]
    fn scan_error_policy_tolerates_direct_child_entry_errors_but_not_root_dir_errors() {
        use std::io::ErrorKind;
        // Direct children of the scan root have depth == 0; their per-entry
        // errors must still be skipped on Windows.
        assert!(should_tolerate_scan_failure(
            true,
            true,
            ScanErrorScope::Entry,
            ErrorKind::PermissionDenied
        ));
        assert!(should_tolerate_scan_failure(
            true,
            false,
            ScanErrorScope::Entry,
            ErrorKind::PermissionDenied
        ));
        // Opening the scan root directory remains fatal; child directories are
        // tolerated.
        assert!(!should_tolerate_scan_failure(
            true,
            true,
            ScanErrorScope::Directory,
            ErrorKind::PermissionDenied
        ));
        assert!(should_tolerate_scan_failure(
            true,
            false,
            ScanErrorScope::Directory,
            ErrorKind::PermissionDenied
        ));
        // Non-Windows platforms keep strict scan error propagation.
        assert!(!should_tolerate_scan_failure(
            false,
            false,
            ScanErrorScope::Entry,
            ErrorKind::PermissionDenied
        ));
    }

    #[test]
    fn classifies_video_and_audio_extensions() {
        assert_eq!(
            classify_media_path(Path::new("a.MP4")),
            Some(MediaKind::Video)
        );
        assert_eq!(
            classify_media_path(Path::new("a.mkv")),
            Some(MediaKind::Video)
        );
        assert_eq!(
            classify_media_path(Path::new("a.FLAC")),
            Some(MediaKind::Audio)
        );
        assert_eq!(
            classify_media_path(Path::new("a.m4a")),
            Some(MediaKind::Audio)
        );
        assert_eq!(
            classify_media_path(Path::new("a.CUE")),
            Some(MediaKind::Audio)
        );
        assert_eq!(classify_media_path(Path::new("a.txt")), None);
        assert_eq!(classify_media_path(Path::new("noext")), None);
    }

    #[test]
    fn scans_cue_sheets_with_album_title_and_performer() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        silent_wav(&root.join("album.wav"));
        std::fs::write(
            root.join("album.cue"),
            "PERFORMER \"Album Artist\"\nTITLE \"Album Title\"\nFILE \"album.wav\" WAVE\n\
             TRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
             TRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:00:05\n",
        )
        .unwrap();
        let items = scan_library_folder(root, &HashMap::new()).unwrap();
        let cue = items
            .iter()
            .find(|item| item.uri.ends_with("album.cue"))
            .expect("cue indexed");
        assert_eq!(cue.media_kind, MediaKind::Audio);
        assert_eq!(cue.title, "Album Title");
        assert_eq!(cue.artist.as_deref(), Some("Album Artist"));
        assert!(cue.duration_secs.unwrap() > 0.0);
    }

    #[test]
    fn scans_recursively_skips_hidden_dirs_and_extracts_audio_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("movie.mp4"), b"video").unwrap();
        std::fs::write(root.join("notes.txt"), b"text").unwrap();
        std::fs::create_dir(root.join("sub")).unwrap();
        silent_wav(&root.join("sub/song.wav"));
        std::fs::create_dir(root.join(".hidden")).unwrap();
        std::fs::write(root.join(".hidden/secret.mp4"), b"secret").unwrap();
        std::fs::write(root.join(".hidden.mp4"), b"hidden").unwrap();
        std::fs::write(root.join("sub/.hidden-song.wav"), b"hidden").unwrap();

        let items = scan_library_folder(root, &HashMap::new()).unwrap();
        assert_eq!(items.len(), 2);
        let movie = items
            .iter()
            .find(|item| item.media_kind == MediaKind::Video)
            .unwrap();
        assert_eq!(movie.title, "movie");
        assert_eq!(
            movie.uri,
            MediaSource::LocalPath(root.join("movie.mp4")).storage_uri()
        );
        assert!(movie.file_size.unwrap() > 0);
        assert!(movie.modified_at.is_some());
        let song = items
            .iter()
            .find(|item| item.media_kind == MediaKind::Audio)
            .unwrap();
        assert_eq!(song.title, "song");
        assert!(song.duration_secs.unwrap() > 0.0);
    }

    #[test]
    fn incremental_fingerprints_skip_audio_parse_and_preserve_marker() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        silent_wav(&root.join("song.wav"));
        let first = scan_library_folder(root, &HashMap::new()).unwrap();
        assert_eq!(first.len(), 1);
        let audio = &first[0];

        let mut existing = HashMap::new();
        existing.insert(
            audio.uri.clone(),
            ExistingMediaFingerprint {
                file_size: audio.file_size,
                modified_at: audio.modified_at,
            },
        );
        let second = scan_library_folder(root, &existing).unwrap();
        assert_eq!(second.len(), 1);
        assert_eq!(second[0].title, "");
        assert_eq!(second[0].artist, None);
        assert_eq!(second[0].album, None);
        assert_eq!(second[0].duration_secs, None);

        // A changed fingerprint parses again.
        let mut changed = existing;
        changed.get_mut(&audio.uri).unwrap().file_size = Some(999_999);
        let third = scan_library_folder(root, &changed).unwrap();
        assert_eq!(third[0].title, "song");
        assert!(third[0].duration_secs.unwrap() > 0.0);
    }

    #[cfg(unix)]
    #[test]
    fn symlink_cycles_are_ignored_and_missing_root_errors() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir(root.join("a")).unwrap();
        std::fs::write(root.join("a/clip.mkv"), b"x").unwrap();
        symlink(root, root.join("a/loop")).unwrap();
        let items = scan_library_folder(root, &HashMap::new()).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "clip");
        assert!(scan_library_folder(&root.join("missing"), &HashMap::new()).is_err());
    }

    #[test]
    fn max_depth_is_enforced() {
        let dir = tempfile::tempdir().unwrap();
        let mut path = dir.path().to_path_buf();
        for index in 0..18 {
            path = path.join(format!("d{index}"));
        }
        std::fs::create_dir_all(&path).unwrap();
        std::fs::write(path.join("deep.mp4"), b"x").unwrap();
        let items = scan_library_folder(dir.path(), &HashMap::new()).unwrap();
        assert!(items.is_empty());
    }

    #[test]
    fn multi_file_cue_reports_summed_album_duration() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        silent_wav_seconds(&root.join("01.wav"), 0.25);
        silent_wav_seconds(&root.join("02.wav"), 0.35);
        std::fs::write(
            root.join("album.cue"),
            "PERFORMER \"Album Artist\"\nTITLE \"Multi File Album\"\n\
             FILE \"01.wav\" WAVE\nTRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
             FILE \"02.wav\" WAVE\nTRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 00:00:00\n",
        )
        .unwrap();
        let items = scan_library_folder(root, &HashMap::new()).unwrap();
        let cue = items
            .iter()
            .find(|item| item.uri.ends_with("album.cue"))
            .expect("cue indexed");
        let first = crate::metadata::extract_audio_metadata(&root.join("01.wav"))
            .unwrap()
            .duration_secs;
        let second = crate::metadata::extract_audio_metadata(&root.join("02.wav"))
            .unwrap()
            .duration_secs;
        let duration = cue.duration_secs.expect("album duration");
        assert!(
            (duration - (first + second)).abs() < 0.05,
            "expected {duration} ~= {}",
            first + second
        );
        assert!(duration > 0.5);
    }

    #[cfg(unix)]
    #[test]
    fn directory_iteration_and_metadata_errors_fail_scan_instead_of_pruning() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(root.join("keep.mp4"), b"keep").unwrap();
        std::fs::create_dir(root.join("locked")).unwrap();
        std::fs::write(root.join("locked/inside.mp4"), b"inside").unwrap();
        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o000))
            .unwrap();
        let readable = std::fs::read_dir(root.join("locked")).is_ok();
        let scan = scan_library_folder(root, &HashMap::new());
        std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        if !readable {
            assert!(scan.is_err(), "unreadable directory must fail scan");
        }

        // A dangling media symlink is skipped and valid siblings still scan.
        let broken_dir = tempfile::tempdir().unwrap();
        let root = broken_dir.path();
        std::fs::write(root.join("valid.mp4"), b"valid").unwrap();
        symlink(root.join("missing-target"), root.join("broken.mp4")).unwrap();
        let items = scan_library_folder(root, &HashMap::new()).unwrap();
        assert_eq!(items.len(), 1);
        assert!(items[0].uri.ends_with("valid.mp4"));
    }

    #[cfg(unix)]
    #[test]
    fn dangling_symlinks_are_skipped_and_valid_media_symlinks_index() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let targets = tempfile::tempdir().unwrap();
        silent_wav(&targets.path().join("linked.wav"));
        let nested_targets = tempfile::tempdir().unwrap();
        silent_wav(&nested_targets.path().join("nested.wav"));
        std::fs::write(root.join("local.mp4"), b"local").unwrap();

        // Dangling links: media, non-media, and a directory link.
        symlink(root.join("missing-video.mp4"), root.join("broken.mp4")).unwrap();
        symlink(root.join("missing-notes.txt"), root.join("broken.txt")).unwrap();
        symlink(root.join("missing-dir"), root.join("broken-dir")).unwrap();

        // Valid symlinks to a media file and a directory containing valid media.
        symlink(targets.path().join("linked.wav"), root.join("linked.wav")).unwrap();
        symlink(nested_targets.path(), root.join("linked-dir")).unwrap();

        let items = scan_library_folder(root, &HashMap::new()).unwrap();
        let uris: Vec<&str> = items.iter().map(|item| item.uri.as_str()).collect();
        assert_eq!(items.len(), 3, "unexpected items: {uris:?}");
        assert!(
            items.iter().any(
                |item| item.uri == MediaSource::LocalPath(root.join("local.mp4")).storage_uri()
            )
        );
        assert!(items.iter().any(|item| {
            item.uri == MediaSource::LocalPath(targets.path().join("linked.wav")).storage_uri()
        }));
        assert!(items.iter().any(|item| {
            item.uri
                == MediaSource::LocalPath(nested_targets.path().join("nested.wav")).storage_uri()
        }));
    }
}
