package io.github.ethanffu.luminaplayer.subtitle

import kotlin.math.roundToInt
import org.json.JSONObject

enum class SubtitleAlignment(val wireId: String, val labelKey: String) {
    BOTTOM("bottom", "SettingsSubtitlePosition"),
    MIDDLE("middle", "SettingsSubtitlePosition"),
    TOP("top", "SettingsSubtitlePosition");

    companion object {
        fun fromWireId(value: String?): SubtitleAlignment =
            entries.firstOrNull { it.wireId == value?.trim()?.lowercase() } ?: BOTTOM
    }
}

enum class SubtitleStylePreset(val id: String, val labelKey: String) {
    DEFAULT("default", "Default"),
    LARGE("large", "SubtitleScale"),
    HIGH_CONTRAST("high_contrast", "Contrast");

    fun style(): SubtitleStyle = when (this) {
        DEFAULT -> SubtitleStyle()
        LARGE -> SubtitleStyle(
            fontScalePercent = 150.0,
            verticalMarginPercent = 8.0,
        )

        HIGH_CONTRAST -> SubtitleStyle(
            fontScalePercent = 110.0,
            textColorRgb = 0xFFFF00,
            backgroundOpacityPercent = 100.0,
            outlineEnabled = true,
            bold = true,
        )
    }

    companion object {
        fun fromId(value: String?): SubtitleStylePreset =
            entries.firstOrNull { it.id == value?.trim()?.lowercase() } ?: DEFAULT
    }
}

/**
 * Basic Android subtitle styling matching the shared mobile `SubtitleStyle`
 * contract fields (percent-based scale, position/margin, colors, outline,
 * background opacity, bold and alignment).
 */
data class SubtitleStyle(
    val fontScalePercent: Double = 100.0,
    val verticalMarginPercent: Double = 5.0,
    val alignment: SubtitleAlignment = SubtitleAlignment.BOTTOM,
    val textColorRgb: Int = 0xFFFFFF,
    val outlineEnabled: Boolean = false,
    val outlineColorRgb: Int = 0x000000,
    val backgroundOpacityPercent: Double = 50.0,
    val bold: Boolean = false,
) {
    /** Clamp numeric bounds, sanitize non-finite values and mask colors to 24-bit RGB. */
    fun normalized(): SubtitleStyle {
        val scale = if (fontScalePercent.isFinite()) fontScalePercent.coerceIn(50.0, 300.0) else 100.0
        val margin = if (verticalMarginPercent.isFinite()) {
            verticalMarginPercent.coerceIn(0.0, 50.0)
        } else {
            5.0
        }
        val opacity = if (backgroundOpacityPercent.isFinite()) {
            backgroundOpacityPercent.coerceIn(0.0, 100.0)
        } else {
            50.0
        }
        return copy(
            fontScalePercent = round2(scale),
            verticalMarginPercent = round2(margin),
            backgroundOpacityPercent = round2(opacity),
            textColorRgb = textColorRgb and 0xFFFFFF,
            outlineColorRgb = outlineColorRgb and 0xFFFFFF,
        )
    }

    fun isNormalized(): Boolean = normalized() == this

    /** Validation errors for out-of-range values (used by tests/model callers). */
    fun validationErrors(): List<String> {
        val errors = mutableListOf<String>()
        if (!fontScalePercent.isFinite() || fontScalePercent !in 50.0..300.0) {
            errors.add("font_scale_percent")
        }
        if (!verticalMarginPercent.isFinite() || verticalMarginPercent !in 0.0..50.0) {
            errors.add("vertical_margin_percent")
        }
        if (!backgroundOpacityPercent.isFinite() || backgroundOpacityPercent !in 0.0..100.0) {
            errors.add("background_opacity_percent")
        }
        if (textColorRgb !in 0..0xFFFFFF) errors.add("text_color_rgb")
        if (outlineColorRgb !in 0..0xFFFFFF) errors.add("outline_color_rgb")
        return errors
    }

    /** Vertical position percentage (`0` = top, `100` = bottom) derived from margin. */
    fun verticalPositionPercent(): Int = (100.0 - verticalMarginPercent * 2.0).roundToInt().coerceIn(0, 100)

    fun toJson(): String = JSONObject()
        .put("font_scale_percent", fontScalePercent)
        .put("vertical_margin_percent", verticalMarginPercent)
        .put("alignment", alignment.wireId)
        .put("text_color_rgb", textColorRgb)
        .put("outline_enabled", outlineEnabled)
        .put("outline_color_rgb", outlineColorRgb)
        .put("background_opacity_percent", backgroundOpacityPercent)
        .put("bold", bold)
        .toString()

    companion object {
        fun fromPreset(preset: SubtitleStylePreset): SubtitleStyle = preset.style()

        fun fromJson(raw: String?): SubtitleStyle {
            if (raw.isNullOrBlank()) return SubtitleStyle()
            return try {
                val obj = JSONObject(raw)
                SubtitleStyle(
                    fontScalePercent = obj.optDouble("font_scale_percent", 100.0),
                    verticalMarginPercent = obj.optDouble("vertical_margin_percent", 5.0),
                    alignment = SubtitleAlignment.fromWireId(obj.optString("alignment", "bottom")),
                    textColorRgb = obj.optInt("text_color_rgb", 0xFFFFFF),
                    outlineEnabled = obj.optBoolean("outline_enabled", false),
                    outlineColorRgb = obj.optInt("outline_color_rgb", 0x000000),
                    backgroundOpacityPercent = obj.optDouble("background_opacity_percent", 50.0),
                    bold = obj.optBoolean("bold", false),
                ).normalized()
            } catch (_: Throwable) {
                SubtitleStyle()
            }
        }

        private fun round2(value: Double): Double = (value * 100.0).roundToInt() / 100.0
    }
}
