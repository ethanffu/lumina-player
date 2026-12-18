package io.github.ethanffu.luminaplayer.bridge

import android.content.Context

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

    companion object {
        private const val PREFS_NAME = "lumina_player_prefs"
        private const val KEY_VOLUME = "volume"
        private const val KEY_SPEED = "speed"
        private const val KEY_LAST_SOURCE = "last_source_uri"
    }
}
