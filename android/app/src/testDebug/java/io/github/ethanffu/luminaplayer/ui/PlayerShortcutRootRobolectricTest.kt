package io.github.ethanffu.luminaplayer.ui

import android.view.KeyEvent as AndroidKeyEvent
import androidx.compose.foundation.focusable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.onKeyEvent
import androidx.compose.ui.test.ExperimentalTestApi
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.onRoot
import androidx.compose.ui.test.performKeyInput
import androidx.compose.ui.test.pressKey
import androidx.compose.ui.unit.dp
import io.github.ethanffu.luminaplayer.input.AppScreen
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@OptIn(ExperimentalTestApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PlayerShortcutRootRobolectricTest {
    @get:Rule
    val composeRule = createComposeRule()

    @Test
    fun focusedChildButtonKeepsSpaceAndFocusKeysWhileRootDispatchesShortcuts() {
        var rootShortcuts = 0
        var childSpaceEvents = 0
        val childFocus = FocusRequester()
        composeRule.setContent {
            PlayerShortcutRoot(
                screen = AppScreen.PLAYER,
                fullscreen = false,
                dialogOpen = false,
                onShortcutAction = { _, _, _ -> rootShortcuts += 1 },
            ) {
                Box(modifier = Modifier.fillMaxSize()) {
                    Box(
                        modifier = Modifier
                            .size(64.dp)
                            .focusRequester(childFocus)
                            .onKeyEvent { event ->
                                if (
                                    event.nativeKeyEvent.action == AndroidKeyEvent.ACTION_DOWN &&
                                    event.nativeKeyEvent.keyCode == AndroidKeyEvent.KEYCODE_SPACE
                                ) {
                                    childSpaceEvents += 1
                                    true
                                } else {
                                    false
                                }
                            }
                            .focusable()
                    ) {
                        Text("Child target")
                    }
                }
            }
        }
        composeRule.waitForIdle()

        // Root player surface receives focus on launch and dispatches its shortcut.
        composeRule.onRoot().performKeyInput { pressKey(Key.Spacebar) }
        composeRule.waitForIdle()
        assertEquals(1, rootShortcuts)
        assertEquals(0, childSpaceEvents)

        // Focus a child control: Space must reach the child and not trigger root shortcut.
        composeRule.runOnUiThread { childFocus.requestFocus() }
        composeRule.waitForIdle()
        composeRule.onNodeWithText("Child target").performKeyInput { pressKey(Key.Spacebar) }
        composeRule.waitForIdle()
        assertEquals(1, rootShortcuts)
        assertEquals(1, childSpaceEvents)

        // D-pad center and Tab remain focus-navigation/activation keys and never
        // trigger root shortcut callbacks.
        composeRule.onNodeWithText("Child target").performKeyInput {
            pressKey(Key.DirectionCenter)
            pressKey(Key.Tab)
        }
        composeRule.waitForIdle()
        assertEquals(1, rootShortcuts)
    }

    @Test
    fun openDialogBlocksRootShortcutDispatch() {
        var rootShortcuts = 0
        composeRule.setContent {
            PlayerShortcutRoot(
                screen = AppScreen.PLAYER,
                fullscreen = false,
                dialogOpen = true,
                onShortcutAction = { _, _, _ -> rootShortcuts += 1 },
            ) {
                Box(modifier = Modifier.fillMaxSize())
            }
        }
        composeRule.waitForIdle()
        composeRule.onRoot().performKeyInput { pressKey(Key.Spacebar) }
        composeRule.waitForIdle()
        assertEquals(0, rootShortcuts)
    }
}
