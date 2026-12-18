import XCTest
@testable import LuminaCoreKit

final class BridgeDTOTests: XCTestCase {
    private let decoder = JSONDecoder()

    private func decode<T: Decodable>(_ type: T.Type, from json: String) throws -> T {
        try decoder.decode(type, from: Data(json.utf8))
    }

    private let capabilitiesJSON = """
    {
      "api_version": 1,
      "supported_commands": [
        "load", "play", "pause", "toggle_pause", "stop", "seek_absolute",
        "seek_relative", "set_volume", "set_mute", "set_speed",
        "set_audio_track", "set_subtitle_track", "resize_viewport",
        "set_hwdec_mode", "set_ab_loop"
      ],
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
      "supports_external_subtitle": false,
      "supports_ass_styling": false,
      "supports_dual_subtitles": false,
      "supports_subtitle_delay": false,
      "supports_subtitle_style": false,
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
        "features": [
          "network_uri_source", "local_path_source", "audio_track_selection",
          "subtitle_track_selection", "ab_loop"
        ],
        "hwdec": {"modes": ["auto-safe", "videotoolbox"]},
        "volume_min": 0.0,
        "volume_max": 100.0,
        "speed_range": {"min": 0.25, "max": 4.0},
        "revision": 0
      }
    }
    """

    func testCapabilitiesDecodeAndFeatureGating() throws {
        let capabilities = try decode(BridgeCapabilities.self, from: capabilitiesJSON)

        XCTAssertEqual(capabilities.apiVersion, 1)
        XCTAssertEqual(capabilities.volumeMaxPercent, 100)
        XCTAssertEqual(capabilities.volumeCeiling, 100.0)
        XCTAssertEqual(capabilities.speedRange.min, 0.25)
        XCTAssertEqual(capabilities.speedRange.max, 4.0)
        XCTAssertEqual(capabilities.hwdecModes, ["auto-safe", "videotoolbox"])

        // Supported AVFoundation v1 features stay visible.
        XCTAssertTrue(capabilities.supports(.localPlayback))
        XCTAssertTrue(capabilities.supports(.networkPlayback))
        XCTAssertTrue(capabilities.supports(.abLoop))
        XCTAssertTrue(capabilities.supports(.trackSelection))
        XCTAssertTrue(capabilities.supportsFeature(.localPlayback))
        XCTAssertTrue(capabilities.supportsFeature(.abLoop))
        XCTAssertTrue(capabilities.showsTrackSelectionControls)
        XCTAssertEqual(capabilities.genericCapabilities?.revision, 0)
        XCTAssertTrue(capabilities.supportsAudioTrackSelection)
        XCTAssertTrue(capabilities.supportsSubtitleTrackSelection)
        XCTAssertEqual(capabilities.clampedVolume(180.0), 100.0)
        XCTAssertEqual(capabilities.clampedSpeed(9.0), 4.0)

        // Unimplemented host features render unavailable, not Supported.
        XCTAssertFalse(capabilities.supports(.externalSubtitles))
        XCTAssertFalse(capabilities.supports(.chapters))
        XCTAssertFalse(capabilities.supports(.screenshot))
        XCTAssertFalse(capabilities.supports(.videoTransform))
        XCTAssertFalse(capabilities.supports(.videoAdjustments))
        XCTAssertFalse(capabilities.supports(.statistics))
        XCTAssertFalse(capabilities.supportsFeature(.externalSubtitles))
        XCTAssertFalse(capabilities.supportsFeature(.chapters))
        XCTAssertFalse(capabilities.supportsFeature(.screenshot))
        XCTAssertFalse(capabilities.supportsBackgroundAudio)
        XCTAssertFalse(capabilities.supportsPictureInPicture)
        XCTAssertFalse(capabilities.supportsStats)

        // Unsupported desktop/mpv features hide their controls.
        XCTAssertFalse(capabilities.supports(.assStyling))
        XCTAssertFalse(capabilities.supports(.audioEqualizer))
        XCTAssertFalse(capabilities.supports(.audioDelay))
        XCTAssertFalse(capabilities.supports(.audioNormalization))
        XCTAssertFalse(capabilities.supports(.deinterlace))
        XCTAssertFalse(capabilities.supports(.deband))
        XCTAssertFalse(capabilities.supports(.interpolation))
        XCTAssertFalse(capabilities.supports(.glslShaders))
        XCTAssertFalse(capabilities.supports(.toneMappingModes))
        XCTAssertFalse(capabilities.supports(.ytdl))
        XCTAssertFalse(capabilities.supports(.ffmpeg))
        XCTAssertFalse(capabilities.showsEqualizerControls)
        XCTAssertFalse(capabilities.showsAssStyleControls)
        XCTAssertFalse(capabilities.showsFrameStepControls)
        XCTAssertFalse(capabilities.showsDeinterlaceControls)

        XCTAssertTrue(capabilities.supportsCommand("load"))
        XCTAssertTrue(capabilities.supportsCommand("set_volume"))
        XCTAssertTrue(capabilities.supportsCommand("set_ab_loop"))
        XCTAssertFalse(capabilities.supportsCommand("take_screenshot"))
        XCTAssertFalse(capabilities.supportsCommand("seek_chapter"))
        XCTAssertFalse(capabilities.supportsCommand("add_external_subtitle"))
        XCTAssertFalse(capabilities.supportsCommand("set_video_transform"))
        XCTAssertFalse(capabilities.supportsCommand("set_video_adjustments"))
        XCTAssertFalse(capabilities.supportsCommand("set_audio_equalizer"))
        XCTAssertTrue(capabilities.acceptsHwdecMode("auto-safe"))
        XCTAssertTrue(capabilities.acceptsHwdecMode("videotoolbox"))
        XCTAssertFalse(capabilities.acceptsHwdecMode("off"))
    }

    func testInitResponseAndHealthDecode() throws {
        let initJSON = """
        {
          "ok": true,
          "bridgeVersion": "0.1.0",
          "coreVersion": "0.1.0",
          "capabilities": \(capabilitiesJSON)
        }
        """
        let initResponse = try decode(BridgeInitResponse.self, from: initJSON)
        XCTAssertTrue(initResponse.ok)
        XCTAssertEqual(initResponse.bridgeVersion, "0.1.0")
        XCTAssertEqual(initResponse.coreVersion, "0.1.0")
        XCTAssertEqual(initResponse.capabilities.apiVersion, 1)

        let healthJSON = """
        {
          "bridgeVersion": "0.1.0",
          "coreVersion": "0.1.0",
          "apiVersion": 1,
          "target": "ios",
          "capabilities": \(capabilitiesJSON)
        }
        """
        let health = try decode(BridgeHealth.self, from: healthJSON)
        XCTAssertEqual(health.target, "ios")
        XCTAssertEqual(health.apiVersion, 1)
        XCTAssertEqual(health.bridgeVersion, initResponse.bridgeVersion)
    }

    func testSnapshotAndEventsDecodeFromRustWireJSON() throws {
        let snapshotJSON = """
        {
          "status": "playing",
          "source": {"local_path": "/sandbox/movie.mp4"},
          "title": "movie.mp4",
          "position": 12.5,
          "duration": 120.0,
          "volume": 80.0,
          "muted": false,
          "speed": 1.25,
          "buffering": false,
          "buffering_percent": null,
          "audio_tracks": [{
            "id": 1,
            "track_type": "audio",
            "title": null,
            "lang": "eng",
            "codec": "aac",
            "selected": true,
            "external": false,
            "external_filename": null,
            "default": true
          }],
          "subtitle_tracks": [],
          "active_audio_track": 1,
          "active_subtitle_track": null,
          "subtitle_visible": true,
          "chapters": [{"index": 0, "title": "Intro", "start_secs": 0.0}],
          "current_chapter": 0,
          "hwdec_requested": "auto-safe",
          "hwdec_in_use": null,
          "viewport": {"width": 1179, "height": 2556},
          "playlist": {
            "items": [{
              "title": "movie.mp4",
              "source": {"local_path": "/sandbox/movie.mp4"},
              "duration": 120.0
            }],
            "cursor": 0,
            "repeat": "off"
          }
        }
        """
        let snapshot = try decode(BridgeSnapshot.self, from: snapshotJSON)
        XCTAssertEqual(snapshot.status, "playing")
        XCTAssertEqual(snapshot.source, .localPath("/sandbox/movie.mp4"))
        XCTAssertEqual(snapshot.title, "movie.mp4")
        XCTAssertEqual(snapshot.position, 12.5)
        XCTAssertEqual(snapshot.volume, 80.0)
        XCTAssertEqual(snapshot.audioTracks.count, 1)
        XCTAssertEqual(snapshot.audioTracks[0].trackType, "audio")
        XCTAssertEqual(snapshot.activeAudioTrack, 1)
        XCTAssertNil(snapshot.hwdecInUse)
        XCTAssertEqual(snapshot.viewport.width, 1179)
        XCTAssertEqual(snapshot.viewport.height, 2556)
        XCTAssertEqual(snapshot.chapters.first?.title, "Intro")
        XCTAssertEqual(snapshot.playlist.items.count, 1)
        XCTAssertEqual(snapshot.playlist.cursor, 0)
        XCTAssertEqual(snapshot.playlist.repeat, "off")

        let eventsJSON = """
        {"events": [
          {"event": "state_changed"},
          {"event": "osd", "kind": "volume", "text": "Volume 80%"},
          {"event": "notice", "text": "auto skipped"}
        ]}
        """
        let response = try decode(BridgeEventsResponse.self, from: eventsJSON)
        XCTAssertEqual(response.events.count, 3)
        XCTAssertEqual(response.events[0].event, "state_changed")
        XCTAssertNil(response.events[0].text)
        XCTAssertEqual(response.events[1].kind, "volume")
        XCTAssertEqual(response.events[1].text, "Volume 80%")
        XCTAssertEqual(response.events[2].text, "auto skipped")
    }

    func testHostOpsDecodeSubsetAndUnknownOpsFallBack() throws {
        let opsJSON = """
        [
          {
            "seq": 1,
            "generation": 1,
            "op": "load",
            "source": {"local_path": "/sandbox/movie.mp4"},
            "start_position_secs": 4.5
          },
          {"seq": 2, "generation": 1, "op": "play"},
          {"seq": 3, "generation": 1, "op": "seek", "position_secs": 12.0},
          {"seq": 4, "generation": 1, "op": "set_volume", "volume_percent": 100.0},
          {"seq": 5, "generation": 1, "op": "set_mute", "muted": true},
          {"seq": 6, "generation": 1, "op": "set_speed", "speed": 1.5},
          {"seq": 7, "generation": 1, "op": "set_viewport", "width": 1179, "height": 2556},
          {"seq": 8, "generation": 1, "op": "set_ab_loop", "a": 1.0, "b": null},
          {"seq": 9, "generation": 1, "op": "seek_chapter", "index": 2},
          {
            "seq": 10,
            "generation": 1,
            "op": "take_screenshot",
            "path": "/sandbox/shot.png",
            "mode": "video"
          },
          {"seq": 11, "generation": 1, "op": "set_video_transform", "transform": {}}
        ]
        """
        let ops = try decoder.decode([BridgeOp].self, from: Data(opsJSON.utf8))
        XCTAssertEqual(ops.count, 11)
        XCTAssertEqual(ops[0].kind, .load(source: .localPath("/sandbox/movie.mp4"), startPositionSecs: 4.5))
        XCTAssertEqual(ops[1].kind, .play)
        XCTAssertEqual(ops[2].kind, .seek(positionSecs: 12.0))
        XCTAssertEqual(ops[3].kind, .setVolume(volumePercent: 100.0))
        XCTAssertEqual(ops[4].kind, .setMute(muted: true))
        XCTAssertEqual(ops[5].kind, .setSpeed(speed: 1.5))
        XCTAssertEqual(ops[6].kind, .setViewport(width: 1179, height: 2556))
        XCTAssertEqual(ops[7].kind, .setAbLoop(a: 1.0, b: nil))
        XCTAssertEqual(ops[8].kind, .seekChapter(index: 2))
        XCTAssertEqual(ops[9].kind, .takeScreenshot(path: "/sandbox/shot.png", mode: "video"))
        // Ops outside the P0 Swift subset decode as unsupported so poll_ops
        // stays resilient before C4 expands the host.
        XCTAssertEqual(ops[10].kind, .unsupported(op: "set_video_transform"))

        // Round-trip an op through encode/decode.
        let encoded = try JSONEncoder().encode(ops[6])
        let decoded = try decoder.decode(BridgeOp.self, from: encoded)
        XCTAssertEqual(decoded, ops[6])
    }

    func testBridgeActionAndMediaSourceRoundTrip() throws {
        let actionsJSON = """
        [
          {"action": "open_source", "source": {"local_path": "/sandbox/a.mp4"}},
          {"action": "open_source", "source": {"uri": "https://example.com/live.m3u8"}},
          {"action": "play"},
          {"action": "toggle_pause"},
          {"action": "seek_absolute", "seconds": 12.5},
          {"action": "seek_relative", "delta_secs": -5.0},
          {"action": "set_volume", "volume": 80.0},
          {"action": "set_muted", "muted": true},
          {"action": "set_speed", "speed": 1.25},
          {"action": "set_hwdec", "mode": "videotoolbox"},
          {"action": "set_ab_loop", "a": 1.0, "b": null}
        ]
        """
        let actions = try decoder.decode([BridgeAction].self, from: Data(actionsJSON.utf8))
        XCTAssertEqual(actions.count, 11)
        XCTAssertEqual(actions[0], .openSource(.localPath("/sandbox/a.mp4")))
        XCTAssertEqual(actions[1], .openSource(.uri("https://example.com/live.m3u8")))
        XCTAssertEqual(actions[2], .play)
        XCTAssertEqual(actions[3], .togglePause)
        XCTAssertEqual(actions[4], .seekAbsolute(seconds: 12.5))
        XCTAssertEqual(actions[5], .seekRelative(deltaSecs: -5.0))
        XCTAssertEqual(actions[6], .setVolume(volume: 80.0))
        XCTAssertEqual(actions[7], .setMuted(muted: true))
        XCTAssertEqual(actions[8], .setSpeed(speed: 1.25))
        XCTAssertEqual(actions[9], .setHwdec(mode: "videotoolbox"))
        XCTAssertEqual(actions[10], .setAbLoop(a: 1.0, b: nil))

        for action in actions {
            let data = try JSONEncoder().encode(action)
            let roundTripped = try decoder.decode(BridgeAction.self, from: data)
            XCTAssertEqual(roundTripped, action)
        }
    }
}
