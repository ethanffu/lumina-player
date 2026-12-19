package io.github.ethanffu.luminaplayer.i18n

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
     * example SAF single-document URI limitations). Kept in a tiny localized
     * table so the shared catalog stays the sole source for shared UI copy.
     */
    fun platform(key: PlatformStringKey, locale: LuminaLocale): String = when (key) {
        PlatformStringKey.SAF_SIDECAR_LIMITATION -> if (locale == LuminaLocale.ZH_CN) {
            "已选择 SAF 内容 URI：单文档 URI 无法自动扫描同目录字幕。请使用“加载外部字幕”选择字幕文件。"
        } else {
            "SAF content URI selected: automatic sibling subtitle scan is not available for single-document URIs. Use \"Load external subtitle\" to pick a subtitle file."
        }

        PlatformStringKey.NETWORK_SIDECAR_LIMITATION -> if (locale == LuminaLocale.ZH_CN) {
            "网络媒体：同目录字幕发现需要本地目录。请使用“加载外部字幕”或直接打开媒体链接。"
        } else {
            "Network media: sidecar subtitle discovery requires a local directory. Use \"Load external subtitle\" or open a direct media URL."
        }

        PlatformStringKey.SUBTITLE_PARSE_FAILED -> if (locale == LuminaLocale.ZH_CN) {
            "无法读取或解析所选字幕文件（支持 SRT、WebVTT、ASS/SSA）。"
        } else {
            "Could not read or parse the selected subtitle file (SRT, WebVTT, ASS/SSA are supported)."
        }

        PlatformStringKey.NO_MEDIA_FOR_SUBTITLES -> if (locale == LuminaLocale.ZH_CN) {
            "请先打开媒体文件再加载字幕。"
        } else {
            "Open a media file before loading subtitles."
        }

        PlatformStringKey.EMPTY_SUBTITLE_CUES -> if (locale == LuminaLocale.ZH_CN) {
            "所选字幕文件未包含可显示的条目。"
        } else {
            "The selected subtitle file contains no displayable cues."
        }

        PlatformStringKey.SHORTCUTS_HELP -> if (locale == LuminaLocale.ZH_CN) {
            "空格/媒体键：播放或暂停 · ←/→ 或 J/L：后退/前进 5 秒 · +/- 或音量键：音量 · F：全屏 · Q：队列 · Tab：切换界面 · Esc/返回：退出全屏/返回"
        } else {
            "Space/media key: play or pause · Left/Right or J/L: seek 5s · +/- or volume keys: volume · F: fullscreen · Q: queue · Tab: cycle screens · Esc/Back: exit fullscreen/back"
        }

        PlatformStringKey.LIBRARY_UNSUPPORTED_MEDIASTORE -> if (locale == LuminaLocale.ZH_CN) {
            "MediaStore 文件夹不可用（应用未申请媒体存储权限）。请改用 SAF 文档树文件夹。"
        } else {
            "MediaStore folders are not available (no storage permission). Add a SAF document tree folder instead."
        }

        PlatformStringKey.LIBRARY_UNSUPPORTED_SINGLE_DOCUMENT -> if (locale == LuminaLocale.ZH_CN) {
            "SAF 单文档 URI 无法作为文件夹扫描。请选择一个文档树文件夹。"
        } else {
            "SAF single-document URIs cannot be scanned as folders. Pick a document tree folder instead."
        }

        PlatformStringKey.LIBRARY_UNSUPPORTED_NETWORK -> if (locale == LuminaLocale.ZH_CN) {
            "网络链接不能作为媒体库文件夹扫描。"
        } else {
            "Network URLs cannot be scanned as library folders."
        }

        PlatformStringKey.LIBRARY_UNSUPPORTED_SOURCE -> if (locale == LuminaLocale.ZH_CN) {
            "不支持的媒体库文件夹来源。请选择 SAF 文档树文件夹或应用可读取的本地目录。"
        } else {
            "Unsupported library folder source. Use a SAF document tree folder or an app-readable local directory."
        }

        PlatformStringKey.LIBRARY_LOCAL_PATH_INVALID -> if (locale == LuminaLocale.ZH_CN) {
            "请输入应用可读取的绝对本地目录路径。"
        } else {
            "Enter an absolute local directory path readable by this app."
        }

        PlatformStringKey.PLAYLIST_DUPLICATE_ITEM -> if (locale == LuminaLocale.ZH_CN) {
            "该条目已在播放列表中。"
        } else {
            "That item is already in the playlist."
        }

        PlatformStringKey.M3U_IMPORT_FAILED -> if (locale == LuminaLocale.ZH_CN) {
            "所选 M3U 文件不包含播放列表条目。"
        } else {
            "The selected M3U file contains no playlist entries."
        }

        PlatformStringKey.M3U_EXPORT_FAILED -> if (locale == LuminaLocale.ZH_CN) {
            "无法将播放列表导出到所选文档。"
        } else {
            "Could not export the playlist to the selected document."
        }

        PlatformStringKey.MEDIA_KIND_OTHER -> if (locale == LuminaLocale.ZH_CN) {
            "其他媒体"
        } else {
            "Other media"
        }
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
}
