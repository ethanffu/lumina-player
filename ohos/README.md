# Lumina Player — HarmonyOS Stage shell (`ohos/`)

Unsigned, minimal HarmonyOS 5.1.0 (API 18) Stage/ArkTS smoke shell for Lumina Player,
targeting HarmonyOS 5.0+ (NEXT) on phone (`default`), tablet (`tablet`) and PC/2-in-1
(`2in1`) form factors. The shell renders an adaptive layout with an `XComponent` surface,
owns one `media.AVPlayer`, and talks to the Rust NAPI bridge module `lumina_ohos_bridge`
(`liblumina_ohos_bridge.so`) through a synchronous JSON-over-NAPI contract.

> **Status: unverified on device.** This environment has no HarmonyOS device/emulator,
> signing profile, or app install path. Everything below (AVPlayer callbacks, surface
> binding, NAPI loading, HAP install/launch, sandbox paths, picker copy, fd mapping,
> multi-window/split/floating/free-window behavior, orientation/resize events, safe-area
> draws, dark-mode and zh_CN resource selection, density-based px-to-vp conversion) is
> compiled and packaged only; it has not run on a device. No signing, Huawei account,
> certificates, release workflow, telemetry, or network playback is included.

## Ownership and scope

- All files live under `ohos/**` (HarmonyOS platform shell).
- The native bridge `.so` is built separately from `crates/lumina-ohos-bridge`
  (HarmonyOS platform bridge crate) and copied into `ohos/entry/libs/arm64-v8a/`
  before packaging. Binaries, `oh_modules/`, `.hvigor/`, `entry/build/`, and `*.hap`
  are gitignored and must never be committed.
- The module stays permission-free: no `requestPermissions` (no
  `ohos.permission.INTERNET` or background permissions) are declared; the shell is
  offline and only accepts sandbox-local files / `file://` URIs. Network playback and
  background audio/AVSession/audio focus are intentionally unsupported in this skeleton.
- Resources live under `entry/src/main/resources/`: base English strings and colors in
  `base/element/{string,color}.json`, dark-theme colors in `dark/element/color.json`,
  and OHOS-only Simplified Chinese strings in `zh_CN/element/string.json`. App identity
  strings stay in `AppScope/resources/base/element/string.json`; i18n reconciliation
  with `lumina-ui` goes through the shared foundation owner later.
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
      module.json5                         # module entry, EntryAbility, pages profile, default/tablet/2in1, no permissions
      resources/
        base/
          element/string.json              # English UI strings (default locale)
          element/color.json               # Light-theme colors
          media/icon.png
          profile/main_pages.json
        dark/element/color.json            # Dark-theme color overrides
        zh_CN/element/string.json          # OHOS-only Simplified Chinese UI strings
      ets/
        entryability/EntryAbility.ets      # dirs + bridge.init, main window size listener, lifecycle hooks, bridge.shutdown
        pages/Index.ets                    # Adaptive GridRow/GridCol shell, responsive XComponent, controls, picker import
        avplayer/AvPlayerHost.ets          # AVPlayer lifecycle, callbacks, sequential op execution
        types/lumina_ohos_bridge.d.ts      # hand-written ArkTS declaration for liblumina_ohos_bridge.so
```

`entry/libs/arm64-v8a/liblumina_ohos_bridge.so` is the expected packaged native
artifact location (directory ignored by git).

## Multi-form declarations and adaptive layout

- `entry/src/main/module.json5` declares `deviceTypes: ["default", "tablet", "2in1"]`.
  The API 18 local modulecheck schema enum is `default, tablet, tv, wearable, car, 2in1`;
  `default` replaces the legacy `phone` value (which hvigor warns is unsupported/legacy)
  and covers phone form factors while `tablet` and `2in1` cover tablet and PC/2-in-1.
- The entry ability declares `orientation: "auto_rotation"` and
  `supportWindowMode: ["fullscreen", "split", "floating"]`, with free-window bounds
  `minWindowWidth: 320`, `minWindowHeight: 320`, `maxWindowWidth: 3840`,
  `maxWindowHeight: 2400` (vp). This validates with the local API 18 modulecheck/hvigor
  schema; actual window-manager enforcement is device-unverified.
- `pages/Index.ets` root is a `Scroll` containing a 12-column `GridRow`/`GridCol`
  layout. `onAreaChange` computes the root width/height in vp; widths below `720vp`
  (phone portrait/small split windows) stack the video/header pane and controls pane at
  full width (`span: 12`), while widths at or above `720vp` (tablet, 2-in-1, landscape
  phone/wide floating windows) use a 7/5 two-pane layout (`span: 7` media pane,
  `span: 5` controls/metadata pane).
- The `XComponent` video surface uses `width('100%')` with `aspectRatio(16 / 9)`
  instead of a fixed `34%` height. Existing bridge actions and UI behavior (open file
  picker/copy to sandbox, play, pause, stop, seek ±10s, volume -/+, mute, speed cycle,
  snapshot/event polling, error handling) are preserved.
- The page background uses `.expandSafeArea([SafeAreaType.SYSTEM], [SafeAreaEdge.TOP,
  SafeAreaEdge.BOTTOM])` and content padding so the background can extend into system
  safe areas while content remains in the safe layout. Real notch/status/navigation-bar
  behavior is device-unverified.
- All colors and user-visible OHOS strings come from resources: base colors/text for
  default/light English, `dark/element/color.json` for dark mode, and
  `zh_CN/element/string.json` for Simplified Chinese. The shared `lumina-ui` i18n
  catalog remains Compass-owned.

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
  Without it the compiler treats `.so` imports as untyped and warns that the module is
  not verified.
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
`ohos/entry/libs/`, `target-verify/`); they are gitignored and must not be committed.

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

### Actions (`dispatch`)

- `{"action":"open_source","source":<MediaSource>}`
- `{"action":"play"}` / `{"action":"pause"}` / `{"action":"toggle_pause"}` / `{"action":"stop"}`
- `{"action":"seek_absolute","seconds":<n>}` / `{"action":"seek_relative","delta_secs":<n>}`
- `{"action":"set_volume","volume":<n>}` / `{"action":"set_muted","muted":<bool>}` / `{"action":"set_speed","speed":<n>}`
- `{"action":"resize_viewport","width":<u32 vp>,"height":<u32 vp>}` — additive
  window/surface viewport report routed through the controller/backend
  `PlaybackCommand::ResizeViewport` path. It updates `snapshot().viewport` without
  emitting an AVPlayer op or controller events. Zero width/height is a silent no-op
  (the controller ignores the pair and keeps the last viewport); negative, fractional
  or string values fail cleanly with `invalid_action:`. Dimensions above
  `MAX_VIEWPORT_DIMENSION` (`16384`) are clamped to `16384`.

`MediaSource` JSON shapes:

- `{"local_path":"/abs/sandbox/path"}`
- `{"uri":"file:///..."}`
- `{"file_descriptor":{"fd":<n>,"display_name":"..."}}`

### AVPlayer ops (`pollAvCommands` → host → `onAvPlayerEvent`)

`pollAvCommands()` returns a JSON array; every object carries `seq` and `generation`:

- `{"seq":n,"generation":n,"op":"load","source":<MediaSource>,"start_position_secs":null|n}`
- `{"seq":n,"generation":n,"op":"play"|"pause"|"stop"|"release"}`
- `{"seq":n,"generation":n,"op":"seek","position_secs":n}`
- `{"seq":n,"generation":n,"op":"set_volume","volume_percent":n}`
- `{"seq":n,"generation":n,"op":"set_mute","muted":bool}`
- `{"seq":n,"generation":n,"op":"set_speed","speed":n}`

`onAvPlayerEvent(eventJson)` accepts events carrying `generation` (and optional `seq`):

- `{"type":"prepared","duration_secs":n,"width":n,"height":n,"has_video":bool,"has_audio":bool,"title":"..."}`
- `{"type":"state","state":"initialized"|"prepared"|"playing"|"paused"|"stopped"|"idle"}`
- `{"type":"position","position_secs":n,"duration_secs":n}`
- `{"type":"buffering","buffering":bool,"percent":n|null}`
- `{"type":"completed"}`
- `{"type":"error","message":"...","code":n?}` / `{"type":"warning","message":"..."}`
- `{"type":"tracks","audio":[],"subtitle":[]}` (not emitted by v1 host; reserved)
- `{"type":"command_result","seq":n,"ok":bool,"error":"..."?}` (one per op)

`pollEvents()` returns `{"events":[BridgeEvent...]}` with `event` tags
`state_changed`, `playlist_changed`, `history_changed`, `saved_playlists_changed`,
`library_changed`, `favorites_changed`, `osd` (`kind`, `text`), `notice` (`text`),
`sleep_quit`, `sleep_suspend`, `sleep_lock`.

`snapshot()` returns at least `status`, `title`, `source`, `position`, `duration`,
`volume`, `muted`, `speed`, `buffering`, `buffering_percent`, `audio_tracks`,
`subtitle_tracks`, `active_audio_track`, `active_subtitle_track`, `chapters`,
`current_chapter`, `viewport: {width, height}`, and
`playlist: {items: [{title, source, duration}], cursor, repeat}`. `viewport` reflects
both `resize_viewport` dispatches and direct backend/controller `ResizeViewport` commands
(default `1280x720` before the first report); `capabilities()` advertises
`resize_viewport` in `supported_commands`.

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
    percent-encoded `file:///...`; accepts `file://` URIs only; maps
    `file_descriptor` to `AVPlayer.fdSrc = { fd, offset: 0, length }` (length via
    `fileIo.statSync` when available); binds the `XComponent` surface before
    `prepare()`; on `prepared` reports `prepared` metadata and applies
    `start_position_secs` (clamped) via `seek`.
  - `play`/`pause`/`stop`/`release`; `seek` clamps to `>= 0` and duration; `set_volume`
    maps 0–100% to AVPlayer 0.0–1.0; `set_mute` stores mute state and drives volume
    0/restore; `set_speed` maps supported numeric speeds to `media.PlaybackSpeed`
    (0.125/0.25/0.5/0.75/1.0/1.25/1.5/1.75/2.0/3.0); unsupported/failed speed reports a
    `warning` event and `command_result {ok:false, error}`.
  - AVPlayer `completed` maps to `{"type":"completed"}` only (never a conflicting
    `stopped` state); `released` maps to state `idle`; errors carry message/code with
    an `ohos:` prefix.
- `Index.ets`: responsive `Scroll` + 12-column `GridRow`/`GridCol` layout with
  `onAreaChange` breakpoint at `720vp` (stacked full-width narrow layout vs 7/5
  two-pane wide layout for tablet/2-in-1/landscape); displays a responsive 16:9
  `XComponent` (`XComponentType.SURFACE`) plus `XComponentController` callbacks
  (`onSurfaceCreated`/`onSurfaceChanged`) to bind the surface; displays title, status,
  buffering, position/duration, volume/mute, speed, playlist count, message, and bridge
  info. Buttons: Open, Play, Pause, Stop, Seek -10s/+10s, Volume -/+, Mute, Speed cycle
  (1.0 → 1.25 → 1.5 → 1.0).
  - `onAreaChange` also reports the root width/height (vp) to the bridge with
    `resize_viewport` when it changes, complementing the EntryAbility window-size
    listener; `expandSafeArea` extends the background into system top/bottom safe
    areas while content keeps padding. Colors come from `resources/base` and
    `resources/dark`; strings come from `resources/base` (English) and `resources/zh_CN`.
  - Open uses `picker.DocumentViewPicker` (DocumentViewPicker select), copies the
    chosen file into `${filesDir}/media/<timestamp>_<sanitized-name>` using
    `fileIo.openSync`/`copyFileSync` (URIs opened directly, with `fileUri.FileUri`
    path fallback), then dispatches `open_source` with `{"local_path": destPath}`.
  - Polls `pollEvents()` every 100 ms, refreshes `snapshot()` every 250 ms and after
    actions; osd/notice/sleep events update the message (notices also toast via
    `UIContext.getPromptAction()`); errors are logged with `hilog` and shown via the
    message line/toast without crashing.
  - `aboutToDisappear` clears timers and releases the AVPlayer.

## Smoke path (on device — unverified)

1. Build and install the unsigned HAP with a signing profile configured locally in the
   IDE/toolchain (not included here); copy the built
   `entry/libs/arm64-v8a/liblumina_ohos_bridge.so` into the HAP.
2. Launch the app: `EntryAbility` creates sandbox dirs, calls `bridge.init`, and loads
   `Index`. The status should show `Idle` and the bridge version/health line in the
   footer.
3. Tap **Open**, choose a local video/audio file from the system document picker; the
   file is copied into `${filesDir}/media/` and dispatched as `open_source`.
4. The shell should show `Loading` → `Prepared`/`Playing`, render video on the
   `XComponent` surface, and update position/duration. Exercise Play, Pause, Stop,
   Seek ±10s, Volume -/+, Mute, and Speed; confirm one `command_result` per op in logs
   and no crash on errors (e.g., unsupported speed or non-`file://` URI).
5. Rotate the device/resize the window, enter split/floating mode on tablet/2-in-1, and
   confirm the layout adapts between stacked and two-pane, the surface re-lays out,
   and `snapshot().viewport` tracks the new vp width/height (initial window size plus
   `windowSizeChange` and `onAreaChange` reports). Switch dark mode and zh_CN locale to
   check resource selection and safe-area handling.
6. Background the app / destroy the ability: timers are cleared, AVPlayer is released,
   and `bridge.shutdown()` is called in `onDestroy`.

## Explicitly unverified / limitations

- On-device AVPlayer behavior for all ops (especially `setSpeed`, `fdSrc` with
  `fd`/`offset`/`length`, `file://` URL playback, `surfaceId` binding, buffering
  percent semantics, `completed` vs `stopped` timing, track discovery).
- Real multi-form device behavior: `default`/`tablet`/`2in1` bundle install/launch,
  `auto_rotation`, `fullscreen`/`split`/`floating` window modes and min/max window
  bounds (`320x320`–`3840x2400` vp), free-window drag/resize, `windowSizeChange`
  callback cadence/values, density-based px-to-vp conversion, safe-area/notch/status-bar
  drawing with `expandSafeArea`, two-pane vs stacked breakpoint behavior at 720vp,
  dark-theme and zh_CN locale selection on device, and orientation-change surface
  rebinding. These are compile/schema/HAP-packaging verified only; no device/emulator
  is attached (`hdc list targets` empty).
- Real NAPI module loading/registration/call from the packaged `.so`; the build only
  verifies ArkTS compilation and HAP packaging (and includes `libs/arm64-v8a/*.so`
  when present at build time).
- HAP signing, installation, launch, and sandbox directory/picker behavior.
- `file_descriptor` mapping on device (may be rejected by AVPlayer; failures report
  `command_result {ok:false}` and an error).
- Track/subtitle enumeration and selection (v1 reports no `tracks` event;
  backend capability flags gate UI features), background playback/AVSession, sleep
  timer side effects, network URIs (no INTERNET permission), and shared UI i18n.
- The bridge declaration is a hand-written ambient module in
  `entry/src/main/ets/types/lumina_ohos_bridge.d.ts` pulled in via triple-slash
  references; no local ohpm type package or third-party ohpm dependency is used.
- Verification performed locally (2026-12-18, Huawei CLT 5.1.0.840 / SDK 5.1.0.125
  API 18 / hvigor 5.18.5 / ohpm 5.1.3 / JRE 21, no signing/device): `ohpm install --all`
  and `hvigorw assembleHap --mode module -p product=default -p buildMode=debug
  --no-daemon` succeeded (expected `WARN: No signingConfig found for product default`),
  producing `entry-default-unsigned.hap`; after building
  `liblumina_ohos_bridge.so` with `cargo build --locked -p lumina-ohos-bridge --target
  aarch64-unknown-linux-ohos --release` and copying it to `entry/libs/arm64-v8a/`, the
  rebuilt HAP contained `libs/arm64-v8a/liblumina_ohos_bridge.so`. Generated
  `module.json` in the HAP contained `deviceTypes: ["default", "tablet", "2in1"]`,
  `orientation: "auto_rotation"`, and `supportWindowMode: ["fullscreen", "split",
  "floating"]`. Rust host tests/clippy/OHOS-target checks are covered by the workspace
  crates; build artifacts (`entry/build/`, `.hvigor/`, copied `.so`) are gitignored and
  removed after verification.
