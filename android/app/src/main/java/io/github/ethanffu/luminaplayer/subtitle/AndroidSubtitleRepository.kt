package io.github.ethanffu.luminaplayer.subtitle

import android.content.Context
import android.net.Uri
import android.provider.OpenableColumns
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.InputStream
import java.util.Locale

data class LoadedSubtitle(
    val uri: String,
    val displayName: String,
    val format: SubtitleFormat,
    val language: String,
    val mimeType: String,
    val document: SubtitleDocument,
)

/**
 * Android I/O boundary for external subtitles.
 *
 * Discovery is pure ([SubtitleSidecarScanner]); this class stays thin and reads
 * selected SAF `content://` or local `file:` subtitle bytes through
 * `ContentResolver`, then delegates parsing to the pure Kotlin [SubtitleParser].
 * Reads are size-capped so a wrong picker selection cannot exhaust memory.
 */
class AndroidSubtitleRepository(private val context: Context) {
    fun discover(source: MediaSourceInfo?): SubtitleDiscoveryResult =
        SubtitleSidecarScanner.discover(source)

    fun loadPicked(uri: Uri): Result<LoadedSubtitle> = runCatching {
        val displayName = queryDisplayName(uri) ?: uri.lastPathSegment?.substringAfterLast('/') ?: "subtitle"
        val content = readText(uri) ?: error("unable to read $displayName")
        val format = SubtitleFormat.fromExtension(displayName) ?: SubtitleParser.detectFormat(displayName, content)
        val document = SubtitleParser.parse(content, format)
        LoadedSubtitle(
            uri = uri.toString(),
            displayName = displayName,
            format = document.format,
            language = extractLanguageFromName(displayName),
            mimeType = document.format.mimeType,
            document = document,
        )
    }

    fun loadCandidate(candidate: ExternalSubtitleCandidate): Result<LoadedSubtitle> = runCatching {
        val uri = Uri.parse(candidate.uri)
        val content = readText(uri) ?: error("unable to read ${candidate.displayName}")
        val document = SubtitleParser.parse(content, candidate.format)
        LoadedSubtitle(
            uri = candidate.uri,
            displayName = candidate.displayName,
            format = document.format,
            language = candidate.language,
            mimeType = document.format.mimeType,
            document = document,
        )
    }

    private fun queryDisplayName(uri: Uri): String? {
        if (uri.scheme?.lowercase(Locale.US) != "content") {
            val path = SubtitleSidecarScanner.filePathFromUri(uri.toString()) ?: uri.path
            return path?.let { File(it).name } ?: uri.lastPathSegment?.substringAfterLast('/')
        }
        return runCatching {
            context.contentResolver.query(
                uri,
                arrayOf(OpenableColumns.DISPLAY_NAME),
                null,
                null,
                null,
            )?.use { cursor ->
                if (!cursor.moveToFirst()) return@use null
                val index = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME)
                if (index >= 0) cursor.getString(index) else null
            }
        }.getOrNull()
    }

    private fun readText(uri: Uri): String? = runCatching {
        if (uri.scheme?.lowercase(Locale.US) == "file") {
            val path = SubtitleSidecarScanner.filePathFromUri(uri.toString())
                ?: uri.path
                ?: return@runCatching null
            val file = File(path)
            if (!file.isFile || file.length() > MAX_SUBTITLE_BYTES) return@runCatching null
            file.readBytes().toString(Charsets.UTF_8).removePrefix("\uFEFF")
        } else {
            val input = context.contentResolver.openInputStream(uri) ?: return@runCatching null
            input.use { stream ->
                val bytes = readCapped(stream, MAX_SUBTITLE_BYTES) ?: return@use null
                bytes.toString(Charsets.UTF_8).removePrefix("\uFEFF")
            }
        }
    }.getOrNull()

    private fun readCapped(input: InputStream, maxBytes: Int): ByteArray? {
        val output = ByteArrayOutputStream()
        val buffer = ByteArray(8 * 1024)
        var total = 0
        while (true) {
            val read = input.read(buffer)
            if (read < 0) break
            total += read
            if (total > maxBytes) return null
            output.write(buffer, 0, read)
        }
        return output.toByteArray()
    }

    private fun extractLanguageFromName(name: String): String {
        val stem = name.substringBeforeLast('.', name)
        val dot = stem.lastIndexOf('.')
        if (dot <= 0) return ""
        return try {
            SubtitleSidecarScanner.extractLanguage(stem.substring(dot + 1))
        } catch (_: Throwable) {
            ""
        }
    }

    companion object {
        const val MAX_SUBTITLE_BYTES = 5 * 1024 * 1024
    }
}
