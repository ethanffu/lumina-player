package io.github.ethanffu.luminaplayer.bridge

import android.content.Context
import io.github.ethanffu.luminaplayer.content.LibraryViewMode
import io.github.ethanffu.luminaplayer.i18n.LanguagePreference
import io.github.ethanffu.luminaplayer.subtitle.SubtitleStyle
import io.github.ethanffu.luminaplayer.theme.AccentPalette
import io.github.ethanffu.luminaplayer.theme.ThemeMode

/**
 * Simple on-device settings persistence for the P1 shell.
 *
 * Volume, playback speed and the last opened source are stored in
 * `SharedPreferences`; the Rust core separately persists `config.toml` and the
 * SQLite queue/history/resume database in the injected sandbox directories.
 * Defaults are intentionally absent until the user changes a setting so the
 * first launch can adopt the core snapshot values.
 */
class PlayerPreferences(context: Context) {
    private val prefs = context.applicationContext
        .getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)

    fun hasVolume(): Boolean = prefs.contains(KEY_VOLUME)
    fun volume(default: Double): Double =
        if (prefs.contains(KEY_VOLUME)) prefs.getFloat(KEY_VOLUME, default.toFloat()).toDouble() else default
    fun saveVolume(volume: Double) {
        prefs.edit().putFloat(KEY_VOLUME, volume.toFloat()).apply()
    }

    fun hasSpeed(): Boolean = prefs.contains(KEY_SPEED)
    fun speed(default: Double): Double =
        if (prefs.contains(KEY_SPEED)) prefs.getFloat(KEY_SPEED, default.toFloat()).toDouble() else default
    fun saveSpeed(speed: Double) {
        prefs.edit().putFloat(KEY_SPEED, speed.toFloat()).apply()
    }

    fun lastSourceUri(): String? = prefs.getString(KEY_LAST_SOURCE, null)?.takeIf { it.isNotBlank() }
    fun saveLastSourceUri(uri: String) {
        prefs.edit().putString(KEY_LAST_SOURCE, uri).apply()
    }

    // P2 appearance/input persistence -------------------------------------------------

    fun themeMode(): ThemeMode = ThemeMode.fromStorage(prefs.getString(KEY_THEME_MODE, null))
    fun saveThemeMode(mode: ThemeMode) {
        prefs.edit().putString(KEY_THEME_MODE, mode.storageKey).apply()
    }

    fun accentPalette(): AccentPalette =
        AccentPalette.fromStorage(prefs.getString(KEY_ACCENT_PALETTE, null))
    fun saveAccentPalette(accent: AccentPalette) {
        prefs.edit().putString(KEY_ACCENT_PALETTE, accent.storageKey).apply()
    }

    fun languagePreference(): LanguagePreference =
        LanguagePreference.fromStorage(prefs.getString(KEY_LANGUAGE, null))
    fun saveLanguagePreference(language: LanguagePreference) {
        prefs.edit().putString(KEY_LANGUAGE, language.storageKey).apply()
    }

    fun subtitleStyle(): SubtitleStyle =
        SubtitleStyle.fromJson(prefs.getString(KEY_SUBTITLE_STYLE, null))
    fun saveSubtitleStyle(style: SubtitleStyle) {
        prefs.edit().putString(KEY_SUBTITLE_STYLE, style.normalized().toJson()).apply()
    }

    fun libraryViewMode(): LibraryViewMode =
        LibraryViewMode.fromStorage(prefs.getString(KEY_LIBRARY_VIEW_MODE, null))
    fun saveLibraryViewMode(mode: LibraryViewMode) {
        prefs.edit().putString(KEY_LIBRARY_VIEW_MODE, mode.storageKey).apply()
    }

    companion object {
        private const val PREFS_NAME = "lumina_player_prefs"
        private const val KEY_VOLUME = "volume"
        private const val KEY_SPEED = "speed"
        private const val KEY_LAST_SOURCE = "last_source_uri"
        private const val KEY_THEME_MODE = "theme_mode"
        private const val KEY_ACCENT_PALETTE = "accent_palette"
        private const val KEY_LANGUAGE = "language"
        private const val KEY_SUBTITLE_STYLE = "subtitle_style"
        private const val KEY_LIBRARY_VIEW_MODE = "library_view_mode"
    }
}
