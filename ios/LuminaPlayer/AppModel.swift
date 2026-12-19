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

enum AppearanceSettingsKey {
    static let themeMode = "lumina.themeMode"
    static let accentColor = "lumina.accentColor"
    static let language = "lumina.language"
    static let subtitleStyle = "lumina.subtitleStyle"
    static let subtitleOverlayVisible = "lumina.subtitleOverlayVisible"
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

    // In-app appearance/locale/subtitle state (P2). Persisted in UserDefaults
    // and mirrored into the bridge config through set_appearance /
    // set_subtitle_style actions when available.
    var themeMode: AppThemeMode = .system
    var accentPalette: AccentPalette = .sky
    var appLocale: AppLocale = .en
    var subtitleStyle: SubtitleStyle = .default
    var subtitleCandidates: [ExternalSubtitleCandidate] = []
    var isSubtitlePickerPresented = false
    var subtitleOverlayVisible = true

    let host = AVPlayerHost()
    private let bridge: any BridgeClient
    private let bridgeInitError: String?
    private var timer: Timer?
    private var isBridgeReady = false
    private var lastSubtitleMediaKey: String?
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

        let storedTheme = defaults.string(forKey: AppearanceSettingsKey.themeMode) ?? "system"
        self.themeMode = AppThemeMode(rawValue: storedTheme) ?? .system
        let storedAccent = defaults.string(forKey: AppearanceSettingsKey.accentColor) ?? "sky"
        self.accentPalette = AccentPalette(rawValue: storedAccent) ?? .sky
        let storedLocale = defaults.string(forKey: AppearanceSettingsKey.language) ?? "en"
        self.appLocale = AppLocale(rawValue: storedLocale) ?? .en
        if let data = defaults.data(forKey: AppearanceSettingsKey.subtitleStyle),
           let decoded = try? JSONDecoder().decode(SubtitleStyle.self, from: data) {
            self.subtitleStyle = decoded.clamped()
        }
        self.subtitleOverlayVisible = defaults.object(forKey: AppearanceSettingsKey.subtitleOverlayVisible) as? Bool ?? true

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
            let initial = try bridge.snapshot()
            snapshot = initial
            applySnapshotPreferences(initial)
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
            applySnapshotPreferences(latest)
            if let lastError = latest.lastError, !lastError.isEmpty {
                errorMessage = lastError
            }
        } catch {
            handleError(error, surface: false)
        }
    }

    @discardableResult
    private func send(_ action: BridgeAction, silent: Bool = false) -> BridgeEventsResponse? {
        guard isBridgeReady else { return nil }
        do {
            let response = try bridge.dispatch(action)
            if !silent {
                handleBridgeEvents(response.events)
            }
            drainOps()
            refreshSnapshot()
            return response
        } catch {
            if !silent {
                handleError(error)
            }
            return nil
        }
    }

    private func applySnapshotPreferences(_ latest: BridgeSnapshot) {
        if let appearance = latest.appearance {
            let locale = AppLocale(rawValue: appearance.language) ?? .en
            let theme = AppThemeMode(rawValue: appearance.themeMode) ?? .system
            let accent = AccentPalette(rawValue: appearance.accentColor) ?? .sky
            if locale != appLocale || theme != themeMode || accent != accentPalette {
                appLocale = locale
                themeMode = theme
                accentPalette = accent
                persistAppearance()
            }
        }
        if let style = latest.subtitleStyle {
            let clamped = style.clamped()
            if clamped != subtitleStyle {
                subtitleStyle = clamped
                persistSubtitleStyle()
            }
        }
        let mediaKey: String?
        if let source = latest.source {
            switch source {
            case .localPath(let path): mediaKey = path
            case .uri(let uri): mediaKey = uri
            case .fileDescriptor(let fd, _): mediaKey = "fd:\(fd)"
            }
        } else {
            mediaKey = nil
        }
        if mediaKey != lastSubtitleMediaKey {
            lastSubtitleMediaKey = mediaKey
            subtitleCandidates = latest.subtitleCandidates ?? []
        } else if let candidates = latest.subtitleCandidates {
            subtitleCandidates = candidates
        }
    }

    private func persistAppearance() {
        let defaults = UserDefaults.standard
        defaults.set(themeMode.rawValue, forKey: AppearanceSettingsKey.themeMode)
        defaults.set(accentPalette.rawValue, forKey: AppearanceSettingsKey.accentColor)
        defaults.set(appLocale.rawValue, forKey: AppearanceSettingsKey.language)
    }

    private func persistSubtitleStyle() {
        if let data = try? JSONEncoder().encode(subtitleStyle) {
            UserDefaults.standard.set(data, forKey: AppearanceSettingsKey.subtitleStyle)
        }
    }

    private func handleBridgeEvents(_ events: [BridgeEvent]) {
        for event in events {
            if event.event == "osd", (event.kind == "error" || event.kind == "warning"), let text = event.text {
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

    var supportsSubtitleStyle: Bool {
        capabilities?.supports(.subtitleStyle) ?? false
    }

    var supportsThemes: Bool {
        capabilities?.supports(.themes) ?? true
    }

    var supportsLocale: Bool {
        capabilities?.supports(.locale) ?? true
    }

    var supportsShortcuts: Bool {
        capabilities?.supports(.shortcuts) ?? true
    }

    var supportsNetworkPlayback: Bool {
        capabilities?.supports(.networkPlayback) ?? true
    }

    // MARK: - Localization helpers

    func t(_ key: String) -> String {
        L10n.string(key, locale: appLocale)
    }

    func tf(_ key: String, _ args: String...) -> String {
        L10n.format(key, locale: appLocale, args)
    }

    // MARK: - Theme / locale

    var accentTokens: AccentTokens {
        ThemeTokens.accent(accentPalette)
    }

    var accentColor: Color {
        Color(rgba: accentTokens.solid)
    }

    var preferredColorScheme: ColorScheme? {
        switch themeMode {
        case .system: return nil
        case .dark: return .dark
        case .light: return .light
        }
    }

    func surfaceTokens(for colorScheme: ColorScheme) -> SurfaceTokens {
        ThemeTokens.surface(themeMode, systemIsDark: colorScheme == .dark)
    }

    func updateLocale(_ locale: AppLocale) {
        guard appLocale != locale else { return }
        appLocale = locale
        persistAppearance()
        send(.setAppearance(language: locale.rawValue, themeMode: nil, accentColor: nil))
    }

    func updateThemeMode(_ mode: AppThemeMode) {
        guard themeMode != mode else { return }
        themeMode = mode
        persistAppearance()
        send(.setAppearance(language: nil, themeMode: mode.rawValue, accentColor: nil))
    }

    func updateAccent(_ accent: AccentPalette) {
        guard accentPalette != accent else { return }
        accentPalette = accent
        persistAppearance()
        send(.setAppearance(language: nil, themeMode: nil, accentColor: accent.rawValue))
    }

    // MARK: - Subtitle overlay actions

    var activeExternalSubtitlePath: String? {
        snapshot?.subtitleOverlay?.activePath
    }

    var currentSubtitleCue: ActiveSubtitleCue? {
        guard subtitleOverlayVisible else { return nil }
        return snapshot?.subtitleOverlay?.activeCue
    }

    func updateSubtitleStyle(_ style: SubtitleStyle) {
        let clamped = style.clamped()
        subtitleStyle = clamped
        persistSubtitleStyle()
        guard supportsSubtitleStyle else { return }
        send(.setSubtitleStyle(style: clamped))
    }

    func resetSubtitleStyle() {
        updateSubtitleStyle(.default)
    }

    func discoverSubtitles() {
        guard supportsExternalSubtitles else {
            subtitleCandidates = []
            errorMessage = t("PlayerSubtitleOverlayUnavailable")
            return
        }
        let mediaUri: String
        if let source = snapshot?.source {
            switch source {
            case .localPath(let path):
                mediaUri = path
            case .uri(let uri):
                mediaUri = uri
            case .fileDescriptor:
                mediaUri = ""
            }
        } else {
            mediaUri = ""
        }
        guard !mediaUri.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
            subtitleCandidates = []
            return
        }
        if let response = send(
            .discoverExternalSubtitles(
                mediaUri: mediaUri,
                extraSearchPaths: [],
                preferredLanguages: []
            ),
            silent: true
        ), let discovery = response.subtitleDiscovery {
            subtitleCandidates = discovery.candidates
        }
    }

    func selectExternalSubtitle(_ candidate: ExternalSubtitleCandidate?) {
        guard supportsExternalSubtitles else {
            errorMessage = t("PlayerSubtitleOverlayUnavailable")
            return
        }
        if let candidate {
            let scoped = registerScopedURL(URL(fileURLWithPath: candidate.uri))
            send(.selectExternalSubtitle(path: scoped.path))
        } else {
            send(.selectExternalSubtitle(path: nil))
        }
    }

    func toggleSubtitleOverlayVisibility() {
        subtitleOverlayVisible.toggle()
        UserDefaults.standard.set(
            subtitleOverlayVisible,
            forKey: AppearanceSettingsKey.subtitleOverlayVisible
        )
    }

    func cycleSubtitle() {
        if !subtitleCandidates.isEmpty || activeExternalSubtitlePath != nil {
            let candidates = subtitleCandidates
            guard !candidates.isEmpty else {
                selectExternalSubtitle(nil)
                return
            }
            if let active = activeExternalSubtitlePath,
               let index = candidates.firstIndex(where: { $0.uri == active }) {
                let next = index + 1
                if next < candidates.count {
                    selectExternalSubtitle(candidates[next])
                } else {
                    selectExternalSubtitle(nil)
                }
            } else {
                selectExternalSubtitle(candidates[0])
            }
            return
        }
        let ids = snapshot?.subtitleTracks.map(\.id) ?? []
        guard !ids.isEmpty else { return }
        let current = snapshot?.activeSubtitleTrack
        if let current, let index = ids.firstIndex(of: current) {
            selectSubtitleTrack(index + 1 < ids.count ? ids[index + 1] : nil)
        } else if current == nil {
            selectSubtitleTrack(ids[0])
        } else {
            selectSubtitleTrack(nil)
        }
    }

    func cycleAudioTrack() {
        let ids = snapshot?.audioTracks.map(\.id) ?? []
        guard !ids.isEmpty else { return }
        let current = snapshot?.activeAudioTrack
        if let current, let index = ids.firstIndex(of: current) {
            selectAudioTrack(ids[(index + 1) % ids.count])
        } else {
            selectAudioTrack(ids[0])
        }
    }

    func adjustVolume(by delta: Double) {
        let current = snapshot?.volume ?? defaultVolume
        updateDefaultVolume(current + delta)
    }

    func adjustSpeed(by delta: Double) {
        let current = snapshot?.speed ?? defaultSpeed
        updateDefaultSpeed(current + delta)
    }

    func dismissOverlays() {
        if isFullScreenPlayerPresented {
            isFullScreenPlayerPresented = false
        }
        if isSubtitlePickerPresented {
            isSubtitlePickerPresented = false
        }
    }

    func handleShortcut(_ action: ShortcutAction) {
        switch action {
        case .togglePlayPause:
            togglePlayPause()
        case .seekBackward10:
            seek(by: -10.0)
        case .seekForward10:
            seek(by: 10.0)
        case .seekBackward30:
            seek(by: -30.0)
        case .seekForward30:
            seek(by: 30.0)
        case .volumeUp:
            adjustVolume(by: 5.0)
        case .volumeDown:
            adjustVolume(by: -5.0)
        case .toggleMute:
            toggleMute()
        case .toggleFullscreen:
            guard snapshot?.source != nil else { return }
            isFullScreenPlayerPresented.toggle()
        case .exitFullscreenOrClose:
            dismissOverlays()
        case .speedDown:
            adjustSpeed(by: -0.25)
        case .speedUp:
            adjustSpeed(by: 0.25)
        case .speedReset:
            setPlaybackSpeed(1.0)
        case .cycleSubtitle:
            cycleSubtitle()
        case .cycleAudioTrack:
            cycleAudioTrack()
        case .nextItem:
            nextTrack()
        case .previousItem:
            previousTrack()
        case .toggleSubtitleVisibility:
            toggleSubtitleOverlayVisibility()
        case .openSettings:
            selectedSection = .settings
        case .navigateLibrary:
            selectedSection = .library
        case .navigatePlayer:
            selectedSection = .player
        case .navigateSettings:
            selectedSection = .settings
        }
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
        guard supportsExternalSubtitles else {
            errorMessage = t("PlayerSubtitleOverlayUnavailable")
            return
        }
        let scoped = registerScopedURL(url)
        // The bridge emits success or warning OSD events after validating the
        // file; never set an optimistic success notice here.
        send(.addExternalSubtitle(path: scoped.path))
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
