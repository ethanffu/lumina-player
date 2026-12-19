import Foundation
import LuminaCoreKit
import MediaPlayer
import UIKit

/// Bridges the Rust controller snapshot to `MPNowPlayingInfoCenter` and maps
/// `MPRemoteCommandCenter` events back into Rust bridge actions through
/// `AppModel`. All MediaPlayer calls run on the main thread.
final class MediaSessionController {
    /// Receives normalized remote commands; `AppModel` dispatches the mapped
    /// `BridgeAction` to the Rust bridge/core controller.
    var onCommand: ((SystemRemoteCommand) -> Void)?

    private var isRegistered = false
    private var targets: [(MPRemoteCommand, Any)] = []
    private var cachedArtworkData: Data?
    private var cachedArtwork: MPMediaItemArtwork?

    /// Register play/pause/toggle/next/previous/seek/skip handlers exactly once.
    func registerCommands() {
        guard !isRegistered else { return }
        let center = MPRemoteCommandCenter.shared()

        center.skipForwardCommand.preferredIntervals = [
            NSNumber(value: 10.0),
            NSNumber(value: 30.0),
        ]
        center.skipBackwardCommand.preferredIntervals = [
            NSNumber(value: 10.0),
            NSNumber(value: 30.0),
        ]

        add(center.playCommand) { [weak self] _ in
            guard let self else { return .noActionableNowPlayingItem }
            self.emit(.play)
            return .success
        }
        add(center.pauseCommand) { [weak self] _ in
            guard let self else { return .noActionableNowPlayingItem }
            self.emit(.pause)
            return .success
        }
        add(center.togglePlayPauseCommand) { [weak self] _ in
            guard let self else { return .noActionableNowPlayingItem }
            self.emit(.togglePlayPause)
            return .success
        }
        add(center.nextTrackCommand) { [weak self] _ in
            guard let self else { return .noActionableNowPlayingItem }
            self.emit(.nextTrack)
            return .success
        }
        add(center.previousTrackCommand) { [weak self] _ in
            guard let self else { return .noActionableNowPlayingItem }
            self.emit(.previousTrack)
            return .success
        }
        add(center.changePlaybackPositionCommand) { [weak self] event in
            guard let self, let positionEvent = event as? MPChangePlaybackPositionCommandEvent else {
                return .commandFailed
            }
            self.emit(.changePosition(positionEvent.positionTime))
            return .success
        }
        add(center.skipForwardCommand) { [weak self] event in
            guard let self, let skipEvent = event as? MPSkipIntervalCommandEvent else {
                return .commandFailed
            }
            let interval = skipEvent.interval.isFinite && skipEvent.interval > 0
                ? skipEvent.interval
                : 10.0
            self.emit(.skipForward(interval))
            return .success
        }
        add(center.skipBackwardCommand) { [weak self] event in
            guard let self, let skipEvent = event as? MPSkipIntervalCommandEvent else {
                return .commandFailed
            }
            let interval = skipEvent.interval.isFinite && skipEvent.interval > 0
                ? skipEvent.interval
                : 10.0
            self.emit(.skipBackward(interval))
            return .success
        }
        isRegistered = true
    }

    /// Publish or clear now-playing metadata/state from the normalized model.
    /// `supported` mirrors the canonical media-session capability.
    func update(model: NowPlayingModel, artworkData: Data?, supported: Bool) {
        guard supported && !model.shouldClear else {
            clear()
            return
        }
        updateCommands(enabled: model.isActive)
        var info: [String: Any] = [:]
        if !model.title.isEmpty {
            info[MPMediaItemPropertyTitle] = model.title
        }
        if let artist = model.artist {
            info[MPMediaItemPropertyArtist] = artist
        }
        if let album = model.album {
            info[MPMediaItemPropertyAlbumTitle] = album
        }
        if model.durationSecs > 0 {
            info[MPMediaItemPropertyPlaybackDuration] = model.durationSecs
        }
        info[MPNowPlayingInfoPropertyElapsedPlaybackTime] = model.positionSecs
        info[MPNowPlayingInfoPropertyPlaybackRate] = model.playbackRate
        if let artwork = artwork(for: artworkData) {
            info[MPMediaItemPropertyArtwork] = artwork
        }
        let center = MPNowPlayingInfoCenter.default()
        center.nowPlayingInfo = info
        center.playbackState = playbackState(for: model.state)
    }

    /// Clear now-playing metadata, reset playback state and disable commands.
    func clear() {
        updateCommands(enabled: false)
        let center = MPNowPlayingInfoCenter.default()
        center.nowPlayingInfo = nil
        center.playbackState = .stopped
        cachedArtwork = nil
        cachedArtworkData = nil
    }

    /// Remove every remote-command target and clear the now-playing center.
    func shutdown() {
        clear()
        guard isRegistered else { return }
        for (command, token) in targets {
            command.removeTarget(token)
        }
        targets.removeAll()
        isRegistered = false
    }

    private func add(
        _ command: MPRemoteCommand,
        handler: @escaping (MPRemoteCommandEvent) -> MPRemoteCommandHandlerStatus
    ) {
        command.isEnabled = true
        let token = command.addTarget(handler: handler)
        targets.append((command, token))
    }

    private func emit(_ command: SystemRemoteCommand) {
        if Thread.isMainThread {
            onCommand?(command)
        } else {
            DispatchQueue.main.async { [weak self] in
                self?.onCommand?(command)
            }
        }
    }

    private func updateCommands(enabled: Bool) {
        let center = MPRemoteCommandCenter.shared()
        center.playCommand.isEnabled = enabled
        center.pauseCommand.isEnabled = enabled
        center.togglePlayPauseCommand.isEnabled = enabled
        center.nextTrackCommand.isEnabled = enabled
        center.previousTrackCommand.isEnabled = enabled
        center.changePlaybackPositionCommand.isEnabled = enabled
        center.skipForwardCommand.isEnabled = enabled
        center.skipBackwardCommand.isEnabled = enabled
    }

    private func playbackState(for state: SystemPlaybackState) -> MPNowPlayingPlaybackState {
        switch state {
        case .playing:
            return .playing
        case .paused:
            return .paused
        case .loading:
            return .unknown
        case .stopped:
            return .stopped
        case .unknown:
            return .unknown
        }
    }

    /// Best-effort embedded artwork cache keyed by the raw image bytes. Invalid
    /// or empty data simply publishes metadata without artwork.
    private func artwork(for data: Data?) -> MPMediaItemArtwork? {
        guard let data, !data.isEmpty else {
            cachedArtworkData = nil
            cachedArtwork = nil
            return nil
        }
        if data == cachedArtworkData {
            return cachedArtwork
        }
        cachedArtworkData = data
        guard let image = UIImage(data: data) else {
            cachedArtwork = nil
            return nil
        }
        cachedArtwork = MPMediaItemArtwork(boundsSize: image.size) { _ in image }
        return cachedArtwork
    }
}
