#![recursion_limit = "256"]
//! P2 W-A3 system integration contract: background audio, mini player/PiP and
//! system media-session capabilities/aliases/legacy projection plus metadata
//! translation from host `prepared` events into the Rust snapshot.

use lumina_backend_ios::{
    BridgeSnapshot, IosBackend, IosCapabilities, IosEvent, IosEventKind, IosOpKind,
};
use lumina_core::{Config, LibraryDb, MediaSource, PlaybackBackend, PlaybackController};
use lumina_mobile_core::{UiParityFeature, decode_capability_payload};
use serde_json::json;

fn controller(backend: &std::sync::Arc<IosBackend>) -> PlaybackController {
    let backend_trait: std::sync::Arc<dyn PlaybackBackend> = backend.clone();
    PlaybackController::new(
        backend_trait,
        LibraryDb::open_in_memory().unwrap(),
        Config::default(),
    )
}

#[test]
fn system_integration_flags_aliases_and_legacy_projection_agree() {
    let capabilities = IosCapabilities::ios_v1();

    // Legacy host flags are enabled only for the implemented P2 host features.
    assert!(capabilities.supports_background_audio);
    assert!(capabilities.supports_picture_in_picture);
    assert!(capabilities.supports_mini_player);
    assert!(capabilities.supports_media_session);

    // Canonical parity list carries the three new canonical features in order.
    for feature in [
        UiParityFeature::BackgroundAudio,
        UiParityFeature::MiniPlayer,
        UiParityFeature::MediaSession,
    ] {
        assert!(
            capabilities
                .parity_capabilities
                .supports_str(feature.as_str()),
            "missing canonical parity feature {}",
            feature.as_str()
        );
    }
    let expected: Vec<String> = UiParityFeature::ALL
        .into_iter()
        .filter(|feature| lumina_backend_ios::IOS_IMPLEMENTED_PARITY_FEATURES.contains(feature))
        .map(|feature| feature.as_str().to_string())
        .collect();
    assert_eq!(capabilities.parity_capabilities.features, expected);
    assert_eq!(expected.len(), 14);

    // Derived legacy aliases are true only when the canonical conjunction holds.
    assert!(capabilities.p2_capabilities.background_audio_mini_player);
    assert!(capabilities.p2_capabilities.media_session);
    // Unimplemented P3 groups remain absent from canonical parity flags.
    for absent in [
        "audio_equalizer",
        "video_transform",
        "hdr",
        "danmaku",
        "bookmarks",
        "continue_watching",
    ] {
        assert!(!capabilities.parity_capabilities.supports_str(absent));
    }

    // Serialized payload decodes through shared mobile-core and preserves the
    // derived legacy aliases.
    let payload = serde_json::to_string(&capabilities).unwrap();
    let view = decode_capability_payload(&payload).unwrap();
    assert!(view.parity.supports(UiParityFeature::BackgroundAudio));
    assert!(view.parity.supports(UiParityFeature::MiniPlayer));
    assert!(view.parity.supports(UiParityFeature::MediaSession));
    let legacy = view.legacy_p2_platform();
    assert!(legacy.background_audio_mini_player);
    assert!(legacy.media_session);
    assert_eq!(view.parity.features.len(), 14);

    // Legacy JSON without the additive system flags parses conservatively.
    let legacy_caps = json!({
        "api_version": 1,
        "supported_commands": ["load", "play"],
        "hwdec_modes": ["auto-safe", "videotoolbox"],
        "speed_range": {"min": 0.25, "max": 4.0},
        "volume_max_percent": 100,
        "supports_local_playback": true,
        "supports_network": true,
        "supports_direct_url": true,
        "supports_custom_headers": false,
        "supports_fd": false,
        "supports_surface": true,
        "supports_background_audio": false,
        "supports_picture_in_picture": false,
        "supports_track_select": true,
        "supports_external_subtitle": true,
        "supports_ass_styling": false,
        "supports_dual_subtitles": false,
        "supports_subtitle_delay": false,
        "supports_subtitle_style": true,
        "supports_chapters": false,
        "supports_ab_loop": true,
        "supports_screenshot": false,
        "supports_frame_step": false,
        "supports_video_transform": false,
        "supports_video_adjustments": false,
        "supports_video_crop": false,
        "supports_deinterlace": false,
        "supports_tone_mapping_modes": false,
        "supports_deband": false,
        "supports_interpolation": false,
        "supports_glsl_shaders": false,
        "supports_audio_delay": false,
        "supports_audio_eq": false,
        "supports_audio_normalization": false,
        "supports_replaygain": false,
        "supports_gapless": false,
        "supports_channel_mix": false,
        "supports_visualizer": false,
        "supports_audio_devices": false,
        "supports_network_config": false,
        "supports_ytdl": false,
        "supports_ffmpeg": false,
        "supports_embedded_subtitle_extraction": false,
        "supports_stats": false,
        "supports_hwdec_control": false,
        "playbackCapabilities": {
            "features": ["local_path_source", "network_uri_source"],
            "hwdec": {"modes": ["auto-safe", "videotoolbox"]},
            "volume_min": 0.0,
            "volume_max": 100.0,
            "speed_range": {"min": 0.25, "max": 4.0},
            "revision": 0
        }
    });
    let parsed: IosCapabilities = serde_json::from_value(legacy_caps).unwrap();
    assert!(!parsed.supports_background_audio);
    assert!(!parsed.supports_picture_in_picture);
    assert!(!parsed.supports_mini_player);
    assert!(!parsed.supports_media_session);
    assert!(!parsed.p2_capabilities.background_audio_mini_player);
    assert!(!parsed.p2_capabilities.media_session);
    assert!(parsed.parity_capabilities.features.is_empty());
}

#[test]
fn prepared_metadata_project_title_artist_album_and_video_flag_to_snapshot() {
    let backend = std::sync::Arc::new(IosBackend::new());
    let mut player = controller(&backend);
    let source = MediaSource::LocalPath("/sandbox/movie.mp4".into());
    backend
        .send_command(lumina_core::PlaybackCommand::Load {
            source: source.clone(),
            start_position_secs: None,
        })
        .unwrap();
    let ops = backend.drain_ops();
    let load = ops
        .iter()
        .find(|op| matches!(op.op, IosOpKind::Load { .. }))
        .expect("load op");
    for event in backend.handle_host_event(IosEvent::new(
        load.generation,
        None,
        IosEventKind::Prepared {
            duration_secs: 60.0,
            width: Some(640),
            height: Some(360),
            has_video: true,
            has_audio: true,
            title: Some("Embedded Title".to_string()),
            artist: Some("  Artist Name  ".to_string()),
            album: Some("Album Name".to_string()),
        },
    )) {
        let _ = player.handle_backend_event(event);
    }
    let snapshot =
        BridgeSnapshot::project(player.snapshot(), player.playlist(), backend.viewport());
    assert_eq!(snapshot.title, "Embedded Title");
    assert_eq!(snapshot.artist.as_deref(), Some("Artist Name"));
    assert_eq!(snapshot.album.as_deref(), Some("Album Name"));
    assert!(snapshot.has_video);

    // Empty metadata fields are sanitized to None and omitted from wire JSON.
    let wire = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(wire["has_video"], true);
    assert_eq!(wire["artist"], "Artist Name");
    assert_eq!(wire["album"], "Album Name");

    let backend2 = std::sync::Arc::new(IosBackend::new());
    let mut player2 = controller(&backend2);
    backend2
        .send_command(lumina_core::PlaybackCommand::Load {
            source,
            start_position_secs: None,
        })
        .unwrap();
    let ops = backend2.drain_ops();
    let load = &ops[0];
    for event in backend2.handle_host_event(IosEvent::new(
        load.generation,
        None,
        IosEventKind::Prepared {
            duration_secs: 10.0,
            width: None,
            height: None,
            has_video: false,
            has_audio: true,
            title: None,
            artist: Some("   ".to_string()),
            album: None,
        },
    )) {
        let _ = player2.handle_backend_event(event);
    }
    let snapshot2 =
        BridgeSnapshot::project(player2.snapshot(), player2.playlist(), backend2.viewport());
    assert_eq!(snapshot2.artist, None);
    assert_eq!(snapshot2.album, None);
    assert!(!snapshot2.has_video);
    let wire2 = serde_json::to_value(&snapshot2).unwrap();
    assert!(wire2.get("artist").is_none());
    assert!(wire2.get("album").is_none());
    assert!(wire2.get("has_video").is_none());
}
