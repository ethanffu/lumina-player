/*
 * lumina_ios_bridge.h — C ABI for the Lumina Player iOS/iPadOS bridge.
 *
 * The static library (liblumina_ios_bridge.a, assembled into
 * ios/Frameworks/LuminaIOSBridge.xcframework by
 * packaging/ios/build-rust-xcframework.sh) exposes the shared Rust playback
 * controller and the pure-Rust AVFoundation contract to Swift over JSON
 * strings. See docs/IOS.md and crates/lumina-ios-bridge/src/lib.rs.
 *
 * Ownership:
 *   - Every function returning `char *` returns a heap-allocated, UTF-8,
 *     NUL-terminated JSON string owned by the caller. Release it with
 *     lumina_ios_free_string(); calling with NULL is a no-op.
 *   - lumina_ios_bridge_version() returns a pointer to static storage and must
 *     NOT be freed.
 *   - Input `const char *` strings must be valid NUL-terminated UTF-8 JSON and
 *     stay alive for the duration of the call.
 *
 * Threading:
 *   - All entry points are safe to call from Swift, wrap every Rust path in
 *     catch_unwind and never unwind across the C boundary.
 *   - Calls are serialized by one process-wide mutex; prefer the main actor so
 *     op/event ordering matches the Swift host's AVFoundation callbacks.
 *   - lumina_ios_init() must be called once before dispatch/snapshot/poll_*
 *     and before on_host_event. lumina_ios_shutdown() releases the singleton
 *     and allows a later init.
 *
 * Sandbox directories (init options JSON):
 *   {"config_dir": "<Application Support>/LuminaPlayer",
 *    "data_dir":   "<Application Support>/LuminaPlayer/Data",
 *    "cache_dir":  "<Caches>/LuminaPlayer",
 *    "temp_dir":   "<tmp>/LuminaPlayer"}
 *   camelCase aliases `configDir`/`dataDir`/`cacheDir`/`tempDir` are also
 *   accepted. All four paths must be non-empty absolute paths; `cache_dir`
 *   defaults to `<data_dir>/cache` and `temp_dir` to `<cache_dir>/tmp`.
 *   Swift must pass writable app-sandbox paths (for example FileManager
 *   .default.urls(for: .applicationSupportDirectory, in: .userDomainMask),
 *   .cachesDirectory and FileManager.default.temporaryDirectory); do not pass
 *   the repo or process working directory. The bridge creates the
 *   directories, installs them via lumina_core::init_app_paths (no
 *   LUMINA_CONFIG_DIR/LUMINA_DATA_DIR environment mutation; those variables
 *   remain a lower-precedence fallback for non-FFI callers), loads config.toml
 *   (defaults when absent) and opens library.db with an in-memory fallback if
 *   SQLite cannot open the file.
 *
 * Responses:
 *   - init: {"ok":true,"bridgeVersion":"0.1.0","coreVersion":"0.1.0",
 *            "capabilities":{...}}
 *   - shutdown: {"ok":true}
 *   - capabilities: capability matrix JSON object (same shape as init's
 *            `capabilities`). Legacy snake_case flags are kept in place and
 *            the generic core projection is exposed under
 *            `playbackCapabilities` (`features`, `hwdec.modes`, `volume_min`,
 *            `volume_max`, `speed_range`, `revision`). Additive
 *            `uiCapabilities` (T2 snapshot), `parityCapabilities` (35
 *            canonical parity flags), `p2Capabilities` (derived legacy
 *            aliases) and `exemptions` (fixed deny flags) match the
 *            lumina-mobile-core contract with snake_case nested keys.
 *   - snapshot: projected player/playlist snapshot JSON object; additive
 *            optional `subtitle_style`, `subtitle_overlay` (active external
 *            cue computed by Rust from playback position), `subtitle_candidates`
 *            and `appearance` fields are omitted in legacy projections.
 *   - dispatch / poll_events / on_host_event: {"events":[...]}; dispatch of
 *            `discover_external_subtitles` additionally carries
 *            `subtitle_discovery` with candidate DTOs.
 *   - poll_ops: JSON array of queued host ops
 *   - errors: {"error":"<prefix>: <detail>", "errorCode":"<code>"} where the
 *            legacy `error` string keeps stable prefixes `invalid_json:`,
 *            `invalid_action:`, `not_initialized:`, `already_initialized:`,
 *            `null_pointer:`, `core:` and `internal:`; `errorCode` is the
 *            shared mobile snake_case code: `not_initialized`,
 *            `already_initialized`, `invalid_input` (also for invalid_json /
 *            invalid_action / null_pointer / CoreError::Config/Metadata/
 *            InvalidInput), `unsupported_feature`, `backend`, `storage`, `io`
 *            (CoreError::Io and directory I/O failures) or `internal`.
 *            CoreError::Backend/Storage/Io are mapped through the wrapped
 *            `core:` detail.
 */

#ifndef LUMINA_IOS_BRIDGE_H
#define LUMINA_IOS_BRIDGE_H

#ifdef __cplusplus
extern "C" {
#endif

/*
 * Returns the bridge crate version ("0.1.0") as a static C string.
 * Do not free the returned pointer.
 */
const char *lumina_ios_bridge_version(void);

/*
 * Initialize the process-wide singleton.
 * `options_json` = {"config_dir":"...","data_dir":"...","cache_dir":"...",
 * "temp_dir":"..."} (cache/temp optional with defaults under data_dir;
 * camelCase aliases accepted; all paths must be absolute).
 * Returns the init response JSON on success, or an error JSON
 * (`invalid_json:`, `already_initialized:`, `null_pointer:`, `core:`) with
 * `errorCode`. Repeated init while initialized fails with
 * `already_initialized:`; after shutdown, re-init works only with identical
 * app paths (conflicting paths return `already_initialized:`).
 */
char *lumina_ios_init(const char *options_json);

/*
 * Returns the static iOS v1 capability matrix JSON. Does not require init.
 */
char *lumina_ios_capabilities(void);

/*
 * Returns the current projected player/playlist snapshot JSON.
 * Requires init; otherwise returns `not_initialized:` error JSON.
 */
char *lumina_ios_snapshot(void);

/*
 * Dispatch one high-level bridge action JSON (e.g.
 * {"action":"open_source","source":{"local_path":"/path/movie.mp4"}},
 * {"action":"set_audio_track","track_id":2},
 * {"action":"set_subtitle_track","track_id":null},
 * {"action":"discover_external_subtitles","media_uri":"/path/movie.mp4"},
 * {"action":"select_external_subtitle","path":"/path/movie.en.srt"},
 * {"action":"select_external_subtitle","path":null},
 * {"action":"set_subtitle_style","style":{...}},
 * {"action":"set_appearance","theme_mode":"dark","accent_color":"violet"},
 * {"action":"play_playlist_index","index":0},
 * {"action":"remove_playlist_item","index":0}, {"action":"clear_playlist"},
 * {"action":"set_repeat_mode","mode":"repeat_all"}).
 * Returns {"events":[...]} (plus optional `subtitle_discovery`) or an error
 * JSON. Failed external subtitle loads emit a warning OSD, never a success OSD.
 */
char *lumina_ios_dispatch(const char *action_json);

/*
 * Drain backend-originated events into the controller and return
 * {"events":[...]}.
 */
char *lumina_ios_poll_events(void);

/*
 * Drain queued AVFoundation host ops for Swift as a JSON array.
 * Each op is {"seq":N,"generation":G,"op":"...",...}; track selection ops
 * are `set_audio_track` / `set_subtitle_track` with `track_id` (nullable).
 */
char *lumina_ios_poll_ops(void);

/*
 * Translate one Swift AVFoundation host event JSON
 * (e.g. {"generation":1,"type":"completed"},
 * {"generation":1,"type":"tracks","audio":[...],"subtitle":[...]})
 * into {"events":[...]}.
 */
char *lumina_ios_on_host_event(const char *event_json);

/*
 * Shut down the controller/backend singleton and release its state.
 * Idempotent; returns {"ok":true}. After shutdown, snapshot/dispatch/poll_*
 * return `not_initialized:` until lumina_ios_init is called again.
 */
char *lumina_ios_shutdown(void);

/*
 * Free a heap JSON string returned by this library. NULL is a no-op.
 * Never pass the static pointer from lumina_ios_bridge_version().
 */
void lumina_ios_free_string(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* LUMINA_IOS_BRIDGE_H */
