//! Pure-Rust policy for the macOS VideoToolbox / Metal EDR renderer.
//!
//! This module contains every platform-independent decision used by
//! `lumina-backend-mpv`'s `renderer_macos.rs`:
//!
//! * HDR mode negotiation (`SDR` / `HDR10` / `HLG`) from the configured
//!   preference, source color metadata and display EDR capabilities.
//! * Tone-map fallback when EDR, Metal, the native renderer path or the
//!   requested transfer function is unavailable.
//! * Pixel-format and color-space mapping (P010 / BGRA8 source surfaces,
//!   IOSurface fourccs, Metal pixel formats, CoreAnimation colorspace names and
//!   mpv color options).
//! * Honest capability and `lumina_core::ParityFeature` reporting: `Hdr` is
//!   declared only when the native Metal/EDR path is actually implemented and
//!   its output requirements are met; it is never derived from `ToneMapping`.
//! * Mapping of MediaToolbox/CoreVideo/IOSurface/libmpv render failures into
//!   clean, non-fatal error strings and fallback decisions.
//!
//! The module uses only `std` and the pure data types from `lumina_core`, so
//! it compiles and is unit-tested on Windows, Linux and macOS hosts. None of
//! the real-Mac runtime behavior (HDR presentation, VideoToolbox 10-bit decode,
//! IOSurface/Metal texture handoff, `CAMetalLayer` EDR metadata) is verified by
//! these host tests; see `docs/MACOS.md` for the explicit UNVERIFIED notes.

use lumina_core::{ParityCapabilities, ParityFeature, ToneMappingMode};

/// Environment variable selecting the macOS HDR preference.
pub const ENV_HDR_PREFERENCE: &str = "LUMINA_MACOS_HDR";

/// `MTLPixelFormatBGRA8Unorm` raw value from `MTLPixelFormat.h`.
pub const MTL_PIXEL_FORMAT_BGRA8_UNORM: u64 = 80;
/// `MTLPixelFormatRGBA16Float` raw value from `MTLPixelFormat.h`.
pub const MTL_PIXEL_FORMAT_RGBA16FLOAT: u64 = 115;
/// `MTLPixelFormatBGRA10_XR` raw value from `MTLPixelFormat.h`.
pub const MTL_PIXEL_FORMAT_BGRA10_XR: u64 = 552;
/// `MTLPixelFormatR16Unorm` raw value from `MTLPixelFormat.h` (P010 luma plane).
pub const MTL_PIXEL_FORMAT_R16_UNORM: u64 = 20;
/// `MTLPixelFormatRG16Unorm` raw value from `MTLPixelFormat.h` (P010 chroma plane).
pub const MTL_PIXEL_FORMAT_RG16_UNORM: u64 = 60;

/// `kCVPixelFormatType_420YpCbCr10BiPlanarVideoRange` ("x420").
pub const CV_PIXEL_FORMAT_420_10_BI_PLANAR_VIDEO_RANGE: u32 = 0x7834_3230;
/// `kCVPixelFormatType_420YpCbCr10BiPlanarFullRange` ("xf20").
pub const CV_PIXEL_FORMAT_420_10_BI_PLANAR_FULL_RANGE: u32 = 0x7866_3230;
/// `kCVPixelFormatType_32BGRA` ("BGRA").
pub const CV_PIXEL_FORMAT_32_BGRA: u32 = 0x4247_5241;
/// `kCVPixelFormatType_64RGBAHalf` ("RGhA").
pub const CV_PIXEL_FORMAT_64_RGBA_HALF: u32 = 0x5247_6841;

/// User/configuration preference for the macOS HDR output path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HdrPreference {
    /// Follow the source transfer: SDR stays SDR, PQ uses HDR10, HLG uses HLG.
    #[default]
    Auto,
    /// Force SDR output (HDR sources are tone-mapped to SDR).
    Sdr,
    /// Request HDR10 (PQ) output for HDR sources; fall back to SDR when the
    /// display or renderer cannot present it.
    Hdr10,
    /// Request HLG output for HDR sources; fall back to SDR when the display
    /// or renderer cannot present it.
    Hlg,
    /// Disable the HDR/EDR path entirely (same output as [`Self::Sdr`]).
    Off,
}

impl HdrPreference {
    /// All preferences in menu/log order.
    pub const ALL: [Self; 5] = [Self::Auto, Self::Sdr, Self::Hdr10, Self::Hlg, Self::Off];

    /// Stable lowercase identifier used in config, logs and environment values.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Sdr => "sdr",
            Self::Hdr10 => "hdr10",
            Self::Hlg => "hlg",
            Self::Off => "off",
        }
    }

    /// Whether this preference explicitly disables HDR/EDR output.
    pub const fn forces_sdr(self) -> bool {
        matches!(self, Self::Sdr | Self::Off)
    }
}

/// Parse a `LUMINA_MACOS_HDR` style preference string.
///
/// Accepted values are `auto`, `sdr`, `hdr10` (alias `pq`), `hlg` and `off`,
/// case-insensitively with surrounding whitespace ignored. An empty/absent
/// value resolves to [`HdrPreference::Auto`].
pub fn parse_hdr_preference(raw: &str) -> Result<HdrPreference, RenderErrorCode> {
    let value = raw.trim();
    if value.is_empty() {
        return Ok(HdrPreference::Auto);
    }
    match value.to_ascii_lowercase().as_str() {
        "auto" => Ok(HdrPreference::Auto),
        "sdr" => Ok(HdrPreference::Sdr),
        "hdr10" | "hdr" | "pq" => Ok(HdrPreference::Hdr10),
        "hlg" => Ok(HdrPreference::Hlg),
        "off" | "disabled" => Ok(HdrPreference::Off),
        _ => Err(RenderErrorCode::InvalidHdrPreference),
    }
}

/// Resolve an optional environment value, defaulting to [`HdrPreference::Auto`].
pub fn hdr_preference_from_env_value(
    value: Option<&str>,
) -> Result<HdrPreference, RenderErrorCode> {
    match value {
        Some(raw) => parse_hdr_preference(raw),
        None => Ok(HdrPreference::Auto),
    }
}

/// Source transfer function reported by libmpv color metadata.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TransferFunction {
    /// SDR transfer (BT.709, sRGB, gamma 2.2/2.8, BT.1886).
    Sdr,
    /// Perceptual quantizer / SMPTE ST 2084 (HDR10).
    Pq,
    /// Hybrid Log-Gamma / ARIB STD-B67.
    Hlg,
    /// Missing or unrecognized metadata; treated conservatively as SDR.
    #[default]
    Unknown,
}

impl TransferFunction {
    /// Map libmpv's `video-params/gamma` value.
    pub fn from_mpv_gamma(gamma: Option<&str>) -> Self {
        let Some(gamma) = gamma.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::Unknown;
        };
        match gamma.to_ascii_lowercase().as_str() {
            "pq" | "smpte2084" | "smpte-2084" | "st2084" | "st.2084" => Self::Pq,
            "hlg" | "arib-std-b67" | "arib_std_b67" => Self::Hlg,
            "bt.709" | "bt709" | "srgb" | "gamma22" | "gamma28" | "bt.1886" | "bt1886"
            | "bt.601" | "bt601" | "bt.2020" | "bt2020" => Self::Sdr,
            "unknown" | "auto" => Self::Unknown,
            _ => Self::Unknown,
        }
    }

    /// Stable identifier for diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sdr => "sdr",
            Self::Pq => "pq",
            Self::Hlg => "hlg",
            Self::Unknown => "unknown",
        }
    }

    /// True for the HDR transfer functions (PQ and HLG).
    pub const fn is_hdr(self) -> bool {
        matches!(self, Self::Pq | Self::Hlg)
    }

    /// Natural output mode for this transfer function.
    pub const fn natural_mode(self) -> HdrMode {
        match self {
            Self::Pq => HdrMode::Hdr10,
            Self::Hlg => HdrMode::Hlg,
            Self::Sdr | Self::Unknown => HdrMode::Sdr,
        }
    }
}

/// Source color primaries reported by libmpv.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorPrimaries {
    Bt709,
    Bt2020,
    DisplayP3,
    #[default]
    Unknown,
}

impl ColorPrimaries {
    /// Map libmpv's `video-params/primaries` value.
    pub fn from_mpv_primaries(primaries: Option<&str>) -> Self {
        let Some(primaries) = primaries.map(str::trim).filter(|value| !value.is_empty()) else {
            return Self::Unknown;
        };
        match primaries.to_ascii_lowercase().as_str() {
            "bt.709" | "bt709" => Self::Bt709,
            "bt.2020" | "bt2020" => Self::Bt2020,
            "display-p3" | "displayp3" | "p3" => Self::DisplayP3,
            _ => Self::Unknown,
        }
    }
}

/// Source color range (luma/chroma sample range).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ColorRange {
    /// "tv" / limited range, typical for video.
    #[default]
    Limited,
    /// "pc" / full range.
    Full,
}

impl ColorRange {
    /// Map libmpv's `video-params/color-range` value.
    pub fn from_mpv_range(range: Option<&str>) -> Self {
        match range.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
            Some("pc" | "full" | "jpeg") => Self::Full,
            _ => Self::Limited,
        }
    }
}

/// Pixel format of the decoded/rendered source surface known to the renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum SourcePixelFormat {
    /// 10-bit 4:2:0 biplanar P010 (VideoToolbox copy-back HDR decode).
    P010,
    /// 10-bit 4:2:0 planar YUV (software decode of 10-bit HDR).
    Yuv420p10,
    /// 10-bit packed BGRA (`bgra10` / `BGRA10_XR`-style source).
    Bgra10,
    /// 8-bit NV12.
    Nv12,
    /// 8-bit planar YUV.
    Yuv420p8,
    /// 8-bit BGRA/BGR0 (the shared software renderer baseline).
    Bgra8,
    /// Unknown or unspecified pixel format.
    #[default]
    Unknown,
}

impl SourcePixelFormat {
    /// Infer a source pixel format from libmpv's `video-params/pixelformat`.
    pub fn from_mpv_pixel_format(pixel_format: Option<&str>) -> Self {
        let Some(pixel_format) = pixel_format
            .map(str::trim)
            .filter(|value| !value.is_empty())
        else {
            return Self::Unknown;
        };
        let lower = pixel_format.to_ascii_lowercase();
        if lower.starts_with("p010") {
            Self::P010
        } else if lower.starts_with("yuv420p10") || lower.starts_with("yuv420p10le") {
            Self::Yuv420p10
        } else if lower.contains("bgra10") || lower.contains("bgr10") || lower.contains("rgb10") {
            Self::Bgra10
        } else if lower.starts_with("nv12") {
            Self::Nv12
        } else if lower.starts_with("yuv420p") || lower == "yuvj420p" {
            Self::Yuv420p8
        } else if lower == "bgra" || lower == "bgr0" || lower == "rgb0" || lower == "rgba" {
            Self::Bgra8
        } else {
            Self::Unknown
        }
    }

    /// Accurate bit depth for known formats; `None` when unknown.
    pub const fn bit_depth(self) -> Option<u8> {
        match self {
            Self::P010 | Self::Yuv420p10 | Self::Bgra10 => Some(10),
            Self::Nv12 | Self::Yuv420p8 | Self::Bgra8 => Some(8),
            Self::Unknown => None,
        }
    }

    /// True when the format carries 10-bit samples.
    pub const fn is_ten_bit(self) -> bool {
        matches!(self.bit_depth(), Some(bits) if bits >= 10)
    }
}

/// Evaluated source color description.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct SourceColorInfo {
    pub transfer: TransferFunction,
    pub primaries: ColorPrimaries,
    pub pixel_format: SourcePixelFormat,
    pub range: ColorRange,
}

impl SourceColorInfo {
    /// Build source info from libmpv color property strings.
    pub fn from_mpv(
        gamma: Option<&str>,
        primaries: Option<&str>,
        pixel_format: Option<&str>,
        color_range: Option<&str>,
    ) -> Self {
        Self {
            transfer: TransferFunction::from_mpv_gamma(gamma),
            primaries: ColorPrimaries::from_mpv_primaries(primaries),
            pixel_format: SourcePixelFormat::from_mpv_pixel_format(pixel_format),
            range: ColorRange::from_mpv_range(color_range),
        }
    }

    /// SDR 8-bit BGRA source (the software baseline/test default).
    pub const fn sdr_bgra8() -> Self {
        Self {
            transfer: TransferFunction::Sdr,
            primaries: ColorPrimaries::Bt709,
            pixel_format: SourcePixelFormat::Bgra8,
            range: ColorRange::Limited,
        }
    }

    /// True when the source uses an HDR transfer function.
    pub const fn is_hdr(self) -> bool {
        self.transfer.is_hdr()
    }

    /// True when the source pixel format is 10-bit.
    pub const fn is_ten_bit(self) -> bool {
        self.pixel_format.is_ten_bit()
    }
}

/// Output transfer mode negotiated for the macOS renderer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HdrMode {
    /// Standard dynamic range (BT.709 / sRGB), tone-mapped if the source is HDR.
    #[default]
    Sdr,
    /// HDR10 / PQ (BT.2020 primaries, SMPTE ST 2084 transfer).
    Hdr10,
    /// HLG (BT.2020 primaries, ARIB STD-B67 transfer).
    Hlg,
}

impl HdrMode {
    /// All output modes in preference order.
    pub const ALL: [Self; 3] = [Self::Sdr, Self::Hdr10, Self::Hlg];

    /// Stable identifier for diagnostics and logs.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Sdr => "sdr",
            Self::Hdr10 => "hdr10",
            Self::Hlg => "hlg",
        }
    }

    /// True for HDR10/HLG EDR output.
    pub const fn is_hdr(self) -> bool {
        !matches!(self, Self::Sdr)
    }

    /// `CAMetalLayer.wantsExtendedDynamicRangeContent` / EDR output required.
    pub const fn wants_edr(self) -> bool {
        self.is_hdr()
    }
}

/// Mac display / layer EDR capabilities probed by the native renderer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DisplayCapabilities {
    /// The display/layer can present extended dynamic range content.
    pub edr_available: bool,
    /// The display accepts HDR10/PQ EDR content.
    pub hdr10_supported: bool,
    /// The display accepts HLG EDR content.
    pub hlg_supported: bool,
    /// A Metal device/queue could be created for IOSurface presentation.
    pub metal_available: bool,
    /// Maximum potential EDR headroom reported by AppKit (1.0 = SDR).
    pub max_edr_headroom: f64,
}

impl Default for DisplayCapabilities {
    fn default() -> Self {
        Self::sdr_only()
    }
}

impl DisplayCapabilities {
    /// No EDR/Metal path available (headless CI, software baseline, old GPU).
    pub const fn sdr_only() -> Self {
        Self {
            edr_available: false,
            hdr10_supported: false,
            hlg_supported: false,
            metal_available: false,
            max_edr_headroom: 1.0,
        }
    }

    /// Metal is present but the display or layer cannot present EDR.
    pub const fn metal_without_edr() -> Self {
        Self {
            edr_available: false,
            hdr10_supported: false,
            hlg_supported: false,
            metal_available: true,
            max_edr_headroom: 1.0,
        }
    }

    /// EDR display supporting HDR10/PQ but not HLG metadata.
    pub const fn edr_hdr10_only() -> Self {
        Self {
            edr_available: true,
            hdr10_supported: true,
            hlg_supported: false,
            metal_available: true,
            max_edr_headroom: 4.0,
        }
    }

    /// EDR display supporting both HDR10/PQ and HLG.
    pub const fn edr_hdr10_hlg() -> Self {
        Self {
            edr_available: true,
            hdr10_supported: true,
            hlg_supported: true,
            metal_available: true,
            max_edr_headroom: 4.0,
        }
    }

    /// EDR display supporting only HLG metadata (unusual, test coverage).
    pub const fn edr_hlg_only() -> Self {
        Self {
            edr_available: true,
            hdr10_supported: false,
            hlg_supported: true,
            metal_available: true,
            max_edr_headroom: 2.0,
        }
    }

    /// Whether this display can present `mode` through EDR/Metal.
    pub fn supports_mode(self, mode: HdrMode) -> bool {
        match mode {
            HdrMode::Sdr => true,
            HdrMode::Hdr10 => self.metal_available && self.edr_available && self.hdr10_supported,
            HdrMode::Hlg => self.metal_available && self.edr_available && self.hlg_supported,
        }
    }
}

/// Compile-time implementation state of the macOS renderer path.
///
/// Capability reporting starts from this explicit declaration rather than
/// inferring HDR from shared `ToneMapping` support. The software baseline keeps
/// tone mapping (libmpv SW path) but reports no HDR/10-bit output. The native
/// `renderer_macos.rs` path reports the implemented Metal/IOSurface/EDR and
/// VideoToolbox 10-bit features.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct RendererImplementation {
    /// Native macOS Metal/IOSurface renderer module is compiled and wired.
    pub native_metal_renderer: bool,
    /// `CAMetalLayer` extended dynamic range output is implemented.
    pub edr_presentation: bool,
    /// `hwdec=videotoolbox-copy` 10-bit P010 decode handling is implemented.
    pub videotoolbox_ten_bit_decode: bool,
    /// HDR10/PQ negotiation and metadata pass-through are implemented.
    pub hdr10_output: bool,
    /// HLG negotiation and metadata pass-through are implemented.
    pub hlg_output: bool,
    /// mpv tone-mapping fallback to SDR is wired.
    pub tone_mapping_fallback: bool,
}

impl RendererImplementation {
    /// Shared software baseline: tone mapping only, no HDR/10-bit output.
    ///
    /// This is the accurate declaration for a software-only macOS build.
    pub const fn software_baseline() -> Self {
        Self {
            native_metal_renderer: false,
            edr_presentation: false,
            videotoolbox_ten_bit_decode: false,
            hdr10_output: false,
            hlg_output: false,
            tone_mapping_fallback: true,
        }
    }

    /// Native macOS renderer path implemented by
    /// `crates/lumina-backend-mpv/src/renderer_macos.rs`.
    ///
    /// Capability reporting from this declaration is compile/implementation
    /// evidence only; real-Mac HDR/EDR/VideoToolbox runtime remains UNVERIFIED.
    pub const fn native_metal_edr() -> Self {
        Self {
            native_metal_renderer: true,
            edr_presentation: true,
            videotoolbox_ten_bit_decode: true,
            hdr10_output: true,
            hlg_output: true,
            tone_mapping_fallback: true,
        }
    }

    /// True when the native renderer can produce EDR HDR output.
    pub const fn supports_native_edr(self) -> bool {
        self.native_metal_renderer && self.edr_presentation
    }

    /// True when any HDR output mode is implemented.
    pub const fn implements_hdr_output(self) -> bool {
        self.supports_native_edr() && (self.hdr10_output || self.hlg_output)
    }
}

/// Honest macOS renderer capability report used for UI/parity negotiation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MacRenderCapabilityReport {
    pub implementation: RendererImplementation,
    /// HDR output is implemented and available through at least one HDR mode.
    pub hdr: bool,
    /// HDR10/PQ output is implemented.
    pub hdr10: bool,
    /// HLG output is implemented.
    pub hlg: bool,
    /// Native EDR presentation is implemented.
    pub edr_output: bool,
    /// Native Metal/IOSurface presentation path is implemented.
    pub metal_gpu_path: bool,
    /// VideoToolbox copy-back 10-bit (P010) decode is implemented.
    pub ten_bit_decode: bool,
    /// 10-bit EDR surface/output path is implemented.
    pub ten_bit_output: bool,
    /// SDR tone-mapping fallback is available.
    pub tone_mapping: bool,
    /// Host-facing parity flags declared for this renderer.
    pub parity: ParityCapabilities,
}

impl MacRenderCapabilityReport {
    /// True when `ParityFeature::Hdr` is declared.
    pub fn declares_parity_hdr(&self) -> bool {
        self.parity.supports(ParityFeature::Hdr)
    }

    /// Stable comma-separated capability summary for logs/PRs.
    pub fn summary(&self) -> String {
        let mut items = Vec::new();
        items.push(if self.hdr { "hdr" } else { "sdr-only" });
        if self.hdr10 {
            items.push("hdr10");
        }
        if self.hlg {
            items.push("hlg");
        }
        if self.edr_output {
            items.push("edr");
        }
        if self.metal_gpu_path {
            items.push("metal");
        }
        if self.ten_bit_decode {
            items.push("10bit-decode");
        }
        if self.ten_bit_output {
            items.push("10bit-output");
        }
        if self.tone_mapping {
            items.push("tone-mapping");
        }
        items.join(",")
    }
}

/// Build the honest capability report for an explicit implementation state.
///
/// Rules enforced here:
/// * `hdr` requires the native Metal/EDR path and at least one implemented HDR
///   output mode; it is never derived from `tone_mapping`.
/// * 10-bit decode and 10-bit output are reported separately so a 10-bit decode
///   fallback does not claim EDR output, and EDR does not claim VideoToolbox
///   decode.
/// * `ToneMapping` parity is declared when mpv tone mapping is available even
///   in the software baseline, while `Hdr` parity stays absent.
pub fn capability_report(implementation: RendererImplementation) -> MacRenderCapabilityReport {
    let native_edr = implementation.supports_native_edr();
    let hdr10 = native_edr && implementation.hdr10_output;
    let hlg = native_edr && implementation.hlg_output;
    let hdr = hdr10 || hlg;
    let ten_bit_decode =
        implementation.native_metal_renderer && implementation.videotoolbox_ten_bit_decode;
    let ten_bit_output = native_edr && (hdr10 || hlg) && implementation.edr_presentation;
    let tone_mapping = implementation.tone_mapping_fallback;

    let mut features = Vec::new();
    if tone_mapping {
        features.push(ParityFeature::ToneMapping);
    }
    if hdr {
        features.push(ParityFeature::Hdr);
    }

    MacRenderCapabilityReport {
        implementation,
        hdr,
        hdr10,
        hlg,
        edr_output: native_edr,
        metal_gpu_path: implementation.native_metal_renderer,
        ten_bit_decode,
        ten_bit_output,
        tone_mapping,
        parity: ParityCapabilities::from_features(features),
    }
}

/// Capability report for an explicit macOS renderer implementation state.
///
/// Callers must pass the implementation that is actually wired and active on
/// the target (for example [`RendererImplementation::software_baseline`] until
/// `renderer_macos.rs` is wired and Metal/EDR setup succeeds, or
/// [`RendererImplementation::native_metal_edr`] only when the native path is
/// compiled, connected and has an EDR presentation layer). No unconditional
/// native declaration is made here; runtime HDR/EDR behavior remains
/// UNVERIFIED on real Mac hardware.
pub fn macos_capability_report(
    implementation: RendererImplementation,
) -> MacRenderCapabilityReport {
    capability_report(implementation)
}

/// Parity flags for an explicit macOS renderer implementation state.
pub fn macos_parity_capabilities(implementation: RendererImplementation) -> ParityCapabilities {
    macos_capability_report(implementation).parity
}

/// Live runtime state that gates which native macOS renderer capabilities are
/// actually active right now.
///
/// The native module is always compiled with the Metal/IOSurface/EDR
/// implementation, but EDR output is only active while an external on-screen
/// `CAMetalLayer` is attached and EDR has not been downgraded; after a fatal
/// target error frame output is disabled entirely. Capability reporting must
/// reflect this state instead of unconditionally declaring the compile-time
/// implementation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RendererRuntimeState {
    /// An external presentation `CAMetalLayer` is currently attached.
    pub presentation_layer_attached: bool,
    /// A recoverable EDR/layer failure downgraded output to SDR/tone-mapped.
    pub edr_downgraded: bool,
    /// A fatal target error disabled frame output for this renderer.
    pub fatal: bool,
}

impl Default for RendererRuntimeState {
    fn default() -> Self {
        Self::detached()
    }
}

impl RendererRuntimeState {
    /// Safe default: internal offscreen layer only, SDR/tone-mapped output.
    pub const fn detached() -> Self {
        Self {
            presentation_layer_attached: false,
            edr_downgraded: false,
            fatal: false,
        }
    }

    /// External presentation layer attached, no downgrade/fatal failure.
    pub const fn attached() -> Self {
        Self {
            presentation_layer_attached: true,
            edr_downgraded: false,
            fatal: false,
        }
    }

    /// External layer attached but EDR downgraded to SDR/tone-mapped output.
    pub const fn downgraded() -> Self {
        Self {
            presentation_layer_attached: true,
            edr_downgraded: true,
            fatal: false,
        }
    }

    /// Fatal target error: frame output is disabled.
    pub const fn fatal() -> Self {
        Self {
            presentation_layer_attached: true,
            edr_downgraded: false,
            fatal: true,
        }
    }
}

/// Derive the implementation state actually active for capability reporting.
///
/// Rules:
/// * A fatal error reports the safe software baseline (no native GPU/HDR
///   claims while frame output is disabled).
/// * EDR presentation/HDR10/HLG require an attached external layer, no EDR
///   downgrade, and a display that reports Metal plus EDR support (with the
///   matching HDR10/HLG metadata support); otherwise those flags are cleared
///   while the native renderer and tone-mapping fallback remain reported.
/// * Capability facts from `base` (for example a software-only build) are
///   never invented: flags are only cleared, not added.
pub fn active_capability_implementation(
    base: RendererImplementation,
    runtime: RendererRuntimeState,
    display: DisplayCapabilities,
) -> RendererImplementation {
    if runtime.fatal {
        return RendererImplementation::software_baseline();
    }
    let edr_active = base.supports_native_edr()
        && runtime.presentation_layer_attached
        && !runtime.edr_downgraded
        && display.metal_available
        && display.edr_available;
    RendererImplementation {
        native_metal_renderer: base.native_metal_renderer,
        edr_presentation: base.edr_presentation && edr_active,
        videotoolbox_ten_bit_decode: base.videotoolbox_ten_bit_decode,
        hdr10_output: base.hdr10_output && edr_active && display.supports_mode(HdrMode::Hdr10),
        hlg_output: base.hlg_output && edr_active && display.supports_mode(HdrMode::Hlg),
        tone_mapping_fallback: base.tone_mapping_fallback,
    }
}

/// Honest capability report for the live renderer state.
///
/// This is the helper used by `MacRenderer::capabilities()` so an unattached
/// layer, EDR downgrade or fatal state never over-reports HDR/EDR/10-bit
/// output. Real-Mac presentation behavior remains UNVERIFIED on host tests.
pub fn runtime_capability_report(
    base: RendererImplementation,
    runtime: RendererRuntimeState,
    display: DisplayCapabilities,
) -> MacRenderCapabilityReport {
    capability_report(active_capability_implementation(base, runtime, display))
}

/// Pure lifecycle state for the macOS presentation layer binding.
///
/// The native presenter keeps an owned offscreen internal `CAMetalLayer` and
/// may temporarily bind a caller-owned external layer. Detaching always clears
/// the external attachment so a released layer pointer can never be used; the
/// native code mirrors the pointer state with this decision state.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct PresentationLayerState {
    external_attached: bool,
}

impl PresentationLayerState {
    /// Start detached (only the owned internal/offscreen layer is active).
    pub const fn new() -> Self {
        Self {
            external_attached: false,
        }
    }

    /// True when an external `CAMetalLayer` is currently attached.
    pub const fn is_external_attached(self) -> bool {
        self.external_attached
    }

    /// Bind an external layer (the caller retains ownership).
    pub fn attach_external(&mut self) {
        self.external_attached = true;
    }

    /// Detach the external layer and return to the owned internal layer.
    pub fn detach(&mut self) {
        self.external_attached = false;
    }

    /// True when a layer pointer can safely be configured: either an external
    /// layer is attached or the renderer owns an internal layer.
    pub const fn has_configured_layer(self, owns_internal_layer: bool) -> bool {
        self.external_attached || owns_internal_layer
    }

    /// True when on-screen EDR presentation may be used (requires an external
    /// layer attachment so readback-only offscreen frames stay SDR).
    pub const fn should_use_edr(self, allow_edr: bool, display_edr_available: bool) -> bool {
        allow_edr && self.external_attached && display_edr_available
    }
}

/// Source surface format requested from mpv/libmpv on macOS.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SourceSurfaceFormat {
    /// 8-bit BGRA surface (SDR baseline, shared software-compatible layout).
    Bgra8,
    /// 10-bit P010 biplanar surface (VideoToolbox copy-back / Metal YUV path).
    P010,
    /// 10-bit packed BGRA XR surface (Metal EDR path).
    Bgra10Xr,
    /// Half-float RGBA IOSurface (tone-mapped/EDR intermediate).
    Rgba16Float,
}

/// Decode copy-back format for the `videotoolbox-copy` 10-bit path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DecodeFormat {
    /// 8-bit BGRA copy-back (`hwdec=auto-safe`/SDR fallback).
    Bgra8,
    /// 10-bit P010 copy-back, limited (video) range.
    P010VideoRange,
    /// 10-bit P010 copy-back, full range.
    P010FullRange,
}

impl DecodeFormat {
    /// True when VideoToolbox copy-back keeps 10-bit P010 samples.
    pub const fn is_ten_bit(self) -> bool {
        matches!(self, Self::P010VideoRange | Self::P010FullRange)
    }

    /// CoreVideo pixel format fourcc for P010; `None` for BGRA8.
    pub const fn cv_pixel_format(self) -> Option<u32> {
        match self {
            Self::Bgra8 => None,
            Self::P010VideoRange => Some(CV_PIXEL_FORMAT_420_10_BI_PLANAR_VIDEO_RANGE),
            Self::P010FullRange => Some(CV_PIXEL_FORMAT_420_10_BI_PLANAR_FULL_RANGE),
        }
    }

    /// Stable diagnostic identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bgra8 => "bgra8",
            Self::P010VideoRange => "p010-video",
            Self::P010FullRange => "p010-full",
        }
    }
}

/// Metal pixel formats used by the IOSurface presentation path.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MetalPixelFormat {
    /// `MTLPixelFormatBGRA8Unorm`
    Bgra8Unorm,
    /// `MTLPixelFormatBGRA10_XR`
    Bgra10Xr,
    /// `MTLPixelFormatRGBA16Float`
    Rgba16Float,
    /// `MTLPixelFormatR16Unorm` (P010 luma)
    R16Unorm,
    /// `MTLPixelFormatRG16Unorm` (P010 chroma)
    Rg16Unorm,
}

impl MetalPixelFormat {
    /// Raw Metal enum value for `MTLPixelFormat`.
    pub const fn raw_value(self) -> u64 {
        match self {
            Self::Bgra8Unorm => MTL_PIXEL_FORMAT_BGRA8_UNORM,
            Self::Bgra10Xr => MTL_PIXEL_FORMAT_BGRA10_XR,
            Self::Rgba16Float => MTL_PIXEL_FORMAT_RGBA16FLOAT,
            Self::R16Unorm => MTL_PIXEL_FORMAT_R16_UNORM,
            Self::Rg16Unorm => MTL_PIXEL_FORMAT_RG16_UNORM,
        }
    }

    /// True for 10-bit or wider EDR-capable formats.
    pub const fn is_hdr_capable(self) -> bool {
        matches!(self, Self::Bgra10Xr | Self::Rgba16Float)
    }
}

/// CoreGraphics color-space name used for the `CAMetalLayer` and drawable.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OutputColorSpace {
    /// `kCGColorSpaceSRGB` (SDR output).
    Srgb,
    /// `kCGColorSpaceITUR_2100_PQ` (HDR10/PQ output).
    Itur2100Pq,
    /// `kCGColorSpaceITUR_2100_HLG` (HLG output).
    Itur2100Hlg,
}

impl OutputColorSpace {
    /// CoreGraphics exported `CFStringRef` symbol name.
    pub const fn cg_constant_name(self) -> &'static str {
        match self {
            Self::Srgb => "kCGColorSpaceSRGB",
            Self::Itur2100Pq => "kCGColorSpaceITUR_2100_PQ",
            Self::Itur2100Hlg => "kCGColorSpaceITUR_2100_HLG",
        }
    }

    /// Stable diagnostic identifier.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Srgb => "srgb",
            Self::Itur2100Pq => "itur-2100-pq",
            Self::Itur2100Hlg => "itur-2100-hlg",
        }
    }
}

/// `CAScreenMetadata`/`CAEDRMetadata` mode applied to the layer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdrMetadataMode {
    /// No EDR metadata (SDR layer).
    None,
    /// HDR10 static metadata (`CAEDRMetadata.HDR10Metadata...`).
    Hdr10 {
        min_luminance: f64,
        max_luminance: f64,
        optical_output_scale: f64,
    },
    /// HLG metadata (`CAEDRMetadata.HLGMetadata`).
    Hlg,
}

/// libmpv color/tone-mapping options derived from the negotiated mode.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MpvColorOptions {
    /// `target-prim` value (`bt.709` or `bt.2020`).
    pub target_prim: &'static str,
    /// `target-trc` value (`bt.709`, `pq` or `hlg`).
    pub target_trc: &'static str,
    /// `tone-mapping` operator used for SDR fallback.
    pub tone_mapping: ToneMappingMode,
    /// `hdr-compute-peak` value.
    pub hdr_compute_peak: &'static str,
    /// `target-colorspace-hint` value (`yes` when passing HDR through).
    pub target_colorspace_hint: &'static str,
}

/// Complete pixel-format/color-space plan for one negotiated output mode.
#[derive(Debug, Clone, PartialEq)]
pub struct PixelFormatPlan {
    /// VideoToolbox copy-back decode format (P010 for HDR 10-bit).
    pub decode: DecodeFormat,
    /// Source/presentation IOSurface format.
    pub surface: SourceSurfaceFormat,
    /// Primary Metal pixel format for the source texture.
    pub metal_source_format: MetalPixelFormat,
    /// Optional second plane format (P010 chroma uses `RG16Unorm`).
    pub metal_source_format_planes: Option<MetalPixelFormat>,
    /// IOSurface/CoreVideo pixel format fourcc for the source surface.
    pub iosurface_format: u32,
    /// `CAMetalLayer` drawable pixel format for EDR/SDR presentation.
    pub layer_pixel_format: MetalPixelFormat,
    /// CoreAnimation/CoreGraphics color-space name for the layer.
    pub color_space: OutputColorSpace,
    /// EDR metadata to apply to the layer.
    pub edr_metadata: EdrMetadataMode,
    /// mpv color options to apply when the plan is active.
    pub mpv: MpvColorOptions,
}

/// Reason for the selected negotiation outcome (human-readable diagnostics).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NegotiationReason {
    /// SDR source, SDR output, no tone mapping needed.
    SourceSdr,
    /// Missing/unknown transfer treated conservatively as SDR.
    UnknownTransferAsSdr,
    /// HDR source passed through to an EDR output mode.
    HdrPassthrough,
    /// Explicit preference requested a different HDR mode than the source.
    ForcedHdrMode,
    /// User/config forced SDR output.
    ForcedSdr,
    /// HDR/EDR preference disabled.
    HdrDisabled,
    /// Native Metal/EDR renderer path is not implemented or unavailable.
    RendererPathUnavailable,
    /// EDR output was disallowed by policy/config/OS.
    EdrDisallowed,
    /// Metal device/queue was unavailable.
    MetalUnavailable,
    /// Display/layer does not offer EDR.
    EdrUnavailable,
    /// HDR10/PQ output is unsupported by this display.
    Hdr10DisplayUnsupported,
    /// HLG output is unsupported by this display.
    HlgDisplayUnsupported,
}

/// Result of the HDR/tone-map fallback decision matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ToneMapDecision {
    /// Output is passed through in its HDR mode without SDR tone mapping.
    Passthrough,
    /// HDR source is tone-mapped to SDR with the configured operator.
    ToneMapToSdr {
        operator: ToneMappingMode,
        reason: NegotiationReason,
    },
}

impl ToneMapDecision {
    /// True when mpv should tone-map the frame to SDR.
    pub const fn is_tone_mapped(self) -> bool {
        matches!(self, Self::ToneMapToSdr { .. })
    }

    /// Reason for a fallback tone-map decision, if any.
    pub const fn fallback_reason(self) -> Option<NegotiationReason> {
        match self {
            Self::Passthrough => None,
            Self::ToneMapToSdr { reason, .. } => Some(reason),
        }
    }

    /// Tone-mapping operator when active.
    pub const fn operator(self) -> Option<ToneMappingMode> {
        match self {
            Self::Passthrough => None,
            Self::ToneMapToSdr { operator, .. } => Some(operator),
        }
    }
}

/// Inputs for HDR negotiation.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct HdrNegotiationInput {
    pub preference: HdrPreference,
    pub source: SourceColorInfo,
    pub display: DisplayCapabilities,
    pub implementation: RendererImplementation,
    pub tone_mapping: ToneMappingMode,
    pub allow_edr: bool,
}

impl Default for HdrNegotiationInput {
    fn default() -> Self {
        Self {
            preference: HdrPreference::Auto,
            source: SourceColorInfo::sdr_bgra8(),
            display: DisplayCapabilities::sdr_only(),
            implementation: RendererImplementation::software_baseline(),
            tone_mapping: ToneMappingMode::default(),
            allow_edr: true,
        }
    }
}

/// Complete negotiated output decision.
#[derive(Debug, Clone, PartialEq)]
pub struct HdrNegotiation {
    /// Final output mode (`SDR`, `HDR10` or `HLG`).
    pub output_mode: HdrMode,
    /// Whether `CAMetalLayer` EDR presentation is enabled.
    pub edr_enabled: bool,
    /// Tone-map/passthrough decision.
    pub tone_map: ToneMapDecision,
    /// Reason for the outcome.
    pub reason: NegotiationReason,
    /// Pixel-format/color-space plan for this output.
    pub pixel_format: PixelFormatPlan,
}

impl HdrNegotiation {
    /// True when HDR output was negotiated (passthrough EDR).
    pub const fn is_hdr_output(&self) -> bool {
        self.output_mode.is_hdr() && self.edr_enabled
    }

    /// True when the HDR source is being tone-mapped to SDR.
    pub fn is_tone_mapped_to_sdr(&self) -> bool {
        self.output_mode == HdrMode::Sdr && self.tone_map.is_tone_mapped()
    }
}

/// Select the decode format for the source.
pub fn choose_decode_format(
    source: SourceColorInfo,
    implementation: RendererImplementation,
) -> DecodeFormat {
    if source.is_hdr()
        && source.is_ten_bit()
        && implementation.native_metal_renderer
        && implementation.videotoolbox_ten_bit_decode
    {
        match source.range {
            ColorRange::Full => DecodeFormat::P010FullRange,
            ColorRange::Limited => DecodeFormat::P010VideoRange,
        }
    } else {
        DecodeFormat::Bgra8
    }
}

/// Map an output mode to the CoreGraphics color-space constant.
pub const fn output_color_space(mode: HdrMode) -> OutputColorSpace {
    match mode {
        HdrMode::Sdr => OutputColorSpace::Srgb,
        HdrMode::Hdr10 => OutputColorSpace::Itur2100Pq,
        HdrMode::Hlg => OutputColorSpace::Itur2100Hlg,
    }
}

/// Map an output mode to `CAEDRMetadata` configuration.
pub const fn edr_metadata_for(mode: HdrMode) -> EdrMetadataMode {
    match mode {
        HdrMode::Sdr => EdrMetadataMode::None,
        HdrMode::Hdr10 => EdrMetadataMode::Hdr10 {
            min_luminance: 0.0,
            max_luminance: 1000.0,
            optical_output_scale: 1.0,
        },
        HdrMode::Hlg => EdrMetadataMode::Hlg,
    }
}

/// Build the complete pixel-format/color-space plan for an output mode.
pub fn pixel_format_plan(
    output_mode: HdrMode,
    source: SourceColorInfo,
    implementation: RendererImplementation,
    tone_mapping: ToneMappingMode,
    edr_enabled: bool,
) -> PixelFormatPlan {
    let decode = choose_decode_format(source, implementation);
    let hdr_edr = output_mode.is_hdr() && edr_enabled;

    let (surface, metal_source_format, planes, iosurface_format, layer_format, color_space, mpv) =
        if hdr_edr {
            let (target_trc, color_space) = match output_mode {
                HdrMode::Hdr10 => ("pq", OutputColorSpace::Itur2100Pq),
                HdrMode::Hlg => ("hlg", OutputColorSpace::Itur2100Hlg),
                HdrMode::Sdr => unreachable!("hdr_edr is false for SDR"),
            };
            let mpv = MpvColorOptions {
                target_prim: "bt.2020",
                target_trc,
                tone_mapping,
                hdr_compute_peak: "auto",
                target_colorspace_hint: "yes",
            };
            // VideoToolbox copy-back decodes HDR10/HLG as 10-bit P010; mpv's
            // OpenGL renderer converts that into a half-float RGBA IOSurface
            // (64RGBAHalf / MTLPixelFormatRGBA16Float), which is wrapped
            // directly as a Metal texture and blitted to the CAMetalLayer EDR
            // drawable (same pixel format). `decode` records the P010 10-bit
            // decode path so logs/capabilities report it accurately.
            (
                SourceSurfaceFormat::Rgba16Float,
                MetalPixelFormat::Rgba16Float,
                None,
                CV_PIXEL_FORMAT_64_RGBA_HALF,
                MetalPixelFormat::Rgba16Float,
                color_space,
                mpv,
            )
        } else {
            let mpv = MpvColorOptions {
                target_prim: "bt.709",
                target_trc: "bt.709",
                tone_mapping,
                hdr_compute_peak: "auto",
                target_colorspace_hint: "no",
            };
            (
                SourceSurfaceFormat::Bgra8,
                MetalPixelFormat::Bgra8Unorm,
                None,
                CV_PIXEL_FORMAT_32_BGRA,
                MetalPixelFormat::Bgra8Unorm,
                OutputColorSpace::Srgb,
                mpv,
            )
        };

    PixelFormatPlan {
        decode,
        surface,
        metal_source_format,
        metal_source_format_planes: planes,
        iosurface_format,
        layer_pixel_format: layer_format,
        color_space,
        edr_metadata: edr_metadata_for(output_mode),
        mpv,
    }
}

/// Decide whether an HDR source can pass through or must be tone-mapped to SDR.
///
/// This is the explicit fallback matrix and the single source of truth used by
/// [`negotiate_hdr`]:
/// * SDR/unknown sources pass through untouched.
/// * HDR sources with forced `sdr`/`off` preferences tone-map to SDR with
///   [`NegotiationReason::ForcedSdr`] / [`NegotiationReason::HdrDisabled`].
/// * HDR sources otherwise pass through only when the native EDR path, EDR
///   allowance, Metal, display EDR and the requested HDR10/HLG mode are all
///   available; every gap falls back to SDR tone mapping with an explicit
///   reason.
pub fn decide_tone_map_fallback(input: &HdrNegotiationInput) -> ToneMapDecision {
    if !input.source.is_hdr() {
        return ToneMapDecision::Passthrough;
    }

    let fallback = |reason: NegotiationReason| ToneMapDecision::ToneMapToSdr {
        operator: input.tone_mapping,
        reason,
    };

    let target_mode = match input.preference {
        HdrPreference::Sdr => return fallback(NegotiationReason::ForcedSdr),
        HdrPreference::Off => return fallback(NegotiationReason::HdrDisabled),
        HdrPreference::Auto => input.source.transfer.natural_mode(),
        HdrPreference::Hdr10 => HdrMode::Hdr10,
        HdrPreference::Hlg => HdrMode::Hlg,
    };

    if !input.implementation.supports_native_edr() {
        return fallback(NegotiationReason::RendererPathUnavailable);
    }
    if !input.allow_edr {
        return fallback(NegotiationReason::EdrDisallowed);
    }
    if !input.display.metal_available {
        return fallback(NegotiationReason::MetalUnavailable);
    }
    if !input.display.edr_available {
        return fallback(NegotiationReason::EdrUnavailable);
    }
    match target_mode {
        HdrMode::Sdr => ToneMapDecision::Passthrough,
        HdrMode::Hdr10 if !input.display.hdr10_supported => {
            fallback(NegotiationReason::Hdr10DisplayUnsupported)
        }
        HdrMode::Hlg if !input.display.hlg_supported => {
            fallback(NegotiationReason::HlgDisplayUnsupported)
        }
        HdrMode::Hdr10 | HdrMode::Hlg => ToneMapDecision::Passthrough,
    }
}

/// Negotiate the complete macOS output plan (mode, EDR, tone map, formats).
pub fn negotiate_hdr(input: &HdrNegotiationInput) -> HdrNegotiation {
    let source_hdr = input.source.is_hdr();
    let natural_mode = input.source.transfer.natural_mode();

    // Resolve the requested output mode and base reason first.
    let (desired_mode, base_reason) = match input.preference {
        HdrPreference::Sdr => {
            if source_hdr {
                (HdrMode::Sdr, NegotiationReason::ForcedSdr)
            } else {
                (HdrMode::Sdr, sdr_source_reason(input.source.transfer))
            }
        }
        HdrPreference::Off => {
            if source_hdr {
                (HdrMode::Sdr, NegotiationReason::HdrDisabled)
            } else {
                (HdrMode::Sdr, sdr_source_reason(input.source.transfer))
            }
        }
        HdrPreference::Auto => {
            if source_hdr {
                (natural_mode, NegotiationReason::HdrPassthrough)
            } else {
                (HdrMode::Sdr, sdr_source_reason(input.source.transfer))
            }
        }
        HdrPreference::Hdr10 => {
            if source_hdr {
                let reason = if natural_mode == HdrMode::Hdr10 {
                    NegotiationReason::HdrPassthrough
                } else {
                    NegotiationReason::ForcedHdrMode
                };
                (HdrMode::Hdr10, reason)
            } else {
                (HdrMode::Sdr, sdr_source_reason(input.source.transfer))
            }
        }
        HdrPreference::Hlg => {
            if source_hdr {
                let reason = if natural_mode == HdrMode::Hlg {
                    NegotiationReason::HdrPassthrough
                } else {
                    NegotiationReason::ForcedHdrMode
                };
                (HdrMode::Hlg, reason)
            } else {
                (HdrMode::Sdr, sdr_source_reason(input.source.transfer))
            }
        }
    };

    // The tone-map/passthrough fallback matrix is the single source of truth.
    let tone_map = decide_tone_map_fallback(input);
    if let Some(reason) = tone_map.fallback_reason() {
        let pixel_format = pixel_format_plan(
            HdrMode::Sdr,
            input.source,
            input.implementation,
            input.tone_mapping,
            false,
        );
        return HdrNegotiation {
            output_mode: HdrMode::Sdr,
            edr_enabled: false,
            tone_map,
            reason,
            pixel_format,
        };
    }

    // SDR output without a tone-map fallback (SDR/unknown source or forced SDR).
    if !desired_mode.is_hdr() {
        let pixel_format = pixel_format_plan(
            HdrMode::Sdr,
            input.source,
            input.implementation,
            input.tone_mapping,
            false,
        );
        return HdrNegotiation {
            output_mode: HdrMode::Sdr,
            edr_enabled: false,
            tone_map: ToneMapDecision::Passthrough,
            reason: base_reason,
            pixel_format,
        };
    }

    let pixel_format = pixel_format_plan(
        desired_mode,
        input.source,
        input.implementation,
        input.tone_mapping,
        true,
    );
    HdrNegotiation {
        output_mode: desired_mode,
        edr_enabled: true,
        tone_map: ToneMapDecision::Passthrough,
        reason: base_reason,
        pixel_format,
    }
}

const fn sdr_source_reason(transfer: TransferFunction) -> NegotiationReason {
    match transfer {
        TransferFunction::Unknown => NegotiationReason::UnknownTransferAsSdr,
        TransferFunction::Sdr | TransferFunction::Pq | TransferFunction::Hlg => {
            NegotiationReason::SourceSdr
        }
    }
}

/// Origin/stage of a native macOS renderer failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderStage {
    Configuration,
    Metal,
    OpenGl,
    CoreAnimation,
    CoreVideo,
    Iosurface,
    VideoToolbox,
    MpvRender,
}

/// Clean native failure code with a deterministic fallback decision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderErrorCode {
    /// Unknown `LUMINA_MACOS_HDR` value.
    InvalidHdrPreference,
    /// CGL context/pixel-format creation or activation failed with a CGLError.
    OpenGlContextFailed(i32),
    /// `MTLCreateSystemDefaultDevice()` returned nil.
    MetalDeviceUnavailable,
    /// `newCommandQueue` returned nil.
    MetalCommandQueueUnavailable,
    /// Runtime Metal shader compilation failed.
    MetalLibraryCompilationFailed,
    /// Render pipeline state creation failed.
    MetalPipelineCreationFailed,
    /// `CAMetalLayer` could not be created/attached.
    MetalLayerUnavailable,
    /// `CAEDRMetadata` class or metadata factory unavailable.
    EdrMetadataUnavailable,
    /// `IOSurfaceCreate` failed.
    IosurfaceCreateFailed,
    /// `IOSurfaceLock` returned a non-zero status.
    IosurfaceLockFailed(i32),
    /// `CGLTexImageIOSurface2D` failed to bind the IOSurface to a GL texture.
    IosurfaceBindFailed(i32),
    /// Metal texture creation from an IOSurface failed.
    MetalTextureFromIosurfaceFailed,
    /// `CVMetalTextureCacheCreate`/texture creation failed with a CVReturn.
    CoreVideoTextureCacheFailed(i32),
    /// No VideoToolbox hardware decoder is usable.
    VideoToolboxUnavailable,
    /// `mpv_render_context_create` returned an mpv error code.
    MpvRenderContextCreateFailed(i32),
    /// `mpv_render_context_render` returned an mpv error code.
    MpvRenderFailed(i32),
    /// An unsupported pixel format was selected for the surface/layer.
    UnsupportedPixelFormat,
}

/// Recovery action recommended for a renderer failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RenderFallback {
    /// Failure during native setup: use the shared `SwRenderer` baseline.
    UseSoftwareRenderer,
    /// Keep the renderer but downgrade HDR/EDR to SDR/tone-mapped output.
    DowngradeToSdr,
    /// Configuration error: ignore the override and continue with defaults.
    UseDefaultPreference,
    /// Frame-level failure: drop/skip this frame and continue.
    SkipFrame,
}

impl RenderErrorCode {
    /// Pipeline stage that produced this failure.
    pub const fn stage(self) -> RenderStage {
        match self {
            Self::InvalidHdrPreference => RenderStage::Configuration,
            Self::OpenGlContextFailed(_) => RenderStage::OpenGl,
            Self::MetalDeviceUnavailable
            | Self::MetalCommandQueueUnavailable
            | Self::MetalLibraryCompilationFailed
            | Self::MetalPipelineCreationFailed
            | Self::MetalTextureFromIosurfaceFailed
            | Self::UnsupportedPixelFormat => RenderStage::Metal,
            Self::MetalLayerUnavailable => RenderStage::CoreAnimation,
            Self::EdrMetadataUnavailable => RenderStage::CoreAnimation,
            Self::IosurfaceCreateFailed
            | Self::IosurfaceLockFailed(_)
            | Self::IosurfaceBindFailed(_) => RenderStage::Iosurface,
            Self::CoreVideoTextureCacheFailed(_) => RenderStage::CoreVideo,
            Self::VideoToolboxUnavailable => RenderStage::VideoToolbox,
            Self::MpvRenderContextCreateFailed(_) | Self::MpvRenderFailed(_) => {
                RenderStage::MpvRender
            }
        }
    }

    /// Recommended non-fatal recovery action.
    pub const fn fallback(self) -> RenderFallback {
        match self {
            Self::InvalidHdrPreference => RenderFallback::UseDefaultPreference,
            Self::MpvRenderFailed(_) => RenderFallback::SkipFrame,
            Self::EdrMetadataUnavailable
            | Self::MetalLayerUnavailable
            | Self::CoreVideoTextureCacheFailed(_) => RenderFallback::DowngradeToSdr,
            Self::OpenGlContextFailed(_)
            | Self::MetalDeviceUnavailable
            | Self::MetalCommandQueueUnavailable
            | Self::MetalLibraryCompilationFailed
            | Self::MetalPipelineCreationFailed
            | Self::IosurfaceCreateFailed
            | Self::IosurfaceLockFailed(_)
            | Self::IosurfaceBindFailed(_)
            | Self::MetalTextureFromIosurfaceFailed
            | Self::VideoToolboxUnavailable
            | Self::MpvRenderContextCreateFailed(_)
            | Self::UnsupportedPixelFormat => RenderFallback::UseSoftwareRenderer,
        }
    }

    /// Clean, non-fatal error message suitable for logs/OSD warnings.
    pub fn message(self) -> String {
        let stage = self.stage().as_str();
        match self {
            Self::InvalidHdrPreference => format!(
                "{stage}: unknown macOS HDR preference (expected auto, sdr, hdr10, hlg or off)"
            ),
            Self::OpenGlContextFailed(code) => {
                format!("{stage}: CGL OpenGL context failed (CGLError {code})")
            }
            Self::MetalDeviceUnavailable => {
                format!("{stage}: no Metal device is available")
            }
            Self::MetalCommandQueueUnavailable => {
                format!("{stage}: failed to create a Metal command queue")
            }
            Self::MetalLibraryCompilationFailed => {
                format!("{stage}: failed to compile the Metal presentation shader")
            }
            Self::MetalPipelineCreationFailed => {
                format!("{stage}: failed to create the Metal render pipeline")
            }
            Self::MetalLayerUnavailable => {
                format!("{stage}: CAMetalLayer is unavailable")
            }
            Self::EdrMetadataUnavailable => {
                format!("{stage}: CAEDRMetadata is unavailable for this display")
            }
            Self::IosurfaceCreateFailed => {
                format!("{stage}: IOSurfaceCreate failed")
            }
            Self::IosurfaceLockFailed(status) => {
                format!("{stage}: IOSurfaceLock failed (status {status})")
            }
            Self::IosurfaceBindFailed(status) => {
                format!("{stage}: CGLTexImageIOSurface2D failed (status {status})")
            }
            Self::MetalTextureFromIosurfaceFailed => {
                format!("{stage}: failed to create an MTLTexture from the IOSurface")
            }
            Self::CoreVideoTextureCacheFailed(status) => {
                format!("{stage}: CoreVideo texture cache failed (CVReturn {status})")
            }
            Self::VideoToolboxUnavailable => {
                format!("{stage}: VideoToolbox hardware decoding is unavailable")
            }
            Self::MpvRenderContextCreateFailed(code) => {
                format!("{stage}: mpv_render_context_create failed (error {code})")
            }
            Self::MpvRenderFailed(code) => {
                format!("{stage}: mpv_render_context_render failed (error {code})")
            }
            Self::UnsupportedPixelFormat => {
                format!("{stage}: unsupported pixel format for the macOS renderer")
            }
        }
    }
}

impl RenderStage {
    /// Stable lowercase identifier used in error messages.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Configuration => "config",
            Self::Metal => "metal",
            Self::OpenGl => "opengl",
            Self::CoreAnimation => "coreanimation",
            Self::CoreVideo => "corevideo",
            Self::Iosurface => "iosurface",
            Self::VideoToolbox => "videotoolbox",
            Self::MpvRender => "mpv-render",
        }
    }
}

/// Map a native error code to a clean message.
pub fn map_render_error(code: RenderErrorCode) -> String {
    code.message()
}

/// Map `IOSurfaceLock`/IOSurface kernel return status (`0` = success).
pub fn map_iosurface_status(status: i32) -> Result<(), RenderErrorCode> {
    if status == 0 {
        Ok(())
    } else {
        Err(RenderErrorCode::IosurfaceLockFailed(status))
    }
}

/// Map a CoreVideo `CVReturn` (`0` = `kCVReturnSuccess`).
pub fn map_corevideo_status(status: i32) -> Result<(), RenderErrorCode> {
    if status == 0 {
        Ok(())
    } else {
        Err(RenderErrorCode::CoreVideoTextureCacheFailed(status))
    }
}

/// Map an `mpv_render_context_create`/`mpv_render_context_render` error code.
///
/// Callers decide whether the code came from creation (`MpvRenderContextCreateFailed`)
/// or a render call (`MpvRenderFailed`).
pub fn map_mpv_render_status(code: i32, during_create: bool) -> Result<(), RenderErrorCode> {
    if code >= 0 {
        Ok(())
    } else if during_create {
        Err(RenderErrorCode::MpvRenderContextCreateFailed(code))
    } else {
        Err(RenderErrorCode::MpvRenderFailed(code))
    }
}

/// Parse an mpv `tone-mapping` property value into [`ToneMappingMode`].
///
/// Unknown or missing values fall back to [`ToneMappingMode::Auto`].
pub fn tone_mapping_from_mpv_value(value: Option<&str>) -> ToneMappingMode {
    match value.map(str::trim).map(str::to_ascii_lowercase).as_deref() {
        Some("clip") => ToneMappingMode::Clip,
        Some("hable") => ToneMappingMode::Hable,
        Some("reinhard") => ToneMappingMode::Reinhard,
        Some("bt.2390" | "bt2390") => ToneMappingMode::Bt2390,
        Some("spline") => ToneMappingMode::Spline,
        _ => ToneMappingMode::Auto,
    }
}

/// Clamp requested viewport dimensions into the renderer's supported range.
///
/// Matches `renderer_sw`/`renderer_egl`: zero or tiny dimensions clamp up to
/// `2` (for minimized/hidden windows) and oversized dimensions clamp to `8192`.
pub fn sanitize_dimensions(width: u32, height: u32) -> (u32, u32) {
    const MIN_DIMENSION: u32 = 2;
    const MAX_DIMENSION: u32 = 8192;
    (
        width.clamp(MIN_DIMENSION, MAX_DIMENSION),
        height.clamp(MIN_DIMENSION, MAX_DIMENSION),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::ParityCapabilities;

    fn pq_p010_source() -> SourceColorInfo {
        SourceColorInfo {
            transfer: TransferFunction::Pq,
            primaries: ColorPrimaries::Bt2020,
            pixel_format: SourcePixelFormat::P010,
            range: ColorRange::Limited,
        }
    }

    fn hlg_p010_source() -> SourceColorInfo {
        SourceColorInfo {
            transfer: TransferFunction::Hlg,
            primaries: ColorPrimaries::Bt2020,
            pixel_format: SourcePixelFormat::P010,
            range: ColorRange::Limited,
        }
    }

    fn native_input(
        preference: HdrPreference,
        source: SourceColorInfo,
        display: DisplayCapabilities,
    ) -> HdrNegotiationInput {
        HdrNegotiationInput {
            preference,
            source,
            display,
            implementation: RendererImplementation::native_metal_edr(),
            tone_mapping: ToneMappingMode::Bt2390,
            allow_edr: true,
        }
    }

    #[test]
    fn hdr_preference_parsing_and_defaults() {
        assert_eq!(parse_hdr_preference("").unwrap(), HdrPreference::Auto);
        assert_eq!(parse_hdr_preference(" auto ").unwrap(), HdrPreference::Auto);
        assert_eq!(parse_hdr_preference("SDR").unwrap(), HdrPreference::Sdr);
        assert_eq!(parse_hdr_preference("hdr10").unwrap(), HdrPreference::Hdr10);
        assert_eq!(parse_hdr_preference("PQ").unwrap(), HdrPreference::Hdr10);
        assert_eq!(parse_hdr_preference("hlg").unwrap(), HdrPreference::Hlg);
        assert_eq!(parse_hdr_preference("off").unwrap(), HdrPreference::Off);
        assert_eq!(
            parse_hdr_preference("disabled").unwrap(),
            HdrPreference::Off
        );
        assert_eq!(
            parse_hdr_preference("bogus"),
            Err(RenderErrorCode::InvalidHdrPreference)
        );
        assert_eq!(
            hdr_preference_from_env_value(None).unwrap(),
            HdrPreference::Auto
        );
        assert_eq!(
            hdr_preference_from_env_value(Some("hlg")).unwrap(),
            HdrPreference::Hlg
        );
        for pref in HdrPreference::ALL {
            assert_eq!(
                parse_hdr_preference(pref.as_str()).unwrap(),
                pref,
                "round trip {pref:?}"
            );
        }
        assert!(HdrPreference::Sdr.forces_sdr());
        assert!(HdrPreference::Off.forces_sdr());
        assert!(!HdrPreference::Auto.forces_sdr());
    }

    #[test]
    fn mpv_color_property_mapping() {
        assert_eq!(
            TransferFunction::from_mpv_gamma(Some("pq")),
            TransferFunction::Pq
        );
        assert_eq!(
            TransferFunction::from_mpv_gamma(Some(" smpte2084 ")),
            TransferFunction::Pq
        );
        assert_eq!(
            TransferFunction::from_mpv_gamma(Some("hlg")),
            TransferFunction::Hlg
        );
        assert_eq!(
            TransferFunction::from_mpv_gamma(Some("arib-std-b67")),
            TransferFunction::Hlg
        );
        assert_eq!(
            TransferFunction::from_mpv_gamma(Some("bt.709")),
            TransferFunction::Sdr
        );
        assert_eq!(
            TransferFunction::from_mpv_gamma(Some("unknown")),
            TransferFunction::Unknown
        );
        assert_eq!(
            TransferFunction::from_mpv_gamma(None),
            TransferFunction::Unknown
        );
        assert_eq!(
            ColorPrimaries::from_mpv_primaries(Some("bt.2020")),
            ColorPrimaries::Bt2020
        );
        assert_eq!(
            ColorPrimaries::from_mpv_primaries(Some("display-p3")),
            ColorPrimaries::DisplayP3
        );
        assert_eq!(ColorRange::from_mpv_range(Some("pc")), ColorRange::Full);
        assert_eq!(ColorRange::from_mpv_range(Some("tv")), ColorRange::Limited);

        let p010 = SourcePixelFormat::from_mpv_pixel_format(Some("p010le"));
        assert_eq!(p010, SourcePixelFormat::P010);
        assert_eq!(p010.bit_depth(), Some(10));
        assert!(p010.is_ten_bit());
        assert_eq!(
            SourcePixelFormat::from_mpv_pixel_format(Some("yuv420p10le")),
            SourcePixelFormat::Yuv420p10
        );
        assert_eq!(
            SourcePixelFormat::from_mpv_pixel_format(Some("yuv420p")),
            SourcePixelFormat::Yuv420p8
        );
        assert_eq!(
            SourcePixelFormat::from_mpv_pixel_format(Some("bgra")),
            SourcePixelFormat::Bgra8
        );
        assert_eq!(
            SourcePixelFormat::from_mpv_pixel_format(Some("nv12")),
            SourcePixelFormat::Nv12
        );
        assert_eq!(
            SourcePixelFormat::from_mpv_pixel_format(Some("weird")),
            SourcePixelFormat::Unknown
        );
        assert_eq!(SourcePixelFormat::Unknown.bit_depth(), None);
        assert!(!SourcePixelFormat::Unknown.is_ten_bit());
        assert_eq!(
            SourcePixelFormat::from_mpv_pixel_format(Some("bgra10")).bit_depth(),
            Some(10)
        );

        let source =
            SourceColorInfo::from_mpv(Some("pq"), Some("bt.2020"), Some("p010le"), Some("tv"));
        assert_eq!(source.transfer, TransferFunction::Pq);
        assert_eq!(source.primaries, ColorPrimaries::Bt2020);
        assert_eq!(source.pixel_format, SourcePixelFormat::P010);
        assert_eq!(source.range, ColorRange::Limited);
        assert!(source.is_hdr());
        assert!(source.is_ten_bit());
    }

    #[test]
    fn capability_report_declares_hdr_only_for_implemented_native_path() {
        let software = capability_report(RendererImplementation::software_baseline());
        assert!(software.tone_mapping);
        assert!(!software.hdr);
        assert!(!software.hdr10);
        assert!(!software.hlg);
        assert!(!software.edr_output);
        assert!(!software.metal_gpu_path);
        assert!(!software.ten_bit_decode);
        assert!(!software.ten_bit_output);
        assert!(!software.declares_parity_hdr());
        assert!(software.parity.supports(ParityFeature::ToneMapping));
        assert!(
            !software.parity.supports(ParityFeature::Hdr),
            "Hdr must never be derived from ToneMapping"
        );

        let native = capability_report(RendererImplementation::native_metal_edr());
        assert!(native.hdr);
        assert!(native.hdr10);
        assert!(native.hlg);
        assert!(native.edr_output);
        assert!(native.metal_gpu_path);
        assert!(native.ten_bit_decode);
        assert!(native.ten_bit_output);
        assert!(native.tone_mapping);
        assert!(native.declares_parity_hdr());
        assert!(native.parity.supports(ParityFeature::Hdr));
        assert!(native.parity.supports(ParityFeature::ToneMapping));
        assert!(native.summary().contains("hdr10"));
        assert!(native.summary().contains("10bit-decode"));
        // The explicit-input helpers must report exactly what the caller passes;
        // native capabilities are never declared unconditionally.
        assert_eq!(
            macos_parity_capabilities(RendererImplementation::native_metal_edr()),
            native.parity
        );
        assert_eq!(
            macos_capability_report(RendererImplementation::native_metal_edr()),
            native
        );
        assert_eq!(
            macos_parity_capabilities(RendererImplementation::software_baseline()),
            software.parity
        );
        assert_eq!(
            macos_capability_report(RendererImplementation::software_baseline()),
            software
        );
        assert!(!macos_capability_report(RendererImplementation::software_baseline()).hdr);

        // Native renderer without EDR output still must not claim HDR.
        let no_edr = capability_report(RendererImplementation {
            edr_presentation: false,
            ..RendererImplementation::native_metal_edr()
        });
        assert!(!no_edr.hdr);
        assert!(!no_edr.hdr10);
        assert!(!no_edr.hlg);
        assert!(!no_edr.ten_bit_output);
        assert!(no_edr.ten_bit_decode);
        assert!(no_edr.tone_mapping);
        assert!(!no_edr.parity.supports(ParityFeature::Hdr));
        assert!(no_edr.parity.supports(ParityFeature::ToneMapping));

        // EDR declared without the native renderer is also not enough.
        let no_renderer = capability_report(RendererImplementation {
            native_metal_renderer: false,
            ..RendererImplementation::native_metal_edr()
        });
        assert!(!no_renderer.hdr);
        assert!(!no_renderer.edr_output);
        assert!(!no_renderer.ten_bit_decode);
        assert!(!no_renderer.parity.supports(ParityFeature::Hdr));

        // HDR mode flags alone do not claim EDR output when the layer is absent.
        let hdr10_only = capability_report(RendererImplementation {
            hlg_output: false,
            ..RendererImplementation::native_metal_edr()
        });
        assert!(hdr10_only.hdr);
        assert!(hdr10_only.hdr10);
        assert!(!hdr10_only.hlg);
        assert!(hdr10_only.declares_parity_hdr());
    }

    #[test]
    fn capability_parity_never_contains_other_host_only_flags() {
        let native = capability_report(RendererImplementation::native_metal_edr());
        assert_eq!(
            native.parity,
            ParityCapabilities::from_features([ParityFeature::ToneMapping, ParityFeature::Hdr])
        );
        let software = capability_report(RendererImplementation::software_baseline());
        assert_eq!(
            software.parity,
            ParityCapabilities::from_features([ParityFeature::ToneMapping])
        );
    }

    #[test]
    fn sdr_source_never_selects_hdr_or_tone_mapping() {
        let input = native_input(
            HdrPreference::Auto,
            SourceColorInfo::sdr_bgra8(),
            DisplayCapabilities::edr_hdr10_hlg(),
        );
        let negotiation = negotiate_hdr(&input);
        assert_eq!(negotiation.output_mode, HdrMode::Sdr);
        assert!(!negotiation.edr_enabled);
        assert_eq!(negotiation.tone_map, ToneMapDecision::Passthrough);
        assert_eq!(negotiation.reason, NegotiationReason::SourceSdr);
        assert_eq!(negotiation.pixel_format.surface, SourceSurfaceFormat::Bgra8);
        assert_eq!(
            negotiation.pixel_format.metal_source_format,
            MetalPixelFormat::Bgra8Unorm
        );
        assert_eq!(
            negotiation.pixel_format.iosurface_format,
            CV_PIXEL_FORMAT_32_BGRA
        );
        assert_eq!(negotiation.pixel_format.mpv.target_trc, "bt.709");
        assert_eq!(negotiation.pixel_format.mpv.target_prim, "bt.709");
        assert_eq!(negotiation.pixel_format.edr_metadata, EdrMetadataMode::None);
        // Even forced HDR10 cannot turn an SDR source into HDR.
        let forced = negotiate_hdr(&HdrNegotiationInput {
            preference: HdrPreference::Hdr10,
            ..input
        });
        assert_eq!(forced.output_mode, HdrMode::Sdr);
        assert!(!forced.edr_enabled);
        assert_eq!(forced.reason, NegotiationReason::SourceSdr);
    }

    #[test]
    fn unknown_transfer_is_conservatively_sdr() {
        let source = SourceColorInfo {
            transfer: TransferFunction::Unknown,
            primaries: ColorPrimaries::Unknown,
            pixel_format: SourcePixelFormat::Unknown,
            range: ColorRange::Limited,
        };
        let negotiation = negotiate_hdr(&native_input(
            HdrPreference::Auto,
            source,
            DisplayCapabilities::edr_hdr10_hlg(),
        ));
        assert_eq!(negotiation.output_mode, HdrMode::Sdr);
        assert_eq!(negotiation.reason, NegotiationReason::UnknownTransferAsSdr);
        assert!(!negotiation.is_tone_mapped_to_sdr());
    }

    #[test]
    fn hdr10_pq_passthrough_selects_p010_edr_plan() {
        let input = native_input(
            HdrPreference::Auto,
            pq_p010_source(),
            DisplayCapabilities::edr_hdr10_hlg(),
        );
        let negotiation = negotiate_hdr(&input);
        assert_eq!(negotiation.output_mode, HdrMode::Hdr10);
        assert!(negotiation.edr_enabled);
        assert!(negotiation.is_hdr_output());
        assert_eq!(negotiation.tone_map, ToneMapDecision::Passthrough);
        assert_eq!(negotiation.reason, NegotiationReason::HdrPassthrough);
        let plan = &negotiation.pixel_format;
        assert_eq!(plan.decode, DecodeFormat::P010VideoRange);
        assert_eq!(plan.decode.cv_pixel_format(), Some(0x7834_3230));
        assert_eq!(plan.surface, SourceSurfaceFormat::Rgba16Float);
        assert_eq!(plan.metal_source_format, MetalPixelFormat::Rgba16Float);
        assert_eq!(plan.metal_source_format_planes, None);
        assert_eq!(plan.metal_source_format.raw_value(), 115);
        assert_eq!(plan.iosurface_format, CV_PIXEL_FORMAT_64_RGBA_HALF);
        assert_eq!(plan.layer_pixel_format, MetalPixelFormat::Rgba16Float);
        assert_eq!(plan.layer_pixel_format.raw_value(), 115);
        assert!(plan.layer_pixel_format.is_hdr_capable());
        assert_eq!(plan.color_space, OutputColorSpace::Itur2100Pq);
        assert_eq!(
            plan.color_space.cg_constant_name(),
            "kCGColorSpaceITUR_2100_PQ"
        );
        assert_eq!(plan.mpv.target_trc, "pq");
        assert_eq!(plan.mpv.target_prim, "bt.2020");
        assert_eq!(plan.mpv.target_colorspace_hint, "yes");
        assert_eq!(plan.mpv.tone_mapping, ToneMappingMode::Bt2390);
        assert!(matches!(plan.edr_metadata, EdrMetadataMode::Hdr10 { .. }));
    }

    #[test]
    fn hlg_passthrough_selects_hlg_metadata_and_colorspace() {
        let input = native_input(
            HdrPreference::Auto,
            hlg_p010_source(),
            DisplayCapabilities::edr_hdr10_hlg(),
        );
        let negotiation = negotiate_hdr(&input);
        assert_eq!(negotiation.output_mode, HdrMode::Hlg);
        assert!(negotiation.edr_enabled);
        assert_eq!(negotiation.reason, NegotiationReason::HdrPassthrough);
        let plan = &negotiation.pixel_format;
        assert_eq!(plan.mpv.target_trc, "hlg");
        assert_eq!(plan.color_space, OutputColorSpace::Itur2100Hlg);
        assert_eq!(
            plan.color_space.cg_constant_name(),
            "kCGColorSpaceITUR_2100_HLG"
        );
        assert_eq!(plan.edr_metadata, EdrMetadataMode::Hlg);
    }

    #[test]
    fn p010_full_range_uses_full_range_fourcc() {
        let source = SourceColorInfo {
            range: ColorRange::Full,
            ..pq_p010_source()
        };
        let negotiation = negotiate_hdr(&native_input(
            HdrPreference::Auto,
            source,
            DisplayCapabilities::edr_hdr10_hlg(),
        ));
        let plan = &negotiation.pixel_format;
        assert_eq!(plan.decode, DecodeFormat::P010FullRange);
        assert_eq!(plan.decode.cv_pixel_format(), Some(0x7866_3230));
        assert_eq!(plan.surface, SourceSurfaceFormat::Rgba16Float);
        assert_eq!(plan.iosurface_format, CV_PIXEL_FORMAT_64_RGBA_HALF);
    }

    #[test]
    fn tone_map_fallback_matrix_covers_all_display_and_path_gaps() {
        let source = pq_p010_source();
        let edr = DisplayCapabilities::edr_hdr10_hlg();

        let cases = [
            (
                native_input(HdrPreference::Auto, source, edr),
                NegotiationReason::Hdr10DisplayUnsupported,
                DisplayCapabilities::edr_hlg_only(),
            ),
            (
                native_input(HdrPreference::Auto, hlg_p010_source(), edr),
                NegotiationReason::HlgDisplayUnsupported,
                DisplayCapabilities::edr_hdr10_only(),
            ),
            (
                native_input(HdrPreference::Auto, source, edr),
                NegotiationReason::EdrUnavailable,
                DisplayCapabilities::metal_without_edr(),
            ),
            (
                native_input(HdrPreference::Auto, source, edr),
                NegotiationReason::MetalUnavailable,
                DisplayCapabilities {
                    metal_available: false,
                    ..edr
                },
            ),
        ];
        for (mut input, expected_reason, display) in cases {
            input.display = display;
            let negotiation = negotiate_hdr(&input);
            assert_eq!(negotiation.output_mode, HdrMode::Sdr);
            assert!(!negotiation.edr_enabled);
            assert_eq!(negotiation.reason, expected_reason);
            assert_eq!(
                negotiation.tone_map.fallback_reason(),
                Some(expected_reason)
            );
            assert_eq!(
                negotiation.tone_map.operator(),
                Some(ToneMappingMode::Bt2390)
            );
            assert!(negotiation.is_tone_mapped_to_sdr());
            assert_eq!(negotiation.pixel_format.surface, SourceSurfaceFormat::Bgra8);
            assert_eq!(negotiation.pixel_format.mpv.target_trc, "bt.709");
            assert_eq!(negotiation.pixel_format.mpv.target_prim, "bt.709");
        }

        // Missing native renderer implementation forces SDR tone mapping.
        let mut software = native_input(HdrPreference::Auto, source, edr);
        software.implementation = RendererImplementation::software_baseline();
        let negotiation = negotiate_hdr(&software);
        assert_eq!(negotiation.output_mode, HdrMode::Sdr);
        assert_eq!(
            negotiation.reason,
            NegotiationReason::RendererPathUnavailable
        );
        assert_eq!(
            negotiation.tone_map.fallback_reason(),
            Some(NegotiationReason::RendererPathUnavailable)
        );

        // Explicit SDR / Off preferences force tone mapping even with an EDR display.
        for (pref, reason) in [
            (HdrPreference::Sdr, NegotiationReason::ForcedSdr),
            (HdrPreference::Off, NegotiationReason::HdrDisabled),
        ] {
            let negotiation = negotiate_hdr(&native_input(pref, source, edr));
            assert_eq!(negotiation.output_mode, HdrMode::Sdr);
            assert_eq!(negotiation.reason, reason);
            assert_eq!(
                negotiation.tone_map.operator(),
                Some(ToneMappingMode::Bt2390)
            );
        }

        // EDR disabled by policy even on an EDR display with the native path.
        let mut input = native_input(HdrPreference::Auto, source, edr);
        input.allow_edr = false;
        let negotiation = negotiate_hdr(&input);
        assert_eq!(negotiation.output_mode, HdrMode::Sdr);
        assert_eq!(negotiation.reason, NegotiationReason::EdrDisallowed);
        assert!(negotiation.is_tone_mapped_to_sdr());

        // Configured tone-mapping operator is preserved in fallbacks.
        let mut input = native_input(
            HdrPreference::Auto,
            source,
            DisplayCapabilities::metal_without_edr(),
        );
        input.tone_mapping = ToneMappingMode::Spline;
        let negotiation = negotiate_hdr(&input);
        assert_eq!(
            negotiation.tone_map.operator(),
            Some(ToneMappingMode::Spline)
        );
        assert_eq!(
            negotiation.pixel_format.mpv.tone_mapping,
            ToneMappingMode::Spline
        );
    }

    #[test]
    fn forced_hdr_modes_convert_between_pq_and_hlg_when_supported() {
        let display = DisplayCapabilities::edr_hdr10_hlg();
        let to_hlg = negotiate_hdr(&native_input(HdrPreference::Hlg, pq_p010_source(), display));
        assert_eq!(to_hlg.output_mode, HdrMode::Hlg);
        assert_eq!(to_hlg.reason, NegotiationReason::ForcedHdrMode);
        assert!(to_hlg.edr_enabled);
        assert_eq!(to_hlg.pixel_format.mpv.target_trc, "hlg");

        let to_hdr10 = negotiate_hdr(&native_input(
            HdrPreference::Hdr10,
            hlg_p010_source(),
            display,
        ));
        assert_eq!(to_hdr10.output_mode, HdrMode::Hdr10);
        assert_eq!(to_hdr10.reason, NegotiationReason::ForcedHdrMode);
        assert!(to_hdr10.edr_enabled);
        assert_eq!(to_hdr10.pixel_format.mpv.target_trc, "pq");

        // Forced mode matching the source still reports passthrough.
        let same = negotiate_hdr(&native_input(
            HdrPreference::Hdr10,
            pq_p010_source(),
            display,
        ));
        assert_eq!(same.reason, NegotiationReason::HdrPassthrough);

        // Forced HLG on an HDR10-only display falls back to SDR tone mapping.
        let fallback = negotiate_hdr(&native_input(
            HdrPreference::Hlg,
            hlg_p010_source(),
            DisplayCapabilities::edr_hdr10_only(),
        ));
        assert_eq!(fallback.output_mode, HdrMode::Sdr);
        assert_eq!(fallback.reason, NegotiationReason::HlgDisplayUnsupported);
    }

    #[test]
    fn software_baseline_forces_sdr_even_with_edr_display() {
        let mut input = native_input(
            HdrPreference::Auto,
            pq_p010_source(),
            DisplayCapabilities::edr_hdr10_hlg(),
        );
        input.implementation = RendererImplementation::software_baseline();
        let negotiation = negotiate_hdr(&input);
        assert_eq!(negotiation.output_mode, HdrMode::Sdr);
        assert_eq!(
            negotiation.reason,
            NegotiationReason::RendererPathUnavailable
        );
        assert_eq!(negotiation.pixel_format.decode, DecodeFormat::Bgra8);
        assert_eq!(negotiation.pixel_format.surface, SourceSurfaceFormat::Bgra8);
    }

    #[test]
    fn pixel_format_plan_maps_bgra_and_p010_and_edr_formats() {
        let sdr = pixel_format_plan(
            HdrMode::Sdr,
            SourceColorInfo::sdr_bgra8(),
            RendererImplementation::software_baseline(),
            ToneMappingMode::Auto,
            false,
        );
        assert_eq!(sdr.decode, DecodeFormat::Bgra8);
        assert!(!sdr.decode.is_ten_bit());
        assert_eq!(sdr.decode.cv_pixel_format(), None);
        assert_eq!(sdr.surface, SourceSurfaceFormat::Bgra8);
        assert_eq!(sdr.iosurface_format, CV_PIXEL_FORMAT_32_BGRA);
        assert_eq!(sdr.layer_pixel_format, MetalPixelFormat::Bgra8Unorm);
        assert_eq!(sdr.layer_pixel_format.raw_value(), 80);
        assert!(!sdr.layer_pixel_format.is_hdr_capable());
        assert_eq!(sdr.color_space, OutputColorSpace::Srgb);
        assert_eq!(sdr.edr_metadata, EdrMetadataMode::None);

        let hdr = pixel_format_plan(
            HdrMode::Hdr10,
            pq_p010_source(),
            RendererImplementation::native_metal_edr(),
            ToneMappingMode::Bt2390,
            true,
        );
        assert_eq!(hdr.decode, DecodeFormat::P010VideoRange);
        assert!(hdr.decode.is_ten_bit());
        assert_eq!(hdr.surface, SourceSurfaceFormat::Rgba16Float);
        assert_eq!(hdr.iosurface_format, CV_PIXEL_FORMAT_64_RGBA_HALF);
        assert_eq!(hdr.layer_pixel_format, MetalPixelFormat::Rgba16Float);
        assert_eq!(hdr.metal_source_format, MetalPixelFormat::Rgba16Float);
        assert_eq!(hdr.metal_source_format_planes, None);
        assert_eq!(
            hdr.edr_metadata,
            EdrMetadataMode::Hdr10 {
                min_luminance: 0.0,
                max_luminance: 1000.0,
                optical_output_scale: 1.0
            }
        );
        assert_eq!(
            output_color_space(HdrMode::Hdr10),
            OutputColorSpace::Itur2100Pq
        );
        assert_eq!(
            output_color_space(HdrMode::Hlg),
            OutputColorSpace::Itur2100Hlg
        );
        assert_eq!(output_color_space(HdrMode::Sdr), OutputColorSpace::Srgb);
        assert_eq!(edr_metadata_for(HdrMode::Hlg), EdrMetadataMode::Hlg);
        assert_eq!(edr_metadata_for(HdrMode::Sdr), EdrMetadataMode::None);

        // Non-P010 HDR source still gets a 10-bit EDR layer surface.
        let non_p010 = SourceColorInfo {
            pixel_format: SourcePixelFormat::Bgra8,
            ..pq_p010_source()
        };
        let plan = pixel_format_plan(
            HdrMode::Hdr10,
            non_p010,
            RendererImplementation::native_metal_edr(),
            ToneMappingMode::Bt2390,
            true,
        );
        assert_eq!(plan.decode, DecodeFormat::Bgra8);
        assert_eq!(plan.surface, SourceSurfaceFormat::Rgba16Float);
        assert_eq!(plan.layer_pixel_format, MetalPixelFormat::Rgba16Float);
        assert_eq!(plan.iosurface_format, CV_PIXEL_FORMAT_64_RGBA_HALF);
        assert_eq!(plan.color_space, OutputColorSpace::Itur2100Pq);
    }

    #[test]
    fn ten_bit_decode_requires_native_videotoolbox_implementation() {
        let source = pq_p010_source();
        assert_eq!(
            choose_decode_format(source, RendererImplementation::native_metal_edr()),
            DecodeFormat::P010VideoRange
        );
        assert_eq!(
            choose_decode_format(source, RendererImplementation::software_baseline()),
            DecodeFormat::Bgra8
        );
        let no_vt = RendererImplementation {
            videotoolbox_ten_bit_decode: false,
            ..RendererImplementation::native_metal_edr()
        };
        assert_eq!(choose_decode_format(source, no_vt), DecodeFormat::Bgra8);
        // 10-bit decode alone does not make an 8-bit SDR source P010.
        assert_eq!(
            choose_decode_format(
                SourceColorInfo::sdr_bgra8(),
                RendererImplementation::native_metal_edr()
            ),
            DecodeFormat::Bgra8
        );
    }

    #[test]
    fn error_mapping_returns_clean_messages_and_fallbacks() {
        let cases = [
            (
                RenderErrorCode::OpenGlContextFailed(10000),
                RenderStage::OpenGl,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::MetalDeviceUnavailable,
                RenderStage::Metal,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::MetalCommandQueueUnavailable,
                RenderStage::Metal,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::MetalLibraryCompilationFailed,
                RenderStage::Metal,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::MetalPipelineCreationFailed,
                RenderStage::Metal,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::MetalLayerUnavailable,
                RenderStage::CoreAnimation,
                RenderFallback::DowngradeToSdr,
            ),
            (
                RenderErrorCode::EdrMetadataUnavailable,
                RenderStage::CoreAnimation,
                RenderFallback::DowngradeToSdr,
            ),
            (
                RenderErrorCode::IosurfaceCreateFailed,
                RenderStage::Iosurface,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::IosurfaceLockFailed(-1),
                RenderStage::Iosurface,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::IosurfaceBindFailed(10000),
                RenderStage::Iosurface,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::MetalTextureFromIosurfaceFailed,
                RenderStage::Metal,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::CoreVideoTextureCacheFailed(-6660),
                RenderStage::CoreVideo,
                RenderFallback::DowngradeToSdr,
            ),
            (
                RenderErrorCode::VideoToolboxUnavailable,
                RenderStage::VideoToolbox,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::MpvRenderContextCreateFailed(-1),
                RenderStage::MpvRender,
                RenderFallback::UseSoftwareRenderer,
            ),
            (
                RenderErrorCode::MpvRenderFailed(-2),
                RenderStage::MpvRender,
                RenderFallback::SkipFrame,
            ),
            (
                RenderErrorCode::InvalidHdrPreference,
                RenderStage::Configuration,
                RenderFallback::UseDefaultPreference,
            ),
            (
                RenderErrorCode::UnsupportedPixelFormat,
                RenderStage::Metal,
                RenderFallback::UseSoftwareRenderer,
            ),
        ];
        for (code, stage, fallback) in cases {
            assert_eq!(code.stage(), stage, "{code:?}");
            assert_eq!(code.fallback(), fallback, "{code:?}");
            let message = map_render_error(code);
            assert!(!message.is_empty());
            assert!(message.contains(stage.as_str()), "{message}");
            assert_eq!(message, code.message());
        }
        assert!(map_render_error(RenderErrorCode::IosurfaceLockFailed(-1)).contains("-1"));
        assert!(map_render_error(RenderErrorCode::MpvRenderFailed(-2)).contains("-2"));
        assert!(
            map_render_error(RenderErrorCode::CoreVideoTextureCacheFailed(-6660)).contains("-6660")
        );
        assert_eq!(map_iosurface_status(0), Ok(()));
        assert_eq!(
            map_iosurface_status(-1),
            Err(RenderErrorCode::IosurfaceLockFailed(-1))
        );
        assert_eq!(map_corevideo_status(0), Ok(()));
        assert_eq!(
            map_corevideo_status(-6660),
            Err(RenderErrorCode::CoreVideoTextureCacheFailed(-6660))
        );
        assert_eq!(map_mpv_render_status(0, true), Ok(()));
        assert_eq!(
            map_mpv_render_status(-1, true),
            Err(RenderErrorCode::MpvRenderContextCreateFailed(-1))
        );
        assert_eq!(
            map_mpv_render_status(-2, false),
            Err(RenderErrorCode::MpvRenderFailed(-2))
        );
    }

    #[test]
    fn tone_mapping_mpv_parser_matches_shared_values() {
        for mode in ToneMappingMode::ALL {
            assert_eq!(tone_mapping_from_mpv_value(Some(mode.as_mpv_value())), mode);
            assert_eq!(tone_mapping_from_mpv_value(Some(mode.as_str())), mode);
        }
        assert_eq!(
            tone_mapping_from_mpv_value(Some("BT.2390")),
            ToneMappingMode::Bt2390
        );
        assert_eq!(tone_mapping_from_mpv_value(None), ToneMappingMode::Auto);
        assert_eq!(
            tone_mapping_from_mpv_value(Some("bogus")),
            ToneMappingMode::Auto
        );
    }

    #[test]
    fn dimensions_are_clamped_like_sw_and_egl() {
        assert_eq!(sanitize_dimensions(1280, 720), (1280, 720));
        assert_eq!(sanitize_dimensions(1, 1), (2, 2));
        assert_eq!(sanitize_dimensions(0, 0), (2, 2));
        assert_eq!(sanitize_dimensions(0, 720), (2, 720));
        assert_eq!(sanitize_dimensions(720, 0), (720, 2));
        assert_eq!(sanitize_dimensions(100_000, 100_000), (8192, 8192));
    }

    #[test]
    fn presentation_layer_state_clears_external_binding_on_detach() {
        let mut state = PresentationLayerState::new();
        assert!(!state.is_external_attached());
        assert!(state.has_configured_layer(true));
        assert!(!state.has_configured_layer(false));
        assert!(!state.should_use_edr(true, true));

        state.attach_external();
        assert!(state.is_external_attached());
        assert!(state.has_configured_layer(false));
        assert!(state.should_use_edr(true, true));
        assert!(!state.should_use_edr(false, true));
        assert!(!state.should_use_edr(true, false));

        state.detach();
        assert!(!state.is_external_attached());
        assert!(!state.should_use_edr(true, true));
        // Detaching returns to the owned internal layer; no external pointer
        // remains usable/configured.
        assert!(state.has_configured_layer(true));
        assert!(!state.has_configured_layer(false));

        // Re-attaching after detach works idempotently.
        state.attach_external();
        state.attach_external();
        assert!(state.is_external_attached());
        state.detach();
        state.detach();
        assert!(!state.is_external_attached());
    }

    #[test]
    fn display_capability_constructors_are_consistent() {
        let sdr = DisplayCapabilities::sdr_only();
        assert!(!sdr.edr_available);
        assert!(!sdr.supports_mode(HdrMode::Hdr10));
        assert!(sdr.supports_mode(HdrMode::Sdr));

        let no_edr = DisplayCapabilities::metal_without_edr();
        assert!(no_edr.metal_available);
        assert!(!no_edr.supports_mode(HdrMode::Hdr10));

        let hdr10 = DisplayCapabilities::edr_hdr10_only();
        assert!(hdr10.supports_mode(HdrMode::Hdr10));
        assert!(!hdr10.supports_mode(HdrMode::Hlg));

        let both = DisplayCapabilities::edr_hdr10_hlg();
        assert!(both.supports_mode(HdrMode::Hdr10));
        assert!(both.supports_mode(HdrMode::Hlg));

        let hlg_only = DisplayCapabilities::edr_hlg_only();
        assert!(!hlg_only.supports_mode(HdrMode::Hdr10));
        assert!(hlg_only.supports_mode(HdrMode::Hlg));
    }

    #[test]
    fn decide_tone_map_fallback_matches_negotiation() {
        let input = native_input(
            HdrPreference::Auto,
            pq_p010_source(),
            DisplayCapabilities::edr_hdr10_hlg(),
        );
        assert_eq!(
            decide_tone_map_fallback(&input),
            ToneMapDecision::Passthrough
        );
        assert_eq!(
            negotiate_hdr(&input).tone_map,
            decide_tone_map_fallback(&input)
        );

        let mut no_edr = input;
        no_edr.display = DisplayCapabilities::metal_without_edr();
        let expected = ToneMapDecision::ToneMapToSdr {
            operator: ToneMappingMode::Bt2390,
            reason: NegotiationReason::EdrUnavailable,
        };
        assert_eq!(decide_tone_map_fallback(&no_edr), expected);
        assert_eq!(negotiate_hdr(&no_edr).tone_map, expected);

        let sdr_input = native_input(
            HdrPreference::Auto,
            SourceColorInfo::sdr_bgra8(),
            DisplayCapabilities::sdr_only(),
        );
        assert_eq!(
            decide_tone_map_fallback(&sdr_input),
            ToneMapDecision::Passthrough
        );
        assert_eq!(
            negotiate_hdr(&sdr_input).tone_map,
            decide_tone_map_fallback(&sdr_input)
        );

        // Regression: forced SDR/Off on an HDR source must tone-map (not
        // report Passthrough), and negotiate_hdr must agree with the matrix.
        for (pref, reason) in [
            (HdrPreference::Sdr, NegotiationReason::ForcedSdr),
            (HdrPreference::Off, NegotiationReason::HdrDisabled),
        ] {
            let forced = native_input(pref, pq_p010_source(), DisplayCapabilities::edr_hdr10_hlg());
            let expected = ToneMapDecision::ToneMapToSdr {
                operator: ToneMappingMode::Bt2390,
                reason,
            };
            assert_eq!(decide_tone_map_fallback(&forced), expected);
            let negotiation = negotiate_hdr(&forced);
            assert_eq!(negotiation.tone_map, expected);
            assert_eq!(negotiation.output_mode, HdrMode::Sdr);
            assert_eq!(negotiation.reason, reason);
        }

        // Matrix and negotiation agree across the whole fallback matrix.
        for display in [
            DisplayCapabilities::sdr_only(),
            DisplayCapabilities::metal_without_edr(),
            DisplayCapabilities::edr_hdr10_only(),
            DisplayCapabilities::edr_hlg_only(),
            DisplayCapabilities::edr_hdr10_hlg(),
        ] {
            for source in [
                pq_p010_source(),
                hlg_p010_source(),
                SourceColorInfo::sdr_bgra8(),
            ] {
                for preference in HdrPreference::ALL {
                    let mut case = native_input(preference, source, display);
                    case.tone_mapping = ToneMappingMode::Spline;
                    let negotiation = negotiate_hdr(&case);
                    assert_eq!(
                        negotiation.tone_map,
                        decide_tone_map_fallback(&case),
                        "{preference:?} {display:?} {source:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn runtime_capabilities_only_claim_edr_when_layer_and_display_support_it() {
        let native = RendererImplementation::native_metal_edr();
        let edr_display = DisplayCapabilities::edr_hdr10_hlg();
        let hdr10_display = DisplayCapabilities::edr_hdr10_only();
        let sdr_display = DisplayCapabilities::metal_without_edr();

        // Default detached state: compiled native renderer is active for SDR
        // readback/tone mapping, but it must not advertise HDR/EDR/10-bit output.
        let detached =
            runtime_capability_report(native, RendererRuntimeState::detached(), edr_display);
        assert!(!detached.hdr);
        assert!(!detached.hdr10);
        assert!(!detached.hlg);
        assert!(!detached.edr_output);
        assert!(!detached.ten_bit_output);
        assert!(detached.metal_gpu_path);
        assert!(detached.tone_mapping);
        assert!(!detached.declares_parity_hdr());
        assert!(detached.parity.supports(ParityFeature::ToneMapping));

        // Attached layer on an EDR display reports the active HDR modes.
        let attached_edr =
            runtime_capability_report(native, RendererRuntimeState::attached(), edr_display);
        assert!(attached_edr.hdr);
        assert!(attached_edr.hdr10);
        assert!(attached_edr.hlg);
        assert!(attached_edr.edr_output);
        assert!(attached_edr.ten_bit_output);
        assert!(attached_edr.declares_parity_hdr());

        // Display capability limits still apply when attached.
        let attached_hdr10 =
            runtime_capability_report(native, RendererRuntimeState::attached(), hdr10_display);
        assert!(attached_hdr10.hdr);
        assert!(attached_hdr10.hdr10);
        assert!(!attached_hdr10.hlg);
        let attached_sdr =
            runtime_capability_report(native, RendererRuntimeState::attached(), sdr_display);
        assert!(!attached_sdr.hdr);
        assert!(!attached_sdr.edr_output);
        assert!(!attached_sdr.declares_parity_hdr());
        assert!(attached_sdr.metal_gpu_path);
        assert!(attached_sdr.tone_mapping);

        // Downgraded or fatal states fall back to safe SDR/tone-mapped claims.
        let downgraded =
            runtime_capability_report(native, RendererRuntimeState::downgraded(), edr_display);
        assert!(!downgraded.hdr);
        assert!(!downgraded.edr_output);
        assert!(!downgraded.ten_bit_output);
        assert!(downgraded.metal_gpu_path);
        assert!(downgraded.tone_mapping);
        assert!(!downgraded.declares_parity_hdr());

        let fatal = runtime_capability_report(native, RendererRuntimeState::fatal(), edr_display);
        assert!(!fatal.hdr);
        assert!(!fatal.edr_output);
        assert!(!fatal.metal_gpu_path);
        assert!(!fatal.ten_bit_decode);
        assert!(!fatal.ten_bit_output);
        assert!(fatal.tone_mapping);
        assert_eq!(
            fatal.implementation,
            RendererImplementation::software_baseline()
        );
        assert!(!fatal.declares_parity_hdr());
    }

    #[test]
    fn runtime_capabilities_never_invent_native_flags_for_software_base() {
        let software = RendererImplementation::software_baseline();
        let attached = runtime_capability_report(
            software,
            RendererRuntimeState::attached(),
            DisplayCapabilities::edr_hdr10_hlg(),
        );
        assert_eq!(attached.implementation, software);
        assert!(!attached.hdr);
        assert!(!attached.hdr10);
        assert!(!attached.hlg);
        assert!(!attached.edr_output);
        assert!(!attached.metal_gpu_path);
        assert!(!attached.ten_bit_decode);
        assert!(!attached.ten_bit_output);
        assert!(attached.tone_mapping);
        assert_eq!(
            attached.parity,
            ParityCapabilities::from_features([ParityFeature::ToneMapping])
        );
    }
}
