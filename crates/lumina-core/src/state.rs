//! Player snapshot, pure state machine and the backend-agnostic controller.
//!
//! [`PlayerState`] reduces [`PlaybackEvent`]s into snapshot updates plus
//! [`StateEffect`]s (persist, record, OSD, auto-advance). [`PlaybackController`]
//! wires that reducer to a [`PlaybackBackend`], a [`LibraryDb`] and a [`Config`],
//! implementing auto-advance, sibling scanning and resume playback rules.
//! Nothing in this module knows about GPUI, libmpv or D-Bus.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::Receiver;

use crate::backend::{
    AspectRatio, AudioDeviceInfo, AudioEqPreset, AudioEqualizer, AudioNormalization, ChapterInfo,
    CoreError, DeinterlaceMode, EofReason, HwDecMode, MediaMetadata, MediaSource, MediaStats,
    PlaybackBackend, PlaybackCommand, PlaybackEvent, PlaybackStatus, ScreenshotMode,
    ToneMappingMode, TrackInfo, VideoAdjustments, VideoRotation, VideoTransform, clamp_audio_delay,
    clamp_speed, clamp_video_adjustment, clamp_video_pan, clamp_video_zoom, clamp_volume,
    format_duration,
};
use crate::config::{AppearanceConfig, Config, NetworkConfig, next_screenshot_path};
use crate::library::{ExistingMediaFingerprint, MediaKind, ScannedMediaItem, classify_media_path};
use crate::playlist::{
    Playlist, PlaylistItem, RepeatMode, discover_siblings, find_media_in_dir, format_m3u,
    parse_m3u, title_from_source,
};
use crate::storage::{
    Bookmark, FavoriteEntry, HistoryEntry, LibraryDb, LibraryFolder, LibraryItem,
    PlaybackStatsSummary, PlaylistRecord, ResumeEntry, SAVED_QUEUE_NAME,
};

/// Positions inside the first 5 seconds are never treated as resumable.
pub const RESUME_MIN_SECS: f64 = 5.0;
/// Positions inside the last 10 seconds are never treated as resumable.
pub const RESUME_END_MARGIN_SECS: f64 = 10.0;
/// Playback positions are persisted every 5 seconds while playing.
pub const RESUME_SAVE_INTERVAL_SECS: f64 = 5.0;
/// Maximum absolute subtitle delay in seconds.
pub const MAX_SUBTITLE_DELAY_SECS: f64 = 60.0;
/// Watch time is flushed to storage once at least this many seconds accumulate.
pub const WATCH_TIME_FLUSH_INTERVAL_SECS: f64 = 5.0;
/// Maximum single position-tick delta counted as continuous playback watch time
/// (larger jumps are treated as seeks and ignored).
pub const MAX_WATCH_TIME_DELTA_SECS: f64 = 15.0;

/// Sleep timer trigger mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SleepTimerMode {
    #[default]
    Off,
    Duration {
        remaining_secs: u64,
    },
    EndOfFile,
}

/// Action taken when the sleep timer expires.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SleepTimerAction {
    #[default]
    Pause,
    Quit,
}

/// Observable sleep timer state on [`PlayerSnapshot`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SleepTimerSnapshot {
    pub mode: SleepTimerMode,
    pub action: SleepTimerAction,
}

impl SleepTimerSnapshot {
    /// True while a duration countdown or end-of-file timer is armed.
    pub fn is_active(&self) -> bool {
        !matches!(self.mode, SleepTimerMode::Off)
    }
}

/// Decide whether a saved position should be resumed.
///
/// Returns `None` (start from the beginning) when the position falls within
/// the first 5 seconds, within the last 10 seconds, or is otherwise invalid.
pub fn resume_decision(position_secs: f64, duration_secs: f64) -> Option<f64> {
    if !position_secs.is_finite() || position_secs < RESUME_MIN_SECS {
        return None;
    }
    if duration_secs.is_finite() && duration_secs > 0.0 {
        let end_margin_start = duration_secs - RESUME_END_MARGIN_SECS;
        if position_secs > end_margin_start || position_secs >= duration_secs {
            return None;
        }
    }
    Some(position_secs)
}

/// Format a playback speed compactly: `1.0x`, `1.25x`, `0.75x`.
pub fn format_speed(speed: f64) -> String {
    let text = format!("{speed:.2}");
    let trimmed = text.trim_end_matches('0');
    let trimmed = if trimmed.ends_with('.') {
        format!("{trimmed}0")
    } else {
        trimmed.to_string()
    };
    format!("{trimmed}x")
}

/// Observable snapshot of the player, rendered directly by the UI.
#[derive(Debug, Clone, PartialEq)]
pub struct PlayerSnapshot {
    pub status: PlaybackStatus,
    /// Source currently loaded (or remembered from the restored queue).
    pub source: Option<MediaSource>,
    pub title: String,
    pub position: f64,
    pub duration: f64,
    pub volume: f64,
    pub muted: bool,
    pub speed: f64,
    pub buffering: bool,
    pub buffering_percent: Option<u8>,
    pub audio_tracks: Vec<TrackInfo>,
    pub subtitle_tracks: Vec<TrackInfo>,
    pub active_audio_track: Option<i64>,
    pub active_subtitle_track: Option<i64>,
    pub active_secondary_subtitle_track: Option<i64>,
    pub subtitle_delay: f64,
    pub subtitle_scale: f32,
    pub subtitle_pos: u8,
    pub chapters: Vec<ChapterInfo>,
    pub current_chapter: Option<usize>,
    pub bookmarks: Vec<Bookmark>,
    pub ab_loop_a: Option<f64>,
    pub ab_loop_b: Option<f64>,
    pub video_transform: VideoTransform,
    pub video_adjustments: VideoAdjustments,
    pub deinterlace: DeinterlaceMode,
    pub tone_mapping: ToneMappingMode,
    pub audio_delay: f64,
    pub audio_eq: AudioEqualizer,
    pub audio_devices: Vec<AudioDeviceInfo>,
    pub active_audio_device: String,
    pub audio_normalization: AudioNormalization,
    pub sleep_timer: SleepTimerSnapshot,
    pub hwdec_requested: HwDecMode,
    /// Hardware decode mode actually in use, as reported by the backend
    /// (`vaapi`, `nvdec`, `vulkan`, `no`, `auto-safe`, ...).
    pub hwdec_current: String,
    pub stats: MediaStats,
    pub repeat_mode: RepeatMode,
    pub has_video: bool,
    pub metadata: Option<MediaMetadata>,
    pub last_error: Option<String>,
    /// Whether the current media source is marked as a favorite.
    pub is_favorite: bool,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Idle,
            source: None,
            title: String::new(),
            position: 0.0,
            duration: 0.0,
            volume: 100.0,
            muted: false,
            speed: 1.0,
            buffering: false,
            buffering_percent: None,
            audio_tracks: Vec::new(),
            subtitle_tracks: Vec::new(),
            active_audio_track: None,
            active_subtitle_track: None,
            active_secondary_subtitle_track: None,
            subtitle_delay: 0.0,
            subtitle_scale: 1.0,
            subtitle_pos: 100,
            chapters: Vec::new(),
            current_chapter: None,
            bookmarks: Vec::new(),
            ab_loop_a: None,
            ab_loop_b: None,
            video_transform: VideoTransform::default(),
            video_adjustments: VideoAdjustments::default(),
            deinterlace: DeinterlaceMode::default(),
            tone_mapping: ToneMappingMode::default(),
            audio_delay: 0.0,
            audio_eq: AudioEqualizer::default(),
            audio_devices: Vec::new(),
            active_audio_device: "auto".to_string(),
            audio_normalization: AudioNormalization::default(),
            sleep_timer: SleepTimerSnapshot::default(),
            hwdec_requested: HwDecMode::AutoSafe,
            hwdec_current: String::new(),
            stats: MediaStats::default(),
            repeat_mode: RepeatMode::Off,
            has_video: false,
            metadata: None,
            last_error: None,
            is_favorite: false,
        }
    }
}

impl PlayerSnapshot {
    /// Progress fraction in `0.0..=1.0`.
    pub fn progress(&self) -> f32 {
        if self.duration > 0.0 {
            (self.position / self.duration).clamp(0.0, 1.0) as f32
        } else {
            0.0
        }
    }

    /// Index of the chapter containing the current position. Uses the
    /// backend-reported chapter when available, otherwise derives it from the
    /// chapter start times and playback position.
    pub fn active_chapter_index(&self) -> Option<usize> {
        if self.chapters.is_empty() {
            return None;
        }
        if let Some(index) = self
            .current_chapter
            .filter(|index| *index < self.chapters.len())
        {
            return Some(index);
        }
        self.chapters
            .iter()
            .rposition(|chapter| chapter.start_secs <= self.position + 1e-3)
    }

    /// Compact hardware badge text for the title bar (`VA-API`, `NVDEC`, `SW`, ...).
    pub fn hwdec_badge(&self) -> String {
        let current = self.hwdec_current.to_ascii_lowercase();
        if current.is_empty() {
            return self.hwdec_requested.badge_label().to_string();
        }
        if current.contains("vaapi") {
            "VA-API".to_string()
        } else if current.contains("nvdec") || current.contains("cuda") {
            "NVDEC".to_string()
        } else if current.contains("vulkan") || current.contains("vdpau") {
            if current.contains("vulkan") {
                "VULKAN".to_string()
            } else {
                "VDPAU".to_string()
            }
        } else if current == "no" || current.contains("software") || current.contains("none") {
            "SW".to_string()
        } else if current.contains("d3d11") {
            "D3D11".to_string()
        } else if current.contains("videotoolbox") {
            "VT".to_string()
        } else {
            current.to_uppercase()
        }
    }
}

/// Side effects emitted by [`PlayerState::on_event`].
#[derive(Debug, Clone, PartialEq)]
pub enum StateEffect {
    /// The snapshot changed in a way the UI should render.
    Changed,
    /// Short feedback message for the OSD layer.
    Osd(String),
    /// Persist the resume position (throttled to every 5 seconds, plus
    /// pause/stop/EOF).
    PersistPosition {
        uri: String,
        title: String,
        position: f64,
        duration: f64,
        audio_track: Option<i64>,
        subtitle_track: Option<i64>,
        secondary_subtitle_track: Option<i64>,
    },
    /// A new media item started playing (increments play count).
    RecordPlay {
        uri: String,
        title: String,
        duration: f64,
    },
    /// Flush accumulated continuous playback watch time to storage.
    RecordWatchTime {
        uri: String,
        title: String,
        duration: f64,
        delta_secs: f64,
    },
    /// The backend reached EOF; the controller should pick the next item.
    AutoAdvance,
}

/// Pure playback state machine.
#[derive(Debug, Clone)]
pub struct PlayerState {
    snapshot: PlayerSnapshot,
    playlist: Playlist,
    last_persisted_position: f64,
    pending_resume: Option<f64>,
    last_watch_position: Option<f64>,
    pending_watch_secs: f64,
}

impl PlayerState {
    /// Create a state machine seeded with the persisted user preferences.
    pub fn new(config: &Config) -> Self {
        let mut playlist = Playlist::new();
        playlist.set_repeat_mode(config.default_repeat_mode);
        let active_audio_device = config
            .audio
            .output_device
            .clone()
            .unwrap_or_else(|| "auto".to_string());
        let snapshot = PlayerSnapshot {
            volume: clamp_volume(config.volume),
            speed: clamp_speed(config.speed),
            subtitle_scale: config.subtitles.scale.clamp(0.5, 2.5),
            subtitle_pos: config.subtitles.pos.min(100),
            deinterlace: config.video.deinterlace,
            tone_mapping: config.video.tone_mapping,
            active_audio_device,
            audio_normalization: config.audio.normalization,
            hwdec_requested: config.hwdec,
            repeat_mode: playlist.repeat_mode(),
            ..PlayerSnapshot::default()
        };
        Self {
            snapshot,
            playlist,
            last_persisted_position: 0.0,
            pending_resume: None,
            last_watch_position: None,
            pending_watch_secs: 0.0,
        }
    }

    pub fn snapshot(&self) -> &PlayerSnapshot {
        &self.snapshot
    }

    pub fn playlist(&self) -> &Playlist {
        &self.playlist
    }

    pub fn playlist_mut(&mut self) -> &mut Playlist {
        &mut self.playlist
    }

    /// Position most recently persisted (or the start offset of the current load).
    pub fn last_persisted_position(&self) -> f64 {
        self.last_persisted_position
    }

    /// Prepare a [`PlaybackCommand::Load`] and reset per-media snapshot fields.
    pub fn begin_load(
        &mut self,
        source: MediaSource,
        start_position: Option<f64>,
    ) -> PlaybackCommand {
        let start = start_position.filter(|p| p.is_finite() && *p > 0.0);
        self.snapshot.status = PlaybackStatus::Loading;
        self.snapshot.title = title_from_source(&source);
        self.snapshot.source = Some(source.clone());
        self.snapshot.position = start.unwrap_or(0.0);
        self.snapshot.duration = 0.0;
        self.snapshot.buffering = false;
        self.snapshot.buffering_percent = None;
        self.snapshot.audio_tracks.clear();
        self.snapshot.subtitle_tracks.clear();
        self.snapshot.active_audio_track = None;
        self.snapshot.active_subtitle_track = None;
        self.snapshot.active_secondary_subtitle_track = None;
        self.snapshot.subtitle_delay = 0.0;
        self.snapshot.chapters.clear();
        self.snapshot.current_chapter = None;
        self.snapshot.bookmarks.clear();
        self.snapshot.ab_loop_a = None;
        self.snapshot.ab_loop_b = None;
        self.snapshot.video_transform = VideoTransform::default();
        self.snapshot.audio_delay = 0.0;
        self.snapshot.has_video = false;
        self.snapshot.metadata = None;
        self.snapshot.last_error = None;
        self.snapshot.stats = MediaStats::default();
        self.snapshot.hwdec_current = String::new();
        self.snapshot.is_favorite = false;
        self.pending_resume = start;
        self.last_persisted_position = start.unwrap_or(0.0);
        self.last_watch_position = start;
        self.pending_watch_secs = 0.0;
        PlaybackCommand::Load {
            source,
            start_position_secs: start,
        }
    }

    /// Note a user-initiated seek so persistence throttling and watch-time
    /// tracking restart from the new position.
    pub fn note_seek(&mut self, position: f64) {
        self.snapshot.position = position;
        self.last_persisted_position = position;
        self.last_watch_position = Some(position);
    }

    /// Drain any pending accumulated watch time into a `RecordWatchTime` effect.
    pub fn flush_watch_time_effect(&mut self) -> Option<StateEffect> {
        if !self.pending_watch_secs.is_finite() || self.pending_watch_secs <= 0.0 {
            self.pending_watch_secs = 0.0;
            return None;
        }
        let delta_secs = std::mem::take(&mut self.pending_watch_secs);
        let source = self.snapshot.source.clone()?;
        Some(StateEffect::RecordWatchTime {
            uri: source.storage_uri(),
            title: self.snapshot.title.clone(),
            duration: self.snapshot.duration,
            delta_secs,
        })
    }

    fn persist_effect(&mut self, position: f64) -> Option<StateEffect> {
        let source = self.snapshot.source.clone()?;
        self.last_persisted_position = position;
        Some(StateEffect::PersistPosition {
            uri: source.storage_uri(),
            title: self.snapshot.title.clone(),
            position,
            duration: self.snapshot.duration,
            audio_track: self.snapshot.active_audio_track,
            subtitle_track: self.snapshot.active_subtitle_track,
            secondary_subtitle_track: self.snapshot.active_secondary_subtitle_track,
        })
    }

    /// Reduce one backend event into snapshot updates and side effects.
    pub fn on_event(&mut self, event: PlaybackEvent) -> Vec<StateEffect> {
        let mut effects = Vec::new();
        match event {
            PlaybackEvent::StateChanged(status) => {
                let previous = self.snapshot.status;
                self.snapshot.status = status;
                if status == PlaybackStatus::Playing {
                    self.last_watch_position = Some(self.snapshot.position);
                } else {
                    self.last_watch_position = None;
                }
                if status != previous
                    && matches!(
                        status,
                        PlaybackStatus::Paused | PlaybackStatus::Stopped | PlaybackStatus::Idle
                    )
                    && self.snapshot.source.is_some()
                {
                    if let Some(effect) = self.flush_watch_time_effect() {
                        effects.push(effect);
                    }
                    if let Some(effect) = self.persist_effect(self.snapshot.position) {
                        effects.push(effect);
                    }
                }
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::PositionChanged { position, duration } => {
                let position = if position.is_finite() {
                    position.max(0.0)
                } else {
                    0.0
                };
                self.snapshot.position = position;
                if duration.is_finite() && duration > 0.0 {
                    self.snapshot.duration = duration;
                    if let Some(index) = self.playlist.current_index()
                        && let Some(item) = self.playlist.items_mut().get_mut(index)
                    {
                        item.duration_secs = Some(duration);
                    }
                }
                if self.snapshot.status == PlaybackStatus::Playing && self.snapshot.source.is_some()
                {
                    if let Some(prev) = self.last_watch_position {
                        let delta = position - prev;
                        if delta > 0.0 && delta <= MAX_WATCH_TIME_DELTA_SECS {
                            self.pending_watch_secs += delta;
                            if self.pending_watch_secs >= WATCH_TIME_FLUSH_INTERVAL_SECS
                                && let Some(effect) = self.flush_watch_time_effect()
                            {
                                effects.push(effect);
                            }
                        }
                    }
                    self.last_watch_position = Some(position);
                } else {
                    self.last_watch_position = None;
                }
                if self.snapshot.source.is_some()
                    && (position - self.last_persisted_position).abs() >= RESUME_SAVE_INTERVAL_SECS
                    && let Some(effect) = self.persist_effect(position)
                {
                    effects.push(effect);
                }
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::MediaLoaded(meta) => {
                let source = self.snapshot.source.clone();
                let title = if meta.title.trim().is_empty() {
                    source
                        .as_ref()
                        .map(title_from_source)
                        .unwrap_or_else(|| "Unknown media".to_string())
                } else {
                    meta.title.clone()
                };
                self.snapshot.title = title.clone();
                self.snapshot.duration = if meta.duration_secs.is_finite() {
                    meta.duration_secs.max(0.0)
                } else {
                    0.0
                };
                self.snapshot.has_video = meta.has_video;
                self.snapshot.metadata = Some(meta.clone());
                self.snapshot.status = PlaybackStatus::Playing;
                self.snapshot.last_error = None;

                if let Some(index) = self.playlist.current_index()
                    && let Some(item) = self.playlist.items_mut().get_mut(index)
                {
                    item.title = title.clone();
                    item.duration_secs = Some(self.snapshot.duration);
                }

                if let Some(start) = self.pending_resume.take() {
                    self.snapshot.position = start;
                    self.last_persisted_position = start;
                    effects.push(StateEffect::Osd(format!(
                        "Resumed at {}",
                        format_duration(start)
                    )));
                } else {
                    self.snapshot.position = 0.0;
                    self.last_persisted_position = 0.0;
                }
                self.pending_watch_secs = 0.0;
                self.last_watch_position = Some(self.snapshot.position);

                if let Some(source) = source {
                    effects.push(StateEffect::RecordPlay {
                        uri: source.storage_uri(),
                        title,
                        duration: self.snapshot.duration,
                    });
                }
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::TracksUpdated { audio, subtitle } => {
                let selected_audio = audio.iter().find(|t| t.selected).map(|t| t.id);
                let selected_subtitle = subtitle.iter().find(|t| t.selected).map(|t| t.id);

                let active_audio = self
                    .snapshot
                    .active_audio_track
                    .filter(|id| audio.iter().any(|t| t.id == *id))
                    .or_else(|| audio.iter().find(|t| t.default).map(|t| t.id))
                    .or(selected_audio)
                    .or_else(|| audio.first().map(|t| t.id));

                let active_subtitle = match self.snapshot.active_subtitle_track {
                    Some(id) if subtitle.iter().any(|t| t.id == id) => Some(id),
                    Some(_) => None,
                    None => selected_subtitle,
                };
                let active_secondary = self.snapshot.active_secondary_subtitle_track.filter(|id| {
                    subtitle.iter().any(|t| t.id == *id) && Some(*id) != active_subtitle
                });

                self.snapshot.audio_tracks = audio;
                self.snapshot.subtitle_tracks = subtitle;
                self.snapshot.active_audio_track = active_audio;
                self.snapshot.active_subtitle_track = active_subtitle;
                self.snapshot.active_secondary_subtitle_track = active_secondary;
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::StatsUpdated(stats) => {
                self.snapshot.hwdec_current = stats.hwdec_current.clone();
                self.snapshot.stats = stats;
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::VolumeChanged { volume, muted } => {
                self.snapshot.volume = clamp_volume(volume);
                self.snapshot.muted = muted;
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::SpeedChanged(speed) => {
                self.snapshot.speed = clamp_speed(speed);
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::BufferingChanged { buffering, percent } => {
                self.snapshot.buffering = buffering;
                self.snapshot.buffering_percent = if buffering { percent } else { None };
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::EndOfFile { reason } => {
                self.snapshot.buffering = false;
                self.snapshot.buffering_percent = None;
                self.last_watch_position = None;
                if let Some(effect) = self.flush_watch_time_effect() {
                    effects.push(effect);
                }
                if reason == EofReason::Eof {
                    // A finished file must not resume on the next launch, and
                    // reaching EOF triggers auto-advance in the controller.
                    self.snapshot.position = 0.0;
                    if let Some(effect) = self.persist_effect(0.0) {
                        effects.push(effect);
                    }
                    effects.push(StateEffect::AutoAdvance);
                }
                // For Stopped/Error/Quit the position was already persisted
                // by the controller (stop/switch/exit); keep it as-is so the
                // user can resume where they left off.
                self.snapshot.status = PlaybackStatus::Stopped;
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::ChaptersUpdated(chapters) => {
                self.snapshot.chapters = chapters;
                if self
                    .snapshot
                    .current_chapter
                    .is_some_and(|index| index >= self.snapshot.chapters.len())
                {
                    self.snapshot.current_chapter = None;
                }
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::CurrentChapterChanged(index) => {
                let valid = index.filter(|index| {
                    self.snapshot.chapters.is_empty() || *index < self.snapshot.chapters.len()
                });
                self.snapshot.current_chapter = valid;
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::ScreenshotSaved(path) => {
                effects.push(StateEffect::Osd(format!(
                    "Screenshot saved: {}",
                    path.display()
                )));
            }
            PlaybackEvent::ScreenshotFailed(message) => {
                tracing::warn!(%message, "screenshot failed");
                effects.push(StateEffect::Osd(format!("Screenshot failed: {message}")));
            }
            PlaybackEvent::AudioDevicesUpdated { devices, active } => {
                self.snapshot.audio_devices = devices;
                self.snapshot.active_audio_device = active;
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::Warning(message) => {
                tracing::warn!(%message, "playback backend warning");
            }
            PlaybackEvent::Error(message) => {
                tracing::error!(%message, "playback backend error");
                self.snapshot.last_error = Some(message.clone());
                self.snapshot.status = PlaybackStatus::Stopped;
                effects.push(StateEffect::Osd(format!("Error: {message}")));
                effects.push(StateEffect::Changed);
            }
        }
        effects
    }
}

/// Source category for one global search result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum GlobalSearchKind {
    Queue,
    Library,
    Favorite,
    History,
    SavedPlaylist,
}

impl GlobalSearchKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queue => "queue",
            Self::Library => "library",
            Self::Favorite => "favorite",
            Self::History => "history",
            Self::SavedPlaylist => "saved_playlist",
        }
    }
}

/// One merged global-search result.
#[derive(Debug, Clone, PartialEq)]
pub struct GlobalSearchHit {
    pub kind: GlobalSearchKind,
    pub title: String,
    pub uri: String,
    pub subtitle: String,
    pub source: Option<MediaSource>,
    pub playlist_id: Option<i64>,
    pub media_kind: Option<MediaKind>,
    pub duration_secs: Option<f64>,
}

/// Notifications delivered to the UI loop after controller operations.
#[derive(Debug, Clone, PartialEq)]
pub enum ControllerEvent {
    /// The snapshot changed; re-render.
    StateChanged,
    /// Items, cursor or repeat mode changed.
    PlaylistChanged,
    /// History rows changed.
    HistoryChanged,
    /// Saved user playlists changed.
    SavedPlaylistsChanged,
    /// Indexed library folders/items changed.
    LibraryChanged,
    /// Favorites changed.
    FavoritesChanged,
    /// Show a transient OSD message.
    Osd(String),
    /// Sleep timer expired with `SleepTimerAction::Quit`; the UI should close cleanly.
    SleepTimerTriggeredQuit,
}

/// Coordinates [`PlayerState`], a [`PlaybackBackend`], [`LibraryDb`] and [`Config`].
///
/// The owner (GPUI foreground loop, CLI harness or HarmonyOS NAPI bridge)
/// forwards backend events into [`PlaybackController::handle_backend_event`]
/// and reacts to the returned [`ControllerEvent`]s.
pub struct PlaybackController {
    backend: Arc<dyn PlaybackBackend>,
    db: LibraryDb,
    config: Config,
    config_path: Option<PathBuf>,
    state: PlayerState,
    pending_track_restore: Option<ResumeEntry>,
    pending_external_subtitles: Vec<PathBuf>,
    is_shutdown: bool,
}

impl PlaybackController {
    pub fn new(backend: Arc<dyn PlaybackBackend>, db: LibraryDb, config: Config) -> Self {
        let state = PlayerState::new(&config);
        Self {
            backend,
            db,
            config,
            config_path: None,
            state,
            pending_track_restore: None,
            pending_external_subtitles: Vec::new(),
            is_shutdown: false,
        }
    }

    /// Persist preference changes to `path` on settings save and shutdown.
    pub fn with_config_path(mut self, path: PathBuf) -> Self {
        self.config_path = Some(path);
        self
    }

    // ------------------------------------------------------------------
    // Read-only accessors
    // ------------------------------------------------------------------

    pub fn snapshot(&self) -> &PlayerSnapshot {
        self.state.snapshot()
    }

    pub fn playlist(&self) -> &Playlist {
        self.state.playlist()
    }

    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn db(&self) -> &LibraryDb {
        &self.db
    }

    /// Subscribe to raw backend events (the UI loop feeds these back into
    /// [`PlaybackController::handle_backend_event`]).
    pub fn subscribe_backend_events(&self) -> Receiver<PlaybackEvent> {
        self.backend.subscribe_events()
    }

    /// Recent history entries (newest first). Returns empty on storage errors.
    pub fn history(&self, limit: usize) -> Vec<HistoryEntry> {
        match self.db.history(limit) {
            Ok(entries) => entries,
            Err(err) => {
                tracing::warn!(%err, "failed to load history");
                Vec::new()
            }
        }
    }

    // ------------------------------------------------------------------
    // Internal helpers
    // ------------------------------------------------------------------

    fn send_command(&mut self, command: PlaybackCommand) -> Result<(), CoreError> {
        let result = self.backend.send_command(command);
        if let Err(err) = &result {
            tracing::warn!(%err, "failed to send playback command");
            self.state.snapshot.last_error = Some(err.to_string());
        }
        result
    }

    fn reload_bookmarks_for_source(&mut self, source: &MediaSource) {
        let uri = source.storage_uri();
        match self.db.list_bookmarks(&uri) {
            Ok(bookmarks) => self.state.snapshot.bookmarks = bookmarks,
            Err(err) => {
                tracing::warn!(%err, "failed to load bookmarks");
                self.state.snapshot.bookmarks.clear();
            }
        }
    }

    fn refresh_bookmarks(&mut self) {
        let Some(source) = self.state.snapshot.source.clone() else {
            self.state.snapshot.bookmarks.clear();
            return;
        };
        self.reload_bookmarks_for_source(&source);
    }

    fn save_current_position(&mut self) -> bool {
        let Some(source) = self.state.snapshot.source.clone() else {
            return false;
        };
        let snapshot = self.state.snapshot.clone();
        let result = self.db.save_position(
            &source.storage_uri(),
            &snapshot.title,
            snapshot.position,
            snapshot.duration,
            snapshot.active_audio_track,
            snapshot.active_subtitle_track,
            snapshot.active_secondary_subtitle_track,
        );
        match result {
            Ok(()) => true,
            Err(err) => {
                tracing::warn!(%err, "failed to persist playback position");
                false
            }
        }
    }

    fn flush_watch_time(&mut self) {
        if let Some(StateEffect::RecordWatchTime {
            uri,
            title,
            duration,
            delta_secs,
        }) = self.state.flush_watch_time_effect()
            && let Err(err) = self.db.add_watch_time(&uri, &title, duration, delta_secs)
        {
            tracing::warn!(%err, "failed to persist playback watch time");
        }
    }

    fn persist_config_best_effort(&self) {
        if let Some(path) = &self.config_path
            && let Err(err) = self.config.save_to(path)
        {
            tracing::warn!(%err, path = %path.display(), "failed to persist config");
        }
    }

    fn reset_snapshot_to_idle(&mut self) {
        let snapshot = &mut self.state.snapshot;
        snapshot.status = PlaybackStatus::Idle;
        snapshot.source = None;
        snapshot.title = String::new();
        snapshot.position = 0.0;
        snapshot.duration = 0.0;
        snapshot.buffering = false;
        snapshot.buffering_percent = None;
        snapshot.audio_tracks.clear();
        snapshot.subtitle_tracks.clear();
        snapshot.active_audio_track = None;
        snapshot.active_subtitle_track = None;
        snapshot.active_secondary_subtitle_track = None;
        snapshot.subtitle_delay = 0.0;
        snapshot.chapters.clear();
        snapshot.current_chapter = None;
        snapshot.bookmarks.clear();
        snapshot.ab_loop_a = None;
        snapshot.ab_loop_b = None;
        snapshot.video_transform = VideoTransform::default();
        snapshot.audio_delay = 0.0;
        snapshot.has_video = false;
        snapshot.metadata = None;
        snapshot.stats = MediaStats::default();
        snapshot.hwdec_current = String::new();
        snapshot.is_favorite = false;
        self.state.pending_resume = None;
        self.state.last_persisted_position = 0.0;
        self.state.last_watch_position = None;
        self.state.pending_watch_secs = 0.0;
        self.pending_track_restore = None;
    }

    fn refresh_current_favorite(&mut self) {
        let favorite = self
            .state
            .snapshot
            .source
            .as_ref()
            .map(MediaSource::storage_uri)
            .map(|uri| self.db.is_favorite(&uri).unwrap_or(false))
            .unwrap_or(false);
        self.state.snapshot.is_favorite = favorite;
    }

    /// Load playlist entry `index`, optionally resuming from the database.
    fn load_index(&mut self, index: usize, allow_resume: bool) -> Vec<ControllerEvent> {
        let Some(item) = self.state.playlist.get(index).cloned() else {
            return Vec::new();
        };
        let same_as_current = self.state.snapshot.source.as_ref() == Some(&item.source)
            && self.state.snapshot.status.is_active();
        let old_item_active =
            self.state.snapshot.source.is_some() && self.state.snapshot.status.is_active();
        if old_item_active && !same_as_current {
            self.flush_watch_time();
            self.save_current_position();
        }

        let resume_entry = if allow_resume && self.config.resume_playback {
            let uri = item.source.storage_uri();
            match self.db.get_resume(&uri) {
                Ok(entry) => entry.filter(|entry| {
                    resume_decision(entry.position_secs, entry.duration_secs).is_some()
                }),
                Err(err) => {
                    tracing::warn!(%err, "failed to load resume position");
                    None
                }
            }
        } else {
            None
        };
        let start = resume_entry
            .as_ref()
            .and_then(|entry| resume_decision(entry.position_secs, entry.duration_secs));

        self.state.playlist.select(index);
        let command = self.state.begin_load(item.source.clone(), start);
        self.reload_bookmarks_for_source(&item.source);
        self.refresh_current_favorite();
        self.pending_track_restore = resume_entry
            .as_ref()
            .filter(|entry| {
                entry.audio_track.is_some()
                    || entry.subtitle_track.is_some()
                    || entry.secondary_subtitle_track.is_some()
            })
            .cloned();
        if let Some(entry) = &resume_entry {
            let snapshot = &mut self.state.snapshot;
            snapshot.active_audio_track = entry.audio_track;
            snapshot.active_subtitle_track = entry.subtitle_track;
            snapshot.active_secondary_subtitle_track = entry
                .secondary_subtitle_track
                .filter(|id| Some(*id) != entry.subtitle_track);
        }

        let mut events = vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::StateChanged,
        ];
        if let Err(err) = self.send_command(command) {
            events.push(ControllerEvent::Osd(format!("Error: {err}")));
        }
        events
    }

    fn advance_after_end(&mut self) -> Vec<ControllerEvent> {
        match self.state.playlist.next_after_end() {
            Some(index) => self.load_index(index, false),
            None => {
                self.state.snapshot.status = PlaybackStatus::Stopped;
                vec![ControllerEvent::StateChanged]
            }
        }
    }

    // ------------------------------------------------------------------
    // Opening media / queue management
    // ------------------------------------------------------------------

    /// Open a single source, expanding local files to their sibling media
    /// files (same folder) and directories to all contained media files.
    pub fn open_source(&mut self, source: MediaSource) -> Vec<ControllerEvent> {
        let normalized = match &source {
            MediaSource::LocalPath(path) => std::fs::canonicalize(path)
                .map(MediaSource::LocalPath)
                .unwrap_or_else(|_| source.clone()),
            _ => source.clone(),
        };
        let sources: Vec<MediaSource> = match &normalized {
            MediaSource::LocalPath(path) if path.is_dir() => find_media_in_dir(path)
                .into_iter()
                .map(MediaSource::LocalPath)
                .collect(),
            MediaSource::LocalPath(path) => {
                let siblings: Vec<MediaSource> = discover_siblings(path)
                    .into_iter()
                    .map(MediaSource::LocalPath)
                    .collect();
                if siblings.is_empty() {
                    vec![normalized.clone()]
                } else {
                    siblings
                }
            }
            other => vec![other.clone()],
        };
        if sources.is_empty() {
            return vec![ControllerEvent::Osd("No playable media found".into())];
        }
        let target_index = sources
            .iter()
            .position(|candidate| candidate == &normalized)
            .unwrap_or(0);
        self.load_playlist_and_play(sources, target_index)
    }

    /// Open a source and attach external subtitle files once the media has
    /// finished loading (avoids racing `MediaLoaded` during drag-and-drop).
    pub fn open_source_with_subtitles(
        &mut self,
        source: MediaSource,
        subtitles: Vec<PathBuf>,
    ) -> Vec<ControllerEvent> {
        self.pending_external_subtitles = subtitles;
        let events = self.open_source(source);
        if self.state.playlist.is_empty() || self.state.snapshot.source.is_none() {
            self.pending_external_subtitles.clear();
        }
        events
    }

    /// Replace the queue with `sources` and start playing `start_index`.
    pub fn load_playlist_and_play(
        &mut self,
        sources: Vec<MediaSource>,
        start_index: usize,
    ) -> Vec<ControllerEvent> {
        if sources.is_empty() {
            return Vec::new();
        }
        let items: Vec<PlaylistItem> = sources.into_iter().map(PlaylistItem::new).collect();
        self.state.playlist.set_items(items);
        let index = start_index.min(self.state.playlist.len() - 1);
        self.load_index(index, true)
    }

    /// Append sources to the queue. When the queue was empty (or idle), the
    /// first appended item starts playing immediately.
    pub fn enqueue_sources(&mut self, sources: Vec<MediaSource>) -> Vec<ControllerEvent> {
        if sources.is_empty() {
            return Vec::new();
        }
        let was_idle = self.state.playlist.is_empty()
            || (!self.state.snapshot.status.is_active() && self.state.snapshot.source.is_none());
        let first_new = self.state.playlist.len();
        let items: Vec<PlaylistItem> = sources.into_iter().map(PlaylistItem::new).collect();
        self.state.playlist.extend(items);
        let mut events = vec![ControllerEvent::PlaylistChanged];
        if was_idle {
            events.extend(self.load_index(first_new, true));
        } else {
            self.save_queue_best_effort();
        }
        events
    }

    /// Append a source and immediately jump to and play it.
    pub fn enqueue_and_play(&mut self, source: MediaSource) -> Vec<ControllerEvent> {
        let index = self.state.playlist.push(PlaylistItem::new(source));
        self.load_index(index, true)
    }

    /// Restore the queue persisted by the previous session without starting
    /// playback. Pressing play continues from the saved cursor.
    pub fn restore_saved_queue(&mut self) -> Vec<ControllerEvent> {
        let (items, cursor) = match self.db.load_queue() {
            Ok(queue) => queue,
            Err(err) => {
                tracing::warn!(%err, "failed to restore saved queue");
                return Vec::new();
            }
        };
        if items.is_empty() {
            return Vec::new();
        }
        self.state.playlist.set_items(items);
        if let Some(index) = cursor
            && let Some(selected) = self.state.playlist.select(index)
        {
            if let Some(item) = self.state.playlist.get(selected) {
                self.state.snapshot.title = item.title.clone();
                self.state.snapshot.source = None;
                self.state.snapshot.is_favorite = false;
            }
            // Selecting during restore should not create shuffle history.
            let _ = selected;
        }
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::StateChanged,
        ]
    }

    fn save_queue_best_effort(&mut self) {
        if let Err(err) = self.db.save_queue(
            self.state.playlist.items(),
            self.state.playlist.current_index(),
        ) {
            tracing::warn!(%err, "failed to persist queue");
        }
    }

    // ------------------------------------------------------------------
    // Transport controls
    // ------------------------------------------------------------------

    pub fn play(&mut self) -> Vec<ControllerEvent> {
        match self.state.snapshot.status {
            PlaybackStatus::Paused => {
                if let Err(err) = self.send_command(PlaybackCommand::Play) {
                    return vec![ControllerEvent::Osd(format!("Error: {err}"))];
                }
                self.state.snapshot.status = PlaybackStatus::Playing;
                vec![ControllerEvent::StateChanged]
            }
            PlaybackStatus::Idle | PlaybackStatus::Stopped => self.start_or_restart(),
            _ => {
                let _ = self.send_command(PlaybackCommand::Play);
                vec![ControllerEvent::StateChanged]
            }
        }
    }

    pub fn pause(&mut self) -> Vec<ControllerEvent> {
        if self.state.snapshot.status == PlaybackStatus::Playing {
            let _ = self.send_command(PlaybackCommand::Pause);
            self.state.snapshot.status = PlaybackStatus::Paused;
            self.state.last_watch_position = None;
            self.flush_watch_time();
            let saved = self.save_current_position();
            let mut events = vec![ControllerEvent::StateChanged];
            if saved {
                events.push(ControllerEvent::HistoryChanged);
            }
            events
        } else {
            Vec::new()
        }
    }

    pub fn toggle_pause(&mut self) -> Vec<ControllerEvent> {
        match self.state.snapshot.status {
            PlaybackStatus::Playing | PlaybackStatus::Loading => self.pause(),
            PlaybackStatus::Paused => self.play(),
            PlaybackStatus::Idle | PlaybackStatus::Stopped => self.start_or_restart(),
        }
    }

    fn start_or_restart(&mut self) -> Vec<ControllerEvent> {
        let index = self
            .state
            .playlist
            .current_index()
            .or(if self.state.playlist.is_empty() {
                None
            } else {
                Some(0)
            });
        match index {
            Some(index) => self.load_index(index, true),
            None => Vec::new(),
        }
    }

    pub fn stop(&mut self) -> Vec<ControllerEvent> {
        if self.state.snapshot.source.is_none() {
            return Vec::new();
        }
        self.flush_watch_time();
        self.save_current_position();
        let _ = self.send_command(PlaybackCommand::Stop);
        self.state.snapshot.status = PlaybackStatus::Stopped;
        self.state.snapshot.position = 0.0;
        self.state.pending_resume = None;
        self.state.last_persisted_position = 0.0;
        self.state.last_watch_position = None;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::HistoryChanged,
        ]
    }

    pub fn seek_absolute(&mut self, seconds: f64) -> Vec<ControllerEvent> {
        if self.state.snapshot.source.is_none() || !seconds.is_finite() {
            return Vec::new();
        }
        let duration = self.state.snapshot.duration;
        let target = if duration > 0.0 {
            seconds.clamp(0.0, duration)
        } else {
            seconds.max(0.0)
        };
        let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
        self.state.note_seek(target);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Seek {}", format_duration(target))),
        ]
    }

    pub fn seek_relative(&mut self, delta_secs: f64) -> Vec<ControllerEvent> {
        if self.state.snapshot.source.is_none() || !delta_secs.is_finite() {
            return Vec::new();
        }
        let duration = self.state.snapshot.duration;
        let mut target = self.state.snapshot.position + delta_secs;
        if target < 0.0 {
            target = 0.0;
        }
        if duration > 0.0 && target > duration {
            target = duration;
        }
        let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
        self.state.note_seek(target);
        let sign = if delta_secs >= 0.0 { "+" } else { "" };
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!(
                "Seek {sign}{}s ({})",
                delta_secs.round() as i64,
                format_duration(target)
            )),
        ]
    }

    // ------------------------------------------------------------------
    // Volume, speed, tracks, subtitles, hardware decoding
    // ------------------------------------------------------------------

    pub fn set_volume(&mut self, volume: f64) -> Vec<ControllerEvent> {
        let volume = clamp_volume(volume);
        let _ = self.send_command(PlaybackCommand::SetVolume(volume));
        self.state.snapshot.volume = volume;
        self.config.volume = volume;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Volume {volume:.0}%")),
        ]
    }

    pub fn adjust_volume(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let target = self.state.snapshot.volume + delta;
        self.set_volume(target)
    }

    pub fn set_muted(&mut self, muted: bool) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetMute(muted));
        self.state.snapshot.muted = muted;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(if muted {
                "Muted".into()
            } else {
                "Unmuted".into()
            }),
        ]
    }

    pub fn toggle_mute(&mut self) -> Vec<ControllerEvent> {
        let muted = !self.state.snapshot.muted;
        self.set_muted(muted)
    }

    pub fn set_speed(&mut self, speed: f64) -> Vec<ControllerEvent> {
        let speed = clamp_speed(speed);
        let _ = self.send_command(PlaybackCommand::SetSpeed(speed));
        self.state.snapshot.speed = speed;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Speed {}", format_speed(speed))),
        ]
    }

    pub fn adjust_speed(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let target = self.state.snapshot.speed + delta;
        self.set_speed(target)
    }

    pub fn reset_speed(&mut self) -> Vec<ControllerEvent> {
        self.set_speed(1.0)
    }

    fn track_label(tracks: &[TrackInfo], id: Option<i64>) -> String {
        match id {
            None => "Off".to_string(),
            Some(id) => tracks
                .iter()
                .find(|track| track.id == id)
                .map(TrackInfo::label)
                .unwrap_or_else(|| format!("Track {id}")),
        }
    }

    /// Pick the next entry in the cycle `[Off, id1, id2, ...]`, skipping
    /// `skip` (used to keep primary and secondary subtitles distinct).
    fn next_track_in_cycle(ids: &[i64], current: Option<i64>, skip: Option<i64>) -> Option<i64> {
        let mut cycle: Vec<Option<i64>> = vec![None];
        cycle.extend(ids.iter().copied().filter(|id| Some(*id) != skip).map(Some));
        if cycle.len() == 1 {
            return None;
        }
        let position = cycle
            .iter()
            .position(|candidate| *candidate == current)
            .unwrap_or(0);
        cycle[(position + 1) % cycle.len()]
    }

    pub fn set_audio_track(&mut self, id: Option<i64>) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetAudioTrack(id));
        self.state.snapshot.active_audio_track = id;
        let label = Self::track_label(&self.state.snapshot.audio_tracks, id);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Audio: {label}")),
        ]
    }

    pub fn cycle_audio_track(&mut self) -> Vec<ControllerEvent> {
        let ids: Vec<i64> = self
            .state
            .snapshot
            .audio_tracks
            .iter()
            .map(|track| track.id)
            .collect();
        let next = Self::next_track_in_cycle(&ids, self.state.snapshot.active_audio_track, None);
        self.set_audio_track(next)
    }

    pub fn set_subtitle_track(&mut self, id: Option<i64>) -> Vec<ControllerEvent> {
        if let Some(id) = id
            && self.state.snapshot.active_secondary_subtitle_track == Some(id)
        {
            let _ = self.send_command(PlaybackCommand::SetSecondarySubtitleTrack(None));
            self.state.snapshot.active_secondary_subtitle_track = None;
        }
        let _ = self.send_command(PlaybackCommand::SetSubtitleTrack(id));
        self.state.snapshot.active_subtitle_track = id;
        let label = Self::track_label(&self.state.snapshot.subtitle_tracks, id);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Subtitles: {label}")),
        ]
    }

    pub fn cycle_subtitle_track(&mut self) -> Vec<ControllerEvent> {
        let ids: Vec<i64> = self
            .state
            .snapshot
            .subtitle_tracks
            .iter()
            .map(|track| track.id)
            .collect();
        let next = Self::next_track_in_cycle(
            &ids,
            self.state.snapshot.active_subtitle_track,
            self.state.snapshot.active_secondary_subtitle_track,
        );
        self.set_subtitle_track(next)
    }

    pub fn set_secondary_subtitle_track(&mut self, id: Option<i64>) -> Vec<ControllerEvent> {
        if let Some(id) = id
            && self.state.snapshot.active_subtitle_track == Some(id)
        {
            let _ = self.send_command(PlaybackCommand::SetSubtitleTrack(None));
            self.state.snapshot.active_subtitle_track = None;
        }
        let _ = self.send_command(PlaybackCommand::SetSecondarySubtitleTrack(id));
        self.state.snapshot.active_secondary_subtitle_track = id;
        let label = Self::track_label(&self.state.snapshot.subtitle_tracks, id);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Secondary subtitles: {label}")),
        ]
    }

    pub fn cycle_secondary_subtitle_track(&mut self) -> Vec<ControllerEvent> {
        let ids: Vec<i64> = self
            .state
            .snapshot
            .subtitle_tracks
            .iter()
            .map(|track| track.id)
            .collect();
        let next = Self::next_track_in_cycle(
            &ids,
            self.state.snapshot.active_secondary_subtitle_track,
            self.state.snapshot.active_subtitle_track,
        );
        self.set_secondary_subtitle_track(next)
    }

    pub fn add_external_subtitle(&mut self, path: std::path::PathBuf) -> Vec<ControllerEvent> {
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string_lossy().into_owned());
        let _ = self.send_command(PlaybackCommand::AddExternalSubtitle(path));
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Subtitle loaded: {name}")),
        ]
    }

    pub fn set_subtitle_delay(&mut self, delay_secs: f64) -> Vec<ControllerEvent> {
        if !delay_secs.is_finite() {
            return Vec::new();
        }
        let delay = (delay_secs.clamp(-MAX_SUBTITLE_DELAY_SECS, MAX_SUBTITLE_DELAY_SECS) * 1000.0)
            .round()
            / 1000.0;
        let _ = self.send_command(PlaybackCommand::SetSubtitleDelay(delay));
        self.state.snapshot.subtitle_delay = delay;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Subtitle delay {delay:+.1}s")),
        ]
    }

    pub fn adjust_subtitle_delay(&mut self, delta_secs: f64) -> Vec<ControllerEvent> {
        let target = self.state.snapshot.subtitle_delay + delta_secs;
        self.set_subtitle_delay(target)
    }

    pub fn adjust_subtitle_scale(&mut self, delta: f32) -> Vec<ControllerEvent> {
        if !delta.is_finite() {
            return Vec::new();
        }
        let scale = ((self.config.subtitles.scale + delta).clamp(0.5, 2.5) * 100.0).round() / 100.0;
        self.config.subtitles.scale = scale;
        self.state.snapshot.subtitle_scale = scale;
        let style = self.config.subtitles.clone();
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(style));
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Subtitle scale {:.0}%", scale * 100.0)),
        ]
    }

    pub fn reset_subtitle_scale(&mut self) -> Vec<ControllerEvent> {
        self.config.subtitles.scale = 1.0;
        self.state.snapshot.subtitle_scale = 1.0;
        let style = self.config.subtitles.clone();
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(style));
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd("Subtitle scale 100%".into()),
        ]
    }

    pub fn adjust_subtitle_pos(&mut self, delta: i32) -> Vec<ControllerEvent> {
        let pos = (i32::from(self.config.subtitles.pos) + delta).clamp(0, 100) as u8;
        self.config.subtitles.pos = pos;
        self.state.snapshot.subtitle_pos = pos;
        let style = self.config.subtitles.clone();
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(style));
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Subtitle position {pos}%")),
        ]
    }

    pub fn reset_subtitle_pos(&mut self) -> Vec<ControllerEvent> {
        self.config.subtitles.pos = 100;
        self.state.snapshot.subtitle_pos = 100;
        let style = self.config.subtitles.clone();
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(style));
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd("Subtitle position 100%".into()),
        ]
    }

    // ------------------------------------------------------------------
    // Chapters
    // ------------------------------------------------------------------

    pub fn jump_to_chapter(&mut self, index: usize) -> Vec<ControllerEvent> {
        let Some(chapter) = self.state.snapshot.chapters.get(index).cloned() else {
            return vec![ControllerEvent::Osd(
                if self.state.snapshot.chapters.is_empty() {
                    "No chapters".into()
                } else {
                    "Chapter not found".into()
                },
            )];
        };
        let _ = self.send_command(PlaybackCommand::SeekChapter(index));
        self.state.note_seek(chapter.start_secs);
        self.state.snapshot.current_chapter = Some(index);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!(
                "Chapter {}: {} ({})",
                index + 1,
                chapter.label(),
                format_duration(chapter.start_secs)
            )),
        ]
    }

    pub fn next_chapter(&mut self) -> Vec<ControllerEvent> {
        if self.state.snapshot.chapters.is_empty() {
            return vec![ControllerEvent::Osd("No chapters".into())];
        }
        let target = match self.state.snapshot.active_chapter_index() {
            Some(current) => current + 1,
            None => 0,
        };
        if target >= self.state.snapshot.chapters.len() {
            vec![ControllerEvent::Osd("Last chapter".into())]
        } else {
            self.jump_to_chapter(target)
        }
    }

    pub fn previous_chapter(&mut self) -> Vec<ControllerEvent> {
        if self.state.snapshot.chapters.is_empty() {
            return vec![ControllerEvent::Osd("No chapters".into())];
        }
        let target = match self.state.snapshot.active_chapter_index() {
            Some(0) => {
                return vec![ControllerEvent::Osd("First chapter".into())];
            }
            Some(current) => current - 1,
            None => 0,
        };
        self.jump_to_chapter(target)
    }

    // ------------------------------------------------------------------
    // A-B loop
    // ------------------------------------------------------------------

    fn ab_loop_message(a: Option<f64>, b: Option<f64>) -> String {
        match (a, b) {
            (None, None) => "A-B loop cleared".to_string(),
            (Some(a), None) => format!("A-B loop: A at {}", format_duration(a)),
            (Some(a), Some(b)) => {
                format!("A-B loop: {} – {}", format_duration(a), format_duration(b))
            }
            (None, Some(b)) => format!("A-B loop: B at {}", format_duration(b)),
        }
    }

    pub fn set_ab_loop(&mut self, a: Option<f64>, b: Option<f64>) -> Vec<ControllerEvent> {
        let duration = self.state.snapshot.duration;
        let normalize = |value: Option<f64>| {
            value.filter(|value| value.is_finite()).map(|value| {
                let value = value.max(0.0);
                if duration > 0.0 {
                    value.min(duration)
                } else {
                    value
                }
            })
        };
        let mut a = normalize(a);
        let mut b = normalize(b);
        if let (Some(a_value), Some(b_value)) = (a, b)
            && b_value < a_value
        {
            a = Some(b_value);
            b = Some(a_value);
        }
        let _ = self.send_command(PlaybackCommand::SetAbLoop { a, b });
        self.state.snapshot.ab_loop_a = a;
        self.state.snapshot.ab_loop_b = b;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(Self::ab_loop_message(a, b)),
        ]
    }

    pub fn cycle_ab_loop(&mut self) -> Vec<ControllerEvent> {
        let a = self.state.snapshot.ab_loop_a;
        let b = self.state.snapshot.ab_loop_b;
        let position = self.state.snapshot.position;
        match (a, b) {
            (None, None) => self.set_ab_loop(Some(position), None),
            (Some(a_value), None) => {
                if position < a_value {
                    self.set_ab_loop(Some(position), Some(a_value))
                } else {
                    self.set_ab_loop(Some(a_value), Some(position))
                }
            }
            _ => self.set_ab_loop(None, None),
        }
    }

    pub fn clear_ab_loop(&mut self) -> Vec<ControllerEvent> {
        self.set_ab_loop(None, None)
    }

    // ------------------------------------------------------------------
    // Timestamp bookmarks & seek thumbnails preference
    // ------------------------------------------------------------------

    fn bookmark_message(bookmark: &Bookmark) -> String {
        let label = bookmark.label.trim();
        if label.is_empty() {
            format!("Bookmark at {}", format_duration(bookmark.position_secs))
        } else {
            format!("{label} ({})", format_duration(bookmark.position_secs))
        }
    }

    fn auto_bookmark_label(&self, position: f64) -> String {
        if let Some(index) = self.state.snapshot.active_chapter_index()
            && let Some(chapter) = self.state.snapshot.chapters.get(index)
            && !chapter.title.trim().is_empty()
        {
            return chapter.title.trim().to_string();
        }
        format!("Bookmark at {}", format_duration(position))
    }

    pub fn add_bookmark(&mut self, label: Option<String>) -> Vec<ControllerEvent> {
        let Some(source) = self.state.snapshot.source.clone() else {
            return vec![ControllerEvent::Osd("No media loaded".into())];
        };
        let duration = self.state.snapshot.duration;
        let mut position = self.state.snapshot.position;
        if !position.is_finite() {
            position = 0.0;
        }
        position = position.max(0.0);
        if duration > 0.0 {
            position = position.min(duration);
        }
        let label = label
            .map(|label| label.trim().to_string())
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| self.auto_bookmark_label(position));
        let uri = source.storage_uri();
        match self.db.add_bookmark(&uri, position, &label) {
            Ok(bookmark) => {
                self.refresh_bookmarks();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd(format!(
                        "Bookmark added: {}",
                        Self::bookmark_message(&bookmark)
                    )),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(format!(
                "Failed to add bookmark: {err}"
            ))],
        }
    }

    pub fn jump_to_bookmark(&mut self, id: i64) -> Vec<ControllerEvent> {
        let Some(bookmark) = self
            .state
            .snapshot
            .bookmarks
            .iter()
            .find(|bookmark| bookmark.id == id)
            .cloned()
        else {
            return vec![ControllerEvent::Osd("Bookmark not found".into())];
        };
        if self.state.snapshot.source.is_none() {
            return vec![ControllerEvent::Osd("No media loaded".into())];
        }
        let duration = self.state.snapshot.duration;
        let mut target = bookmark.position_secs.max(0.0);
        if duration > 0.0 {
            target = target.min(duration);
        }
        let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
        self.state.note_seek(target);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Bookmark: {}", Self::bookmark_message(&bookmark))),
        ]
    }

    pub fn rename_bookmark(&mut self, id: i64, label: impl Into<String>) -> Vec<ControllerEvent> {
        let label = label.into().trim().to_string();
        if label.is_empty() {
            return vec![ControllerEvent::Osd(
                "Bookmark label cannot be empty".into(),
            )];
        }
        match self.db.rename_bookmark(id, &label) {
            Ok(()) => {
                self.refresh_bookmarks();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd("Bookmark renamed".into()),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(format!(
                "Failed to rename bookmark: {err}"
            ))],
        }
    }

    pub fn delete_bookmark(&mut self, id: i64) -> Vec<ControllerEvent> {
        match self.db.delete_bookmark(id) {
            Ok(()) => {
                self.refresh_bookmarks();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd("Bookmark deleted".into()),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(format!(
                "Failed to delete bookmark: {err}"
            ))],
        }
    }

    pub fn set_seek_thumbnails(&mut self, enabled: bool) -> Vec<ControllerEvent> {
        self.config.seek_thumbnails = enabled;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!(
                "Seek-bar thumbnails {}",
                if enabled { "on" } else { "off" }
            )),
        ]
    }

    // ------------------------------------------------------------------
    // Screenshots
    // ------------------------------------------------------------------

    pub fn take_screenshot(&mut self, mode: ScreenshotMode) -> Vec<ControllerEvent> {
        if self.state.snapshot.source.is_none() {
            return vec![ControllerEvent::Osd("No media loaded".into())];
        }
        let title = if self.state.snapshot.title.trim().is_empty() {
            "screenshot".to_string()
        } else {
            self.state.snapshot.title.clone()
        };
        let path = next_screenshot_path(&self.config.screenshots, &title);
        let _ = self.send_command(PlaybackCommand::TakeScreenshot { path, mode });
        vec![ControllerEvent::StateChanged]
    }

    // ------------------------------------------------------------------
    // Frame stepping
    // ------------------------------------------------------------------

    pub fn frame_step_forward(&mut self) -> Vec<ControllerEvent> {
        if !self.state.snapshot.has_video {
            return vec![ControllerEvent::Osd("No video loaded".into())];
        }
        let _ = self.send_command(PlaybackCommand::FrameStepForward);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd("Frame +1".into()),
        ]
    }

    pub fn frame_step_backward(&mut self) -> Vec<ControllerEvent> {
        if !self.state.snapshot.has_video {
            return vec![ControllerEvent::Osd("No video loaded".into())];
        }
        let _ = self.send_command(PlaybackCommand::FrameStepBackward);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd("Frame -1".into()),
        ]
    }

    // ------------------------------------------------------------------
    // Video transform and color adjustments
    // ------------------------------------------------------------------

    fn apply_video_transform(
        &mut self,
        transform: VideoTransform,
        message: String,
    ) -> Vec<ControllerEvent> {
        let transform = transform.clamped();
        let _ = self.send_command(PlaybackCommand::SetVideoTransform(transform));
        self.state.snapshot.video_transform = transform;
        vec![ControllerEvent::StateChanged, ControllerEvent::Osd(message)]
    }

    pub fn set_video_transform(&mut self, transform: VideoTransform) -> Vec<ControllerEvent> {
        self.apply_video_transform(transform, "Video transform updated".to_string())
    }

    pub fn rotate_video(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.rotation = transform.rotation.next();
        let osd = format!("Rotation {}", transform.rotation.label());
        self.apply_video_transform(transform, osd)
    }

    pub fn set_video_rotation(&mut self, rotation: VideoRotation) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.rotation = rotation;
        let osd = format!("Rotation {}", rotation.label());
        self.apply_video_transform(transform, osd)
    }

    pub fn toggle_flip_horizontal(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.flip_h = !transform.flip_h;
        let osd = format!(
            "Flip horizontal {}",
            if transform.flip_h { "on" } else { "off" }
        );
        self.apply_video_transform(transform, osd)
    }

    pub fn toggle_flip_vertical(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.flip_v = !transform.flip_v;
        let osd = format!(
            "Flip vertical {}",
            if transform.flip_v { "on" } else { "off" }
        );
        self.apply_video_transform(transform, osd)
    }

    pub fn set_aspect_ratio(&mut self, aspect: AspectRatio) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.aspect = aspect;
        let osd = format!("Aspect ratio {}", aspect.label());
        self.apply_video_transform(transform, osd)
    }

    pub fn reset_video_transform(&mut self) -> Vec<ControllerEvent> {
        self.apply_video_transform(
            VideoTransform::default(),
            "Video transform reset".to_string(),
        )
    }

    pub fn adjust_video_zoom(&mut self, delta: f64) -> Vec<ControllerEvent> {
        if !delta.is_finite() {
            return Vec::new();
        }
        let mut transform = self.state.snapshot.video_transform;
        transform.zoom = clamp_video_zoom(transform.zoom + delta);
        let osd = format!("Zoom {}%", transform.zoom_percent());
        self.apply_video_transform(transform, osd)
    }

    pub fn reset_video_zoom(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.zoom = 0.0;
        self.apply_video_transform(transform, "Zoom 100%".to_string())
    }

    pub fn adjust_video_pan(&mut self, dx: f64, dy: f64) -> Vec<ControllerEvent> {
        if !dx.is_finite() || !dy.is_finite() {
            return Vec::new();
        }
        let mut transform = self.state.snapshot.video_transform;
        transform.pan_x = clamp_video_pan(transform.pan_x + dx);
        transform.pan_y = clamp_video_pan(transform.pan_y + dy);
        let osd = format!(
            "Pan {:+.0}%, {:+.0}%",
            transform.pan_x * 100.0,
            transform.pan_y * 100.0
        );
        self.apply_video_transform(transform, osd)
    }

    pub fn reset_video_pan(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.pan_x = 0.0;
        transform.pan_y = 0.0;
        self.apply_video_transform(transform, "Pan centered".to_string())
    }

    pub fn set_deinterlace(&mut self, mode: DeinterlaceMode) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetDeinterlace(mode));
        self.state.snapshot.deinterlace = mode;
        self.config.video.deinterlace = mode;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Deinterlace: {}", mode.label())),
        ]
    }

    pub fn cycle_deinterlace(&mut self) -> Vec<ControllerEvent> {
        let next = self.state.snapshot.deinterlace.next();
        self.set_deinterlace(next)
    }

    pub fn set_tone_mapping(&mut self, mode: ToneMappingMode) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetToneMapping(mode));
        self.state.snapshot.tone_mapping = mode;
        self.config.video.tone_mapping = mode;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("HDR tone mapping: {}", mode.label())),
        ]
    }

    fn apply_video_adjustments(
        &mut self,
        adjustments: VideoAdjustments,
        message: String,
    ) -> Vec<ControllerEvent> {
        let adjustments = adjustments.clamped();
        let _ = self.send_command(PlaybackCommand::SetVideoAdjustments(adjustments));
        self.state.snapshot.video_adjustments = adjustments;
        vec![ControllerEvent::StateChanged, ControllerEvent::Osd(message)]
    }

    pub fn set_video_adjustments(&mut self, adjustments: VideoAdjustments) -> Vec<ControllerEvent> {
        self.apply_video_adjustments(adjustments, "Color adjustments updated".to_string())
    }

    pub fn adjust_video_brightness(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.brightness = clamp_video_adjustment(adjustments.brightness + delta);
        let message = format!("Brightness {:+.0}", adjustments.brightness);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn adjust_video_contrast(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.contrast = clamp_video_adjustment(adjustments.contrast + delta);
        let message = format!("Contrast {:+.0}", adjustments.contrast);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn adjust_video_saturation(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.saturation = clamp_video_adjustment(adjustments.saturation + delta);
        let message = format!("Saturation {:+.0}", adjustments.saturation);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn adjust_video_gamma(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.gamma = clamp_video_adjustment(adjustments.gamma + delta);
        let message = format!("Gamma {:+.0}", adjustments.gamma);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn adjust_video_hue(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.hue = clamp_video_adjustment(adjustments.hue + delta);
        let message = format!("Hue {:+.0}", adjustments.hue);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn reset_video_adjustments(&mut self) -> Vec<ControllerEvent> {
        self.apply_video_adjustments(
            VideoAdjustments::default(),
            "Color adjustments reset".to_string(),
        )
    }

    // ------------------------------------------------------------------
    // Audio delay and equalizer
    // ------------------------------------------------------------------

    pub fn set_audio_delay(&mut self, delay_secs: f64) -> Vec<ControllerEvent> {
        if !delay_secs.is_finite() {
            return Vec::new();
        }
        let delay = clamp_audio_delay(delay_secs);
        let _ = self.send_command(PlaybackCommand::SetAudioDelay(delay));
        self.state.snapshot.audio_delay = delay;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Audio delay {delay:+.2}s")),
        ]
    }

    pub fn adjust_audio_delay(&mut self, delta_secs: f64) -> Vec<ControllerEvent> {
        if !delta_secs.is_finite() {
            return Vec::new();
        }
        let target = ((self.state.snapshot.audio_delay + delta_secs) * 100.0).round() / 100.0;
        self.set_audio_delay(target)
    }

    pub fn reset_audio_delay(&mut self) -> Vec<ControllerEvent> {
        self.set_audio_delay(0.0)
    }

    fn eq_message(eq: &AudioEqualizer) -> String {
        if !eq.enabled {
            "Equalizer off".to_string()
        } else if eq.preset == AudioEqPreset::Custom {
            "Equalizer: Custom".to_string()
        } else {
            format!("Equalizer: {}", eq.preset.label())
        }
    }

    pub fn set_audio_equalizer(&mut self, eq: AudioEqualizer) -> Vec<ControllerEvent> {
        let eq = eq.clamped();
        let _ = self.send_command(PlaybackCommand::SetAudioEqualizer(eq));
        self.state.snapshot.audio_eq = eq;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(Self::eq_message(&eq)),
        ]
    }

    pub fn toggle_audio_equalizer(&mut self) -> Vec<ControllerEvent> {
        let mut eq = self.state.snapshot.audio_eq;
        eq.enabled = !eq.enabled;
        self.set_audio_equalizer(eq)
    }

    pub fn set_audio_eq_preset(&mut self, preset: AudioEqPreset) -> Vec<ControllerEvent> {
        let eq = self.state.snapshot.audio_eq.with_preset(preset);
        self.set_audio_equalizer(eq)
    }

    pub fn adjust_audio_eq_band(&mut self, band: usize, delta: f32) -> Vec<ControllerEvent> {
        let mut eq = self.state.snapshot.audio_eq;
        let Some(current) = eq.bands.get(band).copied() else {
            return Vec::new();
        };
        eq = eq.with_band(band, current + delta);
        self.set_audio_equalizer(eq)
    }

    pub fn reset_audio_equalizer(&mut self) -> Vec<ControllerEvent> {
        self.set_audio_equalizer(AudioEqualizer::default())
    }

    pub fn set_audio_device(&mut self, name: impl Into<String>) -> Vec<ControllerEvent> {
        let name = name.into().trim().to_string();
        let target = if name.is_empty() {
            "auto".to_string()
        } else {
            name
        };
        let _ = self.send_command(PlaybackCommand::SetAudioDevice(target.clone()));
        self.state.snapshot.active_audio_device = target.clone();
        self.config.audio.output_device = if target.eq_ignore_ascii_case("auto") {
            None
        } else {
            Some(target.clone())
        };
        self.persist_config_best_effort();
        let label = self
            .state
            .snapshot
            .audio_devices
            .iter()
            .find(|dev| dev.name == target)
            .map(|dev| {
                if dev.description.trim().is_empty() {
                    dev.name.clone()
                } else {
                    dev.description.clone()
                }
            })
            .unwrap_or(target);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Audio device: {label}")),
        ]
    }

    pub fn refresh_audio_devices(&mut self) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::RefreshAudioDevices);
        Vec::new()
    }

    pub fn set_audio_normalization(&mut self, mode: AudioNormalization) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetAudioNormalization(mode));
        self.state.snapshot.audio_normalization = mode;
        self.config.audio.normalization = mode;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Loudness normalization: {}", mode.label())),
        ]
    }

    // ------------------------------------------------------------------
    // Sleep timer
    // ------------------------------------------------------------------

    pub fn set_sleep_timer(
        &mut self,
        mode: SleepTimerMode,
        action: SleepTimerAction,
    ) -> Vec<ControllerEvent> {
        let mode = match mode {
            SleepTimerMode::Duration { remaining_secs: 0 } => SleepTimerMode::Off,
            other => other,
        };
        self.state.snapshot.sleep_timer = SleepTimerSnapshot { mode, action };
        let message = match mode {
            SleepTimerMode::Off => "Sleep timer off".to_string(),
            SleepTimerMode::EndOfFile => "Sleep timer: End of file".to_string(),
            SleepTimerMode::Duration { remaining_secs } => {
                format!("Sleep timer: {}", format_duration(remaining_secs as f64))
            }
        };
        vec![ControllerEvent::StateChanged, ControllerEvent::Osd(message)]
    }

    pub fn extend_sleep_timer(&mut self, extra_secs: u64) -> Vec<ControllerEvent> {
        if extra_secs == 0 {
            return Vec::new();
        }
        let next_secs = match self.state.snapshot.sleep_timer.mode {
            SleepTimerMode::Duration { remaining_secs } => {
                remaining_secs.saturating_add(extra_secs)
            }
            SleepTimerMode::Off | SleepTimerMode::EndOfFile => extra_secs,
        };
        self.state.snapshot.sleep_timer.mode = SleepTimerMode::Duration {
            remaining_secs: next_secs,
        };
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!(
                "Sleep timer: {}",
                format_duration(next_secs as f64)
            )),
        ]
    }

    pub fn cancel_sleep_timer(&mut self) -> Vec<ControllerEvent> {
        if !self.state.snapshot.sleep_timer.is_active() {
            return Vec::new();
        }
        self.state.snapshot.sleep_timer.mode = SleepTimerMode::Off;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd("Sleep timer cancelled".into()),
        ]
    }

    /// Advance the active duration sleep timer by `elapsed_secs`.
    /// Returns `(events, should_quit)`.
    pub fn tick_sleep_timer(&mut self, elapsed_secs: u64) -> (Vec<ControllerEvent>, bool) {
        if elapsed_secs == 0 {
            return (Vec::new(), false);
        }
        let SleepTimerMode::Duration { remaining_secs } = self.state.snapshot.sleep_timer.mode
        else {
            return (Vec::new(), false);
        };
        if elapsed_secs >= remaining_secs {
            let action = self.state.snapshot.sleep_timer.action;
            self.state.snapshot.sleep_timer.mode = SleepTimerMode::Off;
            match action {
                SleepTimerAction::Pause => {
                    let mut events = self.pause();
                    if !events.contains(&ControllerEvent::StateChanged) {
                        events.push(ControllerEvent::StateChanged);
                    }
                    events.push(ControllerEvent::Osd(
                        "Sleep timer finished: playback paused".into(),
                    ));
                    (events, false)
                }
                SleepTimerAction::Quit => (
                    vec![
                        ControllerEvent::StateChanged,
                        ControllerEvent::Osd("Sleep timer finished: quitting".into()),
                        ControllerEvent::SleepTimerTriggeredQuit,
                    ],
                    true,
                ),
            }
        } else {
            self.state.snapshot.sleep_timer.mode = SleepTimerMode::Duration {
                remaining_secs: remaining_secs - elapsed_secs,
            };
            (vec![ControllerEvent::StateChanged], false)
        }
    }

    // ------------------------------------------------------------------
    // Playback insights & watch stats
    // ------------------------------------------------------------------

    /// Aggregate playback and library statistics plus the Top 5 most played items.
    pub fn playback_stats(&self) -> PlaybackStatsSummary {
        match self.db.playback_stats(5) {
            Ok(summary) => summary,
            Err(err) => {
                tracing::warn!(%err, "failed to load playback statistics");
                PlaybackStatsSummary::default()
            }
        }
    }

    /// Reset watch-time and play-count statistics while keeping resume entries.
    pub fn reset_watch_stats(&mut self) -> Vec<ControllerEvent> {
        self.state.pending_watch_secs = 0.0;
        match self.db.reset_watch_stats() {
            Ok(()) => vec![
                ControllerEvent::HistoryChanged,
                ControllerEvent::Osd("Watch statistics reset".into()),
            ],
            Err(err) => {
                tracing::warn!(%err, "failed to reset watch statistics");
                vec![ControllerEvent::Osd(format!(
                    "Failed to reset statistics: {err}"
                ))]
            }
        }
    }

    pub fn set_hwdec(&mut self, mode: HwDecMode) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetHwDecMode(mode));
        self.state.snapshot.hwdec_requested = mode;
        self.config.hwdec = mode;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(format!("Hardware decoding: {mode}")),
        ]
    }

    /// Validate, persist and live-apply a full configuration from the
    /// settings panel.
    pub fn update_config(&mut self, mut next: Config) -> Result<Vec<ControllerEvent>, CoreError> {
        next.validate();
        if let Some(path) = &self.config_path {
            next.save_to(path)?;
        }
        let _ = self.send_command(PlaybackCommand::SetHwDecMode(next.hwdec));
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(next.subtitles.clone()));
        let _ = self.send_command(PlaybackCommand::SetVolume(next.volume));
        let _ = self.send_command(PlaybackCommand::SetSpeed(next.speed));
        let _ = self.send_command(PlaybackCommand::SetDeinterlace(next.video.deinterlace));
        let _ = self.send_command(PlaybackCommand::SetToneMapping(next.video.tone_mapping));
        let _ = self.send_command(PlaybackCommand::SetAudioNormalization(
            next.audio.normalization,
        ));
        let _ = self.send_command(PlaybackCommand::UpdateNetworkConfig(next.network.clone()));
        self.state.snapshot.volume = next.volume;
        self.state.snapshot.speed = next.speed;
        self.state.snapshot.subtitle_scale = next.subtitles.scale;
        self.state.snapshot.subtitle_pos = next.subtitles.pos;
        self.state.snapshot.deinterlace = next.video.deinterlace;
        self.state.snapshot.tone_mapping = next.video.tone_mapping;
        self.state.snapshot.audio_normalization = next.audio.normalization;
        self.state.snapshot.hwdec_requested = next.hwdec;
        self.state
            .playlist
            .set_repeat_mode(next.default_repeat_mode);
        self.state.snapshot.repeat_mode = next.default_repeat_mode;
        self.config = next;
        Ok(vec![
            ControllerEvent::StateChanged,
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd("Settings saved".into()),
        ])
    }

    /// Validate, persist and live-apply network/streaming preferences.
    pub fn update_network_config(
        &mut self,
        mut network: NetworkConfig,
    ) -> Result<Vec<ControllerEvent>, CoreError> {
        network.validate();
        let mut next = self.config.clone();
        next.network = network.clone();
        if let Some(path) = &self.config_path {
            next.save_to(path)?;
        }
        let _ = self.send_command(PlaybackCommand::UpdateNetworkConfig(network));
        self.config = next;
        Ok(vec![ControllerEvent::Osd("Network settings saved".into())])
    }

    /// Validate and persist interface appearance preferences.
    pub fn update_appearance_config(
        &mut self,
        mut appearance: AppearanceConfig,
    ) -> Result<Vec<ControllerEvent>, CoreError> {
        appearance.validate();
        let mut next = self.config.clone();
        next.appearance = appearance;
        if let Some(path) = &self.config_path {
            next.save_to(path)?;
        }
        self.config = next;
        Ok(vec![ControllerEvent::Osd(
            "Appearance settings saved".into(),
        )])
    }

    // ------------------------------------------------------------------
    // Favorites, local library and global search
    // ------------------------------------------------------------------

    fn snapshot_media_kind(&self) -> MediaKind {
        let snapshot = &self.state.snapshot;
        if let Some(metadata) = &snapshot.metadata {
            return if metadata.has_video {
                MediaKind::Video
            } else {
                MediaKind::Audio
            };
        }
        snapshot
            .source
            .as_ref()
            .and_then(|source| source.local_path())
            .and_then(classify_media_path)
            .unwrap_or(MediaKind::Video)
    }

    /// Toggle the favorite flag for the currently loaded media.
    pub fn toggle_current_favorite(&mut self) -> Vec<ControllerEvent> {
        let Some(source) = self.state.snapshot.source.clone() else {
            return vec![ControllerEvent::Osd("No media loaded".into())];
        };
        let uri = source.storage_uri();
        let title = if self.state.snapshot.title.trim().is_empty() {
            title_from_source(&source)
        } else {
            self.state.snapshot.title.clone()
        };
        let kind = self.snapshot_media_kind();
        self.toggle_favorite(&uri, &title, kind)
    }

    /// Toggle a favorite by URI, title and media kind.
    pub fn toggle_favorite(
        &mut self,
        uri: &str,
        title: &str,
        media_kind: MediaKind,
    ) -> Vec<ControllerEvent> {
        let title = if title.trim().is_empty() {
            MediaSource::from_storage_uri(uri).display_name()
        } else {
            title.trim().to_string()
        };
        match self.db.toggle_favorite(uri, &title, media_kind) {
            Ok(added) => {
                let current_uri = self
                    .state
                    .snapshot
                    .source
                    .as_ref()
                    .map(MediaSource::storage_uri);
                let mut events = vec![ControllerEvent::FavoritesChanged];
                if current_uri.as_deref() == Some(uri) {
                    self.state.snapshot.is_favorite = added;
                    events.push(ControllerEvent::StateChanged);
                }
                events.push(ControllerEvent::Osd(if added {
                    "Added to favorites".into()
                } else {
                    "Removed from favorites".into()
                }));
                events
            }
            Err(err) => {
                tracing::warn!(%err, "failed to toggle favorite");
                vec![ControllerEvent::Osd(format!(
                    "Failed to update favorites: {err}"
                ))]
            }
        }
    }

    /// Remove a favorite by URI.
    pub fn remove_favorite(&mut self, uri: &str) -> Vec<ControllerEvent> {
        match self.db.remove_favorite(uri) {
            Ok(removed) => {
                let current_uri = self
                    .state
                    .snapshot
                    .source
                    .as_ref()
                    .map(MediaSource::storage_uri);
                let mut events = vec![ControllerEvent::FavoritesChanged];
                if current_uri.as_deref() == Some(uri) {
                    self.state.snapshot.is_favorite = false;
                    events.push(ControllerEvent::StateChanged);
                }
                if removed {
                    events.push(ControllerEvent::Osd("Removed from favorites".into()));
                }
                events
            }
            Err(err) => {
                tracing::warn!(%err, "failed to remove favorite");
                vec![ControllerEvent::Osd(format!(
                    "Failed to update favorites: {err}"
                ))]
            }
        }
    }

    /// List favorites filtered by an optional search query.
    pub fn favorites(&self, query: &str) -> Vec<FavoriteEntry> {
        match self.db.list_favorites(query, 500) {
            Ok(entries) => entries,
            Err(err) => {
                tracing::warn!(%err, "failed to list favorites");
                Vec::new()
            }
        }
    }

    /// List monitored library folders with item counts.
    pub fn library_folders(&self) -> Vec<LibraryFolder> {
        match self.db.list_library_folders() {
            Ok(folders) => folders,
            Err(err) => {
                tracing::warn!(%err, "failed to list library folders");
                Vec::new()
            }
        }
    }

    /// Add a local folder to the library. The caller scans it asynchronously.
    pub fn add_library_folder(&mut self, path: impl AsRef<Path>) -> Vec<ControllerEvent> {
        let path =
            std::fs::canonicalize(path.as_ref()).unwrap_or_else(|_| path.as_ref().to_path_buf());
        if !path.is_dir() {
            return vec![ControllerEvent::Osd(format!(
                "Not a folder: {}",
                path.display()
            ))];
        }
        let path_string = path.to_string_lossy().into_owned();
        match self.db.add_library_folder(&path_string) {
            Ok(_) => vec![
                ControllerEvent::LibraryChanged,
                ControllerEvent::Osd("Library folder added".into()),
            ],
            Err(err) => {
                tracing::warn!(%err, "failed to add library folder");
                vec![ControllerEvent::Osd(format!(
                    "Failed to add library folder: {err}"
                ))]
            }
        }
    }

    /// Remove a monitored library folder and its indexed items.
    pub fn remove_library_folder(&mut self, id: i64) -> Vec<ControllerEvent> {
        match self.db.remove_library_folder(id) {
            Ok(removed) => {
                let mut events = vec![ControllerEvent::LibraryChanged];
                if removed {
                    events.push(ControllerEvent::Osd("Library folder removed".into()));
                }
                events
            }
            Err(err) => {
                tracing::warn!(%err, "failed to remove library folder");
                vec![ControllerEvent::Osd(format!(
                    "Failed to remove library folder: {err}"
                ))]
            }
        }
    }

    /// Fingerprints for incremental re-scans of a folder.
    pub fn folder_fingerprints(&self, id: i64) -> HashMap<String, ExistingMediaFingerprint> {
        match self.db.folder_fingerprints(id) {
            Ok(map) => map,
            Err(err) => {
                tracing::warn!(%err, "failed to load folder fingerprints");
                HashMap::new()
            }
        }
    }

    /// Apply a completed scan result to the library database.
    pub fn apply_library_scan(
        &mut self,
        folder_id: i64,
        items: Vec<ScannedMediaItem>,
    ) -> Vec<ControllerEvent> {
        let count = items.len();
        match self.db.sync_folder_items(folder_id, &items) {
            Ok(()) => vec![
                ControllerEvent::LibraryChanged,
                ControllerEvent::Osd(format!("Library scan complete: {count} items")),
            ],
            Err(err) => {
                tracing::warn!(%err, "failed to sync library scan");
                vec![ControllerEvent::Osd(format!(
                    "Failed to update library: {err}"
                ))]
            }
        }
    }

    /// List indexed library items filtered by kind and query.
    pub fn library_items(&self, kind: Option<MediaKind>, query: &str) -> Vec<LibraryItem> {
        match self.db.list_library_items(kind, query, 500) {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!(%err, "failed to list library items");
                Vec::new()
            }
        }
    }

    /// Search the active queue, library, favorites, history and saved playlists.
    pub fn global_search(&self, query: &str) -> Vec<GlobalSearchHit> {
        let query = query.trim();
        if query.is_empty() {
            return Vec::new();
        }
        let needle = query.to_lowercase();
        let matches = |value: &str| value.to_lowercase().contains(&needle);
        const LIMIT: usize = 10;
        let mut hits: Vec<GlobalSearchHit> = Vec::new();

        for item in self.state.playlist.items() {
            let display = item.source.display_name();
            if matches(&item.title) || matches(&display) {
                hits.push(GlobalSearchHit {
                    kind: GlobalSearchKind::Queue,
                    title: item.title.clone(),
                    uri: item.source.storage_uri(),
                    subtitle: display,
                    source: Some(item.source.clone()),
                    playlist_id: None,
                    media_kind: item.source.local_path().and_then(classify_media_path),
                    duration_secs: item.duration_secs,
                });
            }
            if hits
                .iter()
                .filter(|h| h.kind == GlobalSearchKind::Queue)
                .count()
                >= LIMIT
            {
                break;
            }
        }

        if let Ok(items) = self.db.list_library_items(None, query, LIMIT) {
            for item in items {
                let subtitle = item
                    .artist
                    .clone()
                    .or_else(|| item.album.clone())
                    .unwrap_or_else(|| match item.media_kind {
                        MediaKind::Video => "Video".to_string(),
                        MediaKind::Audio => "Audio".to_string(),
                    });
                hits.push(GlobalSearchHit {
                    kind: GlobalSearchKind::Library,
                    title: item.title.clone(),
                    uri: item.uri.clone(),
                    subtitle,
                    source: Some(item.source()),
                    playlist_id: None,
                    media_kind: Some(item.media_kind),
                    duration_secs: item.duration_secs,
                });
            }
        }

        if let Ok(favorites) = self.db.list_favorites(query, LIMIT) {
            for favorite in favorites {
                hits.push(GlobalSearchHit {
                    kind: GlobalSearchKind::Favorite,
                    title: favorite.title.clone(),
                    uri: favorite.uri.clone(),
                    subtitle: match favorite.media_kind {
                        MediaKind::Video => "Video".to_string(),
                        MediaKind::Audio => "Audio".to_string(),
                    },
                    source: Some(favorite.source()),
                    playlist_id: None,
                    media_kind: Some(favorite.media_kind),
                    duration_secs: None,
                });
            }
        }

        if let Ok((_, history)) = self.db.search_library_and_history(query, LIMIT) {
            for entry in history {
                let title = if entry.title.trim().is_empty() {
                    entry.source().display_name()
                } else {
                    entry.title.clone()
                };
                hits.push(GlobalSearchHit {
                    kind: GlobalSearchKind::History,
                    title,
                    uri: entry.uri.clone(),
                    subtitle: format!(
                        "{} / {}",
                        format_duration(entry.position_secs),
                        format_duration(entry.duration_secs)
                    ),
                    source: Some(entry.source()),
                    playlist_id: None,
                    media_kind: MediaSource::from_storage_uri(&entry.uri)
                        .local_path()
                        .and_then(classify_media_path),
                    duration_secs: (entry.duration_secs > 0.0).then_some(entry.duration_secs),
                });
            }
        }

        if let Ok(playlists) = self.db.list_playlists() {
            for playlist in playlists {
                if matches(&playlist.name) {
                    hits.push(GlobalSearchHit {
                        kind: GlobalSearchKind::SavedPlaylist,
                        title: playlist.name.clone(),
                        uri: String::new(),
                        subtitle: format!("{} items", playlist.item_count),
                        source: None,
                        playlist_id: Some(playlist.id),
                        media_kind: None,
                        duration_secs: None,
                    });
                }
            }
        }

        hits
    }

    pub fn resize_viewport(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        let _ = self.send_command(PlaybackCommand::ResizeViewport { width, height });
    }

    /// Record the last non-fullscreen logical window size for persistence.
    pub fn set_window_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 {
            return;
        }
        self.config.window_width = Some(width);
        self.config.window_height = Some(height);
    }

    // ------------------------------------------------------------------
    // Playlist operations
    // ------------------------------------------------------------------

    pub fn play_index(&mut self, index: usize) -> Vec<ControllerEvent> {
        if index >= self.state.playlist.len() {
            return Vec::new();
        }
        self.load_index(index, true)
    }

    pub fn next_track(&mut self) -> Vec<ControllerEvent> {
        match self.state.playlist.next_manual() {
            Some(index) => self.load_index(index, true),
            None => Vec::new(),
        }
    }

    pub fn previous_track(&mut self) -> Vec<ControllerEvent> {
        match self.state.playlist.previous_manual() {
            Some(index) => self.load_index(index, true),
            None => {
                // Already at the first item: restart it.
                if self.state.snapshot.source.is_some() {
                    self.seek_absolute(0.0)
                } else {
                    Vec::new()
                }
            }
        }
    }

    pub fn set_repeat_mode(&mut self, mode: RepeatMode) -> Vec<ControllerEvent> {
        self.state.playlist.set_repeat_mode(mode);
        self.state.snapshot.repeat_mode = mode;
        self.config.default_repeat_mode = mode;
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd(format!("Playback mode: {}", mode.label())),
        ]
    }

    pub fn cycle_repeat_mode(&mut self) -> Vec<ControllerEvent> {
        let mode = self.state.playlist.cycle_repeat_mode();
        self.state.snapshot.repeat_mode = mode;
        self.config.default_repeat_mode = mode;
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd(format!("Playback mode: {}", mode.label())),
        ]
    }

    pub fn remove_playlist_item(&mut self, index: usize) -> Vec<ControllerEvent> {
        let current = self.state.playlist.current_index();
        let removed_current = current == Some(index) && self.state.snapshot.source.is_some();
        if self.state.playlist.remove(index).is_none() {
            return Vec::new();
        }
        let mut events = vec![ControllerEvent::PlaylistChanged];
        if removed_current {
            match self.state.playlist.current_index() {
                Some(next_index) => events.extend(self.load_index(next_index, true)),
                None => {
                    if self.state.snapshot.source.is_some() {
                        self.flush_watch_time();
                        self.save_current_position();
                        let _ = self.send_command(PlaybackCommand::Stop);
                    }
                    self.reset_snapshot_to_idle();
                    events.push(ControllerEvent::StateChanged);
                }
            }
        } else if self.state.playlist.is_empty() {
            self.reset_snapshot_to_idle();
            events.push(ControllerEvent::StateChanged);
        }
        events
    }

    pub fn move_playlist_item(&mut self, from: usize, to: usize) -> Vec<ControllerEvent> {
        if self.state.playlist.move_item(from, to) {
            self.save_queue_best_effort();
            vec![ControllerEvent::PlaylistChanged]
        } else {
            Vec::new()
        }
    }

    pub fn clear_playlist(&mut self) -> Vec<ControllerEvent> {
        if self.state.playlist.is_empty() && self.state.snapshot.source.is_none() {
            return Vec::new();
        }
        if self.state.snapshot.source.is_some() {
            self.flush_watch_time();
            self.save_current_position();
            let _ = self.send_command(PlaybackCommand::Stop);
        }
        self.state.playlist.clear();
        self.reset_snapshot_to_idle();
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::StateChanged,
        ]
    }

    // ------------------------------------------------------------------
    // Saved user playlists
    // ------------------------------------------------------------------

    fn normalized_playlist_name(name: &str) -> Option<String> {
        let trimmed = name.trim();
        if trimmed.is_empty() || trimmed == SAVED_QUEUE_NAME {
            None
        } else {
            Some(trimmed.to_string())
        }
    }

    pub fn saved_playlists(&self) -> Vec<PlaylistRecord> {
        match self.db.list_playlists() {
            Ok(lists) => lists,
            Err(err) => {
                tracing::warn!(%err, "failed to list saved playlists");
                Vec::new()
            }
        }
    }

    pub fn saved_playlist_items(&self, playlist_id: i64) -> Vec<PlaylistItem> {
        match self.db.playlist_items(playlist_id) {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!(%err, "failed to load saved playlist items");
                Vec::new()
            }
        }
    }

    pub fn create_saved_playlist(&mut self, name: &str) -> Vec<ControllerEvent> {
        let Some(name) = Self::normalized_playlist_name(name) else {
            return vec![ControllerEvent::Osd("Invalid playlist name".into())];
        };
        match self.db.create_playlist(&name) {
            Ok(_) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(format!("Playlist created: {name}")),
            ],
            Err(err) => vec![ControllerEvent::Osd(format!(
                "Failed to create playlist: {err}"
            ))],
        }
    }

    pub fn save_queue_as_playlist(&mut self, name: &str) -> Vec<ControllerEvent> {
        let Some(name) = Self::normalized_playlist_name(name) else {
            return vec![ControllerEvent::Osd("Invalid playlist name".into())];
        };
        let playlist_id = match self.db.create_playlist(&name) {
            Ok(id) => id,
            Err(err) => {
                return vec![ControllerEvent::Osd(format!(
                    "Failed to create playlist: {err}"
                ))];
            }
        };
        let items = self.state.playlist.items().to_vec();
        if let Err(err) = self.db.replace_playlist_items(playlist_id, &items) {
            return vec![ControllerEvent::Osd(format!(
                "Failed to save playlist: {err}"
            ))];
        }
        vec![
            ControllerEvent::SavedPlaylistsChanged,
            ControllerEvent::Osd(format!("Saved playlist: {name}")),
        ]
    }

    pub fn add_current_to_playlist(&mut self, playlist_id: i64) -> Vec<ControllerEvent> {
        let snapshot = self.state.snapshot.clone();
        let Some(source) = snapshot.source.clone() else {
            return vec![ControllerEvent::Osd("Nothing is playing".into())];
        };
        let title = if snapshot.title.trim().is_empty() {
            title_from_source(&source)
        } else {
            snapshot.title.clone()
        };
        let item = PlaylistItem {
            source,
            title,
            duration_secs: (snapshot.duration > 0.0).then_some(snapshot.duration),
        };
        match self.db.add_playlist_item(playlist_id, &item) {
            Ok(()) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd("Added to playlist".into()),
            ],
            Err(err) => vec![ControllerEvent::Osd(format!(
                "Failed to update playlist: {err}"
            ))],
        }
    }

    pub fn load_saved_playlist(&mut self, playlist_id: i64) -> Vec<ControllerEvent> {
        let items = match self.db.playlist_items(playlist_id) {
            Ok(items) => items,
            Err(err) => {
                return vec![ControllerEvent::Osd(format!(
                    "Failed to load playlist: {err}"
                ))];
            }
        };
        if items.is_empty() {
            return vec![ControllerEvent::Osd("Playlist is empty".into())];
        }
        self.state.playlist.set_items(items);
        let mut events = self.load_index(0, true);
        events.push(ControllerEvent::Osd("Loaded playlist".into()));
        events
    }

    pub fn rename_saved_playlist(
        &mut self,
        playlist_id: i64,
        new_name: &str,
    ) -> Vec<ControllerEvent> {
        let Some(new_name) = Self::normalized_playlist_name(new_name) else {
            return vec![ControllerEvent::Osd("Invalid playlist name".into())];
        };
        match self.db.rename_playlist(playlist_id, &new_name) {
            Ok(true) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(format!("Renamed playlist to {new_name}")),
            ],
            Ok(false) => vec![ControllerEvent::Osd(
                "Playlist not found or name is reserved".into(),
            )],
            Err(err) => vec![ControllerEvent::Osd(format!(
                "Failed to rename playlist: {err}"
            ))],
        }
    }

    pub fn delete_saved_playlist(&mut self, playlist_id: i64) -> Vec<ControllerEvent> {
        match self.db.delete_playlist(playlist_id) {
            Ok(true) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd("Playlist deleted".into()),
            ],
            Ok(false) => vec![ControllerEvent::Osd("Playlist not found".into())],
            Err(err) => vec![ControllerEvent::Osd(format!(
                "Failed to delete playlist: {err}"
            ))],
        }
    }

    pub fn remove_saved_playlist_item(
        &mut self,
        playlist_id: i64,
        position: usize,
    ) -> Vec<ControllerEvent> {
        match self.db.remove_playlist_item(playlist_id, position) {
            Ok(true) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd("Removed from playlist".into()),
            ],
            Ok(false) => vec![ControllerEvent::Osd("Playlist item not found".into())],
            Err(err) => vec![ControllerEvent::Osd(format!(
                "Failed to update playlist: {err}"
            ))],
        }
    }

    // ------------------------------------------------------------------
    // URLs & M3U playlists
    // ------------------------------------------------------------------

    fn parse_url(raw_url: &str) -> Option<MediaSource> {
        let url = raw_url.trim();
        if url.is_empty() || url.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
            return None;
        }
        let (scheme, rest) = url.split_once("://")?;
        if scheme.is_empty()
            || rest.is_empty()
            || !scheme.starts_with(|ch: char| ch.is_ascii_alphabetic())
            || !scheme
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.'))
        {
            return None;
        }
        Some(MediaSource::Uri(url.to_string()))
    }

    pub fn open_url(&mut self, raw_url: &str, enqueue: bool) -> Vec<ControllerEvent> {
        let Some(source) = Self::parse_url(raw_url) else {
            let message = if raw_url.trim().is_empty() {
                "URL cannot be empty".to_string()
            } else {
                format!("Invalid URL: {}", raw_url.trim())
            };
            return vec![ControllerEvent::Osd(message)];
        };
        if enqueue {
            self.enqueue_sources(vec![source])
        } else {
            self.open_source(source)
        }
    }

    /// Load (or enqueue) already-resolved playlist items, preserving their
    /// titles and durations (used by the yt-dlp playlist resolver).
    pub fn open_resolved_items(
        &mut self,
        items: Vec<PlaylistItem>,
        enqueue: bool,
    ) -> Vec<ControllerEvent> {
        if items.is_empty() {
            return Vec::new();
        }
        if enqueue {
            let was_idle = self.state.playlist.is_empty()
                || (!self.state.snapshot.status.is_active()
                    && self.state.snapshot.source.is_none());
            let first_new = self.state.playlist.len();
            self.state.playlist.extend(items);
            let mut events = vec![ControllerEvent::PlaylistChanged];
            if was_idle {
                events.extend(self.load_index(first_new, true));
            } else {
                self.save_queue_best_effort();
            }
            events
        } else {
            self.state.playlist.set_items(items);
            self.load_index(0, true)
        }
    }

    pub fn import_m3u_file(&mut self, path: &Path, enqueue: bool) -> Vec<ControllerEvent> {
        let bytes = match std::fs::read(path) {
            Ok(bytes) => bytes,
            Err(err) => {
                return vec![ControllerEvent::Osd(format!(
                    "Failed to read playlist {}: {err}",
                    path.display()
                ))];
            }
        };
        let content = String::from_utf8_lossy(&bytes);
        let items = parse_m3u(&content, path.parent());
        if items.is_empty() {
            return vec![ControllerEvent::Osd(format!(
                "No entries found in {}",
                path.display()
            ))];
        }
        let count = items.len();
        let mut events = if enqueue {
            let was_idle = self.state.playlist.is_empty()
                || (!self.state.snapshot.status.is_active()
                    && self.state.snapshot.source.is_none());
            let first_new = self.state.playlist.len();
            self.state.playlist.extend(items);
            let mut events = vec![ControllerEvent::PlaylistChanged];
            if was_idle {
                events.extend(self.load_index(first_new, true));
            } else {
                self.save_queue_best_effort();
            }
            events
        } else {
            self.state.playlist.set_items(items);
            self.load_index(0, true)
        };
        events.push(ControllerEvent::Osd(format!(
            "Imported {count} playlist item{}",
            if count == 1 { "" } else { "s" }
        )));
        events
    }

    pub fn export_queue_to_m3u(&self, path: &Path) -> Result<(), CoreError> {
        let content = format_m3u(self.state.playlist.items());
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, content)?;
        Ok(())
    }

    // ------------------------------------------------------------------
    // History
    // ------------------------------------------------------------------

    pub fn delete_history(&mut self, uri: &str) -> Vec<ControllerEvent> {
        match self.db.delete_history(uri) {
            Ok(_) => vec![ControllerEvent::HistoryChanged],
            Err(err) => {
                tracing::warn!(%err, "failed to delete history entry");
                Vec::new()
            }
        }
    }

    pub fn clear_history(&mut self) -> Vec<ControllerEvent> {
        match self.db.clear_history() {
            Ok(()) => vec![ControllerEvent::HistoryChanged],
            Err(err) => {
                tracing::warn!(%err, "failed to clear history");
                Vec::new()
            }
        }
    }

    // ------------------------------------------------------------------
    // Backend event pump
    // ------------------------------------------------------------------

    /// Feed one backend event through the state machine, applying storage
    /// effects and auto-advance, and return UI notifications.
    pub fn handle_backend_event(&mut self, event: PlaybackEvent) -> Vec<ControllerEvent> {
        let is_media_loaded = matches!(event, PlaybackEvent::MediaLoaded(_));
        let effects = self.state.on_event(event);
        let mut events = Vec::new();
        for effect in effects {
            match effect {
                StateEffect::Changed => events.push(ControllerEvent::StateChanged),
                StateEffect::Osd(message) => events.push(ControllerEvent::Osd(message)),
                StateEffect::PersistPosition {
                    uri,
                    title,
                    position,
                    duration,
                    audio_track,
                    subtitle_track,
                    secondary_subtitle_track,
                } => {
                    if let Err(err) = self.db.save_position(
                        &uri,
                        &title,
                        position,
                        duration,
                        audio_track,
                        subtitle_track,
                        secondary_subtitle_track,
                    ) {
                        tracing::warn!(%err, "failed to persist playback position");
                    }
                    events.push(ControllerEvent::HistoryChanged);
                }
                StateEffect::RecordPlay {
                    uri,
                    title,
                    duration,
                } => {
                    if let Err(err) = self.db.record_play(&uri, &title, duration) {
                        tracing::warn!(%err, "failed to record playback history");
                    }
                    events.push(ControllerEvent::HistoryChanged);
                }
                StateEffect::RecordWatchTime {
                    uri,
                    title,
                    duration,
                    delta_secs,
                } => {
                    if let Err(err) = self.db.add_watch_time(&uri, &title, duration, delta_secs) {
                        tracing::warn!(%err, "failed to record playback watch time");
                    }
                    events.push(ControllerEvent::HistoryChanged);
                }
                StateEffect::AutoAdvance => {
                    if self.state.snapshot.sleep_timer.mode == SleepTimerMode::EndOfFile {
                        let action = self.state.snapshot.sleep_timer.action;
                        self.state.snapshot.sleep_timer.mode = SleepTimerMode::Off;
                        match action {
                            SleepTimerAction::Pause => {
                                let _ = self.send_command(PlaybackCommand::Pause);
                                events.push(ControllerEvent::StateChanged);
                                events.push(ControllerEvent::Osd(
                                    "Sleep timer: paused at end of file".into(),
                                ));
                            }
                            SleepTimerAction::Quit => {
                                events.push(ControllerEvent::StateChanged);
                                events.push(ControllerEvent::Osd(
                                    "Sleep timer: quitting at end of file".into(),
                                ));
                                events.push(ControllerEvent::SleepTimerTriggeredQuit);
                            }
                        }
                    } else {
                        events.extend(self.advance_after_end());
                    }
                }
            }
        }
        if is_media_loaded && let Some(restore) = self.pending_track_restore.take() {
            if let Some(audio) = restore.audio_track {
                let _ = self.send_command(PlaybackCommand::SetAudioTrack(Some(audio)));
            }
            if let Some(subtitle) = restore.subtitle_track {
                let _ = self.send_command(PlaybackCommand::SetSubtitleTrack(Some(subtitle)));
            }
            if let Some(secondary) = restore.secondary_subtitle_track
                && Some(secondary) != restore.subtitle_track
            {
                let _ =
                    self.send_command(PlaybackCommand::SetSecondarySubtitleTrack(Some(secondary)));
            }
        }
        if is_media_loaded && !self.pending_external_subtitles.is_empty() {
            let subtitles = std::mem::take(&mut self.pending_external_subtitles);
            for subtitle in subtitles {
                let _ = self.send_command(PlaybackCommand::AddExternalSubtitle(subtitle));
            }
        }
        events
    }

    // ------------------------------------------------------------------
    // Shutdown
    // ------------------------------------------------------------------

    /// Persist position and queue, then stop the backend. Idempotent.
    pub fn shutdown(&mut self) {
        if self.is_shutdown {
            return;
        }
        self.is_shutdown = true;
        if self.state.snapshot.source.is_some() && self.state.snapshot.status.is_active() {
            self.flush_watch_time();
            self.save_current_position();
        }
        self.save_queue_best_effort();
        if let Some(path) = &self.config_path
            && let Err(err) = self.config.save_to(path)
        {
            tracing::warn!(%err, path = %path.display(), "failed to persist config");
        }
        self.backend.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::backend::TrackType;
    use crate::playlist::PlaylistItem;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, Ordering};

    struct MockBackend {
        commands: crossbeam_channel::Sender<PlaybackCommand>,
        events: Receiver<PlaybackEvent>,
        shutdown: Arc<AtomicBool>,
    }

    impl PlaybackBackend for MockBackend {
        fn send_command(&self, cmd: PlaybackCommand) -> Result<(), CoreError> {
            self.commands
                .send(cmd)
                .map_err(|err| CoreError::Backend(err.to_string()))
        }

        fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
            self.events.clone()
        }

        fn shutdown(&self) {
            self.shutdown.store(true, Ordering::SeqCst);
        }
    }

    struct Harness {
        controller: PlaybackController,
        commands: Receiver<PlaybackCommand>,
        _event_tx: crossbeam_channel::Sender<PlaybackEvent>,
        shutdown: Arc<AtomicBool>,
    }

    impl Harness {
        fn new(config: Config) -> Self {
            let db = LibraryDb::open_in_memory().unwrap();
            Self::with_db(db, config)
        }

        fn with_db(db: LibraryDb, config: Config) -> Self {
            Self::with_db_and_config_path(db, config, None)
        }

        fn with_config_path(config: Config, path: PathBuf) -> Self {
            let db = LibraryDb::open_in_memory().unwrap();
            Self::with_db_and_config_path(db, config, Some(path))
        }

        fn with_db_and_config_path(
            db: LibraryDb,
            config: Config,
            config_path: Option<PathBuf>,
        ) -> Self {
            let (cmd_tx, commands) = crossbeam_channel::unbounded();
            let (event_tx, events) = crossbeam_channel::unbounded();
            let shutdown = Arc::new(AtomicBool::new(false));
            let backend = Arc::new(MockBackend {
                commands: cmd_tx,
                events: events.clone(),
                shutdown: shutdown.clone(),
            });
            let mut controller = PlaybackController::new(backend, db, config);
            if let Some(path) = config_path {
                controller = controller.with_config_path(path);
            }
            Self {
                controller,
                commands,
                _event_tx: event_tx,
                shutdown,
            }
        }

        fn take_command(&self) -> Option<PlaybackCommand> {
            self.commands.try_recv().ok()
        }

        fn drain_commands(&self) -> Vec<PlaybackCommand> {
            let mut out = Vec::new();
            while let Ok(cmd) = self.commands.try_recv() {
                out.push(cmd);
            }
            out
        }
    }

    fn config() -> Config {
        Config::default()
    }

    fn media_file(dir: &Path, name: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, b"dummy").unwrap();
        std::fs::canonicalize(&path).unwrap()
    }

    fn metadata(title: &str, duration: f64, has_video: bool) -> MediaMetadata {
        MediaMetadata {
            title: title.to_string(),
            duration_secs: duration,
            has_video,
            has_audio: true,
            ..MediaMetadata::default()
        }
    }

    fn sample_tracks() -> Vec<(TrackInfo, TrackInfo)> {
        vec![
            (
                TrackInfo {
                    id: 1,
                    track_type: TrackType::Audio,
                    title: Some("English 5.1".into()),
                    lang: Some("eng".into()),
                    codec: Some("aac".into()),
                    selected: true,
                    external: false,
                    default: true,
                },
                TrackInfo {
                    id: 10,
                    track_type: TrackType::Subtitle,
                    title: Some("English".into()),
                    lang: Some("eng".into()),
                    codec: Some("subrip".into()),
                    selected: false,
                    external: false,
                    default: false,
                },
            ),
            (
                TrackInfo {
                    id: 2,
                    track_type: TrackType::Audio,
                    title: Some("Chinese".into()),
                    lang: Some("chi".into()),
                    codec: Some("aac".into()),
                    selected: false,
                    external: false,
                    default: false,
                },
                TrackInfo {
                    id: 11,
                    track_type: TrackType::Subtitle,
                    title: Some("Chinese".into()),
                    lang: Some("chi".into()),
                    codec: Some("ass".into()),
                    selected: false,
                    external: true,
                    default: false,
                },
            ),
        ]
    }

    fn tracks_event() -> PlaybackEvent {
        let (audio, subtitle): (Vec<_>, Vec<_>) = sample_tracks().into_iter().unzip();
        PlaybackEvent::TracksUpdated { audio, subtitle }
    }

    // ------------------------------------------------------------------
    // Resume policy
    // ------------------------------------------------------------------

    #[test]
    fn resume_decision_boundaries() {
        // First 5 seconds are ignored.
        assert_eq!(resume_decision(0.0, 120.0), None);
        assert_eq!(resume_decision(4.99, 120.0), None);
        assert_eq!(resume_decision(5.0, 120.0), Some(5.0));
        // Last 10 seconds are ignored.
        assert_eq!(resume_decision(110.0, 120.0), Some(110.0));
        assert_eq!(resume_decision(110.01, 120.0), None);
        assert_eq!(resume_decision(119.0, 120.0), None);
        // Short clips can never satisfy both margins.
        assert_eq!(resume_decision(6.0, 14.0), None);
        assert_eq!(resume_decision(5.0, 15.0), Some(5.0));
        // Unknown duration: only the start margin applies.
        assert_eq!(resume_decision(30.0, 0.0), Some(30.0));
        // Invalid input.
        assert_eq!(resume_decision(f64::NAN, 100.0), None);
        assert_eq!(resume_decision(f64::INFINITY, 100.0), None);
    }

    #[test]
    fn speed_formatting() {
        assert_eq!(format_speed(1.0), "1.0x");
        assert_eq!(format_speed(0.5), "0.5x");
        assert_eq!(format_speed(1.25), "1.25x");
        assert_eq!(format_speed(4.0), "4.0x");
        assert_eq!(format_speed(1.33), "1.33x");
    }

    #[test]
    fn snapshot_badges() {
        let mut snapshot = PlayerSnapshot {
            hwdec_current: "vaapi".into(),
            ..PlayerSnapshot::default()
        };
        assert_eq!(snapshot.hwdec_badge(), "VA-API");
        snapshot.hwdec_current = "nvdec-copy".into();
        assert_eq!(snapshot.hwdec_badge(), "NVDEC");
        snapshot.hwdec_current = "no".into();
        assert_eq!(snapshot.hwdec_badge(), "SW");
        snapshot.hwdec_current = String::new();
        snapshot.hwdec_requested = HwDecMode::Vulkan;
        assert_eq!(snapshot.hwdec_badge(), "VULKAN");
    }

    // ------------------------------------------------------------------
    // State machine (pure)
    // ------------------------------------------------------------------

    #[test]
    fn position_updates_persist_every_five_seconds() {
        let mut state = PlayerState::new(&config());
        state
            .playlist_mut()
            .set_items(vec![PlaylistItem::new(MediaSource::Uri(
                "https://example.com/a.mp4".into(),
            ))]);
        state.begin_load(MediaSource::Uri("https://example.com/a.mp4".into()), None);
        let effects = state.on_event(PlaybackEvent::MediaLoaded(metadata("A", 60.0, true)));
        assert!(matches!(effects[0], StateEffect::RecordPlay { .. }));

        let mut persisted_at = Vec::new();
        for pos in [0.25, 1.0, 2.0, 4.99, 5.0, 8.0, 9.99, 10.0, 14.5] {
            let effects = state.on_event(PlaybackEvent::PositionChanged {
                position: pos,
                duration: 60.0,
            });
            for effect in effects {
                if let StateEffect::PersistPosition { position, .. } = effect {
                    persisted_at.push(position);
                }
            }
        }
        assert_eq!(persisted_at, vec![5.0, 10.0]);
        assert_eq!(state.snapshot().position, 14.5);
        assert_eq!(state.snapshot().duration, 60.0);
    }

    #[test]
    fn pause_and_eof_persist_position() {
        let mut state = PlayerState::new(&config());
        state.begin_load(MediaSource::Uri("https://x/y".into()), None);
        state.on_event(PlaybackEvent::MediaLoaded(metadata("Y", 100.0, true)));
        state.on_event(PlaybackEvent::PositionChanged {
            position: 42.0,
            duration: 100.0,
        });
        let effects = state.on_event(PlaybackEvent::StateChanged(PlaybackStatus::Paused));
        let persisted: Vec<f64> = effects
            .iter()
            .filter_map(|e| match e {
                StateEffect::PersistPosition { position, .. } => Some(*position),
                _ => None,
            })
            .collect();
        assert_eq!(persisted, vec![42.0]);

        // EOF resets the saved position to zero so the file restarts next time.
        let effects = state.on_event(PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        });
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, StateEffect::AutoAdvance))
        );
        let zero_persist = effects.iter().any(|e| {
            matches!(
                e,
                StateEffect::PersistPosition { position, .. } if *position == 0.0
            )
        });
        assert!(zero_persist);
        assert_eq!(state.snapshot().status, PlaybackStatus::Stopped);
    }

    #[test]
    fn non_eof_end_of_file_does_not_auto_advance() {
        let mut state = PlayerState::new(&config());
        for reason in [EofReason::Stopped, EofReason::Error, EofReason::Quit] {
            state.begin_load(MediaSource::Uri("https://x/y".into()), Some(30.0));
            state.on_event(PlaybackEvent::MediaLoaded(metadata("Y", 100.0, true)));
            let effects = state.on_event(PlaybackEvent::EndOfFile { reason });
            assert!(
                !effects
                    .iter()
                    .any(|e| matches!(e, StateEffect::AutoAdvance))
            );
            // Non-EOF reasons must not clobber the resume position with 0.
            assert!(
                !effects
                    .iter()
                    .any(|e| matches!(e, StateEffect::PersistPosition { .. }))
            );
            assert_eq!(state.snapshot().status, PlaybackStatus::Stopped);
            assert_eq!(state.snapshot().position, 30.0);
        }
    }

    #[test]
    fn tracks_updated_adopts_defaults_and_drops_missing_selection() {
        let mut state = PlayerState::new(&config());
        state.begin_load(MediaSource::Uri("https://x/y".into()), None);
        let (audio, subtitle): (Vec<_>, Vec<_>) = sample_tracks().into_iter().unzip();
        state.on_event(PlaybackEvent::TracksUpdated { audio, subtitle });
        assert_eq!(state.snapshot().active_audio_track, Some(1));
        assert_eq!(state.snapshot().active_subtitle_track, None);
        assert_eq!(state.snapshot().audio_tracks.len(), 2);

        // A selection that no longer exists in the list falls back to selected.
        state.snapshot.active_subtitle_track = Some(99);
        state.on_event(tracks_event());
        assert_eq!(state.snapshot().active_subtitle_track, None);
        state.snapshot.active_subtitle_track = Some(11);
        state.on_event(tracks_event());
        assert_eq!(state.snapshot().active_subtitle_track, Some(11));
    }

    #[test]
    fn error_event_records_message_and_stops() {
        let mut state = PlayerState::new(&config());
        state.begin_load(MediaSource::Uri("https://x/y".into()), None);
        let effects = state.on_event(PlaybackEvent::Error("boom".into()));
        assert_eq!(state.snapshot().status, PlaybackStatus::Stopped);
        assert_eq!(state.snapshot().last_error.as_deref(), Some("boom"));
        assert!(
            effects
                .iter()
                .any(|e| matches!(e, StateEffect::Osd(msg) if msg.contains("boom")))
        );
    }

    // ------------------------------------------------------------------
    // Controller behavior
    // ------------------------------------------------------------------

    #[test]
    fn open_source_scans_siblings_and_resumes() {
        let dir = tempfile::tempdir().unwrap();
        let a = media_file(dir.path(), "a.mp4");
        let b = media_file(dir.path(), "b.mkv");
        let c = media_file(dir.path(), "c.mp3");
        std::fs::write(dir.path().join("notes.txt"), b"x").unwrap();

        let db = LibraryDb::open_in_memory().unwrap();
        let b_uri = MediaSource::LocalPath(b.clone()).storage_uri();
        db.record_play(&b_uri, "b.mkv", 300.0).unwrap();
        db.save_position(&b_uri, "b.mkv", 42.0, 300.0, Some(2), Some(10), Some(11))
            .unwrap();

        let mut h = Harness::with_db(db, config());
        let events = h.controller.open_source(MediaSource::LocalPath(b.clone()));
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert_eq!(h.controller.playlist().len(), 3);
        assert_eq!(
            h.controller
                .playlist()
                .items()
                .iter()
                .map(|i| i.title.clone())
                .collect::<Vec<_>>(),
            vec!["a.mp4", "b.mkv", "c.mp3"]
        );
        assert_eq!(h.controller.playlist().current_index(), Some(1));
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Loading);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::LocalPath(b.clone()),
                start_position_secs: Some(42.0),
            })
        );

        // MediaLoaded -> OSD resume notice, play count increment, track restore.
        let events = h
            .controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("b.mkv", 300.0, true)));
        assert!(events.contains(&ControllerEvent::Osd("Resumed at 0:42".into())));
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
        assert_eq!(h.controller.snapshot().position, 42.0);
        let restore: Vec<_> = h.drain_commands();
        assert_eq!(
            restore,
            vec![
                PlaybackCommand::SetAudioTrack(Some(2)),
                PlaybackCommand::SetSubtitleTrack(Some(10)),
                PlaybackCommand::SetSecondarySubtitleTrack(Some(11)),
            ]
        );
        let resume = h.controller.db().get_resume(&b_uri).unwrap().unwrap();
        assert_eq!(resume.position_secs, 42.0);

        // Tracks event keeps the restored selections.
        h.controller.handle_backend_event(tracks_event());
        assert_eq!(h.controller.snapshot().active_audio_track, Some(2));
        assert_eq!(h.controller.snapshot().active_subtitle_track, Some(10));
        assert_eq!(
            h.controller.snapshot().active_secondary_subtitle_track,
            Some(11)
        );

        // Every 5 seconds the position is persisted.
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 46.9,
                duration: 300.0,
            });
        assert_eq!(
            h.controller.db().resume_position(&b_uri).unwrap(),
            Some(42.0)
        );
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 47.0,
                duration: 300.0,
            });
        assert_eq!(
            h.controller.db().resume_position(&b_uri).unwrap(),
            Some(47.0)
        );
        let _ = (a, c);
    }

    #[test]
    fn resume_is_ignored_near_start_and_end() {
        let dir = tempfile::tempdir().unwrap();
        let db = LibraryDb::open_in_memory().unwrap();
        let cases = [
            ("start.mp4", 4.0, 100.0),
            ("end.mp4", 95.0, 100.0),
            ("edge.mp4", 90.5, 100.0),
            ("middle.mp4", 50.0, 100.0),
        ];
        for (name, pos, dur) in cases {
            let path = dir.path().join(name);
            std::fs::write(&path, b"x").unwrap();
            let uri = MediaSource::LocalPath(path).storage_uri();
            db.save_position(&uri, name, pos, dur, None, None, None)
                .unwrap();
        }
        let mut h = Harness::with_db(db, config());
        let resolve = |h: &mut Harness, path: &Path| -> Option<f64> {
            let _ = h.drain_commands();
            h.controller
                .open_source(MediaSource::LocalPath(path.to_path_buf()));
            match h.take_command() {
                Some(PlaybackCommand::Load {
                    start_position_secs,
                    ..
                }) => start_position_secs,
                other => panic!("expected Load, got {other:?}"),
            }
        };
        for (name, expected) in [
            ("start.mp4", None),
            ("end.mp4", None),
            ("edge.mp4", None),
            ("middle.mp4", Some(50.0)),
        ] {
            assert_eq!(resolve(&mut h, &dir.path().join(name)), expected, "{name}");
        }

        // Resume disabled in config ignores saved positions entirely.
        let mut cfg = config();
        cfg.resume_playback = false;
        let mut h = Harness::with_db(LibraryDb::open_in_memory().unwrap(), cfg);
        let path = dir.path().join("middle.mp4");
        assert_eq!(resolve(&mut h, &path), None);
    }

    #[test]
    fn disabling_resume_ignores_existing_history() {
        let db = LibraryDb::open_in_memory().unwrap();
        let uri = MediaSource::Uri("https://example.com/movie.mkv".into()).storage_uri();
        db.save_position(&uri, "movie.mkv", 60.0, 200.0, None, None, None)
            .unwrap();
        let mut cfg = config();
        cfg.resume_playback = false;
        let mut h = Harness::with_db(db, cfg);
        h.controller
            .open_source(MediaSource::Uri("https://example.com/movie.mkv".into()));
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::Uri("https://example.com/movie.mkv".into()),
                start_position_secs: None,
            })
        );
    }

    #[test]
    fn auto_advance_repeat_all_wraps_and_repeat_one_replays() {
        let mut h = Harness::new(config());
        let sources = vec![
            MediaSource::Uri("https://x/1".into()),
            MediaSource::Uri("https://x/2".into()),
            MediaSource::Uri("https://x/3".into()),
        ];
        h.controller.load_playlist_and_play(sources.clone(), 2);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: sources[2].clone(),
                start_position_secs: None,
            })
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("3", 30.0, true)));

        // RepeatOff at the last item stops without loading anything else.
        let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        });
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
        assert!(h.take_command().is_none());
        assert!(events.contains(&ControllerEvent::StateChanged));

        // Switch to RepeatAll: EOF on the last item wraps to the first.
        let _ = h.controller.cycle_repeat_mode(); // Off -> RepeatAll
        assert_eq!(h.controller.snapshot().repeat_mode, RepeatMode::RepeatAll);
        h.controller.play_index(2);
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("3", 30.0, true)));
        let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        });
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: sources[0].clone(),
                start_position_secs: None,
            })
        );
        assert_eq!(h.controller.playlist().current_index(), Some(0));

        // RepeatOne repeats the current item from the beginning.
        let _ = h.controller.cycle_repeat_mode(); // -> RepeatOne
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 30.0, true)));
        h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        });
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: sources[0].clone(),
                start_position_secs: None,
            })
        );
        assert_eq!(h.controller.playlist().current_index(), Some(0));
    }

    #[test]
    fn manual_next_previous_and_wrap() {
        let mut h = Harness::new(config());
        let sources = vec![
            MediaSource::Uri("https://x/1".into()),
            MediaSource::Uri("https://x/2".into()),
            MediaSource::Uri("https://x/3".into()),
        ];
        h.controller.load_playlist_and_play(sources.clone(), 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 60.0, true)));
        let _ = h.drain_commands();

        h.controller.next_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: sources[1].clone(),
                start_position_secs: None,
            })
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("2", 60.0, true)));
        let _ = h.drain_commands();

        h.controller.previous_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: sources[0].clone(),
                start_position_secs: None,
            })
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 60.0, true)));
        let _ = h.drain_commands();

        // Previous at the first item restarts it.
        h.controller.previous_track();
        assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(0.0)));

        // RepeatAll wraps backwards from the first item to the last.
        h.controller.set_repeat_mode(RepeatMode::RepeatAll);
        h.controller.previous_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: sources[2].clone(),
                start_position_secs: None,
            })
        );
    }

    #[test]
    fn volume_speed_and_mute_commands_clamp() {
        let mut h = Harness::new(config());
        let events = h.controller.set_volume(180.0);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetVolume(150.0)));
        assert_eq!(h.controller.snapshot().volume, 150.0);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m == "Volume 150%"))
        );

        h.controller.adjust_volume(-15.0);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetVolume(135.0)));

        h.controller.set_volume(-10.0);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetVolume(0.0)));
        assert_eq!(h.controller.snapshot().volume, 0.0);

        h.controller.toggle_mute();
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetMute(true)));
        assert!(h.controller.snapshot().muted);
        h.controller.toggle_mute();
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetMute(false)));
        assert!(!h.controller.snapshot().muted);

        h.controller.set_speed(0.1);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetSpeed(0.25)));
        assert_eq!(h.controller.snapshot().speed, 0.25);
        h.controller.adjust_speed(0.25);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetSpeed(0.5)));
        let events = h.controller.set_speed(9.0);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetSpeed(4.0)));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m == "Speed 4.0x"))
        );
        h.controller.reset_speed();
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetSpeed(1.0)));
        assert_eq!(h.controller.snapshot().speed, 1.0);
    }

    #[test]
    fn track_cycling_for_audio_and_dual_subtitles() {
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 60.0, true)));
        h.controller.handle_backend_event(tracks_event());
        let _ = h.drain_commands();
        assert_eq!(h.controller.snapshot().active_audio_track, Some(1));

        // Audio cycle: 1 -> 2 -> Off -> 1.
        h.controller.cycle_audio_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetAudioTrack(Some(2)))
        );
        h.controller.cycle_audio_track();
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetAudioTrack(None)));
        h.controller.cycle_audio_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetAudioTrack(Some(1)))
        );

        // Subtitle cycle starts at the first track when currently off.
        h.controller.cycle_subtitle_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetSubtitleTrack(Some(10)))
        );
        assert_eq!(h.controller.snapshot().active_subtitle_track, Some(10));

        // Secondary subtitle skips the primary track: 11 only, then off.
        h.controller.cycle_secondary_subtitle_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetSecondarySubtitleTrack(Some(11)))
        );
        assert_eq!(
            h.controller.snapshot().active_secondary_subtitle_track,
            Some(11)
        );
        h.controller.cycle_secondary_subtitle_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetSecondarySubtitleTrack(None))
        );

        // Selecting the secondary as primary clears the secondary first.
        h.controller.set_secondary_subtitle_track(Some(11));
        let _ = h.drain_commands();
        h.controller.set_subtitle_track(Some(11));
        assert_eq!(
            h.drain_commands(),
            vec![
                PlaybackCommand::SetSecondarySubtitleTrack(None),
                PlaybackCommand::SetSubtitleTrack(Some(11)),
            ]
        );
        assert_eq!(h.controller.snapshot().active_subtitle_track, Some(11));
        assert_eq!(
            h.controller.snapshot().active_secondary_subtitle_track,
            None
        );

        // Cycling primary now skips the secondary (if any) and wraps through Off.
        h.controller.set_secondary_subtitle_track(Some(10));
        let _ = h.drain_commands();
        h.controller.cycle_subtitle_track();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetSubtitleTrack(None))
        );

        // Subtitle delay.
        h.controller.adjust_subtitle_delay(0.1);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetSubtitleDelay(0.1))
        );
        assert!((h.controller.snapshot().subtitle_delay - 0.1).abs() < 1e-9);
        h.controller.adjust_subtitle_delay(0.2);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetSubtitleDelay(0.3))
        );
        let events = h.controller.set_subtitle_delay(1000.0);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetSubtitleDelay(60.0))
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m == "Subtitle delay +60.0s"))
        );

        // External subtitle.
        h.controller
            .add_external_subtitle(PathBuf::from("/tmp/extra.srt"));
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::AddExternalSubtitle(PathBuf::from(
                "/tmp/extra.srt"
            )))
        );
    }

    #[test]
    fn pause_persists_position_and_resume_continues_from_there() {
        let db = LibraryDb::open_in_memory().unwrap();
        let mut h = Harness::with_db(db, config());
        let source = MediaSource::Uri("https://x/movie.mkv".into());
        h.controller.load_playlist_and_play(vec![source.clone()], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 37.5,
                duration: 100.0,
            });
        let events = h.controller.pause();
        assert!(events.contains(&ControllerEvent::HistoryChanged));
        assert_eq!(h.take_command(), Some(PlaybackCommand::Pause));
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);

        let uri = source.storage_uri();
        assert_eq!(h.controller.db().resume_position(&uri).unwrap(), Some(37.5));
        let history = h.controller.history(5);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].position_secs, 37.5);

        // Resume: reloading the same source starts at the stored position.
        h.controller.play_index(0);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: source.clone(),
                start_position_secs: Some(37.5),
            })
        );
        // play() on a paused player sends Play without reloading.
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
        let _ = h.drain_commands();
        h.controller.pause();
        let _ = h.drain_commands();
        let events = h.controller.play();
        assert_eq!(h.take_command(), Some(PlaybackCommand::Play));
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Playing);
        assert!(events.contains(&ControllerEvent::StateChanged));
    }

    #[test]
    fn seek_and_resize_and_hwdec_commands() {
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/v".into())], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("v", 100.0, true)));
        let _ = h.drain_commands();

        h.controller.seek_absolute(150.0);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(100.0)));
        h.controller.seek_relative(-30.0);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(70.0)));
        h.controller.seek_relative(-500.0);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(0.0)));
        h.controller.resize_viewport(1920, 1080);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::ResizeViewport {
                width: 1920,
                height: 1080
            })
        );
        h.controller.resize_viewport(0, 0);
        assert!(h.take_command().is_none());

        h.controller.set_hwdec(HwDecMode::NvDec);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetHwDecMode(HwDecMode::NvDec))
        );
        assert_eq!(h.controller.snapshot().hwdec_requested, HwDecMode::NvDec);

        h.controller
            .handle_backend_event(PlaybackEvent::StatsUpdated(MediaStats {
                hwdec_current: "vaapi".into(),
                video_codec: "h264".into(),
                fps: 59.94,
                dropped_frames: 2,
                ..MediaStats::default()
            }));
        assert_eq!(h.controller.snapshot().hwdec_current, "vaapi");
        assert_eq!(h.controller.snapshot().hwdec_badge(), "VA-API");
        assert_eq!(h.controller.snapshot().stats.dropped_frames, 2);
    }

    #[test]
    fn playlist_remove_move_and_clear() {
        let mut h = Harness::new(config());
        let sources = vec![
            MediaSource::Uri("https://x/1".into()),
            MediaSource::Uri("https://x/2".into()),
            MediaSource::Uri("https://x/3".into()),
        ];
        h.controller.load_playlist_and_play(sources.clone(), 1);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("2", 20.0, true)));
        let _ = h.drain_commands();

        // Removing the current item starts the next one.
        let events = h.controller.remove_playlist_item(1);
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert_eq!(h.controller.playlist().len(), 2);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: sources[2].clone(),
                start_position_secs: None,
            })
        );
        assert_eq!(h.controller.playlist().current_index(), Some(1));
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("3", 20.0, true)));
        let _ = h.drain_commands();

        // Removing a non-current item keeps playback untouched.
        h.controller.remove_playlist_item(0);
        assert!(h.take_command().is_none());
        assert_eq!(h.controller.snapshot().title, "3");
        assert_eq!(h.controller.playlist().len(), 1);

        // Removing the last playing item returns to idle.
        let events = h.controller.remove_playlist_item(0);
        assert!(h.controller.playlist().is_empty());
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Idle);
        assert_eq!(h.take_command(), Some(PlaybackCommand::Stop));
        assert!(events.contains(&ControllerEvent::StateChanged));
    }

    #[test]
    fn playlist_move_reorders_and_persists() {
        let mut h = Harness::new(config());
        let sources = vec![
            MediaSource::Uri("https://x/1".into()),
            MediaSource::Uri("https://x/2".into()),
            MediaSource::Uri("https://x/3".into()),
        ];
        h.controller.load_playlist_and_play(sources, 0);
        let _ = h
            .controller
            .enqueue_sources(vec![MediaSource::Uri("https://x/4".into())]);
        let events = h.controller.move_playlist_item(3, 0);
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        let titles: Vec<_> = h
            .controller
            .playlist()
            .items()
            .iter()
            .map(|item| item.title.clone())
            .collect();
        assert_eq!(titles, vec!["4", "1", "2", "3"]);
        assert_eq!(h.controller.playlist().current_index(), Some(1));
        assert!(h.controller.move_playlist_item(1, 99).is_empty());

        let events = h.controller.clear_playlist();
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert_eq!(h.controller.playlist().len(), 0);
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Idle);
    }

    #[test]
    fn enqueue_starts_when_idle_and_appends_when_playing() {
        let mut h = Harness::new(config());
        let events = h
            .controller
            .enqueue_sources(vec![MediaSource::Uri("https://x/1".into())]);
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::Uri("https://x/1".into()),
                start_position_secs: None,
            })
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 30.0, true)));
        let _ = h.drain_commands();

        let events = h.controller.enqueue_sources(vec![
            MediaSource::Uri("https://x/2".into()),
            MediaSource::Uri("https://x/3".into()),
        ]);
        assert_eq!(events, vec![ControllerEvent::PlaylistChanged]);
        assert!(h.take_command().is_none());
        assert_eq!(h.controller.playlist().len(), 3);
        assert_eq!(h.controller.playlist().current_index(), Some(0));

        // enqueue_and_play jumps straight to the new item.
        h.controller
            .enqueue_and_play(MediaSource::Uri("https://x/4".into()));
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::Uri("https://x/4".into()),
                start_position_secs: None,
            })
        );
        assert_eq!(h.controller.playlist().current_index(), Some(3));
    }

    #[test]
    fn open_directory_plays_first_media_file() {
        let dir = tempfile::tempdir().unwrap();
        let first = media_file(dir.path(), "a.mp4");
        media_file(dir.path(), "b.mkv");
        std::fs::write(dir.path().join("sub.srt"), b"x").unwrap();
        let mut h = Harness::new(config());
        h.controller
            .open_source(MediaSource::LocalPath(dir.path().to_path_buf()));
        assert_eq!(h.controller.playlist().len(), 2);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::LocalPath(first),
                start_position_secs: None,
            })
        );
    }

    #[test]
    fn open_empty_directory_reports_osd() {
        let dir = tempfile::tempdir().unwrap();
        let mut h = Harness::new(config());
        let events = h
            .controller
            .open_source(MediaSource::LocalPath(dir.path().to_path_buf()));
        assert_eq!(
            events,
            vec![ControllerEvent::Osd("No playable media found".into())]
        );
        assert!(h.take_command().is_none());
    }

    #[test]
    fn stop_persists_and_toggle_restarts_from_saved_position() {
        let mut h = Harness::new(config());
        let source = MediaSource::Uri("https://x/movie.mkv".into());
        h.controller.load_playlist_and_play(vec![source.clone()], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 25.0,
                duration: 100.0,
            });
        let _ = h.drain_commands();
        h.controller.stop();
        assert_eq!(h.take_command(), Some(PlaybackCommand::Stop));
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Stopped);
        assert_eq!(
            h.controller
                .db()
                .resume_position(&source.storage_uri())
                .unwrap(),
            Some(25.0)
        );

        // Toggle from Stopped reloads the current item and resumes at 0:25.
        h.controller.toggle_pause();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source,
                start_position_secs: Some(25.0),
            })
        );
    }

    #[test]
    fn backend_errors_are_reported_through_commands() {
        struct FailingBackend {
            events: Receiver<PlaybackEvent>,
        }
        impl PlaybackBackend for FailingBackend {
            fn send_command(&self, _cmd: PlaybackCommand) -> Result<(), CoreError> {
                Err(CoreError::Backend("engine unavailable".into()))
            }
            fn subscribe_events(&self) -> Receiver<PlaybackEvent> {
                self.events.clone()
            }
            fn shutdown(&self) {}
        }
        let (_tx, rx) = crossbeam_channel::unbounded();
        let backend = Arc::new(FailingBackend { events: rx });
        let db = LibraryDb::open_in_memory().unwrap();
        let mut controller = PlaybackController::new(backend, db, config());
        let events = controller.open_source(MediaSource::Uri("https://x/a".into()));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("engine unavailable")))
        );
        assert!(controller.snapshot().last_error.is_some());
    }

    #[test]
    fn snapshot_tracks_buffering_and_resets_it() {
        let mut state = PlayerState::new(&config());
        state.begin_load(MediaSource::Uri("https://x/stream".into()), None);
        state.on_event(PlaybackEvent::BufferingChanged {
            buffering: true,
            percent: Some(42),
        });
        assert!(state.snapshot().buffering);
        assert_eq!(state.snapshot().buffering_percent, Some(42));
        state.on_event(PlaybackEvent::BufferingChanged {
            buffering: true,
            percent: Some(77),
        });
        assert_eq!(state.snapshot().buffering_percent, Some(77));
        state.on_event(PlaybackEvent::BufferingChanged {
            buffering: false,
            percent: Some(100),
        });
        assert!(!state.snapshot().buffering);
        assert_eq!(state.snapshot().buffering_percent, None);

        state.on_event(PlaybackEvent::BufferingChanged {
            buffering: true,
            percent: Some(12),
        });
        state.begin_load(MediaSource::Uri("https://x/next".into()), None);
        assert!(!state.snapshot().buffering);
        assert_eq!(state.snapshot().buffering_percent, None);

        state.on_event(PlaybackEvent::BufferingChanged {
            buffering: true,
            percent: Some(30),
        });
        state.on_event(PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        });
        assert!(!state.snapshot().buffering);
        assert_eq!(state.snapshot().buffering_percent, None);

        // Default repeat mode initializes both playlist and snapshot.
        let mut configured = config();
        configured.default_repeat_mode = RepeatMode::Shuffle;
        let state = PlayerState::new(&configured);
        assert_eq!(state.playlist().repeat_mode(), RepeatMode::Shuffle);
        assert_eq!(state.snapshot().repeat_mode, RepeatMode::Shuffle);
    }

    #[test]
    fn update_config_persists_and_emits_live_commands() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let mut h = Harness::with_config_path(config(), config_path.clone());
        let next = Config {
            hwdec: HwDecMode::NvDec,
            volume: 55.0,
            speed: 1.5,
            default_repeat_mode: RepeatMode::RepeatAll,
            subtitles: crate::config::SubtitleConfig {
                font: "Maple Mono".into(),
                font_size: 48.0,
                secondary_font_size: 30.0,
                codepage: "utf-8".into(),
                delay_step: 0.25,
                auto_load: false,
                ..crate::config::SubtitleConfig::default()
            },
            ..Config::default()
        };
        let events = h.controller.update_config(next.clone()).unwrap();
        assert!(events.contains(&ControllerEvent::StateChanged));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("Settings")))
        );
        assert_eq!(
            h.drain_commands(),
            vec![
                PlaybackCommand::SetHwDecMode(HwDecMode::NvDec),
                PlaybackCommand::UpdateSubtitleStyle(next.subtitles.clone()),
                PlaybackCommand::SetVolume(55.0),
                PlaybackCommand::SetSpeed(1.5),
                PlaybackCommand::SetDeinterlace(next.video.deinterlace),
                PlaybackCommand::SetToneMapping(next.video.tone_mapping),
                PlaybackCommand::SetAudioNormalization(next.audio.normalization),
                PlaybackCommand::UpdateNetworkConfig(next.network.clone()),
            ]
        );
        assert_eq!(h.controller.config(), &next);
        assert_eq!(h.controller.snapshot().repeat_mode, RepeatMode::RepeatAll);
        assert_eq!(h.controller.snapshot().volume, 55.0);
        assert_eq!(h.controller.snapshot().speed, 1.5);
        assert_eq!(h.controller.snapshot().hwdec_requested, HwDecMode::NvDec);
        let persisted = Config::load_from(&config_path).unwrap();
        assert_eq!(persisted, next);
    }

    #[test]
    fn runtime_preferences_persist_on_shutdown_but_ad_hoc_speed_does_not() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let mut h = Harness::with_config_path(config(), config_path.clone());
        h.controller.set_volume(42.0);
        h.controller.set_hwdec(HwDecMode::VaApi);
        h.controller.set_repeat_mode(RepeatMode::RepeatOne);
        h.controller.set_window_size(1600, 900);
        h.controller.set_speed(2.5);
        h.controller.adjust_speed(0.25);
        assert_eq!(h.controller.config().speed, 1.0);
        h.controller.shutdown();
        let persisted = Config::load_from(&config_path).unwrap();
        assert_eq!(persisted.volume, 42.0);
        assert_eq!(persisted.hwdec, HwDecMode::VaApi);
        assert_eq!(persisted.default_repeat_mode, RepeatMode::RepeatOne);
        assert_eq!(persisted.window_width, Some(1600));
        assert_eq!(persisted.window_height, Some(900));
        assert_eq!(persisted.speed, 1.0);
        // Config is not written again after shutdown; idempotent.
        h.controller.set_volume(10.0);
        h.controller.shutdown();
        assert_eq!(Config::load_from(&config_path).unwrap().volume, 42.0);
    }

    #[test]
    fn open_source_with_subtitles_defers_until_media_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let media = media_file(dir.path(), "movie.mp4");
        let sub1 = dir.path().join("movie.en.srt");
        let sub2 = dir.path().join("movie.zh.ass");
        std::fs::write(&sub1, b"1").unwrap();
        std::fs::write(&sub2, b"2").unwrap();
        let mut h = Harness::new(config());
        assert_eq!(h.controller.snapshot().source, None);
        h.controller.open_source_with_subtitles(
            MediaSource::LocalPath(media.clone()),
            vec![sub1.clone(), sub2.clone()],
        );
        let commands = h.drain_commands();
        assert_eq!(
            commands,
            vec![PlaybackCommand::Load {
                source: MediaSource::LocalPath(media),
                start_position_secs: None,
            }]
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
                "movie.mp4",
                120.0,
                true,
            )));
        assert_eq!(
            h.drain_commands(),
            vec![
                PlaybackCommand::AddExternalSubtitle(sub1),
                PlaybackCommand::AddExternalSubtitle(sub2),
            ]
        );
        // Pending subtitles are flushed once.
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
                "movie.mp4",
                120.0,
                true,
            )));
        assert!(h.drain_commands().is_empty());
        let _ = &mut h;
    }

    #[test]
    fn open_url_validates_and_supports_play_now_and_enqueue() {
        let mut h = Harness::new(config());
        for invalid in [
            "",
            "   ",
            "not a url",
            "http://",
            "://host/path",
            "ht tp://x",
        ] {
            let events = h.controller.open_url(invalid, false);
            assert!(
                events
                    .iter()
                    .any(|event| matches!(event, ControllerEvent::Osd(message) if message.contains("URL"))),
                "expected URL error for {invalid:?}, got {events:?}"
            );
            assert!(h.drain_commands().is_empty());
        }

        let events = h
            .controller
            .open_url("https://example.com/live.m3u8", false);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ControllerEvent::PlaylistChanged))
        );
        assert_eq!(h.controller.playlist().len(), 1);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::Uri("https://example.com/live.m3u8".into()),
                start_position_secs: None,
            })
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("live.m3u8", 0.0, true)));
        let _ = h.drain_commands();

        let events = h
            .controller
            .open_url("  rtsp://camera.local/stream  ", true);
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert_eq!(h.controller.playlist().len(), 2);
        assert_eq!(
            h.controller.playlist().items()[1].source,
            MediaSource::Uri("rtsp://camera.local/stream".into())
        );
        assert!(h.take_command().is_none());
    }

    #[test]
    fn saved_playlist_workflow() {
        let mut h = Harness::new(config());
        let sources = vec![
            MediaSource::Uri("https://x/one.mp4".into()),
            MediaSource::Uri("https://x/two.mp4".into()),
        ];
        h.controller.load_playlist_and_play(sources, 1);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("two.mp4", 80.0, true)));
        let _ = h.drain_commands();

        let events = h.controller.create_saved_playlist("Favorites");
        assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
        assert_eq!(h.controller.saved_playlists().len(), 1);
        let id = h.controller.saved_playlists()[0].id;

        let events = h.controller.add_current_to_playlist(id);
        assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
        let items = h.controller.saved_playlist_items(id);
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "two.mp4");
        assert_eq!(items[0].duration_secs, Some(80.0));

        h.controller.save_queue_as_playlist("Full Queue");
        let lists = h.controller.saved_playlists();
        assert_eq!(lists.len(), 2);
        let full = lists
            .iter()
            .find(|playlist| playlist.name == "Full Queue")
            .unwrap()
            .clone();
        assert_eq!(full.item_count, 2);

        let events = h.controller.rename_saved_playlist(id, "Road Trip");
        assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
        assert!(
            h.controller
                .saved_playlists()
                .iter()
                .any(|p| p.name == "Road Trip")
        );

        let events = h.controller.remove_saved_playlist_item(full.id, 0);
        assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
        let remaining = h.controller.saved_playlist_items(full.id);
        assert_eq!(remaining.len(), 1);
        assert_eq!(remaining[0].title, "two.mp4");

        h.controller.clear_playlist();
        let _ = h.drain_commands();
        let events = h.controller.load_saved_playlist(full.id);
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert_eq!(h.controller.playlist().len(), 1);
        assert_eq!(h.controller.playlist().current_index(), Some(0));
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::Uri("https://x/two.mp4".into()),
                start_position_secs: None,
            })
        );

        let events = h.controller.delete_saved_playlist(full.id);
        assert!(events.contains(&ControllerEvent::SavedPlaylistsChanged));
        assert_eq!(h.controller.saved_playlists().len(), 1);

        let events = h.controller.create_saved_playlist("__lumina_saved_queue__");
        assert!(events.iter().any(|e| matches!(e, ControllerEvent::Osd(_))));
        assert!(!events.contains(&ControllerEvent::SavedPlaylistsChanged));
    }

    #[test]
    fn m3u_import_and_export_through_controller() {
        let dir = tempfile::tempdir().unwrap();
        let a = media_file(dir.path(), "a.mp4");
        let b = media_file(dir.path(), "b.mp4");
        let playlist_path = dir.path().join("mix.m3u8");
        std::fs::write(
            &playlist_path,
            "#EXTM3U\n#EXTINF:12.5,First\n a.mp4\n#EXTINF:-1,Stream\nhttps://example.com/live\n",
        )
        .unwrap();
        let mut h = Harness::new(config());
        let events = h.controller.import_m3u_file(&playlist_path, false);
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("Imported 2")))
        );
        let items = h.controller.playlist().items().to_vec();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].source, MediaSource::LocalPath(a.clone()));
        assert_eq!(items[0].title, "First");
        assert_eq!(items[0].duration_secs, Some(12.5));
        assert_eq!(
            items[1].source,
            MediaSource::Uri("https://example.com/live".into())
        );
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::LocalPath(a),
                start_position_secs: None,
            })
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("First", 12.5, true)));
        let _ = h.drain_commands();

        let export_path = dir.path().join("exported.m3u");
        h.controller.export_queue_to_m3u(&export_path).unwrap();
        let text = std::fs::read_to_string(&export_path).unwrap();
        assert!(text.starts_with("#EXTM3U\n"));
        assert!(text.contains("#EXTINF:13,First\n"));
        assert!(
            text.contains(
                &std::fs::canonicalize(dir.path().join("a.mp4"))
                    .unwrap()
                    .to_string_lossy()
                    .to_string()
            )
        );
        assert!(text.contains("#EXTINF:-1,Stream\nhttps://example.com/live\n"));

        // Importing with enqueue appends preserving titles.
        let second = dir.path().join("second.m3u");
        std::fs::write(&second, "#EXTM3U\n#EXTINF:5,Second\nb.mp4\n").unwrap();
        let events = h.controller.import_m3u_file(&second, true);
        assert!(events.contains(&ControllerEvent::PlaylistChanged));
        assert_eq!(h.controller.playlist().len(), 3);
        assert_eq!(h.controller.playlist().items()[2].title, "Second");
        match &h.controller.playlist().items()[2].source {
            MediaSource::LocalPath(path) => {
                assert_eq!(std::fs::canonicalize(path).unwrap(), b);
            }
            other => panic!("expected local path, got {other:?}"),
        }
    }

    #[test]
    fn shutdown_persists_position_and_queue_once() {
        let dir = tempfile::tempdir().unwrap();
        let items = [
            PlaylistItem::new(MediaSource::LocalPath(media_file(dir.path(), "a.mp4"))),
            PlaylistItem::new(MediaSource::LocalPath(media_file(dir.path(), "b.mp4"))),
        ];
        let db_path = dir.path().join("library.db");
        {
            let mut h = Harness::with_db(LibraryDb::open(&db_path).unwrap(), config());
            h.controller
                .load_playlist_and_play(items.iter().map(|i| i.source.clone()).collect(), 1);
            h.controller
                .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("b.mp4", 80.0, true)));
            h.controller
                .handle_backend_event(PlaybackEvent::PositionChanged {
                    position: 33.0,
                    duration: 80.0,
                });
            h.controller.shutdown();
            h.controller.shutdown();
            assert!(h.shutdown.load(Ordering::SeqCst));
        }
        let db = LibraryDb::open(&db_path).unwrap();
        let (queue, cursor) = db.load_queue().unwrap();
        assert_eq!(queue.len(), 2);
        assert_eq!(cursor, Some(1));
        let uri = MediaSource::LocalPath(items[1].source.local_path().unwrap().to_path_buf())
            .storage_uri();
        assert_eq!(db.resume_position(&uri).unwrap(), Some(33.0));
    }

    #[test]
    fn restored_queue_starts_on_toggle_pause() {
        let dir = tempfile::tempdir().unwrap();
        let a = media_file(dir.path(), "a.mp4");
        let b = media_file(dir.path(), "b.mp4");
        let mut db = LibraryDb::open_in_memory().unwrap();
        let items = vec![
            PlaylistItem::new(MediaSource::LocalPath(a.clone())),
            PlaylistItem::new(MediaSource::LocalPath(b.clone())),
        ];
        db.save_queue(&items, Some(1)).unwrap();

        // Seed a resume entry for b.mp4.
        let b_uri = MediaSource::LocalPath(b.clone()).storage_uri();
        db.save_position(&b_uri, "b.mp4", 20.0, 100.0, None, None, None)
            .unwrap();
        let mut h = Harness::with_db(db, config());
        assert_eq!(
            h.controller.restore_saved_queue(),
            saved_queue_test_events()
        );
        assert_eq!(h.controller.playlist().len(), 2);
        assert_eq!(h.controller.playlist().current_index(), Some(1));
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Idle);
        assert_eq!(h.controller.snapshot().title, "b.mp4");
        assert!(h.take_command().is_none());

        h.controller.toggle_pause();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::LocalPath(b),
                start_position_secs: Some(20.0),
            })
        );
    }

    fn saved_queue_test_events() -> Vec<ControllerEvent> {
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::StateChanged,
        ]
    }

    fn sample_chapters() -> Vec<ChapterInfo> {
        vec![
            ChapterInfo {
                index: 0,
                title: "Intro".into(),
                start_secs: 0.0,
            },
            ChapterInfo {
                index: 1,
                title: String::new(),
                start_secs: 30.0,
            },
            ChapterInfo {
                index: 2,
                title: "Ending".into(),
                start_secs: 90.0,
            },
        ]
    }

    #[test]
    fn chapter_active_index_and_navigation_boundaries() {
        let mut snapshot = PlayerSnapshot {
            chapters: sample_chapters(),
            ..PlayerSnapshot::default()
        };
        snapshot.position = 45.0;
        assert_eq!(snapshot.active_chapter_index(), Some(1));
        snapshot.position = 5.0;
        assert_eq!(snapshot.active_chapter_index(), Some(0));
        snapshot.position = 120.0;
        assert_eq!(snapshot.active_chapter_index(), Some(2));
        snapshot.current_chapter = Some(2);
        assert_eq!(snapshot.active_chapter_index(), Some(2));
        snapshot.current_chapter = Some(99);
        assert_eq!(snapshot.active_chapter_index(), Some(2));
        snapshot.chapters.clear();
        assert_eq!(snapshot.active_chapter_index(), None);

        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 150.0, true)));
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
        assert_eq!(h.controller.snapshot().chapters.len(), 3);

        let events = h.controller.jump_to_chapter(1);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SeekChapter(1)));
        assert_eq!(h.controller.snapshot().position, 30.0);
        assert_eq!(h.controller.snapshot().current_chapter, Some(1));
        assert!(events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.contains("Chapter 2"))
        ));

        h.controller.next_chapter();
        assert_eq!(h.take_command(), Some(PlaybackCommand::SeekChapter(2)));
        assert_eq!(h.controller.snapshot().current_chapter, Some(2));
        let events = h.controller.next_chapter();
        assert!(h.take_command().is_none());
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ControllerEvent::Osd(message) if message.contains("Last chapter")))
        );

        h.controller.jump_to_chapter(0);
        let _ = h.take_command();
        let events = h.controller.previous_chapter();
        assert!(h.take_command().is_none());
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ControllerEvent::Osd(message) if message.contains("First chapter")))
        );
        let events = h.controller.jump_to_chapter(99);
        assert!(h.take_command().is_none());
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ControllerEvent::Osd(_)))
        );

        h.controller
            .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(2)));
        assert_eq!(h.controller.snapshot().current_chapter, Some(2));
        h.controller
            .handle_backend_event(PlaybackEvent::CurrentChapterChanged(None));
        assert_eq!(h.controller.snapshot().current_chapter, None);
    }

    #[test]
    fn ab_loop_cycles_swaps_clears_and_resets_on_load() {
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 12.0,
                duration: 100.0,
            });
        let _ = h.drain_commands();

        h.controller.cycle_ab_loop();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetAbLoop {
                a: Some(12.0),
                b: None
            })
        );
        assert_eq!(h.controller.snapshot().ab_loop_a, Some(12.0));
        assert_eq!(h.controller.snapshot().ab_loop_b, None);

        // Setting B before A swaps the endpoints automatically.
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 5.0,
                duration: 100.0,
            });
        let events = h.controller.cycle_ab_loop();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetAbLoop {
                a: Some(5.0),
                b: Some(12.0)
            })
        );
        assert_eq!(h.controller.snapshot().ab_loop_a, Some(5.0));
        assert_eq!(h.controller.snapshot().ab_loop_b, Some(12.0));
        assert!(events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.contains("A-B loop"))
        ));

        h.controller.cycle_ab_loop();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetAbLoop { a: None, b: None })
        );
        assert_eq!(h.controller.snapshot().ab_loop_a, None);
        assert_eq!(h.controller.snapshot().ab_loop_b, None);

        h.controller.set_ab_loop(Some(80.0), Some(20.0));
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetAbLoop {
                a: Some(20.0),
                b: Some(80.0)
            })
        );
        let events = h.controller.clear_ab_loop();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetAbLoop { a: None, b: None })
        );
        assert!(events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message == "A-B loop cleared")
        ));

        h.controller.set_ab_loop(Some(1.0), Some(50.0));
        let _ = h.take_command();
        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/next.mkv".into())], 0);
        assert_eq!(h.controller.snapshot().ab_loop_a, None);
        assert_eq!(h.controller.snapshot().ab_loop_b, None);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::Load {
                source: MediaSource::Uri("https://x/next.mkv".into()),
                start_position_secs: None,
            })
        );
    }

    #[test]
    fn video_transform_adjustments_audio_delay_and_eq_commands() {
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
        let _ = h.drain_commands();

        h.controller.rotate_video();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetVideoTransform(VideoTransform {
                rotation: VideoRotation::Deg90,
                ..VideoTransform::default()
            }))
        );
        assert_eq!(
            h.controller.snapshot().video_transform.rotation,
            VideoRotation::Deg90
        );
        h.controller.toggle_flip_horizontal();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetVideoTransform(VideoTransform {
                rotation: VideoRotation::Deg90,
                flip_h: true,
                flip_v: false,
                aspect: AspectRatio::Auto,
                ..VideoTransform::default()
            }))
        );
        h.controller.toggle_flip_vertical();
        let _ = h.take_command();
        h.controller.set_aspect_ratio(AspectRatio::Ratio235);
        let transform_command = h.take_command().unwrap();
        assert!(matches!(
            transform_command,
            PlaybackCommand::SetVideoTransform(transform)
                if transform.flip_h && transform.flip_v
                    && transform.aspect == AspectRatio::Ratio235
        ));
        assert_eq!(AspectRatio::Auto.mpv_value(), "-1");
        assert_eq!(AspectRatio::Ratio16x9.mpv_value(), "16:9");
        h.controller.reset_video_transform();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetVideoTransform(VideoTransform::default()))
        );
        assert_eq!(
            h.controller.snapshot().video_transform,
            VideoTransform::default()
        );

        let requested = VideoAdjustments {
            brightness: 500.0,
            contrast: -500.0,
            saturation: 30.0,
            gamma: f64::NAN,
            hue: 25.0,
        };
        h.controller.set_video_adjustments(requested);
        let clamped = VideoAdjustments {
            brightness: 100.0,
            contrast: -100.0,
            saturation: 30.0,
            gamma: 0.0,
            hue: 25.0,
        };
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetVideoAdjustments(clamped))
        );
        assert_eq!(h.controller.snapshot().video_adjustments, clamped);
        h.controller.adjust_video_brightness(-5.0);
        assert_eq!(h.controller.snapshot().video_adjustments.brightness, 95.0);
        let _ = h.take_command();
        h.controller.reset_video_adjustments();
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetVideoAdjustments(
                VideoAdjustments::default()
            ))
        );

        h.controller.set_audio_delay(42.0);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetAudioDelay(10.0)));
        assert_eq!(h.controller.snapshot().audio_delay, 10.0);
        h.controller.set_audio_delay(-42.0);
        assert_eq!(
            h.take_command(),
            Some(PlaybackCommand::SetAudioDelay(-10.0))
        );
        h.controller.set_audio_delay(0.0);
        let _ = h.take_command();
        h.controller.adjust_audio_delay(0.05);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetAudioDelay(0.05)));
        assert!((h.controller.snapshot().audio_delay - 0.05).abs() < 1e-9);
        h.controller.reset_audio_delay();
        assert_eq!(h.take_command(), Some(PlaybackCommand::SetAudioDelay(0.0)));

        assert_eq!(
            AudioEqPreset::BassBoost.bands(),
            Some([6.0, 4.0, 0.0, -1.0, -2.0])
        );
        h.controller.set_audio_eq_preset(AudioEqPreset::BassBoost);
        let command = h.take_command().unwrap();
        match command {
            PlaybackCommand::SetAudioEqualizer(eq) => {
                assert_eq!(eq.preset, AudioEqPreset::BassBoost);
                assert_eq!(eq.bands, [6.0, 4.0, 0.0, -1.0, -2.0]);
                assert!(!eq.enabled);
            }
            other => panic!("expected SetAudioEqualizer, got {other:?}"),
        }
        h.controller.toggle_audio_equalizer();
        let command = h.take_command().unwrap();
        assert!(matches!(
            command,
            PlaybackCommand::SetAudioEqualizer(eq) if eq.enabled
        ));
        h.controller.adjust_audio_eq_band(0, 100.0);
        let command = h.take_command().unwrap();
        match command {
            PlaybackCommand::SetAudioEqualizer(eq) => {
                assert_eq!(eq.preset, AudioEqPreset::Custom);
                assert_eq!(eq.bands[0], 12.0);
            }
            other => panic!("expected SetAudioEqualizer, got {other:?}"),
        }
        h.controller.set_audio_equalizer(AudioEqualizer {
            enabled: true,
            preset: AudioEqPreset::Custom,
            bands: [-99.0, -12.5, 0.0, 12.5, 99.0],
        });
        let command = h.take_command().unwrap();
        assert!(matches!(
            command,
            PlaybackCommand::SetAudioEqualizer(eq)
                if eq.bands == [-12.0, -12.0, 0.0, 12.0, 12.0]
        ));
        h.controller.reset_audio_equalizer();
        let command = h.take_command().unwrap();
        assert!(matches!(
            command,
            PlaybackCommand::SetAudioEqualizer(eq) if eq == AudioEqualizer::default()
        ));
    }

    #[test]
    fn load_resets_per_file_state_but_retains_session_adjustments_and_eq() {
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/one.mkv".into())], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("one", 100.0, true)));
        h.controller
            .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
        h.controller
            .handle_backend_event(PlaybackEvent::CurrentChapterChanged(Some(1)));
        h.controller.set_video_transform(VideoTransform {
            rotation: VideoRotation::Deg180,
            flip_h: true,
            flip_v: true,
            aspect: AspectRatio::Ratio16x9,
            zoom: 0.5,
            pan_x: 0.1,
            pan_y: -0.2,
        });
        h.controller.set_video_adjustments(VideoAdjustments {
            brightness: 20.0,
            contrast: 10.0,
            saturation: -5.0,
            gamma: 0.0,
            hue: 15.0,
        });
        h.controller.set_audio_delay(0.5);
        h.controller.set_subtitle_delay(0.25);
        h.controller.set_ab_loop(Some(1.0), Some(2.0));
        let eq = AudioEqualizer {
            enabled: true,
            ..AudioEqualizer::default()
        }
        .with_preset(AudioEqPreset::Rock);
        h.controller.set_audio_equalizer(eq);
        let _ = h.drain_commands();

        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/two.mkv".into())], 0);
        let snapshot = h.controller.snapshot();
        assert!(snapshot.chapters.is_empty());
        assert_eq!(snapshot.current_chapter, None);
        assert_eq!(snapshot.ab_loop_a, None);
        assert_eq!(snapshot.ab_loop_b, None);
        assert_eq!(snapshot.video_transform, VideoTransform::default());
        assert_eq!(snapshot.subtitle_delay, 0.0);
        assert_eq!(snapshot.audio_delay, 0.0);
        assert_eq!(
            snapshot.video_adjustments,
            VideoAdjustments {
                brightness: 20.0,
                contrast: 10.0,
                saturation: -5.0,
                gamma: 0.0,
                hue: 15.0,
            }
        );
        assert_eq!(snapshot.audio_eq, eq);
    }

    #[test]
    fn bookmarks_add_jump_rename_delete_and_reload_on_track_switch() {
        let mut h = Harness::new(config());
        let events = h.controller.add_bookmark(None);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("No media")))
        );

        let first = MediaSource::Uri("https://x/one.mkv".into());
        let second = MediaSource::Uri("https://x/two.mkv".into());
        h.controller
            .load_playlist_and_play(vec![first.clone(), second.clone()], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("one.mkv", 100.0, true)));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 12.5,
                duration: 100.0,
            });
        let _ = h.drain_commands();

        // Auto-label falls back to the timestamp when no chapter title applies.
        let events = h.controller.add_bookmark(None);
        assert!(events.contains(&ControllerEvent::StateChanged));
        assert_eq!(h.controller.snapshot().bookmarks.len(), 1);
        let bookmark = h.controller.snapshot().bookmarks[0].clone();
        assert_eq!(bookmark.label, "Bookmark at 0:12");
        assert!((bookmark.position_secs - 12.5).abs() < 1e-9);

        // Inside a named chapter the chapter title is used as the label.
        h.controller
            .handle_backend_event(PlaybackEvent::ChaptersUpdated(sample_chapters()));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 5.0,
                duration: 100.0,
            });
        h.controller.add_bookmark(None);
        let bookmarks = h.controller.snapshot().bookmarks.clone();
        assert_eq!(bookmarks.len(), 2);
        assert_eq!(bookmarks[0].label, "Intro");
        assert!((bookmarks[0].position_secs - 5.0).abs() < 1e-9);
        assert_eq!(bookmarks[1].label, "Bookmark at 0:12");

        // Explicit labels are trimmed; storing persists to the DB.
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 45.0,
                duration: 100.0,
            });
        h.controller.add_bookmark(Some("  Chorus  ".into()));
        let bookmarks = h.controller.snapshot().bookmarks.clone();
        assert_eq!(bookmarks.len(), 3);
        assert_eq!(bookmarks[2].label, "Chorus");
        assert!((bookmarks[2].position_secs - 45.0).abs() < 1e-9);
        assert_eq!(
            h.controller
                .db()
                .list_bookmarks(&first.storage_uri())
                .unwrap()
                .len(),
            3
        );

        let events = h.controller.jump_to_bookmark(bookmarks[1].id);
        assert_eq!(h.take_command(), Some(PlaybackCommand::SeekAbsolute(12.5)));
        assert_eq!(h.controller.snapshot().position, 12.5);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("Bookmark")))
        );
        let events = h.controller.jump_to_bookmark(9999);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("not found")))
        );

        let events = h.controller.rename_bookmark(bookmarks[1].id, "Opening");
        assert!(events.contains(&ControllerEvent::StateChanged));
        assert_eq!(h.controller.snapshot().bookmarks[1].label, "Opening");
        let events = h.controller.rename_bookmark(bookmarks[1].id, "   ");
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("empty")))
        );
        h.controller.rename_bookmark(bookmarks[0].id, "Checkpoint");

        // Switching tracks reloads that track's bookmarks.
        h.controller.rename_bookmark(bookmarks[2].id, "Finale");
        h.controller.play_index(1);
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("two.mkv", 80.0, false)));
        assert!(h.controller.snapshot().bookmarks.is_empty());
        h.controller.play_index(0);
        let _ = h.drain_commands();
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("one.mkv", 100.0, true)));
        let orders: Vec<String> = h
            .controller
            .snapshot()
            .bookmarks
            .iter()
            .map(|b| b.label.clone())
            .collect();
        assert_eq!(orders, vec!["Checkpoint", "Opening", "Finale"]);

        let third = MediaSource::Uri("https://x/three.mkv".into());
        let third_uri = third.storage_uri();
        h.controller
            .db()
            .add_bookmark(&third_uri, 30.0, "Third only")
            .unwrap();
        h.controller.load_playlist_and_play(vec![third.clone()], 0);
        let labels: Vec<String> = h
            .controller
            .snapshot()
            .bookmarks
            .iter()
            .map(|b| b.label.clone())
            .collect();
        assert_eq!(labels, vec!["Third only"]);
        let events = h.controller.delete_bookmark(9999);
        assert!(events.contains(&ControllerEvent::StateChanged));
        assert_eq!(h.controller.snapshot().bookmarks.len(), 1);
        let bookmark_id = h.controller.snapshot().bookmarks[0].id;
        h.controller.delete_bookmark(bookmark_id);
        assert!(h.controller.snapshot().bookmarks.is_empty());

        // Toggling the seek thumbnail preference updates config.
        let events = h.controller.set_seek_thumbnails(false);
        assert!(events.contains(&ControllerEvent::StateChanged));
        assert!(!h.controller.config().seek_thumbnails);
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("off")))
        );
    }

    #[test]
    fn screenshot_controller_and_events() {
        let dir = tempfile::tempdir().unwrap();
        let mut cfg = config();
        cfg.screenshots.directory = Some(dir.path().to_path_buf());
        cfg.screenshots.format = crate::backend::ScreenshotFormat::Png;
        let mut h = Harness::new(cfg);
        let events = h.controller.take_screenshot(ScreenshotMode::Subtitles);
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ControllerEvent::Osd(_)))
        );
        assert!(h.take_command().is_none());

        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/movie.mkv".into())], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("movie", 100.0, true)));
        let _ = h.drain_commands();
        h.controller.take_screenshot(ScreenshotMode::Video);
        let command = h.take_command().unwrap();
        match command {
            PlaybackCommand::TakeScreenshot { path, mode } => {
                assert_eq!(mode, ScreenshotMode::Video);
                assert_eq!(path.parent(), Some(dir.path()));
                assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("png"));
                assert!(
                    path.file_name()
                        .unwrap()
                        .to_string_lossy()
                        .starts_with("movie")
                );
            }
            other => panic!("expected TakeScreenshot, got {other:?}"),
        }

        let events = h
            .controller
            .handle_backend_event(PlaybackEvent::ScreenshotSaved(PathBuf::from(
                "/tmp/shot.png",
            )));
        assert!(events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.contains("Screenshot saved"))
        ));
        let events = h
            .controller
            .handle_backend_event(PlaybackEvent::ScreenshotFailed("boom".into()));
        assert!(events.iter().any(
            |event| matches!(event, ControllerEvent::Osd(message) if message.contains("Screenshot failed"))
        ));
    }

    #[test]
    fn history_deletion_through_controller() {
        let mut h = Harness::new(config());
        let source = MediaSource::Uri("https://x/song.mp3".into());
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("song", 200.0, false)));
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("song", 200.0, false)));
        let _ = source;
        // MediaLoaded without a loaded source records nothing.
        assert!(h.controller.history(10).is_empty());

        h.controller
            .load_playlist_and_play(vec![MediaSource::Uri("https://x/song.mp3".into())], 0);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
                "song.mp3", 200.0, false,
            )));
        let history = h.controller.history(10);
        assert_eq!(history.len(), 1);
        let uri = history[0].uri.clone();
        let events = h.controller.delete_history(&uri);
        assert_eq!(events, vec![ControllerEvent::HistoryChanged]);
        assert!(h.controller.history(10).is_empty());
        let events = h.controller.clear_history();
        assert_eq!(events, vec![ControllerEvent::HistoryChanged]);
    }
    #[test]
    fn favorite_toggle_syncs_snapshot_and_remove_clears_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = media_file(dir.path(), "clip.mp4");
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::LocalPath(file.clone())], 0);
        assert!(!h.controller.snapshot().is_favorite);
        let events = h.controller.toggle_current_favorite();
        assert!(events.contains(&ControllerEvent::FavoritesChanged));
        assert!(h.controller.snapshot().is_favorite);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("clip.mp4", 30.0, true)));
        assert!(h.controller.snapshot().is_favorite);
        let uri = MediaSource::LocalPath(file).storage_uri();
        assert!(h.controller.db().is_favorite(&uri).unwrap());
        let events = h.controller.remove_favorite(&uri);
        assert!(events.contains(&ControllerEvent::FavoritesChanged));
        assert!(!h.controller.snapshot().is_favorite);
        assert!(!h.controller.db().is_favorite(&uri).unwrap());
        assert_eq!(h.controller.favorites("").len(), 0);

        // Loading another item refreshes favorite state from the database.
        h.controller
            .toggle_favorite(&uri, "clip.mp4", MediaKind::Video);
        assert!(
            h.controller
                .toggle_current_favorite()
                .contains(&ControllerEvent::Osd("Removed from favorites".into()))
        );
    }

    #[test]
    fn appearance_and_network_config_persist_and_send_commands() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let mut h = Harness::with_config_path(config(), config_path.clone());
        let mut headers = std::collections::BTreeMap::new();
        headers.insert("X-Token".into(), "secret".into());
        let network = NetworkConfig {
            proxy: Some("http://127.0.0.1:8080".into()),
            cache_max_mib: 99999,
            readahead_secs: 1,
            headers,
            ..NetworkConfig::default()
        };
        let events = h.controller.update_network_config(network.clone()).unwrap();
        assert!(
            events
                .iter()
                .any(|event| matches!(event, ControllerEvent::Osd(_)))
        );
        let commands = h.drain_commands();
        assert!(matches!(
            commands.last(),
            Some(PlaybackCommand::UpdateNetworkConfig(config)) if config.cache_max_mib == 1024 && config.readahead_secs == 5
        ));
        let persisted = Config::load_from(&config_path).unwrap();
        assert_eq!(persisted.network.cache_max_mib, 1024);
        assert_eq!(persisted.network.readahead_secs, 5);

        let appearance = AppearanceConfig {
            hud_opacity: 2.0,
            hud_auto_hide_secs: 0.1,
            accent_color: crate::config::AccentColor::Rose,
            language: crate::config::Language::ZhCn,
            ..AppearanceConfig::default()
        };
        h.controller
            .update_appearance_config(appearance.clone())
            .unwrap();
        let persisted = Config::load_from(&config_path).unwrap();
        assert_eq!(persisted.appearance.hud_opacity, 0.98);
        assert_eq!(persisted.appearance.hud_auto_hide_secs, 1.0);
        assert_eq!(
            persisted.appearance.accent_color,
            crate::config::AccentColor::Rose
        );
        assert_eq!(persisted.appearance.language, crate::config::Language::ZhCn);
    }

    #[test]
    fn library_controller_scan_and_global_search_merge_sources() {
        let dir = tempfile::tempdir().unwrap();
        let file = media_file(dir.path(), "Night Film.mp4");
        let mut h = Harness::new(config());
        h.controller
            .load_playlist_and_play(vec![MediaSource::LocalPath(file.clone())], 0);
        h.controller.create_saved_playlist("Night Mix");
        h.controller
            .open_url("https://example.com/night-stream.m3u8", true);

        let events = h.controller.add_library_folder(dir.path());
        assert!(events.contains(&ControllerEvent::LibraryChanged));
        let folder = h.controller.library_folders().into_iter().next().unwrap();
        let uri = MediaSource::LocalPath(file.clone()).storage_uri();
        let items = vec![ScannedMediaItem {
            uri: uri.clone(),
            title: "Night Film".into(),
            artist: None,
            album: None,
            media_kind: MediaKind::Video,
            duration_secs: Some(90.0),
            file_size: Some(5),
            modified_at: Some(1),
        }];
        let events = h.controller.apply_library_scan(folder.id, items);
        assert!(events.contains(&ControllerEvent::LibraryChanged));
        assert_eq!(
            h.controller
                .library_items(Some(MediaKind::Video), "night")
                .len(),
            1
        );
        h.controller
            .toggle_favorite(&uri, "Night Film", MediaKind::Video);
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata(
                "Night Film.mp4",
                90.0,
                true,
            )));
        let hits = h.controller.global_search("night");
        assert!(hits.iter().any(|hit| hit.kind == GlobalSearchKind::Queue));
        assert!(hits.iter().any(|hit| hit.kind == GlobalSearchKind::Library));
        assert!(
            hits.iter()
                .any(|hit| hit.kind == GlobalSearchKind::Favorite)
        );
        assert!(hits.iter().any(|hit| hit.kind == GlobalSearchKind::History));
        assert!(
            hits.iter()
                .any(|hit| hit.kind == GlobalSearchKind::SavedPlaylist)
        );
        assert!(h.controller.global_search("   ").is_empty());
        let removed = h.controller.remove_library_folder(folder.id);
        assert!(removed.contains(&ControllerEvent::LibraryChanged));
        assert!(h.controller.library_folders().is_empty());
    }

    #[test]
    fn watch_time_accumulates_while_playing_and_ignores_seeks() {
        let mut state = PlayerState::new(&config());
        let source = MediaSource::Uri("https://example.com/clip.mp4".into());
        let _ = state.begin_load(source, None);
        let _ = state.on_event(PlaybackEvent::MediaLoaded(metadata("clip", 300.0, true)));

        // Continuous playback: 3s + 3s = 6s (>= 5s threshold -> flushes RecordWatchTime).
        let e1 = state.on_event(PlaybackEvent::PositionChanged {
            position: 3.0,
            duration: 300.0,
        });
        assert!(
            !e1.iter()
                .any(|e| matches!(e, StateEffect::RecordWatchTime { .. }))
        );
        let e2 = state.on_event(PlaybackEvent::PositionChanged {
            position: 6.0,
            duration: 300.0,
        });
        assert!(e2.iter().any(|e| matches!(
            e,
            StateEffect::RecordWatchTime { delta_secs, .. } if (*delta_secs - 6.0).abs() < 1e-6
        )));

        // Large jump (> 15s) is ignored as a seek and does not inflate watch time.
        let e3 = state.on_event(PlaybackEvent::PositionChanged {
            position: 100.0,
            duration: 300.0,
        });
        assert!(
            !e3.iter()
                .any(|e| matches!(e, StateEffect::RecordWatchTime { .. }))
        );

        // Explicit note_seek + backward jump also ignored.
        state.note_seek(20.0);
        let e4 = state.on_event(PlaybackEvent::PositionChanged {
            position: 22.0,
            duration: 300.0,
        });
        assert!(
            !e4.iter()
                .any(|e| matches!(e, StateEffect::RecordWatchTime { .. }))
        );

        // Pausing flushes the 2.0s pending delta.
        let e5 = state.on_event(PlaybackEvent::StateChanged(PlaybackStatus::Paused));
        assert!(e5.iter().any(|e| matches!(
            e,
            StateEffect::RecordWatchTime { delta_secs, .. } if (*delta_secs - 2.0).abs() < 1e-6
        )));

        // Position changes while paused do not accumulate watch time.
        let _ = state.on_event(PlaybackEvent::PositionChanged {
            position: 26.0,
            duration: 300.0,
        });
        assert!(state.flush_watch_time_effect().is_none());
    }

    #[test]
    fn sleep_timer_countdown_extend_cancel_and_expiry_actions() {
        let mut h = Harness::new(config());
        h.controller.load_playlist_and_play(
            vec![
                MediaSource::Uri("https://example.com/a.mp4".into()),
                MediaSource::Uri("https://example.com/b.mp4".into()),
            ],
            0,
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("a", 120.0, true)));
        let _ = h.drain_commands();

        // Set 60s Pause timer, tick 20s, extend by 30s -> 70s remaining.
        let _ = h.controller.set_sleep_timer(
            SleepTimerMode::Duration { remaining_secs: 60 },
            SleepTimerAction::Pause,
        );
        assert!(h.controller.snapshot().sleep_timer.is_active());
        let (events, should_quit) = h.controller.tick_sleep_timer(20);
        assert!(!should_quit);
        assert!(events.contains(&ControllerEvent::StateChanged));
        assert_eq!(
            h.controller.snapshot().sleep_timer.mode,
            SleepTimerMode::Duration { remaining_secs: 40 }
        );
        let _ = h.controller.extend_sleep_timer(30);
        assert_eq!(
            h.controller.snapshot().sleep_timer.mode,
            SleepTimerMode::Duration { remaining_secs: 70 }
        );

        // Cancel clears the timer cleanly.
        let _ = h.controller.cancel_sleep_timer();
        assert!(!h.controller.snapshot().sleep_timer.is_active());

        // Expire with Pause action: pauses playback and clears timer.
        let _ = h.controller.set_sleep_timer(
            SleepTimerMode::Duration { remaining_secs: 5 },
            SleepTimerAction::Pause,
        );
        let (events, should_quit) = h.controller.tick_sleep_timer(5);
        assert!(!should_quit);
        assert!(!h.controller.snapshot().sleep_timer.is_active());
        assert_eq!(h.controller.snapshot().status, PlaybackStatus::Paused);
        assert_eq!(h.take_command(), Some(PlaybackCommand::Pause));
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("paused")))
        );

        // Expire with Quit action: returns should_quit = true and SleepTimerTriggeredQuit.
        let _ = h.controller.set_sleep_timer(
            SleepTimerMode::Duration { remaining_secs: 3 },
            SleepTimerAction::Quit,
        );
        let (events, should_quit) = h.controller.tick_sleep_timer(4);
        assert!(should_quit);
        assert!(!h.controller.snapshot().sleep_timer.is_active());
        assert!(events.contains(&ControllerEvent::SleepTimerTriggeredQuit));
    }

    #[test]
    fn sleep_timer_end_of_file_intercepts_auto_advance() {
        let mut h = Harness::new(config());
        h.controller.load_playlist_and_play(
            vec![
                MediaSource::Uri("https://example.com/1.mp4".into()),
                MediaSource::Uri("https://example.com/2.mp4".into()),
            ],
            0,
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 60.0, true)));
        let _ = h.drain_commands();

        // EOF with Pause suppresses AutoAdvance to track 2 and sends Pause.
        let _ = h
            .controller
            .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Pause);
        let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        });
        assert!(!h.controller.snapshot().sleep_timer.is_active());
        assert_eq!(h.controller.playlist().current_index(), Some(0));
        let cmds = h.drain_commands();
        assert!(cmds.contains(&PlaybackCommand::Pause));
        assert!(
            !cmds
                .iter()
                .any(|cmd| matches!(cmd, PlaybackCommand::Load { .. })),
            "EOF sleep timer must suppress auto-advance"
        );
        assert!(
            events
                .iter()
                .any(|e| matches!(e, ControllerEvent::Osd(m) if m.contains("end of file")))
        );

        // EOF with Quit emits SleepTimerTriggeredQuit and suppresses AutoAdvance.
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("1", 60.0, true)));
        let _ = h.drain_commands();
        let _ = h
            .controller
            .set_sleep_timer(SleepTimerMode::EndOfFile, SleepTimerAction::Quit);
        let events = h.controller.handle_backend_event(PlaybackEvent::EndOfFile {
            reason: EofReason::Eof,
        });
        assert!(!h.controller.snapshot().sleep_timer.is_active());
        assert!(events.contains(&ControllerEvent::SleepTimerTriggeredQuit));
        assert!(
            !h.drain_commands()
                .iter()
                .any(|cmd| matches!(cmd, PlaybackCommand::Load { .. }))
        );
    }

    #[test]
    fn phase_5_av_subtitle_audio_device_and_stats_controller_commands() {
        let dir = tempfile::tempdir().unwrap();
        let config_path = dir.path().join("config.toml");
        let mut h = Harness::with_config_path(config(), config_path.clone());

        // Zoom & pan adjust + reset.
        let _ = h.controller.adjust_video_zoom(0.5);
        assert_eq!(h.controller.snapshot().video_transform.zoom, 0.5);
        assert_eq!(h.controller.snapshot().video_transform.zoom_percent(), 141);
        let _ = h.controller.adjust_video_pan(0.2, -0.1);
        assert_eq!(h.controller.snapshot().video_transform.pan_x, 0.2);
        assert_eq!(h.controller.snapshot().video_transform.pan_y, -0.1);
        let _ = h.controller.reset_video_zoom();
        assert_eq!(h.controller.snapshot().video_transform.zoom, 0.0);
        let _ = h.controller.reset_video_pan();
        assert!(h.controller.snapshot().video_transform.is_default());

        // Deinterlace & tone mapping persist to config.
        let _ = h.controller.cycle_deinterlace();
        assert_eq!(h.controller.snapshot().deinterlace, DeinterlaceMode::Auto);
        let _ = h.controller.set_tone_mapping(ToneMappingMode::Spline);
        assert_eq!(
            h.controller.snapshot().tone_mapping,
            ToneMappingMode::Spline
        );

        // Live subtitle scale & pos update snapshot + config + send UpdateSubtitleStyle.
        let _ = h.controller.adjust_subtitle_scale(0.25);
        assert_eq!(h.controller.snapshot().subtitle_scale, 1.25);
        let _ = h.controller.adjust_subtitle_pos(-10);
        assert_eq!(h.controller.snapshot().subtitle_pos, 90);
        let _ = h.controller.reset_subtitle_scale();
        assert_eq!(h.controller.snapshot().subtitle_scale, 1.0);
        let _ = h.controller.reset_subtitle_pos();
        assert_eq!(h.controller.snapshot().subtitle_pos, 100);

        // Audio device & loudness normalization.
        let _ = h
            .controller
            .handle_backend_event(PlaybackEvent::AudioDevicesUpdated {
                devices: vec![
                    AudioDeviceInfo {
                        name: "auto".into(),
                        description: "Autoselect device".into(),
                    },
                    AudioDeviceInfo {
                        name: "pipewire/hdmi".into(),
                        description: "HDMI Audio".into(),
                    },
                ],
                active: "auto".into(),
            });
        assert_eq!(h.controller.snapshot().audio_devices.len(), 2);
        let _ = h.controller.set_audio_device("pipewire/hdmi");
        assert_eq!(h.controller.snapshot().active_audio_device, "pipewire/hdmi");
        let _ = h
            .controller
            .set_audio_normalization(AudioNormalization::EbuR128);
        assert_eq!(
            h.controller.snapshot().audio_normalization,
            AudioNormalization::EbuR128
        );
        let _ = h.controller.refresh_audio_devices();

        let cmds = h.drain_commands();
        assert!(cmds.contains(&PlaybackCommand::SetDeinterlace(DeinterlaceMode::Auto)));
        assert!(cmds.contains(&PlaybackCommand::SetToneMapping(ToneMappingMode::Spline)));
        assert!(cmds.contains(&PlaybackCommand::SetAudioDevice("pipewire/hdmi".into())));
        assert!(cmds.contains(&PlaybackCommand::SetAudioNormalization(
            AudioNormalization::EbuR128
        )));
        assert!(cmds.contains(&PlaybackCommand::RefreshAudioDevices));

        let persisted = Config::load_from(&config_path).unwrap();
        assert_eq!(persisted.video.deinterlace, DeinterlaceMode::Auto);
        assert_eq!(persisted.video.tone_mapping, ToneMappingMode::Spline);
        assert_eq!(
            persisted.audio.output_device.as_deref(),
            Some("pipewire/hdmi")
        );
        assert_eq!(persisted.audio.normalization, AudioNormalization::EbuR128);

        // Watch stats controller accessors & reset.
        h.controller.load_playlist_and_play(
            vec![MediaSource::Uri("https://example.com/stats.mp4".into())],
            0,
        );
        h.controller
            .handle_backend_event(PlaybackEvent::MediaLoaded(metadata("stats", 120.0, true)));
        h.controller
            .handle_backend_event(PlaybackEvent::PositionChanged {
                position: 6.0,
                duration: 120.0,
            });
        let summary = h.controller.playback_stats();
        assert!((summary.total_watch_secs - 6.0).abs() < 1e-6);
        assert_eq!(summary.total_plays, 1);
        let reset_events = h.controller.reset_watch_stats();
        assert!(reset_events.contains(&ControllerEvent::HistoryChanged));
        let cleared = h.controller.playback_stats();
        assert_eq!(cleared.total_watch_secs, 0.0);
        assert_eq!(cleared.total_plays, 0);
    }
}
