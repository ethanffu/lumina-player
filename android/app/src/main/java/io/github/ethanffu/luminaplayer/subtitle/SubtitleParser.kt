package io.github.ethanffu.luminaplayer.subtitle

import java.util.Locale

/** Subtitle container/format identifiers matching the shared mobile contract. */
enum class SubtitleFormat(
    val wireId: String,
    val extensions: List<String>,
    val mimeType: String,
) {
    SRT("srt", listOf("srt"), "application/x-subrip"),
    VTT("web_vtt", listOf("vtt"), "text/vtt"),
    ASS("ass", listOf("ass"), "text/x-ssa"),
    SSA("ssa", listOf("ssa"), "text/x-ssa"),
    OTHER("other", emptyList(), "text/plain");

    companion object {
        fun fromExtension(extensionOrName: String?): SubtitleFormat? {
            val cleaned = extensionOrName?.trim()?.lowercase(Locale.US).orEmpty().substringAfterLast('.')
            return entries.firstOrNull { format -> format.extensions.any { it == cleaned } }
        }

        fun fromWireId(value: String?): SubtitleFormat {
            val normalized = value?.trim()?.lowercase(Locale.US).orEmpty()
            return entries.firstOrNull { it.wireId == normalized }
                ?: when (normalized) {
                    "srt", "subrip" -> SRT
                    "ass" -> ASS
                    "ssa" -> SSA
                    "web_vtt", "webvtt", "vtt" -> VTT
                    else -> OTHER
                }
        }
    }
}

data class SubtitleCue(
    val startMs: Long,
    val endMs: Long,
    val text: String,
)

data class SubtitleDocument(
    val format: SubtitleFormat,
    val cues: List<SubtitleCue>,
    val warnings: List<String> = emptyList(),
) {
    fun activeCueAt(positionMs: Long): SubtitleCue? =
        cues.firstOrNull { positionMs >= it.startMs && positionMs < it.endMs }

    fun isValid(): Boolean = cues.isNotEmpty()
}

/**
 * Pure-Kotlin SRT/WebVTT/ASS/SSA parser used by the Android shell for external
 * subtitle validation, track metadata and tests (Media3 still performs playback
 * rendering through `SubtitleConfiguration`).
 */
object SubtitleParser {
    fun detectFormat(fileName: String?, content: String): SubtitleFormat {
        SubtitleFormat.fromExtension(fileName)?.let { return it }
        val trimmed = content.removePrefix("\uFEFF").trimStart()
        val upper = trimmed.take(64).uppercase(Locale.US)
        if (upper.startsWith("WEBVTT")) return SubtitleFormat.VTT
        if (trimmed.contains("[Events]") || trimmed.contains("[Script Info]") ||
            Regex("(?m)^Dialogue:").containsMatchIn(trimmed)
        ) {
            return SubtitleFormat.ASS
        }
        if (Regex("(?m)^\\d{1,2}:\\d{2}:\\d{2},\\d{1,3}\\s*-->").containsMatchIn(trimmed)) {
            return SubtitleFormat.SRT
        }
        if (Regex("(?m)^(\\d{1,2}:)?\\d{2}:\\d{2}\\.\\d{1,3}\\s*-->").containsMatchIn(trimmed)) {
            return SubtitleFormat.VTT
        }
        return SubtitleFormat.OTHER
    }

    fun parseByExtension(fileName: String?, content: String): SubtitleDocument {
        val format = SubtitleFormat.fromExtension(fileName) ?: detectFormat(fileName, content)
        return parse(content, format)
    }

    fun parse(content: String, format: SubtitleFormat? = null): SubtitleDocument {
        val normalized = normalize(content)
        val effectiveFormat = format ?: detectFormat(null, normalized)
        val warnings = mutableListOf<String>()
        val cues = when (effectiveFormat) {
            SubtitleFormat.SRT -> parseSrt(normalized, warnings)
            SubtitleFormat.VTT -> parseVtt(normalized, warnings)
            SubtitleFormat.ASS, SubtitleFormat.SSA -> parseAss(normalized, warnings)
            SubtitleFormat.OTHER -> {
                warnings.add("unsupported subtitle format")
                emptyList()
            }
        }
        return SubtitleDocument(
            format = effectiveFormat,
            cues = cues.sortedBy { it.startMs },
            warnings = warnings,
        )
    }

    private fun normalize(content: String): String =
        content.removePrefix("\uFEFF").replace("\r\n", "\n").replace('\r', '\n')

    private fun parseTimestamp(raw: String): Long? {
        val text = raw.trim().replace(',', '.')
        if (text.isEmpty()) return null
        val colonParts = text.split(':')
        if (colonParts.size !in 2..3) return null
        val secondPart = colonParts.last()
        val secondPieces = secondPart.split('.')
        if (secondPieces.size > 2) return null
        val seconds = secondPieces[0].toLongOrNull() ?: return null
        val millis = if (secondPieces.size == 2) {
            secondPieces[1].padEnd(3, '0').take(3).toLongOrNull() ?: return null
        } else {
            0L
        }
        val minutes = if (colonParts.size == 3) colonParts[1].toLongOrNull() ?: return null else colonParts[0].toLongOrNull() ?: return null
        val hours = if (colonParts.size == 3) colonParts[0].toLongOrNull() ?: return null else 0L
        if (hours < 0 || minutes !in 0..59 || seconds !in 0..59) return null
        return ((hours * 3600L + minutes * 60L + seconds) * 1000L) + millis
    }

    private fun parseSrt(normalized: String, warnings: MutableList<String>): List<SubtitleCue> {
        val cues = mutableListOf<SubtitleCue>()
        val blocks = normalized.split(Regex("\\n\\s*\\n"))
        for (block in blocks) {
            val trimmed = block.trim()
            if (trimmed.isEmpty()) continue
            val lines = trimmed.lines()
            val timingIndex = lines.indexOfFirst { it.contains("-->") }
            if (timingIndex < 0) {
                warnings.add("skipped malformed SRT block without timing line")
                continue
            }
            val timing = lines[timingIndex].split("-->")
            if (timing.size < 2) continue
            val start = parseTimestamp(timing[0]) ?: continue
            val endToken = timing[1].trim().split(Regex("\\s+")).firstOrNull() ?: continue
            val end = parseTimestamp(endToken) ?: continue
            if (end <= start) {
                warnings.add("skipped SRT cue with non-positive duration")
                continue
            }
            val text = lines.drop(timingIndex + 1).joinToString("\n").trim()
            if (text.isNotEmpty()) {
                cues.add(SubtitleCue(startMs = start, endMs = end, text = cleanCueText(text)))
            }
        }
        return cues
    }

    private fun parseVtt(normalized: String, warnings: MutableList<String>): List<SubtitleCue> {
        val cues = mutableListOf<SubtitleCue>()
        val body = normalized.lineSequence()
            .dropWhile { it.trim().startsWith("WEBVTT") || it.trim().isEmpty() }
            .joinToString("\n")
        val blocks = body.split(Regex("\\n\\s*\\n"))
        for (block in blocks) {
            val trimmed = block.trim()
            if (trimmed.isEmpty()) continue
            val lines = trimmed.lines()
            val first = lines.first().trim()
            if (first.startsWith("NOTE") || first.startsWith("STYLE") || first.startsWith("REGION")) {
                continue
            }
            val timingIndex = lines.indexOfFirst { it.contains("-->") }
            if (timingIndex < 0) {
                warnings.add("skipped malformed WebVTT block without timing line")
                continue
            }
            val timing = lines[timingIndex].split("-->")
            if (timing.size < 2) continue
            val start = parseTimestamp(timing[0]) ?: continue
            val endToken = timing[1].trim().split(Regex("\\s+")).firstOrNull() ?: continue
            val end = parseTimestamp(endToken) ?: continue
            if (end <= start) continue
            val text = lines.drop(timingIndex + 1).joinToString("\n").trim()
            if (text.isNotEmpty()) {
                val cleaned = cleanVttText(text)
                if (cleaned.isNotEmpty()) {
                    cues.add(SubtitleCue(startMs = start, endMs = end, text = cleaned))
                }
            }
        }
        return cues
    }

    private fun cleanVttText(text: String): String =
        cleanCueText(text.replace(Regex("<[^>]+>"), ""))

    private fun parseAss(normalized: String, warnings: MutableList<String>): List<SubtitleCue> {
        val cues = mutableListOf<SubtitleCue>()
        var inEvents = false
        var startIndex = 1
        var endIndex = 2
        var textIndex = 9
        for (rawLine in normalized.lines()) {
            val line = rawLine.trim()
            if (line.startsWith("[")) {
                inEvents = line.equals("[Events]", ignoreCase = true)
                continue
            }
            if (!inEvents) continue
            if (line.startsWith("Format:", ignoreCase = true)) {
                val fields = line.substringAfter(':').split(',').map { it.trim().lowercase(Locale.US) }
                fields.indexOf("start").takeIf { it >= 0 }?.let { startIndex = it }
                fields.indexOf("end").takeIf { it >= 0 }?.let { endIndex = it }
                fields.indexOf("text").takeIf { it >= 0 }?.let { textIndex = it }
                continue
            }
            if (!line.startsWith("Dialogue:", ignoreCase = true)) continue
            val payload = line.substringAfter(':').trimStart()
            val limit = maxOf(startIndex, endIndex, textIndex) + 1
            val fields = payload.split(',', limit = limit)
            if (fields.size < limit) {
                warnings.add("skipped malformed ASS dialogue line")
                continue
            }
            val start = parseTimestamp(fields[startIndex]) ?: continue
            val end = parseTimestamp(fields[endIndex]) ?: continue
            if (end <= start) continue
            val text = cleanAssText(fields[textIndex])
            if (text.isNotEmpty()) {
                cues.add(SubtitleCue(startMs = start, endMs = end, text = text))
            }
        }
        return cues
    }

    private fun cleanAssText(raw: String): String {
        val stripped = raw.replace(Regex("\\{[^}]*\\}"), "")
        val withNewlines = stripped.replace("\\N", "\n").replace("\\n", "\n").replace("\\h", " ")
        return cleanCueText(withNewlines)
    }

    private fun cleanCueText(text: String): String =
        text.lines().joinToString("\n") { it.trim() }.trim()
}
