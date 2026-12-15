//! Dedicated libmpv engine thread.
//!
//! Owns the `Mpv` instance, the renderer (headless EGL/OpenGL with PBO
//! readback, or the software fallback) and all event/property plumbing. The
//! public [`MpvBackend`] handle only sends commands through a channel and
//! receives [`PlaybackEvent`]s / frame notifications through broadcast hubs.

use std::ffi::{CStr, CString, c_void};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use crossbeam_channel::{Receiver, Sender, TryRecvError, unbounded};
use libmpv2::events::{Event, PropertyData};
use libmpv2::{Format, Mpv, MpvInitializer};
use libmpv2_sys as sys;
use lumina_core::{
    AudioConfig, AudioDeviceInfo, AudioEqualizer, AudioNormalization, ChapterInfo, Config,
    CoreError, DeinterlaceMode, EQ_BAND_FREQS, EofReason, HwDecMode, MediaMetadata, MediaSource,
    MediaStats, NetworkConfig, PlaybackBackend, PlaybackCommand, PlaybackEvent, PlaybackStatus,
    ScreenshotMode, SubtitleConfig, ToneMappingMode, TrackInfo, TrackType, VideoAdjustments,
    VideoConfig, VideoTransform, build_mpv_http_headers, build_ytdl_raw_options, clamp_audio_delay,
    clamp_speed, clamp_volume, detect_ytdl_binary,
};
use parking_lot::Mutex;

use crate::frame::{FrameExchange, VideoFrame};
use crate::renderer_egl::EglRenderer;
use crate::renderer_sw::SwRenderer;

/// Property observation ids (the `reply_userdata` of property-change events).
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

/// How often diagnostics are polled while a file is loaded.
const STATS_INTERVAL: Duration = Duration::from_millis(250);
/// Grace period before flushing the in-flight PBO when no new frame arrives.
const PBO_FLUSH_TIMEOUT: Duration = Duration::from_millis(4);
/// Idle heartbeat while no PBO is in flight.
const IDLE_HEARTBEAT: Duration = Duration::from_millis(50);

/// Which rendering path the engine selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RendererKind {
    /// Headless EGL + OpenGL FBO with asynchronous double-buffered PBO readback.
    EglPbo,
    /// `MPV_RENDER_API_TYPE_SW` software fallback.
    Software,
}

impl RendererKind {
    /// Human readable label used in diagnostics and the stats overlay.
    pub fn label(self) -> &'static str {
        match self {
            Self::EglPbo => "EGL/OpenGL (FBO + double PBO)",
            Self::Software => "Software (libmpv SW)",
        }
    }

    /// True when hardware decoding and GPU compositing feed the frames.
    pub fn is_gpu(self) -> bool {
        matches!(self, Self::EglPbo)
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
    /// Initial offscreen render target size in physical pixels.
    pub initial_viewport: (u32, u32),
    /// Skip EGL and use the software renderer (tests / `LUMINA_RENDERER=sw`).
    pub force_software_renderer: bool,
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
            video: config.video,
            audio: config.audio.clone(),
            network: config.network.clone(),
            initial_viewport: (1280, 720),
            force_software_renderer: force_sw,
        }
    }
}

/// Broadcast hub for events: every [`EventHub::subscribe`] call gets an
/// independent unbounded channel; disconnected receivers are pruned lazily.
pub(crate) struct EventHub<T> {
    subscribers: Arc<Mutex<Vec<Sender<T>>>>,
}

impl<T> Clone for EventHub<T> {
    fn clone(&self) -> Self {
        Self {
            subscribers: self.subscribers.clone(),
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
        }
    }

    pub fn subscribe(&self) -> Receiver<T> {
        let (tx, rx) = unbounded();
        self.subscribers.lock().push(tx);
        rx
    }
}

impl<T: Clone> EventHub<T> {
    pub fn publish(&self, event: &T) {
        let mut subscribers = self.subscribers.lock();
        subscribers.retain(|tx| tx.send(event.clone()).is_ok());
    }
}

#[derive(Debug)]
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
}

impl MpvBackend {
    /// Spawn the engine thread and wait until libmpv and the renderer are ready.
    pub fn spawn(config: EngineConfig) -> Result<Self, CoreError> {
        let event_hub = EventHub::new();
        let frame_hub = EventHub::new();
        let frames = FrameExchange::new();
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

    /// Notifications carrying the generation of every published frame.
    pub fn subscribe_frames(&self) -> Receiver<u64> {
        self.frame_hub.subscribe()
    }

    /// Which rendering path is active.
    pub fn renderer_kind(&self) -> RendererKind {
        self.renderer_kind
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
}

impl Drop for MpvBackend {
    fn drop(&mut self) {
        self.shutdown_engine();
    }
}

// ---------------------------------------------------------------------------
// Renderer dispatch
// ---------------------------------------------------------------------------

enum Renderer<'a> {
    Gpu(EglRenderer<'a>),
    Sw(SwRenderer),
}

impl Renderer<'_> {
    fn kind(&self) -> RendererKind {
        match self {
            Self::Gpu(_) => RendererKind::EglPbo,
            Self::Sw(_) => RendererKind::Software,
        }
    }

    fn resize(&mut self, width: u32, height: u32) -> Result<(), String> {
        match self {
            Self::Gpu(renderer) => renderer.resize(width, height),
            Self::Sw(renderer) => renderer.resize(width, height),
        }
    }

    fn render(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        match self {
            Self::Gpu(renderer) => renderer.render(frames, notify),
            Self::Sw(renderer) => renderer.render(frames, notify),
        }
    }

    fn flush_pending(
        &mut self,
        frames: &FrameExchange,
        notify: &mut dyn FnMut(u64),
    ) -> Result<(), String> {
        match self {
            Self::Gpu(renderer) => renderer.flush_pending(frames, notify),
            Self::Sw(renderer) => renderer.flush_pending(frames, notify),
        }
    }

    fn has_pending(&self) -> bool {
        match self {
            Self::Gpu(renderer) => renderer.has_pending(),
            Self::Sw(renderer) => renderer.has_pending(),
        }
    }
}

/// Mutable per-session state owned by the engine thread.
struct EngineState {
    media_loaded: bool,
    /// True once the loaded file is known to have a video track. Audio-only
    /// files never publish frames (the UI shows the album-art view instead).
    has_video: bool,
    /// Whether the EOF of the current file was already reported through the
    /// `eof-reached` property (so a deferred END_FILE is not reported twice).
    eof_emitted: bool,
    last_position: f64,
    last_duration: f64,
    volume: f64,
    muted: bool,
    speed: f64,
    last_tracks: Option<(Vec<TrackInfo>, Vec<TrackInfo>)>,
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
}

impl EngineState {
    fn new(config: &EngineConfig) -> Self {
        Self {
            media_loaded: false,
            has_video: false,
            eof_emitted: false,
            last_position: 0.0,
            last_duration: 0.0,
            volume: clamp_volume(config.volume),
            muted: false,
            speed: clamp_speed(config.speed),
            last_tracks: None,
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
        }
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

#[cfg(unix)]
fn set_numeric_locale_c() -> Result<(), String> {
    // SAFETY: plain libc call with a static NUL-terminated string.
    let result = unsafe { libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr()) };
    if result.is_null() {
        Err("setlocale(LC_NUMERIC, \"C\") failed".to_string())
    } else {
        Ok(())
    }
}

#[cfg(not(unix))]
fn set_numeric_locale_c() -> Result<(), String> {
    Ok(())
}

/// Choose a subtitle font that exists on the system, preferring the user's
/// configured font and falling back to an installed CJK font so Chinese,
/// Japanese and Korean subtitles never render as tofu boxes.
pub fn detect_subtitle_font(preferred: &str) -> String {
    if !cfg!(target_os = "linux") {
        return preferred.trim().to_string();
    }
    let preferred = preferred.trim();
    let font_available = |font: &str| -> bool {
        if font.is_empty() {
            return false;
        }
        std::process::Command::new("fc-match")
            .args(["-f", "%{family}", font])
            .output()
            .ok()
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
    if font_available(preferred) {
        return preferred.to_string();
    }
    // Ask fontconfig for any font supporting Chinese first.
    if let Ok(output) = std::process::Command::new("fc-list")
        .args([":lang=zh", "family"])
        .output()
        && output.status.success()
    {
        let text = String::from_utf8_lossy(&output.stdout);
        if let Some(family) = text.lines().find_map(|line| {
            line.split(',')
                .next()
                .map(str::trim)
                .filter(|f| !f.is_empty())
        }) {
            return family.to_string();
        }
    }
    for fallback in [
        "Noto Sans CJK SC",
        "Noto Sans CJK TC",
        "Noto Sans CJK JP",
        "Source Han Sans SC",
        "WenQuanYi Micro Hei",
        "Droid Sans Fallback",
    ] {
        if font_available(fallback) {
            return fallback.to_string();
        }
    }
    if preferred.is_empty() {
        "Noto Sans CJK SC".to_string()
    } else {
        preferred.to_string()
    }
}

fn configure_mpv(init: &MpvInitializer, config: &EngineConfig) -> Result<(), libmpv2::Error> {
    let mut subtitles = config.subtitles.clone();
    subtitles.validate();
    let subtitle_font = detect_subtitle_font(&subtitles.font);
    let scale = if subtitles.font_size > 0.0 {
        (subtitles.secondary_font_size / subtitles.font_size).clamp(0.1, 10.0)
    } else {
        1.0
    };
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
    if let Some(device) = config
        .audio
        .output_device
        .as_deref()
        .map(str::trim)
        .filter(|device| !device.is_empty())
    {
        options.push(("audio-device", device.to_string()));
    }
    options.extend(network_options(&config.network));
    for (name, value) in options {
        if init.set_option(name, value).is_err() {
            // Never log option values or libmpv error text here: proxy URLs
            // and HTTP headers may carry credentials.
            tracing::warn!(option = name, "failed to set libmpv option");
        }
    }
    Ok(())
}

fn escape_list_value(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            ',' => escaped.push_str("\\,"),
            '\r' | '\n' => escaped.push(' '),
            other => escaped.push(other),
        }
    }
    escaped
}

/// Build the libmpv options derived from [`NetworkConfig`]. Values are never
/// logged by callers because they may contain proxy credentials or headers.
fn network_options(network: &NetworkConfig) -> Vec<(&'static str, String)> {
    let binary = detect_ytdl_binary(network.ytdl_path.as_deref());
    let ytdl_enabled = network.ytdl_enabled && binary.is_some();
    let script_opts = if ytdl_enabled {
        match &binary {
            Some(path) => format!(
                "ytdl_hook-ytdl_path={}",
                escape_list_value(&path.to_string_lossy())
            ),
            None => String::new(),
        }
    } else {
        String::new()
    };
    let header_fields = build_mpv_http_headers(network)
        .iter()
        .map(|field| escape_list_value(field))
        .collect::<Vec<_>>()
        .join(",");
    vec![
        ("ytdl", if ytdl_enabled { "yes" } else { "no" }.to_string()),
        (
            "ytdl-format",
            network.ytdl_quality.ytdl_format().to_string(),
        ),
        ("script-opts", script_opts),
        ("ytdl-raw-options", build_ytdl_raw_options(network)),
        ("http-proxy", network.proxy.clone().unwrap_or_default()),
        ("user-agent", network.user_agent.clone().unwrap_or_default()),
        ("referrer", network.referrer.clone().unwrap_or_default()),
        ("http-header-fields", header_fields),
        ("cache", "auto".to_string()),
        ("demuxer-max-bytes", format!("{}MiB", network.cache_max_mib)),
        ("demuxer-readahead-secs", network.readahead_secs.to_string()),
    ]
}

fn apply_network_options(mpv: &Mpv, network: &NetworkConfig, event_hub: &EventHub<PlaybackEvent>) {
    for (name, value) in network_options(network) {
        if mpv.set_property(name, value.as_str()).is_err() {
            tracing::warn!(option = name, "failed to apply libmpv network option");
            event_hub.publish(&PlaybackEvent::Warning(format!(
                "failed to apply network option {name}"
            )));
        }
    }
}

fn make_render_notifier(
    update_flag: Arc<AtomicBool>,
    wake_tx: Sender<()>,
) -> impl Fn() + Send + 'static {
    move || {
        update_flag.store(true, Ordering::SeqCst);
        let _ = wake_tx.try_send(());
    }
}

/// Try the headless EGL/OpenGL path first, falling back to the libmpv
/// software renderer when EGL is unavailable or forced off.
fn create_renderer<'a>(
    mpv: &'a Mpv,
    config: &EngineConfig,
    update_flag: Arc<AtomicBool>,
    wake_tx: Sender<()>,
) -> Result<Renderer<'a>, String> {
    let (width, height) = config.initial_viewport;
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
            tracing::warn!(%gpu_error, "EGL/OpenGL unavailable; falling back to software renderer");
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

fn engine_thread(
    config: EngineConfig,
    command_rx: Receiver<EngineMessage>,
    event_hub: EventHub<PlaybackEvent>,
    frame_hub: EventHub<u64>,
    frames: FrameExchange,
    ready_tx: std::sync::mpsc::SyncSender<Result<RendererKind, String>>,
) {
    if let Err(err) = set_numeric_locale_c() {
        tracing::warn!(%err, "LC_NUMERIC=C could not be set; libmpv may reject initialization");
    }

    let mut mpv = match Mpv::with_initializer(|init| configure_mpv(&init, &config)) {
        Ok(mpv) => mpv,
        Err(err) => {
            let _ = ready_tx.send(Err(format!("failed to initialize libmpv: {err}")));
            return;
        }
    };

    // Wake the engine loop from both mpv events and render update callbacks.
    let (wake_tx, wake_rx) = unbounded::<()>();
    {
        let wake_tx = wake_tx.clone();
        mpv.set_wakeup_callback(move || {
            let _ = wake_tx.try_send(());
        });
    }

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
    ] {
        if let Err(err) = mpv.observe_property(name, format, id) {
            tracing::warn!(%err, property = name, "failed to observe libmpv property");
        }
    }

    let update_flag = Arc::new(AtomicBool::new(false));
    let mut renderer = match create_renderer(&mpv, &config, update_flag.clone(), wake_tx.clone()) {
        Ok(renderer) => renderer,
        Err(message) => {
            let _ = ready_tx.send(Err(message));
            return;
        }
    };
    let renderer_kind = renderer.kind();
    tracing::info!(
        renderer = renderer_kind.label(),
        "libmpv engine started (mpv {})",
        mpv.get_property::<String>("mpv-version")
            .unwrap_or_default()
    );
    if ready_tx.send(Ok(renderer_kind)).is_err() {
        // Caller disappeared during startup.
        drop(renderer);
        return;
    }
    drop(ready_tx);

    let mut state = EngineState::new(&config);
    state.volume = mpv
        .get_property::<f64>("volume")
        .map(clamp_volume)
        .unwrap_or(state.volume);
    state.speed = mpv
        .get_property::<f64>("speed")
        .map(clamp_speed)
        .unwrap_or(state.speed);
    apply_audio_norm_filter(&mpv, state.audio_normalization, &event_hub);
    refresh_audio_devices(&mpv, &mut state, &event_hub, true);

    let mut notify_frame = |generation: u64| {
        tracing::debug!(generation, "frame published");
        frame_hub.publish(&generation);
    };

    // When the currently in-flight PBO readback was issued. Flushed as soon as
    // the grace period elapses, even if mpv wakeups keep arriving.
    let mut pending_since: Option<Instant> = None;

    'engine: loop {
        // 1. Commands from the UI/core thread.
        loop {
            match command_rx.try_recv() {
                Ok(EngineMessage::Command(command)) => {
                    handle_command(
                        &mpv,
                        &mut renderer,
                        &mut state,
                        command,
                        &event_hub,
                        &frames,
                    );
                }
                Ok(EngineMessage::Shutdown) | Err(TryRecvError::Disconnected) => break 'engine,
                Err(TryRecvError::Empty) => break,
            }
        }

        // 2. Drain all pending libmpv events.
        loop {
            match mpv.wait_event(0.0) {
                Some(Ok(event)) => handle_mpv_event(&mpv, &mut state, event, &event_hub),
                Some(Err(err)) => {
                    // libmpv2 surfaces events carrying a negative error code
                    // (for example END_FILE with MPV_END_FILE_REASON_ERROR)
                    // as `Err`; treat those as playback errors so the UI can
                    // tell the user why a file did not play.
                    tracing::warn!(%err, "libmpv event error");
                    event_hub.publish(&PlaybackEvent::Error(format!("libmpv: {err}")));
                }
                None => break,
            }
        }

        // 3. Publish the in-flight PBO frame once its DMA grace period elapsed.
        //    Checking here (and not only in the select timeout) guarantees
        //    progress even when mpv wakeups arrive continuously.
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

        // 4. Render only when mpv signalled a new frame/redraw (or on resize).
        //    Nothing is uploaded or rendered while paused, idle, or when the
        //    current media is audio-only (the UI shows the album-art view).
        let frame_requested = update_flag.swap(false, Ordering::SeqCst);
        if state.media_loaded && state.has_video && (frame_requested || state.force_redraw) {
            tracing::debug!(
                frame_requested,
                force_redraw = state.force_redraw,
                "rendering frame"
            );
            state.force_redraw = false;
            if let Err(err) = renderer.render(&frames, &mut notify_frame) {
                tracing::warn!(%err, "frame render failed");
                event_hub.publish(&PlaybackEvent::Warning(format!("render error: {err}")));
            }
            pending_since = if renderer.has_pending() {
                Some(Instant::now())
            } else {
                None
            };
        } else if !state.has_video || !state.media_loaded {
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

        // 6. Sleep until an mpv event, frame update or command wakes us.
        let timeout = if state.force_redraw {
            Duration::ZERO
        } else if renderer.has_pending() {
            let elapsed = pending_since.map(|at| at.elapsed()).unwrap_or_default();
            PBO_FLUSH_TIMEOUT.saturating_sub(elapsed)
        } else {
            IDLE_HEARTBEAT
        };
        crossbeam_channel::select! {
            recv(command_rx) -> message => {
                // Handle the received message directly: a `select!` arm that
                // discarded it would lose commands (including Shutdown).
                match message {
                    Ok(EngineMessage::Shutdown) | Err(_) => break 'engine,
                    Ok(EngineMessage::Command(command)) => {
                        handle_command(
                            &mpv,
                            &mut renderer,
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
    // Explicit teardown order: GL/mpv render context first, then mpv core.
    tracing::info!("teardown: dropping renderer");
    drop(renderer);
    tracing::info!("teardown: renderer dropped; dropping mpv");
    drop(mpv);
    tracing::info!("teardown: mpv dropped");
}

// ---------------------------------------------------------------------------
// Commands
// ---------------------------------------------------------------------------

fn source_to_mpv_path(source: &MediaSource) -> Result<String, String> {
    match source {
        MediaSource::LocalPath(path) => Ok(path.to_string_lossy().into_owned()),
        MediaSource::Uri(uri) => Ok(uri.clone()),
        MediaSource::FileDescriptor { fd, .. } => {
            let proc_path = format!("/proc/self/fd/{fd}");
            if cfg!(target_os = "linux") && Path::new(&proc_path).exists() {
                Ok(proc_path)
            } else {
                Err(format!(
                    "file descriptor {fd} playback is only supported on Linux"
                ))
            }
        }
    }
}

fn track_property_value(id: Option<i64>) -> String {
    match id {
        Some(id) => id.to_string(),
        None => "no".to_string(),
    }
}

fn report_command_result(
    action: &str,
    result: Result<(), libmpv2::Error>,
    event_hub: &EventHub<PlaybackEvent>,
) {
    if let Err(err) = result {
        tracing::warn!(%err, action, "libmpv command failed");
        event_hub.publish(&PlaybackEvent::Warning(format!("{action}: {err}")));
    }
}

/// Build the labeled libmpv audio filter for a five-band equalizer. Bands
/// within 0.0001 dB of zero are omitted; disabled or flat equalizers return
/// `None` so the `@lumina_eq` filter can be removed.
pub fn build_audio_eq_filter(eq: &AudioEqualizer) -> Option<String> {
    if !eq.enabled {
        return None;
    }
    let mut parts = Vec::new();
    for (freq, gain) in EQ_BAND_FREQS.iter().copied().zip(eq.bands.iter().copied()) {
        if gain.abs() < 1e-4 {
            continue;
        }
        parts.push(format!("equalizer=f={freq}:t=q:w=1.4:g={gain}"));
    }
    if parts.is_empty() {
        None
    } else {
        Some(format!("@lumina_eq:lavfi=[{}]", parts.join(",")))
    }
}

fn set_labeled_filter(
    mpv: &Mpv,
    chain: &str,
    label: &str,
    filter: Option<String>,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let remove_target = format!("@{label}");
    let _ = mpv.command(chain, &["remove", remove_target.as_str()]);
    if let Some(filter) = filter {
        report_command_result(
            chain,
            mpv.command(chain, &["add", filter.as_str()]),
            event_hub,
        );
    }
}

fn apply_audio_eq_filter(mpv: &Mpv, eq: &AudioEqualizer, event_hub: &EventHub<PlaybackEvent>) {
    set_labeled_filter(mpv, "af", "lumina_eq", build_audio_eq_filter(eq), event_hub);
}

/// Build the labeled libmpv audio filter for loudness normalization. Uses an
/// independent `@lumina_norm` label so it composes cleanly alongside `@lumina_eq`.
pub fn build_audio_norm_filter(mode: AudioNormalization) -> Option<String> {
    match mode {
        AudioNormalization::Off => None,
        AudioNormalization::Dynamic => {
            Some("@lumina_norm:lavfi=[dynaudnorm=f=150:g=15]".to_string())
        }
        AudioNormalization::EbuR128 => {
            Some("@lumina_norm:lavfi=[loudnorm=I=-16:TP=-1.5:LRA=11]".to_string())
        }
    }
}

fn apply_audio_norm_filter(
    mpv: &Mpv,
    mode: AudioNormalization,
    event_hub: &EventHub<PlaybackEvent>,
) {
    set_labeled_filter(
        mpv,
        "af",
        "lumina_norm",
        build_audio_norm_filter(mode),
        event_hub,
    );
}

fn apply_flip_filters(mpv: &Mpv, transform: VideoTransform, event_hub: &EventHub<PlaybackEvent>) {
    let hflip = transform.flip_h.then(|| "@lumina_hflip:hflip".to_string());
    set_labeled_filter(mpv, "vf", "lumina_hflip", hflip, event_hub);
    let vflip = transform.flip_v.then(|| "@lumina_vflip:vflip".to_string());
    set_labeled_filter(mpv, "vf", "lumina_vflip", vflip, event_hub);
}

fn apply_color_properties(
    mpv: &Mpv,
    adjustments: VideoAdjustments,
    event_hub: Option<&EventHub<PlaybackEvent>>,
) {
    for (name, value) in [
        ("brightness", adjustments.brightness),
        ("contrast", adjustments.contrast),
        ("saturation", adjustments.saturation),
        ("gamma", adjustments.gamma),
        ("hue", adjustments.hue),
    ] {
        let result = mpv.set_property(name, value);
        if let Some(event_hub) = event_hub {
            report_command_result(name, result, event_hub);
        } else if let Err(err) = result {
            tracing::debug!(%err, property = name, "failed to apply color adjustment");
        }
    }
}

/// Encode a rendered BGRA frame to PNG or JPEG (chosen by the destination
/// extension), swizzling BGRA to RGBA for the `image` crate.
pub fn encode_bgra_frame(frame: &VideoFrame, path: &Path) -> Result<(), String> {
    if !frame.is_consistent() {
        return Err("frame has inconsistent dimensions or pixel buffer".to_string());
    }
    let width = frame.width;
    let height = frame.height;
    let row_bytes = width as usize * 4;
    let stride = frame.stride as usize;
    let mut rgba = vec![0u8; row_bytes * height as usize];
    for row in 0..height as usize {
        let src_start = row * stride;
        let dst_start = row * row_bytes;
        let src = &frame.pixels[src_start..src_start + row_bytes];
        let dst = &mut rgba[dst_start..dst_start + row_bytes];
        for (src_px, dst_px) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
            dst_px[0] = src_px[2];
            dst_px[1] = src_px[1];
            dst_px[2] = src_px[0];
            dst_px[3] = src_px[3];
        }
    }
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        std::fs::create_dir_all(parent).map_err(|err| {
            format!(
                "failed to create screenshot directory {}: {err}",
                parent.display()
            )
        })?;
    }
    let is_jpeg = path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("jpg") || ext.eq_ignore_ascii_case("jpeg"));
    if is_jpeg {
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        for pixel in rgba.chunks_exact(4) {
            rgb.extend_from_slice(&pixel[..3]);
        }
        let image = image::RgbImage::from_raw(width, height, rgb)
            .ok_or_else(|| "failed to allocate JPEG image buffer".to_string())?;
        image
            .save(path)
            .map_err(|err| format!("failed to encode JPEG: {err}"))
    } else {
        let image = image::RgbaImage::from_raw(width, height, rgba)
            .ok_or_else(|| "failed to allocate PNG image buffer".to_string())?;
        image
            .save(path)
            .map_err(|err| format!("failed to encode PNG: {err}"))
    }
}

fn wait_for_screenshot_file(path: &Path, timeout: Duration) -> bool {
    let deadline = Instant::now() + timeout;
    loop {
        if std::fs::metadata(path)
            .map(|meta| meta.is_file() && meta.len() > 0)
            .unwrap_or(false)
        {
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn take_screenshot(
    mpv: &Mpv,
    renderer: &mut Renderer<'_>,
    state: &mut EngineState,
    path: &Path,
    mode: ScreenshotMode,
    event_hub: &EventHub<PlaybackEvent>,
    frames: &FrameExchange,
) {
    if let Some(parent) = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        && let Err(err) = std::fs::create_dir_all(parent)
    {
        event_hub.publish(&PlaybackEvent::ScreenshotFailed(format!(
            "failed to create screenshot directory {}: {err}",
            parent.display()
        )));
        return;
    }

    let path_string = path.to_string_lossy().into_owned();
    let mpv_saved = match mpv.command(
        "screenshot-to-file",
        &[path_string.as_str(), mode.as_mpv_arg()],
    ) {
        Ok(()) => wait_for_screenshot_file(path, Duration::from_millis(500)),
        Err(err) => {
            tracing::debug!(%err, "libmpv screenshot-to-file failed; using frame fallback");
            false
        }
    };
    if mpv_saved {
        event_hub.publish(&PlaybackEvent::ScreenshotSaved(path.to_path_buf()));
        return;
    }

    let mut latest = frames.peek_latest();
    if latest.is_none() && state.media_loaded && state.has_video {
        let mut ignore_notify = |_generation: u64| {};
        if let Err(err) = renderer.render(frames, &mut ignore_notify) {
            tracing::debug!(%err, "failed to render frame for screenshot fallback");
        } else if let Err(err) = renderer.flush_pending(frames, &mut ignore_notify) {
            tracing::debug!(%err, "failed to flush frame for screenshot fallback");
        }
        latest = frames.peek_latest();
    }

    match latest {
        Some(frame) if frame.is_consistent() => match encode_bgra_frame(&frame, path) {
            Ok(()) => {
                event_hub.publish(&PlaybackEvent::ScreenshotSaved(path.to_path_buf()));
            }
            Err(message) => {
                event_hub.publish(&PlaybackEvent::ScreenshotFailed(message));
            }
        },
        _ => {
            event_hub.publish(&PlaybackEvent::ScreenshotFailed(
                "libmpv screenshot failed and no rendered frame is available".to_string(),
            ));
        }
    }
}

fn handle_command(
    mpv: &Mpv,
    renderer: &mut Renderer<'_>,
    state: &mut EngineState,
    command: PlaybackCommand,
    event_hub: &EventHub<PlaybackEvent>,
    frames: &FrameExchange,
) {
    match &command {
        PlaybackCommand::UpdateNetworkConfig(_) => {
            tracing::debug!("handling playback command UpdateNetworkConfig");
        }
        _ => tracing::debug!(?command, "handling playback command"),
    }
    match command {
        PlaybackCommand::Load {
            source,
            start_position_secs,
        } => {
            let path = match source_to_mpv_path(&source) {
                Ok(path) => path,
                Err(message) => {
                    event_hub.publish(&PlaybackEvent::Error(message));
                    return;
                }
            };
            // Reset per-file state before mpv starts emitting events for the
            // next file.
            set_buffering(state, false, None, event_hub);
            state.media_loaded = false;
            state.has_video = false;
            state.eof_emitted = false;
            state.force_redraw = false;
            state.last_position = 0.0;
            state.last_duration = 0.0;
            state.last_tracks = None;
            state.last_stats = None;
            state.last_stats_at = None;
            state.chapters.clear();
            state.video_transform = VideoTransform::default();
            state.audio_delay = 0.0;

            let _ = mpv.set_property("pause", false);
            let _ = mpv.set_property("sub-delay", 0.0);
            let _ = mpv.set_property("audio-delay", 0.0);
            let _ = mpv.set_property("video-rotate", 0i64);
            let _ = mpv.set_property("video-aspect-override", "-1");
            let _ = mpv.set_property("video-zoom", 0.0f64);
            let _ = mpv.set_property("video-pan-x", 0.0f64);
            let _ = mpv.set_property("video-pan-y", 0.0f64);
            let _ = mpv.set_property("ab-loop-a", "no");
            let _ = mpv.set_property("ab-loop-b", "no");
            let _ = mpv.command("vf", &["remove", "@lumina_hflip"]);
            let _ = mpv.command("vf", &["remove", "@lumina_vflip"]);
            let _ = mpv.set_property("secondary-sid", "no");
            let _ = mpv.set_property("sid", "auto");
            let _ = mpv.set_property("aid", "auto");
            // Session-scoped color adjustments remain active across files.
            apply_color_properties(mpv, state.video_adjustments, None);

            let result = match start_position_secs.filter(|p| p.is_finite() && *p > 0.0) {
                Some(position) => mpv.command(
                    "loadfile",
                    &[&path, "replace", "-1", &format!("start=+{position:.3}")],
                ),
                None => mpv.command("loadfile", &[&path, "replace"]),
            };
            if let Err(err) = result {
                event_hub.publish(&PlaybackEvent::Error(format!(
                    "failed to load {path}: {err}"
                )));
            }
        }
        PlaybackCommand::Play => {
            report_command_result("play", mpv.set_property("pause", false), event_hub);
        }
        PlaybackCommand::Pause => {
            report_command_result("pause", mpv.set_property("pause", true), event_hub);
        }
        PlaybackCommand::TogglePause => {
            report_command_result("toggle pause", mpv.command("cycle", &["pause"]), event_hub);
        }
        PlaybackCommand::Stop => {
            report_command_result("stop", mpv.command("stop", &[]), event_hub);
        }
        PlaybackCommand::SeekAbsolute(seconds) => {
            // Ignore seeks while no file is loaded (mpv rejects them).
            if state.media_loaded && seconds.is_finite() {
                let target = seconds.max(0.0);
                state.last_position = target;
                report_command_result(
                    "seek",
                    mpv.command("seek", &[&format!("{target:.3}"), "absolute+exact"]),
                    event_hub,
                );
            }
        }
        PlaybackCommand::SeekRelative(delta) => {
            if state.media_loaded && delta.is_finite() {
                report_command_result(
                    "seek",
                    mpv.command("seek", &[&format!("{delta:.3}"), "relative"]),
                    event_hub,
                );
            }
        }
        PlaybackCommand::SetVolume(volume) => {
            let volume = clamp_volume(volume);
            state.volume = volume;
            report_command_result("volume", mpv.set_property("volume", volume), event_hub);
        }
        PlaybackCommand::SetMute(muted) => {
            state.muted = muted;
            report_command_result("mute", mpv.set_property("mute", muted), event_hub);
        }
        PlaybackCommand::SetSpeed(speed) => {
            let speed = clamp_speed(speed);
            state.speed = speed;
            report_command_result("speed", mpv.set_property("speed", speed), event_hub);
        }
        PlaybackCommand::SetAudioTrack(id) => {
            let value = track_property_value(id);
            report_command_result("aid", mpv.set_property("aid", value), event_hub);
        }
        PlaybackCommand::SetSubtitleTrack(id) => {
            let value = track_property_value(id);
            report_command_result("sid", mpv.set_property("sid", value), event_hub);
        }
        PlaybackCommand::SetSecondarySubtitleTrack(id) => {
            let value = track_property_value(id);
            report_command_result(
                "secondary-sid",
                mpv.set_property("secondary-sid", value),
                event_hub,
            );
        }
        PlaybackCommand::AddExternalSubtitle(path) => {
            let path = path.to_string_lossy().into_owned();
            report_command_result(
                "sub-add",
                mpv.command("sub-add", &[&path, "select"]),
                event_hub,
            );
        }
        PlaybackCommand::SetSubtitleDelay(delay) => {
            if delay.is_finite() {
                report_command_result("sub-delay", mpv.set_property("sub-delay", delay), event_hub);
            }
        }
        PlaybackCommand::UpdateSubtitleStyle(mut style) => {
            style.validate();
            let scale = (style.secondary_font_size / style.font_size).clamp(0.1, 10.0);
            let font = detect_subtitle_font(&style.font);
            report_command_result("sub-font", mpv.set_property("sub-font", font), event_hub);
            report_command_result(
                "sub-font-size",
                mpv.set_property("sub-font-size", style.font_size as f64),
                event_hub,
            );
            report_command_result(
                "secondary-sub-scale",
                mpv.set_property("secondary-sub-scale", scale as f64),
                event_hub,
            );
            report_command_result(
                "sub-codepage",
                mpv.set_property("sub-codepage", style.codepage.as_str()),
                event_hub,
            );
            let auto_value = if style.auto_load { "fuzzy" } else { "no" };
            report_command_result(
                "sub-auto",
                mpv.set_property("sub-auto", auto_value),
                event_hub,
            );
            report_command_result(
                "sub-scale",
                mpv.set_property("sub-scale", style.scale as f64),
                event_hub,
            );
            report_command_result(
                "sub-pos",
                mpv.set_property("sub-pos", i64::from(style.pos)),
                event_hub,
            );
            report_command_result(
                "sub-color",
                mpv.set_property("sub-color", style.color.as_str()),
                event_hub,
            );
            report_command_result(
                "sub-border-size",
                mpv.set_property("sub-border-size", style.border_size as f64),
                event_hub,
            );
            report_command_result(
                "sub-border-color",
                mpv.set_property("sub-border-color", style.border_color.as_str()),
                event_hub,
            );
            let back_color = style.mpv_back_color();
            report_command_result(
                "sub-back-color",
                mpv.set_property("sub-back-color", back_color.as_str()),
                event_hub,
            );
            let bold_value = if style.bold { "yes" } else { "no" };
            report_command_result(
                "sub-bold",
                mpv.set_property("sub-bold", bold_value),
                event_hub,
            );
            let ass_override = if style.override_ass { "force" } else { "yes" };
            report_command_result(
                "sub-ass-override",
                mpv.set_property("sub-ass-override", ass_override),
                event_hub,
            );
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetHwDecMode(mode) => {
            let result = mpv.set_property("hwdec", mode.as_mpv_value());
            report_command_result("hwdec", result, event_hub);
            state.last_stats_at = None;
            if state.media_loaded {
                // Force the video decoder to be re-created with the new mode.
                let _ = mpv.command("seek", &["0", "relative"]);
            }
        }
        PlaybackCommand::ResizeViewport { width, height } => {
            if width == 0 || height == 0 {
                return;
            }
            state.viewport = (width, height);
            match renderer.resize(width, height) {
                Ok(()) => {
                    state.force_redraw = true;
                }
                Err(err) => {
                    tracing::warn!(%err, width, height, "failed to resize video target");
                    event_hub.publish(&PlaybackEvent::Warning(format!("resize failed: {err}")));
                }
            }
        }
        PlaybackCommand::SeekChapter(index) => {
            if state.media_loaded
                && let Some(chapter) = state.chapters.get(index).cloned()
            {
                state.last_position = chapter.start_secs;
                report_command_result(
                    "seek chapter",
                    mpv.command(
                        "seek",
                        &[&format!("{:.3}", chapter.start_secs), "absolute+exact"],
                    ),
                    event_hub,
                );
            }
        }
        PlaybackCommand::SetAbLoop { a, b } => {
            let normalize = |value: Option<f64>| {
                value
                    .filter(|value| value.is_finite())
                    .map(|value| value.max(0.0))
            };
            let a = normalize(a);
            let b = normalize(b);
            let value_string = |value: Option<f64>| match value {
                Some(value) => format!("{value:.3}"),
                None => "no".to_string(),
            };
            report_command_result(
                "ab-loop-a",
                mpv.set_property("ab-loop-a", value_string(a)),
                event_hub,
            );
            report_command_result(
                "ab-loop-b",
                mpv.set_property("ab-loop-b", value_string(b)),
                event_hub,
            );
            if let (Some(a_value), Some(b_value)) = (a, b)
                && state.last_position > b_value
            {
                state.last_position = a_value;
                report_command_result(
                    "ab-loop seek",
                    mpv.command("seek", &[&format!("{a_value:.3}"), "absolute+exact"]),
                    event_hub,
                );
            }
        }
        PlaybackCommand::TakeScreenshot { path, mode } => {
            take_screenshot(mpv, renderer, state, &path, mode, event_hub, frames);
        }
        PlaybackCommand::FrameStepForward => {
            if state.media_loaded && state.has_video {
                report_command_result("frame-step", mpv.command("frame-step", &[]), event_hub);
                state.force_redraw = true;
            }
        }
        PlaybackCommand::FrameStepBackward => {
            if state.media_loaded && state.has_video {
                report_command_result(
                    "frame-back-step",
                    mpv.command("frame-back-step", &[]),
                    event_hub,
                );
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetVideoTransform(transform) => {
            let transform = transform.clamped();
            state.video_transform = transform;
            report_command_result(
                "video-rotate",
                mpv.set_property("video-rotate", transform.rotation.degrees() as i64),
                event_hub,
            );
            report_command_result(
                "video-aspect-override",
                mpv.set_property("video-aspect-override", transform.aspect.mpv_value()),
                event_hub,
            );
            report_command_result(
                "video-zoom",
                mpv.set_property("video-zoom", transform.zoom),
                event_hub,
            );
            report_command_result(
                "video-pan-x",
                mpv.set_property("video-pan-x", transform.pan_x),
                event_hub,
            );
            report_command_result(
                "video-pan-y",
                mpv.set_property("video-pan-y", transform.pan_y),
                event_hub,
            );
            apply_flip_filters(mpv, transform, event_hub);
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetVideoAdjustments(adjustments) => {
            let adjustments = adjustments.clamped();
            state.video_adjustments = adjustments;
            apply_color_properties(mpv, adjustments, Some(event_hub));
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetDeinterlace(mode) => {
            state.video_deinterlace = mode;
            report_command_result(
                "deinterlace",
                mpv.set_property("deinterlace", mode.as_mpv_value()),
                event_hub,
            );
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetToneMapping(mode) => {
            state.tone_mapping = mode;
            report_command_result(
                "tone-mapping",
                mpv.set_property("tone-mapping", mode.as_mpv_value()),
                event_hub,
            );
            if state.media_loaded && state.has_video {
                state.force_redraw = true;
            }
        }
        PlaybackCommand::SetAudioDelay(delay) => {
            let delay = clamp_audio_delay(delay);
            state.audio_delay = delay;
            report_command_result(
                "audio-delay",
                mpv.set_property("audio-delay", delay),
                event_hub,
            );
        }
        PlaybackCommand::SetAudioEqualizer(eq) => {
            let eq = eq.clamped();
            state.audio_eq = eq;
            apply_audio_eq_filter(mpv, &eq, event_hub);
        }
        PlaybackCommand::SetAudioDevice(name) => {
            let value = {
                let trimmed = name.trim();
                if trimmed.is_empty() { "auto" } else { trimmed }
            };
            report_command_result(
                "audio-device",
                mpv.set_property("audio-device", value),
                event_hub,
            );
            refresh_audio_devices(mpv, state, event_hub, true);
        }
        PlaybackCommand::RefreshAudioDevices => {
            refresh_audio_devices(mpv, state, event_hub, true);
        }
        PlaybackCommand::SetAudioNormalization(mode) => {
            state.audio_normalization = mode;
            apply_audio_norm_filter(mpv, mode, event_hub);
        }
        PlaybackCommand::UpdateNetworkConfig(network) => {
            apply_network_options(mpv, &network, event_hub);
        }
    }
}

// ---------------------------------------------------------------------------
// mpv events
// ---------------------------------------------------------------------------

fn handle_mpv_event(
    mpv: &Mpv,
    state: &mut EngineState,
    event: Event<'_>,
    event_hub: &EventHub<PlaybackEvent>,
) {
    match event {
        Event::LogMessage {
            prefix,
            level,
            text,
            ..
        } => {
            tracing::warn!(target: "libmpv", prefix, level, "{}", text.trim_end());
        }
        Event::PropertyChange {
            name,
            change,
            reply_userdata,
        } => match (reply_userdata, change) {
            (OBS_PAUSE, PropertyData::Flag(paused)) => {
                tracing::debug!(
                    paused,
                    media_loaded = state.media_loaded,
                    "pause property changed"
                );
                if state.media_loaded {
                    event_hub.publish(&PlaybackEvent::StateChanged(if paused {
                        PlaybackStatus::Paused
                    } else {
                        PlaybackStatus::Playing
                    }));
                }
            }
            (OBS_TIME_POS, PropertyData::Double(position)) => {
                if state.media_loaded && position.is_finite() {
                    let position = position.max(0.0);
                    state.last_position = position;
                    event_hub.publish(&PlaybackEvent::PositionChanged {
                        position,
                        duration: state.last_duration,
                    });
                }
            }
            (OBS_DURATION, PropertyData::Double(duration)) => {
                if duration.is_finite() && duration >= 0.0 {
                    state.last_duration = duration;
                }
            }
            (OBS_VOLUME, PropertyData::Double(volume)) => {
                let volume = clamp_volume(volume);
                state.volume = volume;
                event_hub.publish(&PlaybackEvent::VolumeChanged {
                    volume,
                    muted: state.muted,
                });
            }
            (OBS_MUTE, PropertyData::Flag(muted)) => {
                state.muted = muted;
                event_hub.publish(&PlaybackEvent::VolumeChanged {
                    volume: state.volume,
                    muted,
                });
            }
            (OBS_SPEED, PropertyData::Double(speed)) => {
                let speed = clamp_speed(speed);
                state.speed = speed;
                event_hub.publish(&PlaybackEvent::SpeedChanged(speed));
            }
            (OBS_PAUSED_FOR_CACHE, PropertyData::Flag(paused)) => {
                let percent = if paused {
                    mpv.get_property::<i64>("cache-buffering-state")
                        .ok()
                        .map(|value| value.clamp(0, 100) as u8)
                        .or(state.buffering_percent)
                } else {
                    None
                };
                set_buffering(state, paused, percent, event_hub);
            }
            (OBS_CACHE_BUFFERING, PropertyData::Int64(value)) => {
                let percent = Some(value.clamp(0, 100) as u8);
                let buffering = state.buffering;
                set_buffering(state, buffering, percent, event_hub);
            }
            (OBS_CHAPTER, PropertyData::Int64(chapter)) => {
                if state.media_loaded {
                    let index = usize::try_from(chapter).ok();
                    event_hub.publish(&PlaybackEvent::CurrentChapterChanged(index));
                }
            }
            (OBS_AUDIO_DEVICE, PropertyData::Str(_)) => {
                refresh_audio_devices(mpv, state, event_hub, false);
            }
            (OBS_EOF_REACHED, PropertyData::Flag(true)) => {
                // With keep-open=yes mpv keeps the last frame on screen and
                // defers MPV_EVENT_END_FILE; report EOF as soon as the
                // eof-reached property flips so auto-advance works promptly.
                if state.media_loaded && !state.eof_emitted {
                    state.eof_emitted = true;
                    state.media_loaded = false;
                    state.has_video = false;
                    state.force_redraw = false;
                    set_buffering(state, false, None, event_hub);
                    event_hub.publish(&PlaybackEvent::EndOfFile {
                        reason: EofReason::Eof,
                    });
                }
            }
            _ => {
                tracing::trace!(property = name, "unhandled property change");
            }
        },
        Event::FileLoaded => {
            state.media_loaded = true;
            state.eof_emitted = false;
            state.last_position = 0.0;
            state.last_stats = None;
            let duration = mpv.get_property::<f64>("duration").unwrap_or(0.0);
            state.last_duration = if duration.is_finite() {
                duration.max(0.0)
            } else {
                0.0
            };
            let paused = mpv.get_property::<bool>("pause").unwrap_or(false);

            let tracks = match query_track_snapshot(mpv) {
                Ok(tracks) => tracks,
                Err(err) => {
                    tracing::warn!(%err, "failed to query track-list after FileLoaded");
                    TrackSnapshot::default()
                }
            };
            tracing::debug!(
                video = tracks.video.len(),
                audio = tracks.audio.len(),
                subtitle = tracks.subtitle.len(),
                "FileLoaded track snapshot"
            );
            refresh_tracks_from_snapshot(state, &tracks, event_hub);

            let chapters = match query_raw_chapters(mpv) {
                Ok(chapters) => chapters,
                Err(err) => {
                    tracing::warn!(%err, "failed to query chapter-list after FileLoaded");
                    Vec::new()
                }
            };
            state.chapters = chapters.clone();
            event_hub.publish(&PlaybackEvent::ChaptersUpdated(chapters));
            let initial_chapter = mpv
                .get_property::<i64>("chapter")
                .ok()
                .and_then(|chapter| usize::try_from(chapter).ok());
            event_hub.publish(&PlaybackEvent::CurrentChapterChanged(initial_chapter));
            // Session-scoped adjustments, equalizer and loudness normalization survive file loads.
            apply_color_properties(mpv, state.video_adjustments, None);
            apply_audio_eq_filter(mpv, &state.audio_eq, event_hub);
            apply_audio_norm_filter(mpv, state.audio_normalization, event_hub);

            let video_track = tracks.video.first();
            let video_codec = video_track
                .and_then(|track| track.codec.clone())
                .or_else(|| {
                    mpv.get_property::<String>("video-codec")
                        .ok()
                        .filter(|codec| !codec.is_empty())
                });
            let audio_codec = mpv
                .get_property::<String>("audio-codec-name")
                .ok()
                .filter(|codec| !codec.is_empty())
                .or_else(|| tracks.audio.first().and_then(|track| track.codec.clone()));
            let width = tracks.video_width.or_else(|| {
                mpv.get_property::<i64>("dwidth")
                    .ok()
                    .filter(|w| *w > 0)
                    .map(|w| w as u32)
            });
            let height = tracks.video_height.or_else(|| {
                mpv.get_property::<i64>("dheight")
                    .ok()
                    .filter(|h| *h > 0)
                    .map(|h| h as u32)
            });
            let has_video = !tracks.video.is_empty() || width.is_some();
            state.has_video = has_video;
            if has_video {
                // Draw the first frame even if the update callback raced
                // ahead of FileLoaded.
                state.force_redraw = true;
            }
            let has_audio = !tracks.audio.is_empty() || audio_codec.is_some();
            let title = mpv
                .get_property::<String>("media-title")
                .unwrap_or_default();
            let metadata = MediaMetadata {
                title,
                artist: None,
                album: None,
                duration_secs: state.last_duration,
                has_video,
                has_audio,
                width: if has_video { width } else { None },
                height: if has_video { height } else { None },
                video_codec: if has_video { video_codec } else { None },
                audio_codec,
            };
            event_hub.publish(&PlaybackEvent::MediaLoaded(metadata));
            event_hub.publish(&PlaybackEvent::StateChanged(if paused {
                PlaybackStatus::Paused
            } else {
                PlaybackStatus::Playing
            }));
        }
        Event::VideoReconfig | Event::AudioReconfig => {
            if state.media_loaded {
                refresh_tracks(mpv, state, event_hub);
                state.last_stats = None;
            }
        }
        Event::EndFile(reason) => {
            let was_loaded = state.media_loaded;
            let eof_already_emitted = state.eof_emitted;
            set_buffering(state, false, None, event_hub);
            state.media_loaded = false;
            state.has_video = false;
            state.eof_emitted = false;
            state.force_redraw = false;
            let mapped = if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_EOF {
                EofReason::Eof
            } else if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_STOP {
                EofReason::Stopped
            } else if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_QUIT {
                EofReason::Quit
            } else if reason == sys::mpv_end_file_reason_MPV_END_FILE_REASON_REDIRECT {
                EofReason::Redirect
            } else {
                EofReason::Error
            };
            match mapped {
                EofReason::Eof => {
                    // Ignore the deferred END_FILE mpv emits when replacing a
                    // finished file (keep-open), and avoid a duplicate report
                    // when `eof-reached` already surfaced this EOF.
                    if was_loaded && !eof_already_emitted {
                        event_hub.publish(&PlaybackEvent::EndOfFile {
                            reason: EofReason::Eof,
                        });
                    }
                }
                EofReason::Stopped | EofReason::Quit => {
                    if was_loaded {
                        event_hub.publish(&PlaybackEvent::EndOfFile { reason: mapped });
                    }
                }
                EofReason::Redirect => {}
                EofReason::Error => {
                    event_hub.publish(&PlaybackEvent::EndOfFile {
                        reason: EofReason::Error,
                    });
                    event_hub.publish(&PlaybackEvent::Error(
                        "playback ended because of an error".to_string(),
                    ));
                }
            }
        }
        Event::Seek | Event::PlaybackRestart | Event::StartFile => {}
        Event::QueueOverflow => {
            tracing::warn!("libmpv event queue overflow");
        }
        _ => {}
    }
}

// ---------------------------------------------------------------------------
// Track-list inspection via raw mpv_node (libmpv2's safe API has no Node
// support in property-change events).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
struct RawTrack {
    id: i64,
    kind: String,
    title: Option<String>,
    lang: Option<String>,
    codec: Option<String>,
    selected: bool,
    external: bool,
    default: bool,
    /// Embedded album art attached to audio files (`albumart` in track-list).
    albumart: bool,
    demux_w: Option<u32>,
    demux_h: Option<u32>,
}

#[derive(Debug, Clone, Default)]
struct TrackSnapshot {
    video: Vec<TrackInfo>,
    audio: Vec<TrackInfo>,
    subtitle: Vec<TrackInfo>,
    video_width: Option<u32>,
    video_height: Option<u32>,
}

unsafe fn node_map_get<'a>(list: &'a sys::mpv_node_list, key: &str) -> Option<&'a sys::mpv_node> {
    if list.num <= 0 || list.keys.is_null() || list.values.is_null() {
        return None;
    }
    for index in 0..list.num as usize {
        // SAFETY: keys/values have `num` valid entries for NODE_MAP.
        let key_ptr = unsafe { *list.keys.add(index) };
        if key_ptr.is_null() {
            continue;
        }
        let key_str = unsafe { CStr::from_ptr(key_ptr) }.to_str().ok()?;
        if key_str == key {
            return Some(unsafe { &*list.values.add(index) });
        }
    }
    None
}

unsafe fn node_as_string(node: &sys::mpv_node) -> Option<String> {
    if node.format != sys::mpv_format_MPV_FORMAT_STRING {
        return None;
    }
    // SAFETY: format guarantees `u.string` is a NUL-terminated C string.
    let ptr = unsafe { node.u.string };
    if ptr.is_null() {
        return None;
    }
    unsafe { CStr::from_ptr(ptr) }
        .to_str()
        .ok()
        .map(str::to_string)
}

unsafe fn node_as_i64(node: &sys::mpv_node) -> Option<i64> {
    if node.format == sys::mpv_format_MPV_FORMAT_INT64 {
        Some(unsafe { node.u.int64 })
    } else {
        None
    }
}

unsafe fn node_as_f64(node: &sys::mpv_node) -> Option<f64> {
    match node.format {
        sys::mpv_format_MPV_FORMAT_DOUBLE => Some(unsafe { node.u.double_ }),
        sys::mpv_format_MPV_FORMAT_INT64 => Some(unsafe { node.u.int64 as f64 }),
        _ => None,
    }
}

unsafe fn node_as_bool(node: &sys::mpv_node) -> Option<bool> {
    match node.format {
        sys::mpv_format_MPV_FORMAT_FLAG => Some(unsafe { node.u.flag } != 0),
        sys::mpv_format_MPV_FORMAT_INT64 => Some(unsafe { node.u.int64 } != 0),
        _ => None,
    }
}

unsafe fn parse_track_list(node: &sys::mpv_node) -> Result<Vec<RawTrack>, String> {
    if node.format != sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        return Err("track-list is not an array".to_string());
    }
    // SAFETY: format guarantees `u.list` points to a valid node list.
    let list_ptr = unsafe { node.u.list };
    if list_ptr.is_null() {
        return Ok(Vec::new());
    }
    let list = unsafe { &*list_ptr };
    if list.num <= 0 || list.values.is_null() {
        return Ok(Vec::new());
    }
    let values = unsafe { std::slice::from_raw_parts(list.values, list.num as usize) };
    let mut tracks = Vec::with_capacity(values.len());
    for item in values {
        if item.format != sys::mpv_format_MPV_FORMAT_NODE_MAP {
            continue;
        }
        // SAFETY: NODE_MAP guarantees `u.list` is a valid map.
        let map_ptr = unsafe { item.u.list };
        if map_ptr.is_null() {
            continue;
        }
        let map = unsafe { &*map_ptr };
        let id = unsafe { node_map_get(map, "id") }
            .and_then(|n| unsafe { node_as_i64(n) })
            .unwrap_or(0);
        let kind = unsafe { node_map_get(map, "type") }
            .and_then(|n| unsafe { node_as_string(n) })
            .unwrap_or_default();
        let title =
            unsafe { node_map_get(map, "title") }.and_then(|n| unsafe { node_as_string(n) });
        let lang = unsafe { node_map_get(map, "lang") }.and_then(|n| unsafe { node_as_string(n) });
        let codec =
            unsafe { node_map_get(map, "codec") }.and_then(|n| unsafe { node_as_string(n) });
        let selected = unsafe { node_map_get(map, "selected") }
            .and_then(|n| unsafe { node_as_bool(n) })
            .unwrap_or(false);
        let external = unsafe { node_map_get(map, "external") }
            .and_then(|n| unsafe { node_as_bool(n) })
            .unwrap_or(false);
        let default = unsafe { node_map_get(map, "default") }
            .and_then(|n| unsafe { node_as_bool(n) })
            .unwrap_or(false);
        let albumart = unsafe { node_map_get(map, "albumart") }
            .and_then(|n| unsafe { node_as_bool(n) })
            .unwrap_or(false);
        let demux_w = unsafe { node_map_get(map, "demux-w") }
            .and_then(|n| unsafe { node_as_i64(n) })
            .filter(|w| *w > 0)
            .map(|w| w as u32);
        let demux_h = unsafe { node_map_get(map, "demux-h") }
            .and_then(|n| unsafe { node_as_i64(n) })
            .filter(|h| *h > 0)
            .map(|h| h as u32);
        tracks.push(RawTrack {
            id,
            kind,
            title,
            lang,
            codec,
            selected,
            external,
            default,
            albumart,
            demux_w,
            demux_h,
        });
    }
    Ok(tracks)
}

unsafe fn parse_chapter_list(node: &sys::mpv_node) -> Result<Vec<ChapterInfo>, String> {
    if node.format != sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        return Err("chapter-list is not an array".to_string());
    }
    // SAFETY: format guarantees `u.list` points to a valid node list.
    let list_ptr = unsafe { node.u.list };
    if list_ptr.is_null() {
        return Ok(Vec::new());
    }
    let list = unsafe { &*list_ptr };
    if list.num <= 0 || list.values.is_null() {
        return Ok(Vec::new());
    }
    let values = unsafe { std::slice::from_raw_parts(list.values, list.num as usize) };
    let mut chapters = Vec::with_capacity(values.len());
    for item in values {
        if item.format != sys::mpv_format_MPV_FORMAT_NODE_MAP {
            continue;
        }
        // SAFETY: NODE_MAP guarantees `u.list` is a valid map.
        let map_ptr = unsafe { item.u.list };
        if map_ptr.is_null() {
            continue;
        }
        let map = unsafe { &*map_ptr };
        let title = unsafe { node_map_get(map, "title") }
            .and_then(|node| unsafe { node_as_string(node) })
            .map(|title| title.trim().to_string())
            .unwrap_or_default();
        let start_secs = unsafe { node_map_get(map, "time") }
            .and_then(|node| unsafe { node_as_f64(node) })
            .filter(|time| time.is_finite())
            .map(|time| time.max(0.0))
            .unwrap_or(0.0);
        chapters.push(ChapterInfo {
            index: chapters.len(),
            title,
            start_secs,
        });
    }
    Ok(chapters)
}

/// Query `chapter-list` as a raw `mpv_node`.
fn query_raw_chapters(mpv: &Mpv) -> Result<Vec<ChapterInfo>, String> {
    let mut node = std::mem::MaybeUninit::<sys::mpv_node>::zeroed();
    // SAFETY: valid handle, static property name, node is owned by us until
    // mpv_free_node_contents.
    let err = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            c"chapter-list".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            node.as_mut_ptr() as *mut c_void,
        )
    };
    if err < 0 {
        return Err(sys::mpv_error_str(err).to_string());
    }
    let mut node = unsafe { node.assume_init() };
    let parsed = unsafe { parse_chapter_list(&node) };
    unsafe { sys::mpv_free_node_contents(&mut node) };
    parsed
}

unsafe fn parse_audio_device_list(node: &sys::mpv_node) -> Result<Vec<AudioDeviceInfo>, String> {
    if node.format != sys::mpv_format_MPV_FORMAT_NODE_ARRAY {
        return Err("audio-device-list is not an array".to_string());
    }
    // SAFETY: format guarantees `u.list` points to a valid node list.
    let list_ptr = unsafe { node.u.list };
    if list_ptr.is_null() {
        return Ok(Vec::new());
    }
    let list = unsafe { &*list_ptr };
    if list.num <= 0 || list.values.is_null() {
        return Ok(Vec::new());
    }
    let values = unsafe { std::slice::from_raw_parts(list.values, list.num as usize) };
    let mut devices = Vec::with_capacity(values.len());
    for item in values {
        if item.format != sys::mpv_format_MPV_FORMAT_NODE_MAP {
            continue;
        }
        // SAFETY: NODE_MAP guarantees `u.list` is a valid map.
        let map_ptr = unsafe { item.u.list };
        if map_ptr.is_null() {
            continue;
        }
        let map = unsafe { &*map_ptr };
        let Some(name) = unsafe { node_map_get(map, "name") }
            .and_then(|node| unsafe { node_as_string(node) })
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
        else {
            continue;
        };
        let description = unsafe { node_map_get(map, "description") }
            .and_then(|node| unsafe { node_as_string(node) })
            .map(|desc| desc.trim().to_string())
            .unwrap_or_default();
        devices.push(AudioDeviceInfo { name, description });
    }
    Ok(devices)
}

/// Query `audio-device-list` as a raw `mpv_node`.
fn query_raw_audio_devices(mpv: &Mpv) -> Result<Vec<AudioDeviceInfo>, String> {
    let mut node = std::mem::MaybeUninit::<sys::mpv_node>::zeroed();
    // SAFETY: valid handle, static property name, node is owned by us until
    // mpv_free_node_contents.
    let err = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            c"audio-device-list".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            node.as_mut_ptr() as *mut c_void,
        )
    };
    if err < 0 {
        return Err(sys::mpv_error_str(err).to_string());
    }
    let mut node = unsafe { node.assume_init() };
    let parsed = unsafe { parse_audio_device_list(&node) };
    unsafe { sys::mpv_free_node_contents(&mut node) };
    parsed
}

fn refresh_audio_devices(
    mpv: &Mpv,
    state: &mut EngineState,
    event_hub: &EventHub<PlaybackEvent>,
    force: bool,
) {
    let devices = match query_raw_audio_devices(mpv) {
        Ok(devices) => devices,
        Err(err) => {
            tracing::debug!(%err, "failed to query audio-device-list");
            Vec::new()
        }
    };
    let active = mpv
        .get_property::<String>("audio-device")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "auto".to_string());
    let changed = state
        .last_audio_devices
        .as_ref()
        .map(|(last_devices, last_active)| *last_devices != devices || *last_active != active)
        .unwrap_or(true);
    if force || changed {
        state.last_audio_devices = Some((devices.clone(), active.clone()));
        event_hub.publish(&PlaybackEvent::AudioDevicesUpdated { devices, active });
    }
}

/// Query `track-list` as a raw `mpv_node` (the safe libmpv2 API panics on
/// NODE property changes, and exposes no typed TrackList getter).
fn query_raw_tracks(mpv: &Mpv) -> Result<Vec<RawTrack>, String> {
    let mut node = std::mem::MaybeUninit::<sys::mpv_node>::zeroed();
    // SAFETY: valid handle, static property name, node is owned by us until
    // mpv_free_node_contents.
    let err = unsafe {
        sys::mpv_get_property(
            mpv.ctx.as_ptr(),
            c"track-list".as_ptr(),
            sys::mpv_format_MPV_FORMAT_NODE,
            node.as_mut_ptr() as *mut c_void,
        )
    };
    if err < 0 {
        return Err(sys::mpv_error_str(err).to_string());
    }
    let mut node = unsafe { node.assume_init() };
    let parsed = unsafe { parse_track_list(&node) };
    unsafe { sys::mpv_free_node_contents(&mut node) };
    parsed
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CurrentSelection {
    Id(i64),
    None,
    Unknown,
}

fn query_current_selection(mpv: &Mpv, property: &str) -> CurrentSelection {
    match mpv.get_property::<i64>(property) {
        Ok(id) => CurrentSelection::Id(id),
        Err(libmpv2::Error::Raw(code)) if code == sys::mpv_error_MPV_ERROR_PROPERTY_UNAVAILABLE => {
            CurrentSelection::None
        }
        Err(_) => CurrentSelection::Unknown,
    }
}

fn apply_selection(raw_selected: bool, selection: CurrentSelection, id: i64) -> bool {
    match selection {
        CurrentSelection::Id(current) => current == id,
        CurrentSelection::None => false,
        CurrentSelection::Unknown => raw_selected,
    }
}

fn query_track_snapshot(mpv: &Mpv) -> Result<TrackSnapshot, String> {
    let raw_tracks = query_raw_tracks(mpv)?;
    // The primary selection is derived from `current-tracks/*/id` so a
    // secondary subtitle never appears as the primary selected subtitle.
    let current_audio = query_current_selection(mpv, "current-tracks/audio/id");
    let current_sub = query_current_selection(mpv, "current-tracks/sub/id");
    let current_video = query_current_selection(mpv, "current-tracks/video/id");

    let mut snapshot = TrackSnapshot::default();
    for raw in raw_tracks {
        // Attached cover art is exposed by mpv as a video track flagged
        // `albumart`. Those files are audio-only for Lumina Player: the
        // dedicated album-art view (lofty) handles them and the video
        // pipeline must stay completely idle.
        if raw.kind == "video" && raw.albumart {
            continue;
        }
        let info = TrackInfo {
            id: raw.id,
            track_type: match raw.kind.as_str() {
                "video" => TrackType::Video,
                "audio" => TrackType::Audio,
                "sub" => TrackType::Subtitle,
                _ => continue,
            },
            title: raw.title.clone(),
            lang: raw.lang.clone(),
            codec: raw.codec.clone(),
            selected: raw.selected,
            external: raw.external,
            default: raw.default,
        };
        match info.track_type {
            TrackType::Video => {
                let mut info = info;
                info.selected = apply_selection(raw.selected, current_video, raw.id);
                if snapshot.video_width.is_none() {
                    snapshot.video_width = raw.demux_w;
                    snapshot.video_height = raw.demux_h;
                }
                snapshot.video.push(info);
            }
            TrackType::Audio => {
                let mut info = info;
                info.selected = apply_selection(raw.selected, current_audio, raw.id);
                snapshot.audio.push(info);
            }
            TrackType::Subtitle => {
                let mut info = info;
                info.selected = apply_selection(raw.selected, current_sub, raw.id);
                snapshot.subtitle.push(info);
            }
        }
    }
    Ok(snapshot)
}

fn refresh_tracks_from_snapshot(
    state: &mut EngineState,
    snapshot: &TrackSnapshot,
    event_hub: &EventHub<PlaybackEvent>,
) {
    let audio = snapshot.audio.clone();
    let subtitle = snapshot.subtitle.clone();
    let changed = state
        .last_tracks
        .as_ref()
        .map(|(last_audio, last_subtitle)| *last_audio != audio || *last_subtitle != subtitle)
        .unwrap_or(true);
    if changed {
        state.last_tracks = Some((audio.clone(), subtitle.clone()));
        event_hub.publish(&PlaybackEvent::TracksUpdated { audio, subtitle });
    }
}

fn refresh_tracks(mpv: &Mpv, state: &mut EngineState, event_hub: &EventHub<PlaybackEvent>) {
    match query_track_snapshot(mpv) {
        Ok(snapshot) => refresh_tracks_from_snapshot(state, &snapshot, event_hub),
        Err(err) => tracing::debug!(%err, "failed to query track-list"),
    }
}

// ---------------------------------------------------------------------------
// Diagnostics
// ---------------------------------------------------------------------------

fn build_stats(mpv: &Mpv, renderer_name: &str) -> MediaStats {
    let video_codec = mpv
        .get_property::<String>("video-codec")
        .unwrap_or_default();
    let video_width = mpv
        .get_property::<i64>("dwidth")
        .ok()
        .filter(|w| *w > 0)
        .map(|w| w as u32)
        .unwrap_or(0);
    let video_height = mpv
        .get_property::<i64>("dheight")
        .ok()
        .filter(|h| *h > 0)
        .map(|h| h as u32)
        .unwrap_or(0);
    let pixel_format = mpv
        .get_property::<String>("video-params/pixelformat")
        .unwrap_or_default();
    let hwdec_current = mpv
        .get_property::<String>("hwdec-current")
        .unwrap_or_default();
    let container_fps = mpv
        .get_property::<f64>("container-fps")
        .ok()
        .filter(|fps| fps.is_finite() && *fps > 0.0);
    let fps = mpv
        .get_property::<f64>("estimated-vf-fps")
        .ok()
        .filter(|fps| fps.is_finite() && *fps > 0.0)
        .or(container_fps)
        .unwrap_or(0.0);
    let dropped_frames = mpv
        .get_property::<i64>("frame-drop-count")
        .ok()
        .filter(|count| *count > 0)
        .map(|count| count as u64)
        .unwrap_or(0);
    let audio_codec = mpv
        .get_property::<String>("audio-codec-name")
        .unwrap_or_default();
    let audio_sample_rate = mpv
        .get_property::<i64>("audio-params/samplerate")
        .ok()
        .filter(|rate| *rate > 0)
        .map(|rate| rate as u32)
        .unwrap_or(0);
    let audio_channels = mpv
        .get_property::<i64>("audio-params/channel-count")
        .ok()
        .filter(|channels| *channels > 0)
        .map(|channels| channels as u32)
        .unwrap_or(0);
    let audio_bitrate = mpv
        .get_property::<i64>("audio-bitrate")
        .ok()
        .and_then(|rate| u64::try_from(rate).ok());
    let video_bitrate = mpv
        .get_property::<i64>("video-bitrate")
        .ok()
        .and_then(|rate| u64::try_from(rate).ok());
    let color_primaries = mpv
        .get_property::<String>("video-params/primaries")
        .unwrap_or_default();
    let color_transfer = mpv
        .get_property::<String>("video-params/gamma")
        .unwrap_or_default();
    let active_device = mpv
        .get_property::<String>("audio-device")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let current_ao = mpv
        .get_property::<String>("current-ao")
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty());
    let audio_device = match (active_device, current_ao) {
        (Some(dev), Some(ao)) if dev == "auto" => format!("auto ({ao})"),
        (Some(dev), _) => dev,
        (None, Some(ao)) => ao,
        (None, None) => String::new(),
    };
    let cache_duration_secs = mpv
        .get_property::<f64>("demuxer-cache-duration")
        .ok()
        .filter(|secs| secs.is_finite() && *secs >= 0.0);
    MediaStats {
        video_codec,
        video_width,
        video_height,
        pixel_format,
        hwdec_current,
        fps,
        container_fps,
        dropped_frames,
        audio_codec,
        audio_sample_rate,
        audio_channels,
        audio_bitrate,
        video_bitrate,
        renderer: renderer_name.to_string(),
        color_primaries,
        color_transfer,
        audio_device,
        cache_duration_secs,
    }
}

fn publish_stats(
    mpv: &Mpv,
    state: &mut EngineState,
    event_hub: &EventHub<PlaybackEvent>,
    renderer_name: &str,
) {
    let stats = build_stats(mpv, renderer_name);
    if state.last_stats.as_ref() != Some(&stats) {
        state.last_stats = Some(stats.clone());
        event_hub.publish(&PlaybackEvent::StatsUpdated(stats));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use lumina_core::SubtitleConfig;

    #[test]
    fn subtitle_font_detection_returns_installed_font() {
        let font = detect_subtitle_font("Noto Sans CJK SC");
        assert!(!font.is_empty());
        // A bogus font must not be returned verbatim when fontconfig is present.
        let fallback = detect_subtitle_font("Definitely Not A Real Font 12345");
        assert!(!fallback.is_empty());
        assert_ne!(fallback, "Definitely Not A Real Font 12345");
    }

    #[test]
    fn engine_config_from_config_copies_preferences() {
        let config = Config {
            hwdec: HwDecMode::VaApi,
            volume: 80.0,
            speed: 1.5,
            subtitles: SubtitleConfig {
                font: "Maple Mono NF CN".into(),
                ..SubtitleConfig::default()
            },
            ..Config::default()
        };
        let engine = EngineConfig::from_config(&config);
        assert_eq!(engine.hwdec, HwDecMode::VaApi);
        assert_eq!(engine.volume, 80.0);
        assert_eq!(engine.speed, 1.5);
        assert_eq!(engine.subtitles.font, "Maple Mono NF CN");
        assert_eq!(engine.network, config.network);
        assert_eq!(engine.initial_viewport, (1280, 720));
    }

    #[test]
    fn renderer_kind_labels() {
        assert!(RendererKind::EglPbo.is_gpu());
        assert!(!RendererKind::Software.is_gpu());
        assert!(RendererKind::EglPbo.label().contains("EGL"));
        assert!(RendererKind::Software.label().contains("Software"));
    }

    #[test]
    fn audio_eq_filter_builds_labeled_lavfi_only_when_active() {
        let mut eq = AudioEqualizer {
            enabled: false,
            preset: lumina_core::AudioEqPreset::BassBoost,
            bands: [6.0, 4.0, 0.0, -1.0, -2.0],
        };
        assert_eq!(build_audio_eq_filter(&eq), None);
        eq.enabled = true;
        let filter = build_audio_eq_filter(&eq).expect("active filter");
        assert!(filter.starts_with("@lumina_eq:lavfi=["));
        assert!(filter.contains("equalizer=f=60:t=q:w=1.4:g=6"));
        assert!(filter.contains("equalizer=f=230:t=q:w=1.4:g=4"));
        assert!(filter.contains("equalizer=f=3600:t=q:w=1.4:g=-1"));
        assert!(!filter.contains("f=910"));
        assert!(filter.ends_with(']'));

        let flat = AudioEqualizer {
            enabled: true,
            preset: lumina_core::AudioEqPreset::Flat,
            bands: [0.0; 5],
        };
        assert_eq!(build_audio_eq_filter(&flat), None);
    }

    #[test]
    fn audio_norm_filter_builds_independent_labeled_lavfi() {
        assert_eq!(build_audio_norm_filter(AudioNormalization::Off), None);
        assert_eq!(
            build_audio_norm_filter(AudioNormalization::Dynamic),
            Some("@lumina_norm:lavfi=[dynaudnorm=f=150:g=15]".to_string())
        );
        assert_eq!(
            build_audio_norm_filter(AudioNormalization::EbuR128),
            Some("@lumina_norm:lavfi=[loudnorm=I=-16:TP=-1.5:LRA=11]".to_string())
        );
    }

    #[test]
    fn bgra_frame_encodes_to_png_and_jpeg() {
        // 2x1 stride-padded BGRA frame: red, then blue (with padding bytes).
        let frame = VideoFrame::new(
            2,
            1,
            12,
            vec![0, 0, 255, 255, 255, 0, 0, 128, 9, 9, 9, 9],
            crate::frame::PixelFormat::Bgra8,
        );
        let dir = tempfile::tempdir().unwrap();
        let png_path = dir.path().join("nested").join("frame.png");
        encode_bgra_frame(&frame, &png_path).expect("png encode");
        let decoded = image::open(&png_path).expect("decode png").to_rgba8();
        assert_eq!(decoded.dimensions(), (2, 1));
        assert_eq!(decoded.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(decoded.get_pixel(1, 0).0, [0, 0, 255, 128]);

        let jpeg_path = dir.path().join("frame.jpg");
        encode_bgra_frame(&frame, &jpeg_path).expect("jpeg encode");
        let bytes = std::fs::read(&jpeg_path).unwrap();
        assert!(bytes.starts_with(&[0xFF, 0xD8]));
        assert!(bytes.len() > 16);

        let bad = VideoFrame::new(2, 2, 8, vec![0; 4], crate::frame::PixelFormat::Bgra8);
        assert!(encode_bgra_frame(&bad, &png_path).is_err());
    }

    #[test]
    fn mpv_source_paths() {
        assert_eq!(
            source_to_mpv_path(&MediaSource::LocalPath("/tmp/a b.mp4".into())).unwrap(),
            "/tmp/a b.mp4"
        );
        assert_eq!(
            source_to_mpv_path(&MediaSource::Uri("https://example.com/a.m3u8".into())).unwrap(),
            "https://example.com/a.m3u8"
        );
        assert!(
            source_to_mpv_path(&MediaSource::FileDescriptor {
                fd: 999_999,
                display_name: "x".into()
            })
            .is_err()
        );
    }
}
