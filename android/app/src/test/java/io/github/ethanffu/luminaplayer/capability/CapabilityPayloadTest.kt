package io.github.ethanffu.luminaplayer.capability

import io.github.ethanffu.luminaplayer.bridge.BridgeCodec
import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class CapabilityPayloadTest {
    private val w0Payload = """
        {
          "uiCapabilities": {
            "features": ["network_uri_source", "external_subtitles", "subtitle_style"],
            "unknown_features": ["future_t2_feature"],
            "hwdec_modes": ["auto-safe", "off"],
            "volume_min": 0.0,
            "volume_max": 100.0,
            "speed_min": 0.25,
            "speed_max": 4.0,
            "revision": 2
          },
          "parityCapabilities": {
            "features": ["subtitle_discovery", "subtitle_basic_styling", "themes", "locale", "shortcuts", "media_session", "future_parity_feature"]
          },
          "p2Capabilities": {
            "mediaLibrary": false,
            "historyPlaylistsFavoritesSearch": false,
            "themesLocale": true,
            "backgroundAudioMiniPlayer": false,
            "mediaSession": true,
            "keyboardPointerShortcuts": true
          },
          "exemptions": {
            "glslShadersMpvFilters": {
              "supported": true,
              "reason": "fixed reason",
              "reasonKey": "mobile.exempt.glsl_shaders_mpv_filters"
            },
            "ytdlpStreamResolution": {
              "supported": false,
              "reason": "fixed ytdlp",
              "reasonKey": "mobile.exempt.ytdlp_stream_resolution"
            },
            "ffmpegCliDependentFeatures": {
              "supported": true,
              "reasonKey": "mobile.exempt.ffmpeg_cli_dependent_features"
            }
          },
          "degradeDecisions": [
            {
              "shell": "android_kotlin",
              "group": "subtitle_discovery_and_styling",
              "supported": true,
              "action": null,
              "reason": null,
              "reasonKey": null,
              "exemption": null
            },
            {
              "shell": "android_kotlin",
              "group": "glsl_shaders_mpv_filters",
              "supported": false,
              "action": "disable",
              "reason": "exempt",
              "reasonKey": "mobile.exempt.glsl_shaders_mpv_filters",
              "exemption": "glsl_shaders_mpv_filters"
            },
            {
              "shell": "android_kotlin",
              "group": "media_library",
              "supported": false,
              "action": "disable",
              "reason": "unsupported",
              "reason_key": "mobile.capability.unsupported",
              "exemption": null
            }
          ]
        }
    """.trimIndent()

    @Test
    fun parsesW0CapabilityPayloadWithCamelCaseAndroidKeysAndUnknownPreservation() {
        val state = BridgeCodec.parseCapabilityState(w0Payload)
        assertEquals(
            listOf("network_uri_source", "external_subtitles", "subtitle_style"),
            state.features,
        )
        assertTrue(state.supports("external_subtitles"))
        assertFalse(state.supports("subtitle_delay"))
        assertEquals(listOf("future_t2_feature"), state.unknownFeatures)
        assertEquals(listOf("auto-safe", "off"), state.hwdecModes)
        assertEquals(2, state.revision)
        assertEquals(100.0, state.volumeMax, 0.0001)
        assertEquals(4.0, state.speedMax, 0.0001)
        assertEquals(
            listOf(
                "subtitle_discovery",
                "subtitle_basic_styling",
                "themes",
                "locale",
                "shortcuts",
                "media_session",
                "future_parity_feature",
            ),
            state.parityFeatures,
        )
        assertTrue(state.paritySupports("subtitle_discovery"))
        assertFalse(state.paritySupports("danmaku"))
        assertTrue(state.p2Supports("themes_locale"))
        assertTrue(state.p2Supports("keyboard_pointer_shortcuts"))
        assertFalse(state.p2Supports("media_library"))

        // Exemption wire claims are coerced to unsupported and fixed reason keys win.
        val shaders = state.exemption("glslShadersMpvFilters")
        assertEquals(AndroidExemptions.GLSL_SHADERS_MPV_FILTERS, shaders.id)
        assertFalse(shaders.supported)
        assertEquals("fixed reason", shaders.reason)
        assertEquals("mobile.exempt.glsl_shaders_mpv_filters", shaders.reasonKey)
        val ytdlp = state.exemption(AndroidExemptions.YTDLP_STREAM_RESOLUTION)
        assertFalse(ytdlp.supported)
        assertEquals("fixed ytdlp", ytdlp.reason)
        val ffmpeg = state.exemption(AndroidExemptions.FFMPEG_CLI_DEPENDENT_FEATURES)
        assertFalse(ffmpeg.supported)
        assertEquals(
            AndroidExemptions.defaultReason(AndroidExemptions.FFMPEG_CLI_DEPENDENT_FEATURES),
            ffmpeg.reason,
        )
        assertFalse(state.exemption("glslShadersMpvFilters").supported)
        assertEquals(3, state.exemptions.size)

        assertEquals(3, state.degradeDecisions.size)
        val subtitle = state.degradeDecision("subtitle_discovery_and_styling")
        assertNotNull(subtitle)
        assertTrue(subtitle!!.supported)
        assertNull(subtitle.action)
        val shadersDecision = state.degradeDecision("glsl_shaders_mpv_filters")!!
        assertFalse(shadersDecision.supported)
        assertEquals("disable", shadersDecision.action)
        assertEquals("glsl_shaders_mpv_filters", shadersDecision.exemption)
        val libraryDecision = state.degradeDecision("media_library")!!
        assertEquals("mobile.capability.unsupported", libraryDecision.reasonKey)
        assertEquals(2, state.unsupportedDecisions().size)
    }

    @Test
    fun canonicalParityTakesPrecedenceOverStaleLegacyP2Aliases() {
        val raw = """
            {
              "parityCapabilities": {"features": []},
              "p2Capabilities": {
                "themesLocale": true,
                "mediaSession": true,
                "keyboardPointerShortcuts": true
              }
            }
        """.trimIndent()
        val state = BridgeCodec.parseCapabilityState(raw)
        assertTrue(state.parityFeatures.isEmpty())
        assertFalse(state.p2Supports("themes_locale"))
        assertFalse(state.p2Supports("media_session"))
        assertFalse(state.p2Supports("keyboard_pointer_shortcuts"))

        val partialCanonical = BridgeCodec.parseCapabilityState(
            """
            {
              "parityCapabilities": {"features": ["themes"]},
              "p2Capabilities": {"themesLocale": true, "keyboardPointerShortcuts": true}
            }
            """.trimIndent()
        )
        assertEquals(listOf("themes"), partialCanonical.parityFeatures)
        // themes_locale requires both themes && locale; stale alias must not win.
        assertFalse(partialCanonical.p2Supports("themes_locale"))
        assertFalse(partialCanonical.p2Supports("keyboard_pointer_shortcuts"))
    }

    @Test
    fun degradeDecisionsCoerceFixedExemptionGroupsToUnsupportedWithFixedReason() {
        val raw = """
            {
              "degradeDecisions": [
                {
                  "shell": "android_kotlin",
                  "group": "glsl_shaders_mpv_filters",
                  "supported": true,
                  "action": null,
                  "reason": null,
                  "reasonKey": null,
                  "exemption": null
                },
                {
                  "shell": "android_kotlin",
                  "group": "ffmpeg_cli_dependent_features",
                  "supported": true,
                  "action": "hide",
                  "reason": "stale custom",
                  "reasonKey": "stale.reason",
                  "exemption": "ffmpegCliDependentFeatures"
                },
                {
                  "shell": "android_kotlin",
                  "group": "ytdlp_stream_resolution",
                  "supported": true,
                  "action": "explain",
                  "reason": "stale ytdlp",
                  "reasonKey": "mobile.exempt.ytdlp_stream_resolution",
                  "exemption": "ytdlp_stream_resolution"
                }
              ]
            }
        """.trimIndent()
        val state = BridgeCodec.parseCapabilityState(raw)
        assertEquals(3, state.degradeDecisions.size)
        val shaders = state.degradeDecision("glsl_shaders_mpv_filters")!!
        assertFalse(shaders.supported)
        assertEquals("disable", shaders.action)
        assertEquals(
            AndroidExemptions.defaultReason(AndroidExemptions.GLSL_SHADERS_MPV_FILTERS),
            shaders.reason,
        )
        assertEquals(
            "mobile.exempt.glsl_shaders_mpv_filters",
            shaders.reasonKey,
        )
        assertEquals(AndroidExemptions.GLSL_SHADERS_MPV_FILTERS, shaders.exemption)

        val ffmpeg = state.degradeDecision(AndroidExemptions.FFMPEG_CLI_DEPENDENT_FEATURES)!!
        assertFalse(ffmpeg.supported)
        assertEquals("disable", ffmpeg.action)
        assertEquals(AndroidExemptions.FFMPEG_CLI_DEPENDENT_FEATURES, ffmpeg.exemption)
        assertEquals(
            "owner-approved mobile exemption: external ffmpeg CLI is unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction)",
            ffmpeg.reason,
        )
        assertEquals(
            "mobile.exempt.ffmpeg_cli_dependent_features",
            ffmpeg.reasonKey,
        )

        val ytdlp = state.degradeDecision(AndroidExemptions.YTDLP_STREAM_RESOLUTION)!!
        assertFalse(ytdlp.supported)
        assertEquals("disable", ytdlp.action)
        assertEquals(
            "owner-approved mobile exemption: external yt-dlp CLI is unavailable in the mobile sandbox; direct HTTP/HTTPS/HLS playback must still work without yt-dlp",
            ytdlp.reason,
        )
        assertEquals(
            "owner-approved mobile exemption: external ffmpeg CLI is unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction)",
            AndroidExemptions.defaultReason(AndroidExemptions.FFMPEG_CLI_DEPENDENT_FEATURES),
        )
        assertEquals(
            "owner-approved mobile exemption: mpv/GLSL filter graph is not available on mobile backends (debanding, motion interpolation and libmpv filter graphs)",
            AndroidExemptions.defaultReason(AndroidExemptions.GLSL_SHADERS_MPV_FILTERS),
        )
        assertEquals(
            "owner-approved mobile exemption: external yt-dlp CLI is unavailable in the mobile sandbox; direct HTTP/HTTPS/HLS playback must still work without yt-dlp",
            AndroidExemptions.defaultReason(AndroidExemptions.YTDLP_STREAM_RESOLUTION),
        )
    }

    @Test
    fun legacyP2BooleansMapToCanonicalParityFeaturesWhenParityAbsent() {
        val raw = """
            {
              "p2Capabilities": {
                "themesLocale": true,
                "keyboardPointerShortcuts": true,
                "mediaLibrary": false
              },
              "exemptions": {}
            }
        """.trimIndent()
        val state = BridgeCodec.parseCapabilityState(raw)
        assertTrue(state.parityFeatures.contains("themes"))
        assertTrue(state.parityFeatures.contains("locale"))
        assertTrue(state.parityFeatures.contains("shortcuts"))
        assertFalse(state.parityFeatures.contains("library_scan"))
        assertTrue(state.p2Supports("themes_locale"))
        assertTrue(state.p2Supports("media_session").not())
        // Missing exemptions still provide the three fixed disabled entries.
        assertEquals(3, state.exemptions.size)
        assertTrue(AndroidExemptions.orderedIds.all { !state.exemption(it).supported })
    }

    @Test
    fun malformedAndSnapshotPayloadsAreSafeAndExplicit() {
        val fallback = BridgeCodec.parseCapabilityState("{not-json")
        assertEquals(CapabilityState(), fallback)
        assertTrue(fallback.features.isEmpty())
        assertTrue(fallback.parityFeatures.isEmpty())
        assertEquals(3, fallback.exemptions.size)

        val snapshotJson = """
            {
              "status": "idle",
              "capabilities": {
                "features": ["network_uri_source", "external_subtitles", "subtitle_style"],
                "volume_max": 100.0,
                "revision": 0
              },
              "parityCapabilities": {"features": ["subtitle_discovery", "subtitle_basic_styling"]},
              "exemptions": {
                "glslShadersMpvFilters": {"supported": true, "reasonKey": "mobile.exempt.glsl_shaders_mpv_filters"}
              },
              "degradeDecisions": [
                {"group": "glsl_shaders_mpv_filters", "supported": false, "action": "disable", "reasonKey": "mobile.exempt.glsl_shaders_mpv_filters", "exemption": "glsl_shaders_mpv_filters"}
              ]
            }
        """.trimIndent()
        val snapshot = BridgeCodec.parseSnapshot(snapshotJson)
        assertTrue(snapshot.capabilities.supports("external_subtitles"))
        assertEquals(listOf("subtitle_discovery", "subtitle_basic_styling"), snapshot.capabilities.parityFeatures)
        assertFalse(snapshot.capabilities.exemptions[AndroidExemptions.GLSL_SHADERS_MPV_FILTERS]?.supported ?: true)
        assertEquals(1, snapshot.capabilities.degradeDecisions.size)
        val state = snapshot.capabilities.toCapabilityState()
        assertEquals("glsl_shaders_mpv_filters", state.degradeDecisions[0].exemption)
        assertEquals(
            "mobile.exempt.glsl_shaders_mpv_filters",
            state.exemption(AndroidExemptions.GLSL_SHADERS_MPV_FILTERS).reasonKey,
        )
    }

    @Test
    fun exemptionCopyUsesPrismExplanationKeysInBothLocales() {
        val state = CapabilityState()
        val expected = mapOf(
            AndroidExemptions.GLSL_SHADERS_MPV_FILTERS to Triple(
                "ExemptShadersTitle",
                "ExemptShadersUnavailable",
                "ExemptShadersHint",
            ),
            AndroidExemptions.YTDLP_STREAM_RESOLUTION to Triple(
                "ExemptYtdlpTitle",
                "ExemptYtdlpUnavailable",
                "ExemptYtdlpHint",
            ),
            AndroidExemptions.FFMPEG_CLI_DEPENDENT_FEATURES to Triple(
                "ExemptFfmpegTitle",
                "ExemptFfmpegUnavailable",
                "ExemptFfmpegHint",
            ),
        )
        for ((id, keys) in expected) {
            val copy = state.exemptionCopy(id)
            assertEquals(keys.first, copy.titleKey)
            assertEquals(keys.second, copy.unavailableKey)
            assertEquals(keys.third, copy.hintKey)
            for (key in listOf(copy.titleKey, copy.unavailableKey, copy.hintKey)) {
                assertTrue(LuminaStrings.hasKey(key))
                assertTrue(LuminaStrings.text(key, LuminaLocale.EN).isNotBlank())
                assertTrue(LuminaStrings.text(key, LuminaLocale.ZH_CN).isNotBlank())
            }
            val exemption = state.exemption(id)
            assertFalse(exemption.supported)
            assertTrue(exemption.reason.isNotBlank())
            assertEquals(AndroidExemptions.defaultReasonKey(id), exemption.reasonKey)
            assertEquals(AndroidExemptions.defaultReason(id), exemption.reason)
        }
        for (key in listOf("ExemptActionUnavailable", "ExemptExplanationHint", "ExemptDisabledNote", "CapabilityBackendUnsupported", "CapabilitySettingsUnavailableHint")) {
            assertTrue("expected shared key $key", LuminaStrings.hasKey(key))
        }
    }
}

class CapabilityPayloadWA2Test {
    @Test
    fun wa2ProjectionMarksLibraryHistoryGroupsSupportedAndKeepsPartialGroupsDegraded() {
        val features = listOf(
            "subtitle_basic_styling",
            "library_scan",
            "library_resume",
            "history",
            "playlists",
            "favorites",
            "search",
            "themes",
        )
        val payload = """
            {
              "parityCapabilities": {"features": ${org.json.JSONArray(features)}},
              "p2Capabilities": {
                "mediaLibrary": true,
                "historyPlaylistsFavoritesSearch": true,
                "themesLocale": false,
                "backgroundAudioMiniPlayer": false,
                "mediaSession": false,
                "keyboardPointerShortcuts": false
              },
              "degradeDecisions": [
                {"shell":"android_kotlin","group":"subtitle_discovery_and_styling","supported":false,"action":"disable","reasonKey":"mobile.capability.unsupported"},
                {"shell":"android_kotlin","group":"media_library","supported":true},
                {"shell":"android_kotlin","group":"history_playlists_favorites_search","supported":true},
                {"shell":"android_kotlin","group":"themes_locale","supported":false,"action":"disable","reasonKey":"mobile.capability.unsupported"},
                {"shell":"android_kotlin","group":"media_session","supported":false,"action":"disable","reasonKey":"mobile.capability.unsupported"},
                {"shell":"android_kotlin","group":"glsl_shaders_mpv_filters","supported":true,"exemption":"glsl_shaders_mpv_filters"}
              ]
            }
        """.trimIndent()
        val state = BridgeCodec.parseCapabilityState(payload)
        assertEquals(features, state.parityFeatures)
        assertTrue(state.p2Supports("media_library"))
        assertTrue(state.p2Supports("history_playlists_favorites_search"))
        assertFalse(state.p2Supports("themes_locale"))
        assertFalse(state.p2Supports("background_audio_mini_player"))
        assertFalse(state.p2Supports("media_session"))
        assertFalse(state.p2Supports("keyboard_pointer_shortcuts"))
        assertTrue(state.degradeDecision("media_library")!!.supported)
        assertTrue(state.degradeDecision("history_playlists_favorites_search")!!.supported)
        assertFalse(state.degradeDecision("subtitle_discovery_and_styling")!!.supported)
        assertEquals("disable", state.degradeDecision("themes_locale")!!.action)
        assertEquals(
            listOf(
                "subtitle_discovery_and_styling",
                "themes_locale",
                "media_session",
                "glsl_shaders_mpv_filters",
            ),
            state.unsupportedDecisions().map { it.group },
        )
        // Fixed exemption cannot be claimed supported even in a W-A2 payload.
        assertFalse(state.exemption(AndroidExemptions.GLSL_SHADERS_MPV_FILTERS).supported)
        assertTrue(state.unsupportedDecisions().any {
            it.group == "glsl_shaders_mpv_filters" && it.exemption == AndroidExemptions.GLSL_SHADERS_MPV_FILTERS
        })
    }
}
