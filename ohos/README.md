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
> conversion) is compiled and packaged only; it has not run on a device. No signing,
> Huawei account, certificates, release workflow, telemetry, background playback or
> `file_descriptor` device guarantees are included.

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
  `zh_CN/element/string.json`. App identity strings stay in
  `AppScope/resources/base/element/string.json`; i18n reconciliation with
  `lumina-ui` goes through the shared foundation owner later.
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
        entryability/EntryAbility.ets      # dirs + bridge.init, main window size listener, lifecycle hooks, bridge.shutdown
        pages/Index.ets                    # Adaptive GridRow/GridCol P1 player UI, URL/local open, queue, tracks, settings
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
- All colors and user-visible OHOS strings come from resources: base
  colors/text for default/light English, `dark/element/color.json` for dark mode,
  and `zh_CN/element/string.json` for Simplified Chinese. The shared `lumina-ui`
  i18n catalog remains Compass-owned.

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

### Local verification results (2026-12-18, Linux host, no device/signing)

- `cargo fmt --all -- --check`: exit 0.
- `cargo clippy -p lumina-backend-ohos -p lumina-ohos-bridge --all-targets -- -D warnings`:
  exit 0 (only workspace pre-existing `lumina-mobile-core` missing `[lints]` manifest warning).
- `cargo test -p lumina-backend-ohos`: exit 0; 21 backend contract tests + 10 bridge
  contract tests + 8 wire contract tests + 0 unit/doctests passed.
- `cargo check -p lumina-ohos-bridge`: exit 0.
- `cargo check --locked --target aarch64-unknown-linux-ohos -p lumina-core -p lumina-backend-ohos -p lumina-ohos-bridge`:
  exit 0.
- `cargo build --locked -p lumina-ohos-bridge --target aarch64-unknown-linux-ohos --release`:
  exit 0; `liblumina_ohos_bridge.so` copied to gitignored `entry/libs/arm64-v8a/`.
- `ohpm install --all`: exit 0 (`install completed`).
- `hvigorw assembleHap --mode module -p product=default -p buildMode=debug --no-daemon`:
  exit 0 (`BUILD SUCCESSFUL`, only `WARN: No signingConfig found for product default`);
  unsigned HAP produced and verified by `unzip -l` to contain `module.json`,
  `resources.index`, `ets/modules.abc`, `resources/...` and
  `libs/arm64-v8a/liblumina_ohos_bridge.so`; packaged `module.json` verified to
  declare only `ohos.permission.INTERNET` plus the expected ability/device fields.
- Rust host tests/clippy/OHOS-target checks are covered by the workspace crates as
  above; build artifacts (`entry/build/`, `.hvigor/`, `oh_modules/`, copied `.so`)
  are gitignored and removed after verification.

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
  `hwdec.modes`, `volume_min`, `volume_max`, `speed_range`, `revision`) and
  `uiCapabilities` (`features`, `unknown_features`, `hwdec_modes`, `volume_min`,
  `volume_max`, `speed_min`, `speed_max`, `revision`, consumable by the shared
  `UiCapabilitySnapshot::from_parts` contract). `init`/`health` add the same
  `playbackCapabilities`/`uiCapabilities` fields alongside their existing
  `capabilities` object.
- Current capability values: `supports_network: true`, `supports_fd: true`,
  `supports_surface: true`, `supports_track_select: true`,
  `supports_external_subtitle: false`, `supports_screenshot: false`,
  `supports_ab_loop: false`; shared features are
  `file_descriptor_source`, `network_uri_source`, `local_path_source`,
  `audio_track_selection`, `subtitle_track_selection`; hwdec modes
  `auto-safe`/`off`; volume `0..100`; speed `0.25..4.0`; revision `0`.
- Deferred T4 items (see PR notes): adopting `HostBridge`/`HostSession` for the
  backend op/sequence state machine (existing hand-written sequence/generation
  logic is already covered by contract tests and changing it risks W2 wire
  behavior), and structured `MobileError` codes in NAPI errors (NAPI throws JS
  `Error` strings; existing stable prefixes `invalid_json:`, `invalid_action:`,
  `not_initialized:`, `already_initialized:`, `core:`, `host:` are preserved for
  caller compatibility; a small follow-up can add optional error-code JSON or
  exception code mapping).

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

Action validation runs before controller dispatch: malformed/unsupported sources
or URLs and capability-disabled network/track actions fail cleanly with
`invalid_json:`/`invalid_action:` (no panic). `ohos:` error strings stay prefixed.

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
`library_changed`, `favorites_changed`, `osd` (`kind`, `text`), `notice` (`text`),
`sleep_quit`, `sleep_suspend`, `sleep_lock`.

`snapshot()` returns `status`, `source`, `title`, `position`, `duration`, `volume`,
`muted`, `speed`, `buffering`, `buffering_percent`, `audio_tracks`,
`subtitle_tracks`, `active_audio_track`, `active_subtitle_track`,
`subtitle_visible`, `chapters`, `current_chapter`, `hwdec_requested`,
`hwdec_in_use`, `viewport: {width, height}`,
`playlist: {items: [{title, source, duration}], cursor, repeat}`, plus additive
`last_error`, `surface_id` and `surface_bound`. `capabilities()` advertises
`resize_viewport`, `set_audio_track` and `set_subtitle_track` in `supported_commands`.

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
  orientation controls, Preferences restore/save. Polls `pollEvents()` every 100 ms,
  refreshes `snapshot()` every 250 ms and after actions; errors are logged with
  `hilog` and shown via the message line/toast without crashing. `aboutToDisappear`
  saves settings, clears timers and releases the AVPlayer.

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
6. Background the app / destroy the ability: timers are cleared, AVPlayer is released,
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
  behavior is device-unverified), external subtitles (capability false), background
  playback/AVSession/audio focus, sleep timer side effects, and shared UI i18n.
- T4 alignment limitations: `HostBridge`/`HostSession` adoption, structured
  `MobileError` error-code fields, and shared crate `UiCapabilitySnapshot` parsing are
  not wired into the bridge runtime; capabilities expose the additive
  `playbackCapabilities`/`uiCapabilities` JSON shapes for host-side/forward alignment
  while preserving existing platform fields. Network URL playback adds only
  `ohos.permission.INTERNET`; no background or media permissions are requested.
- The bridge declaration is a hand-written ambient module in
  `entry/src/main/ets/types/lumina_ohos_bridge.d.ts` pulled in via triple-slash
  references; no local ohpm type package or third-party ohpm dependency is used.
- Local verification performed (2026-12-18, Huawei CLT 5.1.0.840 / SDK 5.1.0.125
  API 18 / hvigor 5.18.5 / ohpm 5.1.3 / JRE 21, no signing/device) is listed in
  "Local verification results" above; generated artifacts are gitignored and removed.
