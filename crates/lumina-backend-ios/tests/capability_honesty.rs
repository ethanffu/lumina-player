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

fn read_repo_file(relative: &str) -> String {
    let path = repo_root().join(relative);
    // Normalize CRLF checkouts (Windows) so Swift-source marker checks are
    // platform-independent.
    fs::read_to_string(&path)
        .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
        .replace("\r\n", "\n")
}

fn snake_to_camel_case(value: &str) -> String {
    let mut out = String::new();
    for (index, part) in value.split('_').enumerate() {
        if index == 0 {
            out.push_str(part);
        } else {
            let mut chars = part.chars();
            if let Some(first) = chars.next() {
                out.extend(first.to_uppercase());
                out.push_str(chars.as_str());
            }
        }
    }
    out
}

fn unescape_prism_field(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn parse_prism_catalog() -> BTreeMap<String, (String, String)> {
    let text = read_repo_file("crates/lumina-ui/assets/i18n_catalog.tsv");
    let mut map = BTreeMap::new();
    for line in text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 4 {
            continue;
        }
        map.insert(
            fields[0].to_string(),
            (
                unescape_prism_field(fields[2]),
                unescape_prism_field(fields[3]),
            ),
        );
    }
    map
}

fn collect_swift_files(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_swift_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "swift") {
            out.push(path);
        }
    }
}

fn swift_quoted_literals(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '"' {
            continue;
        }
        let mut literal = String::new();
        let mut escaped = false;
        for inner in chars.by_ref() {
            if escaped {
                literal.push(inner);
                escaped = false;
                continue;
            }
            if inner == '\\' {
                escaped = true;
                continue;
            }
            if inner == '"' {
                break;
            }
            literal.push(inner);
        }
        out.push(literal);
    }
    out
}

fn unescape_swift_literal(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch != '\\' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some('"') => out.push('"'),
            Some('\\') => out.push('\\'),
            Some(other) => {
                out.push('\\');
                out.push(other);
            }
            None => out.push('\\'),
        }
    }
    out
}

fn extract_swift_quoted<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let start = line.find(marker)? + marker.len();
    let rest = &line[start..];
    let mut escaped = false;
    let mut end = None;
    for (index, ch) in rest.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            end = Some(index);
            break;
        }
    }
    end.map(|end| &rest[..end])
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
        // Style is applied from the additive snapshot; the host renders the
        // styled overlay from snapshot.subtitle_style without a separate op.
        CommandKind::UpdateSubtitleStyle => &[],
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
    // Downgraded/unimplemented handlers must not be advertised as concrete
    // (PR #118 Low finding): reject success-style no-op/stub bodies too.
    for marker in ["not implemented", "is ignored", "unsupported"] {
        assert!(
            !body.contains(marker),
            "advertised op '{op_name}' is a degraded stub containing '{marker}': {body}"
        );
    }
}

struct CapabilityFlag {
    name: &'static str,
    value: bool,
    generic_features: &'static [&'static str],
    commands: &'static [CommandKind],
}

/// Capability flags currently advertised as supported. Each maps to the
/// generic feature(s) it projects and the command(s)/op handler(s) it exposes.
fn true_flags(capabilities: &lumina_backend_ios::IosCapabilities) -> [CapabilityFlag; 15] {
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
        CapabilityFlag {
            name: "supports_external_subtitle",
            value: capabilities.supports_external_subtitle,
            generic_features: &["external_subtitles"],
            commands: &[CommandKind::AddExternalSubtitle],
        },
        CapabilityFlag {
            name: "supports_subtitle_style",
            value: capabilities.supports_subtitle_style,
            generic_features: &["subtitle_style"],
            commands: &[CommandKind::UpdateSubtitleStyle],
        },
        CapabilityFlag {
            name: "supports_themes",
            value: capabilities.supports_themes,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_locale",
            value: capabilities.supports_locale,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_shortcuts",
            value: capabilities.supports_shortcuts,
            generic_features: &[],
            commands: &[],
        },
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
            name: "supports_mini_player",
            value: capabilities.supports_mini_player,
            generic_features: &[],
            commands: &[],
        },
        CapabilityFlag {
            name: "supports_media_session",
            value: capabilities.supports_media_session,
            generic_features: &[],
            commands: &[],
        },
    ]
}

/// Capability flags advertised as unsupported (including the host features
/// downgraded until Swift implements them). Their generic features and
/// commands must stay absent.
fn false_flags(capabilities: &lumina_backend_ios::IosCapabilities) -> Vec<CapabilityFlag> {
    vec![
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

    // P2 parity projection honesty: only the implemented features are
    // advertised and the three exemptions are never supported/listed.
    let expected_parity: Vec<String> = lumina_backend_ios::IOS_IMPLEMENTED_PARITY_FEATURES
        .into_iter()
        .map(|feature| feature.as_str().to_string())
        .collect();
    assert_eq!(capabilities.parity_capabilities.features, expected_parity);
    assert!(capabilities.p2_capabilities.themes_locale);
    assert!(capabilities.p2_capabilities.keyboard_pointer_shortcuts);
    assert!(capabilities.p2_capabilities.media_library);
    assert!(
        capabilities
            .p2_capabilities
            .history_playlists_favorites_search
    );
    assert!(capabilities.p2_capabilities.background_audio_mini_player);
    assert!(capabilities.p2_capabilities.media_session);
    for exempt in lumina_mobile_core::UiExemptFeature::ALL {
        assert!(!exempt.is_supported());
        assert!(
            !capabilities
                .parity_capabilities
                .features
                .iter()
                .any(|feature| feature == exempt.as_str())
        );
        assert!(
            !capabilities
                .ui_capabilities
                .features
                .iter()
                .any(|feature| feature == exempt.as_str())
        );
    }
    let exemptions = serde_json::to_value(&capabilities).unwrap();
    for key in [
        "glsl_shaders_mpv_filters",
        "ytdlp_stream_resolution",
        "ffmpeg_cli_dependent_features",
    ] {
        assert_eq!(exemptions["exemptions"][key]["supported"], false);
    }

    // New P2 capabilities are backed by real Swift implementation files, not
    // just capability flags.
    let theme_tokens = read_repo_file("ios/LuminaCoreKit/Sources/LuminaCoreKit/ThemeTokens.swift");
    assert!(theme_tokens.contains("lumina-ui.theme-tokens.v1"));
    for accent in [
        "case sky",
        "case violet",
        "case emerald",
        "case amber",
        "case rose",
        "case coral",
    ] {
        assert!(
            theme_tokens.contains(accent),
            "missing theme accent {accent}"
        );
    }
    let localization = read_repo_file("ios/LuminaCoreKit/Sources/LuminaCoreKit/Localization.swift");
    assert!(localization.contains("lumina-ui.i18n-catalog.v1"));
    assert!(localization.contains("case zhCn = \"zh_cn\""));
    let shortcuts = read_repo_file("ios/LuminaCoreKit/Sources/LuminaCoreKit/Shortcuts.swift");
    assert!(shortcuts.contains("public enum ShortcutMapping"));
    assert!(shortcuts.contains("case togglePlayPause"));
    let settings = read_repo_file("ios/LuminaPlayer/SettingsView.swift");
    for marker in [
        "P2ThemeLocale",
        "P2KeyboardShortcuts",
        "P2BackgroundAudio",
        "P2PictureInPicture",
        "P2MediaSession",
        "ExemptSectionTitle",
        "SubtitleStyleControls()",
        "ShortcutMapping.displayActions",
    ] {
        assert!(settings.contains(marker), "SettingsView missing {marker}");
    }
    // P2 W-A3 background audio / mini player+PiP / media session must be
    // backed by real native integration, not just capability flags.
    let info_plist = read_repo_file("ios/LuminaPlayer/Info.plist");
    assert!(info_plist.contains("<key>UIBackgroundModes</key>"));
    assert!(info_plist.contains("<string>audio</string>"));
    let audio_session = read_repo_file("ios/LuminaPlayer/Player/AudioSessionController.swift");
    for marker in [
        "AVAudioSession",
        "setCategory(.playback",
        "setActive(true",
        "AVAudioSession.interruptionNotification",
        "AVAudioSession.routeChangeNotification",
        "mediaServicesWereResetNotification",
        "AudioSessionPolicy",
        "activateForPlayback",
        "deactivate",
    ] {
        assert!(
            audio_session.contains(marker),
            "AudioSessionController missing {marker}"
        );
    }
    let media_session = read_repo_file("ios/LuminaPlayer/Player/MediaSessionController.swift");
    for marker in [
        "MPNowPlayingInfoCenter",
        "MPRemoteCommandCenter",
        "MPMediaItemPropertyTitle",
        "MPMediaItemPropertyArtist",
        "MPMediaItemPropertyAlbumTitle",
        "MPMediaItemPropertyPlaybackDuration",
        "MPMediaItemPropertyArtwork",
        "MPNowPlayingInfoPropertyElapsedPlaybackTime",
        "MPNowPlayingInfoPropertyPlaybackRate",
        "NowPlayingModel",
        "changePlaybackPositionCommand",
        "skipForwardCommand",
        "skipBackwardCommand",
        "playCommand",
        "pauseCommand",
        "togglePlayPauseCommand",
        "nextTrackCommand",
        "previousTrackCommand",
        "onCommand",
        "registerCommands",
    ] {
        assert!(
            media_session.contains(marker),
            "MediaSessionController missing {marker}"
        );
    }
    let pip = read_repo_file("ios/LuminaPlayer/Player/PictureInPictureController.swift");
    for marker in [
        "AVPictureInPictureController",
        "AVPictureInPictureControllerDelegate",
        "isPictureInPictureSupported",
        "PictureInPicturePolicy",
        "restoreUserInterfaceForPictureInPictureStopWithCompletionHandler",
        "startPictureInPicture",
        "stopPictureInPicture",
    ] {
        assert!(
            pip.contains(marker),
            "PictureInPictureController missing {marker}"
        );
    }
    let mini_player = read_repo_file("ios/LuminaPlayer/MiniPlayerView.swift");
    for marker in [
        "struct MiniPlayerBar",
        "model.togglePlayPause",
        "model.nextTrack",
        "model.stopPlayback",
        "onExpand",
        "MiniPlayerEntered",
    ] {
        assert!(
            mini_player.contains(marker),
            "MiniPlayerView missing {marker}"
        );
    }
    let overlay = read_repo_file("ios/LuminaPlayer/Player/SubtitleOverlayView.swift");
    assert!(overlay.contains("struct SubtitleOverlayView"));
    let picker = read_repo_file("ios/LuminaPlayer/SubtitlePickerView.swift");
    assert!(picker.contains("P2SubtitleDiscovery"));
    let keyboard = read_repo_file("ios/LuminaPlayer/KeyboardShortcuts.swift");
    assert!(keyboard.contains("UIKeyCommand"));
    assert!(keyboard.contains("ShortcutCommands"));
    let model = read_repo_file("ios/LuminaPlayer/AppModel.swift");
    assert!(model.contains("setSubtitleStyle"));
    assert!(model.contains("setAppearance"));
    assert!(model.contains("discoverExternalSubtitles"));
    for marker in [
        "AudioSessionController",
        "MediaSessionController",
        "PictureInPictureController",
        "registerPlayerLayer",
        "expandMiniPlayer",
        "handleRemoteCommand",
        "audioSession.activateForPlayback",
        "audioSession.deactivate",
        "mediaSession.update",
        "pictureInPicture.toggle",
    ] {
        assert!(model.contains(marker), "AppModel missing {marker}");
    }

    // P2 content parity features must be backed by real bridge actions and
    // Swift host handlers on both the DTO decoder and AppModel wiring side.
    assert_eq!(
        capabilities.implemented_parity_features(),
        lumina_backend_ios::IOS_IMPLEMENTED_PARITY_FEATURES.to_vec()
    );
    for feature in lumina_backend_ios::IOS_CONTENT_PARITY_FEATURES {
        assert!(
            capabilities
                .parity_capabilities
                .supports_str(feature.as_str()),
            "missing content parity flag {}",
            feature.as_str()
        );
    }
    let bridge_actions = read_repo_file("ios/LuminaCoreKit/Sources/LuminaCoreKit/BridgeDTOs.swift");
    let rust_bridge = read_repo_file("crates/lumina-backend-ios/src/bridge.rs");
    for action in lumina_backend_ios::IOS_CONTENT_BRIDGE_ACTIONS {
        let camel = snake_to_camel_case(action);
        assert!(
            bridge_actions.contains(&format!("\"{action}\"")),
            "Swift BridgeAction codec missing action {action}"
        );
        assert!(
            bridge_actions.contains(&format!("case .{camel}")),
            "Swift BridgeAction enum/switch missing case .{camel} for {action}"
        );
        assert!(
            model.contains(&format!(".{camel}")),
            "AppModel has no host call for bridge action {action} (.{camel})"
        );
        let variant = camel
            .chars()
            .enumerate()
            .map(|(index, ch)| {
                if index == 0 {
                    ch.to_uppercase().to_string()
                } else {
                    ch.to_string()
                }
            })
            .collect::<String>();
        assert!(
            rust_bridge.contains(&format!("BridgeAction::{variant}")),
            "Rust bridge missing BridgeAction::{variant} for {action}"
        );
    }
    for (file, markers) in [
        (
            "ios/LuminaPlayer/MediaLibraryView.swift",
            vec![
                "allowedContentTypes: [.folder]",
                "addLibraryFolder",
                "LazyVGrid",
                "refreshLibrary",
                "loadMoreLibrary",
                "localizedLabel(locale:",
                "isFavorite: item.favorite",
                "ZStack(alignment: .topTrailing)",
            ],
        ),
        (
            "ios/LuminaPlayer/HistoryView.swift",
            vec![
                "refreshHistory",
                "deleteHistoryEntry",
                "clearHistory",
                "P2ClearHistoryConfirm",
            ],
        ),
        (
            "ios/LuminaPlayer/PlaylistsView.swift",
            vec![
                "prepareM3UExport",
                "importM3uFile",
                "createSavedPlaylist",
                "playSavedPlaylistTrack",
                "SmartPlaylistKind",
            ],
        ),
        (
            "ios/LuminaPlayer/FavoritesView.swift",
            vec![
                "refreshFavorites",
                "playAllFavorites",
                "FavoriteHeartButton",
            ],
        ),
        (
            "ios/LuminaPlayer/GlobalSearchView.swift",
            vec![
                "performGlobalSearch",
                "playSearchHit",
                "enqueueSearchHit",
                "orderedGroups",
                "localizedSubtitle(locale:",
            ],
        ),
    ] {
        let source = read_repo_file(file);
        for marker in markers {
            assert!(source.contains(marker), "{file} missing {marker}");
        }
    }
    for marker in [
        "bookmarkData(",
        "startAccessingSecurityScopedResource",
        "stopAccessingSecurityScopedResource",
        "restoreLibraryFolderBookmarks",
        "isReadableFile(atPath:",
        "localizedBridgeText",
        "i18nKey",
        "addLibraryFolder",
        "queryLibrary",
        "favoriteMembership",
        "MetadataProbeSanitizer.result",
        "dismissNotice",
        "UnsupportedM3u",
        "NoCurrentMedia",
    ] {
        assert!(model.contains(marker), "AppModel missing {marker}");
    }
    let content_view = read_repo_file("ios/LuminaPlayer/ContentView.swift");
    assert!(content_view.contains("noticeText"));
    assert!(content_view.contains("P2NoticeBanner"));
    assert!(content_view.contains("MiniPlayerBar"));
    assert!(content_view.contains("showsMiniPlayer"));
    assert!(content_view.contains("isMiniPlayerExpanded"));
    let components = read_repo_file("ios/LuminaPlayer/P2Components.swift");
    assert!(components.contains("struct P2NoticeBanner"));
    let media_library = read_repo_file("ios/LuminaPlayer/MediaLibraryView.swift");
    assert!(
        !media_library.contains("model.isFavorite(uri:"),
        "library hearts must use item.favorite / unfiltered membership"
    );
    let localization = read_repo_file("ios/LuminaCoreKit/Sources/LuminaCoreKit/Localization.swift");
    for canonical in ["Delete", "AddCurrent", "Remove"] {
        assert!(
            localization.contains(&format!("\"{canonical}\": LocalizedEntry")),
            "missing canonical Prism key {canonical} in L10n"
        );
    }
    assert!(!localization.contains("\"IOSDelete\": LocalizedEntry"));
    assert!(!localization.contains("\"IOSAddCurrentToPlaylist\": LocalizedEntry"));
    assert!(localization.contains("public enum AppKeyAliases"));
    assert!(localization.contains("playlistsTitle = \"PlaylistsTitle\""));
    assert!(localization.contains("sortAscending = \"LibrarySortAscending\""));
    assert!(localization.contains("sortDescending = \"LibrarySortDescending\""));
    assert!(localization.contains("\"PlaylistsTitle\": LocalizedEntry"));
    assert!(!localization.contains("\"IOSPlaylistsTitle\": LocalizedEntry"));
}

fn extract_swift_string_literal<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    let start = line.find(marker)? + marker.len();
    let rest = &line[start..];
    let mut escaped = false;
    let mut end = None;
    for (index, ch) in rest.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        if ch == '"' {
            end = Some(index);
            break;
        }
    }
    end.map(|end| &rest[..end])
}

fn has_user_visible_literal_text(literal: &str) -> bool {
    let mut outside = String::new();
    let mut chars = literal.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\\' && chars.peek() == Some(&'(') {
            chars.next();
            let mut depth = 1usize;
            while let Some(inner) = chars.next() {
                match inner {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            break;
                        }
                    }
                    '\\' if chars.peek() == Some(&'"') => {
                        chars.next();
                    }
                    _ => {}
                }
            }
        } else {
            outside.push(ch);
        }
    }
    outside.chars().any(|ch| ch.is_ascii_alphabetic())
}

/// Static coverage guard for P2 localization: localized views may only use
/// catalog lookups for user-visible copy, AppModel may not assign raw English
/// literal errors/notices, and every `t`/`tf` key plus the String Catalog must
/// stay in sync with the generated `L10n` table.
#[test]
fn ios_user_visible_literals_are_localized_and_catalog_synced() {
    let localization = read_repo_file("ios/LuminaCoreKit/Sources/LuminaCoreKit/Localization.swift");
    let catalog_entry_lines = localization
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            trimmed.starts_with('"') && trimmed.contains("\": LocalizedEntry(")
        })
        .count();
    let mut catalog_keys = std::collections::BTreeSet::new();
    let mut catalog_values: BTreeMap<String, (String, String)> = BTreeMap::new();
    for line in localization.lines() {
        let trimmed = line.trim();
        if !trimmed.starts_with('"') {
            continue;
        }
        let Some(rest) = trimmed.strip_prefix('"') else {
            continue;
        };
        let Some((key, _)) = rest.split_once("\": LocalizedEntry(") else {
            continue;
        };
        let Some(en_raw) = extract_swift_quoted(trimmed, "LocalizedEntry(en: \"") else {
            continue;
        };
        let Some(zh_raw) = extract_swift_quoted(trimmed, "zhCn: \"") else {
            continue;
        };
        let en = unescape_swift_literal(en_raw);
        let zh = unescape_swift_literal(zh_raw);
        catalog_keys.insert(key.to_string());
        catalog_values.insert(key.to_string(), (en, zh));
    }
    assert!(
        catalog_keys.len() > 300,
        "expected generated L10n catalog entries, found {}",
        catalog_keys.len()
    );
    assert_eq!(
        catalog_entry_lines,
        catalog_keys.len(),
        "L10n catalog contains duplicate keys"
    );
    let xcstrings = read_repo_file("ios/LuminaPlayer/Localizable.xcstrings");
    let parsed: serde_json::Value = serde_json::from_str(&xcstrings)
        .unwrap_or_else(|err| panic!("Localizable.xcstrings must be valid JSON: {err}"));
    assert_eq!(parsed["version"], "1.0");
    let strings = parsed["strings"]
        .as_object()
        .expect("xcstrings must contain a strings object");
    let string_keys: std::collections::BTreeSet<String> = strings.keys().cloned().collect();
    let raw_xcstring_entries = xcstrings
        .lines()
        .filter(|line| line.starts_with("    \"") && line.ends_with(": {"))
        .count();
    assert_eq!(
        raw_xcstring_entries,
        string_keys.len(),
        "Localizable.xcstrings contains duplicate keys"
    );
    let missing_from_catalog: Vec<_> = string_keys.difference(&catalog_keys).cloned().collect();
    let missing_from_xcstrings: Vec<_> = catalog_keys.difference(&string_keys).cloned().collect();
    assert!(
        missing_from_catalog.is_empty(),
        "xcstrings keys missing from L10n: {missing_from_catalog:?}"
    );
    assert!(
        missing_from_xcstrings.is_empty(),
        "L10n keys missing from Localizable.xcstrings: {missing_from_xcstrings:?}"
    );
    // Prism-copied L10n values must match i18n_catalog.tsv exactly (en and
    // zh_cn), and Localizable.xcstrings values must match L10n for every key.
    let prism = parse_prism_catalog();
    // Every catalog key that overlaps Prism must be an exact copy, and the
    // additive iOS-only set must contain only keys genuinely absent from Prism.
    // Pin the exact split so catalog edits cannot silently duplicate a shared
    // Prism key or drift the additive count.
    let shared_prism_count = catalog_keys
        .iter()
        .filter(|key| prism.contains_key(*key))
        .count();
    let additive_keys: Vec<&String> = catalog_keys
        .iter()
        .filter(|key| !prism.contains_key(*key))
        .collect();
    assert_eq!(
        shared_prism_count, 323,
        "expected 323 exact Prism copies in the iOS L10n catalog"
    );
    assert_eq!(
        additive_keys.len(),
        88,
        "expected 88 additive iOS-only keys genuinely absent from Prism"
    );
    assert_eq!(
        catalog_keys.len(),
        411,
        "expected 411 total iOS L10n catalog keys"
    );
    let mut prism_value_diffs = Vec::new();
    let mut xcstring_value_diffs = Vec::new();
    for (key, entry) in &catalog_values {
        if let Some((tsv_en, tsv_zh)) = prism.get(key)
            && (&entry.0 != tsv_en || &entry.1 != tsv_zh)
        {
            prism_value_diffs.push(format!(
                "{key}: L10n=({:?},{:?}) TSV=({tsv_en:?},{tsv_zh:?})",
                entry.0, entry.1
            ));
        }
        let Some(xc_entry) = strings.get(key) else {
            continue;
        };
        let xc_en = xc_entry["localizations"]["en"]["stringUnit"]["value"]
            .as_str()
            .unwrap_or_default();
        let xc_zh = xc_entry["localizations"]["zh-Hans"]["stringUnit"]["value"]
            .as_str()
            .unwrap_or_default();
        if xc_en != entry.0 || xc_zh != entry.1 {
            xcstring_value_diffs.push(format!(
                "{key}: L10n=({:?},{:?}) xcstrings=({xc_en:?},{xc_zh:?})",
                entry.0, entry.1
            ));
        }
    }
    assert!(
        prism_value_diffs.is_empty(),
        "Prism catalog value drift:\n{}",
        prism_value_diffs.join("\n")
    );
    assert!(
        xcstring_value_diffs.is_empty(),
        "Localizable.xcstrings value drift:\n{}",
        xcstring_value_diffs.join("\n")
    );

    // Report Prism keys referenced by implemented parity features and bridge
    // OSD localization mappings that are absent from the iOS catalog.
    let parity_text = read_repo_file("crates/lumina-ui/assets/parity_feature_keys.tsv");
    let implemented_parity: std::collections::BTreeSet<&str> =
        lumina_backend_ios::IOS_IMPLEMENTED_PARITY_FEATURES
            .into_iter()
            .map(lumina_mobile_core::UiParityFeature::as_str)
            .collect();
    let mut missing_parity_keys = Vec::new();
    for line in parity_text.lines() {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((feature, keys)) = line.split_once('\t') else {
            continue;
        };
        if !implemented_parity.contains(feature) {
            continue;
        }
        for key in keys.split(',') {
            if !catalog_keys.contains(key) {
                missing_parity_keys.push(format!("{feature}:{key}"));
            }
        }
    }
    assert!(
        missing_parity_keys.is_empty(),
        "Prism parity feature keys absent from the iOS catalog: {missing_parity_keys:?}"
    );
    let bridge_source = read_repo_file("crates/lumina-backend-ios/src/bridge.rs");
    let osd_start = bridge_source
        .find("fn osd_i18n")
        .expect("bridge must define osd_i18n");
    let osd_end = bridge_source
        .find("fn osd_kind_and_text")
        .expect("bridge must define osd_kind_and_text");
    let osd_block = &bridge_source[osd_start..osd_end];
    let osd_parts: Vec<&str> = osd_block.split('"').collect();
    let mut missing_osd_keys = Vec::new();
    for part in osd_parts.iter().skip(1).step_by(2) {
        let key = part.trim_start_matches('@');
        if key.starts_with("Osd") && !catalog_keys.contains(key) {
            missing_osd_keys.push(key.to_string());
        }
    }
    assert!(
        missing_osd_keys.is_empty(),
        "Prism OSD keys absent from the iOS catalog: {missing_osd_keys:?}"
    );
    let shared_catalog_keys = [
        "Remove",
        "Delete",
        "AddCurrent",
        "ImportMedia",
        "ImportComplete",
        "ImportFailed",
        "ScanFailed",
        "NoCurrentMedia",
        "UnsupportedM3u",
        "PlaylistImportFailed",
    ];
    let missing_shared: Vec<&str> = shared_catalog_keys
        .into_iter()
        .filter(|key| !catalog_keys.contains(*key))
        .collect();
    assert!(
        missing_shared.is_empty(),
        "shared Prism catalog keys absent from the iOS catalog: {missing_shared:?}"
    );

    // Every Swift string literal that matches a Prism catalog key must exist
    // in the iOS catalog (catches ternary/dynamic key selections that the
    // t()/tf() prefix scan above cannot see).
    let mut swift_files = Vec::new();
    collect_swift_files(&repo_root().join("ios/LuminaPlayer"), &mut swift_files);
    collect_swift_files(
        &repo_root().join("ios/LuminaCoreKit/Sources/LuminaCoreKit"),
        &mut swift_files,
    );
    let mut missing_literal_keys = Vec::new();
    for path in swift_files {
        if path
            .file_name()
            .is_some_and(|name| name == "Localization.swift")
        {
            continue;
        }
        let relative = path
            .strip_prefix(repo_root())
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('\\', "/");
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|err| panic!("failed to read {}: {err}", path.display()))
            .replace("\r\n", "\n");
        for line in source.lines() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") || trimmed.starts_with('*') {
                continue;
            }
            for literal in swift_quoted_literals(line) {
                if prism.contains_key(&literal) && !catalog_keys.contains(&literal) {
                    missing_literal_keys.push(format!("{relative}:{literal}"));
                }
            }
        }
    }
    assert!(
        missing_literal_keys.is_empty(),
        "Prism keys referenced by Swift literals are absent from the iOS catalog: {missing_literal_keys:?}"
    );

    let ui_files = [
        "ios/LuminaPlayer/LibraryView.swift",
        "ios/LuminaPlayer/MediaLibraryView.swift",
        "ios/LuminaPlayer/HistoryView.swift",
        "ios/LuminaPlayer/PlaylistsView.swift",
        "ios/LuminaPlayer/FavoritesView.swift",
        "ios/LuminaPlayer/GlobalSearchView.swift",
        "ios/LuminaPlayer/P2Components.swift",
        "ios/LuminaPlayer/PlayerView.swift",
        "ios/LuminaPlayer/SettingsView.swift",
        "ios/LuminaPlayer/ContentView.swift",
        "ios/LuminaPlayer/SubtitlePickerView.swift",
        "ios/LuminaPlayer/SubtitleStyleControls.swift",
        "ios/LuminaPlayer/Player/SubtitleOverlayView.swift",
        "ios/LuminaPlayer/KeyboardShortcuts.swift",
        "ios/LuminaPlayer/Theme.swift",
        "ios/LuminaPlayer/MiniPlayerView.swift",
    ];
    let markers = [
        "Text(\"",
        "Label(\"",
        "Button(\"",
        "navigationTitle(\"",
        "Section(\"",
        "TextField(\"",
        "accessibilityLabel(Text(\"",
        "Picker(\"",
        "Toggle(\"",
        "ColorPicker(\"",
        ".alert(\"",
        "confirmationDialog(\"",
    ];
    let mut violations = Vec::new();
    for file in ui_files {
        let source = read_repo_file(file);
        for (line_index, line) in source.lines().enumerate() {
            let trimmed = line.trim();
            if trimmed.starts_with("//") {
                continue;
            }
            for marker in markers {
                if let Some(literal) = extract_swift_string_literal(trimmed, marker)
                    && has_user_visible_literal_text(literal)
                {
                    violations.push(format!(
                        "{file}:{} hardcoded literal '{literal}' after {marker}",
                        line_index + 1
                    ));
                }
            }
            if (trimmed.contains("validationText")
                || trimmed.contains("errorMessage")
                || trimmed.contains("noticeText"))
                && let Some(literal) = extract_swift_string_literal(trimmed, "?? \"")
                && has_user_visible_literal_text(literal)
            {
                violations.push(format!(
                    "{file}:{} hardcoded fallback literal '{literal}'",
                    line_index + 1
                ));
            }
            // Every model.t("Key") / model.tf("Key", ...) reference must exist
            // in the generated catalog.
            for prefix in ["model.t(\"", "model.tf(\""] {
                if let Some(key) = extract_swift_string_literal(trimmed, prefix)
                    && !key.is_empty()
                    && !key.contains("\\(")
                    && !catalog_keys.contains(key)
                {
                    violations.push(format!(
                        "{file}:{} missing localization key '{key}'",
                        line_index + 1
                    ));
                }
            }
        }
    }

    let app_model = read_repo_file("ios/LuminaPlayer/AppModel.swift");
    let assignment_markers = [
        "errorMessage = \"",
        "noticeText = \"",
        "bridgeStatusText = \"",
        "bridgeDetailText = \"",
        "validationText = \"",
    ];
    for (line_index, line) in app_model.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") {
            continue;
        }
        for marker in assignment_markers {
            if let Some(literal) = extract_swift_string_literal(trimmed, marker)
                && has_user_visible_literal_text(literal)
            {
                violations.push(format!(
                    "ios/LuminaPlayer/AppModel.swift:{} hardcoded assignment '{literal}'",
                    line_index + 1
                ));
            }
        }
        if (trimmed.contains("errorMessage") || trimmed.contains("noticeText"))
            && let Some(literal) = extract_swift_string_literal(trimmed, "?? \"")
            && has_user_visible_literal_text(literal)
        {
            violations.push(format!(
                "ios/LuminaPlayer/AppModel.swift:{} hardcoded fallback literal '{literal}'",
                line_index + 1
            ));
        }
        for prefix in ["t(\"", "tf(\""] {
            let mut search_from = 0;
            while let Some(offset) = trimmed[search_from..].find(prefix) {
                let absolute = search_from + offset;
                let preceded_by_identifier = absolute > 0
                    && trimmed[..absolute]
                        .chars()
                        .last()
                        .is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_');
                search_from = absolute + prefix.len();
                if preceded_by_identifier {
                    continue;
                }
                if let Some(key) = extract_swift_string_literal(&trimmed[absolute..], prefix)
                    && !key.is_empty()
                    && !key.contains("\\(")
                    && !catalog_keys.contains(key)
                {
                    violations.push(format!(
                        "ios/LuminaPlayer/AppModel.swift:{} missing localization key '{key}'",
                        line_index + 1
                    ));
                }
            }
        }
    }
    assert!(
        violations.is_empty(),
        "localization coverage violations:\n{}",
        violations.join("\n")
    );
}

/// Guards the P2 review fixes that are easy to regress in Swift source without
/// an Apple compiler on the work host.
#[test]
fn ios_p2_review_guards_are_wired() {
    let model = read_repo_file("ios/LuminaPlayer/AppModel.swift");
    for marker in [
        "extraSearchPaths: extraSearchPaths",
        "directoryAccessDenied",
        "startAccessingSecurityScopedResource",
        "stopAccessingSecurityScopedResource",
        "addSubtitleSearchFolder",
        "resolveScopedSubtitleURL(for:",
        "isSubtitleStyleSheetPresented",
        "isURLSheetPresented",
        "IOSSubtitleFolderAccessDenied",
        "IOSSubtitleNeedsFolderAccess",
        "isReadableFile(atPath:",
        "bookmarkData(",
        "restoreLibraryFolderBookmarks",
        "localizedBridgeText",
        "i18nKey",
    ] {
        assert!(model.contains(marker), "AppModel missing {marker}");
    }
    assert!(model.contains("subtitleSearchFolders"));

    let keyboard = read_repo_file("ios/LuminaPlayer/KeyboardShortcuts.swift");
    assert!(keyboard.contains(
        "if UIResponder.currentFirstResponder() is UITextInput {\n            return []"
    ));
    assert!(keyboard.contains("func shortcutKeyBridge(model: AppModel)"));
    for marker in ["left", "right", "up", "down", "escape", "space"] {
        assert!(
            keyboard.contains(&format!("\"{marker}\"")),
            "KeyboardShortcuts missing {marker}"
        );
    }
    for file in [
        "ios/LuminaPlayer/ContentView.swift",
        "ios/LuminaPlayer/PlayerView.swift",
        "ios/LuminaPlayer/LibraryView.swift",
        "ios/LuminaPlayer/SubtitlePickerView.swift",
    ] {
        let source = read_repo_file(file);
        assert!(
            source.contains(".shortcutKeyBridge(model: model)"),
            "{file} must attach the shortcut responder"
        );
    }
    let picker = read_repo_file("ios/LuminaPlayer/SubtitlePickerView.swift");
    assert!(picker.contains("addSubtitleSearchFolder(url)"));
    assert!(picker.contains("IOSChooseSubtitleFolder"));
    assert!(picker.contains("allowedContentTypes: importerTypes"));
    let controls = read_repo_file("ios/LuminaPlayer/SubtitleStyleControls.swift");
    assert!(controls.contains("in: 50...250"));
    assert!(controls.contains("in: 0...85"));
    let library = read_repo_file("ios/LuminaPlayer/LibraryView.swift");
    for marker in [
        "model.t(\"Queue\")",
        "model.t(\"IOSOpenFiles\")",
        "model.isURLSheetPresented",
        "model.t(\"IOSInvalidHttpUrl\")",
        "model.t(\"OsdQueueSortTitleAsc\")",
        "model.t(\"PlaylistImport\")",
        "model.t(\"PlaylistExport\")",
    ] {
        assert!(library.contains(marker), "LibraryView missing {marker}");
    }
    let docs = read_repo_file("docs/IOS.md");
    for marker in [
        "250%",
        "85%",
        "security-scoped",
        "directory_access_denied",
        "returns no commands",
        "no\n  macOS-only focus-section API",
        "AVAudioSession",
        "MPNowPlayingInfoCenter",
        "AVPictureInPictureController",
        "MiniPlayerBar",
    ] {
        assert!(docs.contains(marker), "docs/IOS.md missing {marker}");
    }
    assert!(!docs.contains("logical focus sections"));
    assert!(!docs.contains("focusSection"));
}
