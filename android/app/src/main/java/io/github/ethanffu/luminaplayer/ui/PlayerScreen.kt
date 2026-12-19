package io.github.ethanffu.luminaplayer.ui

import android.graphics.Typeface
import android.view.View
import androidx.activity.compose.BackHandler
import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.focusable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.CaptionStyleCompat
import androidx.media3.ui.PlayerView
import io.github.ethanffu.luminaplayer.R
import io.github.ethanffu.luminaplayer.i18n.LanguagePreference
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey
import io.github.ethanffu.luminaplayer.input.AppScreen
import io.github.ethanffu.luminaplayer.input.ShortcutAction
import io.github.ethanffu.luminaplayer.input.ShortcutDispatcher
import io.github.ethanffu.luminaplayer.input.ShortcutMapping
import io.github.ethanffu.luminaplayer.input.ShortcutUiState
import io.github.ethanffu.luminaplayer.capability.AndroidExemptions
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import io.github.ethanffu.luminaplayer.model.PlaylistState
import io.github.ethanffu.luminaplayer.model.PlayerTime
import io.github.ethanffu.luminaplayer.player.DirectUrl
import io.github.ethanffu.luminaplayer.model.TrackInfo
import io.github.ethanffu.luminaplayer.subtitle.ExternalSubtitleCandidate
import io.github.ethanffu.luminaplayer.subtitle.SubtitleStyle
import io.github.ethanffu.luminaplayer.subtitle.SubtitleStylePreset
import io.github.ethanffu.luminaplayer.theme.AccentPalette
import io.github.ethanffu.luminaplayer.theme.ThemeMode
import java.util.Locale
import kotlin.math.abs
import kotlin.math.roundToInt

/**
 * Root focus/key wrapper for player shortcuts.
 *
 * Shortcuts are dispatched only when this root player surface itself is the
 * active focus target, no dialog is open, and the key is not a focus-navigation
 * key. When a child button/input/modal is focused, preview handling returns
 * false so Compose controls keep D-pad/Tab/Space/Enter behavior.
 */
@Composable
internal fun PlayerShortcutRoot(
    screen: AppScreen,
    fullscreen: Boolean,
    dialogOpen: Boolean,
    onShortcutAction: (ShortcutAction, Double, Double) -> Unit,
    modifier: Modifier = Modifier,
    content: @Composable () -> Unit,
) {
    var rootFocused by remember { mutableStateOf(false) }
    val focusRequester = remember { FocusRequester() }
    LaunchedEffect(Unit) {
        runCatching { focusRequester.requestFocus() }
    }
    Box(
        modifier = modifier
            .fillMaxSize()
            .focusRequester(focusRequester)
            .onFocusChanged { state -> rootFocused = state.isFocused }
            .focusable()
            .onPreviewKeyEvent { event ->
                val native = event.nativeKeyEvent
                if (
                    native.action != android.view.KeyEvent.ACTION_DOWN ||
                    dialogOpen ||
                    !rootFocused
                ) {
                    return@onPreviewKeyEvent false
                }
                val result = ShortcutDispatcher.dispatch(
                    state = ShortcutUiState(
                        screen = screen,
                        fullscreen = fullscreen,
                        hasFocus = rootFocused,
                    ),
                    keyCode = native.keyCode,
                    ctrl = native.isCtrlPressed,
                    alt = native.isAltPressed,
                    meta = native.isMetaPressed,
                )
                if (!result.handled) {
                    false
                } else {
                    result.action?.let { action ->
                        onShortcutAction(action, result.seekDeltaSeconds, result.volumeDeltaPercent)
                    }
                    true
                }
            },
    ) {
        content()
    }
}

/** Top-level Compose player screen for the Android player shell. */
@Composable
fun PlayerScreen(
    uiState: PlayerUiState,
    player: Player,
    onTogglePlayback: () -> Unit,
    onStop: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onSeek: (Double) -> Unit,
    onVolumeChange: (Double) -> Unit,
    onToggleMute: () -> Unit,
    onSpeedChange: (Double) -> Unit,
    onSelectAudioTrack: (Long?) -> Unit,
    onSelectSubtitleTrack: (Long?) -> Unit,
    onPlayIndex: (Int) -> Unit,
    onRemoveQueueItem: (Int) -> Unit,
    onClearQueue: () -> Unit,
    onCycleRepeat: () -> Unit,
    onOpenMedia: () -> Unit,
    onAddToQueue: () -> Unit,
    onOpenUrl: (String) -> Unit,
    onResumeLastSource: () -> Unit,
    onToggleFullscreen: () -> Unit,
    onDismissMessage: () -> Unit,
    onViewportChanged: (Int, Int) -> Unit,
    onThemeModeChange: (ThemeMode) -> Unit,
    onAccentPaletteChange: (AccentPalette) -> Unit,
    onLanguagePreferenceChange: (LanguagePreference) -> Unit,
    onDiscoverSubtitles: () -> Unit,
    onSelectSubtitleCandidate: (ExternalSubtitleCandidate) -> Unit,
    onPickSubtitleFile: () -> Unit,
    onApplySubtitleStylePreset: (SubtitleStylePreset) -> Unit,
    onUpdateSubtitleStyle: ((SubtitleStyle) -> SubtitleStyle) -> Unit,
    onShortcutAction: (ShortcutAction, Double, Double) -> Unit,
    onSetScreen: (AppScreen) -> Unit,
    p2Actions: P2Actions = P2Actions(),
) {
    var showUrlDialog by rememberSaveable { mutableStateOf(false) }
    var showAudioDialog by rememberSaveable { mutableStateOf(false) }
    var showSubtitleDialog by rememberSaveable { mutableStateOf(false) }
    val snapshot = uiState.snapshot
    val locale = uiState.locale
    val dialogOpen = showUrlDialog || showAudioDialog || showSubtitleDialog

    BackHandler(
        enabled = !dialogOpen && (uiState.fullscreen || uiState.screen != AppScreen.PLAYER)
    ) {
        onShortcutAction(ShortcutAction.BACK_OR_EXIT_FULLSCREEN, 0.0, 0.0)
    }

    PlayerShortcutRoot(
        screen = uiState.screen,
        fullscreen = uiState.fullscreen,
        dialogOpen = dialogOpen,
        onShortcutAction = onShortcutAction,
    ) {
        BoxWithConstraints(modifier = Modifier.fillMaxSize()) {
        val viewportWidth = constraints.maxWidth
        val viewportHeight = constraints.maxHeight
        LaunchedEffect(viewportWidth, viewportHeight) {
            onViewportChanged(viewportWidth, viewportHeight)
        }
        if (uiState.fullscreen) {
            FullscreenContent(
                uiState = uiState,
                player = player,
                onTogglePlayback = onTogglePlayback,
                onStop = onStop,
                onPrevious = onPrevious,
                onNext = onNext,
                onSeek = onSeek,
                onToggleFullscreen = onToggleFullscreen,
            )
        } else {
            NormalContent(
                uiState = uiState,
                player = player,
                onTogglePlayback = onTogglePlayback,
                onStop = onStop,
                onPrevious = onPrevious,
                onNext = onNext,
                onSeek = onSeek,
                onVolumeChange = onVolumeChange,
                onToggleMute = onToggleMute,
                onSpeedChange = onSpeedChange,
                onShowAudioTracks = { showAudioDialog = true },
                onShowSubtitleTracks = { showSubtitleDialog = true },
                onPlayIndex = onPlayIndex,
                onRemoveQueueItem = onRemoveQueueItem,
                onClearQueue = onClearQueue,
                onCycleRepeat = onCycleRepeat,
                onOpenMedia = onOpenMedia,
                onAddToQueue = onAddToQueue,
                onShowUrlDialog = { showUrlDialog = true },
                onResumeLastSource = onResumeLastSource,
                onToggleFullscreen = onToggleFullscreen,
                onDismissMessage = onDismissMessage,
                onThemeModeChange = onThemeModeChange,
                onAccentPaletteChange = onAccentPaletteChange,
                onLanguagePreferenceChange = onLanguagePreferenceChange,
                onDiscoverSubtitles = onDiscoverSubtitles,
                onSelectSubtitleCandidate = onSelectSubtitleCandidate,
                onPickSubtitleFile = onPickSubtitleFile,
                onApplySubtitleStylePreset = onApplySubtitleStylePreset,
                onUpdateSubtitleStyle = onUpdateSubtitleStyle,
                onSetScreen = onSetScreen,
                p2Actions = p2Actions,
            )
        }
        }
    }

    if (showUrlDialog) {
        UrlDialog(
            onDismiss = { showUrlDialog = false },
            onOpen = { url ->
                showUrlDialog = false
                onOpenUrl(url)
            },
        )
    }
    if (showAudioDialog) {
        TrackSelectionDialog(
            title = luminaResourceString(R.string.audio_track),
            tracks = snapshot.audioTracks,
            noneLabel = luminaResourceString(R.string.audio_track_auto),
            onSelect = { id ->
                showAudioDialog = false
                onSelectAudioTrack(id)
            },
            onDismiss = { showAudioDialog = false },
        )
    }
    if (showSubtitleDialog) {
        TrackSelectionDialog(
            title = luminaResourceString(R.string.subtitle_track),
            tracks = snapshot.subtitleTracks,
            noneLabel = luminaResourceString(R.string.subtitles_off),
            onSelect = { id ->
                showSubtitleDialog = false
                onSelectSubtitleTrack(id)
            },
            onDismiss = { showSubtitleDialog = false },
        )
    }
}

@Composable
private fun NormalContent(
    uiState: PlayerUiState,
    player: Player,
    onTogglePlayback: () -> Unit,
    onStop: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onSeek: (Double) -> Unit,
    onVolumeChange: (Double) -> Unit,
    onToggleMute: () -> Unit,
    onSpeedChange: (Double) -> Unit,
    onShowAudioTracks: () -> Unit,
    onShowSubtitleTracks: () -> Unit,
    onPlayIndex: (Int) -> Unit,
    onRemoveQueueItem: (Int) -> Unit,
    onClearQueue: () -> Unit,
    onCycleRepeat: () -> Unit,
    onOpenMedia: () -> Unit,
    onAddToQueue: () -> Unit,
    onShowUrlDialog: () -> Unit,
    onResumeLastSource: () -> Unit,
    onToggleFullscreen: () -> Unit,
    onDismissMessage: () -> Unit,
    onThemeModeChange: (ThemeMode) -> Unit,
    onAccentPaletteChange: (AccentPalette) -> Unit,
    onLanguagePreferenceChange: (LanguagePreference) -> Unit,
    onDiscoverSubtitles: () -> Unit,
    onSelectSubtitleCandidate: (ExternalSubtitleCandidate) -> Unit,
    onPickSubtitleFile: () -> Unit,
    onApplySubtitleStylePreset: (SubtitleStylePreset) -> Unit,
    onUpdateSubtitleStyle: ((SubtitleStyle) -> SubtitleStyle) -> Unit,
    onSetScreen: (AppScreen) -> Unit,
    p2Actions: P2Actions,
) {
    val snapshot = uiState.snapshot
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp),
    ) {
        Text(
            text = luminaResourceString(R.string.app_name),
            style = MaterialTheme.typography.headlineSmall,
        )
        BridgeStatusBanner(uiState = uiState, onDismissMessage = onDismissMessage)
        P2NoticeBanner(uiState = uiState, actions = p2Actions)

        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            for (screen in AppScreen.entries) {
                val label = luminaString(screen.labelKey)
                if (uiState.screen == screen) {
                    Button(onClick = { onSetScreen(screen) }) { Text(label) }
                } else {
                    OutlinedButton(onClick = { onSetScreen(screen) }) { Text(label) }
                }
            }
        }

        when (uiState.screen) {
            AppScreen.PLAYER -> {
                Row(
                    modifier = Modifier.horizontalScroll(rememberScrollState()),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    Button(onClick = onOpenMedia) {
                        Text(luminaResourceString(R.string.open_media))
                    }
                    OutlinedButton(onClick = onAddToQueue) {
                        Text(luminaResourceString(R.string.add_to_queue))
                    }
                    OutlinedButton(onClick = onShowUrlDialog) {
                        Text(luminaResourceString(R.string.open_url))
                    }
                    if (!uiState.lastSourceUri.isNullOrBlank()) {
                        OutlinedButton(onClick = onResumeLastSource) {
                            Text(luminaResourceString(R.string.resume_last_source))
                        }
                    }
                }

                PlayerSurface(
                    player = player,
                    subtitleStyle = uiState.subtitleStyle,
                    subtitleVisible = snapshot.subtitleVisible,
                    modifier = Modifier
                        .fillMaxWidth()
                        .aspectRatio(16f / 9f),
                )

                Row(verticalAlignment = Alignment.CenterVertically) {
                    val titleText = snapshot.title.takeIf { it.isNotBlank() }
                        ?: luminaResourceString(R.string.no_media)
                    Text(
                        text = titleText,
                        style = MaterialTheme.typography.titleMedium,
                        maxLines = 2,
                        overflow = TextOverflow.Ellipsis,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = statusLabel(snapshot.status),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.secondary,
                    )
                }
                if (snapshot.buffering) {
                    val bufferingPercent = snapshot.bufferingPercent
                    val bufferingText = if (bufferingPercent != null) {
                        luminaResourceString(R.string.buffering_percent, bufferingPercent)
                    } else {
                        luminaResourceString(R.string.buffering)
                    }
                    Text(text = bufferingText, style = MaterialTheme.typography.bodySmall)
                }

                TransportControls(
                    snapshot = snapshot,
                    fullscreen = false,
                    onTogglePlayback = onTogglePlayback,
                    onStop = onStop,
                    onPrevious = onPrevious,
                    onNext = onNext,
                    onSeek = onSeek,
                    onToggleFullscreen = onToggleFullscreen,
                )

                VolumeAndSpeedControls(
                    snapshot = snapshot,
                    onVolumeChange = onVolumeChange,
                    onToggleMute = onToggleMute,
                    onSpeedChange = onSpeedChange,
                )

                TracksCard(
                    snapshot = snapshot,
                    onShowAudioTracks = onShowAudioTracks,
                    onShowSubtitleTracks = onShowSubtitleTracks,
                )

                SubtitleDiscoveryCard(
                    uiState = uiState,
                    onDiscoverSubtitles = onDiscoverSubtitles,
                    onSelectSubtitleCandidate = onSelectSubtitleCandidate,
                    onPickSubtitleFile = onPickSubtitleFile,
                )
            }

            AppScreen.LIBRARY -> P2LibraryScreen(uiState = uiState, actions = p2Actions)
            AppScreen.HISTORY -> P2HistoryScreen(uiState = uiState, actions = p2Actions)
            AppScreen.PLAYLISTS -> P2PlaylistsScreen(uiState = uiState, actions = p2Actions)
            AppScreen.FAVORITES -> P2FavoritesScreen(uiState = uiState, actions = p2Actions)
            AppScreen.SEARCH -> P2SearchScreen(uiState = uiState, actions = p2Actions)

            AppScreen.QUEUE -> {
                P2QueueOptionsRow(actions = p2Actions)
                PlaylistCard(
                    playlist = snapshot.playlist,
                    onPlayIndex = onPlayIndex,
                    onRemoveQueueItem = onRemoveQueueItem,
                    onClearQueue = onClearQueue,
                    onCycleRepeat = onCycleRepeat,
                )
            }

            AppScreen.SETTINGS -> {
                ThemeLocaleCard(
                    uiState = uiState,
                    onThemeModeChange = onThemeModeChange,
                    onAccentPaletteChange = onAccentPaletteChange,
                    onLanguagePreferenceChange = onLanguagePreferenceChange,
                )
                SubtitleAppearanceCard(
                    style = uiState.subtitleStyle,
                    onApplyPreset = onApplySubtitleStylePreset,
                    onUpdateStyle = onUpdateSubtitleStyle,
                )
                ShortcutsCard(uiState = uiState)
                ExemptionsCard(uiState = uiState)
                Text(
                    text = luminaResourceString(R.string.settings_saved_note),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

@Composable
private fun FullscreenContent(
    uiState: PlayerUiState,
    player: Player,
    onTogglePlayback: () -> Unit,
    onStop: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onSeek: (Double) -> Unit,
    onToggleFullscreen: () -> Unit,
) {
    val snapshot = uiState.snapshot
    Column(
        modifier = Modifier
            .fillMaxSize()
            .background(Color.Black),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(horizontal = 12.dp, vertical = 8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            val titleText = snapshot.title.takeIf { it.isNotBlank() }
                ?: luminaResourceString(R.string.no_media)
            Text(
                text = titleText,
                color = Color.White,
                style = MaterialTheme.typography.titleMedium,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
                modifier = Modifier.weight(1f),
            )
            TextButton(onClick = onToggleFullscreen) {
                Text(
                    text = luminaResourceString(R.string.action_exit_fullscreen),
                    color = Color.White,
                )
            }
        }
        PlayerSurface(
            player = player,
            subtitleStyle = uiState.subtitleStyle,
            subtitleVisible = snapshot.subtitleVisible,
            modifier = Modifier
                .fillMaxWidth()
                .weight(1f),
        )
        Surface(color = Color.Black) {
            Column(modifier = Modifier.padding(12.dp)) {
                TransportControls(
                    snapshot = snapshot,
                    fullscreen = true,
                    onTogglePlayback = onTogglePlayback,
                    onStop = onStop,
                    onPrevious = onPrevious,
                    onNext = onNext,
                    onSeek = onSeek,
                    onToggleFullscreen = onToggleFullscreen,
                )
            }
        }
    }
}

@OptIn(UnstableApi::class)
@Composable
private fun PlayerSurface(
    player: Player,
    subtitleStyle: SubtitleStyle,
    subtitleVisible: Boolean,
    modifier: Modifier = Modifier,
) {
    AndroidView(
        modifier = modifier.background(Color.Black),
        factory = { context ->
            PlayerView(context).apply {
                useController = false
                resizeMode = AspectRatioFrameLayout.RESIZE_MODE_FIT
                this.player = player
                applySubtitleStyle(this, subtitleStyle, subtitleVisible)
            }
        },
        update = { view ->
            view.player = player
            applySubtitleStyle(view, subtitleStyle, subtitleVisible)
        },
    )
}

@OptIn(UnstableApi::class)
private fun applySubtitleStyle(view: PlayerView, style: SubtitleStyle, visible: Boolean) {
    val subtitleView = view.subtitleView ?: return
    val normalized = style.normalized()
    subtitleView.visibility = if (visible) View.VISIBLE else View.INVISIBLE
    subtitleView.setApplyEmbeddedStyles(false)
    subtitleView.setApplyEmbeddedFontSizes(false)
    subtitleView.setFractionalTextSize((normalized.fontScalePercent / 100.0).toFloat(), false)
    subtitleView.setBottomPaddingFraction(
        (normalized.verticalMarginPercent / 100.0).toFloat().coerceIn(0f, 0.5f)
    )
    val textColor = (0xFF000000.toInt()) or normalized.textColorRgb
    val bgAlpha = (normalized.backgroundOpacityPercent.coerceIn(0.0, 100.0) / 100.0 * 255.0)
        .roundToInt()
        .coerceIn(0, 255)
    val backgroundColor = (bgAlpha shl 24)
    val outlineColor = (0xFF000000.toInt()) or normalized.outlineColorRgb
    val edgeType = if (normalized.outlineEnabled) {
        CaptionStyleCompat.EDGE_TYPE_OUTLINE
    } else {
        CaptionStyleCompat.EDGE_TYPE_NONE
    }
    val typeface = if (normalized.bold) Typeface.DEFAULT_BOLD else Typeface.DEFAULT
    subtitleView.setStyle(
        CaptionStyleCompat(
            textColor,
            backgroundColor,
            0,
            edgeType,
            outlineColor,
            typeface,
        )
    )
}

@Composable
private fun BridgeStatusBanner(uiState: PlayerUiState, onDismissMessage: () -> Unit) {
    if (!uiState.bridgeAvailable) {
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text(text = luminaResourceString(R.string.bridge_unavailable))
                val error = uiState.bridgeError
                if (error != null) {
                    Text(
                        text = error.displayText(uiState.locale),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        }
    } else if (!uiState.bridgeInitialized) {
        Text(
            text = luminaResourceString(R.string.bridge_initializing),
            style = MaterialTheme.typography.bodySmall,
        )
    } else {
        val version = uiState.bridgeVersion
        if (!version.isNullOrBlank()) {
            Text(
                text = luminaResourceString(R.string.bridge_version, version),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        val error = uiState.bridgeError
        if (error != null) {
            Text(
                text = error.displayText(uiState.locale),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.error,
            )
        }
    }
    val message = uiState.message
    if (!message.isNullOrBlank()) {
        Card(modifier = Modifier.fillMaxWidth()) {
            Row(
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 4.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = message,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = onDismissMessage) {
                    Text(luminaResourceString(R.string.close_message))
                }
            }
        }
    }
}

@Composable
private fun TransportControls(
    snapshot: BridgeSnapshot,
    fullscreen: Boolean,
    onTogglePlayback: () -> Unit,
    onStop: () -> Unit,
    onPrevious: () -> Unit,
    onNext: () -> Unit,
    onSeek: (Double) -> Unit,
    onToggleFullscreen: () -> Unit,
) {
    var dragging by remember { mutableStateOf(false) }
    var dragSeconds by remember { mutableStateOf(0f) }
    val duration = snapshot.duration.takeIf { it.isFinite() && it > 0.0 }?.toFloat() ?: 0f
    val current = if (dragging) dragSeconds else snapshot.position.toFloat().coerceAtLeast(0f)
    val max = if (duration > 0f) duration else 1f
    val sliderValue = current.coerceIn(0f, max)

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            OutlinedButton(onClick = onPrevious, enabled = snapshot.playlist.canGoPrevious()) {
                Text(luminaResourceString(R.string.action_previous))
            }
            Button(onClick = onTogglePlayback) {
                Text(
                    if (snapshot.status == "playing") {
                        luminaResourceString(R.string.action_pause)
                    } else {
                        luminaResourceString(R.string.action_play)
                    }
                )
            }
            OutlinedButton(onClick = onStop, enabled = snapshot.hasMedia) {
                Text(luminaResourceString(R.string.action_stop))
            }
            OutlinedButton(onClick = onNext, enabled = snapshot.playlist.canGoNext()) {
                Text(luminaResourceString(R.string.action_next))
            }
            if (!fullscreen) {
                OutlinedButton(onClick = onToggleFullscreen) {
                    Text(luminaResourceString(R.string.action_fullscreen))
                }
            }
        }
        Slider(
            value = sliderValue,
            onValueChange = { value ->
                dragging = true
                dragSeconds = value
            },
            onValueChangeFinished = {
                dragging = false
                onSeek(dragSeconds.toDouble())
            },
            valueRange = 0f..max,
            enabled = snapshot.hasMedia && duration > 0f,
            modifier = Modifier.fillMaxWidth(),
        )
        Text(
            text = luminaResourceString(
                R.string.position_format,
                PlayerTime.formatTime(sliderValue.toDouble()),
                PlayerTime.formatTime(snapshot.duration),
            ),
            style = MaterialTheme.typography.bodySmall,
        )
    }
}

@Composable
private fun VolumeAndSpeedControls(
    snapshot: BridgeSnapshot,
    onVolumeChange: (Double) -> Unit,
    onToggleMute: () -> Unit,
    onSpeedChange: (Double) -> Unit,
) {
    var volumeDragging by remember { mutableStateOf(false) }
    var volumeDraft by remember { mutableStateOf(snapshot.volume.toFloat()) }
    LaunchedEffect(snapshot.volume) {
        if (!volumeDragging) {
            volumeDraft = snapshot.volume.toFloat()
        }
    }
    val volumeValue = (
        if (volumeDragging) volumeDraft else snapshot.volume.toFloat()
        ).coerceIn(0f, 100f)
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = luminaResourceString(
                    R.string.volume_label,
                    PlayerTime.clampVolumePercent(volumeValue.toDouble()),
                ),
                style = MaterialTheme.typography.labelLarge,
            )
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                Slider(
                    value = volumeValue,
                    onValueChange = { value ->
                        volumeDragging = true
                        volumeDraft = value
                    },
                    onValueChangeFinished = {
                        volumeDragging = false
                        onVolumeChange(volumeDraft.toDouble())
                    },
                    valueRange = 0f..100f,
                    modifier = Modifier.weight(1f),
                )
                OutlinedButton(onClick = onToggleMute) {
                    Text(
                        if (snapshot.muted) {
                            luminaResourceString(R.string.action_unmute)
                        } else {
                            luminaResourceString(R.string.action_mute)
                        }
                    )
                }
            }
            Text(
                text = luminaResourceString(R.string.speed_label),
                style = MaterialTheme.typography.labelLarge,
            )
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (speed in SPEED_PRESETS) {
                    val label = luminaResourceString(
                        R.string.speed_format,
                        PlayerTime.formatSpeedNumber(speed),
                    )
                    val selected = abs(snapshot.speed - speed) < 0.01
                    if (selected) {
                        Button(onClick = { onSpeedChange(speed) }) { Text(label) }
                    } else {
                        OutlinedButton(onClick = { onSpeedChange(speed) }) { Text(label) }
                    }
                }
            }
        }
    }
}

@Composable
private fun TracksCard(
    snapshot: BridgeSnapshot,
    onShowAudioTracks: () -> Unit,
    onShowSubtitleTracks: () -> Unit,
) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = luminaResourceString(R.string.section_tracks),
                style = MaterialTheme.typography.titleMedium,
            )
            val activeAudio = snapshot.audioTracks
                .firstOrNull { it.id == snapshot.activeAudioTrack }
            val audioLabel = if (activeAudio != null) {
                trackLabel(activeAudio)
            } else {
                luminaResourceString(R.string.audio_track_auto)
            }
            val activeSubtitle = snapshot.subtitleTracks
                .firstOrNull { it.id == snapshot.activeSubtitleTrack }
            val subtitleLabel = if (activeSubtitle != null) {
                trackLabel(activeSubtitle)
            } else {
                luminaResourceString(R.string.subtitles_off)
            }
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(
                    onClick = onShowAudioTracks,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = luminaResourceString(R.string.audio_track_selected, audioLabel),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                OutlinedButton(
                    onClick = onShowSubtitleTracks,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = luminaResourceString(R.string.subtitle_track_selected, subtitleLabel),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            if (!snapshot.hasMedia) {
                Text(
                    text = luminaResourceString(R.string.no_media_tracks),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
        }
    }
}

@Composable
private fun SubtitleDiscoveryCard(
    uiState: PlayerUiState,
    onDiscoverSubtitles: () -> Unit,
    onSelectSubtitleCandidate: (ExternalSubtitleCandidate) -> Unit,
    onPickSubtitleFile: () -> Unit,
) {
    val discovery = uiState.subtitleDiscovery
    val locale = uiState.locale
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = luminaString("P2SubtitleDiscovery"),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = luminaString("P2SubtitleDiscoveryHint"),
                style = MaterialTheme.typography.bodySmall,
            )
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                OutlinedButton(
                    onClick = onDiscoverSubtitles,
                    enabled = uiState.snapshot.hasMedia,
                ) {
                    Text(luminaString("P2SubtitleDiscovery"))
                }
                Button(onClick = onPickSubtitleFile) {
                    Text(luminaString("LoadExternalSubtitle"))
                }
            }
            if (!uiState.snapshot.hasMedia) {
                Text(
                    text = luminaString("OpenMediaBeforeSubtitles"),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            uiState.subtitleNotice?.let { notice ->
                Text(
                    text = LuminaStrings.platform(notice, locale),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.error,
                )
            }
            uiState.activeExternalSubtitleLabel?.let { label ->
                Text(
                    text = LuminaStrings.format("OsdSubtitleLoaded", locale, label),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.primary,
                )
            }
            if (discovery.status.name == "NOT_FOUND" && uiState.subtitleNotice == null) {
                Text(
                    text = luminaString("P2SubtitlesNotFound"),
                    style = MaterialTheme.typography.bodySmall,
                )
            }
            for (candidate in discovery.candidates) {
                val selected = candidate.displayName == uiState.activeExternalSubtitleLabel
                val label = buildString {
                    append(candidate.displayName)
                    if (candidate.language.isNotBlank()) append(" · ${candidate.language}")
                    append(" · ${LuminaStrings.subtitleFormatLabel(candidate.format, locale)}")
                }
                if (selected) {
                    Button(
                        onClick = { onSelectSubtitleCandidate(candidate) },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                } else {
                    OutlinedButton(
                        onClick = { onSelectSubtitleCandidate(candidate) },
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(label, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
        }
    }
}

@Composable
private fun ThemeLocaleCard(
    uiState: PlayerUiState,
    onThemeModeChange: (ThemeMode) -> Unit,
    onAccentPaletteChange: (AccentPalette) -> Unit,
    onLanguagePreferenceChange: (LanguagePreference) -> Unit,
) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = luminaString("P2ThemeLocale"),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = luminaString("P2ThemeLocaleHint"),
                style = MaterialTheme.typography.bodySmall,
            )
            Text(
                text = luminaString("SettingsThemeMode"),
                style = MaterialTheme.typography.labelLarge,
            )
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (mode in ThemeMode.entries) {
                    val selected = uiState.themeMode == mode
                    val label = luminaString(mode.labelKey)
                    if (selected) {
                        Button(onClick = { onThemeModeChange(mode) }) { Text(label) }
                    } else {
                        OutlinedButton(onClick = { onThemeModeChange(mode) }) { Text(label) }
                    }
                }
            }
            Text(
                text = luminaString("SettingsAccent"),
                style = MaterialTheme.typography.labelLarge,
            )
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (accent in AccentPalette.entries) {
                    val selected = uiState.accentPalette == accent
                    val label = buildString {
                        append("● ")
                        append(luminaString(accent.labelKey))
                    }
                    if (selected) {
                        Button(onClick = { onAccentPaletteChange(accent) }) { Text(label) }
                    } else {
                        OutlinedButton(onClick = { onAccentPaletteChange(accent) }) { Text(label) }
                    }
                }
            }
            Text(
                text = luminaString("SettingsLanguage"),
                style = MaterialTheme.typography.labelLarge,
            )
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (preference in LanguagePreference.entries) {
                    val selected = uiState.languagePreference == preference
                    val label = luminaString(preference.labelKey)
                    if (selected) {
                        Button(onClick = { onLanguagePreferenceChange(preference) }) { Text(label) }
                    } else {
                        OutlinedButton(onClick = { onLanguagePreferenceChange(preference) }) { Text(label) }
                    }
                }
            }
        }
    }
}

@Composable
private fun SubtitleAppearanceCard(
    style: SubtitleStyle,
    onApplyPreset: (SubtitleStylePreset) -> Unit,
    onUpdateStyle: ((SubtitleStyle) -> SubtitleStyle) -> Unit,
) {
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = luminaString("P2SubtitleStyling"),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = luminaString("P2SubtitleStylingHint"),
                style = MaterialTheme.typography.bodySmall,
            )
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (preset in SubtitleStylePreset.entries) {
                    OutlinedButton(onClick = { onApplyPreset(preset) }) {
                        Text(luminaString(preset.labelKey))
                    }
                }
            }
            Text(
                text = "${luminaString("SettingsSubtitleScale")} ${style.fontScalePercent.roundToInt()}%",
                style = MaterialTheme.typography.labelLarge,
            )
            Slider(
                value = style.fontScalePercent.toFloat().coerceIn(50f, 300f),
                onValueChange = { value ->
                    onUpdateStyle { it.copy(fontScalePercent = value.toDouble()) }
                },
                valueRange = 50f..300f,
                modifier = Modifier.fillMaxWidth(),
            )
            Text(
                text = "${luminaString("SettingsSubtitlePosition")} ${style.verticalMarginPercent.roundToInt()}%",
                style = MaterialTheme.typography.labelLarge,
            )
            Slider(
                value = style.verticalMarginPercent.toFloat().coerceIn(0f, 50f),
                onValueChange = { value ->
                    onUpdateStyle { it.copy(verticalMarginPercent = value.toDouble()) }
                },
                valueRange = 0f..50f,
                modifier = Modifier.fillMaxWidth(),
            )
            Text(
                text = luminaString("SettingsSubtitleColor"),
                style = MaterialTheme.typography.labelLarge,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                for (color in SUBTITLE_TEXT_COLORS) {
                    val selected = style.textColorRgb == color
                    val label = String.format(Locale.US, "#%06X", color)
                    if (selected) {
                        Button(onClick = { onUpdateStyle { it.copy(textColorRgb = color) } }) {
                            Text(label)
                        }
                    } else {
                        OutlinedButton(onClick = { onUpdateStyle { it.copy(textColorRgb = color) } }) {
                            Text(label)
                        }
                    }
                }
            }
            Text(
                text = "${luminaString("SettingsSubtitleBgOpacity")} ${style.backgroundOpacityPercent.roundToInt()}%",
                style = MaterialTheme.typography.labelLarge,
            )
            Slider(
                value = style.backgroundOpacityPercent.toFloat().coerceIn(0f, 100f),
                onValueChange = { value ->
                    onUpdateStyle { it.copy(backgroundOpacityPercent = value.toDouble()) }
                },
                valueRange = 0f..100f,
                modifier = Modifier.fillMaxWidth(),
            )
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedButton(onClick = { onUpdateStyle { it.copy(outlineEnabled = !it.outlineEnabled) } }) {
                    Text(
                        "${luminaString("SettingsSubtitleBorderSize")}: " +
                            luminaString(if (style.outlineEnabled) "On" else "Off")
                    )
                }
                OutlinedButton(onClick = { onUpdateStyle { it.copy(bold = !it.bold) } }) {
                    Text(
                        "${luminaString("SettingsSubtitleBold")}: " +
                            luminaString(if (style.bold) "On" else "Off")
                    )
                }
            }
        }
    }
}

@Composable
private fun ShortcutsCard(uiState: PlayerUiState) {
    val locale = uiState.locale
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Text(
                text = luminaString("P2KeyboardShortcuts"),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = luminaString("P2ShortcutsHint"),
                style = MaterialTheme.typography.bodySmall,
            )
            Text(
                text = LuminaStrings.platform(PlatformStringKey.SHORTCUTS_HELP, locale),
                style = MaterialTheme.typography.bodySmall,
            )
            for (entry in ShortcutMapping.helpEntries()) {
                Row(
                    modifier = Modifier.fillMaxWidth(),
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.SpaceBetween,
                ) {
                    Text(
                        text = luminaString(entry.action.labelKey),
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    Text(
                        text = entry.keys.joinToString(" / ") { key ->
                            ShortcutMapping.keyLabel(key, locale)
                        },
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.primary,
                    )
                }
            }
        }
    }
}

@Composable
private fun ExemptionsCard(uiState: PlayerUiState) {
    val capabilities = uiState.capabilities
    Card(modifier = Modifier.fillMaxWidth()) {
        Column(
            modifier = Modifier.padding(12.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Text(
                text = luminaString("CapabilitySettingsUnavailableHint"),
                style = MaterialTheme.typography.titleMedium,
            )
            Text(
                text = luminaString("ExemptExplanationHint"),
                style = MaterialTheme.typography.bodySmall,
            )
            for (id in AndroidExemptions.orderedIds) {
                val exemption = capabilities.exemption(id)
                val copy = capabilities.exemptionCopy(id)
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(
                        text = luminaString(copy.titleKey),
                        style = MaterialTheme.typography.labelLarge,
                    )
                    OutlinedButton(
                        onClick = {},
                        enabled = false,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(luminaString("ExemptActionUnavailable"))
                    }
                    Text(
                        text = luminaString(copy.unavailableKey),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                    Text(
                        text = luminaString(copy.hintKey),
                        style = MaterialTheme.typography.bodySmall,
                    )
                    Text(
                        text = luminaString("ExemptDisabledNote") + " " +
                            LuminaStrings.exemptionReasonLabel(exemption.reasonKey, uiState.locale),
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
            val unsupported = capabilities.unsupportedDecisions()
            if (unsupported.isNotEmpty()) {
                Text(
                    text = luminaString("CapabilityBackendUnsupported"),
                    style = MaterialTheme.typography.labelLarge,
                )
                for (decision in unsupported) {
                    OutlinedButton(
                        onClick = {},
                        enabled = false,
                        modifier = Modifier.fillMaxWidth(),
                    ) {
                        Text(
                            text = LuminaStrings.capabilityGroupLabel(
                                decision.group,
                                uiState.locale,
                            ) + " — " + luminaString("CapabilityBackendUnsupported"),
                            maxLines = 1,
                            overflow = TextOverflow.Ellipsis,
                        )
                    }
                }
            }
        }
    }
}

@Composable
private fun PlaylistCard(
    playlist: PlaylistState,
    onPlayIndex: (Int) -> Unit,
    onRemoveQueueItem: (Int) -> Unit,
    onClearQueue: () -> Unit,
    onCycleRepeat: () -> Unit,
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
                    text = luminaResourceString(R.string.section_playlist),
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = onCycleRepeat) {
                    Text(
                        luminaResourceString(
                            R.string.repeat_mode_format,
                            repeatLabel(playlist.repeat),
                        )
                    )
                }
                TextButton(
                    onClick = onClearQueue,
                    enabled = playlist.items.isNotEmpty(),
                ) {
                    Text(luminaResourceString(R.string.action_clear_queue))
                }
            }
            Text(
                text = if (playlist.items.size == 1) {
                    luminaResourceString(R.string.playlist_count_one)
                } else {
                    luminaResourceString(R.string.playlist_count, playlist.items.size)
                },
                style = MaterialTheme.typography.bodySmall,
            )
            if (playlist.items.isEmpty()) {
                Text(
                    text = luminaResourceString(R.string.queue_empty),
                    style = MaterialTheme.typography.bodySmall,
                )
            } else {
                playlist.items.forEachIndexed { index, item ->
                    val selected = playlist.cursor == index
                    val rawTitle = item.title.takeIf { it.isNotBlank() }
                        ?: item.source.displayName()
                    val title = rawTitle.takeIf { it.isNotBlank() }
                        ?: luminaResourceString(R.string.unknown_media)
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        verticalAlignment = Alignment.CenterVertically,
                        horizontalArrangement = Arrangement.spacedBy(8.dp),
                    ) {
                        if (selected) {
                            Button(
                                onClick = { onPlayIndex(index) },
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(
                                    text = title,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        } else {
                            OutlinedButton(
                                onClick = { onPlayIndex(index) },
                                modifier = Modifier.weight(1f),
                            ) {
                                Text(
                                    text = title,
                                    maxLines = 1,
                                    overflow = TextOverflow.Ellipsis,
                                )
                            }
                        }
                        TextButton(onClick = { onRemoveQueueItem(index) }) {
                            Text(luminaResourceString(R.string.action_remove))
                        }
                    }
                }
            }
        }
    }
}

@Composable
private fun UrlDialog(onDismiss: () -> Unit, onOpen: (String) -> Unit) {
    var url by rememberSaveable { mutableStateOf("") }
    var invalid by rememberSaveable { mutableStateOf(false) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(luminaResourceString(R.string.url_dialog_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = url,
                    onValueChange = { value ->
                        url = value
                        invalid = false
                    },
                    label = { Text(luminaResourceString(R.string.url_hint)) },
                    singleLine = true,
                    isError = invalid,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (invalid) {
                    Text(
                        text = luminaResourceString(R.string.url_invalid),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(
                onClick = {
                    val normalized = DirectUrl.normalize(url)
                    if (normalized != null) {
                        onOpen(normalized)
                    } else {
                        invalid = true
                    }
                }
            ) {
                Text(luminaResourceString(R.string.action_open))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(luminaResourceString(R.string.action_cancel))
            }
        },
    )
}

@Composable
private fun TrackSelectionDialog(
    title: String,
    tracks: List<TrackInfo>,
    noneLabel: String,
    onSelect: (Long?) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = {
            Column(
                modifier = Modifier
                    .verticalScroll(rememberScrollState())
                    .fillMaxWidth(),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                if (tracks.isEmpty()) {
                    Text(
                        text = luminaResourceString(R.string.no_tracks),
                        style = MaterialTheme.typography.bodySmall,
                    )
                }
                OutlinedButton(
                    onClick = { onSelect(null) },
                    modifier = Modifier.fillMaxWidth(),
                ) {
                    Text(noneLabel)
                }
                for (track in tracks) {
                    val label = trackLabel(track)
                    if (track.selected) {
                        Button(
                            onClick = { onSelect(track.id) },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(label)
                        }
                    } else {
                        OutlinedButton(
                            onClick = { onSelect(track.id) },
                            modifier = Modifier.fillMaxWidth(),
                        ) {
                            Text(label)
                        }
                    }
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text(luminaResourceString(R.string.action_cancel))
            }
        },
    )
}

@Composable
private fun trackLabel(track: TrackInfo): String {
    val parts = track.labelParts()
    return if (parts.isEmpty()) {
        luminaResourceString(R.string.track_fallback, track.id)
    } else {
        parts.joinToString(" ")
    }
}

@Composable
private fun statusLabel(status: String): String = when (status) {
    "playing" -> luminaResourceString(R.string.status_playing)
    "paused" -> luminaResourceString(R.string.status_paused)
    "loading" -> luminaResourceString(R.string.status_loading)
    "stopped" -> luminaResourceString(R.string.status_stopped)
    "idle" -> luminaResourceString(R.string.status_idle)
    else -> luminaResourceString(R.string.status_unknown)
}

@Composable
private fun repeatLabel(repeat: String): String = when (repeat) {
    "repeat_one" -> luminaResourceString(R.string.repeat_one)
    "repeat_all" -> luminaResourceString(R.string.repeat_all)
    "shuffle" -> luminaResourceString(R.string.repeat_shuffle)
    else -> luminaResourceString(R.string.repeat_off)
}

private val SPEED_PRESETS = listOf(0.5, 0.75, 1.0, 1.25, 1.5, 2.0)
private val SUBTITLE_TEXT_COLORS = listOf(0xFFFFFF, 0xFFFF00, 0x00FFFF, 0x00FF00)
