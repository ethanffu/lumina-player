import AVFoundation
import Foundation
import LuminaCoreKit
import Observation
import SwiftUI

enum AppSection: String, CaseIterable, Identifiable, Hashable {
    case library
    case queue
    case history
    case playlists
    case favorites
    case search
    case player
    case settings

    var id: String { rawValue }

    var systemImage: String {
        switch self {
        case .library:
            return "books.vertical"
        case .queue:
            return "music.note.list"
        case .history:
            return "clock.arrow.circlepath"
        case .playlists:
            return "list.bullet.rectangle"
        case .favorites:
            return "heart"
        case .search:
            return "magnifyingglass"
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

enum LibrarySettingsKey {
    static let folderBookmarks = "lumina.libraryFolderBookmarks"
    static let gridView = "lumina.libraryGridView"

    // Persisted per-folder security-scoped bookmarks and the library view mode.
}

private enum BridgeStatusState {
    case notInitialized
    case initFailed(version: String, detail: String)
    case linked(version: String)
    case capabilitiesUnavailable(version: String)
    case runtimeUnavailable(detail: String)
}

@Observable
final class AppModel {
    var selectedSection: AppSection = .library
    var capabilities: BridgeCapabilities?
    var snapshot: BridgeSnapshot?
    var errorMessage: String?
    var noticeText: String?
    var isFullScreenPlayerPresented = false
    var isSubtitleStyleSheetPresented = false
    var isURLSheetPresented = false
    private var bridgeStatusState: BridgeStatusState = .notInitialized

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
    private var subtitleSearchFolders: [URL] = []

    // P2 library/history/playlists/favorites/search state.
    var libraryFolders: [LibraryFolder] = []
    var mediaLibraryItems: [LibraryMediaItem] = []
    var mediaLibraryTotal = 0
    var mediaLibraryTags: [String] = []
    var mediaLibraryLoading = false
    var mediaLibraryScanning = false
    var libraryScanMessage: String?
    var libraryScanError: String?
    var libraryScanProgress = 0.0
    var libraryScanCompletedFolders = 0
    var libraryScanTotalFolders = 0
    var libraryQuery = ""
    var librarySort: LibrarySortOption = .titleAsc
    var libraryWatchedFilter: LibraryWatchedFilter = .all
    var libraryMediaFilter: LibraryMediaFilter = .all
    var libraryTagFilter: String?
    var libraryGridView = true
    var historyEntries: [HistoryEntry] = []
    var historyQuery = ""
    var favorites: [FavoriteEntry] = []
    var favoriteQuery = ""
    private var favoriteMembership = FavoriteMembership()
    var savedPlaylists: [SavedPlaylist] = []
    var selectedPlaylistID: Int64?
    var selectedPlaylistItems: [SavedPlaylistItem] = []
    var smartPlaylistItems: [SmartPlaylistKind: [LibraryMediaItem]] = [:]
    var customSmartPlaylists: [CustomSmartPlaylist] = []
    var customSmartPlaylistItems: [Int64: [LibraryMediaItem]] = [:]
    var searchQuery = ""
    var searchResult: GlobalSearchResult?
    var recentInProgress: [HistoryEntry] = []
    private var libraryScopedURLs: [String: URL] = [:]
    private var startedLibraryScopedURLs: [String: URL] = [:]

    let host = AVPlayerHost()
    private let bridge: any BridgeClient
    private let bridgeInitError: String?
    private var timer: Timer?
    private var isBridgeReady = false
    private var libraryScanTask: Task<Void, Never>?
    private var libraryScanGeneration = 0
    private var metadataProbeTask: Task<Void, Never>?
    private var metadataProbeGeneration = 0
    private var lastSubtitleMediaKey: String?
    private var scopedURLs: [String: URL] = [:]
    private var startedScopedURLs: [String: URL] = [:]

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

        self.libraryGridView = defaults.object(forKey: LibrarySettingsKey.gridView) as? Bool ?? true
        self.host.autoPlay = storedAutoPlay
        self.host.onHostEvent = { [weak self] json in
            self?.handleHostEvent(json)
        }

        let version = bridge.bridgeVersion()
        if let initError {
            self.bridgeStatusState = .initFailed(version: version, detail: initError)
        } else if loadedCapabilities != nil {
            self.bridgeStatusState = .linked(version: version)
        } else {
            self.bridgeStatusState = .capabilitiesUnavailable(version: version)
        }

        bootstrapBridge()
        startTimer()
    }

    deinit {
        timer?.invalidate()
        libraryScanTask?.cancel()
        metadataProbeTask?.cancel()
        host.onHostEvent = nil
        host.cleanup()
        stopAllScopedAccess()
        stopAllLibraryScopes()
    }

    var bridgeStatusText: String {
        switch bridgeStatusState {
        case .notInitialized:
            return t("IOSBridgeNotInitialized")
        case .initFailed:
            return t("IOSBridgeInitFailed")
        case .linked(let version):
            return tf("IOSBridgeLinked", version)
        case .capabilitiesUnavailable(let version):
            return tf("IOSBridgeUnavailableVersion", version)
        case .runtimeUnavailable:
            return t("IOSBridgeUnavailable")
        }
    }

    var bridgeDetailText: String {
        switch bridgeStatusState {
        case .notInitialized:
            return ""
        case .initFailed(let version, let detail):
            return tf("IOSBridgeVersionError", version, detail)
        case .linked:
            return t("IOSBridgeLinkedDetail")
        case .capabilitiesUnavailable:
            return t("IOSBridgeCapabilitiesFailed")
        case .runtimeUnavailable(let detail):
            return detail
        }
    }

    var subtitleSearchFolderNames: [String] {
        subtitleSearchFolders.map { $0.lastPathComponent }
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
            restoreLibraryFolderBookmarks()
            refreshLibraryFolders()
            refreshLibrary()
            refreshHistory()
            refreshSavedPlaylists()
            refreshCustomSmartPlaylists()
            refreshFavorites()
        } catch {
            isBridgeReady = false
            bridgeStatusState = .runtimeUnavailable(detail: describe(error))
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
        libraryFolders = latest.libraryFolders
        recentInProgress = latest.recentInProgress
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

    private func localizedBridgeText(_ event: BridgeEvent) -> String? {
        if let key = event.i18nKey, !key.isEmpty {
            let rawArgs = event.i18nArgs ?? []
            let args = rawArgs.map { arg -> String in
                if arg.hasPrefix("@") {
                    let nestedKey = String(arg.dropFirst())
                    return modelLocalized(nestedKey)
                }
                return arg
            }
            return L10n.format(key, locale: appLocale, args)
        }
        return event.text
    }

    private func handleBridgeEvents(_ events: [BridgeEvent]) {
        var refreshLibraryData = false
        var refreshHistoryData = false
        var refreshPlaylistData = false
        var refreshFavoriteData = false
        for event in events {
            if event.event == "osd" {
                let localized = localizedBridgeText(event)
                if event.kind == "error" || event.kind == "warning" {
                    if let localized, !localized.isEmpty { errorMessage = localized }
                } else if let localized, !localized.isEmpty {
                    noticeText = localized
                }
                continue
            }
            if event.event == "notice", let text = event.text, !text.isEmpty {
                noticeText = text
                continue
            }
            switch event.event {
            case "library_changed":
                refreshLibraryData = true
            case "history_changed":
                refreshHistoryData = true
            case "saved_playlists_changed":
                refreshPlaylistData = true
            case "favorites_changed":
                refreshFavoriteData = true
            default:
                break
            }
        }
        if refreshLibraryData {
            refreshLibraryFolders()
            refreshLibrary()
            refreshCustomSmartPlaylists()
        }
        if refreshHistoryData { refreshHistory() }
        if refreshPlaylistData {
            refreshSavedPlaylists()
            refreshCustomSmartPlaylists()
        }
        if refreshFavoriteData { refreshFavorites() }
    }

    private func modelLocalized(_ key: String) -> String {
        L10n.string(key, locale: appLocale)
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

    var supportsMediaLibrary: Bool {
        capabilities?.supportsMediaLibrary ?? false
    }

    var supportsLibraryScan: Bool {
        capabilities?.supportsLibraryScan ?? false
    }

    var supportsLibraryResume: Bool {
        capabilities?.supportsLibraryResume ?? false
    }

    var supportsHistory: Bool {
        capabilities?.supportsHistory ?? false
    }

    var supportsPlaylists: Bool {
        capabilities?.supportsPlaylists ?? false
    }

    var supportsFavorites: Bool {
        capabilities?.supportsFavorites ?? false
    }

    var supportsSearch: Bool {
        capabilities?.supportsSearch ?? false
    }

    var isCurrentFavorite: Bool {
        snapshot?.isFavorite ?? false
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
        // Pass only actively retained security-scoped folder paths as extra
        // search scopes; a document-picker file scope normally does not cover
        // sibling sidecars.
        let extraSearchPaths = subtitleSearchFolders.map(\.path)
        if let response = send(
            .discoverExternalSubtitles(
                mediaUri: mediaUri,
                extraSearchPaths: extraSearchPaths,
                preferredLanguages: []
            ),
            silent: true
        ), let discovery = response.subtitleDiscovery {
            subtitleCandidates = discovery.candidates
            if discovery.directoryAccessDenied {
                errorMessage = t("IOSSubtitleFolderAccessDenied")
            }
        }
    }

    /// Acquire and retain a security-scoped folder chosen explicitly by the
    /// user so sidecar discovery can enumerate it and candidates resolve under
    /// the active scope.
    func addSubtitleSearchFolder(_ url: URL) {
        let scoped = acquireScopedAccess(url)
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: scoped.path, isDirectory: &isDirectory),
              isDirectory.boolValue else {
            releaseScopedAccess(scoped)
            errorMessage = t("IOSSubtitleFolderInvalid")
            return
        }
        guard (try? FileManager.default.contentsOfDirectory(atPath: scoped.path)) != nil else {
            releaseScopedAccess(scoped)
            errorMessage = t("IOSSubtitleFolderAccessDenied")
            return
        }
        if !subtitleSearchFolders.contains(where: { $0.path == scoped.path }) {
            subtitleSearchFolders.append(scoped)
        }
        errorMessage = nil
        discoverSubtitles()
    }

    @discardableResult
    func selectExternalSubtitle(_ candidate: ExternalSubtitleCandidate?) -> Bool {
        guard supportsExternalSubtitles else {
            errorMessage = t("PlayerSubtitleOverlayUnavailable")
            return false
        }
        if let candidate {
            guard let scoped = resolveScopedSubtitleURL(for: candidate.uri) else {
                errorMessage = t("IOSSubtitleNeedsFolderAccess")
                return false
            }
            send(.selectExternalSubtitle(path: scoped.path))
            return true
        } else {
            send(.selectExternalSubtitle(path: nil))
            return true
        }
    }

    private func resolveScopedSubtitleURL(for path: String) -> URL? {
        let candidate = URL(fileURLWithPath: path).standardizedFileURL
        if let existing = scopedURLs[candidate.path] {
            return existing
        }
        let resolvedCandidate = candidate.resolvingSymlinksInPath()
        if let existing = scopedURLs[resolvedCandidate.path] {
            return existing
        }
        // Candidates discovered under a retained folder scope are resolved
        // relative to that folder URL so the active security scope stays with
        // them; never call startAccessingSecurityScopedResource on a synthetic
        // non-picker URL.
        for folder in subtitleSearchFolders {
            let standardizedFolder = folder.standardizedFileURL
            let resolvedFolder = standardizedFolder.resolvingSymlinksInPath()
            for (candidatePath, folderPath, baseURL) in [
                (candidate.path, standardizedFolder.path, standardizedFolder),
                (resolvedCandidate.path, resolvedFolder.path, standardizedFolder),
            ] {
                let prefix = folderPath.hasSuffix("/") ? folderPath : folderPath + "/"
                if candidatePath.hasPrefix(prefix) {
                    let relative = String(candidatePath.dropFirst(prefix.count))
                    let components = relative.split(separator: "/").map(String.init)
                    var url = baseURL
                    for component in components {
                        url.appendPathComponent(component)
                    }
                    return url
                }
            }
        }
        // Candidates whose parent directory was already enumerated by Rust
        // (for example media copied into the app container/tmp) are directly
        // readable by this process even without an explicit folder scope.
        if FileManager.default.isReadableFile(atPath: candidate.path) {
            return candidate
        }
        return nil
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
                _ = selectExternalSubtitle(nil)
                return
            }
            if let active = activeExternalSubtitlePath,
               let index = candidates.firstIndex(where: { $0.uri == active }) {
                let next = index + 1
                if next < candidates.count {
                    _ = selectExternalSubtitle(candidates[next])
                } else {
                    _ = selectExternalSubtitle(nil)
                }
            } else {
                _ = selectExternalSubtitle(candidates[0])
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
        if isSubtitleStyleSheetPresented {
            isSubtitleStyleSheetPresented = false
        }
        if isURLSheetPresented {
            isURLSheetPresented = false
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

    // MARK: - P2 library

    func refreshLibraryFolders() {
        guard isBridgeReady else { return }
        if let response = send(.listLibraryFolders, silent: true), let folders = response.libraryFolders {
            libraryFolders = folders
        }
    }

    func refreshLibrary() {
        guard isBridgeReady, supportsMediaLibrary else { return }
        mediaLibraryLoading = true
        defer { mediaLibraryLoading = false }
        let requestedTag = libraryTagFilter
        let action = BridgeAction.queryLibrary(
            kind: libraryMediaFilter.wireValue,
            query: libraryQuery,
            sortBy: librarySort.rawValue,
            watched: libraryWatchedFilter.rawValue,
            tag: requestedTag,
            offset: 0,
            limit: 100
        )
        if let response = send(action, silent: true), let page = response.libraryPage {
            if requestedTag != nil, LibraryTagFilter.reconciled(current: requestedTag, tags: page.tags) == nil {
                libraryTagFilter = nil
                refreshLibrary()
                return
            }
            if let reconciled = LibraryTagFilter.reconciled(current: requestedTag, tags: page.tags) {
                libraryTagFilter = reconciled
            }
            mediaLibraryItems = page.items
            mediaLibraryTotal = page.total
            mediaLibraryTags = page.tags
        }
    }

    func loadMoreLibrary() {
        guard isBridgeReady, supportsMediaLibrary, mediaLibraryItems.count < mediaLibraryTotal else { return }
        let requestedTag = libraryTagFilter
        let action = BridgeAction.queryLibrary(
            kind: libraryMediaFilter.wireValue,
            query: libraryQuery,
            sortBy: librarySort.rawValue,
            watched: libraryWatchedFilter.rawValue,
            tag: requestedTag,
            offset: mediaLibraryItems.count,
            limit: 100
        )
        if let response = send(action, silent: true), let page = response.libraryPage {
            if requestedTag != nil, LibraryTagFilter.reconciled(current: requestedTag, tags: page.tags) == nil {
                libraryTagFilter = nil
                refreshLibrary()
                return
            }
            let existing = Set(mediaLibraryItems.map(\.id))
            mediaLibraryItems.append(contentsOf: page.items.filter { !existing.contains($0.id) })
            mediaLibraryTotal = page.total
            mediaLibraryTags = page.tags
        }
    }

    func setLibraryGridView(_ grid: Bool) {
        libraryGridView = grid
        UserDefaults.standard.set(grid, forKey: LibrarySettingsKey.gridView)
    }

    /// Acquire and persist a security-scoped folder bookmark, register the
    /// folder with the Rust library, and trigger a recursive core scan.
    func addLibraryFolder(_ url: URL) {
        guard supportsLibraryScan else {
            errorMessage = t("IOSLibraryUnsupported")
            return
        }
        let scoped = acquireLibraryScope(url)
        var isDirectory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: scoped.path, isDirectory: &isDirectory),
              isDirectory.boolValue else {
            releaseLibraryScope(scoped)
            errorMessage = t("IOSLibraryFolderInvalid")
            return
        }
        guard (try? FileManager.default.contentsOfDirectory(atPath: scoped.path)) != nil else {
            releaseLibraryScope(scoped)
            errorMessage = t("IOSLibraryFolderAccessDenied")
            return
        }
        persistLibraryBookmark(for: scoped)
        errorMessage = nil
        let response = send(.addLibraryFolder(path: scoped.path), silent: true)
        handleBridgeEvents(response?.events ?? [])
        if let folders = response?.libraryFolders {
            libraryFolders = folders
        }
        scanLibrary(folderId: nil)
    }

    func removeLibraryFolder(_ folder: LibraryFolder) {
        let response = send(.removeLibraryFolder(id: folder.id), silent: true)
        handleBridgeEvents(response?.events ?? [])
        if let folders = response?.libraryFolders {
            libraryFolders = folders
        }
        removeLibraryBookmark(forPath: folder.path)
        refreshLibrary()
    }

    /// Run library scans in a background task with per-folder progress,
    /// cancellation and localized error state; the C ABI also scans outside
    /// its bridge mutex so main-thread snapshot/poll calls stay responsive.
    func scanLibrary(folderId: Int64? = nil, refreshMetadata: Bool = false) {
        guard supportsLibraryScan else {
            errorMessage = t("IOSLibraryUnsupported")
            return
        }
        libraryScanTask?.cancel()
        metadataProbeTask?.cancel()
        metadataProbeGeneration += 1
        libraryScanGeneration += 1
        let generation = libraryScanGeneration
        let targets = libraryFolders.filter { folderId == nil || $0.id == folderId }
        guard !targets.isEmpty else {
            // Preserve the localized bridge OSD for the no-folder error path.
            libraryScanError = nil
            mediaLibraryScanning = true
            libraryScanMessage = t("Scanning")
            let response = send(.scanLibrary(folderId: folderId, refreshMetadata: refreshMetadata), silent: true)
            handleBridgeEvents(response?.events ?? [])
            if let folders = response?.libraryFolders {
                libraryFolders = folders
            }
            mediaLibraryScanning = false
            libraryScanMessage = nil
            refreshLibrary()
            return
        }
        mediaLibraryScanning = true
        libraryScanError = nil
        libraryScanProgress = 0
        libraryScanCompletedFolders = 0
        libraryScanTotalFolders = targets.count
        libraryScanMessage = tf("IOSLibraryScanProgress", "0", "\(targets.count)")
        let bridge = self.bridge
        libraryScanTask = Task.detached(priority: .userInitiated) { [weak self] in
            for folder in targets {
                if Task.isCancelled { return }
                let result = await Self.dispatchInBackground(
                    bridge,
                    action: .scanLibrary(folderId: folder.id, refreshMetadata: refreshMetadata)
                )
                if Task.isCancelled { return }
                await MainActor.run {
                    guard let self, self.libraryScanGeneration == generation else { return }
                    switch result {
                    case .success(let response):
                        self.handleBridgeEvents(response.events)
                        if let folders = response.libraryFolders {
                            self.libraryFolders = folders
                        }
                        if self.eventsContainFailure(response.events) {
                            self.libraryScanError = self.errorMessage ?? self.t("ScanFailed")
                        }
                    case .failure(let failure):
                        self.libraryScanError = self.tf("FolderScanFailed", failure.message)
                    }
                    self.libraryScanCompletedFolders += 1
                    self.libraryScanProgress = Double(self.libraryScanCompletedFolders)
                        / Double(max(self.libraryScanTotalFolders, 1))
                    self.libraryScanMessage = self.tf(
                        "IOSLibraryScanProgress",
                        "\(self.libraryScanCompletedFolders)",
                        "\(self.libraryScanTotalFolders)"
                    )
                }
            }
            await MainActor.run {
                guard let self, self.libraryScanGeneration == generation, !Task.isCancelled else { return }
                self.mediaLibraryScanning = false
                self.libraryScanMessage = nil
                self.libraryScanTask = nil
                self.refreshLibraryFolders()
                self.refreshLibrary()
                self.refreshCustomSmartPlaylists()
                self.probeMissingVideoMetadata()
            }
        }
    }

    func cancelLibraryScan() {
        guard mediaLibraryScanning else { return }
        libraryScanGeneration += 1
        libraryScanTask?.cancel()
        libraryScanTask = nil
        _ = send(.cancelLibraryScan, silent: true)
        mediaLibraryScanning = false
        libraryScanProgress = 0
        libraryScanCompletedFolders = 0
        libraryScanTotalFolders = 0
        libraryScanMessage = t("IOSScanCancelled")
    }

    func dismissLibraryScanError() {
        libraryScanError = nil
    }

    func playLibraryItem(_ item: LibraryMediaItem) {
        let response = send(.openSource(item.source), silent: true)
        handleBridgeEvents(response?.events ?? [])
        selectedSection = .player
        refreshSnapshot()
    }

    func enqueueLibraryItem(_ item: LibraryMediaItem) {
        let response = send(.enqueueSources([item.source]), silent: true)
        handleBridgeEvents(response?.events ?? [])
    }

    func toggleLibraryFavorite(_ item: LibraryMediaItem) {
        toggleFavorite(uri: item.uri, title: item.title, mediaKind: item.mediaKind)
    }

    func loadSmartPlaylist(_ kind: SmartPlaylistKind) {
        guard supportsMediaLibrary else { return }
        if let response = send(.querySmartPlaylist(kind: kind.rawValue), silent: true),
           let page = response.libraryPage {
            smartPlaylistItems[kind] = page.items
        }
    }

    func playSmartPlaylist(_ kind: SmartPlaylistKind) {
        let response = send(.playSmartPlaylist(kind: kind.rawValue), silent: true)
        handleBridgeEvents(response?.events ?? [])
        selectedSection = .player
        refreshSnapshot()
    }

    func enqueueSmartPlaylist(_ kind: SmartPlaylistKind) {
        let response = send(.enqueueSmartPlaylist(kind: kind.rawValue), silent: true)
        handleBridgeEvents(response?.events ?? [])
    }

    // MARK: - P2 custom smart playlists

    func refreshCustomSmartPlaylists() {
        guard isBridgeReady, supportsPlaylists else { return }
        if let response = send(.listCustomSmartPlaylists, silent: true),
           let rules = response.customSmartPlaylists {
            customSmartPlaylists = rules
            let validIds = Set(rules.map(\.id))
            customSmartPlaylistItems = customSmartPlaylistItems.filter { validIds.contains($0.key) }
        }
    }

    func loadCustomSmartPlaylist(_ id: Int64) {
        guard supportsPlaylists else { return }
        if let response = send(.queryCustomSmartPlaylist(id: id), silent: true),
           let page = response.libraryPage {
            customSmartPlaylistItems[id] = page.items
        }
    }

    func previewCustomSmartPlaylist(_ draft: CustomSmartPlaylistDraft) -> [LibraryMediaItem]? {
        guard supportsPlaylists else { return nil }
        guard let response = send(.previewCustomSmartPlaylist(draft: draft), silent: true) else {
            return nil
        }
        let failed = eventsContainFailure(response.events)
        handleBridgeEvents(response.events)
        if failed { return nil }
        return response.libraryPage?.items ?? []
    }

    func createCustomSmartPlaylist(_ draft: CustomSmartPlaylistDraft) -> Bool {
        guard supportsPlaylists else {
            errorMessage = t("IOSPlaylistsUnsupported")
            return false
        }
        let response = send(.createCustomSmartPlaylist(draft: draft), silent: true)
        let events = response?.events ?? []
        handleBridgeEvents(events)
        if let rules = response?.customSmartPlaylists { customSmartPlaylists = rules }
        if eventsContainFailure(events) {
            if errorMessage == nil { errorMessage = t("IOSSmartPlaylistSaveFailed") }
            return false
        }
        refreshCustomSmartPlaylists()
        return true
    }

    func updateCustomSmartPlaylist(_ id: Int64, draft: CustomSmartPlaylistDraft) -> Bool {
        guard supportsPlaylists else {
            errorMessage = t("IOSPlaylistsUnsupported")
            return false
        }
        let response = send(.updateCustomSmartPlaylist(id: id, draft: draft), silent: true)
        let events = response?.events ?? []
        handleBridgeEvents(events)
        if let rules = response?.customSmartPlaylists { customSmartPlaylists = rules }
        if eventsContainFailure(events) {
            if errorMessage == nil { errorMessage = t("IOSSmartPlaylistSaveFailed") }
            return false
        }
        if customSmartPlaylistItems[id] != nil {
            loadCustomSmartPlaylist(id)
        }
        return true
    }

    func deleteCustomSmartPlaylist(_ playlist: CustomSmartPlaylist) -> Bool {
        guard supportsPlaylists else {
            errorMessage = t("IOSPlaylistsUnsupported")
            return false
        }
        let response = send(.deleteCustomSmartPlaylist(id: playlist.id), silent: true)
        let events = response?.events ?? []
        handleBridgeEvents(events)
        if let rules = response?.customSmartPlaylists { customSmartPlaylists = rules }
        customSmartPlaylistItems.removeValue(forKey: playlist.id)
        if eventsContainFailure(events) {
            if errorMessage == nil { errorMessage = t("IOSSmartPlaylistSaveFailed") }
            return false
        }
        refreshCustomSmartPlaylists()
        return true
    }

    func playCustomSmartPlaylist(_ id: Int64) {
        let response = send(.playCustomSmartPlaylist(id: id), silent: true)
        handleBridgeEvents(response?.events ?? [])
        selectedSection = .player
        refreshSnapshot()
    }

    func enqueueCustomSmartPlaylist(_ id: Int64) {
        let response = send(.enqueueCustomSmartPlaylist(id: id), silent: true)
        handleBridgeEvents(response?.events ?? [])
    }

    private func eventsContainFailure(_ events: [BridgeEvent]) -> Bool {
        events.contains { event in
            event.event == "osd" && (event.kind == "error" || event.kind == "warning")
        }
    }

    // MARK: - P2 background metadata probe

    private struct ProbedMetadataUpdate: Sendable {
        let uri: String
        let expectedModifiedAt: Int64?
        let probe: VideoProbeResult
    }

    private struct BackgroundDispatchFailure: Error, Sendable {
        let message: String
    }

    private static func dispatchInBackground(
        _ bridge: any BridgeClient,
        action: BridgeAction
    ) async -> Result<BridgeEventsResponse, BackgroundDispatchFailure> {
        await withCheckedContinuation { (continuation: CheckedContinuation<Result<BridgeEventsResponse, BackgroundDispatchFailure>, Never>) in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    continuation.resume(returning: .success(try bridge.dispatch(action)))
                } catch {
                    let message = (error as? LocalizedError)?.errorDescription ?? "\(error)"
                    continuation.resume(returning: .failure(BackgroundDispatchFailure(message: message)))
                }
            }
        }
    }

    private static func probeOneItem(_ item: LibraryMediaItem) async -> ProbedMetadataUpdate? {
        let uri = item.uri
        guard !uri.contains("://") else { return nil }
        let url = URL(fileURLWithPath: uri)
        let asset = AVURLAsset(url: url)
        let duration = try? await asset.load(.duration)
        let videoTracks = try? await asset.loadTracks(withMediaType: .video)
        let naturalSize = try? await videoTracks?.first?.load(.naturalSize)
        let probe = MetadataProbeSanitizer.result(
            durationSecs: duration.map { $0.seconds },
            width: naturalSize.map { Double($0.width) },
            height: naturalSize.map { Double($0.height) }
        )
        guard !probe.isEmpty else { return nil }
        return ProbedMetadataUpdate(
            uri: uri,
            expectedModifiedAt: item.modifiedAt,
            probe: probe
        )
    }

    private static func probeMetadataBatch(_ items: [LibraryMediaItem]) async -> [ProbedMetadataUpdate] {
        let maxConcurrent = max(1, MediaLibraryLimits.probeConcurrencyLimit)
        return await withTaskGroup(of: ProbedMetadataUpdate?.self) { group in
            var results: [ProbedMetadataUpdate] = []
            var nextIndex = 0
            while nextIndex < items.count && nextIndex < maxConcurrent {
                let item = items[nextIndex]
                nextIndex += 1
                group.addTask { await probeOneItem(item) }
            }
            while let result = await group.next() {
                if let result { results.append(result) }
                if nextIndex < items.count {
                    let item = items[nextIndex]
                    nextIndex += 1
                    group.addTask { await probeOneItem(item) }
                }
            }
            return results
        }
    }

    /// Bounded background metadata backfill using AVFoundation for local video
    /// items that still lack duration/dimensions. Pages through missing rows
    /// with a keyset cursor in fixed-size batches, bounded concurrency, and
    /// cancellation; stale results are rejected by the core
    /// `expected_modified_at` check.
    func probeMissingVideoMetadata() {
        guard isBridgeReady, supportsLibraryScan else { return }
        metadataProbeTask?.cancel()
        metadataProbeGeneration += 1
        let generation = metadataProbeGeneration
        let bridge = self.bridge
        metadataProbeTask = Task.detached(priority: .utility) { [weak self] in
            var cursor: VideoMetadataProbeCursor?
            while !Task.isCancelled {
                let pageResult = await Self.dispatchInBackground(
                    bridge,
                    action: .missingVideoMetadata(
                        limit: MediaLibraryLimits.probeBatchLimit,
                        after: cursor
                    )
                )
                guard case .success(let response) = pageResult,
                      let page = response.libraryPage,
                      !page.items.isEmpty else { return }
                let updates = await Self.probeMetadataBatch(page.items)
                var didUpdate = false
                for update in updates {
                    if Task.isCancelled { return }
                    let updateResult = await Self.dispatchInBackground(
                        bridge,
                        action: .updateProbedVideoMetadata(
                            uri: update.uri,
                            expectedModifiedAt: update.expectedModifiedAt,
                            durationSecs: update.probe.durationSecs,
                            videoWidth: update.probe.width,
                            videoHeight: update.probe.height
                        )
                    )
                    if case .success(let updateResponse) = updateResult,
                       updateResponse.metadataOutcome == "updated" {
                        didUpdate = true
                    }
                }
                if Task.isCancelled { return }
                if didUpdate {
                    await MainActor.run { [weak self] in
                        guard let self, self.metadataProbeGeneration == generation else { return }
                        self.refreshLibrary()
                    }
                }
                guard let next = MediaProbePlan.nextCursor(
                    after: page.items,
                    limit: MediaLibraryLimits.probeBatchLimit
                ) else { break }
                cursor = next
            }
            await MainActor.run { [weak self] in
                guard let self, self.metadataProbeGeneration == generation else { return }
                self.metadataProbeTask = nil
            }
        }
    }

    // MARK: - P2 history

    func refreshHistory() {
        guard isBridgeReady, supportsHistory else { return }
        if let response = send(.listHistory(limit: 200), silent: true), let entries = response.history {
            historyEntries = entries
        }
    }

    func deleteHistoryEntry(_ entry: HistoryEntry) {
        let response = send(.deleteHistory(uri: entry.uri), silent: true)
        handleBridgeEvents(response?.events ?? [])
        refreshHistory()
    }

    func clearHistory() {
        let response = send(.clearHistory, silent: true)
        handleBridgeEvents(response?.events ?? [])
        refreshHistory()
    }

    func playHistoryEntry(_ entry: HistoryEntry) {
        let response = send(.openSource(entry.source), silent: true)
        handleBridgeEvents(response?.events ?? [])
        selectedSection = .player
        refreshSnapshot()
    }

    func enqueueHistoryEntry(_ entry: HistoryEntry) {
        let response = send(.enqueueSources([entry.source]), silent: true)
        handleBridgeEvents(response?.events ?? [])
    }

    // MARK: - P2 saved playlists

    func refreshSavedPlaylists() {
        guard isBridgeReady, supportsPlaylists else { return }
        if let response = send(.listSavedPlaylists, silent: true), let lists = response.savedPlaylists {
            savedPlaylists = lists
            if let selected = selectedPlaylistID, lists.contains(where: { $0.id == selected }) {
                refreshPlaylistItems(selected)
            } else if let first = lists.first {
                selectedPlaylistID = first.id
                refreshPlaylistItems(first.id)
            } else {
                selectedPlaylistID = nil
                selectedPlaylistItems = []
            }
        }
    }

    func refreshPlaylistItems(_ playlistId: Int64) {
        selectedPlaylistID = playlistId
        if let response = send(.savedPlaylistItems(playlistId: playlistId), silent: true),
           let items = response.savedPlaylistItems {
            selectedPlaylistItems = items
        }
    }

    private func applyPlaylistResponse(
        _ response: BridgeEventsResponse?,
        refreshItemsFor playlistId: Int64? = nil
    ) {
        guard let response else { return }
        handleBridgeEvents(response.events)
        if let lists = response.savedPlaylists { savedPlaylists = lists }
        if let id = playlistId {
            if let items = response.savedPlaylistItems {
                selectedPlaylistID = id
                selectedPlaylistItems = items
            } else {
                refreshPlaylistItems(id)
            }
        }
    }

    func createSavedPlaylist(_ name: String) {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorMessage = t("PlaylistNameEmpty")
            return
        }
        let response = send(.createSavedPlaylist(name: trimmed), silent: true)
        handleBridgeEvents(response?.events ?? [])
        if let lists = response?.savedPlaylists {
            savedPlaylists = lists
            if let created = lists.first(where: { $0.name == trimmed }) {
                selectedPlaylistID = created.id
                refreshPlaylistItems(created.id)
            }
        }
    }

    func renameSavedPlaylist(_ playlist: SavedPlaylist, to name: String) {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorMessage = t("PlaylistNameEmpty")
            return
        }
        let response = send(
            .renameSavedPlaylist(playlistId: playlist.id, name: trimmed),
            silent: true
        )
        applyPlaylistResponse(response)
    }

    func deleteSavedPlaylist(_ playlist: SavedPlaylist) {
        let response = send(.deleteSavedPlaylist(playlistId: playlist.id), silent: true)
        handleBridgeEvents(response?.events ?? [])
        if let lists = response?.savedPlaylists {
            savedPlaylists = lists
        }
        if selectedPlaylistID == playlist.id {
            selectedPlaylistID = savedPlaylists.first?.id
            if let selected = selectedPlaylistID {
                refreshPlaylistItems(selected)
            } else {
                selectedPlaylistItems = []
            }
        }
    }

    func appendCurrentToPlaylist(_ playlist: SavedPlaylist) {
        guard snapshot?.source != nil else {
            errorMessage = t("NoCurrentMedia")
            return
        }
        let response = send(.appendCurrentToPlaylist(playlistId: playlist.id), silent: true)
        applyPlaylistResponse(response, refreshItemsFor: playlist.id)
    }

    func removeSavedPlaylistItem(_ playlistId: Int64, position: Int) {
        let response = send(
            .removeSavedPlaylistItem(playlistId: playlistId, position: position),
            silent: true
        )
        applyPlaylistResponse(response, refreshItemsFor: playlistId)
    }

    func playSavedPlaylistTrack(_ playlistId: Int64, position: Int) {
        let response = send(
            .playSavedPlaylistTrack(playlistId: playlistId, position: position),
            silent: true
        )
        handleBridgeEvents(response?.events ?? [])
        selectedSection = .player
        refreshSnapshot()
    }

    func enqueueSavedPlaylist(_ playlistId: Int64) {
        let response = send(.enqueueSavedPlaylist(playlistId: playlistId), silent: true)
        handleBridgeEvents(response?.events ?? [])
    }

    func saveQueueAsPlaylist(name: String, overwrite: Bool) {
        let trimmed = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorMessage = t("PlaylistNameEmpty")
            return
        }
        let response = send(
            .saveQueueAsPlaylist(name: trimmed, overwrite: overwrite),
            silent: true
        )
        handleBridgeEvents(response?.events ?? [])
        if let lists = response?.savedPlaylists {
            savedPlaylists = lists
            if let saved = lists.first(where: { $0.name == trimmed }) {
                selectedPlaylistID = saved.id
                refreshPlaylistItems(saved.id)
            }
        }
    }

    func importM3uFile(_ url: URL, enqueue: Bool) {
        guard supportsPlaylists else {
            errorMessage = t("IOSLibraryUnsupported")
            return
        }
        let ext = url.pathExtension.lowercased()
        guard ext == "m3u" || ext == "m3u8" else {
            errorMessage = t("UnsupportedM3u")
            return
        }
        let scoped = acquireScopedAccess(url)
        let response = send(.importM3u(path: scoped.path, enqueue: enqueue), silent: true)
        handleBridgeEvents(response?.events ?? [])
        if !enqueue { selectedSection = .player }
        refreshSnapshot()
    }

    /// Export the current queue or a saved playlist through the core M3U
    /// formatter into an app-sandbox temp file, returning the bytes for the
    /// SwiftUI file exporter (which owns destination selection/coordination).
    func prepareM3UExport(playlistId: Int64? = nil) -> Data? {
        guard supportsPlaylists else {
            errorMessage = t("IOSLibraryUnsupported")
            return nil
        }
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("LuminaExports", isDirectory: true)
        try? FileManager.default.createDirectory(at: tempDir, withIntermediateDirectories: true)
        let path = tempDir.appendingPathComponent("export-\(UUID().uuidString).m3u")
        let response = send(
            .exportQueueM3u(path: path.path, playlistId: playlistId),
            silent: true
        )
        guard let response, response.exportedItems != nil else {
            handleBridgeEvents(response?.events ?? [])
            return nil
        }
        let data = try? Data(contentsOf: path)
        try? FileManager.default.removeItem(at: path)
        if data != nil {
            noticeText = t("PlaylistExported")
        }
        return data
    }

    // MARK: - P2 queue operations

    func sortQueue(_ sortBy: String) {
        send(.sortQueue(sortBy: sortBy))
    }

    func reverseQueue() {
        send(.reverseQueue)
    }

    func deduplicateQueue() {
        send(.deduplicateQueue)
    }

    // MARK: - P2 favorites

    func refreshFavorites() {
        guard isBridgeReady, supportsFavorites else { return }
        if let response = send(.listFavorites(query: ""), silent: true),
           let entries = response.favorites {
            favorites = entries
            favoriteMembership.replace(entries: entries)
        }
    }

    func toggleCurrentFavorite() {
        guard supportsFavorites else { return }
        let response = send(.toggleCurrentFavorite, silent: true)
        handleBridgeEvents(response?.events ?? [])
        refreshSnapshot()
        refreshFavorites()
    }

    func toggleFavorite(uri: String, title: String, mediaKind: String? = nil) {
        guard supportsFavorites else { return }
        let response = send(
            .toggleFavorite(uri: uri, title: title, mediaKind: mediaKind),
            silent: true
        )
        handleBridgeEvents(response?.events ?? [])
        refreshFavorites()
        refreshLibrary()
        refreshSnapshot()
    }

    func removeFavorite(_ entry: FavoriteEntry) {
        guard supportsFavorites else { return }
        let response = send(.removeFavorite(uri: entry.uri), silent: true)
        handleBridgeEvents(response?.events ?? [])
        refreshFavorites()
        refreshLibrary()
        refreshSnapshot()
    }

    func isFavorite(uri: String) -> Bool {
        favoriteMembership.contains(uri)
            || (snapshot?.source?.storageURI == uri && (snapshot?.isFavorite ?? false))
    }

    func playFavorite(_ entry: FavoriteEntry) {
        let response = send(.openSource(entry.source), silent: true)
        handleBridgeEvents(response?.events ?? [])
        selectedSection = .player
        refreshSnapshot()
    }

    func enqueueFavorite(_ entry: FavoriteEntry) {
        let response = send(.enqueueSources([entry.source]), silent: true)
        handleBridgeEvents(response?.events ?? [])
    }

    func playAllFavorites() {
        guard supportsFavorites else { return }
        let response = send(.playAllFavorites(query: favoriteQuery), silent: true)
        handleBridgeEvents(response?.events ?? [])
        selectedSection = .player
        refreshSnapshot()
    }

    // MARK: - P2 global search

    func performGlobalSearch() {
        guard supportsSearch else {
            searchResult = nil
            return
        }
        let trimmed = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            searchResult = nil
            return
        }
        if let response = send(.globalSearch(query: trimmed), silent: true) {
            searchResult = response.search
        }
    }

    func playSearchHit(_ hit: GlobalSearchHit) {
        if hit.isPlaylistReference, let playlistId = hit.playlistId {
            playSavedPlaylistTrack(playlistId, position: 0)
            return
        }
        let response = send(.openSource(hit.playableSource), silent: true)
        handleBridgeEvents(response?.events ?? [])
        selectedSection = .player
        refreshSnapshot()
    }

    func enqueueSearchHit(_ hit: GlobalSearchHit) {
        if hit.isPlaylistReference, let playlistId = hit.playlistId {
            enqueueSavedPlaylist(playlistId)
            return
        }
        let response = send(.enqueueSources([hit.playableSource]), silent: true)
        handleBridgeEvents(response?.events ?? [])
    }

    // MARK: - Library folder bookmark scope management

    private func acquireLibraryScope(_ url: URL) -> URL {
        let standardized = url.standardizedFileURL
        if let existing = libraryScopedURLs[standardized.path] {
            return existing
        }
        if standardized.startAccessingSecurityScopedResource() {
            startedLibraryScopedURLs[standardized.path] = standardized
        }
        libraryScopedURLs[standardized.path] = standardized
        let resolved = standardized.resolvingSymlinksInPath()
        if resolved.path != standardized.path, libraryScopedURLs[resolved.path] == nil {
            libraryScopedURLs[resolved.path] = standardized
        }
        return standardized
    }

    private func releaseLibraryScope(_ url: URL) {
        let standardized = url.standardizedFileURL
        if let started = startedLibraryScopedURLs.removeValue(forKey: standardized.path) {
            started.stopAccessingSecurityScopedResource()
        }
        libraryScopedURLs.removeValue(forKey: standardized.path)
        let resolved = standardized.resolvingSymlinksInPath()
        if resolved.path != standardized.path {
            if let started = startedLibraryScopedURLs.removeValue(forKey: resolved.path) {
                started.stopAccessingSecurityScopedResource()
            }
            libraryScopedURLs.removeValue(forKey: resolved.path)
        }
    }

    private func persistLibraryBookmark(for url: URL) {
        let options: URL.BookmarkCreationOptions
        #if os(macOS)
        options = [.withSecurityScope]
        #else
        options = [.minimalBookmark]
        #endif
        guard let data = try? url.bookmarkData(
            options: options,
            includingResourceValuesForKeys: nil,
            relativeTo: nil
        ) else { return }
        var bookmarks = UserDefaults.standard.dictionary(forKey: LibrarySettingsKey.folderBookmarks) as? [String: Data] ?? [:]
        bookmarks[url.standardizedFileURL.path] = data
        UserDefaults.standard.set(bookmarks, forKey: LibrarySettingsKey.folderBookmarks)
    }

    private func removeLibraryBookmark(forPath path: String) {
        var bookmarks = UserDefaults.standard.dictionary(forKey: LibrarySettingsKey.folderBookmarks) as? [String: Data] ?? [:]
        let standardizedPath = URL(fileURLWithPath: path).standardizedFileURL.path
        let resolvedPath = URL(fileURLWithPath: path).resolvingSymlinksInPath().path
        for key in Array(bookmarks.keys) where key == path || key == standardizedPath || key == resolvedPath {
            bookmarks.removeValue(forKey: key)
        }
        UserDefaults.standard.set(bookmarks, forKey: LibrarySettingsKey.folderBookmarks)
        for (key, url) in Array(libraryScopedURLs) where key == path || key == standardizedPath || key == resolvedPath {
            releaseLibraryScope(url)
        }
    }

    private func restoreLibraryFolderBookmarks() {
        guard supportsMediaLibrary else { return }
        let bookmarks = UserDefaults.standard.dictionary(forKey: LibrarySettingsKey.folderBookmarks) as? [String: Data] ?? [:]
        for (path, data) in bookmarks {
            var stale = false
            guard let resolved = try? URL(
                resolvingBookmarkData: data,
                options: [],
                relativeTo: nil,
                bookmarkDataIsStale: &stale
            ) else { continue }
            let scoped = acquireLibraryScope(resolved)
            if stale {
                persistLibraryBookmark(for: scoped)
            }
            let exists = libraryFolders.contains(where: {
                $0.path == path
                    || $0.path == scoped.path
                    || $0.path == scoped.resolvingSymlinksInPath().path
            })
            if !exists {
                let response = send(.addLibraryFolder(path: scoped.path), silent: true)
                if let folders = response?.libraryFolders {
                    libraryFolders = folders
                }
            }
        }
    }

    private func stopAllLibraryScopes() {
        for (_, url) in startedLibraryScopedURLs {
            url.stopAccessingSecurityScopedResource()
        }
        startedLibraryScopedURLs.removeAll()
        libraryScopedURLs.removeAll()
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
            let scoped = acquireScopedAccess(url)
            let path = scoped.path
            guard !path.isEmpty else { return nil }
            return .localPath(path)
        }
        guard !sources.isEmpty else {
            errorMessage = t("IOSNoFilesSelected")
            return
        }
        errorMessage = nil
        if enqueue {
            send(.enqueueSources(sources))
            noticeText = tf("IOSAddedQueueItems", "\(sources.count)")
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
        // Explicitly picked subtitle files carry their own security scope and
        // remain valid via the bridge path; never synthesize scope here.
        let scoped = acquireScopedAccess(url)
        // The bridge emits success or warning OSD events after validating the
        // file; never set an optimistic success notice here.
        send(.addExternalSubtitle(path: scoped.path))
    }

    /// Validate and open/enqueue a direct http(s) URL. Returns true on success.
    func openURLText(_ text: String, enqueue: Bool) -> Bool {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            errorMessage = t("IOSUrlRequired")
            return false
        }
        guard let parsed = URL(string: trimmed),
              let scheme = parsed.scheme?.lowercased(),
              scheme == "http" || scheme == "https",
              let host = parsed.host,
              !host.isEmpty else {
            errorMessage = t("IOSInvalidHttpUrl")
            return false
        }
        guard supportsNetworkPlayback else {
            errorMessage = t("IOSNetworkUnsupported")
            return false
        }
        errorMessage = nil
        let source = MediaSource.uri(parsed.absoluteString)
        if enqueue {
            send(.enqueueSources([source]))
            noticeText = t("IOSAddedUrlToQueue")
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
        noticeText = t("IOSQueueCleared")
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

    func dismissNotice() {
        noticeText = nil
    }

    /// Acquire a security-scoped resource once per path and retain it until
    /// deinit, recording whether startAccessingSecurityScopedResource succeeded
    /// so stopAccessingSecurityScopedResource is balanced exactly once.
    private func acquireScopedAccess(_ url: URL) -> URL {
        let standardized = url.standardizedFileURL
        if let existing = scopedURLs[standardized.path] {
            return existing
        }
        if standardized.startAccessingSecurityScopedResource() {
            startedScopedURLs[standardized.path] = standardized
        }
        scopedURLs[standardized.path] = standardized
        let resolved = standardized.resolvingSymlinksInPath()
        if resolved.path != standardized.path, scopedURLs[resolved.path] == nil {
            scopedURLs[resolved.path] = standardized
        }
        return standardized
    }

    private func releaseScopedAccess(_ url: URL) {
        let standardized = url.standardizedFileURL
        if let started = startedScopedURLs.removeValue(forKey: standardized.path) {
            started.stopAccessingSecurityScopedResource()
        }
        scopedURLs.removeValue(forKey: standardized.path)
        let resolved = standardized.resolvingSymlinksInPath()
        if resolved.path != standardized.path, scopedURLs[resolved.path] != nil {
            scopedURLs.removeValue(forKey: resolved.path)
        }
    }

    private func stopAllScopedAccess() {
        for (_, url) in startedScopedURLs {
            url.stopAccessingSecurityScopedResource()
        }
        startedScopedURLs.removeAll()
        scopedURLs.removeAll()
        subtitleSearchFolders.removeAll()
    }
}
