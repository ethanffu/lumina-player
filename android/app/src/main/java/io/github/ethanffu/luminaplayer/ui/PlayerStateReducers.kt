package io.github.ethanffu.luminaplayer.ui

import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey
import io.github.ethanffu.luminaplayer.subtitle.SubtitleDiscoveryResult
import io.github.ethanffu.luminaplayer.subtitle.SubtitleDiscoveryStatus

/**
 * Pure subtitle convenience-UI state reducers shared by `PlayerViewModel` and
 * unit tests. Keeping source-switch/scan transitions here prevents stale
 * active-subtitle labels, candidate lists and notices from leaking across
 * media changes.
 */
object PlayerStateReducers {
    fun onSubtitleSourceChanged(state: PlayerUiState): PlayerUiState = state.copy(
        activeExternalSubtitleLabel = null,
        subtitleNotice = null,
        subtitleDiscovery = SubtitleDiscoveryResult(),
    )

    fun onSubtitleScanStarted(
        state: PlayerUiState,
        clearActiveLabel: Boolean = false,
    ): PlayerUiState = state.copy(
        subtitleDiscovery = SubtitleDiscoveryResult(),
        subtitleNotice = null,
        activeExternalSubtitleLabel = if (clearActiveLabel) null else state.activeExternalSubtitleLabel,
    )

    fun onSubtitleScanResult(
        state: PlayerUiState,
        result: SubtitleDiscoveryResult,
    ): PlayerUiState = state.copy(
        subtitleDiscovery = result,
        subtitleNotice = when (result.status) {
            SubtitleDiscoveryStatus.FOUND,
            SubtitleDiscoveryStatus.NOT_FOUND,
            -> null

            SubtitleDiscoveryStatus.UNSUPPORTED_SAF -> PlatformStringKey.SAF_SIDECAR_LIMITATION
            SubtitleDiscoveryStatus.UNSUPPORTED_NETWORK -> PlatformStringKey.NETWORK_SIDECAR_LIMITATION
            SubtitleDiscoveryStatus.NO_MEDIA -> PlatformStringKey.NO_MEDIA_FOR_SUBTITLES
        },
    )

    fun onSubtitleLoaded(state: PlayerUiState, label: String): PlayerUiState = state.copy(
        activeExternalSubtitleLabel = label,
        subtitleNotice = null,
    )

    fun onSubtitleLoadFailed(
        state: PlayerUiState,
        notice: PlatformStringKey,
    ): PlayerUiState = state.copy(subtitleNotice = notice)
}
