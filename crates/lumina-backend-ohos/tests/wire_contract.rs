use std::path::PathBuf;

use lumina_backend_ohos::{
    AvPlayerBackend, AvPlayerEvent, AvPlayerEventKind, AvPlayerOp, AvPlayerOpKind, AvPlayerState,
    BridgeAction,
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
            PlaybackCommand::SetAudioTrack(Some(2)),
            json!({"SetAudioTrack": 2}),
        ),
        (
            PlaybackCommand::SetAudioTrack(None),
            json!({"SetAudioTrack": null}),
        ),
        (
            PlaybackCommand::SetSubtitleTrack(Some(4)),
            json!({"SetSubtitleTrack": 4}),
        ),
        (
            PlaybackCommand::SetSubtitleTrack(None),
            json!({"SetSubtitleTrack": null}),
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
            PlaybackEvent::Warning("ohos: degraded".to_string()),
            json!({"Warning": "ohos: degraded"}),
        ),
        (
            PlaybackEvent::Error("ohos: failed".to_string()),
            json!({"Error": "ohos: failed"}),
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
        PlaybackEvent::ScreenshotFailed("ohos: not supported".to_string()),
        PlaybackEvent::AudioDevicesUpdated {
            devices: vec![AudioDeviceInfo {
                name: "default".to_string(),
                description: "Default output".to_string(),
            }],
            active: "default".to_string(),
        },
        PlaybackEvent::Warning("ohos: warn".to_string()),
        PlaybackEvent::Error("ohos: error".to_string()),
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
fn av_player_op_json_shapes_and_round_trips() {
    let cases = vec![
        (
            AvPlayerOp {
                seq: 1,
                generation: 2,
                op: AvPlayerOpKind::Load {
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
            AvPlayerOp {
                seq: 2,
                generation: 2,
                op: AvPlayerOpKind::Play,
            },
            json!({"seq": 2, "generation": 2, "op": "play"}),
        ),
        (
            AvPlayerOp {
                seq: 3,
                generation: 2,
                op: AvPlayerOpKind::Pause,
            },
            json!({"seq": 3, "generation": 2, "op": "pause"}),
        ),
        (
            AvPlayerOp {
                seq: 4,
                generation: 2,
                op: AvPlayerOpKind::Stop,
            },
            json!({"seq": 4, "generation": 2, "op": "stop"}),
        ),
        (
            AvPlayerOp {
                seq: 5,
                generation: 2,
                op: AvPlayerOpKind::Release,
            },
            json!({"seq": 5, "generation": 2, "op": "release"}),
        ),
        (
            AvPlayerOp {
                seq: 6,
                generation: 2,
                op: AvPlayerOpKind::Seek {
                    position_secs: 12.5,
                },
            },
            json!({"seq": 6, "generation": 2, "op": "seek", "position_secs": 12.5}),
        ),
        (
            AvPlayerOp {
                seq: 7,
                generation: 2,
                op: AvPlayerOpKind::SetVolume {
                    volume_percent: 75.0,
                },
            },
            json!({"seq": 7, "generation": 2, "op": "set_volume", "volume_percent": 75.0}),
        ),
        (
            AvPlayerOp {
                seq: 8,
                generation: 2,
                op: AvPlayerOpKind::SetMute { muted: true },
            },
            json!({"seq": 8, "generation": 2, "op": "set_mute", "muted": true}),
        ),
        (
            AvPlayerOp {
                seq: 9,
                generation: 2,
                op: AvPlayerOpKind::SetSpeed { speed: 1.25 },
            },
            json!({"seq": 9, "generation": 2, "op": "set_speed", "speed": 1.25}),
        ),
        (
            AvPlayerOp {
                seq: 10,
                generation: 2,
                op: AvPlayerOpKind::SelectAudioTrack { track_id: Some(3) },
            },
            json!({"seq": 10, "generation": 2, "op": "select_audio_track", "track_id": 3}),
        ),
        (
            AvPlayerOp {
                seq: 11,
                generation: 2,
                op: AvPlayerOpKind::SelectSubtitleTrack { track_id: None },
            },
            json!({"seq": 11, "generation": 2, "op": "select_subtitle_track", "track_id": null}),
        ),
    ];
    for (op, expected) in cases {
        let value = serde_json::to_value(&op).unwrap();
        assert_eq!(value, expected);
        let parsed: AvPlayerOp = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, op);
    }
}

#[test]
fn av_player_event_json_shapes_and_round_trips() {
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
            AvPlayerEvent::new(
                3,
                None,
                AvPlayerEventKind::Prepared {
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
            AvPlayerEvent::new(
                3,
                None,
                AvPlayerEventKind::Prepared {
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
            AvPlayerEvent::new(
                3,
                None,
                AvPlayerEventKind::State {
                    state: AvPlayerState::Playing,
                },
            ),
            json!({"generation": 3, "type": "state", "state": "playing"}),
        ),
        (
            AvPlayerEvent::new(
                3,
                None,
                AvPlayerEventKind::Position {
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
            AvPlayerEvent::new(
                3,
                None,
                AvPlayerEventKind::Buffering {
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
            AvPlayerEvent::new(3, None, AvPlayerEventKind::Completed),
            json!({"generation": 3, "type": "completed"}),
        ),
        (
            AvPlayerEvent::new(
                3,
                None,
                AvPlayerEventKind::Error {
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
            AvPlayerEvent::new(
                3,
                None,
                AvPlayerEventKind::Warning {
                    message: "slow".to_string(),
                },
            ),
            json!({"generation": 3, "type": "warning", "message": "slow"}),
        ),
        (
            AvPlayerEvent::new(
                3,
                None,
                AvPlayerEventKind::Tracks {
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
            AvPlayerEvent::new(
                3,
                Some(7),
                AvPlayerEventKind::CommandResult {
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
            AvPlayerEvent::new(
                3,
                Some(8),
                AvPlayerEventKind::CommandResult {
                    ok: false,
                    error: Some("fdSrc rejected".to_string()),
                },
            ),
            json!({
                "generation": 3,
                "seq": 8,
                "type": "command_result",
                "ok": false,
                "error": "fdSrc rejected"
            }),
        ),
    ];
    for (event, expected) in cases {
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value, expected);
        let parsed: AvPlayerEvent = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, event);
    }
}

#[test]
fn resize_viewport_action_json_round_trip() {
    let action = BridgeAction::ResizeViewport {
        width: 800,
        height: 1280,
    };
    let value = serde_json::to_value(&action).unwrap();
    assert_eq!(
        value,
        json!({"action": "resize_viewport", "width": 800, "height": 1280})
    );
    let parsed: BridgeAction = serde_json::from_value(value).unwrap();
    assert_eq!(parsed, action);
}

#[test]
fn p1_bridge_action_json_shapes_round_trip() {
    use lumina_core::RepeatMode;

    let cases = vec![
        (
            BridgeAction::OpenUrl {
                url: "https://example.com/live.m3u8".to_string(),
                enqueue: false,
            },
            json!({"action": "open_url", "url": "https://example.com/live.m3u8", "enqueue": false}),
        ),
        (
            BridgeAction::OpenUrl {
                url: "http://example.com/a.mp4".to_string(),
                enqueue: true,
            },
            json!({"action": "open_url", "url": "http://example.com/a.mp4", "enqueue": true}),
        ),
        (
            BridgeAction::RestoreSavedQueue,
            json!({"action": "restore_saved_queue"}),
        ),
        (
            BridgeAction::PlayIndex { index: 1 },
            json!({"action": "play_index", "index": 1}),
        ),
        (
            BridgeAction::RemovePlaylistItem { index: 2 },
            json!({"action": "remove_playlist_item", "index": 2}),
        ),
        (
            BridgeAction::ClearPlaylist,
            json!({"action": "clear_playlist"}),
        ),
        (
            BridgeAction::SetRepeatMode {
                mode: RepeatMode::RepeatOne,
            },
            json!({"action": "set_repeat_mode", "mode": "repeat_one"}),
        ),
        (
            BridgeAction::CycleRepeatMode,
            json!({"action": "cycle_repeat_mode"}),
        ),
        (
            BridgeAction::SetAudioTrack { track_id: Some(5) },
            json!({"action": "set_audio_track", "track_id": 5}),
        ),
        (
            BridgeAction::SetAudioTrack { track_id: None },
            json!({"action": "set_audio_track", "track_id": null}),
        ),
        (
            BridgeAction::CycleAudioTrack,
            json!({"action": "cycle_audio_track"}),
        ),
        (
            BridgeAction::SetSubtitleTrack { track_id: Some(6) },
            json!({"action": "set_subtitle_track", "track_id": 6}),
        ),
        (
            BridgeAction::SetSubtitleTrack { track_id: None },
            json!({"action": "set_subtitle_track", "track_id": null}),
        ),
        (
            BridgeAction::CycleSubtitleTrack,
            json!({"action": "cycle_subtitle_track"}),
        ),
        (
            BridgeAction::SetSurface {
                surface_id: Some("surface-9".to_string()),
            },
            json!({"action": "set_surface", "surface_id": "surface-9"}),
        ),
        (
            BridgeAction::SetSurface { surface_id: None },
            json!({"action": "set_surface", "surface_id": null}),
        ),
    ];
    for (action, expected) in cases {
        let value = serde_json::to_value(&action).unwrap();
        assert_eq!(value, expected);
        let parsed: BridgeAction = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, action);
    }

    // Omitting enqueue defaults to false for open_url (additive optional field).
    let parsed: BridgeAction =
        serde_json::from_value(json!({"action": "open_url", "url": "file:///a.mp4"})).unwrap();
    assert_eq!(
        parsed,
        BridgeAction::OpenUrl {
            url: "file:///a.mp4".to_string(),
            enqueue: false,
        }
    );
}

#[test]
fn parsed_host_event_json_feeds_handle_host_event() {
    let backend = AvPlayerBackend::new();
    backend
        .send_command(PlaybackCommand::Load {
            source: MediaSource::Uri("file:///sandbox/clip.mp4".to_string()),
            start_position_secs: None,
        })
        .unwrap();
    backend.drain_ops();
    let event: AvPlayerEvent = serde_json::from_str(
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

#[test]
fn p2_bridge_action_and_event_json_shapes_round_trip() {
    use lumina_backend_ohos::{
        BridgeAction, BridgeEvent, ExternalSubtitleCandidate, SubtitleAlignment, SubtitleFormat,
        SubtitleStyle, SubtitleStylePreset,
    };
    use lumina_core::{AccentColor, AppThemeMode, Language};

    let cases = vec![
        (
            BridgeAction::DiscoverExternalSubtitles {
                media_path: "/data/movie.mp4".to_string(),
            },
            json!({"action": "discover_external_subtitles", "media_path": "/data/movie.mp4"}),
        ),
        (
            BridgeAction::AddExternalSubtitle {
                path: "/data/movie.en.srt".to_string(),
            },
            json!({"action": "add_external_subtitle", "path": "/data/movie.en.srt"}),
        ),
        (
            BridgeAction::SetSubtitleStyle {
                preset: Some(SubtitleStylePreset::HighContrast),
                style: None,
            },
            json!({"action": "set_subtitle_style", "preset": "high_contrast", "style": null}),
        ),
        (
            BridgeAction::SetSubtitleStyle {
                preset: None,
                style: Some(SubtitleStyle {
                    font_family: "Noto Sans CJK SC".to_string(),
                    font_scale_percent: 125.0,
                    text_color_rgb: 0x00FF_FF00,
                    bold: true,
                    alignment: SubtitleAlignment::Bottom,
                    vertical_margin_percent: 10.0,
                    ..SubtitleStyle::default()
                }),
            },
            json!({
                "action": "set_subtitle_style",
                "preset": null,
                "style": {
                    "font_family": "Noto Sans CJK SC",
                    "font_scale_percent": 125.0,
                    "text_color_rgb": 16776960,
                    "background_color_rgb": 0,
                    "background_opacity_percent": 50.0,
                    "outline_color_rgb": 0,
                    "outline_enabled": false,
                    "outline_size": 2.5,
                    "bold": true,
                    "italic": false,
                    "alignment": "bottom",
                    "vertical_margin_percent": 10.0
                }
            }),
        ),
        (
            BridgeAction::SetSubtitleVisibility { visible: false },
            json!({"action": "set_subtitle_visibility", "visible": false}),
        ),
        (
            BridgeAction::SetSubtitleDelay { delay_secs: 0.5 },
            json!({"action": "set_subtitle_delay", "delay_secs": 0.5}),
        ),
        (
            BridgeAction::SetSubtitleCodepage {
                codepage: "utf-8".to_string(),
            },
            json!({"action": "set_subtitle_codepage", "codepage": "utf-8"}),
        ),
        (
            BridgeAction::SetSubtitleAutoLoad { auto_load: false },
            json!({"action": "set_subtitle_auto_load", "auto_load": false}),
        ),
        (
            BridgeAction::ImportM3u {
                path: "/data/list.m3u".to_string(),
                enqueue: true,
                base_dir: Some("/data/music".to_string()),
            },
            json!({
                "action": "import_m3u",
                "path": "/data/list.m3u",
                "enqueue": true,
                "base_dir": "/data/music"
            }),
        ),
        (
            BridgeAction::UpdateAppearance {
                language: Some(Language::ZhCn),
                theme_mode: Some(AppThemeMode::Dark),
                accent_color: Some(AccentColor::Violet),
                hud_opacity: Some(0.5),
                hud_auto_hide_secs: Some(3.0),
            },
            json!({
                "action": "update_appearance",
                "language": "zh_cn",
                "theme_mode": "dark",
                "accent_color": "violet",
                "hud_opacity": 0.5,
                "hud_auto_hide_secs": 3.0
            }),
        ),
        (
            BridgeAction::Shortcut {
                id: "play_pause".to_string(),
            },
            json!({"action": "shortcut", "id": "play_pause"}),
        ),
    ];
    for (action, expected) in cases {
        let value = serde_json::to_value(&action).unwrap();
        assert_eq!(value, expected);
        let parsed: BridgeAction = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, action);
    }

    // Partial update_appearance omits unspecified fields (safe no-op fields).
    let parsed: BridgeAction =
        serde_json::from_value(json!({"action": "update_appearance", "theme_mode": "light"}))
            .unwrap();
    assert_eq!(
        parsed,
        BridgeAction::UpdateAppearance {
            language: None,
            theme_mode: Some(AppThemeMode::Light),
            accent_color: None,
            hud_opacity: None,
            hud_auto_hide_secs: None,
        }
    );

    // Subtitle discovery candidates serialize snake_case format identifiers and
    // are embedded in both the snapshot and the subtitles_discovered event.
    let candidate = ExternalSubtitleCandidate {
        uri: "/data/movie.en.vtt".to_string(),
        display_name: "movie.en.vtt".to_string(),
        language: "en".to_string(),
        format: SubtitleFormat::WebVtt,
        size_bytes: 123,
        match_score: 95,
    };
    assert_eq!(
        serde_json::to_value(&candidate).unwrap(),
        json!({
            "uri": "/data/movie.en.vtt",
            "display_name": "movie.en.vtt",
            "language": "en",
            "format": "web_vtt",
            "size_bytes": 123,
            "match_score": 95
        })
    );
    let discovered = BridgeEvent::SubtitlesDiscovered {
        candidates: vec![candidate],
    };
    assert_eq!(
        serde_json::to_value(&discovered).unwrap()["event"],
        "subtitles_discovered"
    );
    let cue_changed = BridgeEvent::SubtitleCueChanged {
        text: Some("Hello".to_string()),
        start_secs: Some(1.0),
        end_secs: Some(2.0),
    };
    assert_eq!(
        serde_json::to_value(&cue_changed).unwrap(),
        json!({
            "event": "subtitle_cue_changed",
            "text": "Hello",
            "start_secs": 1.0,
            "end_secs": 2.0
        })
    );
    let cleared = BridgeEvent::SubtitleCueChanged {
        text: None,
        start_secs: None,
        end_secs: None,
    };
    assert_eq!(
        serde_json::to_value(&cleared).unwrap(),
        json!({
            "event": "subtitle_cue_changed",
            "text": null,
            "start_secs": null,
            "end_secs": null
        })
    );
}
