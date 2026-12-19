//! HarmonyOS `AVPlayer` playback backend adapter.
//!
//! The backend is a pure-Rust contract layer: commands are translated into a
//! queue of [`AvPlayerOp`] values that the ArkTS shell polls and executes; host
//! callbacks are reported back through [`AvPlayerBackend::handle_host_event`].
//! No NAPI, libmpv, GPUI or OHOS link dependency is required on the host.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

use crossbeam_channel::{Receiver, Sender, unbounded};
use lumina_core::{
    CoreError, EofReason, HwDecCapabilities, HwDecMode, MediaMetadata, MediaSource,
    PlaybackBackend, PlaybackCapabilities, PlaybackCommand, PlaybackEvent, PlaybackStatus,
    TrackInfo, TrackType, clamp_speed,
};

use crate::avplayer::{
    AVPLAYER_VOLUME_MAX_PERCENT, AvPlayerCapabilities, AvPlayerEvent, AvPlayerEventKind,
    AvPlayerOp, AvPlayerOpKind, AvPlayerState, ViewportSize, validate_media_source,
};
use crate::content::{ContentSessionState, LibraryScanView};
use crate::subtitles::{
    ExternalSubtitleCandidate, SubtitleDiscoveryResult, SubtitleFormat, discover_for_media,
    is_supported_subtitle_path, language_from_filename,
};

/// Synthetic track id base for sandbox external subtitles rendered by the
/// ArkTS overlay (host-embedded AVPlayer track ids are small indexes).
pub const EXTERNAL_SUBTITLE_TRACK_ID_BASE: i64 = 1_000_000;

#[derive(Debug, Clone, Copy)]
struct PendingOp {
    label: &'static str,
    is_load: bool,
}

#[derive(Debug, Clone)]
struct ExternalSubtitleTrack {
    id: i64,
    path: std::path::PathBuf,
    display_name: String,
    language: String,
    format: SubtitleFormat,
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
    surface_id: Option<String>,
    warned_kinds: HashSet<&'static str>,
    pending_ops: HashMap<u64, PendingOp>,
    ops: VecDeque<AvPlayerOp>,
    closed: bool,
    host_audio_tracks: Vec<TrackInfo>,
    host_subtitle_tracks: Vec<TrackInfo>,
    external_subtitles: Vec<ExternalSubtitleTrack>,
    next_external_subtitle_id: i64,
    selected_external_subtitle_id: Option<i64>,
    subtitle_discovery: SubtitleDiscoveryResult,
    content_state: ContentSessionState,
    library_scan: LibraryScanView,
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
            surface_id: None,
            warned_kinds: HashSet::new(),
            pending_ops: HashMap::new(),
            ops: VecDeque::new(),
            closed: false,
            host_audio_tracks: Vec::new(),
            host_subtitle_tracks: Vec::new(),
            external_subtitles: Vec::new(),
            next_external_subtitle_id: EXTERNAL_SUBTITLE_TRACK_ID_BASE,
            selected_external_subtitle_id: None,
            subtitle_discovery: SubtitleDiscoveryResult::default(),
            content_state: ContentSessionState::default(),
            library_scan: LibraryScanView::default(),
        }
    }

    fn enqueue(&mut self, op: AvPlayerOpKind) -> u64 {
        self.next_seq = self.next_seq.wrapping_add(1);
        let seq = self.next_seq;
        let pending = pending_op_info(&op);
        self.pending_ops.insert(seq, pending);
        let generation = self.generation;
        self.ops.push_back(AvPlayerOp {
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
        self.host_audio_tracks.clear();
        self.host_subtitle_tracks.clear();
        self.external_subtitles.clear();
        self.next_external_subtitle_id = EXTERNAL_SUBTITLE_TRACK_ID_BASE;
        self.selected_external_subtitle_id = None;
        self.subtitle_discovery = SubtitleDiscoveryResult::default();
    }

    fn merged_subtitle_tracks(&self) -> Vec<TrackInfo> {
        let mut subtitle = self.host_subtitle_tracks.clone();
        if self.selected_external_subtitle_id.is_some() {
            for track in &mut subtitle {
                track.selected = false;
            }
        }
        for external in &self.external_subtitles {
            subtitle.push(TrackInfo {
                id: external.id,
                track_type: TrackType::Subtitle,
                title: Some(external.display_name.clone()),
                lang: if external.language.is_empty() {
                    None
                } else {
                    Some(external.language.clone())
                },
                codec: Some(external.format.as_str().to_string()),
                selected: self.selected_external_subtitle_id == Some(external.id),
                external: true,
                external_filename: Some(external.path.clone()),
                default: false,
            });
        }
        subtitle
    }

    fn register_external_subtitle(&mut self, path: PathBuf) -> Result<i64, CoreError> {
        if !is_supported_subtitle_path(&path) {
            return Err(CoreError::InvalidInput(format!(
                "ohos: unsupported subtitle format for '{}' (supported: srt, vtt, ass, ssa)",
                path.display()
            )));
        }
        let metadata = std::fs::metadata(&path).map_err(|err| {
            CoreError::InvalidInput(format!(
                "ohos: failed to read subtitle file '{}': {err}",
                path.display()
            ))
        })?;
        if !metadata.is_file() {
            return Err(CoreError::InvalidInput(format!(
                "ohos: subtitle path '{}' is not a file",
                path.display()
            )));
        }
        if let Some(existing) = self
            .external_subtitles
            .iter()
            .find(|entry| entry.path == path)
        {
            let id = existing.id;
            self.selected_external_subtitle_id = Some(id);
            for track in &mut self.host_subtitle_tracks {
                track.selected = false;
            }
            return Ok(id);
        }
        let id = self.next_external_subtitle_id;
        self.next_external_subtitle_id = self.next_external_subtitle_id.wrapping_add(1);
        let display_name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let matched_candidate = self
            .subtitle_discovery
            .candidates
            .iter()
            .find(|candidate| candidate.uri == path.to_string_lossy())
            .cloned();
        let language = matched_candidate
            .as_ref()
            .map(|candidate| candidate.language.clone())
            .unwrap_or_else(|| language_from_filename(&path));
        let format = SubtitleFormat::from_path(&path).unwrap_or(SubtitleFormat::Other);
        self.external_subtitles.push(ExternalSubtitleTrack {
            id,
            path,
            display_name,
            language,
            format,
        });
        self.selected_external_subtitle_id = Some(id);
        for track in &mut self.host_subtitle_tracks {
            track.selected = false;
        }
        Ok(id)
    }

    fn clamp_seek(&self, secs: f64) -> f64 {
        let mut target = if secs.is_finite() { secs.max(0.0) } else { 0.0 };
        if self.duration_secs.is_finite() && self.duration_secs > 0.0 {
            target = target.min(self.duration_secs);
        }
        target
    }
}

fn pending_op_info(op: &AvPlayerOpKind) -> PendingOp {
    match op {
        AvPlayerOpKind::Load { .. } => PendingOp {
            label: "load",
            is_load: true,
        },
        AvPlayerOpKind::Play => PendingOp {
            label: "play",
            is_load: false,
        },
        AvPlayerOpKind::Pause => PendingOp {
            label: "pause",
            is_load: false,
        },
        AvPlayerOpKind::Stop => PendingOp {
            label: "stop",
            is_load: false,
        },
        AvPlayerOpKind::Release => PendingOp {
            label: "release",
            is_load: false,
        },
        AvPlayerOpKind::Seek { .. } => PendingOp {
            label: "seek",
            is_load: false,
        },
        AvPlayerOpKind::SetVolume { .. } => PendingOp {
            label: "set_volume",
            is_load: false,
        },
        AvPlayerOpKind::SetMute { .. } => PendingOp {
            label: "set_mute",
            is_load: false,
        },
        AvPlayerOpKind::SetSpeed { .. } => PendingOp {
            label: "set_speed",
            is_load: false,
        },
        AvPlayerOpKind::SelectAudioTrack { .. } => PendingOp {
            label: "select_audio_track",
            is_load: false,
        },
        AvPlayerOpKind::SelectSubtitleTrack { .. } => PendingOp {
            label: "select_subtitle_track",
            is_load: false,
        },
    }
}

/// Pure-Rust AVPlayer playback backend.
///
/// `AvPlayerBackend` is `Send + Sync`: all mutable state is guarded by mutexes
/// and the ArkTS host interacts only through the op queue and host-event
/// translation methods.
pub struct AvPlayerBackend {
    inner: Mutex<Inner>,
    subscribers: Mutex<Vec<Sender<PlaybackEvent>>>,
}

impl AvPlayerBackend {
    /// Create an empty backend ready for a `Load` command.
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner::new()),
            subscribers: Mutex::new(Vec::new()),
        }
    }

    /// Static platform capability snapshot for the OHOS v1 skeleton.
    ///
    /// This is the ArkTS/NAPI contract shape; the shared capability projection
    /// used by [`PlaybackBackend::capabilities`] lives in
    /// [`AvPlayerCapabilities::shared_playback_capabilities`].
    pub fn avplayer_capabilities() -> AvPlayerCapabilities {
        AvPlayerCapabilities::ohos_v1()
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
            tracing::debug!(key, %message, "OHOS AVPlayer degraded command");
            self.publish(PlaybackEvent::Warning(message));
        }
    }

    fn degraded(&self, inner: &mut Inner, key: &'static str, label: &str) -> Result<(), CoreError> {
        self.warn_once(
            inner,
            key,
            format!("ohos: {label} is not supported on OHOS AVPlayer; ignored"),
        );
        Ok(())
    }

    fn ensure_open(inner: &Inner) -> Result<(), CoreError> {
        if inner.closed {
            Err(CoreError::Backend(
                "ohos: AVPlayer backend has been shut down".to_string(),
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
                let capabilities = AvPlayerBackend::avplayer_capabilities();
                validate_media_source(&source, capabilities.supports_network)
                    .map_err(CoreError::Backend)?;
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
                inner.enqueue(AvPlayerOpKind::Load {
                    source,
                    start_position_secs: start,
                });
                Ok(())
            }
            PlaybackCommand::Play => {
                inner.paused = false;
                inner.enqueue(AvPlayerOpKind::Play);
                Ok(())
            }
            PlaybackCommand::Pause => {
                inner.paused = true;
                inner.enqueue(AvPlayerOpKind::Pause);
                Ok(())
            }
            PlaybackCommand::TogglePause => {
                let op = if inner.paused {
                    inner.paused = false;
                    AvPlayerOpKind::Play
                } else {
                    inner.paused = true;
                    AvPlayerOpKind::Pause
                };
                inner.enqueue(op);
                Ok(())
            }
            PlaybackCommand::Stop => {
                inner.generation = inner.generation.wrapping_add(1);
                inner.reset_media_state();
                self.publish(PlaybackEvent::StopApplied);
                inner.enqueue(AvPlayerOpKind::Stop);
                Ok(())
            }
            PlaybackCommand::SeekAbsolute(seconds) => {
                let target = inner.clamp_seek(seconds);
                inner.position_secs = target;
                inner.enqueue(AvPlayerOpKind::Seek {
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
                inner.enqueue(AvPlayerOpKind::Seek {
                    position_secs: target,
                });
                Ok(())
            }
            PlaybackCommand::SetVolume(volume) => {
                let max_volume = f64::from(AVPLAYER_VOLUME_MAX_PERCENT);
                let clamped = if !volume.is_finite() {
                    max_volume
                } else if volume > max_volume {
                    self.warn_once(
                        &mut inner,
                        "set_volume_clamp",
                        format!(
                            "ohos: volume above {AVPLAYER_VOLUME_MAX_PERCENT}% is clamped to {AVPLAYER_VOLUME_MAX_PERCENT}% on OHOS AVPlayer"
                        ),
                    );
                    max_volume
                } else {
                    volume.max(0.0)
                };
                inner.enqueue(AvPlayerOpKind::SetVolume {
                    volume_percent: clamped,
                });
                Ok(())
            }
            PlaybackCommand::SetMute(muted) => {
                inner.enqueue(AvPlayerOpKind::SetMute { muted });
                Ok(())
            }
            PlaybackCommand::SetSpeed(speed) => {
                let speed = clamp_speed(speed);
                inner.enqueue(AvPlayerOpKind::SetSpeed { speed });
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
                            "ohos: hardware decoding mode '{}' is not supported on OHOS AVPlayer; AVPlayer chooses decoding automatically",
                            other.as_str()
                        ),
                    );
                    Ok(())
                }
            },
            PlaybackCommand::TakeScreenshot { .. } => {
                self.publish(PlaybackEvent::ScreenshotFailed(
                    "ohos: not supported on HarmonyOS AVPlayer yet".to_string(),
                ));
                Ok(())
            }
            PlaybackCommand::SetAbLoop { .. } => {
                self.degraded(&mut inner, "set_ab_loop", "A-B loop")
            }
            PlaybackCommand::SetAudioTrack(track_id) => {
                if !AvPlayerBackend::avplayer_capabilities().supports_track_select {
                    return Err(CoreError::Backend(
                        "ohos: unsupported on OHOS AVPlayer: audio track selection".to_string(),
                    ));
                }
                inner.enqueue(AvPlayerOpKind::SelectAudioTrack { track_id });
                Ok(())
            }
            PlaybackCommand::SetSubtitleTrack(track_id) => {
                if !AvPlayerBackend::avplayer_capabilities().supports_track_select {
                    return Err(CoreError::Backend(
                        "ohos: unsupported on OHOS AVPlayer: subtitle track selection".to_string(),
                    ));
                }
                let had_external = inner.selected_external_subtitle_id.is_some();
                let publish_tracks = match track_id {
                    Some(id) if inner.external_subtitles.iter().any(|entry| entry.id == id) => {
                        inner.selected_external_subtitle_id = Some(id);
                        for track in &mut inner.host_subtitle_tracks {
                            track.selected = false;
                        }
                        // External subtitles render in the ArkTS overlay; make
                        // sure the native AVPlayer embedded subtitle is off.
                        inner.enqueue(AvPlayerOpKind::SelectSubtitleTrack { track_id: None });
                        true
                    }
                    Some(id) => {
                        inner.selected_external_subtitle_id = None;
                        for track in &mut inner.host_subtitle_tracks {
                            track.selected = track.id == id;
                        }
                        inner.enqueue(AvPlayerOpKind::SelectSubtitleTrack { track_id: Some(id) });
                        had_external
                    }
                    None => {
                        inner.selected_external_subtitle_id = None;
                        for track in &mut inner.host_subtitle_tracks {
                            track.selected = false;
                        }
                        inner.enqueue(AvPlayerOpKind::SelectSubtitleTrack { track_id: None });
                        had_external
                    }
                };
                if publish_tracks {
                    let event = PlaybackEvent::TracksUpdated {
                        audio: inner.host_audio_tracks.clone(),
                        subtitle: inner.merged_subtitle_tracks(),
                    };
                    self.publish(event);
                }
                Ok(())
            }
            PlaybackCommand::SeekChapter(_) => Err(CoreError::Backend(
                "ohos: unsupported on OHOS AVPlayer: chapter seek".to_string(),
            )),

            // Cosmetic / configuration commands are accepted as no-ops with a
            // single warning per command kind. Core config/state stays intact.
            PlaybackCommand::SetSecondarySubtitleTrack(_) => self.degraded(
                &mut inner,
                "set_secondary_subtitle_track",
                "secondary subtitle track",
            ),
            PlaybackCommand::AddExternalSubtitle(path) => {
                if !AvPlayerBackend::avplayer_capabilities().supports_external_subtitle {
                    return Err(CoreError::Backend(
                        "ohos: unsupported on OHOS AVPlayer: external subtitle loading".to_string(),
                    ));
                }
                inner.register_external_subtitle(path)?;
                // Selecting an external subtitle disables any embedded
                // subtitle in AVPlayer; the overlay renders the sidecar cues.
                inner.enqueue(AvPlayerOpKind::SelectSubtitleTrack { track_id: None });
                let event = PlaybackEvent::TracksUpdated {
                    audio: inner.host_audio_tracks.clone(),
                    subtitle: inner.merged_subtitle_tracks(),
                };
                self.publish(event);
                Ok(())
            }
            // Styling, visibility, delay and codepage are applied by the
            // shared controller/config and rendered by the ArkTS overlay from
            // bridge snapshot fields; AVPlayer itself needs no extra op.
            PlaybackCommand::SetSubtitleDelay(_)
            | PlaybackCommand::UpdateSubtitleStyle(_)
            | PlaybackCommand::SetSubtitleVisibility(_)
            | PlaybackCommand::SetSubtitleCodepage(_) => Ok(()),
            PlaybackCommand::SeekSubtitle(_) => {
                self.degraded(&mut inner, "seek_subtitle", "subtitle cue seek")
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
        inner.surface_id = None;
        inner.reset_media_state();
        inner.enqueue(AvPlayerOpKind::Release);
        drop(inner);
        let mut subscribers = self
            .subscribers
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        subscribers.clear();
    }

    /// Drain all queued commands for the ArkTS host in FIFO order.
    pub fn drain_ops(&self) -> Vec<AvPlayerOp> {
        let mut inner = self.lock_inner();
        inner.ops.drain(..).collect()
    }

    /// Pop the next queued command for the ArkTS host.
    pub fn next_op(&self) -> Option<AvPlayerOp> {
        self.lock_inner().ops.pop_front()
    }

    /// Current logical viewport updated by `ResizeViewport`.
    pub fn viewport(&self) -> ViewportSize {
        self.lock_inner().viewport
    }

    /// Current P2 library/history/favorites/search query state for snapshots.
    pub fn content_state(&self) -> ContentSessionState {
        self.lock_inner().content_state.clone()
    }

    /// Mutate the P2 query state (filter/search/limit updates).
    pub fn update_content_state<F: FnOnce(&mut ContentSessionState)>(&self, update: F) {
        let mut inner = self.lock_inner();
        update(&mut inner.content_state);
        inner.content_state = inner.content_state.clone().normalized();
    }

    /// Replace the P2 query state (normalized).
    pub fn set_content_state(&self, state: ContentSessionState) {
        self.lock_inner().content_state = state.normalized();
    }

    /// Most recent library scan progress view (defaults to idle).
    pub fn library_scan_view(&self) -> LibraryScanView {
        self.lock_inner().library_scan.clone()
    }

    /// Record the latest library scan progress view.
    pub fn set_library_scan_view(&self, view: LibraryScanView) {
        self.lock_inner().library_scan = view;
    }

    /// Record the ArkTS-owned XComponent surface id bound to the AVPlayer host.
    ///
    /// Empty/whitespace-only ids clear the binding. The id itself is never sent
    /// back as an op; it is reported in [`crate::bridge::BridgeSnapshot`] for
    /// observability and capability/debug projections.
    pub fn set_surface(&self, surface_id: Option<String>) {
        let normalized = surface_id
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        self.lock_inner().surface_id = normalized;
    }

    /// Surface id most recently reported by ArkTS, if any.
    pub fn surface_id(&self) -> Option<String> {
        self.lock_inner().surface_id.clone()
    }

    /// True when ArkTS has reported a bound XComponent surface id.
    pub fn surface_bound(&self) -> bool {
        self.lock_inner().surface_id.is_some()
    }

    /// Discover sidecar external subtitles for a local sandbox media file and
    /// cache the result for bridge snapshot projection.
    pub fn discover_subtitles(
        &self,
        media_path: &Path,
        extra_search_paths: &[PathBuf],
        preferred_languages: &[String],
    ) -> SubtitleDiscoveryResult {
        let result = discover_for_media(media_path, extra_search_paths, preferred_languages);
        self.lock_inner().subtitle_discovery = result.clone();
        result
    }

    /// Most recent cached sidecar subtitle discovery result.
    pub fn subtitle_candidates(&self) -> SubtitleDiscoveryResult {
        self.lock_inner().subtitle_discovery.clone()
    }

    /// External subtitle tracks currently registered on the backend (synthetic
    /// ids + metadata) for diagnostics/tests.
    pub fn external_subtitle_count(&self) -> usize {
        self.lock_inner().external_subtitles.len()
    }

    /// Current external subtitle candidate list (unused candidate type anchor).
    pub fn external_subtitle_candidates(&self) -> Vec<ExternalSubtitleCandidate> {
        self.lock_inner().subtitle_discovery.candidates.clone()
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

    /// Validate the event generation and translate a host `AVPlayerEvent`
    /// into core [`PlaybackEvent`]s.
    ///
    /// Stale or pre-load events return an empty vector without mutating state.
    /// The returned events are not published to the subscription channel;
    /// callers feed them to [`lumina_core::PlaybackController`] in order.
    pub fn handle_host_event(&self, event: AvPlayerEvent) -> Vec<PlaybackEvent> {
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
            AvPlayerEventKind::Prepared {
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
                    inner.enqueue(AvPlayerOpKind::Seek {
                        position_secs: target,
                    });
                }
                events
            }
            AvPlayerEventKind::State { state } => {
                if inner.eof {
                    return Vec::new();
                }
                match state {
                    AvPlayerState::Idle => {
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Idle)]
                    }
                    AvPlayerState::Initialized => {
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
                    }
                    AvPlayerState::Prepared => {
                        if inner.loaded {
                            Vec::new()
                        } else {
                            vec![PlaybackEvent::StateChanged(PlaybackStatus::Loading)]
                        }
                    }
                    AvPlayerState::Playing => {
                        inner.paused = false;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Playing)]
                    }
                    AvPlayerState::Paused => {
                        inner.paused = true;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Paused)]
                    }
                    AvPlayerState::Stopped => {
                        inner.paused = false;
                        vec![PlaybackEvent::StateChanged(PlaybackStatus::Stopped)]
                    }
                }
            }
            AvPlayerEventKind::Position {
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
            AvPlayerEventKind::Buffering { buffering, percent } => {
                vec![PlaybackEvent::BufferingChanged { buffering, percent }]
            }
            AvPlayerEventKind::Completed => {
                inner.eof = true;
                inner.paused = false;
                vec![PlaybackEvent::EndOfFile {
                    reason: EofReason::Eof,
                }]
            }
            AvPlayerEventKind::Error { message, code: _ } => {
                inner.paused = false;
                let message = ensure_ohos_prefix(&message, "AVPlayer error");
                vec![
                    PlaybackEvent::Error(message),
                    PlaybackEvent::StateChanged(PlaybackStatus::Stopped),
                ]
            }
            AvPlayerEventKind::Warning { message } => {
                vec![PlaybackEvent::Warning(ensure_ohos_prefix(
                    &message,
                    "AVPlayer warning",
                ))]
            }
            AvPlayerEventKind::Tracks { audio, subtitle } => {
                inner.host_audio_tracks = audio;
                inner.host_subtitle_tracks = subtitle;
                if inner.selected_external_subtitle_id.is_some() {
                    for track in &mut inner.host_subtitle_tracks {
                        track.selected = false;
                    }
                }
                let merged_audio = inner.host_audio_tracks.clone();
                let merged_subtitle = inner.merged_subtitle_tracks();
                vec![PlaybackEvent::TracksUpdated {
                    audio: merged_audio,
                    subtitle: merged_subtitle,
                }]
            }
            AvPlayerEventKind::CommandResult { ok, error } => {
                let Some(seq) = seq else {
                    if ok {
                        return Vec::new();
                    }
                    let message = error
                        .filter(|value| !value.trim().is_empty())
                        .map(|value| ensure_ohos_prefix(&value, "AVPlayer command failed"))
                        .unwrap_or_else(|| "ohos: AVPlayer command failed".to_string());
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
                    .map(|value| ensure_ohos_prefix(&value, "AVPlayer command failed"))
                    .unwrap_or_else(|| format!("ohos: AVPlayer {label} command failed"));
                if is_load {
                    vec![PlaybackEvent::Error(message)]
                } else {
                    vec![PlaybackEvent::Warning(message)]
                }
            }
        }
    }
}

impl Default for AvPlayerBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl PlaybackBackend for AvPlayerBackend {
    fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
        AvPlayerBackend::send_command(self, cmd)
    }

    fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
        AvPlayerBackend::subscribe_events(self)
    }

    fn shutdown(&self) {
        AvPlayerBackend::shutdown(self);
    }

    fn sequences_events(&self) -> bool {
        true
    }

    fn hwdec_capabilities(&self) -> HwDecCapabilities {
        PlaybackBackend::capabilities(self).hwdec
    }

    fn capabilities(&self) -> PlaybackCapabilities {
        AvPlayerBackend::avplayer_capabilities().shared_playback_capabilities()
    }
}

fn ensure_ohos_prefix(message: &str, fallback: &str) -> String {
    let trimmed = message.trim();
    if trimmed.starts_with("ohos:") {
        trimmed.to_string()
    } else if trimmed.is_empty() {
        format!("ohos: {fallback}")
    } else {
        format!("ohos: {trimmed}")
    }
}
