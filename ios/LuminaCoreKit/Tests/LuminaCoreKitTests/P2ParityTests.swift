import XCTest
@testable import LuminaCoreKit

final class P2ParityTests: XCTestCase {
    private let decoder = JSONDecoder()
    private let encoder = JSONEncoder()

    private func decode<T: Decodable>(_ type: T.Type, from json: String) throws -> T {
        try decoder.decode(type, from: Data(json.utf8))
    }

    private func capabilitiesJSON(
        supportsExternalSubtitle: Bool = false,
        supportsSubtitleStyle: Bool = false,
        supportsThemes: Bool? = nil,
        supportsLocale: Bool? = nil,
        supportsShortcuts: Bool? = nil,
        playbackJSON: String? = nil,
        extra: String? = nil
    ) -> String {
        var fields: [String] = [
            "\"api_version\": 1",
            "\"supported_commands\": [\"load\", \"play\"]",
            "\"hwdec_modes\": [\"auto-safe\", \"videotoolbox\"]",
            "\"speed_range\": {\"min\": 0.25, \"max\": 4.0}",
            "\"volume_max_percent\": 100",
            "\"supports_local_playback\": true",
            "\"supports_network\": true",
            "\"supports_direct_url\": true",
            "\"supports_custom_headers\": false",
            "\"supports_fd\": false",
            "\"supports_surface\": true",
            "\"supports_background_audio\": false",
            "\"supports_picture_in_picture\": false",
            "\"supports_track_select\": true",
            "\"supports_external_subtitle\": \(supportsExternalSubtitle)",
            "\"supports_ass_styling\": false",
            "\"supports_dual_subtitles\": false",
            "\"supports_subtitle_delay\": false",
            "\"supports_subtitle_style\": \(supportsSubtitleStyle)",
            "\"supports_chapters\": false",
            "\"supports_ab_loop\": true",
            "\"supports_screenshot\": false",
            "\"supports_frame_step\": false",
            "\"supports_video_transform\": false",
            "\"supports_video_adjustments\": false",
            "\"supports_video_crop\": false",
            "\"supports_deinterlace\": false",
            "\"supports_tone_mapping_modes\": false",
            "\"supports_deband\": false",
            "\"supports_interpolation\": false",
            "\"supports_glsl_shaders\": false",
            "\"supports_audio_delay\": false",
            "\"supports_audio_eq\": false",
            "\"supports_audio_normalization\": false",
            "\"supports_replaygain\": false",
            "\"supports_gapless\": false",
            "\"supports_channel_mix\": false",
            "\"supports_visualizer\": false",
            "\"supports_audio_devices\": false",
            "\"supports_network_config\": false",
            "\"supports_ytdl\": false",
            "\"supports_ffmpeg\": false",
            "\"supports_embedded_subtitle_extraction\": false",
            "\"supports_stats\": false",
            "\"supports_hwdec_control\": false",
        ]
        if let supportsThemes { fields.append("\"supports_themes\": \(supportsThemes)") }
        if let supportsLocale { fields.append("\"supports_locale\": \(supportsLocale)") }
        if let supportsShortcuts { fields.append("\"supports_shortcuts\": \(supportsShortcuts)") }
        if let playbackJSON { fields.append("\"playbackCapabilities\": \(playbackJSON)") }
        if let extra { fields.append(extra) }
        return "{ \(fields.joined(separator: ", ")) }"
    }

    private let genericPlayback = """
    {
      "features": ["local_path_source", "network_uri_source", "external_subtitles", "subtitle_style"],
      "hwdec": {"modes": ["auto-safe", "videotoolbox"]},
      "volume_min": 0.0,
      "volume_max": 100.0,
      "speed_range": {"min": 0.25, "max": 4.0},
      "revision": 0
    }
    """

    func testParityCapabilityDecodePreservesInputOrderUnknownsAndDenyFlags() throws {
        XCTAssertEqual(ParityFeatureId.allCases.count, 35)
        XCTAssertEqual(ParityFeatureId.allIDs.count, 35)
        XCTAssertEqual(ParityFeatureId.allIDs.first, "subtitle_discovery")
        XCTAssertEqual(ParityFeatureId.allIDs.last, "continue_watching")

        let extra = """
        "uiCapabilities": {
          "features": ["local_path_source", "external_subtitles", "future_t2_feature"],
          "unknown_features": ["future_legacy_feature"],
          "hwdec_modes": ["auto-safe", "videotoolbox"],
          "volume_min": 0.0,
          "volume_max": 100.0,
          "speed_min": 0.25,
          "speed_max": 4.0,
          "revision": 0
        },
        "parityCapabilities": {
          "features": ["shortcuts", "subtitle_discovery", "themes", "future_parity_feature"]
        },
        "p2Capabilities": {
          "media_library": false,
          "history_playlists_favorites_search": false,
          "themes_locale": true,
          "background_audio_mini_player": false,
          "media_session": false,
          "keyboard_pointer_shortcuts": true
        },
        "exemptions": {
          "glsl_shaders_mpv_filters": {"supported": true, "reason": "claim", "reason_key": "mobile.exempt.glsl_shaders_mpv_filters"},
          "ytdlp_stream_resolution": {"supported": true, "reason": "claim", "reason_key": "mobile.exempt.ytdlp_stream_resolution"},
          "ffmpeg_cli_dependent_features": {"supported": true, "reason": "claim", "reason_key": "mobile.exempt.ffmpeg_cli_dependent_features"}
        }
        """
        let json = capabilitiesJSON(
            supportsExternalSubtitle: true,
            supportsSubtitleStyle: true,
            supportsThemes: true,
            supportsLocale: true,
            supportsShortcuts: true,
            playbackJSON: genericPlayback,
            extra: extra
        )
        let caps = try decode(BridgeCapabilities.self, from: json)

        let ui = try XCTUnwrap(caps.uiCapabilities)
        XCTAssertTrue(ui.supportsFeature("local_path_source"))
        XCTAssertTrue(ui.supportsFeature("external_subtitles"))
        XCTAssertEqual(ui.unknownFeatures, ["future_legacy_feature"])
        XCTAssertEqual(ui.hwdecModes, ["auto-safe", "videotoolbox"])
        XCTAssertEqual(ui.revision, 0)

        let parity = try XCTUnwrap(caps.parityCapabilities)
        XCTAssertEqual(
            parity.features,
            ["shortcuts", "subtitle_discovery", "themes", "future_parity_feature"]
        )
        XCTAssertEqual(parity.unknownFeatures, ["future_parity_feature"])
        XCTAssertTrue(parity.supports(.subtitleDiscovery))
        XCTAssertTrue(parity.supports("future_parity_feature"))
        XCTAssertEqual(
            parity.knownFeatures.map(\.rawValue),
            ["subtitle_discovery", "themes", "shortcuts"]
        )
        XCTAssertFalse(caps.supportsParityFeature(.locale))
        XCTAssertTrue(caps.supportsParityFeature(.themes))
        XCTAssertTrue(caps.supportsParityFeature(.shortcuts))

        let p2 = try XCTUnwrap(caps.p2Capabilities)
        XCTAssertTrue(p2.themesLocale)
        XCTAssertTrue(p2.keyboardPointerShortcuts)
        XCTAssertFalse(p2.mediaLibrary)

        let exemptions = try XCTUnwrap(caps.exemptions)
        for id in ExemptionId.allCases {
            XCTAssertFalse(exemptions.isSupported(id))
            XCTAssertFalse(exemptions.status(for: id).supported)
            XCTAssertFalse(caps.isExemptionSupported(id))
            XCTAssertTrue(exemptions.status(for: id).reasonKey.hasPrefix("mobile.exempt."))
        }
        XCTAssertTrue(caps.supportsFeature(.externalSubtitles))
        XCTAssertTrue(caps.supportsFeature(.subtitleStyle))
        XCTAssertTrue(caps.supportsFeature(.themes))
        XCTAssertFalse(caps.supportsFeature(.locale))
        XCTAssertTrue(caps.supportsFeature(.shortcuts))
    }

    func testDivergentGenericVersusLegacyAndParityPreference() throws {
        // Generic playbackCapabilities takes precedence over legacy flags when
        // both exist and disagree (PR #118 capability honesty).
        let genericOmitsExternal = """
        {
          "features": ["local_path_source"],
          "hwdec": {"modes": ["auto-safe"]},
          "volume_min": 0.0,
          "volume_max": 100.0,
          "speed_range": {"min": 0.25, "max": 4.0},
          "revision": 0
        }
        """
        let legacyTrueGenericFalse = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                supportsExternalSubtitle: true,
                supportsSubtitleStyle: true,
                playbackJSON: genericOmitsExternal
            )
        )
        XCTAssertFalse(legacyTrueGenericFalse.supportsFeature(.externalSubtitles))
        XCTAssertFalse(legacyTrueGenericFalse.supportsFeature(.subtitleStyle))
        XCTAssertFalse(legacyTrueGenericFalse.showsExternalSubtitleControls)

        // When the generic projection is absent, legacy flags are the fallback.
        let legacyOnly = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                supportsExternalSubtitle: true,
                supportsSubtitleStyle: true
            )
        )
        XCTAssertNil(legacyOnly.genericCapabilities)
        XCTAssertTrue(legacyOnly.supportsFeature(.externalSubtitles))
        XCTAssertTrue(legacyOnly.supportsFeature(.subtitleStyle))

        // Canonical parityCapabilities wins over legacy p2Capabilities and
        // legacy boolean flags even when they disagree.
        let parityFalseLegacyTrue = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                supportsThemes: true,
                supportsLocale: true,
                supportsShortcuts: true,
                extra: """
                "parityCapabilities": {"features": []},
                "p2Capabilities": {"themes_locale": true, "keyboard_pointer_shortcuts": true}
                """
            )
        )
        XCTAssertFalse(parityFalseLegacyTrue.supportsFeature(.themes))
        XCTAssertFalse(parityFalseLegacyTrue.supportsFeature(.locale))
        XCTAssertFalse(parityFalseLegacyTrue.supportsFeature(.shortcuts))

        // Without parityCapabilities, legacy p2 aliases are used.
        let p2Fallback = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                extra: """
                "p2Capabilities": {"themes_locale": true, "keyboard_pointer_shortcuts": true}
                """
            )
        )
        XCTAssertTrue(p2Fallback.supportsFeature(.themes))
        XCTAssertTrue(p2Fallback.supportsFeature(.locale))
        XCTAssertTrue(p2Fallback.supportsFeature(.shortcuts))

        // Without parity/p2, additive legacy flags are the final fallback.
        let legacyFallback = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                supportsThemes: true,
                supportsLocale: false,
                supportsShortcuts: true
            )
        )
        XCTAssertTrue(legacyFallback.supportsFeature(.themes))
        XCTAssertFalse(legacyFallback.supportsFeature(.locale))
        XCTAssertTrue(legacyFallback.supportsFeature(.shortcuts))

        // Crafted exemption `supported: true` claims are always coerced false.
        let crafted = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                extra: """
                "exemptions": {
                  "glsl_shaders_mpv_filters": {"supported": true, "reason": "x", "reason_key": "y"},
                  "ytdlp_stream_resolution": {"supported": true, "reason": "x", "reason_key": "y"},
                  "ffmpeg_cli_dependent_features": {"supported": true, "reason": "x", "reason_key": "y"}
                }
                """
            )
        )
        let exemptions = try XCTUnwrap(crafted.exemptions)
        XCTAssertFalse(exemptions.glslShadersMpvFilters.supported)
        XCTAssertFalse(exemptions.ytdlpStreamResolution.supported)
        XCTAssertFalse(exemptions.ffmpegCliDependentFeatures.supported)
        XCTAssertFalse(crafted.supportsParityFeature(.subtitleDiscovery))
    }

    func testSubtitleStyleSnapshotAndNewBridgeActionRoundTrip() throws {
        let styleJSON = """
        {
          "font_family": "Helvetica",
          "font_scale_percent": 150,
          "text_color_rgb": 16772608,
          "background_color_rgb": 0,
          "background_opacity_percent": 60,
          "outline_color_rgb": 1193046,
          "outline_enabled": true,
          "bold": true,
          "italic": false,
          "alignment": "middle",
          "vertical_margin_percent": 12
        }
        """
        let style = try decode(SubtitleStyle.self, from: styleJSON)
        XCTAssertEqual(style.fontFamily, "Helvetica")
        XCTAssertEqual(style.fontScalePercent, 150.0)
        XCTAssertEqual(style.textColorRgb, 0x00FF_EE00)
        XCTAssertTrue(style.outlineEnabled)
        XCTAssertTrue(style.bold)
        XCTAssertEqual(style.alignment, .middle)
        XCTAssertEqual(style.verticalMarginPercent, 12.0)

        let clamped = SubtitleStyle(
            fontScalePercent: .nan,
            textColorRgb: 0xFFFF_FFFF,
            backgroundOpacityPercent: 200,
            verticalMarginPercent: 99
        ).clamped()
        XCTAssertEqual(clamped.fontScalePercent, 100.0)
        XCTAssertEqual(clamped.textColorRgb, 0x00FF_FFFF)
        // iOS caps match config.toml persistence (scale 250%, bg opacity 85%).
        XCTAssertEqual(clamped.backgroundOpacityPercent, 85.0)
        XCTAssertEqual(clamped.verticalMarginPercent, 50.0)
        XCTAssertEqual(clamped.alignment, .top)
        let boundary = SubtitleStyle(
            fontScalePercent: 300.0,
            backgroundOpacityPercent: 100.0
        ).clamped()
        XCTAssertEqual(boundary.fontScalePercent, 250.0)
        XCTAssertEqual(boundary.backgroundOpacityPercent, 85.0)

        let snapshotJSON = """
        {
          "status": "playing",
          "source": {"local_path": "/sandbox/movie.mp4"},
          "title": "movie.mp4",
          "position": 3.5,
          "duration": 10.0,
          "volume": 80.0,
          "muted": false,
          "speed": 1.0,
          "buffering": false,
          "buffering_percent": null,
          "audio_tracks": [],
          "subtitle_tracks": [],
          "active_audio_track": null,
          "active_subtitle_track": null,
          "subtitle_visible": true,
          "chapters": [],
          "current_chapter": null,
          "hwdec_requested": "auto-safe",
          "hwdec_in_use": null,
          "last_error": null,
          "viewport": {"width": 1280, "height": 720},
          "playlist": {"items": [], "cursor": null, "repeat": "off"},
          "subtitle_style": \(styleJSON),
          "subtitle_overlay": {
            "active_path": "/sandbox/movie.en.srt",
            "format": "srt",
            "cue_count": 2,
            "revision": 3,
            "active_cue": {
              "index": 1,
              "start_secs": 3.0,
              "end_secs": 4.0,
              "text": "Second line"
            }
          },
          "subtitle_candidates": [{
            "uri": "/sandbox/movie.en.srt",
            "display_name": "movie.en.srt",
            "language": "en",
            "format": "srt",
            "size_bytes": 128,
            "match_score": 100
          }],
          "appearance": {"language": "zh_cn", "theme_mode": "dark", "accent_color": "violet"}
        }
        """
        let snapshot = try decode(BridgeSnapshot.self, from: snapshotJSON)
        XCTAssertEqual(snapshot.subtitleStyle?.bold, true)
        XCTAssertEqual(snapshot.subtitleOverlay?.activeCue?.text, "Second line")
        XCTAssertEqual(snapshot.subtitleOverlay?.activeCue?.index, 1)
        XCTAssertEqual(snapshot.subtitleOverlay?.cueCount, 2)
        XCTAssertEqual(snapshot.subtitleCandidates?.first?.language, "en")
        XCTAssertEqual(snapshot.subtitleCandidates?.first?.matchScore, 100)
        XCTAssertEqual(snapshot.appearance?.language, "zh_cn")
        XCTAssertEqual(snapshot.appearance?.themeMode, "dark")
        XCTAssertEqual(snapshot.appearance?.accentColor, "violet")

        // Legacy snapshot JSON without additive fields still decodes as nil.
        let legacySnapshot = try decode(
            BridgeSnapshot.self,
            from: """
            {
              "status": "idle",
              "source": null,
              "title": "",
              "position": 0,
              "duration": 0,
              "volume": 100,
              "muted": false,
              "speed": 1,
              "buffering": false,
              "buffering_percent": null,
              "audio_tracks": [],
              "subtitle_tracks": [],
              "active_audio_track": null,
              "active_subtitle_track": null,
              "subtitle_visible": true,
              "chapters": [],
              "current_chapter": null,
              "hwdec_requested": "auto-safe",
              "hwdec_in_use": null,
              "last_error": null,
              "viewport": {"width": 1280, "height": 720},
              "playlist": {"items": [], "cursor": null, "repeat": "off"}
            }
            """
        )
        XCTAssertNil(legacySnapshot.subtitleStyle)
        XCTAssertNil(legacySnapshot.subtitleOverlay)
        XCTAssertNil(legacySnapshot.subtitleCandidates)
        XCTAssertNil(legacySnapshot.appearance)

        let actions: [BridgeAction] = [
            .discoverExternalSubtitles(
                mediaUri: "/sandbox/movie.mp4",
                extraSearchPaths: ["/sandbox/subs"],
                preferredLanguages: ["en"]
            ),
            .selectExternalSubtitle(path: "/sandbox/movie.en.srt"),
            .selectExternalSubtitle(path: nil),
            .setSubtitleStyle(style: style),
            .setAppearance(language: "zh_cn", themeMode: "dark", accentColor: "violet"),
        ]
        for action in actions {
            let data = try encoder.encode(action)
            let decoded = try decoder.decode(BridgeAction.self, from: data)
            XCTAssertEqual(decoded, action)
        }

        let discoveryResponse = try decode(
            BridgeEventsResponse.self,
            from: """
            {
              "events": [{"event": "subtitle_discovery", "count": 1}],
              "subtitle_discovery": {
                "candidates": [{
                  "uri": "/sandbox/movie.en.srt",
                  "display_name": "movie.en.srt",
                  "language": "en",
                  "format": "srt",
                  "size_bytes": 128,
                  "match_score": 100
                }],
                "scanned_directories": 1,
                "directory_access_denied": true
              }
            }
            """
        )
        XCTAssertEqual(discoveryResponse.subtitleDiscovery?.candidates.count, 1)
        XCTAssertEqual(discoveryResponse.subtitleDiscovery?.scannedDirectories, 1)
        XCTAssertEqual(discoveryResponse.subtitleDiscovery?.directoryAccessDenied, true)
    }

    func testThemeTokensAndLocalizationFallback() {
        let sky = ThemeTokens.accent(.sky)
        XCTAssertEqual(sky.base, RGBAColor(r: 96, g: 177, b: 251, a: 255))
        XCTAssertEqual(sky.softBg, RGBAColor(r: 96, g: 177, b: 251, a: 56))
        XCTAssertEqual(sky.solid, RGBAColor(r: 29, g: 121, b: 205, a: 230))
        XCTAssertEqual(sky.solidHover, RGBAColor(r: 49, g: 144, b: 232, a: 255))
        let violet = ThemeTokens.accent(.violet)
        XCTAssertEqual(violet.base, RGBAColor(r: 170, g: 110, b: 247, a: 255))
        XCTAssertEqual(ThemeTokens.accent(.coral).solid, RGBAColor(r: 201, g: 74, b: 34, a: 230))
        XCTAssertEqual(AccentPalette.allCases.count, 6)

        let dark = ThemeTokens.surface(.dark, systemIsDark: false)
        XCTAssertEqual(dark.hudPanelBg, RGBAColor(r: 17, g: 18, b: 24, a: 217))
        XCTAssertEqual(dark.osdBg, RGBAColor(r: 15, g: 15, b: 15, a: 217))
        let light = ThemeTokens.surface(.light, systemIsDark: true)
        XCTAssertEqual(light.hudPanelBg, RGBAColor(r: 21, g: 22, b: 30, a: 217))
        XCTAssertEqual(light.hover, RGBAColor(r: 0, g: 0, b: 0, a: 20))
        XCTAssertEqual(
            ThemeTokens.surface(.system, systemIsDark: true).hudPanelBg,
            dark.hudPanelBg
        )
        XCTAssertEqual(
            ThemeTokens.surface(.system, systemIsDark: false).hudPanelBg,
            light.hudPanelBg
        )
        XCTAssertEqual(ThemeTokens.text.onAccent, RGBAColor(r: 255, g: 255, b: 255, a: 255))

        XCTAssertEqual(L10n.schemaId, "lumina-ui.i18n-catalog.v1")
        XCTAssertEqual(
            L10n.string("P2SubtitleDiscovery", locale: .en),
            "Subtitle discovery"
        )
        XCTAssertEqual(L10n.string("P2SubtitleDiscovery", locale: .zhCn), "字幕发现")
        XCTAssertEqual(L10n.string("P2ThemeLocale", locale: .zhCn), "主题与语言")
        XCTAssertEqual(L10n.string("P2KeyboardShortcuts", locale: .zhCn), "键盘快捷键")
        XCTAssertEqual(
            L10n.string("ExemptShadersUnavailable", locale: .en),
            "GLSL shaders and mpv-only filters are not available on this platform"
        )
        XCTAssertTrue(L10n.hasKey("ExemptExplanation"))
        // Unknown keys degrade to the key id without crashing.
        XCTAssertEqual(L10n.string("UnknownKeyThatIsNotInCatalog", locale: .zhCn), "UnknownKeyThatIsNotInCatalog")
        XCTAssertEqual(
            L10n.format("ExemptExplanation", locale: .en, ["yt-dlp"]),
            "yt-dlp is not available on this platform."
        )
        // Missing/empty Chinese copy degrades to English.
        let fallbackEntry = LocalizedEntry(en: "Hello", zhCn: "   ")
        XCTAssertEqual(fallbackEntry.localized(for: .zhCn), "Hello")
        XCTAssertEqual(fallbackEntry.localized(for: .en), "Hello")

        // Prism shortcut keys used by the UI resolve for both locales.
        for action in ShortcutMapping.displayActions {
            XCTAssertTrue(
                L10n.hasKey(action.catalogKey),
                "missing shortcut label key \(action.catalogKey)"
            )
            XCTAssertNotEqual(
                L10n.string(action.catalogKey, locale: .zhCn),
                action.catalogKey
            )
        }
        XCTAssertEqual(AppLocale.en.localeIdentifier, "en")
        XCTAssertEqual(AppLocale.zhCn.rawValue, "zh_cn")
        XCTAssertEqual(AppLocale.zhCn.localeIdentifier, "zh-Hans")
    }

    func testShortcutMappingTableIsConsistentAndResolvesHardwareKeys() {
        XCTAssertFalse(ShortcutMapping.bindings.isEmpty)
        XCTAssertEqual(ShortcutMapping.action(forKey: "space"), ShortcutAction.togglePlayPause)
        XCTAssertEqual(ShortcutMapping.action(forKey: "k"), ShortcutAction.togglePlayPause)
        XCTAssertEqual(ShortcutMapping.action(forKey: "left"), ShortcutAction.seekBackward10)
        XCTAssertEqual(ShortcutMapping.action(forKey: "right"), ShortcutAction.seekForward10)
        XCTAssertEqual(
            ShortcutMapping.action(forKey: "left", modifiers: [.shift]),
            ShortcutAction.seekBackward30
        )
        XCTAssertEqual(
            ShortcutMapping.action(forKey: "right", modifiers: [.shift]),
            ShortcutAction.seekForward30
        )
        XCTAssertEqual(ShortcutMapping.action(forKey: "up"), ShortcutAction.volumeUp)
        XCTAssertEqual(ShortcutMapping.action(forKey: "down"), ShortcutAction.volumeDown)
        XCTAssertEqual(ShortcutMapping.action(forKey: "m"), ShortcutAction.toggleMute)
        XCTAssertEqual(ShortcutMapping.action(forKey: "f"), ShortcutAction.toggleFullscreen)
        XCTAssertEqual(ShortcutMapping.action(forKey: "escape"), ShortcutAction.exitFullscreenOrClose)
        XCTAssertEqual(ShortcutMapping.action(forKey: "1", modifiers: [.command]), ShortcutAction.navigateLibrary)
        XCTAssertEqual(ShortcutMapping.action(forKey: "2", modifiers: [.command]), ShortcutAction.navigatePlayer)
        XCTAssertEqual(ShortcutMapping.action(forKey: "3", modifiers: [.command]), ShortcutAction.navigateSettings)
        XCTAssertNil(ShortcutMapping.action(forKey: ","))
        XCTAssertEqual(
            ShortcutMapping.action(forKey: ",", modifiers: [.command]),
            ShortcutAction.openSettings
        )
        XCTAssertNil(ShortcutMapping.action(forKey: "unknown-key"))

        // Every action appears at least once and displayActions is deduplicated.
        for action in ShortcutAction.allCases {
            XCTAssertFalse(ShortcutMapping.bindings(for: action).isEmpty, "\(action)")
        }
        XCTAssertEqual(
            Set(ShortcutMapping.displayActions).count,
            ShortcutMapping.displayActions.count
        )
        XCTAssertEqual(ShortcutMapping.displayString(for: .togglePlayPause), "Space / K")
        XCTAssertEqual(ShortcutMapping.displayString(for: .seekBackward30), "⇧←")
        XCTAssertEqual(ShortcutMapping.displayString(for: .navigateLibrary), "⌘1")

        // UIKit arrow constants normalize back to logical keys for UIKeyCommand.
        XCTAssertEqual(ShortcutMapping.normalizeKey(" "), "space")
        XCTAssertEqual(ShortcutMapping.normalizeKey("\u{F702}"), "left")
        XCTAssertEqual(ShortcutMapping.normalizeKey("\u{F703}"), "right")
        XCTAssertEqual(ShortcutMapping.normalizeKey("\u{F700}"), "up")
        XCTAssertEqual(ShortcutMapping.normalizeKey("\u{F701}"), "down")
        XCTAssertEqual(ShortcutMapping.normalizeKey("\u{1B}"), "escape")
        XCTAssertEqual(ShortcutMapping.normalizeKey("\u{7F}"), "backspace")
        XCTAssertEqual(ShortcutMapping.uiKeyInput(for: "space"), " ")
        XCTAssertEqual(ShortcutMapping.uiKeyInput(for: "left"), "\u{F702}")
        XCTAssertEqual(ShortcutMapping.uiKeyInput(for: "escape"), "\u{1B}")
    }
}
