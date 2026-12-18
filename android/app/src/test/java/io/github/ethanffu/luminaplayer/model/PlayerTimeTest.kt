package io.github.ethanffu.luminaplayer.model

import org.junit.Assert.assertEquals
import org.junit.Test

class PlayerTimeTest {
    @Test
    fun formatTimeHandlesMinutesHoursAndInvalidValues() {
        assertEquals("00:00", PlayerTime.formatTime(0.0))
        assertEquals("00:00", PlayerTime.formatTime(-5.0))
        assertEquals("00:00", PlayerTime.formatTime(Double.NaN))
        assertEquals("01:05", PlayerTime.formatTime(65.9))
        assertEquals("01:01:01", PlayerTime.formatTime(3661.0))
        assertEquals("12:34:56", PlayerTime.formatTime(45296.0))
    }

    @Test
    fun formatSpeedNumberMatchesCoreStyle() {
        assertEquals("1.0", PlayerTime.formatSpeedNumber(1.0))
        assertEquals("1.25", PlayerTime.formatSpeedNumber(1.25))
        assertEquals("0.5", PlayerTime.formatSpeedNumber(0.5))
        assertEquals("2.0", PlayerTime.formatSpeedNumber(2.0))
        assertEquals("1.0", PlayerTime.formatSpeedNumber(Double.NaN))
    }

    @Test
    fun clampVolumePercentSanitizesAndRounds() {
        assertEquals(0, PlayerTime.clampVolumePercent(-10.0))
        assertEquals(100, PlayerTime.clampVolumePercent(130.0))
        assertEquals(100, PlayerTime.clampVolumePercent(Double.POSITIVE_INFINITY))
        assertEquals(73, PlayerTime.clampVolumePercent(72.6))
    }
}
