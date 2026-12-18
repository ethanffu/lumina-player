import Foundation
import LuminaCoreKit
import Observation
import SwiftUI

enum AppSection: String, CaseIterable, Identifiable, Hashable {
    case library
    case player
    case settings

    var id: String { rawValue }

    var title: String {
        switch self {
        case .library:
            return "Library"
        case .player:
            return "Now Playing"
        case .settings:
            return "Settings"
        }
    }

    var systemImage: String {
        switch self {
        case .library:
            return "music.note.list"
        case .player:
            return "play.circle"
        case .settings:
            return "gear"
        }
    }
}

enum PlaybackSettingsKey {
    static let volume = "lumina.defaultVolume"
    static let speed = "lumina.defaultSpeed"
    static let autoPlay = "lumina.autoPlay"
    static let repeatMode = "lumina.repeatMode"
}

@Observable
final class AppModel {
    var selectedSection: AppSection = .library
    var capabilities: BridgeCapabilities?
    var snapshot: BridgeSnapshot?
    var bridgeStatusText: String = "Bridge not initialized"
    var bridgeDetailText: String = ""
    var errorMessage: String?
    var noticeText: String?
    var isFullScreenPlayerPresented = false

    var defaultVolume: Double = 100.0
    var defaultSpeed: Double = 1.0
    var autoPlay: Bool = true
    var repeatMode: String = "off"

    let host = AVPlayerHost()
    private let bridge: any BridgeClient
    private let bridgeInitError: String?
    private var timer: Timer?
    private var isBridgeReady = false
    private var scopedURLs: [String: URL] = [:]

    init(bridge: any BridgeClient = CABridgeClient()) {
        self.bridge = bridge
        let initError = (bridge as? CABridgeClient)?.initializationError
        self.bridgeInitError = initError

        let loadedCapabilities = try? bridge.capabilities()
        self.capabilities = loadedCapabilities

        let defaults = UserDefaults.standard
        let storedVolume = defaults.object(forKey: PlaybackSettingsKey.volume) as? Double ?? 100.0
        let storedSpeed = defaults.object(forKey: PlaybackSettingsKey.speed) as? Double ?? 1.0
        let storedAutoPlay = defaults.object(forKey: PlaybackSettingsKey.autoPlay) as? Bool ?? true
        let storedRepeat = defaults.string(forKey: PlaybackSettingsKey.repeatMode) ?? "off"

        let clampedVolume = loadedCapabilities?.clampedVolume(storedVolume)
            ?? min(max(storedVolume, 0.0), 100.0)
        let clampedSpeed = loadedCapabilities?.clampedSpeed(storedSpeed)
            ?? min(max(storedSpeed, 0.25), 4.0)
        self.defaultVolume = clampedVolume
        self.defaultSpeed = clampedSpeed
        self.autoPlay = storedAutoPlay
        self.repeatMode = Self.normalizedRepeatMode(storedRepeat)

        self.host.autoPlay = storedAutoPlay
        self.host.onHostEvent = { [weak self] json in
            self?.handleHostEvent(json)
        }

        let version = bridge.bridgeVersion()
        if let initError {
            self.bridgeStatusText = "Bridge init failed"
            self.bridgeDetailText = "\(version): \(initError)"
        } else if loadedCapabilities != nil {
            self.bridgeStatusText = "Bridge \(version) linked"
            self.bridgeDetailText = "Rust static library linked via C ABI"
        } else {
            self.bridgeStatusText = "Bridge \(version) unavailable"
            self.bridgeDetailText = "Capabilities could not be loaded"
        }

        bootstrapBridge()
        startTimer()
    }

    deinit {
        timer?.invalidate()
        host.onHostEvent = nil
        host.cleanup()
    }

    // MARK: - Bridge lifecycle and polling

    private func bootstrapBridge() {
        guard bridgeInitError == nil else { return }
        do {
            snapshot = try bridge.snapshot()
            isBridgeReady = true
            send(.setVolume(volume: clampedVolume(defaultVolume)), silent: true)
            send(.setSpeed(speed: clampedSpeed(defaultSpeed)), silent: true)
            send(.setRepeatMode(mode: repeatMode), silent: true)
        } catch {
            isBridgeReady = false
            bridgeStatusText = "Bridge unavailable"
            bridgeDetailText = describe(error)
        }
    }

    private func startTimer() {
        let timer = Timer(timeInterval: 0.2, repeats: true) { [weak self] _ in
            self?.tick()
        }
        RunLoop.main.add(timer, forMode: .common)
        self.timer = timer
    }

    private func tick() {
        guard isBridgeReady else { return }
        drainOps()
        do {
            let response = try bridge.pollEvents()
            handleBridgeEvents(response.events)
        } catch {
            handleError(error, surface: false)
        }
        refreshSnapshot()
    }

    private func drainOps() {
        guard isBridgeReady else { return }
        do {
            let ops = try bridge.pollOps()
            for op in ops {
                host.execute(op)
            }
        } catch {
            handleError(error, surface: false)
        }
    }

    private func handleHostEvent(_ json: String) {
        guard isBridgeReady else { return }
        do {
            let response = try bridge.onHostEvent(json)
            handleBridgeEvents(response.events)
        } catch {
            handleError(error, surface: false)
        }
        refreshSnapshot()
    }

    private func refreshSnapshot() {
        guard isBridgeReady else { return }
        do {
            let latest = try bridge.snapshot()
            snapshot = latest
            if let lastError = latest.lastError, !lastError.isEmpty {
                errorMessage = lastError
            }
        } catch {
            handleError(error, surface: false)
        }
    }

    private func send(_ action: BridgeAction, silent: Bool = false) {
        guard isBridgeReady else { return }
        do {
            let response = try bridge.dispatch(action)
            if !silent {
                handleBridgeEvents(response.events)
            }
            drainOps()
            refreshSnapshot()
        } catch {
            if !silent {
                handleError(error)
            }
        }
    }

    private func handleBridgeEvents(_ events: [BridgeEvent]) {
        for event in events {
            if event.event == "osd", event.kind == "error", let text = event.text {
                errorMessage = text
            } else if let text = event.text, !text.isEmpty {
                noticeText = text
            }
        }
    }

    private func handleError(_ error: Error, surface: Bool = true) {
        if surface {
            errorMessage = describe(error)
        }
    }

    private func describe(_ error: Error) -> String {
        if let localized = error as? LocalizedError,
           let description = localized.errorDescription {
            return description
        }
        return "\(error)"
    }

    // MARK: - Capability helpers

    func clampedVolume(_ value: Double) -> Double {
        capabilities?.clampedVolume(value) ?? min(max(value, 0.0), 100.0)
    }

    func clampedSpeed(_ value: Double) -> Double {
        capabilities?.clampedSpeed(value) ?? min(max(value, 0.25), 4.0)
    }

    var maxVolume: Double {
        capabilities?.genericCapabilities?.volumeMax
            ?? Double(capabilities?.volumeMaxPercent ?? 100)
    }

    var effectiveSpeedRange: SpeedRange {
        capabilities?.effectiveSpeedRange ?? SpeedRange(min: 0.25, max: 4.0)
    }

    var supportsAudioTrackSelection: Bool {
        capabilities?.supportsAudioTrackSelection ?? false
    }

    var supportsSubtitleTrackSelection: Bool {
        capabilities?.supportsSubtitleTrackSelection ?? false
    }

    var supportsExternalSubtitles: Bool {
        capabilities?.supports(.externalSubtitles) ?? false
    }

    var supportsNetworkPlayback: Bool {
        capabilities?.supports(.networkPlayback) ?? true
    }

    func select(_ section: AppSection) {
        selectedSection = section
    }

    // MARK: - Playback controls

    func togglePlayPause() {
        send(.togglePause)
    }

    func play() {
        send(.play)
    }

    func pause() {
        send(.pause)
    }

    func stopPlayback() {
        send(.stop)
    }

    func seek(to seconds: Double) {
        guard seconds.isFinite else { return }
        send(.seekAbsolute(seconds: max(0.0, seconds)))
    }

    func seek(by deltaSeconds: Double) {
        guard deltaSeconds.isFinite else { return }
        send(.seekRelative(deltaSecs: deltaSeconds))
    }

    func setVolume(_ value: Double) {
        updateDefaultVolume(value)
    }

    func toggleMute() {
        send(.setMuted(muted: !(snapshot?.muted ?? false)))
    }

    func setPlaybackSpeed(_ value: Double) {
        updateDefaultSpeed(value)
    }

    func selectAudioTrack(_ id: Int64?) {
        guard supportsAudioTrackSelection else { return }
        send(.setAudioTrack(trackId: id))
    }

    func selectSubtitleTrack(_ id: Int64?) {
        guard supportsSubtitleTrackSelection else { return }
        send(.setSubtitleTrack(trackId: id))
    }

    // MARK: - Settings persistence

    func updateDefaultVolume(_ value: Double) {
        let clamped = clampedVolume(value)
        defaultVolume = clamped
        UserDefaults.standard.set(clamped, forKey: PlaybackSettingsKey.volume)
        send(.setVolume(volume: clamped), silent: true)
    }

    func updateDefaultSpeed(_ value: Double) {
        let clamped = clampedSpeed(value)
        defaultSpeed = clamped
        UserDefaults.standard.set(clamped, forKey: PlaybackSettingsKey.speed)
        send(.setSpeed(speed: clamped), silent: true)
    }

    func updateAutoPlay(_ enabled: Bool) {
        autoPlay = enabled
        host.autoPlay = enabled
        UserDefaults.standard.set(enabled, forKey: PlaybackSettingsKey.autoPlay)
    }

    func updateRepeatMode(_ mode: String) {
        let normalized = Self.normalizedRepeatMode(mode)
        repeatMode = normalized
        UserDefaults.standard.set(normalized, forKey: PlaybackSettingsKey.repeatMode)
        send(.setRepeatMode(mode: normalized), silent: true)
    }

    private static func normalizedRepeatMode(_ mode: String) -> String {
        switch mode {
        case "off", "repeat_one", "repeat_all", "shuffle":
            return mode
        default:
            return "off"
        }
    }

    // MARK: - Media import and queue

    func importFiles(_ urls: [URL], enqueue: Bool) {
        let sources = urls.compactMap { url -> MediaSource? in
            let scoped = registerScopedURL(url)
            let path = scoped.path
            guard !path.isEmpty else { return nil }
            return .localPath(path)
        }
        guard !sources.isEmpty else {
            errorMessage = "No files were selected."
            return
        }
        errorMessage = nil
        if enqueue {
            send(.enqueueSources(sources))
            noticeText = "Added \(sources.count) item(s) to the queue"
        } else {
            send(.clearPlaylist, silent: true)
            send(.enqueueSources(sources))
            selectedSection = .player
        }
    }

    func importSubtitleFile(_ url: URL) {
        guard supportsExternalSubtitles else { return }
        let scoped = registerScopedURL(url)
        send(.addExternalSubtitle(path: scoped.path))
        noticeText = "Subtitle requested: \(scoped.lastPathComponent)"
    }

    /// Validate and open/enqueue a direct http(s) URL. Returns true on success.
    func openURLText(_ text: String, enqueue: Bool) -> Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorMessage = "Enter a URL to open."
            return false
        }
        guard let parsed = URL(string: trimmed),
              let scheme = parsed.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = parsed.host,
              !host.isEmpty else {
            errorMessage = "Enter a valid http(s) URL (for example https://example.com/stream.m3u8)."
            return false
        }
        guard supportsNetworkPlayback else {
            errorMessage = "Network playback is not supported on this build."
            return false
        }
        errorMessage = nil
        let source = MediaSource.uri(parsed.absoluteString)
        if enqueue {
            send(.enqueueSources([source]))
            noticeText = "Added URL to the queue"
        } else {
            send(.clearPlaylist, silent: true)
            send(.enqueueSources([source]))
            selectedSection = .player
        }
        return true
    }

    func playPlaylistIndex(_ index: Int) {
        send(.playPlaylistIndex(index: index))
        selectedSection = .player
    }

    func removePlaylistItem(at index: Int) {
        send(.removePlaylistItem(index: index))
    }

    func clearPlaylist() {
        send(.clearPlaylist, silent: true)
        noticeText = "Queue cleared"
    }

    func nextTrack() {
        send(.nextTrack)
    }

    func previousTrack() {
        send(.previousTrack)
    }

    func dismissError() {
        errorMessage = nil
    }

    private func registerScopedURL(_ url: URL) -> URL {
        let standardized = url.standardizedFileURL
        if scopedURLs[standardized.path] != nil {
            return standardized
        }
        if standardized.startAccessingSecurityScopedResource() {
            scopedURLs[standardized.path] = standardized
            let resolved = standardized.resolvingSymlinksInPath()
            scopedURLs[resolved.path] = standardized
        }
        return standardized
    }
}
