package io.github.ethanffu.luminaplayer.player

/**
 * Pure helper for Android external subtitle identity and text-track selection.
 *
 * External subtitles attached by the shell/host use a `lumina-ext:` format id
 * and are matched across Media3 `Tracks` snapshots so the host can explicitly
 * override text track selection to the newly attached sidecar after rebuilding
 * the MediaItem (rather than disabling the whole text track type).
 */
internal object ExternalSubtitleSelection {
    const val ID_PREFIX = "lumina-ext:"

    data class TextGroup(val formatIds: List<String?>)

    data class Target(val groupIndex: Int, val trackIndex: Int)

    fun isExternalId(id: String?): Boolean = id?.startsWith(ID_PREFIX) == true

    fun makeId(displayName: String, discriminator: String): String =
        "$ID_PREFIX$displayName:$discriminator"

    fun findExternalTarget(groups: List<TextGroup>, externalId: String): Target? {
        groups.forEachIndexed { groupIndex, group ->
            group.formatIds.forEachIndexed { trackIndex, formatId ->
                if (formatId == externalId) {
                    return Target(groupIndex = groupIndex, trackIndex = trackIndex)
                }
            }
        }
        return null
    }
}
