//! iOS/iPadOS AVFoundation playback backend adapter.
//!
//! The backend is a pure-Rust contract layer: commands are translated into a
//! queue of [`IosOp`] values that the Swift shell polls and executes; host
//! callbacks are reported back through [`IosBackend::handle_host_event`]. No
//! Swift, AVFoundation, libmpv, GPUI or Apple link dependency is required on
//! the host.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::{Mutex, MutexGuard};

use crossbeam_channel::{Receiver, Sender, unbounded};
use lumina_core::{
    CoreError, EofReason, HwDecCapabilities, HwDecMode, MediaMetadata, MediaSource,
    PlaybackBackend, PlaybackCapabilities, PlaybackCommand, PlaybackEvent, PlaybackStatus,
    clamp_speed,
};

use crate::avplayer::{
    IOS_VOLUME_MAX_PERCENT, IosCapabilities, IosEvent, IosEventKind, IosOp, IosOpKind, IosState,
    ViewportSize,
};
use crate::subtitle::{
    SubtitleDiscoveryResultDto, SubtitleLoadSummary, SubtitleOverlayError, SubtitleOverlayState,
    SubtitleProjection, SubtitleStyleDto,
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
    ops: VecDeque<IosOp>,
    subtitle: SubtitleOverlayState,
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
            subtitle: SubtitleOverlayState::new(),
            closed: false,
        }
    }

    fn enqueue(&mut self, op: IosOpKind) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        let pending = pending_op_info(&op);
        self.pending_ops.insert(seq, pending);
        let generation = self.generation;
        self.ops.push_back(IosOp {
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
        self.subtitle.reset_for_media_change();
    }

    fn clamp_seek(&self, secs: f64) -> f64 {
        let mut target = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
        if self.duration_secs.is_finite() && self.duration_secs > 0.0 {
            target = target.min(self.duration_secs);
        }
        target
    }
}

fn pending_op_info(op: &IosOpKind) -> PendingOp {
    match op {
        IosOpKind::Load { .. } => PendingOp {
            label: "load",
            is_load: true,
        },
        IosOpKind::Play => PendingOp {
            label: "play",
            is_load: false,
        },
        IosOpKind::Pause => PendingOp {
            label: "pause",
            is_load: false,
        },
        IosOpKind::Stop => PendingOp {
            label: "stop",
            is_load: false,
        },
        IosOpKind::Release => PendingOp {
            label: "release",
            is_load: false,
        },
        IosOpKind::Seek { .. } => PendingOp {
            label: "seek",
            is_load: false,
        },
        IosOpKind::SetVolume { .. } => PendingOp {
            label: "set_volume",
            is_load: false,
        },
        IosOpKind::SetMute { .. } => PendingOp {
            label: "set_mute",
            is_load: false,
        },
        IosOpKind::SetSpeed { .. } => PendingOp {
            label: "set_speed",
            is_load: false,
        },
        IosOpKind::SetAudioTrack { .. } => PendingOp {
            label: "set_audio_track",
            is_load: false,
        },
        IosOpKind::SetSubtitleTrack { .. } => PendingOp {
            label: "set_subtitle_track",
            is_load: false,
        },
        IosOpKind::SetViewport { .. } => PendingOp {
            label: "set_viewport",
            is_load: false,
        },
        IosOpKind::SetAbLoop { .. } => PendingOp {
            label: "set_ab_loop",
            is_load: false,
        },
        IosOpKind::SeekChapter { .. } => PendingOp {
            label: "seek_chapter",
            is_load: false,
        },
        IosOpKind::TakeScreenshot { .. } => PendingOp {
            label: "take_screenshot",
            is_load: false,
        },
        IosOpKind::AddExternalSubtitle { .. } => PendingOp {
            label: "add_external_subtitle",
            is_load: false,
        },
        IosOpKind::SetVideoTransform { .. } => PendingOp {
            label: "set_video_transform",
            is_load: false,
        },
        IosOpKind::SetVideoAdjustments { .. } => PendingOp {
            label: "set_video_adjustments",
            is_load: false,
        },
    }
}

/// Pure-Rust iOS AVFoundation playback backend.
///
/// `IosBackend` is `Send + Sync`: all mutable state is guarded by mutexes and
/// the Swift host interacts only through the op queue and host-event
/// translation methods.
pub struct IosBackend {
    inner: Mutex<Inner>,
    subscribers: Mutex<Vec<Sender<PlaybackEvent>>>,
}

impl IosBackend {
    /// Create an empty backend ready for a `Load` command.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::new()),
            subscribers: Mutex::new(Vec::new()),
        }
    }

    /// Static capability snapshot for the iOS v1 contract.
    pub fn capabilities() -> IosCapabilities {
        IosCapabilities::ios_v1()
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
            tracing::debug!(key, %message, "iOS AVFoundation degraded command");
            self.publish(PlaybackEvent::Warning(message));
        }
    }

    fn degraded(&self, inner: &mut Inner, key: &'static str, label: &str) -> Result<(), CoreError> {
        self.warn_once(
            inner,
            key,
            format!("ios: {label} is not supported on iOS AVFoundation; ignored"),
        );
        Ok(())
    }

    fn ensure_open(inner: &Inner) -> Result<(), CoreError> {
        if inner.closed {
            Err(CoreError::Backend(
                "ios: AVFoundation backend has been shut down".to_string(),
            ))
        } else {
            Ok(())
        }
    }

    fn sanitize_loop_point(value: Option<f64>) -> Option<f64> {
        value.and_then(|secs| {
            if secs.is_finite() {
                Some(secs.max(0.0))
            } else {
                None
            }
        })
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
                // AVFoundation has no fdSrc equivalent and supports_fd is
                // false; reject early instead of silently dropping the source.
                if matches!(source, MediaSource::FileDescriptor { .. }) {
                    return Err(CoreError::Backend(
                        "ios: unsupported on iOS AVFoundation: file-descriptor media sources; pass a local path or URL".to_string(),
                    ));
                }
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
                inner.enqueue(IosOpKind::Load {
                    source,
                    start_position_secs: start,
                });
                Ok(())
            }
            PlaybackCommand::Play => {
                inner.paused = false;
                inner.enqueue(IosOpKind::Play);
                Ok(())
            }
            PlaybackCommand::Pause => {
                inner.paused = true;
                inner.enqueue(IosOpKind::Pause);
                Ok(())
            }
            PlaybackCommand::TogglePause => {
                let op = if inner.paused {
                    inner.paused = false;
                    IosOpKind::Play
                } else {
                    inner.paused = true;
                    IosOpKind::Pause
                };
                inner.enqueue(op);
                Ok(())
            }
            PlaybackCommand::Stop => {
                inner.generation = inner.generation.wrapping_add(1);
                inner.reset_media_state();
                self.publish(PlaybackEvent::StopApplied);
                inner.enqueue(IosOpKind::Stop);
                Ok(())
            }
            PlaybackCommand::SeekAbsolute(seconds) => {
                let target = inner.clamp_seek(seconds);
                inner.position_secs = target;
                inner.enqueue(IosOpKind::Seek {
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
                inner.enqueue(IosOpKind::Seek {
                    position_secs: target,
                });
                Ok(())
            }
            PlaybackCommand::SetVolume(volume) => {
                let max_volume = f64::from(IOS_VOLUME_MAX_PERCENT);
                let clamped = if !volume.is_finite() {
                    max_volume
                } else if volume > max_volume {
                    self.warn_once(
                        &mut inner,
                        "set_volume_clamp",
                        format!(
                            "ios: volume above {IOS_VOLUME_MAX_PERCENT}% is clamped to {IOS_VOLUME_MAX_PERCENT}% on iOS AVFoundation"
                        ),
                    );
                    max_volume
                } else {
                    volume.max(0.0)
                };
                inner.enqueue(IosOpKind::SetVolume {
                    volume_percent: clamped,
                });
                Ok(())
            }
            PlaybackCommand::SetMute(muted) => {
                inner.enqueue(IosOpKind::SetMute { muted });
                Ok(())
            }
            PlaybackCommand::SetSpeed(speed) => {
                let speed = clamp_speed(speed);
                inner.enqueue(IosOpKind::SetSpeed { speed });
                Ok(())
            }
            PlaybackCommand::ResizeViewport { width, height } => {
                inner.viewport = ViewportSize { width, height };
                inner.enqueue(IosOpKind::SetViewport { width, height });
                Ok(())
            }
            PlaybackCommand::SetHwDecMode(mode) => match mode {
                // AVFoundation chooses decoding automatically; AutoSafe and the
                // advisory VideoToolbox alias are accepted without an op.
                HwDecMode::AutoSafe | HwDecMode::VideoToolbox => Ok(()),
                other => {
                    self.warn_once(
                        &mut inner,
                        "set_hw_dec_mode",
                        format!(
                            "ios: hardware decoding mode '{}' is not supported on iOS AVFoundation; AVFoundation chooses decoding automatically",
                            other.as_str()
                        ),
                    );
                    Ok(())
                }
            },
            PlaybackCommand::SetAbLoop { a, b } => {
                inner.enqueue(IosOpKind::SetAbLoop {
                    a: Self::sanitize_loop_point(a),
                    b: Self::sanitize_loop_point(b),
                });
                Ok(())
            }
            // Host-unimplemented feature commands degrade honestly instead of
            // enqueueing an op that the Swift host can only warn/fail on.
            PlaybackCommand::SeekChapter(_) => {
                self.degraded(&mut inner, "seek_chapter", "chapter seeking")
            }
            PlaybackCommand::TakeScreenshot { .. } => {
                self.degraded(&mut inner, "take_screenshot", "screenshots")
            }
            PlaybackCommand::AddExternalSubtitle(path) => {
                inner.enqueue(IosOpKind::AddExternalSubtitle { path });
                Ok(())
            }
            PlaybackCommand::SetVideoTransform(_) => {
                self.degraded(&mut inner, "set_video_transform", "video transform")
            }
            PlaybackCommand::SetVideoAdjustments(_) => {
                self.degraded(&mut inner, "set_video_adjustments", "video adjustments")
            }

            // Embedded track selection maps to AVMediaSelectionGroup in the
            // Swift host; a missing id disables the subtitle track (or keeps
            // the default audio option).
            PlaybackCommand::SetAudioTrack(track_id) => {
                inner.enqueue(IosOpKind::SetAudioTrack { track_id });
                Ok(())
            }
            PlaybackCommand::SetSubtitleTrack(track_id) => {
                inner.enqueue(IosOpKind::SetSubtitleTrack { track_id });
                Ok(())
            }
            // Secondary/bilingual subtitles remain unsupported v1.
            PlaybackCommand::SetSecondarySubtitleTrack(_) => Err(CoreError::Backend(
                "ios: unsupported on iOS AVFoundation: secondary subtitle track selection"
                    .to_string(),
            )),

            // Cosmetic / configuration commands are accepted as no-ops with a
            // single warning per command kind. Core config/state stays intact.
            PlaybackCommand::SetSubtitleDelay(_) => {
                self.degraded(&mut inner, "set_subtitle_delay", "subtitle delay")
            }
            // The Swift overlay reads the basic style from the additive
            // snapshot fields; keep backend style state aligned with the core
            // config without queueing a host op.
            PlaybackCommand::UpdateSubtitleStyle(style) => {
                inner.subtitle.apply_core_config(&style);
                Ok(())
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
            PlaybackCommand::FrameStepForward => {
                self.degraded(&mut inner, "frame_step_forward", "frame step forward")
            }
            PlaybackCommand::FrameStepBackward => {
                self.degraded(&mut inner, "frame_step_backward", "frame step backward")
            }
            PlaybackCommand::SetVideoCrop(_) => {
                self.degraded(&mut inner, "set_video_crop", "video crop")
            }
            PlaybackCommand::SetDeinterlace(_) => {
                self.degraded(&mut inner, "set_deinterlace", "deinterlacing")
            }
            PlaybackCommand::SetToneMapping(_) => {
                self.degraded(&mut inner, "set_tone_mapping", "HDR tone mapping")
            }
            PlaybackCommand::SetDeband(_) => self.degraded(&mut inner, "set_deband", "debanding"),
            PlaybackCommand::SetInterpolation(_) => {
                self.degraded(&mut inner, "set_interpolation", "motion interpolation")
            }
            PlaybackCommand::SetGlslShaders(_) => {
                self.degraded(&mut inner, "set_glsl_shaders", "GLSL shaders")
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
            PlaybackCommand::UpdateNetworkConfig(_) => {
                self.degraded(&mut inner, "update_network_config", "network configuration")
            }
            PlaybackCommand::SetPreferredLanguages { .. } => {
                self.degraded(&mut inner, "set_preferred_languages", "preferred languages")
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
        inner.enqueue(IosOpKind::Release);
        drop(inner);
        let mut subscribers = self
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.clear();
    }

    /// Drain all queued commands for the Swift host in FIFO order.
    pub fn drain_ops(&self) -> Vec<IosOp> {
        let mut inner = self.lock_inner();
        inner.ops.drain(..).collect()
    }

    /// Pop the next queued command for the Swift host.
    pub fn next_op(&self) -> Option<IosOp> {
        self.lock_inner().ops.pop_front()
    }

    /// Initialize the overlay style from the persisted core `[subtitles]`
    /// config loaded during bridge init.
    pub fn set_initial_subtitle_config(&self, config: &lumina_core::SubtitleConfig) {
        self.lock_inner().subtitle.set_initial_config(config);
    }

    /// Discover external subtitle sidecars for `media_uri` plus optional extra
    /// host-approved search paths.
    pub fn discover_subtitles(
        &self,
        media_uri: &str,
        extra_search_paths: &[String],
        preferred_languages: &[String],
    ) -> SubtitleDiscoveryResultDto {
        self.lock_inner()
            .subtitle
            .discover(media_uri, extra_search_paths, preferred_languages)
    }

    /// Parse and activate an external subtitle document.
    pub fn load_external_subtitle(
        &self,
        path: &std::path::Path,
    ) -> Result<SubtitleLoadSummary, SubtitleOverlayError> {
        self.lock_inner().subtitle.load_path(path)
    }

    /// Clear the active external subtitle document.
    pub fn clear_external_subtitle(&self) -> bool {
        self.lock_inner().subtitle.clear_document()
    }

    /// Replace the basic subtitle style (clamped to the mobile contract).
    pub fn set_subtitle_style(&self, style: SubtitleStyleDto) -> SubtitleStyleDto {
        self.lock_inner().subtitle.set_style(style)
    }

    /// Current basic subtitle style.
    pub fn subtitle_style(&self) -> SubtitleStyleDto {
        self.lock_inner().subtitle.style()
    }

    /// Current subtitle document/candidate projection at `position_secs`.
    pub fn subtitle_projection(&self, position_secs: f64) -> SubtitleProjection {
        self.lock_inner().subtitle.projection_at(position_secs)
    }

    /// Monotonic subtitle document revision (load/clear).
    pub fn subtitle_revision(&self) -> u64 {
        self.lock_inner().subtitle.revision()
    }

    /// Currently loaded external subtitle path, if any.
    pub fn loaded_subtitle_path(&self) -> Option<std::path::PathBuf> {
        self.lock_inner()
            .subtitle
            .loaded_path()
            .map(std::path::Path::to_path_buf)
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

    /// Validate the event generation and translate a host [`IosEvent`] into
    /// core [`PlaybackEvent`]s.
    ///
    /// Stale or pre-load events return an empty vector without mutating state.
    /// The returned events are not published to the subscription channel;
    /// callers feed them to [`lumina_core::PlaybackController`] in order.
    pub fn handle_host_event(&self, event: IosEvent) -> Vec<PlaybackEvent> {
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
            IosEventKind::Prepared {
                duration_secs,
                width,
                height,
                has_video,
                has_audio,
                title,
                artist,
                album,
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
                let clean_tag = |value: Option<String>| {
                    value.and_then(|text| {
                        let trimmed = text.trim();
                        (!trimmed.is_empty()).then(|| trimmed.to_string())
                    })
                };
                let events = vec![PlaybackEvent::MediaLoaded(MediaMetadata {
                    title,
                    artist: clean_tag(artist),
                    album: clean_tag(album),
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
                    inner.enqueue(IosOpKind::Seek {
                        position_secs: target,
                    });
                }
                events
            }
            IosEventKind::State { state } => {
                if inner.eof {
                    return Vec::new();
                }
                match state {
                    IosState::Idle => {
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Idle)]
                    }
                    IosState::Initialized => {
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
                    }
                    IosState::Prepared => {
                        if inner.loaded {
                            Vec::new()
                        } else {
                            vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
                        }
                    }
                    IosState::Playing => {
                        inner.paused = false;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Playing)]
                    }
                    IosState::Paused => {
                        inner.paused = true;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Paused)]
                    }
                    IosState::Stopped => {
                        inner.paused = false;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Stopped)]
                    }
                }
            }
            IosEventKind::Position {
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
            IosEventKind::Buffering { buffering, percent } => {
                vec![PlaybackEvent::BufferingChanged { buffering, percent }]
            }
            IosEventKind::Completed => {
                inner.eof = true;
                inner.paused = false;
                vec![PlaybackEvent::EndOfFile {
                    reason: EofReason::Eof,
                }]
            }
            IosEventKind::Error { message, code: _ } => {
                inner.paused = false;
                let message = ensure_ios_prefix(&message, "AVFoundation error");
                vec![
                    PlaybackEvent::Error(message),
                    PlaybackEvent::StateChanged(PlaybackStatus::Stopped),
                ]
            }
            IosEventKind::Warning { message } => {
                vec![PlaybackEvent::Warning(ensure_ios_prefix(
                    &message,
                    "AVFoundation warning",
                ))]
            }
            IosEventKind::Tracks { audio, subtitle } => {
                vec![PlaybackEvent::TracksUpdated { audio, subtitle }]
            }
            IosEventKind::Chapters { chapters } => {
                vec![PlaybackEvent::ChaptersUpdated(chapters)]
            }
            IosEventKind::CurrentChapter { index } => {
                vec![PlaybackEvent::CurrentChapterChanged(index)]
            }
            IosEventKind::ScreenshotSaved { path } => {
                vec![PlaybackEvent::ScreenshotSaved(path)]
            }
            IosEventKind::ScreenshotFailed { message } => {
                vec![PlaybackEvent::ScreenshotFailed(ensure_ios_prefix(
                    &message,
                    "screenshot failed",
                ))]
            }
            IosEventKind::CommandResult { ok, error } => {
                let Some(seq) = seq else {
                    if ok {
                        return Vec::new();
                    }
                    let message = error
                        .filter(|value| !value.trim().is_empty())
                        .map(|value| ensure_ios_prefix(&value, "AVFoundation command failed"))
                        .unwrap_or_else(|| "ios: AVFoundation command failed".to_string());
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
                    .map(|value| ensure_ios_prefix(&value, "AVFoundation command failed"))
                    .unwrap_or_else(|| format!("ios: AVFoundation {label} command failed"));
                if is_load {
                    vec![PlaybackEvent::Error(message)]
                } else {
                    vec![PlaybackEvent::Warning(message)]
                }
            }
        }
    }
}

impl Default for IosBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackBackend for IosBackend {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        IosBackend::send_command(self, cmd)
    }

    fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        IosBackend::subscribe_events(self)
    }

    fn shutdown(&self) {
        IosBackend::shutdown(self);
    }

    fn sequences_events(&self) -> bool {
        true
    }

    fn hwdec_capabilities(&self) -> HwDecCapabilities {
        HwDecCapabilities {
            modes: vec![HwDecMode::AutoSafe, HwDecMode::VideoToolbox],
        }
    }

    fn capabilities(&self) -> PlaybackCapabilities {
        IosBackend::capabilities().shared_playback_capabilities()
    }
}

fn ensure_ios_prefix(message: &str, fallback: &str) -> String {
    let trimmed = message.trim();
    if trimmed.starts_with("ios:") {
        trimmed.to_string()
    } else if trimmed.is_empty() {
        format!("ios: {fallback}")
    } else {
        format!("ios: {trimmed}")
    }
}
