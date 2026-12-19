package io.github.ethanffu.luminaplayer.ui

import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey
import io.github.ethanffu.luminaplayer.subtitle.ExternalSubtitleCandidate
import io.github.ethanffu.luminaplayer.subtitle.SubtitleDiscoveryResult
import io.github.ethanffu.luminaplayer.subtitle.SubtitleDiscoveryStatus
import io.github.ethanffu.luminaplayer.subtitle.SubtitleFormat
import io.github.ethanffu.luminaplayer.subtitle.SubtitleSourceKind
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class PlayerStateReducersTest {
    private val candidate = ExternalSubtitleCandidate(
        uri = "file:///media/a.en.srt",
        displayName = "a.en.srt",
        language = "en",
        format = SubtitleFormat.SRT,
        matchScore = 90,
    )
    private val found = SubtitleDiscoveryResult(
        candidates = listOf(candidate),
        scannedDirectories = 1,
        sourceKind = SubtitleSourceKind.LOCAL_PATH,
        status = SubtitleDiscoveryStatus.FOUND,
    )

    @Test
    fun sourceSwitchResetsActiveLabelNoticeAndCandidates() {
        val loadedState = PlayerUiState(
            subtitleDiscovery = found,
            activeExternalSubtitleLabel = "a.en.srt",
            subtitleNotice = PlatformStringKey.SUBTITLE_PARSE_FAILED,
        )
        val switched = PlayerStateReducers.onSubtitleSourceChanged(loadedState)
        assertNull(switched.activeExternalSubtitleLabel)
        assertNull(switched.subtitleNotice)
        assertTrue(switched.subtitleDiscovery.candidates.isEmpty())
        assertEquals(SubtitleDiscoveryStatus.NO_MEDIA, switched.subtitleDiscovery.status)
    }

    @Test
    fun scanStartClearsStaleCandidatesAndNoticeBeforeIoCompletes() {
        val state = PlayerUiState(
            subtitleDiscovery = found,
            activeExternalSubtitleLabel = "a.en.srt",
            subtitleNotice = PlatformStringKey.SUBTITLE_PARSE_FAILED,
        )
        val manualScan = PlayerStateReducers.onSubtitleScanStarted(state)
        assertTrue(manualScan.subtitleDiscovery.candidates.isEmpty())
        assertNull(manualScan.subtitleNotice)
        assertEquals("a.en.srt", manualScan.activeExternalSubtitleLabel)

        val sourceScan = PlayerStateReducers.onSubtitleScanStarted(state, clearActiveLabel = true)
        assertNull(sourceScan.activeExternalSubtitleLabel)
        assertNull(sourceScan.subtitleNotice)
        assertTrue(sourceScan.subtitleDiscovery.candidates.isEmpty())
    }

    @Test
    fun scanResultsReplaceNoticeForAllStatuses() {
        val stale = PlayerUiState(subtitleNotice = PlatformStringKey.SUBTITLE_PARSE_FAILED)
        val notFound = PlayerStateReducers.onSubtitleScanResult(
            stale,
            SubtitleDiscoveryResult(
                status = SubtitleDiscoveryStatus.NOT_FOUND,
                sourceKind = SubtitleSourceKind.LOCAL_PATH,
                scannedDirectories = 1,
            ),
        )
        assertNull(notFound.subtitleNotice)
        assertEquals(SubtitleDiscoveryStatus.NOT_FOUND, notFound.subtitleDiscovery.status)

        val saf = PlayerStateReducers.onSubtitleScanResult(
            stale,
            SubtitleDiscoveryResult(
                status = SubtitleDiscoveryStatus.UNSUPPORTED_SAF,
                sourceKind = SubtitleSourceKind.CONTENT_URI,
            ),
        )
        assertEquals(PlatformStringKey.SAF_SIDECAR_LIMITATION, saf.subtitleNotice)

        val network = PlayerStateReducers.onSubtitleScanResult(
            stale,
            SubtitleDiscoveryResult(
                status = SubtitleDiscoveryStatus.UNSUPPORTED_NETWORK,
                sourceKind = SubtitleSourceKind.NETWORK_URI,
            ),
        )
        assertEquals(PlatformStringKey.NETWORK_SIDECAR_LIMITATION, network.subtitleNotice)

        val noMedia = PlayerStateReducers.onSubtitleScanResult(
            stale,
            SubtitleDiscoveryResult(status = SubtitleDiscoveryStatus.NO_MEDIA),
        )
        assertEquals(PlatformStringKey.NO_MEDIA_FOR_SUBTITLES, noMedia.subtitleNotice)

        val foundResult = PlayerStateReducers.onSubtitleScanResult(stale, found)
        assertNull(foundResult.subtitleNotice)
        assertEquals(1, foundResult.subtitleDiscovery.candidates.size)
    }

    @Test
    fun fullMediaSwitchSequenceClearsStaleLoadedSubtitleForMediaB() {
        var state = PlayerUiState(
            subtitleDiscovery = found,
            activeExternalSubtitleLabel = "a.en.srt",
            subtitleNotice = null,
        )
        // Open media B (local file with no sidecars): source change -> scan start -> NOT_FOUND.
        state = PlayerStateReducers.onSubtitleSourceChanged(state)
        state = PlayerStateReducers.onSubtitleScanStarted(state, clearActiveLabel = true)
        state = PlayerStateReducers.onSubtitleScanResult(
            state,
            SubtitleDiscoveryResult(
                status = SubtitleDiscoveryStatus.NOT_FOUND,
                sourceKind = SubtitleSourceKind.LOCAL_PATH,
                scannedDirectories = 1,
            ),
        )
        assertNull(state.activeExternalSubtitleLabel)
        assertNull(state.subtitleNotice)
        assertTrue(state.subtitleDiscovery.candidates.isEmpty())
        assertEquals(SubtitleDiscoveryStatus.NOT_FOUND, state.subtitleDiscovery.status)
    }

    @Test
    fun loadSuccessAndFailureUpdateLabelAndNotice() {
        val loaded = PlayerStateReducers.onSubtitleLoaded(
            PlayerUiState(subtitleNotice = PlatformStringKey.SAF_SIDECAR_LIMITATION),
            "b.zh.srt",
        )
        assertEquals("b.zh.srt", loaded.activeExternalSubtitleLabel)
        assertNull(loaded.subtitleNotice)

        val failed = PlayerStateReducers.onSubtitleLoadFailed(
            loaded,
            PlatformStringKey.EMPTY_SUBTITLE_CUES,
        )
        assertEquals("b.zh.srt", failed.activeExternalSubtitleLabel)
        assertEquals(PlatformStringKey.EMPTY_SUBTITLE_CUES, failed.subtitleNotice)
    }
}
