use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

use crossbeam_channel::Receiver;

use crate::backend::{
    AspectRatio, AudioChannelMix, AudioEqPreset, AudioEqualizer, AudioNormalization,
    BackendFeature, CoreError, CustomEqPreset, DeinterlaceMode, EofReason, GaplessAudioMode,
    HwDecCapabilities, HwDecMode, MediaSource, MediaStats, PlaybackBackend, PlaybackCapabilities,
    PlaybackCommand, PlaybackEvent, PlaybackStatus, ReplayGainMode, ScreenshotMode,
    ToneMappingMode, TrackInfo, TrackLabel, TrackType, VideoAdjustments, VideoRotation,
    VideoTransform, clamp_audio_delay, clamp_crossfade_secs, clamp_replaygain_preamp_db,
    clamp_video_adjustment, clamp_video_pan, clamp_video_zoom, format_duration,
};
use crate::chapters::{
    ActiveSkipPrompt, ChapterSkipConfig, ChapterSkipKind, SkipChapterMode, classify_chapter,
};
use crate::config::{
    AppearanceConfig, Config, NetworkConfig, normalize_language_codes, profile_names_equal,
    reserve_next_screenshot_path,
};
use crate::library::{ExistingMediaFingerprint, MediaKind, ScannedMediaItem, classify_media_path};
// --- Profiles & Workflow ---
use crate::playlist::{
    Playlist, PlaylistItem, PlaylistNavigationCheckpoint, QueueSortBy, RepeatMode,
    discover_siblings, find_media_in_dir, format_m3u, is_media_path, parse_m3u, title_from_source,
};
use crate::profiles::{
    PlaybackProfile, ProfileMatchContext, ProfileOverrides, best_matching_profile_index,
    color_transfer_is_hdr, media_source_is_network,
};
use crate::storage::{
    Bookmark, CustomSmartPlaylist, CustomSmartPlaylistDraft, FavoriteEntry, HistoryEntry,
    LibraryDb, LibraryFolder, LibraryItem, LibrarySortBy, PlaybackStatsSummary, PlaylistRecord,
    ResumeEntry, SAVED_QUEUE_NAME, SmartPlaylistKind, VideoMetadataProbeCursor,
    VideoMetadataUpdateOutcome,
};
use crate::stream::StreamQuality;
// --- Subtitle Study Tools ---
use crate::subtitles::{
    SubtitleCue, SubtitleDocument, SubtitleFormat, normalize_codepage, shift_subtitle_file,
};
use crate::visualizer::VisualizerMode;

use super::{
    GlobalSearchHit, GlobalSearchKind, MAX_SUBTITLE_DELAY_SECS, OsdMessage, PlayerSnapshot,
    PlayerState, SleepTimerAction, SleepTimerMode, SleepTimerSnapshot, StateEffect, crossfade_gain,
    resume_decision,
};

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
    Osd(OsdMessage),
    /// Non-blocking notification (e.g. automatic chapter skip).
    Notice(String),
    /// Sleep timer expired with `SleepTimerAction::Quit`; the UI should close cleanly.
    SleepTimerTriggeredQuit,
    // --- Profiles & Workflow ---
    /// Sleep timer expired with `SleepTimerAction::Suspend`.
    SleepTimerTriggeredSuspend,
    /// Sleep timer expired with `SleepTimerAction::LockScreen`.
    SleepTimerTriggeredLockScreen,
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
    capabilities: PlaybackCapabilities,
    hwdec_capabilities: HwDecCapabilities,
    warned_unsupported_features: HashSet<BackendFeature>,
    warned_unsupported_commands: HashSet<std::mem::Discriminant<PlaybackCommand>>,
    state: PlayerState,
    pending_track_restore: Option<ResumeEntry>,
    pending_audio_languages: Option<String>,
    pending_subtitle_languages: Option<String>,
    pending_external_subtitles: Vec<PathBuf>,
    is_shutdown: bool,
    // --- Audiophile Engine ---
    last_crossfade_gain: f32,
    // --- Subtitle Study Tools ---
    loaded_subtitle: Option<LoadedSubtitle>,
    subtitle_document_revision: u64,
    embedded_subtitle: Option<EmbeddedSubtitle>,
    embedded_subtitle_media_generation: u64,
    // --- Profiles & Workflow ---
    profile_overrides: Option<ProfileOverrides>,
    profile_manual_pin_uri: Option<String>,
    profile_stats_evaluated: Option<(u32, bool)>,
    pre_profile_audio_eq: Option<AudioEqualizer>,
    /// Number of backend transition markers (`LoadStarted`/`StopApplied`)
    /// still expected before events are known to belong to the current state.
    pending_backend_markers: usize,
    backend_sequences_events: bool,
    /// Preserve an explicit pause requested while loading (or across a live
    /// stream quality reload) once the backend reports `MediaLoaded`.
    pending_load_pause: bool,
}

// --- Subtitle Study Tools ---
struct LoadedSubtitle {
    path: PathBuf,
    document: SubtitleDocument,
}

/// Parsed transcript for the selected embedded text subtitle. Kept separate
/// from [`LoadedSubtitle`] because embedded documents have no writable
/// external path.
struct EmbeddedSubtitle {
    track_id: i64,
    document: SubtitleDocument,
}

fn embedded_stream_ordinal(tracks: &[TrackInfo], track_id: i64) -> Option<usize> {
    tracks
        .iter()
        .filter(|track| track.track_type == TrackType::Subtitle && !track.external)
        .position(|track| track.id == track_id)
}

fn canonical_language_code(code: &str) -> String {
    let lower = code.trim().to_ascii_lowercase();
    let base = lower.split(['-', '_']).next().unwrap_or(lower.as_str());
    match base {
        "en" | "eng" => "en",
        "ja" | "jpn" => "ja",
        "zh" | "chi" | "zho" | "chs" | "cht" | "cmn" | "yue" | "sc" | "tc" => "zh",
        "ko" | "kor" => "ko",
        "fr" | "fre" | "fra" => "fr",
        "de" | "ger" | "deu" => "de",
        "es" | "spa" => "es",
        "it" | "ita" => "it",
        "pt" | "por" => "pt",
        "ru" | "rus" => "ru",
        "ar" | "ara" => "ar",
        "nl" | "dut" | "nld" => "nl",
        "sv" | "swe" => "sv",
        "pl" | "pol" => "pl",
        "tr" | "tur" => "tr",
        "uk" | "ukr" => "uk",
        "cs" | "cze" | "ces" => "cs",
        "el" | "gre" | "ell" => "el",
        "he" | "heb" => "he",
        "hi" | "hin" => "hi",
        "th" | "tha" => "th",
        "vi" | "vie" => "vi",
        "id" | "ind" => "id",
        other => other,
    }
    .to_string()
}

fn language_matches(preferred: &str, track_language: &str) -> bool {
    let preferred = canonical_language_code(preferred);
    let track = canonical_language_code(track_language);
    if preferred.is_empty() || track.is_empty() {
        return false;
    }
    preferred == track
        || (preferred.len() >= 2
            && track.len() >= 2
            && (preferred.starts_with(&track) || track.starts_with(&preferred)))
}

fn first_track_for_languages(tracks: &[TrackInfo], preferred_languages: &str) -> Option<i64> {
    let preferences: Vec<&str> = preferred_languages
        .split(',')
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .collect();
    if preferences.is_empty() {
        return None;
    }
    for preferred in preferences {
        if let Some(track) = tracks.iter().find(|track| {
            track
                .lang
                .as_deref()
                .is_some_and(|language| language_matches(preferred, language))
        }) {
            return Some(track.id);
        }
    }
    None
}

impl PlaybackController {
    pub fn new(backend: Arc<dyn PlaybackBackend>, db: LibraryDb, mut config: Config) -> Self {
        let capabilities = backend.capabilities();
        let hwdec_capabilities = capabilities.hwdec.clone();
        // Unsupported persisted hardware decoding and out-of-range volume/speed
        // selections (base config or profile overrides) normalize for this
        // backend so UI, effective state and subsequent saves all agree.
        config.normalize_for_capabilities(&capabilities);
        let mut state = PlayerState::new(&config);
        state.snapshot.capabilities = capabilities.clone();
        state.snapshot.hwdec_capabilities = hwdec_capabilities.clone();
        state.snapshot.hwdec_requested = hwdec_capabilities.resolve(state.snapshot.hwdec_requested);
        let backend_sequences_events = backend.sequences_events();
        Self {
            backend,
            db,
            config,
            config_path: None,
            capabilities,
            hwdec_capabilities,
            warned_unsupported_features: HashSet::new(),
            warned_unsupported_commands: HashSet::new(),
            state,
            pending_track_restore: None,
            pending_audio_languages: None,
            pending_subtitle_languages: None,
            pending_external_subtitles: Vec::new(),
            is_shutdown: false,
            // --- Audiophile Engine ---
            last_crossfade_gain: 1.0,
            // --- Subtitle Study Tools ---
            loaded_subtitle: None,
            subtitle_document_revision: 0,
            embedded_subtitle: None,
            embedded_subtitle_media_generation: 0,
            // --- Profiles & Workflow ---
            profile_overrides: None,
            profile_manual_pin_uri: None,
            profile_stats_evaluated: None,
            pre_profile_audio_eq: None,
            pending_backend_markers: 0,
            backend_sequences_events,
            pending_load_pause: false,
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

    pub fn hwdec_capabilities(&self) -> &HwDecCapabilities {
        &self.hwdec_capabilities
    }

    /// Feature, hwdec, volume and speed capabilities of the active backend.
    pub fn capabilities(&self) -> &PlaybackCapabilities {
        &self.capabilities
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

    // --- Profiles & Workflow ---
    /// Recent resumable history entries for the Welcome screen shelf.
    pub fn recent_in_progress(&self, limit: usize) -> Vec<HistoryEntry> {
        match self.db.recent_in_progress(limit) {
            Ok(entries) => entries,
            Err(err) => {
                tracing::warn!(%err, "failed to load in-progress history");
                Vec::new()
            }
        }
    }

    // ------------------------------------------------------------------
    // Internal helpers
    // ------------------------------------------------------------------

    fn apply_capabilities(&mut self, capabilities: PlaybackCapabilities) {
        self.hwdec_capabilities = capabilities.hwdec.clone();
        self.config.normalize_for_capabilities(&capabilities);
        self.capabilities = capabilities;
        self.warned_unsupported_features.clear();
        self.warned_unsupported_commands.clear();
    }

    pub(super) fn send_command(&mut self, command: PlaybackCommand) -> Result<(), CoreError> {
        if !self.capabilities.supports_command(&command) {
            if let Some(feature) = command.required_feature() {
                if self.warned_unsupported_features.insert(feature) {
                    tracing::warn!(
                        feature = %feature,
                        command = ?command,
                        "playback backend does not support feature; skipping command"
                    );
                }
            } else {
                let discriminant = std::mem::discriminant(&command);
                if self.warned_unsupported_commands.insert(discriminant) {
                    tracing::warn!(
                        command = ?command,
                        "playback backend does not support command; skipping command"
                    );
                }
            }
            return Ok(());
        }
        let expects_marker = self.backend_sequences_events
            && matches!(
                &command,
                PlaybackCommand::Load { .. } | PlaybackCommand::Stop
            );
        let result = self.backend.send_command(command);
        match &result {
            Ok(()) if expects_marker => self.pending_backend_markers += 1,
            Ok(()) => {}
            Err(err) => {
                tracing::warn!(%err, "failed to send playback command");
                self.state.snapshot.last_error = Some(err.to_string());
            }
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
        if self.state.snapshot.status == PlaybackStatus::Stopped
            || self.state.has_active_playback_range()
            || self
                .state
                .playlist
                .current()
                .is_some_and(PlaylistItem::has_playback_range)
        {
            return false;
        }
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
        // Profiles alter backend state directly; restore the base setup before
        // discarding the queue state that tracks those overrides.
        if self.profile_overrides.is_some() || self.state.snapshot.active_profile.is_some() {
            let _ = self.apply_profile_state(None, None);
        }
        let snapshot = &mut self.state.snapshot;
        snapshot.status = PlaybackStatus::Idle;
        snapshot.source = None;
        snapshot.title = String::new();
        snapshot.position = 0.0;
        snapshot.duration = 0.0;
        snapshot.track_range_start = None;
        snapshot.track_range_end = None;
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
        snapshot.active_skip_prompt = None;
        snapshot.bookmarks.clear();
        snapshot.ab_loop_a = None;
        snapshot.ab_loop_b = None;
        snapshot.video_transform = VideoTransform::default();
        // --- Video Crop, Export & Danmaku ---
        snapshot.video_crop = crate::backend::VideoCropMode::Off;
        snapshot.audio_delay = 0.0;
        snapshot.has_video = false;
        snapshot.metadata = None;
        snapshot.stats = MediaStats::default();
        snapshot.hwdec_current = String::new();
        snapshot.is_favorite = false;
        // --- Subtitle Study Tools ---
        snapshot.sentence_repeat = false;
        snapshot.live_subtitle_text = None;
        snapshot.live_subtitle_start_secs = None;
        snapshot.live_subtitle_end_secs = None;
        self.state.pending_resume = None;
        self.state.pending_resume_is_user_resume = false;
        self.state.last_persisted_position = 0.0;
        self.state.last_watch_position = None;
        self.state.pending_watch_secs = 0.0;
        self.pending_load_pause = false;
        self.state.auto_skipped_chapters.clear();
        self.state.dismissed_skip_chapters.clear();
        self.state.last_evaluated_chapter = None;
        self.state.active_start_secs = None;
        self.state.active_end_secs = None;
        self.state.range_end_reached = false;
        self.state.range_eof_paused = false;
        self.pending_track_restore = None;
        self.pending_audio_languages = None;
        self.pending_subtitle_languages = None;
        self.pending_external_subtitles.clear();
        // --- Profiles & Workflow ---
        snapshot.active_profile = None;
        self.embedded_subtitle_media_generation =
            self.embedded_subtitle_media_generation.wrapping_add(1);
        self.clear_subtitle_document();
        self.profile_overrides = None;
        self.profile_manual_pin_uri = None;
        self.profile_stats_evaluated = None;
        self.pre_profile_audio_eq = None;
        self.sync_crossfade_gain();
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

    /// True when the backing file is genuinely loaded and ready for an
    /// in-place same-source CUE seek rather than a full `Load`.
    fn can_switch_same_source_cue(&self, item: &PlaylistItem) -> bool {
        self.state.snapshot.source.as_ref() == Some(&item.source)
            && self.state.snapshot.status.is_active()
            && self.state.snapshot.metadata.is_some()
            && self.pending_backend_markers == 0
            && item.has_playback_range()
    }

    /// Load playlist entry `index`, optionally resuming from the database.
    fn load_index(&mut self, index: usize, allow_resume: bool) -> Vec<ControllerEvent> {
        self.load_index_with_mode(index, allow_resume, false, None)
    }

    fn load_index_with_mode(
        &mut self,
        index: usize,
        allow_resume: bool,
        natural_advance: bool,
        rollback: Option<&PlaylistNavigationCheckpoint>,
    ) -> Vec<ControllerEvent> {
        let Some(item) = self.state.playlist.get(index).cloned() else {
            return Vec::new();
        };
        if !self.capabilities.supports_source(&item.source) {
            let feature = PlaybackCapabilities::source_feature(&item.source);
            if self.warned_unsupported_features.insert(feature) {
                tracing::warn!(
                    feature = %feature,
                    "playback backend does not support media source; skipping load"
                );
            }
            let err = CoreError::UnsupportedFeature(feature);
            return vec![ControllerEvent::Osd(OsdMessage::Error(err.to_string()))];
        }
        self.pending_load_pause = false;
        if self.can_switch_same_source_cue(&item) {
            return self.switch_same_source_cue(index, item, natural_advance, rollback);
        }
        self.pending_external_subtitles.clear();
        let same_as_current = self.state.snapshot.source.as_ref() == Some(&item.source)
            && self.state.snapshot.status.is_active();
        let old_item_active =
            self.state.snapshot.source.is_some() && self.state.snapshot.status.is_active();
        if old_item_active {
            self.flush_watch_time();
            if !same_as_current {
                self.save_current_position();
            }
        }

        let is_cue_track = item.has_playback_range();
        let resume_entry = if !is_cue_track && allow_resume && self.config.resume_playback {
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
        let start = if is_cue_track {
            item.start_secs
        } else {
            resume_entry
                .as_ref()
                .and_then(|entry| resume_decision(entry.position_secs, entry.duration_secs))
        };

        // --- Profiles & Workflow ---
        let source_changed = self.state.snapshot.source.as_ref() != Some(&item.source);
        let mut profile_events = Vec::new();
        if source_changed {
            self.profile_manual_pin_uri = None;
            if !self.config.auto_profiles_enabled
                && (self.profile_overrides.is_some()
                    || self.state.snapshot.active_profile.is_some())
            {
                profile_events = self
                    .apply_profile_state(None, None)
                    .into_iter()
                    .filter(|event| !matches!(event, ControllerEvent::Osd(_)))
                    .collect();
            }
        }
        self.profile_stats_evaluated = None;

        self.state.playlist.select(index);
        let command = self.state.begin_load(item.source.clone(), start);
        self.pending_audio_languages = None;
        self.pending_subtitle_languages = None;
        self.state
            .set_playback_range(item.start_secs, item.end_secs);
        // Evaluate path/media-kind/network profile criteria before issuing
        // Load so preferred languages and hwdec are in effect when libmpv
        // opens the file. MediaLoaded/StatsUpdated refine resolution/HDR.
        profile_events.extend(self.evaluate_auto_profile());
        // A new load always starts at full gain; clear any fade-out left on
        // the previous track before issuing the load command.
        self.sync_crossfade_gain();
        // --- Subtitle Study Tools ---
        self.embedded_subtitle_media_generation =
            self.embedded_subtitle_media_generation.wrapping_add(1);
        self.clear_subtitle_document();
        self.state.snapshot.sentence_repeat = false;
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
        // --- Profiles & Workflow ---
        events.extend(profile_events);
        if let Err(err) = self.send_command(command) {
            events.push(ControllerEvent::Osd(OsdMessage::Error(err.to_string())));
        }
        events
    }

    fn clamp_cue_start_position(item: &PlaylistItem, duration: f64) -> f64 {
        let start = item.start_secs.filter(|value| value.is_finite());
        let end = item
            .end_secs
            .filter(|value| value.is_finite() && *value > 0.0);
        let mut target = start.unwrap_or(0.0).max(0.0);
        if duration.is_finite() && duration > 0.0 {
            target = target.min(duration);
        }
        if let Some(start) = start {
            target = target.max(start.max(0.0));
        }
        if let Some(end) = end {
            target = target.min(end);
            if let Some(start) = start {
                target = target.max(start.max(0.0));
            }
        }
        target
    }

    /// Switch between CUE tracks in the same backing file without issuing a
    /// new `Load`. Naturally contiguous boundaries advance silently; explicit
    /// jumps and non-contiguous boundaries seek to the track's absolute start.
    fn switch_same_source_cue(
        &mut self,
        index: usize,
        item: PlaylistItem,
        natural_advance: bool,
        rollback: Option<&PlaylistNavigationCheckpoint>,
    ) -> Vec<ControllerEvent> {
        let previous_position = self.state.snapshot.position;
        let contiguous = natural_advance
            && self.state.range_end_reached
            && self.state.active_end_secs.is_some()
            && item
                .start_secs
                .is_some_and(|start| (start - previous_position).abs() <= 0.25);
        let was_paused = self.state.snapshot.status == PlaybackStatus::Paused;
        let duration = self.state.snapshot.duration;

        // Previous-track A-B/sentence loops must not leak into the next CUE
        // track. Clear the backend loop only when one is actually active and
        // before any seek, without emitting a user-facing "cleared" OSD.
        let loop_active = self.state.snapshot.ab_loop_a.is_some()
            || self.state.snapshot.ab_loop_b.is_some()
            || self.state.snapshot.sentence_repeat;
        if loop_active {
            self.state.snapshot.ab_loop_a = None;
            self.state.snapshot.ab_loop_b = None;
            self.state.snapshot.sentence_repeat = false;
            let _ = self.send_command(PlaybackCommand::SetAbLoop { a: None, b: None });
        }

        let seek_target = if contiguous {
            None
        } else {
            let target = Self::clamp_cue_start_position(&item, duration);
            if let Err(err) = self.send_command(PlaybackCommand::SeekAbsolute(target)) {
                if let Some(checkpoint) = rollback {
                    self.state.playlist.restore_navigation(checkpoint);
                }
                return vec![ControllerEvent::Osd(OsdMessage::Error(err.to_string()))];
            }
            Some(target)
        };

        if self.state.snapshot.status.is_active() {
            self.flush_watch_time();
        }
        self.save_current_position();
        self.state.playlist.select(index);
        self.state
            .set_playback_range(item.start_secs, item.end_secs);
        let title = if item.title.trim().is_empty() {
            title_from_source(&item.source)
        } else {
            item.title.clone()
        };
        self.state.snapshot.title = title.clone();
        if let Some(metadata) = self.state.snapshot.metadata.as_mut() {
            metadata.title = title.clone();
        }
        self.state.snapshot.sentence_repeat = false;
        self.state.clear_live_subtitle_cue();
        self.state.pending_resume = None;
        self.state.pending_resume_is_user_resume = false;
        self.pending_track_restore = None;
        self.pending_audio_languages = None;
        self.pending_subtitle_languages = None;
        if duration.is_finite()
            && duration > 0.0
            && let Some(current) = self.state.playlist.items_mut().get_mut(index)
        {
            let start = current.start_secs.unwrap_or(0.0);
            let end = current.end_secs.unwrap_or(duration);
            current.duration_secs = Some((end - start).max(0.0));
        }
        self.state.last_watch_position = Some(self.state.snapshot.position);
        self.state.pending_watch_secs = 0.0;
        self.reload_bookmarks_for_source(&item.source);
        self.refresh_current_favorite();
        self.sync_crossfade_gain();

        let mut events = vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::StateChanged,
        ];
        if let Some(target) = seek_target {
            self.state.note_seek(target);
        }
        if was_paused {
            if let Err(err) = self.send_command(PlaybackCommand::Play) {
                events.push(ControllerEvent::Osd(OsdMessage::Error(err.to_string())));
            } else {
                self.state.snapshot.status = PlaybackStatus::Playing;
                self.state.last_watch_position = Some(self.state.snapshot.position);
            }
        }
        if contiguous {
            self.state.last_persisted_position = self.state.snapshot.position;
        }
        if let Err(err) = self
            .db
            .record_play(&item.source.storage_uri(), &title, duration)
        {
            tracing::warn!(%err, "failed to record playback history");
        }
        events.push(ControllerEvent::HistoryChanged);
        events
    }

    fn advance_after_end(&mut self) -> Vec<ControllerEvent> {
        let checkpoint = self.state.playlist.navigation_checkpoint();
        match self.state.playlist.next_after_end() {
            Some(index) => self.load_index_with_mode(index, false, true, Some(&checkpoint)),
            None => {
                if self.state.active_end_secs.is_some() {
                    let _ = self.send_command(PlaybackCommand::Stop);
                    self.pending_audio_languages = None;
                    self.pending_subtitle_languages = None;
                }
                self.state.snapshot.status = PlaybackStatus::Stopped;
                self.state.range_eof_paused = false;
                self.state.last_watch_position = None;
                self.state.clear_live_subtitle_cue();
                self.sync_crossfade_gain();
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
        // --- Audiophile Engine: expand CUE sheets before sibling discovery ---
        if let MediaSource::LocalPath(path) = &normalized
            && path.is_file()
            && crate::cue::is_cue_path(path)
        {
            return self.load_playlist_and_play(vec![normalized.clone()], 0);
        }
        let sources: Vec<MediaSource> = match &normalized {
            MediaSource::LocalPath(path) if path.is_dir() => find_media_in_dir(path)
                .into_iter()
                .map(MediaSource::LocalPath)
                .collect(),
            MediaSource::LocalPath(path) => {
                if !path.exists() {
                    return vec![ControllerEvent::Osd(OsdMessage::FileNotFound(
                        path.display().to_string(),
                    ))];
                }
                if !path.is_file() {
                    return vec![ControllerEvent::Osd(OsdMessage::NotAMediaFile(
                        path.display().to_string(),
                    ))];
                }
                if !is_media_path(path) {
                    return vec![ControllerEvent::Osd(OsdMessage::UnsupportedMediaFile(
                        path.display().to_string(),
                    ))];
                }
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
            return vec![ControllerEvent::Osd(OsdMessage::NoPlayableMedia)];
        }
        let target_index = sources
            .iter()
            .position(|candidate| candidate == &normalized)
            .unwrap_or(0);
        self.load_playlist_and_play(sources, target_index)
    }

    /// Open one or more explicit sources. A single local file keeps sibling
    /// discovery; multi-path invocations (CLI, IPC, drag-and-drop) expand each
    /// path explicitly and deduplicate the result instead of adding siblings.
    pub fn open_sources(&mut self, mut sources: Vec<MediaSource>) -> Vec<ControllerEvent> {
        if sources.is_empty() {
            return Vec::new();
        }
        if sources.len() == 1 {
            return self.open_source(sources.remove(0));
        }
        let items = self.expand_explicit_sources(sources);
        if items.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::NoPlayableMedia)];
        }
        self.state.playlist.set_items(items);
        self.load_index(0, true)
    }

    /// Batch version of [`Self::open_sources`] carrying external subtitles to
    /// attach after the first media load.
    pub fn open_sources_with_subtitles(
        &mut self,
        sources: Vec<MediaSource>,
        subtitles: Vec<PathBuf>,
    ) -> Vec<ControllerEvent> {
        self.pending_external_subtitles.clear();
        let events = self.open_sources(sources);
        let opened = events.contains(&ControllerEvent::PlaylistChanged)
            && !self.state.playlist.is_empty()
            && self.state.snapshot.source.is_some();
        if opened {
            self.pending_external_subtitles = subtitles;
        } else {
            self.pending_external_subtitles.clear();
        }
        events
    }

    /// Open a source and attach external subtitle files once the media has
    /// finished loading (avoids racing `MediaLoaded` during drag-and-drop).
    pub fn open_source_with_subtitles(
        &mut self,
        source: MediaSource,
        subtitles: Vec<PathBuf>,
    ) -> Vec<ControllerEvent> {
        self.open_sources_with_subtitles(vec![source], subtitles)
    }

    /// Expand an explicit batch of sources without sibling discovery.
    /// Directories expand to their contained media files; missing or
    /// unrecognized local paths are ignored rather than redirected to a
    /// sibling. Identical entries are deduplicated preserving order.
    fn expand_explicit_sources(&self, sources: Vec<MediaSource>) -> Vec<PlaylistItem> {
        let mut items = Vec::new();
        for source in sources {
            match source {
                MediaSource::LocalPath(path) => {
                    if path.is_dir() {
                        for file in find_media_in_dir(&path) {
                            let normalized = std::fs::canonicalize(&file)
                                .map(MediaSource::LocalPath)
                                .unwrap_or(MediaSource::LocalPath(file));
                            items.extend(self.expand_sources_to_items(std::iter::once(normalized)));
                        }
                    } else if path.is_file() && is_media_path(&path) {
                        let normalized = std::fs::canonicalize(&path)
                            .map(MediaSource::LocalPath)
                            .unwrap_or(MediaSource::LocalPath(path));
                        items.extend(self.expand_sources_to_items(std::iter::once(normalized)));
                    }
                }
                other => items.extend(self.expand_sources_to_items(std::iter::once(other))),
            }
        }
        let mut seen = HashSet::new();
        items.retain(|item| {
            seen.insert((
                item.source.clone(),
                item.start_secs.map(f64::to_bits),
                item.end_secs.map(f64::to_bits),
            ))
        });
        items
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
        let mut items = Vec::new();
        let mut remapped_start = None;
        for (source_index, source) in sources.into_iter().enumerate() {
            if source_index == start_index && remapped_start.is_none() {
                remapped_start = Some(items.len());
            }
            items.extend(self.expand_sources_to_items(std::iter::once(source)));
        }
        if items.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::NoPlayableMedia)];
        }
        self.state.playlist.set_items(items);
        let index = remapped_start
            .unwrap_or(start_index)
            .min(self.state.playlist.len() - 1);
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
        let items = self.expand_explicit_sources(sources);
        if items.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::NoPlayableMedia)];
        }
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
        let items = self.expand_sources_to_items(vec![source]);
        let Some(first) = items.first() else {
            return vec![ControllerEvent::Osd(OsdMessage::NoPlayableMedia)];
        };
        let _ = first;
        let index = self.state.playlist.len();
        self.state.playlist.extend(items);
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
        self.pending_load_pause = false;
        if self.state.range_eof_paused {
            return self.resume_after_range_eof();
        }
        match self.state.snapshot.status {
            PlaybackStatus::Paused => {
                if let Err(err) = self.send_command(PlaybackCommand::Play) {
                    return vec![ControllerEvent::Osd(OsdMessage::Error(err.to_string()))];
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

    fn resume_after_range_eof(&mut self) -> Vec<ControllerEvent> {
        let checkpoint = self.state.playlist.navigation_checkpoint();
        match self.state.playlist.next_after_end() {
            Some(index) => self.load_index_with_mode(index, false, true, Some(&checkpoint)),
            None => {
                if self.state.snapshot.source.is_none()
                    || self.state.snapshot.status == PlaybackStatus::Stopped
                {
                    return Vec::new();
                }
                self.flush_watch_time();
                self.save_current_position();
                let _ = self.send_command(PlaybackCommand::Stop);
                self.pending_audio_languages = None;
                self.pending_subtitle_languages = None;
                self.state.snapshot.status = PlaybackStatus::Stopped;
                self.state.range_end_reached = false;
                self.state.range_eof_paused = false;
                self.state.last_watch_position = None;
                self.state.pending_resume = None;
                self.state.pending_resume_is_user_resume = false;
                self.state.clear_live_subtitle_cue();
                self.sync_crossfade_gain();
                vec![ControllerEvent::StateChanged]
            }
        }
    }

    pub fn pause(&mut self) -> Vec<ControllerEvent> {
        match self.state.snapshot.status {
            PlaybackStatus::Playing => {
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
            }
            PlaybackStatus::Loading => {
                let _ = self.send_command(PlaybackCommand::Pause);
                self.state.snapshot.status = PlaybackStatus::Paused;
                self.state.last_watch_position = None;
                self.pending_load_pause = true;
                vec![ControllerEvent::StateChanged]
            }
            _ => Vec::new(),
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
        if self.state.snapshot.source.is_none()
            || self.state.snapshot.status == PlaybackStatus::Stopped
        {
            return Vec::new();
        }
        self.flush_watch_time();
        self.save_current_position();
        let _ = self.send_command(PlaybackCommand::Stop);
        self.pending_audio_languages = None;
        self.pending_subtitle_languages = None;
        self.pending_load_pause = false;
        self.state.snapshot.status = PlaybackStatus::Stopped;
        self.state.snapshot.position = 0.0;
        self.state.clear_live_subtitle_cue();
        self.state.pending_resume = None;
        self.state.pending_resume_is_user_resume = false;
        self.state.range_eof_paused = false;
        self.state.last_persisted_position = 0.0;
        self.state.last_watch_position = None;
        self.sync_crossfade_gain();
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
        let target = self.state.clamp_position_to_active_range(seconds, duration);
        let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
        self.state.note_seek(target);
        let display_target = self.state.snapshot.display_position();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Seek(format_duration(display_target))),
        ]
    }

    pub fn seek_track_relative(&mut self, seconds: f64) -> Vec<ControllerEvent> {
        if self.state.snapshot.source.is_none() || !seconds.is_finite() {
            return Vec::new();
        }
        let target = self.state.snapshot.display_to_absolute_position(seconds);
        self.seek_absolute(target)
    }

    pub fn seek_relative(&mut self, delta_secs: f64) -> Vec<ControllerEvent> {
        if self.state.snapshot.source.is_none() || !delta_secs.is_finite() {
            return Vec::new();
        }
        let duration = self.state.snapshot.duration;
        let target = self
            .state
            .clamp_position_to_active_range(self.state.snapshot.position + delta_secs, duration);
        let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
        self.state.note_seek(target);
        let display_target = self.state.snapshot.display_position();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SeekRelative {
                delta_secs: delta_secs.round() as i64,
                target: format_duration(display_target),
            }),
        ]
    }

    // ------------------------------------------------------------------
    // Volume, speed, tracks, subtitles, hardware decoding
    // ------------------------------------------------------------------

    pub fn set_volume(&mut self, volume: f64) -> Vec<ControllerEvent> {
        let volume = self.capabilities.clamp_volume(volume);
        let _ = self.send_command(PlaybackCommand::SetVolume(volume));
        self.state.snapshot.volume = volume;
        self.config.volume = volume;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Volume(volume)),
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
                OsdMessage::Muted
            } else {
                OsdMessage::Unmuted
            }),
        ]
    }

    pub fn toggle_mute(&mut self) -> Vec<ControllerEvent> {
        let muted = !self.state.snapshot.muted;
        self.set_muted(muted)
    }

    pub fn set_speed(&mut self, speed: f64) -> Vec<ControllerEvent> {
        let speed = self.capabilities.clamp_speed(speed);
        let _ = self.send_command(PlaybackCommand::SetSpeed(speed));
        self.state.snapshot.speed = speed;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Speed(speed)),
        ]
    }

    pub fn adjust_speed(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let target = self.state.snapshot.speed + delta;
        self.set_speed(target)
    }

    pub fn reset_speed(&mut self) -> Vec<ControllerEvent> {
        self.set_speed(1.0)
    }

    fn track_label(tracks: &[TrackInfo], id: Option<i64>) -> Option<TrackLabel> {
        id.map(|id| {
            tracks
                .iter()
                .find(|track| track.id == id)
                .map(TrackInfo::label_info)
                .unwrap_or(TrackLabel {
                    parts: Vec::new(),
                    id,
                    external: false,
                })
        })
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
        self.pending_audio_languages = None;
        let _ = self.send_command(PlaybackCommand::SetAudioTrack(id));
        self.state.snapshot.active_audio_track = id;
        let label = Self::track_label(&self.state.snapshot.audio_tracks, id);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::AudioTrack(label)),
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
        self.pending_subtitle_languages = None;
        if let Some(id) = id
            && self.state.snapshot.active_secondary_subtitle_track == Some(id)
        {
            let _ = self.send_command(PlaybackCommand::SetSecondarySubtitleTrack(None));
            self.state.snapshot.active_secondary_subtitle_track = None;
        }
        let previous = self.state.snapshot.active_subtitle_track;
        let _ = self.send_command(PlaybackCommand::SetSubtitleTrack(id));
        self.state.snapshot.active_subtitle_track = id;
        if previous != id {
            self.state.clear_live_subtitle_cue();
        }
        self.sync_loaded_subtitle_with_track();
        let label = Self::track_label(&self.state.snapshot.subtitle_tracks, id);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitleTrack(label)),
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
        let primary_before = self.state.snapshot.active_subtitle_track;
        if let Some(id) = id
            && self.state.snapshot.active_subtitle_track == Some(id)
        {
            let _ = self.send_command(PlaybackCommand::SetSubtitleTrack(None));
            self.state.snapshot.active_subtitle_track = None;
        }
        let _ = self.send_command(PlaybackCommand::SetSecondarySubtitleTrack(id));
        self.state.snapshot.active_secondary_subtitle_track = id;
        if primary_before != self.state.snapshot.active_subtitle_track {
            self.state.clear_live_subtitle_cue();
        }
        self.sync_loaded_subtitle_with_track();
        let label = Self::track_label(&self.state.snapshot.subtitle_tracks, id);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SecondarySubtitleTrack(label)),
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
        // --- Subtitle Study Tools ---
        // Selection is bound once libmpv reports the chosen external track in
        // `TracksUpdated` (`external-filename`), never by guessing here.
        self.state.clear_live_subtitle_cue();
        let _ = self.send_command(PlaybackCommand::AddExternalSubtitle(path));
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitleLoaded(name)),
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
            ControllerEvent::Osd(OsdMessage::SubtitleDelay(delay)),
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
        let base_scale = self.state.snapshot.subtitle_scale;
        let scale = ((base_scale + delta).clamp(0.5, 2.5) * 100.0).round() / 100.0;
        self.state.snapshot.subtitle_scale = scale;
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.subtitle_scale = Some(scale);
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    subtitle_scale: Some(scale),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.subtitles.scale = scale;
            self.persist_config_best_effort();
        }
        let mut style = self.config.subtitles.clone();
        style.scale = scale;
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(style));
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitleScale(f64::from(scale) * 100.0)),
        ]
    }

    pub fn reset_subtitle_scale(&mut self) -> Vec<ControllerEvent> {
        let scale = 1.0;
        self.state.snapshot.subtitle_scale = scale;
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.subtitle_scale = Some(scale);
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    subtitle_scale: Some(scale),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.subtitles.scale = scale;
            self.persist_config_best_effort();
        }
        let mut style = self.config.subtitles.clone();
        style.scale = scale;
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(style));
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitleScale(100.0)),
        ]
    }

    pub fn adjust_subtitle_pos(&mut self, delta: i32) -> Vec<ControllerEvent> {
        let pos = (i32::from(self.config.subtitles.pos) + delta).clamp(0, 100) as u8;
        self.config.subtitles.pos = pos;
        self.state.snapshot.subtitle_pos = pos;
        let style = self
            .build_profile_effective_config(self.profile_overrides.as_ref())
            .subtitles;
        self.state.snapshot.subtitle_scale = style.scale;
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(style));
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitlePosition(i32::from(pos))),
        ]
    }

    pub fn reset_subtitle_pos(&mut self) -> Vec<ControllerEvent> {
        self.config.subtitles.pos = 100;
        self.state.snapshot.subtitle_pos = 100;
        let style = self
            .build_profile_effective_config(self.profile_overrides.as_ref())
            .subtitles;
        self.state.snapshot.subtitle_scale = style.scale;
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(style));
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitlePosition(100)),
        ]
    }

    // ------------------------------------------------------------------
    // Chapters
    // ------------------------------------------------------------------

    pub fn jump_to_chapter(&mut self, index: usize) -> Vec<ControllerEvent> {
        let Some(chapter) = self.state.snapshot.chapters.get(index).cloned() else {
            return vec![ControllerEvent::Osd(
                if self.state.snapshot.chapters.is_empty() {
                    OsdMessage::NoChapters
                } else {
                    OsdMessage::ChapterNotFound
                },
            )];
        };
        let target = self
            .state
            .clamp_position_to_active_range(chapter.start_secs, self.state.snapshot.duration);
        if self.state.has_active_playback_range() {
            let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
        } else {
            let _ = self.send_command(PlaybackCommand::SeekChapter(index));
        }
        self.state.note_seek(target);
        self.state.snapshot.current_chapter = Some(index);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Chapter {
                number: index + 1,
                label: chapter.title_text().unwrap_or_default().to_string(),
                time: format_duration(target),
            }),
        ]
    }

    pub fn next_chapter(&mut self) -> Vec<ControllerEvent> {
        if self.state.snapshot.chapters.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::NoChapters)];
        }
        let target = match self.state.snapshot.active_chapter_index() {
            Some(current) => current + 1,
            None => 0,
        };
        if target >= self.state.snapshot.chapters.len() {
            vec![ControllerEvent::Osd(OsdMessage::LastChapter)]
        } else {
            self.jump_to_chapter(target)
        }
    }

    pub fn previous_chapter(&mut self) -> Vec<ControllerEvent> {
        if self.state.snapshot.chapters.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::NoChapters)];
        }
        let target = match self.state.snapshot.active_chapter_index() {
            Some(0) => {
                return vec![ControllerEvent::Osd(OsdMessage::FirstChapter)];
            }
            Some(current) => current - 1,
            None => 0,
        };
        self.jump_to_chapter(target)
    }

    // ------------------------------------------------------------------
    // Smart chapter skipping
    // ------------------------------------------------------------------

    fn current_chapter_skip_prompt(&self) -> Option<ActiveSkipPrompt> {
        let snapshot = &self.state.snapshot;
        // --- Profiles & Workflow ---
        let chapter_skip = self.effective_chapter_skip_config();
        if !matches!(
            chapter_skip.mode,
            SkipChapterMode::Prompt | SkipChapterMode::AutoSkip
        ) {
            return None;
        }
        let index = snapshot.active_chapter_index()?;
        let chapter = snapshot.chapters.get(index)?;
        let kind = classify_chapter(&chapter.title, &chapter_skip)?;
        let target_secs = snapshot.chapters.get(index + 1).map(|next| next.start_secs);
        Some(ActiveSkipPrompt {
            chapter_index: index,
            kind,
            chapter_title: chapter.title.clone(),
            target_secs,
        })
    }

    fn perform_chapter_skip(&mut self, prompt: &ActiveSkipPrompt) -> Vec<ControllerEvent> {
        let label = prompt.kind.label().to_ascii_lowercase();
        let notice = if prompt.chapter_title.trim().is_empty() {
            format!("Skipped {label}")
        } else {
            format!("Skipped {label}: {}", prompt.chapter_title.trim())
        };
        if let Some(target) = prompt
            .target_secs
            .filter(|target| target.is_finite() && *target >= 0.0)
            .map(|target| {
                self.state
                    .clamp_position_to_active_range(target, self.state.snapshot.duration)
            })
        {
            let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
            self.state.note_seek(target);
            self.state.snapshot.active_skip_prompt = None;
            return vec![
                ControllerEvent::StateChanged,
                ControllerEvent::Notice(notice),
            ];
        }
        if prompt.kind == ChapterSkipKind::Outro {
            let len = self.state.playlist.len();
            let repeat = self.state.playlist.repeat_mode();
            let has_next = len > 1
                && match repeat {
                    RepeatMode::RepeatOne => false,
                    RepeatMode::Off => self
                        .state
                        .playlist
                        .current_index()
                        .is_none_or(|current| current + 1 < len),
                    RepeatMode::RepeatAll | RepeatMode::Shuffle => true,
                };
            if has_next {
                self.state.snapshot.active_skip_prompt = None;
                // Skipping the final outro finishes the current episode:
                // mark it watched and clear its resumable position before any
                // EndOfFile sleep-timer handling or advancing to the next item.
                self.mark_current_episode_watched_and_clear_resume();
                if let Some(mut timer_events) = self.handle_end_of_file_sleep_timer() {
                    timer_events.push(ControllerEvent::Notice(notice));
                    return timer_events;
                }
                let checkpoint = self.state.playlist.navigation_checkpoint();
                if let Some(index) = self.state.playlist.next_after_end() {
                    let mut events =
                        self.load_index_with_mode(index, false, false, Some(&checkpoint));
                    events.push(ControllerEvent::Notice(notice));
                    return events;
                }
            }
            let duration = self.state.snapshot.duration;
            let position = self.state.snapshot.position;
            if duration.is_finite() && duration > 0.0 {
                let target = self.state.clamp_position_to_active_range(
                    (duration - 0.25).max(position).min(duration),
                    duration,
                );
                let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
                self.state.note_seek(target);
                self.state.snapshot.active_skip_prompt = None;
                return vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Notice(notice),
                ];
            }
        }
        self.state.snapshot.active_skip_prompt = None;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Notice(notice),
        ]
    }

    /// Evaluate the newly entered chapter against the skip configuration.
    fn evaluate_chapter_transition(&mut self) -> Vec<ControllerEvent> {
        if !self.state.snapshot.status.is_active() || self.state.snapshot.chapters.is_empty() {
            return Vec::new();
        }
        let Some(index) = self.state.snapshot.active_chapter_index() else {
            return Vec::new();
        };
        if self.state.last_evaluated_chapter == Some(index) {
            return Vec::new();
        }
        self.state.last_evaluated_chapter = Some(index);
        let mut events = Vec::new();
        if self
            .state
            .snapshot
            .active_skip_prompt
            .as_ref()
            .is_some_and(|prompt| prompt.chapter_index != index)
        {
            self.state.snapshot.active_skip_prompt = None;
            events.push(ControllerEvent::StateChanged);
        }
        // --- Profiles & Workflow ---
        let chapter_skip = self.effective_chapter_skip_config();
        if chapter_skip.mode == SkipChapterMode::Off {
            if self.state.snapshot.active_skip_prompt.take().is_some() {
                events.push(ControllerEvent::StateChanged);
            }
            return events;
        }
        let chapter = self.state.snapshot.chapters[index].clone();
        let Some(kind) = classify_chapter(&chapter.title, &chapter_skip) else {
            if self.state.snapshot.active_skip_prompt.take().is_some() {
                events.push(ControllerEvent::StateChanged);
            }
            return events;
        };
        let target_secs = self
            .state
            .snapshot
            .chapters
            .get(index + 1)
            .map(|next| next.start_secs);
        match chapter_skip.mode {
            SkipChapterMode::Off => {}
            SkipChapterMode::Prompt => {
                if self.state.dismissed_skip_chapters.contains(&index) {
                    if self.state.snapshot.active_skip_prompt.take().is_some() {
                        events.push(ControllerEvent::StateChanged);
                    }
                    return events;
                }
                let prompt = ActiveSkipPrompt {
                    chapter_index: index,
                    kind,
                    chapter_title: chapter.title,
                    target_secs,
                };
                if self.state.snapshot.active_skip_prompt.as_ref() != Some(&prompt) {
                    self.state.snapshot.active_skip_prompt = Some(prompt);
                    events.push(ControllerEvent::StateChanged);
                }
            }
            SkipChapterMode::AutoSkip => {
                if self.state.auto_skipped_chapters.contains(&index) {
                    return events;
                }
                self.state.auto_skipped_chapters.insert(index);
                self.state.snapshot.active_skip_prompt = None;
                let prompt = ActiveSkipPrompt {
                    chapter_index: index,
                    kind,
                    chapter_title: chapter.title,
                    target_secs,
                };
                events.extend(self.perform_chapter_skip(&prompt));
            }
        }
        events
    }

    /// Skip the chapter currently offered by the skip prompt (or the current
    /// matching chapter when invoked manually), seeking to the next chapter
    /// start or advancing near the end of a final outro.
    pub fn skip_active_chapter(&mut self) -> Vec<ControllerEvent> {
        let prompt = self
            .state
            .snapshot
            .active_skip_prompt
            .clone()
            .or_else(|| self.current_chapter_skip_prompt());
        let Some(prompt) = prompt else {
            return vec![ControllerEvent::Osd(OsdMessage::NoSkippableChapter)];
        };
        self.state
            .auto_skipped_chapters
            .insert(prompt.chapter_index);
        self.perform_chapter_skip(&prompt)
    }

    /// Dismiss the active intro/outro prompt for the rest of this file.
    pub fn dismiss_skip_prompt(&mut self) -> Vec<ControllerEvent> {
        let Some(prompt) = self.state.snapshot.active_skip_prompt.take() else {
            return Vec::new();
        };
        self.state
            .dismissed_skip_chapters
            .insert(prompt.chapter_index);
        vec![ControllerEvent::StateChanged]
    }

    /// Update and persist the smart chapter skip configuration, clearing
    /// per-file prompts so the current chapter is re-evaluated immediately.
    pub fn update_chapter_skip_config(
        &mut self,
        mut chapter_skip: ChapterSkipConfig,
    ) -> Vec<ControllerEvent> {
        chapter_skip.validate();
        self.config.chapter_skip = chapter_skip;
        self.persist_config_best_effort();
        self.state.auto_skipped_chapters.clear();
        self.state.dismissed_skip_chapters.clear();
        self.state.last_evaluated_chapter = None;
        self.state.snapshot.active_skip_prompt = None;
        let mut events = vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ChapterSkipSettingsUpdated),
        ];
        events.extend(self.evaluate_chapter_transition());
        events
    }

    // ------------------------------------------------------------------
    // Video enhancements: deband, interpolation, GLSL shader stack & presets
    // ------------------------------------------------------------------

    pub fn set_deband(&mut self, enabled: bool) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetDeband(enabled));
        self.state.snapshot.deband = enabled;
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.deband = Some(enabled);
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    deband: Some(enabled),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.video.deband = enabled;
            self.persist_config_best_effort();
        }
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Deband(enabled)),
        ]
    }

    pub fn toggle_deband(&mut self) -> Vec<ControllerEvent> {
        let enabled = !self.state.snapshot.deband;
        self.set_deband(enabled)
    }

    pub fn set_interpolation(&mut self, enabled: bool) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetInterpolation(enabled));
        self.state.snapshot.interpolation = enabled;
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.interpolation = Some(enabled);
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    interpolation: Some(enabled),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.video.interpolation = enabled;
            self.persist_config_best_effort();
        }
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Interpolation(enabled)),
        ]
    }

    pub fn toggle_interpolation(&mut self) -> Vec<ControllerEvent> {
        let enabled = !self.state.snapshot.interpolation;
        self.set_interpolation(enabled)
    }

    fn apply_shader_stack(&mut self, shaders: Vec<String>) -> Vec<String> {
        let mut video = self.config.video.clone();
        video.active_shaders = shaders;
        video.validate();
        let active = video.active_shaders.clone();
        self.state.snapshot.active_shaders = active.clone();
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.shaders = Some(active.clone());
            }
        } else {
            self.config.video = video;
            self.persist_config_best_effort();
        }
        let paths: Vec<PathBuf> = active.iter().map(PathBuf::from).collect();
        let _ = self.send_command(PlaybackCommand::SetGlslShaders(paths));
        active
    }

    pub fn set_active_shaders(&mut self, shaders: Vec<String>) -> Vec<ControllerEvent> {
        let active = self.apply_shader_stack(shaders);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShadersActive(active.len())),
        ]
    }

    pub fn add_shader(&mut self, path: impl Into<String>) -> Vec<ControllerEvent> {
        let path = path.into();
        let trimmed = path.trim().to_string();
        if !crate::config::is_shader_path(Path::new(&trimmed)) {
            return vec![ControllerEvent::Osd(OsdMessage::UnsupportedShaderFile)];
        }
        let mut shaders = self.state.snapshot.active_shaders.clone();
        if shaders.iter().any(|existing| existing == &trimmed) {
            return vec![ControllerEvent::Osd(OsdMessage::ShaderAlreadyActive(
                trimmed,
            ))];
        }
        shaders.push(trimmed.clone());
        let active = self.apply_shader_stack(shaders);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShaderAdded {
                path: trimmed,
                active: active.len(),
            }),
        ]
    }

    pub fn remove_shader(&mut self, path: &str) -> Vec<ControllerEvent> {
        let path = path.trim();
        let mut shaders = self.state.snapshot.active_shaders.clone();
        let before = shaders.len();
        shaders.retain(|existing| existing != path);
        if shaders.len() == before {
            return vec![ControllerEvent::Osd(OsdMessage::ShaderNotActive(
                path.to_string(),
            ))];
        }
        let active = self.apply_shader_stack(shaders);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShaderRemoved {
                path: path.to_string(),
                active: active.len(),
            }),
        ]
    }

    pub fn toggle_shader(&mut self, path: impl Into<String>) -> Vec<ControllerEvent> {
        let path = path.into();
        let trimmed = path.trim().to_string();
        if self
            .state
            .snapshot
            .active_shaders
            .iter()
            .any(|existing| existing == &trimmed)
        {
            self.remove_shader(&trimmed)
        } else {
            self.add_shader(trimmed)
        }
    }

    pub fn move_shader_up(&mut self, index: usize) -> Vec<ControllerEvent> {
        if index == 0 || index >= self.state.snapshot.active_shaders.len() {
            return Vec::new();
        }
        let mut shaders = self.state.snapshot.active_shaders.clone();
        shaders.swap(index, index - 1);
        self.apply_shader_stack(shaders);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShaderMovedUp),
        ]
    }

    pub fn move_shader_down(&mut self, index: usize) -> Vec<ControllerEvent> {
        let len = self.state.snapshot.active_shaders.len();
        if index + 1 >= len {
            return Vec::new();
        }
        let mut shaders = self.state.snapshot.active_shaders.clone();
        shaders.swap(index, index + 1);
        self.apply_shader_stack(shaders);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShaderMovedDown),
        ]
    }

    pub fn reorder_shader(&mut self, from: usize, to: usize) -> Vec<ControllerEvent> {
        let len = self.state.snapshot.active_shaders.len();
        if from >= len || to >= len || from == to {
            return Vec::new();
        }
        let mut shaders = self.state.snapshot.active_shaders.clone();
        let shader = shaders.remove(from);
        shaders.insert(to, shader);
        self.apply_shader_stack(shaders);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShaderOrderUpdated),
        ]
    }

    pub fn reorder_shaders(&mut self, from: usize, to: usize) -> Vec<ControllerEvent> {
        self.reorder_shader(from, to)
    }

    pub fn clear_shaders(&mut self) -> Vec<ControllerEvent> {
        self.apply_shader_stack(Vec::new());
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShadersCleared),
        ]
    }

    pub fn save_shader_preset(&mut self, name: impl Into<String>) -> Vec<ControllerEvent> {
        let name = name.into().trim().to_string();
        if name.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::ShaderPresetNameEmpty)];
        }
        if self.state.snapshot.active_shaders.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::NoActiveShadersToSave)];
        }
        let mut video = self.config.video.clone();
        let shaders = self.state.snapshot.active_shaders.clone();
        if let Some(existing) = video
            .shader_presets
            .iter_mut()
            .find(|preset| preset.name.eq_ignore_ascii_case(&name))
        {
            existing.name = name.clone();
            existing.shaders = shaders;
        } else {
            video.shader_presets.push(crate::config::ShaderPreset {
                name: name.clone(),
                shaders,
            });
        }
        video.validate();
        self.config.video = video;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShaderPresetSaved(name)),
        ]
    }

    pub fn apply_shader_preset(&mut self, name: &str) -> Vec<ControllerEvent> {
        let name = name.trim();
        let Some(preset) = self
            .config
            .video
            .shader_presets
            .iter()
            .find(|preset| preset.name.eq_ignore_ascii_case(name))
            .cloned()
        else {
            return vec![ControllerEvent::Osd(OsdMessage::ShaderPresetNotFound(
                name.to_string(),
            ))];
        };
        let active = self.apply_shader_stack(preset.shaders.clone());
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShaderPresetApplied {
                name: preset.name,
                count: active.len(),
            }),
        ]
    }

    pub fn delete_shader_preset(&mut self, name: &str) -> Vec<ControllerEvent> {
        let name_trimmed = name.trim();
        let mut video = self.config.video.clone();
        let before = video.shader_presets.len();
        video
            .shader_presets
            .retain(|preset| !preset.name.eq_ignore_ascii_case(name_trimmed));
        if video.shader_presets.len() == before {
            return vec![ControllerEvent::Osd(OsdMessage::ShaderPresetNotFound(
                name_trimmed.to_string(),
            ))];
        }
        video.validate();
        self.config.video = video;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ShaderPresetDeleted(name_trimmed.to_string())),
        ]
    }

    // ------------------------------------------------------------------
    // Subtitle visibility, cue navigation & preferred languages
    // ------------------------------------------------------------------

    pub fn set_subtitle_visibility(&mut self, visible: bool) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetSubtitleVisibility(visible));
        self.state.snapshot.subtitle_visible = visible;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitlesVisible(visible)),
        ]
    }

    pub fn toggle_subtitle_visibility(&mut self) -> Vec<ControllerEvent> {
        let visible = !self.state.snapshot.subtitle_visible;
        self.set_subtitle_visibility(visible)
    }

    fn seek_subtitle(&mut self, delta: i32) -> Vec<ControllerEvent> {
        if self.state.snapshot.source.is_none() {
            return vec![ControllerEvent::Osd(OsdMessage::NoMediaLoaded)];
        }
        let _ = self.send_command(PlaybackCommand::SeekSubtitle(delta));
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitleCue {
                previous: delta < 0,
            }),
        ]
    }

    pub fn seek_prev_subtitle(&mut self) -> Vec<ControllerEvent> {
        self.seek_subtitle(-1)
    }

    pub fn seek_next_subtitle(&mut self) -> Vec<ControllerEvent> {
        self.seek_subtitle(1)
    }

    pub fn set_preferred_languages(
        &mut self,
        audio: impl Into<String>,
        subtitle: impl Into<String>,
    ) -> Vec<ControllerEvent> {
        let audio = normalize_language_codes(&audio.into());
        let subtitle = normalize_language_codes(&subtitle.into());
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.preferred_audio_langs = Some(audio.clone());
                overrides.preferred_subtitle_langs = Some(subtitle.clone());
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    preferred_audio_langs: Some(audio.clone()),
                    preferred_subtitle_langs: Some(subtitle.clone()),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.audio.preferred_languages = audio.clone();
            self.config.subtitles.preferred_languages = subtitle.clone();
            self.persist_config_best_effort();
        }
        let _ = self.send_command(PlaybackCommand::SetPreferredLanguages {
            audio: audio.clone(),
            subtitle: subtitle.clone(),
        });
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::PreferredLanguagesUpdated),
        ]
    }

    pub fn update_preferred_languages(
        &mut self,
        audio: impl Into<String>,
        subtitle: impl Into<String>,
    ) -> Vec<ControllerEvent> {
        self.set_preferred_languages(audio, subtitle)
    }

    pub fn set_preferred_audio_language(
        &mut self,
        audio: impl Into<String>,
    ) -> Vec<ControllerEvent> {
        let subtitle = self
            .build_profile_effective_config(self.profile_overrides.as_ref())
            .subtitles
            .preferred_languages;
        self.set_preferred_languages(audio, subtitle)
    }

    pub fn set_preferred_subtitle_language(
        &mut self,
        subtitle: impl Into<String>,
    ) -> Vec<ControllerEvent> {
        let audio = self
            .build_profile_effective_config(self.profile_overrides.as_ref())
            .audio
            .preferred_languages;
        self.set_preferred_languages(audio, subtitle)
    }

    // ------------------------------------------------------------------
    // Queue & library tools
    // ------------------------------------------------------------------

    pub fn sort_queue(&mut self, sort_by: QueueSortBy) -> Vec<ControllerEvent> {
        if self.state.playlist.is_empty() {
            return Vec::new();
        }
        self.state.playlist.sort_by(sort_by);
        self.save_queue_best_effort();
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd(OsdMessage::QueueSorted(sort_by)),
        ]
    }

    pub fn reverse_queue(&mut self) -> Vec<ControllerEvent> {
        if self.state.playlist.is_empty() {
            return Vec::new();
        }
        self.state.playlist.reverse();
        self.save_queue_best_effort();
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd(OsdMessage::QueueReversed),
        ]
    }

    pub fn deduplicate_queue(&mut self) -> Vec<ControllerEvent> {
        if self.state.playlist.is_empty() {
            return Vec::new();
        }
        let removed = self.state.playlist.deduplicate();
        self.save_queue_best_effort();
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd(if removed == 0 {
                OsdMessage::NoQueueDuplicates
            } else {
                OsdMessage::QueueDuplicatesRemoved(removed)
            }),
        ]
    }

    pub fn library_items_sorted(
        &self,
        kind: Option<MediaKind>,
        query: &str,
        sort_by: LibrarySortBy,
    ) -> Vec<LibraryItem> {
        match self
            .db
            .list_library_items_sorted(kind, query, sort_by, usize::MAX)
        {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!(%err, "failed to list sorted library items");
                Vec::new()
            }
        }
    }

    /// List indexed library items with searched/watched/tag filters applied in
    /// SQL before the page range, so filtered results and rows past
    /// the first 500 remain reachable.
    pub fn library_items_filtered_sorted(
        &self,
        kind: Option<MediaKind>,
        query: &str,
        sort_by: LibrarySortBy,
        watched_filter: Option<bool>,
        tag: Option<&str>,
        page: std::ops::Range<usize>,
    ) -> Vec<LibraryItem> {
        match self
            .db
            .list_library_items_filtered(kind, query, sort_by, watched_filter, tag, page)
        {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!(%err, "failed to list filtered library items");
                Vec::new()
            }
        }
    }

    /// Count indexed library items matching the same filters used by
    /// [`PlaybackController::library_items_filtered_sorted`].
    pub fn library_items_filtered_count(
        &self,
        kind: Option<MediaKind>,
        query: &str,
        watched_filter: Option<bool>,
        tag: Option<&str>,
    ) -> usize {
        match self
            .db
            .count_library_items_filtered(kind, query, watched_filter, tag)
        {
            Ok(count) => count,
            Err(err) => {
                tracing::warn!(%err, "failed to count filtered library items");
                0
            }
        }
    }

    // ------------------------------------------------------------------
    // A-B loop
    // ------------------------------------------------------------------

    fn ab_loop_message(a: Option<f64>, b: Option<f64>) -> OsdMessage {
        match (a, b) {
            (None, None) => OsdMessage::AbLoopCleared,
            (Some(a), None) => OsdMessage::AbLoopA(format_duration(a)),
            (Some(a), Some(b)) => OsdMessage::AbLoopRange {
                start: format_duration(a),
                end: format_duration(b),
            },
            (None, Some(b)) => OsdMessage::AbLoopB(format_duration(b)),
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
        // --- Subtitle Study Tools ---
        self.state.snapshot.sentence_repeat = false;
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

    fn bookmark_osd_parts(bookmark: &Bookmark) -> (String, String) {
        (
            bookmark.label.trim().to_string(),
            format_duration(bookmark.position_secs),
        )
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
            return vec![ControllerEvent::Osd(OsdMessage::NoMediaLoaded)];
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
                let (label, time) = Self::bookmark_osd_parts(&bookmark);
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd(OsdMessage::BookmarkAdded { label, time }),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::BookmarkAddFailed(
                err.to_string(),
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
            return vec![ControllerEvent::Osd(OsdMessage::BookmarkNotFound)];
        };
        if self.state.snapshot.source.is_none() {
            return vec![ControllerEvent::Osd(OsdMessage::NoMediaLoaded)];
        }
        let duration = self.state.snapshot.duration;
        let target = self
            .state
            .clamp_position_to_active_range(bookmark.position_secs.max(0.0), duration);
        let _ = self.send_command(PlaybackCommand::SeekAbsolute(target));
        self.state.note_seek(target);
        let (label, time) = Self::bookmark_osd_parts(&bookmark);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::BookmarkJumped { label, time }),
        ]
    }

    pub fn rename_bookmark(&mut self, id: i64, label: impl Into<String>) -> Vec<ControllerEvent> {
        let label = label.into().trim().to_string();
        if label.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::BookmarkLabelEmpty)];
        }
        match self.db.rename_bookmark(id, &label) {
            Ok(()) => {
                self.refresh_bookmarks();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd(OsdMessage::BookmarkRenamed),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::BookmarkRenameFailed(
                err.to_string(),
            ))],
        }
    }

    pub fn set_bookmark_note(&mut self, id: i64, note: impl Into<String>) -> Vec<ControllerEvent> {
        let note = note.into().trim().to_string();
        if !self
            .state
            .snapshot
            .bookmarks
            .iter()
            .any(|bookmark| bookmark.id == id)
        {
            return vec![ControllerEvent::Osd(OsdMessage::BookmarkNotFound)];
        }
        match self.db.set_bookmark_note(id, &note) {
            Ok(()) => {
                self.refresh_bookmarks();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd(OsdMessage::BookmarkNoteUpdated),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::BookmarkNoteUpdateFailed(
                err.to_string(),
            ))],
        }
    }

    pub fn update_bookmark(
        &mut self,
        id: i64,
        label: impl Into<String>,
        note: impl Into<String>,
    ) -> Vec<ControllerEvent> {
        let label = label.into().trim().to_string();
        if label.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::BookmarkLabelEmpty)];
        }
        let note = note.into().trim().to_string();
        if !self
            .state
            .snapshot
            .bookmarks
            .iter()
            .any(|bookmark| bookmark.id == id)
        {
            return vec![ControllerEvent::Osd(OsdMessage::BookmarkNotFound)];
        }
        match self.db.update_bookmark(id, &label, &note) {
            Ok(()) => {
                self.refresh_bookmarks();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd(OsdMessage::BookmarkUpdated),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::BookmarkUpdateFailed(
                err.to_string(),
            ))],
        }
    }

    pub fn delete_bookmark(&mut self, id: i64) -> Vec<ControllerEvent> {
        match self.db.delete_bookmark(id) {
            Ok(()) => {
                self.refresh_bookmarks();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd(OsdMessage::BookmarkDeleted),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::BookmarkDeleteFailed(
                err.to_string(),
            ))],
        }
    }

    pub fn set_seek_thumbnails(&mut self, enabled: bool) -> Vec<ControllerEvent> {
        self.config.seek_thumbnails = enabled;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SeekThumbnails(enabled)),
        ]
    }

    // ------------------------------------------------------------------
    // Screenshots
    // ------------------------------------------------------------------

    pub fn take_screenshot(&mut self, mode: ScreenshotMode) -> Vec<ControllerEvent> {
        if self.state.snapshot.source.is_none() {
            return vec![ControllerEvent::Osd(OsdMessage::NoMediaLoaded)];
        }
        if !self.state.snapshot.has_video {
            return vec![ControllerEvent::Osd(OsdMessage::NoVideoLoaded)];
        }
        let title = if self.state.snapshot.title.trim().is_empty() {
            "screenshot".to_string()
        } else {
            self.state.snapshot.title.clone()
        };
        let path = match reserve_next_screenshot_path(&self.config.screenshots, &title) {
            Ok(path) => path,
            Err(err) => {
                return vec![ControllerEvent::Osd(OsdMessage::ScreenshotFailed(
                    err.to_string(),
                ))];
            }
        };
        match self.send_command(PlaybackCommand::TakeScreenshot {
            path: path.clone(),
            mode,
        }) {
            Ok(()) => vec![ControllerEvent::StateChanged],
            Err(err) => {
                if let Err(remove_err) = std::fs::remove_file(&path)
                    && remove_err.kind() != std::io::ErrorKind::NotFound
                {
                    tracing::warn!(%remove_err, path = %path.display(), "failed to remove screenshot placeholder");
                }
                vec![ControllerEvent::Osd(OsdMessage::ScreenshotFailed(
                    err.to_string(),
                ))]
            }
        }
    }

    // ------------------------------------------------------------------
    // Frame stepping
    // ------------------------------------------------------------------

    pub fn frame_step_forward(&mut self) -> Vec<ControllerEvent> {
        if !self.state.snapshot.has_video {
            return vec![ControllerEvent::Osd(OsdMessage::NoVideoLoaded)];
        }
        let _ = self.send_command(PlaybackCommand::FrameStepForward);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::FrameStepForward),
        ]
    }

    pub fn frame_step_backward(&mut self) -> Vec<ControllerEvent> {
        if !self.state.snapshot.has_video {
            return vec![ControllerEvent::Osd(OsdMessage::NoVideoLoaded)];
        }
        let _ = self.send_command(PlaybackCommand::FrameStepBackward);
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::FrameStepBackward),
        ]
    }

    // ------------------------------------------------------------------
    // Video transform and color adjustments
    // ------------------------------------------------------------------

    fn apply_video_transform(
        &mut self,
        transform: VideoTransform,
        message: OsdMessage,
    ) -> Vec<ControllerEvent> {
        let transform = transform.clamped();
        let _ = self.send_command(PlaybackCommand::SetVideoTransform(transform));
        self.state.snapshot.video_transform = transform;
        vec![ControllerEvent::StateChanged, ControllerEvent::Osd(message)]
    }

    pub fn set_video_transform(&mut self, transform: VideoTransform) -> Vec<ControllerEvent> {
        self.apply_video_transform(transform, OsdMessage::VideoTransformUpdated)
    }

    pub fn rotate_video(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.rotation = transform.rotation.next();
        let osd = OsdMessage::VideoRotation(transform.rotation);
        self.apply_video_transform(transform, osd)
    }

    pub fn set_video_rotation(&mut self, rotation: VideoRotation) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.rotation = rotation;
        let osd = OsdMessage::VideoRotation(rotation);
        self.apply_video_transform(transform, osd)
    }

    pub fn toggle_flip_horizontal(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.flip_h = !transform.flip_h;
        let osd = OsdMessage::FlipHorizontal(transform.flip_h);
        self.apply_video_transform(transform, osd)
    }

    pub fn toggle_flip_vertical(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.flip_v = !transform.flip_v;
        let osd = OsdMessage::FlipVertical(transform.flip_v);
        self.apply_video_transform(transform, osd)
    }

    pub fn set_aspect_ratio(&mut self, aspect: AspectRatio) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.aspect = aspect;
        let osd = OsdMessage::AspectRatio(aspect);
        self.apply_video_transform(transform, osd)
    }

    pub fn reset_video_transform(&mut self) -> Vec<ControllerEvent> {
        self.apply_video_transform(VideoTransform::default(), OsdMessage::VideoTransformReset)
    }

    pub fn adjust_video_zoom(&mut self, delta: f64) -> Vec<ControllerEvent> {
        if !delta.is_finite() {
            return Vec::new();
        }
        let mut transform = self.state.snapshot.video_transform;
        transform.zoom = clamp_video_zoom(transform.zoom + delta);
        let osd = OsdMessage::Zoom(f64::from(transform.zoom_percent()));
        self.apply_video_transform(transform, osd)
    }

    pub fn reset_video_zoom(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.zoom = 0.0;
        self.apply_video_transform(transform, OsdMessage::Zoom(100.0))
    }

    pub fn adjust_video_pan(&mut self, dx: f64, dy: f64) -> Vec<ControllerEvent> {
        if !dx.is_finite() || !dy.is_finite() {
            return Vec::new();
        }
        let mut transform = self.state.snapshot.video_transform;
        transform.pan_x = clamp_video_pan(transform.pan_x + dx);
        transform.pan_y = clamp_video_pan(transform.pan_y + dy);
        let osd = OsdMessage::Pan {
            x: transform.pan_x * 100.0,
            y: transform.pan_y * 100.0,
        };
        self.apply_video_transform(transform, osd)
    }

    pub fn reset_video_pan(&mut self) -> Vec<ControllerEvent> {
        let mut transform = self.state.snapshot.video_transform;
        transform.pan_x = 0.0;
        transform.pan_y = 0.0;
        self.apply_video_transform(transform, OsdMessage::PanCentered)
    }

    pub fn set_deinterlace(&mut self, mode: DeinterlaceMode) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetDeinterlace(mode));
        self.state.snapshot.deinterlace = mode;
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.deinterlace = Some(mode);
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    deinterlace: Some(mode),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.video.deinterlace = mode;
            self.persist_config_best_effort();
        }
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Deinterlace(mode)),
        ]
    }

    pub fn cycle_deinterlace(&mut self) -> Vec<ControllerEvent> {
        let next = self.state.snapshot.deinterlace.next();
        self.set_deinterlace(next)
    }

    pub fn set_tone_mapping(&mut self, mode: ToneMappingMode) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetToneMapping(mode));
        self.state.snapshot.tone_mapping = mode;
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.tone_mapping = Some(mode);
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    tone_mapping: Some(mode),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.video.tone_mapping = mode;
            self.persist_config_best_effort();
        }
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ToneMapping(mode)),
        ]
    }

    fn apply_video_adjustments(
        &mut self,
        adjustments: VideoAdjustments,
        message: OsdMessage,
    ) -> Vec<ControllerEvent> {
        let adjustments = adjustments.clamped();
        let _ = self.send_command(PlaybackCommand::SetVideoAdjustments(adjustments));
        self.state.snapshot.video_adjustments = adjustments;
        vec![ControllerEvent::StateChanged, ControllerEvent::Osd(message)]
    }

    pub fn set_video_adjustments(&mut self, adjustments: VideoAdjustments) -> Vec<ControllerEvent> {
        self.apply_video_adjustments(adjustments, OsdMessage::ColorAdjustmentsUpdated)
    }

    pub fn adjust_video_brightness(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.brightness = clamp_video_adjustment(adjustments.brightness + delta);
        let message = OsdMessage::Brightness(adjustments.brightness);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn adjust_video_contrast(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.contrast = clamp_video_adjustment(adjustments.contrast + delta);
        let message = OsdMessage::Contrast(adjustments.contrast);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn adjust_video_saturation(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.saturation = clamp_video_adjustment(adjustments.saturation + delta);
        let message = OsdMessage::Saturation(adjustments.saturation);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn adjust_video_gamma(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.gamma = clamp_video_adjustment(adjustments.gamma + delta);
        let message = OsdMessage::Gamma(adjustments.gamma);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn adjust_video_hue(&mut self, delta: f64) -> Vec<ControllerEvent> {
        let mut adjustments = self.state.snapshot.video_adjustments;
        adjustments.hue = clamp_video_adjustment(adjustments.hue + delta);
        let message = OsdMessage::Hue(adjustments.hue);
        self.apply_video_adjustments(adjustments, message)
    }

    pub fn reset_video_adjustments(&mut self) -> Vec<ControllerEvent> {
        self.apply_video_adjustments(
            VideoAdjustments::default(),
            OsdMessage::ColorAdjustmentsReset,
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
            ControllerEvent::Osd(OsdMessage::AudioDelay(delay)),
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

    fn eq_message(eq: &AudioEqualizer) -> OsdMessage {
        if !eq.enabled {
            OsdMessage::EqualizerOff
        } else {
            OsdMessage::Equalizer(eq.preset)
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
            ControllerEvent::Osd(OsdMessage::AudioDevice(label)),
        ]
    }

    pub fn refresh_audio_devices(&mut self) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::RefreshAudioDevices);
        Vec::new()
    }

    pub fn set_audio_normalization(&mut self, mode: AudioNormalization) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetAudioNormalization(mode));
        self.state.snapshot.audio_normalization = mode;
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.audio_normalization = Some(mode);
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    audio_normalization: Some(mode),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.audio.normalization = mode;
            self.persist_config_best_effort();
        }
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::LoudnessNormalization(mode)),
        ]
    }

    // ------------------------------------------------------------------
    // --- Audiophile Engine ---
    // ReplayGain, gapless audio, channel mix, custom EQ presets & crossfade
    // ------------------------------------------------------------------

    fn expand_sources_to_items(
        &self,
        sources: impl IntoIterator<Item = MediaSource>,
    ) -> Vec<PlaylistItem> {
        let mut items = Vec::new();
        for source in sources {
            if let MediaSource::LocalPath(path) = &source
                && crate::cue::is_cue_path(path)
                && let Ok(cue_items) = crate::cue::cue_to_playlist_items(path)
                && !cue_items.is_empty()
            {
                items.extend(cue_items);
                continue;
            }
            items.push(PlaylistItem::new(source));
        }
        items
    }

    pub fn set_replaygain(&mut self, mode: ReplayGainMode, preamp_db: f32) -> Vec<ControllerEvent> {
        let preamp_db = clamp_replaygain_preamp_db(preamp_db);
        let _ = self.send_command(PlaybackCommand::SetReplayGain { mode, preamp_db });
        self.state.snapshot.replaygain_mode = mode;
        self.state.snapshot.replaygain_preamp_db = preamp_db;
        self.config.audio.replaygain_mode = mode;
        self.config.audio.replaygain_preamp_db = preamp_db;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ReplayGain { mode, preamp_db }),
        ]
    }

    pub fn set_replaygain_mode(&mut self, mode: ReplayGainMode) -> Vec<ControllerEvent> {
        let preamp_db = self.state.snapshot.replaygain_preamp_db;
        self.set_replaygain(mode, preamp_db)
    }

    pub fn set_replaygain_preamp(&mut self, preamp_db: f32) -> Vec<ControllerEvent> {
        let mode = self.state.snapshot.replaygain_mode;
        self.set_replaygain(mode, preamp_db)
    }

    pub fn set_gapless_audio(&mut self, mode: GaplessAudioMode) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetGaplessAudio(mode));
        self.state.snapshot.gapless_audio_mode = mode;
        self.config.audio.gapless_audio_mode = mode;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::GaplessAudio(mode)),
        ]
    }

    pub fn set_audio_channel_mix(&mut self, mix: AudioChannelMix) -> Vec<ControllerEvent> {
        let _ = self.send_command(PlaybackCommand::SetAudioChannelMix(mix));
        self.state.snapshot.audio_channel_mix = mix;
        self.config.audio.channel_mix = mix;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ChannelMix(mix)),
        ]
    }

    pub fn set_crossfade_secs(&mut self, secs: f32) -> Vec<ControllerEvent> {
        let secs = clamp_crossfade_secs(secs);
        self.config.audio.crossfade_secs = secs;
        self.state.snapshot.crossfade_secs = secs;
        self.persist_config_best_effort();
        self.sync_crossfade_gain();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::AudioCrossfade(secs)),
        ]
    }

    /// Save the current equalizer curve as a named custom preset.
    pub fn save_custom_eq_preset(&mut self, name: &str) -> Vec<ControllerEvent> {
        let mut name = name.trim().to_string();
        if name.is_empty() {
            let mut index = 1usize;
            loop {
                let candidate = format!("Custom Preset {index}");
                if !self
                    .config
                    .audio
                    .eq_presets
                    .iter()
                    .any(|preset| preset.name.eq_ignore_ascii_case(&candidate))
                {
                    name = candidate;
                    break;
                }
                index += 1;
            }
        }
        let preset = CustomEqPreset {
            name: name.clone(),
            bands: self.state.snapshot.audio_eq.bands,
        }
        .clamped();
        self.config
            .audio
            .eq_presets
            .retain(|existing| !existing.name.eq_ignore_ascii_case(&preset.name));
        self.config.audio.eq_presets.push(preset);
        self.config.validate();
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::EqPresetSaved(name)),
        ]
    }

    /// Apply a saved custom equalizer preset by name.
    pub fn apply_custom_eq_preset(&mut self, name: &str) -> Vec<ControllerEvent> {
        let trimmed = name.trim();
        let Some(preset) = self
            .config
            .audio
            .eq_presets
            .iter()
            .find(|preset| preset.name.eq_ignore_ascii_case(trimmed))
            .cloned()
        else {
            return vec![ControllerEvent::Osd(OsdMessage::EqPresetNotFound(
                trimmed.to_string(),
            ))];
        };
        let mut eq = self.state.snapshot.audio_eq;
        eq.bands = preset.bands;
        eq.preset = AudioEqPreset::Custom;
        self.set_audio_equalizer(eq)
    }

    /// Delete a saved custom equalizer preset by name.
    pub fn delete_custom_eq_preset(&mut self, name: &str) -> Vec<ControllerEvent> {
        let trimmed = name.trim();
        let before = self.config.audio.eq_presets.len();
        self.config
            .audio
            .eq_presets
            .retain(|preset| !preset.name.eq_ignore_ascii_case(trimmed));
        if self.config.audio.eq_presets.len() == before {
            return vec![ControllerEvent::Osd(OsdMessage::EqPresetNotFound(
                trimmed.to_string(),
            ))];
        }
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::EqPresetDeleted(trimmed.to_string())),
        ]
    }

    fn crossfade_applicable(&self) -> bool {
        let secs = self.config.audio.crossfade_secs;
        if !secs.is_finite() || secs <= 0.0 {
            return false;
        }
        let snapshot = &self.state.snapshot;
        if snapshot.has_video {
            return false;
        }
        if snapshot
            .metadata
            .as_ref()
            .is_some_and(|metadata| metadata.has_video)
        {
            return false;
        }
        if self.state.playlist.repeat_mode() == RepeatMode::RepeatOne {
            return false;
        }
        if let Some(item) = self.state.playlist.current() {
            if item.has_playback_range() {
                return false;
            }
            if let Some(next_index) = self.state.playlist.current_index().map(|i| i + 1)
                && let Some(next) = self.state.playlist.get(next_index)
                && next.source == item.source
                && next.has_playback_range()
            {
                return false;
            }
        }
        true
    }

    pub(crate) fn sync_crossfade_gain(&mut self) {
        let target = if self.state.snapshot.status.is_active() && self.crossfade_applicable() {
            crossfade_gain(
                self.state.snapshot.position,
                self.state.snapshot.duration,
                self.config.audio.crossfade_secs,
            )
        } else {
            1.0
        };
        let changed = (target - self.last_crossfade_gain).abs() >= 0.01
            || (target >= 0.999 && self.last_crossfade_gain < 0.999);
        if changed {
            self.last_crossfade_gain = target;
            let _ = self.send_command(PlaybackCommand::SetCrossfadeGain(target));
        }
    }

    // ------------------------------------------------------------------
    // Sleep timer
    // ------------------------------------------------------------------

    fn mark_current_episode_watched_and_clear_resume(&mut self) {
        if self.state.has_active_playback_range()
            || self
                .state
                .playlist
                .current()
                .is_some_and(PlaylistItem::has_playback_range)
        {
            return;
        }
        self.flush_watch_time();
        let Some(source) = self.state.snapshot.source.clone() else {
            return;
        };
        let uri = source.storage_uri();
        let snapshot = &self.state.snapshot;
        if let Err(err) = self.db.save_position_with_watched(
            &uri,
            &snapshot.title,
            0.0,
            snapshot.duration,
            snapshot.active_audio_track,
            snapshot.active_subtitle_track,
            snapshot.active_secondary_subtitle_track,
            true,
        ) {
            tracing::warn!(%err, "failed to mark skipped episode as watched");
        }
        let snapshot = &mut self.state.snapshot;
        snapshot.position = 0.0;
        self.state.last_persisted_position = 0.0;
        self.state.last_watch_position = None;
        self.state.pending_watch_secs = 0.0;
    }

    fn handle_end_of_file_sleep_timer(&mut self) -> Option<Vec<ControllerEvent>> {
        if self.state.snapshot.sleep_timer.mode != SleepTimerMode::EndOfFile {
            return None;
        }
        let action = self.state.snapshot.sleep_timer.action;
        self.state.snapshot.sleep_timer.mode = SleepTimerMode::Off;
        let paused_cue_range = self.state.range_end_reached && self.state.active_end_secs.is_some();
        let mark_range_eof_paused = |state: &mut PlayerState| {
            if paused_cue_range {
                state.range_eof_paused = true;
                if state.snapshot.status.is_playing()
                    || state.snapshot.status == PlaybackStatus::Loading
                {
                    state.snapshot.status = PlaybackStatus::Paused;
                }
                state.last_watch_position = None;
            }
        };
        let mut events = Vec::new();
        match action {
            SleepTimerAction::Pause => {
                let _ = self.send_command(PlaybackCommand::Pause);
                mark_range_eof_paused(&mut self.state);
                events.push(ControllerEvent::StateChanged);
                events.push(ControllerEvent::Osd(OsdMessage::SleepTimerPausedAtEof));
            }
            SleepTimerAction::Quit => {
                events.push(ControllerEvent::StateChanged);
                events.push(ControllerEvent::Osd(OsdMessage::SleepTimerQuittingAtEof));
                events.push(ControllerEvent::SleepTimerTriggeredQuit);
            }
            // --- Profiles & Workflow ---
            SleepTimerAction::Suspend => {
                let _ = self.send_command(PlaybackCommand::Pause);
                mark_range_eof_paused(&mut self.state);
                events.push(ControllerEvent::StateChanged);
                events.push(ControllerEvent::Osd(OsdMessage::SleepTimerSuspendAtEof));
                events.push(ControllerEvent::SleepTimerTriggeredSuspend);
            }
            SleepTimerAction::LockScreen => {
                let _ = self.send_command(PlaybackCommand::Pause);
                mark_range_eof_paused(&mut self.state);
                events.push(ControllerEvent::StateChanged);
                events.push(ControllerEvent::Osd(OsdMessage::SleepTimerLockAtEof));
                events.push(ControllerEvent::SleepTimerTriggeredLockScreen);
            }
        }
        Some(events)
    }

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
            SleepTimerMode::Off => OsdMessage::SleepTimerOff,
            SleepTimerMode::EndOfFile => OsdMessage::SleepTimerEndOfFile,
            SleepTimerMode::Duration { remaining_secs } => {
                OsdMessage::SleepTimerSet(format_duration(remaining_secs as f64))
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
            ControllerEvent::Osd(OsdMessage::SleepTimerSet(format_duration(next_secs as f64))),
        ]
    }

    pub fn cancel_sleep_timer(&mut self) -> Vec<ControllerEvent> {
        if !self.state.snapshot.sleep_timer.is_active() {
            return Vec::new();
        }
        self.state.snapshot.sleep_timer.mode = SleepTimerMode::Off;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SleepTimerCancelled),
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
                    events.push(ControllerEvent::Osd(OsdMessage::SleepTimerFinishedPaused));
                    (events, false)
                }
                SleepTimerAction::Quit => (
                    vec![
                        ControllerEvent::StateChanged,
                        ControllerEvent::Osd(OsdMessage::SleepTimerFinishedQuitting),
                        ControllerEvent::SleepTimerTriggeredQuit,
                    ],
                    true,
                ),
                // --- Profiles & Workflow ---
                SleepTimerAction::Suspend | SleepTimerAction::LockScreen => {
                    let mut events = self.pause();
                    if !events.contains(&ControllerEvent::StateChanged) {
                        events.push(ControllerEvent::StateChanged);
                    }
                    let (message, trigger) = match action {
                        SleepTimerAction::Suspend => (
                            OsdMessage::SleepTimerFinishedSuspending,
                            ControllerEvent::SleepTimerTriggeredSuspend,
                        ),
                        SleepTimerAction::LockScreen => (
                            OsdMessage::SleepTimerFinishedLocking,
                            ControllerEvent::SleepTimerTriggeredLockScreen,
                        ),
                        _ => unreachable!(),
                    };
                    events.push(ControllerEvent::Osd(message));
                    events.push(trigger);
                    (events, false)
                }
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
                ControllerEvent::Osd(OsdMessage::WatchStatsReset),
            ],
            Err(err) => {
                tracing::warn!(%err, "failed to reset watch statistics");
                vec![ControllerEvent::Osd(OsdMessage::WatchStatsResetFailed(
                    err.to_string(),
                ))]
            }
        }
    }

    pub fn set_hwdec(&mut self, mode: HwDecMode) -> Vec<ControllerEvent> {
        let mode = self.hwdec_capabilities.resolve(mode);
        let _ = self.send_command(PlaybackCommand::SetHwDecMode(mode));
        self.state.snapshot.hwdec_requested = mode;
        if self.profile_is_active() {
            if let Some(overrides) = self.profile_overrides.as_mut() {
                overrides.hwdec = Some(mode);
            } else {
                self.profile_overrides = Some(ProfileOverrides {
                    hwdec: Some(mode),
                    ..ProfileOverrides::default()
                });
            }
        } else {
            self.config.hwdec = mode;
        }
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::HardwareDecoding(mode)),
        ]
    }

    /// Validate, persist and live-apply a full configuration from the
    /// settings panel.
    pub fn update_config(&mut self, mut next: Config) -> Result<Vec<ControllerEvent>, CoreError> {
        next.validate();
        next.normalize_for_capabilities(&self.capabilities);
        if let Some(path) = &self.config_path {
            next.save_to(path)?;
        }
        let previous = self.config.clone();
        let previous_effective =
            self.build_profile_effective_config(self.profile_overrides.as_ref());
        self.config = next.clone();
        let effective = self.build_profile_effective_config(self.profile_overrides.as_ref());
        let previous_codepage = normalize_codepage(&previous.subtitles.codepage);
        let next_codepage = normalize_codepage(&next.subtitles.codepage);
        let codepage_changed = previous_codepage != next_codepage;

        if previous_effective.hwdec != effective.hwdec {
            let _ = self.send_command(PlaybackCommand::SetHwDecMode(effective.hwdec));
        }
        if previous_effective.subtitles != effective.subtitles {
            let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(
                effective.subtitles.clone(),
            ));
        }
        if codepage_changed {
            let _ = self.send_command(PlaybackCommand::SetSubtitleCodepage(next_codepage.clone()));
        }
        if previous_effective.volume != effective.volume {
            let _ = self.send_command(PlaybackCommand::SetVolume(effective.volume));
        }
        if previous_effective.speed != effective.speed {
            let _ = self.send_command(PlaybackCommand::SetSpeed(effective.speed));
        }
        if previous_effective.video.deinterlace != effective.video.deinterlace {
            let _ = self.send_command(PlaybackCommand::SetDeinterlace(effective.video.deinterlace));
        }
        if previous_effective.video.tone_mapping != effective.video.tone_mapping {
            let _ = self.send_command(PlaybackCommand::SetToneMapping(
                effective.video.tone_mapping,
            ));
        }
        if previous_effective.video.deband != effective.video.deband {
            let _ = self.send_command(PlaybackCommand::SetDeband(effective.video.deband));
        }
        if previous_effective.video.interpolation != effective.video.interpolation {
            let _ = self.send_command(PlaybackCommand::SetInterpolation(
                effective.video.interpolation,
            ));
        }
        if previous_effective.video.active_shaders != effective.video.active_shaders {
            let shader_paths: Vec<PathBuf> = effective
                .video
                .active_shaders
                .iter()
                .map(PathBuf::from)
                .collect();
            let _ = self.send_command(PlaybackCommand::SetGlslShaders(shader_paths));
        }
        if previous_effective.audio.preferred_languages != effective.audio.preferred_languages
            || previous_effective.subtitles.preferred_languages
                != effective.subtitles.preferred_languages
        {
            let _ = self.send_command(PlaybackCommand::SetPreferredLanguages {
                audio: effective.audio.preferred_languages.clone(),
                subtitle: effective.subtitles.preferred_languages.clone(),
            });
        }
        if previous_effective.audio.normalization != effective.audio.normalization {
            let _ = self.send_command(PlaybackCommand::SetAudioNormalization(
                effective.audio.normalization,
            ));
        }
        let mut reload_events = Vec::new();
        if previous.network != next.network {
            let _ = self.send_command(PlaybackCommand::UpdateNetworkConfig(next.network.clone()));
            if previous.network.ytdl_quality != next.network.ytdl_quality {
                reload_events = self.reload_active_uri_after_quality_change();
            }
        }
        // --- Audiophile Engine ---
        if previous.audio.replaygain_mode != next.audio.replaygain_mode
            || (previous.audio.replaygain_preamp_db - next.audio.replaygain_preamp_db).abs()
                > f32::EPSILON
        {
            let _ = self.send_command(PlaybackCommand::SetReplayGain {
                mode: next.audio.replaygain_mode,
                preamp_db: next.audio.replaygain_preamp_db,
            });
        }
        if previous.audio.gapless_audio_mode != next.audio.gapless_audio_mode {
            let _ = self.send_command(PlaybackCommand::SetGaplessAudio(
                next.audio.gapless_audio_mode,
            ));
        }
        if previous.audio.channel_mix != next.audio.channel_mix {
            let _ = self.send_command(PlaybackCommand::SetAudioChannelMix(next.audio.channel_mix));
        }
        if previous.appearance.visualizer_mode != next.appearance.visualizer_mode {
            let _ = self.send_command(PlaybackCommand::SetVisualizerEnabled(
                next.appearance.visualizer_mode != VisualizerMode::Off,
            ));
        }
        let audio_device = next
            .audio
            .output_device
            .clone()
            .unwrap_or_else(|| "auto".to_string());
        let previous_audio_device = previous
            .audio
            .output_device
            .clone()
            .unwrap_or_else(|| "auto".to_string());
        if previous_audio_device != audio_device {
            let _ = self.send_command(PlaybackCommand::SetAudioDevice(audio_device.clone()));
        }

        if previous_effective.volume != effective.volume {
            self.state.snapshot.volume = effective.volume;
        }
        if previous_effective.speed != effective.speed {
            self.state.snapshot.speed = effective.speed;
        }
        self.state.snapshot.subtitle_scale = effective.subtitles.scale;
        self.state.snapshot.subtitle_pos = effective.subtitles.pos;
        self.state.snapshot.deinterlace = effective.video.deinterlace;
        self.state.snapshot.tone_mapping = effective.video.tone_mapping;
        self.state.snapshot.deband = effective.video.deband;
        self.state.snapshot.interpolation = effective.video.interpolation;
        self.state.snapshot.active_shaders = effective.video.active_shaders.clone();
        self.state.snapshot.audio_normalization = effective.audio.normalization;
        self.state.snapshot.active_audio_device = audio_device;
        // --- Audiophile Engine ---
        self.state.snapshot.replaygain_mode = next.audio.replaygain_mode;
        self.state.snapshot.replaygain_preamp_db = next.audio.replaygain_preamp_db;
        self.state.snapshot.gapless_audio_mode = next.audio.gapless_audio_mode;
        self.state.snapshot.audio_channel_mix = next.audio.channel_mix;
        self.state.snapshot.crossfade_secs = next.audio.crossfade_secs;
        self.state.snapshot.hwdec_requested = effective.hwdec;
        self.state.snapshot.active_skip_prompt = None;
        self.state.last_evaluated_chapter = None;
        self.state.auto_skipped_chapters.clear();
        self.state.dismissed_skip_chapters.clear();
        if previous.default_repeat_mode != next.default_repeat_mode {
            self.state
                .playlist
                .set_repeat_mode(next.default_repeat_mode);
            self.state.snapshot.repeat_mode = next.default_repeat_mode;
        }
        // --- Profiles & Workflow ---
        let previous_active = self.state.snapshot.active_profile.clone();
        let was_manually_pinned = self.profile_is_manually_pinned();
        let active_in_next = previous_active.as_deref().and_then(|active| {
            self.config
                .profiles
                .iter()
                .find(|profile| profile_names_equal(&profile.name, active))
                .cloned()
        });
        let active_overrides_changed = previous_active
            .as_deref()
            .map(|active| {
                let old = previous
                    .profiles
                    .iter()
                    .find(|profile| profile_names_equal(&profile.name, active));
                let new = self
                    .config
                    .profiles
                    .iter()
                    .find(|profile| profile_names_equal(&profile.name, active));
                match (old, new) {
                    (Some(old), Some(new)) => old.overrides != new.overrides,
                    (None, Some(_)) => true,
                    _ => false,
                }
            })
            .unwrap_or(false);
        let preserve_manual_pin = was_manually_pinned && active_in_next.is_some();
        if !preserve_manual_pin {
            self.profile_manual_pin_uri = None;
        }
        self.profile_stats_evaluated = None;
        let mut events = reload_events;
        let mut active_profile_handled = false;
        if preserve_manual_pin {
            let profile = active_in_next.expect("checked above");
            let reapply = active_overrides_changed
                || self.state.snapshot.active_profile.as_deref() != Some(profile.name.as_str());
            if reapply {
                events
                    .extend(self.apply_profile_state(Some(profile.overrides), Some(profile.name)));
            }
            active_profile_handled = true;
        } else if !self.config.auto_profiles_enabled {
            if let Some(profile) = active_in_next {
                let reapply = active_overrides_changed
                    || self.state.snapshot.active_profile.as_deref() != Some(profile.name.as_str());
                if reapply {
                    events.extend(
                        self.apply_profile_state(Some(profile.overrides), Some(profile.name)),
                    );
                }
            } else if self.profile_is_active() {
                events.extend(self.apply_profile_state(None, None));
            }
            active_profile_handled = true;
        }
        if !active_profile_handled && self.config.auto_profiles_enabled {
            events.extend(self.evaluate_auto_profile_with_reapply(active_overrides_changed));
        }
        if codepage_changed {
            self.reload_selected_subtitle_document();
        }
        // --- Audiophile Engine ---
        self.sync_crossfade_gain();
        let mut events_out = vec![
            ControllerEvent::StateChanged,
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd(OsdMessage::SettingsSaved),
        ];
        events_out.extend(events.into_iter().filter(|event| {
            !matches!(
                event,
                ControllerEvent::StateChanged | ControllerEvent::PlaylistChanged
            )
        }));
        Ok(events_out)
    }

    /// Validate, persist and live-apply network/streaming preferences.
    pub fn update_network_config(
        &mut self,
        mut network: NetworkConfig,
    ) -> Result<Vec<ControllerEvent>, CoreError> {
        network.validate();
        let quality_changed = self.config.network.ytdl_quality != network.ytdl_quality;
        let mut next = self.config.clone();
        next.network = network.clone();
        if let Some(path) = &self.config_path {
            next.save_to(path)?;
        }
        let _ = self.send_command(PlaybackCommand::UpdateNetworkConfig(network));
        self.config = next;
        let mut events = Vec::new();
        if quality_changed {
            events.extend(self.reload_active_uri_after_quality_change());
        }
        events.push(ControllerEvent::Osd(OsdMessage::NetworkSettingsSaved));
        Ok(events)
    }

    /// Change the requested stream quality, persist it, apply `ytdl-format`
    /// to the backend, and reload an active network URI at its current
    /// position (preserving the paused state when applicable).
    pub fn set_stream_quality(&mut self, quality: StreamQuality) -> Vec<ControllerEvent> {
        let changed = self.config.network.ytdl_quality != quality;
        self.config.network.ytdl_quality = quality;
        if changed {
            self.persist_config_best_effort();
            let network = self.config.network.clone();
            let _ = self.send_command(PlaybackCommand::UpdateNetworkConfig(network));
        }
        let mut events = Vec::new();
        if changed {
            events.extend(self.reload_active_uri_after_quality_change());
        }
        if !events.contains(&ControllerEvent::StateChanged) {
            events.push(ControllerEvent::StateChanged);
        }
        events.push(ControllerEvent::Osd(OsdMessage::StreamQuality(quality)));
        events
    }

    fn reload_active_uri_after_quality_change(&mut self) -> Vec<ControllerEvent> {
        let status = self.state.snapshot.status;
        if matches!(status, PlaybackStatus::Stopped | PlaybackStatus::Idle) {
            return Vec::new();
        }
        let Some(source @ MediaSource::Uri(_)) = self.state.snapshot.source.clone() else {
            return Vec::new();
        };
        let position = self.state.snapshot.position;
        let position = if position.is_finite() {
            position.max(0.0)
        } else {
            0.0
        };
        let was_paused = status == PlaybackStatus::Paused;
        self.reload_active_uri_at(source, position, was_paused)
    }

    fn reload_active_uri_at(
        &mut self,
        source: MediaSource,
        position: f64,
        was_paused: bool,
    ) -> Vec<ControllerEvent> {
        let Some(index) = self.state.playlist.current_index() else {
            return Vec::new();
        };
        let Some(item) = self
            .state
            .playlist
            .get(index)
            .filter(|item| item.source == source)
            .cloned()
        else {
            return Vec::new();
        };
        self.pending_external_subtitles.clear();
        self.flush_watch_time();
        self.state.playlist.select(index);
        let command = self.state.begin_load(item.source.clone(), Some(position));
        self.pending_audio_languages = None;
        self.pending_subtitle_languages = None;
        self.pending_load_pause = false;
        self.state
            .set_playback_range(item.start_secs, item.end_secs);
        // This is a seamless quality reload, not a saved-position resume.
        self.state.pending_resume_is_user_resume = false;
        self.sync_crossfade_gain();
        self.embedded_subtitle_media_generation =
            self.embedded_subtitle_media_generation.wrapping_add(1);
        self.clear_subtitle_document();
        self.state.snapshot.sentence_repeat = false;
        self.reload_bookmarks_for_source(&item.source);
        self.refresh_current_favorite();
        self.pending_track_restore = None;
        let mut events = vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::StateChanged,
        ];
        if let Err(err) = self.send_command(command) {
            events.push(ControllerEvent::Osd(OsdMessage::Error(err.to_string())));
            return events;
        }
        if was_paused {
            if let Err(err) = self.send_command(PlaybackCommand::Pause) {
                events.push(ControllerEvent::Osd(OsdMessage::Error(err.to_string())));
            } else {
                self.pending_load_pause = true;
                self.state.snapshot.status = PlaybackStatus::Paused;
                self.state.last_watch_position = None;
            }
        }
        events
    }

    /// Validate and persist interface appearance preferences.
    pub fn update_appearance_config(
        &mut self,
        mut appearance: AppearanceConfig,
    ) -> Result<Vec<ControllerEvent>, CoreError> {
        appearance.validate();
        let visualizer_changed =
            self.config.appearance.visualizer_mode != appearance.visualizer_mode;
        let visualizer_enabled = appearance.visualizer_mode != VisualizerMode::Off;
        let mut next = self.config.clone();
        next.appearance = appearance;
        if let Some(path) = &self.config_path {
            next.save_to(path)?;
        }
        self.config = next;
        if visualizer_changed {
            let _ = self.send_command(PlaybackCommand::SetVisualizerEnabled(visualizer_enabled));
        }
        Ok(vec![ControllerEvent::Osd(
            OsdMessage::AppearanceSettingsSaved,
        )])
    }

    /// Change the audio-only visualizer mode, persist it and update the
    /// backend's auxiliary analysis decoder state immediately.
    pub fn set_visualizer_mode(&mut self, mode: VisualizerMode) -> Vec<ControllerEvent> {
        let changed = self.config.appearance.visualizer_mode != mode;
        self.config.appearance.visualizer_mode = mode;
        self.persist_config_best_effort();
        if changed {
            let _ = self.send_command(PlaybackCommand::SetVisualizerEnabled(
                mode != VisualizerMode::Off,
            ));
        }
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Visualizer(mode)),
        ]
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
            return vec![ControllerEvent::Osd(OsdMessage::NoMediaLoaded)];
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
                    OsdMessage::FavoriteAdded
                } else {
                    OsdMessage::FavoriteRemoved
                }));
                events
            }
            Err(err) => {
                tracing::warn!(%err, "failed to toggle favorite");
                vec![ControllerEvent::Osd(OsdMessage::FavoriteUpdateFailed(
                    err.to_string(),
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
                    events.push(ControllerEvent::Osd(OsdMessage::FavoriteRemoved));
                }
                events
            }
            Err(err) => {
                tracing::warn!(%err, "failed to remove favorite");
                vec![ControllerEvent::Osd(OsdMessage::FavoriteUpdateFailed(
                    err.to_string(),
                ))]
            }
        }
    }

    /// List all favorites filtered by an optional search query (not capped at
    /// 500 so Favorites Play All includes every entry).
    pub fn favorites(&self, query: &str) -> Vec<FavoriteEntry> {
        match self.db.list_favorites(query, usize::MAX) {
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
            return vec![ControllerEvent::Osd(OsdMessage::NotAFolder(
                path.display().to_string(),
            ))];
        }
        let path_string = path.to_string_lossy().into_owned();
        match self.db.add_library_folder(&path_string) {
            Ok(_) => vec![
                ControllerEvent::LibraryChanged,
                ControllerEvent::Osd(OsdMessage::LibraryFolderAdded),
            ],
            Err(err) => {
                tracing::warn!(%err, "failed to add library folder");
                vec![ControllerEvent::Osd(OsdMessage::LibraryFolderAddFailed(
                    err.to_string(),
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
                    events.push(ControllerEvent::Osd(OsdMessage::LibraryFolderRemoved));
                }
                events
            }
            Err(err) => {
                tracing::warn!(%err, "failed to remove library folder");
                vec![ControllerEvent::Osd(OsdMessage::LibraryFolderRemoveFailed(
                    err.to_string(),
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
                ControllerEvent::Osd(OsdMessage::LibraryScanComplete(count)),
            ],
            Err(err) => {
                tracing::warn!(%err, "failed to sync library scan");
                vec![ControllerEvent::Osd(OsdMessage::LibraryScanFailed(
                    err.to_string(),
                ))]
            }
        }
    }

    /// List local video library items still missing duration or dimensions
    /// for the background metadata probe worker.
    pub fn missing_video_metadata_items(&self, limit: usize) -> Vec<LibraryItem> {
        self.missing_video_metadata_items_after(limit, None)
    }

    /// Bounded keyset page of missing-metadata local videos after `cursor`.
    pub fn missing_video_metadata_items_after(
        &self,
        limit: usize,
        cursor: Option<VideoMetadataProbeCursor>,
    ) -> Vec<LibraryItem> {
        match self
            .db
            .library_items_missing_video_metadata_after(limit, cursor)
        {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!(%err, "failed to list library items missing video metadata");
                Vec::new()
            }
        }
    }

    /// Persist probed video metadata only when the row still matches the
    /// `modified_at` observed when the probe was queued.
    pub fn update_probed_video_metadata(
        &mut self,
        uri: &str,
        expected_modified_at: Option<i64>,
        duration_secs: Option<f64>,
        video_width: Option<u32>,
        video_height: Option<u32>,
    ) -> Result<(Vec<ControllerEvent>, VideoMetadataUpdateOutcome), CoreError> {
        let outcome = self.db.update_video_metadata_if_modified(
            uri,
            expected_modified_at,
            duration_secs,
            video_width,
            video_height,
        )?;
        let events = match outcome {
            VideoMetadataUpdateOutcome::Updated => vec![ControllerEvent::LibraryChanged],
            VideoMetadataUpdateOutcome::Unchanged | VideoMetadataUpdateOutcome::Stale => Vec::new(),
        };
        Ok((events, outcome))
    }

    /// Persist probed or live playback video metadata for an indexed library
    /// item and notify the UI when a stored row actually changed.
    pub fn update_video_metadata(
        &mut self,
        uri: &str,
        duration_secs: Option<f64>,
        video_width: Option<u32>,
        video_height: Option<u32>,
    ) -> Vec<ControllerEvent> {
        match self
            .db
            .update_video_metadata(uri, duration_secs, video_width, video_height)
        {
            Ok(true) => vec![ControllerEvent::LibraryChanged],
            Ok(false) => Vec::new(),
            Err(err) => {
                tracing::warn!(%err, "failed to persist library item video metadata");
                Vec::new()
            }
        }
    }

    /// List indexed library items filtered by kind and query.
    pub fn library_items(&self, kind: Option<MediaKind>, query: &str) -> Vec<LibraryItem> {
        match self.db.list_library_items(kind, query, usize::MAX) {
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
        let checkpoint = self.state.playlist.navigation_checkpoint();
        match self.state.playlist.next_manual() {
            Some(index) => self.load_index_with_mode(index, true, false, Some(&checkpoint)),
            None => Vec::new(),
        }
    }

    pub fn previous_track(&mut self) -> Vec<ControllerEvent> {
        let checkpoint = self.state.playlist.navigation_checkpoint();
        match self.state.playlist.previous_manual() {
            Some(index) => self.load_index_with_mode(index, true, false, Some(&checkpoint)),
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
        self.sync_crossfade_gain();
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd(OsdMessage::PlaybackMode(mode)),
        ]
    }

    pub fn cycle_repeat_mode(&mut self) -> Vec<ControllerEvent> {
        let mode = self.state.playlist.cycle_repeat_mode();
        self.state.snapshot.repeat_mode = mode;
        self.config.default_repeat_mode = mode;
        self.sync_crossfade_gain();
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::Osd(OsdMessage::PlaybackMode(mode)),
        ]
    }

    pub fn remove_playlist_item(&mut self, index: usize) -> Vec<ControllerEvent> {
        let current = self.state.playlist.current_index();
        let removed_current = current == Some(index) && self.state.snapshot.source.is_some();
        if removed_current && self.state.snapshot.status != PlaybackStatus::Stopped {
            // Persist the active item's position while it is still the
            // playlist cursor; removing it first would change the cursor and
            // its playlist-range context before saving.
            self.flush_watch_time();
            self.save_current_position();
        }
        if self.state.playlist.remove(index).is_none() {
            return Vec::new();
        }
        let mut events = vec![ControllerEvent::PlaylistChanged];
        if removed_current {
            if self.state.snapshot.status == PlaybackStatus::Stopped {
                // Removing the stopped source must not start the next queue
                // item; drop the stale snapshot while keeping the queue cursor.
                self.reset_snapshot_to_idle();
                events.push(ControllerEvent::StateChanged);
            } else {
                match self.state.playlist.current_index() {
                    Some(next_index) => events.extend(self.load_index(next_index, true)),
                    None => {
                        if self.state.snapshot.source.is_some() {
                            let _ = self.send_command(PlaybackCommand::Stop);
                            self.pending_audio_languages = None;
                            self.pending_subtitle_languages = None;
                        }
                        self.reset_snapshot_to_idle();
                        events.push(ControllerEvent::StateChanged);
                    }
                }
            }
        } else if self.state.playlist.is_empty() {
            self.reset_snapshot_to_idle();
            events.push(ControllerEvent::StateChanged);
        }
        self.save_queue_best_effort();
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
        if self.state.snapshot.source.is_some()
            && self.state.snapshot.status != PlaybackStatus::Stopped
        {
            self.flush_watch_time();
            self.save_current_position();
            let _ = self.send_command(PlaybackCommand::Stop);
            self.pending_audio_languages = None;
            self.pending_subtitle_languages = None;
        }
        self.state.playlist.clear();
        self.save_queue_best_effort();
        self.reset_snapshot_to_idle();
        vec![
            ControllerEvent::PlaylistChanged,
            ControllerEvent::StateChanged,
        ]
    }

    // ------------------------------------------------------------------
    // Dynamic smart playlists
    // ------------------------------------------------------------------

    /// Return the indexed library items currently matching a built-in smart
    /// playlist definition.
    pub fn smart_playlist_items(&self, kind: SmartPlaylistKind) -> Vec<LibraryItem> {
        match self.db.smart_playlist_items(kind) {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!(%err, ?kind, "failed to load smart playlist items");
                Vec::new()
            }
        }
    }

    /// Replace the queue with the items of a smart playlist and start playing.
    pub fn play_smart_playlist(&mut self, kind: SmartPlaylistKind) -> Vec<ControllerEvent> {
        let sources: Vec<MediaSource> = self
            .smart_playlist_items(kind)
            .iter()
            .map(LibraryItem::source)
            .collect();
        if sources.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistEmpty)];
        }
        self.load_playlist_and_play(sources, 0)
    }

    /// Append the items of a smart playlist to the current queue.
    pub fn enqueue_smart_playlist(&mut self, kind: SmartPlaylistKind) -> Vec<ControllerEvent> {
        let sources: Vec<MediaSource> = self
            .smart_playlist_items(kind)
            .iter()
            .map(LibraryItem::source)
            .collect();
        if sources.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistEmpty)];
        }
        self.enqueue_sources(sources)
    }

    // ------------------------------------------------------------------
    // Custom smart playlists (schema v10, extended in v11/v12)
    // ------------------------------------------------------------------

    /// List user-defined dynamic smart playlist rules.
    pub fn custom_smart_playlists(&self) -> Vec<CustomSmartPlaylist> {
        match self.db.list_custom_smart_playlists() {
            Ok(rules) => rules,
            Err(err) => {
                tracing::warn!(%err, "failed to list custom smart playlists");
                Vec::new()
            }
        }
    }

    /// Return the indexed library items currently matching a custom rule.
    pub fn custom_smart_playlist_items(&self, id: i64) -> Vec<LibraryItem> {
        match self.db.custom_smart_playlist_items(id) {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!(%err, id, "failed to load custom smart playlist items");
                Vec::new()
            }
        }
    }

    /// Evaluate an unsaved rule draft for the editor's match preview.
    pub fn preview_custom_smart_playlist(
        &self,
        draft: &CustomSmartPlaylistDraft,
    ) -> Vec<LibraryItem> {
        match self.db.preview_custom_smart_playlist(draft) {
            Ok(items) => items,
            Err(err) => {
                tracing::warn!(%err, "failed to preview custom smart playlist");
                Vec::new()
            }
        }
    }

    /// Validate a rule draft, mapping storage/input errors to localized OSD
    /// events with distinct messages for empty names, out-of-range limits and
    /// invalid duration/date ranges.
    fn custom_smart_playlist_validation_error(
        err: &CoreError,
        create_failed: fn(String) -> OsdMessage,
    ) -> OsdMessage {
        let message = err.to_string();
        if message.contains("name cannot be empty") {
            OsdMessage::SmartPlaylistNameEmpty
        } else if message.contains("limit must be between") {
            OsdMessage::SmartPlaylistInvalidLimit
        } else if message.contains("minimum duration cannot exceed maximum duration") {
            OsdMessage::SmartPlaylistInvalidDurationRange
        } else if message.contains("added within days must be a positive whole number") {
            OsdMessage::SmartPlaylistInvalidAddedWithin
        } else {
            create_failed(message)
        }
    }

    /// Create a custom smart playlist from a user-edited draft.
    pub fn create_custom_smart_playlist(
        &mut self,
        draft: &CustomSmartPlaylistDraft,
    ) -> Vec<ControllerEvent> {
        let draft = match draft.normalized() {
            Ok(draft) => draft,
            Err(err) => {
                return vec![ControllerEvent::Osd(
                    Self::custom_smart_playlist_validation_error(
                        &err,
                        OsdMessage::SmartPlaylistCreateFailed,
                    ),
                )];
            }
        };
        match self.db.custom_smart_playlist_by_name(&draft.name) {
            Ok(Some(_)) => {
                return vec![ControllerEvent::Osd(
                    OsdMessage::SmartPlaylistAlreadyExists(draft.name),
                )];
            }
            Ok(None) => {}
            Err(err) => {
                return vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistCreateFailed(
                    err.to_string(),
                ))];
            }
        }
        match self.db.create_custom_smart_playlist(&draft) {
            Ok(rule) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(OsdMessage::SmartPlaylistCreated(rule.name)),
            ],
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistCreateFailed(
                err.to_string(),
            ))],
        }
    }

    /// Update an existing custom smart playlist rule.
    pub fn update_custom_smart_playlist(
        &mut self,
        id: i64,
        draft: &CustomSmartPlaylistDraft,
    ) -> Vec<ControllerEvent> {
        let draft = match draft.normalized() {
            Ok(draft) => draft,
            Err(err) => {
                return vec![ControllerEvent::Osd(
                    Self::custom_smart_playlist_validation_error(
                        &err,
                        OsdMessage::SmartPlaylistUpdateFailed,
                    ),
                )];
            }
        };
        match self.db.custom_smart_playlist_by_name(&draft.name) {
            Ok(Some(existing)) if existing.id != id => {
                return vec![ControllerEvent::Osd(
                    OsdMessage::SmartPlaylistAlreadyExists(draft.name),
                )];
            }
            Ok(_) => {}
            Err(err) => {
                return vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistUpdateFailed(
                    err.to_string(),
                ))];
            }
        }
        match self.db.update_custom_smart_playlist(id, &draft) {
            Ok(true) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(OsdMessage::SmartPlaylistUpdated(draft.name)),
            ],
            Ok(false) => vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistNotFound)],
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistUpdateFailed(
                err.to_string(),
            ))],
        }
    }

    /// Delete a custom smart playlist rule.
    pub fn delete_custom_smart_playlist(&mut self, id: i64) -> Vec<ControllerEvent> {
        match self.db.delete_custom_smart_playlist(id) {
            Ok(true) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(OsdMessage::SmartPlaylistDeleted),
            ],
            Ok(false) => vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistNotFound)],
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistDeleteFailed(
                err.to_string(),
            ))],
        }
    }

    /// Replace the queue with the items of a custom smart playlist and start
    /// playing. Empty or unknown rules emit a structured OSD message.
    pub fn play_custom_smart_playlist(&mut self, id: i64) -> Vec<ControllerEvent> {
        let sources: Vec<MediaSource> = self
            .custom_smart_playlist_items(id)
            .iter()
            .map(LibraryItem::source)
            .collect();
        if sources.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistEmpty)];
        }
        self.load_playlist_and_play(sources, 0)
    }

    /// Append the items of a custom smart playlist to the current queue.
    pub fn enqueue_custom_smart_playlist(&mut self, id: i64) -> Vec<ControllerEvent> {
        let sources: Vec<MediaSource> = self
            .custom_smart_playlist_items(id)
            .iter()
            .map(LibraryItem::source)
            .collect();
        if sources.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::SmartPlaylistEmpty)];
        }
        self.enqueue_sources(sources)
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
            return vec![ControllerEvent::Osd(OsdMessage::InvalidPlaylistName)];
        };
        match self.db.playlist_by_name(&name) {
            Ok(Some(_)) => {
                return vec![ControllerEvent::Osd(OsdMessage::PlaylistAlreadyExists(
                    name,
                ))];
            }
            Ok(None) => {}
            Err(err) => {
                return vec![ControllerEvent::Osd(OsdMessage::PlaylistCreateFailed(
                    err.to_string(),
                ))];
            }
        }
        match self.db.create_playlist(&name) {
            Ok(_) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(OsdMessage::PlaylistCreated(name)),
            ],
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::PlaylistCreateFailed(
                err.to_string(),
            ))],
        }
    }

    /// Save the current queue as a named playlist. Existing playlists are
    /// protected from silent replacement; use
    /// [`PlaybackController::save_queue_as_playlist_with_overwrite`] after
    /// explicit user confirmation to intentionally replace one.
    pub fn save_queue_as_playlist(&mut self, name: &str) -> Vec<ControllerEvent> {
        self.save_queue_as_playlist_with_overwrite(name, false)
    }

    /// Save the current queue as a named playlist, optionally replacing an
    /// existing playlist's items when `overwrite` is true.
    pub fn save_queue_as_playlist_with_overwrite(
        &mut self,
        name: &str,
        overwrite: bool,
    ) -> Vec<ControllerEvent> {
        let Some(name) = Self::normalized_playlist_name(name) else {
            return vec![ControllerEvent::Osd(OsdMessage::InvalidPlaylistName)];
        };
        let existing = match self.db.playlist_by_name(&name) {
            Ok(existing) => existing,
            Err(err) => {
                return vec![ControllerEvent::Osd(OsdMessage::PlaylistSaveFailed(
                    err.to_string(),
                ))];
            }
        };
        if existing.is_some() && !overwrite {
            return vec![ControllerEvent::Osd(OsdMessage::PlaylistAlreadyExists(
                name,
            ))];
        }
        let playlist_id = match existing {
            Some(existing) => existing.id,
            None => match self.db.create_playlist(&name) {
                Ok(id) => id,
                Err(err) => {
                    return vec![ControllerEvent::Osd(OsdMessage::PlaylistCreateFailed(
                        err.to_string(),
                    ))];
                }
            },
        };
        let items = self.state.playlist.items().to_vec();
        if let Err(err) = self.db.replace_playlist_items(playlist_id, &items) {
            return vec![ControllerEvent::Osd(OsdMessage::PlaylistSaveFailed(
                err.to_string(),
            ))];
        }
        vec![
            ControllerEvent::SavedPlaylistsChanged,
            ControllerEvent::Osd(OsdMessage::PlaylistSaved(name)),
        ]
    }

    pub fn add_current_to_playlist(&mut self, playlist_id: i64) -> Vec<ControllerEvent> {
        let snapshot = self.state.snapshot.clone();
        let current_item = self.state.playlist.current().cloned();
        let Some(source) = snapshot.source.clone() else {
            return vec![ControllerEvent::Osd(OsdMessage::NothingPlaying)];
        };
        let title = if snapshot.title.trim().is_empty() {
            title_from_source(&source)
        } else {
            snapshot.title.clone()
        };
        let duration_secs = current_item
            .as_ref()
            .and_then(|item| item.duration_secs)
            .or_else(|| (snapshot.duration > 0.0).then_some(snapshot.duration));
        let item = PlaylistItem {
            source,
            title,
            duration_secs,
            start_secs: current_item.as_ref().and_then(|item| item.start_secs),
            end_secs: current_item.as_ref().and_then(|item| item.end_secs),
        };
        match self.db.add_playlist_item(playlist_id, &item) {
            Ok(()) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(OsdMessage::PlaylistItemAdded),
            ],
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::PlaylistUpdateFailed(
                err.to_string(),
            ))],
        }
    }

    pub fn load_saved_playlist(&mut self, playlist_id: i64) -> Vec<ControllerEvent> {
        self.load_saved_playlist_track(playlist_id, 0)
    }

    /// Load a saved playlist into the queue and start at `position`.
    pub fn load_saved_playlist_track(
        &mut self,
        playlist_id: i64,
        position: usize,
    ) -> Vec<ControllerEvent> {
        let items = match self.db.playlist_items(playlist_id) {
            Ok(items) => items,
            Err(err) => {
                return vec![ControllerEvent::Osd(OsdMessage::PlaylistUpdateFailed(
                    err.to_string(),
                ))];
            }
        };
        if items.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::PlaylistEmpty)];
        }
        if position >= items.len() {
            return vec![ControllerEvent::Osd(OsdMessage::PlaylistItemNotFound)];
        }
        self.state.playlist.set_items(items);
        let mut events = self.load_index(position, true);
        if events.contains(&ControllerEvent::StateChanged) {
            events.push(ControllerEvent::Osd(OsdMessage::PlaylistLoaded));
        }
        events
    }

    pub fn rename_saved_playlist(
        &mut self,
        playlist_id: i64,
        new_name: &str,
    ) -> Vec<ControllerEvent> {
        let Some(new_name) = Self::normalized_playlist_name(new_name) else {
            return vec![ControllerEvent::Osd(OsdMessage::InvalidPlaylistName)];
        };
        match self.db.rename_playlist(playlist_id, &new_name) {
            Ok(true) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(OsdMessage::PlaylistRenamed(new_name)),
            ],
            Ok(false) => vec![ControllerEvent::Osd(OsdMessage::PlaylistNameUnavailable)],
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::PlaylistRenameFailed(
                err.to_string(),
            ))],
        }
    }

    pub fn delete_saved_playlist(&mut self, playlist_id: i64) -> Vec<ControllerEvent> {
        match self.db.delete_playlist(playlist_id) {
            Ok(true) => vec![
                ControllerEvent::SavedPlaylistsChanged,
                ControllerEvent::Osd(OsdMessage::PlaylistDeleted),
            ],
            Ok(false) => vec![ControllerEvent::Osd(OsdMessage::PlaylistNotFound)],
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::PlaylistDeleteFailed(
                err.to_string(),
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
                ControllerEvent::Osd(OsdMessage::PlaylistItemRemoved),
            ],
            Ok(false) => vec![ControllerEvent::Osd(OsdMessage::PlaylistItemNotFound)],
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::PlaylistUpdateFailed(
                err.to_string(),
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
                OsdMessage::UrlEmpty
            } else {
                OsdMessage::InvalidUrl(raw_url.trim().to_string())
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
                return vec![ControllerEvent::Osd(OsdMessage::PlaylistReadFailed {
                    path: path.display().to_string(),
                    error: err.to_string(),
                })];
            }
        };
        let content = crate::lyrics::decode_lyrics_bytes(&bytes);
        let items = parse_m3u(&content, path.parent());
        if items.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::PlaylistNoEntries(
                path.display().to_string(),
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
        if !events
            .iter()
            .any(|event| matches!(event, ControllerEvent::Osd(OsdMessage::Error(_))))
        {
            events.push(ControllerEvent::Osd(OsdMessage::PlaylistImported(count)));
        }
        events
    }

    pub fn export_queue_to_m3u(&self, path: &Path) -> Result<(), CoreError> {
        let content = format_m3u(self.state.playlist.items());
        crate::lyrics::write_atomic(path, content.as_bytes())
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
        if matches!(
            &event,
            PlaybackEvent::LoadStarted { .. } | PlaybackEvent::StopApplied
        ) {
            self.pending_backend_markers = self.pending_backend_markers.saturating_sub(1);
            return Vec::new();
        }
        if self.pending_backend_markers > 0 {
            // Events queued before the backend accepted our latest Load/Stop
            // command belong to a previous generation and must not mutate the
            // newly selected state. Global, non-file-scoped events are safe to
            // process immediately.
            let global_event = matches!(
                &event,
                PlaybackEvent::AudioDevicesUpdated { .. }
                    | PlaybackEvent::VolumeChanged { .. }
                    | PlaybackEvent::SpeedChanged(_)
                    | PlaybackEvent::ScreenshotSaved(_)
                    | PlaybackEvent::ScreenshotFailed(_)
                    | PlaybackEvent::CapabilitiesChanged(_)
            );
            if !global_event {
                return Vec::new();
            }
        }
        let is_media_loaded = matches!(&event, PlaybackEvent::MediaLoaded(_));
        let load_failed = matches!(
            &event,
            PlaybackEvent::Error(_)
                | PlaybackEvent::EndOfFile {
                    reason: EofReason::Error
                }
        );
        // --- Profiles & Workflow ---
        let stats_profile_probe = match &event {
            PlaybackEvent::StatsUpdated(stats) => {
                let key = (
                    stats.video_height,
                    color_transfer_is_hdr(&stats.color_transfer),
                );
                let meaningful = stats.video_height > 0 || !stats.color_transfer.trim().is_empty();
                meaningful.then_some(key)
            }
            _ => None,
        };
        let chapter_event = matches!(
            &event,
            PlaybackEvent::MediaLoaded(_)
                | PlaybackEvent::ChaptersUpdated(_)
                | PlaybackEvent::CurrentChapterChanged(_)
                | PlaybackEvent::PositionChanged { .. }
        );
        let tracks_updated = matches!(&event, PlaybackEvent::TracksUpdated { .. });
        let live_video_metadata = match &event {
            PlaybackEvent::MediaLoaded(meta) => {
                let duration = (meta.duration_secs.is_finite() && meta.duration_secs > 0.0)
                    .then_some(meta.duration_secs);
                let (width, height) = if meta.has_video {
                    (
                        meta.width.filter(|value| *value > 0),
                        meta.height.filter(|value| *value > 0),
                    )
                } else {
                    (None, None)
                };
                (duration.is_some() || width.is_some() || height.is_some())
                    .then_some((duration, width, height))
            }
            PlaybackEvent::StatsUpdated(stats) => {
                let width = (stats.video_width > 0).then_some(stats.video_width);
                let height = (stats.video_height > 0).then_some(stats.video_height);
                (width.is_some() || height.is_some()).then_some((None, width, height))
            }
            _ => None,
        }
        .and_then(|(duration, width, height)| {
            let source = self.state.snapshot.source.as_ref()?;
            let MediaSource::LocalPath(path) = source else {
                return None;
            };
            if classify_media_path(path) != Some(MediaKind::Video) {
                return None;
            }
            Some((source.storage_uri(), duration, width, height))
        });
        let restore_paused_after_load = is_media_loaded && self.pending_load_pause;
        if is_media_loaded || load_failed {
            self.pending_load_pause = false;
        }
        if let PlaybackEvent::CapabilitiesChanged(capabilities) = &event {
            self.apply_capabilities(capabilities.clone());
        }
        let effects = self.state.on_event(event);
        if restore_paused_after_load {
            self.state.snapshot.status = PlaybackStatus::Paused;
            self.state.last_watch_position = None;
        }
        // --- Audiophile Engine ---
        self.sync_crossfade_gain();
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
                    mark_watched,
                } => {
                    if let Err(err) = self.db.save_position_with_watched(
                        &uri,
                        &title,
                        position,
                        duration,
                        audio_track,
                        subtitle_track,
                        secondary_subtitle_track,
                        mark_watched,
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
                    if let Some(timer_events) = self.handle_end_of_file_sleep_timer() {
                        events.extend(timer_events);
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
        if load_failed {
            self.pending_external_subtitles.clear();
        }
        if is_media_loaded && !self.pending_external_subtitles.is_empty() {
            let subtitles = std::mem::take(&mut self.pending_external_subtitles);
            for subtitle in subtitles {
                // --- Subtitle Study Tools ---
                let _ = self.send_command(PlaybackCommand::AddExternalSubtitle(subtitle));
            }
        }
        if tracks_updated {
            self.select_pending_profile_tracks();
            self.sync_loaded_subtitle_with_track();
        }
        // --- Profiles & Workflow ---
        if is_media_loaded {
            self.profile_stats_evaluated = None;
            events.extend(self.evaluate_auto_profile());
        } else if let Some(key) = stats_profile_probe
            && self.profile_stats_evaluated != Some(key)
        {
            self.profile_stats_evaluated = Some(key);
            let profile_events = self.evaluate_auto_profile();
            let changed = !profile_events.is_empty();
            events.extend(profile_events);
            if changed {
                events.extend(self.evaluate_chapter_transition());
            }
        }
        if chapter_event {
            events.extend(self.evaluate_chapter_transition());
        }
        if let Some((uri, duration, width, height)) = live_video_metadata {
            match self.db.update_video_metadata(&uri, duration, width, height) {
                Ok(true) if !events.contains(&ControllerEvent::LibraryChanged) => {
                    events.push(ControllerEvent::LibraryChanged);
                }
                Ok(_) => {}
                Err(err) => {
                    tracing::warn!(%err, "failed to backfill video metadata for library item");
                }
            }
        }
        events
    }

    // --- Audio Visuals, Tags & Groups ---

    /// Apply edited audio tag metadata to the matching SQLite library row and,
    /// when the edited local file is currently loaded, refresh the snapshot
    /// title/artist/album used by the window title and MPRIS2.
    pub fn apply_audio_tag_metadata(
        &mut self,
        uri: &str,
        title: &str,
        artist: Option<&str>,
        album: Option<&str>,
    ) -> Vec<ControllerEvent> {
        let _ = self
            .db
            .update_library_item_metadata(uri, title, artist, album);
        let current_uri = self
            .state
            .snapshot
            .source
            .as_ref()
            .map(MediaSource::storage_uri);
        if current_uri.as_deref() == Some(uri) {
            self.state.snapshot.title = title.to_string();
            if let Some(metadata) = self.state.snapshot.metadata.as_mut() {
                metadata.title = title.to_string();
                metadata.artist = artist
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string);
                metadata.album = album
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .map(str::to_string);
            }
        }
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::LibraryChanged,
        ]
    }

    // ------------------------------------------------------------------
    // Video Crop, Export & Danmaku
    // ------------------------------------------------------------------

    /// Set the active video crop mode and persist it into the snapshot.
    pub fn set_video_crop(&mut self, mode: crate::backend::VideoCropMode) -> Vec<ControllerEvent> {
        let mode = mode.sanitized();
        let _ = self.send_command(PlaybackCommand::SetVideoCrop(mode));
        self.state.snapshot.video_crop = mode;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::VideoCrop(mode)),
        ]
    }

    /// Cycle Off → Auto → 2.35:1 → 16:9 → 4:3 → Off.
    pub fn cycle_video_crop(&mut self) -> Vec<ControllerEvent> {
        let next = self.state.snapshot.video_crop.next();
        self.set_video_crop(next)
    }

    /// Validate, persist and apply danmaku overlay settings.
    pub fn update_danmaku_config(
        &mut self,
        mut danmaku: crate::danmaku::DanmakuConfig,
    ) -> Vec<ControllerEvent> {
        danmaku.validate();
        self.config.danmaku = danmaku;
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::Danmaku(self.config.danmaku.enabled)),
        ]
    }

    pub fn set_danmaku_enabled(&mut self, enabled: bool) -> Vec<ControllerEvent> {
        let mut danmaku = self.config.danmaku.clone();
        danmaku.enabled = enabled;
        self.update_danmaku_config(danmaku)
    }

    pub fn toggle_danmaku(&mut self) -> Vec<ControllerEvent> {
        let enabled = !self.config.danmaku.enabled;
        self.set_danmaku_enabled(enabled)
    }

    /// Persist the preferred contact-sheet grid preset.
    pub fn set_contact_sheet_grid(
        &mut self,
        grid: crate::export::ContactSheetGrid,
    ) -> Vec<ControllerEvent> {
        self.config.export.contact_sheet_grid = grid;
        self.persist_config_best_effort();
        vec![ControllerEvent::Osd(OsdMessage::ContactSheetGrid(grid))]
    }

    /// Validate and persist export preferences.
    pub fn update_export_config(
        &mut self,
        mut export: crate::config::ExportConfig,
    ) -> Vec<ControllerEvent> {
        export.validate();
        self.config.export = export;
        self.persist_config_best_effort();
        vec![ControllerEvent::Osd(OsdMessage::ExportSettingsSaved)]
    }

    // --- Profiles & Workflow ---
    // ------------------------------------------------------------------

    fn profile_is_active(&self) -> bool {
        self.profile_overrides.is_some() || self.state.snapshot.active_profile.is_some()
    }

    fn effective_chapter_skip_config(&self) -> ChapterSkipConfig {
        let mut chapter_skip = self.config.chapter_skip.clone();
        if let Some(mode) = self
            .profile_overrides
            .as_ref()
            .and_then(|overrides| overrides.chapter_skip_mode)
        {
            chapter_skip.mode = mode;
        }
        chapter_skip
    }

    fn mark_profile_manual_pin(&mut self) {
        self.profile_manual_pin_uri = Some(
            self.state
                .snapshot
                .source
                .as_ref()
                .map(MediaSource::storage_uri)
                .unwrap_or_default(),
        );
    }

    fn profile_is_manually_pinned(&self) -> bool {
        let Some(pinned) = &self.profile_manual_pin_uri else {
            return false;
        };
        match self.state.snapshot.source.as_ref() {
            Some(source) => *pinned == source.storage_uri(),
            None => true,
        }
    }

    fn profile_match_context(&self) -> ProfileMatchContext {
        let snapshot = &self.state.snapshot;
        let source = snapshot.source.as_ref();
        let media_kind = if let Some(metadata) = &snapshot.metadata {
            Some(if metadata.has_video {
                MediaKind::Video
            } else {
                MediaKind::Audio
            })
        } else {
            source
                .and_then(|source| source.local_path())
                .and_then(classify_media_path)
        };
        let path = source
            .map(|source| match source {
                MediaSource::LocalPath(path) => path.to_string_lossy().into_owned(),
                MediaSource::Uri(uri) => uri.clone(),
                MediaSource::FileDescriptor { display_name, .. } => display_name.clone(),
            })
            .unwrap_or_default();
        let height = snapshot
            .metadata
            .as_ref()
            .and_then(|metadata| metadata.height)
            .or_else(|| (snapshot.stats.video_height > 0).then_some(snapshot.stats.video_height));
        ProfileMatchContext {
            media_kind,
            path,
            height,
            hdr: color_transfer_is_hdr(&snapshot.stats.color_transfer),
            network: source.is_some_and(media_source_is_network),
        }
    }

    fn build_profile_effective_config(&self, overrides: Option<&ProfileOverrides>) -> Config {
        let mut effective = self.config.clone();
        if let Some(overrides) = overrides {
            if let Some(mode) = overrides.hwdec {
                effective.hwdec = mode;
            }
            if let Some(mode) = overrides.deinterlace {
                effective.video.deinterlace = mode;
            }
            if let Some(mode) = overrides.tone_mapping {
                effective.video.tone_mapping = mode;
            }
            if let Some(enabled) = overrides.deband {
                effective.video.deband = enabled;
            }
            if let Some(enabled) = overrides.interpolation {
                effective.video.interpolation = enabled;
            }
            if let Some(shaders) = &overrides.shaders {
                effective.video.active_shaders = shaders.clone();
                effective.video.validate();
            }
            if let Some(mode) = overrides.audio_normalization {
                effective.audio.normalization = mode;
            }
            if let Some(speed) = overrides.speed {
                effective.speed = self.capabilities.clamp_speed(speed);
            }
            if let Some(mode) = overrides.chapter_skip_mode {
                effective.chapter_skip.mode = mode;
            }
            if let Some(scale) = overrides.subtitle_scale {
                effective.subtitles.scale = scale.clamp(0.5, 2.5);
            }
            if let Some(audio) = &overrides.preferred_audio_langs {
                effective.audio.preferred_languages = normalize_language_codes(audio);
            }
            if let Some(subtitle) = &overrides.preferred_subtitle_langs {
                effective.subtitles.preferred_languages = normalize_language_codes(subtitle);
            }
        }
        effective.hwdec = self.hwdec_capabilities.resolve(effective.hwdec);
        effective.volume = self.capabilities.clamp_volume(effective.volume);
        effective.speed = self.capabilities.clamp_speed(effective.speed);
        effective
    }

    // Track lists can arrive after the metadata that selected the profile.
    // Consume each preference once so later updates preserve manual choices.
    fn select_pending_profile_tracks(&mut self) {
        if !self.state.snapshot.audio_tracks.is_empty()
            && let Some(languages) = self.pending_audio_languages.take()
            && let Some(id) =
                first_track_for_languages(&self.state.snapshot.audio_tracks, &languages)
            && self.state.snapshot.active_audio_track != Some(id)
        {
            self.set_audio_track(Some(id));
        }
        if !self.state.snapshot.subtitle_tracks.is_empty()
            && let Some(languages) = self.pending_subtitle_languages.take()
            && let Some(id) =
                first_track_for_languages(&self.state.snapshot.subtitle_tracks, &languages)
            && self.state.snapshot.active_subtitle_track != Some(id)
        {
            self.set_subtitle_track(Some(id));
        }
    }

    fn apply_profile_state(
        &mut self,
        overrides: Option<ProfileOverrides>,
        active_name: Option<String>,
    ) -> Vec<ControllerEvent> {
        let previous_eq_overridden = self
            .profile_overrides
            .as_ref()
            .is_some_and(|overrides| overrides.eq_preset.is_some());
        let next_eq_preset = overrides.as_ref().and_then(|overrides| overrides.eq_preset);
        let previous_effective =
            self.build_profile_effective_config(self.profile_overrides.as_ref());
        let effective = self.build_profile_effective_config(overrides.as_ref());
        let new_eq = if let Some(preset) = next_eq_preset {
            if !previous_eq_overridden {
                // Remember the session equalizer once, before the first
                // profile EQ override, so profile exit restores it.
                self.pre_profile_audio_eq = Some(self.state.snapshot.audio_eq);
            }
            let mut eq = AudioEqualizer::default().with_preset(preset);
            eq.enabled = true;
            Some(eq)
        } else if previous_eq_overridden {
            Some(self.pre_profile_audio_eq.take().unwrap_or_default())
        } else {
            None
        };
        if overrides.is_none() {
            self.pre_profile_audio_eq = None;
        }

        let shader_paths: Vec<PathBuf> = effective
            .video
            .active_shaders
            .iter()
            .map(PathBuf::from)
            .collect();
        let _ = self.send_command(PlaybackCommand::SetHwDecMode(effective.hwdec));
        let _ = self.send_command(PlaybackCommand::UpdateSubtitleStyle(
            effective.subtitles.clone(),
        ));
        let _ = self.send_command(PlaybackCommand::SetSpeed(effective.speed));
        let _ = self.send_command(PlaybackCommand::SetDeinterlace(effective.video.deinterlace));
        let _ = self.send_command(PlaybackCommand::SetToneMapping(
            effective.video.tone_mapping,
        ));
        let _ = self.send_command(PlaybackCommand::SetDeband(effective.video.deband));
        let _ = self.send_command(PlaybackCommand::SetInterpolation(
            effective.video.interpolation,
        ));
        let _ = self.send_command(PlaybackCommand::SetGlslShaders(shader_paths));
        let _ = self.send_command(PlaybackCommand::SetAudioNormalization(
            effective.audio.normalization,
        ));
        let _ = self.send_command(PlaybackCommand::SetPreferredLanguages {
            audio: effective.audio.preferred_languages.clone(),
            subtitle: effective.subtitles.preferred_languages.clone(),
        });
        let media_loaded =
            self.state.snapshot.metadata.is_some() && self.state.snapshot.status.is_active();
        if media_loaded {
            if previous_effective.audio.preferred_languages != effective.audio.preferred_languages {
                self.pending_audio_languages = Some(effective.audio.preferred_languages.clone());
            }
            if previous_effective.subtitles.preferred_languages
                != effective.subtitles.preferred_languages
            {
                self.pending_subtitle_languages =
                    Some(effective.subtitles.preferred_languages.clone());
            }
            self.select_pending_profile_tracks();
        }
        if let Some(eq) = new_eq {
            let _ = self.send_command(PlaybackCommand::SetAudioEqualizer(eq));
            self.state.snapshot.audio_eq = eq;
        }

        {
            let snapshot = &mut self.state.snapshot;
            snapshot.hwdec_requested = effective.hwdec;
            snapshot.deinterlace = effective.video.deinterlace;
            snapshot.tone_mapping = effective.video.tone_mapping;
            snapshot.deband = effective.video.deband;
            snapshot.interpolation = effective.video.interpolation;
            snapshot.active_shaders = effective.video.active_shaders.clone();
            snapshot.audio_normalization = effective.audio.normalization;
            snapshot.speed = effective.speed;
            snapshot.subtitle_scale = effective.subtitles.scale;
            snapshot.active_profile = active_name;
            snapshot.active_skip_prompt = None;
        }
        self.profile_overrides = overrides;
        self.state.last_evaluated_chapter = None;
        self.state.auto_skipped_chapters.clear();
        self.state.dismissed_skip_chapters.clear();
        vec![ControllerEvent::StateChanged]
    }

    /// Manually apply a profile by name. The manual choice is pinned for the
    /// currently loaded file so auto-matching does not override it.
    pub fn apply_profile(&mut self, name: impl AsRef<str>) -> Vec<ControllerEvent> {
        let name = name.as_ref();
        let trimmed = name.trim();
        let Some(mut profile) = self
            .config
            .profiles
            .iter()
            .find(|profile| profile_names_equal(&profile.name, trimmed))
            .cloned()
        else {
            return vec![ControllerEvent::Osd(OsdMessage::ProfileNotFound(
                trimmed.to_string(),
            ))];
        };
        profile.validate();
        if profile.name.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::ProfileNameEmpty)];
        }
        self.mark_profile_manual_pin();
        let name = profile.name;
        let mut events = self.apply_profile_state(Some(profile.overrides), Some(name.clone()));
        events.extend(self.evaluate_chapter_transition());
        events.push(ControllerEvent::Osd(OsdMessage::ProfileApplied(name)));
        events
    }

    /// Restore base configuration values from any active profile overrides.
    pub fn clear_active_profile(&mut self) -> Vec<ControllerEvent> {
        if self.profile_overrides.is_none() && self.state.snapshot.active_profile.is_none() {
            return Vec::new();
        }
        self.mark_profile_manual_pin();
        let mut events = self.apply_profile_state(None, None);
        events.extend(self.evaluate_chapter_transition());
        events.push(ControllerEvent::Osd(OsdMessage::ProfileCleared));
        events
    }

    /// Cycle through configured profiles and then back to the base setup.
    pub fn cycle_profile(&mut self) -> Vec<ControllerEvent> {
        let profiles = self.config.profiles.clone();
        if profiles.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::NoPlaybackProfiles)];
        }
        let current = self
            .state
            .snapshot
            .active_profile
            .as_deref()
            .and_then(|active| {
                profiles
                    .iter()
                    .position(|profile| profile_names_equal(&profile.name, active))
            });
        let next = match current {
            None => Some(profiles[0].name.clone()),
            Some(index) if index + 1 < profiles.len() => Some(profiles[index + 1].name.clone()),
            Some(_) => None,
        };
        match next {
            Some(name) => self.apply_profile(&name),
            None => self.clear_active_profile(),
        }
    }

    /// Capture the current playback configuration as a manual-only profile.
    pub fn capture_current_as_profile(&mut self, name: impl Into<String>) -> Vec<ControllerEvent> {
        let name = name.into().trim().to_string();
        if name.is_empty() {
            return vec![ControllerEvent::Osd(OsdMessage::ProfileNameEmpty)];
        }
        let effective = self.build_profile_effective_config(self.profile_overrides.as_ref());
        let snapshot = self.state.snapshot.clone();
        let mut overrides = ProfileOverrides {
            hwdec: Some(snapshot.hwdec_requested),
            deinterlace: Some(snapshot.deinterlace),
            tone_mapping: Some(snapshot.tone_mapping),
            deband: Some(snapshot.deband),
            interpolation: Some(snapshot.interpolation),
            shaders: Some(snapshot.active_shaders.clone()),
            audio_normalization: Some(snapshot.audio_normalization),
            eq_preset: (snapshot.audio_eq.enabled
                && snapshot.audio_eq.preset != AudioEqPreset::Custom)
                .then_some(snapshot.audio_eq.preset),
            speed: Some(snapshot.speed),
            chapter_skip_mode: Some(effective.chapter_skip.mode),
            subtitle_scale: Some(snapshot.subtitle_scale),
            preferred_audio_langs: Some(effective.audio.preferred_languages.clone()),
            preferred_subtitle_langs: Some(effective.subtitles.preferred_languages.clone()),
        };
        overrides.validate();
        let mut profile = PlaybackProfile {
            name: name.clone(),
            conditions: crate::profiles::ProfileConditions::default(),
            overrides,
        };
        profile.validate();
        let mut next = self.config.clone();
        if let Some(existing) = next
            .profiles
            .iter_mut()
            .find(|candidate| profile_names_equal(&candidate.name, &profile.name))
        {
            *existing = profile;
        } else {
            next.profiles.push(profile);
        }
        next.validate();
        if let Err(err) = next.validate_profile_names() {
            tracing::warn!(%err, "refusing to capture playback profile with invalid name");
            return vec![ControllerEvent::Osd(OsdMessage::ProfileSaveFailed(
                err.to_string(),
            ))];
        }
        if let Some(path) = &self.config_path
            && let Err(err) = next.save_to(path)
        {
            tracing::warn!(%err, path = %path.display(), "failed to persist captured profile");
            return vec![ControllerEvent::Osd(OsdMessage::ProfileSaveFailed(
                err.to_string(),
            ))];
        }
        self.config = next;
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::ProfileSaved(name)),
        ]
    }

    fn evaluate_auto_profile(&mut self) -> Vec<ControllerEvent> {
        self.evaluate_auto_profile_with_reapply(false)
    }

    fn evaluate_auto_profile_with_reapply(&mut self, reapply_same: bool) -> Vec<ControllerEvent> {
        if !self.config.auto_profiles_enabled || self.profile_is_manually_pinned() {
            return Vec::new();
        }
        let context = self.profile_match_context();
        let best = best_matching_profile_index(&self.config.profiles, &context);
        match best {
            Some(index) => {
                let mut profile = self.config.profiles[index].clone();
                profile.validate();
                let name = profile.name.clone();
                let same_active =
                    self.state.snapshot.active_profile.as_deref() == Some(name.as_str());
                if name.is_empty() || (same_active && !reapply_same) {
                    return Vec::new();
                }
                let mut events =
                    self.apply_profile_state(Some(profile.overrides), Some(name.clone()));
                if !same_active {
                    events.push(ControllerEvent::Osd(OsdMessage::ProfileAuto(name)));
                }
                events
            }
            None => {
                if self.profile_overrides.is_none() && self.state.snapshot.active_profile.is_none()
                {
                    return Vec::new();
                }
                let mut events = self.apply_profile_state(None, None);
                events.push(ControllerEvent::Osd(OsdMessage::ProfileCleared));
                events
            }
        }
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

// ------------------------------------------------------------------
// Subtitle Study Tools: transcript, sentence repeat, segment bookmarks,
// encoding override and `.srt` / `.vtt` / `.ass` / `.ssa` delay write-back
// ------------------------------------------------------------------

impl PlaybackController {
    fn bump_subtitle_document_revision(&mut self) {
        self.subtitle_document_revision = self.subtitle_document_revision.wrapping_add(1);
    }

    /// Install or replace the loaded external subtitle document, clear any
    /// embedded document and invalidate transcript caches exactly once.
    fn install_external_subtitle_document(&mut self, subtitle: LoadedSubtitle) {
        self.loaded_subtitle = Some(subtitle);
        self.embedded_subtitle = None;
        self.bump_subtitle_document_revision();
    }

    /// Clear the loaded external subtitle document only when one is present.
    fn clear_external_subtitle_document(&mut self) {
        if self.loaded_subtitle.take().is_some() {
            self.bump_subtitle_document_revision();
        }
    }

    /// Install or replace the extracted embedded subtitle document, clear any
    /// external document and invalidate transcript caches exactly once.
    fn install_embedded_subtitle_document(&mut self, track_id: i64, document: SubtitleDocument) {
        self.loaded_subtitle = None;
        self.embedded_subtitle = Some(EmbeddedSubtitle { track_id, document });
        self.bump_subtitle_document_revision();
    }

    /// Clear the extracted embedded subtitle document only when one is present.
    fn clear_embedded_subtitle_document(&mut self) {
        if self.embedded_subtitle.take().is_some() {
            self.bump_subtitle_document_revision();
        }
    }

    /// Clear both subtitle document variants, bumping the revision once only
    /// when something was actually loaded.
    fn clear_subtitle_document(&mut self) {
        if self.loaded_subtitle.is_some() || self.embedded_subtitle.is_some() {
            self.loaded_subtitle = None;
            self.embedded_subtitle = None;
            self.bump_subtitle_document_revision();
        }
    }

    fn load_external_subtitle_document(&mut self, path: &Path) {
        let codepage = self.config.subtitles.codepage.clone();
        let document = match SubtitleDocument::from_path(path, Some(&codepage)) {
            Ok(document) => document,
            Err(err) => {
                tracing::warn!(%err, path = %path.display(), "failed to parse external subtitle");
                SubtitleDocument {
                    format: SubtitleFormat::from_path(path).unwrap_or(SubtitleFormat::Srt),
                    cues: Vec::new(),
                }
            }
        };
        self.install_external_subtitle_document(LoadedSubtitle {
            path: path.to_path_buf(),
            document,
        });
    }

    /// Path of the external subtitle currently selected by libmpv, taken from
    /// the backend track list (`external` + `external-filename`). Embedded,
    /// disabled, or unknown selections return `None`.
    fn selected_external_subtitle_path(&self) -> Option<&Path> {
        let snapshot = &self.state.snapshot;
        let id = snapshot.active_subtitle_track?;
        snapshot
            .subtitle_tracks
            .iter()
            .find(|track| {
                track.id == id && track.track_type == TrackType::Subtitle && track.external
            })
            .and_then(|track| track.external_filename.as_deref())
            .filter(|path| !path.as_os_str().is_empty())
    }

    fn selected_embedded_subtitle_track_id(&self) -> Option<i64> {
        let snapshot = &self.state.snapshot;
        let id = snapshot.active_subtitle_track?;
        snapshot
            .subtitle_tracks
            .iter()
            .find(|track| {
                track.id == id && track.track_type == TrackType::Subtitle && !track.external
            })
            .map(|track| track.id)
    }

    fn sync_loaded_subtitle_with_track(&mut self) {
        let selected_external = self
            .selected_external_subtitle_path()
            .map(Path::to_path_buf);
        let external_matches = matches!(
            (selected_external.as_deref(), self.loaded_subtitle.as_ref()),
            (Some(path), Some(loaded)) if loaded.path == path
        );
        if !external_matches {
            if let Some(path) = selected_external {
                // Installing the external document also clears any embedded
                // document and bumps the revision once.
                self.load_external_subtitle_document(&path);
                return;
            }
            self.clear_external_subtitle_document();
        }
        let active_embedded = self.selected_embedded_subtitle_track_id();
        if self
            .embedded_subtitle
            .as_ref()
            .is_some_and(|embedded| Some(embedded.track_id) != active_embedded)
        {
            self.clear_embedded_subtitle_document();
        }
    }

    fn reload_selected_subtitle_document(&mut self) {
        if let Some(path) = self
            .selected_external_subtitle_path()
            .map(Path::to_path_buf)
        {
            self.load_external_subtitle_document(&path);
        } else {
            self.clear_external_subtitle_document();
            let active_embedded = self.selected_embedded_subtitle_track_id();
            if self
                .embedded_subtitle
                .as_ref()
                .is_some_and(|embedded| Some(embedded.track_id) != active_embedded)
            {
                self.clear_embedded_subtitle_document();
            }
        }
    }

    /// Monotonic revision of the loaded subtitle document. It changes on every
    /// effective load, reload/reparse, document switch and clear for both
    /// external and embedded documents, and stays stable for unchanged syncs.
    pub fn subtitle_document_revision(&self) -> u64 {
        self.subtitle_document_revision
    }

    /// Generation incremented for every new media load. Extraction requests
    /// capture this value and must present it when installing a document so
    /// stale results from a previous media item cannot attach, even when the
    /// new item reuses the same track ID.
    pub fn embedded_subtitle_media_generation(&self) -> u64 {
        self.embedded_subtitle_media_generation
    }

    /// Zero-based embedded subtitle stream ordinal for `track_id`, excluding
    /// external subtitle tracks. Returns `None` for unknown or external tracks.
    pub fn embedded_subtitle_stream_ordinal(&self, track_id: i64) -> Option<usize> {
        embedded_stream_ordinal(&self.state.snapshot.subtitle_tracks, track_id)
    }

    /// Attach a parsed embedded subtitle transcript for `track_id` that was
    /// extracted from the media generation `media_generation`. Returns an
    /// empty event list when the requested media generation is stale or the
    /// track is no longer the active embedded subtitle.
    pub fn set_embedded_subtitle_document(
        &mut self,
        track_id: i64,
        media_generation: u64,
        document: SubtitleDocument,
    ) -> Vec<ControllerEvent> {
        let is_current_media = media_generation == self.embedded_subtitle_media_generation;
        let is_active_embedded = self.state.snapshot.active_subtitle_track == Some(track_id)
            && self.state.snapshot.subtitle_tracks.iter().any(|track| {
                track.id == track_id && track.track_type == TrackType::Subtitle && !track.external
            })
            && self.selected_external_subtitle_path().is_none();
        if !is_current_media || !is_active_embedded {
            return Vec::new();
        }
        self.install_embedded_subtitle_document(track_id, document);
        vec![ControllerEvent::StateChanged]
    }

    /// True when an extracted embedded subtitle document is attached.
    pub fn embedded_subtitle_document_loaded(&self) -> bool {
        self.embedded_subtitle.is_some()
    }

    /// Parsed document of the currently loaded external or embedded
    /// subtitle, if any.
    pub fn subtitle_document(&self) -> Option<&SubtitleDocument> {
        self.loaded_subtitle
            .as_ref()
            .map(|subtitle| &subtitle.document)
            .or_else(|| {
                self.embedded_subtitle
                    .as_ref()
                    .map(|subtitle| &subtitle.document)
            })
    }

    /// Path of the currently loaded external subtitle, if any.
    pub fn loaded_subtitle_path(&self) -> Option<&Path> {
        self.loaded_subtitle
            .as_ref()
            .map(|subtitle| subtitle.path.as_path())
    }

    /// Active subtitle cue index at the current playback position, accounting
    /// for the live subtitle delay.
    pub fn active_subtitle_cue_index(&self) -> Option<usize> {
        let document = self.subtitle_document()?;
        let position = self.state.snapshot.position - self.state.snapshot.subtitle_delay;
        document.active_cue_index(position)
    }

    /// Active subtitle cue at the current playback position.
    pub fn active_subtitle_cue(&self) -> Option<(usize, &SubtitleCue)> {
        let document = self.subtitle_document()?;
        let position = self.state.snapshot.position - self.state.snapshot.subtitle_delay;
        document.active_cue(position)
    }

    fn active_subtitle_cue_range(&self) -> Option<(f64, f64, String)> {
        let (_, cue) = self.active_subtitle_cue()?;
        let delay = self.state.snapshot.subtitle_delay;
        let start = (cue.start_secs + delay).max(0.0);
        let end = (cue.end_secs + delay).max(start);
        Some((start, end, cue.text.clone()))
    }

    /// Live backend subtitle cue timing adjusted once by the current subtitle
    /// delay, or `None` when no valid timing is available.
    fn live_subtitle_cue_range(&self) -> Option<(f64, f64)> {
        let start = self.state.snapshot.live_subtitle_start_secs?;
        let end = self.state.snapshot.live_subtitle_end_secs?;
        if !start.is_finite() || !end.is_finite() || start < 0.0 || end <= start {
            return None;
        }
        let delay = self.state.snapshot.subtitle_delay;
        if !delay.is_finite() {
            return None;
        }
        let start = (start + delay).max(0.0);
        let raw_end = (end + delay).max(0.0);
        let duration = self.state.snapshot.duration;
        let end = if duration.is_finite() && duration > 0.0 {
            raw_end.min(duration)
        } else {
            raw_end
        };
        if end <= start {
            return None;
        }
        Some((start, end))
    }

    /// Current manual subtitle codepage selection (`Auto` or explicit label).
    pub fn subtitle_codepage(&self) -> &str {
        &self.config.subtitles.codepage
    }

    /// Override external subtitle encoding and reload the subtitle live.
    pub fn set_subtitle_codepage(&mut self, codepage: impl Into<String>) -> Vec<ControllerEvent> {
        let normalized = normalize_codepage(&codepage.into());
        self.config.subtitles.codepage = normalized.clone();
        let _ = self.send_command(PlaybackCommand::SetSubtitleCodepage(normalized.clone()));
        self.reload_selected_subtitle_document();
        self.persist_config_best_effort();
        vec![
            ControllerEvent::StateChanged,
            ControllerEvent::Osd(OsdMessage::SubtitleEncoding(normalized)),
        ]
    }

    /// Toggle Sentence Repeat (`Alt+R`), looping the active subtitle cue's
    /// `[start, end]` interval through the A-B loop mechanism.
    pub fn toggle_sentence_repeat(&mut self) -> Vec<ControllerEvent> {
        if self.state.snapshot.sentence_repeat {
            self.state.snapshot.sentence_repeat = false;
            self.state.snapshot.ab_loop_a = None;
            self.state.snapshot.ab_loop_b = None;
            let _ = self.send_command(PlaybackCommand::SetAbLoop { a: None, b: None });
            return vec![
                ControllerEvent::StateChanged,
                ControllerEvent::Osd(OsdMessage::SentenceRepeatOff),
            ];
        }
        let cue_range = self
            .active_subtitle_cue_range()
            .map(|(start, end, _)| (start, end))
            .or_else(|| self.live_subtitle_cue_range());
        let Some((start, end)) = cue_range else {
            return vec![
                ControllerEvent::StateChanged,
                ControllerEvent::Osd(OsdMessage::NoActiveSubtitleCue),
            ];
        };
        let mut events = self.set_ab_loop(Some(start), Some(end));
        self.state.snapshot.sentence_repeat = true;
        for event in &mut events {
            if matches!(event, ControllerEvent::Osd(_)) {
                *event = ControllerEvent::Osd(OsdMessage::SentenceRepeatRange {
                    start: format_duration(start),
                    end: format_duration(end),
                });
            }
        }
        events
    }

    fn segment_auto_label(&self, start: f64, end: f64, cue_text: Option<&str>) -> String {
        if let Some(text) = cue_text {
            let first_line = text
                .lines()
                .map(str::trim)
                .find(|line| !line.is_empty())
                .unwrap_or("");
            if !first_line.is_empty() {
                let mut label: String = first_line.chars().take(48).collect();
                if first_line.chars().count() > 48 {
                    label.push('…');
                }
                return label;
            }
        }
        if let Some(index) = self.state.snapshot.active_chapter_index()
            && let Some(chapter) = self.state.snapshot.chapters.get(index)
            && !chapter.title.trim().is_empty()
            && start >= chapter.start_secs
        {
            return format!(
                "{} · {} – {}",
                chapter.title.trim(),
                format_duration(start),
                format_duration(end)
            );
        }
        format!(
            "Segment {} – {}",
            format_duration(start),
            format_duration(end)
        )
    }

    /// Save a named segment bookmark from the active A-B loop, falling back to
    /// the current subtitle cue interval.
    pub fn add_segment_bookmark(&mut self, label: Option<String>) -> Vec<ControllerEvent> {
        let Some(source) = self.state.snapshot.source.clone() else {
            return vec![ControllerEvent::Osd(OsdMessage::NoMediaLoaded)];
        };
        let duration = self.state.snapshot.duration;
        let clamp_time = |value: f64| {
            let mut value = if value.is_finite() {
                value.max(0.0)
            } else {
                0.0
            };
            if duration > 0.0 {
                value = value.min(duration);
            }
            value
        };
        let (mut start, mut end, cue_text) = if let (Some(a), Some(b)) =
            (self.state.snapshot.ab_loop_a, self.state.snapshot.ab_loop_b)
        {
            let a = clamp_time(a);
            let b = clamp_time(b);
            if b >= a { (a, b, None) } else { (b, a, None) }
        } else if let Some((start, end, text)) = self.active_subtitle_cue_range() {
            (clamp_time(start), clamp_time(end), Some(text))
        } else {
            return vec![ControllerEvent::Osd(OsdMessage::NoAbLoopOrSubtitleCue)];
        };
        if end < start {
            std::mem::swap(&mut start, &mut end);
        }
        let label = label
            .map(|label| label.trim().to_string())
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| self.segment_auto_label(start, end, cue_text.as_deref()));
        let note = cue_text.unwrap_or_default();
        let uri = source.storage_uri();
        match self
            .db
            .add_segment_bookmark(&uri, start, Some(end), &label, &note)
        {
            Ok(bookmark) => {
                self.refresh_bookmarks();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd(OsdMessage::SegmentBookmarkAdded {
                        label: bookmark.label,
                        start: format_duration(bookmark.position_secs),
                        end: format_duration(bookmark.end_secs.unwrap_or(bookmark.position_secs)),
                    }),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::SegmentBookmarkAddFailed(
                err.to_string(),
            ))],
        }
    }

    /// Load a saved segment bookmark as the active A-B loop.
    pub fn load_segment_bookmark_as_ab_loop(&mut self, id: i64) -> Vec<ControllerEvent> {
        let Some(bookmark) = self
            .state
            .snapshot
            .bookmarks
            .iter()
            .find(|bookmark| bookmark.id == id)
            .cloned()
        else {
            return vec![ControllerEvent::Osd(OsdMessage::BookmarkNotFound)];
        };
        let Some(end_secs) = bookmark.end_secs else {
            return vec![ControllerEvent::Osd(OsdMessage::BookmarkNotSegment)];
        };
        if self.state.snapshot.source.is_none() {
            return vec![ControllerEvent::Osd(OsdMessage::NoMediaLoaded)];
        }
        self.set_ab_loop(Some(bookmark.position_secs), Some(end_secs))
    }

    /// True when a writable user-selected external subtitle (`.srt`, `.vtt`,
    /// `.ass` or `.ssa`) is active and a non-zero delay can be written back
    /// into the file. Extracted-cache files are never writable.
    pub fn can_save_subtitle_delay(&self) -> bool {
        self.state.snapshot.subtitle_delay.abs() > 1e-9
            && self.selected_external_subtitle_path().is_some_and(|path| {
                SubtitleFormat::from_path(path).is_some()
                    && !is_extracted_subtitle_cache_path_lexical(path)
            })
    }

    /// Atomically apply the current subtitle delay to the selected external
    /// subtitle file, reload it and reset `sub-delay` to `0.0`.
    pub fn save_subtitle_delay_to_file(&mut self) -> Vec<ControllerEvent> {
        let delay = self.state.snapshot.subtitle_delay;
        if delay.abs() <= 1e-9 {
            return vec![ControllerEvent::Osd(OsdMessage::SubtitleDelayZero)];
        }
        let Some(path) = self
            .selected_external_subtitle_path()
            .map(Path::to_path_buf)
        else {
            return vec![ControllerEvent::Osd(OsdMessage::NoExternalSubtitleSelected)];
        };
        let Some(format) = SubtitleFormat::from_path(&path) else {
            return vec![ControllerEvent::Osd(
                OsdMessage::UnsupportedSubtitleDelayFormat,
            )];
        };
        if is_extracted_subtitle_cache_path(&path) {
            return vec![ControllerEvent::Osd(OsdMessage::SubtitleCacheWriteRefused)];
        }
        let codepage = self.config.subtitles.codepage.clone();
        match shift_subtitle_file(&path, delay, Some(&codepage)) {
            Ok(0) => vec![ControllerEvent::Osd(OsdMessage::NoSubtitleCuesFound)],
            Ok(shifted) => {
                self.state.snapshot.subtitle_delay = 0.0;
                let _ = self.send_command(PlaybackCommand::SetSubtitleDelay(0.0));
                let _ = self.send_command(PlaybackCommand::SetSubtitleCodepage(codepage));
                self.reload_selected_subtitle_document();
                vec![
                    ControllerEvent::StateChanged,
                    ControllerEvent::Osd(OsdMessage::SubtitleDelaySavedToFile {
                        delay,
                        format,
                        cues: shifted,
                    }),
                ]
            }
            Err(err) => vec![ControllerEvent::Osd(OsdMessage::SubtitleDelaySaveFailed(
                err.to_string(),
            ))],
        }
    }

    /// Backwards-compatible alias for [`Self::save_subtitle_delay_to_file`].
    pub fn save_subtitle_delay_to_srt(&mut self) -> Vec<ControllerEvent> {
        self.save_subtitle_delay_to_file()
    }
}

fn normalize_path_lexically(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}

fn path_is_within_dir_lexically(path: &Path, root: &Path) -> bool {
    let path = normalize_path_lexically(path);
    let root = normalize_path_lexically(root);
    path != root && path.starts_with(&root)
}

fn normalize_path_for_compare(path: &Path) -> PathBuf {
    std::fs::canonicalize(path).unwrap_or_else(|_| normalize_path_lexically(path))
}

fn path_is_within_dir(path: &Path, root: &Path) -> bool {
    let path = normalize_path_for_compare(path);
    let root = normalize_path_for_compare(root);
    path != root && path.starts_with(&root)
}

fn extracted_subtitle_cache_root() -> PathBuf {
    crate::config::data_dir()
        .join("subtitles")
        .join("extracted")
}

fn is_extracted_subtitle_cache_path_lexical(path: &Path) -> bool {
    path_is_within_dir_lexically(path, &extracted_subtitle_cache_root())
}

fn is_extracted_subtitle_cache_path(path: &Path) -> bool {
    let cache_root = extracted_subtitle_cache_root();
    is_extracted_subtitle_cache_path_lexical(path) || path_is_within_dir(path, &cache_root)
}
