import Foundation

// Pure, host-testable policy for the iOS P2 system integration surfaces:
// AVAudioSession configuration/interruption decisions, the persistent mini
// player, AVPictureInPictureController availability gating and
// MPNowPlayingInfoCenter/MPRemoteCommandCenter mapping. The app target feeds
// these models to the native AVFoundation/MediaPlayer controllers so behavior
// can be unit-tested in the shared SwiftPM XCTest suite without an Apple
// framework runtime.

/// Playback state projection used for system now-playing metadata.
public enum SystemPlaybackState: String, Equatable, Sendable {
    case unknown
    case loading
    case playing
    case paused
    case stopped
}

/// Normalized now-playing metadata published to `MPNowPlayingInfoCenter`.
///
/// `artist`/`album` are optional because not every source exposes tags; the
/// Swift host fills them from the Rust snapshot metadata projection when
/// AVFoundation/embedded tags provide them. Artwork is handled separately by
/// `MediaSessionController` (it is not serializable in bridge JSON).
public struct NowPlayingModel: Equatable, Sendable {
    public let title: String
    public let artist: String?
    public let album: String?
    public let durationSecs: Double
    public let positionSecs: Double
    public let playbackRate: Double
    public let state: SystemPlaybackState

    public init(
        title: String,
        artist: String? = nil,
        album: String? = nil,
        durationSecs: Double,
        positionSecs: Double,
        playbackRate: Double,
        state: SystemPlaybackState
    ) {
        self.title = title.trimmingCharacters(in: .whitespacesAndNewlines)
        self.artist = NowPlayingModel.cleanText(artist)
        self.album = NowPlayingModel.cleanText(album)
        let duration = durationSecs.isFinite && durationSecs > 0 ? durationSecs : 0
        self.durationSecs = duration
        let position = positionSecs.isFinite && positionSecs > 0 ? positionSecs : 0
        self.positionSecs = duration > 0 ? min(position, duration) : position
        let rate = playbackRate.isFinite && playbackRate > 0 ? playbackRate : 0
        self.playbackRate = state == .playing ? (rate > 0 ? rate : 1.0) : 0
        self.state = state
    }

    /// Build from the controller snapshot. Missing source / idle / stopped
    /// states normalize to `.stopped` so stale now-playing metadata is cleared.
    public init(snapshot: BridgeSnapshot) {
        let rawStatus = snapshot.status.lowercased()
        let rawState: SystemPlaybackState
        switch rawStatus {
        case "playing":
            rawState = .playing
        case "paused":
            rawState = .paused
        case "loading":
            rawState = .loading
        default:
            rawState = .stopped
        }
        let active = snapshot.source != nil && rawState != .stopped
        let title = snapshot.title.isEmpty ? NowPlayingModel.sourceTitle(snapshot.source) : snapshot.title
        self.init(
            title: title,
            artist: snapshot.artist,
            album: snapshot.album,
            durationSecs: snapshot.duration,
            positionSecs: snapshot.position,
            playbackRate: snapshot.speed,
            state: active ? rawState : .stopped
        )
    }

    /// True when the system now-playing center should be cleared and remote
    /// commands disabled.
    public var shouldClear: Bool {
        state == .stopped
    }

    /// True while media is loaded (playing, paused or buffering).
    public var isActive: Bool {
        state == .playing || state == .paused || state == .loading
    }

    private static func cleanText(_ value: String?) -> String? {
        guard let trimmed = value?.trimmingCharacters(in: .whitespacesAndNewlines),
              !trimmed.isEmpty else {
            return nil
        }
        return trimmed
    }

    private static func sourceTitle(_ source: MediaSource?) -> String {
        guard let source else { return "" }
        switch source {
        case .localPath(let path):
            return URL(fileURLWithPath: path).lastPathComponent
        case .uri(let raw):
            let parsed = URL(string: raw)
            if let parsed, !parsed.lastPathComponent.isEmpty {
                return parsed.lastPathComponent
            }
            return raw
        case .fileDescriptor(_, let displayName):
            return displayName
        }
    }
}

/// Remote media commands mapped from `MPRemoteCommandCenter` events into the
/// shared Rust bridge action vocabulary (same commands as the in-app controls).
public enum SystemRemoteCommand: Equatable, Sendable {
    case play
    case pause
    case togglePlayPause
    case nextTrack
    case previousTrack
    case changePosition(Double)
    case skipForward(Double)
    case skipBackward(Double)

    /// Bridge action dispatched to the Rust core; nil for invalid/non-finite
    /// remote payloads which must never move playback to NaN/∞.
    public var bridgeAction: BridgeAction? {
        switch self {
        case .play:
            return .play
        case .pause:
            return .pause
        case .togglePlayPause:
            return .togglePause
        case .nextTrack:
            return .nextTrack
        case .previousTrack:
            return .previousTrack
        case .changePosition(let seconds):
            guard seconds.isFinite else { return nil }
            return .seekAbsolute(seconds: max(0, seconds))
        case .skipForward(let seconds):
            guard seconds.isFinite else { return nil }
            return .seekRelative(deltaSecs: abs(seconds))
        case .skipBackward(let seconds):
            guard seconds.isFinite else { return nil }
            return .seekRelative(deltaSecs: -abs(seconds))
        }
    }
}

/// Raw platform interruption/route-change policy decisions.
public enum AudioInterruptionPhase: Equatable, Sendable {
    case began
    case ended
}

public enum AudioInterruptionAction: Equatable, Sendable {
    case none
    case pause
    case resume
}

/// Pure AVAudioSession lifecycle/interruption policy.
public enum AudioSessionPolicy {
    /// Pause on interruption start when playing; resume on a `.shouldResume`
    /// ending only if playback was active before the interruption.
    public static func interruptionAction(
        phase: AudioInterruptionPhase,
        wasPlaying: Bool,
        shouldResume: Bool
    ) -> AudioInterruptionAction {
        switch phase {
        case .began:
            return wasPlaying ? .pause : .none
        case .ended:
            return wasPlaying && shouldResume ? .resume : .none
        }
    }

    /// Route changes that remove the active output pause playback; other route
    /// changes are no-ops.
    public static func routeChangeAction(oldDeviceUnavailable: Bool) -> AudioInterruptionAction {
        oldDeviceUnavailable ? .pause : .none
    }

    /// Activate the `.playback` session while media is loaded and playing,
    /// paused or buffering; deactivate when idle/stopped or no source exists.
    public static func shouldActivate(status: String, hasSource: Bool) -> Bool {
        guard hasSource else { return false }
        switch status.lowercased() {
        case "loading", "playing", "paused":
            return true
        default:
            return false
        }
    }

    public static func shouldDeactivate(status: String, hasSource: Bool) -> Bool {
        !shouldActivate(status: status, hasSource: hasSource)
    }
}

/// Honest runtime gating for `AVPictureInPictureController`.
public enum PictureInPictureAvailability: Equatable, Sendable {
    case available
    case capabilityDisabled
    case deviceUnsupported
    case noVideo

    public var isAvailable: Bool {
        self == .available
    }
}

public enum PictureInPicturePolicy {
    /// PiP is advertised only when the capability matrix supports it, the
    /// current device/simulator reports PiP support, and the loaded item has a
    /// video track. Any missing piece disables the control instead of failing
    /// silently at tap time.
    public static func availability(
        capabilityEnabled: Bool,
        deviceSupported: Bool,
        hasVideo: Bool
    ) -> PictureInPictureAvailability {
        if !capabilityEnabled { return .capabilityDisabled }
        if !deviceSupported { return .deviceUnsupported }
        if !hasVideo { return .noVideo }
        return .available
    }
}

/// Persistent compact/mini playback surface visibility policy.
public enum MiniPlayerPolicy {
    public static func shouldShow(
        capabilityEnabled: Bool,
        hasSource: Bool,
        status: String,
        isFullScreenPresented: Bool
    ) -> Bool {
        guard capabilityEnabled, hasSource, !isFullScreenPresented else { return false }
        switch status.lowercased() {
        case "loading", "playing", "paused":
            return true
        default:
            return false
        }
    }
}
