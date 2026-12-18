import Foundation

/// Capability flags used to hide or disable unsupported playback controls.
public enum BridgeFeature: String, CaseIterable, Sendable {
    case localPlayback = "local_playback"
    case networkPlayback = "network_playback"
    case trackSelection = "track_selection"
    case externalSubtitles = "external_subtitles"
    case assStyling = "ass_styling"
    case dualSubtitles = "dual_subtitles"
    case chapters = "chapters"
    case abLoop = "ab_loop"
    case screenshot = "screenshot"
    case frameStep = "frame_step"
    case videoTransform = "video_transform"
    case videoAdjustments = "video_adjustments"
    case videoCrop = "video_crop"
    case deinterlace = "deinterlace"
    case toneMappingModes = "tone_mapping_modes"
    case deband = "deband"
    case interpolation = "interpolation"
    case glslShaders = "glsl_shaders"
    case audioDelay = "audio_delay"
    case audioEqualizer = "audio_equalizer"
    case audioNormalization = "audio_normalization"
    case replaygain = "replaygain"
    case gapless = "gapless"
    case channelMix = "channel_mix"
    case visualizer = "visualizer"
    case audioDevices = "audio_devices"
    case networkConfig = "network_config"
    case ytdl = "ytdl"
    case ffmpeg = "ffmpeg"
    case embeddedSubtitleExtraction = "embedded_subtitle_extraction"
    case statistics = "statistics"
    case hardwareDecodingControl = "hardware_decoding_control"
}

extension BridgeCapabilities {
    /// True when a command kind (`load`, `seek_absolute`, ...) is advertised in
    /// `supported_commands`, so UI controls can be gated before dispatch.
    public func supportsCommand(_ rawCommand: String) -> Bool {
        supportedCommands.contains(rawCommand)
    }

    /// True when the advertised feature is available on this platform build.
    public func supports(_ feature: BridgeFeature) -> Bool {
        switch feature {
        case .localPlayback:
            return supportsLocalPlayback
        case .networkPlayback:
            return supportsNetwork && supportsDirectUrl
        case .trackSelection:
            return supportsTrackSelect
        case .externalSubtitles:
            return supportsExternalSubtitle
        case .assStyling:
            return supportsAssStyling
        case .dualSubtitles:
            return supportsDualSubtitles
        case .chapters:
            return supportsChapters
        case .abLoop:
            return supportsAbLoop
        case .screenshot:
            return supportsScreenshot
        case .frameStep:
            return supportsFrameStep
        case .videoTransform:
            return supportsVideoTransform
        case .videoAdjustments:
            return supportsVideoAdjustments
        case .videoCrop:
            return supportsVideoCrop
        case .deinterlace:
            return supportsDeinterlace
        case .toneMappingModes:
            return supportsToneMappingModes
        case .deband:
            return supportsDeband
        case .interpolation:
            return supportsInterpolation
        case .glslShaders:
            return supportsGlslShaders
        case .audioDelay:
            return supportsAudioDelay
        case .audioEqualizer:
            return supportsAudioEq
        case .audioNormalization:
            return supportsAudioNormalization
        case .replaygain:
            return supportsReplaygain
        case .gapless:
            return supportsGapless
        case .channelMix:
            return supportsChannelMix
        case .visualizer:
            return supportsVisualizer
        case .audioDevices:
            return supportsAudioDevices
        case .networkConfig:
            return supportsNetworkConfig
        case .ytdl:
            return supportsYtdl
        case .ffmpeg:
            return supportsFfmpeg
        case .embeddedSubtitleExtraction:
            return supportsEmbeddedSubtitleExtraction
        case .statistics:
            return supportsStats
        case .hardwareDecodingControl:
            return supportsHwdecControl
        }
    }

    /// True when the requested hardware decoding mode string is advertised
    /// (`auto-safe`, `videotoolbox` on iOS v1).
    public func acceptsHwdecMode(_ mode: String) -> Bool {
        hwdecModes.contains(mode)
    }

    /// Maximum volume percentage the platform backend can apply.
    public var volumeCeiling: Double {
        Double(volumeMaxPercent)
    }

    /// Generic core capabilities when present; legacy fallbacks are used when
    /// an older bridge response omits `playbackCapabilities`.
    public var genericCapabilities: PlaybackCapabilities? {
        playbackCapabilities
    }

    /// True when embedded audio track selection (`AVMediaSelectionGroup`) is
    /// available. Prefers the generic feature list and falls back to the
    /// legacy iOS flag.
    public var supportsAudioTrackSelection: Bool {
        if let generic = playbackCapabilities {
            return generic.supportsAudioTrackSelection
        }
        return supportsTrackSelect
    }

    /// True when embedded subtitle track selection is available.
    public var supportsSubtitleTrackSelection: Bool {
        if let generic = playbackCapabilities {
            return generic.supportsSubtitleTrackSelection
        }
        return supportsTrackSelect
    }

    /// Clamp a volume percentage using the generic capabilities when present,
    /// otherwise the legacy `volume_max_percent` ceiling.
    public func clampedVolume(_ volume: Double) -> Double {
        if let generic = playbackCapabilities {
            return generic.clampVolume(volume)
        }
        guard volume.isFinite else { return volumeCeiling }
        return min(max(volume, 0.0), volumeCeiling)
    }

    /// Clamp a playback speed using the generic capabilities when present,
    /// otherwise the legacy `speed_range`.
    public func clampedSpeed(_ speed: Double) -> Double {
        if let generic = playbackCapabilities {
            return generic.clampSpeed(speed)
        }
        return speedRange.clamp(speed)
    }

    public var effectiveSpeedRange: SpeedRange {
        playbackCapabilities?.speedRange ?? speedRange
    }

    // Explicit UI gating helpers for controls that are hidden when a feature
    // is unavailable on the current platform build.
    public var showsTrackSelectionControls: Bool {
        supports(.trackSelection)
    }

    public var showsEqualizerControls: Bool {
        supports(.audioEqualizer)
    }

    public var showsAssStyleControls: Bool {
        supports(.assStyling)
    }

    public var showsFrameStepControls: Bool {
        supports(.frameStep)
    }

    public var showsDeinterlaceControls: Bool {
        supports(.deinterlace)
    }
}
