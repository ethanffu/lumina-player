package io.github.ethanffu.luminaplayer.bridge

import io.github.ethanffu.luminaplayer.model.MediaSourceInfo
import io.github.ethanffu.luminaplayer.model.TrackInfo
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BridgeCodecTest {
    @Test
    fun actionPayloadsMatchSnakeCaseBridgeContract() {
        val open = JSONObject(BridgeCodec.openSources(listOf("content://docs/a.mp4"), enqueue = false))
        assertEquals("open_sources", open.getString("action"))
        assertEquals("content://docs/a.mp4", open.getJSONArray("sources").getJSONObject(0).getString("uri"))

        val enqueue = JSONObject(BridgeCodec.openSources(listOf("https://example.com/a.mp4"), enqueue = true))
        assertEquals("enqueue_sources", enqueue.getString("action"))

        val url = JSONObject(BridgeCodec.openUrl("https://example.com/a.mp4", enqueue = true))
        assertEquals("open_url", url.getString("action"))
        assertEquals("https://example.com/a.mp4", url.getString("url"))
        assertTrue(url.getBoolean("enqueue"))

        val seek = JSONObject(BridgeCodec.seekAbsolute(12.5))
        assertEquals("seek_absolute", seek.getString("action"))
        assertEquals(12.5, seek.getDouble("seconds"), 0.0001)

        val volume = JSONObject(BridgeCodec.setVolume(80.0))
        assertEquals("set_volume", volume.getString("action"))
        assertEquals(80.0, volume.getDouble("volume"), 0.0001)

        val speed = JSONObject(BridgeCodec.setSpeed(1.25))
        assertEquals("set_speed", speed.getString("action"))
        assertEquals(1.25, speed.getDouble("speed"), 0.0001)

        val track = JSONObject(BridgeCodec.setAudioTrack(1001L))
        assertEquals("set_audio_track", track.getString("action"))
        assertEquals(1001L, track.getLong("track_id"))
        assertTrue(JSONObject(BridgeCodec.setSubtitleTrack(null)).isNull("track_id"))

        val remove = JSONObject(BridgeCodec.removePlaylistItem(2))
        assertEquals("remove_playlist_item", remove.getString("action"))
        assertEquals(2, remove.getInt("index"))

        val move = JSONObject(BridgeCodec.movePlaylistItem(0, 3))
        assertEquals("move_playlist_item", move.getString("action"))
        assertEquals(0, move.getInt("from"))
        assertEquals(3, move.getInt("to"))

        val repeat = JSONObject(BridgeCodec.setRepeatMode("repeat_all"))
        assertEquals("set_repeat_mode", repeat.getString("action"))
        assertEquals("repeat_all", repeat.getString("mode"))

        val viewport = JSONObject(BridgeCodec.resizeViewport(1920, 1080))
        assertEquals("resize_viewport", viewport.getString("action"))
        assertEquals(1920, viewport.getInt("width"))
        assertEquals(1080, viewport.getInt("height"))

        assertEquals("play", JSONObject(BridgeCodec.play()).getString("action"))
        assertEquals("pause", JSONObject(BridgeCodec.pause()).getString("action"))
        assertEquals("toggle_pause", JSONObject(BridgeCodec.togglePause()).getString("action"))
        assertEquals("stop", JSONObject(BridgeCodec.stop()).getString("action"))
        assertEquals("next_track", JSONObject(BridgeCodec.nextTrack()).getString("action"))
        assertEquals("previous_track", JSONObject(BridgeCodec.previousTrack()).getString("action"))
        assertEquals("cycle_repeat_mode", JSONObject(BridgeCodec.cycleRepeatMode()).getString("action"))
        assertEquals("clear_playlist", JSONObject(BridgeCodec.clearPlaylist()).getString("action"))
        assertEquals("play_index", JSONObject(BridgeCodec.playIndex(1)).getString("action"))
        assertEquals(
            "restore_saved_queue",
            JSONObject(BridgeCodec.restoreSavedQueue()).getString("action"),
        )
    }

    @Test
    fun parseSnapshotMapsTracksPlaylistAndCapabilities() {
        val json = """
            {
              "status": "playing",
              "source": {"uri": "content://docs/clip.mp4"},
              "title": "clip.mp4",
              "position": 12.5,
              "duration": 120.0,
              "volume": 75.0,
              "muted": false,
              "speed": 1.25,
              "buffering": true,
              "buffering_percent": 40,
              "audio_tracks": [
                {"id": 1001, "track_type": "audio", "title": "Japanese", "lang": "jpn", "codec": "audio/mp4a-latm", "selected": true, "external": false, "external_filename": null, "default": true}
              ],
              "subtitle_tracks": [
                {"id": 2002, "track_type": "subtitle", "title": null, "lang": "eng", "codec": "text/vtt", "selected": false, "external": false, "external_filename": null, "default": false}
              ],
              "active_audio_track": 1001,
              "active_subtitle_track": null,
              "subtitle_visible": true,
              "hwdec_requested": "auto-safe",
              "hwdec_in_use": null,
              "capabilities": {
                "features": ["network_uri_source", "local_path_source", "audio_track_selection", "subtitle_track_selection"],
                "hwdec": {"modes": ["auto-safe", "off"]},
                "volume_min": 0.0,
                "volume_max": 100.0,
                "speed_range": {"min": 0.25, "max": 4.0},
                "revision": 0
              },
              "viewport": {"width": 1080, "height": 1920},
              "playlist": {
                "items": [
                  {"title": "clip.mp4", "source": {"uri": "content://docs/clip.mp4"}, "duration": 120.0},
                  {"title": "next.mp4", "source": {"uri": "https://example.com/next.mp4"}, "duration": null}
                ],
                "cursor": 0,
                "repeat": "repeat_all"
              }
            }
        """.trimIndent()
        val snapshot = BridgeCodec.parseSnapshot(json)
        assertEquals("playing", snapshot.status)
        assertEquals("content://docs/clip.mp4", snapshot.source?.uri)
        assertEquals("clip.mp4", snapshot.source?.displayName())
        assertEquals("clip.mp4", snapshot.title)
        assertEquals(12.5, snapshot.position, 0.0001)
        assertEquals(120.0, snapshot.duration, 0.0001)
        assertEquals(75.0, snapshot.volume, 0.0001)
        assertEquals(1.25, snapshot.speed, 0.0001)
        assertTrue(snapshot.buffering)
        assertEquals(40, snapshot.bufferingPercent)
        assertEquals(1, snapshot.audioTracks.size)
        assertEquals(1001L, snapshot.audioTracks[0].id)
        assertEquals(listOf("Japanese", "jpn", "audio/mp4a-latm"), snapshot.audioTracks[0].labelParts())
        assertEquals(1, snapshot.subtitleTracks.size)
        assertNull(snapshot.subtitleTracks[0].title)
        assertEquals(1001L, snapshot.activeAudioTrack)
        assertNull(snapshot.activeSubtitleTrack)
        assertEquals(1080, snapshot.viewport.width)
        assertEquals(1920, snapshot.viewport.height)
        assertTrue(snapshot.capabilities.supports("network_uri_source"))
        assertEquals(100.0, snapshot.capabilities.volumeMax, 0.0001)
        assertEquals(2, snapshot.playlist.items.size)
        assertEquals(0, snapshot.playlist.cursor)
        assertEquals("next.mp4", snapshot.playlist.items[1].title)
        assertNull(snapshot.playlist.items[1].duration)
        assertTrue(snapshot.playlist.canGoNext())
    }

    @Test
    fun parseEventsAndHostOpsHandleEnvelopes() {
        val events = BridgeCodec.parseEvents(
            """{"events":[{"event":"state_changed"},{"event":"osd","kind":"volume","text":"Volume 80%"}]}"""
        )
        assertEquals(2, events.size)
        assertEquals("state_changed", events[0].event)
        assertEquals("osd", events[1].event)
        assertEquals("volume", events[1].kind)
        assertEquals("Volume 80%", events[1].text)
        assertTrue(BridgeCodec.parseEvents("{\"events\":[]}").isEmpty())

        val ops = BridgeCodec.parseHostOps(
            """
            [
              {"seq": 1, "generation": 2, "op": "load", "source": {"uri": "https://example.com/a.mp4"}, "start_position_secs": 3.5},
              {"seq": 2, "generation": 2, "op": "set_audio_track", "track_id": 1001},
              {"seq": 3, "generation": 2, "op": "set_subtitle_track", "track_id": null},
              {"seq": 4, "generation": 2, "op": "set_volume", "volume_percent": 65.0},
              {"seq": 5, "generation": 2, "op": "set_mute", "muted": true},
              {"seq": 6, "generation": 2, "op": "set_speed", "speed": 1.5},
              {"seq": 7, "generation": 2, "op": "seek", "position_secs": 12.0}
            ]
            """.trimIndent()
        )
        assertEquals(7, ops.size)
        assertEquals("load", ops[0].op)
        assertEquals("https://example.com/a.mp4", ops[0].source?.uri)
        assertEquals(3.5, ops[0].startPositionSecs ?: 0.0, 0.0001)
        assertEquals("set_audio_track", ops[1].op)
        assertEquals(1001L, ops[1].trackId)
        assertEquals("set_subtitle_track", ops[2].op)
        assertNull(ops[2].trackId)
        assertEquals(65.0, ops[3].volumePercent, 0.0001)
        assertTrue(ops[4].muted)
        assertEquals(1.5, ops[5].speed, 0.0001)
        assertEquals(12.0, ops[6].positionSecs, 0.0001)
        assertTrue(BridgeCodec.parseHostOps("[]").isEmpty())
    }

    @Test
    fun hostEventBuildersProduceRustWireShapes() {
        val prepared = JSONObject(
            BridgeCodec.hostPrepared(
                generation = 3,
                durationSecs = 123.5,
                width = 1920,
                height = 1080,
                hasVideo = true,
                hasAudio = true,
                title = "Clip",
            )
        )
        assertEquals(3L, prepared.getLong("generation"))
        assertEquals("prepared", prepared.getString("type"))
        assertEquals(123.5, prepared.getDouble("duration_secs"), 0.0001)
        assertEquals(1920, prepared.getInt("width"))
        assertEquals(1080, prepared.getInt("height"))
        assertTrue(prepared.getBoolean("has_video"))
        assertTrue(prepared.getBoolean("has_audio"))
        assertEquals("Clip", prepared.getString("title"))

        val state = JSONObject(BridgeCodec.hostState(3, "playing"))
        assertEquals("state", state.getString("type"))
        assertEquals("playing", state.getString("state"))

        val position = JSONObject(BridgeCodec.hostPosition(3, 12.0, 100.0))
        assertEquals("position", position.getString("type"))
        assertEquals(12.0, position.getDouble("position_secs"), 0.0001)
        assertEquals(100.0, position.getDouble("duration_secs"), 0.0001)

        val buffering = JSONObject(BridgeCodec.hostBuffering(3, true, 50))
        assertEquals("buffering", buffering.getString("type"))
        assertTrue(buffering.getBoolean("buffering"))
        assertEquals(50, buffering.getInt("percent"))

        val completed = JSONObject(BridgeCodec.hostCompleted(3))
        assertEquals("completed", completed.getString("type"))
        assertEquals(3L, completed.getLong("generation"))

        val error = JSONObject(BridgeCodec.hostError(3, "android: boom", "2001"))
        assertEquals("error", error.getString("type"))
        assertEquals("android: boom", error.getString("message"))
        assertEquals("2001", error.getString("code"))

        val warning = JSONObject(BridgeCodec.hostWarning(3, "android: slow"))
        assertEquals("warning", warning.getString("type"))
        assertEquals("android: slow", warning.getString("message"))

        val tracks = JSONObject(
            BridgeCodec.hostTracks(
                3,
                listOf(
                    TrackInfo(
                        id = 1001L,
                        trackType = "audio",
                        title = "Japanese",
                        lang = "jpn",
                        codec = "audio/mp4a-latm",
                        selected = true,
                        external = false,
                        default = true,
                    )
                ),
                emptyList(),
            )
        )
        assertEquals("tracks", tracks.getString("type"))
        val audio = tracks.getJSONArray("audio")
        assertEquals(1, audio.length())
        assertEquals("audio", audio.getJSONObject(0).getString("track_type"))
        assertEquals("Japanese", audio.getJSONObject(0).getString("title"))
        assertEquals(0, tracks.getJSONArray("subtitle").length())

        val result = JSONObject(BridgeCodec.hostCommandResult(3, 7, true, null))
        assertEquals("command_result", result.getString("type"))
        assertEquals(7L, result.getLong("seq"))
        assertTrue(result.getBoolean("ok"))
        assertFalse(result.has("error"))
    }

    @Test
    fun mediaSourceInfoDefaultsAreSafe() {
        val source = MediaSourceInfo()
        assertEquals("", source.displayName())
        val fromTrack = TrackInfo(id = 5, trackType = "subtitle")
        assertTrue(fromTrack.labelParts().isEmpty())
    }

    @Test
    fun openSourcesListIncludesEveryUriInOrder() {
        val json = JSONObject(
            BridgeCodec.openSources(listOf("content://a", "content://b"), enqueue = false)
        )
        val sources = json.getJSONArray("sources")
        assertEquals(2, sources.length())
        assertEquals("content://a", sources.getJSONObject(0).getString("uri"))
        assertEquals("content://b", sources.getJSONObject(1).getString("uri"))
    }
}
