use std::collections::HashSet;

use crate::backend::MediaSource;
use crate::backend::MediaStats;
use crate::backend::{
    EofReason, PlaybackCommand, PlaybackEvent, PlaybackStatus, VideoTransform, clamp_speed,
    clamp_volume, format_duration,
};
use crate::config::Config;
use crate::playlist::{Playlist, PlaylistItem, title_from_source};

use super::{
    MAX_WATCH_TIME_DELTA_SECS, OsdMessage, PlayerSnapshot, RESUME_SAVE_INTERVAL_SECS,
    WATCH_TIME_FLUSH_INTERVAL_SECS,
};

/// Side effects emitted by [`PlayerState::on_event`].
#[derive(Debug, Clone, PartialEq)]
pub enum StateEffect {
    /// The snapshot changed in a way the UI should render.
    Changed,
    /// Short feedback message for the OSD layer.
    Osd(OsdMessage),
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
        /// True on natural EOF so the item is marked watched even though its
        /// resume position is reset to zero.
        mark_watched: bool,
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
    pub(super) snapshot: PlayerSnapshot,
    pub(super) playlist: Playlist,
    pub(super) last_persisted_position: f64,
    pub(super) pending_resume: Option<f64>,
    /// True when `pending_resume` is a saved user position rather than a CUE
    /// track's `INDEX 01` start offset.
    pub(super) pending_resume_is_user_resume: bool,
    pub(super) last_watch_position: Option<f64>,
    pub(super) pending_watch_secs: f64,
    /// Chapters auto-skipped for the currently loaded media (anti-loop guard).
    pub(super) auto_skipped_chapters: HashSet<usize>,
    /// Intro/outro prompt chapters dismissed by the user for this media.
    pub(super) dismissed_skip_chapters: HashSet<usize>,
    /// Last chapter index whose skip rules were evaluated.
    pub(super) last_evaluated_chapter: Option<usize>,
    // --- Audiophile Engine: CUE sheet track boundaries ---
    pub(super) active_start_secs: Option<f64>,
    pub(super) active_end_secs: Option<f64>,
    pub(super) range_end_reached: bool,
    /// An end-of-file sleep timer paused playback exactly at a CUE track's
    /// `end_secs`; resuming must advance to the next track instead of bleeding
    /// past the boundary.
    pub(super) range_eof_paused: bool,
    /// Whether a `TracksUpdated` event was already observed for the current load.
    pub(super) has_tracks_updated: bool,
    /// Backend-reported selected subtitle track on the previous `TracksUpdated`.
    pub(super) last_selected_subtitle: Option<i64>,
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
            deband: config.video.deband,
            interpolation: config.video.interpolation,
            active_shaders: config.video.active_shaders.clone(),
            active_audio_device,
            audio_normalization: config.audio.normalization,
            // --- Audiophile Engine ---
            replaygain_mode: config.audio.replaygain_mode,
            replaygain_preamp_db: config.audio.replaygain_preamp_db,
            gapless_audio_mode: config.audio.gapless_audio_mode,
            audio_channel_mix: config.audio.channel_mix,
            crossfade_secs: config.audio.crossfade_secs,
            hwdec_requested: config.hwdec,
            repeat_mode: playlist.repeat_mode(),
            ..PlayerSnapshot::default()
        };
        Self {
            snapshot,
            playlist,
            last_persisted_position: 0.0,
            pending_resume: None,
            pending_resume_is_user_resume: false,
            last_watch_position: None,
            pending_watch_secs: 0.0,
            auto_skipped_chapters: HashSet::new(),
            dismissed_skip_chapters: HashSet::new(),
            last_evaluated_chapter: None,
            active_start_secs: None,
            active_end_secs: None,
            range_end_reached: false,
            range_eof_paused: false,
            has_tracks_updated: false,
            last_selected_subtitle: None,
        }
    }

    pub fn snapshot(&self) -> &PlayerSnapshot {
        &self.snapshot
    }

    pub fn playlist(&self) -> &Playlist {
        &self.playlist
    }

    /// Clear the live backend subtitle cue (on load, stop, EOF or track change).
    pub(super) fn clear_live_subtitle_cue(&mut self) {
        self.snapshot.live_subtitle_text = None;
        self.snapshot.live_subtitle_start_secs = None;
        self.snapshot.live_subtitle_end_secs = None;
    }

    pub fn playlist_mut(&mut self) -> &mut Playlist {
        &mut self.playlist
    }

    /// Position most recently persisted (or the start offset of the current load).
    pub fn last_persisted_position(&self) -> f64 {
        self.last_persisted_position
    }

    /// Configure the active CUE track range for the currently loading item.
    pub fn set_playback_range(&mut self, start_secs: Option<f64>, end_secs: Option<f64>) {
        let start = start_secs.filter(|value| value.is_finite());
        let end = end_secs.filter(|value| value.is_finite() && *value > 0.0);
        self.active_start_secs = start;
        self.active_end_secs = end;
        self.snapshot.track_range_start = start;
        self.snapshot.track_range_end = end;
        self.range_end_reached = false;
        self.range_eof_paused = false;
    }

    /// True when the current queue entry is a CUE track range rather than a
    /// full file.
    pub(super) fn has_active_playback_range(&self) -> bool {
        self.active_start_secs.is_some() || self.active_end_secs.is_some()
    }

    /// Clamp a target position to the full media duration and, for CUE
    /// ranges, to the active track's start/end boundaries.
    pub(super) fn clamp_position_to_active_range(&self, position: f64, duration: f64) -> f64 {
        if !position.is_finite() {
            return self.active_start_secs.unwrap_or(0.0).max(0.0);
        }
        let mut target = position.max(0.0);
        if duration.is_finite() && duration > 0.0 {
            target = target.min(duration);
        }
        if let Some(start) = self.active_start_secs {
            target = target.max(start.max(0.0));
        }
        if let Some(end) = self.active_end_secs {
            target = target.min(end);
            if let Some(start) = self.active_start_secs {
                target = target.max(start.max(0.0));
            }
        }
        target
    }

    /// Prepare a [`PlaybackCommand::Load`] and reset per-media snapshot fields.
    pub fn begin_load(
        &mut self,
        source: MediaSource,
        start_position: Option<f64>,
    ) -> PlaybackCommand {
        let start = start_position.filter(|p| p.is_finite() && *p > 0.0);
        let ranged_item = self
            .playlist
            .current()
            .filter(|item| item.has_playback_range())
            .cloned();
        let ranged_title = ranged_item
            .as_ref()
            .map(|item| item.title.clone())
            .filter(|title| !title.trim().is_empty());
        let track_range_start = ranged_item
            .as_ref()
            .and_then(|item| item.start_secs)
            .filter(|value| value.is_finite());
        let track_range_end = ranged_item
            .as_ref()
            .and_then(|item| item.end_secs)
            .filter(|value| value.is_finite() && *value > 0.0);
        let cue_start = ranged_item
            .as_ref()
            .and_then(|item| item.start_secs)
            .filter(|value| value.is_finite());
        let is_user_resume = start.is_some_and(|position| {
            !cue_start.is_some_and(|cue_start| (position - cue_start).abs() < 1e-9)
        });
        self.snapshot.status = PlaybackStatus::Loading;
        self.snapshot.title = ranged_title.unwrap_or_else(|| title_from_source(&source));
        self.snapshot.source = Some(source.clone());
        self.snapshot.position = start.unwrap_or(0.0);
        self.snapshot.duration = 0.0;
        self.snapshot.track_range_start = track_range_start;
        self.snapshot.track_range_end = track_range_end;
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
        self.snapshot.active_skip_prompt = None;
        self.auto_skipped_chapters.clear();
        self.dismissed_skip_chapters.clear();
        self.last_evaluated_chapter = None;
        self.snapshot.bookmarks.clear();
        self.snapshot.ab_loop_a = None;
        self.snapshot.ab_loop_b = None;
        self.clear_live_subtitle_cue();
        self.snapshot.video_transform = VideoTransform::default();
        // --- Video Crop, Export & Danmaku ---
        self.snapshot.video_crop = crate::backend::VideoCropMode::Off;
        self.snapshot.audio_delay = 0.0;
        self.snapshot.has_video = false;
        self.snapshot.metadata = None;
        self.snapshot.last_error = None;
        self.snapshot.stats = MediaStats::default();
        self.snapshot.hwdec_current = String::new();
        self.snapshot.is_favorite = false;
        self.pending_resume = start;
        self.pending_resume_is_user_resume = is_user_resume;
        self.last_persisted_position = start.unwrap_or(0.0);
        self.last_watch_position = start;
        self.pending_watch_secs = 0.0;
        self.active_start_secs = None;
        self.active_end_secs = None;
        self.range_end_reached = false;
        self.range_eof_paused = false;
        self.has_tracks_updated = false;
        self.last_selected_subtitle = None;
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
        self.range_end_reached = false;
        self.range_eof_paused = false;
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

    fn persist_effect(&mut self, position: f64, mark_watched: bool) -> Option<StateEffect> {
        // CUE track offsets share the backing file's URI. Never let them
        // overwrite the full-file resume record (including periodic writes).
        if self.has_active_playback_range() {
            return None;
        }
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
            mark_watched,
        })
    }

    /// Reduce one backend event into snapshot updates and side effects.
    pub fn on_event(&mut self, event: PlaybackEvent) -> Vec<StateEffect> {
        let mut effects = Vec::new();
        let ignore_while_loading = self.snapshot.status == PlaybackStatus::Loading
            && matches!(
                &event,
                PlaybackEvent::PositionChanged { .. }
                    | PlaybackEvent::EndOfFile { .. }
                    | PlaybackEvent::LoadStarted { .. }
                    | PlaybackEvent::StopApplied
            );
        if ignore_while_loading {
            return effects;
        }
        match event {
            PlaybackEvent::StateChanged(status) => {
                let previous = self.snapshot.status;
                self.snapshot.status = status;
                if matches!(status, PlaybackStatus::Stopped | PlaybackStatus::Idle) {
                    self.clear_live_subtitle_cue();
                }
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
                    if let Some(effect) = self.persist_effect(self.snapshot.position, false) {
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
                        if item.has_playback_range() {
                            let start = item.start_secs.unwrap_or(0.0);
                            let end = item.end_secs.unwrap_or(duration);
                            item.duration_secs = Some((end - start).max(0.0));
                        } else {
                            item.duration_secs = Some(duration);
                        }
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
                    && let Some(effect) = self.persist_effect(position, false)
                {
                    effects.push(effect);
                }
                // --- Audiophile Engine: CUE track end boundary ---
                if let Some(end_secs) = self.active_end_secs
                    && !self.range_end_reached
                    && position >= end_secs - 0.05
                {
                    self.range_end_reached = true;
                    effects.push(StateEffect::AutoAdvance);
                }
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::MediaLoaded(meta) => {
                self.clear_live_subtitle_cue();
                let source = self.snapshot.source.clone();
                let current_item: Option<PlaylistItem> = self
                    .playlist
                    .current_index()
                    .and_then(|index| self.playlist.items().get(index))
                    .cloned();
                let is_ranged = current_item
                    .as_ref()
                    .is_some_and(PlaylistItem::has_playback_range);
                let source_title = current_item
                    .as_ref()
                    .map(|item| item.title.clone())
                    .filter(|title| !title.trim().is_empty())
                    .or_else(|| source.as_ref().map(title_from_source));
                let meta_title = (!meta.title.trim().is_empty()).then(|| meta.title.clone());
                let title = if is_ranged {
                    source_title
                        .or(meta_title)
                        .unwrap_or_else(|| "Unknown media".to_string())
                } else {
                    meta_title
                        .or(source_title)
                        .unwrap_or_else(|| "Unknown media".to_string())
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
                self.snapshot.active_skip_prompt = None;
                self.auto_skipped_chapters.clear();
                self.dismissed_skip_chapters.clear();
                self.last_evaluated_chapter = None;

                if let Some(index) = self.playlist.current_index()
                    && let Some(item) = self.playlist.items_mut().get_mut(index)
                {
                    if !item.has_playback_range() {
                        item.title = title.clone();
                    }
                    if item.has_playback_range() {
                        let start = item.start_secs.unwrap_or(0.0);
                        let end = item.end_secs.unwrap_or(self.snapshot.duration);
                        item.duration_secs = Some((end - start).max(0.0));
                    } else {
                        item.duration_secs = Some(self.snapshot.duration);
                    }
                }

                if let Some(start) = self.pending_resume.take() {
                    let is_user_resume = self.pending_resume_is_user_resume;
                    self.pending_resume_is_user_resume = false;
                    self.snapshot.position = start;
                    self.last_persisted_position = start;
                    if is_user_resume {
                        effects.push(StateEffect::Osd(OsdMessage::ResumedAt(format_duration(
                            start,
                        ))));
                    }
                } else {
                    self.pending_resume_is_user_resume = false;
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
            PlaybackEvent::MetadataUpdated {
                title,
                artist,
                album,
            } => {
                let is_ranged = self.snapshot.has_track_range()
                    || self
                        .playlist
                        .current()
                        .is_some_and(PlaylistItem::has_playback_range);
                let new_title = title
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty());
                if let Some(metadata) = self.snapshot.metadata.as_mut() {
                    if !is_ranged && let Some(title) = new_title.as_deref() {
                        metadata.title = title.to_string();
                        self.snapshot.title = title.to_string();
                        if let Some(item) = self
                            .playlist
                            .current_index()
                            .and_then(|index| self.playlist.items_mut().get_mut(index))
                            && !item.has_playback_range()
                        {
                            item.title = title.to_string();
                        }
                    }
                    metadata.artist = artist;
                    metadata.album = album;
                    effects.push(StateEffect::Changed);
                }
            }
            PlaybackEvent::TracksUpdated { audio, subtitle } => {
                let selected_audio = audio.iter().find(|t| t.selected).map(|t| t.id);
                let selected_subtitle_track = subtitle.iter().find(|t| t.selected);
                let selected_subtitle = selected_subtitle_track.map(|t| t.id);
                let selected_subtitle_external =
                    selected_subtitle_track.is_some_and(|t| t.external);
                let subtitle_selection_changed =
                    self.has_tracks_updated && selected_subtitle != self.last_selected_subtitle;
                let reset_live_subtitle_cue =
                    !self.has_tracks_updated || subtitle_selection_changed;
                self.has_tracks_updated = true;
                self.last_selected_subtitle = selected_subtitle;
                if reset_live_subtitle_cue {
                    self.clear_live_subtitle_cue();
                }

                let active_audio = self
                    .snapshot
                    .active_audio_track
                    .filter(|id| audio.iter().any(|t| t.id == *id))
                    .or(selected_audio)
                    .or_else(|| audio.iter().find(|t| t.default).map(|t| t.id))
                    .or_else(|| audio.first().map(|t| t.id));

                let active_subtitle = if selected_subtitle.is_none()
                    && subtitle_selection_changed
                    && self
                        .snapshot
                        .active_subtitle_track
                        .is_some_and(|id| subtitle.iter().any(|t| t.id == id))
                {
                    // mpv previously reported a selected subtitle and now has
                    // none (disabled or deselected); clear instead of keeping
                    // the stale selection.
                    None
                } else {
                    match self.snapshot.active_subtitle_track {
                        Some(id) if subtitle.iter().any(|t| t.id == id) => {
                            if selected_subtitle.is_some()
                                && selected_subtitle != Some(id)
                                && (selected_subtitle_external || subtitle_selection_changed)
                            {
                                selected_subtitle
                            } else {
                                Some(id)
                            }
                        }
                        Some(_) => selected_subtitle,
                        None => selected_subtitle,
                    }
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
                self.snapshot.volume = self.snapshot.capabilities.clamp_volume(volume);
                self.snapshot.muted = muted;
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::SpeedChanged(speed) => {
                self.snapshot.speed = self.snapshot.capabilities.clamp_speed(speed);
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::BufferingChanged { buffering, percent } => {
                self.snapshot.buffering = buffering;
                self.snapshot.buffering_percent = if buffering { percent } else { None };
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::LoadStarted { .. } | PlaybackEvent::StopApplied => {}
            PlaybackEvent::ActiveSubtitleCueChanged {
                text,
                start_secs,
                end_secs,
            } => {
                let text = text.filter(|text| !text.is_empty());
                let sanitize =
                    |value: Option<f64>| value.filter(|value| value.is_finite() && *value >= 0.0);
                let (start, end) = match (sanitize(start_secs), sanitize(end_secs)) {
                    (Some(start), Some(end)) if end > start => (Some(start), Some(end)),
                    _ => (None, None),
                };
                let changed = self.snapshot.live_subtitle_text != text
                    || self.snapshot.live_subtitle_start_secs != start
                    || self.snapshot.live_subtitle_end_secs != end;
                self.snapshot.live_subtitle_text = text;
                self.snapshot.live_subtitle_start_secs = start;
                self.snapshot.live_subtitle_end_secs = end;
                if changed {
                    effects.push(StateEffect::Changed);
                }
            }
            PlaybackEvent::CapabilitiesChanged(capabilities) => {
                self.snapshot.hwdec_capabilities = capabilities.hwdec.clone();
                self.snapshot.hwdec_requested =
                    capabilities.hwdec.resolve(self.snapshot.hwdec_requested);
                self.snapshot.volume = capabilities.clamp_volume(self.snapshot.volume);
                self.snapshot.speed = capabilities.clamp_speed(self.snapshot.speed);
                self.snapshot.capabilities = capabilities;
                effects.push(StateEffect::Changed);
            }
            PlaybackEvent::EndOfFile { reason } => {
                // A delayed natural EOF from a previous file must not restart
                // playback or clobber resume after the user already stopped.
                if reason == EofReason::Eof && self.snapshot.status == PlaybackStatus::Stopped {
                    return effects;
                }
                self.clear_live_subtitle_cue();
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
                    if let Some(effect) = self.persist_effect(0.0, true) {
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
                self.snapshot.active_skip_prompt = None;
                self.last_evaluated_chapter = None;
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
                effects.push(StateEffect::Osd(OsdMessage::ScreenshotSaved(
                    path.display().to_string(),
                )));
            }
            PlaybackEvent::ScreenshotFailed(message) => {
                tracing::warn!(%message, "screenshot failed");
                effects.push(StateEffect::Osd(OsdMessage::ScreenshotFailed(message)));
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
                self.clear_live_subtitle_cue();
                self.snapshot.last_error = Some(message.clone());
                self.snapshot.status = PlaybackStatus::Stopped;
                effects.push(StateEffect::Osd(OsdMessage::Error(message)));
                effects.push(StateEffect::Changed);
            }
        }
        effects
    }
}
