use std::path::PathBuf;
use std::sync::Arc;

use crossbeam_channel::{Receiver, TryRecvError};
use lumina_backend_android::{
    ANDROID_API_VERSION, BridgeCapabilitiesResponse, CommandKind, ExoPlayerBackend,
    ExoPlayerCapabilities, ExoPlayerEvent, ExoPlayerEventKind, ExoPlayerOpKind, ExoPlayerState,
    SpeedRange, UiCapabilitiesJson, ViewportSize,
};
use lumina_core::backend::{MAX_SPEED, MIN_SPEED};
use lumina_core::{
    AudioChannelMix, AudioEqualizer, AudioNormalization, BackendFeature, Config, ControllerEvent,
    CoreError, DeinterlaceMode, EofReason, GaplessAudioMode, HwDecMode, LibraryDb, MediaSource,
    NetworkConfig, PlaybackBackend, PlaybackCommand, PlaybackController, PlaybackEvent,
    PlaybackStatus, ReplayGainMode, ScreenshotMode, SubtitleConfig, ToneMappingMode, TrackInfo,
    TrackType, VideoAdjustments, VideoCropMode, VideoTransform,
};

fn uri_source(name: &str) -> MediaSource {
    MediaSource::Uri(format!("file:///sandbox/{name}"))
}

fn prepared_event(generation: u64, duration_secs: f64) -> ExoPlayerEvent {
    ExoPlayerEvent::new(
        generation,
        None,
        ExoPlayerEventKind::Prepared {
            duration_secs,
            width: Some(1280),
            height: Some(720),
            has_video: true,
            has_audio: true,
            title: None,
        },
    )
}

fn host_event(generation: u64, kind: ExoPlayerEventKind) -> ExoPlayerEvent {
    ExoPlayerEvent::new(generation, None, kind)
}

fn controller(backend: &Arc<ExoPlayerBackend>) -> PlaybackController {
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
    let backend = ExoPlayerBackend::new();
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
        ExoPlayerOpKind::Load {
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
    assert!(matches!(ops[0].op, ExoPlayerOpKind::Stop));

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
    let backend = ExoPlayerBackend::new();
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
    // Once loaded, a late ExoPlayer "prepared" state must not override state.
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                ExoPlayerEventKind::State {
                    state: ExoPlayerState::Prepared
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
            ExoPlayerEventKind::State {
                state: ExoPlayerState::Prepared
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
    );
    // Old generation events are stale.
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                ExoPlayerEventKind::State {
                    state: ExoPlayerState::Playing
                }
            ))
            .is_empty()
    );
}

#[test]
fn stale_generation_events_are_dropped_without_mutation() {
    let backend = ExoPlayerBackend::new();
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
                ExoPlayerEventKind::State {
                    state: ExoPlayerState::Playing
                }
            ))
            .is_empty()
    );
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                ExoPlayerEventKind::Error {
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
    let backend = ExoPlayerBackend::new();
    let source = uri_source("My Movie.mkv");
    backend
        .send_command(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(12.5),
        })
        .unwrap();
    backend.drain_ops();

    let events = backend.handle_host_event(ExoPlayerEvent::new(
        1,
        None,
        ExoPlayerEventKind::Prepared {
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
        ExoPlayerOpKind::Seek {
            position_secs: 12.5
        }
    );
    // Pending start seek is only applied once.
    let _ = backend.handle_host_event(prepared_event(1, 95.0));
    assert!(backend.drain_ops().is_empty());

    // Explicit title wins; non-finite duration is sanitized; start seek is
    // clamped to the prepared duration.
    let backend = ExoPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: Some(200.0),
        })
        .unwrap();
    backend.drain_ops();
    let events = backend.handle_host_event(ExoPlayerEvent::new(
        1,
        Some(9),
        ExoPlayerEventKind::Prepared {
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
        ExoPlayerOpKind::Seek {
            position_secs: 200.0
        }
    );
}

#[test]
fn controller_pending_marker_orders_load_started_before_media_loaded() {
    let backend = Arc::new(ExoPlayerBackend::new());
    let mut controller = controller(&backend);
    let rx = backend.subscribe_events();
    let source = uri_source("clip.mp4");
    let _ = controller.open_source(source);
    assert_eq!(controller.snapshot().status, PlaybackStatus::Loading);
    let ops = backend.drain_ops();
    let load_op = ops
        .iter()
        .find(|op| matches!(op.op, ExoPlayerOpKind::Load { .. }))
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
    assert!(matches!(stop_op.op, ExoPlayerOpKind::Stop));
    assert!(stop_op.generation > generation);
}

#[test]
fn host_position_buffering_eof_error_warning_and_tracks_mapping() {
    let backend = ExoPlayerBackend::new();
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
            ExoPlayerEventKind::State {
                state: ExoPlayerState::Initialized
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            ExoPlayerEventKind::State {
                state: ExoPlayerState::Playing
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Playing)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            ExoPlayerEventKind::State {
                state: ExoPlayerState::Paused
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Paused)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            ExoPlayerEventKind::State {
                state: ExoPlayerState::Stopped
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Stopped)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            ExoPlayerEventKind::State {
                state: ExoPlayerState::Idle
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
                ExoPlayerEventKind::State {
                    state: ExoPlayerState::Prepared
                }
            ))
            .is_empty()
    );

    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            ExoPlayerEventKind::Position {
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
            ExoPlayerEventKind::Position {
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
            ExoPlayerEventKind::Position {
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
            ExoPlayerEventKind::Buffering {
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
            ExoPlayerEventKind::Buffering {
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
            ExoPlayerEventKind::Warning {
                message: "slow network".to_string(),
            }
        )),
        vec![PlaybackEvent::Warning("android: slow network".to_string())]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            ExoPlayerEventKind::Warning {
                message: "android: already prefixed".to_string(),
            }
        )),
        vec![PlaybackEvent::Warning(
            "android: already prefixed".to_string()
        )]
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
            ExoPlayerEventKind::Tracks {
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
        backend.handle_host_event(host_event(1, ExoPlayerEventKind::Completed)),
        vec![PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        }]
    );
    // After EOF, ExoPlayer state callbacks must not override core state.
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                ExoPlayerEventKind::State {
                    state: ExoPlayerState::Playing
                }
            ))
            .is_empty()
    );
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                ExoPlayerEventKind::State {
                    state: ExoPlayerState::Stopped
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
            ExoPlayerEventKind::Error {
                message: "decode failed".to_string(),
                code: Some("5400102".to_string()),
            }
        )),
        vec![
            PlaybackEvent::Error("android: decode failed".to_string()),
            PlaybackEvent::StateChanged(PlaybackStatus::Stopped),
        ]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            2,
            ExoPlayerEventKind::Error {
                message: "android: already".to_string(),
                code: None,
            }
        )),
        vec![
            PlaybackEvent::Error("android: already".to_string()),
            PlaybackEvent::StateChanged(PlaybackStatus::Stopped),
        ]
    );
}

#[test]
fn command_translation_volume_speed_mute_and_toggle_clamping() {
    let backend = ExoPlayerBackend::new();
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
            ExoPlayerOpKind::Play,
            ExoPlayerOpKind::Pause,
            ExoPlayerOpKind::Play,
            ExoPlayerOpKind::Pause,
            ExoPlayerOpKind::SetMute { muted: true },
            ExoPlayerOpKind::SetSpeed { speed: MAX_SPEED },
            ExoPlayerOpKind::SetSpeed { speed: MIN_SPEED },
            ExoPlayerOpKind::SetVolume {
                volume_percent: 100.0
            },
            ExoPlayerOpKind::SetVolume {
                volume_percent: 100.0
            },
            ExoPlayerOpKind::SetVolume {
                volume_percent: 0.0
            },
            ExoPlayerOpKind::SetVolume {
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
    assert!(warnings[0].starts_with("android: "));
    assert!(warnings[0].contains("100%"));
}

#[test]
fn seek_and_relative_seek_are_clamped_and_viewport_is_snapshot_only() {
    let backend = ExoPlayerBackend::new();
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
        ExoPlayerEventKind::Position {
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
        ExoPlayerEventKind::Position {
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
            ExoPlayerOpKind::Seek { position_secs } => position_secs,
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
    let backend = ExoPlayerBackend::new();
    let rx = backend.subscribe_events();
    let degraded = vec![
        PlaybackCommand::SetSecondarySubtitleTrack(Some(2)),
        PlaybackCommand::SetSubtitleDelay(0.5),
        PlaybackCommand::SetSubtitleVisibility(false),
        PlaybackCommand::SeekSubtitle(1),
        PlaybackCommand::SetSubtitleCodepage("utf-8".to_string()),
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
                assert!(message.starts_with("android: "), "message: {message}");
                assert!(message.contains("not supported on Android ExoPlayer"));
            }
            other => panic!("expected warning, got {other:?}"),
        }
    }
    assert!(backend.drain_ops().is_empty());

    // Repeating degraded kinds does not spam additional warnings.
    backend
        .send_command(PlaybackCommand::SetSubtitleDelay(0.1))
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
            assert!(message.starts_with("android: "));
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
            "android: not supported on Android ExoPlayer yet".to_string()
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
    let backend = ExoPlayerBackend::new();
    let rx = backend.subscribe_events();
    let cases = vec![(PlaybackCommand::SeekChapter(0), "chapter seek")];
    for (command, needle) in cases {
        match backend.send_command(command) {
            Err(CoreError::Backend(message)) => {
                assert!(message.starts_with("android: "), "message: {message}");
                assert!(
                    message.contains("unsupported on Android ExoPlayer"),
                    "message: {message}"
                );
                assert!(message.contains(needle), "message: {message}");
            }
            other => panic!("expected backend error, got {other:?}"),
        }
    }
    assert!(backend.drain_ops().is_empty());
    assert!(drain(&rx).is_empty());
}

#[test]
fn track_selection_commands_enqueue_ops() {
    let backend = ExoPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();

    backend
        .send_command(PlaybackCommand::SetAudioTrack(Some(1001)))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSubtitleTrack(Some(2002)))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSubtitleTrack(None))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetAudioTrack(None))
        .unwrap();
    let ops = backend.drain_ops();
    assert_eq!(
        ops.iter().map(|op| op.op.clone()).collect::<Vec<_>>(),
        vec![
            ExoPlayerOpKind::SetAudioTrack {
                track_id: Some(1001)
            },
            ExoPlayerOpKind::SetSubtitleTrack {
                track_id: Some(2002)
            },
            ExoPlayerOpKind::SetSubtitleTrack { track_id: None },
            ExoPlayerOpKind::SetAudioTrack { track_id: None },
        ]
    );
    assert!(ops.iter().all(|op| op.generation == 1));
    let seqs: Vec<u64> = ops.iter().map(|op| op.seq).collect();
    assert_eq!(seqs, vec![2, 3, 4, 5]);

    // A failed track-selection op degrades to a Warning (non-load op).
    backend
        .send_command(PlaybackCommand::SetSubtitleTrack(Some(99)))
        .unwrap();
    let op = backend.next_op().unwrap();
    assert_eq!(
        backend.handle_host_event(ExoPlayerEvent::new(
            op.generation,
            Some(op.seq),
            ExoPlayerEventKind::CommandResult {
                ok: false,
                error: Some("android: unknown subtitle track".to_string()),
            }
        )),
        vec![PlaybackEvent::Warning(
            "android: unknown subtitle track".to_string()
        )]
    );
}

#[test]
fn external_subtitle_and_style_commands_enqueue_host_ops() {
    let backend = ExoPlayerBackend::new();
    let rx = backend.subscribe_events();
    backend
        .send_command(PlaybackCommand::AddExternalSubtitle(PathBuf::from(
            "/sandbox/movie.en.srt",
        )))
        .unwrap();
    let style = SubtitleConfig {
        scale: 1.5,
        pos: 85,
        bold: true,
        bg_opacity: 0.5,
        ..SubtitleConfig::default()
    };
    backend
        .send_command(PlaybackCommand::UpdateSubtitleStyle(style))
        .unwrap();
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 2);
    match &ops[0].op {
        ExoPlayerOpKind::AddExternalSubtitle { path } => {
            assert_eq!(path, "/sandbox/movie.en.srt")
        }
        other => panic!("expected add_external_subtitle, got {other:?}"),
    }
    match &ops[1].op {
        ExoPlayerOpKind::UpdateSubtitleStyle { style } => {
            assert!((style.scale - 1.5).abs() < 1e-6);
            assert_eq!(style.pos, 85);
            assert!(style.bold);
            assert!((style.bg_opacity - 0.5).abs() < 1e-6);
        }
        other => panic!("expected update_subtitle_style, got {other:?}"),
    }
    assert!(drain(&rx).is_empty());

    assert!(matches!(
        backend.send_command(PlaybackCommand::AddExternalSubtitle(PathBuf::new())),
        Err(CoreError::Backend(message)) if message.contains("must not be empty")
    ));
}

#[test]
fn capability_flags_and_hwdec_modes_match_p1_contract() {
    let caps = ExoPlayerBackend::capabilities();
    assert_eq!(caps.api_version, ANDROID_API_VERSION);
    assert_eq!(caps.api_version, 35);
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
            CommandKind::SetAudioTrack,
            CommandKind::SetSubtitleTrack,
            CommandKind::ResizeViewport,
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
    assert!(!caps.supports_fd);
    assert!(caps.supports_surface);
    assert!(caps.supports_track_select);
    assert!(caps.supports_external_subtitle);
    assert!(caps.supports_subtitle_style);
    assert!(!caps.supports_screenshot);
    assert!(!caps.supports_ab_loop);

    let backend = ExoPlayerBackend::new();
    assert!(backend.sequences_events());
    assert_eq!(
        backend.hwdec_capabilities().modes,
        vec![HwDecMode::AutoSafe, HwDecMode::Off]
    );
    assert_eq!(ExoPlayerBackend::default().current_generation(), 0);
}

#[test]
fn shared_playback_capabilities_project_android_p1_contract() {
    let backend = ExoPlayerBackend::new();
    let caps = PlaybackBackend::capabilities(&backend);
    assert_eq!(
        caps.features,
        vec![
            BackendFeature::NetworkUriSource,
            BackendFeature::LocalPathSource,
            BackendFeature::AudioTrackSelection,
            BackendFeature::SubtitleTrackSelection,
            BackendFeature::ExternalSubtitles,
            BackendFeature::SubtitleStyle,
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

    for absent in BackendFeature::ALL {
        if !matches!(
            absent,
            BackendFeature::NetworkUriSource
                | BackendFeature::LocalPathSource
                | BackendFeature::AudioTrackSelection
                | BackendFeature::SubtitleTrackSelection
                | BackendFeature::ExternalSubtitles
                | BackendFeature::SubtitleStyle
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
        source: MediaSource::Uri("content://com.example.documents/a.mp4".to_string()),
        start_position_secs: None,
    }));
    assert!(caps.supports_command(&PlaybackCommand::Load {
        source: MediaSource::Uri("https://example.com/live.m3u8".to_string()),
        start_position_secs: None,
    }));
    assert!(!caps.supports_command(&PlaybackCommand::Load {
        source: MediaSource::FileDescriptor {
            fd: 7,
            display_name: "a.mp4".to_string(),
        },
        start_position_secs: None,
    }));
    assert!(caps.supports_command(&PlaybackCommand::SetAudioTrack(Some(1))));
    assert!(caps.supports_command(&PlaybackCommand::SetSubtitleTrack(None)));
    assert!(caps.supports_command(&PlaybackCommand::SetVolume(100.0)));
    assert!(!caps.supports_command(&PlaybackCommand::SetVolume(120.0)));
    assert!(caps.supports_command(&PlaybackCommand::SetSpeed(1.5)));
    assert!(!caps.supports_command(&PlaybackCommand::TakeScreenshot {
        path: PathBuf::from("/sandbox/shot.png"),
        mode: ScreenshotMode::Video,
    }));

    // A controller constructed with the Android backend sees the shared
    // projection instead of the full desktop fallback, so track selection and
    // content:///https loads reach the host op queue.
    let shared_backend = Arc::new(ExoPlayerBackend::new());
    let shared_rx = shared_backend.subscribe_events();
    let mut shared_controller = controller(&shared_backend);
    assert_eq!(shared_controller.capabilities(), &caps);
    assert_eq!(shared_controller.snapshot().capabilities, caps);
    let events = shared_controller.open_url("https://example.com/clip.mp4", false);
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::StateChanged | ControllerEvent::PlaylistChanged
    )));
    let ops = shared_backend.drain_ops();
    assert!(ops.iter().any(|op| matches!(
        &op.op,
        ExoPlayerOpKind::Load {
            source: MediaSource::Uri(uri),
            ..
        } if uri == "https://example.com/clip.mp4"
    )));
    let generation = ops[0].generation;
    for event in shared_rx.try_iter() {
        let _ = shared_controller.handle_backend_event(event);
    }
    for event in shared_backend.handle_host_event(prepared_event(generation, 30.0)) {
        let _ = shared_controller.handle_backend_event(event);
    }
    shared_controller.set_audio_track(Some(1001));
    shared_controller.set_subtitle_track(Some(2002));
    let track_ops = shared_backend.drain_ops();
    assert!(track_ops.iter().any(|op| matches!(
        op.op,
        ExoPlayerOpKind::SetAudioTrack {
            track_id: Some(1001)
        }
    )));
    assert!(track_ops.iter().any(|op| matches!(
        op.op,
        ExoPlayerOpKind::SetSubtitleTrack {
            track_id: Some(2002)
        }
    )));
}

#[test]
fn shared_playback_capabilities_track_platform_flags() {
    let mut platform = ExoPlayerCapabilities::android_v1();
    platform.supports_fd = true;
    assert_eq!(
        platform.shared_playback_capabilities().features,
        vec![
            BackendFeature::FileDescriptorSource,
            BackendFeature::NetworkUriSource,
            BackendFeature::LocalPathSource,
            BackendFeature::AudioTrackSelection,
            BackendFeature::SubtitleTrackSelection,
            BackendFeature::ExternalSubtitles,
            BackendFeature::SubtitleStyle,
        ]
    );

    platform.supports_network = false;
    platform.supports_track_select = false;
    platform.supports_external_subtitle = true;
    platform.supports_subtitle_style = true;
    platform.supports_ab_loop = true;
    platform.supports_screenshot = true;
    platform.volume_max_percent = 150;
    let shared = platform.shared_playback_capabilities();
    assert_eq!(
        shared.features,
        vec![
            BackendFeature::FileDescriptorSource,
            BackendFeature::LocalPathSource,
            BackendFeature::ExternalSubtitles,
            BackendFeature::SubtitleStyle,
            BackendFeature::AbLoop,
            BackendFeature::Screenshot,
        ]
    );
    platform.supports_external_subtitle = false;
    platform.supports_subtitle_style = false;
    assert_eq!(
        platform.shared_playback_capabilities().features,
        vec![
            BackendFeature::FileDescriptorSource,
            BackendFeature::LocalPathSource,
            BackendFeature::AbLoop,
            BackendFeature::Screenshot,
        ]
    );
    assert_eq!(shared.volume_max, 150.0);
    assert_eq!(shared.revision, 0);
}

#[test]
fn android_capabilities_wire_json_shape() {
    let value = serde_json::to_value(ExoPlayerBackend::capabilities()).unwrap();
    assert_eq!(
        value,
        serde_json::json!({
            "api_version": 35,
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
                "set_audio_track",
                "set_subtitle_track",
                "resize_viewport"
            ],
            "hwdec_modes": ["auto-safe", "off"],
            "speed_range": {"min": MIN_SPEED, "max": MAX_SPEED},
            "volume_max_percent": 100,
            "supports_network": true,
            "supports_fd": false,
            "supports_surface": true,
            "supports_track_select": true,
            "supports_external_subtitle": true,
            "supports_subtitle_style": true,
            "supports_screenshot": false,
            "supports_ab_loop": false
        })
    );
}

#[test]
fn shutdown_queues_release_closes_event_stream_and_is_idempotent() {
    let backend = ExoPlayerBackend::new();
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
    assert!(matches!(ops[0].op, ExoPlayerOpKind::Release));
    assert!(ops[0].generation > generation_before);
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Disconnected)));
    assert!(drain(&rx).is_empty());

    match backend.send_command(PlaybackCommand::Play) {
        Err(CoreError::Backend(message)) => {
            assert!(message.starts_with("android: "));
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
    let backend = ExoPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    let load_op = backend.next_op().unwrap();
    assert!(matches!(load_op.op, ExoPlayerOpKind::Load { .. }));

    // Failed load is fatal -> Error, prefixed.
    assert_eq!(
        backend.handle_host_event(ExoPlayerEvent::new(
            1,
            Some(load_op.seq),
            ExoPlayerEventKind::CommandResult {
                ok: false,
                error: Some("data source rejected".to_string()),
            }
        )),
        vec![PlaybackEvent::Error(
            "android: data source rejected".to_string()
        )]
    );

    // Failed non-load op degrades to a Warning.
    backend
        .send_command(PlaybackCommand::SetSpeed(1.5))
        .unwrap();
    let speed_op = backend.next_op().unwrap();
    assert_eq!(
        backend.handle_host_event(ExoPlayerEvent::new(
            1,
            Some(speed_op.seq),
            ExoPlayerEventKind::CommandResult {
                ok: false,
                error: Some("speed unsupported".to_string()),
            }
        )),
        vec![PlaybackEvent::Warning(
            "android: speed unsupported".to_string()
        )]
    );

    // Successful command result clears the op silently.
    backend.send_command(PlaybackCommand::Play).unwrap();
    let play_op = backend.next_op().unwrap();
    assert!(
        backend
            .handle_host_event(ExoPlayerEvent::new(
                1,
                Some(play_op.seq),
                ExoPlayerEventKind::CommandResult {
                    ok: true,
                    error: None,
                }
            ))
            .is_empty()
    );
}

#[test]
fn no_is_panics_on_non_finite_or_extreme_command_values() {
    let backend = ExoPlayerBackend::new();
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
            ExoPlayerOpKind::Seek { position_secs } => assert!(position_secs.is_finite()),
            ExoPlayerOpKind::SetVolume { volume_percent } => {
                assert!(volume_percent.is_finite())
            }
            ExoPlayerOpKind::SetSpeed { speed } => assert!(speed.is_finite()),
            ExoPlayerOpKind::Load {
                start_position_secs: Some(start),
                ..
            } => assert!(start.is_finite()),
            ExoPlayerOpKind::Load {
                start_position_secs: None,
                ..
            } => {}
            _ => {}
        }
    }
}

#[test]
fn t4_capabilities_response_preserves_platform_json_and_projects_shared_shapes() {
    let platform = ExoPlayerBackend::capabilities();
    let response = BridgeCapabilitiesResponse::from_exoplayer(platform.clone());
    let value = serde_json::to_value(&response).unwrap();

    // Existing platform JSON fields stay unchanged and reflect the real P1
    // support matrix.
    assert_eq!(value["api_version"], 35);
    assert_eq!(value["supports_network"], true);
    assert_eq!(value["supports_fd"], false);
    assert_eq!(value["supports_surface"], true);
    assert_eq!(value["supports_track_select"], true);
    assert_eq!(value["supports_external_subtitle"], true);
    assert_eq!(value["supports_subtitle_style"], true);
    assert_eq!(value["supports_screenshot"], false);
    assert_eq!(value["supports_ab_loop"], false);
    assert_eq!(
        value["supported_commands"],
        serde_json::json!([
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
            "set_audio_track",
            "set_subtitle_track",
            "resize_viewport"
        ])
    );

    // Shared playbackCapabilities matches the backend trait projection.
    let playback: lumina_core::PlaybackCapabilities =
        serde_json::from_value(value["playbackCapabilities"].clone()).unwrap();
    assert_eq!(
        playback,
        PlaybackBackend::capabilities(&ExoPlayerBackend::new())
    );
    assert_eq!(playback.features, response.playback_capabilities.features);
    assert_eq!(playback.volume_min, 0.0);
    assert_eq!(playback.volume_max, 100.0);
    assert_eq!(
        playback.speed_range,
        lumina_core::SpeedRange {
            min: MIN_SPEED,
            max: MAX_SPEED,
        }
    );
    assert_eq!(playback.revision, 0);
    assert_eq!(
        playback.hwdec.modes,
        vec![HwDecMode::AutoSafe, HwDecMode::Off]
    );

    // uiCapabilities uses the UiCapabilitySnapshot-compatible snake_case shape.
    assert_eq!(
        value["uiCapabilities"]["features"],
        serde_json::json!([
            "network_uri_source",
            "local_path_source",
            "audio_track_selection",
            "subtitle_track_selection",
            "external_subtitles",
            "subtitle_style"
        ])
    );
    assert_eq!(
        value["uiCapabilities"]["unknown_features"],
        serde_json::json!([])
    );
    assert_eq!(
        value["uiCapabilities"]["hwdec_modes"],
        serde_json::json!(["auto-safe", "off"])
    );
    assert_eq!(value["uiCapabilities"]["volume_min"], 0.0);
    assert_eq!(value["uiCapabilities"]["volume_max"], 100.0);
    assert_eq!(value["uiCapabilities"]["speed_min"], MIN_SPEED);
    assert_eq!(value["uiCapabilities"]["speed_max"], MAX_SPEED);
    assert_eq!(value["uiCapabilities"]["revision"], 0);

    // W0 P2/P3 parity projection uses Android camelCase nested keys and keeps
    // the three fixed owner-approved exemptions permanently unsupported.
    assert_eq!(
        value["parityCapabilities"]["features"],
        serde_json::json!([
            "subtitle_basic_styling",
            "library_scan",
            "library_resume",
            "history",
            "playlists",
            "favorites",
            "search",
            "themes",
            "locale"
        ])
    );
    assert_eq!(value["p2Capabilities"]["themesLocale"], true);
    assert_eq!(value["p2Capabilities"]["mediaSession"], false);
    assert_eq!(value["p2Capabilities"]["mediaLibrary"], true);
    assert_eq!(
        value["p2Capabilities"]["historyPlaylistsFavoritesSearch"],
        true
    );
    assert_eq!(value["p2Capabilities"]["keyboardPointerShortcuts"], false);
    assert_eq!(
        value["exemptions"]["glslShadersMpvFilters"]["supported"],
        false
    );
    assert_eq!(
        value["exemptions"]["glslShadersMpvFilters"]["reasonKey"],
        "mobile.exempt.glsl_shaders_mpv_filters"
    );
    assert_eq!(
        value["exemptions"]["ytdlpStreamResolution"]["supported"],
        false
    );
    assert_eq!(
        value["exemptions"]["ffmpegCliDependentFeatures"]["supported"],
        false
    );
    assert_eq!(
        value["exemptions"]["ffmpegCliDependentFeatures"]["reason"],
        "owner-approved mobile exemption: external ffmpeg CLI is unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction)"
    );
    let decisions = value["degradeDecisions"].as_array().unwrap();
    assert_eq!(decisions.len(), 18);
    let subtitle = decisions
        .iter()
        .find(|item| item["group"] == "subtitle_discovery_and_styling")
        .unwrap();
    assert_eq!(subtitle["supported"], false);
    assert_eq!(subtitle["action"], "disable");
    assert_eq!(subtitle["reasonKey"], "mobile.capability.unsupported");
    let shaders = decisions
        .iter()
        .find(|item| item["group"] == "glsl_shaders_mpv_filters")
        .unwrap();
    assert_eq!(shaders["supported"], false);
    assert_eq!(shaders["action"], "disable");
    assert_eq!(
        shaders["reasonKey"],
        "mobile.exempt.glsl_shaders_mpv_filters"
    );
    assert_eq!(shaders["exemption"], "glsl_shaders_mpv_filters");
}

#[test]
fn t4_ui_capabilities_unknown_features_are_preserved_and_bounds_sanitized() {
    let ui = UiCapabilitiesJson::from_parts(
        [
            "future_capability",
            "  ",
            "future_capability",
            "LOCAL_PATH_SOURCE",
            "another_future",
            "local_path_source",
        ],
        ["auto-safe", "auto", "off", "bogus"],
        f64::NAN,
        500.0,
        5.0,
        1.0,
        7,
    );
    assert_eq!(ui.features, vec!["local_path_source"]);
    assert_eq!(
        ui.unknown_features,
        vec!["another_future", "future_capability"]
    );
    assert_eq!(ui.hwdec_modes, vec!["auto-safe", "off"]);
    assert_eq!((ui.volume_min, ui.volume_max), (0.0, 150.0));
    assert_eq!((ui.speed_min, ui.speed_max), (MIN_SPEED, MAX_SPEED));
    assert_eq!(ui.revision, 7);

    let narrowed = UiCapabilitiesJson::from_parts(
        ["volume_boost", "network_uri_source"],
        ["videotoolbox"],
        120.0,
        50.0,
        0.5,
        2.0,
        3,
    );
    assert_eq!(
        narrowed.features,
        vec!["network_uri_source", "volume_boost"]
    );
    assert_eq!(narrowed.hwdec_modes, vec!["videotoolbox"]);
    assert_eq!((narrowed.volume_min, narrowed.volume_max), (120.0, 120.0));
    assert_eq!((narrowed.speed_min, narrowed.speed_max), (0.5, 2.0));
}

#[test]
fn t4_duplicate_and_unknown_sequence_results_are_safely_classified() {
    let backend = ExoPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    let load_op = backend.next_op().unwrap();
    backend.send_command(PlaybackCommand::Play).unwrap();
    let play_op = backend.next_op().unwrap();
    assert_eq!((load_op.seq, play_op.seq), (1, 2));

    // Complete the play op once; duplicates and unknown sequences do not panic
    // and never panic/mutate committed pending state.
    assert!(
        backend
            .handle_host_event(ExoPlayerEvent::new(
                load_op.generation,
                Some(play_op.seq),
                ExoPlayerEventKind::CommandResult {
                    ok: true,
                    error: None,
                },
            ))
            .is_empty()
    );
    assert!(
        backend
            .handle_host_event(ExoPlayerEvent::new(
                load_op.generation,
                Some(play_op.seq),
                ExoPlayerEventKind::CommandResult {
                    ok: true,
                    error: None,
                },
            ))
            .is_empty()
    );
    assert_eq!(
        backend.handle_host_event(ExoPlayerEvent::new(
            load_op.generation,
            Some(play_op.seq),
            ExoPlayerEventKind::CommandResult {
                ok: false,
                error: Some("duplicate failure".to_string()),
            },
        )),
        vec![PlaybackEvent::Warning(
            "android: duplicate failure".to_string()
        )]
    );
    assert!(
        backend
            .handle_host_event(ExoPlayerEvent::new(
                load_op.generation,
                Some(999),
                ExoPlayerEventKind::CommandResult {
                    ok: true,
                    error: None,
                },
            ))
            .is_empty()
    );
    assert_eq!(
        backend.handle_host_event(ExoPlayerEvent::new(
            load_op.generation,
            Some(999),
            ExoPlayerEventKind::CommandResult {
                ok: false,
                error: Some("unknown op".to_string()),
            },
        )),
        vec![PlaybackEvent::Warning("android: unknown op".to_string())]
    );

    // Closed/shutdown behavior: shutdown is idempotent, commands fail with a
    // prefixed error and late host events are dropped.
    backend.shutdown();
    assert_eq!(
        backend.drain_ops().len(),
        1,
        "shutdown should queue one release op"
    );
    backend.shutdown();
    assert!(backend.drain_ops().is_empty());
    assert!(
        backend
            .handle_host_event(ExoPlayerEvent::new(
                load_op.generation,
                Some(1),
                ExoPlayerEventKind::CommandResult {
                    ok: false,
                    error: Some("late".to_string()),
                },
            ))
            .is_empty()
    );
}
