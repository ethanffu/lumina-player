import AVFoundation
import Foundation
import LuminaCoreKit

/// Native AVFoundation execution layer for the pure-Rust iOS contract.
///
/// Owns the `AVPlayer`/`AVPlayerItem`, executes queued `IosOp`s polled from the
/// C ABI bridge, and reports playback back as host event JSON. All methods are
/// expected to be called on the main thread (AppModel timer / SwiftUI
/// actions); AVFoundation callbacks hop back to the main queue before touching
/// state or emitting events.
final class AVPlayerHost: NSObject {
    let player = AVPlayer()

    /// Whether a newly loaded item should start playing automatically once it
    /// is ready. Driven by the user's persisted autoplay preference.
    var autoPlay: Bool = true

    /// Receives one host event JSON string per event; AppModel forwards it to
    /// `lumina_ios_on_host_event`.
    var onHostEvent: ((String) -> Void)?

    private var item: AVPlayerItem?
    private var currentGeneration: UInt64 = 0
    private var currentTitle: String = ""
    private var currentURL: URL?
    private var wantsPlay = false
    private var itemReady = false
    private var currentSpeed: Double = 1.0
    private var abLoopA: Double?
    private var abLoopB: Double?
    private var lastBuffering = false
    private var statusObservation: NSKeyValueObservation?
    private var timeControlObservation: NSKeyValueObservation?
    private var endObserver: NSObjectProtocol?
    private var failureObserver: NSObjectProtocol?
    private var timeObserverToken: Any?
    private var audioGroup: AVMediaSelectionGroup?
    private var legibleGroup: AVMediaSelectionGroup?
    private var audioOptions: [(id: Int64, option: AVMediaSelectionOption)] = []
    private var subtitleOptions: [(id: Int64, option: AVMediaSelectionOption)] = []

    /// Embedded cover artwork extracted from the loaded item's common metadata
    /// (best effort; nil when absent or unsupported). Used only by the system
    /// now-playing center and never sent through bridge JSON.
    private(set) var artworkData: Data?

    override init() {
        super.init()
        let interval = CMTime(seconds: 0.25, preferredTimescale: 600)
        timeObserverToken = player.addPeriodicTimeObserver(
            forInterval: interval,
            queue: .main
        ) { [weak self] time in
            self?.handleTimeUpdate(time)
        }
        timeControlObservation = player.observe(
            \.timeControlStatus,
            options: [.new]
        ) { [weak self] player, _ in
            DispatchQueue.main.async {
                self?.handleTimeControlStatus(player.timeControlStatus)
            }
        }
    }

    deinit {
        cleanup()
    }

    /// Tear down observers, timers and the current player item.
    func cleanup() {
        wantsPlay = false
        player.pause()
        detachItemObservers()
        player.replaceCurrentItem(with: nil)
        item = nil
        itemReady = false
        artworkData = nil
        currentURL = nil
        if let token = timeObserverToken {
            player.removeTimeObserver(token)
            timeObserverToken = nil
        }
        timeControlObservation?.invalidate()
        timeControlObservation = nil
    }

    // MARK: - Op execution

    /// Execute one queued host op and report `command_result` back to Rust.
    func execute(_ op: BridgeOp) {
        switch op.kind {
        case .load(let source, _):
            handleLoad(op, source: source)
        case .play:
            handlePlay(op)
        case .pause:
            handlePause(op)
        case .stop:
            handleStop(op)
        case .release:
            handleRelease(op)
        case .seek(let positionSecs):
            handleSeek(op, seconds: positionSecs)
        case .setVolume(let volumePercent):
            let clamped = min(max(volumePercent, 0.0), 100.0)
            player.volume = Float(clamped / 100.0)
            finish(op, error: nil)
        case .setMute(let muted):
            player.isMuted = muted
            finish(op, error: nil)
        case .setSpeed(let speed):
            let clamped = min(max(speed, 0.0), 8.0)
            currentSpeed = clamped
            if wantsPlay && itemReady {
                player.rate = Float(clamped)
            }
            finish(op, error: nil)
        case .setAudioTrack(let trackId):
            handleTrackSelection(op, trackId: trackId, subtitle: false)
        case .setSubtitleTrack(let trackId):
            handleTrackSelection(op, trackId: trackId, subtitle: true)
        case .setViewport:
            // SwiftUI/AVPlayerLayer owns the actual surface sizing; the logical
            // viewport is tracked in Rust already.
            finish(op, error: nil)
        case .setAbLoop(let a, let b):
            abLoopA = a
            abLoopB = b
            finish(op, error: nil)
        case .seekChapter:
            sendWarning("ios: chapter seeking is not implemented in the iOS P1 host; ignored")
            finish(op, error: nil)
        case .takeScreenshot:
            sendEvent([
                "generation": Int(op.generation),
                "type": "screenshot_failed",
                "message": "ios: screenshots are not implemented in the iOS P1 host"
            ])
            finish(op, error: nil)
        case .addExternalSubtitle(let path):
            handleAddExternalSubtitle(op, path: path)
        case .unsupported(let name):
            sendWarning("ios: op '\(name)' is not supported by the iOS P1 host; ignored")
            finish(op, error: nil)
        }
    }

    private func handleLoad(_ op: BridgeOp, source: MediaSource) {
        currentGeneration = op.generation
        detachItemObservers()
        item = nil
        itemReady = false
        lastBuffering = false
        abLoopA = nil
        abLoopB = nil
        audioGroup = nil
        legibleGroup = nil
        audioOptions = []
        subtitleOptions = []
        artworkData = nil
        wantsPlay = autoPlay

        let url: URL?
        let title: String
        switch source {
        case .localPath(let path):
            let fileURL = URL(fileURLWithPath: path)
            title = fileURL.lastPathComponent
            if FileManager.default.fileExists(atPath: path) {
                url = fileURL
            } else {
                url = nil
            }
        case .uri(let raw):
            let parsed = URL(string: raw)
            if let parsed, !parsed.lastPathComponent.isEmpty {
                title = parsed.lastPathComponent
            } else {
                title = raw
            }
            if let parsed,
               let scheme = parsed.scheme?.lowercased(),
               ["http", "https", "file"].contains(scheme) {
                if scheme == "file" && !FileManager.default.fileExists(atPath: parsed.path) {
                    url = nil
                } else {
                    url = parsed
                }
            } else {
                url = nil
            }
        case .fileDescriptor(_, let displayName):
            title = displayName
            url = nil
        }

        guard let url else {
            player.replaceCurrentItem(with: nil)
            let message = "ios: unable to open media source '\(title)'"
            finish(op, error: message)
            return
        }

        currentTitle = title
        currentURL = url
        let asset = AVURLAsset(url: url)
        let newItem = AVPlayerItem(asset: asset)
        item = newItem

        statusObservation = newItem.observe(
            \.status,
            options: [.new, .initial]
        ) { [weak self] observedItem, _ in
            DispatchQueue.main.async {
                guard let self, self.item === observedItem else { return }
                self.handleItemStatus(observedItem)
            }
        }
        endObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemDidPlayToEndTime,
            object: newItem,
            queue: .main
        ) { [weak self] _ in
            guard let self, self.item === newItem else { return }
            self.handleCompleted()
        }
        failureObserver = NotificationCenter.default.addObserver(
            forName: .AVPlayerItemFailedToPlayToEndTime,
            object: newItem,
            queue: .main
        ) { [weak self] note in
            guard let self, self.item === newItem else { return }
            let nsError = note.userInfo?[AVPlayerItemFailedToPlayToEndTimeErrorKey] as? NSError
            self.handleFailure(nsError?.localizedDescription ?? "Playback failed to reach the end")
        }

        player.replaceCurrentItem(with: newItem)
        finish(op, error: nil)
    }

    private func handlePlay(_ op: BridgeOp) {
        wantsPlay = true
        if itemReady {
            startPlayback()
            sendState("playing")
        }
        finish(op, error: nil)
    }

    private func handlePause(_ op: BridgeOp) {
        wantsPlay = false
        player.pause()
        if item != nil {
            sendState("paused")
        }
        finish(op, error: nil)
    }

    private func handleStop(_ op: BridgeOp) {
        wantsPlay = false
        currentGeneration = op.generation
        itemReady = false
        player.pause()
        detachItemObservers()
        player.replaceCurrentItem(with: nil)
        item = nil
        audioGroup = nil
        legibleGroup = nil
        audioOptions = []
        subtitleOptions = []
        lastBuffering = false
        currentTitle = ""
        artworkData = nil
        currentURL = nil
        finish(op, error: nil)
    }

    private func handleRelease(_ op: BridgeOp) {
        handleStop(op)
    }

    private func handleSeek(_ op: BridgeOp, seconds: Double) {
        guard item != nil else {
            finish(op, error: "no media loaded to seek")
            return
        }
        seekImmediate(to: max(0.0, seconds))
        finish(op, error: nil)
    }

    private func handleAddExternalSubtitle(_ op: BridgeOp, path: String) {
        // The external document is parsed and timed by the Rust bridge; the
        // Swift host only deselects any embedded legible option so
        // AVMediaSelectionGroup does not render a duplicate subtitle track.
        if itemReady, let item, let group = legibleGroup {
            item.select(nil, in: group)
            sendTracks()
        }
        _ = path
        finish(op, error: nil)
    }

    private func handleTrackSelection(_ op: BridgeOp, trackId: Int64?, subtitle: Bool) {
        guard let item, itemReady else {
            finish(op, error: "media is not ready for track selection")
            return
        }
        if subtitle {
            guard let group = legibleGroup else {
                finish(op, error: "no selectable subtitle group is available")
                return
            }
            if let trackId {
                guard let entry = subtitleOptions.first(where: { $0.id == trackId }) else {
                    finish(op, error: "unknown subtitle track id \(trackId)")
                    return
                }
                item.select(entry.option, in: group)
            } else {
                item.select(nil, in: group)
            }
        } else {
            guard let group = audioGroup else {
                finish(op, error: "no selectable audio group is available")
                return
            }
            if let trackId, let entry = audioOptions.first(where: { $0.id == trackId }) {
                item.select(entry.option, in: group)
            }
            // `nil` for audio keeps the current/default audio selection.
        }
        sendTracks()
        finish(op, error: nil)
    }

    // MARK: - AVFoundation callbacks

    private func handleItemStatus(_ item: AVPlayerItem) {
        guard self.item === item else { return }
        switch item.status {
        case .readyToPlay:
            itemReady = true
            let duration = normalizedDuration(item.duration.seconds)
            var width: Int?
            var height: Int?
            let asset = item.asset
            let videoTracks = asset.tracks(withMediaType: .video)
            let audioTracks = asset.tracks(withMediaType: .audio)
            if let track = videoTracks.first {
                let transformed = track.naturalSize.applying(track.preferredTransform)
                let w = Int(abs(transformed.width).rounded())
                let h = Int(abs(transformed.height).rounded())
                if w > 0 && h > 0 {
                    width = w
                    height = h
                }
            }
            if width == nil {
                let size = item.presentationSize
                let w = Int(abs(size.width).rounded())
                let h = Int(abs(size.height).rounded())
                if w > 0 && h > 0 {
                    width = w
                    height = h
                }
            }
            loadSelectionGroups(for: item)
            let hasVideo = !videoTracks.isEmpty || width != nil
            let hasAudio = !audioTracks.isEmpty || audioGroup != nil
            // Only probe synchronous common metadata for local files so direct
            // HTTP/HLS streams never block the main thread during preparation.
            let metadata = currentURL?.isFileURL == true
                ? Self.embeddedMetadata(from: item.asset)
                : EmbeddedMetadata(title: nil, artist: nil, album: nil, artwork: nil)
            if let embeddedTitle = metadata.title, !embeddedTitle.isEmpty {
                currentTitle = embeddedTitle
            }
            artworkData = metadata.artwork
            sendPrepared(
                duration: duration,
                width: width,
                height: height,
                hasVideo: hasVideo,
                hasAudio: hasAudio,
                title: currentTitle,
                artist: metadata.artist,
                album: metadata.album
            )
            sendTracks()
            if wantsPlay {
                startPlayback()
                sendState("playing")
            } else {
                sendState("paused")
            }
        case .failed:
            itemReady = false
            let message = item.error?.localizedDescription ?? "AVPlayerItem failed to load"
            sendError(message)
        case .unknown:
            break
        @unknown default:
            break
        }
    }

    private func handleTimeControlStatus(_ status: AVPlayer.TimeControlStatus) {
        guard item != nil, currentGeneration > 0 else { return }
        let buffering = status == .waitingToPlayAtSpecifiedRate
        if buffering != lastBuffering {
            lastBuffering = buffering
            sendEvent([
                "generation": Int(currentGeneration),
                "type": "buffering",
                "buffering": buffering
            ])
        }
    }

    private func handleTimeUpdate(_ time: CMTime) {
        guard currentGeneration > 0, itemReady, let item else { return }
        let seconds = time.seconds
        guard seconds.isFinite else { return }
        let position = max(0.0, seconds)
        if let a = abLoopA, let b = abLoopB, b > a, position >= b {
            seekImmediate(to: a)
        }
        sendEvent([
            "generation": Int(currentGeneration),
            "type": "position",
            "position_secs": position,
            "duration_secs": normalizedDuration(item.duration.seconds)
        ])
    }

    private func handleCompleted() {
        wantsPlay = false
        sendEvent([
            "generation": Int(currentGeneration),
            "type": "completed"
        ])
    }

    private func handleFailure(_ message: String) {
        itemReady = false
        sendError(message)
    }

    private func startPlayback() {
        guard itemReady else { return }
        let rate = Float(currentSpeed > 0 ? currentSpeed : 1.0)
        player.playImmediately(atRate: rate)
    }

    private func seekImmediate(to seconds: Double) {
        let time = CMTime(seconds: max(0.0, seconds), preferredTimescale: 600)
        player.seek(to: time, toleranceBefore: .zero, toleranceAfter: .zero) { _ in }
    }

    private func loadSelectionGroups(for item: AVPlayerItem) {
        let asset = item.asset
        audioGroup = asset.mediaSelectionGroup(forMediaCharacteristic: .audible)
        legibleGroup = asset.mediaSelectionGroup(forMediaCharacteristic: .legible)
        audioOptions = (audioGroup?.options ?? []).enumerated().map { offset, option in
            (Int64(offset + 1), option)
        }
        subtitleOptions = (legibleGroup?.options ?? []).enumerated().map { offset, option in
            (Int64(offset + 1), option)
        }
    }

    // MARK: - Event emission

    private func detachItemObservers() {
        statusObservation?.invalidate()
        statusObservation = nil
        if let endObserver {
            NotificationCenter.default.removeObserver(endObserver)
            self.endObserver = nil
        }
        if let failureObserver {
            NotificationCenter.default.removeObserver(failureObserver)
            self.failureObserver = nil
        }
    }

    private func normalizedDuration(_ seconds: Double) -> Double {
        seconds.isFinite && seconds > 0 ? seconds : 0
    }

    private func selectedOption(
        in group: AVMediaSelectionGroup?,
        item: AVPlayerItem
    ) -> AVMediaSelectionOption? {
        guard let group else { return nil }
        return item.currentMediaSelection.selectedMediaOption(in: group)
    }

    private func trackPayload(
        id: Int64,
        type: String,
        option: AVMediaSelectionOption,
        selected: Bool
    ) -> [String: Any] {
        var payload: [String: Any] = [
            "id": Int(id),
            "track_type": type,
            "title": option.displayName,
            "codec": NSNull(),
            "selected": selected,
            "external": false,
            "external_filename": NSNull(),
            "default": false
        ]
        if let locale = option.locale {
            payload["lang"] = locale.identifier
        } else {
            payload["lang"] = NSNull()
        }
        return payload
    }

    private func sendTracks() {
        guard currentGeneration > 0, let item else { return }
        let selectedAudio = selectedOption(in: audioGroup, item: item)
        let selectedSubtitle = selectedOption(in: legibleGroup, item: item)
        let audioPayload: [[String: Any]] = audioOptions.map { entry in
            let selected = selectedAudio.map { $0.isEqual(entry.option) } ?? false
            return trackPayload(
                id: entry.id,
                type: "audio",
                option: entry.option,
                selected: selected
            )
        }
        let subtitlePayload: [[String: Any]] = subtitleOptions.map { entry in
            let selected = selectedSubtitle.map { $0.isEqual(entry.option) } ?? false
            return trackPayload(
                id: entry.id,
                type: "subtitle",
                option: entry.option,
                selected: selected
            )
        }
        sendEvent([
            "generation": Int(currentGeneration),
            "type": "tracks",
            "audio": audioPayload,
            "subtitle": subtitlePayload
        ])
    }

    private func sendPrepared(
        duration: Double,
        width: Int?,
        height: Int?,
        hasVideo: Bool,
        hasAudio: Bool,
        title: String,
        artist: String?,
        album: String?
    ) {
        var payload: [String: Any] = [
            "generation": Int(currentGeneration),
            "type": "prepared",
            "duration_secs": duration,
            "has_video": hasVideo,
            "has_audio": hasAudio
        ]
        if let width { payload["width"] = width }
        if let height { payload["height"] = height }
        if !title.isEmpty { payload["title"] = title }
        if let artist, !artist.isEmpty { payload["artist"] = artist }
        if let album, !album.isEmpty { payload["album"] = album }
        sendEvent(payload)
    }

    private struct EmbeddedMetadata {
        let title: String?
        let artist: String?
        let album: String?
        let artwork: Data?
    }

    /// Best-effort embedded tag/artwork read from AVFoundation common metadata.
    /// Never fails playback: missing or malformed tags simply stay nil.
    private static func embeddedMetadata(from asset: AVAsset) -> EmbeddedMetadata {
        var title: String?
        var artist: String?
        var album: String?
        var artwork: Data?
        for item in asset.commonMetadata {
            guard let key = item.commonKey else { continue }
            if key == .commonKeyTitle {
                title = cleanMetadataText(item.stringValue)
            } else if key == .commonKeyArtist {
                artist = cleanMetadataText(item.stringValue)
            } else if key == .commonKeyAlbumName {
                album = cleanMetadataText(item.stringValue)
            } else if key == .commonKeyArtwork {
                if let data = item.dataValue,
                   !data.isEmpty,
                   data.count <= 16 * 1024 * 1024 {
                    artwork = data
                }
            }
        }
        return EmbeddedMetadata(title: title, artist: artist, album: album, artwork: artwork)
    }

    private static func cleanMetadataText(_ value: String?) -> String? {
        let trimmed = value?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        return trimmed.isEmpty ? nil : trimmed
    }

    private func sendState(_ state: String) {
        guard currentGeneration > 0 else { return }
        sendEvent([
            "generation": Int(currentGeneration),
            "type": "state",
            "state": state
        ])
    }

    private func sendError(_ message: String) {
        guard currentGeneration > 0 else { return }
        sendEvent([
            "generation": Int(currentGeneration),
            "type": "error",
            "message": message
        ])
    }

    private func sendWarning(_ message: String) {
        guard currentGeneration > 0 else { return }
        sendEvent([
            "generation": Int(currentGeneration),
            "type": "warning",
            "message": message
        ])
    }

    private func finish(_ op: BridgeOp, error: String?) {
        var payload: [String: Any] = [
            "generation": Int(op.generation),
            "seq": Int(op.seq),
            "type": "command_result",
            "ok": error == nil
        ]
        if let error {
            payload["error"] = error
        }
        sendEvent(payload)
    }

    private func sendEvent(_ payload: [String: Any]) {
        guard JSONSerialization.isValidJSONObject(payload),
              let data = try? JSONSerialization.data(withJSONObject: payload, options: []),
              let json = String(data: data, encoding: .utf8) else {
            return
        }
        onHostEvent?(json)
    }
}
