//! Structured OSD messages emitted by the pure-Rust core.
//!
//! The core never formats user-facing text for the active UI locale. It emits
//! a locale-neutral [`OsdMessage`] and exposes [`OsdMessage::to_english_string`]
//! (also via [`Display`]) so core logs and tests stay readable. The UI layer
//! translates the same value with `lumina_ui::i18n::format_osd`.

use std::fmt;

use crate::backend::{
    AspectRatio, AudioChannelMix, AudioEqPreset, AudioNormalization, DeinterlaceMode,
    GaplessAudioMode, HwDecMode, ReplayGainMode, ToneMappingMode, TrackLabel, VideoCropMode,
    VideoRotation,
};
use crate::export::ContactSheetGrid;
use crate::playlist::{QueueSortBy, RepeatMode};
use crate::stream::StreamQuality;
use crate::subtitles::SubtitleFormat;
use crate::visualizer::VisualizerMode;

use super::format_speed;

/// Locale-neutral OSD feedback emitted by [`super::PlaybackController`] and
/// [`super::PlayerState`].
#[derive(Debug, Clone, PartialEq)]
pub enum OsdMessage {
    // Generic / transport
    /// Backend error text.
    Error(String),
    /// Playback resumed from a saved position, e.g. `Resumed at 0:42`.
    ResumedAt(String),
    /// Absolute seek target (`Seek 0:42`).
    Seek(String),
    /// Relative seek by `delta_secs` landing on `target`.
    SeekRelative {
        delta_secs: i64,
        target: String,
    },
    /// Volume percentage.
    Volume(f64),
    Muted,
    Unmuted,
    /// Playback speed multiplier.
    Speed(f64),
    PlaybackMode(RepeatMode),
    HardwareDecoding(HwDecMode),
    Visualizer(VisualizerMode),
    StreamQuality(StreamQuality),

    // Tracks & subtitles
    AudioTrack(Option<TrackLabel>),
    SubtitleTrack(Option<TrackLabel>),
    SecondarySubtitleTrack(Option<TrackLabel>),
    SubtitleLoaded(String),
    SubtitleDelay(f64),
    /// Subtitle scale percentage (`100.0` = 100%).
    SubtitleScale(f64),
    /// Subtitle vertical position percentage.
    SubtitlePosition(i32),
    SubtitlesVisible(bool),
    /// Previous/next subtitle cue seek.
    SubtitleCue {
        previous: bool,
    },
    PreferredLanguagesUpdated,
    SubtitleEncoding(String),
    SentenceRepeatOff,
    NoActiveSubtitleCue,
    SentenceRepeatRange {
        start: String,
        end: String,
    },
    SubtitleDelayZero,
    NoExternalSrtSelected,
    SaveDelaySrtOnly,
    SubtitleDelaySavedToSrt(f64),
    SubtitleDelaySaveFailed(String),
    /// Future multiline subtitle write-back (`.srt`, `.vtt`, `.ass`, `.ssa`)
    /// reporting the actual format and number of shifted cue timestamps.
    SubtitleDelaySavedToFile {
        delay: f64,
        format: SubtitleFormat,
        cues: usize,
    },
    /// Multiline subtitle write-back found no shiftable cue timestamps.
    NoSubtitleCuesFound,
    /// The selected external subtitle format does not support delay write-back.
    UnsupportedSubtitleDelayFormat,
    /// Generic no-external-subtitle selection message used by multiline
    /// write-back (the SRT-only branch keeps `NoExternalSrtSelected`).
    NoExternalSubtitleSelected,
    /// Extracted subtitle cache files are never writable.
    SubtitleCacheWriteRefused,
    OpenMediaBeforeSubtitles,

    // Chapters & skip
    NoChapters,
    ChapterNotFound,
    Chapter {
        number: usize,
        /// Trimmed container chapter title; empty when the chapter is untitled
        /// and the UI should use its localized fallback label.
        label: String,
        time: String,
    },
    FirstChapter,
    LastChapter,
    NoSkippableChapter,
    ChapterSkipSettingsUpdated,

    // Video processing & transforms
    Deband(bool),
    Interpolation(bool),
    ShadersActive(usize),
    UnsupportedShaderFile,
    ShaderAlreadyActive(String),
    ShaderAdded {
        path: String,
        active: usize,
    },
    ShaderNotActive(String),
    ShaderRemoved {
        path: String,
        active: usize,
    },
    ShaderMovedUp,
    ShaderMovedDown,
    ShaderOrderUpdated,
    ShadersCleared,
    ShaderPresetNameEmpty,
    NoActiveShadersToSave,
    ShaderPresetSaved(String),
    ShaderPresetNotFound(String),
    ShaderPresetApplied {
        name: String,
        count: usize,
    },
    ShaderPresetDeleted(String),
    VideoTransformUpdated,
    VideoRotation(VideoRotation),
    FlipHorizontal(bool),
    FlipVertical(bool),
    AspectRatio(AspectRatio),
    VideoTransformReset,
    /// Zoom percentage (`100.0` = 100%).
    Zoom(f64),
    /// Pan offsets in percent.
    Pan {
        x: f64,
        y: f64,
    },
    PanCentered,
    Deinterlace(DeinterlaceMode),
    ToneMapping(ToneMappingMode),
    ColorAdjustmentsUpdated,
    Brightness(f64),
    Contrast(f64),
    Saturation(f64),
    Gamma(f64),
    Hue(f64),
    ColorAdjustmentsReset,
    VideoCrop(VideoCropMode),
    SeekThumbnails(bool),

    // Audio
    AudioDelay(f64),
    EqualizerOff,
    Equalizer(AudioEqPreset),
    AudioDevice(String),
    LoudnessNormalization(AudioNormalization),
    ReplayGain {
        mode: ReplayGainMode,
        preamp_db: f32,
    },
    GaplessAudio(GaplessAudioMode),
    ChannelMix(AudioChannelMix),
    AudioCrossfade(f32),
    EqPresetSaved(String),
    EqPresetNotFound(String),
    EqPresetDeleted(String),

    // Screenshots & frame stepping
    ScreenshotSaved(String),
    ScreenshotFailed(String),
    FrameStepForward,
    FrameStepBackward,

    // A-B loop & bookmarks
    AbLoopCleared,
    AbLoopA(String),
    AbLoopB(String),
    AbLoopRange {
        start: String,
        end: String,
    },
    BookmarkNotFound,
    BookmarkAdded {
        label: String,
        time: String,
    },
    BookmarkJumped {
        label: String,
        time: String,
    },
    BookmarkLabelEmpty,
    BookmarkRenamed,
    BookmarkUpdated,
    BookmarkNoteUpdated,
    BookmarkDeleted,
    BookmarkAddFailed(String),
    BookmarkRenameFailed(String),
    BookmarkUpdateFailed(String),
    BookmarkNoteUpdateFailed(String),
    BookmarkDeleteFailed(String),
    BookmarkNotSegment,
    NoAbLoopOrSubtitleCue,
    SegmentBookmarkAdded {
        label: String,
        start: String,
        end: String,
    },
    SegmentBookmarkAddFailed(String),

    // Sleep timer
    SleepTimerOff,
    SleepTimerEndOfFile,
    SleepTimerSet(String),
    SleepTimerCancelled,
    SleepTimerPausedAtEof,
    SleepTimerQuittingAtEof,
    SleepTimerSuspendAtEof,
    SleepTimerLockAtEof,
    SleepTimerFinishedPaused,
    SleepTimerFinishedQuitting,
    SleepTimerFinishedSuspending,
    SleepTimerFinishedLocking,

    // Queue, favorites, library & playlists
    QueueSorted(QueueSortBy),
    QueueReversed,
    NoQueueDuplicates,
    QueueDuplicatesRemoved(usize),
    FavoriteAdded,
    FavoriteRemoved,
    FavoriteUpdateFailed(String),
    LibraryFolderAdded,
    LibraryFolderRemoved,
    LibraryFolderAddFailed(String),
    LibraryFolderRemoveFailed(String),
    LibraryScanComplete(usize),
    LibraryScanFailed(String),
    NotAFolder(String),
    InvalidPlaylistName,
    PlaylistAlreadyExists(String),
    PlaylistCreateFailed(String),
    PlaylistCreated(String),
    PlaylistSaveFailed(String),
    PlaylistSaved(String),
    NothingPlaying,
    PlaylistItemAdded,
    PlaylistUpdateFailed(String),
    PlaylistEmpty,
    SmartPlaylistEmpty,
    SmartPlaylistNameEmpty,
    SmartPlaylistAlreadyExists(String),
    SmartPlaylistInvalidLimit,
    SmartPlaylistInvalidDurationRange,
    SmartPlaylistInvalidAddedWithin,
    SmartPlaylistCreated(String),
    SmartPlaylistUpdated(String),
    SmartPlaylistCreateFailed(String),
    SmartPlaylistUpdateFailed(String),
    SmartPlaylistDeleted,
    SmartPlaylistNotFound,
    SmartPlaylistDeleteFailed(String),
    PlaylistItemNotFound,
    PlaylistLoaded,
    PlaylistRenamed(String),
    PlaylistNameUnavailable,
    PlaylistRenameFailed(String),
    PlaylistDeleted,
    PlaylistNotFound,
    PlaylistDeleteFailed(String),
    PlaylistItemRemoved,
    UrlEmpty,
    InvalidUrl(String),
    PlaylistReadFailed {
        path: String,
        error: String,
    },
    PlaylistNoEntries(String),
    PlaylistImported(usize),

    // Profiles, settings & stats
    SettingsSaved,
    NetworkSettingsSaved,
    AppearanceSettingsSaved,
    ExportSettingsSaved,
    WatchStatsReset,
    WatchStatsResetFailed(String),
    Danmaku(bool),
    ContactSheetGrid(ContactSheetGrid),
    ProfileApplied(String),
    ProfileCleared,
    ProfileNotFound(String),
    ProfileNameEmpty,
    ProfileSaved(String),
    ProfileSaveFailed(String),
    ProfileAuto(String),
    NoPlaybackProfiles,

    // Media errors
    FileNotFound(String),
    NotAMediaFile(String),
    UnsupportedMediaFile(String),
    NoPlayableMedia,
    NoMediaLoaded,
    NoVideoLoaded,

    /// Unstructured fallback for third-party or future callers.
    Custom(String),
}

fn on_off(enabled: bool) -> &'static str {
    if enabled { "on" } else { "off" }
}

fn bookmark_display(label: &str, time: &str) -> String {
    let label = label.trim();
    if label.is_empty() {
        format!("Bookmark at {time}")
    } else {
        format!("{label} ({time})")
    }
}

/// Canonical English track label used only by [`OsdMessage::to_english_string`]
/// for core logs and tests; the UI localizes [`TrackLabel`] itself.
fn english_track_label(label: Option<&TrackLabel>) -> String {
    let Some(label) = label else {
        return "Off".to_string();
    };
    let mut text = if label.parts.is_empty() {
        format!("Track {}", label.id)
    } else {
        label.parts.join(" · ")
    };
    if label.external {
        text.push_str(" (external)");
    }
    text
}

fn queue_sort_label(sort_by: QueueSortBy) -> &'static str {
    match sort_by {
        QueueSortBy::TitleAsc => "A–Z",
        QueueSortBy::TitleDesc => "Z–A",
        QueueSortBy::DurationAsc => "duration ascending",
        QueueSortBy::DurationDesc => "duration descending",
    }
}

impl OsdMessage {
    /// Render the canonical English representation used by pure-Rust tests and logs.
    pub fn to_english_string(&self) -> String {
        match self {
            Self::Error(message) => format!("Error: {message}"),
            Self::ResumedAt(time) => format!("Resumed at {time}"),
            Self::Seek(time) => format!("Seek {time}"),
            Self::SeekRelative { delta_secs, target } => {
                let sign = if *delta_secs >= 0 { "+" } else { "" };
                format!("Seek {sign}{delta_secs}s ({target})")
            }
            Self::Volume(volume) => format!("Volume {volume:.0}%"),
            Self::Muted => "Muted".to_string(),
            Self::Unmuted => "Unmuted".to_string(),
            Self::Speed(speed) => format!("Speed {}", format_speed(*speed)),
            Self::PlaybackMode(mode) => format!("Playback mode: {}", mode.label()),
            Self::HardwareDecoding(mode) => format!("Hardware decoding: {mode}"),
            Self::Visualizer(mode) => format!("Visualizer: {}", mode.as_str()),
            Self::StreamQuality(quality) => format!("Stream quality: {}", quality.as_str()),

            Self::AudioTrack(label) => {
                format!("Audio: {}", english_track_label(label.as_ref()))
            }
            Self::SubtitleTrack(label) => {
                format!("Subtitles: {}", english_track_label(label.as_ref()))
            }
            Self::SecondarySubtitleTrack(label) => {
                format!(
                    "Secondary subtitles: {}",
                    english_track_label(label.as_ref())
                )
            }
            Self::SubtitleLoaded(name) => format!("Subtitle loaded: {name}"),
            Self::SubtitleDelay(delay) => format!("Subtitle delay {delay:+.1}s"),
            Self::SubtitleScale(scale) => format!("Subtitle scale {scale:.0}%"),
            Self::SubtitlePosition(pos) => format!("Subtitle position {pos}%"),
            Self::SubtitlesVisible(visible) => {
                format!("Subtitles {}", if *visible { "shown" } else { "hidden" })
            }
            Self::SubtitleCue { previous } => if *previous {
                "Previous subtitle"
            } else {
                "Next subtitle"
            }
            .to_string(),
            Self::PreferredLanguagesUpdated => "Preferred languages updated".to_string(),
            Self::SubtitleEncoding(encoding) => format!("Subtitle encoding: {encoding}"),
            Self::SentenceRepeatOff => "Sentence repeat off".to_string(),
            Self::NoActiveSubtitleCue => "No active subtitle cue".to_string(),
            Self::SentenceRepeatRange { start, end } => {
                format!("Sentence repeat: {start} – {end}")
            }
            Self::SubtitleDelayZero => "Subtitle delay is zero".to_string(),
            Self::NoExternalSrtSelected => "No external .srt subtitle selected".to_string(),
            Self::SaveDelaySrtOnly => "Save delay is only available for .srt subtitles".to_string(),
            Self::SubtitleDelaySavedToSrt(delay) => {
                format!("Subtitle delay {delay:+.1}s saved to .srt")
            }
            Self::SubtitleDelaySaveFailed(error) => {
                format!("Failed to save subtitle delay: {error}")
            }
            Self::SubtitleDelaySavedToFile {
                delay,
                format,
                cues,
            } => {
                let noun = if *cues == 1 { "cue" } else { "cues" };
                format!(
                    "Subtitle delay {delay:+.1}s saved to .{} ({cues} {noun})",
                    format.as_str()
                )
            }
            Self::NoSubtitleCuesFound => {
                "No subtitle cues found; subtitle delay unchanged".to_string()
            }
            Self::UnsupportedSubtitleDelayFormat => {
                "Save delay is only available for .srt, .vtt, .ass, and .ssa subtitles".to_string()
            }
            Self::NoExternalSubtitleSelected => "No external subtitle selected".to_string(),
            Self::SubtitleCacheWriteRefused => {
                "Refusing to write subtitle delay to extracted subtitle cache".to_string()
            }
            Self::OpenMediaBeforeSubtitles => {
                "Open a media file before loading subtitles".to_string()
            }

            Self::NoChapters => "No chapters".to_string(),
            Self::ChapterNotFound => "Chapter not found".to_string(),
            Self::Chapter {
                number,
                label,
                time,
            } if label.trim().is_empty() => format!("Chapter {number} ({time})"),
            Self::Chapter {
                number,
                label,
                time,
            } => format!("Chapter {number}: {label} ({time})"),
            Self::FirstChapter => "First chapter".to_string(),
            Self::LastChapter => "Last chapter".to_string(),
            Self::NoSkippableChapter => "No skippable chapter".to_string(),
            Self::ChapterSkipSettingsUpdated => "Chapter skip settings updated".to_string(),

            Self::Deband(enabled) => format!("Debanding {}", on_off(*enabled)),
            Self::Interpolation(enabled) => format!("Motion interpolation {}", on_off(*enabled)),
            Self::ShadersActive(count) => format!("Shaders active: {count}"),
            Self::UnsupportedShaderFile => {
                "Unsupported shader file (expected .glsl or .hook)".to_string()
            }
            Self::ShaderAlreadyActive(path) => format!("Shader already active: {path}"),
            Self::ShaderAdded { path, active } => {
                format!("Added shader: {path} ({active} active)")
            }
            Self::ShaderNotActive(path) => format!("Shader not active: {path}"),
            Self::ShaderRemoved { path, active } => {
                format!("Removed shader: {path} ({active} active)")
            }
            Self::ShaderMovedUp => "Shader moved up".to_string(),
            Self::ShaderMovedDown => "Shader moved down".to_string(),
            Self::ShaderOrderUpdated => "Shader order updated".to_string(),
            Self::ShadersCleared => "Cleared active shaders".to_string(),
            Self::ShaderPresetNameEmpty => "Shader preset name cannot be empty".to_string(),
            Self::NoActiveShadersToSave => "No active shaders to save as a preset".to_string(),
            Self::ShaderPresetSaved(name) => format!("Shader preset saved: {name}"),
            Self::ShaderPresetNotFound(name) => format!("Shader preset not found: {name}"),
            Self::ShaderPresetApplied { name, count } => {
                format!("Applied shader preset: {name} ({count} shaders)")
            }
            Self::ShaderPresetDeleted(name) => format!("Shader preset deleted: {name}"),
            Self::VideoTransformUpdated => "Video transform updated".to_string(),
            Self::VideoRotation(rotation) => format!("Rotation {}", rotation.label()),
            Self::FlipHorizontal(enabled) => format!("Flip horizontal {}", on_off(*enabled)),
            Self::FlipVertical(enabled) => format!("Flip vertical {}", on_off(*enabled)),
            Self::AspectRatio(aspect) => format!("Aspect ratio {}", aspect.label()),
            Self::VideoTransformReset => "Video transform reset".to_string(),
            Self::Zoom(percent) => format!("Zoom {percent:.0}%"),
            Self::Pan { x, y } => format!("Pan {x:+.0}%, {y:+.0}%"),
            Self::PanCentered => "Pan centered".to_string(),
            Self::Deinterlace(mode) => format!("Deinterlace: {}", mode.label()),
            Self::ToneMapping(mode) => format!("HDR tone mapping: {}", mode.label()),
            Self::ColorAdjustmentsUpdated => "Color adjustments updated".to_string(),
            Self::Brightness(value) => format!("Brightness {value:+.0}"),
            Self::Contrast(value) => format!("Contrast {value:+.0}"),
            Self::Saturation(value) => format!("Saturation {value:+.0}"),
            Self::Gamma(value) => format!("Gamma {value:+.0}"),
            Self::Hue(value) => format!("Hue {value:+.0}"),
            Self::ColorAdjustmentsReset => "Color adjustments reset".to_string(),
            Self::VideoCrop(mode) => format!("Video crop: {}", mode.label()),
            Self::SeekThumbnails(enabled) => {
                format!("Seek-bar thumbnails {}", on_off(*enabled))
            }

            Self::AudioDelay(delay) => format!("Audio delay {delay:+.2}s"),
            Self::EqualizerOff => "Equalizer off".to_string(),
            Self::Equalizer(preset) => format!("Equalizer: {}", preset.label()),
            Self::AudioDevice(label) => format!("Audio device: {label}"),
            Self::LoudnessNormalization(mode) => {
                format!("Loudness normalization: {}", mode.label())
            }
            Self::ReplayGain { mode, preamp_db } => {
                format!("ReplayGain: {} ({preamp_db:+.1} dB)", mode.label())
            }
            Self::GaplessAudio(mode) => format!("Gapless audio: {}", mode.label()),
            Self::ChannelMix(mix) => format!("Channel mix: {}", mix.label()),
            Self::AudioCrossfade(secs) => format!("Audio crossfade: {secs:.1}s"),
            Self::EqPresetSaved(name) => format!("Saved EQ preset: {name}"),
            Self::EqPresetNotFound(name) => format!("EQ preset not found: {name}"),
            Self::EqPresetDeleted(name) => format!("Deleted EQ preset: {name}"),

            Self::ScreenshotSaved(path) => format!("Screenshot saved: {path}"),
            Self::ScreenshotFailed(message) => format!("Screenshot failed: {message}"),
            Self::FrameStepForward => "Frame +1".to_string(),
            Self::FrameStepBackward => "Frame -1".to_string(),

            Self::AbLoopCleared => "A-B loop cleared".to_string(),
            Self::AbLoopA(time) => format!("A-B loop: A at {time}"),
            Self::AbLoopB(time) => format!("A-B loop: B at {time}"),
            Self::AbLoopRange { start, end } => format!("A-B loop: {start} – {end}"),
            Self::BookmarkNotFound => "Bookmark not found".to_string(),
            Self::BookmarkAdded { label, time } => {
                format!("Bookmark added: {}", bookmark_display(label, time))
            }
            Self::BookmarkJumped { label, time } => {
                format!("Bookmark: {}", bookmark_display(label, time))
            }
            Self::BookmarkLabelEmpty => "Bookmark label cannot be empty".to_string(),
            Self::BookmarkRenamed => "Bookmark renamed".to_string(),
            Self::BookmarkUpdated => "Bookmark updated".to_string(),
            Self::BookmarkNoteUpdated => "Bookmark note updated".to_string(),
            Self::BookmarkDeleted => "Bookmark deleted".to_string(),
            Self::BookmarkAddFailed(error) => format!("Failed to add bookmark: {error}"),
            Self::BookmarkRenameFailed(error) => {
                format!("Failed to rename bookmark: {error}")
            }
            Self::BookmarkUpdateFailed(error) => {
                format!("Failed to update bookmark: {error}")
            }
            Self::BookmarkNoteUpdateFailed(error) => {
                format!("Failed to update bookmark note: {error}")
            }
            Self::BookmarkDeleteFailed(error) => {
                format!("Failed to delete bookmark: {error}")
            }
            Self::BookmarkNotSegment => "Bookmark is not a segment".to_string(),
            Self::NoAbLoopOrSubtitleCue => "No A-B loop or active subtitle cue".to_string(),
            Self::SegmentBookmarkAdded { label, start, end } => {
                format!("Segment bookmark added: {label} [{start} - {end}]")
            }
            Self::SegmentBookmarkAddFailed(error) => {
                format!("Failed to add segment bookmark: {error}")
            }

            Self::SleepTimerOff => "Sleep timer off".to_string(),
            Self::SleepTimerEndOfFile => "Sleep timer: End of file".to_string(),
            Self::SleepTimerSet(time) => format!("Sleep timer: {time}"),
            Self::SleepTimerCancelled => "Sleep timer cancelled".to_string(),
            Self::SleepTimerPausedAtEof => "Sleep timer: paused at end of file".to_string(),
            Self::SleepTimerQuittingAtEof => "Sleep timer: quitting at end of file".to_string(),
            Self::SleepTimerSuspendAtEof => {
                "Sleep timer: suspending system at end of file".to_string()
            }
            Self::SleepTimerLockAtEof => "Sleep timer: locking screen at end of file".to_string(),
            Self::SleepTimerFinishedPaused => "Sleep timer finished: playback paused".to_string(),
            Self::SleepTimerFinishedQuitting => "Sleep timer finished: quitting".to_string(),
            Self::SleepTimerFinishedSuspending => {
                "Sleep timer finished: suspending system".to_string()
            }
            Self::SleepTimerFinishedLocking => "Sleep timer finished: locking screen".to_string(),

            Self::QueueSorted(sort_by) => {
                format!("Queue sorted: {}", queue_sort_label(*sort_by))
            }
            Self::QueueReversed => "Queue reversed".to_string(),
            Self::NoQueueDuplicates => "No duplicate queue items found".to_string(),
            Self::QueueDuplicatesRemoved(count) => format!(
                "Removed {count} duplicate queue item{}",
                if *count == 1 { "" } else { "s" }
            ),
            Self::FavoriteAdded => "Added to favorites".to_string(),
            Self::FavoriteRemoved => "Removed from favorites".to_string(),
            Self::FavoriteUpdateFailed(error) => format!("Failed to update favorites: {error}"),
            Self::LibraryFolderAdded => "Library folder added".to_string(),
            Self::LibraryFolderRemoved => "Library folder removed".to_string(),
            Self::LibraryFolderAddFailed(error) => {
                format!("Failed to add library folder: {error}")
            }
            Self::LibraryFolderRemoveFailed(error) => {
                format!("Failed to remove library folder: {error}")
            }
            Self::LibraryScanComplete(count) => {
                format!("Library scan complete: {count} items")
            }
            Self::LibraryScanFailed(error) => format!("Failed to update library: {error}"),
            Self::NotAFolder(path) => format!("Not a folder: {path}"),
            Self::InvalidPlaylistName => "Invalid playlist name".to_string(),
            Self::PlaylistAlreadyExists(name) => format!("Playlist already exists: {name}"),
            Self::PlaylistCreateFailed(error) => {
                format!("Failed to create playlist: {error}")
            }
            Self::PlaylistCreated(name) => format!("Playlist created: {name}"),
            Self::PlaylistSaveFailed(error) => format!("Failed to save playlist: {error}"),
            Self::PlaylistSaved(name) => format!("Saved playlist: {name}"),
            Self::NothingPlaying => "Nothing is playing".to_string(),
            Self::PlaylistItemAdded => "Added to playlist".to_string(),
            Self::PlaylistUpdateFailed(error) => {
                format!("Failed to update playlist: {error}")
            }
            Self::PlaylistEmpty => "Playlist is empty".to_string(),
            Self::SmartPlaylistEmpty => "Smart playlist is empty".to_string(),
            Self::SmartPlaylistNameEmpty => "Smart playlist name cannot be empty".to_string(),
            Self::SmartPlaylistAlreadyExists(name) => {
                format!("Smart playlist already exists: {name}")
            }
            Self::SmartPlaylistInvalidLimit => {
                "Smart playlist limit must be between 1 and 500".to_string()
            }
            Self::SmartPlaylistInvalidDurationRange => {
                "Smart playlist minimum duration cannot exceed maximum duration".to_string()
            }
            Self::SmartPlaylistInvalidAddedWithin => {
                "Smart playlist added-within days must be a positive whole number".to_string()
            }
            Self::SmartPlaylistCreated(name) => format!("Smart playlist created: {name}"),
            Self::SmartPlaylistUpdated(name) => format!("Smart playlist updated: {name}"),
            Self::SmartPlaylistCreateFailed(error) => {
                format!("Failed to create smart playlist: {error}")
            }
            Self::SmartPlaylistUpdateFailed(error) => {
                format!("Failed to update smart playlist: {error}")
            }
            Self::SmartPlaylistDeleted => "Smart playlist deleted".to_string(),
            Self::SmartPlaylistNotFound => "Smart playlist not found".to_string(),
            Self::SmartPlaylistDeleteFailed(error) => {
                format!("Failed to delete smart playlist: {error}")
            }
            Self::PlaylistItemNotFound => "Playlist item not found".to_string(),
            Self::PlaylistLoaded => "Loaded playlist".to_string(),
            Self::PlaylistRenamed(name) => format!("Renamed playlist to {name}"),
            Self::PlaylistNameUnavailable => "Playlist not found or name is reserved".to_string(),
            Self::PlaylistRenameFailed(error) => {
                format!("Failed to rename playlist: {error}")
            }
            Self::PlaylistDeleted => "Playlist deleted".to_string(),
            Self::PlaylistNotFound => "Playlist not found".to_string(),
            Self::PlaylistDeleteFailed(error) => {
                format!("Failed to delete playlist: {error}")
            }
            Self::PlaylistItemRemoved => "Removed from playlist".to_string(),
            Self::UrlEmpty => "URL cannot be empty".to_string(),
            Self::InvalidUrl(url) => format!("Invalid URL: {url}"),
            Self::PlaylistReadFailed { path, error } => {
                format!("Failed to read playlist {path}: {error}")
            }
            Self::PlaylistNoEntries(path) => format!("No entries found in {path}"),
            Self::PlaylistImported(count) => format!(
                "Imported {count} playlist item{}",
                if *count == 1 { "" } else { "s" }
            ),

            Self::SettingsSaved => "Settings saved".to_string(),
            Self::NetworkSettingsSaved => "Network settings saved".to_string(),
            Self::AppearanceSettingsSaved => "Appearance settings saved".to_string(),
            Self::ExportSettingsSaved => "Export settings saved".to_string(),
            Self::WatchStatsReset => "Watch statistics reset".to_string(),
            Self::WatchStatsResetFailed(error) => {
                format!("Failed to reset statistics: {error}")
            }
            Self::Danmaku(enabled) => format!("Danmaku {}", on_off(*enabled)),
            Self::ContactSheetGrid(grid) => format!("Contact sheet grid: {}", grid.label()),
            Self::ProfileApplied(name) => format!("Profile applied: {name}"),
            Self::ProfileCleared => "Profile cleared".to_string(),
            Self::ProfileNotFound(name) => format!("Profile not found: {name}"),
            Self::ProfileNameEmpty => "Profile name cannot be empty".to_string(),
            Self::ProfileSaved(name) => format!("Profile saved: {name}"),
            Self::ProfileSaveFailed(error) => format!("Failed to save profile: {error}"),
            Self::ProfileAuto(name) => format!("Profile: {name}"),
            Self::NoPlaybackProfiles => "No playback profiles configured".to_string(),

            Self::FileNotFound(path) => format!("File not found: {path}"),
            Self::NotAMediaFile(path) => format!("Not a media file: {path}"),
            Self::UnsupportedMediaFile(path) => format!("Unsupported media file: {path}"),
            Self::NoPlayableMedia => "No playable media found".to_string(),
            Self::NoMediaLoaded => "No media loaded".to_string(),
            Self::NoVideoLoaded => "No video loaded".to_string(),

            Self::Custom(text) => text.clone(),
        }
    }
}

impl fmt::Display for OsdMessage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.to_english_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn english_strings_and_display_match_legacy_core_messages() {
        assert_eq!(OsdMessage::Volume(150.0).to_english_string(), "Volume 150%");
        assert_eq!(OsdMessage::Muted.to_string(), "Muted");
        assert_eq!(
            OsdMessage::SeekRelative {
                delta_secs: -30,
                target: "1:00".into()
            }
            .to_string(),
            "Seek -30s (1:00)"
        );
        assert_eq!(
            OsdMessage::SubtitleDelay(60.0).to_string(),
            "Subtitle delay +60.0s"
        );
        assert_eq!(
            OsdMessage::AbLoopRange {
                start: "0:10".into(),
                end: "0:20".into()
            }
            .to_string(),
            "A-B loop: 0:10 – 0:20"
        );
        assert_eq!(
            OsdMessage::ScreenshotSaved("/tmp/a.png".into()).to_string(),
            "Screenshot saved: /tmp/a.png"
        );
        assert_eq!(
            OsdMessage::BookmarkAdded {
                label: "Chorus".into(),
                time: "0:45".into()
            }
            .to_string(),
            "Bookmark added: Chorus (0:45)"
        );
        assert_eq!(OsdMessage::Custom("custom".into()).to_string(), "custom");
    }

    #[test]
    fn subtitle_writeback_messages_cover_formats_counts_and_rejections() {
        assert_eq!(
            OsdMessage::SubtitleDelaySavedToFile {
                delay: 0.5,
                format: SubtitleFormat::Vtt,
                cues: 3,
            }
            .to_english_string(),
            "Subtitle delay +0.5s saved to .vtt (3 cues)"
        );
        assert_eq!(
            OsdMessage::SubtitleDelaySavedToFile {
                delay: -0.5,
                format: SubtitleFormat::Ass,
                cues: 1,
            }
            .to_string(),
            "Subtitle delay -0.5s saved to .ass (1 cue)"
        );
        assert_eq!(
            OsdMessage::SubtitleDelaySavedToFile {
                delay: 0.5,
                format: SubtitleFormat::Ssa,
                cues: 2,
            }
            .to_english_string(),
            "Subtitle delay +0.5s saved to .ssa (2 cues)"
        );
        assert_eq!(
            OsdMessage::NoSubtitleCuesFound.to_string(),
            "No subtitle cues found; subtitle delay unchanged"
        );
        assert_eq!(
            OsdMessage::UnsupportedSubtitleDelayFormat.to_string(),
            "Save delay is only available for .srt, .vtt, .ass, and .ssa subtitles"
        );
        assert_eq!(
            OsdMessage::NoExternalSubtitleSelected.to_string(),
            "No external subtitle selected"
        );
        assert_eq!(
            OsdMessage::SubtitleCacheWriteRefused.to_string(),
            "Refusing to write subtitle delay to extracted subtitle cache"
        );
    }
}
