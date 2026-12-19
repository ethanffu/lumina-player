# Lumina Player — Android app (`android/`)

Status: **P1 basic playback and W-A1/W-A2 Android P2 are merged on `main`
(PR #102, #128 and #148; baseline `8d85e37`). The latest Skiff quick-fix slice
completes P1/P2 en/zh-CN locale coverage, enables `locale`/`themesLocale`, adds
direct HTTP/HTTPS/HLS playback through the pinned `media3-exoplayer-hls` module
under the owner-approved yt-dlp exemption rule, and refreshes the Skiff docs.**
Host Rust checks (38 tests), Gradle/JVM + Robolectric tests (119 debug / 111
release), Android lint and unsigned debug APK assembly are locally verified; CI
checks are watched on the quick-fix PR (PR #148 passed the shared CI gates in
run `50450728119`). Android device/JNI-on-device/SAF provider/Media3/HLS/
MediaSession runtime behavior remains **UNVERIFIED**. See
[`docs/ANDROID.md`](../docs/ANDROID.md) for the full contract, verification
checklist and pending shared-layer steps.

## P1/P2 feature summary

- **Sources:** SAF multi-document picker (`OpenMultipleDocuments`) with
  persistable `content://` read permission and no storage permissions; direct
  `http(s)://` URL dialog for media and HLS `.m3u8` playlists (`INTERNET`
  permission, direct URLs validated by `player/DirectUrl.kt` and wired through
  `Media3Host` with `MimeTypes.APPLICATION_M3U8`); open-and-play, add-to-queue,
  duplicate-safe queue actions and "resume last source" convenience action.
  No yt-dlp resolution or DRM is added; the three fixed exemptions remain
  disabled/explained.
- **Playback UI (`ui/PlayerScreen.kt`, `ui/PlayerViewModel.kt`):** Compose
  player surface via Media3 `PlayerView` + `AndroidView`, play/pause toggle,
  stop, previous/next, seek bar with position/duration, volume slider + mute,
  speed presets (0.5x–2.0x), buffering/status display, audio/subtitle track
  dialogs (including Off), fullscreen immersive mode + sensor-landscape
  orientation handling, viewport reporting, and an immediate localized en/zh_CN
  settings screen for theme, accent, language, subtitle styling, shortcuts and
  capability/exemption states.
- **Queue and content (W-A2):** core-driven playlist snapshot with item
  play/remove/clear, repeat mode cycling (`off`/`repeat_one`/`repeat_all`/
  `shuffle`), sort A–Z/duration, reverse and deduplicate; P2 Library (SAF
  document-tree + app-readable local folders, grid/list, filters, resume
  progress), History, Saved playlists (CRUD, M3U import/export via SAF,
  replace-with-queue confirmations, reorder), Favorites and Global Search backed
  by an atomic JSON app-private store (`filesDir/lumina/p2_content.json`)
  mirroring Keel P2 models, plus core SQLite resume/history sync.
- **Settings persistence:** `SharedPreferences` stores volume, speed, last
  source, theme mode, accent palette, language preference, subtitle style and
  library view mode; saved volume/speed are re-applied after bridge init. Core
  `config.toml`/SQLite queue/history/resume data live in the injected sandbox
  directories (`filesDir/lumina/{data,config}` + derived `cache`/`tmp`) via
  `lumina_core::init_app_paths(AppPaths)`.
- **Media3 host (`player/Media3Host.kt`):** owns one application-scoped
  `ExoPlayer` built with `media3-exoplayer` + `media3-exoplayer-hls`; executes
  Rust `ExoPlayerOp` JSON on the main looper (`load`/`play`/`pause`/`stop`/
  `release`/`seek`/`set_volume`/`set_mute`/`set_speed`/`set_audio_track`/
  `set_subtitle_track`/`add_external_subtitle`/`update_subtitle_style`),
  reports `prepared`/`state`/`position`/`buffering`/`completed`/`error`/
  `warning`/`tracks`/`command_result` events, discovers/selects Media3 audio/text
  tracks with stable ids `1 + groupIndex * 1000 + trackIndex`, attaches external
  subtitles, applies basic styling, samples position every 250 ms, validates
  direct HTTP(S)/HLS URLs, and supports `content://`, `file://`, `http(s)://`
  (including `.m3u8`) and absolute local paths (file descriptors are rejected
  and declared `supports_fd=false`).
- **Background skeleton (`playback/LuminaMediaSessionService.kt`):** Media3
  `MediaSessionService` exposing a `MediaSession` over the shared ExoPlayer;
  manifest declares `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`,
  `POST_NOTIFICATIONS` (requested at runtime on API 33+). No NDK, emulator,
  signing or release workflow is implemented.
- **Bridge integration (`bridge/LuminaBridge.kt`, `BridgeManager.kt`,
  `BridgeCodec.kt`):** initializes `LuminaBridge.init(filesDir/lumina/data,
  filesDir/lumina/config)` on a dedicated `lumina-bridge` coroutine dispatcher,
  polls events + host ops every 100 ms, refreshes snapshots, dispatches actions
  from the UI, maps state into Compose `StateFlow`, surfaces structured
  localized bridge errors, and handles a missing `.so` (`UnsatisfiedLinkError`)
  as an explicit "Native bridge unavailable" state instead of crashing.
- **Capabilities/exemptions (W0/W-A2):** Rust `parity.rs` declares 9 canonical
  features (`subtitle_basic_styling`, `library_scan`, `library_resume`,
  `history`, `playlists`, `favorites`, `search`, `themes`, `locale`) and
  `themesLocale=true`; three fixed owner-approved exemptions (GLSL/mpv filters,
  yt-dlp, ffmpeg CLI) remain permanently denied with localized explanations;
  partial groups and P3 stay degraded (`disable` + `mobile.capability.unsupported`).
- **i18n/theme:** shared P2/P3 labels come from Prism's catalog generated at
  build time from `crates/lumina-ui/assets/i18n_catalog.tsv` (no checked-in
  fork); P1 labels have complete `values/strings.xml` and
  `values-zh-rCN/strings.xml` resources resolved through the active in-app
  locale (`luminaResourceString`). Shortcut key labels, source/format wire
  labels, capability group names and exemption reasons are localized en/zh_CN
  via `PlatformStringKey`; raw wire/group tokens are not shown. Theme/accent
  tokens are synced against Prism's `theme_tokens.tsv`.
- **Tests (`app/src/test/java/...`, debug-only Compose tests in
  `app/src/testDebug/java/...`):** plain JUnit4 JVM tests, Robolectric tests and
  focused debug Compose/Robolectric UI tests cover codecs/models, Keel P2 schema
  alignment, repository/scanner/progress behavior, subtitle parsing/discovery/
  styling, shortcut mapping/focus dispatch and localized key labels, capability/
  exemption parsing, P1/P2 en/zh_CN coverage, direct URL/HLS validation, Media3
  host HLS source/load/seek/rejection flows, and environment-backed
  preferences/screens. No emulator/device tests run in CI.

## Ownership and scope

- All files live under `android/**` (Skiff / Android platform lead); the native
  bridge crates live under `crates/lumina-android-bridge/**` and
  `crates/lumina-backend-android/**`; packaging/build notes under
  `packaging/android/**`; platform docs in `docs/ANDROID.md`.
- Root `Cargo.toml`/`Cargo.lock`, shared crates and `.github/workflows/**` are
  **not** modified by Skiff branches; shared-layer requests go via Helm.
- User-visible strings use Prism catalog keys, Android en/zh_CN resources or the
  localized `PlatformStringKey` table; no hardcoded user-facing copy is added.

## Pinned toolchain and versions

| Item | Value | Status |
| :--- | :--- | :--- |
| JDK | 17 (`sourceCompatibility`/`targetCompatibility`, `jvmToolchain(17)`) | CI `setup-java` Temurin 17; CI-verified build |
| Gradle | 8.13 (wrapper properties + distribution SHA-256 pinned; wrapper JAR not committed) | CI uses Gradle 8.13 setup action; CI-verified build with plain `gradle` |
| Android Gradle Plugin | 8.10.1 | CI-verified build (`android-build`) |
| Kotlin + Compose compiler plugin | 2.1.21 | CI-verified build (`android-build`) |
| Compose BOM | 2025.05.00 | CI-verified build (`android-build`) |
| Media3 | 1.6.1 (`media3-exoplayer`, `media3-exoplayer-hls`, `media3-ui`, `media3-session`) | pinned HLS module for direct `.m3u8`; verified locally/CI compile/tests |
| AndroidX | `core-ktx` 1.16.0, `activity-compose` 1.10.1, `lifecycle-runtime-ktx` 2.9.0, `lifecycle-viewmodel-compose` 2.9.0 | CI-verified build (`android-build`) |
| Coroutines | `kotlinx-coroutines-android` 1.10.2 | CI-verified build (`android-build`) |
| Tests | JUnit 4.13.2, `org.json:json` 20240303, Robolectric 4.14.1, `androidx.test:core` 1.6.1, Compose `ui-test-junit4` | CI-verified: debug + release unit tests pass (`android-build`) |
| `compileSdk` / `targetSdk` | 35 / 35 | per task requirement |
| `minSdk` | 26 | per task requirement |
| NDK | r27c (`27.2.12479018`) or r28 via `cargo-ndk` (not required by Gradle) | cross-build UNVERIFIED |
| Namespace / applicationId | `io.github.ethanffu.luminaplayer` | matches owner decision |
| App label | `Lumina Player` (`@string/app_name`) | — |
| Version | `versionName = "0.1.0"`, `versionCode = 1` | matches workspace `0.1.0` |

## Structure

```text
android/
├── settings.gradle.kts
├── build.gradle.kts                         # root plugin aliases + aggregate test/lint/assembleDebug tasks
├── gradle.properties
├── gradle/
│   ├── libs.versions.toml                   # pinned version catalog (incl. Media3 HLS)
│   └── wrapper/gradle-wrapper.properties    # Gradle 8.13 + SHA-256
├── gradlew / gradlew.bat                    # launcher scripts (no JAR committed)
├── app/
│   ├── build.gradle.kts                     # applicationId, SDK levels, Compose, Media3, tests, shared i18n generation
│   ├── proguard-rules.pro
│   └── src/
│       ├── main/
│       │   ├── AndroidManifest.xml          # INTERNET + media session permissions, .LuminaApp, service
│       │   ├── java/io/github/ethanffu/luminaplayer/
│       │   │   ├── LuminaApp.kt / MainActivity.kt
│       │   │   ├── bridge/{LuminaBridge,BridgeManager,BridgeCodec,PlayerPreferences}.kt
│       │   │   ├── capability/CapabilityModels.kt
│       │   │   ├── content/{P2Models,ContentRepository,LibraryScanner,PlaybackProgressTracker}.kt
│       │   │   ├── i18n/LuminaStrings.kt
│       │   │   ├── input/ShortcutMapping.kt
│       │   │   ├── model/PlayerModels.kt
│       │   │   ├── player/{Media3Host,DirectUrl,ExternalSubtitleSelection}.kt
│       │   │   ├── playback/LuminaMediaSessionService.kt
│       │   │   ├── subtitle/{AndroidSubtitleRepository,SubtitleDiscovery,SubtitleParser,SubtitleStyle}.kt
│       │   │   ├── theme/LuminaThemeTokens.kt
│       │   │   └── ui/{LuminaTheme,PlayerScreen,P2Screens,PlayerViewModel,PlayerStateReducers,P2StateReducers}.kt
│       │   └── res/values/{colors,strings,themes}.xml + values-zh-rCN/strings.xml + launcher resources
│       └── test/ + testDebug/                # JVM, Robolectric and debug-only Compose/Robolectric tests
├── .gitignore
└── README.md
```

`app/src/main/jniLibs/<abi>/liblumina_android_bridge.so` is the expected
packaged native artifact location; the directory is gitignored and generated
by `cargo-ndk` from `crates/lumina-android-bridge`. Without the `.so`, the
Gradle build still succeeds and the app launches with a "Native bridge
unavailable" state.

## Prerequisites

1. **JDK 17** (Temurin/OpenJDK 17) with `JAVA_HOME` set.
2. **Android SDK** with platform `android-35` and build-tools `35.0.0`;
   provide `ANDROID_HOME`/`ANDROID_SDK_ROOT` or a local `local.properties`
   (`sdk.dir=...`, gitignored).
3. **Gradle 8.13** on `PATH` (CI uses `gradle/actions/setup-gradle` pinned to
   8.13) **or** a bootstrapped wrapper JAR if you want `./gradlew`.
4. **Android NDK r27c+ or r28** + **Rust 1.100+** with an Android target (e.g.
   `rustup target add aarch64-linux-android`) + **`cargo-ndk`** — only needed
   to build the Rust JNI `.so`, not for plain Gradle tests/lint/assembleDebug.

## Build and test commands (match CI)

CI `.github/workflows/ci.yml` has:

- `android-check`: `cargo fmt --all -- --check`,
  `cargo check --locked --all-targets -p lumina-backend-android -p lumina-android-bridge`,
  `cargo clippy -p lumina-backend-android -p lumina-android-bridge --all-targets --locked -- -D warnings`,
  `cargo test -p lumina-backend-android -p lumina-android-bridge --locked`.
- `android-build`: from `android/` on `ubuntu-24.04` with JDK 17, SDK
  platform 35/build-tools 35.0.0 and Gradle 8.13:
  `gradle test lint assembleDebug --no-daemon --stacktrace` (unsigned debug APK
  only, no NDK/cargo-ndk, no emulator/device, no signing/secrets, no artifact
  upload). PR #148 and its review fixes passed these checks (run `50450728119`).

Local equivalents:

```bash
# Host Rust checks
cargo test -p lumina-backend-android --locked
cargo check --locked --all-targets -p lumina-backend-android -p lumina-android-bridge
cargo clippy -p lumina-backend-android -p lumina-android-bridge --all-targets --locked -- -D warnings
cargo fmt --all -- --check

# Gradle app (JDK 17, Android SDK 35, Gradle 8.13; no wrapper JAR required)
cd android
gradle test lint assembleDebug --no-daemon --stacktrace
# Release AAB (unsigned; release config/signing is future work):
gradle :app:bundleRelease
```

Wrapper bootstrap is optional:

```bash
cd android
gradle wrapper --gradle-version 8.13 --distribution-type bin
```

`packaging/android/build.sh` runs the Rust bridge cross-build with `cargo-ndk`
and then Gradle. It uses `./gradlew` only if the wrapper JAR exists; otherwise
it falls back to system `gradle` on `PATH` (or `GRADLE_CMD`):

```bash
packaging/android/build.sh --skip-rust --task test,lint,assembleDebug
packaging/android/build.sh --profile release
```

16KB page-size linker alignment (`-Wl,-z,max-page-size=16384`) is added by
`packaging/android/build.sh` for the Rust `.so`; verify the resulting ELF
program headers (`llvm-readelf -l` should show `LOAD ... 0x4000` alignment)
once the NDK toolchain is available.

## JNI bridge contract (P1 + T4/W0/W-A2)

`io.github.ethanffu.luminaplayer.bridge.LuminaBridge` is a Kotlin `object`
that loads `liblumina_android_bridge.so` tolerantly in `init` (catching
`UnsatisfiedLinkError`, exposing `isNativeLibraryLoaded`/`loadError`). The
external methods match exported JNI symbols in
`crates/lumina-android-bridge/src/lib.rs`:

| Kotlin external | JNI symbol suffix | Payload |
| :--- | :--- | :--- |
| `nativeBridgeVersion()` | `nativeBridgeVersion` | crate version string |
| `nativeBridgeHealth()` | `nativeBridgeHealth` | JSON health/version/capabilities + `playbackCapabilities`/`uiCapabilities` + parity metadata |
| `nativeInit(optionsJson)` | `nativeInit` | in: `{"dataDir":"...","configDir":"..."}` (+ optional `cacheDir`/`tempDir`); out: init summary + shared capability metadata |
| `nativeShutdown()` | `nativeShutdown` | out: `{"ok":true}` (idempotent; later state/action/poll calls return `closed:`) |
| `nativeCapabilities()` | `nativeCapabilities` | existing `ExoPlayerCapabilities` fields + `playbackCapabilities`/`uiCapabilities` + parity metadata |
| `nativeSnapshot()` | `nativeSnapshot` | `BridgeSnapshot` JSON (incl. `capabilities`, tracks, playlist, viewport) |
| `nativeDispatch(actionJson)` | `nativeDispatch` | in: action JSON; out: `{"events":[...]}` |
| `nativePollEvents()` | `nativePollEvents` | out: `{"events":[...]}` |
| `nativePollHostCommands()` | `nativePollHostCommands` | out: `ExoPlayerOp[]` JSON array |
| `nativeOnHostEvent(eventJson)` | `nativeOnHostEvent` | in: host event JSON; out: `{"events":[...]}` |

`LuminaBridge.init(dataDir, configDir)` creates the directories and sends the
camelCase options JSON; the Rust bridge creates data/config/cache/temp dirs,
installs them via `lumina_core::init_app_paths(AppPaths)` (cache defaults to
`dataDir/cache`, temp to `cacheDir/tmp`), loads `config.toml`, opens/creates
`library.db` (in-memory fallback), and keeps one process-wide
`Mutex<Option<State>>`. Errors are classified through
`lumina_mobile_core::MobileError` codes and thrown as Java `RuntimeException`
strings (`code: detail`); the Rust side wraps each FFI call in `catch_unwind`
so no panic crosses the boundary.

Action, host-op and host-event JSON shapes are snake_case with `android:`
message prefixes; see `docs/ANDROID.md` and
`crates/lumina-backend-android/src/{bridge,exoplayer}.rs`. Direct URL actions
(`open_url`) accept validated `http(s)://` media and HLS `.m3u8` URLs; no
yt-dlp action is present. W-A2 adds queue `sort_queue`/`reverse_queue`/
`deduplicate_queue` and history `delete_history`/`clear_history` actions. See
`docs/ANDROID.md` §6 for the full action/host-op/host-event list and wire
shapes.

## Explicitly unverified / limitations

- CI/local verification covers the JVM/Robolectric/Gradle and host Rust paths;
  no Android Rust target, `cargo-ndk` cross-build, `jni 0.21.1` Android link,
  `.so` packaging or on-device JNI loading/calling has been verified.
- On-device Media3/ExoPlayer behavior, direct HLS manifest/segment playback and
  seeking, SAF persistable URI access, network URL/cleartext policy, track
  selection edge cases, subtitle rendering pixels/ASS styling, library/history/
  playlist persistence across process death, background
  `MediaSessionService`/notification permissions, fullscreen/rotation immersive
  behavior and JNI exception propagation remain **UNVERIFIED**.
- Deferred/exempt items: MediaStore collection scanning/storage permissions,
  smart/custom playlists, tags/artist grouping, background watcher, thumbnails,
  M3U relative-path resolution on SAF import/CUE range tags, PiP/mini player,
  full media-session integration, and all P3 non-exempt features remain
  off/degraded. The three owner-approved exemptions (GLSL/mpv filters, yt-dlp
  resolution, ffmpeg CLI features) stay denied/explained; no new exemption was
  added and direct HTTP/HTTPS/HLS playback works without yt-dlp.
- P1 `strings.xml` keys are localized in Android resources rather than the
  shared Prism catalog; folding P1 keys into Prism remains an optional shared
  follow-up via Helm -> Prism.
- Play/F-Droid policy, signing and 16KB ELF alignment checks remain UNVERIFIED
  (see `packaging/android/README.md` and `docs/ANDROID.md`).
