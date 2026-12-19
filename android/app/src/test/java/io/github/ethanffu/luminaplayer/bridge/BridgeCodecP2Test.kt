package io.github.ethanffu.luminaplayer.bridge

import org.json.JSONObject
import org.junit.Assert.assertEquals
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
        assertTrue(snapshot.capabilities.p2Platform["themes_locale"] == true)
        assertTrue(snapshot.capabilities.exemptions["glsl_shaders_mpv_filters"]?.supported == false)
        assertEquals(1, snapshot.capabilities.degradeDecisions.size)
        val state = snapshot.capabilities.toCapabilityState()
        assertTrue(state.paritySupports("subtitle_discovery"))
        assertTrue(state.exemption("glslShadersMpvFilters").supported.not())
        assertEquals("mobile.exempt.glsl_shaders_mpv_filters", state.exemption("glslShadersMpvFilters").reasonKey)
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
