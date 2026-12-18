package io.github.ethanffu.luminaplayer

import android.app.Application
import io.github.ethanffu.luminaplayer.bridge.BridgeManager
import io.github.ethanffu.luminaplayer.player.Media3Host

/**
 * Process-wide Android application entry point.
 *
 * Initializes the application-scoped Media3/ExoPlayer host on the main looper
 * (shared by the Compose UI and the [io.github.ethanffu.luminaplayer.playback.LuminaMediaSessionService])
 * and starts the JNI bridge manager's background polling loop. If the Rust
 * bridge library is missing, [BridgeManager] reports that state instead of
 * crashing so the Compose shell still launches.
 */
class LuminaApp : Application() {
    override fun onCreate() {
        super.onCreate()
        Media3Host.getInstance(this)
        BridgeManager.getInstance(this)
    }
}
