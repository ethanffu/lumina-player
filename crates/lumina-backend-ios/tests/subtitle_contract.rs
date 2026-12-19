use std::path::PathBuf;
use std::sync::Arc;

use lumina_backend_ios::{
    ActiveSubtitleCueDto, AppearanceSnapshotDto, BridgeAction, BridgeEvent, BridgeSnapshot,
    IosBackend, IosEvent, IosEventKind, IosOpKind, SubtitleAlignmentDto,
    SubtitleDiscoveryResultDto, SubtitleOverlayError, SubtitleStyleDto, execute_action,
    execute_host_action, parse_bridge_action,
};
use lumina_core::{
    Config, Language, LibraryDb, MediaSource, PlaybackBackend, PlaybackController, SubtitleConfig,
};
use serde_json::json;

fn controller_with_path(backend: &Arc<IosBackend>, path: Option<PathBuf>) -> PlaybackController {
    let backend_trait: Arc<dyn PlaybackBackend> = backend.clone();
    let controller = PlaybackController::new(
        backend_trait,
        LibraryDb::open_in_memory().unwrap(),
        Config::default(),
    );
    match path {
        Some(path) => controller.with_config_path(path),
        None => controller,
    }
}

#[test]
fn subtitle_discovery_matches_sidecars_extra_paths_and_mobile_dto_shape() {
    let temp = tempfile::tempdir().unwrap();
    let media_path = temp.path().join("movie.mp4");
    std::fs::write(&media_path, b"video").unwrap();
    std::fs::write(
        temp.path().join("movie.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nHello\n",
    )
    .unwrap();
    std::fs::write(
        temp.path().join("movie.en.srt"),
        "1\n00:00:01,000 --> 00:00:02,000\nHello EN\n",
    )
    .unwrap();
    std::fs::write(
        temp.path().join("movie.zh.ass"),
        "[Script Info]\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:02.50,Default,,0,0,0,,{\\an8}你好{\\i1}世界\n",
    )
    .unwrap();
    std::fs::write(temp.path().join("movie.txt"), "ignored").unwrap();
    std::fs::write(temp.path().join("other.en.srt"), "ignored").unwrap();

    let extra_dir = temp.path().join("subs");
    std::fs::create_dir_all(&extra_dir).unwrap();
    std::fs::write(
        extra_dir.join("movie.fr.vtt"),
        "WEBVTT\n\n00:01.000 --> 00:02.000\nBonjour\n",
    )
    .unwrap();

    let backend = IosBackend::new();
    let result = backend.discover_subtitles(
        &media_path.to_string_lossy(),
        &[extra_dir.to_string_lossy().into_owned()],
        &["en".to_string()],
    );
    assert_eq!(result.scanned_directories, 2);
    assert_eq!(result.candidates.len(), 4);
    let json = serde_json::to_value(&result).unwrap();
    assert_eq!(json["scanned_directories"], 2);
    assert!(json.get("directory_access_denied").is_none());
    let denied = SubtitleDiscoveryResultDto {
        directory_access_denied: true,
        ..SubtitleDiscoveryResultDto::default()
    };
    assert_eq!(
        serde_json::to_value(&denied).unwrap()["directory_access_denied"],
        true
    );
    let candidates = json["candidates"].as_array().unwrap();
    assert!(candidates.iter().all(|candidate| {
        candidate.get("uri").is_some()
            && candidate.get("display_name").is_some()
            && candidate.get("language").is_some()
            && candidate.get("format").is_some()
            && candidate.get("size_bytes").is_some()
            && candidate.get("match_score").is_some()
    }));

    let by_name = |name: &str| {
        result
            .candidates
            .iter()
            .find(|candidate| candidate.display_name == name)
            .unwrap_or_else(|| panic!("missing candidate {name}"))
    };
    let exact = by_name("movie.srt");
    assert_eq!(exact.language, "");
    assert_eq!(exact.format, "srt");
    assert_eq!(exact.match_score, 100);
    assert!(exact.size_bytes > 0);

    let english = by_name("movie.en.srt");
    assert_eq!(english.language, "en");
    assert_eq!(english.format, "srt");
    assert_eq!(english.match_score, 100);

    let chinese = by_name("movie.zh.ass");
    assert_eq!(chinese.language, "zh");
    assert_eq!(chinese.format, "ass");
    assert_eq!(chinese.match_score, 90);

    let french = by_name("movie.fr.vtt");
    assert_eq!(french.language, "fr");
    assert_eq!(french.format, "web_vtt");
    assert_eq!(french.match_score, 80);

    // Discovery through the bridge action returns the additive response field.
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller_with_path(&backend, None);
    let action = parse_bridge_action(
        &json!({
            "action": "discover_external_subtitles",
            "media_uri": media_path.to_string_lossy(),
            "preferred_languages": ["zh"]
        })
        .to_string(),
    )
    .unwrap();
    assert!(matches!(
        action,
        BridgeAction::DiscoverExternalSubtitles { .. }
    ));
    let outcome = execute_host_action(&mut controller, &backend, action);
    let discovery = outcome.subtitle_discovery.expect("discovery result");
    assert_eq!(discovery.candidates.len(), 3);
    assert!(
        outcome
            .events
            .iter()
            .any(|event| matches!(event, BridgeEvent::SubtitleDiscovery { count: 3 }))
    );
}

#[test]
fn external_subtitle_loading_parses_srt_vtt_ass_and_strips_override_tags() {
    let temp = tempfile::tempdir().unwrap();
    let srt = temp.path().join("movie.en.srt");
    std::fs::write(
        &srt,
        "1\n00:00:01,000 --> 00:00:02,000\nFirst line\n\n2\n00:00:02,500 --> 00:00:04,000\nSecond line\n",
    )
    .unwrap();
    let vtt = temp.path().join("movie.vtt");
    std::fs::write(&vtt, "WEBVTT\n\n00:01.000 --> 00:02.000\nVTT line\n").unwrap();
    let ass = temp.path().join("movie.ass");
    std::fs::write(
        &ass,
        "[Script Info]\n[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\nDialogue: 0,0:00:01.00,0:00:03.00,Default,,0,0,0,,{\\an8}Hello{\\i1} world\n",
    )
    .unwrap();
    let unsupported = temp.path().join("movie.txt");
    std::fs::write(&unsupported, "nope").unwrap();

    let backend = IosBackend::new();
    let summary = backend.load_external_subtitle(&srt).unwrap();
    assert_eq!(summary.format, "srt");
    assert_eq!(summary.cue_count, 2);
    assert_eq!(summary.revision, 1);
    let projection = backend.subtitle_projection(1.5);
    let overlay = projection.overlay.unwrap();
    assert_eq!(overlay.cue_count, 2);
    assert_eq!(overlay.revision, 1);
    assert_eq!(
        overlay.active_cue,
        Some(ActiveSubtitleCueDto {
            index: 0,
            start_secs: 1.0,
            end_secs: 2.0,
            text: "First line".to_string(),
        })
    );
    assert_eq!(
        overlay.active_path,
        Some(srt.to_string_lossy().into_owned())
    );
    // No active cue outside any cue range.
    assert!(
        backend
            .subtitle_projection(9.0)
            .overlay
            .unwrap()
            .active_cue
            .is_none()
    );

    assert!(backend.clear_external_subtitle());
    assert!(!backend.clear_external_subtitle());
    assert_eq!(backend.subtitle_revision(), 2);

    let vtt_summary = backend.load_external_subtitle(&vtt).unwrap();
    assert_eq!(vtt_summary.format, "web_vtt");
    assert_eq!(vtt_summary.cue_count, 1);
    assert_eq!(vtt_summary.revision, 3);

    let ass_summary = backend.load_external_subtitle(&ass).unwrap();
    assert_eq!(ass_summary.format, "ass");
    assert_eq!(ass_summary.cue_count, 1);
    let ass_projection = backend.subtitle_projection(2.0);
    let ass_cue = ass_projection.overlay.unwrap().active_cue.unwrap();
    assert!(ass_cue.text.contains("Hello"));
    assert!(ass_cue.text.contains("world"));
    assert!(
        !ass_cue.text.contains('{') && !ass_cue.text.contains('}'),
        "ASS override tags must be stripped: {}",
        ass_cue.text
    );

    assert!(matches!(
        backend.load_external_subtitle(&temp.path().join("missing.srt")),
        Err(SubtitleOverlayError::NotFound(_))
    ));
    assert!(matches!(
        backend.load_external_subtitle(&unsupported),
        Err(SubtitleOverlayError::UnsupportedFormat(_))
    ));
}

#[test]
fn bridge_actions_select_disable_and_compute_active_cue_from_position_events() {
    let temp = tempfile::tempdir().unwrap();
    let media_path = temp.path().join("movie.mp4");
    std::fs::write(&media_path, b"video").unwrap();
    let srt = temp.path().join("movie.en.srt");
    std::fs::write(
        &srt,
        "1\n00:00:01,000 --> 00:00:02,000\nFirst line\n\n2\n00:00:03,000 --> 00:00:04,000\nSecond line\n",
    )
    .unwrap();

    let backend = Arc::new(IosBackend::new());
    let config_path = temp.path().join("config.toml");
    let mut controller = controller_with_path(&backend, Some(config_path.clone()));
    let rx = backend.subscribe_events();
    let open = execute_host_action(
        &mut controller,
        &backend,
        BridgeAction::OpenSource {
            source: MediaSource::LocalPath(media_path.clone()),
        },
    );
    assert!(!open.events.is_empty());
    // Mirror the C ABI bridge pump of backend marker events.
    while let Ok(event) = rx.try_recv() {
        let _ = controller.handle_backend_event(event);
    }
    let ops = backend.drain_ops();
    let load = ops
        .iter()
        .find(|op| matches!(op.op, IosOpKind::Load { .. }))
        .expect("load op");
    for event in backend.handle_host_event(IosEvent::new(
        load.generation,
        None,
        IosEventKind::Prepared {
            duration_secs: 10.0,
            width: Some(640),
            height: Some(360),
            has_video: true,
            has_audio: true,
            title: None,
            artist: None,
            album: None,
        },
    )) {
        let _ = controller.handle_backend_event(event);
    }

    let action = parse_bridge_action(
        &json!({"action": "select_external_subtitle", "path": srt}).to_string(),
    )
    .unwrap();
    let outcome = execute_host_action(&mut controller, &backend, action);
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, text, .. } if kind == "subtitle" && text == "Subtitle loaded: movie.en.srt"
    )));
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::SubtitleChanged {
            cue_count: 2,
            active_path: Some(_),
            ..
        }
    )));
    // The controller enqueues the concrete add_external_subtitle host op.
    assert!(
        backend
            .drain_ops()
            .iter()
            .any(|op| matches!(op.op, IosOpKind::AddExternalSubtitle { .. }))
    );

    // Position host events update the controller snapshot and Rust computes
    // the active cue from that position.
    for position in [1.5, 3.5] {
        let translated = backend.handle_host_event(IosEvent::new(
            load.generation,
            None,
            IosEventKind::Position {
                position_secs: position,
                duration_secs: 10.0,
            },
        ));
        for event in translated {
            let _ = controller.handle_backend_event(event);
        }
    }
    assert_eq!(controller.snapshot().position, 3.5);
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    )
    .with_subtitle_projection(&backend.subtitle_projection(controller.snapshot().position));
    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(value["subtitle_overlay"]["cue_count"], 2);
    assert_eq!(value["subtitle_overlay"]["format"], "srt");
    assert_eq!(
        value["subtitle_overlay"]["active_cue"]["text"],
        "Second line"
    );
    assert_eq!(value["subtitle_style"]["font_scale_percent"], 100.0);

    // Disable via select_external_subtitle path null clears the overlay.
    let disable =
        parse_bridge_action(r#"{"action":"select_external_subtitle","path":null}"#).unwrap();
    let outcome = execute_host_action(&mut controller, &backend, disable);
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::SubtitleChanged {
            active_path: None,
            cue_count: 0,
            ..
        }
    )));
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, text, .. } if kind == "subtitle" && text == "External subtitle disabled"
    )));
    assert!(backend.subtitle_projection(3.5).overlay.is_none());
}

#[test]
fn failed_external_subtitle_actions_emit_warning_osd_not_success() {
    let temp = tempfile::tempdir().unwrap();
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller_with_path(&backend, None);

    // Open and prepare media so subtitle loads reach the file validation path
    // instead of the "open media first" guard.
    let media = temp.path().join("movie.mp4");
    std::fs::write(&media, b"video").unwrap();
    let rx = backend.subscribe_events();
    let _ = execute_host_action(
        &mut controller,
        &backend,
        BridgeAction::OpenSource {
            source: MediaSource::LocalPath(media),
        },
    );
    while let Ok(event) = rx.try_recv() {
        let _ = controller.handle_backend_event(event);
    }
    let ops = backend.drain_ops();
    let load = ops
        .iter()
        .find(|op| matches!(op.op, IosOpKind::Load { .. }))
        .expect("load op");
    for event in backend.handle_host_event(IosEvent::new(
        load.generation,
        None,
        IosEventKind::Prepared {
            duration_secs: 5.0,
            width: Some(320),
            height: Some(180),
            has_video: true,
            has_audio: true,
            title: None,
            artist: None,
            album: None,
        },
    )) {
        let _ = controller.handle_backend_event(event);
    }

    for action in [
        json!({"action":"add_external_subtitle","path": temp.path().join("missing.srt")}),
        json!({"action":"select_external_subtitle","path": temp.path().join("missing.srt")}),
    ] {
        let parsed = parse_bridge_action(&action.to_string()).unwrap();
        let outcome = execute_host_action(&mut controller, &backend, parsed);
        assert!(outcome.events.iter().any(|event| matches!(
            event,
            BridgeEvent::Osd { kind, text, .. } if kind == "warning" && text.starts_with("ios:")
        )));
        assert!(
            !outcome.events.iter().any(|event| matches!(
                event,
                BridgeEvent::Osd { text, .. } if text.starts_with("Subtitle loaded:")
            )),
            "failed subtitle load must not emit a success OSD"
        );
    }

    // Unsupported format and empty-cue files also warn without success OSD.
    let unsupported = temp.path().join("movie.txt");
    std::fs::write(&unsupported, "not subtitles").unwrap();
    let parsed = parse_bridge_action(
        &json!({"action":"add_external_subtitle","path": unsupported}).to_string(),
    )
    .unwrap();
    let outcome = execute_host_action(&mut controller, &backend, parsed);
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, text, .. } if kind == "warning" && text.contains("unsupported subtitle format")
    )));
    assert!(!outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { text, .. } if text.starts_with("Subtitle loaded:")
    )));

    let empty_srt = temp.path().join("empty.srt");
    std::fs::write(&empty_srt, "").unwrap();
    let parsed = parse_bridge_action(
        &json!({"action":"add_external_subtitle","path": empty_srt}).to_string(),
    )
    .unwrap();
    let outcome = execute_host_action(&mut controller, &backend, parsed);
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, text, .. } if kind == "warning" && text.contains("contains no cues")
    )));
    assert!(!outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { text, .. } if text.starts_with("Subtitle loaded:")
    )));

    let valid = temp.path().join("valid.srt");
    std::fs::write(&valid, "1\n00:00:00,000 --> 00:00:01,000\nHi\n").unwrap();

    // Loading before media is available warns instead of succeeding.
    let no_media_backend = Arc::new(IosBackend::new());
    let mut no_media_controller = controller_with_path(&no_media_backend, None);
    let parsed =
        parse_bridge_action(&json!({"action":"add_external_subtitle","path": valid}).to_string())
            .unwrap();
    let no_media = execute_host_action(&mut no_media_controller, &no_media_backend, parsed);
    assert!(no_media.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, text, .. }
            if kind == "warning" && text.contains("open a media file")
    )));
    assert!(!no_media.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { text, .. } if text.starts_with("Subtitle loaded:")
    )));

    // With media loaded, selecting an external subtitle works through the
    // legacy add_external_subtitle action name.
    let parsed =
        parse_bridge_action(&json!({"action":"add_external_subtitle","path": valid}).to_string())
            .unwrap();
    let outcome = execute_host_action(&mut controller, &backend, parsed);
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { text, .. } if text.starts_with("Subtitle loaded:")
    )));
}

#[test]
fn subtitle_style_and_appearance_actions_persist_to_core_config() {
    let temp = tempfile::tempdir().unwrap();
    let backend = Arc::new(IosBackend::new());
    let config_path = temp.path().join("config.toml");
    let mut controller = controller_with_path(&backend, Some(config_path.clone()));

    let style = SubtitleStyleDto {
        font_family: "Helvetica".to_string(),
        font_scale_percent: 150.0,
        text_color_rgb: 0x00FF_EE00,
        background_color_rgb: 0x0011_2233,
        background_opacity_percent: 60.0,
        outline_color_rgb: 0x0012_3456,
        outline_enabled: true,
        bold: true,
        italic: false,
        alignment: SubtitleAlignmentDto::Bottom,
        vertical_margin_percent: 12.0,
    };
    let action =
        parse_bridge_action(&json!({"action":"set_subtitle_style","style": style}).to_string())
            .unwrap();
    let outcome = execute_host_action(&mut controller, &backend, action);
    assert!(
        outcome
            .events
            .iter()
            .any(|event| matches!(event, BridgeEvent::SubtitleStyleChanged))
    );
    assert!(!outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, .. } if kind == "warning"
    )));

    let stored = backend.subtitle_style();
    assert_eq!(stored.font_family, "Helvetica");
    assert_eq!(stored.font_scale_percent, 150.0);
    assert_eq!(stored.text_color_rgb, 0x00FF_EE00);
    assert_eq!(stored.background_color_rgb, 0x0011_2233);
    assert_eq!(stored.background_opacity_percent, 60.0);
    assert_eq!(stored.outline_color_rgb, 0x0012_3456);
    assert!(stored.outline_enabled);
    assert!(stored.bold);
    assert_eq!(stored.vertical_margin_percent, 12.0);
    assert_eq!(stored.alignment, SubtitleAlignmentDto::Middle);

    let text = std::fs::read_to_string(&config_path).unwrap();
    assert!(text.contains("scale = 1.5"), "{text}");
    assert!(text.contains("pos = 76"), "{text}");
    assert!(text.contains("color = \"#FFEE00\""), "{text}");
    assert!(text.contains("bg_opacity = 0.6"), "{text}");
    assert!(text.contains("bold = true"), "{text}");
    assert!(text.contains("font = \"Helvetica\""), "{text}");

    // Snapshot exposes the style additively.
    let snapshot = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    )
    .with_subtitle_projection(&backend.subtitle_projection(0.0))
    .with_appearance(AppearanceSnapshotDto::from_config(
        &controller.config().appearance,
    ));
    let value = serde_json::to_value(&snapshot).unwrap();
    assert_eq!(value["subtitle_style"]["font_scale_percent"], 150.0);
    assert_eq!(value["subtitle_style"]["bold"], true);
    assert_eq!(value["appearance"]["language"], "en");
    assert_eq!(value["appearance"]["theme_mode"], "system");
    assert_eq!(value["appearance"]["accent_color"], "sky");

    // Appearance action persists language/theme/accent in config.toml.
    let action = parse_bridge_action(
        r#"{"action":"set_appearance","language":"zh_cn","theme_mode":"dark","accent_color":"violet"}"#,
    )
    .unwrap();
    let outcome = execute_host_action(&mut controller, &backend, action);
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::AppearanceChanged { language, theme_mode, accent_color }
            if language == "zh_cn" && theme_mode == "dark" && accent_color == "violet"
    )));
    assert_eq!(controller.config().appearance.language, Language::ZhCn);
    assert_eq!(
        controller.config().appearance.theme_mode,
        lumina_core::AppThemeMode::Dark
    );
    assert_eq!(
        controller.config().appearance.accent_color,
        lumina_core::AccentColor::Violet
    );
    let text = std::fs::read_to_string(&config_path).unwrap();
    assert!(text.contains("language = \"zh_cn\""), "{text}");
    assert!(text.contains("theme_mode = \"dark\""), "{text}");
    assert!(text.contains("accent_color = \"violet\""), "{text}");

    // Invalid appearance values warn and leave persisted settings untouched.
    let action =
        parse_bridge_action(r#"{"action":"set_appearance","accent_color":"neon"}"#).unwrap();
    let outcome = execute_host_action(&mut controller, &backend, action);
    assert!(outcome.events.iter().any(|event| matches!(
        event,
        BridgeEvent::Osd { kind, text, .. } if kind == "warning" && text.contains("unknown accent color")
    )));
    assert_eq!(
        controller.config().appearance.accent_color,
        lumina_core::AccentColor::Violet
    );
}

#[test]
fn bridge_action_json_shapes_and_legacy_snapshot_fallback() {
    let discover = parse_bridge_action(
        r#"{"action":"discover_external_subtitles","media_uri":"file:///sandbox/movie.mp4","extra_search_paths":["/sandbox/subs"],"preferred_languages":["en"]}"#,
    )
    .unwrap();
    assert_eq!(
        discover,
        BridgeAction::DiscoverExternalSubtitles {
            media_uri: "file:///sandbox/movie.mp4".to_string(),
            extra_search_paths: vec!["/sandbox/subs".to_string()],
            preferred_languages: vec!["en".to_string()],
        }
    );
    // `media_path` alias is accepted for callers using a plain sandbox path.
    let alias = parse_bridge_action(
        r#"{"action":"discover_external_subtitles","media_path":"/sandbox/movie.mp4"}"#,
    )
    .unwrap();
    assert_eq!(
        alias,
        BridgeAction::DiscoverExternalSubtitles {
            media_uri: "/sandbox/movie.mp4".to_string(),
            extra_search_paths: Vec::new(),
            preferred_languages: Vec::new(),
        }
    );
    assert_eq!(
        parse_bridge_action(r#"{"action":"select_external_subtitle","path":null}"#).unwrap(),
        BridgeAction::SelectExternalSubtitle { path: None }
    );
    assert_eq!(
        parse_bridge_action(r#"{"action":"select_external_subtitle"}"#).unwrap(),
        BridgeAction::SelectExternalSubtitle { path: None }
    );
    let style_action = parse_bridge_action(
        r#"{"action":"set_subtitle_style","style":{"font_scale_percent":125.0,"bold":true}}"#,
    )
    .unwrap();
    match style_action {
        BridgeAction::SetSubtitleStyle { style } => {
            assert_eq!(style.font_scale_percent, 125.0);
            assert!(style.bold);
            assert_eq!(style.text_color_rgb, 0x00FF_FFFF);
        }
        other => panic!("unexpected action {other:?}"),
    }
    let appearance = parse_bridge_action(
        r#"{"action":"set_appearance","theme_mode":"light","accent_color":"coral"}"#,
    )
    .unwrap();
    assert_eq!(
        appearance,
        BridgeAction::SetAppearance {
            language: None,
            theme_mode: Some("light".to_string()),
            accent_color: Some("coral".to_string()),
        }
    );

    // Legacy snapshot projection keeps old JSON shape when no overlay/style is
    // attached, and additive fields appear when they are.
    let backend = Arc::new(IosBackend::new());
    let mut controller = controller_with_path(&backend, None);
    let _ = execute_action(&mut controller, BridgeAction::Play);
    let legacy = BridgeSnapshot::project(
        controller.snapshot(),
        controller.playlist(),
        backend.viewport(),
    );
    let legacy_json = serde_json::to_value(&legacy).unwrap();
    assert!(legacy_json.get("subtitle_style").is_none());
    assert!(legacy_json.get("subtitle_overlay").is_none());
    assert!(legacy_json.get("subtitle_candidates").is_none());
    assert!(legacy_json.get("appearance").is_none());

    let additive = legacy
        .clone()
        .with_subtitle_projection(&backend.subtitle_projection(0.0))
        .with_appearance(AppearanceSnapshotDto::default());
    let value = serde_json::to_value(&additive).unwrap();
    assert_eq!(value["subtitle_style"]["font_scale_percent"], 100.0);
    assert_eq!(value["appearance"]["language"], "en");
    assert_eq!(value["appearance"]["theme_mode"], "system");
    assert_eq!(value["appearance"]["accent_color"], "sky");

    // The legacy BridgeSnapshot JSON without additive fields still decodes.
    let decoded: BridgeSnapshot = serde_json::from_value(legacy_json).unwrap();
    assert_eq!(decoded, legacy);

    // UpdateSubtitleStyle core command updates the style without warning and
    // without queueing an unimplemented host op.
    backend
        .send_command(lumina_core::PlaybackCommand::UpdateSubtitleStyle(
            SubtitleConfig {
                scale: 1.25,
                bold: true,
                ..SubtitleConfig::default()
            },
        ))
        .unwrap();
    assert!(backend.drain_ops().is_empty());
    let style = backend.subtitle_style();
    assert_eq!(style.font_scale_percent, 125.0);
    assert!(style.bold);
}
