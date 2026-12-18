package io.github.ethanffu.luminaplayer.player

import android.content.Context
import android.net.Uri
import android.os.Handler
import android.os.Looper
import androidx.annotation.OptIn
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import io.github.ethanffu.luminaplayer.bridge.BridgeCodec
import io.github.ethanffu.luminaplayer.model.HostOp
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import io.github.ethanffu.luminaplayer.model.TrackInfo
import java.io.File
import java.util.Locale

/**
 * Kotlin Media3/ExoPlayer host for the P1 Android playback loop.
 *
 * Owns the single application-scoped [ExoPlayer] instance and surface binding
 * (Compose renders it through a Media3 `PlayerView` in an `AndroidView`). Rust
 * queues `ExoPlayerOp` values; [submitOps] executes them on the main thread in
 * FIFO order and reports `ExoPlayerEvent` JSON back through [onHostEvent].
 *
 * Supported sources: SAF `content://` URIs, `file://` URIs / absolute local
 * paths, and direct `http(s)://` URLs. Raw file descriptors are rejected (the
 * Rust capability projection declares `supports_fd = false`).
 */
@OptIn(UnstableApi::class)
class Media3Host private constructor(context: Context) {
    private val appContext = context.applicationContext
    private val mainHandler = Handler(Looper.getMainLooper())

    /** The single ExoPlayer instance shared by the UI and MediaSessionService. */
    val player: ExoPlayer = ExoPlayer.Builder(appContext)
        .setAudioAttributes(
            AudioAttributes.Builder()
                .setUsage(C.USAGE_MEDIA)
                .setContentType(C.AUDIO_CONTENT_TYPE_MUSIC)
                .build(),
            true,
        )
        .build()

    /** Callback invoked on the main thread with host-event JSON for Rust. */
    @Volatile
    var onHostEvent: ((String) -> Unit)? = null

    private var currentGeneration: Long = 0L
    private var preparedEmitted: Boolean = false
    private var completedEmitted: Boolean = false
    private var lastReportedState: String? = null
    private var lastBuffering: Boolean? = null
    private var currentTitle: String = ""
    private var volumePercent: Double = 100.0
    private var muted: Boolean = false
    private var currentSpeed: Double = 1.0
    private var released: Boolean = false

    private val positionTicker = object : Runnable {
        override fun run() {
            if (released) return
            emitPosition()
            mainHandler.postDelayed(this, POSITION_INTERVAL_MS)
        }
    }

    init {
        player.addListener(object : Player.Listener {
            override fun onPlaybackStateChanged(playbackState: Int) {
                if (released) return
                when (playbackState) {
                    Player.STATE_BUFFERING -> emitBufferingIfChanged(true, null)
                    Player.STATE_READY -> handleReady()
                    Player.STATE_ENDED -> handleEnded()
                    Player.STATE_IDLE -> Unit
                }
            }

            override fun onIsPlayingChanged(isPlaying: Boolean) {
                if (released || currentGeneration <= 0L) return
                if (isPlaying) {
                    if (preparedEmitted && !completedEmitted) {
                        emitStateIfChanged("playing")
                    }
                } else if (
                    player.playbackState == Player.STATE_READY &&
                    !player.playWhenReady &&
                    preparedEmitted &&
                    !completedEmitted
                ) {
                    emitStateIfChanged("paused")
                }
            }

            override fun onTracksChanged(tracks: Tracks) {
                if (released || !preparedEmitted || currentGeneration <= 0L) return
                emitTracks(tracks)
            }

            override fun onPlayerError(error: PlaybackException) {
                if (released || currentGeneration <= 0L) return
                val detail = error.message?.trim()?.takeIf { it.isNotEmpty() } ?: "ExoPlayer error"
                emitEvent(
                    BridgeCodec.hostError(
                        generation = currentGeneration,
                        message = androidPrefix(detail),
                        code = error.errorCode.toString(),
                    )
                )
            }
        })
        mainHandler.postDelayed(positionTicker, POSITION_INTERVAL_MS)
    }

    /** Queue ops received from Rust; execution is serialized on the main thread. */
    fun submitOps(ops: List<HostOp>) {
        if (ops.isEmpty() || released) return
        mainHandler.post {
            if (released) return@post
            for (op in ops) {
                executeOp(op)
            }
        }
    }

    private fun handleReady() {
        emitBufferingIfChanged(false, null)
        if (currentGeneration <= 0L) return
        if (!preparedEmitted) {
            maybeEmitPrepared()
        }
        if (preparedEmitted) {
            emitTracks(player.currentTracks)
        }
        if (!completedEmitted) {
            if (player.playWhenReady) {
                emitStateIfChanged("playing")
            } else {
                emitStateIfChanged("paused")
            }
        }
    }

    private fun handleEnded() {
        if (currentGeneration <= 0L || completedEmitted) return
        completedEmitted = true
        emitEvent(BridgeCodec.hostCompleted(currentGeneration))
    }

    private fun maybeEmitPrepared() {
        if (preparedEmitted || currentGeneration <= 0L) return
        val tracks = player.currentTracks
        var hasVideo = false
        var hasAudio = false
        var width: Int? = null
        var height: Int? = null
        var sawGroup = false
        val groups = tracks.groups
        for (groupIndex in 0 until groups.size) {
            val group = groups[groupIndex]
            sawGroup = true
            when (group.type) {
                C.TRACK_TYPE_VIDEO -> {
                    hasVideo = true
                    for (trackIndex in 0 until group.length) {
                        val format = group.getTrackFormat(trackIndex)
                        if (format.width > 0 && format.height > 0) {
                            width = format.width
                            height = format.height
                        }
                    }
                }
                C.TRACK_TYPE_AUDIO -> hasAudio = true
            }
        }
        if (!sawGroup) {
            hasAudio = true
        }
        val durationMs = player.duration
        val durationSecs = if (durationMs > 0L) durationMs / 1000.0 else 0.0
        preparedEmitted = true
        emitEvent(
            BridgeCodec.hostPrepared(
                generation = currentGeneration,
                durationSecs = durationSecs,
                width = width,
                height = height,
                hasVideo = hasVideo,
                hasAudio = hasAudio,
                title = currentTitle.takeIf { it.isNotBlank() },
            )
        )
    }

    private fun emitTracks(tracks: Tracks) {
        if (currentGeneration <= 0L) return
        val audio = mutableListOf<TrackInfo>()
        val subtitle = mutableListOf<TrackInfo>()
        val groups = tracks.groups
        for (groupIndex in 0 until groups.size) {
            val group = groups[groupIndex]
            val trackType = when (group.type) {
                C.TRACK_TYPE_AUDIO -> "audio"
                C.TRACK_TYPE_TEXT -> "subtitle"
                else -> continue
            }
            for (trackIndex in 0 until group.length) {
                val format = group.getTrackFormat(trackIndex)
                val id = 1L + groupIndex.toLong() * 1000L + trackIndex.toLong()
                val info = TrackInfo(
                    id = id,
                    trackType = trackType,
                    title = format.label?.trim()?.takeIf { it.isNotEmpty() },
                    lang = format.language?.trim()?.takeIf { it.isNotEmpty() },
                    codec = (format.sampleMimeType ?: format.codecs)?.trim()?.takeIf { it.isNotEmpty() },
                    selected = group.isTrackSelected(trackIndex),
                    external = false,
                    default = (format.selectionFlags and C.SELECTION_FLAG_DEFAULT) != 0,
                )
                if (trackType == "audio") {
                    audio.add(info)
                } else {
                    subtitle.add(info)
                }
            }
        }
        emitEvent(BridgeCodec.hostTracks(currentGeneration, audio, subtitle))
    }

    private fun emitPosition() {
        if (currentGeneration <= 0L || !preparedEmitted || completedEmitted) return
        if (player.currentMediaItem == null) return
        val state = player.playbackState
        if (state == Player.STATE_IDLE || state == Player.STATE_ENDED) return
        val durationMs = player.duration
        var positionMs = player.currentPosition
        if (positionMs < 0L) positionMs = 0L
        if (durationMs > 0L && positionMs > durationMs) positionMs = durationMs
        val durationSecs = if (durationMs > 0L) durationMs / 1000.0 else 0.0
        emitEvent(
            BridgeCodec.hostPosition(
                generation = currentGeneration,
                positionSecs = positionMs / 1000.0,
                durationSecs = durationSecs,
            )
        )
    }

    private fun emitStateIfChanged(state: String) {
        if (lastReportedState == state) return
        lastReportedState = state
        emitEvent(BridgeCodec.hostState(currentGeneration, state))
    }

    private fun emitBufferingIfChanged(buffering: Boolean, percent: Int?) {
        if (lastBuffering == buffering && percent == null) return
        if (lastBuffering == buffering && percent != null) {
            emitEvent(BridgeCodec.hostBuffering(currentGeneration, buffering, percent))
            return
        }
        lastBuffering = buffering
        emitEvent(BridgeCodec.hostBuffering(currentGeneration, buffering, percent))
    }

    private fun emitEvent(json: String) {
        val listener = onHostEvent ?: return
        try {
            listener(json)
        } catch (_: Throwable) {
            // Never let a host callback failure crash ExoPlayer's application thread.
        }
    }

    private fun executeOp(op: HostOp) {
        if (released) return
        if (op.generation <= 0L) {
            emitCommandResult(op, false, "android: invalid ExoPlayer host op generation")
            return
        }
        if (op.generation < currentGeneration) {
            emitCommandResult(op, false, "android: stale ExoPlayer host op generation")
            return
        }
        if (op.op != "load" && op.generation != currentGeneration) {
            currentGeneration = op.generation
        }
        try {
            executeOpInternal(op)
            emitCommandResult(op, true, null)
        } catch (error: Throwable) {
            val detail = error.message?.trim()?.takeIf { it.isNotEmpty() } ?: error.javaClass.simpleName
            val message = androidPrefix(detail)
            if (op.op == "load") {
                runCatching { player.stop() }
            }
            emitCommandResult(op, false, message)
        }
    }

    private fun executeOpInternal(op: HostOp) {
        when (op.op) {
            "load" -> executeLoad(op)
            "play" -> {
                if (player.playbackState == Player.STATE_ENDED) {
                    player.seekTo(0L)
                }
                player.play()
            }
            "pause" -> player.pause()
            "stop" -> {
                player.stop()
                preparedEmitted = false
                completedEmitted = false
                lastReportedState = null
                lastBuffering = null
                emitStateIfChanged("stopped")
            }
            "release" -> {
                player.release()
                released = true
                mainHandler.removeCallbacks(positionTicker)
            }
            "seek" -> {
                val positionMs = (op.positionSecs.takeIf { it.isFinite() } ?: 0.0)
                    .coerceAtLeast(0.0)
                    .times(1000.0)
                    .toLong()
                val durationMs = player.duration
                val target = if (durationMs > 0L) positionMs.coerceAtMost(durationMs) else positionMs
                player.seekTo(target)
            }
            "set_volume" -> {
                volumePercent = op.volumePercent
                    .takeIf { it.isFinite() }
                    ?.coerceIn(0.0, 100.0)
                    ?: 100.0
                applyVolume()
            }
            "set_mute" -> {
                muted = op.muted
                applyVolume()
            }
            "set_speed" -> {
                val speed = op.speed.takeIf { it.isFinite() }?.coerceIn(0.25, 4.0) ?: 1.0
                currentSpeed = speed
                player.setPlaybackSpeed(speed.toFloat())
            }
            "set_audio_track" -> selectTrack(op.trackId, audio = true)
            "set_subtitle_track" -> selectTrack(op.trackId, audio = false)
            else -> throw IllegalArgumentException("android: unsupported ExoPlayer op: ${op.op}")
        }
    }

    private fun executeLoad(op: HostOp) {
        val source = op.source ?: throw IllegalArgumentException("android: load op is missing source")
        val uri = resolveSourceUri(source)
        val title = source.displayName()
        val startPositionMs = op.startPositionSecs
            ?.takeIf { it.isFinite() && it > 0.0 }
            ?.times(1000.0)
            ?.toLong()
            ?: 0L

        currentGeneration = op.generation
        preparedEmitted = false
        completedEmitted = false
        lastReportedState = null
        lastBuffering = null
        currentTitle = title

        val builder = MediaItem.Builder().setUri(uri)
        if (title.isNotBlank()) {
            builder.setMediaMetadata(MediaMetadata.Builder().setTitle(title).build())
        }
        val mediaItem = builder.build()
        player.setMediaItem(mediaItem, startPositionMs)
        player.playWhenReady = true
        applyVolume()
        player.setPlaybackSpeed(currentSpeed.toFloat())
        player.prepare()
    }

    private fun resolveSourceUri(source: MediaSourceInfo): Uri {
        val localPath = source.localPath?.takeIf { it.isNotBlank() }
        if (localPath != null) {
            if (!localPath.startsWith('/')) {
                throw IllegalArgumentException("android: local_path must be an absolute path")
            }
            return Uri.fromFile(File(localPath))
        }
        val rawUri = source.uri?.takeIf { it.isNotBlank() }
            ?: throw IllegalArgumentException(
                if (source.fileDescriptorFd != null) {
                    "android: file descriptor sources are not supported by the Media3 host"
                } else {
                    "android: load op is missing a supported source"
                }
            )
        val uri = Uri.parse(rawUri)
        val scheme = uri.scheme?.lowercase(Locale.US)
        if (scheme !in SUPPORTED_URI_SCHEMES) {
            throw IllegalArgumentException("android: unsupported URI scheme '$scheme'")
        }
        return uri
    }

    private fun selectTrack(trackId: Long?, audio: Boolean) {
        val trackType = if (audio) C.TRACK_TYPE_AUDIO else C.TRACK_TYPE_TEXT
        val parameters = player.trackSelectionParameters.buildUpon()
        parameters.clearOverridesOfType(trackType)
        if (audio) {
            parameters.setTrackTypeDisabled(trackType, false)
        } else {
            parameters.setTrackTypeDisabled(trackType, trackId == null)
        }
        if (trackId != null) {
            if (trackId <= 0L) {
                throw IllegalArgumentException("android: invalid track id $trackId")
            }
            val groupIndex = ((trackId - 1L) / 1000L).toInt()
            val trackIndex = ((trackId - 1L) % 1000L).toInt()
            val groups = player.currentTracks.groups
            if (groupIndex !in 0 until groups.size) {
                throw IllegalArgumentException("android: unknown track id $trackId")
            }
            val group = groups[groupIndex]
            if (group.type != trackType || trackIndex !in 0 until group.length) {
                throw IllegalArgumentException("android: unknown track id $trackId")
            }
            parameters.addOverride(TrackSelectionOverride(group.mediaTrackGroup, trackIndex))
        }
        player.trackSelectionParameters = parameters.build()
        mainHandler.post {
            if (!released && preparedEmitted && currentGeneration > 0L) {
                emitTracks(player.currentTracks)
            }
        }
    }

    private fun applyVolume() {
        val level = if (muted) 0f else (volumePercent / 100.0).toFloat().coerceIn(0f, 1f)
        player.volume = level
    }

    private fun emitCommandResult(op: HostOp, ok: Boolean, error: String?) {
        emitEvent(BridgeCodec.hostCommandResult(op.generation, op.seq, ok, error))
    }

    private fun androidPrefix(message: String): String {
        val trimmed = message.trim()
        return when {
            trimmed.startsWith("android:") -> trimmed
            trimmed.isEmpty() -> "android: ExoPlayer host error"
            else -> "android: $trimmed"
        }
    }

    companion object {
        private const val POSITION_INTERVAL_MS = 250L
        private val SUPPORTED_URI_SCHEMES = setOf("content", "file", "http", "https")

        @Volatile
        private var instance: Media3Host? = null

        /** Must be called on the main thread (Application.onCreate does this). */
        fun getInstance(context: Context): Media3Host {
            val existing = instance
            if (existing != null) return existing
            return synchronized(this) {
                val created = instance ?: Media3Host(context.applicationContext).also { instance = it }
                created
            }
        }
    }
}
