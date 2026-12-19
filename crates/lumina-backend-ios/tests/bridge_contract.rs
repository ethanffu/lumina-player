use std::sync::Arc;

use lumina_backend_ios::{
    BridgeAction, BridgeEvent, BridgeSnapshot, IosBackend, IosEvent, IosEventKind, IosOpKind,
    execute_action, parse_bridge_action, parse_ios_event,
};
use lumina_core::{
    Config, ControllerEvent, HwDecMode, LibraryDb, MediaSource, OsdMessage, PlaybackBackend,
    PlaybackController, PlaybackStatus, RepeatMode,
};
use serde_json::json;

fn controller(backend: &Arc<IosBackend>) -> PlaybackController {
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    PlaybackController::new(
        backend_trait,
        LibraryDb::open_in_memory().unwrap(),
        Config::default(),
    )
}

#[test]
fn bridge_action_json_shapes_and_error_prefixes() {
    let cases = [
        (
            r#"{"action":"open_source","source":{"uri":"file:///sandbox/a.mp4"}}"#,
            BridgeAction::OpenSource {
                source: MediaSource::Uri("file:///sandbox/a.mp4".to_string()),
            },
        ),
        (
            r#"{"action":"open_sources","sources":[{"uri":"file:///sandbox/a.mp4"},{"local_path":"/sandbox/b.mp4"}]}"#,
            BridgeAction::OpenSources {
                sources: vec![
                    MediaSource::Uri("file:///sandbox/a.mp4".to_string()),
                    MediaSource::LocalPath("/sandbox/b.mp4".into()),
                ],
            },
        ),
        (
            r#"{"action":"enqueue_sources","sources":[{"uri":"file:///sandbox/a.mp4"}]}"#,
            BridgeAction::EnqueueSources {
                sources: vec![MediaSource::Uri("file:///sandbox/a.mp4".to_string())],
            },
        ),
        (r#"{"action":"play"}"#, BridgeAction::Play),
        (r#"{"action":"pause"}"#, BridgeAction::Pause),
        (r#"{"action":"toggle_pause"}"#, BridgeAction::TogglePause),
        (r#"{"action":"stop"}"#, BridgeAction::Stop),
        (
            r#"{"action":"seek_absolute","seconds":12.5}"#,
            BridgeAction::SeekAbsolute { seconds: 12.5 },
        ),
        (
            r#"{"action":"seek_relative","delta_secs":-5.0}"#,
            BridgeAction::SeekRelative { delta_secs: -5.0 },
        ),
        (
            r#"{"action":"set_volume","volume":80.0}"#,
            BridgeAction::SetVolume { volume: 80.0 },
        ),
        (
            r#"{"action":"set_muted","muted":true}"#,
            BridgeAction::SetMuted { muted: true },
        ),
        (
            r#"{"action":"set_speed","speed":1.25}"#,
            BridgeAction::SetSpeed { speed: 1.25 },
        ),
        (
            r#"{"action":"set_audio_track","track_id":2}"#,
            BridgeAction::SetAudioTrack { track_id: Some(2) },
        ),
        (
            r#"{"action":"set_subtitle_track","track_id":null}"#,
            BridgeAction::SetSubtitleTrack { track_id: None },
        ),
        (
            r#"{"action":"add_external_subtitle","path":"/sandbox/subs.srt"}"#,
            BridgeAction::AddExternalSubtitle {
                path: "/sandbox/subs.srt".into(),
            },
        ),
        (r#"{"action":"next_track"}"#, BridgeAction::NextTrack),
        (
            r#"{"action":"previous_track"}"#,
            BridgeAction::PreviousTrack,
        ),
        (
            r#"{"action":"play_playlist_index","index":2}"#,
            BridgeAction::PlayPlaylistIndex { index: 2 },
        ),
        (
            r#"{"action":"remove_playlist_item","index":1}"#,
            BridgeAction::RemovePlaylistItem { index: 1 },
        ),
        (
            r#"{"action":"clear_playlist"}"#,
            BridgeAction::ClearPlaylist,
        ),
        (
            r#"{"action":"set_repeat_mode","mode":"repeat_all"}"#,
            BridgeAction::SetRepeatMode {
                mode: RepeatMode::RepeatAll,
            },
        ),
        (
            r#"{"action":"set_hwdec","mode":"auto-safe"}"#,
            BridgeAction::SetHwdec {
                mode: HwDecMode::AutoSafe,
            },
        ),
        (
            r#"{"action":"set_hwdec","mode":"videotoolbox"}"#,
            BridgeAction::SetHwdec {
                mode: HwDecMode::VideoToolbox,
            },
        ),
        (
            r#"{"action":"set_ab_loop","a":1.0,"b":null}"#,
            BridgeAction::SetAbLoop {
                a: Some(1.0),
                b: None,
            },
        ),
        (
            r#"{"action":"query_library","kind":"audio","query":"song","sort_by":"duration_asc","watched":"watched","tag":"t","offset":5,"limit":25}"#,
            BridgeAction::QueryLibrary {
                kind: Some(lumina_core::MediaKind::Audio),
                query: "song".to_string(),
                sort_by: lumina_core::LibrarySortBy::DurationAsc,
                watched: lumina_backend_ios::LibraryWatchedFilter::Watched,
                tag: Some("t".to_string()),
                offset: 5,
                limit: 25,
            },
        ),
        (
            r#"{"action":"toggle_favorite","uri":"/sandbox/a.mp4","title":"A"}"#,
            BridgeAction::ToggleFavorite {
                uri: "/sandbox/a.mp4".to_string(),
                title: "A".to_string(),
                media_kind: None,
            },
        ),
        (
            r#"{"action":"play_saved_playlist_track","playlist_id":3,"position":1}"#,
            BridgeAction::PlaySavedPlaylistTrack {
                playlist_id: 3,
                position: 1,
            },
        ),
        (
            r#"{"action":"cancel_library_scan"}"#,
            BridgeAction::CancelLibraryScan,
        ),
        (
            r#"{"action":"missing_video_metadata","limit":10,"after":{"duration_priority":0,"scanned_at":42,"id":7}}"#,
            BridgeAction::MissingVideoMetadata {
                limit: 10,
                after: Some(lumina_backend_ios::VideoMetadataProbeCursorDto {
                    duration_priority: 0,
                    scanned_at: 42,
                    id: 7,
                }),
            },
        ),
        (
            r#"{"action":"list_custom_smart_playlists"}"#,
            BridgeAction::ListCustomSmartPlaylists,
        ),
        (
            r#"{"action":"query_custom_smart_playlist","id":9}"#,
            BridgeAction::QueryCustomSmartPlaylist { id: 9 },
        ),
        (
            r#"{"action":"create_custom_smart_playlist","draft":{"name":"Rule","media_kind":"video","limit":25}}"#,
            BridgeAction::CreateCustomSmartPlaylist {
                draft: Box::new(lumina_core::CustomSmartPlaylistDraft {
                    name: "Rule".to_string(),
                    media_kind: lumina_core::SmartPlaylistMediaKind::Video,
                    limit: 25,
                    ..Default::default()
                }),
            },
        ),
        (
            r#"{"action":"update_custom_smart_playlist","id":9,"draft":{"name":"Rule 2"}}"#,
            BridgeAction::UpdateCustomSmartPlaylist {
                id: 9,
                draft: Box::new(lumina_core::CustomSmartPlaylistDraft {
                    name: "Rule 2".to_string(),
                    ..Default::default()
                }),
            },
        ),
        (
            r#"{"action":"preview_custom_smart_playlist","draft":{"name":"Preview","query":"clip"}}"#,
            BridgeAction::PreviewCustomSmartPlaylist {
                draft: Box::new(lumina_core::CustomSmartPlaylistDraft {
                    name: "Preview".to_string(),
                    query: "clip".to_string(),
                    ..Default::default()
                }),
            },
        ),
        (
            r#"{"action":"delete_custom_smart_playlist","id":9}"#,
            BridgeAction::DeleteCustomSmartPlaylist { id: 9 },
        ),
        (
            r#"{"action":"play_custom_smart_playlist","id":9}"#,
            BridgeAction::PlayCustomSmartPlaylist { id: 9 },
        ),
        (
            r#"{"action":"enqueue_custom_smart_playlist","id":9}"#,
            BridgeAction::EnqueueCustomSmartPlaylist { id: 9 },
        ),
    ];
    for (json, expected) in cases {
        assert_eq!(parse_bridge_action(json).unwrap(), expected, "{json}");
    }

    // Omitted optional track_id decodes as None (Swift omits nil via
    // encodeIfPresent for set_subtitle_track / set_audio_track).
    assert_eq!(
        parse_bridge_action(r#"{"action":"set_subtitle_track"}"#).unwrap(),
        BridgeAction::SetSubtitleTrack { track_id: None }
    );
    assert_eq!(
        parse_bridge_action(r#"{"action":"set_audio_track"}"#).unwrap(),
        BridgeAction::SetAudioTrack { track_id: None }
    );

    let invalid_json = parse_bridge_action("{not json").unwrap_err();
    assert!(invalid_json.starts_with("invalid_json:"), "{invalid_json}");
    let invalid_action = parse_bridge_action(r#"{"action":"nope"}"#).unwrap_err();
    assert!(
        invalid_action.starts_with("invalid_action:"),
        "{invalid_action}"
    );
    let invalid_mode = parse_bridge_action(r#"{"action":"set_hwdec","mode":"bogus"}"#).unwrap_err();
    assert!(
        invalid_mode.starts_with("invalid_action:"),
        "{invalid_mode}"
    );

    let event = parse_ios_event(r#"{"generation":1,"type":"completed"}"#).unwrap();
    assert_eq!(event, IosEvent::new(1, None, IosEventKind::Completed));
    let bad_event = parse_ios_event("[]").unwrap_err();
    assert!(bad_event.starts_with("invalid_json:"), "{bad_event}");
}

#[test]
fn bridge_event_shapes_and_controller_event_mapping() {
    let shaped = [
        (BridgeEvent::StateChanged, json!({"event": "state_changed"})),
        (
            BridgeEvent::PlaylistChanged,
            json!({"event": "playlist_changed"}),
        ),
        (
            BridgeEvent::HistoryChanged,
            json!({"event": "history_changed"}),
        ),
        (
            BridgeEvent::SavedPlaylistsChanged,
            json!({"event": "saved_playlists_changed"}),
        ),
        (
            BridgeEvent::LibraryChanged,
            json!({"event": "library_changed"}),
        ),
        (
            BridgeEvent::FavoritesChanged,
            json!({"event": "favorites_changed"}),
        ),
        (
            BridgeEvent::Osd {
                kind: "volume".to_string(),
                text: "Volume 80%".to_string(),
                i18n_key: None,
                i18n_args: Vec::new(),
            },
            json!({"event": "osd", "kind": "volume", "text": "Volume 80%"}),
        ),
        (
            BridgeEvent::Notice {
                text: "auto skipped".to_string(),
            },
            json!({"event": "notice", "text": "auto skipped"}),
        ),
        (BridgeEvent::SleepQuit, json!({"event": "sleep_quit"})),
        (BridgeEvent::SleepSuspend, json!({"event": "sleep_suspend"})),
        (BridgeEvent::SleepLock, json!({"event": "sleep_lock"})),
    ];
    for (event, expected) in shaped {
        assert_eq!(serde_json::to_value(&event).unwrap(), expected);
        let parsed: BridgeEvent = serde_json::from_value(expected).unwrap();
        assert_eq!(parsed, event);
    }

    let mapped: Vec<BridgeEvent> = vec![
        ControllerEvent::StateChanged,
        ControllerEvent::PlaylistChanged,
        ControllerEvent::HistoryChanged,
        ControllerEvent::SavedPlaylistsChanged,
        ControllerEvent::LibraryChanged,
        ControllerEvent::FavoritesChanged,
        ControllerEvent::Osd(OsdMessage::Volume(80.0)),
        ControllerEvent::Osd(OsdMessage::Muted),
        ControllerEvent::Osd(OsdMessage::Error("ios: boom".to_string())),
        ControllerEvent::Notice("note".to_string()),
        ControllerEvent::SleepTimerTriggeredQuit,
        ControllerEvent::SleepTimerTriggeredSuspend,
        ControllerEvent::SleepTimerTriggeredLockScreen,
    ]
    .into_iter()
    .map(BridgeEvent::from)
    .collect();
    assert_eq!(mapped[0], BridgeEvent::StateChanged);
    assert_eq!(mapped[1], BridgeEvent::PlaylistChanged);
    assert_eq!(mapped[2], BridgeEvent::HistoryChanged);
    assert_eq!(mapped[3], BridgeEvent::SavedPlaylistsChanged);
    assert_eq!(mapped[4], BridgeEvent::LibraryChanged);
    assert_eq!(mapped[5], BridgeEvent::FavoritesChanged);
    assert_eq!(
        mapped[6],
        BridgeEvent::Osd {
            kind: "volume".to_string(),
            text: "Volume 80%".to_string(),
            i18n_key: None,
            i18n_args: Vec::new(),
        }
    );
    assert_eq!(
        mapped[7],
        BridgeEvent::Osd {
            kind: "mute".to_string(),
            text: "Muted".to_string(),
            i18n_key: None,
            i18n_args: Vec::new(),
        }
    );
    assert_eq!(
        mapped[8],
        BridgeEvent::Osd {
            kind: "error".to_string(),
            text: "Error: ios: boom".to_string(),
            i18n_key: None,
            i18n_args: Vec::new(),
        }
    );
    assert_eq!(
        mapped[9],
        BridgeEvent::Notice {
            text: "note".to_string()
        }
    );
    assert_eq!(mapped[10], BridgeEvent::SleepQuit);
    assert_eq!(mapped[11], BridgeEvent::SleepSuspend);
    assert_eq!(mapped[12], BridgeEvent::SleepLock);
}

#[test]
fn execute_action_and_snapshot_projection_cover_core_state() {
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller(&backend);
    let rx = backend.subscribe_events();

    let events = execute_action(
        &mut controller,
        BridgeAction::OpenSource {
            source: MediaSource::Uri("file:///sandbox/clip.mp4".to_string()),
        },
    );
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.contains(&ControllerEvent::StateChanged));
    let ops = backend.drain_ops();
    let load_op = ops
        .iter()
        .find(|op| matches!(op.op, IosOpKind::Load { .. }))
        .expect("load op");
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    let translated = backend.handle_host_event(IosEvent::new(
        load_op.generation,
        None,
        IosEventKind::Prepared {
            duration_secs: 42.0,
            width: Some(1280),
            height: Some(720),
            has_video: true,
            has_audio: true,
            title: None,
        },
    ));
    for event in translated {
        let _ = controller.handle_backend_event(event);
    }

    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(snapshot.status, PlaybackStatus::Playing);
    assert_eq!(snapshot.title, "clip.mp4");
    assert_eq!(snapshot.duration, 42.0);
    assert_eq!(snapshot.viewport.width, 1280);
    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(value["status"], "playing");
    assert_eq!(value["source"]["uri"], "file:///sandbox/clip.mp4");
    assert_eq!(value["title"], "clip.mp4");
    assert_eq!(value["position"], 0.0);
    assert_eq!(value["duration"], 42.0);
    assert_eq!(value["volume"], 100.0);
    assert_eq!(value["muted"], false);
    assert_eq!(value["speed"], 1.0);
    assert_eq!(value["buffering"], false);
    assert!(value["buffering_percent"].is_null());
    assert_eq!(value["audio_tracks"], json!([]));
    assert_eq!(value["subtitle_tracks"], json!([]));
    assert!(value["active_audio_track"].is_null());
    assert!(value["active_subtitle_track"].is_null());
    assert_eq!(value["subtitle_visible"], true);
    assert_eq!(value["chapters"], json!([]));
    assert!(value["current_chapter"].is_null());
    assert_eq!(value["hwdec_requested"], "auto-safe");
    assert!(value["hwdec_in_use"].is_null());
    assert!(value["last_error"].is_null());
    assert_eq!(value["viewport"], json!({"width": 1280, "height": 720}));
    assert_eq!(value["playlist"]["cursor"], 0);
    assert_eq!(value["playlist"]["repeat"], "off");
    assert_eq!(
        value["playlist"]["items"],
        json!([{
            "title": "clip.mp4",
            "source": {"uri": "file:///sandbox/clip.mp4"},
            "duration": 42.0
        }])
    );

    // High-level dispatch actions continue to drive the controller.
    let volume_events = execute_action(
        &mut controller,
        parse_bridge_action(r#"{"action":"set_volume","volume":80.0}"#).unwrap(),
    );
    let bridge_events: Vec<BridgeEvent> =
        volume_events.into_iter().map(BridgeEvent::from).collect();
    assert!(bridge_events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, text, .. } if kind == "volume" && text == "Volume 80%"
    )));
    assert_eq!(controller.snapshot().volume, 80.0);
    let ops = backend.drain_ops();
    assert!(ops.iter().any(
        |op| matches!(op.op, IosOpKind::SetVolume { volume_percent } if (volume_percent - 80.0).abs() < 1e-9)
    ));

    let _ = execute_action(&mut controller, BridgeAction::SetMuted { muted: true });
    assert!(controller.snapshot().muted);
    let _ = execute_action(&mut controller, BridgeAction::SetSpeed { speed: 1.5 });
    assert_eq!(controller.snapshot().speed, 1.5);
    let _ = execute_action(
        &mut controller,
        BridgeAction::SeekAbsolute { seconds: 10.0 },
    );
    assert_eq!(controller.snapshot().position, 10.0);

    let hwdec_events = execute_action(
        &mut controller,
        BridgeAction::SetHwdec {
            mode: HwDecMode::VideoToolbox,
        },
    );
    assert!(hwdec_events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::HardwareDecoding(HwDecMode::VideoToolbox))
    )));
    assert_eq!(
        controller.snapshot().hwdec_requested,
        HwDecMode::VideoToolbox
    );

    let ab_events = execute_action(
        &mut controller,
        BridgeAction::SetAbLoop {
            a: Some(1.0),
            b: Some(5.0),
        },
    );
    assert!(!ab_events.is_empty());
    assert!(backend.drain_ops().iter().any(|op| matches!(
        op.op,
        IosOpKind::SetAbLoop {
            a: Some(1.0),
            b: Some(5.0)
        }
    )));
}

#[test]
fn playlist_and_repeat_actions_drive_controller_state() {
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller(&backend);
    let _ = execute_action(
        &mut controller,
        BridgeAction::OpenSources {
            sources: vec![
                MediaSource::Uri("file:///sandbox/a.mp4".into()),
                MediaSource::Uri("file:///sandbox/b.mp4".into()),
            ],
        },
    );
    backend.drain_ops();
    assert_eq!(controller.playlist().len(), 2);
    assert_eq!(controller.playlist().current_index(), Some(0));

    let events = execute_action(
        &mut controller,
        BridgeAction::SetRepeatMode {
            mode: RepeatMode::RepeatAll,
        },
    );
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::PlaybackMode(RepeatMode::RepeatAll))
    )));
    assert_eq!(controller.playlist().repeat_mode(), RepeatMode::RepeatAll);

    let _ = execute_action(
        &mut controller,
        BridgeAction::PlayPlaylistIndex { index: 1 },
    );
    let ops = backend.drain_ops();
    assert!(ops.iter().any(|op| matches!(
        op.op,
        IosOpKind::Load { source: MediaSource::Uri(ref uri), .. } if uri.ends_with("b.mp4")
    )));

    let _ = execute_action(
        &mut controller,
        BridgeAction::RemovePlaylistItem { index: 1 },
    );
    assert_eq!(controller.playlist().len(), 1);

    let _ = execute_action(&mut controller, BridgeAction::ClearPlaylist);
    assert!(controller.playlist().is_empty());
    assert_eq!(controller.snapshot().source, None);
}
