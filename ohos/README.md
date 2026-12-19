# Lumina Player — HarmonyOS Stage shell (`ohos/`)

Unsigned HarmonyOS 5.1.0 (API 18) Stage/ArkTS shell for Lumina Player, targeting
HarmonyOS 5.0+ (NEXT) on phone (`default`), tablet (`tablet`) and PC/2-in-1
(`2in1`) form factors. The shell renders an adaptive layout with an `XComponent`
surface, owns one `media.AVPlayer`, and talks to the Rust NAPI bridge module
`lumina_ohos_bridge` (`liblumina_ohos_bridge.so`) through a synchronous
JSON-over-NAPI contract.

> **Status: unverified on device.** This environment has no HarmonyOS device/emulator,
> signing profile, or app install path. Everything below (AVPlayer callbacks, surface
> binding, NAPI loading, URL/network playback, track discovery/selection, HAP
> install/launch, sandbox paths, picker copy, fd mapping, Preferences persistence,
> multi-window/split/floating/free-window behavior, orientation/resize events,
> safe-area draws, dark-mode and zh_CN resource selection, density-based px-to-vp
> conversion, P2 external subtitle discovery/overlay styling, in-app theme/locale
> switching, external keyboard/pointer/remote shortcuts, and W-A2 media library
> scan/grid/resume plus history/playlists/favorites/search) is compiled and packaged
> only; it has not run on a device. No signing, Huawei account, certificates, release
> workflow, telemetry, background playback or `file_descriptor` device guarantees
> are included.

## Ownership and scope

- All files live under `ohos/**` (HarmonyOS platform shell). Companion Rust crates:
  `crates/lumina-backend-ohos/**` (pure-Rust AVPlayer contract/DTOs/capabilities)
  and `crates/lumina-ohos-bridge/**` (NAPI cdylib).
- The native bridge `.so` is built separately from `crates/lumina-ohos-bridge` and
  copied into `ohos/entry/libs/arm64-v8a/` before local packaging. Binaries,
  `oh_modules/`, `.hvigor/`, `entry/build/`, `local.properties`, and `*.hap` are
  gitignored and must never be committed.
- **Permission scope (P1):** `entry/src/main/module.json5` declares exactly one
  permission, `ohos.permission.INTERNET` (reason string `reason_internet`,
  `usedScene` `EntryAbility`/`inuse`), owner-approved for network URL playback.
  No storage, location, media-library, or background (`KEEP_BACKGROUND_RUNNING` /
  `backgroundModes`) permissions are requested; background audio/AVSession/audio
  focus remain out of scope for P1.
- Resources live under `entry/src/main/resources/`: base English strings/colors in
  `base/element/{string,color}.json`, dark-theme colors in
  `dark/element/color.json`, and OHOS-only Simplified Chinese strings in
  `zh_CN/element/string.json` (plus `locale_probe` used to resolve
  `language=system` to English/Simplified Chinese). P2 theme tokens and P2
  label/control translations live in `common/ThemeTokens.ets` and
  `common/Localization.ets`: Prism catalog stable ids are used wherever the
  shared catalog has them, and OHOS-only additions are explicitly `ohos.*`
  namespaced pending Prism catalog additions via Helm. All P1 and P2 shell UI
  strings are resolved through `common/Localization.ets` so they follow the
  in-app language (`system` resolves through `locale_probe`); P1 entries use
  shared Prism catalog ids where an exact match exists and mirrored
  `ohos.p1.*` local keys otherwise. OS resources remain for module metadata,
  app identity strings (`AppScope/resources/base/element/string.json`) and
  P1/P2 colors.
- App identity (`AppScope/app.json5`): bundle name `io.github.ethanffu.luminaplayer`,
  label `Lumina Player`, version name `0.1.0`, version code `1`. Placeholder icons
  `AppScope/resources/base/media/app_icon.png` and
  `entry/src/main/resources/base/media/icon.png` are generated 216x216 PNGs.

## Structure

```
ohos/
  oh-package.json5                         # modelVersion 5.1.0, name "lumina-ohos", no external deps
  build-profile.json5                      # product default, HarmonyOS, SDK "5.1.0(18)" strings, no signingConfigs
  hvigorfile.ts                            # appTasks
  hvigor/hvigor-config.json5               # modelVersion 5.1.0
  .gitignore
  README.md
  AppScope/
    app.json5
    resources/base/element/string.json
    resources/base/media/app_icon.png
  entry/
    oh-package.json5
    build-profile.json5                    # stageMode, targets default
    hvigorfile.ts                          # hapTasks
    src/main/
      module.json5                         # module entry, EntryAbility, pages, default/tablet/2in1, INTERNET permission only
      resources/
        base/
          element/string.json              # English UI strings (default locale)
          element/color.json               # Light-theme colors
          media/icon.png
          profile/main_pages.json
        dark/element/color.json            # Dark-theme color overrides
        zh_CN/element/string.json          # OHOS-only Simplified Chinese UI strings
      ets/
        common/PlayerSettings.ets          # Preferences wrapper (volume/muted/speed/repeat/last URL), failure-tolerant
        common/Localization.ets            # P1/P2 Prism i18n ids + ohos.* local keys (English + 简体中文)
        common/ThemeTokens.ets             # P2 Prism accent/surface token values
        entryability/EntryAbility.ets      # dirs + bridge.init, main window size listener, lifecycle hooks, bridge.shutdown
        pages/Index.ets                    # Adaptive GridRow/GridCol P1/P2 player UI, URL/local open, queue, tracks, subtitles, theme/locale, shortcuts, exemptions, W-A2 content browser
        avplayer/AvPlayerHost.ets          # AVPlayer lifecycle, callbacks, track discovery/selection, sequential op execution
        types/lumina_ohos_bridge.d.ts      # hand-written ArkTS declaration for liblumina_ohos_bridge.so
```

`entry/libs/arm64-v8a/liblumina_ohos_bridge.so` is the expected packaged native
artifact location (directory ignored by git).

## P1 basic playback loop (implemented in source)

### Local media and URL sources

- **Open local media**: `picker.DocumentViewPicker` selects a file, which is
  copied into `${filesDir}/media/<timestamp>_<sanitized-name>` using
  `fileIo.openSync`/`copyFileSync` (URI opened directly, with `fileUri.FileUri`
  path fallback), then dispatched as `open_source {local_path}`. **Add to queue**
  dispatches `enqueue_sources` with the copied sandbox path instead of replacing
  the queue.
- **URL sources**: the UI has a media URL input plus **Open URL** / **Add URL**.
  Supported schemes are `file://`, `http://` and `https://` (other schemes are
  rejected with an inline notice before dispatch). `http`/`https` are gated on
  `capabilities().supports_network` (and the approved `INTERNET` permission) in
  both the ArkTS validator and the Rust bridge/backend validation; when the
  capability is disabled the UI shows a clear network-unavailable notice and
  rejects network URLs. `open_url {url, enqueue}` routes to
  `PlaybackController::open_url`; the backend validates source URIs with
  `ohos:`-prefixed errors and rejects unsupported schemes. `supports_network` is
  `true` because the URL path is wired end-to-end; on-device HTTP(S) AVPlayer
  behavior remains UNVERIFIED.
- **File descriptor source**: the backend contract still accepts
  `{"file_descriptor":{"fd":n,"display_name":"..."}}` and `AvPlayerHost` maps it to
  `AVPlayer.fdSrc` (offset 0, length from `fileIo.statSync` when available), but
  this mapping remains device-unverified and is not exposed by the picker UI.

### Transport, display, errors and notices

- Controls: Open/Add local, Play, Pause, Play/Pause toggle, Stop, Seek -10s/+10s,
  seek `Slider` (0..duration, dispatch on drag end/click), Volume -/+ (10% steps),
  Mute, and Speed cycle over `0.5 / 1.0 / 1.25 / 1.5 / 2.0` (matching
  `media.PlaybackSpeed` values mapped by `AvPlayerHost`).
- Status line shows localized status, buffering text/percent, position/duration
  (`MM:SS` / `HH:MM:SS`), volume/muted, and speed. OSD/notice events, snapshot
  `last_error`, and action exceptions are shown in the message line/toast without
  crashing; errors are also logged with `hilog`.

### Playlist queue

- Snapshot playlist state (`items`, `cursor`, `repeat`) drives the queue list and
  count. Each item shows title/duration and a now-playing badge; per-item **Play**
  dispatches `play_index`, **Remove** dispatches `remove_playlist_item`, and queue
  buttons dispatch `previous_track`, `next_track`, `cycle_repeat_mode` and
  `clear_playlist`. **Add to queue** / **Add URL** append via `enqueue_sources` /
  `open_url {enqueue:true}`. Repeat/shuffle modes are the core
  `RepeatMode` values `off`, `repeat_one`, `repeat_all`, `shuffle`.
- On startup the UI dispatches `restore_saved_queue`, restoring the queue
  persisted by `lumina-core`'s SQLite storage without auto-playing; the selected
  item is shown from the snapshot. Core also persists the queue on
  open/enqueue/remove/clear/shutdown.

### Capability-gated audio/subtitle track selection

- `Index.ets` loads `capabilities()` at startup into typed state:
  `supports_network`, `supports_track_select` (and logs the full JSON). Track
  buttons are enabled only when `supports_track_select` is true and the snapshot
  reports at least one track; otherwise they are disabled with an explanatory
  notice (`msg_tracks_unsupported` / `msg_no_tracks`), and clicking the disabled
  action path also surfaces the same notice. Audio/subtitle labels show the active
  track (title/language/codec or fallback `Track #id`) or Default/Off.
- End-to-end wiring: `AvPlayerHost` calls `getTrackDescription()` and
  `getSelectedTracks()` after `prepared`, builds `TrackInfo` arrays (`id` =
  `MD_KEY_TRACK_INDEX`, `track_type`, title/language/codec, `selected`) and emits
  `{"type":"tracks","audio":[...],"subtitle":[...]}`; the bridge translates it to
  `PlaybackEvent::TracksUpdated`, so the core snapshot carries
  `audio_tracks`/`subtitle_tracks`/`active_*_track`. `cycle_audio_track`,
  `cycle_subtitle_track`, `set_audio_track {track_id}` and
  `set_subtitle_track {track_id}` route through core
  `set_audio_track`/`set_subtitle_track` to `PlaybackCommand::SetAudioTrack` /
  `SetSubtitleTrack`, producing `select_audio_track` / `select_subtitle_track`
  AVPlayer ops; the host calls `selectTrack(id)` or `deselectTrack(...)` for the
  selected track and re-emits a refreshed `tracks` event. Capability flags are
  honest: `supports_track_select` is `true` because this end-to-end path exists;
  actual on-device track switching is UNVERIFIED.

### Fullscreen, orientation, adaptive layout, safe areas and viewport

- `entry/src/main/module.json5` declares `deviceTypes: ["default", "tablet", "2in1"]`.
  The API 18 local modulecheck schema enum is `default, tablet, tv, wearable, car, 2in1`;
  `default` replaces legacy `phone` and covers phone form factors.
- The entry ability declares `orientation: "auto_rotation"` and
  `supportWindowMode: ["fullscreen", "split", "floating"]`, with free-window bounds
  `minWindowWidth: 320`, `minWindowHeight: 320`, `maxWindowWidth: 3840`,
  `maxWindowHeight: 2400` (vp). Schema validation passes; window-manager
  enforcement is device-unverified.
- `pages/Index.ets` root is a `Scroll` containing a 12-column `GridRow`/`GridCol`
  layout; `onAreaChange` computes root width/height in vp and switches at `720vp`
  between stacked full-width (`span: 12`) and a 7/5 two-pane layout (`span: 7`
  media pane, `span: 5` controls/queue pane). The `XComponent` uses
  `width('100%')` + `aspectRatio(16 / 9)`. Backgrounds extend into system safe
  areas via `expandSafeArea([SafeAreaType.SYSTEM], [TOP, BOTTOM])` while content
  keeps padding.
- **Fullscreen toggle** uses API 18 window APIs: `window.getLastWindow(context)`,
  `setWindowLayoutFullScreen(true/false)` and `setWindowSystemBarEnable([] / ["status","navigation"])`.
  **Rotate** cycles `setPreferredOrientation` through `AUTO_ROTATION` →
  `LANDSCAPE` → `PORTRAIT` and updates the localized orientation label. Errors
  are caught and surfaced as notices. Window size/orientation changes continue to
  flow through `EntryAbility`'s `windowSizeChange` listener and `onAreaChange` to
  `resize_viewport`; `XComponent` surface callbacks re-bind `surfaceId` and report
  `set_surface` to the bridge.
- P1/P2 UI strings are resolved through `common/Localization.ets` so they
  follow the in-app language (with `system` resolved via `locale_probe`); P1
  colors still come from OHOS resources (base/dark/`zh_CN`) under OS appearance
  selection, P2 theme accents use exact Prism token ARGB values, labels/controls
  use Prism catalog stable ids where available (with documented `ohos.*` local
  additions), and in-app appearance/locale overrides persist through the
  bridge. The shared `lumina-ui` catalog/token assets remain Prism-owned.

### Settings persistence

- `common/PlayerSettings.ets` wraps HarmonyOS Preferences (`@kit.ArkData`,
  `getPreferencesSync`/`putSync`/`flushSync`, store name `lumina_player_settings`)
  and persists `volume`, `muted`, `speed`, `repeat` mode and `last_url`. Every
  load/save is wrapped in try/catch; failures log a warning and fall back to
  in-memory defaults without crashing.
- On `aboutToAppear` the UI loads preferences, seeds the URL input from
  `last_url`, and dispatches `set_volume`, `set_muted`, `set_speed` and (when valid)
  `set_repeat_mode` quietly before refreshing the snapshot. `AvPlayerHost` stores
  the desired volume/mute/speed even before a player exists and applies them on
  load/prepare, so restored settings work for the first playback. User control
  handlers and `aboutToDisappear` save the current preferences.
- P2 appearance (language/theme/accent/HUD) and external subtitle styling are
  persisted through the shared `lumina-core` `Config`/`AppearanceConfig` in the
  bridge-injected `<filesDir>/lumina/config/config.toml` via `update_appearance`
  and `set_subtitle_style`; the shell reloads both from `snapshot()` on startup.

## P2 core experience (implemented in source, device-unverified)

### External subtitle discovery and basic styling

- **Discovery**: `discover_external_subtitles {media_path}` validates an absolute
  sandbox path or local `file://` URI (rejecting relative paths and `..` traversal)
  and reuses `lumina_core::playlist::discover_external_subtitles` for exact and
  fuzzy/language sidecars (`.srt`, `.vtt`, `.ass`, `.ssa`). The backend caches
  candidates (`uri`, `display_name`, `language`, `format`, `size_bytes`,
  `match_score`, deterministic sidecar order, preferred-language score boost),
  emits a `subtitles_discovered` bridge event, and projects them in
  `snapshot().subtitle_candidates`. Only `.srt`/`.vtt`/`.ass`/`.ssa` sidecars
  accepted by the shared parser are listed/loaded (MicroDVD `.sub` is rejected
  consistently by bridge validation, backend registration and the picker).
  Network URIs and file descriptors have no scannable directory and return an
  empty candidate list instead of failing. The shell auto-discovers sidecars
  after local `open_source`/`open_url` and auto-loads the first candidate when
  the persisted shared `SubtitleConfig::auto_load` (projected additively as
  `snapshot().subtitle_auto_load`) is true. The subtitle panel now exposes an
  auto-load toggle backed by `set_subtitle_auto_load {auto_load}` (shared
  `SubtitleConfig::auto_load` persisted via `config.toml`), gated on the
  `subtitleDiscoverySupported` capability and disabled with the section's
  unavailable explanation when discovery is unsupported.
  The picker copies explicit subtitle files into `<filesDir>/subtitles/` and
  loads them by path (files copied by the document picker into `media/` lose
  sidecar adjacency); unsupported picker extensions show a dedicated localized
  format error instead of a discovery hint.
- **Parsing and selection**: `add_external_subtitle {path}` registers a synthetic
  external track (`EXTERNAL_SUBTITLE_TRACK_ID_BASE = 1_000_000`), deselects the
  native AVPlayer embedded subtitle track, and publishes `TracksUpdated` with the
  external track (`external: true` + `external_filename`). The shared
  `PlaybackController` parses the selected sidecar through `lumina-core`
  (`parse_srt`/`parse_vtt`/`parse_ass`/encoding auto-detection), owns the loaded
  document and active-cue lookup, and exposes the active cue in
  `snapshot().active_subtitle_cue` plus `subtitle_cue_changed` events.
- **Basic styling**: `set_subtitle_style` accepts either a canonical preset
  (`default`/`large`/`high_contrast`) or a platform-neutral `SubtitleStyle`
  (`font_scale_percent` 50..=250 to match shared config clamping,
  `text_color_rgb`, `background_opacity_percent`, `outline_enabled`, additive
  `outline_size`/`outline_color_rgb`, `bold`, `italic`, `alignment`,
  `vertical_margin_percent`) mirrored from the merged mobile contract. It maps
  onto shared `SubtitleConfig` (scale, pos, color, border_size/color, bg_opacity,
  bold) and persists via `PlaybackController::update_config` to `config.toml`.
  `set_subtitle_visibility`,
  `set_subtitle_delay` and `set_subtitle_codepage` route to core config/state and
  reload the parsed document; the backend advertises
  `external_subtitles`/`subtitle_style`/`subtitle_visibility`/`subtitle_delay`/
  `subtitle_codepage` in `playbackCapabilities`/`uiCapabilities` and accepts those
  commands without warnings.
- **ArkTS overlay**: `Index.ets` stacks the video `XComponent` with an ArkUI
  `Text` overlay rendering `active_subtitle_cue.text` at the configured font
  scale, vertical position, color, outline size/color (border approximation),
  background opacity and bold weight. The subtitle panel lists discovered
  candidates with format/language/score, supports manual discovery, sidecar
  picker import, visibility toggle and a live style editor (scale/position/color/
  outline/background opacity/bold) persisted through the bridge.
- **Honest AVPlayer limits**: AVPlayer cannot apply custom external-subtitle
  styling or parse sidecars itself. Embedded/muxed subtitle tracks continue to
  render with the system AVPlayer renderer and cannot be styled, outlined or
  hidden by this app (deselecting the embedded track is the only native control);
  the ArkUI overlay styles/positions external sidecar cues only. Text outline is
  approximated with ArkUI text border (no glyph outline/shadow engine), ASS
  overrides/italic styling are not rendered, font families fall back to the
  system CJK font, and bilingual/secondary subtitles, subtitle cue seeking, online
  subtitle search/download and codepage UI remain P3/absent. On-device rendering,
  CJK font metrics, alpha color strings, overlay hit-testing and embedded-track
  behavior are UNVERIFIED.

### Media library, history, playlists, favorites and search (W-A2)

- **Bridge actions and persistence**: `lumina-backend-ohos::content` adds serde
  DTOs and action validation/execution for the P2 content groups, and
  `lumina-ohos-bridge` projects the resulting content snapshot from the shared
  `PlaybackController`/`LibraryDb`. Every write goes through the shared
  `lumina-core` SQLite `LibraryDb` opened at the bridge-injected `AppPaths`
  data directory (`<filesDir>/lumina/data/library.db`), so folders, indexed
  items, history/resume positions, saved playlists, favorites, tags and smart
  playlists survive process restarts. The bridge keeps only transient query
  state (library filter/sort, history limit, favorites query, global-search
  query) and the latest scan progress view.
  - Library actions: `list_library_folders`, `add_library_folder {path}`,
    `remove_library_folder {id}`, `scan_library_folder {folder_id?|path?}`
    (exactly one target), `apply_library_scan {folder_id, items}`,
    `set_library_filter {filter}`, `play_library`, `enqueue_library`,
    `play_library_item {uri}`, `enqueue_library_item {uri}`,
    `add_media_tag {uri, tag}` and `remove_media_tag {uri, tag}`.
  - History actions: `list_history`, `query_history {limit?}`,
    `delete_history {uri}`, `clear_history`, `play_history {uri}` and
    `enqueue_history {uri}`.
  - Saved playlist actions: `list_saved_playlists`,
    `create_saved_playlist {name}`, `rename_saved_playlist {id, name}`,
    `delete_saved_playlist {id}`, `add_current_to_saved_playlist {playlist_id}`,
    `save_queue_as_playlist {name, overwrite?}`,
    `remove_saved_playlist_item {playlist_id, position}`,
    `play_saved_playlist {playlist_id, position?}`,
    `enqueue_saved_playlist {playlist_id}`, `import_m3u {path, enqueue?}` and
    `export_m3u {path}`.
  - Favorites/search/smart actions: `toggle_favorite {uri, title?, media_kind?}`,
    `toggle_current_favorite`, `remove_favorite {uri}`, `query_favorites {query}`,
    `play_favorites {query?}`, `enqueue_favorites {query?}`, `global_search {query}`,
    `play_smart_playlist {kind}`, `enqueue_smart_playlist {kind}`,
    `create_custom_smart_playlist {draft}`, `update_custom_smart_playlist {id, draft}`,
    `delete_custom_smart_playlist {id}`, `play_custom_smart_playlist {id}` and
    `enqueue_custom_smart_playlist {id}`.
  - Sandbox path inputs accept only absolute local paths or `file://` URIs
    without `..` traversal (`resolve_sandbox_path`); actions are validated
    before controller dispatch and gated on the active canonical parity flags
    (`library_scan`/`library_resume`, `history`, `playlists`, `favorites`,
    `search`), returning `invalid_action:` errors for undeclared groups,
    malformed paths, empty/reserved playlist names, empty tags, non-M3U paths
    or capability-disabled network sources. Invalid scan targets and folder
    sync errors degrade with a `LibraryScanFailed` OSD/event and a `failed`
    scan snapshot instead of panicking.
- **Library scan contract**: `scan_library_folder` resolves one registered
  folder id or a local sandbox folder path (adding an existing path as a
  monitored folder without duplicating it), loads the folder's shared
  `ExistingMediaFingerprint` map, calls
  `lumina_core::library::scan_library_folder`, and synchronizes the result via
  `PlaybackController::apply_library_scan`/`LibraryDb::sync_folder_items`.
  Scans are synchronous and bounded by the shared scanner limits: recursion
  depth 16, hidden files/directories and non-media extensions skipped, symlink
  cycles/dangling links guarded, audio metadata/CUE parsed offline, and video
  duration/dimensions left for controller metadata backfill from playback.
  `apply_library_scan` lets a host apply already-scanned items for a known
  folder id; an empty list prunes that folder's memberships. `library_scan`
  snapshot fields use the shared mobile-core `LibraryScanStatus` ids (`idle`,
  `running`, `paused`, `completed`, `failed`, `cancelled`) plus counters and
  `progress_percent`; `total_files`/`scanned_files`/`imported_entries` count
  imported indexed items (the shared scanner does not expose a separate
  skipped-file counter, so `skipped_files` stays `0`).
- **Library snapshot and thumbnails**: content snapshot fields are flattened at
  the top level of `snapshot()` in snake_case: `library_filter`
  (`kind`, `query`, `sort`, `watched`, `tag`, `limit`; default limit `500`,
  clamped to `5000`), `library_folders`, `library_items`,
  `library_item_match_count`, `library_scan`, `history_limit` (default `200`,
  max `2000`), `history`, `continue_watching`, `saved_playlists`,
  `favorites_query`, `favorites`, `media_tags`, `all_tags`,
  `global_search_query`, `global_search`, `smart_playlists`,
  `custom_smart_playlists` and `is_favorite`. Each library item includes
  `tags`, `favorite`, `resume {position_secs, duration_secs, progress_percent,
  resumable, updated_at, watched}`, `thumbnail {width, height,
  bucket_width_secs, available}` and `probe {duration_secs, video_width,
  video_height, metadata_empty}`. Projections are bounded: the favorites list
  uses `MAX_FAVORITES_PROJECTION` (500; `play_favorites` still plays every
  stored favorite through the controller), saved playlists cap at
  `MAX_SAVED_PLAYLISTS_PROJECTION` (200) with
  `MAX_SAVED_PLAYLIST_ITEMS_PROJECTION` (500) items each, custom smart
  playlists cap at `MAX_CUSTOM_SMART_PLAYLISTS_PROJECTION` (100), and distinct
  tag chips cap at `MAX_TAGS_PROJECTION` (200); per-item favorite/tag/resume/
  watched lookups use bounded point queries instead of unbounded full-table
  scans. `ContentSnapshotCache` caches the content projection and the NAPI
  bridge invalidates it only on dispatch or content-changing events/tags
  (`library_changed`, `history_changed`, `saved_playlists_changed`,
  `favorites_changed`), so the 250 ms UI snapshot poll does not rerun SQLite
  content queries on every tick. Thumbnail dimensions/time-bucket width use the
  shared `lumina-mobile-core::media::thumbnail::{thumbnail_dimensions,
  thumbnail_bucket_width}` helpers and probe status uses
  `media::probe::VideoProbeMetadata`; actual video frame extraction is not
  implemented in the pure-Rust bridge, so `thumbnail.available` is always
  `false` and the ArkTS grid renders a contract-sized placeholder tile with
  kind/duration/progress rather than claiming a rendered image. Device
  thumbnail rendering remains UNVERIFIED/absent.
- **Resume and history rules**: resume decisions reuse the shared
  `lumina_core::resume_decision` rule (ignore the first 5 seconds and the last
  10 seconds of a known duration). `library_items[].resume.resumable`,
  `history[].resumable` and the progress bars reflect that rule;
  `continue_watching` projects `recent_in_progress(4)` newest-first (matching
  the Linux Welcome shelf cap of four cards). `play_library_item`,
  `play_history`, `play_saved_playlist`, `play_favorites` and smart-playlist
  play actions route through the shared controller, which resumes saved
  positions and persists progress/history/track selections automatically
  (ignoring the first 5 s/last 10 s). `clear_history`/`delete_history` and
  saved-playlist operations persist in SQLite across restarts; favorites,
  tags and global search reuse the shared `LibraryDb` tables and merged
  `PlaybackController::global_search` results (`queue`, `library`, `favorite`,
  `history`, `saved_playlist`), projecting Prism catalog category key ids
  (`GlobalSearchQueue`/`GlobalSearchLibrary`/`GlobalSearchFavorites`/
  `GlobalSearchHistory`/`GlobalSearchSaved`). M3U import/export uses the shared
  decoder/atomic writer (UTF-8/UTF-16/GBK imports, CUE ranges, parent directory
  creation) inside the injected sandbox. **M3U relative-entry resolution:**
  `pickAndImportM3u` copies the picked playlist file into
  `${filesDir}/playlists/` (so the sandbox owns the file) and derives the
  original source directory from the picked URI via `sourceDirectoryForUri`,
  sending it as the optional `base_dir` field on `import_m3u
  {path, enqueue?, base_dir?}`. The bridge validates `base_dir` as an absolute
  sandbox path/`file://` URI and resolves relative playlist entries against
  `base_dir` (falling back to the playlist file's parent directory only when
  `base_dir` is omitted), so entries resolve to the original source directory
  rather than always the copied `${filesDir}/playlists/` parent. Absolute paths,
  `file://` and network URIs work directly. Deriving the base directory from
  picker URIs and accessing sibling media in the original directory remain
  device-UNVERIFIED.
  The shell also adds queue sort/reverse/deduplicate/reorder controls
  (`sort_queue`, `reverse_queue`, `deduplicate_queue`, `move_playlist_item`),
  OSD feedback localization via additive `message_key`/`message_args` (Prism
  `Osd*` catalog ids), and success messages that inspect dispatched events /
  scan status before overwriting failure OSDs (export no longer emits an extra
  English Notice toast).
- **ArkTS content browser**: `Index.ets` adds a content section under the
  player controls with Library / History / Saved / Favorites / Search tabs,
  plus queue sort/reverse/deduplicate and per-item move-up/move-down controls
  in the queue section. Each tab is gated only by normalized canonical
  `parityFeatures` (legacy `p2Capabilities` aliases are converted only when the
  canonical feature list is empty, so canonical precedence is honored) and
  shows the unavailable explanation when disabled; cross-group handlers such as
  favorite/search Play/Enqueue check every required group flag before
  dispatching `play_library_item`/`enqueue_library_item`/playlist actions.
  Library offers picker import copied into `${filesDir}/library` followed by
  `scan_library_folder`, rescan-all/rescan/remove per folder, grid/list toggle
  (3 columns on wide layouts, 2 on phone), search/kind/watched/sort/tag
  filters, matched count, Play All/Enqueue All, current-media favorite toggle,
  tag add and tag removal, contract-dimension thumbnail placeholder cards with
  progress/resume text, and per-item Play/Enqueue/Favorite actions. History
  shows Clear History with a two-step confirm arm, a Continue Watching
  subsection, progress/resume detail, and Play/Enqueue/Remove per entry. Saved
  provides playlist name create/rename, Save Queue with an explicit overwrite
  toggle, M3U import/export, built-in/custom smart-playlist Play/Enqueue, a
  custom smart-playlist create/edit/delete editor (name, query, tags, media
  kind, watched/resume state, sort and limit), playlist Play/Enqueue/Add
  Current/Rename/Delete and item Play/Remove. Favorites provides current-media
  toggle, search/clear, Play All/Enqueue All, and per-entry Play/Enqueue/Remove.
  Search merges all categories with localized Prism category labels and
  Play/Enqueue (saved-playlist hits route to playlist actions). Import/export
  and smart-playlist save flows inspect returned events (including localized
  OSD error keys) and only show success messages when no error/failed status was
  produced. All mutable `ForEach` projections use composite key helpers
  (`libraryFolderKey`, `libraryItemKey`, `historyEntryKey`,
  `smartPlaylistKey`, `customSmartPlaylistKey`, `savedPlaylistKey`,
  `savedPlaylistItemKey`, `favoriteKey`, `globalSearchHitKey`) that include
  displayed mutable fields (counts, favorite, tags, resume/progress, thumbnail,
  probe, updated_at, items) so ArkUI re-renders after edits/deletes. New
  `TextInput` controls (including the smart-playlist editor) set
  `textInputFocused` on focus/blur and picker flows set `pickerActive`,
  preserving the existing shortcut focus guard; all new UI strings use Prism
  catalog ids (including the shared W-A2 keys merged via Prism PR #149) or
  explicit `ohos.*` local keys (see the requests below), and surfaces use the
  existing Prism accent/surface helpers rather than divergent colors. OSD
  events with additive `message_key`/`message_args` localize content/queue
  feedback in English and `简体中文`.

### In-app theme and locale switching

- `update_appearance {language?, theme_mode?, accent_color?, hud_opacity?,
  hud_auto_hide_secs?}` patches and persists the shared `lumina-core`
  `AppearanceConfig` (`system`/`en`/`zh_cn`, `system`/`dark`/`light`, six
  accent palettes `sky`/`violet`/`emerald`/`amber`/`rose`/`coral`, HUD
  clamping), and `snapshot().appearance` reports the persisted values on startup
  and after every change. P2 parity flags `themes`/`locale` and the legacy
  `p2Capabilities.themesLocale` alias are declared true only because this path
  exists.
- `common/ThemeTokens.ets` matches the Prism shared `theme_tokens.tsv` accent
  token ids using exact ARGB values (`accent.<name>.base/solid/solid_hover/
  soft_bg/border`, including solid alpha `0xE6` and soft/border `0x38`/`0x8C`;
  sky `softBg` is `#3860B1FB`). Explicit Dark/Light surfaces use OHOS overrides:
  `DARK_SURFACE.card` is the exact `surface.dark.menu_bg` ARGB token
  (`#D9121217`) and `LIGHT_SURFACE.card` is a documented opaque `#FFFFFF` override
  (Prism light menu token is a translucent HUD surface); `language=system`
  uses OS resources for P1 colors and resolves in-app strings through the
  `locale_probe` OHOS resource (`base=en`, `zh_CN=zh_cn`).
  `common/Localization.ets` uses Prism shared i18n catalog stable ids for every
  key that exists there (for example `P2ThemeLocale`, `P2SubtitleDiscovery`,
  `P2KeyboardShortcuts`, `ActionPlayPause`, `AccentViolet`,
  `SettingsSubtitleScale`, `SettingsAutoLoadSubs`, `On`/`Off`, P1 shell ids
  such as `Play`/`Pause`/`CtxFullscreen`/`StatusPlaying`, and the `Exempt*`
  degrade keys) with matching English and `简体中文` values. OHOS-only additions
  not yet in the Prism catalog are explicitly namespaced `ohos.*`: the P1 shell
  resource strings mirror `base`/`zh_CN` `string.json` as `ohos.p1.*` keys
  (verified by host tests for EN/zh parity), plus the existing P2 local keys
  (subtitle use/active/apply/unsupported-format, shortcuts show/hide,
  focus-next, platform limitations, and queue move-up/move-down) pending a
  Prism catalog addition via Helm. The W-A2 generic content keys (`Remove`,
  `Delete`, `AddCurrent`, `ImportMedia`, `ImportComplete`, `ImportFailed`,
  `ScanFailed`, `NoCurrentMedia`, `UnsupportedM3u`, `PlaylistImportFailed`)
  were merged in Prism PR #149 and are now consumed by their shared catalog
  ids. Switching language updates all P1 and P2 shell labels/controls (the
  shell no longer reads OS-locale `app.string.*` resources except
  `locale_probe` for `system`). Adaptive phone/tablet/2-in-1 layout, safe areas
  and fullscreen/orientation behavior are unchanged. Live visual contrast, font
  metrics, OS dark/light resource recomposition and immediate locale refresh
  remain device-UNVERIFIED.

### Keyboard, pointer and remote shortcuts

- The bridge exposes 18 discoverable shortcut definitions in
  `snapshot().shortcuts` (`id`, `chord`, `action`, Prism `label_key` or a
  documented `ohos.*` local key) and a `shortcut {id}` action that maps
  controller shortcuts to `PlaybackController` operations: play/pause, seek
  ±5s (matching Prism `ActionSeekBackward`/`ActionSeekForward` labels), volume
  ±10, mute, speed ±0.25/reset, next/previous, cycle subtitle/audio and toggle
  subtitle visibility. Window/navigation shortcut ids (`toggle_fullscreen`,
  `exit_fullscreen`, `rotate_orientation`, `focus_next`) are validated by the
  bridge and executed by the ArkTS shell; unknown ids fail with
  `invalid_action:`. Modifier-dependent chords (shift+space/left/right/r/tab,
  stop, large seek, cycle repeat, previous focus) are intentionally not
  advertised because ArkTS key events are consumed without modifier-state
  resolution; every advertised id has a direct shell mapping and a synced
  fallback row locked by a host contract test.
- `Index.ets` root handles ArkUI `onKeyEvent` (`KeyType.Down`) for external
  keyboards and remotes using key text plus numeric key-code fallbacks: Space/
  Enter/media-play → play/pause; arrows/D-pad Left/Right/Up/Down → seek ±5s/
  volume ±10; M mute; F fullscreen; Escape/Back exits transient help or
  fullscreen; R orientation; N/P next/previous; V/U/A subtitle/visibility/audio;
  [ ] speed; Backspace speed reset; Tab cycles focus across primary controls via
  `UIContext.getFocusController().requestFocus`. Recognized keys call
  `event.stopPropagation()` so they are consumed; shortcuts are ignored while a
  URL/color `TextInput` is focused (`onFocus`/`onBlur` tracking) or while the
  document picker is active. Existing buttons and seek slider remain pointer
  controls. The Shortcuts panel lists all definitions (tap a row to invoke it)
  and can be collapsed; state is mirrored from the bridge when present with a
  synced local fallback list so old bridges still show help. Exact HarmonyOS key
  codes/keyText values for third-party keyboards, TV/remote D-pads, media keys,
  focus traversal, root-vs-input focus bubbling, IME/TextInput isolation and
  pointer/trackpad gestures are device-UNVERIFIED; the app only consumes ArkUI
  key events (no raw key injection or system media-key privilege).

### Capability honesty and exemption degradation

- Additive capability metadata is emitted by `capabilities()`, `init` and
  `health` while preserving every existing top-level platform field and type:
  `parityCapabilities.features` carries the canonical 35 shared
  `lumina_core::ParityFeature` snake_case ids (OHOS declares only
  `subtitle_discovery`, `subtitle_basic_styling`, `library_scan`,
  `library_resume`, `history`, `playlists`, `favorites`, `search`, `themes`,
  `locale`, `shortcuts`; unknown/future strings are preserved on parse),
  `p2Capabilities` carries the six legacy camelCase aliases derived from those
  flags, `platformCapabilities` reports `externalFfmpeg=false`/`externalYtdlp=false`
  for the mobile sandbox, and `exemptions` carries the three fixed owner-approved
  deny flags (`glslShadersMpvFilters`, `ytdlpStreamResolution`,
  `ffmpegCliDependentFeatures`) always with `supported:false`, fixed English
  reason and camelCase `reasonKey`; any incoming `supported:true` is coerced back
  to false. `uiCapabilities` keeps its snake_case shape and now advertises the
  implemented subtitle features plus `unknown_features` preservation and safe
  defaults when fields are missing. W-A2 adds the implemented P2 content
  flags `library_scan`, `library_resume`, `history`, `playlists`, `favorites`
  and `search` so `p2Capabilities.mediaLibrary` and
  `p2Capabilities.historyPlaylistsFavoritesSearch` derive `true` through the
  shared `UiP2PlatformCapabilities` conjunction mapping; background audio,
  mini player, media session and all P3 flags stay absent/false, platform
  tool helpers stay false and owner-approved exemptions stay denied. Host
  contract tests lock both the canonical 35-flag ordering and legacy aliases.
- `Index.ets` consumes `uiCapabilities.features`/`unknown_features`,
  `parityCapabilities.features`, `p2Capabilities`, `platformCapabilities` and
  `exemptions` instead of only `supports_network`/`supports_track_select`
  (with conservative legacy fallbacks for old payloads): network and track gating
  use the feature ids; subtitle discovery/styling, theme/locale and shortcut
  controls disable with an explanation when their flags are absent; W-A2
  library/history/playlist/favorite/search controls derive flags only from the
  normalized canonical parity list (legacy P2 aliases are converted only when
  the canonical list is empty), cross-group actions require all involved group
  flags, and disabled controls show an explanation; exemption claims are logged
  and kept denied.
- Exempt items are never hidden by absence: the shell always renders a
  `Platform limitations` panel with disabled controls and Prism degrade
  explanation key ids (`ExemptShadersTitle/Unavailable/Hint`,
  `ExemptDebandUnavailable`, `ExemptInterpolationUnavailable`,
  `ExemptMpvFiltersUnavailable`, `ExemptYtdlpTitle/Unavailable/Hint`,
  `ExemptFfmpegTitle/Unavailable/Hint`, `ExemptClipExportUnavailable`,
  `ExemptContactSheetUnavailable`, `ExemptSubtitleBurnInUnavailable`,
  `ExemptTranscriptExtractionUnavailable`, `ExemptDisabledNote`), while direct
  HTTP(S)/HLS URL open remains available. Backend commands that remain
  unimplemented degrade with a single `ohos:` warning/no-op or explicit
  `CoreError::Backend` (never silent success, never panic); supported subtitle/
  appearance commands are explicitly handled.
- **Shared-contract consumption**: this branch is based on current main, where
  the root workspace dependency edge to `lumina-mobile-core` has landed
  (Compass/Keel edge commit); the OHOS crates consume
  `UiParityCapabilities`/`UiParityFeature`/`UiP2PlatformCapabilities`/
  `UiExemptFeature`/`UiMobileCapabilitiesWire`/`UiMobileShell` and the shared
  wire-key/name helpers for canonical parity ordering, unknown feature
  preservation, legacy P2 alias derivation, fixed exemption reasons/keys and
  OHOS explain-policy degradation tests. Subtitle and W-A2 content
  snapshot/action DTOs remain serde projections in `lumina-backend-ohos`
  because the shared mobile models are serde-free pure data (the library
  content projection also uses `LibraryScanStatus`/`LibraryScanProgress`,
  `VideoProbeMetadata` and thumbnail helpers, and the overlay needs the additive
  `outline_size` field); their enum identifiers/preset values are locked to the
  mobile-core models by unit tests. Prism token/catalog ids are consumed as data from the
  shared TSV assets (mirrored in `ThemeTokens.ets`/`Localization.ets`; only
  `ohos.*`-namespaced local additions are outside the shared catalog) and no
  shared UI files are modified. This PR edits no root manifest, `Cargo.lock`,
  shared crate, workflow or shared doc.

## Multi-form declarations and adaptive layout

See the fullscreen/orientation/adaptive section above. The shell keeps the P1
baseline responsive layout, resource qualifiers (`base`, `dark`, `zh_CN`) and
720vp `GridRow`/`GridCol` breakpoint. Real notch/status/navigation-bar handling,
split/floating/free-window resize, rotation surface rebinding and density
conversion are device-unverified.

## Toolchain and build (unsigned HAP)

Toolchain used: Huawei Command Line Tools 5.1.0.840, SDK 5.1.0.125 (API 18), hvigor
5.18.5, ohpm 5.1.3, JRE 21 from the local HarmonyOS toolchain.

```bash
source ~/.local/opt/harmonyos/ohos-env.sh

# Optional: copy the Rust bridge artifact if the bridge build has produced it
mkdir -p ohos/entry/libs/arm64-v8a
cp /path/to/liblumina_ohos_bridge.so ohos/entry/libs/arm64-v8a/

cd ohos
ohpm install --all
hvigorw assembleHap --mode module -p product=default -p buildMode=debug --no-daemon
```

Expected outputs and logs:

- `ohos/entry/build/default/outputs/default/entry-default-unsigned.hap`
- `WARN: No signingConfig found for product default` (expected for an unsigned HAP;
  no `signingConfigs` are configured)
- `unzip -l entry/build/default/outputs/default/entry-default-unsigned.hap` contains
  `module.json`, `resources.index`, `ets/modules.abc`, `resources/...`, and (when
  copied) `libs/arm64-v8a/liblumina_ohos_bridge.so`.
- The packaged `module.json` contains `requestPermissions` with only
  `ohos.permission.INTERNET` (`reason: "$string:reason_internet"`,
  `usedScene.abilities: ["EntryAbility"]`, `when: "inuse"`),
  `deviceTypes: ["default","tablet","2in1"]`, `orientation: "auto_rotation"`, and
  `supportWindowMode: ["fullscreen","split","floating"]`.

Notes:

- `ohos/build-profile.json5` uses SDK version strings `"5.1.0(18)"` for
  `compileSdkVersion`, `compatibleSdkVersion`, and `targetSdkVersion` with
  `runtimeOS: "HarmonyOS"`; `modelVersion` is `"5.1.0"` in the root `oh-package.json5`
  and `hvigor/hvigor-config.json5`.
- `ohos/entry/oh-package.json5` uses module package version `1.0.0` because hvigor's
  SemVer check rejects a `0.x` module version; the app version remains `0.1.0` via
  `AppScope/app.json5`.
- Each `.ets` file importing `liblumina_ohos_bridge.so` has a triple-slash reference
  (`/// <reference path="../types/lumina_ohos_bridge.d.ts" />`) so the ambient module
  declaration is included in the ArkTS program and enforces the typed bridge contract.
- The build only compiles/package this module; it does not compile `crates/**` or edit
  shared manifests.

### Verification commands

From the repository worktree (use a target directory outside `/tmp` if tmpfs is small):

```bash
source ~/.local/opt/harmonyos/ohos-env.sh
export CARGO_TARGET_DIR="$PWD/target-verify"

cargo fmt --all -- --check
cargo clippy -p lumina-backend-ohos -p lumina-ohos-bridge --all-targets -- -D warnings
cargo test -p lumina-backend-ohos
cargo check -p lumina-ohos-bridge
cargo check --locked --target aarch64-unknown-linux-ohos -p lumina-core -p lumina-backend-ohos -p lumina-ohos-bridge
cargo build --locked -p lumina-ohos-bridge --target aarch64-unknown-linux-ohos --release

mkdir -p ohos/entry/libs/arm64-v8a
cp "$CARGO_TARGET_DIR/aarch64-unknown-linux-ohos/release/liblumina_ohos_bridge.so" ohos/entry/libs/arm64-v8a/
cd ohos
ohpm install --all
hvigorw assembleHap --mode module -p product=default -p buildMode=debug --no-daemon
unzip -l entry/build/default/outputs/default/entry-default-unsigned.hap
```

Clean generated artifacts afterwards (`ohos/entry/build/`, `ohos/.hvigor/`,
`ohos/oh_modules/`, `ohos/entry/libs/`, `target-verify/`); they are gitignored and
must not be committed.

### Follow-up local verification results (P1 locale, auto-load toggle, M3U base_dir,
W-A2 doc scope)

Performed on a Linux host (Rust 1.100.0, `aarch64-unknown-linux-ohos` target installed,
Huawei CLT 5.1.0.840 with API 18 SDK, hvigor 5.18.5, ohpm 5.1.3; no HarmonyOS
device/emulator attached):

- `cargo fmt --all -- --check`: exit 0.
- `cargo clippy -p lumina-backend-ohos -p lumina-ohos-bridge --all-targets --locked -- -D warnings`:
  exit 0 (only the pre-existing `lumina-mobile-core` missing `[lints]` manifest warning).
- `cargo test -p lumina-backend-ohos -p lumina-ohos-bridge --locked`: exit 0;
  6 backend unit + 28 backend contract + 10 bridge contract + 13 `content_contract`
  + 9 wire contract tests passed, including the new M3U `base_dir` regression test,
  the `set_subtitle_auto_load` persistence/capability-gating test, and P1 EN/zh
  localization/call-site/resource-parity contract checks (the NAPI bridge cdylib has
  `test = false`, so its coverage is compile/Clippy via `--all-targets`).
- `cargo test --workspace --locked`: exit 0 (all workspace tests passed; the two
  ignored tests are the pre-existing asset-regeneration tests in `lumina-ui`).
- `cargo check --locked --target aarch64-unknown-linux-ohos -p lumina-core -p
  lumina-backend-ohos -p lumina-ohos-bridge`: exit 0 locally (OHOS target); this is
  still compile-only evidence, not device runtime verification.
- `cargo build --locked -p lumina-ohos-bridge --target aarch64-unknown-linux-ohos
  --release`: exit 0 locally; produced `liblumina_ohos_bridge.so`.
- `ohpm install --all` and `hvigorw assembleHap --mode module -p product=default -p
  buildMode=debug --no-daemon` in `ohos/` with the built `.so` copied into
  `ohos/entry/libs/arm64-v8a/`: exit 0 (`BUILD SUCCESSFUL`); ArkTS compiled locally
  and the unsigned HAP contains `module.json`, `resources.index`, `ets/modules.abc` and
  `libs/arm64-v8a/liblumina_ohos_bridge.so`, with only the expected
  `No signingConfig found for product default` warning (plus the existing duplicate
  fullscreen focus-id ArkTS warning). No signing, install, launch, NAPI loading,
  AVPlayer, content-browser, SQLite/M3U or multi-form device runtime was exercised.
- Generated artifacts (`ohos/entry/build/`, `ohos/.hvigor/`, `ohos/oh_modules/`,
  `ohos/entry/libs/`, `target/`) were cleaned or left gitignored and none were
  committed.

### Historical W-A2 host verification results (2026-12-19, Windows host, no OHOS target/toolchain/device)

W-A2 + P2 host verification performed in this environment (Windows host, Rust
1.100.1; no `aarch64-unknown-linux-ohos` rust target, Huawei CLT, ohpm or hvigor
installed):

- `cargo fmt --all -- --check`: exit 0.
- `cargo clippy -p lumina-backend-ohos -p lumina-ohos-bridge --all-targets -- -D warnings`:
  exit 0 (only workspace pre-existing `lumina-mobile-core` missing `[lints]` manifest warning).
- `cargo test -p lumina-backend-ohos -p lumina-ohos-bridge --locked`: exit 0;
  6 backend unit tests + 27 backend contract tests + 10 bridge contract tests +
  9 wire contract tests + 12 W-A2 `content_contract` tests passed (the NAPI bridge
  cdylib has `test = false`, so its coverage is compile/Clippy via `--all-targets`;
  pure `BridgeEventAssembler`/content projections used by the NAPI layer are covered
  by backend tests).
- `cargo check -p lumina-ohos-bridge --all-targets`: previously exit 0 (host check;
  Clippy `--all-targets` above compiles the same NAPI crate and backend tests on
  this host).
- `cargo check --locked --target aarch64-unknown-linux-ohos -p lumina-core -p
  lumina-backend-ohos -p lumina-ohos-bridge`: attempted, exit 101 — target
  `aarch64-unknown-linux-ohos` is not installed (`can't find crate for core`);
  CI-only/UNVERIFIED locally.
- `cargo build --locked -p lumina-ohos-bridge --target aarch64-unknown-linux-ohos
  --release`: attempted, exit 101 (same missing target); CI-only/UNVERIFIED locally.
- `ohpm install --all` and `hvigorw assembleHap --mode module -p product=default -p
  buildMode=debug --no-daemon`: NOT RUN locally (Huawei CLT/SDK absent on this
  Windows host); ArkTS compilation and unsigned HAP packaging are CI-only/UNVERIFIED
  locally, so the W-A2 ArkTS changes have not been compiled in this environment.
- Prior baseline (2026-12-18, Linux host, Huawei CLT 5.1.0.840 / SDK 5.1.0.125 API 18 /
  hvigor 5.18.5 / ohpm 5.1.3 / JRE 21, pre-P2 shell) verified the unsigned HAP build and
  contents; P2/W-A2 changes rely on CI `ohos.yml` to re-verify ArkTS compile/HAP packaging.
- Build artifacts (`entry/build/`, `.hvigor/`, `oh_modules/`, copied `.so`) are
  gitignored and none were produced/committed.

## NAPI bridge contract (v1, sync JSON strings)

ArkTS imports `liblumina_ohos_bridge.so` as a default export (NAPI module name
`lumina_ohos_bridge`):

```ts
bridgeVersion(): string
bridgeHealth(): string
init(optionsJson: string): string          // {"dataDir":"<filesDir>/lumina/data","configDir":"<filesDir>/lumina/config"}
shutdown(): string
capabilities(): string
snapshot(): string
dispatch(actionJson: string): string       // returns {"events":[BridgeEvent...]}
pollEvents(): string                       // returns {"events":[BridgeEvent...]}
pollAvCommands(): string                   // returns AvPlayerOp[]
onAvPlayerEvent(eventJson: string): string // returns {"events":[BridgeEvent...]}
```

All functions are synchronous and throw a JavaScript `Error` on failure; ArkTS callers
catch and surface errors via log/message/prompt without crashing.

### Initialization, paths and capability metadata (T4 alignment)

- `init` validates explicit absolute paths (`dataDir`, `configDir`, optional
  `cacheDir`, optional `tempDir`; cache defaults to `<dataDir>/cache`, temp to
  `<cacheDir>/tmp`), creates the four directories, and installs them through
  `lumina_core::init_app_paths(AppPaths::new(...))`; the old
  `std::env::set_var(LUMINA_CONFIG_DIR/DATA_DIR)` mutation is removed. Repeated
  `init` with identical paths is idempotent; conflicting paths throw
  `already_initialized:`; invalid/relative paths throw `invalid_json:` before
  touching the filesystem. Library DB open fallback to in-memory remains.
- `capabilities()` keeps every existing platform field at the top level
  (`api_version`, `supported_commands`, `hwdec_modes`, `speed_range`,
  `volume_max_percent`, `supports_network`, `supports_fd`, `supports_surface`,
  `supports_track_select`, `supports_external_subtitle`, `supports_screenshot`,
  `supports_ab_loop`) and additively adds `playbackCapabilities` (shared
  `lumina-core::PlaybackCapabilities` JSON: `features` snake_case array,
  `hwdec.modes`, `volume_min`, `volume_max`, `speed_range`, `revision`),
  `uiCapabilities` (`features`, `unknown_features`, `hwdec_modes`, `volume_min`,
  `volume_max`, `speed_min`, `speed_max`, `revision`, consumable by the shared
  `UiCapabilitySnapshot::from_parts` contract), `parityCapabilities: {features:[35
  shared ParityFeature ids]}`, `p2Capabilities` (six legacy camelCase aliases
  derived from the canonical flags), `platformCapabilities:
  {externalFfmpeg:false, externalYtdlp:false}`, and `exemptions` (fixed camelCase
  keys `glslShadersMpvFilters`/`ytdlpStreamResolution`/
  `ffmpegCliDependentFeatures`, each `{supported:false, reason, reasonKey}`;
  incoming `supported:true` is coerced to false). `init`/`health` embed the same
  additive metadata alongside their existing `capabilities` object. Missing new
  fields parse to conservative defaults (empty/no flags, exemptions denied,
  platform tools false); unknown/future feature strings are preserved in
  `parityCapabilities.features`/`uiCapabilities.unknown_features`.
- Current capability values: `supports_network: true`, `supports_fd: true`,
  `supports_surface: true`, `supports_track_select: true`,
  `supports_external_subtitle: true`, `supports_screenshot: false`,
  `supports_ab_loop: false`; shared features are
  `file_descriptor_source`, `network_uri_source`, `local_path_source`,
  `audio_track_selection`, `subtitle_track_selection`, `external_subtitles`,
  `subtitle_style`, `subtitle_visibility`, `subtitle_delay`, `subtitle_codepage`;
  parity features are `subtitle_discovery`, `subtitle_basic_styling`,
  `library_scan`, `library_resume`, `history`, `playlists`, `favorites`,
  `search`, `themes`, `locale`, `shortcuts`; `p2Capabilities.mediaLibrary`,
  `historyPlaylistsFavoritesSearch`, `themesLocale` and
  `keyboardPointerShortcuts` are true while `backgroundAudioMiniPlayer` and
  `mediaSession` are false; hwdec modes `auto-safe`/`off`; volume `0..100`;
  speed `0.25..4.0`; revision `0`.
- Both OHOS crates (`lumina-backend-ohos` and `lumina-ohos-bridge`) already
  depend directly on `lumina-mobile-core` in their `Cargo.toml` and consume its
  shared parity/exemption/FFI/degrade and model contracts; there is no pending
  direct-dependency adoption item. Deferred T4 items (see PR notes) are:
  adopting `HostBridge`/`HostSession` for the backend op/sequence state machine
  (existing hand-written sequence/generation logic is already covered by
  contract tests and changing it risks W2 wire behavior), and structured
  `MobileError` codes in NAPI errors (NAPI throws JS `Error` strings; existing
  stable prefixes `invalid_json:`, `invalid_action:`, `not_initialized:`,
  `already_initialized:`, `core:`, `host:` are preserved for caller compatibility;
  a small follow-up can add optional error-code JSON or exception code mapping).

### Actions (`dispatch`)

- `{"action":"open_source","source":<MediaSource>}`
- `{"action":"open_sources","sources":[<MediaSource>...]}` /
  `{"action":"enqueue_sources","sources":[<MediaSource>...]}`
- `{"action":"open_url","url":"<scheme://...>","enqueue":<bool optional, default false>}`
  — `http`/`https` gated on `supports_network`; `file://` local; other schemes rejected
- `{"action":"restore_saved_queue"}`
- `{"action":"play"}` / `{"action":"pause"}` / `{"action":"toggle_pause"}` / `{"action":"stop"}`
- `{"action":"seek_absolute","seconds":<n>}` / `{"action":"seek_relative","delta_secs":<n>}`
- `{"action":"set_volume","volume":<n>}` / `{"action":"set_muted","muted":<bool>}` / `{"action":"set_speed","speed":<n>}`
- `{"action":"next_track"}` / `{"action":"previous_track"}`
- `{"action":"play_index","index":<usize>}` /
  `{"action":"remove_playlist_item","index":<usize>}` / `{"action":"clear_playlist"}`
- `{"action":"set_repeat_mode","mode":"off"|"repeat_one"|"repeat_all"|"shuffle"}` /
  `{"action":"cycle_repeat_mode"}`
- `{"action":"set_audio_track","track_id":<i64|null>}` /
  `{"action":"cycle_audio_track"}` /
  `{"action":"set_subtitle_track","track_id":<i64|null>}` /
  `{"action":"cycle_subtitle_track"}` — gated on `supports_track_select`
- `{"action":"set_hwdec","mode":"auto-safe"|"off"}` (other modes degrade with warning)
- `{"action":"set_ab_loop","a":<n|null>,"b":<n|null>}` (accepted; unsupported warning)
- `{"action":"resize_viewport","width":<u32 vp>,"height":<u32 vp>}` — zero ignored,
  >`16384` clamped, no AVPlayer op/controller events
- `{"action":"set_surface","surface_id":"<id>"|null}` — records/clears the
  ArkTS-reported XComponent surface id in backend metadata and snapshot; does not
  emit an AVPlayer op
- P2 additive actions:
  - `{"action":"discover_external_subtitles","media_path":"<abs sandbox path|file:// URI>"}`
    — scans sidecars, caches candidates in snapshot and emits `subtitles_discovered`
  - `{"action":"add_external_subtitle","path":"<abs sandbox .srt/.vtt/.ass/.ssa>"}`
    — parses/selects external sidecar (caps enforced; invalid format/missing file/
    relative or `..` path fail with `invalid_action:`)
  - `{"action":"set_subtitle_style","preset":"default"|"large"|"high_contrast"}` or
    `{"action":"set_subtitle_style","style":<SubtitleStyle>}` — exactly one of
    preset/style; validates ranges (font scale 50..=250) and persists shared
    `SubtitleConfig`
  - `{"action":"set_subtitle_visibility","visible":<bool>}`
  - `{"action":"set_subtitle_auto_load","auto_load":<bool>}` — persists shared
    `SubtitleConfig::auto_load` (`invalid_action:` when external subtitles are
    unsupported) and projects it as `snapshot().subtitle_auto_load`
  - `{"action":"set_subtitle_delay","delay_secs":<finite n>}`
  - `{"action":"set_subtitle_codepage","codepage":"auto"|<encoding label>}`
  - `{"action":"update_appearance","language"?:"system"|"en"|"zh_cn",
    "theme_mode"?:"system"|"dark"|"light",
    "accent_color"?:"sky"|"violet"|"emerald"|"amber"|"rose"|"coral",
    "hud_opacity"?:<finite>, "hud_auto_hide_secs"?:<finite>}` — patches/persists
    shared `AppearanceConfig` (clamping applied by core)
  - `{"action":"shortcut","id":"<shortcut id>"}` — unknown ids fail with
    `invalid_action:`; window/navigation ids validate and return no controller
    events (handled by ArkTS); controller ids execute the mapped action
  - Queue P2 actions: `{"action":"sort_queue","sort_by":"title_asc"|"title_desc"|"duration_asc"|"duration_desc"}`,
    `{"action":"reverse_queue"}`, `{"action":"deduplicate_queue"}` and
    `{"action":"move_playlist_item","from":<usize>,"to":<usize>}` route to the
    shared `PlaybackController` queue methods.
  - W-A2 additive content actions: the media library actions (`list_library_folders`,
    `add_library_folder {path}`, `remove_library_folder {id}`,
    `scan_library_folder {folder_id?|path?}`, `apply_library_scan {folder_id, items}`,
    `set_library_filter {filter}`, `play_library`, `enqueue_library`,
    `play_library_item {uri}`, `enqueue_library_item {uri}`,
    `add_media_tag {uri, tag}`, `remove_media_tag {uri, tag}`), history actions
    (`list_history`, `query_history {limit?}`, `delete_history {uri}`,
    `clear_history`, `play_history {uri}`, `enqueue_history {uri}`), saved
    playlist actions (`list_saved_playlists`, `create_saved_playlist {name}`,
    `rename_saved_playlist {id, name}`, `delete_saved_playlist {id}`,
    `add_current_to_saved_playlist {playlist_id}`,
    `save_queue_as_playlist {name, overwrite?}`,
    `remove_saved_playlist_item {playlist_id, position}`,
    `play_saved_playlist {playlist_id, position?}`,
    `enqueue_saved_playlist {playlist_id}`,
    `import_m3u {path, enqueue?, base_dir?}` (relative entries resolve against
    the validated `base_dir` when supplied, otherwise the playlist parent),
    `export_m3u {path}`), favorites/search/smart-playlist actions
    (`toggle_favorite {uri, title?, media_kind?}`, `toggle_current_favorite`,
    `remove_favorite {uri}`, `query_favorites {query}`,
    `play_favorites {query?}`, `enqueue_favorites {query?}`,
    `global_search {query}`, `play_smart_playlist {kind}`,
    `enqueue_smart_playlist {kind}`, `create_custom_smart_playlist {draft}`,
    `update_custom_smart_playlist {id, draft}`,
    `delete_custom_smart_playlist {id}`, `play_custom_smart_playlist {id}`,
    `enqueue_custom_smart_playlist {id}`). See the W-A2 section above for
    path/limit/scan/capability validation details.

Action validation runs before controller dispatch: malformed/unsupported sources
or URLs, capability-disabled network/track/subtitle/appearance actions, invalid
style ranges, non-finite HUD values, unknown shortcut ids, unsupported subtitle
formats/codepages and missing/relative/traversal paths fail cleanly with
`invalid_json:`/`invalid_action:` (no panic). `ohos:` error strings stay prefixed.
Subtitle/path inputs accept absolute sandbox paths or local `file://` URIs only.

`MediaSource` JSON shapes:

- `{"local_path":"/abs/sandbox/path"}`
- `{"uri":"file:///..."}` / `{"uri":"https://..."}` / `{"uri":"http://..."}`
- `{"file_descriptor":{"fd":<n>,"display_name":"..."}}`

### AVPlayer ops (`pollAvCommands` → host → `onAvPlayerEvent`)

`pollAvCommands()` returns a JSON array; every object carries `seq` and `generation`:

- `{"seq":n,"generation":n,"op":"load","source":<MediaSource>,"start_position_secs":null|n}`
- `{"seq":n,"generation":n,"op":"play"|"pause"|"stop"|"release"}`
- `{"seq":n,"generation":n,"op":"seek","position_secs":n}`
- `{"seq":n,"generation":n,"op":"set_volume","volume_percent":n}`
- `{"seq":n,"generation":n,"op":"set_mute","muted":bool}`
- `{"seq":n,"generation":n,"op":"set_speed","speed":n}`
- `{"seq":n,"generation":n,"op":"select_audio_track","track_id":<i64|null>}`
- `{"seq":n,"generation":n,"op":"select_subtitle_track","track_id":<i64|null>}`

`onAvPlayerEvent(eventJson)` accepts events carrying `generation` (and optional `seq`):

- `{"type":"prepared","duration_secs":n,"width":n,"height":n,"has_video":bool,"has_audio":bool,"title":"..."}`
- `{"type":"state","state":"initialized"|"prepared"|"playing"|"paused"|"stopped"|"idle"}`
- `{"type":"position","position_secs":n,"duration_secs":n}`
- `{"type":"buffering","buffering":bool,"percent":n|null}`
- `{"type":"completed"}`
- `{"type":"error","message":"...","code":n?}` / `{"type":"warning","message":"..."}`
- `{"type":"tracks","audio":[TrackInfo...],"subtitle":[TrackInfo...]}` — emitted after
  `prepared` and after track selection changes
- `{"type":"command_result","seq":n,"ok":bool,"error":"..."?}` (one per op)

`pollEvents()` returns `{"events":[BridgeEvent...]}` with `event` tags
`state_changed`, `playlist_changed`, `history_changed`, `saved_playlists_changed`,
`library_changed`, `favorites_changed`, `osd` (`kind`, `text`, plus additive
`message_key`/`message_args` Prism `Osd*` i18n key ids for content/queue
feedback; both omitted when absent for legacy wire compatibility), `notice` (`text`),
`sleep_quit`, `sleep_suspend`, `sleep_lock`, plus additive P2 events
`subtitles_discovered` (`candidates`) and `subtitle_cue_changed` (`text`,
`start_secs`, `end_secs`, nullable clear event).

`snapshot()` returns `status`, `source`, `title`, `position`, `duration`, `volume`,
`muted`, `speed`, `buffering`, `buffering_percent`, `audio_tracks`,
`subtitle_tracks`, `active_audio_track`, `active_subtitle_track`,
`subtitle_visible`, `chapters`, `current_chapter`, `hwdec_requested`,
`hwdec_in_use`, `viewport: {width, height}`,
`playlist: {items: [{title, source, duration}], cursor, repeat}`, plus additive
`last_error`, `surface_id`, `surface_bound`, `appearance` (shared
`AppearanceConfig`), `subtitle_delay`, `subtitle_codepage`, `subtitle_auto_load`,
`subtitle_style` (platform-neutral basic style including additive
`outline_size`), `active_subtitle_cue: {text, start_secs, end_secs}|null`,
`subtitle_candidates: [{uri, display_name, language, format, size_bytes,
match_score}]`, `shortcuts: [{id, chord, action, label_key}]`, additive
`parityCapabilities`/`p2Capabilities`/`platformCapabilities`/`exemptions` copies,
and the W-A2 flattened snake_case content fields `is_favorite`,
`library_filter`, `library_folders`, `library_items` (with `tags`, `favorite`,
`resume`, `thumbnail`, `probe`), `library_item_match_count`, `library_scan`,
`history_limit`, `history`, `continue_watching`, `saved_playlists` (with ordered
`items`), `favorites_query`, `favorites`, `media_tags`, `all_tags`,
`global_search_query`, `global_search`, `smart_playlists` and
`custom_smart_playlists`. Old payloads missing those fields decode to empty
lists, `library_scan.status = "idle"`, default filter limit `500` and history
limit `200`; content projections are bounded/cached as described in the W-A2
section. `capabilities()` advertises `resize_viewport`, `set_audio_track` and
`set_subtitle_track` in `supported_commands`.

## Shell behavior

- `EntryAbility.ets`: creates `${filesDir}/lumina/{data,config}` directories, calls
  `bridge.init(...)` once before loading `pages/Index`, and calls `bridge.shutdown()`
  in `onDestroy`. After `bridge.init` it obtains the stage main window via
  `windowStage.getMainWindowSync()`, reports the initial `getWindowProperties().windowRect`
  size, listens to `windowSizeChange`, converts pixel sizes to vp using
  `display.getDefaultDisplaySync().densityPixels`, and forwards them to the bridge via
  `dispatch({"action":"resize_viewport","width":<vp>,"height":<vp>})` on initial
  layout, resize, orientation and multi-window changes. It refreshes the size in
  `onForeground`, logs `onBackground` only (foreground-only baseline), and unregisters
  the window listener in `onWindowStageDestroy`/`onDestroy`. Errors are logged via
  `hilog` without crashing.
- `AvPlayerHost.ets`:
  - `media.createAVPlayer()` is created lazily on the first op; callbacks registered:
    `stateChange`, `error`, `timeUpdate`, `seekDone`, `durationUpdate`,
    `bufferingUpdate`, `videoSizeChange`.
  - Polls `pollAvCommands()` every 100 ms plus immediately after each UI dispatch; ops
    run sequentially through an async queue with no overlapping execution, one
    `command_result` per op. Stale-generation ops are rejected.
  - `load`: resets the player if needed; maps `local_path` (absolute sandbox path) to
    percent-encoded `file:///...`; accepts `file://`, `http://` and `https://` URIs;
    maps `file_descriptor` to `AVPlayer.fdSrc = { fd, offset: 0, length }` (length via
    `fileIo.statSync` when available); binds the `XComponent` surface before
    `prepare()`; on `prepared` reports metadata, emits the `tracks` event and applies
    `start_position_secs` (clamped) via `seek`. Stored volume/mute/speed are applied
    after prepare.
  - `play`/`pause`/`stop`/`release`; `seek` clamps to `>= 0` and duration; `set_volume`
    maps 0–100% to AVPlayer 0.0–1.0; `set_mute` stores mute state and drives volume
    0/restore; `set_speed` stores the desired speed and maps supported numeric speeds
    to `media.PlaybackSpeed` (0.125/0.25/0.5/0.75/1.0/1.25/1.5/1.75/2.0/3.0; speeds
    before prepare are applied after prepare); unsupported/failed speed reports a
    `warning` event and `command_result {ok:false, error}`.
  - `select_audio_track` / `select_subtitle_track`: calls `selectTrack(id)` for an
    explicit id or `deselectTrack` for the currently selected track of that type when
    `track_id` is `null`, then re-emits the `tracks` event with updated selection.
    Failures return `command_result {ok:false}` (backend downgrades non-load failures
    to warnings).
  - AVPlayer `completed` maps to `{"type":"completed"}` only (never a conflicting
    `stopped` state); `released` maps to state `idle`; errors carry message/code with
    an `ohos:` prefix.
- `Index.ets`: responsive `Scroll` + 12-column `GridRow`/`GridCol` layout with
  `onAreaChange` breakpoint at `720vp`; 16:9 `XComponent` (`XComponentType.SURFACE`)
  with `XComponentController` callbacks binding/reporting `surfaceId`; localized
  title/status/buffering/position/volume/speed/track/queue/message/bridge info;
  transport, seek slider, local/URL open, queue list, track selectors, fullscreen/
  orientation controls, Preferences restore/save. P2 adds an ArkUI subtitle overlay
  + discovery/import/style controls, theme/locale/accent controls, discoverable
  shortcut help + root `onKeyEvent` handling, and an always-visible exemption/
  degradation panel; it consumes `uiCapabilities`/`parityCapabilities`/
  `p2Capabilities`/`platformCapabilities`/`exemptions` from capabilities and
  appearance/subtitle/shortcut state from snapshots/events. Polls `pollEvents()`
  every 100 ms, refreshes `snapshot()` every 250 ms and after actions; errors are
  logged with `hilog` and shown via the message line/toast without crashing.
  `aboutToDisappear` saves settings, clears timers and releases the AVPlayer.
  W-A2 adds the content browser section (Library grid/list, History with
  Continue Watching, Saved playlists/smart playlists/M3U, Favorites, global
  Search) described above; its picker flows reuse the same `pickerActive` guard
  and its text inputs reuse the `textInputFocused` shortcut guard.

## Smoke path (on device — unverified)

1. Build and install the unsigned HAP with a signing profile configured locally in the
   IDE/toolchain (not included here); copy the built
   `entry/libs/arm64-v8a/liblumina_ohos_bridge.so` into the HAP.
2. Launch the app: `EntryAbility` creates sandbox dirs, calls `bridge.init`, and loads
   `Index`. The status should show `Idle`, the bridge version/health line in the footer,
   and restored queue/settings if previous data exists.
3. Tap **Open**, choose a local video/audio file from the system document picker; the
   file is copied into `${filesDir}/media/` and dispatched as `open_source`. Exercise
   **Add to queue**, URL open/enqueue (with `INTERNET` permission approved/declared),
   queue play/next/previous/remove/clear/repeat, and track selectors when the media
   exposes multiple tracks.
4. Confirm `Loading` → `Prepared`/`Playing`, video on the `XComponent` surface,
   position/duration updates. Exercise Play, Pause, Play/Pause, Stop, Seek ±10s and the
   seek slider, Volume -/+, Mute, Speed, Fullscreen, Rotate, and confirm one
   `command_result` per op in logs and no crash on errors (unsupported speed, invalid
   URL, unsupported scheme, network disabled).
5. Rotate the device/resize the window, enter split/floating/free-window mode on
   tablet/2-in-1, and confirm the layout adapts between stacked and two-pane, the
   surface re-lays out, and `snapshot().viewport`/`surface_bound`/`surface_id` track the
   new state. Switch dark mode and zh_CN locale; kill/relaunch to confirm Preferences
   (volume/muted/speed/repeat/last URL) and queue restore behave without crashing if the
   store is unavailable.
6. P2 subtitles: open a local media file that has sibling `.srt`/`.vtt`/`.ass`
   sidecars (or use `open_url` with a `file://` URI in a populated sandbox dir);
   confirm `subtitles_discovered`/candidate list, the Auto-load sibling
   subtitles toggle (On/Off persisted via `set_subtitle_auto_load`), auto-load
   of the first sidecar when enabled,
   overlay cue text at position 0.5-4s, `subtitle_cue_changed` events, manual
   **Load External Subtitle…** picker import, visibility toggle, and live style
   edits (scale/position/color/outline/background opacity/bold) surviving relaunch
   via `config.toml`. Confirm embedded AVPlayer subtitle tracks remain native and
   document if styling is unavailable. Watch logs/overlay for no crash on empty/
   invalid subtitle files.
7. P2 themes/locale/shortcuts: switch Theme Mode System/Dark/Light and all six
   accent palettes, switch Language System/English/简体中文 (all P1/P2 shell
   labels/controls update immediately), kill/relaunch and confirm `snapshot().appearance`
   restores. Attach an external keyboard/remote (or use emulator key injection)
   and exercise Space/arrows/M/F/Escape/R/N/P/V/U/A/[ ]/Tab shortcuts; confirm
   broadcast actions match UI and the Shortcuts panel lists chords; verify Back
   exits fullscreen/help and Tab focus traversal works. Scroll to the Platform
   limitations panel and confirm GLSL/mpv filters, yt-dlp and ffmpeg export
   controls are disabled with Prism explanation text while direct URL open still
   works.
8. W-A2 media content: tap **Import Media…** in the Library tab, choose local
   video/audio files, and confirm they are copied under `${filesDir}/library`,
   the folder appears with a completed scan status, and item cards render in
   grid/list form (switch view/filters/search/tag chips). Confirm Play resumes a
   previously saved position (ignoring the first 5 s/last 10 s), progress bars and
   resume text update, Play All/Enqueue All and per-item Play/Enqueue/Favorite
   update the queue/favorite state, and folder Rescan/Remove work. Exercise
   History (Continue Watching, Delete, two-step Clear History), Saved (create,
   rename, Delete, Save Queue overwrite toggle, Add Current, item Play/Remove,
   smart playlist Play/Enqueue, M3U Import/Export under `${filesDir}`; for a
   playlist with relative entries confirm they resolve against the source
   directory reported by the picker via `base_dir`), Favorites
   (search/clear, Play All/Enqueue All, remove, current-media favorite toggle) and
   Search (localized category labels and Play/Enqueue for queue/library/favorite/
   history/saved-playlist hits). Kill/relaunch and confirm folders/items/history/
   playlists/favorites/tags/search filters persist. While a content `TextInput`
   is focused, confirm player shortcuts are not triggered.
9. Background the app / destroy the ability: timers are cleared, AVPlayer is released,
   and `bridge.shutdown()` is called in `onDestroy`.

## Explicitly unverified / limitations

- On-device AVPlayer behavior for all ops (especially network HTTP(S) URL playback with
  `INTERNET`, `setSpeed`, `fdSrc` with `fd`/`offset`/`length`, `file://` URL playback,
  `surfaceId` binding, buffering percent semantics, `completed` vs `stopped` timing,
  track discovery via `getTrackDescription`/`getSelectedTracks`, and `selectTrack`/
  `deselectTrack` switching for audio/subtitle).
- Real multi-form device behavior: `default`/`tablet`/`2in1` bundle install/launch,
  `auto_rotation`, `setPreferredOrientation` landscape/portrait cycling,
  `setWindowLayoutFullScreen`/`setWindowSystemBarEnable`, `fullscreen`/`split`/`floating`
  window modes and min/max window bounds (`320x320`–`3840x2400` vp), free-window
  drag/resize, `windowSizeChange` callback cadence/values, density-based px-to-vp
  conversion, safe-area/notch/status-bar drawing with `expandSafeArea`, two-pane vs
  stacked breakpoint behavior at 720vp, dark-theme and zh_CN locale selection on
  device, and orientation-change surface rebinding. These are compile/schema/HAP-
  packaging verified only; no device/emulator is attached (`hdc list targets` empty).
- Real NAPI module loading/registration/call from the packaged `.so`; the build only
  verifies ArkTS compilation and HAP packaging (and includes `libs/arm64-v8a/*.so`
  when present at build time).
- HAP signing, installation, launch, and sandbox directory/picker behavior.
- HarmonyOS Preferences runtime behavior (read/write/flush across process restart and
  failure cases); the implementation is failure-tolerant and compile-verified only.
- `file_descriptor` mapping on device (may be rejected by AVPlayer; failures report
  `command_result {ok:false}` and an error).
- Track/subtitle enumeration and selection on real media (wired end-to-end in contracts;
  capability flags are honest about the implemented path, but actual container/AVPlayer
  behavior is device-unverified), background playback/AVSession/audio focus, sleep
  timer side effects, and shared UI i18n.
- P2 device runtime is UNVERIFIED: sidecar discovery/import/copy into sandbox and
  preferences/config directory behavior; lumina-core SRT/VTT/ASS parsing edge cases
  (GBK/CJK encodings) on device; ArkUI Text subtitle overlay rendering, exact
  #AARRGGBB accent colors, border outline approximation, CJK font metrics,
  positioning/scale over the XComponent surface and 250ms snapshot cue latency;
  embedded AVPlayer subtitle tracks cannot be styled/hidden by the app; in-app
  theme switching visual contrast/surface recomposition and immediate zh_CN label
  refresh across all P1/P2 shell strings (source coverage and EN/zh parity are
  host-tested; rendered runtime refresh is device-UNVERIFIED);
  `UIContext.getFocusController().requestFocus` availability/behavior; ArkUI
  `onKeyEvent` delivery/keyText/keyCode values for external keyboards, remotes,
  D-pads and media keys, `event.stopPropagation()` behavior, and TextInput/picker
  focus isolation (root key bubbling from focused inputs is device-unverified);
  `config.toml` persistence/reload through the bridge on device; full ArkTS
  compilation and unsigned HAP packaging of the P2 changes (CI-only on this host).
- P3/exemption scope: GLSL/mpv filters, yt-dlp resolution, ffmpeg CLI export/
  contact sheets/subtitle burn-in/embedded transcript extraction are fixed
  unsupported deny flags with disabled/explained Prism UI controls; no desktop
  implementation is attempted. Advanced subtitle tools (delay/codepage UI, cue
  seek, secondary subtitles, online search/download), background audio/mini
  player/media session (AVSession) and all P3 flags remain unimplemented and
  declared off in `parityCapabilities`/`exemptions`. W-A2 P2 content is
  implemented at host-contract level; device runtime remains UNVERIFIED:
  document-picker copy into `${filesDir}/library`, large-folder synchronous
  scans, sandbox SQLite/`config.toml` behavior across process death, AVPlayer
  resume-start timing, M3U reload timing, actual thumbnail pixels (bridge
  exposes contract dimensions/time buckets with `available: false` and ArkTS
  draws placeholder tiles; native frame extraction is not implemented),
  picker URI source-directory derivation (`sourceDirectoryForUri`/`base_dir`)
  and accessing sibling media in the original source directory after the
  copy-only playlist import, subtitle `auto_load` toggle persistence/behavior on
  device, per-250ms content projection performance/bounds
  (`ContentSnapshotCache` invalidation and `MAX_*_PROJECTION` caps are host-tested
  but device frame-time/memory behavior is UNVERIFIED), and new ArkUI content
  browser interaction/rendering/scroll/focus and mutable ForEach re-render
  behavior (keys are contract-tested and compiled in CI; device re-render
  behavior remains unverified).
- W-A2 shared-contract boundary: no shared crate, root manifest, `Cargo.lock`,
  workflow or shared doc was modified. The bridge consumes Compass's
  `LibraryDb`/`LibraryScan`/`Config`/`AppPaths`/`ParityFeature` APIs, Keel's
  `UiP2PlatformCapabilities`/`LibraryScanStatus`/`VideoProbeMetadata`/thumbnail
  helpers, and Prism catalog ids/theme helpers; serde DTOs mirror the
  serde-free mobile models with identifier-locking tests. The 10 generic W-A2
  Prism keys (`Remove`, `Delete`, `AddCurrent`, `ImportMedia`, `ImportComplete`,
  `ImportFailed`, `ScanFailed`, `NoCurrentMedia`, `UnsupportedM3u`,
  `PlaylistImportFailed`) merged in Prism PR #149 and are consumed by their
  shared ids; remaining Prism catalog requests via Helm are queue reorder labels
  (`MoveUp`/`MoveDown` equivalents, currently `ohos.queue.moveUp`/
  `ohos.queue.moveDown`) plus the existing A1 local keys and `ohos.p1.*` P1
  shell keys. Lantern-owned `docs/OHOS.md` summarizes the W-A2 scope (shared
  verification rows remain Beacon-owned via the W-D register flow); shared
  Beacon doc updates are requested through Helm.
- Shared-contract coverage: the OHOS crates consume the merged
  `lumina-mobile-core` parity/exemption/FFI/degrade contracts (dependency edges
  landed on main) and contract tests decode the emitted capability payload
  through `UiMobileCapabilitiesWire`; the serde subtitle DTOs keep the additive
  `outline_size` field and mirror the mobile-core enum/preset ids, and the W-A2
  content/queue contracts are covered by `content_contract` (wire shapes, scan/
  persistence, resume rules, OSD localization keys, cache invalidation, queue
  ops, overwrite replacement, localization/call-site parity and UI key/gating
  tokens, plus P1 in-app EN/zh coverage and M3U `base_dir` regression tests).
  Shared verification/parity/TESTING updates based on these results are
  requested via Helm -> Beacon.
- T4 alignment limitations: `HostBridge`/`HostSession` adoption, structured
  `MobileError` error-code fields, and shared crate `UiCapabilitySnapshot` parsing are
  not wired into the bridge runtime; capabilities expose the additive
  `playbackCapabilities`/`uiCapabilities` JSON shapes for host-side/forward alignment
  while preserving existing platform fields. Network URL playback adds only
  `ohos.permission.INTERNET`; no background or media permissions are requested.
- The bridge declaration is a hand-written ambient module in
  `entry/src/main/ets/types/lumina_ohos_bridge.d.ts` pulled in via triple-slash
  references; no local ohpm type package or third-party ohpm dependency is used.
- Local verification performed is listed in "Local verification results" above
  (Windows host 2026-12-19 for P2 host Rust checks/tests; Linux HAP baseline was
  2026-12-18 pre-P2). Generated artifacts are gitignored and none were committed.
