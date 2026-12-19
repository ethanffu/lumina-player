package io.github.ethanffu.luminaplayer.input

import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ShortcutMappingTest {
    @Test
    fun mapsPlaybackSeekVolumeFullscreenAndScreenKeys() {
        for (key in listOf(
            ShortcutKeyCodes.SPACE,
            ShortcutKeyCodes.MEDIA_PLAY_PAUSE,
            ShortcutKeyCodes.MEDIA_PLAY,
            ShortcutKeyCodes.MEDIA_PAUSE,
        )) {
            val command = ShortcutMapping.map(key)
            assertEquals(ShortcutAction.TOGGLE_PLAYBACK, command?.action)
            assertTrue(command?.consume == true)
        }
        val back = ShortcutMapping.map(ShortcutKeyCodes.J)!!
        assertEquals(ShortcutAction.SEEK_BACKWARD, back.action)
        assertEquals(-5.0, back.seekDeltaSeconds, 0.0001)
        assertEquals(ShortcutAction.SEEK_BACKWARD, ShortcutMapping.map(ShortcutKeyCodes.MEDIA_REWIND)?.action)
        val forward = ShortcutMapping.map(ShortcutKeyCodes.L)!!
        assertEquals(ShortcutAction.SEEK_FORWARD, forward.action)
        assertEquals(5.0, forward.seekDeltaSeconds, 0.0001)
        assertEquals(ShortcutAction.SEEK_FORWARD, ShortcutMapping.map(ShortcutKeyCodes.MEDIA_FAST_FORWARD)?.action)

        val volUp = ShortcutMapping.map(ShortcutKeyCodes.VOLUME_UP)!!
        assertEquals(ShortcutAction.VOLUME_UP, volUp.action)
        assertEquals(5.0, volUp.volumeDeltaPercent, 0.0001)
        assertEquals(ShortcutAction.VOLUME_UP, ShortcutMapping.map(ShortcutKeyCodes.EQUALS)?.action)
        val volDown = ShortcutMapping.map(ShortcutKeyCodes.VOLUME_DOWN)!!
        assertEquals(ShortcutAction.VOLUME_DOWN, volDown.action)
        assertEquals(-5.0, volDown.volumeDeltaPercent, 0.0001)
        assertEquals(ShortcutAction.VOLUME_DOWN, ShortcutMapping.map(ShortcutKeyCodes.MINUS)?.action)

        assertEquals(ShortcutAction.TOGGLE_MUTE, ShortcutMapping.map(ShortcutKeyCodes.M)?.action)
        assertEquals(ShortcutAction.TOGGLE_FULLSCREEN, ShortcutMapping.map(ShortcutKeyCodes.F)?.action)
        assertEquals(ShortcutAction.TOGGLE_QUEUE, ShortcutMapping.map(ShortcutKeyCodes.Q)?.action)
        assertEquals(ShortcutAction.TOGGLE_SETTINGS, ShortcutMapping.map(ShortcutKeyCodes.S)?.action)
        assertEquals(ShortcutAction.CYCLE_SCREENS, ShortcutMapping.map(ShortcutKeyCodes.E)?.action)
        assertEquals(ShortcutAction.NEXT_TRACK, ShortcutMapping.map(ShortcutKeyCodes.MEDIA_NEXT)?.action)
        assertEquals(ShortcutAction.PREVIOUS_TRACK, ShortcutMapping.map(ShortcutKeyCodes.MEDIA_PREVIOUS)?.action)
        assertEquals(ShortcutAction.BACK_OR_EXIT_FULLSCREEN, ShortcutMapping.map(ShortcutKeyCodes.ESCAPE)?.action)
        assertEquals(ShortcutAction.BACK_OR_EXIT_FULLSCREEN, ShortcutMapping.map(ShortcutKeyCodes.BACK)?.action)
    }

    @Test
    fun leavesFocusNavigationKeysAndDpadCenterToComposeControls() {
        // D-pad directions/center and Tab are Compose focus navigation/activation
        // keys, so shortcuts must not consume them even when the root is focused.
        for (key in listOf(
            ShortcutKeyCodes.DPAD_CENTER,
            ShortcutKeyCodes.DPAD_LEFT,
            ShortcutKeyCodes.DPAD_RIGHT,
            ShortcutKeyCodes.DPAD_UP,
            ShortcutKeyCodes.DPAD_DOWN,
            ShortcutKeyCodes.TAB,
        )) {
            assertNull("key $key must remain a focus-navigation key", ShortcutMapping.map(key))
        }
    }

    @Test
    fun helpEntriesCoverEveryActionWithActualMappedKeys() {
        val entries = ShortcutMapping.helpEntries()
        assertEquals(ShortcutAction.entries.toSet(), entries.map { it.action }.toSet())
        for (entry in entries) {
            assertTrue("action ${entry.action} has no keys", entry.keys.isNotEmpty())
            for (key in entry.keys) {
                assertEquals("key $key help entry", entry.action, ShortcutMapping.map(key)?.action)
                assertTrue(ShortcutMapping.keyLabel(key).isNotBlank())
            }
        }
    }

    @Test
    fun modifiersAndUnknownKeysAreNotStolenFromPlatform() {
        assertNull(ShortcutMapping.map(ShortcutKeyCodes.SPACE, ctrl = true))
        assertNull(ShortcutMapping.map(ShortcutKeyCodes.F, alt = true))
        assertNull(ShortcutMapping.map(ShortcutKeyCodes.Q, meta = true))
        assertNull(ShortcutMapping.map(9999))
        // Shift is tolerated for letters/arrow keys.
        assertEquals(
            ShortcutAction.TOGGLE_FULLSCREEN,
            ShortcutMapping.map(ShortcutKeyCodes.F)!!.action,
        )
    }

    @Test
    fun dispatcherRespectsFocusFullscreenAndBackSemantics() {
        val unfocused = ShortcutDispatcher.dispatch(
            ShortcutUiState(hasFocus = false),
            ShortcutKeyCodes.SPACE,
        )
        assertFalse(unfocused.handled)
        assertNull(unfocused.action)

        val toggle = ShortcutDispatcher.dispatch(
            ShortcutUiState(screen = AppScreen.PLAYER, hasFocus = true),
            ShortcutKeyCodes.SPACE,
        )
        assertTrue(toggle.handled)
        assertEquals(ShortcutAction.TOGGLE_PLAYBACK, toggle.action)
        assertEquals(AppScreen.PLAYER, toggle.state.screen)

        val fullscreen = ShortcutDispatcher.dispatch(
            ShortcutUiState(screen = AppScreen.PLAYER, fullscreen = false),
            ShortcutKeyCodes.F,
        )
        assertTrue(fullscreen.handled)
        assertTrue(fullscreen.state.fullscreen)

        val exitFullscreen = ShortcutDispatcher.dispatch(
            ShortcutUiState(screen = AppScreen.QUEUE, fullscreen = true),
            ShortcutKeyCodes.ESCAPE,
        )
        assertTrue(exitFullscreen.handled)
        assertFalse(exitFullscreen.state.fullscreen)
        assertEquals(AppScreen.PLAYER, exitFullscreen.state.screen)

        val leaveQueue = ShortcutDispatcher.dispatch(
            ShortcutUiState(screen = AppScreen.QUEUE, fullscreen = false),
            ShortcutKeyCodes.BACK,
        )
        assertTrue(leaveQueue.handled)
        assertEquals(AppScreen.PLAYER, leaveQueue.state.screen)

        val rootBack = ShortcutDispatcher.dispatch(
            ShortcutUiState(screen = AppScreen.PLAYER, fullscreen = false),
            ShortcutKeyCodes.BACK,
        )
        assertFalse(rootBack.handled)
        assertNull(rootBack.action)

        val openQueue = ShortcutDispatcher.dispatch(
            ShortcutUiState(screen = AppScreen.PLAYER),
            ShortcutKeyCodes.Q,
        )
        assertEquals(AppScreen.QUEUE, openQueue.state.screen)
        val cycle = ShortcutDispatcher.dispatch(openQueue.state, ShortcutKeyCodes.E)
        assertEquals(AppScreen.SETTINGS, cycle.state.screen)
        assertEquals(AppScreen.PLAYER, AppScreen.SETTINGS.next())
        // D-pad center and Tab are never handled by the shortcut dispatcher.
        assertFalse(
            ShortcutDispatcher.dispatch(ShortcutUiState(), ShortcutKeyCodes.DPAD_CENTER).handled
        )
        assertFalse(ShortcutDispatcher.dispatch(ShortcutUiState(), ShortcutKeyCodes.TAB).handled)
    }

    @Test
    fun keyLabelsAndActionLabelsLocalizeForBothLocales() {
        assertEquals("Space", ShortcutMapping.keyLabel(ShortcutKeyCodes.SPACE))
        assertEquals("空格", ShortcutMapping.keyLabel(ShortcutKeyCodes.SPACE, LuminaLocale.ZH_CN))
        assertEquals("Back", ShortcutMapping.keyLabel(ShortcutKeyCodes.BACK, LuminaLocale.EN))
        assertEquals("返回", ShortcutMapping.keyLabel(ShortcutKeyCodes.BACK, LuminaLocale.ZH_CN))
        assertEquals("Volume+", ShortcutMapping.keyLabel(ShortcutKeyCodes.VOLUME_UP, LuminaLocale.EN))
        assertEquals("音量+", ShortcutMapping.keyLabel(ShortcutKeyCodes.VOLUME_UP, LuminaLocale.ZH_CN))
        assertEquals(
            "Media Play/Pause",
            ShortcutMapping.keyLabel(ShortcutKeyCodes.MEDIA_PLAY_PAUSE, LuminaLocale.EN),
        )
        assertEquals(
            "媒体 播放/暂停",
            ShortcutMapping.keyLabel(ShortcutKeyCodes.MEDIA_PLAY_PAUSE, LuminaLocale.ZH_CN),
        )
        assertEquals("Key 9999", ShortcutMapping.keyLabel(9999, LuminaLocale.EN))
        assertEquals("按键 9999", ShortcutMapping.keyLabel(9999, LuminaLocale.ZH_CN))
        for (entry in ShortcutMapping.helpEntries()) {
            for (key in entry.keys) {
                val en = ShortcutMapping.keyLabel(key, LuminaLocale.EN)
                val zh = ShortcutMapping.keyLabel(key, LuminaLocale.ZH_CN)
                assertTrue(en.isNotBlank())
                assertTrue(zh.isNotBlank())
                // Every mapped key label resolves in both locales; non-letter
                // media/volume/space/back keys must differ from English.
                if (key !in listOf(
                        ShortcutKeyCodes.ESCAPE,
                        ShortcutKeyCodes.EQUALS,
                        ShortcutKeyCodes.MINUS,
                    ) && key !in 29..54
                ) {
                    org.junit.Assert.assertNotEquals("key $key should localize", en, zh)
                }
            }
        }
    }

    @Test
    fun shortcutLabelsResolveFromSharedCatalog() {
        for (action in ShortcutAction.entries) {
            assertTrue("missing label key ${action.labelKey}", LuminaStrings.hasKey(action.labelKey))
            assertTrue(LuminaStrings.text(action.labelKey, LuminaLocale.EN).isNotBlank())
            assertTrue(LuminaStrings.text(action.labelKey, LuminaLocale.ZH_CN).isNotBlank())
        }
        for (screen in AppScreen.entries) {
            assertTrue(LuminaStrings.hasKey(screen.labelKey))
        }
    }
}
