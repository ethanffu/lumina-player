package io.github.ethanffu.luminaplayer.i18n

import io.github.ethanffu.luminaplayer.content.LibrarySourceKind
import io.github.ethanffu.luminaplayer.subtitle.SubtitleFormat
import java.util.Locale

/** Supported in-app display locales; both are generated from Prism's shared catalog. */
enum class LuminaLocale(val languageTag: String) {
    EN("en"),
    ZH_CN("zh-CN");

    companion object {
        fun fromLanguageTag(tag: String?): LuminaLocale {
            val normalized = tag?.trim()?.lowercase(Locale.US).orEmpty()
            return if (normalized == "zh" || normalized.startsWith("zh-") || normalized.startsWith("zh_")) {
                ZH_CN
            } else {
                EN
            }
        }
    }
}

/** Persisted language preference (`Follow System`, English or Simplified Chinese). */
enum class LanguagePreference(val storageKey: String, val labelKey: String) {
    SYSTEM("system", "SettingsLanguageSystem"),
    EN("en", "SettingsLanguageEn"),
    ZH_CN("zh_cn", "SettingsLanguageZhCn");

    companion object {
        fun fromStorage(value: String?): LanguagePreference {
            val normalized = value?.trim()?.lowercase(Locale.US)
            return entries.firstOrNull { it.storageKey == normalized } ?: SYSTEM
        }
    }
}

/** Resolve the effective locale from the persisted preference and system language tag. */
fun resolveLuminaLocale(preference: LanguagePreference, systemLanguageTag: String?): LuminaLocale =
    when (preference) {
        LanguagePreference.SYSTEM -> LuminaLocale.fromLanguageTag(systemLanguageTag)
        LanguagePreference.EN -> LuminaLocale.EN
        LanguagePreference.ZH_CN -> LuminaLocale.ZH_CN
    }

/**
 * Thin lookup layer over the generated shared catalog.
 *
 * All P2 labels/controls and exemption degrade explanations resolve Prism's
 * stable Key ids here; no duplicate copy of the shared catalog is checked in.
 */
object LuminaStrings {
    private fun localized(locale: LuminaLocale, en: String, zhCn: String): String =
        if (locale == LuminaLocale.ZH_CN) zhCn else en

    fun text(keyId: String, locale: LuminaLocale, fallback: String? = null): String {
        val catalog = if (locale == LuminaLocale.ZH_CN) SharedI18nCatalog.zhCn else SharedI18nCatalog.en
        return catalog[keyId] ?: fallback ?: SharedI18nCatalog.en[keyId] ?: keyId
    }

    fun format(keyId: String, locale: LuminaLocale, vararg args: String): String {
        var value = text(keyId, locale)
        args.forEachIndexed { index, arg ->
            value = value.replace("{$index}", arg)
        }
        return value
    }

    fun hasKey(keyId: String): Boolean = SharedI18nCatalog.en.containsKey(keyId)

    /**
     * Android platform-only messages that have no shared Prism key id (for
     * example SAF single-document URI limitations, shortcut key names, wire
     * source/format labels and capability group labels). Kept in a tiny
     * localized table so the shared catalog stays the sole source for shared
     * UI copy.
     */
    fun platform(key: PlatformStringKey, locale: LuminaLocale): String = when (key) {
        PlatformStringKey.SAF_SIDECAR_LIMITATION -> localized(
            locale,
            "SAF content URI selected: automatic sibling subtitle scan is not available for single-document URIs. Use \"Load external subtitle\" to pick a subtitle file.",
            "已选择 SAF 内容 URI：单文档 URI 无法自动扫描同目录字幕。请使用“加载外部字幕”选择字幕文件。",
        )

        PlatformStringKey.NETWORK_SIDECAR_LIMITATION -> localized(
            locale,
            "Network media: sidecar subtitle discovery requires a local directory. Use \"Load external subtitle\" or open a direct media URL.",
            "网络媒体：同目录字幕发现需要本地目录。请使用“加载外部字幕”或直接打开媒体链接。",
        )

        PlatformStringKey.SUBTITLE_PARSE_FAILED -> localized(
            locale,
            "Could not read or parse the selected subtitle file (SRT, WebVTT, ASS/SSA are supported).",
            "无法读取或解析所选字幕文件（支持 SRT、WebVTT、ASS/SSA）。",
        )

        PlatformStringKey.NO_MEDIA_FOR_SUBTITLES -> localized(
            locale,
            "Open a media file before loading subtitles.",
            "请先打开媒体文件再加载字幕。",
        )

        PlatformStringKey.EMPTY_SUBTITLE_CUES -> localized(
            locale,
            "The selected subtitle file contains no displayable cues.",
            "所选字幕文件未包含可显示的条目。",
        )

        PlatformStringKey.SHORTCUTS_HELP -> localized(
            locale,
            "Space/media key: play or pause · Left/Right or J/L: seek 5s · +/- or volume keys: volume · F: fullscreen · Q: queue · Tab: cycle screens · Esc/Back: exit fullscreen/back",
            "空格/媒体键：播放或暂停 · ←/→ 或 J/L：后退/前进 5 秒 · +/- 或音量键：音量 · F：全屏 · Q：队列 · Tab：切换界面 · Esc/返回：退出全屏/返回",
        )

        PlatformStringKey.LIBRARY_UNSUPPORTED_MEDIASTORE -> localized(
            locale,
            "MediaStore folders are not available (no storage permission). Add a SAF document tree folder instead.",
            "MediaStore 文件夹不可用（应用未申请媒体存储权限）。请改用 SAF 文档树文件夹。",
        )

        PlatformStringKey.LIBRARY_UNSUPPORTED_SINGLE_DOCUMENT -> localized(
            locale,
            "SAF single-document URIs cannot be scanned as folders. Pick a document tree folder instead.",
            "SAF 单文档 URI 无法作为文件夹扫描。请选择一个文档树文件夹。",
        )

        PlatformStringKey.LIBRARY_UNSUPPORTED_NETWORK -> localized(
            locale,
            "Network URLs cannot be scanned as library folders.",
            "网络链接不能作为媒体库文件夹扫描。",
        )

        PlatformStringKey.LIBRARY_UNSUPPORTED_SOURCE -> localized(
            locale,
            "Unsupported library folder source. Use a SAF document tree folder or an app-readable local directory.",
            "不支持的媒体库文件夹来源。请选择 SAF 文档树文件夹或应用可读取的本地目录。",
        )

        PlatformStringKey.LIBRARY_LOCAL_PATH_INVALID -> localized(
            locale,
            "Enter an absolute local directory path readable by this app.",
            "请输入应用可读取的绝对本地目录路径。",
        )

        PlatformStringKey.PLAYLIST_DUPLICATE_ITEM -> localized(
            locale,
            "That item is already in the playlist.",
            "该条目已在播放列表中。",
        )

        PlatformStringKey.M3U_IMPORT_FAILED -> localized(
            locale,
            "The selected M3U file contains no playlist entries.",
            "所选 M3U 文件不包含播放列表条目。",
        )

        PlatformStringKey.M3U_EXPORT_FAILED -> localized(
            locale,
            "Could not export the playlist to the selected document.",
            "无法将播放列表导出到所选文档。",
        )

        PlatformStringKey.MEDIA_KIND_OTHER -> localized(
            locale,
            "Other media",
            "其他媒体",
        )

        PlatformStringKey.IMPORTED_PLAYLIST -> localized(
            locale,
            "Imported playlist",
            "导入的播放列表",
        )

        PlatformStringKey.SOURCE_KIND_SAF_TREE -> localized(locale, "SAF tree", "SAF 文档树")
        PlatformStringKey.SOURCE_KIND_LOCAL_PATH -> localized(locale, "Local path", "本地路径")

        PlatformStringKey.SUBTITLE_FORMAT_SRT -> "SRT"
        PlatformStringKey.SUBTITLE_FORMAT_VTT -> "WebVTT"
        PlatformStringKey.SUBTITLE_FORMAT_ASS -> "ASS"
        PlatformStringKey.SUBTITLE_FORMAT_SSA -> "SSA"
        PlatformStringKey.SUBTITLE_FORMAT_OTHER -> localized(locale, "Other", "其他")

        PlatformStringKey.SHORTCUT_KEY_SPACE -> localized(locale, "Space", "空格")
        PlatformStringKey.SHORTCUT_KEY_ESCAPE -> localized(locale, "Esc", "Esc")
        PlatformStringKey.SHORTCUT_KEY_BACK -> localized(locale, "Back", "返回")
        PlatformStringKey.SHORTCUT_KEY_EQUALS -> localized(locale, "+/=", "+/=")
        PlatformStringKey.SHORTCUT_KEY_MINUS -> localized(locale, "-/=", "-/=")
        PlatformStringKey.SHORTCUT_KEY_VOLUME_UP -> localized(locale, "Volume+", "音量+")
        PlatformStringKey.SHORTCUT_KEY_VOLUME_DOWN -> localized(locale, "Volume-", "音量-")
        PlatformStringKey.SHORTCUT_KEY_MEDIA_PLAY_PAUSE -> localized(locale, "Media Play/Pause", "媒体 播放/暂停")
        PlatformStringKey.SHORTCUT_KEY_MEDIA_PLAY -> localized(locale, "Media Play", "媒体 播放")
        PlatformStringKey.SHORTCUT_KEY_MEDIA_PAUSE -> localized(locale, "Media Pause", "媒体 暂停")
        PlatformStringKey.SHORTCUT_KEY_MEDIA_REWIND -> localized(locale, "Media Rewind", "媒体 快退")
        PlatformStringKey.SHORTCUT_KEY_MEDIA_FAST_FORWARD -> localized(locale, "Media Fast-Forward", "媒体 快进")
        PlatformStringKey.SHORTCUT_KEY_MEDIA_NEXT -> localized(locale, "Media Next", "媒体 下一首")
        PlatformStringKey.SHORTCUT_KEY_MEDIA_PREVIOUS -> localized(locale, "Media Previous", "媒体 上一首")
        PlatformStringKey.SHORTCUT_KEY_FALLBACK -> localized(locale, "Key {0}", "按键 {0}")

        PlatformStringKey.CAPABILITY_GROUP_HISTORY_PLAYLISTS_FAVORITES_SEARCH -> localized(
            locale,
            "History, playlists, favorites & search",
            "历史、播放列表、收藏与搜索",
        )

        PlatformStringKey.CAPABILITY_GROUP_PROFILES_CHAPTERS_BOOKMARKS -> localized(
            locale,
            "Playback profiles, chapters & bookmarks",
            "播放配置、章节与书签",
        )

        PlatformStringKey.CAPABILITY_GROUP_SLEEP_STATS_CONTINUE -> localized(
            locale,
            "Sleep timer, watch stats & continue watching",
            "定时关闭、观看统计与继续观看",
        )

        PlatformStringKey.CAPABILITY_GROUP_UNKNOWN -> localized(
            locale,
            "Unsupported feature",
            "不支持的功能",
        )

        PlatformStringKey.EXEMPT_REASON_GLSL -> localized(
            locale,
            "Reason: mpv/GLSL filters are unavailable on mobile backends.",
            "原因：移动后端不支持 mpv/GLSL 滤镜。",
        )

        PlatformStringKey.EXEMPT_REASON_YTDLP -> localized(
            locale,
            "Reason: external yt-dlp is unavailable in the mobile sandbox.",
            "原因：移动沙箱中无法使用外部 yt-dlp。",
        )

        PlatformStringKey.EXEMPT_REASON_FFMPEG -> localized(
            locale,
            "Reason: external ffmpeg is unavailable in the mobile sandbox.",
            "原因：移动沙箱中无法使用外部 ffmpeg。",
        )

        PlatformStringKey.EXEMPT_REASON_DEFAULT -> localized(
            locale,
            "Reason: unavailable on this platform.",
            "原因：此平台不可用。",
        )

        PlatformStringKey.BRIDGE_ERROR_UNAVAILABLE -> localized(
            locale,
            "Native bridge unavailable",
            "原生桥接不可用",
        )

        PlatformStringKey.BRIDGE_ERROR_DETAIL -> localized(
            locale,
            "Native bridge unavailable: {0}",
            "原生桥接不可用：{0}",
        )

        PlatformStringKey.BRIDGE_ERROR_INVALID_INIT -> localized(
            locale,
            "Invalid init response: empty response",
            "初始化响应无效：响应为空",
        )

        PlatformStringKey.BRIDGE_ERROR_INVALID_HOST_OPS -> localized(
            locale,
            "Invalid host ops: {0}",
            "宿主操作无效：{0}",
        )

        PlatformStringKey.BRIDGE_ERROR_INVALID_SNAPSHOT -> localized(
            locale,
            "Invalid snapshot: {0}",
            "快照无效：{0}",
        )

        PlatformStringKey.BRIDGE_ERROR_INVALID_EVENTS -> localized(
            locale,
            "Invalid bridge events: {0}",
            "桥接事件无效：{0}",
        )

        PlatformStringKey.BRIDGE_ERROR_OPERATION_FAILED -> localized(
            locale,
            "Bridge operation failed: {0}",
            "桥接操作失败：{0}",
        )
    }

    fun platformFormat(key: PlatformStringKey, locale: LuminaLocale, vararg args: String): String {
        var value = platform(key, locale)
        args.forEachIndexed { index, arg ->
            value = value.replace("{$index}", arg)
        }
        return value
    }

    fun sourceKindLabel(kind: LibrarySourceKind, locale: LuminaLocale): String = when (kind) {
        LibrarySourceKind.SAF_TREE -> platform(PlatformStringKey.SOURCE_KIND_SAF_TREE, locale)
        LibrarySourceKind.LOCAL_PATH -> platform(PlatformStringKey.SOURCE_KIND_LOCAL_PATH, locale)
    }

    fun subtitleFormatLabel(format: SubtitleFormat, locale: LuminaLocale): String = when (format) {
        SubtitleFormat.SRT -> platform(PlatformStringKey.SUBTITLE_FORMAT_SRT, locale)
        SubtitleFormat.VTT -> platform(PlatformStringKey.SUBTITLE_FORMAT_VTT, locale)
        SubtitleFormat.ASS -> platform(PlatformStringKey.SUBTITLE_FORMAT_ASS, locale)
        SubtitleFormat.SSA -> platform(PlatformStringKey.SUBTITLE_FORMAT_SSA, locale)
        SubtitleFormat.OTHER -> platform(PlatformStringKey.SUBTITLE_FORMAT_OTHER, locale)
    }

    /** Human-readable labels for the 18 Android capability degradation groups. */
    fun capabilityGroupLabel(group: String, locale: LuminaLocale): String = when (group) {
        "subtitle_discovery_and_styling" -> text("P2SubtitleDiscovery", locale)
        "media_library" -> text("P2LibraryScan", locale)
        "history_playlists_favorites_search" ->
            platform(PlatformStringKey.CAPABILITY_GROUP_HISTORY_PLAYLISTS_FAVORITES_SEARCH, locale)

        "themes_locale" -> text("P2ThemeLocale", locale)
        "background_audio_mini_player" -> text("P2BackgroundAudio", locale)
        "media_session" -> text("P2MediaSession", locale)
        "keyboard_pointer_shortcuts" -> text("P2KeyboardShortcuts", locale)
        "advanced_subtitle_tools" -> text("P3SubtitleTools", locale)
        "audio_engine" -> text("P3AudioEngine", locale)
        "video_transforms" -> text("P3VideoTransforms", locale)
        "hdr_tone_mapping_color" -> text("P3HdrColor", locale)
        "glsl_shaders_mpv_filters" -> text("ExemptShadersTitle", locale)
        "seek_thumbnails" -> text("P3SeekThumbnails", locale)
        "danmaku" -> text("P3DanmakuSettings", locale)
        "ytdlp_stream_resolution" -> text("ExemptYtdlpTitle", locale)
        "ffmpeg_cli_dependent_features" -> text("ExemptFfmpegTitle", locale)
        "playback_profiles_chapter_skip_bookmarks" ->
            platform(PlatformStringKey.CAPABILITY_GROUP_PROFILES_CHAPTERS_BOOKMARKS, locale)

        "sleep_timer_watch_stats_continue_watching" ->
            platform(PlatformStringKey.CAPABILITY_GROUP_SLEEP_STATS_CONTINUE, locale)

        else -> platform(PlatformStringKey.CAPABILITY_GROUP_UNKNOWN, locale)
    }

    /** Localized user-facing copy for fixed exemption reason keys (never raw wire keys). */
    fun exemptionReasonLabel(reasonKey: String, locale: LuminaLocale): String = when (reasonKey.trim()) {
        "mobile.exempt.glsl_shaders_mpv_filters" -> platform(PlatformStringKey.EXEMPT_REASON_GLSL, locale)
        "mobile.exempt.ytdlp_stream_resolution" -> platform(PlatformStringKey.EXEMPT_REASON_YTDLP, locale)
        "mobile.exempt.ffmpeg_cli_dependent_features" -> platform(PlatformStringKey.EXEMPT_REASON_FFMPEG, locale)
        else -> platform(PlatformStringKey.EXEMPT_REASON_DEFAULT, locale)
    }
}

enum class PlatformStringKey {
    SAF_SIDECAR_LIMITATION,
    NETWORK_SIDECAR_LIMITATION,
    SUBTITLE_PARSE_FAILED,
    NO_MEDIA_FOR_SUBTITLES,
    EMPTY_SUBTITLE_CUES,
    SHORTCUTS_HELP,
    LIBRARY_UNSUPPORTED_MEDIASTORE,
    LIBRARY_UNSUPPORTED_SINGLE_DOCUMENT,
    LIBRARY_UNSUPPORTED_NETWORK,
    LIBRARY_UNSUPPORTED_SOURCE,
    LIBRARY_LOCAL_PATH_INVALID,
    PLAYLIST_DUPLICATE_ITEM,
    M3U_IMPORT_FAILED,
    M3U_EXPORT_FAILED,
    MEDIA_KIND_OTHER,
    IMPORTED_PLAYLIST,
    SOURCE_KIND_SAF_TREE,
    SOURCE_KIND_LOCAL_PATH,
    SUBTITLE_FORMAT_SRT,
    SUBTITLE_FORMAT_VTT,
    SUBTITLE_FORMAT_ASS,
    SUBTITLE_FORMAT_SSA,
    SUBTITLE_FORMAT_OTHER,
    SHORTCUT_KEY_SPACE,
    SHORTCUT_KEY_ESCAPE,
    SHORTCUT_KEY_BACK,
    SHORTCUT_KEY_EQUALS,
    SHORTCUT_KEY_MINUS,
    SHORTCUT_KEY_VOLUME_UP,
    SHORTCUT_KEY_VOLUME_DOWN,
    SHORTCUT_KEY_MEDIA_PLAY_PAUSE,
    SHORTCUT_KEY_MEDIA_PLAY,
    SHORTCUT_KEY_MEDIA_PAUSE,
    SHORTCUT_KEY_MEDIA_REWIND,
    SHORTCUT_KEY_MEDIA_FAST_FORWARD,
    SHORTCUT_KEY_MEDIA_NEXT,
    SHORTCUT_KEY_MEDIA_PREVIOUS,
    SHORTCUT_KEY_FALLBACK,
    CAPABILITY_GROUP_HISTORY_PLAYLISTS_FAVORITES_SEARCH,
    CAPABILITY_GROUP_PROFILES_CHAPTERS_BOOKMARKS,
    CAPABILITY_GROUP_SLEEP_STATS_CONTINUE,
    CAPABILITY_GROUP_UNKNOWN,
    EXEMPT_REASON_GLSL,
    EXEMPT_REASON_YTDLP,
    EXEMPT_REASON_FFMPEG,
    EXEMPT_REASON_DEFAULT,
    BRIDGE_ERROR_UNAVAILABLE,
    BRIDGE_ERROR_DETAIL,
    BRIDGE_ERROR_INVALID_INIT,
    BRIDGE_ERROR_INVALID_HOST_OPS,
    BRIDGE_ERROR_INVALID_SNAPSHOT,
    BRIDGE_ERROR_INVALID_EVENTS,
    BRIDGE_ERROR_OPERATION_FAILED,
}
