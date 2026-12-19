package io.github.ethanffu.luminaplayer.input

import android.view.KeyEvent
import io.github.ethanffu.luminaplayer.input.ShortcutAction as Action
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class ShortcutKeyEventRobolectricTest {
    @Test
    fun keyCodeConstantsMatchAndroidKeyEventValues() {
        assertEquals(KeyEvent.KEYCODE_BACK, ShortcutKeyCodes.BACK)
        assertEquals(KeyEvent.KEYCODE_DPAD_LEFT, ShortcutKeyCodes.DPAD_LEFT)
        assertEquals(KeyEvent.KEYCODE_DPAD_RIGHT, ShortcutKeyCodes.DPAD_RIGHT)
        assertEquals(KeyEvent.KEYCODE_DPAD_CENTER, ShortcutKeyCodes.DPAD_CENTER)
        assertEquals(KeyEvent.KEYCODE_VOLUME_UP, ShortcutKeyCodes.VOLUME_UP)
        assertEquals(KeyEvent.KEYCODE_VOLUME_DOWN, ShortcutKeyCodes.VOLUME_DOWN)
        assertEquals(KeyEvent.KEYCODE_F, ShortcutKeyCodes.F)
        assertEquals(KeyEvent.KEYCODE_J, ShortcutKeyCodes.J)
        assertEquals(KeyEvent.KEYCODE_L, ShortcutKeyCodes.L)
        assertEquals(KeyEvent.KEYCODE_M, ShortcutKeyCodes.M)
        assertEquals(KeyEvent.KEYCODE_Q, ShortcutKeyCodes.Q)
        assertEquals(KeyEvent.KEYCODE_E, ShortcutKeyCodes.E)
        assertEquals(KeyEvent.KEYCODE_S, ShortcutKeyCodes.S)
        assertEquals(KeyEvent.KEYCODE_TAB, ShortcutKeyCodes.TAB)
        assertEquals(KeyEvent.KEYCODE_SPACE, ShortcutKeyCodes.SPACE)
        assertEquals(KeyEvent.KEYCODE_MINUS, ShortcutKeyCodes.MINUS)
        assertEquals(KeyEvent.KEYCODE_EQUALS, ShortcutKeyCodes.EQUALS)
        assertEquals(KeyEvent.KEYCODE_ESCAPE, ShortcutKeyCodes.ESCAPE)
        assertEquals(KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE, ShortcutKeyCodes.MEDIA_PLAY_PAUSE)
        assertEquals(KeyEvent.KEYCODE_MEDIA_NEXT, ShortcutKeyCodes.MEDIA_NEXT)
        assertEquals(KeyEvent.KEYCODE_MEDIA_PREVIOUS, ShortcutKeyCodes.MEDIA_PREVIOUS)
        assertEquals(KeyEvent.KEYCODE_MEDIA_REWIND, ShortcutKeyCodes.MEDIA_REWIND)
        assertEquals(KeyEvent.KEYCODE_MEDIA_FAST_FORWARD, ShortcutKeyCodes.MEDIA_FAST_FORWARD)
        assertEquals(KeyEvent.KEYCODE_MEDIA_PLAY, ShortcutKeyCodes.MEDIA_PLAY)
        assertEquals(KeyEvent.KEYCODE_MEDIA_PAUSE, ShortcutKeyCodes.MEDIA_PAUSE)
    }

    @Test
    fun dpadAndTabStayMappedToComposeFocusNavigation() {
        for (code in listOf(
            KeyEvent.KEYCODE_DPAD_CENTER,
            KeyEvent.KEYCODE_DPAD_LEFT,
            KeyEvent.KEYCODE_DPAD_RIGHT,
            KeyEvent.KEYCODE_TAB,
        )) {
            assertEquals(null, ShortcutMapping.map(code))
        }
    }

    @Test
    fun androidKeyEventsDispatchThroughFocusAwareDispatcher() {
        val space = KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_SPACE)
        val result = ShortcutDispatcher.dispatch(
            ShortcutUiState(hasFocus = true),
            space.keyCode,
            ctrl = space.isCtrlPressed,
            alt = space.isAltPressed,
            meta = space.isMetaPressed,
        )
        assertEquals(true, result.handled)
        assertEquals(Action.TOGGLE_PLAYBACK, result.action)

        val back = KeyEvent(KeyEvent.ACTION_DOWN, KeyEvent.KEYCODE_BACK)
        val fullscreenBack = ShortcutDispatcher.dispatch(
            ShortcutUiState(fullscreen = true, screen = AppScreen.QUEUE, hasFocus = true),
            back.keyCode,
            ctrl = back.isCtrlPressed,
            alt = back.isAltPressed,
            meta = back.isMetaPressed,
        )
        assertEquals(true, fullscreenBack.handled)
        assertEquals(false, fullscreenBack.state.fullscreen)
        assertEquals(AppScreen.PLAYER, fullscreenBack.state.screen)
        assertEquals(Action.BACK_OR_EXIT_FULLSCREEN, fullscreenBack.action)

        val ctrlEvent = KeyEvent(
            0L,
            0L,
            KeyEvent.ACTION_DOWN,
            KeyEvent.KEYCODE_SPACE,
            0,
            KeyEvent.META_CTRL_ON,
        )
        assertEquals(ShortcutMapping.map(ctrlEvent.keyCode, ctrlEvent.isCtrlPressed), null)
        assertEquals(ShortcutMapping.map(KeyEvent.KEYCODE_SPACE, ctrl = true), null)
    }
}
