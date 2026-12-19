//! Android Media3/ExoPlayer playback backend adapter.
//!
//! The backend is a pure-Rust contract layer: commands are translated into a
//! queue of [`ExoPlayerOp`] values that the Kotlin app shell polls and executes
//! against its `ExoPlayer` instance; host callbacks are reported back through
//! [`ExoPlayerBackend::handle_host_event`]. No JNI, libmpv, GPUI or Android SDK
//! link dependency is required on the host.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard};

use crossbeam_channel::{Receiver, Sender, unbounded};
use lumina_core::{
    CoreError, EofReason, HwDecMode, MediaMetadata, MediaSource, PlaybackBackend,
    PlaybackCapabilities, PlaybackCommand, PlaybackEvent, PlaybackStatus, SubtitleConfig,
    clamp_speed,
};

use crate::exoplayer::{
    EXOPLAYER_VOLUME_MAX_PERCENT, ExoPlayerCapabilities, ExoPlayerEvent, ExoPlayerEventKind,
    ExoPlayerOp, ExoPlayerOpKind, ExoPlayerState, SubtitleStyleOp, ViewportSize,
};

#[derive(Debug, Clone, Copy)]
struct PendingOp {
    label: &'static str,
    is_load: bool,
}

struct Inner {
    next_seq: u64,
    generation: u64,
    current_source: Option<MediaSource>,
    loaded: bool,
    eof: bool,
    paused: bool,
    position_secs: f64,
    duration_secs: f64,
    pending_start_position: Option<f64>,
    viewport: ViewportSize,
    warned_kinds: HashSet<&'static str>,
    pending_ops: HashMap<u64, PendingOp>,
    ops: VecDeque<ExoPlayerOp>,
    closed: bool,
}

impl Inner {
    fn new() -> Self {
        Self {
            next_seq: 0,
            generation: 0,
            current_source: None,
            loaded: false,
            eof: false,
            paused: false,
            position_secs: 0.0,
            duration_secs: 0.0,
            pending_start_position: None,
            viewport: ViewportSize::default(),
            warned_kinds: HashSet::new(),
            pending_ops: HashMap::new(),
            ops: VecDeque::new(),
            closed: false,
        }
    }

    fn enqueue(&mut self, op: ExoPlayerOpKind) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        let pending = pending_op_info(&op);
        self.pending_ops.insert(seq, pending);
        let generation = self.generation;
        self.ops.push_back(ExoPlayerOp {
            seq,
            generation,
            op,
        });
        seq
    }

    fn reset_media_state(&mut self) {
        self.current_source = None;
        self.loaded = false;
        self.eof = false;
        self.paused = false;
        self.position_secs = 0.0;
        self.duration_secs = 0.0;
        self.pending_start_position = None;
        self.pending_ops.clear();
    }

    fn clamp_seek(&self, secs: f64) -> f64 {
        let mut target = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
        if self.duration_secs.is_finite() && self.duration_secs > 0.0 {
            target = target.min(self.duration_secs);
        }
        target
    }
}

fn pending_op_info(op: &ExoPlayerOpKind) -> PendingOp {
    match op {
        ExoPlayerOpKind::Load { .. } => PendingOp {
            label: "load",
            is_load: true,
        },
        ExoPlayerOpKind::Play => PendingOp {
            label: "play",
            is_load: false,
        },
        ExoPlayerOpKind::Pause => PendingOp {
            label: "pause",
            is_load: false,
        },
        ExoPlayerOpKind::Stop => PendingOp {
            label: "stop",
            is_load: false,
        },
        ExoPlayerOpKind::Release => PendingOp {
            label: "release",
            is_load: false,
        },
        ExoPlayerOpKind::Seek { .. } => PendingOp {
            label: "seek",
            is_load: false,
        },
        ExoPlayerOpKind::SetVolume { .. } => PendingOp {
            label: "set_volume",
            is_load: false,
        },
        ExoPlayerOpKind::SetMute { .. } => PendingOp {
            label: "set_mute",
            is_load: false,
        },
        ExoPlayerOpKind::SetSpeed { .. } => PendingOp {
            label: "set_speed",
            is_load: false,
        },
        ExoPlayerOpKind::SetAudioTrack { .. } => PendingOp {
            label: "set_audio_track",
            is_load: false,
        },
        ExoPlayerOpKind::SetSubtitleTrack { .. } => PendingOp {
            label: "set_subtitle_track",
            is_load: false,
        },
        ExoPlayerOpKind::AddExternalSubtitle { .. } => PendingOp {
            label: "add_external_subtitle",
            is_load: false,
        },
        ExoPlayerOpKind::UpdateSubtitleStyle { .. } => PendingOp {
            label: "update_subtitle_style",
            is_load: false,
        },
    }
}

fn subtitle_style_op(config: &SubtitleConfig) -> SubtitleStyleOp {
    let mut validated = config.clone();
    validated.validate();
    SubtitleStyleOp {
        scale: validated.scale,
        pos: validated.pos,
        color: validated.color,
        border_size: validated.border_size,
        border_color: validated.border_color,
        bg_opacity: validated.bg_opacity,
        bold: validated.bold,
    }
}

/// Pure-Rust ExoPlayer playback backend.
///
/// `ExoPlayerBackend` is `Send + Sync`: all mutable state is guarded by mutexes
/// and the Kotlin Media3 host interacts only through the op queue and
/// host-event translation methods.
pub struct ExoPlayerBackend {
    inner: Mutex<Inner>,
    subscribers: Mutex<Vec<Sender<PlaybackEvent>>>,
}

impl ExoPlayerBackend {
    /// Create an empty backend ready for a `Load` command.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::new()),
            subscribers: Mutex::new(Vec::new()),
        }
    }

    /// Static platform contract capabilities for the Android P1 shell.
    ///
    /// This is the local JSON shape consumed by Kotlin; the shared core
    /// projection used by [`PlaybackBackend::capabilities`] lives in
    /// [`ExoPlayerCapabilities::shared_playback_capabilities`].
    pub fn capabilities() -> ExoPlayerCapabilities {
        ExoPlayerCapabilities::android_v1()
    }

    fn lock_inner(&self) -> MutexGuard<'_, Inner> {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn publish(&self, event: PlaybackEvent) {
        let mut subscribers = self
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.retain(|tx| tx.send(event.clone()).is_ok());
    }

    fn warn_once(&self, inner: &mut Inner, key: &'static str, message: String) {
        if inner.warned_kinds.insert(key) {
            tracing::debug!(key, %message, "Android ExoPlayer degraded command");
            self.publish(PlaybackEvent::Warning(message));
        }
    }

    fn degraded(&self, inner: &mut Inner, key: &'static str, label: &str) -> Result<(), CoreError> {
        self.warn_once(
            inner,
            key,
            format!("android: {label} is not supported on Android ExoPlayer; ignored"),
        );
        Ok(())
    }

    fn ensure_open(inner: &Inner) -> Result<(), CoreError> {
        if inner.closed {
            Err(CoreError::Backend(
                "android: ExoPlayer backend has been shut down".to_string(),
            ))
        } else {
            Ok(())
        }
    }

    /// Translate and enqueue one core playback command without blocking.
    pub fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        let mut inner = self.lock_inner();
        Self::ensure_open(&inner)?;
        match cmd {
            PlaybackCommand::Load {
                source,
                start_position_secs,
            } => {
                inner.generation = inner.generation.wrapping_add(1);
                inner.reset_media_state();
                let start = start_position_secs.and_then(|value| {
                    if value.is_finite() {
                        Some(value.max(0.0))
                    } else {
                        None
                    }
                });
                inner.current_source = Some(source.clone());
                inner.pending_start_position = start;
                // Markers must be published before the load op can be observed
                // by the host so PlaybackController clears its pending marker
                // before MediaLoaded arrives.
                self.publish(PlaybackEvent::LoadStarted {
                    source: source.clone(),
                });
                inner.enqueue(ExoPlayerOpKind::Load {
                    source,
                    start_position_secs: start,
                });
                Ok(())
            }
            PlaybackCommand::Play => {
                inner.paused = false;
                inner.enqueue(ExoPlayerOpKind::Play);
                Ok(())
            }
            PlaybackCommand::Pause => {
                inner.paused = true;
                inner.enqueue(ExoPlayerOpKind::Pause);
                Ok(())
            }
            PlaybackCommand::TogglePause => {
                let op = if inner.paused {
                    inner.paused = false;
                    ExoPlayerOpKind::Play
                } else {
                    inner.paused = true;
                    ExoPlayerOpKind::Pause
                };
                inner.enqueue(op);
                Ok(())
            }
            PlaybackCommand::Stop => {
                inner.generation = inner.generation.wrapping_add(1);
                inner.reset_media_state();
                self.publish(PlaybackEvent::StopApplied);
                inner.enqueue(ExoPlayerOpKind::Stop);
                Ok(())
            }
            PlaybackCommand::SeekAbsolute(seconds) => {
                let target = inner.clamp_seek(seconds);
                inner.position_secs = target;
                inner.enqueue(ExoPlayerOpKind::Seek {
                    position_secs: target,
                });
                Ok(())
            }
            PlaybackCommand::SeekRelative(delta_secs) => {
                let delta = if delta_secs.is_finite() {
                    delta_secs
                } else {
                    0.0
                };
                let target = inner.clamp_seek(inner.position_secs + delta);
                inner.position_secs = target;
                inner.enqueue(ExoPlayerOpKind::Seek {
                    position_secs: target,
                });
                Ok(())
            }
            PlaybackCommand::SetVolume(volume) => {
                let max_volume = f64::from(EXOPLAYER_VOLUME_MAX_PERCENT);
                let clamped = if !volume.is_finite() {
                    max_volume
                } else if volume > max_volume {
                    self.warn_once(
                        &mut inner,
                        "set_volume_clamp",
                        format!(
                            "android: volume above {EXOPLAYER_VOLUME_MAX_PERCENT}% is clamped to {EXOPLAYER_VOLUME_MAX_PERCENT}% on Android ExoPlayer"
                        ),
                    );
                    max_volume
                } else {
                    volume.max(0.0)
                };
                inner.enqueue(ExoPlayerOpKind::SetVolume {
                    volume_percent: clamped,
                });
                Ok(())
            }
            PlaybackCommand::SetMute(muted) => {
                inner.enqueue(ExoPlayerOpKind::SetMute { muted });
                Ok(())
            }
            PlaybackCommand::SetSpeed(speed) => {
                let speed = clamp_speed(speed);
                inner.enqueue(ExoPlayerOpKind::SetSpeed { speed });
                Ok(())
            }
            PlaybackCommand::ResizeViewport { width, height } => {
                inner.viewport = ViewportSize { width, height };
                Ok(())
            }
            PlaybackCommand::SetHwDecMode(mode) => match mode {
                HwDecMode::AutoSafe => Ok(()),
                other => {
                    self.warn_once(
                        &mut inner,
                        "set_hw_dec_mode",
                        format!(
                            "android: hardware decoding mode '{}' is not supported on Android ExoPlayer; ExoPlayer chooses decoding automatically",
                            other.as_str()
                        ),
                    );
                    Ok(())
                }
            },
            PlaybackCommand::TakeScreenshot { .. } => {
                self.publish(PlaybackEvent::ScreenshotFailed(
                    "android: not supported on Android ExoPlayer yet".to_string(),
                ));
                Ok(())
            }
            PlaybackCommand::SetAbLoop { .. } => {
                self.degraded(&mut inner, "set_ab_loop", "A-B loop")
            }
            PlaybackCommand::SetAudioTrack(track_id) => {
                inner.enqueue(ExoPlayerOpKind::SetAudioTrack { track_id });
                Ok(())
            }
            PlaybackCommand::SetSubtitleTrack(track_id) => {
                inner.enqueue(ExoPlayerOpKind::SetSubtitleTrack { track_id });
                Ok(())
            }
            PlaybackCommand::AddExternalSubtitle(path) => {
                let path = path.to_string_lossy().into_owned();
                if path.trim().is_empty() {
                    return Err(CoreError::Backend(
                        "android: external subtitle path must not be empty".to_string(),
                    ));
                }
                inner.enqueue(ExoPlayerOpKind::AddExternalSubtitle { path });
                Ok(())
            }
            PlaybackCommand::UpdateSubtitleStyle(config) => {
                let style = subtitle_style_op(&config);
                inner.enqueue(ExoPlayerOpKind::UpdateSubtitleStyle { style });
                Ok(())
            }
            PlaybackCommand::SeekChapter(_) => Err(CoreError::Backend(
                "android: unsupported on Android ExoPlayer: chapter seek".to_string(),
            )),

            // Cosmetic / configuration commands are accepted as no-ops with a
            // single warning per command kind. Core config/state stays intact.
            PlaybackCommand::SetSecondarySubtitleTrack(_) => self.degraded(
                &mut inner,
                "set_secondary_subtitle_track",
                "secondary subtitle track",
            ),
            PlaybackCommand::SetSubtitleDelay(_) => {
                self.degraded(&mut inner, "set_subtitle_delay", "subtitle delay")
            }
            PlaybackCommand::SetSubtitleVisibility(_) => {
                self.degraded(&mut inner, "set_subtitle_visibility", "subtitle visibility")
            }
            PlaybackCommand::SeekSubtitle(_) => {
                self.degraded(&mut inner, "seek_subtitle", "subtitle cue seek")
            }
            PlaybackCommand::SetSubtitleCodepage(_) => {
                self.degraded(&mut inner, "set_subtitle_codepage", "subtitle codepage")
            }
            PlaybackCommand::SetAudioDelay(_) => {
                self.degraded(&mut inner, "set_audio_delay", "audio delay")
            }
            PlaybackCommand::SetAudioEqualizer(_) => {
                self.degraded(&mut inner, "set_audio_equalizer", "audio equalizer")
            }
            PlaybackCommand::SetAudioDevice(_) => {
                self.degraded(&mut inner, "set_audio_device", "audio device selection")
            }
            PlaybackCommand::RefreshAudioDevices => {
                self.degraded(&mut inner, "refresh_audio_devices", "audio device refresh")
            }
            PlaybackCommand::SetAudioNormalization(_) => {
                self.degraded(&mut inner, "set_audio_normalization", "audio normalization")
            }
            PlaybackCommand::SetReplayGain { .. } => {
                self.degraded(&mut inner, "set_replay_gain", "ReplayGain")
            }
            PlaybackCommand::SetGaplessAudio(_) => {
                self.degraded(&mut inner, "set_gapless_audio", "gapless audio")
            }
            PlaybackCommand::SetAudioChannelMix(_) => {
                self.degraded(&mut inner, "set_audio_channel_mix", "audio channel mix")
            }
            PlaybackCommand::SetCrossfadeGain(_) => {
                self.degraded(&mut inner, "set_crossfade_gain", "audio crossfade")
            }
            PlaybackCommand::SetVisualizerEnabled(_) => {
                self.degraded(&mut inner, "set_visualizer_enabled", "audio visualizer")
            }
            PlaybackCommand::UpdateNetworkConfig(_) => {
                self.degraded(&mut inner, "update_network_config", "network configuration")
            }
            PlaybackCommand::SetDeband(_) => self.degraded(&mut inner, "set_deband", "debanding"),
            PlaybackCommand::SetInterpolation(_) => {
                self.degraded(&mut inner, "set_interpolation", "motion interpolation")
            }
            PlaybackCommand::SetGlslShaders(_) => {
                self.degraded(&mut inner, "set_glsl_shaders", "GLSL shaders")
            }
            PlaybackCommand::FrameStepForward => {
                self.degraded(&mut inner, "frame_step_forward", "frame step forward")
            }
            PlaybackCommand::FrameStepBackward => {
                self.degraded(&mut inner, "frame_step_backward", "frame step backward")
            }
            PlaybackCommand::SetVideoTransform(_) => {
                self.degraded(&mut inner, "set_video_transform", "video transform")
            }
            PlaybackCommand::SetVideoAdjustments(_) => {
                self.degraded(&mut inner, "set_video_adjustments", "video adjustments")
            }
            PlaybackCommand::SetDeinterlace(_) => {
                self.degraded(&mut inner, "set_deinterlace", "deinterlacing")
            }
            PlaybackCommand::SetToneMapping(_) => {
                self.degraded(&mut inner, "set_tone_mapping", "HDR tone mapping")
            }
            PlaybackCommand::SetVideoCrop(_) => {
                self.degraded(&mut inner, "set_video_crop", "video crop")
            }
            PlaybackCommand::SetPreferredLanguages { .. } => {
                self.degraded(&mut inner, "set_preferred_languages", "preferred languages")
            }
        }
    }

    /// Subscribe to backend-originated [`PlaybackEvent`]s.
    pub fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        let (tx, rx) = unbounded();
        let mut subscribers = self
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.push(tx);
        rx
    }

    /// Queue a `release` op, invalidate the current generation and close the
    /// backend event stream. Idempotent.
    pub fn shutdown(&self) {
        let mut inner = self.lock_inner();
        if inner.closed {
            return;
        }
        inner.generation = inner.generation.wrapping_add(1);
        inner.closed = true;
        inner.reset_media_state();
        inner.enqueue(ExoPlayerOpKind::Release);
        drop(inner);
        let mut subscribers = self
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.clear();
    }

    /// Drain all queued commands for the Kotlin Media3 host in FIFO order.
    pub fn drain_ops(&self) -> Vec<ExoPlayerOp> {
        let mut inner = self.lock_inner();
        inner.ops.drain(..).collect()
    }

    /// Pop the next queued command for the Kotlin Media3 host.
    pub fn next_op(&self) -> Option<ExoPlayerOp> {
        self.lock_inner().ops.pop_front()
    }

    /// Current logical viewport updated by `ResizeViewport`.
    pub fn viewport(&self) -> ViewportSize {
        self.lock_inner().viewport
    }

    /// Convenience tuple form of [`Self::viewport`].
    pub fn viewport_size(&self) -> (u32, u32) {
        let viewport = self.viewport();
        (viewport.width, viewport.height)
    }

    /// Current event generation; `Load` and `Stop` advance it.
    pub fn current_generation(&self) -> u64 {
        self.lock_inner().generation
    }

    /// Validate the event generation and translate a host `ExoPlayerEvent`
    /// into core [`PlaybackEvent`]s.
    ///
    /// Stale or pre-load events return an empty vector without mutating state.
    /// The returned events are not published to the subscription channel;
    /// callers feed them to [`lumina_core::PlaybackController`] in order.
    pub fn handle_host_event(&self, event: ExoPlayerEvent) -> Vec<PlaybackEvent> {
        let mut inner = self.lock_inner();
        if inner.closed {
            return Vec::new();
        }
        if event.generation == 0
            || event.generation != inner.generation
            || inner.current_source.is_none()
        {
            return Vec::new();
        }
        let seq = event.seq;
        match event.event {
            ExoPlayerEventKind::Prepared {
                duration_secs,
                width,
                height,
                has_video,
                has_audio,
                title,
            } => {
                let duration = if duration_secs.is_finite() {
                    duration_secs.max(0.0)
                } else {
                    0.0
                };
                inner.duration_secs = duration;
                inner.loaded = true;
                inner.eof = false;
                let display_name = inner
                    .current_source
                    .as_ref()
                    .map(MediaSource::display_name)
                    .unwrap_or_default();
                let title = match title {
                    Some(title) if !title.trim().is_empty() => title,
                    _ => display_name,
                };
                let events = vec![PlaybackEvent::MediaLoaded(MediaMetadata {
                    title,
                    artist: None,
                    album: None,
                    duration_secs: duration,
                    has_video,
                    has_audio,
                    width,
                    height,
                    video_codec: None,
                    audio_codec: None,
                })];
                if let Some(start) = inner.pending_start_position.take() {
                    let target = inner.clamp_seek(start);
                    inner.position_secs = target;
                    inner.enqueue(ExoPlayerOpKind::Seek {
                        position_secs: target,
                    });
                }
                events
            }
            ExoPlayerEventKind::State { state } => {
                if inner.eof {
                    return Vec::new();
                }
                match state {
                    ExoPlayerState::Idle => {
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Idle)]
                    }
                    ExoPlayerState::Initialized => {
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
                    }
                    ExoPlayerState::Prepared => {
                        if inner.loaded {
                            Vec::new()
                        } else {
                            vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
                        }
                    }
                    ExoPlayerState::Playing => {
                        inner.paused = false;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Playing)]
                    }
                    ExoPlayerState::Paused => {
                        inner.paused = true;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Paused)]
                    }
                    ExoPlayerState::Stopped => {
                        inner.paused = false;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Stopped)]
                    }
                }
            }
            ExoPlayerEventKind::Position {
                position_secs,
                duration_secs,
            } => {
                let position = if position_secs.is_finite() {
                    position_secs.max(0.0)
                } else {
                    0.0
                };
                let reported_duration = if duration_secs.is_finite() && duration_secs >= 0.0 {
                    duration_secs
                } else {
                    0.0
                };
                let duration = if reported_duration > 0.0 || inner.duration_secs == 0.0 {
                    reported_duration
                } else {
                    inner.duration_secs
                };
                inner.position_secs = position;
                if duration > 0.0 {
                    inner.duration_secs = duration;
                }
                vec![PlaybackEvent::PositionChanged { position, duration }]
            }
            ExoPlayerEventKind::Buffering { buffering, percent } => {
                vec![PlaybackEvent::BufferingChanged { buffering, percent }]
            }
            ExoPlayerEventKind::Completed => {
                inner.eof = true;
                inner.paused = false;
                vec![PlaybackEvent::EndOfFile {
                    reason: EofReason::Eof,
                }]
            }
            ExoPlayerEventKind::Error { message, code: _ } => {
                inner.paused = false;
                let message = ensure_android_prefix(&message, "ExoPlayer error");
                vec![
                    PlaybackEvent::Error(message),
                    PlaybackEvent::StateChanged(PlaybackStatus::Stopped),
                ]
            }
            ExoPlayerEventKind::Warning { message } => {
                vec![PlaybackEvent::Warning(ensure_android_prefix(
                    &message,
                    "ExoPlayer warning",
                ))]
            }
            ExoPlayerEventKind::Tracks { audio, subtitle } => {
                vec![PlaybackEvent::TracksUpdated { audio, subtitle }]
            }
            ExoPlayerEventKind::CommandResult { ok, error } => {
                let Some(seq) = seq else {
                    if ok {
                        return Vec::new();
                    }
                    let message = error
                        .filter(|value| !value.trim().is_empty())
                        .map(|value| ensure_android_prefix(&value, "ExoPlayer command failed"))
                        .unwrap_or_else(|| "android: ExoPlayer command failed".to_string());
                    return if inner.loaded {
                        vec![PlaybackEvent::Warning(message)]
                    } else {
                        vec![PlaybackEvent::Error(message)]
                    };
                };
                let pending = inner.pending_ops.remove(&seq);
                if ok {
                    return Vec::new();
                }
                let label = pending.map(|info| info.label).unwrap_or("command");
                let is_load = pending.is_some_and(|info| info.is_load);
                if is_load {
                    inner.pending_start_position = None;
                }
                let message = error
                    .filter(|value| !value.trim().is_empty())
                    .map(|value| ensure_android_prefix(&value, "ExoPlayer command failed"))
                    .unwrap_or_else(|| format!("android: ExoPlayer {label} command failed"));
                if is_load {
                    vec![PlaybackEvent::Error(message)]
                } else {
                    vec![PlaybackEvent::Warning(message)]
                }
            }
        }
    }
}

impl Default for ExoPlayerBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackBackend for ExoPlayerBackend {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        ExoPlayerBackend::send_command(self, cmd)
    }

    fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        ExoPlayerBackend::subscribe_events(self)
    }

    fn shutdown(&self) {
        ExoPlayerBackend::shutdown(self);
    }

    fn sequences_events(&self) -> bool {
        true
    }

    fn hwdec_capabilities(&self) -> lumina_core::HwDecCapabilities {
        PlaybackBackend::capabilities(self).hwdec
    }

    fn capabilities(&self) -> PlaybackCapabilities {
        ExoPlayerBackend::capabilities().shared_playback_capabilities()
    }
}

fn ensure_android_prefix(message: &str, fallback: &str) -> String {
    let trimmed = message.trim();
    if trimmed.starts_with("android:") {
        trimmed.to_string()
    } else if trimmed.is_empty() {
        format!("android: {fallback}")
    } else {
        format!("android: {trimmed}")
    }
}
