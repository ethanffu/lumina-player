import XCTest
@testable import LuminaCoreKit

final class PlaybackCapabilitiesTests: XCTestCase {
    private let decoder = JSONDecoder()
    private let encoder = JSONEncoder()

    private let genericJSON = """
    {
      "features": [
        "network_uri_source",
        "local_path_source",
        "audio_track_selection",
        "subtitle_track_selection",
        "ab_loop"
      ],
      "hwdec": {"modes": ["auto-safe", "videotoolbox"]},
      "volume_min": 0.0,
      "volume_max": 100.0,
      "speed_range": {"min": 0.25, "max": 4.0},
      "revision": 0
    }
    """

    func testGenericCapabilitiesDecodeAndGateFeatures() throws {
        let caps = try decoder.decode(
            PlaybackCapabilities.self,
            from: Data(genericJSON.utf8)
        )
        XCTAssertEqual(caps.revision, 0)
        XCTAssertEqual(caps.volumeMin, 0.0)
        XCTAssertEqual(caps.volumeMax, 100.0)
        XCTAssertEqual(caps.speedRange.min, 0.25)
        XCTAssertEqual(caps.speedRange.max, 4.0)
        XCTAssertEqual(caps.hwdec.modes, ["auto-safe", "videotoolbox"])
        XCTAssertTrue(caps.acceptsHwdecMode("videotoolbox"))

        XCTAssertTrue(caps.supportsFeature("local_path_source"))
        XCTAssertTrue(caps.supportsFeature("audio_track_selection"))
        XCTAssertTrue(caps.supportsAudioTrackSelection)
        XCTAssertTrue(caps.supportsSubtitleTrackSelection)
        XCTAssertTrue(caps.supportsTrackSelection)
        XCTAssertFalse(caps.supportsVolumeBoost)
        XCTAssertTrue(caps.supportsFeature("ab_loop"))
        XCTAssertFalse(caps.supportsFeature("external_subtitles"))
        XCTAssertFalse(caps.supportsFeature("chapters"))
        XCTAssertFalse(caps.supportsFeature("screenshot"))
        XCTAssertFalse(caps.supportsFeature("video_transform"))
        XCTAssertFalse(caps.supportsFeature("video_adjustments"))
        XCTAssertFalse(caps.supportsFeature("stats"))
        XCTAssertFalse(caps.supportsFeature("glsl_shaders"))
        XCTAssertFalse(caps.supportsFeature("audio_equalizer"))
        XCTAssertFalse(caps.supportsFeature("volume_boost"))

        XCTAssertEqual(caps.clampVolume(150.0), 100.0)
        XCTAssertEqual(caps.clampVolume(-20.0), 0.0)
        XCTAssertEqual(caps.clampVolume(.nan), 100.0)
        XCTAssertEqual(caps.clampSpeed(8.0), 4.0)
        XCTAssertEqual(caps.clampSpeed(0.1), 0.25)
        XCTAssertEqual(caps.clampSpeed(1.256), 1.26)
        XCTAssertEqual(caps.clampSpeed(.infinity), 1.0)
        XCTAssertEqual(caps.clampSpeed(-.infinity), 1.0)
        XCTAssertEqual(caps.clampSpeed(.nan), 1.0)
    }

    func testLegacyCapabilitiesDecodeWithoutGenericField() throws {
        let legacyJSON = """
        {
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
          "supports_track_select": false,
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
          "supports_hwdec_control": false
        }
        """
        let caps = try decoder.decode(
            BridgeCapabilities.self,
            from: Data(legacyJSON.utf8)
        )
        XCTAssertNil(caps.genericCapabilities)
        XCTAssertFalse(caps.supports(.trackSelection))
        XCTAssertFalse(caps.showsTrackSelectionControls)
        XCTAssertFalse(caps.supportsAudioTrackSelection)
        XCTAssertFalse(caps.supportsSubtitleTrackSelection)
        XCTAssertTrue(caps.supports(.localPlayback))
        XCTAssertTrue(caps.supports(.networkPlayback))
        XCTAssertTrue(caps.supports(.abLoop))
        XCTAssertFalse(caps.supports(.externalSubtitles))
        XCTAssertFalse(caps.supports(.chapters))
        XCTAssertFalse(caps.supports(.screenshot))
        XCTAssertFalse(caps.supports(.videoTransform))
        XCTAssertFalse(caps.supports(.videoAdjustments))
        XCTAssertFalse(caps.supports(.statistics))
        XCTAssertEqual(caps.clampedVolume(180.0), 100.0)
        XCTAssertEqual(caps.clampedSpeed(9.0), 4.0)
        XCTAssertEqual(caps.clampedSpeed(0.1), 0.25)
    }

    func testTrackActionsAndOpsRoundTrip() throws {
        let actions: [BridgeAction] = [
            .setAudioTrack(trackId: 2),
            .setSubtitleTrack(trackId: nil),
            .setSubtitleTrack(trackId: 1),
            .playPlaylistIndex(index: 3),
            .removePlaylistItem(index: 1),
            .clearPlaylist,
            .setRepeatMode(mode: "repeat_all"),
            .addExternalSubtitle(path: "/sandbox/subs.srt")
        ]
        for action in actions {
            let data = try encoder.encode(action)
            let decoded = try decoder.decode(BridgeAction.self, from: data)
            XCTAssertEqual(decoded, action)
        }

        let opJSON = """
        [
          {"seq": 20, "generation": 4, "op": "set_audio_track", "track_id": 2},
          {"seq": 21, "generation": 4, "op": "set_subtitle_track", "track_id": null}
        ]
        """
        let ops = try decoder.decode([BridgeOp].self, from: Data(opJSON.utf8))
        XCTAssertEqual(ops[0].kind, .setAudioTrack(trackId: 2))
        XCTAssertEqual(ops[1].kind, .setSubtitleTrack(trackId: nil))
        for op in ops {
            let data = try encoder.encode(op)
            let decoded = try decoder.decode(BridgeOp.self, from: data)
            XCTAssertEqual(decoded, op)
        }
    }
}
