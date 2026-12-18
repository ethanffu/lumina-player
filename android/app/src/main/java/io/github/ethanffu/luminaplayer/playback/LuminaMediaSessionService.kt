package io.github.ethanffu.luminaplayer.playback

import androidx.annotation.OptIn
import androidx.media3.common.util.UnstableApi
import androidx.media3.session.MediaSession
import androidx.media3.session.MediaSessionService
import io.github.ethanffu.luminaplayer.player.Media3Host

/**
 * Basic Media3 [MediaSessionService] skeleton for background/notification
 * playback.
 *
 * It publishes a [MediaSession] backed by the same application-scoped
 * [Media3Host.player] instance used by the Compose UI, so Media3 can create
 * its default playback notification and handle system media controls. The
 * service does not own or release the shared ExoPlayer; [Media3Host] does.
 * Runtime notification/foreground behavior on device is UNVERIFIED.
 */
@OptIn(UnstableApi::class)
class LuminaMediaSessionService : MediaSessionService() {
    private var mediaSession: MediaSession? = null

    override fun onCreate() {
        super.onCreate()
        val host = Media3Host.getInstance(applicationContext)
        mediaSession = MediaSession.Builder(this, host.player).build()
    }

    override fun onGetSession(controllerInfo: MediaSession.ControllerInfo): MediaSession? =
        mediaSession

    override fun onDestroy() {
        mediaSession?.release()
        mediaSession = null
        super.onDestroy()
    }
}
