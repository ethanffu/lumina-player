package io.github.ethanffu.luminaplayer.content

import android.content.Context
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.provider.DocumentsContract
import java.io.File
import java.nio.file.Files

/** One media file discovered by a library scan before repository synchronization. */
data class ScannedMedia(
    val uri: String,
    val title: String,
    val kind: LibraryMediaKind,
    val sizeBytes: Long? = null,
    val modifiedUnixMs: Long? = null,
    val durationMs: Long = 0L,
    val width: Int? = null,
    val height: Int? = null,
)

sealed class LibraryScanResult {
    data class Success(
        val items: List<ScannedMedia>,
        val skippedFiles: Int = 0,
    ) : LibraryScanResult()

    data class Failure(val message: String) : LibraryScanResult()
}

data class MediaProbeResult(
    val durationMs: Long = 0L,
    val width: Int? = null,
    val height: Int? = null,
)

/** Optional platform metadata probe seam (MediaMetadataRetriever on Android). */
interface MediaMetadataReader {
    fun probe(uri: String, kind: LibraryMediaKind, displayName: String): MediaProbeResult?
}

data class DocumentNode(
    val documentId: String,
    val uri: String,
    val displayName: String,
    val mimeType: String? = null,
    val sizeBytes: Long? = null,
    val modifiedUnixMs: Long? = null,
    val isDirectory: Boolean = false,
)

interface DocumentTreeEnumerator {
    fun listChildren(treeUri: String, parentDocumentId: String?): List<DocumentNode>
}

/**
 * Recursive local-filesystem folder scanner.
 *
 * Mirrors the core scan invariants that apply to app-readable paths: hidden
 * entries are skipped, traversal depth is capped at 16, symlink cycles are
 * guarded via canonical visited directories, entries are processed
 * deterministically and only media extensions are indexed. Android direct
 * local paths are limited to directories the app can actually read (app
 * sandbox/shared storage paths granted to the process); SAF tree scanning is
 * the normal Android folder source.
 */
class LocalFolderScanner(
    private val metadataReader: MediaMetadataReader? = null,
) {
    fun scan(
        rootPath: String,
        includeHidden: Boolean = false,
        maxDepth: Int = KeelP2Limits.MAX_SCAN_DEPTH,
    ): LibraryScanResult {
        val root = File(rootPath)
        if (!root.exists() || !root.isDirectory) {
            return LibraryScanResult.Failure("local folder is not a readable directory: $rootPath")
        }
        val visited = HashSet<String>()
        val items = ArrayList<ScannedMedia>()
        var skipped = 0

        fun walk(directory: File, depth: Int) {
            val canonicalDir = directory.canonicalFile
            if (!visited.add(canonicalDir.path)) return
            val children = directory.listFiles()
                ?: throw IllegalStateException("cannot read directory: ${directory.path}")
            for (child in children.sortedBy { it.name }) {
                val name = child.name
                if (!includeHidden && name.startsWith(".")) {
                    skipped += 1
                    continue
                }
                val isSymlink = try {
                    Files.isSymbolicLink(child.toPath())
                } catch (_: Throwable) {
                    false
                }
                val target = if (isSymlink) {
                    try {
                        child.canonicalFile
                    } catch (_: Throwable) {
                        skipped += 1
                        continue
                    }
                } else {
                    child
                }
                if (!target.exists()) {
                    skipped += 1
                    continue
                }
                if (target.isDirectory) {
                    if (depth + 1 <= maxDepth) {
                        walk(target, depth + 1)
                    } else {
                        skipped += 1
                    }
                    continue
                }
                if (!target.isFile) continue
                val kind = MediaFileClassifier.classifyFileName(name)
                if (kind == null) {
                    skipped += 1
                    continue
                }
                val canonicalPath = target.canonicalPath
                val probe = metadataReader?.probe(canonicalPath, kind, name)
                items.add(
                    ScannedMedia(
                        uri = canonicalPath,
                        title = MediaFileClassifier.titleFromName(name),
                        kind = kind,
                        sizeBytes = target.length(),
                        modifiedUnixMs = target.lastModified(),
                        durationMs = probe?.durationMs?.coerceAtLeast(0L) ?: 0L,
                        width = probe?.width?.takeIf { it > 0 },
                        height = probe?.height?.takeIf { it > 0 },
                    )
                )
            }
        }

        return try {
            walk(root, 0)
            LibraryScanResult.Success(items.sortedBy { it.uri }, skipped)
        } catch (error: Throwable) {
            LibraryScanResult.Failure(error.message ?: error.javaClass.simpleName)
        }
    }
}

/**
 * Recursive SAF document-tree scanner backed by a [DocumentTreeEnumerator].
 *
 * The enumerator is queried through [DocumentsContract] on Android and can be
 * replaced by a fake in JVM tests. Tree root children are listed with
 * `parentDocumentId == null`; each child carries its own document URI so
 * persisted entries remain directly playable/queryable through Media3.
 */
class SafTreeScanner(
    private val enumerator: DocumentTreeEnumerator,
    private val metadataReader: MediaMetadataReader? = null,
) {
    fun scan(
        treeUri: String,
        includeHidden: Boolean = false,
        maxDepth: Int = KeelP2Limits.MAX_SCAN_DEPTH,
    ): LibraryScanResult {
        val visited = HashSet<String>()
        val items = ArrayList<ScannedMedia>()
        var skipped = 0

        fun walk(parentDocumentId: String?, depth: Int) {
            val children = enumerator.listChildren(treeUri, parentDocumentId)
            for (node in children.sortedBy { it.displayName }) {
                if (!includeHidden && node.displayName.startsWith(".")) {
                    skipped += 1
                    continue
                }
                if (!visited.add(node.documentId)) {
                    skipped += 1
                    continue
                }
                if (node.isDirectory) {
                    if (depth + 1 <= maxDepth) {
                        walk(node.documentId, depth + 1)
                    } else {
                        skipped += 1
                    }
                    continue
                }
                if (node.uri.isBlank()) {
                    skipped += 1
                    continue
                }
                val kind = MediaFileClassifier.classify(node.displayName, node.mimeType)
                if (kind == null) {
                    skipped += 1
                    continue
                }
                val probe = metadataReader?.probe(node.uri, kind, node.displayName)
                items.add(
                    ScannedMedia(
                        uri = node.uri,
                        title = MediaFileClassifier.titleFromName(node.displayName),
                        kind = kind,
                        sizeBytes = node.sizeBytes,
                        modifiedUnixMs = node.modifiedUnixMs,
                        durationMs = probe?.durationMs?.coerceAtLeast(0L) ?: 0L,
                        width = probe?.width?.takeIf { it > 0 },
                        height = probe?.height?.takeIf { it > 0 },
                    )
                )
            }
        }

        return try {
            walk(null, 0)
            LibraryScanResult.Success(items.sortedBy { it.uri }, skipped)
        } catch (error: Throwable) {
            LibraryScanResult.Failure(error.message ?: error.javaClass.simpleName)
        }
    }
}

/** Android ContentResolver/DocumentsContract implementation of SAF tree listing. */
class AndroidDocumentTreeEnumerator(
    private val context: Context,
) : DocumentTreeEnumerator {
    override fun listChildren(treeUri: String, parentDocumentId: String?): List<DocumentNode> {
        val tree = Uri.parse(treeUri)
        val parentId = parentDocumentId ?: DocumentsContract.getTreeDocumentId(tree)
        val childrenUri = DocumentsContract.buildChildDocumentsUriUsingTree(tree, parentId)
        val projection = arrayOf(
            DocumentsContract.Document.COLUMN_DOCUMENT_ID,
            DocumentsContract.Document.COLUMN_DISPLAY_NAME,
            DocumentsContract.Document.COLUMN_MIME_TYPE,
            DocumentsContract.Document.COLUMN_SIZE,
            DocumentsContract.Document.COLUMN_LAST_MODIFIED,
        )
        val result = ArrayList<DocumentNode>()
        context.contentResolver.query(childrenUri, projection, null, null, null)?.use { cursor ->
            val idIndex = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DOCUMENT_ID)
            val nameIndex = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_DISPLAY_NAME)
            val mimeIndex = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_MIME_TYPE)
            val sizeIndex = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_SIZE)
            val modifiedIndex = cursor.getColumnIndex(DocumentsContract.Document.COLUMN_LAST_MODIFIED)
            while (cursor.moveToNext()) {
                if (idIndex < 0 || nameIndex < 0) continue
                val documentId = cursor.getString(idIndex) ?: continue
                val displayName = cursor.getString(nameIndex) ?: documentId
                val mimeType = if (mimeIndex >= 0) cursor.getString(mimeIndex) else null
                val sizeBytes = if (sizeIndex >= 0 && !cursor.isNull(sizeIndex)) {
                    cursor.getLong(sizeIndex)
                } else {
                    null
                }
                val modified = if (modifiedIndex >= 0 && !cursor.isNull(modifiedIndex)) {
                    cursor.getLong(modifiedIndex)
                } else {
                    null
                }
                val documentUri = DocumentsContract.buildDocumentUriUsingTree(tree, documentId)
                result.add(
                    DocumentNode(
                        documentId = documentId,
                        uri = documentUri.toString(),
                        displayName = displayName,
                        mimeType = mimeType,
                        sizeBytes = sizeBytes?.takeIf { it >= 0L },
                        modifiedUnixMs = modified?.takeIf { it >= 0L },
                        isDirectory = mimeType == DocumentsContract.Document.MIME_TYPE_DIR,
                    )
                )
            }
        }
        return result
    }
}

/** Best-effort MediaMetadataRetriever duration/dimension probe; never throws. */
class AndroidMetadataReader(
    private val context: Context,
) : MediaMetadataReader {
    override fun probe(
        uri: String,
        kind: LibraryMediaKind,
        displayName: String,
    ): MediaProbeResult? {
        val retriever = MediaMetadataRetriever()
        return try {
            if (uri.contains("://")) {
                retriever.setDataSource(context, Uri.parse(uri))
            } else {
                retriever.setDataSource(uri)
            }
            val durationMs = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_DURATION)
                ?.trim()
                ?.toLongOrNull()
                ?.coerceAtLeast(0L)
                ?: 0L
            val width = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)
                ?.trim()
                ?.toIntOrNull()
                ?.takeIf { it > 0 }
            val height = retriever.extractMetadata(MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)
                ?.trim()
                ?.toIntOrNull()
                ?.takeIf { it > 0 }
            if (durationMs == 0L && width == null && height == null) {
                null
            } else {
                MediaProbeResult(durationMs = durationMs, width = width, height = height)
            }
        } catch (_: Throwable) {
            null
        } finally {
            try {
                retriever.release()
            } catch (_: Throwable) {
                // Already released or unsupported on this device.
            }
        }
    }
}

/** Android shell entry point wiring SAF/local scanners and the metadata probe. */
class AndroidLibraryScanner(
    context: Context,
) {
    private val appContext = context.applicationContext
    private val metadataReader = AndroidMetadataReader(appContext)

    fun scan(
        uri: String,
        kind: LibrarySourceKind,
        includeHidden: Boolean = false,
    ): LibraryScanResult = when (kind) {
        LibrarySourceKind.SAF_TREE -> SafTreeScanner(
            enumerator = AndroidDocumentTreeEnumerator(appContext),
            metadataReader = metadataReader,
        ).scan(uri, includeHidden)

        LibrarySourceKind.LOCAL_PATH -> LocalFolderScanner(metadataReader).scan(
            rootPath = uri,
            includeHidden = includeHidden,
        )
    }
}
