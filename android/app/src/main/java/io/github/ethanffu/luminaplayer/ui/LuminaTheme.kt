package io.github.ethanffu.luminaplayer.ui

import android.content.res.Configuration
import androidx.annotation.StringRes
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.LocalContext
import io.github.ethanffu.luminaplayer.i18n.LuminaLocale
import io.github.ethanffu.luminaplayer.i18n.LuminaStrings
import io.github.ethanffu.luminaplayer.theme.AccentPalette
import io.github.ethanffu.luminaplayer.theme.ArgbColor
import io.github.ethanffu.luminaplayer.theme.LuminaThemeTokens
import io.github.ethanffu.luminaplayer.theme.ThemeMode
import java.util.Locale

val LocalLuminaLocale = staticCompositionLocalOf { LuminaLocale.EN }

private fun LuminaLocale.javaLocale(): Locale = when (this) {
    LuminaLocale.EN -> Locale.ENGLISH
    LuminaLocale.ZH_CN -> Locale.SIMPLIFIED_CHINESE
}

private fun ArgbColor.asComposeColor(): Color = Color(intValue)

/** Compose Material3 theme built from Prism accent/surface token values. */
@Composable
fun LuminaPlayerTheme(
    themeMode: ThemeMode,
    accent: AccentPalette,
    locale: LuminaLocale,
    content: @Composable () -> Unit,
) {
    val systemDark = isSystemInDarkTheme()
    val dark = LuminaThemeTokens.isDark(themeMode, systemDark)
    val surface = LuminaThemeTokens.surface(themeMode, systemDark)
    val accentBase = accent.base.asComposeColor()
    val accentSolid = accent.solid.asComposeColor()
    val accentSolidHover = accent.solidHover.asComposeColor()
    val accentSoft = accent.softBg.asComposeColor()
    val background = if (dark) {
        Color(0xFF0E1016)
    } else {
        Color(0xFFF4F6FA)
    }
    val onBackground = if (dark) {
        LuminaThemeTokens.textPrimary.asComposeColor()
    } else {
        Color(0xFF171A21)
    }
    val onSurfaceVariant = if (dark) {
        LuminaThemeTokens.textMuted.asComposeColor()
    } else {
        Color(0xFF4A5160)
    }
    val scheme = if (dark) {
        darkColorScheme(
            primary = accentBase,
            onPrimary = LuminaThemeTokens.textOnAccent.asComposeColor(),
            primaryContainer = accentSolid,
            onPrimaryContainer = LuminaThemeTokens.textOnAccent.asComposeColor(),
            secondary = accentSolidHover,
            onSecondary = LuminaThemeTokens.textOnAccent.asComposeColor(),
            tertiary = accentBase,
            background = background,
            onBackground = onBackground,
            surface = surface.hudPanelBg.asComposeColor(),
            onSurface = onBackground,
            surfaceVariant = surface.menuBg.asComposeColor(),
            onSurfaceVariant = onSurfaceVariant,
            outline = accent.border.asComposeColor(),
            error = Color(0xFFFF6B6B),
        )
    } else {
        lightColorScheme(
            primary = accent.solid.asComposeColor(),
            onPrimary = LuminaThemeTokens.textOnAccent.asComposeColor(),
            primaryContainer = accentSoft,
            onPrimaryContainer = onBackground,
            secondary = accent.base.asComposeColor(),
            onSecondary = Color(0xFF101418),
            tertiary = accent.solidHover.asComposeColor(),
            background = background,
            onBackground = onBackground,
            surface = Color(0xFFFFFFFF),
            onSurface = onBackground,
            surfaceVariant = accentSoft,
            onSurfaceVariant = onSurfaceVariant,
            outline = accent.border.asComposeColor(),
            error = Color(0xFFBA1A1A),
        )
    }
    CompositionLocalProvider(LocalLuminaLocale provides locale) {
        MaterialTheme(colorScheme = scheme, content = content)
    }
}

/** Resolve a shared Prism i18n catalog Key id for the active app locale. */
@Composable
fun luminaString(keyId: String, fallback: String? = null): String =
    LuminaStrings.text(keyId, LocalLuminaLocale.current, fallback)

/**
 * Resolve an Android string resource using the active in-app locale rather
 * than the system resource configuration, so the persisted Follow System /
 * English / 简体中文 preference updates every P1 label immediately.
 */
@Composable
fun luminaResourceString(@StringRes id: Int, vararg formatArgs: Any): String {
    val locale = LocalLuminaLocale.current
    val context = LocalContext.current
    val localConfiguration = LocalConfiguration.current
    val resources = remember(context, locale, localConfiguration) {
        val configuration = Configuration(localConfiguration)
        configuration.setLocale(locale.javaLocale())
        context.createConfigurationContext(configuration).resources
    }
    return resources.getString(id, *formatArgs)
}
