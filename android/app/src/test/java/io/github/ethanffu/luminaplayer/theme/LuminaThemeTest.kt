package io.github.ethanffu.luminaplayer.theme

import io.github.ethanffu.luminaplayer.i18n.LanguagePreference
import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import io.github.ethanffu.luminaplayer.i18n.SharedI18nCatalog
import io.github.ethanffu.luminaplayer.i18n.resolveLuminaLocale
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class LuminaThemeTest {
    @Test
    fun themeModeAndAccentResolveAndPersistKeys() {
        assertTrue(LuminaThemeTokens.isDark(ThemeMode.SYSTEM, systemDark = true))
        assertFalse(LuminaThemeTokens.isDark(ThemeMode.SYSTEM, systemDark = false))
        assertTrue(LuminaThemeTokens.isDark(ThemeMode.DARK, systemDark = false))
        assertFalse(LuminaThemeTokens.isDark(ThemeMode.LIGHT, systemDark = true))
        assertEquals(LuminaThemeTokens.darkSurface, LuminaThemeTokens.surface(ThemeMode.DARK, false))
        assertEquals(LuminaThemeTokens.lightSurface, LuminaThemeTokens.surface(ThemeMode.LIGHT, true))
        assertEquals(ThemeMode.DARK, ThemeMode.fromStorage(" DARK "))
        assertEquals(ThemeMode.SYSTEM, ThemeMode.fromStorage("bogus"))
        assertEquals(AccentPalette.VIOLET, AccentPalette.fromStorage("violet"))
        assertEquals(AccentPalette.SKY, AccentPalette.fromStorage(null))
        assertEquals(6, AccentPalette.entries.size)
        assertEquals(3, ThemeMode.entries.size)
    }

    @Test
    fun languagePreferenceResolvesSystemAndExplicitLocales() {
        assertEquals(LuminaLocale.EN, resolveLuminaLocale(LanguagePreference.SYSTEM, "en-US"))
        assertEquals(LuminaLocale.ZH_CN, resolveLuminaLocale(LanguagePreference.SYSTEM, "zh-Hans-CN"))
        assertEquals(LuminaLocale.EN, resolveLuminaLocale(LanguagePreference.EN, "zh-CN"))
        assertEquals(LuminaLocale.ZH_CN, resolveLuminaLocale(LanguagePreference.ZH_CN, "en-US"))
        assertEquals(LanguagePreference.ZH_CN, LanguagePreference.fromStorage("zh_cn"))
        assertEquals(LanguagePreference.SYSTEM, LanguagePreference.fromStorage("??"))
        assertEquals(LuminaLocale.EN, LuminaLocale.fromLanguageTag("fr-FR"))
        assertEquals(LuminaLocale.ZH_CN, LuminaLocale.fromLanguageTag("zh"))
    }

    @Test
    fun sharedCatalogContainsPrismKeysAndLocalesForP2AndExemptions() {
        val requiredKeys = listOf(
            "P2SubtitleDiscovery",
            "P2SubtitleDiscoveryHint",
            "P2SubtitleStyling",
            "P2SubtitleStylingHint",
            "P2SubtitlesNotFound",
            "P2ThemeLocale",
            "P2ThemeLocaleHint",
            "P2LanguageHint",
            "P2ThemeHint",
            "P2KeyboardShortcuts",
            "P2ShortcutsHint",
            "SettingsThemeMode",
            "SettingsThemeSystem",
            "SettingsThemeDark",
            "SettingsThemeLight",
            "SettingsAccent",
            "SettingsLanguage",
            "SettingsLanguageSystem",
            "SettingsLanguageEn",
            "SettingsLanguageZhCn",
            "SettingsSubtitleScale",
            "SettingsSubtitlePosition",
            "SettingsSubtitleColor",
            "SettingsSubtitleBgOpacity",
            "SettingsSubtitleBorderSize",
            "SettingsSubtitleBold",
            "LoadExternalSubtitle",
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
        )
        for (key in requiredKeys) {
            assertTrue("missing shared key $key", LuminaStrings.hasKey(key))
        }
        assertEquals("Subtitle discovery", LuminaStrings.text("P2SubtitleDiscovery", LuminaLocale.EN))
        assertEquals("字幕发现", LuminaStrings.text("P2SubtitleDiscovery", LuminaLocale.ZH_CN))
        assertEquals("Subtitle appearance", LuminaStrings.text("P2SubtitleStyling", LuminaLocale.EN))
        assertEquals("字幕外观", LuminaStrings.text("P2SubtitleStyling", LuminaLocale.ZH_CN))
        assertEquals(
            "GLSL Shaders & mpv Filters",
            LuminaStrings.text("ExemptShadersTitle", LuminaLocale.EN),
        )
        assertEquals(
            "GLSL 着色器与 mpv 滤镜",
            LuminaStrings.text("ExemptShadersTitle", LuminaLocale.ZH_CN),
        )
        assertEquals(
            "Subtitle loaded: demo.srt",
            LuminaStrings.format("OsdSubtitleLoaded", LuminaLocale.EN, "demo.srt"),
        )
        assertTrue(LuminaStrings.platform(io.github.ethanffu.luminaplayer.i18n.PlatformStringKey.SAF_SIDECAR_LIMITATION, LuminaLocale.ZH_CN).contains("SAF"))
    }

    private fun rgba(row: List<String>): ArgbColor = ArgbColor(
        r = row[8].trim().toInt(),
        g = row[9].trim().toInt(),
        b = row[10].trim().toInt(),
        a = row[11].trim().toInt(),
    )

    @Test
    fun accentSurfaceAndTextTokensStayInSyncWithPrismThemeTokensTsv() {
        val tsv = findRepoFile("crates/lumina-ui/assets/theme_tokens.tsv")
        val rows = tsv.readLines()
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .map { it.split('\t') }
            .filter { it.size >= 12 }
            .associateBy { it[0].trim() }
        var compared = 0
        fun assertToken(key: String, actual: ArgbColor) {
            val row = rows[key] ?: throw AssertionError("missing shared theme token $key in ${tsv.absolutePath}")
            assertEquals("token $key", rgba(row), actual)
            compared += 1
        }
        for (accent in AccentPalette.entries) {
            val prefix = "accent.${accent.storageKey}"
            assertToken("$prefix.base", accent.base)
            assertToken("$prefix.soft_bg", accent.softBg)
            assertToken("$prefix.border", accent.border)
            assertToken("$prefix.solid", accent.solid)
            assertToken("$prefix.solid_hover", accent.solidHover)
        }
        for ((mode, surface) in listOf("dark" to LuminaThemeTokens.darkSurface, "light" to LuminaThemeTokens.lightSurface)) {
            assertToken("surface.$mode.hover", surface.hover)
            assertToken("surface.$mode.hud_panel_bg", surface.hudPanelBg)
            assertToken("surface.$mode.menu_bg", surface.menuBg)
            assertToken("surface.$mode.modal_bg", surface.modalBg)
            assertToken("surface.$mode.osd_bg", surface.osdBg)
            assertToken("surface.$mode.stats_bg", surface.statsBg)
        }
        assertToken("text.on_surface.primary", LuminaThemeTokens.textPrimary)
        assertToken("text.on_surface.muted", LuminaThemeTokens.textMuted)
        assertToken("text.on_accent", LuminaThemeTokens.textOnAccent)
        assertEquals("every theme_tokens.tsv row must be asserted", rows.size, compared)
    }

    @Test
    fun sharedCatalogGenerationMatchesPrismCatalogTsv() {
        val tsv = findRepoFile("crates/lumina-ui/assets/i18n_catalog.tsv")
        val rows = tsv.readLines()
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .map { it.split('\t') }
            .filter { it.size >= 4 }
        assertTrue(rows.isNotEmpty())
        for (row in rows) {
            val id = row[0].trim()
            if (id.isEmpty()) continue
            assertTrue("generated catalog missing $id", SharedI18nCatalog.en.containsKey(id))
            assertTrue("generated catalog missing zh $id", SharedI18nCatalog.zhCn.containsKey(id))
            assertEquals(unescapeCatalogField(row[2]), SharedI18nCatalog.en[id])
            assertEquals(unescapeCatalogField(row[3]), SharedI18nCatalog.zhCn[id])
        }
    }

    private fun unescapeCatalogField(value: String): String {
        val out = StringBuilder(value.length)
        var index = 0
        while (index < value.length) {
            val ch = value[index]
            if (ch == '\\' && index + 1 < value.length) {
                when (val next = value[index + 1]) {
                    '\\' -> out.append('\\')
                    't' -> out.append('\t')
                    'n' -> out.append('\n')
                    'r' -> out.append('\r')
                    else -> out.append(next)
                }
                index += 2
            } else {
                out.append(ch)
                index += 1
            }
        }
        return out.toString()
    }

    private fun findRepoFile(relative: String): File {
        var current: File? = File(System.getProperty("user.dir")).absoluteFile
        var depth = 0
        while (current != null && depth < 8) {
            val candidate = File(current, relative)
            if (candidate.isFile) return candidate
            current = current.parentFile
            depth += 1
        }
        throw AssertionError("shared repository asset not found: $relative (searched from user.dir)")
    }
}
