package io.github.ethanffu.luminaplayer

import android.Manifest
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.PackageManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.compose.setContent
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.core.content.ContextCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import androidx.lifecycle.viewmodel.compose.viewModel
import io.github.ethanffu.luminaplayer.playback.LuminaMediaSessionService
import io.github.ethanffu.luminaplayer.ui.PlayerScreen
import io.github.ethanffu.luminaplayer.ui.PlayerViewModel

/**
 * Single-activity Compose host for the Android P1 player.
 *
 * Handles SAF multi-document selection (persistable read permission for
 * content:// URIs, no storage permission), runtime POST_NOTIFICATIONS request
 * on API 33+, starting the basic MediaSessionService when playback becomes
 * active, and immersive fullscreen + landscape/portrait orientation changes.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme(colorScheme = darkColorScheme()) {
                val viewModel: PlayerViewModel = viewModel()
                val uiState by viewModel.uiState.collectAsState()

                val notificationPermissionLauncher = rememberLauncherForActivityResult(
                    ActivityResultContracts.RequestPermission()
                ) { }
                LaunchedEffect(Unit) {
                    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                        ContextCompat.checkSelfPermission(
                            this@MainActivity,
                            Manifest.permission.POST_NOTIFICATIONS,
                        ) != PackageManager.PERMISSION_GRANTED
                    ) {
                        notificationPermissionLauncher.launch(Manifest.permission.POST_NOTIFICATIONS)
                    }
                }

                LaunchedEffect(uiState.snapshot.status) {
                    if (uiState.snapshot.status == "playing") {
                        try {
                            startService(
                                Intent(this@MainActivity, LuminaMediaSessionService::class.java)
                            )
                        } catch (_: IllegalStateException) {
                            // Background start restrictions: playback stays in-process.
                        }
                    }
                }

                LaunchedEffect(uiState.fullscreen) {
                    applyFullscreen(uiState.fullscreen)
                }

                var pickerEnqueue by remember { mutableStateOf(false) }
                val mediaPicker = rememberLauncherForActivityResult(
                    ActivityResultContracts.OpenMultipleDocuments()
                ) { uris: List<Uri> ->
                    if (uris.isNotEmpty()) {
                        viewModel.onLocalMediaPicked(uris, pickerEnqueue)
                    }
                }

                Surface(
                    modifier = Modifier.fillMaxSize(),
                    color = MaterialTheme.colorScheme.background,
                ) {
                    PlayerScreen(
                        uiState = uiState,
                        player = viewModel.player,
                        onTogglePlayback = viewModel::togglePlayback,
                        onStop = viewModel::stop,
                        onPrevious = viewModel::previous,
                        onNext = viewModel::next,
                        onSeek = viewModel::seekTo,
                        onVolumeChange = viewModel::setVolume,
                        onToggleMute = viewModel::toggleMuted,
                        onSpeedChange = viewModel::setSpeed,
                        onSelectAudioTrack = viewModel::setAudioTrack,
                        onSelectSubtitleTrack = viewModel::setSubtitleTrack,
                        onPlayIndex = viewModel::playIndex,
                        onRemoveQueueItem = viewModel::removePlaylistItem,
                        onClearQueue = viewModel::clearPlaylist,
                        onCycleRepeat = viewModel::cycleRepeatMode,
                        onOpenMedia = {
                            pickerEnqueue = false
                            mediaPicker.launch(arrayOf("*/*"))
                        },
                        onAddToQueue = {
                            pickerEnqueue = true
                            mediaPicker.launch(arrayOf("*/*"))
                        },
                        onOpenUrl = viewModel::openUrl,
                        onResumeLastSource = viewModel::openLastSource,
                        onToggleFullscreen = { viewModel.setFullscreen(!uiState.fullscreen) },
                        onDismissMessage = viewModel::clearMessage,
                        onViewportChanged = viewModel::reportViewport,
                    )
                }
            }
        }
    }

    private fun applyFullscreen(fullscreen: Boolean) {
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        if (fullscreen) {
            controller.hide(WindowInsetsCompat.Type.systemBars())
            controller.systemBarsBehavior =
                WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
            requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE
        } else {
            controller.show(WindowInsetsCompat.Type.systemBars())
            controller.systemBarsBehavior = WindowInsetsControllerCompat.BEHAVIOR_DEFAULT
            requestedOrientation = ActivityInfo.SCREEN_ORIENTATION_UNSPECIFIED
        }
    }
}
