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
     * and exemptions (same additive shapes as capabilities()).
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
     * - set_subtitle_delay {delay_secs}
     * - set_subtitle_codepage {codepage}
     * - update_appearance {language?, theme_mode?, accent_color?,
     *   hud_opacity?, hud_auto_hide_secs?}; persists shared AppearanceConfig.
     * - shortcut {id}: dispatch one discoverable controller shortcut
     *   (window/navigation shortcut ids are handled by ArkTS).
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
