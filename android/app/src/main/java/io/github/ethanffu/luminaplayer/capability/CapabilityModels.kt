package io.github.ethanffu.luminaplayer.capability

/**
 * Fixed owner-approved mobile exemption deny flags mirrored from the W0
 * `lumina_mobile_core::p2p3_capabilities::UiExemptFeature` contract.
 *
 * These three ids are never part of the 35 `ParityFeature` flags and are
 * structurally unsupported on Android: parsing always coerces `supported` to
 * `false`.
 */
object AndroidExemptions {
    const val GLSL_SHADERS_MPV_FILTERS = "glsl_shaders_mpv_filters"
    const val YTDLP_STREAM_RESOLUTION = "ytdlp_stream_resolution"
    const val FFMPEG_CLI_DEPENDENT_FEATURES = "ffmpeg_cli_dependent_features"

    val orderedIds: List<String> = listOf(
        GLSL_SHADERS_MPV_FILTERS,
        YTDLP_STREAM_RESOLUTION,
        FFMPEG_CLI_DEPENDENT_FEATURES,
    )

    fun normalizeId(raw: String): String = when (raw.trim()) {
        GLSL_SHADERS_MPV_FILTERS, "glslShadersMpvFilters", "glslShaders", "mpvFilters" ->
            GLSL_SHADERS_MPV_FILTERS

        YTDLP_STREAM_RESOLUTION, "ytdlpStreamResolution", "ytdlp", "ytDlpStreamResolution" ->
            YTDLP_STREAM_RESOLUTION

        FFMPEG_CLI_DEPENDENT_FEATURES, "ffmpegCliDependentFeatures", "ffmpegCli", "ffmpegExport" ->
            FFMPEG_CLI_DEPENDENT_FEATURES

        else -> raw.trim()
    }

    fun defaultReason(id: String): String = when (normalizeId(id)) {
        GLSL_SHADERS_MPV_FILTERS ->
            "owner-approved mobile exemption: mpv/GLSL filter graph is not available on mobile backends (debanding, motion interpolation and libmpv filter graphs)"

        YTDLP_STREAM_RESOLUTION ->
            "owner-approved mobile exemption: external yt-dlp CLI is unavailable in the mobile sandbox; direct HTTP/HTTPS/HLS playback must still work without yt-dlp"

        FFMPEG_CLI_DEPENDENT_FEATURES ->
            "owner-approved mobile exemption: external ffmpeg CLI is unavailable in the mobile sandbox (clip/GIF/WebP export, contact sheets, subtitle burn-in and embedded transcript extraction)"

        else -> "owner-approved mobile exemption: unavailable on this platform"
    }

    fun defaultReasonKey(id: String): String = when (normalizeId(id)) {
        GLSL_SHADERS_MPV_FILTERS -> "mobile.exempt.glsl_shaders_mpv_filters"
        YTDLP_STREAM_RESOLUTION -> "mobile.exempt.ytdlp_stream_resolution"
        FFMPEG_CLI_DEPENDENT_FEATURES -> "mobile.exempt.ffmpeg_cli_dependent_features"
        else -> "mobile.capability.unsupported"
    }

    val defaults: Map<String, ExemptionState> = orderedIds.associateWith { id ->
        ExemptionState(
            id = id,
            supported = false,
            reason = defaultReason(id),
            reasonKey = defaultReasonKey(id),
        )
    }
}

/** Wire/UI state of one fixed exemption; [supported] is always `false`. */
data class ExemptionState(
    val id: String,
    val supported: Boolean = false,
    val reason: String = "",
    val reasonKey: String = "",
)

/** Prism i18n catalog Key ids used to render an exemption's disabled explained UI. */
data class ExemptionCopy(
    val titleKey: String,
    val unavailableKey: String,
    val hintKey: String,
)

/** One per-group explicit degradation decision (disable/hide/explain). */
data class DegradeDecisionState(
    val shell: String = "android_kotlin",
    val group: String,
    val supported: Boolean,
    val action: String? = null,
    val reason: String? = null,
    val reasonKey: String? = null,
    val exemption: String? = null,
)

/**
 * Android shell capability projection consumed by Compose.
 *
 * Combines the existing T2 `PlaybackCapabilities` features/bounds with the W0
 * 35-flag `parityCapabilities` model, legacy `p2Capabilities` aliases, fixed
 * exemptions and explicit degradation decisions. Missing fields default
 * conservatively (all off/false, exemptions disabled).
 */
data class CapabilityState(
    val features: List<String> = emptyList(),
    val unknownFeatures: List<String> = emptyList(),
    val hwdecModes: List<String> = emptyList(),
    val volumeMin: Double = 0.0,
    val volumeMax: Double = 100.0,
    val speedMin: Double = 0.25,
    val speedMax: Double = 4.0,
    val revision: Int = 0,
    val parityFeatures: List<String> = emptyList(),
    val p2Platform: Map<String, Boolean> = emptyMap(),
    val exemptions: Map<String, ExemptionState> = AndroidExemptions.defaults,
    val degradeDecisions: List<DegradeDecisionState> = emptyList(),
) {
    fun supports(feature: String): Boolean = features.contains(feature)
    fun paritySupports(feature: String): Boolean = parityFeatures.contains(feature)
    fun p2Supports(key: String): Boolean = p2Platform[key] == true

    fun exemption(rawId: String): ExemptionState {
        val id = AndroidExemptions.normalizeId(rawId)
        val parsed = exemptions[id]
        val base = parsed ?: AndroidExemptions.defaults[id]
        return (base ?: ExemptionState(id)).copy(
            id = id,
            supported = false,
            reason = base?.reason?.takeIf { it.isNotBlank() } ?: AndroidExemptions.defaultReason(id),
            reasonKey = base?.reasonKey?.takeIf { it.isNotBlank() }
                ?: AndroidExemptions.defaultReasonKey(id),
        )
    }

    fun degradeDecision(group: String): DegradeDecisionState? =
        degradeDecisions.firstOrNull { it.group == group }

    fun unsupportedDecisions(): List<DegradeDecisionState> =
        degradeDecisions.filter { !it.supported }

    fun exemptionCopy(rawId: String): ExemptionCopy = when (AndroidExemptions.normalizeId(rawId)) {
        AndroidExemptions.GLSL_SHADERS_MPV_FILTERS -> ExemptionCopy(
            titleKey = "ExemptShadersTitle",
            unavailableKey = "ExemptShadersUnavailable",
            hintKey = "ExemptShadersHint",
        )

        AndroidExemptions.YTDLP_STREAM_RESOLUTION -> ExemptionCopy(
            titleKey = "ExemptYtdlpTitle",
            unavailableKey = "ExemptYtdlpUnavailable",
            hintKey = "ExemptYtdlpHint",
        )

        AndroidExemptions.FFMPEG_CLI_DEPENDENT_FEATURES -> ExemptionCopy(
            titleKey = "ExemptFfmpegTitle",
            unavailableKey = "ExemptFfmpegUnavailable",
            hintKey = "ExemptFfmpegHint",
        )

        else -> ExemptionCopy(
            titleKey = "ExemptActionUnavailable",
            unavailableKey = "ExemptActionUnavailable",
            hintKey = "ExemptExplanationHint",
        )
    }
}
