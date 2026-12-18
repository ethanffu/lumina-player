package io.github.ethanffu.luminaplayer.ui

import androidx.annotation.OptIn
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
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
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.media3.common.Player
import androidx.media3.common.util.UnstableApi
import androidx.media3.ui.AspectRatioFrameLayout
import androidx.media3.ui.PlayerView
import io.github.ethanffu.luminaplayer.R
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import io.github.ethanffu.luminaplayer.model.PlaylistState
import io.github.ethanffu.luminaplayer.model.PlayerTime
import io.github.ethanffu.luminaplayer.model.TrackInfo
import kotlin.math.abs

/** Top-level Compose player screen for the Android P1 playback loop. */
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
) {
    var showUrlDialog by rememberSaveable { mutableStateOf(false) }
    var showAudioDialog by rememberSaveable { mutableStateOf(false) }
    var showSubtitleDialog by rememberSaveable { mutableStateOf(false) }
    val snapshot = uiState.snapshot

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
            )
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
            title = stringResource(R.string.audio_track),
            tracks = snapshot.audioTracks,
            noneLabel = stringResource(R.string.audio_track_auto),
            onSelect = { id ->
                showAudioDialog = false
                onSelectAudioTrack(id)
            },
            onDismiss = { showAudioDialog = false },
        )
    }
    if (showSubtitleDialog) {
        TrackSelectionDialog(
            title = stringResource(R.string.subtitle_track),
            tracks = snapshot.subtitleTracks,
            noneLabel = stringResource(R.string.subtitles_off),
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
            text = stringResource(R.string.app_name),
            style = MaterialTheme.typography.headlineSmall,
        )
        BridgeStatusBanner(uiState = uiState, onDismissMessage = onDismissMessage)

        Row(
            modifier = Modifier.horizontalScroll(rememberScrollState()),
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            Button(onClick = onOpenMedia) {
                Text(stringResource(R.string.open_media))
            }
            OutlinedButton(onClick = onAddToQueue) {
                Text(stringResource(R.string.add_to_queue))
            }
            OutlinedButton(onClick = onShowUrlDialog) {
                Text(stringResource(R.string.open_url))
            }
            if (!uiState.lastSourceUri.isNullOrBlank()) {
                OutlinedButton(onClick = onResumeLastSource) {
                    Text(stringResource(R.string.resume_last_source))
                }
            }
        }

        PlayerSurface(
            player = player,
            modifier = Modifier
                .fillMaxWidth()
                .aspectRatio(16f / 9f),
        )

        Row(verticalAlignment = Alignment.CenterVertically) {
            val titleText = snapshot.title.takeIf { it.isNotBlank() }
                ?: stringResource(R.string.no_media)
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
                stringResource(R.string.buffering_percent, bufferingPercent)
            } else {
                stringResource(R.string.buffering)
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

        PlaylistCard(
            playlist = snapshot.playlist,
            onPlayIndex = onPlayIndex,
            onRemoveQueueItem = onRemoveQueueItem,
            onClearQueue = onClearQueue,
            onCycleRepeat = onCycleRepeat,
        )

        Text(
            text = stringResource(R.string.settings_saved_note),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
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
                ?: stringResource(R.string.no_media)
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
                    text = stringResource(R.string.action_exit_fullscreen),
                    color = Color.White,
                )
            }
        }
        PlayerSurface(
            player = player,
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
private fun PlayerSurface(player: Player, modifier: Modifier = Modifier) {
    AndroidView(
        modifier = modifier.background(Color.Black),
        factory = { context ->
            PlayerView(context).apply {
                useController = false
                resizeMode = AspectRatioFrameLayout.RESIZE_MODE_FIT
                this.player = player
            }
        },
        update = { view ->
            view.player = player
        },
    )
}

@Composable
private fun BridgeStatusBanner(uiState: PlayerUiState, onDismissMessage: () -> Unit) {
    if (!uiState.bridgeAvailable) {
        Card(modifier = Modifier.fillMaxWidth()) {
            Column(modifier = Modifier.padding(12.dp)) {
                Text(text = stringResource(R.string.bridge_unavailable))
                val error = uiState.bridgeError
                if (!error.isNullOrBlank()) {
                    Text(
                        text = error,
                        style = MaterialTheme.typography.bodySmall,
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        }
    } else if (!uiState.bridgeInitialized) {
        Text(
            text = stringResource(R.string.bridge_initializing),
            style = MaterialTheme.typography.bodySmall,
        )
    } else {
        val version = uiState.bridgeVersion
        if (!version.isNullOrBlank()) {
            Text(
                text = stringResource(R.string.bridge_version, version),
                style = MaterialTheme.typography.bodySmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        val error = uiState.bridgeError
        if (!error.isNullOrBlank()) {
            Text(
                text = error,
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
                    Text(stringResource(R.string.close_message))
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
                Text(stringResource(R.string.action_previous))
            }
            Button(onClick = onTogglePlayback) {
                Text(
                    if (snapshot.status == "playing") {
                        stringResource(R.string.action_pause)
                    } else {
                        stringResource(R.string.action_play)
                    }
                )
            }
            OutlinedButton(onClick = onStop, enabled = snapshot.hasMedia) {
                Text(stringResource(R.string.action_stop))
            }
            OutlinedButton(onClick = onNext, enabled = snapshot.playlist.canGoNext()) {
                Text(stringResource(R.string.action_next))
            }
            if (!fullscreen) {
                OutlinedButton(onClick = onToggleFullscreen) {
                    Text(stringResource(R.string.action_fullscreen))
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
            text = stringResource(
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
                text = stringResource(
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
                            stringResource(R.string.action_unmute)
                        } else {
                            stringResource(R.string.action_mute)
                        }
                    )
                }
            }
            Text(
                text = stringResource(R.string.speed_label),
                style = MaterialTheme.typography.labelLarge,
            )
            Row(
                modifier = Modifier.horizontalScroll(rememberScrollState()),
                horizontalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                for (speed in SPEED_PRESETS) {
                    val label = stringResource(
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
                text = stringResource(R.string.section_tracks),
                style = MaterialTheme.typography.titleMedium,
            )
            val activeAudio = snapshot.audioTracks
                .firstOrNull { it.id == snapshot.activeAudioTrack }
            val audioLabel = if (activeAudio != null) {
                trackLabel(activeAudio)
            } else {
                stringResource(R.string.audio_track_auto)
            }
            val activeSubtitle = snapshot.subtitleTracks
                .firstOrNull { it.id == snapshot.activeSubtitleTrack }
            val subtitleLabel = if (activeSubtitle != null) {
                trackLabel(activeSubtitle)
            } else {
                stringResource(R.string.subtitles_off)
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
                        text = stringResource(R.string.audio_track_selected, audioLabel),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                OutlinedButton(
                    onClick = onShowSubtitleTracks,
                    modifier = Modifier.weight(1f),
                ) {
                    Text(
                        text = stringResource(R.string.subtitle_track_selected, subtitleLabel),
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
            if (!snapshot.hasMedia) {
                Text(
                    text = stringResource(R.string.no_media_tracks),
                    style = MaterialTheme.typography.bodySmall,
                )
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
                    text = stringResource(R.string.section_playlist),
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f),
                )
                TextButton(onClick = onCycleRepeat) {
                    Text(
                        stringResource(
                            R.string.repeat_mode_format,
                            repeatLabel(playlist.repeat),
                        )
                    )
                }
                TextButton(
                    onClick = onClearQueue,
                    enabled = playlist.items.isNotEmpty(),
                ) {
                    Text(stringResource(R.string.action_clear_queue))
                }
            }
            Text(
                text = if (playlist.items.size == 1) {
                    stringResource(R.string.playlist_count_one)
                } else {
                    stringResource(R.string.playlist_count, playlist.items.size)
                },
                style = MaterialTheme.typography.bodySmall,
            )
            if (playlist.items.isEmpty()) {
                Text(
                    text = stringResource(R.string.queue_empty),
                    style = MaterialTheme.typography.bodySmall,
                )
            } else {
                playlist.items.forEachIndexed { index, item ->
                    val selected = playlist.cursor == index
                    val rawTitle = item.title.takeIf { it.isNotBlank() }
                        ?: item.source.displayName()
                    val title = rawTitle.takeIf { it.isNotBlank() }
                        ?: stringResource(R.string.unknown_media)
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
                            Text(stringResource(R.string.action_remove))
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
        title = { Text(stringResource(R.string.url_dialog_title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                OutlinedTextField(
                    value = url,
                    onValueChange = { value ->
                        url = value
                        invalid = false
                    },
                    label = { Text(stringResource(R.string.url_hint)) },
                    singleLine = true,
                    isError = invalid,
                    modifier = Modifier.fillMaxWidth(),
                )
                if (invalid) {
                    Text(
                        text = stringResource(R.string.url_invalid),
                        color = MaterialTheme.colorScheme.error,
                    )
                }
            }
        },
        confirmButton = {
            TextButton(
                onClick = {
                    val trimmed = url.trim()
                    val valid = trimmed.startsWith("http://", ignoreCase = true) ||
                        trimmed.startsWith("https://", ignoreCase = true)
                    if (valid) {
                        onOpen(trimmed)
                    } else {
                        invalid = true
                    }
                }
            ) {
                Text(stringResource(R.string.action_open))
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.action_cancel))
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
                        text = stringResource(R.string.no_tracks),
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
                Text(stringResource(R.string.action_cancel))
            }
        },
    )
}

@Composable
private fun trackLabel(track: TrackInfo): String {
    val parts = track.labelParts()
    return if (parts.isEmpty()) {
        stringResource(R.string.track_fallback, track.id)
    } else {
        parts.joinToString(" ")
    }
}

@Composable
private fun statusLabel(status: String): String = when (status) {
    "playing" -> stringResource(R.string.status_playing)
    "paused" -> stringResource(R.string.status_paused)
    "loading" -> stringResource(R.string.status_loading)
    "stopped" -> stringResource(R.string.status_stopped)
    "idle" -> stringResource(R.string.status_idle)
    else -> stringResource(R.string.status_unknown)
}

@Composable
private fun repeatLabel(repeat: String): String = when (repeat) {
    "repeat_one" -> stringResource(R.string.repeat_one)
    "repeat_all" -> stringResource(R.string.repeat_all)
    "shuffle" -> stringResource(R.string.repeat_shuffle)
    else -> stringResource(R.string.repeat_off)
}

private val SPEED_PRESETS = listOf(0.5, 0.75, 1.0, 1.25, 1.5, 2.0)
