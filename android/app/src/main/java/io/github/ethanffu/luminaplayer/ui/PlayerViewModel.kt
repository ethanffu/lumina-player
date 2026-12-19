package io.github.ethanffu.luminaplayer.ui

import android.app.Application
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.Player
import io.github.ethanffu.luminaplayer.bridge.BridgeCodec
import io.github.ethanffu.luminaplayer.bridge.BridgeError
import io.github.ethanffu.luminaplayer.bridge.BridgeManager
import io.github.ethanffu.luminaplayer.bridge.PlayerPreferences
import io.github.ethanffu.luminaplayer.capability.CapabilityState
import io.github.ethanffu.luminaplayer.content.AndroidLibraryScanner
import io.github.ethanffu.luminaplayer.content.GlobalSearchResults
import io.github.ethanffu.luminaplayer.content.LibraryFolderRecord
import io.github.ethanffu.luminaplayer.content.LibraryMediaKind
import io.github.ethanffu.luminaplayer.content.LibraryScanResult
import io.github.ethanffu.luminaplayer.content.LibrarySourceClassifier
import io.github.ethanffu.luminaplayer.content.LibrarySourceInput
import io.github.ethanffu.luminaplayer.content.LibrarySourceKind
import io.github.ethanffu.luminaplayer.content.LibraryViewMode
import io.github.ethanffu.luminaplayer.content.MediaFileClassifier
import io.github.ethanffu.luminaplayer.content.M3uCodec
import io.github.ethanffu.luminaplayer.content.P2ContentError
import io.github.ethanffu.luminaplayer.content.P2ContentRepository
import io.github.ethanffu.luminaplayer.content.P2ContentResult
import io.github.ethanffu.luminaplayer.content.P2ContentState
import io.github.ethanffu.luminaplayer.content.PlaybackProgressTracker
import io.github.ethanffu.luminaplayer.content.PlaybackProgressUpdate
import io.github.ethanffu.luminaplayer.content.Playlist
import io.github.ethanffu.luminaplayer.content.PlaylistEntry
import io.github.ethanffu.luminaplayer.content.ScanUnsupportedReason
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import io.github.ethanffu.luminaplayer.i18n.LanguagePreference
import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey
import io.github.ethanffu.luminaplayer.i18n.resolveLuminaLocale
import io.github.ethanffu.luminaplayer.input.AppScreen
import io.github.ethanffu.luminaplayer.input.ShortcutAction
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import io.github.ethanffu.luminaplayer.player.DirectUrl
import io.github.ethanffu.luminaplayer.subtitle.AndroidSubtitleRepository
import io.github.ethanffu.luminaplayer.subtitle.ExternalSubtitleCandidate
import io.github.ethanffu.luminaplayer.subtitle.LoadedSubtitle
import io.github.ethanffu.luminaplayer.subtitle.SubtitleDiscoveryResult
import io.github.ethanffu.luminaplayer.subtitle.SubtitleSidecarScanner
import io.github.ethanffu.luminaplayer.subtitle.SubtitleStyle
import io.github.ethanffu.luminaplayer.subtitle.SubtitleStylePreset
import io.github.ethanffu.luminaplayer.theme.AccentPalette
import io.github.ethanffu.luminaplayer.theme.ThemeMode
import java.util.Locale
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Compose-visible UI state projected from the Rust bridge snapshot + local shell state. */
data class PlayerUiState(
    val snapshot: BridgeSnapshot = BridgeSnapshot(),
    val bridgeAvailable: Boolean = true,
    val bridgeInitialized: Boolean = false,
    val bridgeError: BridgeError? = null,
    val message: String? = null,
    val bridgeVersion: String? = null,
    val fullscreen: Boolean = false,
    val lastSourceUri: String? = null,
    val capabilities: CapabilityState = CapabilityState(),
    val themeMode: ThemeMode = ThemeMode.SYSTEM,
    val accentPalette: AccentPalette = AccentPalette.SKY,
    val languagePreference: LanguagePreference = LanguagePreference.SYSTEM,
    val locale: LuminaLocale = LuminaLocale.EN,
    val subtitleStyle: SubtitleStyle = SubtitleStyle(),
    val subtitleDiscovery: SubtitleDiscoveryResult = SubtitleDiscoveryResult(),
    val activeExternalSubtitleLabel: String? = null,
    val subtitleNotice: PlatformStringKey? = null,
    val screen: AppScreen = AppScreen.PLAYER,
    // W-A2 Android P2 content state (library/history/playlists/favorites/search).
    val content: P2ContentState = P2ContentState(),
    val libraryViewMode: LibraryViewMode = LibraryViewMode.GRID,
    val libraryFilter: String = "",
    val libraryKindFilter: LibraryMediaKind? = null,
    val historyFilter: String = "",
    val favoritesFilter: String = "",
    val playlistFilter: String = "",
    val globalSearchQuery: String = "",
    val globalSearchResults: GlobalSearchResults = GlobalSearchResults(),
    val p2Notice: P2Notice? = null,
)

/**
 * ViewModel/state holder for the Android player shell.
 *
 * Translates UI events into bridge action JSON, maps the bridge StateFlow
 * snapshot into [PlayerUiState], persists playback/appearance/style settings
 * through [PlayerPreferences], discovers sidecar subtitles, and exposes the
 * shared ExoPlayer player for the Media3 `PlayerView` surface.
 */
class PlayerViewModel(application: Application) : AndroidViewModel(application) {
    private val manager = BridgeManager.getInstance(application)
    private val preferences = PlayerPreferences(application)
    private val subtitleRepository = AndroidSubtitleRepository(application)
    private val repositoryReady = CompletableDeferred<P2ContentRepository>()
    private val progressUpdates =
        Channel<List<Pair<PlaybackProgressUpdate, Long>>>(Channel.UNLIMITED)
    private val libraryScanner = AndroidLibraryScanner(application)
    private val progressTracker = PlaybackProgressTracker()

    /** ExoPlayer shared with MediaSessionService; owned by Media3Host. */
    val player: Player get() = manager.media3Host.player

    private val initialLanguage = preferences.languagePreference()
    private val _uiState = MutableStateFlow(
        PlayerUiState(
            lastSourceUri = preferences.lastSourceUri(),
            themeMode = preferences.themeMode(),
            accentPalette = preferences.accentPalette(),
            languagePreference = initialLanguage,
            locale = resolveLuminaLocale(initialLanguage, Locale.getDefault().toLanguageTag()),
            subtitleStyle = preferences.subtitleStyle(),
            libraryViewMode = preferences.libraryViewMode(),
        )
    )
    val uiState: StateFlow<PlayerUiState> = _uiState.asStateFlow()

    private var appliedStoredPreferences = false
    private var lastViewportWidth = 0
    private var lastViewportHeight = 0
    private var lastDiscoverySourceKey: String? = null

    init {
        viewModelScope.launch {
            val repo = withContext(Dispatchers.IO) { P2ContentRepository(application) }
            repositoryReady.complete(repo)
            _uiState.update { P2StateReducers.onContentChanged(it, repo.state.value) }
            repo.state.collect { content ->
                _uiState.update { P2StateReducers.onContentChanged(it, content) }
            }
        }
        // Single background writer preserves playback-progress order and keeps
        // repository JSON writes/lock waits off the main thread.
        viewModelScope.launch(Dispatchers.IO) {
            val repo = repositoryReady.await()
            for (batch in progressUpdates) {
                for ((update, timestamp) in batch) {
                    repo.recordPlayback(update, timestamp)
                }
            }
        }
        manager.media3Host.onSubtitleStyleApplied = { style ->
            val normalized = style.normalized()
            preferences.saveSubtitleStyle(normalized)
            _uiState.update { it.copy(subtitleStyle = normalized) }
        }
        viewModelScope.launch {
            manager.state.collect { bridge ->
                _uiState.update { current ->
                    val snapshot = bridge.snapshot ?: current.snapshot
                    val capabilities = if (bridge.capabilities != CapabilityState()) {
                        bridge.capabilities
                    } else if (bridge.snapshot != null) {
                        snapshot.capabilities.toCapabilityState()
                    } else {
                        current.capabilities
                    }
                    current.copy(
                        snapshot = snapshot,
                        bridgeAvailable = bridge.available,
                        bridgeInitialized = bridge.initialized,
                        bridgeError = bridge.error,
                        message = bridge.message,
                        bridgeVersion = bridge.bridgeVersion,
                        capabilities = capabilities,
                    )
                }
                if (!appliedStoredPreferences && bridge.initialized && bridge.snapshot != null) {
                    appliedStoredPreferences = true
                    applyStoredPreferences()
                }
                bridge.snapshot?.let { snapshot ->
                    if (bridge.initialized) {
                        recordPlaybackSnapshot(snapshot)
                        _uiState.update { P2StateReducers.onBridgeSnapshotChanged(it) }
                    }
                }
                val source = bridge.snapshot?.source
                val sourceKey = source?.let { "${it.localPath}|${it.uri}" }
                if (bridge.initialized && sourceKey != lastDiscoverySourceKey) {
                    lastDiscoverySourceKey = sourceKey
                    _uiState.update { PlayerStateReducers.onSubtitleSourceChanged(it) }
                    if (sourceKey != null) {
                        refreshSubtitleDiscovery(source, clearActiveLabel = true)
                    }
                }
            }
        }
    }

    private suspend fun <T> withRepository(block: (P2ContentRepository) -> T): T =
        withContext(Dispatchers.IO) {
            block(repositoryReady.await())
        }

    private fun recordPlaybackSnapshot(snapshot: BridgeSnapshot) {
        val source = snapshot.source
        val key = source?.playbackKey()
        val status = snapshot.status
        val updates = if (key == null) {
            if (status == "idle" || status == "stopped") {
                progressTracker.observeSnapshot(
                    key = null,
                    title = "",
                    fallbackDisplayName = "",
                    existingKind = null,
                    positionSeconds = 0.0,
                    durationSeconds = 0.0,
                    status = status,
                )
            } else {
                emptyList()
            }
        } else {
            progressTracker.observeSnapshot(
                key = key,
                title = snapshot.title,
                fallbackDisplayName = source?.displayName().orEmpty(),
                existingKind = _uiState.value.content.libraryItemByUri(key)?.kind,
                positionSeconds = snapshot.position,
                durationSeconds = snapshot.duration,
                status = status,
            )
        }
        if (updates.isEmpty()) return
        val base = System.currentTimeMillis()
        progressUpdates.trySend(
            updates.mapIndexed { index, update -> update to (base + index) }
        )
    }

    private fun applyStoredPreferences() {
        if (preferences.hasVolume()) {
            manager.dispatch(BridgeCodec.setVolume(preferences.volume(100.0)))
        }
        if (preferences.hasSpeed()) {
            manager.dispatch(BridgeCodec.setSpeed(preferences.speed(1.0)))
        }
    }

    fun togglePlayback() {
        manager.dispatch(BridgeCodec.togglePause())
    }

    fun pause() {
        manager.dispatch(BridgeCodec.pause())
    }

    fun stop() {
        manager.dispatch(BridgeCodec.stop())
    }

    fun previous() {
        manager.dispatch(BridgeCodec.previousTrack())
    }

    fun next() {
        manager.dispatch(BridgeCodec.nextTrack())
    }

    fun seekTo(seconds: Double) {
        if (!seconds.isFinite() || seconds < 0.0) return
        manager.dispatch(BridgeCodec.seekAbsolute(seconds))
    }

    fun setVolume(volume: Double) {
        val clamped = if (volume.isFinite()) volume.coerceIn(0.0, 100.0) else 100.0
        preferences.saveVolume(clamped)
        manager.dispatch(BridgeCodec.setVolume(clamped))
    }

    fun toggleMuted() {
        val next = !_uiState.value.snapshot.muted
        manager.dispatch(BridgeCodec.setMuted(next))
    }

    fun setSpeed(speed: Double) {
        val clamped = if (speed.isFinite()) speed.coerceIn(0.25, 4.0) else 1.0
        preferences.saveSpeed(clamped)
        manager.dispatch(BridgeCodec.setSpeed(clamped))
    }

    fun setAudioTrack(id: Long?) {
        manager.dispatch(BridgeCodec.setAudioTrack(id))
    }

    fun setSubtitleTrack(id: Long?) {
        manager.dispatch(BridgeCodec.setSubtitleTrack(id))
    }

    fun playIndex(index: Int) {
        if (index < 0) return
        manager.dispatch(BridgeCodec.playIndex(index))
    }

    fun removePlaylistItem(index: Int) {
        if (index < 0) return
        manager.dispatch(BridgeCodec.removePlaylistItem(index))
    }

    fun clearPlaylist() {
        manager.dispatch(BridgeCodec.clearPlaylist())
    }

    fun cycleRepeatMode() {
        manager.dispatch(BridgeCodec.cycleRepeatMode())
    }

    fun sortQueue(sortBy: String) {
        val normalized = sortBy.takeIf {
            it in setOf("title_asc", "title_desc", "duration_asc", "duration_desc")
        } ?: "title_asc"
        manager.dispatch(BridgeCodec.sortQueue(normalized))
    }

    fun reverseQueue() {
        manager.dispatch(BridgeCodec.reverseQueue())
    }

    fun deduplicateQueue() {
        manager.dispatch(BridgeCodec.deduplicateQueue())
    }

    fun onLocalMediaPicked(uris: List<Uri>, enqueue: Boolean) {
        if (uris.isEmpty()) return
        val resolver = getApplication<Application>().contentResolver
        for (uri in uris) {
            try {
                resolver.takePersistableUriPermission(
                    uri,
                    Intent.FLAG_GRANT_READ_URI_PERMISSION,
                )
            } catch (_: SecurityException) {
                // Some document providers are non-persistable; keep the
                // current-session grant instead of failing the open action.
            }
        }
        val uriStrings = uris.map { it.toString() }
        if (!enqueue) {
            rememberLastSource(uriStrings.first())
        }
        manager.dispatch(BridgeCodec.openSources(uriStrings, enqueue))
    }

    fun openUrl(rawUrl: String) {
        val url = DirectUrl.normalize(rawUrl) ?: return
        rememberLastSource(url)
        manager.dispatch(BridgeCodec.openUrl(url, enqueue = false))
    }

    fun openLastSource() {
        val last = preferences.lastSourceUri() ?: return
        manager.dispatch(BridgeCodec.openSources(listOf(last), enqueue = false))
    }

    private fun rememberLastSource(uri: String) {
        if (uri.isBlank()) return
        preferences.saveLastSourceUri(uri)
        _uiState.update { it.copy(lastSourceUri = uri) }
    }

    fun setFullscreen(fullscreen: Boolean) {
        _uiState.update { it.copy(fullscreen = fullscreen) }
    }

    fun clearMessage() {
        manager.clearMessage()
    }

    fun reportViewport(width: Int, height: Int) {
        if (width <= 0 || height <= 0) return
        if (width == lastViewportWidth && height == lastViewportHeight) return
        lastViewportWidth = width
        lastViewportHeight = height
        manager.dispatch(BridgeCodec.resizeViewport(width, height))
    }

    // ------------------------------------------------------------------
    // P2 appearance: theme + locale
    // ------------------------------------------------------------------

    fun setThemeMode(mode: ThemeMode) {
        preferences.saveThemeMode(mode)
        _uiState.update { it.copy(themeMode = mode) }
    }

    fun setAccentPalette(accent: AccentPalette) {
        preferences.saveAccentPalette(accent)
        _uiState.update { it.copy(accentPalette = accent) }
    }

    fun setLanguagePreference(preference: LanguagePreference) {
        preferences.saveLanguagePreference(preference)
        val locale = resolveLuminaLocale(preference, Locale.getDefault().toLanguageTag())
        _uiState.update { it.copy(languagePreference = preference, locale = locale) }
    }

    // ------------------------------------------------------------------
    // P2 subtitles: discovery, external loading and basic styling
    // ------------------------------------------------------------------

    fun refreshSubtitleDiscovery(
        source: MediaSourceInfo? = _uiState.value.snapshot.source,
        clearActiveLabel: Boolean = false,
    ) {
        _uiState.update { PlayerStateReducers.onSubtitleScanStarted(it, clearActiveLabel) }
        viewModelScope.launch {
            val result = withContext(Dispatchers.IO) {
                subtitleRepository.discover(source)
            }
            _uiState.update { PlayerStateReducers.onSubtitleScanResult(it, result) }
        }
    }

    fun chooseSubtitleCandidate(candidate: ExternalSubtitleCandidate) {
        if (!_uiState.value.snapshot.hasMedia) {
            _uiState.update {
                PlayerStateReducers.onSubtitleLoadFailed(it, PlatformStringKey.NO_MEDIA_FOR_SUBTITLES)
            }
            return
        }
        viewModelScope.launch {
            val loaded = withContext(Dispatchers.IO) {
                subtitleRepository.loadCandidate(candidate)
            }
            loaded.fold(
                onSuccess = { subtitle -> attachLoadedSubtitle(subtitle) },
                onFailure = {
                    _uiState.update {
                        PlayerStateReducers.onSubtitleLoadFailed(
                            it,
                            PlatformStringKey.SUBTITLE_PARSE_FAILED,
                        )
                    }
                },
            )
        }
    }

    fun onSubtitleFilePicked(uri: Uri) {
        if (!_uiState.value.snapshot.hasMedia) {
            _uiState.update {
                PlayerStateReducers.onSubtitleLoadFailed(it, PlatformStringKey.NO_MEDIA_FOR_SUBTITLES)
            }
            return
        }
        try {
            getApplication<Application>().contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
        } catch (_: Throwable) {
            // Non-persistable providers keep the session grant.
        }
        viewModelScope.launch {
            val loaded = withContext(Dispatchers.IO) {
                subtitleRepository.loadPicked(uri)
            }
            loaded.fold(
                onSuccess = { subtitle -> attachLoadedSubtitle(subtitle) },
                onFailure = {
                    _uiState.update {
                        PlayerStateReducers.onSubtitleLoadFailed(
                            it,
                            PlatformStringKey.SUBTITLE_PARSE_FAILED,
                        )
                    }
                },
            )
        }
    }

    private fun attachLoadedSubtitle(loaded: LoadedSubtitle) {
        if (!loaded.document.isValid()) {
            _uiState.update {
                PlayerStateReducers.onSubtitleLoadFailed(
                    it,
                    PlatformStringKey.EMPTY_SUBTITLE_CUES,
                )
            }
            return
        }
        val localPath = SubtitleSidecarScanner.filePathFromUri(loaded.uri)
        if (localPath != null) {
            // Local sidecars use the shared core/bridge AddExternalSubtitle path;
            // the backend host op attaches and auto-selects the external track.
            manager.dispatch(BridgeCodec.addExternalSubtitle(localPath))
        } else {
            // SAF content:// subtitles stay inside the Media3 SubtitleConfiguration
            // boundary because core AddExternalSubtitle takes a filesystem Path.
            // Media3Host explicitly selects the attached external track via a
            // TrackSelectionOverride; do not dispatch set_subtitle_track(null),
            // which would disable TRACK_TYPE_TEXT including the external track.
            val format = loaded.format
            val id = "lumina-ext:${loaded.displayName}:${loaded.uri.hashCode()}"
            manager.media3Host.setExternalSubtitle(
                uri = Uri.parse(loaded.uri),
                id = id,
                label = loaded.displayName,
                language = loaded.language,
                mimeType = format.mimeType,
            )
        }
        _uiState.update { PlayerStateReducers.onSubtitleLoaded(it, loaded.displayName) }
    }

    fun updateSubtitleStyle(transform: (SubtitleStyle) -> SubtitleStyle) {
        val next = transform(_uiState.value.subtitleStyle).normalized()
        preferences.saveSubtitleStyle(next)
        _uiState.update { it.copy(subtitleStyle = next) }
    }

    fun applySubtitleStylePreset(preset: SubtitleStylePreset) {
        updateSubtitleStyle { preset.style() }
    }

    // ------------------------------------------------------------------
    // P2 shortcuts/screens
    // ------------------------------------------------------------------

    fun setScreen(screen: AppScreen) {
        _uiState.update { it.copy(screen = screen) }
    }

    fun cycleScreen() {
        _uiState.update { it.copy(screen = it.screen.next()) }
    }

    fun toggleQueueScreen() {
        _uiState.update {
            it.copy(screen = if (it.screen == AppScreen.QUEUE) AppScreen.PLAYER else AppScreen.QUEUE)
        }
    }

    fun toggleSettingsScreen() {
        _uiState.update {
            it.copy(screen = if (it.screen == AppScreen.SETTINGS) AppScreen.PLAYER else AppScreen.SETTINGS)
        }
    }

    // ------------------------------------------------------------------
    // W-A2 Android P2: library, history, playlists, favorites, search
    // ------------------------------------------------------------------

    private fun showNotice(keyId: String, arg: String? = null) {
        _uiState.update { P2StateReducers.onNotice(it, keyId, arg) }
    }

    private fun showPlatformNotice(key: PlatformStringKey) {
        _uiState.update { P2StateReducers.onPlatformNotice(it, key) }
    }

    fun dismissP2Notice() {
        _uiState.update { P2StateReducers.onDismissNotice(it) }
    }

    fun setLibraryFilter(value: String) {
        _uiState.update { P2StateReducers.onLibraryFilterChanged(it, value) }
    }

    fun setLibraryKindFilter(kind: LibraryMediaKind?) {
        _uiState.update { P2StateReducers.onLibraryKindFilterChanged(it, kind) }
    }

    fun setHistoryFilter(value: String) {
        _uiState.update { P2StateReducers.onHistoryFilterChanged(it, value) }
    }

    fun setFavoritesFilter(value: String) {
        _uiState.update { P2StateReducers.onFavoritesFilterChanged(it, value) }
    }

    fun setPlaylistFilter(value: String) {
        _uiState.update { P2StateReducers.onPlaylistFilterChanged(it, value) }
    }

    fun setGlobalSearchQuery(value: String) {
        _uiState.update { P2StateReducers.onGlobalSearchQueryChanged(it, value) }
    }

    fun setLibraryViewMode(mode: LibraryViewMode) {
        preferences.saveLibraryViewMode(mode)
        _uiState.update { P2StateReducers.onLibraryViewModeChanged(it, mode) }
    }

    private fun showUnsupportedSource(reason: ScanUnsupportedReason) {
        when (reason) {
            ScanUnsupportedReason.MEDIA_STORE_URI ->
                showPlatformNotice(PlatformStringKey.LIBRARY_UNSUPPORTED_MEDIASTORE)
            ScanUnsupportedReason.SINGLE_DOCUMENT_URI ->
                showPlatformNotice(PlatformStringKey.LIBRARY_UNSUPPORTED_SINGLE_DOCUMENT)
            ScanUnsupportedReason.NETWORK_URI ->
                showPlatformNotice(PlatformStringKey.LIBRARY_UNSUPPORTED_NETWORK)
            ScanUnsupportedReason.INVALID_LOCAL_PATH ->
                showPlatformNotice(PlatformStringKey.LIBRARY_LOCAL_PATH_INVALID)
            ScanUnsupportedReason.BLANK,
            ScanUnsupportedReason.UNSUPPORTED_SCHEME,
            -> showPlatformNotice(PlatformStringKey.LIBRARY_UNSUPPORTED_SOURCE)
        }
    }

    fun onSafTreePicked(uri: Uri) {
        try {
            getApplication<Application>().contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
        } catch (_: Throwable) {
            // Providers that do not offer persistable grants keep the session grant.
        }
        when (val input = LibrarySourceClassifier.classify(uri.toString())) {
            is LibrarySourceInput.SafTree -> startNewFolderScan(
                uri = input.uri,
                kind = LibrarySourceKind.SAF_TREE,
                name = P2ContentRepository.displayNameForUri(input.uri),
            )
            is LibrarySourceInput.LocalPath -> addLocalFolder(input.path)
            is LibrarySourceInput.Unsupported -> showUnsupportedSource(input.reason)
        }
    }

    fun addLocalFolder(path: String) {
        when (val input = LibrarySourceClassifier.classify(path)) {
            is LibrarySourceInput.LocalPath -> {
                val file = java.io.File(input.path)
                if (!file.isDirectory) {
                    showPlatformNotice(PlatformStringKey.LIBRARY_LOCAL_PATH_INVALID)
                    return
                }
                startNewFolderScan(
                    uri = input.path,
                    kind = LibrarySourceKind.LOCAL_PATH,
                    name = file.name.ifBlank { P2ContentRepository.displayNameForUri(input.path) },
                )
            }
            is LibrarySourceInput.SafTree -> startNewFolderScan(
                uri = input.uri,
                kind = LibrarySourceKind.SAF_TREE,
                name = P2ContentRepository.displayNameForUri(input.uri),
            )
            is LibrarySourceInput.Unsupported -> showUnsupportedSource(input.reason)
        }
    }

    private fun startNewFolderScan(
        uri: String,
        kind: LibrarySourceKind,
        name: String,
    ) {
        viewModelScope.launch {
            val folder = withRepository { it.addFolder(uri, name, kind) }
            if (folder == null) {
                showNotice("FolderScanFailed", uri)
                return@launch
            }
            scanFolderNow(folder)
        }
    }

    private suspend fun scanFolderNow(folder: LibraryFolderRecord) {
        withRepository { it.markScanRunning() }
        val result = withContext(Dispatchers.IO) {
            libraryScanner.scan(folder.uri, folder.sourceKind)
        }
        when (result) {
            is LibraryScanResult.Success -> {
                val progress = withRepository {
                    it.applyScan(folder.id, result.items, result.skippedFiles)
                }
                showNotice("FolderScanFinished", progress.importedEntries.toString())
            }
            is LibraryScanResult.Failure -> {
                withRepository { it.markScanFailed(result.message) }
                showNotice("FolderScanFailed", result.message)
            }
        }
    }

    fun rescanFolder(folderId: String) {
        viewModelScope.launch {
            val folder = withRepository {
                it.state.value.folders.firstOrNull { folder -> folder.id == folderId }
            }
            if (folder == null) {
                showNotice("FolderScanFailed", folderId)
                return@launch
            }
            scanFolderNow(folder)
        }
    }

    fun rescanAllFolders() {
        viewModelScope.launch {
            val folders = withRepository { it.state.value.folders }
            if (folders.isEmpty()) {
                showNotice("LibraryNoFolders")
                return@launch
            }
            for (folder in folders) {
                scanFolderNow(folder)
            }
        }
    }

    fun removeLibraryFolder(folderId: String) {
        viewModelScope.launch {
            val removed = withRepository { it.removeFolder(folderId) }
            if (removed) showNotice("OsdLibraryFolderRemoved") else showNotice("FolderScanFailed", folderId)
        }
    }

    fun removeLibraryItem(idOrUri: String) {
        viewModelScope.launch {
            withRepository { it.removeLibraryItem(idOrUri) }
        }
    }

    fun openUri(uri: String) {
        val trimmed = uri.trim()
        if (trimmed.isEmpty()) return
        rememberLastSource(trimmed)
        _uiState.update { it.copy(screen = AppScreen.PLAYER, p2Notice = null) }
        manager.dispatch(BridgeCodec.openSources(listOf(trimmed), enqueue = false))
    }

    fun enqueueUri(uri: String) {
        val trimmed = uri.trim()
        if (trimmed.isEmpty()) return
        manager.dispatch(BridgeCodec.openSources(listOf(trimmed), enqueue = true))
    }

    fun playAllUris(uris: List<String>) {
        val cleaned = uris.map { it.trim() }.filter { it.isNotEmpty() }
        if (cleaned.isEmpty()) {
            showNotice("OsdPlaylistEmpty")
            return
        }
        rememberLastSource(cleaned.first())
        _uiState.update { it.copy(screen = AppScreen.PLAYER, p2Notice = null) }
        manager.dispatch(BridgeCodec.openSources(cleaned, enqueue = false))
    }

    fun playPlaylist(playlistId: String) {
        viewModelScope.launch {
            val playlist = withRepository { it.state.value.playlistById(playlistId) }
            if (playlist == null) {
                showNotice("OsdPlaylistNotFound")
                return@launch
            }
            playAllUris(playlist.entries.map { entry -> entry.uri })
        }
    }

    fun toggleFavorite(uri: String, title: String) {
        val trimmed = uri.trim()
        if (trimmed.isEmpty()) return
        viewModelScope.launch {
            val added = withRepository { it.toggleFavorite(trimmed, title) }
            when (added) {
                true -> showNotice("OsdFavoriteAdded")
                false -> showNotice("OsdFavoriteRemoved")
                null -> showNotice("OsdFavoriteUpdateFailed", trimmed)
            }
        }
    }

    fun toggleCurrentFavorite() {
        val snapshot = _uiState.value.snapshot
        val source = snapshot.source ?: return
        val uri = source.playbackKey() ?: return
        val title = snapshot.title.ifBlank { source.displayName() }
        toggleFavorite(uri, title)
    }

    fun removeFavorite(uri: String) {
        viewModelScope.launch {
            val removed = withRepository { it.removeFavorite(uri) }
            if (removed) showNotice("OsdFavoriteRemoved")
        }
    }

    fun removeHistoryEntry(uriOrId: String) {
        viewModelScope.launch {
            val entry = _uiState.value.content.history.firstOrNull {
                it.id == uriOrId || it.uri == uriOrId
            } ?: withRepository { repo ->
                repo.state.value.history.firstOrNull { it.id == uriOrId || it.uri == uriOrId }
            }
            val removed = withRepository { it.removeHistory(uriOrId) }
            val coreUri = entry?.uri ?: uriOrId.takeIf {
                it.isNotBlank() && !it.startsWith("history:")
            }
            if (!coreUri.isNullOrBlank()) {
                manager.dispatch(BridgeCodec.deleteHistory(coreUri))
            }
            if (removed) showNotice("P2RemoveFromHistory")
        }
    }

    fun clearHistory() {
        viewModelScope.launch {
            withRepository { it.clearHistory() }
            manager.dispatch(BridgeCodec.clearHistory())
            showNotice("P2ClearHistory")
        }
    }

    fun createPlaylist(name: String) {
        viewModelScope.launch {
            val result = withRepository { it.createPlaylist(name) }
            handlePlaylistResult(result, "OsdPlaylistCreated", name, "OsdPlaylistCreateFailed", name)
        }
    }

    fun renamePlaylist(playlistId: String, newName: String) {
        viewModelScope.launch {
            val result = withRepository { it.renamePlaylist(playlistId, newName) }
            handlePlaylistResult(result, "OsdPlaylistRenamed", newName, "OsdPlaylistRenameFailed", newName)
        }
    }

    fun deletePlaylist(playlistId: String) {
        viewModelScope.launch {
            val removed = withRepository { it.deletePlaylist(playlistId) }
            if (removed) showNotice("OsdPlaylistDeleted") else showNotice("OsdPlaylistNotFound")
        }
    }

    fun createPlaylistWithUri(name: String, uri: String) {
        viewModelScope.launch {
            val result = withRepository { repo ->
                when (val created = repo.createPlaylist(name)) {
                    is P2ContentResult.Success -> {
                        when (val added = repo.addUriToPlaylist(created.value.id, uri)) {
                            is P2ContentResult.Success -> added
                            is P2ContentResult.Failure -> added
                        }
                    }
                    is P2ContentResult.Failure -> created
                }
            }
            handlePlaylistResult(result, "OsdPlaylistSaved", name, "OsdPlaylistCreateFailed", name)
        }
    }

    fun addToPlaylist(playlistId: String, uri: String) {
        viewModelScope.launch {
            val result = withRepository { it.addUriToPlaylist(playlistId, uri) }
            handlePlaylistResult(result, "OsdPlaylistItemAdded", null, "OsdPlaylistItemNotFound", null)
        }
    }

    fun removeFromPlaylist(playlistId: String, index: Int) {
        viewModelScope.launch {
            val result = withRepository { it.removePlaylistEntry(playlistId, index) }
            handlePlaylistResult(result, "OsdPlaylistItemRemoved", null, "OsdPlaylistItemNotFound", null)
        }
    }

    fun movePlaylistEntry(playlistId: String, from: Int, to: Int) {
        viewModelScope.launch {
            val result = withRepository { it.movePlaylistEntry(playlistId, from, to) }
            if (result is P2ContentResult.Failure) {
                handlePlaylistResult(result, "OsdPlaylistItemAdded", null, "OsdPlaylistItemNotFound", null)
            }
        }
    }

    fun saveQueueAsPlaylist(name: String) {
        val entries = queuePlaylistEntries()
        if (entries.isEmpty()) {
            showNotice("OsdPlaylistEmpty")
            return
        }
        viewModelScope.launch {
            val result = withRepository { repo ->
                when (val created = repo.createPlaylist(name)) {
                    is P2ContentResult.Success -> {
                        var current = created.value
                        for (entry in entries) {
                            val added = repo.addPlaylistEntry(current.id, entry)
                            if (added is P2ContentResult.Success) current = added.value
                        }
                        P2ContentResult.Success(current)
                    }
                    is P2ContentResult.Failure -> created
                }
            }
            handlePlaylistResult(result, "OsdPlaylistSaved", name, "OsdPlaylistSaveFailed", name)
        }
    }

    fun replacePlaylistWithQueue(playlistId: String) {
        val entries = queuePlaylistEntries()
        if (entries.isEmpty()) {
            showNotice("OsdPlaylistEmpty")
            return
        }
        viewModelScope.launch {
            val result = withRepository { it.replacePlaylistEntries(playlistId, entries) }
            handlePlaylistResult(result, "OsdPlaylistSaved", null, "OsdPlaylistUpdateFailed", playlistId)
        }
    }

    private fun queuePlaylistEntries(): List<PlaylistEntry> {
        val snapshot = _uiState.value.snapshot
        return snapshot.playlist.items.mapNotNull { item ->
            val uri = item.source.playbackKey() ?: return@mapNotNull null
            PlaylistEntry(
                mediaId = uri,
                title = item.title.ifBlank { item.source.displayName() },
                uri = uri,
                durationMs = ((item.duration ?: 0.0).takeIf { it.isFinite() && it > 0.0 } ?: 0.0)
                    .times(1000.0)
                    .toLong(),
            )
        }.distinctBy { it.mediaId }
    }

    fun onM3uFilePicked(uri: Uri) {
        try {
            getApplication<Application>().contentResolver.takePersistableUriPermission(
                uri,
                Intent.FLAG_GRANT_READ_URI_PERMISSION,
            )
        } catch (_: Throwable) {
            // Session grant is sufficient for this one-time import.
        }
        viewModelScope.launch {
            val text = withContext(Dispatchers.IO) {
                runCatching {
                    val bytes = getApplication<Application>().contentResolver
                        .openInputStream(uri)
                        ?.use { it.readBytes() }
                        ?: ByteArray(0)
                    if (bytes.isEmpty()) "" else M3uCodec.decodeBytes(bytes)
                }.getOrDefault("")
            }
            if (text.isBlank()) {
                showPlatformNotice(PlatformStringKey.M3U_IMPORT_FAILED)
                return@launch
            }
            val displayName = withContext(Dispatchers.IO) { queryDisplayName(uri) }
            val playlistName = MediaFileClassifier.titleFromName(
                displayName ?: LuminaStrings.platform(
                    PlatformStringKey.IMPORTED_PLAYLIST,
                    _uiState.value.locale,
                )
            )
            val result = withRepository {
                it.importM3u(playlistName, text, baseDir = null)
            }
            when (result) {
                is P2ContentResult.Success ->
                    showNotice("OsdPlaylistImportedMany", result.value.entries.size.toString())
                is P2ContentResult.Failure -> when (result.error) {
                    P2ContentError.INVALID_M3U ->
                        showPlatformNotice(PlatformStringKey.M3U_IMPORT_FAILED)
                    P2ContentError.EMPTY_NAME -> showNotice("PlaylistNameEmpty")
                    P2ContentError.DUPLICATE_NAME ->
                        showNotice("OsdPlaylistAlreadyExists", playlistName)
                    else -> showNotice("OsdPlaylistCreateFailed", playlistName)
                }
            }
        }
    }

    fun onM3uExportUriPicked(playlistId: String, uri: Uri) {
        viewModelScope.launch {
            val content = withRepository { it.exportM3u(playlistId) }
            if (content == null) {
                showPlatformNotice(PlatformStringKey.M3U_EXPORT_FAILED)
                return@launch
            }
            val exported = withContext(Dispatchers.IO) {
                runCatching {
                    val stream = getApplication<Application>().contentResolver
                        .openOutputStream(uri) ?: return@runCatching false
                    stream.use { output -> output.write(content.toByteArray(Charsets.UTF_8)) }
                    true
                }.getOrDefault(false)
            }
            if (exported) showNotice("PlaylistExported") else showPlatformNotice(PlatformStringKey.M3U_EXPORT_FAILED)
        }
    }

    private fun queryDisplayName(uri: Uri): String? {
        val resolver = getApplication<Application>().contentResolver
        return try {
            resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { cursor ->
                if (cursor.moveToFirst()) {
                    val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                    if (index >= 0) cursor.getString(index) else null
                } else {
                    null
                }
            } ?: uri.lastPathSegment?.substringAfterLast('/')
        } catch (_: Throwable) {
            uri.lastPathSegment?.substringAfterLast('/')
        }
    }

    private fun handlePlaylistResult(
        result: P2ContentResult<Playlist>,
        successKey: String,
        successArg: String?,
        failureKey: String,
        failureArg: String?,
    ) {
        when (result) {
            is P2ContentResult.Success -> {
                val localizedSuccessKey = successKey
                showNotice(localizedSuccessKey, successArg ?: result.value.name)
            }
            is P2ContentResult.Failure -> when (result.error) {
                P2ContentError.EMPTY_NAME -> showNotice("PlaylistNameEmpty")
                P2ContentError.DUPLICATE_NAME -> showNotice("OsdPlaylistAlreadyExists", failureArg)
                P2ContentError.DUPLICATE_ITEM ->
                    showPlatformNotice(PlatformStringKey.PLAYLIST_DUPLICATE_ITEM)
                P2ContentError.INVALID_M3U ->
                    showPlatformNotice(PlatformStringKey.M3U_IMPORT_FAILED)
                P2ContentError.NOT_FOUND -> showNotice(failureKey, failureArg)
            }
        }
    }

    /** Map one pure shortcut action to the existing player actions. */
    fun handleShortcutAction(
        action: ShortcutAction,
        seekDeltaSeconds: Double = 0.0,
        volumeDeltaPercent: Double = 0.0,
    ) {
        when (action) {
            ShortcutAction.TOGGLE_PLAYBACK -> togglePlayback()
            ShortcutAction.SEEK_BACKWARD, ShortcutAction.SEEK_FORWARD ->
                manager.dispatch(BridgeCodec.seekRelative(seekDeltaSeconds))

            ShortcutAction.VOLUME_UP, ShortcutAction.VOLUME_DOWN -> {
                val next = _uiState.value.snapshot.volume + volumeDeltaPercent
                setVolume(next)
            }

            ShortcutAction.TOGGLE_MUTE -> toggleMuted()
            ShortcutAction.TOGGLE_FULLSCREEN -> setFullscreen(!_uiState.value.fullscreen)
            ShortcutAction.TOGGLE_QUEUE -> toggleQueueScreen()
            ShortcutAction.TOGGLE_SETTINGS -> toggleSettingsScreen()
            ShortcutAction.CYCLE_SCREENS -> cycleScreen()
            ShortcutAction.NEXT_TRACK -> next()
            ShortcutAction.PREVIOUS_TRACK -> previous()
            ShortcutAction.BACK_OR_EXIT_FULLSCREEN -> {
                val current = _uiState.value
                when {
                    current.fullscreen -> setFullscreen(false)
                    current.screen != AppScreen.PLAYER -> setScreen(AppScreen.PLAYER)
                }
            }
        }
    }
}
