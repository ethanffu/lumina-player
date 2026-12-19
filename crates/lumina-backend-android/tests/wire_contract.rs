use std::path::PathBuf;

use lumina_backend_android::{
    ExoPlayerBackend, ExoPlayerEvent, ExoPlayerEventKind, ExoPlayerOp, ExoPlayerOpKind,
    ExoPlayerState,
};
use lumina_core::{
    AudioDeviceInfo, ChapterInfo, EofReason, MediaMetadata, MediaSource, MediaStats,
    PlaybackCommand, PlaybackEvent, PlaybackStatus, TrackInfo, TrackType,
};
use serde_json::{Value, json};

#[test]
fn media_source_json_shapes_and_round_trips() {
    let cases = [
        (
            MediaSource::LocalPath(PathBuf::from("/data/a.mp4")),
            json!({"local_path": "/data/a.mp4"}),
        ),
        (
            MediaSource::Uri("https://example.com/a.mp4".to_string()),
            json!({"uri": "https://example.com/a.mp4"}),
        ),
        (
            MediaSource::FileDescriptor {
                fd: 12,
                display_name: "clip.mp4".to_string(),
            },
            json!({"file_descriptor": {"fd": 12, "display_name": "clip.mp4"}}),
        ),
    ];
    for (source, expected) in cases {
        let value = serde_json::to_value(&source).unwrap();
        assert_eq!(value, expected);
        let parsed: MediaSource = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, source);
    }
}

#[test]
fn playback_command_json_shapes_and_round_trips() {
    let cases: Vec<(PlaybackCommand, Value)> = vec![
        (PlaybackCommand::Play, json!("Play")),
        (PlaybackCommand::Pause, json!("Pause")),
        (PlaybackCommand::TogglePause, json!("TogglePause")),
        (PlaybackCommand::Stop, json!("Stop")),
        (
            PlaybackCommand::SeekAbsolute(12.5),
            json!({"SeekAbsolute": 12.5}),
        ),
        (
            PlaybackCommand::SeekRelative(-5.0),
            json!({"SeekRelative": -5.0}),
        ),
        (
            PlaybackCommand::SetVolume(100.0),
            json!({"SetVolume": 100.0}),
        ),
        (PlaybackCommand::SetMute(true), json!({"SetMute": true})),
        (PlaybackCommand::SetSpeed(1.25), json!({"SetSpeed": 1.25})),
        (
            PlaybackCommand::Load {
                source: MediaSource::Uri("file:///a.mp4".to_string()),
                start_position_secs: None,
            },
            json!({
                "Load": {
                    "source": {"uri": "file:///a.mp4"},
                    "start_position_secs": null
                }
            }),
        ),
        (
            PlaybackCommand::Load {
                source: MediaSource::FileDescriptor {
                    fd: 7,
                    display_name: "clip.mp4".to_string(),
                },
                start_position_secs: Some(5.0),
            },
            json!({
                "Load": {
                    "source": {"file_descriptor": {"fd": 7, "display_name": "clip.mp4"}},
                    "start_position_secs": 5.0
                }
            }),
        ),
        (
            PlaybackCommand::SetHwDecMode(lumina_core::HwDecMode::AutoSafe),
            json!({"SetHwDecMode": "auto-safe"}),
        ),
        (
            PlaybackCommand::ResizeViewport {
                width: 1280,
                height: 720,
            },
            json!({"ResizeViewport": {"width": 1280, "height": 720}}),
        ),
    ];
    for (command, expected) in cases {
        let value = serde_json::to_value(&command).unwrap();
        assert_eq!(value, expected);
        let parsed: PlaybackCommand = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, command);
    }
}

#[test]
fn playback_event_json_shapes_and_round_trips() {
    let track = TrackInfo {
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
    let metadata = MediaMetadata {
        title: "Clip".to_string(),
        artist: Some("Artist".to_string()),
        album: None,
        duration_secs: 42.0,
        has_video: true,
        has_audio: true,
        width: Some(1280),
        height: Some(720),
        video_codec: None,
        audio_codec: None,
    };
    let shaped = [
        (
            PlaybackEvent::StateChanged(PlaybackStatus::Playing),
            json!({"StateChanged": "playing"}),
        ),
        (
            PlaybackEvent::PositionChanged {
                position: 12.0,
                duration: 120.0,
            },
            json!({"PositionChanged": {"position": 12.0, "duration": 120.0}}),
        ),
        (
            PlaybackEvent::LoadStarted {
                source: MediaSource::Uri("file:///a.mp4".to_string()),
            },
            json!({"LoadStarted": {"source": {"uri": "file:///a.mp4"}}}),
        ),
        (PlaybackEvent::StopApplied, json!("StopApplied")),
        (
            PlaybackEvent::Warning("android: degraded".to_string()),
            json!({"Warning": "android: degraded"}),
        ),
        (
            PlaybackEvent::Error("android: failed".to_string()),
            json!({"Error": "android: failed"}),
        ),
        (
            PlaybackEvent::EndOfFile {
                reason: EofReason::Eof,
            },
            json!({"EndOfFile": {"reason": "eof"}}),
        ),
        (
            PlaybackEvent::BufferingChanged {
                buffering: true,
                percent: Some(40),
            },
            json!({"BufferingChanged": {"buffering": true, "percent": 40}}),
        ),
    ];
    for (event, expected) in shaped {
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value, expected);
        let parsed: PlaybackEvent = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, event);
    }

    let round_trip = vec![
        PlaybackEvent::StateChanged(PlaybackStatus::Loading),
        PlaybackEvent::PositionChanged {
            position: 1.0,
            duration: 2.0,
        },
        PlaybackEvent::MediaLoaded(metadata),
        PlaybackEvent::MetadataUpdated {
            title: Some("Live".to_string()),
            artist: Some("Artist".to_string()),
            album: None,
        },
        PlaybackEvent::TracksUpdated {
            audio: vec![track.clone()],
            subtitle: vec![TrackInfo {
                id: 2,
                track_type: TrackType::Subtitle,
                title: None,
                lang: Some("eng".to_string()),
                codec: None,
                selected: false,
                external: true,
                external_filename: Some(PathBuf::from("/sub.srt")),
                default: false,
            }],
        },
        PlaybackEvent::StatsUpdated(MediaStats::default()),
        PlaybackEvent::VolumeChanged {
            volume: 80.0,
            muted: false,
        },
        PlaybackEvent::SpeedChanged(1.25),
        PlaybackEvent::BufferingChanged {
            buffering: false,
            percent: None,
        },
        PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        },
        PlaybackEvent::ChaptersUpdated(vec![ChapterInfo {
            index: 0,
            title: "Intro".to_string(),
            start_secs: 0.0,
        }]),
        PlaybackEvent::CurrentChapterChanged(Some(0)),
        PlaybackEvent::ScreenshotSaved(PathBuf::from("/shot.png")),
        PlaybackEvent::ScreenshotFailed("android: not supported".to_string()),
        PlaybackEvent::AudioDevicesUpdated {
            devices: vec![AudioDeviceInfo {
                name: "default".to_string(),
                description: "Default output".to_string(),
            }],
            active: "default".to_string(),
        },
        PlaybackEvent::Warning("android: warn".to_string()),
        PlaybackEvent::Error("android: error".to_string()),
        PlaybackEvent::LoadStarted {
            source: MediaSource::Uri("https://example.com/live.m3u8".to_string()),
        },
        PlaybackEvent::StopApplied,
        PlaybackEvent::ActiveSubtitleCueChanged {
            text: Some("Hello".to_string()),
            start_secs: Some(1.0),
            end_secs: Some(2.0),
        },
    ];
    for event in round_trip {
        let value = serde_json::to_value(&event).unwrap();
        let parsed: PlaybackEvent = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, event);
    }
}

#[test]
fn exoplayer_op_json_shapes_and_round_trips() {
    let cases = vec![
        (
            ExoPlayerOp {
                seq: 1,
                generation: 2,
                op: ExoPlayerOpKind::Load {
                    source: MediaSource::Uri("file:///a.mp4".to_string()),
                    start_position_secs: None,
                },
            },
            json!({
                "seq": 1,
                "generation": 2,
                "op": "load",
                "source": {"uri": "file:///a.mp4"},
                "start_position_secs": null
            }),
        ),
        (
            ExoPlayerOp {
                seq: 2,
                generation: 2,
                op: ExoPlayerOpKind::Play,
            },
            json!({"seq": 2, "generation": 2, "op": "play"}),
        ),
        (
            ExoPlayerOp {
                seq: 3,
                generation: 2,
                op: ExoPlayerOpKind::Pause,
            },
            json!({"seq": 3, "generation": 2, "op": "pause"}),
        ),
        (
            ExoPlayerOp {
                seq: 4,
                generation: 2,
                op: ExoPlayerOpKind::Stop,
            },
            json!({"seq": 4, "generation": 2, "op": "stop"}),
        ),
        (
            ExoPlayerOp {
                seq: 5,
                generation: 2,
                op: ExoPlayerOpKind::Release,
            },
            json!({"seq": 5, "generation": 2, "op": "release"}),
        ),
        (
            ExoPlayerOp {
                seq: 6,
                generation: 2,
                op: ExoPlayerOpKind::Seek {
                    position_secs: 12.5,
                },
            },
            json!({"seq": 6, "generation": 2, "op": "seek", "position_secs": 12.5}),
        ),
        (
            ExoPlayerOp {
                seq: 7,
                generation: 2,
                op: ExoPlayerOpKind::SetVolume {
                    volume_percent: 75.0,
                },
            },
            json!({"seq": 7, "generation": 2, "op": "set_volume", "volume_percent": 75.0}),
        ),
        (
            ExoPlayerOp {
                seq: 8,
                generation: 2,
                op: ExoPlayerOpKind::SetMute { muted: true },
            },
            json!({"seq": 8, "generation": 2, "op": "set_mute", "muted": true}),
        ),
        (
            ExoPlayerOp {
                seq: 9,
                generation: 2,
                op: ExoPlayerOpKind::SetSpeed { speed: 1.25 },
            },
            json!({"seq": 9, "generation": 2, "op": "set_speed", "speed": 1.25}),
        ),
        (
            ExoPlayerOp {
                seq: 10,
                generation: 2,
                op: ExoPlayerOpKind::SetAudioTrack {
                    track_id: Some(1001),
                },
            },
            json!({"seq": 10, "generation": 2, "op": "set_audio_track", "track_id": 1001}),
        ),
        (
            ExoPlayerOp {
                seq: 11,
                generation: 2,
                op: ExoPlayerOpKind::SetAudioTrack { track_id: None },
            },
            json!({"seq": 11, "generation": 2, "op": "set_audio_track", "track_id": null}),
        ),
        (
            ExoPlayerOp {
                seq: 12,
                generation: 2,
                op: ExoPlayerOpKind::SetSubtitleTrack {
                    track_id: Some(2002),
                },
            },
            json!({"seq": 12, "generation": 2, "op": "set_subtitle_track", "track_id": 2002}),
        ),
        (
            ExoPlayerOp {
                seq: 13,
                generation: 2,
                op: ExoPlayerOpKind::SetSubtitleTrack { track_id: None },
            },
            json!({"seq": 13, "generation": 2, "op": "set_subtitle_track", "track_id": null}),
        ),
        (
            ExoPlayerOp {
                seq: 14,
                generation: 2,
                op: ExoPlayerOpKind::AddExternalSubtitle {
                    path: "/sandbox/movie.en.srt".to_string(),
                },
            },
            json!({
                "seq": 14,
                "generation": 2,
                "op": "add_external_subtitle",
                "path": "/sandbox/movie.en.srt"
            }),
        ),
        (
            ExoPlayerOp {
                seq: 15,
                generation: 2,
                op: ExoPlayerOpKind::UpdateSubtitleStyle {
                    style: lumina_backend_android::SubtitleStyleOp {
                        scale: 1.25,
                        pos: 90,
                        color: "#FFFFFF".to_string(),
                        border_size: 2.5,
                        border_color: "#CC000000".to_string(),
                        bg_opacity: 0.5,
                        bold: true,
                    },
                },
            },
            json!({
                "seq": 15,
                "generation": 2,
                "op": "update_subtitle_style",
                "style": {
                    "scale": 1.25,
                    "pos": 90,
                    "color": "#FFFFFF",
                    "border_size": 2.5,
                    "border_color": "#CC000000",
                    "bg_opacity": 0.5,
                    "bold": true
                }
            }),
        ),
    ];
    for (op, expected) in cases {
        let value = serde_json::to_value(&op).unwrap();
        assert_eq!(value, expected);
        let parsed: ExoPlayerOp = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, op);
    }
}

#[test]
fn exoplayer_event_json_shapes_and_round_trips() {
    let audio = TrackInfo {
        id: 1,
        track_type: TrackType::Audio,
        title: None,
        lang: None,
        codec: None,
        selected: true,
        external: false,
        external_filename: None,
        default: true,
    };
    let cases = vec![
        (
            ExoPlayerEvent::new(
                3,
                None,
                ExoPlayerEventKind::Prepared {
                    duration_secs: 123.5,
                    width: Some(1920),
                    height: Some(1080),
                    has_video: true,
                    has_audio: true,
                    title: Some("Title".to_string()),
                },
            ),
            json!({
                "generation": 3,
                "type": "prepared",
                "duration_secs": 123.5,
                "width": 1920,
                "height": 1080,
                "has_video": true,
                "has_audio": true,
                "title": "Title"
            }),
        ),
        (
            ExoPlayerEvent::new(
                3,
                None,
                ExoPlayerEventKind::Prepared {
                    duration_secs: 5.0,
                    width: None,
                    height: None,
                    has_video: false,
                    has_audio: true,
                    title: None,
                },
            ),
            json!({
                "generation": 3,
                "type": "prepared",
                "duration_secs": 5.0,
                "has_video": false,
                "has_audio": true
            }),
        ),
        (
            ExoPlayerEvent::new(
                3,
                None,
                ExoPlayerEventKind::State {
                    state: ExoPlayerState::Playing,
                },
            ),
            json!({"generation": 3, "type": "state", "state": "playing"}),
        ),
        (
            ExoPlayerEvent::new(
                3,
                None,
                ExoPlayerEventKind::Position {
                    position_secs: 12.0,
                    duration_secs: 100.0,
                },
            ),
            json!({
                "generation": 3,
                "type": "position",
                "position_secs": 12.0,
                "duration_secs": 100.0
            }),
        ),
        (
            ExoPlayerEvent::new(
                3,
                None,
                ExoPlayerEventKind::Buffering {
                    buffering: true,
                    percent: Some(50),
                },
            ),
            json!({
                "generation": 3,
                "type": "buffering",
                "buffering": true,
                "percent": 50
            }),
        ),
        (
            ExoPlayerEvent::new(3, None, ExoPlayerEventKind::Completed),
            json!({"generation": 3, "type": "completed"}),
        ),
        (
            ExoPlayerEvent::new(
                3,
                None,
                ExoPlayerEventKind::Error {
                    message: "decode failed".to_string(),
                    code: Some("5400102".to_string()),
                },
            ),
            json!({
                "generation": 3,
                "type": "error",
                "message": "decode failed",
                "code": "5400102"
            }),
        ),
        (
            ExoPlayerEvent::new(
                3,
                None,
                ExoPlayerEventKind::Warning {
                    message: "slow".to_string(),
                },
            ),
            json!({"generation": 3, "type": "warning", "message": "slow"}),
        ),
        (
            ExoPlayerEvent::new(
                3,
                None,
                ExoPlayerEventKind::Tracks {
                    audio: vec![audio],
                    subtitle: Vec::new(),
                },
            ),
            json!({
                "generation": 3,
                "type": "tracks",
                "audio": [{
                    "id": 1,
                    "track_type": "audio",
                    "title": null,
                    "lang": null,
                    "codec": null,
                    "selected": true,
                    "external": false,
                    "external_filename": null,
                    "default": true
                }],
                "subtitle": []
            }),
        ),
        (
            ExoPlayerEvent::new(
                3,
                Some(7),
                ExoPlayerEventKind::CommandResult {
                    ok: true,
                    error: None,
                },
            ),
            json!({
                "generation": 3,
                "seq": 7,
                "type": "command_result",
                "ok": true
            }),
        ),
        (
            ExoPlayerEvent::new(
                3,
                Some(8),
                ExoPlayerEventKind::CommandResult {
                    ok: false,
                    error: Some("data source rejected".to_string()),
                },
            ),
            json!({
                "generation": 3,
                "seq": 8,
                "type": "command_result",
                "ok": false,
                "error": "data source rejected"
            }),
        ),
    ];
    for (event, expected) in cases {
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value, expected);
        let parsed: ExoPlayerEvent = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, event);
    }
}

#[test]
fn parsed_host_event_json_feeds_handle_host_event() {
    let backend = ExoPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: MediaSource::Uri("file:///sandbox/clip.mp4".to_string()),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    let event: ExoPlayerEvent = serde_json::from_str(
        r#"{"generation":1,"type":"prepared","duration_secs":10.0,"has_video":false,"has_audio":true}"#,
    )
    .unwrap();
    let events = backend.handle_host_event(event);
    match events.as_slice() {
        [PlaybackEvent::MediaLoaded(meta)] => {
            assert_eq!(meta.title, "clip.mp4");
            assert_eq!(meta.duration_secs, 10.0);
            assert!(!meta.has_video);
            assert!(meta.has_audio);
        }
        other => panic!("unexpected events: {other:?}"),
    }
}
