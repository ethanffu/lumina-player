# Lumina Player — Android app shell (`android/`)

Status: **P0 skeleton, UNVERIFIED build.** This is a minimal Kotlin + Jetpack
Compose Gradle project that mirrors the `ohos/`/`crates/*-ohos-*` split: the
Kotlin shell is planned to own Media3/ExoPlayer and the Compose UI, while the
Rust crates own core state and the playback contract. The only screen on this
branch is a Compose placeholder (app name + placeholder string).

> **Verification limitation:** this branch was authored in an environment with
> no JDK, Gradle, Android SDK, Android NDK, `cargo-ndk` or Android rustup
> targets. Nothing under `android/**` has been compiled, resolved, linted or
> run; Gradle/Kotlin/resource/package validation and JNI runtime calls are all
> **UNVERIFIED**. See [`docs/ANDROID.md`](../docs/ANDROID.md) for the full
> verified/unverified checklist and pending shared-layer steps.

## Ownership and scope

- All files live under `android/**` (Skiff / Android platform lead); the native
  bridge crates live under `crates/lumina-android-bridge/**` and
  `crates/lumina-backend-android/**`.
- Root `Cargo.toml`/`Cargo.lock`, shared crates and `.github/workflows/**` are
  **not** modified by this branch. `cargo` commands below require the Compass
  workspace-membership/lockfile update first (see `docs/ANDROID.md`).
- No Android permissions are declared and no network, storage or telemetry
  code is present in the skeleton.
- User-visible strings are resource-based (`res/values/strings.xml`, English
  first); reconciliation with the shared `lumina-ui` i18n catalog goes through
  Compass later (same precedent as OHOS ArkTS strings).

## Pinned toolchain and versions

| Item | Value | Status |
| :--- | :--- | :--- |
| JDK | 17 (`sourceCompatibility`/`targetCompatibility`, `jvmToolchain(17)`) | UNVERIFIED |
| Gradle | 8.13 (wrapper properties + distribution SHA-256 pinned) | UNVERIFIED; wrapper JAR not committed |
| Android Gradle Plugin | 8.10.1 | UNVERIFIED (version resolution) |
| Kotlin + Compose compiler plugin | 2.1.21 | UNVERIFIED (version resolution) |
| Compose BOM | 2025.05.00 | UNVERIFIED |
| Media3 | 1.6.1 (`media3-exoplayer`, `media3-ui`) | UNVERIFIED |
| AndroidX | `core-ktx` 1.16.0, `activity-compose` 1.10.1, `lifecycle-runtime-ktx` 2.9.0 | UNVERIFIED |
| `compileSdk` / `targetSdk` | 35 / 35 | per task requirement |
| `minSdk` | 26 | per task requirement |
| NDK | r27c (`27.2.12479018`) or r28 via `cargo-ndk` (not required by Gradle in P0) | UNVERIFIED |
| Namespace / applicationId | `io.github.ethanffu.luminaplayer` | matches owner decision |
| App label | `Lumina Player` (`@string/app_name`) | — |
| Version | `versionName = "0.1.0"`, `versionCode = 1` | matches workspace `0.1.0` |

The AGP/Kotlin/Compose/Media3 versions are pinned candidates for the first CI
build; expect to adjust to currently available stable releases when
`android-check` runs. Gradle 8.13 and the Compose/Kotlin compiler plugin match
the task requirements.

## Structure

```text
android/
├── settings.gradle.kts
├── build.gradle.kts                         # root plugin aliases only
├── gradle.properties
├── gradle/
│   ├── libs.versions.toml                   # version catalog
│   └── wrapper/gradle-wrapper.properties    # Gradle 8.13 + SHA-256
├── gradlew / gradlew.bat                    # launcher scripts (no JAR committed)
├── app/
│   ├── build.gradle.kts                     # applicationId, SDK levels, Compose, Media3
│   ├── proguard-rules.pro
│   └── src/main/
│       ├── AndroidManifest.xml              # single launcher MainActivity, no permissions
│       ├── java/io/github/ethanffu/luminaplayer/
│       │   ├── MainActivity.kt              # Compose placeholder screen
│       │   └── bridge/LuminaBridge.kt       # JNI external declarations + init helper
│       └── res/
│           ├── drawable/ic_launcher_foreground.xml
│           ├── mipmap-anydpi-v26/ic_launcher.xml, ic_launcher_round.xml
│           └── values/{colors,strings,themes}.xml
├── .gitignore
└── README.md
```

`app/src/main/jniLibs/<abi>/liblumina_android_bridge.so` is the expected
packaged native artifact location; the directory is gitignored and generated
by `cargo-ndk` from `crates/lumina-android-bridge`.

## Prerequisites

1. **JDK 17** (Temurin/OpenJDK 17) with `JAVA_HOME` set.
2. **Android SDK** with platform `android-35` and build-tools `35.0.0`;
   provide `ANDROID_HOME`/`ANDROID_SDK_ROOT` or a local `local.properties`
   (`sdk.dir=...`, gitignored).
3. **Android NDK r27c+ or r28** (`ANDROID_NDK_HOME` or NDK under `ANDROID_HOME`)
   for the Rust `cargo-ndk` build and 16KB page-size alignment.
4. **Rust 1.100+** with the Android target(s), for example:
   `rustup target add aarch64-linux-android`.
5. **`cargo-ndk`** on `PATH` (install with `cargo install cargo-ndk --locked`
   or a pinned prebuilt action in CI).
6. **Gradle wrapper bootstrap** (one-time, unless a real
   `gradle/wrapper/gradle-wrapper.jar` is later committed). The wrapper JAR is
   not fabricated offline on this branch; with Gradle 8.13+ installed run:

   ```bash
   cd android
   gradle wrapper --gradle-version 8.13 --distribution-type bin
   ```

   Until that runs, `./gradlew`/`gradlew.bat` exit with a clear missing-JAR
   message. Wrapper bootstrap is **UNVERIFIED**.

## Build commands

The shared wrapper script `packaging/android/build.sh` runs both stages:

```bash
# Debug native bridge + debug APK
packaging/android/build.sh

# Release native bridge + release AAB (unsigned)
packaging/android/build.sh --profile release

# Skip stages or target other ABIs / Gradle tasks
packaging/android/build.sh --skip-rust --task :app:lintDebug
packaging/android/build.sh --abi arm64-v8a,x86_64 --task :app:assembleDebug
```

Equivalent manual commands (from the repository root):

```bash
# 1. Cross-compile the JNI bridge into jniLibs (after Compass adds workspace
#    membership + Cargo.lock entry; --locked will fail until then)
cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs \
    build --release --locked -p lumina-android-bridge

# 2. Bootstrap the wrapper once (see above), then build/lint/test the app
cd android
./gradlew :app:assembleDebug
./gradlew :app:testDebugUnitTest :app:lintDebug
# Release AAB (Play Store artifact, currently unsigned):
./gradlew :app:bundleRelease
```

Expected outputs (once a real build exists):

- `android/app/build/outputs/apk/debug/app-debug.apk`
- `android/app/build/outputs/bundle/release/app-release.aab`
- `android/app/src/main/jniLibs/arm64-v8a/liblumina_android_bridge.so`

16KB page-size linker alignment (`-Wl,-z,max-page-size=16384`) is added by
`packaging/android/build.sh` for the Rust `.so`; verify the resulting ELF
program headers (`llvm-readelf -l` should show `LOAD ... 0x4000` alignment)
once the NDK toolchain is available.

## JNI bridge contract (v1, sync JSON strings)

`io.github.ethanffu.luminaplayer.bridge.LuminaBridge` is a Kotlin `object`
that loads `liblumina_android_bridge.so` in its `init` block. The external
methods match exported JNI symbols in `crates/lumina-android-bridge/src/lib.rs`:

| Kotlin external | JNI symbol (suffix after `Java_io_github_ethanffu_luminaplayer_bridge_LuminaBridge_`) | Payload |
| :--- | :--- | :--- |
| `nativeBridgeVersion()` | `nativeBridgeVersion` | crate version string |
| `nativeBridgeHealth()` | `nativeBridgeHealth` | JSON health/version/capabilities |
| `nativeInit(optionsJson)` | `nativeInit` | in: `{"dataDir":"...","configDir":"..."}`; out: init summary JSON |
| `nativeShutdown()` | `nativeShutdown` | out: `{"ok":true}` (idempotent) |
| `nativeCapabilities()` | `nativeCapabilities` | out: `ExoPlayerCapabilities` JSON |
| `nativeSnapshot()` | `nativeSnapshot` | out: `BridgeSnapshot` JSON |
| `nativeDispatch(actionJson)` | `nativeDispatch` | in: action JSON; out: `{"events":[...]}` |
| `nativePollEvents()` | `nativePollEvents` | out: `{"events":[...]}` |
| `nativePollHostCommands()` | `nativePollHostCommands` | out: `ExoPlayerOp[]` JSON array |
| `nativeOnHostEvent(eventJson)` | `nativeOnHostEvent` | in: host event JSON; out: `{"events":[...]}` |

`LuminaBridge.init(dataDir, configDir)` creates the directories and sends the
camelCase options JSON; the Rust bridge exports `LUMINA_DATA_DIR` and
`LUMINA_CONFIG_DIR`, loads `config.toml`, opens/creates `library.db` (falling
back to in-memory storage), and keeps one process-wide `Mutex<Option<State>>`.
Errors are thrown as Java `RuntimeException`; the Rust side wraps each FFI call
in `catch_unwind` so no panic crosses the boundary.

Action, host-op and host-event JSON shapes are identical to the OHOS bridge
precedent with `android:` message prefixes; see `docs/ANDROID.md` and
`crates/lumina-backend-android/src/exoplayer.rs`. Key shapes:

- Actions (`nativeDispatch`): `open_source`, `open_sources`, `enqueue_sources`,
  `play`, `pause`, `toggle_pause`, `stop`, `seek_absolute`, `seek_relative`,
  `set_volume`, `set_muted`, `set_speed`, `next_track`, `previous_track`,
  `set_hwdec`, `set_ab_loop`.
- Host ops (`nativePollHostCommands`): `load`, `play`, `pause`, `stop`,
  `release`, `seek`, `set_volume`, `set_mute`, `set_speed` with `seq` and
  `generation`.
- Host events (`nativeOnHostEvent`): `prepared`, `state`, `position`,
  `buffering`, `completed`, `error`, `warning`, `tracks`, `command_result`
  with `generation` and optional `seq`.
- `MediaSource`: `{"local_path":"..."}`, `{"uri":"file:///..."}`,
  `{"file_descriptor":{"fd":n,"display_name":"..."}}`.

## Explicitly unverified / limitations

- No Gradle/Kotlin/Android resource validation, dependency resolution, APK/AAB
  build or wrapper bootstrap has been run (no JDK/SDK/Gradle locally).
- No Android Rust target, `cargo-ndk` cross-build, `jni` 0.21 Android link,
  `.so` packaging or on-device JNI loading/calling has been verified.
- The placeholder `MainActivity` does not initialize the bridge, open files or
  create an `ExoPlayer`; `Media3Host`, SAF `content://` handling, Compose player
  UI and background `MediaSessionService` are Phase 1 work.
- English-only `strings.xml`; Play/F-Droid policy, signing and 16KB ELF
  alignment checks remain **UNVERIFIED** (see `packaging/android/README.md` and
  `docs/ANDROID.md`).
