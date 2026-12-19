use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use lumina_backend_ohos::{
    AvPlayerBackend, AvPlayerCapabilities, BridgeAction, BridgeCapabilitiesResponse, BridgeEvent,
    BridgeSnapshot, ContentSessionState, ContentSnapshotCache, LibraryFilter, LibraryScanView,
    MAX_HISTORY_LIMIT, execute_action_with_backend, parse_bridge_action, project_bridge_content,
    validate_bridge_action, validate_content_action,
};
use lumina_core::{
    AppPaths, Config, ControllerEvent, CustomSmartPlaylistDraft as CoreDraft, LibraryDb, MediaKind,
    MediaSource, OsdMessage, ParityCapabilities, PlaybackBackend, PlaybackController, QueueSortBy,
    ScannedMediaItem, SmartPlaylistKind,
};
use lumina_mobile_core::media::probe::VideoProbeMetadata;
use lumina_mobile_core::media::thumbnail::{thumbnail_bucket_width, thumbnail_dimensions};
use serde_json::{Value, json};

fn controller_with_db(backend: &Arc<AvPlayerBackend>, db: LibraryDb) -> PlaybackController {
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    PlaybackController::new(backend_trait, db, Config::default())
}

fn new_controller(backend: &Arc<AvPlayerBackend>) -> PlaybackController {
    controller_with_db(backend, LibraryDb::open_in_memory().unwrap())
}

fn snapshot(controller: &PlaybackController, backend: &AvPlayerBackend) -> BridgeSnapshot {
    let content = project_bridge_content(
        controller,
        &backend.content_state(),
        &backend.library_scan_view(),
    );
    BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    )
    .with_content(content)
}

fn run(
    controller: &mut PlaybackController,
    backend: &AvPlayerBackend,
    action: BridgeAction,
) -> Vec<ControllerEvent> {
    validate_bridge_action(&action, &AvPlayerCapabilities::ohos_v1()).unwrap();
    execute_action_with_backend(controller, backend, action)
}

fn sandbox_fixture() -> (tempfile::TempDir, AppPaths, std::path::PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let data_dir = root.join("data");
    let config_dir = root.join("config");
    let cache_dir = data_dir.join("cache");
    let temp_dir = cache_dir.join("tmp");
    let paths = AppPaths::new(&config_dir, &data_dir, &cache_dir, &temp_dir);
    paths.validate().unwrap();
    for dir in [&config_dir, &data_dir, &cache_dir, &temp_dir] {
        std::fs::create_dir_all(dir).unwrap();
    }
    let media_dir = data_dir.join("media");
    std::fs::create_dir_all(&media_dir).unwrap();
    (temp, paths, media_dir)
}

#[test]
fn p2_content_bridge_actions_wire_shapes_round_trip() {
    let draft = CoreDraft::default();
    let items = vec![ScannedMediaItem {
        uri: "/sandbox/movie.mp4".to_string(),
        title: "Movie".to_string(),
        artist: None,
        album: None,
        media_kind: MediaKind::Video,
        duration_secs: None,
        file_size: Some(10),
        modified_at: Some(20),
    }];
    let cases: Vec<(BridgeAction, &str)> = vec![
        (BridgeAction::ListLibraryFolders, "list_library_folders"),
        (
            BridgeAction::SortQueue {
                sort_by: QueueSortBy::TitleDesc,
            },
            "sort_queue",
        ),
        (BridgeAction::ReverseQueue, "reverse_queue"),
        (BridgeAction::DeduplicateQueue, "deduplicate_queue"),
        (
            BridgeAction::MovePlaylistItem { from: 1, to: 0 },
            "move_playlist_item",
        ),
        (
            BridgeAction::AddLibraryFolder {
                path: "/sandbox/media".to_string(),
            },
            "add_library_folder",
        ),
        (
            BridgeAction::RemoveLibraryFolder { id: 3 },
            "remove_library_folder",
        ),
        (
            BridgeAction::ScanLibraryFolder {
                folder_id: Some(3),
                path: None,
            },
            "scan_library_folder",
        ),
        (
            BridgeAction::ScanLibraryFolder {
                folder_id: None,
                path: Some("/sandbox/media".to_string()),
            },
            "scan_library_folder",
        ),
        (
            BridgeAction::ApplyLibraryScan {
                folder_id: 3,
                items,
            },
            "apply_library_scan",
        ),
        (
            BridgeAction::SetLibraryFilter {
                filter: LibraryFilter::default(),
            },
            "set_library_filter",
        ),
        (BridgeAction::PlayLibrary, "play_library"),
        (BridgeAction::EnqueueLibrary, "enqueue_library"),
        (
            BridgeAction::PlayLibraryItem {
                uri: "/sandbox/media/movie.mp4".to_string(),
            },
            "play_library_item",
        ),
        (
            BridgeAction::EnqueueLibraryItem {
                uri: "/sandbox/media/movie.mp4".to_string(),
            },
            "enqueue_library_item",
        ),
        (
            BridgeAction::AddMediaTag {
                uri: "/sandbox/media/movie.mp4".to_string(),
                tag: "favorite".to_string(),
            },
            "add_media_tag",
        ),
        (
            BridgeAction::RemoveMediaTag {
                uri: "/sandbox/media/movie.mp4".to_string(),
                tag: "favorite".to_string(),
            },
            "remove_media_tag",
        ),
        (BridgeAction::ListHistory, "list_history"),
        (
            BridgeAction::QueryHistory { limit: Some(40) },
            "query_history",
        ),
        (
            BridgeAction::DeleteHistory {
                uri: "/sandbox/media/movie.mp4".to_string(),
            },
            "delete_history",
        ),
        (BridgeAction::ClearHistory, "clear_history"),
        (
            BridgeAction::PlayHistory {
                uri: "/sandbox/media/movie.mp4".to_string(),
            },
            "play_history",
        ),
        (
            BridgeAction::EnqueueHistory {
                uri: "https://example.com/a.m3u8".to_string(),
            },
            "enqueue_history",
        ),
        (BridgeAction::ListSavedPlaylists, "list_saved_playlists"),
        (
            BridgeAction::CreateSavedPlaylist {
                name: "Road Trip".to_string(),
            },
            "create_saved_playlist",
        ),
        (
            BridgeAction::RenameSavedPlaylist {
                id: 4,
                name: "Renamed".to_string(),
            },
            "rename_saved_playlist",
        ),
        (
            BridgeAction::DeleteSavedPlaylist { id: 4 },
            "delete_saved_playlist",
        ),
        (
            BridgeAction::AddCurrentToSavedPlaylist { playlist_id: 4 },
            "add_current_to_saved_playlist",
        ),
        (
            BridgeAction::SaveQueueAsPlaylist {
                name: "Queue".to_string(),
                overwrite: true,
            },
            "save_queue_as_playlist",
        ),
        (
            BridgeAction::RemoveSavedPlaylistItem {
                playlist_id: 4,
                position: 1,
            },
            "remove_saved_playlist_item",
        ),
        (
            BridgeAction::PlaySavedPlaylist {
                playlist_id: 4,
                position: Some(1),
            },
            "play_saved_playlist",
        ),
        (
            BridgeAction::EnqueueSavedPlaylist { playlist_id: 4 },
            "enqueue_saved_playlist",
        ),
        (
            BridgeAction::ImportM3u {
                path: "/sandbox/list.m3u".to_string(),
                enqueue: true,
                base_dir: None,
            },
            "import_m3u",
        ),
        (
            BridgeAction::ExportM3u {
                path: "/sandbox/out.m3u".to_string(),
            },
            "export_m3u",
        ),
        (
            BridgeAction::ToggleFavorite {
                uri: "/sandbox/media/movie.mp4".to_string(),
                title: Some("Movie".to_string()),
                media_kind: Some(MediaKind::Video),
            },
            "toggle_favorite",
        ),
        (
            BridgeAction::ToggleCurrentFavorite,
            "toggle_current_favorite",
        ),
        (
            BridgeAction::RemoveFavorite {
                uri: "/sandbox/media/movie.mp4".to_string(),
            },
            "remove_favorite",
        ),
        (
            BridgeAction::QueryFavorites {
                query: "mov".to_string(),
            },
            "query_favorites",
        ),
        (
            BridgeAction::PlayFavorites { query: None },
            "play_favorites",
        ),
        (
            BridgeAction::EnqueueFavorites {
                query: Some("mov".to_string()),
            },
            "enqueue_favorites",
        ),
        (
            BridgeAction::GlobalSearch {
                query: "movie".to_string(),
            },
            "global_search",
        ),
        (
            BridgeAction::PlaySmartPlaylist {
                kind: SmartPlaylistKind::RecentlyAdded,
            },
            "play_smart_playlist",
        ),
        (
            BridgeAction::EnqueueSmartPlaylist {
                kind: SmartPlaylistKind::InProgress,
            },
            "enqueue_smart_playlist",
        ),
        (
            BridgeAction::CreateCustomSmartPlaylist {
                draft: draft.clone(),
            },
            "create_custom_smart_playlist",
        ),
        (
            BridgeAction::UpdateCustomSmartPlaylist {
                id: 2,
                draft: draft.clone(),
            },
            "update_custom_smart_playlist",
        ),
        (
            BridgeAction::DeleteCustomSmartPlaylist { id: 2 },
            "delete_custom_smart_playlist",
        ),
        (
            BridgeAction::PlayCustomSmartPlaylist { id: 2 },
            "play_custom_smart_playlist",
        ),
        (
            BridgeAction::EnqueueCustomSmartPlaylist { id: 2 },
            "enqueue_custom_smart_playlist",
        ),
    ];
    for (action, tag) in cases {
        let value = serde_json::to_value(&action).unwrap();
        assert_eq!(value["action"], tag, "unexpected action tag for {value}");
        let encoded = serde_json::to_string(&value).unwrap();
        let parsed = parse_bridge_action(&encoded).unwrap();
        assert_eq!(parsed, action, "round trip mismatch for {value}");
    }

    // Representative exact field wire shapes.
    let filter = BridgeAction::SetLibraryFilter {
        filter: LibraryFilter {
            kind: Some(MediaKind::Audio),
            query: "  jazz ".to_string(),
            sort: lumina_core::LibrarySortBy::RecentlyAdded,
            watched: Some(false),
            tag: Some("live".to_string()),
            limit: 25,
        },
    };
    assert_eq!(
        serde_json::to_value(&filter).unwrap(),
        json!({
            "action": "set_library_filter",
            "filter": {
                "kind": "audio",
                "query": "  jazz ",
                "sort": "recently_added",
                "watched": false,
                "tag": "live",
                "limit": 25
            }
        })
    );
    let scan = BridgeAction::ScanLibraryFolder {
        folder_id: None,
        path: Some("/sandbox/media".to_string()),
    };
    assert_eq!(
        serde_json::to_value(&scan).unwrap(),
        json!({
            "action": "scan_library_folder",
            "folder_id": null,
            "path": "/sandbox/media"
        })
    );
    let saved = BridgeAction::PlaySavedPlaylist {
        playlist_id: 9,
        position: None,
    };
    assert_eq!(
        serde_json::to_value(&saved).unwrap(),
        json!({
            "action": "play_saved_playlist",
            "playlist_id": 9,
            "position": null
        })
    );
    assert_eq!(
        serde_json::to_value(BridgeAction::SortQueue {
            sort_by: QueueSortBy::DurationAsc,
        })
        .unwrap(),
        json!({"action": "sort_queue", "sort_by": "duration_asc"})
    );
    assert_eq!(
        serde_json::to_value(BridgeAction::MovePlaylistItem { from: 1, to: 0 }).unwrap(),
        json!({"action": "move_playlist_item", "from": 1, "to": 0})
    );
    let favorite = BridgeAction::ToggleFavorite {
        uri: "https://example.com/a.mp4".to_string(),
        title: None,
        media_kind: None,
    };
    assert_eq!(
        serde_json::to_value(&favorite).unwrap(),
        json!({
            "action": "toggle_favorite",
            "uri": "https://example.com/a.mp4",
            "title": null,
            "media_kind": null
        })
    );

    // Full ContentSessionState and LibraryScanView wire shapes are stable.
    let session = ContentSessionState::default();
    let session_value = serde_json::to_value(&session).unwrap();
    assert_eq!(session_value["library_filter"]["limit"], 500);
    assert_eq!(session_value["history_limit"], 200);
    let scan_view = LibraryScanView::default();
    assert_eq!(serde_json::to_value(&scan_view).unwrap()["status"], "idle");
}

#[test]
fn library_scan_persists_in_sandbox_and_projects_contract_snapshot() {
    let (_temp, paths, media_dir) = sandbox_fixture();
    let nested = media_dir.join("nested");
    std::fs::create_dir_all(&nested).unwrap();
    std::fs::write(media_dir.join("Alpha.mp4"), b"fake video").unwrap();
    std::fs::write(nested.join("Song.wav"), b"not-really-wav").unwrap();
    std::fs::write(media_dir.join("ignored.txt"), b"not media").unwrap();
    std::fs::write(media_dir.join(".hidden.mp4"), b"hidden").unwrap();

    let db_path = paths.data_dir.join("library.db");
    let config_path = paths.config_dir.join("config.toml");
    let backend = Arc::new(AvPlayerBackend::new());
    let db = LibraryDb::open(&db_path).unwrap();
    let mut controller = controller_with_db(&backend, db).with_config_path(config_path.clone());

    // Add the folder via action, then scan by path (existing folder is reused,
    // not duplicated) and verify shared scan/apply events + progress snapshot.
    let add_events = run(
        &mut controller,
        &backend,
        BridgeAction::AddLibraryFolder {
            path: media_dir.to_string_lossy().to_string(),
        },
    );
    assert!(add_events.contains(&ControllerEvent::LibraryChanged));
    assert!(
        add_events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::LibraryFolderAdded)))
    );
    let add_snapshot = snapshot(&controller, &backend);
    assert_eq!(add_snapshot.content.library_folders.len(), 1);
    assert_eq!(add_snapshot.content.library_folders[0].path, {
        let canonical = std::fs::canonicalize(&media_dir).unwrap();
        canonical.to_string_lossy().to_string()
    });
    assert_eq!(add_snapshot.content.library_scan.status, "idle");

    let scan_events = run(
        &mut controller,
        &backend,
        BridgeAction::ScanLibraryFolder {
            folder_id: None,
            path: Some(media_dir.to_string_lossy().to_string()),
        },
    );
    assert!(scan_events.contains(&ControllerEvent::LibraryChanged));
    assert!(scan_events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::LibraryScanComplete(2))
    )));
    let scanned = snapshot(&controller, &backend);
    assert_eq!(scanned.content.library_folders.len(), 1);
    assert_eq!(scanned.content.library_folders[0].item_count, 2);
    assert_eq!(scanned.content.library_scan.status, "completed");
    assert_eq!(scanned.content.library_scan.total_files, 2);
    assert_eq!(scanned.content.library_scan.scanned_files, 2);
    assert_eq!(scanned.content.library_scan.imported_entries, 2);
    assert_eq!(scanned.content.library_scan.progress_percent, Some(100.0));
    assert_eq!(
        scanned.content.library_scan.folder_id,
        scanned.content.library_folders[0].id.into()
    );
    assert_eq!(scanned.content.library_items.len(), 2);
    assert_eq!(scanned.content.library_item_match_count, 2);
    assert!(
        scanned
            .content
            .library_items
            .iter()
            .any(|item| item.title.contains("Alpha") && item.media_kind == "video")
    );
    assert!(
        scanned
            .content
            .library_items
            .iter()
            .any(|item| item.title.contains("Song") && item.media_kind == "audio")
    );

    // Shared mobile thumbnail/probe helpers drive the item projection.
    let (expected_w, expected_h) = thumbnail_dimensions(0, 0);
    for item in &scanned.content.library_items {
        assert_eq!(item.thumbnail.width, expected_w);
        assert_eq!(item.thumbnail.height, expected_h);
        assert_eq!(
            item.thumbnail.bucket_width_secs,
            thumbnail_bucket_width(0.0)
        );
        assert!(!item.thumbnail.available);
        assert!(item.probe.metadata_empty);
        assert!(!item.favorite);
        assert!(item.tags.is_empty());
        assert!(!item.resume.resumable);
        assert_eq!(item.resume.position_secs, 0.0);
    }

    // Re-scanning uses the shared folder fingerprints path and keeps counts.
    let rescan_events = run(
        &mut controller,
        &backend,
        BridgeAction::ScanLibraryFolder {
            folder_id: Some(scanned.content.library_folders[0].id),
            path: None,
        },
    );
    assert!(rescan_events.contains(&ControllerEvent::LibraryChanged));
    assert_eq!(
        snapshot(&controller, &backend).content.library_items.len(),
        2
    );

    // Library filters/sorts are persisted in session state and projected.
    run(
        &mut controller,
        &backend,
        BridgeAction::SetLibraryFilter {
            filter: LibraryFilter {
                kind: Some(MediaKind::Audio),
                query: String::new(),
                sort: lumina_core::LibrarySortBy::TitleAsc,
                watched: None,
                tag: None,
                limit: 10,
            },
        },
    );
    let filtered = snapshot(&controller, &backend);
    assert_eq!(filtered.content.library_filter.kind, Some(MediaKind::Audio));
    assert_eq!(filtered.content.library_items.len(), 1);
    assert_eq!(filtered.content.library_items[0].media_kind, "audio");
    assert_eq!(filtered.content.library_item_match_count, 1);

    // Restart: reopen the same sandbox SQLite database and confirm persistence.
    let folder_id = scanned.content.library_folders[0].id;
    drop(controller);
    drop(backend);
    let backend2 = Arc::new(AvPlayerBackend::new());
    let db2 = LibraryDb::open(&db_path).unwrap();
    let controller2 = controller_with_db(&backend2, db2);
    let restarted = snapshot(&controller2, &backend2);
    assert_eq!(restarted.content.library_folders.len(), 1);
    assert_eq!(restarted.content.library_folders[0].id, folder_id);
    assert_eq!(restarted.content.library_items.len(), 2);

    // Removing the folder cascades indexed items through the action.
    let mut controller2 = controller2;
    let removed = run(
        &mut controller2,
        &backend2,
        BridgeAction::RemoveLibraryFolder { id: folder_id },
    );
    assert!(removed.contains(&ControllerEvent::LibraryChanged));
    assert!(removed.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::LibraryFolderRemoved)
    )));
    let after_remove = snapshot(&controller2, &backend2);
    assert!(after_remove.content.library_folders.is_empty());
    assert!(after_remove.content.library_items.is_empty());
}

#[test]
fn apply_library_scan_projects_probed_thumbnail_and_probe_metadata() {
    let (_temp, _paths, media_dir) = sandbox_fixture();
    let video = media_dir.join("probe.mp4");
    std::fs::write(&video, b"video").unwrap();
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = new_controller(&backend);
    let folder_path = media_dir.to_string_lossy().to_string();
    run(
        &mut controller,
        &backend,
        BridgeAction::AddLibraryFolder {
            path: folder_path.clone(),
        },
    );
    let folder_id = snapshot(&controller, &backend).content.library_folders[0].id;
    let uri = MediaSource::LocalPath(video.clone()).storage_uri();
    let events = run(
        &mut controller,
        &backend,
        BridgeAction::ApplyLibraryScan {
            folder_id,
            items: vec![ScannedMediaItem {
                uri: uri.clone(),
                title: "Probe Clip".to_string(),
                artist: None,
                album: None,
                media_kind: MediaKind::Video,
                duration_secs: None,
                file_size: Some(5),
                modified_at: Some(1),
            }],
        },
    );
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    let before_probe = snapshot(&controller, &backend);
    assert_eq!(before_probe.content.library_items.len(), 1);
    assert!(before_probe.content.library_items[0].probe.metadata_empty);
    assert_eq!(before_probe.content.library_scan.status, "completed");
    assert_eq!(before_probe.content.library_scan.folder_id, Some(folder_id));

    // Shared controller backfill updates duration/dimensions; the snapshot
    // derives thumbnail dimensions/bucket width from mobile-core helpers.
    controller.update_video_metadata(&uri, Some(600.0), Some(1920), Some(1080));
    let after_probe = snapshot(&controller, &backend);
    let item = &after_probe.content.library_items[0];
    assert_eq!(item.duration_secs, Some(600.0));
    assert_eq!(item.video_width, Some(1920));
    assert_eq!(item.video_height, Some(1080));
    assert_eq!(item.thumbnail.width, thumbnail_dimensions(1920, 1080).0);
    assert_eq!(item.thumbnail.height, thumbnail_dimensions(1920, 1080).1);
    assert_eq!(
        item.thumbnail.bucket_width_secs,
        thumbnail_bucket_width(600.0)
    );
    assert_eq!(item.thumbnail.bucket_width_secs, 3);
    assert!(!item.probe.metadata_empty);
    let probe = VideoProbeMetadata {
        duration_secs: item.probe.duration_secs,
        video_width: item.probe.video_width,
        video_height: item.probe.video_height,
    };
    assert_eq!(probe.duration_secs, Some(600.0));
    assert!(!probe.is_empty());

    // Applying an empty scan list prunes the folder's indexed items.
    run(
        &mut controller,
        &backend,
        BridgeAction::ApplyLibraryScan {
            folder_id,
            items: Vec::new(),
        },
    );
    assert!(
        snapshot(&controller, &backend)
            .content
            .library_items
            .is_empty()
    );
    let missing = run(
        &mut controller,
        &backend,
        BridgeAction::ApplyLibraryScan {
            folder_id: 9999,
            items: Vec::new(),
        },
    );
    assert!(missing.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::LibraryScanFailed(_))
    )));
}

#[test]
fn library_and_history_resume_rules_and_continue_watching_order() {
    let (_temp, _paths, media_dir) = sandbox_fixture();
    let a = media_dir.join("a.mp4");
    let b = media_dir.join("b.mp4");
    let c = media_dir.join("c.mp4");
    for file in [&a, &b, &c] {
        std::fs::write(file, b"video").unwrap();
    }
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = new_controller(&backend);
    run(
        &mut controller,
        &backend,
        BridgeAction::AddLibraryFolder {
            path: media_dir.to_string_lossy().to_string(),
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::ScanLibraryFolder {
            folder_id: None,
            path: Some(media_dir.to_string_lossy().to_string()),
        },
    );
    let uri_a = MediaSource::LocalPath(a.clone()).storage_uri();
    let uri_b = MediaSource::LocalPath(b.clone()).storage_uri();
    let uri_c = MediaSource::LocalPath(c.clone()).storage_uri();
    let db = controller.db();
    // a: resumable (50s / 120s); b: too early (<5s); c: too late (>duration-10s).
    db.save_position(&uri_a, "A", 50.0, 120.0, Some(1), Some(2), None)
        .unwrap();
    db.save_position(&uri_b, "B", 4.0, 120.0, None, None, None)
        .unwrap();
    db.save_position(&uri_c, "C", 115.0, 120.0, None, None, None)
        .unwrap();

    let snap = snapshot(&controller, &backend);
    let item_a = snap
        .content
        .library_items
        .iter()
        .find(|item| item.uri == uri_a)
        .unwrap();
    assert!((item_a.resume.position_secs - 50.0).abs() < 1e-9);
    assert!((item_a.resume.duration_secs - 120.0).abs() < 1e-9);
    assert!(item_a.resume.resumable);
    assert!(item_a.resume.progress_percent.unwrap() > 41.0);
    let item_b = snap
        .content
        .library_items
        .iter()
        .find(|item| item.uri == uri_b)
        .unwrap();
    assert!(!item_b.resume.resumable);
    let item_c = snap
        .content
        .library_items
        .iter()
        .find(|item| item.uri == uri_c)
        .unwrap();
    assert!(!item_c.resume.resumable);

    let history_a = snap
        .content
        .history
        .iter()
        .find(|entry| entry.uri == uri_a)
        .unwrap();
    assert!(history_a.resumable);
    assert_eq!(history_a.media_kind.as_deref(), Some("video"));
    assert_eq!(snap.content.continue_watching.len(), 1);
    assert_eq!(snap.content.continue_watching[0].uri, uri_a);

    // Add a newer resumable entry; continue_watching is newest-first and only
    // includes entries passing the shared resume rule.
    controller
        .db()
        .save_position(&uri_b, "B2", 60.0, 120.0, None, None, None)
        .unwrap();
    let snap2 = snapshot(&controller, &backend);
    assert_eq!(snap2.content.continue_watching.len(), 2);
    assert_eq!(snap2.content.continue_watching[0].uri, uri_b);
    assert_eq!(snap2.content.continue_watching[1].uri, uri_a);

    // Playing a library item and a history entry both resume through the
    // shared controller rule (Load op carries the saved start position).
    backend.drain_ops();
    run(
        &mut controller,
        &backend,
        BridgeAction::PlayLibraryItem { uri: uri_a.clone() },
    );
    let ops = backend.drain_ops();
    let load = ops
        .iter()
        .find(|op| matches!(op.op, lumina_backend_ohos::AvPlayerOpKind::Load { .. }))
        .expect("load op");
    match &load.op {
        lumina_backend_ohos::AvPlayerOpKind::Load {
            start_position_secs,
            ..
        } => assert_eq!(*start_position_secs, Some(50.0)),
        other => panic!("unexpected op {other:?}"),
    }

    backend.drain_ops();
    run(
        &mut controller,
        &backend,
        BridgeAction::PlayHistory { uri: uri_b.clone() },
    );
    let ops = backend.drain_ops();
    let load = ops
        .iter()
        .find(|op| matches!(op.op, lumina_backend_ohos::AvPlayerOpKind::Load { .. }))
        .expect("history load op");
    match &load.op {
        lumina_backend_ohos::AvPlayerOpKind::Load {
            start_position_secs,
            ..
        } => assert_eq!(*start_position_secs, Some(60.0)),
        other => panic!("unexpected op {other:?}"),
    }

    // History limit query clamps and affects projection.
    run(
        &mut controller,
        &backend,
        BridgeAction::QueryHistory { limit: Some(1) },
    );
    let limited = snapshot(&controller, &backend);
    assert_eq!(limited.content.history_limit, 1);
    assert_eq!(limited.content.history.len(), 1);
    run(
        &mut controller,
        &backend,
        BridgeAction::QueryHistory {
            limit: Some(usize::MAX),
        },
    );
    assert_eq!(
        snapshot(&controller, &backend).content.history_limit,
        MAX_HISTORY_LIMIT
    );
}

#[test]
fn history_delete_clear_favorites_tags_and_global_search_actions() {
    let (_temp, paths, media_dir) = sandbox_fixture();
    let video = media_dir.join("clip.mp4");
    let audio = media_dir.join("song.mp3");
    std::fs::write(&video, b"video").unwrap();
    std::fs::write(&audio, b"audio").unwrap();
    let db_path = paths.data_dir.join("library.db");
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller_with_db(&backend, LibraryDb::open(&db_path).unwrap());
    run(
        &mut controller,
        &backend,
        BridgeAction::ScanLibraryFolder {
            folder_id: None,
            path: Some(media_dir.to_string_lossy().to_string()),
        },
    );
    let scanned = snapshot(&controller, &backend);
    assert_eq!(scanned.content.library_items.len(), 2);
    let uri_video = MediaSource::LocalPath(video.clone()).storage_uri();
    let uri_audio = MediaSource::LocalPath(audio.clone()).storage_uri();

    // Favorites toggle/list/remove plus current-item favorite projection.
    run(
        &mut controller,
        &backend,
        BridgeAction::PlayLibraryItem {
            uri: uri_video.clone(),
        },
    );
    let toggled = run(
        &mut controller,
        &backend,
        BridgeAction::ToggleFavorite {
            uri: uri_video.clone(),
            title: Some("Clip".to_string()),
            media_kind: Some(MediaKind::Video),
        },
    );
    assert!(toggled.contains(&ControllerEvent::FavoritesChanged));
    let snap = snapshot(&controller, &backend);
    assert!(snap.is_favorite);
    assert_eq!(snap.content.favorites.len(), 1);
    assert_eq!(snap.content.favorites[0].title, "Clip");
    assert!(
        snap.content
            .library_items
            .iter()
            .find(|item| item.uri == uri_video)
            .unwrap()
            .favorite
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::ToggleFavorite {
            uri: uri_audio.clone(),
            title: Some("Song".to_string()),
            media_kind: Some(MediaKind::Audio),
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::QueryFavorites {
            query: "clip".to_string(),
        },
    );
    let filtered_favorites = snapshot(&controller, &backend);
    assert_eq!(filtered_favorites.content.favorites.len(), 1);
    assert_eq!(filtered_favorites.content.favorites[0].uri, uri_video);
    assert_eq!(filtered_favorites.content.favorites_query, "clip");
    run(
        &mut controller,
        &backend,
        BridgeAction::QueryFavorites {
            query: String::new(),
        },
    );
    assert_eq!(snapshot(&controller, &backend).content.favorites.len(), 2);
    run(
        &mut controller,
        &backend,
        BridgeAction::RemoveFavorite {
            uri: uri_video.clone(),
        },
    );
    assert_eq!(snapshot(&controller, &backend).content.favorites.len(), 1);
    assert!(!snapshot(&controller, &backend).is_favorite);
    // Play All favorites uses only matching entries (and all stored entries,
    // not a 500-row UI page).
    run(
        &mut controller,
        &backend,
        BridgeAction::QueryFavorites {
            query: String::new(),
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::PlayFavorites {
            query: Some("song".to_string()),
        },
    );
    assert_eq!(controller.playlist().len(), 1);
    assert_eq!(controller.playlist().items()[0].title, "Song");

    // History row creation through playback + delete/clear actions.
    controller
        .db()
        .record_play(&uri_video, "Clip", 120.0)
        .unwrap();
    controller
        .db()
        .record_play(&uri_audio, "Song", 60.0)
        .unwrap();
    let before_delete = snapshot(&controller, &backend);
    assert_eq!(before_delete.content.history.len(), 2);
    let deleted = run(
        &mut controller,
        &backend,
        BridgeAction::DeleteHistory {
            uri: uri_video.clone(),
        },
    );
    assert!(deleted.contains(&ControllerEvent::HistoryChanged));
    let after_delete = snapshot(&controller, &backend);
    assert_eq!(after_delete.content.history.len(), 1);
    assert_eq!(after_delete.content.history[0].uri, uri_audio);
    let cleared = run(&mut controller, &backend, BridgeAction::ClearHistory);
    assert!(cleared.contains(&ControllerEvent::HistoryChanged));
    assert!(snapshot(&controller, &backend).content.history.is_empty());

    // Tags: add/remove actions update item tags, all_tags and tag filtering.
    run(
        &mut controller,
        &backend,
        BridgeAction::AddMediaTag {
            uri: uri_video.clone(),
            tag: "  Sci-Fi ".to_string(),
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::AddMediaTag {
            uri: uri_audio.clone(),
            tag: "Live".to_string(),
        },
    );
    let tagged = snapshot(&controller, &backend);
    assert_eq!(tagged.content.all_tags.len(), 2);
    assert!(
        tagged
            .content
            .media_tags
            .iter()
            .any(|tag| { tag.uri == uri_video && tag.tags == vec!["Sci-Fi".to_string()] })
    );
    assert!(
        tagged
            .content
            .library_items
            .iter()
            .find(|item| item.uri == uri_video)
            .unwrap()
            .tags
            .contains(&"Sci-Fi".to_string())
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::SetLibraryFilter {
            filter: LibraryFilter {
                tag: Some("sci-fi".to_string()),
                ..LibraryFilter::default()
            },
        },
    );
    let by_tag = snapshot(&controller, &backend);
    assert_eq!(by_tag.content.library_items.len(), 1);
    assert_eq!(by_tag.content.library_items[0].uri, uri_video);
    run(
        &mut controller,
        &backend,
        BridgeAction::RemoveMediaTag {
            uri: uri_video.clone(),
            tag: "  Sci-Fi ".to_string(),
        },
    );
    assert!(
        !snapshot(&controller, &backend)
            .content
            .all_tags
            .contains(&"Sci-Fi".to_string())
    );

    // Restore unfiltered library, create saved playlist, add favorite + history
    // and exercise merged global search categories with Prism i18n keys.
    run(
        &mut controller,
        &backend,
        BridgeAction::SetLibraryFilter {
            filter: LibraryFilter::default(),
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::CreateSavedPlaylist {
            name: "Clip Collection".to_string(),
        },
    );
    controller
        .db()
        .record_play(&uri_video, "Clip", 120.0)
        .unwrap();
    run(
        &mut controller,
        &backend,
        BridgeAction::ToggleFavorite {
            uri: uri_video.clone(),
            title: Some("Clip".to_string()),
            media_kind: Some(MediaKind::Video),
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::GlobalSearch {
            query: "clip".to_string(),
        },
    );
    let search = snapshot(&controller, &backend);
    assert_eq!(search.content.global_search_query, "clip");
    assert!(!search.content.global_search.is_empty());
    let kinds: HashSet<&str> = search
        .content
        .global_search
        .iter()
        .map(|hit| hit.kind.as_str())
        .collect();
    assert!(kinds.contains("library"));
    assert!(kinds.contains("favorite"));
    assert!(kinds.contains("history"));
    assert!(kinds.contains("saved_playlist"));
    let catalog = include_str!("../../../crates/lumina-ui/assets/i18n_catalog.tsv");
    let catalog_keys: HashSet<&str> = catalog
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| line.split('\t').next())
        .collect();
    for hit in &search.content.global_search {
        assert!(
            catalog_keys.contains(hit.category_key.as_str()),
            "global search category key '{}' must exist in Prism catalog",
            hit.category_key
        );
    }
    run(
        &mut controller,
        &backend,
        BridgeAction::GlobalSearch {
            query: "   ".to_string(),
        },
    );
    assert!(
        snapshot(&controller, &backend)
            .content
            .global_search
            .is_empty()
    );

    // Restart persistence for favorites, history, tags and saved playlists.
    drop(controller);
    drop(backend);
    let backend2 = Arc::new(AvPlayerBackend::new());
    let controller2 = controller_with_db(&backend2, LibraryDb::open(&db_path).unwrap());
    let restarted = snapshot(&controller2, &backend2);
    assert_eq!(restarted.content.favorites.len(), 2);
    assert_eq!(restarted.content.history.len(), 1);
    assert_eq!(restarted.content.saved_playlists.len(), 1);
    assert_eq!(restarted.content.all_tags, vec!["Live".to_string()]);
}

#[test]
fn m3u_import_resolves_relative_entries_against_explicit_source_base_dir() {
    let temp = tempfile::tempdir().unwrap();
    let source_dir = temp.path().join("source/album");
    let copied_dir = temp.path().join("playlists");
    std::fs::create_dir_all(source_dir.join("extras")).unwrap();
    std::fs::create_dir_all(&copied_dir).unwrap();
    let song = source_dir.join("song.mp3");
    let clip = source_dir.join("extras/clip.mp4");
    std::fs::write(&song, b"song").unwrap();
    std::fs::write(&clip, b"clip").unwrap();

    // The shell copies the picked playlist into ${filesDir}/playlists/; the
    // relative entries still resolve against the original source directory.
    let copied = copied_dir.join("copied.m3u");
    std::fs::write(&copied, "#EXTM3U\nsong.mp3\nextras/clip.mp4\n").unwrap();
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = new_controller(&backend);
    let events = run(
        &mut controller,
        &backend,
        BridgeAction::ImportM3u {
            path: copied.to_string_lossy().to_string(),
            enqueue: false,
            base_dir: Some(source_dir.to_string_lossy().to_string()),
        },
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::PlaylistImported(2))))
    );
    let sources: Vec<MediaSource> = controller
        .playlist()
        .items()
        .iter()
        .map(|item| item.source.clone())
        .collect();
    assert_eq!(
        sources,
        vec![
            MediaSource::LocalPath(song.clone()),
            MediaSource::LocalPath(clip.clone()),
        ]
    );

    // Without base_dir the playlist file's own parent remains the fallback.
    let adjacent = copied_dir.join("adjacent.m3u");
    std::fs::write(&adjacent, "#EXTM3U\nside_by_side.mp3\n").unwrap();
    let backend2 = Arc::new(AvPlayerBackend::new());
    let mut controller2 = new_controller(&backend2);
    let events = run(
        &mut controller2,
        &backend2,
        BridgeAction::ImportM3u {
            path: adjacent.to_string_lossy().to_string(),
            enqueue: false,
            base_dir: None,
        },
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::PlaylistImported(1))))
    );
    assert_eq!(
        controller2.playlist().items()[0].source,
        MediaSource::LocalPath(copied_dir.join("side_by_side.mp3"))
    );
}

#[test]
fn saved_playlist_crud_m3u_roundtrip_smart_playlists_and_enqueue_actions() {
    let (_temp, paths, media_dir) = sandbox_fixture();
    let one = media_dir.join("one.mp4");
    let two = media_dir.join("two.mp4");
    std::fs::write(&one, b"one").unwrap();
    std::fs::write(&two, b"two").unwrap();
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = new_controller(&backend);
    run(
        &mut controller,
        &backend,
        BridgeAction::AddLibraryFolder {
            path: media_dir.to_string_lossy().to_string(),
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::ScanLibraryFolder {
            folder_id: None,
            path: Some(media_dir.to_string_lossy().to_string()),
        },
    );
    let items = snapshot(&controller, &backend).content.library_items;
    assert_eq!(items.len(), 2);
    let uri_one = items
        .iter()
        .find(|item| item.title.contains("one"))
        .unwrap()
        .uri
        .clone();
    let uri_two = items
        .iter()
        .find(|item| item.title.contains("two"))
        .unwrap()
        .uri
        .clone();

    // Saved playlist CRUD + add current + play at position + enqueue + remove.
    run(
        &mut controller,
        &backend,
        BridgeAction::CreateSavedPlaylist {
            name: "Mix".to_string(),
        },
    );
    let playlist_id = snapshot(&controller, &backend).content.saved_playlists[0].id;
    let duplicate = run(
        &mut controller,
        &backend,
        BridgeAction::CreateSavedPlaylist {
            name: "Mix".to_string(),
        },
    );
    assert!(duplicate.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::PlaylistAlreadyExists(_))
    )));
    run(
        &mut controller,
        &backend,
        BridgeAction::PlayLibraryItem {
            uri: uri_one.clone(),
        },
    );
    let added = run(
        &mut controller,
        &backend,
        BridgeAction::AddCurrentToSavedPlaylist { playlist_id },
    );
    assert!(added.contains(&ControllerEvent::SavedPlaylistsChanged));
    run(
        &mut controller,
        &backend,
        BridgeAction::PlayLibraryItem {
            uri: uri_two.clone(),
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::AddCurrentToSavedPlaylist { playlist_id },
    );
    let snap = snapshot(&controller, &backend);
    assert_eq!(snap.content.saved_playlists[0].items.len(), 2);
    run(
        &mut controller,
        &backend,
        BridgeAction::PlaySavedPlaylist {
            playlist_id,
            position: Some(1),
        },
    );
    assert_eq!(controller.playlist().len(), 2);
    assert_eq!(controller.playlist().current_index(), Some(1));
    assert_eq!(
        controller.snapshot().source,
        Some(MediaSource::from_storage_uri(&uri_two))
    );
    backend.drain_ops();
    run(
        &mut controller,
        &backend,
        BridgeAction::EnqueueSavedPlaylist { playlist_id },
    );
    assert_eq!(controller.playlist().len(), 4);
    run(
        &mut controller,
        &backend,
        BridgeAction::RemoveSavedPlaylistItem {
            playlist_id,
            position: 0,
        },
    );
    assert_eq!(
        snapshot(&controller, &backend).content.saved_playlists[0]
            .items
            .len(),
        1
    );
    let renamed = run(
        &mut controller,
        &backend,
        BridgeAction::RenameSavedPlaylist {
            id: playlist_id,
            name: "Mix Renamed".to_string(),
        },
    );
    assert!(renamed.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert_eq!(
        snapshot(&controller, &backend).content.saved_playlists[0].name,
        "Mix Renamed"
    );

    // M3U export from queue then import into a fresh controller.
    let export_path = paths.data_dir.join("exports/queue.m3u");
    let export_events = run(
        &mut controller,
        &backend,
        BridgeAction::ExportM3u {
            path: export_path.to_string_lossy().to_string(),
        },
    );
    // Success emits no Notice/OSD event; the shell shows its localized
    // PlaylistExported message only after confirming no error event occurred.
    assert!(export_events.is_empty());
    let exported = std::fs::read_to_string(&export_path).unwrap();
    assert!(exported.starts_with("#EXTM3U"));
    assert!(exported.contains("one.mp4"));
    assert!(exported.contains("two.mp4"));

    // Export failure surfaces an error OSD (never a success Notice).
    let blocking_file = paths.data_dir.join("not-a-directory");
    std::fs::write(&blocking_file, b"x").unwrap();
    let failed_export_path = blocking_file.join("queue.m3u");
    let failed_export_events = run(
        &mut controller,
        &backend,
        BridgeAction::ExportM3u {
            path: failed_export_path.to_string_lossy().to_string(),
        },
    );
    assert!(failed_export_events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::Error(message)) if message.contains("failed to export playlist")
    )));
    assert!(
        !failed_export_events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Notice(_)))
    );

    let backend2 = Arc::new(AvPlayerBackend::new());
    let mut controller2 = new_controller(&backend2);
    let import_events = run(
        &mut controller2,
        &backend2,
        BridgeAction::ImportM3u {
            path: export_path.to_string_lossy().to_string(),
            enqueue: false,
            base_dir: None,
        },
    );
    assert!(
        import_events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::PlaylistImported(4))))
    );
    assert_eq!(controller2.playlist().len(), 4);

    // Save queue as playlist respects overwrite and never leaks the reserved
    // internal saved queue name.
    run(
        &mut controller2,
        &backend2,
        BridgeAction::SaveQueueAsPlaylist {
            name: "Saved Queue Copy".to_string(),
            overwrite: false,
        },
    );
    let snap2 = snapshot(&controller2, &backend2);
    assert!(
        snap2
            .content
            .saved_playlists
            .iter()
            .all(|playlist| playlist.name != "__lumina_saved_queue__")
    );
    assert!(
        snap2
            .content
            .saved_playlists
            .iter()
            .any(|playlist| playlist.name == "Saved Queue Copy" && playlist.items.len() == 4)
    );

    // SaveQueueAsPlaylist with overwrite=true replaces the existing playlist
    // items in place while overwrite=false reports the duplicate OSD.
    let overwrite_name = "Overwrite Me";
    run(
        &mut controller2,
        &backend2,
        BridgeAction::SaveQueueAsPlaylist {
            name: overwrite_name.to_string(),
            overwrite: false,
        },
    );
    let before_overwrite = snapshot(&controller2, &backend2);
    let overwrite_id = before_overwrite
        .content
        .saved_playlists
        .iter()
        .find(|playlist| playlist.name == overwrite_name)
        .expect("overwrite playlist created")
        .id;
    assert_eq!(
        before_overwrite
            .content
            .saved_playlists
            .iter()
            .find(|playlist| playlist.id == overwrite_id)
            .unwrap()
            .items
            .len(),
        4
    );
    run(&mut controller2, &backend2, BridgeAction::ClearPlaylist);
    run(
        &mut controller2,
        &backend2,
        BridgeAction::OpenSource {
            source: MediaSource::Uri("file:///sandbox/overwrite-only.mp4".to_string()),
        },
    );
    let duplicate_save = run(
        &mut controller2,
        &backend2,
        BridgeAction::SaveQueueAsPlaylist {
            name: overwrite_name.to_string(),
            overwrite: false,
        },
    );
    assert!(duplicate_save.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::PlaylistAlreadyExists(name)) if name == overwrite_name
    )));
    let replaced = run(
        &mut controller2,
        &backend2,
        BridgeAction::SaveQueueAsPlaylist {
            name: overwrite_name.to_string(),
            overwrite: true,
        },
    );
    assert!(replaced.contains(&ControllerEvent::SavedPlaylistsChanged));
    let after_overwrite = snapshot(&controller2, &backend2);
    let overwritten = after_overwrite
        .content
        .saved_playlists
        .iter()
        .find(|playlist| playlist.name == overwrite_name)
        .expect("overwritten playlist present");
    assert_eq!(overwritten.id, overwrite_id);
    assert_eq!(overwritten.items.len(), 1);
    assert_eq!(
        overwritten.items[0].uri,
        "file:///sandbox/overwrite-only.mp4"
    );

    // Delete saved playlist removes it from the snapshot.
    let copy_id = snap2
        .content
        .saved_playlists
        .iter()
        .find(|playlist| playlist.name == "Saved Queue Copy")
        .unwrap()
        .id;
    let deleted = run(
        &mut controller2,
        &backend2,
        BridgeAction::DeleteSavedPlaylist { id: copy_id },
    );
    assert!(deleted.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert!(
        snapshot(&controller2, &backend2)
            .content
            .saved_playlists
            .iter()
            .all(|playlist| playlist.name != "Saved Queue Copy")
    );

    // Built-in smart playlists + custom smart playlist CRUD/play/enqueue use
    // the controller2 library so Recently Added counts indexed items.
    run(
        &mut controller2,
        &backend2,
        BridgeAction::AddLibraryFolder {
            path: media_dir.to_string_lossy().to_string(),
        },
    );
    run(
        &mut controller2,
        &backend2,
        BridgeAction::ScanLibraryFolder {
            folder_id: None,
            path: Some(media_dir.to_string_lossy().to_string()),
        },
    );
    let smart = snapshot(&controller2, &backend2);
    assert_eq!(smart.content.smart_playlists.len(), 4);
    assert!(
        smart
            .content
            .smart_playlists
            .iter()
            .any(|playlist| playlist.kind == "recently_added"
                && playlist.name_key == "SmartPlaylistRecentlyAdded"
                && playlist.item_count == 2)
    );
    let smart_events = run(
        &mut controller2,
        &backend2,
        BridgeAction::PlaySmartPlaylist {
            kind: SmartPlaylistKind::RecentlyAdded,
        },
    );
    assert!(smart_events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(controller2.playlist().len(), 2);

    let draft = CoreDraft {
        name: "Videos".to_string(),
        media_kind: lumina_core::SmartPlaylistMediaKind::Video,
        query: "one".to_string(),
        limit: 10,
        ..CoreDraft::default()
    };
    let created = run(
        &mut controller2,
        &backend2,
        BridgeAction::CreateCustomSmartPlaylist {
            draft: draft.clone(),
        },
    );
    assert!(created.contains(&ControllerEvent::SavedPlaylistsChanged));
    let custom = snapshot(&controller2, &backend2);
    assert_eq!(custom.content.custom_smart_playlists.len(), 1);
    let custom_id = custom.content.custom_smart_playlists[0].playlist.id;
    assert_eq!(custom.content.custom_smart_playlists[0].item_count, 1);
    run(
        &mut controller2,
        &backend2,
        BridgeAction::PlayCustomSmartPlaylist { id: custom_id },
    );
    assert_eq!(controller2.playlist().len(), 1);
    run(
        &mut controller2,
        &backend2,
        BridgeAction::EnqueueCustomSmartPlaylist { id: custom_id },
    );
    assert_eq!(controller2.playlist().len(), 2);
    let updated = run(
        &mut controller2,
        &backend2,
        BridgeAction::UpdateCustomSmartPlaylist {
            id: custom_id,
            draft: CoreDraft {
                name: "Videos All".to_string(),
                media_kind: lumina_core::SmartPlaylistMediaKind::Video,
                limit: 10,
                ..CoreDraft::default()
            },
        },
    );
    assert!(updated.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert_eq!(
        snapshot(&controller2, &backend2)
            .content
            .custom_smart_playlists[0]
            .playlist
            .name,
        "Videos All"
    );
    let deleted_custom = run(
        &mut controller2,
        &backend2,
        BridgeAction::DeleteCustomSmartPlaylist { id: custom_id },
    );
    assert!(deleted_custom.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert!(
        snapshot(&controller2, &backend2)
            .content
            .custom_smart_playlists
            .is_empty()
    );
}

#[test]
fn content_capability_projection_is_honest_and_gates_actions() {
    let caps = AvPlayerCapabilities::ohos_v1();
    let response = BridgeCapabilitiesResponse::from_capabilities(caps.clone());
    let value = serde_json::to_value(&response).unwrap();
    let parity_strings: Vec<String> = value["parityCapabilities"]["features"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item.as_str().unwrap().to_string())
        .collect();
    let parity = lumina_mobile_core::UiParityCapabilities::from_feature_strings(parity_strings);
    let for_parity = lumina_mobile_core::UiP2PlatformCapabilities::from_parity(&parity);
    assert!(for_parity.media_library);
    assert!(for_parity.history_playlists_favorites_search);
    assert!(for_parity.themes_locale);
    assert!(for_parity.keyboard_pointer_shortcuts);
    assert!(!for_parity.background_audio_mini_player);
    assert!(!for_parity.media_session);
    assert_eq!(
        value["p2Capabilities"]["mediaLibrary"],
        json!(for_parity.media_library)
    );
    assert_eq!(
        value["p2Capabilities"]["historyPlaylistsFavoritesSearch"],
        json!(for_parity.history_playlists_favorites_search)
    );
    assert_eq!(
        value["p2Capabilities"]["backgroundAudioMiniPlayer"],
        json!(for_parity.background_audio_mini_player)
    );
    assert_eq!(
        value["p2Capabilities"]["mediaSession"],
        json!(for_parity.media_session)
    );
    assert_eq!(value["platformCapabilities"]["externalFfmpeg"], false);
    assert_eq!(value["platformCapabilities"]["externalYtdlp"], false);
    for key in [
        "glslShadersMpvFilters",
        "ytdlpStreamResolution",
        "ffmpegCliDependentFeatures",
    ] {
        assert_eq!(value["exemptions"][key]["supported"], false);
    }

    // Unknown future parity strings remain preserved alongside the new flags.
    let mut customized = value;
    customized["parityCapabilities"]["features"] =
        json!(["library_scan", "future_p2_feature", "search"]);
    let parsed: BridgeCapabilitiesResponse = serde_json::from_value(customized).unwrap();
    assert!(parsed.parity_capabilities.declares("future_p2_feature"));
    assert_eq!(
        parsed.parity_capabilities.unknown_features(),
        vec!["future_p2_feature".to_string()]
    );

    // Undeclared groups reject their actions instead of silently succeeding.
    let none = ParityCapabilities::none();
    for (action, expected) in [
        (BridgeAction::ListLibraryFolders, "media library"),
        (BridgeAction::ListHistory, "playback history"),
        (BridgeAction::ListSavedPlaylists, "saved playlists"),
        (BridgeAction::ToggleCurrentFavorite, "favorites"),
        (
            BridgeAction::GlobalSearch {
                query: "x".to_string(),
            },
            "global search",
        ),
    ] {
        let err = validate_content_action(&action, &none, &caps).unwrap_err();
        assert!(err.starts_with("invalid_action:"), "{err}");
        assert!(err.contains(expected), "{err}");
    }
    let declared = caps.parity_capabilities();
    assert!(validate_content_action(&BridgeAction::ListLibraryFolders, &declared, &caps).is_ok());

    // Network media references remain gated by the network capability.
    let mut offline = caps.clone();
    offline.supports_network = false;
    let err = validate_content_action(
        &BridgeAction::PlayHistory {
            uri: "https://example.com/a.m3u8".to_string(),
        },
        &declared,
        &offline,
    )
    .unwrap_err();
    assert!(err.contains("INTERNET"), "{err}");

    // Path/name validation rejects malformed or unsafe actions cleanly.
    let temp = tempfile::tempdir().unwrap();
    let folder = temp.path().join("media");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("list.m3u");
    std::fs::write(&file, "#EXTM3U\n").unwrap();
    let caps = AvPlayerCapabilities::ohos_v1();
    let ok = validate_content_action(
        &BridgeAction::AddLibraryFolder {
            path: folder.to_string_lossy().to_string(),
        },
        &declared,
        &caps,
    );
    assert!(ok.is_ok(), "{ok:?}");
    for invalid in [
        BridgeAction::AddLibraryFolder {
            path: "relative/media".to_string(),
        },
        BridgeAction::AddLibraryFolder {
            path: "/sandbox/../escape".to_string(),
        },
        BridgeAction::AddLibraryFolder {
            path: folder.join("missing").to_string_lossy().to_string(),
        },
        BridgeAction::ScanLibraryFolder {
            folder_id: None,
            path: None,
        },
        BridgeAction::ScanLibraryFolder {
            folder_id: Some(1),
            path: Some(folder.to_string_lossy().to_string()),
        },
        BridgeAction::RemoveLibraryFolder { id: 0 },
        BridgeAction::CreateSavedPlaylist {
            name: "   ".to_string(),
        },
        BridgeAction::CreateSavedPlaylist {
            name: "__lumina_saved_queue__".to_string(),
        },
        BridgeAction::ImportM3u {
            path: folder.join("missing.m3u").to_string_lossy().to_string(),
            enqueue: false,
            base_dir: None,
        },
        BridgeAction::ImportM3u {
            path: file.to_string_lossy().to_string(),
            enqueue: false,
            base_dir: Some("relative/base".to_string()),
        },
        BridgeAction::ExportM3u {
            path: folder.join("out.txt").to_string_lossy().to_string(),
        },
        BridgeAction::AddMediaTag {
            uri: uri_non_empty(),
            tag: "   ".to_string(),
        },
        BridgeAction::PlayLibraryItem {
            uri: "relative.mp4".to_string(),
        },
        BridgeAction::PlayLibraryItem {
            uri: "/sandbox/../escape.mp4".to_string(),
        },
        BridgeAction::PlayLibraryItem {
            uri: "file:///sandbox/../escape.mp4".to_string(),
        },
        BridgeAction::DeleteHistory {
            uri: " ".to_string(),
        },
    ] {
        assert!(
            validate_content_action(&invalid, &declared, &caps).is_err(),
            "expected invalid action to be rejected: {invalid:?}"
        );
    }
    assert!(
        validate_bridge_action(
            &BridgeAction::ExportM3u {
                path: folder.join("out.m3u").to_string_lossy().to_string(),
            },
            &caps
        )
        .is_ok()
    );
}

fn uri_non_empty() -> String {
    "/sandbox/media/a.mp4".to_string()
}

#[test]
fn snapshot_old_payload_defaults_and_new_wire_shape() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = new_controller(&backend);
    run(
        &mut controller,
        &backend,
        BridgeAction::QueryHistory { limit: Some(25) },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::SetLibraryFilter {
            filter: LibraryFilter {
                limit: 0,
                ..LibraryFilter::default()
            },
        },
    );
    let snap = snapshot(&controller, &backend);
    let value: Value = serde_json::to_value(&snap).unwrap();
    assert!(value.get("library_folders").is_some());
    assert!(value.get("library_items").is_some());
    assert!(value.get("library_scan").is_some());
    assert!(value.get("history").is_some());
    assert!(value.get("continue_watching").is_some());
    assert!(value.get("saved_playlists").is_some());
    assert!(value.get("favorites").is_some());
    assert!(value.get("media_tags").is_some());
    assert!(value.get("all_tags").is_some());
    assert!(value.get("global_search").is_some());
    assert!(value.get("smart_playlists").is_some());
    assert_eq!(value["is_favorite"], false);
    assert_eq!(value["library_scan"]["status"], "idle");
    assert_eq!(value["library_filter"]["limit"], 500);
    assert_eq!(value["history_limit"], 25);
    let round_trip: BridgeSnapshot = serde_json::from_value(value.clone()).unwrap();
    assert_eq!(round_trip, snap);

    // Old snapshot payloads without any P2 content fields decode to safe
    // defaults (empty lists, idle scan, default filter/history limit).
    let mut legacy = value;
    let object = legacy.as_object_mut().unwrap();
    for key in [
        "library_filter",
        "library_folders",
        "library_items",
        "library_item_match_count",
        "library_scan",
        "history_limit",
        "history",
        "continue_watching",
        "saved_playlists",
        "favorites_query",
        "favorites",
        "media_tags",
        "all_tags",
        "global_search_query",
        "global_search",
        "smart_playlists",
        "custom_smart_playlists",
        "is_favorite",
    ] {
        object.remove(key);
    }
    let legacy_snapshot: BridgeSnapshot = serde_json::from_value(legacy).unwrap();
    assert_eq!(legacy_snapshot.content.library_folders, Vec::new());
    assert_eq!(legacy_snapshot.content.library_items, Vec::new());
    assert_eq!(
        legacy_snapshot.content.library_scan,
        LibraryScanView::default()
    );
    assert_eq!(legacy_snapshot.content.history_limit, 200);
    assert_eq!(
        legacy_snapshot.content.library_filter,
        LibraryFilter::default()
    );
    assert!(!legacy_snapshot.is_favorite);
}

#[test]
fn ohos_content_ui_contract_docs_localization_and_resource_parity() {
    let index_ets = include_str!("../../../ohos/entry/src/main/ets/pages/Index.ets");
    let localization = include_str!("../../../ohos/entry/src/main/ets/common/Localization.ets");
    let bridge_dts = include_str!("../../../ohos/entry/src/main/ets/types/lumina_ohos_bridge.d.ts");
    let readme = include_str!("../../../ohos/README.md");
    let base_strings =
        include_str!("../../../ohos/entry/src/main/resources/base/element/string.json");
    let zh_strings =
        include_str!("../../../ohos/entry/src/main/resources/zh_CN/element/string.json");
    let catalog = include_str!("../../../crates/lumina-ui/assets/i18n_catalog.tsv");

    // Parse the Prism catalog rows (id -> en, zh_cn).
    let mut catalog_rows: HashMap<String, (String, String)> = HashMap::new();
    for line in catalog.lines() {
        if line.starts_with('#') || line.trim().is_empty() {
            continue;
        }
        let columns: Vec<&str> = line.split('\t').collect();
        if columns.len() >= 4 {
            catalog_rows.insert(
                columns[0].to_string(),
                (columns[2].to_string(), columns[3].to_string()),
            );
        }
    }

    // Parse every Localization.ets case and verify EN/zh copy matches the
    // Prism catalog exactly for reused ids; local ids must stay ohos.*.
    let loc_lines: Vec<&str> = localization.lines().collect();
    let mut loc_cases: HashMap<String, (String, String)> = HashMap::new();
    let mut duplicate_cases: Vec<String> = Vec::new();
    for (index, line) in loc_lines.iter().enumerate() {
        let trimmed = line.trim();
        let Some(rest) = trimmed.strip_prefix("case '") else {
            continue;
        };
        let Some(key) = rest.split('\'').next() else {
            continue;
        };
        if !trimmed.ends_with("':") || index + 1 >= loc_lines.len() {
            continue;
        }
        let ret = loc_lines[index + 1].trim();
        let (en, zh): (String, String) = if let Some(literal) = ret
            .strip_prefix("return '")
            .and_then(|value| value.strip_suffix("';"))
        {
            (literal.to_string(), literal.to_string())
        } else {
            let prefix = "return L10n.pick(language, '";
            let suffix = "');";
            let inner = ret
                .strip_prefix(prefix)
                .and_then(|value| value.strip_suffix(suffix))
                .unwrap_or_else(|| {
                    panic!("Localization.ets case '{key}' has an unexpected return: {ret}")
                });
            let (en, zh) = inner.split_once("', '").unwrap_or_else(|| {
                panic!("Localization.ets case '{key}' must have EN and zh values")
            });
            (en.to_string(), zh.to_string())
        };
        if loc_cases.insert(key.to_string(), (en, zh)).is_some() {
            duplicate_cases.push(key.to_string());
        }
    }
    assert!(
        duplicate_cases.is_empty(),
        "Localization.ets has duplicate cases: {duplicate_cases:?}"
    );
    assert!(loc_cases.len() > 100);
    for (key, (en, zh)) in &loc_cases {
        if key.starts_with("ohos.") {
            assert!(
                !catalog_rows.contains_key(key),
                "local key '{key}' unexpectedly exists in Prism catalog; swap it"
            );
        } else {
            let (catalog_en, catalog_zh) = catalog_rows.get(key).unwrap_or_else(|| {
                panic!("Localization.ets key '{key}' is missing from the Prism catalog")
            });
            assert_eq!(en, catalog_en, "EN copy mismatch for Prism key '{key}'");
            assert_eq!(zh, catalog_zh, "zh_CN copy mismatch for Prism key '{key}'");
        }
    }
    let mut local_keys: Vec<&str> = loc_cases
        .keys()
        .filter(|key| key.starts_with("ohos.") && !key.starts_with("ohos.p1."))
        .map(String::as_str)
        .collect();
    local_keys.sort();
    assert_eq!(
        local_keys,
        vec![
            "ohos.platform.limitations",
            "ohos.queue.moveDown",
            "ohos.queue.moveUp",
            "ohos.shortcut.focusNext",
            "ohos.shortcuts.hide",
            "ohos.shortcuts.show",
            "ohos.subtitle.active",
            "ohos.subtitle.applyStyle",
            "ohos.subtitle.unsupportedFormat",
            "ohos.subtitle.use",
        ]
    );

    // P1 shell resource strings follow in-app language through Localization.ets
    // (shared catalog ids where available, otherwise ohos.p1.* local keys
    // mirrored from base/zh_CN string.json). The shell only reads the OS
    // locale_probe resource for `language=system`.
    let base: Value = serde_json::from_str(base_strings).unwrap();
    let zh: Value = serde_json::from_str(zh_strings).unwrap();
    let to_map = |value: &Value| -> HashMap<String, String> {
        value["string"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| {
                (
                    entry["name"].as_str().unwrap().to_string(),
                    entry["value"].as_str().unwrap().to_string(),
                )
            })
            .collect()
    };
    let base_rows = to_map(&base);
    let zh_rows = to_map(&zh);
    let metadata_names = [
        "locale_probe",
        "module_desc",
        "EntryAbility_desc",
        "EntryAbility_label",
        "reason_internet",
        "label_playlist",
        "label_tracks",
        "track_missing",
    ];
    for (key, (en, zh_cn)) in &loc_cases {
        if let Some(name) = key.strip_prefix("ohos.p1.") {
            assert_eq!(
                base_rows.get(name).map(String::as_str),
                Some(en.as_str()),
                "ohos.p1 EN copy mismatch for '{name}'"
            );
            assert_eq!(
                zh_rows.get(name).map(String::as_str),
                Some(zh_cn.as_str()),
                "ohos.p1 zh_CN copy mismatch for '{name}'"
            );
        }
    }
    for (name, en) in &base_rows {
        if metadata_names.contains(&name.as_str()) {
            continue;
        }
        let zh_cn = zh_rows.get(name).expect("zh_CN string name parity");
        let local = loc_cases.get(&format!("ohos.p1.{name}"));
        let shared = loc_cases.iter().any(|(key, values)| {
            !key.starts_with("ohos.") && &values.0 == en && &values.1 == zh_cn
        });
        assert!(
            local.is_some() || shared,
            "P1 resource string '{name}' lacks localized EN/zh coverage"
        );
    }
    assert_eq!(
        index_ets.matches("$r('app.string.").count(),
        1,
        "Index.ets must not read OS-locale P1 strings except locale_probe"
    );
    assert!(index_ets.contains("$r('app.string.locale_probe')"));

    // Every literal l10n/formatTemplate call site in Index.ets resolves to a
    // Localization.ets case, and dynamic displayed keys (categories, smart
    // playlists, OSD message keys) exist too.
    let mut call_keys: HashSet<String> = HashSet::new();
    for prefix in ["l10n('", "formatTemplate('"] {
        let mut rest = index_ets;
        while let Some(pos) = rest.find(prefix) {
            rest = &rest[pos + prefix.len()..];
            if let Some(end) = rest.find('\'') {
                call_keys.insert(rest[..end].to_string());
            }
        }
    }
    assert!(!call_keys.is_empty());
    for key in &call_keys {
        assert!(
            loc_cases.contains_key(key),
            "Index.ets calls l10n/formatTemplate with key '{key}' missing from Localization.ets"
        );
    }
    for key in [
        "GlobalSearchQueue",
        "GlobalSearchLibrary",
        "GlobalSearchFavorites",
        "GlobalSearchHistory",
        "GlobalSearchSaved",
        "SmartPlaylistRecentlyAdded",
        "SmartPlaylistMostPlayed",
        "SmartPlaylistUnwatchedVideos",
        "SmartPlaylistInProgress",
        "OsdError",
        "OsdLibraryScanComplete",
        "OsdLibraryScanFailed",
        "OsdPlaylistAlreadyExists",
        "OsdPlaylistEmpty",
        "OsdPlaylistItemNotFound",
        "OsdPlaylistImportedOne",
        "OsdPlaylistImportedMany",
        "OsdPlaylistReadFailed",
        "OsdPlaylistNoEntries",
        "OsdQueueSorted",
        "OsdQueueReversed",
        "OsdNoQueueDuplicates",
        "OsdQueueDuplicatesRemovedOne",
        "OsdQueueDuplicatesRemovedMany",
        "OsdQueueSortTitleAsc",
        "OsdQueueSortTitleDesc",
        "OsdQueueSortDurationAsc",
        "OsdQueueSortDurationDesc",
        "OsdFavoriteAdded",
        "OsdFavoriteRemoved",
        "OsdLibraryFolderAdded",
        "OsdLibraryFolderRemoved",
        "OsdSmartPlaylistCreated",
        "OsdSmartPlaylistUpdated",
        "OsdSmartPlaylistDeleted",
        "OsdSmartPlaylistAlreadyExists",
        "OsdSmartPlaylistInvalidLimit",
        "OsdSmartPlaylistCreateFailed",
        "OsdSmartPlaylistUpdateFailed",
        "OsdSmartPlaylistDeleteFailed",
    ] {
        assert!(
            catalog_rows.contains_key(key),
            "dynamic displayed key '{key}' must exist in the Prism catalog"
        );
        assert!(
            loc_cases.contains_key(key),
            "dynamic displayed key '{key}' must exist in Localization.ets"
        );
    }
    for key in [
        "ImportMedia",
        "ImportComplete",
        "ImportFailed",
        "ScanFailed",
        "Remove",
        "Delete",
        "AddCurrent",
        "NoCurrentMedia",
        "UnsupportedM3u",
        "PlaylistImportFailed",
    ] {
        assert!(
            catalog_rows.contains_key(key) && loc_cases.contains_key(key),
            "shared Prism key '{key}' must be consumed instead of an ohos.* alias"
        );
    }

    // Bridge declaration documents every additive P2 content snapshot field
    // and action family consumed by the shell, with the singular `subtitle`.
    for token in [
        "library_filter",
        "library_folders",
        "library_items",
        "library_scan",
        "history_limit",
        "continue_watching",
        "saved_playlists",
        "favorites",
        "media_tags",
        "all_tags",
        "global_search",
        "smart_playlists",
        "custom_smart_playlists",
        "scan_library_folder",
        "apply_library_scan",
        "set_library_filter",
        "play_saved_playlist",
        "enqueue_saved_playlist",
        "import_m3u",
        "base_dir",
        "set_subtitle_auto_load",
        "auto_load",
        "export_m3u",
        "toggle_favorite",
        "global_search",
        "play_smart_playlist",
        "create_custom_smart_playlist",
        "sort_queue",
        "reverse_queue",
        "deduplicate_queue",
        "move_playlist_item",
    ] {
        assert!(
            bridge_dts.contains(token),
            "lumina_ohos_bridge.d.ts is missing content token '{token}'"
        );
    }
    assert!(
        bridge_dts.contains("subtitle, playlist_id, media_kind, duration_secs, source"),
        "lumina_ohos_bridge.d.ts must document the singular `subtitle` field"
    );
    assert!(!bridge_dts.contains("subtitles, playlist_id"));

    // New entry points use capability gating, shared Prism/local l10n keys,
    // Prism theme accent methods, focus/picker guards, mutable-key helpers,
    // error-aware success messages, queue ops, custom smart playlist editor
    // and tag removal.
    for token in [
        "this.contentSection()",
        "this.l10n('Library'",
        "this.l10n('History'",
        "this.l10n('SmartPlaylists'",
        "this.l10n('WelcomeContinueWatching'",
        "this.l10n('P2ClearHistoryConfirm'",
        "this.l10n('Remove'",
        "this.l10n('AddCurrent'",
        "this.l10n('ImportMedia'",
        "this.l10n('SmartPlaylistNew'",
        "this.l10n('ohos.queue.moveUp'",
        ".enabled(this.librarySupported",
        ".enabled(this.favoriteSupported",
        ".enabled(this.searchSupported",
        ".enabled(this.historySupported",
        ".enabled(this.playlistsSupported",
        "this.accentSoft()",
        "this.accentBorder()",
        "this.pickerActive = true;",
        "this.textInputFocused = true;",
        "if (this.textInputFocused || this.pickerActive)",
        "private libraryFolderKey(",
        "private libraryItemKey(",
        "private historyEntryKey(",
        "private smartPlaylistKey(",
        "private savedPlaylistKey(",
        "private customSmartPlaylistKey(",
        "this.libraryFolderKey(folder)",
        "this.libraryItemKey(item)",
        "this.historyEntryKey(",
        "this.smartPlaylistKey(playlist)",
        "this.savedPlaylistKey(playlist)",
        "this.customSmartPlaylistKey(playlist)",
        "item.favorite",
        "item.tags.join",
        "resume.position_secs",
        "resume.watched",
        "thumb.bucket_width_secs",
        "probe.metadata_empty",
        "savedPlaylistItemKey(playlist.id, item, index)",
        "folder.item_count",
        "folder.last_scanned_at",
        "this.dispatchActionOutcome(",
        "this.eventsContainError(outcome.events)",
        "this.libraryScan.status !== 'failed'",
        "this.message = '';",
        "handleExportM3u",
        "private handleQueueSort(",
        "private handleQueueReverse(",
        "private handleQueueDeduplicate(",
        "private handleQueueMove(",
        "action: 'sort_queue'",
        "action: 'reverse_queue'",
        "action: 'deduplicate_queue'",
        "action: 'move_playlist_item'",
        "private handleOpenNewSmartPlaylist(",
        "private handleEditSmartPlaylist(",
        "private handleSaveSmartPlaylist(",
        "private handleDeleteCustomSmartPlaylist(",
        "action: 'create_custom_smart_playlist'",
        "action: 'update_custom_smart_playlist'",
        "action: 'delete_custom_smart_playlist'",
        "private handleRemoveTagFromCurrent(",
        "action: 'remove_media_tag'",
        "this.localizedOsdText(event)",
        "event.message_key",
        "failed to export playlist:",
        "this.formatTemplate('ExportFailed'",
        "this.handlePlayFavoriteItem(favorite)",
        "this.handleEnqueueFavoriteItem(favorite)",
        "if (!this.favoriteSupported || !this.librarySupported)",
        "if (!this.playlistsSupported)",
        "if (!this.librarySupported)",
        "this.currentMediaTags()",
        "action: 'set_subtitle_auto_load'",
        "this.handleSubtitleAutoLoadToggle()",
        "this.l10n('SettingsAutoLoadSubs'",
        "private sourceDirectoryForUri(",
        "const sourceBaseDir: string = this.sourceDirectoryForUri(uri);",
        "importAction.base_dir = sourceBaseDir;",
        "private orientationLabelForStep(",
    ] {
        assert!(
            index_ets.contains(token),
            "Index.ets content UI is missing expected token '{token}'"
        );
    }
    assert!(
        !index_ets.contains("action: 'scan_library_folder', folder_id: ids[i], path: '"),
        "scan action must send folder_id with null path"
    );
    // Canonical parity feature precedence: legacy aliases only converted when
    // the canonical list is empty, never OR'd into the derived flags.
    assert!(index_ets.contains("if (parity.length === 0) {"));
    assert!(!index_ets.contains("legacyThemesLocale ||"));
    assert!(!index_ets.contains("legacyShortcuts ||"));
    assert!(!index_ets.contains("legacyMediaLibrary\n        ||"));
    assert!(!index_ets.contains("legacyHistoryContent ||"));
    assert!(index_ets.contains("this.librarySupported = this.hasParityFeature('library_scan') && this.hasParityFeature('library_resume');"));
    // Focus guard coverage grew with the new content/editor inputs.
    assert!(index_ets.matches(".onFocus(() => {").count() >= 12);

    // M3U source-base resolution and performance bounds are documented.
    assert!(readme.contains("relative entries"));
    assert!(readme.contains("base_dir"));
    assert!(readme.contains("${filesDir}/playlists"));
    assert!(readme.contains("ContentSnapshotCache"));
    assert!(readme.contains("MAX_FAVORITES_PROJECTION"));
    assert!(!readme.contains("no P2 UI toggle for `auto_load` yet"));
    assert!(!readme.contains("P1 resource strings remain selected by the OS locale"));
    assert!(!readme.contains("P1 resource strings keep\n  the OHOS system resource selection"));

    // Base and zh_CN string resources stay in exact name parity.
    let names = |value: &Value| -> Vec<String> {
        let mut names: Vec<String> = value["string"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["name"].as_str().unwrap().to_string())
            .collect();
        names.sort();
        names
    };
    assert_eq!(names(&base), names(&zh));
}

#[test]
fn queue_sort_reverse_deduplicate_and_reorder_actions_drive_shared_controller() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = new_controller(&backend);
    let source_b = MediaSource::Uri("file:///sandbox/b.mp4".to_string());
    let source_a = MediaSource::Uri("file:///sandbox/a.mp4".to_string());
    run(
        &mut controller,
        &backend,
        BridgeAction::OpenSources {
            sources: vec![source_b, source_a.clone()],
        },
    );
    run(
        &mut controller,
        &backend,
        BridgeAction::EnqueueSources {
            sources: vec![source_a],
        },
    );
    assert_eq!(controller.playlist().len(), 3);

    let sorted = run(
        &mut controller,
        &backend,
        BridgeAction::SortQueue {
            sort_by: QueueSortBy::TitleAsc,
        },
    );
    assert!(sorted.contains(&ControllerEvent::PlaylistChanged));
    let titles = |controller: &PlaybackController| -> Vec<String> {
        controller
            .playlist()
            .items()
            .iter()
            .map(|item| item.title.clone())
            .collect()
    };
    assert_eq!(
        titles(&controller),
        vec![
            "a.mp4".to_string(),
            "a.mp4".to_string(),
            "b.mp4".to_string()
        ]
    );

    let reversed = run(&mut controller, &backend, BridgeAction::ReverseQueue);
    assert!(reversed.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(
        titles(&controller),
        vec![
            "b.mp4".to_string(),
            "a.mp4".to_string(),
            "a.mp4".to_string()
        ]
    );

    let deduped = run(&mut controller, &backend, BridgeAction::DeduplicateQueue);
    assert!(deduped.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(
        titles(&controller),
        vec!["b.mp4".to_string(), "a.mp4".to_string()]
    );

    let moved = run(
        &mut controller,
        &backend,
        BridgeAction::MovePlaylistItem { from: 0, to: 1 },
    );
    assert!(moved.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(
        titles(&controller),
        vec!["a.mp4".to_string(), "b.mp4".to_string()]
    );
}

#[test]
fn content_osd_events_emit_stable_localization_keys_and_keep_legacy_text() {
    let events: Vec<BridgeEvent> = vec![
        ControllerEvent::Osd(OsdMessage::LibraryScanComplete(2)),
        ControllerEvent::Osd(OsdMessage::PlaylistAlreadyExists("Mix".to_string())),
        ControllerEvent::Osd(OsdMessage::PlaylistEmpty),
        ControllerEvent::Osd(OsdMessage::PlaylistItemNotFound),
        ControllerEvent::Osd(OsdMessage::LibraryScanFailed("disk full".to_string())),
        ControllerEvent::Osd(OsdMessage::Error(
            "ohos: failed to export playlist: io".to_string(),
        )),
        ControllerEvent::Osd(OsdMessage::QueueDuplicatesRemoved(1)),
        ControllerEvent::Osd(OsdMessage::PlaylistImported(3)),
    ]
    .into_iter()
    .map(BridgeEvent::from)
    .collect();
    let value = serde_json::to_value(&events).unwrap();
    assert_eq!(value[0]["message_key"], "OsdLibraryScanComplete");
    assert_eq!(value[0]["message_args"], json!(["2"]));
    assert_eq!(value[0]["text"], "Library scan complete: 2 items");
    assert_eq!(value[1]["message_key"], "OsdPlaylistAlreadyExists");
    assert_eq!(value[1]["message_args"], json!(["Mix"]));
    assert_eq!(value[2]["message_key"], "OsdPlaylistEmpty");
    assert_eq!(value[3]["message_key"], "OsdPlaylistItemNotFound");
    assert_eq!(value[4]["message_key"], "OsdLibraryScanFailed");
    assert_eq!(value[4]["message_args"], json!(["disk full"]));
    assert_eq!(value[5]["message_key"], "OsdError");
    assert_eq!(
        value[5]["message_args"],
        json!(["ohos: failed to export playlist: io"])
    );
    assert_eq!(value[6]["message_key"], "OsdQueueDuplicatesRemovedOne");
    assert_eq!(value[7]["message_key"], "OsdPlaylistImportedMany");
    assert_eq!(value[7]["message_args"], json!(["3"]));

    // Legacy OSD payloads without additive fields still decode and keep text.
    let legacy: BridgeEvent =
        serde_json::from_value(json!({"event": "osd", "kind": "volume", "text": "Volume 50%"}))
            .unwrap();
    match legacy {
        BridgeEvent::Osd {
            kind,
            text,
            message_key,
            message_args,
        } => {
            assert_eq!(kind, "volume");
            assert_eq!(text, "Volume 50%");
            assert_eq!(message_key, None);
            assert!(message_args.is_empty());
        }
        other => panic!("unexpected event {other:?}"),
    }
}

#[test]
fn content_snapshot_cache_recomputes_only_when_invalidated() {
    let backend = Arc::new(AvPlayerBackend::new());
    let controller = new_controller(&backend);
    let mut cache = ContentSnapshotCache::new();
    let session = ContentSessionState::default();
    let scan = LibraryScanView::default();
    let initial = cache.snapshot(&controller, &session, &scan).clone();
    assert!(initial.all_tags.is_empty());

    controller
        .db()
        .add_tag("/sandbox/cache-check.mp4", "cached")
        .unwrap();
    let still_cached = cache.snapshot(&controller, &session, &scan).clone();
    assert!(still_cached.all_tags.is_empty());
    cache.invalidate();
    let refreshed = cache.snapshot(&controller, &session, &scan).clone();
    assert_eq!(refreshed.all_tags, vec!["cached".to_string()]);
}
