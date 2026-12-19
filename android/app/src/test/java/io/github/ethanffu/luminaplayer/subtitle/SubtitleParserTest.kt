package io.github.ethanffu.luminaplayer.subtitle

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SubtitleParserTest {
    @Test
    fun parsesSrtCuesAndActiveLookup() {
        val content = """
            1
            00:00:01,000 --> 00:00:03,500
            Hello
            world

            2
            00:00:04,250 --> 00:00:06,000
            Second <i>cue</i>
        """.trimIndent()
        val document = SubtitleParser.parseByExtension("movie.en.srt", content)
        assertEquals(SubtitleFormat.SRT, document.format)
        assertEquals(2, document.cues.size)
        assertEquals(1000L, document.cues[0].startMs)
        assertEquals(3500L, document.cues[0].endMs)
        assertEquals("Hello\nworld", document.cues[0].text)
        assertEquals("Second <i>cue</i>", document.cues[1].text)
        assertEquals("Hello\nworld", document.activeCueAt(2000L)?.text)
        assertEquals("Second <i>cue</i>", document.activeCueAt(5000L)?.text)
        assertEquals(null, document.activeCueAt(7000L))
        assertTrue(document.isValid())
    }

    @Test
    fun parsesWebVttHeaderSettingsNotesAndShortTimestamps() {
        val content = """
            WEBVTT

            NOTE ignored block
            no cues here

            intro
            00:01.000 --> 00:02.500 align:center
            First line

            00:00:03.000 --> 00:00:04.000
            <v Speaker>Second cue</v>
        """.trimIndent()
        val document = SubtitleParser.parse(content, SubtitleFormat.VTT)
        assertEquals(SubtitleFormat.VTT, document.format)
        assertEquals(2, document.cues.size)
        assertEquals(1000L, document.cues[0].startMs)
        assertEquals(2500L, document.cues[0].endMs)
        assertEquals("First line", document.cues[0].text)
        assertEquals(3000L, document.cues[1].startMs)
        assertEquals("Second cue", document.cues[1].text)
        assertEquals(SubtitleFormat.VTT, SubtitleParser.detectFormat(null, content))
    }

    @Test
    fun parsesAssAndSsaDialogueWithFormatOrderAndOverrides() {
        val content = """
            [Script Info]
            Title: Demo

            [Events]
            Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
            Dialogue: 0,0:00:01.00,0:00:03.25,Default,,0,0,0,,{\an8}Top line\Nsecond line
            Dialogue: 0,0:00:04.50,0:00:05.00,Default,,0,0,0,,Hello, comma
        """.trimIndent()
        val ass = SubtitleParser.parse(content, SubtitleFormat.ASS)
        assertEquals(SubtitleFormat.ASS, ass.format)
        assertEquals(2, ass.cues.size)
        assertEquals(1000L, ass.cues[0].startMs)
        assertEquals(3250L, ass.cues[0].endMs)
        assertEquals("Top line\nsecond line", ass.cues[0].text)
        assertEquals("Hello, comma", ass.cues[1].text)

        val ssa = SubtitleParser.parseByExtension("movie.ssa", content)
        assertEquals(SubtitleFormat.SSA, ssa.format)
        assertEquals(2, ssa.cues.size)
    }

    @Test
    fun malformedAndUnsupportedContentReturnsSafeEmptyDocument() {
        val malformed = SubtitleParser.parse("not a subtitle file at all", SubtitleFormat.SRT)
        assertTrue(malformed.cues.isEmpty())
        assertFalse(malformed.isValid())
        assertTrue(malformed.warnings.isNotEmpty())

        val unsupported = SubtitleParser.parse("binary-ish", SubtitleFormat.OTHER)
        assertEquals(SubtitleFormat.OTHER, unsupported.format)
        assertTrue(unsupported.cues.isEmpty())
        assertTrue(unsupported.warnings.isNotEmpty())

        val bomAndCrlf = "\uFEFF1\r\n00:00:00,500 --> 00:00:01,500\r\nCue\r\n"
        val parsed = SubtitleParser.parseByExtension("bom.srt", bomAndCrlf)
        assertNotNull(parsed.cues.firstOrNull())
        assertEquals(500L, parsed.cues[0].startMs)
        assertEquals("Cue", parsed.cues[0].text)
    }

    @Test
    fun detectFormatUsesExtensionThenContentHeaders() {
        assertEquals(SubtitleFormat.SRT, SubtitleParser.detectFormat("a.srt", "ignored"))
        assertEquals(SubtitleFormat.VTT, SubtitleParser.detectFormat("a.vtt", "ignored"))
        assertEquals(SubtitleFormat.ASS, SubtitleParser.detectFormat("a.ass", "ignored"))
        assertEquals(SubtitleFormat.SSA, SubtitleParser.detectFormat("a.ssa", "ignored"))
        assertEquals(SubtitleFormat.VTT, SubtitleParser.detectFormat(null, "WEBVTT\n\n"))
        assertEquals(
            SubtitleFormat.ASS,
            SubtitleParser.detectFormat(null, "[Script Info]\n[Events]\n"),
        )
        assertEquals(
            SubtitleFormat.SRT,
            SubtitleParser.detectFormat(null, "1\n00:00:01,000 --> 00:00:02,000\nHi"),
        )
        assertEquals(SubtitleFormat.OTHER, SubtitleParser.detectFormat("readme.txt", "plain"))
        assertEquals(SubtitleFormat.OTHER, SubtitleFormat.fromWireId("bogus"))
        assertEquals(SubtitleFormat.VTT, SubtitleFormat.fromWireId("webvtt"))
        assertEquals("text/vtt", SubtitleFormat.VTT.mimeType)
        assertEquals(listOf("srt"), SubtitleFormat.SRT.extensions)
    }
}
