use std::path::PathBuf;
use std::sync::Arc;

use crossbeam_channel::{Receiver, TryRecvError};
use lumina_backend_ios::{IosBackend, IosEvent, IosEventKind, IosOpKind, IosState, ViewportSize};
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

fn prepared_event(generation: u64, duration_secs: f64) -> IosEvent {
    IosEvent::new(
        generation,
        None,
        IosEventKind::Prepared {
            duration_secs,
            width: Some(1280),
            height: Some(720),
            has_video: true,
            has_audio: true,
            title: None,
            artist: None,
            album: None,
        },
    )
}

fn host_event(generation: u64, kind: IosEventKind) -> IosEvent {
    IosEvent::new(generation, None, kind)
}

fn controller(backend: &Arc<IosBackend>) -> PlaybackController {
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
    let backend = IosBackend::new();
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
        IosOpKind::Load {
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
    assert!(matches!(ops[0].op, IosOpKind::Stop));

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
fn load_accepts_local_path_and_url_but_rejects_file_descriptor() {
    let backend = IosBackend::new();
    let rx = backend.subscribe_events();

    backend
        .send_command(PlaybackCommand::Load {
            source: MediaSource::LocalPath(PathBuf::from("/sandbox/movie.mp4")),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    assert_eq!(drain(&rx).len(), 1);

    let error = backend
        .send_command(PlaybackCommand::Load {
            source: MediaSource::FileDescriptor {
                fd: 9,
                display_name: "clip.mp4".to_string(),
            },
            start_position_secs: None,
        })
        .unwrap_err();
    assert!(matches!(error, CoreError::Backend(_)));
    assert!(error.to_string().contains("file-descriptor"));
    // The rejected load did not mutate state or emit a marker.
    assert!(drain(&rx).is_empty());
    assert!(backend.drain_ops().is_empty());
    assert_eq!(backend.current_generation(), 1);

    backend
        .send_command(PlaybackCommand::Load {
            source: MediaSource::Uri("https://example.com/live.m3u8".to_string()),
            start_position_secs: None,
        })
        .unwrap();
    assert_eq!(backend.current_generation(), 2);
}

#[test]
fn load_resets_per_generation_event_translation_state() {
    let backend = IosBackend::new();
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
                IosEventKind::State {
                    state: IosState::Prepared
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
            IosEventKind::State {
                state: IosState::Prepared
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
    );
    // Old generation events are stale.
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                IosEventKind::State {
                    state: IosState::Playing
                }
            ))
            .is_empty()
    );
}

#[test]
fn stale_generation_events_are_dropped_without_mutation() {
    let backend = IosBackend::new();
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
                IosEventKind::State {
                    state: IosState::Playing
                }
            ))
            .is_empty()
    );
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                IosEventKind::Error {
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
    let backend = IosBackend::new();
    let source = uri_source("My Movie.mp4");
    backend
        .send_command(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(12.5),
        })
        .unwrap();
    backend.drain_ops();

    let events = backend.handle_host_event(IosEvent::new(
        1,
        None,
        IosEventKind::Prepared {
            duration_secs: 95.0,
            width: Some(1920),
            height: Some(1080),
            has_video: true,
            has_audio: true,
            title: None,
            artist: None,
            album: None,
        },
    ));
    assert_eq!(
        events,
        vec![PlaybackEvent::MediaLoaded(lumina_core::MediaMetadata {
            title: "My Movie.mp4".to_string(),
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
        IosOpKind::Seek {
            position_secs: 12.5
        }
    );
    // Pending start seek is only applied once.
    let _ = backend.handle_host_event(prepared_event(1, 95.0));
    assert!(backend.drain_ops().is_empty());

    // Explicit title wins; non-finite duration is sanitized; start seek is
    // clamped to the prepared duration.
    let backend = IosBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: Some(200.0),
        })
        .unwrap();
    backend.drain_ops();
    let events = backend.handle_host_event(IosEvent::new(
        1,
        Some(9),
        IosEventKind::Prepared {
            duration_secs: f64::NAN,
            width: None,
            height: None,
            has_video: false,
            has_audio: true,
            title: Some("Custom Title".to_string()),
            artist: None,
            album: None,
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
        IosOpKind::Seek {
            position_secs: 200.0
        }
    );
}

#[test]
fn controller_pending_marker_orders_load_started_before_media_loaded() {
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller(&backend);
    let rx = backend.subscribe_events();
    let source = uri_source("clip.mp4");
    let _ = controller.open_source(source);
    assert_eq!(controller.snapshot().status, PlaybackStatus::Loading);
    let ops = backend.drain_ops();
    let load_op = ops
        .iter()
        .find(|op| matches!(op.op, IosOpKind::Load { .. }))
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
    assert!(matches!(stop_op.op, IosOpKind::Stop));
    assert!(stop_op.generation > generation);
}

#[test]
fn host_position_buffering_eof_error_warning_tracks_and_chapters_mapping() {
    let backend = IosBackend::new();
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
            IosEventKind::State {
                state: IosState::Initialized
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::State {
                state: IosState::Playing
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Playing)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::State {
                state: IosState::Paused
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Paused)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::State {
                state: IosState::Stopped
            }
        )),
        vec![PlaybackEvent::StateChanged(PlaybackStatus::Stopped)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::State {
                state: IosState::Idle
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
                IosEventKind::State {
                    state: IosState::Prepared
                }
            ))
            .is_empty()
    );

    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::Position {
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
            IosEventKind::Position {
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
            IosEventKind::Position {
                position_secs: f64::NAN,
                duration_secs: f64::NAN,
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
            IosEventKind::Buffering {
                buffering: true,
                percent: Some(40),
            }
        )),
        vec![PlaybackEvent::BufferingChanged {
            buffering: true,
            percent: Some(40),
        }]
    );

    let audio = TrackInfo {
        id: 1,
        track_type: TrackType::Audio,
        title: Some("Japanese".to_string()),
        lang: Some("jpn".to_string()),
        codec: Some("aac".to_string()),
        selected: true,
        external: false,
        external_filename: None,
        default: true,
    };
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::Tracks {
                audio: vec![audio.clone()],
                subtitle: Vec::new(),
            }
        )),
        vec![PlaybackEvent::TracksUpdated {
            audio: vec![audio],
            subtitle: Vec::new(),
        }]
    );

    let chapters = vec![lumina_core::ChapterInfo {
        index: 0,
        title: "Intro".to_string(),
        start_secs: 0.0,
    }];
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::Chapters {
                chapters: chapters.clone(),
            }
        )),
        vec![PlaybackEvent::ChaptersUpdated(chapters)]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::CurrentChapter { index: Some(0) }
        )),
        vec![PlaybackEvent::CurrentChapterChanged(Some(0))]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::ScreenshotSaved {
                path: PathBuf::from("/sandbox/shot.png"),
            }
        )),
        vec![PlaybackEvent::ScreenshotSaved(PathBuf::from(
            "/sandbox/shot.png"
        ))]
    );
    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::ScreenshotFailed {
                message: "no video".to_string(),
            }
        )),
        vec![PlaybackEvent::ScreenshotFailed("ios: no video".to_string())]
    );

    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::Warning {
                message: "slow decode".to_string(),
            }
        )),
        vec![PlaybackEvent::Warning("ios: slow decode".to_string())]
    );

    assert_eq!(
        backend.handle_host_event(host_event(
            1,
            IosEventKind::Error {
                message: "decode failed".to_string(),
                code: Some("AVError".to_string()),
            }
        )),
        vec![
            PlaybackEvent::Error("ios: decode failed".to_string()),
            PlaybackEvent::StateChanged(PlaybackStatus::Stopped),
        ]
    );

    // Once EOF is observed, late state events are ignored.
    assert_eq!(
        backend.handle_host_event(host_event(1, IosEventKind::Completed)),
        vec![PlaybackEvent::EndOfFile {
            reason: EofReason::Eof
        }]
    );
    assert!(
        backend
            .handle_host_event(host_event(
                1,
                IosEventKind::State {
                    state: IosState::Playing
                }
            ))
            .is_empty()
    );
}

#[test]
fn command_result_maps_pending_seq_to_error_or_warning() {
    let backend = IosBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    let load_op = backend.drain_ops().pop().unwrap();
    // Load failure before prepared is an error.
    assert_eq!(
        backend.handle_host_event(IosEvent::new(
            1,
            Some(load_op.seq),
            IosEventKind::CommandResult {
                ok: false,
                error: Some("asset unreadable".to_string()),
            }
        )),
        vec![PlaybackEvent::Error("ios: asset unreadable".to_string())]
    );
    // Successful command result emits nothing.
    assert!(
        backend
            .handle_host_event(IosEvent::new(
                1,
                Some(load_op.seq),
                IosEventKind::CommandResult {
                    ok: true,
                    error: None,
                }
            ))
            .is_empty()
    );

    // A failed non-load op after prepared becomes a warning with its label.
    let prepared = backend.handle_host_event(prepared_event(1, 60.0));
    assert!(matches!(
        prepared.as_slice(),
        [PlaybackEvent::MediaLoaded(_)]
    ));
    backend.send_command(PlaybackCommand::Play).unwrap();
    let play_op = backend.drain_ops().pop().unwrap();
    assert_eq!(
        backend.handle_host_event(IosEvent::new(
            1,
            Some(play_op.seq),
            IosEventKind::CommandResult {
                ok: false,
                error: None,
            }
        )),
        vec![PlaybackEvent::Warning(
            "ios: AVFoundation play command failed".to_string()
        )]
    );

    // Unsequenced failure uses loaded state to choose warning vs error.
    assert_eq!(
        backend.handle_host_event(IosEvent::new(
            1,
            None,
            IosEventKind::CommandResult {
                ok: false,
                error: None,
            }
        )),
        vec![PlaybackEvent::Warning(
            "ios: AVFoundation command failed".to_string()
        )]
    );
}

#[test]
fn transport_ops_and_state_updates() {
    let backend = IosBackend::new();
    let rx = backend.subscribe_events();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    let _ = backend.handle_host_event(prepared_event(1, 100.0));

    backend.send_command(PlaybackCommand::TogglePause).unwrap();
    backend.send_command(PlaybackCommand::TogglePause).unwrap();
    backend
        .send_command(PlaybackCommand::SeekAbsolute(120.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SeekRelative(-20.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetMute(true))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSpeed(9.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::ResizeViewport {
            width: 1179,
            height: 2556,
        })
        .unwrap();
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 7);
    assert!(matches!(ops[0].op, IosOpKind::Pause));
    assert!(matches!(ops[1].op, IosOpKind::Play));
    assert_eq!(
        ops[2].op,
        IosOpKind::Seek {
            position_secs: 100.0
        }
    );
    assert_eq!(
        ops[3].op,
        IosOpKind::Seek {
            position_secs: 80.0
        }
    );
    assert!(matches!(ops[4].op, IosOpKind::SetMute { muted: true }));
    assert_eq!(ops[5].op, IosOpKind::SetSpeed { speed: 4.0 });
    assert_eq!(
        ops[6].op,
        IosOpKind::SetViewport {
            width: 1179,
            height: 2556
        }
    );
    assert_eq!(
        backend.viewport(),
        ViewportSize {
            width: 1179,
            height: 2556
        }
    );
    assert_eq!(backend.viewport_size(), (1179, 2556));

    // Volume clamps to 100% with one warning per clamp kind.
    backend
        .send_command(PlaybackCommand::SetVolume(150.0))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetVolume(120.0))
        .unwrap();
    let ops = backend.drain_ops();
    assert_eq!(
        ops[0].op,
        IosOpKind::SetVolume {
            volume_percent: 100.0
        }
    );
    assert_eq!(
        ops[1].op,
        IosOpKind::SetVolume {
            volume_percent: 100.0
        }
    );
    let warnings: Vec<PlaybackEvent> = rx
        .try_iter()
        .filter(|event| matches!(event, PlaybackEvent::Warning(_)))
        .collect();
    assert_eq!(warnings.len(), 1);
    assert!(matches!(
        warnings[0],
        PlaybackEvent::Warning(ref message) if message.contains("clamped to 100%")
    ));

    // Non-finite volume maps to the ceiling, sub-zero clamps to zero.
    backend
        .send_command(PlaybackCommand::SetVolume(f64::NAN))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetVolume(-5.0))
        .unwrap();
    let ops = backend.drain_ops();
    assert_eq!(
        ops[0].op,
        IosOpKind::SetVolume {
            volume_percent: 100.0
        }
    );
    assert_eq!(
        ops[1].op,
        IosOpKind::SetVolume {
            volume_percent: 0.0
        }
    );
}

#[test]
fn supported_feature_ops_are_enqueued_and_sanitized() {
    let backend = IosBackend::new();
    backend
        .send_command(PlaybackCommand::SetAbLoop {
            a: Some(-1.0),
            b: Some(f64::INFINITY),
        })
        .unwrap();

    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert_eq!(
        ops[0].op,
        IosOpKind::SetAbLoop {
            a: Some(0.0),
            b: None
        }
    );
}

#[test]
fn hwdec_accepts_auto_safe_and_videotoolbox_and_warns_once_for_others() {
    let backend = IosBackend::new();
    let rx = backend.subscribe_events();

    backend
        .send_command(PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetHwDecMode(HwDecMode::VideoToolbox))
        .unwrap();
    assert!(drain(&rx).is_empty());
    assert!(backend.drain_ops().is_empty());

    for mode in [
        HwDecMode::VaApi,
        HwDecMode::NvDec,
        HwDecMode::Vulkan,
        HwDecMode::Off,
        HwDecMode::VaApi,
    ] {
        backend
            .send_command(PlaybackCommand::SetHwDecMode(mode))
            .unwrap();
    }
    let warnings = drain(&rx);
    assert_eq!(warnings.len(), 1);
    assert!(matches!(
        warnings[0],
        PlaybackEvent::Warning(ref message) if message.contains("hardware decoding mode")
    ));
    assert_eq!(
        backend.hwdec_capabilities().modes,
        vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox]
    );
}

#[test]
fn track_selection_enqueues_selection_ops_and_rejects_secondary_subtitles() {
    let backend = IosBackend::new();
    let rx = backend.subscribe_events();
    backend
        .send_command(PlaybackCommand::SetAudioTrack(Some(1)))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSubtitleTrack(Some(2)))
        .unwrap();
    backend
        .send_command(PlaybackCommand::SetSubtitleTrack(None))
        .unwrap();
    assert!(drain(&rx).is_empty());

    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 3);
    assert!(matches!(
        ops[0].op,
        IosOpKind::SetAudioTrack { track_id: Some(1) }
    ));
    assert!(matches!(
        ops[1].op,
        IosOpKind::SetSubtitleTrack { track_id: Some(2) }
    ));
    assert!(matches!(
        ops[2].op,
        IosOpKind::SetSubtitleTrack { track_id: None }
    ));

    let error = backend
        .send_command(PlaybackCommand::SetSecondarySubtitleTrack(Some(3)))
        .unwrap_err();
    assert!(matches!(error, CoreError::Backend(_)));
    assert!(error.to_string().contains("ios: unsupported"));
    assert!(backend.drain_ops().is_empty());
}

#[test]
fn shared_playback_capabilities_match_ios_v1_contract() {
    let backend = IosBackend::new();
    let caps = PlaybackBackend::capabilities(&backend);
    assert_eq!(
        caps.features,
        BackendFeature::ALL
            .into_iter()
            .filter(|feature| matches!(
                feature,
                BackendFeature::NetworkUriSource
                    | BackendFeature::LocalPathSource
                    | BackendFeature::AudioTrackSelection
                    | BackendFeature::SubtitleTrackSelection
                    | BackendFeature::ExternalSubtitles
                    | BackendFeature::SubtitleStyle
                    | BackendFeature::AbLoop
            ))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        caps.hwdec.modes,
        vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox]
    );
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
    assert_eq!(backend.hwdec_capabilities(), caps.hwdec);
    assert_ne!(
        caps,
        lumina_core::PlaybackCapabilities::desktop_full(caps.hwdec.clone())
    );

    // Volume boost, fd sources and every desktop-only feature stay absent.
    for absent in BackendFeature::ALL {
        if matches!(
            absent,
            BackendFeature::NetworkUriSource
                | BackendFeature::LocalPathSource
                | BackendFeature::AudioTrackSelection
                | BackendFeature::SubtitleTrackSelection
                | BackendFeature::ExternalSubtitles
                | BackendFeature::SubtitleStyle
                | BackendFeature::AbLoop
        ) {
            continue;
        }
        assert!(!caps.supports(absent), "{absent} must be absent");
    }
    assert!(caps.supports_command(&PlaybackCommand::Load {
        source: MediaSource::LocalPath(PathBuf::from("/sandbox/a.mp4")),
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
    assert!(caps.supports_command(&PlaybackCommand::SetVolume(100.0)));
    assert!(!caps.supports_command(&PlaybackCommand::SetVolume(120.0)));
    assert!(caps.supports_command(&PlaybackCommand::SetSpeed(4.0)));
    assert!(!caps.supports_command(&PlaybackCommand::SetSpeed(6.0)));
    assert!(caps.supports_command(&PlaybackCommand::SetAudioTrack(Some(1))));
    assert!(caps.supports_command(&PlaybackCommand::SetSubtitleTrack(Some(2))));
    assert!(!caps.supports_command(&PlaybackCommand::SetSecondarySubtitleTrack(Some(3))));
    assert!(!caps.supports_command(&PlaybackCommand::SeekChapter(0)));
    assert!(!caps.supports_command(&PlaybackCommand::TakeScreenshot {
        path: PathBuf::from("/sandbox/shot.png"),
        mode: ScreenshotMode::Video,
    }));
    assert!(
        caps.supports_command(&PlaybackCommand::AddExternalSubtitle(PathBuf::from(
            "/sandbox/subs.srt"
        )))
    );
    assert!(caps.supports_command(&PlaybackCommand::UpdateSubtitleStyle(
        SubtitleConfig::default()
    )));
    assert!(!caps.supports_command(&PlaybackCommand::SetVideoTransform(
        VideoTransform::default()
    )));
    assert!(
        !caps.supports_command(&PlaybackCommand::SetVideoAdjustments(
            VideoAdjustments::default()
        ))
    );
    assert!(caps.supports_command(&PlaybackCommand::SetAbLoop {
        a: Some(1.0),
        b: None,
    }));

    // A controller constructed with the iOS backend sees the same projection.
    let shared_backend = Arc::new(IosBackend::new());
    let controller = controller(&shared_backend);
    assert_eq!(controller.capabilities(), &caps);
    assert_eq!(controller.snapshot().capabilities, caps);
}

#[test]
fn track_selection_flow_updates_tracks_and_selection_from_host_events() {
    let backend = Arc::new(IosBackend::new());
    let rx = backend.subscribe_events();
    let mut controller = controller(&backend);
    let events = controller.open_source(uri_source("movie.mkv"));
    assert!(!events.is_empty());
    let ops = backend.drain_ops();
    let load = ops
        .iter()
        .find(|op| matches!(op.op, IosOpKind::Load { .. }))
        .expect("load op");
    for event in rx.try_iter() {
        let _ = controller.handle_backend_event(event);
    }
    for event in backend.handle_host_event(prepared_event(load.generation, 120.0)) {
        let _ = controller.handle_backend_event(event);
    }
    let audio = TrackInfo {
        id: 1,
        track_type: TrackType::Audio,
        title: Some("English".to_string()),
        lang: Some("en".to_string()),
        codec: None,
        selected: true,
        external: false,
        external_filename: None,
        default: true,
    };
    let subtitle = TrackInfo {
        id: 1,
        track_type: TrackType::Subtitle,
        title: Some("English".to_string()),
        lang: Some("en".to_string()),
        codec: None,
        selected: false,
        external: false,
        external_filename: None,
        default: false,
    };
    for event in backend.handle_host_event(host_event(
        load.generation,
        IosEventKind::Tracks {
            audio: vec![audio.clone()],
            subtitle: vec![subtitle.clone()],
        },
    )) {
        let _ = controller.handle_backend_event(event);
    }
    let snapshot = controller.snapshot();
    assert_eq!(snapshot.audio_tracks, vec![audio]);
    assert_eq!(snapshot.subtitle_tracks, vec![subtitle]);

    let _ = controller.set_audio_track(Some(1));
    let _ = controller.set_subtitle_track(Some(1));
    let ops = backend.drain_ops();
    assert!(
        ops.iter()
            .any(|op| matches!(op.op, IosOpKind::SetAudioTrack { track_id: Some(1) }))
    );
    assert!(
        ops.iter()
            .any(|op| matches!(op.op, IosOpKind::SetSubtitleTrack { track_id: Some(1) }))
    );
    let _ = controller.set_subtitle_track(None);
    let ops = backend.drain_ops();
    assert!(
        ops.iter()
            .any(|op| matches!(op.op, IosOpKind::SetSubtitleTrack { track_id: None }))
    );
}

#[test]
fn cosmetic_and_config_commands_degrade_noop_with_single_warning_per_kind() {
    let backend = IosBackend::new();
    let rx = backend.subscribe_events();

    let unsupported = vec![
        PlaybackCommand::SeekChapter(2),
        PlaybackCommand::TakeScreenshot {
            path: PathBuf::from("/sandbox/shot.png"),
            mode: ScreenshotMode::Video,
        },
        PlaybackCommand::SetVideoTransform(VideoTransform::default()),
        PlaybackCommand::SetVideoAdjustments(VideoAdjustments::default()),
        PlaybackCommand::SetSubtitleDelay(0.5),
        PlaybackCommand::SetSubtitleVisibility(false),
        PlaybackCommand::SeekSubtitle(1),
        PlaybackCommand::SetSubtitleCodepage("utf-8".to_string()),
        PlaybackCommand::FrameStepForward,
        PlaybackCommand::FrameStepBackward,
        PlaybackCommand::SetVideoCrop(VideoCropMode::Off),
        PlaybackCommand::SetDeinterlace(DeinterlaceMode::Auto),
        PlaybackCommand::SetToneMapping(ToneMappingMode::Auto),
        PlaybackCommand::SetDeband(true),
        PlaybackCommand::SetInterpolation(true),
        PlaybackCommand::SetGlslShaders(Vec::new()),
        PlaybackCommand::SetAudioDelay(0.25),
        PlaybackCommand::SetAudioEqualizer(AudioEqualizer::default()),
        PlaybackCommand::SetAudioDevice("speaker".to_string()),
        PlaybackCommand::RefreshAudioDevices,
        PlaybackCommand::SetAudioNormalization(AudioNormalization::Off),
        PlaybackCommand::UpdateNetworkConfig(NetworkConfig::default()),
        PlaybackCommand::SetPreferredLanguages {
            audio: "en".to_string(),
            subtitle: "en".to_string(),
        },
        PlaybackCommand::SetReplayGain {
            mode: ReplayGainMode::Off,
            preamp_db: 0.0,
        },
        PlaybackCommand::SetGaplessAudio(GaplessAudioMode::Off),
        PlaybackCommand::SetAudioChannelMix(AudioChannelMix::default()),
        PlaybackCommand::SetCrossfadeGain(0.5),
        PlaybackCommand::SetVisualizerEnabled(false),
    ];

    // Every unsupported feature/cosmetic/config command is accepted, enqueues
    // no host op and emits exactly one warning.
    for command in &unsupported {
        backend.send_command(command.clone()).unwrap();
    }
    assert!(backend.drain_ops().is_empty());
    let warnings = drain(&rx);
    assert_eq!(warnings.len(), unsupported.len());
    assert!(warnings.iter().all(
        |event| matches!(event, PlaybackEvent::Warning(message) if message.starts_with("ios:"))
    ));

    // Repeating the same command kind does not repeat its warning.
    for command in &unsupported {
        backend.send_command(command.clone()).unwrap();
    }
    assert!(drain(&rx).is_empty());
    assert!(backend.drain_ops().is_empty());
}

#[test]
fn external_subtitle_and_style_commands_enqueue_op_and_update_style_without_warnings() {
    let backend = IosBackend::new();
    let rx = backend.subscribe_events();

    backend
        .send_command(PlaybackCommand::AddExternalSubtitle(PathBuf::from(
            "/sandbox/movie.en.srt",
        )))
        .unwrap();
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert_eq!(
        ops[0].op,
        IosOpKind::AddExternalSubtitle {
            path: PathBuf::from("/sandbox/movie.en.srt")
        }
    );

    backend
        .send_command(PlaybackCommand::UpdateSubtitleStyle(SubtitleConfig {
            scale: 1.25,
            bold: true,
            pos: 80,
            ..SubtitleConfig::default()
        }))
        .unwrap();
    assert!(backend.drain_ops().is_empty());
    let style = backend.subtitle_style();
    assert_eq!(style.font_scale_percent, 125.0);
    assert!(style.bold);
    assert_eq!(style.vertical_margin_percent, 10.0);
    assert!(
        drain(&rx).is_empty(),
        "supported subtitle commands must not warn"
    );
}

#[test]
fn shutdown_is_idempotent_and_rejects_later_commands() {
    let backend = IosBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: uri_source("clip.mp4"),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    let rx = backend.subscribe_events();

    backend.shutdown();
    let ops = backend.drain_ops();
    assert_eq!(ops.len(), 1);
    assert!(matches!(ops[0].op, IosOpKind::Release));
    assert!(matches!(rx.try_recv(), Err(TryRecvError::Disconnected)));

    backend.shutdown();
    assert!(backend.drain_ops().is_empty());

    let error = backend.send_command(PlaybackCommand::Play).unwrap_err();
    assert!(matches!(error, CoreError::Backend(_)));
    assert!(
        backend
            .handle_host_event(prepared_event(backend.current_generation(), 10.0))
            .is_empty()
    );
}
