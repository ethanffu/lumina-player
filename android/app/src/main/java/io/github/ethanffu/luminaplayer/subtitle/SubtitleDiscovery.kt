package io.github.ethanffu.luminaplayer.subtitle

import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import java.io.File
import java.net.URI
import java.util.Locale

/** One discovered sidecar subtitle candidate matching the mobile P2 model. */
data class ExternalSubtitleCandidate(
    val uri: String,
    val displayName: String,
    val language: String = "",
    val format: SubtitleFormat = SubtitleFormat.OTHER,
    val sizeBytes: Long = 0L,
    val matchScore: Int = 0,
) {
    fun validate(): Boolean =
        uri.isNotBlank() && displayName.isNotBlank() && matchScore in 0..100

    fun mimeType(): String = format.mimeType
}

enum class SubtitleSourceKind {
    LOCAL_PATH,
    CONTENT_URI,
    NETWORK_URI,
    NONE,
}

enum class SubtitleDiscoveryStatus {
    FOUND,
    NOT_FOUND,
    UNSUPPORTED_SAF,
    UNSUPPORTED_NETWORK,
    NO_MEDIA,
}

data class SubtitleDiscoveryResult(
    val candidates: List<ExternalSubtitleCandidate> = emptyList(),
    val scannedDirectories: Int = 0,
    val sourceKind: SubtitleSourceKind = SubtitleSourceKind.NONE,
    val status: SubtitleDiscoveryStatus = SubtitleDiscoveryStatus.NO_MEDIA,
) {
    fun validate(): Boolean {
        val seen = mutableSetOf<String>()
        return candidates.all { candidate ->
            candidate.validate() && seen.add(candidate.uri)
        }
    }
}

/**
 * Honest sidecar subtitle discovery for Android.
 *
 * - Direct local filesystem paths (`local_path` or `file://`) scan the sibling
 *   directory for `<media>.srt/.vtt/.ass/.ssa` and `<media>.<lang>.<ext>` files.
 * - SAF `content://` media selected as a single document has no directory
 *   enumeration contract (`DocumentsContract` only lists children of tree URIs);
 *   discovery reports `UNSUPPORTED_SAF` so the UI explains the limitation and
 *   offers the manual subtitle picker instead of pretending nothing exists.
 * - Network `http(s)` media has no local sibling directory; discovery reports
 *   `UNSUPPORTED_NETWORK`.
 *
 * The shared core `PlaybackCommand::AddExternalSubtitle(PathBuf)` accepts only
 * filesystem paths; Android keeps the SAF `content://` subtitle path inside the
 * shell/Media3 `SubtitleConfiguration` boundary because the Kotlin host consumes
 * a URI. Local `file://` candidates are mapped back to filesystem paths for the
 * bridge/core path (`pathFromFileUri`). No shared contract change is required.
 */
object SubtitleSidecarScanner {
    fun classify(source: MediaSourceInfo?): SubtitleSourceKind {
        if (source == null) return SubtitleSourceKind.NONE
        val localPath = source.localPath?.trim().orEmpty()
        if (localPath.isNotEmpty()) return SubtitleSourceKind.LOCAL_PATH
        val uri = source.uri?.trim().orEmpty()
        if (uri.isEmpty()) return SubtitleSourceKind.NONE
        val lower = uri.lowercase(Locale.US)
        return when {
            lower.startsWith("content://") -> SubtitleSourceKind.CONTENT_URI
            lower.startsWith("file://") || lower.startsWith("file:") -> SubtitleSourceKind.LOCAL_PATH
            lower.startsWith("http://") || lower.startsWith("https://") -> SubtitleSourceKind.NETWORK_URI
            else -> SubtitleSourceKind.NONE
        }
    }

    fun discover(
        source: MediaSourceInfo?,
        directoryLister: (File) -> List<File> = { dir -> dir.listFiles()?.toList() ?: emptyList() },
        sizeOf: (File) -> Long = { it.length() },
    ): SubtitleDiscoveryResult {
        val kind = classify(source)
        return when (kind) {
            SubtitleSourceKind.NONE -> SubtitleDiscoveryResult(
                sourceKind = kind,
                status = SubtitleDiscoveryStatus.NO_MEDIA,
            )

            SubtitleSourceKind.CONTENT_URI -> SubtitleDiscoveryResult(
                sourceKind = kind,
                status = SubtitleDiscoveryStatus.UNSUPPORTED_SAF,
            )

            SubtitleSourceKind.NETWORK_URI -> SubtitleDiscoveryResult(
                sourceKind = kind,
                status = SubtitleDiscoveryStatus.UNSUPPORTED_NETWORK,
            )

            SubtitleSourceKind.LOCAL_PATH -> {
                val localPath = source?.localPath?.trim()?.takeIf { it.isNotEmpty() }
                    ?: filePathFromUri(source?.uri)
                if (localPath.isNullOrBlank()) {
                    SubtitleDiscoveryResult(
                        sourceKind = kind,
                        status = SubtitleDiscoveryStatus.NOT_FOUND,
                    )
                } else {
                    scanLocalPath(localPath, directoryLister, sizeOf)
                }
            }
        }
    }

    fun scanLocalPath(
        localPath: String,
        directoryLister: (File) -> List<File> = { dir -> dir.listFiles()?.toList() ?: emptyList() },
        sizeOf: (File) -> Long = { it.length() },
    ): SubtitleDiscoveryResult {
        val mediaFile = File(localPath)
        val parent = mediaFile.parentFile
        if (parent == null || !parent.isDirectory) {
            return SubtitleDiscoveryResult(
                scannedDirectories = 0,
                sourceKind = SubtitleSourceKind.LOCAL_PATH,
                status = SubtitleDiscoveryStatus.NOT_FOUND,
            )
        }
        val baseName = stripExtension(mediaFile.name)
        if (baseName.isBlank()) {
            return SubtitleDiscoveryResult(
                scannedDirectories = 1,
                sourceKind = SubtitleSourceKind.LOCAL_PATH,
                status = SubtitleDiscoveryStatus.NOT_FOUND,
            )
        }
        val baseLower = baseName.lowercase(Locale.US)
        val candidates = mutableListOf<ExternalSubtitleCandidate>()
        for (file in directoryLister(parent)) {
            if (!file.isFile) continue
            val format = SubtitleFormat.fromExtension(file.name) ?: continue
            val stem = stripExtension(file.name)
            val stemLower = stem.lowercase(Locale.US)
            val suffix = when {
                stemLower == baseLower -> {
                    candidates.add(
                        candidateFor(
                            file = file,
                            format = format,
                            language = "",
                            matchScore = 100,
                            sizeOf = sizeOf,
                        )
                    )
                    continue
                }

                stemLower.startsWith("$baseLower.") -> {
                    stem.substring(baseLower.length + 1)
                }

                stemLower.startsWith("${baseLower}_") -> {
                    stem.substring(baseLower.length + 1)
                }

                stemLower.startsWith("$baseLower-") -> {
                    stem.substring(baseLower.length + 1)
                }

                else -> null
            } ?: continue
            val language = extractLanguage(suffix)
            candidates.add(
                candidateFor(
                    file = file,
                    format = format,
                    language = language,
                    matchScore = if (language.isNotEmpty()) 90 else 80,
                    sizeOf = sizeOf,
                )
            )
        }
        val unique = candidates
            .distinctBy { it.uri }
            .sortedWith(compareByDescending<ExternalSubtitleCandidate> { it.matchScore }
                .thenBy { it.displayName.lowercase(Locale.US) })
        return SubtitleDiscoveryResult(
            candidates = unique,
            scannedDirectories = 1,
            sourceKind = SubtitleSourceKind.LOCAL_PATH,
            status = if (unique.isEmpty()) SubtitleDiscoveryStatus.NOT_FOUND else SubtitleDiscoveryStatus.FOUND,
        )
    }

    private fun candidateFor(
        file: File,
        format: SubtitleFormat,
        language: String,
        matchScore: Int,
        sizeOf: (File) -> Long,
    ): ExternalSubtitleCandidate = ExternalSubtitleCandidate(
        uri = file.absoluteFile.toURI().toString(),
        displayName = file.name,
        language = language,
        format = format,
        sizeBytes = sizeOf(file).coerceAtLeast(0L),
        matchScore = matchScore,
    )

    private fun stripExtension(name: String): String {
        val index = name.lastIndexOf('.')
        return if (index > 0) name.substring(0, index) else name
    }

    private val LANGUAGE_PATTERN = Regex("^([A-Za-z]{2,3}(?:[-_][A-Za-z]{2,4})?)(?=$|[._-])")
    private val NON_LANGUAGE_TOKENS = setOf("forced", "default", "sdh", "cc", "hi")

    fun extractLanguage(suffix: String): String {
        val match = LANGUAGE_PATTERN.find(suffix.trim()) ?: return ""
        val token = match.groupValues[1].replace('_', '-')
        if (token.lowercase(Locale.US) in NON_LANGUAGE_TOKENS) return ""
        return token
    }

    /** Convert a local `file:` URI into a filesystem path; returns null for non-file URIs. */
    fun filePathFromUri(uri: String?): String? {
        val raw = uri?.trim().orEmpty()
        if (raw.isEmpty()) return null
        val lower = raw.lowercase(Locale.US)
        if (!lower.startsWith("file:")) return null
        return try {
            val parsed = URI(raw)
            val path = parsed.path ?: return null
            if (path.length >= 3 && path[0] == '/' && path[2] == ':') path.drop(1) else path
        } catch (_: Throwable) {
            null
        }
    }
}
