use std::path::PathBuf;
use std::sync::Arc;

use crossbeam_channel::{Receiver, TryRecvError};
use lumina_backend_ohos::{
    AvPlayerBackend, AvPlayerCapabilities, AvPlayerEvent, AvPlayerEventKind, AvPlayerOpKind,
    AvPlayerState, BridgeAction, BridgeCapabilitiesResponse, BridgeCapabilityMetadata, BridgeEvent,
    BridgeEventAssembler, BridgeEventsResponse, BridgeSnapshot, CommandKind,
    ExternalSubtitleCandidate, OHOS_API_VERSION, ParityCapabilitiesProjection, SpeedRange,
    SubtitleCue, SubtitleCueTracker, SubtitleFormat, SubtitleStyle, UiCapabilityProjection,
    ViewportSize, execute_action, execute_action_with_backend, ohos_shortcut, ohos_shortcuts,
    parse_bridge_action, validate_bridge_action,
};
use lumina_core::backend::{MAX_SPEED, MIN_SPEED};
use lumina_core::{
    AudioChannelMix, AudioEqualizer, AudioNormalization, BackendFeature, Config, ControllerEvent,
    CoreError, DeinterlaceMode, EofReason, GaplessAudioMode, HwDecMode, LibraryDb, MediaSource,
    NetworkConfig, OsdMessage, PlaybackBackend, PlaybackCommand, PlaybackController, PlaybackEvent,
    PlaybackStatus, ReplayGainMode, ScreenshotMode, SubtitleConfig, ToneMappingMode, TrackInfo,
    TrackType, VideoAdjustments, VideoCropMode, VideoTransform,
};

fn uri_source(name: &str) -> MediaSource {
    MediaSource::Uri(format!("file:///sandbox/{name}"))
}

fn prepared_event(generation: u64, duration_secs: f64) -> AvPlayerEvent {
    AvPlayerEvent::new(
        generation,
        None,
        AvPlayerEventKind::Prepared {
            duration_secs,
            width: Some(1280),
            height: Some(720),
            has_video: true,
            has_audio: true,
            title: None,
        },
    )
}

fn host_event(generation: u64, kind: AvPlayerEventKind) -> AvPlayerEvent {
    AvPlayerEvent::new(generation, None, kind)
}

fn controller(backend: &Arc<AvPlayerBackend>) -> PlaybackController {
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    PlaybackController::new(
        backend_trait,
        LibraryDb::open_in_memory().unwrap(),
        Config::default(),
    )
}

fn drain(rx: &Receiver<PlaybackEvent>) -> Vec<PlaybackEvent> {
    rx.try_iter().collect()
}

#[test]
fn load_and_stop_emit_markers_before_ops_with_incrementing_generations() {
    let backend = AvPlayerBackend::new();
    let rx = backend.subscribe_events();
    let source = uri_source("movie.mp4");

    backend
        .send_command(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(4.5),
        })
        .unwrap();
    assert_eq!(
        drain(&rx),
        vec![PlaybackEvent::LoadStarted {
            source: source.clone()
        }]
    );
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].seq, 1);
    assert_eq!(ops[0].generation, 1);
    match &ops[0].op {
        AvPlayerOpKind::Load {
            source: op_source,
            start_position_secs,
        } => {
            assert_eq!(op_source, &source);
            assert_eq!(*start_position_secs, Some(4.5));
        }
        other => panic!("expected load op, got {other:?}"),
    }
    assert!(backend.next_op().is_none());

    backend.send_command(PlaybackCommand::Stop).unwrap();
    assert_eq!(drain(&rx), vec![PlaybackEvent::StopApplied]);
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].seq, 2);
    assert_eq!(ops[0].generation, 2);
    assert!(matches!(ops[0].op, AvPlayerOpKind::Stop));

    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("next.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    let markers = drain(&rx);
    assert!(matches!(
        markers.as_slice(),
        [PlaybackEvent::LoadStarted { .. }]
    ));
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].seq, 3);
    assert_eq!(ops[0].generation, 3);
}

#[test]
fn load_resets_per_generation_event_translation_state() {
    let backend = AvPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("first.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    let prepared = backend.handle_host_event(prepared_event(1, 30.0));
    assert!(matches!(
        prepared.as_slice(),
        [PlaybackEvent::MediaLoaded(_)]
    ));
    // Once loaded, a late AVPlayer "prepared" state must not override state.
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                AvPlayerEventKind::State {
                    state: AvPlayerState::Prepared
                }
            ))
            .is_empty()
    );

    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("second.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    // New generation starts unloaded again.
    assert_eq!(
        backend.handle_host_event(host_event(
            2,
            AvPlayerEventKind::State {
                state: AvPlayerState::Prepared
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
    );
    // Old generation events are stale.
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                AvPlayerEventKind::State {
                    state: AvPlayerState::Playing
                }
            ))
            .is_empty()
    );
}

#[test]
fn stale_generation_events_are_dropped_without_mutation() {
    let backend = AvPlayerBackend::new();
    // No load yet: generation 0 events are ignored.
    assert!(
        backend
            .handle_host_event(prepared_event(0, 10.0))
            .is_empty()
    );

    let source = uri_source("a.mp4");
    backend
        .send_command(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: None,
        })
        .unwrap();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("b.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();

    assert!(
        backend
            .handle_host_event(prepared_event(1, 10.0))
            .is_empty()
    );
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                AvPlayerEventKind::State {
                    state: AvPlayerState::Playing
                }
            ))
            .is_empty()
    );
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                AvPlayerEventKind::Error {
                    message: "stale".to_string(),
                    code: None,
                }
            ))
            .is_empty()
    );

    let current = backend.handle_host_event(prepared_event(2, 20.0));
    assert!(matches!(
        current.as_slice(),
        [PlaybackEvent::MediaLoaded(_)]
    ));

    backend.send_command(PlaybackCommand::Stop).unwrap();
    backend.drain_ops();
    assert!(
        backend
            .handle_host_event(prepared_event(2, 20.0))
            .is_empty()
    );
    assert!(
        backend
            .handle_host_event(prepared_event(3, 20.0))
            .is_empty()
    );
}

#[test]
fn media_loaded_translation_uses_title_and_pending_start_seek() {
    let backend = AvPlayerBackend::new();
    let source = uri_source("My Movie.mkv");
    backend
        .send_command(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(12.5),
        })
        .unwrap();
    backend.drain_ops();

    let events = backend.handle_host_event(AvPlayerEvent::new(
        1,
        None,
        AvPlayerEventKind::Prepared {
            duration_secs: 95.0,
            width: Some(1920),
            height: Some(1080),
            has_video: true,
            has_audio: true,
            title: None,
        },
    ));
    assert_eq!(
        events,
        vec![PlaybackEvent::MediaLoaded(lumina_core::MediaMetadata {
            title: "My Movie.mkv".to_string(),
            artist: None,
            album: None,
            duration_secs: 95.0,
            has_video: true,
            has_audio: true,
            width: Some(1920),
            height: Some(1080),
            video_codec: None,
            audio_codec: None,
        })]
    );
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].seq, 2);
    assert_eq!(ops[0].generation, 1);
    assert_eq!(
        ops[0].op,
        AvPlayerOpKind::Seek {
            position_secs: 12.5
        }
    );
    // Pending start seek is only applied once.
    let _ = backend.handle_host_event(prepared_event(1, 95.0));
    assert!(backend.drain_ops().is_empty());

    // Explicit title wins; non-finite duration is sanitized; start seek is
    // clamped to the prepared duration.
    let backend = AvPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: Some(200.0),
        })
        .unwrap();
    backend.drain_ops();
    let events = backend.handle_host_event(AvPlayerEvent::new(
        1,
        Some(9),
        AvPlayerEventKind::Prepared {
            duration_secs: f64::NAN,
            width: None,
            height: None,
            has_video: false,
            has_audio: true,
            title: Some("Custom Title".to_string()),
        },
    ));
    match events.as_slice() {
        [PlaybackEvent::MediaLoaded(meta)] => {
            assert_eq!(meta.title, "Custom Title");
            assert_eq!(meta.duration_secs, 0.0);
            assert_eq!(meta.width, None);
            assert_eq!(meta.height, None);
            assert!(meta.duration_secs.is_finite());
        }
        other => panic!("unexpected events: {other:?}"),
    }
    let ops = backend.drain_ops();
    assert_eq!(
        ops[0].op,
        AvPlayerOpKind::Seek {
            position_secs: 200.0
        }
    );
}

#[test]
fn controller_pending_marker_orders_load_started_before_media_loaded() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);
    let rx = backend.subscribe_events();
    let source = uri_source("clip.mp4");
    let _ = controller.open_source(source);
    assert_eq!(controller.snapshot().status, PlaybackStatus::Loading);
    let ops = backend.drain_ops();
    let load_op = ops
        .iter()
        .find(|op| matches!(op.op, AvPlayerOpKind::Load { .. }))
        .expect("load op");
    let generation = load_op.generation;

    // Host prepared arrives before the controller consumed LoadStarted: the
    // pending marker discards it so MediaLoaded cannot precede LoadStarted.
    let translated = backend.handle_host_event(prepared_event(generation, 90.0));
    assert!(matches!(
        translated.as_slice(),
        [PlaybackEvent::MediaLoaded(_)]
    ));
    for event in &translated {
        assert!(controller.handle_backend_event(event.clone()).is_empty());
    }
    assert_eq!(controller.snapshot().status, PlaybackStatus::Loading);

    let markers = drain(&rx);
    assert!(matches!(
        markers.as_slice(),
        [PlaybackEvent::LoadStarted { .. }]
    ));
    for marker in markers {
        assert!(controller.handle_backend_event(marker).is_empty());
    }

    let events = backend.handle_host_event(prepared_event(generation, 90.0));
    let mut controller_events = Vec::new();
    for event in events {
        controller_events.extend(controller.handle_backend_event(event));
    }
    assert_eq!(controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(controller.snapshot().title, "clip.mp4");
    assert_eq!(controller.snapshot().duration, 90.0);
    assert!(controller.snapshot().metadata.is_some());
    assert!(
        controller_events
            .iter()
            .any(|event| matches!(event, ControllerEvent::StateChanged))
    );

    let _ = controller.stop();
    let stop_markers = drain(&rx);
    assert_eq!(stop_markers, vec![PlaybackEvent::StopApplied]);
    for marker in stop_markers {
        let _ = controller.handle_backend_event(marker);
    }
    assert_eq!(controller.snapshot().status, PlaybackStatus::Stopped);
    let stop_op = backend.drain_ops().pop().expect("stop op");
    assert!(matches!(stop_op.op, AvPlayerOpKind::Stop));
    assert!(stop_op.generation > generation);
}

#[test]
fn host_position_buffering_eof_error_warning_and_tracks_mapping() {
    let backend = AvPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();

    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::State {
                state: AvPlayerState::Initialized
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::State {
                state: AvPlayerState::Playing
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Playing)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::State {
                state: AvPlayerState::Paused
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Paused)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::State {
                state: AvPlayerState::Stopped
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Stopped)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::State {
                state: AvPlayerState::Idle
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Idle)]
    );

    let prepared = backend.handle_host_event(prepared_event(1, 100.0));
    assert!(matches!(
        prepared.as_slice(),
        [PlaybackEvent::MediaLoaded(_)]
    ));
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                AvPlayerEventKind::State {
                    state: AvPlayerState::Prepared
                }
            ))
            .is_empty()
    );

    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::Position {
                position_secs: -4.0,
                duration_secs: 100.0,
            }
        )),
        vec![PlaybackEvent::PositionChanged {
            position: 0.0,
            duration: 100.0,
        }]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::Position {
                position_secs: 12.0,
                duration_secs: 0.0,
            }
        )),
        vec![PlaybackEvent::PositionChanged {
            position: 12.0,
            duration: 100.0,
        }]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::Position {
                position_secs: f64::NAN,
                duration_secs: f64::INFINITY,
            }
        )),
        vec![PlaybackEvent::PositionChanged {
            position: 0.0,
            duration: 100.0,
        }]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::Buffering {
                buffering: true,
                percent: Some(42),
            }
        )),
        vec![PlaybackEvent::BufferingChanged {
            buffering: true,
            percent: Some(42),
        }]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::Buffering {
                buffering: false,
                percent: None,
            }
        )),
        vec![PlaybackEvent::BufferingChanged {
            buffering: false,
            percent: None,
        }]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::Warning {
                message: "slow network".to_string(),
            }
        )),
        vec![PlaybackEvent::Warning("ohos: slow network".to_string())]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::Warning {
                message: "ohos: already prefixed".to_string(),
            }
        )),
        vec![PlaybackEvent::Warning("ohos: already prefixed".to_string())]
    );
    let audio_tracks = vec![TrackInfo {
        id: 1,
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
        id: 2,
        track_type: TrackType::Subtitle,
        title: Some("English".to_string()),
        lang: Some("eng".to_string()),
        codec: Some("subrip".to_string()),
        selected: true,
        external: false,
        external_filename: None,
        default: false,
    }];
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            AvPlayerEventKind::Tracks {
                audio: audio_tracks.clone(),
                subtitle: subtitle_tracks.clone(),
            }
        )),
        vec![PlaybackEvent::TracksUpdated {
            audio: audio_tracks,
            subtitle: subtitle_tracks,
        }]
    );

    assert_eq!(
        backend.handle_host_event(host_event(1, AvPlayerEventKind::Completed)),
        vec![PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        }]
    );
    // After EOF, AVPlayer state callbacks must not override core state.
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                AvPlayerEventKind::State {
                    state: AvPlayerState::Playing
                }
            ))
            .is_empty()
    );
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                AvPlayerEventKind::State {
                    state: AvPlayerState::Stopped
                }
            ))
            .is_empty()
    );

    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("broken.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    assert_eq!(
        backend.handle_host_event(host_event(
            2,
            AvPlayerEventKind::Error {
                message: "decode failed".to_string(),
                code: Some("5400102".to_string()),
            }
        )),
        vec![
            PlaybackEvent::Error("ohos: decode failed".to_string()),
            PlaybackEvent::StateChanged(PlaybackStatus::Stopped),
        ]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            2,
            AvPlayerEventKind::Error {
                message: "ohos: already".to_string(),
                code: None,
            }
        )),
        vec![
            PlaybackEvent::Error("ohos: already".to_string()),
            PlaybackEvent::StateChanged(PlaybackStatus::Stopped),
        ]
    );
}

#[test]
fn command_translation_volume_speed_mute_and_toggle_clamping() {
    let backend = AvPlayerBackend::new();
    let rx = backend.subscribe_events();
    let source = uri_source("clip.mp4");
    backend
        .send_command(PlaybackCommand::Load {
            source,
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    let _ = drain(&rx);

    backend.send_command(PlaybackCommand::Play).unwrap();
    backend.send_command(PlaybackCommand::Pause).unwrap();
    // Pause tracked -> TogglePause emits play, then pause.
    backend.send_command(PlaybackCommand::TogglePause).unwrap();
    backend.send_command(PlaybackCommand::TogglePause).unwrap();
    backend
        .send_command(PlaybackCommand::SetMute(true))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSpeed(99.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSpeed(0.01))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetVolume(150.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetVolume(130.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetVolume(-20.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetVolume(f64::NAN))
        .unwrap();

    let ops = backend.drain_ops();
    let kinds: Vec<_> = ops.iter().map(|op| op.op.clone()).collect();
    assert_eq!(
        kinds,
        vec![
            AvPlayerOpKind::Play,
            AvPlayerOpKind::Pause,
            AvPlayerOpKind::Play,
            AvPlayerOpKind::Pause,
            AvPlayerOpKind::SetMute { muted: true },
            AvPlayerOpKind::SetSpeed { speed: MAX_SPEED },
            AvPlayerOpKind::SetSpeed { speed: MIN_SPEED },
            AvPlayerOpKind::SetVolume {
                volume_percent: 100.0
            },
            AvPlayerOpKind::SetVolume {
                volume_percent: 100.0
            },
            AvPlayerOpKind::SetVolume {
                volume_percent: 0.0
            },
            AvPlayerOpKind::SetVolume {
                volume_percent: 100.0
            },
        ]
    );
    assert!(ops.iter().all(|op| op.generation == 1));
    let seqs: Vec<u64> = ops.iter().map(|op| op.seq).collect();
    assert_eq!(seqs, (2..=12).collect::<Vec<u64>>());

    let warnings: Vec<_> = drain(&rx)
        .into_iter()
        .map(|event| match event {
            PlaybackEvent::Warning(message) => message,
            other => panic!("unexpected event {other:?}"),
        })
        .collect();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].starts_with("ohos: "));
    assert!(warnings[0].contains("100%"));
}

#[test]
fn seek_and_relative_seek_are_clamped_and_viewport_is_snapshot_only() {
    let backend = AvPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    let _ = backend.handle_host_event(prepared_event(1, 100.0));
    assert!(backend.drain_ops().is_empty());

    let _ = backend.handle_host_event(host_event(
        1,
        AvPlayerEventKind::Position {
            position_secs: 40.0,
            duration_secs: 100.0,
        },
    ));
    backend
        .send_command(PlaybackCommand::SeekAbsolute(250.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SeekAbsolute(-3.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SeekRelative(-10.0))
        .unwrap();
    let _ = backend.handle_host_event(host_event(
        1,
        AvPlayerEventKind::Position {
            position_secs: 40.0,
            duration_secs: 100.0,
        },
    ));
    backend
        .send_command(PlaybackCommand::SeekRelative(90.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SeekRelative(-120.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SeekRelative(f64::NAN))
        .unwrap();
    let ops = backend.drain_ops();
    let positions: Vec<f64> = ops
        .iter()
        .map(|op| match op.op {
            AvPlayerOpKind::Seek { position_secs } => position_secs,
            ref other => panic!("expected seek, got {other:?}"),
        })
        .collect();
    assert_eq!(positions, vec![100.0, 0.0, 0.0, 100.0, 0.0, 0.0]);
    assert!(ops.iter().all(|op| op.generation == 1));

    assert_eq!(backend.viewport(), ViewportSize::default());
    backend
        .send_command(PlaybackCommand::ResizeViewport {
            width: 1920,
            height: 1080,
        })
        .unwrap();
    assert_eq!(
        backend.viewport(),
        ViewportSize {
            width: 1920,
            height: 1080
        }
    );
    assert_eq!(backend.viewport_size(), (1920, 1080));
    assert!(backend.drain_ops().is_empty());
}

#[test]
fn degraded_commands_warn_once_per_kind_and_keep_core_consistent() {
    let backend = AvPlayerBackend::new();
    let rx = backend.subscribe_events();
    let degraded = vec![
        PlaybackCommand::SetSecondarySubtitleTrack(Some(2)),
        PlaybackCommand::SeekSubtitle(1),
        PlaybackCommand::SetAudioDelay(0.2),
        PlaybackCommand::SetAudioEqualizer(AudioEqualizer::default()),
        PlaybackCommand::SetAudioDevice("default".to_string()),
        PlaybackCommand::RefreshAudioDevices,
        PlaybackCommand::SetAudioNormalization(AudioNormalization::Off),
        PlaybackCommand::SetReplayGain {
            mode: ReplayGainMode::Track,
            preamp_db: 0.0,
        },
        PlaybackCommand::SetGaplessAudio(GaplessAudioMode::Weak),
        PlaybackCommand::SetAudioChannelMix(AudioChannelMix::Auto),
        PlaybackCommand::SetCrossfadeGain(0.5),
        PlaybackCommand::SetVisualizerEnabled(true),
        PlaybackCommand::UpdateNetworkConfig(NetworkConfig::default()),
        PlaybackCommand::SetDeband(true),
        PlaybackCommand::SetInterpolation(true),
        PlaybackCommand::SetGlslShaders(vec![PathBuf::from("/sandbox/x.glsl")]),
        PlaybackCommand::FrameStepForward,
        PlaybackCommand::FrameStepBackward,
        PlaybackCommand::SetVideoTransform(VideoTransform::default()),
        PlaybackCommand::SetVideoAdjustments(VideoAdjustments::default()),
        PlaybackCommand::SetDeinterlace(DeinterlaceMode::Off),
        PlaybackCommand::SetToneMapping(ToneMappingMode::Auto),
        PlaybackCommand::SetVideoCrop(VideoCropMode::Off),
        PlaybackCommand::SetPreferredLanguages {
            audio: "jpn".to_string(),
            subtitle: "eng".to_string(),
        },
        PlaybackCommand::SetAbLoop {
            a: Some(1.0),
            b: Some(2.0),
        },
    ];
    let expected = degraded.len();
    for command in degraded {
        assert!(backend.send_command(command).is_ok());
    }
    let warnings = drain(&rx);
    assert_eq!(warnings.len(), expected);
    for event in warnings {
        match event {
            PlaybackEvent::Warning(message) => {
                assert!(message.starts_with("ohos: "), "message: {message}");
                assert!(message.contains("not supported on OHOS AVPlayer"));
            }
            other => panic!("expected warning, got {other:?}"),
        }
    }
    assert!(backend.drain_ops().is_empty());

    // Repeating degraded kinds does not spam additional warnings.
    backend
        .send_command(PlaybackCommand::SetAudioDelay(0.1))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetDeband(false))
        .unwrap();
    assert!(drain(&rx).is_empty());

    // SetHwDecMode: AutoSafe is accepted silently; other modes warn once.
    backend
        .send_command(PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe))
        .unwrap();
    assert!(drain(&rx).is_empty());
    backend
        .send_command(PlaybackCommand::SetHwDecMode(HwDecMode::VaApi))
        .unwrap();
    let warnings = drain(&rx);
    assert_eq!(warnings.len(), 1);
    match &warnings[0] {
        PlaybackEvent::Warning(message) => {
            assert!(message.starts_with("ohos: "));
            assert!(message.contains("vaapi"));
        }
        other => panic!("expected warning, got {other:?}"),
    }
    backend
        .send_command(PlaybackCommand::SetHwDecMode(HwDecMode::NvDec))
        .unwrap();
    assert!(drain(&rx).is_empty());

    // Screenshot requests report failure to the UI without Err.
    let path = PathBuf::from("/sandbox/shot.png");
    assert!(
        backend
            .send_command(PlaybackCommand::TakeScreenshot {
                path: path.clone(),
                mode: ScreenshotMode::Video,
            })
            .is_ok()
    );
    assert_eq!(
        drain(&rx),
        vec![PlaybackEvent::ScreenshotFailed(
            "ohos: not supported on HarmonyOS AVPlayer yet".to_string()
        )]
    );
    assert!(
        backend
            .send_command(PlaybackCommand::TakeScreenshot {
                path,
                mode: ScreenshotMode::Subtitles,
            })
            .is_ok()
    );
    assert_eq!(drain(&rx).len(), 1);
    assert!(backend.drain_ops().is_empty());
}

#[test]
fn hard_unavailable_transport_and_input_commands_return_err() {
    let backend = AvPlayerBackend::new();
    let rx = backend.subscribe_events();
    match backend.send_command(PlaybackCommand::SeekChapter(0)) {
        Err(CoreError::Backend(message)) => {
            assert!(message.starts_with("ohos: "), "message: {message}");
            assert!(
                message.contains("unsupported on OHOS AVPlayer"),
                "message: {message}"
            );
            assert!(message.contains("chapter seek"), "message: {message}");
        }
        other => panic!("expected backend error, got {other:?}"),
    }
    assert!(backend.drain_ops().is_empty());
    assert!(drain(&rx).is_empty());
}

#[test]
fn track_selection_commands_emit_select_ops_and_preserve_generation() {
    let backend = AvPlayerBackend::new();
    let rx = backend.subscribe_events();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mkv"),
            start_position_secs: None,
        })
        .unwrap();
    let load_op = backend.drain_ops().remove(0);
    let _ = drain(&rx);

    backend
        .send_command(PlaybackCommand::SetAudioTrack(Some(2)))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSubtitleTrack(None))
        .unwrap();
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 2);
    assert_eq!(ops[0].generation, load_op.generation);
    assert_eq!(ops[0].seq, load_op.seq + 1);
    assert!(matches!(
        ops[0].op,
        AvPlayerOpKind::SelectAudioTrack { track_id: Some(2) }
    ));
    assert!(matches!(
        ops[1].op,
        AvPlayerOpKind::SelectSubtitleTrack { track_id: None }
    ));
    assert!(drain(&rx).is_empty());
}

#[test]
fn uri_source_validation_and_network_gating_are_ohos_prefixed() {
    use lumina_backend_ohos::{
        source_requires_network, url_requires_network, validate_media_source, validate_uri_source,
        validate_url,
    };

    assert!(validate_uri_source("file:///sandbox/a.mp4", false).is_ok());
    assert!(validate_uri_source("https://example.com/a.m3u8", true).is_ok());
    assert!(validate_uri_source("http://example.com/a.mp4", true).is_ok());
    let gated = validate_uri_source("https://example.com/a.m3u8", false).unwrap_err();
    assert!(gated.starts_with("ohos: "), "{gated}");
    assert!(gated.contains("INTERNET"), "{gated}");

    let unsupported = validate_media_source(
        &MediaSource::Uri("ftp://example.com/a.mp4".to_string()),
        true,
    )
    .unwrap_err();
    assert!(unsupported.starts_with("ohos: "), "{unsupported}");
    assert!(
        unsupported.contains("unsupported URI scheme"),
        "{unsupported}"
    );
    let invalid = validate_uri_source("not-a-uri", true).unwrap_err();
    assert!(invalid.starts_with("ohos: "), "{invalid}");
    let spaced = validate_uri_source("https://example.com/a b.mp4", true).unwrap_err();
    assert!(spaced.starts_with("ohos: "), "{spaced}");
    assert!(
        validate_media_source(
            &MediaSource::LocalPath(PathBuf::from("/sandbox/a.mp4")),
            false
        )
        .is_ok()
    );
    assert!(validate_url("https://example.com/live.m3u8", true).is_ok());
    assert!(
        validate_url("   ", true)
            .unwrap_err()
            .contains("must not be empty")
    );

    assert!(source_requires_network(&MediaSource::Uri(
        "https://example.com/a.mp4".to_string()
    )));
    assert!(source_requires_network(&MediaSource::Uri(
        "http://example.com/a.mp4".to_string()
    )));
    assert!(!source_requires_network(&uri_source("a.mp4")));
    assert!(url_requires_network("https://example.com/a.mp4"));
    assert!(!url_requires_network("file:///sandbox/a.mp4"));

    // Backend Load accepts network URLs when enabled and rejects unsupported
    // schemes without advancing the generation or emitting LoadStarted.
    let backend = AvPlayerBackend::new();
    let rx = backend.subscribe_events();
    assert!(
        backend
            .send_command(PlaybackCommand::Load {
                source: MediaSource::Uri("https://example.com/live.m3u8".to_string()),
                start_position_secs: None,
            })
            .is_ok()
    );
    let network_ops = backend.drain_ops();
    assert_eq!(network_ops.len(), 1);
    assert!(matches!(network_ops[0].op, AvPlayerOpKind::Load { .. }));
    assert_eq!(network_ops[0].generation, 1);
    let markers = drain(&rx);
    assert!(matches!(
        markers.as_slice(),
        [PlaybackEvent::LoadStarted { source: MediaSource::Uri(uri) }]
            if uri == "https://example.com/live.m3u8"
    ));

    let rejected = backend
        .send_command(PlaybackCommand::Load {
            source: MediaSource::Uri("ftp://example.com/a.mp4".to_string()),
            start_position_secs: None,
        })
        .unwrap_err();
    match rejected {
        CoreError::Backend(message) => {
            assert!(message.starts_with("ohos: "), "{message}");
            assert!(message.contains("unsupported URI scheme"), "{message}");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(backend.drain_ops().is_empty());
    assert!(drain(&rx).is_empty());
    assert_eq!(backend.current_generation(), 1);
}

#[test]
fn capability_flags_and_hwdec_modes_match_skeleton_contract() {
    let caps = AvPlayerBackend::avplayer_capabilities();
    assert_eq!(caps.api_version, OHOS_API_VERSION);
    assert_eq!(caps.api_version, 18);
    assert_eq!(
        caps.supported_commands,
        vec![
            CommandKind::Load,
            CommandKind::Play,
            CommandKind::Pause,
            CommandKind::TogglePause,
            CommandKind::Stop,
            CommandKind::SeekAbsolute,
            CommandKind::SeekRelative,
            CommandKind::SetVolume,
            CommandKind::SetMute,
            CommandKind::SetSpeed,
            CommandKind::ResizeViewport,
            CommandKind::SetAudioTrack,
            CommandKind::SetSubtitleTrack,
        ]
    );
    assert_eq!(caps.hwdec_modes, vec!["auto-safe", "off"]);
    assert_eq!(
        caps.speed_range,
        SpeedRange {
            min: MIN_SPEED,
            max: MAX_SPEED
        }
    );
    assert_eq!(caps.volume_max_percent, 100);
    assert!(caps.supports_network);
    assert!(caps.supports_fd);
    assert!(caps.supports_surface);
    assert!(caps.supports_track_select);
    assert!(caps.supports_external_subtitle);
    assert!(!caps.supports_screenshot);
    assert!(!caps.supports_ab_loop);

    let backend = AvPlayerBackend::new();
    assert!(backend.sequences_events());
    assert_eq!(
        backend.hwdec_capabilities().modes,
        vec![HwDecMode::AutoSafe, HwDecMode::Off]
    );
    assert_eq!(AvPlayerBackend::default().current_generation(), 0);
}

#[test]
fn shared_playback_capabilities_project_ohos_v1_contract() {
    let backend = AvPlayerBackend::new();
    let caps = PlaybackBackend::capabilities(&backend);
    assert_eq!(
        caps.features,
        vec![
            BackendFeature::FileDescriptorSource,
            BackendFeature::NetworkUriSource,
            BackendFeature::LocalPathSource,
            BackendFeature::AudioTrackSelection,
            BackendFeature::SubtitleTrackSelection,
            BackendFeature::ExternalSubtitles,
            BackendFeature::SubtitleStyle,
            BackendFeature::SubtitleVisibility,
            BackendFeature::SubtitleDelay,
            BackendFeature::SubtitleCodepage,
        ]
    );
    assert_eq!(caps.hwdec.modes, vec![HwDecMode::AutoSafe, HwDecMode::Off]);
    assert_eq!(caps.volume_min, 0.0);
    assert_eq!(caps.volume_max, 100.0);
    assert_eq!(
        caps.speed_range,
        lumina_core::SpeedRange {
            min: MIN_SPEED,
            max: MAX_SPEED,
        }
    );
    assert_eq!(caps.revision, 0);
    assert_eq!(backend.hwdec_capabilities().modes, caps.hwdec.modes);

    // Only the genuinely supported source and track features are advertised;
    // volume boost and every degraded feature family stay absent.
    for absent in BackendFeature::ALL {
        if !matches!(
            absent,
            BackendFeature::FileDescriptorSource
                | BackendFeature::NetworkUriSource
                | BackendFeature::LocalPathSource
                | BackendFeature::AudioTrackSelection
                | BackendFeature::SubtitleTrackSelection
                | BackendFeature::ExternalSubtitles
                | BackendFeature::SubtitleStyle
                | BackendFeature::SubtitleVisibility
                | BackendFeature::SubtitleDelay
                | BackendFeature::SubtitleCodepage
        ) {
            assert!(!caps.supports(absent), "{absent} must be absent");
        }
    }
    assert!(caps.supports_command(&PlaybackCommand::Load {
        source: MediaSource::LocalPath(PathBuf::from("/sandbox/a.mp4")),
        start_position_secs: None,
    }));
    assert!(caps.supports_command(&PlaybackCommand::Load {
        source: MediaSource::Uri("file:///sandbox/a.mp4".to_string()),
        start_position_secs: None,
    }));
    assert!(caps.supports_command(&PlaybackCommand::Load {
        source: MediaSource::FileDescriptor {
            fd: 7,
            display_name: "a.mp4".to_string(),
        },
        start_position_secs: None,
    }));
    assert!(caps.supports_command(&PlaybackCommand::Load {
        source: MediaSource::Uri("https://example.com/live.m3u8".to_string()),
        start_position_secs: None,
    }));
    assert!(caps.supports_command(&PlaybackCommand::SetAudioTrack(Some(1))));
    assert!(caps.supports_command(&PlaybackCommand::SetSubtitleTrack(None)));
    assert!(caps.supports_command(&PlaybackCommand::SetVolume(100.0)));
    assert!(!caps.supports_command(&PlaybackCommand::SetVolume(120.0)));
    assert!(caps.supports_command(&PlaybackCommand::SetSpeed(1.5)));
    assert!(
        caps.supports_command(&PlaybackCommand::AddExternalSubtitle(PathBuf::from(
            "/sandbox/a.srt"
        )))
    );
    assert!(caps.supports_command(&PlaybackCommand::UpdateSubtitleStyle(
        SubtitleConfig::default()
    )));
    assert!(caps.supports_command(&PlaybackCommand::SetSubtitleDelay(0.5)));
    assert!(caps.supports_command(&PlaybackCommand::SetSubtitleVisibility(false)));
    assert!(!caps.supports_command(&PlaybackCommand::TakeScreenshot {
        path: PathBuf::from("/sandbox/shot.png"),
        mode: ScreenshotMode::Video,
    }));

    // A controller constructed with the OHOS backend sees the same projection
    // instead of the full desktop fallback.
    let shared_backend = Arc::new(AvPlayerBackend::new());
    let controller = controller(&shared_backend);
    assert_eq!(controller.capabilities(), &caps);
    assert_eq!(controller.snapshot().capabilities, caps);
}

#[test]
fn shared_playback_capabilities_track_platform_flags() {
    let mut platform = AvPlayerCapabilities::ohos_v1();
    platform.supports_fd = false;
    platform.supports_external_subtitle = false;
    assert_eq!(
        platform.shared_playback_capabilities().features,
        vec![
            BackendFeature::NetworkUriSource,
            BackendFeature::LocalPathSource,
            BackendFeature::AudioTrackSelection,
            BackendFeature::SubtitleTrackSelection,
        ]
    );

    platform.supports_fd = true;
    platform.supports_network = true;
    platform.supports_track_select = true;
    platform.supports_external_subtitle = true;
    platform.supports_screenshot = true;
    platform.supports_ab_loop = true;
    platform.volume_max_percent = 150;
    let shared = platform.shared_playback_capabilities();
    assert_eq!(
        shared.features,
        vec![
            BackendFeature::FileDescriptorSource,
            BackendFeature::NetworkUriSource,
            BackendFeature::LocalPathSource,
            BackendFeature::AudioTrackSelection,
            BackendFeature::SubtitleTrackSelection,
            BackendFeature::ExternalSubtitles,
            BackendFeature::SubtitleStyle,
            BackendFeature::SubtitleVisibility,
            BackendFeature::SubtitleDelay,
            BackendFeature::SubtitleCodepage,
            BackendFeature::AbLoop,
            BackendFeature::Screenshot,
        ]
    );
    assert_eq!(shared.volume_max, 150.0);
    assert_eq!(shared.revision, 0);
}

#[test]
fn avplayer_capabilities_wire_json_shape_is_unchanged() {
    let value = serde_json::to_value(AvPlayerBackend::avplayer_capabilities()).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "api_version": 18,
            "supported_commands": [
                "load",
                "play",
                "pause",
                "toggle_pause",
                "stop",
                "seek_absolute",
                "seek_relative",
                "set_volume",
                "set_mute",
                "set_speed",
                "resize_viewport",
                "set_audio_track",
                "set_subtitle_track"
            ],
            "hwdec_modes": ["auto-safe", "off"],
            "speed_range": {"min": MIN_SPEED, "max": MAX_SPEED},
            "volume_max_percent": 100,
            "supports_network": true,
            "supports_fd": true,
            "supports_surface": true,
            "supports_track_select": true,
            "supports_external_subtitle": true,
            "supports_screenshot": false,
            "supports_ab_loop": false
        })
    );
}

#[test]
fn shutdown_queues_release_closes_event_stream_and_is_idempotent() {
    let backend = AvPlayerBackend::new();
    let rx = backend.subscribe_events();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    let _ = drain(&rx);
    let _ = backend.drain_ops();
    let generation_before = backend.current_generation();

    backend.shutdown();
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert!(matches!(ops[0].op, AvPlayerOpKind::Release));
    assert!(ops[0].generation > generation_before);
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Disconnected)));
    assert!(drain(&rx).is_empty());

    match backend.send_command(PlaybackCommand::Play) {
        Err(CoreError::Backend(message)) => {
            assert!(message.starts_with("ohos: "));
            assert!(message.contains("shut down"));
        }
        other => panic!("expected backend error, got {other:?}"),
    }
    assert!(
        backend
            .handle_host_event(prepared_event(1, 10.0))
            .is_empty()
    );

    backend.shutdown();
    assert!(backend.drain_ops().is_empty());
}

#[test]
fn command_result_ok_and_error_policy() {
    let backend = AvPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    let load_op = backend.next_op().unwrap();
    assert!(matches!(load_op.op, AvPlayerOpKind::Load { .. }));

    // Failed load is fatal -> Error, prefixed.
    assert_eq!(
        backend.handle_host_event(AvPlayerEvent::new(
            1,
            Some(load_op.seq),
            AvPlayerEventKind::CommandResult {
                ok: false,
                error: Some("fdSrc rejected".to_string()),
            }
        )),
        vec![PlaybackEvent::Error("ohos: fdSrc rejected".to_string())]
    );

    // Failed non-load op degrades to a Warning.
    backend
        .send_command(PlaybackCommand::SetSpeed(1.5))
        .unwrap();
    let speed_op = backend.next_op().unwrap();
    assert_eq!(
        backend.handle_host_event(AvPlayerEvent::new(
            1,
            Some(speed_op.seq),
            AvPlayerEventKind::CommandResult {
                ok: false,
                error: Some("speed unsupported".to_string()),
            }
        )),
        vec![PlaybackEvent::Warning(
            "ohos: speed unsupported".to_string()
        )]
    );

    // Successful command result clears the op silently.
    backend.send_command(PlaybackCommand::Play).unwrap();
    let play_op = backend.next_op().unwrap();
    assert!(
        backend
            .handle_host_event(AvPlayerEvent::new(
                1,
                Some(play_op.seq),
                AvPlayerEventKind::CommandResult {
                    ok: true,
                    error: None,
                }
            ))
            .is_empty()
    );
}

#[test]
fn controller_resize_viewport_updates_backend_and_ignores_zero() {
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);
    assert_eq!(backend.viewport(), ViewportSize::default());

    controller.resize_viewport(834, 1194);
    assert_eq!(
        backend.viewport(),
        ViewportSize {
            width: 834,
            height: 1194
        }
    );
    assert!(backend.drain_ops().is_empty());

    controller.resize_viewport(0, 600);
    controller.resize_viewport(600, 0);
    assert_eq!(
        backend.viewport(),
        ViewportSize {
            width: 834,
            height: 1194
        }
    );
}

#[test]
fn no_is_panics_on_non_finite_or_extreme_command_values() {
    let backend = AvPlayerBackend::new();
    for command in [
        PlaybackCommand::SeekAbsolute(f64::NAN),
        PlaybackCommand::SeekAbsolute(f64::INFINITY),
        PlaybackCommand::SeekRelative(f64::NEG_INFINITY),
        PlaybackCommand::SetVolume(f64::NAN),
        PlaybackCommand::SetSpeed(f64::NAN),
        PlaybackCommand::SetSpeed(f64::INFINITY),
        PlaybackCommand::Load {
            source: MediaSource::FileDescriptor {
                fd: 12,
                display_name: "clip.mp4".to_string(),
            },
            start_position_secs: Some(f64::NAN),
        },
    ] {
        assert!(backend.send_command(command).is_ok());
    }
    let ops = backend.drain_ops();
    assert!(!ops.is_empty());
    for op in ops {
        match op.op {
            AvPlayerOpKind::Seek { position_secs } => assert!(position_secs.is_finite()),
            AvPlayerOpKind::SetVolume { volume_percent } => {
                assert!(volume_percent.is_finite())
            }
            AvPlayerOpKind::SetSpeed { speed } => assert!(speed.is_finite()),
            AvPlayerOpKind::Load {
                start_position_secs: Some(start),
                ..
            } => assert!(start.is_finite()),
            AvPlayerOpKind::Load {
                start_position_secs: None,
                ..
            } => {}
            _ => {}
        }
    }
}

#[test]
fn capabilities_response_keeps_platform_fields_and_adds_shared_projections() {
    let caps = AvPlayerCapabilities::ohos_v1();
    let response = BridgeCapabilitiesResponse::from_capabilities(caps.clone());
    let value = serde_json::to_value(&response).unwrap();

    // Existing platform fields remain at the top level (additive contract).
    assert_eq!(value["api_version"], 18);
    assert_eq!(value["supports_network"], true);
    assert_eq!(value["supports_fd"], true);
    assert_eq!(value["supports_surface"], true);
    assert_eq!(value["supports_track_select"], true);
    assert_eq!(value["supports_external_subtitle"], true);
    assert_eq!(value["supports_screenshot"], false);
    assert_eq!(value["supports_ab_loop"], false);
    assert_eq!(value["volume_max_percent"], 100);
    let commands = value["supported_commands"].as_array().unwrap();
    assert!(commands.contains(&serde_json::json!("set_audio_track")));
    assert!(commands.contains(&serde_json::json!("set_subtitle_track")));

    // Shared lumina-core PlaybackCapabilities JSON projection.
    let playback = &value["playbackCapabilities"];
    assert_eq!(
        playback["features"],
        serde_json::json!([
            "file_descriptor_source",
            "network_uri_source",
            "local_path_source",
            "audio_track_selection",
            "subtitle_track_selection",
            "external_subtitles",
            "subtitle_style",
            "subtitle_visibility",
            "subtitle_delay",
            "subtitle_codepage"
        ])
    );
    assert_eq!(
        playback["hwdec"]["modes"],
        serde_json::json!(["auto-safe", "off"])
    );
    assert_eq!(playback["volume_min"], 0.0);
    assert_eq!(playback["volume_max"], 100.0);
    assert_eq!(
        playback["speed_range"],
        serde_json::json!({"min": MIN_SPEED, "max": MAX_SPEED})
    );
    assert_eq!(playback["revision"], 0);

    // UI capability snapshot projection parseable by UiCapabilitySnapshot::from_parts.
    let ui = &value["uiCapabilities"];
    assert_eq!(ui["features"], playback["features"]);
    assert_eq!(ui["unknown_features"], serde_json::json!([]));
    assert_eq!(ui["hwdec_modes"], serde_json::json!(["auto-safe", "off"]));
    assert_eq!(ui["volume_min"], 0.0);
    assert_eq!(ui["volume_max"], 100.0);
    assert_eq!(ui["speed_min"], MIN_SPEED);
    assert_eq!(ui["speed_max"], MAX_SPEED);
    assert_eq!(ui["revision"], 0);

    // init/health embed the same metadata under camelCase keys.
    let metadata = BridgeCapabilityMetadata::from_capabilities(&caps);
    let metadata_value = serde_json::to_value(&metadata).unwrap();
    assert_eq!(metadata_value["playbackCapabilities"], *playback);
    assert_eq!(metadata_value["uiCapabilities"], *ui);
    assert!(metadata_value.get("capabilities").is_none());

    // The full capabilities response round-trips with both old and new fields.
    let parsed: BridgeCapabilitiesResponse = serde_json::from_value(value).unwrap();
    assert_eq!(parsed, response);
}

#[test]
fn capability_response_adds_parity_p2_platform_and_fixed_exemptions() {
    let caps = AvPlayerCapabilities::ohos_v1();
    let response = BridgeCapabilitiesResponse::from_capabilities(caps.clone());
    let value = serde_json::to_value(&response).unwrap();
    assert_eq!(
        value["parityCapabilities"]["features"],
        serde_json::json!([
            "subtitle_discovery",
            "subtitle_basic_styling",
            "library_scan",
            "library_resume",
            "history",
            "playlists",
            "favorites",
            "search",
            "themes",
            "locale",
            "shortcuts"
        ])
    );
    assert_eq!(value["p2Capabilities"]["themesLocale"], true);
    assert_eq!(value["p2Capabilities"]["keyboardPointerShortcuts"], true);
    assert_eq!(value["p2Capabilities"]["mediaLibrary"], true);
    assert_eq!(
        value["p2Capabilities"]["historyPlaylistsFavoritesSearch"],
        true
    );
    assert_eq!(value["p2Capabilities"]["backgroundAudioMiniPlayer"], false);
    assert_eq!(value["p2Capabilities"]["mediaSession"], false);
    assert_eq!(value["platformCapabilities"]["externalFfmpeg"], false);
    assert_eq!(value["platformCapabilities"]["externalYtdlp"], false);
    let exemptions = &value["exemptions"];
    for (key, reason_key) in [
        (
            "glslShadersMpvFilters",
            "mobile.exempt.glsl_shaders_mpv_filters",
        ),
        (
            "ytdlpStreamResolution",
            "mobile.exempt.ytdlp_stream_resolution",
        ),
        (
            "ffmpegCliDependentFeatures",
            "mobile.exempt.ffmpeg_cli_dependent_features",
        ),
    ] {
        assert_eq!(exemptions[key]["supported"], false);
        assert_eq!(exemptions[key]["reasonKey"], reason_key);
        assert!(
            exemptions[key]["reason"]
                .as_str()
                .is_some_and(|reason| !reason.is_empty())
        );
    }

    // Metadata embedded in init/health carries the same additive contract.
    let metadata = BridgeCapabilityMetadata::from_capabilities(&caps);
    let metadata_value = serde_json::to_value(&metadata).unwrap();
    assert_eq!(
        metadata_value["parityCapabilities"],
        value["parityCapabilities"]
    );
    assert_eq!(metadata_value["p2Capabilities"], value["p2Capabilities"]);
    assert_eq!(
        metadata_value["platformCapabilities"],
        value["platformCapabilities"]
    );
    assert_eq!(metadata_value["exemptions"], value["exemptions"]);

    // Old payloads omitting all new fields deserialize to conservative defaults.
    let mut legacy = value.clone();
    let object = legacy.as_object_mut().unwrap();
    for key in [
        "parityCapabilities",
        "p2Capabilities",
        "platformCapabilities",
        "exemptions",
    ] {
        object.remove(key);
    }
    let parsed: BridgeCapabilitiesResponse = serde_json::from_value(legacy).unwrap();
    assert!(parsed.parity_capabilities.features.is_empty());
    assert!(!parsed.p2_capabilities.themes_locale);
    assert!(!parsed.p2_capabilities.keyboard_pointer_shortcuts);
    assert!(!parsed.platform_capabilities.external_ffmpeg);
    assert!(!parsed.platform_capabilities.external_ytdlp);
    assert!(!parsed.exemptions.glsl_shaders_mpv_filters.supported);
    assert!(!parsed.exemptions.ytdlp_stream_resolution.supported);
    assert!(!parsed.exemptions.ffmpeg_cli_dependent_features.supported);

    // Unknown/future parity feature strings are preserved on parse, and a
    // payload claiming an exemption is supported is coerced back to denied.
    let mut customized = value.clone();
    customized["parityCapabilities"]["features"] =
        serde_json::json!(["themes", "future_parity_feature", "locale"]);
    customized["exemptions"]["glslShadersMpvFilters"]["supported"] = serde_json::json!(true);
    let parsed: BridgeCapabilitiesResponse = serde_json::from_value(customized).unwrap();
    assert_eq!(
        parsed.parity_capabilities.features,
        vec![
            "themes".to_string(),
            "future_parity_feature".to_string(),
            "locale".to_string()
        ]
    );
    assert_eq!(
        parsed.parity_capabilities.unknown_features(),
        vec!["future_parity_feature".to_string()]
    );
    assert!(parsed.parity_capabilities.declares("future_parity_feature"));
    assert!(
        parsed
            .parity_capabilities
            .supports(lumina_core::ParityFeature::Themes)
    );
    assert!(!parsed.exemptions.glsl_shaders_mpv_filters.supported);

    // Standalone parity projection canonicalizes known flags and preserves
    // unknown strings sorted/deduplicated. All 35 shared ParityFeature ids are
    // recognized in canonical order.
    let all_shared = ParityCapabilitiesProjection::from_feature_strings(
        lumina_core::ParityFeature::ALL
            .iter()
            .map(|feature| feature.as_str()),
    );
    assert_eq!(all_shared.features.len(), 35);
    assert_eq!(
        all_shared.features,
        lumina_mobile_core::PARITY_FEATURE_WIRE_KEYS
            .iter()
            .map(|key| (*key).to_string())
            .collect::<Vec<_>>()
    );
    assert!(all_shared.unknown_features().is_empty());

    // The emitted OHOS capability payload decodes through the merged
    // mobile-core FFI contract; canonical parity flags, legacy aliases,
    // unknown preservation and OHOS explain-policy decisions all line up.
    let wire = lumina_mobile_core::UiMobileCapabilitiesWire::from_json_str(&value.to_string())
        .expect("OHOS capabilities payload must parse with mobile-core wire DTO");
    let view = wire.to_view();
    assert_eq!(
        view.parity
            .features
            .iter()
            .map(|feature| feature.as_str().to_string())
            .collect::<Vec<_>>(),
        vec![
            "subtitle_discovery".to_string(),
            "subtitle_basic_styling".to_string(),
            "library_scan".to_string(),
            "library_resume".to_string(),
            "history".to_string(),
            "playlists".to_string(),
            "favorites".to_string(),
            "search".to_string(),
            "themes".to_string(),
            "locale".to_string(),
            "shortcuts".to_string()
        ]
    );
    assert!(view.parity.unknown_features.is_empty());
    let legacy = view.legacy_p2_platform();
    assert!(legacy.themes_locale);
    assert!(legacy.keyboard_pointer_shortcuts);
    assert!(legacy.media_library);
    assert!(legacy.history_playlists_favorites_search);
    assert!(!legacy.background_audio_mini_player);
    assert!(!legacy.media_session);
    let decisions = view.degradations(lumina_mobile_core::UiMobileShell::OhosArkTs);
    let find_decision = |group_id: &str| {
        decisions
            .iter()
            .find(|decision| decision.group.as_str() == group_id)
            .copied()
            .expect("decision for group")
    };
    assert!(find_decision("subtitle_discovery_and_styling").is_supported());
    assert!(find_decision("themes_locale").is_supported());
    assert!(find_decision("keyboard_pointer_shortcuts").is_supported());
    for group_id in [
        "glsl_shaders_mpv_filters",
        "ytdlp_stream_resolution",
        "ffmpeg_cli_dependent_features",
    ] {
        let decision = find_decision(group_id);
        assert!(!decision.is_supported());
        assert_eq!(
            decision.action().map(|action| action.as_str()),
            Some("explain")
        );
        assert!(decision.reason_key().is_some());
        assert!(decision.exemption().is_some());
    }
    let library_decision = find_decision("media_library");
    assert!(library_decision.is_supported());
    assert_eq!(library_decision.reason_key(), None);
    let history_decision = find_decision("history_playlists_favorites_search");
    assert!(history_decision.is_supported());
    assert_eq!(history_decision.reason_key(), None);
    let background_decision = find_decision("background_audio_mini_player");
    assert!(!background_decision.is_supported());
    assert_eq!(
        background_decision.reason_key(),
        Some(lumina_mobile_core::UNSUPPORTED_CAPABILITY_REASON_KEY)
    );

    // Emitted camelCase P2/exemption keys match the shared FFI naming contract.
    let mut p2_keys: Vec<String> = value["p2Capabilities"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let mut expected_p2_keys: Vec<String> = lumina_mobile_core::P2_PLATFORM_WIRE_KEYS
        .iter()
        .map(|key| lumina_mobile_core::to_camel_case(key))
        .collect();
    p2_keys.sort();
    expected_p2_keys.sort();
    assert_eq!(p2_keys, expected_p2_keys);
    let mut exemption_keys: Vec<String> = value["exemptions"]
        .as_object()
        .unwrap()
        .keys()
        .cloned()
        .collect();
    let mut expected_exemption_keys: Vec<String> = lumina_mobile_core::EXEMPTION_WIRE_KEYS
        .iter()
        .map(|key| lumina_mobile_core::to_camel_case(key))
        .collect();
    exemption_keys.sort();
    expected_exemption_keys.sort();
    assert_eq!(exemption_keys, expected_exemption_keys);
    let response_exemptions = &response.exemptions;
    for (feature, status) in [
        (
            lumina_mobile_core::UiExemptFeature::GlslShadersMpvFilters,
            &response_exemptions.glsl_shaders_mpv_filters,
        ),
        (
            lumina_mobile_core::UiExemptFeature::YtdlpStreamResolution,
            &response_exemptions.ytdlp_stream_resolution,
        ),
        (
            lumina_mobile_core::UiExemptFeature::FfmpegCliDependentFeatures,
            &response_exemptions.ffmpeg_cli_dependent_features,
        ),
    ] {
        assert_eq!(status.reason, feature.reason());
        assert_eq!(status.reason_key, feature.reason_key());
        assert!(!status.supported);
        assert!(!feature.is_supported());
    }
    let projection = ParityCapabilitiesProjection::from_feature_strings([
        "shortcuts",
        "future_b",
        "themes",
        "future_a",
        "themes",
        "future_b",
    ]);
    assert_eq!(
        projection.features,
        vec![
            "themes".to_string(),
            "shortcuts".to_string(),
            "future_a".to_string(),
            "future_b".to_string()
        ]
    );
    assert_eq!(
        projection.unknown_features(),
        vec!["future_a".to_string(), "future_b".to_string()]
    );

    // uiCapabilities keeps unknown T2 features and missing fields use safe
    // defaults matching the shared snapshot contract.
    let ui = serde_json::from_str::<UiCapabilityProjection>(
        r#"{"features": ["local_path_source", "future_t2_feature"]}"#,
    )
    .unwrap()
    .normalized();
    assert_eq!(ui.features, vec!["local_path_source".to_string()]);
    assert_eq!(ui.unknown_features, vec!["future_t2_feature".to_string()]);
    assert_eq!(ui.volume_min, 0.0);
    assert_eq!(ui.volume_max, 150.0);
    assert_eq!(ui.speed_min, MIN_SPEED);
    assert_eq!(ui.speed_max, MAX_SPEED);
    assert_eq!(ui.revision, 0);
}

#[test]
fn subtitle_and_appearance_actions_persist_shared_config_and_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let backend = Arc::new(AvPlayerBackend::new());
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    let mut controller = PlaybackController::new(
        backend_trait,
        LibraryDb::open_in_memory().unwrap(),
        Config::default(),
    )
    .with_config_path(config_path.clone());

    let style_json = serde_json::json!({
        "action": "set_subtitle_style",
        "style": {
            "font_family": "Noto Sans CJK SC",
            "font_scale_percent": 150.0,
            "text_color_rgb": 16760320,
            "background_color_rgb": 0,
            "background_opacity_percent": 40.0,
            "outline_color_rgb": 0,
            "outline_enabled": true,
            "outline_size": 3.0,
            "bold": true,
            "italic": false,
            "alignment": "bottom",
            "vertical_margin_percent": 10.0
        }
    });
    let action = parse_bridge_action(&style_json.to_string()).unwrap();
    assert!(validate_bridge_action(&action, &AvPlayerCapabilities::ohos_v1()).is_ok());
    let _ = execute_action(&mut controller, action);
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.subtitles.scale, 1.5);
    assert_eq!(persisted.subtitles.pos, 80);
    assert!(persisted.subtitles.bold);
    assert_eq!(persisted.subtitles.border_size, 3.0);
    assert_eq!(persisted.subtitles.bg_opacity, 0.4);
    let projected = SubtitleStyle::from_config(&persisted.subtitles);
    assert_eq!(projected.font_scale_percent, 150.0);
    assert!(projected.outline_enabled);
    assert_eq!(projected.outline_size, 3.0);

    // Preset style updates config too.
    let preset_action =
        parse_bridge_action(r#"{"action":"set_subtitle_style","preset":"high_contrast"}"#).unwrap();
    let _ = execute_action(&mut controller, preset_action);
    let persisted = Config::load_from(&config_path).unwrap();
    assert!(persisted.subtitles.bold);
    assert_eq!(persisted.subtitles.border_size, 3.0);
    assert_eq!(persisted.subtitles.color, "#FFFF00");

    // Invalid style payloads fail cleanly, including 300% (shared config caps
    // scale at 250%).
    let invalid = parse_bridge_action(
        r#"{"action":"set_subtitle_style","style":{"font_scale_percent":999.0}}"#,
    )
    .unwrap();
    let err = validate_bridge_action(&invalid, &AvPlayerCapabilities::ohos_v1()).unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");
    let over_cap = parse_bridge_action(
        r#"{"action":"set_subtitle_style","style":{"font_scale_percent":300.0}}"#,
    )
    .unwrap();
    let err = validate_bridge_action(&over_cap, &AvPlayerCapabilities::ohos_v1()).unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");
    assert!(err.contains("250"), "{err}");
    let at_cap = parse_bridge_action(
        r#"{"action":"set_subtitle_style","style":{"font_scale_percent":250.0}}"#,
    )
    .unwrap();
    assert!(validate_bridge_action(&at_cap, &AvPlayerCapabilities::ohos_v1()).is_ok());
    let missing = parse_bridge_action(r#"{"action":"set_subtitle_style"}"#).unwrap();
    assert!(validate_bridge_action(&missing, &AvPlayerCapabilities::ohos_v1()).is_err());

    let appearance_action = parse_bridge_action(
        r#"{"action":"update_appearance","language":"zh_cn","theme_mode":"dark","accent_color":"violet","hud_opacity":0.9,"hud_auto_hide_secs":3.0}"#,
    )
    .unwrap();
    assert!(validate_bridge_action(&appearance_action, &AvPlayerCapabilities::ohos_v1()).is_ok());
    let _ = execute_action(&mut controller, appearance_action);
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.appearance.language, lumina_core::Language::ZhCn);
    assert_eq!(
        persisted.appearance.theme_mode,
        lumina_core::AppThemeMode::Dark
    );
    assert_eq!(
        persisted.appearance.accent_color,
        lumina_core::AccentColor::Violet
    );
    assert_eq!(persisted.appearance.hud_opacity, 0.9);
    assert_eq!(persisted.appearance.hud_auto_hide_secs, 3.0);
    let snapshot = BridgeSnapshot::project_full(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
        None,
        &controller.config().appearance,
        SubtitleStyle::from_config(&controller.config().subtitles),
        &controller.config().subtitles.codepage,
        controller.config().subtitles.auto_load,
        None,
        Vec::new(),
    );
    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(value["appearance"]["language"], "zh_cn");
    assert_eq!(value["subtitle_auto_load"], true);
    assert_eq!(value["appearance"]["theme_mode"], "dark");
    assert_eq!(value["appearance"]["accent_color"], "violet");
    assert_eq!(value["subtitle_style"]["bold"], serde_json::json!(true));
    assert!(
        value["shortcuts"]
            .as_array()
            .is_some_and(|items| !items.is_empty())
    );

    // Shared auto_load=false is projected additively so the shell can gate
    // automatic sidecar loading on the persisted config value.
    let mut auto_config = Config::default();
    auto_config.subtitles.auto_load = false;
    let backend2 = Arc::new(AvPlayerBackend::new());
    let backend_trait2: Arc<dyn PlaybackBackend> = backend2.clone();
    let controller2 = PlaybackController::new(
        backend_trait2,
        LibraryDb::open_in_memory().unwrap(),
        auto_config,
    );
    let snapshot2 = BridgeSnapshot::project_full(
        controller2.snapshot(),
        controller2.playlist(),
        backend2.viewport(),
        None,
        &controller2.config().appearance,
        SubtitleStyle::from_config(&controller2.config().subtitles),
        &controller2.config().subtitles.codepage,
        controller2.config().subtitles.auto_load,
        None,
        Vec::new(),
    );
    let value2 = serde_json::to_value(&snapshot2).unwrap();
    assert_eq!(value2["subtitle_auto_load"], false);
}

#[test]
fn subtitle_auto_load_action_persists_shared_config_and_is_capability_gated() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend).with_config_path(config_path.clone());

    let disable =
        parse_bridge_action(r#"{"action":"set_subtitle_auto_load","auto_load":false}"#).unwrap();
    assert_eq!(
        disable,
        BridgeAction::SetSubtitleAutoLoad { auto_load: false }
    );
    assert!(validate_bridge_action(&disable, &AvPlayerCapabilities::ohos_v1()).is_ok());
    let _ = execute_action(&mut controller, disable.clone());
    let persisted = Config::load_from(&config_path).unwrap();
    assert!(!persisted.subtitles.auto_load);
    assert!(!controller.config().subtitles.auto_load);
    let snapshot = BridgeSnapshot::project_full(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
        None,
        &controller.config().appearance,
        SubtitleStyle::from_config(&controller.config().subtitles),
        &controller.config().subtitles.codepage,
        controller.config().subtitles.auto_load,
        None,
        Vec::new(),
    );
    assert_eq!(
        serde_json::to_value(&snapshot).unwrap()["subtitle_auto_load"],
        false
    );

    // Capability honesty: bridge validation rejects the action when external
    // subtitle support is absent.
    let mut disabled = AvPlayerCapabilities::ohos_v1();
    disabled.supports_external_subtitle = false;
    let err = validate_bridge_action(&disable, &disabled).unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");
    assert!(err.contains("external subtitle auto-load"), "{err}");

    let enable =
        parse_bridge_action(r#"{"action":"set_subtitle_auto_load","auto_load":true}"#).unwrap();
    let _ = execute_action(&mut controller, enable);
    assert!(Config::load_from(&config_path).unwrap().subtitles.auto_load);
}

#[test]
fn shortcuts_map_to_controller_actions_and_validate_unknown_ids() {
    let shortcuts = ohos_shortcuts();
    let mut ids = std::collections::HashSet::new();
    for item in &shortcuts {
        assert!(
            ids.insert(item.id.clone()),
            "duplicate shortcut {}",
            item.id
        );
        assert!(!item.chord.is_empty());
        assert!(!item.label_key.is_empty());
        assert!(ohos_shortcut(&item.id).is_some());
    }
    assert!(shortcuts.iter().any(|item| item.id == "play_pause"
        && item.chord == "space"
        && item.label_key == "ActionPlayPause"));
    assert!(shortcuts.iter().any(|item| item.id == "focus_next"));
    assert!(ohos_shortcut("missing").is_none());

    let backend = Arc::new(AvPlayerBackend::new());
    let mut controller = controller(&backend);
    let unknown = parse_bridge_action(r#"{"action":"shortcut","id":"missing"}"#).unwrap();
    let err = validate_bridge_action(&unknown, &AvPlayerCapabilities::ohos_v1()).unwrap_err();
    assert!(err.starts_with("invalid_action:"), "{err}");
    assert!(validate_bridge_action(&unknown, &AvPlayerCapabilities::ohos_v1()).is_err());

    let ui_action =
        parse_bridge_action(r#"{"action":"shortcut","id":"toggle_fullscreen"}"#).unwrap();
    assert!(validate_bridge_action(&ui_action, &AvPlayerCapabilities::ohos_v1()).is_ok());
    assert!(execute_action(&mut controller, ui_action).is_empty());

    let volume_before = controller.snapshot().volume;
    let volume_up = parse_bridge_action(r#"{"action":"shortcut","id":"volume_up"}"#).unwrap();
    assert!(validate_bridge_action(&volume_up, &AvPlayerCapabilities::ohos_v1()).is_ok());
    let events = execute_action(&mut controller, volume_up);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::Volume(_))))
    );
    assert!(controller.snapshot().volume >= volume_before);

    let mute = parse_bridge_action(r#"{"action":"shortcut","id":"mute"}"#).unwrap();
    let _ = execute_action(&mut controller, mute);
    assert!(controller.snapshot().muted);

    // Media loaded allows seek shortcuts to update controller state.
    let rx = backend.subscribe_events();
    let _ = execute_action(
        &mut controller,
        BridgeAction::OpenSource {
            source: uri_source("shortcut.mp4"),
        },
    );
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    let load_op = backend
        .drain_ops()
        .into_iter()
        .find(|op| matches!(op.op, AvPlayerOpKind::Load { .. }))
        .unwrap();
    let prepared = backend.handle_host_event(AvPlayerEvent::new(
        load_op.generation,
        None,
        AvPlayerEventKind::Prepared {
            duration_secs: 100.0,
            width: Some(640),
            height: Some(360),
            has_video: true,
            has_audio: true,
            title: Some("shortcut.mp4".to_string()),
        },
    ));
    for event in prepared {
        let _ = controller.handle_backend_event(event);
    }
    let seek = parse_bridge_action(r#"{"action":"shortcut","id":"seek_forward"}"#).unwrap();
    let _ = execute_action(&mut controller, seek);
    assert!((controller.snapshot().position - 5.0).abs() < 0.01);
}

#[test]
fn external_subtitle_discovery_parse_style_and_cue_tracking() {
    let dir = tempfile::tempdir().unwrap();
    let media = dir.path().join("movie.mp4");
    std::fs::write(&media, b"not a real video").unwrap();
    let srt = dir.path().join("movie.srt");
    std::fs::write(&srt, "1\n00:00:00,500 --> 00:00:04,000\nHello SRT\n").unwrap();
    let vtt = dir.path().join("movie.en.vtt");
    std::fs::write(&vtt, "WEBVTT\n\n00:00:00.500 --> 00:00:04.000\nHello VTT\n").unwrap();
    let ass = dir.path().join("movie.zh-hans.ass");
    std::fs::write(
        &ass,
        "[Script Info]\nScriptType: v4.00+\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:00.50,0:00:04.00,Default,,0,0,0,,中文 ASS 字幕\n",
    )
    .unwrap();
    std::fs::write(
        dir.path().join("unrelated.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nIgnored\n",
    )
    .unwrap();
    let extra = dir.path().join("extras");
    std::fs::create_dir_all(&extra).unwrap();
    std::fs::write(
        extra.join("movie.fr.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nBonjour\n",
    )
    .unwrap();

    let discovered = lumina_backend_ohos::discover_for_media(
        &media,
        std::slice::from_ref(&extra),
        &["en".to_string()],
    );
    assert_eq!(discovered.scanned_directories, 2);
    assert_eq!(
        discovered
            .candidates
            .iter()
            .map(|candidate| candidate.display_name.as_str())
            .collect::<Vec<_>>(),
        vec![
            "movie.en.vtt",
            "movie.srt",
            "movie.zh-hans.ass",
            "movie.fr.srt"
        ]
    );
    let vtt_candidate = discovered
        .candidates
        .iter()
        .find(|candidate| candidate.display_name == "movie.en.vtt")
        .unwrap();
    assert_eq!(vtt_candidate.format, SubtitleFormat::WebVtt);
    assert_eq!(vtt_candidate.language, "en");
    assert_eq!(vtt_candidate.match_score, 95);
    let srt_candidate = discovered
        .candidates
        .iter()
        .find(|candidate| candidate.display_name == "movie.srt")
        .unwrap();
    assert_eq!(srt_candidate.match_score, 100);
    let ass_candidate = discovered
        .candidates
        .iter()
        .find(|candidate| candidate.display_name == "movie.zh-hans.ass")
        .unwrap();
    assert_eq!(ass_candidate.format, SubtitleFormat::Ass);
    assert_eq!(ass_candidate.language, "zh-hans");
    assert!(
        discovered
            .candidates
            .iter()
            .all(|candidate| candidate.display_name != "unrelated.srt")
    );

    // Bridge action validation rejects unsupported formats/missing files,
    // including `.sub` (not parsed by lumina-core).
    let unsupported =
        parse_bridge_action(r#"{"action":"add_external_subtitle","path":"/tmp/movie.txt"}"#)
            .unwrap();
    assert!(validate_bridge_action(&unsupported, &AvPlayerCapabilities::ohos_v1()).is_err());
    let sub = dir.path().join("movie.sub");
    std::fs::write(&sub, "{100}{200}ignored").unwrap();
    let sub_action = BridgeAction::AddExternalSubtitle {
        path: sub.to_string_lossy().into_owned(),
    };
    let err = validate_bridge_action(&sub_action, &AvPlayerCapabilities::ohos_v1()).unwrap_err();
    assert!(err.contains("supported: srt, vtt, ass, ssa"), "{err}");

    let config_path = dir.path().join("config.toml");
    let backend = Arc::new(AvPlayerBackend::new());
    let backend_events = backend.subscribe_events();
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    let mut controller = PlaybackController::new(
        backend_trait,
        LibraryDb::open_in_memory().unwrap(),
        Config::default(),
    )
    .with_config_path(config_path.clone());
    let _ = execute_action(
        &mut controller,
        BridgeAction::OpenSource {
            source: MediaSource::LocalPath(media.clone()),
        },
    );
    let load_op = backend
        .drain_ops()
        .into_iter()
        .find(|op| matches!(op.op, AvPlayerOpKind::Load { .. }))
        .unwrap();
    for event in backend_events.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    let prepared = backend.handle_host_event(AvPlayerEvent::new(
        load_op.generation,
        None,
        AvPlayerEventKind::Prepared {
            duration_secs: 10.0,
            width: Some(640),
            height: Some(360),
            has_video: true,
            has_audio: true,
            title: Some("movie.mp4".to_string()),
        },
    ));
    for event in prepared {
        let _ = controller.handle_backend_event(event);
    }

    // Discover through the bridge action and verify backend snapshot candidates.
    let discover_action = BridgeAction::DiscoverExternalSubtitles {
        media_path: media.to_string_lossy().into_owned(),
    };
    assert!(validate_bridge_action(&discover_action, &AvPlayerCapabilities::ohos_v1()).is_ok());
    let _ = execute_action_with_backend(&mut controller, &backend, discover_action);
    assert_eq!(backend.subtitle_candidates().candidates.len(), 3);

    // Load SRT, VTT and ASS sidecars sequentially; the controller parses each
    // via lumina-core and exposes the active cue in the snapshot projection.
    for (path, expected_format, expected_text) in [
        (&srt, "srt", "Hello SRT"),
        (&vtt, "vtt", "Hello VTT"),
        (&ass, "ass", "中文 ASS 字幕"),
    ] {
        let action = BridgeAction::AddExternalSubtitle {
            path: path.to_string_lossy().into_owned(),
        };
        assert!(validate_bridge_action(&action, &AvPlayerCapabilities::ohos_v1()).is_ok());
        let _ = execute_action_with_backend(&mut controller, &backend, action);
        for event in backend_events.try_iter() {
            let _ = controller.handle_backend_event(event);
        }
        let document = controller
            .subtitle_document()
            .expect("parsed subtitle document");
        assert_eq!(document.format.as_str(), expected_format);
        assert!(!document.cues.is_empty());
        let _ = controller.handle_backend_event(PlaybackEvent::PositionChanged {
            position: 1.0,
            duration: 10.0,
        });
        let (_, cue) = controller.active_subtitle_cue().expect("active cue");
        assert_eq!(cue.text, expected_text);
        let active_cue = controller
            .active_subtitle_cue()
            .map(|(_, cue)| SubtitleCue {
                text: cue.text.clone(),
                start_secs: Some(cue.start_secs),
                end_secs: Some(cue.end_secs),
            });
        let snapshot = BridgeSnapshot::project_full(
            controller.snapshot(),
            controller.playlist(),
            backend.viewport(),
            None,
            &controller.config().appearance,
            SubtitleStyle::from_config(&controller.config().subtitles),
            &controller.config().subtitles.codepage,
            controller.config().subtitles.auto_load,
            active_cue,
            backend.subtitle_candidates().candidates,
        );
        let value = serde_json::to_value(&snapshot).unwrap();
        assert_eq!(value["active_subtitle_cue"]["text"], expected_text);
        assert_eq!(value["subtitle_candidates"].as_array().unwrap().len(), 3);
    }

    // Subtitle style action persists and restores the safe projection.
    let style = parse_bridge_action(
        r#"{"action":"set_subtitle_style","style":{"font_scale_percent":125.0,"text_color_rgb":16776960,"background_opacity_percent":75.0,"outline_enabled":true,"outline_size":4.0,"bold":true,"alignment":"bottom","vertical_margin_percent":12.0}}"#,
    )
    .unwrap();
    let _ = execute_action(&mut controller, style);
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.subtitles.scale, 1.25);
    assert_eq!(persisted.subtitles.bg_opacity, 0.75);
    assert_eq!(persisted.subtitles.border_size, 4.0);
    assert!(persisted.subtitles.bold);
    let projected = SubtitleStyle::from_config(&persisted.subtitles);
    assert_eq!(projected.text_color_rgb, 0x00FF_FF00);
    assert_eq!(projected.vertical_margin_percent, 12.0);

    // Deleting/clearing subtitle track selection clears the active external
    // document and cue; cue tracker emits one transition per change.
    let _ = execute_action(
        &mut controller,
        BridgeAction::SetSubtitleTrack { track_id: None },
    );
    for event in backend_events.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    assert!(controller.subtitle_document().is_none());

    let mut tracker = SubtitleCueTracker::default();
    assert!(tracker.observe(None).is_none());
    let event = tracker.observe(Some(("Hello", 1.0, 2.0))).unwrap();
    assert_eq!(
        serde_json::to_value(&event).unwrap(),
        serde_json::json!({
            "event": "subtitle_cue_changed",
            "text": "Hello",
            "start_secs": 1.0,
            "end_secs": 2.0
        })
    );
    assert!(tracker.observe(Some(("Hello", 1.0, 2.0))).is_none());
    let cleared = tracker.observe(None).unwrap();
    assert_eq!(
        serde_json::to_value(&cleared).unwrap(),
        serde_json::json!({
            "event": "subtitle_cue_changed",
            "text": null,
            "start_secs": null,
            "end_secs": null
        })
    );
}

#[test]
fn advertised_shortcuts_have_prism_or_local_labels_and_shell_mappings() {
    use std::collections::HashSet;

    let catalog = include_str!("../../../crates/lumina-ui/assets/i18n_catalog.tsv");
    let catalog_keys: HashSet<&str> = catalog
        .lines()
        .filter(|line| !line.starts_with('#') && !line.trim().is_empty())
        .filter_map(|line| line.split('\t').next())
        .collect();
    let localization = include_str!("../../../ohos/entry/src/main/ets/common/Localization.ets");
    let index_ets = include_str!("../../../ohos/entry/src/main/ets/pages/Index.ets");

    // Every Prism id used by Localization.ets must exist in the shared catalog;
    // OHOS-local additions must be explicitly namespaced with `ohos.`.
    for line in localization.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("case '")
            && let Some(key) = rest.split('\'').next()
        {
            assert!(
                catalog_keys.contains(key) || key.starts_with("ohos."),
                "Localization.ets key '{key}' is neither in the Prism catalog nor ohos.*"
            );
        }
    }

    let mapping_start = index_ets
        .find("private shortcutIdForEvent")
        .expect("shell shortcutIdForEvent exists");
    let mapping_end = index_ets[mapping_start..]
        .find("private handleKeyEvent")
        .expect("shell handleKeyEvent follows shortcutIdForEvent")
        + mapping_start;
    let mapping_body = &index_ets[mapping_start..mapping_end];

    // Every advertised shortcut must have a valid Prism/local label, a direct
    // shell key mapping (`return '<id>';` + chord token literal), and a matching
    // local fallback row.
    for item in ohos_shortcuts() {
        let prism_label = catalog_keys.contains(item.label_key.as_str());
        let local_label = item.label_key.starts_with("ohos.")
            && localization.contains(&format!("case '{}':", item.label_key));
        assert!(
            prism_label || local_label,
            "shortcut {} has invalid label_key '{}'",
            item.id,
            item.label_key
        );
        assert!(
            mapping_body.contains(&format!("return '{}';", item.id)),
            "shell key handler is missing a mapping for advertised shortcut {}",
            item.id
        );
        for chord_alias in item.chord.split('/') {
            assert!(
                mapping_body.contains(&format!("'{chord_alias}'")),
                "shell key handler is missing chord token '{chord_alias}' for shortcut {}",
                item.id
            );
        }
        let expected_fallback = format!(
            "{{ id: '{}', chord: '{}', action: '{}', label_key: '{}' }}",
            item.id, item.chord, item.action, item.label_key
        );
        assert!(
            index_ets.contains(&expected_fallback),
            "FALLBACK_SHORTCUTS is out of sync for {}: expected {expected_fallback}",
            item.id
        );
    }

    // Focus/input isolation and event consumption are locked in the shell.
    assert!(index_ets.contains("if (this.textInputFocused || this.pickerActive)"));
    assert!(index_ets.contains("event.stopPropagation();"));
    assert!(index_ets.contains(".onFocus(() => {"));
    assert!(index_ets.contains(".onBlur(() => {"));

    // Prism's seek labels are 5s; the bridge must execute the same step.
    assert_eq!(
        ohos_shortcut("seek_backward").unwrap().label_key,
        "ActionSeekBackward"
    );
    assert_eq!(
        ohos_shortcut("seek_forward").unwrap().label_key,
        "ActionSeekForward"
    );
    assert_eq!(ohos_shortcut("stop"), None);
    assert_eq!(ohos_shortcut("seek_backward_large"), None);
    assert_eq!(ohos_shortcut("seek_forward_large"), None);
    assert_eq!(ohos_shortcut("focus_previous"), None);
    // Reachable entries include backspace and tab mappings.
    assert!(index_ets.contains("return 'speed_reset';"));
    assert!(index_ets.contains("return 'focus_next';"));

    // Theme tokens use exact ARGB accent tokens (sky soft_bg typo fixed) and
    // the dark card matches the Prism menu token; light card is opaque.
    let theme_tokens = include_str!("../../../ohos/entry/src/main/ets/common/ThemeTokens.ets");
    for token in [
        "#3860B1FB",
        "#E61D79CD",
        "#E66B22C9",
        "#E627C478",
        "#E6CD911D",
        "#E6C5265F",
        "#E6C94A22",
        "#D9121217",
        "#FFFFFF",
    ] {
        assert!(theme_tokens.contains(token), "ThemeTokens missing {token}");
    }
    assert!(!theme_tokens.contains("#3896B1FB"));
}

#[test]
fn bridge_event_assembler_orders_controller_discovery_and_cue_events() {
    let mut assembler = BridgeEventAssembler::default();
    let mut events = Vec::new();
    assembler.push_controller_events(
        &mut events,
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Volume(50.0)),
        ],
    );
    let candidate = ExternalSubtitleCandidate {
        uri: "/sandbox/movie.en.srt".to_string(),
        display_name: "movie.en.srt".to_string(),
        language: "en".to_string(),
        format: SubtitleFormat::Srt,
        size_bytes: 42,
        match_score: 90,
    };
    assembler.push_discovery(&mut events, vec![candidate.clone()]);
    assembler.observe_cue(&mut events, Some(("Hello", 1.0, 2.0)));
    // Unchanged cue must not duplicate an event.
    assembler.observe_cue(&mut events, Some(("Hello", 1.0, 2.0)));
    assembler.observe_cue(&mut events, None);

    assert_eq!(events.len(), 5);
    assert_eq!(events[0], BridgeEvent::StateChanged);
    assert_eq!(
        events[1],
        BridgeEvent::Osd {
            kind: "volume".to_string(),
            text: "Volume 50%".to_string(),
            message_key: None,
            message_args: Vec::new(),
        }
    );
    assert_eq!(
        events[2],
        BridgeEvent::SubtitlesDiscovered {
            candidates: vec![candidate]
        }
    );
    assert_eq!(
        events[3],
        BridgeEvent::SubtitleCueChanged {
            text: Some("Hello".to_string()),
            start_secs: Some(1.0),
            end_secs: Some(2.0)
        }
    );
    assert_eq!(
        events[4],
        BridgeEvent::SubtitleCueChanged {
            text: None,
            start_secs: None,
            end_secs: None
        }
    );

    let envelope = BridgeEventsResponse::new(events);
    let value = serde_json::to_value(&envelope).unwrap();
    assert_eq!(value["events"][1]["event"], "osd");
    assert_eq!(value["events"][2]["event"], "subtitles_discovered");
    assert_eq!(value["events"][2]["candidates"][0]["format"], "srt");
    assert_eq!(value["events"][3]["event"], "subtitle_cue_changed");
    assert_eq!(value["events"][4]["text"], serde_json::Value::Null);

    // Reset makes the next cue emit a fresh event even with identical text.
    assembler.reset();
    let mut after = Vec::new();
    assembler.observe_cue(&mut after, Some(("Next", 0.5, 1.0)));
    assert_eq!(after.len(), 1);
}
