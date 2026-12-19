package io.github.ethanffu.luminaplayer.bridge

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import io.github.ethanffu.luminaplayer.i18n.LanguagePreference
import io.github.ethanffu.luminaplayer.subtitle.SubtitleStyle
import io.github.ethanffu.luminaplayer.theme.AccentPalette
import io.github.ethanffu.luminaplayer.theme.ThemeMode
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PlayerPreferencesRobolectricTest {
    private fun context(): Context = ApplicationProvider.getApplicationContext()

    @Test
    fun existingPlaybackPreferencesStillRoundTripAndDefault() {
        val prefs = PlayerPreferences(context())
        assertFalse(prefs.hasVolume())
        assertFalse(prefs.hasSpeed())
        assertEquals(88.0, prefs.volume(88.0), 0.0001)
        assertEquals(1.25, prefs.speed(1.25), 0.0001)
        assertNull(prefs.lastSourceUri())

        prefs.saveVolume(64.0)
        prefs.saveSpeed(1.5)
        prefs.saveLastSourceUri("content://docs/clip.mp4")

        val reloaded = PlayerPreferences(context())
        assertTrue(reloaded.hasVolume())
        assertTrue(reloaded.hasSpeed())
        assertEquals(64.0, reloaded.volume(100.0), 0.0001)
        assertEquals(1.5, reloaded.speed(1.0), 0.0001)
        assertEquals("content://docs/clip.mp4", reloaded.lastSourceUri())
    }

    @Test
    fun themeAccentLocaleAndSubtitleStylePersistAcrossInstances() {
        val prefs = PlayerPreferences(context())
        assertEquals(ThemeMode.SYSTEM, prefs.themeMode())
        assertEquals(AccentPalette.SKY, prefs.accentPalette())
        assertEquals(LanguagePreference.SYSTEM, prefs.languagePreference())
        assertEquals(SubtitleStyle(), prefs.subtitleStyle())

        prefs.saveThemeMode(ThemeMode.LIGHT)
        prefs.saveAccentPalette(AccentPalette.CORAL)
        prefs.saveLanguagePreference(LanguagePreference.ZH_CN)
        val style = SubtitleStyle(
            fontScalePercent = 175.0,
            verticalMarginPercent = 10.0,
            textColorRgb = 0x00FFFF,
            outlineEnabled = true,
            outlineColorRgb = 0x112233,
            backgroundOpacityPercent = 75.0,
            bold = true,
        )
        prefs.saveSubtitleStyle(style)

        val reloaded = PlayerPreferences(context())
        assertEquals(ThemeMode.LIGHT, reloaded.themeMode())
        assertEquals(AccentPalette.CORAL, reloaded.accentPalette())
        assertEquals(LanguagePreference.ZH_CN, reloaded.languagePreference())
        assertEquals(style, reloaded.subtitleStyle())
    }

    @Test
    fun corruptStoredStyleFallsBackToDefault() {
        val context = context()
        context.getSharedPreferences("lumina_player_prefs", Context.MODE_PRIVATE)
            .edit()
            .putString("subtitle_style", "{broken-json")
            .putString("theme_mode", "not-a-mode")
            .putString("accent_palette", "not-an-accent")
            .putString("language", "not-a-language")
            .commit()
        val prefs = PlayerPreferences(context)
        assertEquals(SubtitleStyle(), prefs.subtitleStyle())
        assertEquals(ThemeMode.SYSTEM, prefs.themeMode())
        assertEquals(AccentPalette.SKY, prefs.accentPalette())
        assertEquals(LanguagePreference.SYSTEM, prefs.languagePreference())
    }
}

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PlayerPreferencesP2RobolectricTest {
    private fun context(): Context = ApplicationProvider.getApplicationContext()

    @Test
    fun libraryViewModePersistsAndDefaultsToGrid() {
        val prefs = PlayerPreferences(context())
        assertEquals(io.github.ethanffu.luminaplayer.content.LibraryViewMode.GRID, prefs.libraryViewMode())
        prefs.saveLibraryViewMode(io.github.ethanffu.luminaplayer.content.LibraryViewMode.LIST)
        val reloaded = PlayerPreferences(context())
        assertEquals(io.github.ethanffu.luminaplayer.content.LibraryViewMode.LIST, reloaded.libraryViewMode())
        context().getSharedPreferences("lumina_player_prefs", Context.MODE_PRIVATE)
            .edit().putString("library_view_mode", "bogus").commit()
        assertEquals(io.github.ethanffu.luminaplayer.content.LibraryViewMode.GRID, PlayerPreferences(context()).libraryViewMode())
    }
}
