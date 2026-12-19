//! Guards the iOS capability matrix against drift from the Swift host.
//!
//! Every command advertised in `supported_commands` and every true capability
//! flag must map to an op kind with a concrete (non-warning/no-op) handler case
//! in `ios/LuminaPlayer/Player/AVPlayerHost.swift`. Capabilities advertised as
//! `false` must stay absent from `playbackCapabilities.features` and must not
//! keep their commands in `supported_commands`.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use lumina_backend_ios::{CommandKind, IosBackend};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

fn swift_host_path() -> PathBuf {
    repo_root().join("ios/LuminaPlayer/Player/AVPlayerHost.swift")
}

fn swift_host_source() -> String {
    let path = swift_host_path();
    fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
}

/// Parse the top-level `case .<opName>` arms of `execute(_ op: BridgeOp)` and
/// return each case body keyed by op name.
fn swift_execute_cases(source: &str) -> BTreeMap<String, String> {
    let function_start = source
        .find("func execute(_ op: BridgeOp) {")
        .expect("AVPlayerHost.swift must define execute(_ op: BridgeOp)");
    let remainder = &source[function_start..];
    let open = remainder
        .find('{')
        .expect("execute function must have an opening brace");
    let mut depth = 0usize;
    let mut close = None;
    for (offset, ch) in remainder[open..].char_indices() {
        match ch {
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    close = Some(open + offset);
                    break;
                }
            }
            _ => {}
        }
    }
    let close = close.expect("execute function body must be balanced");
    let body = &remainder[open + 1..close];

    let mut cases: BTreeMap<String, String> = BTreeMap::new();
    let mut current: Option<(String, String)> = None;
    for line in body.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("case .") {
            if let Some((name, handler)) = current.take() {
                cases.insert(name, handler);
            }
            let name: String = rest
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .collect();
            assert!(
                !name.is_empty(),
                "failed to parse Swift case line: {trimmed}"
            );
            current = Some((name, String::new()));
        } else if let Some((_, handler)) = current.as_mut()
            && !trimmed.is_empty()
            && trimmed != "}"
        {
            handler.push_str(trimmed);
            handler.push('\n');
        }
    }
    if let Some((name, handler)) = current {
        cases.insert(name, handler);
    }
    assert!(
        !cases.is_empty(),
        "no switch cases parsed from AVPlayerHost.execute"
    );
    cases
}

/// Swift `BridgeOpKind` handler cases in `AVPlayerHost.execute` enqueued for
/// each command kind. `SetHwDecMode` is an advisory command accepted without a
/// host op; `SetVideoTransform` and `SetVideoAdjustments` have no Swift handler
/// case (they decode as `.unsupported`) and are pinned by the false-capability
/// checks below.
fn command_handler_cases(kind: CommandKind) -> &'static [&'static str] {
    match kind {
        CommandKind::Load => &["load"],
        CommandKind::Play => &["play"],
        CommandKind::Pause => &["pause"],
        CommandKind::TogglePause => &["play", "pause"],
        CommandKind::Stop => &["stop"],
        CommandKind::SeekAbsolute | CommandKind::SeekRelative => &["seek"],
        CommandKind::SetVolume => &["setVolume"],
        CommandKind::SetMute => &["setMute"],
        CommandKind::SetSpeed => &["setSpeed"],
        CommandKind::SetAudioTrack => &["setAudioTrack"],
        CommandKind::SetSubtitleTrack => &["setSubtitleTrack"],
        CommandKind::ResizeViewport => &["setViewport"],
        CommandKind::SetHwDecMode => &[],
        CommandKind::SetAbLoop => &["setAbLoop"],
        CommandKind::SeekChapter => &["seekChapter"],
        CommandKind::TakeScreenshot => &["takeScreenshot"],
        CommandKind::AddExternalSubtitle => &["addExternalSubtitle"],
        CommandKind::SetVideoTransform => &["setVideoTransform"],
        CommandKind::SetVideoAdjustments => &["setVideoAdjustments"],
    }
}

fn assert_concrete_handler(cases: &BTreeMap<String, String>, op_name: &str) {
    let body = cases.get(op_name).unwrap_or_else(|| {
        panic!(
            "advertised op '{op_name}' has no Swift execute case; parsed cases: {:?}",
            cases.keys().collect::<Vec<_>>()
        )
    });
    assert!(
        !body.trim().is_empty(),
        "advertised op '{op_name}' has an empty Swift handler"
    );
    assert!(
        !body.contains("sendWarning("),
        "advertised op '{op_name}' is only a warning stub: {body}"
    );
    assert!(
        !body.contains("screenshot_failed"),
        "advertised op '{op_name}' is only a screenshot failure stub: {body}"
    );
}

struct CapabilityFlag {
    name: &'static str,
    value: bool,
    generic_features: &'static [&'static str],
    commands: &'static [CommandKind],
}

/// Capability flags currently advertised as supported. Each maps to the
/// generic feature(s) it projects and the command(s)/op handler(s) it exposes.
fn true_flags(capabilities: &lumina_backend_ios::IosCapabilities) -> [CapabilityFlag; 6] {
    [
        CapabilityFlag {
            name: "supports_local_playback",
            value: capabilities.supports_local_playback,
            generic_features: &["local_path_source"],
            commands: &[CommandKind::Load],
        },
        CapabilityFlag {
            name: "supports_network",
            value: capabilities.supports_network,
            generic_features: &["network_uri_source"],
            commands: &[CommandKind::Load],
        },
        CapabilityFlag {
            name: "supports_direct_url",
            value: capabilities.supports_direct_url,
            generic_features: &["network_uri_source"],
            commands: &[CommandKind::Load],
        },
        CapabilityFlag {
            name: "supports_surface",
            value: capabilities.supports_surface,
            generic_features: &[],
            commands: &[CommandKind::ResizeViewport],
        },
        CapabilityFlag {
            name: "supports_track_select",
            value: capabilities.supports_track_select,
            generic_features: &["audio_track_selection", "subtitle_track_selection"],
            commands: &[CommandKind::SetAudioTrack, CommandKind::SetSubtitleTrack],
        },
        CapabilityFlag {
            name: "supports_ab_loop",
            value: capabilities.supports_ab_loop,
            generic_features: &["ab_loop"],
            commands: &[CommandKind::SetAbLoop],
        },
    ]
}

/// Capability flags advertised as unsupported (including the host features
/// downgraded until Swift implements them). Their generic features and
/// commands must stay absent.
fn false_flags(capabilities: &lumina_backend_ios::IosCapabilities) -> Vec<CapabilityFlag> {
    vec![
        CapabilityFlag {
            name: "supports_background_audio",
            value: capabilities.supports_background_audio,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_picture_in_picture",
            value: capabilities.supports_picture_in_picture,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_external_subtitle",
            value: capabilities.supports_external_subtitle,
            generic_features: &["external_subtitles"],
            commands: &[CommandKind::AddExternalSubtitle],
        },
        CapabilityFlag {
            name: "supports_chapters",
            value: capabilities.supports_chapters,
            generic_features: &["chapters"],
            commands: &[CommandKind::SeekChapter],
        },
        CapabilityFlag {
            name: "supports_screenshot",
            value: capabilities.supports_screenshot,
            generic_features: &["screenshot"],
            commands: &[CommandKind::TakeScreenshot],
        },
        CapabilityFlag {
            name: "supports_video_transform",
            value: capabilities.supports_video_transform,
            generic_features: &["video_transform"],
            commands: &[CommandKind::SetVideoTransform],
        },
        CapabilityFlag {
            name: "supports_video_adjustments",
            value: capabilities.supports_video_adjustments,
            generic_features: &["video_adjustments"],
            commands: &[CommandKind::SetVideoAdjustments],
        },
        CapabilityFlag {
            name: "supports_stats",
            value: capabilities.supports_stats,
            generic_features: &["stats"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_custom_headers",
            value: capabilities.supports_custom_headers,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_fd",
            value: capabilities.supports_fd,
            generic_features: &["file_descriptor_source"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_ass_styling",
            value: capabilities.supports_ass_styling,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_dual_subtitles",
            value: capabilities.supports_dual_subtitles,
            generic_features: &["secondary_subtitle"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_subtitle_delay",
            value: capabilities.supports_subtitle_delay,
            generic_features: &["subtitle_delay"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_subtitle_style",
            value: capabilities.supports_subtitle_style,
            generic_features: &["subtitle_style"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_frame_step",
            value: capabilities.supports_frame_step,
            generic_features: &["frame_step"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_video_crop",
            value: capabilities.supports_video_crop,
            generic_features: &["video_crop"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_deinterlace",
            value: capabilities.supports_deinterlace,
            generic_features: &["deinterlace"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_tone_mapping_modes",
            value: capabilities.supports_tone_mapping_modes,
            generic_features: &["tone_mapping"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_deband",
            value: capabilities.supports_deband,
            generic_features: &["deband"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_interpolation",
            value: capabilities.supports_interpolation,
            generic_features: &["interpolation"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_glsl_shaders",
            value: capabilities.supports_glsl_shaders,
            generic_features: &["glsl_shaders"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_audio_delay",
            value: capabilities.supports_audio_delay,
            generic_features: &["audio_delay"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_audio_eq",
            value: capabilities.supports_audio_eq,
            generic_features: &["audio_equalizer"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_audio_normalization",
            value: capabilities.supports_audio_normalization,
            generic_features: &["audio_normalization"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_replaygain",
            value: capabilities.supports_replaygain,
            generic_features: &["replay_gain"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_gapless",
            value: capabilities.supports_gapless,
            generic_features: &["gapless_audio"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_channel_mix",
            value: capabilities.supports_channel_mix,
            generic_features: &["audio_channel_mix"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_visualizer",
            value: capabilities.supports_visualizer,
            generic_features: &["visualizer"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_audio_devices",
            value: capabilities.supports_audio_devices,
            generic_features: &["audio_devices"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_network_config",
            value: capabilities.supports_network_config,
            generic_features: &["network_config"],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_ytdl",
            value: capabilities.supports_ytdl,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_ffmpeg",
            value: capabilities.supports_ffmpeg,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_embedded_subtitle_extraction",
            value: capabilities.supports_embedded_subtitle_extraction,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_hwdec_control",
            value: capabilities.supports_hwdec_control,
            generic_features: &[],
            commands: &[],
        },
    ]
}

#[test]
fn advertised_capabilities_match_swift_host_handlers() {
    let capabilities = IosBackend::capabilities();
    let source = swift_host_source();
    let cases = swift_execute_cases(&source);

    let supported_commands = &capabilities.supported_commands;
    let generic_features: Vec<&str> = capabilities
        .playback_capabilities
        .features
        .iter()
        .map(|feature| feature.as_str())
        .collect();

    // Both capability views must be derived from the same flag source.
    assert_eq!(
        capabilities.playback_capabilities,
        capabilities.shared_playback_capabilities()
    );

    // Every advertised command maps to an op kind with a concrete Swift case.
    for command in supported_commands {
        for case_name in command_handler_cases(*command) {
            assert_concrete_handler(&cases, case_name);
        }
    }

    // True capability flags advertise their generic feature(s) and commands,
    // and those commands have concrete Swift handlers.
    for flag in true_flags(&capabilities) {
        assert!(flag.value, "{} must be advertised as true", flag.name);
        for feature in flag.generic_features {
            assert!(
                generic_features.contains(feature),
                "{} is true but generic feature {feature} is missing",
                flag.name
            );
        }
        for command in flag.commands {
            assert!(
                supported_commands.contains(command),
                "{} is true but command {command:?} is missing from supported_commands",
                flag.name
            );
            for case_name in command_handler_cases(*command) {
                assert_concrete_handler(&cases, case_name);
            }
        }
    }

    // False capability flags must not leak into the generic feature list or
    // supported command list.
    for flag in false_flags(&capabilities) {
        assert!(!flag.value, "{} must be advertised as false", flag.name);
        for feature in flag.generic_features {
            assert!(
                !generic_features.contains(feature),
                "{} is false but generic feature {feature} is still advertised",
                flag.name
            );
        }
        for command in flag.commands {
            assert!(
                !supported_commands.contains(command),
                "{} is false but command {command:?} is still advertised",
                flag.name
            );
        }
    }
}
