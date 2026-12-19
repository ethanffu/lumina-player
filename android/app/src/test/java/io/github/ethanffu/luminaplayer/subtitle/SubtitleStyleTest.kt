package io.github.ethanffu.luminaplayer.subtitle

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class SubtitleStyleTest {
    @Test
    fun defaultAndPresetsMatchSharedMobileContract() {
        val default = SubtitleStyle()
        assertEquals(100.0, default.fontScalePercent, 0.0001)
        assertEquals(5.0, default.verticalMarginPercent, 0.0001)
        assertEquals(SubtitleAlignment.BOTTOM, default.alignment)
        assertEquals(0xFFFFFF, default.textColorRgb)
        assertEquals(50.0, default.backgroundOpacityPercent, 0.0001)
        assertFalse(default.outlineEnabled)
        assertFalse(default.bold)
        assertTrue(default.validationErrors().isEmpty())

        val large = SubtitleStyle.fromPreset(SubtitleStylePreset.LARGE)
        assertEquals(150.0, large.fontScalePercent, 0.0001)
        assertEquals(8.0, large.verticalMarginPercent, 0.0001)

        val highContrast = SubtitleStyle.fromPreset(SubtitleStylePreset.HIGH_CONTRAST)
        assertEquals(0xFFFF00, highContrast.textColorRgb)
        assertEquals(100.0, highContrast.backgroundOpacityPercent, 0.0001)
        assertTrue(highContrast.outlineEnabled)
        assertTrue(highContrast.bold)
    }

    @Test
    fun normalizationClampsRangesAndMasksColors() {
        val style = SubtitleStyle(
            fontScalePercent = Double.NaN,
            verticalMarginPercent = 99.0,
            alignment = SubtitleAlignment.TOP,
            textColorRgb = 0x1A_FFFFFF,
            outlineEnabled = true,
            outlineColorRgb = -1,
            backgroundOpacityPercent = -2.0,
            bold = true,
        )
        assertTrue(style.validationErrors().isNotEmpty())
        val normalized = style.normalized()
        assertEquals(100.0, normalized.fontScalePercent, 0.0001)
        assertEquals(50.0, normalized.verticalMarginPercent, 0.0001)
        assertEquals(0xFFFFFF, normalized.textColorRgb)
        assertEquals(0xFFFFFF, normalized.outlineColorRgb)
        assertEquals(0.0, normalized.backgroundOpacityPercent, 0.0001)
        assertTrue(normalized.isNormalized())
        assertEquals(0, normalized.verticalPositionPercent())

        val min = SubtitleStyle(fontScalePercent = 1.0, verticalMarginPercent = -4.0).normalized()
        assertEquals(50.0, min.fontScalePercent, 0.0001)
        assertEquals(0.0, min.verticalMarginPercent, 0.0001)
        val max = SubtitleStyle(fontScalePercent = 999.0, backgroundOpacityPercent = 999.0).normalized()
        assertEquals(300.0, max.fontScalePercent, 0.0001)
        assertEquals(100.0, max.backgroundOpacityPercent, 0.0001)
    }

    @Test
    fun jsonRoundTripPersistsAllStyleFieldsAndFallsBackSafely() {
        val style = SubtitleStyle(
            fontScalePercent = 135.0,
            verticalMarginPercent = 12.5,
            alignment = SubtitleAlignment.MIDDLE,
            textColorRgb = 0x00FFFF,
            outlineEnabled = true,
            outlineColorRgb = 0x112233,
            backgroundOpacityPercent = 70.0,
            bold = true,
        )
        val restored = SubtitleStyle.fromJson(style.toJson())
        assertEquals(style, restored)
        assertEquals(style, SubtitleStyle.fromJson(style.toJson()).normalized())
        assertEquals(SubtitleStyle(), SubtitleStyle.fromJson(null))
        assertEquals(SubtitleStyle(), SubtitleStyle.fromJson("not-json"))
        assertEquals(SubtitleStylePreset.LARGE, SubtitleStylePreset.fromId("large"))
        assertEquals(SubtitleStylePreset.DEFAULT, SubtitleStylePreset.fromId("bogus"))
        assertEquals(SubtitleAlignment.TOP, SubtitleAlignment.fromWireId("top"))
        assertEquals(SubtitleAlignment.BOTTOM, SubtitleAlignment.fromWireId(null))
    }
}
