//! # lumina-backend-mpv
//!
//! libmpv playback backend for **Lumina Player**.
//!
//! * [`MpvBackend`] runs libmpv on a dedicated thread and implements the
//!   platform-neutral [`lumina_core::PlaybackBackend`] trait.
//! * Primary video path: headless EGL + OpenGL FBO rendering with
//!   asynchronous double-buffered PBO readback (`renderer_egl`). Hardware
//!   decoding (VA-API / NVDEC / Vulkan), YUV→BGRA conversion, HDR tone
//!   mapping, scaling and ASS subtitle compositing all happen on the GPU via
//!   libmpv.
//! * Fallback video path: `MPV_RENDER_API_TYPE_SW` via `libmpv2-sys`
//!   (`renderer_sw`) when EGL/OpenGL is unavailable.
//! * [`MpvBackend::frames`] exposes a [`FrameExchange`] holding the latest
//!   [`VideoFrame`] for the UI layer, which is deliberately UI-framework
//!   independent.
//!
//! `libmpv::render` frames are only produced when mpv's update callback
//! fires, so paused or idle playback performs zero uploads/renders.

mod analysis;
pub mod engine;
pub mod frame;
pub mod renderer_egl;
pub mod renderer_sw;
pub mod thumbnail;

pub use engine::{
    EngineConfig, MpvBackend, RendererKind, build_audio_eq_filter, build_audio_norm_filter,
    build_video_crop_filter, detect_subtitle_font, encode_bgra_frame,
};
pub use frame::{FrameExchange, PixelFormat, VideoFrame};
pub use thumbnail::{
    THUMBNAIL_CACHE_CAPACITY, THUMBNAIL_DEFAULT_HEIGHT, THUMBNAIL_MAX_HEIGHT, THUMBNAIL_MAX_WIDTH,
    THUMBNAIL_MIN_HEIGHT, ThumbnailFrame, ThumbnailService, thumbnail_bucket_secs,
    thumbnail_bucket_width, thumbnail_dimensions,
};

/// Convert a local filesystem path into a reversible `file://` URL for libmpv.
///
/// Libmpv accepts UTF-8 strings only; percent-encoding the raw OS bytes keeps
/// non-UTF-8 path components intact instead of replacing them with U+FFFD.
pub(crate) fn local_path_mpv_url(path: &std::path::Path) -> String {
    lumina_core::MediaSource::LocalPath(path.to_path_buf())
        .file_uri()
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}
