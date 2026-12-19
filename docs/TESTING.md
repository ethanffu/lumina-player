# Testing

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
```

The Linux P1 automated and manual acceptance checklist is in
[`docs/LINUX_P1_ACCEPTANCE.md`](LINUX_P1_ACCEPTANCE.md). Per-platform verification ceilings and
manual checklists are owned by `docs/ANDROID.md`, `docs/IOS.md`, `docs/WINDOWS.md`, `docs/MACOS.md`
and `ohos/README.md`.

The living cross-platform verification register is
[`docs/VERIFICATION.md`](VERIFICATION.md). It tracks VERIFIED / PARTIAL / UNVERIFIED status,
verification method, evidence and last verified commit/date per platform and feature group; update
requests go through Helm to Beacon-owned PRs rather than platform-local edits.

`.github/workflows/ci.yml` installs `rustfmt` + `clippy` and runs formatting, Clippy,
desktop-entry and AppStream validation, release-version parity and the workspace tests on Ubuntu
24.04 for pushes to `main` and pull requests (45-minute job timeout, read-only `contents: read`
permissions). It also has a separate `Android crates check` (`android-check`) job on Ubuntu 24.04
(30-minute timeout, inherited read-only `contents: read` permissions and concurrency cancellation,
no secrets/signing/artifact upload) that installs only `build-essential` and `pkg-config` and runs
`cargo fmt --all -- --check`,
`cargo check --locked --all-targets -p lumina-backend-android -p lumina-android-bridge`,
targeted `cargo clippy -p lumina-backend-android -p lumina-android-bridge --all-targets --locked -- -D warnings`
and `cargo test -p lumina-backend-android -p lumina-android-bridge --locked` (the bridge cdylib
has `test = false`, so its compile/Clippy coverage comes from the check/Clippy steps). This job is
host Linux coverage for the Android Rust crates only: it does not cross-compile to an Android
target, run `cargo-ndk`/NDK, load the JNI `.so` or execute on a device. The existing `msrv`
workspace check on Rust 1.100 also covers both Android crates because they are workspace members.

A separate `Android Gradle build check` (`android-build`) job on Ubuntu 24.04 (45-minute job
timeout, inherited read-only `contents: read` permissions and concurrency cancellation, no
secrets/signing/artifact upload, no NDK/emulator/Rust bridge build) sets up Temurin JDK 17, the
Android SDK packages `platform-tools`, `platforms;android-35` and `build-tools;35.0.0`, and
Gradle 8.13 (so the `gradle` command is available without the gitignored wrapper JAR), then runs
`gradle test lint assembleDebug --no-daemon --stacktrace` in `android/` (30-minute step timeout).
CI verifies the Compose/Kotlin shell's debug and release JVM unit tests, Android lint and unsigned
debug APK assembly only; the APK is not uploaded, no signing configuration is used, the Rust JNI
bridge is not built or packaged, and Android device/JNI-on-device/SAF/Media3/MediaSession runtime
behavior remains **UNVERIFIED**.

> **Maven Central HTTP 429 note (`android-build`):** if the job fails while downloading
> dependencies with HTTP 429 Too Many Requests (for example the transient `jsr305` POM fetch
> observed on PR #93 attempt 1), rerun the job once. This is an external transient rate limit,
> not an `android/` project failure; the plain rerun passed.

`.github/workflows/cross-platform.yml` runs `Cross-platform compile` with read-only permissions
and concurrency cancellation. Current `main` has:

- `Windows compile check` on `windows-latest`: `cargo check --workspace --all-targets --locked`
  (compile-only; it does not build/link libmpv or run Windows GUI/device checks).
- `macOS compile check` on `macos-15`: the same workspace compile check, then Homebrew
  `mpv`/`ffmpeg` installation and headless software-renderer tests (`LUMINA_RENDERER=sw`,
  `cargo test -p lumina-platform --locked` and `cargo test -p lumina-backend-mpv --locked`).
- `Windows platform tests` (`windows-test` job) on `windows-latest`: `cargo fmt --all -- --check`,
  targeted Clippy (`cargo clippy -p lumina-core --lib`, `-p lumina-mobile-core --all-targets`, and
  `-p lumina-ui --lib --no-deps`, all `--locked -- -D warnings`),
  `cargo test -p lumina-platform --tests --locked`,
  `cargo test -p lumina-mobile-core --locked`, Windows-clean `lumina-core` lib tests
  (`cargo test -p lumina-core --lib --locked` with the eight pre-existing Windows
  path/permission-semantics failures skipped explicitly: `config::tests::app_paths_validation_rejects_empty_and_relative_paths`,
  `cue::tests::resolves_sibling_audio_case_insensitively_and_blocks_traversal`,
  `export::tests::real_ffmpeg_encode_mp4_burns_special_subtitle_paths_with_correct_timing`,
  `export::tests::real_ffmpeg_export_reports_progress_into_reserved_path`,
  `playlist::tests::format_m3u_round_trips_cue_ranges_compatibly`,
  `playlist::tests::local_paths_containing_scheme_separator_round_trip_as_file_uris`,
  `state::tests::m3u_import_and_export_through_controller` and
  `state::tests::subtitle_delay_writeback_rejects_zero_cues_and_unwritable_targets_without_resetting`),
  plus the `app_paths`, `platform_capabilities` and `shared_contracts_models` integration test
  targets. The `lumina-core` step covers the Windows ACL/DACL (`windows_acl` and `config`
  config/temp-file DACL), UI locale probe, tolerant library scan and yt-dlp temp-config DACL tests
  added in #131. Full workspace Clippy is not enabled yet because it hits pre-existing Windows cfg
  warnings/errors in `lumina-core`/`lumina-platform`; `lumina-ui` test binaries also need `mpv.lib`,
  which is absent on `windows-latest`.
- `iOS simulator build check` (`ios-simulator` job) on `macos-15` (45-minute job timeout,
  inherited read-only `contents: read` permissions and concurrency cancellation, no
  secrets/signing/artifact upload, no Homebrew dependencies): host `cargo fmt --all -- --check`,
  `cargo clippy -p lumina-backend-ios -p lumina-ios-bridge --all-targets --locked -- -D warnings`
  and `cargo test -p lumina-backend-ios -p lumina-ios-bridge --locked`, an unsigned
  `xcodebuild -project ios/LuminaPlayer.xcodeproj -scheme LuminaPlayer -configuration Debug -sdk
  iphonesimulator -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build`
  step (20-minute timeout) that compiles and links the SwiftUI app and the Rust static library
  built by the Xcode pre-build script for the simulator target, and an unsigned
  `xcodebuild test -scheme LuminaCoreKit -destination 'platform=iOS Simulator,id=<available iPhone UDID>'
  CODE_SIGNING_ALLOWED=NO` SwiftPM XCTest run in `ios/LuminaCoreKit` (20-minute timeout). The
  existing `msrv` workspace check on Rust 1.100 also covers both iOS crates because they are
  workspace members. CI verifies these host Rust checks (fmt, Clippy, tests), the unsigned
  simulator build and the `LuminaCoreKit` SwiftPM XCTest suite only; it does not launch the
  simulator app, validate AVFoundation playback/track selection/full-screen or device runtime,
  cross-compile the Rust bridge for iOS devices, assemble the xcframework, or sign/upload test
  builds. These remain **UNVERIFIED**.

Metal/GPU/GUI coverage on macOS, iOS simulator/device runtime and Windows runtime/device
validation remain manual/unverified.
`.github/workflows/ohos.yml` (approved PR #31) runs unsigned Ubuntu 24.04 OHOS jobs using
Huawei CLT 5.1.0.840 from `repo.huaweicloud.com` (SHA256-verified; extracted tool tree cached by
version and SHA), with no secrets or signing. The `OHOS compile check` job loops
`cargo check --locked --target aarch64-unknown-linux-ohos -p <crate>` over an extensible `CRATES`
list currently set to `lumina-core lumina-backend-ohos lumina-ohos-bridge`; host Rust tests for
these crates run in the main workspace test job, not in `ohos.yml`. The
`OHOS ArkTS/HAP unsigned build` job builds `liblumina_ohos_bridge.so` with
`cargo build --locked -p lumina-ohos-bridge --target aarch64-unknown-linux-ohos --release`,
copies it into `ohos/entry/libs/arm64-v8a/`, runs `ohpm install --all` and
`hvigorw assembleHap --mode module -p product=default -p buildMode=debug --no-daemon` in `ohos/`,
and verifies the unsigned `entry-default-unsigned.hap` contains the bridge library, `module.json`,
`resources.index`, `ets/modules.abc` and resources via `unzip -l`. The job compiles and packages
only: it does not install or launch the HAP on a device/emulator, load/call the NAPI module, or
validate AVPlayer local/network URL playback, track selection, Preferences persistence,
`zh_CN`/dark resource selection, `default`/`tablet`/`2in1` form-factor behavior,
AVSession/background audio, signing, artifact upload or release. All on-device OHOS runtime
behavior remains **UNVERIFIED**.

### W2/P1 mobile CI coverage and unverified boundaries

W2/P1 mobile code is merged on `main` at this baseline (Android #102 merge `607ed2f`, iOS #101
merge `5d6afa1`, HarmonyOS #97 merge `3d3694f`), but CI verifies only the boundaries below; no
on-device runtime behavior is device-verified.

- **Android:** `android-check` verifies host fmt/check/Clippy/tests for
  `lumina-backend-android`/`lumina-android-bridge` (no Android target/NDK/`cargo-ndk` cross-build;
  the bridge is `test = false`, so its coverage is compile/Clippy only); `android-build` verifies
  Gradle JVM unit tests (debug and release), lint and unsigned debug APK assembly from
  `android/**`. CI does not load or execute the JNI `.so`, build/package the Rust bridge, run an
  emulator/device, or validate SAF/local/URL/Media3 playback, track discovery/selection,
  queue/settings persistence, fullscreen/orientation, MediaSessionService foreground/notification
  controls, Rust cross-compile/16KB packaging, signing or store distribution: all remain
  **UNVERIFIED** on device.
- **iOS/iPadOS:** `ios-simulator` verifies host Rust fmt/Clippy/tests for
  `lumina-backend-ios`/`lumina-ios-bridge`, an unsigned iOS Simulator `xcodebuild` compile/link
  of the SwiftUI app and Rust static library (via the Xcode pre-build script), and the unsigned
  `LuminaCoreKit` SwiftPM XCTest suite on an available iPhone simulator. CI does not launch the
  app, validate AVFoundation local/URL/HLS playback, embedded track selection, full-screen
  playback or C-ABI bridge calls on simulator/device, cross-compile the Rust bridge for iOS
  devices, assemble the xcframework, or sign/upload for TestFlight/App Store: these remain
  **UNVERIFIED**.
- **HarmonyOS:** `ohos.yml` verifies `aarch64-unknown-linux-ohos` Rust `cargo check` for
  `lumina-core`/`lumina-backend-ohos`/`lumina-ohos-bridge`, builds the NAPI bridge `.so`, and
  packages/verifies the unsigned debug HAP (`ohpm install --all` + `hvigorw assembleHap`, including
  the bridge library, `module.json`, `resources.index`, `ets/modules.abc` and resources). CI does
  not install/launch the HAP, execute NAPI calls, validate AVPlayer local/network URL playback,
  track selection, Preferences persistence, `zh_CN`/dark resource selection,
  `default`/`tablet`/`2in1` form-factor behavior, AVSession/background audio, signing, artifact
  upload or release: all remain **UNVERIFIED** on device.
- **W3/P2:** no mobile P2 runtime features are marked `Done` on `main` at this baseline; mobile P2
  cells are `Planned`/`Partial` in `docs/PARITY.md` and are not validated by device CI (Android's
  basic Media3 session/notification skeleton and iOS's declared background-audio mode are
  CI-compiled/declared only, while Now Playing and OHOS AVSession are absent).

Host Rust unit/contract tests for Android, iOS, OHOS and shared crates do run on the Linux
workspace CI and are listed under the crate coverage bullets below; they exercise contract JSON,
capability projection, host op/event sequencing and state logic, not device/OS framework runtime.

`.github/workflows/release-linux.yml` runs the same formatting and Clippy gates before building
release artifacts when triggered by a `v*` tag or manual dispatch.
`.github/workflows/quality.yml` runs cargo-deny (advisories, bans, sources; `deny.toml`) on
pushes to `main`, pull requests and a weekly schedule.
Quality gates on `main`: action SHA pinning (all workflow `uses:` entries are commit-pinned),
Dependabot configuration (`.github/dependabot.yml` for GitHub Actions and Cargo), cargo-deny audit
(`quality.yml` using `deny.toml`; advisories/bans/sources, no license checks), and an MSRV job
(`msrv` in `.github/workflows/ci.yml`, Rust 1.100).

- `lumina-core`: unit tests covering state machine, auto-advance, resume boundaries, storage
  upserts, queue persistence, schema migrations from v1 through v12, watch-time
  accumulation/seek filtering, `playback_stats` / `reset_watch_stats`, library folder
  sync/cascade and nested membership, favorites CRUD, cross-table search, global search merging,
  `is_favorite` sync, appearance/network/video/audio/extended subtitle config persistence and
  clamping (including legacy config defaults), chapter classification (EN/CJK + word-boundary
  false-positive guards), Prompt/Auto-Skip/dismiss/anti-loop state tests, shader stack CRUD and
  presets, queue sort/reverse/deduplicate cursor preservation, schema v8→v9 video metadata
  migration/backfill, v9→v10 custom smart playlist table migration/idempotency and
  v10→v11 and v11→v12 smart playlist rule/scope migration/idempotency (defaults preserving
  existing rules), folder-scoped (`any`/`all`) nested membership, deleted/nonexistent folder
  handling, tag require-all/match-any/exclusion case-insensitive filtering, stale
  probe-write rejection (including NULL `modified_at`), rescan
  preservation, probed duration re-sorting across `DurationDesc`/`DurationAsc`, missing-metadata
  keyset paging and all five library sort orders, library scan skipping dangling media,
  non-media and directory symlinks while indexing valid symlinks and still failing atomically on
  unreadable directories,
  hex color normalization, sleep timer countdown / extend / cancel / Pause vs Quit expiry / EOF
  interception, yt-dlp JSON parsing/options/headers, metadata/artwork/embedded-lyrics extraction,
  LRC parsing, playlist/discovery, config parsing including default keybindings and clamping,
  documentation drift regression tests (the `KEYBINDINGS.md` action table and `CONFIGURATION.md`
  reference must cover the default keybindings and active `Config` keys), chapters, A-B loop,
  bookmarks, video transforms (zoom/pan/rotate/flip/aspect), deinterlace/HDR tone mapping,
  color adjustments, audio delay/10-band EQ/devices/normalization and screenshot paths, video crop
  mode cycle/sanitization, export argv/filename sanitization, subtitle burn-in delay/style/
  encoding/escaping and embedded-track extraction argv/cleanup, contact-sheet grid/timestamp math
  and PNG composition, export collision handling (real-ffmpeg H.264 tests require `ffmpeg` with
  the `libx264` encoder and skip otherwise), concurrent subtitle downloads, local file URI
  encoding, danmaku XML/JSON parsing, XML entity unescaping, GB18030 decoding,
  blocklist filtering and deterministic lane collision scheduling.
- `lumina-backend-mpv`: unit tests and headless `ffmpeg`-generated integration tests (skipped when
  `ffmpeg` is unavailable): filter builders, crop filter generation, shader/option helpers,
  EGL/PBO GPU path, software fallback, resize, pause quiescence, seek, speed, volume/mute,
  resume offset, EOF, audio-only playback, invalid media, multi-chapter MKV chapter seeking,
  A-B loop, paused frame stepping, both screenshot modes, video zoom/pan/transforms/deinterlace/
  tone mapping/adjustments, crop filter rendering/composition with flips, async A-B clip/GIF/WebP
  export plus cancellation and contact-sheet generation on generated media, extended subtitle
  styling, audio delay/EQ + loudness normalization composition, `RefreshAudioDevices`, live
  `UpdateNetworkConfig`, thumbnail worker rendering/aspect/cache/shutdown, deband, interpolation,
  GLSL shader apply/clear + missing-file warning, subtitle visibility, subtitle cue seeking,
  preferred languages, `MediaStats::{file_format, file_size}`, background video probe
  ffmpeg/libmpv metadata extraction, batch draining, timeout/cancellation and clean shutdown.
- `lumina-platform`: MPRIS mappings/metadata (isolated-bus signal tests start `dbus-daemon` and
  skip when it is unavailable), IPC round-trip/conflict/stale-socket handling, inhibitor lifecycle,
  always-on-top outcomes.
- `lumina-ui`: unit tests covering default keybindings parse/match config and action labels,
  scoping, keymap overrides, bounded chord validation, duplicate-chord conflict detection, i18n
  catalog completeness in English and 简体中文 (including sidebar tab labels such as Transcript,
  split Settings tab routing and drafts, platform dialog/tray labels, and structured core OSD
  messages),
  `Language::resolve_from_env`, all six accent palettes and HUD opacity clamping, Mini Player
  window sizing across aspect ratios, OSD expiry, aspect-ratio contain math, artwork decoding,
  context-menu clamping/size estimation and shortcut hint formatting, export time parsing and
  active external/embedded subtitle target resolution, Media Info plain-text formatting
  (including local metadata file-size fallback), and transcript
  copy-all filtering, empty-query/all-cue output, no-match clipboard guard and multiline cue
  preservation. Embedded subtitle extraction tests cover text-codec detection, local `ffmpeg`
  muxed-MKV extraction/ordinal selection and cache hits, cancellation/timeout process cleanup,
  controller zero-based ordinal/read-only embedded document lifecycle, monotonic subtitle
  document revisions across same-size embedded replacements under identical queries, clears and
  embedded/external transitions, rejection of stale extraction results that reuse the same track
  ID after a media switch, single application of subtitle delay to cue/live timing, refusal to
  write delay back into extracted subtitle cache files, structured subtitle write-back OSD
  outcomes (zero/missing/unsupported/cache refusal, single and multiple cues, zero cues and
  failures) localized in English and 简体中文, and localized Transcript extraction
  states. Video-probe queue tests cover full pages of failures advancing past the first page,
  skipped/failed rows preserving cursor progression, library-refresh retries preserving partial
  completions while discarding pre-refresh in-flight results, and stale row restarts. Library
  grid tests cover virtualized requests past the first 24 items (including odd final rows),
  prefetch-bounded viewport windows, generation invalidation on filter changes/large scrolls,
  worker stale-generation result drops, LRU eviction at capacity and thumbnail shutdown; library
  row tests cover resolution/tag-overflow badges and sort-pill duration toggling.

### Parity program (W-A/W-B/W-C) host and CI test expectations

This section defines the expected verification hooks for parity-program work (`docs/PARITY.md`):
W-A mobile P2 parity, W-B mobile P3 non-exempt parity plus the exemption degrade audit, and W-C
desktop gaps including macOS menu bar/notifications/power and in-scope macOS HDR/10-bit/GPU
renderer work. New tests must run in the matching job below; device, simulator, emulator and
real-GPU/media runtime stays **UNVERIFIED** unless actual device/manual evidence is recorded in
`docs/VERIFICATION.md`. `docs/VERIFICATION.md` also defines the per-wave update cadence and the
required evidence format (status, method, CI run + commit, date).

#### Local vs CI expectations

Run the documented local checks before pushing on a Linux host:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
```

`cargo test --workspace --locked` covers host unit/contract tests for the shared crates and the
workspace mobile crates (`lumina-mobile-core`, `lumina-backend-android`, `lumina-backend-ios`,
`lumina-backend-ohos`; the cdylib bridges have `test = false` and get compile/Clippy coverage).
Use targeted commands while developing, for example `cargo test -p lumina-core --locked`,
`cargo test -p lumina-ui --locked`, `cargo test -p lumina-backend-mpv --locked`,
`cargo test -p lumina-platform --locked`, `cargo test -p lumina-mobile-core --locked`,
`cargo test -p lumina-backend-android --locked`, `cargo test -p lumina-backend-ios --locked` or
`cargo test -p lumina-backend-ohos --locked`, then run the full workspace checks before pushing.
Non-Linux platform tests (Windows, macOS, iOS simulator, Android Gradle, OHOS CLT/HAP) can only
be CI-verified on this Linux host; report them as CI-only/unverified locally rather than passing.
Headless `ffmpeg`/libmpv tests that skip when `ffmpeg` is unavailable must be reported as skipped.
Editing `.github/workflows/*.yml` triggers the affected workflows; docs-only PRs (`**.md`/
`docs/**`) still run the unfiltered required `Format, lint and test` check in `ci.yml`, while
`cross-platform.yml`, `ohos.yml` and `quality.yml` skip via their `paths-ignore`.

#### Expected coverage by target and CI job

| Target / new test area | Local expectation | CI job(s) and workflow | Verified boundary / UNVERIFIED |
| :--- | :--- | :--- | :--- |
| Shared core/UI/engine contracts (Compass, Prism, Chord) | `cargo test -p lumina-core -p lumina-ui -p lumina-backend-mpv --locked`; full workspace checks | `Format, lint and test` and `MSRV check (Rust 1.100)` in `ci.yml` (`msrv` runs locked `cargo check --workspace --all-targets`) | Host unit/headless contract tests only; GPU/GUI/hardware behavior stays manual/**UNVERIFIED** |
| Mobile shared core (Keel, `crates/lumina-mobile-core/**`) | `cargo test -p lumina-mobile-core --locked`; full workspace checks | `Format, lint and test` and `MSRV check (Rust 1.100)` in `ci.yml` | Host contract/state tests only; no device/runtime validation |
| Android Rust backends/bridges (Skiff) | `cargo fmt --all -- --check`; `cargo check --locked --all-targets -p lumina-backend-android -p lumina-android-bridge`; targeted Clippy/tests | `Android crates check` (`android-check`) in `ci.yml` (Ubuntu host) | Host Linux checks/tests for `lumina-backend-android` and `lumina-android-bridge`; bridge is `test = false`, so compile/Clippy only; no Android target/NDK/`cargo-ndk` cross-build or JNI runtime |
| Android P2/P3 Compose/Kotlin tests (Skiff) | `cd android && gradle test lint assembleDebug --no-daemon --stacktrace` with Temurin JDK 17, Android SDK 35/build-tools 35.0.0 and Gradle 8.13 | `Android Gradle build check` (`android-build`) in `ci.yml` (Ubuntu host) | Gradle debug + release JVM unit tests, lint and unsigned debug APK assembly. New P2/P3 tests must be JVM/Robolectric-level under `android/app/src/test/**` (current tests are plain JUnit4 + `org.json` with no Robolectric; adding Robolectric is Skiff-owned and still runs inside `gradle test`). No emulator/instrumented/device JNI/Media3/MediaSession runtime, signing or artifact upload: **UNVERIFIED** on device |
| iOS/iPadOS Rust crates and Swift app (Sextant) | On macOS: `cargo fmt --all -- --check`, targeted Clippy/`cargo test -p lumina-backend-ios -p lumina-ios-bridge --locked`, then `xcodebuild -project ios/LuminaPlayer.xcodeproj -scheme LuminaPlayer -configuration Debug -sdk iphonesimulator -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build`, and in `ios/LuminaCoreKit` `xcodebuild test -scheme LuminaCoreKit -destination 'platform=iOS Simulator,name=iPhone 16' CODE_SIGNING_ALLOWED=NO`; on this Linux host only the host Cargo steps run locally | `iOS simulator build check` (`ios-simulator`) in `cross-platform.yml` (macos-15) | Host Rust fmt/Clippy/tests for `lumina-backend-ios` and `lumina-ios-bridge`, unsigned iOS Simulator compile/link (including Xcode pre-build Rust static-library step), and `LuminaCoreKit` SwiftPM XCTest on an available iPhone simulator. CI does not launch the app, validate AVFoundation/track/full-screen/C-ABI runtime, device cross-compile/xcframework or signing: **UNVERIFIED** |
| HarmonyOS Rust crates and ArkTS/HAP (Lantern) | On a host with the OHOS target/CLT: `cargo check --locked --target aarch64-unknown-linux-ohos -p <crate>` and `cargo test -p lumina-backend-ohos --locked`; on this Linux host without CLT only host Cargo tests run locally, OHOS target check/HAP build are CI-only | `OHOS compile check` and `OHOS ArkTS/HAP unsigned build` in `ohos.yml` (Ubuntu 24.04 with cached Huawei CLT 5.1.0.840); host crate tests also run in `Format, lint and test` in `ci.yml` | CI checks `aarch64-unknown-linux-ohos` for the `CRATES` list (`lumina-core lumina-backend-ohos lumina-ohos-bridge`), builds the NAPI `.so` and packages/verifies the unsigned debug HAP. New OHOS Rust tests belong in host crate tests; a new target crate must be added to `CRATES` via Beacon. No device install/launch, ArkTS/NAPI/AVPlayer/AVSession runtime, signing or upload: **UNVERIFIED** |
| Linux desktop / shared desktop additions (Anchor, Compass, Prism, Chord) | Full documented checks on Ubuntu 24.04; targeted `cargo test -p lumina-platform -p lumina-backend-mpv --locked` etc. | `Format, lint and test`, `MSRV check (Rust 1.100)` in `ci.yml`; metadata steps desktop-entry/AppStream/version parity | Workspace tests plus Linux headless/acceptance tests (skip `ffmpeg`-less cases); interactive Wayland/X11 GUI, real GPU/hardware decode, dialogs, audio output and compositor checks stay manual **UNVERIFIED** |
| macOS desktop additions (Tiller W-C) | On macOS with Homebrew `mpv`/`ffmpeg`: `LUMINA_RENDERER=sw cargo test -p lumina-platform --locked` and `LUMINA_RENDERER=sw cargo test -p lumina-backend-mpv --locked`; this Linux host cannot execute macOS tests locally | `macOS compile check` in `cross-platform.yml` (macos-15) | Workspace compile check, Homebrew `mpv`/`ffmpeg`, headless software-renderer `lumina-platform` and `lumina-backend-mpv` tests. New macOS tests must land in those crates or an approved CI job; GUI/GPU/Metal/VideoToolbox/HDR/menu-bar/notifications/power runtime is device-**UNVERIFIED** |
| Windows desktop additions (Rudder W-C) | On Windows: `cargo fmt --all -- --check`, targeted Clippy (`lumina-core --lib`, `lumina-mobile-core --all-targets`, `lumina-ui --lib --no-deps`), `cargo test -p lumina-platform --tests --locked`, `cargo test -p lumina-mobile-core --locked`, Windows-clean `lumina-core` lib tests with the eight known path/permission failures skipped, and `cargo test -p lumina-core --locked --test app_paths --test platform_capabilities --test shared_contracts_models`; this Linux host cannot execute Windows tests locally | `Windows compile check` and `Windows platform tests` (`windows-test`) in `cross-platform.yml` (windows-latest) | Workspace compile check, shared fmt, targeted shared Clippy, `lumina-platform` test targets (Windows tests under `crates/lumina-platform/tests/windows_*.rs`), `lumina-mobile-core` shared tests, and Windows-clean `lumina-core` lib tests plus `app_paths`/`platform_capabilities`/`shared_contracts_models` integration targets (including Windows ACL/DACL, locale probe, tolerant library scan and yt-dlp temp-config DACL tests). Eight pre-existing Windows path/permission-semantics `lumina-core` lib tests remain explicitly skipped, and full workspace Clippy stays blocked by pre-existing Windows cfg warnings/errors in shared crates; `lumina-ui` test binaries need `mpv.lib` absent on windows-latest. New Windows tests should be in those targets or an approved CI job; libmpv build/link, GUI, media-key and hardware runtime are device-**UNVERIFIED** |

### Manual verification checklist (Linux Wayland, e.g. niri/sway/GNOME)

1. **Video & hardware decoding**: play a 1080p/4K H.264/HEVC file; the title bar badge shows
   `HW NVDEC` (NVIDIA) or `HW VA-API` (Intel/AMD); press `I` and confirm codec, resolution,
   pixel format, active hwdec, FPS, dropped frames and renderer `EGL/OpenGL (FBO + double PBO)`.
2. **Frame orientation & subtitles**: subtitles and video are upright; a matching `.srt` / `.ass`
   file loads automatically (including GBK/UTF-8 Chinese subtitles); `V` / `Shift+V` cycle primary
   and secondary bilingual subtitles; `Z` / `X` adjust delay with OSD feedback.
3. **Memory stability**: play for several minutes, resize the window, toggle fullscreen and the
   sidebar repeatedly; process memory and GPU atlas usage stay flat (no stale `RenderImage`s).
4. **Pause/idle**: pause playback; frames stop updating (no continuous CPU/GPU uploads) and the
   HUD auto-hides 2.5 s after the pointer rests; any key or mouse motion brings it back.
5. **Audio view**: open a tagged FLAC/MP3/M4A with embedded cover art; the album-art view shows
   title/artist/album, artwork and format badges; no black video canvas is rendered.
6. **Playlist & resume**: open files from a folder; siblings are queued; play partway, close the
   app, relaunch and confirm the saved queue is restored and playback resumes (positions inside the
   first 5 s or last 10 s start from 0). Check the History tab shows progress.
7. **MPRIS2**: `busctl --user get-property org.mpris.MediaPlayer2.lumina_player /org/mpris/MediaPlayer2 org.mpris.MediaPlayer2.Player PlaybackStatus`
   and tools such as `playerctl play-pause / next / position` control the player; metadata shows
   title/artist/album.
8. **Single instance**: run `lumina-player <another-video>` in a terminal while the player is open;
   the command exits and the new file loads in the existing window.
9. **Idle inhibition**: play video, verify the desktop's idle inhibitor is held; pause/stop and
   verify it is released (debug logs: `idle inhibitor acquired` / `released`).
10. **AppImage**: run `dist/Lumina_Player-*.AppImage` on Wayland and repeat a quick video playback.
11. **Seek thumbnails**: open a local 1080p/4K video, hover/scrub along the seek bar and confirm
    the preview card shows a decoded thumbnail, timestamp, chapter and nearest bookmark without
    stuttering playback; disable `Seek-bar video thumbnails` in Settings → Playback and confirm it
    switches to the compact timestamp/chapter pill; network streams skip thumbnails cleanly.
12. **Bookmarks**: press `Ctrl+D` at multiple positions, verify amber seek-bar markers and the `K`
    Bookmarks menu; jump, rename and delete bookmarks; restart and confirm SQLite persistence.
13. **Stage context menu**: right-click the video and audio stages (including near a corner),
    confirm the menu clamps inside the window, actions and shortcut hints work, and `Esc`/outside
    click dismisses without pausing or exiting fullscreen.
14. **Playlist DnD & History search**: drag queue rows by the grip handle (verifying the accent
    drop-edge highlight and current-playing highlight after reorder), use up/down fallback, and
    filter History live by title/URI.
15. **Lyrics**: open an audio file with a sidecar `.lrc` (including Chinese UTF-8 or GBK) or an
    embedded `USLT`/`LYRICS` tag; confirm the split album-art + lyrics layout, active-line
    highlighting/auto-scroll, click-a-line seek, `Y` toggle, Show/Hide Lyrics button and manual
    Load Lyrics from the audio stage context menu.
16. **Mini Player**: press `Ctrl+M` on a video (and on an audio track); verify the window resizes to
    the compact video/audio mini dimensions, the overlay/card controls work (pin, expand, close,
    play/pause, prev/next, mute/favorite, clickable seek bar), `Esc`/Expand restore the normal
    window size, sidebar and pin state, edge resize still works, and relaunching after quitting in
    mini mode restores the normal window size. On Wayland entering mini player must not auto-open
    the compositor window menu.
17. **Network & yt-dlp**: in Settings → Network confirm the yt-dlp badge shows `Detected: <path>`
    or `Not found`, change proxy/headers/cache/readahead/quality and verify `config.toml` updates
    and live playback still works (including direct HTTP/HLS URLs with yt-dlp absent); open Open
    URL, pick a quality preset and use Resolve Playlist (yt-dlp) on a playlist URL, confirming
    background resolution, queue titles/durations and OSD feedback.
18. **Language & appearance**: switch Settings → Appearance language between English and 简体中文
    and confirm all UI copy and input placeholders update immediately; test System/Dark/Light theme
    mode, each accent swatch, HUD opacity and auto-hide presets; verify `[appearance]` persists and
    legacy config files without `[appearance]`/`[network]` still load.
19. **Library, favorites & Global Search**: add a folder in the Library sidebar tab and verify
    async recursive scanning, hidden-dir skipping, folder chip counts/removal, Rescan, kind filters
    and search; verify local videos gain probed duration/dimensions in the background (status rows
    update without blocking playback, list rows show resolution badges plus watched/tag/favorite
    badges, `Duration` sorting reflects probed durations, and a folder with more than 24 items
    scrolls smoothly in Grid mode with thumbnails loading and evicting cleanly; rescan and filter
    switches preserve probed metadata and discard stale thumbnails); use `H`/heart buttons to
    favorite/unfavorite from title bar, audio view, audio mini player and context menu; verify
    Favorites Play All and search; open Global Search (`Ctrl+F`) and test category chips, Up/Down
    selection, Enter play, Shift+Enter enqueue and Esc close; test opening an existing v1–v11
    `library.db` migrates to v12 without history/bookmark loss or losing existing rows while
    adding `custom_smart_playlists` (v10), its v11 rule columns and its v12 tag-exclusion/
    require-all/folder-scope columns plus `custom_smart_playlist_folders`, with existing rules
    keeping their behavior.
20. **Advanced A/V, subtitle styling, audio devices, sleep timer & stats**: test video zoom
    (`Ctrl+=` / `Ctrl+-` / `Ctrl+0`), pan (`←`/`↑`/`↓`/`→`/Center), deinterlace (`D`), and HDR tone
    mapping in the Video menu and Settings → Playback; adjust subtitle scale (`Shift+G` / `Shift+F`)
    and vertical position live in the Subtitles menu and customize color swatches, outline size,
    background box opacity, bold and ASS override in Settings → Subtitles; open the Audio menu to
    refresh/switch audio output devices and toggle Loudness Normalization (`Off` / `Dynamic` /
    `EBU R128`) alongside the 10-band EQ; arm Sleep Timer (`Ctrl+T`) with duration presets, `+15m`
    extend, End of File and Pause vs Quit actions and confirm the amber title-bar countdown pill;
    inspect `I` diagnostics for Color/HDR, Deinterlace, Tone Mapping, Output Device, Stream Cache
    and Sleep Timer; open Settings → Stats to verify watch-time/play-count cards, clicking a Top 5
    item plays it, and Reset Watch Stats clears counters after inline confirmation.
21. **Phase 6 — shaders, smart chapter skip, subtitle tools & media info**: in the Video menu toggle
    Debanding (`Shift+D`) and Motion Interpolation; inspect the active shader count badge; import
    `.glsl`/`.hook` files in Settings → Video (shaders directory path, Import, Rescan), verify
    the discovered checklist, reorder/remove/clear the active stack, save a preset via **Save
    Current…**, apply/delete presets and confirm the Video menu quick preset pills; on the software
    renderer confirm the subtle OSD note when enabling shaders; open a chaptered file (or simulate
    Intro/Ending chapters) and verify the floating **Skip Intro** / **Skip Outro** pill with `G`
    hint and `×` dismiss, `G` seek/advance behavior, and Settings → Playback chapter skip mode
    `Off`/`Prompt`/`Auto-Skip` plus editable Intro/Outro pattern lists (including anti-loop seek-back
    on Auto-Skip); toggle subtitles with `U` and step cues with `Ctrl+Left`/`Ctrl+Right` from the
    Subtitles menu; set preferred audio/subtitle languages (`alang`/`slang`) and reload to verify
    they persist; open Media Info (`Ctrl+I`) and verify General/Video/Audio/Tracks & Structure
    sections, local file-size fallback, and Copy Info clipboard + OSD; use the Playlist toolbar
    (`A–Z`, `Z–A`, `Duration`, `Reverse`, `Deduplicate`) and Library sort pills (`Name`, `Recent`,
    `Duration`) with matched-count badge; inspect Stats overlay Deband/Interpolation/GLSL rows and
    context-menu Media Info/Toggle Subtitles/Skip Chapter entries; check Settings → Shortcuts lists
    all default actions with duplicate-chord warning badges and rejects oversized/invalid chords;
    verify a legacy `config.toml` still loads with defaults; check all six sidebar tabs (Playlist,
    Library, Favorites, Saved, History and Transcript) render and switch correctly.
