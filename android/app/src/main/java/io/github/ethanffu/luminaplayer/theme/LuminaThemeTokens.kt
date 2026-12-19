package io.github.ethanffu.luminaplayer.theme

import java.util.Locale

/** 8-bit RGBA/ARGB colour matching Prism's `theme_tokens.tsv` byte columns. */
data class ArgbColor(val r: Int, val g: Int, val b: Int, val a: Int = 255) {
    val intValue: Int
        get() = ((a and 0xFF) shl 24) or ((r and 0xFF) shl 16) or ((g and 0xFF) shl 8) or (b and 0xFF)

    fun hexRgb(): String = String.format(Locale.US, "#%02X%02X%02X", r and 0xFF, g and 0xFF, b and 0xFF)
}

/** User-selectable appearance mode matching core `AppThemeMode`. */
enum class ThemeMode(val storageKey: String, val labelKey: String) {
    SYSTEM("system", "SettingsThemeSystem"),
    DARK("dark", "SettingsThemeDark"),
    LIGHT("light", "SettingsThemeLight");

    companion object {
        fun fromStorage(value: String?): ThemeMode {
            val normalized = value?.trim()?.lowercase(Locale.US)
            return entries.firstOrNull { it.storageKey == normalized } ?: SYSTEM
        }
    }
}

/**
 * Six accent palettes matching Prism's `theme_tokens.tsv` accent variants and
 * core `AccentColor` ids. Values are the RGBA byte columns from the shared
 * token export.
 */
enum class AccentPalette(
    val storageKey: String,
    val labelKey: String,
    val base: ArgbColor,
    val softBg: ArgbColor,
    val border: ArgbColor,
    val solid: ArgbColor,
    val solidHover: ArgbColor,
) {
    SKY(
        "sky",
        "AccentSky",
        ArgbColor(96, 177, 251, 255),
        ArgbColor(96, 177, 251, 56),
        ArgbColor(96, 177, 251, 140),
        ArgbColor(29, 121, 205, 230),
        ArgbColor(49, 144, 232, 255),
    ),
    VIOLET(
        "violet",
        "AccentViolet",
        ArgbColor(170, 110, 247, 255),
        ArgbColor(170, 110, 247, 56),
        ArgbColor(170, 110, 247, 140),
        ArgbColor(107, 34, 201, 230),
        ArgbColor(130, 53, 227, 255),
    ),
    EMERALD(
        "emerald",
        "AccentEmerald",
        ArgbColor(76, 240, 161, 255),
        ArgbColor(76, 240, 161, 56),
        ArgbColor(76, 240, 161, 140),
        ArgbColor(39, 196, 120, 230),
        ArgbColor(58, 222, 144, 255),
    ),
    AMBER(
        "amber",
        "AccentAmber",
        ArgbColor(251, 195, 86, 255),
        ArgbColor(251, 195, 86, 56),
        ArgbColor(251, 195, 86, 140),
        ArgbColor(205, 145, 29, 230),
        ArgbColor(232, 170, 49, 255),
    ),
    ROSE(
        "rose",
        "AccentRose",
        ArgbColor(244, 108, 157, 255),
        ArgbColor(244, 108, 157, 56),
        ArgbColor(244, 108, 157, 140),
        ArgbColor(197, 38, 95, 230),
        ArgbColor(223, 57, 117, 255),
    ),
    CORAL(
        "coral",
        "AccentCoral",
        ArgbColor(247, 131, 95, 255),
        ArgbColor(247, 131, 95, 56),
        ArgbColor(247, 131, 95, 140),
        ArgbColor(201, 74, 34, 230),
        ArgbColor(227, 95, 53, 255),
    );

    companion object {
        fun fromStorage(value: String?): AccentPalette {
            val normalized = value?.trim()?.lowercase(Locale.US)
            return entries.firstOrNull { it.storageKey == normalized } ?: SKY
        }
    }
}

/** HUD/surface tokens from Prism's `theme_tokens.tsv` (dark and light variants). */
data class SurfaceTokens(
    val hover: ArgbColor,
    val hudPanelBg: ArgbColor,
    val menuBg: ArgbColor,
    val modalBg: ArgbColor,
    val osdBg: ArgbColor,
    val statsBg: ArgbColor,
)

object LuminaThemeTokens {
    val darkSurface = SurfaceTokens(
        hover = ArgbColor(255, 255, 255, 31),
        hudPanelBg = ArgbColor(17, 18, 24, 217),
        menuBg = ArgbColor(18, 18, 23, 217),
        modalBg = ArgbColor(19, 20, 27, 217),
        osdBg = ArgbColor(15, 15, 15, 217),
        statsBg = ArgbColor(15, 15, 21, 217),
    )

    val lightSurface = SurfaceTokens(
        hover = ArgbColor(0, 0, 0, 20),
        hudPanelBg = ArgbColor(21, 22, 30, 217),
        menuBg = ArgbColor(22, 23, 29, 217),
        modalBg = ArgbColor(24, 24, 33, 217),
        osdBg = ArgbColor(15, 15, 15, 217),
        statsBg = ArgbColor(19, 20, 27, 217),
    )

    val textPrimary = ArgbColor(255, 255, 255, 230)
    val textMuted = ArgbColor(255, 255, 255, 140)
    val textOnAccent = ArgbColor(255, 255, 255, 255)

    fun isDark(mode: ThemeMode, systemDark: Boolean): Boolean = when (mode) {
        ThemeMode.DARK -> true
        ThemeMode.LIGHT -> false
        ThemeMode.SYSTEM -> systemDark
    }

    fun surface(mode: ThemeMode, systemDark: Boolean): SurfaceTokens =
        if (isDark(mode, systemDark)) darkSurface else lightSurface
}
