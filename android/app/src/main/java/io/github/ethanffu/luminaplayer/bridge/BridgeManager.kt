package io.github.ethanffu.luminaplayer.bridge

import android.content.Context
import io.github.ethanffu.luminaplayer.capability.CapabilityState
import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import io.github.ethanffu.luminaplayer.player.Media3Host
import java.io.File
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import kotlinx.coroutines.launch

/** Structured bridge error so the Compose UI can localize it for the active locale. */
data class BridgeError(
    val key: PlatformStringKey,
    val detail: String? = null,
) {
    fun displayText(locale: LuminaLocale): String = when (key) {
        PlatformStringKey.BRIDGE_ERROR_DETAIL,
        PlatformStringKey.BRIDGE_ERROR_INVALID_HOST_OPS,
        PlatformStringKey.BRIDGE_ERROR_INVALID_SNAPSHOT,
        PlatformStringKey.BRIDGE_ERROR_INVALID_EVENTS,
        PlatformStringKey.BRIDGE_ERROR_OPERATION_FAILED,
        -> LuminaStrings.platformFormat(key, locale, detail.orEmpty())

        else -> LuminaStrings.platform(key, locale)
    }
}

/** Application-scoped bridge runtime state consumed by the ViewModel/Compose UI. */
data class BridgeManagerState(
    val available: Boolean = true,
    val initialized: Boolean = false,
    val snapshot: BridgeSnapshot? = null,
    val capabilities: CapabilityState = CapabilityState(),
    val bridgeVersion: String? = null,
    val error: BridgeError? = null,
    val message: String? = null,
)

/**
 * Owns the JNI bridge lifecycle and the background polling ticker.
 *
 * All native calls run on a dedicated single-thread dispatcher; the ticker
 * drains Rust controller events, polls queued `ExoPlayerOp`s and hands them to
 * [Media3Host] on the main thread, and refreshes the Compose snapshot. Host
 * event callbacks from Media3 are routed back to Rust on the same dispatcher
 * so ordering is preserved. A missing native library (`UnsatisfiedLinkError`)
 * is handled as an explicit unavailable state instead of crashing the shell.
 */
class BridgeManager private constructor(context: Context) {
    private val appContext = context.applicationContext

    val media3Host: Media3Host = Media3Host.getInstance(appContext)

    private val bridgeDispatcher = Executors.newSingleThreadExecutor { runnable ->
        Thread(runnable, "lumina-bridge").apply { isDaemon = true }
    }.asCoroutineDispatcher()
    private val scope = CoroutineScope(SupervisorJob() + bridgeDispatcher)

    private val _state = MutableStateFlow(BridgeManagerState())
    val state: StateFlow<BridgeManagerState> = _state.asStateFlow()

    @Volatile
    private var started = false
    private var snapshotDirty = true
    private var tickCount = 0

    init {
        start()
    }

    fun start() {
        if (started) return
        started = true
        media3Host.onHostEvent = { eventJson -> onHostEventFromHost(eventJson) }
        scope.launch { initializeAndRun() }
    }

    /** Clear the latest OSD/notice message shown in the UI. */
    fun clearMessage() {
        _state.update { it.copy(message = null) }
    }

    /** Dispatch one bridge action JSON string; safe to call from the main thread. */
    fun dispatch(actionJson: String) {
        start()
        scope.launch {
            if (!_state.value.initialized) return@launch
            val response = runBridge { LuminaBridge.nativeDispatch(actionJson) }
                ?: return@launch
            handleEventsEnvelope(response)
            pollHostCommandsNow()
            refreshSnapshot()
        }
    }

    private suspend fun initializeAndRun() {
        if (!LuminaBridge.isNativeLibraryLoaded) {
            _state.update {
                it.copy(
                    available = false,
                    initialized = false,
                    error = LuminaBridge.loadError
                        ?.takeIf { detail -> detail.isNotBlank() }
                        ?.let { detail ->
                            BridgeError(PlatformStringKey.BRIDGE_ERROR_DETAIL, detail)
                        }
                        ?: BridgeError(PlatformStringKey.BRIDGE_ERROR_UNAVAILABLE),
                )
            }
            return
        }
        val dataDir = File(appContext.filesDir, "lumina/data")
        val configDir = File(appContext.filesDir, "lumina/config")
        val initRaw = runBridge { LuminaBridge.init(dataDir, configDir) }
            ?: return
        if (initRaw.isBlank()) {
            _state.update {
                it.copy(
                    available = false,
                    initialized = false,
                    error = BridgeError(PlatformStringKey.BRIDGE_ERROR_INVALID_INIT),
                )
            }
            return
        }
        val version = runBridge { LuminaBridge.nativeBridgeVersion() }
        val capabilities = BridgeCodec.parseCapabilityState(initRaw)
        _state.update {
            it.copy(
                available = true,
                initialized = true,
                capabilities = capabilities,
                bridgeVersion = version,
                error = null,
            )
        }
        // Restore the SQLite-backed queue saved by the last session without
        // auto-starting playback; the persisted last source can be resumed
        // from the UI.
        val restored = runBridge {
            LuminaBridge.nativeDispatch(BridgeCodec.restoreSavedQueue())
        }
        if (restored != null) {
            handleEventsEnvelope(restored)
        }
        pollHostCommandsNow()
        refreshSnapshot()

        while (true) {
            tick()
            delay(TICK_INTERVAL_MS)
        }
    }

    private fun tick() {
        if (!_state.value.initialized) return
        tickCount += 1
        val eventsRaw = runBridge { LuminaBridge.nativePollEvents() }
            ?: return
        handleEventsEnvelope(eventsRaw)
        pollHostCommandsNow()
        if (snapshotDirty || tickCount % SNAPSHOT_EVERY_TICKS == 0) {
            snapshotDirty = false
            refreshSnapshot()
        }
    }

    private fun pollHostCommandsNow() {
        if (!_state.value.initialized) return
        val raw = runBridge { LuminaBridge.nativePollHostCommands() }
            ?: return
        val ops = try {
            BridgeCodec.parseHostOps(raw)
        } catch (error: Throwable) {
            _state.update {
                it.copy(
                    error = BridgeError(
                        PlatformStringKey.BRIDGE_ERROR_INVALID_HOST_OPS,
                        error.message ?: error.javaClass.simpleName,
                    )
                )
            }
            return
        }
        if (ops.isNotEmpty()) {
            media3Host.submitOps(ops)
        }
    }

    private fun refreshSnapshot() {
        if (!_state.value.initialized) return
        val raw = runBridge { LuminaBridge.nativeSnapshot() } ?: return
        val snapshot = try {
            BridgeCodec.parseSnapshot(raw)
        } catch (error: Throwable) {
            _state.update {
                it.copy(
                    error = BridgeError(
                        PlatformStringKey.BRIDGE_ERROR_INVALID_SNAPSHOT,
                        error.message ?: error.javaClass.simpleName,
                    )
                )
            }
            return
        }
        _state.update { it.copy(snapshot = snapshot, error = null) }
    }

    private fun onHostEventFromHost(eventJson: String) {
        scope.launch {
            if (!_state.value.initialized) return@launch
            val response = runBridge { LuminaBridge.nativeOnHostEvent(eventJson) }
                ?: return@launch
            handleEventsEnvelope(response)
            snapshotDirty = true
        }
    }

    private fun handleEventsEnvelope(raw: String) {
        val events = try {
            BridgeCodec.parseEvents(raw)
        } catch (error: Throwable) {
            _state.update {
                it.copy(
                    error = BridgeError(
                        PlatformStringKey.BRIDGE_ERROR_INVALID_EVENTS,
                        error.message ?: error.javaClass.simpleName,
                    )
                )
            }
            return
        }
        if (events.isEmpty()) return
        var dirty = false
        var message = _state.value.message
        for (event in events) {
            when (event.event) {
                "state_changed",
                "playlist_changed",
                "history_changed",
                "saved_playlists_changed",
                "library_changed",
                "favorites_changed" -> dirty = true
                "osd",
                "notice",
                "sleep_quit",
                "sleep_suspend",
                "sleep_lock" -> if (!event.text.isNullOrBlank()) message = event.text
            }
        }
        if (dirty) snapshotDirty = true
        if (message != _state.value.message) {
            _state.update { it.copy(message = message) }
        }
    }

    private fun <T> runBridge(block: () -> T): T? {
        return try {
            block()
        } catch (error: Throwable) {
            val detail = error.message?.takeIf { it.isNotBlank() } ?: error.javaClass.simpleName
            if (error is UnsatisfiedLinkError) {
                _state.update {
                    it.copy(
                        available = false,
                        initialized = false,
                        error = BridgeError(PlatformStringKey.BRIDGE_ERROR_DETAIL, detail),
                    )
                }
            } else {
                _state.update {
                    it.copy(
                        error = BridgeError(
                            PlatformStringKey.BRIDGE_ERROR_OPERATION_FAILED,
                            detail,
                        )
                    )
                }
            }
            null
        }
    }

    companion object {
        private const val TICK_INTERVAL_MS = 100L
        private const val SNAPSHOT_EVERY_TICKS = 3

        @Volatile
        private var instance: BridgeManager? = null

        /** Must be called on the main thread after [Media3Host] is initialized. */
        fun getInstance(context: Context): BridgeManager {
            val existing = instance
            if (existing != null) return existing
            return synchronized(this) {
                val created = instance ?: BridgeManager(context.applicationContext).also { instance = it }
                created
            }
        }
    }
}
