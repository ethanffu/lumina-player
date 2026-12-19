package io.github.ethanffu.luminaplayer.player

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ExternalSubtitleSelectionTest {
    @Test
    fun externalIdsAndTargetLookupPickMatchingTrackAcrossGroups() {
        assertTrue(ExternalSubtitleSelection.isExternalId("lumina-ext:movie.en.srt:1"))
        assertFalse(ExternalSubtitleSelection.isExternalId("embedded:1"))
        assertFalse(ExternalSubtitleSelection.isExternalId(null))
        assertEquals(
            "lumina-ext:movie.en.srt:42",
            ExternalSubtitleSelection.makeId("movie.en.srt", "42"),
        )

        val groups = listOf(
            ExternalSubtitleSelection.TextGroup(listOf("embedded-en", "embedded-zh")),
            ExternalSubtitleSelection.TextGroup(emptyList()), // non-text group placeholder
            ExternalSubtitleSelection.TextGroup(
                listOf("lumina-ext:old.srt:0", "lumina-ext:movie.en.srt:1")
            ),
        )
        assertEquals(
            ExternalSubtitleSelection.Target(groupIndex = 2, trackIndex = 1),
            ExternalSubtitleSelection.findExternalTarget(groups, "lumina-ext:movie.en.srt:1"),
        )
        assertNull(
            ExternalSubtitleSelection.findExternalTarget(groups, "lumina-ext:missing.srt:9")
        )
    }
}
