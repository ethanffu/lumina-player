//! # lumina-core
//!
//! Platform-agnostic core for **Lumina Player**.
//!
//! This crate contains the playback state machine, queue management, SQLite
//! persistence, audio metadata extraction and configuration. It deliberately
//! has **no dependency** on GPUI, libmpv, D-Bus, X11 or Wayland so the same
//! code can later be compiled for Windows, macOS and HarmonyOS NEXT
//! (`aarch64-unknown-linux-ohos` via `ohos-rs`/NAPI).
//!
//! Layers use plain data structures ([`MediaSource`], [`PlaybackCommand`],
//! [`PlaybackEvent`]) so a native backend (libmpv, AVPlayer, ...) can plug in
//! through the [`PlaybackBackend`] trait.

pub mod backend;
pub mod config;
pub mod lyrics;
pub mod metadata;
pub mod playlist;
pub mod state;
pub mod storage;

pub use backend::{
    AUDIO_DELAY_STEP_SECS, AspectRatio, AudioEqPreset, AudioEqualizer, ChapterInfo, CoreError,
    EQ_BAND_FREQS, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB, EofReason, HwDecMode, MAX_AUDIO_DELAY_SECS,
    MAX_VIDEO_ADJUSTMENT, MIN_AUDIO_DELAY_SECS, MIN_VIDEO_ADJUSTMENT, MediaMetadata, MediaSource,
    MediaStats, PlaybackBackend, PlaybackCommand, PlaybackEvent, PlaybackStatus, ScreenshotFormat,
    ScreenshotMode, TrackInfo, TrackType, VideoAdjustments, VideoRotation, VideoTransform,
    clamp_audio_delay, clamp_eq_gain, clamp_speed, clamp_video_adjustment, clamp_volume,
    format_duration,
};
pub use config::{
    Config, ScreenshotConfig, SubtitleConfig, artwork_cache_dir, cache_audio_artwork,
    config_file_path, data_dir, default_screenshot_dir, next_screenshot_path,
    sanitize_screenshot_title, screenshot_dir, screenshot_file_path, screenshot_timestamp,
};
pub use lyrics::{
    LyricLine, Lyrics, LyricsSource, decode_lyrics_bytes, discover_sidecar_lrc,
    load_lyrics_for_audio, parse_lrc,
};
pub use metadata::{AudioArtwork, AudioMetadata, extract_artwork, extract_audio_metadata};
pub use playlist::{
    MEDIA_EXTENSIONS, PLAYLIST_EXTENSIONS, Playlist, PlaylistItem, RepeatMode, SUBTITLE_EXTENSIONS,
    discover_external_subtitles, discover_siblings, find_media_in_dir, format_m3u, is_media_path,
    is_playlist_path, is_subtitle_path, parse_m3u, title_from_source,
};
pub use state::{
    ControllerEvent, PlaybackController, PlayerSnapshot, PlayerState, format_speed, resume_decision,
};
pub use storage::{Bookmark, HistoryEntry, LibraryDb, PlaylistRecord, ResumeEntry};
