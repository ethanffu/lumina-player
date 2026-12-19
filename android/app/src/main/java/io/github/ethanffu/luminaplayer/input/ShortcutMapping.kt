package io.github.ethanffu.luminaplayer.input

import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import io.github.ethanffu.luminaplayer.i18n.PlatformStringKey

/**
 * Android hardware-key constants used by the pure shortcut mapping layer.
 *
 * Values mirror `android.view.KeyEvent.KEYCODE_*` so Compose key events
 * (`nativeKeyEvent.keyCode`) and plain-JVM unit tests share one mapping table
 * without touching Android framework classes at test runtime.
 */
object ShortcutKeyCodes {
    const val BACK = 4
    const val DPAD_UP = 19
    const val DPAD_DOWN = 20
    const val DPAD_LEFT = 21
    const val DPAD_RIGHT = 22
    const val DPAD_CENTER = 23
    const val VOLUME_UP = 24
    const val VOLUME_DOWN = 25
    const val F = 34
    const val J = 38
    const val K = 39
    const val L = 40
    const val M = 41
    const val Q = 45
    const val S = 47
    const val E = 33
    const val TAB = 61
    const val SPACE = 62
    const val MINUS = 69
    const val EQUALS = 70
    const val ESCAPE = 111
    const val MEDIA_PLAY_PAUSE = 85
    const val MEDIA_NEXT = 87
    const val MEDIA_PREVIOUS = 88
    const val MEDIA_REWIND = 89
    const val MEDIA_FAST_FORWARD = 90
    const val MEDIA_PLAY = 126
    const val MEDIA_PAUSE = 127
}

/** External keyboard/pointer/focus actions available on the Android player shell. */
enum class ShortcutAction(val labelKey: String) {
    TOGGLE_PLAYBACK("ActionPlayPause"),
    SEEK_BACKWARD("ActionSeekBackward"),
    SEEK_FORWARD("ActionSeekForward"),
    VOLUME_UP("ActionVolumeUp"),
    VOLUME_DOWN("ActionVolumeDown"),
    TOGGLE_MUTE("ActionMute"),
    TOGGLE_FULLSCREEN("ActionFullscreen"),
    TOGGLE_QUEUE("Queue"),
    TOGGLE_SETTINGS("CtxSettings"),
    CYCLE_SCREENS("TabShortcuts"),
    NEXT_TRACK("Next"),
    PREVIOUS_TRACK("Previous"),
    BACK_OR_EXIT_FULLSCREEN("ActionExitFullscreen"),
}

data class ShortcutCommand(
    val action: ShortcutAction,
    val consume: Boolean = true,
    val seekDeltaSeconds: Double = 0.0,
    val volumeDeltaPercent: Double = 0.0,
)

/**
 * Pure key-to-action mapping layer.
 *
 * Ctrl/Alt/Meta chords are left to the platform (returns null) so external
 * keyboard system shortcuts are not stolen; Shift is tolerated for letters and
 * arrow navigation. Key repeats still map to the action (media keys/seek often
 * repeat intentionally).
 */
object ShortcutMapping {
    const val SEEK_STEP_SECONDS = 5.0
    const val VOLUME_STEP_PERCENT = 5.0

    fun map(
        keyCode: Int,
        ctrl: Boolean = false,
        alt: Boolean = false,
        meta: Boolean = false,
    ): ShortcutCommand? {
        if (ctrl || alt || meta) return null
        return when (keyCode) {
            // D-pad directions/center and Tab are intentionally NOT mapped:
            // they remain Compose focus-navigation/activation keys for child
            // controls and modals. Shortcuts only act when the root player
            // surface itself is the active focus target.
            ShortcutKeyCodes.SPACE,
            ShortcutKeyCodes.MEDIA_PLAY_PAUSE,
            ShortcutKeyCodes.MEDIA_PLAY,
            ShortcutKeyCodes.MEDIA_PAUSE,
            -> ShortcutCommand(ShortcutAction.TOGGLE_PLAYBACK)

            ShortcutKeyCodes.J,
            ShortcutKeyCodes.MEDIA_REWIND,
            -> ShortcutCommand(
                ShortcutAction.SEEK_BACKWARD,
                seekDeltaSeconds = -SEEK_STEP_SECONDS,
            )

            ShortcutKeyCodes.L,
            ShortcutKeyCodes.MEDIA_FAST_FORWARD,
            -> ShortcutCommand(
                ShortcutAction.SEEK_FORWARD,
                seekDeltaSeconds = SEEK_STEP_SECONDS,
            )

            ShortcutKeyCodes.VOLUME_UP,
            ShortcutKeyCodes.EQUALS,
            -> ShortcutCommand(
                ShortcutAction.VOLUME_UP,
                volumeDeltaPercent = VOLUME_STEP_PERCENT,
            )

            ShortcutKeyCodes.VOLUME_DOWN,
            ShortcutKeyCodes.MINUS,
            -> ShortcutCommand(
                ShortcutAction.VOLUME_DOWN,
                volumeDeltaPercent = -VOLUME_STEP_PERCENT,
            )

            ShortcutKeyCodes.M -> ShortcutCommand(ShortcutAction.TOGGLE_MUTE)
            ShortcutKeyCodes.F -> ShortcutCommand(ShortcutAction.TOGGLE_FULLSCREEN)
            ShortcutKeyCodes.Q -> ShortcutCommand(ShortcutAction.TOGGLE_QUEUE)
            ShortcutKeyCodes.S -> ShortcutCommand(ShortcutAction.TOGGLE_SETTINGS)
            ShortcutKeyCodes.E -> ShortcutCommand(ShortcutAction.CYCLE_SCREENS)
            ShortcutKeyCodes.MEDIA_NEXT -> ShortcutCommand(ShortcutAction.NEXT_TRACK)
            ShortcutKeyCodes.MEDIA_PREVIOUS -> ShortcutCommand(ShortcutAction.PREVIOUS_TRACK)
            ShortcutKeyCodes.ESCAPE,
            ShortcutKeyCodes.BACK,
            -> ShortcutCommand(ShortcutAction.BACK_OR_EXIT_FULLSCREEN)

            else -> null
        }
    }

    data class HelpEntry(val action: ShortcutAction, val keys: List<Int>)

    /** Actual mapped keys per action for the in-app shortcut reference card. */
    fun helpEntries(): List<HelpEntry> = listOf(
        HelpEntry(
            ShortcutAction.TOGGLE_PLAYBACK,
            listOf(
                ShortcutKeyCodes.SPACE,
                ShortcutKeyCodes.MEDIA_PLAY_PAUSE,
                ShortcutKeyCodes.MEDIA_PLAY,
                ShortcutKeyCodes.MEDIA_PAUSE,
            ),
        ),
        HelpEntry(ShortcutAction.SEEK_BACKWARD, listOf(ShortcutKeyCodes.J, ShortcutKeyCodes.MEDIA_REWIND)),
        HelpEntry(ShortcutAction.SEEK_FORWARD, listOf(ShortcutKeyCodes.L, ShortcutKeyCodes.MEDIA_FAST_FORWARD)),
        HelpEntry(ShortcutAction.VOLUME_UP, listOf(ShortcutKeyCodes.VOLUME_UP, ShortcutKeyCodes.EQUALS)),
        HelpEntry(ShortcutAction.VOLUME_DOWN, listOf(ShortcutKeyCodes.VOLUME_DOWN, ShortcutKeyCodes.MINUS)),
        HelpEntry(ShortcutAction.TOGGLE_MUTE, listOf(ShortcutKeyCodes.M)),
        HelpEntry(ShortcutAction.TOGGLE_FULLSCREEN, listOf(ShortcutKeyCodes.F)),
        HelpEntry(ShortcutAction.TOGGLE_QUEUE, listOf(ShortcutKeyCodes.Q)),
        HelpEntry(ShortcutAction.TOGGLE_SETTINGS, listOf(ShortcutKeyCodes.S)),
        HelpEntry(ShortcutAction.CYCLE_SCREENS, listOf(ShortcutKeyCodes.E)),
        HelpEntry(ShortcutAction.NEXT_TRACK, listOf(ShortcutKeyCodes.MEDIA_NEXT)),
        HelpEntry(ShortcutAction.PREVIOUS_TRACK, listOf(ShortcutKeyCodes.MEDIA_PREVIOUS)),
        HelpEntry(ShortcutAction.BACK_OR_EXIT_FULLSCREEN, listOf(ShortcutKeyCodes.ESCAPE, ShortcutKeyCodes.BACK)),
    )

    fun keyLabel(keyCode: Int): String = keyLabel(keyCode, LuminaLocale.EN)

    /** Localized key label for the shortcut reference card (en / zh-CN). */
    fun keyLabel(keyCode: Int, locale: LuminaLocale): String = when (keyCode) {
        ShortcutKeyCodes.SPACE -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_SPACE, locale)
        ShortcutKeyCodes.ESCAPE -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_ESCAPE, locale)
        ShortcutKeyCodes.BACK -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_BACK, locale)
        ShortcutKeyCodes.EQUALS -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_EQUALS, locale)
        ShortcutKeyCodes.MINUS -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_MINUS, locale)
        ShortcutKeyCodes.VOLUME_UP -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_VOLUME_UP, locale)
        ShortcutKeyCodes.VOLUME_DOWN -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_VOLUME_DOWN, locale)
        ShortcutKeyCodes.MEDIA_PLAY_PAUSE ->
            LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_MEDIA_PLAY_PAUSE, locale)

        ShortcutKeyCodes.MEDIA_PLAY -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_MEDIA_PLAY, locale)
        ShortcutKeyCodes.MEDIA_PAUSE -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_MEDIA_PAUSE, locale)
        ShortcutKeyCodes.MEDIA_REWIND -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_MEDIA_REWIND, locale)
        ShortcutKeyCodes.MEDIA_FAST_FORWARD ->
            LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_MEDIA_FAST_FORWARD, locale)

        ShortcutKeyCodes.MEDIA_NEXT -> LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_MEDIA_NEXT, locale)
        ShortcutKeyCodes.MEDIA_PREVIOUS ->
            LuminaStrings.platform(PlatformStringKey.SHORTCUT_KEY_MEDIA_PREVIOUS, locale)

        in 29..54 -> ('A' + (keyCode - 29)).toString()
        else -> LuminaStrings.platformFormat(
            PlatformStringKey.SHORTCUT_KEY_FALLBACK,
            locale,
            keyCode.toString(),
        )
    }
}

/** Top-level in-app screens navigable with shortcuts and focus actions. */
enum class AppScreen(val labelKey: String) {
    PLAYER("Play"),
    LIBRARY("Library"),
    HISTORY("History"),
    PLAYLISTS("Saved"),
    FAVORITES("Favorites"),
    SEARCH("Search"),
    QUEUE("Queue"),
    SETTINGS("CtxSettings");

    fun next(): AppScreen {
        val order = entries
        return order[(order.indexOf(this) + 1) % order.size]
    }
}

/** Testable focus/navigation state for shortcut dispatch. */
data class ShortcutUiState(
    val screen: AppScreen = AppScreen.PLAYER,
    val fullscreen: Boolean = false,
    val hasFocus: Boolean = true,
)

data class ShortcutDispatchResult(
    val handled: Boolean,
    val state: ShortcutUiState,
    val action: ShortcutAction? = null,
    val seekDeltaSeconds: Double = 0.0,
    val volumeDeltaPercent: Double = 0.0,
)

/**
 * Pure dispatcher combining mapping and focus/back semantics.
 *
 * - Key events only handle when the root focusable has focus.
 * - Esc/Back exits fullscreen first, otherwise returns a non-player screen to
 *   the player, and is left unhandled on the player root so the system back
 *   behavior still works.
 */
object ShortcutDispatcher {
    fun dispatch(
        state: ShortcutUiState,
        keyCode: Int,
        ctrl: Boolean = false,
        alt: Boolean = false,
        meta: Boolean = false,
    ): ShortcutDispatchResult {
        if (!state.hasFocus) {
            return ShortcutDispatchResult(handled = false, state = state)
        }
        val command = ShortcutMapping.map(keyCode, ctrl, alt, meta)
            ?: return ShortcutDispatchResult(handled = false, state = state)
        if (command.action == ShortcutAction.BACK_OR_EXIT_FULLSCREEN) {
            return when {
                state.fullscreen -> ShortcutDispatchResult(
                    handled = true,
                    state = state.copy(fullscreen = false, screen = AppScreen.PLAYER),
                    action = command.action,
                )

                state.screen != AppScreen.PLAYER -> ShortcutDispatchResult(
                    handled = true,
                    state = state.copy(screen = AppScreen.PLAYER),
                    action = command.action,
                )

                else -> ShortcutDispatchResult(handled = false, state = state)
            }
        }
        val nextState = when (command.action) {
            ShortcutAction.TOGGLE_FULLSCREEN -> state.copy(fullscreen = !state.fullscreen)
            ShortcutAction.TOGGLE_QUEUE -> state.copy(
                screen = if (state.screen == AppScreen.QUEUE) AppScreen.PLAYER else AppScreen.QUEUE,
            )

            ShortcutAction.TOGGLE_SETTINGS -> state.copy(
                screen = if (state.screen == AppScreen.SETTINGS) AppScreen.PLAYER else AppScreen.SETTINGS,
            )

            ShortcutAction.CYCLE_SCREENS -> state.copy(screen = state.screen.next())
            else -> state
        }
        return ShortcutDispatchResult(
            handled = command.consume,
            state = nextState,
            action = command.action,
            seekDeltaSeconds = command.seekDeltaSeconds,
            volumeDeltaPercent = command.volumeDeltaPercent,
        )
    }
}
