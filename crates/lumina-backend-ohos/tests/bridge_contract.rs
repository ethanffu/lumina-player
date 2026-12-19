use std::sync::Arc;

use lumina_backend_ohos::{
    AvPlayerBackend, AvPlayerCapabilities, AvPlayerEvent, AvPlayerEventKind, AvPlayerOpKind,
    BridgeAction, BridgeEvent, BridgeSnapshot, MAX_VIEWPORT_DIMENSION, ViewportSize,
    execute_action, execute_action_with_backend, parse_av_player_event, parse_bridge_action,
    validate_bridge_action,
};
use lumina_core::{
    Config, ControllerEvent, HwDecMode, LibraryDb, MediaSource, OsdMessage, PlaybackBackend,
    PlaybackController, PlaybackStatus, RepeatMode,
};
use serde_json::json;

fn controller(backend: &Arc<AvPlayerBackend>) -> PlaybackController {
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
            r#"{"action":"resize_viewport","width":1280,"height":720}"#,
            BridgeAction::ResizeViewport {
                width: 1280,
                height: 720,
            },
        ),
        (
            r#"{"action":"open_url","url":"https://example.com/live.m3u8"}"#,
            BridgeAction::OpenUrl {
                url: "https://example.com/live.m3u8".to_string(),
                enqueue: false,
            },
        ),
        (
            r#"{"action":"open_url","url":"https://example.com/live.m3u8","enqueue":true}"#,
            BridgeAction::OpenUrl {
                url: "https://example.com/live.m3u8".to_string(),
                enqueue: true,
            },
        ),
        (
            r#"{"action":"restore_saved_queue"}"#,
            BridgeAction::RestoreSavedQueue,
        ),
        (
            r#"{"action":"play_index","index":2}"#,
            BridgeAction::PlayIndex { index: 2 },
        ),
        (
            r#"{"action":"remove_playlist_item","index":0}"#,
            BridgeAction::RemovePlaylistItem { index: 0 },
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
            r#"{"action":"cycle_repeat_mode"}"#,
            BridgeAction::CycleRepeatMode,
        ),
        (
            r#"{"action":"set_audio_track","track_id":3}"#,
            BridgeAction::SetAudioTrack { track_id: Some(3) },
        ),
        (
            r#"{"action":"set_audio_track","track_id":null}"#,
            BridgeAction::SetAudioTrack { track_id: None },
        ),
        (
            r#"{"action":"cycle_audio_track"}"#,
            BridgeAction::CycleAudioTrack,
        ),
        (
            r#"{"action":"set_subtitle_track","track_id":null}"#,
            BridgeAction::SetSubtitleTrack { track_id: None },
        ),
        (
            r#"{"action":"cycle_subtitle_track"}"#,
            BridgeAction::CycleSubtitleTrack,
        ),
        (
            r#"{"action":"set_surface","surface_id":"surface-1"}"#,
            BridgeAction::SetSurface {
                surface_id: Some("surface-1".to_string()),
            },
        ),
        (
            r#"{"action":"set_surface","surface_id":null}"#,
            BridgeAction::SetSurface { surface_id: None },
        ),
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

    let event = parse_av_player_event(r#"{"generation":1,"type":"completed"}"#).unwrap();
    assert_eq!(
        event,
        AvPlayerEvent::new(1, None, AvPlayerEventKind::Completed)
    );
    let bad_event = parse_av_player_event("[]").unwrap_err();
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
                message_key: None,
                message_args: Vec::new(),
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
        ControllerEvent::Osd(OsdMessage::Error("ohos: boom".to_string())),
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
            message_key: None,
            message_args: Vec::new(),
        }
    );
    assert_eq!(
        mapped[7],
        BridgeEvent::Osd {
            kind: "mute".to_string(),
            text: "Muted".to_string(),
            message_key: None,
            message_args: Vec::new(),
        }
    );
    assert_eq!(
        mapped[8],
        BridgeEvent::Osd {
            kind: "error".to_string(),
            text: "Error: ohos: boom".to_string(),
            message_key: Some("OsdError".to_string()),
            message_args: vec!["ohos: boom".to_string()],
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
    let backend = Arc::new(AvPlayerBackend::new());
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
        .find(|op| matches!(op.op, AvPlayerOpKind::Load { .. }))
        .expect("load op");
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    let translated = backend.handle_host_event(AvPlayerEvent::new(
        load_op.generation,
        None,
        AvPlayerEventKind::Prepared {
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
    assert!(value["last_error"].is_null());
    assert!(value["surface_id"].is_null());
    assert_eq!(value["surface_bound"], false);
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
    assert!(ops
        .iter()
        .any(|op| matches!(op.op, AvPlayerOpKind::SetVolume { volume_percent } if (volume_percent - 80.0).abs() < 1e-9)));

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
fn resize_viewport_action_updates_snapshot_and_clamps_dimensions() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);

    let action = BridgeAction::ResizeViewport {
        width: 1024,
        height: 768,
    };
    let encoded = serde_json::to_value(&action).unwrap();
    assert_eq!(
        encoded,
        json!({"action": "resize_viewport", "width": 1024, "height": 768})
    );
    assert_eq!(
        serde_json::from_value::<BridgeAction>(encoded).unwrap(),
        action
    );

    let events = execute_action(&mut controller, action);
    assert!(events.is_empty());
    assert!(backend.drain_ops().is_empty());
    assert_eq!(
        backend.viewport(),
        ViewportSize {
            width: 1024,
            height: 768
        }
    );
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(
        snapshot.viewport,
        ViewportSize {
            width: 1024,
            height: 768
        }
    );
    assert_eq!(
        serde_json::to_value(&snapshot).unwrap()["viewport"],
        json!({"width": 1024, "height": 768})
    );

    // Zero dimensions are ignored by the controller and keep the last size.
    for (width, height) in [(0, 600), (800, 0), (0, 0)] {
        let action = parse_bridge_action(&format!(
            r#"{{"action":"resize_viewport","width":{width},"height":{height}}}"#
        ))
        .unwrap();
        assert!(execute_action(&mut controller, action).is_empty());
        assert_eq!(
            backend.viewport(),
            ViewportSize {
                width: 1024,
                height: 768
            }
        );
    }

    // Oversized dimensions clamp to the bridge ceiling.
    let action =
        parse_bridge_action(r#"{"action":"resize_viewport","width":999999,"height":4294967295}"#)
            .unwrap();
    assert!(execute_action(&mut controller, action).is_empty());
    assert_eq!(
        backend.viewport(),
        ViewportSize {
            width: MAX_VIEWPORT_DIMENSION,
            height: MAX_VIEWPORT_DIMENSION
        }
    );

    // Negative, fractional and string values fail action parsing cleanly.
    for invalid in [
        r#"{"action":"resize_viewport","width":-1,"height":720}"#,
        r#"{"action":"resize_viewport","width":1280.5,"height":720}"#,
        r#"{"action":"resize_viewport","width":"1280","height":720}"#,
    ] {
        let err = parse_bridge_action(invalid).unwrap_err();
        assert!(err.starts_with("invalid_action:"), "{invalid}: {err}");
    }
}

#[test]
fn playlist_actions_drive_queue_state_and_snapshot_projection() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);

    let sources = vec![
        MediaSource::Uri("file:///sandbox/one.mp4".to_string()),
        MediaSource::Uri("file:///sandbox/two.mp4".to_string()),
        MediaSource::Uri("file:///sandbox/three.mp4".to_string()),
    ];
    let events = execute_action(&mut controller, BridgeAction::OpenSources { sources });
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.contains(&ControllerEvent::StateChanged));
    let new_ops = backend.drain_ops();
    assert!(
        new_ops
            .iter()
            .any(|op| matches!(op.op, AvPlayerOpKind::Load { .. }))
    );

    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(snapshot.playlist.items.len(), 3);
    assert_eq!(snapshot.playlist.cursor, Some(0));
    assert_eq!(snapshot.playlist.repeat, RepeatMode::Off);

    // Enqueuing appends without replacing the queue.
    let events = execute_action(
        &mut controller,
        BridgeAction::EnqueueSources {
            sources: vec![MediaSource::Uri("file:///sandbox/four.mp4".to_string())],
        },
    );
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(snapshot.playlist.items.len(), 4);
    assert_eq!(snapshot.playlist.items[3].title, "four.mp4");

    // play_index jumps to and loads the selected queue item.
    let events = execute_action(&mut controller, BridgeAction::PlayIndex { index: 2 });
    assert!(events.contains(&ControllerEvent::StateChanged));
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(snapshot.playlist.cursor, Some(2));
    assert_eq!(snapshot.title, "three.mp4");
    let ops = backend.drain_ops();
    assert!(ops.last().is_some_and(|op| matches!(
        &op.op,
        AvPlayerOpKind::Load { source: MediaSource::Uri(uri), .. } if uri == "file:///sandbox/three.mp4"
    )));

    // Next/previous navigation moves the cursor across queue entries.
    let events = execute_action(&mut controller, BridgeAction::NextTrack);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.playlist().current_index(), Some(3));
    let events = execute_action(&mut controller, BridgeAction::PreviousTrack);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.playlist().current_index(), Some(2));
    let _ = backend.drain_ops();

    // Repeat/shuffle modes update the playlist and snapshot.
    let events = execute_action(
        &mut controller,
        BridgeAction::SetRepeatMode {
            mode: RepeatMode::Shuffle,
        },
    );
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(snapshot.playlist.repeat, RepeatMode::Shuffle);
    let events = execute_action(&mut controller, BridgeAction::CycleRepeatMode);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::PlaybackMode(_))))
    );
    assert_ne!(controller.playlist().repeat_mode(), RepeatMode::Shuffle);

    // Removing an item compacts the queue; clearing empties it and resets idle.
    let events = execute_action(
        &mut controller,
        BridgeAction::RemovePlaylistItem { index: 0 },
    );
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(snapshot.playlist.items.len(), 3);
    assert_eq!(snapshot.playlist.items[0].title, "two.mp4");
    let _ = backend.drain_ops();

    let events = execute_action(&mut controller, BridgeAction::ClearPlaylist);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.contains(&ControllerEvent::StateChanged));
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert!(snapshot.playlist.items.is_empty());
    assert!(snapshot.playlist.cursor.is_none());
    assert_eq!(snapshot.status, PlaybackStatus::Idle);
    let _ = backend.drain_ops();
}

#[test]
fn open_url_action_loads_network_source_and_handles_invalid_urls() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);

    let events = execute_action(
        &mut controller,
        BridgeAction::OpenUrl {
            url: "https://example.com/live.m3u8".to_string(),
            enqueue: false,
        },
    );
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.contains(&ControllerEvent::StateChanged));
    let ops = backend.drain_ops();
    let load = ops
        .iter()
        .find_map(|op| match &op.op {
            AvPlayerOpKind::Load { source, .. } => Some(source.clone()),
            _ => None,
        })
        .expect("load op for network URL");
    assert_eq!(
        load,
        MediaSource::Uri("https://example.com/live.m3u8".to_string())
    );
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(
        snapshot.source,
        Some(MediaSource::Uri(
            "https://example.com/live.m3u8".to_string()
        ))
    );

    // Enqueue mode appends the URL to the queue instead of replacing it.
    let events = execute_action(
        &mut controller,
        BridgeAction::OpenUrl {
            url: "http://example.com/extra.mp4".to_string(),
            enqueue: true,
        },
    );
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(controller.playlist().items().len(), 2);
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    assert_eq!(snapshot.playlist.items[1].title, "extra.mp4");

    // Empty/invalid URL strings produce OSD errors rather than panic.
    let events = execute_action(
        &mut controller,
        BridgeAction::OpenUrl {
            url: "   ".to_string(),
            enqueue: false,
        },
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::UrlEmpty)))
    );
    let events = execute_action(
        &mut controller,
        BridgeAction::OpenUrl {
            url: "not-a-url".to_string(),
            enqueue: false,
        },
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::InvalidUrl(_))))
    );
}

#[test]
fn bridge_action_capability_gating_rejects_network_and_track_when_disabled() {
    let mut caps = AvPlayerCapabilities::ohos_v1();
    caps.supports_network = false;
    caps.supports_track_select = false;

    let network_url = BridgeAction::OpenUrl {
        url: "https://example.com/live.m3u8".to_string(),
        enqueue: false,
    };
    let err = validate_bridge_action(&network_url, &caps).unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");
    assert!(err.contains("INTERNET"), "{err}");

    let network_source = BridgeAction::OpenSource {
        source: MediaSource::Uri("http://example.com/a.mp4".to_string()),
    };
    let err = validate_bridge_action(&network_source, &caps).unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");

    let batch = BridgeAction::OpenSources {
        sources: vec![
            MediaSource::Uri("file:///sandbox/a.mp4".to_string()),
            MediaSource::Uri("https://example.com/a.mp4".to_string()),
        ],
    };
    assert!(validate_bridge_action(&batch, &caps).is_err());

    // file:// URLs/sources, local paths and track-unrelated actions remain valid.
    assert!(
        validate_bridge_action(
            &BridgeAction::OpenUrl {
                url: "file:///sandbox/a.mp4".to_string(),
                enqueue: false,
            },
            &caps,
        )
        .is_ok()
    );
    assert!(
        validate_bridge_action(
            &BridgeAction::OpenSource {
                source: MediaSource::LocalPath("/data/a.mp4".into()),
            },
            &caps,
        )
        .is_ok()
    );
    assert!(validate_bridge_action(&BridgeAction::Play, &caps).is_ok());

    // Track selection actions require the track-selection capability.
    let select_audio = BridgeAction::SetAudioTrack { track_id: Some(1) };
    let err = validate_bridge_action(&select_audio, &caps).unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");
    assert!(err.contains("track selection"), "{err}");
    assert!(validate_bridge_action(&BridgeAction::CycleSubtitleTrack, &caps).is_err());

    // Malformed URL schemes are rejected even when network is enabled.
    let mut enabled = AvPlayerCapabilities::ohos_v1();
    let err = validate_bridge_action(
        &BridgeAction::OpenUrl {
            url: "ftp://example.com/a.mp4".to_string(),
            enqueue: false,
        },
        &enabled,
    )
    .unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");
    assert!(err.contains("unsupported URI scheme"), "{err}");
    let err = validate_bridge_action(
        &BridgeAction::OpenUrl {
            url: "not a url".to_string(),
            enqueue: false,
        },
        &enabled,
    )
    .unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");
    enabled.supports_track_select = true;
    assert!(validate_bridge_action(&select_audio, &enabled).is_ok());
    assert!(validate_bridge_action(&BridgeAction::CycleAudioTrack, &enabled).is_ok());
    assert!(
        validate_bridge_action(&BridgeAction::SetSubtitleTrack { track_id: None }, &enabled)
            .is_ok()
    );
    assert!(
        validate_bridge_action(
            &BridgeAction::OpenUrl {
                url: "https://example.com/live.m3u8".to_string(),
                enqueue: true,
            },
            &enabled,
        )
        .is_ok()
    );
}

#[test]
fn track_selection_actions_route_to_core_commands_and_ops() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);
    let events = execute_action(
        &mut controller,
        BridgeAction::SetAudioTrack { track_id: Some(2) },
    );
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::AudioTrack(_))))
    );
    assert_eq!(controller.snapshot().active_audio_track, Some(2));
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert!(matches!(
        ops[0].op,
        AvPlayerOpKind::SelectAudioTrack { track_id: Some(2) }
    ));

    let events = execute_action(&mut controller, BridgeAction::CycleAudioTrack);
    assert!(events.contains(&ControllerEvent::StateChanged));
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert!(matches!(
        ops[0].op,
        AvPlayerOpKind::SelectAudioTrack { track_id: None }
    ));
    assert_eq!(controller.snapshot().active_audio_track, None);

    let events = execute_action(
        &mut controller,
        BridgeAction::SetSubtitleTrack { track_id: None },
    );
    assert!(events.contains(&ControllerEvent::StateChanged));
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert!(matches!(
        ops[0].op,
        AvPlayerOpKind::SelectSubtitleTrack { track_id: None }
    ));
    assert_eq!(controller.snapshot().active_subtitle_track, None);
    let _ = execute_action(&mut controller, BridgeAction::CycleSubtitleTrack);
    let ops = backend.drain_ops();
    assert!(
        ops.iter()
            .all(|op| matches!(op.op, AvPlayerOpKind::SelectSubtitleTrack { .. }))
    );
}

#[test]
fn set_surface_action_updates_backend_and_snapshot_projection() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);
    assert!(backend.surface_id().is_none());
    assert!(!backend.surface_bound());

    let events = execute_action_with_backend(
        &mut controller,
        &backend,
        BridgeAction::SetSurface {
            surface_id: Some("  surface-42  ".to_string()),
        },
    );
    assert!(events.is_empty());
    assert_eq!(backend.surface_id().as_deref(), Some("surface-42"));
    assert!(backend.surface_bound());
    assert!(backend.drain_ops().is_empty());

    let snapshot = BridgeSnapshot::project_with_surface(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
        backend.surface_id().as_deref(),
    );
    assert!(snapshot.surface_bound);
    assert_eq!(snapshot.surface_id.as_deref(), Some("surface-42"));
    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(value["surface_id"], "surface-42");
    assert_eq!(value["surface_bound"], true);

    // Empty/None clears the bound surface.
    assert!(
        execute_action_with_backend(
            &mut controller,
            &backend,
            BridgeAction::SetSurface {
                surface_id: Some("   ".to_string())
            },
        )
        .is_empty()
    );
    assert!(backend.surface_id().is_none());
    assert!(!backend.surface_bound());
    execute_action_with_backend(
        &mut controller,
        &backend,
        BridgeAction::SetSurface {
            surface_id: Some("surface-7".to_string()),
        },
    );
    execute_action_with_backend(
        &mut controller,
        &backend,
        BridgeAction::SetSurface { surface_id: None },
    );
    assert!(backend.surface_id().is_none());

    // The core-only helper safely ignores platform surface state.
    assert!(
        execute_action(
            &mut controller,
            BridgeAction::SetSurface {
                surface_id: Some("surface-ignored".to_string()),
            },
        )
        .is_empty()
    );
    assert!(backend.surface_id().is_none());
}

#[test]
fn snapshot_projects_last_error_from_backend_error_event() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);
    let rx = backend.subscribe_events();
    let _ = execute_action(
        &mut controller,
        BridgeAction::OpenSource {
            source: MediaSource::Uri("file:///sandbox/broken.mp4".to_string()),
        },
    );
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    let load_op = backend
        .drain_ops()
        .into_iter()
        .find(|op| matches!(op.op, AvPlayerOpKind::Load { .. }))
        .expect("load op");
    let translated = backend.handle_host_event(AvPlayerEvent::new(
        load_op.generation,
        None,
        AvPlayerEventKind::Error {
            message: "decode failed".to_string(),
            code: None,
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
    assert_eq!(snapshot.last_error, controller.snapshot().last_error);
    assert!(
        snapshot.last_error.as_deref().is_some_and(
            |message| message.starts_with("ohos:") && message.contains("decode failed")
        )
    );
    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(
        value["last_error"],
        json!(controller.snapshot().last_error.clone())
    );
    assert!(controller.snapshot().last_error.is_some());
}
