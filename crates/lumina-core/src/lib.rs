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
pub mod metadata;
pub mod playlist;
pub mod state;
pub mod storage;

pub use backend::{
    CoreError, EofReason, HwDecMode, MediaMetadata, MediaSource, MediaStats, PlaybackBackend,
    PlaybackCommand, PlaybackEvent, PlaybackStatus, TrackInfo, TrackType, clamp_speed,
    clamp_volume, format_duration,
};
pub use config::{
    Config, SubtitleConfig, artwork_cache_dir, cache_audio_artwork, config_file_path, data_dir,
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
pub use storage::{HistoryEntry, LibraryDb, PlaylistRecord, ResumeEntry};
