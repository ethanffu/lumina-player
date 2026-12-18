# Lumina Player — Android app (`android/`)

Status: **P1 basic playback loop implemented; host Rust checks, the shared T4
bridge alignment and the Gradle/Kotlin/Compose/Media3 build are verified.**
Local authoring had no JDK/Gradle/Android SDK/NDK, but the repository CI
`android-check` job passed and `android-build` passed
`gradle test lint assembleDebug --no-daemon --stacktrace` on PR #102
(debug + release JVM unit tests, lint, unsigned debug APK assembly) after one
transient Maven Central 429 rerun. Device/JNI-on-device/SAF/MediaSession
runtime behavior remains **UNVERIFIED**. See [`docs/ANDROID.md`](../docs/ANDROID.md)
for the full contract, verification checklist and pending shared-layer steps.

## P1 feature summary

- **Sources:** SAF multi-document picker (`ActivityResultContracts.OpenMultipleDocuments`)
  with persistable `content://` read permission and no storage permissions;
  direct `http(s)://` URL dialog (`INTERNET` permission); open-and-play,
  add-to-queue, and "resume last source" convenience action.
- **Playback UI (`ui/PlayerScreen.kt`, `ui/PlayerViewModel.kt`):** Compose player
  surface via Media3 `PlayerView` + `AndroidView`, play/pause toggle, stop,
  previous/next, seek bar with position/duration, volume slider + mute, speed
  presets (0.5x–2.0x), buffering/status display, audio track dialog, subtitle
  track dialog (including Off), fullscreen immersive mode + sensor-landscape
  orientation handling, viewport reporting.
- **Queue:** core-driven playlist snapshot with item play/remove/clear, repeat
  mode cycling (`off`/`repeat_one`/`repeat_all`/`shuffle`), persisted in core
  SQLite and restored on bridge init without auto-playing; completion events
  auto-advance through the queue via `PlaybackController`.
- **Settings persistence:** `SharedPreferences` stores volume, speed and last
  source; saved volume/speed are re-applied after bridge init. Core
  `config.toml`/SQLite queue/history/resume data live in the injected sandbox
  directories (`filesDir/lumina/{data,config}` + derived `cache`/`tmp`) via
  `lumina_core::init_app_paths(AppPaths)`.
- **Media3 host (`player/Media3Host.kt`):** owns one application-scoped
  `ExoPlayer`, executes Rust `ExoPlayerOp` JSON on the main looper
  (`load`/`play`/`pause`/`stop`/`release`/`seek`/`set_volume`/`set_mute`/
  `set_speed`/`set_audio_track`/`set_subtitle_track`), reports
  `prepared`/`state`/`position`/`buffering`/`completed`/`error`/`warning`/
  `tracks`/`command_result` events, discovers/selects Media3 audio/text tracks
  with stable ids `1 + groupIndex * 1000 + trackIndex`, samples position every
  250 ms and supports `content://`, `file://`, `http(s)://` and absolute local
  paths (file descriptors are rejected and declared `supports_fd=false`).
- **Background skeleton (`playback/LuminaMediaSessionService.kt`):** Media3
  `MediaSessionService` exposing a `MediaSession` over the shared ExoPlayer;
  manifest declares `FOREGROUND_SERVICE`, `FOREGROUND_SERVICE_MEDIA_PLAYBACK`,
  `POST_NOTIFICATIONS` (requested at runtime on API 33+). No NDK, emulator,
  signing or release workflow is implemented.
- **Bridge integration (`bridge/LuminaBridge.kt`, `BridgeManager.kt`,
  `BridgeCodec.kt`):** initializes `LuminaBridge.init(filesDir/lumina/data,
  filesDir/lumina/config)` on a dedicated `lumina-bridge` coroutine dispatcher,
  polls events + host ops every 100 ms, refreshes snapshots, dispatches actions
  from the UI, maps state into Compose `StateFlow`, and handles a missing
  `.so` (`UnsatisfiedLinkError`) as an explicit "Native bridge unavailable"
  state instead of crashing.
- **Tests (`app/src/test/java/...`):** plain JUnit4 JVM tests (no Robolectric/
  Android framework) for action/host-event JSON payload construction and
  parsing, snapshot/playlist/track decoding, queue navigation logic, time/speed
  formatting and media-source display names. `org.json:json` is a test-only
  dependency so the same pure codec used on Android runs on the JVM.

## Ownership and scope

- All files live under `android/**` (Skiff / Android platform lead); the native
  bridge crates live under `crates/lumina-android-bridge/**` and
  `crates/lumina-backend-android/**`; packaging/build notes under
  `packaging/android/**`; platform docs in `docs/ANDROID.md`.
- Root `Cargo.toml`/`Cargo.lock`, shared crates and `.github/workflows/**` are
  **not** modified by this branch (the lone `Cargo.lock` change is the
  `lumina-mobile-core` dependency entry for `lumina-android-bridge` required by
  the explicit Keel T4 alignment instruction).
- User-visible strings are resource-based (`res/values/strings.xml`, English
  first); reconciliation with the shared `lumina-ui` i18n catalog goes through
  Compass later (same precedent as OHOS ArkTS strings).

## Pinned toolchain and versions

| Item | Value | Status |
| :--- | :--- | :--- |
| JDK | 17 (`sourceCompatibility`/`targetCompatibility`, `jvmToolchain(17)`) | CI `setup-java` Temurin 17; CI-verified build |
| Gradle | 8.13 (wrapper properties + distribution SHA-256 pinned; wrapper JAR not committed) | CI uses Gradle 8.13 setup action; CI-verified build with plain `gradle` |
| Android Gradle Plugin | 8.10.1 | CI-verified build (`android-build`) |
| Kotlin + Compose compiler plugin | 2.1.21 | CI-verified build (`android-build`) |
| Compose BOM | 2025.05.00 | CI-verified build (`android-build`) |
| Media3 | 1.6.1 (`media3-exoplayer`, `media3-ui`, `media3-session`) | APIs reviewed against 1.6.1 sources; compile CI-verified (`android-build`) |
| AndroidX | `core-ktx` 1.16.0, `activity-compose` 1.10.1, `lifecycle-runtime-ktx` 2.9.0, `lifecycle-viewmodel-compose` 2.9.0 | CI-verified build (`android-build`) |
| Coroutines | `kotlinx-coroutines-android` 1.10.2 | CI-verified build (`android-build`) |
| Tests | JUnit 4.13.2, `org.json:json` 20240303 (test-only) | CI-verified: debug + release unit tests pass (`android-build`) |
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
│   ├── libs.versions.toml                   # pinned version catalog
│   └── wrapper/gradle-wrapper.properties    # Gradle 8.13 + SHA-256
├── gradlew / gradlew.bat                    # launcher scripts (no JAR committed)
├── app/
│   ├── build.gradle.kts                     # applicationId, SDK levels, Compose, Media3, tests
│   ├── proguard-rules.pro
│   └── src/
│       ├── main/
│       │   ├── AndroidManifest.xml          # INTERNET + media session permissions, .LuminaApp, service
│       │   └── java/io/github/ethanffu/luminaplayer/
│       │       ├── LuminaApp.kt
│       │       ├── MainActivity.kt
│       │       ├── bridge/{LuminaBridge,BridgeManager,BridgeCodec,PlayerPreferences}.kt
│       │       ├── model/PlayerModels.kt
│       │       ├── player/Media3Host.kt
│       │       ├── playback/LuminaMediaSessionService.kt
│       │       └── ui/{PlayerViewModel,PlayerScreen}.kt
│       │   └── res/values/{colors,strings,themes}.xml + launcher resources
│       └── test/java/io/github/ethanffu/luminaplayer/
│           ├── bridge/BridgeCodecTest.kt
│           └── model/{PlayerTimeTest,PlaylistStateTest}.kt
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

CI `.github/workflows/ci.yml` now has:

- `android-check`: `cargo fmt --all -- --check`,
  `cargo check --locked --all-targets -p lumina-backend-android -p lumina-android-bridge`,
  `cargo clippy -p lumina-backend-android -p lumina-android-bridge --all-targets --locked -- -D warnings`,
  `cargo test -p lumina-backend-android -p lumina-android-bridge --locked`.
- `android-build`: from `android/` on `ubuntu-24.04` with JDK 17, SDK
  platform 35/build-tools 35.0.0 and Gradle 8.13:
  `gradle test lint assembleDebug --no-daemon --stacktrace` (unsigned debug APK
  only, no NDK/cargo-ndk, no emulator/device, no signing/secrets, no artifact
  upload). **Passed on PR #102** (`BUILD SUCCESSFUL`, 74 tasks) after a first
  attempt hit a transient Maven Central HTTP 429 and passed on rerun; this
  verifies dependency resolution, Kotlin/Compose compile, debug + release unit
  tests, Android lint and debug APK assembly.

Local equivalents:

```bash
# Host Rust checks
cargo test -p lumina-backend-android --locked
cargo check -p lumina-android-bridge --locked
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

## JNI bridge contract (P1 + T4 additive alignment)

`io.github.ethanffu.luminaplayer.bridge.LuminaBridge` is a Kotlin `object`
that loads `liblumina_android_bridge.so` tolerantly in `init` (catching
`UnsatisfiedLinkError`, exposing `isNativeLibraryLoaded`/`loadError`). The
external methods match exported JNI symbols in
`crates/lumina-android-bridge/src/lib.rs`:

| Kotlin external | JNI symbol suffix | Payload |
| :--- | :--- | :--- |
| `nativeBridgeVersion()` | `nativeBridgeVersion` | crate version string |
| `nativeBridgeHealth()` | `nativeBridgeHealth` | JSON health/version/capabilities + `playbackCapabilities`/`uiCapabilities` |
| `nativeInit(optionsJson)` | `nativeInit` | in: `{"dataDir":"...","configDir":"..."}` (+ optional `cacheDir`/`tempDir`); out: init summary + shared capability metadata |
| `nativeShutdown()` | `nativeShutdown` | out: `{"ok":true}` (idempotent; later state/action/poll calls return `closed:`) |
| `nativeCapabilities()` | `nativeCapabilities` | existing `ExoPlayerCapabilities` fields + `playbackCapabilities`/`uiCapabilities` |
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
`crates/lumina-backend-android/src/{bridge,exoplayer}.rs`. Key shapes:

- Actions (`nativeDispatch`): `open_source`, `open_sources`, `enqueue_sources`,
  `open_url`, `play`, `pause`, `toggle_pause`, `stop`, `seek_absolute`,
  `seek_relative`, `set_volume`, `set_muted`, `set_speed`, `next_track`,
  `previous_track`, `set_repeat_mode`, `cycle_repeat_mode`, `play_index`,
  `remove_playlist_item`, `move_playlist_item`, `clear_playlist`,
  `set_audio_track` (`track_id`), `set_subtitle_track` (`track_id`),
  `resize_viewport`, `restore_saved_queue`, `set_hwdec`, `set_ab_loop`.
- Host ops (`nativePollHostCommands`): `load`, `play`, `pause`, `stop`,
  `release`, `seek`, `set_volume`, `set_mute`, `set_speed`,
  `set_audio_track` (`track_id`), `set_subtitle_track` (`track_id`) with `seq`,
  `generation`.
- Host events (`nativeOnHostEvent`): `prepared`, `state`, `position`,
  `buffering`, `completed`, `error`, `warning`, `tracks`, `command_result`
  with `generation` and optional `seq`.
- `MediaSource`: `{"local_path":"..."}`, `{"uri":"file:///..."}` /
  `content://...` / `http(s)://...`, `{"file_descriptor":{"fd":n,
  "display_name":"..."}}` (rejected by the Media3 host in P1).

## Explicitly unverified / limitations

- Local authoring host had no JDK/Gradle/Android SDK, so the Gradle build is
  verified through CI `android-build` rather than locally; release AAB
  packaging/signing (`:app:bundleRelease`) is not covered by CI.
- No Android Rust target, `cargo-ndk` cross-build, `jni 0.21.1` Android link,
  `.so` packaging or on-device JNI loading/calling has been verified;
  `android-build` does not run `cargo-ndk`.
- On-device Media3/ExoPlayer behavior, SAF persistable URI access, network
  URL/cleartext policy, track selection edge cases, background
  `MediaSessionService`/notification permissions, fullscreen/rotation
  immersive behavior and JNI exception propagation remain UNVERIFIED.
- P1 omissions: no external subtitle loading/secondary subtitles, no ASS
  styling/subtitle delay, no screenshots/A-B loop/chapters, no video filters or
  audio DSP, no file-descriptor handoff (`supports_fd=false`), no yt-dlp/export,
  English-only `strings.xml`; desktop `lumina-ui::i18n` reconciliation pending
  Compass. See `docs/ANDROID.md` §5 for the full capability/exemption matrix.
- Play/F-Droid policy, signing and 16KB ELF alignment checks remain UNVERIFIED
  (see `packaging/android/README.md` and `docs/ANDROID.md`).
