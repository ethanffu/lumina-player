package io.github.ethanffu.luminaplayer.player

import android.app.Application
import android.net.Uri
import android.os.Looper
import androidx.media3.common.C
import androidx.media3.common.Format
import androidx.media3.common.MimeTypes
import androidx.media3.common.TrackGroup
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.exoplayer.hls.HlsMediaSource
import androidx.media3.exoplayer.source.DefaultMediaSourceFactory
import androidx.test.core.app.ApplicationProvider
import io.github.ethanffu.luminaplayer.model.HostOp
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class Media3HostRobolectricTest {
    private fun context(): Application = ApplicationProvider.getApplicationContext()

    @Test
    fun externalSubtitleConfigurationDefaultsSelectionAndMetadataDistinguishesLocalVsSaf() {
        val context = context()
        val file = File(context.cacheDir, "movie.en.srt")
        file.writeText("1\n00:00:01,000 --> 00:00:02,000\nHello\n")
        val localUri = Uri.fromFile(file)
        val config = Media3Host.buildExternalSubtitleConfiguration(
            uri = localUri,
            id = "lumina-ext:movie.en.srt:1",
            label = "movie.en.srt",
            language = "en",
            mimeType = "application/x-subrip",
        )
        assertEquals(localUri, config.uri)
        assertEquals("lumina-ext:movie.en.srt:1", config.id)
        assertEquals("movie.en.srt", config.label)
        assertEquals("en", config.language)
        assertEquals("application/x-subrip", config.mimeType)
        assertTrue(
            "external subtitle attachment must be marked default/selectable",
            (config.selectionFlags and C.SELECTION_FLAG_DEFAULT) != 0,
        )
    }

    @Test
    fun hostAttachesSelectableExternalTracksAndExportsLocalFilenameOnly() {
        val context = context()
        val host = Media3Host.createForTest(context)
        try {
            host.setSourceForTest(Uri.parse("https://example.com/movie.mp4"))
            val localFile = File(context.cacheDir, "movie.en.srt")
            localFile.writeText("1\n00:00:01,000 --> 00:00:02,000\nHello\n")
            host.setExternalSubtitle(
                uri = Uri.fromFile(localFile),
                id = "lumina-ext:movie.en.srt:1",
                label = "movie.en.srt",
                language = "en",
                mimeType = "application/x-subrip",
            )
            shadowOf(Looper.getMainLooper()).idle()
            val configsAfterLocal = host.player.currentMediaItem
                ?.localConfiguration
                ?.subtitleConfigurations
                .orEmpty()
            assertEquals(1, configsAfterLocal.size)
            val localConfig = configsAfterLocal.first()
            assertEquals("lumina-ext:movie.en.srt:1", localConfig.id)
            assertTrue((localConfig.selectionFlags and C.SELECTION_FLAG_DEFAULT) != 0)
            assertEquals(
                localFile.absolutePath,
                host.externalFilenameForIdForTest(localConfig.id),
            )
            assertEquals(
                "lumina-ext:movie.en.srt:1",
                host.pendingExternalSelectionIdForTest(),
            )

            host.setExternalSubtitle(
                uri = Uri.parse("content://com.example.documents/document/sub.srt"),
                id = "lumina-ext:sub.srt:2",
                label = "sub.srt",
                language = "zh",
                mimeType = "application/x-subrip",
            )
            shadowOf(Looper.getMainLooper()).idle()
            val configsAfterSaf = host.player.currentMediaItem
                ?.localConfiguration
                ?.subtitleConfigurations
                .orEmpty()
            assertEquals(2, configsAfterSaf.size)
            assertTrue(configsAfterSaf.all { (it.selectionFlags and C.SELECTION_FLAG_DEFAULT) != 0 })
            // SAF content:// subtitles have no filesystem PathBuf for core external_filename.
            assertNull(host.externalFilenameForIdForTest("lumina-ext:sub.srt:2"))
            assertEquals("lumina-ext:sub.srt:2", host.pendingExternalSelectionIdForTest())
        } finally {
            host.submitOps(
                listOf(HostOp(seq = 99, generation = 1, op = "release"))
            )
            shadowOf(Looper.getMainLooper()).idle()
        }
    }

    @Test
    fun attachedExternalSubtitleProducesTextOverrideWithoutDisablingTextTracks() {
        val context = context()
        val host = Media3Host.createForTest(context)
        try {
            host.setSourceForTest(Uri.parse("https://example.com/movie.mp4"))
            host.setExternalSubtitle(
                uri = Uri.parse("content://com.example.documents/document/movie.en.srt"),
                id = "lumina-ext:movie.en.srt:1",
                label = "movie.en.srt",
                language = "en",
                mimeType = "application/x-subrip",
            )
            shadowOf(Looper.getMainLooper()).idle()

            val embeddedGroup = TrackGroup(
                "embedded",
                Format.Builder()
                    .setId("embedded-en")
                    .setSampleMimeType("text/vtt")
                    .setSelectionFlags(C.SELECTION_FLAG_DEFAULT)
                    .build(),
            )
            val externalGroup = TrackGroup(
                "external",
                Format.Builder()
                    .setId("lumina-ext:movie.en.srt:1")
                    .setLabel("movie.en.srt")
                    .setLanguage("en")
                    .setSampleMimeType("application/x-subrip")
                    .setSelectionFlags(C.SELECTION_FLAG_DEFAULT)
                    .build(),
            )
            val tracks = Tracks(
                listOf(
                    Tracks.Group(
                        embeddedGroup,
                        false,
                        intArrayOf(C.FORMAT_HANDLED),
                        booleanArrayOf(true),
                    ),
                    Tracks.Group(
                        externalGroup,
                        false,
                        intArrayOf(C.FORMAT_HANDLED),
                        booleanArrayOf(false),
                    ),
                )
            )
            // Seed an old embedded text override; applying the external track
            // selection must clear it and override to the external group with
            // text selection enabled (not disabled).
            host.player.trackSelectionParameters = host.player.trackSelectionParameters
                .buildUpon()
                .addOverride(TrackSelectionOverride(embeddedGroup, 0))
                .build()
            host.applyExternalSelectionForTest(tracks)

            val parameters = host.player.trackSelectionParameters
            assertFalse(parameters.disabledTrackTypes.contains(C.TRACK_TYPE_TEXT))
            assertNull(parameters.overrides[embeddedGroup])
            val override = parameters.overrides[externalGroup]
            assertNotNull(override)
            assertEquals(listOf(0), override!!.trackIndices)
            assertNull(host.pendingExternalSelectionIdForTest())
        } finally {
            host.submitOps(listOf(HostOp(seq = 99, generation = 1, op = "release")))
            shadowOf(Looper.getMainLooper()).idle()
        }
    }

    @Test
    fun hlsModuleBuildsHlsMediaSourceForM3u8Urls() {
        val context = context()
        val hlsItem = Media3Host.buildMediaItemFor(
            uri = Uri.parse("https://example.com/live/master.m3u8?token=abc"),
            title = "Live",
            subtitleConfigurations = emptyList(),
        )
        assertEquals(MimeTypes.APPLICATION_M3U8, hlsItem.localConfiguration?.mimeType)
        val source = DefaultMediaSourceFactory(context).createMediaSource(hlsItem)
        assertTrue("m3u8 URL must resolve through the Media3 HLS module", source is HlsMediaSource)

        val mp4Item = Media3Host.buildMediaItemFor(
            uri = Uri.parse("https://example.com/movie.mp4"),
            title = "Movie",
            subtitleConfigurations = emptyList(),
        )
        assertNull(mp4Item.localConfiguration?.mimeType)
    }

    @Test
    fun hostLoadsHlsUrlValidatesSeekAndRejectsUnsupportedUrls() {
        val context = context()
        val host = Media3Host.createForTest(context)
        val events = mutableListOf<String>()
        host.onHostEvent = { json -> events.add(json) }
        try {
            val hlsUri = "https://example.com/live/master.m3u8?token=abc"
            host.submitOps(
                listOf(
                    HostOp(
                        seq = 1,
                        generation = 1,
                        op = "load",
                        source = MediaSourceInfo(uri = hlsUri),
                    ),
                    HostOp(
                        seq = 2,
                        generation = 1,
                        op = "seek",
                        positionSecs = 42.5,
                    ),
                )
            )
            shadowOf(Looper.getMainLooper()).idle()
            val item = host.player.currentMediaItem
            assertNotNull(item)
            assertEquals(Uri.parse(hlsUri), item!!.localConfiguration?.uri)
            assertEquals(MimeTypes.APPLICATION_M3U8, item.localConfiguration?.mimeType)
            assertTrue(
                "seek on the loaded HLS item must succeed",
                events.any { json ->
                    json.contains("\"type\":\"command_result\"") &&
                        json.contains("\"seq\":2") &&
                        json.contains("\"ok\":true")
                },
            )

            events.clear()
            host.submitOps(
                listOf(
                    HostOp(
                        seq = 3,
                        generation = 2,
                        op = "load",
                        source = MediaSourceInfo(uri = "ftp://example.com/live.m3u8"),
                    )
                )
            )
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(
                "non-http(s) URLs must be rejected",
                events.any { json ->
                    json.contains("\"seq\":3") &&
                        json.contains("\"ok\":false") &&
                        json.contains("unsupported URI scheme")
                },
            )

            events.clear()
            host.submitOps(
                listOf(
                    HostOp(
                        seq = 4,
                        generation = 3,
                        op = "load",
                        source = MediaSourceInfo(uri = "https://"),
                    )
                )
            )
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue(
                "malformed http(s) URLs must be rejected",
                events.any { json ->
                    json.contains("\"seq\":4") &&
                        json.contains("\"ok\":false") &&
                        json.contains("invalid http(s) URL")
                },
            )
        } finally {
            host.submitOps(listOf(HostOp(seq = 99, generation = 4, op = "release")))
            shadowOf(Looper.getMainLooper()).idle()
        }
    }

    @Test
    fun hostOpAddsExternalSubtitleUsingDefaultSelectionAndLocalPath() {
        val context = context()
        val host = Media3Host.createForTest(context)
        try {
            host.setSourceForTest(Uri.parse("file:///tmp/movie.mkv"))
            val localFile = File(context.cacheDir, "sidecar.zh-Hans.ass")
            localFile.writeText("[Events]\n")
            host.submitOps(
                listOf(
                    HostOp(
                        seq = 2,
                        generation = 1,
                        op = "add_external_subtitle",
                        path = localFile.absolutePath,
                    )
                )
            )
            shadowOf(Looper.getMainLooper()).idle()
            val configs = host.player.currentMediaItem
                ?.localConfiguration
                ?.subtitleConfigurations
                .orEmpty()
            assertEquals(1, configs.size)
            val config = configs.first()
            assertNotNull(config.id)
            assertTrue(config.id!!.startsWith(ExternalSubtitleSelection.ID_PREFIX))
            assertEquals("sidecar.zh-Hans.ass", config.label)
            assertEquals("text/x-ssa", config.mimeType)
            assertTrue((config.selectionFlags and C.SELECTION_FLAG_DEFAULT) != 0)
            assertEquals(localFile.absolutePath, host.externalFilenameForIdForTest(config.id))
        } finally {
            host.submitOps(listOf(HostOp(seq = 99, generation = 1, op = "release")))
            shadowOf(Looper.getMainLooper()).idle()
        }
    }
}
