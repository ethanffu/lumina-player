use crate::backend::{
    AudioChannelMix, AudioDeviceInfo, AudioEqualizer, AudioNormalization, ChapterInfo,
    DeinterlaceMode, GaplessAudioMode, HwDecCapabilities, HwDecMode, MediaMetadata, MediaSource,
    MediaStats, PlaybackCapabilities, PlaybackStatus, ReplayGainMode, ToneMappingMode, TrackInfo,
    VideoAdjustments, VideoTransform,
};
use crate::chapters::ActiveSkipPrompt;
use crate::library::MediaKind;
use crate::playlist::RepeatMode;
use crate::storage::Bookmark;

use serde::{Deserialize, Serialize};

use super::{RESUME_END_MARGIN_SECS, RESUME_MIN_SECS};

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
    // --- Profiles & Workflow ---
    Suspend,
    LockScreen,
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

// --- Audiophile Engine ---

/// Compute the crossfade gain multiplier (`0.0..=1.0`) for the current
/// audio-only track position. Fades in over the first `crossfade_secs` and
/// out over the final `crossfade_secs` before track end. The effective ramp
/// is capped at half the track duration so short tracks remain audible.
pub fn crossfade_gain(position_secs: f64, duration_secs: f64, crossfade_secs: f32) -> f32 {
    if !crossfade_secs.is_finite() || crossfade_secs <= 0.0 {
        return 1.0;
    }
    if !position_secs.is_finite() || !duration_secs.is_finite() || duration_secs <= 0.0 {
        return 1.0;
    }
    let ramp = f64::from(crossfade_secs).min(duration_secs * 0.5);
    if ramp <= 0.0 {
        return 1.0;
    }
    let position = position_secs.clamp(0.0, duration_secs);
    let fade_in = if position < ramp {
        (position / ramp).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let remaining = duration_secs - position;
    let fade_out = if remaining < ramp {
        (remaining / ramp).clamp(0.0, 1.0)
    } else {
        1.0
    };
    fade_in.min(fade_out) as f32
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
    /// Optional track range start within the underlying media file (CUE sheets).
    pub track_range_start: Option<f64>,
    /// Optional track range end within the underlying media file. `None` means
    /// the track runs to the end of the file.
    pub track_range_end: Option<f64>,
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
    /// Debanding enabled (`deband` in libmpv).
    pub deband: bool,
    /// Motion interpolation enabled (`video-sync=display-resample`).
    pub interpolation: bool,
    /// Ordered stack of active `.glsl` / `.hook` shader paths.
    pub active_shaders: Vec<String>,
    /// Subtitle visibility (`sub-visibility` in libmpv).
    pub subtitle_visible: bool,
    /// Pending smart chapter skip prompt, if any.
    pub active_skip_prompt: Option<ActiveSkipPrompt>,
    pub audio_delay: f64,
    pub audio_eq: AudioEqualizer,
    pub audio_devices: Vec<AudioDeviceInfo>,
    pub active_audio_device: String,
    pub audio_normalization: AudioNormalization,
    // --- Audiophile Engine ---
    pub replaygain_mode: ReplayGainMode,
    pub replaygain_preamp_db: f32,
    pub gapless_audio_mode: GaplessAudioMode,
    pub audio_channel_mix: AudioChannelMix,
    pub crossfade_secs: f32,
    pub sleep_timer: SleepTimerSnapshot,
    pub hwdec_requested: HwDecMode,
    /// Hardware decode mode actually in use, as reported by the backend
    /// (`vaapi`, `nvdec`, `vulkan`, `no`, `auto-safe`, ...).
    pub hwdec_current: String,
    /// Runtime hardware-decoding capabilities reported by the current backend.
    /// Default (empty) means unspecified, where UIs fall back to all modes.
    pub hwdec_capabilities: HwDecCapabilities,
    /// Runtime playback capabilities reported by the current backend.
    /// Defaults to the full desktop capability set.
    pub capabilities: PlaybackCapabilities,
    pub stats: MediaStats,
    pub repeat_mode: RepeatMode,
    pub has_video: bool,
    pub metadata: Option<MediaMetadata>,
    pub last_error: Option<String>,
    /// Whether the current media source is marked as a favorite.
    pub is_favorite: bool,
    // --- Subtitle Study Tools ---
    /// Sentence Repeat (`Alt+R`) is looping the active subtitle cue.
    pub sentence_repeat: bool,
    /// Latest live subtitle text reported by the backend (`sub-text`).
    pub live_subtitle_text: Option<String>,
    /// Latest live subtitle cue start in media seconds (`sub-start`).
    pub live_subtitle_start_secs: Option<f64>,
    /// Latest live subtitle cue end in media seconds (`sub-end`).
    pub live_subtitle_end_secs: Option<f64>,
    // --- Video Crop, Export & Danmaku ---
    /// Active video crop mode (`@lumina_crop` filter).
    pub video_crop: crate::backend::VideoCropMode,
    // --- Profiles & Workflow ---
    /// Name of the active playback profile, if any.
    pub active_profile: Option<String>,
}

impl Default for PlayerSnapshot {
    fn default() -> Self {
        Self {
            status: PlaybackStatus::Idle,
            source: None,
            title: String::new(),
            position: 0.0,
            duration: 0.0,
            track_range_start: None,
            track_range_end: None,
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
            deband: false,
            interpolation: false,
            active_shaders: Vec::new(),
            subtitle_visible: true,
            active_skip_prompt: None,
            audio_delay: 0.0,
            audio_eq: AudioEqualizer::default(),
            audio_devices: Vec::new(),
            active_audio_device: "auto".to_string(),
            audio_normalization: AudioNormalization::default(),
            // --- Audiophile Engine ---
            replaygain_mode: ReplayGainMode::default(),
            replaygain_preamp_db: 0.0,
            gapless_audio_mode: GaplessAudioMode::default(),
            audio_channel_mix: AudioChannelMix::default(),
            crossfade_secs: 0.0,
            sleep_timer: SleepTimerSnapshot::default(),
            hwdec_requested: HwDecMode::AutoSafe,
            hwdec_current: String::new(),
            hwdec_capabilities: HwDecCapabilities::default(),
            capabilities: PlaybackCapabilities::default(),
            stats: MediaStats::default(),
            repeat_mode: RepeatMode::Off,
            has_video: false,
            metadata: None,
            last_error: None,
            is_favorite: false,
            // --- Subtitle Study Tools ---
            sentence_repeat: false,
            live_subtitle_text: None,
            live_subtitle_start_secs: None,
            live_subtitle_end_secs: None,
            // --- Video Crop, Export & Danmaku ---
            video_crop: crate::backend::VideoCropMode::Off,
            // --- Profiles & Workflow ---
            active_profile: None,
        }
    }
}

impl PlayerSnapshot {
    /// True when the current entry is a ranged CUE track rather than a full
    /// file.
    pub fn has_track_range(&self) -> bool {
        self.track_range_start.is_some() || self.track_range_end.is_some()
    }

    /// Track-relative playback position for display.
    ///
    /// Returns [`Self::position`] unchanged for ordinary files. For ranged
    /// tracks the position is offset by the range start and clamped to the
    /// active range (or to the file duration when the range is open-ended).
    pub fn display_position(&self) -> f64 {
        let Some(start) = self.track_range_start else {
            return self.position;
        };
        let relative = (self.position - start).max(0.0);
        if let Some(end) = self.track_range_end {
            relative.min((end - start).max(0.0))
        } else if self.duration.is_finite() && self.duration > 0.0 {
            relative.min((self.duration - start).max(0.0))
        } else {
            relative
        }
    }

    /// Track-relative duration for display.
    ///
    /// Returns [`Self::duration`] unchanged for ordinary files. For ranged
    /// tracks the duration is measured from the range start to the range end
    /// (falling back to the backing file duration for open-ended tracks).
    pub fn display_duration(&self) -> f64 {
        let Some(start) = self.track_range_start else {
            return self.duration;
        };
        let end = self.track_range_end.unwrap_or(self.duration);
        (end - start).max(0.0)
    }

    /// Map a track-relative seek position to an absolute position within the
    /// underlying media file, clamped to the active range and file duration.
    pub fn display_to_absolute_position(&self, rel_secs: f64) -> f64 {
        let Some(start) = self.track_range_start else {
            if !rel_secs.is_finite() {
                return 0.0;
            }
            let mut target = rel_secs.max(0.0);
            if self.duration.is_finite() && self.duration > 0.0 {
                target = target.min(self.duration);
            }
            return target;
        };
        let lower = start.max(0.0);
        if !rel_secs.is_finite() {
            return lower;
        }
        let mut target = (start + rel_secs.max(0.0)).max(lower);
        if let Some(end) = self.track_range_end.filter(|end| end.is_finite()) {
            target = target.min(end);
        }
        if self.duration.is_finite() && self.duration > 0.0 {
            target = target.min(self.duration);
        }
        target.max(lower)
    }

    /// Progress fraction in `0.0..=1.0`, relative to any active CUE track range.
    pub fn progress(&self) -> f32 {
        let duration = self.display_duration();
        if duration.is_finite() && duration > 0.0 {
            (self.display_position() / duration).clamp(0.0, 1.0) as f32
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

    /// Hardware decode modes offered by the active backend in menu order.
    /// Falls back to all modes when capabilities were not reported.
    pub fn available_hwdec_modes(&self) -> Vec<HwDecMode> {
        self.hwdec_capabilities.effective_modes()
    }

    /// Effective requested mode, clamped to the active backend capabilities.
    pub fn effective_hwdec_mode(&self) -> HwDecMode {
        self.hwdec_capabilities.resolve(self.hwdec_requested)
    }

    /// Compact hardware badge text for the title bar (`VA-API`, `NVDEC`, `SW`, ...).
    pub fn hwdec_badge(&self) -> String {
        let current = self.hwdec_current.to_ascii_lowercase();
        if current.is_empty() {
            return self.effective_hwdec_mode().badge_label().to_string();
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
/// Source category for one global search result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GlobalSearchKind {
    #[default]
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
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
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
