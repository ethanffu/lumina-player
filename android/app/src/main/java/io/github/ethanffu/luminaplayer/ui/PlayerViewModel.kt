package io.github.ethanffu.luminaplayer.ui

import android.app.Application
import android.content.Intent
import android.net.Uri
import androidx.lifecycle.AndroidViewModel
import androidx.lifecycle.viewModelScope
import androidx.media3.common.Player
import io.github.ethanffu.luminaplayer.bridge.BridgeCodec
import io.github.ethanffu.luminaplayer.bridge.BridgeManager
import io.github.ethanffu.luminaplayer.bridge.PlayerPreferences
import io.github.ethanffu.luminaplayer.capability.CapabilityState
import io.github.ethanffu.luminaplayer.i18n.LanguagePreference
import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey
import io.github.ethanffu.luminaplayer.i18n.resolveLuminaLocale
import io.github.ethanffu.luminaplayer.input.AppScreen
import io.github.ethanffu.luminaplayer.input.ShortcutAction
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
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
import kotlinx.coroutines.Dispatchers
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
    val bridgeError: String? = null,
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
        )
    )
    val uiState: StateFlow<PlayerUiState> = _uiState.asStateFlow()

    private var appliedStoredPreferences = false
    private var lastViewportWidth = 0
    private var lastViewportHeight = 0
    private var lastDiscoverySourceKey: String? = null

    init {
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
        val url = rawUrl.trim()
        if (url.isEmpty()) return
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
