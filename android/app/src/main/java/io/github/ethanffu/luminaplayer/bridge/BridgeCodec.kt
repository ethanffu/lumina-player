package io.github.ethanffu.luminaplayer.bridge

import io.github.ethanffu.luminaplayer.model.BridgeEvent
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import io.github.ethanffu.luminaplayer.model.HostOp
import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import io.github.ethanffu.luminaplayer.model.PlaylistItem
import io.github.ethanffu.luminaplayer.model.PlaylistState
import io.github.ethanffu.luminaplayer.model.SnapshotCapabilities
import io.github.ethanffu.luminaplayer.model.TrackInfo
import io.github.ethanffu.luminaplayer.model.ViewportSize
import org.json.JSONArray
import org.json.JSONObject

/**
 * Pure JSON codec for the synchronous JSON-over-JNI bridge.
 *
 * Actions, host ops and host events use the snake_case wire contract defined in
 * `crates/lumina-backend-android/src/{bridge,exoplayer}.rs`; snapshots are
 * projected into immutable Kotlin models for Compose. No Android framework
 * classes are touched here, so the payload builders/parsers are covered by
 * plain JVM unit tests.
 */
object BridgeCodec {
    // ------------------------------------------------------------------
    // Action payloads (Kotlin -> Rust)
    // ------------------------------------------------------------------

    fun openSources(uris: List<String>, enqueue: Boolean = false): String {
        val action = if (enqueue) "enqueue_sources" else "open_sources"
        return JSONObject()
            .put("action", action)
            .put("sources", sourcesArray(uris))
            .toString()
    }

    fun openUrl(url: String, enqueue: Boolean = false): String = JSONObject()
        .put("action", "open_url")
        .put("url", url)
        .put("enqueue", enqueue)
        .toString()

    fun play(): String = simple("play")
    fun pause(): String = simple("pause")
    fun togglePause(): String = simple("toggle_pause")
    fun stop(): String = simple("stop")
    fun nextTrack(): String = simple("next_track")
    fun previousTrack(): String = simple("previous_track")
    fun cycleRepeatMode(): String = simple("cycle_repeat_mode")
    fun clearPlaylist(): String = simple("clear_playlist")
    fun restoreSavedQueue(): String = simple("restore_saved_queue")

    fun seekAbsolute(seconds: Double): String = JSONObject()
        .put("action", "seek_absolute")
        .put("seconds", seconds)
        .toString()

    fun seekRelative(deltaSecs: Double): String = JSONObject()
        .put("action", "seek_relative")
        .put("delta_secs", deltaSecs)
        .toString()

    fun setVolume(volume: Double): String = JSONObject()
        .put("action", "set_volume")
        .put("volume", volume)
        .toString()

    fun setMuted(muted: Boolean): String = JSONObject()
        .put("action", "set_muted")
        .put("muted", muted)
        .toString()

    fun setSpeed(speed: Double): String = JSONObject()
        .put("action", "set_speed")
        .put("speed", speed)
        .toString()

    fun playIndex(index: Int): String = JSONObject()
        .put("action", "play_index")
        .put("index", index)
        .toString()

    fun removePlaylistItem(index: Int): String = JSONObject()
        .put("action", "remove_playlist_item")
        .put("index", index)
        .toString()

    fun movePlaylistItem(from: Int, to: Int): String = JSONObject()
        .put("action", "move_playlist_item")
        .put("from", from)
        .put("to", to)
        .toString()

    fun setRepeatMode(mode: String): String = JSONObject()
        .put("action", "set_repeat_mode")
        .put("mode", mode)
        .toString()

    fun setAudioTrack(id: Long?): String = JSONObject()
        .put("action", "set_audio_track")
        .put("track_id", id ?: JSONObject.NULL)
        .toString()

    fun setSubtitleTrack(id: Long?): String = JSONObject()
        .put("action", "set_subtitle_track")
        .put("track_id", id ?: JSONObject.NULL)
        .toString()

    fun resizeViewport(width: Int, height: Int): String = JSONObject()
        .put("action", "resize_viewport")
        .put("width", width.coerceAtLeast(0))
        .put("height", height.coerceAtLeast(0))
        .toString()

    private fun simple(action: String): String =
        JSONObject().put("action", action).toString()

    private fun sourcesArray(uris: List<String>): JSONArray {
        val sources = JSONArray()
        for (uri in uris) {
            sources.put(JSONObject().put("uri", uri))
        }
        return sources
    }

    // ------------------------------------------------------------------
    // Rust -> Kotlin parsing
    // ------------------------------------------------------------------

    fun parseSnapshot(raw: String): BridgeSnapshot {
        val obj = JSONObject(raw)
        val viewportObj = obj.optJSONObject("viewport")
        return BridgeSnapshot(
            status = obj.optString("status", "idle"),
            source = parseSource(obj.optJSONObject("source")),
            title = obj.optString("title", ""),
            position = finiteOr(obj.optDouble("position", 0.0), 0.0),
            duration = finiteOr(obj.optDouble("duration", 0.0), 0.0),
            volume = finiteOr(obj.optDouble("volume", 100.0), 100.0),
            muted = obj.optBoolean("muted", false),
            speed = finiteOr(obj.optDouble("speed", 1.0), 1.0),
            buffering = obj.optBoolean("buffering", false),
            bufferingPercent = obj.nullableInt("buffering_percent"),
            audioTracks = parseTracks(obj.optJSONArray("audio_tracks")),
            subtitleTracks = parseTracks(obj.optJSONArray("subtitle_tracks")),
            activeAudioTrack = obj.nullableLong("active_audio_track"),
            activeSubtitleTrack = obj.nullableLong("active_subtitle_track"),
            subtitleVisible = obj.optBoolean("subtitle_visible", true),
            hwdecRequested = obj.optString("hwdec_requested", "auto-safe"),
            hwdecInUse = obj.nullableString("hwdec_in_use"),
            capabilities = parseCapabilities(obj.optJSONObject("capabilities")),
            viewport = ViewportSize(
                width = viewportObj?.optInt("width", 0) ?: 0,
                height = viewportObj?.optInt("height", 0) ?: 0,
            ),
            playlist = parsePlaylist(obj.optJSONObject("playlist")),
        )
    }

    fun parseEvents(raw: String): List<BridgeEvent> {
        if (raw.isBlank()) return emptyList()
        val obj = JSONObject(raw)
        val events = obj.optJSONArray("events") ?: return emptyList()
        val result = ArrayList<BridgeEvent>(events.length())
        for (index in 0 until events.length()) {
            val event = events.optJSONObject(index) ?: continue
            result.add(
                BridgeEvent(
                    event = event.optString("event", ""),
                    kind = event.nullableString("kind"),
                    text = event.nullableString("text"),
                )
            )
        }
        return result
    }

    fun parseHostOps(raw: String): List<HostOp> {
        if (raw.isBlank()) return emptyList()
        val ops = JSONArray(raw)
        val result = ArrayList<HostOp>(ops.length())
        for (index in 0 until ops.length()) {
            val op = ops.optJSONObject(index) ?: continue
            result.add(
                HostOp(
                    seq = op.optLong("seq", 0L),
                    generation = op.optLong("generation", 0L),
                    op = op.optString("op", ""),
                    source = parseSource(op.optJSONObject("source")),
                    startPositionSecs = op.nullableDouble("start_position_secs"),
                    positionSecs = finiteOr(op.optDouble("position_secs", 0.0), 0.0),
                    volumePercent = finiteOr(op.optDouble("volume_percent", 100.0), 100.0),
                    muted = op.optBoolean("muted", false),
                    speed = finiteOr(op.optDouble("speed", 1.0), 1.0),
                    trackId = op.nullableLong("track_id"),
                )
            )
        }
        return result
    }

    private fun parseSource(obj: JSONObject?): MediaSourceInfo? {
        if (obj == null) return null
        val descriptor = obj.optJSONObject("file_descriptor")
        return MediaSourceInfo(
            localPath = obj.nullableString("local_path"),
            uri = obj.nullableString("uri"),
            fileDescriptorFd = descriptor?.nullableInt("fd"),
            fileDescriptorName = descriptor?.nullableString("display_name"),
        )
    }

    private fun parseTracks(array: JSONArray?): List<TrackInfo> {
        if (array == null) return emptyList()
        val result = ArrayList<TrackInfo>(array.length())
        for (index in 0 until array.length()) {
            val obj = array.optJSONObject(index) ?: continue
            result.add(
                TrackInfo(
                    id = obj.optLong("id", 0L),
                    trackType = obj.optString("track_type", ""),
                    title = obj.nullableString("title"),
                    lang = obj.nullableString("lang"),
                    codec = obj.nullableString("codec"),
                    selected = obj.optBoolean("selected", false),
                    external = obj.optBoolean("external", false),
                    default = obj.optBoolean("default", false),
                )
            )
        }
        return result
    }

    private fun parseCapabilities(obj: JSONObject?): SnapshotCapabilities {
        if (obj == null) return SnapshotCapabilities()
        val features = mutableListOf<String>()
        val array = obj.optJSONArray("features")
        if (array != null) {
            for (index in 0 until array.length()) {
                array.optString(index).takeIf { it.isNotEmpty() }?.let(features::add)
            }
        }
        return SnapshotCapabilities(
            features = features,
            volumeMin = finiteOr(obj.optDouble("volume_min", 0.0), 0.0),
            volumeMax = finiteOr(obj.optDouble("volume_max", 100.0), 100.0),
            revision = obj.optInt("revision", 0),
        )
    }

    private fun parsePlaylist(obj: JSONObject?): PlaylistState {
        if (obj == null) return PlaylistState()
        val items = mutableListOf<PlaylistItem>()
        val array = obj.optJSONArray("items")
        if (array != null) {
            for (index in 0 until array.length()) {
                val item = array.optJSONObject(index) ?: continue
                items.add(
                    PlaylistItem(
                        title = item.optString("title", ""),
                        source = parseSource(item.optJSONObject("source")) ?: MediaSourceInfo(),
                        duration = item.nullableDouble("duration"),
                    )
                )
            }
        }
        return PlaylistState(
            items = items,
            cursor = obj.nullableInt("cursor"),
            repeat = obj.optString("repeat", "off"),
        )
    }

    private fun JSONObject.nullableString(name: String): String? {
        if (!has(name) || isNull(name)) return null
        return optString(name).takeIf { it.isNotEmpty() }
    }

    private fun JSONObject.nullableDouble(name: String): Double? {
        if (!has(name) || isNull(name)) return null
        val value = optDouble(name, Double.NaN)
        return if (value.isFinite()) value else null
    }

    private fun JSONObject.nullableLong(name: String): Long? {
        if (!has(name) || isNull(name)) return null
        return optLong(name)
    }

    private fun JSONObject.nullableInt(name: String): Int? {
        if (!has(name) || isNull(name)) return null
        return optInt(name)
    }

    private fun finiteOr(value: Double, fallback: Double): Double =
        if (value.isFinite()) value else fallback

    // ------------------------------------------------------------------
    // Host event payloads (Kotlin -> Rust)
    // ------------------------------------------------------------------

    fun hostPrepared(
        generation: Long,
        durationSecs: Double,
        width: Int?,
        height: Int?,
        hasVideo: Boolean,
        hasAudio: Boolean,
        title: String?,
    ): String {
        val event = JSONObject()
            .put("generation", generation)
            .put("type", "prepared")
            .put("duration_secs", finiteOr(durationSecs, 0.0))
            .put("has_video", hasVideo)
            .put("has_audio", hasAudio)
        if (width != null && width > 0) event.put("width", width)
        if (height != null && height > 0) event.put("height", height)
        if (!title.isNullOrBlank()) event.put("title", title.trim())
        return event.toString()
    }

    fun hostState(generation: Long, state: String): String = JSONObject()
        .put("generation", generation)
        .put("type", "state")
        .put("state", state)
        .toString()

    fun hostPosition(generation: Long, positionSecs: Double, durationSecs: Double): String =
        JSONObject()
            .put("generation", generation)
            .put("type", "position")
            .put("position_secs", finiteOr(positionSecs, 0.0))
            .put("duration_secs", finiteOr(durationSecs, 0.0))
            .toString()

    fun hostBuffering(generation: Long, buffering: Boolean, percent: Int?): String {
        val event = JSONObject()
            .put("generation", generation)
            .put("type", "buffering")
            .put("buffering", buffering)
        if (percent != null) {
            event.put("percent", percent.coerceIn(0, 100))
        }
        return event.toString()
    }

    fun hostCompleted(generation: Long): String = JSONObject()
        .put("generation", generation)
        .put("type", "completed")
        .toString()

    fun hostError(generation: Long, message: String, code: String?): String {
        val event = JSONObject()
            .put("generation", generation)
            .put("type", "error")
            .put("message", message)
        if (!code.isNullOrBlank()) event.put("code", code)
        return event.toString()
    }

    fun hostWarning(generation: Long, message: String): String = JSONObject()
        .put("generation", generation)
        .put("type", "warning")
        .put("message", message)
        .toString()

    fun hostTracks(generation: Long, audio: List<TrackInfo>, subtitle: List<TrackInfo>): String {
        val audioArray = JSONArray()
        audio.forEach { audioArray.put(trackJson(it)) }
        val subtitleArray = JSONArray()
        subtitle.forEach { subtitleArray.put(trackJson(it)) }
        return JSONObject()
            .put("generation", generation)
            .put("type", "tracks")
            .put("audio", audioArray)
            .put("subtitle", subtitleArray)
            .toString()
    }

    fun hostCommandResult(
        generation: Long,
        seq: Long,
        ok: Boolean,
        error: String?,
    ): String {
        val event = JSONObject()
            .put("generation", generation)
            .put("type", "command_result")
            .put("seq", seq)
            .put("ok", ok)
        if (!ok && !error.isNullOrBlank()) event.put("error", error)
        return event.toString()
    }

    private fun trackJson(track: TrackInfo): JSONObject = JSONObject()
        .put("id", track.id)
        .put("track_type", track.trackType)
        .put("title", track.title ?: JSONObject.NULL)
        .put("lang", track.lang ?: JSONObject.NULL)
        .put("codec", track.codec ?: JSONObject.NULL)
        .put("selected", track.selected)
        .put("external", track.external)
        .put("external_filename", JSONObject.NULL)
        .put("default", track.default)
}
