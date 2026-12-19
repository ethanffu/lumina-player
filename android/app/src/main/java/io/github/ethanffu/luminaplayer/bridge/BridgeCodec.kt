package io.github.ethanffu.luminaplayer.bridge

import io.github.ethanffu.luminaplayer.capability.AndroidExemptions
import io.github.ethanffu.luminaplayer.capability.CapabilityState
import io.github.ethanffu.luminaplayer.capability.DegradeDecisionState
import io.github.ethanffu.luminaplayer.capability.ExemptionState
import io.github.ethanffu.luminaplayer.model.BridgeEvent
import io.github.ethanffu.luminaplayer.model.BridgeSnapshot
import io.github.ethanffu.luminaplayer.model.CoreSubtitleStyleOp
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

    fun sortQueue(sortBy: String): String = JSONObject()
        .put("action", "sort_queue")
        .put("sort_by", sortBy)
        .toString()

    fun reverseQueue(): String = simple("reverse_queue")
    fun deduplicateQueue(): String = simple("deduplicate_queue")

    fun deleteHistory(uri: String): String = JSONObject()
        .put("action", "delete_history")
        .put("uri", uri)
        .toString()

    fun clearHistory(): String = simple("clear_history")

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

    fun addExternalSubtitle(path: String): String = JSONObject()
        .put("action", "add_external_subtitle")
        .put("path", path)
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
            val trimmed = uri.trim()
            if (trimmed.isEmpty()) continue
            val source = JSONObject()
            // Match core MediaSource storage keys: content/file/http URIs stay
            // `uri` sources; plain absolute filesystem paths use `local_path`
            // so history/resume keys match the library scanner's canonical path.
            if (trimmed.contains("://")) {
                source.put("uri", trimmed)
            } else {
                source.put("local_path", trimmed)
            }
            sources.put(source)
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
            capabilities = parseSnapshotCapabilities(obj),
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
                    path = op.nullableString("path"),
                    subtitleStyle = parseCoreSubtitleStyle(op.optJSONObject("style")),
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
                    externalFilename = obj.nullableString("external_filename"),
                    default = obj.optBoolean("default", false),
                )
            )
        }
        return result
    }

    private fun parseSnapshotCapabilities(root: JSONObject): SnapshotCapabilities {
        val state = parseCapabilityState(root)
        return SnapshotCapabilities(
            features = state.features,
            unknownFeatures = state.unknownFeatures,
            hwdecModes = state.hwdecModes,
            volumeMin = state.volumeMin,
            volumeMax = state.volumeMax,
            speedMin = state.speedMin,
            speedMax = state.speedMax,
            revision = state.revision,
            parityFeatures = state.parityFeatures,
            p2Platform = state.p2Platform,
            exemptions = state.exemptions,
            degradeDecisions = state.degradeDecisions,
        )
    }

    private fun parseCoreSubtitleStyle(obj: JSONObject?): CoreSubtitleStyleOp? {
        if (obj == null) return null
        return CoreSubtitleStyleOp(
            scale = finiteOr(obj.optDouble("scale", 1.0), 1.0),
            pos = obj.optInt("pos", 100).coerceIn(0, 100),
            color = obj.optString("color", "#FFFFFF"),
            borderSize = finiteOr(obj.optDouble("border_size", 2.5), 2.5),
            borderColor = obj.optString("border_color", "#CC000000"),
            bgOpacity = finiteOr(obj.optDouble("bg_opacity", 0.0), 0.0),
            bold = obj.optBoolean("bold", false),
        )
    }

    // ------------------------------------------------------------------
    // W0 capability payload parsing (uiCapabilities + parity + exemptions)
    // ------------------------------------------------------------------

    /** Parse an init/health/capabilities payload or snapshot object into UI capability state. */
    fun parseCapabilityState(raw: String): CapabilityState {
        return try {
            parseCapabilityState(JSONObject(raw))
        } catch (_: Throwable) {
            CapabilityState()
        }
    }

    fun parseCapabilityState(root: JSONObject): CapabilityState {
        val ui = root.optJSONObject("uiCapabilities") ?: root.optJSONObject("capabilities") ?: root
        val features = optStringList(ui, "features")
        val unknownFeatures = optStringList(ui, "unknown_features", "unknownFeatures")
        val hwdecModes = parseHwdecModes(ui)
        val rawVolumeMin = optDoubleAny(ui, "volume_min", "volumeMin", default = 0.0)
        val rawVolumeMax = optDoubleAny(ui, "volume_max", "volumeMax", default = 100.0)
        val safeVolumeMin = finiteOr(rawVolumeMin, 0.0).coerceIn(0.0, 150.0)
        val safeVolumeMax = finiteOr(rawVolumeMax, 150.0).coerceIn(safeVolumeMin, 150.0)
        val speedRange = ui.optJSONObject("speed_range") ?: ui.optJSONObject("speedRange")
        val rawSpeedMin = if (ui.has("speed_min") || ui.has("speedMin")) {
            optDoubleAny(ui, "speed_min", "speedMin", default = 0.25)
        } else {
            finiteOr(speedRange?.optDouble("min", 0.25) ?: 0.25, 0.25)
        }
        val rawSpeedMax = if (ui.has("speed_max") || ui.has("speedMax")) {
            optDoubleAny(ui, "speed_max", "speedMax", default = 4.0)
        } else {
            finiteOr(speedRange?.optDouble("max", 4.0) ?: 4.0, 4.0)
        }
        val validSpeed = rawSpeedMin.isFinite() && rawSpeedMax.isFinite() &&
            rawSpeedMin > 0.0 && rawSpeedMin <= rawSpeedMax
        val speedMin = if (validSpeed) rawSpeedMin.coerceIn(0.25, 4.0) else 0.25
        val speedMax = if (validSpeed) rawSpeedMax.coerceIn(speedMin, 4.0) else 4.0

        val parityObject = root.optJSONObject("parityCapabilities")
            ?: root.optJSONObject("parity_capabilities")
        val directParity = if (parityObject != null) {
            optStringList(parityObject, "features")
        } else {
            optStringList(root, "parityFeatures", "parity_features")
        }
        val p2 = parseP2Platform(root)
        val hasCanonicalParity = parityObject != null || directParity.isNotEmpty()
        val parityFeatures = when {
            hasCanonicalParity -> directParity
            p2.isNotEmpty() -> featuresFromLegacyP2(p2)
            else -> emptyList()
        }.map { it.trim() }.filter { it.isNotEmpty() }.distinct()
        // W0: canonical parityCapabilities always takes precedence; legacy
        // p2Capabilities is only a derived alias / fallback input when parity
        // is absent.
        val p2Platform = if (hasCanonicalParity || p2.isNotEmpty()) {
            deriveP2Platform(parityFeatures)
        } else {
            emptyMap()
        }

        val exemptions = parseExemptions(root.optJSONObject("exemptions"))
        val degradeDecisions = parseDegradeDecisions(root)
        return CapabilityState(
            features = features,
            unknownFeatures = unknownFeatures,
            hwdecModes = hwdecModes,
            volumeMin = safeVolumeMin,
            volumeMax = safeVolumeMax,
            speedMin = speedMin,
            speedMax = speedMax,
            revision = ui.optInt("revision", 0).coerceAtLeast(0),
            parityFeatures = parityFeatures,
            p2Platform = p2Platform,
            exemptions = exemptions,
            degradeDecisions = degradeDecisions,
        )
    }

    private fun parseHwdecModes(ui: JSONObject): List<String> {
        val array = ui.optJSONArray("hwdec_modes")
            ?: ui.optJSONArray("hwdecModes")
            ?: ui.optJSONObject("hwdec")?.optJSONArray("modes")
            ?: return emptyList()
        return (0 until array.length()).mapNotNull { index ->
            array.optString(index).trim().takeIf { it.isNotEmpty() }
        }
    }

    private fun parseP2Platform(root: JSONObject): Map<String, Boolean> {
        val obj = root.optJSONObject("p2Capabilities") ?: root.optJSONObject("p2_capabilities") ?: return emptyMap()
        val keys = mapOf(
            "media_library" to listOf("media_library", "mediaLibrary"),
            "history_playlists_favorites_search" to listOf(
                "history_playlists_favorites_search",
                "historyPlaylistsFavoritesSearch",
            ),
            "themes_locale" to listOf("themes_locale", "themesLocale"),
            "background_audio_mini_player" to listOf(
                "background_audio_mini_player",
                "backgroundAudioMiniPlayer",
            ),
            "media_session" to listOf("media_session", "mediaSession"),
            "keyboard_pointer_shortcuts" to listOf(
                "keyboard_pointer_shortcuts",
                "keyboardPointerShortcuts",
            ),
        )
        return keys.mapValues { (_, aliases) ->
            aliases.any { alias -> obj.optBoolean(alias, false) }
        }
    }

    private fun featuresFromLegacyP2(p2: Map<String, Boolean>): List<String> {
        val result = mutableListOf<String>()
        if (p2["media_library"] == true) {
            result.add("library_scan")
            result.add("library_resume")
        }
        if (p2["history_playlists_favorites_search"] == true) {
            result.add("history")
            result.add("playlists")
            result.add("favorites")
            result.add("search")
        }
        if (p2["themes_locale"] == true) {
            result.add("themes")
            result.add("locale")
        }
        if (p2["background_audio_mini_player"] == true) {
            result.add("background_audio")
            result.add("mini_player")
        }
        if (p2["media_session"] == true) result.add("media_session")
        if (p2["keyboard_pointer_shortcuts"] == true) result.add("shortcuts")
        return result
    }

    private fun deriveP2Platform(parity: List<String>): Map<String, Boolean> = mapOf(
        "media_library" to (parity.contains("library_scan") && parity.contains("library_resume")),
        "history_playlists_favorites_search" to (
            parity.contains("history") && parity.contains("playlists") &&
                parity.contains("favorites") && parity.contains("search")
            ),
        "themes_locale" to (parity.contains("themes") && parity.contains("locale")),
        "background_audio_mini_player" to (
            parity.contains("background_audio") && parity.contains("mini_player")
            ),
        "media_session" to parity.contains("media_session"),
        "keyboard_pointer_shortcuts" to parity.contains("shortcuts"),
    )

    private fun parseExemptions(obj: JSONObject?): Map<String, ExemptionState> {
        val result = LinkedHashMap<String, ExemptionState>(AndroidExemptions.defaults)
        if (obj == null) return result
        for (id in AndroidExemptions.orderedIds) {
            val entry = findExemptionEntry(obj, id) ?: continue
            val reason = entry.nullableString("reason")?.takeIf { it.isNotBlank() }
                ?: AndroidExemptions.defaultReason(id)
            val reasonKey = (entry.nullableString("reasonKey") ?: entry.nullableString("reason_key"))
                ?.takeIf { it.isNotBlank() } ?: AndroidExemptions.defaultReasonKey(id)
            // Exemptions are structurally never supported; ignore any wire claim.
            result[id] = ExemptionState(
                id = id,
                supported = false,
                reason = reason,
                reasonKey = reasonKey,
            )
        }
        return result
    }

    private fun findExemptionEntry(obj: JSONObject, id: String): JSONObject? {
        obj.optJSONObject(id)?.let { return it }
        val names = obj.keys()
        while (names.hasNext()) {
            val key = names.next()
            if (AndroidExemptions.normalizeId(key) == id) {
                return obj.optJSONObject(key)
            }
        }
        return null
    }

    private fun parseDegradeDecisions(root: JSONObject): List<DegradeDecisionState> {
        val array = root.optJSONArray("degradeDecisions")
            ?: root.optJSONArray("degrade_decisions")
            ?: return emptyList()
        val result = ArrayList<DegradeDecisionState>(array.length())
        for (index in 0 until array.length()) {
            val item = array.optJSONObject(index) ?: continue
            val group = item.optString("group", "").trim()
            if (group.isEmpty()) continue
            val rawExemption = item.nullableString("exemption")?.let { AndroidExemptions.normalizeId(it) }
            val fixedExemption = AndroidExemptions.orderedIds.firstOrNull {
                it == group || it == rawExemption
            }
            val exemption = fixedExemption ?: rawExemption
            val supported = if (fixedExemption != null) false else item.optBoolean("supported", false)
            // Fixed owner-approved exemptions always emit Android's disable
            // decision with the exact shared reason/reason key, regardless of
            // inconsistent wire claims.
            val action = fixedExemption?.let { "disable" } ?: item.nullableString("action")
            val reason = fixedExemption?.let { AndroidExemptions.defaultReason(it) }
                ?: item.nullableString("reason")
            val reasonKey = fixedExemption?.let { AndroidExemptions.defaultReasonKey(it) }
                ?: (item.nullableString("reasonKey") ?: item.nullableString("reason_key"))
            result.add(
                DegradeDecisionState(
                    shell = item.optString("shell", "android_kotlin"),
                    group = group,
                    supported = supported,
                    action = action,
                    reason = reason,
                    reasonKey = reasonKey,
                    exemption = exemption,
                )
            )
        }
        return result
    }

    private fun optStringList(obj: JSONObject, vararg names: String): List<String> {
        val array = names.firstNotNullOfOrNull { name -> obj.optJSONArray(name) } ?: return emptyList()
        val values = ArrayList<String>(array.length())
        for (index in 0 until array.length()) {
            val value = array.optString(index).trim()
            if (value.isNotEmpty()) values.add(value)
        }
        return values
    }

    private fun optDoubleAny(obj: JSONObject, vararg names: String, default: Double): Double {
        for (name in names) {
            if (obj.has(name) && !obj.isNull(name)) {
                return finiteOr(obj.optDouble(name, default), default)
            }
        }
        return default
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
        .put("external_filename", track.externalFilename ?: JSONObject.NULL)
        .put("default", track.default)
}
