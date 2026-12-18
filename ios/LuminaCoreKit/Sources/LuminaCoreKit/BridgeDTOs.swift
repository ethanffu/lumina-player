import Foundation

/// `MediaSource` mirroring `lumina_core::backend::MediaSource` serde JSON.
public enum MediaSource: Codable, Equatable, Sendable {
    case localPath(String)
    case uri(String)
    case fileDescriptor(fd: Int32, displayName: String)

    private struct FileDescriptorPayload: Codable, Equatable, Sendable {
        let fd: Int32
        let display_name: String
    }

    private enum CodingKeys: String, CodingKey {
        case localPath = "local_path"
        case uri
        case fileDescriptor = "file_descriptor"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if let path = try container.decodeIfPresent(String.self, forKey: .localPath) {
            self = .localPath(path)
        } else if let uri = try container.decodeIfPresent(String.self, forKey: .uri) {
            self = .uri(uri)
        } else if let fd = try container.decodeIfPresent(FileDescriptorPayload.self, forKey: .fileDescriptor) {
            self = .fileDescriptor(fd: fd.fd, displayName: fd.display_name)
        } else {
            throw DecodingError.dataCorruptedError(
                forKey: .localPath,
                in: container,
                debugDescription: "MediaSource must contain local_path, uri or file_descriptor"
            )
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .localPath(let path):
            try container.encode(path, forKey: .localPath)
        case .uri(let uri):
            try container.encode(uri, forKey: .uri)
        case .fileDescriptor(let fd, let displayName):
            try container.encode(
                FileDescriptorPayload(fd: fd, display_name: displayName),
                forKey: .fileDescriptor
            )
        }
    }
}

/// Supported playback speed interval mirroring Rust `SpeedRange`.
public struct SpeedRange: Codable, Equatable, Sendable {
    public let min: Double
    public let max: Double

    public init(min: Double, max: Double) {
        self.min = min
        self.max = max
    }

    public func contains(_ speed: Double) -> Bool {
        speed.isFinite && speed >= min && speed <= max
    }

    /// Clamp a speed into the range using the same two-decimal rounding as
    /// Rust `SpeedRange::clamp` / `clamp_speed`.
    public func clamp(_ speed: Double) -> Double {
        guard speed.isFinite else {
            return Swift.min(Swift.max(1.0, min), max)
        }
        let clamped = Swift.min(Swift.max(speed, min), max)
        return (clamped * 100.0).rounded() / 100.0
    }
}

/// Hardware-decoding modes declared by the generic `PlaybackCapabilities`.
public struct PlaybackHwDecCapabilities: Codable, Equatable, Sendable {
    public let modes: [String]
}

/// Generic core capability projection mirroring
/// `lumina_core::backend::PlaybackCapabilities` serde JSON.
///
/// Exposed by the bridge under `playbackCapabilities` alongside the legacy
/// iOS capability flags. UI controls consult `supportsFeature(_:)`,
/// `clampVolume(_:)` and `clampSpeed(_:)` instead of hardcoding platform
/// limits.
public struct PlaybackCapabilities: Codable, Equatable, Sendable {
    public let features: [String]
    public let hwdec: PlaybackHwDecCapabilities
    public let volumeMin: Double
    public let volumeMax: Double
    public let speedRange: SpeedRange
    public let revision: Int

    private enum CodingKeys: String, CodingKey {
        case features
        case hwdec
        case volumeMin = "volume_min"
        case volumeMax = "volume_max"
        case speedRange = "speed_range"
        case revision
    }

    /// True when the backend declares the generic feature identifier
    /// (for example `audio_track_selection`, `local_path_source`).
    public func supportsFeature(_ feature: String) -> Bool {
        features.contains(feature)
    }

    public var supportsVolumeBoost: Bool {
        supportsFeature("volume_boost")
    }

    public var supportsLocalPathSource: Bool {
        supportsFeature("local_path_source")
    }

    public var supportsNetworkUriSource: Bool {
        supportsFeature("network_uri_source")
    }

    public var supportsAudioTrackSelection: Bool {
        supportsFeature("audio_track_selection")
    }

    public var supportsSubtitleTrackSelection: Bool {
        supportsFeature("subtitle_track_selection")
    }

    public var supportsTrackSelection: Bool {
        supportsAudioTrackSelection || supportsSubtitleTrackSelection
    }

    /// Clamp a volume percentage into the backend's inclusive volume range.
    public func clampVolume(_ volume: Double) -> Double {
        guard volume.isFinite else {
            return Swift.min(Swift.max(100.0, volumeMin), volumeMax)
        }
        return Swift.min(Swift.max(volume, volumeMin), volumeMax)
    }

    /// Clamp a playback speed into the backend's inclusive speed range.
    public func clampSpeed(_ speed: Double) -> Double {
        speedRange.clamp(speed)
    }

    /// True when the backend advertises the requested hwdec mode string.
    public func acceptsHwdecMode(_ mode: String) -> Bool {
        hwdec.modes.contains(mode)
    }
}

/// Static capability matrix returned by `lumina_ios_capabilities` and the
/// init response. Field names mirror `IosCapabilities` serde JSON.
public struct BridgeCapabilities: Codable, Equatable, Sendable {
    public let apiVersion: Int
    public let supportedCommands: [String]
    public let hwdecModes: [String]
    public let speedRange: SpeedRange
    public let volumeMaxPercent: Int
    public let supportsLocalPlayback: Bool
    public let supportsNetwork: Bool
    public let supportsDirectUrl: Bool
    public let supportsCustomHeaders: Bool
    public let supportsFd: Bool
    public let supportsSurface: Bool
    public let supportsBackgroundAudio: Bool
    public let supportsPictureInPicture: Bool
    public let supportsTrackSelect: Bool
    public let supportsExternalSubtitle: Bool
    public let supportsAssStyling: Bool
    public let supportsDualSubtitles: Bool
    public let supportsSubtitleDelay: Bool
    public let supportsSubtitleStyle: Bool
    public let supportsChapters: Bool
    public let supportsAbLoop: Bool
    public let supportsScreenshot: Bool
    public let supportsFrameStep: Bool
    public let supportsVideoTransform: Bool
    public let supportsVideoAdjustments: Bool
    public let supportsVideoCrop: Bool
    public let supportsDeinterlace: Bool
    public let supportsToneMappingModes: Bool
    public let supportsDeband: Bool
    public let supportsInterpolation: Bool
    public let supportsGlslShaders: Bool
    public let supportsAudioDelay: Bool
    public let supportsAudioEq: Bool
    public let supportsAudioNormalization: Bool
    public let supportsReplaygain: Bool
    public let supportsGapless: Bool
    public let supportsChannelMix: Bool
    public let supportsVisualizer: Bool
    public let supportsAudioDevices: Bool
    public let supportsNetworkConfig: Bool
    public let supportsYtdl: Bool
    public let supportsFfmpeg: Bool
    public let supportsEmbeddedSubtitleExtraction: Bool
    public let supportsStats: Bool
    public let supportsHwdecControl: Bool
    /// Generic core capability projection; optional so legacy bridge JSON
    /// without the field still decodes.
    public let playbackCapabilities: PlaybackCapabilities?

    private enum CodingKeys: String, CodingKey {
        case apiVersion = "api_version"
        case supportedCommands = "supported_commands"
        case hwdecModes = "hwdec_modes"
        case speedRange = "speed_range"
        case volumeMaxPercent = "volume_max_percent"
        case supportsLocalPlayback = "supports_local_playback"
        case supportsNetwork = "supports_network"
        case supportsDirectUrl = "supports_direct_url"
        case supportsCustomHeaders = "supports_custom_headers"
        case supportsFd = "supports_fd"
        case supportsSurface = "supports_surface"
        case supportsBackgroundAudio = "supports_background_audio"
        case supportsPictureInPicture = "supports_picture_in_picture"
        case supportsTrackSelect = "supports_track_select"
        case supportsExternalSubtitle = "supports_external_subtitle"
        case supportsAssStyling = "supports_ass_styling"
        case supportsDualSubtitles = "supports_dual_subtitles"
        case supportsSubtitleDelay = "supports_subtitle_delay"
        case supportsSubtitleStyle = "supports_subtitle_style"
        case supportsChapters = "supports_chapters"
        case supportsAbLoop = "supports_ab_loop"
        case supportsScreenshot = "supports_screenshot"
        case supportsFrameStep = "supports_frame_step"
        case supportsVideoTransform = "supports_video_transform"
        case supportsVideoAdjustments = "supports_video_adjustments"
        case supportsVideoCrop = "supports_video_crop"
        case supportsDeinterlace = "supports_deinterlace"
        case supportsToneMappingModes = "supports_tone_mapping_modes"
        case supportsDeband = "supports_deband"
        case supportsInterpolation = "supports_interpolation"
        case supportsGlslShaders = "supports_glsl_shaders"
        case supportsAudioDelay = "supports_audio_delay"
        case supportsAudioEq = "supports_audio_eq"
        case supportsAudioNormalization = "supports_audio_normalization"
        case supportsReplaygain = "supports_replaygain"
        case supportsGapless = "supports_gapless"
        case supportsChannelMix = "supports_channel_mix"
        case supportsVisualizer = "supports_visualizer"
        case supportsAudioDevices = "supports_audio_devices"
        case supportsNetworkConfig = "supports_network_config"
        case supportsYtdl = "supports_ytdl"
        case supportsFfmpeg = "supports_ffmpeg"
        case supportsEmbeddedSubtitleExtraction = "supports_embedded_subtitle_extraction"
        case supportsStats = "supports_stats"
        case supportsHwdecControl = "supports_hwdec_control"
        case playbackCapabilities
    }
}

/// Init response envelope from `lumina_ios_init` (camelCase wire keys).
public struct BridgeInitResponse: Codable, Equatable, Sendable {
    public let ok: Bool
    public let bridgeVersion: String
    public let coreVersion: String
    public let capabilities: BridgeCapabilities
}

/// Health/version summary shape reserved for the C3 C-ABI health helper.
public struct BridgeHealth: Codable, Equatable, Sendable {
    public let bridgeVersion: String
    public let coreVersion: String
    public let apiVersion: Int
    public let target: String
    public let capabilities: BridgeCapabilities
}

/// Logical viewport mirroring Rust `ViewportSize`.
public struct BridgeViewport: Codable, Equatable, Sendable {
    public let width: Int
    public let height: Int
}

/// Track entry mirroring `lumina_core::TrackInfo` serde JSON.
public struct BridgeTrack: Codable, Equatable, Sendable {
    public let id: Int64
    public let trackType: String
    public let title: String?
    public let lang: String?
    public let codec: String?
    public let selected: Bool
    public let external: Bool
    public let externalFilename: String?
    public let `default`: Bool

    private enum CodingKeys: String, CodingKey {
        case id
        case trackType = "track_type"
        case title
        case lang
        case codec
        case selected
        case external
        case externalFilename = "external_filename"
        case `default`
    }
}

/// Chapter entry mirroring `lumina_core::ChapterInfo` serde JSON.
public struct BridgeChapter: Codable, Equatable, Sendable {
    public let index: Int
    public let title: String
    public let startSecs: Double

    private enum CodingKeys: String, CodingKey {
        case index
        case title
        case startSecs = "start_secs"
    }
}

/// Playlist item mirroring `lumina_backend_ios::BridgePlaylistItem`.
public struct BridgePlaylistItem: Codable, Equatable, Sendable {
    public let title: String
    public let source: MediaSource
    public let duration: Double?
}

/// Playlist summary mirroring `lumina_backend_ios::BridgePlaylist`.
public struct BridgePlaylist: Codable, Equatable, Sendable {
    public let items: [BridgePlaylistItem]
    public let cursor: Int?
    public let `repeat`: String
}

/// Player snapshot mirroring `lumina_backend_ios::BridgeSnapshot` serde JSON.
public struct BridgeSnapshot: Codable, Equatable, Sendable {
    public let status: String
    public let source: MediaSource?
    public let title: String
    public let position: Double
    public let duration: Double
    public let volume: Double
    public let muted: Bool
    public let speed: Double
    public let buffering: Bool
    public let bufferingPercent: Int?
    public let audioTracks: [BridgeTrack]
    public let subtitleTracks: [BridgeTrack]
    public let activeAudioTrack: Int64?
    public let activeSubtitleTrack: Int64?
    public let subtitleVisible: Bool
    public let chapters: [BridgeChapter]
    public let currentChapter: Int?
    public let hwdecRequested: String
    public let hwdecInUse: String?
    public let lastError: String?
    public let viewport: BridgeViewport
    public let playlist: BridgePlaylist

    private enum CodingKeys: String, CodingKey {
        case status
        case source
        case title
        case position
        case duration
        case volume
        case muted
        case speed
        case buffering
        case bufferingPercent = "buffering_percent"
        case audioTracks = "audio_tracks"
        case subtitleTracks = "subtitle_tracks"
        case activeAudioTrack = "active_audio_track"
        case activeSubtitleTrack = "active_subtitle_track"
        case subtitleVisible = "subtitle_visible"
        case chapters
        case currentChapter = "current_chapter"
        case hwdecRequested = "hwdec_requested"
        case hwdecInUse = "hwdec_in_use"
        case lastError = "last_error"
        case viewport
        case playlist
    }
}

/// Controller event projection mirroring `lumina_backend_ios::BridgeEvent`.
/// The flat struct keeps forward compatibility for new event kinds that only
/// add fields; `event` is the snake_case tag (`state_changed`, `osd`, ...).
public struct BridgeEvent: Codable, Equatable, Sendable {
    public let event: String
    public let kind: String?
    public let text: String?

    public init(event: String, kind: String? = nil, text: String? = nil) {
        self.event = event
        self.kind = kind
        self.text = text
    }
}

/// Response envelope for `dispatch`, `poll_events` and `on_host_event`.
public struct BridgeEventsResponse: Codable, Equatable, Sendable {
    public let events: [BridgeEvent]
}

/// High-level bridge action JSON accepted by `lumina_ios_dispatch`.
public enum BridgeAction: Equatable, Sendable {
    case openSource(MediaSource)
    case openSources([MediaSource])
    case enqueueSources([MediaSource])
    case play
    case pause
    case togglePause
    case stop
    case seekAbsolute(seconds: Double)
    case seekRelative(deltaSecs: Double)
    case setVolume(volume: Double)
    case setMuted(muted: Bool)
    case setSpeed(speed: Double)
    case setAudioTrack(trackId: Int64?)
    case setSubtitleTrack(trackId: Int64?)
    case addExternalSubtitle(path: String)
    case nextTrack
    case previousTrack
    case playPlaylistIndex(index: Int)
    case removePlaylistItem(index: Int)
    case clearPlaylist
    case setRepeatMode(mode: String)
    case setHwdec(mode: String)
    case setAbLoop(a: Double?, b: Double?)

    private enum CodingKeys: String, CodingKey {
        case action
        case source
        case sources
        case seconds
        case deltaSecs = "delta_secs"
        case volume
        case muted
        case speed
        case trackId = "track_id"
        case path
        case index
        case mode
        case a
        case b
    }
}

extension BridgeAction: Codable {
    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let action = try container.decode(String.self, forKey: .action)
        switch action {
        case "open_source":
            self = .openSource(try container.decode(MediaSource.self, forKey: .source))
        case "open_sources":
            self = .openSources(try container.decode([MediaSource].self, forKey: .sources))
        case "enqueue_sources":
            self = .enqueueSources(try container.decode([MediaSource].self, forKey: .sources))
        case "play":
            self = .play
        case "pause":
            self = .pause
        case "toggle_pause":
            self = .togglePause
        case "stop":
            self = .stop
        case "seek_absolute":
            self = .seekAbsolute(seconds: try container.decode(Double.self, forKey: .seconds))
        case "seek_relative":
            self = .seekRelative(deltaSecs: try container.decode(Double.self, forKey: .deltaSecs))
        case "set_volume":
            self = .setVolume(volume: try container.decode(Double.self, forKey: .volume))
        case "set_muted":
            self = .setMuted(muted: try container.decode(Bool.self, forKey: .muted))
        case "set_speed":
            self = .setSpeed(speed: try container.decode(Double.self, forKey: .speed))
        case "set_audio_track":
            self = .setAudioTrack(trackId: try container.decodeIfPresent(Int64.self, forKey: .trackId))
        case "set_subtitle_track":
            self = .setSubtitleTrack(trackId: try container.decodeIfPresent(Int64.self, forKey: .trackId))
        case "add_external_subtitle":
            self = .addExternalSubtitle(path: try container.decode(String.self, forKey: .path))
        case "next_track":
            self = .nextTrack
        case "previous_track":
            self = .previousTrack
        case "play_playlist_index":
            self = .playPlaylistIndex(index: try container.decode(Int.self, forKey: .index))
        case "remove_playlist_item":
            self = .removePlaylistItem(index: try container.decode(Int.self, forKey: .index))
        case "clear_playlist":
            self = .clearPlaylist
        case "set_repeat_mode":
            self = .setRepeatMode(mode: try container.decode(String.self, forKey: .mode))
        case "set_hwdec":
            self = .setHwdec(mode: try container.decode(String.self, forKey: .mode))
        case "set_ab_loop":
            self = .setAbLoop(
                a: try container.decodeIfPresent(Double.self, forKey: .a),
                b: try container.decodeIfPresent(Double.self, forKey: .b)
            )
        default:
            throw DecodingError.dataCorruptedError(
                forKey: .action,
                in: container,
                debugDescription: "Unknown bridge action: \(action)"
            )
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case .openSource(let source):
            try container.encode("open_source", forKey: .action)
            try container.encode(source, forKey: .source)
        case .openSources(let sources):
            try container.encode("open_sources", forKey: .action)
            try container.encode(sources, forKey: .sources)
        case .enqueueSources(let sources):
            try container.encode("enqueue_sources", forKey: .action)
            try container.encode(sources, forKey: .sources)
        case .play:
            try container.encode("play", forKey: .action)
        case .pause:
            try container.encode("pause", forKey: .action)
        case .togglePause:
            try container.encode("toggle_pause", forKey: .action)
        case .stop:
            try container.encode("stop", forKey: .action)
        case .seekAbsolute(let seconds):
            try container.encode("seek_absolute", forKey: .action)
            try container.encode(seconds, forKey: .seconds)
        case .seekRelative(let deltaSecs):
            try container.encode("seek_relative", forKey: .action)
            try container.encode(deltaSecs, forKey: .deltaSecs)
        case .setVolume(let volume):
            try container.encode("set_volume", forKey: .action)
            try container.encode(volume, forKey: .volume)
        case .setMuted(let muted):
            try container.encode("set_muted", forKey: .action)
            try container.encode(muted, forKey: .muted)
        case .setSpeed(let speed):
            try container.encode("set_speed", forKey: .action)
            try container.encode(speed, forKey: .speed)
        case .setAudioTrack(let trackId):
            try container.encode("set_audio_track", forKey: .action)
            try container.encodeIfPresent(trackId, forKey: .trackId)
        case .setSubtitleTrack(let trackId):
            try container.encode("set_subtitle_track", forKey: .action)
            try container.encodeIfPresent(trackId, forKey: .trackId)
        case .addExternalSubtitle(let path):
            try container.encode("add_external_subtitle", forKey: .action)
            try container.encode(path, forKey: .path)
        case .nextTrack:
            try container.encode("next_track", forKey: .action)
        case .previousTrack:
            try container.encode("previous_track", forKey: .action)
        case .playPlaylistIndex(let index):
            try container.encode("play_playlist_index", forKey: .action)
            try container.encode(index, forKey: .index)
        case .removePlaylistItem(let index):
            try container.encode("remove_playlist_item", forKey: .action)
            try container.encode(index, forKey: .index)
        case .clearPlaylist:
            try container.encode("clear_playlist", forKey: .action)
        case .setRepeatMode(let mode):
            try container.encode("set_repeat_mode", forKey: .action)
            try container.encode(mode, forKey: .mode)
        case .setHwdec(let mode):
            try container.encode("set_hwdec", forKey: .action)
            try container.encode(mode, forKey: .mode)
        case .setAbLoop(let a, let b):
            try container.encode("set_ab_loop", forKey: .action)
            try container.encodeIfPresent(a, forKey: .a)
            try container.encodeIfPresent(b, forKey: .b)
        }
    }
}

/// Queued AVFoundation host op kind (transport + v1 contract subset).
public enum BridgeOpKind: Equatable, Sendable {
    case load(source: MediaSource, startPositionSecs: Double?)
    case play
    case pause
    case stop
    case release
    case seek(positionSecs: Double)
    case setVolume(volumePercent: Double)
    case setMute(muted: Bool)
    case setSpeed(speed: Double)
    case setAudioTrack(trackId: Int64?)
    case setSubtitleTrack(trackId: Int64?)
    case setViewport(width: Int, height: Int)
    case setAbLoop(a: Double?, b: Double?)
    case seekChapter(index: Int)
    case takeScreenshot(path: String, mode: String)
    case addExternalSubtitle(path: String)
    case unsupported(op: String)

    public var rawValue: String {
        switch self {
        case .load: return "load"
        case .play: return "play"
        case .pause: return "pause"
        case .stop: return "stop"
        case .release: return "release"
        case .seek: return "seek"
        case .setVolume: return "set_volume"
        case .setMute: return "set_mute"
        case .setSpeed: return "set_speed"
        case .setAudioTrack: return "set_audio_track"
        case .setSubtitleTrack: return "set_subtitle_track"
        case .setViewport: return "set_viewport"
        case .setAbLoop: return "set_ab_loop"
        case .seekChapter: return "seek_chapter"
        case .takeScreenshot: return "take_screenshot"
        case .addExternalSubtitle: return "add_external_subtitle"
        case .unsupported(let op): return op
        }
    }
}

/// Flattened op envelope mirroring Rust `IosOp` serde JSON
/// (`{"seq":N,"generation":G,"op":"...",...}`).
public struct BridgeOp: Codable, Equatable, Sendable {
    public let seq: UInt64
    public let generation: UInt64
    public let kind: BridgeOpKind

    public init(seq: UInt64, generation: UInt64, kind: BridgeOpKind) {
        self.seq = seq
        self.generation = generation
        self.kind = kind
    }

    private enum CodingKeys: String, CodingKey {
        case seq
        case generation
        case op
        case source
        case startPositionSecs = "start_position_secs"
        case positionSecs = "position_secs"
        case volumePercent = "volume_percent"
        case muted
        case speed
        case trackId = "track_id"
        case width
        case height
        case a
        case b
        case index
        case path
        case mode
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        seq = try container.decode(UInt64.self, forKey: .seq)
        generation = try container.decode(UInt64.self, forKey: .generation)
        let op = try container.decode(String.self, forKey: .op)
        switch op {
        case "load":
            kind = .load(
                source: try container.decode(MediaSource.self, forKey: .source),
                startPositionSecs: try container.decodeIfPresent(Double.self, forKey: .startPositionSecs)
            )
        case "play":
            kind = .play
        case "pause":
            kind = .pause
        case "stop":
            kind = .stop
        case "release":
            kind = .release
        case "seek":
            kind = .seek(positionSecs: try container.decode(Double.self, forKey: .positionSecs))
        case "set_volume":
            kind = .setVolume(volumePercent: try container.decode(Double.self, forKey: .volumePercent))
        case "set_mute":
            kind = .setMute(muted: try container.decode(Bool.self, forKey: .muted))
        case "set_speed":
            kind = .setSpeed(speed: try container.decode(Double.self, forKey: .speed))
        case "set_audio_track":
            kind = .setAudioTrack(trackId: try container.decodeIfPresent(Int64.self, forKey: .trackId))
        case "set_subtitle_track":
            kind = .setSubtitleTrack(trackId: try container.decodeIfPresent(Int64.self, forKey: .trackId))
        case "set_viewport":
            kind = .setViewport(
                width: try container.decode(Int.self, forKey: .width),
                height: try container.decode(Int.self, forKey: .height)
            )
        case "set_ab_loop":
            kind = .setAbLoop(
                a: try container.decodeIfPresent(Double.self, forKey: .a),
                b: try container.decodeIfPresent(Double.self, forKey: .b)
            )
        case "seek_chapter":
            kind = .seekChapter(index: try container.decode(Int.self, forKey: .index))
        case "take_screenshot":
            kind = .takeScreenshot(
                path: try container.decode(String.self, forKey: .path),
                mode: try container.decode(String.self, forKey: .mode)
            )
        case "add_external_subtitle":
            kind = .addExternalSubtitle(path: try container.decode(String.self, forKey: .path))
        default:
            // Forward-compatible fallback for ops added in C4 (transform,
            // adjustments, ...). The host skips unknown ops until handled.
            kind = .unsupported(op: op)
        }
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(seq, forKey: .seq)
        try container.encode(generation, forKey: .generation)
        try container.encode(kind.rawValue, forKey: .op)
        switch kind {
        case .load(let source, let startPositionSecs):
            try container.encode(source, forKey: .source)
            try container.encodeIfPresent(startPositionSecs, forKey: .startPositionSecs)
        case .play, .pause, .stop, .release, .unsupported:
            break
        case .seek(let positionSecs):
            try container.encode(positionSecs, forKey: .positionSecs)
        case .setVolume(let volumePercent):
            try container.encode(volumePercent, forKey: .volumePercent)
        case .setMute(let muted):
            try container.encode(muted, forKey: .muted)
        case .setSpeed(let speed):
            try container.encode(speed, forKey: .speed)
        case .setAudioTrack(let trackId):
            try container.encodeIfPresent(trackId, forKey: .trackId)
        case .setSubtitleTrack(let trackId):
            try container.encodeIfPresent(trackId, forKey: .trackId)
        case .setViewport(let width, let height):
            try container.encode(width, forKey: .width)
            try container.encode(height, forKey: .height)
        case .setAbLoop(let a, let b):
            try container.encodeIfPresent(a, forKey: .a)
            try container.encodeIfPresent(b, forKey: .b)
        case .seekChapter(let index):
            try container.encode(index, forKey: .index)
        case .takeScreenshot(let path, let mode):
            try container.encode(path, forKey: .path)
            try container.encode(mode, forKey: .mode)
        case .addExternalSubtitle(let path):
            try container.encode(path, forKey: .path)
        }
    }
}
