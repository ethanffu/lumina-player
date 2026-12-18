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
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.collect
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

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
)

/**
 * ViewModel/state holder for the P1 Compose player.
 *
 * Translates UI events into bridge action JSON, maps the bridge StateFlow
 * snapshot into [PlayerUiState], persists volume/speed/last source through
 * [PlayerPreferences], and exposes the shared ExoPlayer player for the
 * Media3 `PlayerView` surface.
 */
class PlayerViewModel(application: Application) : AndroidViewModel(application) {
    private val manager = BridgeManager.getInstance(application)
    private val preferences = PlayerPreferences(application)

    /** ExoPlayer shared with MediaSessionService; owned by Media3Host. */
    val player: Player get() = manager.media3Host.player

    private val _uiState = MutableStateFlow(
        PlayerUiState(lastSourceUri = preferences.lastSourceUri())
    )
    val uiState: StateFlow<PlayerUiState> = _uiState.asStateFlow()

    private var appliedStoredPreferences = false
    private var lastViewportWidth = 0
    private var lastViewportHeight = 0

    init {
        viewModelScope.launch {
            manager.state.collect { bridge ->
                _uiState.update { current ->
                    current.copy(
                        snapshot = bridge.snapshot ?: current.snapshot,
                        bridgeAvailable = bridge.available,
                        bridgeInitialized = bridge.initialized,
                        bridgeError = bridge.error,
                        message = bridge.message,
                        bridgeVersion = bridge.bridgeVersion,
                    )
                }
                if (!appliedStoredPreferences && bridge.initialized && bridge.snapshot != null) {
                    appliedStoredPreferences = true
                    applyStoredPreferences()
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
}
