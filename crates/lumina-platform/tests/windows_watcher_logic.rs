//! Linux-runnable tests for the pure logic of the Windows library folder
//! watcher (`crates/lumina-platform/src/windows/watcher_logic.rs`).

#[path = "../src/windows/watcher_logic.rs"]
mod watcher_logic;

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use watcher_logic::{
    DEFAULT_DEBOUNCE, Debounce, MIN_TICK_WAIT, WatchEventKind, is_hidden_watch_path,
    path_is_under_root, path_triggers_watch_rescan, record_event_changes, roots_for_path,
};

fn p(path: &str) -> PathBuf {
    PathBuf::from(path)
}

#[test]
fn debounce_resets_quiet_window_and_flushes_once_after_quiet_period() {
    assert_eq!(DEFAULT_DEBOUNCE, Duration::from_millis(1500));
    let base = Instant::now();
    let mut debounce = Debounce::new(DEFAULT_DEBOUNCE);
    let root = p(r"C:\Music");
    debounce.record(root.clone(), base);
    debounce.record(root.clone(), base + Duration::from_millis(1000));

    // The original deadline elapsed, but the second event reset it.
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
        debounce.next_wait(base + Duration::from_millis(1550)),
        Some(Duration::from_millis(950))
    );
    // Already-due deadlines use the minimal timer wait instead of zero.
    assert_eq!(
        debounce.next_wait(base + Duration::from_millis(3000)),
        Some(MIN_TICK_WAIT)
    );
    assert_eq!(
        debounce.take_due(base + Duration::from_millis(2500)),
        vec![root.clone()]
    );
    assert!(debounce.is_empty());
    assert_eq!(debounce.next_deadline(), None);
    assert_eq!(debounce.next_wait(base), None);
    assert!(debounce.take_due(base + Duration::from_secs(10)).is_empty());
}

#[test]
fn debounce_tracks_independent_folders_and_sorts_due_roots() {
    let base = Instant::now();
    let mut debounce = Debounce::new(Duration::from_millis(1500));
    debounce.record(p(r"C:\b"), base + Duration::from_millis(500));
    debounce.record(p(r"C:\a"), base);
    debounce.record(p(r"C:\a"), base + Duration::from_millis(100));

    assert_eq!(
        debounce.next_deadline(),
        Some(base + Duration::from_millis(1600))
    );
    assert_eq!(
        debounce.take_due(base + Duration::from_millis(1600)),
        vec![p(r"C:\a")]
    );
    assert_eq!(
        debounce.next_deadline(),
        Some(base + Duration::from_millis(2000))
    );
    assert_eq!(
        debounce.take_due(base + Duration::from_millis(2000)),
        vec![p(r"C:\b")]
    );
    assert!(debounce.is_empty());
}

#[test]
fn changed_paths_map_to_owning_windows_roots_case_insensitively() {
    let roots = vec![
        p(r"C:\Music"),
        p(r"C:\Music\Movies"),
        p(r"C:\MusicVideos"),
        p(r"D:\Media"),
    ];

    assert_eq!(
        roots_for_path(Path::new(r"c:\music\song.FLAC"), &roots),
        vec![p(r"C:\Music")]
    );
    assert_eq!(
        roots_for_path(Path::new("C:/Music/Movies/Album/clip.mkv"), &roots),
        vec![p(r"C:\Music"), p(r"C:\Music\Movies")]
    );
    assert_eq!(
        roots_for_path(Path::new(r"C:\MusicVideos\clip.mp4"), &roots),
        vec![p(r"C:\MusicVideos")]
    );
    assert_eq!(
        roots_for_path(Path::new(r"c:/MUSIC"), &roots),
        vec![p(r"C:\Music")]
    );
    assert_eq!(
        roots_for_path(Path::new(r"E:\Other\clip.mp4"), &roots),
        Vec::<PathBuf>::new()
    );
    // Prefix boundaries must respect path separators.
    assert_eq!(
        roots_for_path(Path::new(r"C:\Musi\clip.mp4"), &roots),
        Vec::<PathBuf>::new()
    );
    assert!(!path_is_under_root(
        Path::new(r"C:\Music2\clip.mp4"),
        Path::new(r"C:\Music")
    ));
}

#[test]
fn changed_paths_handle_trailing_separators_roots_unc_and_verbatim_paths() {
    assert!(path_is_under_root(
        Path::new(r"C:\Music\song.mp3"),
        Path::new(r"C:\Music\")
    ));
    assert!(path_is_under_root(
        Path::new(r"C:\song.mp3"),
        Path::new(r"C:\")
    ));
    assert!(!path_is_under_root(
        Path::new(r"D:\song.mp3"),
        Path::new(r"C:\")
    ));
    assert!(path_is_under_root(
        Path::new(r"\\SERVER\SHARE\Music\Clip.mp4"),
        Path::new(r"\\server\share\music")
    ));
    assert!(path_is_under_root(
        Path::new(r"\\?\C:\Music\Clip.mp4"),
        Path::new(r"\\?\C:\Music")
    ));
    assert!(path_is_under_root(
        Path::new(r"C:\Music\Clip.mp4"),
        Path::new("")
    ));
}

#[test]
fn hidden_files_and_folders_relative_to_root_are_ignored() {
    let root = Path::new(r"C:\Music");
    assert!(is_hidden_watch_path(
        Path::new(r"C:\Music\.hidden.mp4"),
        root
    ));
    assert!(is_hidden_watch_path(
        Path::new(r"C:\Music\.git\objects\ab"),
        root
    ));
    assert!(is_hidden_watch_path(
        Path::new(r"C:\Music\Albums\.stfolder"),
        root
    ));
    assert!(is_hidden_watch_path(
        Path::new("C:/Music/.trash/song.mp3"),
        root
    ));
    assert!(!is_hidden_watch_path(
        Path::new(r"C:\Music\visible.mp4"),
        root
    ));
    assert!(!is_hidden_watch_path(root, root));

    // A watched root whose own path contains a hidden component still accepts
    // normal media changes below it.
    let hidden_root = Path::new(r"C:\Users\me\.cache\Music");
    assert!(!is_hidden_watch_path(
        Path::new(r"C:\Users\me\.cache\Music\song.flac"),
        hidden_root
    ));
    assert!(is_hidden_watch_path(
        Path::new(r"C:\Users\me\.cache\Music\.trash\song.flac"),
        hidden_root
    ));
}

#[test]
fn normalized_event_kinds_filter_like_the_shared_watcher() {
    let root = Path::new(r"C:\Music");
    let media = Path::new(r"C:\Music\song.mp4");
    let text = Path::new(r"C:\Music\notes.txt");
    let folder = Path::new(r"C:\Music\New Album");
    let hidden_media = Path::new(r"C:\Music\.hidden.mp4");

    // Read access never triggers, even for media.
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::ACCESS,
        media,
        root,
        true,
        false
    ));
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::ACCESS,
        folder,
        root,
        false,
        true
    ));

    // Close-for-write triggers only visible media files.
    assert!(path_triggers_watch_rescan(
        WatchEventKind::CLOSE_WRITE,
        media,
        root,
        true,
        false
    ));
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::CLOSE_WRITE,
        text,
        root,
        false,
        false
    ));
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::CLOSE_WRITE,
        hidden_media,
        root,
        true,
        false
    ));

    // Structural folder/rename/removal events trigger non-media paths too.
    assert!(path_triggers_watch_rescan(
        WatchEventKind::STRUCTURAL,
        folder,
        root,
        false,
        false
    ));
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::STRUCTURAL,
        Path::new(r"C:\Music\.git"),
        root,
        false,
        true
    ));

    // Create/modify/remove-file events trigger media or directories.
    assert!(path_triggers_watch_rescan(
        WatchEventKind::DIR_OR_MEDIA,
        media,
        root,
        true,
        false
    ));
    assert!(path_triggers_watch_rescan(
        WatchEventKind::DIR_OR_MEDIA,
        folder,
        root,
        false,
        true
    ));
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::DIR_OR_MEDIA,
        text,
        root,
        false,
        false
    ));
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::DIR_OR_MEDIA,
        Path::new(r"C:\Music\.staging\new.txt"),
        root,
        false,
        true
    ));

    // Plain modify/other events trigger only media paths.
    assert!(path_triggers_watch_rescan(
        WatchEventKind::NONE,
        media,
        root,
        true,
        false
    ));
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::NONE,
        folder,
        root,
        false,
        true
    ));
    assert!(!path_triggers_watch_rescan(
        WatchEventKind::NONE,
        text,
        root,
        false,
        false
    ));
}

#[test]
fn record_event_changes_handles_rescan_mapping_and_shared_media_policy() {
    let now = Instant::now();
    let outer = p(r"C:\Media");
    let nested = p(r"C:\Media\Movies");
    let music = p(r"C:\Music");
    let roots = vec![outer.clone(), nested.clone(), music.clone()];

    // Rescan schedules every watched root even without paths.
    let mut debounce = Debounce::new(Duration::from_millis(100));
    record_event_changes(
        WatchEventKind::RESCAN,
        &[],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(100)),
        vec![outer.clone(), nested.clone(), music.clone()]
    );

    // A capitalised media extension inside a nested folder maps to both roots.
    let mut debounce = Debounce::new(Duration::from_millis(100));
    record_event_changes(
        WatchEventKind::DIR_OR_MEDIA,
        &[p(r"c:\media\movies\Clip.MKV")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(100)),
        vec![outer.clone(), nested.clone()]
    );

    // Non-media files are ignored unless the event kind or directory flag says
    // otherwise.
    let mut debounce = Debounce::new(Duration::from_millis(100));
    record_event_changes(
        WatchEventKind::DIR_OR_MEDIA,
        &[p(r"C:\Media\notes.txt")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    assert!(debounce.is_empty());

    // Structural directory events trigger without a media extension.
    record_event_changes(
        WatchEventKind::STRUCTURAL,
        &[p(r"C:\Music\New Album")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(100)),
        vec![music.clone()]
    );

    // Directory fallback is honoured when the caller reports a directory.
    let directories: BTreeSet<PathBuf> = [p(r"C:\Music\New Album")].into_iter().collect();
    let mut debounce = Debounce::new(Duration::from_millis(100));
    record_event_changes(
        WatchEventKind::DIR_OR_MEDIA,
        &[p(r"C:\Music\New Album")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |path| directories.contains(path),
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(100)),
        vec![music]
    );

    // Hidden media and non-close-write access events never schedule a rescan.
    let mut debounce = Debounce::new(Duration::from_millis(100));
    record_event_changes(
        WatchEventKind::DIR_OR_MEDIA,
        &[p(r"C:\Media\Movies\.hidden.mp4")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    record_event_changes(
        WatchEventKind::ACCESS,
        &[p(r"C:\Media\Movies\clip.mkv")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    assert!(debounce.is_empty());
}

#[test]
fn p1_library_changes_batch_per_root_and_nested_roots_once() {
    let now = Instant::now();
    let outer = p(r"C:\Media");
    let nested = p(r"C:\Media\Music");
    let roots = vec![outer.clone(), nested.clone()];

    let mut debounce = Debounce::new(Duration::from_millis(1500));
    record_event_changes(
        WatchEventKind::CLOSE_WRITE,
        &[
            p(r"c:/media/music/new song.flac"),
            p(r"C:/Media/Music/Second.mp4"),
            p(r"C:\Media\notes.txt"),
            p(r"C:\Media\.cache\hidden.mp4"),
        ],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    // Both media writes map to the nested and outer roots once each; non-media
    // and hidden paths are ignored.
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(1500)),
        vec![outer.clone(), nested.clone()]
    );
    assert!(debounce.is_empty());

    // A structural later event resets the quiet deadline for the owning roots
    // and they are emitted once when the debounce finally expires.
    let mut debounce = Debounce::new(Duration::from_millis(1500));
    record_event_changes(
        WatchEventKind::DIR_OR_MEDIA,
        &[p(r"C:\Media\Music\Album\01.mkv")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    record_event_changes(
        WatchEventKind::STRUCTURAL,
        &[p(r"C:\Media\Music\Album")],
        &roots,
        &mut debounce,
        now + Duration::from_millis(500),
        lumina_core::is_media_path,
        |_| false,
    );
    assert!(
        debounce
            .take_due(now + Duration::from_millis(1500))
            .is_empty()
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(2000)),
        vec![outer, nested]
    );

    // Rescan schedules every configured root; an empty watch list schedules
    // nothing.
    let mut debounce = Debounce::new(Duration::from_millis(100));
    record_event_changes(
        WatchEventKind::RESCAN,
        &[],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(100)),
        vec![p(r"C:\Media"), p(r"C:\Media\Music")]
    );
    let mut empty = Debounce::new(Duration::from_millis(100));
    record_event_changes(
        WatchEventKind::RESCAN,
        &[],
        &[],
        &mut empty,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    assert!(empty.is_empty());
}

#[test]
fn p1_windows_path_normalization_is_separator_and_case_insensitive() {
    assert!(path_is_under_root(
        Path::new(r"c:\MEDIA\\Movies//Clip.MKV"),
        Path::new(r"C:/media/movies")
    ));
    assert!(path_is_under_root(
        Path::new(r"C:\Media\Movies"),
        Path::new(r"c:/media/MOVIES/")
    ));
    assert!(path_is_under_root(
        Path::new(r"C:\Media\Movies"),
        Path::new("")
    ));
    assert!(!path_is_under_root(
        Path::new(r"C:\Media\Movies2"),
        Path::new(r"C:\Media\Movies")
    ));

    // Root mapping preserves configured order and duplicate entries.
    assert_eq!(
        roots_for_path(
            Path::new(r"c:\media\movies\Clip.mkv"),
            &[
                p(r"C:\Media"),
                p(r"D:\Other"),
                p(r"C:\Media\Movies"),
                p(r"C:\Media"),
            ]
        ),
        vec![p(r"C:\Media"), p(r"C:\Media\Movies"), p(r"C:\Media")]
    );

    // Hidden components are only rejected below the watched root, not because
    // the root path itself contains a dot-prefixed directory.
    assert!(is_hidden_watch_path(
        Path::new(r"C:\Media\Movies\.cache\Clip.mkv"),
        Path::new(r"C:\Media")
    ));
    assert!(!is_hidden_watch_path(
        Path::new(r"C:\Users\me\.cache\Music\Clip.mkv"),
        Path::new(r"C:\Users\me\.cache\Music")
    ));
    assert!(!is_hidden_watch_path(
        Path::new(r"C:\Media\Movies\\Clip.mkv"),
        Path::new(r"C:\Media")
    ));
}

#[test]
fn p2_library_scan_and_watch_events_refresh_roots_once_per_quiet_window() {
    let now = Instant::now();
    let local = p(r"C:\Users\me\媒体库");
    let nested = p(r"C:\Users\me\媒体库\Movies");
    let unc = p(r"\\NAS\Media\Music");
    let roots = vec![local.clone(), nested.clone(), unc.clone()];
    let directories: BTreeSet<PathBuf> = [p(r"C:\Users\me\媒体库\Movies\New Season")]
        .into_iter()
        .collect();

    // A media write in a nested non-ASCII folder maps to both local roots; a
    // new directory event uses the directory fallback; a UNC write maps to the
    // UNC root. Access, hidden and non-media changes are ignored.
    let mut debounce = Debounce::new(Duration::from_millis(1500));
    record_event_changes(
        WatchEventKind::CLOSE_WRITE,
        &[p(r"c:\users\me\媒体库\movies\Holiday\New Clip.MP4")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    record_event_changes(
        WatchEventKind::DIR_OR_MEDIA,
        &[p(r"C:\Users\me\媒体库\Movies\New Season")],
        &roots,
        &mut debounce,
        now + Duration::from_millis(200),
        lumina_core::is_media_path,
        |path| directories.contains(path),
    );
    record_event_changes(
        WatchEventKind::CLOSE_WRITE,
        &[p(r"\\nas\media\music\Album\Track.FLAC")],
        &roots,
        &mut debounce,
        now + Duration::from_millis(400),
        lumina_core::is_media_path,
        |_| false,
    );
    record_event_changes(
        WatchEventKind::ACCESS,
        &[p(r"C:\Users\me\媒体库\Movies\Holiday\New Clip.MP4")],
        &roots,
        &mut debounce,
        now + Duration::from_millis(500),
        lumina_core::is_media_path,
        |_| false,
    );
    record_event_changes(
        WatchEventKind::CLOSE_WRITE,
        &[
            p(r"C:\Users\me\媒体库\notes.txt"),
            p(r"C:\Users\me\媒体库\.hidden\song.mp3"),
        ],
        &roots,
        &mut debounce,
        now + Duration::from_millis(600),
        lumina_core::is_media_path,
        |_| false,
    );

    // Local roots were last touched at +200ms and UNC at +400ms; each root is
    // emitted exactly once after its own quiet window expires.
    assert!(
        debounce
            .take_due(now + Duration::from_millis(1699))
            .is_empty()
    );
    let local_due = debounce.take_due(now + Duration::from_millis(1700));
    assert_eq!(local_due.len(), 2);
    assert_eq!(
        local_due.into_iter().collect::<BTreeSet<_>>(),
        [local.clone(), nested.clone()]
            .into_iter()
            .collect::<BTreeSet<_>>()
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(1900)),
        vec![unc.clone()]
    );
    assert!(debounce.is_empty());

    // Removing or renaming the watched root folder itself still schedules a
    // rescan so the UI can drop stale library entries.
    let mut debounce = Debounce::new(Duration::from_millis(1500));
    record_event_changes(
        WatchEventKind::STRUCTURAL,
        std::slice::from_ref(&local),
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| true,
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(1500)),
        vec![local.clone()]
    );

    // A rescan event before the quiet window resets every root and they emit
    // once together at the new deadline.
    let mut debounce = Debounce::new(Duration::from_millis(1500));
    record_event_changes(
        WatchEventKind::STRUCTURAL,
        &[p(r"C:\Users\me\媒体库\Movies\Old Folder")],
        &roots,
        &mut debounce,
        now,
        lumina_core::is_media_path,
        |_| false,
    );
    record_event_changes(
        WatchEventKind::RESCAN,
        &[],
        &roots,
        &mut debounce,
        now + Duration::from_millis(300),
        lumina_core::is_media_path,
        |_| false,
    );
    assert!(
        debounce
            .take_due(now + Duration::from_millis(1500))
            .is_empty()
    );
    let all_due = debounce.take_due(now + Duration::from_millis(1800));
    assert_eq!(all_due.len(), 3);
    // `PathBuf` ordering differs between Windows (component/prefix-aware)
    // and Unix (byte-wise), so compare the emitted roots as a set while still
    // asserting each root is emitted exactly once.
    assert_eq!(
        all_due.into_iter().collect::<BTreeSet<_>>(),
        [local, nested, unc].into_iter().collect::<BTreeSet<_>>()
    );
}

#[test]
fn p3_hidden_and_system_file_attributes_are_ignored() {
    use watcher_logic::{
        FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_SYSTEM, WatchPathInfo,
        is_hidden_or_system_attributes, path_triggers_watch_rescan_with_attributes,
        record_event_changes_with_attributes,
    };

    assert_eq!(FILE_ATTRIBUTE_HIDDEN, 0x0000_0002);
    assert_eq!(FILE_ATTRIBUTE_SYSTEM, 0x0000_0004);
    assert!(is_hidden_or_system_attributes(FILE_ATTRIBUTE_HIDDEN));
    assert!(is_hidden_or_system_attributes(FILE_ATTRIBUTE_SYSTEM));
    assert!(is_hidden_or_system_attributes(
        FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM | 0x20
    ));
    assert!(!is_hidden_or_system_attributes(0));
    assert!(!is_hidden_or_system_attributes(0x20)); // FILE_ATTRIBUTE_ARCHIVE

    let root = Path::new(r"C:\Music");
    let media = Path::new(r"C:\Music\hidden.mp4");
    let folder = Path::new(r"C:\Music\System Volume Information");
    assert!(path_triggers_watch_rescan_with_attributes(
        WatchEventKind::CLOSE_WRITE,
        media,
        root,
        0x20,
        true,
        false
    ));
    for attributes in [
        FILE_ATTRIBUTE_HIDDEN,
        FILE_ATTRIBUTE_SYSTEM,
        FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM,
    ] {
        assert!(!path_triggers_watch_rescan_with_attributes(
            WatchEventKind::CLOSE_WRITE,
            media,
            root,
            attributes,
            true,
            false
        ));
        assert!(!path_triggers_watch_rescan_with_attributes(
            WatchEventKind::STRUCTURAL,
            folder,
            root,
            attributes,
            false,
            true
        ));
        assert!(!path_triggers_watch_rescan_with_attributes(
            WatchEventKind::DIR_OR_MEDIA,
            folder,
            root,
            attributes,
            false,
            true
        ));
    }
    // Explicit rescan events still schedule every watched root.
    assert!(path_triggers_watch_rescan_with_attributes(
        WatchEventKind::RESCAN,
        media,
        root,
        FILE_ATTRIBUTE_HIDDEN,
        true,
        false
    ));

    // The Windows watcher resolves attributes per (path, root); inject a
    // deterministic resolver to prove hidden event paths are filtered while
    // visible siblings still trigger both nested roots once.
    let now = Instant::now();
    let outer = p(r"C:\Media");
    let nested = p(r"C:\Media\Movies");
    let roots = vec![outer.clone(), nested.clone()];
    let mut debounce = Debounce::new(Duration::from_millis(100));
    record_event_changes_with_attributes(
        WatchEventKind::CLOSE_WRITE,
        &[
            p(r"C:\Media\Movies\hidden.mp4"),
            p(r"C:\Media\Movies\visible.mp4"),
        ],
        &roots,
        &mut debounce,
        now,
        |path, _root| WatchPathInfo {
            attributes: if path.ends_with("hidden.mp4") {
                FILE_ATTRIBUTE_HIDDEN
            } else {
                0x20
            },
            is_media: lumina_core::is_media_path(path),
            is_dir: false,
        },
    );
    assert_eq!(
        debounce.take_due(now + Duration::from_millis(100)),
        vec![outer, nested]
    );
}
