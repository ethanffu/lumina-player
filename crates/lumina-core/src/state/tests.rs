use super::*;
use crate::backend::*;
use crate::chapters::{ChapterSkipConfig, ChapterSkipKind, SkipChapterMode};
use crate::config::*;
use crate::library::*;
use crate::playlist::*;
use crate::storage::*;
use crate::subtitles::{SubtitleDocument, SubtitleFormat};
use crossbeam_channel::Receiver;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct MockBackend {
    commands: crossbeam_channel::Sender<PlaybackCommand>,
    events: Receiver<PlaybackEvent>,
    shutdown: Arc<AtomicBool>,
}

impl PlaybackBackend for MockBackend {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        self.commands
            .send(cmd)
            .map_err(|err| CoreError::Backend(err.to_string()))
    }

    fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        self.events.clone()
    }

    fn shutdown(&self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }

    fn hwdec_capabilities(&self) -> HwDecCapabilities {
        // Unspecified capabilities keep legacy tests able to select every mode.
        HwDecCapabilities::default()
    }
}

struct Harness {
    controller: PlaybackController,
    commands: Receiver<PlaybackCommand>,
    _event_tx: crossbeam_channel::Sender<PlaybackEvent>,
    shutdown: Arc<AtomicBool>,
}

impl Harness {
    fn new(config: Config) -> Self {
        let db = LibraryDb::open_in_memory().unwrap();
        Self::with_db(db, config)
    }

    fn with_db(db: LibraryDb, config: Config) -> Self {
        Self::with_db_and_config_path(db, config, None)
    }

    fn with_config_path(config: Config, path: PathBuf) -> Self {
        let db = LibraryDb::open_in_memory().unwrap();
        Self::with_db_and_config_path(db, config, Some(path))
    }

    fn with_db_and_config_path(
        db: LibraryDb,
        config: Config,
        config_path: Option<PathBuf>,
    ) -> Self {
        let (cmd_tx, commands) = crossbeam_channel::unbounded();
        let (event_tx, events) = crossbeam_channel::unbounded();
        let shutdown = Arc::new(AtomicBool::new(false));
        let backend = Arc::new(MockBackend {
            commands: cmd_tx,
            events: events.clone(),
            shutdown: shutdown.clone(),
        });
        let mut controller = PlaybackController::new(backend, db, config);
        if let Some(path) = config_path {
            controller = controller.with_config_path(path);
        }
        Self {
            controller,
            commands,
            _event_tx: event_tx,
            shutdown,
        }
    }

    fn take_command(&self) -> Option<PlaybackCommand> {
        self.commands.try_recv().ok()
    }

    fn drain_commands(&self) -> Vec<PlaybackCommand> {
        let mut out = Vec::new();
        while let Ok(cmd) = self.commands.try_recv() {
            out.push(cmd);
        }
        out
    }
}

fn config() -> Config {
    Config::default()
}

fn media_file(dir: &Path, name: &str) -> PathBuf {
    let path = dir.join(name);
    std::fs::write(&path, b"dummy").unwrap();
    std::fs::canonicalize(&path).unwrap()
}

fn metadata(title: &str, duration: f64, has_video: bool) -> MediaMetadata {
    MediaMetadata {
        title: title.to_string(),
        duration_secs: duration,
        has_video,
        has_audio: true,
        ..MediaMetadata::default()
    }
}

fn sample_tracks() -> Vec<(TrackInfo, TrackInfo)> {
    vec![
        (
            TrackInfo {
                id: 1,
                track_type: TrackType::Audio,
                title: Some("English 5.1".into()),
                lang: Some("eng".into()),
                codec: Some("aac".into()),
                selected: true,
                external: false,
                external_filename: None,
                default: true,
            },
            TrackInfo {
                id: 10,
                track_type: TrackType::Subtitle,
                title: Some("English".into()),
                lang: Some("eng".into()),
                codec: Some("subrip".into()),
                selected: false,
                external: false,
                external_filename: None,
                default: false,
            },
        ),
        (
            TrackInfo {
                id: 2,
                track_type: TrackType::Audio,
                title: Some("Chinese".into()),
                lang: Some("chi".into()),
                codec: Some("aac".into()),
                selected: false,
                external: false,
                external_filename: None,
                default: false,
            },
            TrackInfo {
                id: 11,
                track_type: TrackType::Subtitle,
                title: Some("Chinese".into()),
                lang: Some("chi".into()),
                codec: Some("ass".into()),
                selected: false,
                external: true,
                external_filename: None,
                default: false,
            },
        ),
    ]
}

fn tracks_event() -> PlaybackEvent {
    let (audio, subtitle): (Vec<_>, Vec<_>) = sample_tracks().into_iter().unzip();
    PlaybackEvent::TracksUpdated { audio, subtitle }
}

fn subtitle_track_info(id: i64, external_filename: Option<&Path>, selected: bool) -> TrackInfo {
    TrackInfo {
        id,
        track_type: TrackType::Subtitle,
        title: None,
        lang: None,
        codec: None,
        selected,
        external: external_filename.is_some(),
        external_filename: external_filename.map(Path::to_path_buf),
        default: false,
    }
}

fn live_subtitle_cue_event(
    text: Option<&str>,
    start_secs: Option<f64>,
    end_secs: Option<f64>,
) -> PlaybackEvent {
    PlaybackEvent::ActiveSubtitleCueChanged {
        text: text.map(str::to_string),
        start_secs,
        end_secs,
    }
}

// ------------------------------------------------------------------
// Resume policy
// ------------------------------------------------------------------

#[test]
fn resume_decision_boundaries() {
    // First 5 seconds are ignored.
    assert_eq!(resume_decision(0.0, 120.0), None);
    assert_eq!(resume_decision(4.99, 120.0), None);
    assert_eq!(resume_decision(5.0, 120.0), Some(5.0));
    // Last 10 seconds are ignored.
    assert_eq!(resume_decision(110.0, 120.0), Some(110.0));
    assert_eq!(resume_decision(110.01, 120.0), None);
    assert_eq!(resume_decision(119.0, 120.0), None);
    // Short clips can never satisfy both margins.
    assert_eq!(resume_decision(6.0, 14.0), None);
    assert_eq!(resume_decision(5.0, 15.0), Some(5.0));
    // Unknown duration: only the start margin applies.
    assert_eq!(resume_decision(30.0, 0.0), Some(30.0));
    // Invalid input.
    assert_eq!(resume_decision(f64::NAN, 100.0), None);
    assert_eq!(resume_decision(f64::INFINITY, 100.0), None);
}

#[test]
fn speed_formatting() {
    assert_eq!(format_speed(1.0), "1.0x");
    assert_eq!(format_speed(0.5), "0.5x");
    assert_eq!(format_speed(1.25), "1.25x");
    assert_eq!(format_speed(4.0), "4.0x");
    assert_eq!(format_speed(1.33), "1.33x");
}

#[test]
fn snapshot_badges() {
    let mut snapshot = PlayerSnapshot {
        hwdec_current: "vaapi".into(),
        ..PlayerSnapshot::default()
    };
    assert_eq!(snapshot.hwdec_badge(), "VA-API");
    snapshot.hwdec_current = "nvdec-copy".into();
    assert_eq!(snapshot.hwdec_badge(), "NVDEC");
    snapshot.hwdec_current = "no".into();
    assert_eq!(snapshot.hwdec_badge(), "SW");
    snapshot.hwdec_current = String::new();
    snapshot.hwdec_requested = HwDecMode::Vulkan;
    assert_eq!(snapshot.hwdec_badge(), "VULKAN");
}

#[test]
fn snapshot_display_helpers_clamp_bounded_track_boundaries() {
    let mut snapshot = PlayerSnapshot {
        position: 90.0,
        duration: 240.0,
        track_range_start: Some(60.0),
        track_range_end: Some(120.0),
        ..PlayerSnapshot::default()
    };
    assert_eq!(snapshot.display_position(), 30.0);
    assert_eq!(snapshot.display_duration(), 60.0);
    assert_eq!(snapshot.display_to_absolute_position(0.0), 60.0);
    assert_eq!(snapshot.display_to_absolute_position(30.0), 90.0);
    assert_eq!(snapshot.display_to_absolute_position(60.0), 120.0);

    snapshot.position = 40.0;
    assert_eq!(snapshot.display_position(), 0.0);
    snapshot.position = 60.0;
    assert_eq!(snapshot.display_position(), 0.0);
    snapshot.position = 120.0;
    assert_eq!(snapshot.display_position(), 60.0);
    snapshot.position = 150.0;
    assert_eq!(snapshot.display_position(), 60.0);
    assert_eq!(snapshot.display_to_absolute_position(-15.0), 60.0);
    assert_eq!(snapshot.display_to_absolute_position(150.0), 120.0);
    assert_eq!(snapshot.display_to_absolute_position(f64::NAN), 60.0);
}

#[test]
fn snapshot_display_helpers_handle_open_ended_final_track() {
    let mut snapshot = PlayerSnapshot {
        position: 170.0,
        duration: 240.0,
        track_range_start: Some(150.0),
        track_range_end: None,
        ..PlayerSnapshot::default()
    };
    assert_eq!(snapshot.display_position(), 20.0);
    assert_eq!(snapshot.display_duration(), 90.0);
    assert_eq!(snapshot.display_to_absolute_position(30.0), 180.0);
    assert_eq!(snapshot.display_to_absolute_position(100.0), 240.0);
    snapshot.position = 140.0;
    assert_eq!(snapshot.display_position(), 0.0);
    snapshot.position = 260.0;
    assert_eq!(snapshot.display_position(), 90.0);
}

#[test]
fn snapshot_display_helpers_handle_unknown_duration() {
    let mut snapshot = PlayerSnapshot {
        position: 100.0,
        duration: 0.0,
        track_range_start: Some(60.0),
        track_range_end: Some(120.0),
        ..PlayerSnapshot::default()
    };
    assert_eq!(snapshot.display_position(), 40.0);
    assert_eq!(snapshot.display_duration(), 60.0);
    assert_eq!(snapshot.display_to_absolute_position(10.0), 70.0);
    assert_eq!(snapshot.display_to_absolute_position(100.0), 120.0);
    snapshot.position = 150.0;
    assert_eq!(snapshot.display_position(), 60.0);

    snapshot.track_range_start = Some(150.0);
    snapshot.track_range_end = None;
    snapshot.position = 170.0;
    assert_eq!(snapshot.display_duration(), 0.0);
    assert_eq!(snapshot.display_position(), 20.0);
    assert_eq!(snapshot.display_to_absolute_position(30.0), 180.0);
}

#[test]
fn snapshot_display_helpers_preserve_ordinary_file_parity() {
    let snapshot = PlayerSnapshot {
        position: 42.5,
        duration: 120.0,
        ..PlayerSnapshot::default()
    };
    assert_eq!(snapshot.track_range_start, None);
    assert_eq!(snapshot.track_range_end, None);
    assert_eq!(snapshot.display_position(), 42.5);
    assert_eq!(snapshot.display_duration(), 120.0);
    assert_eq!(snapshot.display_to_absolute_position(30.0), 30.0);
    assert_eq!(snapshot.display_to_absolute_position(-5.0), 0.0);
    assert_eq!(snapshot.display_to_absolute_position(999.0), 120.0);
}

// ------------------------------------------------------------------
// State machine (pure)
// ------------------------------------------------------------------

#[test]
fn position_updates_persist_every_five_seconds() {
    let mut state = PlayerState::new(&config());
    state
        .playlist_mut()
        .set_items(vec![PlaylistItem::new(MediaSource::Uri(
            "https://example.com/a.mp4".into(),
        ))]);
    state.begin_load(MediaSource::Uri("https://example.com/a.mp4".into()), None);
    let effects = state.on_event(PlaybackEvent::MediaLoaded(metadata("A", 60.0, true)));
    assert!(matches!(effects[0], StateEffect::RecordPlay { .. }));

    let mut persisted_at = Vec::new();
    for pos in [0.25, 1.0, 2.0, 4.99, 5.0, 8.0, 9.99, 10.0, 14.5] {
        let effects = state.on_event(PlaybackEvent::PositionChanged {
            position: pos,
            duration: 60.0,
        });
        for effect in effects {
            if let StateEffect::PersistPosition { position, .. } = effect {
                persisted_at.push(position);
            }
        }
    }
    assert_eq!(persisted_at, vec![5.0, 10.0]);
    assert_eq!(state.snapshot().position, 14.5);
    assert_eq!(state.snapshot().duration, 60.0);
}

#[test]
fn pause_and_eof_persist_position() {
    let mut state = PlayerState::new(&config());
    state.begin_load(MediaSource::Uri("https://x/y".into()), None);
    state.on_event(PlaybackEvent::MediaLoaded(metadata("Y", 100.0, true)));
    state.on_event(PlaybackEvent::PositionChanged {
        position: 42.0,
        duration: 100.0,
    });
    let effects = state.on_event(PlaybackEvent::StateChanged(PlaybackStatus::Paused));
    let persisted: Vec<f64> = effects
        .iter()
        .filter_map(|e| match e {
            StateEffect::PersistPosition { position, .. } => Some(*position),
            _ => None,
        })
        .collect();
    assert_eq!(persisted, vec![42.0]);

    // EOF resets the saved position to zero so the file restarts next time.
    let effects = state.on_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(
        effects
            .iter()
            .any(|e| matches!(e, StateEffect::AutoAdvance))
    );
    let zero_persist = effects.iter().any(|e| {
        matches!(
            e,
            StateEffect::PersistPosition { position, .. } if *position == 0.0
        )
    });
    assert!(zero_persist);
    assert_eq!(state.snapshot().status, PlaybackStatus::Stopped);
}

#[test]
fn non_eof_end_of_file_does_not_auto_advance() {
    let mut state = PlayerState::new(&config());
    for reason in [EofReason::Stopped, EofReason::Error, EofReason::Quit] {
        state.begin_load(MediaSource::Uri("https://x/y".into()), Some(30.0));
        state.on_event(PlaybackEvent::MediaLoaded(metadata("Y", 100.0, true)));
        let effects = state.on_event(PlaybackEvent::EndOfFile { reason });
        assert!(
            !effects
                .iter()
                .any(|e| matches!(e, StateEffect::AutoAdvance))
        );
        // Non-EOF reasons must not clobber the resume position with 0.
        assert!(
            !effects
                .iter()
                .any(|e| matches!(e, StateEffect::PersistPosition { .. }))
        );
        assert_eq!(state.snapshot().status, PlaybackStatus::Stopped);
        assert_eq!(state.snapshot().position, 30.0);
    }
}

#[test]
fn tracks_updated_adopts_defaults_and_drops_missing_selection() {
    let mut state = PlayerState::new(&config());
    state.begin_load(MediaSource::Uri("https://x/y".into()), None);
    let (audio, subtitle): (Vec<_>, Vec<_>) = sample_tracks().into_iter().unzip();
    state.on_event(PlaybackEvent::TracksUpdated { audio, subtitle });
    assert_eq!(state.snapshot().active_audio_track, Some(1));
    assert_eq!(state.snapshot().active_subtitle_track, None);
    assert_eq!(state.snapshot().audio_tracks.len(), 2);

    // A selection that no longer exists in the list falls back to selected.
    state.snapshot.active_subtitle_track = Some(99);
    state.on_event(tracks_event());
    assert_eq!(state.snapshot().active_subtitle_track, None);
    state.snapshot.active_subtitle_track = Some(11);
    state.on_event(tracks_event());
    assert_eq!(state.snapshot().active_subtitle_track, Some(11));
}

#[test]
fn error_event_records_message_and_stops() {
    let mut state = PlayerState::new(&config());
    state.begin_load(MediaSource::Uri("https://x/y".into()), None);
    let effects = state.on_event(PlaybackEvent::Error("boom".into()));
    assert_eq!(state.snapshot().status, PlaybackStatus::Stopped);
    assert_eq!(state.snapshot().last_error.as_deref(), Some("boom"));
    assert!(
        effects.iter().any(
            |e| matches!(e, StateEffect::Osd(msg) if msg.to_english_string().contains("boom"))
        )
    );
}

// ------------------------------------------------------------------
// Controller behavior
// ------------------------------------------------------------------

#[test]
fn open_source_scans_siblings_and_resumes() {
    let dir = tempfile::tempdir().unwrap();
    let a = media_file(dir.path(), "a.mp4");
    let b = media_file(dir.path(), "b.mkv");
    let c = media_file(dir.path(), "c.mp3");
    std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();

    let db = LibraryDb::open_in_memory().unwrap();
    let b_uri = MediaSource::LocalPath(b.clone()).storage_uri();
    db.record_play(&b_uri, "b.mkv", 300.0).unwrap();
    db.save_position(&b_uri, "b.mkv", 42.0, 300.0, Some(2), Some(10), Some(11))
        .unwrap();

    let mut h = Harness::with_db(db, config());
    let events = h.controller.open_source(MediaSource::LocalPath(b.clone()));
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 3);
    assert_eq!(
        h.controller
            .playlist()
            .items()
            .iter()
            .map(|i| i.title.clone())
            .collect::<Vec<_>>(),
        vec!["a.mp4", "b.mkv", "c.mp3"]
    );
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::LocalPath(b.clone()),
            start_position_secs: Some(42.0),
        })
    );

    // MediaLoaded -> OSD resume notice, play count increment, track restore.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("b.mkv", 300.0, true)));
    assert!(events.contains(&ControllerEvent::Osd(OsdMessage::ResumedAt("0:42".into()))));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(h.controller.snapshot().position, 42.0);
    let restore: Vec<_> = h.drain_commands();
    assert_eq!(
        restore,
        vec![
            PlaybackCommand::SetAudioTrack(Some(2)),
            PlaybackCommand::SetSubtitleTrack(Some(10)),
            PlaybackCommand::SetSecondarySubtitleTrack(Some(11)),
        ]
    );
    let resume = h.controller.db().get_resume(&b_uri).unwrap().unwrap();
    assert_eq!(resume.position_secs, 42.0);

    // Tracks event keeps the restored selections.
    h.controller.handle_backend_event(tracks_event());
    assert_eq!(h.controller.snapshot().active_audio_track, Some(2));
    assert_eq!(h.controller.snapshot().active_subtitle_track, Some(10));
    assert_eq!(
        h.controller.snapshot().active_secondary_subtitle_track,
        Some(11)
    );

    // Every 5 seconds the position is persisted.
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 46.9,
            duration: 300.0,
        });
    assert_eq!(
        h.controller.db().resume_position(&b_uri).unwrap(),
        Some(42.0)
    );
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 47.0,
            duration: 300.0,
        });
    assert_eq!(
        h.controller.db().resume_position(&b_uri).unwrap(),
        Some(47.0)
    );
    let _ = (a, c);
}

#[test]
fn resume_is_ignored_near_start_and_end() {
    let dir = tempfile::tempdir().unwrap();
    let db = LibraryDb::open_in_memory().unwrap();
    let cases = [
        ("start.mp4", 4.0, 100.0),
        ("end.mp4", 95.0, 100.0),
        ("edge.mp4", 90.5, 100.0),
        ("middle.mp4", 50.0, 100.0),
    ];
    for (name, pos, dur) in cases {
        let path = dir.path().join(name);
        std::fs::write(&path, b"x").unwrap();
        let uri = MediaSource::LocalPath(path).storage_uri();
        db.save_position(&uri, name, pos, dur, None, None, None)
            .unwrap();
    }
    let mut h = Harness::with_db(db, config());
    let resolve = |h: &mut Harness, path: &Path| -> Option<f64> {
        let _ = h.drain_commands();
        h.controller
            .open_source(MediaSource::LocalPath(path.to_path_buf()));
        match h.take_command() {
            Some(PlaybackCommand::Load {
                start_position_secs,
                ..
            }) => start_position_secs,
            other => panic!("expected Load, got {other:?}"),
        }
    };
    for (name, expected) in [
        ("start.mp4", None),
        ("end.mp4", None),
        ("edge.mp4", None),
        ("middle.mp4", Some(50.0)),
    ] {
        assert_eq!(resolve(&mut h, &dir.path().join(name)), expected, "{name}");
    }

    // Resume disabled in config ignores saved positions entirely.
    let mut cfg = config();
    cfg.resume_playback = false;
    let mut h = Harness::with_db(LibraryDb::open_in_memory().unwrap(), cfg);
    let path = dir.path().join("middle.mp4");
    assert_eq!(resolve(&mut h, &path), None);
}

#[test]
fn disabling_resume_ignores_existing_history() {
    let db = LibraryDb::open_in_memory().unwrap();
    let uri = MediaSource::Uri("https://example.com/movie.mkv".into()).storage_uri();
    db.save_position(&uri, "movie.mkv", 60.0, 200.0, None, None, None)
        .unwrap();
    let mut cfg = config();
    cfg.resume_playback = false;
    let mut h = Harness::with_db(db, cfg);
    h.controller
        .open_source(MediaSource::Uri("https://example.com/movie.mkv".into()));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://example.com/movie.mkv".into()),
            start_position_secs: None,
        })
    );
}

#[test]
fn auto_advance_repeat_all_wraps_and_repeat_one_replays() {
    let mut h = Harness::new(config());
    let sources = vec![
        MediaSource::Uri("https://x/1".into()),
        MediaSource::Uri("https://x/2".into()),
        MediaSource::Uri("https://x/3".into()),
    ];
    h.controller.load_playlist_and_play(sources.clone(), 2);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: sources[2].clone(),
            start_position_secs: None,
        })
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("3", 30.0, true)));

    // RepeatOff at the last item stops without loading anything else.
    let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
    assert!(h.take_command().is_none());
    assert!(events.contains(&ControllerEvent::StateChanged));

    // Switch to RepeatAll: EOF on the last item wraps to the first.
    let _ = h.controller.cycle_repeat_mode(); // Off -> RepeatAll
    assert_eq!(h.controller.snapshot().repeat_mode, RepeatMode::RepeatAll);
    h.controller.play_index(2);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("3", 30.0, true)));
    let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: sources[0].clone(),
            start_position_secs: None,
        })
    );
    assert_eq!(h.controller.playlist().current_index(), Some(0));

    // RepeatOne repeats the current item from the beginning.
    let _ = h.controller.cycle_repeat_mode(); // -> RepeatOne
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 30.0, true)));
    h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: sources[0].clone(),
            start_position_secs: None,
        })
    );
    assert_eq!(h.controller.playlist().current_index(), Some(0));
}

#[test]
fn manual_next_previous_and_wrap() {
    let mut h = Harness::new(config());
    let sources = vec![
        MediaSource::Uri("https://x/1".into()),
        MediaSource::Uri("https://x/2".into()),
        MediaSource::Uri("https://x/3".into()),
    ];
    h.controller.load_playlist_and_play(sources.clone(), 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 60.0, true)));
    let _ = h.drain_commands();

    h.controller.next_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: sources[1].clone(),
            start_position_secs: None,
        })
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("2", 60.0, true)));
    let _ = h.drain_commands();

    h.controller.previous_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: sources[0].clone(),
            start_position_secs: None,
        })
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 60.0, true)));
    let _ = h.drain_commands();

    // Previous at the first item restarts it.
    h.controller.previous_track();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(0.0)));

    // RepeatAll wraps backwards from the first item to the last.
    h.controller.set_repeat_mode(RepeatMode::RepeatAll);
    h.controller.previous_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: sources[2].clone(),
            start_position_secs: None,
        })
    );
}

#[test]
fn volume_speed_and_mute_commands_clamp() {
    let mut h = Harness::new(config());
    let events = h.controller.set_volume(180.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetVolume(150.0)));
    assert_eq!(h.controller.snapshot().volume, 150.0);
    assert!(
        events.iter().any(
            |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string() == "Volume 150%")
        )
    );

    h.controller.adjust_volume(-15.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetVolume(135.0)));

    h.controller.set_volume(-10.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetVolume(0.0)));
    assert_eq!(h.controller.snapshot().volume, 0.0);

    h.controller.toggle_mute();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetMute(true)));
    assert!(h.controller.snapshot().muted);
    h.controller.toggle_mute();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetMute(false)));
    assert!(!h.controller.snapshot().muted);

    h.controller.set_speed(0.1);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetSpeed(0.25)));
    assert_eq!(h.controller.snapshot().speed, 0.25);
    h.controller.adjust_speed(0.25);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetSpeed(0.5)));
    let events = h.controller.set_speed(9.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetSpeed(4.0)));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string() == "Speed 4.0x"))
    );
    h.controller.reset_speed();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetSpeed(1.0)));
    assert_eq!(h.controller.snapshot().speed, 1.0);
}

#[test]
fn track_cycling_for_audio_and_dual_subtitles() {
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 60.0, true)));
    h.controller.handle_backend_event(tracks_event());
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().active_audio_track, Some(1));

    // Audio cycle: 1 -> 2 -> Off -> 1.
    h.controller.cycle_audio_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAudioTrack(Some(2)))
    );
    h.controller.cycle_audio_track();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetAudioTrack(None)));
    h.controller.cycle_audio_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAudioTrack(Some(1)))
    );

    // Subtitle cycle starts at the first track when currently off.
    h.controller.cycle_subtitle_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetSubtitleTrack(Some(10)))
    );
    assert_eq!(h.controller.snapshot().active_subtitle_track, Some(10));

    // Secondary subtitle skips the primary track: 11 only, then off.
    h.controller.cycle_secondary_subtitle_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetSecondarySubtitleTrack(Some(11)))
    );
    assert_eq!(
        h.controller.snapshot().active_secondary_subtitle_track,
        Some(11)
    );
    h.controller.cycle_secondary_subtitle_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetSecondarySubtitleTrack(None))
    );

    // Selecting the secondary as primary clears the secondary first.
    h.controller.set_secondary_subtitle_track(Some(11));
    let _ = h.drain_commands();
    h.controller.set_subtitle_track(Some(11));
    assert_eq!(
        h.drain_commands(),
        vec![
            PlaybackCommand::SetSecondarySubtitleTrack(None),
            PlaybackCommand::SetSubtitleTrack(Some(11)),
        ]
    );
    assert_eq!(h.controller.snapshot().active_subtitle_track, Some(11));
    assert_eq!(
        h.controller.snapshot().active_secondary_subtitle_track,
        None
    );

    // Cycling primary now skips the secondary (if any) and wraps through Off.
    h.controller.set_secondary_subtitle_track(Some(10));
    let _ = h.drain_commands();
    h.controller.cycle_subtitle_track();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetSubtitleTrack(None))
    );

    // Subtitle delay.
    h.controller.adjust_subtitle_delay(0.1);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetSubtitleDelay(0.1))
    );
    assert!((h.controller.snapshot().subtitle_delay - 0.1).abs() < 1e-9);
    h.controller.adjust_subtitle_delay(0.2);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetSubtitleDelay(0.3))
    );
    let events = h.controller.set_subtitle_delay(1000.0);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetSubtitleDelay(60.0))
    );
    assert!(events.iter().any(
        |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string() == "Subtitle delay +60.0s")
    ));

    // External subtitle.
    h.controller
        .add_external_subtitle(PathBuf::from("/tmp/extra.srt"));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::AddExternalSubtitle(PathBuf::from(
            "/tmp/extra.srt"
        )))
    );
}

#[test]
fn pause_persists_position_and_resume_continues_from_there() {
    let db = LibraryDb::open_in_memory().unwrap();
    let mut h = Harness::with_db(db, config());
    let source = MediaSource::Uri("https://x/movie.mkv".into());
    h.controller.load_playlist_and_play(vec![source.clone()], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 37.5,
            duration: 100.0,
        });
    let events = h.controller.pause();
    assert!(events.contains(&ControllerEvent::HistoryChanged));
    assert_eq!(h.take_command(), Some(PlaybackCommand::Pause));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);

    let uri = source.storage_uri();
    assert_eq!(h.controller.db().resume_position(&uri).unwrap(), Some(37.5));
    let history = h.controller.history(5);
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].position_secs, 37.5);

    // Resume: reloading the same source starts at the stored position.
    h.controller.play_index(0);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(37.5),
        })
    );
    // play() on a paused player sends Play without reloading.
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    let _ = h.drain_commands();
    h.controller.pause();
    let _ = h.drain_commands();
    let events = h.controller.play();
    assert_eq!(h.take_command(), Some(PlaybackCommand::Play));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
    assert!(events.contains(&ControllerEvent::StateChanged));
}

#[test]
fn seek_and_resize_and_hwdec_commands() {
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/v".into())], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("v", 100.0, true)));
    let _ = h.drain_commands();

    h.controller.seek_absolute(150.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(100.0)));
    h.controller.seek_relative(-30.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(70.0)));
    h.controller.seek_relative(-500.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(0.0)));
    h.controller.resize_viewport(1920, 1080);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::ResizeViewport {
            width: 1920,
            height: 1080
        })
    );
    h.controller.resize_viewport(0, 0);
    assert!(h.take_command().is_none());

    h.controller.set_hwdec(HwDecMode::NvDec);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetHwDecMode(HwDecMode::NvDec))
    );
    assert_eq!(h.controller.snapshot().hwdec_requested, HwDecMode::NvDec);

    h.controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            hwdec_current: "vaapi".into(),
            video_codec: "h264".into(),
            fps: 59.94,
            dropped_frames: 2,
            ..MediaStats::default()
        }));
    assert_eq!(h.controller.snapshot().hwdec_current, "vaapi");
    assert_eq!(h.controller.snapshot().hwdec_badge(), "VA-API");
    assert_eq!(h.controller.snapshot().stats.dropped_frames, 2);
}

#[test]
fn backend_hwdec_capabilities_filter_menu_and_normalize_unsupported_config() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    struct MacBackend {
        commands: crossbeam_channel::Sender<PlaybackCommand>,
        events: Receiver<PlaybackEvent>,
    }

    impl PlaybackBackend for MacBackend {
        fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
            self.commands
                .send(cmd)
                .map_err(|err| CoreError::Backend(err.to_string()))
        }

        fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
            self.events.clone()
        }

        fn shutdown(&self) {}

        fn hwdec_capabilities(&self) -> HwDecCapabilities {
            HwDecCapabilities {
                modes: vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off],
            }
        }
    }

    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut config = config();
    config.hwdec = HwDecMode::VaApi;
    config.profiles.push(PlaybackProfile::new(
        "Nvidia",
        ProfileConditions::default(),
        ProfileOverrides {
            hwdec: Some(HwDecMode::NvDec),
            ..ProfileOverrides::default()
        },
    ));
    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events) = crossbeam_channel::unbounded();
    let backend = Arc::new(MacBackend {
        commands: cmd_tx,
        events,
    });
    let mut controller =
        PlaybackController::new(backend, LibraryDb::open_in_memory().unwrap(), config)
            .with_config_path(config_path.clone());

    assert_eq!(
        controller.snapshot().available_hwdec_modes(),
        vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off]
    );
    assert_eq!(
        controller.hwdec_capabilities().modes,
        vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off]
    );
    assert_eq!(controller.config().hwdec, HwDecMode::AutoSafe);
    assert_eq!(
        controller.config().profiles[0].overrides.hwdec,
        Some(HwDecMode::AutoSafe)
    );
    assert_eq!(controller.snapshot().hwdec_requested, HwDecMode::AutoSafe);

    // Direct selection of an unsupported mode clamps before reaching backend.
    let events = controller.set_hwdec(HwDecMode::VaApi);
    assert_eq!(
        commands.try_recv().unwrap(),
        PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe)
    );
    assert_eq!(controller.snapshot().hwdec_requested, HwDecMode::AutoSafe);
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::HardwareDecoding(HwDecMode::AutoSafe))
    )));

    controller.set_hwdec(HwDecMode::VideoToolbox);
    assert_eq!(
        commands.try_recv().unwrap(),
        PlaybackCommand::SetHwDecMode(HwDecMode::VideoToolbox)
    );
    assert_eq!(
        controller.snapshot().hwdec_requested,
        HwDecMode::VideoToolbox
    );

    let mut next = controller.config().clone();
    next.hwdec = HwDecMode::Vulkan;
    next.profiles[0].overrides.hwdec = Some(HwDecMode::NvDec);
    controller.update_config(next).unwrap();
    assert_eq!(
        commands.try_recv().unwrap(),
        PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe)
    );
    assert_eq!(controller.config().hwdec, HwDecMode::AutoSafe);
    assert_eq!(
        controller.config().profiles[0].overrides.hwdec,
        Some(HwDecMode::AutoSafe)
    );
    assert_eq!(controller.snapshot().hwdec_requested, HwDecMode::AutoSafe);
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.hwdec, HwDecMode::AutoSafe);
    assert_eq!(
        persisted.profiles[0].overrides.hwdec,
        Some(HwDecMode::AutoSafe)
    );

    // Snapshots without capabilities keep the legacy full mode list.
    assert_eq!(
        PlayerSnapshot::default().available_hwdec_modes(),
        HwDecMode::ALL.to_vec()
    );
}

#[test]
fn playlist_remove_move_and_clear() {
    let mut h = Harness::new(config());
    let sources = vec![
        MediaSource::Uri("https://x/1".into()),
        MediaSource::Uri("https://x/2".into()),
        MediaSource::Uri("https://x/3".into()),
    ];
    h.controller.load_playlist_and_play(sources.clone(), 1);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("2", 20.0, true)));
    let _ = h.drain_commands();

    // Removing the current item starts the next one.
    let events = h.controller.remove_playlist_item(1);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: sources[2].clone(),
            start_position_secs: None,
        })
    );
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("3", 20.0, true)));
    let _ = h.drain_commands();

    // Removing a non-current item keeps playback untouched.
    h.controller.remove_playlist_item(0);
    assert!(h.take_command().is_none());
    assert_eq!(h.controller.snapshot().title, "3");
    assert_eq!(h.controller.playlist().len(), 1);

    // Removing the last playing item returns to idle.
    let events = h.controller.remove_playlist_item(0);
    assert!(h.controller.playlist().is_empty());
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Idle);
    assert_eq!(h.take_command(), Some(PlaybackCommand::Stop));
    assert!(events.contains(&ControllerEvent::StateChanged));
}

#[test]
fn playlist_move_reorders_and_persists() {
    let mut h = Harness::new(config());
    let sources = vec![
        MediaSource::Uri("https://x/1".into()),
        MediaSource::Uri("https://x/2".into()),
        MediaSource::Uri("https://x/3".into()),
    ];
    h.controller.load_playlist_and_play(sources, 0);
    let _ = h
        .controller
        .enqueue_sources(vec![MediaSource::Uri("https://x/4".into())]);
    let events = h.controller.move_playlist_item(3, 0);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    let titles: Vec<_> = h
        .controller
        .playlist()
        .items()
        .iter()
        .map(|item| item.title.clone())
        .collect();
    assert_eq!(titles, vec!["4", "1", "2", "3"]);
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert!(h.controller.move_playlist_item(1, 99).is_empty());

    let events = h.controller.clear_playlist();
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 0);
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Idle);
}

#[test]
fn enqueue_starts_when_idle_and_appends_when_playing() {
    let mut h = Harness::new(config());
    let events = h
        .controller
        .enqueue_sources(vec![MediaSource::Uri("https://x/1".into())]);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://x/1".into()),
            start_position_secs: None,
        })
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 30.0, true)));
    let _ = h.drain_commands();

    let events = h.controller.enqueue_sources(vec![
        MediaSource::Uri("https://x/2".into()),
        MediaSource::Uri("https://x/3".into()),
    ]);
    assert_eq!(events, vec![ControllerEvent::PlaylistChanged]);
    assert!(h.take_command().is_none());
    assert_eq!(h.controller.playlist().len(), 3);
    assert_eq!(h.controller.playlist().current_index(), Some(0));

    // enqueue_and_play jumps straight to the new item.
    h.controller
        .enqueue_and_play(MediaSource::Uri("https://x/4".into()));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://x/4".into()),
            start_position_secs: None,
        })
    );
    assert_eq!(h.controller.playlist().current_index(), Some(3));
}

#[test]
fn open_directory_plays_first_media_file() {
    let dir = tempfile::tempdir().unwrap();
    let first = media_file(dir.path(), "a.mp4");
    media_file(dir.path(), "b.mkv");
    std::fs::write(dir.path().join("sub.srt"), b"x").unwrap();
    let mut h = Harness::new(config());
    h.controller
        .open_source(MediaSource::LocalPath(dir.path().to_path_buf()));
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::LocalPath(first),
            start_position_secs: None,
        })
    );
}

#[test]
fn open_empty_directory_reports_osd() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(config());
    let events = h
        .controller
        .open_source(MediaSource::LocalPath(dir.path().to_path_buf()));
    assert_eq!(
        events,
        vec![ControllerEvent::Osd(OsdMessage::NoPlayableMedia)]
    );
    assert!(h.take_command().is_none());
}

#[test]
fn stop_persists_and_toggle_restarts_from_saved_position() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://x/movie.mkv".into());
    h.controller.load_playlist_and_play(vec![source.clone()], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 25.0,
            duration: 100.0,
        });
    let _ = h.drain_commands();
    h.controller.stop();
    assert_eq!(h.take_command(), Some(PlaybackCommand::Stop));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
    assert_eq!(
        h.controller
            .db()
            .resume_position(&source.storage_uri())
            .unwrap(),
        Some(25.0)
    );

    // Toggle from Stopped reloads the current item and resumes at 0:25.
    h.controller.toggle_pause();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source,
            start_position_secs: Some(25.0),
        })
    );
}

#[test]
fn backend_errors_are_reported_through_commands() {
    struct FailingBackend {
        events: Receiver<PlaybackEvent>,
    }
    impl PlaybackBackend for FailingBackend {
        fn send_command(&self, _cmd: PlaybackCommand) -> Result<(), CoreError> {
            Err(CoreError::Backend("engine unavailable".into()))
        }
        fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
            self.events.clone()
        }
        fn shutdown(&self) {}
    }
    let (_tx, rx) = crossbeam_channel::unbounded();
    let backend = Arc::new(FailingBackend { events: rx });
    let db = LibraryDb::open_in_memory().unwrap();
    let mut controller = PlaybackController::new(backend, db, config());
    let events = controller.open_source(MediaSource::Uri("https://x/a".into()));
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("engine unavailable")))
    );
    assert!(controller.snapshot().last_error.is_some());
}

#[test]
fn snapshot_tracks_buffering_and_resets_it() {
    let mut state = PlayerState::new(&config());
    state.begin_load(MediaSource::Uri("https://x/stream".into()), None);
    state.on_event(PlaybackEvent::BufferingChanged {
        buffering: true,
        percent: Some(42),
    });
    assert!(state.snapshot().buffering);
    assert_eq!(state.snapshot().buffering_percent, Some(42));
    state.on_event(PlaybackEvent::BufferingChanged {
        buffering: true,
        percent: Some(77),
    });
    assert_eq!(state.snapshot().buffering_percent, Some(77));
    state.on_event(PlaybackEvent::BufferingChanged {
        buffering: false,
        percent: Some(100),
    });
    assert!(!state.snapshot().buffering);
    assert_eq!(state.snapshot().buffering_percent, None);

    state.on_event(PlaybackEvent::BufferingChanged {
        buffering: true,
        percent: Some(12),
    });
    state.begin_load(MediaSource::Uri("https://x/next".into()), None);
    assert!(!state.snapshot().buffering);
    assert_eq!(state.snapshot().buffering_percent, None);

    state.on_event(PlaybackEvent::StateChanged(PlaybackStatus::Playing));
    state.on_event(PlaybackEvent::BufferingChanged {
        buffering: true,
        percent: Some(30),
    });
    state.on_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(!state.snapshot().buffering);
    assert_eq!(state.snapshot().buffering_percent, None);

    // Default repeat mode initializes both playlist and snapshot.
    let mut configured = config();
    configured.default_repeat_mode = RepeatMode::Shuffle;
    let state = PlayerState::new(&configured);
    assert_eq!(state.playlist().repeat_mode(), RepeatMode::Shuffle);
    assert_eq!(state.snapshot().repeat_mode, RepeatMode::Shuffle);
}

#[test]
fn update_config_persists_and_emits_live_commands() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut h = Harness::with_config_path(config(), config_path.clone());
    let next = Config {
        hwdec: HwDecMode::NvDec,
        volume: 55.0,
        speed: 1.5,
        default_repeat_mode: RepeatMode::RepeatAll,
        subtitles: crate::config::SubtitleConfig {
            font: "Maple Mono".into(),
            font_size: 48.0,
            secondary_font_size: 30.0,
            codepage: "utf-8".into(),
            delay_step: 0.25,
            auto_load: false,
            ..crate::config::SubtitleConfig::default()
        },
        ..Config::default()
    };
    let events = h.controller.update_config(next.clone()).unwrap();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(events.iter().any(
        |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("Settings"))
    ));
    assert_eq!(
        h.drain_commands(),
        vec![
            PlaybackCommand::SetHwDecMode(HwDecMode::NvDec),
            PlaybackCommand::UpdateSubtitleStyle(next.subtitles.clone()),
            PlaybackCommand::SetSubtitleCodepage("utf-8".into()),
            PlaybackCommand::SetVolume(55.0),
            PlaybackCommand::SetSpeed(1.5),
        ]
    );
    assert_eq!(h.controller.config(), &next);
    assert_eq!(h.controller.snapshot().active_audio_device, "auto");
    assert_eq!(h.controller.snapshot().repeat_mode, RepeatMode::RepeatAll);
    assert_eq!(h.controller.snapshot().volume, 55.0);
    assert_eq!(h.controller.snapshot().speed, 1.5);
    assert_eq!(h.controller.snapshot().hwdec_requested, HwDecMode::NvDec);
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted, next);
}

#[test]
fn runtime_preferences_persist_on_shutdown_but_ad_hoc_speed_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut h = Harness::with_config_path(config(), config_path.clone());
    h.controller.set_volume(42.0);
    h.controller.set_hwdec(HwDecMode::VaApi);
    h.controller.set_repeat_mode(RepeatMode::RepeatOne);
    h.controller.set_window_size(1600, 900);
    h.controller.set_speed(2.5);
    h.controller.adjust_speed(0.25);
    assert_eq!(h.controller.config().speed, 1.0);
    h.controller.shutdown();
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.volume, 42.0);
    assert_eq!(persisted.hwdec, HwDecMode::VaApi);
    assert_eq!(persisted.default_repeat_mode, RepeatMode::RepeatOne);
    assert_eq!(persisted.window_width, Some(1600));
    assert_eq!(persisted.window_height, Some(900));
    assert_eq!(persisted.speed, 1.0);
    // Config is not written again after shutdown; idempotent.
    h.controller.set_volume(10.0);
    h.controller.shutdown();
    assert_eq!(Config::load_from(&config_path).unwrap().volume, 42.0);
}

#[test]
fn open_source_with_subtitles_defers_until_media_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "movie.mp4");
    let sub1 = dir.path().join("movie.en.srt");
    let sub2 = dir.path().join("movie.zh.ass");
    std::fs::write(&sub1, b"1").unwrap();
    std::fs::write(&sub2, b"2").unwrap();
    let mut h = Harness::new(config());
    assert_eq!(h.controller.snapshot().source, None);
    h.controller.open_source_with_subtitles(
        MediaSource::LocalPath(media.clone()),
        vec![sub1.clone(), sub2.clone()],
    );
    let commands = h.drain_commands();
    assert_eq!(
        commands,
        vec![PlaybackCommand::Load {
            source: MediaSource::LocalPath(media),
            start_position_secs: None,
        }]
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "movie.mp4",
            120.0,
            true,
        )));
    assert_eq!(
        h.drain_commands(),
        vec![
            PlaybackCommand::AddExternalSubtitle(sub1),
            PlaybackCommand::AddExternalSubtitle(sub2),
        ]
    );
    // Pending subtitles are flushed once.
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "movie.mp4",
            120.0,
            true,
        )));
    assert!(h.drain_commands().is_empty());
    let _ = &mut h;
}

#[test]
fn open_url_validates_and_supports_play_now_and_enqueue() {
    let mut h = Harness::new(config());
    for invalid in [
        "",
        "   ",
        "not a url",
        "http://",
        "://host/path",
        "ht tp://x",
    ] {
        let events = h.controller.open_url(invalid, false);
        assert!(
            events.iter().any(
                |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("URL"))
            ),
            "expected URL error for {invalid:?}, got {events:?}"
        );
        assert!(h.drain_commands().is_empty());
    }

    let events = h
        .controller
        .open_url("https://example.com/live.m3u8", false);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::PlaylistChanged))
    );
    assert_eq!(h.controller.playlist().len(), 1);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://example.com/live.m3u8".into()),
            start_position_secs: None,
        })
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("live.m3u8", 0.0, true)));
    let _ = h.drain_commands();

    let events = h
        .controller
        .open_url("  rtsp://camera.local/stream  ", true);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(
        h.controller.playlist().items()[1].source,
        MediaSource::Uri("rtsp://camera.local/stream".into())
    );
    assert!(h.take_command().is_none());
}

#[test]
fn saved_playlist_workflow() {
    let mut h = Harness::new(config());
    let sources = vec![
        MediaSource::Uri("https://x/one.mp4".into()),
        MediaSource::Uri("https://x/two.mp4".into()),
    ];
    h.controller.load_playlist_and_play(sources, 1);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("two.mp4", 80.0, true)));
    let _ = h.drain_commands();

    let events = h.controller.create_saved_playlist("Favorites");
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert_eq!(h.controller.saved_playlists().len(), 1);
    let id = h.controller.saved_playlists()[0].id;

    let events = h.controller.add_current_to_playlist(id);
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    let items = h.controller.saved_playlist_items(id);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "two.mp4");
    assert_eq!(items[0].duration_secs, Some(80.0));

    h.controller.save_queue_as_playlist("Full Queue");
    let lists = h.controller.saved_playlists();
    assert_eq!(lists.len(), 2);
    let full = lists
        .iter()
        .find(|playlist| playlist.name == "Full Queue")
        .unwrap()
        .clone();
    assert_eq!(full.item_count, 2);

    let events = h.controller.rename_saved_playlist(id, "Road Trip");
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert!(
        h.controller
            .saved_playlists()
            .iter()
            .any(|p| p.name == "Road Trip")
    );

    let events = h.controller.remove_saved_playlist_item(full.id, 0);
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    let remaining = h.controller.saved_playlist_items(full.id);
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].title, "two.mp4");

    h.controller.clear_playlist();
    let _ = h.drain_commands();
    let events = h.controller.load_saved_playlist(full.id);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 1);
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://x/two.mp4".into()),
            start_position_secs: None,
        })
    );

    let events = h.controller.delete_saved_playlist(full.id);
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert_eq!(h.controller.saved_playlists().len(), 1);

    let events = h.controller.create_saved_playlist("__lumina_saved_queue__");
    assert!(events.iter().any(|e| matches!(e, ControllerEvent::Osd(_))));
    assert!(!events.contains(&ControllerEvent::SavedPlaylistsChanged));
}

#[test]
fn smart_playlist_controller_plays_and_enqueues_library_items() {
    let db = LibraryDb::open_in_memory().unwrap();
    let folder = db.add_library_folder("/smart").unwrap();
    let items = vec![
        ScannedMediaItem {
            uri: "https://example.com/smart/old.mp4".into(),
            title: "Old".into(),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: Some(60.0),
            file_size: None,
            modified_at: None,
        },
        ScannedMediaItem {
            uri: "https://example.com/smart/new.mp4".into(),
            title: "New".into(),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: Some(90.0),
            file_size: None,
            modified_at: None,
        },
    ];
    db.sync_folder_items(folder.id, &items).unwrap();
    db.record_play("https://example.com/smart/old.mp4", "Old", 60.0)
        .unwrap();
    let mut h = Harness::with_db(db, config());

    let smart = h
        .controller
        .smart_playlist_items(SmartPlaylistKind::RecentlyAdded);
    assert_eq!(
        smart
            .iter()
            .map(|item| item.title.as_str())
            .collect::<Vec<_>>(),
        vec!["New", "Old"]
    );

    let events = h
        .controller
        .play_smart_playlist(SmartPlaylistKind::RecentlyAdded);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://example.com/smart/new.mp4".into()),
            start_position_secs: None,
        })
    );

    let events = h
        .controller
        .enqueue_smart_playlist(SmartPlaylistKind::RecentlyAdded);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 4);

    let events = h
        .controller
        .play_smart_playlist(SmartPlaylistKind::MostPlayed);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 1);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://example.com/smart/old.mp4".into()),
            start_position_secs: None,
        })
    );

    let empty = h
        .controller
        .play_smart_playlist(SmartPlaylistKind::InProgress);
    assert!(empty.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(message) if message.to_english_string() == "Smart playlist is empty"
    )));
}

#[test]
fn saved_playlist_track_starts_at_selected_index() {
    let mut h = Harness::new(config());
    let sources = vec![
        MediaSource::Uri("https://x/one.mp4".into()),
        MediaSource::Uri("https://x/two.mp4".into()),
    ];
    h.controller.load_playlist_and_play(sources, 0);
    let events = h.controller.save_queue_as_playlist("Mix");
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    let id = h.controller.saved_playlists()[0].id;
    let _ = h.drain_commands();

    let events = h.controller.load_saved_playlist_track(id, 1);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://x/two.mp4".into()),
            start_position_secs: None,
        })
    );

    let events = h.controller.load_saved_playlist_track(id, 9);
    assert!(events.iter().any(|e| matches!(e, ControllerEvent::Osd(_))));
}

#[test]
fn m3u_import_and_export_through_controller() {
    let dir = tempfile::tempdir().unwrap();
    let a = media_file(dir.path(), "a.mp4");
    let b = media_file(dir.path(), "b.mp4");
    let playlist_path = dir.path().join("mix.m3u8");
    std::fs::write(
        &playlist_path,
        "#EXTM3U\n#EXTINF:12.5,First\n a.mp4\n#EXTINF:-1,Stream\nhttps://example.com/live\n",
    )
    .unwrap();
    let mut h = Harness::new(config());
    let events = h.controller.import_m3u_file(&playlist_path, false);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.iter().any(
        |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("Imported 2"))
    ));
    let items = h.controller.playlist().items().to_vec();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0].source, MediaSource::LocalPath(a.clone()));
    assert_eq!(items[0].title, "First");
    assert_eq!(items[0].duration_secs, Some(12.5));
    assert_eq!(
        items[1].source,
        MediaSource::Uri("https://example.com/live".into())
    );
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::LocalPath(a),
            start_position_secs: None,
        })
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("First", 12.5, true)));
    let _ = h.drain_commands();

    let export_path = dir.path().join("exported.m3u");
    h.controller.export_queue_to_m3u(&export_path).unwrap();
    let text = std::fs::read_to_string(&export_path).unwrap();
    assert!(text.starts_with("#EXTM3U\n"));
    assert!(text.contains("#EXTINF:13,First\n"));
    assert!(
        text.contains(
            &std::fs::canonicalize(dir.path().join("a.mp4"))
                .unwrap()
                .to_string_lossy()
                .to_string()
        )
    );
    assert!(text.contains("#EXTINF:-1,Stream\nhttps://example.com/live\n"));

    // Importing with enqueue appends preserving titles.
    let second = dir.path().join("second.m3u");
    std::fs::write(&second, "#EXTM3U\n#EXTINF:5,Second\nb.mp4\n").unwrap();
    let events = h.controller.import_m3u_file(&second, true);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 3);
    assert_eq!(h.controller.playlist().items()[2].title, "Second");
    match &h.controller.playlist().items()[2].source {
        MediaSource::LocalPath(path) => {
            assert_eq!(std::fs::canonicalize(path).unwrap(), b);
        }
        other => panic!("expected local path, got {other:?}"),
    }
}

#[test]
fn shutdown_persists_position_and_queue_once() {
    let dir = tempfile::tempdir().unwrap();
    let items = [
        PlaylistItem::new(MediaSource::LocalPath(media_file(dir.path(), "a.mp4"))),
        PlaylistItem::new(MediaSource::LocalPath(media_file(dir.path(), "b.mp4"))),
    ];
    let db_path = dir.path().join("library.db");
    {
        let mut h = Harness::with_db(LibraryDb::open(&db_path).unwrap(), config());
        h.controller
            .load_playlist_and_play(items.iter().map(|i| i.source.clone()).collect(), 1);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("b.mp4", 80.0, true)));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 33.0,
                duration: 80.0,
            });
        h.controller.shutdown();
        h.controller.shutdown();
        assert!(h.shutdown.load(Ordering::SeqCst));
    }
    let db = LibraryDb::open(&db_path).unwrap();
    let (queue, cursor) = db.load_queue().unwrap();
    assert_eq!(queue.len(), 2);
    assert_eq!(cursor, Some(1));
    let uri =
        MediaSource::LocalPath(items[1].source.local_path().unwrap().to_path_buf()).storage_uri();
    assert_eq!(db.resume_position(&uri).unwrap(), Some(33.0));
}

#[test]
fn restored_queue_starts_on_toggle_pause() {
    let dir = tempfile::tempdir().unwrap();
    let a = media_file(dir.path(), "a.mp4");
    let b = media_file(dir.path(), "b.mp4");
    let mut db = LibraryDb::open_in_memory().unwrap();
    let items = vec![
        PlaylistItem::new(MediaSource::LocalPath(a.clone())),
        PlaylistItem::new(MediaSource::LocalPath(b.clone())),
    ];
    db.save_queue(&items, Some(1)).unwrap();

    // Seed a resume entry for b.mp4.
    let b_uri = MediaSource::LocalPath(b.clone()).storage_uri();
    db.save_position(&b_uri, "b.mp4", 20.0, 100.0, None, None, None)
        .unwrap();
    let mut h = Harness::with_db(db, config());
    assert_eq!(
        h.controller.restore_saved_queue(),
        saved_queue_test_events()
    );
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Idle);
    assert_eq!(h.controller.snapshot().title, "b.mp4");
    assert!(h.take_command().is_none());

    h.controller.toggle_pause();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::LocalPath(b),
            start_position_secs: Some(20.0),
        })
    );
}

fn saved_queue_test_events() -> Vec<ControllerEvent> {
    vec![
        ControllerEvent::PlaylistChanged,
        ControllerEvent::StateChanged,
    ]
}

fn sample_chapters() -> Vec<ChapterInfo> {
    vec![
        ChapterInfo {
            index: 0,
            title: "Intro".into(),
            start_secs: 0.0,
        },
        ChapterInfo {
            index: 1,
            title: String::new(),
            start_secs: 30.0,
        },
        ChapterInfo {
            index: 2,
            title: "Ending".into(),
            start_secs: 90.0,
        },
    ]
}

#[test]
fn chapter_active_index_and_navigation_boundaries() {
    let mut snapshot = PlayerSnapshot {
        chapters: sample_chapters(),
        ..PlayerSnapshot::default()
    };
    snapshot.position = 45.0;
    assert_eq!(snapshot.active_chapter_index(), Some(1));
    snapshot.position = 5.0;
    assert_eq!(snapshot.active_chapter_index(), Some(0));
    snapshot.position = 120.0;
    assert_eq!(snapshot.active_chapter_index(), Some(2));
    snapshot.current_chapter = Some(2);
    assert_eq!(snapshot.active_chapter_index(), Some(2));
    snapshot.current_chapter = Some(99);
    assert_eq!(snapshot.active_chapter_index(), Some(2));
    snapshot.chapters.clear();
    assert_eq!(snapshot.active_chapter_index(), None);

    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 150.0, true)));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
    assert_eq!(h.controller.snapshot().chapters.len(), 3);

    let events = h.controller.jump_to_chapter(1);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekChapter(1)));
    assert_eq!(h.controller.snapshot().position, 30.0);
    assert_eq!(h.controller.snapshot().current_chapter, Some(1));
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Chapter 2"))
    ));

    h.controller.next_chapter();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekChapter(2)));
    assert_eq!(h.controller.snapshot().current_chapter, Some(2));
    let events = h.controller.next_chapter();
    assert!(h.take_command().is_none());
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Last chapter"))
    ));

    h.controller.jump_to_chapter(0);
    let _ = h.take_command();
    let events = h.controller.previous_chapter();
    assert!(h.take_command().is_none());
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("First chapter"))
    ));
    let events = h.controller.jump_to_chapter(99);
    assert!(h.take_command().is_none());
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(_)))
    );

    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(2)));
    assert_eq!(h.controller.snapshot().current_chapter, Some(2));
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(None));
    assert_eq!(h.controller.snapshot().current_chapter, None);
}

#[test]
fn ab_loop_cycles_swaps_clears_and_resets_on_load() {
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 12.0,
            duration: 100.0,
        });
    let _ = h.drain_commands();

    h.controller.cycle_ab_loop();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAbLoop {
            a: Some(12.0),
            b: None
        })
    );
    assert_eq!(h.controller.snapshot().ab_loop_a, Some(12.0));
    assert_eq!(h.controller.snapshot().ab_loop_b, None);

    // Setting B before A swaps the endpoints automatically.
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 5.0,
            duration: 100.0,
        });
    let events = h.controller.cycle_ab_loop();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAbLoop {
            a: Some(5.0),
            b: Some(12.0)
        })
    );
    assert_eq!(h.controller.snapshot().ab_loop_a, Some(5.0));
    assert_eq!(h.controller.snapshot().ab_loop_b, Some(12.0));
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("A-B loop"))
    ));

    h.controller.cycle_ab_loop();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAbLoop { a: None, b: None })
    );
    assert_eq!(h.controller.snapshot().ab_loop_a, None);
    assert_eq!(h.controller.snapshot().ab_loop_b, None);

    h.controller.set_ab_loop(Some(80.0), Some(20.0));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAbLoop {
            a: Some(20.0),
            b: Some(80.0)
        })
    );
    let events = h.controller.clear_ab_loop();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAbLoop { a: None, b: None })
    );
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string() == "A-B loop cleared")
    ));

    h.controller.set_ab_loop(Some(1.0), Some(50.0));
    let _ = h.take_command();
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/next.mkv".into())], 0);
    assert_eq!(h.controller.snapshot().ab_loop_a, None);
    assert_eq!(h.controller.snapshot().ab_loop_b, None);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://x/next.mkv".into()),
            start_position_secs: None,
        })
    );
}

#[test]
fn video_transform_adjustments_audio_delay_and_eq_commands() {
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    let _ = h.drain_commands();

    h.controller.rotate_video();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetVideoTransform(VideoTransform {
            rotation: VideoRotation::Deg90,
            ..VideoTransform::default()
        }))
    );
    assert_eq!(
        h.controller.snapshot().video_transform.rotation,
        VideoRotation::Deg90
    );
    h.controller.toggle_flip_horizontal();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetVideoTransform(VideoTransform {
            rotation: VideoRotation::Deg90,
            flip_h: true,
            flip_v: false,
            aspect: AspectRatio::Auto,
            ..VideoTransform::default()
        }))
    );
    h.controller.toggle_flip_vertical();
    let _ = h.take_command();
    h.controller.set_aspect_ratio(AspectRatio::Ratio235);
    let transform_command = h.take_command().unwrap();
    assert!(matches!(
        transform_command,
        PlaybackCommand::SetVideoTransform(transform)
            if transform.flip_h && transform.flip_v
                && transform.aspect == AspectRatio::Ratio235
    ));
    assert_eq!(AspectRatio::Auto.mpv_value(), "-1");
    assert_eq!(AspectRatio::Ratio16x9.mpv_value(), "16:9");
    h.controller.reset_video_transform();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetVideoTransform(VideoTransform::default()))
    );
    assert_eq!(
        h.controller.snapshot().video_transform,
        VideoTransform::default()
    );

    let requested = VideoAdjustments {
        brightness: 500.0,
        contrast: -500.0,
        saturation: 30.0,
        gamma: f64::NAN,
        hue: 25.0,
    };
    h.controller.set_video_adjustments(requested);
    let clamped = VideoAdjustments {
        brightness: 100.0,
        contrast: -100.0,
        saturation: 30.0,
        gamma: 0.0,
        hue: 25.0,
    };
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetVideoAdjustments(clamped))
    );
    assert_eq!(h.controller.snapshot().video_adjustments, clamped);
    h.controller.adjust_video_brightness(-5.0);
    assert_eq!(h.controller.snapshot().video_adjustments.brightness, 95.0);
    let _ = h.take_command();
    h.controller.reset_video_adjustments();
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetVideoAdjustments(
            VideoAdjustments::default()
        ))
    );

    h.controller.set_audio_delay(42.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetAudioDelay(10.0)));
    assert_eq!(h.controller.snapshot().audio_delay, 10.0);
    h.controller.set_audio_delay(-42.0);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAudioDelay(-10.0))
    );
    h.controller.set_audio_delay(0.0);
    let _ = h.take_command();
    h.controller.adjust_audio_delay(0.05);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetAudioDelay(0.05)));
    assert!((h.controller.snapshot().audio_delay - 0.05).abs() < 1e-9);
    h.controller.reset_audio_delay();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetAudioDelay(0.0)));

    assert_eq!(
        AudioEqPreset::BassBoost.bands(),
        Some([5.5, 5.0, 4.0, 2.5, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0])
    );
    h.controller.set_audio_eq_preset(AudioEqPreset::BassBoost);
    let command = h.take_command().unwrap();
    match command {
        PlaybackCommand::SetAudioEqualizer(eq) => {
            assert_eq!(eq.preset, AudioEqPreset::BassBoost);
            assert_eq!(
                eq.bands,
                [5.5, 5.0, 4.0, 2.5, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0]
            );
            assert!(!eq.enabled);
        }
        other => panic!("expected SetAudioEqualizer, got {other:?}"),
    }
    h.controller.toggle_audio_equalizer();
    let command = h.take_command().unwrap();
    assert!(matches!(
        command,
        PlaybackCommand::SetAudioEqualizer(eq) if eq.enabled
    ));
    h.controller.adjust_audio_eq_band(0, 100.0);
    let command = h.take_command().unwrap();
    match command {
        PlaybackCommand::SetAudioEqualizer(eq) => {
            assert_eq!(eq.preset, AudioEqPreset::Custom);
            assert_eq!(eq.bands[0], 12.0);
        }
        other => panic!("expected SetAudioEqualizer, got {other:?}"),
    }
    h.controller.set_audio_equalizer(AudioEqualizer {
        enabled: true,
        preset: AudioEqPreset::Custom,
        bands: [-99.0, -12.5, 0.0, 12.5, 99.0, -99.0, 99.0, 0.0, -20.0, 20.0],
    });
    let command = h.take_command().unwrap();
    assert!(matches!(
        command,
        PlaybackCommand::SetAudioEqualizer(eq)
            if eq.bands == [
                -12.0, -12.0, 0.0, 12.0, 12.0, -12.0, 12.0, 0.0, -12.0, 12.0
            ]
    ));
    h.controller.reset_audio_equalizer();
    let command = h.take_command().unwrap();
    assert!(matches!(
        command,
        PlaybackCommand::SetAudioEqualizer(eq) if eq == AudioEqualizer::default()
    ));
}

#[test]
fn load_resets_per_file_state_but_retains_session_adjustments_and_eq() {
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/one.mkv".into())], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("one", 100.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(1)));
    h.controller.set_video_transform(VideoTransform {
        rotation: VideoRotation::Deg180,
        flip_h: true,
        flip_v: true,
        aspect: AspectRatio::Ratio16x9,
        zoom: 0.5,
        pan_x: 0.1,
        pan_y: -0.2,
    });
    h.controller.set_video_adjustments(VideoAdjustments {
        brightness: 20.0,
        contrast: 10.0,
        saturation: -5.0,
        gamma: 0.0,
        hue: 15.0,
    });
    h.controller.set_audio_delay(0.5);
    h.controller.set_subtitle_delay(0.25);
    h.controller.set_ab_loop(Some(1.0), Some(2.0));
    let eq = AudioEqualizer {
        enabled: true,
        ..AudioEqualizer::default()
    }
    .with_preset(AudioEqPreset::Rock);
    h.controller.set_audio_equalizer(eq);
    let _ = h.drain_commands();

    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/two.mkv".into())], 0);
    let snapshot = h.controller.snapshot();
    assert!(snapshot.chapters.is_empty());
    assert_eq!(snapshot.current_chapter, None);
    assert_eq!(snapshot.ab_loop_a, None);
    assert_eq!(snapshot.ab_loop_b, None);
    assert_eq!(snapshot.video_transform, VideoTransform::default());
    assert_eq!(snapshot.subtitle_delay, 0.0);
    assert_eq!(snapshot.audio_delay, 0.0);
    assert_eq!(
        snapshot.video_adjustments,
        VideoAdjustments {
            brightness: 20.0,
            contrast: 10.0,
            saturation: -5.0,
            gamma: 0.0,
            hue: 15.0,
        }
    );
    assert_eq!(snapshot.audio_eq, eq);
}

#[test]
fn bookmarks_add_jump_rename_delete_and_reload_on_track_switch() {
    let mut h = Harness::new(config());
    let events = h.controller.add_bookmark(None);
    assert!(events.iter().any(
        |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("No media"))
    ));

    let first = MediaSource::Uri("https://x/one.mkv".into());
    let second = MediaSource::Uri("https://x/two.mkv".into());
    h.controller
        .load_playlist_and_play(vec![first.clone(), second.clone()], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("one.mkv", 100.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 12.5,
            duration: 100.0,
        });
    let _ = h.drain_commands();

    // Auto-label falls back to the timestamp when no chapter title applies.
    let events = h.controller.add_bookmark(None);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.controller.snapshot().bookmarks.len(), 1);
    let bookmark = h.controller.snapshot().bookmarks[0].clone();
    assert_eq!(bookmark.label, "Bookmark at 0:12");
    assert!((bookmark.position_secs - 12.5).abs() < 1e-9);

    // Inside a named chapter the chapter title is used as the label.
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 5.0,
            duration: 100.0,
        });
    h.controller.add_bookmark(None);
    let bookmarks = h.controller.snapshot().bookmarks.clone();
    assert_eq!(bookmarks.len(), 2);
    assert_eq!(bookmarks[0].label, "Intro");
    assert!((bookmarks[0].position_secs - 5.0).abs() < 1e-9);
    assert_eq!(bookmarks[1].label, "Bookmark at 0:12");

    // Explicit labels are trimmed; storing persists to the DB.
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 45.0,
            duration: 100.0,
        });
    h.controller.add_bookmark(Some("  Chorus  ".into()));
    let bookmarks = h.controller.snapshot().bookmarks.clone();
    assert_eq!(bookmarks.len(), 3);
    assert_eq!(bookmarks[2].label, "Chorus");
    assert!((bookmarks[2].position_secs - 45.0).abs() < 1e-9);
    assert_eq!(
        h.controller
            .db()
            .list_bookmarks(&first.storage_uri())
            .unwrap()
            .len(),
        3
    );

    let events = h.controller.jump_to_bookmark(bookmarks[1].id);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(12.5)));
    assert_eq!(h.controller.snapshot().position, 12.5);
    assert!(events.iter().any(
        |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("Bookmark"))
    ));
    let events = h.controller.jump_to_bookmark(9999);
    assert!(events.iter().any(
        |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("not found"))
    ));

    let events = h.controller.rename_bookmark(bookmarks[1].id, "Opening");
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.controller.snapshot().bookmarks[1].label, "Opening");
    let events = h.controller.rename_bookmark(bookmarks[1].id, "   ");
    assert!(
        events.iter().any(
            |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("empty"))
        )
    );
    h.controller.rename_bookmark(bookmarks[0].id, "Checkpoint");

    // Switching tracks reloads that track's bookmarks.
    h.controller.rename_bookmark(bookmarks[2].id, "Finale");
    h.controller.play_index(1);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("two.mkv", 80.0, false)));
    assert!(h.controller.snapshot().bookmarks.is_empty());
    h.controller.play_index(0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("one.mkv", 100.0, true)));
    let orders: Vec<String> = h
        .controller
        .snapshot()
        .bookmarks
        .iter()
        .map(|b| b.label.clone())
        .collect();
    assert_eq!(orders, vec!["Checkpoint", "Opening", "Finale"]);

    let third = MediaSource::Uri("https://x/three.mkv".into());
    let third_uri = third.storage_uri();
    h.controller
        .db()
        .add_bookmark(&third_uri, 30.0, "Third only")
        .unwrap();
    h.controller.load_playlist_and_play(vec![third.clone()], 0);
    let labels: Vec<String> = h
        .controller
        .snapshot()
        .bookmarks
        .iter()
        .map(|b| b.label.clone())
        .collect();
    assert_eq!(labels, vec!["Third only"]);
    let events = h.controller.delete_bookmark(9999);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.controller.snapshot().bookmarks.len(), 1);
    let bookmark_id = h.controller.snapshot().bookmarks[0].id;
    h.controller.delete_bookmark(bookmark_id);
    assert!(h.controller.snapshot().bookmarks.is_empty());

    // Toggling the seek thumbnail preference updates config.
    let events = h.controller.set_seek_thumbnails(false);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(!h.controller.config().seek_thumbnails);
    assert!(
        events
            .iter()
            .any(|e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("off")))
    );
}

#[test]
fn bookmark_notes_update_clear_reject_unknown_and_export() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://x/notes.mkv".into());
    let uri = source.storage_uri();
    h.controller.load_playlist_and_play(vec![source], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "notes.mkv",
            100.0,
            true,
        )));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 10.0,
            duration: 100.0,
        });
    let _ = h.drain_commands();

    h.controller.set_ab_loop(Some(10.0), Some(20.0));
    h.controller.add_segment_bookmark(Some("  Drill  ".into()));
    let bookmark = h.controller.snapshot().bookmarks[0].clone();
    assert_eq!(bookmark.label, "Drill");
    assert_eq!(bookmark.note, "");
    let id = bookmark.id;

    // Updating a note refreshes the snapshot, persists to SQLite and reaches exports.
    let events = h.controller.set_bookmark_note(id, "  First note  ");
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::BookmarkNoteUpdated)))
    );
    assert_eq!(h.controller.snapshot().bookmarks[0].note, "First note");
    assert_eq!(
        h.controller.db().list_bookmarks(&uri).unwrap()[0].note,
        "First note"
    );
    for format in crate::BookmarkExportFormat::ALL {
        let exported = crate::export_bookmarks(format, "Notes", &h.controller.snapshot().bookmarks);
        assert!(
            exported.contains("First note"),
            "{format:?} export missing updated note: {exported}"
        );
    }

    // Clearing a note stores an empty string and removes it from exports.
    let events = h.controller.set_bookmark_note(id, "   ");
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.controller.snapshot().bookmarks[0].note, "");
    assert_eq!(h.controller.db().list_bookmarks(&uri).unwrap()[0].note, "");
    for format in crate::BookmarkExportFormat::ALL {
        let exported = crate::export_bookmarks(format, "Notes", &h.controller.snapshot().bookmarks);
        assert!(
            !exported.contains("First note"),
            "{format:?} export kept cleared note: {exported}"
        );
    }

    // The modal save path updates label and note together.
    let events = h
        .controller
        .update_bookmark(id, "  Drill 2  ", "  Second note  ");
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::BookmarkUpdated)))
    );
    let saved = h.controller.db().list_bookmarks(&uri).unwrap()[0].clone();
    assert_eq!(saved.label, "Drill 2");
    assert_eq!(saved.note, "Second note");
    assert_eq!(h.controller.snapshot().bookmarks[0], saved);
    for format in crate::BookmarkExportFormat::ALL {
        let exported = crate::export_bookmarks(format, "Notes", &h.controller.snapshot().bookmarks);
        assert!(exported.contains("Drill 2"));
        assert!(exported.contains("Second note"));
    }

    // Empty labels are rejected without partially changing label or note.
    let before = h.controller.snapshot().bookmarks[0].clone();
    let events = h.controller.update_bookmark(id, "   ", "Should not save");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::BookmarkLabelEmpty)))
    );
    assert_eq!(h.controller.snapshot().bookmarks[0], before);
    assert_eq!(h.controller.db().list_bookmarks(&uri).unwrap()[0], before);

    // Unknown ids return a localized OSD error without changing state.
    let events = h.controller.set_bookmark_note(9999, "Ghost note");
    assert_eq!(
        events,
        vec![ControllerEvent::Osd(OsdMessage::BookmarkNotFound)]
    );
    let events = h.controller.update_bookmark(9999, "Ghost", "Ghost note");
    assert_eq!(
        events,
        vec![ControllerEvent::Osd(OsdMessage::BookmarkNotFound)]
    );
    assert_eq!(h.controller.snapshot().bookmarks[0], before);
    assert!(
        h.controller
            .db()
            .set_bookmark_note(9999, "Ghost note")
            .is_err()
    );
    assert!(
        h.controller
            .db()
            .update_bookmark(9999, "Ghost", "Ghost note")
            .is_err()
    );
}

#[test]
fn screenshot_controller_and_events() {
    let dir = tempfile::tempdir().unwrap();
    let mut cfg = config();
    cfg.screenshots.directory = Some(dir.path().to_path_buf());
    cfg.screenshots.format = crate::backend::ScreenshotFormat::Png;
    let mut h = Harness::new(cfg);
    let events = h.controller.take_screenshot(ScreenshotMode::Subtitles);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(_)))
    );
    assert!(h.take_command().is_none());

    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    let _ = h.drain_commands();
    h.controller.take_screenshot(ScreenshotMode::Video);
    let command = h.take_command().unwrap();
    let first_path = match command {
        PlaybackCommand::TakeScreenshot { path, mode } => {
            assert_eq!(mode, ScreenshotMode::Video);
            assert_eq!(path.parent(), Some(dir.path()));
            assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("png"));
            assert!(
                path.file_name()
                    .unwrap()
                    .to_string_lossy()
                    .starts_with("movie")
            );
            path
        }
        other => panic!("expected TakeScreenshot, got {other:?}"),
    };
    // A second request in the same second must reserve a distinct path even
    // before the backend writes the first screenshot.
    h.controller.take_screenshot(ScreenshotMode::Video);
    let second_path = match h.take_command().unwrap() {
        PlaybackCommand::TakeScreenshot { path, .. } => path,
        other => panic!("expected TakeScreenshot, got {other:?}"),
    };
    assert_ne!(first_path, second_path);
    assert!(first_path.is_file());
    assert!(second_path.is_file());

    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::ScreenshotSaved(PathBuf::from(
            "/tmp/shot.png",
        )));
    assert!(events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Screenshot saved"))
        ));
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::ScreenshotFailed("boom".into()));
    assert!(events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Screenshot failed"))
        ));
}

#[test]
fn history_deletion_through_controller() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://x/song.mp3".into());
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("song", 200.0, false)));
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("song", 200.0, false)));
    let _ = source;
    // MediaLoaded without a loaded source records nothing.
    assert!(h.controller.history(10).is_empty());

    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/song.mp3".into())], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "song.mp3", 200.0, false,
        )));
    let history = h.controller.history(10);
    assert_eq!(history.len(), 1);
    let uri = history[0].uri.clone();
    let events = h.controller.delete_history(&uri);
    assert_eq!(events, vec![ControllerEvent::HistoryChanged]);
    assert!(h.controller.history(10).is_empty());
    let events = h.controller.clear_history();
    assert_eq!(events, vec![ControllerEvent::HistoryChanged]);
}
#[test]
fn favorite_toggle_syncs_snapshot_and_remove_clears_it() {
    let dir = tempfile::tempdir().unwrap();
    let file = media_file(dir.path(), "clip.mp4");
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(file.clone())], 0);
    assert!(!h.controller.snapshot().is_favorite);
    let events = h.controller.toggle_current_favorite();
    assert!(events.contains(&ControllerEvent::FavoritesChanged));
    assert!(h.controller.snapshot().is_favorite);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("clip.mp4", 30.0, true)));
    assert!(h.controller.snapshot().is_favorite);
    let uri = MediaSource::LocalPath(file).storage_uri();
    assert!(h.controller.db().is_favorite(&uri).unwrap());
    let events = h.controller.remove_favorite(&uri);
    assert!(events.contains(&ControllerEvent::FavoritesChanged));
    assert!(!h.controller.snapshot().is_favorite);
    assert!(!h.controller.db().is_favorite(&uri).unwrap());
    assert_eq!(h.controller.favorites("").len(), 0);

    // Loading another item refreshes favorite state from the database.
    h.controller
        .toggle_favorite(&uri, "clip.mp4", MediaKind::Video);
    assert!(
        h.controller
            .toggle_current_favorite()
            .contains(&ControllerEvent::Osd(OsdMessage::FavoriteRemoved))
    );
}

#[test]
fn appearance_and_network_config_persist_and_send_commands() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut h = Harness::with_config_path(config(), config_path.clone());
    let mut headers = std::collections::BTreeMap::new();
    headers.insert("X-Token".into(), "secret".into());
    let network = NetworkConfig {
        proxy: Some("http://127.0.0.1:8080".into()),
        cache_max_mib: 99999,
        readahead_secs: 1,
        headers,
        ..NetworkConfig::default()
    };
    let events = h.controller.update_network_config(network.clone()).unwrap();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(_)))
    );
    let commands = h.drain_commands();
    assert!(matches!(
        commands.last(),
        Some(PlaybackCommand::UpdateNetworkConfig(config)) if config.cache_max_mib == 1024 && config.readahead_secs == 5
    ));
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.network.cache_max_mib, 1024);
    assert_eq!(persisted.network.readahead_secs, 5);

    let appearance = AppearanceConfig {
        hud_opacity: 2.0,
        hud_auto_hide_secs: 0.1,
        accent_color: crate::config::AccentColor::Rose,
        language: crate::config::Language::ZhCn,
        ..AppearanceConfig::default()
    };
    h.controller
        .update_appearance_config(appearance.clone())
        .unwrap();
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.appearance.hud_opacity, 0.98);
    assert_eq!(persisted.appearance.hud_auto_hide_secs, 1.0);
    assert_eq!(
        persisted.appearance.accent_color,
        crate::config::AccentColor::Rose
    );
    assert_eq!(persisted.appearance.language, crate::config::Language::ZhCn);
}

#[test]
fn library_controller_scan_and_global_search_merge_sources() {
    let dir = tempfile::tempdir().unwrap();
    let file = media_file(dir.path(), "Night Film.mp4");
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(file.clone())], 0);
    h.controller.create_saved_playlist("Night Mix");
    h.controller
        .open_url("https://example.com/night-stream.m3u8", true);

    let events = h.controller.add_library_folder(dir.path());
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    let folder = h.controller.library_folders().into_iter().next().unwrap();
    let uri = MediaSource::LocalPath(file.clone()).storage_uri();
    let items = vec![ScannedMediaItem {
        uri: uri.clone(),
        title: "Night Film".into(),
        artist: None,
        album: None,
        media_kind: MediaKind::Video,
        duration_secs: Some(90.0),
        file_size: Some(5),
        modified_at: Some(1),
    }];
    let events = h.controller.apply_library_scan(folder.id, items);
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    assert_eq!(
        h.controller
            .library_items(Some(MediaKind::Video), "night")
            .len(),
        1
    );
    h.controller
        .toggle_favorite(&uri, "Night Film", MediaKind::Video);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Night Film.mp4",
            90.0,
            true,
        )));
    let hits = h.controller.global_search("night");
    assert!(hits.iter().any(|hit| hit.kind == GlobalSearchKind::Queue));
    assert!(hits.iter().any(|hit| hit.kind == GlobalSearchKind::Library));
    assert!(
        hits.iter()
            .any(|hit| hit.kind == GlobalSearchKind::Favorite)
    );
    assert!(hits.iter().any(|hit| hit.kind == GlobalSearchKind::History));
    assert!(
        hits.iter()
            .any(|hit| hit.kind == GlobalSearchKind::SavedPlaylist)
    );
    assert!(h.controller.global_search("   ").is_empty());
    let removed = h.controller.remove_library_folder(folder.id);
    assert!(removed.contains(&ControllerEvent::LibraryChanged));
    assert!(h.controller.library_folders().is_empty());
}

#[test]
fn live_playback_backfills_library_video_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let file = media_file(dir.path(), "clip.mp4");
    let uri = MediaSource::LocalPath(file.clone()).storage_uri();
    let mut h = Harness::new(config());
    let events = h.controller.add_library_folder(dir.path());
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    let folder = h.controller.library_folders().into_iter().next().unwrap();
    let events = h.controller.apply_library_scan(
        folder.id,
        vec![ScannedMediaItem {
            uri: uri.clone(),
            title: "clip".into(),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: None,
            file_size: Some(5),
            modified_at: Some(1),
        }],
    );
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    let missing = h.controller.missing_video_metadata_items(10);
    assert_eq!(missing.len(), 1);
    assert_eq!(missing[0].uri, uri);
    assert_eq!(missing[0].video_width, None);
    assert_eq!(missing[0].video_height, None);

    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(file)], 0);
    let _ = h.drain_commands();

    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "clip.mp4".into(),
            duration_secs: 42.5,
            has_video: true,
            has_audio: true,
            width: Some(1280),
            height: Some(720),
            ..MediaMetadata::default()
        }));
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    let items = h.controller.library_items(Some(MediaKind::Video), "clip");
    assert_eq!(items[0].duration_secs, Some(42.5));
    assert_eq!(items[0].video_width, Some(1280));
    assert_eq!(items[0].video_height, Some(720));
    assert!(h.controller.missing_video_metadata_items(10).is_empty());

    // StatsUpdated refines dimensions without clearing the stored duration.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_width: 1920,
            video_height: 1080,
            ..MediaStats::default()
        }));
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    let items = h.controller.library_items(Some(MediaKind::Video), "clip");
    assert_eq!(items[0].duration_secs, Some(42.5));
    assert_eq!(items[0].video_width, Some(1920));
    assert_eq!(items[0].video_height, Some(1080));

    // Repeating unchanged stats does not emit a redundant library reload.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_width: 1920,
            video_height: 1080,
            ..MediaStats::default()
        }));
    assert!(!events.contains(&ControllerEvent::LibraryChanged));

    // Controller-level updates use the same persistence path and notify once.
    let events = h
        .controller
        .update_video_metadata(&uri, None, Some(3840), Some(2160));
    assert_eq!(events, vec![ControllerEvent::LibraryChanged]);
    assert!(
        h.controller
            .update_video_metadata(&uri, None, Some(3840), Some(2160))
            .is_empty()
    );
    let items = h.controller.library_items(Some(MediaKind::Video), "clip");
    assert_eq!(items[0].video_width, Some(3840));
    assert_eq!(items[0].video_height, Some(2160));
}

#[test]
fn probed_metadata_controller_pages_and_rejects_stale_replaced_rows() {
    let dir = tempfile::tempdir().unwrap();
    let file = media_file(dir.path(), "probed.mp4");
    let uri = MediaSource::LocalPath(file.clone()).storage_uri();
    let mut h = Harness::new(config());
    let events = h.controller.add_library_folder(dir.path());
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    let folder = h.controller.library_folders().into_iter().next().unwrap();
    h.controller.apply_library_scan(
        folder.id,
        vec![ScannedMediaItem {
            uri: uri.clone(),
            title: "probed".into(),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: None,
            file_size: Some(5),
            modified_at: Some(42),
        }],
    );

    let first = h.controller.missing_video_metadata_items_after(1, None);
    assert_eq!(first.len(), 1);
    assert_eq!(first[0].uri, uri);
    assert_eq!(first[0].modified_at, Some(42));
    let cursor = VideoMetadataProbeCursor::after(&first[0]);
    assert!(
        h.controller
            .missing_video_metadata_items_after(1, Some(cursor))
            .is_empty()
    );
    assert!(
        h.controller
            .missing_video_metadata_items_after(0, None)
            .is_empty()
    );

    let (events, outcome) = h
        .controller
        .update_probed_video_metadata(&uri, Some(41), Some(42.0), Some(1280), Some(720))
        .unwrap();
    assert_eq!(outcome, VideoMetadataUpdateOutcome::Stale);
    assert!(events.is_empty());
    assert_eq!(
        h.controller.missing_video_metadata_items_after(1, None)[0].duration_secs,
        None
    );

    let (events, outcome) = h
        .controller
        .update_probed_video_metadata(&uri, Some(42), Some(42.0), Some(1280), Some(720))
        .unwrap();
    assert_eq!(outcome, VideoMetadataUpdateOutcome::Updated);
    assert!(events.contains(&ControllerEvent::LibraryChanged));
    let (events, outcome) = h
        .controller
        .update_probed_video_metadata(&uri, Some(42), Some(42.0), Some(1280), Some(720))
        .unwrap();
    assert_eq!(outcome, VideoMetadataUpdateOutcome::Unchanged);
    assert!(events.is_empty());
    assert!(
        h.controller
            .missing_video_metadata_items_after(1, None)
            .is_empty()
    );
    let items = h.controller.library_items(Some(MediaKind::Video), "probed");
    assert_eq!(items[0].duration_secs, Some(42.0));
    assert_eq!(items[0].video_width, Some(1280));
    assert_eq!(items[0].video_height, Some(720));
}

#[test]
fn watch_time_accumulates_while_playing_and_ignores_seeks() {
    let mut state = PlayerState::new(&config());
    let source = MediaSource::Uri("https://example.com/clip.mp4".into());
    let _ = state.begin_load(source, None);
    let _ = state.on_event(PlaybackEvent::MediaLoaded(metadata("clip", 300.0, true)));

    // Continuous playback: 3s + 3s = 6s (>= 5s threshold -> flushes RecordWatchTime).
    let e1 = state.on_event(PlaybackEvent::PositionChanged {
        position: 3.0,
        duration: 300.0,
    });
    assert!(
        !e1.iter()
            .any(|e| matches!(e, StateEffect::RecordWatchTime { .. }))
    );
    let e2 = state.on_event(PlaybackEvent::PositionChanged {
        position: 6.0,
        duration: 300.0,
    });
    assert!(e2.iter().any(|e| matches!(
        e,
        StateEffect::RecordWatchTime { delta_secs, .. } if (*delta_secs - 6.0).abs() < 1e-6
    )));

    // Large jump (> 15s) is ignored as a seek and does not inflate watch time.
    let e3 = state.on_event(PlaybackEvent::PositionChanged {
        position: 100.0,
        duration: 300.0,
    });
    assert!(
        !e3.iter()
            .any(|e| matches!(e, StateEffect::RecordWatchTime { .. }))
    );

    // Explicit note_seek + backward jump also ignored.
    state.note_seek(20.0);
    let e4 = state.on_event(PlaybackEvent::PositionChanged {
        position: 22.0,
        duration: 300.0,
    });
    assert!(
        !e4.iter()
            .any(|e| matches!(e, StateEffect::RecordWatchTime { .. }))
    );

    // Pausing flushes the 2.0s pending delta.
    let e5 = state.on_event(PlaybackEvent::StateChanged(PlaybackStatus::Paused));
    assert!(e5.iter().any(|e| matches!(
        e,
        StateEffect::RecordWatchTime { delta_secs, .. } if (*delta_secs - 2.0).abs() < 1e-6
    )));

    // Position changes while paused do not accumulate watch time.
    let _ = state.on_event(PlaybackEvent::PositionChanged {
        position: 26.0,
        duration: 300.0,
    });
    assert!(state.flush_watch_time_effect().is_none());
}

#[test]
fn sleep_timer_countdown_extend_cancel_and_expiry_actions() {
    let mut h = Harness::new(config());
    h.controller.load_playlist_and_play(
        vec![
            MediaSource::Uri("https://example.com/a.mp4".into()),
            MediaSource::Uri("https://example.com/b.mp4".into()),
        ],
        0,
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("a", 120.0, true)));
    let _ = h.drain_commands();

    // Set 60s Pause timer, tick 20s, extend by 30s -> 70s remaining.
    let _ = h.controller.set_sleep_timer(
        SleepTimerMode::Duration { remaining_secs: 60 },
        SleepTimerAction::Pause,
    );
    assert!(h.controller.snapshot().sleep_timer.is_active());
    let (events, should_quit) = h.controller.tick_sleep_timer(20);
    assert!(!should_quit);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(
        h.controller.snapshot().sleep_timer.mode,
        SleepTimerMode::Duration { remaining_secs: 40 }
    );
    let _ = h.controller.extend_sleep_timer(30);
    assert_eq!(
        h.controller.snapshot().sleep_timer.mode,
        SleepTimerMode::Duration { remaining_secs: 70 }
    );

    // Cancel clears the timer cleanly.
    let _ = h.controller.cancel_sleep_timer();
    assert!(!h.controller.snapshot().sleep_timer.is_active());

    // Expire with Pause action: pauses playback and clears timer.
    let _ = h.controller.set_sleep_timer(
        SleepTimerMode::Duration { remaining_secs: 5 },
        SleepTimerAction::Pause,
    );
    let (events, should_quit) = h.controller.tick_sleep_timer(5);
    assert!(!should_quit);
    assert!(!h.controller.snapshot().sleep_timer.is_active());
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    assert_eq!(h.take_command(), Some(PlaybackCommand::Pause));
    assert!(
        events.iter().any(
            |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("paused"))
        )
    );

    // Expire with Quit action: returns should_quit = true and SleepTimerTriggeredQuit.
    let _ = h.controller.set_sleep_timer(
        SleepTimerMode::Duration { remaining_secs: 3 },
        SleepTimerAction::Quit,
    );
    let (events, should_quit) = h.controller.tick_sleep_timer(4);
    assert!(should_quit);
    assert!(!h.controller.snapshot().sleep_timer.is_active());
    assert!(events.contains(&ControllerEvent::SleepTimerTriggeredQuit));
}

#[test]
fn sleep_timer_end_of_file_intercepts_auto_advance() {
    let mut h = Harness::new(config());
    h.controller.load_playlist_and_play(
        vec![
            MediaSource::Uri("https://example.com/1.mp4".into()),
            MediaSource::Uri("https://example.com/2.mp4".into()),
        ],
        0,
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 60.0, true)));
    let _ = h.drain_commands();

    // EOF with Pause suppresses AutoAdvance to track 2 and sends Pause.
    let _ = h
        .controller
        .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Pause);
    let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(!h.controller.snapshot().sleep_timer.is_active());
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    let cmds = h.drain_commands();
    assert!(cmds.contains(&PlaybackCommand::Pause));
    assert!(
        !cmds
            .iter()
            .any(|cmd| matches!(cmd, PlaybackCommand::Load { .. })),
        "EOF sleep timer must suppress auto-advance"
    );
    assert!(events.iter().any(
        |e| matches!(e, ControllerEvent::Osd(m) if m.to_english_string().contains("end of file"))
    ));

    // EOF with Quit emits SleepTimerTriggeredQuit and suppresses AutoAdvance.
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 60.0, true)));
    let _ = h.drain_commands();
    let _ = h
        .controller
        .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Quit);
    let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(!h.controller.snapshot().sleep_timer.is_active());
    assert!(events.contains(&ControllerEvent::SleepTimerTriggeredQuit));
    assert!(
        !h.drain_commands()
            .iter()
            .any(|cmd| matches!(cmd, PlaybackCommand::Load { .. }))
    );
}

#[test]
fn phase_5_av_subtitle_audio_device_and_stats_controller_commands() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut h = Harness::with_config_path(config(), config_path.clone());

    // Zoom & pan adjust + reset.
    let _ = h.controller.adjust_video_zoom(0.5);
    assert_eq!(h.controller.snapshot().video_transform.zoom, 0.5);
    assert_eq!(h.controller.snapshot().video_transform.zoom_percent(), 141);
    let _ = h.controller.adjust_video_pan(0.2, -0.1);
    assert_eq!(h.controller.snapshot().video_transform.pan_x, 0.2);
    assert_eq!(h.controller.snapshot().video_transform.pan_y, -0.1);
    let _ = h.controller.reset_video_zoom();
    assert_eq!(h.controller.snapshot().video_transform.zoom, 0.0);
    let _ = h.controller.reset_video_pan();
    assert!(h.controller.snapshot().video_transform.is_default());

    // Deinterlace & tone mapping persist to config.
    let _ = h.controller.cycle_deinterlace();
    assert_eq!(h.controller.snapshot().deinterlace, DeinterlaceMode::Auto);
    let _ = h.controller.set_tone_mapping(ToneMappingMode::Spline);
    assert_eq!(
        h.controller.snapshot().tone_mapping,
        ToneMappingMode::Spline
    );

    // Live subtitle scale & pos update snapshot + config + send UpdateSubtitleStyle.
    let _ = h.controller.adjust_subtitle_scale(0.25);
    assert_eq!(h.controller.snapshot().subtitle_scale, 1.25);
    let _ = h.controller.adjust_subtitle_pos(-10);
    assert_eq!(h.controller.snapshot().subtitle_pos, 90);
    let _ = h.controller.reset_subtitle_scale();
    assert_eq!(h.controller.snapshot().subtitle_scale, 1.0);
    let _ = h.controller.reset_subtitle_pos();
    assert_eq!(h.controller.snapshot().subtitle_pos, 100);

    // Audio device & loudness normalization.
    let _ = h
        .controller
        .handle_backend_event(PlaybackEvent::AudioDevicesUpdated {
            devices: vec![
                AudioDeviceInfo {
                    name: "auto".into(),
                    description: "Autoselect device".into(),
                },
                AudioDeviceInfo {
                    name: "pipewire/hdmi".into(),
                    description: "HDMI Audio".into(),
                },
            ],
            active: "auto".into(),
        });
    assert_eq!(h.controller.snapshot().audio_devices.len(), 2);
    let _ = h.controller.set_audio_device("pipewire/hdmi");
    assert_eq!(h.controller.snapshot().active_audio_device, "pipewire/hdmi");
    let _ = h
        .controller
        .set_audio_normalization(AudioNormalization::EbuR128);
    assert_eq!(
        h.controller.snapshot().audio_normalization,
        AudioNormalization::EbuR128
    );
    let _ = h.controller.refresh_audio_devices();

    let cmds = h.drain_commands();
    assert!(cmds.contains(&PlaybackCommand::SetDeinterlace(DeinterlaceMode::Auto)));
    assert!(cmds.contains(&PlaybackCommand::SetToneMapping(ToneMappingMode::Spline)));
    assert!(cmds.contains(&PlaybackCommand::SetAudioDevice("pipewire/hdmi".into())));
    assert!(cmds.contains(&PlaybackCommand::SetAudioNormalization(
        AudioNormalization::EbuR128
    )));
    assert!(cmds.contains(&PlaybackCommand::RefreshAudioDevices));

    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.video.deinterlace, DeinterlaceMode::Auto);
    assert_eq!(persisted.video.tone_mapping, ToneMappingMode::Spline);
    assert_eq!(
        persisted.audio.output_device.as_deref(),
        Some("pipewire/hdmi")
    );
    assert_eq!(persisted.audio.normalization, AudioNormalization::EbuR128);

    // Watch stats controller accessors & reset.
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/stats.mp4".into())],
        0,
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("stats", 120.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 6.0,
            duration: 120.0,
        });
    let summary = h.controller.playback_stats();
    assert!((summary.total_watch_secs - 6.0).abs() < 1e-6);
    assert_eq!(summary.total_plays, 1);
    let reset_events = h.controller.reset_watch_stats();
    assert!(reset_events.contains(&ControllerEvent::HistoryChanged));
    let cleared = h.controller.playback_stats();
    assert_eq!(cleared.total_watch_secs, 0.0);
    assert_eq!(cleared.total_plays, 0);
}

#[test]
fn phase_6_smart_chapter_skip_prompt_dismiss_skip_and_reset() {
    let mut h = Harness::new(config());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/a.mp4".into())],
        0,
    );
    h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("A", 120.0, true)));
    h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
    let prompt = h
        .controller
        .snapshot()
        .active_skip_prompt
        .clone()
        .expect("intro prompt");
    assert_eq!(prompt.chapter_index, 0);
    assert_eq!(prompt.kind, ChapterSkipKind::Intro);
    assert_eq!(prompt.chapter_title, "Intro");
    assert_eq!(prompt.target_secs, Some(30.0));

    let events = h.controller.dismiss_skip_prompt();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(h.controller.snapshot().active_skip_prompt.is_none());

    // Re-entering the dismissed chapter in the same file must not re-prompt.
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(1)));
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(0)));
    assert!(h.controller.snapshot().active_skip_prompt.is_none());

    // Switching media resets the dismissed/auto-skipped sets.
    h.controller
        .open_source(MediaSource::Uri("https://example.com/b.mp4".into()));
    h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("B", 120.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
    assert!(h.controller.snapshot().active_skip_prompt.is_some());

    h.drain_commands();
    let events = h.controller.skip_active_chapter();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Notice(_)))
    );
    assert!(h.controller.snapshot().active_skip_prompt.is_none());
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SeekAbsolute(30.0))
    );

    let off = ChapterSkipConfig {
        mode: SkipChapterMode::Off,
        ..ChapterSkipConfig::default()
    };
    let events = h.controller.update_chapter_skip_config(off);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(h.controller.snapshot().active_skip_prompt.is_none());
}

#[test]
fn phase_6_auto_skip_does_not_loop_on_manual_seek_back_and_handles_outro() {
    let mut cfg = config();
    cfg.chapter_skip.mode = SkipChapterMode::AutoSkip;
    let mut h = Harness::new(cfg);
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/a.mp4".into())],
        0,
    );
    h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("A", 120.0, true)));
    h.drain_commands();
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Notice(_)))
    );
    assert!(h.controller.snapshot().active_skip_prompt.is_none());
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SeekAbsolute(30.0))
    );

    // Manual seek back into the already auto-skipped intro must not retrigger.
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(1)));
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(0)));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Notice(_)))
    );
    assert!(h.drain_commands().is_empty());

    // Final outro seeks near the end instead of looping when the queue has
    // only one item.
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(2)));
    let commands = h.drain_commands();
    assert!(commands.iter().any(
        |command| matches!(command, PlaybackCommand::SeekAbsolute(position) if (position - 119.75).abs() < 1e-6)
    ));
    // Seeking back again is ignored (per-file auto-skip guard).
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(0)));
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(2)));
    assert!(h.drain_commands().is_empty());
}

#[test]
fn phase_6_auto_skip_final_outro_advances_multi_item_queue() {
    let mut cfg = config();
    cfg.chapter_skip.mode = SkipChapterMode::AutoSkip;
    let mut h = Harness::new(cfg);
    h.controller.load_playlist_and_play(
        vec![
            MediaSource::Uri("https://example.com/first.mp4".into()),
            MediaSource::Uri("https://example.com/second.mp4".into()),
        ],
        0,
    );
    h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("first", 120.0, true)));
    h.drain_commands();
    let chapters = vec![ChapterInfo {
        index: 0,
        title: "Ending".into(),
        start_secs: 0.0,
    }];
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(chapters));
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Notice(_)))
    );
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert!(h.drain_commands().iter().any(|command| matches!(
        command,
        PlaybackCommand::Load { source: MediaSource::Uri(uri), .. }
            if uri == "https://example.com/second.mp4"
    )));
}

#[test]
fn phase_6_controller_shader_stack_presets_enhancements_subtitles_and_languages() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut h = Harness::with_config_path(config(), config_path.clone());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/a.mp4".into())],
        0,
    );
    h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("A", 120.0, true)));
    h.drain_commands();

    let events = h.controller.toggle_deband();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(h.controller.snapshot().deband);
    assert_eq!(h.drain_commands(), vec![PlaybackCommand::SetDeband(true)]);

    h.controller.toggle_interpolation();
    assert!(h.controller.snapshot().interpolation);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetInterpolation(true)]
    );

    h.controller.add_shader("/tmp/a.glsl");
    assert_eq!(h.controller.snapshot().active_shaders, vec!["/tmp/a.glsl"]);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetGlslShaders(vec![PathBuf::from(
            "/tmp/a.glsl"
        )])]
    );
    h.controller.add_shader("/tmp/b.hook");
    assert_eq!(
        h.controller.snapshot().active_shaders,
        vec!["/tmp/a.glsl", "/tmp/b.hook"]
    );
    h.drain_commands();
    h.controller.move_shader_up(1);
    assert_eq!(
        h.controller.snapshot().active_shaders,
        vec!["/tmp/b.hook", "/tmp/a.glsl"]
    );
    h.controller.move_shader_down(0);
    assert_eq!(
        h.controller.snapshot().active_shaders,
        vec!["/tmp/a.glsl", "/tmp/b.hook"]
    );
    h.controller.reorder_shader(0, 1);
    assert_eq!(
        h.controller.snapshot().active_shaders,
        vec!["/tmp/b.hook", "/tmp/a.glsl"]
    );
    h.drain_commands();
    h.controller.remove_shader("/tmp/a.glsl");
    assert_eq!(h.controller.snapshot().active_shaders, vec!["/tmp/b.hook"]);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetGlslShaders(vec![PathBuf::from(
            "/tmp/b.hook"
        )])]
    );
    let invalid = h.controller.add_shader("/tmp/c.txt");
    assert!(
        invalid
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(_)))
    );
    assert_eq!(h.controller.snapshot().active_shaders, vec!["/tmp/b.hook"]);

    let events = h.controller.save_shader_preset("  Animes  ");
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(_)))
    );
    assert_eq!(h.controller.config().video.shader_presets.len(), 1);
    assert_eq!(h.controller.config().video.shader_presets[0].name, "Animes");
    h.controller.clear_shaders();
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SetGlslShaders(Vec::new()))
    );
    assert!(h.controller.snapshot().active_shaders.is_empty());
    h.controller.apply_shader_preset("animes");
    assert_eq!(h.controller.snapshot().active_shaders, vec!["/tmp/b.hook"]);
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SetGlslShaders(vec![PathBuf::from(
                "/tmp/b.hook"
            )]))
    );
    h.controller.delete_shader_preset("Animes");
    assert!(h.controller.config().video.shader_presets.is_empty());

    h.controller.set_subtitle_visibility(false);
    assert!(!h.controller.snapshot().subtitle_visible);
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SetSubtitleVisibility(false))
    );
    h.controller.toggle_subtitle_visibility();
    assert!(h.controller.snapshot().subtitle_visible);
    h.drain_commands();
    h.controller.seek_prev_subtitle();
    assert_eq!(h.drain_commands(), vec![PlaybackCommand::SeekSubtitle(-1)]);
    h.controller.seek_next_subtitle();
    assert_eq!(h.drain_commands(), vec![PlaybackCommand::SeekSubtitle(1)]);

    h.controller
        .set_preferred_languages(" JA, zh,ja ", "zh, CHS, zh");
    assert_eq!(h.controller.config().audio.preferred_languages, "ja,zh");
    assert_eq!(
        h.controller.config().subtitles.preferred_languages,
        "zh,chs"
    );
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetPreferredLanguages {
            audio: "ja,zh".into(),
            subtitle: "zh,chs".into(),
        }]
    );
    assert!(h.controller.snapshot().deband);
    assert!(h.controller.snapshot().interpolation);
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.audio.preferred_languages, "ja,zh");
    assert_eq!(persisted.subtitles.preferred_languages, "zh,chs");
    assert!(persisted.video.deband);
    assert!(persisted.video.interpolation);
}

#[test]
fn phase_6_controller_queue_sort_reverse_and_deduplicate_persist() {
    let mut h = Harness::new(config());
    h.controller.load_playlist_and_play(
        vec![
            MediaSource::Uri("https://example.com/z.mp4".into()),
            MediaSource::Uri("https://example.com/a.mp4".into()),
            MediaSource::Uri("https://example.com/z.mp4".into()),
        ],
        0,
    );
    h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("z.mp4", 60.0, true)));
    h.drain_commands();

    let events = h.controller.sort_queue(QueueSortBy::TitleAsc);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().items()[0].title, "a.mp4");
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(h.controller.playlist().current().unwrap().title, "z.mp4");
    let (saved, cursor) = h.controller.db().load_queue().unwrap();
    assert_eq!(saved.len(), 3);
    assert_eq!(cursor, Some(1));

    let events = h.controller.deduplicate_queue();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("1")))
    );
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(h.controller.playlist().current().unwrap().title, "z.mp4");

    h.controller.reverse_queue();
    assert_eq!(h.controller.playlist().items()[0].title, "z.mp4");
    assert_eq!(h.controller.playlist().current_index(), Some(0));
}

// ------------------------------------------------------------------
// --- Audiophile Engine ---
// ------------------------------------------------------------------

#[test]
fn audiophile_replaygain_gapless_channel_mix_and_custom_eq_presets() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut h = Harness::with_config_path(config(), config_path.clone());

    let events = h.controller.set_replaygain(ReplayGainMode::Album, 99.0);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::StateChanged))
    );
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetReplayGain {
            mode: ReplayGainMode::Album,
            preamp_db: 12.0,
        })
    );
    assert_eq!(
        h.controller.snapshot().replaygain_mode,
        ReplayGainMode::Album
    );
    assert_eq!(h.controller.snapshot().replaygain_preamp_db, 12.0);

    h.controller.set_replaygain_mode(ReplayGainMode::Track);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetReplayGain {
            mode: ReplayGainMode::Track,
            preamp_db: 12.0,
        })
    );
    h.controller.set_replaygain_preamp(-99.0);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetReplayGain {
            mode: ReplayGainMode::Track,
            preamp_db: -12.0,
        })
    );

    h.controller.set_gapless_audio(GaplessAudioMode::On);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetGaplessAudio(GaplessAudioMode::On))
    );
    assert_eq!(
        h.controller.snapshot().gapless_audio_mode,
        GaplessAudioMode::On
    );

    h.controller
        .set_audio_channel_mix(AudioChannelMix::NightMode);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::SetAudioChannelMix(
            AudioChannelMix::NightMode
        ))
    );
    assert_eq!(
        h.controller.snapshot().audio_channel_mix,
        AudioChannelMix::NightMode
    );

    let custom_bands = [1.0, 2.0, 3.0, 4.0, 5.0, -1.0, -2.0, -3.0, -4.0, -5.0];
    h.controller.set_audio_equalizer(AudioEqualizer {
        enabled: true,
        preset: AudioEqPreset::Custom,
        bands: custom_bands,
    });
    let _ = h.take_command();
    let events = h.controller.save_custom_eq_preset("  Warm  ");
    assert!(
        events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Warm"))
        )
    );
    assert_eq!(h.controller.config().audio.eq_presets.len(), 1);
    assert_eq!(h.controller.config().audio.eq_presets[0].name, "Warm");
    assert_eq!(
        h.controller.config().audio.eq_presets[0].bands,
        custom_bands
    );

    h.controller.set_audio_eq_preset(AudioEqPreset::Flat);
    let _ = h.take_command();
    h.controller.apply_custom_eq_preset("warm");
    let command = h.take_command().unwrap();
    assert!(matches!(
        command,
        PlaybackCommand::SetAudioEqualizer(eq)
            if eq.preset == AudioEqPreset::Custom && eq.bands == custom_bands
    ));

    // Saving an explicit empty name generates a unique preset name.
    h.controller.save_custom_eq_preset("");
    assert_eq!(h.controller.config().audio.eq_presets.len(), 2);
    let generated = h.controller.config().audio.eq_presets[1].name.clone();
    assert!(generated.starts_with("Custom Preset"));
    assert!(h
        .controller
        .apply_custom_eq_preset("does-not-exist")
        .iter()
        .any(|event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("not found"))));
    h.controller.delete_custom_eq_preset("WARM");
    assert_eq!(h.controller.config().audio.eq_presets.len(), 1);
    assert_eq!(h.controller.config().audio.eq_presets[0].name, generated);
    h.controller.delete_custom_eq_preset("WARM");

    h.controller.set_crossfade_secs(99.0);
    assert_eq!(h.controller.snapshot().crossfade_secs, 12.0);
    assert_eq!(h.controller.config().audio.crossfade_secs, 12.0);

    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.audio.replaygain_mode, ReplayGainMode::Track);
    assert_eq!(persisted.audio.replaygain_preamp_db, -12.0);
    assert_eq!(persisted.audio.gapless_audio_mode, GaplessAudioMode::On);
    assert_eq!(persisted.audio.channel_mix, AudioChannelMix::NightMode);
    assert_eq!(persisted.audio.crossfade_secs, 12.0);
    assert_eq!(persisted.audio.eq_presets.len(), 1);
    assert_eq!(persisted.audio.eq_presets[0].name, generated);
}

#[test]
fn cue_sheet_open_expands_tracks_and_advances_at_end_boundary() {
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("album.flac");
    std::fs::write(&audio, b"fake").unwrap();
    let cue_path = dir.path().join("album.cue");
    std::fs::write(
        &cue_path,
        "PERFORMER \"Album Artist\"\nTITLE \"Album Title\"\nFILE \"album.flac\" WAVE\n\
         TRACK 01 AUDIO\nTITLE \"Track One\"\nINDEX 01 00:00:00\n\
         TRACK 02 AUDIO\nTITLE \"Track Two\"\nINDEX 01 01:00:00\n\
         TRACK 03 AUDIO\nTITLE \"Track Three\"\nINDEX 01 02:30:37\n",
    )
    .unwrap();
    let canonical_cue = std::fs::canonicalize(&cue_path).unwrap();
    let canonical_audio = std::fs::canonicalize(&audio).unwrap();

    let mut h = Harness::new(config());
    let events = h
        .controller
        .open_source(MediaSource::LocalPath(canonical_cue));
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 3);
    let items = h.controller.playlist().items().to_vec();
    assert_eq!(items[0].title, "Track One");
    assert_eq!(
        items[0].source,
        MediaSource::LocalPath(canonical_audio.clone())
    );
    assert_eq!(items[0].start_secs, Some(0.0));
    assert_eq!(items[0].end_secs, Some(60.0));
    assert_eq!(items[1].start_secs, Some(60.0));
    assert!((items[1].end_secs.unwrap() - (150.0 + 37.0 / 75.0)).abs() < 1e-6);
    assert_eq!(items[2].end_secs, None);

    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::Load {
        source: MediaSource::LocalPath(canonical_audio.clone()),
        start_position_secs: None,
    }));
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            240.0,
            false,
        )));
    let _ = h.drain_commands();

    // Reaching the first track's end_secs transitions seamlessly to the next
    // queue range without reloading or seeking the backing file.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 60.0,
            duration: 240.0,
        });
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    let commands = h.drain_commands();
    assert!(
        commands.is_empty(),
        "contiguous cue advance must not send Load or SeekAbsolute, got {commands:?}"
    );
    assert_eq!(h.controller.snapshot().title, "Track Two");
    assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));
    assert_eq!(h.controller.snapshot().track_range_end, items[1].end_secs);
    assert_eq!(h.controller.snapshot().display_position(), 0.0);
    assert_eq!(h.controller.snapshot().position, 60.0);

    // A duplicate position tick at the boundary must not skip another track.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 61.0,
            duration: 240.0,
        });
    assert!(!events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    let _ = canonical_audio;
}

#[test]
fn crossfade_gain_ramps_and_bypasses_video_repeat_one_and_cue() {
    assert_eq!(crossfade_gain(50.0, 100.0, 4.0), 1.0);
    assert_eq!(crossfade_gain(0.0, 100.0, 4.0), 0.0);
    assert_eq!(crossfade_gain(100.0, 100.0, 4.0), 0.0);
    assert_eq!(crossfade_gain(50.0, 100.0, 0.0), 1.0);
    assert_eq!(crossfade_gain(0.0, 0.0, 4.0), 1.0);
    let early = crossfade_gain(1.0, 100.0, 4.0);
    let middle = crossfade_gain(2.0, 100.0, 4.0);
    assert!(early < middle && middle < 1.0);
    let late = crossfade_gain(99.0, 100.0, 4.0);
    assert!((late - 0.25).abs() < 1e-6);

    // Audio-only track emits fade-in and fade-out commands.
    let mut cfg = config();
    cfg.audio.crossfade_secs = 4.0;
    let mut h = Harness::new(cfg.clone());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/audio.flac".into())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("audio", 100.0, false)));
    let commands = h.drain_commands();
    assert!(
        commands.iter().any(
            |command| matches!(command, PlaybackCommand::SetCrossfadeGain(gain) if *gain == 0.0)
        ),
        "expected fade-in gain 0, got {commands:?}"
    );
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 50.0,
            duration: 100.0,
        });
    let commands = h.drain_commands();
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetCrossfadeGain(gain) if (*gain - 1.0).abs() < 1e-6)),
        "expected full gain mid-track, got {commands:?}"
    );
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 98.0,
            duration: 100.0,
        });
    let commands = h.drain_commands();
    assert!(commands.iter().any(
        |command| matches!(command, PlaybackCommand::SetCrossfadeGain(gain) if (*gain - 0.5).abs() < 1e-5)
    ));

    // Video tracks bypass crossfade.
    let mut h_video = Harness::new(cfg.clone());
    h_video
        .controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
    let _ = h_video.drain_commands();
    h_video
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    h_video
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 98.0,
            duration: 100.0,
        });
    assert!(
        !h_video
            .drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetCrossfadeGain(_)))
    );

    // RepeatOne bypasses crossfade.
    let mut h_repeat = Harness::new(cfg.clone());
    h_repeat
        .controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/one.flac".into())], 0);
    let _ = h_repeat.drain_commands();
    h_repeat.controller.set_repeat_mode(RepeatMode::RepeatOne);
    let _ = h_repeat.drain_commands();
    h_repeat
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("one", 100.0, false)));
    h_repeat
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 98.0,
            duration: 100.0,
        });
    assert!(
        !h_repeat
            .drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetCrossfadeGain(_)))
    );

    // Contiguous CUE tracks bypass crossfade.
    let mut h_cue = Harness::new(cfg);
    let cue_items = vec![
        PlaylistItem {
            source: MediaSource::Uri("https://x/album.flac".into()),
            title: "Track One".into(),
            duration_secs: Some(50.0),
            start_secs: Some(0.0),
            end_secs: Some(50.0),
        },
        PlaylistItem {
            source: MediaSource::Uri("https://x/album.flac".into()),
            title: "Track Two".into(),
            duration_secs: Some(50.0),
            start_secs: Some(50.0),
            end_secs: Some(100.0),
        },
    ];
    h_cue.controller.open_resolved_items(cue_items, false);
    let _ = h_cue.drain_commands();
    h_cue
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("album", 100.0, false)));
    h_cue
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 49.0,
            duration: 100.0,
        });
    assert!(
        !h_cue
            .drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetCrossfadeGain(_)))
    );
}

#[test]
fn crossfade_gain_resets_on_stop_disable_and_track_change() {
    let mut cfg = config();
    cfg.audio.crossfade_secs = 4.0;
    let mut h = Harness::new(cfg);
    h.controller.load_playlist_and_play(
        vec![
            MediaSource::Uri("https://x/a.flac".into()),
            MediaSource::Uri("https://x/b.flac".into()),
        ],
        0,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("a", 100.0, false)));
    let commands = h.drain_commands();
    assert!(commands.iter().any(
        |command| matches!(command, PlaybackCommand::SetCrossfadeGain(gain) if (*gain - 0.0).abs() < 1e-6)
    ));

    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 98.0,
            duration: 100.0,
        });
    let commands = h.drain_commands();
    assert!(
        commands.iter().any(
            |command| matches!(command, PlaybackCommand::SetCrossfadeGain(gain) if (*gain - 0.5).abs() < 1e-5)
        ),
        "expected fade-out gain, got {commands:?}"
    );

    // Disabling crossfade mid-fade restores full gain immediately.
    h.controller.set_crossfade_secs(0.0);
    let commands = h.drain_commands();
    assert!(
        commands.contains(&PlaybackCommand::SetCrossfadeGain(1.0)),
        "expected full-gain reset, got {commands:?}"
    );

    // Re-enabling at the end of the track applies the fade, then changing
    // tracks resets gain before the new Load command.
    h.controller.set_crossfade_secs(4.0);
    let commands = h.drain_commands();
    assert!(commands.iter().any(
        |command| matches!(command, PlaybackCommand::SetCrossfadeGain(gain) if (*gain - 0.5).abs() < 1e-5)
    ));
    h.controller.next_track();
    let commands = h.drain_commands();
    let reset_index = commands
        .iter()
        .position(|command| matches!(command, PlaybackCommand::SetCrossfadeGain(gain) if (*gain - 1.0).abs() < 1e-6))
        .expect("track change should reset crossfade gain");
    let load_index = commands
        .iter()
        .position(|command| matches!(command, PlaybackCommand::Load { .. }))
        .expect("track change should load next item");
    assert!(
        reset_index < load_index,
        "gain reset must precede Load: {commands:?}"
    );

    // Stopping mid-fade restores full gain.
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("b", 100.0, false)));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 98.0,
            duration: 100.0,
        });
    let commands = h.drain_commands();
    assert!(commands.iter().any(
        |command| matches!(command, PlaybackCommand::SetCrossfadeGain(gain) if (*gain - 0.5).abs() < 1e-5)
    ));
    h.controller.stop();
    let commands = h.drain_commands();
    assert!(
        commands.contains(&PlaybackCommand::SetCrossfadeGain(1.0)),
        "stop should reset crossfade gain, got {commands:?}"
    );
}

#[test]
fn visualizer_mode_updates_send_backend_commands() {
    use crate::visualizer::VisualizerMode;

    let mut h = Harness::new(config());
    let _ = h.drain_commands();

    h.controller.set_visualizer_mode(VisualizerMode::Off);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetVisualizerEnabled(false)]
    );
    h.controller.set_visualizer_mode(VisualizerMode::Waveform);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetVisualizerEnabled(true)]
    );
    h.controller.set_visualizer_mode(VisualizerMode::Waveform);
    assert!(h.drain_commands().is_empty());

    let mut appearance = h.controller.config().appearance.clone();
    appearance.visualizer_mode = VisualizerMode::Off;
    h.controller.update_appearance_config(appearance).unwrap();
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetVisualizerEnabled(false)]
    );

    let mut next = h.controller.config().clone();
    next.appearance.visualizer_mode = VisualizerMode::SpectrumBars;
    h.controller.update_config(next).unwrap();
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetVisualizerEnabled(true)));

    let unchanged = h.controller.config().clone();
    h.controller.update_config(unchanged).unwrap();
    assert!(
        !h.drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetVisualizerEnabled(_)))
    );
}

// Subtitle Study Tools
// ------------------------------------------------------------------

#[test]
fn subtitle_study_transcript_sentence_repeat_encoding_and_delay_writeback() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "study.mp4");
    let srt = dir.path().join("study.srt");
    std::fs::write(
        &srt,
        "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:05,000 --> 00:00:06,000\nWorld\n",
    )
    .unwrap();
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "study.mp4",
            120.0,
            true,
        )));
    let _ = h.drain_commands();
    h.controller.add_external_subtitle(srt.clone());
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::AddExternalSubtitle(srt.clone()))
    );
    assert!(
        h.controller.subtitle_document().is_none(),
        "manual add must wait for libmpv track info"
    );
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(20, Some(&srt), true)],
        });
    assert_eq!(h.controller.subtitle_document().unwrap().cues.len(), 2);
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 1.2,
            duration: 120.0,
        });
    assert_eq!(h.controller.active_subtitle_cue_index(), Some(0));

    let events = h.controller.toggle_sentence_repeat();
    assert!(h.controller.snapshot().sentence_repeat);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Sentence repeat")))
    );
    let commands = h.drain_commands();
    assert_eq!(commands.len(), 1);
    match &commands[0] {
        PlaybackCommand::SetAbLoop {
            a: Some(a),
            b: Some(b),
        } => {
            assert!((a - 1.0).abs() < 1e-6);
            assert!((b - 2.5).abs() < 1e-6);
        }
        other => panic!("unexpected command: {other:?}"),
    }
    let _ = h.controller.toggle_sentence_repeat();
    assert!(!h.controller.snapshot().sentence_repeat);
    assert_eq!(h.controller.snapshot().ab_loop_a, None);
    assert_eq!(h.controller.snapshot().ab_loop_b, None);
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SetAbLoop { a: None, b: None })
    );

    // Delay adjustment + atomic write-back into the external .srt.
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(h.controller.can_save_subtitle_delay());
    let events = h.controller.save_subtitle_delay_to_srt();
    assert!(events.contains(&ControllerEvent::Osd(
        OsdMessage::SubtitleDelaySavedToFile {
            delay: 0.5,
            format: SubtitleFormat::Srt,
            cues: 2,
        }
    )));
    assert_eq!(h.controller.snapshot().subtitle_delay, 0.0);
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetSubtitleDelay(0.0)));
    let saved = std::fs::read_to_string(&srt).unwrap();
    assert!(saved.contains("00:00:01,500 --> 00:00:03,000"));
    assert!(saved.contains("00:00:05,500 --> 00:00:06,500"));
    assert!((h.controller.subtitle_document().unwrap().cues[0].start_secs - 1.5).abs() < 1e-6);
    assert!(!h.controller.can_save_subtitle_delay());

    // Manual encoding override reloads the external subtitle parser.
    let gbk_srt = dir.path().join("gbk.srt");
    let (gbk_bytes, _, _) = encoding_rs::GB18030.encode("1\n00:00:00,000 --> 00:00:01,000\n你好\n");
    std::fs::write(&gbk_srt, gbk_bytes.as_ref()).unwrap();
    h.controller.add_external_subtitle(gbk_srt.clone());
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(21, Some(&gbk_srt), true)],
        });
    let events = h.controller.set_subtitle_codepage("GBK");
    assert_eq!(h.controller.subtitle_codepage(), "gb18030");
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "你好"
    );
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SetSubtitleCodepage("gb18030".into()))
    );
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("encoding"))
    ));
}

#[test]
fn subtitle_document_revision_tracks_reload_clear_and_same_size_replacement() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "revision.mp4");
    let srt = dir.path().join("revision.srt");
    let content_a = "1\n00:00:01,000 --> 00:00:02,000\nAlpha\n";
    let content_b = "1\n00:00:01,000 --> 00:00:02,000\nBravo\n";
    assert_eq!(content_a.len(), content_b.len());
    std::fs::write(&srt, content_a).unwrap();

    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "revision.mp4",
            120.0,
            true,
        )));
    let initial = h.controller.subtitle_document_revision();
    assert!(h.controller.subtitle_document().is_none());
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(30, Some(&srt), true)],
        });
    let loaded = h.controller.subtitle_document_revision();
    assert_ne!(loaded, initial);
    assert_eq!(h.controller.loaded_subtitle_path(), Some(srt.as_path()));
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Alpha"
    );

    // Syncing the same selected external track does not reparse or bump.
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(30, Some(&srt), true)],
        });
    assert_eq!(h.controller.subtitle_document_revision(), loaded);

    // Same path, same byte length, changed cue text: explicit reload bumps.
    std::fs::write(&srt, content_b).unwrap();
    h.controller.set_subtitle_codepage("utf-8");
    let reloaded = h.controller.subtitle_document_revision();
    assert_ne!(reloaded, loaded);
    assert_eq!(h.controller.loaded_subtitle_path(), Some(srt.as_path()));
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Bravo"
    );

    // Clearing the subtitle bumps revision and removes the document.
    h.controller.set_subtitle_track(None);
    let cleared = h.controller.subtitle_document_revision();
    assert_ne!(cleared, reloaded);
    assert!(h.controller.subtitle_document().is_none());
    assert!(h.controller.loaded_subtitle_path().is_none());
}

#[test]
fn subtitle_transcript_and_delay_writeback_bind_to_selected_mpv_external_track() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "movie.mp4");
    let srt_a = dir.path().join("movie.a.srt");
    let srt_b = dir.path().join("movie.b.srt");
    let content_a = "1\n00:00:01,000 --> 00:00:02,000\nFrom A\n";
    let content_b = "1\n00:00:02,000 --> 00:00:03,000\nFrom B\n";
    std::fs::write(&srt_a, content_a).unwrap();
    std::fs::write(&srt_b, content_b).unwrap();

    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "movie.mp4",
            120.0,
            true,
        )));
    let _ = h.drain_commands();
    // Auto-discovery must not guess the transcript before mpv selects a track.
    assert!(h.controller.subtitle_document().is_none());
    assert!(!h.controller.can_save_subtitle_delay());

    let external_b = subtitle_track_info(12, Some(&srt_b), true);
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![external_b.clone()],
        });
    assert_eq!(h.controller.loaded_subtitle_path(), Some(srt_b.as_path()));
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "From B"
    );
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(h.controller.can_save_subtitle_delay());

    // Switching to an embedded/internal subtitle clears transcript + writeback.
    let internal = subtitle_track_info(10, None, true);
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![internal],
        });
    assert_eq!(h.controller.snapshot().active_subtitle_track, Some(10));
    assert!(h.controller.subtitle_document().is_none());
    assert!(h.controller.loaded_subtitle_path().is_none());
    assert!(!h.controller.can_save_subtitle_delay());
    let before = std::fs::read(&srt_b).unwrap();
    let events = h.controller.save_subtitle_delay_to_srt();
    assert_eq!(
        events,
        vec![ControllerEvent::Osd(OsdMessage::NoExternalSubtitleSelected)]
    );
    assert_eq!(std::fs::read(&srt_b).unwrap(), before);

    // Re-select B, then mpv disables subtitles: transcript + writeback clear.
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![external_b],
        });
    assert_eq!(h.controller.loaded_subtitle_path(), Some(srt_b.as_path()));
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(12, Some(&srt_b), false)],
        });
    assert!(h.controller.subtitle_document().is_none());
    assert!(!h.controller.can_save_subtitle_delay());

    // Manual add also waits for mpv track info; the actually selected external
    // track wins over the added file.
    h.controller.add_external_subtitle(srt_a.clone());
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::AddExternalSubtitle(srt_a.clone()))
    );
    assert!(h.controller.subtitle_document().is_none());
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![
                subtitle_track_info(13, Some(&srt_a), false),
                subtitle_track_info(14, Some(&srt_b), true),
            ],
        });
    assert_eq!(h.controller.loaded_subtitle_path(), Some(srt_b.as_path()));
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "From B"
    );

    // Delay writeback hits the selected external B, never the unselected A.
    h.controller.set_subtitle_delay(1.0);
    let _ = h.drain_commands();
    let events = h.controller.save_subtitle_delay_to_srt();
    assert!(events.contains(&ControllerEvent::Osd(
        OsdMessage::SubtitleDelaySavedToFile {
            delay: 1.0,
            format: SubtitleFormat::Srt,
            cues: 1,
        }
    )));
    assert!(
        std::fs::read_to_string(&srt_b)
            .unwrap()
            .contains("00:00:03,000 --> 00:00:04,000")
    );
    assert_eq!(std::fs::read_to_string(&srt_a).unwrap(), content_a);

    // Disabling explicitly via the controller also clears the transcript.
    h.controller.set_subtitle_track(None);
    let _ = h.drain_commands();
    assert!(h.controller.subtitle_document().is_none());
    assert!(!h.controller.can_save_subtitle_delay());
}

#[test]
fn subtitle_delay_writeback_supports_vtt_ass_ssa_and_rejects_extracted_cache() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "writeback.mp4");
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "writeback.mp4",
            120.0,
            true,
        )));
    let _ = h.drain_commands();

    // WebVTT write-back preserves header/cue settings and reloads the transcript.
    let vtt = dir.path().join("movie.vtt");
    std::fs::write(
        &vtt,
        "WEBVTT\n\nNOTE keep me\n\n00:01.000 --> 00:02.000 align:start\nHello\n",
    )
    .unwrap();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(30, Some(&vtt), true)],
        });
    let _ = h.drain_commands();
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(h.controller.can_save_subtitle_delay());
    let events = h.controller.save_subtitle_delay_to_file();
    assert!(events.contains(&ControllerEvent::Osd(
        OsdMessage::SubtitleDelaySavedToFile {
            delay: 0.5,
            format: SubtitleFormat::Vtt,
            cues: 1,
        }
    )));
    assert_eq!(h.controller.snapshot().subtitle_delay, 0.0);
    assert_eq!(
        std::fs::read_to_string(&vtt).unwrap(),
        "WEBVTT\n\nNOTE keep me\n\n00:01.500 --> 00:02.500 align:start\nHello\n"
    );
    assert!((h.controller.subtitle_document().unwrap().cues[0].start_secs - 1.5).abs() < 1e-6);
    assert!(!h.controller.can_save_subtitle_delay());

    // ASS write-back respects custom Format column order and preserves styles/comments.
    let ass = dir.path().join("movie.ass");
    let ass_original = "[Script Info]\r\nTitle: Demo\r\n[V4+ Styles]\r\nFormat: Name, Fontname\r\nStyle: Default,Arial\r\n[Events]\r\nFormat: End, Start, Style, Text\r\nComment: 0:00:01.00,0:00:02.00,Default,Keep\r\nDialogue: 0:00:03.00,0:00:02.00,Default,{\\b1}Hello{\\b0}\r\n";
    std::fs::write(&ass, ass_original).unwrap();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(31, Some(&ass), true)],
        });
    let _ = h.drain_commands();
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(h.controller.can_save_subtitle_delay());
    let events = h.controller.save_subtitle_delay_to_file();
    assert!(events.contains(&ControllerEvent::Osd(
        OsdMessage::SubtitleDelaySavedToFile {
            delay: 0.5,
            format: SubtitleFormat::Ass,
            cues: 1,
        }
    )));
    let saved_ass = std::fs::read_to_string(&ass).unwrap();
    assert!(saved_ass.contains(
        "Format: End, Start, Style, Text\r\nComment: 0:00:01.00,0:00:02.00,Default,Keep\r\nDialogue: 0:00:03.50,0:00:02.50,Default,{\\b1}Hello{\\b0}\r\n"
    ));
    assert!(
        saved_ass.contains("[V4+ Styles]\r\nFormat: Name, Fontname\r\nStyle: Default,Arial\r\n")
    );

    // SSA write-back works with the default dialogue column layout.
    let ssa = dir.path().join("movie.ssa");
    std::fs::write(
        &ssa,
        "[Events]\nDialogue: 0,0:00:01.00,0:00:02.00,Default,,0,0,0,,Hi\n",
    )
    .unwrap();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(32, Some(&ssa), true)],
        });
    let _ = h.drain_commands();
    h.controller.set_subtitle_delay(0.25);
    let _ = h.drain_commands();
    let events = h.controller.save_subtitle_delay_to_file();
    assert!(events.contains(&ControllerEvent::Osd(
        OsdMessage::SubtitleDelaySavedToFile {
            delay: 0.25,
            format: SubtitleFormat::Ssa,
            cues: 1,
        }
    )));
    assert_eq!(
        std::fs::read_to_string(&ssa).unwrap(),
        "[Events]\nDialogue: 0,0:00:01.25,0:00:02.25,Default,,0,0,0,,Hi\n"
    );

    // Extracted subtitle cache files are never writable.
    let cache_path = crate::config::data_dir()
        .join("subtitles")
        .join("extracted")
        .join(format!("writeback-test-{}.srt", std::process::id()));
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(33, Some(&cache_path), true)],
        });
    let _ = h.drain_commands();
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(!h.controller.can_save_subtitle_delay());
    let events = h.controller.save_subtitle_delay_to_file();
    assert_eq!(
        events,
        vec![ControllerEvent::Osd(OsdMessage::SubtitleCacheWriteRefused)]
    );
    assert!(!cache_path.exists());
}

#[test]
fn subtitle_delay_writeback_rejects_zero_cues_and_unwritable_targets_without_resetting() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "writeback-errors.mp4");
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "writeback-errors.mp4",
            120.0,
            true,
        )));
    let _ = h.drain_commands();

    // A file with no shiftable cues is rejected without rewriting it or resetting delay.
    let empty_vtt = dir.path().join("notes.vtt");
    let empty_content = "WEBVTT\n\nNOTE only a note --> 00:01.000\n";
    std::fs::write(&empty_vtt, empty_content).unwrap();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(40, Some(&empty_vtt), true)],
        });
    let _ = h.drain_commands();
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(h.controller.can_save_subtitle_delay());
    let events = h.controller.save_subtitle_delay_to_file();
    assert_eq!(
        events,
        vec![ControllerEvent::Osd(OsdMessage::NoSubtitleCuesFound)]
    );
    assert_eq!(h.controller.snapshot().subtitle_delay, 0.5);
    assert!(h.drain_commands().is_empty());
    assert_eq!(std::fs::read_to_string(&empty_vtt).unwrap(), empty_content);
    assert!(
        h.controller.can_save_subtitle_delay(),
        "menu availability stays consistent while the delay is still pending"
    );

    // A read-only SRT is rejected, preserving its contents, permissions and delay.
    let readonly = dir.path().join("readonly.srt");
    let readonly_content = "1\n00:00:01,000 --> 00:00:02,000\nHello\n";
    std::fs::write(&readonly, readonly_content).unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&readonly, std::fs::Permissions::from_mode(0o444)).unwrap();
    }
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(41, Some(&readonly), true)],
        });
    let _ = h.drain_commands();
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(h.controller.can_save_subtitle_delay());
    let events = h.controller.save_subtitle_delay_to_file();
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::SubtitleDelaySaveFailed(error))
            if error.contains("read-only")
    )));
    assert_eq!(h.controller.snapshot().subtitle_delay, 0.5);
    assert!(h.drain_commands().is_empty());
    assert_eq!(
        std::fs::read_to_string(&readonly).unwrap(),
        readonly_content
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            std::fs::metadata(&readonly).unwrap().permissions().mode() & 0o777,
            0o444
        );
    }

    // A symlinked external subtitle is rejected without touching the link target.
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        let real = dir.path().join("real.srt");
        let real_content = "1\n00:00:01,000 --> 00:00:02,000\nReal\n";
        std::fs::write(&real, real_content).unwrap();
        let link = dir.path().join("link.srt");
        symlink(&real, &link).unwrap();
        h.controller
            .handle_backend_event(PlaybackEvent::TracksUpdated {
                audio: Vec::new(),
                subtitle: vec![subtitle_track_info(42, Some(&link), true)],
            });
        let _ = h.drain_commands();
        h.controller.set_subtitle_delay(0.5);
        let _ = h.drain_commands();
        assert!(h.controller.can_save_subtitle_delay());
        let events = h.controller.save_subtitle_delay_to_file();
        assert!(events.iter().any(|event| matches!(
            event,
            ControllerEvent::Osd(OsdMessage::SubtitleDelaySaveFailed(error))
                if error.contains("symlink")
        )));
        assert_eq!(h.controller.snapshot().subtitle_delay, 0.5);
        assert!(h.drain_commands().is_empty());
        assert_eq!(std::fs::read_to_string(&real).unwrap(), real_content);
        assert!(
            std::fs::symlink_metadata(&link)
                .unwrap()
                .file_type()
                .is_symlink()
        );
    }

    let temp_files: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(temp_files.is_empty(), "{temp_files:?}");
}

#[test]
fn subtitle_delay_writeback_emits_structured_outcomes_for_zero_missing_unsupported_and_many_cues() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "writeback-outcomes.mp4");
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "writeback-outcomes.mp4",
            120.0,
            true,
        )));
    let _ = h.drain_commands();

    // Zero delay is rejected before inspecting the selected track.
    h.controller.set_subtitle_delay(0.0);
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.save_subtitle_delay_to_file(),
        vec![ControllerEvent::Osd(OsdMessage::SubtitleDelayZero)]
    );

    // Missing external selection reports the localized write-back message.
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(!h.controller.can_save_subtitle_delay());
    assert_eq!(
        h.controller.save_subtitle_delay_to_file(),
        vec![ControllerEvent::Osd(OsdMessage::NoExternalSubtitleSelected)]
    );
    assert_eq!(h.controller.snapshot().subtitle_delay, 0.5);

    // Unsupported external formats refuse write-back without resetting delay.
    let unsupported = dir.path().join("notes.txt");
    let unsupported_content = "not a subtitle";
    std::fs::write(&unsupported, unsupported_content).unwrap();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(50, Some(&unsupported), true)],
        });
    let _ = h.drain_commands();
    assert!(!h.controller.can_save_subtitle_delay());
    assert_eq!(
        h.controller.save_subtitle_delay_to_file(),
        vec![ControllerEvent::Osd(
            OsdMessage::UnsupportedSubtitleDelayFormat
        )]
    );
    assert_eq!(h.controller.snapshot().subtitle_delay, 0.5);
    assert_eq!(
        std::fs::read_to_string(&unsupported).unwrap(),
        unsupported_content
    );

    // Three-cue WebVTT success reports the actual format and shifted cue count.
    let vtt = dir.path().join("many.vtt");
    std::fs::write(
        &vtt,
        "WEBVTT\n\n00:01.000 --> 00:02.000\nOne\n\n00:03.000 --> 00:04.000\nTwo\n\n00:05.000 --> 00:06.000\nThree\n",
    )
    .unwrap();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(51, Some(&vtt), true)],
        });
    let _ = h.drain_commands();
    assert!(h.controller.can_save_subtitle_delay());
    let events = h.controller.save_subtitle_delay_to_file();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(events.contains(&ControllerEvent::Osd(
        OsdMessage::SubtitleDelaySavedToFile {
            delay: 0.5,
            format: SubtitleFormat::Vtt,
            cues: 3,
        }
    )));
    assert_eq!(h.controller.snapshot().subtitle_delay, 0.0);
    let shifted = std::fs::read_to_string(&vtt).unwrap();
    assert!(shifted.contains("00:01.500 --> 00:02.500"));
    assert!(shifted.contains("00:03.500 --> 00:04.500"));
    assert!(shifted.contains("00:05.500 --> 00:06.500"));
    assert!(!h.controller.can_save_subtitle_delay());
}

#[test]
fn update_config_codepage_change_reparses_selected_transcript() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "gbk.mp4");
    let srt = dir.path().join("gbk.srt");
    let (gbk_bytes, _, _) = encoding_rs::GB18030.encode("1\n00:00:01,000 --> 00:00:02,000\n你好\n");
    std::fs::write(&srt, gbk_bytes.as_ref()).unwrap();

    let mut cfg = config();
    cfg.subtitles.codepage = "utf-8".into();
    let mut h = Harness::new(cfg);
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("gbk.mp4", 120.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(20, Some(&srt), true)],
        });
    let _ = h.drain_commands();
    assert_ne!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "你好"
    );

    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 1.0,
            duration: 120.0,
        });
    assert_eq!(h.controller.active_subtitle_cue_index(), Some(0));
    let mut next = h.controller.config().clone();
    next.subtitles.codepage = "GBK".into();
    let _ = h.controller.update_config(next).unwrap();
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SetSubtitleCodepage("gb18030".into()))
    );
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "你好"
    );
    assert_eq!(h.controller.active_subtitle_cue_index(), Some(0));
}

#[test]
fn embedded_subtitle_stream_ordinal_excludes_external_tracks() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "multi.mkv");
    let external = dir.path().join("external.srt");
    std::fs::write(&external, "1\n00:00:00,000 --> 00:00:01,000\nExt\n").unwrap();
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "multi.mkv",
            120.0,
            true,
        )));
    let _ = h.drain_commands();

    let embedded_track = |id: i64, codec: &str, selected: bool| TrackInfo {
        id,
        track_type: TrackType::Subtitle,
        title: None,
        lang: None,
        codec: Some(codec.into()),
        selected,
        external: false,
        external_filename: None,
        default: false,
    };
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![
                embedded_track(10, "subrip", false),
                subtitle_track_info(11, Some(&external), false),
                embedded_track(12, "ass", true),
                embedded_track(13, "hdmv_pgs_subtitle", false),
            ],
        });
    assert_eq!(h.controller.embedded_subtitle_stream_ordinal(10), Some(0));
    assert_eq!(h.controller.embedded_subtitle_stream_ordinal(12), Some(1));
    assert_eq!(h.controller.embedded_subtitle_stream_ordinal(13), Some(2));
    assert_eq!(h.controller.embedded_subtitle_stream_ordinal(11), None);
    assert_eq!(h.controller.embedded_subtitle_stream_ordinal(99), None);
}

#[test]
fn embedded_subtitle_document_populates_transcript_and_sentence_repeat_only() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "embedded.mkv");
    let external = dir.path().join("external.srt");
    std::fs::write(&external, "1\n00:00:00,000 --> 00:00:01,000\nExt\n").unwrap();
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "embedded.mkv",
            120.0,
            true,
        )));
    let _ = h.drain_commands();
    let embedded = TrackInfo {
        id: 10,
        track_type: TrackType::Subtitle,
        title: Some("English".into()),
        lang: Some("eng".into()),
        codec: Some("subrip".into()),
        selected: true,
        external: false,
        external_filename: None,
        default: false,
    };
    let external_track = subtitle_track_info(11, Some(&external), false);
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![embedded.clone(), external_track.clone()],
        });
    let _ = h.drain_commands();
    assert!(h.controller.subtitle_document().is_none());
    let generation = h.controller.embedded_subtitle_media_generation();

    // Only the active embedded track can accept an extracted document.
    let document = SubtitleDocument::parse(
        SubtitleFormat::Srt,
        "1\n00:00:01,000 --> 00:00:02,500\nEmbedded line\n\n2\n00:00:05,000 --> 00:00:06,000\nSecond\n",
    );
    assert!(
        h.controller
            .set_embedded_subtitle_document(11, generation, document.clone())
            .is_empty()
    );
    assert!(
        h.controller
            .set_embedded_subtitle_document(10, generation, document.clone())
            .contains(&ControllerEvent::StateChanged)
    );
    assert!(h.controller.embedded_subtitle_document_loaded());
    assert_eq!(h.controller.subtitle_document().unwrap().cues.len(), 2);
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Embedded line"
    );
    // Embedded transcripts are read-only and never exposed as writable paths.
    assert!(h.controller.loaded_subtitle_path().is_none());
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    assert!(!h.controller.can_save_subtitle_delay());
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 1.8,
            duration: 120.0,
        });
    assert_eq!(h.controller.active_subtitle_cue_index(), Some(0));
    let events = h.controller.toggle_sentence_repeat();
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Sentence repeat"))
    ));
    assert!(h.controller.snapshot().sentence_repeat);
    let commands = h.drain_commands();
    assert!(commands.iter().any(|command| matches!(
        command,
        PlaybackCommand::SetAbLoop {
            a: Some(_),
            b: Some(_)
        }
    )));
    let _ = h.controller.toggle_sentence_repeat();
    let _ = h.drain_commands();

    // Selecting an external track clears the embedded transcript and binds the
    // external document instead.
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![
                TrackInfo {
                    selected: false,
                    ..embedded.clone()
                },
                TrackInfo {
                    selected: true,
                    ..external_track
                },
            ],
        });
    assert!(!h.controller.embedded_subtitle_document_loaded());
    assert_eq!(
        h.controller.loaded_subtitle_path(),
        Some(external.as_path())
    );
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Ext"
    );

    // Returning to the embedded track requires a fresh extraction result.
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![TrackInfo {
                selected: true,
                ..embedded
            }],
        });
    assert!(h.controller.subtitle_document().is_none());
    assert!(
        h.controller
            .set_embedded_subtitle_document(10, generation, document)
            .contains(&ControllerEvent::StateChanged)
    );
    // Switching away again clears it and keeps stale results out.
    h.controller.set_subtitle_track(None);
    let _ = h.drain_commands();
    assert!(h.controller.subtitle_document().is_none());
    assert!(
        h.controller
            .set_embedded_subtitle_document(
                10,
                generation,
                SubtitleDocument::parse(
                    SubtitleFormat::Srt,
                    "1\n00:00:00,000 --> 00:00:01,000\nStale\n",
                )
            )
            .is_empty()
    );
}

#[test]
fn embedded_subtitle_revision_tracks_same_size_replacement_clear_and_external_transitions() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "revision-embedded.mkv");
    let external = dir.path().join("revision-external.srt");
    std::fs::write(&external, "1\n00:00:00,000 --> 00:00:01,000\nExt\n").unwrap();
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "revision-embedded.mkv",
            120.0,
            true,
        )));
    let _ = h.drain_commands();
    let embedded = TrackInfo {
        id: 10,
        track_type: TrackType::Subtitle,
        title: Some("English".into()),
        lang: Some("eng".into()),
        codec: Some("subrip".into()),
        selected: true,
        external: false,
        external_filename: None,
        default: false,
    };
    let external_track = subtitle_track_info(11, Some(&external), false);
    let embedded_only = PlaybackEvent::TracksUpdated {
        audio: Vec::new(),
        subtitle: vec![embedded.clone(), external_track.clone()],
    };
    h.controller.handle_backend_event(embedded_only.clone());
    let _ = h.drain_commands();
    let initial = h.controller.subtitle_document_revision();
    let generation = h.controller.embedded_subtitle_media_generation();

    let content_a = "1\n00:00:01,000 --> 00:00:02,000\nAlpha\n";
    let content_b = "1\n00:00:01,000 --> 00:00:02,000\nBravo\n";
    assert_eq!(content_a.len(), content_b.len());
    let document_a = SubtitleDocument::parse(SubtitleFormat::Srt, content_a);
    let document_b = SubtitleDocument::parse(SubtitleFormat::Srt, content_b);

    // Installing an embedded document bumps the revision once; an unchanged
    // sync must not invalidate the document cache.
    assert!(
        h.controller
            .set_embedded_subtitle_document(10, generation, document_a.clone())
            .contains(&ControllerEvent::StateChanged)
    );
    let installed_a = h.controller.subtitle_document_revision();
    assert_ne!(installed_a, initial);
    assert!(h.controller.embedded_subtitle_document_loaded());
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Alpha"
    );
    h.controller.handle_backend_event(embedded_only.clone());
    assert_eq!(h.controller.subtitle_document_revision(), installed_a);
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Alpha"
    );

    // Replacing with a same-size embedded document bumps under an identical
    // query so cached matches cannot remain stale.
    assert!(
        h.controller
            .set_embedded_subtitle_document(10, generation, document_b)
            .contains(&ControllerEvent::StateChanged)
    );
    let installed_b = h.controller.subtitle_document_revision();
    assert_ne!(installed_b, installed_a);
    assert!(
        h.controller
            .subtitle_document()
            .unwrap()
            .search("Alpha")
            .is_empty()
    );
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Bravo"
    );

    // Clearing an embedded document bumps once; repeated unchanged syncs do not.
    h.controller.set_subtitle_track(None);
    let _ = h.drain_commands();
    let cleared = h.controller.subtitle_document_revision();
    assert_ne!(cleared, installed_b);
    assert!(!h.controller.embedded_subtitle_document_loaded());
    assert!(h.controller.subtitle_document().is_none());
    h.controller.set_subtitle_track(None);
    let _ = h.drain_commands();
    assert_eq!(h.controller.subtitle_document_revision(), cleared);
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![TrackInfo {
                selected: false,
                ..embedded.clone()
            }],
        });
    assert_eq!(h.controller.subtitle_document_revision(), cleared);

    // Selecting the embedded track again does not install a document yet, then
    // installing one bumps and switching to external clears it with one bump.
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![embedded.clone(), external_track.clone()],
        });
    assert_eq!(h.controller.subtitle_document_revision(), cleared);
    assert!(
        h.controller
            .set_embedded_subtitle_document(10, generation, document_a)
            .contains(&ControllerEvent::StateChanged)
    );
    let reinstalled = h.controller.subtitle_document_revision();
    assert_ne!(reinstalled, cleared);
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![
                TrackInfo {
                    selected: false,
                    ..embedded.clone()
                },
                TrackInfo {
                    selected: true,
                    ..external_track.clone()
                },
            ],
        });
    let external_loaded = h.controller.subtitle_document_revision();
    assert_ne!(external_loaded, reinstalled);
    assert!(!h.controller.embedded_subtitle_document_loaded());
    assert_eq!(
        h.controller.loaded_subtitle_path(),
        Some(external.as_path())
    );
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Ext"
    );
    // Repeated identical external sync stays stable.
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![
                TrackInfo {
                    selected: false,
                    ..embedded.clone()
                },
                TrackInfo {
                    selected: true,
                    ..external_track.clone()
                },
            ],
        });
    assert_eq!(h.controller.subtitle_document_revision(), external_loaded);

    // Returning to embedded clears the external document with one bump.
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![embedded, external_track],
        });
    let external_cleared = h.controller.subtitle_document_revision();
    assert_ne!(external_cleared, external_loaded);
    assert!(!h.controller.embedded_subtitle_document_loaded());
    assert!(h.controller.loaded_subtitle_path().is_none());
    assert!(h.controller.subtitle_document().is_none());
    // Re-syncing the same empty embedded selection must not bump again.
    h.controller.handle_backend_event(embedded_only);
    assert_eq!(h.controller.subtitle_document_revision(), external_cleared);
}

#[test]
fn stale_embedded_extraction_with_same_track_id_is_rejected_after_media_switch() {
    let dir = tempfile::tempdir().unwrap();
    let media_a = media_file(dir.path(), "first.mkv");
    let media_b = media_file(dir.path(), "second.mkv");
    let mut h = Harness::new(config());
    let embedded_track = TrackInfo {
        id: 10,
        track_type: TrackType::Subtitle,
        title: Some("English".into()),
        lang: Some("eng".into()),
        codec: Some("subrip".into()),
        selected: true,
        external: false,
        external_filename: None,
        default: false,
    };
    let tracks_event = PlaybackEvent::TracksUpdated {
        audio: Vec::new(),
        subtitle: vec![embedded_track],
    };

    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media_a)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "first.mkv",
            120.0,
            true,
        )));
    h.controller.handle_backend_event(tracks_event.clone());
    let _ = h.drain_commands();
    let generation_a = h.controller.embedded_subtitle_media_generation();
    let stale_document = SubtitleDocument::parse(
        SubtitleFormat::Srt,
        "1\n00:00:01,000 --> 00:00:02,000\nFirst media\n",
    );
    assert!(
        h.controller
            .set_embedded_subtitle_document(10, generation_a, stale_document.clone())
            .contains(&ControllerEvent::StateChanged)
    );

    // Switching media clears the embedded document and rotates the generation
    // even though the new media also selects an embedded track with id 10.
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media_b)], 0);
    let _ = h.drain_commands();
    let generation_b = h.controller.embedded_subtitle_media_generation();
    assert_ne!(generation_b, generation_a);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "second.mkv",
            120.0,
            true,
        )));
    h.controller.handle_backend_event(tracks_event);
    let _ = h.drain_commands();
    assert!(h.controller.subtitle_document().is_none());
    let revision_after_switch = h.controller.subtitle_document_revision();
    assert!(
        h.controller
            .set_embedded_subtitle_document(10, generation_a, stale_document)
            .is_empty()
    );
    assert!(h.controller.subtitle_document().is_none());
    assert_eq!(
        h.controller.subtitle_document_revision(),
        revision_after_switch
    );

    let fresh_document = SubtitleDocument::parse(
        SubtitleFormat::Srt,
        "1\n00:00:01,000 --> 00:00:02,000\nSecond media\n",
    );
    assert!(
        h.controller
            .set_embedded_subtitle_document(10, generation_b, fresh_document)
            .contains(&ControllerEvent::StateChanged)
    );
    assert_eq!(
        h.controller.subtitle_document().unwrap().cues[0].text,
        "Second media"
    );
    assert_ne!(
        h.controller.subtitle_document_revision(),
        revision_after_switch
    );
}

#[test]
fn segment_bookmarks_from_ab_loop_and_cue_load_as_ab_loop() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "segment.mp4");
    let srt = dir.path().join("segment.srt");
    std::fs::write(
        &srt,
        "1\n00:00:10,000 --> 00:00:20,000\nStudy this sentence\n",
    )
    .unwrap();
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "segment.mp4",
            120.0,
            true,
        )));
    let _ = h.drain_commands();
    h.controller.add_external_subtitle(srt.clone());
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(22, Some(&srt), true)],
        });
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 12.0,
            duration: 120.0,
        });

    // With no A-B loop, a segment bookmark uses the active subtitle cue.
    let _ = h.controller.add_segment_bookmark(None);
    let bookmarks = h.controller.snapshot().bookmarks.clone();
    assert_eq!(bookmarks.len(), 1);
    assert_eq!(bookmarks[0].label, "Study this sentence");
    assert_eq!(bookmarks[0].note, "Study this sentence");
    assert!((bookmarks[0].position_secs - 10.0).abs() < 1e-6);
    assert_eq!(bookmarks[0].end_secs, Some(20.0));

    // An explicit A-B loop takes priority and supports an explicit label.
    h.controller.set_ab_loop(Some(11.0), Some(19.0));
    let _ = h
        .controller
        .add_segment_bookmark(Some("  Loop drill  ".into()));
    let bookmarks = h.controller.snapshot().bookmarks.clone();
    assert_eq!(bookmarks.len(), 2);
    let loop_bookmark = bookmarks
        .iter()
        .find(|bookmark| bookmark.label == "Loop drill")
        .unwrap()
        .clone();
    assert_eq!(loop_bookmark.end_secs, Some(19.0));
    assert_eq!(loop_bookmark.note, "");

    let _ = h.drain_commands();
    let events = h
        .controller
        .load_segment_bookmark_as_ab_loop(loop_bookmark.id);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().starts_with("A-B loop"))
    ));
    assert_eq!(h.controller.snapshot().ab_loop_a, Some(11.0));
    assert_eq!(h.controller.snapshot().ab_loop_b, Some(19.0));
    assert!(h.drain_commands().iter().any(|command| matches!(
        command,
        PlaybackCommand::SetAbLoop {
            a: Some(_),
            b: Some(_)
        }
    )));

    // Point bookmarks cannot be loaded as an A-B loop.
    let point = h.controller.db().add_bookmark("/x", 5.0, "Point").unwrap();
    let _ = h.controller.add_bookmark(None);
    let point_now = h
        .controller
        .snapshot()
        .bookmarks
        .iter()
        .find(|bookmark| bookmark.end_secs.is_none())
        .cloned()
        .unwrap();
    assert_ne!(point.id, point_now.id);
    let events = h.controller.load_segment_bookmark_as_ab_loop(point_now.id);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("not a segment"))
    ));
}

// --- Video Crop, Export & Danmaku ---
#[test]
fn phase_7_controller_crop_danmaku_and_contact_sheet_settings() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut h = Harness::with_config_path(config(), config_path.clone());
    let events = h.controller.set_video_crop(VideoCropMode::Ratio43);
    assert!(events.contains(&ControllerEvent::Osd(OsdMessage::VideoCrop(
        VideoCropMode::Ratio43
    ))));
    assert_eq!(h.controller.snapshot().video_crop, VideoCropMode::Ratio43);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetVideoCrop(VideoCropMode::Ratio43)]
    );
    h.controller.cycle_video_crop();
    assert_eq!(h.controller.snapshot().video_crop, VideoCropMode::Off);

    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/a.mp4".into())],
        0,
    );
    h.drain_commands();
    let mut danmaku = crate::danmaku::DanmakuConfig {
        opacity: 5.0,
        blocked_keywords: vec![" spoiler ".into(), "spoiler".into()],
        ..crate::danmaku::DanmakuConfig::default()
    };
    danmaku.enabled = false;
    let events = h.controller.update_danmaku_config(danmaku);
    assert!(
        h.controller
            .config()
            .danmaku
            .blocked_keywords
            .eq(&vec!["spoiler".to_string()])
    );
    assert!(events.iter().any(|e| matches!(e, ControllerEvent::Osd(_))));
    let toggle = h.controller.toggle_danmaku();
    assert!(h.controller.config().danmaku.enabled);
    assert!(toggle.contains(&ControllerEvent::Osd(OsdMessage::Danmaku(true))));
    let persisted = Config::load_from(&config_path).unwrap();
    assert!(persisted.danmaku.enabled);
    assert_eq!(persisted.danmaku.opacity, 1.0);

    h.controller
        .set_contact_sheet_grid(crate::export::ContactSheetGrid::FiveByFive);
    assert_eq!(
        h.controller.config().export.contact_sheet_grid,
        crate::export::ContactSheetGrid::FiveByFive
    );
}

// --- Profiles & Workflow ---

#[test]
fn profile_apply_overrides_without_mutating_base_and_clears_cleanly() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut base = config();
    base.video.deband = false;
    base.video.interpolation = false;
    base.video.deinterlace = DeinterlaceMode::Off;
    base.video.tone_mapping = ToneMappingMode::Auto;
    base.speed = 1.0;
    base.subtitles.scale = 1.0;
    base.audio.normalization = AudioNormalization::Off;
    base.audio.preferred_languages = "en".into();
    base.subtitles.preferred_languages = "en".into();
    base.chapter_skip.mode = SkipChapterMode::Prompt;
    base.profiles = vec![PlaybackProfile::new(
        "Cinema",
        ProfileConditions {
            media_kind: Some(MediaKind::Video),
            hdr_only: true,
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            hwdec: Some(HwDecMode::VaApi),
            deinterlace: Some(DeinterlaceMode::Auto),
            tone_mapping: Some(ToneMappingMode::Bt2390),
            deband: Some(true),
            interpolation: Some(true),
            shaders: Some(vec!["/tmp/cinema.glsl".into()]),
            audio_normalization: Some(AudioNormalization::EbuR128),
            eq_preset: Some(AudioEqPreset::Cinema),
            speed: Some(1.5),
            chapter_skip_mode: Some(SkipChapterMode::AutoSkip),
            subtitle_scale: Some(1.5),
            preferred_audio_langs: Some("ja,zh".into()),
            preferred_subtitle_langs: Some("zh,en".into()),
        },
    )];
    let base_snapshot = base.clone();
    let mut h = Harness::with_config_path(base, config_path.clone());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/movie.mkv".into())],
        0,
    );
    let _ = h.drain_commands();

    let events = h.controller.apply_profile("cinema");
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Cinema")
    );
    // Base config remains untouched (including saved user defaults).
    assert_eq!(h.controller.config(), &base_snapshot);
    assert!(!config_path.exists());
    let snapshot = h.controller.snapshot();
    assert_eq!(snapshot.hwdec_requested, HwDecMode::VaApi);
    assert_eq!(snapshot.deinterlace, DeinterlaceMode::Auto);
    assert_eq!(snapshot.tone_mapping, ToneMappingMode::Bt2390);
    assert!(snapshot.deband);
    assert!(snapshot.interpolation);
    assert_eq!(snapshot.active_shaders, vec!["/tmp/cinema.glsl"]);
    assert_eq!(snapshot.audio_normalization, AudioNormalization::EbuR128);
    assert_eq!(snapshot.audio_eq.preset, AudioEqPreset::Cinema);
    assert!(snapshot.audio_eq.enabled);
    assert_eq!(snapshot.speed, 1.5);
    assert_eq!(snapshot.subtitle_scale, 1.5);
    let commands = h.drain_commands();
    for expected in [
        PlaybackCommand::SetHwDecMode(HwDecMode::VaApi),
        PlaybackCommand::SetDeinterlace(DeinterlaceMode::Auto),
        PlaybackCommand::SetToneMapping(ToneMappingMode::Bt2390),
        PlaybackCommand::SetDeband(true),
        PlaybackCommand::SetInterpolation(true),
        PlaybackCommand::SetGlslShaders(vec![PathBuf::from("/tmp/cinema.glsl")]),
        PlaybackCommand::SetAudioNormalization(AudioNormalization::EbuR128),
        PlaybackCommand::SetSpeed(1.5),
        PlaybackCommand::SetPreferredLanguages {
            audio: "ja,zh".into(),
            subtitle: "zh,en".into(),
        },
    ] {
        assert!(commands.contains(&expected), "missing command {expected:?}");
    }
    assert!(matches!(
        commands.iter().find(|cmd| matches!(cmd, PlaybackCommand::UpdateSubtitleStyle(_))),
        Some(PlaybackCommand::UpdateSubtitleStyle(style)) if (style.scale - 1.5).abs() < 1e-6
    ));
    assert!(commands.iter().any(
        |cmd| matches!(cmd, PlaybackCommand::SetAudioEqualizer(eq) if eq.enabled && eq.preset == AudioEqPreset::Cinema)
    ));

    h.drain_commands();
    let events = h.controller.clear_active_profile();
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("cleared"))
    ));
    assert_eq!(h.controller.snapshot().active_profile, None);
    assert_eq!(h.controller.config(), &base_snapshot);
    let snapshot = h.controller.snapshot();
    assert_eq!(snapshot.hwdec_requested, HwDecMode::AutoSafe);
    assert_eq!(snapshot.deinterlace, DeinterlaceMode::Off);
    assert_eq!(snapshot.tone_mapping, ToneMappingMode::Auto);
    assert!(!snapshot.deband);
    assert!(!snapshot.interpolation);
    assert!(snapshot.active_shaders.is_empty());
    assert_eq!(snapshot.audio_normalization, AudioNormalization::Off);
    assert_eq!(snapshot.audio_eq, AudioEqualizer::default());
    assert_eq!(snapshot.speed, 1.0);
    assert_eq!(snapshot.subtitle_scale, 1.0);
    let restored = h.drain_commands();
    for expected in [
        PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe),
        PlaybackCommand::SetDeinterlace(DeinterlaceMode::Off),
        PlaybackCommand::SetToneMapping(ToneMappingMode::Auto),
        PlaybackCommand::SetDeband(false),
        PlaybackCommand::SetInterpolation(false),
        PlaybackCommand::SetGlslShaders(Vec::new()),
        PlaybackCommand::SetAudioNormalization(AudioNormalization::Off),
        PlaybackCommand::SetSpeed(1.0),
        PlaybackCommand::SetPreferredLanguages {
            audio: "en".into(),
            subtitle: "en".into(),
        },
    ] {
        assert!(
            restored.contains(&expected),
            "missing restore command {expected:?}"
        );
    }
}

#[test]
fn auto_profile_matching_uses_media_loaded_then_hdr_stats_and_manual_pin() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let mut config = config();
    config.profiles = vec![
        PlaybackProfile::new(
            "Path Match",
            ProfileConditions {
                path_patterns: vec!["anime".into()],
                ..ProfileConditions::default()
            },
            ProfileOverrides {
                deband: Some(true),
                ..ProfileOverrides::default()
            },
        ),
        PlaybackProfile::new(
            "HDR 4K",
            ProfileConditions {
                media_kind: Some(MediaKind::Video),
                min_height: Some(1080),
                hdr_only: true,
                ..ProfileConditions::default()
            },
            ProfileOverrides {
                tone_mapping: Some(ToneMappingMode::Spline),
                ..ProfileOverrides::default()
            },
        ),
        PlaybackProfile::new(
            "Manual",
            ProfileConditions::default(),
            ProfileOverrides {
                speed: Some(1.75),
                ..ProfileOverrides::default()
            },
        ),
    ];
    let mut h = Harness::new(config);
    let source = MediaSource::Uri("https://example.com/Anime/Episode.mkv".into());
    let load_events = h.controller.load_playlist_and_play(vec![source.clone()], 0);
    assert!(
        load_events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Path Match"))
        ),
        "path profile should apply before Load: {load_events:?}"
    );
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Path Match")
    );
    assert!(h.controller.snapshot().deband);
    let commands = h.drain_commands();
    let load_position = commands
        .iter()
        .position(|command| matches!(command, PlaybackCommand::Load { .. }))
        .expect("Load command");
    let profile_position = commands
        .iter()
        .position(|command| matches!(command, PlaybackCommand::SetDeband(true)))
        .expect("profile deband command");
    assert!(
        profile_position < load_position,
        "pre-load profile commands must precede Load: {commands:?}"
    );

    // MediaLoaded refines with metadata; the path profile remains active.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Episode".into(),
            duration_secs: 120.0,
            has_video: true,
            has_audio: true,
            height: Some(1080),
            ..MediaMetadata::default()
        }));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::StateChanged))
    );
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Path Match")
    );
    assert!(h.controller.snapshot().deband);
    let _ = h.drain_commands();

    // First StatsUpdated carrying height/HDR transfer re-evaluates and picks the
    // more specific HDR 4K profile.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_width: 3840,
            video_height: 2160,
            color_transfer: "pq".into(),
            ..MediaStats::default()
        }));
    assert!(
        events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("HDR 4K"))
        )
    );
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("HDR 4K")
    );
    assert_eq!(
        h.controller.snapshot().tone_mapping,
        ToneMappingMode::Spline
    );
    let _ = h.drain_commands();

    // Identical profile stats keys do not re-run auto matching.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_width: 3840,
            video_height: 2160,
            color_transfer: "pq".into(),
            ..MediaStats::default()
        }));
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("HDR 4K")
    );
    assert!(!events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Profile"))
    ));
    let _ = h.drain_commands();

    // Manual application pins the choice for the current file.
    h.controller.apply_profile("Manual");
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Manual")
    );
    assert_eq!(h.controller.snapshot().speed, 1.75);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Episode".into(),
            duration_secs: 120.0,
            has_video: true,
            has_audio: true,
            height: Some(1080),
            ..MediaMetadata::default()
        }));
    h.controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_width: 3840,
            video_height: 2160,
            color_transfer: "pq".into(),
            ..MediaStats::default()
        }));
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Manual"),
        "manual pin must survive reload stats for the same file"
    );
}

#[test]
fn profile_cycle_capture_and_chapter_skip_override() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut base = config();
    base.chapter_skip.mode = SkipChapterMode::Prompt;
    base.profiles = vec![PlaybackProfile::new(
        "Skip Intros",
        ProfileConditions {
            media_kind: Some(MediaKind::Video),
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            chapter_skip_mode: Some(SkipChapterMode::AutoSkip),
            ..ProfileOverrides::default()
        },
    )];
    let mut h = Harness::with_config_path(base, config_path.clone());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/ep1.mkv".into())],
        0,
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("ep1", 100.0, true)));
    let _ = h.drain_commands();

    // MediaLoaded auto-applied the matching profile; with AutoSkip override an
    // intro chapter is skipped automatically instead of prompting.
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Skip Intros")
    );
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(vec![
            ChapterInfo {
                index: 0,
                title: "Intro".into(),
                start_secs: 0.0,
            },
            ChapterInfo {
                index: 1,
                title: "Episode".into(),
                start_secs: 90.0,
            },
        ]));
    h.controller
        .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(0)));
    assert!(h.controller.snapshot().active_skip_prompt.is_none());
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SeekAbsolute(90.0)),
        "profile chapter skip mode should auto-skip intro chapters"
    );

    // Manual capture stores snapshot settings as a manual-only profile and
    // persists to the configured path without touching existing profiles.
    h.controller.set_speed(1.25);
    let events = h.controller.capture_current_as_profile("  Saved  ");
    assert!(
        events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Saved"))
        )
    );
    let saved = h
        .controller
        .config()
        .profiles
        .iter()
        .find(|profile| profile.name == "Saved")
        .expect("captured profile");
    assert!(saved.is_manual_only());
    assert_eq!(saved.overrides.speed, Some(1.25));
    assert_eq!(
        saved.overrides.chapter_skip_mode,
        Some(SkipChapterMode::AutoSkip)
    );
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.profiles.len(), 2);

    // cycle_profile moves through configured profiles then back to base.
    h.controller.clear_active_profile();
    let events = h.controller.cycle_profile();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Skip Intros")
    );
    h.controller.cycle_profile();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Saved")
    );
    h.controller.cycle_profile();
    assert_eq!(h.controller.snapshot().active_profile, None);
}

#[test]
fn sleep_timer_suspend_and_lock_screen_actions_trigger_events() {
    let mut h = Harness::new(config());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/a.mp4".into())],
        0,
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("a", 120.0, true)));
    let _ = h.drain_commands();

    h.controller.set_sleep_timer(
        SleepTimerMode::Duration { remaining_secs: 5 },
        SleepTimerAction::Suspend,
    );
    let (events, should_quit) = h.controller.tick_sleep_timer(5);
    assert!(!should_quit);
    assert!(events.contains(&ControllerEvent::SleepTimerTriggeredSuspend));
    assert!(!events.contains(&ControllerEvent::SleepTimerTriggeredQuit));
    assert!(!h.controller.snapshot().sleep_timer.is_active());
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("a", 120.0, true)));
    let _ = h.drain_commands();
    h.controller
        .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::LockScreen);
    let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(events.contains(&ControllerEvent::SleepTimerTriggeredLockScreen));
    assert!(
        !h.drain_commands()
            .iter()
            .any(|cmd| matches!(cmd, PlaybackCommand::Load { .. })),
        "EOF lock-screen action must suppress auto-advance"
    );
}

#[test]
fn loading_ignores_stale_position_and_eof_events() {
    let mut state = PlayerState::new(&config());
    state.playlist_mut().set_items(vec![PlaylistItem {
        source: MediaSource::Uri("https://x/track".into()),
        title: "Track".into(),
        duration_secs: Some(60.0),
        start_secs: Some(0.0),
        end_secs: Some(60.0),
    }]);
    state.playlist_mut().select(0);
    state.begin_load(MediaSource::Uri("https://x/track".into()), Some(30.0));
    state.set_playback_range(Some(0.0), Some(60.0));

    let effects = state.on_event(PlaybackEvent::PositionChanged {
        position: 250.0,
        duration: 500.0,
    });
    assert!(effects.is_empty());
    assert_eq!(state.snapshot().position, 30.0);
    assert_eq!(state.snapshot().duration, 0.0);
    assert_eq!(state.snapshot().status, PlaybackStatus::Loading);

    let effects = state.on_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(effects.is_empty());
    assert_eq!(state.snapshot().status, PlaybackStatus::Loading);
    assert_eq!(state.snapshot().position, 30.0);

    let effects = state.on_event(PlaybackEvent::MediaLoaded(metadata("Track", 240.0, false)));
    assert!(effects.iter().any(
        |effect| matches!(effect, StateEffect::Osd(message) if message.to_english_string().contains("Resumed at 0:30"))
    ));
    assert_eq!(state.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(state.snapshot().position, 30.0);
}

#[test]
fn eof_persist_effect_marks_watched_and_controller_persists_it() {
    let mut state = PlayerState::new(&config());
    state.begin_load(MediaSource::Uri("https://x/movie".into()), None);
    state.on_event(PlaybackEvent::MediaLoaded(metadata("Movie", 100.0, true)));
    let paused = state.on_event(PlaybackEvent::StateChanged(PlaybackStatus::Paused));
    let paused_persist = paused
        .iter()
        .find_map(|effect| match effect {
            StateEffect::PersistPosition { mark_watched, .. } => Some(*mark_watched),
            _ => None,
        })
        .expect("pause persist");
    assert!(!paused_persist);
    let eof = state.on_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    let eof_mark = eof
        .iter()
        .find_map(|effect| match effect {
            StateEffect::PersistPosition {
                position,
                mark_watched,
                ..
            } if *position == 0.0 => Some(*mark_watched),
            _ => None,
        })
        .expect("eof persist");
    assert!(eof_mark);

    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://x/movie".into());
    let uri = source.storage_uri();
    h.controller.load_playlist_and_play(vec![source], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("Movie", 100.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 20.0,
            duration: 100.0,
        });
    h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(h.controller.db().is_watched(&uri).unwrap());
    assert!(h.controller.db().watched_uris().unwrap().contains(&uri));
    assert_eq!(h.controller.db().resume_position(&uri).unwrap(), Some(0.0));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
}

#[test]
fn cue_tracks_keep_title_and_range_duration() {
    let dir = tempfile::tempdir().unwrap();
    let audio = dir.path().join("album.flac");
    std::fs::write(&audio, b"fake").unwrap();
    let cue_path = dir.path().join("album.cue");
    std::fs::write(
        &cue_path,
        "FILE \"album.flac\" WAVE\n\
         TRACK 01 AUDIO\nTITLE \"Track One\"\nINDEX 01 00:00:00\n\
         TRACK 02 AUDIO\nTITLE \"Track Two\"\nINDEX 01 01:00:00\n\
         TRACK 03 AUDIO\nTITLE \"Track Three\"\nINDEX 01 02:30:37\n",
    )
    .unwrap();
    let canonical_cue = std::fs::canonicalize(&cue_path).unwrap();
    let mut h = Harness::new(config());
    h.controller
        .open_source(MediaSource::LocalPath(canonical_cue));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            240.0,
            false,
        )));
    assert_eq!(h.controller.snapshot().title, "Track One");
    assert_eq!(
        h.controller.playlist().current().unwrap().duration_secs,
        Some(60.0)
    );
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 10.0,
            duration: 240.0,
        });
    assert_eq!(h.controller.snapshot().title, "Track One");
    assert_eq!(h.controller.playlist().items()[0].title, "Track One");
    assert_eq!(h.controller.playlist().items()[0].duration_secs, Some(60.0));

    let last_start = 150.0 + 37.0 / 75.0;
    h.controller.play_index(2);
    let commands = h.drain_commands();
    assert!(
        commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SeekAbsolute(target) if (*target - last_start).abs() < 1e-6)),
        "expected same-file cue jump to seek track 3, got {commands:?}"
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::Load { .. })),
        "same-file cue jump must not reload: {commands:?}"
    );
    assert_eq!(h.controller.snapshot().title, "Track Three");
    assert_eq!(
        h.controller.playlist().current().unwrap().title,
        "Track Three"
    );
    let expected = 240.0 - last_start;
    let duration = h
        .controller
        .playlist()
        .current()
        .unwrap()
        .duration_secs
        .unwrap();
    assert!(
        (duration - expected).abs() < 1e-6,
        "{duration} vs {expected}"
    );
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: last_start + 5.0,
            duration: 240.0,
        });
    let duration = h
        .controller
        .playlist()
        .current()
        .unwrap()
        .duration_secs
        .unwrap();
    assert!((duration - expected).abs() < 1e-6);
}

#[test]
fn last_cue_track_end_boundary_stops_backend() {
    let mut h = Harness::new(config());
    let item = PlaylistItem {
        source: MediaSource::Uri("https://x/album.flac".into()),
        title: "Last Track".into(),
        duration_secs: Some(60.0),
        start_secs: Some(0.0),
        end_secs: Some(60.0),
    };
    h.controller.open_resolved_items(vec![item], false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("album", 120.0, false)));
    let _ = h.drain_commands();
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 60.0,
            duration: 120.0,
        });
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
    assert_eq!(h.take_command(), Some(PlaybackCommand::Stop));
}

#[test]
fn cue_switch_same_backing_file_flushes_pending_watch_time() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://x/album.flac".into());
    let items = vec![
        PlaylistItem {
            source: source.clone(),
            title: "Track One".into(),
            duration_secs: Some(60.0),
            start_secs: Some(0.0),
            end_secs: Some(60.0),
        },
        PlaylistItem {
            source: source.clone(),
            title: "Track Two".into(),
            duration_secs: Some(60.0),
            start_secs: Some(60.0),
            end_secs: Some(120.0),
        },
    ];
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("album", 120.0, false)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 2.0,
            duration: 120.0,
        });
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 4.0,
            duration: 120.0,
        });
    h.controller.play_index(1);
    let stats = h.controller.db().playback_stats(5).unwrap();
    assert!(
        (stats.total_watch_secs - 4.0).abs() < 1e-6,
        "pending watch time lost: {}",
        stats.total_watch_secs
    );
}

#[test]
fn tracks_updated_prefers_selected_audio_and_follows_external_subtitle() {
    let mut state = PlayerState::new(&config());
    state
        .playlist_mut()
        .set_items(vec![PlaylistItem::new(MediaSource::Uri(
            "https://x/movie.mkv".into(),
        ))]);
    state.playlist_mut().select(0);
    state.begin_load(MediaSource::Uri("https://x/movie.mkv".into()), None);
    let audio = vec![
        TrackInfo {
            id: 1,
            track_type: TrackType::Audio,
            title: Some("English".into()),
            lang: Some("eng".into()),
            codec: None,
            selected: false,
            external: false,
            external_filename: None,
            default: true,
        },
        TrackInfo {
            id: 2,
            track_type: TrackType::Audio,
            title: Some("Japanese".into()),
            lang: Some("jpn".into()),
            codec: None,
            selected: true,
            external: false,
            external_filename: None,
            default: false,
        },
    ];
    let embedded_sub = TrackInfo {
        id: 10,
        track_type: TrackType::Subtitle,
        title: Some("English".into()),
        lang: Some("eng".into()),
        codec: None,
        selected: false,
        external: false,
        external_filename: None,
        default: false,
    };
    state.on_event(PlaybackEvent::TracksUpdated {
        audio: audio.clone(),
        subtitle: vec![embedded_sub.clone()],
    });
    assert_eq!(state.snapshot().active_audio_track, Some(2));
    assert_eq!(state.snapshot().active_subtitle_track, None);

    state.snapshot.active_subtitle_track = Some(10);
    let external_sub = TrackInfo {
        id: 12,
        track_type: TrackType::Subtitle,
        title: Some("External".into()),
        lang: Some("chi".into()),
        codec: None,
        selected: true,
        external: true,
        external_filename: None,
        default: false,
    };
    state.on_event(PlaybackEvent::TracksUpdated {
        audio,
        subtitle: vec![embedded_sub, external_sub],
    });
    assert_eq!(state.snapshot().active_subtitle_track, Some(12));
}

#[test]
fn pause_supports_loading_state_without_persisting() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://x/movie.mkv".into());
    let uri = source.storage_uri();
    h.controller.load_playlist_and_play(vec![source], 0);
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);
    let _ = h.drain_commands();
    let events = h.controller.pause();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.take_command(), Some(PlaybackCommand::Pause));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    assert_eq!(h.controller.db().resume_position(&uri).unwrap(), None);
}

#[test]
fn update_config_applies_audio_device_and_resets_profile_eq() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.profiles.push(PlaybackProfile::new(
        "Music",
        ProfileConditions::default(),
        ProfileOverrides {
            eq_preset: Some(AudioEqPreset::Vocal),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    h.controller.apply_profile("Music");
    let _ = h.drain_commands();
    assert!(h.controller.snapshot().audio_eq.enabled);
    assert_eq!(
        h.controller.snapshot().audio_eq.preset,
        AudioEqPreset::Vocal
    );

    let mut next = config();
    next.audio.output_device = Some("alsa/hdmi".into());
    h.controller.update_config(next).unwrap();
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetAudioDevice("alsa/hdmi".into())));
    assert!(commands.contains(&PlaybackCommand::SetAudioEqualizer(
        AudioEqualizer::default()
    )));
    assert_eq!(h.controller.snapshot().active_audio_device, "alsa/hdmi");
    assert_eq!(h.controller.snapshot().audio_eq, AudioEqualizer::default());
    assert_eq!(h.controller.snapshot().active_profile, None);
}

#[test]
fn late_hdr_stats_re_evaluate_auto_profiles() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.profiles.push(PlaybackProfile::new(
        "HDR",
        ProfileConditions {
            min_height: Some(720),
            hdr_only: true,
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            tone_mapping: Some(ToneMappingMode::Bt2390),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/hdr.mkv".into())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("HDR", 60.0, true)));
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().active_profile, None);
    h.controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_height: 2160,
            color_transfer: String::new(),
            ..MediaStats::default()
        }));
    assert_eq!(h.controller.snapshot().active_profile, None);
    let _ = h.drain_commands();
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_height: 2160,
            color_transfer: "pq".into(),
            ..MediaStats::default()
        }));
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("HDR")
    );
    assert_eq!(
        h.controller.snapshot().tone_mapping,
        ToneMappingMode::Bt2390
    );
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("HDR")))
    );
}

#[test]
fn profile_shader_edits_do_not_pollute_base_config() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut base = config();
    base.profiles.push(PlaybackProfile::new(
        "Anime",
        ProfileConditions::default(),
        ProfileOverrides {
            shaders: Some(vec!["/profile-anime.glsl".into()]),
            ..ProfileOverrides::default()
        },
    ));
    base.save_to(&config_path).unwrap();
    let mut h = Harness::with_config_path(base, config_path.clone());
    h.controller.apply_profile("Anime");
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().active_shaders,
        vec!["/profile-anime.glsl".to_string()]
    );
    assert!(h.controller.config().video.active_shaders.is_empty());

    h.controller.add_shader("/added-deband.glsl");
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().active_shaders,
        vec![
            "/profile-anime.glsl".to_string(),
            "/added-deband.glsl".to_string()
        ]
    );
    assert!(h.controller.config().video.active_shaders.is_empty());
    let persisted = Config::load_from(&config_path).unwrap();
    assert!(persisted.video.active_shaders.is_empty());

    h.controller.toggle_shader("/added-deband.glsl");
    assert_eq!(
        h.controller.snapshot().active_shaders,
        vec!["/profile-anime.glsl".to_string()]
    );
    h.controller.remove_shader("/profile-anime.glsl");
    assert!(h.controller.snapshot().active_shaders.is_empty());
    assert!(h.controller.config().video.active_shaders.is_empty());
    let persisted = Config::load_from(&config_path).unwrap();
    assert!(persisted.video.active_shaders.is_empty());
}

#[test]
fn adjust_subtitle_scale_uses_snapshot_scale_under_profile() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.profiles.push(PlaybackProfile::new(
        "Scale",
        ProfileConditions::default(),
        ProfileOverrides {
            subtitle_scale: Some(1.5),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    h.controller.apply_profile("Scale");
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().subtitle_scale, 1.5);
    h.controller.adjust_subtitle_scale(0.1);
    assert!((h.controller.snapshot().subtitle_scale - 1.6).abs() < 1e-6);
    match h.take_command() {
        Some(PlaybackCommand::UpdateSubtitleStyle(style)) => {
            assert!((style.scale - 1.6).abs() < 1e-6);
        }
        other => panic!("expected UpdateSubtitleStyle, got {other:?}"),
    }
}

#[test]
fn capture_profile_records_eq_preset_only_when_enabled_and_not_custom() {
    let mut h = Harness::new(config());
    h.controller.capture_current_as_profile("Disabled");
    let profile = h
        .controller
        .config()
        .profiles
        .iter()
        .find(|profile| profile.name == "Disabled")
        .unwrap()
        .clone();
    assert_eq!(profile.overrides.eq_preset, None);
    h.controller.apply_profile("Disabled");
    assert!(!h.controller.snapshot().audio_eq.enabled);

    let mut eq = h.controller.snapshot().audio_eq;
    eq.enabled = true;
    eq.preset = AudioEqPreset::Rock;
    h.controller.set_audio_equalizer(eq);
    h.controller.capture_current_as_profile("Preset");
    let preset_profile = h
        .controller
        .config()
        .profiles
        .iter()
        .find(|profile| profile.name == "Preset")
        .unwrap()
        .clone();
    assert_eq!(
        preset_profile.overrides.eq_preset,
        Some(AudioEqPreset::Rock)
    );

    let mut eq = h.controller.snapshot().audio_eq;
    eq.enabled = true;
    eq.preset = AudioEqPreset::Custom;
    h.controller.set_audio_equalizer(eq);
    h.controller.capture_current_as_profile("Custom");
    let custom_profile = h
        .controller
        .config()
        .profiles
        .iter()
        .find(|profile| profile.name == "Custom")
        .unwrap()
        .clone();
    assert_eq!(custom_profile.overrides.eq_preset, None);
}

#[test]
fn capture_profile_updates_unicode_case_variant_and_persists() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut base = config();
    base.profiles = vec![PlaybackProfile::new(
        "Änime",
        ProfileConditions::default(),
        ProfileOverrides {
            speed: Some(1.25),
            ..ProfileOverrides::default()
        },
    )];
    base.save_to(&config_path).unwrap();
    let mut h = Harness::with_config_path(base, config_path.clone());

    let events = h.controller.capture_current_as_profile("änime");
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::ProfileSaved(name)) if name == "änime"
    )));
    assert!(!events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::ProfileSaveFailed(_))
    )));
    let profiles = &h.controller.config().profiles;
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].name, "änime");
    assert_eq!(profiles[0].overrides.speed, Some(1.0));
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.profiles.len(), 1);
    assert_eq!(persisted.profiles[0].name, "änime");
    assert_eq!(persisted.profiles[0].overrides.speed, Some(1.0));
    persisted.validate_profile_names().unwrap();
}

#[test]
fn capture_profile_failures_do_not_mutate_config_or_report_success() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let make = |name: &str| {
        PlaybackProfile::new(
            name,
            ProfileConditions::default(),
            ProfileOverrides::default(),
        )
    };

    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("not-a-directory");
    std::fs::write(&blocker, b"blocker").unwrap();
    let blocked_config_path = blocker.join("config.toml");
    let mut base = config();
    base.profiles = vec![make("Existing")];
    let mut h = Harness::with_config_path(base.clone(), blocked_config_path);
    let events = h.controller.capture_current_as_profile("New Profile");
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::ProfileSaveFailed(_))
    )));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::ProfileSaved(_))))
    );
    assert_eq!(h.controller.config(), &base);

    let mut duplicate = config();
    duplicate.profiles = vec![make("Anime"), make("anime")];
    let mut h = Harness::new(duplicate.clone());
    let events = h.controller.capture_current_as_profile("Music");
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::ProfileSaveFailed(_))
    )));
    assert!(
        !events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::ProfileSaved(_))))
    );
    assert_eq!(h.controller.config(), &duplicate);
}

#[test]
fn legacy_duplicate_profile_config_keeps_path_and_persists_profile_updates() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    std::fs::write(
        &config_path,
        r#"
            [[profiles]]
            name = "Änime"
            [profiles.overrides]
            speed = 1.25

            [[profiles]]
            name = "änime"

            [[profiles]]
            name = "  "
        "#,
    )
    .unwrap();
    let loaded = Config::load_from(&config_path).unwrap();
    assert_eq!(loaded.profiles.len(), 1);
    assert_eq!(loaded.profiles[0].name, "Änime");
    let mut h = Harness::with_config_path(loaded, config_path.clone());

    let events = h.controller.capture_current_as_profile("Saved");
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::ProfileSaved(name)) if name == "Saved"
    )));
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.profiles.len(), 2);
    assert!(persisted.profiles.iter().any(|p| p.name == "Änime"));
    assert!(persisted.profiles.iter().any(|p| p.name == "Saved"));
    persisted.validate_profile_names().unwrap();
}

#[test]
fn update_config_reapplies_edited_active_auto_profile_overrides() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.profiles.push(PlaybackProfile::new(
        "Movie",
        ProfileConditions {
            path_patterns: vec!["movie".into()],
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            speed: Some(1.25),
            shaders: Some(vec!["/old.glsl".into()]),
            ..ProfileOverrides::default()
        },
    ));
    cfg.save_to(&config_path).unwrap();
    let mut h = Harness::with_config_path(cfg.clone(), config_path.clone());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/movie.mkv".into())],
        0,
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 120.0, true)));
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Movie")
    );
    assert_eq!(h.controller.snapshot().speed, 1.25);
    assert_eq!(h.controller.snapshot().active_shaders, vec!["/old.glsl"]);

    let mut next = cfg;
    next.profiles[0].overrides.speed = Some(1.75);
    next.profiles[0].overrides.shaders = Some(vec!["/new.glsl".into()]);
    let events = h.controller.update_config(next).unwrap();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Movie")
    );
    assert_eq!(h.controller.snapshot().speed, 1.75);
    assert_eq!(h.controller.snapshot().active_shaders, vec!["/new.glsl"]);
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetSpeed(1.75)));
    assert!(
        commands.contains(&PlaybackCommand::SetGlslShaders(vec![PathBuf::from(
            "/new.glsl"
        )]))
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetSpeed(1.0)))
    );
    let persisted = Config::load_from(&config_path).unwrap();
    assert_eq!(persisted.profiles[0].overrides.speed, Some(1.75));
    assert_eq!(
        persisted.profiles[0].overrides.shaders,
        Some(vec!["/new.glsl".to_string()])
    );
}

#[test]
fn update_config_reapplies_edited_active_manual_profile_and_preserves_pin() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.profiles.push(PlaybackProfile::new(
        "Manual",
        ProfileConditions::default(),
        ProfileOverrides {
            speed: Some(1.5),
            shaders: Some(vec!["/old.glsl".into()]),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg.clone());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/clip.mkv".into())],
        0,
    );
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("clip", 120.0, true)));
    let _ = h.drain_commands();
    h.controller.apply_profile("Manual");
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Manual")
    );
    assert_eq!(h.controller.snapshot().speed, 1.5);

    let mut next = cfg;
    next.profiles[0].overrides.speed = Some(2.0);
    next.profiles[0].overrides.shaders = Some(vec!["/new.glsl".into()]);
    h.controller.update_config(next).unwrap();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Manual")
    );
    assert_eq!(h.controller.snapshot().speed, 2.0);
    assert_eq!(h.controller.snapshot().active_shaders, vec!["/new.glsl"]);
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetSpeed(2.0)));
    assert!(
        commands.contains(&PlaybackCommand::SetGlslShaders(vec![PathBuf::from(
            "/new.glsl"
        )]))
    );

    // The manual pin survives the config edit so later media/stat events do
    // not clear or replace the edited profile.
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("clip", 120.0, true)));
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Manual")
    );
    assert_eq!(h.controller.snapshot().speed, 2.0);
    assert_eq!(h.controller.snapshot().active_shaders, vec!["/new.glsl"]);
}

#[test]
fn update_config_reapplies_edited_active_profile_when_auto_profiles_disabled() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let mut cfg = config();
    cfg.auto_profiles_enabled = false;
    cfg.profiles.push(PlaybackProfile::new(
        "Preset",
        ProfileConditions::default(),
        ProfileOverrides {
            speed: Some(1.5),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg.clone());
    h.controller.apply_profile("Preset");
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Preset")
    );
    let mut next = cfg;
    next.profiles[0].overrides.speed = Some(2.0);
    h.controller.update_config(next).unwrap();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Preset")
    );
    assert_eq!(h.controller.snapshot().speed, 2.0);
    assert!(h.drain_commands().contains(&PlaybackCommand::SetSpeed(2.0)));
}

#[test]
fn pending_external_subtitles_are_cleared_on_failure_switch_and_clear() {
    let sub = PathBuf::from("/tmp/pending.srt");
    let mut h = Harness::new(config());

    // Load failure clears pending subtitles.
    h.controller
        .open_source_with_subtitles(MediaSource::Uri("https://x/bad".into()), vec![sub.clone()]);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::Error("load failed".into()));
    let _ = h.drain_commands();
    h.controller
        .open_source(MediaSource::Uri("https://x/good".into()));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("good", 60.0, true)));
    let commands = h.drain_commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::AddExternalSubtitle(_)))
    );

    // Switching to another item clears pending subtitles.
    h.controller
        .open_source_with_subtitles(MediaSource::Uri("https://x/one".into()), vec![sub.clone()]);
    let _ = h.drain_commands();
    h.controller
        .open_source(MediaSource::Uri("https://x/two".into()));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("two", 60.0, true)));
    let commands = h.drain_commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::AddExternalSubtitle(_)))
    );

    // Clearing the queue clears pending subtitles.
    h.controller
        .open_source_with_subtitles(MediaSource::Uri("https://x/three".into()), vec![sub]);
    let _ = h.drain_commands();
    h.controller.clear_playlist();
    let _ = h.drain_commands();
    h.controller
        .open_source(MediaSource::Uri("https://x/four".into()));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("four", 60.0, true)));
    let commands = h.drain_commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::AddExternalSubtitle(_)))
    );
}

#[test]
fn load_playlist_remaps_start_index_after_cue_expansion() {
    let dir = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(dir.path()).unwrap();
    let audio = dir.join("album.flac");
    let song = dir.join("song.mp3");
    let cue = dir.join("album.cue");
    std::fs::write(&audio, b"fake").unwrap();
    std::fs::write(&song, b"fake").unwrap();
    std::fs::write(
        &cue,
        "FILE \"album.flac\" WAVE\n\
         TRACK 01 AUDIO\nTITLE \"One\"\nINDEX 01 00:00:00\n\
         TRACK 02 AUDIO\nTITLE \"Two\"\nINDEX 01 01:00:00\n",
    )
    .unwrap();
    let mut h = Harness::new(config());
    h.controller
        .open_source(MediaSource::LocalPath(song.clone()));
    assert_eq!(h.controller.playlist().len(), 4);
    assert_eq!(h.controller.playlist().current_index(), Some(3));
    assert_eq!(
        h.controller.playlist().current().unwrap().source,
        MediaSource::LocalPath(song.clone())
    );
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::Load {
        source: MediaSource::LocalPath(song),
        start_position_secs: None,
    }));

    let mut h = Harness::new(config());
    h.controller
        .open_source(MediaSource::LocalPath(audio.clone()));
    assert_eq!(h.controller.playlist().current_index(), Some(2));
    assert_eq!(
        h.controller.playlist().current().unwrap().source,
        MediaSource::LocalPath(audio.clone())
    );
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::Load {
        source: MediaSource::LocalPath(audio),
        start_position_secs: None,
    }));
}

#[test]
fn add_current_to_playlist_preserves_cue_range() {
    let mut h = Harness::new(config());
    let item = PlaylistItem {
        source: MediaSource::Uri("https://x/album.flac".into()),
        title: "Track Two".into(),
        duration_secs: Some(45.0),
        start_secs: Some(60.0),
        end_secs: Some(105.0),
    };
    h.controller.open_resolved_items(vec![item], false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "backing", 240.0, false,
        )));
    let _ = h.drain_commands();
    h.controller.create_saved_playlist("CUE");
    let id = h.controller.saved_playlists()[0].id;
    h.controller.add_current_to_playlist(id);
    let items = h.controller.saved_playlist_items(id);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Track Two");
    assert_eq!(items[0].start_secs, Some(60.0));
    assert_eq!(items[0].end_secs, Some(105.0));
    assert_eq!(items[0].duration_secs, Some(45.0));
}

// ------------------------------------------------------------------
// Playback queue, opening and CUE regression coverage
// ------------------------------------------------------------------

#[test]
fn explicit_missing_or_unrecognized_file_never_opens_siblings() {
    let dir = tempfile::tempdir().unwrap();
    media_file(dir.path(), "sibling.mp4");
    let notes = dir.path().join("notes.txt");
    std::fs::write(&notes, b"x").unwrap();
    let missing = dir.path().join("missing.mp4");

    let mut h = Harness::new(config());
    let events = h.controller.open_source(MediaSource::LocalPath(missing));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("File not found"))),
        "expected missing-file OSD, got {events:?}"
    );
    assert!(h.controller.playlist().is_empty());
    assert!(h.controller.snapshot().source.is_none());
    assert!(h.drain_commands().is_empty());

    let events = h.controller.open_source(MediaSource::LocalPath(notes));
    assert!(
        events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Unsupported"))
        ),
        "expected unsupported-file OSD, got {events:?}"
    );
    assert!(h.controller.playlist().is_empty());
    assert!(h.controller.snapshot().source.is_none());
    assert!(h.drain_commands().is_empty());
}

#[test]
fn explicit_batches_and_directories_do_not_duplicate_siblings() {
    let dir = tempfile::tempdir().unwrap();
    let dir = std::fs::canonicalize(dir.path()).unwrap();
    let a = media_file(&dir, "a.mp4");
    let b = media_file(&dir, "b.mkv");
    let c = media_file(&dir, "c.mp3");

    // Explicit multi-file invocation keeps only the named entries.
    let mut h = Harness::new(config());
    let events = h.controller.open_sources(vec![
        MediaSource::LocalPath(a.clone()),
        MediaSource::LocalPath(b.clone()),
    ]);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    let titles: Vec<_> = h
        .controller
        .playlist()
        .items()
        .iter()
        .map(|item| item.title.clone())
        .collect();
    assert_eq!(titles, vec!["a.mp4", "b.mkv"]);
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::LocalPath(a.clone()),
            start_position_secs: None,
        })
    );

    // Directory + explicit file from that directory deduplicates the overlap.
    let mut h = Harness::new(config());
    h.controller.open_sources(vec![
        MediaSource::LocalPath(dir.clone()),
        MediaSource::LocalPath(b.clone()),
    ]);
    assert_eq!(h.controller.playlist().len(), 3);
    assert_eq!(
        h.controller
            .playlist()
            .items()
            .iter()
            .map(|item| item.title.clone())
            .collect::<Vec<_>>(),
        vec!["a.mp4", "b.mkv", "c.mp3"]
    );

    // Enqueuing a directory plus an explicit duplicate sibling also dedups.
    let mut h = Harness::new(config());
    h.controller.enqueue_sources(vec![
        MediaSource::LocalPath(dir.clone()),
        MediaSource::LocalPath(c),
    ]);
    assert_eq!(h.controller.playlist().len(), 3);
    assert_eq!(h.controller.playlist().current_index(), Some(0));

    // Single-file discovery still keeps the sibling queue behavior.
    let mut h = Harness::new(config());
    h.controller.open_source(MediaSource::LocalPath(b.clone()));
    assert_eq!(h.controller.playlist().len(), 3);
    assert_eq!(h.controller.playlist().current_index(), Some(1));
}

#[test]
fn repeated_stop_and_stop_then_remove_or_clear_preserve_resume() {
    fn loaded_with_position(source: &str, position: f64) -> Harness {
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri(source.into())], 0);
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position,
                duration: 100.0,
            });
        let _ = h.drain_commands();
        h
    }

    // Repeated stop must not overwrite the saved resume position with 0.
    let source = "https://x/repeat-stop.mkv";
    let uri = MediaSource::Uri(source.into()).storage_uri();
    let mut h = loaded_with_position(source, 25.0);
    h.controller.stop();
    let _ = h.drain_commands();
    assert_eq!(h.controller.db().resume_position(&uri).unwrap(), Some(25.0));
    assert!(h.controller.stop().is_empty());
    assert_eq!(h.controller.db().resume_position(&uri).unwrap(), Some(25.0));

    // Clearing the queue after stop must keep the resume position.
    let events = h.controller.clear_playlist();
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.db().resume_position(&uri).unwrap(), Some(25.0));

    // Removing the stopped queue entry must keep the resume position too.
    let source = "https://x/remove-stop.mkv";
    let uri = MediaSource::Uri(source.into()).storage_uri();
    let mut h = loaded_with_position(source, 33.0);
    h.controller.stop();
    let _ = h.drain_commands();
    h.controller.remove_playlist_item(0);
    assert_eq!(h.controller.db().resume_position(&uri).unwrap(), Some(33.0));
}

#[test]
fn cue_seek_and_restart_are_constrained_to_active_range() {
    let source = MediaSource::Uri("https://x/album.flac".into());
    let item = PlaylistItem {
        source,
        title: "Track Two".into(),
        duration_secs: Some(60.0),
        start_secs: Some(60.0),
        end_secs: Some(120.0),
    };
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(vec![item], false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            240.0,
            false,
        )));
    let _ = h.drain_commands();

    h.controller.seek_absolute(10.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(60.0)));
    assert_eq!(h.controller.snapshot().position, 60.0);

    h.controller.seek_absolute(999.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(120.0)));
    assert_eq!(h.controller.snapshot().position, 120.0);

    h.controller.seek_relative(-200.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(60.0)));

    h.controller.seek_absolute(90.0);
    let _ = h.take_command();
    h.controller.previous_track();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(60.0)));
    assert_eq!(h.controller.snapshot().position, 60.0);
}

#[test]
fn cue_track_range_snapshot_populates_on_load_switch_and_clears_on_reset() {
    let source = MediaSource::Uri("https://x/album.flac".into());
    let items = vec![
        PlaylistItem {
            source: source.clone(),
            title: "Track One".into(),
            duration_secs: Some(20.0),
            start_secs: Some(10.0),
            end_secs: Some(30.0),
        },
        PlaylistItem {
            source,
            title: "Track Two".into(),
            duration_secs: None,
            start_secs: Some(40.0),
            end_secs: None,
        },
    ];
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().track_range_start, Some(10.0));
    assert_eq!(h.controller.snapshot().track_range_end, Some(30.0));
    assert_eq!(h.controller.snapshot().display_duration(), 20.0);

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("album", 120.0, false)));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 25.0,
            duration: 120.0,
        });
    assert_eq!(h.controller.snapshot().display_position(), 15.0);

    h.controller.play_index(1);
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().track_range_start, Some(40.0));
    assert_eq!(h.controller.snapshot().track_range_end, None);

    h.controller.clear_playlist();
    assert_eq!(h.controller.snapshot().track_range_start, None);
    assert_eq!(h.controller.snapshot().track_range_end, None);
    assert_eq!(h.controller.snapshot().display_position(), 0.0);
    assert_eq!(h.controller.snapshot().display_duration(), 0.0);
}

#[test]
fn begin_load_populates_track_range_from_active_playlist_item() {
    let mut state = PlayerState::new(&config());
    state.playlist_mut().set_items(vec![PlaylistItem {
        source: MediaSource::Uri("https://x/track".into()),
        title: "Track".into(),
        duration_secs: Some(60.0),
        start_secs: Some(60.0),
        end_secs: Some(120.0),
    }]);
    let _ = state.playlist_mut().select(0);
    state.begin_load(MediaSource::Uri("https://x/track".into()), Some(60.0));
    assert_eq!(state.snapshot().track_range_start, Some(60.0));
    assert_eq!(state.snapshot().track_range_end, Some(120.0));
    state.set_playback_range(Some(30.0), None);
    assert_eq!(state.snapshot().track_range_start, Some(30.0));
    assert_eq!(state.snapshot().track_range_end, None);
}

#[test]
fn seek_track_relative_maps_bounded_range_to_absolute_seek() {
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(
        vec![PlaylistItem {
            source: MediaSource::Uri("https://x/album.flac".into()),
            title: "Track Two".into(),
            duration_secs: Some(60.0),
            start_secs: Some(60.0),
            end_secs: Some(120.0),
        }],
        false,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            240.0,
            false,
        )));
    let _ = h.drain_commands();

    let events = h.controller.seek_track_relative(-10.0);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(60.0)));
    assert_eq!(h.controller.snapshot().position, 60.0);

    h.controller.seek_track_relative(40.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(100.0)));
    assert_eq!(h.controller.snapshot().position, 100.0);

    h.controller.seek_track_relative(999.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(120.0)));
    assert_eq!(h.controller.snapshot().position, 120.0);

    assert!(h.controller.seek_track_relative(f64::NAN).is_empty());
    assert!(h.controller.seek_track_relative(f64::INFINITY).is_empty());
    assert_eq!(h.take_command(), None);
}

#[test]
fn seek_track_relative_handles_open_ended_and_unknown_duration_tracks() {
    let mut open = Harness::new(config());
    open.controller.open_resolved_items(
        vec![PlaylistItem {
            source: MediaSource::Uri("https://x/album.flac".into()),
            title: "Final Track".into(),
            duration_secs: None,
            start_secs: Some(150.0),
            end_secs: None,
        }],
        false,
    );
    let _ = open.drain_commands();
    open.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("album", 240.0, false)));
    let _ = open.drain_commands();

    open.controller.seek_track_relative(30.0);
    assert_eq!(
        open.take_command(),
        Some(PlaybackCommand::SeekAbsolute(180.0))
    );
    assert_eq!(open.controller.snapshot().position, 180.0);
    open.controller.seek_track_relative(999.0);
    assert_eq!(
        open.take_command(),
        Some(PlaybackCommand::SeekAbsolute(240.0))
    );

    let mut unknown = Harness::new(config());
    unknown.controller.open_resolved_items(
        vec![PlaylistItem {
            source: MediaSource::Uri("https://x/unknown.flac".into()),
            title: "Bounded Unknown".into(),
            duration_secs: None,
            start_secs: Some(60.0),
            end_secs: Some(120.0),
        }],
        false,
    );
    let _ = unknown.drain_commands();
    unknown
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("album", 0.0, false)));
    let _ = unknown.drain_commands();
    assert_eq!(unknown.controller.snapshot().duration, 0.0);
    unknown.controller.seek_track_relative(30.0);
    assert_eq!(
        unknown.take_command(),
        Some(PlaybackCommand::SeekAbsolute(90.0))
    );
    unknown.controller.seek_track_relative(999.0);
    assert_eq!(
        unknown.take_command(),
        Some(PlaybackCommand::SeekAbsolute(120.0))
    );

    let mut open_unknown = Harness::new(config());
    open_unknown.controller.open_resolved_items(
        vec![PlaylistItem {
            source: MediaSource::Uri("https://x/open-unknown.flac".into()),
            title: "Open Unknown".into(),
            duration_secs: None,
            start_secs: Some(60.0),
            end_secs: None,
        }],
        false,
    );
    let _ = open_unknown.drain_commands();
    open_unknown
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("album", 0.0, false)));
    let _ = open_unknown.drain_commands();
    assert_eq!(open_unknown.controller.snapshot().display_duration(), 0.0);
    open_unknown.controller.seek_track_relative(30.0);
    assert_eq!(
        open_unknown.take_command(),
        Some(PlaybackCommand::SeekAbsolute(90.0))
    );
    assert_eq!(open_unknown.controller.snapshot().position, 90.0);
}

#[test]
fn seek_track_relative_matches_absolute_seek_for_ordinary_files() {
    let mut h = Harness::new(config());
    assert!(h.controller.seek_track_relative(10.0).is_empty());
    assert_eq!(h.take_command(), None);

    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mp4".into())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 120.0, true)));
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().track_range_start, None);
    assert_eq!(h.controller.snapshot().track_range_end, None);

    let events = h.controller.seek_track_relative(42.0);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(42.0)));
    assert_eq!(h.controller.snapshot().position, 42.0);
    h.controller.seek_track_relative(999.0);
    assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(120.0)));
    assert_eq!(h.controller.snapshot().position, 120.0);
}

#[test]
fn cue_progress_does_not_overwrite_full_file_resume() {
    let source = MediaSource::Uri("https://x/cue-album.flac".into());
    let uri = source.storage_uri();
    let db = LibraryDb::open_in_memory().unwrap();
    db.save_position(&uri, "full album", 42.0, 240.0, Some(1), Some(2), None)
        .unwrap();
    let mut h = Harness::with_db(db, config());
    let items = vec![
        PlaylistItem {
            source: source.clone(),
            title: "Track One".into(),
            duration_secs: Some(60.0),
            start_secs: Some(0.0),
            end_secs: Some(60.0),
        },
        PlaylistItem {
            source: source.clone(),
            title: "Track Two".into(),
            duration_secs: Some(60.0),
            start_secs: Some(60.0),
            end_secs: Some(120.0),
        },
    ];
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            240.0,
            false,
        )));
    // Periodic position writes (>=5s) while playing a CUE track.
    for position in [6.0, 12.0, 18.0, 24.0] {
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position,
                duration: 240.0,
            });
    }
    h.controller.pause();
    h.controller.stop();
    let entry = h.controller.db().get_resume(&uri).unwrap().unwrap();
    assert_eq!(entry.position_secs, 42.0);
    assert_eq!(entry.audio_track, Some(1));
    assert_eq!(entry.subtitle_track, Some(2));
    assert!(!h.controller.db().is_watched(&uri).unwrap());

    // Natural EOF of a CUE range must not mark the backing file watched or
    // reset its saved full-file position either.
    let source = MediaSource::Uri("https://x/cue-eof.flac".into());
    let uri = source.storage_uri();
    let db = LibraryDb::open_in_memory().unwrap();
    db.save_position(&uri, "full album", 42.0, 240.0, None, None, None)
        .unwrap();
    let mut h = Harness::with_db(db, config());
    h.controller.open_resolved_items(
        vec![PlaylistItem {
            source,
            title: "Short Track".into(),
            duration_secs: Some(30.0),
            start_secs: Some(0.0),
            end_secs: Some(30.0),
        }],
        false,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            240.0,
            false,
        )));
    h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert_eq!(h.controller.db().resume_position(&uri).unwrap(), Some(42.0));
    assert!(!h.controller.db().is_watched(&uri).unwrap());
}

#[test]
fn queue_reset_clears_profile_overrides_in_backend() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let mut cfg = config();
    cfg.auto_profiles_enabled = false;
    cfg.video.deband = false;
    cfg.speed = 1.0;
    cfg.profiles.push(PlaybackProfile::new(
        "Cinema",
        ProfileConditions::default(),
        ProfileOverrides {
            deband: Some(true),
            speed: Some(1.5),
            shaders: Some(vec!["/tmp/cinema.glsl".into()]),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    let _ = h.drain_commands();
    h.controller.apply_profile("Cinema");
    let _ = h.drain_commands();
    assert!(h.controller.snapshot().deband);
    assert_eq!(h.controller.snapshot().speed, 1.5);

    h.controller.clear_playlist();
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::Stop));
    assert!(commands.contains(&PlaybackCommand::SetDeband(false)));
    assert!(commands.contains(&PlaybackCommand::SetSpeed(1.0)));
    assert!(commands.contains(&PlaybackCommand::SetGlslShaders(Vec::new())));
    let snapshot = h.controller.snapshot();
    assert!(!snapshot.deband);
    assert_eq!(snapshot.speed, 1.0);
    assert_eq!(snapshot.active_profile, None);
}

#[test]
fn profile_exit_restores_prior_session_equalizer() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};

    let mut cfg = config();
    cfg.auto_profiles_enabled = false;
    cfg.profiles.push(PlaybackProfile::new(
        "Vocal Profile",
        ProfileConditions::default(),
        ProfileOverrides {
            eq_preset: Some(AudioEqPreset::Vocal),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    let session_eq = AudioEqualizer {
        enabled: true,
        ..AudioEqualizer::default()
    }
    .with_preset(AudioEqPreset::Rock);
    h.controller.set_audio_equalizer(session_eq);
    let _ = h.drain_commands();

    h.controller.apply_profile("Vocal Profile");
    assert_eq!(
        h.controller.snapshot().audio_eq.preset,
        AudioEqPreset::Vocal
    );
    let _ = h.drain_commands();

    h.controller.clear_active_profile();
    assert_eq!(h.controller.snapshot().audio_eq, session_eq);
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SetAudioEqualizer(session_eq))
    );

    // Settings updates that clear the active profile also restore it.
    h.controller.apply_profile("Vocal Profile");
    let _ = h.drain_commands();
    let mut next = config();
    next.auto_profiles_enabled = false;
    h.controller.update_config(next).unwrap();
    assert_eq!(h.controller.snapshot().audio_eq, session_eq);
    assert!(
        h.drain_commands()
            .contains(&PlaybackCommand::SetAudioEqualizer(session_eq))
    );
}

#[test]
fn sequenced_backend_ignores_stale_events_until_load_marker() {
    struct SequencedBackend {
        commands: crossbeam_channel::Sender<PlaybackCommand>,
        events: Receiver<PlaybackEvent>,
    }
    impl PlaybackBackend for SequencedBackend {
        fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
            self.commands
                .send(cmd)
                .map_err(|err| CoreError::Backend(err.to_string()))
        }
        fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
            self.events.clone()
        }
        fn shutdown(&self) {}
        fn sequences_events(&self) -> bool {
            true
        }
    }

    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events) = crossbeam_channel::unbounded();
    let backend = Arc::new(SequencedBackend {
        commands: cmd_tx,
        events,
    });
    let db = LibraryDb::open_in_memory().unwrap();
    let mut controller = PlaybackController::new(backend, db, config());
    let source = MediaSource::Uri("https://x/next.mkv".into());
    controller.load_playlist_and_play(vec![source.clone()], 0);
    let _ = commands.try_recv();

    // Events queued before the backend's LoadStarted marker are stale.
    let events = controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
        "previous file",
        50.0,
        true,
    )));
    assert!(events.is_empty());
    assert_eq!(controller.snapshot().status, PlaybackStatus::Loading);

    // Global, non-file-scoped events are still processed during the fence.
    let events = controller.handle_backend_event(PlaybackEvent::AudioDevicesUpdated {
        devices: vec![AudioDeviceInfo {
            name: "pipewire/hdmi".into(),
            description: "HDMI".into(),
        }],
        active: "pipewire/hdmi".into(),
    });
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.snapshot().active_audio_device, "pipewire/hdmi");
    let events = controller.handle_backend_event(PlaybackEvent::VolumeChanged {
        volume: 42.0,
        muted: true,
    });
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.snapshot().volume, 42.0);
    let events = controller.handle_backend_event(PlaybackEvent::SpeedChanged(1.75));
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.snapshot().speed, 1.75);
    let events = controller.handle_backend_event(PlaybackEvent::ScreenshotSaved(PathBuf::from(
        "/tmp/shot.png",
    )));
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(message) if message.to_english_string().contains("Screenshot saved")
    )));
    let events = controller.handle_backend_event(PlaybackEvent::ScreenshotFailed("boom".into()));
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(message) if message.to_english_string().contains("Screenshot failed")
    )));

    controller.handle_backend_event(PlaybackEvent::LoadStarted {
        source: source.clone(),
    });
    let events = controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
        "next.mkv", 100.0, true,
    )));
    assert!(!events.is_empty());
    assert_eq!(controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(controller.snapshot().title, "next.mkv");

    // After Stop, delayed old EOF/error events are ignored until StopApplied.
    controller.stop();
    let _ = commands.try_recv();
    let events = controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert!(events.is_empty());
    assert_eq!(controller.snapshot().status, PlaybackStatus::Stopped);
    controller.handle_backend_event(PlaybackEvent::StopApplied);
    // After the StopApplied marker the stream is synchronized again and new
    // loads are processed normally.
    let after = MediaSource::Uri("https://x/after-stop.mkv".into());
    controller.load_playlist_and_play(vec![after.clone()], 0);
    let _ = commands.try_recv();
    controller.handle_backend_event(PlaybackEvent::LoadStarted { source: after });
    controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
        "after-stop.mkv",
        60.0,
        true,
    )));
    assert_eq!(controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(controller.snapshot().title, "after-stop.mkv");
}

#[test]
fn save_queue_overwrite_requires_confirmation_and_duplicate_create_reports_exists() {
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/old.mp4".into())], 0);
    h.controller.save_queue_as_playlist("Mix");
    assert_eq!(h.controller.saved_playlists().len(), 1);
    let id = h.controller.saved_playlists()[0].id;
    let original = h.controller.saved_playlist_items(id);
    let first_title = original.first().map(|item| item.title.clone());

    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/new.mp4".into())], 0);
    let events = h.controller.save_queue_as_playlist("Mix");
    assert!(!events.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("already exists"))
    ));
    let items = h.controller.saved_playlist_items(id);
    assert_eq!(items.first().map(|item| item.title.clone()), first_title);
    assert_eq!(h.controller.saved_playlists().len(), 1);

    let events = h
        .controller
        .save_queue_as_playlist_with_overwrite("Mix", true);
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    let items = h.controller.saved_playlist_items(id);
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "new.mp4");
    assert_eq!(h.controller.saved_playlists().len(), 1);

    let events = h.controller.create_saved_playlist("Mix");
    assert!(!events.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("already exists"))
    ));
    assert_eq!(h.controller.saved_playlists().len(), 1);
}

#[test]
fn favorites_controller_lists_entries_beyond_500() {
    let mut h = Harness::new(config());
    for index in 0..510 {
        h.controller.toggle_favorite(
            &format!("/favorites/{index:03}.mp4"),
            &format!("Favorite {index:03}"),
            MediaKind::Video,
        );
    }
    assert_eq!(h.controller.favorites("").len(), 510);
    assert_eq!(
        h.controller.db().list_favorites("", 500).unwrap().len(),
        500
    );
    assert_eq!(
        h.controller
            .db()
            .list_favorites("", usize::MAX)
            .unwrap()
            .len(),
        510
    );
}

#[test]
fn preload_auto_profile_applies_languages_and_hwdec_before_load() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.profiles.push(PlaybackProfile::new(
        "Anime",
        ProfileConditions {
            path_patterns: vec!["movie.mkv".into()],
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            hwdec: Some(HwDecMode::NvDec),
            preferred_audio_langs: Some("ja".into()),
            preferred_subtitle_langs: Some("zh".into()),
            deband: Some(true),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    let events = h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/movie.mkv".into())],
        0,
    );
    assert!(
        events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Anime"))
        )
    );
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Anime")
    );
    let commands = h.drain_commands();
    let load_index = commands
        .iter()
        .position(|command| matches!(command, PlaybackCommand::Load { .. }))
        .expect("Load command");
    let hwdec_index = commands
        .iter()
        .position(|command| *command == PlaybackCommand::SetHwDecMode(HwDecMode::NvDec))
        .expect("hwdec command");
    let langs_index = commands
        .iter()
        .position(|command| {
            *command
                == PlaybackCommand::SetPreferredLanguages {
                    audio: "ja".into(),
                    subtitle: "zh".into(),
                }
        })
        .expect("preferred languages command");
    assert!(hwdec_index < load_index);
    assert!(langs_index < load_index);
}

#[test]
fn post_load_profile_match_reselects_matching_audio_and_subtitle_tracks() {
    for tracks_first in [true, false] {
        check_profile_track_order(tracks_first);
    }
}

fn check_profile_track_order(tracks_first: bool) {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.profiles.push(PlaybackProfile::new(
        "HDR Anime",
        ProfileConditions {
            hdr_only: true,
            min_height: Some(1080),
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            preferred_audio_langs: Some("ja".into()),
            preferred_subtitle_langs: Some("zh".into()),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/show.mkv".into())],
        0,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("show", 120.0, true)));
    let tracks = PlaybackEvent::TracksUpdated {
        audio: vec![
            TrackInfo {
                id: 1,
                track_type: TrackType::Audio,
                title: Some("English".into()),
                lang: Some("eng".into()),
                codec: Some("aac".into()),
                selected: true,
                external: false,
                external_filename: None,
                default: true,
            },
            TrackInfo {
                id: 2,
                track_type: TrackType::Audio,
                title: Some("Japanese".into()),
                lang: Some("jpn".into()),
                codec: Some("aac".into()),
                selected: false,
                external: false,
                external_filename: None,
                default: false,
            },
        ],
        subtitle: vec![
            TrackInfo {
                id: 10,
                track_type: TrackType::Subtitle,
                title: Some("English".into()),
                lang: Some("eng".into()),
                codec: Some("subrip".into()),
                selected: false,
                external: false,
                external_filename: None,
                default: false,
            },
            TrackInfo {
                id: 11,
                track_type: TrackType::Subtitle,
                title: Some("Chinese".into()),
                lang: Some("chi".into()),
                codec: Some("ass".into()),
                selected: false,
                external: false,
                external_filename: None,
                default: false,
            },
        ],
    };
    if tracks_first {
        h.controller.handle_backend_event(tracks.clone());
    }
    let _ = h.drain_commands();
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_width: 3840,
            video_height: 2160,
            color_transfer: "pq".into(),
            ..MediaStats::default()
        }));
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("HDR Anime"))
    ));
    if !tracks_first {
        h.controller.handle_backend_event(tracks.clone());
    }
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetPreferredLanguages {
        audio: "ja".into(),
        subtitle: "zh".into(),
    }));
    assert!(commands.contains(&PlaybackCommand::SetAudioTrack(Some(2))));
    assert!(commands.contains(&PlaybackCommand::SetSubtitleTrack(Some(11))));
    assert_eq!(h.controller.snapshot().active_audio_track, Some(2));
    assert_eq!(h.controller.snapshot().active_subtitle_track, Some(11));
    h.controller.handle_backend_event(tracks);
    assert!(!h.drain_commands().iter().any(|cmd| matches!(
        cmd,
        PlaybackCommand::SetAudioTrack(_) | PlaybackCommand::SetSubtitleTrack(_)
    )));
}

#[test]
fn update_config_diffs_unchanged_fields_and_preserves_active_auto_profile() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut h = Harness::new(config());
    h.controller.set_speed(2.25);
    let _ = h.drain_commands();
    let mut next = config();
    next.volume = 80.0;
    h.controller.update_config(next).unwrap();
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetVolume(80.0)));
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetSpeed(_))),
        "unchanged config speed must not clobber live session speed: {commands:?}"
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetHwDecMode(_))),
        "unchanged hwdec must not be re-applied: {commands:?}"
    );
    assert_eq!(h.controller.snapshot().speed, 2.25);

    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.profiles.push(PlaybackProfile::new(
        "Movie",
        ProfileConditions {
            path_patterns: vec!["movie".into()],
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            deband: Some(true),
            speed: Some(1.25),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg.clone());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/movie.mkv".into())],
        0,
    );
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Movie")
    );
    let mut next = cfg;
    next.volume = 70.0;
    let events = h.controller.update_config(next).unwrap();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Movie"),
        "settings update must not silently clear matching auto profile"
    );
    assert!(h.controller.snapshot().deband);
    assert!((h.controller.snapshot().speed - 1.25).abs() < 1e-6);
    assert!(events.iter().all(
        |event| !matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("cleared"))
    ));
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetVolume(70.0)));
    assert!(!commands.contains(&PlaybackCommand::SetSpeed(1.0)));
}

#[test]
fn profile_overridable_setters_do_not_mutate_base_config_while_profile_active() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut base = config();
    base.auto_profiles_enabled = false;
    base.profiles.push(PlaybackProfile::new(
        "Profile",
        ProfileConditions::default(),
        ProfileOverrides {
            deband: Some(false),
            interpolation: Some(false),
            deinterlace: Some(DeinterlaceMode::Off),
            tone_mapping: Some(ToneMappingMode::Auto),
            audio_normalization: Some(AudioNormalization::Off),
            hwdec: Some(HwDecMode::AutoSafe),
            subtitle_scale: Some(1.0),
            preferred_audio_langs: Some("en".into()),
            preferred_subtitle_langs: Some("en".into()),
            ..ProfileOverrides::default()
        },
    ));
    base.save_to(&config_path).unwrap();
    let base_before = base.clone();
    let mut h = Harness::with_config_path(base, config_path.clone());
    h.controller.apply_profile("Profile");
    let _ = h.drain_commands();
    h.controller.set_deband(true);
    h.controller.set_interpolation(true);
    h.controller.set_deinterlace(DeinterlaceMode::Auto);
    h.controller.set_tone_mapping(ToneMappingMode::Spline);
    h.controller
        .set_audio_normalization(AudioNormalization::EbuR128);
    h.controller.set_hwdec(HwDecMode::NvDec);
    h.controller.adjust_subtitle_scale(0.25);
    h.controller.set_preferred_languages("ja", "zh");
    let _ = h.drain_commands();
    assert_eq!(h.controller.config(), &base_before);
    assert_eq!(
        Config::load_from(&config_path).unwrap(),
        base_before,
        "base config.toml must remain unchanged while profile is active"
    );
    let snapshot = h.controller.snapshot();
    assert!(snapshot.deband);
    assert!(snapshot.interpolation);
    assert_eq!(snapshot.deinterlace, DeinterlaceMode::Auto);
    assert_eq!(snapshot.tone_mapping, ToneMappingMode::Spline);
    assert_eq!(snapshot.audio_normalization, AudioNormalization::EbuR128);
    assert_eq!(snapshot.hwdec_requested, HwDecMode::NvDec);
    assert!((snapshot.subtitle_scale - 1.25).abs() < 1e-6);

    // Capturing the profile reveals the updated overrides.
    h.controller.capture_current_as_profile("Captured");
    let captured = h
        .controller
        .config()
        .profiles
        .iter()
        .find(|profile| profile.name == "Captured")
        .expect("captured profile");
    assert_eq!(captured.overrides.deband, Some(true));
    assert_eq!(captured.overrides.interpolation, Some(true));
    assert_eq!(captured.overrides.deinterlace, Some(DeinterlaceMode::Auto));
    assert_eq!(
        captured.overrides.tone_mapping,
        Some(ToneMappingMode::Spline)
    );
    assert_eq!(
        captured.overrides.audio_normalization,
        Some(AudioNormalization::EbuR128)
    );
    assert_eq!(captured.overrides.hwdec, Some(HwDecMode::NvDec));
    assert_eq!(captured.overrides.subtitle_scale, Some(1.25));
    assert_eq!(
        captured.overrides.preferred_audio_langs.as_deref(),
        Some("ja")
    );
    assert_eq!(
        captured.overrides.preferred_subtitle_langs.as_deref(),
        Some("zh")
    );
}

#[test]
fn skipping_final_outro_marks_watched_clears_resume_and_honors_end_of_file_timer() {
    let mut cfg = config();
    cfg.chapter_skip.mode = SkipChapterMode::AutoSkip;
    let mut h = Harness::new(cfg);
    let first = MediaSource::Uri("https://example.com/first.mp4".into());
    let second = MediaSource::Uri("https://example.com/second.mp4".into());
    let first_uri = first.storage_uri();
    h.controller
        .load_playlist_and_play(vec![first.clone(), second.clone()], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("first", 120.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 30.0,
            duration: 120.0,
        });
    assert_eq!(
        h.controller.db().resume_position(&first_uri).unwrap(),
        Some(30.0)
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(vec![ChapterInfo {
            index: 0,
            title: "Ending".into(),
            start_secs: 0.0,
        }]));
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert!(h.controller.db().is_watched(&first_uri).unwrap());
    assert_eq!(
        h.controller.db().resume_position(&first_uri).unwrap(),
        Some(0.0)
    );
    assert!(
        !h.controller
            .db()
            .recent_in_progress(10)
            .unwrap()
            .iter()
            .any(|entry| entry.uri == first_uri)
    );
    assert!(h.drain_commands().iter().any(|command| matches!(
    command,
    PlaybackCommand::Load { source: MediaSource::Uri(uri), .. } if uri == "https://example.com/second.mp4"
)));

    // With an EndOfFile sleep timer armed, skipping the final outro marks the
    // episode watched but suppresses advancing to the next queue item.
    let mut cfg = config();
    cfg.chapter_skip.mode = SkipChapterMode::AutoSkip;
    let mut h = Harness::new(cfg);
    h.controller
        .load_playlist_and_play(vec![first.clone(), second], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("first", 120.0, true)));
    let _ = h
        .controller
        .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Quit);
    let _ = h.drain_commands();
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(vec![ChapterInfo {
            index: 0,
            title: "Ending".into(),
            start_secs: 0.0,
        }]));
    assert!(events.contains(&ControllerEvent::SleepTimerTriggeredQuit));
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    assert!(h.controller.db().is_watched(&first_uri).unwrap());
    assert_eq!(
        h.controller.db().resume_position(&first_uri).unwrap(),
        Some(0.0)
    );
    assert!(
        !h.drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::Load { .. }))
    );
}

#[test]
fn remove_active_item_saves_before_cursor_change_and_queue_is_persisted() {
    let db = LibraryDb::open_in_memory().unwrap();
    let mut h = Harness::with_db(db, config());
    let first = MediaSource::Uri("https://example.com/first.mp4".into());
    let first_uri = first.storage_uri();
    let items = vec![
        PlaylistItem::new(first),
        PlaylistItem {
            source: MediaSource::Uri("https://example.com/ranged.mp4".into()),
            title: "Ranged".into(),
            duration_secs: Some(120.0),
            start_secs: Some(0.0),
            end_secs: Some(120.0),
        },
    ];
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("first", 120.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 42.0,
            duration: 120.0,
        });
    let events = h.controller.remove_playlist_item(0);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(
        h.controller.db().resume_position(&first_uri).unwrap(),
        Some(42.0),
        "active item position must be saved before the ranged next item becomes current"
    );
    let (queued, cursor) = h.controller.db().load_queue().unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(
        queued[0].source,
        MediaSource::Uri("https://example.com/ranged.mp4".into())
    );
    assert_eq!(queued[0].title, "Ranged");
    assert_eq!(queued[0].start_secs, Some(0.0));
    assert_eq!(queued[0].end_secs, Some(120.0));
    assert_eq!(cursor, Some(0));

    let _ = h.controller.clear_playlist();
    let (queued, cursor) = h.controller.db().load_queue().unwrap();
    assert!(queued.is_empty());
    assert_eq!(cursor, None);
}

#[test]
fn take_screenshot_rejects_audio_only_playback() {
    let mut h = Harness::new(config());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/song.flac".into())],
        0,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("song", 200.0, false)));
    let _ = h.drain_commands();
    let events = h.controller.take_screenshot(ScreenshotMode::Video);
    assert!(events.iter().any(
    |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("No video loaded"))
));
    assert!(
        !h.drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::TakeScreenshot { .. }))
    );
}

fn test_track(id: i64, track_type: TrackType, lang: &str, selected: bool) -> TrackInfo {
    TrackInfo {
        id,
        track_type,
        title: Some(lang.to_string()),
        lang: Some(lang.to_string()),
        codec: None,
        selected,
        external: false,
        external_filename: None,
        default: false,
    }
}

#[test]
fn two_queued_backend_markers_fence_file_events_but_process_all_global_events() {
    struct SequencedBackend {
        commands: crossbeam_channel::Sender<PlaybackCommand>,
        events: Receiver<PlaybackEvent>,
    }
    impl PlaybackBackend for SequencedBackend {
        fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
            self.commands
                .send(cmd)
                .map_err(|err| CoreError::Backend(err.to_string()))
        }
        fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
            self.events.clone()
        }
        fn shutdown(&self) {}
        fn sequences_events(&self) -> bool {
            true
        }
    }

    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events) = crossbeam_channel::unbounded();
    let backend = Arc::new(SequencedBackend {
        commands: cmd_tx,
        events,
    });
    let mut controller =
        PlaybackController::new(backend, LibraryDb::open_in_memory().unwrap(), config());
    let source = MediaSource::Uri("https://x/movie.mkv".into());
    controller.load_playlist_and_play(vec![source], 0);
    let _ = commands.try_recv();
    controller.stop();
    let _ = commands.try_recv();

    for stale in [
        PlaybackEvent::MediaLoaded(metadata("stale", 100.0, true)),
        PlaybackEvent::MetadataUpdated {
            title: Some("stale icy".into()),
            artist: Some("stale artist".into()),
            album: Some("stale album".into()),
        },
        PlaybackEvent::PositionChanged {
            position: 99.0,
            duration: 100.0,
        },
        PlaybackEvent::TracksUpdated {
            audio: vec![test_track(1, TrackType::Audio, "eng", true)],
            subtitle: Vec::new(),
        },
        PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        },
    ] {
        let result = controller.handle_backend_event(stale);
        assert!(
            result.is_empty(),
            "stale file event must stay fenced: {result:?}"
        );
    }
    assert_eq!(controller.snapshot().position, 0.0);
    assert!(controller.snapshot().audio_tracks.is_empty());

    // Both queued markers (Load + Stop) are still pending here.
    let result = controller.handle_backend_event(PlaybackEvent::AudioDevicesUpdated {
        devices: vec![AudioDeviceInfo {
            name: "dev".into(),
            description: "Device".into(),
        }],
        active: "dev".into(),
    });
    assert!(result.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.snapshot().active_audio_device, "dev");
    let result = controller.handle_backend_event(PlaybackEvent::VolumeChanged {
        volume: 33.0,
        muted: false,
    });
    assert!(result.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.snapshot().volume, 33.0);
    let result = controller.handle_backend_event(PlaybackEvent::SpeedChanged(1.5));
    assert!(result.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.snapshot().speed, 1.5);
    let result = controller.handle_backend_event(PlaybackEvent::ScreenshotSaved(PathBuf::from(
        "/tmp/two-markers.png",
    )));
    assert!(result.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(message) if message.to_english_string().contains("Screenshot saved")
    )));
    let result = controller.handle_backend_event(PlaybackEvent::ScreenshotFailed("failed".into()));
    assert!(result.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(message) if message.to_english_string().contains("Screenshot failed")
    )));

    // Consume one marker: one marker remains pending.
    controller.handle_backend_event(PlaybackEvent::LoadStarted {
        source: MediaSource::Uri("https://x/other.mkv".into()),
    });
    let stale = controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
        "still-stale",
        10.0,
        true,
    )));
    assert!(stale.is_empty());
    let result = controller.handle_backend_event(PlaybackEvent::SpeedChanged(1.25));
    assert!(result.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.snapshot().speed, 1.25);

    controller.handle_backend_event(PlaybackEvent::StopApplied);
    let after = controller.handle_backend_event(PlaybackEvent::VolumeChanged {
        volume: 21.0,
        muted: true,
    });
    assert!(after.contains(&ControllerEvent::StateChanged));
    assert_eq!(controller.snapshot().volume, 21.0);
    assert!(controller.snapshot().muted);
}

#[test]
fn manual_skip_final_outro_marks_watched_clears_resume_and_honors_timer() {
    let mut cfg = config();
    cfg.chapter_skip.mode = SkipChapterMode::Prompt;
    let mut h = Harness::new(cfg);
    let first = MediaSource::Uri("https://example.com/manual-first.mp4".into());
    let second = MediaSource::Uri("https://example.com/manual-second.mp4".into());
    let first_uri = first.storage_uri();
    h.controller
        .load_playlist_and_play(vec![first.clone(), second.clone()], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("first", 120.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 30.0,
            duration: 120.0,
        });
    assert_eq!(
        h.controller.db().resume_position(&first_uri).unwrap(),
        Some(30.0)
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(vec![ChapterInfo {
            index: 0,
            title: "Ending".into(),
            start_secs: 0.0,
        }]));
    assert!(
        h.controller
            .snapshot()
            .active_skip_prompt
            .as_ref()
            .is_some_and(|prompt| prompt.kind == ChapterSkipKind::Outro)
    );
    let events = h.controller.skip_active_chapter();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Notice(_)))
    );
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert!(h.controller.db().is_watched(&first_uri).unwrap());
    assert_eq!(
        h.controller.db().resume_position(&first_uri).unwrap(),
        Some(0.0)
    );
    assert!(
        !h.controller
            .db()
            .recent_in_progress(10)
            .unwrap()
            .iter()
            .any(|entry| entry.uri == first_uri)
    );

    // Manual skip also honors the EndOfFile sleep timer before advancing.
    let mut cfg = config();
    cfg.chapter_skip.mode = SkipChapterMode::Prompt;
    let mut h = Harness::new(cfg);
    h.controller
        .load_playlist_and_play(vec![first.clone(), second], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("first", 120.0, true)));
    let _ = h
        .controller
        .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Pause);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(vec![ChapterInfo {
            index: 0,
            title: "Ending".into(),
            start_secs: 0.0,
        }]));
    let events = h.controller.skip_active_chapter();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(message) if message.to_english_string().contains("paused at end of file")
    )));
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    assert!(h.controller.db().is_watched(&first_uri).unwrap());
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::Pause));
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::Load { .. }))
    );
}

#[test]
fn skipping_outro_on_cue_range_preserves_backing_file_resume_guards() {
    let mut cfg = config();
    cfg.chapter_skip.mode = SkipChapterMode::AutoSkip;
    let backing = MediaSource::Uri("https://example.com/album.flac".into());
    let backing_uri = backing.storage_uri();
    let db = LibraryDb::open_in_memory().unwrap();
    db.save_position(&backing_uri, "Full Album", 42.0, 240.0, None, None, None)
        .unwrap();
    let mut h = Harness::with_db(db, cfg);
    h.controller.open_resolved_items(
        vec![
            PlaylistItem {
                source: backing,
                title: "Track 1".into(),
                duration_secs: Some(30.0),
                start_secs: Some(0.0),
                end_secs: Some(30.0),
            },
            PlaylistItem::new(MediaSource::Uri("https://example.com/next.mp4".into())),
        ],
        false,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Full Album",
            240.0,
            false,
        )));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::ChaptersUpdated(vec![ChapterInfo {
            index: 0,
            title: "Ending".into(),
            start_secs: 0.0,
        }]));
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(
        h.controller.db().resume_position(&backing_uri).unwrap(),
        Some(42.0),
        "CUE track outro skip must not rewrite full-file resume"
    );
    assert!(
        !h.controller.db().is_watched(&backing_uri).unwrap(),
        "CUE track outro skip must not mark backing file watched"
    );
    assert!(h.drain_commands().iter().any(|command| matches!(
        command,
        PlaybackCommand::Load { source: MediaSource::Uri(uri), .. } if uri == "https://example.com/next.mp4"
    )));
}

#[test]
fn playlist_noncurrent_removal_last_removal_and_idle_restore_clear_persist_queue() {
    let mut h = Harness::new(config());
    let a = MediaSource::Uri("https://example.com/a.mp4".into());
    let b = MediaSource::Uri("https://example.com/b.mp4".into());
    let c = MediaSource::Uri("https://example.com/c.mp4".into());
    h.controller
        .load_playlist_and_play(vec![a.clone(), b.clone(), c.clone()], 1);
    let _ = h.drain_commands();
    let events = h.controller.remove_playlist_item(0);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    assert_eq!(h.controller.snapshot().source, Some(b.clone()));
    let (queued, cursor) = h.controller.db().load_queue().unwrap();
    assert_eq!(queued.len(), 2);
    assert_eq!(queued[0].source, b);
    assert_eq!(queued[1].source, c);
    assert_eq!(cursor, Some(0));
    assert!(
        !h.drain_commands().iter().any(|command| matches!(
            command,
            PlaybackCommand::Stop | PlaybackCommand::Load { .. }
        )),
        "removing a non-current item must not restart or stop playback"
    );

    // Removing the last single item stops playback and persists the empty queue.
    let mut single = Harness::new(config());
    single.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/only.mp4".into())],
        0,
    );
    let _ = single.drain_commands();
    single
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("only", 60.0, true)));
    let events = single.controller.remove_playlist_item(0);
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(single.controller.playlist().len(), 0);
    assert_eq!(single.controller.snapshot().source, None);
    assert_eq!(single.controller.snapshot().status, PlaybackStatus::Idle);
    assert!(
        single
            .drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::Stop))
    );
    assert_eq!(single.controller.db().load_queue().unwrap().0.len(), 0);

    // Clearing a queue restored while idle persists the empty queue and resets state.
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("queue.db");
    {
        let mut saved = Harness::with_db(LibraryDb::open(&db_path).unwrap(), config());
        saved.controller.load_playlist_and_play(
            vec![
                MediaSource::Uri("https://example.com/restored-a.mp4".into()),
                MediaSource::Uri("https://example.com/restored-b.mp4".into()),
            ],
            0,
        );
        let _ = saved.drain_commands();
        saved.controller.move_playlist_item(0, 1);
        let (queued, _) = saved.controller.db().load_queue().unwrap();
        assert_eq!(queued.len(), 2);
    }
    let mut restored = Harness::with_db(LibraryDb::open(&db_path).unwrap(), config());
    let events = restored.controller.restore_saved_queue();
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(restored.controller.playlist().len(), 2);
    let _ = restored.drain_commands();
    let events = restored.controller.clear_playlist();
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(restored.controller.playlist().len(), 0);
    assert_eq!(restored.controller.snapshot().status, PlaybackStatus::Idle);
    assert!(
        !restored
            .drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::Stop)),
        "clearing an idle restored queue must not send Stop"
    );
    assert_eq!(restored.controller.db().load_queue().unwrap().0.len(), 0);
}

#[test]
fn profile_language_selection_handles_tracks_after_metadata_without_repeats_or_forced_deselection()
{
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.profiles.push(PlaybackProfile::new(
        "HDR Anime",
        ProfileConditions {
            hdr_only: true,
            min_height: Some(1080),
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            preferred_audio_langs: Some("ja".into()),
            preferred_subtitle_langs: Some("zh".into()),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/show.mkv".into())],
        0,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("show", 120.0, true)));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_width: 3840,
            video_height: 2160,
            color_transfer: "pq".into(),
            ..MediaStats::default()
        }));
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetPreferredLanguages {
        audio: "ja".into(),
        subtitle: "zh".into(),
    }));
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetAudioTrack(_)))
    );

    let matching = PlaybackEvent::TracksUpdated {
        audio: vec![
            test_track(1, TrackType::Audio, "eng", true),
            test_track(2, TrackType::Audio, "jpn", false),
        ],
        subtitle: vec![
            test_track(10, TrackType::Subtitle, "eng", true),
            test_track(11, TrackType::Subtitle, "chi", false),
        ],
    };
    let events = h.controller.handle_backend_event(matching.clone());
    assert!(events.contains(&ControllerEvent::StateChanged));
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetAudioTrack(Some(2))));
    assert!(commands.contains(&PlaybackCommand::SetSubtitleTrack(Some(11))));
    assert_eq!(h.controller.snapshot().active_audio_track, Some(2));
    assert_eq!(h.controller.snapshot().active_subtitle_track, Some(11));

    let _ = h.controller.handle_backend_event(matching);
    let repeated = h.drain_commands();
    assert!(
        !repeated
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetAudioTrack(_))),
        "matching active tracks must not be selected again"
    );
    assert!(
        !repeated
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetSubtitleTrack(_))),
        "matching active subtitle must not be selected again"
    );

    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: vec![test_track(3, TrackType::Audio, "kor", true)],
            subtitle: vec![test_track(12, TrackType::Subtitle, "kor", true)],
        });
    let unmatched = h.drain_commands();
    assert!(
        !unmatched
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetAudioTrack(_))),
        "unmatched audio preferences must not force deselection"
    );
    assert!(
        !unmatched
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetSubtitleTrack(_))),
        "unmatched subtitle preferences must not force deselection"
    );
}

#[test]
fn post_load_profile_does_not_reselect_already_matching_tracks() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.profiles.push(PlaybackProfile::new(
        "HDR Anime",
        ProfileConditions {
            hdr_only: true,
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            preferred_audio_langs: Some("ja".into()),
            preferred_subtitle_langs: Some("zh".into()),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/show.mkv".into())],
        0,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: vec![
                test_track(1, TrackType::Audio, "eng", false),
                test_track(2, TrackType::Audio, "jpn", true),
            ],
            subtitle: vec![
                test_track(10, TrackType::Subtitle, "eng", false),
                test_track(11, TrackType::Subtitle, "chi", true),
            ],
        });
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("show", 120.0, true)));
    let _ = h.drain_commands();
    // Tracks arrived before metadata; the selected tracks already match the
    // profile's preferred languages when HDR stats refine the match.
    h.controller
        .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
            video_width: 3840,
            video_height: 2160,
            color_transfer: "pq".into(),
            ..MediaStats::default()
        }));
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetPreferredLanguages {
        audio: "ja".into(),
        subtitle: "zh".into(),
    }));
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetAudioTrack(_))),
        "already matching audio track must not be re-selected"
    );
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetSubtitleTrack(_))),
        "already matching subtitle track must not be re-selected"
    );
    assert_eq!(h.controller.snapshot().active_audio_track, Some(2));
    assert_eq!(h.controller.snapshot().active_subtitle_track, Some(11));
}

#[test]
fn update_config_removing_auto_profile_restores_base_and_unchanged_hwdec() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.auto_profiles_enabled = true;
    cfg.hwdec = HwDecMode::AutoSafe;
    cfg.profiles.push(PlaybackProfile::new(
        "Movie",
        ProfileConditions {
            path_patterns: vec!["movie".into()],
            ..ProfileConditions::default()
        },
        ProfileOverrides {
            deband: Some(true),
            speed: Some(1.5),
            hwdec: Some(HwDecMode::VaApi),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg.clone());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/movie.mkv".into())],
        0,
    );
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().active_profile.as_deref(),
        Some("Movie")
    );
    let mut next = cfg;
    next.profiles.clear();
    let events = h.controller.update_config(next).unwrap();
    assert!(
        events.iter().all(
            |event| !matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Movie"))
        )
    );
    assert_eq!(h.controller.snapshot().active_profile, None);
    assert!(!h.controller.snapshot().deband);
    assert_eq!(h.controller.snapshot().speed, 1.0);
    assert_eq!(h.controller.snapshot().hwdec_requested, HwDecMode::AutoSafe);
    let commands = h.drain_commands();
    assert!(commands.contains(&PlaybackCommand::SetDeband(false)));
    assert!(commands.contains(&PlaybackCommand::SetSpeed(1.0)));
    assert!(commands.contains(&PlaybackCommand::SetHwDecMode(HwDecMode::AutoSafe)));
}

fn cue_items_with_ranges(source: &MediaSource, ranges: &[(f64, Option<f64>)]) -> Vec<PlaylistItem> {
    ranges
        .iter()
        .enumerate()
        .map(|(index, (start, end))| PlaylistItem {
            source: source.clone(),
            title: format!("Track {}", index + 1),
            duration_secs: end.map(|end| (end - start).max(0.0)),
            start_secs: Some(*start),
            end_secs: *end,
        })
        .collect()
}

#[test]
fn contiguous_cue_advance_is_seamless_and_records_history() {
    let source = MediaSource::Uri("https://x/album.flac".into());
    let uri = source.storage_uri();
    let db = LibraryDb::open_in_memory().unwrap();
    db.add_bookmark(&uri, 30.0, "Verse").unwrap();
    let items = cue_items_with_ranges(
        &source,
        &[(0.0, Some(60.0)), (60.0, Some(120.0)), (120.0, None)],
    );
    let mut cfg = config();
    cfg.audio.crossfade_secs = 4.0;
    let mut h = Harness::with_db(db, cfg);
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            180.0,
            false,
        )));
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().metadata.as_ref().unwrap().title,
        "full album"
    );
    assert_eq!(h.controller.snapshot().bookmarks.len(), 1);
    assert_eq!(h.controller.playlist().items()[0].duration_secs, Some(60.0));

    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 60.0,
            duration: 180.0,
        });
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.contains(&ControllerEvent::HistoryChanged));
    let commands = h.drain_commands();
    assert!(
        commands.is_empty(),
        "contiguous transition must not send Load, SeekAbsolute or crossfade commands: {commands:?}"
    );
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(h.controller.snapshot().title, "Track 2");
    assert_eq!(
        h.controller.snapshot().metadata.as_ref().unwrap().title,
        "Track 2"
    );
    assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));
    assert_eq!(h.controller.snapshot().track_range_end, Some(120.0));
    assert_eq!(h.controller.snapshot().position, 60.0);
    assert_eq!(h.controller.snapshot().display_position(), 0.0);
    assert_eq!(h.controller.snapshot().display_duration(), 60.0);
    assert_eq!(h.controller.snapshot().bookmarks[0].label, "Verse");
    assert_eq!(
        h.controller.playlist().current().unwrap().duration_secs,
        Some(60.0)
    );
    let history = h.controller.history(5);
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].title, "Track 2");
    assert_eq!(history[0].play_count, 2);

    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 61.0,
            duration: 180.0,
        });
    assert!(!events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.snapshot().display_position(), 1.0);

    // The open-ended final track advances with no reward/seek commands either.
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 120.0,
            duration: 180.0,
        });
    assert!(h.drain_commands().is_empty());
    assert_eq!(h.controller.playlist().current_index(), Some(2));
    assert_eq!(h.controller.snapshot().title, "Track 3");
    assert_eq!(
        h.controller.snapshot().metadata.as_ref().unwrap().title,
        "Track 3"
    );
    assert_eq!(h.controller.snapshot().track_range_start, Some(120.0));
    assert_eq!(h.controller.snapshot().track_range_end, None);
    assert_eq!(h.controller.snapshot().display_position(), 0.0);
    assert_eq!(h.controller.snapshot().display_duration(), 60.0);
    assert_eq!(h.controller.history(5)[0].play_count, 3);
}

#[test]
fn non_contiguous_and_manual_same_file_cue_jumps_seek_without_load() {
    let source = MediaSource::Uri("https://x/album.flac".into());
    let items = cue_items_with_ranges(
        &source,
        &[(0.0, Some(60.0)), (70.0, Some(120.0)), (120.0, Some(180.0))],
    );
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            180.0,
            false,
        )));
    let _ = h.drain_commands();

    // Natural boundary with a gap > 0.25s seeks the next CUE start explicitly.
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 60.0,
            duration: 180.0,
        });
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(70.0)]
    );
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(h.controller.snapshot().title, "Track 2");
    assert_eq!(h.controller.snapshot().track_range_start, Some(70.0));
    assert_eq!(h.controller.snapshot().position, 70.0);
    assert_eq!(h.controller.snapshot().display_position(), 0.0);
    assert_eq!(h.controller.history(5)[0].play_count, 2);

    // Manual next while playing seeks only, never reloads.
    h.controller.next_track();
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(120.0)]
    );
    assert_eq!(h.controller.playlist().current_index(), Some(2));
    assert_eq!(h.controller.snapshot().title, "Track 3");

    // Manual previous while playing seeks back instead of loading.
    h.controller.previous_track();
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(70.0)]
    );
    assert_eq!(h.controller.playlist().current_index(), Some(1));

    // Manual jump while paused seeks first, then unpauses.
    h.controller.pause();
    let _ = h.drain_commands();
    h.controller.next_track();
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(120.0), PlaybackCommand::Play,]
    );
    assert_eq!(h.controller.playlist().current_index(), Some(2));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(h.controller.snapshot().position, 120.0);

    // Re-selecting the current same-file track restarts via seek.
    h.controller.play_index(2);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(120.0)]
    );
}

#[test]
fn cue_track_start_suppresses_resumed_osd_while_user_resume_emits() {
    let source = MediaSource::Uri("https://x/cue-osd.flac".into());
    let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0)), (60.0, Some(120.0))]);
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            120.0,
            false,
        )));
    let _ = h.drain_commands();
    let _ = h.controller.stop();
    let _ = h.drain_commands();

    // Loading a CUE track starts at INDEX 01 but is not a user resume.
    h.controller.play_index(1);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(60.0),
        })
    );
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            120.0,
            false,
        )));
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Resumed at"))),
        "CUE track start must not emit a resume OSD: {events:?}"
    );
    assert_eq!(h.controller.snapshot().position, 60.0);
    assert_eq!(h.controller.snapshot().title, "Track 2");
    assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));

    // A saved user playback position still shows the resume OSD.
    let movie = MediaSource::Uri("https://x/movie.mp4".into());
    let db = LibraryDb::open_in_memory().unwrap();
    db.save_position(
        &movie.storage_uri(),
        "movie.mp4",
        42.0,
        300.0,
        None,
        None,
        None,
    )
    .unwrap();
    let mut resume = Harness::with_db(db, config());
    resume.controller.open_source(movie);
    let _ = resume.drain_commands();
    let events = resume
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 300.0, true)));
    assert!(events.contains(&ControllerEvent::Osd(OsdMessage::ResumedAt("0:42".into()))));
}

#[test]
fn sleep_timer_end_of_file_at_cue_boundary_advances_on_resume() {
    for action in [
        SleepTimerAction::Pause,
        SleepTimerAction::Suspend,
        SleepTimerAction::LockScreen,
    ] {
        let source = MediaSource::Uri("https://x/sleep-cue.flac".into());
        let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0)), (60.0, Some(120.0))]);
        let mut h = Harness::new(config());
        h.controller.open_resolved_items(items, false);
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
                "full album",
                120.0,
                false,
            )));
        let _ = h.drain_commands();
        h.controller
            .set_sleep_timer(SleepTimerMode::EndOfFile, action);
        let _ = h.drain_commands();

        let events = h
            .controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 60.0,
                duration: 120.0,
            });
        assert_eq!(h.controller.playlist().current_index(), Some(0));
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
        assert!(!h.controller.snapshot().sleep_timer.is_active());
        assert_eq!(h.drain_commands(), vec![PlaybackCommand::Pause]);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("end of file")))
        );

        // Resuming advances to track 2 seamlessly and unpauses.
        let events = h.controller.play();
        assert!(events.contains(&ControllerEvent::StateChanged));
        assert_eq!(h.drain_commands(), vec![PlaybackCommand::Play]);
        assert_eq!(h.controller.playlist().current_index(), Some(1));
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
        assert_eq!(h.controller.snapshot().title, "Track 2");
        assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));
        assert_eq!(h.controller.snapshot().track_range_end, Some(120.0));
        assert_eq!(h.controller.snapshot().position, 60.0);
        assert_eq!(h.controller.snapshot().display_position(), 0.0);
    }

    // A non-contiguous next CUE track seeks before unpausing.
    let source = MediaSource::Uri("https://x/sleep-cue-gap.flac".into());
    let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0)), (70.0, Some(120.0))]);
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            120.0,
            false,
        )));
    let _ = h.drain_commands();
    h.controller
        .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Pause);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 60.0,
            duration: 120.0,
        });
    let _ = h.drain_commands();
    h.controller.play();
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(70.0), PlaybackCommand::Play,]
    );
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(h.controller.snapshot().position, 70.0);
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);

    // At the end of a CUE album, resuming stops cleanly instead of bleeding.
    let source = MediaSource::Uri("https://x/sleep-cue-last.flac".into());
    let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0))]);
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            120.0,
            false,
        )));
    let _ = h.drain_commands();
    h.controller
        .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Pause);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 60.0,
            duration: 120.0,
        });
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    let events = h.controller.play();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.drain_commands(), vec![PlaybackCommand::Stop]);
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
    assert_eq!(h.controller.playlist().current_index(), Some(0));
}

#[test]
fn cue_repeat_modes_seek_or_stop_without_reloading() {
    let source = MediaSource::Uri("https://x/repeat-cue.flac".into());
    let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0)), (60.0, Some(120.0))]);
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            120.0,
            false,
        )));
    let _ = h.drain_commands();

    // RepeatOne restarts the completed CUE track via seek without reloading.
    h.controller.set_repeat_mode(RepeatMode::RepeatOne);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 60.0,
            duration: 120.0,
        });
    assert_eq!(h.drain_commands(), vec![PlaybackCommand::SeekAbsolute(0.0)]);
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    assert_eq!(h.controller.snapshot().title, "Track 1");
    assert_eq!(h.controller.snapshot().position, 0.0);

    // RepeatAll at the last CUE boundary wraps to the first track via seek.
    h.controller.play_index(1);
    let _ = h.drain_commands();
    h.controller.set_repeat_mode(RepeatMode::RepeatAll);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 120.0,
            duration: 120.0,
        });
    assert_eq!(h.drain_commands(), vec![PlaybackCommand::SeekAbsolute(0.0)]);
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    assert_eq!(h.controller.snapshot().title, "Track 1");
    assert_eq!(h.controller.snapshot().track_range_start, Some(0.0));

    // RepeatOff at the last CUE boundary stops the backend.
    h.controller.set_repeat_mode(RepeatMode::Off);
    let _ = h.drain_commands();
    h.controller.play_index(1);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 120.0,
            duration: 120.0,
        });
    assert_eq!(h.drain_commands(), vec![PlaybackCommand::Stop]);
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
    assert_eq!(h.controller.playlist().current_index(), Some(1));
}

#[test]
fn seek_relative_clamps_within_cue_bounds() {
    let source = MediaSource::Uri("https://x/seek-clamp.flac".into());
    let items = cue_items_with_ranges(&source, &[(60.0, Some(120.0))]);
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            240.0,
            false,
        )));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 100.0,
            duration: 240.0,
        });
    let _ = h.drain_commands();

    h.controller.seek_relative(50.0);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(120.0)]
    );
    assert_eq!(h.controller.snapshot().position, 120.0);

    h.controller.seek_relative(-500.0);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(60.0)]
    );
    assert_eq!(h.controller.snapshot().position, 60.0);

    assert!(h.controller.seek_relative(f64::NAN).is_empty());
    assert!(h.controller.seek_relative(f64::INFINITY).is_empty());
    assert_eq!(h.drain_commands(), Vec::<PlaybackCommand>::new());
}

#[test]
fn rapid_cue_next_while_loading_falls_back_to_load_with_new_start() {
    let source = MediaSource::Uri("https://x/rapid-cue.flac".into());
    let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0)), (60.0, Some(120.0))]);
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: None,
        })
    );
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);
    assert!(h.controller.snapshot().metadata.is_none());

    // Switching before MediaLoaded must reload the backing file at track 2's
    // start instead of issuing a seek mpv would ignore while loading.
    let events = h.controller.next_track();
    assert!(!events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Resumed at"))
    ));
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(60.0),
        })
    );
    assert!(h.take_command().is_none());
    assert_eq!(h.controller.playlist().current_index(), Some(1));
    assert_eq!(h.controller.snapshot().title, "Track 2");
    assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));
    assert_eq!(h.controller.snapshot().track_range_end, Some(120.0));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);

    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            120.0,
            false,
        )));
    assert!(events.iter().all(
        |event| !matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Resumed at"))
    ));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(h.controller.snapshot().position, 60.0);
    assert_eq!(h.controller.snapshot().display_position(), 0.0);
}

#[test]
fn same_source_cue_jump_clears_ab_and_sentence_loops_without_osd() {
    let source = MediaSource::Uri("https://x/loop-cue.flac".into());
    let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0)), (60.0, Some(120.0))]);
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            120.0,
            false,
        )));
    let _ = h.drain_commands();

    // Explicit CUE jump clears an active A-B loop before seeking, with no
    // extra "cleared" OSD.
    h.controller.set_ab_loop(Some(10.0), Some(20.0));
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().ab_loop_a, Some(10.0));
    assert_eq!(h.controller.snapshot().ab_loop_b, Some(20.0));
    let events = h.controller.play_index(1);
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, ControllerEvent::Osd(_)))
    );
    assert_eq!(h.controller.snapshot().ab_loop_a, None);
    assert_eq!(h.controller.snapshot().ab_loop_b, None);
    assert!(!h.controller.snapshot().sentence_repeat);
    assert_eq!(
        h.drain_commands(),
        vec![
            PlaybackCommand::SetAbLoop { a: None, b: None },
            PlaybackCommand::SeekAbsolute(60.0),
        ]
    );

    // Without an active loop no SetAbLoop command is emitted.
    h.controller.play_index(0);
    assert!(h.drain_commands() == vec![PlaybackCommand::SeekAbsolute(0.0)]);

    // Sentence Repeat uses the same A-B loop and is cleared the same way.
    let dir = tempfile::tempdir().unwrap();
    let srt = dir.path().join("loop.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nLine\n").unwrap();
    h.controller.add_external_subtitle(srt.clone());
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(20, Some(&srt), true)],
        });
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 1.2,
            duration: 120.0,
        });
    let events = h.controller.toggle_sentence_repeat();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Sentence repeat")))
    );
    assert!(h.controller.snapshot().sentence_repeat);
    assert!(h.controller.snapshot().ab_loop_a.is_some());
    let _ = h.drain_commands();

    let events = h.controller.play_index(1);
    assert!(
        events
            .iter()
            .all(|event| !matches!(event, ControllerEvent::Osd(_))),
        "loop teardown on switch must not emit an extra OSD: {events:?}"
    );
    assert!(!h.controller.snapshot().sentence_repeat);
    assert_eq!(h.controller.snapshot().ab_loop_a, None);
    assert_eq!(h.controller.snapshot().ab_loop_b, None);
    assert_eq!(
        h.drain_commands(),
        vec![
            PlaybackCommand::SetAbLoop { a: None, b: None },
            PlaybackCommand::SeekAbsolute(60.0),
        ]
    );
}

#[test]
fn failed_same_source_cue_seek_does_not_commit_queue_selection() {
    struct SeekFailingBackend {
        commands: crossbeam_channel::Sender<PlaybackCommand>,
        events: Receiver<PlaybackEvent>,
    }
    impl PlaybackBackend for SeekFailingBackend {
        fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
            if matches!(cmd, PlaybackCommand::SeekAbsolute(_)) {
                return Err(CoreError::Backend("seek rejected".into()));
            }
            self.commands
                .send(cmd)
                .map_err(|err| CoreError::Backend(err.to_string()))
        }
        fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
            self.events.clone()
        }
        fn shutdown(&self) {}
    }

    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events_rx) = crossbeam_channel::unbounded();
    let backend = Arc::new(SeekFailingBackend {
        commands: cmd_tx,
        events: events_rx,
    });
    let source = MediaSource::Uri("https://x/seek-fail-cue.flac".into());
    let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0)), (60.0, Some(120.0))]);
    let mut controller =
        PlaybackController::new(backend, LibraryDb::open_in_memory().unwrap(), config());
    controller.open_resolved_items(items, false);
    let _ = commands.try_recv();
    controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
        "full album",
        120.0,
        false,
    )));
    controller.handle_backend_event(PlaybackEvent::PositionChanged {
        position: 10.0,
        duration: 120.0,
    });
    while commands.try_recv().is_ok() {}

    let events = controller.play_index(1);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("seek rejected"))
    ));
    assert!(events.iter().all(|event| !matches!(
        event,
        ControllerEvent::PlaylistChanged | ControllerEvent::HistoryChanged
    )));
    assert_eq!(controller.playlist().current_index(), Some(0));
    assert_eq!(controller.snapshot().title, "Track 1");
    assert_eq!(controller.snapshot().track_range_start, Some(0.0));
    assert_eq!(controller.snapshot().track_range_end, Some(60.0));
    assert_eq!(controller.snapshot().position, 10.0);
    assert_eq!(controller.snapshot().display_position(), 10.0);
    assert_eq!(controller.snapshot().status, PlaybackStatus::Playing);
    assert!(commands.try_recv().is_err());
    assert_eq!(controller.history(5)[0].play_count, 1);

    // next_track preselects before dispatch; a failed seek must restore the
    // previous queue selection too.
    let events = controller.next_track();
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("seek rejected"))
    ));
    assert_eq!(controller.playlist().current_index(), Some(0));
    assert_eq!(controller.snapshot().title, "Track 1");
    assert_eq!(controller.snapshot().track_range_start, Some(0.0));
    assert_eq!(controller.snapshot().position, 10.0);
    assert_eq!(controller.history(5)[0].play_count, 1);
}

#[test]
fn seek_osd_shows_track_relative_time_for_cue_and_absolute_for_regular_files() {
    let source = MediaSource::Uri("https://x/seek-osd-cue.flac".into());
    let items = cue_items_with_ranges(&source, &[(60.0, Some(120.0))]);
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(items, false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "full album",
            240.0,
            false,
        )));
    let _ = h.drain_commands();

    let events = h.controller.seek_absolute(90.0);
    assert!(events.contains(&ControllerEvent::Osd(OsdMessage::Seek("0:30".into()))));
    assert!(!events.contains(&ControllerEvent::Osd(OsdMessage::Seek("1:30".into()))));
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(90.0)]
    );
    assert_eq!(h.controller.snapshot().position, 90.0);
    assert_eq!(h.controller.snapshot().display_position(), 30.0);

    let events = h.controller.seek_track_relative(45.0);
    assert!(events.contains(&ControllerEvent::Osd(OsdMessage::Seek("0:45".into()))));
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(105.0)]
    );

    let events = h.controller.seek_relative(5.0);
    assert!(
        events.contains(&ControllerEvent::Osd(OsdMessage::SeekRelative {
            delta_secs: 5,
            target: "0:50".into(),
        }))
    );
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(110.0)]
    );

    let mut regular = Harness::new(config());
    regular.controller.open_resolved_items(
        vec![PlaylistItem::new(MediaSource::Uri(
            "https://x/regular.mp4".into(),
        ))],
        false,
    );
    let _ = regular.drain_commands();
    regular
        .controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("regular", 120.0, true)));
    let _ = regular.drain_commands();
    let events = regular.controller.seek_absolute(90.0);
    assert!(events.contains(&ControllerEvent::Osd(OsdMessage::Seek("1:30".into()))));
    assert_eq!(
        regular.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(90.0)]
    );
    let events = regular.controller.seek_relative(-30.0);
    assert!(
        events.contains(&ControllerEvent::Osd(OsdMessage::SeekRelative {
            delta_secs: -30,
            target: "1:00".into(),
        }))
    );
    assert_eq!(
        regular.drain_commands(),
        vec![PlaybackCommand::SeekAbsolute(60.0)]
    );
}

struct ToggleSeekBackend {
    commands: crossbeam_channel::Sender<PlaybackCommand>,
    events: Receiver<PlaybackEvent>,
    fail_seek: Arc<AtomicBool>,
}

impl PlaybackBackend for ToggleSeekBackend {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        if matches!(cmd, PlaybackCommand::SeekAbsolute(_)) && self.fail_seek.load(Ordering::SeqCst)
        {
            return Err(CoreError::Backend("seek rejected".into()));
        }
        self.commands
            .send(cmd)
            .map_err(|err| CoreError::Backend(err.to_string()))
    }

    fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        self.events.clone()
    }

    fn shutdown(&self) {}
}

#[test]
fn shuffle_previous_cue_seek_failure_preserves_navigation_history() {
    let source = MediaSource::Uri("https://x/shuffle-prev-cue.flac".into());
    let items = cue_items_with_ranges(
        &source,
        &[(0.0, Some(60.0)), (60.0, Some(120.0)), (120.0, Some(180.0))],
    );
    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events_rx) = crossbeam_channel::unbounded();
    let fail_seek = Arc::new(AtomicBool::new(false));
    let backend = Arc::new(ToggleSeekBackend {
        commands: cmd_tx,
        events: events_rx,
        fail_seek: fail_seek.clone(),
    });
    let mut controller =
        PlaybackController::new(backend, LibraryDb::open_in_memory().unwrap(), config());
    controller.open_resolved_items(items, false);
    let _ = commands.try_recv();
    controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
        "full album",
        180.0,
        false,
    )));
    while commands.try_recv().is_ok() {}
    controller.set_repeat_mode(RepeatMode::Shuffle);

    // Select three same-source CUE entries: 0 -> 1 -> 2, leaving history [0, 1].
    controller.play_index(1);
    while commands.try_recv().is_ok() {}
    controller.play_index(2);
    while commands.try_recv().is_ok() {}
    assert_eq!(controller.playlist().current_index(), Some(2));
    assert_eq!(controller.history(5)[0].play_count, 3);

    fail_seek.store(true, Ordering::SeqCst);
    let events = controller.previous_track();
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("seek rejected"))
    ));
    assert_eq!(controller.playlist().current_index(), Some(2));
    assert_eq!(controller.snapshot().title, "Track 3");
    assert_eq!(controller.snapshot().track_range_start, Some(120.0));
    assert_eq!(controller.snapshot().position, 120.0);
    assert_eq!(controller.history(5)[0].play_count, 3);
    assert!(commands.try_recv().is_err());

    // Retrying previous reaches the original previous item (index 1), not 0.
    fail_seek.store(false, Ordering::SeqCst);
    let events = controller.previous_track();
    assert!(events.iter().all(
        |event| !matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("seek rejected"))
    ));
    assert_eq!(
        commands.try_recv().ok(),
        Some(PlaybackCommand::SeekAbsolute(60.0))
    );
    assert!(commands.try_recv().is_err());
    assert_eq!(controller.playlist().current_index(), Some(1));
    assert_eq!(controller.snapshot().title, "Track 2");
    assert_eq!(controller.snapshot().track_range_start, Some(60.0));
    assert_eq!(controller.snapshot().position, 60.0);
    assert_eq!(controller.history(5)[0].play_count, 4);
}

#[test]
fn sleep_timer_cue_resume_failure_preserves_range_eof_paused_flag() {
    let source = MediaSource::Uri("https://x/sleep-fail-cue.flac".into());
    let items = cue_items_with_ranges(&source, &[(0.0, Some(60.0)), (70.0, Some(120.0))]);
    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events_rx) = crossbeam_channel::unbounded();
    let fail_seek = Arc::new(AtomicBool::new(false));
    let backend = Arc::new(ToggleSeekBackend {
        commands: cmd_tx,
        events: events_rx,
        fail_seek: fail_seek.clone(),
    });
    let mut controller =
        PlaybackController::new(backend, LibraryDb::open_in_memory().unwrap(), config());
    controller.open_resolved_items(items, false);
    let _ = commands.try_recv();
    controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
        "full album",
        120.0,
        false,
    )));
    while commands.try_recv().is_ok() {}
    controller.set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Pause);
    let _ = commands.try_recv();
    controller.handle_backend_event(PlaybackEvent::PositionChanged {
        position: 60.0,
        duration: 120.0,
    });
    assert_eq!(commands.try_recv().ok(), Some(PlaybackCommand::Pause));
    assert_eq!(controller.snapshot().status, PlaybackStatus::Paused);
    assert_eq!(controller.playlist().current_index(), Some(0));

    // First resume attempt fails to seek to the next track; keep the paused
    // range-end state so a retry still advances cleanly.
    fail_seek.store(true, Ordering::SeqCst);
    let events = controller.play();
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("seek rejected"))
    ));
    assert_eq!(controller.playlist().current_index(), Some(0));
    assert_eq!(controller.snapshot().status, PlaybackStatus::Paused);
    assert_eq!(controller.snapshot().title, "Track 1");
    assert_eq!(controller.snapshot().position, 60.0);
    assert!(commands.try_recv().is_err());

    fail_seek.store(false, Ordering::SeqCst);
    let events = controller.play();
    assert!(events.iter().all(
        |event| !matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("seek rejected"))
    ));
    assert_eq!(
        commands.try_recv().ok(),
        Some(PlaybackCommand::SeekAbsolute(70.0))
    );
    assert_eq!(commands.try_recv().ok(), Some(PlaybackCommand::Play));
    assert!(commands.try_recv().is_err());
    assert_eq!(controller.playlist().current_index(), Some(1));
    assert_eq!(controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(controller.snapshot().title, "Track 2");
    assert_eq!(controller.snapshot().track_range_start, Some(70.0));
    assert_eq!(controller.snapshot().position, 70.0);
}

#[test]
fn embedded_live_subtitle_cue_sentence_repeat_fallback_priority_and_delay() {
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/embedded.mkv".into())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "embedded.mkv",
            120.0,
            true,
        )));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 1.2,
            duration: 120.0,
        });
    let _ = h.drain_commands();

    // Live backend cue with subtitle delay: loop uses raw cue timing shifted
    // once by the current delay.
    h.controller.set_subtitle_delay(0.5);
    let _ = h.drain_commands();
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Live line"),
        Some(1.0),
        Some(2.5),
    ));
    assert_eq!(
        h.controller.snapshot().live_subtitle_text.as_deref(),
        Some("Live line")
    );
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, Some(1.0));
    assert_eq!(h.controller.snapshot().live_subtitle_end_secs, Some(2.5));
    let events = h.controller.toggle_sentence_repeat();
    assert!(h.controller.snapshot().sentence_repeat);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Sentence repeat"))
    ));
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetAbLoop {
            a: Some(1.5),
            b: Some(3.0)
        }]
    );
    let _ = h.controller.toggle_sentence_repeat();
    let _ = h.drain_commands();

    // External subtitle document has priority when its cue matches.
    let dir = tempfile::tempdir().unwrap();
    let srt = dir.path().join("priority.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nExternal\n").unwrap();
    h.controller.add_external_subtitle(srt.clone());
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(20, Some(&srt), true)],
        });
    // Track selection clears the stale live cue; report a fresh live cue that
    // differs from the external cue to verify priority.
    assert!(h.controller.snapshot().live_subtitle_start_secs.is_none());
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Live line"),
        Some(1.0),
        Some(2.5),
    ));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 1.7,
            duration: 120.0,
        });
    let _ = h.drain_commands();
    let _ = h.controller.toggle_sentence_repeat();
    assert!(h.controller.snapshot().sentence_repeat);
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetAbLoop {
            a: Some(1.5),
            b: Some(2.5)
        }]
    );
    let _ = h.controller.toggle_sentence_repeat();
    let _ = h.drain_commands();

    // External document loaded without a matching cue falls back to the live
    // cue timing (still shifted once by the delay).
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 6.0,
            duration: 120.0,
        });
    let _ = h.drain_commands();
    let events = h.controller.toggle_sentence_repeat();
    assert!(h.controller.snapshot().sentence_repeat);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Sentence repeat"))
    ));
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetAbLoop {
            a: Some(1.5),
            b: Some(3.0)
        }]
    );
}

#[test]
fn live_subtitle_cue_clears_on_load_stop_track_changes_and_eof() {
    // Load / track switch clears the live cue.
    let mut h = Harness::new(config());
    h.controller.load_playlist_and_play(
        vec![
            MediaSource::Uri("https://x/one.mkv".into()),
            MediaSource::Uri("https://x/two.mkv".into()),
        ],
        0,
    );
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("one", 120.0, true)));
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Track 1 line"),
        Some(1.0),
        Some(2.0),
    ));
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, Some(1.0));
    h.controller.next_track();
    let _ = h.drain_commands();
    assert!(h.controller.snapshot().live_subtitle_text.is_none());
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, None);
    assert_eq!(h.controller.snapshot().live_subtitle_end_secs, None);
    let events = h.controller.toggle_sentence_repeat();
    assert!(!h.controller.snapshot().sentence_repeat);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("No active subtitle cue"))
    ));
    assert!(
        !h.drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetAbLoop { .. }))
    );

    // MediaLoaded and stop clear the live cue.
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("two", 120.0, true)));
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Track 2 line"),
        Some(3.0),
        Some(4.0),
    ));
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, Some(3.0));
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("two", 120.0, true)));
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, None);
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Track 2 line"),
        Some(3.0),
        Some(4.0),
    ));
    h.controller.stop();
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, None);
    let _ = h.drain_commands();
    let events = h.controller.toggle_sentence_repeat();
    assert!(!h.controller.snapshot().sentence_repeat);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("No active subtitle cue"))
    ));
    assert!(
        !h.drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetAbLoop { .. }))
    );

    // Subtitle track selection changes clear the live cue.
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/tracks.mkv".into())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("tracks", 120.0, true)));
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Embedded line"),
        Some(1.0),
        Some(2.0),
    ));
    h.controller.set_subtitle_track(Some(2));
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, None);
    assert_eq!(h.controller.snapshot().active_subtitle_track, Some(2));
    let _ = h.drain_commands();
    let events = h.controller.toggle_sentence_repeat();
    assert!(!h.controller.snapshot().sentence_repeat);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("No active subtitle cue"))
    ));
    assert!(
        !h.drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetAbLoop { .. }))
    );

    // TracksUpdated selecting a different subtitle track clears the cue;
    // end-of-file clears it too.
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Embedded line"),
        Some(1.0),
        Some(2.0),
    ));
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![
                subtitle_track_info(2, None, false),
                subtitle_track_info(3, None, true),
            ],
        });
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, None);
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Embedded line"),
        Some(1.0),
        Some(2.0),
    ));
    h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
        reason: EofReason::Eof,
    });
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, None);
}

#[test]
fn live_subtitle_cue_rejects_invalid_timings_and_handles_delay_once() {
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::Uri("https://x/invalid.mkv".into())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("invalid", 120.0, true)));
    let _ = h.drain_commands();

    // A previously valid cue must not survive an invalid timing update.
    h.controller
        .handle_backend_event(live_subtitle_cue_event(Some("Valid"), Some(1.0), Some(2.0)));
    assert_eq!(h.controller.snapshot().live_subtitle_start_secs, Some(1.0));

    let invalid_cases = [
        (Some(f64::NAN), Some(2.0)),
        (Some(1.0), Some(f64::INFINITY)),
        (Some(-0.5), Some(2.0)),
        (Some(2.0), Some(1.0)),
        (Some(1.0), Some(1.0)),
        (Some(1.0), None),
        (None, Some(2.0)),
        (None, None),
    ];
    for (start, end) in invalid_cases {
        h.controller
            .handle_backend_event(live_subtitle_cue_event(Some("Invalid"), start, end));
        assert_eq!(h.controller.snapshot().live_subtitle_start_secs, None);
        assert_eq!(h.controller.snapshot().live_subtitle_end_secs, None);
        let events = h.controller.toggle_sentence_repeat();
        assert!(!h.controller.snapshot().sentence_repeat);
        assert!(events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("No active subtitle cue"))
        ));
        assert!(
            !h.drain_commands()
                .iter()
                .any(|command| matches!(command, PlaybackCommand::SetAbLoop { .. }))
        );
    }

    // Negative delay clamps the shifted start to zero and shifts end once.
    h.controller.set_subtitle_delay(-1.0);
    let _ = h.drain_commands();
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Clamped"),
        Some(0.2),
        Some(2.5),
    ));
    let events = h.controller.toggle_sentence_repeat();
    assert!(h.controller.snapshot().sentence_repeat);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Sentence repeat"))
    ));
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::SetAbLoop {
            a: Some(0.0),
            b: Some(1.5)
        }]
    );
    let _ = h.controller.toggle_sentence_repeat();
    let _ = h.drain_commands();

    // A delay that shifts the whole cue before zero leaves no valid interval.
    h.controller.set_subtitle_delay(-2.0);
    let _ = h.drain_commands();
    h.controller.handle_backend_event(live_subtitle_cue_event(
        Some("Before zero"),
        Some(0.2),
        Some(1.0),
    ));
    let events = h.controller.toggle_sentence_repeat();
    assert!(!h.controller.snapshot().sentence_repeat);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("No active subtitle cue"))
    ));
    assert!(
        !h.drain_commands()
            .iter()
            .any(|command| matches!(command, PlaybackCommand::SetAbLoop { .. }))
    );
}

#[test]
fn stale_live_subtitle_cue_events_are_dropped_during_backend_markers() {
    struct SequencedBackend {
        commands: crossbeam_channel::Sender<PlaybackCommand>,
        events: Receiver<PlaybackEvent>,
    }
    impl PlaybackBackend for SequencedBackend {
        fn send_command(&self, command: PlaybackCommand) -> Result<(), CoreError> {
            self.commands
                .send(command)
                .map_err(|err| CoreError::Backend(err.to_string()))
        }
        fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
            self.events.clone()
        }
        fn shutdown(&self) {}
        fn sequences_events(&self) -> bool {
            true
        }
    }

    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events) = crossbeam_channel::unbounded();
    let backend = Arc::new(SequencedBackend {
        commands: cmd_tx,
        events,
    });
    let mut controller =
        PlaybackController::new(backend, LibraryDb::open_in_memory().unwrap(), config());
    let source = MediaSource::Uri("https://x/stale-cue.mkv".into());
    controller.load_playlist_and_play(vec![source.clone()], 0);
    let mut sent_load = false;
    while let Ok(command) = commands.try_recv() {
        if matches!(&command, PlaybackCommand::Load { source: loaded, .. } if *loaded == source) {
            sent_load = true;
        }
    }
    assert!(sent_load, "load should send a Load command");

    // Load marker is still pending: an old cue event must be ignored.
    controller.handle_backend_event(live_subtitle_cue_event(Some("Stale"), Some(1.0), Some(2.0)));
    assert_eq!(controller.snapshot().live_subtitle_text, None);
    assert_eq!(controller.snapshot().live_subtitle_start_secs, None);

    // Once the backend accepts the load, live cue events belong to the new file.
    controller.handle_backend_event(PlaybackEvent::LoadStarted {
        source: source.clone(),
    });
    controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
        "stale-cue.mkv",
        120.0,
        true,
    )));
    controller.handle_backend_event(live_subtitle_cue_event(Some("Fresh"), Some(1.0), Some(2.0)));
    assert_eq!(
        controller.snapshot().live_subtitle_text.as_deref(),
        Some("Fresh")
    );
    assert_eq!(controller.snapshot().live_subtitle_start_secs, Some(1.0));
    assert_eq!(controller.snapshot().live_subtitle_end_secs, Some(2.0));

    // Stop clears immediately and fences stale cue events until StopApplied.
    controller.stop();
    assert_eq!(controller.snapshot().live_subtitle_text, None);
    assert_eq!(controller.snapshot().live_subtitle_start_secs, None);
    controller.handle_backend_event(live_subtitle_cue_event(
        Some("Stale after stop"),
        Some(3.0),
        Some(4.0),
    ));
    assert_eq!(controller.snapshot().live_subtitle_text, None);
    assert_eq!(controller.snapshot().live_subtitle_start_secs, None);
    controller.handle_backend_event(PlaybackEvent::StopApplied);
    assert_eq!(controller.snapshot().live_subtitle_start_secs, None);
}

#[test]
fn metadata_updated_replaces_and_clears_live_tags() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://stream.example/radio".into());
    h.controller.load_playlist_and_play(vec![source.clone()], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Station".into(),
            artist: Some("Old Artist".into()),
            album: Some("Old Album".into()),
            has_audio: true,
            ..MediaMetadata::default()
        }));
    assert_eq!(
        h.controller
            .snapshot()
            .metadata
            .as_ref()
            .unwrap()
            .artist
            .as_deref(),
        Some("Old Artist")
    );

    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::MetadataUpdated {
            title: Some("New Song".into()),
            artist: Some("New Artist".into()),
            album: None,
        });
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.controller.snapshot().title, "New Song");
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.title, "New Song");
    assert_eq!(metadata.artist.as_deref(), Some("New Artist"));
    assert_eq!(metadata.album, None);

    // A blank title must not wipe a valid title, while missing artist/album
    // explicitly clear previously reported tags.
    h.controller
        .handle_backend_event(PlaybackEvent::MetadataUpdated {
            title: Some("   ".into()),
            artist: None,
            album: None,
        });
    assert_eq!(h.controller.snapshot().title, "New Song");
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.title, "New Song");
    assert_eq!(metadata.artist, None);
    assert_eq!(metadata.album, None);
}

#[test]
fn set_stream_quality_reloads_active_stream_at_position_and_persists_config() {
    let dir = tempfile::tempdir().unwrap();
    let config_path = dir.path().join("config.toml");
    let mut h = Harness::with_config_path(config(), config_path.clone());
    let source = MediaSource::Uri("https://example.com/live.m3u8".into());
    h.controller.load_playlist_and_play(vec![source.clone()], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Live Stream".into(),
            artist: Some("Old Artist".into()),
            album: Some("Old Album".into()),
            duration_secs: 120.0,
            has_video: true,
            has_audio: true,
            ..MediaMetadata::default()
        }));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 37.5,
            duration: 120.0,
        });
    let _ = h.drain_commands();

    let events = h
        .controller
        .set_stream_quality(crate::StreamQuality::Max720p);
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("max720p"))
    ));
    assert_eq!(
        h.controller.config().network.ytdl_quality,
        crate::StreamQuality::Max720p
    );
    assert_eq!(
        Config::load_from(&config_path)
            .unwrap()
            .network
            .ytdl_quality,
        crate::StreamQuality::Max720p
    );
    let commands = h.drain_commands();
    assert!(matches!(
        commands.first(),
        Some(PlaybackCommand::UpdateNetworkConfig(network))
            if network.ytdl_quality == crate::StreamQuality::Max720p
    ));
    assert_eq!(
        commands.get(1),
        Some(&PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(37.5),
        })
    );
    // Reloading clears stale metadata immediately while the new load starts.
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);
    assert!(h.controller.snapshot().metadata.is_none());
    assert_eq!(h.controller.snapshot().position, 37.5);

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Reloaded Stream",
            120.0,
            true,
        )));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(h.controller.snapshot().position, 37.5);
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.artist, None);
    assert_eq!(metadata.album, None);
}

#[test]
fn set_stream_quality_paused_reload_restores_pause_and_position() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://example.com/live.m3u8".into());
    h.controller.load_playlist_and_play(vec![source.clone()], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Live Stream".into(),
            artist: Some("Old Artist".into()),
            album: Some("Old Album".into()),
            duration_secs: 120.0,
            has_video: true,
            has_audio: true,
            ..MediaMetadata::default()
        }));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 42.0,
            duration: 120.0,
        });
    h.controller.pause();
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    let _ = h.drain_commands();

    let _ = h
        .controller
        .set_stream_quality(crate::StreamQuality::Max480p);
    let commands = h.drain_commands();
    assert!(matches!(
        commands.first(),
        Some(PlaybackCommand::UpdateNetworkConfig(network))
            if network.ytdl_quality == crate::StreamQuality::Max480p
    ));
    assert_eq!(
        commands.get(1),
        Some(&PlaybackCommand::Load {
            source,
            start_position_secs: Some(42.0),
        })
    );
    assert_eq!(commands.get(2), Some(&PlaybackCommand::Pause));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    assert!(h.controller.snapshot().metadata.is_none());

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Reloaded Stream",
            120.0,
            true,
        )));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    assert_eq!(h.controller.snapshot().position, 42.0);
    assert_eq!(
        h.controller.snapshot().metadata.as_ref().unwrap().artist,
        None
    );
    assert_eq!(
        h.controller.snapshot().metadata.as_ref().unwrap().album,
        None
    );

    // A late paused state notification from the backend stays idempotent.
    h.controller
        .handle_backend_event(PlaybackEvent::StateChanged(PlaybackStatus::Paused));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    assert_eq!(h.controller.snapshot().position, 42.0);
}

#[test]
fn set_stream_quality_paused_cue_reload_preserves_title_range_and_clears_metadata() {
    let source = MediaSource::Uri("https://x/cue-album.flac".into());
    let item = PlaylistItem {
        source: source.clone(),
        title: "Track Two".into(),
        duration_secs: Some(60.0),
        start_secs: Some(60.0),
        end_secs: Some(120.0),
    };
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(vec![item], false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Full Album".into(),
            artist: Some("Album Artist".into()),
            album: Some("Album".into()),
            duration_secs: 240.0,
            has_audio: true,
            ..MediaMetadata::default()
        }));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 75.0,
            duration: 240.0,
        });
    h.controller.pause();
    let _ = h.drain_commands();

    let _ = h
        .controller
        .set_stream_quality(crate::StreamQuality::Max1080p);
    assert_eq!(h.controller.snapshot().title, "Track Two");
    assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));
    assert_eq!(h.controller.snapshot().track_range_end, Some(120.0));
    assert_eq!(h.controller.snapshot().position, 75.0);
    assert!(h.controller.snapshot().metadata.is_none());
    let commands = h.drain_commands();
    assert_eq!(
        commands.get(1),
        Some(&PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: Some(75.0),
        })
    );
    assert_eq!(commands.get(2), Some(&PlaybackCommand::Pause));

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Full Album",
            240.0,
            false,
        )));
    assert_eq!(h.controller.snapshot().title, "Track Two");
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    assert_eq!(h.controller.snapshot().position, 75.0);
    assert_eq!(h.controller.snapshot().display_position(), 15.0);
    assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));
    assert_eq!(h.controller.snapshot().track_range_end, Some(120.0));
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.artist, None);
    assert_eq!(metadata.album, None);

    // Live metadata updates must not overwrite the CUE track title.
    h.controller
        .handle_backend_event(PlaybackEvent::MetadataUpdated {
            title: Some("Backing ICY Title".into()),
            artist: Some("Live Artist".into()),
            album: Some("Live Album".into()),
        });
    assert_eq!(h.controller.snapshot().title, "Track Two");
    assert_eq!(
        h.controller.playlist().current().unwrap().title,
        "Track Two"
    );
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.title, "Full Album");
    assert_eq!(metadata.artist.as_deref(), Some("Live Artist"));
    assert_eq!(metadata.album.as_deref(), Some("Live Album"));
}

#[test]
fn set_stream_quality_without_active_uri_only_updates_backend_network() {
    let mut h = Harness::new(config());
    let _ = h
        .controller
        .set_stream_quality(crate::StreamQuality::AudioOnly);
    let commands = h.drain_commands();
    assert_eq!(commands.len(), 1);
    assert!(matches!(
        &commands[0],
        PlaybackCommand::UpdateNetworkConfig(network)
            if network.ytdl_quality == crate::StreamQuality::AudioOnly
    ));
    assert_eq!(
        h.controller.config().network.ytdl_quality,
        crate::StreamQuality::AudioOnly
    );

    // Same value is a no-op for the backend command stream.
    let _ = h
        .controller
        .set_stream_quality(crate::StreamQuality::AudioOnly);
    assert!(h.drain_commands().is_empty());
}

#[test]
fn update_config_ytdl_quality_change_reloads_active_uri_at_position() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://example.com/live.m3u8".into());
    h.controller.load_playlist_and_play(vec![source.clone()], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Live Stream".into(),
            artist: Some("Old Artist".into()),
            album: Some("Old Album".into()),
            duration_secs: 120.0,
            has_video: true,
            has_audio: true,
            ..MediaMetadata::default()
        }));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 37.5,
            duration: 120.0,
        });
    let _ = h.drain_commands();

    let mut next = h.controller.config().clone();
    next.network.ytdl_quality = crate::StreamQuality::Max720p;
    let events = h.controller.update_config(next).unwrap();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.iter().any(
        |event| matches!(event, ControllerEvent::Osd(message) if message.to_english_string().contains("Settings"))
    ));
    assert_eq!(
        h.controller.config().network.ytdl_quality,
        crate::StreamQuality::Max720p
    );

    let commands = h.drain_commands();
    assert_eq!(
        commands,
        vec![
            PlaybackCommand::UpdateNetworkConfig(h.controller.config().network.clone()),
            PlaybackCommand::Load {
                source,
                start_position_secs: Some(37.5),
            },
        ]
    );
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);
    assert_eq!(h.controller.snapshot().position, 37.5);
    assert!(h.controller.snapshot().metadata.is_none());

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Reloaded Stream",
            120.0,
            true,
        )));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(h.controller.snapshot().position, 37.5);
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.artist, None);
    assert_eq!(metadata.album, None);
}

#[test]
fn update_config_ytdl_quality_paused_cue_reload_preserves_pause_title_range_and_clears_metadata() {
    let source = MediaSource::Uri("https://x/cue-album.flac".into());
    let item = PlaylistItem {
        source: source.clone(),
        title: "Track Two".into(),
        duration_secs: Some(60.0),
        start_secs: Some(60.0),
        end_secs: Some(120.0),
    };
    let mut h = Harness::new(config());
    h.controller.open_resolved_items(vec![item], false);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Full Album".into(),
            artist: Some("Album Artist".into()),
            album: Some("Album".into()),
            duration_secs: 240.0,
            has_audio: true,
            ..MediaMetadata::default()
        }));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 75.0,
            duration: 240.0,
        });
    h.controller.pause();
    let _ = h.drain_commands();

    let mut next = h.controller.config().clone();
    next.network.ytdl_quality = crate::StreamQuality::Max1080p;
    h.controller.update_config(next).unwrap();
    assert_eq!(h.controller.snapshot().title, "Track Two");
    assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));
    assert_eq!(h.controller.snapshot().track_range_end, Some(120.0));
    assert_eq!(h.controller.snapshot().position, 75.0);
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    assert!(h.controller.snapshot().metadata.is_none());

    let commands = h.drain_commands();
    assert_eq!(
        commands,
        vec![
            PlaybackCommand::UpdateNetworkConfig(h.controller.config().network.clone()),
            PlaybackCommand::Load {
                source,
                start_position_secs: Some(75.0),
            },
            PlaybackCommand::Pause,
        ]
    );

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Full Album",
            240.0,
            false,
        )));
    assert_eq!(h.controller.snapshot().title, "Track Two");
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    assert_eq!(h.controller.snapshot().position, 75.0);
    assert_eq!(h.controller.snapshot().display_position(), 15.0);
    assert_eq!(h.controller.snapshot().track_range_start, Some(60.0));
    assert_eq!(h.controller.snapshot().track_range_end, Some(120.0));
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.artist, None);
    assert_eq!(metadata.album, None);
}

#[test]
fn update_config_ytdl_quality_change_skips_reload_for_local_stopped_idle_and_other_network_fields()
{
    // Local files never reload on a stream-quality change.
    {
        let dir = tempfile::tempdir().unwrap();
        let media = media_file(dir.path(), "movie.mp4");
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::LocalPath(media)], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
                "movie.mp4",
                120.0,
                true,
            )));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 20.0,
                duration: 120.0,
            });
        let _ = h.drain_commands();

        let mut next = h.controller.config().clone();
        next.network.ytdl_quality = crate::StreamQuality::Max720p;
        h.controller.update_config(next).unwrap();
        assert_eq!(
            h.drain_commands(),
            vec![PlaybackCommand::UpdateNetworkConfig(
                h.controller.config().network.clone()
            )]
        );
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
    }

    // Stopped URI streams only receive the updated network config.
    {
        let mut h = Harness::new(config());
        h.controller.load_playlist_and_play(
            vec![MediaSource::Uri("https://example.com/live.m3u8".into())],
            0,
        );
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
                "Live Stream",
                120.0,
                true,
            )));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 30.0,
                duration: 120.0,
            });
        h.controller.stop();
        let _ = h.drain_commands();
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);

        let mut next = h.controller.config().clone();
        next.network.ytdl_quality = crate::StreamQuality::Max480p;
        h.controller.update_config(next).unwrap();
        assert_eq!(
            h.drain_commands(),
            vec![PlaybackCommand::UpdateNetworkConfig(
                h.controller.config().network.clone()
            )]
        );
    }

    // Idle controllers have nothing to reload.
    {
        let mut h = Harness::new(config());
        let mut next = h.controller.config().clone();
        next.network.ytdl_quality = crate::StreamQuality::AudioOnly;
        h.controller.update_config(next).unwrap();
        assert_eq!(
            h.drain_commands(),
            vec![PlaybackCommand::UpdateNetworkConfig(
                h.controller.config().network.clone()
            )]
        );
    }

    // Changing unrelated network fields leaves the active stream playing.
    {
        let mut h = Harness::new(config());
        let source = MediaSource::Uri("https://example.com/live.m3u8".into());
        h.controller.load_playlist_and_play(vec![source], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
                "Live Stream",
                120.0,
                true,
            )));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 30.0,
                duration: 120.0,
            });
        let _ = h.drain_commands();

        let mut next = h.controller.config().clone();
        next.network.cache_max_mib = 128;
        h.controller.update_config(next).unwrap();
        assert_eq!(
            h.drain_commands(),
            vec![PlaybackCommand::UpdateNetworkConfig(
                h.controller.config().network.clone()
            )]
        );
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
        assert_eq!(h.controller.snapshot().position, 30.0);
        assert!(h.controller.snapshot().metadata.is_some());
    }
}

#[test]
fn metadata_updated_live_icy_title_static_fallback_and_clear() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://stream.example/radio".into());
    h.controller.load_playlist_and_play(vec![source], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(MediaMetadata {
            title: "Static Station".into(),
            artist: Some("Old Artist".into()),
            album: Some("Old Album".into()),
            has_audio: true,
            ..MediaMetadata::default()
        }));

    // Live ICY song title overrides the static title and updates tags.
    h.controller
        .handle_backend_event(PlaybackEvent::MetadataUpdated {
            title: Some("Live Song A".into()),
            artist: Some("Live Artist".into()),
            album: Some("Live Album".into()),
        });
    assert_eq!(h.controller.snapshot().title, "Live Song A");
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.title, "Live Song A");
    assert_eq!(metadata.artist.as_deref(), Some("Live Artist"));
    assert_eq!(metadata.album.as_deref(), Some("Live Album"));

    // Removing the live title falls back to the static title and clears tags.
    h.controller
        .handle_backend_event(PlaybackEvent::MetadataUpdated {
            title: Some("Static Station".into()),
            artist: None,
            album: None,
        });
    assert_eq!(h.controller.snapshot().title, "Static Station");
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.title, "Static Station");
    assert_eq!(metadata.artist, None);
    assert_eq!(metadata.album, None);

    // A full metadata clear removes tags without blanking the station title.
    h.controller
        .handle_backend_event(PlaybackEvent::MetadataUpdated {
            title: Some("Live Song B".into()),
            artist: Some("Live Artist B".into()),
            album: Some("Live Album B".into()),
        });
    assert_eq!(h.controller.snapshot().title, "Live Song B");
    h.controller
        .handle_backend_event(PlaybackEvent::MetadataUpdated {
            title: None,
            artist: None,
            album: None,
        });
    assert_eq!(h.controller.snapshot().title, "Live Song B");
    let metadata = h.controller.snapshot().metadata.as_ref().unwrap();
    assert_eq!(metadata.title, "Live Song B");
    assert_eq!(metadata.artist, None);
    assert_eq!(metadata.album, None);
}

#[test]
fn custom_smart_playlist_controller_crud_play_and_enqueue() {
    let db = LibraryDb::open_in_memory().unwrap();
    let folder = db.add_library_folder("/smart/custom").unwrap();
    let items = vec![
        ScannedMediaItem {
            uri: "https://example.com/custom/keep-1.mp4".into(),
            title: "Keep One".into(),
            artist: Some("Artist".into()),
            album: Some("Album".into()),
            media_kind: MediaKind::Video,
            duration_secs: Some(60.0),
            file_size: None,
            modified_at: None,
        },
        ScannedMediaItem {
            uri: "https://example.com/custom/keep-2.mp4".into(),
            title: "Keep Two".into(),
            artist: Some("Artist".into()),
            album: Some("Album".into()),
            media_kind: MediaKind::Video,
            duration_secs: Some(90.0),
            file_size: None,
            modified_at: None,
        },
        ScannedMediaItem {
            uri: "https://example.com/custom/skip.mp4".into(),
            title: "Skip Me".into(),
            artist: Some("Other".into()),
            album: Some("Other".into()),
            media_kind: MediaKind::Video,
            duration_secs: Some(30.0),
            file_size: None,
            modified_at: None,
        },
    ];
    db.sync_folder_items(folder.id, &items).unwrap();
    let mut h = Harness::with_db(db, config());

    let draft = CustomSmartPlaylistDraft {
        name: "Keep Videos".into(),
        media_kind: SmartPlaylistMediaKind::Video,
        query: "keep".into(),
        tag: String::new(),
        watched: SmartPlaylistWatched::Any,
        resume: SmartPlaylistResume::Any,
        min_play_count: None,
        min_duration_secs: Some(30),
        max_duration_secs: Some(120),
        added_within_days: None,
        sort: SmartPlaylistSort::Title,
        limit: 50,
        excluded_tags: String::new(),
        require_all_tags: true,
        folder_ids: Vec::new(),
        folder_scope: SmartPlaylistFolderScope::Any,
    };
    let events = h.controller.create_custom_smart_playlist(&draft);
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert!(
        events.contains(&ControllerEvent::Osd(OsdMessage::SmartPlaylistCreated(
            "Keep Videos".into()
        )))
    );
    let rules = h.controller.custom_smart_playlists();
    assert_eq!(rules.len(), 1);
    let id = rules[0].id;
    assert_eq!(
        h.controller
            .custom_smart_playlist_items(id)
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>(),
        vec!["Keep One", "Keep Two"]
    );
    // Unsaved drafts can be previewed with the same query semantics.
    assert_eq!(
        h.controller
            .preview_custom_smart_playlist(&CustomSmartPlaylistDraft {
                name: "Preview Only".into(),
                min_duration_secs: Some(80),
                ..draft.clone()
            })
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>(),
        vec!["Keep Two"]
    );

    // Duplicate, empty-name and invalid-limit inputs emit localized OSDs.
    let events = h.controller.create_custom_smart_playlist(&draft);
    assert_eq!(
        events,
        vec![ControllerEvent::Osd(
            OsdMessage::SmartPlaylistAlreadyExists("Keep Videos".into())
        )]
    );
    let empty_name = CustomSmartPlaylistDraft {
        name: "   ".into(),
        ..draft.clone()
    };
    assert_eq!(
        h.controller.create_custom_smart_playlist(&empty_name),
        vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistNameEmpty)]
    );
    for limit in [0, 501] {
        let bad_limit = CustomSmartPlaylistDraft {
            name: "Bad Limit".into(),
            limit,
            ..draft.clone()
        };
        assert_eq!(
            h.controller.create_custom_smart_playlist(&bad_limit),
            vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistInvalidLimit)]
        );
        assert_eq!(
            h.controller.update_custom_smart_playlist(id, &bad_limit),
            vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistInvalidLimit)]
        );
    }
    let bad_range = CustomSmartPlaylistDraft {
        name: "Bad Range".into(),
        min_duration_secs: Some(90),
        max_duration_secs: Some(30),
        ..draft.clone()
    };
    assert_eq!(
        h.controller.create_custom_smart_playlist(&bad_range),
        vec![ControllerEvent::Osd(
            OsdMessage::SmartPlaylistInvalidDurationRange
        )]
    );
    let bad_days = CustomSmartPlaylistDraft {
        name: "Bad Days".into(),
        added_within_days: Some(0),
        ..draft.clone()
    };
    assert_eq!(
        h.controller.create_custom_smart_playlist(&bad_days),
        vec![ControllerEvent::Osd(
            OsdMessage::SmartPlaylistInvalidAddedWithin
        )]
    );
    assert_eq!(h.controller.custom_smart_playlists().len(), 1);

    // Play All replaces the queue and starts the first item.
    let _ = h.drain_commands();
    let events = h.controller.play_custom_smart_playlist(id);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 2);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://example.com/custom/keep-1.mp4".into()),
            start_position_secs: None,
        })
    );

    // Enqueue appends the matching items to the current queue.
    let events = h.controller.enqueue_custom_smart_playlist(id);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 4);

    // Update persists the new rule and emits the sidebar refresh event.
    let updated_draft = CustomSmartPlaylistDraft {
        name: "Keep Two".into(),
        media_kind: SmartPlaylistMediaKind::Video,
        query: "two".into(),
        tag: String::new(),
        watched: SmartPlaylistWatched::Any,
        resume: SmartPlaylistResume::Any,
        min_play_count: Some(0),
        min_duration_secs: None,
        max_duration_secs: None,
        added_within_days: None,
        sort: SmartPlaylistSort::Duration,
        limit: 1,
        excluded_tags: String::new(),
        require_all_tags: true,
        folder_ids: Vec::new(),
        folder_scope: SmartPlaylistFolderScope::Any,
    };
    let events = h
        .controller
        .update_custom_smart_playlist(id, &updated_draft);
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert!(
        events.contains(&ControllerEvent::Osd(OsdMessage::SmartPlaylistUpdated(
            "Keep Two".into()
        )))
    );
    let rules = h.controller.custom_smart_playlists();
    assert_eq!(rules[0].name, "Keep Two");
    assert_eq!(rules[0].min_play_count, Some(0));
    assert_eq!(rules[0].tag, "");
    assert_eq!(rules[0].resume, SmartPlaylistResume::Any);
    assert_eq!(
        h.controller
            .custom_smart_playlist_items(id)
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>(),
        vec!["Keep Two"]
    );

    // Duplicate names and missing ids are reported without mutating rules.
    let other = CustomSmartPlaylistDraft {
        name: "Other Rule".into(),
        ..updated_draft.clone()
    };
    assert!(
        h.controller
            .create_custom_smart_playlist(&other)
            .contains(&ControllerEvent::SavedPlaylistsChanged)
    );
    assert_eq!(
        h.controller.update_custom_smart_playlist(id, &other),
        vec![ControllerEvent::Osd(
            OsdMessage::SmartPlaylistAlreadyExists("Other Rule".into())
        )]
    );
    let missing = CustomSmartPlaylistDraft {
        name: "Missing Rule".into(),
        ..updated_draft.clone()
    };
    assert_eq!(
        h.controller.update_custom_smart_playlist(9_999, &missing),
        vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistNotFound)]
    );
    let blank_update = CustomSmartPlaylistDraft {
        name: " ".into(),
        ..updated_draft.clone()
    };
    assert_eq!(
        h.controller.update_custom_smart_playlist(id, &blank_update),
        vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistNameEmpty)]
    );

    // Updated rule Play All / Enqueue starts at Keep Two.
    let _ = h.drain_commands();
    let events = h.controller.play_custom_smart_playlist(id);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 1);
    assert_eq!(
        h.take_command(),
        Some(PlaybackCommand::Load {
            source: MediaSource::Uri("https://example.com/custom/keep-2.mp4".into()),
            start_position_secs: None,
        })
    );
    let events = h.controller.enqueue_custom_smart_playlist(id);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(h.controller.playlist().len(), 2);

    // Empty matches and unknown ids return the structured empty OSD without
    // changing the queue.
    let empty = CustomSmartPlaylistDraft {
        name: "Empty Rule".into(),
        query: "no-such-match".into(),
        ..updated_draft.clone()
    };
    let events = h.controller.create_custom_smart_playlist(&empty);
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    let empty_id = h
        .controller
        .custom_smart_playlists()
        .into_iter()
        .find(|rule| rule.name == "Empty Rule")
        .unwrap()
        .id;
    assert_eq!(
        h.controller.play_custom_smart_playlist(empty_id),
        vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistEmpty)]
    );
    assert_eq!(
        h.controller.enqueue_custom_smart_playlist(empty_id),
        vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistEmpty)]
    );
    assert_eq!(
        h.controller.play_custom_smart_playlist(9_999),
        vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistEmpty)]
    );
    assert_eq!(h.controller.playlist().len(), 2);

    // Delete refreshes the sidebar, rejects repeat deletions and removes rule.
    let events = h.controller.delete_custom_smart_playlist(id);
    assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
    assert!(events.contains(&ControllerEvent::Osd(OsdMessage::SmartPlaylistDeleted)));
    assert_eq!(
        h.controller.delete_custom_smart_playlist(id),
        vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistNotFound)]
    );
    assert_eq!(
        h.controller.play_custom_smart_playlist(id),
        vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistEmpty)]
    );
    assert!(
        h.controller
            .custom_smart_playlists()
            .iter()
            .all(|rule| rule.id != id)
    );
}

#[test]
fn adjust_and_reset_subtitle_pos_preserve_active_profile_scale() {
    use crate::profiles::{PlaybackProfile, ProfileConditions, ProfileOverrides};
    let mut cfg = config();
    cfg.profiles.push(PlaybackProfile::new(
        "Subtitle Scale",
        ProfileConditions::default(),
        ProfileOverrides {
            subtitle_scale: Some(1.5),
            ..ProfileOverrides::default()
        },
    ));
    let mut h = Harness::new(cfg);
    h.controller.apply_profile("Subtitle Scale");
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().subtitle_scale, 1.5);

    h.controller.adjust_subtitle_pos(-10);
    assert_eq!(h.controller.snapshot().subtitle_pos, 90);
    assert!((h.controller.snapshot().subtitle_scale - 1.5).abs() < 1e-6);
    match h.take_command() {
        Some(PlaybackCommand::UpdateSubtitleStyle(style)) => {
            assert_eq!(style.pos, 90);
            assert!(
                (style.scale - 1.5).abs() < 1e-6,
                "active profile scale must survive position adjustment"
            );
        }
        other => panic!("expected UpdateSubtitleStyle, got {other:?}"),
    }
    assert_eq!(h.controller.config().subtitles.pos, 90);
    assert_eq!(h.controller.config().subtitles.scale, 1.0);

    h.controller.reset_subtitle_pos();
    assert_eq!(h.controller.snapshot().subtitle_pos, 100);
    assert!((h.controller.snapshot().subtitle_scale - 1.5).abs() < 1e-6);
    match h.take_command() {
        Some(PlaybackCommand::UpdateSubtitleStyle(style)) => {
            assert_eq!(style.pos, 100);
            assert!(
                (style.scale - 1.5).abs() < 1e-6,
                "active profile scale must survive position reset"
            );
        }
        other => panic!("expected UpdateSubtitleStyle, got {other:?}"),
    }
    assert_eq!(h.controller.config().subtitles.pos, 100);
}

#[test]
fn pause_during_loading_survives_media_loaded_without_watch_time() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://example.com/pending-pause.mkv".into());
    h.controller.load_playlist_and_play(vec![source], 0);
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);
    let _ = h.drain_commands();

    let events = h.controller.pause();
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.take_command(), Some(PlaybackCommand::Pause));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "pending-pause.mkv",
            100.0,
            true,
        )));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    for position in [3.0, 6.0] {
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position,
                duration: 100.0,
            });
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
    }
    assert_eq!(h.controller.playback_stats().total_watch_secs, 0.0);
}

#[test]
fn stream_quality_reload_clears_subtitle_document_and_invalidates_embedded_generation() {
    let dir = tempfile::tempdir().unwrap();
    let srt = dir.path().join("stream.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:02,000\nHello\n").unwrap();
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://example.com/subtitle-stream.m3u8".into());
    h.controller.load_playlist_and_play(vec![source], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("stream", 120.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(20, Some(&srt), true)],
        });
    assert!(h.controller.loaded_subtitle_path().is_some());
    let revision_before = h.controller.subtitle_document_revision();
    let generation_before = h.controller.embedded_subtitle_media_generation();

    let _ = h
        .controller
        .set_stream_quality(crate::StreamQuality::Max720p);
    assert_ne!(h.controller.subtitle_document_revision(), revision_before);
    assert!(h.controller.loaded_subtitle_path().is_none());
    assert!(h.controller.subtitle_document().is_none());
    let generation_after = h.controller.embedded_subtitle_media_generation();
    assert_eq!(generation_after, generation_before.wrapping_add(1));

    // A stale embedded extraction from the pre-reload media must not attach.
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("stream", 120.0, true)));
    h.controller
        .handle_backend_event(PlaybackEvent::TracksUpdated {
            audio: Vec::new(),
            subtitle: vec![subtitle_track_info(10, None, true)],
        });
    let document = SubtitleDocument::parse(
        SubtitleFormat::Srt,
        "1\n00:00:01,000 --> 00:00:02,000\nStale\n",
    );
    let events =
        h.controller
            .set_embedded_subtitle_document(10, generation_before, document.clone());
    assert!(events.is_empty());
    assert!(!h.controller.embedded_subtitle_document_loaded());

    // The current generation is accepted so the stale rejection is meaningful.
    let events = h
        .controller
        .set_embedded_subtitle_document(10, generation_after, document);
    assert_eq!(events, vec![ControllerEvent::StateChanged]);
    assert!(h.controller.embedded_subtitle_document_loaded());

    let revision_before_second = h.controller.subtitle_document_revision();
    let _ = h
        .controller
        .set_stream_quality(crate::StreamQuality::Max480p);
    assert!(h.controller.subtitle_document().is_none());
    assert!(!h.controller.embedded_subtitle_document_loaded());
    assert_ne!(
        h.controller.subtitle_document_revision(),
        revision_before_second
    );
    assert_eq!(
        h.controller.embedded_subtitle_media_generation(),
        generation_after.wrapping_add(1)
    );
}

#[test]
fn update_network_config_quality_change_reloads_active_stream() {
    let mut h = Harness::new(config());
    let source = MediaSource::Uri("https://example.com/network-quality.m3u8".into());
    h.controller.load_playlist_and_play(vec![source.clone()], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Live Stream",
            120.0,
            true,
        )));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 37.5,
            duration: 120.0,
        });
    let _ = h.drain_commands();

    let mut network = h.controller.config().network.clone();
    network.ytdl_quality = crate::StreamQuality::Max720p;
    let events = h.controller.update_network_config(network.clone()).unwrap();
    assert!(events.contains(&ControllerEvent::Osd(OsdMessage::NetworkSettingsSaved)));
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert_eq!(
        h.controller.config().network.ytdl_quality,
        crate::StreamQuality::Max720p
    );
    assert_eq!(
        h.drain_commands(),
        vec![
            PlaybackCommand::UpdateNetworkConfig(network),
            PlaybackCommand::Load {
                source: source.clone(),
                start_position_secs: Some(37.5),
            },
        ]
    );
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);
    assert_eq!(h.controller.snapshot().position, 37.5);
    assert!(h.controller.snapshot().metadata.is_none());
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "Reloaded Stream",
            120.0,
            true,
        )));
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
    assert_eq!(h.controller.snapshot().position, 37.5);

    // Changing unrelated network fields leaves the active stream playing.
    let _ = h.drain_commands();
    let mut cache = h.controller.config().network.clone();
    cache.cache_max_mib = 128;
    let events = h.controller.update_network_config(cache.clone()).unwrap();
    assert_eq!(
        events,
        vec![ControllerEvent::Osd(OsdMessage::NetworkSettingsSaved)]
    );
    assert_eq!(
        h.drain_commands(),
        vec![PlaybackCommand::UpdateNetworkConfig(cache)]
    );
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
}

#[test]
fn remove_current_item_while_stopped_resets_idle_without_loading_next() {
    let mut h = Harness::new(config());
    let first = MediaSource::Uri("https://example.com/stopped-first.mp4".into());
    let second = MediaSource::Uri("https://example.com/stopped-second.mp4".into());
    h.controller
        .load_playlist_and_play(vec![first.clone(), second.clone()], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "stopped-first.mp4",
            100.0,
            true,
        )));
    h.controller
        .handle_backend_event(PlaybackEvent::PositionChanged {
            position: 12.0,
            duration: 100.0,
        });
    h.controller.stop();
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
    assert_eq!(h.controller.snapshot().source, Some(first.clone()));

    let events = h.controller.remove_playlist_item(0);
    assert!(events.contains(&ControllerEvent::PlaylistChanged));
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert!(
        !h.drain_commands().iter().any(|command| matches!(
            command,
            PlaybackCommand::Load { .. } | PlaybackCommand::Stop | PlaybackCommand::Play
        )),
        "removing a stopped current item must not start or stop playback"
    );
    assert_eq!(h.controller.playlist().len(), 1);
    assert_eq!(h.controller.playlist().current_index(), Some(0));
    assert_eq!(h.controller.playlist().current().unwrap().source, second);
    assert_eq!(h.controller.snapshot().status, PlaybackStatus::Idle);
    assert_eq!(h.controller.snapshot().source, None);
    let (queued, cursor) = h.controller.db().load_queue().unwrap();
    assert_eq!(queued.len(), 1);
    assert_eq!(cursor, Some(0));
    assert_eq!(
        h.controller
            .db()
            .resume_position(&first.storage_uri())
            .unwrap(),
        Some(12.0)
    );
}

#[test]
fn take_screenshot_send_error_removes_placeholder_and_reports_failure() {
    struct ScreenshotFailingBackend {
        events: Receiver<PlaybackEvent>,
    }
    impl PlaybackBackend for ScreenshotFailingBackend {
        fn send_command(&self, command: PlaybackCommand) -> Result<(), CoreError> {
            match command {
                PlaybackCommand::TakeScreenshot { .. } => {
                    Err(CoreError::Backend("screenshot command failed".into()))
                }
                _ => Ok(()),
            }
        }
        fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
            self.events.clone()
        }
        fn shutdown(&self) {}
    }
    let dir = tempfile::tempdir().unwrap();
    let (_tx, rx) = crossbeam_channel::unbounded();
    let backend = Arc::new(ScreenshotFailingBackend { events: rx });
    let db = LibraryDb::open_in_memory().unwrap();
    let mut cfg = config();
    cfg.screenshots.directory = Some(dir.path().to_path_buf());
    cfg.screenshots.format = crate::backend::ScreenshotFormat::Png;
    let mut controller = PlaybackController::new(backend, db, cfg);
    controller.load_playlist_and_play(
        vec![MediaSource::Uri("https://example.com/movie.mkv".into())],
        0,
    );
    controller.handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
    let events = controller.take_screenshot(ScreenshotMode::Video);
    assert_eq!(events.len(), 1);
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::ScreenshotFailed(message))
            if message.contains("screenshot command failed")
    )));
    assert!(
        std::fs::read_dir(dir.path()).unwrap().next().is_none(),
        "failed screenshot command must not leave its reserved placeholder"
    );
}

#[test]
fn export_queue_to_m3u_creates_parents_and_atomically_replaces_existing_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(config());
    h.controller.load_playlist_and_play(
        vec![MediaSource::Uri(
            "https://example.com/m3u-atomic-first.mp4".into(),
        )],
        0,
    );
    let path = dir.path().join("nested").join("deeper").join("queue.m3u");
    h.controller.export_queue_to_m3u(&path).unwrap();
    let first = std::fs::read_to_string(&path).unwrap();
    assert!(first.starts_with("#EXTM3U\n"));
    assert!(first.contains("https://example.com/m3u-atomic-first.mp4"));

    h.controller.enqueue_sources(vec![MediaSource::Uri(
        "https://example.com/m3u-atomic-second.mp4".into(),
    )]);
    h.controller.export_queue_to_m3u(&path).unwrap();
    let second = std::fs::read_to_string(&path).unwrap();
    assert!(second.contains("https://example.com/m3u-atomic-first.mp4"));
    assert!(second.contains("https://example.com/m3u-atomic-second.mp4"));
    let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(
        leftovers.is_empty(),
        "atomic export left temporary files behind: {leftovers:?}"
    );
}

#[test]
fn open_sources_with_subtitles_does_not_retain_on_failed_open_while_media_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "loaded.mp4");
    let subtitle = dir.path().join("stale.srt");
    std::fs::write(&subtitle, "1\n00:00:00,000 --> 00:00:01,000\nStale\n").unwrap();
    let mut h = Harness::new(config());
    h.controller
        .load_playlist_and_play(vec![MediaSource::LocalPath(media.clone())], 0);
    let _ = h.drain_commands();
    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "loaded.mp4",
            120.0,
            true,
        )));
    let _ = h.drain_commands();
    assert_eq!(
        h.controller.snapshot().source,
        Some(MediaSource::LocalPath(media.clone()))
    );
    assert!(!h.controller.playlist().is_empty());

    let missing = dir.path().join("missing.mp4");
    let events = h
        .controller
        .open_source_with_subtitles(MediaSource::LocalPath(missing), vec![subtitle]);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::FileNotFound(_))))
    );
    assert_eq!(
        h.controller.snapshot().source,
        Some(MediaSource::LocalPath(media))
    );
    assert!(!h.controller.playlist().is_empty());

    h.controller
        .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
            "loaded.mp4",
            120.0,
            true,
        )));
    let commands = h.drain_commands();
    assert!(
        !commands
            .iter()
            .any(|command| matches!(command, PlaybackCommand::AddExternalSubtitle(_))),
        "rejected open's pending subtitles attached to a later MediaLoaded: {commands:?}"
    );
}

#[test]
fn import_m3u_file_decodes_gbk_and_utf16_playlists() {
    let dir = tempfile::tempdir().unwrap();
    let media = media_file(dir.path(), "song.mp3");
    let gbk_path = dir.path().join("gbk.m3u");
    let gbk_text = "#EXTM3U\n#EXTINF:5,第一首\nsong.mp3\n";
    let (gbk_bytes, _, had_errors) = encoding_rs::GB18030.encode(gbk_text);
    assert!(!had_errors);
    std::fs::write(&gbk_path, gbk_bytes.as_ref()).unwrap();
    let mut h = Harness::new(config());
    let events = h.controller.import_m3u_file(&gbk_path, false);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::PlaylistImported(1))))
    );
    assert_eq!(h.controller.playlist().items()[0].title, "第一首");
    let _ = h.drain_commands();

    let utf16_path = dir.path().join("utf16.m3u");
    let utf16_text = "#EXTM3U\n#EXTINF:6,第二首\nsong.mp3\n";
    let mut utf16_le = vec![0xFF, 0xFE];
    for unit in utf16_text.encode_utf16() {
        utf16_le.extend_from_slice(&unit.to_le_bytes());
    }
    std::fs::write(&utf16_path, &utf16_le).unwrap();
    let events = h.controller.import_m3u_file(&utf16_path, false);
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::PlaylistImported(1))))
    );
    let items = h.controller.playlist().items();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "第二首");
    match &items[0].source {
        MediaSource::LocalPath(path) => {
            assert_eq!(std::fs::canonicalize(path).unwrap(), media);
        }
        other => panic!("expected local path, got {other:?}"),
    }
}

#[test]
fn snapshot_progress_uses_active_cue_track_range() {
    let ranged = PlayerSnapshot {
        position: 90.0,
        duration: 240.0,
        track_range_start: Some(60.0),
        track_range_end: Some(120.0),
        ..PlayerSnapshot::default()
    };
    assert!((ranged.progress() - 0.5).abs() < 1e-6);
    let open_ended = PlayerSnapshot {
        position: 180.0,
        duration: 240.0,
        track_range_start: Some(150.0),
        track_range_end: None,
        ..PlayerSnapshot::default()
    };
    assert!((open_ended.progress() - (30.0 / 90.0)).abs() < 1e-6);
    let ordinary = PlayerSnapshot {
        position: 30.0,
        duration: 120.0,
        ..PlayerSnapshot::default()
    };
    assert!((ordinary.progress() - 0.25).abs() < 1e-6);
    assert_eq!(PlayerSnapshot::default().progress(), 0.0);
}

// ------------------------------------------------------------------
// Capability negotiation
// ------------------------------------------------------------------

fn restricted_capabilities() -> PlaybackCapabilities {
    PlaybackCapabilities {
        features: vec![
            BackendFeature::LocalPathSource,
            BackendFeature::NetworkUriSource,
            BackendFeature::Screenshot,
        ],
        hwdec: HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::Off],
        },
        volume_min: 0.0,
        volume_max: 100.0,
        speed_range: SpeedRange { min: 0.5, max: 2.0 },
        revision: 4,
    }
}

struct RestrictedBackend {
    commands: crossbeam_channel::Sender<PlaybackCommand>,
    events: Receiver<PlaybackEvent>,
}

struct LocalOnlyBackend {
    commands: crossbeam_channel::Sender<PlaybackCommand>,
    events: Receiver<PlaybackEvent>,
}

impl PlaybackBackend for LocalOnlyBackend {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        self.commands
            .send(cmd)
            .map_err(|err| CoreError::Backend(err.to_string()))
    }

    fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        self.events.clone()
    }

    fn shutdown(&self) {}

    fn capabilities(&self) -> PlaybackCapabilities {
        let mut capabilities = restricted_capabilities();
        capabilities
            .features
            .retain(|feature| *feature != BackendFeature::NetworkUriSource);
        capabilities
    }
}

impl PlaybackBackend for RestrictedBackend {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        self.commands
            .send(cmd)
            .map_err(|err| CoreError::Backend(err.to_string()))
    }

    fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        self.events.clone()
    }

    fn shutdown(&self) {}

    fn capabilities(&self) -> PlaybackCapabilities {
        restricted_capabilities()
    }
}

#[test]
fn default_backend_capabilities_match_desktop_full() {
    let h = Harness::new(config());
    let expected = PlaybackCapabilities::desktop_full(HwDecCapabilities::default());
    assert_eq!(h.controller.capabilities(), &expected);
    assert_eq!(h.controller.snapshot().capabilities, expected);
    assert_eq!(
        h.controller.snapshot().capabilities,
        PlaybackCapabilities::default()
    );
    assert!(h.controller.snapshot().hwdec_capabilities.is_empty());
    assert!(h.controller.hwdec_capabilities().is_empty());
    assert_eq!(h.controller.snapshot().volume, 100.0);
    assert_eq!(h.controller.snapshot().speed, 1.0);
}

#[test]
fn restricted_capabilities_normalize_initial_state_and_skip_unsupported_commands() {
    let mut cfg = config();
    cfg.volume = 140.0;
    cfg.speed = 3.0;
    cfg.hwdec = HwDecMode::VaApi;
    cfg.profiles.push(crate::profiles::PlaybackProfile::new(
        "Narrow",
        crate::profiles::ProfileConditions::default(),
        crate::profiles::ProfileOverrides {
            speed: Some(3.5),
            ..crate::profiles::ProfileOverrides::default()
        },
    ));
    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events) = crossbeam_channel::unbounded();
    let backend = Arc::new(RestrictedBackend {
        commands: cmd_tx,
        events,
    });
    let mut controller =
        PlaybackController::new(backend, LibraryDb::open_in_memory().unwrap(), cfg);
    let capabilities = restricted_capabilities();
    assert_eq!(controller.capabilities(), &capabilities);
    assert_eq!(controller.snapshot().capabilities, capabilities);
    assert_eq!(controller.snapshot().hwdec_capabilities, capabilities.hwdec);
    assert_eq!(controller.hwdec_capabilities(), &capabilities.hwdec);
    assert_eq!(controller.snapshot().hwdec_requested, HwDecMode::AutoSafe);
    assert_eq!(controller.snapshot().volume, 100.0);
    assert_eq!(controller.snapshot().speed, 2.0);
    assert_eq!(controller.config().volume, 100.0);
    assert_eq!(controller.config().speed, 2.0);
    assert_eq!(controller.config().hwdec, HwDecMode::AutoSafe);
    assert_eq!(controller.config().profiles[0].overrides.speed, Some(2.0));

    // Loading a config through update_config also normalizes profile speed.
    let mut next = Config::default();
    next.profiles.push(crate::profiles::PlaybackProfile::new(
        "Narrow",
        crate::profiles::ProfileConditions::default(),
        crate::profiles::ProfileOverrides {
            speed: Some(3.5),
            ..crate::profiles::ProfileOverrides::default()
        },
    ));
    controller.update_config(next).unwrap();
    assert_eq!(controller.config().profiles[0].overrides.speed, Some(2.0));
    while commands.try_recv().is_ok() {}

    // Supported commands are still forwarded after clamping into the range.
    controller.set_volume(120.0);
    assert_eq!(
        commands.try_recv().unwrap(),
        PlaybackCommand::SetVolume(100.0)
    );
    assert_eq!(controller.snapshot().volume, 100.0);
    controller
        .send_command(PlaybackCommand::SetSpeed(1.5))
        .unwrap();
    assert_eq!(commands.try_recv().unwrap(), PlaybackCommand::SetSpeed(1.5));

    // Unsupported feature and out-of-range commands are skipped without
    // reaching the backend and without disturbing snapshot state.
    let before = controller.snapshot().clone();
    for command in [
        PlaybackCommand::SetGlslShaders(vec![PathBuf::from("/tmp/a.glsl")]),
        PlaybackCommand::SetAudioTrack(Some(1)),
        PlaybackCommand::SetVolume(120.0),
        PlaybackCommand::SetSpeed(3.0),
        PlaybackCommand::SetDeband(true),
    ] {
        assert!(controller.send_command(command).is_ok());
    }
    assert!(commands.try_recv().is_err());
    assert_eq!(controller.snapshot(), &before);

    // A second call for the same unsupported command is also a quiet no-op.
    assert!(
        controller
            .send_command(PlaybackCommand::SetAudioTrack(Some(2)))
            .is_ok()
    );
    assert!(commands.try_recv().is_err());
}

#[test]
fn unsupported_source_load_reports_error_without_leaving_loading_state() {
    let db = LibraryDb::open_in_memory().unwrap();
    let playlist_id = db.create_playlist("Remote").unwrap();
    db.add_playlist_item(
        playlist_id,
        &PlaylistItem {
            source: MediaSource::Uri("https://example.com/movie.m4v".into()),
            title: "movie.m4v".into(),
            duration_secs: None,
            start_secs: None,
            end_secs: None,
        },
    )
    .unwrap();
    let (cmd_tx, commands) = crossbeam_channel::unbounded();
    let (_event_tx, events) = crossbeam_channel::unbounded();
    let backend = Arc::new(LocalOnlyBackend {
        commands: cmd_tx,
        events,
    });
    let mut controller = PlaybackController::new(backend, db, config());
    let events = controller.open_source(MediaSource::Uri("https://example.com/movie.m4v".into()));
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::Error(message))
            if message.contains("unsupported backend feature: network_uri_source")
    )));
    assert_eq!(controller.snapshot().source, None);
    assert_eq!(controller.snapshot().status, PlaybackStatus::Idle);
    assert!(commands.try_recv().is_err());

    // Saved-playlist entries use the same precheck and must not append a
    // misleading "Playlist loaded" OSD over the unsupported-source error.
    let events = controller.load_saved_playlist(playlist_id);
    assert!(events.iter().any(|event| matches!(
        event,
        ControllerEvent::Osd(OsdMessage::Error(message))
            if message.contains("unsupported backend feature: network_uri_source")
    )));
    assert!(!events.contains(&ControllerEvent::Osd(OsdMessage::PlaylistLoaded)));
    assert_eq!(controller.snapshot().source, None);
    assert_eq!(controller.snapshot().status, PlaybackStatus::Idle);
    assert!(commands.try_recv().is_err());

    // Supported local sources (including local `file://` URIs) still load.
    let events = controller.open_source(MediaSource::Uri(
        "file:///tmp/lumina-local-source.mp4".into(),
    ));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ControllerEvent::StateChanged))
    );
    assert!(matches!(
        commands.try_recv(),
        Ok(PlaybackCommand::Load {
            source: MediaSource::Uri(_),
            ..
        })
    ));
}

#[test]
fn capabilities_changed_event_updates_snapshot_and_normalizes_state() {
    let mut h = Harness::new(config());
    h.controller.set_volume(140.0);
    h.controller.set_speed(3.0);
    let _ = h.drain_commands();
    assert_eq!(h.controller.snapshot().volume, 140.0);
    assert_eq!(h.controller.snapshot().speed, 3.0);

    let capabilities = restricted_capabilities();
    let events = h
        .controller
        .handle_backend_event(PlaybackEvent::CapabilitiesChanged(capabilities.clone()));
    assert!(events.contains(&ControllerEvent::StateChanged));
    assert_eq!(h.controller.capabilities(), &capabilities);
    assert_eq!(h.controller.snapshot().capabilities, capabilities);
    assert_eq!(
        h.controller.snapshot().hwdec_capabilities,
        capabilities.hwdec
    );
    assert_eq!(h.controller.hwdec_capabilities(), &capabilities.hwdec);
    assert_eq!(h.controller.snapshot().volume, 100.0);
    assert_eq!(h.controller.snapshot().speed, 2.0);
    assert_eq!(h.controller.config().volume, 100.0);
    // Ad-hoc speed changes do not persist into config; the stored default stays
    // valid within the new range.
    assert_eq!(h.controller.config().speed, 1.0);

    assert!(
        h.controller
            .send_command(PlaybackCommand::SetGlslShaders(Vec::new()))
            .is_ok()
    );
    assert!(h.take_command().is_none());
    h.controller
        .send_command(PlaybackCommand::SetVolume(100.0))
        .unwrap();
    assert_eq!(h.take_command(), Some(PlaybackCommand::SetVolume(100.0)));
}
