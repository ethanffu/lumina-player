package io.github.ethanffu.luminaplayer.content

import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class ContentRepositoryTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private fun repository(): P2ContentRepository =
        P2ContentRepository(File(temporaryFolder.root, "store/p2_content.json"))

    private fun scanned(
        uri: String,
        title: String,
        kind: LibraryMediaKind = LibraryMediaKind.MOVIE,
        durationMs: Long = 120_000,
    ) = ScannedMedia(
        uri = uri,
        title = title,
        kind = kind,
        sizeBytes = 1_024,
        modifiedUnixMs = 1_700_000_000_000,
        durationMs = durationMs,
        width = if (kind == LibraryMediaKind.AUDIO) null else 1920,
        height = if (kind == LibraryMediaKind.AUDIO) null else 1080,
    )

    private fun <T> value(result: P2ContentResult<T>): T = (result as P2ContentResult.Success).value

    @Test
    fun libraryScanSyncRescanRemoveAndOverlappingFoldersPreserveState() {
        val repo = repository()
        val folderA = repo.addFolder(
            "content://provider/tree/root",
            "Root",
            LibrarySourceKind.SAF_TREE,
            nowMs = 100,
        )!!
        val folderB = repo.addFolder(
            "/sdcard/Movies",
            "Movies",
            LibrarySourceKind.LOCAL_PATH,
            nowMs = 200,
        )!!
        assertEquals(folderA, repo.addFolder(folderA.uri, "Duplicate", LibrarySourceKind.SAF_TREE))

        val progress = repo.applyScan(
            folderA.id,
            listOf(
                scanned("content://provider/doc/movie.mp4", "Movie"),
                scanned("content://provider/doc/song.flac", "Song", LibraryMediaKind.AUDIO, 60_000),
            ),
            skippedFiles = 2,
            nowMs = 1_000,
        )
        assertEquals(LibraryScanStatus.COMPLETED, progress.status)
        assertEquals(2, progress.importedEntries)
        assertEquals(2, progress.skippedFiles)
        val stateAfterScan = repo.state.value
        assertEquals(2, stateAfterScan.library.size)
        assertTrue(stateAfterScan.library.all { folderA.id in it.folderIds })
        assertTrue(stateAfterScan.library.any { it.kind == LibraryMediaKind.AUDIO && it.durationMs == 60_000L })

        // Playback + favorite state survives a rescan that drops "song.flac".
        repo.recordPlayback(
            PlaybackProgressUpdate(
                uri = "content://provider/doc/movie.mp4",
                title = "Movie",
                kind = LibraryMediaKind.MOVIE,
                positionMs = 30_000,
                durationMs = 120_000,
                status = "playing",
            ),
            nowMs = 2_000,
        )
        repo.toggleFavorite("content://provider/doc/movie.mp4", "Movie", nowMs = 2_100)
        repo.applyScan(
            folderA.id,
            listOf(scanned("content://provider/doc/movie.mp4", "Movie Renamed", durationMs = 130_000)),
            nowMs = 3_000,
        )
        var movie = repo.state.value.library.single()
        assertEquals("Movie Renamed", movie.title)
        assertEquals(30_000L, movie.positionMs)
        assertEquals(130_000L, movie.durationMs)
        assertTrue(movie.favorite)
        assertTrue(repo.state.value.history.any { it.uri == movie.uri })

        // Overlapping folder membership keeps shared items until all owners drop them.
        repo.applyScan(folderB.id, listOf(scanned(movie.uri, "Movie Renamed", durationMs = 130_000)), nowMs = 3_100)
        assertEquals(setOf(folderA.id, folderB.id), repo.state.value.library.single().folderIds.toSet())
        repo.removeLibraryItem("missing")
        assertFalse(repo.removeFolder(folderA.id) == false)
        assertEquals(1, repo.state.value.library.size)
        assertTrue(repo.removeFolder(folderB.id))
        assertTrue(repo.state.value.library.isEmpty())
        assertEquals(0, repo.state.value.folders.size)
        assertEquals(LibraryScanStatus.IDLE, repo.state.value.scanProgress.status)
    }

    @Test
    fun scanFailureAndMissingFolderNeverClobberExistingItems() {
        val repo = repository()
        val folder = repo.addFolder("/missing", "Missing", LibrarySourceKind.LOCAL_PATH, nowMs = 10)!!
        repo.applyScan(folder.id, listOf(scanned("/missing/a.mp4", "A")), nowMs = 20)
        val failed = repo.applyScan("no-such-folder", listOf(scanned("/x/b.mp4", "B")), nowMs = 30)
        assertEquals(LibraryScanStatus.FAILED, failed.status)
        assertEquals(1, repo.state.value.library.size)
        assertEquals("A", repo.state.value.library.single().title)
        repo.markScanRunning()
        assertEquals(LibraryScanStatus.RUNNING, repo.state.value.scanProgress.status)
        repo.markScanFailed("provider error")
        assertEquals(LibraryScanStatus.FAILED, repo.state.value.scanProgress.status)
        assertEquals("provider error", repo.state.value.scanProgress.message)
        assertEquals(1, repo.state.value.library.size)
    }

    @Test
    fun historyNewestFirstDeleteClearAndResumeRules() {
        val repo = repository()
        fun update(uri: String, positionMs: Long, durationMs: Long = 120_000, status: String = "playing") =
            PlaybackProgressUpdate(
                uri = uri,
                title = uri.substringAfterLast('/'),
                kind = LibraryMediaKind.MOVIE,
                positionMs = positionMs,
                durationMs = durationMs,
                status = status,
            )

        repo.recordPlayback(update("/m/a.mp4", 0), nowMs = 1_000)
        repo.recordPlayback(update("https://example.com/b.mp4", 2_000), nowMs = 2_000)
        repo.recordPlayback(update("/m/a.mp4", 30_000), nowMs = 3_000)
        var history = repo.state.value.history
        assertEquals(listOf("/m/a.mp4", "https://example.com/b.mp4"), history.map { it.uri })
        assertEquals(2, history.size)
        assertEquals("history:/m/a.mp4", history[0].id)
        assertEquals(30_000L, history[0].positionMs)
        assertEquals(25.0, history[0].progressPercent()!!, 0.0001)

        // First 5s and last 10s are not resumable; history preserves the raw position.
        repo.recordPlayback(update("/m/early.mp4", 4_000), nowMs = 4_000)
        repo.recordPlayback(update("/m/late.mp4", 115_000), nowMs = 5_000)
        repo.recordPlayback(update("/m/done.mp4", 120_000, status = "stopped"), nowMs = 6_000)
        val recent = repo.recentInProgress(limit = 10)
        assertEquals(listOf("/m/a.mp4"), recent.map { it.uri })
        val done = repo.state.value.history.first { it.uri == "/m/done.mp4" }
        assertTrue(done.completed)
        assertEquals(100.0, done.progressPercent()!!, 0.0001)

        assertTrue(repo.removeHistory("/m/early.mp4"))
        assertFalse(repo.removeHistory("/m/early.mp4"))
        assertTrue(repo.state.value.history.none { it.uri == "/m/early.mp4" })
        repo.clearHistory()
        assertTrue(repo.state.value.history.isEmpty())
    }

    @Test
    fun libraryResumeStateUpdatesMatchingEntryAndHonorsCompletion() {
        val repo = repository()
        val folder = repo.addFolder("/lib", "Lib", LibrarySourceKind.LOCAL_PATH, nowMs = 1)!!
        repo.applyScan(folder.id, listOf(scanned("/lib/movie.mp4", "Movie")), nowMs = 2)
        repo.recordPlayback(
            PlaybackProgressUpdate("/lib/movie.mp4", "Movie", LibraryMediaKind.MOVIE, 60_000, 120_000, "playing"),
            nowMs = 100,
        )
        val resumable = repo.state.value.library.single()
        assertEquals(60_000L, resumable.positionMs)
        assertEquals(50.0, resumable.progressPercent()!!, 0.0001)
        assertTrue(resumable.isResumable())
        assertFalse(resumable.isCompleted())

        repo.recordPlayback(
            PlaybackProgressUpdate("/lib/movie.mp4", "Movie", LibraryMediaKind.MOVIE, 119_500, 120_000, "stopped"),
            nowMs = 200,
        )
        val completed = repo.state.value.library.single()
        assertTrue(completed.isCompleted())
        assertFalse(completed.isResumable())
        assertEquals(120_000L, completed.positionMs)
        assertEquals(100.0, completed.progressPercent()!!, 0.0001)
        // Non-library sources update history but do not invent library rows.
        repo.recordPlayback(
            PlaybackProgressUpdate("content://docs/clip.mp4", "Clip", LibraryMediaKind.MOVIE, 10_000, 60_000, "playing"),
            nowMs = 300,
        )
        assertEquals(1, repo.state.value.library.size)
        assertEquals(2, repo.state.value.history.size)
    }

    @Test
    fun playlistsCrudReorderUniqueAndM3uImportExport() {
        val repo = repository()
        assertEquals(P2ContentError.EMPTY_NAME, (repo.createPlaylist("  ") as P2ContentResult.Failure).error)
        val playlist = value(repo.createPlaylist("Favorites", nowMs = 100))
        assertEquals(P2ContentError.DUPLICATE_NAME, (repo.createPlaylist("favorites") as P2ContentResult.Failure).error)

        val folder = repo.addFolder("/lib", "Lib", LibrarySourceKind.LOCAL_PATH, nowMs = 1)!!
        repo.applyScan(
            folder.id,
            listOf(
                scanned("/lib/a.mp4", "A", durationMs = 10_000),
                scanned("/lib/b.mp4", "B", durationMs = 20_000),
                scanned("/lib/c.mp4", "C", durationMs = 30_000),
            ),
            nowMs = 2,
        )
        val first = value(repo.addPlaylistEntry(playlist.id, repo.entryForUri("/lib/a.mp4")!!, nowMs = 110))
        assertEquals(1, first.entries.size)
        assertEquals(P2ContentError.DUPLICATE_ITEM, (repo.addPlaylistEntry(playlist.id, repo.entryForUri("/lib/a.mp4")!!) as P2ContentResult.Failure).error)
        value(repo.addPlaylistEntry(playlist.id, repo.entryForUri("/lib/b.mp4")!!, nowMs = 120))
        val reordered = value(repo.addUriToPlaylist(playlist.id, "/lib/c.mp4", nowMs = 130))
        assertEquals(listOf("A", "B", "C"), reordered.entries.map { it.title })
        assertEquals(listOf("C", "A", "B"), value(repo.movePlaylistEntry(playlist.id, 2, 0)).entries.map { it.title })
        assertEquals(listOf("A", "B"), value(repo.removePlaylistEntry(playlist.id, 0)).entries.map { it.title })
        assertEquals(P2ContentError.NOT_FOUND, (repo.removePlaylistEntry(playlist.id, 9) as P2ContentResult.Failure).error)

        val replaced = value(
            repo.replacePlaylistEntries(
                playlist.id,
                listOf(
                    repo.entryForUri("/lib/c.mp4")!!,
                    repo.entryForUri("/lib/a.mp4")!!,
                ),
                nowMs = 150,
            )
        )
        assertEquals(listOf("C", "A"), replaced.entries.map { it.title })
        assertEquals(
            P2ContentError.DUPLICATE_ITEM,
            (repo.replacePlaylistEntries(playlist.id, listOf(replaced.entries[0], replaced.entries[0])) as P2ContentResult.Failure).error,
        )
        assertEquals(
            P2ContentError.NOT_FOUND,
            (repo.replacePlaylistEntries("missing", emptyList()) as P2ContentResult.Failure).error,
        )
        // Restore [A, B] baseline for the remaining rename/export assertions.
        value(
            repo.replacePlaylistEntries(
                playlist.id,
                listOf(repo.entryForUri("/lib/a.mp4")!!, repo.entryForUri("/lib/b.mp4")!!),
            )
        )

        val renamed = value(repo.renamePlaylist(playlist.id, "Road Trip", nowMs = 200))
        assertEquals("Road Trip", renamed.name)
        assertEquals(
            P2ContentError.DUPLICATE_ITEM,
            (repo.addPlaylistEntry(playlist.id, repo.entryForUri("/lib/a.mp4")!!) as P2ContentResult.Failure).error,
        )
        val duplicateRename = repo.createPlaylist("Other")
        assertTrue(duplicateRename is P2ContentResult.Success)
        assertEquals(
            P2ContentError.DUPLICATE_NAME,
            (repo.renamePlaylist(playlist.id, "Other") as P2ContentResult.Failure).error,
        )
        assertEquals(
            P2ContentError.EMPTY_NAME,
            (repo.renamePlaylist(playlist.id, " ") as P2ContentResult.Failure).error,
        )

        val exported = repo.exportM3u(playlist.id)!!
        assertTrue(exported.startsWith("#EXTM3U"))
        assertTrue(exported.contains("#EXTINF:10,A"))
        assertTrue(exported.contains("/lib/a.mp4"))
        assertNull(repo.exportM3u("missing"))

        assertEquals(
            P2ContentError.INVALID_M3U,
            (repo.importM3u("Broken", "#EXTM3U\n# comments only\n") as P2ContentResult.Failure).error,
        )
        assertEquals(
            P2ContentError.DUPLICATE_NAME,
            (repo.importM3u("Road Trip", exported) as P2ContentResult.Failure).error,
        )
        val imported = value(
            repo.importM3u(
                "Imported",
                "#EXTM3U\n#EXTINF:5,Relative\nclips/rel.mp4\nhttps://example.com/live.m3u8\n",
                baseDir = "/storage/Music",
                nowMs = 300,
            )
        )
        assertEquals(2, imported.entries.size)
        assertEquals("/storage/Music/clips/rel.mp4", imported.entries[0].uri)
        assertEquals("https://example.com/live.m3u8", imported.entries[1].uri)
        assertTrue(repo.deletePlaylist(imported.id))
        assertFalse(repo.deletePlaylist(imported.id))
        assertNull(repo.state.value.playlistById(imported.id))
    }

    @Test
    fun favoritesToggleSyncLibraryAndFilterQuery() {
        val repo = repository()
        val folder = repo.addFolder("/lib", "Lib", LibrarySourceKind.LOCAL_PATH, nowMs = 1)!!
        repo.applyScan(folder.id, listOf(scanned("/lib/movie.mp4", "Movie")), nowMs = 2)
        assertEquals(true, repo.toggleFavorite("/lib/movie.mp4", "Movie", nowMs = 10))
        assertTrue(repo.isFavorite("/lib/movie.mp4"))
        assertTrue(repo.state.value.library.single().favorite)
        assertEquals(1, repo.favorites("movie").size)
        assertEquals(0, repo.favorites("missing").size)
        assertEquals(false, repo.toggleFavorite("/lib/movie.mp4", "Movie", nowMs = 20))
        assertFalse(repo.isFavorite("/lib/movie.mp4"))
        assertFalse(repo.state.value.library.single().favorite)

        repo.toggleFavorite("https://example.com/Song.mp3", "Song", nowMs = 30)
        repo.toggleFavorite("/lib/movie.mp4", "Movie", nowMs = 40)
        assertEquals(listOf("/lib/movie.mp4", "https://example.com/Song.mp3"), repo.favorites().map { it.uri })
        assertEquals(listOf("https://example.com/Song.mp3"), repo.favorites("song").map { it.uri })
        assertTrue(repo.removeFavorite("/lib/movie.mp4"))
        assertFalse(repo.state.value.library.single().favorite)
        assertFalse(repo.removeFavorite("/lib/movie.mp4"))
        assertNull(repo.toggleFavorite("  ", "x"))
    }

    @Test
    fun searchLibraryAndGlobalSearchMergeCategoriesAndRespectLimits() {
        val repo = repository()
        val folder = repo.addFolder("/lib", "Lib", LibrarySourceKind.LOCAL_PATH, nowMs = 1)!!
        repo.applyScan(
            folder.id,
            listOf(
                scanned("/lib/alpha.mp4", "Alpha", durationMs = 10_000),
                scanned("/lib/alphabet.mp4", "Alphabet", durationMs = 20_000),
                scanned("/lib/beta.mp3", "Beta Song", LibraryMediaKind.AUDIO, 30_000),
            ),
            nowMs = 2,
        )
        repo.toggleFavorite("/lib/alpha.mp4", "Alpha", nowMs = 3)
        repo.recordPlayback(
            PlaybackProgressUpdate("/lib/beta.mp3", "Beta Song", LibraryMediaKind.AUDIO, 10_000, 30_000, "playing"),
            nowMs = 4,
        )
        val playlist = value(repo.createPlaylist("Alpha Mix", nowMs = 5))
        value(repo.addPlaylistEntry(playlist.id, repo.entryForUri("/lib/alpha.mp4")!!, nowMs = 6))

        val exact = repo.searchLibrary(SearchQuery(text = "alpha"))
        assertEquals(100, exact.hits.first().score)
        assertEquals(listOf("Alpha", "Alphabet"), exact.hits.map { it.title })
        assertEquals(2, exact.totalMatches)
        val page = repo.searchLibrary(SearchQuery(text = "alpha", limit = 1, offset = 1))
        assertEquals(listOf("Alphabet"), page.hits.map { it.title })
        assertEquals(2, page.totalMatches)
        val favorites = repo.searchLibrary(SearchQuery(text = "", favoritesOnly = true))
        assertEquals(listOf("Alpha"), favorites.hits.map { it.title })
        val audio = repo.searchLibrary(SearchQuery(text = "", kind = LibraryMediaKind.AUDIO))
        assertEquals(listOf("Beta Song"), audio.hits.map { it.title })
        val browse = repo.searchLibrary(SearchQuery(text = "", limit = 0))
        assertEquals(3, browse.hits.size)
        assertEquals(0, repo.searchLibrary(SearchQuery(text = "zzz")).totalMatches)

        assertEquals(3, repo.filteredLibrary("").size)
        assertEquals(1, repo.filteredLibrary("", LibraryMediaKind.AUDIO).size)
        assertEquals(listOf("Alpha", "Alphabet"), repo.filteredLibrary("alpha", LibraryMediaKind.MOVIE).map { it.title })
        assertEquals(listOf("Beta Song"), repo.filteredHistory("beta").map { it.title })
        assertEquals(listOf("Alpha"), repo.favorites("alpha").map { it.title })

        val queue = listOf(
            QueueSearchItem("Alpha Queue", "/queue/alpha.mp4", 5_000),
            QueueSearchItem("Other", "/queue/other.mp4", 5_000),
        )
        val global = repo.globalSearch("alpha", queue)
        assertEquals(
            listOf(
                GlobalSearchCategory.QUEUE,
                GlobalSearchCategory.LIBRARY,
                GlobalSearchCategory.FAVORITES,
                GlobalSearchCategory.SAVED,
            ),
            global.groups.map { it.category },
        )
        assertEquals("Alpha Queue", global.groups.first { it.category == GlobalSearchCategory.QUEUE }.hits.single().title)
        assertEquals(2, global.groups.first { it.category == GlobalSearchCategory.LIBRARY }.hits.size)
        assertEquals("Alpha", global.groups.first { it.category == GlobalSearchCategory.FAVORITES }.hits.single().title)
        // Playlist name matches surface its entries under Saved.
        val saved = global.groups.first { it.category == GlobalSearchCategory.SAVED }.hits.single()
        assertEquals("Alpha", saved.title)
        assertEquals("Alpha Mix", saved.subtitle)
        assertTrue(repo.globalSearch("   ", queue).isEmpty)
        assertTrue(repo.globalSearch("nomatch-anywhere", queue).isEmpty)

        // History category appears when querying a history-only title/URI.
        val historyGlobal = repo.globalSearch("beta", emptyList())
        assertTrue(historyGlobal.groups.any { it.category == GlobalSearchCategory.HISTORY })
        // Per-category limit clamps defensive inputs and stays bounded.
        val limited = repo.globalSearch("alpha", queue, limitPerCategory = 1)
        assertTrue(limited.groups.all { it.hits.size <= 1 })
        val maxed = repo.globalSearch("alpha", queue, limitPerCategory = 10_000)
        assertTrue(maxed.totalMatches > 0)
        // Helper categories expose Prism catalog keys in both locales.
        for (category in GlobalSearchCategory.entries) {
            assertTrue(
                io.github.ethanffu.luminaplayer.i18n.LuminaStrings.hasKey(category.catalogKey)
            )
        }
    }

    @Test
    fun persistenceRoundTripAndCorruptStorageRecovery() {
        val file = File(temporaryFolder.root, "roundtrip/p2_content.json")
        val repo = P2ContentRepository(file)
        val folder = repo.addFolder("content://provider/tree/root", "Root", LibrarySourceKind.SAF_TREE, nowMs = 10)!!
        repo.applyScan(folder.id, listOf(scanned("content://provider/doc/movie.mp4", "Movie")), skippedFiles = 1, nowMs = 20)
        repo.recordPlayback(
            PlaybackProgressUpdate("content://provider/doc/movie.mp4", "Movie", LibraryMediaKind.MOVIE, 30_000, 120_000, "paused"),
            nowMs = 30,
        )
        repo.toggleFavorite("content://provider/doc/movie.mp4", "Movie", nowMs = 40)
        val playlist = value(repo.createPlaylist("List", nowMs = 50))
        value(repo.addUriToPlaylist(playlist.id, "content://provider/doc/movie.mp4", nowMs = 60))

        val reloaded = P2ContentRepository(file)
        val state = reloaded.state.value
        assertEquals(1, state.folders.size)
        assertEquals("Root", state.folders.single().name)
        assertEquals(1, state.library.size)
        assertEquals(30_000L, state.library.single().positionMs)
        assertTrue(state.library.single().favorite)
        assertEquals(1, state.history.size)
        assertEquals(1, state.favorites.size)
        assertEquals(1, state.playlists.size)
        assertEquals("List", state.playlists.single().name)
        assertEquals(1, state.playlists.single().entries.size)
        assertNull(reloaded.persistenceError)

        // Corrupt storage degrades to empty state without throwing.
        file.writeText("{broken-json")
        val corrupted = P2ContentRepository(file)
        assertTrue(corrupted.state.value.library.isEmpty())
        assertTrue(corrupted.state.value.playlists.isEmpty())
        assertTrue(corrupted.state.value.history.isEmpty())
        assertNotNull(corrupted.persistenceError)
        // New mutations still persist cleanly after recovery.
        assertNotNull(corrupted.addFolder("/lib", "Lib", LibrarySourceKind.LOCAL_PATH, nowMs = 100))
        val recovered = P2ContentRepository(file)
        assertEquals(1, recovered.state.value.folders.size)
        assertNull(recovered.persistenceError)
    }
}

class ContentRepositoryP2FixesTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private fun scanned(uri: String, title: String) = ScannedMedia(
        uri = uri,
        title = title,
        kind = LibraryMediaKind.MOVIE,
        sizeBytes = 10,
        modifiedUnixMs = 1,
        durationMs = 120_000,
    )

    @Test
    fun removingOrClearingHistoryResetsAndroidLibraryResumeState() {
        val repo = P2ContentRepository(File(temporaryFolder.root, "history/library.json"))
        val folder = repo.addFolder("/lib", "Lib", LibrarySourceKind.LOCAL_PATH, nowMs = 1)!!
        repo.applyScan(
            folder.id,
            listOf(scanned("/lib/a.mp4", "A"), scanned("/lib/b.mp4", "B")),
            nowMs = 2,
        )
        repo.toggleFavorite("/lib/a.mp4", "A", nowMs = 3)
        repo.recordPlayback(
            PlaybackProgressUpdate("/lib/a.mp4", "A", LibraryMediaKind.MOVIE, 30_000, 120_000, "paused"),
            nowMs = 100,
        )
        repo.recordPlayback(
            PlaybackProgressUpdate("/lib/b.mp4", "B", LibraryMediaKind.MOVIE, 40_000, 120_000, "paused"),
            nowMs = 200,
        )
        val entryA = repo.state.value.history.first { it.uri == "/lib/a.mp4" }
        val entryB = repo.state.value.history.first { it.uri == "/lib/b.mp4" }

        // Removing by history id resolves the URI and resets matching progress.
        assertTrue(repo.removeHistory(entryA.id))
        val afterRemove = repo.state.value
        assertEquals(listOf("/lib/b.mp4"), afterRemove.history.map { it.uri })
        val itemA = afterRemove.library.first { it.uri == "/lib/a.mp4" }
        assertEquals(0L, itemA.positionMs)
        assertEquals(0L, itemA.lastPlayedUnixMs)
        assertFalse(itemA.isResumable())
        assertTrue(itemA.favorite)
        val itemB = afterRemove.library.first { it.uri == "/lib/b.mp4" }
        assertEquals(40_000L, itemB.positionMs)
        assertTrue(itemB.isResumable())

        repo.clearHistory()
        val afterClear = repo.state.value
        assertTrue(afterClear.history.isEmpty())
        assertTrue(afterClear.library.all { it.positionMs == 0L && it.lastPlayedUnixMs == 0L })
        assertTrue(afterClear.library.none { it.isResumable() })
        assertFalse(repo.removeHistory(entryB.id))

        val reloaded = P2ContentRepository(File(temporaryFolder.root, "history/library.json"))
        assertTrue(reloaded.state.value.history.isEmpty())
        assertTrue(reloaded.state.value.library.all { it.positionMs == 0L })
    }

    @Test
    fun persistenceKeepsPreviousDocumentUntilAtomicReplaceSucceeds() {
        val file = File(temporaryFolder.root, "atomic/p2_content.json")
        val repo = P2ContentRepository(file)
        repo.addFolder("/first", "First", LibrarySourceKind.LOCAL_PATH, nowMs = 1)
        assertTrue(file.isFile)
        val firstDocument = file.readText(Charsets.UTF_8)
        assertTrue(firstDocument.contains("/first"))

        // Normal replacement writes temp then replaces while the old target exists.
        val defaultReplacer = repo.fileReplacer
        var sawExistingTarget = false
        repo.fileReplacer = { temp, target ->
            sawExistingTarget = target.isFile
            assertTrue(temp.isFile)
            defaultReplacer(temp, target)
        }
        repo.addFolder("/second", "Second", LibrarySourceKind.LOCAL_PATH, nowMs = 2)
        assertTrue(sawExistingTarget)
        assertNull(repo.persistenceError)
        assertFalse(File(file.parentFile, "${file.name}.tmp").exists())
        val afterSecond = file.readText(Charsets.UTF_8)
        assertTrue(afterSecond.contains("/second"))
        assertFalse(File(file.parentFile, "${file.name}.tmp").exists())
        assertEquals(
            listOf("/first", "/second"),
            P2ContentRepository(file).state.value.folders.map { it.uri },
        )

        // Injected replacement failure leaves the previous document readable.
        repo.fileReplacer = { _, _ -> throw java.io.IOException("injected replace failure") }
        repo.addFolder("/third", "Third", LibrarySourceKind.LOCAL_PATH, nowMs = 3)
        assertTrue(repo.persistenceError?.contains("injected replace failure") == true)
        assertEquals(afterSecond, file.readText(Charsets.UTF_8))
        assertFalse(File(file.parentFile, "${file.name}.tmp").exists())
        val reloadedAfterFailure = P2ContentRepository(file)
        assertEquals(
            listOf("/first", "/second"),
            reloadedAfterFailure.state.value.folders.map { it.uri },
        )
        assertNull(reloadedAfterFailure.persistenceError)

        // Subsequent successful replacement persists the new state normally.
        repo.fileReplacer = defaultReplacer
        repo.addFolder("/fourth", "Fourth", LibrarySourceKind.LOCAL_PATH, nowMs = 4)
        assertNull(repo.persistenceError)
        assertEquals(
            listOf("/first", "/second", "/third", "/fourth"),
            P2ContentRepository(file).state.value.folders.map { it.uri },
        )
        assertFalse(File(file.parentFile, "${file.name}.tmp").exists())
    }
}
