//! Shared engine hook contracts for platform-owned renderers and auxiliary
//! PCM analysis backends.
//!
//! The engine dispatch in [`super`] stays platform-neutral: it owns the
//! render thread loop, capability reporting and command wiring, while
//! platform modules provide renderer implementations and (on Unix today) the
//! auxiliary PCM analysis worker. This module documents and types the exact
//! hook surface those modules must provide so platform work can land without
//! editing shared capability logic.
//!
//! # Renderer hook (platform renderers)
//!
//! Built-in platform renderers in `renderer_egl.rs` (Linux desktop,
//! Anchor-owned) and `renderer_macos.rs` (macOS, Tiller-owned) implement
//! [`EngineRenderer`], so the contract stays compile-checked on those targets.
//! The macOS `MacRenderer<'a>` returns [`RendererKind::Metal`] and exposes its
//! post-setup fatal state through [`EngineRenderer::fatal_error`], which the
//! shared render loop reports once as a warning event.
//!
//! ## Windows (`renderer_windows.rs`, planned, Rudder-owned)
//!
//! The planned Windows WGL/ANGLE FBO+PBO renderer module
//! (`crates/lumina-backend-mpv/src/renderer_windows.rs`) is expected to expose
//! a renderer type (for example `pub struct WindowsRenderer<'a>`) with the
//! same constructor shape as [`crate::renderer_sw::SwRenderer`] and the Linux
//! `renderer_egl::EglRenderer`:
//!
//! ```text
//! pub unsafe fn new(
//!     mpv: &'a libmpv2::Mpv,
//!     width: u32,
//!     height: u32,
//!     on_update: impl Fn() + Send + Sync + 'static,
//! ) -> Result<Self, String>
//! ```
//!
//! and implement [`EngineRenderer`]. The renderer must:
//!
//! * Return a GPU [`RendererKind`] variant (`is_gpu() == true`) from
//!   [`EngineRenderer::renderer_kind`] and a human-readable label from
//!   [`RendererKind::label`]. Capability reporting keys off `is_gpu()`, not a
//!   platform name, so wiring the variant automatically re-enables GPU-only
//!   features.
//! * Never call libmpv APIs from `on_update`; wake the shared render loop only.
//! * Write top-down BGRA8 frames into the supplied [`FrameExchange`] and call
//!   `notify(generation)` after publishing a frame.
//! * Keep `update`, `render`, `flush_pending`, `has_pending`,
//!   `discard_pending` and `resize` semantics equivalent to the existing
//!   EGL/PBO and software renderers.
//!
//! When the module lands, the shared wiring points are: a
//! `#[cfg(target_os = "windows")] pub mod renderer_windows;` declaration in
//! `src/lib.rs`, a `#[cfg(target_os = "windows")]` variant plus match arms in
//! the private `Renderer` enum and `create_renderer` in `src/engine/mod.rs`
//! (with the existing [`SwRenderer`] fallback preserved), and the GPU
//! `RendererKind` variant. The renderer module itself remains Rudder-owned;
//! these hooks and [`EngineRenderer`] are implemented for the built-in
//! renderers so the contract stays compile-checked.
//!
//! # PCM analysis hook (`analysis.rs`, Anchor-owned)
//!
//! The engine already owns the control plane for the auxiliary visualizer
//! decoder: `engine_thread` spawns
//! `crate::analysis::AnalysisControl::spawn(analysis_exchange)`, and
//! `sync_audio_analysis`, command handled in `commands.rs` and the stats loop
//! call the methods captured by [`PcmAnalysisHook`] (`load`, `stop`,
//! `set_paused`, `seek_absolute`, `seek_relative`, `set_speed`). The worker
//! publishes `AnalysisFrame`s on the shared [`lumina_core::AudioAnalysisExchange`].
//!
//! `src/analysis.rs` currently compiles a FIFO-backed worker under `cfg(unix)`
//! and a no-op `AnalysisControl` under `cfg(not(unix))`. To enable Windows:
//!
//! 1. Anchor adds a Windows worker inside `src/analysis.rs` (for example a
//!    named-pipe/child-stdout/shared-memory implementation) behind the same
//!    `AnalysisControl` methods captured by [`PcmAnalysisHook`], selecting it
//!    with `#[cfg(target_os = "windows")]` while keeping the remaining-target
//!    no-op fallback. `load` receives the percent-encoded `file://` URL built
//!    by `local_path_mpv_url` (the main engine source is guaranteed to be a
//!    local audio-only path by `should_run_audio_analysis`), plus the current
//!    position/paused state.
//! 2. Once that lands, flip [`pcm_analysis_backend_available`] to include
//!    Windows (currently `cfg!(unix)` matches the no-op non-Unix stub) so
//!    capability reporting advertises `BackendFeature::Visualizer` on GPU
//!    renderers and [`EngineFeatureAvailability`](super::EngineFeatureAvailability)
//!    stops treating it as unavailable.
//!
//! No other engine API change is required: the Windows analysis branch only
//! needs to preserve the existing `AnalysisControl` surface.

use crate::frame::FrameExchange;

use super::{RendererKind, SwRenderer};

/// Per-frame hook surface the shared render thread expects from a renderer.
///
/// Implemented by the built-in software renderer, the Linux desktop EGL/PBO
/// renderer and the macOS Metal/IOSurface EDR renderer; planned platform
/// renderers (for example Rudder-owned `renderer_windows.rs`) implement the
/// same contract and are selected by `create_renderer`. Keep these methods
/// synchronous on the render thread; `update` returns the libmpv render update
/// flags.
pub trait EngineRenderer {
    /// Renderer kind reported to capability gating and diagnostics.
    fn renderer_kind(&self) -> RendererKind;

    /// Resize the offscreen render target in physical pixels.
    fn resize(&mut self, width: u32, height: u32) -> Result<(), String>;

    /// Render the current libmpv frame and publish it through `frames`.
    fn render(&mut self, frames: &FrameExchange, notify: &mut dyn FnMut(u64))
    -> Result<(), String>;

    /// Publish a previously started asynchronous readback, if any.
    fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String>;

    /// True when an asynchronous readback is still in flight.
    fn has_pending(&self) -> bool;

    /// Drop any in-flight asynchronous readback without publishing it.
    fn discard_pending(&mut self);

    /// Advance the libmpv render API update state and return its flags.
    fn update(&mut self) -> u64;

    /// Fatal post-setup renderer error that disabled frame output, if any.
    ///
    /// Renderers that cannot enter a fatal state keep the default `None`; only
    /// the macOS Metal renderer reports a fatal target-setup failure here so
    /// the shared render loop can surface it once.
    fn fatal_error(&self) -> Option<&str> {
        None
    }
}

impl EngineRenderer for SwRenderer {
    fn renderer_kind(&self) -> RendererKind {
        RendererKind::Software
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        SwRenderer::resize(self, width, height)
    }

    fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        SwRenderer::render(self, frames, notify)
    }

    fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        SwRenderer::flush_pending(self, frames, notify)
    }

    fn has_pending(&self) -> bool {
        SwRenderer::has_pending(self)
    }

    fn discard_pending(&mut self) {
        SwRenderer::discard_pending(self);
    }

    fn update(&mut self) -> u64 {
        SwRenderer::update(self)
    }
}

#[cfg(target_os = "macos")]
impl EngineRenderer for crate::renderer_macos::MacRenderer<'_> {
    fn renderer_kind(&self) -> RendererKind {
        RendererKind::Metal
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        crate::renderer_macos::MacRenderer::resize(self, width, height)
    }

    fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        crate::renderer_macos::MacRenderer::render(self, frames, notify)
    }

    fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        crate::renderer_macos::MacRenderer::flush_pending(self, frames, notify)
    }

    fn has_pending(&self) -> bool {
        crate::renderer_macos::MacRenderer::has_pending(self)
    }

    fn discard_pending(&mut self) {
        crate::renderer_macos::MacRenderer::discard_pending(self);
    }

    fn update(&mut self) -> u64 {
        crate::renderer_macos::MacRenderer::update(self)
    }

    fn fatal_error(&self) -> Option<&str> {
        crate::renderer_macos::MacRenderer::fatal_error(self)
    }
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
impl EngineRenderer for crate::renderer_egl::EglRenderer<'_> {
    fn renderer_kind(&self) -> RendererKind {
        RendererKind::EglPbo
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        crate::renderer_egl::EglRenderer::resize(self, width, height)
    }

    fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        crate::renderer_egl::EglRenderer::render(self, frames, notify)
    }

    fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        crate::renderer_egl::EglRenderer::flush_pending(self, frames, notify)
    }

    fn has_pending(&self) -> bool {
        crate::renderer_egl::EglRenderer::has_pending(self)
    }

    fn discard_pending(&mut self) {
        crate::renderer_egl::EglRenderer::discard_pending(self);
    }

    fn update(&mut self) -> u64 {
        crate::renderer_egl::EglRenderer::update(self)
    }
}

/// Control surface the shared engine expects from the auxiliary PCM analysis
/// worker.
///
/// `crate::analysis::AnalysisControl` implements this contract unchanged
/// (Unix FIFO today, no-op stub on other targets). Any future platform
/// backend behind `analysis.rs` must preserve the same lifecycle and parameter
/// sanitization semantics.
pub trait PcmAnalysisHook {
    /// Start or restart decoding `path` at `start_secs` in the requested
    /// paused/playing state.
    fn load(&self, path: &str, start_secs: f64, paused: bool);

    /// Pause or resume analysis pacing with main playback.
    fn set_paused(&self, paused: bool);

    /// Seek the analysis decoder to an absolute position in seconds.
    fn seek_absolute(&self, seconds: f64);

    /// Seek the analysis decoder relative to its current position.
    fn seek_relative(&self, delta: f64);

    /// Match the analysis decoder speed to playback speed.
    fn set_speed(&self, speed: f64);

    /// Stop the auxiliary decoder without tearing down the worker.
    fn stop(&self);
}

impl PcmAnalysisHook for crate::analysis::AnalysisControl {
    fn load(&self, path: &str, start_secs: f64, paused: bool) {
        crate::analysis::AnalysisControl::load(self, path, start_secs, paused);
    }

    fn set_paused(&self, paused: bool) {
        crate::analysis::AnalysisControl::set_paused(self, paused);
    }

    fn seek_absolute(&self, seconds: f64) {
        crate::analysis::AnalysisControl::seek_absolute(self, seconds);
    }

    fn seek_relative(&self, delta: f64) {
        crate::analysis::AnalysisControl::seek_relative(self, delta);
    }

    fn set_speed(&self, speed: f64) {
        crate::analysis::AnalysisControl::set_speed(self, speed);
    }

    fn stop(&self) {
        crate::analysis::AnalysisControl::stop(self);
    }
}

/// Whether the compiled auxiliary PCM analysis backend is functional on this
/// target.
///
/// `src/analysis.rs` (Anchor-owned) currently provides the worker on
/// `cfg(unix)` only; non-Unix targets compile a no-op `AnalysisControl`. This
/// predicate is the single availability hook consumed by
/// [`EngineFeatureAvailability`](super::EngineFeatureAvailability), so
/// capability reporting never advertises `Visualizer` while the worker is a
/// no-op. Update this predicate when the Windows analysis branch lands.
pub const fn pcm_analysis_backend_available() -> bool {
    cfg!(unix)
}
