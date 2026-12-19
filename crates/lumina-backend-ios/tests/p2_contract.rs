use std::fs;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use lumina_backend_ios::{
    BridgeActionOutcome, BridgeEvent, BridgeEventsResponse, BridgeSnapshot, IosBackend,
    execute_host_action, parse_bridge_action,
};
use lumina_core::{
    Config, LibraryDb, MediaSource, PlaybackBackend, PlaybackController, QueueSortBy, RepeatMode,
};
use serde_json::{Value, json};
use tempfile::TempDir;

fn controller(backend: &Arc<IosBackend>) -> PlaybackController {
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    PlaybackController::new(
        backend_trait,
        LibraryDb::open_in_memory().unwrap(),
        Config::default(),
    )
}

fn dispatch(
    controller: &mut PlaybackController,
    backend: &IosBackend,
    action: Value,
) -> BridgeActionOutcome {
    let parsed = parse_bridge_action(&action.to_string()).unwrap();
    execute_host_action(controller, backend, parsed)
}

fn has_osd_key(outcome: &BridgeActionOutcome, key: &str) -> bool {
    outcome.events.iter().any(|event| {
        matches!(
            event,
            BridgeEvent::Osd { i18n_key: Some(found), .. } if found == key
        )
    })
}

fn write_file(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
}

fn seed_library(
    controller: &mut PlaybackController,
    backend: &IosBackend,
    root: &Path,
) -> (i64, Vec<String>) {
    let added = dispatch(
        controller,
        backend,
        json!({"action": "add_library_folder", "path": root.to_string_lossy()}),
    );
    assert!(has_osd_key(&added, "OsdLibraryFolderAdded"));
    assert!(added.events.contains(&BridgeEvent::LibraryChanged));
    let folders = added.library_folders.expect("folder list returned");
    assert_eq!(folders.len(), 1);
    let folder_id = folders[0].id;
    assert_eq!(
        folders[0].path,
        fs::canonicalize(root).unwrap().to_string_lossy()
    );
    let scanned = dispatch(controller, backend, json!({"action": "scan_library"}));
    assert!(has_osd_key(&scanned, "OsdLibraryScanComplete"));
    let folders = scanned.library_folders.expect("folder list after scan");
    assert_eq!(folders[0].id, folder_id);
    assert_eq!(folders[0].item_count, 2);
    let uris = controller
        .library_items(None, "")
        .into_iter()
        .map(|item| item.uri)
        .collect();
    (folder_id, uris)
}

#[test]
fn library_folders_scan_filtered_queries_and_probe_updates() {
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller(&backend);
    let temp = TempDir::new().unwrap();
    write_file(&temp.path().join("ClipB.mp4"), b"video-b");
    write_file(&temp.path().join("Album/Song.wav"), b"audio");
    write_file(&temp.path().join(".hidden.mp4"), b"hidden");
    write_file(&temp.path().join("notes.txt"), b"not media");

    let (folder_id, uris) = seed_library(&mut controller, &backend, temp.path());
    assert_eq!(uris.len(), 2);

    // Default query: title ascending, 2 items.
    let page = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library"}),
    )
    .library_page
    .expect("library page");
    assert_eq!(page.total, 2);
    assert_eq!(page.items.len(), 2);
    assert_eq!(page.items[0].title, "ClipB");
    assert_eq!(page.items[1].title, "Song");
    assert_eq!(page.limit, 100);
    assert_eq!(page.offset, 0);

    // Media-kind filter.
    let videos = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "kind": "video"}),
    )
    .library_page
    .unwrap();
    assert_eq!(videos.total, 1);
    assert_eq!(videos.items[0].title, "ClipB");
    let audios = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "kind": "audio"}),
    )
    .library_page
    .unwrap();
    assert_eq!(audios.total, 1);
    assert_eq!(audios.items[0].title, "Song");

    // Search query + sort orders.
    let search = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "query": "song"}),
    )
    .library_page
    .unwrap();
    assert_eq!(search.total, 1);
    assert_eq!(search.items[0].title, "Song");
    let desc = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "sort_by": "title_desc"}),
    )
    .library_page
    .unwrap();
    assert_eq!(desc.items[0].title, "Song");
    assert_eq!(desc.items[1].title, "ClipB");

    // Paging beyond the first row.
    let paged = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "offset": 1, "limit": 1}),
    )
    .library_page
    .unwrap();
    assert_eq!(paged.total, 2);
    assert_eq!(paged.items.len(), 1);
    assert_eq!(paged.items[0].title, "Song");
    assert_eq!(paged.offset, 1);
    assert_eq!(paged.limit, 1);

    // Watched + tag filters are applied before paging.
    let video_uri = uris
        .iter()
        .find(|uri| uri.ends_with("ClipB.mp4"))
        .unwrap()
        .clone();
    controller
        .db()
        .save_position(&video_uri, "ClipB", 30.0, 100.0, None, None, None)
        .unwrap();
    controller.db().mark_watched(&video_uri).unwrap();
    controller.db().add_tag(&video_uri, "FavouriteTag").unwrap();
    let filtered = dispatch(
        &mut controller,
        &backend,
        json!({
            "action": "query_library",
            "watched": "watched",
            "tag": "favouritetag"
        }),
    )
    .library_page
    .unwrap();
    assert_eq!(filtered.total, 1);
    assert_eq!(filtered.items.len(), 1);
    assert!(filtered.items[0].watched);
    assert!(!filtered.items[0].favorite);
    assert_eq!(filtered.items[0].tags, vec!["FavouriteTag"]);
    assert!(filtered.items[0].progress > 0.29 && filtered.items[0].progress < 0.31);
    assert_eq!(filtered.tags, vec!["FavouriteTag"]);

    let unwatched = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "watched": "unwatched"}),
    )
    .library_page
    .unwrap();
    assert_eq!(unwatched.total, 1);
    assert_eq!(unwatched.items[0].title, "Song");

    // Missing metadata query + stale-safe probe update.
    let missing = dispatch(
        &mut controller,
        &backend,
        json!({"action": "missing_video_metadata", "limit": 5}),
    )
    .library_page
    .unwrap();
    assert!(missing.missing_metadata);
    assert_eq!(missing.items.len(), 1);
    assert_eq!(missing.items[0].title, "ClipB");
    let expected_modified_at = missing.items[0].modified_at;
    let probe = dispatch(
        &mut controller,
        &backend,
        json!({
            "action": "update_probed_video_metadata",
            "uri": video_uri,
            "expected_modified_at": expected_modified_at,
            "duration_secs": 120.0,
            "video_width": 640,
            "video_height": 360
        }),
    );
    assert_eq!(probe.metadata_outcome.as_deref(), Some("updated"));
    assert!(probe.events.contains(&BridgeEvent::LibraryChanged));
    let duration_desc = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "sort_by": "duration_desc"}),
    )
    .library_page
    .unwrap();
    assert_eq!(duration_desc.items[0].title, "ClipB");
    assert_eq!(duration_desc.items[0].duration_secs, Some(120.0));
    assert_eq!(duration_desc.items[0].video_width, Some(640));
    let missing_after = dispatch(
        &mut controller,
        &backend,
        json!({"action": "missing_video_metadata"}),
    )
    .library_page
    .unwrap();
    assert!(missing_after.items.is_empty());

    let duration_asc = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "sort_by": "duration_asc"}),
    )
    .library_page
    .unwrap();
    assert_eq!(duration_asc.items.len(), 2);
    assert_eq!(duration_asc.items[0].title, "ClipB");
    let recently_added = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library", "sort_by": "recently_added"}),
    )
    .library_page
    .unwrap();
    assert_eq!(recently_added.items.len(), 2);

    // Remove folder cascades items and folder counts.
    let removed = dispatch(
        &mut controller,
        &backend,
        json!({"action": "remove_library_folder", "id": folder_id}),
    );
    assert!(removed.events.contains(&BridgeEvent::LibraryChanged));
    assert!(removed.library_folders.unwrap().is_empty());
    let empty = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library"}),
    )
    .library_page
    .unwrap();
    assert_eq!(empty.total, 0);
    assert!(empty.items.is_empty());
}

#[test]
fn history_resume_rules_delete_clear_and_recent_in_progress() {
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller(&backend);

    let entries = [
        ("/sandbox/resumable.mp4", 30.0, 100.0),
        ("/sandbox/near-start.mp4", 4.0, 100.0),
        ("/sandbox/near-end.mp4", 95.0, 100.0),
        ("https://example.invalid/unknown-duration.m3u8", 10.0, 0.0),
    ];
    for (uri, position, duration) in entries {
        controller.db().record_play(uri, uri, duration).unwrap();
        controller
            .db()
            .save_position(uri, uri, position, duration, None, None, None)
            .unwrap();
        std::thread::sleep(Duration::from_millis(3));
    }

    let history = dispatch(
        &mut controller,
        &backend,
        json!({"action": "list_history", "limit": 10}),
    )
    .history
    .expect("history list");
    assert_eq!(history.len(), 4);
    // Newest first (last recorded entry).
    assert_eq!(
        history[0].uri,
        "https://example.invalid/unknown-duration.m3u8"
    );
    let near_start = history
        .iter()
        .find(|entry| entry.uri == "/sandbox/near-start.mp4")
        .unwrap();
    assert!(!near_start.resumable);
    let near_end = history
        .iter()
        .find(|entry| entry.uri == "/sandbox/near-end.mp4")
        .unwrap();
    assert!(!near_end.resumable);
    let resumable = history
        .iter()
        .find(|entry| entry.uri == "/sandbox/resumable.mp4")
        .unwrap();
    assert!(resumable.resumable);
    assert!((resumable.progress - 0.3).abs() < 0.01);
    assert!(history[0].resumable);
    assert!(history[0].to_mobile_entry().validate().is_ok());

    // Recent in-progress excludes first-5s and last-10s entries and keeps
    // newest-first ordering.
    let recent = dispatch(
        &mut controller,
        &backend,
        json!({"action": "recent_in_progress", "limit": 10}),
    )
    .history
    .expect("recent in progress");
    let recent_uris: Vec<&str> = recent.iter().map(|entry| entry.uri.as_str()).collect();
    assert_eq!(
        recent_uris,
        vec![
            "https://example.invalid/unknown-duration.m3u8",
            "/sandbox/resumable.mp4"
        ]
    );
    // Snapshot projection exposes the same recent in-progress entries.
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    )
    .with_p2_projection(&controller);
    assert_eq!(snapshot.recent_in_progress.len(), 2);

    let deleted = dispatch(
        &mut controller,
        &backend,
        json!({"action": "delete_history", "uri": "/sandbox/near-start.mp4"}),
    );
    assert!(deleted.events.contains(&BridgeEvent::HistoryChanged));
    let after_delete = dispatch(&mut controller, &backend, json!({"action": "list_history"}))
        .history
        .unwrap();
    assert_eq!(after_delete.len(), 3);
    assert!(
        after_delete
            .iter()
            .all(|entry| entry.uri != "/sandbox/near-start.mp4")
    );

    let cleared = dispatch(
        &mut controller,
        &backend,
        json!({"action": "clear_history"}),
    );
    assert!(cleared.events.contains(&BridgeEvent::HistoryChanged));
    let after_clear = dispatch(&mut controller, &backend, json!({"action": "list_history"}))
        .history
        .unwrap();
    assert!(after_clear.is_empty());
    let recent_after = dispatch(
        &mut controller,
        &backend,
        json!({"action": "recent_in_progress"}),
    )
    .history
    .unwrap();
    assert!(recent_after.is_empty());
}

#[test]
fn saved_playlists_crud_queue_save_and_m3u_roundtrip() {
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller(&backend);
    let temp = TempDir::new().unwrap();

    // Build a 2-item queue from direct URIs.
    let opened = dispatch(
        &mut controller,
        &backend,
        json!({
            "action": "open_sources",
            "sources": [
                {"uri": "https://example.invalid/one.mp3"},
                {"uri": "https://example.invalid/two.mp3"}
            ]
        }),
    );
    assert!(opened.events.contains(&BridgeEvent::PlaylistChanged));

    let saved = dispatch(
        &mut controller,
        &backend,
        json!({"action": "save_queue_as_playlist", "name": "P2 Mix"}),
    );
    assert!(saved.events.contains(&BridgeEvent::SavedPlaylistsChanged));
    assert!(has_osd_key(&saved, "OsdPlaylistSaved"));
    let playlists = saved.saved_playlists.unwrap();
    assert_eq!(playlists.len(), 1);
    assert_eq!(playlists[0].name, "P2 Mix");
    assert_eq!(playlists[0].item_count, 2);
    let playlist_id = playlists[0].id;

    // Duplicate save requires overwrite.
    let duplicate = dispatch(
        &mut controller,
        &backend,
        json!({"action": "save_queue_as_playlist", "name": "P2 Mix"}),
    );
    assert!(has_osd_key(&duplicate, "OsdPlaylistAlreadyExists"));
    assert_eq!(duplicate.saved_playlists.unwrap().len(), 1);

    // Duplicate create reports an error-classified localized OSD.
    let duplicate_create = dispatch(
        &mut controller,
        &backend,
        json!({"action": "create_saved_playlist", "name": "P2 Mix"}),
    );
    assert!(duplicate_create.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, i18n_key: Some(key), .. }
            if kind == "error" && key == "OsdPlaylistAlreadyExists"
    )));

    // Create + rename + items + append + remove.
    let created = dispatch(
        &mut controller,
        &backend,
        json!({"action": "create_saved_playlist", "name": "Empty Mix"}),
    );
    let playlists = created.saved_playlists.unwrap();
    assert_eq!(playlists.len(), 2);
    let empty_id = playlists
        .iter()
        .find(|playlist| playlist.name == "Empty Mix")
        .unwrap()
        .id;

    let conflicting_rename = dispatch(
        &mut controller,
        &backend,
        json!({"action": "rename_saved_playlist", "playlist_id": empty_id, "name": "P2 Mix"}),
    );
    assert!(
        conflicting_rename.events.iter().any(|event| matches!(
            event,
            BridgeEvent::Osd { kind, i18n_key: Some(key), .. }
                if kind == "error" && key == "OsdPlaylistRenameFailed"
        )),
        "events: {:?}",
        conflicting_rename.events
    );
    let invalid_rename = dispatch(
        &mut controller,
        &backend,
        json!({"action": "rename_saved_playlist", "playlist_id": empty_id, "name": "__lumina_saved_queue__"}),
    );
    assert!(invalid_rename.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, i18n_key: Some(key), .. }
            if kind == "error" && key == "OsdInvalidPlaylistName"
    )));
    assert!(
        conflicting_rename
            .saved_playlists
            .unwrap()
            .iter()
            .any(|playlist| playlist.id == empty_id && playlist.name == "Empty Mix")
    );

    let renamed = dispatch(
        &mut controller,
        &backend,
        json!({"action": "rename_saved_playlist", "playlist_id": empty_id, "name": "Renamed Mix"}),
    );
    assert!(has_osd_key(&renamed, "OsdPlaylistRenamed"));
    assert!(
        renamed
            .saved_playlists
            .unwrap()
            .iter()
            .any(|playlist| playlist.id == empty_id && playlist.name == "Renamed Mix")
    );

    let appended = dispatch(
        &mut controller,
        &backend,
        json!({"action": "append_current_to_playlist", "playlist_id": empty_id}),
    );
    assert!(has_osd_key(&appended, "OsdPlaylistItemAdded"));
    let items = appended.saved_playlist_items.unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(
        items[0].source,
        MediaSource::Uri("https://example.invalid/one.mp3".to_string())
    );

    let removed = dispatch(
        &mut controller,
        &backend,
        json!({"action": "remove_saved_playlist_item", "playlist_id": empty_id, "position": 0}),
    );
    assert!(has_osd_key(&removed, "OsdPlaylistItemRemoved"));
    assert!(removed.saved_playlist_items.unwrap().is_empty());

    let listed = dispatch(
        &mut controller,
        &backend,
        json!({"action": "saved_playlist_items", "playlist_id": playlist_id}),
    );
    let items = listed.saved_playlist_items.unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].title, "one.mp3");
    assert_eq!(items[1].title, "two.mp3");
    assert!(
        lumina_backend_ios::p2::saved_playlist_to_mobile(
            &saved_playlists_entry(&playlists, playlist_id),
            &items
        )
        .validate()
        .is_ok()
    );

    // Play a saved playlist track and enqueue a saved playlist.
    let played = dispatch(
        &mut controller,
        &backend,
        json!({"action": "play_saved_playlist_track", "playlist_id": playlist_id, "position": 1}),
    );
    assert!(has_osd_key(&played, "OsdPlaylistLoaded"));
    assert_eq!(
        controller.snapshot().source,
        Some(MediaSource::Uri(
            "https://example.invalid/two.mp3".to_string()
        ))
    );
    let enqueued = dispatch(
        &mut controller,
        &backend,
        json!({"action": "enqueue_saved_playlist", "playlist_id": playlist_id}),
    );
    assert!(enqueued.events.contains(&BridgeEvent::PlaylistChanged));
    assert_eq!(controller.playlist().len(), 4);

    // M3U export / re-import round-trip through sandbox paths.
    let export_path = temp.path().join("queue.m3u");
    let exported = dispatch(
        &mut controller,
        &backend,
        json!({"action": "export_queue_m3u", "path": export_path.to_string_lossy()}),
    );
    assert_eq!(exported.exported_items, Some(4));
    let content = fs::read_to_string(&export_path).unwrap();
    assert!(content.contains("#EXTM3U"));
    assert!(content.contains("https://example.invalid/two.mp3"));

    let cleared = dispatch(
        &mut controller,
        &backend,
        json!({"action": "clear_playlist"}),
    );
    assert!(cleared.events.contains(&BridgeEvent::PlaylistChanged));
    assert!(controller.playlist().is_empty());

    let imported = dispatch(
        &mut controller,
        &backend,
        json!({
            "action": "import_m3u",
            "path": export_path.to_string_lossy(),
            "enqueue": false
        }),
    );
    assert!(imported.events.contains(&BridgeEvent::PlaylistChanged));
    assert!(has_osd_key(&imported, "OsdPlaylistImportedMany"));
    assert_eq!(controller.playlist().len(), 4);
    assert_eq!(
        controller.playlist().items()[0].source,
        MediaSource::Uri("https://example.invalid/one.mp3".to_string())
    );
    assert!(
        controller
            .playlist()
            .items()
            .iter()
            .any(|item| item.source
                == MediaSource::Uri("https://example.invalid/two.mp3".to_string()))
    );

    // Missing M3U file reports a localized error OSD.
    let missing = dispatch(
        &mut controller,
        &backend,
        json!({
            "action": "import_m3u",
            "path": temp.path().join("missing.m3u").to_string_lossy()
        }),
    );
    assert!(has_osd_key(&missing, "OsdPlaylistReadFailed"));

    // Delete both playlists.
    let deleted = dispatch(
        &mut controller,
        &backend,
        json!({"action": "delete_saved_playlist", "playlist_id": playlist_id}),
    );
    assert!(has_osd_key(&deleted, "OsdPlaylistDeleted"));
    assert!(
        deleted
            .saved_playlists
            .unwrap()
            .iter()
            .all(|playlist| playlist.id != playlist_id)
    );
    let deleted_empty = dispatch(
        &mut controller,
        &backend,
        json!({"action": "delete_saved_playlist", "playlist_id": empty_id}),
    );
    assert!(has_osd_key(&deleted_empty, "OsdPlaylistDeleted"));
    let none = dispatch(
        &mut controller,
        &backend,
        json!({"action": "list_saved_playlists"}),
    );
    assert!(none.saved_playlists.unwrap().is_empty());
}

fn saved_playlists_entry(
    playlists: &[lumina_backend_ios::SavedPlaylistDto],
    playlist_id: i64,
) -> lumina_backend_ios::SavedPlaylistDto {
    playlists
        .iter()
        .find(|playlist| playlist.id == playlist_id)
        .cloned()
        .unwrap()
}

#[test]
fn favorites_global_search_queue_ops_and_smart_playlists() {
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller(&backend);
    let temp = TempDir::new().unwrap();
    write_file(&temp.path().join("SearchClip.mp4"), b"video");
    write_file(&temp.path().join("Other.wav"), b"audio");

    let (_folder_id, uris) = seed_library(&mut controller, &backend, temp.path());
    let clip_uri = uris
        .iter()
        .find(|uri| uri.ends_with("SearchClip.mp4"))
        .unwrap()
        .clone();

    // Favorites: toggle by URI + title, list, remove.
    let toggled = dispatch(
        &mut controller,
        &backend,
        json!({
            "action": "toggle_favorite",
            "uri": clip_uri,
            "title": "SearchClip",
            "media_kind": "video"
        }),
    );
    assert!(toggled.events.contains(&BridgeEvent::FavoritesChanged));
    assert!(has_osd_key(&toggled, "OsdFavoriteAdded"));
    let favorites = dispatch(
        &mut controller,
        &backend,
        json!({"action": "list_favorites", "query": "Search"}),
    )
    .favorites
    .unwrap();
    assert_eq!(favorites.len(), 1);
    assert_eq!(favorites[0].uri, clip_uri);
    assert_eq!(favorites[0].media_kind, "video");
    assert!(favorites[0].to_mobile_entry().validate().is_ok());
    let favorite = favorites[0].clone();

    // Current-media favorite toggle updates snapshot.is_favorite.
    controller.open_source(MediaSource::LocalPath(clip_uri.clone().into()));
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    )
    .with_p2_projection(&controller);
    assert!(snapshot.is_favorite);
    let unfavorited = dispatch(
        &mut controller,
        &backend,
        json!({"action": "remove_favorite", "uri": clip_uri}),
    );
    assert!(has_osd_key(&unfavorited, "OsdFavoriteRemoved"));
    assert!(
        dispatch(
            &mut controller,
            &backend,
            json!({"action": "list_favorites"})
        )
        .favorites
        .unwrap()
        .is_empty()
    );
    // Restore favorite for search/play-all.
    dispatch(
        &mut controller,
        &backend,
        json!({
            "action": "toggle_favorite",
            "uri": clip_uri,
            "title": "SearchClip",
            "media_kind": "video"
        }),
    );

    // Seed history, queue and saved playlist with the same search term.
    controller
        .db()
        .record_play(
            "https://example.invalid/SearchStream.m3u8",
            "SearchStream",
            60.0,
        )
        .unwrap();
    controller
        .db()
        .save_position(
            "https://example.invalid/SearchStream.m3u8",
            "SearchStream",
            20.0,
            60.0,
            None,
            None,
            None,
        )
        .unwrap();
    controller.open_sources(vec![
        MediaSource::Uri("https://example.invalid/SearchQueue.mp3".to_string()),
        MediaSource::Uri("https://example.invalid/Other.mp3".to_string()),
    ]);
    dispatch(
        &mut controller,
        &backend,
        json!({"action": "save_queue_as_playlist", "name": "Search Mix"}),
    );

    let search = dispatch(
        &mut controller,
        &backend,
        json!({"action": "global_search", "query": "search"}),
    )
    .search
    .expect("global search result");
    let kinds: Vec<&str> = search
        .groups
        .iter()
        .map(|group| group.kind.as_str())
        .collect();
    assert_eq!(
        kinds,
        vec!["queue", "library", "favorite", "history", "saved_playlist"]
    );
    assert_eq!(search.total, 5);
    for group in &search.groups {
        assert_eq!(group.hits.len(), 1);
        assert!(group.hits[0].to_mobile_hit().validate().is_ok());
    }
    assert_eq!(search.groups[1].hits[0].title, "SearchClip");
    assert!(search.groups[4].hits[0].playlist_id.is_some());
    assert_eq!(search.groups[4].hits[0].playlist_item_count, Some(2));

    let empty_search = dispatch(
        &mut controller,
        &backend,
        json!({"action": "global_search", "query": "   "}),
    )
    .search
    .unwrap();
    assert_eq!(empty_search.total, 0);
    assert!(empty_search.groups.is_empty());

    // Queue sort / reverse / deduplicate.
    let sorted = dispatch(
        &mut controller,
        &backend,
        json!({"action": "sort_queue", "sort_by": "title_desc"}),
    );
    assert!(sorted.events.contains(&BridgeEvent::PlaylistChanged));
    assert!(sorted.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, i18n_key: Some(key), i18n_args, .. }
            if kind == "info"
                && key == "OsdQueueSorted"
                && i18n_args == &vec!["@OsdQueueSortTitleDesc".to_string()]
    )));

    let reversed = dispatch(
        &mut controller,
        &backend,
        json!({"action": "reverse_queue"}),
    );
    assert!(has_osd_key(&reversed, "OsdQueueReversed"));
    controller.enqueue_sources(vec![MediaSource::Uri(
        "https://example.invalid/Other.mp3".to_string(),
    )]);
    assert_eq!(controller.playlist().len(), 3);
    let deduplicated = dispatch(
        &mut controller,
        &backend,
        json!({"action": "deduplicate_queue"}),
    );
    assert!(deduplicated.events.contains(&BridgeEvent::PlaylistChanged));
    assert!(has_osd_key(&deduplicated, "OsdQueueDuplicatesRemovedOne"));
    assert_eq!(controller.playlist().len(), 2);

    // Built-in smart playlists: query, play, enqueue.
    let smart = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_smart_playlist", "kind": "recently_added"}),
    )
    .library_page
    .unwrap();
    assert_eq!(smart.total, 2);
    assert_eq!(smart.items.len(), 2);
    let played = dispatch(
        &mut controller,
        &backend,
        json!({"action": "play_smart_playlist", "kind": "recently_added"}),
    );
    assert!(played.events.contains(&BridgeEvent::PlaylistChanged));
    assert_eq!(controller.playlist().len(), 2);
    let enqueued = dispatch(
        &mut controller,
        &backend,
        json!({"action": "enqueue_smart_playlist", "kind": "recently_added"}),
    );
    assert!(enqueued.events.contains(&BridgeEvent::PlaylistChanged));
    assert_eq!(controller.playlist().len(), 4);
    let unwatched = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_smart_playlist", "kind": "unwatched_videos"}),
    )
    .library_page
    .unwrap();
    assert_eq!(unwatched.total, 1);
    assert_eq!(unwatched.items[0].title, "SearchClip");

    // Play all favorites replaces the queue and starts playing.
    let play_all = dispatch(
        &mut controller,
        &backend,
        json!({"action": "play_all_favorites", "query": ""}),
    );
    assert!(play_all.events.contains(&BridgeEvent::PlaylistChanged));
    assert_eq!(controller.playlist().len(), 1);
    assert_eq!(
        controller.playlist().items()[0].source,
        lumina_core::MediaSource::from_storage_uri(&favorite.uri)
    );

    let _ = RepeatMode::Off;
    let _ = QueueSortBy::TitleAsc;
}

#[test]
fn p2_action_defaults_and_legacy_json_fallbacks() {
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller(&backend);

    // Optional fields fall back to defaults when omitted.
    let query = dispatch(
        &mut controller,
        &backend,
        json!({"action": "query_library"}),
    )
    .library_page
    .unwrap();
    assert_eq!(query.limit, 100);
    assert_eq!(query.offset, 0);
    let history = dispatch(&mut controller, &backend, json!({"action": "list_history"}))
        .history
        .unwrap();
    assert!(history.is_empty());
    let scan = dispatch(&mut controller, &backend, json!({"action": "scan_library"}));
    assert!(has_osd_key(&scan, "OsdLibraryScanFailed"));
    let export_temp = TempDir::new().unwrap();
    let blocked = export_temp.path().join("blocked");
    fs::write(&blocked, b"file").unwrap();
    let export_missing = dispatch(
        &mut controller,
        &backend,
        json!({"action": "export_queue_m3u", "path": blocked.join("queue.m3u").to_string_lossy()}),
    );
    assert!(
        export_missing
            .events
            .iter()
            .any(|event| matches!(event, BridgeEvent::Osd { kind, .. } if kind == "warning"))
    );

    // Legacy snapshot JSON without additive P2 fields still decodes.
    let legacy_snapshot = json!({
        "status": "idle",
        "source": null,
        "title": "",
        "position": 0.0,
        "duration": 0.0,
        "volume": 100.0,
        "muted": false,
        "speed": 1.0,
        "buffering": false,
        "buffering_percent": null,
        "audio_tracks": [],
        "subtitle_tracks": [],
        "active_audio_track": null,
        "active_subtitle_track": null,
        "subtitle_visible": true,
        "chapters": [],
        "current_chapter": null,
        "hwdec_requested": "auto-safe",
        "hwdec_in_use": null,
        "last_error": null,
        "viewport": {"width": 1280, "height": 720},
        "playlist": {"items": [], "cursor": null, "repeat": "off"}
    });
    let snapshot: BridgeSnapshot = serde_json::from_value(legacy_snapshot).unwrap();
    assert!(snapshot.library_folders.is_empty());
    assert!(snapshot.recent_in_progress.is_empty());
    assert!(!snapshot.is_favorite);

    // Legacy events response (only `events`) decodes with additive fields None.
    let legacy_response: BridgeEventsResponse = serde_json::from_str(r#"{"events":[]}"#).unwrap();
    assert!(legacy_response.library_page.is_none());
    assert!(legacy_response.search.is_none());
    assert!(legacy_response.history.is_none());
    assert!(legacy_response.favorites.is_none());
    let encoded = serde_json::to_value(BridgeEventsResponse::new(Vec::new())).unwrap();
    assert_eq!(encoded, json!({"events": []}));

    // Legacy OSD JSON without i18n fields still decodes.
    let legacy_event: BridgeEvent =
        serde_json::from_str(r#"{"event":"osd","kind":"volume","text":"Volume 80%"}"#).unwrap();
    assert_eq!(
        legacy_event,
        BridgeEvent::Osd {
            kind: "volume".to_string(),
            text: "Volume 80%".to_string(),
            i18n_key: None,
            i18n_args: Vec::new(),
        }
    );
}
