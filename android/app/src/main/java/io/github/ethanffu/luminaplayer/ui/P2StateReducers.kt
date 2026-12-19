package io.github.ethanffu.luminaplayer.ui

import io.github.ethanffu.luminaplayer.content.FavoriteEntry
import io.github.ethanffu.luminaplayer.content.GlobalSearchResults
import io.github.ethanffu.luminaplayer.content.HistoryEntry
import io.github.ethanffu.luminaplayer.content.KeelP2Limits
import io.github.ethanffu.luminaplayer.content.LibraryItemRecord
import io.github.ethanffu.luminaplayer.content.LibraryMediaKind
import io.github.ethanffu.luminaplayer.content.LibraryViewMode
import io.github.ethanffu.luminaplayer.content.P2ContentState
import io.github.ethanffu.luminaplayer.content.Playlist
import io.github.ethanffu.luminaplayer.content.QueueSearchItem
import io.github.ethanffu.luminaplayer.content.computeGlobalSearch
import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey
import io.github.ethanffu.luminaplayer.model.PlaylistState
import java.util.Locale

/** Localized UI notice: either a Prism shared catalog key or Android platform copy. */
data class P2Notice(
    val keyId: String? = null,
    val platformKey: PlatformStringKey? = null,
    val arg: String? = null,
)

/**
 * Pure P2 content/search UI reducers shared by PlayerViewModel and JVM tests.
 */
object P2StateReducers {
    fun queueSearchItems(playlist: PlaylistState): List<QueueSearchItem> =
        playlist.items.mapNotNull { item ->
            val key = item.source.playbackKey() ?: return@mapNotNull null
            QueueSearchItem(
                title = item.title.ifBlank { item.source.displayName() },
                uri = key,
                durationMs = ((item.duration ?: 0.0).takeIf { it.isFinite() && it > 0.0 } ?: 0.0)
                    .times(1000.0)
                    .toLong(),
            )
        }

    private fun recomputeSearch(state: PlayerUiState): PlayerUiState {
        val query = state.globalSearchQuery
        val results = if (query.isBlank()) {
            GlobalSearchResults()
        } else {
            computeGlobalSearch(
                state = state.content,
                query = query,
                queue = queueSearchItems(state.snapshot.playlist),
                limitPerCategory = KeelP2Limits.DEFAULT_SEARCH_LIMIT,
            )
        }
        return state.copy(globalSearchResults = results)
    }

    fun onContentChanged(state: PlayerUiState, content: P2ContentState): PlayerUiState =
        recomputeSearch(state.copy(content = content))

    fun onBridgeSnapshotChanged(state: PlayerUiState): PlayerUiState =
        recomputeSearch(state)

    fun onLibraryFilterChanged(state: PlayerUiState, value: String): PlayerUiState =
        state.copy(libraryFilter = value)

    fun onLibraryKindFilterChanged(
        state: PlayerUiState,
        kind: LibraryMediaKind?,
    ): PlayerUiState = state.copy(libraryKindFilter = kind)

    fun onHistoryFilterChanged(state: PlayerUiState, value: String): PlayerUiState =
        state.copy(historyFilter = value)

    fun onFavoritesFilterChanged(state: PlayerUiState, value: String): PlayerUiState =
        state.copy(favoritesFilter = value)

    fun onPlaylistFilterChanged(state: PlayerUiState, value: String): PlayerUiState =
        state.copy(playlistFilter = value)

    fun onGlobalSearchQueryChanged(state: PlayerUiState, value: String): PlayerUiState =
        recomputeSearch(state.copy(globalSearchQuery = value))

    fun onLibraryViewModeChanged(state: PlayerUiState, mode: LibraryViewMode): PlayerUiState =
        state.copy(libraryViewMode = mode)

    fun onNotice(state: PlayerUiState, keyId: String, arg: String? = null): PlayerUiState =
        state.copy(p2Notice = P2Notice(keyId = keyId, arg = arg))

    fun onPlatformNotice(state: PlayerUiState, key: PlatformStringKey): PlayerUiState =
        state.copy(p2Notice = P2Notice(platformKey = key))

    fun onDismissNotice(state: PlayerUiState): PlayerUiState =
        state.copy(p2Notice = null)
}

/** Pure selectors for filtered P2 content views (mirrors repository filtering). */
object P2Selectors {
    fun filterLibrary(
        items: List<LibraryItemRecord>,
        text: String,
        kind: LibraryMediaKind? = null,
    ): List<LibraryItemRecord> {
        val needle = text.trim().lowercase(Locale.US)
        return items.filter { item ->
            (kind == null || item.kind == kind) &&
                (needle.isEmpty() ||
                    item.title.lowercase(Locale.US).contains(needle) ||
                    item.uri.lowercase(Locale.US).contains(needle))
        }.sortedWith(compareBy<LibraryItemRecord> { it.title.lowercase(Locale.US) }.thenBy { it.uri })
    }

    fun filterHistory(entries: List<HistoryEntry>, text: String): List<HistoryEntry> {
        val needle = text.trim().lowercase(Locale.US)
        return entries.filter { entry ->
            needle.isEmpty() ||
                entry.title.lowercase(Locale.US).contains(needle) ||
                entry.uri.lowercase(Locale.US).contains(needle)
        }.sortedByDescending { it.playedUnixMs }
    }

    fun filterFavorites(entries: List<FavoriteEntry>, text: String): List<FavoriteEntry> {
        val needle = text.trim().lowercase(Locale.US)
        return entries.filter { entry ->
            needle.isEmpty() ||
                entry.title.lowercase(Locale.US).contains(needle) ||
                entry.uri.lowercase(Locale.US).contains(needle)
        }.sortedByDescending { it.addedUnixMs }
    }

    fun filterPlaylists(playlists: List<Playlist>, text: String): List<Playlist> {
        val needle = text.trim().lowercase(Locale.US)
        if (needle.isEmpty()) return playlists
        return playlists.filter { playlist ->
            playlist.name.lowercase(Locale.US).contains(needle) ||
                playlist.entries.any {
                    it.title.lowercase(Locale.US).contains(needle) ||
                        it.uri.lowercase(Locale.US).contains(needle)
                }
        }
    }
}
