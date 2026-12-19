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
pub mod bookmark_export;
pub mod chapters;
pub mod config;
mod contact_sheet_text;
pub mod cue;
pub mod danmaku;
pub mod export;
pub mod library;
pub mod lyrics;
pub mod lyrics_online;
pub mod metadata;
pub mod parity_capabilities;
pub mod platform_capabilities;
pub mod playlist;
mod process;
// --- Profiles & Workflow ---
pub mod profiles;
pub mod state;
pub mod storage;
pub mod stream;
// --- Audio Visuals, Tags & Groups ---
pub mod visualizer;
// --- Subtitle Study Tools ---
pub mod sub_search;
pub mod subtitles;
#[cfg(windows)]
mod windows_acl;

pub use backend::{
    AUDIO_DELAY_STEP_SECS, AspectRatio, AudioChannelMix, AudioDeviceInfo, AudioEqPreset,
    AudioEqualizer, AudioNormalization, BackendFeature, CROSSFADE_STEP_SECS, ChapterInfo,
    CoreError, CustomEqPreset, DeinterlaceMode, EQ_BAND_COUNT, EQ_BAND_FREQS, EQ_MAX_GAIN_DB,
    EQ_MIN_GAIN_DB, EofReason, GaplessAudioMode, HwDecCapabilities, HwDecMode,
    LEGACY_EQ_BAND_FREQS, MAX_AUDIO_DELAY_SECS, MAX_CROSSFADE_SECS, MAX_REPLAYGAIN_PREAMP_DB,
    MAX_VIDEO_ADJUSTMENT, MAX_VIDEO_PAN, MAX_VIDEO_ZOOM, MIN_AUDIO_DELAY_SECS,
    MIN_REPLAYGAIN_PREAMP_DB, MIN_VIDEO_ADJUSTMENT, MIN_VIDEO_PAN, MIN_VIDEO_ZOOM, MediaMetadata,
    MediaSource, MediaStats, PlaybackBackend, PlaybackCapabilities, PlaybackCommand, PlaybackEvent,
    PlaybackStatus, ReplayGainMode, ScreenshotFormat, ScreenshotMode, SpeedRange, ToneMappingMode,
    TrackInfo, TrackType, VIDEO_PAN_STEP, VIDEO_ZOOM_STEP, VideoAdjustments, VideoCropMode,
    VideoRotation, VideoTransform, clamp_audio_delay, clamp_crossfade_secs, clamp_eq_gain,
    clamp_replaygain_preamp_db, clamp_speed, clamp_video_adjustment, clamp_video_pan,
    clamp_video_zoom, clamp_volume, format_duration, migrate_legacy_eq_bands,
};
pub use bookmark_export::{
    BOOKMARK_EXPORT_TAG, BookmarkExportFormat, bookmark_export_file_name, export_bookmarks,
    save_bookmark_export,
};
pub use chapters::{
    ActiveSkipPrompt, ChapterSkipConfig, ChapterSkipKind, DEFAULT_INTRO_PATTERNS,
    DEFAULT_OUTRO_PATTERNS, SkipChapterMode, classify_chapter,
};
pub use config::{
    AccentColor, AdvancedConfig, AppPaths, AppThemeMode, AppearanceConfig, AudioConfig,
    BLOCKED_MPV_OPTIONS, Config, ExportConfig, InputConfig, Language, NetworkConfig,
    ScreenshotConfig, ShaderPreset, SubtitleConfig, VideoConfig, app_paths, artwork_cache_dir,
    bg_opacity_to_mpv_color, cache_audio_artwork, cache_dir, config_file_path, data_dir,
    default_export_dir, default_screenshot_dir, discover_shader_files, export_dir,
    extracted_subtitle_cache_dir, format_extra_mpv_options, init_app_paths, is_blocked_mpv_option,
    is_shader_path, next_screenshot_path, normalize_hex_color, normalize_language_codes,
    parse_extra_mpv_options, sanitize_extra_mpv_options, sanitize_screenshot_title, screenshot_dir,
    screenshot_file_path, screenshot_timestamp, shaders_dir, temp_dir, thumb_cache_dir,
    try_cache_dir, try_config_dir, try_data_dir,
};
pub use cue::{
    CueSheet, CueTrack, cue_sheet_to_playlist_items, cue_sheet_total_duration,
    cue_to_playlist_items, decode_cue_bytes, is_cue_path, load_cue_sheet, parse_cue,
    parse_cue_bytes, parse_cue_file, parse_cue_index_time, resolve_cue_audio_file,
};
pub use danmaku::{
    DANMAKU_BASE_FONT_SIZE, DANMAKU_FIXED_DURATION_SECS, DANMAKU_LANE_GAP, DANMAKU_PADDING,
    DanmakuComment, DanmakuConfig, DanmakuLayout, DanmakuMode, DanmakuRegion, DanmakuVisual,
    ScheduledDanmaku, decode_danmaku_bytes, discover_sidecar_danmaku, estimate_danmaku_width,
    is_danmaku_path, load_danmaku_file, parse_bilibili_xml, parse_danmaku_json, parse_danmaku_str,
    unescape_xml_entities,
};
pub use export::{
    CONTACT_SHEET_GAP, CONTACT_SHEET_HEADER_HEIGHT, CONTACT_SHEET_LABEL_HEIGHT,
    CONTACT_SHEET_PADDING, CONTACT_SHEET_TILE_HEIGHT, CONTACT_SHEET_TILE_WIDTH,
    CONTACT_SHEET_TIMEOUT_SECS, ContactSheetGrid, EXPORT_TIMEOUT_SECS, EmbeddedSubtitleFormat,
    ExportError, ExportFormat, ExportRequest, ExportReservation, ExportSubtitle,
    ExportSubtitleStyle, ExtractedExportSubtitle, build_embedded_subtitle_extract_args,
    build_embedded_subtitle_extract_args_for_format, build_ffmpeg_args, build_frame_extract_args,
    compose_contact_sheet_png, contact_sheet_dimensions, contact_sheet_timestamps,
    detect_ffmpeg_binary, extract_embedded_subtitle_for_export,
    extract_embedded_subtitle_for_export_with_format, reserve_contact_sheet_file_path,
    reserve_export_file_path, run_contact_sheet_export, run_contact_sheet_export_reserved,
    run_ffmpeg_export, run_ffmpeg_export_reserved_with_progress, run_ffmpeg_export_with_progress,
    sanitize_export_title,
};
// --- Profiles & Workflow ---
pub use config::{DEFAULT_HOLD_SPEED, MAX_HOLD_SPEED, MIN_HOLD_SPEED, clamp_hold_speed};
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
    build_lrclib_search_url, fetch_lrclib_lyrics, fetch_online_lyrics,
    load_cached_lyrics_for_query, lyrics_cache_dir, lyrics_cache_path_for_audio,
    lyrics_cache_path_for_query, parse_lrclib_response, parse_lrclib_search_response,
    parse_lrclib_track_response, save_fetched_lyrics,
};
pub use metadata::{
    AudioArtwork, AudioMetadata, AudioTagEdit, extract_artwork, extract_audio_metadata,
    write_audio_metadata,
};
pub use parity_capabilities::{ParityCapabilities, ParityFeature};
pub use platform_capabilities::{
    PlatformCapabilities, default_external_tools_enabled, init_platform_capabilities,
    platform_capabilities,
};
pub use playlist::{
    AUDIO_EXTENSIONS, MEDIA_EXTENSIONS, PLAYLIST_EXTENSIONS, Playlist, PlaylistItem, QueueSortBy,
    RepeatMode, SUBTITLE_EXTENSIONS, VIDEO_EXTENSIONS, discover_external_subtitles,
    discover_siblings, find_media_in_dir, format_m3u, is_media_path, is_playlist_path,
    is_subtitle_path, parse_m3u, title_from_source,
};
pub use profiles::{
    PlaybackProfile, ProfileConditions, ProfileMatchContext, ProfileOverrides,
    STARTER_TEMPLATE_NAMES, best_matching_profile, best_matching_profile_index,
    color_transfer_is_hdr, media_source_is_network, path_pattern_matches, starter_template,
    starter_templates,
};
pub use state::{
    ControllerEvent, GlobalSearchHit, GlobalSearchKind, OsdMessage, PlaybackController,
    PlayerSnapshot, PlayerState, SleepTimerAction, SleepTimerMode, SleepTimerSnapshot,
    crossfade_gain, format_speed, resume_decision,
};
pub use storage::{
    AudioLibraryGroup, Bookmark, CUSTOM_SMART_PLAYLIST_DEFAULT_LIMIT,
    CUSTOM_SMART_PLAYLIST_MAX_LIMIT, CUSTOM_SMART_PLAYLIST_MIN_LIMIT, CustomSmartPlaylist,
    CustomSmartPlaylistDraft, FavoriteEntry, HistoryEntry, LibraryDb, LibraryFolder, LibraryItem,
    LibrarySortBy, PlaybackStatsSummary, PlaylistRecord, ResumeEntry, SmartPlaylistFolderScope,
    SmartPlaylistKind, SmartPlaylistMediaKind, SmartPlaylistResume, SmartPlaylistSort,
    SmartPlaylistWatched, TopPlayedItem, VideoMetadataProbeCursor, VideoMetadataUpdateOutcome,
    ensure_custom_smart_playlist_folders_table, ensure_custom_smart_playlist_rule_columns,
    ensure_custom_smart_playlist_scope_columns, ensure_custom_smart_playlists_table,
    ensure_media_tags_table, group_audio_by_album, group_audio_by_artist, normalize_media_tag,
    normalize_media_tag_list,
};
// --- Subtitle Study Tools ---
pub use storage::ensure_bookmark_segment_columns;
// --- Watched state & playlist ranges ---
pub use storage::{ensure_playback_history_watched_column, ensure_playlist_item_range_columns};
// --- Subtitle Study Tools ---
pub use stream::{
    StreamQuality, YTDL_TIMEOUT, build_mpv_http_headers, build_ytdl_headers_config,
    build_ytdl_raw_options, build_ytdl_raw_options_with_headers_config, detect_ytdl_binary,
    format_custom_headers, parse_custom_headers, parse_ytdl_json, resolve_ytdl_playlist,
};
// --- Audio Visuals, Tags & Groups ---
pub use visualizer::{
    AnalysisFrame, ArtworkColors, AudioAnalysisExchange, AudioAnalyzer, FFT_SIZE, SPECTRUM_BANDS,
    VisualizerMode, WAVEFORM_SAMPLES, extract_dominant_colors,
};
// --- Subtitle Study Tools ---
pub use sub_search::{
    OpenSubtitlesDownload, OpenSubtitlesResult, SubtitleSearchClient, SubtitleSearchRequest,
    compute_opensubtitles_hash, filename_search_query, parse_download_response,
    parse_subtitle_search_response, subtitle_download_dir,
};
pub use subtitles::{
    EMBEDDED_SUBTITLE_EXTRACTION_TIMEOUT_SECS, SUBTITLE_CODEPAGE_AUTO, SUBTITLE_CODEPAGE_OPTIONS,
    SubtitleCue, SubtitleDocument, SubtitleFormat, active_cue_index, decode_subtitle_bytes,
    extract_embedded_subtitle_to_cache, format_ass_timestamp, format_srt_timestamp,
    format_vtt_timestamp, is_extractable_text_subtitle_codec, load_subtitle_file,
    normalize_codepage, parse_ass, parse_srt, parse_subtitle_timestamp, parse_vtt,
    save_shifted_srt, save_shifted_srt_with_encoding, search_cues, shift_ass_timestamps,
    shift_srt_timestamps, shift_subtitle_file, shift_vtt_timestamps, strip_ass_tags,
};
