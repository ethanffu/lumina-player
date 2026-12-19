import Foundation

/// Capability flags used to hide or disable unsupported playback controls.
public enum BridgeFeature: String, CaseIterable, Sendable {
    case localPlayback = "local_playback"
    case networkPlayback = "network_playback"
    case trackSelection = "track_selection"
    case externalSubtitles = "external_subtitles"
    case subtitleStyle = "subtitle_style"
    case subtitleDelay = "subtitle_delay"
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
    case themes = "themes"
    case locale = "locale"
    case shortcuts = "shortcuts"
    case backgroundAudio = "background_audio"
    case miniPlayer = "mini_player"
    case pictureInPicture = "picture_in_picture"
    case mediaSession = "media_session"
}

extension BridgeCapabilities {
    /// True when a command kind (`load`, `seek_absolute`, ...) is advertised in
    /// `supported_commands`, so UI controls can be gated before dispatch.
    public func supportsCommand(_ rawCommand: String) -> Bool {
        supportedCommands.contains(rawCommand)
    }

    /// True when the advertised feature is available on this platform build.
    ///
    /// Prefers the generic `playbackCapabilities.features` projection when the
    /// bridge provides it and falls back to the legacy capability flags for
    /// older bridge JSON that omits `playbackCapabilities`.
    public func supportsFeature(_ feature: BridgeFeature) -> Bool {
        // Host-declared P2 parity features prefer the canonical 35-flag
        // projection when present, then legacy p2Capabilities aliases, then the
        // additive legacy flags. Divergent older fields never override the
        // canonical list.
        switch feature {
        case .themes:
            return supportsParityFeature(.themes, legacyFallback: supportsThemes)
        case .locale:
            return supportsParityFeature(.locale, legacyFallback: supportsLocale)
        case .shortcuts:
            return supportsParityFeature(.shortcuts, legacyFallback: supportsShortcuts)
        case .backgroundAudio:
            return supportsParityFeature(.backgroundAudio, legacyFallback: supportsBackgroundAudio)
        case .miniPlayer:
            return supportsParityFeature(.miniPlayer, legacyFallback: supportsMiniPlayer ?? false)
        case .mediaSession:
            return supportsParityFeature(.mediaSession, legacyFallback: supportsMediaSession ?? false)
        case .pictureInPicture:
            // PiP is a host feature without a canonical parity flag; runtime
            // device/video gating happens in AppModel.
            return supportsPictureInPicture
        default:
            break
        }
        if let generic = playbackCapabilities {
            switch feature {
            case .trackSelection:
                return generic.supportsTrackSelection
            case .networkPlayback:
                return generic.supportsNetworkUriSource
            default:
                if let identifier = Self.genericFeatureIdentifier(for: feature) {
                    return generic.supportsFeature(identifier)
                }
            }
        }
        return legacySupports(feature)
    }

    /// Resolve a canonical parity feature, preferring `parityCapabilities`,
    /// then legacy `p2Capabilities` aliases, then the additive legacy flag.
    public func supportsParityFeature(
        _ feature: ParityFeatureId,
        legacyFallback: Bool? = nil
    ) -> Bool {
        if let parity = parityCapabilities {
            return parity.supports(feature)
        }
        if let p2 = p2Capabilities {
            switch feature {
            case .themes, .locale:
                return p2.themesLocale
            case .shortcuts:
                return p2.keyboardPointerShortcuts
            case .libraryScan, .libraryResume:
                return p2.mediaLibrary
            case .history, .playlists, .favorites, .search:
                return p2.historyPlaylistsFavoritesSearch
            case .backgroundAudio, .miniPlayer:
                return p2.backgroundAudioMiniPlayer
            case .mediaSession:
                return p2.mediaSession
            default:
                break
            }
        }
        if let legacyFallback {
            return legacyFallback
        }
        return legacySupports(feature)
    }

    private func legacySupports(_ feature: ParityFeatureId) -> Bool {
        switch feature {
        case .subtitleDiscovery:
            return supportsExternalSubtitle
        case .subtitleBasicStyling:
            return supportsSubtitleStyle
        case .themes:
            return supportsThemes ?? false
        case .locale:
            return supportsLocale ?? false
        case .shortcuts:
            return supportsShortcuts ?? false
        case .backgroundAudio:
            return supportsBackgroundAudio
        case .miniPlayer:
            return supportsMiniPlayer ?? false
        case .mediaSession:
            return supportsMediaSession ?? false
        default:
            return false
        }
    }

    /// True when every required canonical parity feature is declared.
    public func supportsParityGroup(_ required: [ParityFeatureId]) -> Bool {
        !required.isEmpty && required.allSatisfy { supportsParityFeature($0) }
    }

    /// Exempt features are always unsupported regardless of payload claims.
    public func isExemptionSupported(_ id: ExemptionId) -> Bool {
        _ = id
        return false
    }

    /// Decoded exemption status when the bridge emits `exemptions`.
    public func exemptionStatus(_ id: ExemptionId) -> ExemptionStatus? {
        exemptions?.status(for: id)
    }

    /// Legacy `BridgeCapabilities` flag lookup used for older bridge JSON and
    /// for features without a generic `PlaybackCapabilities` entry.
    public func supports(_ feature: BridgeFeature) -> Bool {
        supportsFeature(feature)
    }

    /// Generic `PlaybackCapabilities.features` identifier for a legacy feature,
    /// or nil when the generic contract has no equivalent entry.
    private static func genericFeatureIdentifier(for feature: BridgeFeature) -> String? {
        switch feature {
        case .localPlayback: return "local_path_source"
        case .externalSubtitles: return "external_subtitles"
        case .subtitleStyle: return "subtitle_style"
        case .subtitleDelay: return "subtitle_delay"
        case .dualSubtitles: return "secondary_subtitle"
        case .chapters: return "chapters"
        case .abLoop: return "ab_loop"
        case .screenshot: return "screenshot"
        case .frameStep: return "frame_step"
        case .videoTransform: return "video_transform"
        case .videoAdjustments: return "video_adjustments"
        case .videoCrop: return "video_crop"
        case .deinterlace: return "deinterlace"
        case .toneMappingModes: return "tone_mapping"
        case .deband: return "deband"
        case .interpolation: return "interpolation"
        case .glslShaders: return "glsl_shaders"
        case .audioDelay: return "audio_delay"
        case .audioEqualizer: return "audio_equalizer"
        case .audioNormalization: return "audio_normalization"
        case .replaygain: return "replay_gain"
        case .gapless: return "gapless_audio"
        case .channelMix: return "audio_channel_mix"
        case .visualizer: return "visualizer"
        case .audioDevices: return "audio_devices"
        case .networkConfig: return "network_config"
        case .statistics: return "stats"
        case .networkPlayback, .trackSelection, .assStyling, .ytdl, .ffmpeg,
             .embeddedSubtitleExtraction, .hardwareDecodingControl, .themes,
             .locale, .shortcuts, .backgroundAudio, .miniPlayer, .pictureInPicture,
             .mediaSession:
            return nil
        }
    }

    private func legacySupports(_ feature: BridgeFeature) -> Bool {
        switch feature {
        case .localPlayback:
            return supportsLocalPlayback
        case .networkPlayback:
            return supportsNetwork && supportsDirectUrl
        case .trackSelection:
            return supportsTrackSelect
        case .externalSubtitles:
            return supportsExternalSubtitle
        case .subtitleStyle:
            return supportsSubtitleStyle
        case .subtitleDelay:
            return supportsSubtitleDelay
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
        case .themes:
            return supportsThemes ?? false
        case .locale:
            return supportsLocale ?? false
        case .shortcuts:
            return supportsShortcuts ?? false
        case .backgroundAudio:
            return supportsBackgroundAudio
        case .miniPlayer:
            return supportsMiniPlayer ?? false
        case .pictureInPicture:
            return supportsPictureInPicture
        case .mediaSession:
            return supportsMediaSession ?? false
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
        supportsFeature(.trackSelection)
    }

    public var showsEqualizerControls: Bool {
        supportsFeature(.audioEqualizer)
    }

    public var showsAssStyleControls: Bool {
        supportsFeature(.assStyling)
    }

    public var showsFrameStepControls: Bool {
        supportsFeature(.frameStep)
    }

    public var showsDeinterlaceControls: Bool {
        supportsFeature(.deinterlace)
    }

    public var showsExternalSubtitleControls: Bool {
        supportsFeature(.externalSubtitles)
    }

    public var showsSubtitleStyleControls: Bool {
        supportsFeature(.subtitleStyle)
    }

    public var showsThemeControls: Bool {
        supportsFeature(.themes)
    }

    public var showsLocaleControls: Bool {
        supportsFeature(.locale)
    }

    public var showsShortcutControls: Bool {
        supportsFeature(.shortcuts)
    }

    public var showsBackgroundAudioControls: Bool {
        supportsFeature(.backgroundAudio)
    }

    public var showsMiniPlayerControls: Bool {
        supportsFeature(.miniPlayer)
    }

    public var showsPictureInPictureControls: Bool {
        supportsFeature(.pictureInPicture)
    }

    public var showsMediaSessionControls: Bool {
        supportsFeature(.mediaSession)
    }

    public var supportsMiniPlayerFeature: Bool {
        supportsFeature(.miniPlayer)
    }

    public var supportsMediaSessionFeature: Bool {
        supportsFeature(.mediaSession)
    }

    public var supportsBackgroundAudioFeature: Bool {
        supportsFeature(.backgroundAudio)
    }

    public var supportsPictureInPictureFeature: Bool {
        supportsFeature(.pictureInPicture)
    }
}

extension BridgeCapabilities {
    /// P2 content capability flags resolved from the canonical 35-flag parity
    /// projection (legacy `p2Capabilities` aliases are the fallback for older
    /// bridge JSON, and the legacy flags remain the final fallback for the
    /// P2 W-A1 features).
    public var supportsLibraryScan: Bool { supportsParityFeature(.libraryScan) }
    public var supportsLibraryResume: Bool { supportsParityFeature(.libraryResume) }
    public var supportsHistory: Bool { supportsParityFeature(.history) }
    public var supportsPlaylists: Bool { supportsParityFeature(.playlists) }
    public var supportsFavorites: Bool { supportsParityFeature(.favorites) }
    public var supportsSearch: Bool { supportsParityFeature(.search) }

    public var supportsMediaLibrary: Bool {
        supportsLibraryScan && supportsLibraryResume
    }

    public var supportsHistoryPlaylistsFavoritesSearch: Bool {
        supportsHistory && supportsPlaylists && supportsFavorites && supportsSearch
    }

    public var showsLibraryControls: Bool { supportsMediaLibrary }
    public var showsHistoryControls: Bool { supportsHistory }
    public var showsPlaylistControls: Bool { supportsPlaylists }
    public var showsFavoriteControls: Bool { supportsFavorites }
    public var showsSearchControls: Bool { supportsSearch }
}
