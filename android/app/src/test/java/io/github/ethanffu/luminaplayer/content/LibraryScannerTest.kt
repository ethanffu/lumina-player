package io.github.ethanffu.luminaplayer.content

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class LibraryScannerTest {
    @get:Rule
    val temporaryFolder = TemporaryFolder()

    private class FakeMetadataReader : MediaMetadataReader {
        override fun probe(uri: String, kind: LibraryMediaKind, displayName: String): MediaProbeResult? {
            if (displayName.contains("broken")) return null
            return MediaProbeResult(
                durationMs = if (displayName.contains("short")) 15_000 else 120_000,
                width = if (kind == LibraryMediaKind.AUDIO) null else 1920,
                height = if (kind == LibraryMediaKind.AUDIO) null else 1080,
            )
        }
    }

    @Test
    fun localFolderScannerRecursesFiltersSkipsHiddenAndHonorsDepthLimit() {
        val root = temporaryFolder.newFolder("library")
        File(root, "b.mp4").writeText("b")
        File(root, "a.MP4").writeText("aa")
        File(root, "song.mp3").writeText("song")
        File(root, "notes.txt").writeText("text")
        File(root, ".hidden.mp4").writeText("hidden")
        File(root, ".hiddenDir").mkdirs()
        File(root, ".hiddenDir/secret.mp4").writeText("secret")
        val sub = File(root, "sub").apply { mkdirs() }
        File(sub, "clip.S01E01.mkv").writeText("clip")
        val deep = File(sub, "deep").apply { mkdirs() }
        File(deep, "too-deep.mp4").writeText("deep")

        val scanner = LocalFolderScanner(FakeMetadataReader())
        val result = scanner.scan(root.absolutePath)
        assertTrue(result is LibraryScanResult.Success)
        val success = result as LibraryScanResult.Success
        val names = success.items.map { File(it.uri).name }
        assertEquals(
            listOf("a.MP4", "b.mp4", "song.mp3", "clip.S01E01.mkv", "too-deep.mp4"),
            names,
        )
        assertEquals(
            listOf("a", "b", "song", "clip.S01E01", "too-deep"),
            success.items.map { it.title },
        )
        assertEquals(
            listOf(
                LibraryMediaKind.MOVIE,
                LibraryMediaKind.MOVIE,
                LibraryMediaKind.AUDIO,
                LibraryMediaKind.EPISODE,
                LibraryMediaKind.MOVIE,
            ),
            success.items.map { it.kind },
        )
        val video = success.items.first { it.title == "b" }
        assertEquals(120_000L, video.durationMs)
        assertEquals(1920, video.width)
        assertEquals(1080, video.height)
        assertTrue(video.sizeBytes != null && video.sizeBytes!! > 0)
        assertTrue(video.modifiedUnixMs != null && video.modifiedUnixMs!! > 0)
        val audio = success.items.first { it.title == "song" }
        assertEquals(120_000L, audio.durationMs)
        assertEquals(null, audio.width)
        // hidden file, hidden directory, hidden dir contents, notes.txt and deeper dir skipped.
        assertTrue(success.skippedFiles >= 3)
        assertTrue(success.items.none { it.uri.contains(".hidden") || it.title == "notes" })

        val shallow = scanner.scan(root.absolutePath, maxDepth = 0) as LibraryScanResult.Success
        assertEquals(setOf("a.MP4", "b.mp4", "song.mp3"), shallow.items.map { File(it.uri).name }.toSet())
        assertTrue(shallow.items.none { it.uri.contains("sub") })
        val oneLevel = scanner.scan(root.absolutePath, maxDepth = 1) as LibraryScanResult.Success
        assertEquals(
            setOf("a.MP4", "b.mp4", "song.mp3", "clip.S01E01.mkv"),
            oneLevel.items.map { File(it.uri).name }.toSet(),
        )
        assertTrue(oneLevel.items.none { it.title == "too-deep" })
    }

    @Test
    fun localFolderScannerReportsMissingDirectoryAndHandlesMetadataFailures() {
        val result = LocalFolderScanner().scan(File(temporaryFolder.root, "missing").absolutePath)
        assertTrue(result is LibraryScanResult.Failure)

        val root = temporaryFolder.newFolder("broken")
        File(root, "broken.mp4").writeText("x")
        val scanned = LocalFolderScanner(FakeMetadataReader()).scan(root.absolutePath)
        assertTrue(scanned is LibraryScanResult.Success)
        val item = (scanned as LibraryScanResult.Success).items.single()
        assertEquals(0L, item.durationMs)
        assertEquals(null, item.width)
    }

    @Test
    fun localFolderScannerGuardsSymlinkCycles() {
        val root = temporaryFolder.newFolder("symlinks")
        File(root, "movie.mp4").writeText("x")
        val sub = File(root, "sub").apply { mkdirs() }
        File(sub, "clip.mp4").writeText("y")
        val link = File(sub, "loop").toPath()
        val created = try {
            Files.createSymbolicLink(link, root.toPath())
            true
        } catch (_: Throwable) {
            false
        }
        val result = LocalFolderScanner().scan(root.absolutePath)
        assertTrue(result is LibraryScanResult.Success)
        val names = (result as LibraryScanResult.Success).items.map { File(it.uri).name }
        assertEquals(listOf("movie.mp4", "clip.mp4"), names)
        if (!created) {
            // On hosts without symlink privileges the scan still succeeds cleanly.
            assertNotNull(result)
        }
    }

    private class FakeEnumerator(
        private val children: Map<String?, List<DocumentNode>>,
        private val failOnParent: String? = null,
        private val failRoot: Boolean = false,
    ) : DocumentTreeEnumerator {
        override fun listChildren(treeUri: String, parentDocumentId: String?): List<DocumentNode> {
            if (failRoot && parentDocumentId == null) {
                throw SecurityException("permission denied for root")
            }
            if (failOnParent != null && parentDocumentId == failOnParent) {
                throw SecurityException("permission denied for $parentDocumentId")
            }
            return children[parentDocumentId] ?: emptyList()
        }
    }

    private fun node(
        id: String,
        name: String,
        mime: String? = null,
        dir: Boolean = false,
        size: Long? = 10L,
    ) = DocumentNode(
        documentId = id,
        uri = if (dir) "" else "content://provider/tree/root/document/$id",
        displayName = name,
        mimeType = if (dir) "vnd.android.document/directory" else mime,
        sizeBytes = size,
        modifiedUnixMs = 1_700_000_000_000,
        isDirectory = dir,
    )

    @Test
    fun safTreeScannerWalksNestedDocumentsAndFiltersMedia() {
        val treeUri = "content://com.android.externalstorage.documents/tree/primary%3AMovies"
        val enumerator = FakeEnumerator(
            mapOf(
                null to listOf(
                    node("root-video", "movie.mp4", "video/mp4", size = 2048),
                    node("root-hidden", ".hidden.mp4", "video/mp4"),
                    node("root-dir", "Shows", dir = true),
                    node("root-notes", "readme.txt", "text/plain"),
                    node("root-audio", "song.flac", "audio/flac"),
                    node("root-dup", "movie.mp4", "video/mp4"),
                ),
                "root-dir" to listOf(
                    node("episode", "Show.S01E01.mkv", "video/x-matroska"),
                    node("deep-dir", "Season 2", dir = true),
                ),
                "deep-dir" to listOf(node("deep-video", "S02E01.webm", "video/webm")),
            )
        )
        // The fake URI builder uses documentId, so the second "movie.mp4" node
        // is a distinct document and should be indexed; duplicate document ids
        // are rejected by visited tracking (tested below).
        val scanner = SafTreeScanner(enumerator, FakeMetadataReader())
        val result = scanner.scan(treeUri, maxDepth = 1)
        assertTrue(result is LibraryScanResult.Success)
        val success = result as LibraryScanResult.Success
        val titles = success.items.map { it.title }.sorted()
        assertEquals(listOf("Show.S01E01", "movie", "movie", "song"), titles)
        val video = success.items.first { it.title == "movie" && it.uri.endsWith("root-video") }
        assertEquals("content://provider/tree/root/document/root-video", video.uri)
        assertEquals(LibraryMediaKind.MOVIE, video.kind)
        assertEquals(2048L, video.sizeBytes)
        assertEquals(120_000L, video.durationMs)
        assertTrue(success.skippedFiles >= 3) // hidden, non-media and deeper directory

        // Depth 2 includes the nested Season 2 episode.
        val deeper = scanner.scan(treeUri, maxDepth = 2) as LibraryScanResult.Success
        assertTrue(deeper.items.any { it.title == "S02E01" })

        // Duplicate document IDs (a directory re-listing the same id) are skipped.
        val duplicate = SafTreeScanner(
            FakeEnumerator(
                mapOf(
                    null to listOf(
                        node("a", "a.mp4", "video/mp4"),
                        node("dup", "dupdir", dir = true),
                    ),
                    "dup" to listOf(node("dup", "nested.mp4", "video/mp4")),
                )
            )
        ).scan(treeUri)
        assertTrue(duplicate is LibraryScanResult.Success)
        val duplicateTitles = (duplicate as LibraryScanResult.Success).items.map { it.title }
        assertEquals(listOf("a"), duplicateTitles)
    }

    @Test
    fun safTreeScannerReportsEnumeratorFailuresWithoutCrashing() {
        val failing = FakeEnumerator(emptyMap(), failRoot = true)
        val result = SafTreeScanner(failing).scan(
            "content://com.android.externalstorage.documents/tree/primary%3AMovies"
        )
        assertTrue(result is LibraryScanResult.Failure)
        assertTrue((result as LibraryScanResult.Failure).message.contains("permission denied"))

        val empty = SafTreeScanner(FakeEnumerator(emptyMap())).scan(
            "content://com.android.externalstorage.documents/tree/primary%3AMovies"
        )
        assertTrue(empty is LibraryScanResult.Success)
        assertTrue((empty as LibraryScanResult.Success).items.isEmpty())
    }
}
