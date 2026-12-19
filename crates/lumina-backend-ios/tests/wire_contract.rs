use std::path::PathBuf;

use lumina_backend_ios::{
    BridgeAction, BridgeEvent, BridgeEventsResponse, BridgeSnapshot, CommandKind, IOS_API_VERSION,
    IOS_VOLUME_MAX_PERCENT, IosBackend, IosCapabilities, IosEvent, IosEventKind, IosOp, IosOpKind,
    IosState, ViewportSize, execute_action, parse_bridge_action, parse_ios_event,
};
use lumina_core::{
    ChapterInfo, Config, EofReason, HwDecMode, LibraryDb, MediaMetadata, MediaSource, MediaStats,
    PlaybackBackend, PlaybackCommand, PlaybackController, PlaybackEvent, PlaybackStatus,
    ScreenshotMode, TrackInfo, TrackType, VideoAdjustments, VideoRotation, VideoTransform,
};
use serde_json::{Value, json};

#[test]
fn media_source_json_shapes_and_round_trips() {
    let cases = [
        (
            MediaSource::LocalPath(PathBuf::from("/sandbox/movie.mp4")),
            json!({"local_path": "/sandbox/movie.mp4"}),
        ),
        (
            MediaSource::Uri("https://example.com/stream.m3u8".to_string()),
            json!({"uri": "https://example.com/stream.m3u8"}),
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
fn ios_op_json_shapes_and_round_trips() {
    let cases = vec![
        (
            IosOp {
                seq: 1,
                generation: 2,
                op: IosOpKind::Load {
                    source: MediaSource::Uri("file:///sandbox/a.mp4".to_string()),
                    start_position_secs: Some(4.5),
                },
            },
            json!({
                "seq": 1,
                "generation": 2,
                "op": "load",
                "source": {"uri": "file:///sandbox/a.mp4"},
                "start_position_secs": 4.5
            }),
        ),
        (
            IosOp {
                seq: 2,
                generation: 2,
                op: IosOpKind::Play,
            },
            json!({"seq": 2, "generation": 2, "op": "play"}),
        ),
        (
            IosOp {
                seq: 3,
                generation: 2,
                op: IosOpKind::Pause,
            },
            json!({"seq": 3, "generation": 2, "op": "pause"}),
        ),
        (
            IosOp {
                seq: 4,
                generation: 2,
                op: IosOpKind::Stop,
            },
            json!({"seq": 4, "generation": 2, "op": "stop"}),
        ),
        (
            IosOp {
                seq: 5,
                generation: 2,
                op: IosOpKind::Release,
            },
            json!({"seq": 5, "generation": 2, "op": "release"}),
        ),
        (
            IosOp {
                seq: 6,
                generation: 2,
                op: IosOpKind::Seek {
                    position_secs: 12.5,
                },
            },
            json!({"seq": 6, "generation": 2, "op": "seek", "position_secs": 12.5}),
        ),
        (
            IosOp {
                seq: 7,
                generation: 2,
                op: IosOpKind::SetVolume {
                    volume_percent: 75.0,
                },
            },
            json!({"seq": 7, "generation": 2, "op": "set_volume", "volume_percent": 75.0}),
        ),
        (
            IosOp {
                seq: 8,
                generation: 2,
                op: IosOpKind::SetMute { muted: true },
            },
            json!({"seq": 8, "generation": 2, "op": "set_mute", "muted": true}),
        ),
        (
            IosOp {
                seq: 9,
                generation: 2,
                op: IosOpKind::SetSpeed { speed: 1.25 },
            },
            json!({"seq": 9, "generation": 2, "op": "set_speed", "speed": 1.25}),
        ),
        (
            IosOp {
                seq: 10,
                generation: 2,
                op: IosOpKind::SetViewport {
                    width: 1179,
                    height: 2556,
                },
            },
            json!({
                "seq": 10,
                "generation": 2,
                "op": "set_viewport",
                "width": 1179,
                "height": 2556
            }),
        ),
        (
            IosOp {
                seq: 101,
                generation: 2,
                op: IosOpKind::SetAudioTrack { track_id: Some(2) },
            },
            json!({
                "seq": 101,
                "generation": 2,
                "op": "set_audio_track",
                "track_id": 2
            }),
        ),
        (
            IosOp {
                seq: 102,
                generation: 2,
                op: IosOpKind::SetSubtitleTrack { track_id: None },
            },
            json!({
                "seq": 102,
                "generation": 2,
                "op": "set_subtitle_track",
                "track_id": null
            }),
        ),
        (
            IosOp {
                seq: 11,
                generation: 2,
                op: IosOpKind::SetAbLoop {
                    a: Some(1.0),
                    b: None,
                },
            },
            json!({
                "seq": 11,
                "generation": 2,
                "op": "set_ab_loop",
                "a": 1.0,
                "b": null
            }),
        ),
        (
            IosOp {
                seq: 12,
                generation: 2,
                op: IosOpKind::SeekChapter { index: 3 },
            },
            json!({"seq": 12, "generation": 2, "op": "seek_chapter", "index": 3}),
        ),
        (
            IosOp {
                seq: 13,
                generation: 2,
                op: IosOpKind::TakeScreenshot {
                    path: PathBuf::from("/sandbox/shot.png"),
                    mode: ScreenshotMode::Video,
                },
            },
            json!({
                "seq": 13,
                "generation": 2,
                "op": "take_screenshot",
                "path": "/sandbox/shot.png",
                "mode": "video"
            }),
        ),
        (
            IosOp {
                seq: 14,
                generation: 2,
                op: IosOpKind::AddExternalSubtitle {
                    path: PathBuf::from("/sandbox/subs.srt"),
                },
            },
            json!({
                "seq": 14,
                "generation": 2,
                "op": "add_external_subtitle",
                "path": "/sandbox/subs.srt"
            }),
        ),
        (
            IosOp {
                seq: 15,
                generation: 2,
                op: IosOpKind::SetVideoTransform {
                    transform: VideoTransform {
                        rotation: VideoRotation::Deg90,
                        ..VideoTransform::default()
                    },
                },
            },
            json!({
                "seq": 15,
                "generation": 2,
                "op": "set_video_transform",
                "transform": {
                    "rotation": "deg90",
                    "flip_h": false,
                    "flip_v": false,
                    "aspect": "auto",
                    "zoom": 0.0,
                    "pan_x": 0.0,
                    "pan_y": 0.0
                }
            }),
        ),
        (
            IosOp {
                seq: 16,
                generation: 2,
                op: IosOpKind::SetVideoAdjustments {
                    adjustments: VideoAdjustments {
                        brightness: 10.0,
                        ..VideoAdjustments::default()
                    },
                },
            },
            json!({
                "seq": 16,
                "generation": 2,
                "op": "set_video_adjustments",
                "adjustments": {
                    "brightness": 10.0,
                    "contrast": 0.0,
                    "saturation": 0.0,
                    "gamma": 0.0,
                    "hue": 0.0
                }
            }),
        ),
    ];
    for (op, expected) in cases {
        let value = serde_json::to_value(&op).unwrap();
        assert_eq!(value, expected);
        let parsed: IosOp = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, op);
    }
}

#[test]
fn ios_event_json_shapes_and_round_trips() {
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
            IosEvent::new(
                3,
                None,
                IosEventKind::Prepared {
                    duration_secs: 123.5,
                    width: Some(1920),
                    height: Some(1080),
                    has_video: true,
                    has_audio: true,
                    title: Some("Title".to_string()),
                    artist: Some("Artist".to_string()),
                    album: Some("Album".to_string()),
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
                "title": "Title",
                "artist": "Artist",
                "album": "Album"
            }),
        ),
        (
            IosEvent::new(
                3,
                None,
                IosEventKind::State {
                    state: IosState::Playing,
                },
            ),
            json!({"generation": 3, "type": "state", "state": "playing"}),
        ),
        (
            IosEvent::new(
                3,
                None,
                IosEventKind::Position {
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
            IosEvent::new(
                3,
                None,
                IosEventKind::Buffering {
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
            IosEvent::new(3, None, IosEventKind::Completed),
            json!({"generation": 3, "type": "completed"}),
        ),
        (
            IosEvent::new(
                3,
                None,
                IosEventKind::Error {
                    message: "decode failed".to_string(),
                    code: Some("AVErrorMediaServicesWereReset".to_string()),
                },
            ),
            json!({
                "generation": 3,
                "type": "error",
                "message": "decode failed",
                "code": "AVErrorMediaServicesWereReset"
            }),
        ),
        (
            IosEvent::new(
                3,
                None,
                IosEventKind::Warning {
                    message: "slow".to_string(),
                },
            ),
            json!({"generation": 3, "type": "warning", "message": "slow"}),
        ),
        (
            IosEvent::new(
                3,
                None,
                IosEventKind::Tracks {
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
            IosEvent::new(
                3,
                None,
                IosEventKind::Chapters {
                    chapters: vec![ChapterInfo {
                        index: 0,
                        title: "Intro".to_string(),
                        start_secs: 0.0,
                    }],
                },
            ),
            json!({
                "generation": 3,
                "type": "chapters",
                "chapters": [{"index": 0, "title": "Intro", "start_secs": 0.0}]
            }),
        ),
        (
            IosEvent::new(3, None, IosEventKind::CurrentChapter { index: Some(1) }),
            json!({"generation": 3, "type": "current_chapter", "index": 1}),
        ),
        (
            IosEvent::new(
                3,
                None,
                IosEventKind::ScreenshotSaved {
                    path: PathBuf::from("/sandbox/shot.png"),
                },
            ),
            json!({
                "generation": 3,
                "type": "screenshot_saved",
                "path": "/sandbox/shot.png"
            }),
        ),
        (
            IosEvent::new(
                3,
                None,
                IosEventKind::ScreenshotFailed {
                    message: "no video frame".to_string(),
                },
            ),
            json!({
                "generation": 3,
                "type": "screenshot_failed",
                "message": "no video frame"
            }),
        ),
        (
            IosEvent::new(
                3,
                Some(9),
                IosEventKind::CommandResult {
                    ok: false,
                    error: Some("seek failed".to_string()),
                },
            ),
            json!({
                "generation": 3,
                "seq": 9,
                "type": "command_result",
                "ok": false,
                "error": "seek failed"
            }),
        ),
    ];
    for (event, expected) in cases {
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value, expected);
        let parsed: IosEvent = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, event);
    }
}

#[test]
fn capabilities_json_matrix_matches_ios_avfoundation_scope() {
    let capabilities = IosBackend::capabilities();
    assert_eq!(capabilities.api_version, IOS_API_VERSION);
    assert_eq!(capabilities.volume_max_percent, IOS_VOLUME_MAX_PERCENT);
    assert_eq!(capabilities.volume_max_percent, 100);
    assert_eq!(capabilities.speed_range.min, 0.25);
    assert_eq!(capabilities.speed_range.max, 4.0);
    assert_eq!(
        capabilities.hwdec_modes,
        vec!["auto-safe".to_string(), "videotoolbox".to_string()]
    );

    let supported = &capabilities.supported_commands;
    for kind in [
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
        CommandKind::SetHwDecMode,
        CommandKind::SetAbLoop,
        CommandKind::AddExternalSubtitle,
        CommandKind::UpdateSubtitleStyle,
    ] {
        assert!(supported.contains(&kind), "missing command kind {kind:?}");
    }
    for unsupported in [
        CommandKind::SeekChapter,
        CommandKind::TakeScreenshot,
        CommandKind::SetVideoTransform,
        CommandKind::SetVideoAdjustments,
    ] {
        assert!(
            !supported.contains(&unsupported),
            "command kind {unsupported:?} must not be advertised"
        );
    }

    assert!(capabilities.supports_local_playback);
    assert!(capabilities.supports_network);
    assert!(capabilities.supports_direct_url);
    assert!(!capabilities.supports_custom_headers);
    assert!(!capabilities.supports_fd);
    assert!(capabilities.supports_surface);
    assert!(capabilities.supports_background_audio);
    assert!(capabilities.supports_picture_in_picture);
    assert!(capabilities.supports_mini_player);
    assert!(capabilities.supports_media_session);
    assert!(capabilities.supports_track_select);
    assert!(capabilities.supports_external_subtitle);
    assert!(!capabilities.supports_ass_styling);
    assert!(!capabilities.supports_dual_subtitles);
    assert!(!capabilities.supports_subtitle_delay);
    assert!(capabilities.supports_subtitle_style);
    assert!(capabilities.supports_themes);
    assert!(capabilities.supports_locale);
    assert!(capabilities.supports_shortcuts);
    assert!(!capabilities.supports_chapters);
    assert!(capabilities.supports_ab_loop);
    assert!(!capabilities.supports_screenshot);
    assert!(!capabilities.supports_frame_step);
    assert!(!capabilities.supports_video_transform);
    assert!(!capabilities.supports_video_adjustments);
    assert!(!capabilities.supports_video_crop);
    assert!(!capabilities.supports_deinterlace);
    assert!(!capabilities.supports_tone_mapping_modes);
    assert!(!capabilities.supports_deband);
    assert!(!capabilities.supports_interpolation);
    assert!(!capabilities.supports_glsl_shaders);
    assert!(!capabilities.supports_audio_delay);
    assert!(!capabilities.supports_audio_eq);
    assert!(!capabilities.supports_audio_normalization);
    assert!(!capabilities.supports_replaygain);
    assert!(!capabilities.supports_gapless);
    assert!(!capabilities.supports_channel_mix);
    assert!(!capabilities.supports_visualizer);
    assert!(!capabilities.supports_audio_devices);
    assert!(!capabilities.supports_network_config);
    assert!(!capabilities.supports_ytdl);
    assert!(!capabilities.supports_ffmpeg);
    assert!(!capabilities.supports_embedded_subtitle_extraction);
    assert!(!capabilities.supports_stats);
    assert!(!capabilities.supports_hwdec_control);

    let value = serde_json::to_value(&capabilities).unwrap();
    assert_eq!(value["api_version"], 1);
    assert_eq!(value["volume_max_percent"], 100);
    assert_eq!(value["supports_ass_styling"], false);
    assert_eq!(value["supports_external_subtitle"], true);
    assert_eq!(value["supports_subtitle_delay"], false);
    assert_eq!(value["supports_subtitle_style"], true);
    assert_eq!(value["supports_themes"], true);
    assert_eq!(value["supports_locale"], true);
    assert_eq!(value["supports_shortcuts"], true);
    assert_eq!(value["supports_chapters"], false);
    assert_eq!(value["supports_ab_loop"], true);
    assert_eq!(value["supports_screenshot"], false);
    assert_eq!(value["supports_video_transform"], false);
    assert_eq!(value["supports_video_adjustments"], false);
    assert_eq!(value["supports_stats"], false);
    assert_eq!(value["supports_background_audio"], true);
    assert_eq!(value["supports_picture_in_picture"], true);
    assert_eq!(value["supports_mini_player"], true);
    assert_eq!(value["supports_media_session"], true);
    assert_eq!(value["hwdec_modes"], json!(["auto-safe", "videotoolbox"]));
    assert_eq!(value["speed_range"], json!({"min": 0.25, "max": 4.0}));
    assert_eq!(value["supports_track_select"], true);

    // Generic core capabilities are exposed alongside the legacy flags and
    // match the platform feature matrix.
    let generic = &value["playbackCapabilities"];
    assert_eq!(generic["volume_min"], 0.0);
    assert_eq!(generic["volume_max"], 100.0);
    assert_eq!(generic["speed_range"], json!({"min": 0.25, "max": 4.0}));
    assert_eq!(generic["revision"], 0);
    assert_eq!(
        generic["hwdec"]["modes"],
        json!(["auto-safe", "videotoolbox"])
    );
    let features = generic["features"].as_array().unwrap();
    assert_eq!(
        features,
        &vec![
            json!("network_uri_source"),
            json!("local_path_source"),
            json!("audio_track_selection"),
            json!("subtitle_track_selection"),
            json!("external_subtitles"),
            json!("subtitle_style"),
            json!("ab_loop"),
        ]
    );
    for absent in [
        "file_descriptor_source",
        "volume_boost",
        "secondary_subtitle",
        "subtitle_delay",
        "chapters",
        "screenshot",
        "frame_step",
        "video_transform",
        "video_crop",
        "video_adjustments",
        "deinterlace",
        "tone_mapping",
        "deband",
        "interpolation",
        "glsl_shaders",
        "audio_delay",
        "audio_equalizer",
        "audio_devices",
        "audio_normalization",
        "replay_gain",
        "gapless_audio",
        "audio_channel_mix",
        "crossfade_gain",
        "visualizer",
        "network_config",
        "stats",
    ] {
        assert!(
            !features.iter().any(|feature| feature == absent),
            "unsupported generic feature {absent} must be absent"
        );
    }
    assert_eq!(
        capabilities.playback_capabilities,
        capabilities.shared_playback_capabilities()
    );

    // Additive mobile-core wire objects: uiCapabilities snapshot, canonical
    // 35-filter parityCapabilities list, derived p2Capabilities aliases and
    // fixed exemption deny flags.
    let ui = &value["uiCapabilities"];
    assert_eq!(ui["features"].as_array().unwrap(), features);
    assert_eq!(ui["unknown_features"], json!([]));
    assert_eq!(ui["hwdec_modes"], json!(["auto-safe", "videotoolbox"]));
    assert_eq!(ui["volume_min"], 0.0);
    assert_eq!(ui["volume_max"], 100.0);
    assert_eq!(ui["speed_min"], 0.25);
    assert_eq!(ui["speed_max"], 4.0);
    assert_eq!(ui["revision"], 0);

    let parity = &value["parityCapabilities"];
    assert_eq!(
        parity["features"],
        json!([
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
            "shortcuts",
            "background_audio",
            "mini_player",
            "media_session"
        ])
    );
    let parity_list = parity["features"].as_array().unwrap();
    assert!(parity_list.iter().all(|item| {
        lumina_backend_ios::all_parity_feature_ids().contains(&item.as_str().unwrap())
    }));
    assert!(!parity_list.iter().any(|item| {
        let id = item.as_str().unwrap();
        id.contains("glsl") || id.contains("ytdlp") || id.contains("ffmpeg")
    }));

    assert_eq!(
        value["p2Capabilities"],
        json!({
            "media_library": true,
            "history_playlists_favorites_search": true,
            "themes_locale": true,
            "background_audio_mini_player": true,
            "media_session": true,
            "keyboard_pointer_shortcuts": true
        })
    );

    let exemptions = value["exemptions"].as_object().unwrap();
    let mut exemption_keys: Vec<&str> = exemptions.keys().map(String::as_str).collect();
    exemption_keys.sort_unstable();
    assert_eq!(
        exemption_keys,
        vec![
            "ffmpeg_cli_dependent_features",
            "glsl_shaders_mpv_filters",
            "ytdlp_stream_resolution"
        ]
    );
    for (key, exemption) in exemptions {
        assert_eq!(exemption["supported"], false, "{key}");
        assert!(
            exemption["reason"]
                .as_str()
                .is_some_and(|reason| !reason.is_empty()),
            "{key}"
        );
        assert!(
            exemption["reason_key"]
                .as_str()
                .is_some_and(|reason| reason.starts_with("mobile.exempt.")),
            "{key}"
        );
    }

    // The serialized capabilities payload decodes through the shared
    // lumina-mobile-core parser and agrees on the implemented P2 flags.
    let payload = serde_json::to_string(&capabilities).unwrap();
    let view = lumina_mobile_core::decode_capability_payload(&payload).unwrap();
    for feature in [
        lumina_mobile_core::UiParityFeature::SubtitleDiscovery,
        lumina_mobile_core::UiParityFeature::SubtitleBasicStyling,
        lumina_mobile_core::UiParityFeature::LibraryScan,
        lumina_mobile_core::UiParityFeature::LibraryResume,
        lumina_mobile_core::UiParityFeature::History,
        lumina_mobile_core::UiParityFeature::Playlists,
        lumina_mobile_core::UiParityFeature::Favorites,
        lumina_mobile_core::UiParityFeature::Search,
        lumina_mobile_core::UiParityFeature::Themes,
        lumina_mobile_core::UiParityFeature::Locale,
        lumina_mobile_core::UiParityFeature::Shortcuts,
        lumina_mobile_core::UiParityFeature::BackgroundAudio,
        lumina_mobile_core::UiParityFeature::MiniPlayer,
        lumina_mobile_core::UiParityFeature::MediaSession,
    ] {
        assert!(view.parity.supports(feature), "missing {feature}");
    }
    assert_eq!(view.parity.features.len(), 14);
    assert!(view.parity.supports_feature_str("subtitle_discovery"));
    for exempt in lumina_mobile_core::UiExemptFeature::ALL {
        assert!(!view.exemption_supported(exempt));
    }
    assert!(
        view.core
            .features
            .contains(&lumina_mobile_core::UiFeature::ExternalSubtitles)
    );
    assert!(
        view.core
            .features
            .contains(&lumina_mobile_core::UiFeature::SubtitleStyle)
    );
    let legacy_p2 = view.legacy_p2_platform();
    assert!(legacy_p2.themes_locale);
    assert!(legacy_p2.keyboard_pointer_shortcuts);
    assert!(legacy_p2.media_library);
    assert!(legacy_p2.history_playlists_favorites_search);
    assert!(legacy_p2.background_audio_mini_player);
    assert!(legacy_p2.media_session);

    let parsed: IosCapabilities = serde_json::from_value(value).unwrap();
    assert_eq!(parsed, capabilities);
}

#[test]
fn core_dtos_used_by_the_ios_contract_round_trip() {
    let command_cases: Vec<(PlaybackCommand, Value)> = vec![
        (PlaybackCommand::Play, json!("Play")),
        (PlaybackCommand::SetVolume(80.0), json!({"SetVolume": 80.0})),
        (
            PlaybackCommand::Load {
                source: MediaSource::LocalPath(PathBuf::from("/sandbox/a.mp4")),
                start_position_secs: Some(5.0),
            },
            json!({
                "Load": {
                    "source": {"local_path": "/sandbox/a.mp4"},
                    "start_position_secs": 5.0
                }
            }),
        ),
        (
            PlaybackCommand::SetHwDecMode(HwDecMode::VideoToolbox),
            json!({"SetHwDecMode": "videotoolbox"}),
        ),
        (
            PlaybackCommand::ResizeViewport {
                width: 1280,
                height: 720,
            },
            json!({"ResizeViewport": {"width": 1280, "height": 720}}),
        ),
    ];
    for (command, expected) in command_cases {
        let value = serde_json::to_value(&command).unwrap();
        assert_eq!(value, expected);
        let parsed: PlaybackCommand = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, command);
    }

    let event_cases = [
        (
            PlaybackEvent::StateChanged(PlaybackStatus::Playing),
            json!({"StateChanged": "playing"}),
        ),
        (
            PlaybackEvent::LoadStarted {
                source: MediaSource::Uri("file:///sandbox/a.mp4".to_string()),
            },
            json!({"LoadStarted": {"source": {"uri": "file:///sandbox/a.mp4"}}}),
        ),
        (PlaybackEvent::StopApplied, json!("StopApplied")),
        (
            PlaybackEvent::EndOfFile {
                reason: EofReason::Eof,
            },
            json!({"EndOfFile": {"reason": "eof"}}),
        ),
        (
            PlaybackEvent::Warning("ios: degraded".to_string()),
            json!({"Warning": "ios: degraded"}),
        ),
    ];
    for (event, expected) in event_cases {
        let value = serde_json::to_value(&event).unwrap();
        assert_eq!(value, expected);
        let parsed: PlaybackEvent = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, event);
    }

    let metadata = MediaMetadata {
        title: "Clip".to_string(),
        duration_secs: 42.0,
        has_video: true,
        has_audio: true,
        ..MediaMetadata::default()
    };
    for event in [
        PlaybackEvent::MediaLoaded(metadata),
        PlaybackEvent::PositionChanged {
            position: 1.0,
            duration: 2.0,
        },
        PlaybackEvent::ChaptersUpdated(vec![ChapterInfo {
            index: 0,
            title: "Intro".to_string(),
            start_secs: 0.0,
        }]),
        PlaybackEvent::CurrentChapterChanged(Some(0)),
        PlaybackEvent::ScreenshotSaved(PathBuf::from("/sandbox/shot.png")),
        PlaybackEvent::ScreenshotFailed("ios: failed".to_string()),
        PlaybackEvent::StatsUpdated(MediaStats::default()),
    ] {
        let value = serde_json::to_value(&event).unwrap();
        let parsed: PlaybackEvent = serde_json::from_value(value).unwrap();
        assert_eq!(parsed, event);
    }
}

#[test]
fn bridge_action_and_snapshot_json_contract() {
    let cases = [
        (
            r#"{"action":"open_source","source":{"local_path":"/sandbox/a.mp4"}}"#,
            BridgeAction::OpenSource {
                source: MediaSource::LocalPath(PathBuf::from("/sandbox/a.mp4")),
            },
        ),
        (r#"{"action":"play"}"#, BridgeAction::Play),
        (
            r#"{"action":"seek_absolute","seconds":12.5}"#,
            BridgeAction::SeekAbsolute { seconds: 12.5 },
        ),
        (
            r#"{"action":"set_volume","volume":80.0}"#,
            BridgeAction::SetVolume { volume: 80.0 },
        ),
        (
            r#"{"action":"set_ab_loop","a":1.0,"b":null}"#,
            BridgeAction::SetAbLoop {
                a: Some(1.0),
                b: None,
            },
        ),
        (
            r#"{"action":"query_library"}"#,
            BridgeAction::QueryLibrary {
                kind: None,
                query: String::new(),
                sort_by: lumina_core::LibrarySortBy::TitleAsc,
                watched: lumina_backend_ios::LibraryWatchedFilter::All,
                tag: None,
                offset: 0,
                limit: 100,
            },
        ),
        (
            r#"{"action":"scan_library"}"#,
            BridgeAction::ScanLibrary {
                folder_id: None,
                refresh_metadata: false,
            },
        ),
        (
            r#"{"action":"global_search","query":"clip"}"#,
            BridgeAction::GlobalSearch {
                query: "clip".to_string(),
            },
        ),
        (
            r#"{"action":"list_history"}"#,
            BridgeAction::ListHistory { limit: 200 },
        ),
        (
            r#"{"action":"save_queue_as_playlist","name":"Mix"}"#,
            BridgeAction::SaveQueueAsPlaylist {
                name: "Mix".to_string(),
                overwrite: false,
            },
        ),
        (
            r#"{"action":"export_queue_m3u","path":"/sandbox/q.m3u"}"#,
            BridgeAction::ExportQueueM3u {
                path: PathBuf::from("/sandbox/q.m3u"),
                playlist_id: None,
            },
        ),
        (
            r#"{"action":"sort_queue","sort_by":"duration_desc"}"#,
            BridgeAction::SortQueue {
                sort_by: lumina_core::QueueSortBy::DurationDesc,
            },
        ),
        (
            r#"{"action":"toggle_favorite","uri":"https://example.invalid/a","title":"A","media_kind":"audio"}"#,
            BridgeAction::ToggleFavorite {
                uri: "https://example.invalid/a".to_string(),
                title: "A".to_string(),
                media_kind: Some(lumina_core::MediaKind::Audio),
            },
        ),
        (
            r#"{"action":"query_smart_playlist","kind":"most_played"}"#,
            BridgeAction::QuerySmartPlaylist {
                kind: lumina_backend_ios::SmartPlaylistKindDto::MostPlayed,
            },
        ),
    ];
    for (input, expected) in cases {
        assert_eq!(parse_bridge_action(input).unwrap(), expected);
    }
    let invalid_json = parse_bridge_action("{not json").unwrap_err();
    assert!(invalid_json.starts_with("invalid_json:"), "{invalid_json}");
    let invalid_action = parse_bridge_action(r#"{"action":"nope"}"#).unwrap_err();
    assert!(
        invalid_action.starts_with("invalid_action:"),
        "{invalid_action}"
    );
    let missing_field = parse_bridge_action(r#"{"action":"seek_absolute"}"#).unwrap_err();
    assert!(
        missing_field.starts_with("invalid_action:"),
        "{missing_field}"
    );

    let event = parse_ios_event(r#"{"generation":1,"type":"completed"}"#).unwrap();
    assert_eq!(event, IosEvent::new(1, None, IosEventKind::Completed));
    let bad_event = parse_ios_event("[]").unwrap_err();
    assert!(bad_event.starts_with("invalid_json:"), "{bad_event}");
    let bad_event = parse_ios_event(r#"{"generation":1,"type":"unknown"}"#).unwrap_err();
    assert!(bad_event.starts_with("invalid_json:"), "{bad_event}");

    let shaped = [
        (BridgeEvent::StateChanged, json!({"event": "state_changed"})),
        (BridgeEvent::SleepQuit, json!({"event": "sleep_quit"})),
        (
            BridgeEvent::Osd {
                kind: "volume".to_string(),
                text: "Volume 80%".to_string(),
                i18n_key: None,
                i18n_args: Vec::new(),
            },
            json!({"event": "osd", "kind": "volume", "text": "Volume 80%"}),
        ),
    ];
    for (event, expected) in shaped {
        assert_eq!(serde_json::to_value(&event).unwrap(), expected);
        let parsed: BridgeEvent = serde_json::from_value(expected).unwrap();
        assert_eq!(parsed, event);
    }

    // Snapshot projection JSON shape (projection behavior is tested in
    // tests/bridge_contract.rs; this pins the wire field names).
    let backend = std::sync::Arc::new(IosBackend::new());
    let backend_trait: std::sync::Arc<dyn PlaybackBackend> = backend.clone();
    let mut controller = PlaybackController::new(
        backend_trait,
        LibraryDb::open_in_memory().unwrap(),
        Config::default(),
    );
    let _ = execute_action(&mut controller, BridgeAction::Play);
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    let value = serde_json::to_value(&snapshot).unwrap();
    assert!(value.get("status").is_some());
    assert!(value.get("playlist").is_some());
    assert_eq!(value["viewport"], json!({"width": 1280, "height": 720}));
    let viewport: ViewportSize = serde_json::from_value(value["viewport"].clone()).unwrap();
    assert_eq!(viewport, ViewportSize::default());

    // Legacy snapshot JSON omits additive P2 fields and still decodes.
    let legacy_snapshot: BridgeSnapshot = serde_json::from_value(value).unwrap();
    assert!(legacy_snapshot.library_folders.is_empty());
    assert!(legacy_snapshot.recent_in_progress.is_empty());
    assert!(!legacy_snapshot.is_favorite);

    // Additive response payloads are omitted when absent and serialize when present.
    let empty_response = serde_json::to_value(BridgeEventsResponse::new(Vec::new())).unwrap();
    assert_eq!(empty_response, json!({"events": []}));
    let response = BridgeEventsResponse {
        events: vec![BridgeEvent::LibraryChanged],
        library_page: Some(lumina_backend_ios::LibraryPageDto {
            total: 1,
            ..Default::default()
        }),
        ..Default::default()
    };
    let serialized = serde_json::to_value(&response).unwrap();
    assert_eq!(serialized["library_page"]["total"], 1);
    assert!(serialized.get("search").is_none());
    let decoded: BridgeEventsResponse = serde_json::from_value(serialized).unwrap();
    assert_eq!(decoded, response);
}
