# iOS/iPadOS platform plan

Status: initial P0 skeleton (W1, 2026-12-18; branch `ethanffu/ios-p0-skeleton`).
iOS and iPadOS share **one** Swift/SwiftUI codebase and **one** universal Xcode
app target (`TARGETED_DEVICE_FAMILY = "1,2"`); macOS remains Rust GPUI under
Tiller and is out of scope. This document is Sextant-owned and lives beside
`docs/OWNERSHIP.md`; shared docs/CI changes go through Helm -> Beacon.

Verification ceiling: the work host is Linux x86_64 (`rustc 1.100.0`) with **no**
`swift`, `swiftc`, `xcodebuild`, `clang` or Apple SDKs. Every Swift/SwiftUI
compile, Xcode project/scheme setting, Simulator run, AVFoundation/TestFlight
step and iOS Rust cross-compile is **UNVERIFIED** here. Verified locally:
`cargo fmt`/`clippy`/`test` for the two new pure-Rust crates, the host
`liblumina_ios_bridge.a` release build and exported C symbols, `bash -n` for the
packaging scripts, plist/JSON/XML/YAML parsing, and `git diff --check`.

## Owner-approved decisions and ownership boundaries

- Route A: pure-Rust contract crate + C ABI/JSON static library + SwiftUI host,
  mirroring the OHOS `lumina-backend-ohos`/`lumina-ohos-bridge` precedent.
- Minimum deployment target iOS/iPadOS **18.0**; bundle id
  **`io.github.ethanffu.luminaplayer`**.
- Sextant-owned paths changed in P0: `ios/**`, `crates/lumina-backend-ios/**`,
  `crates/lumina-ios-bridge/**`, `packaging/ios/**`, `docs/IOS.md`,
  `.github/workflows/release-ios.yml`. `assets/ios/**` is planned Sextant-owned
  but not created here; future icon source is Compass-owned
  `assets/icons/lumina-player.svg`.
- Untouched: root `Cargo.toml`/`Cargo.lock`, shared crates (`lumina-core`,
  `lumina-ui`, `lumina-platform`, `lumina-backend-mpv`, `lumina-app`), OHOS
  crates, shared CI workflows (`ci.yml`, `cross-platform.yml`, `ohos.yml`,
  `quality.yml`), other OS paths/docs, `assets/icons/**`,
  `.github/scripts/check-release-versions.sh`, secrets.
- Workspace membership: both new crates carry concrete metadata (version
  `0.1.0`, edition 2024, Apache-2.0, Rust 1.100) plus an empty `[workspace]`
  opt-out so they build/test standalone via `--manifest-path`. **Compass adds
  root workspace membership and converts them to workspace inheritance after
  merge**; `Cargo.lock` is untouched and no crate-local lockfile is committed.

## Architecture

### Swift app shell and `LuminaCoreKit` (`ios/**`)

- `ios/LuminaPlayer.xcodeproj` is hand-authored, Xcode 15/16-compatible
  `objectVersion = 56`, with one app target `LuminaPlayer`: `SDKROOT =
  iphoneos`, `SUPPORTED_PLATFORMS = "iphoneos iphonesimulator"`,
  `IPHONEOS_DEPLOYMENT_TARGET = 18.0`, `TARGETED_DEVICE_FAMILY = "1,2"`,
  `SWIFT_VERSION = 5.0`, `GENERATE_INFOPLIST_FILE = NO` with
  `LuminaPlayer/Info.plist`, `ASSETCATALOG_COMPILER_APPICON_NAME = AppIcon`,
  `CODE_SIGN_STYLE = Automatic`, `DEVELOPMENT_TEAM = ""` (signing blank/off by
  default), `MARKETING_VERSION = 0.1.0`, `CURRENT_PROJECT_VERSION = 1`.
  `project.pbxproj` is **UNVERIFIED** (cannot open Xcode on Linux).
- Local Swift Package `ios/LuminaCoreKit` (`swift-tools-version: 6.0`,
  targets in Swift 5 language mode, `platforms: [.iOS(.v18)]`, no external
  deps, pure Swift without UIKit/SwiftUI) holds the `BridgeClient` protocol,
  Codable DTOs mirroring Rust JSON field names (capabilities, snapshot/
  playlist/tracks/chapters, events, actions, op subset with forward-compatible
  unknown-op fallback), capability gating helpers (`supports(_:)`,
  `showsTrackSelectionControls`, ...) and XCTest fixtures asserting unsupported
  features hide controls. Swift compile/tests are **UNVERIFIED**.
- SwiftUI shell: `LuminaPlayerApp.swift` (`@main` WindowGroup;
  `NavigationSplitView` for regular-width iPad, `NavigationStack` single column
  for compact iPhone via `horizontalSizeClass`), `AppModel.swift` (`@Observable`),
  `ContentView.swift`, `LibraryView.swift`, `PlayerView.swift` (transport
  placeholder), `SettingsView.swift` (bridge status/capability gating + About)
  and `Bridge/LuminaBridgeClient.swift` (`PlaceholderBridgeClient` stub with a
  `#if canImport(LuminaIOSBridge)` note for C3). P0 links no C ABI library so
  the project builds before the xcframework exists.
- `Info.plist` is valid XML plist: display name, bundle id/version variables,
  `LSRequiresIPhoneOS`, empty `UILaunchScreen`, scene manifest, background
  `audio`, iPhone/iPad orientations, `ITSAppUsesNonExemptEncryption = false`,
  no `UIRequiresFullScreen`, no ATS exceptions, no `CFBundleDocumentTypes` in
  P0 (planned C4/C5). `PrivacyInfo.xcprivacy` is a valid minimal manifest
  (`NSPrivacyTracking false`; empty domains/collected/accessed arrays);
  required-reason API inventory lands with C5.
- `Assets.xcassets` has valid JSON catalogs only (single 1024 AppIcon entry,
  AccentColor, no binary files), matching the no-binary-placeholder policy in
  `assets/macos/README.md`. `ios/project.yml` is an optional XcodeGen
  regeneration aid; the committed `.xcodeproj` is the source of truth.

### Pure-Rust AVFoundation contract (`crates/lumina-backend-ios/**`)

`IosBackend` implements `lumina_core::PlaybackBackend` (`send_command`,
`subscribe_events`, `shutdown`, `sequences_events() == true`,
`hwdec_capabilities() -> [AutoSafe, VideoToolbox]`) with no Swift/AVFoundation/
libmpv/GPUI/desktop dependencies, so contract logic is host-testable.

- Wire JSON (`src/avplayer.rs`): `IosOp` (`{seq, generation, op, ...}`) op kinds
  `load/play/pause/stop/release/seek/set_volume/set_mute/set_speed/set_viewport/
  set_ab_loop/seek_chapter/take_screenshot/add_external_subtitle/
  set_video_transform/set_video_adjustments`; `IosEvent` host events
  (`prepared/state/position/buffering/completed/error/warning/tracks/chapters/
  current_chapter/screenshot_saved/screenshot_failed/command_result`); and the
  `IosCapabilities` feature/limits matrix.
- Command policy (`src/backend.rs`) is an exhaustive `match` over all core
  `PlaybackCommand` variants (future variants fail compile; no `todo!`/
  `unimplemented!`/panics). Supported commands enqueue host ops or update
  core-side viewport/timing state with clamped/sanitized values. Unsupported
  **cosmetic/config** commands (subtitle delay/style/visibility/cue/codepage,
  frame steps, crop, deinterlace, tone mapping, deband, interpolation, GLSL
  shaders, audio delay/EQ/device/normalization, network config, preferred
  languages, ReplayGain, gapless, channel mix, crossfade gain, visualizer)
  emit **one** `PlaybackEvent::Warning` (`ios: ... is not supported ...;
  ignored`) and return `Ok(())`. **Identity-critical** unsupported commands
  (`SetAudioTrack`, `SetSubtitleTrack`, `SetSecondarySubtitleTrack`) return
  `CoreError::Backend`; `Load` with `MediaSource::FileDescriptor` also returns
  `CoreError::Backend` (AVFoundation has no fdSrc; pass a sandbox path/URL).
- Generation/seq tracking mirrors OHOS: `Load`/`Stop` advance `generation`,
  publish `LoadStarted`/`StopApplied` before ops, drop stale/pre-load/closed
  host events without mutation, apply the pending start seek once on
  `Prepared`, and resolve `CommandResult` seq to a load error or non-load
  warning. `shutdown()` queues `Release`, invalidates the generation and closes
  subscribers idempotently.
- `src/bridge.rs` provides serde projections (`BridgeAction`, `BridgeEvent`,
  `BridgeSnapshot`, `BridgePlaylist`) and `parse_bridge_action`/
  `parse_ios_event` with prefixes `invalid_json:`/`invalid_action:`.
- Tests: `tests/wire_contract.rs` (JSON shapes/round-trips, capability flags,
  core DTO subset), `tests/backend_contract.rs` (markers/generation, stale
  events, pending seek, controller integration, host-event/command-result
  mapping, volume clamp, hwdec acceptance, degraded no-op policy over every
  unsupported kind, identity-critical errors, shutdown),
  `tests/bridge_contract.rs` (action/event JSON, snapshot projection, dispatch).

### Capability matrix (iOS v1 contract, AVFoundation feasibility)

Based on the Phase 0 survey (`/tmp/opencode/sextant-item94-ios-survey.md`);
runtime behavior is **UNVERIFIED** until C3/C4 on simulator/device.

| Area | iOS v1 capability flags | Notes |
| :--- | :--- | :--- |
| Transport, local + direct URL/HLS | `supports_local_playback`, `supports_network`, `supports_direct_url`, `supports_surface` = true; `supports_custom_headers`, `supports_network_config` = false | `AVURLAsset`/`AVPlayer`; HTTPS default, no ATS exceptions; `supports_ytdl`/`supports_ffmpeg` false. |
| File descriptors | `supports_fd = false` | `FileDescriptor` load returns `CoreError::Backend`. |
| Volume/speed/hwdec | `volume_max_percent = 100`, speed `0.25..=4.0`, `hwdec_modes = ["auto-safe","videotoolbox"]`, `supports_hwdec_control = false` | >100% clamps with one warning; other hwdec modes warn/ignore; AVFoundation chooses decoding. |
| Subtitles | `supports_external_subtitle = true`; `supports_ass_styling`, `supports_dual_subtitles`, `supports_subtitle_delay`, `supports_subtitle_style`, `supports_embedded_subtitle_extraction` = false v1 | External overlay contract only; no libass/ASS styling; richer overlay controls land in C4. |
| Chapters, A-B loop, screenshots, transforms/adjustments | `supports_chapters`, `supports_ab_loop`, `supports_screenshot`, `supports_video_transform`, `supports_video_adjustments` = true | Ops + host events in contract; AVFoundation/Core Image implementation lands in C3/C4. |
| Track select, crop, frame step | `supports_track_select`, `supports_video_crop`, `supports_frame_step` = false | Track selection is identity-critical until `AVMediaSelectionGroup`; crop/frame step warn/no-op. |
| libmpv effects | `supports_deinterlace`, `supports_tone_mapping_modes`, `supports_deband`, `supports_interpolation`, `supports_glsl_shaders` = false | Warning/no-op, never panics. |
| Audio DSP/audiophile | `supports_audio_delay`, `supports_audio_eq`, `supports_audio_normalization`, `supports_replaygain`, `supports_gapless`, `supports_channel_mix`, `supports_visualizer`, `supports_audio_devices` = false v1 | Deferred; system route UI owns devices; no mpv-style sink list. |
| Diagnostics/background | `supports_stats`, `supports_background_audio`, `supports_picture_in_picture` = true | Best-effort stats; background audio mode declared in Info.plist. |

### C ABI/JSON static library (`crates/lumina-ios-bridge/**`)

- `[lib] crate-type = ["staticlib", "rlib"]` (rlib for host tests, staticlib
  for iOS linking); no NAPI or desktop dependencies.
- Exports (`#[unsafe(no_mangle)] pub extern "C"`):
  `lumina_ios_bridge_version` (static C string, never freed),
  `lumina_ios_init`, `lumina_ios_capabilities`, `lumina_ios_snapshot`,
  `lumina_ios_dispatch`, `lumina_ios_poll_events`, `lumina_ios_poll_ops`,
  `lumina_ios_on_host_event`, `lumina_ios_shutdown`, `lumina_ios_free_string`.
  Hand-written header: `crates/lumina-ios-bridge/include/lumina_ios_bridge.h`
  (symbol names match `nm -g` on the host release staticlib).
- String-returning entry points return heap UTF-8 JSON freed by
  `lumina_ios_free_string` (NULL-safe); responses are `{"ok":...}` or
  `{"error":"<prefix>: ..."}` with stable prefixes `invalid_json:`,
  `invalid_action:`, `not_initialized:`, `already_initialized:`,
  `null_pointer:` (plus `core:`/`internal:` wrappers). Every entry point
  catches panics and never unwinds across FFI; calls share one process-wide
  mutex (threading/ownership documented in the header).
- `lumina_ios_init` accepts `{"config_dir":"...","data_dir":"..."}`
  (camelCase aliases also accepted), rejects empty paths and a second init
  (`already_initialized:`), creates directories, sets
  `LUMINA_CONFIG_DIR`/`LUMINA_DATA_DIR`, loads `config.toml` (defaults when
  absent) and opens `library.db` with in-memory fallback, then creates the
  singleton `IosBackend` + `PlaybackController`. **Swift must pass sandbox
  Application Support/Caches directories**, not repo/cwd. `shutdown()` is
  idempotent and resets the singleton; stateful calls afterward return
  `not_initialized:`.
- Host tests (`tests/c_abi.rs`) call the C functions under a test mutex:
  version/null safety, pre-init errors, init/dispatch/poll/snapshot/host-event/
  shutdown/re-init round-trip, malformed inputs, camelCase options, double init,
  in-memory DB fallback and unwritable-dir core errors.

### Packaging and workflow drafts (`packaging/ios/**`, `.github/workflows/release-ios.yml`)

- `packaging/ios/build-rust-xcframework.sh` builds the staticlib for
  `aarch64-apple-ios` and `aarch64-apple-ios-sim` (optionally lipo-ing
  `x86_64-apple-ios` when installed), checks targets with an actionable
  `rustup target add ...` error, and runs `xcodebuild -create-xcframework` with
  `crates/lumina-ios-bridge/include` into
  `ios/Frameworks/LuminaIOSBridge.xcframework` (generated, ignored via
  `ios/.gitignore`). `CARGO_TARGET_DIR` defaults to `<repo>/target`; uses
  `--manifest-path` and no `--locked`/`-p` until Compass adds workspace
  membership.
- `packaging/ios/import-signing.sh` and `ExportOptions.plist` are
  macOS/owner-gated drafts: no secrets/certificates in the repo;
  `import-signing.sh` reads only env vars by name (`IOS_CERT_P12_BASE64`,
  `IOS_CERT_PASSWORD`, `IOS_PROVISIONING_PROFILE_BASE64`, `IOS_TEAM_ID`) and
  never echoes values; `ExportOptions.plist` is a valid template with
  `YOUR_TEAM_ID` substituted to a temporary copy in CI
  (`method = app-store-connect`, `destination = upload`,
  `manageAppVersionAndBuildNumber = false`).
- `.github/workflows/release-ios.yml` (`name: iOS release (draft; gated)`) has
  only `workflow_dispatch` and `push: tags: ['v*']` — **no `pull_request`
  trigger** — `permissions: contents: read`, concurrency cancellation, and two
  variable-gated jobs: `simulator-build-test` (`macos-15`,
  `IOS_CI_ENABLED == 'true'`, unsigned Rust staticlib/xcframework build, host
  cargo tests, `xcodebuild` simulator build/test) and `archive-testflight`
  (`macos-15`, `needs` simulator job, `v*` tag + `IOS_CI_ENABLED` +
  `IOS_SIGNING_ENABLED`, signs/archives/exports, no upload step). Action SHAs
  match `ci.yml` exactly (`actions/checkout` v7.0.1,
  `dtolnay/rust-toolchain`, `Swatinem/rust-cache` v2). All commands and the
  simulator device name are **UNVERIFIED** comments/drafts.

## Build and verification

Verified on Linux host (exact evidence in the P0 PR body):
`cargo fmt --manifest-path ... -- --check`,
`cargo clippy --manifest-path ... --all-targets -- -D warnings`,
`cargo test --manifest-path ...` for both `lumina-backend-ios` (23 tests) and
`lumina-ios-bridge` (7 tests); host
`cargo build --manifest-path crates/lumina-ios-bridge/Cargo.toml --release`
plus `nm -g` symbol check; `bash -n packaging/ios/*.sh`; `plistlib` parsing of
`Info.plist`, `PrivacyInfo.xcprivacy`, `ExportOptions.plist`; JSON parsing of
asset catalogs; pbxproj/scheme structural balance/ID checks; PyYAML parse of
`release-ios.yml` (no `pull_request` trigger); `git diff --check`/status check
confirming root manifests/shared paths and crate-local lockfiles are untouched.

Requires macOS/Xcode and remains **UNVERIFIED**: all Swift/SwiftUI compile and
runtime; Xcode project/scheme opening or `xcodebuild` build/test; simulator
boot/destination names; AVFoundation/AVPlayer/AVAudioSession runtime; Rust iOS
cross-compile and xcframework assembly; signing/keychain/profile import,
archive/export, App Store Connect/TestFlight processing and device behavior. CI
activation: Beacon owns the shared PR `ios-simulator` job (not added in this
Sextant PR); `release-ios.yml` stays gated off until
`IOS_CI_ENABLED`/`IOS_SIGNING_ENABLED` are set after owner approval.

## Roadmap and follow-ups

- **C1 (done skeleton scope here):** pure-Rust `lumina-backend-ios` contract,
  capability matrix, degraded/no-op policy, generation/seq tests;
  `lumina-ios-bridge` C ABI/JSON singleton API, header and host tests.
- **C2 (shell skeleton here; macOS validation pending):** universal Xcode app
  target, adaptive SwiftUI shell, local `LuminaCoreKit` package with DTOs and
  gating tests, plist/privacy/asset catalogs, packaging drafts, docs.
- **C3 (next):** wire `LuminaIOSBridge.xcframework` + header into the app
  target, replace `PlaceholderBridgeClient` with C ABI calls, pass sandbox
  Application Support/Caches directories to `lumina_ios_init`, implement
  `AVPlayerHost.swift` basic ops (local file, transport, seek, speed, volume
  <=100%, mute, position/buffering/EOF/error), add a tiny licensed simulator
  fixture and init→dispatch→op→host event→snapshot smoke test.
- **C4:** AVFoundation parity slice: external subtitle overlay via core parsing,
  chapters, A-B loop, screenshots via `AVPlayerItemVideoOutput`/Core Image,
  transforms/adjustments, embedded track selection (`AVMediaSelectionGroup`),
  PiP/background audio, app document types; still no ASS styling, deinterlace/
  deband/interpolation/GLSL/tone-map modes, audio DSP v1 or yt-dlp/ffmpeg.
- **C5:** finalize privacy manifest required-reason inventory, app icon from
  `assets/icons/lumina-player.svg` to planned `assets/ios/**`, version/build
  parity integration, CI signing/TestFlight activation after owner
  prerequisites and approval.

Owner prerequisites: paid Apple Developer Program membership and Team ID,
App Store Connect app record reserving `io.github.ethanffu.luminaplayer`,
Distribution certificate/profile or App Store Connect API key stored as secrets
(never in repo), at least one physical device or TestFlight internal tester, and
App Store metadata/screenshots (iPhone + iPad for a universal app). Shared
follow-ups: **Compass** adds root workspace membership/`Cargo.lock` for both
crates and converts standalone metadata to workspace inheritance, adds generic
`BackendCapabilities`/`PlaybackBackend::capabilities()` to `lumina-core` with
back-compatible defaults, and decides iOS-aware `config_dir`/`data_dir` defaults
(bridge env overrides remain the P0 contract); **Beacon** records Sextant paths
in `docs/OWNERSHIP.md` (already listed as planned) and adds the shared PR
`ios-simulator` compile-only job to shared CI with review. Risks: hand-authored
pbxproj/scheme drift (structurally checked until Xcode opens it), untested
Swift/DTO drift (JSON fixtures mirror Rust), macOS runner Xcode/simulator device
assumptions, and all AVFoundation behavior on simulator/device.
