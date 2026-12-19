//! Dedicated libmpv engine threads.
//!
//! The engine thread owns the `Mpv` instance and all command/event/property
//! plumbing, while a separate render thread owns the renderer (headless
//! EGL/WGL OpenGL with PBO readback, Metal, or the software fallback). Keeping
//! rendering off the thread that issues blocking libmpv commands and property
//! queries is required by the libmpv render API: the VO waits on the render
//! thread for each frame and only times out after 200 ms, so a pending frame
//! must be rendered before a synchronous core API call can stall or drop it.
//! The public [`MpvBackend`] handle only sends commands through a channel and
//! receives [`PlaybackEvent`]s / frame notifications through broadcast hubs.

pub mod capabilities;
mod commands;
mod events;
mod filters;
pub mod hooks;

#[cfg(test)]
mod tests;

use std::collections::{HashMap, VecDeque};
use std::ffi::CString;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, RecvTimeoutError, Sender, TryRecvError, bounded, unbounded};
use libmpv2::{Format, Mpv, MpvInitializer};
use libmpv2_sys as sys;
use lumina_core::{
    AdvancedConfig, AudioChannelMix, AudioConfig, AudioDeviceInfo, AudioEqualizer,
    AudioNormalization, ChapterInfo, Config, CoreError, DeinterlaceMode, HwDecCapabilities,
    HwDecMode, MediaStats, NetworkConfig, ParityCapabilities, PlaybackBackend, PlaybackCommand,
    PlaybackEvent, SubtitleConfig, ToneMappingMode, TrackInfo, VideoAdjustments, VideoConfig,
    VideoCropMode, VideoTransform, VisualizerMode, clamp_speed, clamp_volume,
    sanitize_extra_mpv_options,
};
// --- Audio Visuals, Tags & Groups ---
use lumina_core::{AudioAnalysisExchange, MediaSource};
use parking_lot::Mutex;

use crate::frame::FrameExchange;
#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
use crate::renderer_egl::EglRenderer;
#[cfg(target_os = "macos")]
use crate::renderer_macos::MacRenderer;
use crate::renderer_sw::SwRenderer;
#[cfg(target_os = "windows")]
use crate::renderer_windows::WindowsRenderer;

pub use capabilities::{
    CapabilityContractError, CapabilityDeclaration, CapabilityGroup, CapabilityReport,
    CapabilityStatus, CommandDegrade, ContractFeature, DegradePolicy, EngineCapability,
    EngineFeatureAvailability, FEATURE_CONTRACTS, FeatureContract, OwnerExemption, ParityTier,
    UnavailabilityReason, command_warn_key, contract_entry, degrade_for_command,
    degrade_policy_for_feature, exemption_for_feature,
};
use commands::handle_command;
use events::{
    ParsedMetadata, drain_mpv_events, get_flag_property, publish_stats, refresh_audio_devices,
    refresh_tracks,
};
use filters::{
    YtdlHeadersConfig, apply_audio_channel_mix_filter, apply_audio_norm_filter, apply_glsl_shaders,
    apply_http_header_fields, interpolation_tscale, interpolation_video_sync,
    network_options_with_headers_config, startup_language_options,
};
pub use filters::{
    build_audio_channel_mix_filter, build_audio_eq_filter, build_audio_mix_filter,
    build_audio_norm_filter, build_gapless_option, build_replaygain_options,
    build_software_rotate_filter, build_video_crop_filter, encode_bgra_frame,
};
pub use hooks::{EngineRenderer, PcmAnalysisHook, pcm_analysis_backend_available};

const OBS_PAUSE: u64 = 1;
const OBS_TIME_POS: u64 = 2;
const OBS_DURATION: u64 = 3;
const OBS_VOLUME: u64 = 4;
const OBS_MUTE: u64 = 5;
const OBS_SPEED: u64 = 6;
/// `eof-reached` only flips to true at end of file when `keep-open=yes`
/// (mpv defers MPV_EVENT_END_FILE until the file is unloaded in that mode).
const OBS_EOF_REACHED: u64 = 7;
/// `paused-for-cache` flips while network streams are buffering.
const OBS_PAUSED_FOR_CACHE: u64 = 8;
/// `cache-buffering-state` reports the buffering percentage (0-100).
const OBS_CACHE_BUFFERING: u64 = 9;
/// `chapter` reports the current zero-based chapter index (or -1).
const OBS_CHAPTER: u64 = 10;
/// `audio-device` reports the active audio output device identifier.
const OBS_AUDIO_DEVICE: u64 = 11;
/// `sub-text` reports the currently active subtitle text.
const OBS_SUB_TEXT: u64 = 12;
/// `sub-start` reports the active subtitle cue start in media seconds.
const OBS_SUB_START: u64 = 13;
/// `sub-end` reports the active subtitle cue end in media seconds.
const OBS_SUB_END: u64 = 14;
/// `metadata` reports container tags and live ICY stream metadata.
const OBS_METADATA: u64 = 15;

/// How often diagnostics are polled while a file is loaded.
const STATS_INTERVAL: Duration = Duration::from_millis(250);
/// Grace period before flushing the in-flight PBO when no new frame arrives.
const PBO_FLUSH_TIMEOUT: Duration = Duration::from_millis(4);
/// Idle heartbeat while no PBO is in flight.
const IDLE_HEARTBEAT: Duration = Duration::from_millis(50);

/// Which rendering path the engine selected.
///
/// Capability reporting keys off [`RendererKind::is_gpu`] rather than platform
/// names: [`RendererKind::Software`] omits GPU-only backend features from
/// [`MpvBackend::capabilities`] and marks them unavailable in
/// [`MpvBackend::capability_report`]. Platform GPU renderers (Linux desktop
/// EGL/PBO, Windows WGL/PBO and macOS Metal/IOSurface EDR) return `true` from
/// [`RendererKind::is_gpu`]; the software fallback remains
/// [`RendererKind::Software`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererKind {
    /// Headless EGL + OpenGL FBO with asynchronous double-buffered PBO readback.
    EglPbo,
    /// Headless WGL + OpenGL FBO with asynchronous double-buffered PBO readback.
    WglPbo,
    /// VideoToolbox-copy + IOSurface-backed FBO presented through Metal with
    /// optional EDR/HDR output.
    Metal,
    /// `MPV_RENDER_API_TYPE_SW` software fallback.
    Software,
}

impl RendererKind {
    /// Human readable label used in diagnostics and the stats overlay.
    pub fn label(self) -> &'static str {
        match self {
            Self::EglPbo => "EGL/OpenGL (FBO + double PBO)",
            Self::WglPbo => "WGL/OpenGL (FBO + double PBO)",
            Self::Metal => "Metal (IOSurface EDR)",
            Self::Software => "Software (libmpv SW)",
        }
    }

    /// True when hardware decoding and GPU compositing feed the frames.
    ///
    /// This is the single renderer-kind check used by capability gating; a
    /// platform GPU renderer must return `true` here so GPU-only features are
    /// advertised again without touching shared capability logic.
    pub fn is_gpu(self) -> bool {
        matches!(self, Self::EglPbo | Self::WglPbo | Self::Metal)
    }
}

/// Configuration for spawning the libmpv engine.
#[derive(Debug, Clone)]
pub struct EngineConfig {
    pub hwdec: HwDecMode,
    pub volume: f64,
    pub speed: f64,
    pub subtitles: SubtitleConfig,
    /// Video processing preferences (deinterlace, HDR tone mapping).
    pub video: VideoConfig,
    /// Audio output device and loudness normalization preferences.
    pub audio: AudioConfig,
    /// Streaming, yt-dlp, proxy, headers and cache settings.
    pub network: NetworkConfig,
    /// Advanced extra libmpv option overrides.
    pub advanced: AdvancedConfig,
    /// Initial offscreen render target size in physical pixels.
    pub initial_viewport: (u32, u32),
    /// Skip the platform GPU renderer (EGL/WGL/Metal) and use the software
    /// renderer (tests / `LUMINA_RENDERER=sw`).
    pub force_software_renderer: bool,
    /// Whether the audio-only visualizer needs the auxiliary PCM decoder.
    pub visualizer_enabled: bool,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self::from_config(&Config::default())
    }
}

impl EngineConfig {
    /// Derive engine settings from the user configuration.
    pub fn from_config(config: &Config) -> Self {
        let force_sw = std::env::var("LUMINA_RENDERER")
            .map(|value| value.eq_ignore_ascii_case("sw") || value.eq_ignore_ascii_case("software"))
            .unwrap_or(false);
        Self {
            hwdec: config.hwdec,
            volume: config.volume,
            speed: config.speed,
            subtitles: config.subtitles.clone(),
            video: config.video.clone(),
            audio: config.audio.clone(),
            network: config.network.clone(),
            advanced: config.advanced.clone(),
            initial_viewport: (1280, 720),
            force_software_renderer: force_sw,
            visualizer_enabled: config.appearance.visualizer_mode != VisualizerMode::Off,
        }
    }
}

/// Broadcast hub for events: every [`EventHub::subscribe`] call gets an
/// independent unbounded channel; disconnected receivers are pruned lazily.
pub(crate) struct EventHub<T> {
    subscribers: Arc<Mutex<Vec<Sender<T>>>>,
    retained: Arc<Mutex<Option<T>>>,
}

impl<T> Clone for EventHub<T> {
    fn clone(&self) -> Self {
        Self {
            subscribers: self.subscribers.clone(),
            retained: self.retained.clone(),
        }
    }
}

impl<T> Default for EventHub<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T> EventHub<T> {
    pub fn new() -> Self {
        Self {
            subscribers: Arc::new(Mutex::new(Vec::new())),
            retained: Arc::new(Mutex::new(None)),
        }
    }
}

impl<T: Clone> EventHub<T> {
    pub fn subscribe(&self) -> Receiver<T> {
        let (tx, rx) = unbounded();
        let mut subscribers = self.subscribers.lock();
        if let Some(retained) = self.retained.lock().clone() {
            let _ = tx.send(retained);
        }
        subscribers.push(tx);
        rx
    }

    pub fn publish(&self, event: &T) {
        let mut subscribers = self.subscribers.lock();
        subscribers.retain(|tx| tx.send(event.clone()).is_ok());
    }

    /// Publish an event and retain the latest copy so subscribers created
    /// later (e.g. a controller subscribing after engine startup) still
    /// observe it.
    pub fn publish_retained(&self, event: &T) {
        let mut subscribers = self.subscribers.lock();
        *self.retained.lock() = Some(event.clone());
        subscribers.retain(|tx| tx.send(event.clone()).is_ok());
    }
}

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
enum EngineMessage {
    Command(PlaybackCommand),
    Shutdown,
}

/// Handle to the libmpv playback engine.
///
/// Implements [`PlaybackBackend`]: commands are sent to the dedicated engine
/// thread, events arrive on receivers returned by `subscribe_events`, and the
/// latest rendered frame is available through [`MpvBackend::frames`].
pub struct MpvBackend {
    command_tx: Sender<EngineMessage>,
    event_hub: EventHub<PlaybackEvent>,
    frame_hub: EventHub<u64>,
    frames: FrameExchange,
    renderer_kind: RendererKind,
    thread: Mutex<Option<JoinHandle<()>>>,
    shutdown: AtomicBool,
    // --- Audio Visuals, Tags & Groups ---
    analysis: AudioAnalysisExchange,
}

impl MpvBackend {
    /// Spawn the engine thread and wait until libmpv and the renderer are ready.
    pub fn spawn(config: EngineConfig) -> Result<Self, CoreError> {
        let event_hub = EventHub::new();
        let frame_hub = EventHub::new();
        let frames = FrameExchange::new();
        // --- Audio Visuals, Tags & Groups ---
        let analysis = AudioAnalysisExchange::new();
        let thread_analysis = analysis.clone();
        let (command_tx, command_rx) = unbounded();
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel::<Result<RendererKind, String>>(1);

        let thread_event_hub = event_hub.clone();
        let thread_frame_hub = frame_hub.clone();
        let thread_frames = frames.clone();
        let thread = thread::Builder::new()
            .name("lumina-mpv".to_string())
            .spawn(move || {
                engine_thread(
                    config,
                    command_rx,
                    thread_event_hub,
                    thread_frame_hub,
                    thread_frames,
                    thread_analysis,
                    ready_tx,
                );
            })
            .map_err(|err| {
                CoreError::Backend(format!("failed to spawn mpv engine thread: {err}"))
            })?;

        match ready_rx.recv() {
            Ok(Ok(renderer_kind)) => Ok(Self {
                command_tx,
                event_hub,
                frame_hub,
                frames,
                renderer_kind,
                thread: Mutex::new(Some(thread)),
                shutdown: AtomicBool::new(false),
                // --- Audio Visuals, Tags & Groups ---
                analysis,
            }),
            Ok(Err(message)) => {
                let _ = thread.join();
                Err(CoreError::Backend(message))
            }
            Err(_) => {
                let _ = thread.join();
                Err(CoreError::Backend(
                    "mpv engine thread exited during startup".to_string(),
                ))
            }
        }
    }

    /// Handle to the lock-light latest-frame exchange for the GPU canvas.
    pub fn frames(&self) -> FrameExchange {
        self.frames.clone()
    }

    // --- Audio Visuals, Tags & Groups ---
    /// Handle to the lock-light audio analysis exchange for the visualizer.
    pub fn analysis(&self) -> AudioAnalysisExchange {
        self.analysis.clone()
    }

    /// Notifications carrying the generation of every published frame.
    pub fn subscribe_frames(&self) -> Receiver<u64> {
        self.frame_hub.subscribe()
    }

    /// Which rendering path is active.
    pub fn renderer_kind(&self) -> RendererKind {
        self.renderer_kind
    }

    /// Canonical P2/P3 capability report for the libmpv desktop GPU reference.
    ///
    /// The desktop GPU reference supports every feature in [`FEATURE_CONTRACTS`],
    /// including the desktop implementations of features that are owner-approved
    /// mobile exemptions. It is equivalent to [`CapabilityReport::full_supported`]
    /// and to [`Self::contract_capability_report_for_renderer`] for a GPU
    /// renderer with an available PCM analysis backend. Live backend instances
    /// must use [`Self::capability_report`], which accounts for the active
    /// renderer and compiled auxiliary backends instead of keying behavior on a
    /// platform name.
    pub fn contract_capability_report() -> CapabilityReport {
        CapabilityReport::full_supported()
    }

    /// Canonical P2/P3 contract report for a specific renderer kind.
    ///
    /// [`RendererKind::Software`] marks GPU-only features (`GlslShaders`,
    /// `Deband`, `Interpolation`, `ToneMapping`) and `Visualizer` unavailable
    /// with [`UnavailabilityReason::RendererLimitation`]; GPU renderers report
    /// them supported when the compiled PCM analysis backend is available.
    pub fn contract_capability_report_for_renderer(kind: RendererKind) -> CapabilityReport {
        CapabilityReport::for_availability(EngineFeatureAvailability::for_renderer(kind))
    }

    /// Contract report for this live backend instance.
    pub fn capability_report(&self) -> CapabilityReport {
        Self::contract_capability_report_for_renderer(self.renderer_kind)
    }

    /// Host-facing P2/P3 parity flags for this live backend instance, derived
    /// from [`Self::capabilities`] and [`Self::capability_report`].
    ///
    /// On the shared software renderer this omits GPU-dependent flags such as
    /// [`lumina_core::ParityFeature::ToneMapping`]; the report and playback
    /// capability projections stay consistent.
    pub fn parity_capabilities(&self) -> ParityCapabilities {
        self.capability_report()
            .parity_capabilities(&self.capabilities())
    }

    /// Subscribe to [`PlaybackEvent`]s (same as the trait method).
    #[allow(clippy::should_implement_trait)]
    pub fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        self.event_hub.subscribe()
    }

    fn shutdown_engine(&self) {
        if self.shutdown.swap(true, Ordering::SeqCst) {
            return;
        }
        tracing::info!("shutdown requested");
        let _ = self.command_tx.send(EngineMessage::Shutdown);
        if let Some(handle) = self.thread.lock().take() {
            tracing::info!("shutdown: joining engine thread");
            let _ = handle.join();
            tracing::info!("shutdown: engine thread joined");
        }
    }
}

/// Platform decoder families reported by [`platform_hwdec_capabilities`].
///
/// Kept as a plain enum so unit tests on any host can verify every target's
/// declared mode list, including the Windows `D3d11va` arm, instead of only
/// asserting the compiled target's branch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum HwDecPlatform {
    Windows,
    MacOs,
    LinuxDesktop,
    Other,
}

fn current_hwdec_platform() -> HwDecPlatform {
    if cfg!(target_os = "windows") {
        HwDecPlatform::Windows
    } else if cfg!(target_os = "macos") {
        HwDecPlatform::MacOs
    } else if cfg!(all(target_os = "linux", not(target_env = "ohos"))) {
        HwDecPlatform::LinuxDesktop
    } else {
        HwDecPlatform::Other
    }
}

/// Hardware decoding modes reported for the current build target.
///
/// No runtime probe is performed: `AutoSafe` lets libmpv fall back to software
/// when no GPU decoder is usable, and explicit modes reflect the copy-back
/// decoder families available on each platform. Windows advertises
/// `HwDecMode::D3d11va` (`hwdec=d3d11va-copy`, landed in the shared contract
/// by Compass PR #140) alongside `AutoSafe` and `Off`.
///
/// Hwdec modes are decoder-family capabilities, not GPU-compositing
/// capabilities, so they are deliberately not gated on the active renderer.
/// Every advertised explicit mode is a copy-back decoder that delivers
/// CPU-readable frames to either the platform GPU renderer or the shared
/// software fallback; on Windows `d3d11va-copy` therefore remains valid with
/// `SwRenderer` when WGL setup fails or `LUMINA_RENDERER=sw` is set. GPU-only
/// features (`GlslShaders`, `Deband`, `Interpolation`, `ToneMapping`,
/// `Visualizer`) stay gated separately by [`RendererKind::is_gpu`].
///
/// D3D11VA decoding is declared from the Windows decoder family without a
/// runtime probe; actual device behavior (including any libmpv fallback when
/// an explicit decoder is unavailable) remains unverified on Windows hardware.
fn hwdec_capabilities_for_platform(platform: HwDecPlatform) -> HwDecCapabilities {
    let mut modes = vec![HwDecMode::AutoSafe];
    match platform {
        HwDecPlatform::Windows => modes.push(HwDecMode::D3d11va),
        HwDecPlatform::MacOs => modes.push(HwDecMode::VideoToolbox),
        HwDecPlatform::LinuxDesktop => {
            modes.extend([HwDecMode::VaApi, HwDecMode::NvDec, HwDecMode::Vulkan])
        }
        HwDecPlatform::Other => {}
    }
    modes.push(HwDecMode::Off);
    HwDecCapabilities { modes }
}

fn platform_hwdec_capabilities() -> HwDecCapabilities {
    hwdec_capabilities_for_platform(current_hwdec_platform())
}

impl PlaybackBackend for MpvBackend {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        if self.shutdown.load(Ordering::SeqCst) {
            return Err(CoreError::Backend(
                "mpv engine has been shut down".to_string(),
            ));
        }
        self.command_tx
            .send(EngineMessage::Command(cmd))
            .map_err(|_| CoreError::Backend("mpv engine thread is not running".to_string()))
    }

    fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        self.event_hub.subscribe()
    }

    fn shutdown(&self) {
        self.shutdown_engine();
    }

    fn sequences_events(&self) -> bool {
        true
    }

    fn hwdec_capabilities(&self) -> HwDecCapabilities {
        platform_hwdec_capabilities()
    }

    fn capabilities(&self) -> lumina_core::PlaybackCapabilities {
        EngineFeatureAvailability::for_renderer(self.renderer_kind)
            .playback_capabilities(self.hwdec_capabilities())
    }
}

impl Drop for MpvBackend {
    fn drop(&mut self) {
        self.shutdown_engine();
    }
}

// ---------------------------------------------------------------------------
// Renderer dispatch
// ---------------------------------------------------------------------------

#[allow(clippy::large_enum_variant)]
enum Renderer<'a> {
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    Gpu(EglRenderer<'a>),
    #[cfg(target_os = "windows")]
    Windows(WindowsRenderer<'a>),
    #[cfg(target_os = "macos")]
    Metal(MacRenderer<'a>),
    Sw(SwRenderer),
    // Keeps `'a` used when no platform GPU renderer variant is compiled in.
    #[cfg(all(
        not(target_os = "macos"),
        not(target_os = "windows"),
        not(all(target_os = "linux", not(target_env = "ohos")))
    ))]
    #[allow(dead_code)]
    Lifetime(std::marker::PhantomData<&'a ()>),
}

impl Renderer<'_> {
    fn kind(&self) -> RendererKind {
        match self {
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Self::Gpu(_) => RendererKind::EglPbo,
            #[cfg(target_os = "windows")]
            Self::Windows(_) => RendererKind::WglPbo,
            #[cfg(target_os = "macos")]
            Self::Metal(_) => RendererKind::Metal,
            Self::Sw(_) => RendererKind::Software,
            #[cfg(all(
                not(target_os = "macos"),
                not(target_os = "windows"),
                not(all(target_os = "linux", not(target_env = "ohos")))
            ))]
            Self::Lifetime(_) => unreachable!("GPU renderer variant is unavailable on this target"),
        }
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        match self {
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Self::Gpu(renderer) => renderer.resize(width, height),
            #[cfg(target_os = "windows")]
            Self::Windows(renderer) => renderer.resize(width, height),
            #[cfg(target_os = "macos")]
            Self::Metal(renderer) => renderer.resize(width, height),
            Self::Sw(renderer) => renderer.resize(width, height),
            #[cfg(all(
                not(target_os = "macos"),
                not(target_os = "windows"),
                not(all(target_os = "linux", not(target_env = "ohos")))
            ))]
            Self::Lifetime(_) => unreachable!("GPU renderer variant is unavailable on this target"),
        }
    }

    fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        match self {
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Self::Gpu(renderer) => renderer.render(frames, notify),
            #[cfg(target_os = "windows")]
            Self::Windows(renderer) => renderer.render(frames, notify),
            #[cfg(target_os = "macos")]
            Self::Metal(renderer) => renderer.render(frames, notify),
            Self::Sw(renderer) => renderer.render(frames, notify),
            #[cfg(all(
                not(target_os = "macos"),
                not(target_os = "windows"),
                not(all(target_os = "linux", not(target_env = "ohos")))
            ))]
            Self::Lifetime(_) => unreachable!("GPU renderer variant is unavailable on this target"),
        }
    }

    fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        match self {
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Self::Gpu(renderer) => renderer.flush_pending(frames, notify),
            #[cfg(target_os = "windows")]
            Self::Windows(renderer) => renderer.flush_pending(frames, notify),
            #[cfg(target_os = "macos")]
            Self::Metal(renderer) => renderer.flush_pending(frames, notify),
            Self::Sw(renderer) => renderer.flush_pending(frames, notify),
            #[cfg(all(
                not(target_os = "macos"),
                not(target_os = "windows"),
                not(all(target_os = "linux", not(target_env = "ohos")))
            ))]
            Self::Lifetime(_) => unreachable!("GPU renderer variant is unavailable on this target"),
        }
    }

    fn has_pending(&self) -> bool {
        match self {
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Self::Gpu(renderer) => renderer.has_pending(),
            #[cfg(target_os = "windows")]
            Self::Windows(renderer) => renderer.has_pending(),
            #[cfg(target_os = "macos")]
            Self::Metal(renderer) => renderer.has_pending(),
            Self::Sw(renderer) => renderer.has_pending(),
            #[cfg(all(
                not(target_os = "macos"),
                not(target_os = "windows"),
                not(all(target_os = "linux", not(target_env = "ohos")))
            ))]
            Self::Lifetime(_) => unreachable!("GPU renderer variant is unavailable on this target"),
        }
    }

    fn discard_pending(&mut self) {
        match self {
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Self::Gpu(renderer) => renderer.discard_pending(),
            #[cfg(target_os = "windows")]
            Self::Windows(renderer) => renderer.discard_pending(),
            #[cfg(target_os = "macos")]
            Self::Metal(renderer) => renderer.discard_pending(),
            Self::Sw(renderer) => renderer.discard_pending(),
            #[cfg(all(
                not(target_os = "macos"),
                not(target_os = "windows"),
                not(all(target_os = "linux", not(target_env = "ohos")))
            ))]
            Self::Lifetime(_) => unreachable!("GPU renderer variant is unavailable on this target"),
        }
    }

    fn update(&mut self) -> u64 {
        match self {
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Self::Gpu(renderer) => renderer.update(),
            #[cfg(target_os = "windows")]
            Self::Windows(renderer) => renderer.update(),
            #[cfg(target_os = "macos")]
            Self::Metal(renderer) => renderer.update(),
            Self::Sw(renderer) => renderer.update(),
            #[cfg(all(
                not(target_os = "macos"),
                not(target_os = "windows"),
                not(all(target_os = "linux", not(target_env = "ohos")))
            ))]
            Self::Lifetime(_) => unreachable!("GPU renderer variant is unavailable on this target"),
        }
    }

    /// Fatal renderer error that disabled frame output, if any.
    ///
    /// Only the macOS Metal renderer can enter this state after setup; the
    /// other renderers always return `None`, so their error handling is
    /// unchanged.
    fn fatal_error(&self) -> Option<String> {
        match self {
            #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
            Self::Gpu(_) => None,
            #[cfg(target_os = "windows")]
            Self::Windows(_) => None,
            #[cfg(target_os = "macos")]
            Self::Metal(renderer) => renderer.fatal_error().map(str::to_owned),
            Self::Sw(_) => None,
            #[cfg(all(
                not(target_os = "macos"),
                not(target_os = "windows"),
                not(all(target_os = "linux", not(target_env = "ohos")))
            ))]
            Self::Lifetime(_) => None,
        }
    }
}

/// Combined live subtitle cue state published to the core.
#[derive(Debug, Clone, Default, PartialEq)]
struct ActiveSubtitleCue {
    text: Option<String>,
    start_secs: Option<f64>,
    end_secs: Option<f64>,
}

/// Mutable per-session state owned by the engine thread.
struct EngineState {
    media_loaded: bool,
    /// True once the loaded file is known to have a video track. Audio-only
    /// files never publish frames (the UI shows the album-art view instead).
    has_video: bool,
    loaded_video_size: Option<(u32, u32)>,
    /// Whether the EOF of the current file was already reported through the
    /// `eof-reached` property (so a deferred END_FILE is not reported twice).
    eof_emitted: bool,
    /// True while libmpv still has the current file resident but parked at
    /// natural EOF (`keep-open=yes` keeps the ended file loaded). Unlike
    /// `media_loaded`, this allows post-EOF seeks/frame steps to resume the
    /// file rather than being silently dropped.
    at_eof: bool,
    /// Track availability of the file parked at natural EOF so resuming it
    /// restores active video/audio state.
    eof_has_video: bool,
    eof_has_audio: bool,
    last_position: f64,
    last_duration: f64,
    volume: f64,
    muted: bool,
    speed: f64,
    last_tracks: Option<(Vec<TrackInfo>, Vec<TrackInfo>)>,
    last_metadata: Option<ParsedMetadata>,
    last_stats: Option<MediaStats>,
    last_stats_at: Option<Instant>,
    force_redraw: bool,
    viewport: (u32, u32),
    buffering: bool,
    buffering_percent: Option<u8>,
    chapters: Vec<ChapterInfo>,
    video_transform: VideoTransform,
    /// Session-scoped color adjustments retained across file loads.
    video_adjustments: VideoAdjustments,
    video_deinterlace: DeinterlaceMode,
    tone_mapping: ToneMappingMode,
    /// Session-scoped equalizer retained across file loads.
    audio_eq: AudioEqualizer,
    /// Session-scoped loudness normalization retained across file loads.
    audio_normalization: AudioNormalization,
    last_audio_devices: Option<(Vec<AudioDeviceInfo>, String)>,
    audio_delay: f64,
    // --- Audio Visuals, Tags & Groups ---
    loaded_source: Option<MediaSource>,
    analysis: Option<crate::analysis::AnalysisControl>,
    visualizer_enabled: bool,
    has_audio: bool,
    // --- Audiophile Engine ---
    audio_channel_mix: AudioChannelMix,
    crossfade_gain: f32,
    // --- Subtitle Study Tools ---
    last_external_subtitle: Option<std::path::PathBuf>,
    live_subtitle_text: Option<String>,
    live_subtitle_start: Option<f64>,
    live_subtitle_end: Option<f64>,
    live_subtitle_dirty: bool,
    published_subtitle_cue: ActiveSubtitleCue,
    // --- Video Crop, Export & Danmaku ---
    video_crop: VideoCropMode,
    auto_crop_pending: bool,
    /// Playlist entry id expected for the most recent `Load` command while
    /// stale mpv events from the previous file are being discarded.
    awaiting_start_entry_id: Option<i64>,
    /// After a `Stop` (or a failed `Load` command), ignore mpv events until the
    /// next load command installs a new expected entry id.
    discard_events_until_load: bool,
    /// Requested hardware decoding mode currently applied to libmpv.
    hwdec_mode: HwDecMode,
    /// Temporary yt-dlp config file for multi-header custom HTTP headers.
    ytdl_headers_config: Option<YtdlHeadersConfig>,
}

impl EngineState {
    fn new(config: &EngineConfig) -> Self {
        Self {
            media_loaded: false,
            has_video: false,
            loaded_video_size: None,
            eof_emitted: false,
            at_eof: false,
            eof_has_video: false,
            eof_has_audio: false,
            last_position: 0.0,
            last_duration: 0.0,
            volume: clamp_volume(config.volume),
            muted: false,
            speed: clamp_speed(config.speed),
            last_tracks: None,
            last_metadata: None,
            last_stats: None,
            last_stats_at: None,
            force_redraw: false,
            viewport: config.initial_viewport,
            buffering: false,
            buffering_percent: None,
            chapters: Vec::new(),
            video_transform: VideoTransform::default(),
            video_adjustments: VideoAdjustments::default(),
            video_deinterlace: config.video.deinterlace,
            tone_mapping: config.video.tone_mapping,
            audio_eq: AudioEqualizer::default(),
            audio_normalization: config.audio.normalization,
            last_audio_devices: None,
            audio_delay: 0.0,
            // --- Audio Visuals, Tags & Groups ---
            loaded_source: None,
            analysis: None,
            visualizer_enabled: config.visualizer_enabled,
            has_audio: false,
            // --- Audiophile Engine ---
            audio_channel_mix: config.audio.channel_mix,
            crossfade_gain: 1.0,
            // --- Subtitle Study Tools ---
            last_external_subtitle: None,
            live_subtitle_text: None,
            live_subtitle_start: None,
            live_subtitle_end: None,
            live_subtitle_dirty: false,
            published_subtitle_cue: ActiveSubtitleCue::default(),
            // --- Video Crop, Export & Danmaku ---
            video_crop: VideoCropMode::Off,
            auto_crop_pending: false,
            awaiting_start_entry_id: None,
            discard_events_until_load: false,
            hwdec_mode: config.hwdec,
            ytdl_headers_config: None,
        }
    }
}

fn sanitize_subtitle_time(value: Option<f64>) -> Option<f64> {
    value.filter(|value| value.is_finite() && *value >= 0.0)
}

impl EngineState {
    /// True when libmpv holds a file that accepts seek/frame-step commands,
    /// including a file parked at natural EOF under keep-open.
    fn has_loaded_file(&self) -> bool {
        self.media_loaded || self.at_eof
    }

    /// True when the resident file (including one parked at natural EOF) has
    /// a video track.
    fn has_loaded_video(&self) -> bool {
        self.has_video || (self.at_eof && self.eof_has_video)
    }

    /// Leave the natural-EOF keep-open hold before a seek or frame step so the
    /// resumed file renders and reports progress again and can emit a later
    /// EOF. `resume_playback` clears mpv's EOF pause for seeks.
    fn resume_from_eof(&mut self, mpv: &Mpv, resume_playback: bool) {
        if !self.at_eof {
            return;
        }
        self.at_eof = false;
        self.media_loaded = true;
        self.eof_emitted = false;
        self.has_video = self.eof_has_video;
        self.has_audio = self.eof_has_audio;
        self.eof_has_video = false;
        self.eof_has_audio = false;
        self.force_redraw = self.has_video;
        if resume_playback {
            let _ = mpv.set_property("pause", false);
        }
    }

    fn current_live_subtitle_cue(&self) -> ActiveSubtitleCue {
        let (start_secs, end_secs) = match (self.live_subtitle_start, self.live_subtitle_end) {
            (Some(start), Some(end)) if start >= 0.0 && end > start => (Some(start), Some(end)),
            _ => (None, None),
        };
        ActiveSubtitleCue {
            text: self.live_subtitle_text.clone(),
            start_secs,
            end_secs,
        }
    }

    fn publish_live_subtitle_cue(&mut self, event_hub: &EventHub<PlaybackEvent>) {
        let cue = self.current_live_subtitle_cue();
        if cue != self.published_subtitle_cue {
            self.published_subtitle_cue = cue.clone();
            event_hub.publish(&PlaybackEvent::ActiveSubtitleCueChanged {
                text: cue.text,
                start_secs: cue.start_secs,
                end_secs: cue.end_secs,
            });
        }
    }

    fn set_live_subtitle_text(&mut self, text: Option<String>) {
        self.live_subtitle_text = text.filter(|text| !text.is_empty());
        self.live_subtitle_dirty = true;
    }

    fn set_live_subtitle_start(&mut self, start: Option<f64>) {
        self.live_subtitle_start = sanitize_subtitle_time(start);
        self.live_subtitle_dirty = true;
    }

    fn set_live_subtitle_end(&mut self, end: Option<f64>) {
        self.live_subtitle_end = sanitize_subtitle_time(end);
        self.live_subtitle_dirty = true;
    }

    /// Publish at most one coherent cue snapshot per mpv event drain.
    fn flush_live_subtitle_cue(&mut self, event_hub: &EventHub<PlaybackEvent>) {
        if !self.live_subtitle_dirty {
            return;
        }
        self.live_subtitle_dirty = false;
        self.publish_live_subtitle_cue(event_hub);
    }

    fn clear_live_subtitle_cue(&mut self, event_hub: &EventHub<PlaybackEvent>) {
        self.live_subtitle_text = None;
        self.live_subtitle_start = None;
        self.live_subtitle_end = None;
        self.live_subtitle_dirty = false;
        self.publish_live_subtitle_cue(event_hub);
    }
}

fn should_run_audio_analysis(
    visualizer_enabled: bool,
    media_loaded: bool,
    has_video: bool,
    has_audio: bool,
    source: Option<&MediaSource>,
) -> bool {
    visualizer_enabled
        && media_loaded
        && !has_video
        && has_audio
        && matches!(source, Some(MediaSource::LocalPath(_)))
}

/// Start, stop or restart the auxiliary PCM analysis decoder so it only runs
/// for local audio files while the visualizer is enabled. Network streams and
/// video files never spawn a second decoder.
fn apply_initial_analysis_speed(state: &EngineState) {
    if let Some(analysis) = &state.analysis {
        analysis.set_speed(state.speed);
    }
}

fn sync_audio_analysis(mpv: &Mpv, state: &mut EngineState) {
    let local_path = match &state.loaded_source {
        Some(MediaSource::LocalPath(path)) => Some(crate::local_path_mpv_url(path)),
        _ => None,
    };
    let should_run = should_run_audio_analysis(
        state.visualizer_enabled,
        state.media_loaded,
        state.has_video,
        state.has_audio,
        state.loaded_source.as_ref(),
    );
    if should_run {
        if let (Some(analysis), Some(path)) = (&state.analysis, local_path) {
            let position = mpv
                .get_property::<f64>("time-pos")
                .ok()
                .filter(|value| value.is_finite())
                .unwrap_or(0.0)
                .max(0.0);
            let paused = get_flag_property(mpv, "pause").unwrap_or(false);
            analysis.load(&path, position, paused);
            analysis.set_speed(state.speed);
        }
    } else if let Some(analysis) = &state.analysis {
        analysis.stop();
    }
}

fn set_buffering(
    state: &mut EngineState,
    buffering: bool,
    percent: Option<u8>,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let percent = if buffering { percent } else { None };
    if state.buffering != buffering || state.buffering_percent != percent {
        state.buffering = buffering;
        state.buffering_percent = percent;
        event_hub.publish(&PlaybackEvent::BufferingChanged { buffering, percent });
    }
}

#[cfg(any(all(target_os = "linux", not(target_env = "ohos")), test))]
const CJK_FALLBACK_FONTS: [&str; 6] = [
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK JP",
    "Source Han Sans SC",
    "WenQuanYi Micro Hei",
    "Droid Sans Fallback",
];

/// CJK and system fallback families shipped with standard Windows
/// installations (plus common user-installed Noto/Source Han families),
/// checked in order by the GDI font probe. Kept separate from the Linux list
/// so the pure resolver can be unit-tested on every host.
#[cfg(any(target_os = "windows", test))]
const WINDOWS_CJK_FALLBACK_FONTS: [&str; 14] = [
    "Microsoft YaHei",
    "Microsoft YaHei UI",
    "DengXian",
    "SimHei",
    "SimSun",
    "NSimSun",
    "Microsoft JhengHei",
    "Yu Gothic UI",
    "Meiryo",
    "Malgun Gothic",
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK JP",
    "Source Han Sans SC",
];

/// CJK and system fallback families shipped with standard macOS
/// installations (plus common user-installed Noto/Source Han families),
/// checked in order by the CoreText font probe. Kept separate from the Linux
/// and Windows lists so the pure resolver can be unit-tested on every host.
#[cfg(any(target_os = "macos", test))]
const MACOS_CJK_FALLBACK_FONTS: [&str; 15] = [
    "PingFang SC",
    "PingFang TC",
    "PingFang HK",
    "Hiragino Sans GB",
    "Heiti SC",
    "Heiti TC",
    "STHeiti",
    "Songti SC",
    "Songti TC",
    "Noto Sans CJK SC",
    "Noto Sans CJK TC",
    "Noto Sans CJK JP",
    "Source Han Sans SC",
    "Hiragino Sans",
    "Apple SD Gothic Neo",
];

#[cfg(any(all(target_os = "linux", not(target_env = "ohos")), test))]
fn first_font_family(output: &[u8]) -> Option<String> {
    let text = String::from_utf8_lossy(output);
    text.lines().find_map(|line| {
        line.split(',')
            .map(str::trim)
            .find(|family| !family.is_empty())
            .map(str::to_string)
    })
}

#[cfg(any(all(target_os = "linux", not(target_env = "ohos")), test))]
fn resolve_subtitle_font(
    preferred: &str,
    font_available: impl FnMut(&str) -> bool,
    cjk_font: impl FnOnce() -> Option<String>,
    system_font: impl FnOnce() -> Option<String>,
) -> String {
    resolve_subtitle_font_with(
        preferred,
        &CJK_FALLBACK_FONTS,
        font_available,
        cjk_font,
        system_font,
    )
}

#[cfg_attr(
    not(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "windows",
        target_os = "macos",
        test
    )),
    allow(dead_code)
)]
fn resolve_subtitle_font_with(
    preferred: &str,
    fallback_fonts: &[&str],
    mut font_available: impl FnMut(&str) -> bool,
    cjk_font: impl FnOnce() -> Option<String>,
    system_font: impl FnOnce() -> Option<String>,
) -> String {
    let preferred = preferred.trim();
    if !preferred.is_empty() && font_available(preferred) {
        return preferred.to_string();
    }
    if let Some(family) = cjk_font().filter(|family| !family.trim().is_empty()) {
        return family.trim().to_string();
    }
    for fallback in fallback_fonts {
        if font_available(fallback) {
            return (*fallback).to_string();
        }
    }
    if let Some(family) = system_font().filter(|family| !family.trim().is_empty()) {
        return family.trim().to_string();
    }
    if preferred.is_empty() {
        "Noto Sans CJK SC".to_string()
    } else {
        preferred.to_string()
    }
}

static SUBTITLE_FONT_CACHE: OnceLock<Mutex<HashMap<String, String>>> = OnceLock::new();

fn subtitle_font_cache() -> &'static Mutex<HashMap<String, String>> {
    SUBTITLE_FONT_CACHE.get_or_init(|| Mutex::new(HashMap::new()))
}

/// Choose a subtitle font that exists on the system, preferring the user's
/// configured font and falling back to an installed CJK font (or, on minimal
/// environments without CJK fonts, any installed system font) so subtitles
/// render reliably. Results are cached per preferred font so live style
/// updates do not repeat expensive font probes.
///
/// * Linux desktop probes fontconfig (`fc-match`/`fc-list`), preserving the
///   existing behavior.
/// * Windows enumerates installed font families through GDI
///   (`EnumFontFamiliesExW`) and resolves the preferred family, then the first
///   installed family from the ordered Windows CJK fallback list (or any
///   Chinese-capable GDI family), then a system UI font
///   (`Segoe UI`/`Arial`/first installed family).
/// * macOS enumerates installed font families through CoreText
///   (`CTFontManagerCopyAvailableFontFamilyNames`) and resolves the preferred
///   family, then the first installed family from the ordered macOS CJK
///   fallback list (or a CoreText cascade font for Chinese text), then a
///   system UI font (`Helvetica Neue`/`Helvetica`/`Arial`/first installed
///   family). If the CoreText probe fails, the trimmed preferred family is
///   passed through to libmpv unchanged.
/// * Other targets (mobile shells without a font database wired here) pass
///   the trimmed preferred family through to libmpv unchanged.
pub fn detect_subtitle_font(preferred: &str) -> String {
    let probes_fonts = cfg!(any(
        all(target_os = "linux", not(target_env = "ohos")),
        target_os = "windows",
        target_os = "macos"
    ));
    if !probes_fonts {
        return preferred.trim().to_string();
    }
    let key = preferred.to_string();
    if let Some(resolved) = subtitle_font_cache().lock().get(&key).cloned() {
        return resolved;
    }
    let resolved = probe_subtitle_font(preferred);
    subtitle_font_cache().lock().insert(key, resolved.clone());
    resolved
}

#[cfg(all(target_os = "linux", not(target_env = "ohos")))]
fn probe_subtitle_font(preferred: &str) -> String {
    let font_available = |font: &str| -> bool {
        if font.is_empty() {
            return false;
        }
        std::process::Command::new("fc-match")
            .args(["-f", "%{family}", font])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .map(|out| {
                let families = String::from_utf8_lossy(&out.stdout).to_lowercase();
                let wanted = font.to_lowercase();
                // `fc-match` always returns a fallback; require the exact
                // requested family (possibly as one of several aliases).
                families
                    .split(',')
                    .any(|family| family.trim().eq_ignore_ascii_case(&wanted))
            })
            .unwrap_or(false)
    };
    let cjk_font = || {
        // Ask fontconfig for any font supporting Chinese first.
        std::process::Command::new("fc-list")
            .args([":lang=zh", "family"])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| first_font_family(&out.stdout))
    };
    let system_font = || {
        // On minimal Linux environments without CJK fonts, fall back to the
        // system default sans-serif font or any installed fontconfig family.
        std::process::Command::new("fc-match")
            .args(["-f", "%{family}", "sans"])
            .output()
            .ok()
            .filter(|out| out.status.success())
            .and_then(|out| first_font_family(&out.stdout))
            .or_else(|| {
                std::process::Command::new("fc-list")
                    .args([":", "family"])
                    .output()
                    .ok()
                    .filter(|out| out.status.success())
                    .and_then(|out| first_font_family(&out.stdout))
            })
    };
    resolve_subtitle_font(preferred, font_available, cjk_font, system_font)
}

#[cfg(target_os = "windows")]
fn probe_subtitle_font(preferred: &str) -> String {
    windows_font_probe::probe_subtitle_font(preferred)
}

#[cfg(target_os = "macos")]
fn probe_subtitle_font(preferred: &str) -> String {
    macos_font_probe::probe_subtitle_font(preferred)
}

#[cfg(not(any(
    all(target_os = "linux", not(target_env = "ohos")),
    target_os = "windows",
    target_os = "macos"
)))]
fn probe_subtitle_font(preferred: &str) -> String {
    preferred.trim().to_string()
}

/// Minimal CoreText font enumeration and cascade resolution for macOS
/// subtitle fallback.
///
/// Links the system `CoreText`/`CoreFoundation` frameworks directly instead
/// of adding a platform crate dependency, matching the Windows GDI probe. The
/// probe is cached per preferred font by [`detect_subtitle_font`] and
/// enumerates installed families once per process; if any CoreText call fails
/// or returns no usable families, resolution degrades to the trimmed
/// preferred family (or the default family when none was configured).
#[cfg(target_os = "macos")]
mod macos_font_probe {
    use std::collections::BTreeMap;
    use std::ffi::{CString, c_void};
    use std::ptr;
    use std::sync::OnceLock;

    use super::{MACOS_CJK_FALLBACK_FONTS, resolve_subtitle_font_with};

    type CfIndex = isize;
    type CfArrayRef = *const c_void;
    type CfStringRef = *const c_void;
    type CtFontRef = *const c_void;

    const UTF8_ENCODING: u32 = 0x0800_0100;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CfRange {
        location: CfIndex,
        length: CfIndex,
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFArrayGetCount(array: CfArrayRef) -> CfIndex;
        fn CFArrayGetValueAtIndex(array: CfArrayRef, index: CfIndex) -> *const c_void;
        fn CFStringGetLength(string: CfStringRef) -> CfIndex;
        fn CFStringGetMaximumSizeForEncoding(length: CfIndex, encoding: u32) -> CfIndex;
        fn CFStringGetCString(
            string: CfStringRef,
            buffer: *mut i8,
            buffer_size: CfIndex,
            encoding: u32,
        ) -> u8;
        fn CFStringCreateWithCString(
            allocator: *const c_void,
            c_string: *const i8,
            encoding: u32,
        ) -> CfStringRef;
        fn CFRelease(value: *const c_void);
    }

    #[link(name = "CoreText", kind = "framework")]
    unsafe extern "C" {
        fn CTFontManagerCopyAvailableFontFamilyNames() -> CfArrayRef;
        fn CTFontCreateWithName(name: CfStringRef, size: f64, matrix: *const c_void) -> CtFontRef;
        fn CTFontCreateForString(
            current_font: CtFontRef,
            string: CfStringRef,
            range: CfRange,
        ) -> CtFontRef;
        fn CTFontCopyFamilyName(font: CtFontRef) -> CfStringRef;
    }

    fn string_from_cf(string: CfStringRef) -> Option<String> {
        if string.is_null() {
            return None;
        }
        // SAFETY: `string` is a non-null CFStringRef owned by the caller for
        // the duration of this call.
        let length = unsafe { CFStringGetLength(string) };
        // SAFETY: pure query on a valid CFStringRef.
        let max_size = unsafe { CFStringGetMaximumSizeForEncoding(length, UTF8_ENCODING) };
        if max_size < 0 {
            return None;
        }
        let mut buffer = vec![0u8; max_size as usize + 1];
        // SAFETY: `buffer` has room for the maximum UTF-8 size plus the NUL
        // terminator requested by CFStringGetCString.
        let converted = unsafe {
            CFStringGetCString(
                string,
                buffer.as_mut_ptr().cast::<i8>(),
                buffer.len() as CfIndex,
                UTF8_ENCODING,
            )
        };
        if converted == 0 {
            return None;
        }
        let end = buffer
            .iter()
            .position(|byte| *byte == 0)
            .unwrap_or(buffer.len());
        String::from_utf8(buffer[..end].to_vec()).ok()
    }

    fn cf_string_from_str(value: &str) -> Option<CfStringRef> {
        let c_string = CString::new(value).ok()?;
        // SAFETY: `c_string` is NUL-terminated and lives for the duration of
        // the call; the returned CFStringRef is owned by the caller.
        let string =
            unsafe { CFStringCreateWithCString(ptr::null(), c_string.as_ptr(), UTF8_ENCODING) };
        if string.is_null() { None } else { Some(string) }
    }

    fn installed_font_families() -> &'static BTreeMap<String, String> {
        static INSTALLED: OnceLock<BTreeMap<String, String>> = OnceLock::new();
        INSTALLED.get_or_init(|| {
            let mut families = BTreeMap::new();
            // SAFETY: returns a +1 retained CFArray or null; a non-null array
            // is released after copying the family names below.
            let array = unsafe { CTFontManagerCopyAvailableFontFamilyNames() };
            if array.is_null() {
                return families;
            }
            // SAFETY: querying the count of a live CFArrayRef.
            let count = unsafe { CFArrayGetCount(array) };
            for index in 0..count {
                // SAFETY: `index` is within `0..count` and the returned
                // CFStringRef stays valid while `array` is alive.
                let value = unsafe { CFArrayGetValueAtIndex(array, index) };
                if let Some(name) = string_from_cf(value) {
                    let trimmed = name.trim();
                    // Skip private CoreText families such as
                    // `.AppleSystemUIFont`, which libmpv/libass cannot select.
                    if !trimmed.is_empty() && !trimmed.starts_with('.') {
                        families
                            .entry(trimmed.to_lowercase())
                            .or_insert_with(|| trimmed.to_string());
                    }
                }
            }
            // SAFETY: `array` was returned retained by
            // CTFontManagerCopyAvailableFontFamilyNames and is not used again.
            unsafe { CFRelease(array) };
            families
        })
    }

    fn chinese_capable_font_family() -> Option<String> {
        let base_name = cf_string_from_str("Helvetica")?;
        // SAFETY: `base_name` is a valid CFStringRef; a null matrix selects
        // the identity transform and the returned CTFontRef is owned here.
        let base_font = unsafe { CTFontCreateWithName(base_name, 12.0, ptr::null()) };
        // SAFETY: `base_name` was created by cf_string_from_str and is owned
        // by this function.
        unsafe { CFRelease(base_name) };
        if base_font.is_null() {
            return None;
        }

        let sample = cf_string_from_str("中文字幕");
        let mut family = None;
        if let Some(sample) = sample {
            // SAFETY: querying the UTF-16 length of a valid CFStringRef.
            let length = unsafe { CFStringGetLength(sample) };
            let range = CfRange {
                location: 0,
                length,
            };
            // SAFETY: `base_font` and `sample` are valid; CoreText returns a
            // +1 retained CTFontRef for the cascade font or null.
            let fallback = unsafe { CTFontCreateForString(base_font, sample, range) };
            if !fallback.is_null() {
                // SAFETY: `fallback` is a non-null CTFontRef owned here.
                let family_name = unsafe { CTFontCopyFamilyName(fallback) };
                if !family_name.is_null() {
                    family = string_from_cf(family_name).and_then(|name| {
                        let trimmed = name.trim();
                        if trimmed.is_empty()
                            || trimmed.starts_with('.')
                            || trimmed.eq_ignore_ascii_case("LastResort")
                        {
                            None
                        } else {
                            Some(trimmed.to_string())
                        }
                    });
                    // SAFETY: `family_name` was returned retained by
                    // CTFontCopyFamilyName and is not used again.
                    unsafe { CFRelease(family_name) };
                }
                // SAFETY: `fallback` was returned retained by
                // CTFontCreateForString and is not used again.
                unsafe { CFRelease(fallback) };
            }
            // SAFETY: `sample` was created by cf_string_from_str and is owned
            // by this function.
            unsafe { CFRelease(sample) };
        }
        // SAFETY: `base_font` was returned retained by CTFontCreateWithName
        // and is not used again.
        unsafe { CFRelease(base_font) };
        family
    }

    fn is_installed(installed: &BTreeMap<String, String>, family: &str) -> bool {
        installed.contains_key(&family.trim().to_lowercase())
    }

    pub(super) fn probe_subtitle_font(preferred: &str) -> String {
        let installed = installed_font_families();
        let ordered_cjk_fallback = || {
            MACOS_CJK_FALLBACK_FONTS
                .iter()
                .find(|family| installed.contains_key(&family.to_lowercase()))
                .map(|family| (*family).to_string())
                .or_else(chinese_capable_font_family)
        };
        let system_font = || {
            ["Helvetica Neue", "Helvetica", "Arial"]
                .into_iter()
                .find(|family| installed.contains_key(&family.to_lowercase()))
                .map(str::to_string)
                .or_else(|| installed.values().next().cloned())
        };
        resolve_subtitle_font_with(
            preferred,
            &MACOS_CJK_FALLBACK_FONTS,
            |family| is_installed(installed, family),
            ordered_cjk_fallback,
            system_font,
        )
    }

    #[cfg(test)]
    pub(super) fn installed_family_names() -> Vec<String> {
        installed_font_families().values().cloned().collect()
    }
}

/// Minimal GDI font enumeration for Windows subtitle fallback.
///
/// Uses the std-only `user32`/`gdi32` system libraries instead of adding a
/// platform crate dependency. The probe is cached per preferred font by
/// [`detect_subtitle_font`] and enumerates installed families once per
/// process.
#[cfg(target_os = "windows")]
mod windows_font_probe {
    use std::collections::HashSet;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::OnceLock;

    use super::{WINDOWS_CJK_FALLBACK_FONTS, resolve_subtitle_font_with};

    const DEFAULT_CHARSET: u8 = 1;
    const GB2312_CHARSET: u8 = 134;
    const CHINESEBIG5_CHARSET: u8 = 136;

    /// `LOGFONTW` from `wingdi.h` (92 bytes on both 32-bit and 64-bit Windows).
    #[repr(C)]
    struct LogFontW {
        height: i32,
        width: i32,
        escapement: i32,
        orientation: i32,
        weight: i32,
        italic: u8,
        underline: u8,
        strike_out: u8,
        char_set: u8,
        out_precision: u8,
        clip_precision: u8,
        quality: u8,
        pitch_and_family: u8,
        face_name: [u16; 32],
    }

    impl LogFontW {
        fn for_charset(charset: u8) -> Self {
            Self {
                height: 0,
                width: 0,
                escapement: 0,
                orientation: 0,
                weight: 0,
                italic: 0,
                underline: 0,
                strike_out: 0,
                char_set: charset,
                out_precision: 0,
                clip_precision: 0,
                quality: 0,
                pitch_and_family: 0,
                face_name: [0; 32],
            }
        }
    }

    type FontEnumProc =
        unsafe extern "system" fn(*const LogFontW, *const c_void, u32, isize) -> i32;

    #[link(name = "user32")]
    unsafe extern "system" {
        #[link_name = "GetDC"]
        fn get_dc(hwnd: *mut c_void) -> *mut c_void;
        #[link_name = "ReleaseDC"]
        fn release_dc(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
    }

    #[link(name = "gdi32")]
    unsafe extern "system" {
        #[link_name = "EnumFontFamiliesExW"]
        fn enum_font_families_ex_w(
            hdc: *mut c_void,
            logfont: *mut LogFontW,
            callback: FontEnumProc,
            lparam: isize,
            flags: u32,
        ) -> i32;
    }

    unsafe extern "system" fn collect_font_family(
        logfont: *const LogFontW,
        _text_metric: *const c_void,
        _font_type: u32,
        lparam: isize,
    ) -> i32 {
        if logfont.is_null() || lparam == 0 {
            return 1;
        }
        // SAFETY: GDI supplies a valid LOGFONTW pointer for the duration of
        // the callback and `lparam` is the Vec<String> passed below.
        let logfont = unsafe { &*logfont };
        // SAFETY: `lparam` points to the live `families` vector owned by
        // `enumerate_font_families`; callbacks run synchronously inside
        // `EnumFontFamiliesExW` on this same thread.
        let families = unsafe { &mut *(lparam as *mut Vec<String>) };
        let len = logfont
            .face_name
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(logfont.face_name.len());
        if len > 0 {
            let family = String::from_utf16_lossy(&logfont.face_name[..len]);
            if !family.trim().is_empty() {
                families.push(family);
            }
        }
        1
    }

    fn enumerate_font_families(charset: u8) -> Vec<String> {
        let mut families = Vec::new();
        // SAFETY: `GetDC(NULL)` returns a screen DC or null; a non-null DC is
        // released before returning and the callback only appends to the
        // stack-owned `families` vector during the call.
        unsafe {
            let hdc = get_dc(ptr::null_mut());
            if hdc.is_null() {
                return families;
            }
            let mut logfont = LogFontW::for_charset(charset);
            enum_font_families_ex_w(
                hdc,
                &mut logfont,
                collect_font_family,
                (&mut families as *mut Vec<String>) as isize,
                0,
            );
            release_dc(ptr::null_mut(), hdc);
        }
        families
    }

    fn installed_font_families() -> &'static HashSet<String> {
        static INSTALLED: OnceLock<HashSet<String>> = OnceLock::new();
        INSTALLED.get_or_init(|| {
            enumerate_font_families(DEFAULT_CHARSET)
                .into_iter()
                .map(|family| family.trim().to_lowercase())
                .filter(|family| !family.is_empty())
                .collect()
        })
    }

    fn chinese_capable_font_family() -> Option<String> {
        for charset in [GB2312_CHARSET, CHINESEBIG5_CHARSET] {
            if let Some(family) = enumerate_font_families(charset)
                .into_iter()
                .find(|family| !family.trim().is_empty())
            {
                return Some(family.trim().to_string());
            }
        }
        None
    }

    pub(super) fn probe_subtitle_font(preferred: &str) -> String {
        let installed = installed_font_families();
        let ordered_cjk_fallback = || {
            WINDOWS_CJK_FALLBACK_FONTS
                .iter()
                .find(|family| installed.contains(&family.to_lowercase()))
                .map(|family| (*family).to_string())
                .or_else(chinese_capable_font_family)
        };
        let system_font = || {
            ["Segoe UI", "Arial"]
                .into_iter()
                .find(|family| installed.contains(&family.to_lowercase()))
                .map(str::to_string)
                .or_else(|| installed.iter().min().cloned())
        };
        resolve_subtitle_font_with(
            preferred,
            &WINDOWS_CJK_FALLBACK_FONTS,
            |family| installed.contains(&family.trim().to_lowercase()),
            ordered_cjk_fallback,
            system_font,
        )
    }
}

fn configure_mpv(
    init: &MpvInitializer,
    config: &EngineConfig,
    headers_config: Option<&std::path::Path>,
) -> Result<(), libmpv2::Error> {
    let mut subtitles = config.subtitles.clone();
    subtitles.validate();
    let subtitle_font = detect_subtitle_font(&subtitles.font);
    let scale = if subtitles.font_size > 0.0 {
        (subtitles.secondary_font_size / subtitles.font_size).clamp(0.1, 10.0)
            * subtitles.secondary_scale
    } else {
        subtitles.secondary_scale
    };
    let scale = scale.clamp(0.0, 100.0);
    let mut options: Vec<(&str, String)> = vec![
        ("config", "no".to_string()),
        ("vo", "libmpv".to_string()),
        ("hwdec", config.hwdec.as_mpv_value().to_string()),
        (
            "deinterlace",
            config.video.deinterlace.as_mpv_value().to_string(),
        ),
        (
            "tone-mapping",
            config.video.tone_mapping.as_mpv_value().to_string(),
        ),
        (
            "deband",
            if config.video.deband { "yes" } else { "no" }.to_string(),
        ),
        (
            "interpolation",
            if config.video.interpolation {
                "yes"
            } else {
                "no"
            }
            .to_string(),
        ),
        (
            "video-sync",
            interpolation_video_sync(config.video.interpolation).to_string(),
        ),
        ("tscale", interpolation_tscale().to_string()),
        ("sub-visibility", "yes".to_string()),
        ("hdr-compute-peak", "auto".to_string()),
        // Pitch-preserving speed changes (scaletempo2 is mpv's default filter
        // when audio-pitch-correction is enabled).
        ("audio-pitch-correction", "yes".to_string()),
        // Automatic external subtitle discovery and CJK codepage detection.
        (
            "sub-auto",
            if subtitles.auto_load {
                "fuzzy".to_string()
            } else {
                "no".to_string()
            },
        ),
        ("sub-codepage", subtitles.codepage.clone()),
        ("sub-font", subtitle_font),
        ("sub-font-size", format!("{:.1}", subtitles.font_size)),
        ("secondary-sub-scale", format!("{scale:.3}")),
        // --- Subtitle Study Tools ---
        ("secondary-sub-color", subtitles.secondary_color.clone()),
        ("secondary-sub-pos", subtitles.secondary_pos.to_string()),
        (
            "secondary-sub-bold",
            if subtitles.secondary_bold {
                "yes"
            } else {
                "no"
            }
            .to_string(),
        ),
        ("sub-scale", format!("{:.2}", subtitles.scale)),
        ("sub-pos", subtitles.pos.to_string()),
        ("sub-color", subtitles.color.clone()),
        ("sub-border-size", format!("{:.2}", subtitles.border_size)),
        ("sub-border-color", subtitles.border_color.clone()),
        ("sub-back-color", subtitles.mpv_back_color()),
        (
            "sub-bold",
            if subtitles.bold { "yes" } else { "no" }.to_string(),
        ),
        (
            "sub-ass-override",
            if subtitles.override_ass {
                "force"
            } else {
                "yes"
            }
            .to_string(),
        ),
        // Keep the last frame for the UI; we draw our own HUD/OSD.
        ("keep-open", "yes".to_string()),
        ("osc", "no".to_string()),
        ("osd-level", "0".to_string()),
        ("input-default-bindings", "no".to_string()),
        ("input-vo-keyboard", "no".to_string()),
        // Audio files go through the dedicated album-art view (lofty) rather
        // than being turned into a fake video track by embedded covers.
        ("audio-display", "no".to_string()),
        // Render immediately when the render callback fires instead of
        // blocking until the display time.
        ("video-timing-offset", "0".to_string()),
        ("volume-max", "150".to_string()),
        ("volume", format!("{:.1}", clamp_volume(config.volume))),
        ("speed", format!("{:.2}", clamp_speed(config.speed))),
        ("idle", "yes".to_string()),
        ("terminal", "no".to_string()),
        ("msg-level", "all=warn".to_string()),
    ];
    options.extend(startup_language_options(
        &config.audio.preferred_languages,
        &subtitles.preferred_languages,
    ));
    if let Some(device) = config
        .audio
        .output_device
        .as_deref()
        .map(str::trim)
        .filter(|device| !device.is_empty())
    {
        options.push(("audio-device", device.to_string()));
    }
    // --- Audiophile Engine ---
    options.extend(build_replaygain_options(
        config.audio.replaygain_mode,
        config.audio.replaygain_preamp_db,
    ));
    options.push(build_gapless_option(config.audio.gapless_audio_mode));
    options.extend(network_options_with_headers_config(
        &config.network,
        headers_config,
    ));
    for (name, value) in options {
        if init.set_option(name, value.as_str()).is_err() {
            if name == "deinterlace" && value == "auto" && init.set_option(name, "no").is_ok() {
                tracing::debug!("libmpv does not support deinterlace=auto; falling back to no");
                continue;
            }
            // Never log option values or libmpv error text here: proxy URLs
            // and HTTP headers may carry credentials.
            tracing::warn!(option = name, "failed to set libmpv option");
        }
    }
    // --- Library Watch, Grid, Gestures & Tray ---
    // Apply `[advanced] extra_mpv_options` after managed defaults so allowed
    // overrides take effect, rejecting blocklisted and unknown options with
    // non-fatal warnings.
    let (extra_options, warnings) = sanitize_extra_mpv_options(&config.advanced.extra_mpv_options);
    for warning in warnings {
        tracing::warn!(%warning, "extra libmpv option rejected");
    }
    for (name, value) in extra_options {
        if let Err(err) = init.set_option(name.as_str(), value.as_str()) {
            tracing::warn!(option = %name, %err, "unknown or rejected extra libmpv option");
        }
    }
    Ok(())
}

fn drain_wake_tokens(wake_rx: &Receiver<()>) {
    while wake_rx.try_recv().is_ok() {}
}

fn compute_engine_timeout(
    force_redraw: bool,
    update_flag: &AtomicBool,
    renderer_pending: bool,
    pending_since: Option<Instant>,
) -> Duration {
    if force_redraw || update_flag.load(Ordering::SeqCst) {
        Duration::ZERO
    } else if renderer_pending {
        let elapsed = pending_since.map(|at| at.elapsed()).unwrap_or_default();
        PBO_FLUSH_TIMEOUT.saturating_sub(elapsed)
    } else {
        IDLE_HEARTBEAT
    }
}

/// Surfaces a renderer's fatal error state through the existing warning log
/// and [`PlaybackEvent::Warning`] event at most once, preventing repeated
/// per-frame error spam after the renderer has disabled frame output.
#[derive(Debug, Default)]
struct FatalErrorReporter {
    reported: bool,
}

impl FatalErrorReporter {
    /// Report `fatal` if present and not yet reported; returns true when this
    /// call emitted the warning event.
    fn report(&mut self, fatal: Option<&str>, event_hub: &EventHub<PlaybackEvent>) -> bool {
        let Some(message) = fatal else {
            return false;
        };
        if self.reported {
            return false;
        }
        self.reported = true;
        tracing::error!(
            error = %message,
            "renderer entered a fatal error state; frame output disabled"
        );
        event_hub.publish(&PlaybackEvent::Warning(format!("render error: {message}")));
        true
    }
}

/// Events consumed by the dedicated render thread.
///
/// The render thread is the only thread that calls the libmpv render API, so
/// video frames keep flowing even while the engine thread is blocked in a
/// synchronous command or property query.
enum RenderEvent {
    Wake,
    RequestRedraw,
    Resize {
        width: u32,
        height: u32,
        reply: Sender<Result<(), String>>,
    },
    DiscardPending {
        reply: Sender<()>,
    },
    CaptureFrame {
        reply: Sender<Result<(), String>>,
    },
    Shutdown,
}

/// Handle used by the engine thread to drive the renderer thread.
pub(super) struct RenderHandle {
    kind: RendererKind,
    event_tx: Sender<RenderEvent>,
    media_ready: Arc<AtomicBool>,
    thread: Mutex<Option<JoinHandle<()>>>,
}

impl RenderHandle {
    fn kind(&self) -> RendererKind {
        self.kind
    }

    fn set_media_ready(&self, ready: bool) {
        if self.media_ready.swap(ready, Ordering::SeqCst) != ready {
            let _ = self.event_tx.send(RenderEvent::Wake);
        }
    }

    fn request_redraw(&self) {
        let _ = self.event_tx.send(RenderEvent::RequestRedraw);
    }

    fn resize(&self, width: u32, height: u32) -> Result<(), String> {
        let (reply, reply_rx) = bounded(1);
        if self
            .event_tx
            .send(RenderEvent::Resize {
                width,
                height,
                reply,
            })
            .is_err()
        {
            return Err("render thread is not running".to_string());
        }
        reply_rx
            .recv()
            .unwrap_or_else(|_| Err("render thread is not running".to_string()))
    }

    fn discard_pending(&self) {
        let (reply, reply_rx) = bounded(1);
        if self
            .event_tx
            .send(RenderEvent::DiscardPending { reply })
            .is_ok()
        {
            let _ = reply_rx.recv();
        }
    }

    fn capture_frame(&self) -> Result<(), String> {
        let (reply, reply_rx) = bounded(1);
        self.event_tx
            .send(RenderEvent::CaptureFrame { reply })
            .map_err(|_| "render thread is not running".to_string())?;
        reply_rx
            .recv()
            .unwrap_or_else(|_| Err("render thread is not running".to_string()))
    }

    fn shutdown(&self) {
        let Some(handle) = self.thread.lock().take() else {
            return;
        };
        let _ = self.event_tx.send(RenderEvent::Shutdown);
        let _ = handle.join();
    }
}

impl Drop for RenderHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn make_render_notifier(
    update_flag: Arc<AtomicBool>,
    event_tx: Sender<RenderEvent>,
) -> impl Fn() + Send + 'static {
    move || {
        update_flag.store(true, Ordering::SeqCst);
        let _ = event_tx.send(RenderEvent::Wake);
    }
}

/// Try the platform GPU renderer first (headless EGL/OpenGL on Linux desktop,
/// headless WGL/OpenGL on Windows and Metal/IOSurface EDR on macOS), falling
/// back to the libmpv software renderer when setup is unavailable or forced
/// off. Other targets (including HarmonyOS) use the software renderer directly.
///
/// Platform GPU renderers plug into this dispatch by implementing
/// [`hooks::EngineRenderer`] and returning a GPU [`RendererKind`] from
/// [`hooks::EngineRenderer::renderer_kind`]; see [`hooks`] for the expected
/// constructor signature and per-frame semantics. On Windows, the WGL/OpenGL
/// renderer ([`RendererKind::WglPbo`]) is tried first and falls back to
/// [`SwRenderer`] when WGL context or GL symbol setup fails.
fn create_renderer<'a>(
    mpv: &'a Mpv,
    config: &EngineConfig,
    update_flag: Arc<AtomicBool>,
    wake_tx: Sender<RenderEvent>,
) -> Result<Renderer<'a>, String> {
    let (width, height) = config.initial_viewport;
    #[cfg(all(target_os = "linux", not(target_env = "ohos")))]
    {
        if config.force_software_renderer {
            tracing::info!("LUMINA_RENDERER=sw: using libmpv software renderer");
            // SAFETY: `mpv` is borrowed for `'a` and the caller drops the
            // renderer before `mpv`.
            return unsafe {
                SwRenderer::new(
                    mpv,
                    width,
                    height,
                    make_render_notifier(update_flag, wake_tx),
                )
            }
            .map(Renderer::Sw);
        }
        match EglRenderer::new(
            mpv,
            width,
            height,
            make_render_notifier(update_flag.clone(), wake_tx.clone()),
        ) {
            Ok(gpu) => Ok(Renderer::Gpu(gpu)),
            Err(gpu_error) => {
                tracing::warn!(
                    %gpu_error,
                    "EGL/OpenGL unavailable; falling back to software renderer"
                );
                // SAFETY: same lifetime argument as above.
                unsafe {
                    SwRenderer::new(
                        mpv,
                        width,
                        height,
                        make_render_notifier(update_flag, wake_tx),
                    )
                }
                .map(Renderer::Sw)
                .map_err(|sw_error| {
                    format!(
                        "no usable video renderer: EGL/OpenGL failed ({gpu_error}); software fallback failed ({sw_error})"
                    )
                })
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if config.force_software_renderer {
            tracing::info!("LUMINA_RENDERER=sw: using libmpv software renderer");
            // SAFETY: `mpv` is borrowed for `'a` and the caller drops the
            // renderer before `mpv`.
            return unsafe {
                SwRenderer::new(
                    mpv,
                    width,
                    height,
                    make_render_notifier(update_flag, wake_tx),
                )
            }
            .map(Renderer::Sw);
        }
        match unsafe {
            MacRenderer::new(
                mpv,
                width,
                height,
                make_render_notifier(update_flag.clone(), wake_tx.clone()),
            )
        } {
            Ok(gpu) => Ok(Renderer::Metal(gpu)),
            Err(gpu_error) => {
                tracing::warn!(
                    %gpu_error,
                    "Metal/IOSurface unavailable; falling back to software renderer"
                );
                // SAFETY: same lifetime argument as above.
                unsafe {
                    SwRenderer::new(
                        mpv,
                        width,
                        height,
                        make_render_notifier(update_flag, wake_tx),
                    )
                }
                .map(Renderer::Sw)
                .map_err(|sw_error| {
                    format!(
                        "no usable video renderer: Metal/IOSurface failed ({gpu_error}); software fallback failed ({sw_error})"
                    )
                })
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        if config.force_software_renderer {
            tracing::info!("LUMINA_RENDERER=sw: using libmpv software renderer");
            // SAFETY: `mpv` is borrowed for `'a` and the caller drops the
            // renderer before `mpv`.
            return unsafe {
                SwRenderer::new(
                    mpv,
                    width,
                    height,
                    make_render_notifier(update_flag, wake_tx),
                )
            }
            .map(Renderer::Sw);
        }
        match unsafe {
            WindowsRenderer::new(
                mpv,
                width,
                height,
                make_render_notifier(update_flag.clone(), wake_tx.clone()),
            )
        } {
            Ok(gpu) => Ok(Renderer::Windows(gpu)),
            Err(gpu_error) => {
                tracing::warn!(
                    %gpu_error,
                    "WGL/OpenGL unavailable; falling back to software renderer"
                );
                // SAFETY: same lifetime argument as above.
                unsafe {
                    SwRenderer::new(
                        mpv,
                        width,
                        height,
                        make_render_notifier(update_flag, wake_tx),
                    )
                }
                .map(Renderer::Sw)
                .map_err(|sw_error| {
                    format!(
                        "no usable video renderer: WGL/OpenGL failed ({gpu_error}); software fallback failed ({sw_error})"
                    )
                })
            }
        }
    }
    #[cfg(all(
        not(target_os = "macos"),
        not(target_os = "windows"),
        not(all(target_os = "linux", not(target_env = "ohos")))
    ))]
    {
        let _ = config.force_software_renderer;
        tracing::debug!(
            "headless EGL/OpenGL is Linux-desktop only; using libmpv software renderer"
        );
        // SAFETY: `mpv` is borrowed for `'a` and the caller drops the
        // renderer before `mpv`.
        unsafe {
            SwRenderer::new(
                mpv,
                width,
                height,
                make_render_notifier(update_flag, wake_tx),
            )
        }
        .map(Renderer::Sw)
        .map_err(|sw_error| {
            format!("no usable video renderer: software renderer failed ({sw_error})")
        })
    }
}

/// Unregisters the libmpv wakeup callback before `Mpv` is dropped so mpv can
/// never invoke the closure after libmpv2 frees it during teardown.
struct MpvWakeupGuard {
    ctx: *mut sys::mpv_handle,
}

impl Drop for MpvWakeupGuard {
    fn drop(&mut self) {
        // SAFETY: `ctx` is valid until the owning `Mpv` is dropped; this guard
        // is always dropped before that `Mpv` (including on early returns).
        unsafe {
            sys::mpv_set_wakeup_callback(self.ctx, None, std::ptr::null_mut());
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_thread(
    mpv: Arc<Mpv>,
    config: EngineConfig,
    frames: FrameExchange,
    frame_hub: EventHub<u64>,
    event_hub: EventHub<PlaybackEvent>,
    update_flag: Arc<AtomicBool>,
    event_tx: Sender<RenderEvent>,
    event_rx: Receiver<RenderEvent>,
    media_ready: Arc<AtomicBool>,
    ready_tx: Sender<Result<RendererKind, String>>,
) {
    let mut renderer = match create_renderer(&mpv, &config, update_flag.clone(), event_tx) {
        Ok(renderer) => renderer,
        Err(message) => {
            let _ = ready_tx.send(Err(message));
            return;
        }
    };
    let renderer_kind = renderer.kind();
    if ready_tx.send(Ok(renderer_kind)).is_err() {
        return;
    }
    drop(ready_tx);
    let mut notify_frame = |generation: u64| {
        tracing::debug!(generation, "frame published");
        frame_hub.publish(&generation);
    };
    let mut queue: VecDeque<RenderEvent> = VecDeque::new();
    let mut pending_since: Option<Instant> = None;
    let mut pending_frame_update = false;
    let mut force_redraw = false;
    let mut fatal_reporter = FatalErrorReporter::default();

    'render: loop {
        while let Ok(event) = event_rx.try_recv() {
            queue.push_back(event);
        }
        while let Some(event) = queue.pop_front() {
            match event {
                RenderEvent::Wake => {}
                RenderEvent::RequestRedraw => {
                    force_redraw = true;
                }
                RenderEvent::Resize {
                    width,
                    height,
                    reply,
                } => {
                    let result = renderer.resize(width, height);
                    if result.is_ok() {
                        force_redraw = true;
                    }
                    let _ = reply.send(result);
                }
                RenderEvent::DiscardPending { reply } => {
                    renderer.discard_pending();
                    pending_frame_update = false;
                    force_redraw = false;
                    pending_since = None;
                    let _ = reply.send(());
                }
                RenderEvent::CaptureFrame { reply } => {
                    let mut ignore_notify = |_generation: u64| {};
                    let result = renderer
                        .render(&frames, &mut ignore_notify)
                        .and_then(|_| renderer.flush_pending(&frames, &mut ignore_notify));
                    let _ = reply.send(result);
                }
                RenderEvent::Shutdown => break 'render,
            }
        }

        if update_flag.swap(false, Ordering::SeqCst) {
            let update_flags = renderer.update();
            tracing::debug!(update_flags, "renderer update flags");
            if update_flags & u64::from(sys::mpv_render_update_flag_MPV_RENDER_UPDATE_FRAME) != 0 {
                pending_frame_update = true;
            }
        }
        if media_ready.load(Ordering::SeqCst) {
            if pending_frame_update || force_redraw {
                pending_frame_update = false;
                tracing::debug!(force_redraw, "rendering frame");
                force_redraw = false;
                if let Err(err) = renderer.render(&frames, &mut notify_frame) {
                    match renderer.fatal_error() {
                        Some(fatal) => {
                            fatal_reporter.report(Some(&fatal), &event_hub);
                        }
                        None => {
                            tracing::warn!(%err, "frame render failed");
                            event_hub
                                .publish(&PlaybackEvent::Warning(format!("render error: {err}")));
                        }
                    }
                }
                pending_since = if renderer.has_pending() {
                    Some(Instant::now())
                } else {
                    None
                };
            }
        } else {
            pending_frame_update = false;
            force_redraw = false;
        }

        if renderer.has_pending() {
            let since = *pending_since.get_or_insert_with(Instant::now);
            if since.elapsed() >= PBO_FLUSH_TIMEOUT {
                pending_since = None;
                if let Err(err) = renderer.flush_pending(&frames, &mut notify_frame) {
                    tracing::warn!(%err, "PBO flush failed");
                }
            }
        } else {
            pending_since = None;
        }

        // Catch a fatal state entered outside the main render path (for
        // example `CaptureFrame`) and keep it reported at most once.
        fatal_reporter.report(renderer.fatal_error().as_deref(), &event_hub);

        let timeout = compute_engine_timeout(
            force_redraw,
            &update_flag,
            renderer.has_pending(),
            pending_since,
        );
        if timeout.is_zero() {
            continue;
        }
        match event_rx.recv_timeout(timeout) {
            Ok(event) => queue.push_back(event),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break 'render,
        }
    }
    tracing::debug!("render thread shutting down");
}

fn engine_thread(
    config: EngineConfig,
    command_rx: Receiver<EngineMessage>,
    event_hub: EventHub<PlaybackEvent>,
    frame_hub: EventHub<u64>,
    frames: FrameExchange,
    analysis_exchange: AudioAnalysisExchange,
    ready_tx: std::sync::mpsc::SyncSender<Result<RendererKind, String>>,
) {
    let ytdl_headers_config = match YtdlHeadersConfig::prepare(&config.network) {
        Ok(config) => config,
        Err(err) => {
            tracing::warn!(%err, "failed to prepare yt-dlp headers config");
            None
        }
    };
    let mut mpv = match Mpv::with_initializer(|init| {
        configure_mpv(
            &init,
            &config,
            ytdl_headers_config.as_ref().map(YtdlHeadersConfig::path),
        )
    }) {
        Ok(mpv) => mpv,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("failed to initialize libmpv: {err}")));
            return;
        }
    };

    // Wake the engine loop from mpv events.
    let (wake_tx, wake_rx) = bounded::<()>(1);
    {
        let wake_tx = wake_tx.clone();
        mpv.set_wakeup_callback(move || {
            let _ = wake_tx.try_send(());
        });
    }
    let mpv = Arc::new(mpv);
    let wakeup_guard = MpvWakeupGuard {
        ctx: mpv.ctx.as_ptr(),
    };

    // Forward libmpv warnings/errors into tracing.
    let log_level = CString::new("warn").expect("static string");
    // SAFETY: valid handle and NUL-terminated level string.
    unsafe {
        sys::mpv_request_log_messages(mpv.ctx.as_ptr(), log_level.as_ptr());
    }

    for (name, format, id) in [
        ("pause", Format::Flag, OBS_PAUSE),
        ("time-pos", Format::Double, OBS_TIME_POS),
        ("duration", Format::Double, OBS_DURATION),
        ("volume", Format::Double, OBS_VOLUME),
        ("mute", Format::Flag, OBS_MUTE),
        ("speed", Format::Double, OBS_SPEED),
        ("eof-reached", Format::Flag, OBS_EOF_REACHED),
        ("paused-for-cache", Format::Flag, OBS_PAUSED_FOR_CACHE),
        ("cache-buffering-state", Format::Int64, OBS_CACHE_BUFFERING),
        ("chapter", Format::Int64, OBS_CHAPTER),
        ("audio-device", Format::String, OBS_AUDIO_DEVICE),
        ("sub-text", Format::String, OBS_SUB_TEXT),
        ("sub-start", Format::Double, OBS_SUB_START),
        ("sub-end", Format::Double, OBS_SUB_END),
        ("metadata", Format::Node, OBS_METADATA),
    ] {
        if let Err(err) = mpv.observe_property(name, format, id) {
            tracing::warn!(%err, property = name, "failed to observe libmpv property");
        }
    }

    let update_flag = Arc::new(AtomicBool::new(false));
    let (render_tx, render_rx) = unbounded::<RenderEvent>();
    let media_ready = Arc::new(AtomicBool::new(false));
    let (render_ready_tx, render_ready_rx) = bounded::<Result<RendererKind, String>>(1);
    let render_mpv = mpv.clone();
    let render_config = config.clone();
    let render_frames = frames.clone();
    let render_frame_hub = frame_hub.clone();
    let render_event_hub = event_hub.clone();
    let render_update_flag = update_flag.clone();
    let render_event_tx = render_tx.clone();
    let render_media_ready = media_ready.clone();
    let render_thread_handle = match thread::Builder::new()
        .name("lumina-mpv-render".to_string())
        .spawn(move || {
            render_thread(
                render_mpv,
                render_config,
                render_frames,
                render_frame_hub,
                render_event_hub,
                render_update_flag,
                render_event_tx,
                render_rx,
                render_media_ready,
                render_ready_tx,
            );
        }) {
        Ok(handle) => handle,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("failed to spawn render thread: {err}")));
            drop(wakeup_guard);
            return;
        }
    };
    let renderer_kind = match render_ready_rx.recv() {
        Ok(Ok(kind)) => kind,
        Ok(Err(message)) => {
            let _ = ready_tx.send(Err(message));
            let _ = render_thread_handle.join();
            return;
        }
        Err(_) => {
            let _ = ready_tx.send(Err("render thread exited during startup".to_string()));
            let _ = render_thread_handle.join();
            return;
        }
    };
    let renderer = RenderHandle {
        kind: renderer_kind,
        event_tx: render_tx,
        media_ready,
        thread: Mutex::new(Some(render_thread_handle)),
    };
    tracing::info!(
        renderer = renderer_kind.label(),
        "libmpv engine started (mpv {})",
        mpv.get_property::<String>("mpv-version")
            .unwrap_or_default()
    );
    if ready_tx.send(Ok(renderer_kind)).is_err() {
        // Caller disappeared during startup.
        renderer.shutdown();
        return;
    }
    drop(ready_tx);

    let mut state = EngineState::new(&config);
    state.ytdl_headers_config = ytdl_headers_config;
    // --- Audio Visuals, Tags & Groups ---
    state.analysis = Some(crate::analysis::AnalysisControl::spawn(analysis_exchange));
    state.volume = mpv
        .get_property::<f64>("volume")
        .map(clamp_volume)
        .unwrap_or(state.volume);
    state.speed = mpv
        .get_property::<f64>("speed")
        .map(clamp_speed)
        .unwrap_or(state.speed);
    apply_initial_analysis_speed(&state);
    apply_audio_norm_filter(&mpv, state.audio_normalization, &event_hub);
    apply_audio_channel_mix_filter(&mpv, state.audio_channel_mix, &event_hub);
    apply_http_header_fields(&mpv, &config.network, &event_hub);
    let initial_shaders: Vec<std::path::PathBuf> = config
        .video
        .active_shaders
        .iter()
        .map(std::path::PathBuf::from)
        .collect();
    apply_glsl_shaders(&mpv, &initial_shaders, &event_hub);
    refresh_audio_devices(&mpv, &mut state, &event_hub, true);

    'engine: loop {
        // Drain frame wake-up tokens at the start of the iteration (before
        // draining mpv events and swapping the update flag) so a render
        // callback cannot be lost in the race window before `select!`.
        drain_wake_tokens(&wake_rx);
        // 1. Commands from the UI/core thread.
        loop {
            match command_rx.try_recv() {
                Ok(EngineMessage::Command(command)) => {
                    handle_command(&mpv, &renderer, &mut state, command, &event_hub, &frames);
                }
                Ok(EngineMessage::Shutdown) | Err(TryRecvError::Disconnected) => break 'engine,
                Err(TryRecvError::Empty) => break,
            }
        }

        // 2. Drain all pending libmpv events.
        drain_mpv_events(&mpv, &mut state, &event_hub);

        // 2b. Resolve auto-crop metadata into a concrete numeric crop filter.
        // --- Video Crop, Export & Danmaku ---
        if state.media_loaded
            && state.has_video
            && state.video_crop == VideoCropMode::AutoDetect
            && state.auto_crop_pending
            && filters::resolve_auto_crop(&mpv, &event_hub)
        {
            state.auto_crop_pending = false;
            if renderer.kind() == RendererKind::Software {
                // The resolved crop filter is appended by the resolver; keep it
                // ahead of software rotation in decoded source coordinates.
                filters::apply_software_rotate_filter(
                    &mpv,
                    state.video_transform.rotation,
                    &event_hub,
                );
            }
        }

        // 3. Synchronize render-thread gating and forward explicit redraw
        //    requests. Frame updates from mpv are serviced directly by the
        //    render thread so blocking libmpv calls here cannot stall a
        //    pending frame past libmpv's VO timeout.
        let video_ready = state.media_loaded && state.has_video;
        renderer.set_media_ready(video_ready);
        if video_ready && state.force_redraw {
            state.force_redraw = false;
            renderer.request_redraw();
        } else if !video_ready {
            state.force_redraw = false;
        }

        // 5. Periodic diagnostics + track refresh.
        let stats_due = state
            .last_stats_at
            .map(|at| at.elapsed() >= STATS_INTERVAL)
            .unwrap_or(true);
        if stats_due {
            state.last_stats_at = Some(Instant::now());
            if state.media_loaded {
                publish_stats(&mpv, &mut state, &event_hub, renderer_kind.label());
                refresh_tracks(&mpv, &mut state, &event_hub);
            }
        }

        // 6. Sleep until an mpv event, command or periodic heartbeat wakes us.
        let timeout = IDLE_HEARTBEAT;
        crossbeam_channel::select! {
            recv(command_rx) -> message => {
                // Handle the received message directly: a `select!` arm that
                // discarded it would lose commands (including Shutdown).
                match message {
                    Ok(EngineMessage::Shutdown) | Err(_) => break 'engine,
                    Ok(EngineMessage::Command(command)) => {
                        handle_command(
                            &mpv,
                            &renderer,
                            &mut state,
                            command,
                            &event_hub,
                            &frames,
                        );
                    }
                }
            }
            recv(wake_rx) -> _ => {}
            default(timeout) => {}
        }
    }

    tracing::info!("libmpv engine shutting down");
    // Explicit teardown order: GL/mpv render context (on the render thread)
    // first, then unregister the wakeup callback, then destroy the mpv core.
    tracing::info!("teardown: dropping renderer");
    renderer.shutdown();
    drop(renderer);
    drop(wakeup_guard);
    tracing::info!("teardown: renderer dropped; dropping mpv");
    drop(mpv);
    tracing::info!("teardown: mpv dropped");
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------
