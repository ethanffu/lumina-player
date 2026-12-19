package io.github.ethanffu.luminaplayer.player

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DirectUrlTest {
    @Test
    fun acceptsDirectHttpHttpsMediaAndHlsUrls() {
        assertEquals(
            "https://example.com/movie.mp4",
            DirectUrl.normalize("  https://example.com/movie.mp4  "),
        )
        assertEquals(DirectUrlKind.MEDIA, DirectUrl.kind("http://example.com/movie.mp4"))
        assertEquals(DirectUrlKind.HLS, DirectUrl.kind("https://example.com/live/master.m3u8"))
        assertEquals(
            DirectUrlKind.HLS,
            DirectUrl.kind("https://example.com/live/master.M3U8?token=abc#t=1"),
        )
        assertTrue(DirectUrl.isHls("https://example.com/live/master.m3u8"))
        assertFalse(DirectUrl.isHls("https://example.com/movie.mp4"))
        assertEquals("https://example.com/live/master.m3u8", DirectUrl.normalize("https://example.com/live/master.m3u8"))
        assertTrue(DirectUrl.isValid("https://example.com:8443/hls/live.m3u8"))
    }

    @Test
    fun rejectsBlankNonHttpMalformedAndWhitespaceUrls() {
        for (invalid in listOf(
            "",
            "   ",
            "not a url",
            "ftp://example.com/live.m3u8",
            "rtsp://camera.local/stream",
            "file:///tmp/movie.mp4",
            "content://docs/movie.mp4",
            "https://",
            "http:///only-path",
            "https://example.com/has space.m3u8",
            "https://example.com/line\nbreak.m3u8",
            "javascript:alert(1)",
            "://host/path",
        )) {
            assertNull("must reject $invalid", DirectUrl.normalize(invalid))
            assertFalse(DirectUrl.isValid(invalid))
            assertNull(DirectUrl.kind(invalid))
        }
    }
}
