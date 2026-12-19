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

    @Test
    fun accentAndSurfaceTokensStayInSyncWithPrismThemeTokensTsv() {
        val tsv = findRepoFile("crates/lumina-ui/assets/theme_tokens.tsv")
            ?: return // asset not present in a detached/partial checkout
        val rows = tsv.readLines()
            .filter { it.isNotBlank() && !it.startsWith("#") }
            .map { it.split('\t') }
            .filter { it.size >= 11 }
            .associateBy { it[0] }
        for (accent in AccentPalette.entries) {
            val base = rows["accent.${accent.storageKey}.base"] ?: continue
            assertEquals(ArgbColor(base[8].toInt(), base[9].toInt(), base[10].toInt(), base[11].toInt()), accent.base)
            val solid = rows["accent.${accent.storageKey}.solid"] ?: continue
            assertEquals(ArgbColor(solid[8].toInt(), solid[9].toInt(), solid[10].toInt(), solid[11].toInt()), accent.solid)
            val hover = rows["accent.${accent.storageKey}.solid_hover"] ?: continue
            assertEquals(ArgbColor(hover[8].toInt(), hover[9].toInt(), hover[10].toInt(), hover[11].toInt()), accent.solidHover)
        }
        val darkPanel = rows["surface.dark.hud_panel_bg"] ?: return
        assertEquals(ArgbColor(darkPanel[8].toInt(), darkPanel[9].toInt(), darkPanel[10].toInt(), darkPanel[11].toInt()), LuminaThemeTokens.darkSurface.hudPanelBg)
        val lightPanel = rows["surface.light.hud_panel_bg"] ?: return
        assertEquals(ArgbColor(lightPanel[8].toInt(), lightPanel[9].toInt(), lightPanel[10].toInt(), lightPanel[11].toInt()), LuminaThemeTokens.lightSurface.hudPanelBg)
    }

    @Test
    fun sharedCatalogGenerationMatchesPrismCatalogTsv() {
        val tsv = findRepoFile("crates/lumina-ui/assets/i18n_catalog.tsv") ?: return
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
            assertEquals(row[2], SharedI18nCatalog.en[id])
            assertEquals(row[3], SharedI18nCatalog.zhCn[id])
        }
    }

    private fun findRepoFile(relative: String): File? {
        var current: File? = File(System.getProperty("user.dir")).absoluteFile
        repeat(6) {
            val candidate = File(current, relative)
            if (candidate.isFile) return candidate
            current = current?.parentFile ?: return null
        }
        return null
    }
}
