package io.github.ethanffu.luminaplayer.subtitle

import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class SubtitleDiscoveryTest {
    @Rule
    @JvmField
    val temp = TemporaryFolder()

    private fun buildMediaFolder(): File {
        val dir = temp.newFolder("media")
        listOf(
            "movie.mkv",
            "movie.srt",
            "movie.en.vtt",
            "movie.zh-Hans.ass",
            "movie2.srt",
            "other.en.srt",
            "movie.txt",
            "movie.forced.srt",
        ).forEach { name -> File(dir, name).writeText("fixture") }
        return dir
    }

    @Test
    fun discoversLocalSidecarsScoresLanguageAndIgnoresUnrelatedFiles() {
        val dir = buildMediaFolder()
        val result = SubtitleSidecarScanner.discover(
            MediaSourceInfo(localPath = File(dir, "movie.mkv").absolutePath),
        )
        assertEquals(SubtitleSourceKind.LOCAL_PATH, result.sourceKind)
        assertEquals(SubtitleDiscoveryStatus.FOUND, result.status)
        assertEquals(1, result.scannedDirectories)
        assertTrue(result.validate())
        assertEquals(
            listOf("movie.srt", "movie.en.vtt", "movie.zh-Hans.ass", "movie.forced.srt"),
            result.candidates.map { it.displayName },
        )
        val exact = result.candidates[0]
        assertEquals(100, exact.matchScore)
        assertEquals(SubtitleFormat.SRT, exact.format)
        assertEquals("", exact.language)
        assertTrue(exact.uri.startsWith("file:"))
        assertTrue(exact.sizeBytes > 0L)
        val english = result.candidates.first { it.displayName == "movie.en.vtt" }
        assertEquals("en", english.language)
        assertEquals(90, english.matchScore)
        assertEquals(SubtitleFormat.VTT, english.format)
        val chinese = result.candidates.first { it.displayName == "movie.zh-Hans.ass" }
        assertEquals("zh-Hans", chinese.language)
        assertEquals(SubtitleFormat.ASS, chinese.format)
        val forced = result.candidates.first { it.displayName == "movie.forced.srt" }
        assertEquals("", forced.language)
        assertEquals(80, forced.matchScore)
    }

    @Test
    fun handlesFileUriAndHonestUnsupportedSafNetworkCases() {
        val dir = buildMediaFolder()
        val mediaFile = File(dir, "movie.mkv")
        val fileUriResult = SubtitleSidecarScanner.discover(
            MediaSourceInfo(uri = mediaFile.toURI().toString()),
        )
        assertEquals(SubtitleDiscoveryStatus.FOUND, fileUriResult.status)
        assertEquals(4, fileUriResult.candidates.size)

        val saf = SubtitleSidecarScanner.discover(
            MediaSourceInfo(uri = "content://com.example.documents/document/movie%3A1"),
        )
        assertEquals(SubtitleSourceKind.CONTENT_URI, saf.sourceKind)
        assertEquals(SubtitleDiscoveryStatus.UNSUPPORTED_SAF, saf.status)
        assertTrue(saf.candidates.isEmpty())
        assertEquals(0, saf.scannedDirectories)

        val network = SubtitleSidecarScanner.discover(
            MediaSourceInfo(uri = "https://example.com/movie.mp4"),
        )
        assertEquals(SubtitleSourceKind.NETWORK_URI, network.sourceKind)
        assertEquals(SubtitleDiscoveryStatus.UNSUPPORTED_NETWORK, network.status)

        val none = SubtitleSidecarScanner.discover(null)
        assertEquals(SubtitleDiscoveryStatus.NO_MEDIA, none.status)
        assertEquals(SubtitleSourceKind.NONE, none.sourceKind)
    }

    @Test
    fun missingDirectoryAndNoMatchesReturnNotFound() {
        val missing = SubtitleSidecarScanner.scanLocalPath(
            localPath = File(temp.root, "does-not-exist/movie.mkv").absolutePath,
        )
        assertEquals(SubtitleDiscoveryStatus.NOT_FOUND, missing.status)
        assertEquals(0, missing.scannedDirectories)

        val emptyDir = temp.newFolder("empty-media")
        File(emptyDir, "movie.mkv").writeText("fixture")
        File(emptyDir, "unrelated.srt").writeText("fixture")
        val empty = SubtitleSidecarScanner.scanLocalPath(
            localPath = File(emptyDir, "movie.mkv").absolutePath,
        )
        assertEquals(SubtitleDiscoveryStatus.NOT_FOUND, empty.status)
        assertTrue(empty.candidates.isEmpty())
    }

    @Test
    fun fileUriConversionRoundTripsLocalPathsAndRejectsOtherSchemes() {
        val file = File(temp.root, "movie.en.srt")
        file.writeText("fixture")
        val uri = file.toURI().toString()
        val path = SubtitleSidecarScanner.filePathFromUri(uri)
        assertEquals(file.absolutePath.replace('\\', '/'), path?.replace('\\', '/'))
        assertNull(SubtitleSidecarScanner.filePathFromUri("content://docs/a.srt"))
        assertNull(SubtitleSidecarScanner.filePathFromUri("https://example.com/a.srt"))
        assertNull(SubtitleSidecarScanner.filePathFromUri(null))
        assertEquals("", SubtitleSidecarScanner.extractLanguage("forced"))
        assertEquals("en", SubtitleSidecarScanner.extractLanguage("en.forced"))
        assertFalse(ExternalSubtitleCandidate(uri = "", displayName = "a").validate())
    }
}
