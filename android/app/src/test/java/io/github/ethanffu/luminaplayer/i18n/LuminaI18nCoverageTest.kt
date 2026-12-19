package io.github.ethanffu.luminaplayer.i18n

import io.github.ethanffu.luminaplayer.content.GlobalSearchCategory
import io.github.ethanffu.luminaplayer.content.LibrarySourceKind
import io.github.ethanffu.luminaplayer.content.LibraryViewMode
import io.github.ethanffu.luminaplayer.input.AppScreen
import io.github.ethanffu.luminaplayer.input.ShortcutAction
import io.github.ethanffu.luminaplayer.subtitle.SubtitleAlignment
import io.github.ethanffu.luminaplayer.subtitle.SubtitleFormat
import io.github.ethanffu.luminaplayer.subtitle.SubtitleStylePreset
import io.github.ethanffu.luminaplayer.theme.AccentPalette
import io.github.ethanffu.luminaplayer.theme.ThemeMode
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element

class LuminaI18nCoverageTest {
    private fun findFromAncestors(relative: String): File {
        var current: File? = File(System.getProperty("user.dir")).absoluteFile
        var depth = 0
        while (current != null && depth < 12) {
            val candidate = File(current, relative)
            if (candidate.exists()) return candidate
            current = current.parentFile
            depth += 1
        }
        throw AssertionError("repository path not found from user.dir: $relative")
    }

    private fun parseStrings(file: File): Map<String, String> {
        val document = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(file)
        val nodes = document.getElementsByTagName("string")
        val result = LinkedHashMap<String, String>()
        for (index in 0 until nodes.length) {
            val element = nodes.item(index) as Element
            val name = element.getAttribute("name").trim()
            if (name.isEmpty()) continue
            result[name] = element.textContent.trim()
        }
        return result
    }

    private fun kotlinMainSources(): List<File> {
        val root = findFromAncestors("android/app/src/main/java")
        return root.walkTopDown().filter { it.isFile && it.extension == "kt" }.toList()
    }

    private fun parseSharedCatalog(): Pair<Map<String, String>, Map<String, String>> {
        val file = findFromAncestors("crates/lumina-ui/assets/i18n_catalog.tsv")
        val en = LinkedHashMap<String, String>()
        val zh = LinkedHashMap<String, String>()
        file.readLines(Charsets.UTF_8).forEach { rawLine ->
            val line = rawLine.trimEnd('\r')
            if (line.isBlank() || line.startsWith("#")) return@forEach
            val columns = line.split('\t')
            if (columns.size < 4) return@forEach
            val id = columns[0].trim()
            if (id.isEmpty()) return@forEach
            en[id] = columns[2]
            zh[id] = columns[3]
        }
        return en to zh
    }

    @Test
    fun p1StringResourcesHaveCompleteEnAndZhCnCoverage() {
        val en = parseStrings(findFromAncestors("android/app/src/main/res/values/strings.xml"))
        val zh = parseStrings(findFromAncestors("android/app/src/main/res/values-zh-rCN/strings.xml"))
        assertTrue("P1 strings.xml must not be empty", en.isNotEmpty())
        assertEquals("zh-rCN must cover every P1 string key", en.keys, zh.keys)
        val placeholder = Regex("""%\d+\$[a-zA-Z]""")
        val intentionallySame = setOf("app_name", "url_hint", "position_format")
        for (key in en.keys) {
            assertNotNull("missing en value for $key", en[key])
            assertNotNull("missing zh-rCN value for $key", zh[key])
            assertTrue("blank en value for $key", en.getValue(key).isNotBlank())
            assertTrue("blank zh-rCN value for $key", zh.getValue(key).isNotBlank())
            assertEquals(
                "format placeholders differ for $key",
                placeholder.findAll(en.getValue(key)).map { it.value }.toSet(),
                placeholder.findAll(zh.getValue(key)).map { it.value }.toSet(),
            )
            if (key !in intentionallySame) {
                assertNotEquals("zh-rCN string is still English for $key", en.getValue(key), zh.getValue(key))
            }
        }

        val referenced = LinkedHashSet<String>()
        val regex = Regex("""R\.string\.([A-Za-z0-9_]+)""")
        for (source in kotlinMainSources()) {
            regex.findAll(source.readText(Charsets.UTF_8)).forEach { match ->
                referenced.add(match.groupValues[1])
            }
        }
        assertTrue("expected P1 R.string references", referenced.isNotEmpty())
        for (key in referenced) {
            assertTrue("referenced P1 string missing from values/strings.xml: $key", en.containsKey(key))
            assertTrue("referenced P1 string missing from values-zh-rCN/strings.xml: $key", zh.containsKey(key))
        }
    }

    @Test
    fun sharedCatalogCoversEveryP1P2UiKeyInBothLocales() {
        val (en, zh) = parseSharedCatalog()
        val generatedEn = SharedI18nCatalog.en
        val generatedZh = SharedI18nCatalog.zhCn
        assertEquals("generated en/zh catalogs must have matching keys", generatedEn.keys, generatedZh.keys)
        assertEquals("shared TSV keys must match generated catalog", en.keys, generatedEn.keys)
        assertTrue(en.isNotEmpty())

        val required = LinkedHashSet<String>()
        val literalPatterns = listOf(
            Regex("""luminaString\(\s*"([A-Za-z0-9_]+)"""),
            Regex("""LuminaStrings\.(?:text|format)\(\s*"([A-Za-z0-9_]+)"""),
        )
        val uppercaseLiteral = Regex(""""([A-Z][A-Za-z0-9_]*)"""")
        // Technical literals that are not Prism catalog key ids.
        val technicalLiterals = setOf(
            "ASS",
            "GB18030",
            "GBK",
            "NOTE",
            "NOT_FOUND",
            "Other",
            "REGION",
            "SRT",
            "SSA",
            "STYLE",
            "Space",
            "Unknown",
            "WebVTT",
            "WEBVTT",
            "Back",
            "Esc",
        )
        for (source in kotlinMainSources()) {
            val text = source.readText(Charsets.UTF_8)
            for (pattern in literalPatterns) {
                pattern.findAll(text).forEach { match -> required.add(match.groupValues[1]) }
            }
            uppercaseLiteral.findAll(text).forEach { match ->
                val literal = match.groupValues[1]
                if (literal !in technicalLiterals) required.add(literal)
            }
        }

        required.addAll(AppScreen.entries.map { it.labelKey })
        required.addAll(ShortcutAction.entries.map { it.labelKey })
        required.addAll(ThemeMode.entries.map { it.labelKey })
        required.addAll(AccentPalette.entries.map { it.labelKey })
        required.addAll(LibraryViewMode.entries.map { it.labelKey })
        required.addAll(GlobalSearchCategory.entries.map { it.catalogKey })
        required.addAll(SubtitleStylePreset.entries.map { it.labelKey })
        required.addAll(SubtitleAlignment.entries.map { it.labelKey })
        required.addAll(LanguagePreference.entries.map { it.labelKey })
        required.addAll(
            listOf(
                "ExemptShadersTitle",
                "ExemptShadersUnavailable",
                "ExemptShadersHint",
                "ExemptYtdlpTitle",
                "ExemptYtdlpUnavailable",
                "ExemptYtdlpHint",
                "ExemptFfmpegTitle",
                "ExemptFfmpegUnavailable",
                "ExemptFfmpegHint",
                "ExemptActionUnavailable",
                "ExemptExplanationHint",
                "ExemptDisabledNote",
                "CapabilityBackendUnsupported",
                "CapabilitySettingsUnavailableHint",
                "LibraryNoFolders",
                "LibraryNoFoldersHint",
                "LibraryNoItems",
                "LibraryNoItemsHint",
                "HistoryEmpty",
                "HistoryEmptyHint",
                "HistoryNoMatches",
                "HistoryNoMatchesHint",
                "FavoritesEmpty",
                "FavoritesEmptyHint",
                "FavoritesNoMatches",
                "FavoritesNoMatchesHint",
                "SavedEmpty",
                "SavedEmptyHint",
                "GlobalSearchNoResults",
                "GlobalSearchNoResultsHint",
                "EmptyPlaylist",
            )
        )

        assertTrue("expected at least 50 P1/P2 catalog keys, got ${required.size}", required.size >= 50)
        for (key in required) {
            assertTrue("missing shared en key $key", en.containsKey(key))
            assertTrue("missing shared zh_CN key $key", zh.containsKey(key))
            assertTrue("blank shared en value for $key", !en.getValue(key).isBlank())
            assertTrue("blank shared zh_CN value for $key", !zh.getValue(key).isBlank())
        }
    }

    @Test
    fun platformStringsKeyLabelsWireTokensAndGroupsCoverBothLocales() {
        // All platform table entries must have copy in both locales and differ
        // except for intentional language-neutral tokens.
        val sameInBoth = setOf(
            PlatformStringKey.SUBTITLE_FORMAT_SRT,
            PlatformStringKey.SUBTITLE_FORMAT_VTT,
            PlatformStringKey.SUBTITLE_FORMAT_ASS,
            PlatformStringKey.SUBTITLE_FORMAT_SSA,
            PlatformStringKey.SHORTCUT_KEY_ESCAPE,
            PlatformStringKey.SHORTCUT_KEY_EQUALS,
            PlatformStringKey.SHORTCUT_KEY_MINUS,
        )
        for (key in PlatformStringKey.entries) {
            val en = LuminaStrings.platform(key, LuminaLocale.EN)
            val zh = LuminaStrings.platform(key, LuminaLocale.ZH_CN)
            assertTrue("blank en platform string for $key", en.isNotBlank())
            assertTrue("blank zh_CN platform string for $key", zh.isNotBlank())
            if (key !in sameInBoth) {
                assertNotEquals("zh_CN platform string is still English for $key", en, zh)
            }
        }

        for (kind in LibrarySourceKind.entries) {
            val en = LuminaStrings.sourceKindLabel(kind, LuminaLocale.EN)
            val zh = LuminaStrings.sourceKindLabel(kind, LuminaLocale.ZH_CN)
            assertTrue(en.isNotBlank())
            assertTrue(zh.isNotBlank())
            assertNotEquals("source kind must not show raw wire token", kind.wire, en)
            assertNotEquals("source kind must not show raw wire token", kind.wire, zh)
            assertNotEquals(en, zh)
        }

        for (format in SubtitleFormat.entries) {
            val en = LuminaStrings.subtitleFormatLabel(format, LuminaLocale.EN)
            val zh = LuminaStrings.subtitleFormatLabel(format, LuminaLocale.ZH_CN)
            assertTrue(en.isNotBlank())
            assertTrue(zh.isNotBlank())
            assertNotEquals("subtitle format must not show raw wire token", format.wireId, en)
            assertNotEquals("subtitle format must not show raw wire token", format.wireId, zh)
        }

        val capabilityGroups = listOf(
            "subtitle_discovery_and_styling",
            "media_library",
            "history_playlists_favorites_search",
            "themes_locale",
            "background_audio_mini_player",
            "media_session",
            "keyboard_pointer_shortcuts",
            "advanced_subtitle_tools",
            "audio_engine",
            "video_transforms",
            "hdr_tone_mapping_color",
            "glsl_shaders_mpv_filters",
            "seek_thumbnails",
            "danmaku",
            "ytdlp_stream_resolution",
            "ffmpeg_cli_dependent_features",
            "playback_profiles_chapter_skip_bookmarks",
            "sleep_timer_watch_stats_continue_watching",
        )
        for (group in capabilityGroups) {
            val en = LuminaStrings.capabilityGroupLabel(group, LuminaLocale.EN)
            val zh = LuminaStrings.capabilityGroupLabel(group, LuminaLocale.ZH_CN)
            assertTrue("blank en label for $group", en.isNotBlank())
            assertTrue("blank zh_CN label for $group", zh.isNotBlank())
            assertNotEquals("group label must not show raw token", group, en)
            assertNotEquals("group label must not show raw token", group, zh)
            assertNotEquals("group label must be localized", en, zh)
        }
        assertEquals(
            "Unsupported feature",
            LuminaStrings.capabilityGroupLabel("future_unknown_group", LuminaLocale.EN),
        )
        assertEquals(
            "不支持的功能",
            LuminaStrings.capabilityGroupLabel("future_unknown_group", LuminaLocale.ZH_CN),
        )

        val reasonKeys = listOf(
            "mobile.exempt.glsl_shaders_mpv_filters",
            "mobile.exempt.ytdlp_stream_resolution",
            "mobile.exempt.ffmpeg_cli_dependent_features",
            "mobile.capability.unsupported",
        )
        for (reasonKey in reasonKeys) {
            val en = LuminaStrings.exemptionReasonLabel(reasonKey, LuminaLocale.EN)
            val zh = LuminaStrings.exemptionReasonLabel(reasonKey, LuminaLocale.ZH_CN)
            assertTrue(en.isNotBlank())
            assertTrue(zh.isNotBlank())
            assertFalse("reason label must not show raw reason key", en.contains(reasonKey))
            assertFalse("reason label must not show raw reason key", zh.contains(reasonKey))
            assertNotEquals(en, zh)
        }

        val fallback = LuminaStrings.platformFormat(
            PlatformStringKey.SHORTCUT_KEY_FALLBACK,
            LuminaLocale.ZH_CN,
            "99",
        )
        assertTrue(fallback.contains("99"))
        assertEquals("按键 99", fallback)
        assertEquals(
            "Native bridge unavailable: boom",
            LuminaStrings.platformFormat(
                PlatformStringKey.BRIDGE_ERROR_DETAIL,
                LuminaLocale.EN,
                "boom",
            ),
        )
    }
}
