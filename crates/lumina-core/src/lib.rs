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
pub mod chapters;
pub mod config;
pub mod cue;
pub mod library;
pub mod lyrics;
pub mod lyrics_online;
pub mod metadata;
pub mod playlist;
pub mod state;
pub mod storage;
pub mod stream;

pub use backend::{
    AUDIO_DELAY_STEP_SECS, AspectRatio, AudioChannelMix, AudioDeviceInfo, AudioEqPreset,
    AudioEqualizer, AudioNormalization, CROSSFADE_STEP_SECS, ChapterInfo, CoreError,
    CustomEqPreset, DeinterlaceMode, EQ_BAND_COUNT, EQ_BAND_FREQS, EQ_MAX_GAIN_DB, EQ_MIN_GAIN_DB,
    EofReason, GaplessAudioMode, HwDecMode, LEGACY_EQ_BAND_FREQS, MAX_AUDIO_DELAY_SECS,
    MAX_CROSSFADE_SECS, MAX_REPLAYGAIN_PREAMP_DB, MAX_VIDEO_ADJUSTMENT, MAX_VIDEO_PAN,
    MAX_VIDEO_ZOOM, MIN_AUDIO_DELAY_SECS, MIN_REPLAYGAIN_PREAMP_DB, MIN_VIDEO_ADJUSTMENT,
    MIN_VIDEO_PAN, MIN_VIDEO_ZOOM, MediaMetadata, MediaSource, MediaStats, PlaybackBackend,
    PlaybackCommand, PlaybackEvent, PlaybackStatus, ReplayGainMode, ScreenshotFormat,
    ScreenshotMode, ToneMappingMode, TrackInfo, TrackType, VIDEO_PAN_STEP, VIDEO_ZOOM_STEP,
    VideoAdjustments, VideoRotation, VideoTransform, clamp_audio_delay, clamp_crossfade_secs,
    clamp_eq_gain, clamp_replaygain_preamp_db, clamp_speed, clamp_video_adjustment,
    clamp_video_pan, clamp_video_zoom, clamp_volume, format_duration, migrate_legacy_eq_bands,
};
pub use chapters::{
    ActiveSkipPrompt, ChapterSkipConfig, ChapterSkipKind, DEFAULT_INTRO_PATTERNS,
    DEFAULT_OUTRO_PATTERNS, SkipChapterMode, classify_chapter,
};
pub use config::{
    AccentColor, AppThemeMode, AppearanceConfig, AudioConfig, Config, Language, NetworkConfig,
    ScreenshotConfig, ShaderPreset, SubtitleConfig, VideoConfig, artwork_cache_dir,
    bg_opacity_to_mpv_color, cache_audio_artwork, config_file_path, data_dir,
    default_screenshot_dir, discover_shader_files, is_shader_path, next_screenshot_path,
    normalize_hex_color, normalize_language_codes, sanitize_screenshot_title, screenshot_dir,
    screenshot_file_path, screenshot_timestamp, shaders_dir,
};
pub use cue::{
    CueSheet, CueTrack, cue_sheet_to_playlist_items, cue_to_playlist_items, decode_cue_bytes,
    is_cue_path, load_cue_sheet, parse_cue, parse_cue_bytes, parse_cue_file, parse_cue_index_time,
    resolve_cue_audio_file,
};
pub use library::{
    ExistingMediaFingerprint, MAX_SCAN_DEPTH, MediaKind, ScannedMediaItem, classify_media_path,
    scan_library_folder,
};
pub use lyrics::{
    LyricLine, Lyrics, LyricsSource, decode_lyrics_bytes, discover_sidecar_lrc,
    load_lyrics_for_audio, parse_lrc, update_lrc_offset_tag,
};
pub use lyrics_online::{
    FetchedLyrics, LRCLIB_API_BASE, LRCLIB_TIMEOUT_SECS, LrclibTrack, build_lrclib_get_url,
    build_lrclib_search_url, fetch_lrclib_lyrics, fetch_online_lyrics, lyrics_cache_dir,
    lyrics_cache_path_for_audio, lyrics_cache_path_for_query, parse_lrclib_response,
    parse_lrclib_search_response, parse_lrclib_track_response, save_fetched_lyrics,
};
pub use metadata::{AudioArtwork, AudioMetadata, extract_artwork, extract_audio_metadata};
pub use playlist::{
    AUDIO_EXTENSIONS, MEDIA_EXTENSIONS, PLAYLIST_EXTENSIONS, Playlist, PlaylistItem, QueueSortBy,
    RepeatMode, SUBTITLE_EXTENSIONS, VIDEO_EXTENSIONS, discover_external_subtitles,
    discover_siblings, find_media_in_dir, format_m3u, is_media_path, is_playlist_path,
    is_subtitle_path, parse_m3u, title_from_source,
};
pub use state::{
    ControllerEvent, GlobalSearchHit, GlobalSearchKind, PlaybackController, PlayerSnapshot,
    PlayerState, SleepTimerAction, SleepTimerMode, SleepTimerSnapshot, crossfade_gain,
    format_speed, resume_decision,
};
pub use storage::{
    Bookmark, FavoriteEntry, HistoryEntry, LibraryDb, LibraryFolder, LibraryItem, LibrarySortBy,
    PlaybackStatsSummary, PlaylistRecord, ResumeEntry, TopPlayedItem,
};
pub use stream::{
    StreamQuality, YTDL_TIMEOUT, build_mpv_http_headers, build_ytdl_raw_options,
    detect_ytdl_binary, format_custom_headers, parse_custom_headers, parse_ytdl_json,
    resolve_ytdl_playlist,
};
