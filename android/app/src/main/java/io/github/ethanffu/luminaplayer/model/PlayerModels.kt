package io.github.ethanffu.luminaplayer.model

import io.github.ethanffu.luminaplayer.capability.AndroidExemptions
import io.github.ethanffu.luminaplayer.capability.CapabilityState
import io.github.ethanffu.luminaplayer.capability.DegradeDecisionState
import io.github.ethanffu.luminaplayer.capability.ExemptionState
import java.util.Locale

/** Media source projection matching Rust `lumina_core::MediaSource` JSON. */
data class MediaSourceInfo(
    val localPath: String? = null,
    val uri: String? = null,
    val fileDescriptorFd: Int? = null,
    val fileDescriptorName: String? = null,
) {
    fun displayName(): String {
        val path = localPath?.takeIf { it.isNotBlank() }
        if (path != null) {
            val trimmed = path.trimEnd('/')
            return trimmed.substringAfterLast('/').ifBlank { trimmed }
        }
        val rawUri = uri?.takeIf { it.isNotBlank() }
        if (rawUri != null) {
            val withoutQuery = rawUri.substringBefore('?').substringBefore('#').trimEnd('/')
            val segment = withoutQuery.substringAfterLast('/')
            return segment.ifBlank { rawUri }
        }
        return fileDescriptorName?.takeIf { it.isNotBlank() } ?: ""
    }

    /**
     * Stable source key matching core `MediaSource::storage_uri()` for the
     * sources supported by the Android shell (local path or URI).
     */
    fun playbackKey(): String? =
        localPath?.trim()?.takeIf { it.isNotEmpty() }
            ?: uri?.trim()?.takeIf { it.isNotEmpty() }
}

/** Selectable audio/subtitle track reported by the Rust bridge (`TrackInfo`). */
data class TrackInfo(
    val id: Long,
    val trackType: String,
    val title: String? = null,
    val lang: String? = null,
    val codec: String? = null,
    val selected: Boolean = false,
    val external: Boolean = false,
    val externalFilename: String? = null,
    val default: Boolean = false,
) {
    /** Locale-neutral label fragments; UI appends a localized fallback. */
    fun labelParts(): List<String> = listOfNotNull(
        title?.trim()?.takeIf { it.isNotEmpty() },
        lang?.trim()?.takeIf { it.isNotEmpty() },
        codec?.trim()?.takeIf { it.isNotEmpty() },
    )
}

data class ViewportSize(val width: Int = 0, val height: Int = 0)

data class PlaylistItem(
    val title: String,
    val source: MediaSourceInfo,
    val duration: Double?,
)

/** Regional snapshot of the Rust core playlist queue. */
data class PlaylistState(
    val items: List<PlaylistItem> = emptyList(),
    val cursor: Int? = null,
    val repeat: String = "off",
) {
    fun currentIndex(): Int? = cursor?.takeIf { it in items.indices }

    fun currentItem(): PlaylistItem? = currentIndex()?.let { items[it] }

    fun canGoPrevious(): Boolean = items.isNotEmpty()

    fun canGoNext(): Boolean {
        if (items.isEmpty()) return false
        return when (repeat) {
            "repeat_one", "repeat_all", "shuffle" -> true
            else -> {
                val index = currentIndex()
                index == null || index + 1 < items.size
            }
        }
    }
}

data class SnapshotCapabilities(
    val features: List<String> = emptyList(),
    val unknownFeatures: List<String> = emptyList(),
    val hwdecModes: List<String> = emptyList(),
    val volumeMin: Double = 0.0,
    val volumeMax: Double = 100.0,
    val speedMin: Double = 0.25,
    val speedMax: Double = 4.0,
    val revision: Int = 0,
    val parityFeatures: List<String> = emptyList(),
    val p2Platform: Map<String, Boolean> = emptyMap(),
    val exemptions: Map<String, ExemptionState> = AndroidExemptions.defaults,
    val degradeDecisions: List<DegradeDecisionState> = emptyList(),
) {
    fun supports(feature: String): Boolean = features.contains(feature)

    fun paritySupports(feature: String): Boolean = parityFeatures.contains(feature)

    fun toCapabilityState(): CapabilityState = CapabilityState(
        features = features,
        unknownFeatures = unknownFeatures,
        hwdecModes = hwdecModes,
        volumeMin = volumeMin,
        volumeMax = volumeMax,
        speedMin = speedMin,
        speedMax = speedMax,
        revision = revision,
        parityFeatures = parityFeatures,
        p2Platform = p2Platform,
        exemptions = exemptions,
        degradeDecisions = degradeDecisions,
    )
}

/** Serializable projection of `lumina_backend_android::BridgeSnapshot`. */
data class BridgeSnapshot(
    val status: String = "idle",
    val source: MediaSourceInfo? = null,
    val title: String = "",
    val position: Double = 0.0,
    val duration: Double = 0.0,
    val volume: Double = 100.0,
    val muted: Boolean = false,
    val speed: Double = 1.0,
    val buffering: Boolean = false,
    val bufferingPercent: Int? = null,
    val audioTracks: List<TrackInfo> = emptyList(),
    val subtitleTracks: List<TrackInfo> = emptyList(),
    val activeAudioTrack: Long? = null,
    val activeSubtitleTrack: Long? = null,
    val subtitleVisible: Boolean = true,
    val hwdecRequested: String = "auto-safe",
    val hwdecInUse: String? = null,
    val capabilities: SnapshotCapabilities = SnapshotCapabilities(),
    val viewport: ViewportSize = ViewportSize(),
    val playlist: PlaylistState = PlaylistState(),
) {
    val hasMedia: Boolean get() = source != null
}

/** One action/OSD event returned by `nativeDispatch`/`nativePollEvents`. */
data class BridgeEvent(
    val event: String,
    val kind: String? = null,
    val text: String? = null,
)

/** Core `SubtitleConfig` fields forwarded by the `update_subtitle_style` host op. */
data class CoreSubtitleStyleOp(
    val scale: Double = 1.0,
    val pos: Int = 100,
    val color: String = "#FFFFFF",
    val borderSize: Double = 2.5,
    val borderColor: String = "#CC000000",
    val bgOpacity: Double = 0.0,
    val bold: Boolean = false,
)

/** One `ExoPlayerOp` polled from Rust and executed by the Kotlin Media3Host. */
data class HostOp(
    val seq: Long,
    val generation: Long,
    val op: String,
    val source: MediaSourceInfo? = null,
    val startPositionSecs: Double? = null,
    val positionSecs: Double = 0.0,
    val volumePercent: Double = 100.0,
    val muted: Boolean = false,
    val speed: Double = 1.0,
    val trackId: Long? = null,
    val path: String? = null,
    val subtitleStyle: CoreSubtitleStyleOp? = null,
)

/** Pure playback time/speed formatting helpers shared by UI and unit tests. */
object PlayerTime {
    fun formatTime(seconds: Double): String {
        val total = if (seconds.isFinite() && seconds > 0.0) seconds.toLong() else 0L
        val hours = total / 3600
        val minutes = (total % 3600) / 60
        val secs = total % 60
        return if (hours > 0) {
            String.format(Locale.US, "%02d:%02d:%02d", hours, minutes, secs)
        } else {
            String.format(Locale.US, "%02d:%02d", minutes, secs)
        }
    }

    fun formatSpeedNumber(speed: Double): String {
        val safe = if (speed.isFinite() && speed > 0.0) speed else 1.0
        val rounded = Math.round(safe * 100.0) / 100.0
        val text = String.format(Locale.US, "%.2f", rounded).trimEnd('0')
        return if (text.endsWith('.')) "${text}0" else text
    }

    fun clampVolumePercent(volume: Double): Int {
        val safe = if (volume.isFinite()) volume else 100.0
        return safe.coerceIn(0.0, 100.0).let { Math.round(it).toInt() }
    }
}
