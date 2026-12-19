//! # lumina-backend-mpv
//!
//! libmpv playback backend for **Lumina Player**.
//!
//! * [`MpvBackend`] runs libmpv on a dedicated thread and implements the
//!   platform-neutral [`lumina_core::PlaybackBackend`] trait.
//! * Primary video paths: headless EGL + OpenGL FBO rendering with
//!   asynchronous double-buffered PBO readback on Linux desktop
//!   (`renderer_egl`), VideoToolbox-copy + IOSurface/Metal EDR rendering
//!   on macOS (`renderer_macos`), and headless WGL + OpenGL FBO rendering
//!   with asynchronous double-buffered PBO readback on Windows
//!   (`renderer_windows`). Hardware decoding uses copy-back modes
//!   (VA-API / NVDEC / Vulkan on Linux desktop, VideoToolbox on macOS,
//!   D3D11VA on Windows) so either a GPU renderer or the software fallback
//!   can read the decoded frames; YUV→BGRA conversion, HDR tone mapping,
//!   scaling and ASS subtitle compositing happen via libmpv.
//! * Fallback video path: `MPV_RENDER_API_TYPE_SW` via `libmpv2-sys`
//!   (`renderer_sw`) when the platform GPU renderer is unavailable, forced
//!   off, or the target has no GPU renderer. Capability reporting keys off
//!   [`RendererKind`] and the engine's [`EngineRenderer`] / [`PcmAnalysisHook`]
//!   contracts in [`engine::hooks`], so the software renderer does not advertise GPU-only
//!   features (`GlslShaders`, `ToneMapping`, `Deband`, `Interpolation`) or the
//!   live `Visualizer`.
//! * [`MpvBackend::frames`] exposes a [`FrameExchange`] holding the latest
//!   [`VideoFrame`] for the UI layer, which is deliberately UI-framework
//!   independent.
//!
//! `libmpv::render` frames are only produced when mpv's update callback
//! fires, so paused or idle playback performs zero uploads/renders.

mod analysis;
pub mod engine;
pub mod frame;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
pub mod renderer_egl;
#[cfg(target_os = "macos")]
pub mod renderer_macos;
pub mod renderer_sw;
#[cfg(target_os = "windows")]
pub mod renderer_windows;
pub mod thumbnail;
pub mod video_probe;

pub use engine::{
    CapabilityContractError, CapabilityDeclaration, CapabilityGroup, CapabilityReport,
    CapabilityStatus, CommandDegrade, ContractFeature, DegradePolicy, EngineCapability,
    EngineConfig, EngineFeatureAvailability, EngineRenderer, FEATURE_CONTRACTS, FeatureContract,
    MpvBackend, OwnerExemption, ParityTier, PcmAnalysisHook, RendererKind, UnavailabilityReason,
    build_audio_eq_filter, build_audio_norm_filter, build_video_crop_filter, command_warn_key,
    contract_entry, degrade_for_command, degrade_policy_for_feature, detect_subtitle_font,
    encode_bgra_frame, exemption_for_feature, pcm_analysis_backend_available,
};
pub use frame::{FrameExchange, PixelFormat, VideoFrame};
pub use thumbnail::{
    THUMBNAIL_CACHE_CAPACITY, THUMBNAIL_DEFAULT_HEIGHT, THUMBNAIL_MAX_HEIGHT, THUMBNAIL_MAX_WIDTH,
    THUMBNAIL_MIN_HEIGHT, ThumbnailFrame, ThumbnailService, thumbnail_bucket_secs,
    thumbnail_bucket_width, thumbnail_dimensions,
};
pub use video_probe::{VideoProbeMetadata, VideoProbeRequest, VideoProbeResult, VideoProbeWorker};

/// Convert a local filesystem path into a reversible `file://` URL for libmpv.
///
/// Libmpv accepts UTF-8 strings only; percent-encoding the raw OS bytes keeps
/// non-UTF-8 path components intact instead of replacing them with U+FFFD.
pub(crate) fn local_path_mpv_url(path: &std::path::Path) -> String {
    lumina_core::MediaSource::LocalPath(path.to_path_buf())
        .file_uri()
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

/// Minimum `mpv_client_api_version` where `loadfile` takes the 4-argument
/// `<url> <flags> <index> <options>` form (mpv 0.38 / libmpv API 2.3).
/// Older libmpv releases (e.g. 0.37 / API 2.2 on Ubuntu 24.04) use the
/// 3-argument `<url> <flags> <options>` form and reject 4 arguments with
/// `MPV_ERROR_INVALID_PARAMETER`.
const MPV_API_LOADFILE_INDEX: u64 = (2 << 16) | 3;

pub(crate) fn loadfile_uses_index_arg(api_version: u64) -> bool {
    api_version >= MPV_API_LOADFILE_INDEX
}

/// Execute `loadfile <path> replace` with optional per-file options, adapting
/// to the runtime libmpv API version's `loadfile` argument signature.
pub(crate) fn loadfile_replace(
    mpv: &libmpv2::Mpv,
    path: &str,
    options: Option<&str>,
) -> Result<(), libmpv2::Error> {
    let Some(options) = options else {
        return mpv.command("loadfile", &[path, "replace"]);
    };
    // SAFETY: `mpv_client_api_version` is a thread-safe pure query returning
    // the runtime libmpv API version packed as `(major << 16) | minor`.
    // `c_ulong` is `u64` on 64-bit Unix and `u32` on Windows/32-bit targets.
    #[allow(clippy::useless_conversion)]
    let api_version = u64::from(unsafe { libmpv2_sys::mpv_client_api_version() });
    if loadfile_uses_index_arg(api_version) {
        mpv.command("loadfile", &[path, "replace", "-1", options])
    } else {
        mpv.command("loadfile", &[path, "replace", options])
    }
}
