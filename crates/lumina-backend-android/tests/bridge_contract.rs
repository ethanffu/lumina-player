use std::sync::Arc;

use lumina_backend_android::{
    BridgeAction, BridgeEvent, BridgeSnapshot, ExoPlayerBackend, ExoPlayerEvent,
    ExoPlayerEventKind, ExoPlayerOpKind, MAX_VIEWPORT_DIMENSION, execute_action,
    parse_bridge_action, parse_exoplayer_event,
};
use lumina_core::{
    Config, ControllerEvent, HwDecMode, LibraryDb, MediaSource, OsdMessage, PlaybackBackend,
    PlaybackController, PlaybackStatus, TrackInfo, TrackType,
};
use serde_json::json;

fn controller(backend: &Arc<ExoPlayerBackend>) -> PlaybackController {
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
            r#"{"action":"open_source","source":{"uri":"file:///a.mp4"}}"#,
            BridgeAction::OpenSource {
                source: MediaSource::Uri("file:///a.mp4".to_string()),
            },
        ),
        (
            r#"{"action":"open_sources","sources":[{"uri":"file:///a.mp4"},{"local_path":"/b.mp4"}]}"#,
            BridgeAction::OpenSources {
                sources: vec![
                    MediaSource::Uri("file:///a.mp4".to_string()),
                    MediaSource::LocalPath("/b.mp4".into()),
                ],
            },
        ),
        (
            r#"{"action":"enqueue_sources","sources":[{"uri":"file:///a.mp4"}]}"#,
            BridgeAction::EnqueueSources {
                sources: vec![MediaSource::Uri("file:///a.mp4".to_string())],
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
        (r#"{"action":"next_track"}"#, BridgeAction::NextTrack),
        (
            r#"{"action":"previous_track"}"#,
            BridgeAction::PreviousTrack,
        ),
        (
            r#"{"action":"set_hwdec","mode":"auto-safe"}"#,
            BridgeAction::SetHwdec {
                mode: HwDecMode::AutoSafe,
            },
        ),
        (
            r#"{"action":"set_hwdec","mode":"off"}"#,
            BridgeAction::SetHwdec {
                mode: HwDecMode::Off,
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
            r#"{"action":"open_url","url":"https://example.com/a.mp4","enqueue":false}"#,
            BridgeAction::OpenUrl {
                url: "https://example.com/a.mp4".to_string(),
                enqueue: false,
            },
        ),
        (
            r#"{"action":"play_index","index":2}"#,
            BridgeAction::PlayIndex { index: 2 },
        ),
        (
            r#"{"action":"remove_playlist_item","index":1}"#,
            BridgeAction::RemovePlaylistItem { index: 1 },
        ),
        (
            r#"{"action":"move_playlist_item","from":0,"to":3}"#,
            BridgeAction::MovePlaylistItem { from: 0, to: 3 },
        ),
        (
            r#"{"action":"clear_playlist"}"#,
            BridgeAction::ClearPlaylist,
        ),
        (
            r#"{"action":"set_repeat_mode","mode":"repeat_all"}"#,
            BridgeAction::SetRepeatMode {
                mode: lumina_core::RepeatMode::RepeatAll,
            },
        ),
        (
            r#"{"action":"cycle_repeat_mode"}"#,
            BridgeAction::CycleRepeatMode,
        ),
        (
            r#"{"action":"set_audio_track","track_id":1001}"#,
            BridgeAction::SetAudioTrack {
                track_id: Some(1001),
            },
        ),
        (
            r#"{"action":"set_audio_track","track_id":null}"#,
            BridgeAction::SetAudioTrack { track_id: None },
        ),
        (
            r#"{"action":"set_subtitle_track","track_id":2002}"#,
            BridgeAction::SetSubtitleTrack {
                track_id: Some(2002),
            },
        ),
        (
            r#"{"action":"set_subtitle_track","track_id":null}"#,
            BridgeAction::SetSubtitleTrack { track_id: None },
        ),
        (
            r#"{"action":"add_external_subtitle","path":"/sandbox/movie.en.srt"}"#,
            BridgeAction::AddExternalSubtitle {
                path: "/sandbox/movie.en.srt".to_string(),
            },
        ),
        (
            r#"{"action":"resize_viewport","width":1280,"height":720}"#,
            BridgeAction::ResizeViewport {
                width: 1280,
                height: 720,
            },
        ),
        (
            r#"{"action":"restore_saved_queue"}"#,
            BridgeAction::RestoreSavedQueue,
        ),
        (
            r#"{"action":"sort_queue","sort_by":"title_asc"}"#,
            BridgeAction::SortQueue {
                sort_by: lumina_core::QueueSortBy::TitleAsc,
            },
        ),
        (
            r#"{"action":"sort_queue","sort_by":"duration_desc"}"#,
            BridgeAction::SortQueue {
                sort_by: lumina_core::QueueSortBy::DurationDesc,
            },
        ),
        (r#"{"action":"reverse_queue"}"#, BridgeAction::ReverseQueue),
        (
            r#"{"action":"deduplicate_queue"}"#,
            BridgeAction::DeduplicateQueue,
        ),
        (
            r#"{"action":"delete_history","uri":"content://docs/movie.mp4"}"#,
            BridgeAction::DeleteHistory {
                uri: "content://docs/movie.mp4".to_string(),
            },
        ),
        (r#"{"action":"clear_history"}"#, BridgeAction::ClearHistory),
    ];
    for (json, expected) in cases {
        assert_eq!(parse_bridge_action(json).unwrap(), expected, "{json}");
    }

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

    let event = parse_exoplayer_event(r#"{"generation":1,"type":"completed"}"#).unwrap();
    assert_eq!(
        event,
        ExoPlayerEvent::new(1, None, ExoPlayerEventKind::Completed)
    );
    let bad_event = parse_exoplayer_event("[]").unwrap_err();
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
        ControllerEvent::Osd(OsdMessage::Error("android: boom".to_string())),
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
        }
    );
    assert_eq!(
        mapped[7],
        BridgeEvent::Osd {
            kind: "mute".to_string(),
            text: "Muted".to_string(),
        }
    );
    assert_eq!(
        mapped[8],
        BridgeEvent::Osd {
            kind: "error".to_string(),
            text: "Error: android: boom".to_string(),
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
    let backend = Arc::new(ExoPlayerBackend::new());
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
        .find(|op| matches!(op.op, ExoPlayerOpKind::Load { .. }))
        .expect("load op");
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    let translated = backend.handle_host_event(ExoPlayerEvent::new(
        load_op.generation,
        None,
        ExoPlayerEventKind::Prepared {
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
    assert_eq!(value["viewport"], json!({"width": 1280, "height": 720}));
    assert_eq!(
        value["capabilities"]["features"],
        json!([
            "network_uri_source",
            "local_path_source",
            "audio_track_selection",
            "subtitle_track_selection",
            "external_subtitles",
            "subtitle_style"
        ])
    );
    assert_eq!(value["capabilities"]["volume_max"], 100.0);
    assert_eq!(value["capabilities"]["revision"], 0);
    let parity_features = value["parityCapabilities"]["features"].as_array().unwrap();
    assert!(
        parity_features
            .iter()
            .any(|feature| feature == "subtitle_basic_styling")
    );
    assert!(parity_features.iter().any(|feature| feature == "themes"));
    assert!(parity_features.iter().any(|feature| feature == "locale"));
    assert_eq!(value["p2Capabilities"]["themesLocale"], true);
    assert_eq!(value["p2Capabilities"]["mediaLibrary"], true);
    assert_eq!(
        value["p2Capabilities"]["historyPlaylistsFavoritesSearch"],
        true
    );
    assert_eq!(value["p2Capabilities"]["mediaSession"], false);
    assert_eq!(
        value["exemptions"]["glslShadersMpvFilters"]["supported"],
        false
    );
    assert_eq!(
        value["exemptions"]["ffmpegCliDependentFeatures"]["reasonKey"],
        "mobile.exempt.ffmpeg_cli_dependent_features"
    );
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
        BridgeEvent::Osd { kind, text } if kind == "volume" && text == "Volume 80%"
    )));
    assert_eq!(controller.snapshot().volume, 80.0);
    let ops = backend.drain_ops();
    assert!(ops
        .iter()
        .any(|op| matches!(op.op, ExoPlayerOpKind::SetVolume { volume_percent } if (volume_percent - 80.0).abs() < 1e-9)));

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
            mode: HwDecMode::Off,
        },
    );
    assert!(hwdec_events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::HardwareDecoding(HwDecMode::Off))
    )));
    assert_eq!(controller.snapshot().hwdec_requested, HwDecMode::Off);

    let ab_events = execute_action(
        &mut controller,
        BridgeAction::SetAbLoop {
            a: Some(1.0),
            b: Some(5.0),
        },
    );
    assert!(!ab_events.is_empty());
}

#[test]
fn p1_queue_track_and_viewport_actions_drive_controller_and_ops() {
    let backend = Arc::new(ExoPlayerBackend::new());
    let mut controller = controller(&backend);
    let rx = backend.subscribe_events();

    let events = execute_action(
        &mut controller,
        BridgeAction::OpenSources {
            sources: vec![
                MediaSource::Uri("content://com.example/a.mp4".to_string()),
                MediaSource::Uri("https://example.com/b.mp4".to_string()),
            ],
        },
    );
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    let mut ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    let load_op = ops.remove(0);
    assert_eq!(load_op.generation, 1);
    assert_eq!(load_op.seq, 1);
    match &load_op.op {
        ExoPlayerOpKind::Load {
            source: MediaSource::Uri(uri),
            ..
        } => assert_eq!(uri, "content://com.example/a.mp4"),
        other => panic!("expected load op, got {other:?}"),
    }
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    let translated = backend.handle_host_event(ExoPlayerEvent::new(
        load_op.generation,
        None,
        ExoPlayerEventKind::Prepared {
            duration_secs: 60.0,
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
    assert_eq!(controller.snapshot().status, PlaybackStatus::Playing);

    // Track selection is allowed by the shared capabilities and reaches the
    // host op queue; Tracks reporting updates the snapshot lists.
    let track_events = execute_action(
        &mut controller,
        BridgeAction::SetAudioTrack {
            track_id: Some(1001),
        },
    );
    assert!(track_events.contains(&ControllerEvent::StateChanged));
    execute_action(
        &mut controller,
        BridgeAction::SetSubtitleTrack {
            track_id: Some(2002),
        },
    );
    let ops = backend.drain_ops();
    assert!(ops.iter().any(|op| matches!(
        op.op,
        ExoPlayerOpKind::SetAudioTrack {
            track_id: Some(1001)
        }
    )));
    assert!(ops.iter().any(|op| matches!(
        op.op,
        ExoPlayerOpKind::SetSubtitleTrack {
            track_id: Some(2002)
        }
    )));
    let audio_tracks = vec![TrackInfo {
        id: 1001,
        track_type: TrackType::Audio,
        title: Some("Japanese".to_string()),
        lang: Some("jpn".to_string()),
        codec: Some("aac".to_string()),
        selected: true,
        external: false,
        external_filename: None,
        default: true,
    }];
    let subtitle_tracks = vec![TrackInfo {
        id: 2002,
        track_type: TrackType::Subtitle,
        title: Some("English".to_string()),
        lang: Some("eng".to_string()),
        codec: Some("webvtt".to_string()),
        selected: true,
        external: false,
        external_filename: None,
        default: false,
    }];
    let translated = backend.handle_host_event(ExoPlayerEvent::new(
        load_op.generation,
        None,
        ExoPlayerEventKind::Tracks {
            audio: audio_tracks,
            subtitle: subtitle_tracks,
        },
    ));
    for event in translated {
        for controller_event in controller.handle_backend_event(event) {
            let _ = controller_event;
        }
    }
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(snapshot.audio_tracks.len(), 1);
    assert_eq!(snapshot.subtitle_tracks.len(), 1);
    assert_eq!(snapshot.active_audio_track, Some(1001));
    assert_eq!(snapshot.active_subtitle_track, Some(2002));
    assert_eq!(snapshot.playlist.items.len(), 2);

    // Viewport dimensions are clamped before reaching the backend.
    execute_action(
        &mut controller,
        BridgeAction::ResizeViewport {
            width: u32::MAX,
            height: 720,
        },
    );
    assert_eq!(backend.viewport().width, MAX_VIEWPORT_DIMENSION);

    // Repeat mode and queue navigation actions mutate the core playlist.
    execute_action(
        &mut controller,
        BridgeAction::SetRepeatMode {
            mode: lumina_core::RepeatMode::RepeatAll,
        },
    );
    assert_eq!(
        controller.playlist().repeat_mode(),
        lumina_core::RepeatMode::RepeatAll
    );
    execute_action(&mut controller, BridgeAction::CycleRepeatMode);
    assert_eq!(
        controller.playlist().repeat_mode(),
        lumina_core::RepeatMode::RepeatOne
    );

    // Next/previous/play_index/remove/move/clear all reach the controller.
    execute_action(&mut controller, BridgeAction::NextTrack);
    let ops = backend.drain_ops();
    assert!(ops.iter().any(|op| matches!(
        &op.op,
        ExoPlayerOpKind::Load {
            source: MediaSource::Uri(uri),
            ..
        } if uri == "https://example.com/b.mp4"
    )));
    execute_action(&mut controller, BridgeAction::PreviousTrack);
    let _ = backend.drain_ops();
    execute_action(&mut controller, BridgeAction::PlayIndex { index: 1 });
    let _ = backend.drain_ops();
    execute_action(
        &mut controller,
        BridgeAction::MovePlaylistItem { from: 1, to: 0 },
    );
    execute_action(
        &mut controller,
        BridgeAction::RemovePlaylistItem { index: 1 },
    );
    assert_eq!(controller.playlist().len(), 1);
    execute_action(&mut controller, BridgeAction::PlayIndex { index: 0 });
    let _ = backend.drain_ops();
    execute_action(&mut controller, BridgeAction::ClearPlaylist);
    assert!(controller.playlist().is_empty());

    // Invalid URL input reports an OSD event instead of panicking.
    let invalid_events = execute_action(
        &mut controller,
        BridgeAction::OpenUrl {
            url: "not a url".to_string(),
            enqueue: false,
        },
    );
    assert!(!invalid_events.is_empty());

    // RestoreSavedQueue is a safe no-op on an empty in-memory DB.
    let _ = execute_action(&mut controller, BridgeAction::RestoreSavedQueue);
}

#[test]
fn direct_hls_open_url_reaches_load_op_and_ytdlp_exemption_stays_denied() {
    let backend = Arc::new(ExoPlayerBackend::new());
    let mut controller = controller(&backend);
    let hls_url = "https://example.com/live/master.m3u8?token=abc";
    let events = execute_action(
        &mut controller,
        BridgeAction::OpenUrl {
            url: hls_url.to_string(),
            enqueue: false,
        },
    );
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::StateChanged | ControllerEvent::PlaylistChanged
    )));
    let ops = backend.drain_ops();
    assert!(ops.iter().any(|op| matches!(
        &op.op,
        ExoPlayerOpKind::Load {
            source: MediaSource::Uri(uri),
            ..
        } if uri == hls_url
    )));

    // Direct HLS/HTTP(S) playback is not an exemption; the fixed yt-dlp
    // exemption remains denied with its owner-approved reason, and the
    // completed P1/P2 locale coverage enables the locale/themesLocale flags.
    let parity = lumina_backend_android::AndroidParitySnapshot::from_exoplayer_base();
    assert!(!parity.exemptions.ytdlp_stream_resolution.supported);
    assert_eq!(
        parity.exemptions.ytdlp_stream_resolution.reason_key,
        "mobile.exempt.ytdlp_stream_resolution"
    );
    assert!(
        parity
            .exemptions
            .ytdlp_stream_resolution
            .reason
            .contains("HLS")
    );
    assert!(
        parity
            .parity_capabilities
            .features
            .iter()
            .any(|feature| feature == "locale")
    );
    assert!(parity.p2_capabilities.themes_locale);
}

#[test]
fn p2_queue_sort_reverse_and_deduplicate_persist_through_actions() {
    let backend = Arc::new(ExoPlayerBackend::new());
    let mut controller = controller(&backend);
    let source = |name: &str| MediaSource::Uri(format!("file:///sandbox/{name}"));
    let _ = execute_action(
        &mut controller,
        BridgeAction::OpenSources {
            sources: vec![source("b.mp4"), source("a.mp4"), source("c.mp4")],
        },
    );
    let _ = backend.drain_ops();
    // Enqueue a duplicate entry after the initial open.
    let _ = execute_action(
        &mut controller,
        BridgeAction::EnqueueSources {
            sources: vec![source("a.mp4")],
        },
    );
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
        vec!["b.mp4", "a.mp4", "c.mp4", "a.mp4"]
    );

    let sorted = execute_action(
        &mut controller,
        parse_bridge_action(r#"{"action":"sort_queue","sort_by":"title_asc"}"#).unwrap(),
    );
    assert_eq!(
        titles(&controller),
        vec!["a.mp4", "a.mp4", "b.mp4", "c.mp4"]
    );
    assert!(
        sorted
            .iter()
            .any(|event| matches!(event, ControllerEvent::PlaylistChanged))
    );
    // Cursor still tracks the originally selected source (b.mp4 -> index 2).
    assert_eq!(controller.playlist().current_index(), Some(2));

    let reversed = execute_action(&mut controller, BridgeAction::ReverseQueue);
    assert_eq!(
        titles(&controller),
        vec!["c.mp4", "b.mp4", "a.mp4", "a.mp4"]
    );
    assert!(
        reversed
            .iter()
            .any(|event| matches!(event, ControllerEvent::PlaylistChanged))
    );
    assert_eq!(controller.playlist().current_index(), Some(1));

    let deduped = execute_action(&mut controller, BridgeAction::DeduplicateQueue);
    assert_eq!(titles(&controller), vec!["c.mp4", "b.mp4", "a.mp4"]);
    assert!(
        deduped
            .iter()
            .any(|event| matches!(event, ControllerEvent::PlaylistChanged))
    );
    assert_eq!(controller.playlist().current_index(), Some(1));
}

#[test]
fn android_bridge_resume_uses_core_rules_for_content_uri_sources() {
    let make_controller = controller;
    let backend = Arc::new(ExoPlayerBackend::new());
    let mut controller = make_controller(&backend);
    let rx = backend.subscribe_events();
    let source = MediaSource::Uri("content://com.example.provider/doc/movie.mp4".to_string());

    let _ = execute_action(
        &mut controller,
        BridgeAction::OpenSource {
            source: source.clone(),
        },
    );
    let ops = backend.drain_ops();
    let load_op = ops
        .iter()
        .find(|op| matches!(op.op, ExoPlayerOpKind::Load { .. }))
        .expect("initial load op");
    let generation = load_op.generation;
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    let translated = backend.handle_host_event(ExoPlayerEvent::new(
        generation,
        None,
        ExoPlayerEventKind::Prepared {
            duration_secs: 120.0,
            width: Some(1280),
            height: Some(720),
            has_video: true,
            has_audio: true,
            title: None,
        },
    ));
    for event in translated {
        for controller_event in controller.handle_backend_event(event) {
            let _ = controller_event;
        }
    }
    // Simulate position samples crossing the 7s resumable zone and a switch
    // away to another source (which flushes the current position).
    for position in [7.4_f64, 30.0] {
        let translated = backend.handle_host_event(ExoPlayerEvent::new(
            generation,
            None,
            ExoPlayerEventKind::Position {
                position_secs: position,
                duration_secs: 120.0,
            },
        ));
        for event in translated {
            for controller_event in controller.handle_backend_event(event) {
                let _ = controller_event;
            }
        }
    }
    let _ = execute_action(
        &mut controller,
        BridgeAction::OpenSource {
            source: MediaSource::Uri("https://example.invalid/other.mp4".to_string()),
        },
    );
    let _ = backend.drain_ops();
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }

    // Reopening the SAF content:// source resumes from the core-saved position.
    let _ = execute_action(
        &mut controller,
        BridgeAction::OpenSource {
            source: source.clone(),
        },
    );
    let ops = backend.drain_ops();
    let resumed = ops
        .iter()
        .find_map(|op| match &op.op {
            ExoPlayerOpKind::Load {
                start_position_secs,
                ..
            } => Some(*start_position_secs),
            _ => None,
        })
        .expect("resume load op");
    assert_eq!(resumed, Some(30.0));

    // Position inside the first 5 seconds is ignored by core's resume rule.
    let early_backend = Arc::new(ExoPlayerBackend::new());
    let mut early_controller = make_controller(&early_backend);
    let early_rx = early_backend.subscribe_events();
    let early_source = MediaSource::Uri("content://com.example.provider/doc/early.mp4".to_string());
    let _ = execute_action(
        &mut early_controller,
        BridgeAction::OpenSource {
            source: early_source.clone(),
        },
    );
    let ops = early_backend.drain_ops();
    let generation = ops
        .iter()
        .find(|op| matches!(op.op, ExoPlayerOpKind::Load { .. }))
        .expect("load op")
        .generation;
    for event in early_rx.try_iter() {
        let _ = early_controller.handle_backend_event(event);
    }
    let translated = early_backend.handle_host_event(ExoPlayerEvent::new(
        generation,
        None,
        ExoPlayerEventKind::Prepared {
            duration_secs: 120.0,
            width: Some(1280),
            height: Some(720),
            has_video: true,
            has_audio: true,
            title: None,
        },
    ));
    for event in translated {
        for controller_event in early_controller.handle_backend_event(event) {
            let _ = controller_event;
        }
    }
    let translated = early_backend.handle_host_event(ExoPlayerEvent::new(
        generation,
        None,
        ExoPlayerEventKind::Position {
            position_secs: 3.0,
            duration_secs: 120.0,
        },
    ));
    for event in translated {
        for controller_event in early_controller.handle_backend_event(event) {
            let _ = controller_event;
        }
    }
    // Pausing flushes the position; 3s is inside the ignored start margin.
    let translated = early_backend.handle_host_event(ExoPlayerEvent::new(
        generation,
        None,
        ExoPlayerEventKind::State {
            state: lumina_backend_android::ExoPlayerState::Paused,
        },
    ));
    for event in translated {
        for controller_event in early_controller.handle_backend_event(event) {
            let _ = controller_event;
        }
    }
    let _ = execute_action(
        &mut early_controller,
        BridgeAction::OpenSource {
            source: MediaSource::Uri("https://example.invalid/other2.mp4".to_string()),
        },
    );
    let _ = early_backend.drain_ops();
    let _ = execute_action(
        &mut early_controller,
        BridgeAction::OpenSource {
            source: early_source,
        },
    );
    let ops = early_backend.drain_ops();
    let start = ops.iter().find_map(|op| match &op.op {
        ExoPlayerOpKind::Load {
            start_position_secs,
            ..
        } => Some(*start_position_secs),
        _ => None,
    });
    assert_eq!(start, Some(None));
}

#[test]
fn delete_and_clear_history_actions_remove_core_sqlite_resume_rows() {
    let make_controller = controller;
    let backend = Arc::new(ExoPlayerBackend::new());
    let mut controller = make_controller(&backend);
    let rx = backend.subscribe_events();

    let play_to_position = |controller: &mut PlaybackController,
                            backend: &ExoPlayerBackend,
                            rx: &crossbeam_channel::Receiver<lumina_core::PlaybackEvent>,
                            source: MediaSource,
                            position_secs: f64|
     -> u64 {
        execute_action(controller, BridgeAction::OpenSource { source });
        let ops = backend.drain_ops();
        let generation = ops
            .iter()
            .find(|op| matches!(op.op, ExoPlayerOpKind::Load { .. }))
            .expect("load op")
            .generation;
        for event in rx.try_iter() {
            let _ = controller.handle_backend_event(event);
        }
        for event in backend.handle_host_event(ExoPlayerEvent::new(
            generation,
            None,
            ExoPlayerEventKind::Prepared {
                duration_secs: 120.0,
                width: Some(1280),
                height: Some(720),
                has_video: true,
                has_audio: true,
                title: None,
            },
        )) {
            for controller_event in controller.handle_backend_event(event) {
                let _ = controller_event;
            }
        }
        for event in backend.handle_host_event(ExoPlayerEvent::new(
            generation,
            None,
            ExoPlayerEventKind::Position {
                position_secs,
                duration_secs: 120.0,
            },
        )) {
            for controller_event in controller.handle_backend_event(event) {
                let _ = controller_event;
            }
        }
        // Pause flushes the current position into playback_history/resume.
        for event in backend.handle_host_event(ExoPlayerEvent::new(
            generation,
            None,
            ExoPlayerEventKind::State {
                state: lumina_backend_android::ExoPlayerState::Paused,
            },
        )) {
            for controller_event in controller.handle_backend_event(event) {
                let _ = controller_event;
            }
        }
        generation
    };

    let load_start_position = |controller: &mut PlaybackController,
                               backend: &ExoPlayerBackend,
                               rx: &crossbeam_channel::Receiver<lumina_core::PlaybackEvent>,
                               source: MediaSource|
     -> Option<f64> {
        execute_action(controller, BridgeAction::OpenSource { source });
        let ops = backend.drain_ops();
        for event in rx.try_iter() {
            let _ = controller.handle_backend_event(event);
        }
        ops.iter()
            .find_map(|op| match &op.op {
                ExoPlayerOpKind::Load {
                    start_position_secs,
                    ..
                } => Some(*start_position_secs),
                _ => None,
            })
            .expect("load op")
    };

    let source_a = MediaSource::Uri("content://com.example.provider/doc/a.mp4".to_string());
    let source_b = MediaSource::Uri("content://com.example.provider/doc/b.mp4".to_string());
    let source_c = MediaSource::Uri("https://example.invalid/c.mp4".to_string());
    play_to_position(&mut controller, &backend, &rx, source_a.clone(), 30.0);
    play_to_position(&mut controller, &backend, &rx, source_b.clone(), 45.0);
    assert_eq!(
        load_start_position(&mut controller, &backend, &rx, source_c.clone()),
        None
    );
    assert!(
        controller
            .history(10)
            .iter()
            .any(|entry| entry.uri == source_a.storage_uri() && entry.position_secs == 30.0)
    );
    assert!(
        controller
            .history(10)
            .iter()
            .any(|entry| entry.uri == source_b.storage_uri() && entry.position_secs == 45.0)
    );

    // Deleting one history row removes its core resume and emits HistoryChanged.
    let delete_events = execute_action(
        &mut controller,
        BridgeAction::DeleteHistory {
            uri: source_a.storage_uri(),
        },
    );
    assert!(
        delete_events
            .iter()
            .any(|event| matches!(event, ControllerEvent::HistoryChanged))
    );
    assert_eq!(
        load_start_position(&mut controller, &backend, &rx, source_a.clone()),
        None
    );
    // Other histories keep their core resume rows.
    assert_eq!(
        load_start_position(&mut controller, &backend, &rx, source_b.clone()),
        Some(45.0)
    );

    // Clearing history removes all core resume rows; reopening starts at 0.
    let clear_events = execute_action(&mut controller, BridgeAction::ClearHistory);
    assert!(
        clear_events
            .iter()
            .any(|event| matches!(event, ControllerEvent::HistoryChanged))
    );
    assert!(controller.history(10).is_empty());
    assert_eq!(
        load_start_position(&mut controller, &backend, &rx, source_b),
        None
    );
}
