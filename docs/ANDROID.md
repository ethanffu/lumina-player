# Android platform (`docs/ANDROID.md`)

Status: **P1 basic playback loop and W-A1/W-A2 Android P2 work are merged on
`main` (PR #102, #128 and #148; baseline `8d85e37`). The latest Skiff quick-fix
slice completes Android P1/P2 en/zh-CN locale coverage (P1 `values-zh-rCN`
resources, localized shortcut key labels and localized wire/group tokens),
honestly enables the `locale`/`themesLocale` capability flags, adds the pinned
Media3 HLS module (`media3-exoplayer-hls` 1.6.1) for direct HTTP/HTTPS/HLS
playback under the owner-approved yt-dlp exemption rule, and refreshes the
Skiff-owned platform docs. Host Rust checks (38 tests), Gradle/JVM + Robolectric
tests (119 debug / 111 release; Compose focused-child, P1 locale, P2 screen and
playlist-confirmation UI tests are debug-only), Android lint and unsigned debug
APK assembly are locally verified; CI checks are watched on the quick-fix PR.
Android device/JNI-on-device/Media3/SAF/MediaSession/subtitle rendering/library
scan/HLS runtime behavior remains UNVERIFIED.**
This document covers the Android phone/tablet platform owned by Skiff (Android
platform lead), based on `main` at `8d85e37` (post-#148 W-A2 merge; W0 shared
contracts and W-A1 PR #128 merged: Compass parity capabilities, Keel
mobile-core 35-flag mirror/FFI schema, Prism i18n/theme tokens, Chord engine
capabilities, Anchor Linux acceptance, Beacon testing docs; it also includes
the earlier P1 Android loop, `android-check`/`android-build` CI jobs and OHOS
P1).
The implementation stays inside `android/**`, `crates/lumina-backend-android/**`,
`crates/lumina-android-bridge/**`, `packaging/android/**` and `docs/ANDROID.md`.

## 1. What exists on `main` (P1 + W-A1/W-A2 P2 + quick fixes)

| Path | Contents | Status |
| :--- | :--- | :--- |
| `android/` | Kotlin + Jetpack Compose player shell with W-A1/W-A2 P2 additions and locale/HLS quick fixes: shared-catalog-generated i18n (`i18n/LuminaStrings.kt` + Gradle `generateSharedI18nCatalog` from `crates/lumina-ui/assets/i18n_catalog.tsv`), complete P1 `values/strings.xml` + `values-zh-rCN/strings.xml` resources resolved through the in-app locale (`luminaResourceString`), localized shortcut key labels and wire/group tokens, theme/accent tokens (`theme/LuminaThemeTokens.kt`, `ui/LuminaTheme.kt`), external subtitle parser/style/scanner/repository (`subtitle/**`), Media3 `SubtitleConfiguration` external track attach + `SubtitleView` styling, shortcut mapping/focus dispatcher (`input/ShortcutMapping.kt`), W0 capability/exemption models (`capability/CapabilityModels.kt`), persisted appearance/locale/subtitle style/library-view preferences, Settings/Queue/Player plus P2 Library/History/Saved/Favorites/Search screens (`ui/P2Screens.kt`, `ui/P2StateReducers.kt`), Keel-model-mirrored content DTOs/M3U codec/repository (`content/**`), SAF-tree/local-folder scanners + metadata probe, direct URL validation (`player/DirectUrl.kt`), pinned Media3 HLS module (`media3-exoplayer-hls` 1.6.1) wired into `Media3Host` for `.m3u8` playback/seek/validation, JVM + Robolectric tests under `src/test/` (debug-only Compose UI tests under `src/testDebug/`); retained `MainActivity`, `LuminaApp`, `PlayerScreen`, `PlayerViewModel`, `PlayerPreferences`, `player/Media3Host.kt`, basic `playback/LuminaMediaSessionService.kt`, JNI `LuminaBridge`/`BridgeManager`/`BridgeCodec`, SAF multi-document media picker + single-document subtitle picker + document-tree folder picker + M3U import/export pickers, URL dialog, transport/volume/speed/track/queue controls, fullscreen + orientation handling | **Locally verified** via `gradle test lint assembleDebug` (119 debug / 111 release JVM+Robolectric tests across 34/31 classes + lint + unsigned debug APK); P1/W-A1/W-A2 were CI-verified on earlier PRs (#102/#128/#148); device/JNI/SAF/rendering/persistence/HLS runtime **UNVERIFIED** |
| `crates/lumina-backend-android/` | Pure-Rust Media3/ExoPlayer contract backend implementing `lumina_core::PlaybackBackend`: narrow shared `PlaybackCapabilities` override (`ExternalSubtitles`/`SubtitleStyle`), local `ExoPlayerCapabilities` JSON, wire DTOs + ops (`set_audio_track`, `set_subtitle_track`, `add_external_subtitle`, `update_subtitle_style`), `AddExternalSubtitle`/`UpdateSubtitleStyle` command translation, queue `SortQueue`/`ReverseQueue`/`DeduplicateQueue` and history `DeleteHistory`/`ClearHistory` bridge actions, W0 35-flag parity projection (declaring `subtitle_basic_styling`, `library_scan`, `library_resume`, `history`, `playlists`, `favorites`, `search`, `themes` and `locale`) + three fixed deny exemptions + 18 explicit degrade decisions (`parity.rs`), command mapping/degraded policy, load/stop generation sequencing, bridge projections + T4/W0 capability metadata, host tests | **Verified on Linux host** via `cargo test -p lumina-backend-android --locked` (38 tests) |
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
        MainActivity.kt                          # Compose host, SAF pickers (media/subtitle/tree/M3U), URL entry, fullscreen/orientation, notification permission, service start
        bridge/LuminaBridge.kt                   # external funs, tolerant System.loadLibrary, init(dataDir, configDir)
        bridge/BridgeManager.kt                  # app-scoped background JNI dispatcher + polling ticker + StateFlow
        bridge/BridgeCodec.kt                    # pure JSON action/op/event codec (JVM testable)
        bridge/PlayerPreferences.kt              # SharedPreferences volume/speed/last source/appearance/subtitle/library view
        model/PlayerModels.kt                    # snapshot/playlist/track/HostOp models + PlayerTime/playbackKey helpers
        content/P2Models.kt                      # Keel-mirrored P2 DTOs, resume rules, source/media classifiers, M3U codec, snake_case JSON
        content/LibraryScanner.kt                # local folder + SAF document-tree scanners, MediaMetadataRetriever probe seam
        content/ContentRepository.kt             # fsync+atomic-replace JSON app-storage library/history/playlists/favorites/search repository
        content/PlaybackProgressTracker.kt       # throttled snapshot -> history/resume update tracker
        player/Media3Host.kt                     # ExoPlayer owner, op executor, HLS/direct URL validation, track discovery/selection, event reporter
        player/DirectUrl.kt                      # pure direct http/https/HLS URL validation and .m3u8 detection
        playback/LuminaMediaSessionService.kt    # Media3 MediaSessionService skeleton (shared ExoPlayer)
        ui/PlayerViewModel.kt                    # AndroidViewModel state holder + action dispatch mapping + P2 repository wiring
        ui/PlayerScreen.kt                       # Compose player/controls/tracks/queue/settings UI
        ui/P2Screens.kt                          # Library/History/Saved/Favorites/Search Compose screens + P2 actions
        ui/P2StateReducers.kt                    # pure P2 filter/search/notice reducers + selectors
      res/values/strings.xml                     # P1 UI strings (en base; shared P2 labels come from Prism catalog)
      res/values-zh-rCN/strings.xml              # complete Simplified Chinese P1 UI resources
      jniLibs/<abi>/liblumina_android_bridge.so  # generated by cargo-ndk (gitignored)
    src/test/java/io/github/ethanffu/luminaplayer/
      model/{PlayerTimeTest,PlaylistStateTest}.kt
      bridge/{BridgeCodecTest,BridgeCodecP2Test,PlayerPreferencesRobolectricTest}.kt
      i18n/LuminaI18nCoverageTest.kt
      player/DirectUrlTest.kt
      content/{KeelP2ModelsTest,LibraryScannerTest,ContentRepositoryTest,PlaybackProgressTrackerTest,AndroidLibrarySupportRobolectricTest}.kt
      capability/{CapabilityPayloadTest,CapabilityPayloadWA2Test}.kt
      input/{ShortcutMappingTest,ShortcutKeyEventRobolectricTest}.kt
      player/{ExternalSubtitleSelectionTest,Media3HostRobolectricTest}.kt
      subtitle/{SubtitleDiscoveryTest,SubtitleParserTest,SubtitleStyleTest,AndroidSubtitleRepositoryRobolectricTest}.kt
      theme/LuminaThemeTest.kt
      ui/{PlayerStateReducersTest,P2StateReducersTest}.kt
    src/testDebug/java/io/github/ethanffu/luminaplayer/ui/
      {PlayerShortcutRootRobolectricTest,P2ScreensRobolectricTest}.kt  # debug-only Compose/Robolectric UI tests

crates/lumina-backend-android/                  # pure-Rust contract backend (Skiff)
  src/{lib,exoplayer,backend,bridge,parity}.rs
  tests/{backend_contract,bridge_contract,wire_contract}.rs

crates/lumina-android-bridge/                   # JNI cdylib (Skiff)
  src/lib.rs                                    # JNI exports, singleton state, AppPaths init, MobileError mapping

packaging/android/                              # build wrapper + packaging notes (Skiff)
  build.sh, README.md
```

Design invariants:

- **Kotlin/Compose is the Android UI.** GPUI (`lumina-ui`) is desktop-only and
  is not reused on Android. Shared P2/P3 labels resolve Prism catalog Key ids
  generated from `crates/lumina-ui/assets/i18n_catalog.tsv`; P1 labels resolve
  `res/values/strings.xml` or `res/values-zh-rCN/strings.xml` through the active
  in-app locale (`luminaResourceString`), and Android-only key/wire/group copy
  lives in `PlatformStringKey` (en/zh_CN). Follow System / English / 简体中文
  updates the effective UI immediately; folding all P1 keys into the shared
  catalog remains an optional Prism follow-up.
- **Rust owns playback core state; the Android shell owns Android content
  storage.** `PlaybackController`, `Config::load_from`, `LibraryDb::open`, and
  playback queue/history/metadata stay in `lumina-core`. The JNI bridge passes
  explicit app-private directories (`filesDir/lumina/data`,
  `filesDir/lumina/config`) and installs them through
  `lumina_core::init_app_paths(AppPaths)` (cache defaults to
  `dataDir/cache`, temp to `cacheDir/tmp`), so `directories::BaseDirs` is never
  needed on Android. For P2 library/history/playlists/favorites/search the
  Android shell persists its own app-private JSON store
  (`filesDir/lumina/p2_content.json`) because the shared core library scanner
  and M3U APIs take host `Path`s (SAF `content://` tree items cannot be synced
  through them) and Keel's Rust P2 models are not exposed over the JSON bridge
  yet; the Kotlin DTOs/JSON mirror the Keel model fields and resume/search
  rules, and this shared-layer gap is recorded in §11.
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
`media3-exoplayer-hls`, `media3-ui`, `media3-session`) behind the pure-Rust
`ExoPlayerBackend` contract,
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
  media is opened exclusively through SAF (`OpenMultipleDocuments` for
  multi-select open/add-to-queue, `OpenDocument` for subtitles/M3U import,
  `OpenDocumentTree` for library folders, `CreateDocument` for M3U export).
  MediaStore collection scanning is therefore intentionally not enabled; the P2
  library uses SAF document-tree and app-readable local-path sources (§4.2).
- `android:usesCleartextTraffic="true"` is set so plain `http://` test URLs
  work alongside `https://`; HTTPS remains recommended and cleartext handling
  may be revisited with an explicit network security policy before release.

### Local media and URL entry

- SAF picker (`OpenMultipleDocuments`, MIME `*/*`) grants read access to selected
  `content://` URIs; `PlayerViewModel.onLocalMediaPicked` calls
  `ContentResolver.takePersistableUriPermission(uri, FLAG_GRANT_READ_URI_PERMISSION)`
  for every item (non-persistable providers are tolerated with the session
  grant) and dispatches `open_sources` / `enqueue_sources`. `BridgeCodec` emits
  `{"uri": ...}` for sources containing a URI scheme and `{"local_path": ...}`
  for plain absolute filesystem paths (matching core `MediaSource::storage_uri`
  keys); the P2 library folder picker (`OpenDocumentTree`), M3U import/export
  pickers and local-path folder entry are described in §4.2.
- URL dialog and `PlayerViewModel.openUrl` validate `http://`/`https://` via
  `DirectUrl.normalize` (non-blank host, no whitespace/control characters,
  rejects malformed URLs and non-HTTP(S) schemes), then dispatch core `open_url`
  with `{"url": ..., "enqueue": false}`; core validates and loads the URI.
  Direct media URLs and HLS playlists (`.m3u8`, including query strings) are
  accepted without yt-dlp resolution.
- `Media3Host.resolveSourceUri` accepts `content://`, `file://`, `http://`,
  `https://` and absolute local paths (`Uri.fromFile`), validates HTTP(S) URLs
  with `DirectUrl`, and tags `.m3u8` items with
  `MimeTypes.APPLICATION_M3U8` so Media3's HLS module handles manifests and
  media segments. Raw file descriptors are rejected with `android: file
  descriptor sources are not supported by the Media3 host`; the capability
  projection declares `supports_fd = false`.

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
  speed, the last opened source URI/URL, appearance/locale/subtitle style and
  the P2 library view mode; saved volume/speed are re-applied once after bridge
  init, and the last source is shown as a "Resume last source" action.
  `AudioTrack`/`SubtitleTrack` selections are restored per file by core resume
  entries; core `Config`/SQLite queue/history/resume data live in the injected
  sandbox directories, while the Android P2 content store lives in
  `filesDir/lumina/p2_content.json` (§4.2).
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
- On `load`: validates source, sets `MediaItem` (HLS MIME type for `.m3u8`) +
  title metadata with optional start position, enables auto-play
  (`playWhenReady = true`), applies stored volume/speed and calls `prepare()`. `STATE_READY` emits one `prepared` event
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

## 4.1 W-A1 P2 implementation (Android)

Status: **merged on `main` (PR #128; CI green there) and extended by PR #148
and the locale/HLS quick-fix follow-up; Rust host tests, plain-JVM JUnit tests
and Robolectric tests cover the code paths, while device/Media3/SAF/rendering
runtime remains UNVERIFIED.**

### External subtitle discovery, loading and basic styling

- **Discovery (`subtitle/SubtitleDiscovery.kt`)**:
  - Local filesystem media (`local_path` or `file://`) scans the sibling directory for
    `<media>.srt/.vtt/.ass/.ssa` and `<media>.<lang>.<ext>` sidecars, extracts a simple
    language tag (e.g. `en`, `zh-Hans`, ignoring `forced`), scores exact matches (100)
    above language matches (90) / modifier-only matches (80), rejects malformed/duplicate
    candidates and reports `NOT_FOUND` when the directory has no matches.
  - SAF single-document `content://` media reports `UNSUPPORTED_SAF` honestly: a single
    document URI has no directory-enumeration contract (SAF tree URIs are required for
    child listing), so the UI explains the limitation and offers the manual SAF subtitle
    picker instead of pretending no sidecars exist.
  - Direct `http(s)` media reports `UNSUPPORTED_NETWORK` (sidecar discovery needs a local
    directory); the manual subtitle picker/direct URL flow remains available.
  - Shared-contract gap handling: shared core `PlaybackCommand::AddExternalSubtitle`
    accepts `PathBuf`. Local `file://` candidates are converted back to filesystem paths
    and dispatched through the bridge/core `add_external_subtitle` action and Media3 host
    op. SAF `content://` subtitle picks stay inside the shell/Media3
    `SubtitleConfiguration` boundary and never touch the filesystem path contract; no
    shared contract change was required.
- **Parser (`subtitle/SubtitleParser.kt`)**: pure-Kotlin SRT/WebVTT/ASS/SSA parsing
  (BOM/CRLF normalization, comma/dot timestamps, WebVTT headers/NOTE/STYLE/REGION blocks,
  cue settings/markup stripping, ASS/SSA `[Events]`/`Format:`/`Dialogue:` ordering and
  override tag stripping, cue lookup, safe empty-document warnings). Used for subtitle
  validation/cue checks when picking files and covered by JVM tests.
- **Android I/O (`subtitle/AndroidSubtitleRepository.kt`)**: SAF `OpenDocument` or local
  file reading through `ContentResolver`/`File`, 5 MB size cap, display-name query,
  format/language detection and parse failures returned as `Result` (never crash).
- **Media3 wiring (`Media3Host.kt`)**: `setExternalSubtitle` / `add_external_subtitle`
  builds a Media3 `MediaItem.SubtitleConfiguration` with `C.SELECTION_FLAG_DEFAULT`
  (local `file://` or SAF `content://`), rebuilds the current MediaItem preserving
  position/play state, marks those tracks `external=true` through `lumina-ext:` ids,
  and explicitly selects the newly attached external text group after rebuild via
  `ExternalSubtitleSelection` + `TrackSelectionOverride` (clearing embedded text
  overrides and keeping `TRACK_TYPE_TEXT` enabled). The SAF path no longer dispatches
  `set_subtitle_track(null)` (which would disable all text tracks including the sidecar).
  `external_filename` is populated with the absolute local path for `file://`
  attachments so core `selected_external_subtitle_path` can bind them; SAF `content://`
  subtitles keep `external_filename=null` because shared core takes a filesystem
  `PathBuf` (explicit documented gap, shell/Media3-side selection works).
- **Basic styling (`subtitle/SubtitleStyle.kt`, `PlayerScreen.applySubtitleStyle`)**:
  Compose Material3 controls and persisted SharedPreferences JSON for font scale
  (50–300%), vertical position/margin (0–50%), text color (#RRGGBB swatches), outline
  on/off, background box opacity (0–100%), bold, plus Default/Large/HighContrast presets
  matching the shared mobile `SubtitleStyle`/`SubtitleStylePreset` contract. Style is
  applied to Media3 `SubtitleView` via `setFractionalTextSize`,
  `setBottomPaddingFraction`, `CaptionStyleCompat` foreground/background/outline edge
  and bold `Typeface`. Core `UpdateSubtitleStyle` is translated to an
  `update_subtitle_style` host op and applied to persisted UI style.
- **Host limitation fallback (honest)**: Media3 `SubtitleView` has no independent
  top/middle alignment or full libass layout control; alignment/position is approximated
  through vertical margin/bottom padding fraction, and full ASS/SSA authored styling is
  not recreated (basic subtitle styling only). Media3 still parses/renders SRT/VTT/ASS
  through its text renderer, so unsupported/exotic cues degrade to the Media3 text track
  rather than crashing. Rendering pixels/fonts/ASS remain UNVERIFIED on device.

### Themes / locale

- **Theme tokens (`theme/LuminaThemeTokens.kt`, `ui/LuminaTheme.kt`)**: persisted
  System/Dark/Light `ThemeMode` and six accent palettes (sky/violet/emerald/amber/
  rose/coral) using RGBA values from Prism's `theme_tokens.tsv` (`accent.*` and
  `surface.*` tokens), mapped into Compose Material3 light/dark `ColorScheme` and
  applied in `MainActivity` via `LuminaPlayerTheme`.
- **Locale (`i18n/LuminaStrings.kt`)**: persisted Follow System / English / 简体中文
  preference resolves to English or zh_CN from the system language tag; P2 labels,
  controls and exemption explanations resolve Prism i18n catalog Key ids
  (`P2SubtitleDiscovery`, `P2SubtitleStyling`, `P2ThemeLocale`, `P2KeyboardShortcuts`,
  `Exempt*`, `Capability*`, etc.). Android does **not** check in a forked catalog:
  Gradle task `generateSharedI18nCatalog` in `android/app/build.gradle.kts` reads the
  single source `crates/lumina-ui/assets/i18n_catalog.tsv` and generates
  `SharedI18nCatalog.kt` under `build/generated/sharedI18n/kotlin/` for every build/test.
  A sync test compares the generated English/zh_cn maps against the shared TSV (fails,
  rather than skips, if the TSV is absent) and compares **all** accent, surface and text
  tokens against `theme_tokens.tsv`. Platform-only SAF/network limitation strings have a
  tiny localized table in `LuminaStrings.platform` and are not shared-catalog keys.
  The locale quick-fix adds complete `res/values-zh-rCN/strings.xml` P1
  coverage, resolves all P1 resources through `luminaResourceString` using the
  active in-app locale, and localizes shortcut key labels plus displayed
  source/format/group/exemption-reason tokens through `PlatformStringKey`.
  `LuminaI18nCoverageTest` verifies en/zh_CN coverage of every P1 resource key,
  every P2 Prism catalog key used by Android, every platform string and all
  wire/group token mappings; therefore the `locale` parity flag is enabled
  honestly (see capability section below).

### Keyboard / pointer / focus shortcuts

- **Pure mapping (`input/ShortcutMapping.kt`)**: keycode constants mirror Android
  `KeyEvent` values; mapping covers play/pause (Space, media play/pause/play/pause
  keys), seek −/+5s (J/L, media rewind/fast-forward), volume ±5% (Volume keys, −/=),
  mute (M), fullscreen (F), queue (Q), settings (S), cycle screens (E),
  next/previous (media keys), and Esc/Back (`BACK_OR_EXIT_FULLSCREEN`). Ctrl/Alt/Meta
  chords are left to the platform. D-pad center/directions and Tab are intentionally
  NOT mapped so Compose focus navigation/activation for child controls and modals is
  never stolen.
- **Focus/back dispatch (`ShortcutDispatcher`, `PlayerShortcutRoot`)**: preview key
  handling is gated on the root player surface itself being the active focus target
  (`onFocusChanged.isFocused`) and no dialog being open; when a child button, input or
  modal is focused the root returns false and the focused control keeps Space/D-pad/
  Tab/Enter behavior. Back/Esc exits fullscreen first, otherwise returns a non-player
  screen to Player, and is left unhandled on Player root for system back. `PlayerScreen`
  requests root focus on launch, uses `FocusRequester`/`focusable()`/
  `onPreviewKeyEvent` and `BackHandler` for fullscreen/non-player back; the shortcut
  reference card lists the actual mapped key labels via `ShortcutMapping.helpEntries()`
  with locale-aware `ShortcutMapping.keyLabel(keyCode, locale)` (en/zh_CN).
  Robolectric tests pin our keycode constants to real `android.view.KeyEvent` values,
  dispatch real key events through the focus-aware dispatcher, and a debug-variant
  Compose/Robolectric test focuses a child control and verifies Space reaches the child
  rather than triggering the root shortcut (plus root-focused dispatch and dialog
  blocking). Shortcut parity remains conservatively degraded because pointer/trackpad
  gestures, shortcut editor and command palette are not implemented.

### Capability honesty + exemption degrade

- **Rust projection (`crates/lumina-backend-android/src/parity.rs`)** mirrors all 35
  shared `ParityFeature` keys in canonical order and embeds an additive
  `AndroidParitySnapshot` in `nativeInit`, `nativeBridgeHealth`,
  `nativeCapabilities` and `BridgeSnapshot`:
  - `parityCapabilities.features`: declares the implemented shell flags
    `subtitle_basic_styling`, `library_scan`, `library_resume`, `history`,
    `playlists`, `favorites`, `search`, `themes` and `locale` in canonical order.
    Partial implementations remain deliberately out of the declared list:
    `subtitle_discovery` stays off because normal Android media selection is SAF
    single-document `content://` where sidecar sibling scanning is unsupported
    (manual picker works); `shortcuts` stays off because pointer/trackpad
    gestures, shortcut editor and command palette breadth are not implemented;
    `media_session`, background audio/mini player, audio/video/HDR and the P3
    non-exempt flags remain off/false.
  - `p2Capabilities`: legacy derived camelCase aliases report
    `mediaLibrary=true`, `historyPlaylistsFavoritesSearch=true` and
    `themesLocale=true` (because `locale` is now enabled); `backgroundAudioMiniPlayer`,
    `mediaSession` and `keyboardPointerShortcuts` stay false.
  - `exemptions`: fixed camelCase deny flags `glslShadersMpvFilters`,
    `ytdlpStreamResolution`, `ffmpegCliDependentFeatures`, always `supported=false`
    with fixed owner-approved reason/reasonKey (`mobile.exempt.*`). Direct
    HTTP/HTTPS/HLS playback is not exempt and is covered by the Media3 HLS module;
    yt-dlp resolution stays denied.
  - `degradeDecisions`: all 18 canonical groups are emitted; `media_library`,
    `history_playlists_favorites_search` and `themes_locale` are `supported=true`,
    while remaining non-exempt groups carry `disable` +
    `mobile.capability.unsupported` and fixed exemptions carry their exact
    owner-approved reason/key/id (`...subtitle burn-in and embedded transcript
    extraction` matches Keel's `UiExemptFeature::reason()`).

  A Rust conformance test reads `crates/lumina-ui/assets/parity_feature_keys.tsv` and
  verifies all 35 `PARITY_FEATURE_KEYS` names/order, plus exact exemption reasons.
- **Kotlin projection (`capability/CapabilityModels.kt`, `BridgeCodec.parseCapabilityState`)**:
  `BridgeManager` parses init capabilities into UI state; snapshot parsing also accepts
  the same fields; unknown T2/parity strings are preserved; missing fields default off;
  canonical `parityCapabilities` always takes precedence over legacy `p2Capabilities`
  and P2 aliases are derived from canonical flags. Explicit wire claims of exemption
  `supported=true` are coerced to `false` both in the `exemptions` map and in
  `degradeDecisions` fixed exemption groups (with fixed reason/key/disable action).
- **UI degrade**: Settings shows Theme/Locale, Subtitle appearance, Shortcuts help
  labels, and an Exemptions card that does **not** hide exempt items by absence —
  each fixed exemption has a disabled `ExemptActionUnavailable` control plus Prism
  explanation keys (`ExemptShadersTitle/Unavailable/Hint`,
  `ExemptYtdlpTitle/Unavailable/Hint`, `ExemptFfmpegTitle/Unavailable/Hint`,
  `ExemptDisabledNote`) and its `reasonKey`; all unsupported degradation decisions
  (including conservative partial groups) are listed as disabled controls with
  localized group labels (`LuminaStrings.capabilityGroupLabel`) and
  `CapabilityBackendUnsupported`; raw group/reason wire keys are not shown. No exempt path is executed or silently skipped, and
  malformed capability/snapshot payloads fall back to conservative defaults without
  crashing. Existing backend unsupported commands keep one-time warning degradation
  (and hard chapter seek remains an explicit error).

## 4.2 W-A2 P2 implementation (Android media library / history / playlists / favorites / search)

Status: **merged on `main` (PR #148, merge `db35ea5`; CI green on PR #148 run
`50450728119`) and verified locally with Rust host tests, plain-JVM JUnit tests,
Robolectric tests and debug Compose UI tests; device/MediaStore/SAF-provider/
MediaMetadataRetriever/persistence-across-process-death runtime remains
UNVERIFIED.**

### Sources, scanning and metadata

- **Source classifier (`content/P2Models.kt::LibrarySourceClassifier`)**:
  `content://.../tree/...` document-tree URIs -> `SafTree`; `file://` URIs and
  absolute local paths -> `LocalPath`; `content://media/...` -> explicit
  `MEDIA_STORE_URI` unsupported reason; non-tree `content://` document URIs ->
  `SINGLE_DOCUMENT_URI`; `http(s)` -> `NETWORK_URI`; other schemes/relative
  paths -> unsupported. The UI explains unsupported sources with localized
  platform copy instead of mis-scanning them.
- **SAF tree scan (`SafTreeScanner` + `AndroidDocumentTreeEnumerator`)**:
  `MainActivity` launches `OpenDocumentTree`, takes persistable read permission
  when the provider allows it, and persists the tree URI. The Android
  enumerator queries `DocumentsContract` child documents
  (`document_id`/`display_name`/`mime_type`/`size`/`last_modified`) and builds
  child document URIs with `buildDocumentUriUsingTree`; the pure scanner walks
  recursively, skips hidden names, caps depth at 16, guards repeated document/
  directory IDs, classifies media by extension/MIME, sorts deterministically
  and reports failures without pruning existing entries.
- **Local path scan (`LocalFolderScanner`)**: supports app-readable absolute
  directories (entered in the library dialog) with the same hidden/depth-sort/
  classification rules, canonical-path visited-directory cycle guard and
  per-entry size/modified metadata. Android direct-path access is limited to
  locations the app process can actually read; SAF tree scanning is the normal
  folder source and MediaStore is not used because the manifest declares no
  storage permissions (documented policy, not a hidden claim).
- **Metadata probe (`AndroidMetadataReader`)**: best-effort
  `MediaMetadataRetriever` duration/width/height extraction for local paths and
  `content://` URIs with size/modified from the filesystem/SAF columns; probe
  failures return null and never fail the scan. Title is derived from the
  display name stem; kind is movie/episode (episode pattern)/audio/other.
  Scanning/probing runs on `Dispatchers.IO`; there is no separate background
  watcher or incremental fingerprint worker yet (rescan is explicit, including
  rescan-all), which is recorded as deferred below.

### Persistence, resume rules and Keel/Compass compatibility

- **App storage (`content/ContentRepository.kt`)**: `P2ContentRepository`
  persists folders, scanned library entries, history, saved playlists,
  favorites and scan status atomically to
  `filesDir/lumina/p2_content.json` (fsynced temp file in the same directory,
  then atomic `Files.move` replace where supported with replace-existing
  fallback that never deletes the previous document first; a failed replace
  cleans the temp file, records `persistenceError`, and leaves the previous
  document readable). Corrupt/unreadable storage degrades to an empty state
  with an error string instead of crashing. `ScanProgress` is transient/updated
  by explicit scan operations and is not needed across restarts. Removing a
  folder removes only its membership/items not covered by another folder;
  rescanning preserves playback positions, last-played timestamps and favorite
  flags; removing a library item or folder leaves independent history/favorites
  intact. The repository is constructed off the main thread on `Dispatchers.IO`,
  all mutations run on IO, and playback progress is queued to a single
  background writer so JSON serialization/lock waits never block the UI thread.
- **Keel model mirroring**: `content/P2Models.kt` mirrors Keel's
  `models::{library,history}` DTOs with canonical snake_case JSON keys
  (`LibraryEntry`, `LibraryResumePoint`, `LibraryScanProgress`, `HistoryEntry`,
  `PlaylistEntry`, `Playlist`, `FavoriteEntry`, `SearchQuery`, `SearchHit`,
  `SearchResultSet`), validation rules (non-empty ids/title/uri, position
  within known duration, unique `media_id` per playlist, timestamp ordering,
  search limit default 50/max 500), enum wire ids and `progress_percent`
  semantics. A JVM test compares the serialized keys against
  `crates/lumina-mobile-core/docs/mobile-p2p3-ffi-schema.json` so drift fails
  locally. The shared Rust models are not yet exposed through the JSON bridge
  and shared `lumina-core` library/M3U APIs take host `Path`s, so Android keeps
  this mirror + app-private store; that shared-layer gap is tracked in §11
  rather than edited outside Skiff-owned paths.
- **Resume rules**: `ResumeRules` mirrors core `resume_decision`/Keel: positions
  inside the first 5 s or the last 10 s are never resumable; unknown duration
  applies only the start margin; progress percentage clamps 0..100. Opening a
  library/history/favorite/search item dispatches `open_sources` with the
  stored `content://` URI or absolute `local_path`; core's SQLite resume entry
  for the same storage key then loads at the saved position (Rust bridge test
  `android_bridge_resume_uses_core_rules_for_content_uri_sources` pins the
  content:// first-5s/last-10s resume behavior through `execute_action`).
  History/remove/clear actions dispatch core bridge `delete_history` /
  `clear_history` in addition to updating the Android store, so the core SQLite
  resume row is deleted/cleared consistently and reopening starts at 0; the
  Android mirror also resets matching library progress/last-played state
  (`delete_and_clear_history_actions_remove_core_sqlite_resume_rows` and
  repository tests). `PlaybackProgressTracker` observes bridge snapshots via
  the pure `observeSnapshot` conversion, flushes on source switch,
  play/pause/stop transitions and at ~5 s position deltas, never emits during
  repeated `loading`-at-zero observations, and updates both history
  (newest-first) and the matching library item's progress/completion
  indicator. Opening content from the library uses the existing
  controller/Media3 path unchanged.

### UI and features

- **Screens/navigation (`ui/P2Screens.kt`, `input/ShortcutMapping.kt`)**:
  `AppScreen` now includes Library, History, Saved, Favorites and Search in
  addition to Player, Queue and Settings (E still cycles screens; Q/S toggles
  still work). Each screen renders localized Prism catalog key ids via
  `luminaString`/`LuminaStrings`, Material3 theme tokens and localized
  empty/no-result states (`LibraryNoFolders*`, `LibraryNoItems*`,
  `HistoryEmpty*`/`HistoryNoMatches*`, `FavoritesEmpty*`/`FavoritesNoMatches*`,
  `SavedEmpty*`, `GlobalSearchNoResults*`), plus a dismissible P2 notice banner.
- **Media library**: SAF folder add, local path add dialog, rescan/rescan-all,
  folder/item remove, grid/list toggle (persisted in `PlayerPreferences`),
  library text filter and All/Video/Audio kind filter, metadata card with
  kind/duration, favorite toggle, add-to-playlist chooser (existing playlist or
  create-and-add), resume label/progress bar for resumable items, and loading/
  failed scan indicators with localized notices. List mode is available for
  compact screens; thumbnails are intentionally placeholder metadata cards
  (`MediaMetadataRetriever` frame extraction remains UNVERIFIED/deferred, so no
  thumbnail claim is made).
- **History**: newest-first list with progress/position/duration detail,
  text filter, remove entry and clear-history confirmation dialog; entries
  update from playback snapshots and support content:// URIs, local paths and
  network URLs. Remove/clear updates both the Android store and core SQLite
  playback history/resume rows.
- **Saved playlists**: create, create-with-item, rename, delete, append,
  replace-with-queue (`replacePlaylistEntries`), remove item, reorder item
  (up/down), Play All, filter, M3U import via SAF `OpenDocument` and M3U export
  via SAF `CreateDocument`; destructive replace and delete actions are guarded
  by `AlertDialog` confirmations (`PlaylistOverwriteTitle`/`PlaylistOverwriteHint`
  + Save/Cancel and Remove/Clear/Cancel) and notices cover empty/duplicate/
  invalid names/M3U failures. `M3uCodec` parses/formats CRLF `#EXTM3U`/`#EXTINF`,
  comments, duplicate entries, absolute/URI/relative paths (repository
  `baseDir` support) and round-trips durations/titles; raw-byte import decodes
  UTF-8 BOM, UTF-16 LE/BE BOM, strict UTF-8 and GB18030/GBK fallback matching
  core `decode_lyrics_bytes`. Because a SAF-picked M3U has no exposed
  filesystem base directory, relative entries remain relative on SAF import,
  and CUE range tags (`#EXTVLCOPT:start-time/stop-time`) are not represented in
  the Keel P2 `PlaylistEntry` model; both limitations are documented and do not
  change the `playlists` capability claim for saved-playlist CRUD/search/resume
  and M3U titles/URIs/durations (absolute paths, content:// and http(s) URIs
  work).
- **Favorites**: toggle add/remove from library items (and sync the library
  row's favorite flag), filter list, Play All (opens the filtered entries),
  remove favorite and empty/no-match states.
- **Global search**: Search screen merges current queue, library, favorites,
  history and saved playlist entries (including playlist-name matches) with
  deterministic category order, case-insensitive title/URI matching, localized
  category headings (`GlobalSearchQueue/Library/Favorites/History/Saved`),
  result count, Play/Enqueue actions and no-results states. `SearchQuery`
  library search supports kind/favorites-only filters, scoring, offset/limit and
  default/max bounds.
- **Queue controls**: Queue screen adds sort A–Z, sort duration descending,
  reverse and deduplicate buttons dispatching new bridge actions
  (`sort_queue`/`reverse_queue`/`deduplicate_queue`) that call core controller
  methods, persist the queue and preserve the cursor/item identity.
- **i18n/theme**: no new shared Prism catalog key was required; all P2 labels
  reuse existing catalog keys with en/zh_CN generated from
  `crates/lumina-ui/assets/i18n_catalog.tsv`. Android-only source/error
  explanations, shortcut key labels, source/format wire labels, capability
  group labels and exemption reason copy (`PlatformStringKey`) extend the
  localized platform table in en/zh_CN; P1 `strings.xml` has a complete
  `values-zh-rCN` translation and resolves through the active in-app locale.
  `LuminaI18nCoverageTest` checks every P1 resource and P2 catalog/platform key
  in both locales, and raw wire tokens are no longer displayed.

### Known deferred/partial items in this P2 slice

- MediaStore collection scanning, storage permissions, smart/custom playlists,
  library tags/watched filters, audio/artist/album grouping, background folder
  watcher/incremental fingerprint rescan, thumbnails/poster art,
  M3U write-back/relative-path resolution from SAF base dirs, M3U CUE range
  tags (`#EXTVLCOPT:start-time/stop-time` not present in Keel `PlaylistEntry`),
  and a separate background metadata worker are not implemented in W-A2;
  unsupported sources are explained and capability flags only claim the
  delivered P2 groups.
- Background audio/mini player, full media-session queue/notification/PiP
  integration, subtitle sidecar discovery over SAF single-document media and P3
  features remain staged off/degraded with their existing flags and
  explanations. P1/P2 en/zh_CN locale coverage is complete in the shell
  (runtime rendering on device remains UNVERIFIED).

## 5. Capabilities and gaps

`ExoPlayerCapabilities` (local JSON object) and the shared core
`PlaybackCapabilities` projection are aligned; `PlaybackBackend::capabilities()`
returns the narrow shared Android projection instead of `desktop_full`:

- `api_version`: `ANDROID_API_VERSION = 35` (`compileSdk`/`targetSdk` 35).
- `supported_commands`: `load`, `play`, `pause`, `toggle_pause`, `stop`,
  `seek_absolute`, `seek_relative`, `set_volume`, `set_mute`, `set_speed`,
  `set_audio_track`, `set_subtitle_track`, `resize_viewport`.
- Shared features: `network_uri_source`, `local_path_source` (also covers
  `file://`), `audio_track_selection`, `subtitle_track_selection`,
  `external_subtitles`, `subtitle_style`. Network URIs cover direct HTTP(S) and
  HLS (`.m3u8` via the pinned `media3-exoplayer-hls` module) media plus SAF
  `content://` media (core maps non-`file://` URIs to the network feature).
  `file_descriptor_source`, `volume_boost`, `screenshot`, `ab_loop` and all
  degraded libmpv feature families are **not** declared.
- `hwdec_modes`: `["auto-safe", "off"]`; `hwdec_capabilities()` returns the same
  modes via the shared projection. `SetHwDecMode(AutoSafe)` is accepted
  silently; other modes emit one degraded warning (ExoPlayer/MediaCodec selects
  decoding).
- `speed_range`: `0.25..=4.0`; `volume_max_percent`: 100 (ExoPlayer 0–1.0
  mapping, values above 100% clamped with a one-time warning).
- `supports_network: true`, `supports_fd: false`, `supports_surface: true`,
  `supports_track_select: true`, `supports_external_subtitle: true`,
  `supports_subtitle_style: true`, `supports_screenshot: false`,
  `supports_ab_loop: false`.
- W0 parity projection (updated for W-A2 + locale quick fix): canonical
  `parityCapabilities.features` declares `subtitle_basic_styling`, `library_scan`,
  `library_resume`, `history`, `playlists`, `favorites`, `search`, `themes` and
  `locale` in canonical order. Partial groups remain off/degraded with explicit
  explanation keys: `subtitle_discovery` (SAF single-document sidecar gap),
  `shortcuts` (pointer/editor/command-palette gap), `background_audio`/
  `mini_player`, `media_session` (P1 skeleton only), and every P3 flag. Derived
  legacy `p2Capabilities` aliases report `mediaLibrary=true`,
  `historyPlaylistsFavoritesSearch=true` and `themesLocale=true`, while
  `backgroundAudioMiniPlayer`, `mediaSession` and `keyboardPointerShortcuts`
  stay false; three fixed deny exemptions and 18 explicit degradation decisions
  are emitted with `media_library`, `history_playlists_favorites_search` and
  `themes_locale` supported and the remaining non-exempt groups/exemptions
  carrying `disable` + `mobile.capability.unsupported` or their fixed exemption
  reason/key.

Policy (same shape as the OHOS precedent, with `android:` prefixes):

- **Degraded one-time warnings** (`PlaybackEvent::Warning`, no `Err`): subtitle
  visibility/delay/codepage/cue seek, secondary subtitle tracks, audio
  delay/EQ/device/normalization/ReplayGain/gapless/channel mix/crossfade
  gain/visualizer, network config, deband/interpolation/GLSL shaders, frame step,
  video transform/adjustments/deinterlace/tone mapping/crop, preferred
  languages, A-B loop, and non-`AutoSafe` hwdec modes. `TakeScreenshot` emits
  `ScreenshotFailed` without erroring. `AddExternalSubtitle` and
  `UpdateSubtitleStyle` are translated to host ops instead of degrading.
- **Explicit backend errors** (`CoreError::Backend`): `SeekChapter` ("unsupported
  on Android ExoPlayer"). Audio/subtitle track selection is supported in P1 and
  maps to host ops.
- **Host `command_result` failures:** a failed `load` becomes `Error`; failed
  non-load ops (including invalid/unknown track ids) become `Warning`;
  errors/warnings are sanitized with an `android:` prefix; non-finite
  seek/volume/speed/start-position values are clamped/sanitized; stale
  generations and events before load are dropped.
- **T4/W0 capability response shape:** `nativeInit`, `nativeBridgeHealth`,
  `nativeCapabilities` and `BridgeSnapshot` keep all existing
  `ExoPlayerCapabilities` fields plus `playbackCapabilities` (shared
  `PlaybackCapabilities` JSON), `uiCapabilities` (snake_case
  `UiCapabilitySnapshot`-compatible shape: `features`, `unknown_features`,
  `hwdec_modes`, `volume_min`, `volume_max`, `speed_min`, `speed_max`,
  `revision`; unknown features preserved and bounds sanitized), and additive W0
  `parityCapabilities` / `p2Capabilities` / `exemptions` / `degradeDecisions`
  objects using camelCase Android nested keys. `BridgeSnapshot` also projects
  `capabilities`.

Known limitations / accepted deferred items (not hidden crashes; implemented P2
items are described in §4.1 and §4.2):

- **Subtitles:** local sidecar discovery + manual SAF subtitle picker + basic
  styling are implemented; automatic scanner cannot enumerate siblings for a
  SAF single-document `content://` media URI (explained, manual picker offered).
  Full ASS styling/alignment to independent top/middle positions, secondary
  subtitles, subtitle delay/codepage/cue seek, and P3 transcript/study tools
  remain degraded/not implemented; Media3 `SubtitleView` style mapping is a
  basic fallback, and real rendered subtitle/font pixels remain UNVERIFIED.
- **Media library/history/playlists/favorites/search:** Android W-A2 implements
  SAF document-tree and app-readable local-path library scanning, grid/list UI
  with resume progress, persistent history/playlists/favorites/global search,
  M3U import/export via SAF, and queue sort/reverse/deduplicate, with parity
  flags enabled accordingly. Explicitly deferred/exempt from this slice:
  MediaStore collection scanning (no storage permissions; source classifier
  explains the limitation), SAF single-document folder scanning, smart/custom
  playlists, library tags/watched state, audio artist/album grouping, background
  folder watcher/incremental fingerprints, poster/thumbnail extraction, separate
  background metadata worker, relative M3U resolution on SAF import (no
  base-directory access), and M3U CUE range tags (`#EXTVLCOPT:start-time/
  stop-time` absent from the Keel `PlaylistEntry` model).
- **Picture-in-picture/mini-player, full media-session queue/notification
  integration and P3 non-exempt features** (audio DSP, video transforms/HDR,
  thumbnails, danmaku, profiles/chapters/bookmarks, sleep timer/stats/continue
  watching) remain on the P2/P3 roadmap; capability flags stay off and UI does
  not present unsupported controls as working. `MediaSessionService` remains a
  P1 background/notification skeleton.
- **Exempt features:** GLSL shaders/mpv-only filters, yt-dlp stream resolution
  and ffmpeg CLI export/contact sheets/subtitle burn-in/embedded transcript
  extraction are shown as disabled/explained via Prism keys and the W0 deny
  flags; direct HTTP(S) and HLS (`.m3u8`) URLs play without yt-dlp through the
  pinned Media3 HLS module, while no yt-dlp resolution or new exemption was
  added.
- **Direct HTTP(S)/HLS URLs only** (no custom headers/proxy/network config,
  yt-dlp, or DRM); `content://` SAF URIs and local paths rely on Android
  MediaCodec/Media3 container support, so exotic formats/HDR/full ASS remain
  device-limited. HLS manifests/segments/seek behavior remains UNVERIFIED on
  device until exercised against real streams.
- **No file descriptor handoff** (`supports_fd=false`); P0 reserved fd support
  was replaced with an explicit error until a Media3-compatible fd data source
  exists.
- **Storage permissions:** SAF only; no `READ_EXTERNAL_STORAGE`/`READ_MEDIA_*`.
- **i18n:** P2 labels/controls/exemption explanations use the generated shared
  Prism catalog (English/zh_CN); P1 labels have complete `values-zh-rCN`
  resources resolved through the active in-app locale, and shortcut key labels,
  wire source/format tokens, capability group names and exemption reason copy
  are localized via `PlatformStringKey`. Folding P1 resource keys into the
  shared Prism catalog itself remains an optional shared follow-up; no new
  shared catalog key was required.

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

- **Actions:** `open_source`, `open_sources`, `enqueue_sources` (Kotlin sends
  `{"uri":...}` for scheme URIs and `{"local_path":...}` for plain absolute
  paths), `open_url` (`url`, `enqueue`), `play`, `pause`, `toggle_pause`,
  `stop`, `seek_absolute`, `seek_relative`, `set_volume`, `set_muted`,
  `set_speed`, `next_track`, `previous_track`, `set_repeat_mode`,
  `cycle_repeat_mode`, `play_index`, `remove_playlist_item`,
  `move_playlist_item`, `clear_playlist`, `set_audio_track` (`track_id`),
  `set_subtitle_track` (`track_id`), `resize_viewport` (clamped to 16384),
  `restore_saved_queue`, `sort_queue` (`sort_by`: `title_asc`/`title_desc`/
  `duration_asc`/`duration_desc`), `reverse_queue`, `deduplicate_queue`,
  `delete_history` (`uri`), `clear_history`, `set_hwdec`, `set_ab_loop`,
  `add_external_subtitle` (`path`).
- **Host ops:** `{seq, generation, op: "load"|"play"|"pause"|"stop"|"release"|
  "seek"|"set_volume"|"set_mute"|"set_speed"|"set_audio_track"|
  "set_subtitle_track"|"add_external_subtitle"|"update_subtitle_style", ...}`;
  load carries `source` and optional `start_position_secs`, track ops carry
  `track_id` (number or `null`), external subtitle carries `path`, style op
  carries `{scale, pos, color, border_size, border_color, bg_opacity, bold}`.
- **Host events:** `{generation, seq?, type: "prepared"|"state"|"position"|
  "buffering"|"completed"|"error"|"warning"|"tracks"|"command_result", ...}`.
- **Bridge events:** `state_changed`, `playlist_changed`, `history_changed`,
  `saved_playlists_changed`, `library_changed`, `favorites_changed`, `osd`,
  `notice`, `sleep_quit`, `sleep_suspend`, `sleep_lock`.
- **MediaSource:** `{"local_path":"/..."}`, `{"uri":"file:///..."}` /
  `content://...` / `http(s)://...` (including direct HLS `.m3u8` URLs),
  `{"file_descriptor":{"fd":n, "display_name":"..."}}` (parsed but rejected by
  the Media3 host).
  `BridgeSnapshot`/init/health/capabilities still embed additive W0
  `parityCapabilities`/`p2Capabilities`/`exemptions`/`degradeDecisions`; W-A2
  changes the declared parity feature list and supported degrade groups (§5).

Host tests in `crates/lumina-backend-android/tests/` cover action/event JSON
shapes (including W-A2 `sort_queue`/`reverse_queue`/`deduplicate_queue`,
`delete_history`/`clear_history`, the content:// core-resume first-5s/last-10s
bridge test and reopening at 0 after delete/clear, direct HLS `open_url`
reaching the load op while the fixed yt-dlp exemption stays denied),
`BridgeEvent` mapping,
snapshot projection + shared capabilities, track-selection/external-subtitle/
style ops, queue/viewport actions, T4/W0 capability metadata/sanitized UI
snapshot shape, 35-flag parity projection, fixed exemptions and 18 degradation
decisions, stale/duplicate/unknown sequence and closed-shutdown behavior. The
JNI entry points themselves have no host tests because the crate defines
`test = false` like `lumina-ohos-bridge`; Kotlin JVM unit tests cover payload
construction/parsing, direct URL/HLS validation, P1/P2 en/zh-CN i18n coverage,
subtitle parser/discovery/style, shortcut mapping/focus dispatch and localized
key labels, capability/exemption models, theme/locale resolution, settings
models, Keel-mirrored P2 models/schema alignment, M3U codec, source/media
classifiers, local/SAF scanners with fake enumerators, JSON repository
persistence/resume/search/global-search/playlists/favorites, progress-tracker
throttling and P2 reducers/selectors (plain JUnit + `org.json:json` test jar),
and Robolectric-level tests cover SharedPreferences persistence, `ContentResolver`/
file subtitle repository loading, Android `KeyEvent`/focus dispatch, Android
library scanner/repository in context storage and focused Compose UI
states (debug-only `P2ScreensRobolectricTest`/`PlayerShortcutRootRobolectricTest`)
on the JVM without an emulator/device.

## 7. Build toolchain and versions

| Tool / setting | Pinned value | Notes |
| :--- | :--- | :--- |
| JDK | 17 | `compileOptions` Java 17, `kotlin { jvmToolchain(17) }`; CI `setup-java` Temurin 17 |
| Gradle | 8.13 | wrapper properties pinned with distribution SHA-256 `20f1b1176237254a6fc204d8434196fa11a4cfb387567519c61556e8710aed78`; wrapper JAR not committed; CI/plain builds use `gradle` 8.13 |
| Android Gradle Plugin | 8.10.1 | candidate pin; resolution verified only by CI `android-build` when green |
| Kotlin / Compose compiler plugin | 2.1.21 | `org.jetbrains.kotlin.android`, `org.jetbrains.kotlin.plugin.compose` |
| Compose BOM | 2025.05.00 | `androidx.compose:compose-bom` |
| Media3 | 1.6.1 | `media3-exoplayer`, `media3-exoplayer-hls` (direct HLS), `media3-ui`, `media3-session` |
| AndroidX | `core-ktx` 1.16.0, `activity-compose` 1.10.1, `lifecycle-runtime-ktx` 2.9.0, `lifecycle-viewmodel-compose` 2.9.0 | minimal shell deps |
| Coroutines | `kotlinx-coroutines-android` 1.10.2 | background bridge dispatcher/ticker |
| Tests | JUnit 4.13.2, `org.json:json` 20240303, Robolectric 4.14.1, `androidx.test:core` 1.6.1, Compose `ui-test-junit4` (`testImplementation` only; `ui-test-manifest` `debugImplementation` only; `unitTests.isIncludeAndroidResources = true`) | plain-JVM JUnit + Robolectric unit tests; Compose focused-child, P1 locale and P2 screen UI tests run in debug unit tests only |
| Shared i18n projection | Gradle `generateSharedI18nCatalog` task (in `android/app/build.gradle.kts`) | derives `SharedI18nCatalog.kt` from `crates/lumina-ui/assets/i18n_catalog.tsv` at build time; no checked-in fork |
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

### Quick-fix slice local verification (latest; device runtime UNVERIFIED)

- [x] **Rust host tests:** `cargo test -p lumina-backend-android --locked` —
  **38 tests passed** (2 parity unit + 22 backend contract + 8 bridge contract +
  6 wire contract; 0 failed), including the new direct HLS `open_url` bridge
  test (HLS URL reaches the load op while the fixed yt-dlp exemption stays
  denied) and updated W0 35-flag parity projection (9 declared features with
  `locale`, `media_library`/`history_playlists_favorites_search`/`themes_locale`
  supported degrade groups, three fixed exemptions and 18 decisions).
- [x] **Rust check/lint/format:** `cargo check --locked --all-targets
  -p lumina-backend-android -p lumina-android-bridge`, `cargo clippy
  -p lumina-backend-android -p lumina-android-bridge --all-targets --locked --
  -D warnings` and `cargo fmt --all -- --check` passed on this host.
- [x] **Gradle JVM + Robolectric tests/lint/assembleDebug:** from `android/`,
  `gradle test lint assembleDebug --no-daemon --console=plain` —
  **BUILD SUCCESSFUL**; **34 debug classes / 119 tests** and **31 release
  classes / 111 tests** passed with 0 failures, lint passed and the unsigned
  debug APK assembled (debug adds the debug-only Compose/Robolectric UI classes
  `PlayerShortcutRootRobolectricTest`, `P2ScreensRobolectricTest` and
  `P2PlaylistConfirmationRobolectricTest`). New coverage includes P1/P2
  en/zh-CN i18n coverage (`LuminaI18nCoverageTest`), direct HTTP(S)/HLS URL
  validation (`DirectUrlTest`), Media3 HLS source creation/load/seek/rejection
  (`Media3HostRobolectricTest`), localized shortcut key labels
  (`ShortcutMappingTest`) and immediate in-app locale switching for P1 resources
  plus localized source-kind display (`P2ScreensRobolectricTest`). Existing
  layout/Keel M3U/repository/scanner/progress/capability/codec/Compose coverage
  remains green.
- [x] **Robolectric scope note:** tests ran on the JVM with Android framework
  shadows/real compiled resources; this is not an emulator/device run.
- [ ] **CI on the quick-fix PR:** required `Android crates check`, `Android
  Gradle build check` and shared gates are watched on the PR; no CI run/result
  is claimed in this document before the checks complete.
- [ ] **Device/emulator runtime remains UNVERIFIED:** on-device Media3 HLS
  manifest/segment fetching and seeking, real HTTP(S)/cleartext policy,
  en/zh_CN resource rendering and immediate locale switching, SAF
  document-tree/local playback, JNI runtime and persistence-across-process-death
  behavior.

### W-A2 P2 merged verification (historical, PR #148 merge `db35ea5`; device runtime UNVERIFIED)

- [x] **CI on PR #148:** `Android crates check` and `Android Gradle build
  check` (plus shared format/lint/test, MSRV, cargo-deny, Windows/macOS/iOS/OHOS
  checks) passed in run `50450728119` / `50450728116` / `50450728107` /
  `50450728171`; PR #148 merged as `db35ea5` (main baseline `8d85e37`).
- [x] **Local W-A2 verification (historical):** Rust host tests 37 passed,
  Gradle 31 debug classes / 107 tests and 29 release classes / 103 tests passed
  with 0 failures, lint and unsigned `assembleDebug` passed. Coverage included
  Keel schema/JSON key alignment, model validation/resume/search boundaries plus
  UTF-8/UTF-16/GBK M3U decoding (`KeelP2ModelsTest`, `M3uEncodingTest`), source
  classification SAF/local/MediaStore/network, local/SAF scanner recursion/
  hidden/depth/cycle/failure handling (`LibraryScannerTest`), JSON repository
  persistence/rescan/overlapping folders/history/playlists/favorites/search/
  corruption recovery and atomic-replace failure injection/history-resume reset
  (`ContentRepositoryTest`, `ContentRepositoryP2FixesTest`), progress tracker
  throttling/loading-at-zero/snapshot conversion (`PlaybackProgressTrackerTest`,
  `PlaybackProgressTrackerFixesTest`), Android context storage/scanner fallback
  (`AndroidLibrarySupportRobolectricTest`), P2 reducers/selectors/navigation/
  catalog key coverage (`P2StateReducersTest`), W-A2 capability projection/
  degrade parse (`CapabilityPayloadWA2Test`), queue/local-source codec and
  history action codec (`BridgeCodecP2QueueTest`, `BridgeCodecP2HistoryTest`),
  and debug Compose empty/resume/search screens plus playlist replace/delete
  confirmations (`P2ScreensRobolectricTest`,
  `P2PlaylistConfirmationRobolectricTest`).
- [ ] **Device/emulator runtime remains UNVERIFIED:** SAF document-tree provider
  selection/persistable tree permissions, `DocumentsContract` enumeration across
  real providers, MediaStore absence policy, `MediaMetadataRetriever` metadata/
  durations, Media3 playback of scanned content:///local-path sources, actual
  media decode, grid/list rendering/scrolling/focus on device, persistence
  across process death, M3U SAF picker output streams, and real JNI runtime for
  the W-A2 shell.

### W-A1 P2 branch local verification (historical, PR #128; device runtime UNVERIFIED)

- [x] **Rust host tests:** `cargo test -p lumina-backend-android --locked` —
  **34 tests passed** (2 parity unit + 22 backend contract + 4 bridge contract +
  6 wire contract; 0 failed), including external subtitle/style op translation,
  W0 35-flag projection, three fixed exemptions and 18 degradation decisions.
- [x] **Rust check/lint/format:** `cargo check -p lumina-android-bridge --locked`,
  `cargo clippy -p lumina-backend-android -p lumina-android-bridge --all-targets
  --locked -- -D warnings` and `cargo fmt --all -- --check` passed on this host.
- [x] **Gradle JVM + Robolectric tests/lint/assembleDebug:** from `android/`,
  `gradle test lint assembleDebug --no-daemon --console=plain` —
  **BUILD SUCCESSFUL**; **17 debug classes / 67 tests** and **16 release classes /
  65 tests** passed (Compose `PlayerShortcutRootRobolectricTest` runs in the debug
  variant because `ui-test-manifest` is debug-only; release still runs all pure JVM
  and Robolectric host/state/preference/capability/parser/theme tests). Coverage
  includes subtitle attachment selection parameters + local/SAF external filename
  metadata (`Media3HostRobolectricTest`), focused-child shortcut gating
  (`PlayerShortcutRootRobolectricTest`), source-switch/scan state reducers
  (`PlayerStateReducersTest`), capability precedence/exemption denial hardening,
  full theme token comparison against `theme_tokens.tsv`, strict generated catalog
  sync against `i18n_catalog.tsv`, parser/discovery/style and preference persistence.
  `lint` and unsigned `assembleDebug` passed locally.
- [x] **Robolectric scope note:** tests ran on the JVM with Android framework
  shadows/real compiled resources; this is not an emulator/device run.
- [x] **CI on PR #128 after review fixes:** `Android crates check` and
  `Android Gradle build check` passed in run `50439209730` (head `c1fda84`,
  plus shared format/lint/test, MSRV, cargo-deny, Windows/macOS/iOS/OHOS checks);
  device/runtime rows remain UNVERIFIED.
- [ ] **Device/emulator runtime remains UNVERIFIED:** SAF content:// sidecar
  picker/permissions, Media3 `SubtitleConfiguration` external track rendering
  and styling pixels, ASS/font fallback, keyboard/D-pad focus on real hardware,
  theme/locale visual switching, and lifecycle/config changes.

### Verified on CI (P1 PR #102, run 50290265358; base `3d3694f` + P1 changes)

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

### Verified locally (P1 branch history, Linux host, base `3d3694f` + P1 changes)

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
      permissions, `http(s)` direct URLs/cleartext policy, direct HLS `.m3u8`
      manifests/segments/live-vs-VOD duration and seek behavior, play/pause/
      seek/volume/mute/speed, audio/subtitle track discovery + selection
      (including tracks with multiple formats), auto-advance on completion,
      error handling, hardware decode (`AutoSafe`/`Off`), audio focus,
      rotation/fullscreen immersive behavior and viewport reporting.
- [ ] **Background MediaSessionService**: notification permission/foreground
      service behavior on Android 13+/14+, service lifetime, system media
      controls and shared-player ownership on device.
- [ ] **Play Store / F-Droid policy details**, signing custody, upload key,
      Play App Signing, closed-testing/target-API/privacy requirements and
      F-Droid NDK/Rust build support; no signing material or release workflow
      exists.
- [ ] **i18n reconciliation** of Android `strings.xml` with `lumina-ui::i18n`:
      P1/P2 en/zh_CN shell coverage is implemented and JVM/Robolectric verified
      (`values-zh-rCN` + Prism catalog + `PlatformStringKey`), while on-device
      resource rendering/locale switching remains UNVERIFIED and folding all P1
      keys into the shared Prism catalog remains an optional shared follow-up
      via Helm -> Prism.

### W-A2 P2-specific UNVERIFIED items

- [ ] **On-device library scan:** `OpenDocumentTree` provider behavior and
  persistable read grants, recursive `DocumentsContract` child listing across
  real local/cloud providers (permissions, missing columns, large trees),
  local-path directory access limits on Android 11+ scoped storage,
  `MediaMetadataRetriever` duration/dimension extraction for SAF and local
  files, and scan progress/failure UI timing on real storage.
- [ ] **On-device persistence/resume:** `filesDir/lumina/p2_content.json`
  atomic writes/recovery across process death, scan/rescan/remove and
  history/playlist/favorite/search updates surviving app restarts, core SQLite
  resume position matching scanned content:///local-path storage keys, and
  Media3 opening/resuming scanned items end-to-end.
- [ ] **On-device P2 UI/SAF flows:** grid/list layout, scrolling, keyboard/D-pad
  focus and dialogs on phone/tablet form factors; SAF M3U import with relative
  entries limitation; SAF M3U export `CreateDocument` output streams; clear
  history/remove/reorder/add-to-playlist interactions; localized en/zh_CN
  labels and platform notices on real resources.

### W-A1 P2-specific UNVERIFIED items

- [ ] **On-device external subtitles:** SAF single-document subtitle picker
  persistable permissions, local sibling discovery with real provider/storage
  paths, Media3 external track discovery/selection and SRT/VTT/ASS rendering,
  style pixels (font scale/position/color/outline/background/bold), and
  unsupported SAF sidecar explanation behavior on real Media3/device runtime.
- [ ] **On-device theme/locale:** Material3 color changes and System dark-mode
  following on Android device/API levels, in-app English/zh_CN switching across
  all rendered Compose labels (P1 `values-zh-rCN` resources and Prism catalog
  keys are both covered on the JVM/Robolectric path), and persistence across
  process death.
- [ ] **On-device shortcuts/focus:** physical external keyboard, TV remote/D-pad,
  media keys, pointer focus traversal and Back/Esc behavior on tablet/desktop
  form factors (pure mapping + Robolectric key dispatch are verified only).
- [ ] **On-device capability/exemption UI:** actual bridge init payload parsing
  from the Android-built `.so`, disabled/explained exemption card rendering,
  and JNI runtime behavior without an emulator/device.

## 11. Pending shared-layer steps (owner: Compass / Prism / Beacon / Anchor / Helm)

- **Compass / Keel:** workspace membership for the Android crates and
  `lumina-mobile-core` has landed on `main`. Pending P2 shared-layer gaps
  (reported by Skiff, not edited in shared crates): (1) the shared
  `lumina-core` library scanner and M3U import/export APIs accept host
  filesystem `Path`s, while Android SAF exposes tree/content URIs, so the
  Android shell keeps its own SAF/local scanner + JSON content store mirroring
  Keel models; a shared URI/materialization contract or mobile model JSON/FFI
  encoder would let Android sync into the shared SQLite store later. (2) Keel's
  P2 models have no JSON encoder/decoder in the bridge surface yet; Android
  mirrors the snake_case keys with a schema-sync test until a shared encoder
  lands. (3) If future shared contracts add serde-friendly `HostOp`/`HostEvent`
  envelopes or new capability fields, coordinate before adopting
  `HostBridge`/`HostSession` in `ExoPlayerBackend`.
- **Prism:** W-A2 and the quick-fix slice reused existing Prism catalog key ids
  for all P2 labels, empty/error/queue states, exemption explanations and
  capability group labels; no new shared i18n key was required. Android
  platform-only copy remains in `LuminaStrings.platform` (localized en/zh_CN)
  for P1 shortcut key labels, source/format wire labels, P1 resource strings,
  and Android-specific source limitations/exemption reasons. Prism may later
  fold the Android P1 resource keys into the shared catalog if desired.
- **Beacon:** `android-check` and `android-build` CI jobs are present on
  `main`. After the quick-fix PR merges, Beacon should update shared
  `docs/PARITY.md`, `docs/VERIFICATION.md` and `docs/TESTING.md` with the
  Android `locale`/`themesLocale` enablement, direct HLS module support and
  latest CI evidence (shared docs are Beacon-owned via Helm). Keep
  `.github/workflows/**` SHA-pinned/read-only.
- **Anchor:** add Android version parity (`versionName`/`versionCode` vs root
  `Cargo.toml`/tag) to `.github/scripts/check-release-versions.sh` via Helm
  request.
- **Helm / owner (later approvals):** approve distribution path (Play vs
  F-Droid vs GitHub-only), signing key custody, cleartext/network/permission
  policy (including whether a MediaStore/storage-permission policy change is
  desired later), Play Console ownership, and any future
  `.github/workflows/release-android.yml` (release signing secrets require
  Helm approval with blast radius + rollback recorded).

## 12. Open questions and next slices

1. **Next P2/P3 slice (A3):** background audio/mini player and system media
   session/notification/PiP integration remain staged off (`background_audio`,
   `mini_player`, `media_session` flags stay false until that work lands).
   Remaining partial P2 items: subtitle sidecar discovery for SAF
   single-document media and shortcut pointer/editor/command-palette breadth
   (`locale`/`themesLocale` and direct HTTP/HTTPS/HLS playback are now
   covered).
2. **P2 content follow-ups:** decide whether MediaStore collection scanning or
   broader storage permissions are wanted (current policy is SAF-only plus
   app-readable local paths); consider smart/custom playlists, tags/watched
   filters, artist/album grouping, background folder watcher/incremental
   fingerprints, poster/thumbnail extraction and relative M3U resolution from a
   SAF tree base URI in a later slice; smart-playlist and library-grouping
   labels already exist in the shared catalog for future reuse.
3. **Shared-layer follow-ups (via Skiff/Helm):** ask Compass/Keel for a shared
   SAF/URI materialization or stream scan contract and mobile P2 model JSON/FFI
   encoder so Android can reuse the shared SQLite dynamically if desired; Beacon
   updates `docs/PARITY.md`/`docs/VERIFICATION.md`/`docs/TESTING.md` after merge
   and CI run (including `locale`/`themesLocale` and direct HLS); Prism may later
   fold Android P1 `strings.xml`/platform copy into the shared catalog.
4. **Track/subtitle edge cases:** multi-format audio groups, forced/default
   subtitle flags, subtitle visibility command mapping, and explicit software
   decoder selection for `HwDecMode::Off` (currently degraded warning).
5. **Capability hardening:** adopt `HostBridge`/`HostSession` for shared
   sequence/generation validation diagnostics (`HostEventStatus`) and keep the
   Kotlin capability projection aligned with future shared fields; confirm
   `supports_network`/cleartext policy with the owner.
6. **Build/CI beyond compile:** add cargo-ndk cross-build + 16KB ELF check and
   unsigned APK artifact handling if Beacon/Helm policy allows; decide wrapper
   JAR strategy or keep pinned Gradle setup action.
7. **Release/CI approvals:** Play Console/account ownership, F-Droid evaluation,
   and `release-android.yml` approval after device testing.
