package io.github.ethanffu.luminaplayer.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import io.github.ethanffu.luminaplayer.content.FavoriteEntry
import io.github.ethanffu.luminaplayer.content.GlobalSearchHit
import io.github.ethanffu.luminaplayer.content.HistoryEntry
import io.github.ethanffu.luminaplayer.content.LibraryFolderRecord
import io.github.ethanffu.luminaplayer.content.LibraryItemRecord
import io.github.ethanffu.luminaplayer.content.LibraryMediaKind
import io.github.ethanffu.luminaplayer.content.LibraryScanProgress
import io.github.ethanffu.luminaplayer.content.LibraryScanStatus
import io.github.ethanffu.luminaplayer.content.LibraryViewMode
import io.github.ethanffu.luminaplayer.content.Playlist
import io.github.ethanffu.luminaplayer.content.PlaylistEntry
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import io.github.ethanffu.luminaplayer.model.PlayerTime

/** Callbacks for Android P2 content screens, wired by MainActivity to PlayerViewModel. */
data class P2Actions(
    val onAddSafFolder: () -> Unit = {},
    val onAddLocalFolder: (String) -> Unit = {},
    val onRescanFolder: (String) -> Unit = {},
    val onRescanAll: () -> Unit = {},
    val onRemoveFolder: (String) -> Unit = {},
    val onRemoveLibraryItem: (String) -> Unit = {},
    val onOpenUri: (String) -> Unit = {},
    val onEnqueueUri: (String) -> Unit = {},
    val onPlayAllUris: (List<String>) -> Unit = {},
    val onPlayPlaylist: (String) -> Unit = {},
    val onToggleFavorite: (String, String) -> Unit = { _, _ -> },
    val onRemoveFavorite: (String) -> Unit = {},
    val onRemoveHistory: (String) -> Unit = {},
    val onClearHistory: () -> Unit = {},
    val onCreatePlaylist: (String) -> Unit = {},
    val onCreatePlaylistWithUri: (String, String) -> Unit = { _, _ -> },
    val onRenamePlaylist: (String, String) -> Unit = { _, _ -> },
    val onDeletePlaylist: (String) -> Unit = {},
    val onAddToPlaylist: (String, String) -> Unit = { _, _ -> },
    val onRemovePlaylistItem: (String, Int) -> Unit = { _, _ -> },
    val onMovePlaylistItem: (String, Int, Int) -> Unit = { _, _, _ -> },
    val onSaveQueueAsPlaylist: (String) -> Unit = {},
    val onReplacePlaylistWithQueue: (String) -> Unit = {},
    val onImportM3u: () -> Unit = {},
    val onExportM3u: (String) -> Unit = {},
    val onSortQueue: (String) -> Unit = {},
    val onReverseQueue: () -> Unit = {},
    val onDeduplicateQueue: () -> Unit = {},
    val onLibraryFilterChange: (String) -> Unit = {},
    val onLibraryKindFilterChange: (LibraryMediaKind?) -> Unit = {},
    val onHistoryFilterChange: (String) -> Unit = {},
    val onFavoritesFilterChange: (String) -> Unit = {},
    val onPlaylistFilterChange: (String) -> Unit = {},
    val onGlobalSearchQueryChange: (String) -> Unit = {},
    val onLibraryViewModeChange: (LibraryViewMode) -> Unit = {},
    val onDismissNotice: () -> Unit = {},
)

@Composable
internal fun P2NoticeBanner(uiState: PlayerUiState, actions: P2Actions) {
    val notice = uiState.p2Notice ?: return
    val locale = uiState.locale
    val text = when {
        notice.platformKey != null -> LuminaStrings.platform(notice.platformKey, locale)
        notice.keyId != null && notice.arg != null ->
            LuminaStrings.format(notice.keyId, locale, notice.arg)
        notice.keyId != null -> LuminaStrings.text(notice.keyId, locale)
        else -> ""
    }
    if (text.isBlank()) return
    Card(modifier = Modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                text = text,
                style = MaterialTheme.typography.bodySmall,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = actions.onDismissNotice) {
                Text(luminaString("Close"))
            }
        }
    }
}

@Composable
private fun EmptyState(titleKey: String, hintKey: String) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(16.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(luminaString(titleKey), style = MaterialTheme.typography.titleMedium)
            Text(
                luminaString(hintKey),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

@Composable
private fun kindLabelText(kind: LibraryMediaKind): String = when (kind) {
    LibraryMediaKind.MOVIE, LibraryMediaKind.EPISODE -> luminaString("Video")
    LibraryMediaKind.AUDIO -> luminaString("Audio")
    LibraryMediaKind.OTHER -> LuminaStrings.platform(
        io.github.ethanffu.luminaplayer.i18n.PlatformStringKey.MEDIA_KIND_OTHER,
        LocalLuminaLocale.current,
    )
}

private fun formatDurationMs(durationMs: Long): String =
    if (durationMs > 0L) PlayerTime.formatTime(durationMs / 1000.0) else ""

private fun formatPercent(percent: Double?): String =
    percent?.let { "${Math.round(it).toInt()}%" } ?: ""

@Composable
private fun ProgressIndicator(progress: Float, modifier: Modifier = Modifier) {
    LinearProgressIndicator(
        progress = { progress.coerceIn(0f, 1f) },
        modifier = modifier,
    )
}

@Composable
internal fun P2LibraryScreen(uiState: PlayerUiState, actions: P2Actions) {
    val content = uiState.content
    var showLocalPathDialog by rememberSaveable { mutableStateOf(false) }
    var addToPlaylistUri by rememberSaveable { mutableStateOf<String?>(null) }
    var addToPlaylistTitle by rememberSaveable { mutableStateOf("") }

    val filtered = P2Selectors.filterLibrary(
        content.library,
        uiState.libraryFilter,
        uiState.libraryKindFilter,
    )
    val progress = content.scanProgress

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(luminaString("P2LibraryScan"), style = MaterialTheme.typography.titleMedium)
        Text(
            luminaString("P2LibraryScanHint"),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(onClick = actions.onAddSafFolder) { Text(luminaString("AddFolder")) }
            OutlinedButton(onClick = { showLocalPathDialog = true }) {
                Text(luminaString("Add") + " " + luminaString("Library"))
            }
            OutlinedButton(onClick = actions.onRescanAll, enabled = content.folders.isNotEmpty()) {
                Text(luminaString("Rescan"))
            }
            for (mode in LibraryViewMode.entries) {
                val selected = uiState.libraryViewMode == mode
                if (selected) {
                    Button(onClick = { actions.onLibraryViewModeChange(mode) }) {
                        Text(luminaString(mode.labelKey))
                    }
                } else {
                    OutlinedButton(onClick = { actions.onLibraryViewModeChange(mode) }) {
                        Text(luminaString(mode.labelKey))
                    }
                }
            }
        }
        if (progress.status == LibraryScanStatus.RUNNING) {
            Text(luminaString("Scanning"), style = MaterialTheme.typography.bodySmall)
            ProgressIndicator(progress = 0.5f, modifier = Modifier.fillMaxWidth())
        } else if (progress.status == LibraryScanStatus.FAILED && !progress.message.isNullOrBlank()) {
            Text(
                LuminaStrings.format("FolderScanFailed", uiState.locale, progress.message),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
            )
        }

        if (content.folders.isNotEmpty()) {
            for (folder in content.folders) {
                FolderRow(folder = folder, actions = actions)
            }
        }

        OutlinedTextField(
            value = uiState.libraryFilter,
            onValueChange = actions.onLibraryFilterChange,
            label = { Text(luminaString("SearchLibraryPlaceholder")) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val filters: List<Pair<String, LibraryMediaKind?>> = listOf(
                "All" to null,
                "Video" to LibraryMediaKind.MOVIE,
                "Audio" to LibraryMediaKind.AUDIO,
            )
            for ((labelKey, kind) in filters) {
                val selected = uiState.libraryKindFilter == kind
                if (selected) {
                    Button(onClick = { actions.onLibraryKindFilterChange(kind) }) {
                        Text(luminaString(labelKey))
                    }
                } else {
                    OutlinedButton(onClick = { actions.onLibraryKindFilterChange(kind) }) {
                        Text(luminaString(labelKey))
                    }
                }
            }
        }

        if (content.folders.isEmpty()) {
            EmptyState("LibraryNoFolders", "LibraryNoFoldersHint")
        } else if (content.library.isEmpty()) {
            EmptyState("LibraryNoItems", "LibraryNoItemsHint")
        } else if (filtered.isEmpty()) {
            EmptyState("LibraryNoItems", "LibraryNoItemsHint")
        } else {
            Text(
                LuminaStrings.format(
                    "LibraryMatchedCount",
                    uiState.locale,
                    filtered.size.toString(),
                ),
                style = MaterialTheme.typography.bodySmall,
            )
            if (uiState.libraryViewMode == LibraryViewMode.GRID) {
                val rows = filtered.chunked(2)
                for (rowItems in rows) {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        for (item in rowItems) {
                            LibraryItemCard(
                                item = item,
                                modifier = Modifier.weight(1f),
                                onOpen = { actions.onOpenUri(item.uri) },
                                onToggleFavorite = { actions.onToggleFavorite(item.uri, item.title) },
                                onAddToPlaylist = {
                                    addToPlaylistUri = item.uri
                                    addToPlaylistTitle = item.title
                                },
                                onRemove = { actions.onRemoveLibraryItem(item.id) },
                            )
                        }
                        if (rowItems.size == 1) Spacer(Modifier.weight(1f))
                    }
                }
            } else {
                for (item in filtered) {
                    LibraryItemCard(
                        item = item,
                        modifier = Modifier.fillMaxWidth(),
                        onOpen = { actions.onOpenUri(item.uri) },
                        onToggleFavorite = { actions.onToggleFavorite(item.uri, item.title) },
                        onAddToPlaylist = {
                            addToPlaylistUri = item.uri
                            addToPlaylistTitle = item.title
                        },
                        onRemove = { actions.onRemoveLibraryItem(item.id) },
                    )
                }
            }
        }
    }

    if (showLocalPathDialog) {
        LocalPathDialog(
            onDismiss = { showLocalPathDialog = false },
            onConfirm = { path ->
                showLocalPathDialog = false
                actions.onAddLocalFolder(path)
            },
        )
    }
    addToPlaylistUri?.let { uri ->
        AddToPlaylistDialog(
            playlists = content.playlists,
            entryTitle = addToPlaylistTitle,
            onDismiss = { addToPlaylistUri = null },
            onAddExisting = { playlistId ->
                addToPlaylistUri = null
                actions.onAddToPlaylist(playlistId, uri)
            },
            onCreateAndAdd = { name ->
                addToPlaylistUri = null
                actions.onCreatePlaylistWithUri(name, uri)
            },
        )
    }
}

@Composable
private fun FolderRow(folder: LibraryFolderRecord, actions: P2Actions) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                text = folder.name,
                style = MaterialTheme.typography.labelLarge,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Text(
                text = LuminaStrings.sourceKindLabel(folder.sourceKind, LocalLuminaLocale.current) +
                    " · " + folder.uri,
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { actions.onRescanFolder(folder.id) }) {
                    Text(luminaString("Rescan"))
                }
                OutlinedButton(onClick = { actions.onRemoveFolder(folder.id) }) {
                    Text(luminaString("ProfileRemove"))
                }
            }
        }
    }
}

@Composable
private fun LibraryItemCard(
    item: LibraryItemRecord,
    modifier: Modifier,
    onOpen: () -> Unit,
    onToggleFavorite: () -> Unit,
    onAddToPlaylist: () -> Unit,
    onRemove: () -> Unit,
) {
    Card(modifier = modifier) {
        Column(
            modifier = Modifier.padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(64.dp)
                    .background(MaterialTheme.colorScheme.secondaryContainer),
                contentAlignment = Alignment.Center,
            ) {
                Text(
                    text = kindLabelText(item.kind) + formatDurationMs(item.durationMs).let {
                        if (it.isBlank()) "" else " · $it"
                    },
                    style = MaterialTheme.typography.labelMedium,
                    color = MaterialTheme.colorScheme.onSecondaryContainer,
                )
            }
            Text(
                text = item.title.ifBlank { item.uri },
                style = MaterialTheme.typography.titleSmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            val percent = item.progressPercent()
            if (item.isResumable()) {
                Text(
                    text = luminaString("P2ResumeAction") + " " + formatPercent(percent),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                )
                ProgressIndicator(
                    progress = ((percent ?: 0.0) / 100.0).toFloat(),
                    modifier = Modifier.fillMaxWidth(),
                )
            } else if (percent != null && percent > 0.0) {
                Text(
                    text = formatPercent(percent),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                Button(onClick = onOpen) { Text(luminaString("PlayNow")) }
                OutlinedButton(onClick = onToggleFavorite) {
                    Text(
                        luminaString(
                            if (item.favorite) "RemoveFromFavorites" else "AddToFavorites"
                        )
                    )
                }
                OutlinedButton(onClick = onAddToPlaylist) {
                    Text(luminaString("Playlist"))
                }
                OutlinedButton(onClick = onRemove) { Text(luminaString("ProfileRemove")) }
            }
        }
    }
}

@Composable
private fun LocalPathDialog(onDismiss: () -> Unit, onConfirm: (String) -> Unit) {
    var path by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(luminaString("AddFolder")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(
                    text = LuminaStrings.platform(
                        io.github.ethanffu.luminaplayer.i18n.PlatformStringKey.LIBRARY_LOCAL_PATH_INVALID,
                        LocalLuminaLocale.current,
                    ),
                    style = MaterialTheme.typography.bodySmall,
                )
                OutlinedTextField(
                    value = path,
                    onValueChange = { path = it },
                    label = { Text("/storage/emulated/0/Music") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { onConfirm(path.trim()) }) { Text(luminaString("Add")) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(luminaString("Cancel")) }
        },
    )
}

@Composable
private fun AddToPlaylistDialog(
    playlists: List<Playlist>,
    entryTitle: String,
    onDismiss: () -> Unit,
    onAddExisting: (String) -> Unit,
    onCreateAndAdd: (String) -> Unit,
) {
    var newName by rememberSaveable { mutableStateOf("") }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(luminaString("Playlist")) },
        text = {
            Column(
                modifier = Modifier
                    .fillMaxWidth()
                    .verticalScroll(rememberScrollState()),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Text(entryTitle, style = MaterialTheme.typography.bodySmall)
                if (playlists.isEmpty()) {
                    Text(
                        luminaString("SavedEmptyHint"),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                for (playlist in playlists) {
                    OutlinedButton(
                        onClick = { onAddExisting(playlist.id) },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            playlist.name + " (" + playlist.entries.size + ")",
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
                OutlinedTextField(
                    value = newName,
                    onValueChange = { newName = it },
                    label = { Text(luminaString("NewPlaylistNamePlaceholder")) },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                )
                Button(
                    onClick = { onCreateAndAdd(newName) },
                    enabled = newName.isNotBlank(),
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(luminaString("Create"))
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) { Text(luminaString("Cancel")) }
        },
    )
}

@Composable
internal fun P2HistoryScreen(uiState: PlayerUiState, actions: P2Actions) {
    val content = uiState.content
    var confirmClear by rememberSaveable { mutableStateOf(false) }
    val filtered = P2Selectors.filterHistory(content.history, uiState.historyFilter)

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                luminaString("History"),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f),
            )
            TextButton(
                onClick = { confirmClear = true },
                enabled = content.history.isNotEmpty(),
            ) {
                Text(luminaString("P2ClearHistory"))
            }
        }
        Text(
            text = if (uiState.historyFilter.isBlank()) {
                LuminaStrings.format(
                    "RecentItems",
                    uiState.locale,
                    content.history.size.toString(),
                )
            } else {
                LuminaStrings.format(
                    "RecentItemsFiltered",
                    uiState.locale,
                    filtered.size.toString(),
                    content.history.size.toString(),
                )
            },
            style = MaterialTheme.typography.bodySmall,
        )
        OutlinedTextField(
            value = uiState.historyFilter,
            onValueChange = actions.onHistoryFilterChange,
            label = { Text(luminaString("SearchHistoryPlaceholder")) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        if (content.history.isEmpty()) {
            EmptyState("HistoryEmpty", "HistoryEmptyHint")
        } else if (filtered.isEmpty()) {
            EmptyState("HistoryNoMatches", "HistoryNoMatchesHint")
        } else {
            for (entry in filtered) {
                HistoryRow(entry = entry, actions = actions, locale = uiState.locale)
            }
        }
    }

    if (confirmClear) {
        AlertDialog(
            onDismissRequest = { confirmClear = false },
            title = { Text(luminaString("P2ClearHistory")) },
            text = { Text(luminaString("P2ClearHistoryConfirm")) },
            confirmButton = {
                TextButton(onClick = {
                    confirmClear = false
                    actions.onClearHistory()
                }) { Text(luminaString("Clear")) }
            },
            dismissButton = {
                TextButton(onClick = { confirmClear = false }) { Text(luminaString("Cancel")) }
            },
        )
    }
}

@Composable
private fun HistoryRow(
    entry: HistoryEntry,
    actions: P2Actions,
    locale: io.github.ethanffu.luminaplayer.i18n.LuminaLocale,
) {
    val percent = entry.progressPercent()
    val kind = io.github.ethanffu.luminaplayer.content.MediaFileClassifier
        .classifyFileName(entry.title)?.let { classified -> kindLabelText(classified) }
        ?: LuminaStrings.platform(
            io.github.ethanffu.luminaplayer.i18n.PlatformStringKey.MEDIA_KIND_OTHER,
            locale,
        )
    val detail = if (entry.durationMs > 0L) {
        val position = PlayerTime.formatTime(entry.positionMs / 1000.0)
        val duration = PlayerTime.formatTime(entry.durationMs / 1000.0)
        LuminaStrings.format(
            "HistoryDetailWithDuration",
            locale,
            Math.round(percent ?: 0.0).toString(),
            position,
            duration,
            kind,
        )
    } else {
        LuminaStrings.format(
            "HistoryDetailNoDuration",
            locale,
            kind,
            PlayerTime.formatTime(entry.positionMs / 1000.0),
        )
    }
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                text = entry.title.ifBlank { entry.uri },
                style = MaterialTheme.typography.titleSmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            Text(detail, style = MaterialTheme.typography.bodySmall)
            if (entry.isResumable()) {
                ProgressIndicator(
                    progress = ((percent ?: 0.0) / 100.0).toFloat(),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(onClick = { actions.onOpenUri(entry.uri) }) {
                    Text(
                        luminaString(
                            if (entry.isResumable()) "P2ResumeAction" else "PlayNow"
                        )
                    )
                }
                OutlinedButton(onClick = { actions.onRemoveHistory(entry.id) }) {
                    Text(luminaString("P2RemoveFromHistory"))
                }
            }
        }
    }
}

@Composable
internal fun P2FavoritesScreen(uiState: PlayerUiState, actions: P2Actions) {
    val content = uiState.content
    val filtered = P2Selectors.filterFavorites(content.favorites, uiState.favoritesFilter)
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Text(
                luminaString("Favorites"),
                style = MaterialTheme.typography.titleMedium,
                modifier = Modifier.weight(1f),
            )
            Button(
                onClick = { actions.onPlayAllUris(filtered.map { it.uri }) },
                enabled = filtered.isNotEmpty(),
            ) {
                Text(luminaString("PlayAll"))
            }
        }
        OutlinedTextField(
            value = uiState.favoritesFilter,
            onValueChange = actions.onFavoritesFilterChange,
            label = { Text(luminaString("SearchFavoritesPlaceholder")) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        if (content.favorites.isEmpty()) {
            EmptyState("FavoritesEmpty", "FavoritesEmptyHint")
        } else if (filtered.isEmpty()) {
            EmptyState("FavoritesNoMatches", "FavoritesNoMatchesHint")
        } else {
            for (favorite in filtered) {
                FavoriteRow(favorite = favorite, uiState = uiState, actions = actions)
            }
        }
    }
}

@Composable
private fun FavoriteRow(favorite: FavoriteEntry, uiState: PlayerUiState, actions: P2Actions) {
    val library = uiState.content.libraryItemByUri(favorite.uri)
    val percent = library?.progressPercent()
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                text = favorite.title.ifBlank { favorite.uri },
                style = MaterialTheme.typography.titleSmall,
                maxLines = 2,
                overflow = TextOverflow.Ellipsis,
            )
            if (library?.isResumable() == true) {
                Text(
                    text = luminaString("P2ResumeAction") + " " + formatPercent(percent),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                )
                ProgressIndicator(
                    progress = ((percent ?: 0.0) / 100.0).toFloat(),
                    modifier = Modifier.fillMaxWidth(),
                )
            }
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(onClick = { actions.onOpenUri(favorite.uri) }) {
                    Text(luminaString("PlayNow"))
                }
                OutlinedButton(onClick = { actions.onRemoveFavorite(favorite.uri) }) {
                    Text(luminaString("RemoveFromFavorites"))
                }
            }
        }
    }
}

@Composable
internal fun P2PlaylistsScreen(uiState: PlayerUiState, actions: P2Actions) {
    val content = uiState.content
    var showCreateDialog by rememberSaveable { mutableStateOf(false) }
    var showSaveQueueDialog by rememberSaveable { mutableStateOf(false) }
    var renamingPlaylist by remember { mutableStateOf<Playlist?>(null) }
    var pendingReplacePlaylist by remember { mutableStateOf<Playlist?>(null) }
    var pendingDeletePlaylist by remember { mutableStateOf<Playlist?>(null) }
    val filtered = P2Selectors.filterPlaylists(content.playlists, uiState.playlistFilter)

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(luminaString("Saved"), style = MaterialTheme.typography.titleMedium)
        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(onClick = { showCreateDialog = true }) {
                Text(luminaString("SavedNewPlaylist"))
            }
            OutlinedButton(onClick = { showSaveQueueDialog = true }) {
                Text(luminaString("SavedSaveQueue"))
            }
            OutlinedButton(onClick = actions.onImportM3u) {
                Text(luminaString("PlaylistImport"))
            }
        }
        OutlinedTextField(
            value = uiState.playlistFilter,
            onValueChange = actions.onPlaylistFilterChange,
            label = { Text(luminaString("P2SearchPlaylistsPlaceholder")) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        if (content.playlists.isEmpty()) {
            EmptyState("SavedEmpty", "SavedEmptyHint")
        } else if (filtered.isEmpty()) {
            EmptyState("SavedEmpty", "SavedEmptyHint")
        } else {
            for (playlist in filtered) {
                PlaylistCard(
                    playlist = playlist,
                    actions = actions,
                    onRename = { renamingPlaylist = playlist },
                    onReplace = { pendingReplacePlaylist = playlist },
                    onDelete = { pendingDeletePlaylist = playlist },
                )
            }
        }
    }

    if (showCreateDialog) {
        PlaylistNameDialog(
            titleKey = "SavedNewPlaylist",
            hintKey = "PlaylistCreateHint",
            initialName = "",
            onDismiss = { showCreateDialog = false },
            onConfirm = { name ->
                showCreateDialog = false
                actions.onCreatePlaylist(name)
            },
        )
    }
    if (showSaveQueueDialog) {
        PlaylistNameDialog(
            titleKey = "PlaylistSaveTitle",
            hintKey = "PlaylistSaveHint",
            initialName = "",
            onDismiss = { showSaveQueueDialog = false },
            onConfirm = { name ->
                showSaveQueueDialog = false
                actions.onSaveQueueAsPlaylist(name)
            },
        )
    }
    renamingPlaylist?.let { playlist ->
        PlaylistNameDialog(
            titleKey = "PlaylistRenameTitle",
            hintKey = "PlaylistRenameHint",
            initialName = playlist.name,
            onDismiss = { renamingPlaylist = null },
            onConfirm = { name ->
                renamingPlaylist = null
                actions.onRenamePlaylist(playlist.id, name)
            },
        )
    }
    pendingReplacePlaylist?.let { playlist ->
        AlertDialog(
            onDismissRequest = { pendingReplacePlaylist = null },
            title = { Text(luminaString("PlaylistOverwriteTitle")) },
            text = {
                Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    Text(playlist.name, style = MaterialTheme.typography.titleSmall)
                    Text(
                        luminaString("PlaylistOverwriteHint"),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
            },
            confirmButton = {
                TextButton(onClick = {
                    val playlistId = playlist.id
                    pendingReplacePlaylist = null
                    actions.onReplacePlaylistWithQueue(playlistId)
                }) { Text(luminaString("PlaylistSave")) }
            },
            dismissButton = {
                TextButton(onClick = { pendingReplacePlaylist = null }) {
                    Text(luminaString("Cancel"))
                }
            },
        )
    }
    pendingDeletePlaylist?.let { playlist ->
        AlertDialog(
            onDismissRequest = { pendingDeletePlaylist = null },
            title = { Text(luminaString("ProfileRemove")) },
            text = {
                Text(playlist.name, style = MaterialTheme.typography.titleSmall)
            },
            confirmButton = {
                TextButton(onClick = {
                    val playlistId = playlist.id
                    pendingDeletePlaylist = null
                    actions.onDeletePlaylist(playlistId)
                }) { Text(luminaString("Clear")) }
            },
            dismissButton = {
                TextButton(onClick = { pendingDeletePlaylist = null }) {
                    Text(luminaString("Cancel"))
                }
            },
        )
    }
}

@Composable
private fun PlaylistCard(
    playlist: Playlist,
    actions: P2Actions,
    onRename: () -> Unit,
    onReplace: () -> Unit,
    onDelete: () -> Unit,
) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = playlist.name,
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f),
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = if (playlist.entries.size == 1) {
                        luminaString("ItemCountOne").replace("{0}", "1")
                    } else {
                        luminaString("ItemCountMany").replace("{0}", playlist.entries.size.toString())
                    },
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                Button(
                    onClick = { actions.onPlayPlaylist(playlist.id) },
                    enabled = playlist.entries.isNotEmpty(),
                ) {
                    Text(luminaString("PlayAll"))
                }
                OutlinedButton(onClick = onRename) { Text(luminaString("Rename")) }
                OutlinedButton(onClick = onReplace) {
                    Text(luminaString("PlaylistOverwriteTitle"))
                }
                OutlinedButton(onClick = { actions.onExportM3u(playlist.id) }) {
                    Text(luminaString("PlaylistExport"))
                }
                OutlinedButton(onClick = onDelete) {
                    Text(luminaString("ProfileRemove"))
                }
            }
            if (playlist.entries.isEmpty()) {
                Text(
                    luminaString("EmptyPlaylist"),
                    style = MaterialTheme.typography.bodySmall,
                )
            } else {
                playlist.entries.forEachIndexed { index, entry ->
                    PlaylistEntryRow(
                        playlistId = playlist.id,
                        index = index,
                        entry = entry,
                        total = playlist.entries.size,
                        actions = actions,
                    )
                }
            }
        }
    }
}

@Composable
private fun PlaylistEntryRow(
    playlistId: String,
    index: Int,
    entry: PlaylistEntry,
    total: Int,
    actions: P2Actions,
) {
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp),
    ) {
        OutlinedButton(
            onClick = { actions.onOpenUri(entry.uri) },
            modifier = Modifier.weight(1f),
        ) {
            Column(modifier = Modifier.padding(vertical = 4.dp)) {
                Text(
                    text = entry.title.ifBlank { entry.uri },
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                val duration = formatDurationMs(entry.durationMs)
                if (duration.isNotBlank()) {
                    Text(duration, style = MaterialTheme.typography.labelSmall)
                }
            }
        }
        TextButton(
            onClick = { actions.onMovePlaylistItem(playlistId, index, index - 1) },
            enabled = index > 0,
        ) { Text("↑") }
        TextButton(
            onClick = { actions.onMovePlaylistItem(playlistId, index, index + 1) },
            enabled = index < total - 1,
        ) { Text("↓") }
        TextButton(onClick = { actions.onRemovePlaylistItem(playlistId, index) }) {
            Text(luminaString("ProfileRemove"))
        }
    }
}

@Composable
private fun PlaylistNameDialog(
    titleKey: String,
    hintKey: String,
    initialName: String,
    onDismiss: () -> Unit,
    onConfirm: (String) -> Unit,
) {
    var name by rememberSaveable(initialName) { mutableStateOf(initialName) }
    var showEmptyError by rememberSaveable { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(luminaString(titleKey)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(luminaString(hintKey), style = MaterialTheme.typography.bodySmall)
                OutlinedTextField(
                    value = name,
                    onValueChange = {
                        name = it
                        showEmptyError = false
                    },
                    label = { Text(luminaString("PlaylistNamePlaceholder")) },
                    singleLine = true,
                    isError = showEmptyError,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (showEmptyError) {
                    Text(
                        luminaString("PlaylistNameEmpty"),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                if (name.isBlank()) showEmptyError = true else onConfirm(name.trim())
            }) { Text(luminaString("Create")) }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) { Text(luminaString("Cancel")) }
        },
    )
}

@Composable
internal fun P2SearchScreen(uiState: PlayerUiState, actions: P2Actions) {
    val results = uiState.globalSearchResults
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Text(luminaString("GlobalSearchTitle"), style = MaterialTheme.typography.titleMedium)
        Text(
            luminaString("GlobalSearchSubtitle"),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        OutlinedTextField(
            value = uiState.globalSearchQuery,
            onValueChange = actions.onGlobalSearchQueryChange,
            label = { Text(luminaString("GlobalSearchPlaceholder")) },
            singleLine = true,
            modifier = Modifier.fillMaxWidth(),
        )
        if (uiState.globalSearchQuery.isNotBlank()) {
            Text(
                LuminaStrings.format(
                    "GlobalSearchResults",
                    uiState.locale,
                    results.totalMatches.toString(),
                ),
                style = MaterialTheme.typography.bodySmall,
            )
        }
        if (uiState.globalSearchQuery.isBlank()) {
            Text(
                luminaString("GlobalSearchSubtitle"),
                style = MaterialTheme.typography.bodySmall,
            )
        } else if (results.isEmpty) {
            EmptyState("GlobalSearchNoResults", "GlobalSearchNoResultsHint")
        } else {
            for (group in results.groups) {
                Text(
                    luminaString(group.category.catalogKey),
                    style = MaterialTheme.typography.labelLarge,
                    color = MaterialTheme.colorScheme.primary,
                )
                for (hit in group.hits) {
                    SearchHitRow(hit = hit, actions = actions)
                }
            }
        }
    }
}

@Composable
private fun SearchHitRow(hit: GlobalSearchHit, actions: P2Actions) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(10.dp),
            verticalArrangement = Arrangement.spacedBy(4.dp),
        ) {
            Text(
                text = hit.title.ifBlank { hit.uri },
                style = MaterialTheme.typography.titleSmall,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            if (hit.subtitle.isNotBlank()) {
                Text(
                    text = hit.subtitle,
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Button(onClick = { actions.onOpenUri(hit.uri) }) {
                    Text(luminaString("PlayNow"))
                }
                OutlinedButton(onClick = { actions.onEnqueueUri(hit.uri) }) {
                    Text(luminaString("GlobalSearchEnqueue"))
                }
            }
        }
    }
}

/** Queue sort/reverse/deduplicate controls added to the queue screen. */
@Composable
internal fun P2QueueOptionsRow(actions: P2Actions) {
    Row(
        modifier = Modifier.horizontalScroll(rememberScrollState()),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        OutlinedButton(onClick = { actions.onSortQueue("title_asc") }) {
            Text(luminaString("LibrarySortName"))
        }
        OutlinedButton(onClick = { actions.onSortQueue("duration_desc") }) {
            Text(luminaString("LibrarySortDuration"))
        }
        OutlinedButton(onClick = actions.onReverseQueue) {
            Text(luminaString("QueueReverse"))
        }
        OutlinedButton(onClick = actions.onDeduplicateQueue) {
            Text(luminaString("QueueDeduplicate"))
        }
    }
}
