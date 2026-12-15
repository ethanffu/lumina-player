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
    Config, CoreError, EofReason, HwDecMode, MediaMetadata, MediaSource, MediaStats,
    PlaybackBackend, PlaybackCommand, PlaybackEvent, PlaybackStatus, SubtitleConfig, TrackInfo,
    TrackType, clamp_speed, clamp_volume,
};
use parking_lot::Mutex;

use crate::frame::FrameExchange;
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
    let subtitle_font = detect_subtitle_font(&config.subtitles.font);
    let scale = if config.subtitles.font_size > 0.0 {
        (config.subtitles.secondary_font_size / config.subtitles.font_size).clamp(0.1, 10.0)
    } else {
        1.0
    };
    let options: Vec<(&str, String)> = vec![
        ("config", "no".to_string()),
        ("vo", "libmpv".to_string()),
        ("hwdec", config.hwdec.as_mpv_value().to_string()),
        // Network stream buffering: let mpv size the cache adaptively and cap
        // demuxer memory at a reasonable default.
        ("cache", "auto".to_string()),
        ("demuxer-max-bytes", "64MiB".to_string()),
        // Pitch-preserving speed changes (scaletempo2 is mpv's default filter
        // when audio-pitch-correction is enabled).
        ("audio-pitch-correction", "yes".to_string()),
        // Automatic external subtitle discovery and CJK codepage detection.
        (
            "sub-auto",
            if config.subtitles.auto_load {
                "fuzzy".to_string()
            } else {
                "no".to_string()
            },
        ),
        ("sub-codepage", config.subtitles.codepage.clone()),
        ("sub-font", subtitle_font),
        (
            "sub-font-size",
            format!("{:.1}", config.subtitles.font_size),
        ),
        ("secondary-sub-scale", format!("{scale:.3}")),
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
    for (name, value) in options {
        if let Err(err) = init.set_option(name, value) {
            tracing::warn!(%err, option = name, "failed to set libmpv option");
        }
    }
    Ok(())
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
                    handle_command(&mpv, &mut renderer, &mut state, command, &event_hub);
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
                        handle_command(&mpv, &mut renderer, &mut state, command, &event_hub);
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

fn handle_command(
    mpv: &Mpv,
    renderer: &mut Renderer<'_>,
    state: &mut EngineState,
    command: PlaybackCommand,
    event_hub: &EventHub<PlaybackEvent>,
) {
    tracing::debug!(?command, "handling playback command");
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

            let _ = mpv.set_property("pause", false);
            let _ = mpv.set_property("sub-delay", 0.0);
            let _ = mpv.set_property("secondary-sid", "no");
            let _ = mpv.set_property("sid", "auto");
            let _ = mpv.set_property("aid", "auto");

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
        PlaybackCommand::UpdateSubtitleStyle {
            font,
            font_size,
            secondary_font_size,
            codepage,
            auto_load,
        } => {
            let default_font_size = SubtitleConfig::default().font_size;
            let default_secondary = SubtitleConfig::default().secondary_font_size;
            let font_size = if font_size.is_finite() && font_size > 0.0 {
                font_size
            } else {
                default_font_size
            };
            let secondary = if secondary_font_size.is_finite() && secondary_font_size > 0.0 {
                secondary_font_size
            } else {
                default_secondary
            };
            let scale = (secondary / font_size).clamp(0.1, 10.0);
            let font = detect_subtitle_font(&font);
            report_command_result("sub-font", mpv.set_property("sub-font", font), event_hub);
            report_command_result(
                "sub-font-size",
                mpv.set_property("sub-font-size", font_size as f64),
                event_hub,
            );
            report_command_result(
                "secondary-sub-scale",
                mpv.set_property("secondary-sub-scale", scale as f64),
                event_hub,
            );
            report_command_result(
                "sub-codepage",
                mpv.set_property("sub-codepage", codepage),
                event_hub,
            );
            let auto_value = if auto_load { "fuzzy" } else { "no" };
            report_command_result(
                "sub-auto",
                mpv.set_property("sub-auto", auto_value),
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
