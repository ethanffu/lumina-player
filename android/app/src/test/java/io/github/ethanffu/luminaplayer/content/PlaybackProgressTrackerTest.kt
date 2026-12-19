package io.github.ethanffu.luminaplayer.content

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaybackProgressTrackerTest {
    private fun observe(
        tracker: PlaybackProgressTracker,
        uri: String?,
        title: String = "Movie",
        kind: LibraryMediaKind = LibraryMediaKind.MOVIE,
        positionMs: Long,
        durationMs: Long = 120_000,
        status: String = "playing",
    ) = tracker.observe(uri, title, kind, positionMs, durationMs, status)

    @Test
    fun recordsStartThenThrottlesUntilPositionIntervalOrStateChange() {
        val tracker = PlaybackProgressTracker(saveIntervalMs = 5_000)
        // Loading at zero is not persisted until playback actually starts.
        assertTrue(observe(tracker, "/m/a.mp4", positionMs = 0, status = "loading").isEmpty())
        val start = observe(tracker, "/m/a.mp4", positionMs = 0, status = "playing")
        assertEquals(1, start.size)
        assertEquals(0L, start.single().positionMs)
        assertEquals("playing", start.single().status)

        // Same position/state is throttled.
        assertTrue(observe(tracker, "/m/a.mp4", positionMs = 2_000, status = "playing").isEmpty())
        assertTrue(observe(tracker, "/m/a.mp4", positionMs = 4_999, status = "playing").isEmpty())

        // Crossing the 5 second delta flushes the latest sample.
        val interval = observe(tracker, "/m/a.mp4", positionMs = 5_000, status = "playing")
        assertEquals(1, interval.size)
        assertEquals(5_000L, interval.single().positionMs)

        // Pausing flushes even when the interval has not elapsed.
        val paused = observe(tracker, "/m/a.mp4", positionMs = 7_500, status = "paused")
        assertEquals(1, paused.size)
        assertEquals("paused", paused.single().status)
        assertEquals(7_500L, paused.single().positionMs)

        // Repeated paused snapshots stay throttled.
        assertTrue(observe(tracker, "/m/a.mp4", positionMs = 7_500, status = "paused").isEmpty())

        // Stop transition flushes final state.
        val stopped = observe(tracker, "/m/a.mp4", positionMs = 7_800, status = "stopped")
        assertEquals(1, stopped.size)
        assertEquals("stopped", stopped.single().status)
        assertEquals(7_800L, stopped.single().positionMs)
    }

    @Test
    fun sourceSwitchFlushesPreviousItemBeforeRecordingNewItem() {
        val tracker = PlaybackProgressTracker()
        val first = observe(tracker, "content://docs/one.mp4", title = "One", positionMs = 30_000)
        assertEquals(1, first.size)
        assertTrue(observe(tracker, "content://docs/one.mp4", title = "One", positionMs = 31_000).isEmpty())

        val updates = observe(
            tracker,
            "content://docs/two.mp4",
            title = "Two",
            kind = LibraryMediaKind.AUDIO,
            positionMs = 0,
            durationMs = 60_000,
            status = "playing",
        )
        assertEquals(2, updates.size)
        assertEquals("content://docs/one.mp4", updates[0].uri)
        assertEquals(31_000L, updates[0].positionMs)
        assertEquals("content://docs/two.mp4", updates[1].uri)
        assertEquals(LibraryMediaKind.AUDIO, updates[1].kind)
        assertEquals(0L, updates[1].positionMs)
    }

    @Test
    fun resetAndNullSourceFlushWithoutDuplicating() {
        val tracker = PlaybackProgressTracker()
        assertTrue(observe(tracker, "/m/a.mp4", positionMs = 10_000).isNotEmpty())
        val cleared = observe(tracker, null, positionMs = 0, durationMs = 0, status = "idle")
        assertEquals(1, cleared.size)
        assertEquals("/m/a.mp4", cleared.single().uri)
        assertEquals(10_000L, cleared.single().positionMs)
        assertTrue(observe(tracker, null, positionMs = 0, durationMs = 0, status = "idle").isEmpty())

        observe(tracker, "/m/b.mp4", positionMs = 6_000)
        tracker.reset()
        val fresh = observe(tracker, "/m/b.mp4", positionMs = 6_000)
        assertEquals(1, fresh.size)
        assertEquals(6_000L, fresh.single().positionMs)
    }

    @Test
    fun clampsPositionsToDurationAndSanitizesNegativeValues() {
        val tracker = PlaybackProgressTracker()
        val update = observe(tracker, "/m/a.mp4", positionMs = 200_000, durationMs = 120_000).single()
        assertEquals(120_000L, update.positionMs)
        assertEquals(120_000L, update.durationMs)

        val negative = observe(tracker, "/m/b.mp4", positionMs = -500, durationMs = -10).last()
        assertEquals(0L, negative.positionMs)
        assertEquals(0L, negative.durationMs)
    }
}

class PlaybackProgressTrackerFixesTest {
    @Test
    fun repeatedLoadingAtZeroNeverEmitsUntilPlaybackStarts() {
        val tracker = PlaybackProgressTracker()
        assertTrue(tracker.observe("/m/a.mp4", "Movie", LibraryMediaKind.MOVIE, 0, 120_000, "loading").isEmpty())
        assertTrue(tracker.observe("/m/a.mp4", "Movie", LibraryMediaKind.MOVIE, 0, 120_000, "loading").isEmpty())
        assertTrue(tracker.observe("/m/a.mp4", "Movie", LibraryMediaKind.MOVIE, 0, 120_000, "loading").isEmpty())

        val started = tracker.observe("/m/a.mp4", "Movie", LibraryMediaKind.MOVIE, 0, 120_000, "playing")
        assertEquals(1, started.size)
        assertEquals("playing", started.single().status)
        assertEquals(0L, started.single().positionMs)

        // A never-recorded loading source switching away emits nothing either.
        val neverPlayed = PlaybackProgressTracker()
        assertTrue(neverPlayed.observe("/m/b.mp4", "B", LibraryMediaKind.MOVIE, 0, 10_000, "loading").isEmpty())
        assertTrue(neverPlayed.observe("/m/c.mp4", "C", LibraryMediaKind.MOVIE, 0, 10_000, "loading").isEmpty())
        val onlyStarted = neverPlayed.observe("/m/c.mp4", "C", LibraryMediaKind.MOVIE, 0, 10_000, "playing")
        assertEquals(1, onlyStarted.size)
        assertEquals("/m/c.mp4", onlyStarted.single().uri)
    }

    @Test
    fun observeSnapshotConvertsTitleKindPositionAndSanitizesInvalidValues() {
        val tracker = PlaybackProgressTracker()
        assertTrue(
            tracker.observeSnapshot(
                key = "content://docs/song.flac",
                title = "",
                fallbackDisplayName = "song.flac",
                existingKind = null,
                positionSeconds = Double.NaN,
                durationSeconds = -5.0,
                status = "loading",
            ).isEmpty()
        )
        assertTrue(
            tracker.observeSnapshot(
                key = "content://docs/song.flac",
                title = "",
                fallbackDisplayName = "song.flac",
                existingKind = null,
                positionSeconds = 0.0,
                durationSeconds = 0.0,
                status = "loading",
            ).isEmpty()
        )
        val playing = tracker.observeSnapshot(
            key = "content://docs/song.flac",
            title = "",
            fallbackDisplayName = "song.flac",
            existingKind = null,
            positionSeconds = 30.0,
            durationSeconds = 120.0,
            status = "playing",
        ).single()
        assertEquals("content://docs/song.flac", playing.uri)
        assertEquals("song.flac", playing.title)
        assertEquals(LibraryMediaKind.AUDIO, playing.kind)
        assertEquals(30_000L, playing.positionMs)
        assertEquals(120_000L, playing.durationMs)
        assertEquals("playing", playing.status)

        val existing = PlaybackProgressTracker().observeSnapshot(
            key = "/lib/unknown.bin",
            title = "Custom Episode Title",
            fallbackDisplayName = "",
            existingKind = LibraryMediaKind.EPISODE,
            positionSeconds = 1.25,
            durationSeconds = 10.0,
            status = "playing",
        ).single()
        assertEquals("Custom Episode Title", existing.title)
        assertEquals(LibraryMediaKind.EPISODE, existing.kind)
        assertEquals(1_250L, existing.positionMs)
    }
}
