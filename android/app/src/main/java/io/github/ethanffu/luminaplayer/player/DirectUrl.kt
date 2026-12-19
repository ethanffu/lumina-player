package io.github.ethanffu.luminaplayer.player

import java.net.URI
import java.util.Locale

/** Classification of a validated direct HTTP(S) media URL. */
enum class DirectUrlKind {
    MEDIA,
    HLS,
}

/**
 * Pure validation/normalization for the Android direct network URL flow.
 *
 * Android plays direct HTTP(S) media and HLS playlists (`.m3u8`) through
 * Media3 without yt-dlp resolution. URL validation runs in the UI and again in
 * [Media3Host] so malformed or non-HTTP(S) links never reach ExoPlayer.
 */
object DirectUrl {
    fun normalize(raw: String): String? {
        val trimmed = raw.trim()
        if (trimmed.isEmpty()) return null
        if (trimmed.any { it.isWhitespace() || it.isISOControl() }) return null
        val parsed = try {
            URI(trimmed)
        } catch (_: Exception) {
            return null
        }
        val scheme = parsed.scheme?.lowercase(Locale.US) ?: return null
        if (scheme != "http" && scheme != "https") return null
        if (parsed.rawAuthority.isNullOrBlank()) return null
        if (parsed.host.isNullOrBlank()) return null
        return trimmed
    }

    fun isValid(raw: String): Boolean = normalize(raw) != null

    fun kind(raw: String): DirectUrlKind? {
        val normalized = normalize(raw) ?: return null
        val parsed = try {
            URI(normalized)
        } catch (_: Exception) {
            return null
        }
        return if (isHlsPath(parsed.path)) DirectUrlKind.HLS else DirectUrlKind.MEDIA
    }

    fun isHls(raw: String): Boolean = kind(raw) == DirectUrlKind.HLS

    fun isHlsPath(path: String?): Boolean =
        path?.lowercase(Locale.US)?.endsWith(".m3u8") == true
}
