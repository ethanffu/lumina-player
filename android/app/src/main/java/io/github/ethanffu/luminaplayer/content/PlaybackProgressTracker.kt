package io.github.ethanffu.luminaplayer.content

import kotlin.math.abs

/**
 * Pure throttling/state tracker translating bridge playback snapshots into
 * persisted history/resume updates.
 *
 * Mirrors the core save policy: positions are flushed when the source changes,
 * on state transitions (play/pause/stop) and at most every ~5 seconds while
 * playing. It is deliberately independent of Compose/Android so JVM tests can
 * pin throttling, source-switch flushes and resume positions.
 */
class PlaybackProgressTracker(
    private val saveIntervalMs: Long = ResumeRules.RESUME_SAVE_INTERVAL_MS,
) {
    private data class Tracked(
        val uri: String,
        val title: String,
        val kind: LibraryMediaKind,
        val positionMs: Long,
        val durationMs: Long,
        val status: String,
        val lastSavedPositionMs: Long,
    ) {
        fun toUpdate(): PlaybackProgressUpdate = PlaybackProgressUpdate(
            uri = uri,
            title = title,
            kind = kind,
            positionMs = positionMs,
            durationMs = durationMs,
            status = status,
        )
    }

    private var current: Tracked? = null

    fun reset() {
        current = null
    }

    fun observe(
        uri: String?,
        title: String,
        kind: LibraryMediaKind,
        positionMs: Long,
        durationMs: Long,
        status: String,
    ): List<PlaybackProgressUpdate> {
        val updates = ArrayList<PlaybackProgressUpdate>()
        val normalizedUri = uri?.trim().orEmpty()
        if (normalizedUri.isEmpty()) {
            current?.let { updates.add(it.toUpdate()) }
            current = null
            return updates
        }
        val safeDuration = durationMs.coerceAtLeast(0L)
        val safePosition = ResumeRules.sanitizePosition(positionMs, safeDuration)
        val normalizedStatus = status.trim().lowercase()
        val previous = current
        if (previous != null && previous.uri != normalizedUri) {
            updates.add(previous.toUpdate())
            current = null
        }
        val tracked = current
        if (tracked == null) {
            val fresh = Tracked(
                uri = normalizedUri,
                title = title,
                kind = kind,
                positionMs = safePosition,
                durationMs = safeDuration,
                status = normalizedStatus,
                lastSavedPositionMs = -1L,
            )
            if (shouldRecord(normalizedStatus, safePosition)) {
                current = fresh.copy(lastSavedPositionMs = safePosition)
                updates.add(fresh.toUpdate())
            } else {
                current = fresh
            }
            return updates
        }

        val updated = tracked.copy(
            title = title,
            kind = kind,
            positionMs = safePosition,
            durationMs = safeDuration,
            status = normalizedStatus,
        )
        val statusChanged = tracked.status != normalizedStatus
        val flushStatus = statusChanged &&
            (normalizedStatus == "playing" || normalizedStatus == "paused" || normalizedStatus == "stopped")
        val intervalElapsed = tracked.lastSavedPositionMs < 0L ||
            abs(safePosition - tracked.lastSavedPositionMs) >= saveIntervalMs
        if (flushStatus || intervalElapsed) {
            current = updated.copy(lastSavedPositionMs = safePosition)
            updates.add(updated.toUpdate())
        } else {
            current = updated
        }
        return updates
    }

    private fun shouldRecord(status: String, positionMs: Long): Boolean =
        status == "playing" || status == "paused" || status == "stopped" || positionMs > 0L
}
