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
pub mod library;
pub mod lyrics;
pub mod metadata;
pub mod playlist;
pub mod state;
pub mod storage;
pub mod stream;
// --- Subtitle Study Tools ---
pub mod sub_search;
pub mod subtitles;

pub use backend::{
    AUDIO_DELAY_STEP_SECS, AspectRatio, AudioDeviceInfo, AudioEqPreset, AudioEqualizer,
    AudioNormalization, ChapterInfo, CoreError, DeinterlaceMode, EQ_BAND_FREQS, EQ_MAX_GAIN_DB,
    EQ_MIN_GAIN_DB, EofReason, HwDecMode, MAX_AUDIO_DELAY_SECS, MAX_VIDEO_ADJUSTMENT,
    MAX_VIDEO_PAN, MAX_VIDEO_ZOOM, MIN_AUDIO_DELAY_SECS, MIN_VIDEO_ADJUSTMENT, MIN_VIDEO_PAN,
    MIN_VIDEO_ZOOM, MediaMetadata, MediaSource, MediaStats, PlaybackBackend, PlaybackCommand,
    PlaybackEvent, PlaybackStatus, ScreenshotFormat, ScreenshotMode, ToneMappingMode, TrackInfo,
    TrackType, VIDEO_PAN_STEP, VIDEO_ZOOM_STEP, VideoAdjustments, VideoRotation, VideoTransform,
    clamp_audio_delay, clamp_eq_gain, clamp_speed, clamp_video_adjustment, clamp_video_pan,
    clamp_video_zoom, clamp_volume, format_duration,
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
pub use library::{
    ExistingMediaFingerprint, MAX_SCAN_DEPTH, MediaKind, ScannedMediaItem, classify_media_path,
    scan_library_folder,
};
pub use lyrics::{
    LyricLine, Lyrics, LyricsSource, decode_lyrics_bytes, discover_sidecar_lrc,
    load_lyrics_for_audio, parse_lrc,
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
    PlayerState, SleepTimerAction, SleepTimerMode, SleepTimerSnapshot, format_speed,
    resume_decision,
};
pub use storage::{
    Bookmark, FavoriteEntry, HistoryEntry, LibraryDb, LibraryFolder, LibraryItem, LibrarySortBy,
    PlaybackStatsSummary, PlaylistRecord, ResumeEntry, TopPlayedItem,
};
// --- Subtitle Study Tools ---
pub use storage::ensure_bookmark_segment_columns;
// --- Subtitle Study Tools ---
pub use stream::{
    StreamQuality, YTDL_TIMEOUT, build_mpv_http_headers, build_ytdl_raw_options,
    detect_ytdl_binary, format_custom_headers, parse_custom_headers, parse_ytdl_json,
    resolve_ytdl_playlist,
};
pub use sub_search::{
    OpenSubtitlesDownload, OpenSubtitlesResult, SubtitleSearchClient, SubtitleSearchRequest,
    compute_opensubtitles_hash, filename_search_query, parse_download_response,
    parse_subtitle_search_response, subtitle_download_dir,
};
pub use subtitles::{
    SUBTITLE_CODEPAGE_AUTO, SUBTITLE_CODEPAGE_OPTIONS, SubtitleCue, SubtitleDocument,
    SubtitleFormat, active_cue_index, decode_subtitle_bytes, format_srt_timestamp,
    load_subtitle_file, normalize_codepage, parse_ass, parse_srt, parse_subtitle_timestamp,
    parse_vtt, save_shifted_srt, search_cues, shift_srt_timestamps, strip_ass_tags,
};
