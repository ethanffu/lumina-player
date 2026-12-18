/**
 * Hand-written ArkTS declaration for the Rust NAPI bridge module
 * `liblumina_ohos_bridge.so` (NAPI module name `lumina_ohos_bridge`).
 *
 * All functions are synchronous and exchange JSON strings. Failures throw a
 * JavaScript Error; ArkTS callers must catch and surface them without crashing.
 * Keep this contract in sync with crates/lumina-ohos-bridge and
 * crates/lumina-backend-ohos (all JSON fields use snake_case tags).
 */
declare module 'liblumina_ohos_bridge.so' {
  export interface LuminaOhosBridge {
    /** Bridge semver string, e.g. "0.1.0". */
    bridgeVersion(): string;
    /**
     * JSON bridge health object: bridgeVersion, coreVersion, apiVersion, target,
     * capabilities (platform DTO), plus additive playbackCapabilities (shared
     * lumina-core PlaybackCapabilities JSON) and uiCapabilities (UI snapshot
     * projection with features/unknown_features/hwdec_modes/volume_min/max/
     * speed_min/max/revision).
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
     * supports_screenshot, supports_ab_loop. Additive fields: playbackCapabilities
     * (shared PlaybackCapabilities JSON) and uiCapabilities (UI snapshot shape).
     */
    capabilities(): string;
    /**
     * JSON snapshot: status, source, title, position, duration, volume, muted,
     * speed, buffering, buffering_percent, audio_tracks, subtitle_tracks,
     * active_audio_track, active_subtitle_track, subtitle_visible, chapters,
     * current_chapter, hwdec_requested, hwdec_in_use, viewport, playlist,
     * last_error, surface_id, surface_bound.
     */
    snapshot(): string;
    /**
     * Dispatch a high-level action. Returns {"events":[BridgeEvent...]}.
     *
     * Actions:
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
     * - set_surface {surface_id} (null clears; updates snapshot surface binding metadata)
     *
     * Invalid JSON/actions fail with invalid_json:/invalid_action: prefixes.
     */
    dispatch(actionJson: string): string;
    /** Drain controller/bridge events: {"events":[BridgeEvent...]}. */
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
