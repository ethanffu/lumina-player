# Lumina Player — HarmonyOS Stage shell (`ohos/`)

Unsigned, minimal HarmonyOS 5.1.0 (API 18) Stage/ArkTS smoke shell for Lumina Player.
The shell renders an `XComponent` surface, owns one `media.AVPlayer`, and talks to the
Rust NAPI bridge module `lumina_ohos_bridge` (`liblumina_ohos_bridge.so`) through a
synchronous JSON-over-NAPI contract.

> **Status: unverified on device.** This environment has no HarmonyOS device/emulator,
> signing profile, or app install path. Everything below (AVPlayer callbacks, surface
> binding, NAPI loading, HAP install/launch, sandbox paths, picker copy, fd mapping)
> is compiled and packaged only; it has not run on a device. No signing, Huawei
> account, certificates, release workflow, telemetry, or network playback is included.

## Ownership and scope

- All files live under `ohos/**` (HarmonyOS platform shell).
- The native bridge `.so` is built separately from `crates/lumina-ohos-bridge`
  (HarmonyOS platform bridge crate) and copied into `ohos/entry/libs/arm64-v8a/`
  before packaging. Binaries, `oh_modules/`, `.hvigor/`, `entry/build/`, and `*.hap`
  are gitignored and must never be committed.
- No `ohos.permission.INTERNET` (or any other permission) is declared; the shell is
  offline and only accepts sandbox-local files / `file://` URIs. Network playback is
  intentionally unsupported in this skeleton.
- UI strings are English and kept in `entry/src/main/resources/base/element/string.json`
  and `AppScope/resources/base/element/string.json`; i18n reconciliation with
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
      module.json5                         # module entry, EntryAbility, pages profile, phone/tablet, no permissions
      resources/base/
        element/string.json                # English UI strings
        element/color.json
        media/icon.png
        profile/main_pages.json
      ets/
        entryability/EntryAbility.ets      # dirs + bridge.init, loads Index, bridge.shutdown on destroy
        pages/Index.ets                    # XComponent surface, status/title/time/volume/speed, controls, picker import
        avplayer/AvPlayerHost.ets          # AVPlayer lifecycle, callbacks, sequential op execution
        types/lumina_ohos_bridge.d.ts      # hand-written ArkTS declaration for liblumina_ohos_bridge.so
```

`entry/libs/arm64-v8a/liblumina_ohos_bridge.so` is the expected packaged native
artifact location (directory ignored by git).

## Toolchain and build (unsigned HAP)

Toolchain used: Huawei Command Line Tools 5.1.0.840, SDK 5.1.0.125 (API 18), hvigor
5.18.5, ohpm 5.1.3, JRE 21 from the local HarmonyOS toolchain.

```bash
source /home/ethan/toolchains/harmonyos/ohos-env.sh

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
`playlist: {items: [{title, source, duration}], cursor, repeat}`.

## Shell behavior

- `EntryAbility.ets`: creates `${filesDir}/lumina/{data,config}` directories, calls
  `bridge.init(...)` once before loading `pages/Index`, and calls `bridge.shutdown()`
  in `onDestroy`.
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
- `Index.ets`: `XComponent` (`XComponentType.SURFACE`) plus `XComponentController`
  callbacks (`onSurfaceCreated`/`onSurfaceChanged`) bind the surface; displays title,
  status, buffering, position/duration, volume/mute, speed, playlist count, message,
  and bridge info. Buttons: Open, Play, Pause, Stop, Seek -10s/+10s, Volume -/+,
  Mute, Speed cycle (1.0 → 1.25 → 1.5 → 1.0).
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
5. Background the app / destroy the ability: timers are cleared, AVPlayer is released,
   and `bridge.shutdown()` is called in `onDestroy`.

## Explicitly unverified / limitations

- On-device AVPlayer behavior for all ops (especially `setSpeed`, `fdSrc` with
  `fd`/`offset`/`length`, `file://` URL playback, `surfaceId` binding, buffering
  percent semantics, `completed` vs `stopped` timing, track discovery).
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
