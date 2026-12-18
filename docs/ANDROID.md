# Android platform (`docs/ANDROID.md`)

Status: **P1 basic playback loop implemented on branch; host Rust checks, the
T4 bridge/backend alignment and the Gradle/Kotlin/Compose/Media3 build
(`gradle test lint assembleDebug`) are verified (CI `android-build` green on
PR #102), while Android device/JNI-on-device/Media3/SAF/MediaSession runtime
behavior remains UNVERIFIED.**
This document covers the Android phone/tablet platform owned by Skiff (Android
platform lead), based on `main` at `3d3694f46e6fc70584e19257d378c27a007119bc`
(which includes Beacon's `android-check` + `android-build` CI jobs from PR #93,
the Keel T4 alignment docs/core from PR #94, the parity baseline and OHOS P1).
The implementation stays inside `android/**`, `crates/lumina-backend-android/**`,
`crates/lumina-android-bridge/**`, `packaging/android/**` and `docs/ANDROID.md`.

## 1. What exists on this branch (P1)

| Path | Contents | Status |
| :--- | :--- | :--- |
| `android/` | Kotlin + Jetpack Compose player shell (`MainActivity`, `LuminaApp`, Compose `PlayerScreen`, `PlayerViewModel`, `PlayerPreferences`), Media3/ExoPlayer host (`player/Media3Host.kt`), basic `playback/LuminaMediaSessionService.kt`, JNI `LuminaBridge`/`BridgeManager`/`BridgeCodec`, SAF multi-document picker, URL dialog, transport/volume/speed/track/queue controls, fullscreen + orientation handling, resource strings, plain-JVM JUnit tests under `src/test/` | **CI-verified compile/tests/lint/assembleDebug** via `android-build` (debug/release unit tests + lint + unsigned debug APK); device/JNI runtime **UNVERIFIED** |
| `crates/lumina-backend-android/` | Pure-Rust Media3/ExoPlayer contract backend implementing `lumina_core::PlaybackBackend`: narrow shared `PlaybackCapabilities` override, local `ExoPlayerCapabilities` JSON, wire DTOs + P1 ops (`set_audio_track`, `set_subtitle_track`), command mapping/degraded policy, load/stop generation sequencing, bridge projections + T4 capability metadata, host tests | **Verified on Linux host** via `cargo test -p lumina-backend-android --locked` |
| `crates/lumina-android-bridge/` | `cdylib` JSON-over-JNI bridge exposing the controller + backend to Kotlin `LuminaBridge`; singleton `Mutex<Option<State>>`, `catch_unwind` on every FFI entry, `AppPaths`/`init_app_paths` injection, `MobileError` code mapping, additive shared capability JSON responses, closed-shutdown lifecycle | **Host `cargo check`/Clippy verified**; Android target/JNI-on-device runtime **UNVERIFIED** |
| `packaging/android/` | `build.sh` (cargo-ndk + Gradle wrapper/system-`gradle` fallback, 16KB linker flag) and packaging/signing/Play/F-Droid/16KB notes | Script syntax/help/error paths verified; actual build **UNVERIFIED** |
| `docs/ANDROID.md` | This platform document | — |

No keystores, signing secrets or release workflows are committed.
`android/gradle/wrapper/gradle-wrapper.jar` is intentionally absent; the
wrapper launchers check for it, while plain `gradle ...` from `android/` and
`packaging/android/build.sh` fall back to a system Gradle 8.13 installation.

## 2. Architecture and module layout

```text
android/                                        # Kotlin/Compose Gradle project (Skiff)
  settings.gradle.kts, build.gradle.kts          # root aggregate test/lint/assembleDebug tasks
  gradle.properties, gradle/libs.versions.toml   # pinned versions
  gradle/wrapper/gradle-wrapper.properties       # Gradle 8.13 + SHA-256 (JAR not committed)
  gradlew, gradlew.bat                           # clear missing-JAR error; CI uses system gradle
  app/
    build.gradle.kts                             # io.github.ethanffu.luminaplayer, SDK 35/26, JDK 17
    proguard-rules.pro
    src/main/
      AndroidManifest.xml                        # INTERNET + MediaSessionService permissions, .LuminaApp, service
      java/io/github/ethanffu/luminaplayer/
        LuminaApp.kt                             # Application: main-looper Media3Host + BridgeManager startup
        MainActivity.kt                          # Compose host, SAF picker, URL entry, fullscreen/orientation, notification permission, service start
        bridge/LuminaBridge.kt                   # external funs, tolerant System.loadLibrary, init(dataDir, configDir)
        bridge/BridgeManager.kt                  # app-scoped background JNI dispatcher + polling ticker + StateFlow
        bridge/BridgeCodec.kt                    # pure JSON action/op/event codec (JVM testable)
        bridge/PlayerPreferences.kt              # SharedPreferences volume/speed/last source
        model/PlayerModels.kt                    # snapshot/playlist/track/HostOp models + PlayerTime helpers
        player/Media3Host.kt                     # ExoPlayer owner, op executor, track discovery/selection, event reporter
        playback/LuminaMediaSessionService.kt    # Media3 MediaSessionService skeleton (shared ExoPlayer)
        ui/PlayerViewModel.kt                    # AndroidViewModel state holder + action dispatch mapping
        ui/PlayerScreen.kt                       # Compose player/controls/tracks/queue/settings UI
      res/values/strings.xml                     # English UI strings first (i18n reconciliation deferred to Compass)
      jniLibs/<abi>/liblumina_android_bridge.so  # generated by cargo-ndk (gitignored)
    src/test/java/io/github/ethanffu/luminaplayer/
      model/{PlayerTimeTest,PlaylistStateTest}.kt
      bridge/BridgeCodecTest.kt                  # plain JUnit + org.json test jar, no Robolectric/android framework

crates/lumina-backend-android/                  # pure-Rust contract backend (Skiff)
  src/{lib,exoplayer,backend,bridge}.rs
  tests/{backend_contract,bridge_contract,wire_contract}.rs

crates/lumina-android-bridge/                   # JNI cdylib (Skiff)
  src/lib.rs                                    # JNI exports, singleton state, AppPaths init, MobileError mapping

packaging/android/                              # build wrapper + packaging notes (Skiff)
  build.sh, README.md
```

Design invariants:

- **Kotlin/Compose is the Android UI.** GPUI (`lumina-ui`) is desktop-only and
  is not reused on Android. User-visible strings are resource-based
  (`res/values/strings.xml`, English first); reconciliation with
  `lumina-ui::i18n` goes through Compass later, matching the OHOS precedent.
- **Rust owns core state.** `PlaybackController`, `Config::load_from`,
  `LibraryDb::open`, playlist/history/metadata stay in `lumina-core`. The JNI
  bridge passes explicit app-private directories (`filesDir/lumina/data`,
  `filesDir/lumina/config`) and installs them through
  `lumina_core::init_app_paths(AppPaths)` (cache defaults to
  `dataDir/cache`, temp to `cacheDir/tmp`), so `directories::BaseDirs` is never
  needed on Android.
- **Contract backend split.** `ExoPlayerBackend` in `lumina-backend-android` is
  a pure-Rust contract layer with no JNI/SDK dependencies: it translates
  `PlaybackCommand` into a FIFO queue of `ExoPlayerOp` values (`load`, `play`,
  `pause`, `stop`, `release`, `seek`, `set_volume`, `set_mute`, `set_speed`,
  `set_audio_track`, `set_subtitle_track`), each tagged with `seq` and
  `generation`. Kotlin `Media3Host` polls and executes ops against `ExoPlayer`
  on the main thread, then reports `ExoPlayerEvent` callbacks (`prepared`,
  `state`, `position`, `buffering`, `completed`, `error`, `warning`, `tracks`,
  `command_result`) back through the bridge.
- **Load/stop sequencing.** The backend returns `sequences_events() == true`:
  it publishes `LoadStarted` before enqueueing `load` and `StopApplied` before
  `Stop`, advances `generation` on both, drops stale-generation host events,
  and drains marker events before translated host events so
  `PlaybackController` clears its pending marker before `MediaLoaded`.
- **Generation/sequence rules (T4 note).** The handwritten backend sequence
  logic follows the shared `lumina-mobile-core` `HostBridge`/`HostSession`
  rules: `0` is reserved (sequence starts at 1), generations start at 0,
  `Load`/`Stop` advance generation and clear pending state, stale generations
  and pre-load events are dropped, successful `command_result`s complete the
  pending `seq`, and failed/duplicate/unknown non-load results degrade to
  warnings without panicking. Full adoption of `HostBridge`/`HostSession` is
  documented as a follow-up; tests lock stale, duplicate/unknown sequence and
  closed-shutdown behavior. The bridge maps errors through
  `lumina_mobile_core::MobileError` stable codes (`not_initialized`,
  `already_initialized`, `invalid_input`, `unsupported_feature`, `backend`,
  `storage`, `io`, `internal`, `closed`) and throws readable
  `RuntimeException` messages with the code prefix.

## 3. Playback decision: Media3/ExoPlayer for MVP, defer libmpv

**Decision:** Android P1 uses **AndroidX Media3 / ExoPlayer** (`media3-exoplayer`,
`media3-ui`, `media3-session`) behind the pure-Rust `ExoPlayerBackend` contract,
with explicit capability negotiation so libmpv-only commands degrade to
warnings/no-ops. This matches the OHOS decision to use system `AVPlayer` over
embedded FFmpeg.

| Dimension | Media3 / ExoPlayer (chosen) | Embedded libmpv (deferred) |
| :--- | :--- | :--- |
| License / Store risk | Apache-2.0; no copyleft packaging burden | libmpv LGPL-2.1-or-later + mpv core/FFmpeg must be built LGPL-compatible (`--enable-lgpl`, no GPL/nonfree, avoid x264/x265); dynamic linking, relinkable libs, notices and source offer required. A mistaken FFmpeg flag creates GPL obligations an Apache-2.0 project cannot satisfy on Play. |
| Existing engine reuse | Contract layer + P1 host; many libmpv-only commands unsupported | `lumina-backend-mpv` is desktop-gated (`khronos-egl`, system libmpv); Android still needs a vendored NDK libmpv build plus glmediacodec/EGL/Surface render path — not drop-in reuse |
| APK/AAB size | Small: Media3 + Compose add a few MB per ABI | Self-built libmpv + FFmpeg + libass + codecs ~20–35 MB per ABI before compression |
| Formats / codecs | MP4/MKV(partial)/WebM/MP3/AAC/FLAC/Opus/OGG, HLS/DASH/RTSP via modules; relies on device MediaCodec, so exotic/legacy formats/containers may be unsupported | Full FFmpeg coverage (AVI/VOB/older codecs/containers) and yt-dlp-less network via FFmpeg |
| Subtitles | SRT/VTT/WebVTT + basic SSA/ASS; no full libass styling; embedded text-track selection only in P1 | Full libass ASS/SSA, embedded tracks, fonts/styling closest to desktop |
| Audio features | Basic volume/mute/speed/track selection; limited EQ/normalization; no audio delay, channel mix, crossfade, PCM visualizer without custom `AudioProcessor`s | Full libmpv audio filter chain (delay, 10-band EQ, channel mix, ReplayGain, crossfade gain, visualizer PCM, audio device selection) |
| Video features | Platform hardware decode (MediaCodec), device/Media3-limited HDR/tone mapping; no GLSL shader stack/deband/interpolation | Hardware decode via `hwdec=mediacodec` but copy-back/readback increases power; full GLSL shaders, deband, interpolation, tone-mapping modes |
| Performance / battery | Best-in-class platform pipeline, battery/thermal path | More CPU/GPU overhead from copy-back/custom render loop |
| Maintenance | Google-maintained releases; Android 16KB/API compliance handled by ecosystem | Self-maintained NDK cross-build of mpv/FFmpeg, security patch cadence, ABI alignment, device matrix |

**Revisit trigger:** embedded libmpv only as a later opt-in "power codec"
flavor if user demand for unsupported formats/full ASS/audio DSP on Android is
proven; the LGPL/FFmpeg flag audit, NDK build tooling, per-ABI size and 16KB
alignment budget must be approved first.

## 4. P1 permissions, sources and UI behavior

### Manifest permissions

- `android.permission.INTERNET` — direct `http(s)://` URL playback through
  Media3's default HTTP data source.
- `android.permission.FOREGROUND_SERVICE`,
  `android.permission.FOREGROUND_SERVICE_MEDIA_PLAYBACK` and
  `android.permission.POST_NOTIFICATIONS` — basic `MediaSessionService`
  background/notification skeleton (`MainActivity` requests
  `POST_NOTIFICATIONS` at runtime on API 33+).
- **No storage permissions** (`READ_EXTERNAL_STORAGE`/`READ_MEDIA_*`): local
  media is opened exclusively through SAF `ActivityResultContracts.OpenDocument`
  family; `OpenMultipleDocuments` is used for multi-select open/add-to-queue.
- `android:usesCleartextTraffic="true"` is set so plain `http://` test URLs
  work alongside `https://`; HTTPS remains recommended and cleartext handling
  may be revisited with an explicit network security policy before release.

### Local media and URL entry

- SAF picker (`OpenMultipleDocuments`, MIME `*/*`) grants read access to selected
  `content://` URIs; `PlayerViewModel.onLocalMediaPicked` calls
  `ContentResolver.takePersistableUriPermission(uri, FLAG_GRANT_READ_URI_PERMISSION)`
  for every item (non-persistable providers are tolerated with the session
  grant) and dispatches `open_sources` / `enqueue_sources` with `{"uri": ...}`
  sources.
- URL dialog validates `http://`/`https://`, then dispatches core `open_url`
  with `{"url": ..., "enqueue": false}`; core validates and loads the URI.
- `Media3Host.resolveSourceUri` accepts `content://`, `file://`, `http://`,
  `https://` and absolute local paths (`Uri.fromFile`). Raw file descriptors are
  rejected with `android: file descriptor sources are not supported by the
  Media3 host`; the capability projection declares `supports_fd = false`.

### Player UI (`PlayerScreen.kt`, `PlayerViewModel.kt`)

- Transport: previous/next, play/pause toggle (`toggle_pause`), stop, seek bar
  with drag preview and `MM:SS`/`HH:MM:SS` position/duration, buffering state.
- Volume slider with mute toggle; speed presets (0.5x–2.0x) via
  `set_speed`; all commands dispatch pending bridge actions.
- Audio track and subtitle track dialogs list `snapshot.audioTracks` /
  `snapshot.subtitleTracks`; selecting a track dispatches `set_audio_track` or
  `set_subtitle_track` with the reported id (`null` = default audio / subtitles
  off). Track labels use title/lang/codec with a localized `Track N` fallback.
- Playlist card shows core queue items/cursor, supports play index, remove item,
  clear queue, and repeat-mode cycling (`off`/`repeat_one`/`repeat_all`/
  `shuffle`). Queue changes are persisted by core SQLite (`save_queue`) and
  restored on bridge initialization via `restore_saved_queue` without
  auto-playing.
- Fullscreen toggle hides/shows system bars with
  `WindowInsetsControllerCompat` and requests sensor landscape in fullscreen,
  restoring unspecified orientation on exit. `PlayerScreen` reports viewport
  pixel dimensions through `BoxWithConstraints`, dispatched as clamped
  `resize_viewport` actions for core state/snapshot projection.
- Settings persistence: `PlayerPreferences` (SharedPreferences) stores volume,
  speed and the last opened source URI/URL; saved volume/speed are re-applied
  once after bridge init, and the last source is shown as a "Resume last source"
  action. `AudioTrack`/`SubtitleTrack` selections are restored per file by core
  resume entries; core `Config`/SQLite queue/history/resume data live in the
  injected sandbox directories.
- The bridge ticker runs JNI calls on a dedicated single-thread coroutine
  dispatcher (`lumina-bridge`), polls controller events + `ExoPlayerOp`s every
  100 ms and refreshes snapshots ~300 ms (and immediately after dispatch);
  `Media3Host` executes ops on the main looper and reports host events back in
  order. Missing `liblumina_android_bridge.so` is caught via `LuminaBridge`
  `UnsatisfiedLinkError` handling and surfaces as "Native bridge unavailable"
  instead of crashing app startup.

### Media3 host and MediaSessionService

- `Media3Host` owns one application-scoped `ExoPlayer` built with media usage
  audio attributes/audio-focus handling; Compose renders it through a Media3
  `PlayerView` inside `AndroidView` (`useController = false`, resize mode fit).
- On `load`: validates source, sets `MediaItem` + title metadata with optional
  start position, enables auto-play (`playWhenReady = true`), applies stored
  volume/speed and calls `prepare()`. `STATE_READY` emits one `prepared` event
  (duration, video dimensions, has_audio/has_video, title), then `tracks`, then
  `playing`/`paused`; `STATE_ENDED` emits `completed` so core auto-advances the
  queue; player errors emit `error` with `android:`-prefixed message and numeric
  code; every executed op emits `command_result` with `generation`/`seq`.
- Position is sampled every 250 ms while prepared and not ended; buffering
  start/stop emits `buffering` events.
- Track discovery enumerates Media3 audio and text track groups, assigning stable
  ids `1 + groupIndex * 1000 + trackIndex` (matching `format.label`/`language`/
  codec/default flag and ExoPlayer selected state). Selection clears overrides
  for the track type, disables/enables text tracks for subtitle off/on, and adds
  a `TrackSelectionOverride(group.mediaTrackGroup, trackIndex)` for a specific
  track. Unknown/invalid ids fail the op and degrade to a backend warning.
- `LuminaMediaSessionService` is a basic `MediaSessionService` that builds a
  `MediaSession` over the shared `Media3Host.player` so Media3 can own the
  default playback notification/system session surface; it does not own or
  release the shared ExoPlayer. `MainActivity` starts the service when playback
  status becomes `playing`. Foreground/notification runtime behavior on device
  is UNVERIFIED.

## 5. Capabilities and gaps

`ExoPlayerCapabilities` (local JSON object) and the shared core
`PlaybackCapabilities` projection are aligned; `PlaybackBackend::capabilities()`
returns the narrow shared Android projection instead of `desktop_full`:

- `api_version`: `ANDROID_API_VERSION = 35` (`compileSdk`/`targetSdk` 35).
- `supported_commands`: `load`, `play`, `pause`, `toggle_pause`, `stop`,
  `seek_absolute`, `seek_relative`, `set_volume`, `set_mute`, `set_speed`,
  `set_audio_track`, `set_subtitle_track`, `resize_viewport`.
- Shared features: `network_uri_source`, `local_path_source` (also covers
  `file://`), `audio_track_selection`, `subtitle_track_selection`. Network URIs
  cover direct HTTP(S) and SAF `content://` media (core maps non-`file://` URIs
  to the network feature). `file_descriptor_source`, `volume_boost`,
  `external_subtitles`, `screenshot`, `ab_loop` and all degraded libmpv feature
  families are **not** declared.
- `hwdec_modes`: `["auto-safe", "off"]`; `hwdec_capabilities()` returns the same
  modes via the shared projection. `SetHwDecMode(AutoSafe)` is accepted
  silently; other modes emit one degraded warning (ExoPlayer/MediaCodec selects
  decoding).
- `speed_range`: `0.25..=4.0`; `volume_max_percent`: 100 (ExoPlayer 0–1.0
  mapping, values above 100% clamped with a one-time warning).
- `supports_network: true`, `supports_fd: false`, `supports_surface: true`,
  `supports_track_select: true`, `supports_external_subtitle: false`,
  `supports_screenshot: false`, `supports_ab_loop: false`.

Policy (same shape as the OHOS precedent, with `android:` prefixes):

- **Degraded one-time warnings** (`PlaybackEvent::Warning`, no `Err`): subtitle
  style/visibility/delay/codepage/cue seek, external/secondary subtitle tracks,
  audio delay/EQ/device/normalization/ReplayGain/gapless/channel mix/crossfade
  gain/visualizer, network config, deband/interpolation/GLSL shaders, frame step,
  video transform/adjustments/deinterlace/tone mapping/crop, preferred
  languages, A-B loop, and non-`AutoSafe` hwdec modes. `TakeScreenshot` emits
  `ScreenshotFailed` without erroring.
- **Explicit backend errors** (`CoreError::Backend`): `SeekChapter` ("unsupported
  on Android ExoPlayer"). Audio/subtitle track selection is supported in P1 and
  maps to host ops.
- **Host `command_result` failures:** a failed `load` becomes `Error`; failed
  non-load ops (including invalid/unknown track ids) become `Warning`;
  errors/warnings are sanitized with an `android:` prefix; non-finite
  seek/volume/speed/start-position values are clamped/sanitized; stale
  generations and events before load are dropped.
- **T4 capability response shape:** `nativeInit`, `nativeBridgeHealth` and
  `nativeCapabilities` keep all existing `ExoPlayerCapabilities` fields and add
  `playbackCapabilities` (shared `PlaybackCapabilities` JSON) plus
  `uiCapabilities` (snake_case `UiCapabilitySnapshot`-compatible shape:
  `features`, `unknown_features`, `hwdec_modes`, `volume_min`, `volume_max`,
  `speed_min`, `speed_max`, `revision`; unknown feature strings are preserved
  and bounds sanitized). `BridgeSnapshot` also projects `capabilities`.

Known P1 limitations / accepted P2-P4 deferred items (not hidden crashes):

- **No external subtitle loading or secondary subtitles** in P1; embedded
  text/subtitle track selection only. No ASS styling or subtitle delay.
- **No screenshots, A-B loop, chapters, video transform/filters, audio DSP,
  subtitle study tools or desktop integrations**; core capability negotiation
  blocks unsupported commands or they degrade to warnings.
- **Direct HTTP(S) URLs only** (no custom headers/proxy/network config, yt-dlp,
  or DRM); `content://` SAF URIs and local paths rely on Android
  MediaCodec/Media3 container support, so exotic formats/HDR/full ASS remain
  device-limited.
- **No file descriptor handoff** (`supports_fd=false`); P0 reserved fd support
  was replaced with an explicit error until a Media3-compatible fd data source
  exists.
- `lumina-core::export`/`process`/yt-dlp assume host `ffmpeg`/subprocesses and
  are unusable on Android; the P1 UI does not expose export or yt-dlp.
- No P2 library/history grids, themes/locale switching, picture-in-picture,
  audio focus edge-case QA, or full media-session controller UI yet; the
  `MediaSessionService` is a background/notification skeleton.
- i18n: English-only `strings.xml` for P1; reconciliation with shared i18n
  catalogs is pending Compass.

## 6. JNI contract overview

`crates/lumina-android-bridge` builds a single `cdylib`
(`liblumina_android_bridge.so`) via `crate-type = ["cdylib"]`, `test = false`,
`doctest = false`, `bench = false`, using the `jni` crate `0.21.1` and
`lumina-mobile-core` (`MobileError`). It wraps `PlaybackController` plus
`Arc<ExoPlayerBackend>` in a process-wide `static Mutex<Option<SendBridgeState>>`
and every exported entry runs under `catch_unwind`.

Kotlin declaration: `io.github.ethanffu.luminaplayer.bridge.LuminaBridge`
(`android/app/src/main/java/.../bridge/LuminaBridge.kt`) is an `object` that
loads `lumina_android_bridge` tolerantly in `init` (catching
`UnsatisfiedLinkError` and exposing `isNativeLibraryLoaded`/`loadError`) and
declares:

| Kotlin `external fun` | Exported JNI symbol | Contract |
| :--- | :--- | :--- |
| `nativeBridgeVersion(): String` | `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_nativeBridgeVersion` | `"0.1.0"` crate version string |
| `nativeBridgeHealth(): String` | `..._nativeBridgeHealth` | JSON `{bridgeVersion, coreVersion, apiVersion, target:"android", capabilities, playbackCapabilities, uiCapabilities}` |
| `nativeInit(optionsJson: String): String` | `..._nativeInit` | options `{"dataDir":"...","configDir":"..."}` (+ optional `cacheDir`/`tempDir`; defaults `dataDir/cache`, `cacheDir/tmp`); creates directories, installs `lumina_core::init_app_paths(AppPaths)`, loads `config.toml`, opens `library.db` (in-memory fallback), returns `{ok, bridgeVersion, coreVersion, capabilities, playbackCapabilities, uiCapabilities}`; same dirs idempotent, different dirs `already_initialized` |
| `nativeShutdown(): String` | `..._nativeShutdown` | `{"ok":true}`, controller shutdown, idempotent; subsequent state/action/host-event/poll calls return `MobileError::Closed` (`closed: ...`) |
| `nativeCapabilities(): String` | `..._nativeCapabilities` | flattened existing `ExoPlayerCapabilities` fields + `playbackCapabilities` + `uiCapabilities` |
| `nativeSnapshot(): String` | `..._nativeSnapshot` | `BridgeSnapshot` JSON (`status`, `source`, `title`, `position`, `duration`, `volume`, `muted`, `speed`, `buffering`, tracks, `chapters`, `hwdec*`, `capabilities`, `viewport`, `playlist`) |
| `nativeDispatch(actionJson: String): String` | `..._nativeDispatch` | action JSON -> `{"events":[BridgeEvent...]}` |
| `nativePollEvents(): String` | `..._nativePollEvents` | drain backend events into controller -> `{"events":[...]}` |
| `nativePollHostCommands(): String` | `..._nativePollHostCommands` | drain queued ops -> `ExoPlayerOp[]` |
| `nativeOnHostEvent(eventJson: String): String` | `..._nativeOnHostEvent` | host event JSON -> `{"events":[...]}` |

`LuminaBridge.init(dataDir: File, configDir: File)` is a Kotlin helper that
serializes camelCase options with `JSONObject`; `BridgeManager` calls it on its
background dispatcher with `filesDir/lumina/data` and `filesDir/lumina/config`.
Errors are `RuntimeException` strings mapped through `MobileError` codes:
`not_initialized`, `already_initialized`, `invalid_input` (with legacy
`invalid_json:`/`invalid_action:` detail preserved in the message),
`unsupported_feature`, `backend`, `storage`, `io`, `internal`, `closed`.

Wire payloads (shared snake_case JSON shapes, `android:` prefixes in messages):

- **Actions:** `open_source`, `open_sources`, `enqueue_sources`, `open_url`
  (`url`, `enqueue`), `play`, `pause`, `toggle_pause`, `stop`, `seek_absolute`,
  `seek_relative`, `set_volume`, `set_muted`, `set_speed`, `next_track`,
  `previous_track`, `set_repeat_mode`, `cycle_repeat_mode`, `play_index`,
  `remove_playlist_item`, `move_playlist_item`, `clear_playlist`,
  `set_audio_track` (`track_id`), `set_subtitle_track` (`track_id`),
  `resize_viewport` (clamped to 16384), `restore_saved_queue`, `set_hwdec`,
  `set_ab_loop`.
- **Host ops:** `{seq, generation, op: "load"|"play"|"pause"|"stop"|"release"|
  "seek"|"set_volume"|"set_mute"|"set_speed"|"set_audio_track"|
  "set_subtitle_track", ...}`; load carries `source` and optional
  `start_position_secs`, track ops carry `track_id` (number or `null`).
- **Host events:** `{generation, seq?, type: "prepared"|"state"|"position"|
  "buffering"|"completed"|"error"|"warning"|"tracks"|"command_result", ...}`.
- **Bridge events:** `state_changed`, `playlist_changed`, `history_changed`,
  `saved_playlists_changed`, `library_changed`, `favorites_changed`, `osd`,
  `notice`, `sleep_quit`, `sleep_suspend`, `sleep_lock`.
- **MediaSource:** `{"local_path":"/..."}`, `{"uri":"file:///..."}` /
  `content://...` / `http(s)://...`, `{"file_descriptor":{"fd":n,
  "display_name":"..."}}` (parsed but rejected by the Media3 host).

Host tests in `crates/lumina-backend-android/tests/` cover action/event JSON
shapes, `BridgeEvent` mapping, snapshot projection + shared capabilities,
track-selection ops, queue/viewport actions, T4 capability metadata/sanitized UI
snapshot shape, stale/duplicate/unknown sequence and closed-shutdown behavior.
The JNI entry points themselves have no host tests because the crate defines
`test = false` like `lumina-ohos-bridge`; Kotlin JVM unit tests cover pure
payload construction/parsing, queue logic, time/speed formatting and settings
models without Android framework/Robolectric (using the `org.json:json` test
jar).

## 7. Build toolchain and versions

| Tool / setting | Pinned value | Notes |
| :--- | :--- | :--- |
| JDK | 17 | `compileOptions` Java 17, `kotlin { jvmToolchain(17) }`; CI `setup-java` Temurin 17 |
| Gradle | 8.13 | wrapper properties pinned with distribution SHA-256 `20f1b1176237254a6fc204d8434196fa11a4cfb387567519c61556e8710aed78`; wrapper JAR not committed; CI/plain builds use `gradle` 8.13 |
| Android Gradle Plugin | 8.10.1 | candidate pin; resolution verified only by CI `android-build` when green |
| Kotlin / Compose compiler plugin | 2.1.21 | `org.jetbrains.kotlin.android`, `org.jetbrains.kotlin.plugin.compose` |
| Compose BOM | 2025.05.00 | `androidx.compose:compose-bom` |
| Media3 | 1.6.1 | `media3-exoplayer`, `media3-ui`, `media3-session` |
| AndroidX | `core-ktx` 1.16.0, `activity-compose` 1.10.1, `lifecycle-runtime-ktx` 2.9.0, `lifecycle-viewmodel-compose` 2.9.0 | minimal shell deps |
| Coroutines | `kotlinx-coroutines-android` 1.10.2 | background bridge dispatcher/ticker |
| Tests | JUnit 4.13.2, `org.json:json` 20240303 (`testImplementation` only) | plain JVM unit tests |
| `compileSdk` / `targetSdk` | 35 / 35 | required by task; verify current Play target requirement before release |
| `minSdk` | 26 | Android 8.0; reduces legacy ABI/API burden |
| NDK | r27c (`27.2.12479018`) or r28 | used only by `cargo-ndk` for the Rust `.so`, not required by Gradle (no externalNativeBuild) |
| Rust | 1.100+ | workspace MSRV; host tests use stable Rust 1.100.0 locally |
| Android Rust target | `aarch64-linux-android` (primary), `x86_64-linux-android` optional | not installed locally; cross-build UNVERIFIED |
| `cargo-ndk` | 0.3.x (pin exact in CI) | not installed locally; cross-build UNVERIFIED |
| applicationId / namespace | `io.github.ethanffu.luminaplayer` | owner package/bundle identifier root |
| App label | `Lumina Player` | `@string/app_name` |
| Version | `versionName "0.1.0"`, `versionCode 1` | mirrors workspace version `0.1.0` |

### Build/CI commands

CI (Beacon-owned `.github/workflows/ci.yml`) now has two Android jobs, both
read-only with no signing/secrets/artifact upload:

- **`android-check`** (`ubuntu-24.04`, Rust stable + rustfmt/clippy): runs
  `cargo fmt --all -- --check`,
  `cargo check --locked --all-targets -p lumina-backend-android -p lumina-android-bridge`,
  `cargo clippy -p lumina-backend-android -p lumina-android-bridge --all-targets --locked -- -D warnings`
  and `cargo test -p lumina-backend-android -p lumina-android-bridge --locked`.
- **`android-build`** (`ubuntu-24.04`, Temurin JDK 17, Android SDK
  `platforms;android-35` + `build-tools;35.0.0`, Gradle 8.13 via
  `gradle/actions/setup-gradle`, working-directory `android`): runs
  `gradle test lint assembleDebug --no-daemon --stacktrace`. It performs Gradle
  dependency resolution, Kotlin/Compose compilation, resource/manifest
  processing, debug + release JVM unit tests, Android lint and unsigned debug
  APK assembly; it does **not** run a device/emulator, NDK/cargo-ndk, JNI
  packaging, signing or release artifact upload. This job passed on PR #102
  (`BUILD SUCCESSFUL`, 74 tasks) after a first attempt hit a transient Maven
  Central HTTP 429 during dependency download; the successful rerun verified the
  Android build compile/lint/unit tests/assembleDebug path.

Local/CI-equivalent commands:

```bash
# Host Rust checks (Android crates are workspace members; no wrapper needed)
cargo test -p lumina-backend-android --locked
cargo check -p lumina-android-bridge --locked
cargo clippy -p lumina-backend-android -p lumina-android-bridge --all-targets --locked -- -D warnings
cargo fmt --all -- --check

# Compose/Gradle app: JDK 17 + Android SDK platform 35/build-tools 35 + Gradle 8.13
cd android
gradle test lint assembleDebug --no-daemon --stacktrace
# optional release bundle (unsigned; no signing config yet)
gradle :app:bundleRelease
```

`android/gradlew` / `gradlew.bat` remain launcher scripts that require
`android/gradle/wrapper/gradle-wrapper.jar`; the JAR cannot be fabricated
offline and is not committed. With Gradle 8.13+ installed, bootstrap once if a
self-contained wrapper is desired:

```bash
cd android
gradle wrapper --gradle-version 8.13 --distribution-type bin
```

`packaging/android/build.sh` runs the optional Rust cross-build and then Gradle;
it uses `./gradlew` when the wrapper JAR exists and otherwise falls back to a
system `gradle` on PATH (`GRADLE_CMD` can override). The Android Rust bridge
cross-build still requires Android rustup target, `cargo-ndk` and NDK r27c+/r28:

```bash
cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs \
    build --release --locked -p lumina-android-bridge
# or run 16KB-flagged bridge build + Gradle together:
packaging/android/build.sh --profile release
```

## 8. Signing, Play Store and F-Droid path

See [`packaging/android/README.md`](../packaging/android/README.md) for the
detailed notes. Summary (policy details **UNVERIFIED**; confirm against current
Google/F-Droid documentation before release):

- **applicationId:** `io.github.ethanffu.luminaplayer`; **label:** `Lumina
  Player`; **version:** `0.1.0` / code `1`.
- **Artifacts:** Play requires an **AAB** (`:app:bundleRelease`); also produce
  unsigned release/debug APK for sideload/GitHub Releases and optionally
  F-Droid.
- **Signing custody:** owner creates and holds the upload keystore outside the
  repo (e.g. `keytool -genkeypair -keystore upload.jks -alias upload -keyalg
  RSA -keysize 4096 -validity 10000`) and enables Play App Signing. Never
  commit keystores/passwords; `.gitignore` covers `*.jks`, `*.keystore`,
  `keystore.properties`, `signing.properties`, `*.p12`, `*.pfx`. Release
  signing must read secrets only in an approved tag/dispatch job and fail
  clearly when absent. Secret/CI changes need Helm/owner approval (blast radius
  + rollback recorded).
- **16KB page size:** Google Play requires 16KB support for apps targeting
  Android 15+ (external recall: deadline Nov 1, 2025 — **verify**). Use NDK
  r27c+/r28, pass `-Wl,-z,max-page-size=16384` (wired into
  `packaging/android/build.sh` per-target `RUSTFLAGS`), and verify every `.so`
  with `llvm-readelf -l` showing `LOAD ... 0x4000`; avoid 16KB-unsafe prebuilt
  native libs.
- **Play Console (unverified current policy):** developer account/identity
  verification, closed-testing requirements for newer personal accounts,
  privacy policy URL, Data safety form, content rating, target API level,
  store graphics/screenshots, app access. Owner decisions needed: Play Console
  account ownership, distribution targets (Play vs F-Droid vs GitHub-only),
  permission policy (offline SAF-only first vs broad media permissions vs
  `INTERNET`), privacy declarations (the P1 app declares `INTERNET` for direct
  URL playback).
- **F-Droid:** build-from-source and no prebuilt binaries/Play Services; Media3
  has no Play Services dependency and the Rust crates build from source, so it
  remains viable if F-Droid's builder supports the pinned Gradle/NDK/Rust
  toolchain. Re-evaluate after v1; exact F-Droid NDK/Rust/reproducibility
  support is **UNVERIFIED**.
- No `.github/workflows/release-android.yml` is added yet; it stays
  Skiff-owned and requires later approval.

## 9. T4 mobile FFI/bridge alignment

Per Keel's T4 alignment note (`crates/lumina-mobile-core/docs/t4-ffi-bridge-alignment.md`)
and Helm's W2 scope addition:

- **Capabilities override:** `ExoPlayerBackend` implements
  `PlaybackBackend::capabilities()` returning the narrow Android
  `PlaybackCapabilities` projection (features matching the real P1 support
  matrix, hwdec `[AutoSafe, Off]`, `volume_max=100`, `0.25..=4.0` speed range,
  `revision=0`, no desktop_full leakage). `hwdec_capabilities()` reads the same
  projection. Contract tests pin the JSON/platform-flag mapping and prove
  unsupported features are absent.
- **Explicit AppPaths init:** `lumina-android-bridge::init_inner` creates
  data/config/cache/temp directories and calls
  `lumina_core::init_app_paths(AppPaths::new(config_dir, data_dir, cache_dir, temp_dir))`;
  no `std::env::set_var` remains. Existing camelCase `dataDir`/`configDir` stay
  compatible; optional additive `cacheDir`/`tempDir` default to `dataDir/cache`
  and `cacheDir/tmp`. Same-directory init stays idempotent; conflicting
  directories return `already_initialized` via `MobileError::AlreadyInitialized`.
- **MobileError mapping:** bridge errors use
  `lumina_mobile_core::MobileError` stable codes (`not_initialized`,
  `already_initialized`, `invalid_input`, `unsupported_feature`, `backend`,
  `storage`, `io`, `internal`, `closed`) and are thrown as readable Java
  `RuntimeException` strings (`code: detail`); legacy prefixes such as
  `invalid_json:`/`invalid_action:` remain readable in the detail. Panics map
  to `internal`.
- **Shared capability JSON shape:** `init`/`health`/`capabilities` responses
  keep every existing `ExoPlayerCapabilities` field and add additive
  `playbackCapabilities` (shared `PlaybackCapabilities` serialization) and
  `uiCapabilities` (`features`, `unknown_features`, `hwdec_modes`,
  `volume_min`, `volume_max`, `speed_min`, `speed_max`, `revision`) compatible
  with `UiCapabilitySnapshot::from_parts`; unknown feature preservation and
  bound sanitization are covered by tests. `BridgeSnapshot` also includes the
  shared `capabilities` projection.
- **HostBridge/HostSession adoption:** **deferred** (documented follow-up). The
  handwritten `ExoPlayerBackend` sequencing already follows the same rules
  (reserved sequence 0, monotonic seq, generation isolation, stale/pre-load
  drops, pending completion on `command_result`) and host tests cover stale
  generation, duplicate/unknown sequences and closed-shutdown behavior. The
  bridge itself adds a closed state so post-`shutdown` state/action/host-event/
  poll calls return `closed: ...` while `nativeShutdown` remains idempotent.
  Adopting `HostBridge`/`HostSession` directly is planned once the shared
  contracts expose serde-friendly op/event envelopes.
- **Remaining unverified T4 items:** JNI exception propagation/code strings on a
  real device, `init_app_paths` behavior in Android app process sandboxes, the
  real capability matrix versus device Media3 behavior, and the Android Rust
  cross-compilation (`aarch64-linux-android`) plus `.so` packaging.

## 10. Verified vs UNVERIFIED checklist

### Verified on CI (PR #102, run 50290265358; base `3d3694f` + branch changes)

- [x] **Gradle configuration and dependency resolution** (AGP 8.10.1, Kotlin
      2.1.21, Compose BOM 2025.05.00, Media3 1.6.1, AndroidX, Coroutines 1.10.2
      and test-only `org.json:json` 20240303) resolved on `ubuntu-24.04` with
      JDK 17, Android SDK platform 35/build-tools 35.0.0 and Gradle 8.13.
- [x] **Kotlin/Compose compilation, Android resources/manifest processing, JVM
      unit tests (debug + release), Android lint and unsigned debug APK
      assembly** — CI `android-build` job 155120678715 passed
      `gradle test lint assembleDebug --no-daemon --stacktrace`
      (`BUILD SUCCESSFUL`; 74 actionable tasks). The first attempt failed only
      on a transient Maven Central HTTP 429; the rerun succeeded without code
      changes.

### Verified locally (Linux host, base `3d3694f` + branch changes)

- [x] **Path boundaries:** task changes are confined to `android/**`,
      `crates/lumina-backend-android/**`, `crates/lumina-android-bridge/**`,
      `packaging/android/**`, `docs/ANDROID.md` plus the minimal one-line
      `Cargo.lock` dependency edge for `lumina-mobile-core` under
      `lumina-android-bridge` required by the explicit T4 instruction to add
      `lumina-mobile-core.workspace = true`; no root manifests, shared crates,
      other platform paths or `.github/workflows` files were edited by this
      branch.
- [x] **Rust host tests (locked workspace):**
      `cargo test -p lumina-backend-android --locked` — **31 tests passed**
      (21 backend contract + 4 bridge contract + 6 wire contract; 0 failed).
      `cargo check -p lumina-android-bridge --locked` succeeded.
- [x] **Rust lint/format:** `cargo clippy -p lumina-backend-android
      -p lumina-android-bridge --all-targets --locked -- -D warnings` and
      `cargo fmt --all -- --check` passed.
- [x] **Script/static checks:** `bash -n packaging/android/build.sh`,
      `sh -n android/gradlew`, `packaging/android/build.sh --help`; XML
      well-formedness for manifest/resources/vector/theme files; TOML parse for
      `libs.versions.toml`; Kotlin/Compose/Media3 API review against Media3
      1.6.1 sources (TrackSelectionOverride/Tracks.Group/PlayerView/Player/
      MediaSession APIs) and manual syntax review.
- [x] **Scratch cleanup:** no temporary worktrees or scratch files remain.

### UNVERIFIED (no local toolchain or device; first verified by CI/device)

- [ ] **Gradle release bundle / signing configuration** (`:app:bundleRelease`
      was only class-compiled as part of the test/lint graph, not packaged or
      signed); no release config, keystore or release workflow exists.
- [ ] **Wrapper bootstrap / wrapper JAR**; CI and `packaging/android/build.sh`
      use system Gradle 8.13 without requiring the JAR. `gradlew`/`gradlew.bat`
      were syntax/error-path reviewed only.
- [ ] **Android Rust cross-compilation** (`aarch64-linux-android`, optional
      `x86_64-linux-android`) of `lumina-core`/`lumina-mobile-core`/
      `lumina-android-bridge` and `jni 0.21.1` with `cargo-ndk` and NDK
      r27c+/r28; no Android target or cargo-ndk installed. `cargo-ndk` build
      and `.so` packaging are not covered by `android-build` yet.
- [ ] **16KB page-size ELF alignment** of the built `.so` (`llvm-readelf -l`
      `LOAD ... 0x4000`) and Play acceptance of 16KB compliance.
- [ ] **JNI loading/runtime**: `System.loadLibrary`, symbol resolution and
      JSON-over-JNI calls on a device/emulator; missing-library graceful
      fallback; `MobileError`→`RuntimeException` propagation; singleton
      behavior and cross-thread calls; `init_app_paths` sandbox behavior;
      closed-shutdown behavior.
- [ ] **On-device Media3/ExoPlayer playback**: SAF `content://` persistable
      permissions, `http(s)` direct URLs/cleartext policy, play/pause/seek/
      volume/mute/speed, audio/subtitle track discovery + selection (including
      tracks with multiple formats), auto-advance on completion, error handling,
      hardware decode (`AutoSafe`/`Off`), audio focus, rotation/fullscreen
      immersive behavior and viewport reporting.
- [ ] **Background MediaSessionService**: notification permission/foreground
      service behavior on Android 13+/14+, service lifetime, system media
      controls and shared-player ownership on device.
- [ ] **Play Store / F-Droid policy details**, signing custody, upload key,
      Play App Signing, closed-testing/target-API/privacy requirements and
      F-Droid NDK/Rust build support; no signing material or release workflow
      exists.
- [ ] **i18n reconciliation** of Android `strings.xml` with `lumina-ui::i18n`
      (English-only P1 strings; shared i18n work goes through Compass).

## 11. Pending shared-layer steps (owner: Compass / Beacon / Anchor / Helm)

- **Compass:** workspace membership for the Android crates and
  `lumina-mobile-core` has landed on `main`. If future shared contracts add
  serde-friendly `HostOp`/`HostEvent` envelopes or new capability fields,
  coordinate before adopting `HostBridge`/`HostSession` in `ExoPlayerBackend`.
- **Beacon:** `android-check` and `android-build` CI jobs are present on
  `main` (PR #93). Shared docs (`docs/PARITY.md`, `docs/TESTING.md`, `AGENTS.md`,
  `README*.md`) still need Android P1 status updates; those are Beacon-owned via
  Helm. Keep `.github/workflows/**` SHA-pinned/read-only.
- **Anchor:** add Android version parity (`versionName`/`versionCode` vs root
  `Cargo.toml`/tag) to `.github/scripts/check-release-versions.sh` via Helm
  request.
- **Helm / owner (later approvals):** approve distribution path (Play vs
  F-Droid vs GitHub-only), signing key custody, cleartext/network/permission
  policy, Play Console ownership, and any future
  `.github/workflows/release-android.yml` (release signing secrets require
  Helm approval with blast radius + rollback recorded).

## 12. Open questions and next slices

1. **P2 core experience:** library scan/grid/resume, history/saved playlists,
   themes/locale, subtitle discovery + basic styling, background audio polish
   and system media controls, picture-in-picture; add external subtitle loading
   via SAF once Media3 `SubtitleConfiguration` UX is validated on device.
2. **Track/subtitle edge cases:** multi-format audio groups, forced/default
   subtitle flags, subtitle visibility command mapping, and explicit software
   decoder selection for `HwDecMode::Off` (currently degraded warning).
3. **Capability hardening:** adopt `HostBridge`/`HostSession` for shared
   sequence/generation validation diagnostics (`HostEventStatus`) and expose
   `UiCapabilitySnapshot` semantics to the Kotlin UI directly; confirm
   `supports_network`/cleartext policy with the owner.
4. **Build/CI beyond compile:** add cargo-ndk cross-build + 16KB ELF check and
   unsigned APK artifact handling if Beacon/Helm policy allows; decide wrapper
   JAR strategy or keep pinned Gradle setup action.
5. **Release/CI approvals:** Play Console/account ownership, F-Droid evaluation,
   and `release-android.yml` approval after device testing.
