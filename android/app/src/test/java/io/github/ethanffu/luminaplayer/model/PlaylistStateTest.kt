package io.github.ethanffu.luminaplayer.model

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlaylistStateTest {
    private fun item(title: String) = PlaylistItem(
        title = title,
        source = MediaSourceInfo(uri = "content://docs/$title"),
        duration = 10.0,
    )

    @Test
    fun currentIndexAndItemUseCursorSafely() {
        val playlist = PlaylistState(
            items = listOf(item("a.mp4"), item("b.mp4")),
            cursor = 1,
        )
        assertEquals(1, playlist.currentIndex())
        assertEquals("b.mp4", playlist.currentItem()?.title)

        val outOfRange = PlaylistState(items = playlist.items, cursor = 9)
        assertNull(outOfRange.currentIndex())
        assertNull(outOfRange.currentItem())

        val empty = PlaylistState()
        assertNull(empty.currentIndex())
        assertNull(empty.currentItem())
        assertFalse(empty.canGoNext())
        assertFalse(empty.canGoPrevious())
    }

    @Test
    fun navigationRespectsRepeatMode() {
        val items = listOf(item("a"), item("b"))
        val offFirst = PlaylistState(items = items, cursor = 0, repeat = "off")
        assertTrue(offFirst.canGoNext())
        assertTrue(offFirst.canGoPrevious())
        assertFalse(PlaylistState(items = items, cursor = 1, repeat = "off").canGoNext())

        assertTrue(PlaylistState(items = items, cursor = 1, repeat = "repeat_all").canGoNext())
        assertTrue(PlaylistState(items = items, cursor = 1, repeat = "repeat_one").canGoNext())
        assertTrue(PlaylistState(items = items, cursor = 1, repeat = "shuffle").canGoNext())

        val noCursor = PlaylistState(items = items, cursor = null, repeat = "off")
        assertTrue(noCursor.canGoNext())
        assertTrue(noCursor.canGoPrevious())
    }

    @Test
    fun mediaSourceDisplayNameHandlesPathsAndUris() {
        assertEquals("movie.mkv", MediaSourceInfo(localPath = "/storage/movie.mkv").displayName())
        assertEquals(
            "clip.mp4",
            MediaSourceInfo(uri = "https://example.com/media/clip.mp4?token=1").displayName(),
        )
        assertEquals(
            "document",
            MediaSourceInfo(uri = "content://provider/document").displayName(),
        )
        assertEquals("track.mp3", MediaSourceInfo(fileDescriptorName = "track.mp3").displayName())
    }
}
