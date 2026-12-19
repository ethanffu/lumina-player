package io.github.ethanffu.luminaplayer.content

import java.io.File
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class KeelP2ModelsTest {
    @Test
    fun libraryModelsValidateAndExposeResumeHelpers() {
        assertEquals(LibraryMediaKind.OTHER, LibraryMediaKind.fromWire(""))
        assertEquals(LibraryMediaKind.MOVIE, LibraryMediaKind.fromWire("VIDEO"))
        assertEquals(LibraryMediaKind.EPISODE, LibraryMediaKind.fromWire("series"))
        assertEquals(LibraryMediaKind.AUDIO, LibraryMediaKind.fromWire("music"))
        for (kind in LibraryMediaKind.entries) {
            assertEquals(kind, LibraryMediaKind.fromWire(kind.wire))
        }

        val entry = LibraryEntry(
            id = "media-1",
            title = "Sample",
            uri = "content://docs/sample.mp4",
            kind = LibraryMediaKind.MOVIE,
            durationMs = 120_000,
            positionMs = 30_000,
            lastPlayedUnixMs = 1_700_000_000_000,
            addedUnixMs = 1_600_000_000_000,
            favorite = true,
        )
        assertNull(entry.validate())
        assertTrue(entry.isResumable())
        assertEquals(25.0, entry.progressPercent()!!, 0.0001)
        val resume = entry.resumePoint()
        assertNotNull(resume)
        assertEquals("media-1", resume!!.mediaId)
        assertEquals(30_000, resume.positionMs)
        assertFalse(resume.completed)
        assertTrue(resume.isInProgress())
        assertNull(resume.validate())

        val unknownDuration = entry.copy(durationMs = 0, positionMs = 999_999)
        assertNull(unknownDuration.validate())
        assertTrue(unknownDuration.isResumable())
        assertNull(unknownDuration.progressPercent())

        val finished = LibraryResumePoint(
            mediaId = "media-1",
            positionMs = 120_000,
            durationMs = 120_000,
            updatedUnixMs = 1,
            completed = true,
        )
        assertFalse(finished.isInProgress())
        assertEquals(100.0, finished.progressPercent()!!, 0.0001)
        assertEquals("position_ms", entry.copy(positionMs = 200_000).validate())
        assertEquals("id", entry.copy(id = " ").validate())
        assertEquals("title", entry.copy(title = "").validate())
        assertEquals("uri", entry.copy(uri = "").validate())
        assertEquals("media_id", finished.copy(mediaId = "").validate())

        val scan = LibraryScanProgress(
            status = LibraryScanStatus.RUNNING,
            totalFiles = 100,
            scannedFiles = 25,
            importedEntries = 20,
            skippedFiles = 3,
            failedFiles = 2,
        )
        assertNull(scan.validate())
        assertEquals(25.0, scan.progressPercent()!!, 0.0001)
        assertFalse(scan.isTerminal)
        assertTrue(LibraryScanStatus.COMPLETED.isTerminal)
        assertTrue(LibraryScanStatus.FAILED.isTerminal)
        assertTrue(LibraryScanStatus.CANCELLED.isTerminal)
        assertFalse(LibraryScanStatus.PAUSED.isTerminal)
        assertEquals("scanned_files", scan.copy(scannedFiles = 101).validate())
        assertEquals(LibraryScanStatus.IDLE, LibraryScanStatus.fromWire("bogus"))
        for (status in LibraryScanStatus.entries) {
            assertEquals(status, LibraryScanStatus.fromWire(status.wire))
        }
    }

    @Test
    fun historyPlaylistFavoriteAndSearchModelsValidate() {
        val history = HistoryEntry(
            id = "hist-1",
            mediaId = "media-1",
            title = "Sample",
            uri = "https://example.invalid/sample.m3u8",
            playedUnixMs = 1_700_000_000_000,
            positionMs = 50_000,
            durationMs = 200_000,
            completed = false,
        )
        assertNull(history.validate())
        assertEquals(25.0, history.progressPercent()!!, 0.0001)
        assertTrue(history.isResumable())
        assertFalse(history.copy(positionMs = 197_000).isResumable())
        assertEquals("position_ms", history.copy(positionMs = 200_001).validate())
        assertEquals("id", history.copy(id = "").validate())
        assertEquals("media_id", history.copy(mediaId = "").validate())
        assertEquals("title", history.copy(title = "").validate())
        assertEquals("uri", history.copy(uri = "").validate())

        val entry = PlaylistEntry(mediaId = "m1", title = "One", uri = "/a.mp4", durationMs = 1_000)
        assertNull(entry.validate())
        val playlist = Playlist(
            id = "p1",
            name = "Favorites",
            entries = listOf(entry),
            createdUnixMs = 100,
            updatedUnixMs = 200,
        )
        assertNull(playlist.validate())
        assertEquals(1, playlist.len())
        assertFalse(playlist.isEmpty())
        assertEquals("entries.media_id", playlist.copy(entries = listOf(entry, entry)).validate())
        assertEquals("updated_unix_ms", playlist.copy(createdUnixMs = 200, updatedUnixMs = 100).validate())
        assertEquals("name", playlist.copy(name = " ").validate())
        assertEquals("media_id", entry.copy(mediaId = "").validate())

        val favorite = FavoriteEntry(
            mediaId = "m1",
            title = "One",
            uri = "/a.mp4",
            addedUnixMs = 1_700_000_000_000,
        )
        assertNull(favorite.validate())
        assertEquals("title", favorite.copy(title = " ").validate())
        assertEquals("uri", favorite.copy(uri = "").validate())

        val defaultQuery = SearchQuery()
        assertTrue(defaultQuery.isBrowseQuery())
        assertEquals(KeelP2Limits.DEFAULT_SEARCH_LIMIT, defaultQuery.effectiveLimit())
        assertNull(defaultQuery.validate())
        val query = SearchQuery(
            text = "  My Film  ",
            kind = LibraryMediaKind.EPISODE,
            favoritesOnly = true,
            limit = 0,
            offset = 10,
        )
        assertEquals("my film", query.normalizedText())
        assertFalse(query.isBrowseQuery())
        assertEquals(KeelP2Limits.DEFAULT_SEARCH_LIMIT, query.effectiveLimit())
        assertNull(query.validate())
        val oversized = query.copy(limit = KeelP2Limits.MAX_SEARCH_LIMIT + 1)
        assertEquals("limit", oversized.validate())
        assertEquals(KeelP2Limits.MAX_SEARCH_LIMIT, oversized.effectiveLimit())
        assertEquals("offset", query.copy(offset = -1).validate())

        val hit = SearchHit(
            mediaId = "m1",
            title = "One",
            uri = "/a.mp4",
            kind = LibraryMediaKind.EPISODE,
            score = 42,
        )
        assertNull(hit.validate())
        assertNull(SearchResultSet(listOf(hit), totalMatches = 10).validate())
        assertNull(SearchResultSet().validate())
        assertEquals("total_matches", SearchResultSet(listOf(hit), totalMatches = 0).validate())
        assertEquals("media_id", SearchResultSet(listOf(SearchHit()), totalMatches = 1).validate())
    }

    @Test
    fun resumeRulesMatchLinuxCoreBoundaries() {
        assertNull(ResumeRules.resumeDecisionMs(0, 120_000))
        assertNull(ResumeRules.resumeDecisionMs(4_999, 120_000))
        assertEquals(5_000L, ResumeRules.resumeDecisionMs(5_000, 120_000))
        assertEquals(110_000L, ResumeRules.resumeDecisionMs(110_000, 120_000))
        assertNull(ResumeRules.resumeDecisionMs(110_001, 120_000))
        assertNull(ResumeRules.resumeDecisionMs(119_000, 120_000))
        assertNull(ResumeRules.resumeDecisionMs(6_000, 14_000))
        assertEquals(5_000L, ResumeRules.resumeDecisionMs(5_000, 15_000))
        assertEquals(30_000L, ResumeRules.resumeDecisionMs(30_000, 0))
        assertNull(ResumeRules.resumeDecisionMs(1_000, 0))
        assertEquals(25.0, ResumeRules.progressPercent(50, 200)!!, 0.0001)
        assertNull(ResumeRules.progressPercent(50, 0))
        assertEquals(100.0, ResumeRules.progressPercent(500, 200)!!, 0.0001)
        assertEquals(120_000L, ResumeRules.sanitizePosition(130_000, 120_000))
        assertEquals(0L, ResumeRules.sanitizePosition(-5, 120_000))
        assertTrue(ResumeRules.isCompleted(119_500, 120_000))
        assertFalse(ResumeRules.isCompleted(100_000, 120_000))
    }

    @Test
    fun mediaClassificationAndSourceClassifierHandleSafLocalAndMediastoreHonestly() {
        assertEquals(LibraryMediaKind.MOVIE, MediaFileClassifier.classifyFileName("movie.MP4"))
        assertEquals(LibraryMediaKind.EPISODE, MediaFileClassifier.classifyFileName("Show.S01E02.mkv"))
        assertEquals(LibraryMediaKind.AUDIO, MediaFileClassifier.classifyFileName("song.flac"))
        assertNull(MediaFileClassifier.classifyFileName("notes.txt"))
        assertEquals(LibraryMediaKind.MOVIE, MediaFileClassifier.classify("track", "video/mp4"))
        assertEquals(LibraryMediaKind.AUDIO, MediaFileClassifier.classify("track", "audio/mpeg"))
        assertEquals("movie", MediaFileClassifier.titleFromName("movie.mp4"))
        assertEquals("Show.S01E02", MediaFileClassifier.titleFromName("Show.S01E02.mkv"))

        val tree = LibrarySourceClassifier.classify(
            "content://com.android.externalstorage.documents/tree/primary%3AMovies"
        )
        assertEquals(
            LibrarySourceInput.SafTree(
                "content://com.android.externalstorage.documents/tree/primary%3AMovies"
            ),
            tree,
        )
        assertEquals(
            LibrarySourceInput.Unsupported(ScanUnsupportedReason.SINGLE_DOCUMENT_URI),
            LibrarySourceClassifier.classify("content://com.android.externalstorage.documents/document/primary%3AMovies%2Fclip.mp4"),
        )
        assertEquals(
            LibrarySourceInput.Unsupported(ScanUnsupportedReason.MEDIA_STORE_URI),
            LibrarySourceClassifier.classify("content://media/external/video/media/42"),
        )
        assertEquals(
            LibrarySourceInput.Unsupported(ScanUnsupportedReason.NETWORK_URI),
            LibrarySourceClassifier.classify("https://example.com/media"),
        )
        assertEquals(
            LibrarySourceInput.LocalPath("/sdcard/Movies"),
            LibrarySourceClassifier.classify("/sdcard/Movies"),
        )
        assertEquals(
            LibrarySourceInput.LocalPath("/tmp/My Movies"),
            LibrarySourceClassifier.classify("file:///tmp/My%20Movies"),
        )
        assertEquals(
            LibrarySourceInput.Unsupported(ScanUnsupportedReason.INVALID_LOCAL_PATH),
            LibrarySourceClassifier.classify("relative/path"),
        )
        assertEquals(
            LibrarySourceInput.Unsupported(ScanUnsupportedReason.BLANK),
            LibrarySourceClassifier.classify("   "),
        )
        assertEquals(
            LibrarySourceInput.Unsupported(ScanUnsupportedReason.UNSUPPORTED_SCHEME),
            LibrarySourceClassifier.classify("ftp://example.com/a.mp4"),
        )
    }

    @Test
    fun m3uCodecParsesAndFormatsRoundTripWithRelativePathsAndBom() {
        val content = "\uFEFF#EXTM3U\r\n" +
            "# comment\r\n" +
            "#EXTINF:120.5,My Movie\r\n" +
            "content://docs/movie.mp4\r\n" +
            "#EXTINF:-1,Relative Song\r\n" +
            "tracks/song.mp3\r\n" +
            "#EXTINF:0,Duplicate\r\n" +
            "content://docs/movie.mp4\r\n" +
            "#EXTINF:5,NoSeparator\r\n" +
            "https://example.com/clip.webm\r\n"
        val entries = M3uCodec.parse(content, baseDir = "/storage/emulated/0/Music/")
        assertEquals(3, entries.size)
        assertEquals("My Movie", entries[0].title)
        assertEquals(120_500, entries[0].durationMs)
        assertEquals("content://docs/movie.mp4", entries[0].uri)
        assertEquals("Relative Song", entries[1].title)
        assertEquals("/storage/emulated/0/Music/tracks/song.mp3", entries[1].uri)
        assertEquals("NoSeparator", entries[2].title)
        assertEquals(5_000, entries[2].durationMs)
        assertTrue(M3uCodec.parse("#EXTM3U\n# only comments\n").isEmpty())

        val formatted = M3uCodec.format(entries, "Road Trip")
        assertTrue(formatted.startsWith("#EXTM3U\n#PLAYLIST:Road Trip\n"))
        val reparsed = M3uCodec.parse(formatted)
        assertEquals(entries.size, reparsed.size)
        for (index in entries.indices) {
            assertEquals(entries[index].uri, reparsed[index].uri)
            assertEquals(entries[index].title, reparsed[index].title)
            assertEquals(entries[index].durationMs, reparsed[index].durationMs)
        }
    }

    @Test
    fun keelJsonCodecMatchesSharedSchemaPropertyNames() {
        val schemaFile = findRepoFile("crates/lumina-mobile-core/docs/mobile-p2p3-ffi-schema.json")
        val schema = JSONObject(schemaFile.readText(Charsets.UTF_8))
        val defs = schema.getJSONObject("\$defs")

        fun schemaKeys(name: String): Set<String> =
            defs.getJSONObject(name).getJSONObject("properties").keys().asSequence().toSet()

        fun objectKeys(obj: JSONObject): Set<String> =
            obj.keys().asSequence().toSet()

        val library = LibraryEntry(
            id = "m1",
            title = "Movie",
            uri = "content://docs/movie.mp4",
            kind = LibraryMediaKind.MOVIE,
            durationMs = 1000,
            positionMs = 500,
            lastPlayedUnixMs = 10,
            addedUnixMs = 5,
            favorite = true,
        )
        assertEquals(schemaKeys("LibraryEntry"), objectKeys(KeelP2Json.libraryEntryToJson(library)))
        val parsedLibrary = KeelP2Json.libraryEntryFromJson(KeelP2Json.libraryEntryToJson(library))
        assertEquals(library, parsedLibrary)

        val history = HistoryEntry(
            id = "h1",
            mediaId = "m1",
            title = "Movie",
            uri = "content://docs/movie.mp4",
            playedUnixMs = 10,
            positionMs = 500,
            durationMs = 1000,
            completed = false,
        )
        assertEquals(schemaKeys("HistoryEntry"), objectKeys(KeelP2Json.historyEntryToJson(history)))
        assertEquals(history, KeelP2Json.historyEntryFromJson(KeelP2Json.historyEntryToJson(history)))

        val playlist = Playlist(
            id = "p1",
            name = "List",
            entries = listOf(PlaylistEntry("m1", "Movie", "content://docs/movie.mp4", 1000)),
            createdUnixMs = 5,
            updatedUnixMs = 10,
        )
        val playlistJson = KeelP2Json.playlistToJson(playlist)
        assertEquals(schemaKeys("Playlist"), objectKeys(playlistJson))
        val entryJson = playlistJson.getJSONArray("entries").getJSONObject(0)
        assertEquals(schemaKeys("PlaylistEntry"), objectKeys(entryJson))
        assertEquals(playlist, KeelP2Json.playlistFromJson(playlistJson))

        val favorite = FavoriteEntry("m1", "Movie", "content://docs/movie.mp4", 10)
        assertEquals(schemaKeys("FavoriteEntry"), objectKeys(KeelP2Json.favoriteToJson(favorite)))
        assertEquals(favorite, KeelP2Json.favoriteFromJson(KeelP2Json.favoriteToJson(favorite)))
    }

    private fun findRepoFile(relative: String): File {
        var current: File? = File(System.getProperty("user.dir")).absoluteFile
        var depth = 0
        while (current != null && depth < 8) {
            val candidate = File(current, relative)
            if (candidate.isFile) return candidate
            current = current.parentFile
            depth += 1
        }
        throw AssertionError("repository file not found: $relative")
    }
}

class M3uEncodingTest {
    @Test
    fun decodeBytesHandlesUtf8BomUtf16AndGbkFallback() {
        val text = "#EXTM3U\n#EXTINF:10,你好\ncontent://docs/a.mp4\n"
        assertEquals(text, M3uCodec.decodeBytes(text.toByteArray(Charsets.UTF_8)))

        val utf8Bom = byteArrayOf(0xEF.toByte(), 0xBB.toByte(), 0xBF.toByte()) +
            text.toByteArray(Charsets.UTF_8)
        assertEquals(text, M3uCodec.decodeBytes(utf8Bom))

        val utf16Le = byteArrayOf(0xFF.toByte(), 0xFE.toByte()) +
            text.toByteArray(Charsets.UTF_16LE)
        assertEquals(text, M3uCodec.decodeBytes(utf16Le))
        assertEquals("你好", M3uCodec.parse(M3uCodec.decodeBytes(utf16Le)).single().title)

        val utf16Be = byteArrayOf(0xFE.toByte(), 0xFF.toByte()) +
            text.toByteArray(Charsets.UTF_16BE)
        assertEquals(text, M3uCodec.decodeBytes(utf16Be))
        assertEquals("你好", M3uCodec.parse(M3uCodec.decodeBytes(utf16Be)).single().title)

        val gbkPrefix = "#EXTM3U\n#EXTINF:10,".toByteArray(Charsets.US_ASCII)
        val gbkSuffix = "\ncontent://docs/gbk.mp4\n".toByteArray(Charsets.UTF_8)
        val gbk = gbkPrefix + byteArrayOf(0xC4.toByte(), 0xE3.toByte(), 0xBA.toByte(), 0xC3.toByte()) + gbkSuffix
        val decodedGbk = M3uCodec.decodeBytes(gbk)
        assertTrue(decodedGbk.contains("你好"))
        val entries = M3uCodec.parse(decodedGbk)
        assertEquals(1, entries.size)
        assertEquals("你好", entries.single().title)
        assertEquals("content://docs/gbk.mp4", entries.single().uri)
    }
}
