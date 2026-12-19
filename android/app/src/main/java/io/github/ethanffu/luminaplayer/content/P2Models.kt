package io.github.ethanffu.luminaplayer.content

import java.net.URLDecoder
import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import java.nio.charset.Charset
import java.nio.charset.CodingErrorAction
import java.util.Locale
import org.json.JSONArray
import org.json.JSONObject

/**
 * Pure Kotlin mirrors of the shared Keel mobile-core P2/P3 models consumed by
 * the Android shell (`crates/lumina-mobile-core/src/models/{library,history}.rs`).
 *
 * The Rust models are not exposed through the JSON bridge today, so the
 * Android shell persists the same canonical snake_case fields, validation rules
 * and resume/search limits in app-private JSON storage. Keep these names and
 * rules aligned with the Keel contract documented in
 * `crates/lumina-mobile-core/docs/mobile-p2p3-ffi-contract.md`.
 */
object KeelP2Limits {
    const val DEFAULT_SEARCH_LIMIT = 50
    const val MAX_SEARCH_LIMIT = 500
    const val MAX_SCAN_DEPTH = 16
}

/** Shared Linux/core resume policy constants, in milliseconds. */
object ResumeRules {
    const val RESUME_MIN_MS = 5_000L
    const val RESUME_END_MARGIN_MS = 10_000L
    const val RESUME_SAVE_INTERVAL_MS = 5_000L

    /**
     * Mirrors `lumina_core::state::resume_decision` (and Keel's library/history
     * contracts): positions in the first 5 seconds or the last 10 seconds are
     * never resumable. Unknown duration (`<= 0`) only applies the start margin.
     */
    fun resumeDecisionMs(positionMs: Long, durationMs: Long): Long? {
        if (positionMs < RESUME_MIN_MS) return null
        if (durationMs > 0) {
            val endMarginStart = durationMs - RESUME_END_MARGIN_MS
            if (positionMs > endMarginStart || positionMs >= durationMs) return null
        }
        return positionMs
    }

    fun progressPercent(positionMs: Long, durationMs: Long): Double? {
        if (durationMs <= 0) return null
        return ((positionMs.toDouble() / durationMs.toDouble()) * 100.0).coerceIn(0.0, 100.0)
    }

    fun sanitizePosition(positionMs: Long, durationMs: Long): Long {
        val safePosition = positionMs.coerceAtLeast(0L)
        return if (durationMs > 0) safePosition.coerceAtMost(durationMs) else safePosition
    }

    fun isCompleted(positionMs: Long, durationMs: Long): Boolean =
        durationMs > 0 && positionMs >= durationMs - 1_000L
}

enum class LibraryMediaKind(val wire: String) {
    MOVIE("movie"),
    EPISODE("episode"),
    AUDIO("audio"),
    OTHER("other");

    companion object {
        fun fromWire(raw: String?): LibraryMediaKind = when (raw?.trim()?.lowercase(Locale.US)) {
            "movie", "film", "video" -> MOVIE
            "episode", "series", "tv" -> EPISODE
            "audio", "music", "song" -> AUDIO
            else -> OTHER
        }
    }
}

data class LibraryEntry(
    val id: String = "",
    val title: String = "",
    val uri: String = "",
    val kind: LibraryMediaKind = LibraryMediaKind.OTHER,
    val durationMs: Long = 0L,
    val positionMs: Long = 0L,
    val lastPlayedUnixMs: Long = 0L,
    val addedUnixMs: Long = 0L,
    val favorite: Boolean = false,
) {
    fun validate(): String? {
        if (id.isBlank()) return "id"
        if (title.isBlank()) return "title"
        if (uri.isBlank()) return "uri"
        if (durationMs > 0 && positionMs > durationMs) return "position_ms"
        return null
    }

    fun progressPercent(): Double? = ResumeRules.progressPercent(positionMs, durationMs)

    fun isResumable(): Boolean =
        positionMs > 0 && (durationMs == 0L || positionMs < durationMs)

    fun resumePoint(): LibraryResumePoint? {
        if (positionMs == 0L && lastPlayedUnixMs == 0L) return null
        return LibraryResumePoint(
            mediaId = id,
            positionMs = positionMs,
            durationMs = durationMs,
            updatedUnixMs = lastPlayedUnixMs,
            completed = durationMs > 0 && positionMs >= durationMs,
        )
    }
}

data class LibraryResumePoint(
    val mediaId: String = "",
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val updatedUnixMs: Long = 0L,
    val completed: Boolean = false,
) {
    fun validate(): String? {
        if (mediaId.isBlank()) return "media_id"
        if (durationMs > 0 && positionMs > durationMs) return "position_ms"
        return null
    }

    fun progressPercent(): Double? = ResumeRules.progressPercent(positionMs, durationMs)

    fun isInProgress(): Boolean =
        !completed && positionMs > 0 && (durationMs == 0L || positionMs < durationMs)
}

enum class LibraryScanStatus(val wire: String) {
    IDLE("idle"),
    RUNNING("running"),
    PAUSED("paused"),
    COMPLETED("completed"),
    FAILED("failed"),
    CANCELLED("cancelled");

    val isTerminal: Boolean
        get() = this == COMPLETED || this == FAILED || this == CANCELLED

    companion object {
        fun fromWire(raw: String?): LibraryScanStatus =
            entries.firstOrNull { it.wire == raw?.trim()?.lowercase(Locale.US) } ?: IDLE
    }
}

data class LibraryScanProgress(
    val status: LibraryScanStatus = LibraryScanStatus.IDLE,
    val totalFiles: Long = 0L,
    val scannedFiles: Long = 0L,
    val importedEntries: Long = 0L,
    val skippedFiles: Long = 0L,
    val failedFiles: Long = 0L,
    val message: String? = null,
) {
    fun validate(): String? {
        if (totalFiles > 0 && scannedFiles > totalFiles) return "scanned_files"
        return null
    }

    fun progressPercent(): Double? =
        if (totalFiles <= 0L) null else (scannedFiles.toDouble() / totalFiles.toDouble()) * 100.0

    val isTerminal: Boolean get() = status.isTerminal
}

data class HistoryEntry(
    val id: String = "",
    val mediaId: String = "",
    val title: String = "",
    val uri: String = "",
    val playedUnixMs: Long = 0L,
    val positionMs: Long = 0L,
    val durationMs: Long = 0L,
    val completed: Boolean = false,
) {
    fun validate(): String? {
        if (id.isBlank()) return "id"
        if (mediaId.isBlank()) return "media_id"
        if (title.isBlank()) return "title"
        if (uri.isBlank()) return "uri"
        if (durationMs > 0 && positionMs > durationMs) return "position_ms"
        return null
    }

    fun progressPercent(): Double? = ResumeRules.progressPercent(positionMs, durationMs)

    fun isResumable(): Boolean = !completed && ResumeRules.resumeDecisionMs(positionMs, durationMs) != null
}

data class PlaylistEntry(
    val mediaId: String = "",
    val title: String = "",
    val uri: String = "",
    val durationMs: Long = 0L,
) {
    fun validate(): String? {
        if (mediaId.isBlank()) return "media_id"
        if (title.isBlank()) return "title"
        if (uri.isBlank()) return "uri"
        return null
    }
}

data class Playlist(
    val id: String = "",
    val name: String = "",
    val entries: List<PlaylistEntry> = emptyList(),
    val createdUnixMs: Long = 0L,
    val updatedUnixMs: Long = 0L,
) {
    fun validate(): String? {
        if (id.isBlank()) return "id"
        if (name.isBlank()) return "name"
        if (createdUnixMs > 0 && updatedUnixMs > 0 && updatedUnixMs < createdUnixMs) {
            return "updated_unix_ms"
        }
        val seen = HashSet<String>()
        for (entry in entries) {
            entry.validate()?.let { return it }
            if (!seen.add(entry.mediaId)) return "entries.media_id"
        }
        return null
    }

    fun len(): Int = entries.size
    fun isEmpty(): Boolean = entries.isEmpty()
}

data class FavoriteEntry(
    val mediaId: String = "",
    val title: String = "",
    val uri: String = "",
    val addedUnixMs: Long = 0L,
) {
    fun validate(): String? {
        if (mediaId.isBlank()) return "media_id"
        if (title.isBlank()) return "title"
        if (uri.isBlank()) return "uri"
        return null
    }
}

data class SearchQuery(
    val text: String = "",
    val kind: LibraryMediaKind? = null,
    val favoritesOnly: Boolean = false,
    val limit: Int = KeelP2Limits.DEFAULT_SEARCH_LIMIT,
    val offset: Int = 0,
) {
    fun validate(): String? {
        if (limit < 0) return "limit"
        if (limit > KeelP2Limits.MAX_SEARCH_LIMIT) return "limit"
        if (offset < 0) return "offset"
        return null
    }

    fun effectiveLimit(): Int = when {
        limit == 0 -> KeelP2Limits.DEFAULT_SEARCH_LIMIT
        limit > KeelP2Limits.MAX_SEARCH_LIMIT -> KeelP2Limits.MAX_SEARCH_LIMIT
        else -> limit
    }

    fun normalizedText(): String = text.trim().lowercase(Locale.US)
    fun isBrowseQuery(): Boolean = text.trim().isEmpty()
}

data class SearchHit(
    val mediaId: String = "",
    val title: String = "",
    val uri: String = "",
    val kind: LibraryMediaKind = LibraryMediaKind.OTHER,
    val score: Int = 0,
) {
    fun validate(): String? {
        if (mediaId.isBlank()) return "media_id"
        if (title.isBlank()) return "title"
        if (uri.isBlank()) return "uri"
        return null
    }
}

data class SearchResultSet(
    val hits: List<SearchHit> = emptyList(),
    val totalMatches: Int = 0,
) {
    fun validate(): String? {
        for (hit in hits) hit.validate()?.let { return it }
        if (totalMatches < hits.size) return "total_matches"
        return null
    }
}

/** Where a library folder entry came from (honestly surfaced in the UI/docs). */
enum class LibrarySourceKind(val wire: String) {
    SAF_TREE("saf_tree"),
    LOCAL_PATH("local_path");

    companion object {
        fun fromWire(raw: String?): LibrarySourceKind? =
            entries.firstOrNull { it.wire == raw?.trim()?.lowercase(Locale.US) }
    }
}

enum class LibraryViewMode(val storageKey: String, val labelKey: String) {
    GRID("grid", "LibraryViewGrid"),
    LIST("list", "LibraryViewList");

    companion object {
        fun fromStorage(value: String?): LibraryViewMode =
            entries.firstOrNull { it.storageKey == value?.trim()?.lowercase(Locale.US) } ?: GRID
    }
}

enum class GlobalSearchCategory(val catalogKey: String) {
    QUEUE("GlobalSearchQueue"),
    LIBRARY("GlobalSearchLibrary"),
    FAVORITES("GlobalSearchFavorites"),
    HISTORY("GlobalSearchHistory"),
    SAVED("GlobalSearchSaved"),
}

data class GlobalSearchHit(
    val category: GlobalSearchCategory,
    val title: String,
    val subtitle: String,
    val uri: String,
    val kind: LibraryMediaKind = LibraryMediaKind.OTHER,
    val mediaId: String = uri,
    val durationMs: Long = 0L,
)

data class GlobalSearchGroup(
    val category: GlobalSearchCategory,
    val hits: List<GlobalSearchHit>,
)

data class GlobalSearchResults(
    val groups: List<GlobalSearchGroup> = emptyList(),
) {
    val totalMatches: Int get() = groups.sumOf { it.hits.size }
    val isEmpty: Boolean get() = totalMatches == 0
}

data class QueueSearchItem(
    val title: String,
    val uri: String,
    val durationMs: Long = 0L,
)

/** Pure media filename/MIME classification matching core extension lists. */
object MediaFileClassifier {
    val VIDEO_EXTENSIONS: Set<String> = setOf(
        "mp4", "mkv", "webm", "mov", "avi", "flv", "ts", "m4v",
    )
    val AUDIO_EXTENSIONS: Set<String> = setOf(
        "mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "cue",
    )
    val MEDIA_EXTENSIONS: Set<String> = VIDEO_EXTENSIONS + AUDIO_EXTENSIONS

    private val episodePattern = Regex("""(?i)(s\d{1,2}e\d{1,3}|\d{1,2}x\d{1,3}|\bep?\d{1,3}\b|episode)""")

    fun extensionOf(name: String): String =
        name.substringAfterLast('.', "").trim().lowercase(Locale.US)

    fun classifyFileName(name: String): LibraryMediaKind? {
        val ext = extensionOf(name)
        return when (ext) {
            in VIDEO_EXTENSIONS ->
                if (episodePattern.containsMatchIn(name)) LibraryMediaKind.EPISODE else LibraryMediaKind.MOVIE
            in AUDIO_EXTENSIONS -> LibraryMediaKind.AUDIO
            else -> null
        }
    }

    fun classify(displayName: String, mimeType: String? = null): LibraryMediaKind? {
        classifyFileName(displayName)?.let { return it }
        val mime = mimeType?.trim()?.lowercase(Locale.US).orEmpty()
        return when {
            mime.startsWith("video/") -> LibraryMediaKind.MOVIE
            mime.startsWith("audio/") -> LibraryMediaKind.AUDIO
            else -> null
        }
    }

    fun titleFromName(name: String): String {
        val trimmed = name.trim()
        val dot = trimmed.lastIndexOf('.')
        val stem = if (dot > 0) trimmed.substring(0, dot) else trimmed
        return stem.ifBlank { trimmed.ifBlank { "Unknown" } }
    }
}

enum class ScanUnsupportedReason {
    BLANK,
    NETWORK_URI,
    SINGLE_DOCUMENT_URI,
    MEDIA_STORE_URI,
    UNSUPPORTED_SCHEME,
    INVALID_LOCAL_PATH,
}

sealed class LibrarySourceInput {
    data class LocalPath(val path: String) : LibrarySourceInput()
    data class SafTree(val uri: String) : LibrarySourceInput()
    data class Unsupported(val reason: ScanUnsupportedReason) : LibrarySourceInput()
}

/**
 * Classifies user-provided folder sources honestly.
 *
 * Android keeps SAF-only document access (no `READ_EXTERNAL_STORAGE`/
 * `READ_MEDIA_*` permissions): SAF document-tree URIs and app-readable local
 * filesystem directories are supported, while single-document `content://`
 * URIs, MediaStore collection URIs and network URLs are rejected with an
 * explicit reason instead of being silently mis-scanned.
 */
object LibrarySourceClassifier {
    fun classify(raw: String): LibrarySourceInput {
        val value = raw.trim()
        if (value.isEmpty()) return LibrarySourceInput.Unsupported(ScanUnsupportedReason.BLANK)
        val lower = value.lowercase(Locale.US)
        return when {
            lower.startsWith("content://") -> classifyContentUri(value)
            lower.startsWith("file://") -> decodeFileUri(value)
                ?.let { LibrarySourceInput.LocalPath(it) }
                ?: LibrarySourceInput.Unsupported(ScanUnsupportedReason.INVALID_LOCAL_PATH)

            lower.startsWith("http://") || lower.startsWith("https://") ->
                LibrarySourceInput.Unsupported(ScanUnsupportedReason.NETWORK_URI)
            lower.startsWith("mediastore://") ||
                lower.startsWith("content-media://") ->
                LibrarySourceInput.Unsupported(ScanUnsupportedReason.MEDIA_STORE_URI)

            value.startsWith("/") ||
                Regex("^[A-Za-z]:[\\\\/].*").matches(value) ->
                LibrarySourceInput.LocalPath(value)

            lower.contains("://") ->
                LibrarySourceInput.Unsupported(ScanUnsupportedReason.UNSUPPORTED_SCHEME)
            else -> LibrarySourceInput.Unsupported(ScanUnsupportedReason.INVALID_LOCAL_PATH)
        }
    }

    private fun classifyContentUri(value: String): LibrarySourceInput {
        val lower = value.lowercase(Locale.US)
        val afterScheme = lower.removePrefix("content://")
        val authority = afterScheme.substringBefore('/')
        return when {
            authority == "media" || lower.startsWith("content://media/") ->
                LibrarySourceInput.Unsupported(ScanUnsupportedReason.MEDIA_STORE_URI)
            afterScheme.contains("/tree/") -> LibrarySourceInput.SafTree(value)
            else -> LibrarySourceInput.Unsupported(ScanUnsupportedReason.SINGLE_DOCUMENT_URI)
        }
    }

    private fun decodeFileUri(value: String): String? {
        val remainder = value.substringAfter("file://", "")
        if (remainder.isEmpty()) return null
        // file:///absolute/path -> /absolute/path; file://localhost/path maybe.
        val withoutHost = when {
            remainder.startsWith("/") -> remainder
            remainder.startsWith("localhost/") -> remainder.removePrefix("localhost")
            else -> return null
        }
        val decoded = percentDecode(withoutHost)
        return decoded.takeIf { it.startsWith("/") || Regex("^[A-Za-z]:[\\\\/].*").matches(it) }
    }

    private fun percentDecode(input: String): String {
        return try {
            // URLDecoder turns '+' into space; protect literal plus signs first.
            URLDecoder.decode(input.replace("+", "%2B"), Charsets.UTF_8.name())
        } catch (_: Throwable) {
            input
        }
    }
}

/** Minimal M3U/M3U8 parser and formatter for the app sandbox + SAF picker. */
object M3uCodec {
    /**
     * Decode raw M3U bytes like core `decode_lyrics_bytes`/playlist import:
     * UTF-8 BOM, UTF-16 LE/BE BOM, strict UTF-8, then GB18030/GBK fallback.
     */
    fun decodeBytes(bytes: ByteArray): String {
        if (bytes.size >= 3 &&
            bytes[0] == 0xEF.toByte() && bytes[1] == 0xBB.toByte() && bytes[2] == 0xBF.toByte()
        ) {
            return String(bytes, 3, bytes.size - 3, Charsets.UTF_8)
        }
        if (bytes.size >= 2 && bytes[0] == 0xFF.toByte() && bytes[1] == 0xFE.toByte()) {
            return String(bytes, 2, bytes.size - 2, Charsets.UTF_16LE)
        }
        if (bytes.size >= 2 && bytes[0] == 0xFE.toByte() && bytes[1] == 0xFF.toByte()) {
            return String(bytes, 2, bytes.size - 2, Charsets.UTF_16BE)
        }
        return try {
            val decoder = Charsets.UTF_8.newDecoder()
                .onMalformedInput(CodingErrorAction.REPORT)
                .onUnmappableCharacter(CodingErrorAction.REPORT)
            decoder.decode(ByteBuffer.wrap(bytes)).toString()
        } catch (_: CharacterCodingException) {
            decodeGb18030(bytes)
        }
    }

    private fun decodeGb18030(bytes: ByteArray): String {
        for (name in listOf("GB18030", "GBK")) {
            try {
                return String(bytes, Charset.forName(name))
            } catch (_: Throwable) {
                // Try next fallback charset.
            }
        }
        return String(bytes, Charsets.UTF_8)
    }

    fun parse(text: String, baseDir: String? = null): List<PlaylistEntry> {
        val entries = ArrayList<PlaylistEntry>()
        val seen = HashSet<String>()
        var pendingTitle: String? = null
        var pendingDurationMs: Long = 0L
        val normalized = text.removePrefix("\uFEFF").replace("\r\n", "\n").replace('\r', '\n')
        for (rawLine in normalized.split('\n')) {
            val line = rawLine.trim()
            if (line.isEmpty()) continue
            if (line.startsWith("#EXTINF:", ignoreCase = true)) {
                val body = line.substringAfter(':')
                val comma = body.indexOf(',')
                val durationPart = if (comma >= 0) body.substring(0, comma) else body
                val seconds = durationPart.trim().toDoubleOrNull()
                pendingDurationMs = if (seconds != null && seconds.isFinite() && seconds > 0.0) {
                    (seconds * 1000.0).toLong()
                } else {
                    0L
                }
                pendingTitle = if (comma >= 0) {
                    body.substring(comma + 1).trim().takeIf { it.isNotEmpty() }
                } else {
                    null
                }
                continue
            }
            if (line.startsWith("#EXTM3U", ignoreCase = true)) continue
            if (line.startsWith("#")) continue
            val resolved = resolveEntryUri(line, baseDir)
            if (resolved.isBlank() || !seen.add(resolved)) {
                pendingTitle = null
                pendingDurationMs = 0L
                continue
            }
            val title = pendingTitle?.takeIf { it.isNotBlank() }
                ?: MediaFileClassifier.titleFromName(
                    resolved.substringBefore('?').substringBefore('#').trimEnd('/').substringAfterLast('/')
                        .ifBlank { resolved }
                )
            entries.add(
                PlaylistEntry(
                    mediaId = resolved,
                    title = title,
                    uri = resolved,
                    durationMs = pendingDurationMs,
                )
            )
            pendingTitle = null
            pendingDurationMs = 0L
        }
        return entries
    }

    fun format(entries: List<PlaylistEntry>, playlistName: String? = null): String {
        val builder = StringBuilder()
        builder.append("#EXTM3U\n")
        if (!playlistName.isNullOrBlank()) {
            builder.append("#PLAYLIST:").append(singleLine(playlistName)).append('\n')
        }
        for (entry in entries) {
            val seconds = if (entry.durationMs > 0) entry.durationMs / 1000.0 else -1.0
            val durationText = if (seconds >= 0.0) seconds.toString().trimEnd('0').trimEnd('.') else "-1"
            val title = singleLine(entry.title.ifBlank { entry.uri.substringAfterLast('/') })
            builder.append("#EXTINF:").append(durationText).append(',').append(title).append('\n')
            builder.append(entry.uri.trim()).append('\n')
        }
        return builder.toString()
    }

    private fun resolveEntryUri(raw: String, baseDir: String?): String {
        val value = raw.trim()
        if (value.contains("://")) return value
        if (value.startsWith("/") || Regex("^[A-Za-z]:[\\\\/].*").matches(value)) return value
        if (baseDir.isNullOrBlank()) return value
        return baseDir.trimEnd('/', '\\') + "/" + value.replace('\\', '/')
    }

    private fun singleLine(value: String): String =
        value.replace('\n', ' ').replace('\r', ' ').trim()
}

/** Snake_case JSON codecs matching the Keel mobile P2 model wire fields. */
object KeelP2Json {
    fun libraryEntryToJson(entry: LibraryEntry): JSONObject = JSONObject()
        .put("id", entry.id)
        .put("title", entry.title)
        .put("uri", entry.uri)
        .put("kind", entry.kind.wire)
        .put("duration_ms", entry.durationMs)
        .put("position_ms", entry.positionMs)
        .put("last_played_unix_ms", entry.lastPlayedUnixMs)
        .put("added_unix_ms", entry.addedUnixMs)
        .put("favorite", entry.favorite)

    fun libraryEntryFromJson(obj: JSONObject): LibraryEntry = LibraryEntry(
        id = obj.optString("id", ""),
        title = obj.optString("title", ""),
        uri = obj.optString("uri", ""),
        kind = LibraryMediaKind.fromWire(obj.optString("kind", "")),
        durationMs = obj.optLong("duration_ms", 0L).coerceAtLeast(0L),
        positionMs = obj.optLong("position_ms", 0L).coerceAtLeast(0L),
        lastPlayedUnixMs = obj.optLong("last_played_unix_ms", 0L).coerceAtLeast(0L),
        addedUnixMs = obj.optLong("added_unix_ms", 0L).coerceAtLeast(0L),
        favorite = obj.optBoolean("favorite", false),
    )

    fun historyEntryToJson(entry: HistoryEntry): JSONObject = JSONObject()
        .put("id", entry.id)
        .put("media_id", entry.mediaId)
        .put("title", entry.title)
        .put("uri", entry.uri)
        .put("played_unix_ms", entry.playedUnixMs)
        .put("position_ms", entry.positionMs)
        .put("duration_ms", entry.durationMs)
        .put("completed", entry.completed)

    fun historyEntryFromJson(obj: JSONObject): HistoryEntry = HistoryEntry(
        id = obj.optString("id", ""),
        mediaId = obj.optString("media_id", ""),
        title = obj.optString("title", ""),
        uri = obj.optString("uri", ""),
        playedUnixMs = obj.optLong("played_unix_ms", 0L).coerceAtLeast(0L),
        positionMs = obj.optLong("position_ms", 0L).coerceAtLeast(0L),
        durationMs = obj.optLong("duration_ms", 0L).coerceAtLeast(0L),
        completed = obj.optBoolean("completed", false),
    )

    fun playlistEntryToJson(entry: PlaylistEntry): JSONObject = JSONObject()
        .put("media_id", entry.mediaId)
        .put("title", entry.title)
        .put("uri", entry.uri)
        .put("duration_ms", entry.durationMs)

    fun playlistEntryFromJson(obj: JSONObject): PlaylistEntry = PlaylistEntry(
        mediaId = obj.optString("media_id", ""),
        title = obj.optString("title", ""),
        uri = obj.optString("uri", ""),
        durationMs = obj.optLong("duration_ms", 0L).coerceAtLeast(0L),
    )

    fun playlistToJson(playlist: Playlist): JSONObject {
        val entries = JSONArray()
        for (entry in playlist.entries) entries.put(playlistEntryToJson(entry))
        return JSONObject()
            .put("id", playlist.id)
            .put("name", playlist.name)
            .put("entries", entries)
            .put("created_unix_ms", playlist.createdUnixMs)
            .put("updated_unix_ms", playlist.updatedUnixMs)
    }

    fun playlistFromJson(obj: JSONObject): Playlist {
        val entries = ArrayList<PlaylistEntry>()
        val array = obj.optJSONArray("entries")
        if (array != null) {
            for (index in 0 until array.length()) {
                val item = array.optJSONObject(index) ?: continue
                entries.add(playlistEntryFromJson(item))
            }
        }
        return Playlist(
            id = obj.optString("id", ""),
            name = obj.optString("name", ""),
            entries = entries,
            createdUnixMs = obj.optLong("created_unix_ms", 0L).coerceAtLeast(0L),
            updatedUnixMs = obj.optLong("updated_unix_ms", 0L).coerceAtLeast(0L),
        )
    }

    fun favoriteToJson(entry: FavoriteEntry): JSONObject = JSONObject()
        .put("media_id", entry.mediaId)
        .put("title", entry.title)
        .put("uri", entry.uri)
        .put("added_unix_ms", entry.addedUnixMs)

    fun favoriteFromJson(obj: JSONObject): FavoriteEntry = FavoriteEntry(
        mediaId = obj.optString("media_id", ""),
        title = obj.optString("title", ""),
        uri = obj.optString("uri", ""),
        addedUnixMs = obj.optLong("added_unix_ms", 0L).coerceAtLeast(0L),
    )
}
