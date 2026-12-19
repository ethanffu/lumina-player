/**
 * Hand-written ArkTS declaration for the Rust NAPI bridge module
 * `liblumina_ohos_bridge.so` (NAPI module name `lumina_ohos_bridge`).
 *
 * All functions are synchronous and exchange JSON strings. Failures throw a
 * JavaScript Error; ArkTS callers must catch and surface them without crashing.
 * Keep this contract in sync with crates/lumina-ohos-bridge and
 * crates/lumina-backend-ohos. Existing v1 fields/types are preserved; P2
 * fields (`parityCapabilities`, `p2Capabilities`, `platformCapabilities`,
 * `exemptions`, appearance, subtitle state/cues/candidates, shortcut help,
 * subtitle events) are additive.
 */
declare module 'liblumina_ohos_bridge.so' {
  export interface LuminaOhosBridge {
    /** Bridge semver string, e.g. "0.1.0". */
    bridgeVersion(): string;
    /**
     * JSON bridge health object: bridgeVersion, coreVersion, apiVersion, target,
     * capabilities (platform DTO), plus additive playbackCapabilities,
     * uiCapabilities, parityCapabilities, p2Capabilities, platformCapabilities
     * and exemptions.
     */
    bridgeHealth(): string;
    /**
     * Initialise the singleton bridge once. Paths are installed through
     * lumina-core AppPaths/init_app_paths (no process env mutation).
     * @param optionsJson {"dataDir":"<sandbox>/lumina/data","configDir":"<sandbox>/lumina/config","cacheDir"?:"...","tempDir"?:"..."}
     * cacheDir defaults to `<dataDir>/cache`; tempDir defaults to `<cacheDir>/tmp`.
     */
    init(optionsJson: string): string;
    /** Shut down the controller and backend; idempotent. */
    shutdown(): string;
    /**
     * JSON capability object for the AVPlayer backend. Existing platform fields
     * stay at the top level: api_version, supported_commands, hwdec_modes,
     * speed_range, volume_max_percent, supports_network, supports_fd,
     * supports_surface, supports_track_select, supports_external_subtitle,
     * supports_screenshot, supports_ab_loop. Additive fields:
     * playbackCapabilities (shared PlaybackCapabilities JSON),
     * uiCapabilities (snake_case UI snapshot shape),
     * parityCapabilities {features: string[]} (canonical 35 ParityFeature ids,
     * unknown future strings preserved),
     * p2Capabilities {mediaLibrary, historyPlaylistsFavoritesSearch,
     * themesLocale, backgroundAudioMiniPlayer, mediaSession,
     * keyboardPointerShortcuts} (legacy derived aliases),
     * platformCapabilities {externalFfmpeg, externalYtdlp} (OHOS mobile: false),
     * exemptions {glslShadersMpvFilters, ytdlpStreamResolution,
     * ffmpegCliDependentFeatures} each {supported:false, reason, reasonKey}.
     * Missing new fields parse to safe defaults.
     */
    capabilities(): string;
    /**
     * JSON snapshot: status, source, title, position, duration, volume, muted,
     * speed, buffering, buffering_percent, audio_tracks, subtitle_tracks,
     * active_audio_track, active_subtitle_track, subtitle_visible, chapters,
     * current_chapter, hwdec_requested, hwdec_in_use, viewport, playlist,
     * last_error, surface_id, surface_bound, plus additive P2 fields:
     * appearance (shared AppearanceConfig: language, theme_mode, accent_color,
     * hud_opacity, hud_auto_hide_secs, ...), subtitle_delay, subtitle_codepage,
     * subtitle_auto_load,
     * subtitle_style (font_family, font_scale_percent, text_color_rgb,
     * background_color_rgb, background_opacity_percent, outline_color_rgb,
     * outline_enabled, outline_size, bold, italic, alignment,
     * vertical_margin_percent), active_subtitle_cue ({text, start_secs,
     * end_secs} | null), subtitle_candidates ([{uri, display_name, language,
     * format, size_bytes, match_score}]), shortcuts ([{id, chord, action,
     * label_key}]), parityCapabilities, p2Capabilities, platformCapabilities
     * and exemptions (same additive shapes as capabilities()). Additive W-A2
     * content fields are flattened at the top level in snake_case:
     * is_favorite, library_filter {kind, query, sort, watched, tag, limit},
     * library_folders [{id, path, added_at, last_scanned_at, item_count}],
     * library_items [{id, folder_id, uri, title, artist, album, media_kind,
     *   duration_secs, video_width, video_height, file_size, modified_at,
     *   scanned_at, tags, favorite, resume {position_secs, duration_secs,
     *   progress_percent, resumable, updated_at, watched}, thumbnail {width,
     *   height, bucket_width_secs, available}, probe {duration_secs,
     *   video_width, video_height, metadata_empty}}],
     * library_item_match_count, library_scan {status, total_files,
     *   scanned_files, imported_entries, skipped_files, failed_files,
     *   progress_percent, message, folder_id}, history_limit, history and
     * continue_watching [{uri, title, duration_secs, position_secs,
     *   progress_percent, resumable, watched, audio_track, subtitle_track,
     *   secondary_subtitle_track, play_count, updated_at, media_kind}],
     * saved_playlists [{id, name, item_count, updated_at, items [{uri, title,
     *   duration_secs, start_secs, end_secs}]}], favorites_query, favorites
     * [{uri, title, media_kind, added_at}], media_tags [{uri, tags}], all_tags,
     * global_search_query, global_search [{kind, category_key, title, uri,
     * subtitle, playlist_id, media_kind, duration_secs, source}],
     * smart_playlists [{kind, name_key, item_count}] and
     * custom_smart_playlists [{...rule fields, item_count}]. Missing legacy
     * fields decode to safe defaults (empty lists, idle scan, default limits).
     */
    snapshot(): string;
    /**
     * Dispatch a high-level action. Returns {"events":[BridgeEvent...]}.
     *
     * Existing actions:
     * - open_source / open_sources / enqueue_sources
     * - open_url {url, enqueue?} (http:// https:// gated on supports_network; file:// always local)
     * - restore_saved_queue
     * - play / pause / toggle_pause / stop
     * - seek_absolute / seek_relative
     * - set_volume / set_muted / set_speed
     * - next_track / previous_track / play_index / remove_playlist_item /
     *   clear_playlist / set_repeat_mode / cycle_repeat_mode
     * - set_audio_track {track_id} / cycle_audio_track /
     *   set_subtitle_track {track_id} / cycle_subtitle_track
     *   (gated on supports_track_select; track_id null disables/defaults)
     * - set_hwdec / set_ab_loop
     * - resize_viewport {width, height} (vp; zero ignored, values clamped)
     * - set_surface {surface_id} (null clears)
     *
     * Additive P2 actions:
     * - discover_external_subtitles {media_path}: scan sidecars and emit a
     *   subtitles_discovered event + update snapshot.subtitle_candidates.
     * - add_external_subtitle {path}: load/parse a sandbox .srt/.vtt/.ass/.ssa
     *   sidecar; rejects unsupported format/missing file/relative traversal.
     * - set_subtitle_style {preset?: "default"|"large"|"high_contrast"} or
     *   {style: SubtitleStyle}; persists shared SubtitleConfig.
     * - set_subtitle_visibility {visible}
     * - set_subtitle_auto_load {auto_load}: persists shared
     *   SubtitleConfig::auto_load for automatic first-sidecar loading.
     * - set_subtitle_delay {delay_secs}
     * - set_subtitle_codepage {codepage}
     * - update_appearance {language?, theme_mode?, accent_color?,
     *   hud_opacity?, hud_auto_hide_secs?}; persists shared AppearanceConfig.
     * - shortcut {id}: dispatch one discoverable controller shortcut
     *   (window/navigation shortcut ids are handled by ArkTS).
     *
     * Additive W-A2 media library actions:
     * - list_library_folders / add_library_folder {path} /
     *   remove_library_folder {id}
     * - scan_library_folder {folder_id?|path?} (exactly one): shared
     *   lumina-core recursive scan (max depth 16, hidden/non-media skipped) and
     *   LibraryDb sync; apply_library_scan {folder_id, items} applies host items.
     * - set_library_filter {filter: {kind?, query?, sort?, watched?, tag?,
     *   limit?}}; play_library / enqueue_library (current filter);
     *   play_library_item {uri} / enqueue_library_item {uri};
     *   add_media_tag {uri, tag} / remove_media_tag {uri, tag}.
     * History/playlists/favorites/search actions:
     * - list_history / query_history {limit?} / delete_history {uri} /
     *   clear_history / play_history {uri} / enqueue_history {uri}
     * - list_saved_playlists / create_saved_playlist {name} /
     *   rename_saved_playlist {id, name} / delete_saved_playlist {id} /
     *   add_current_to_saved_playlist {playlist_id} /
     *   save_queue_as_playlist {name, overwrite?} /
     *   remove_saved_playlist_item {playlist_id, position} /
     *   play_saved_playlist {playlist_id, position?} /
     *   enqueue_saved_playlist {playlist_id} /
     *   import_m3u {path, enqueue?, base_dir?} (relative entries resolve
     *   against base_dir when supplied, otherwise the playlist parent) /
     *   export_m3u {path}
     * - toggle_favorite {uri, title?, media_kind?} / toggle_current_favorite /
     *   remove_favorite {uri} / query_favorites {query} /
     *   play_favorites {query?} / enqueue_favorites {query?}
     * - global_search {query}
     * - play_smart_playlist {kind} / enqueue_smart_playlist {kind} /
     *   create_custom_smart_playlist {draft} /
     *   update_custom_smart_playlist {id, draft} /
     *   delete_custom_smart_playlist {id} / play_custom_smart_playlist {id} /
     *   enqueue_custom_smart_playlist {id}
     * Queue operations:
     * - sort_queue {sort_by: "title_asc"|"title_desc"|"duration_asc"|"duration_desc"} /
     *   reverse_queue / deduplicate_queue / move_playlist_item {from, to}
     * Sandbox paths must be absolute local paths or file:// URIs without `..`
     * traversal. Actions are capability-gated on the canonical parity flags
     * (library_scan, library_resume, history, playlists, favorites, search).
     *
     * Invalid JSON/actions fail with invalid_json:/invalid_action: prefixes.
     */
    dispatch(actionJson: string): string;
    /**
     * Drain controller/bridge events: {"events":[BridgeEvent...]}.
     * Events include existing tags (state_changed, playlist_changed,
     * history_changed, saved_playlists_changed, library_changed,
     * favorites_changed, osd, notice, sleep_quit, sleep_suspend, sleep_lock)
     * plus additive p2 events:
     * - subtitles_discovered {candidates}
     * - subtitle_cue_changed {text: string|null, start_secs: number|null,
     *   end_secs: number|null}
     * `osd` events may additively carry `message_key` (Prism catalog/local i18n
     * key id) and `message_args` (ordered template arguments) so the shell can
     * localize content/queue feedback; older/other OSD events omit both fields
     * and keep the legacy `kind`/`text` shape.
     */
    pollEvents(): string;
    /**
     * Drain pending AVPlayer ops as a JSON array. Every op carries seq and
     * generation plus snake_case `op`: load, play, pause, stop, release, seek,
     * set_volume, set_mute, set_speed, select_audio_track, select_subtitle_track.
     */
    pollAvCommands(): string;
    /**
     * Report one AVPlayer event to the bridge. Returns {"events":[BridgeEvent...]}.
     * Types: prepared, state, position, buffering, completed, error, warning,
     * tracks, command_result.
     */
    onAvPlayerEvent(eventJson: string): string;
  }

  const bridge: LuminaOhosBridge;
  export default bridge;
}
