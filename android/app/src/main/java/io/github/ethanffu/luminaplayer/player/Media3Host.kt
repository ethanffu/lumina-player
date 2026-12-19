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
import androidx.media3.common.MimeTypes
import androidx.media3.common.PlaybackException
import androidx.media3.common.Player
import androidx.media3.common.TrackSelectionOverride
import androidx.media3.common.Tracks
import androidx.media3.common.util.UnstableApi
import androidx.media3.exoplayer.ExoPlayer
import io.github.ethanffu.luminaplayer.bridge.BridgeCodec
import io.github.ethanffu.luminaplayer.model.CoreSubtitleStyleOp
import io.github.ethanffu.luminaplayer.model.HostOp
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import io.github.ethanffu.luminaplayer.model.TrackInfo
import io.github.ethanffu.luminaplayer.subtitle.SubtitleFormat
import io.github.ethanffu.luminaplayer.subtitle.SubtitleStyle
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
 * paths, and direct `http(s)://` media/HLS (`.m3u8`) URLs. Raw file descriptors
 * are rejected (the Rust capability projection declares `supports_fd = false`).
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

    /** Callback invoked on the main thread when core forwards a subtitle style op. */
    @Volatile
    var onSubtitleStyleApplied: ((SubtitleStyle) -> Unit)? = null

    private data class ExternalSubtitleMetadata(
        val displayName: String,
        val localPath: String?,
    )

    private var currentMediaUri: Uri? = null
    private val externalSubtitles = mutableListOf<MediaItem.SubtitleConfiguration>()
    private val externalSubtitleMetadata = mutableMapOf<String, ExternalSubtitleMetadata>()
    private var pendingExternalSelectionId: String? = null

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
                if (released) return
                if (currentGeneration > 0L) {
                    applyPendingExternalSelection(tracks)
                }
                if (!preparedEmitted || currentGeneration <= 0L) return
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

    /**
     * Attach an external subtitle track (local file or SAF content URI) through
     * Media3 [MediaItem.SubtitleConfiguration]. Rebuilds the current MediaItem
     * preserving position/play state so ExoPlayer keeps reporting the track in
     * tracks with `lumina-ext:` ids marked external.
     */
    fun setExternalSubtitle(
        uri: Uri,
        id: String,
        label: String,
        language: String = "",
        mimeType: String = "text/plain",
    ) {
        if (released) return
        mainHandler.post {
            if (released) return@post
            try {
                applyExternalSubtitle(uri, id, label, language, mimeType)
            } catch (error: Throwable) {
                val detail = error.message?.trim()?.takeIf { it.isNotEmpty() }
                    ?: error.javaClass.simpleName
                emitEvent(BridgeCodec.hostWarning(currentGeneration, androidPrefix(detail)))
            }
        }
    }

    /** Drop all shell-managed external subtitle configurations. */
    fun clearExternalSubtitles() {
        if (released) return
        mainHandler.post {
            if (released || externalSubtitles.isEmpty()) return@post
            externalSubtitles.clear()
            externalSubtitleMetadata.clear()
            pendingExternalSelectionId = null
            rebuildMediaItemPreservingState()
        }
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
        val tracks = player.currentTracks
        applyPendingExternalSelection(tracks)
        if (preparedEmitted) {
            emitTracks(tracks)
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
                val metadata = format.id?.let { externalSubtitleMetadata[it] }
                val external = ExternalSubtitleSelection.isExternalId(format.id) || metadata != null
                val info = TrackInfo(
                    id = id,
                    trackType = trackType,
                    title = format.label?.trim()?.takeIf { it.isNotEmpty() } ?: metadata?.displayName,
                    lang = format.language?.trim()?.takeIf { it.isNotEmpty() },
                    codec = (format.sampleMimeType ?: format.codecs)?.trim()?.takeIf { it.isNotEmpty() },
                    selected = group.isTrackSelected(trackIndex),
                    external = external,
                    // Core selected_external_subtitle_path requires a local filesystem
                    // path. Local file:// attachments provide one; SAF content://
                    // subtitles have no PathBuf representation and stay null (documented
                    // gap; core-side binding is not claimed for SAF).
                    externalFilename = if (external) metadata?.localPath else null,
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
            "add_external_subtitle" -> {
                val path = op.path?.trim()?.takeIf { it.isNotEmpty() }
                    ?: throw IllegalArgumentException("android: add_external_subtitle op is missing path")
                val file = File(path)
                if (!file.isFile) {
                    throw IllegalArgumentException("android: external subtitle file not found: ${file.name}")
                }
                val format = SubtitleFormat.fromExtension(file.name)
                applyExternalSubtitle(
                    uri = Uri.fromFile(file),
                    id = "${EXTERNAL_SUBTITLE_ID_PREFIX}${file.name}:${externalSubtitles.size}",
                    label = file.name,
                    language = "",
                    mimeType = format?.mimeType ?: "text/plain",
                )
            }
            "update_subtitle_style" -> {
                val style = op.subtitleStyle
                    ?: throw IllegalArgumentException("android: update_subtitle_style op is missing style")
                onSubtitleStyleApplied?.invoke(coreStyleToUiStyle(style))
            }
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
        currentMediaUri = uri
        externalSubtitles.clear()
        externalSubtitleMetadata.clear()
        pendingExternalSelectionId = null

        val mediaItem = buildMediaItem()
        player.setMediaItem(mediaItem, startPositionMs)
        player.playWhenReady = true
        applyVolume()
        player.setPlaybackSpeed(currentSpeed.toFloat())
        player.prepare()
    }

    private fun buildMediaItem(): MediaItem {
        val uri = currentMediaUri ?: throw IllegalStateException("android: load op is missing source")
        return buildMediaItemFor(uri, currentTitle, externalSubtitles.toList())
    }

    private fun applyExternalSubtitle(
        uri: Uri,
        id: String,
        label: String,
        language: String,
        mimeType: String,
    ) {
        if (currentMediaUri == null) {
            throw IllegalStateException("android: open media before loading external subtitles")
        }
        val normalizedUri = if (uri.scheme?.lowercase(Locale.US) == "file") {
            val path = uri.path ?: throw IllegalArgumentException("android: invalid file subtitle URI")
            Uri.fromFile(File(path))
        } else {
            uri
        }
        val localPath = if (normalizedUri.scheme?.lowercase(Locale.US) == "file") {
            normalizedUri.path?.takeIf { it.isNotBlank() }?.let { File(it).absolutePath }
        } else {
            null
        }
        val configuration = buildExternalSubtitleConfiguration(
            uri = normalizedUri,
            id = id,
            label = label,
            language = language,
            mimeType = mimeType,
        )
        externalSubtitles.removeAll { it.id == id || it.label == label }
        externalSubtitleMetadata.keys
            .filter { key -> key != id && externalSubtitleMetadata[key]?.displayName == label }
            .forEach { key -> externalSubtitleMetadata.remove(key) }
        externalSubtitles.add(configuration)
        externalSubtitleMetadata[id] = ExternalSubtitleMetadata(displayName = label, localPath = localPath)
        pendingExternalSelectionId = id
        rebuildMediaItemPreservingState()
    }

    private fun rebuildMediaItemPreservingState() {
        if (released || currentMediaUri == null) return
        val position = player.currentPosition.coerceAtLeast(0L)
        val playWhenReady = player.playWhenReady
        val mediaItem = buildMediaItem()
        player.setMediaItem(mediaItem, position)
        player.playWhenReady = playWhenReady
        player.prepare()
    }

    /**
     * Apply the pending external subtitle selection once Media3 exposes the
     * attached text group. Clears embedded text overrides and disables the
     * track-type disable flag, overriding selection directly to the external
     * track instead of disabling text tracks globally.
     */
    private fun applyPendingExternalSelection(tracks: Tracks) {
        val externalId = pendingExternalSelectionId ?: return
        val groups = tracks.groups
        val descriptors = ArrayList<ExternalSubtitleSelection.TextGroup>(groups.size)
        for (groupIndex in 0 until groups.size) {
            val group = groups[groupIndex]
            if (group.type == C.TRACK_TYPE_TEXT) {
                descriptors.add(
                    ExternalSubtitleSelection.TextGroup(
                        (0 until group.length).map { trackIndex ->
                            group.getTrackFormat(trackIndex).id
                        }
                    )
                )
            } else {
                descriptors.add(ExternalSubtitleSelection.TextGroup(emptyList()))
            }
        }
        val target = ExternalSubtitleSelection.findExternalTarget(descriptors, externalId) ?: return
        val group = groups[target.groupIndex]
        if (target.trackIndex !in 0 until group.length) return
        pendingExternalSelectionId = null
        val parameters = player.trackSelectionParameters.buildUpon()
        parameters.clearOverridesOfType(C.TRACK_TYPE_TEXT)
        parameters.setTrackTypeDisabled(C.TRACK_TYPE_TEXT, false)
        parameters.addOverride(TrackSelectionOverride(group.mediaTrackGroup, target.trackIndex))
        player.trackSelectionParameters = parameters.build()
    }

    internal fun externalFilenameForIdForTest(id: String?): String? =
        id?.let { externalSubtitleMetadata[it]?.localPath }

    internal fun pendingExternalSelectionIdForTest(): String? = pendingExternalSelectionId

    internal fun setSourceForTest(uri: Uri) {
        currentMediaUri = uri
        currentTitle = uri.lastPathSegment ?: "test"
    }

    internal fun applyExternalSelectionForTest(tracks: Tracks) {
        applyPendingExternalSelection(tracks)
    }

    private fun coreStyleToUiStyle(style: CoreSubtitleStyleOp): SubtitleStyle {
        val scale = style.scale.takeIf { it.isFinite() }?.coerceIn(0.5, 2.5) ?: 1.0
        val margin = ((100.0 - style.pos.coerceIn(0, 100)) / 2.0).coerceIn(0.0, 50.0)
        return SubtitleStyle(
            fontScalePercent = scale * 100.0,
            verticalMarginPercent = margin,
            textColorRgb = rgbFromHex(style.color, 0xFFFFFF),
            outlineEnabled = style.borderSize > 0.0,
            outlineColorRgb = rgbFromHex(style.borderColor, 0x000000),
            backgroundOpacityPercent = style.bgOpacity.coerceIn(0.0, 0.85) * 100.0,
            bold = style.bold,
        ).normalized()
    }

    private fun rgbFromHex(raw: String, fallback: Int): Int {
        val cleaned = raw.trim().removePrefix("#")
        return try {
            when (cleaned.length) {
                6 -> cleaned.toInt(16) and 0xFFFFFF
                8 -> cleaned.substring(2).toInt(16) and 0xFFFFFF
                else -> fallback
            }
        } catch (_: NumberFormatException) {
            fallback
        }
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
        if (scheme == "http" || scheme == "https") {
            val normalized = DirectUrl.normalize(rawUri)
                ?: throw IllegalArgumentException("android: invalid http(s) URL")
            return Uri.parse(normalized)
        }
        return uri
    }

    private fun selectTrack(trackId: Long?, audio: Boolean) {
        val trackType = if (audio) C.TRACK_TYPE_AUDIO else C.TRACK_TYPE_TEXT
        if (!audio) {
            // Explicit user selection/off overrides any pending auto-selection.
            pendingExternalSelectionId = null
        }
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
        private const val EXTERNAL_SUBTITLE_ID_PREFIX = ExternalSubtitleSelection.ID_PREFIX
        private val SUPPORTED_URI_SCHEMES = setOf("content", "file", "http", "https")

        internal fun buildMediaItemFor(
            uri: Uri,
            title: String,
            subtitleConfigurations: List<MediaItem.SubtitleConfiguration>,
        ): MediaItem {
            val builder = MediaItem.Builder().setUri(uri)
            if (isHlsUri(uri)) {
                builder.setMimeType(MimeTypes.APPLICATION_M3U8)
            }
            if (title.isNotBlank()) {
                builder.setMediaMetadata(MediaMetadata.Builder().setTitle(title).build())
            }
            if (subtitleConfigurations.isNotEmpty()) {
                builder.setSubtitleConfigurations(subtitleConfigurations)
            }
            return builder.build()
        }

        internal fun isHlsUri(uri: Uri): Boolean = DirectUrl.isHlsPath(uri.path)

        internal fun buildExternalSubtitleConfiguration(
            uri: Uri,
            id: String,
            label: String,
            language: String,
            mimeType: String,
        ): MediaItem.SubtitleConfiguration = MediaItem.SubtitleConfiguration.Builder(uri)
            .setMimeType(mimeType)
            .setLanguage(language.takeIf { it.isNotBlank() })
            .setLabel(label.takeIf { it.isNotBlank() })
            .setId(id)
            .setSelectionFlags(C.SELECTION_FLAG_DEFAULT)
            .setRoleFlags(0)
            .build()

        internal fun createForTest(context: Context): Media3Host =
            Media3Host(context.applicationContext)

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
