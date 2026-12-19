package io.github.ethanffu.luminaplayer.subtitle

import android.content.Context
import android.net.Uri
import androidx.test.core.app.ApplicationProvider
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class AndroidSubtitleRepositoryRobolectricTest {
    @Rule
    @JvmField
    val temp = TemporaryFolder()

    private fun context(): Context = ApplicationProvider.getApplicationContext()

    @Test
    fun loadsPickedFileUriAndParsesCuesThroughRepository() {
        val folder = temp.newFolder("media")
        val subtitle = File(folder, "movie.en.srt")
        subtitle.writeText(
            "1\n00:00:01,000 --> 00:00:03,000\nHello from file\n".trimIndent()
        )
        val repository = AndroidSubtitleRepository(context())
        val loaded = repository.loadPicked(Uri.fromFile(subtitle)).getOrThrow()
        assertEquals("movie.en.srt", loaded.displayName)
        assertEquals(SubtitleFormat.SRT, loaded.format)
        assertEquals("en", loaded.language)
        assertEquals("application/x-subrip", loaded.mimeType)
        assertEquals(1, loaded.document.cues.size)
        assertEquals("Hello from file", loaded.document.cues[0].text)
    }

    @Test
    fun loadsCandidateUriAndReportsFailureForMissingFiles() {
        val folder = temp.newFolder("candidates")
        val subtitle = File(folder, "movie.zh-Hans.vtt")
        subtitle.writeText("WEBVTT\n\n00:00:01.000 --> 00:00:02.000\n你好\n")
        val repository = AndroidSubtitleRepository(context())
        val candidate = ExternalSubtitleCandidate(
            uri = subtitle.toURI().toString(),
            displayName = subtitle.name,
            language = "zh-Hans",
            format = SubtitleFormat.VTT,
            sizeBytes = subtitle.length(),
            matchScore = 90,
        )
        val loaded = repository.loadCandidate(candidate).getOrThrow()
        assertEquals("zh-Hans", loaded.language)
        assertEquals(SubtitleFormat.VTT, loaded.format)
        assertEquals("你好", loaded.document.cues.first().text)

        val missing = ExternalSubtitleCandidate(
            uri = File(folder, "missing.srt").toURI().toString(),
            displayName = "missing.srt",
            format = SubtitleFormat.SRT,
        )
        assertTrue(repository.loadCandidate(missing).isFailure)
    }

    @Test
    fun repositoryDiscoveryReportsSafLimitationAndFindsLocalSidecars() {
        val repository = AndroidSubtitleRepository(context())
        val saf = repository.discover(
            MediaSourceInfo(uri = "content://com.example.documents/document/movie.mp4")
        )
        assertEquals(SubtitleDiscoveryStatus.UNSUPPORTED_SAF, saf.status)
        assertFalse(saf.candidates.isNotEmpty())

        val folder = temp.newFolder("local")
        File(folder, "film.mkv").writeText("media")
        File(folder, "film.srt").writeText("1\n00:00:00,000 --> 00:00:01,000\nHi\n")
        val local = repository.discover(MediaSourceInfo(localPath = File(folder, "film.mkv").absolutePath))
        assertEquals(SubtitleDiscoveryStatus.FOUND, local.status)
        assertEquals(listOf("film.srt"), local.candidates.map { it.displayName })
    }
}
