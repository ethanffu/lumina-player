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

/// Existing T2 core snapshot emitted under `uiCapabilities` (snake_case inner
/// keys fixed for every mobile bridge by the shared contract).
public struct UiCapabilitySnapshot: Codable, Equatable, Sendable {
    public let features: [String]
    public let unknownFeatures: [String]
    public let hwdecModes: [String]
    public let volumeMin: Double
    public let volumeMax: Double
    public let speedMin: Double
    public let speedMax: Double
    public let revision: Int

    public init(
        features: [String] = [],
        unknownFeatures: [String] = [],
        hwdecModes: [String] = [],
        volumeMin: Double = 0.0,
        volumeMax: Double = 150.0,
        speedMin: Double = 0.25,
        speedMax: Double = 4.0,
        revision: Int = 0
    ) {
        self.features = features
        self.unknownFeatures = unknownFeatures
        self.hwdecModes = hwdecModes
        self.volumeMin = volumeMin
        self.volumeMax = volumeMax
        self.speedMin = speedMin
        self.speedMax = speedMax
        self.revision = revision
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        features = try container.decodeIfPresent([String].self, forKey: .features) ?? []
        unknownFeatures = try container.decodeIfPresent([String].self, forKey: .unknownFeatures) ?? []
        hwdecModes = try container.decodeIfPresent([String].self, forKey: .hwdecModes) ?? []
        volumeMin = try container.decodeIfPresent(Double.self, forKey: .volumeMin) ?? 0.0
        volumeMax = try container.decodeIfPresent(Double.self, forKey: .volumeMax) ?? 150.0
        speedMin = try container.decodeIfPresent(Double.self, forKey: .speedMin) ?? 0.25
        speedMax = try container.decodeIfPresent(Double.self, forKey: .speedMax) ?? 4.0
        revision = try container.decodeIfPresent(Int.self, forKey: .revision) ?? 0
    }

    public func supportsFeature(_ feature: String) -> Bool {
        features.contains(feature)
    }

    private enum CodingKeys: String, CodingKey {
        case features
        case unknownFeatures = "unknown_features"
        case hwdecModes = "hwdec_modes"
        case volumeMin = "volume_min"
        case volumeMax = "volume_max"
        case speedMin = "speed_min"
        case speedMax = "speed_max"
        case revision
    }
}

/// The 35 canonical shared `ParityFeature` snake_case identifiers mirrored by
/// `lumina-mobile-core` (canonical order).
public enum ParityFeatureId: String, CaseIterable, Codable, Hashable, Sendable {
    case subtitleDiscovery = "subtitle_discovery"
    case subtitleBasicStyling = "subtitle_basic_styling"
    case advancedSubtitleTools = "advanced_subtitle_tools"
    case libraryScan = "library_scan"
    case libraryResume = "library_resume"
    case history = "history"
    case playlists = "playlists"
    case favorites = "favorites"
    case search = "search"
    case themes = "themes"
    case locale = "locale"
    case shortcuts = "shortcuts"
    case backgroundAudio = "background_audio"
    case miniPlayer = "mini_player"
    case mediaSession = "media_session"
    case audioEqualizer = "audio_equalizer"
    case audioCrossfade = "audio_crossfade"
    case audioGapless = "audio_gapless"
    case audioReplayGain = "audio_replay_gain"
    case audioChannelMix = "audio_channel_mix"
    case videoTransform = "video_transform"
    case videoCrop = "video_crop"
    case videoRotate = "video_rotate"
    case videoDeinterlace = "video_deinterlace"
    case hdr = "hdr"
    case toneMapping = "tone_mapping"
    case colorManagement = "color_management"
    case seekThumbnails = "seek_thumbnails"
    case danmaku = "danmaku"
    case playbackProfiles = "playback_profiles"
    case smartChapterSkip = "smart_chapter_skip"
    case bookmarks = "bookmarks"
    case sleepTimer = "sleep_timer"
    case watchStats = "watch_stats"
    case continueWatching = "continue_watching"

    public static let allIDs: [String] = allCases.map(\.rawValue)
}

/// Canonical 35-flag parity capability list. Unknown/future strings are
/// preserved in `features` rather than failing decoding.
public struct ParityCapabilities: Codable, Equatable, Sendable {
    public let features: [String]

    public init(features: [String]) {
        self.features = features
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        features = try container.decodeIfPresent([String].self, forKey: .features) ?? []
    }

    private enum CodingKeys: String, CodingKey {
        case features
    }

    public func supports(_ feature: ParityFeatureId) -> Bool {
        features.contains(feature.rawValue)
    }

    public func supports(_ rawFeature: String) -> Bool {
        features.contains(rawFeature)
    }

    public var unknownFeatures: [String] {
        features.filter { ParityFeatureId(rawValue: $0) == nil }
    }

    public var knownFeatures: [ParityFeatureId] {
        let present = Set(features)
        return ParityFeatureId.allCases.filter { present.contains($0.rawValue) }
    }
}

/// Legacy six P2 platform aliases derived from the 35 parity flags.
public struct P2PlatformCapabilities: Codable, Equatable, Sendable {
    public let mediaLibrary: Bool
    public let historyPlaylistsFavoritesSearch: Bool
    public let themesLocale: Bool
    public let backgroundAudioMiniPlayer: Bool
    public let mediaSession: Bool
    public let keyboardPointerShortcuts: Bool

    public init(
        mediaLibrary: Bool = false,
        historyPlaylistsFavoritesSearch: Bool = false,
        themesLocale: Bool = false,
        backgroundAudioMiniPlayer: Bool = false,
        mediaSession: Bool = false,
        keyboardPointerShortcuts: Bool = false
    ) {
        self.mediaLibrary = mediaLibrary
        self.historyPlaylistsFavoritesSearch = historyPlaylistsFavoritesSearch
        self.themesLocale = themesLocale
        self.backgroundAudioMiniPlayer = backgroundAudioMiniPlayer
        self.mediaSession = mediaSession
        self.keyboardPointerShortcuts = keyboardPointerShortcuts
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        mediaLibrary = try container.decodeIfPresent(Bool.self, forKey: .mediaLibrary) ?? false
        historyPlaylistsFavoritesSearch = try container.decodeIfPresent(Bool.self, forKey: .historyPlaylistsFavoritesSearch) ?? false
        themesLocale = try container.decodeIfPresent(Bool.self, forKey: .themesLocale) ?? false
        backgroundAudioMiniPlayer = try container.decodeIfPresent(Bool.self, forKey: .backgroundAudioMiniPlayer) ?? false
        mediaSession = try container.decodeIfPresent(Bool.self, forKey: .mediaSession) ?? false
        keyboardPointerShortcuts = try container.decodeIfPresent(Bool.self, forKey: .keyboardPointerShortcuts) ?? false
    }

    private enum CodingKeys: String, CodingKey {
        case mediaLibrary = "media_library"
        case historyPlaylistsFavoritesSearch = "history_playlists_favorites_search"
        case themesLocale = "themes_locale"
        case backgroundAudioMiniPlayer = "background_audio_mini_player"
        case mediaSession = "media_session"
        case keyboardPointerShortcuts = "keyboard_pointer_shortcuts"
    }
}

/// The three owner-approved mobile exemption ids (fixed deny flags).
public enum ExemptionId: String, CaseIterable, Codable, Hashable, Sendable {
    case glslShadersMpvFilters = "glsl_shaders_mpv_filters"
    case ytdlpStreamResolution = "ytdlp_stream_resolution"
    case ffmpegCliDependentFeatures = "ffmpeg_cli_dependent_features"

    public var mobileReasonKey: String {
        switch self {
        case .glslShadersMpvFilters: return "mobile.exempt.glsl_shaders_mpv_filters"
        case .ytdlpStreamResolution: return "mobile.exempt.ytdlp_stream_resolution"
        case .ffmpegCliDependentFeatures: return "mobile.exempt.ffmpeg_cli_dependent_features"
        }
    }

    public var titleKey: String {
        switch self {
        case .glslShadersMpvFilters: return "ExemptShadersTitle"
        case .ytdlpStreamResolution: return "ExemptYtdlpTitle"
        case .ffmpegCliDependentFeatures: return "ExemptFfmpegTitle"
        }
    }

    public var unavailableKey: String {
        switch self {
        case .glslShadersMpvFilters: return "ExemptShadersUnavailable"
        case .ytdlpStreamResolution: return "ExemptYtdlpUnavailable"
        case .ffmpegCliDependentFeatures: return "ExemptFfmpegUnavailable"
        }
    }

    public var hintKey: String {
        switch self {
        case .glslShadersMpvFilters: return "ExemptShadersHint"
        case .ytdlpStreamResolution: return "ExemptYtdlpHint"
        case .ffmpegCliDependentFeatures: return "ExemptFfmpegHint"
        }
    }

    public var prismaTitleKey: String { titleKey }
}

/// Fixed deny status entry; `supported` is always coerced to false on decode.
public struct ExemptionStatus: Codable, Equatable, Sendable {
    public let supported: Bool
    public let reason: String
    public let reasonKey: String

    public init(reason: String, reasonKey: String) {
        self.supported = false
        self.reason = reason
        self.reasonKey = reasonKey
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        reason = try container.decodeIfPresent(String.self, forKey: .reason) ?? ""
        let snakeKey = try container.decodeIfPresent(String.self, forKey: .reasonKey)
        let camelKey = try container.decodeIfPresent(String.self, forKey: .reasonKeyCamel)
        reasonKey = snakeKey ?? camelKey ?? ""
        // Any attempted supported: true claim is ignored.
        supported = false
    }

    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        try container.encode(false, forKey: .supported)
        try container.encode(reason, forKey: .reason)
        try container.encode(reasonKey, forKey: .reasonKey)
    }

    private enum CodingKeys: String, CodingKey {
        case supported
        case reason
        case reasonKey = "reason_key"
        case reasonKeyCamel = "reasonKey"
    }
}

/// Fixed owner-approved mobile exemption deny flags.
public struct Exemptions: Codable, Equatable, Sendable {
    public let glslShadersMpvFilters: ExemptionStatus
    public let ytdlpStreamResolution: ExemptionStatus
    public let ffmpegCliDependentFeatures: ExemptionStatus

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        glslShadersMpvFilters = try container.decodeIfPresent(ExemptionStatus.self, forKey: .glslShadersMpvFilters)
            ?? ExemptionStatus(reason: "mpv/GLSL filter graph not available on mobile backends", reasonKey: ExemptionId.glslShadersMpvFilters.mobileReasonKey)
        ytdlpStreamResolution = try container.decodeIfPresent(ExemptionStatus.self, forKey: .ytdlpStreamResolution)
            ?? ExemptionStatus(reason: "external yt-dlp CLI unavailable in the mobile sandbox", reasonKey: ExemptionId.ytdlpStreamResolution.mobileReasonKey)
        ffmpegCliDependentFeatures = try container.decodeIfPresent(ExemptionStatus.self, forKey: .ffmpegCliDependentFeatures)
            ?? ExemptionStatus(reason: "external ffmpeg CLI unavailable in the mobile sandbox", reasonKey: ExemptionId.ffmpegCliDependentFeatures.mobileReasonKey)
    }

    public func status(for id: ExemptionId) -> ExemptionStatus {
        switch id {
        case .glslShadersMpvFilters: return glslShadersMpvFilters
        case .ytdlpStreamResolution: return ytdlpStreamResolution
        case .ffmpegCliDependentFeatures: return ffmpegCliDependentFeatures
        }
    }

    /// Exemptions can never be supported, regardless of payload claims.
    public func isSupported(_ id: ExemptionId) -> Bool {
        _ = status(for: id)
        return false
    }

    private enum CodingKeys: String, CodingKey {
        case glslShadersMpvFilters = "glsl_shaders_mpv_filters"
        case ytdlpStreamResolution = "ytdlp_stream_resolution"
        case ffmpegCliDependentFeatures = "ffmpeg_cli_dependent_features"
    }
}

/// Persisted appearance/theme/locale snapshot.
public struct AppearanceSnapshot: Codable, Equatable, Sendable {
    public let language: String
    public let themeMode: String
    public let accentColor: String

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        language = try container.decodeIfPresent(String.self, forKey: .language) ?? "en"
        themeMode = try container.decodeIfPresent(String.self, forKey: .themeMode) ?? "system"
        accentColor = try container.decodeIfPresent(String.self, forKey: .accentColor) ?? "sky"
    }

    private enum CodingKeys: String, CodingKey {
        case language
        case themeMode = "theme_mode"
        case accentColor = "accent_color"
    }
}

/// Subtitle vertical alignment wire enum.
public enum SubtitleAlignment: String, Codable, CaseIterable, Sendable {
    case bottom
    case middle
    case top
}

/// Basic subtitle style DTO matching the merged mobile-core `SubtitleStyle`
/// schema (`font_scale_percent`, `text_color_rgb`, ...).
public struct SubtitleStyle: Codable, Equatable, Sendable {
    public var fontFamily: String
    public var fontScalePercent: Double
    public var textColorRgb: UInt32
    public var backgroundColorRgb: UInt32
    public var backgroundOpacityPercent: Double
    public var outlineColorRgb: UInt32
    public var outlineEnabled: Bool
    public var bold: Bool
    public var italic: Bool
    public var alignment: SubtitleAlignment
    public var verticalMarginPercent: Double

    public init(
        fontFamily: String = "",
        fontScalePercent: Double = 100.0,
        textColorRgb: UInt32 = 0x00FF_FFFF,
        backgroundColorRgb: UInt32 = 0x0000_0000,
        backgroundOpacityPercent: Double = 50.0,
        outlineColorRgb: UInt32 = 0x0000_0000,
        outlineEnabled: Bool = false,
        bold: Bool = false,
        italic: Bool = false,
        alignment: SubtitleAlignment = .bottom,
        verticalMarginPercent: Double = 5.0
    ) {
        self.fontFamily = fontFamily
        self.fontScalePercent = fontScalePercent
        self.textColorRgb = textColorRgb
        self.backgroundColorRgb = backgroundColorRgb
        self.backgroundOpacityPercent = backgroundOpacityPercent
        self.outlineColorRgb = outlineColorRgb
        self.outlineEnabled = outlineEnabled
        self.bold = bold
        self.italic = italic
        self.alignment = alignment
        self.verticalMarginPercent = verticalMarginPercent
    }

    public static let `default` = SubtitleStyle()

    /// Clamp values into the shared mobile contract ranges and derive
    /// alignment from the vertical margin (matching the Rust bridge mapping).
    public func clamped() -> SubtitleStyle {
        var copy = self
        // iOS clamps to the persisted core SubtitleConfig caps (scale 0.5..=2.5,
        // bg_opacity 0.0..=0.85) so values survive relaunch without reverting.
        copy.fontScalePercent = SubtitleStyle.finite(copy.fontScalePercent, fallback: 100.0, range: 50.0...250.0)
        copy.backgroundOpacityPercent = SubtitleStyle.finite(copy.backgroundOpacityPercent, fallback: 50.0, range: 0.0...85.0)
        copy.verticalMarginPercent = SubtitleStyle.finite(copy.verticalMarginPercent, fallback: 5.0, range: 0.0...50.0)
        copy.textColorRgb &= 0x00FF_FFFF
        copy.backgroundColorRgb &= 0x00FF_FFFF
        copy.outlineColorRgb &= 0x00FF_FFFF
        if copy.verticalMarginPercent >= 30.0 {
            copy.alignment = .top
        } else if copy.verticalMarginPercent >= 10.0 {
            copy.alignment = .middle
        } else {
            copy.alignment = .bottom
        }
        return copy
    }

    private static func finite(_ value: Double, fallback: Double, range: ClosedRange<Double>) -> Double {
        let base = value.isFinite ? value : fallback
        let clamped = Swift.min(Swift.max(base, range.lowerBound), range.upperBound)
        return (clamped * 100.0).rounded() / 100.0
    }

    private enum CodingKeys: String, CodingKey {
        case fontFamily = "font_family"
        case fontScalePercent = "font_scale_percent"
        case textColorRgb = "text_color_rgb"
        case backgroundColorRgb = "background_color_rgb"
        case backgroundOpacityPercent = "background_opacity_percent"
        case outlineColorRgb = "outline_color_rgb"
        case outlineEnabled = "outline_enabled"
        case bold
        case italic
        case alignment
        case verticalMarginPercent = "vertical_margin_percent"
    }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        let defaults = SubtitleStyle.default
        fontFamily = try container.decodeIfPresent(String.self, forKey: .fontFamily) ?? defaults.fontFamily
        fontScalePercent = try container.decodeIfPresent(Double.self, forKey: .fontScalePercent) ?? defaults.fontScalePercent
        textColorRgb = try container.decodeIfPresent(UInt32.self, forKey: .textColorRgb) ?? defaults.textColorRgb
        backgroundColorRgb = try container.decodeIfPresent(UInt32.self, forKey: .backgroundColorRgb) ?? defaults.backgroundColorRgb
        backgroundOpacityPercent = try container.decodeIfPresent(Double.self, forKey: .backgroundOpacityPercent) ?? defaults.backgroundOpacityPercent
        outlineColorRgb = try container.decodeIfPresent(UInt32.self, forKey: .outlineColorRgb) ?? defaults.outlineColorRgb
        outlineEnabled = try container.decodeIfPresent(Bool.self, forKey: .outlineEnabled) ?? defaults.outlineEnabled
        bold = try container.decodeIfPresent(Bool.self, forKey: .bold) ?? defaults.bold
        italic = try container.decodeIfPresent(Bool.self, forKey: .italic) ?? defaults.italic
        alignment = try container.decodeIfPresent(SubtitleAlignment.self, forKey: .alignment) ?? defaults.alignment
        verticalMarginPercent = try container.decodeIfPresent(Double.self, forKey: .verticalMarginPercent) ?? defaults.verticalMarginPercent
    }
}

/// One discovered external sidecar subtitle candidate.
public struct ExternalSubtitleCandidate: Codable, Equatable, Identifiable, Sendable {
    public let uri: String
    public let displayName: String
    public let language: String
    public let format: String
    public let sizeBytes: UInt64
    public let matchScore: UInt8

    public var id: String { uri }

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        uri = try container.decodeIfPresent(String.self, forKey: .uri) ?? ""
        displayName = try container.decodeIfPresent(String.self, forKey: .displayName) ?? ""
        language = try container.decodeIfPresent(String.self, forKey: .language) ?? ""
        format = try container.decodeIfPresent(String.self, forKey: .format) ?? "other"
        sizeBytes = try container.decodeIfPresent(UInt64.self, forKey: .sizeBytes) ?? 0
        matchScore = try container.decodeIfPresent(UInt8.self, forKey: .matchScore) ?? 0
    }

    private enum CodingKeys: String, CodingKey {
        case uri
        case displayName = "display_name"
        case language
        case format
        case sizeBytes = "size_bytes"
        case matchScore = "match_score"
    }
}

/// Discovery result returned by the `discover_external_subtitles` action.
public struct SubtitleDiscoveryResult: Codable, Equatable, Sendable {
    public let candidates: [ExternalSubtitleCandidate]
    public let scannedDirectories: Int
    /// True when a media/extra search directory existed but could not be
    /// enumerated due to denied filesystem access; the shell should direct the
    /// user to explicit file/folder import.
    public let directoryAccessDenied: Bool

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        candidates = try container.decodeIfPresent([ExternalSubtitleCandidate].self, forKey: .candidates) ?? []
        scannedDirectories = try container.decodeIfPresent(Int.self, forKey: .scannedDirectories) ?? 0
        directoryAccessDenied = try container.decodeIfPresent(Bool.self, forKey: .directoryAccessDenied) ?? false
    }

    private enum CodingKeys: String, CodingKey {
        case candidates
        case scannedDirectories = "scanned_directories"
        case directoryAccessDenied = "directory_access_denied"
    }
}

/// Active subtitle cue computed by Rust from the playback position.
public struct ActiveSubtitleCue: Codable, Equatable, Sendable {
    public let index: Int
    public let startSecs: Double
    public let endSecs: Double
    public let text: String

    private enum CodingKeys: String, CodingKey {
        case index
        case startSecs = "start_secs"
        case endSecs = "end_secs"
        case text
    }
}

/// Additive external subtitle document projection on `BridgeSnapshot`.
public struct SubtitleOverlaySnapshot: Codable, Equatable, Sendable {
    public let activePath: String?
    public let format: String
    public let cueCount: Int
    public let revision: UInt64
    public let activeCue: ActiveSubtitleCue?

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        activePath = try container.decodeIfPresent(String.self, forKey: .activePath)
        format = try container.decodeIfPresent(String.self, forKey: .format) ?? "other"
        cueCount = try container.decodeIfPresent(Int.self, forKey: .cueCount) ?? 0
        revision = try container.decodeIfPresent(UInt64.self, forKey: .revision) ?? 0
        activeCue = try container.decodeIfPresent(ActiveSubtitleCue.self, forKey: .activeCue)
    }

    private enum CodingKeys: String, CodingKey {
        case activePath = "active_path"
        case format
        case cueCount = "cue_count"
        case revision
        case activeCue = "active_cue"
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
    /// P2 additive legacy flags (optional for legacy bridge JSON).
    public let supportsThemes: Bool?
    public let supportsLocale: Bool?
    public let supportsShortcuts: Bool?
    /// Generic core capability projection; optional so legacy bridge JSON
    /// without the field still decodes.
    public let playbackCapabilities: PlaybackCapabilities?
    /// Additive mobile-core capability objects (optional for legacy JSON).
    public let uiCapabilities: UiCapabilitySnapshot?
    public let parityCapabilities: ParityCapabilities?
    public let p2Capabilities: P2PlatformCapabilities?
    public let exemptions: Exemptions?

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
        case supportsThemes = "supports_themes"
        case supportsLocale = "supports_locale"
        case supportsShortcuts = "supports_shortcuts"
        case playbackCapabilities
        case uiCapabilities
        case parityCapabilities
        case p2Capabilities
        case exemptions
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
    /// Additive subtitle style/overlay/candidates and appearance fields
    /// (optional so legacy bridge JSON without them still decodes).
    public let subtitleStyle: SubtitleStyle?
    public let subtitleOverlay: SubtitleOverlaySnapshot?
    public let subtitleCandidates: [ExternalSubtitleCandidate]?
    public let appearance: AppearanceSnapshot?
    /// Additive P2 library/history/favorite projection (legacy JSON omits).
    public let libraryFolders: [LibraryFolder]
    public let recentInProgress: [HistoryEntry]
    public let isFavorite: Bool

    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        status = try container.decodeIfPresent(String.self, forKey: .status) ?? "idle"
        source = try container.decodeIfPresent(MediaSource.self, forKey: .source)
        title = try container.decodeIfPresent(String.self, forKey: .title) ?? ""
        position = try container.decodeIfPresent(Double.self, forKey: .position) ?? 0
        duration = try container.decodeIfPresent(Double.self, forKey: .duration) ?? 0
        volume = try container.decodeIfPresent(Double.self, forKey: .volume) ?? 100
        muted = try container.decodeIfPresent(Bool.self, forKey: .muted) ?? false
        speed = try container.decodeIfPresent(Double.self, forKey: .speed) ?? 1
        buffering = try container.decodeIfPresent(Bool.self, forKey: .buffering) ?? false
        bufferingPercent = try container.decodeIfPresent(Int.self, forKey: .bufferingPercent)
        audioTracks = try container.decodeIfPresent([BridgeTrack].self, forKey: .audioTracks) ?? []
        subtitleTracks = try container.decodeIfPresent([BridgeTrack].self, forKey: .subtitleTracks) ?? []
        activeAudioTrack = try container.decodeIfPresent(Int64.self, forKey: .activeAudioTrack)
        activeSubtitleTrack = try container.decodeIfPresent(Int64.self, forKey: .activeSubtitleTrack)
        subtitleVisible = try container.decodeIfPresent(Bool.self, forKey: .subtitleVisible) ?? true
        chapters = try container.decodeIfPresent([BridgeChapter].self, forKey: .chapters) ?? []
        currentChapter = try container.decodeIfPresent(Int.self, forKey: .currentChapter)
        hwdecRequested = try container.decodeIfPresent(String.self, forKey: .hwdecRequested) ?? "auto-safe"
        hwdecInUse = try container.decodeIfPresent(String.self, forKey: .hwdecInUse)
        lastError = try container.decodeIfPresent(String.self, forKey: .lastError)
        viewport = try container.decode(BridgeViewport.self, forKey: .viewport)
        playlist = try container.decode(BridgePlaylist.self, forKey: .playlist)
        subtitleStyle = try container.decodeIfPresent(SubtitleStyle.self, forKey: .subtitleStyle)
        subtitleOverlay = try container.decodeIfPresent(SubtitleOverlaySnapshot.self, forKey: .subtitleOverlay)
        subtitleCandidates = try container.decodeIfPresent([ExternalSubtitleCandidate].self, forKey: .subtitleCandidates)
        appearance = try container.decodeIfPresent(AppearanceSnapshot.self, forKey: .appearance)
        libraryFolders = try container.decodeIfPresent([LibraryFolder].self, forKey: .libraryFolders) ?? []
        recentInProgress = try container.decodeIfPresent([HistoryEntry].self, forKey: .recentInProgress) ?? []
        isFavorite = try container.decodeIfPresent(Bool.self, forKey: .isFavorite) ?? false
    }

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
        case subtitleStyle = "subtitle_style"
        case subtitleOverlay = "subtitle_overlay"
        case subtitleCandidates = "subtitle_candidates"
        case appearance
        case libraryFolders = "library_folders"
        case recentInProgress = "recent_in_progress"
        case isFavorite = "is_favorite"
    }
}

/// Controller event projection mirroring `lumina_backend_ios::BridgeEvent`.
/// The flat struct keeps forward compatibility for new event kinds that only
/// add fields; `event` is the snake_case tag (`state_changed`, `osd`, ...).
public struct BridgeEvent: Codable, Equatable, Sendable {
    public let event: String
    public let kind: String?
    public let text: String?
    /// Optional Prism i18n catalog key id for localized display of P2 OSD text.
    public let i18nKey: String?
    /// Optional substitution arguments; args prefixed with `@` are catalog key ids.
    public let i18nArgs: [String]?

    public init(
        event: String,
        kind: String? = nil,
        text: String? = nil,
        i18nKey: String? = nil,
        i18nArgs: [String]? = nil
    ) {
        self.event = event
        self.kind = kind
        self.text = text
        self.i18nKey = i18nKey
        self.i18nArgs = i18nArgs
    }

    private enum CodingKeys: String, CodingKey {
        case event
        case kind
        case text
        case i18nKey = "i18n_key"
        case i18nArgs = "i18n_args"
    }
}

/// Response envelope for `dispatch`, `poll_events` and `on_host_event`.
public struct BridgeEventsResponse: Codable, Equatable, Sendable {
    public let events: [BridgeEvent]
    /// Additive discovery result for `discover_external_subtitles`; omitted for
    /// other responses.
    public let subtitleDiscovery: SubtitleDiscoveryResult?
    public let libraryPage: LibraryPage?
    public let libraryFolders: [LibraryFolder]?
    public let history: [HistoryEntry]?
    public let savedPlaylists: [SavedPlaylist]?
    public let savedPlaylistItems: [SavedPlaylistItem]?
    public let favorites: [FavoriteEntry]?
    public let search: GlobalSearchResult?
    public let metadataOutcome: String?
    public let exportedItems: Int?
    public let customSmartPlaylists: [CustomSmartPlaylist]?

    public init(
        events: [BridgeEvent] = [],
        subtitleDiscovery: SubtitleDiscoveryResult? = nil,
        libraryPage: LibraryPage? = nil,
        libraryFolders: [LibraryFolder]? = nil,
        history: [HistoryEntry]? = nil,
        savedPlaylists: [SavedPlaylist]? = nil,
        savedPlaylistItems: [SavedPlaylistItem]? = nil,
        favorites: [FavoriteEntry]? = nil,
        search: GlobalSearchResult? = nil,
        metadataOutcome: String? = nil,
        exportedItems: Int? = nil,
        customSmartPlaylists: [CustomSmartPlaylist]? = nil
    ) {
        self.events = events
        self.subtitleDiscovery = subtitleDiscovery
        self.libraryPage = libraryPage
        self.libraryFolders = libraryFolders
        self.history = history
        self.savedPlaylists = savedPlaylists
        self.savedPlaylistItems = savedPlaylistItems
        self.favorites = favorites
        self.search = search
        self.metadataOutcome = metadataOutcome
        self.exportedItems = exportedItems
        self.customSmartPlaylists = customSmartPlaylists
    }

    private enum CodingKeys: String, CodingKey {
        case events
        case subtitleDiscovery = "subtitle_discovery"
        case libraryPage = "library_page"
        case libraryFolders = "library_folders"
        case history
        case savedPlaylists = "saved_playlists"
        case savedPlaylistItems = "saved_playlist_items"
        case favorites
        case search
        case metadataOutcome = "metadata_outcome"
        case exportedItems = "exported_items"
        case customSmartPlaylists = "custom_smart_playlists"
    }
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
    case discoverExternalSubtitles(mediaUri: String, extraSearchPaths: [String], preferredLanguages: [String])
    case selectExternalSubtitle(path: String?)
    case setSubtitleStyle(style: SubtitleStyle)
    case setAppearance(language: String?, themeMode: String?, accentColor: String?)
    // P2 content actions: library, history, playlists, favorites, search, queue.
    case addLibraryFolder(path: String)
    case removeLibraryFolder(id: Int64)
    case listLibraryFolders
    case scanLibrary(folderId: Int64?, refreshMetadata: Bool)
    case cancelLibraryScan
    case queryLibrary(kind: String?, query: String, sortBy: String, watched: String, tag: String?, offset: Int, limit: Int)
    case missingVideoMetadata(limit: Int, after: VideoMetadataProbeCursor?)
    case updateProbedVideoMetadata(uri: String, expectedModifiedAt: Int64?, durationSecs: Double?, videoWidth: Int?, videoHeight: Int?)
    case globalSearch(query: String)
    case listHistory(limit: Int)
    case recentInProgress(limit: Int)
    case deleteHistory(uri: String)
    case clearHistory
    case listSavedPlaylists
    case savedPlaylistItems(playlistId: Int64)
    case createSavedPlaylist(name: String)
    case renameSavedPlaylist(playlistId: Int64, name: String)
    case deleteSavedPlaylist(playlistId: Int64)
    case appendCurrentToPlaylist(playlistId: Int64)
    case removeSavedPlaylistItem(playlistId: Int64, position: Int)
    case playSavedPlaylistTrack(playlistId: Int64, position: Int)
    case enqueueSavedPlaylist(playlistId: Int64)
    case saveQueueAsPlaylist(name: String, overwrite: Bool)
    case importM3u(path: String, enqueue: Bool)
    case exportQueueM3u(path: String, playlistId: Int64?)
    case querySmartPlaylist(kind: String)
    case playSmartPlaylist(kind: String)
    case enqueueSmartPlaylist(kind: String)
    case listCustomSmartPlaylists
    case queryCustomSmartPlaylist(id: Int64)
    case previewCustomSmartPlaylist(draft: CustomSmartPlaylistDraft)
    case createCustomSmartPlaylist(draft: CustomSmartPlaylistDraft)
    case updateCustomSmartPlaylist(id: Int64, draft: CustomSmartPlaylistDraft)
    case deleteCustomSmartPlaylist(id: Int64)
    case playCustomSmartPlaylist(id: Int64)
    case enqueueCustomSmartPlaylist(id: Int64)
    case sortQueue(sortBy: String)
    case reverseQueue
    case deduplicateQueue
    case toggleCurrentFavorite
    case toggleFavorite(uri: String, title: String, mediaKind: String?)
    case removeFavorite(uri: String)
    case listFavorites(query: String)
    case playAllFavorites(query: String)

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
        case mediaUri = "media_uri"
        case mediaPath = "media_path"
        case extraSearchPaths = "extra_search_paths"
        case preferredLanguages = "preferred_languages"
        case style
        case language
        case themeMode = "theme_mode"
        case accentColor = "accent_color"
        case id
        case folderId = "folder_id"
        case refreshMetadata = "refresh_metadata"
        case kind
        case query
        case sortBy = "sort_by"
        case watched
        case tag
        case offset
        case limit
        case after
        case draft
        case uri
        case expectedModifiedAt = "expected_modified_at"
        case durationSecs = "duration_secs"
        case videoWidth = "video_width"
        case videoHeight = "video_height"
        case playlistId = "playlist_id"
        case position
        case name
        case overwrite
        case enqueue
        case title
        case mediaKind = "media_kind"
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
        case "discover_external_subtitles":
            let primaryUri = try container.decodeIfPresent(String.self, forKey: .mediaUri)
            let aliasUri = try container.decodeIfPresent(String.self, forKey: .mediaPath)
            let mediaUri = primaryUri ?? aliasUri ?? ""
            self = .discoverExternalSubtitles(
                mediaUri: mediaUri,
                extraSearchPaths: try container.decodeIfPresent([String].self, forKey: .extraSearchPaths) ?? [],
                preferredLanguages: try container.decodeIfPresent([String].self, forKey: .preferredLanguages) ?? []
            )
        case "select_external_subtitle":
            self = .selectExternalSubtitle(path: try container.decodeIfPresent(String.self, forKey: .path))
        case "set_subtitle_style":
            self = .setSubtitleStyle(style: try container.decode(SubtitleStyle.self, forKey: .style))
        case "set_appearance":
            self = .setAppearance(
                language: try container.decodeIfPresent(String.self, forKey: .language),
                themeMode: try container.decodeIfPresent(String.self, forKey: .themeMode),
                accentColor: try container.decodeIfPresent(String.self, forKey: .accentColor)
            )
        case "add_library_folder":
            self = .addLibraryFolder(path: try container.decode(String.self, forKey: .path))
        case "remove_library_folder":
            self = .removeLibraryFolder(id: try container.decode(Int64.self, forKey: .id))
        case "list_library_folders":
            self = .listLibraryFolders
        case "scan_library":
            self = .scanLibrary(
                folderId: try container.decodeIfPresent(Int64.self, forKey: .folderId),
                refreshMetadata: try container.decodeIfPresent(Bool.self, forKey: .refreshMetadata) ?? false
            )
        case "cancel_library_scan":
            self = .cancelLibraryScan
        case "query_library":
            self = .queryLibrary(
                kind: try container.decodeIfPresent(String.self, forKey: .kind),
                query: try container.decodeIfPresent(String.self, forKey: .query) ?? "",
                sortBy: try container.decodeIfPresent(String.self, forKey: .sortBy) ?? "title_asc",
                watched: try container.decodeIfPresent(String.self, forKey: .watched) ?? "all",
                tag: try container.decodeIfPresent(String.self, forKey: .tag),
                offset: try container.decodeIfPresent(Int.self, forKey: .offset) ?? 0,
                limit: try container.decodeIfPresent(Int.self, forKey: .limit) ?? 100
            )
        case "missing_video_metadata":
            self = .missingVideoMetadata(
                limit: try container.decodeIfPresent(Int.self, forKey: .limit) ?? 20,
                after: try container.decodeIfPresent(VideoMetadataProbeCursor.self, forKey: .after)
            )
        case "update_probed_video_metadata":
            self = .updateProbedVideoMetadata(
                uri: try container.decode(String.self, forKey: .uri),
                expectedModifiedAt: try container.decodeIfPresent(Int64.self, forKey: .expectedModifiedAt),
                durationSecs: try container.decodeIfPresent(Double.self, forKey: .durationSecs),
                videoWidth: try container.decodeIfPresent(Int.self, forKey: .videoWidth),
                videoHeight: try container.decodeIfPresent(Int.self, forKey: .videoHeight)
            )
        case "global_search":
            self = .globalSearch(query: try container.decode(String.self, forKey: .query))
        case "list_history":
            self = .listHistory(limit: try container.decodeIfPresent(Int.self, forKey: .limit) ?? 200)
        case "recent_in_progress":
            self = .recentInProgress(limit: try container.decodeIfPresent(Int.self, forKey: .limit) ?? 200)
        case "delete_history":
            self = .deleteHistory(uri: try container.decode(String.self, forKey: .uri))
        case "clear_history":
            self = .clearHistory
        case "list_saved_playlists":
            self = .listSavedPlaylists
        case "saved_playlist_items":
            self = .savedPlaylistItems(playlistId: try container.decode(Int64.self, forKey: .playlistId))
        case "create_saved_playlist":
            self = .createSavedPlaylist(name: try container.decode(String.self, forKey: .name))
        case "rename_saved_playlist":
            self = .renameSavedPlaylist(
                playlistId: try container.decode(Int64.self, forKey: .playlistId),
                name: try container.decode(String.self, forKey: .name)
            )
        case "delete_saved_playlist":
            self = .deleteSavedPlaylist(playlistId: try container.decode(Int64.self, forKey: .playlistId))
        case "append_current_to_playlist":
            self = .appendCurrentToPlaylist(playlistId: try container.decode(Int64.self, forKey: .playlistId))
        case "remove_saved_playlist_item":
            self = .removeSavedPlaylistItem(
                playlistId: try container.decode(Int64.self, forKey: .playlistId),
                position: try container.decode(Int.self, forKey: .position)
            )
        case "play_saved_playlist_track":
            self = .playSavedPlaylistTrack(
                playlistId: try container.decode(Int64.self, forKey: .playlistId),
                position: try container.decodeIfPresent(Int.self, forKey: .position) ?? 0
            )
        case "enqueue_saved_playlist":
            self = .enqueueSavedPlaylist(playlistId: try container.decode(Int64.self, forKey: .playlistId))
        case "save_queue_as_playlist":
            self = .saveQueueAsPlaylist(
                name: try container.decode(String.self, forKey: .name),
                overwrite: try container.decodeIfPresent(Bool.self, forKey: .overwrite) ?? false
            )
        case "import_m3u":
            self = .importM3u(
                path: try container.decode(String.self, forKey: .path),
                enqueue: try container.decodeIfPresent(Bool.self, forKey: .enqueue) ?? false
            )
        case "export_queue_m3u":
            self = .exportQueueM3u(
                path: try container.decode(String.self, forKey: .path),
                playlistId: try container.decodeIfPresent(Int64.self, forKey: .playlistId)
            )
        case "query_smart_playlist":
            self = .querySmartPlaylist(kind: try container.decode(String.self, forKey: .kind))
        case "play_smart_playlist":
            self = .playSmartPlaylist(kind: try container.decode(String.self, forKey: .kind))
        case "enqueue_smart_playlist":
            self = .enqueueSmartPlaylist(kind: try container.decode(String.self, forKey: .kind))
        case "list_custom_smart_playlists":
            self = .listCustomSmartPlaylists
        case "query_custom_smart_playlist":
            self = .queryCustomSmartPlaylist(id: try container.decode(Int64.self, forKey: .id))
        case "preview_custom_smart_playlist":
            self = .previewCustomSmartPlaylist(draft: try container.decode(CustomSmartPlaylistDraft.self, forKey: .draft))
        case "create_custom_smart_playlist":
            self = .createCustomSmartPlaylist(draft: try container.decode(CustomSmartPlaylistDraft.self, forKey: .draft))
        case "update_custom_smart_playlist":
            self = .updateCustomSmartPlaylist(
                id: try container.decode(Int64.self, forKey: .id),
                draft: try container.decode(CustomSmartPlaylistDraft.self, forKey: .draft)
            )
        case "delete_custom_smart_playlist":
            self = .deleteCustomSmartPlaylist(id: try container.decode(Int64.self, forKey: .id))
        case "play_custom_smart_playlist":
            self = .playCustomSmartPlaylist(id: try container.decode(Int64.self, forKey: .id))
        case "enqueue_custom_smart_playlist":
            self = .enqueueCustomSmartPlaylist(id: try container.decode(Int64.self, forKey: .id))
        case "sort_queue":
            self = .sortQueue(sortBy: try container.decode(String.self, forKey: .sortBy))
        case "reverse_queue":
            self = .reverseQueue
        case "deduplicate_queue":
            self = .deduplicateQueue
        case "toggle_current_favorite":
            self = .toggleCurrentFavorite
        case "toggle_favorite":
            self = .toggleFavorite(
                uri: try container.decode(String.self, forKey: .uri),
                title: try container.decodeIfPresent(String.self, forKey: .title) ?? "",
                mediaKind: try container.decodeIfPresent(String.self, forKey: .mediaKind)
            )
        case "remove_favorite":
            self = .removeFavorite(uri: try container.decode(String.self, forKey: .uri))
        case "list_favorites":
            self = .listFavorites(query: try container.decodeIfPresent(String.self, forKey: .query) ?? "")
        case "play_all_favorites":
            self = .playAllFavorites(query: try container.decodeIfPresent(String.self, forKey: .query) ?? "")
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
        case .discoverExternalSubtitles(let mediaUri, let extraSearchPaths, let preferredLanguages):
            try container.encode("discover_external_subtitles", forKey: .action)
            try container.encode(mediaUri, forKey: .mediaUri)
            try container.encode(extraSearchPaths, forKey: .extraSearchPaths)
            try container.encode(preferredLanguages, forKey: .preferredLanguages)
        case .selectExternalSubtitle(let path):
            try container.encode("select_external_subtitle", forKey: .action)
            try container.encodeIfPresent(path, forKey: .path)
        case .setSubtitleStyle(let style):
            try container.encode("set_subtitle_style", forKey: .action)
            try container.encode(style, forKey: .style)
        case .setAppearance(let language, let themeMode, let accentColor):
            try container.encode("set_appearance", forKey: .action)
            try container.encodeIfPresent(language, forKey: .language)
            try container.encodeIfPresent(themeMode, forKey: .themeMode)
            try container.encodeIfPresent(accentColor, forKey: .accentColor)
        case .addLibraryFolder(let path):
            try container.encode("add_library_folder", forKey: .action)
            try container.encode(path, forKey: .path)
        case .removeLibraryFolder(let id):
            try container.encode("remove_library_folder", forKey: .action)
            try container.encode(id, forKey: .id)
        case .listLibraryFolders:
            try container.encode("list_library_folders", forKey: .action)
        case .scanLibrary(let folderId, let refreshMetadata):
            try container.encode("scan_library", forKey: .action)
            try container.encodeIfPresent(folderId, forKey: .folderId)
            try container.encode(refreshMetadata, forKey: .refreshMetadata)
        case .cancelLibraryScan:
            try container.encode("cancel_library_scan", forKey: .action)
        case .queryLibrary(let kind, let query, let sortBy, let watched, let tag, let offset, let limit):
            try container.encode("query_library", forKey: .action)
            try container.encodeIfPresent(kind, forKey: .kind)
            try container.encode(query, forKey: .query)
            try container.encode(sortBy, forKey: .sortBy)
            try container.encode(watched, forKey: .watched)
            try container.encodeIfPresent(tag, forKey: .tag)
            try container.encode(offset, forKey: .offset)
            try container.encode(limit, forKey: .limit)
        case .missingVideoMetadata(let limit, let after):
            try container.encode("missing_video_metadata", forKey: .action)
            try container.encode(limit, forKey: .limit)
            try container.encodeIfPresent(after, forKey: .after)
        case .updateProbedVideoMetadata(let uri, let expectedModifiedAt, let durationSecs, let videoWidth, let videoHeight):
            try container.encode("update_probed_video_metadata", forKey: .action)
            try container.encode(uri, forKey: .uri)
            try container.encodeIfPresent(expectedModifiedAt, forKey: .expectedModifiedAt)
            try container.encodeIfPresent(durationSecs, forKey: .durationSecs)
            try container.encodeIfPresent(videoWidth, forKey: .videoWidth)
            try container.encodeIfPresent(videoHeight, forKey: .videoHeight)
        case .globalSearch(let query):
            try container.encode("global_search", forKey: .action)
            try container.encode(query, forKey: .query)
        case .listHistory(let limit):
            try container.encode("list_history", forKey: .action)
            try container.encode(limit, forKey: .limit)
        case .recentInProgress(let limit):
            try container.encode("recent_in_progress", forKey: .action)
            try container.encode(limit, forKey: .limit)
        case .deleteHistory(let uri):
            try container.encode("delete_history", forKey: .action)
            try container.encode(uri, forKey: .uri)
        case .clearHistory:
            try container.encode("clear_history", forKey: .action)
        case .listSavedPlaylists:
            try container.encode("list_saved_playlists", forKey: .action)
        case .savedPlaylistItems(let playlistId):
            try container.encode("saved_playlist_items", forKey: .action)
            try container.encode(playlistId, forKey: .playlistId)
        case .createSavedPlaylist(let name):
            try container.encode("create_saved_playlist", forKey: .action)
            try container.encode(name, forKey: .name)
        case .renameSavedPlaylist(let playlistId, let name):
            try container.encode("rename_saved_playlist", forKey: .action)
            try container.encode(playlistId, forKey: .playlistId)
            try container.encode(name, forKey: .name)
        case .deleteSavedPlaylist(let playlistId):
            try container.encode("delete_saved_playlist", forKey: .action)
            try container.encode(playlistId, forKey: .playlistId)
        case .appendCurrentToPlaylist(let playlistId):
            try container.encode("append_current_to_playlist", forKey: .action)
            try container.encode(playlistId, forKey: .playlistId)
        case .removeSavedPlaylistItem(let playlistId, let position):
            try container.encode("remove_saved_playlist_item", forKey: .action)
            try container.encode(playlistId, forKey: .playlistId)
            try container.encode(position, forKey: .position)
        case .playSavedPlaylistTrack(let playlistId, let position):
            try container.encode("play_saved_playlist_track", forKey: .action)
            try container.encode(playlistId, forKey: .playlistId)
            try container.encode(position, forKey: .position)
        case .enqueueSavedPlaylist(let playlistId):
            try container.encode("enqueue_saved_playlist", forKey: .action)
            try container.encode(playlistId, forKey: .playlistId)
        case .saveQueueAsPlaylist(let name, let overwrite):
            try container.encode("save_queue_as_playlist", forKey: .action)
            try container.encode(name, forKey: .name)
            try container.encode(overwrite, forKey: .overwrite)
        case .importM3u(let path, let enqueue):
            try container.encode("import_m3u", forKey: .action)
            try container.encode(path, forKey: .path)
            try container.encode(enqueue, forKey: .enqueue)
        case .exportQueueM3u(let path, let playlistId):
            try container.encode("export_queue_m3u", forKey: .action)
            try container.encode(path, forKey: .path)
            try container.encodeIfPresent(playlistId, forKey: .playlistId)
        case .querySmartPlaylist(let kind):
            try container.encode("query_smart_playlist", forKey: .action)
            try container.encode(kind, forKey: .kind)
        case .playSmartPlaylist(let kind):
            try container.encode("play_smart_playlist", forKey: .action)
            try container.encode(kind, forKey: .kind)
        case .enqueueSmartPlaylist(let kind):
            try container.encode("enqueue_smart_playlist", forKey: .action)
            try container.encode(kind, forKey: .kind)
        case .listCustomSmartPlaylists:
            try container.encode("list_custom_smart_playlists", forKey: .action)
        case .queryCustomSmartPlaylist(let id):
            try container.encode("query_custom_smart_playlist", forKey: .action)
            try container.encode(id, forKey: .id)
        case .previewCustomSmartPlaylist(let draft):
            try container.encode("preview_custom_smart_playlist", forKey: .action)
            try container.encode(draft, forKey: .draft)
        case .createCustomSmartPlaylist(let draft):
            try container.encode("create_custom_smart_playlist", forKey: .action)
            try container.encode(draft, forKey: .draft)
        case .updateCustomSmartPlaylist(let id, let draft):
            try container.encode("update_custom_smart_playlist", forKey: .action)
            try container.encode(id, forKey: .id)
            try container.encode(draft, forKey: .draft)
        case .deleteCustomSmartPlaylist(let id):
            try container.encode("delete_custom_smart_playlist", forKey: .action)
            try container.encode(id, forKey: .id)
        case .playCustomSmartPlaylist(let id):
            try container.encode("play_custom_smart_playlist", forKey: .action)
            try container.encode(id, forKey: .id)
        case .enqueueCustomSmartPlaylist(let id):
            try container.encode("enqueue_custom_smart_playlist", forKey: .action)
            try container.encode(id, forKey: .id)
        case .sortQueue(let sortBy):
            try container.encode("sort_queue", forKey: .action)
            try container.encode(sortBy, forKey: .sortBy)
        case .reverseQueue:
            try container.encode("reverse_queue", forKey: .action)
        case .deduplicateQueue:
            try container.encode("deduplicate_queue", forKey: .action)
        case .toggleCurrentFavorite:
            try container.encode("toggle_current_favorite", forKey: .action)
        case .toggleFavorite(let uri, let title, let mediaKind):
            try container.encode("toggle_favorite", forKey: .action)
            try container.encode(uri, forKey: .uri)
            try container.encode(title, forKey: .title)
            try container.encodeIfPresent(mediaKind, forKey: .mediaKind)
        case .removeFavorite(let uri):
            try container.encode("remove_favorite", forKey: .action)
            try container.encode(uri, forKey: .uri)
        case .listFavorites(let query):
            try container.encode("list_favorites", forKey: .action)
            try container.encode(query, forKey: .query)
        case .playAllFavorites(let query):
            try container.encode("play_all_favorites", forKey: .action)
            try container.encode(query, forKey: .query)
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
