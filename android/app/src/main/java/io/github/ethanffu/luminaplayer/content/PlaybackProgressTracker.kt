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
        val hasSaved: Boolean,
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
            current?.takeIf { it.hasSaved }?.let { updates.add(it.toUpdate()) }
            current = null
            return updates
        }
        val safeDuration = durationMs.coerceAtLeast(0L)
        val safePosition = ResumeRules.sanitizePosition(positionMs, safeDuration)
        val normalizedStatus = status.trim().lowercase()
        val previous = current
        if (previous != null && previous.uri != normalizedUri) {
            if (previous.hasSaved) updates.add(previous.toUpdate())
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
                hasSaved = false,
            )
            if (shouldRecord(normalizedStatus, safePosition)) {
                current = fresh.copy(lastSavedPositionMs = safePosition, hasSaved = true)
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
        val intervalElapsed = tracked.hasSaved &&
            abs(safePosition - tracked.lastSavedPositionMs) >= saveIntervalMs
        if (flushStatus || intervalElapsed) {
            current = updated.copy(lastSavedPositionMs = safePosition, hasSaved = true)
            updates.add(updated.toUpdate())
        } else {
            current = updated
        }
        return updates
    }

    /**
     * Pure conversion from bridge snapshot fields to tracker observations.
     * Keeps sanitization/kind/title fallback and throttling testable on the JVM
     * without Android or the ViewModel.
     */
    fun observeSnapshot(
        key: String?,
        title: String,
        fallbackDisplayName: String,
        existingKind: LibraryMediaKind?,
        positionSeconds: Double,
        durationSeconds: Double,
        status: String,
    ): List<PlaybackProgressUpdate> {
        val effectiveTitle = title.trim().ifBlank { fallbackDisplayName.trim() }
        val kind = MediaFileClassifier.classifyFileName(effectiveTitle)
            ?: MediaFileClassifier.classifyFileName(key.orEmpty())
            ?: existingKind
            ?: LibraryMediaKind.OTHER
        val positionMs = ((positionSeconds.takeIf { it.isFinite() && it > 0.0 } ?: 0.0) * 1000.0).toLong()
        val durationMs = ((durationSeconds.takeIf { it.isFinite() && it > 0.0 } ?: 0.0) * 1000.0).toLong()
        return observe(key, effectiveTitle, kind, positionMs, durationMs, status)
    }

    private fun shouldRecord(status: String, positionMs: Long): Boolean =
        status == "playing" || status == "paused" || status == "stopped" || positionMs > 0L
}
