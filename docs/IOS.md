# iOS/iPadOS platform plan

Status: P1 basic playback loop implemented (W2, branch `ethanffu/ios-p1-playback`,
PR #101), building on the P0 skeleton (W1). iOS and iPadOS share **one**
Swift/SwiftUI codebase and **one** universal Xcode app target
(`TARGETED_DEVICE_FAMILY = "1,2"`); macOS remains Rust GPUI under Tiller and is
out of scope. This document is Sextant-owned and lives beside
`docs/OWNERSHIP.md`; shared docs/CI changes go through Helm -> Beacon.

Verification ceiling: the work host is Linux x86_64 (`rustc 1.100.0`) with **no**
`swift`, `swiftc`, `xcodebuild`, `clang` or Apple SDKs. Verified locally:
`cargo fmt`/`clippy`/`test` for `lumina-backend-ios`/`lumina-ios-bridge`,
`bash -n` for packaging/Xcode scripts, plist/JSON/XML parsing, pbxproj
structural checks and `git diff --check`. The shared macOS `ios-simulator` CI
job (Beacon PR #88) compiles and links the Xcode app target with the Rust
static library. **UNVERIFIED**: simulator/device runtime behavior,
AVFoundation playback/track selection/AB loop/fullscreen/PiP, Swift/XCTest
runtime execution, Rust iOS device cross-compile, xcframework assembly,
signing/TestFlight/App Store, and macOS runner Xcode/SDK version specifics.

## Owner-approved decisions and ownership boundaries

- Route A: pure-Rust contract crate + C ABI/JSON static library + SwiftUI host,
  mirroring the OHOS `lumina-backend-ohos`/`lumina-ohos-bridge` precedent.
- Minimum deployment target iOS/iPadOS **18.0**; bundle id
  **`io.github.ethanffu.luminaplayer`**.
- Sextant-owned paths: `ios/**`, `crates/lumina-backend-ios/**`,
  `crates/lumina-ios-bridge/**`, `packaging/ios/**`, `docs/IOS.md`,
  `.github/workflows/release-ios.yml` (not modified in W2). `assets/ios/**` is
  planned Sextant-owned but not created; future icon source is Compass-owned
  `assets/icons/lumina-player.svg`.
- Shared-layer status already landed on `main`: Compass PR #86 added root
  workspace membership for both iOS crates (workspace inheritance);
  Keel/Compass added generic `PlaybackCapabilities`/`BackendFeature`/
  `PlaybackBackend::capabilities()` in `lumina-core`; Compass T3 added
  `AppPaths`/`init_app_paths` in `lumina-core::config`; Beacon PR #88 added the
  shared `ios-simulator` job to `.github/workflows/cross-platform.yml`; Keel
  PR #94 added the T4 FFI bridge alignment doc.
- Untouched in W2: root `Cargo.toml`/`Cargo.lock`, shared crates (`lumina-core`,
  `lumina-mobile-core`, `lumina-ui`, `lumina-platform`, `lumina-backend-mpv`,
  `lumina-app`), OHOS/Android/macOS/Windows paths, shared CI workflows, other
  shared docs, `assets/**`, secrets.

## Architecture

### SwiftUI P1 app (`ios/LuminaPlayer/**`, `ios/LuminaCoreKit/**`)

- `ios/LuminaCoreKit` (local SwiftPM package, Swift tools 6.0, targets in Swift
  5 language mode, iOS 18, pure Swift) holds `BridgeClient`, Codable DTOs and
  capability gating. P1 adds the generic `PlaybackCapabilities` DTO
  (`features`, `hwdec.modes`, `volume_min/max`, `speed_range`, `revision`) and
  gating helpers (`supportsFeature(_:)`, `clampVolume(_:)`, `clampSpeed(_:)`,
  `supportsAudioTrackSelection`, `supportsSubtitleTrackSelection`, hwdec mode
  checks). `BridgeCapabilities` decodes the additive `playbackCapabilities`
  field as optional so legacy bridge JSON still works; legacy helpers fall back
  to the old flags. New bridge actions/ops (`set_audio_track`,
  `set_subtitle_track`, `play_playlist_index`, `remove_playlist_item`,
  `clear_playlist`, `set_repeat_mode`, `add_external_subtitle`) are modelled in
  the DTOs. XCTest fixtures cover JSON decoding/gating and legacy fallback;
  Swift test execution is UNVERIFIED locally/CI.
- `Bridge/LuminaBridgeClient.swift`: `CABridgeClient` (typealias
  `LuminaBridgeClient`) replaces the P0 placeholder. It calls the 10
  `lumina_ios_*` C symbols through the bridging header, initializes with four
  app-sandbox directories (`Application Support/LuminaPlayer/Config`,
  `Application Support/LuminaPlayer/Data`, `Caches/LuminaPlayer`,
  `tmp/LuminaPlayer`), decodes JSON envelopes, frees every returned string via
  `lumina_ios_free_string`, and reports bridge errors. All calls happen on the
  main thread; Rust serializes entry points with one process-wide mutex.
- `AppModel.swift` (`@Observable`) owns the bridge client, capability matrix,
  snapshot, persisted settings (`UserDefaults`: default volume, default speed,
  autoplay, queue/repeat mode), scoped-URL access for document picker files,
  a 0.2 s main-run-loop timer that drains host ops/controller events and
  refreshes snapshots, and user actions (open/enqueue files and URLs, transport,
  seek, volume/mute, speed, track selection, queue play/remove/clear, next/
  previous). Capability gating clamps volume/speed and disables unsupported
  network/track actions.
- `Player/AVPlayerHost.swift`: owns `AVPlayer`/`AVPlayerItem`, executes queued
  `IosOp`s (`load` local path/direct URL, `play`/`pause`/`stop`/`release`,
  absolute zero-tolerance `seek`, volume 0–100% -> 0.0–1.0, mute, speed/rate,
  viewport no-op, A-B loop, track selection, degraded warning/no-op for
  future C4 ops) and reports host events (`prepared`, `state`, `position`,
  `buffering`, `completed`, `error`, `warning`, `tracks`,
  `screenshot_failed`, `command_result`) back through `lumina_ios_on_host_event`.
  Item readiness/duration/dimensions/tracks are read from AVFoundation; audio/
  subtitle options come from `AVMediaSelectionGroup` (`.audible`/`.legible`)
  and selection uses `AVPlayerItem.select(_:in:)`; KVO/notification/timer
  observers are cleaned up on item swap/stop/deinit.
- `Player/PlayerSurfaceView.swift`: `UIView` backed by `AVPlayerLayer`
  (`videoGravity = .resizeAspect`) wrapped in `UIViewRepresentable`.
- SwiftUI P1 UI: `LibraryView` uses `.fileImporter` (media UTTypes incl.
  mkv/m4v when registered; security-scoped URLs retained for the session) plus a
  direct http(s)/HLS URL input sheet with empty/malformed URL validation, lists
  the core playlist queue with tap-to-play, swipe delete and clear; `PlayerView`
  shows the video surface/placeholder, buffering/loading state, error banner,
  scrubber that avoids fighting while dragging, play/pause/toggle, stop,
  ±10 s skip, next/previous, volume slider capped by capabilities (100% default),
  mute, capability-limited speed menu, track pickers (audio/subtitle)
  gated/disabled with explanation, and a full-screen cover
  (`FullScreenPlayerView`) with adaptive GeometryReader layout;
  `SettingsView` shows bridge status, generic capability summary (feature
  count, volume/speed ranges, hwdec modes), persisted defaults/autoplay/queue
  mode, platform feature flags and About (`0.1.0 (1)`, bundle id, iOS/iPadOS
  18.0+). `ContentView` keeps `NavigationSplitView` for regular-width iPad and
  `NavigationStack` for compact iPhone. All runtime UI/AVFoundation behavior is
  **UNVERIFIED** until run on simulator/device.

### Pure-Rust AVFoundation contract (`crates/lumina-backend-ios/**`)

`IosBackend` implements `lumina_core::PlaybackBackend` (`send_command`,
`subscribe_events`, `shutdown`, `sequences_events() == true`,
`hwdec_capabilities() -> [AutoSafe, VideoToolbox]`, and now
`capabilities()`), with no Swift/AVFoundation/libmpv/GPUI/desktop dependencies.

- Generic capabilities: `IosCapabilities::shared_playback_capabilities()`
  projects the legacy platform flags onto `lumina_core::PlaybackCapabilities`
  in canonical `BackendFeature::ALL` order (`volume_min = 0.0`,
  `volume_max = 100.0`, `speed_range = 0.25..=4.0`, `hwdec.modes = auto-safe +
  videotoolbox`, `revision = 0`, no `VolumeBoost`). The honest iOS v1 matrix
  advertises only `local_path_source`, `network_uri_source`,
  `audio_track_selection`, `subtitle_track_selection`, and `ab_loop` until the
  Swift host implements the remaining features. External subtitles, chapters,
  screenshots, video transforms/adjustments, stats, background audio and PiP
  are reported unsupported (absent from `features` and their commands removed
  from `supported_commands`); desktop/libmpv features (fd source, secondary
  subtitles, subtitle delay/style, crop, frame step, deinterlace/tone-map/
  deband/interpolation/GLSL, audio DSP/EQ/devices/normalization/ReplayGain,
  gapless, channel mix/crossfade, visualizer, network config, live metadata,
  active subtitle cue) remain absent. `IosBackend::capabilities()` returns this
  projection so `PlaybackController` no longer sees `desktop_full`; tests assert
  it differs from `desktop_full` and matches the legacy matrix.
- `IosCapabilities::ios_v1()` sets true only for host-implemented behavior
  (`supports_local_playback`, `supports_network`, `supports_direct_url`,
  `supports_surface`, `supports_track_select`, `supports_ab_loop`) and keeps
  `CommandKind::SetAudioTrack`/`SetSubtitleTrack` plus `SetAbLoop` in
  `supported_commands`. Chapters, screenshots, external subtitles, video
  transforms/adjustments, background audio, PiP and stats are false until the
  Swift host implements them; the wire op/event enums stay intact for forward
  compatibility. The legacy flags and the generic `playbackCapabilities` field
  are populated from one source so they cannot contradict each other. The field
  serializes as camelCase `playbackCapabilities` with the exact shared
  `PlaybackCapabilities` shape (`features` snake_case array, `hwdec.modes`,
  `volume_min`, `volume_max`, `speed_range{min,max}`, `revision`).
- Wire JSON (`src/avplayer.rs`): `IosOp` op kinds
  `load/play/pause/stop/release/seek/set_volume/set_mute/set_speed/
  set_audio_track/set_subtitle_track/set_viewport/set_ab_loop/seek_chapter/
  take_screenshot/add_external_subtitle/set_video_transform/
  set_video_adjustments`; `IosEvent` host events
  `prepared/state/position/buffering/completed/error/warning/tracks/chapters/
  current_chapter/screenshot_saved/screenshot_failed/command_result`.
- Command policy (`src/backend.rs`) is an exhaustive `match` over all core
  `PlaybackCommand` variants (future variants fail compile; no `todo!`/
  `unimplemented!`/panics). `SetAudioTrack`/`SetSubtitleTrack` enqueue
  `set_audio_track`/`set_subtitle_track` ops (a `None` subtitle id deselects
  subtitles); `SetSecondarySubtitleTrack` still returns `CoreError::Backend`.
  `SetAbLoop` enqueues its op as implemented; the downgraded
  `SeekChapter`/`TakeScreenshot`/`AddExternalSubtitle`/`SetVideoTransform`/
  `SetVideoAdjustments` commands degrade with one `PlaybackEvent::Warning` per
  kind and return `Ok(())` instead of enqueueing an unimplemented host op.
  Unsupported cosmetic/config commands follow the same warning/no-op policy;
  `Load` with `MediaSource::FileDescriptor` returns `CoreError::Backend`.
  Generation/seq tracking, pending start seek and `CommandResult` handling
  mirror the previous contract.
- `src/bridge.rs` projects `BridgeAction` (now including track selection,
  `add_external_subtitle`, `play_playlist_index`, `remove_playlist_item`,
  `clear_playlist`, `set_repeat_mode`), `BridgeEvent`, `BridgeSnapshot` (adds
  `last_error`) and `BridgePlaylist`; tests cover JSON shapes, dispatch and
  controller state.
- Tests: `tests/wire_contract.rs`, `tests/backend_contract.rs` (including
  shared capability projection and track-selection flow),
  `tests/capability_honesty.rs` (cross-checks advertised commands/flags against
  the Swift `AVPlayerHost.swift` switch handlers and rejects false-flag leaks),
  `tests/bridge_contract.rs`, and `crates/lumina-ios-bridge/tests/c_abi.rs`.

### Capability matrix (iOS v1 contract, AVFoundation feasibility)

Runtime behavior remains **UNVERIFIED** until simulator/device validation.
`playbackCapabilities` is derived from these flags; UI controls consult the
generic capabilities.

| Area | iOS v1 capability flags | P1 host notes |
| :--- | :--- | :--- |
| Transport, local + direct URL/HLS | `supports_local_playback`, `supports_network`, `supports_direct_url`, `supports_surface` = true; `supports_custom_headers`, `supports_network_config` = false | `AVURLAsset`/`AVPlayer`; HTTPS default, no ATS exceptions; no yt-dlp/ffmpeg. |
| File descriptors | `supports_fd = false` | `FileDescriptor` load returns `CoreError::Backend`. |
| Volume/speed/hwdec | `volume_max_percent = 100`, speed `0.25..=4.0`, `hwdec_modes = ["auto-safe","videotoolbox"]`, `supports_hwdec_control = false` | Host maps 0–100% to `AVPlayer.volume` 0–1, clamps speed, sets `player.rate`; >100% clamps with warning; AVFoundation chooses decoding. |
| Tracks | `supports_track_select = true`; `supports_dual_subtitles` = false | Host enumerates `AVMediaSelectionGroup` audible/legible options, reports `tracks` events and selects via `AVPlayerItem.select(_:in:)`. Secondary subtitles remain unsupported. |
| Subtitles | `supports_external_subtitle = false`; `supports_ass_styling`, `supports_subtitle_delay`, `supports_subtitle_style`, `supports_embedded_subtitle_extraction` = false | Embedded selection works via media selection; external subtitle overlay is not implemented in the Swift host, so the capability reports unsupported and `add_external_subtitle` is absent from `supported_commands` (backend degrades with a warning). Lands in later W-A/W-B phases. |
| A-B loop | `supports_ab_loop = true` | P1 host implements A-B loop in the time observer; `set_ab_loop` is advertised and enqueued. |
| Chapters, screenshots, transforms/adjustments | `supports_chapters`, `supports_screenshot`, `supports_video_transform`, `supports_video_adjustments` = false | Not implemented in the Swift host; `seek_chapter`/`take_screenshot`/`set_video_transform`/`set_video_adjustments` are absent from `supported_commands` and backend commands degrade with a single warning. Lands in later W-A/W-B phases. |
| Crop, frame step | `supports_video_crop`, `supports_frame_step` = false | Warning/no-op. |
| libmpv effects | `supports_deinterlace`, `supports_tone_mapping_modes`, `supports_deband`, `supports_interpolation`, `supports_glsl_shaders` = false | Warning/no-op, never panics. |
| Audio DSP/audiophile | `supports_audio_delay`, `supports_audio_eq`, `supports_audio_normalization`, `supports_replaygain`, `supports_gapless`, `supports_channel_mix`, `supports_visualizer`, `supports_audio_devices` = false | Deferred; system route UI owns devices. |
| Diagnostics/background | `supports_stats`, `supports_background_audio`, `supports_picture_in_picture` = false | No host stats, AVAudioSession/background-audio or PiP implementation exists yet; the background audio mode in Info.plist is not an implementation claim. Reported unsupported until later W-A/W-B phases. |

### C ABI/JSON static library (`crates/lumina-ios-bridge/**`) — T4 alignment status

- `[lib] crate-type = ["staticlib", "rlib"]`; no new C ABI exports (still the
  same 10 `lumina_ios_*` symbols plus version/free). Header:
  `crates/lumina-ios-bridge/include/lumina_ios_bridge.h`.
- **T4 alignment done in W2**:
  - `IosBackend` overrides `PlaybackBackend::capabilities()` (revision 0,
    volume max 100, AutoSafe+VideoToolbox, narrow feature matrix) — see above.
  - Init paths now use `lumina_core::init_app_paths(AppPaths::new(config_dir,
    data_dir, cache_dir, temp_dir))`; `std::env::set_var` was removed. Existing
    `config_dir`/`data_dir` options stay compatible; optional snake/camel
    `cache_dir`/`cacheDir` and `temp_dir`/`tempDir` are accepted with defaults
    `data_dir/cache` and `cache_dir/tmp`. All four paths must be non-empty
    absolute paths; directories are created by the bridge. `config.toml` and
    `library.db` resolve from the injected directories (`LUMINA_*` env vars
    remain a lower-precedence fallback in `lumina-core` for non-FFI callers).
    Same-directory re-init after `shutdown` works; a conflicting re-init
    returns `already_initialized:` (and a second init while initialized remains
    `already_initialized:`).
  - Every error response keeps the legacy `"error": "<prefix>: <detail>"`
    string and adds `"errorCode"` with stable mobile snake_case codes:
    `not_initialized`, `already_initialized`, `invalid_input` (invalid_json /
    invalid_action / null_pointer / CoreError::Config/Metadata/InvalidInput),
    `unsupported_feature`, `backend`, `storage`, `io` (CoreError::Io and
    directory I/O failures), `internal`. Panics/invalid UTF-8 are wrapped and
    never unwind across FFI.
  - Both `lumina_ios_capabilities()` and the init response expose
    `playbackCapabilities` containing the shared `PlaybackCapabilities` JSON
    (`features` snake_case array, `hwdec.modes`, `volume_min`, `volume_max`,
    `speed_range{min,max}`, `revision`) additively alongside all legacy fields.
    Optional `uiCapabilities` (`UiCapabilitySnapshot` shape) was **not** added
    in W2; follow-up below. `HostBridge`/`HostSession`/`MobileError` type
    adoption was skipped to avoid adding `lumina-mobile-core` to
    `Cargo.lock`/root manifests; the wire-compatible `errorCode` and behavior
    match the shared contract.
- Wire actions now include `set_audio_track`/`set_subtitle_track` (nullable
  `track_id`), `add_external_subtitle`, `play_playlist_index`,
  `remove_playlist_item`, `clear_playlist`, `set_repeat_mode`; responses are
  `{"ok":true}` or `{"events":[...]}` as before; `poll_ops` returns the queued
  `IosOp` array; `on_host_event` translates `IosEvent` JSON.
- Host tests (`tests/c_abi.rs`) cover 10-symbol round-trip, null/pre-init
  errors, errorCode mapping, four-directory init/AppPaths injection,
  relative/empty path rejection, conflicting re-init, in-memory DB fallback,
  malformed inputs, capability JSON, track-selection flow, queue actions and
  shutdown/re-init.

### Packaging and shared CI (`packaging/ios/**`, `ios/scripts/**`)

- `ios/scripts/build-rust-bridge.sh` (called by the Xcode Run Script phase
  `Build Rust Bridge` before Sources) prepends `$HOME/.cargo/bin`, maps
  `PLATFORM_NAME`/`ARCHS` to `aarch64-apple-ios`, `aarch64-apple-ios-sim` and
  `x86_64-apple-ios`, installs missing targets with `rustup target add`, runs
  `cargo build --locked -p lumina-ios-bridge --lib --release --target <triple>`
  with `CARGO_TARGET_DIR` defaulting to repo `target/`, and writes
  `ios/Frameworks/liblumina_ios_bridge.a` (lipo when multiple simulator slices
  are requested; gitignored).
- Xcode target (`project.pbxproj` objectVersion 56, one app target): adds
  `SWIFT_OBJC_BRIDGING_HEADER`, `HEADER_SEARCH_PATHS` including
  `$(SRCROOT)/../crates/lumina-ios-bridge/include`, `LIBRARY_SEARCH_PATHS`
  including `$(SRCROOT)/Frameworks`, `OTHER_LDFLAGS` with
  `-llumina_ios_bridge` plus Security/CoreFoundation/SystemConfiguration,
  `ENABLE_USER_SCRIPT_SANDBOXING = NO`, the Rust bridge build phase and all new
  Swift file references/sources. `ios/project.yml` is kept as an optional
  XcodeGen regeneration aid; the committed `.xcodeproj` remains the source of
  truth. The project is structurally checked locally and compiled/linked in
  macOS CI; Xcode opening/runtime remains UNVERIFIED.
- `packaging/ios/build-rust-xcframework.sh` now builds the workspace member
  with `--manifest-path <repo>/Cargo.toml --locked -p lumina-ios-bridge --lib
  --release --target <triple>` and assembles
  `ios/Frameworks/LuminaIOSBridge.xcframework` for device + simulator; macOS
  execution is UNVERIFIED.
- Shared CI: Beacon PR #88 added `ios-simulator` to
  `.github/workflows/cross-platform.yml` (`macos-15`: host `cargo fmt --all --
  --check`, `cargo clippy -p lumina-backend-ios -p lumina-ios-bridge
  --all-targets --locked -- -D warnings`, `cargo test -p lumina-backend-ios -p
  lumina-ios-bridge --locked`, unsigned `xcodebuild ... -sdk iphonesimulator
  ... CODE_SIGNING_ALLOWED=NO build`). `release-ios.yml` remains a gated draft
  with only `workflow_dispatch`/`v*` tag triggers and no signing/upload runs by
  default.
- `packaging/ios/import-signing.sh` and `ExportOptions.plist` remain owner-gated
  macOS drafts (no secrets in repo; `YOUR_TEAM_ID` placeholder; upload not
  wired).

## Build and verification

Local Linux validation performed for this PR (exact commands/evidence in the PR
body): `cargo fmt --all -- --check`; `cargo clippy -p lumina-backend-ios -p
lumina-ios-bridge --all-targets --locked -- -D warnings`; `cargo test -p
lumina-backend-ios -p lumina-ios-bridge --locked`; `bash -n packaging/ios/*.sh
ios/scripts/*.sh`; plistlib/JSON/XML parsing; pbxproj structural checks
(balanced braces, unique IDs, all file references exist, new Swift files in
Sources, shell phase present); `git diff --check`.

CI (`iOS simulator build check` on `macos-15`): validates Rust fmt/clippy/tests
and compiles/links the SwiftUI app + Rust static library for the iOS Simulator.
Device cross-compile, xcframework assembly, simulator runtime, AVFoundation
playback/tracks/fullscreen, Swift XCTest execution, signing/TestFlight/App
Store remain **UNVERIFIED**; see PR #101 checks for the latest status.

## T4 alignment status (Item 111 / Keel doc PR #94)

- Done: `IosBackend::capabilities()` narrow projection (`revision = 0`,
  volume 0–100, AutoSafe+VideoToolbox); `init_app_paths(AppPaths)` with four
  absolute sandbox dirs and no `env::set_var`; additive `playbackCapabilities`
  JSON in both init and capabilities responses; additive `errorCode` on every
  error response preserving legacy `"error"` strings; tests for all of the
  above (including relative/empty path rejection and conflicting re-init).
- Not adopted (follow-up, requires shared/Compass decision because it would
  touch root manifest/`Cargo.lock`): direct `lumina-mobile-core`
  `HostBridge`/`HostSession`/`MobileError` types and `UiCapabilitySnapshot`/
  `uiCapabilities` JSON. The current op/event envelopes and error codes remain
  wire-compatible. Keel/Compass/Beacon items previously listed as pending
  (workspace membership, generic core capabilities, shared `ios-simulator` CI)
  are now complete on `main`.

## Roadmap and follow-ups

- **P0/C1/C2 (done earlier):** pure-Rust `lumina-backend-ios` contract,
  capability matrix, degraded/no-op policy, tests; `lumina-ios-bridge` C ABI
  singleton/header; universal Xcode target, adaptive SwiftUI shell, local
  `LuminaCoreKit`, plist/privacy/assets, packaging drafts.
- **P1/W2 (this PR):** generic `PlaybackCapabilities` in Rust/bridge/Swift
  with gating; embedded audio/subtitle track selection end-to-end; SwiftUI P1
  player/library/settings/fullscreen; `AVPlayerHost` transport/seek/volume/
  mute/speed/AB loop/tracks/events; C ABI client wired to the sandbox-init Rust
  staticlib via Xcode build phase; packaging/docs/T4 alignment updates.
- **C4/W-A-W-B (next phases):** complete AVFoundation parity: external subtitle
  overlay and rendering, chapters metadata/seek, screenshot via
  `AVPlayerItemVideoOutput`/Core Image, transforms/adjustments, PiP/background
  audio, app document types/Open-in-place, stats reporting, error/edge-case
  polish. The Item 22 W-A prep already downgraded chapters, screenshots,
  external subtitles, transforms/adjustments, background audio, PiP and stats
  so they report unsupported and their commands are not advertised until the
  host implements them in later W-A/W-B phases; device/simulator runtime for
  all of these features remains **UNVERIFIED**. A-B loop, track selection and
  local/network playback remain supported. Still no ASS styling, deinterlace/
  deband/interpolation/GLSL/tone-map modes, audio DSP v1 or yt-dlp/ffmpeg.
- **C5:** finalize privacy manifest required-reason API inventory, app icon
  from `assets/icons/lumina-player.svg` to planned `assets/ios/**`,
  version/build parity integration, CI signing/TestFlight activation after
  owner prerequisites and approval.
- **Optional T4 follow-up:** add `uiCapabilities` (`UiCapabilitySnapshot`
  fields) and adopt shared `HostBridge`/`HostSession` types if Compass approves
  the dependency/manifest change; add simulator XCTest execution to a Sextant
  or Beacon-owned macOS job when runtime validation is available.

Owner prerequisites: paid Apple Developer Program membership and Team ID,
App Store Connect app record reserving `io.github.ethanffu.luminaplayer`,
Distribution certificate/profile or App Store Connect API key stored as secrets
(never in repo), at least one physical device or TestFlight internal tester, and
App Store metadata/screenshots (iPhone + iPad for a universal app). Risks:
hand-authored pbxproj/scheme drift (structurally checked and CI-compiled, not
opened in Xcode locally), Swift/DTO/Rust JSON drift (fixtures/tests mirror
each other), first cross-compile of `lumina-core` dependencies (aws-lc-sys/
libsqlite3-sys/ring) for iOS simulator may reveal CMake/SDK issues, macOS
runner Xcode/SDK assumptions, and all AVFoundation behavior on simulator/device.
