# iOS/iPadOS platform plan

Status: **P2 W-A1** implemented on top of the P1 basic playback loop (W2,
PR #101) and P0 skeleton: external sidecar subtitle discovery/parsing and a
styled overlay, in-app themes/locale switching, hardware keyboard/pointer
shortcuts and additive mobile-core capability projection. iOS and iPadOS share
**one** Swift/SwiftUI codebase and **one** universal Xcode app target
(`TARGETED_DEVICE_FAMILY = "1,2"`); macOS remains Rust GPUI under Tiller and is
out of scope. This document is Sextant-owned and lives beside
`docs/OWNERSHIP.md`; shared docs/CI changes go through Helm -> Beacon.

Verification ceiling: the current work host is Windows x86_64 with **no**
`swift`, `swiftc`, `xcodebuild`, `clang` or Apple SDKs. Verified locally:
`cargo fmt --all -- --check`, `cargo clippy -p lumina-backend-ios -p
lumina-ios-bridge --all-targets --locked -- -D warnings`, `cargo test -p
lumina-backend-ios -p lumina-ios-bridge --locked`, `bash -n` for
packaging/Xcode scripts, plist/JSON/XML/xcstrings parsing, pbxproj structural
checks and `git diff --check`. The shared macOS `ios-simulator` CI job compiles
and links the Xcode app target with the Rust static library and runs the
`LuminaCoreKit` SwiftPM XCTest suite (both passed on PR #133). **UNVERIFIED**:
simulator/device runtime behavior (AVFoundation playback/track selection/AB
loop/fullscreen/PiP, external subtitle overlay rendering on device, hardware
keyboard shortcuts, theme/locale rendering and persistence), Rust iOS device
cross-compile, xcframework assembly, signing/TestFlight/App Store, and macOS
runner Xcode/SDK version specifics.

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
  PR #94 added the T4 FFI bridge alignment doc; Keel W0 added the mobile
  P2/P3 contract; Prism W0 added the shared i18n catalog and theme tokens;
  Chord W0 added the engine capability contract; Compass item 35 (merge
  `f8c69ac`) added the `lumina-mobile-core` workspace dependency edges for iOS
  crates and `Cargo.lock` (this task consumes the real mobile-core types).
- Untouched by this task: root `Cargo.toml`/`Cargo.lock` (beyond the rebased
  item 35 dependency edge), shared crates (`lumina-core`,
  `lumina-mobile-core`, `lumina-ui`, `lumina-platform`, `lumina-backend-mpv`,
  `lumina-app`), OHOS/Android/macOS/Windows paths, shared CI workflows, other
  shared docs, `assets/**`, secrets.

## Architecture

### SwiftUI P1 app (`ios/LuminaPlayer/**`, `ios/LuminaCoreKit/**`)

- `ios/LuminaCoreKit` (local SwiftPM package, Swift tools 6.0, targets in Swift
  5 language mode, iOS 18, pure Swift) holds `BridgeClient`, Codable DTOs and
  capability gating. P1 added the generic `PlaybackCapabilities` DTO and
  gating helpers. P2 adds `UiCapabilitySnapshot`, `ParityFeatureId` (35 ids),
  `ParityCapabilities`, `P2PlatformCapabilities`, exemption DTOs,
  `SubtitleStyle`/`ExternalSubtitleCandidate`/`SubtitleOverlaySnapshot`,
  `AppearanceSnapshot`, theme token values copied from
  `crates/lumina-ui/assets/theme_tokens.tsv` (`lumina-ui.theme-tokens.v1`),
  the localized catalog derived from
  `crates/lumina-ui/assets/i18n_catalog.tsv`
  (`lumina-ui.i18n-catalog.v1`, 222 Prism + additive iOS keys with English
  fallback), and the shared `ShortcutMapping` table. `BridgeCapabilities`
  decodes the additive `playbackCapabilities`, `uiCapabilities`,
  `parityCapabilities`, `p2Capabilities` and `exemptions` fields as optional so
  legacy bridge JSON still works; canonical parity/generic views take
  precedence over divergent legacy flags, and exemption `supported: true`
  claims are always coerced false. New bridge actions
  (`discover_external_subtitles`, `select_external_subtitle`,
  `set_subtitle_style`, `set_appearance`) are modelled in the DTOs. XCTest
  fixtures cover JSON/gating/legacy fallback, divergent capability preference,
  subtitle/style snapshots, theme/locale lookup + English fallback, and
  shortcut mapping; the shared `ios-simulator` CI runs the SwiftPM XCTest suite
  (passed on PR #133), while device/simulator UI runtime remains UNVERIFIED.
- `Bridge/LuminaBridgeClient.swift`: `CABridgeClient` (typealias
  `LuminaBridgeClient`) replaces the P0 placeholder. It calls the 10
  `lumina_ios_*` C symbols through the bridging header, initializes with four
  app-sandbox directories (`Application Support/LuminaPlayer/Config`,
  `Application Support/LuminaPlayer/Data`, `Caches/LuminaPlayer`,
  `tmp/LuminaPlayer`), decodes JSON envelopes, frees every returned string via
  `lumina_ios_free_string`, and reports bridge errors. All calls happen on the
  main thread; Rust serializes entry points with one process-wide mutex.
- `AppModel.swift` (`@Observable`) owns the bridge client, capability matrix,
  snapshot, persisted settings (`UserDefaults`: default volume/speed, autoplay,
  queue mode, theme mode, accent palette, in-app locale, subtitle style,
  overlay visibility), security-scoped URL access for document picker files and
  explicitly chosen sidecar folders (balanced start/stop on deinit), a 0.2 s
  main-run-loop timer, and user actions. P2 adds theme/locale updates (synced
  to bridge `set_appearance`/config.toml), subtitle discovery/selection/disable
  with scoped search folder paths passed as `extra_search_paths`, style updates
  (bridge `set_subtitle_style`/config.toml), shortcut routing, sheet flags for
  Esc dismissal, and candidate/cue state refresh from the additive snapshot.
  Remaining user-visible errors/notices/statuses are localized through
  `model.t`/`model.tf`.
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
- SwiftUI P2 UI additions:
  - `Player/SubtitleOverlayView.swift` renders the active external cue over
    `PlayerSurfaceView`/`AVPlayerLayer` (and in `FullScreenPlayerView`) from
    `snapshot.subtitle_overlay.active_cue` + `snapshot.subtitle_style` (scale,
    bottom/middle/top margin, text color, outline shadow, background opacity,
    bold/italic). Embedded `.legible` tracks continue to render through
    `AVMediaSelectionGroup`; the custom style overlay applies only to external
    sidecar documents.
  - `SubtitlePickerView.swift` discovers sidecars for the loaded media, lists
    candidates (name/language/format/match score), selects/loads a candidate or
    external file, lets the user choose a security-scoped sidecar folder
    (`addSubtitleSearchFolder`), or disables the overlay; `SubtitleStyleControls.swift`
    exposes scale (50–250%), vertical margin/text color/outline/background
    opacity (0–85%)/bold in both Settings and a Player sheet.
  - `Theme.swift` maps Prism tokens to SwiftUI colors; `ContentView` applies
    `.tint(accent)`, `.preferredColorScheme(theme)` and `.environment(\.locale)`
    for immediate app-wide refresh; `SettingsView` adds Theme & Locale pickers
    (System/Dark/Light + six accents + English/简体中文), the localized shortcut
    list and an Unavailable/Exempt section with Prism exemption explanations.
  - `KeyboardShortcuts.swift` registers `UIKeyCommand`s through the shared
    `ShortcutMapping` table (Space/K play-pause, ←/→ ±10 s, Shift ←/→ ±30 s,
    ↑/↓ volume, M mute, F fullscreen, Esc exit/close, V subtitles, A audio,
    U overlay visibility, [ ] speed, Backspace reset, N/P items, ⌘1/2/3 screens,
    ⌘, settings) and exposes matching SwiftUI Commands menu entries. The
    responder is attached to the root and to each fullscreen/sheet
    presentation; while a `UITextInput` is first responder `keyCommands`
    returns no commands before registration so text input receives keys first.
    Esc dismisses fullscreen, subtitle picker, Player style sheet and Library
    URL sheet. Pointer hover feedback uses `.hoverEffect(.highlight)` only;
    touch behavior is unchanged.
  - Existing `LibraryView` file/URL sheet, queue list, Player transport/seek/
    volume/speed/track controls, A-B loop, full-screen cover and Settings
    diagnostics remain intact and gated by the capability matrix. All runtime
    UI/AVFoundation/keyboard/localization behavior is **UNVERIFIED** until run
    on simulator/device.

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
  advertises `local_path_source`, `network_uri_source`,
  `audio_track_selection`, `subtitle_track_selection`, `external_subtitles`,
  `subtitle_style`, and `ab_loop`. Chapters, screenshots, video
  transforms/adjustments, stats, background audio/PiP, ASS authored styling,
  subtitle delay, dual subtitles, embedded extraction and desktop/libmpv/DSP
  features remain absent from `features` and their commands absent from
  `supported_commands`.
- `IosCapabilities::ios_v1()` sets true for implemented host behavior:
  local/network/direct URL, surface, embedded track selection, A-B loop,
  external sidecar subtitles + basic style, and P2 themes/locale/shortcuts
  (`supports_themes`, `supports_locale`, `supports_shortcuts`).
  `CommandKind::AddExternalSubtitle` and `UpdateSubtitleStyle` are advertised
  and have concrete handler/implementation paths. The legacy flags, generic
  `playbackCapabilities`, additive `uiCapabilities` (T2 snapshot),
  `parityCapabilities` (35 canonical flags via real `lumina_mobile_core`
  `UiParityFeature`/`UiParityCapabilities`/`UiMobileCapabilitiesWire`),
  derived `p2Capabilities` aliases and fixed `exemptions` deny flags are all
  derived from one source. The single true parity flags are
  `subtitle_discovery`, `subtitle_basic_styling`, `themes`, `locale`,
  `shortcuts`; the three exemptions are always `supported: false` and never in
  supported feature lists. Serialized capabilities are decoded in tests by
  `lumina_mobile_core::decode_capability_payload` to guard wire compatibility.
- Wire JSON (`src/avplayer.rs`): `IosOp` op kinds
  `load/play/pause/stop/release/seek/set_volume/set_mute/set_speed/
  set_audio_track/set_subtitle_track/set_viewport/set_ab_loop/seek_chapter/
  take_screenshot/add_external_subtitle/set_video_transform/
  set_video_adjustments`; `IosEvent` host events
  `prepared/state/position/buffering/completed/error/warning/tracks/chapters/
  current_chapter/screenshot_saved/screenshot_failed/command_result`.
- Command policy (`src/backend.rs`) is an exhaustive `match` over all core
  `PlaybackCommand` variants (no `todo!`/`unimplemented!`/panics).
  `SetAudioTrack`/`SetSubtitleTrack` enqueue selection ops;
  `SetSecondarySubtitleTrack` returns `CoreError::Backend`; `SetAbLoop` enqueues
  its op; `AddExternalSubtitle` enqueues the concrete host op (handled by
  `AVPlayerHost` by deselecting embedded legible tracks); `UpdateSubtitleStyle`
  updates backend style state from the core config without a host op or
  warning. Downgraded commands (`SeekChapter`/`TakeScreenshot`/
  `SetVideoTransform`/`SetVideoAdjustments`, subtitle delay/visibility/seek/
  codepage, video filters, DSP, etc.) still warn once and no-op; `Load` with
  `FileDescriptor` returns `CoreError::Backend`.
- `src/subtitle.rs` adds sidecar discovery (`lumina_core::playlist::
  discover_external_subtitles` plus optional extra paths/language tags -> DTOs
  with uri/display_name/language/format/size_bytes/match_score), SRT/VTT/ASS-
  SSA parsing via `lumina_core::SubtitleDocument` (ASS override tags stripped),
  active-cue projection at the controller position, and basic style mapping
  to/from `SubtitleConfig` (scale, vertical margin/pos, text color, outline
  enabled/color, background opacity, bold, font). `SubtitleStyleDto`/
  `ExternalSubtitleCandidateDto` convert to/from the shared
  `lumina_mobile_core::models` subtitle types. iOS clamps DTO/UI scale to
  50–250% and background opacity to 0–85% to match the core `SubtitleConfig`
  persistence caps (`scale` 0.5–2.5, `bg_opacity` 0.0–0.85); style persists
  through core `config.toml` and the background RGB field stays at the mobile
  default black. Discovery reports additive `directory_access_denied` when a
  directory exists but cannot be enumerated.
- `src/parity.rs` projects the additive mobile-core capability fragments using
  real `lumina_mobile_core` types (`UiCapabilitySnapshot`, `UiParityFeature`,
  `UiParityCapabilities`, `UiExemptFeature`, `UiP2P3CapabilityView`,
  `UiMobileCapabilitiesWire`, `UiWireNaming`) with snake_case iOS wire keys.
- `src/bridge.rs` adds actions `discover_external_subtitles`,
  `select_external_subtitle` (path nullable to disable), `set_subtitle_style`
  and `set_appearance`, plus additive response `subtitle_discovery`, snapshot
  fields `subtitle_style`/`subtitle_overlay`/`subtitle_candidates`/`appearance`
  and events `subtitle_discovery`/`subtitle_changed`/`subtitle_style_changed`/
  `appearance_changed`. Failed/invalid subtitle loads emit a warning OSD and
  never call the controller success path, fixing the PR #118 Low finding where
  degraded `add_external_subtitle` could still emit a success-style OSD. Legacy
  snapshot JSON omits the new optional fields and still decodes.
- Tests: `tests/wire_contract.rs`, `tests/backend_contract.rs`,
  `tests/bridge_contract.rs`, `tests/subtitle_contract.rs`,
  `tests/capability_honesty.rs` (cross-checks advertised commands/flags against
  `AVPlayerHost.swift`, rejects warning/degraded stubs, checks the P2 Swift
  implementation files and parity/exemption honesty),
  `crates/lumina-ios-bridge/tests/c_abi.rs` (includes discovery/overlay/style/
  appearance persistence across shutdown/re-init), plus Swift XCTests in
  `ios/LuminaCoreKit/Tests/LuminaCoreKitTests/`.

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
| Subtitles (external) | `supports_external_subtitle = true`, `supports_subtitle_style = true`; `supports_ass_styling`, `supports_subtitle_delay`, `supports_dual_subtitles`, `supports_embedded_subtitle_extraction` = false | Rust discovers sidecars, parses SRT/VTT/ASS/SSA (ASS tags stripped), computes active cue from position and maps basic style persisted in config.toml; Swift renders the styled overlay for external documents. Embedded selection remains `AVMediaSelectionGroup`; ASS authored styling/delay/dual subtitles stay unsupported. `add_external_subtitle`/`update_subtitle_style` advertised. |
| A-B loop | `supports_ab_loop = true` | P1 host implements A-B loop in the time observer; `set_ab_loop` is advertised and enqueued. |
| Themes / locale | `supports_themes = true`, `supports_locale = true`; parity `themes`, `locale`, derived `p2Capabilities.themes_locale = true` | Theme modes System/Dark/Light + six accent palettes use Prism token values copied into `LuminaCoreKit`; in-app English/简体中文 independent of system language via catalog lookup + `Localizable.xcstrings`; persisted in `[appearance]` config and UserDefaults. |
| Shortcuts / pointer | `supports_shortcuts = true`; parity `shortcuts`, derived `p2Capabilities.keyboard_pointer_shortcuts = true` | Hardware keyboard `UIKeyCommand` bridge + SwiftUI Commands menu route through `AppModel`/`BridgeAction`; Settings shortcut list; pointer hover highlight feedback. |
| Exemptions | parity excludes all three; `exemptions.*.supported = false` | GLSL/mpv filters, yt-dlp, ffmpeg CLI export/extraction are fixed deny flags with reasons; Settings shows an Unavailable/Exempt section with localization keys instead of silently hiding them. |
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
    `playbackCapabilities` plus the additive mobile-core fragments
    `uiCapabilities` (T2 snapshot), `parityCapabilities` (35 canonical flags),
    `p2Capabilities` (derived legacy aliases) and `exemptions` (fixed deny
    flags), matching `crates/lumina-mobile-core/docs/mobile-p2p3-ffi-schema.json`
    with iOS snake_case nested keys. Item 35 added the `lumina-mobile-core`
    workspace dependency edge; this implementation consumes the real shared
    types instead of a local mirror.
- Wire actions now include `set_audio_track`/`set_subtitle_track` (nullable
  `track_id`), `play_playlist_index`, `remove_playlist_item`, `clear_playlist`,
  `set_repeat_mode`, `discover_external_subtitles`, `add_external_subtitle`,
  `select_external_subtitle`, `set_subtitle_style`, `set_appearance`; responses
  are `{"ok":true}` or `{"events":[...]}` plus optional `subtitle_discovery`
  for discovery; `poll_ops` returns the queued `IosOp` array; `on_host_event`
  translates `IosEvent` JSON; `snapshot` carries additive `subtitle_style`,
  `subtitle_overlay`, `subtitle_candidates`, `appearance`.
- Host tests (`tests/c_abi.rs`) cover 10-symbol round-trip, null/pre-init
  errors, errorCode mapping, four-directory init/AppPaths injection,
  relative/empty path rejection, conflicting re-init, in-memory DB fallback,
  malformed inputs, capability JSON, track-selection flow, queue actions,
  subtitle discovery/overlay/style and appearance persistence across re-init.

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

Local Windows validation performed for this PR (exact commands/evidence in the
PR body): `cargo fmt --all -- --check`; `cargo clippy -p lumina-backend-ios -p
lumina-ios-bridge --all-targets --locked -- -D warnings`; `cargo test -p
lumina-backend-ios -p lumina-ios-bridge --locked`; `bash -n packaging/ios/*.sh
ios/scripts/*.sh`; plist/JSON/XML/xcstrings parsing; pbxproj structural checks
(balanced braces, unique IDs, all file references exist, new Swift files in
Sources, shell phase present); `git diff --check`.

CI (`iOS simulator build check` on `macos-15`): validates Rust fmt/clippy/tests,
compiles/links the SwiftUI app + Rust static library for the iOS Simulator and
runs the `LuminaCoreKit` SwiftPM XCTest suite (passed on PR #133). Device
cross-compile, xcframework assembly, simulator/device runtime, AVFoundation
playback/tracks/fullscreen/subtitle overlay, hardware keyboard shortcuts,
theme/locale rendering and persistence, signing/TestFlight/App Store remain
**UNVERIFIED**; see the latest PR checks for status.

## P2 subtitle overlay design and AVFoundation limits

- **Discovery/selection**: `discover_external_subtitles` scans the loaded
  media's parent directory through `lumina_core::playlist::
  discover_external_subtitles` (exact stem and `<stem>.<lang>.<ext>`/
  `_`/`-` siblings) plus optional extra host-approved paths, returning
  `ExternalSubtitleCandidate` DTOs. For media picked from Files, a
  document-picker security scope normally covers the file and not its parent
  directory: Swift therefore lets the user choose a security-scoped sidecar
  folder in the picker, retains that folder URL for the session (balanced
  `startAccessingSecurityScopedResource`/`stopAccessingSecurityScopedResource`
  on deinit), passes its path through `extra_search_paths`, and resolves
  candidate selection relative to the active folder URL instead of calling
  `startAccessingSecurityScopedResource` on a synthetic URL. When Rust reports
  `directory_access_denied` or a candidate falls outside the active scope,
  Swift surfaces a localized warning directing users to choose the folder or
  explicitly import a subtitle file (always supported via `importSubtitleFile`).
  Runtime folder-picker/security-scope behavior remains **UNVERIFIED**.
- **Parsing**: `add_external_subtitle`/`select_external_subtitle` parse
  `.srt`, `.vtt`, `.ass`/`.ssa` through `lumina_core::SubtitleDocument`; ASS/SSA
  override tags (`{\...}`) are stripped and vector drawings discarded by the
  core parser. Selecting an embedded subtitle track/off clears the external
  overlay, and the host `addExternalSubtitle` op deselects embedded `.legible`
  options so only one subtitle surface renders.
- **Cue timing**: Rust computes the active cue from the controller's playback
  position (updated by existing `position` host events) and emits
  `subtitle_overlay { active_path, format, cue_count, revision, active_cue }`
  plus `subtitle_style` and cached `subtitle_candidates` in every snapshot.
  Swift renders the cue only; it does not duplicate cue lookup math. Position
  updates arrive at the host's 0.25 s cadence, matching overlay refresh.
- **Styling**: `set_subtitle_style` validates/clamps fields to the iOS caps
  that match persisted core config: scale 50–250% (core `config.scale`
  0.5–2.5), background opacity 0–85% (core `config.bg_opacity` 0.0–0.85),
  margin 0–50%, 24-bit RGB. Values above 250%/85% are clamped immediately and
  documented in the style controls, so a shutdown/re-init round-trip returns
  exactly the same values. Fields map onto core `[subtitles]` (`scale`, `pos`,
  `color`, `border_size`, `border_color`, `bg_opacity`, `bold`, `font`) and
  persist via `PlaybackController::update_config` into the sandbox
  `config.toml`; Swift also stores the full DTO in UserDefaults and applies it
  immediately. The core config has no background-RGB or italic fields, so
  background color stays black and italic false across relaunch; outline size
  maps to enabled/disabled (default 2.5 when enabled). Vertical alignment is
  derived from the vertical margin (≥30% top, ≥10% middle, else bottom).
- **Honest limit**: AVFoundation's `AVMediaSelectionGroup` renders embedded
  legible tracks with system styling; the custom styled SwiftUI overlay applies
  only to external sidecar documents. ASS authored styles, subtitle delay,
  bilingual/dual subtitles, embedded text extraction and bitmap subtitle
  formats remain unsupported and are advertised false. Failed/unsupported/
  empty subtitle loads emit a warning OSD (`kind: "warning"`) and never a
  success-style `Subtitle loaded` OSD; Swift no longer sets an optimistic
  "Subtitle requested" notice before the bridge validates the file.

## Theme / locale / shortcut behavior

- **Themes**: `AppThemeMode::{system,dark,light}` plus six accent palettes
  (sky, violet, emerald, amber, rose, coral). Token RGBA values are copied into
  `LuminaCoreKit/ThemeTokens.swift` with a comment citing
  `crates/lumina-ui/assets/theme_tokens.tsv` and schema
  `lumina-ui.theme-tokens.v1` (no build-time lumina-ui dependency); `Color`
  extensions apply surfaces, accent tint, controls and preferred color scheme
  app-wide immediately.
- **Locale**: in-app `AppLocale::{en,zh_cn}` independent of the system
  language; `L10n` lookup table is generated from
  `crates/lumina-ui/assets/i18n_catalog.tsv` (`lumina-ui.i18n-catalog.v1`, 222
  keys including P2/exemption/common keys and additive iOS keys for
  settings/bridge/library/URL chrome, subtitle folder access, and ±10 s seek
  labels), and `Localizable.xcstrings` is generated from the same entries.
  All user-visible copy in `LibraryView`/`URLInputSheet`, `AppModel` errors,
  notices and bridge status, Player/Settings/Subtitle views and exempt
  explanations routes through `model.t`/`model.tf`; a Rust static coverage
  test fails on hardcoded user-visible literals, unknown keys, or catalog vs
  `Localizable.xcstrings` drift. Unknown keys degrade to the key id and
  missing Chinese copy degrades to English; never crashes.
- **Persistence**: theme/locale changes call bridge `set_appearance`
  (`[appearance]` in config.toml) and mirror into UserDefaults; subtitle style
  calls `set_subtitle_style` and UserDefaults; bridge init restores persisted
  values from config.toml into the snapshot.
- **Shortcuts**: a shared mapping table in `LuminaCoreKit/Shortcuts.swift`
  covers Space/K play-pause, ←/→ ±10 s, Shift+←/→ ±30 s, ↑/↓ volume ±5%,
  M mute, F fullscreen toggle, Esc exit fullscreen and close all P2 sheets
  (subtitle picker, Player style sheet, Library URL sheet), V cycle subtitle,
  A cycle audio, U toggle overlay visibility, [ ] speed ±0.25×, Backspace reset
  speed, N/P next/previous item, ⌘1/2/3 navigate screens and ⌘, Settings. The
  app attaches an invisible `UIKeyCommand` responder to the root view and to
  every fullscreen/sheet presentation, exposes matching SwiftUI Commands menu
  entries, and returns no commands while a `UITextInput` is first responder so
  focused text input receives keys before shortcuts; every action routes
  through AppModel/BridgeAction. Settings lists the bindings localized from the
  catalog. Pointer feedback uses `.hoverEffect(.highlight)` on controls (no
  macOS-only focus-section API); touch behavior is unchanged.
- **Exemptions**: Settings shows an "Unavailable / Exempt" section for the
  three fixed deny flags (GLSL/mpv filters, yt-dlp stream resolution, ffmpeg
  CLI export/extraction) with localized Prism title/unavailable/hint/
  explanation keys (`Exempt*`, `ExemptExplanation`, `ExemptDisabledNote`).
  Controls/paths stay disabled or explained and never crash or silently fail.

## Implemented vs UNVERIFIED checklist (simulator/device)

Implemented and host-tested in Rust (Windows host): subtitle discovery/parsing/
ASS tag stripping/cue selection/style mapping, additive capability projection
and mobile-core decode, config.toml persistence, warning OSD paths, C ABI
round-trip. Swift sources/tests/fixtures are present and structurally checked
(JSON/xcstrings/pbxproj); CI macOS simulator build compiles/links the app and
runs the `LuminaCoreKit` SwiftPM XCTest suite (passed on PR #133; DTO/capability/
theme/locale/shortcut logic, not widget rendering).

**UNVERIFIED on simulator/device** (no Apple toolchain on the work host):
- External subtitle overlay rendering over `AVPlayerLayer` and full-screen
  cover, font scale/margin/colors/outline/background opacity/bold appearance.
- Sidecar discovery from security-scoped media directories, folder-picker /
  file-importer security-scope retention and release, denied-enumeration
  warning flow, and selection/disable behavior against real AVFoundation media.
- Hardware keyboard `UIKeyCommand` behavior on iPad/iPhone, Commands menu
  interaction, responder isolation across fullscreen/sheet presentations,
  Esc dismissal of all P2 sheets, key filtering while text fields are focused,
  and pointer hover feedback.
- In-app theme/accent immediate refresh and System appearance following,
  English/简体中文 rendering via L10n/String Catalog, and persistence across
  real app launches/config.toml round-trips on device.
- Exempt section localization, A-B loop/track selection/playback regression
  checks on device, and signing/release.

## T4 alignment status (Item 111 / Keel doc PR #94)

- Done: `IosBackend::capabilities()` narrow projection (`revision = 0`,
  volume 0–100, AutoSafe+VideoToolbox); `init_app_paths(AppPaths)` with four
  absolute sandbox dirs and no `env::set_var`; additive `playbackCapabilities`,
  `uiCapabilities`, `parityCapabilities`, `p2Capabilities` and `exemptions`
  JSON in both init and capabilities responses; additive `errorCode` on every
  error response preserving legacy `"error"` strings; tests for all of the
  above (including relative/empty path rejection and conflicting re-init).
- Item 35 landed the `lumina-mobile-core` workspace dependency edges for the
  iOS crates; the bridge consumes the real shared capability/subtitle types
  while keeping the op/event envelopes and error codes wire-compatible.
  `HostBridge`/`HostSession`/`MobileError` direct adoption remains optional
  follow-up (behavior already matches; no crash across FFI).

## Roadmap and follow-ups

- **P0/C1/C2 (done earlier):** pure-Rust `lumina-backend-ios` contract,
  capability matrix, degraded/no-op policy, tests; `lumina-ios-bridge` C ABI
  singleton/header; universal Xcode target, adaptive SwiftUI shell, local
  `LuminaCoreKit`, plist/privacy/assets, packaging drafts.
- **P1/W2 (done earlier):** generic `PlaybackCapabilities` with gating;
  embedded audio/subtitle track selection; SwiftUI P1 player/library/settings/
  fullscreen; A-B loop/tracks/events; C ABI client wired via Xcode build phase.
- **P2 W-A1 (this PR, item 33):** external sidecar subtitle discovery/parsing/
  basic style overlay (scoped sidecar folder selection); themes/locale;
  keyboard/pointer shortcuts with per-presentation responders and text-input
  filtering; additive `uiCapabilities`/`parityCapabilities`/`p2Capabilities`/
  `exemptions` projection consuming real `lumina-mobile-core` types; exempt UI
  section; tests/docs. Runtime simulator/device behavior still **UNVERIFIED**.
- **C4/W-A-W-B (next phases):** chapters metadata/seek, screenshot via
  `AVPlayerItemVideoOutput`/Core Image, transforms/adjustments, PiP/background
  audio, app document types/Open-in-place, stats reporting, error/edge-case
  polish. Still no ASS authored styling, subtitle delay, dual subtitles,
  deinterlace/deband/interpolation/GLSL/tone-map modes, audio DSP v1 or
  yt-dlp/ffmpeg (the latter two are owner-approved exemptions).
- **C5:** finalize privacy manifest required-reason API inventory, app icon
  from `assets/icons/lumina-player.svg` to planned `assets/ios/**`,
  version/build parity integration, CI signing/TestFlight activation after
  owner prerequisites and approval.
- **Verification follow-up:** manually verify the UNVERIFIED runtime checklist
  above on a simulator/device (SwiftPM XCTest execution is already part of the
  shared `ios-simulator` CI job).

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
