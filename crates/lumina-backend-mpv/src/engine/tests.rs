use std::collections::BTreeMap;
use std::ffi::{CStr, CString};

use super::commands::{apply_hwdec_mode, source_to_mpv_path};
use super::events::{
    ParsedMetadata, accept_mpv_event, get_flag_property, handle_end_file, handle_property_change,
    node_map_get, node_map_get_case_insensitive, parse_metadata_map, refresh_audio_devices,
};
use super::filters::{
    YtdlHeadersConfig, effective_crossfade_volume, interpolation_tscale, interpolation_video_sync,
    network_options, normalize_crossfade_gain, set_http_header_fields, shader_append_path,
    startup_language_options, temporary_screenshot_path,
};
use super::*;
use crate::frame::VideoFrame;
use libmpv2::Mpv;
use lumina_core::{
    EofReason, MediaSource, NetworkConfig, SubtitleConfig, VideoCropMode,
    build_ytdl_raw_options_with_headers_config,
};

#[cfg(unix)]
#[test]
fn audio_analysis_receives_initial_and_synced_speed() {
    use crate::analysis::{AnalysisCommand, AnalysisControl};

    let mpv = test_mpv();
    let mut state = EngineState::new(&EngineConfig::default());
    let (control, commands) = AnalysisControl::recording();
    state.analysis = Some(control);
    state.speed = 1.75;
    apply_initial_analysis_speed(&state);
    match commands.try_recv().expect("initial speed command") {
        AnalysisCommand::SetSpeed(speed) => assert!((speed - 1.75).abs() < 1e-9),
        _ => panic!("expected SetSpeed"),
    }

    state.loaded_source = Some(MediaSource::LocalPath(std::path::PathBuf::from(
        "/tmp/lumina-analysis-speed.flac",
    )));
    state.media_loaded = true;
    state.has_video = false;
    state.has_audio = true;
    state.visualizer_enabled = true;
    sync_audio_analysis(&mpv, &mut state);
    assert!(matches!(
        commands.try_recv().expect("load command"),
        AnalysisCommand::Load { .. }
    ));
    match commands.try_recv().expect("synced speed command") {
        AnalysisCommand::SetSpeed(speed) => assert!((speed - 1.75).abs() < 1e-9),
        _ => panic!("expected SetSpeed after sync"),
    }
}

#[test]
fn stats_use_track_size_until_both_display_dimensions_are_ready() {
    let track = Some((640, 360));
    assert_eq!(events::stats_video_size((0, 0), track), (640, 360));
    assert_eq!(events::stats_video_size((360, 0), track), (640, 360));
    assert_eq!(events::stats_video_size((360, 640), track), (360, 640));
    assert_eq!(events::stats_video_size((0, 0), None), (0, 0));
}

#[test]
fn subtitle_font_detection_returns_installed_font() {
    let font = detect_subtitle_font("Noto Sans CJK SC");
    assert!(!font.is_empty());
    if cfg!(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "windows",
        target_os = "macos"
    )) {
        // A bogus font must not be returned verbatim when a platform font
        // probe (fontconfig on Linux desktop, GDI on Windows, CoreText on
        // macOS) is available.
        let fallback = detect_subtitle_font("Definitely Not A Real Font 12345");
        assert!(!fallback.is_empty());
        assert_ne!(fallback, "Definitely Not A Real Font 12345");
    }
    #[cfg(not(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "windows",
        target_os = "macos"
    )))]
    {
        // Other platforms pass the preferred family through to libmpv,
        // trimmed.
        assert_eq!(
            detect_subtitle_font("  Definitely Not A Real Font 12345  "),
            "Definitely Not A Real Font 12345"
        );
        assert_eq!(
            detect_subtitle_font("  Noto Sans CJK SC  "),
            "Noto Sans CJK SC"
        );
    }
}

#[test]
fn subtitle_font_resolution_falls_back_through_cjk_and_system_fonts() {
    // Installed preferred font is preserved verbatim (trimmed).
    assert_eq!(
        resolve_subtitle_font(
            "  Maple Mono NF CN  ",
            |name| name == "Maple Mono NF CN",
            || Some("Noto Sans CJK SC".to_string()),
            || Some("DejaVu Sans".to_string()),
        ),
        "Maple Mono NF CN"
    );

    // Missing preferred font uses an installed CJK font when available.
    assert_eq!(
        resolve_subtitle_font(
            "Definitely Not A Real Font 12345",
            |_| false,
            || Some("Source Han Sans CN".to_string()),
            || Some("DejaVu Sans".to_string()),
        ),
        "Source Han Sans CN"
    );

    // Missing preferred font with empty :lang=zh falls back to known CJK names.
    assert_eq!(
        resolve_subtitle_font(
            "Definitely Not A Real Font 12345",
            |name| name == "WenQuanYi Micro Hei",
            || None,
            || Some("DejaVu Sans".to_string()),
        ),
        "WenQuanYi Micro Hei"
    );

    // Minimal Linux environment without CJK fonts falls back to a real system font.
    assert_eq!(
        resolve_subtitle_font(
            "Definitely Not A Real Font 12345",
            |_| false,
            || None,
            || Some("DejaVu Sans".to_string()),
        ),
        "DejaVu Sans"
    );

    // Last resort when fontconfig has zero fonts installed.
    assert_eq!(
        resolve_subtitle_font("Custom Missing Font", |_| false, || None, || None),
        "Custom Missing Font"
    );
    assert_eq!(
        resolve_subtitle_font("   ", |_| false, || None, || None),
        "Noto Sans CJK SC"
    );

    assert_eq!(
        first_font_family(b"\n, DejaVu Sans , DejaVu Sans Condensed\nLiberation Sans\n"),
        Some("DejaVu Sans".to_string())
    );
    assert_eq!(first_font_family(b"  ,  \n"), None);
}

#[test]
fn windows_font_fallback_uses_ordered_cjk_list_then_system_font() {
    // Installed preferred family is preserved verbatim (trimmed).
    assert_eq!(
        resolve_subtitle_font_with(
            "  Custom Subtitle Font  ",
            &WINDOWS_CJK_FALLBACK_FONTS,
            |family| family == "Custom Subtitle Font",
            || None,
            || Some("Segoe UI".to_string()),
        ),
        "Custom Subtitle Font"
    );

    // Missing preferred family picks the first installed entry in the
    // ordered Windows CJK fallback list.
    assert_eq!(
        resolve_subtitle_font_with(
            "Missing Font",
            &WINDOWS_CJK_FALLBACK_FONTS,
            |family| matches!(family, "SimHei" | "Segoe UI"),
            || None,
            || Some("Segoe UI".to_string()),
        ),
        "SimHei"
    );

    // A Chinese-charset GDI probe result is preferred over the system UI
    // font when no ordered fallback family is installed.
    assert_eq!(
        resolve_subtitle_font_with(
            "Missing Font",
            &WINDOWS_CJK_FALLBACK_FONTS,
            |_| false,
            || Some("SimSun".to_string()),
            || Some("Segoe UI".to_string()),
        ),
        "SimSun"
    );

    // With no installed CJK family at all, fall back to the system UI font.
    assert_eq!(
        resolve_subtitle_font_with(
            "Missing Font",
            &WINDOWS_CJK_FALLBACK_FONTS,
            |family| family == "Segoe UI",
            || None,
            || Some("Segoe UI".to_string()),
        ),
        "Segoe UI"
    );
    assert_eq!(WINDOWS_CJK_FALLBACK_FONTS[0], "Microsoft YaHei");
}

#[test]
fn macos_font_fallback_uses_ordered_cjk_list_then_system_font() {
    // Installed preferred family is preserved verbatim (trimmed).
    assert_eq!(
        resolve_subtitle_font_with(
            "  Custom Subtitle Font  ",
            &MACOS_CJK_FALLBACK_FONTS,
            |family| family == "Custom Subtitle Font",
            || None,
            || Some("Helvetica Neue".to_string()),
        ),
        "Custom Subtitle Font"
    );

    // Missing preferred family picks the first installed entry in the
    // ordered macOS CJK fallback list.
    assert_eq!(
        resolve_subtitle_font_with(
            "Missing Font",
            &MACOS_CJK_FALLBACK_FONTS,
            |family| matches!(family, "PingFang SC" | "Helvetica Neue"),
            || None,
            || Some("Helvetica Neue".to_string()),
        ),
        "PingFang SC"
    );

    // A CoreText cascade font result is preferred over the system UI font
    // when no ordered fallback family is installed.
    assert_eq!(
        resolve_subtitle_font_with(
            "Missing Font",
            &MACOS_CJK_FALLBACK_FONTS,
            |_| false,
            || Some("Hiragino Sans GB".to_string()),
            || Some("Helvetica Neue".to_string()),
        ),
        "Hiragino Sans GB"
    );

    // With no installed CJK family at all, fall back to the system UI font.
    assert_eq!(
        resolve_subtitle_font_with(
            "Missing Font",
            &MACOS_CJK_FALLBACK_FONTS,
            |family| family == "Helvetica Neue",
            || None,
            || Some("Helvetica Neue".to_string()),
        ),
        "Helvetica Neue"
    );

    // When the probe fails entirely, the trimmed preferred family (or the
    // default when none was configured) is passed through.
    assert_eq!(
        resolve_subtitle_font_with(
            "  Custom Missing Font  ",
            &MACOS_CJK_FALLBACK_FONTS,
            |_| false,
            || None,
            || None,
        ),
        "Custom Missing Font"
    );
    assert_eq!(
        resolve_subtitle_font_with(
            "   ",
            &MACOS_CJK_FALLBACK_FONTS,
            |_| false,
            || None,
            || None
        ),
        "Noto Sans CJK SC"
    );
    assert_eq!(MACOS_CJK_FALLBACK_FONTS[0], "PingFang SC");
}

#[cfg(target_os = "macos")]
#[test]
fn macos_coretext_probe_resolves_installed_families() {
    let families = super::macos_font_probe::installed_family_names();
    assert!(
        !families.is_empty(),
        "CoreText should enumerate installed macOS font families"
    );

    // A configured family that exists on the host is honored unchanged.
    let installed = families[0].clone();
    assert_eq!(detect_subtitle_font(&installed), installed);

    // A missing family resolves to an installed fallback rather than passing
    // through to libmpv verbatim.
    let fallback = detect_subtitle_font("Definitely Not A Real Font 12345");
    assert!(!fallback.is_empty());
    assert_ne!(fallback, "Definitely Not A Real Font 12345");
}

#[test]
fn engine_config_from_config_copies_preferences() {
    let config = Config {
        hwdec: HwDecMode::VaApi,
        volume: 80.0,
        speed: 1.5,
        subtitles: SubtitleConfig {
            font: "Maple Mono NF CN".into(),
            ..SubtitleConfig::default()
        },
        ..Config::default()
    };
    let engine = EngineConfig::from_config(&config);
    assert_eq!(engine.hwdec, HwDecMode::VaApi);
    assert_eq!(engine.volume, 80.0);
    assert_eq!(engine.speed, 1.5);
    assert_eq!(engine.subtitles.font, "Maple Mono NF CN");
    assert_eq!(engine.network, config.network);
    assert_eq!(engine.initial_viewport, (1280, 720));
}

#[test]
fn renderer_kind_labels() {
    assert!(RendererKind::EglPbo.is_gpu());
    assert!(RendererKind::WglPbo.is_gpu());
    assert!(RendererKind::Metal.is_gpu());
    assert!(!RendererKind::Software.is_gpu());
    assert!(RendererKind::EglPbo.label().contains("EGL"));
    assert_eq!(
        RendererKind::WglPbo.label(),
        "WGL/OpenGL (FBO + double PBO)"
    );
    assert_eq!(RendererKind::Metal.label(), "Metal (IOSurface EDR)");
    assert!(RendererKind::Software.label().contains("Software"));
}

#[test]
fn fatal_render_error_is_reported_once() {
    let hub = EventHub::<PlaybackEvent>::new();
    let events = hub.subscribe();
    let mut reporter = FatalErrorReporter::default();

    assert!(!reporter.report(None, &hub));
    assert!(events.try_recv().is_err());
    assert!(reporter.report(Some("macOS renderer target setup failed"), &hub));
    assert!(!reporter.report(Some("macOS renderer target setup failed"), &hub));
    assert!(!reporter.report(Some("another fatal error"), &hub));

    let received: Vec<_> = events.try_iter().collect();
    assert_eq!(received.len(), 1);
    match &received[0] {
        PlaybackEvent::Warning(message) => {
            assert!(message.contains("macOS renderer target setup failed"))
        }
        other => panic!("expected warning event, got {other:?}"),
    }
}

#[cfg(target_os = "macos")]
#[test]
fn macos_metal_renderer_implements_hook_contract() {
    fn assert_renderer<T: hooks::EngineRenderer>() {}
    assert_renderer::<crate::renderer_macos::MacRenderer<'static>>();
}

#[cfg(target_os = "windows")]
#[test]
fn windows_wgl_renderer_implements_hook_contract() {
    fn assert_renderer<T: hooks::EngineRenderer>() {}
    assert_renderer::<crate::renderer_windows::WindowsRenderer<'static>>();
}

#[test]
fn builtin_renderers_and_analysis_control_implement_hook_contracts() {
    fn assert_renderer<T: hooks::EngineRenderer>() {}
    assert_renderer::<SwRenderer>();
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    assert_renderer::<crate::renderer_egl::EglRenderer<'static>>();

    fn assert_analysis<T: hooks::PcmAnalysisHook>() {}
    assert_analysis::<crate::analysis::AnalysisControl>();
    assert_eq!(
        hooks::pcm_analysis_backend_available(),
        cfg!(any(unix, windows)),
        "availability hook must match the compiled analysis worker"
    );
}

#[test]
fn hwdec_capabilities_are_honest_for_every_target() {
    let capabilities = platform_hwdec_capabilities();
    // Every advertised mode must exist in the shared lumina-core contract.
    for mode in &capabilities.modes {
        assert!(HwDecMode::ALL.contains(mode), "unknown mode {mode:?}");
    }
    assert_eq!(capabilities.modes.first(), Some(&HwDecMode::AutoSafe));
    assert_eq!(capabilities.modes.last(), Some(&HwDecMode::Off));
    #[cfg(target_os = "windows")]
    {
        // Windows advertises the shared-contract D3d11va copy-back decoder
        // alongside AutoSafe and Off.
        assert_eq!(
            capabilities.modes,
            vec![HwDecMode::AutoSafe, HwDecMode::D3d11va, HwDecMode::Off],
            "Windows reports AutoSafe, D3d11va and Off"
        );
    }
    #[cfg(not(any(
        target_os = "windows",
        target_os = "macos",
        all(target_os = "linux", not(target_env = "ohos"))
    )))]
    assert_eq!(
        capabilities.modes,
        vec![HwDecMode::AutoSafe, HwDecMode::Off]
    );
}

#[test]
fn hwdec_capabilities_report_target_modes() {
    let capabilities = platform_hwdec_capabilities();
    assert_eq!(capabilities.modes.first(), Some(&HwDecMode::AutoSafe));
    assert_eq!(capabilities.modes.last(), Some(&HwDecMode::Off));
    #[cfg(target_os = "windows")]
    assert!(capabilities.modes.contains(&HwDecMode::D3d11va));
    #[cfg(target_os = "macos")]
    assert!(capabilities.modes.contains(&HwDecMode::VideoToolbox));
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    for mode in [HwDecMode::VaApi, HwDecMode::NvDec, HwDecMode::Vulkan] {
        assert!(capabilities.modes.contains(&mode));
    }
}

#[test]
fn hwdec_capabilities_match_each_platform_family() {
    assert_eq!(
        hwdec_capabilities_for_platform(HwDecPlatform::Windows).modes,
        vec![HwDecMode::AutoSafe, HwDecMode::D3d11va, HwDecMode::Off],
        "Windows advertises the D3d11va copy-back decoder in menu order"
    );
    assert_eq!(
        hwdec_capabilities_for_platform(HwDecPlatform::MacOs).modes,
        vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox, HwDecMode::Off]
    );
    assert_eq!(
        hwdec_capabilities_for_platform(HwDecPlatform::LinuxDesktop).modes,
        vec![
            HwDecMode::AutoSafe,
            HwDecMode::VaApi,
            HwDecMode::NvDec,
            HwDecMode::Vulkan,
            HwDecMode::Off
        ]
    );
    assert_eq!(
        hwdec_capabilities_for_platform(HwDecPlatform::Other).modes,
        vec![HwDecMode::AutoSafe, HwDecMode::Off]
    );
    for platform in [
        HwDecPlatform::Windows,
        HwDecPlatform::MacOs,
        HwDecPlatform::LinuxDesktop,
        HwDecPlatform::Other,
    ] {
        let capabilities = hwdec_capabilities_for_platform(platform);
        assert_eq!(capabilities.modes.first(), Some(&HwDecMode::AutoSafe));
        assert_eq!(capabilities.modes.last(), Some(&HwDecMode::Off));
        for mode in &capabilities.modes {
            assert!(HwDecMode::ALL.contains(mode), "unknown mode {mode:?}");
        }
    }
    assert_eq!(
        platform_hwdec_capabilities(),
        hwdec_capabilities_for_platform(current_hwdec_platform())
    );
    assert_eq!(HwDecMode::D3d11va.as_mpv_value(), "d3d11va-copy");
}

#[test]
fn windows_d3d11va_capabilities_stay_coherent_with_software_fallback() {
    let hwdec = hwdec_capabilities_for_platform(HwDecPlatform::Windows);
    for renderer in [RendererKind::WglPbo, RendererKind::Software] {
        let availability = EngineFeatureAvailability::for_renderer(renderer);
        let capabilities = availability.playback_capabilities(hwdec.clone());
        assert_eq!(
            capabilities.hwdec, hwdec,
            "copy-back D3d11va is a decoder capability and must stay advertised with {renderer:?}"
        );
        assert!(capabilities.hwdec.supports(HwDecMode::D3d11va));
        assert_eq!(
            capabilities.hwdec.resolve(HwDecMode::D3d11va),
            HwDecMode::D3d11va
        );
        for feature in [
            lumina_core::BackendFeature::ToneMapping,
            lumina_core::BackendFeature::Deband,
            lumina_core::BackendFeature::Interpolation,
            lumina_core::BackendFeature::GlslShaders,
            lumina_core::BackendFeature::Visualizer,
        ] {
            assert_eq!(
                capabilities.supports(feature),
                renderer.is_gpu(),
                "GPU-only feature {feature} must follow renderer gating for {renderer:?}"
            );
        }
    }
}

#[test]
fn audio_eq_filter_builds_labeled_lavfi_only_when_active() {
    let mut eq = AudioEqualizer {
        enabled: false,
        preset: lumina_core::AudioEqPreset::BassBoost,
        bands: [5.5, 5.0, 4.0, 2.5, 0.5, 0.0, -0.5, -1.0, -1.5, -2.0],
    };
    assert_eq!(build_audio_eq_filter(&eq), None);
    eq.enabled = true;
    let filter = build_audio_eq_filter(&eq).expect("active filter");
    assert!(filter.starts_with("@lumina_eq:lavfi=["));
    assert!(filter.contains("equalizer=f=31:t=q:w=1.4:g=5.5"));
    assert!(filter.contains("equalizer=f=62:t=q:w=1.4:g=5"));
    assert!(filter.contains("equalizer=f=4000:t=q:w=1.4:g=-1"));
    assert!(filter.contains("equalizer=f=16000:t=q:w=1.4:g=-2"));
    assert!(!filter.contains("f=1000"));
    assert!(filter.ends_with(']'));

    let flat = AudioEqualizer {
        enabled: true,
        preset: lumina_core::AudioEqPreset::Flat,
        bands: [0.0; 10],
    };
    assert_eq!(build_audio_eq_filter(&flat), None);
    assert_eq!(lumina_core::EQ_BAND_FREQS.len(), 10);
    assert!(lumina_core::AudioEqPreset::Classical.bands().is_some());
    assert!(lumina_core::AudioEqPreset::Electronic.bands().is_some());
}

#[test]
fn audiophile_replaygain_gapless_mix_and_crossfade_builders() {
    use lumina_core::{AudioChannelMix, GaplessAudioMode, ReplayGainMode};

    assert_eq!(
        build_replaygain_options(ReplayGainMode::Off, 0.0),
        vec![
            ("replaygain", "no".to_string()),
            ("replaygain-preamp", "0.0".to_string())
        ]
    );
    assert_eq!(
        build_replaygain_options(ReplayGainMode::Track, 99.0),
        vec![
            ("replaygain", "track".to_string()),
            ("replaygain-preamp", "12.0".to_string())
        ]
    );
    assert_eq!(
        build_replaygain_options(ReplayGainMode::Album, -99.0),
        vec![
            ("replaygain", "album".to_string()),
            ("replaygain-preamp", "-12.0".to_string())
        ]
    );
    assert_eq!(
        build_gapless_option(GaplessAudioMode::Off),
        ("gapless-audio", "no".to_string())
    );
    assert_eq!(
        build_gapless_option(GaplessAudioMode::Weak),
        ("gapless-audio", "weak".to_string())
    );
    assert_eq!(
        build_gapless_option(GaplessAudioMode::On),
        ("gapless-audio", "yes".to_string())
    );
    assert_eq!(build_audio_channel_mix_filter(AudioChannelMix::Auto), None);
    for mix in [
        AudioChannelMix::StereoDownmix,
        AudioChannelMix::Mono,
        AudioChannelMix::NightMode,
    ] {
        let filter = build_audio_channel_mix_filter(mix).expect("mix filter");
        assert!(filter.starts_with("@lumina_mix:lavfi=["));
        assert!(filter.ends_with(']'));
    }
    assert_eq!(
        build_audio_channel_mix_filter(AudioChannelMix::StereoDownmix),
        build_audio_mix_filter(AudioChannelMix::StereoDownmix)
    );
}

#[test]
fn crossfade_volume_scaling_clamps_and_handles_invalid_gain() {
    assert_eq!(normalize_crossfade_gain(f32::NAN), 1.0);
    assert_eq!(normalize_crossfade_gain(2.0), 1.0);
    assert_eq!(normalize_crossfade_gain(-1.0), 0.0);
    assert!((effective_crossfade_volume(80.0, 0.5) - 40.0).abs() < 1e-9);
    assert_eq!(effective_crossfade_volume(150.0, 2.0), 150.0);
    assert_eq!(effective_crossfade_volume(80.0, -1.0), 0.0);
}

#[test]
fn visualizer_analysis_predicate_requires_local_audio_and_enabled_mode() {
    use lumina_core::VisualizerMode;

    let local = MediaSource::LocalPath(std::path::PathBuf::from("/music/song.flac"));
    let network = MediaSource::Uri("https://example.com/stream.m3u8".into());
    assert!(should_run_audio_analysis(
        true,
        true,
        false,
        true,
        Some(&local)
    ));
    assert!(!should_run_audio_analysis(
        false,
        true,
        false,
        true,
        Some(&local)
    ));
    assert!(!should_run_audio_analysis(
        true,
        true,
        true,
        true,
        Some(&local)
    ));
    assert!(!should_run_audio_analysis(
        true,
        true,
        false,
        false,
        Some(&local)
    ));
    assert!(!should_run_audio_analysis(
        true,
        true,
        false,
        true,
        Some(&network)
    ));
    assert!(!should_run_audio_analysis(
        true,
        false,
        false,
        true,
        Some(&local)
    ));

    let mut config = Config::default();
    assert!(EngineConfig::from_config(&config).visualizer_enabled);
    config.appearance.visualizer_mode = VisualizerMode::Off;
    assert!(!EngineConfig::from_config(&config).visualizer_enabled);
    config.appearance.visualizer_mode = VisualizerMode::Waveform;
    assert!(EngineConfig::from_config(&config).visualizer_enabled);
}

#[test]
fn audio_norm_filter_builds_independent_labeled_lavfi() {
    assert_eq!(build_audio_norm_filter(AudioNormalization::Off), None);
    assert_eq!(
        build_audio_norm_filter(AudioNormalization::Dynamic),
        Some("@lumina_norm:lavfi=[dynaudnorm=f=150:g=15]".to_string())
    );
    assert_eq!(
        build_audio_norm_filter(AudioNormalization::EbuR128),
        Some("@lumina_norm:lavfi=[loudnorm=I=-16:TP=-1.5:LRA=11]".to_string())
    );
}

#[test]
fn bgra_frame_encodes_to_png_and_jpeg() {
    // 2x1 stride-padded BGRA frame: red, then blue (with padding bytes).
    let frame = VideoFrame::new(
        2,
        1,
        12,
        vec![0, 0, 255, 255, 255, 0, 0, 128, 9, 9, 9, 9],
        crate::frame::PixelFormat::Bgra8,
    );
    let dir = tempfile::tempdir().unwrap();
    let png_path = dir.path().join("nested").join("frame.png");
    encode_bgra_frame(&frame, &png_path).expect("png encode");
    let decoded = image::open(&png_path).expect("decode png").to_rgba8();
    assert_eq!(decoded.dimensions(), (2, 1));
    assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
    assert_eq!(decoded.get_pixel(1, 0).0, [0, 0, 255, 128]);

    let jpeg_path = dir.path().join("frame.jpg");
    encode_bgra_frame(&frame, &jpeg_path).expect("jpeg encode");
    let bytes = std::fs::read(&jpeg_path).unwrap();
    assert!(bytes.starts_with(&[0xFF, 0xD8]));
    assert!(bytes.len() > 16);

    let bad = VideoFrame::new(2, 2, 8, vec![0; 4], crate::frame::PixelFormat::Bgra8);
    assert!(encode_bgra_frame(&bad, &png_path).is_err());
}

#[test]
fn mpv_source_paths() {
    assert_eq!(
        source_to_mpv_path(&MediaSource::LocalPath("/tmp/a b.mp4".into())).unwrap(),
        "file:///tmp/a%20b.mp4"
    );
    assert_eq!(
        source_to_mpv_path(&MediaSource::Uri("https://example.com/a.m3u8".into())).unwrap(),
        "https://example.com/a.m3u8"
    );
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        let path = std::ffi::OsStr::from_bytes(b"/tmp/clip-\xff-? #.mkv");
        assert_eq!(
            source_to_mpv_path(&MediaSource::LocalPath(path.into())).unwrap(),
            "file:///tmp/clip-%FF-%3F%20%23.mkv"
        );
    }
    #[cfg(target_os = "windows")]
    {
        assert_eq!(
            source_to_mpv_path(&MediaSource::LocalPath(std::path::PathBuf::from(
                r"C:\Users\me\clip 1.mp4"
            )))
            .unwrap(),
            "file:///C:/Users/me/clip%201.mp4"
        );
        assert_eq!(
            source_to_mpv_path(&MediaSource::LocalPath(std::path::PathBuf::from(
                r"\\server\share\clip 1.mp4"
            )))
            .unwrap(),
            "file:////server/share/clip%201.mp4"
        );
    }
    assert!(
        source_to_mpv_path(&MediaSource::FileDescriptor {
            fd: 999_999,
            display_name: "x".into()
        })
        .is_err()
    );
}

#[test]
fn phase_6_shader_and_option_helpers() {
    assert_eq!(interpolation_video_sync(true), "display-resample");
    assert_eq!(interpolation_video_sync(false), "audio");
    assert_eq!(interpolation_tscale(), "oversample");
    assert_eq!(
        startup_language_options(" JA, zh,ja ", "zh, CHS"),
        vec![
            ("alang", "ja,zh".to_string()),
            ("slang", "zh,chs".to_string())
        ]
    );
    assert!(startup_language_options("  ", "").is_empty());

    let dir = tempfile::tempdir().unwrap();
    let shader = dir.path().join("test.glsl");
    std::fs::write(&shader, b"//!HOOK MAIN\n").unwrap();
    assert_eq!(
        shader_append_path(&shader).unwrap(),
        shader.to_string_lossy()
    );
    let missing = dir.path().join("missing.hook");
    let message = shader_append_path(&missing).unwrap_err();
    assert!(message.contains("shader file not found"));
    assert!(message.contains("missing.hook"));
}

#[test]
fn engine_config_from_config_copies_phase6_preferences() {
    let mut config = Config::default();
    config.video.deband = true;
    config.video.interpolation = true;
    config.video.active_shaders = vec!["/tmp/a.glsl".into()];
    config.audio.preferred_languages = "ja,en".into();
    config.subtitles.preferred_languages = "zh,en".into();
    let engine = EngineConfig::from_config(&config);
    assert!(engine.video.deband);
    assert!(engine.video.interpolation);
    assert_eq!(engine.video.active_shaders, vec!["/tmp/a.glsl"]);
    assert_eq!(engine.audio.preferred_languages, "ja,en");
    assert_eq!(engine.subtitles.preferred_languages, "zh,en");
}

// --- Video Crop, Export & Danmaku ---

#[test]
fn video_crop_filter_generation_and_composition_labels() {
    assert_eq!(build_video_crop_filter(VideoCropMode::Off), None);

    let auto = build_video_crop_filter(VideoCropMode::AutoDetect).unwrap();
    assert!(auto.starts_with("@lumina_crop:lavfi=[cropdetect="));
    assert!(auto.contains("limit=24"));
    assert!(auto.contains("round=2"));

    let ratio235 = build_video_crop_filter(VideoCropMode::Ratio235).unwrap();
    assert!(ratio235.starts_with("@lumina_crop:lavfi=[crop="));
    assert!(ratio235.contains("235/100"));
    assert!(ratio235.contains("iw-ow"));
    assert!(ratio235.contains("ih-oh"));

    let ratio169 = build_video_crop_filter(VideoCropMode::Ratio169).unwrap();
    assert!(ratio169.contains("16/9"));
    assert!(ratio169.contains("9/16"));
    let ratio43 = build_video_crop_filter(VideoCropMode::Ratio43).unwrap();
    assert!(ratio43.contains("4/3"));
    assert!(ratio43.contains("3/4"));

    let custom = build_video_crop_filter(VideoCropMode::Custom {
        w: 1280,
        h: 720,
        x: 0,
        y: 140,
    })
    .unwrap();
    assert_eq!(custom, "@lumina_crop:lavfi=[crop=w=1280:h=720:x=0:y=140]");
    let zero = build_video_crop_filter(VideoCropMode::Custom {
        w: 0,
        h: 0,
        x: 0,
        y: 0,
    })
    .unwrap();
    assert!(zero.contains("w=1:h=1"));

    // Crop is a labeled vf filter alongside independent flip and rotate labels.
    for filter in [auto, ratio235, ratio169, ratio43, custom] {
        assert!(filter.starts_with("@lumina_crop:"));
        assert_ne!(filter, "@lumina_hflip:hflip");
        assert_ne!(filter, "@lumina_vflip:vflip");
    }
}

#[test]
fn software_rotate_filter_uses_independent_lavfi_label() {
    use lumina_core::VideoRotation;

    assert_eq!(build_software_rotate_filter(VideoRotation::Deg0), None);
    assert_eq!(
        build_software_rotate_filter(VideoRotation::Deg90),
        Some("@lumina_rotate:lavfi=[transpose=1]")
    );
    assert_eq!(
        build_software_rotate_filter(VideoRotation::Deg180),
        Some("@lumina_rotate:lavfi=[hflip,vflip]")
    );
    assert_eq!(
        build_software_rotate_filter(VideoRotation::Deg270),
        Some("@lumina_rotate:lavfi=[transpose=2]")
    );
}

#[test]
fn loadfile_index_arg_matches_mpv_api_version() {
    assert!(!crate::loadfile_uses_index_arg((2 << 16) | 2));
    assert!(crate::loadfile_uses_index_arg((2 << 16) | 3));
    assert!(crate::loadfile_uses_index_arg((2 << 16) | 6));
}

#[test]
fn script_opts_uses_length_prefix_for_commas_and_backslashes() {
    let dir = tempfile::tempdir().unwrap();
    let ytdl = dir.path().join("yt,dl\\path");
    std::fs::write(&ytdl, b"").unwrap();
    let network = NetworkConfig {
        ytdl_enabled: true,
        ytdl_path: Some(ytdl.clone()),
        ..NetworkConfig::default()
    };
    let options = network_options(&network);
    let script_opts = options
        .iter()
        .find(|(name, _)| *name == "script-opts")
        .map(|(_, value)| value.clone())
        .expect("script-opts option");
    let path_string = ytdl.to_string_lossy();
    assert_eq!(
        script_opts,
        format!("ytdl_hook-ytdl_path=%{}%{}", path_string.len(), path_string)
    );
    assert!(
        !options
            .iter()
            .any(|(name, _)| *name == "http-header-fields"),
        "headers must be applied as a node array, not a string option"
    );
}

fn read_keyvalue_map(mpv: &Mpv, property: &str) -> BTreeMap<String, String> {
    let name = CString::new(property).unwrap();
    let mut node = std::mem::MaybeUninit::<sys::mpv_node>::zeroed();
    // SAFETY: valid mpv handle, static property name, and node is owned here.
    let status = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            name.as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            node.as_mut_ptr().cast::<std::ffi::c_void>(),
        )
    };
    assert!(status >= 0, "get_property({property}) failed: {status}");
    let mut node = unsafe { node.assume_init() };
    assert_eq!(node.format, sys::mpv_format_MPV_FORMAT_NODE_MAP);
    let mut map = BTreeMap::new();
    // SAFETY: MPV_FORMAT_NODE_MAP guarantees a valid node list for the node lifetime.
    unsafe {
        let list = &*node.u.list;
        for index in 0..list.num as usize {
            let key_ptr = *list.keys.add(index);
            let value = *list.values.add(index);
            if key_ptr.is_null() || value.format != sys::mpv_format_MPV_FORMAT_STRING {
                continue;
            }
            let key = CStr::from_ptr(key_ptr).to_string_lossy().into_owned();
            let value_ptr = value.u.string;
            if value_ptr.is_null() {
                continue;
            }
            let value = CStr::from_ptr(value_ptr).to_string_lossy().into_owned();
            map.insert(key, value);
        }
        sys::mpv_free_node_contents(&mut node);
    }
    map
}

fn test_mpv() -> Mpv {
    Mpv::with_initializer(|init| {
        init.set_option("config", "no")?;
        init.set_option("terminal", "no")?;
        init.set_option("idle", "yes")?;
        Ok(())
    })
    .expect("create mpv")
}

#[test]
fn ytdl_single_header_and_proxy_round_trip_through_private_config_file() {
    let proxy = "http://user:pass@proxy.example:8080/a,b?x=1=2&p=100%\\z";
    let user_agent = "Lumina,Agent\\1=v%";
    let referrer = "https://ref.example/a,b?q=%20\\";
    let header_value = "a,b=c%20\\d";
    let mut network = NetworkConfig {
        proxy: Some(proxy.into()),
        user_agent: Some(user_agent.into()),
        referrer: Some(referrer.into()),
        ..NetworkConfig::default()
    };
    network.headers.insert("X-One".into(), header_value.into());
    let config = YtdlHeadersConfig::prepare(&network)
        .expect("prepare yt-dlp config")
        .expect("single header with proxy must use a config file");
    let raw = build_ytdl_raw_options_with_headers_config(&network, Some(config.path()));
    assert!(
        !raw.contains("pass"),
        "raw options leaked proxy secret: {raw}"
    );
    assert!(!raw.contains("X-One"), "raw options leaked header: {raw}");
    assert!(!raw.contains("user-agent"));
    let mpv = test_mpv();
    mpv.set_property("ytdl-raw-options", raw.as_str())
        .expect("set ytdl-raw-options");
    let parsed = read_keyvalue_map(&mpv, "ytdl-raw-options");
    assert_eq!(parsed.len(), 1, "parsed={parsed:?}");
    assert_eq!(
        parsed.get("config-locations").map(String::as_str),
        Some(config.path().to_string_lossy().as_ref())
    );
    assert!(!parsed.contains_key("proxy"));
    assert!(!parsed.contains_key("add-headers"));
    let quoted = |value: &str| format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""));
    let content = std::fs::read_to_string(config.path()).expect("yt-dlp config file");
    assert!(content.contains(&format!("--proxy {}", quoted(proxy))));
    assert!(content.contains(&format!("--user-agent {}", quoted(user_agent))));
    assert!(content.contains(&format!("--referer {}", quoted(referrer))));
    let expected_header = format!("X-One: {header_value}");
    assert!(content.contains(&format!("--add-headers {}", quoted(&expected_header))));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(config.path())
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600, "yt-dlp config must be owner-only");
    }
    let config_path = config.path().to_path_buf();
    drop(config);
    assert!(!config_path.exists(), "temp config must be removed on drop");
}

#[test]
fn multiple_ytdl_headers_survive_via_config_file_without_key_collision() {
    let mut network = NetworkConfig {
        ytdl_enabled: true,
        ..NetworkConfig::default()
    };
    network
        .headers
        .insert("Authorization".into(), "Bearer a,b=c\\d".into());
    network.headers.insert("X-Trace".into(), "3%4=5".into());
    let config = YtdlHeadersConfig::prepare(&network)
        .expect("prepare headers config")
        .expect("multiple headers require a config file");
    let raw = build_ytdl_raw_options_with_headers_config(&network, Some(config.path()));
    let mpv = test_mpv();
    mpv.set_property("ytdl-raw-options", raw.as_str())
        .expect("set ytdl-raw-options");
    let parsed = read_keyvalue_map(&mpv, "ytdl-raw-options");
    assert_eq!(parsed.len(), 1, "parsed={parsed:?}");
    assert_eq!(
        parsed.get("config-locations").map(String::as_str),
        Some(config.path().to_string_lossy().as_ref())
    );
    assert!(!parsed.contains_key("add-headers"));
    let content = std::fs::read_to_string(config.path()).expect("headers config file");
    assert_eq!(content.lines().count(), 2);
    assert!(content.contains("--add-headers \"Authorization: Bearer a,b=c\\\\d\""));
    assert!(content.contains("--add-headers \"X-Trace: 3%4=5\""));
    let config_path = config.path().to_path_buf();
    drop(config);
    assert!(
        !config_path.exists(),
        "temp headers config should be removed"
    );
}

#[test]
fn d3d11va_hwdec_apply_sets_copy_back_value_and_reseeks_on_change() {
    use lumina_core::HwDecMode;

    let mpv = test_mpv();
    let mut state = EngineState::new(&EngineConfig::default());
    state.media_loaded = true;
    state.hwdec_mode = HwDecMode::AutoSafe;
    state.last_stats_at = Some(Instant::now());

    let (result, reseeked) = apply_hwdec_mode(&mpv, &mut state, HwDecMode::D3d11va);
    assert!(result.is_ok(), "applying D3d11va must succeed: {result:?}");
    assert!(
        reseeked,
        "changing hwdec to D3d11va must reseek to recreate the decoder"
    );
    assert_eq!(state.hwdec_mode, HwDecMode::D3d11va);
    assert!(state.last_stats_at.is_none());
    assert_eq!(
        mpv.get_property::<String>("hwdec").expect("read hwdec"),
        "d3d11va-copy"
    );

    state.last_stats_at = Some(Instant::now());
    let (result, reseeked) = apply_hwdec_mode(&mpv, &mut state, HwDecMode::D3d11va);
    assert!(result.is_ok());
    assert!(
        !reseeked,
        "reapplying unchanged D3d11va must not issue seek 0 relative"
    );
    assert!(state.last_stats_at.is_some());
    assert_eq!(state.hwdec_mode, HwDecMode::D3d11va);
}

#[test]
fn unchanged_hwdec_mode_skips_reseek_and_only_updates_stats_on_change() {
    use lumina_core::HwDecMode;

    let mpv = test_mpv();
    let mut state = EngineState::new(&EngineConfig::default());
    state.media_loaded = true;
    state.hwdec_mode = HwDecMode::VaApi;
    state.last_stats_at = Some(Instant::now());
    let (result, reseeked) = apply_hwdec_mode(&mpv, &mut state, HwDecMode::VaApi);
    assert!(result.is_ok());
    assert!(!reseeked, "unchanged hwdec must not issue seek 0 relative");
    assert!(state.last_stats_at.is_some());

    let (result, reseeked) = apply_hwdec_mode(&mpv, &mut state, HwDecMode::NvDec);
    assert!(result.is_ok());
    assert!(reseeked, "changed hwdec must reseek to recreate decoder");
    assert!(state.last_stats_at.is_none());
    assert_eq!(state.hwdec_mode, HwDecMode::NvDec);
}

#[test]
fn engine_wake_drain_coalesces_tokens_and_late_callbacks_force_zero_timeout() {
    let (wake_tx, wake_rx) = bounded::<()>(1);
    wake_tx.try_send(()).expect("first wake token");
    assert!(
        wake_tx.try_send(()).is_err(),
        "wake channel coalesces extra tokens"
    );
    drain_wake_tokens(&wake_rx);
    assert!(wake_rx.try_recv().is_err(), "drain empties queued tokens");

    let update_flag = AtomicBool::new(true);
    // The render step swaps the flag before a late render callback fires.
    assert!(update_flag.swap(false, Ordering::SeqCst));
    assert_eq!(
        compute_engine_timeout(false, &update_flag, false, None),
        IDLE_HEARTBEAT
    );
    update_flag.store(true, Ordering::SeqCst);
    wake_tx.try_send(()).expect("late callback token");
    assert_eq!(
        compute_engine_timeout(false, &update_flag, false, None),
        Duration::ZERO,
        "a late callback after the flag swap must force a zero timeout"
    );

    // Even if the next loop start drains the late wake token, the flag stays
    // set so the render step still observes it.
    drain_wake_tokens(&wake_rx);
    assert!(update_flag.swap(false, Ordering::SeqCst));
    assert_eq!(
        compute_engine_timeout(false, &update_flag, false, None),
        IDLE_HEARTBEAT
    );
    assert_eq!(
        compute_engine_timeout(true, &update_flag, false, None),
        Duration::ZERO
    );
    assert!(
        compute_engine_timeout(
            false,
            &update_flag,
            true,
            Some(Instant::now() - PBO_FLUSH_TIMEOUT)
        )
        .is_zero()
    );
}

#[test]
fn audio_device_events_replay_latest_only_without_duplicates() {
    let mpv = test_mpv();
    let mut state = EngineState::new(&EngineConfig::default());
    let hub = EventHub::<PlaybackEvent>::new();
    let early = hub.subscribe();
    refresh_audio_devices(&mpv, &mut state, &hub, true);
    let early_events: Vec<_> = early.try_iter().collect();
    assert_eq!(
        early_events
            .iter()
            .filter(|event| matches!(event, PlaybackEvent::AudioDevicesUpdated { .. }))
            .count(),
        1
    );
    let late = hub.subscribe();
    let late_events: Vec<_> = late.try_iter().collect();
    assert_eq!(
        late_events
            .iter()
            .filter(|event| matches!(event, PlaybackEvent::AudioDevicesUpdated { .. }))
            .count(),
        1,
        "unrelated subscribe-before-refresh ordering must replay the latest device event once"
    );
    refresh_audio_devices(&mpv, &mut state, &hub, false);
    assert!(
        late.try_recv().is_err(),
        "unchanged devices must not publish duplicates"
    );

    let event_a = PlaybackEvent::AudioDevicesUpdated {
        devices: Vec::new(),
        active: "device-a".into(),
    };
    let event_b = PlaybackEvent::AudioDevicesUpdated {
        devices: Vec::new(),
        active: "device-b".into(),
    };
    let latest_hub = EventHub::<PlaybackEvent>::new();
    latest_hub.publish_retained(&event_a);
    latest_hub.publish_retained(&event_b);
    let latest_rx = latest_hub.subscribe();
    let latest_events: Vec<_> = latest_rx.try_iter().collect();
    assert_eq!(latest_events.len(), 1);
    assert!(matches!(
        &latest_events[0],
        PlaybackEvent::AudioDevicesUpdated { active, .. } if active == "device-b"
    ));

    let before_hub = EventHub::<PlaybackEvent>::new();
    let before_rx = before_hub.subscribe();
    before_hub.publish_retained(&event_a);
    let before_events: Vec<_> = before_rx.try_iter().collect();
    assert_eq!(before_events.len(), 1);
    assert!(before_rx.try_recv().is_err());
}

#[test]
fn ytdl_headers_config_creation_is_exclusive_private_and_cleans_partial_files() {
    use std::io::Write as _;

    let dir = tempfile::tempdir().unwrap();
    let existing = dir.path().join("existing.conf");
    std::fs::write(&existing, b"original").unwrap();
    let err =
        YtdlHeadersConfig::create_with_writer(&existing, |file| file.write_all(b"replacement"))
            .expect_err("existing file must not be overwritten");
    assert_eq!(err.kind(), std::io::ErrorKind::AlreadyExists);
    assert_eq!(std::fs::read(&existing).unwrap(), b"original");

    let fresh = dir.path().join("fresh.conf");
    let guard = YtdlHeadersConfig::create_with_writer(&fresh, |file| {
        file.write_all(b"--add-headers \"X-Secret: hidden\"\n")
    })
    .expect("create fresh config");
    assert_eq!(
        std::fs::read_to_string(&fresh).unwrap(),
        "--add-headers \"X-Secret: hidden\"\n"
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(&fresh).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600, "headers config must be owner-only");
    }
    drop(guard);
    assert!(!fresh.exists(), "dropping config must remove the file");

    let partial = dir.path().join("partial.conf");
    let err = YtdlHeadersConfig::create_with_writer(&partial, |file| {
        file.write_all(b"partial secret")?;
        Err(std::io::Error::other("simulated write failure"))
    })
    .expect_err("simulated write failure");
    assert_eq!(err.kind(), std::io::ErrorKind::Other);
    assert!(
        !partial.exists(),
        "failed write must remove the partially created file"
    );
}

#[test]
fn screenshot_temp_path_keeps_extension_for_mpv_format_detection() {
    let target = std::path::Path::new("/tmp/shots/movie.png");
    let temp = temporary_screenshot_path(target);
    assert_eq!(temp.parent(), target.parent());
    assert_eq!(temp.extension().and_then(|ext| ext.to_str()), Some("png"));
    assert_ne!(temp, target);
    assert_ne!(
        temporary_screenshot_path(target),
        temporary_screenshot_path(target)
    );
}

#[test]
fn event_hub_retained_events_replay_to_late_subscribers() {
    let hub = EventHub::<String>::new();
    hub.publish_retained(&"AudioDevicesUpdated".to_string());
    let first = hub.subscribe();
    let second = hub.subscribe();
    assert_eq!(first.try_recv().unwrap(), "AudioDevicesUpdated");
    assert_eq!(second.try_recv().unwrap(), "AudioDevicesUpdated");
    hub.publish_retained(&"Updated".to_string());
    assert_eq!(first.try_recv().unwrap(), "Updated");
}

#[test]
fn subtitle_font_detection_result_is_cached() {
    let key = format!("Lumina Cached Font Test {}", std::process::id());
    let first = detect_subtitle_font(&key);
    if cfg!(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "windows",
        target_os = "macos"
    )) {
        assert!(
            subtitle_font_cache().lock().contains_key(&key),
            "detect_subtitle_font should populate the cache"
        );
    } else {
        // Only platforms with a font probe (Linux fontconfig, Windows GDI,
        // macOS CoreText) cache results; other targets return the trimmed
        // preferred family.
        assert_eq!(first, key.trim());
        assert!(!subtitle_font_cache().lock().contains_key(&key));
    }
    assert_eq!(detect_subtitle_font(&key), first);
    // Remove this test's unique key so the global cache does not leak state
    // into later tests in the same process.
    subtitle_font_cache().lock().remove(&key);
}

#[test]
fn http_header_fields_round_trip_as_node_array() {
    let mpv = Mpv::with_initializer(|init| {
        init.set_option("config", "no")?;
        init.set_option("terminal", "no")?;
        init.set_option("idle", "yes")?;
        Ok(())
    })
    .expect("create mpv");
    let headers = vec![
        "X-Test: a,b\\c".to_string(),
        "Authorization: Bearer x".to_string(),
    ];
    set_http_header_fields(&mpv, &headers).expect("set headers");
    let value = mpv
        .get_property::<String>("http-header-fields")
        .unwrap_or_default();
    assert!(value.contains("X-Test: a,b\\c"), "value={value:?}");
    assert!(value.contains("Authorization: Bearer x"), "value={value:?}");
    set_http_header_fields(&mpv, &[]).expect("clear headers");
    assert_eq!(
        mpv.get_property::<String>("http-header-fields")
            .unwrap_or_default(),
        ""
    );
}

#[test]
fn flag_property_reads_four_byte_mpv_flag() {
    let mpv = Mpv::with_initializer(|init| {
        init.set_option("config", "no")?;
        init.set_option("terminal", "no")?;
        init.set_option("idle", "yes")?;
        Ok(())
    })
    .expect("create mpv");
    assert_eq!(get_flag_property(&mpv, "pause"), Some(false));
    mpv.set_property("pause", true).unwrap();
    assert_eq!(get_flag_property(&mpv, "pause"), Some(true));
    assert_eq!(get_flag_property(&mpv, "lumina-no-such-property"), None);
}

fn with_metadata_map(entries: &[(&[u8], &str)], f: impl FnOnce(&sys::mpv_node_list)) {
    use std::os::raw::{c_char, c_int};

    let keys: Vec<CString> = entries
        .iter()
        .map(|(key, _)| CString::new(*key).unwrap())
        .collect();
    let values: Vec<CString> = entries
        .iter()
        .map(|(_, value)| CString::new(*value).unwrap())
        .collect();
    let mut key_ptrs: Vec<*mut c_char> =
        keys.iter().map(|key| key.as_ptr() as *mut c_char).collect();
    let mut nodes: Vec<sys::mpv_node> = values
        .iter()
        .map(|value| sys::mpv_node {
            u: sys::mpv_node__bindgen_ty_1 {
                string: value.as_ptr() as *mut c_char,
            },
            format: sys::mpv_format_MPV_FORMAT_STRING,
        })
        .collect();
    let list = sys::mpv_node_list {
        num: entries.len() as c_int,
        values: nodes.as_mut_ptr(),
        keys: key_ptrs.as_mut_ptr(),
    };
    f(&list);
}

#[test]
fn node_map_get_skips_non_utf8_keys_instead_of_aborting_lookup() {
    with_metadata_map(
        &[(b"\xffbad-key", "ignored"), (b"Album", "Station Album")],
        |list| {
            let node = unsafe { node_map_get(list, "Album") }.expect("later key must be found");
            assert_eq!(node.format, sys::mpv_format_MPV_FORMAT_STRING);
            let ci = unsafe { node_map_get_case_insensitive(list, "album") }
                .expect("case-insensitive lookup must skip invalid UTF-8 keys");
            assert_eq!(ci.format, sys::mpv_format_MPV_FORMAT_STRING);
            assert!(unsafe { node_map_get(list, "Missing") }.is_none());
        },
    );
}

#[test]
fn metadata_map_parses_container_and_icy_fields_case_insensitively() {
    with_metadata_map(
        &[
            (b"\xffinvalid", "ignored"),
            (b"ARTIST", "  Radio Artist  "),
            (b"Album", "Station Album"),
            (b"icy-title", "Live Song"),
            (b"icy-name", "Station Name"),
        ],
        |list| {
            let parsed = unsafe { parse_metadata_map(list) };
            assert_eq!(
                parsed,
                ParsedMetadata {
                    title: Some("Live Song".into()),
                    artist: Some("Radio Artist".into()),
                    album: Some("Station Album".into()),
                }
            );
        },
    );

    with_metadata_map(
        &[
            (b"album_artist", "Fallback Artist"),
            (b"TITLE", "Static Station Title"),
            (b"icy-title", "Live ICY Title"),
            (b"ICY-NAME", "Ignored Station"),
        ],
        |list| {
            let parsed = unsafe { parse_metadata_map(list) };
            assert_eq!(
                parsed,
                ParsedMetadata {
                    title: Some("Live ICY Title".into()),
                    artist: Some("Fallback Artist".into()),
                    album: None,
                }
            );
        },
    );

    with_metadata_map(
        &[
            (b"TITLE", "Static Container Title"),
            (b"ICY-NAME", "Station"),
        ],
        |list| {
            let parsed = unsafe { parse_metadata_map(list) };
            assert_eq!(parsed.title.as_deref(), Some("Static Container Title"));
        },
    );

    with_metadata_map(&[(b"Icy-Title", "Only ICY Title")], |list| {
        let parsed = unsafe { parse_metadata_map(list) };
        assert_eq!(
            parsed,
            ParsedMetadata {
                title: Some("Only ICY Title".into()),
                artist: None,
                album: None,
            }
        );
    });

    with_metadata_map(&[(b"ICY-Name", "Only Station")], |list| {
        let parsed = unsafe { parse_metadata_map(list) };
        assert_eq!(parsed.title.as_deref(), Some("Only Station"));
    });
}

fn send_metadata_node(
    mpv: &Mpv,
    state: &mut EngineState,
    hub: &EventHub<PlaybackEvent>,
    entries: &[(&[u8], &str)],
) {
    with_metadata_map(entries, |list| {
        let mut node = sys::mpv_node {
            u: sys::mpv_node__bindgen_ty_1 {
                list: list as *const sys::mpv_node_list as *mut sys::mpv_node_list,
            },
            format: sys::mpv_format_MPV_FORMAT_NODE_MAP,
        };
        let property = sys::mpv_event_property {
            name: c"metadata".as_ptr(),
            format: sys::mpv_format_MPV_FORMAT_NODE,
            data: (&mut node as *mut sys::mpv_node).cast(),
        };
        handle_property_change(mpv, state, &property, OBS_METADATA, hub);
    });
}

#[test]
fn live_icy_title_changes_and_metadata_clear_emit_once() {
    let mpv = test_mpv();
    let mut state = EngineState::new(&EngineConfig::default());
    state.media_loaded = true;
    let hub = EventHub::new();
    let events = hub.subscribe();

    send_metadata_node(
        &mpv,
        &mut state,
        &hub,
        &[
            (b"TITLE", "Static Station"),
            (b"icy-title", "Song A"),
            (b"artist", "Artist A"),
            (b"album", "Album A"),
        ],
    );
    assert_eq!(
        events.try_recv().expect("initial metadata update"),
        PlaybackEvent::MetadataUpdated {
            title: Some("Song A".into()),
            artist: Some("Artist A".into()),
            album: Some("Album A".into()),
        }
    );

    // Identical metadata maps must not emit duplicate events.
    send_metadata_node(
        &mpv,
        &mut state,
        &hub,
        &[
            (b"TITLE", "Static Station"),
            (b"icy-title", "Song A"),
            (b"artist", "Artist A"),
            (b"album", "Album A"),
        ],
    );
    assert!(events.try_recv().is_err());

    // A live icy-title change surfaces even while the static title is unchanged.
    send_metadata_node(
        &mpv,
        &mut state,
        &hub,
        &[
            (b"TITLE", "Static Station"),
            (b"icy-title", "Song B"),
            (b"artist", "Artist A"),
            (b"album", "Album A"),
        ],
    );
    assert_eq!(
        events.try_recv().expect("live icy-title update"),
        PlaybackEvent::MetadataUpdated {
            title: Some("Song B".into()),
            artist: Some("Artist A".into()),
            album: Some("Album A".into()),
        }
    );

    // Removing the live title falls back to the static title and clears tags.
    send_metadata_node(&mpv, &mut state, &hub, &[(b"TITLE", "Static Station")]);
    assert_eq!(
        events.try_recv().expect("static title fallback"),
        PlaybackEvent::MetadataUpdated {
            title: Some("Static Station".into()),
            artist: None,
            album: None,
        }
    );

    // An empty map clears all metadata and repeated clears stay silent.
    send_metadata_node(&mpv, &mut state, &hub, &[]);
    assert_eq!(
        events.try_recv().expect("metadata clear"),
        PlaybackEvent::MetadataUpdated {
            title: None,
            artist: None,
            album: None,
        }
    );
    send_metadata_node(&mpv, &mut state, &hub, &[]);

    // MPV_FORMAT_NONE (property unavailable) also clears and does not duplicate.
    let unavailable = sys::mpv_event_property {
        name: c"metadata".as_ptr(),
        format: sys::mpv_format_MPV_FORMAT_NONE,
        data: std::ptr::null_mut(),
    };
    handle_property_change(&mpv, &mut state, &unavailable, OBS_METADATA, &hub);
    assert!(events.try_recv().is_err());

    send_metadata_node(
        &mpv,
        &mut state,
        &hub,
        &[(b"icy-title", "Song C"), (b"artist", "Artist C")],
    );
    assert_eq!(
        events.try_recv().expect("metadata after clear"),
        PlaybackEvent::MetadataUpdated {
            title: Some("Song C".into()),
            artist: Some("Artist C".into()),
            album: None,
        }
    );

    // Clear once more via property-unavailable and consume the emitted event.
    handle_property_change(&mpv, &mut state, &unavailable, OBS_METADATA, &hub);
    assert_eq!(
        events.try_recv().expect("property unavailable clear"),
        PlaybackEvent::MetadataUpdated {
            title: None,
            artist: None,
            album: None,
        }
    );
}

#[test]
fn end_file_error_runs_cleanup_and_publishes_error_events() {
    let hub = EventHub::new();
    let events = hub.subscribe();
    let mut state = EngineState::new(&EngineConfig::default());
    state.media_loaded = true;
    state.has_video = true;
    state.eof_emitted = true;
    state.force_redraw = true;
    state.buffering = true;
    state.buffering_percent = Some(50);

    handle_end_file(
        &mut state,
        sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR,
        sys::mpv_error_MPV_ERROR_LOADING_FAILED,
        &hub,
    );

    assert!(!state.media_loaded);
    assert!(!state.has_video);
    assert!(!state.eof_emitted);
    assert!(!state.force_redraw);
    assert!(!state.buffering);
    assert_eq!(state.buffering_percent, None);

    let published: Vec<_> = events.try_iter().collect();
    assert!(published.iter().any(|event| matches!(
        event,
        PlaybackEvent::EndOfFile {
            reason: EofReason::Error
        }
    )));
    let error_message = published
        .iter()
        .find_map(|event| match event {
            PlaybackEvent::Error(message) => Some(message.as_str()),
            _ => None,
        })
        .expect("PlaybackEvent::Error for END_FILE error");
    assert!(
        error_message.contains(sys::mpv_error_str(sys::mpv_error_MPV_ERROR_LOADING_FAILED)),
        "error message should include mpv error text: {error_message:?}"
    );
}

#[test]
fn end_file_stop_cleans_state_without_error_event() {
    let hub = EventHub::new();
    let events = hub.subscribe();
    let mut state = EngineState::new(&EngineConfig::default());
    state.media_loaded = true;
    state.has_video = true;
    state.buffering = true;

    handle_end_file(
        &mut state,
        sys::mpv_end_file_reason_MPV_END_FILE_REASON_STOP,
        0,
        &hub,
    );

    assert!(!state.media_loaded);
    assert!(!state.has_video);
    assert!(!state.buffering);
    let published: Vec<_> = events.try_iter().collect();
    assert!(published.iter().any(|event| matches!(
        event,
        PlaybackEvent::EndOfFile {
            reason: EofReason::Stopped
        }
    )));
    assert!(
        !published
            .iter()
            .any(|event| matches!(event, PlaybackEvent::Error(_)))
    );
}

#[test]
fn stale_mpv_events_are_dropped_until_expected_start_file() {
    use std::os::raw::c_void;

    let mut state = EngineState::new(&EngineConfig::default());
    state.awaiting_start_entry_id = Some(2);
    let mut start_old = sys::mpv_event_start_file {
        playlist_entry_id: 1,
    };
    let mut event = sys::mpv_event {
        event_id: sys::mpv_event_id_MPV_EVENT_START_FILE,
        error: 0,
        reply_userdata: 0,
        data: (&mut start_old as *mut sys::mpv_event_start_file).cast::<c_void>(),
    };
    assert!(!accept_mpv_event(&mut state, &event));
    assert_eq!(state.awaiting_start_entry_id, Some(2));

    let mut end_old = sys::mpv_event_end_file {
        reason: sys::mpv_end_file_reason_MPV_END_FILE_REASON_STOP,
        error: 0,
        playlist_entry_id: 1,
        playlist_insert_id: 0,
        playlist_insert_num_entries: 0,
    };
    event.event_id = sys::mpv_event_id_MPV_EVENT_END_FILE;
    event.data = (&mut end_old as *mut sys::mpv_event_end_file).cast::<c_void>();
    assert!(!accept_mpv_event(&mut state, &event));
    assert_eq!(state.awaiting_start_entry_id, Some(2));

    // A redirect from the expected entry follows the inserted entry id.
    let mut redirect = sys::mpv_event_end_file {
        reason: sys::mpv_end_file_reason_MPV_END_FILE_REASON_REDIRECT,
        error: 0,
        playlist_entry_id: 2,
        playlist_insert_id: 5,
        playlist_insert_num_entries: 1,
    };
    event.data = (&mut redirect as *mut sys::mpv_event_end_file).cast::<c_void>();
    assert!(!accept_mpv_event(&mut state, &event));
    assert_eq!(state.awaiting_start_entry_id, Some(5));

    let mut start_new = sys::mpv_event_start_file {
        playlist_entry_id: 5,
    };
    event.event_id = sys::mpv_event_id_MPV_EVENT_START_FILE;
    event.data = (&mut start_new as *mut sys::mpv_event_start_file).cast::<c_void>();
    assert!(!accept_mpv_event(&mut state, &event));
    assert_eq!(state.awaiting_start_entry_id, None);

    event.event_id = sys::mpv_event_id_MPV_EVENT_FILE_LOADED;
    event.data = std::ptr::null_mut();
    assert!(accept_mpv_event(&mut state, &event));

    state.discard_events_until_load = true;
    assert!(!accept_mpv_event(&mut state, &event));
}

#[test]
fn live_subtitle_cue_updates_defer_until_flush_and_sanitize_timings() {
    let hub = EventHub::new();
    let events = hub.subscribe();
    let mut state = EngineState::new(&EngineConfig::default());
    assert!(!state.live_subtitle_dirty);
    state.media_loaded = true;

    state.set_live_subtitle_text(Some("Hello".into()));
    state.set_live_subtitle_start(Some(1.0));
    state.set_live_subtitle_end(Some(2.5));
    assert!(
        events.try_iter().next().is_none(),
        "subtitle property setters must not publish before drain flush"
    );
    state.flush_live_subtitle_cue(&hub);
    let published: Vec<_> = events.try_iter().collect();
    assert_eq!(
        published,
        vec![PlaybackEvent::ActiveSubtitleCueChanged {
            text: Some("Hello".into()),
            start_secs: Some(1.0),
            end_secs: Some(2.5),
        }]
    );
    // A clean flush is a no-op.
    state.flush_live_subtitle_cue(&hub);
    assert!(events.try_iter().next().is_none());

    // Invalid timings are normalized away instead of being emitted.
    state.set_live_subtitle_end(Some(f64::NAN));
    state.flush_live_subtitle_cue(&hub);
    let last = events.try_iter().last().expect("invalid timing change");
    assert_eq!(
        last,
        PlaybackEvent::ActiveSubtitleCueChanged {
            text: Some("Hello".into()),
            start_secs: None,
            end_secs: None,
        }
    );
    // end <= start and non-finite values never produce a valid interval.
    state.set_live_subtitle_end(Some(1.0));
    state.set_live_subtitle_start(Some(f64::INFINITY));
    state.flush_live_subtitle_cue(&hub);
    assert!(events.try_iter().last().is_none());
    state.set_live_subtitle_start(Some(2.0));
    state.set_live_subtitle_end(Some(2.0));
    state.flush_live_subtitle_cue(&hub);
    assert!(events.try_iter().all(|event| !matches!(
        event,
        PlaybackEvent::ActiveSubtitleCueChanged {
            start_secs: Some(_),
            end_secs: Some(_),
            ..
        }
    )));

    // Timing-only support: no text but a valid cue interval is still emitted.
    state.set_live_subtitle_text(None);
    state.set_live_subtitle_start(Some(2.0));
    state.set_live_subtitle_end(Some(3.0));
    state.flush_live_subtitle_cue(&hub);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![PlaybackEvent::ActiveSubtitleCueChanged {
            text: None,
            start_secs: Some(2.0),
            end_secs: Some(3.0),
        }]
    );

    // Repeated identical text with changed timestamps still publishes.
    state.set_live_subtitle_text(Some("Hello".into()));
    state.set_live_subtitle_start(Some(1.0));
    state.set_live_subtitle_end(Some(2.0));
    state.flush_live_subtitle_cue(&hub);
    let _: Vec<_> = events.try_iter().collect();
    state.set_live_subtitle_text(Some("Hello".into()));
    state.set_live_subtitle_end(Some(4.0));
    state.set_live_subtitle_start(Some(2.0));
    state.flush_live_subtitle_cue(&hub);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![PlaybackEvent::ActiveSubtitleCueChanged {
            text: Some("Hello".into()),
            start_secs: Some(2.0),
            end_secs: Some(4.0),
        }]
    );

    // Clearing emits a single empty cue event.
    state.clear_live_subtitle_cue(&hub);
    let last = events.try_iter().last().expect("clear event");
    assert_eq!(
        last,
        PlaybackEvent::ActiveSubtitleCueChanged {
            text: None,
            start_secs: None,
            end_secs: None,
        }
    );
    state.clear_live_subtitle_cue(&hub);
    assert!(events.try_iter().last().is_none());
}

#[test]
fn reordered_adjacent_live_subtitle_updates_publish_only_coherent_cue() {
    let hub = EventHub::new();
    let events = hub.subscribe();
    let mut state = EngineState::new(&EngineConfig::default());
    state.media_loaded = true;

    // Cue A=[1,2] published.
    state.set_live_subtitle_text(Some("A".into()));
    state.set_live_subtitle_start(Some(1.0));
    state.set_live_subtitle_end(Some(2.0));
    state.flush_live_subtitle_cue(&hub);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![PlaybackEvent::ActiveSubtitleCueChanged {
            text: Some("A".into()),
            start_secs: Some(1.0),
            end_secs: Some(2.0),
        }]
    );

    // Adjacent cue B=[2,4] arrives with end first: no [1,4] snapshot leaks.
    state.set_live_subtitle_end(Some(4.0));
    assert!(events.try_iter().next().is_none());
    state.set_live_subtitle_text(Some("B".into()));
    assert!(events.try_iter().next().is_none());
    state.set_live_subtitle_start(Some(2.0));
    assert!(events.try_iter().next().is_none());
    state.flush_live_subtitle_cue(&hub);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![PlaybackEvent::ActiveSubtitleCueChanged {
            text: Some("B".into()),
            start_secs: Some(2.0),
            end_secs: Some(4.0),
        }]
    );

    // Next adjacent cue C=[4,6] arrives text first: no B text with C timing
    // or C text with B timing leaks.
    state.set_live_subtitle_text(Some("C".into()));
    assert!(events.try_iter().next().is_none());
    state.set_live_subtitle_end(Some(6.0));
    assert!(events.try_iter().next().is_none());
    state.set_live_subtitle_start(Some(4.0));
    assert!(events.try_iter().next().is_none());
    state.flush_live_subtitle_cue(&hub);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![PlaybackEvent::ActiveSubtitleCueChanged {
            text: Some("C".into()),
            start_secs: Some(4.0),
            end_secs: Some(6.0),
        }]
    );
}

#[test]
fn gap_clear_and_recovery_live_subtitle_updates_coalesce() {
    let hub = EventHub::new();
    let events = hub.subscribe();
    let mut state = EngineState::new(&EngineConfig::default());
    state.media_loaded = true;

    state.set_live_subtitle_text(Some("Gap".into()));
    state.set_live_subtitle_start(Some(1.0));
    state.set_live_subtitle_end(Some(2.0));
    state.flush_live_subtitle_cue(&hub);
    let _: Vec<_> = events.try_iter().collect();

    // Gap clear arrives reordered: only one empty cue event on flush.
    state.set_live_subtitle_end(None);
    state.set_live_subtitle_text(None);
    state.set_live_subtitle_start(None);
    assert!(events.try_iter().next().is_none());
    state.flush_live_subtitle_cue(&hub);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![PlaybackEvent::ActiveSubtitleCueChanged {
            text: None,
            start_secs: None,
            end_secs: None,
        }]
    );
    state.flush_live_subtitle_cue(&hub);
    assert!(events.try_iter().next().is_none());

    // Recovery cue arrives in another order and publishes one coherent cue.
    state.set_live_subtitle_start(Some(5.0));
    state.set_live_subtitle_text(Some("Back".into()));
    state.set_live_subtitle_end(Some(7.0));
    assert!(events.try_iter().next().is_none());
    state.flush_live_subtitle_cue(&hub);
    assert_eq!(
        events.try_iter().collect::<Vec<_>>(),
        vec![PlaybackEvent::ActiveSubtitleCueChanged {
            text: Some("Back".into()),
            start_secs: Some(5.0),
            end_secs: Some(7.0),
        }]
    );
}

#[test]
fn end_file_clears_live_subtitle_cue_before_end_event() {
    let hub = EventHub::new();
    let events = hub.subscribe();
    let mut state = EngineState::new(&EngineConfig::default());
    state.media_loaded = true;
    state.set_live_subtitle_text(Some("Line".into()));
    state.set_live_subtitle_start(Some(1.0));
    state.set_live_subtitle_end(Some(2.0));
    state.flush_live_subtitle_cue(&hub);
    let _: Vec<_> = events.try_iter().collect();

    handle_end_file(
        &mut state,
        sys::mpv_end_file_reason_MPV_END_FILE_REASON_STOP,
        0,
        &hub,
    );
    let published: Vec<_> = events.try_iter().collect();
    assert!(published.iter().any(|event| matches!(
        event,
        PlaybackEvent::ActiveSubtitleCueChanged {
            text: None,
            start_secs: None,
            end_secs: None,
        }
    )));
    assert!(published.iter().any(|event| matches!(
        event,
        PlaybackEvent::EndOfFile {
            reason: EofReason::Stopped
        }
    )));
}
