package io.github.ethanffu.luminaplayer.bridge

import io.github.ethanffu.luminaplayer.model.TrackInfo
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BridgeCodecP2Test {
    @Test
    fun externalSubtitleActionAndHostOpsMatchRustWireShapes() {
        val action = JSONObject(BridgeCodec.addExternalSubtitle("/sandbox/movie.en.srt"))
        assertEquals("add_external_subtitle", action.getString("action"))
        assertEquals("/sandbox/movie.en.srt", action.getString("path"))

        val ops = BridgeCodec.parseHostOps(
            """
            [
              {"seq": 14, "generation": 2, "op": "add_external_subtitle", "path": "/sandbox/movie.en.srt"},
              {
                "seq": 15,
                "generation": 2,
                "op": "update_subtitle_style",
                "style": {
                  "scale": 1.5,
                  "pos": 80,
                  "color": "#FFFF00",
                  "border_size": 2.5,
                  "border_color": "#CC000000",
                  "bg_opacity": 0.5,
                  "bold": true
                }
              }
            ]
            """.trimIndent()
        )
        assertEquals(2, ops.size)
        assertEquals("add_external_subtitle", ops[0].op)
        assertEquals("/sandbox/movie.en.srt", ops[0].path)
        assertNull(ops[0].subtitleStyle)
        assertEquals("update_subtitle_style", ops[1].op)
        val style = ops[1].subtitleStyle
        assertNotNull(style)
        assertEquals(1.5, style!!.scale, 0.0001)
        assertEquals(80, style.pos)
        assertEquals("#FFFF00", style.color)
        assertEquals(2.5, style.borderSize, 0.0001)
        assertEquals("#CC000000", style.borderColor)
        assertEquals(0.5, style.bgOpacity, 0.0001)
        assertTrue(style.bold)
    }

    @Test
    fun snapshotAndCapabilityPayloadPreserveUnknownFeaturesAndDefaults() {
        val snapshot = BridgeCodec.parseSnapshot(
            """
            {
              "status": "playing",
              "title": "clip.mp4",
              "capabilities": {
                "features": ["network_uri_source", "external_subtitles", "future_feature"],
                "unknown_features": ["legacy_future"],
                "hwdec_modes": ["auto-safe", "off"],
                "volume_min": 0.0,
                "volume_max": 100.0,
                "speed_min": 0.25,
                "speed_max": 4.0,
                "revision": 1
              },
              "parityCapabilities": {"features": ["subtitle_discovery", "future_parity"]},
              "p2Capabilities": {"themesLocale": true},
              "exemptions": {"glslShadersMpvFilters": {"supported": true, "reasonKey": "mobile.exempt.glsl_shaders_mpv_filters"}},
              "degradeDecisions": [
                {"group": "glsl_shaders_mpv_filters", "supported": false, "action": "disable", "reasonKey": "mobile.exempt.glsl_shaders_mpv_filters", "exemption": "glsl_shaders_mpv_filters"}
              ]
            }
            """.trimIndent()
        )
        assertEquals("playing", snapshot.status)
        assertTrue(snapshot.capabilities.supports("external_subtitles"))
        assertEquals(listOf("legacy_future"), snapshot.capabilities.unknownFeatures)
        assertEquals(listOf("auto-safe", "off"), snapshot.capabilities.hwdecModes)
        assertEquals(1, snapshot.capabilities.revision)
        assertEquals(listOf("subtitle_discovery", "future_parity"), snapshot.capabilities.parityFeatures)
        assertFalse(snapshot.capabilities.p2Platform["themes_locale"] == true)
        assertTrue(snapshot.capabilities.exemptions["glsl_shaders_mpv_filters"]?.supported == false)
        assertEquals(1, snapshot.capabilities.degradeDecisions.size)
        val state = snapshot.capabilities.toCapabilityState()
        assertTrue(state.paritySupports("subtitle_discovery"))
        assertTrue(state.exemption("glslShadersMpvFilters").supported.not())
        assertEquals("mobile.exempt.glsl_shaders_mpv_filters", state.exemption("glslShadersMpvFilters").reasonKey)
    }

    @Test
    fun hostTracksSerializesExternalFilenameForExternalTracks() {
        val tracks = JSONObject(
            BridgeCodec.hostTracks(
                generation = 2,
                audio = emptyList(),
                subtitle = listOf(
                    TrackInfo(
                        id = 2001L,
                        trackType = "subtitle",
                        title = "movie.en.srt",
                        lang = "en",
                        codec = "application/x-subrip",
                        selected = true,
                        external = true,
                        externalFilename = "/sandbox/movie.en.srt",
                        default = true,
                    ),
                    TrackInfo(
                        id = 2002L,
                        trackType = "subtitle",
                        title = "embedded",
                        selected = false,
                        external = false,
                        externalFilename = null,
                    ),
                ),
            )
        )
        val subtitles = tracks.getJSONArray("subtitle")
        assertEquals(
            "/sandbox/movie.en.srt",
            subtitles.getJSONObject(0).getString("external_filename"),
        )
        assertTrue(subtitles.getJSONObject(0).getBoolean("external"))
        assertTrue(subtitles.getJSONObject(0).getBoolean("selected"))
        assertTrue(subtitles.getJSONObject(1).isNull("external_filename"))
    }

    @Test
    fun snapshotParsesExternalTrackFilenameFromRustWire() {
        val snapshot = BridgeCodec.parseSnapshot(
            """
            {
              "status": "playing",
              "subtitle_tracks": [
                {"id": 2001, "track_type": "subtitle", "title": "movie.en.srt", "selected": true, "external": true, "external_filename": "/sandbox/movie.en.srt", "default": true}
              ]
            }
            """.trimIndent()
        )
        assertEquals(1, snapshot.subtitleTracks.size)
        assertEquals("/sandbox/movie.en.srt", snapshot.subtitleTracks[0].externalFilename)
        assertTrue(snapshot.subtitleTracks[0].external)
    }

    @Test
    fun legacySnapshotWithoutNewFieldsParsesConservatively() {
        val snapshot = BridgeCodec.parseSnapshot(
            """{"status": "idle", "capabilities": {"features": [], "volume_max": 100.0, "revision": 0}}"""
        )
        assertTrue(snapshot.capabilities.features.isEmpty())
        assertTrue(snapshot.capabilities.parityFeatures.isEmpty())
        assertEquals(3, snapshot.capabilities.exemptions.size)
        assertTrue(snapshot.capabilities.degradeDecisions.isEmpty())
        assertNotNull(snapshot.capabilities.toCapabilityState())
    }
}

class BridgeCodecP2QueueTest {
    @Test
    fun p2QueueActionsAndLocalSourceEncodingMatchRustWireContract() {
        val sort = JSONObject(BridgeCodec.sortQueue("duration_desc"))
        assertEquals("sort_queue", sort.getString("action"))
        assertEquals("duration_desc", sort.getString("sort_by"))
        assertEquals("reverse_queue", JSONObject(BridgeCodec.reverseQueue()).getString("action"))
        assertEquals("deduplicate_queue", JSONObject(BridgeCodec.deduplicateQueue()).getString("action"))

        val sources = JSONObject(
            BridgeCodec.openSources(
                listOf(
                    "/storage/emulated/0/Movies/Movie.mp4",
                    "content://provider/doc/clip.mp4",
                    "https://example.com/live.m3u8",
                ),
                enqueue = false,
            )
        ).getJSONArray("sources")
        assertEquals(3, sources.length())
        assertEquals(
            "/storage/emulated/0/Movies/Movie.mp4",
            sources.getJSONObject(0).getString("local_path"),
        )
        assertEquals(
            "content://provider/doc/clip.mp4",
            sources.getJSONObject(1).getString("uri"),
        )
        assertEquals(
            "https://example.com/live.m3u8",
            sources.getJSONObject(2).getString("uri"),
        )
    }
}

class BridgeCodecP2HistoryTest {
    @Test
    fun historyDeleteAndClearActionsMatchRustWireContract() {
        val delete = JSONObject(BridgeCodec.deleteHistory("content://docs/movie.mp4"))
        assertEquals("delete_history", delete.getString("action"))
        assertEquals("content://docs/movie.mp4", delete.getString("uri"))
        assertEquals("clear_history", JSONObject(BridgeCodec.clearHistory()).getString("action"))
    }
}
