package io.github.ethanffu.luminaplayer.content

import android.content.Context
import java.io.File
import java.io.FileOutputStream
import java.nio.file.Files
import java.nio.file.StandardCopyOption
import java.util.Locale
import java.util.UUID
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import org.json.JSONArray
import org.json.JSONObject

/** Persisted folder source record. */
data class LibraryFolderRecord(
    val id: String = "",
    val uri: String = "",
    val name: String = "",
    val sourceKind: LibrarySourceKind = LibrarySourceKind.SAF_TREE,
    val addedUnixMs: Long = 0L,
) {
    fun toJson(): JSONObject = JSONObject()
        .put("id", id)
        .put("uri", uri)
        .put("name", name)
        .put("source_kind", sourceKind.wire)
        .put("added_unix_ms", addedUnixMs)

    companion object {
        fun fromJson(obj: JSONObject): LibraryFolderRecord? {
            val id = obj.optString("id", "").trim()
            val uri = obj.optString("uri", "").trim()
            val kind = LibrarySourceKind.fromWire(obj.optString("source_kind", "")) ?: return null
            if (id.isEmpty() || uri.isEmpty()) return null
            return LibraryFolderRecord(
                id = id,
                uri = uri,
                name = obj.optString("name", "").ifBlank { uri },
                sourceKind = kind,
                addedUnixMs = obj.optLong("added_unix_ms", 0L).coerceAtLeast(0L),
            )
        }
    }
}

/**
 * Persisted library item with its Keel-compatible `LibraryEntry` fields plus
 * Android-local source metadata (folder membership/size/dimensions).
 */
data class LibraryItemRecord(
    val id: String = "",
    val title: String = "",
    val uri: String = "",
    val kind: LibraryMediaKind = LibraryMediaKind.OTHER,
    val durationMs: Long = 0L,
    val positionMs: Long = 0L,
    val lastPlayedUnixMs: Long = 0L,
    val addedUnixMs: Long = 0L,
    val favorite: Boolean = false,
    val folderIds: List<String> = emptyList(),
    val sizeBytes: Long? = null,
    val modifiedUnixMs: Long? = null,
    val width: Int? = null,
    val height: Int? = null,
) {
    fun toKeelEntry(): LibraryEntry = LibraryEntry(
        id = id,
        title = title,
        uri = uri,
        kind = kind,
        durationMs = durationMs,
        positionMs = positionMs,
        lastPlayedUnixMs = lastPlayedUnixMs,
        addedUnixMs = addedUnixMs,
        favorite = favorite,
    )

    fun progressPercent(): Double? = ResumeRules.progressPercent(positionMs, durationMs)

    fun isCompleted(): Boolean = durationMs > 0 && positionMs >= durationMs

    /** Resume eligibility using the shared 5s start / 10s end margin rule. */
    fun isResumable(): Boolean =
        !isCompleted() && ResumeRules.resumeDecisionMs(positionMs, durationMs) != null

    fun toJson(): JSONObject {
        val obj = KeelP2Json.libraryEntryToJson(toKeelEntry())
        val folders = JSONArray()
        folderIds.forEach { folders.put(it) }
        obj.put("folder_ids", folders)
        if (sizeBytes != null) obj.put("size_bytes", sizeBytes) else obj.put("size_bytes", JSONObject.NULL)
        if (modifiedUnixMs != null) {
            obj.put("modified_unix_ms", modifiedUnixMs)
        } else {
            obj.put("modified_unix_ms", JSONObject.NULL)
        }
        if (width != null) obj.put("width", width) else obj.put("width", JSONObject.NULL)
        if (height != null) obj.put("height", height) else obj.put("height", JSONObject.NULL)
        return obj
    }

    companion object {
        fun fromJson(obj: JSONObject): LibraryItemRecord? {
            val base = KeelP2Json.libraryEntryFromJson(obj)
            if (base.validate() != null) return null
            val folders = ArrayList<String>()
            obj.optJSONArray("folder_ids")?.let { array ->
                for (index in 0 until array.length()) {
                    val value = array.optString(index, "").trim()
                    if (value.isNotEmpty()) folders.add(value)
                }
            }
            return LibraryItemRecord(
                id = base.id,
                title = base.title,
                uri = base.uri,
                kind = base.kind,
                durationMs = base.durationMs,
                positionMs = ResumeRules.sanitizePosition(base.positionMs, base.durationMs),
                lastPlayedUnixMs = base.lastPlayedUnixMs,
                addedUnixMs = base.addedUnixMs,
                favorite = base.favorite,
                folderIds = folders.distinct().sorted(),
                sizeBytes = obj.optNullableLong("size_bytes")?.takeIf { it >= 0L },
                modifiedUnixMs = obj.optNullableLong("modified_unix_ms")?.takeIf { it >= 0L },
                width = obj.optNullableInt("width")?.takeIf { it > 0 },
                height = obj.optNullableInt("height")?.takeIf { it > 0 },
            )
        }
    }
}

enum class P2ContentError {
    EMPTY_NAME,
    DUPLICATE_NAME,
    NOT_FOUND,
    DUPLICATE_ITEM,
    INVALID_M3U,
}

sealed class P2ContentResult<out T> {
    data class Success<T>(val value: T) : P2ContentResult<T>()
    data class Failure(val error: P2ContentError) : P2ContentResult<Nothing>()
}

/** Snapshot of all persisted Android P2 content data. */
data class P2ContentState(
    val folders: List<LibraryFolderRecord> = emptyList(),
    val library: List<LibraryItemRecord> = emptyList(),
    val history: List<HistoryEntry> = emptyList(),
    val playlists: List<Playlist> = emptyList(),
    val favorites: List<FavoriteEntry> = emptyList(),
    val scanProgress: LibraryScanProgress = LibraryScanProgress(),
) {
    fun libraryItemByUri(uri: String): LibraryItemRecord? =
        library.firstOrNull { it.uri == uri || it.id == uri }

    fun playlistById(id: String): Playlist? = playlists.firstOrNull { it.id == id }
}

/** Playback progress update emitted by [PlaybackProgressTracker]. */
data class PlaybackProgressUpdate(
    val uri: String,
    val title: String,
    val kind: LibraryMediaKind,
    val positionMs: Long,
    val durationMs: Long,
    val status: String,
)

/**
 * JSON-backed app-storage repository for Android P2 content.
 *
 * History, saved playlists, favorites and the scanned media library are
 * persisted in a single app-private JSON document (`lumina/p2_content.json`
 * under `filesDir`) via a fsynced temp file + atomic replace where supported.
 * Writes are serialized under a lock; ViewModel callers invoke mutations on
 * `Dispatchers.IO`/a single background writer and keep UI state synchronized
 * through [state]. Corrupt/unreadable storage degrades to an empty state instead
 * of crashing the shell.
 */
class P2ContentRepository(
    private val storageFile: File,
) {
    constructor(context: Context) : this(
        File(context.applicationContext.filesDir, "lumina/p2_content.json")
    )

    private val lock = Any()
    private val _state = MutableStateFlow(loadFromDisk())
    val state: StateFlow<P2ContentState> = _state.asStateFlow()

    @Volatile
    var persistenceError: String? = null
        private set

    /** Replace hook (temp file, target file); tests may inject failures. */
    internal var fileReplacer: (File, File) -> Unit = ::replaceFileAtomically

    private fun now(): Long = System.currentTimeMillis()

    // ---------------------------------------------------------------- folders

    fun addFolder(
        uri: String,
        name: String,
        sourceKind: LibrarySourceKind,
        nowMs: Long = now(),
    ): LibraryFolderRecord? {
        val trimmedUri = uri.trim()
        if (trimmedUri.isEmpty()) return null
        synchronized(lock) {
            val existing = _state.value.folders.firstOrNull { it.uri == trimmedUri }
            if (existing != null) return existing
            val folder = LibraryFolderRecord(
                id = "folder-${UUID.randomUUID()}",
                uri = trimmedUri,
                name = name.trim().ifBlank { displayNameForUri(trimmedUri) },
                sourceKind = sourceKind,
                addedUnixMs = nowMs,
            )
            updateState { it.copy(folders = it.folders + folder) }
            return folder
        }
    }

    fun removeFolder(folderId: String): Boolean {
        synchronized(lock) {
            val state = _state.value
            if (state.folders.none { it.id == folderId }) return false
            val folders = state.folders.filterNot { it.id == folderId }
            val library = state.library.mapNotNull { item ->
                val remaining = item.folderIds.filterNot { it == folderId }
                if (remaining.isEmpty()) null else item.copy(folderIds = remaining)
            }
            val progress = if (folders.isEmpty()) {
                LibraryScanProgress()
            } else {
                state.scanProgress
            }
            updateState { it.copy(folders = folders, library = library, scanProgress = progress) }
            return true
        }
    }

    fun markScanRunning(): P2ContentState = synchronized(lock) {
        updateState { it.copy(scanProgress = LibraryScanProgress(status = LibraryScanStatus.RUNNING)) }
    }

    fun markScanFailed(message: String): P2ContentState = synchronized(lock) {
        updateState {
            it.copy(
                scanProgress = LibraryScanProgress(
                    status = LibraryScanStatus.FAILED,
                    failedFiles = 1L,
                    message = message,
                )
            )
        }
    }

    fun applyScan(
        folderId: String,
        scannedItems: List<ScannedMedia>,
        skippedFiles: Int = 0,
        nowMs: Long = now(),
    ): LibraryScanProgress {
        synchronized(lock) {
            val state = _state.value
            if (state.folders.none { it.id == folderId }) {
                val failed = LibraryScanProgress(
                    status = LibraryScanStatus.FAILED,
                    failedFiles = 1L,
                    message = "library folder not found: $folderId",
                )
                updateState { it.copy(scanProgress = failed) }
                return failed
            }
            val scannedByUri = scannedItems.associateBy { it.uri }
            val existingByUri = state.library.associateBy { it.uri }
            val favoriteUris = state.favorites.map { it.uri }.toSet()
            val updatedLibrary = ArrayList<LibraryItemRecord>()

            // Preserve items covered by other folders; drop entries that vanished
            // from this folder and have no remaining membership.
            for (existing in state.library) {
                if (existing.uri in scannedByUri) continue
                val remaining = existing.folderIds.filterNot { it == folderId }
                if (remaining.isNotEmpty()) {
                    updatedLibrary.add(existing.copy(folderIds = remaining))
                }
            }
            for (scanned in scannedItems) {
                val existing = existingByUri[scanned.uri]
                val folderIds = ((existing?.folderIds ?: emptyList()) + folderId).distinct().sorted()
                val favorite = favoriteUris.contains(scanned.uri) || existing?.favorite == true
                if (existing != null) {
                    updatedLibrary.add(
                        existing.copy(
                            title = scanned.title.takeIf { it.isNotBlank() } ?: existing.title,
                            kind = scanned.kind,
                            durationMs = if (scanned.durationMs > 0L) {
                                scanned.durationMs
                            } else {
                                existing.durationMs
                            },
                            folderIds = folderIds,
                            favorite = favorite,
                            sizeBytes = scanned.sizeBytes ?: existing.sizeBytes,
                            modifiedUnixMs = scanned.modifiedUnixMs ?: existing.modifiedUnixMs,
                            width = scanned.width ?: existing.width,
                            height = scanned.height ?: existing.height,
                        )
                    )
                } else {
                    updatedLibrary.add(
                        LibraryItemRecord(
                            id = scanned.uri,
                            title = scanned.title.ifBlank {
                                MediaFileClassifier.titleFromName(displayNameForUri(scanned.uri))
                            },
                            uri = scanned.uri,
                            kind = scanned.kind,
                            durationMs = scanned.durationMs.coerceAtLeast(0L),
                            positionMs = 0L,
                            lastPlayedUnixMs = 0L,
                            addedUnixMs = nowMs,
                            favorite = favorite,
                            folderIds = folderIds,
                            sizeBytes = scanned.sizeBytes,
                            modifiedUnixMs = scanned.modifiedUnixMs,
                            width = scanned.width,
                            height = scanned.height,
                        )
                    )
                }
            }
            val sortedLibrary = updatedLibrary.sortedWith(
                compareBy<LibraryItemRecord> { it.title.lowercase(Locale.US) }.thenBy { it.uri }
            )
            val progress = LibraryScanProgress(
                status = LibraryScanStatus.COMPLETED,
                totalFiles = scannedItems.size.toLong(),
                scannedFiles = scannedItems.size.toLong(),
                importedEntries = scannedItems.size.toLong(),
                skippedFiles = skippedFiles.toLong().coerceAtLeast(0L),
                failedFiles = 0L,
            )
            updateState {
                it.copy(
                    library = sortedLibrary,
                    scanProgress = progress,
                )
            }
            return progress
        }
    }

    fun removeLibraryItem(idOrUri: String): Boolean {
        synchronized(lock) {
            val state = _state.value
            val filtered = state.library.filterNot { it.id == idOrUri || it.uri == idOrUri }
            if (filtered.size == state.library.size) return false
            updateState { it.copy(library = filtered) }
            return true
        }
    }

    // --------------------------------------------------------------- playback

    /**
     * Record one playback progress update: updates the newest-first persistent
     * history row and the matching library entry's resume position/progress.
     */
    fun recordPlayback(
        update: PlaybackProgressUpdate,
        nowMs: Long = now(),
    ): HistoryEntry? {
        val uri = update.uri.trim()
        if (uri.isEmpty()) return null
        val durationMs = update.durationMs.coerceAtLeast(0L)
        val positionMs = ResumeRules.sanitizePosition(update.positionMs, durationMs)
        val title = update.title.trim().ifBlank { displayNameForUri(uri) }
        val completed = (durationMs > 0 && positionMs >= durationMs) ||
            (update.status == "stopped" && durationMs > 0 && positionMs >= durationMs - 1_000L)
        synchronized(lock) {
            val state = _state.value
            val existingHistory = state.history.firstOrNull { it.uri == uri }
            val historyEntry = HistoryEntry(
                id = existingHistory?.id ?: "history:$uri",
                mediaId = uri,
                title = title,
                uri = uri,
                playedUnixMs = nowMs,
                positionMs = positionMs,
                durationMs = durationMs,
                completed = completed,
            )
            val history = (listOf(historyEntry) + state.history.filterNot { it.uri == uri })
                .sortedWith(compareByDescending<HistoryEntry> { it.playedUnixMs }.thenBy { it.id })
            val library = state.library.map { item ->
                if (item.uri != uri) {
                    item
                } else {
                    item.copy(
                        title = title,
                        kind = update.kind,
                        durationMs = if (durationMs > 0L) durationMs else item.durationMs,
                        positionMs = when {
                            completed && durationMs > 0L -> durationMs
                            else -> positionMs
                        },
                        lastPlayedUnixMs = nowMs,
                    )
                }
            }
            updateState { it.copy(history = history, library = library) }
            return historyEntry
        }
    }

    fun removeHistory(uriOrId: String): Boolean {
        synchronized(lock) {
            val state = _state.value
            val removedEntries = state.history.filter {
                it.uri == uriOrId || it.id == uriOrId
            }
            if (removedEntries.isEmpty()) return false
            val removedUris = removedEntries.map { it.uri }.toSet()
            val history = state.history.filterNot { it.uri == uriOrId || it.id == uriOrId }
            // Mirror the removed core SQLite resume/history row: the Android
            // library item must not keep showing/restoring stale progress.
            val library = state.library.map { item ->
                if (item.uri in removedUris) {
                    item.copy(positionMs = 0L, lastPlayedUnixMs = 0L)
                } else {
                    item
                }
            }
            updateState { it.copy(history = history, library = library) }
            return true
        }
    }

    fun clearHistory(): P2ContentState = synchronized(lock) {
        updateState { state ->
            val library = state.library.map { item ->
                if (item.positionMs != 0L || item.lastPlayedUnixMs != 0L) {
                    item.copy(positionMs = 0L, lastPlayedUnixMs = 0L)
                } else {
                    item
                }
            }
            state.copy(history = emptyList(), library = library)
        }
    }

    fun recentInProgress(limit: Int = 4): List<HistoryEntry> {
        if (limit <= 0) return emptyList()
        return _state.value.history
            .filter { it.isResumable() }
            .sortedByDescending { it.playedUnixMs }
            .take(limit)
    }

    // -------------------------------------------------------------- favorites

    fun toggleFavorite(
        uri: String,
        title: String,
        nowMs: Long = now(),
    ): Boolean? {
        val trimmedUri = uri.trim()
        if (trimmedUri.isEmpty()) return null
        synchronized(lock) {
            val state = _state.value
            val existing = state.favorites.firstOrNull { it.uri == trimmedUri }
            val added: Boolean
            val favorites: List<FavoriteEntry>
            if (existing != null) {
                favorites = state.favorites.filterNot { it.uri == trimmedUri }
                added = false
            } else {
                val safeTitle = title.trim().ifBlank { displayNameForUri(trimmedUri) }
                favorites = state.favorites + FavoriteEntry(
                    mediaId = trimmedUri,
                    title = safeTitle,
                    uri = trimmedUri,
                    addedUnixMs = nowMs,
                )
                added = true
            }
            val sortedFavorites = favorites.sortedWith(
                compareByDescending<FavoriteEntry> { it.addedUnixMs }.thenBy { it.mediaId }
            )
            val library = state.library.map { item ->
                if (item.uri == trimmedUri) item.copy(favorite = added) else item
            }
            updateState {
                it.copy(
                    favorites = sortedFavorites,
                    library = library,
                )
            }
            return added
        }
    }

    fun removeFavorite(uri: String): Boolean {
        val trimmedUri = uri.trim()
        synchronized(lock) {
            val state = _state.value
            if (state.favorites.none { it.uri == trimmedUri }) return false
            val library = state.library.map { item ->
                if (item.uri == trimmedUri) item.copy(favorite = false) else item
            }
            updateState {
                it.copy(
                    favorites = state.favorites.filterNot { it.uri == trimmedUri },
                    library = library,
                )
            }
            return true
        }
    }

    fun isFavorite(uri: String): Boolean =
        _state.value.favorites.any { it.uri == uri }

    fun favorites(query: String = ""): List<FavoriteEntry> {
        val needle = query.trim().lowercase(Locale.US)
        return _state.value.favorites.filter { entry ->
            needle.isEmpty() ||
                entry.title.lowercase(Locale.US).contains(needle) ||
                entry.uri.lowercase(Locale.US).contains(needle)
        }
    }

    // -------------------------------------------------------------- playlists

    fun createPlaylist(
        name: String,
        nowMs: Long = now(),
    ): P2ContentResult<Playlist> = synchronized(lock) {
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return P2ContentResult.Failure(P2ContentError.EMPTY_NAME)
        val state = _state.value
        if (state.playlists.any { it.name.equals(trimmed, ignoreCase = true) }) {
            return P2ContentResult.Failure(P2ContentError.DUPLICATE_NAME)
        }
        val playlist = Playlist(
            id = "playlist-${UUID.randomUUID()}",
            name = trimmed,
            entries = emptyList(),
            createdUnixMs = nowMs,
            updatedUnixMs = nowMs,
        )
        updateState { it.copy(playlists = it.playlists + playlist) }
        P2ContentResult.Success(playlist)
    }

    fun renamePlaylist(
        playlistId: String,
        newName: String,
        nowMs: Long = now(),
    ): P2ContentResult<Playlist> = synchronized(lock) {
        val trimmed = newName.trim()
        if (trimmed.isEmpty()) return P2ContentResult.Failure(P2ContentError.EMPTY_NAME)
        val state = _state.value
        val target = state.playlists.firstOrNull { it.id == playlistId }
            ?: return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        if (state.playlists.any {
                it.id != playlistId && it.name.equals(trimmed, ignoreCase = true)
            }
        ) {
            return P2ContentResult.Failure(P2ContentError.DUPLICATE_NAME)
        }
        val renamed = target.copy(
            name = trimmed,
            updatedUnixMs = maxOf(target.updatedUnixMs, nowMs),
        )
        updateState {
            it.copy(playlists = it.playlists.map { playlist ->
                if (playlist.id == playlistId) renamed else playlist
            })
        }
        P2ContentResult.Success(renamed)
    }

    fun deletePlaylist(playlistId: String): Boolean = synchronized(lock) {
        val state = _state.value
        if (state.playlists.none { it.id == playlistId }) return false
        updateState { it.copy(playlists = it.playlists.filterNot { playlist -> playlist.id == playlistId }) }
        true
    }

    fun addPlaylistEntry(
        playlistId: String,
        entry: PlaylistEntry,
        nowMs: Long = now(),
    ): P2ContentResult<Playlist> = synchronized(lock) {
        if (entry.validate() != null) return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        val state = _state.value
        val target = state.playlists.firstOrNull { it.id == playlistId }
            ?: return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        if (target.entries.any { it.mediaId == entry.mediaId }) {
            return P2ContentResult.Failure(P2ContentError.DUPLICATE_ITEM)
        }
        val updated = target.copy(
            entries = target.entries + entry,
            updatedUnixMs = maxOf(target.updatedUnixMs, nowMs),
        )
        updateState {
            it.copy(playlists = it.playlists.map { playlist ->
                if (playlist.id == playlistId) updated else playlist
            })
        }
        P2ContentResult.Success(updated)
    }

    fun addUriToPlaylist(
        playlistId: String,
        uri: String,
        nowMs: Long = now(),
    ): P2ContentResult<Playlist> {
        val entry = entryForUri(uri) ?: return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        return addPlaylistEntry(playlistId, entry, nowMs)
    }

    /** Replace all entries of a saved playlist (append/replace workflow). */
    fun replacePlaylistEntries(
        playlistId: String,
        entries: List<PlaylistEntry>,
        nowMs: Long = now(),
    ): P2ContentResult<Playlist> = synchronized(lock) {
        val seen = HashSet<String>()
        for (entry in entries) {
            if (entry.validate() != null) return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
            if (!seen.add(entry.mediaId)) {
                return P2ContentResult.Failure(P2ContentError.DUPLICATE_ITEM)
            }
        }
        val state = _state.value
        val target = state.playlists.firstOrNull { it.id == playlistId }
            ?: return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        val updated = target.copy(
            entries = entries,
            updatedUnixMs = maxOf(target.updatedUnixMs, nowMs),
        )
        updateState {
            it.copy(playlists = it.playlists.map { playlist ->
                if (playlist.id == playlistId) updated else playlist
            })
        }
        P2ContentResult.Success(updated)
    }

    fun removePlaylistEntry(
        playlistId: String,
        index: Int,
        nowMs: Long = now(),
    ): P2ContentResult<Playlist> = synchronized(lock) {
        val state = _state.value
        val target = state.playlists.firstOrNull { it.id == playlistId }
            ?: return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        if (index !in target.entries.indices) return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        val updated = target.copy(
            entries = target.entries.filterIndexed { itemIndex, _ -> itemIndex != index },
            updatedUnixMs = maxOf(target.updatedUnixMs, nowMs),
        )
        updateState {
            it.copy(playlists = it.playlists.map { playlist ->
                if (playlist.id == playlistId) updated else playlist
            })
        }
        P2ContentResult.Success(updated)
    }

    fun movePlaylistEntry(
        playlistId: String,
        from: Int,
        to: Int,
        nowMs: Long = now(),
    ): P2ContentResult<Playlist> = synchronized(lock) {
        val state = _state.value
        val target = state.playlists.firstOrNull { it.id == playlistId }
            ?: return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        if (from !in target.entries.indices || to !in target.entries.indices) {
            return P2ContentResult.Failure(P2ContentError.NOT_FOUND)
        }
        if (from == to) return P2ContentResult.Success(target)
        val entries = target.entries.toMutableList()
        val moved = entries.removeAt(from)
        entries.add(to, moved)
        val updated = target.copy(
            entries = entries,
            updatedUnixMs = maxOf(target.updatedUnixMs, nowMs),
        )
        updateState {
            it.copy(playlists = it.playlists.map { playlist ->
                if (playlist.id == playlistId) updated else playlist
            })
        }
        P2ContentResult.Success(updated)
    }

    fun entryForUri(uri: String): PlaylistEntry? {
        val trimmed = uri.trim()
        if (trimmed.isEmpty()) return null
        val state = _state.value
        val library = state.library.firstOrNull { it.uri == trimmed }
        val history = state.history.firstOrNull { it.uri == trimmed }
        val favorite = state.favorites.firstOrNull { it.uri == trimmed }
        val title = library?.title ?: history?.title ?: favorite?.title
            ?: MediaFileClassifier.titleFromName(displayNameForUri(trimmed))
        val durationMs = library?.durationMs?.takeIf { it > 0L }
            ?: history?.durationMs?.takeIf { it > 0L }
            ?: 0L
        return PlaylistEntry(
            mediaId = trimmed,
            title = title,
            uri = trimmed,
            durationMs = durationMs,
        )
    }

    fun importM3u(
        name: String,
        content: String,
        baseDir: String? = null,
        nowMs: Long = now(),
    ): P2ContentResult<Playlist> = synchronized(lock) {
        val entries = M3uCodec.parse(content, baseDir)
        if (entries.isEmpty()) return P2ContentResult.Failure(P2ContentError.INVALID_M3U)
        val trimmed = name.trim()
        if (trimmed.isEmpty()) return P2ContentResult.Failure(P2ContentError.EMPTY_NAME)
        val state = _state.value
        if (state.playlists.any { it.name.equals(trimmed, ignoreCase = true) }) {
            return P2ContentResult.Failure(P2ContentError.DUPLICATE_NAME)
        }
        val playlist = Playlist(
            id = "playlist-${UUID.randomUUID()}",
            name = trimmed,
            entries = entries,
            createdUnixMs = nowMs,
            updatedUnixMs = nowMs,
        )
        updateState { it.copy(playlists = it.playlists + playlist) }
        P2ContentResult.Success(playlist)
    }

    fun exportM3u(playlistId: String): String? {
        val playlist = _state.value.playlistById(playlistId) ?: return null
        return M3uCodec.format(playlist.entries, playlist.name)
    }

    // ----------------------------------------------------------------- search

    fun searchLibrary(query: SearchQuery): SearchResultSet {
        val needle = query.normalizedText()
        val matched = _state.value.library.mapNotNull { item ->
            if (query.kind != null && item.kind != query.kind) return@mapNotNull null
            if (query.favoritesOnly && !item.favorite) return@mapNotNull null
            val score = matchScore(needle, item.title, item.uri) ?: return@mapNotNull null
            SearchHit(
                mediaId = item.id,
                title = item.title,
                uri = item.uri,
                kind = item.kind,
                score = score,
            ) to item
        }.sortedWith(
            compareByDescending<Pair<SearchHit, LibraryItemRecord>> { it.first.score }
                .thenBy { it.first.title.lowercase(Locale.US) }
                .thenBy { it.first.uri }
        )
        val total = matched.size
        val offset = query.offset.coerceAtLeast(0)
        val limit = query.effectiveLimit()
        val hits = if (offset >= total) {
            emptyList()
        } else {
            matched.drop(offset).take(limit).map { it.first }
        }
        return SearchResultSet(hits = hits, totalMatches = total)
    }

    fun filteredLibrary(
        text: String = "",
        kind: LibraryMediaKind? = null,
    ): List<LibraryItemRecord> {
        val needle = text.trim().lowercase(Locale.US)
        return _state.value.library.filter { item ->
            (kind == null || item.kind == kind) &&
                (needle.isEmpty() ||
                    item.title.lowercase(Locale.US).contains(needle) ||
                    item.uri.lowercase(Locale.US).contains(needle))
        }.sortedWith(compareBy<LibraryItemRecord> { it.title.lowercase(Locale.US) }.thenBy { it.uri })
    }

    fun filteredHistory(text: String = ""): List<HistoryEntry> {
        val needle = text.trim().lowercase(Locale.US)
        return _state.value.history.filter { entry ->
            needle.isEmpty() ||
                entry.title.lowercase(Locale.US).contains(needle) ||
                entry.uri.lowercase(Locale.US).contains(needle)
        }.sortedByDescending { it.playedUnixMs }
    }

    fun globalSearch(
        query: String,
        queue: List<QueueSearchItem> = emptyList(),
        limitPerCategory: Int = KeelP2Limits.DEFAULT_SEARCH_LIMIT,
    ): GlobalSearchResults = computeGlobalSearch(_state.value, query, queue, limitPerCategory)

    // ------------------------------------------------------------ persistence

    private fun updateState(transform: (P2ContentState) -> P2ContentState): P2ContentState {
        val next = transform(_state.value)
        _state.value = next
        persist(next)
        return next
    }

    private fun loadFromDisk(): P2ContentState {
        if (!storageFile.exists()) return P2ContentState()
        return try {
            val root = JSONObject(storageFile.readText(Charsets.UTF_8))
            val folders = ArrayList<LibraryFolderRecord>()
            root.optJSONArray("folders")?.let { array ->
                for (index in 0 until array.length()) {
                    array.optJSONObject(index)?.let { obj ->
                        LibraryFolderRecord.fromJson(obj)?.let { folders.add(it) }
                    }
                }
            }
            val folderIds = folders.map { it.id }.toSet()
            val library = ArrayList<LibraryItemRecord>()
            root.optJSONArray("library")?.let { array ->
                for (index in 0 until array.length()) {
                    array.optJSONObject(index)?.let { obj ->
                        LibraryItemRecord.fromJson(obj)?.let { item ->
                            library.add(
                                item.copy(folderIds = item.folderIds.filter { it in folderIds })
                            )
                        }
                    }
                }
            }
            val history = ArrayList<HistoryEntry>()
            root.optJSONArray("history")?.let { array ->
                for (index in 0 until array.length()) {
                    array.optJSONObject(index)?.let { obj ->
                        KeelP2Json.historyEntryFromJson(obj)
                            .takeIf { it.validate() == null }
                            ?.let { history.add(it) }
                    }
                }
            }
            val playlists = ArrayList<Playlist>()
            root.optJSONArray("playlists")?.let { array ->
                for (index in 0 until array.length()) {
                    array.optJSONObject(index)?.let { obj ->
                        KeelP2Json.playlistFromJson(obj)
                            .takeIf { it.validate() == null }
                            ?.let { playlists.add(it) }
                    }
                }
            }
            val favorites = ArrayList<FavoriteEntry>()
            root.optJSONArray("favorites")?.let { array ->
                for (index in 0 until array.length()) {
                    array.optJSONObject(index)?.let { obj ->
                        KeelP2Json.favoriteFromJson(obj)
                            .takeIf { it.validate() == null }
                            ?.let { favorites.add(it) }
                    }
                }
            }
            P2ContentState(
                folders = folders.sortedBy { it.addedUnixMs },
                library = library.sortedWith(
                    compareBy<LibraryItemRecord> { it.title.lowercase(Locale.US) }.thenBy { it.uri }
                ),
                history = history.sortedWith(
                    compareByDescending<HistoryEntry> { it.playedUnixMs }.thenBy { it.id }
                ),
                playlists = playlists,
                favorites = favorites.sortedWith(
                    compareByDescending<FavoriteEntry> { it.addedUnixMs }.thenBy { it.mediaId }
                ),
                scanProgress = LibraryScanProgress(),
            )
        } catch (error: Throwable) {
            persistenceError = "failed to load P2 content store: ${error.message ?: error.javaClass.simpleName}"
            P2ContentState()
        }
    }

    private fun persist(state: P2ContentState) {
        try {
            val root = JSONObject()
                .put("version", 1)
            val folders = JSONArray()
            state.folders.forEach { folders.put(it.toJson()) }
            root.put("folders", folders)
            val library = JSONArray()
            state.library.forEach { library.put(it.toJson()) }
            root.put("library", library)
            val history = JSONArray()
            state.history.forEach { history.put(KeelP2Json.historyEntryToJson(it)) }
            root.put("history", history)
            val playlists = JSONArray()
            state.playlists.forEach { playlists.put(KeelP2Json.playlistToJson(it)) }
            root.put("playlists", playlists)
            val favorites = JSONArray()
            state.favorites.forEach { favorites.put(KeelP2Json.favoriteToJson(it)) }
            root.put("favorites", favorites)

            val parent = storageFile.parentFile ?: File(".")
            parent.mkdirs()
            val temp = File(parent, "${storageFile.name}.tmp")
            try {
                writeFileWithSync(temp, root.toString().toByteArray(Charsets.UTF_8))
                // Replace the existing target without deleting it first; the
                // previous document stays readable if creation/move fails.
                fileReplacer(temp, storageFile)
                persistenceError = null
            } catch (error: Throwable) {
                try {
                    if (temp.exists()) temp.delete()
                } catch (_: Throwable) {
                    // Best-effort temp cleanup; keep the original error below.
                }
                throw error
            }
        } catch (error: Throwable) {
            persistenceError = "failed to persist P2 content store: ${error.message ?: error.javaClass.simpleName}"
        }
    }

    companion object {
        fun displayNameForUri(uri: String): String {
            val withoutQuery = uri.substringBefore('?').substringBefore('#').trimEnd('/')
            val segment = withoutQuery.substringAfterLast('/').substringAfterLast(':')
            return segment.ifBlank { uri }
        }
    }
}

private fun writeFileWithSync(file: File, bytes: ByteArray) {
    FileOutputStream(file).use { output ->
        output.write(bytes)
        output.flush()
        output.fd.sync()
    }
}

private fun replaceFileAtomically(temp: File, target: File) {
    val tempPath = temp.toPath()
    val targetPath = target.toPath()
    try {
        Files.move(
            tempPath,
            targetPath,
            StandardCopyOption.ATOMIC_MOVE,
            StandardCopyOption.REPLACE_EXISTING,
        )
    } catch (_: Exception) {
        // Filesystem may not support ATOMIC_MOVE; a replace-existing move still
        // avoids deleting the previous document before the replacement exists.
        Files.move(tempPath, targetPath, StandardCopyOption.REPLACE_EXISTING)
    }
}

private fun JSONObject.optNullableLong(name: String): Long? {
    if (!has(name) || isNull(name)) return null
    return optLong(name)
}

private fun JSONObject.optNullableInt(name: String): Int? {
    if (!has(name) || isNull(name)) return null
    return optInt(name)
}

/** Pure global search over a persisted content state plus the active queue. */
fun computeGlobalSearch(
    state: P2ContentState,
    query: String,
    queue: List<QueueSearchItem> = emptyList(),
    limitPerCategory: Int = KeelP2Limits.DEFAULT_SEARCH_LIMIT,
): GlobalSearchResults {
    val needle = query.trim().lowercase(Locale.US)
    if (needle.isEmpty()) return GlobalSearchResults()
    val limit = limitPerCategory.coerceIn(1, KeelP2Limits.MAX_SEARCH_LIMIT)
    val groups = ArrayList<GlobalSearchGroup>()

    val queueHits = queue.filter { item ->
        item.title.lowercase(Locale.US).contains(needle) ||
            item.uri.lowercase(Locale.US).contains(needle)
    }.take(limit).map { item ->
        GlobalSearchHit(
            category = GlobalSearchCategory.QUEUE,
            title = item.title.ifBlank { P2ContentRepository.displayNameForUri(item.uri) },
            subtitle = P2ContentRepository.displayNameForUri(item.uri),
            uri = item.uri,
            kind = MediaFileClassifier.classifyFileName(item.title) ?: LibraryMediaKind.OTHER,
            durationMs = item.durationMs,
        )
    }
    if (queueHits.isNotEmpty()) groups.add(GlobalSearchGroup(GlobalSearchCategory.QUEUE, queueHits))

    val libraryHits = state.library.filter { item ->
        matchScore(needle, item.title, item.uri) != null
    }.take(limit).map { item ->
        GlobalSearchHit(
            category = GlobalSearchCategory.LIBRARY,
            title = item.title,
            subtitle = item.kind.wire,
            uri = item.uri,
            kind = item.kind,
            mediaId = item.id,
            durationMs = item.durationMs,
        )
    }
    if (libraryHits.isNotEmpty()) {
        groups.add(GlobalSearchGroup(GlobalSearchCategory.LIBRARY, libraryHits))
    }

    val favoriteHits = state.favorites.filter { favorite ->
        matchScore(needle, favorite.title, favorite.uri) != null
    }.take(limit).map { favorite ->
        GlobalSearchHit(
            category = GlobalSearchCategory.FAVORITES,
            title = favorite.title,
            subtitle = MediaFileClassifier.classifyFileName(favorite.title)?.wire
                ?: LibraryMediaKind.OTHER.wire,
            uri = favorite.uri,
            kind = MediaFileClassifier.classifyFileName(favorite.title) ?: LibraryMediaKind.OTHER,
            mediaId = favorite.mediaId,
        )
    }
    if (favoriteHits.isNotEmpty()) {
        groups.add(GlobalSearchGroup(GlobalSearchCategory.FAVORITES, favoriteHits))
    }

    val historyHits = state.history.filter { entry ->
        matchScore(needle, entry.title, entry.uri) != null
    }.take(limit).map { entry ->
        GlobalSearchHit(
            category = GlobalSearchCategory.HISTORY,
            title = entry.title,
            subtitle = MediaFileClassifier.classifyFileName(entry.title)?.wire
                ?: LibraryMediaKind.OTHER.wire,
            uri = entry.uri,
            kind = MediaFileClassifier.classifyFileName(entry.title) ?: LibraryMediaKind.OTHER,
            mediaId = entry.mediaId,
            durationMs = entry.durationMs,
        )
    }
    if (historyHits.isNotEmpty()) {
        groups.add(GlobalSearchGroup(GlobalSearchCategory.HISTORY, historyHits))
    }

    val savedHits = ArrayList<GlobalSearchHit>()
    for (playlist in state.playlists) {
        val playlistNameMatches = playlist.name.lowercase(Locale.US).contains(needle)
        for (entry in playlist.entries) {
            if (!playlistNameMatches &&
                matchScore(needle, entry.title, entry.uri) == null
            ) {
                continue
            }
            savedHits.add(
                GlobalSearchHit(
                    category = GlobalSearchCategory.SAVED,
                    title = entry.title,
                    subtitle = playlist.name,
                    uri = entry.uri,
                    kind = MediaFileClassifier.classifyFileName(entry.title)
                        ?: LibraryMediaKind.OTHER,
                    mediaId = entry.mediaId,
                    durationMs = entry.durationMs,
                )
            )
            if (savedHits.size >= limit) break
        }
        if (savedHits.size >= limit) break
    }
    if (savedHits.isNotEmpty()) {
        groups.add(GlobalSearchGroup(GlobalSearchCategory.SAVED, savedHits))
    }

    return GlobalSearchResults(groups)
}

private fun matchScore(needle: String, title: String, uri: String): Int? {
    if (needle.isEmpty()) return 0
    val titleLower = title.lowercase(Locale.US)
    val uriLower = uri.lowercase(Locale.US)
    return when {
        titleLower == needle -> 100
        titleLower.startsWith(needle) -> 80
        titleLower.contains(needle) -> 60
        uriLower.contains(needle) -> 40
        else -> null
    }
}
