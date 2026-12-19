package io.github.ethanffu.luminaplayer.content

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class AndroidLibrarySupportRobolectricTest {
    private fun context(): Context = ApplicationProvider.getApplicationContext()

    @Test
    fun platformScannerAndMetadataReaderDegradeSafely() {
        val context = context()
        // Missing/invalid content URIs and missing local folders never throw.
        assertNull(
            AndroidMetadataReader(context).probe(
                "content://missing.provider/doc/none.mp4",
                LibraryMediaKind.MOVIE,
                "none.mp4",
            )
        )
        val badTree = SafTreeScanner(AndroidDocumentTreeEnumerator(context)).scan(
            "content://invalid.provider/document/root"
        )
        assertTrue(badTree is LibraryScanResult.Failure)
        val missingLocal = AndroidLibraryScanner(context).scan(
            File(context.filesDir, "missing-library").absolutePath,
            LibrarySourceKind.LOCAL_PATH,
        )
        assertTrue(missingLocal is LibraryScanResult.Failure)
    }

    @Test
    fun appStorageRepositoryAndLocalFolderScannerWorkTogether() {
        val context = context()
        val folder = File(context.filesDir, "test-media").apply { mkdirs() }
        File(folder, "movie.mp4").writeText("not-real-media")
        File(folder, "song.mp3").writeText("not-real-media")
        File(folder, "notes.txt").writeText("ignored")
        val scanned = AndroidLibraryScanner(context).scan(folder.absolutePath, LibrarySourceKind.LOCAL_PATH)
        assertTrue(scanned is LibraryScanResult.Success)
        val success = scanned as LibraryScanResult.Success
        assertEquals(setOf("movie", "song"), success.items.map { it.title }.toSet())
        assertTrue(success.skippedFiles >= 1)

        val repo = P2ContentRepository(context)
        val record = repo.addFolder(folder.absolutePath, "Test Media", LibrarySourceKind.LOCAL_PATH, nowMs = 10)!!
        repo.applyScan(record.id, success.items, success.skippedFiles, nowMs = 20)
        val reloaded = P2ContentRepository(context)
        assertEquals(1, reloaded.state.value.folders.size)
        assertEquals(2, reloaded.state.value.library.size)
        assertTrue(File(context.filesDir, "lumina/p2_content.json").isFile)
    }
}
