package io.github.ethanffu.luminaplayer.ui

import io.github.ethanffu.luminaplayer.content.FavoriteEntry
import io.github.ethanffu.luminaplayer.content.GlobalSearchCategory
import io.github.ethanffu.luminaplayer.content.HistoryEntry
import io.github.ethanffu.luminaplayer.content.LibraryItemRecord
import io.github.ethanffu.luminaplayer.content.LibraryMediaKind
import io.github.ethanffu.luminaplayer.content.LibraryViewMode
import io.github.ethanffu.luminaplayer.content.P2ContentState
import io.github.ethanffu.luminaplayer.content.Playlist
import io.github.ethanffu.luminaplayer.content.PlaylistEntry
import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey
import io.github.ethanffu.luminaplayer.input.AppScreen
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import io.github.ethanffu.luminaplayer.model.PlaylistItem
import io.github.ethanffu.luminaplayer.model.PlaylistState
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class P2StateReducersTest {
    private val content = P2ContentState(
        library = listOf(
            LibraryItemRecord(
                id = "content://docs/alpha.mp4",
                title = "Alpha",
                uri = "content://docs/alpha.mp4",
                kind = LibraryMediaKind.MOVIE,
                durationMs = 120_000,
                positionMs = 30_000,
            ),
            LibraryItemRecord(
                id = "content://docs/song.flac",
                title = "Beta Song",
                uri = "content://docs/song.flac",
                kind = LibraryMediaKind.AUDIO,
                durationMs = 60_000,
                favorite = true,
            ),
        ),
        history = listOf(
            HistoryEntry(
                id = "history:content://docs/alpha.mp4",
                mediaId = "content://docs/alpha.mp4",
                title = "Alpha",
                uri = "content://docs/alpha.mp4",
                playedUnixMs = 2_000,
                positionMs = 30_000,
                durationMs = 120_000,
            ),
            HistoryEntry(
                id = "history:/old/beta.mp4",
                mediaId = "/old/beta.mp4",
                title = "Old Beta",
                uri = "/old/beta.mp4",
                playedUnixMs = 1_000,
                positionMs = 20_000,
                durationMs = 100_000,
            ),
        ),
        favorites = listOf(
            FavoriteEntry("content://docs/song.flac", "Beta Song", "content://docs/song.flac", 10),
            FavoriteEntry("content://docs/alpha.mp4", "Alpha", "content://docs/alpha.mp4", 20),
        ),
        playlists = listOf(
            Playlist(
                id = "p1",
                name = "Road Alpha",
                entries = listOf(
                    PlaylistEntry("content://docs/alpha.mp4", "Alpha", "content://docs/alpha.mp4", 120_000),
                ),
                createdUnixMs = 1,
                updatedUnixMs = 2,
            ),
        ),
    )

    private fun state() = PlayerUiState(
        content = content,
        snapshot = BridgeSnapshot(
            playlist = PlaylistState(
                items = listOf(
                    PlaylistItem(
                        title = "Queue Alpha",
                        source = MediaSourceInfo(uri = "content://queue/alpha.mp4"),
                        duration = 15.0,
                    ),
                    PlaylistItem(
                        title = "Queue Other",
                        source = MediaSourceInfo(localPath = "/queue/other.mp4"),
                        duration = 0.0,
                    ),
                ),
                cursor = 0,
            )
        ),
    )

    @Test
    fun filtersAndSelectorsFilterP2ContentCaseInsensitively() {
        var current = state()
        current = P2StateReducers.onLibraryFilterChanged(current, "ALPHA")
        assertEquals("ALPHA", current.libraryFilter)
        current = P2StateReducers.onLibraryKindFilterChanged(current, LibraryMediaKind.MOVIE)
        assertEquals(LibraryMediaKind.MOVIE, current.libraryKindFilter)
        assertEquals(
            listOf("Alpha"),
            P2Selectors.filterLibrary(current.content.library, current.libraryFilter, current.libraryKindFilter)
                .map { it.title },
        )
        assertEquals(2, P2Selectors.filterLibrary(content.library, "").size)
        assertEquals(
            listOf("Beta Song"),
            P2Selectors.filterLibrary(content.library, "", LibraryMediaKind.AUDIO).map { it.title },
        )

        assertEquals(
            listOf("Alpha", "Old Beta"),
            P2Selectors.filterHistory(content.history, "").map { it.title },
        )
        assertEquals(
            listOf("Old Beta"),
            P2Selectors.filterHistory(content.history, "OLD").map { it.title },
        )
        assertEquals(
            listOf("Beta Song"),
            P2Selectors.filterFavorites(content.favorites, "beta").map { it.title },
        )
        assertEquals(
            listOf("Road Alpha"),
            P2Selectors.filterPlaylists(content.playlists, "alpha").map { it.name },
        )
        assertEquals(
            listOf("Road Alpha"),
            P2Selectors.filterPlaylists(content.playlists, "").map { it.name },
        )

        current = P2StateReducers.onHistoryFilterChanged(current, "old")
        current = P2StateReducers.onFavoritesFilterChanged(current, "beta")
        current = P2StateReducers.onPlaylistFilterChanged(current, "road")
        assertEquals("old", current.historyFilter)
        assertEquals("beta", current.favoritesFilter)
        assertEquals("road", current.playlistFilter)
    }

    @Test
    fun globalSearchMergesQueueContentCategoriesAndRecomputesOnChanges() {
        var current = state()
        assertTrue(current.globalSearchResults.isEmpty)

        current = P2StateReducers.onGlobalSearchQueryChanged(current, "alpha")
        assertEquals("alpha", current.globalSearchQuery)
        assertEquals(
            listOf(
                GlobalSearchCategory.QUEUE,
                GlobalSearchCategory.LIBRARY,
                GlobalSearchCategory.FAVORITES,
                GlobalSearchCategory.HISTORY,
                GlobalSearchCategory.SAVED,
            ),
            current.globalSearchResults.groups.map { it.category },
        )
        assertEquals(
            "Queue Alpha",
            current.globalSearchResults.groups
                .first { it.category == GlobalSearchCategory.QUEUE }
                .hits.single().title,
        )
        assertEquals(
            "Road Alpha",
            current.globalSearchResults.groups
                .first { it.category == GlobalSearchCategory.SAVED }
                .hits.single().subtitle,
        )

        // Changing content recomputes the active query results.
        val updatedContent = content.copy(
            library = content.library + LibraryItemRecord(
                id = "/new/alpha-two.mp4",
                title = "Alpha Two",
                uri = "/new/alpha-two.mp4",
                kind = LibraryMediaKind.MOVIE,
            )
        )
        current = P2StateReducers.onContentChanged(current, updatedContent)
        assertEquals(
            2,
            current.globalSearchResults.groups
                .first { it.category == GlobalSearchCategory.LIBRARY }
                .hits.size,
        )

        // Changing the queue snapshot recomputes queue hits.
        val updatedSnapshot = current.snapshot.copy(
            playlist = current.snapshot.playlist.copy(
                items = current.snapshot.playlist.items + PlaylistItem(
                    title = "Alpha Enqueued",
                    source = MediaSourceInfo(uri = "content://queue/alpha2.mp4"),
                    duration = 1.0,
                )
            )
        )
        current = P2StateReducers.onBridgeSnapshotChanged(current.copy(snapshot = updatedSnapshot))
        assertEquals(
            2,
            current.globalSearchResults.groups
                .first { it.category == GlobalSearchCategory.QUEUE }
                .hits.size,
        )

        current = P2StateReducers.onGlobalSearchQueryChanged(current, "   ")
        assertTrue(current.globalSearchQuery.isBlank())
        assertTrue(current.globalSearchResults.isEmpty)
    }

    @Test
    fun viewModeAndNoticeReducersBehaveConsistently() {
        var current = state()
        assertEquals(LibraryViewMode.GRID, current.libraryViewMode)
        current = P2StateReducers.onLibraryViewModeChanged(current, LibraryViewMode.LIST)
        assertEquals(LibraryViewMode.LIST, current.libraryViewMode)

        current = P2StateReducers.onNotice(current, "FolderScanFinished", "3")
        assertEquals("FolderScanFinished", current.p2Notice?.keyId)
        assertEquals("3", current.p2Notice?.arg)
        assertNull(current.p2Notice?.platformKey)
        current = P2StateReducers.onDismissNotice(current)
        assertNull(current.p2Notice)

        current = P2StateReducers.onPlatformNotice(
            current,
            PlatformStringKey.PLAYLIST_DUPLICATE_ITEM,
        )
        assertNull(current.p2Notice?.keyId)
        assertEquals(PlatformStringKey.PLAYLIST_DUPLICATE_ITEM, current.p2Notice?.platformKey)
        for (key in PlatformStringKey.entries) {
            assertTrue(LuminaStrings.platform(key, LuminaLocale.EN).isNotBlank())
            assertTrue(LuminaStrings.platform(key, LuminaLocale.ZH_CN).isNotBlank())
        }
    }

    @Test
    fun p2ScreensNavigateAndExposeLocalizedCatalogLabels() {
        val names = AppScreen.entries.map { it.name }
        assertTrue(names.containsAll(listOf("PLAYER", "LIBRARY", "HISTORY", "PLAYLISTS", "FAVORITES", "SEARCH", "QUEUE", "SETTINGS")))
        assertEquals(AppScreen.LIBRARY, AppScreen.PLAYER.next())
        assertEquals(AppScreen.PLAYER, AppScreen.SETTINGS.next())
        assertEquals(AppScreen.SETTINGS, AppScreen.QUEUE.next())
        for (screen in AppScreen.entries) {
            assertTrue("missing label key ${screen.labelKey}", LuminaStrings.hasKey(screen.labelKey))
            assertTrue(LuminaStrings.text(screen.labelKey, LuminaLocale.EN).isNotBlank())
            assertTrue(LuminaStrings.text(screen.labelKey, LuminaLocale.ZH_CN).isNotBlank())
        }
        val requiredP2Keys = listOf(
            "P2LibraryScan",
            "P2LibraryScanHint",
            "P2LibraryViewMode",
            "P2ResumeAction",
            "P2ClearHistory",
            "P2ClearHistoryConfirm",
            "P2RemoveFromHistory",
            "P2SearchPlaylistsPlaceholder",
            "LibraryNoFolders",
            "LibraryNoFoldersHint",
            "LibraryNoItems",
            "LibraryNoItemsHint",
            "HistoryEmpty",
            "HistoryEmptyHint",
            "HistoryNoMatches",
            "HistoryNoMatchesHint",
            "FavoritesEmpty",
            "FavoritesEmptyHint",
            "FavoritesNoMatches",
            "FavoritesNoMatchesHint",
            "SavedEmpty",
            "SavedEmptyHint",
            "SavedNewPlaylist",
            "SavedSaveQueue",
            "GlobalSearchTitle",
            "GlobalSearchSubtitle",
            "GlobalSearchPlaceholder",
            "GlobalSearchQueue",
            "GlobalSearchLibrary",
            "GlobalSearchFavorites",
            "GlobalSearchHistory",
            "GlobalSearchSaved",
            "GlobalSearchNoResults",
            "GlobalSearchNoResultsHint",
            "GlobalSearchResults",
            "GlobalSearchEnqueue",
            "PlaylistImport",
            "PlaylistExport",
            "PlaylistExported",
            "QueueReverse",
            "QueueDeduplicate",
            "LibrarySortName",
            "LibrarySortDuration",
            "LibraryViewGrid",
            "LibraryViewList",
            "ProfileRemove",
            "PlayNow",
            "PlayAll",
            "Create",
            "Cancel",
            "Close",
            "Rescan",
            "Scanning",
            "AddFolder",
            "FolderScanFinished",
            "FolderScanFailed",
            "RecentItems",
            "RecentItemsFiltered",
            "HistoryDetailWithDuration",
            "HistoryDetailNoDuration",
            "ItemCountOne",
            "ItemCountMany",
            "LibraryMatchedCount",
            "EmptyPlaylist",
        )
        for (key in requiredP2Keys) {
            assertTrue("missing shared key $key", LuminaStrings.hasKey(key))
            assertTrue(LuminaStrings.text(key, LuminaLocale.EN).isNotBlank())
            assertTrue(LuminaStrings.text(key, LuminaLocale.ZH_CN).isNotBlank())
        }
        assertFalse(LuminaStrings.hasKey("DefinitelyMissingKeyForTest"))
    }
}
