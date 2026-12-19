import XCTest
@testable import LuminaCoreKit

final class SystemIntegrationTests: XCTestCase {
    private let decoder = JSONDecoder()

    private func decode<T: Decodable>(_ type: T.Type, from json: String) throws -> T {
        try decoder.decode(type, from: Data(json.utf8))
    }

    private func capabilitiesJSON(
        backgroundAudio: Bool = false,
        pictureInPicture: Bool = false,
        miniPlayer: Bool? = nil,
        mediaSession: Bool? = nil,
        parity: String? = nil,
        p2: String? = nil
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
            "\"supports_background_audio\": \(backgroundAudio)",
            "\"supports_picture_in_picture\": \(pictureInPicture)",
            "\"supports_track_select\": true",
            "\"supports_external_subtitle\": true",
            "\"supports_ass_styling\": false",
            "\"supports_dual_subtitles\": false",
            "\"supports_subtitle_delay\": false",
            "\"supports_subtitle_style\": true",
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
        if let miniPlayer { fields.append("\"supports_mini_player\": \(miniPlayer)") }
        if let mediaSession { fields.append("\"supports_media_session\": \(mediaSession)") }
        if let parity { fields.append("\"parityCapabilities\": \(parity)") }
        if let p2 { fields.append("\"p2Capabilities\": \(p2)") }
        return "{ \(fields.joined(separator: ", ")) }"
    }

    func testSystemIntegrationLegacyAndParityProjection() throws {
        // Raw legacy iOS flags (including the additive mini-player/media-session
        // flags) drive the new features when parity/p2 projections are absent.
        let legacy = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                backgroundAudio: true,
                pictureInPicture: true,
                miniPlayer: true,
                mediaSession: true
            )
        )
        XCTAssertTrue(legacy.supportsFeature(.backgroundAudio))
        XCTAssertTrue(legacy.supportsFeature(.miniPlayer))
        XCTAssertTrue(legacy.supportsFeature(.pictureInPicture))
        XCTAssertTrue(legacy.supportsFeature(.mediaSession))
        XCTAssertTrue(legacy.showsBackgroundAudioControls)
        XCTAssertTrue(legacy.showsMiniPlayerControls)
        XCTAssertTrue(legacy.showsPictureInPictureControls)
        XCTAssertTrue(legacy.showsMediaSessionControls)
        XCTAssertTrue(legacy.supportsBackgroundAudioFeature)
        XCTAssertTrue(legacy.supportsMiniPlayerFeature)
        XCTAssertTrue(legacy.supportsPictureInPictureFeature)
        XCTAssertTrue(legacy.supportsMediaSessionFeature)

        // Older bridge JSON without the additive system flags decodes with the
        // new features conservatively disabled.
        let old = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(backgroundAudio: false, pictureInPicture: false)
        )
        XCTAssertNil(old.supportsMiniPlayer)
        XCTAssertNil(old.supportsMediaSession)
        XCTAssertFalse(old.supportsFeature(.backgroundAudio))
        XCTAssertFalse(old.supportsFeature(.miniPlayer))
        XCTAssertFalse(old.supportsFeature(.pictureInPicture))
        XCTAssertFalse(old.supportsFeature(.mediaSession))

        // Legacy p2 aliases are the fallback when parityCapabilities is absent.
        let p2Fallback = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                p2: """
                {
                  "background_audio_mini_player": true,
                  "media_session": true
                }
                """
            )
        )
        XCTAssertTrue(p2Fallback.supportsFeature(.backgroundAudio))
        XCTAssertTrue(p2Fallback.supportsFeature(.miniPlayer))
        XCTAssertTrue(p2Fallback.supportsFeature(.mediaSession))
        XCTAssertFalse(p2Fallback.supportsFeature(.pictureInPicture))

        // Canonical parityCapabilities wins over divergent legacy/p2 fields.
        let canonicalTrue = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                backgroundAudio: false,
                pictureInPicture: false,
                parity: """
                {"features": ["background_audio", "mini_player", "media_session"]}
                """
            )
        )
        XCTAssertTrue(canonicalTrue.supportsFeature(.backgroundAudio))
        XCTAssertTrue(canonicalTrue.supportsFeature(.miniPlayer))
        XCTAssertTrue(canonicalTrue.supportsFeature(.mediaSession))

        let canonicalFalse = try decode(
            BridgeCapabilities.self,
            from: capabilitiesJSON(
                backgroundAudio: true,
                miniPlayer: true,
                mediaSession: true,
                parity: "{\"features\": []}"
            )
        )
        XCTAssertFalse(canonicalFalse.supportsFeature(.backgroundAudio))
        XCTAssertFalse(canonicalFalse.supportsFeature(.miniPlayer))
        XCTAssertFalse(canonicalFalse.supportsFeature(.mediaSession))
        // PiP has no parity flag and still follows the host capability.
        XCTAssertFalse(canonicalFalse.supportsFeature(.pictureInPicture))
    }

    func testNowPlayingModelNormalizesSnapshotAndClearsInactiveMedia() throws {
        let playingJSON = """
        {
          "status": "playing",
          "source": {"local_path": "/sandbox/movie.mp4"},
          "title": "  Movie Title  ",
          "position": 12.5,
          "duration": 120.17,
          "volume": 100,
          "muted": false,
          "speed": 1.25,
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
          "has_video": true,
          "artist": "  Artist  ",
          "album": "  Album "
        }
        """
        let snapshot = try decode(BridgeSnapshot.self, from: playingJSON)
        XCTAssertTrue(snapshot.hasVideo)
        XCTAssertEqual(snapshot.artist, "  Artist  ")
        XCTAssertEqual(snapshot.album, "  Album ")

        let playing = NowPlayingModel(snapshot: snapshot)
        XCTAssertEqual(playing.title, "Movie Title")
        XCTAssertEqual(playing.artist, "Artist")
        XCTAssertEqual(playing.album, "Album")
        XCTAssertEqual(playing.durationSecs, 120.17)
        XCTAssertEqual(playing.positionSecs, 12.5)
        XCTAssertEqual(playing.playbackRate, 1.25)
        XCTAssertEqual(playing.state, .playing)
        XCTAssertFalse(playing.shouldClear)
        XCTAssertTrue(playing.isActive)

        // Paused reports rate 0 but stays published; clamping keeps position in range.
        let paused = NowPlayingModel(
            title: "Movie",
            artist: "Artist",
            album: "Album",
            durationSecs: 100,
            positionSecs: 250,
            playbackRate: 1.5,
            state: .paused
        )
        XCTAssertEqual(paused.positionSecs, 100)
        XCTAssertEqual(paused.playbackRate, 0)
        XCTAssertFalse(paused.shouldClear)

        // Non-finite values sanitize without crashing.
        let sanitized = NowPlayingModel(
            title: "Movie",
            durationSecs: .nan,
            positionSecs: .infinity,
            playbackRate: .nan,
            state: .playing
        )
        XCTAssertEqual(sanitized.durationSecs, 0)
        XCTAssertEqual(sanitized.positionSecs, 0)
        XCTAssertEqual(sanitized.playbackRate, 1.0)
        XCTAssertNil(sanitized.artist)
        XCTAssertNil(sanitized.album)

        // Stopped/idle snapshots clear the now playing center.
        let legacyIdle = try decode(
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
        XCTAssertFalse(legacyIdle.hasVideo)
        XCTAssertNil(legacyIdle.artist)
        XCTAssertNil(legacyIdle.album)
        let idle = NowPlayingModel(snapshot: legacyIdle)
        XCTAssertEqual(idle.state, .stopped)
        XCTAssertTrue(idle.shouldClear)
    }

    func testRemoteCommandMappingTargetsBridgeCoreActions() {
        XCTAssertEqual(SystemRemoteCommand.play.bridgeAction, Optional(BridgeAction.play))
        XCTAssertEqual(SystemRemoteCommand.pause.bridgeAction, Optional(BridgeAction.pause))
        XCTAssertEqual(SystemRemoteCommand.togglePlayPause.bridgeAction, Optional(BridgeAction.togglePause))
        XCTAssertEqual(SystemRemoteCommand.nextTrack.bridgeAction, Optional(BridgeAction.nextTrack))
        XCTAssertEqual(SystemRemoteCommand.previousTrack.bridgeAction, Optional(BridgeAction.previousTrack))
        XCTAssertEqual(
            SystemRemoteCommand.changePosition(42.5).bridgeAction,
            Optional(BridgeAction.seekAbsolute(seconds: 42.5))
        )
        XCTAssertEqual(
            SystemRemoteCommand.changePosition(-3).bridgeAction,
            Optional(BridgeAction.seekAbsolute(seconds: 0))
        )
        XCTAssertNil(SystemRemoteCommand.changePosition(.nan).bridgeAction)
        XCTAssertEqual(
            SystemRemoteCommand.skipForward(10).bridgeAction,
            Optional(BridgeAction.seekRelative(deltaSecs: 10))
        )
        XCTAssertEqual(
            SystemRemoteCommand.skipBackward(15).bridgeAction,
            Optional(BridgeAction.seekRelative(deltaSecs: -15))
        )
        XCTAssertNil(SystemRemoteCommand.skipForward(.infinity).bridgeAction)
    }

    func testAudioSessionMiniPlayerAndPictureInPicturePolicies() {
        // Interruption begin pauses only when playing; ended resumes only with
        // wasPlaying + shouldResume.
        XCTAssertEqual(
            AudioSessionPolicy.interruptionAction(phase: .began, wasPlaying: true, shouldResume: false),
            .pause
        )
        XCTAssertEqual(
            AudioSessionPolicy.interruptionAction(phase: .began, wasPlaying: false, shouldResume: false),
            .none
        )
        XCTAssertEqual(
            AudioSessionPolicy.interruptionAction(phase: .ended, wasPlaying: true, shouldResume: true),
            .resume
        )
        XCTAssertEqual(
            AudioSessionPolicy.interruptionAction(phase: .ended, wasPlaying: true, shouldResume: false),
            .none
        )
        XCTAssertEqual(AudioSessionPolicy.routeChangeAction(oldDeviceUnavailable: true), .pause)
        XCTAssertEqual(AudioSessionPolicy.routeChangeAction(oldDeviceUnavailable: false), .none)

        XCTAssertTrue(AudioSessionPolicy.shouldActivate(status: "playing", hasSource: true))
        XCTAssertTrue(AudioSessionPolicy.shouldActivate(status: "paused", hasSource: true))
        XCTAssertTrue(AudioSessionPolicy.shouldActivate(status: "loading", hasSource: true))
        XCTAssertFalse(AudioSessionPolicy.shouldActivate(status: "playing", hasSource: false))
        XCTAssertFalse(AudioSessionPolicy.shouldActivate(status: "stopped", hasSource: true))
        XCTAssertTrue(AudioSessionPolicy.shouldDeactivate(status: "idle", hasSource: false))

        // PiP requires capability + device support + a video track.
        XCTAssertEqual(
            PictureInPicturePolicy.availability(
                capabilityEnabled: true,
                deviceSupported: true,
                hasVideo: true
            ),
            .available
        )
        XCTAssertEqual(
            PictureInPicturePolicy.availability(
                capabilityEnabled: false,
                deviceSupported: true,
                hasVideo: true
            ),
            .capabilityDisabled
        )
        XCTAssertEqual(
            PictureInPicturePolicy.availability(
                capabilityEnabled: true,
                deviceSupported: false,
                hasVideo: true
            ),
            .deviceUnsupported
        )
        XCTAssertEqual(
            PictureInPicturePolicy.availability(
                capabilityEnabled: true,
                deviceSupported: true,
                hasVideo: false
            ),
            .noVideo
        )
        XCTAssertFalse(PictureInPictureAvailability.noVideo.isAvailable)

        XCTAssertTrue(
            MiniPlayerPolicy.shouldShow(
                capabilityEnabled: true,
                hasSource: true,
                status: "playing",
                isFullScreenPresented: false
            )
        )
        XCTAssertTrue(
            MiniPlayerPolicy.shouldShow(
                capabilityEnabled: true,
                hasSource: true,
                status: "paused",
                isFullScreenPresented: false
            )
        )
        XCTAssertFalse(
            MiniPlayerPolicy.shouldShow(
                capabilityEnabled: false,
                hasSource: true,
                status: "playing",
                isFullScreenPresented: false
            )
        )
        XCTAssertFalse(
            MiniPlayerPolicy.shouldShow(
                capabilityEnabled: true,
                hasSource: true,
                status: "playing",
                isFullScreenPresented: true
            )
        )
        XCTAssertFalse(
            MiniPlayerPolicy.shouldShow(
                capabilityEnabled: true,
                hasSource: false,
                status: "idle",
                isFullScreenPresented: false
            )
        )
    }
}
